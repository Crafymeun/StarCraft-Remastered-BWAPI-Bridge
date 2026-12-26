//! Typed lines come from the chat dialog handler; received lines are read from the replay recorder at each frame boundary.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;

use bwrapi_engine::decode::scalars::read_current_player_id_cluster;
use bwrapi_engine::decode::text::decode;
use bwrapi_engine::recorder::{for_records, view};
use bwrapi_layout::bwgame::{BWGAME_CHAT_TEXT_BYTES, CURRENT_PLAYER_ID_CLUSTER_BYTES};
use bwrapi_layout::packet::CHAT;
use bwrapi_layout::{ChatLayout, Layout};
use bwrapi_memory::{InProcessMemory, ProcessMemory, ProcessMemoryExt};
pub use bwrapi_protocol::chat::{chat_kind, ChatLine};
use bwrapi_protocol::overlay::{ChatRing, CHAT_BYTES};

/// One queue per capturing session, which keeps every line until the session takes it; with none, typed lines go to
/// the game as usual.
static READERS: Mutex<Vec<(usize, VecDeque<ChatLine>)>> = Mutex::new(Vec::new());

static CAPTURE: AtomicBool = AtomicBool::new(false);

fn readers() -> std::sync::MutexGuard<'static, Vec<(usize, VecDeque<ChatLine>)>> {
    crate::lock(&READERS)
}

pub(crate) fn capturing() -> bool {
    CAPTURE.load(Relaxed)
}

pub(crate) fn set_capture(owner: usize, enable: bool) {
    let mut readers = readers();
    match (readers.iter().position(|(reader, _)| *reader == owner), enable) {
        (None, true) => readers.push((owner, VecDeque::new())),
        (Some(at), false) => {
            readers.remove(at);
        }
        _ => {}
    }
    CAPTURE.store(!readers.is_empty(), Relaxed);
}

// A ring of another process's session takes any line whole even when it holds the longest one before it.
const _: () = assert!(CHAT_BYTES >= 2 * ChatRing::bytes_of(4 * BWGAME_CHAT_TEXT_BYTES));

pub(crate) fn push(mut line: ChatLine) {
    line.text = decode(&line.text).into_owned().into_bytes();
    for (_, queue) in readers().iter_mut() {
        queue.push_back(line.clone());
    }
    crate::outside::wake();
}

pub fn next(owner: usize) -> Option<ChatLine> {
    readers().iter_mut().find(|(reader, _)| *reader == owner)?.1.pop_front()
}

/// Hands `owner`'s lines in order to `put` while it takes them; the first it does not take stays the next.
pub(crate) fn hand(owner: usize, mut put: impl FnMut(&ChatLine) -> bool) {
    let mut readers = readers();
    let Some((_, queue)) = readers.iter_mut().find(|(reader, _)| *reader == owner) else { return };
    while queue.front().is_some_and(&mut put) {
        queue.pop_front();
    }
}

pub(crate) fn waiting(owner: usize) -> bool {
    readers().iter().any(|(reader, queue)| *reader == owner && !queue.is_empty())
}

/// BWAPI reports only other players' lines as received.
pub fn chat_line(command: &[u8], local: Option<u32>) -> Option<ChatLine> {
    if command.first() != Some(&CHAT) {
        return None;
    }
    let player = u32::from(*command.get(1)?);
    if Some(player) == local {
        return None;
    }
    let text = command.get(2..)?;
    let text = &text[..text.iter().position(|byte| *byte == 0).unwrap_or(text.len())];
    (!text.is_empty()).then(|| ChatLine { kind: chat_kind::RECEIVED, player, text: text.to_vec() })
}

const MAX_CONTROLS: usize = 64;

/// Reads go through `memory` outside the frame read scope, so a pointer the game just freed fails the read instead of faulting.
pub(crate) fn typed_line(memory: &InProcessMemory, layout: &Layout, chat: &ChatLayout) -> Option<Vec<u8>> {
    let pointer = |address: usize| memory.pointer_at(address, layout.pointer_bytes);
    if memory.module_u8(layout.scalars.chat_box_mode_offset).ok()? == 0 {
        return None;
    }
    let dialog = memory.module_pointer(chat.dialog, layout.pointer_bytes)?;
    let mut control = pointer(dialog.checked_add(layout.dialogs.dialog_first_control)?);
    for _ in 0..MAX_CONTROLS {
        let at = control?;
        if memory.u16_at(at.checked_add(layout.dialogs.control_id)?).ok()? == chat.text_box_id {
            let data = pointer(at.checked_add(layout.dialogs.control_text)?)?;
            let length = memory.word_at(at.checked_add(chat.control_text_length)?, layout.pointer_bytes).ok()?;
            let mut text = vec![0; length.min(BWGAME_CHAT_TEXT_BYTES)];
            memory.read_into(data, &mut text).ok()?;
            return Some(text);
        }
        control = pointer(at.checked_add(layout.dialogs.control_next)?);
    }
    None
}

