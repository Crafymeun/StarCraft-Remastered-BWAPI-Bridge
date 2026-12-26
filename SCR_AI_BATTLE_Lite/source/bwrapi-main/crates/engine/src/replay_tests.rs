use std::sync::Arc;

use bwrapi_layout::Layout;

use crate::fake::{each_layout, encode_pointer, engine, in_game, record, FakeMemory};
use crate::tables::source;

const RECORDER: usize = 0x7000_0000;
const BUFFER: usize = 0x7100_0000;

#[test]
fn the_replay_header_is_read_at_its_file_offsets() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        let mut header = vec![0u8; 0x279];
        header[0] = 1;
        header[1..5].copy_from_slice(&5167u32.to_le_bytes());
        header[0x18..][..5].copy_from_slice(b"title");
        header[0x34..0x38].copy_from_slice(&[128, 0, 96, 0]);
        header[0x39] = 4;
        header[0x3a] = 6;
        header[0x3c..0x40].copy_from_slice(&[2, 0, 1, 0]);
        header[0x48..][..4].copy_from_slice(b"host");
        header[0x61..][..3].copy_from_slice(b"map");
        memory.put_module(layout.replay.header, &header);
        let frame = engine(&memory, source::REPLAY_HEADER).acquire().unwrap();
        let row = frame.replay_header.row(0).unwrap();
        assert_eq!((row.engine, row.frames, row.map_width, row.map_height), (1, 5167, 128, 96));
        assert_eq!((row.slots, row.speed, row.game_type, row.game_sub_type), (4, 6, 2, 1));
        assert_eq!(
            (frame.replay_header.text_of(row.title), frame.replay_header.text_of(row.host), frame.replay_header.text_of(row.map_name)),
            ("title", "host", "map")
        );
    });
}

fn record_stream(layout: &Layout, stream: &[u8], open: bool, last_header: usize, frame: u32) -> Arc<FakeMemory> {
    let recorder = &layout.recorder;
    let memory = in_game(layout, 1);
    memory.put(crate::fake::ROOT + layout.bwgame.frame_count_offset, &frame.to_le_bytes());
    memory.put_module(recorder.object, &encode_pointer(layout, RECORDER));
    let mut object = [0u8; 0x40];
    object[recorder.enabled] = 1;
    object[recorder.buffer..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, BUFFER));
    object[recorder.used..][..4].copy_from_slice(&(stream.len() as u32).to_le_bytes());
    object[recorder.open_frame..][..layout.pointer_bytes].copy_from_slice(&encode_pointer(layout, if open { BUFFER + last_header + 5 } else { 0 }));
    memory.put(RECORDER, &object);
    memory.put(BUFFER, stream);
    memory
}

#[test]
fn replay_commands_come_from_the_offset_a_reader_names() {
    each_layout(|layout| {
        let mut stream = record(10, &[0, 0x18, 1, 0x1f, 7, 0]);
        let second = stream.len();
        stream.extend(record(11, &[2, 0x19]));
        let third = stream.len();
        stream.extend(record(12, &[3, 0x18]));
        stream[third + 4] = 0xff;
        let memory = record_stream(layout, &stream, true, third, 12);
        let mut engine = engine(&memory, 0);
        let mut out = [0; 256];
        let (written, next) = engine.replay_commands(0, &mut out).unwrap().unwrap();
        assert_eq!(next, third);
        let entry = |frame: u32, slot: u8, command: &[u8]| [&frame.to_le_bytes()[..], &[slot, command.len() as u8], command].concat();
        let expected = [entry(10, 0, &[0x18]), entry(10, 1, &[0x1f, 7, 0]), entry(11, 2, &[0x19])].concat();
        assert_eq!(&out[..written], &expected[..]);
        memory.patch(crate::fake::ROOT + layout.bwgame.frame_count_offset, &13u32.to_le_bytes());
        let (late, last) = engine.replay_commands(third, &mut out).unwrap().unwrap();
        assert_eq!((&out[..late], last), (&entry(12, 3, &[0x18])[..], stream.len()));
        memory.patch(crate::fake::ROOT + layout.bwgame.frame_count_offset, &12u32.to_le_bytes());
        let (written, next) = engine.replay_commands(second, &mut out).unwrap().unwrap();
        assert_eq!((&out[..written], next), (&entry(11, 2, &[0x19])[..], third));
        assert_eq!(engine.replay_commands(next, &mut out).unwrap().unwrap(), (0, third));
        let (written, next) = engine.replay_commands(0, &mut out[..15]).unwrap().unwrap();
        assert_eq!((written, next), (0, 0));
        assert_eq!(engine.replay_commands(third + 1, &mut out).unwrap(), None);
    });
}

#[test]
fn a_frame_split_over_records_is_not_handed_out_in_parts() {
    each_layout(|layout| {
        let mut stream = record(9, &[0, 0x18]);
        let second = stream.len();
        stream.extend(record(10, &[1, 0x18]));
        stream.extend(record(10, &[2, 0x18]));
        let third = stream.len();
        stream.extend(record(12, &[3, 0x18]));
        stream[third + 4] = 0xff;
        let memory = record_stream(layout, &stream, true, third, 12);
        let mut engine = engine(&memory, 0);
        let mut out = [0; 20];
        assert_eq!(engine.replay_commands(0, &mut out).unwrap().unwrap(), (7, second));
        let mut out = [0; 64];
        assert_eq!(engine.replay_commands(second, &mut out).unwrap().unwrap(), (14, third));
    });
}

#[test]
fn a_replay_gives_the_commands_the_game_has_played() {
    each_layout(|layout| {
        let mut stream = record(10, &[0, 0x18]);
        stream.extend(record(20, &[1, 0x18]));
        let memory = record_stream(layout, &stream, false, 0, 15);
        memory.patch(RECORDER + layout.recorder.enabled, &[0]);
        let mut engine = engine(&memory, 0);
        let mut out = [0; 64];
        let (written, next) = engine.replay_commands(0, &mut out).unwrap().unwrap();
        assert_eq!((written, next), (7, 7));
        memory.patch(crate::fake::ROOT + layout.bwgame.frame_count_offset, &20u32.to_le_bytes());
        assert_eq!(engine.replay_commands(next, &mut out).unwrap().unwrap(), (7, stream.len()));
        memory.patch(crate::fake::ROOT + layout.bwgame.frame_count_offset, &15u32.to_le_bytes());
        assert_eq!(engine.replay_commands(stream.len(), &mut out).unwrap(), None, "the replay was sought back");
        assert_eq!(engine.replay_commands(7, &mut out).unwrap().unwrap(), (0, 7));
    });
}
