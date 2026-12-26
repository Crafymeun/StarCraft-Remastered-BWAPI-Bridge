use std::ffi::c_char;

use super::{guarded, invalid, message, platform, status, write_sized, BwrSession, BwrStatus};

constants! {
    /// `BwrChat.kind` values; 0 is no line.
    /// - `SENT`: A line the local player typed, kept instead of sent.
    /// - `RECEIVED`: A line the game recorded as received.
    pub const CHAT_KINDS: [(&str, u32); 2] = {
        use bwrapi_protocol::chat::chat_kind::*;
        [("SENT", SENT), ("RECEIVED", RECEIVED)]
    };
}

abi_struct! {
    /// Who a chat line from `bwr_chat_next` is of; the call writes its text to the caller's buffer.
    #[repr(C)]
    pub struct BwrChat {
        /// The caller's `sizeof(BwrChat)`, set before the call; the call sets it
        /// to the bytes it wrote (see `bwr_abi_version`).
        pub size: u32,
        /// `BWR_CHAT_*`; 0 when no line waits.
        #[csharp = "BwrChatKind"]
        pub kind: u32,
        /// The game player number a received line came from; `UINT32_MAX` for a
        /// sent line.
        pub player: u32,
    }
}

extensible!(BwrChat, player);

export! {
    /// Turns the in-game chat capture on (`enable` 1) or off (0) for `session`,
    /// from `bwr_open_self` or, through the in-game DLL, `bwr_open`. While some session has it on, a line the
    /// local player types into the chat box is not sent but kept, and the lines the
    /// game records as received are kept with their sending player; each session
    /// that has it on takes every line with `bwr_chat_next`. With no session
    /// capturing, typed lines are sent as usual. Turning it off, or closing the
    /// session, drops the session's lines that were not taken.
    /// Every line the player types is kept, a window command such as `/wmode` among them.
    /// The game keeps the lines of a `bwr_open` session until it takes them, however many.
    /// Fails with `BWR_UNSUPPORTED` for a `bwr_open_self` session in a process
    /// that runs no frame hook, with `BWR_NO_DLL` for a `bwr_open` session of a game without the in-game DLL of this
    /// build, and with `BWR_INVALID` for an `enable` above 1.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_chat_capture(session: *mut BwrSession, enable: u32) -> BwrStatus {
        guarded(session, |session| {
            if enable > 1 {
                return invalid(session, "enable is 0 or 1");
            }
            platform::capture_chat(session, enable == 1)
        })
    }
}

export! {
    /// Takes the oldest chat line `session` kept: its kind and player into `*out`, its text (UTF-8) into `buffer` and the
    /// text's length into `*out_length` (see Text in the overview). `out->size` is set before the call (see
    /// `bwr_abi_version`). A line is taken whole or not at all: one whose text does not fit (`*out_length` is `capacity` or
    /// more) writes no text and stays the next line, so a call with a bigger buffer gets it. `out->kind` is 0,
    /// `*out_length` 0 and `buffer` empty when no line waits, and for a session that captures nothing. Fails with
    /// `BWR_INVALID` for a NULL `out` or `out_length`, a `size` below the `BwrChat` of ABI 1.0 or a NULL `buffer` with a
    /// `capacity` above 0.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out` is valid for one write, `buffer` for `capacity` bytes of
    /// writes and `out_length` for one write.
    pub unsafe extern "C" fn bwr_chat_next(
        session: *mut BwrSession,
        #[csharp = "ref BwrChat chat"] out: *mut BwrChat,
        buffer: *mut c_char,
        capacity: u32,
        out_length: *mut u32,
    ) -> BwrStatus {
        guarded(session, |session| {
            if out.is_null() || out_length.is_null() || (buffer.is_null() && capacity != 0) {
                return invalid(session, "out and out_length must not be NULL, nor buffer with a capacity");
            }
            if session.chat.is_none() {
                session.chat = platform::next_chat(session);
            }
            let (kind, player, length) = match &session.chat {
                Some((kind, player, text)) => (*kind, *player, text.len()),
                None => (0, u32::MAX, 0),
            };
            if !write_sized(out, BwrChat { size: 0, kind, player }) {
                return invalid(session, "BwrChat.size is below the BwrChat of ABI 1.0: set it to sizeof(BwrChat)");
            }
            *out_length = u32::try_from(length).unwrap_or(u32::MAX);
            if length < capacity as usize {
                let text = session.chat.take().map(|(_, _, text)| text).unwrap_or_default();
                std::ptr::copy_nonoverlapping(text.as_ptr(), buffer.cast::<u8>(), text.len());
                *buffer.add(text.len()) = 0;
            }
            BwrStatus::Ok
        })
    }
}

