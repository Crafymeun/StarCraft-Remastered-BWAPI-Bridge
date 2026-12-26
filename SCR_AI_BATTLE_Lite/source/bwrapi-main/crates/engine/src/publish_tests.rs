use std::sync::atomic::Ordering::{Acquire, Release};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use bwrapi_layout::Layout;

use crate::columns::{Cell, ColumnInfo, Columns};
use crate::fake::{each_layout, encode_pointer, engine, in_game, put_unit, FakeMemory, FakeUnit, ROOT};
use crate::publish::{Control, Publication, Region, Writer};
use crate::tables::*;
use crate::{CommandBasis, Engine, Error, Frame};

const TILES: usize = 0x4000_0000;

/// Shared memory of one game: its readers' sources (`None` once a reader left), with a wake-up flag per reader that
/// behaves like an auto-reset event.
#[derive(Default)]
struct SharedMemory {
    control: Control,
    regions: Mutex<Vec<(u32, Region)>>,
    readers: Mutex<Vec<Option<u64>>>,
    signals: Mutex<Vec<bool>>,
    signalled: Condvar,
}

impl SharedMemory {
    /// The union of the attached readers' sources; `None` without a reader.
    fn requested(&self) -> Option<u64> {
        self.readers.lock().unwrap().iter().flatten().copied().reduce(|union, sources| union | sources)
    }
}

struct TestPublication {
    memory: Arc<SharedMemory>,
    slot: usize,
}

impl TestPublication {
    fn attach(memory: &Arc<SharedMemory>) -> Box<Self> {
        let mut readers = memory.readers.lock().unwrap();
        readers.push(Some(0));
        memory.signals.lock().unwrap().push(false);
        memory.control.change.fetch_add(1, Release);
        Box::new(Self { memory: Arc::clone(memory), slot: readers.len() - 1 })
    }
}

impl Publication for TestPublication {
    fn control(&self) -> &Control {
        &self.memory.control
    }

    fn data(&mut self, generation: u32) -> Option<Region> {
        let regions = self.memory.regions.lock().unwrap();
        regions.iter().find(|(made, _)| *made == generation).map(|(_, region)| *region)
    }

    fn wait(&self, timeout: Duration) {
        let signals = self.memory.signals.lock().unwrap();
        let (mut signals, _) = self.memory.signalled.wait_timeout_while(signals, timeout, |signals| !signals[self.slot]).unwrap();
        signals[self.slot] = false;
    }

    fn subscribe(&self, sources: u64) {
        self.memory.readers.lock().unwrap()[self.slot] = Some(sources);
        self.memory.control.change.fetch_add(1, Release);
    }
}

impl Drop for TestPublication {
    fn drop(&mut self) {
        self.memory.readers.lock().unwrap()[self.slot] = None;
        self.memory.control.change.fetch_add(1, Release);
    }
}

struct Game {
    memory: Arc<SharedMemory>,
    writer: Writer,
}

impl Game {
    fn new() -> Self {
        Self { memory: Arc::default(), writer: Writer::default() }
    }

    fn publish(&mut self, frame: Option<&Frame>) {
        let memory = Arc::clone(&self.memory);
        let requested = memory.requested().unwrap_or(0);
        let mut map = |generation: u32, len: usize| {
            let words = Box::leak(vec![0u64; len.div_ceil(8)].into_boxed_slice());
            let region = unsafe { Region::new(words.as_mut_ptr().cast(), len) };
            memory.regions.lock().unwrap().push((generation, region));
            Some(region)
        };
        assert!(unsafe { self.writer.publish(&memory.control, frame, requested, requested, &mut map) });
        memory.signals.lock().unwrap().fill(true);
        memory.signalled.notify_all();
    }
}

fn reader(layout: &Layout, game: &Game, sources: u64) -> Engine {
    let mut engine = engine(&Arc::new(FakeMemory::new(layout)), sources);
    engine.read_published(TestPublication::attach(&game.memory));
    engine
}

