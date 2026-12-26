//! The game's side of the frame publication: the control block and data it writes for the readers of other processes,
//! and the readers that named themselves through its mailslot.

use std::mem::size_of;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::Mutex;

use bwrapi_engine::publish::{Control, ReaderSlot, Region, Writer, VERSION};
use bwrapi_engine::Frame;
use bwrapi_protocol::commands::Announced;
use bwrapi_protocol::mailslot::Inbox;
use bwrapi_protocol::mapping::{create_view, open_view, View};
use bwrapi_protocol::names::{publish_data_name, publish_mailslot_name, publish_name, publish_reader_name};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Memory::FILE_MAP_READ;
use windows_sys::Win32::System::Threading::{GetCurrentProcessId, OpenEventW, SetEvent, EVENT_MODIFY_STATE};

pub(crate) struct Publisher {
    control: &'static Control,
    inbox: Inbox,
    pid: u32,
    readers: Mutex<Vec<Reader>>,
    /// While this differs from `Control::change`, the watcher posts a frame message even when the frame stands still.
    answered: AtomicU32,
    state: Mutex<State>,
}

struct State {
    writer: Writer,
    data: Option<View>,
    in_game: bool,
}

/// A reader the game took: the block it reads the reader's sources from, and the reader's wake-up event.
struct Reader {
    owner: u64,
    number: u64,
    block: View,
    event: HANDLE,
}

// The view is shared memory and the event a handle: any thread may use them.
unsafe impl Send for Reader {}

impl Reader {
    fn sources(&self) -> u64 {
        unsafe { &*self.block.view.Value.cast::<ReaderSlot>() }.sources.load(Acquire)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.event) };
    }
}

impl Publisher {
    /// The control mapping lives as long as the game, so its handle stays open.
    pub fn create() -> Option<Self> {
        let pid = unsafe { GetCurrentProcessId() };
        let view = create_view(&publish_name(pid), size_of::<Control>())?;
        let control = unsafe { &*view.view.Value.cast::<Control>() };
        let inbox = Inbox::create(&publish_mailslot_name(pid))?;
        std::mem::forget(view);
        control.version.store(VERSION, Release);
        Some(Self {
            control,
            inbox,
            pid,
            readers: Mutex::new(Vec::new()),
            answered: AtomicU32::new(0),
            state: Mutex::new(State { writer: Writer::default(), data: None, in_game: false }),
        })
    }