/// Holds the entries of any one record of the stream: at most 255 bytes of (slot, command) pairs of 2 bytes or more,
/// each 5 bytes longer as an entry.
const REPLAY_COMMANDS_MIN_CAPACITY: u32 = 1024;

export! {
    /// Copies the commands of the match's replay stream, from the stream offset `from_offset` on, into `buffer`: the
    /// commands the game recorded, every player's, or in a replay the commands it has played. Needs no subscription and
    /// does not touch the game thread.
    ///
    /// The stream starts at offset 0 with the match, and each reader keeps the offset it is at: the `*out_next_offset`
    /// of its last call, 0 before the first. Only commands of game frames the game has finished are copied, as many as
    /// `capacity` holds, so no command is handed out twice or missed, whatever other readers do. `capacity` is at least
    /// 1024, which holds every record the game writes to the stream. A frame's commands are handed out together when
    /// they fit; a frame with more than `capacity` holds, which the game writes as several records, comes in parts over
    /// the next calls, in order.
    ///
    /// An entry is, little endian and packed: `u32` game frame, `u8` slot of the player that gave the command in the
    /// game's network layer, `u8` length, then `length` bytes of the command as the replay file holds it, the id
    /// first. `*out_written` is the bytes copied and `*out_next_offset` the offset to ask from next; with no new frame
    /// the call writes nothing and returns the same offset.
    ///
    /// A `from_offset` past the end of the stream means a new match began: the call writes nothing and sets
    /// `*out_next_offset` to 0, so the reader reads the new match from its start. A replay's stream ends at the
    /// commands of the frames it has played, so a replay sought back shows as a new match to a reader that read ahead
    /// of it.
    ///
    /// Fails with `BWR_INVALID` for a NULL pointer or a smaller `capacity`, with `BWR_NOT_IN_GAME` outside a match,
    /// `BWR_TIMEOUT` when the game's buffer could not be read just now (call again), `BWR_GONE` when the process
    /// exited and `BWR_FAILED` when its memory cannot be read.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `buffer` is valid for
    /// `capacity` bytes of writes; `out_written` and `out_next_offset` are valid for
    /// one write each.
    pub unsafe extern "C" fn bwr_replay_commands(
        session: *mut BwrSession,
        from_offset: u64,
        buffer: *mut u8,
        capacity: u32,
        out_written: *mut u32,
        out_next_offset: *mut u64,
    ) -> BwrStatus {
        guarded(session, |session| {
            if buffer.is_null() || out_written.is_null() || out_next_offset.is_null() || capacity < REPLAY_COMMANDS_MIN_CAPACITY {
                return invalid(session, "buffer and the outputs must not be NULL and capacity must be at least 1024");
            }
            *out_written = 0;
            *out_next_offset = from_offset;
            let Ok(from) = usize::try_from(from_offset) else {
                *out_next_offset = 0;
                return BwrStatus::Ok;
            };
            match session.engine.replay_commands(from, std::slice::from_raw_parts_mut(buffer, capacity as usize)) {
                Ok(Some((written, next))) => {
                    *out_written = written as u32;
                    *out_next_offset = next as u64;
                    BwrStatus::Ok
                }
                Ok(None) => {
                    *out_next_offset = 0;
                    BwrStatus::Ok
                }
                Err(error) => {
                    session.error = message(&error);
                    status(&error)
                }
            }
        })
    }
}
