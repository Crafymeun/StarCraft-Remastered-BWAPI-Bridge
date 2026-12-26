use std::sync::Arc;

use bwrapi_layout::Layout;

use crate::columns::Cell;
use crate::fake::{each_layout, encode_pointer, engine, in_game, Shared};
use crate::read::rules::{dat_format, dat_source};
use crate::tables::{source, TABLES};
use crate::{read_dat_files, Columns, Frame};

const DATA: usize = 0x6000_0000;

#[test]
fn sound_effect_names_come_from_the_entry_or_the_heap() {
    each_layout(|layout| {
        let sound = &layout.sound;
        let memory = in_game(layout, 1);
        let entries = DATA;
        let heap = DATA + 0x1000;
        let mut table = vec![0u8; 2 * sound.entry_bytes];
        // A string is its data pointer and length, then the capacity and 16 inline bytes.
        let width = layout.pointer_bytes;
        let inline = entries + sound.name_offset + 3 * width;
        table[sound.name_offset..][..width].copy_from_slice(&encode_pointer(layout, inline));
        table[sound.name_offset + width..][..width].copy_from_slice(&encode_pointer(layout, 8));
        table[sound.name_offset + 3 * width..][..8].copy_from_slice(b"SND_NONE");
        let second = sound.entry_bytes + sound.name_offset;
        table[second..][..width].copy_from_slice(&encode_pointer(layout, heap));
        table[second + width..][..width].copy_from_slice(&encode_pointer(layout, 24));
        memory.put(entries, &table);
        memory.put(heap, b"announcers|HeyJini|zerg\0");
        memory.put_module(sound.table, &encode_pointer(layout, entries));
        memory.put_module(sound.count, &encode_pointer(layout, 2));
        let frame = engine(&memory, source::SOUND_EFFECTS).acquire().unwrap();
        assert_eq!(frame.shared.sound_effects.id, [0, 1]);
        assert_eq!(frame.shared.sound_effects.text_of(frame.shared.sound_effects.name[0]), "SND_NONE");
        assert_eq!(frame.shared.sound_effects.text_of(frame.shared.sound_effects.name[1]), "announcers|HeyJini|zerg");
    });
}

fn descriptor(layout: &Layout, destination: usize, width: u32, count: u32) -> Vec<u8> {
    let at = layout.pointer_bytes;
    let mut raw = vec![0; layout.dat.descriptor_bytes];
    raw[..at].copy_from_slice(&encode_pointer(layout, destination));
    raw[at..at + 4].copy_from_slice(&width.to_le_bytes());
    raw[at + 4..at + 8].copy_from_slice(&count.to_le_bytes());
    raw
}

#[test]
fn dat_columns_take_their_lane_start_row_and_width_from_the_descriptors() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        let dat = &layout.dat;
        let mut descriptors = vec![0u8; 54 * dat.descriptor_bytes];
        let mut put = |index: usize, bytes: Vec<u8>| descriptors[index * dat.descriptor_bytes..][..dat.descriptor_bytes].copy_from_slice(&bytes);
        // subunit1 is declared wider than its column; the placement box interleaves width and height.
        memory.put(DATA, &(0..228).map(|row| row as u8).collect::<Vec<_>>());
        put(0, descriptor(layout, DATA, 1, 228));
        let infestation: Vec<u8> = (0..96u16).flat_map(|row| (1000 + row).to_le_bytes()).collect();
        memory.put(DATA + 0x1000, &infestation);
        put(3, descriptor(layout, DATA + 0x1000, 2, 96));
        let placement: Vec<u8> = (0..228u16).flat_map(|row| [row, row + 500]).flat_map(|word| word.to_le_bytes()).collect();
        memory.put(DATA + 0x2000, &placement);
        put(36, descriptor(layout, DATA + 0x2000, 2, 456));
        memory.put(DATA + 0x4000, &vec![0u8; 228 * 4]);
        put(1, descriptor(layout, DATA + 0x4000, 4, 228));
        memory.put_module(dat.units, &descriptors);

        let frame = engine(&memory, source::DAT_UNITS).acquire().unwrap();
        let units = &frame.shared.dat_units;
        assert_eq!(units.flingy.len(), 228);
        assert_eq!((units.flingy[0], units.flingy[227]), (0, 227));
        assert_eq!(units.infestation[105], u16::UNKNOWN);
        assert_eq!((units.infestation[106], units.infestation[201]), (1000, 1095));
        assert_eq!(units.infestation[202], u16::UNKNOWN);
        assert_eq!((units.placement_width[7], units.placement_height[7]), (7, 507));
        assert_eq!(units.subunit1[7], u16::UNKNOWN);
        assert_eq!(units.hit_points[0], u32::UNKNOWN);
    });
}

