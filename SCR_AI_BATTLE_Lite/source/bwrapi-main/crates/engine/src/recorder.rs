//! Record: `u32` frame, `u8` size, then `size` bytes of (storm slot, command) pairs; a frame over 254 bytes continues in another header of the same frame.
//! The last record is open: it ends at the written bytes and its size byte is filled in when the next starts.
//! While a replay plays nothing records and the buffer holds the whole replay's stream.

use bwrapi_layout::packet::RECORD_HEADER_BYTES;
use bwrapi_layout::{command_length, read_pointer, Layout};
use bwrapi_memory::{MemoryError, ProcessMemory, ProcessMemoryExt};

const CHUNK: usize = 1 << 16;

pub struct RecorderView {
    pub buffer: usize,
    pub used: usize,
    open: Option<(usize, u32)>,
    pub recording: bool,
}

impl RecorderView {
    /// Bytes of records no later write changes.
    pub fn closed(&self, frame: u32) -> usize {
        match self.open {
            Some((header, at)) if self.recording && at >= frame => header,
            _ => self.used,
        }
    }
}

const TAIL_MAX: usize = 0x20;
const _: () = assert!(tail_bytes(&Layout::X64) <= TAIL_MAX && tail_bytes(&Layout::X86) <= TAIL_MAX);

const fn tail_bytes(layout: &Layout) -> usize {
    layout.recorder.open_frame + layout.pointer_bytes - layout.recorder.enabled
}

pub fn view(memory: &dyn ProcessMemory, layout: &Layout) -> Option<RecorderView> {
    let recorder = layout.recorder;
    let width = layout.pointer_bytes;
    let object = memory.module_pointer(recorder.object, width)?;
    let mut tail = [0; TAIL_MAX];
    memory.read_into(object.checked_add(recorder.enabled)?, &mut tail[..tail_bytes(layout)]).ok()?;
    let field = |offset: usize| offset.checked_sub(recorder.enabled);
    let buffer = read_pointer(&tail, field(recorder.buffer)?, width).filter(|buffer| *buffer != 0)?;
    let used_at = field(recorder.used)?;
    let used = u32::from_le_bytes(tail.get(used_at..used_at + 4)?.try_into().ok()?) as usize;
    let open = read_pointer(&tail, field(recorder.open_frame)?, width)?;
    let recording = *tail.get(field(recorder.enabled)?)? != 0;
    let open_header = open.checked_sub(buffer).and_then(|open| open.checked_sub(RECORD_HEADER_BYTES)).filter(|open| *open < used);
    let open = open_header.filter(|_| recording).and_then(|header| {
        let mut frame = [0; 4];
        memory.read_into(buffer.checked_add(header)?, &mut frame).ok()?;
        Some((header, u32::from_le_bytes(frame)))
    });
    Some(RecorderView { buffer, used, open, recording })
}

pub struct Record<'a> {
    pub frame: u32,
    body: &'a [u8],
}

impl Record<'_> {
    pub fn bytes(&self) -> usize {
        RECORD_HEADER_BYTES + self.body.len()
    }

    pub fn commands(&self) -> impl Iterator<Item = (u8, &[u8])> {
        let mut rest = self.body;
        std::iter::from_fn(move || {
            let (&slot, &id) = (rest.first()?, rest.get(1)?);
            let length = command_length(id, rest.get(2).copied().unwrap_or(0))?;
            let command = rest.get(1..1 + length)?;
            rest = &rest[1 + length..];
            Some((slot, command))
        })
    }
}

fn records(bytes: &[u8], frame: u32) -> impl Iterator<Item = Record<'_>> {
    let mut rest = bytes;
    std::iter::from_fn(move || {
        let header = rest.get(..RECORD_HEADER_BYTES)?;
        let at = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let body = rest.get(RECORD_HEADER_BYTES..RECORD_HEADER_BYTES + usize::from(header[4]))?;
        let record = Record { frame: at, body };
        rest = &rest[record.bytes()..];
        (at <= frame).then_some(record)
    })
}