fn column_bytes(table: &dyn Columns, columns: &[ColumnInfo], column: usize) -> Vec<u8> {
    let bytes = table.rows() * columns[column].kind.bytes();
    unsafe { std::slice::from_raw_parts(table.column_ptr(column), bytes) }.to_vec()
}

fn assert_same_tables(game: &Frame, read: &Frame) {
    assert_eq!(read.sources, game.sources);
    for (index, info) in TABLES.iter().enumerate().filter(|(index, _)| game.sources & 1 << index != 0) {
        let (game_table, read_table) = (game.table(index).unwrap(), read.table(index).unwrap());
        assert_eq!(read_table.rows(), game_table.rows(), "{}", info.name);
        assert_eq!(read_table.text(), game_table.text(), "{}", info.name);
        for column in 0..info.columns.len() {
            assert_eq!(
                column_bytes(read_table, info.columns, column),
                column_bytes(game_table, info.columns, column),
                "{}.{}",
                info.name,
                info.columns[column].name
            );
        }
    }
}

fn game_memory(layout: &Layout, units: usize, slots: usize, width: u16, height: u16) -> Arc<FakeMemory> {
    let memory = in_game(layout, slots);
    for slot in 0..units {
        put_unit(
            layout,
            &memory,
            slot * slots / units,
            FakeUnit { unit_type: (slot % 200) as u16, owner: (slot % 8) as u8, x: slot as i16, y: -(slot as i16), uniqueness: 1 },
        );
    }
    memory.patch(ROOT + layout.bwgame.frame_count_offset, &77u32.to_le_bytes());
    let mut size = width.to_le_bytes().to_vec();
    size.extend(height.to_le_bytes());
    memory.patch(ROOT + layout.bwgame.map_width_offset, &size);
    memory.put_module(layout.map.active_tile_pointer_module_offset, &encode_pointer(layout, TILES));
    let tiles: Vec<u8> = (0..usize::from(width) * usize::from(height) * 4).map(|at| (at * 7) as u8).collect();
    memory.put(TILES, &tiles);
    memory
}

#[test]
fn an_outside_reader_rebuilds_the_tables_the_game_engine_read() {
    each_layout(|layout| {
        let memory = game_memory(layout, 1200, 1700, 128, 96);
        let mut engine = engine(&memory, FRAME_SOURCES);
        let mut game = Game::new();
        let mut outside = reader(layout, &game, FRAME_SOURCES);

        let frame = engine.acquire().unwrap();
        assert_eq!(frame.units.rows(), 1200);
        assert_eq!(frame.vision.rows(), 128 * 96);
        game.publish(Some(&frame));

        let read = outside.acquire().unwrap();
        assert_same_tables(&frame, &read);
        assert_eq!(read.units, frame.units);
        assert_eq!(read.vision, frame.vision);
        assert_eq!(
            (read.match_id, read.game_frame, read.flags, read.local_player, read.map_width, read.map_height),
            (frame.match_id, frame.game_frame, frame.flags, frame.local_player, frame.map_width, frame.map_height)
        );
        assert_eq!(outside.command_basis(), Some(CommandBasis { match_id: frame.match_id, game_frame: frame.game_frame }));
    });
}

#[test]
fn a_float_column_comes_back_with_the_bits_it_was_published_with() {
    each_layout(|layout| {
        let mut game = Game::new();
        let mut outside = reader(layout, &game, source::VIEWPORT);
        for zoom in [0.25f32, 2.0, f32::UNKNOWN] {
            let mut frame = Frame { sources: source::VIEWPORT, ..Frame::default() };
            frame.viewport.push(ViewportRow { zoom, ..ViewportRow::UNKNOWN });
            game.publish(Some(&frame));
            let read = outside.acquire().unwrap();
            assert_eq!(read.viewport.zoom[0].to_bits(), zoom.to_bits());
        }
    });
}

