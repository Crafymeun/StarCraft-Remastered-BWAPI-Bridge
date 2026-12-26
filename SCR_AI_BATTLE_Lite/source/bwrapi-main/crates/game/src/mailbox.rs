//! The game's side of the requests: the block it resets, the results mapping it grows and the mailslot it takes
//! requests from.

use std::collections::HashMap;
use std::mem::size_of;
use std::sync::Mutex;

pub(crate) use bwrapi_protocol::requests::*;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_FILE_NOT_FOUND, FILETIME};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE};

use bwrapi_protocol::mailslot::Inbox;
use bwrapi_protocol::mapping::{create_new_view, create_view, View};
use bwrapi_protocol::names::{request_message_name, request_poster_name, request_results_name, requests_mailslot_name, requests_name};

pub struct Mailbox {
    pub block: &'static RequestsBlock,
    inbox: Inbox,
    pid: u32,
    instance: u64,
    kept: Mutex<Kept>,
}

struct Kept {
    _block: View,
    /// The results mapping of the block's generation; readers that hold an older one keep it alive.
    results: View,
    generation: u32,
    seating: Seating,
    /// The messages too long for their results, each kept while its result is.
    long_messages: HashMap<u64, View>,
    /// A request taken while no result could be given: it is taken first.
    unseated: Option<(u64, Request)>,
    /// The mark names of the posters not seen closed.
    marks: HashMap<u32, Vec<u16>>,
}

impl Kept {
    fn results(&self) -> Generation<'static> {
        unsafe { generation(self.results.view.Value.cast(), self.generation) }
    }
}

/// The mailbox lives as long as the game, so its handles stay open.
pub fn create() -> Option<&'static Mailbox> {
    Some(Box::leak(Box::new(open(unsafe { GetCurrentProcessId() }, started())?)))
}

/// The process's start time: no other process that had its id started at the same time.
fn started() -> u64 {
    let mut times = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
    let [creation, exit, kernel, user] = &mut times;
    unsafe { GetProcessTimes(GetCurrentProcess(), creation, exit, kernel, user) };
    u64::from(times[0].dwLowDateTime) | u64::from(times[0].dwHighDateTime) << 32
}

/// The block is named by the process id alone, and a session of an exited game of that id may still hold it, so it is
/// reset; the results are new objects named by the instance. The mailslot is made last, so a session that reaches it
/// finds the block reset.
fn open(pid: u32, instance: u64) -> Option<Mailbox> {
    let view = create_view(&requests_name(pid), size_of::<RequestsBlock>())?;
    let block = unsafe { &*view.view.Value.cast::<RequestsBlock>() };
    block.init(instance);
    let results = create_new_view(&request_results_name(pid, instance, 0), generation_bytes(0)?)?;
    let inbox = Inbox::create(&requests_mailslot_name(pid))?;
    let kept = Kept {
        _block: view,
        results,
        generation: 0,
        seating: Seating::default(),
        long_messages: HashMap::new(),
        unseated: None,
        marks: HashMap::new(),
    };
    Some(Mailbox { block, inbox, pid, instance, kept: Mutex::new(kept) })
}

impl Mailbox {
    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A message the result does not hold goes into its own mapping first; without memory for one, the message says so.
    pub fn finish(&self, id: u64, outcome: u32, message: &str) {
        let mut guard = self.kept();
        let kept = &mut *guard;
        let results = kept.results();
        if !kept.seating.runs(results, id) {
            return;
        }
        if message.len() <= HELD_MESSAGE_BYTES {
            kept.seating.finish(results, id, outcome, message);
            return;
        }
        match create_new_view(&request_message_name(self.pid, self.instance, id), message.len()) {
            Some(view) => {
                unsafe { std::ptr::copy_nonoverlapping(message.as_ptr(), view.view.Value.cast::<u8>(), message.len()) };
                kept.long_messages.insert(id, view);
                kept.seating.finish(results, id, outcome, message);
            }
            None => {
                let cut = message.floor_char_boundary(HELD_MESSAGE_BYTES - 64);
                let message = format!("{}... (no memory for the rest of this message)", &message[..cut]);
                kept.seating.finish(results, id, outcome, &message);
            }
        }
    }

    pub fn has_posted(&self) -> bool {
        self.inbox.waiting() || self.kept().unseated.is_some()
    }