/// A record `each` refuses is left for the next call; fails when `from` is past the closed end or the stream cannot be read.
pub fn for_records(
    memory: &dyn ProcessMemory,
    view: &RecorderView,
    frame: u32,
    mut from: usize,
    window: &mut Vec<u8>,
    mut each: impl FnMut(&Record) -> bool,
) -> Result<usize, MemoryError> {
    let closed = view.closed(frame);
    if from > closed {
        return Err(MemoryError::OutOfRange);
    }
    loop {
        window.resize((closed - from).min(CHUNK), 0);
        if !window.is_empty() {
            let at = view.buffer.checked_add(from).ok_or(MemoryError::InvalidRead { address: view.buffer, size: window.len() })?;
            memory.read_into(at, window)?;
        }
        // An open record's size byte is unwritten; past its frame it runs to the written end.
        if let Some((header, _)) = view.open.filter(|_| closed == view.used) {
            if let Some(size) = (header + RECORD_HEADER_BYTES - 1).checked_sub(from).and_then(|at| window.get_mut(at)) {
                *size = (view.used - header - RECORD_HEADER_BYTES) as u8;
            }
        }
        let mut taken = 0;
        for record in records(window, frame) {
            if !each(&record) {
                return Ok(from + taken);
            }
            taken += record.bytes();
        }
        if taken == 0 {
            return Ok(from);
        }
        from += taken;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::record;
    use bwrapi_layout::packet;
    use bwrapi_memory::{InProcessMemory, ProcessModule};

    fn commands(bytes: &[u8], frame: u32) -> Vec<(u32, u8, Vec<u8>)> {
        records(bytes, frame)
            .flat_map(|record| record.commands().map(|(slot, command)| (record.frame, slot, command.to_vec())).collect::<Vec<_>>())
            .collect()
    }

    #[test]
    fn records_walk_command_by_command() {
        let mut buffer = record(0x22e0, &[0x00, packet::SELECT_EXTENDED, 0x01, 0x11, 0x2d, 0x00, 0x00]);
        buffer.extend(record(0x22ec, &[0x01, packet::TRAIN, 0x07, 0x00, 0x02, 0x18]));
        assert_eq!(
            commands(&buffer, u32::MAX),
            vec![
                (0x22e0, 0x00, vec![packet::SELECT_EXTENDED, 0x01, 0x11, 0x2d, 0x00, 0x00]),
                (0x22ec, 0x01, vec![packet::TRAIN, 0x07, 0x00]),
                (0x22ec, 0x02, vec![0x18]),
            ]
        );
    }

    #[test]
    fn a_record_that_is_cut_off_is_not_walked() {
        let buffer = record(20, &[0x00, 0x18, 0x01, 0x18]);
        assert_eq!(commands(&buffer[..buffer.len() - 1], u32::MAX).len(), 0);
        assert_eq!(commands(&buffer, u32::MAX).len(), 2);
    }

    #[test]
    fn a_command_the_rules_do_not_cover_ends_its_record() {
        let mut buffer = record(50, &[0x00, 0x18, 0x03, 0x00, 0x18, 0x00, 0x19]);
        buffer.extend(record(51, &[0x01, 0x19]));
        assert_eq!(commands(&buffer, u32::MAX), vec![(50, 0x00, vec![0x18]), (51, 0x01, vec![0x19])]);
    }

    #[test]
    fn a_variable_length_command_takes_its_length_from_the_stream() {
        let buffer = record(60, &[0x00, 0x09, 0x03, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]);
        assert_eq!(commands(&buffer, u32::MAX), vec![(60, 0x00, vec![0x09, 0x03, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff])]);
    }

    #[test]
    fn records_after_the_game_frame_are_left() {
        let mut buffer = record(10, &[0x00, 0x18]);
        buffer.extend(record(20, &[0x01, 0x18]));
        buffer.extend(record(30, &[0x02, 0x18]));
        assert_eq!(commands(&buffer, 25).len(), 2);
        assert_eq!(commands(&buffer, 5).len(), 0);
    }

    #[test]
    fn a_reader_keeps_its_own_offset() {
        let mut buffer = record(10, &[0x00, 0x18]);
        buffer.extend(record(20, &[0x01, 0x18]));
        let memory = InProcessMemory::with_module(ProcessModule { base_address: 0, size: usize::MAX });
        let view = RecorderView { buffer: buffer.as_ptr() as usize, used: buffer.len(), open: Some((7, 20)), recording: true };
        let mut window = Vec::new();
        let mut take = |frame, from, limit: usize| {
            let mut frames = Vec::new();
            let next = for_records(&memory, &view, frame, from, &mut window, |record| {
                frames.push(record.frame);
                frames.len() <= limit
            });
            (frames, next.ok())
        };
        // The open record waits while the game stands at its frame; its size byte is not written.
        buffer[11] = 0xf0;
        assert_eq!(take(20, 0, 9), (vec![10], Some(7)));
        assert_eq!(take(21, 0, 9), (vec![10, 20], Some(14)));
        assert_eq!(take(21, 7, 9), (vec![20], Some(14)));
        assert_eq!(take(21, 0, 0), (vec![10], Some(0)));
        assert_eq!(take(21, 15, 9), (vec![], None));
        assert_eq!(take(21, 14, 9), (vec![], Some(14)));
    }
}