    /// The watcher: takes the readers that named themselves since and lets go of those that left; `prune` also lets go
    /// of the readers whose process is gone. A change makes the game publish.
    pub fn watch(&self, prune: bool) {
        let mut joined = Vec::new();
        let mut left = Vec::new();
        while let Some(message) = self.inbox.take() {
            let Some(announced) = Announced::of(&message) else { continue };
            if announced.size == 0 {
                left.push((announced.owner, announced.number));
                continue;
            }
            let name = |what| publish_reader_name(self.pid, announced.owner as u32, announced.number, what);
            let Some(block) = open_view(&name(""), FILE_MAP_READ, size_of::<ReaderSlot>()).filter(|block| block.len >= size_of::<ReaderSlot>())
            else {
                continue;
            };
            let event = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name("_event").as_ptr()) };
            if event != 0 {
                joined.push(Reader { owner: announced.owner, number: announced.number, block, event });
            }
        }
        if joined.is_empty() && left.is_empty() && !prune {
            return;
        }
        let mut owners: Vec<u64> = if prune { crate::lock(&self.readers).iter().map(|reader| reader.owner).collect() } else { Vec::new() };
        owners.sort_unstable();
        owners.dedup();
        owners.retain(|owner| bwrapi_protocol::owner::gone(*owner));
        let changed = !joined.is_empty();
        let dropped: Vec<Reader> = {
            let mut readers = crate::lock(&self.readers);
            readers.extend(joined);
            let (dropped, kept) = std::mem::take(&mut *readers)
                .into_iter()
                .partition(|reader| left.contains(&(reader.owner, reader.number)) || owners.contains(&reader.owner));
            *readers = kept;
            dropped
        };
        if changed || !dropped.is_empty() {
            self.control.change.fetch_add(1, Release);
        }
    }

    pub fn pending(&self) -> bool {
        self.control.change.load(Acquire) != self.answered.load(Relaxed)
    }

    /// The union of the readers' sources and the change it answers; `None` without a reader.
    pub fn readers(&self) -> Option<(u64, u32)> {
        let change = self.control.change.load(Acquire);
        let readers = crate::lock(&self.readers);
        if readers.is_empty() {
            self.answered.store(change, Relaxed);
            return None;
        }
        Some((readers.iter().fold(0, |sources, reader| sources | reader.sources()), change))
    }

    pub fn publish_menu(&self) {
        let in_game = crate::lock(&self.state).in_game;
        if !in_game && !self.pending() {
            return;
        }
        if let Some((sources, change)) = self.readers() {
            self.publish(None, sources, change);
        }
    }

    pub fn publish(&self, frame: Option<&Frame>, sources: u64, change: u32) {
        let mut state = crate::lock(&self.state);
        let pid = self.pid;
        let State { writer, data, .. } = &mut *state;
        let mut map = |generation: u32, len: usize| {
            let view = create_view(&publish_data_name(pid, generation), len)?;
            let region = unsafe { Region::new(view.view.Value.cast(), len) };
            // Readers still holding the old mapping keep it alive.
            *data = Some(view);
            Some(region)
        };
        if !unsafe { writer.publish(self.control, frame, sources, sources, &mut map) } {
            self.answered.store(change, Relaxed);
            return;
        }
        state.in_game = frame.is_some();
        self.answered.store(change, Relaxed);
        for reader in crate::lock(&self.readers).iter() {
            unsafe { SetEvent(reader.event) };
        }
    }

    /// The next frame reads the match tables of `sources` anew.
    pub fn rewrite_match(&self, sources: u64) {
        crate::lock(&self.state).writer.rewrite_match(sources);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bwrapi_client::GamePublication;
    use bwrapi_engine::fake::FakeMemory;
    use bwrapi_engine::tables::{source, UnitRow};
    use bwrapi_engine::{Engine, Error, Frame};
    use bwrapi_protocol::status::{hook_state, StatusBlock};

    use super::*;

    /// The reader opens a game's publication only once the game's status says its hook installed.
    fn installed() {
        let view = create_view(&bwrapi_protocol::names::status_name(std::process::id()), size_of::<StatusBlock>()).unwrap();
        let block = unsafe { &*view.view.Value.cast::<StatusBlock>() };
        block.version.store(bwrapi_protocol::status::STATUS_VERSION, Release);
        block.hook_state.store(hook_state::INSTALLED, Release);
        std::mem::forget(view);
    }

    fn frame(game_frame: u32, units: usize) -> Frame {
        let mut frame = Frame::default();
        (frame.match_id, frame.game_frame, frame.sources) = (1, game_frame, source::UNITS);
        for index in 0..units {
            frame.units.push(UnitRow { id: index as u64 + 1, x: game_frame as i16, ..UnitRow::UNKNOWN });
        }
        frame
    }

    /// One test: the named objects are per process.
    #[test]
    fn a_reader_maps_what_the_game_thread_published() {
        let publisher = Publisher::create().expect("publication mappings");
        installed();
        let reader = GamePublication::open(std::process::id()).expect("a reader");
        let mut engine = Engine::with_memory(Box::new(FakeMemory::new(&bwrapi_engine::fake::Layout::X64))).unwrap();
        engine.subscribe(source::UNITS);
        engine.read_published(Box::new(reader));
        publisher.watch(false);
        assert!(publisher.pending());
        let (sources, change) = publisher.readers().expect("an attached reader");
        assert_eq!(sources, source::UNITS);

        let small = frame(5, 10);
        publisher.publish(Some(&small), sources, change);
        assert!(!publisher.pending());
        assert_eq!(engine.acquire().unwrap().units, small.units);
        assert_eq!(publisher.control.generation.load(Acquire), 1);

        let large = frame(6, 3400);
        publisher.publish(Some(&large), sources, change);
        assert_eq!(publisher.control.generation.load(Acquire), 2);
        let read = engine.acquire().unwrap();
        assert_eq!((read.game_frame, &read.units), (6, &large.units));

        assert_eq!(engine.step(Duration::from_millis(5)), Err(Error::Timeout));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(20));
                publisher.publish(Some(&frame(7, 3)), sources, change);
            });
            assert_eq!(engine.step(Duration::from_secs(5)), Ok(()));
        });
        assert_eq!(engine.acquire().unwrap().game_frame, 7);

        publisher.publish_menu();
        assert_eq!(engine.acquire().err(), Some(Error::NotInGame));
        drop(engine);
        publisher.watch(false);
        assert_eq!(publisher.readers(), None);
    }
}