#[test]
fn text_cells_come_back_whole_in_frame_and_match_tables() {
    each_layout(|layout| {
        let mut game = Game::new();
        let sources = source::FORCES | source::SOUND_EFFECTS;
        let mut outside = reader(layout, &game, sources);
        let long = "\u{b378}\u{d0c0}".repeat(200);
        let mut frame = Frame { match_id: 1, sources, ..Frame::default() };
        for name in ["", long.as_str(), "Team C"] {
            let name = frame.forces.add_text(name);
            frame.forces.push(ForceRow { id: 1, name });
        }
        let mut sounds = SoundEffects::default();
        let name = sounds.add_text(&long);
        sounds.push(SoundEffectRow { id: 0, name });
        frame.shared.sound_effects = Arc::new(sounds);
        game.publish(Some(&frame));

        let read = outside.acquire().unwrap();
        let forces: Vec<&str> = read.forces.name.iter().map(|cell| read.forces.text_of(*cell)).collect();
        assert_eq!(forces, ["", long.as_str(), "Team C"]);
        assert_eq!(read.shared.sound_effects.text_of(read.shared.sound_effects.name[0]), long);
        assert_eq!(read.forces.text[read.forces.name[1].offset as usize + long.len()], 0, "each text ends in a NUL");
    });
}

#[test]
fn a_memory_reader_changes_to_the_publication_keeping_its_sources_and_count() {
    each_layout(|layout| {
        let memory = game_memory(layout, 10, 16, 4, 4);
        let mut late = engine(&memory, source::UNITS);
        let mut game = Game::new();
        let first = late.acquire().unwrap();
        assert_eq!((first.units.rows(), late.sequence(), late.reads_published()), (10, 1, false));

        late.read_published(TestPublication::attach(&game.memory));
        assert!(late.reads_published());
        game.publish(Some(&synthetic_frame(first.match_id, 300, 3, 0)));
        let read = late.acquire().unwrap();
        assert_eq!((read.game_frame, read.units.rows(), late.sequence()), (300, 3, 2));
        assert_eq!(late.command_basis(), Some(CommandBasis { match_id: first.match_id, game_frame: 300 }));
    });
}

#[test]
fn a_reader_gets_only_its_own_sources_of_the_union() {
    each_layout(|layout| {
        let memory = game_memory(layout, 10, 16, 4, 4);
        let mut engine = engine(&memory, 0);
        let mut game = Game::new();
        let mut units = reader(layout, &game, source::UNITS);
        let mut vision = reader(layout, &game, source::VISION);
        engine.subscribe(game.memory.requested().unwrap());
        assert_eq!(game.memory.requested(), Some(source::UNITS | source::VISION));
        let frame = engine.acquire().unwrap();
        game.publish(Some(&frame));

        let read = units.acquire().unwrap();
        assert_eq!((read.sources, read.units.rows(), read.vision.rows()), (source::UNITS, 10, 0));
        let read = vision.acquire().unwrap();
        assert_eq!((read.sources, read.units.rows(), read.vision.rows()), (source::VISION, 0, 16));

        drop(units);
        drop(vision);
        assert_eq!(game.memory.requested(), None);
    });
}

#[test]
fn a_reader_takes_no_publication_older_than_its_subscription() {
    each_layout(|layout| {
        let mut game = Game::new();
        let earlier = reader(layout, &game, source::UNITS);
        game.publish(Some(&synthetic_frame(1, 100, 3, 0)));
        drop(earlier);

        let mut outside = reader(layout, &game, source::UNITS);
        assert_eq!(outside.step(Duration::from_millis(5)), Err(Error::Timeout));
        assert_eq!(outside.acquire().err(), Some(Error::Timeout));
        game.publish(Some(&synthetic_frame(1, 5000, 3, 0)));
        assert_eq!(outside.step(Duration::from_secs(5)), Ok(()));
        assert_eq!(outside.acquire().unwrap().game_frame, 5000);
    });
}

#[test]
fn a_game_closed_at_the_menu_is_gone() {
    each_layout(|layout| {
        let memory = Arc::new(FakeMemory::new(layout));
        let mut outside = engine(&memory, 0);
        let mut game = Game::new();
        outside.read_published(TestPublication::attach(&game.memory));
        game.publish(None);
        memory.kill();
        assert_eq!(outside.step(Duration::from_millis(5)), Err(Error::Gone));
        assert_eq!(outside.acquire().err(), Some(Error::Gone));
    });
}

