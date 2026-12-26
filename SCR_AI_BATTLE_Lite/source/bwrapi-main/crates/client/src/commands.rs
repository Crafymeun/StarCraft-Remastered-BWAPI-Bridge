//! The producer side of the game's command lanes.

use std::mem::size_of;
use std::sync::atomic::{AtomicU64, Ordering};

use bwrapi_engine::command::{Refusal, UnitCommand};
use bwrapi_engine::CommandBasis;
use bwrapi_protocol::commands::{
    head_of, lane_bytes, lane_capacity, publish_result, read_result, record_bytes, Announced, CommandHead, CommandsBlock, Lane, Outcome, Push,
    COMMANDS_VERSION,
};
use bwrapi_protocol::mailslot::Outbox;
use bwrapi_protocol::mapping::{create_new_view, open_view, View};
use bwrapi_protocol::names::{commands_lane_name, commands_mailslot_name, commands_name};
use bwrapi_protocol::owner::this_process;
use bwrapi_protocol::Lookup;

/// What a submit does when its lane is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhenFull {
    /// The calling thread just drained the lanes (the game thread inside a frame callback): push again.
    Retry,
    /// Nothing drains for the calling thread (the game thread outside a callback): the command ends `LaneFull`.
    Refuse,
    /// The game thread drains the lane: wait for it.
    Wait,
}

const PUSH_WAIT: std::time::Duration = std::time::Duration::from_millis(250);
/// How long a session that ends waits for the game to take a lane it named, whose records would go with it.
const TAKE_WAIT: std::time::Duration = std::time::Duration::from_secs(1);
const PUSH_POLL: std::time::Duration = std::time::Duration::from_micros(500);

/// The lanes of this process are numbered across its sessions, so each has a name of its own.
static LANES_MADE: AtomicU64 = AtomicU64::new(0);

struct OwnLane {
    _view: View,
    lane: Lane,
    number: u64,
}

impl OwnLane {
    fn push(&self, head: &CommandHead, units: &[u64], text: &[u8], when_full: impl FnOnce() -> WhenFull) -> bool {
        self.lane.push(head, units, text) == Push::Pushed
            || match when_full() {
                WhenFull::Retry => self.lane.push(head, units, text) == Push::Pushed,
                WhenFull::Refuse => false,
                WhenFull::Wait => {
                    let deadline = std::time::Instant::now() + PUSH_WAIT;
                    loop {
                        if self.lane.push(head, units, text) == Push::Pushed {
                            break true;
                        }
                        if std::time::Instant::now() >= deadline {
                            break false;
                        }
                        std::thread::sleep(PUSH_POLL);
                    }
                }
            }
    }
}

pub struct GameCommands {
    view: View,
    pid: u32,
    outbox: Option<Outbox>,
    lane: Option<OwnLane>,
    /// Lanes the session is done with that the game has not taken yet.
    left: Vec<OwnLane>,
    made_lane: bool,
}

/// The game did not take the session's lane: its in-game DLL no longer reads commands, or the system had no memory for
/// the lane.
#[derive(Debug, PartialEq, Eq)]
pub struct NotTaken;

impl GameCommands {
    /// `None` when the game has no commands block or its in-game DLL is of another build (see [`Self::other_build`]).
    pub fn open(pid: u32) -> Option<Self> {
        Self::map(pid).filter(|ring| ring.version() == COMMANDS_VERSION)
    }

    /// The game's commands block exists but its in-game DLL is of another build than this program.
    pub fn other_build(pid: u32) -> bool {
        Self::map(pid).is_some_and(|ring| ring.version() != COMMANDS_VERSION)
    }

    fn block(&self) -> &CommandsBlock {
        unsafe { &*self.view.view.Value.cast::<CommandsBlock>() }
    }

    fn version(&self) -> u32 {
        self.block().version.load(Ordering::Acquire)
    }

    fn map(pid: u32) -> Option<Self> {
        use windows_sys::Win32::System::Memory::FILE_MAP_ALL_ACCESS;

        let view = open_view(&commands_name(pid), FILE_MAP_ALL_ACCESS, size_of::<CommandsBlock>())?;
        Some(Self { view, pid, outbox: None, lane: None, left: Vec::new(), made_lane: false })
    }

    fn announce(&mut self, lane: u64, capacity: usize) -> bool {
        if self.outbox.is_none() {
            self.outbox = Outbox::open(&commands_mailslot_name(self.pid));
        }
        let announced = Announced { owner: this_process(), number: lane, size: capacity as u64 };
        self.outbox.as_ref().is_some_and(|outbox| outbox.send(&announced.bytes()))
    }

    /// A lane that takes a record of `record` bytes: the one the session holds, or a new one the game drains after it.
    fn lane_for(&mut self, record: usize) -> Result<(), NotTaken> {
        if self.lane.as_ref().is_some_and(|own| record <= own.lane.capacity() / 2) {
            return Ok(());
        }
        let capacity = lane_capacity(record);
        let number = LANES_MADE.fetch_add(1, Ordering::Relaxed);
        let view = create_new_view(&commands_lane_name(self.pid, this_process() as u32, number), lane_bytes(capacity)).ok_or(NotTaken)?;
        let lane = unsafe { Lane::new(view.view.Value.cast(), capacity) };
        if !self.announce(number, capacity) {
            return Err(NotTaken);
        }
        self.made_lane = true;
        if let Some(old) = self.lane.replace(OwnLane { _view: view, lane, number }) {
            self.announce(old.number, 0);
            self.left.push(old);
        }
        Ok(())
    }

    /// `when_full` says what the calling thread does with a full lane.
    pub fn submit(&mut self, basis: Option<CommandBasis>, command: &UnitCommand, when_full: impl FnOnce() -> WhenFull) -> Result<u64, NotTaken> {
        self.left.retain(|own| !own.lane.taken());
        self.lane_for(record_bytes(command.units.len(), command.text.len()))?;
        let block = self.block();
        let id = block.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let head = match head_of(id, basis, command) {
            Ok(head) => head,
            Err(refusal) => {
                publish_result(block, id, Err(refusal), 0);
                return Ok(id);
            }
        };
        let own = self.lane.as_ref().expect("a lane for the record");
        if own.push(&head, command.units, command.text, when_full) {
            bwrapi_protocol::commands::mark_pending(block);
        } else {
            publish_result(block, id, Err(Refusal::LaneFull), 0);
        }
        Ok(id)
    }

    /// Whether a submit made a new lane since the last call.
    pub fn made_lane(&mut self) -> bool {
        std::mem::take(&mut self.made_lane)
    }

    pub fn match_serial(&self) -> u32 {
        self.block().match_serial.load(Ordering::Acquire)
    }

    pub fn result(&self, id: u64) -> Lookup<Outcome> {
        read_result(self.block(), id)
    }
}

impl Drop for GameCommands {
    fn drop(&mut self) {
        if let Some(own) = self.lane.take() {
            self.announce(own.number, 0);
            self.left.push(own);
        }
        let deadline = std::time::Instant::now() + TAKE_WAIT;
        while self.left.iter().any(|own| !own.lane.taken()) && std::time::Instant::now() < deadline {
            std::thread::sleep(PUSH_POLL);
        }
    }
}