    /// The oldest request sent, which holds a result from here on. A message that is no request, or not the next of
    /// its poster, is dropped.
    pub fn take(&self) -> Option<(u64, Request)> {
        let mut guard = self.kept();
        let kept = &mut *guard;
        let current = kept.results();
        let (id, request) = match kept.unseated.take() {
            Some(unseated) => unseated,
            None => loop {
                if let Some(posted) = posted_of(&self.inbox.take()?).filter(|(id, _)| Seating::is_next(self.block, current, *id)) {
                    break posted;
                }
            },
        };
        let (pid, instance, marks) = (self.pid, self.instance, &mut kept.marks);
        let open = |poster: u32| {
            let open = marked(marks.entry(poster).or_insert_with(|| request_poster_name(pid, instance, poster)));
            if !open {
                marks.remove(&poster);
            }
            open
        };
        let mut larger = None;
        let begun = kept.seating.begin(self.block, current, id, open, |number| {
            let view = create_new_view(&request_results_name(pid, instance, number), generation_bytes(number)?)?;
            let made = unsafe { generation(view.view.Value.cast(), number) };
            larger = Some((number, view));
            Some(made)
        });
        if let Some((number, view)) = larger {
            (kept.generation, kept.results) = (number, view);
        }
        match begun {
            Begun::Waits => {
                kept.unseated = Some((id, request));
                None
            }
            Begun::Displaced(gone) => {
                kept.long_messages.remove(&gone);
                Some((id, request))
            }
            Begun::Seated => Some((id, request)),
        }
    }
}

/// A mark that cannot be opened for a reason other than its absence (access) counts as there.
fn marked(name: &[u16]) -> bool {
    let mark = unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr()) };
    if mark != 0 {
        unsafe { CloseHandle(mark) };
        return true;
    }
    unsafe { GetLastError() != ERROR_FILE_NOT_FOUND }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_protocol::Lookup;

    #[test]
    fn a_poster_reads_each_outcome_of_more_requests_than_a_generation_holds_and_a_closed_posters_give_way() {
        let game = create().unwrap();
        let mut poster = bwrapi_client::Mailbox::open(std::process::id()).unwrap();
        let posted: Vec<u64> = (0..1000).map(|_| poster.post(&Request::new(kind::CONFIG)).unwrap()).collect();
        let taken: Vec<u64> = std::iter::from_fn(|| game.take().map(|(id, _)| id)).collect();
        assert_eq!(taken, posted);
        assert!(game.kept().generation > 0);
        for &id in &posted {
            assert_eq!(poster.result(id), Ok(Lookup::Kept((state::PENDING, String::new()))));
        }
        let message = |id: u64| if id == posted[500] { "x".repeat(HELD_MESSAGE_BYTES * 4) } else { id.to_string() };
        for &id in &posted {
            game.finish(id, state::FAILED, &message(id));
        }
        for &id in &posted {
            assert_eq!(poster.result(id), Ok(Lookup::Kept((state::FAILED, message(id)))));
        }

        let take_and_end = |by: &mut bwrapi_client::Mailbox, count: usize| -> Vec<u64> {
            let posted: Vec<u64> = (0..count).map(|_| by.post(&Request::new(kind::CONFIG)).unwrap()).collect();
            for &id in &posted {
                assert_eq!(game.take().map(|(taken, _)| taken), Some(id));
                game.finish(id, state::OK, &id.to_string());
            }
            posted
        };
        let mut closing = bwrapi_client::Mailbox::open(std::process::id()).unwrap();
        let closed = take_and_end(&mut closing, 300);
        drop(closing);
        let unread = take_and_end(&mut poster, 1000);
        assert_eq!(poster.result(closed[0]), Ok(Lookup::Expired), "the unread outcomes of a closed poster gave way");
        assert_eq!(poster.result(*closed.last().unwrap()), Ok(Lookup::Kept((state::OK, closed.last().unwrap().to_string()))));
        for &id in &unread {
            assert_eq!(poster.result(id), Ok(Lookup::Kept((state::OK, id.to_string()))));
        }
    }

    #[test]
    fn a_game_that_gets_an_exited_games_process_id_takes_and_reads_only_its_own_requests() {
        let pid = u32::MAX - std::process::id();
        let long = |text: &str| text.repeat(HELD_MESSAGE_BYTES);
        let exited = open(pid, 1).unwrap();
        let mut stale = bwrapi_client::Mailbox::open(pid).unwrap();
        let old = stale.post(&Request::new(kind::CONFIG)).unwrap();
        assert_eq!(exited.take().map(|(id, _)| id), Some(old));
        exited.finish(old, state::OK, &long("old"));
        assert_eq!(stale.result(old), Ok(Lookup::Kept((state::OK, long("old")))));
        drop(exited);

        let game = open(pid, 2).unwrap();
        let _ = stale.post(&Request::new(kind::CONFIG));
        assert_eq!(game.take().map(|(id, _)| id), None, "a session of the exited game posts nothing to this one");
        assert!(stale.result(old).is_err(), "a session of the exited game reads nothing of this one");
        let mut poster = bwrapi_client::Mailbox::open(pid).unwrap();
        let id = poster.post(&Request::new(kind::CONFIG)).unwrap();
        assert_eq!(id, old);
        assert_eq!(poster.result(id), Ok(Lookup::Pending));
        assert_eq!(game.take().map(|(taken, _)| taken), Some(id));
        assert_eq!(poster.result(id), Ok(Lookup::Kept((state::PENDING, String::new()))));
        game.finish(id, state::FAILED, &long("new"));
        assert_eq!(poster.result(id), Ok(Lookup::Kept((state::FAILED, long("new")))));
    }
}