fn local_player(memory: &InProcessMemory, layout: &Layout) -> Option<u32> {
    let at = memory.main_module().range_address(layout.scalars.current_player_id_cluster_offset, CURRENT_PLAYER_ID_CLUSTER_BYTES)?;
    let mut raw = [0; CURRENT_PLAYER_ID_CLUSTER_BYTES];
    memory.read_into(at, &mut raw).ok()?;
    read_current_player_id_cluster(&raw).map(u32::from)
}

/// Spreads the lines of a long stretch of records, as when capture starts late in a replay, over frame boundaries; the
/// rest is taken at the next poll.
const LINES_PER_POLL: usize = 500;

#[derive(Default)]
pub(crate) struct ChatWatch {
    offset: Option<usize>,
    window: Vec<u8>,
}

impl ChatWatch {
    pub(crate) fn poll(&mut self, memory: &InProcessMemory, layout: &Layout, frame: Option<u32>) {
        let (true, Some(frame)) = (capturing(), frame) else {
            *self = Self::default();
            return;
        };
        let Some(stream) = view(memory, layout) else { return };
        // A replay has no local player: every line is another player's.
        let local = stream.recording.then(|| local_player(memory, layout)).flatten();
        // A match that stepped back reopens its last record: what was read of it waits until the frame passes it again,
        // and records written anew over a shortened stream are read again.
        let closed = stream.closed(frame);
        let from = match self.offset {
            Some(offset) if offset > closed && offset <= stream.used => return,
            Some(offset) => offset.min(closed),
            None => 0,
        };
        let mut pushed = 0;
        self.offset = for_records(memory, &stream, frame, from, &mut self.window, |record| {
            if pushed >= LINES_PER_POLL {
                return false;
            }
            for (_, command) in record.commands() {
                if let Some(line) = chat_line(command, local) {
                    push(line);
                    pushed += 1;
                }
            }
            true
        })
        .ok()
        .or(self.offset);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(player: u8, text: &[u8]) -> Vec<u8> {
        let mut command = vec![CHAT, player];
        command.extend_from_slice(text);
        command.resize(82, 0);
        command
    }

    fn line(text: &[u8]) -> ChatLine {
        ChatLine { kind: chat_kind::SENT, player: u32::MAX, text: text.to_vec() }
    }

    /// One test: the sessions' queues are process-wide.
    #[test]
    fn each_capturing_session_keeps_its_own_lines_and_capture_ends_with_the_last() {
        assert!(!capturing());
        set_capture(1, true);
        set_capture(2, true);
        assert!(capturing());
        push(line(b"first"));
        assert_eq!(next(1), Some(line(b"first")));
        set_capture(1, false);
        assert!(capturing());
        assert_eq!(next(1), None);
        assert_eq!(next(2), Some(line(b"first")));
        set_capture(2, false);
        assert!(!capturing());
        push(line(b"dropped"));
        assert_eq!(next(2), None);

        set_capture(3, true);
        for index in 0..5000 {
            push(line(index.to_string().as_bytes()));
        }
        assert_eq!(next(3), Some(line(b"0")), "a session that does not take its lines keeps them all");
        let mut handed = Vec::new();
        hand(3, |line| {
            handed.push(line.text.clone());
            handed.len() < 3
        });
        assert_eq!(handed, [b"1".to_vec(), b"2".to_vec(), b"3".to_vec()]);
        assert_eq!(next(3), Some(line(b"3")), "the line put did not take stays the next");
        assert!(waiting(3));
        set_capture(3, false);
        assert!(!waiting(3));
    }

    #[test]
    fn chat_commands_carry_their_player_and_text() {
        let line = chat_line(&chat(3, b"gl hf"), Some(0)).unwrap();
        assert_eq!((line.kind, line.player, line.text.as_slice()), (chat_kind::RECEIVED, 3, &b"gl hf"[..]));
        let line = chat_line(&chat(1, b"gg\0\0"), None).unwrap();
        assert_eq!(line.text, b"gg");
        assert_eq!(chat_line(&[0x18], None), None);
        assert_eq!(chat_line(&chat(0, b"own line"), Some(0)), None);
        assert_eq!(chat_line(&chat(2, b"\0"), None), None);
    }
}