#[test]
fn a_game_closed_in_a_match_is_gone_whether_or_not_its_last_frame_was_read() {
    each_layout(|layout| {
        let memory = Arc::new(FakeMemory::new(layout));
        let mut outside = engine(&memory, source::UNITS);
        let mut game = Game::new();
        outside.read_published(TestPublication::attach(&game.memory));
        game.publish(Some(&synthetic_frame(1, 40, 2, 0)));
        assert_eq!(outside.acquire().unwrap().game_frame, 40);
        game.publish(Some(&synthetic_frame(1, 41, 2, 0)));
        memory.kill();
        assert_eq!(outside.acquire().err(), Some(Error::Gone));
    });
}

fn synthetic_frame(match_id: u32, game_frame: u32, units: usize, tiles: usize) -> Frame {
    let mut frame = Frame { match_id, game_frame, sources: source::UNITS, ..Frame::default() };
    for index in 0..units {
        frame.units.push(UnitRow { id: index as u64 + 1, x: game_frame as i16, y: index as i16, ..UnitRow::UNKNOWN });
    }
    if tiles != 0 {
        frame.sources |= source::TERRAIN | source::WALKABILITY;
        let mut terrain = Terrain::default();
        let mut walkability = Walkability::default();
        for tile in 0..tiles {
            terrain.push(TerrainRow { buildable: 1, ground_height: (tile % 6) as u8, region: match_id as u16, ..TerrainRow::UNKNOWN });
            walkability.push(WalkabilityRow { walkable: (tile % 2) as u8 });
        }
        frame.shared.terrain = Arc::new(terrain);
        frame.shared.walkability = Arc::new(walkability);
    }
    frame
}

#[test]
fn match_tables_are_copied_once_per_match() {
    each_layout(|layout| {
        let mut game = Game::new();
        let mut outside = reader(layout, &game, source::UNITS | source::TERRAIN | source::WALKABILITY);

        let first = synthetic_frame(1, 10, 5, 64);
        game.publish(Some(&first));
        let a = outside.acquire().unwrap();
        assert_same_tables(&first, &a);
        let second = synthetic_frame(1, 11, 6, 64);
        game.publish(Some(&second));
        let b = outside.acquire().unwrap();
        assert_same_tables(&second, &b);
        assert!(Arc::ptr_eq(&a.shared.terrain, &b.shared.terrain), "same match: no new copy");

        let next_match = synthetic_frame(2, 0, 3, 100);
        game.publish(Some(&next_match));
        let c = outside.acquire().unwrap();
        assert_same_tables(&next_match, &c);
        assert_eq!(c.match_id, 2);
        assert_eq!(a.shared.terrain.rows(), 64);
    });
}

#[test]
fn the_last_frame_of_an_ended_match_stays_readable_through_the_next_match() {
    each_layout(|layout| {
        let mut game = Game::new();
        let mut outside = reader(layout, &game, source::UNITS | source::TERRAIN);
        assert_eq!(outside.acquire_last().err(), Some(crate::engine::Error::NotInGame));

        game.publish(Some(&synthetic_frame(1, 10, 4, 16)));
        let last = synthetic_frame(1, 11, 5, 0);
        game.publish(Some(&last));
        assert_eq!(outside.acquire_last().err(), Some(crate::engine::Error::NotInGame), "the match has not ended");
        game.publish(None);
        let read = outside.acquire_last().unwrap();
        assert_eq!((read.match_id, read.game_frame, read.sources), (1, 11, source::UNITS));
        assert_same_tables(&last, &read);

        for frame in 0..8 {
            game.publish(Some(&synthetic_frame(2, frame, 3, 16)));
        }
        game.publish(Some(&synthetic_frame(2, 9, 3400, 16)));
        let kept = outside.acquire_last().unwrap();
        assert_eq!((kept.match_id, kept.game_frame), (1, 11), "a new generation keeps it");
        assert_same_tables(&last, &kept);

        game.publish(Some(&synthetic_frame(3, 0, 2, 16)));
        assert_eq!(outside.acquire_last().unwrap().match_id, 2, "a seek or restart ends the match too");
    });
}

