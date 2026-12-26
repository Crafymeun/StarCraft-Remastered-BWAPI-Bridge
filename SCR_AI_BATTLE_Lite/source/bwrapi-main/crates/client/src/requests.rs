//! The poster side of the game's requests.

use std::mem::size_of;

use bwrapi_protocol::mailslot::Outbox;
use bwrapi_protocol::mapping::{create_new_event, open_view, View};
use bwrapi_protocol::names::{request_message_name, request_poster_name, request_results_name, requests_mailslot_name, requests_name as name};
use bwrapi_protocol::requests::{generation, generation_bytes, posted, request_id, Request, RequestsBlock, REQUESTS_VERSION};
use bwrapi_protocol::Lookup;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Memory::{FILE_MAP_ALL_ACCESS, FILE_MAP_READ};

pub struct Mailbox {
    _view: View,
    block: *const RequestsBlock,
    outbox: Outbox,
    pid: u32,
    instance: u64,
    poster: u32,
    /// The number of the last request sent.
    sent: u32,
    /// Open while the mailbox lives: the game keeps an unread outcome of this poster while the mark is there.
    mark: HANDLE,
    /// The results mapping of the generation last read.
    results: Option<(u32, View)>,
}

// The block and the results are shared memory reached only through their atomics, and the mark is a handle.
unsafe impl Send for Mailbox {}

impl Mailbox {
    /// `None` when the game takes no requests or its in-game DLL is of another build (see [`Self::other_build`]). The
    /// version and instance are read once the mailslot opened: a game makes it after it reset the block.
    pub fn open(pid: u32) -> Option<Self> {
        let (view, block) = Self::map(pid)?;
        let outbox = Outbox::open(&requests_mailslot_name(pid))?;
        let block_ref = unsafe { &*block };
        if version(block) != REQUESTS_VERSION {
            return None;
        }
        let instance = block_ref.instance();
        let poster = block_ref.new_poster()?;
        let mark = create_new_event(&request_poster_name(pid, instance, poster));
        (mark != 0).then(|| Self { _view: view, block, outbox, pid, instance, poster, sent: 0, mark, results: None })
    }

    /// The game's request block exists but its in-game DLL is of another build than this program.
    pub fn other_build(pid: u32) -> bool {
        Self::map(pid).is_some_and(|(_, block)| version(block) != REQUESTS_VERSION)
    }

    fn map(pid: u32) -> Option<(View, *const RequestsBlock)> {
        let view = open_view(&name(pid), FILE_MAP_ALL_ACCESS, size_of::<RequestsBlock>())?;
        let block = view.view.Value.cast::<RequestsBlock>().cast_const();
        Some((view, block))
    }

    pub fn block(&self) -> &RequestsBlock {
        unsafe { &*self.block }
    }

    /// The state and message of the request `id`; `Err` when this process cannot map the game's results or the message
    /// a result holds, or the game this mailbox opened exited and another took its process id.
    pub fn result(&mut self, id: u64) -> Result<Lookup<(u32, String)>, String> {
        let (block, pid, instance, held) = (unsafe { &*self.block }, self.pid, self.instance, &mut self.results);
        if block.instance() != instance {
            return Err(format!("game {pid} exited: its process id names another game now"));
        }
        let generation_of = |number: u32| {
            let bytes = generation_bytes(number)?;
            if held.as_ref().is_none_or(|(kept, _)| *kept != number) {
                *held = open_view(&request_results_name(pid, instance, number), FILE_MAP_ALL_ACCESS, bytes)
                    .filter(|view| view.len >= bytes)
                    .map(|view| (number, view));
            }
            held.as_ref().map(|(_, view)| unsafe { generation(view.view.Value.cast(), number) })
        };
        let lookup = block.result(generation_of, id, |length| {
            let view = open_view(&request_message_name(pid, instance, id), FILE_MAP_READ, length).filter(|view| view.len >= length)?;
            Some(unsafe { std::slice::from_raw_parts(view.view.Value.cast::<u8>(), length) }.to_vec())
        });
        lookup.ok_or_else(|| "this process could not map the game's request results: it has no room for them".to_owned())
    }

    /// The request's id; `None` when the game did not take the message, as when it exited, or this session numbered
    /// every request it can.
    pub fn post(&mut self, request: &Request) -> Option<u64> {
        let number = self.sent.checked_add(1)?;
        let id = request_id(self.poster, number);
        self.outbox.send(&posted(id, request)).then(|| {
            self.sent = number;
            id
        })
    }
}

impl Drop for Mailbox {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.mark) };
    }
}

fn version(block: *const RequestsBlock) -> u32 {
    unsafe { &*block }.version.load(std::sync::atomic::Ordering::Acquire)
}