#[test]
fn a_written_dat_cell_is_found_through_the_descriptors_and_read_again() {
    each_layout(|layout| {
        let memory = in_game(layout, 1);
        let dat = &layout.dat;
        let mut descriptors = vec![0u8; 54 * dat.descriptor_bytes];
        let mut put = |index: usize, bytes: Vec<u8>| descriptors[index * dat.descriptor_bytes..][..dat.descriptor_bytes].copy_from_slice(&bytes);
        put(0, descriptor(layout, DATA, 1, 228));
        put(3, descriptor(layout, DATA + 0x1000, 2, 96));
        put(36, descriptor(layout, DATA + 0x2000, 2, 456));
        memory.put(DATA, &vec![0u8; 228]);
        memory.put(DATA + 0x1000, &[0u8; 192]);
        memory.put(DATA + 0x2000, &vec![0u8; 912]);
        memory.put_module(dat.units, &descriptors);
        let shared = Shared(Arc::clone(&memory));
        let cell = |column, row| crate::dat_cell(&shared, layout, source::DAT_UNITS, column, row);
        assert_eq!(cell(0, 5), Ok(crate::DatCell { address: DATA + 5, bytes: 1 }));
        assert_eq!(cell(3, 105), Err(crate::DatCellError::Rejected));
        assert_eq!(cell(3, 106), Ok(crate::DatCell { address: DATA + 0x1000, bytes: 2 }));
        assert_eq!(cell(37, 7), Ok(crate::DatCell { address: DATA + 0x2000 + (7 * 2 + 1) * 2, bytes: 2 }));
        assert_eq!(cell(0, 228), Err(crate::DatCellError::Rejected));
        assert_eq!(cell(1, 0), Err(crate::DatCellError::Unavailable));
        assert_eq!(cell(59, 0), Err(crate::DatCellError::Rejected));
        assert_eq!(crate::dat_cell(&shared, layout, source::DAT_WEAPONS, 0, 0), Err(crate::DatCellError::Unavailable));
        assert_eq!(crate::dat_cell(&shared, layout, source::TERRAIN, 0, 0), Err(crate::DatCellError::Rejected));

        let mut engine = engine(&memory, source::DAT_UNITS);
        assert_eq!(engine.acquire().unwrap().shared.dat_units.flingy[5], 0);
        memory.patch(DATA + 5, &[77]);
        memory.patch(crate::fake::ROOT + layout.bwgame.frame_count_offset, &8u32.to_le_bytes());
        assert_eq!(engine.acquire().unwrap().shared.dat_units.flingy[5], 0);
        engine.reread(source::DAT_UNITS);
        memory.patch(crate::fake::ROOT + layout.bwgame.frame_count_offset, &9u32.to_le_bytes());
        assert_eq!(engine.acquire().unwrap().shared.dat_units.flingy[5], 77);
    });
}

#[test]
fn a_dat_write_names_a_cell_of_a_dat_table_and_a_value_of_its_width() {
    use crate::check_dat_write;
    use crate::command::{game_command_kind::SET_DAT, UnitCommand};
    use crate::tables::source;
    let game = |kind, x, y| UnitCommand { kind, x, y, ..UnitCommand::default() };
    let dat = |table, column, row, value| UnitCommand { type_id: table, slot: column, ..game(SET_DAT, row, value) };
    let units = source::DAT_UNITS.trailing_zeros();
    let orders = source::DAT_ORDERS.trailing_zeros();
    assert_eq!(check_dat_write(&dat(units, 45, 0, 100)), Ok(()));
    assert_eq!(check_dat_write(&dat(units, 22, 227, -1)), Ok(()));
    assert_eq!(check_dat_write(&dat(units, 58, 0, 65535)), Ok(()));
    assert!(check_dat_write(&dat(units, 59, 0, 0)).is_err());
    assert!(check_dat_write(&dat(units - 1, 0, 0, 0)).is_err());
    assert!(check_dat_write(&dat(orders + 1, 0, 0, 0)).is_err());
    assert_eq!(check_dat_write(&dat(orders, 18, 0, 0)), Ok(()));
    assert!(check_dat_write(&dat(orders, 19, 0, 0)).is_err());
    assert!(check_dat_write(&dat(units, 45, -1, 0)).is_err());
    assert_eq!(check_dat_write(&dat(units, 0, 0, 255)), Ok(()));
    assert!(check_dat_write(&dat(units, 0, 0, 256)).is_err());
    assert!(check_dat_write(&dat(units, 0, 0, -1)).is_err());
    assert_eq!(check_dat_write(&dat(units, 45, 0, 65535)), Ok(()));
    assert!(check_dat_write(&dat(units, 45, 0, 65536)).is_err());
}