#[test]
fn a_frame_that_outgrows_the_mapping_moves_to_a_new_generation() {
    each_layout(|layout| {
        let mut game = Game::new();
        let mut outside = reader(layout, &game, source::UNITS);
        game.publish(Some(&synthetic_frame(1, 1, 10, 0)));
        let generation = game.memory.control.generation.load(Acquire);
        assert_eq!(outside.acquire().unwrap().units.rows(), 10);

        let large = synthetic_frame(1, 2, 3400, 0);
        game.publish(Some(&large));
        assert_eq!(game.memory.control.generation.load(Acquire), generation + 1);
        assert_same_tables(&large, &outside.acquire().unwrap());
    });
}

#[test]
fn step_waits_for_the_next_publication_and_reports_the_menu() {
    each_layout(|layout| {
        let mut game = Game::new();
        let mut outside = reader(layout, &game, source::UNITS);
        game.publish(None);
        assert_eq!(outside.acquire().err(), Some(Error::NotInGame));
        assert_eq!(outside.step(Duration::from_millis(5)), Err(Error::NotInGame));
        assert_eq!(outside.command_basis(), None);

        game.publish(Some(&synthetic_frame(1, 10, 2, 0)));
        assert_eq!(outside.step(Duration::from_millis(5)), Ok(()));
        assert_eq!(outside.acquire().unwrap().game_frame, 10);
        assert_eq!(outside.step(Duration::from_millis(5)), Err(Error::Timeout));

        let publisher = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            game.publish(Some(&synthetic_frame(1, 11, 2, 0)));
        });
        assert_eq!(outside.step(Duration::from_secs(5)), Ok(()));
        publisher.join().unwrap();
        assert_eq!(outside.acquire().unwrap().game_frame, 11);
    });
}

#[test]
fn acquire_after_a_subscription_waits_for_the_game_to_publish_it() {
    each_layout(|layout| {
        let mut game = Game::new();
        let mut outside = reader(layout, &game, source::UNITS);
        game.publish(Some(&synthetic_frame(1, 10, 2, 0)));
        outside.subscribe(source::UNITS | source::TERRAIN);

        let control = Arc::clone(&game.memory);
        let publisher = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(20));
            assert_eq!(control.requested(), Some(source::UNITS | source::TERRAIN));
            game.publish(Some(&synthetic_frame(1, 10, 2, 9)));
        });
        let frame = outside.acquire().unwrap();
        assert_eq!(frame.sources, source::UNITS | source::TERRAIN);
        assert_eq!(frame.shared.terrain.rows(), 9);
        publisher.join().unwrap();
    });
}

#[test]
fn a_reader_never_sees_a_torn_frame() {
    each_layout(|layout| {
        let mut game = Game::new();
        let mut outside = reader(layout, &game, source::UNITS);
        game.publish(Some(&synthetic_frame(1, 0, 1000, 0)));
        let frames = 20_000u32;
        let publisher = std::thread::spawn(move || {
            let mut frame = synthetic_frame(1, 0, 1000, 0);
            for game_frame in 1..=frames {
                frame.game_frame = game_frame;
                crate::columns::Table::clear(&mut frame.units);
                for index in 0..1000 + (game_frame % 97) as usize {
                    frame.units.push(UnitRow { id: index as u64 + 1, x: game_frame as i16, ..UnitRow::UNKNOWN });
                }
                game.publish(Some(&frame));
            }
        });
        let mut seen = 0;
        let mut last = 0;
        while last < frames {
            let frame = outside.acquire().unwrap();
            assert!(frame.game_frame >= last);
            last = frame.game_frame;
            assert_eq!(frame.units.rows(), 1000 + (last % 97) as usize, "frame {last}");
            assert!(frame.units.x.iter().all(|x| *x == last as i16), "frame {last}");
            seen += 1;
        }
        publisher.join().unwrap();
        assert!(seen > 1);
    });
}
