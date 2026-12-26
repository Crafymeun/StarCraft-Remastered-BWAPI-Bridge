//! The reader side of the game's frame publication: each reader makes its own block and wake-up event and names them to
//! the game through the publication mailslot.

use std::mem::size_of;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::time::Duration;

use bwrapi_engine::publish::{Control, Publication, ReaderSlot, Region, VERSION};
use bwrapi_protocol::commands::Announced;
use bwrapi_protocol::mailslot::Outbox;
use bwrapi_protocol::mapping::{create_new_event, create_new_view, open_view, View};
use bwrapi_protocol::names::{publish_data_name, publish_mailslot_name, publish_name, publish_reader_name};
use bwrapi_protocol::owner::this_process;
use bwrapi_protocol::status::{hook_state, GameStatus};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Memory::{VirtualQuery, FILE_MAP_ALL_ACCESS, FILE_MAP_READ, MEMORY_BASIC_INFORMATION};
use windows_sys::Win32::System::Threading::WaitForSingleObject;

/// The readers of this process are numbered across its sessions, so each has names of its own.
static READERS_MADE: AtomicU64 = AtomicU64::new(0);

/// A reader of the game's publication until dropped; the game publishes only while some reader is there.
pub struct GamePublication {
    control: View,
    slot: View,
    event: HANDLE,
    outbox: Outbox,
    number: u64,
    game: u32,
    data: Option<(u32, View, Region)>,
}

// The views are shared memory; the publication protocol orders every access.
unsafe impl Send for GamePublication {}

impl GamePublication {
    /// `None` when the game runs no in-game DLL, or the system has no room for the reader's objects.
    pub fn open(pid: u32) -> Option<Self> {
        if GameStatus::open(pid).is_none_or(|status| status.hook_state != hook_state::INSTALLED) {
            return None;
        }
        Self::attach(pid)
    }

    /// The game publishes, but its in-game DLL is of another build than this program.
    pub fn other_build(pid: u32) -> bool {
        open_view(&publish_name(pid), FILE_MAP_READ, size_of::<Control>())
            .is_some_and(|view| unsafe { &*view.view.Value.cast::<Control>() }.version.load(Acquire) != VERSION)
    }

    fn attach(pid: u32) -> Option<Self> {
        let control = open_view(&publish_name(pid), FILE_MAP_ALL_ACCESS, size_of::<Control>())?;
        if unsafe { &*control.view.Value.cast::<Control>() }.version.load(Acquire) != VERSION {
            return None;
        }
        let outbox = Outbox::open(&publish_mailslot_name(pid))?;
        let (holder, number) = (this_process() as u32, READERS_MADE.fetch_add(1, Relaxed));
        let slot = create_new_view(&publish_reader_name(pid, holder, number, ""), size_of::<ReaderSlot>())?;
        let event = create_new_event(&publish_reader_name(pid, holder, number, "_event"));
        if event == 0 {
            return None;
        }
        let reader = Self { control, slot, event, outbox, number, game: pid, data: None };
        reader.announce(size_of::<ReaderSlot>()).then_some(reader)
    }

    fn announce(&self, size: usize) -> bool {
        let sent = self.outbox.send(&Announced { owner: this_process(), number: self.number, size: size as u64 }.bytes());
        self.control().change.fetch_add(1, Release);
        sent
    }

    fn reader_slot(&self) -> &ReaderSlot {
        unsafe { &*self.slot.view.Value.cast::<ReaderSlot>() }
    }
}

impl Publication for GamePublication {
    fn control(&self) -> &Control {
        unsafe { &*self.control.view.Value.cast::<Control>() }
    }

    fn data(&mut self, generation: u32) -> Option<Region> {
        if let Some((held, _, region)) = &self.data {
            if *held == generation {
                return Some(*region);
            }
        }
        let name = publish_data_name(self.game, generation);
        let view = open_view(&name, FILE_MAP_READ, 0)?;
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        let queried = unsafe { VirtualQuery(view.view.Value, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
        if queried == 0 {
            return None;
        }
        let region = unsafe { Region::new(view.view.Value.cast(), info.RegionSize) };
        self.data = Some((generation, view, region));
        Some(region)
    }

    fn wait(&self, timeout: Duration) {
        let ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        unsafe { WaitForSingleObject(self.event, ms) };
    }

    fn subscribe(&self, sources: u64) {
        self.reader_slot().sources.store(sources, Release);
        self.control().change.fetch_add(1, Release);
    }
}

impl Drop for GamePublication {
    fn drop(&mut self) {
        self.reader_slot().sources.store(0, Release);
        self.announce(0);
        unsafe { CloseHandle(self.event) };
    }
}