const DAT_SOURCES: [u64; 8] = [
    source::DAT_UNITS,
    source::DAT_WEAPONS,
    source::DAT_UPGRADES,
    source::DAT_TECH,
    source::DAT_FLINGY,
    source::DAT_SPRITES,
    source::DAT_IMAGES,
    source::DAT_ORDERS,
];

fn file_of(format: &[(usize, usize)]) -> Vec<u8> {
    format.iter().enumerate().flat_map(|(run, (element, elements))| (0..element * elements).map(move |at| (at * 31 + run * 7 + 1) as u8)).collect()
}

fn same_table(read: &Frame, other: &Frame, source: u64) {
    let index = source.trailing_zeros() as usize;
    let (read, other) = (read.table(index).unwrap(), other.table(index).unwrap());
    assert_eq!(read.rows(), other.rows());
    for (column, info) in TABLES[index].columns.iter().enumerate() {
        let bytes = read.rows() * info.kind.bytes();
        let cells = |table: &dyn Columns| unsafe { std::slice::from_raw_parts(table.column_ptr(column), bytes).to_vec() };
        assert_eq!(cells(read), cells(other), "{} column {column}", TABLES[index].name);
    }
}

#[test]
fn a_data_file_fills_the_columns_the_game_fills_from_the_descriptors_of_its_layout() {
    each_layout(|layout| {
        for source in DAT_SOURCES {
            let (name, format) = dat_format(source).unwrap();
            let file = file_of(&format);
            let memory = in_game(layout, 1);
            let mut descriptors = vec![0u8; format.len() * layout.dat.descriptor_bytes];
            let mut at = 0;
            for (run, (element, elements)) in format.iter().enumerate() {
                let destination = DATA + run * 0x10000;
                memory.put(destination, &file[at..at + element * elements]);
                descriptors[run * layout.dat.descriptor_bytes..][..layout.dat.descriptor_bytes].copy_from_slice(&descriptor(
                    layout,
                    destination,
                    *element as u32,
                    *elements as u32,
                ));
                at += element * elements;
            }
            memory.put_module(dat_source(layout, source).unwrap().0, &descriptors);

            let from_memory = engine(&memory, source).acquire().unwrap();
            let from_file = read_dat_files(source, &|asked| (asked == name).then(|| file.clone()));
            assert_eq!((from_memory.sources, from_file.sources), (source, source));
            same_table(&from_memory, &from_file, source);
        }
    });
}

#[test]
fn only_a_file_of_the_formats_size_is_a_table() {
    let (name, format) = dat_format(source::DAT_FLINGY).unwrap();
    let file = file_of(&format);
    let frame = read_dat_files(source::DAT_FLINGY | source::UNITS, &|_| Some(file.clone()));
    assert_eq!(frame.sources, source::DAT_FLINGY);
    assert_eq!((frame.shared.dat_flingy.sprite.len(), frame.local_player, frame.match_id, frame.game_frame), (209, u8::MAX, 0, 0));
    assert_eq!(read_dat_files(source::DAT_FLINGY, &|_| Some(file[1..].to_vec())).sources, 0);
    assert_eq!(read_dat_files(source::DAT_FLINGY, &|_| Some([file.clone(), vec![0]].concat())).sources, 0);
    assert_eq!(read_dat_files(source::DAT_FLINGY, &|asked| (asked != name).then(|| file.clone())).sources, 0);
    assert_eq!(read_dat_files(source::DAT_UNITS, &|_| Some(file.clone())).sources, 0);
}

#[test]
fn each_data_file_is_as_long_as_its_fields() {
    let sizes = [19876, 5460, 1281, 836, 3135, 3229, 37962, 4158];
    for (source, size) in DAT_SOURCES.into_iter().zip(sizes) {
        let (name, format) = dat_format(source).unwrap();
        assert_eq!(format.iter().map(|(element, elements)| element * elements).sum::<usize>(), size, "{name}");
    }
}

#[test]
fn each_field_of_a_data_file_is_as_wide_as_the_column_it_fills() {
    each_layout(|layout| {
        for source in DAT_SOURCES {
            let (name, format) = dat_format(source).unwrap();
            let (_, fields) = dat_source(layout, source).unwrap();
            let columns = &TABLES[source.trailing_zeros() as usize].columns;
            assert_eq!(fields.len(), columns.len(), "{name}");
            for (column, (field, info)) in fields.iter().zip(columns.iter()).enumerate() {
                assert_eq!(format[field.descriptor].0, info.kind.bytes(), "{name} column {column} ({})", info.name);
            }
        }
    });
}
