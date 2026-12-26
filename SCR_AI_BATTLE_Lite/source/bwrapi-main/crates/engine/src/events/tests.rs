use super::*;
use crate::tables::{PlayerRow, RenderRow, TechRow, UnitRow, UpgradeRow};

const ALL: u64 = KINDS;
const MARINE: u16 = 0;
const BARRACKS: u16 = 111;
const ACADEMY: u16 = 112;
const DROPSHIP: u16 = 11;

fn unit(id: u64, unit_type: u16, owner: u8) -> UnitRow {
    UnitRow {
        id,
        unit_type,
        owner,
        x: 100,
        y: 200,
        completed: 1,
        loaded: 0,
        transport: 0,
        recently_attacked: 0,
        last_attacker: 8,
        order: 3,
        train_queue_0: UNIT_TYPE_NONE,
        train_queue_1: UNIT_TYPE_NONE,
        train_queue_2: UNIT_TYPE_NONE,
        train_queue_3: UNIT_TYPE_NONE,
        train_queue_4: UNIT_TYPE_NONE,
        remaining_train_frames: 0,
        tech: TECH_NONE,
        upgrade: UPGRADE_NONE,
        ..UnitRow::UNKNOWN
    }
}

fn frame(match_id: u32, game_frame: u32, units: &[UnitRow]) -> Frame {
    let mut frame = Frame { match_id, game_frame, local_player: 0, sources: source::UNITS, ..Frame::default() };
    frame.units.extend(units);
    frame
}

fn kinds(events: &[GameEvent]) -> Vec<(u32, u64)> {
    events.iter().map(|event| (event.kind, event.unit)).collect()
}

fn run(detector: &mut Detector, frame: &Frame) -> Vec<GameEvent> {
    let mut out = Vec::new();
    detector.observe(frame, ALL, &mut out);
    out
}

#[test]
fn the_first_frame_is_the_starting_state_and_the_next_tells_what_changed() {
    let mut detector = Detector::default();
    let building = UnitRow { completed: 0, ..unit(1, BARRACKS, 0) };
    let started = run(&mut detector, &frame(5, 10, &[building, unit(2, MARINE, 0)]));
    assert_eq!(kinds(&started), [(MATCH_START, 0)]);
    assert_eq!(started[0].player, 0);

    let changed = run(&mut detector, &frame(5, 11, &[unit(1, BARRACKS, 0), unit(3, MARINE, 1)]));
    assert_eq!(kinds(&changed), [(UNIT_COMPLETE, 1), (UNIT_CREATE, 3), (UNIT_DESTROY, 2)]);
    let create = changed[1];
    assert_eq!((create.player, create.type_id, create.x, create.y, create.value, create.game_frame), (1, 0, 100, 200, 1, 11));
    assert!(run(&mut detector, &frame(5, 12, &[unit(1, BARRACKS, 0), unit(3, MARINE, 1)])).is_empty());
}

#[test]
fn a_slot_another_unit_takes_ends_the_old_unit_before_the_new_one_starts() {
    let mut detector = Detector::default();
    let old = crate::unit_id(4, 1);
    let new = crate::unit_id(4, 2);
    run(&mut detector, &frame(1, 1, &[unit(old, MARINE, 0)]));
    let killed = UnitRow { last_attacker: 3, ..unit(new, MARINE, 2) };
    let mut changed = run(&mut detector, &frame(1, 2, &[killed]));
    assert_eq!(kinds(&changed), [(UNIT_DESTROY, old), (UNIT_CREATE, new)]);
    changed.truncate(1);
    assert_eq!((changed[0].player, changed[0].other_player), (0, NO_PLAYER));
}

#[test]
fn a_destroyed_unit_names_its_last_attacker_unless_nobody_attacked_it() {
    let mut detector = Detector::default();
    run(&mut detector, &frame(1, 1, &[unit(1, MARINE, 0), UnitRow { last_attacker: 3, ..unit(2, MARINE, 0) }]));
    let events = run(&mut detector, &frame(1, 2, &[]));
    assert_eq!(events.iter().map(|event| (event.unit, event.other_player)).collect::<Vec<_>>(), [(1, NO_PLAYER), (2, 3)]);
}

#[test]
fn a_unit_tells_its_morph_owner_load_and_attack() {
    let mut detector = Detector::default();
    run(&mut detector, &frame(1, 1, &[unit(1, MARINE, 0), unit(2, DROPSHIP, 0)]));
    let moved = [
        UnitRow { unit_type: 1, owner: 3, loaded: 1, transport: 2, recently_attacked: 1, last_attacker: 4, ..unit(1, MARINE, 0) },
        unit(2, DROPSHIP, 0),
    ];
    let events = run(&mut detector, &frame(1, 2, &moved));
    assert_eq!(kinds(&events), [(UNIT_MORPH, 1), (UNIT_OWNER, 1), (UNIT_LOAD, 1), (UNDER_ATTACK, 1)]);
    assert_eq!((events[0].type_id, events[0].value), (1, 0));
    assert_eq!((events[1].player, events[1].other_player), (3, 0));
    assert_eq!(events[2].other_unit, 2);
    assert_eq!((events[3].player, events[3].other_player), (3, 4));

    let unknown = [UnitRow { unit_type: u16::MAX, owner: u8::MAX, loaded: u8::MAX, ..moved[0] }, moved[1]];
    assert!(run(&mut detector, &frame(1, 3, &unknown)).is_empty(), "an unread cell is no change");
    let unloaded = [UnitRow { loaded: 0, transport: 0, ..moved[0] }, moved[1]];
    let events = run(&mut detector, &frame(1, 4, &unloaded));
    assert_eq!(kinds(&events), [(UNIT_UNLOAD, 1)]);
    assert_eq!(events[0].other_unit, 2);
}

#[test]
fn sight_follows_the_viewers_bits_of_the_units_sprite() {
    let mut detector = Detector::default();
    let seen = |game_frame: u32, visible_to: u16, units: &[u64]| {
        let mut frame = frame(1, game_frame, &units.iter().map(|&id| unit(id, MARINE, 1)).collect::<Vec<_>>());
        frame.sources |= source::RENDER | source::GAME;
        for &id in units {
            frame.render.push(RenderRow { unit: id, visible_to, ..RenderRow::UNKNOWN });
        }
        frame
    };
    run(&mut detector, &seen(1, 0, &[1]));
    assert_eq!(kinds(&run(&mut detector, &seen(2, 0b10, &[1]))), [], "seen by another player");
    assert_eq!(kinds(&run(&mut detector, &seen(3, 0b11, &[1]))), [(UNIT_SHOW, 1)]);
    assert_eq!(kinds(&run(&mut detector, &seen(4, 0b11, &[1, 2]))), [(UNIT_CREATE, 2), (UNIT_SHOW, 2)]);
    assert_eq!(kinds(&run(&mut detector, &seen(5, 0, &[1, 2]))), [(UNIT_HIDE, 1), (UNIT_HIDE, 2)]);

    let mut replay = seen(6, 0b100, &[1, 2]);
    replay.local_player = u8::MAX;
    replay.game.viewed_players.push(0b100);
    assert_eq!(kinds(&run(&mut detector, &replay)), [(UNIT_SHOW, 1), (UNIT_SHOW, 2)], "a replay sees through the viewed players");

    let cloaked = |game_frame: u32, detected_by: u32| {
        let mut frame = seen(game_frame, 0b11, &[1, 2]);
        (frame.units.requires_detection[0], frame.units.detected_by[0]) = (1, detected_by);
        frame
    };
    assert_eq!(kinds(&run(&mut detector, &cloaked(7, 0b10))), [(UNIT_HIDE, 1)], "a cloaked unit only another player detects");
    assert_eq!(kinds(&run(&mut detector, &cloaked(8, 0b11))), [(UNIT_SHOW, 1)]);
}

#[test]
fn a_train_queue_entry_that_leaves_completes_with_a_new_unit_or_is_cancelled() {
    let mut detector = Detector::default();
    let barracks = |queue: [u16; 3], left: u32| UnitRow {
        train_queue_0: queue[0],
        train_queue_1: queue[1],
        train_queue_2: queue[2],
        remaining_train_frames: left,
        ..unit(1, BARRACKS, 0)
    };
    let none = UNIT_TYPE_NONE;
    run(&mut detector, &frame(1, 1, &[barracks([none, none, none], 0)]));
    let events = run(&mut detector, &frame(1, 2, &[barracks([MARINE, 1, none], 300)]));
    assert_eq!(events.iter().map(|event| (event.kind, event.type_id)).collect::<Vec<_>>(), [(TRAIN_START, 0), (TRAIN_START, 1)]);
    let events = run(&mut detector, &frame(1, 3, &[barracks([MARINE, none, none], 299)]));
    assert_eq!(events.iter().map(|event| (event.kind, event.type_id)).collect::<Vec<_>>(), [(TRAIN_CANCEL, 1)]);
    let events = run(&mut detector, &frame(1, 4, &[barracks([none, none, none], 0), unit(9, MARINE, 0)]));
    assert_eq!(events.iter().map(|event| (event.kind, event.unit)).collect::<Vec<_>>(), [(UNIT_CREATE, 9), (TRAIN_COMPLETE, 1)]);
    run(&mut detector, &frame(1, 5, &[barracks([MARINE, none, none], 300), unit(9, MARINE, 0)]));
    let events = run(&mut detector, &frame(1, 6, &[barracks([none, none, none], 0), unit(9, MARINE, 0)]));
    assert_eq!(events.iter().map(|event| event.kind).collect::<Vec<_>>(), [TRAIN_CANCEL], "the front left with time to go and no unit");
}

#[test]
fn a_trained_unit_the_game_makes_at_the_start_finishes_its_entry_when_it_completes() {
    let mut detector = Detector::default();
    let barracks = |queue: u16, left: u32| UnitRow { train_queue_0: queue, remaining_train_frames: left, ..unit(1, BARRACKS, 0) };
    let kinds = |events: Vec<GameEvent>| events.iter().map(|event| (event.kind, event.unit)).collect::<Vec<_>>();
    let none = UNIT_TYPE_NONE;
    run(&mut detector, &frame(1, 1, &[barracks(none, 0)]));
    assert_eq!(kinds(run(&mut detector, &frame(1, 2, &[barracks(MARINE, 0)]))), [(TRAIN_START, 1)]);
    let begun = UnitRow { completed: 0, ..unit(9, MARINE, 0) };
    assert_eq!(kinds(run(&mut detector, &frame(1, 3, &[barracks(MARINE, 360), begun]))), [(UNIT_CREATE, 9)], "the front began");
    run(&mut detector, &frame(1, 4, &[barracks(MARINE, 0), begun]));
    let events = run(&mut detector, &frame(1, 5, &[barracks(none, 0), unit(9, MARINE, 0)]));
    assert_eq!(kinds(events), [(UNIT_COMPLETE, 9), (TRAIN_COMPLETE, 1)]);
}

#[test]
fn a_queue_of_one_type_tells_the_front_that_finished_and_the_entry_that_left() {
    const GHOST: u16 = UNIT_TYPE_GHOST;
    let none = UNIT_TYPE_NONE;
    let barracks = |queue: [u16; 3], left: u32| UnitRow {
        train_queue_0: queue[0],
        train_queue_1: queue[1],
        train_queue_2: queue[2],
        remaining_train_frames: left,
        ..unit(1, BARRACKS, 0)
    };
    let step = |detector: &mut Detector, game_frame: u32, queue: [u16; 3], left: u32| {
        run(detector, &frame(1, game_frame, &[barracks(queue, left)])).iter().map(|event| (event.kind, event.type_id as u16)).collect::<Vec<_>>()
    };
    let mut detector = Detector::default();
    step(&mut detector, 1, [MARINE, MARINE, none], 1);
    assert_eq!(step(&mut detector, 2, [MARINE, none, none], 300), [(TRAIN_COMPLETE, MARINE)], "the front ran out: the second marine moved up");
    step(&mut detector, 3, [MARINE, GHOST, MARINE], 200);
    assert_eq!(step(&mut detector, 4, [MARINE, MARINE, none], 199), [(TRAIN_CANCEL, GHOST)], "the middle entry");
    assert_eq!(
        step(&mut detector, 5, [MARINE, MARINE, none], 300),
        [(TRAIN_CANCEL, MARINE), (TRAIN_START, MARINE)],
        "cancelled and queued again at once"
    );
    step(&mut detector, 6, [MARINE, MARINE, none], 0);
    assert_eq!(step(&mut detector, 7, [MARINE, none, none], 0), [(TRAIN_CANCEL, MARINE)], "a front that never started does not finish");
}

#[test]
fn a_match_put_back_a_few_frames_does_not_restart_its_queues() {
    let barracks = |left: u32| UnitRow { train_queue_0: MARINE, remaining_train_frames: left, ..unit(1, BARRACKS, 0) };
    let mut detector = Detector::default();
    run(&mut detector, &frame(1, 100, &[barracks(200)]));
    run(&mut detector, &frame(1, 103, &[barracks(197)]));
    assert!(run(&mut detector, &frame(1, 101, &[barracks(199)])).is_empty());
    assert!(run(&mut detector, &frame(1, 102, &[barracks(198)])).is_empty());
}

#[test]
fn a_match_left_with_no_end_followed_starts_the_next_one_anew() {
    let mut detector = Detector::default();
    let replay = |detector: &mut Detector, match_id: u32, game_frame: u32| {
        let mut frame = frame(match_id, game_frame, &[]);
        frame.flags = frame_flag::REPLAY;
        let mut out = Vec::new();
        detector.observe(&frame, bit(MATCH_START) | bit(REPLAY_SEEK), &mut out);
        out.iter().map(|event| event.kind).collect::<Vec<_>>()
    };
    replay(&mut detector, 1, 0);
    replay(&mut detector, 1, 5000);
    let mut out = Vec::new();
    detector.end_match(bit(MATCH_START), &mut out);
    assert!(out.is_empty());
    assert_eq!(replay(&mut detector, 2, 0), [MATCH_START]);
}

#[test]
fn a_research_completes_when_the_players_table_says_so_and_is_cancelled_otherwise() {
    const STIM: u8 = 0;
    const ARMOR: u16 = 0;
    let mut detector = Detector::default();
    let at = |game_frame: u32, tech: u8, researched: u8, upgrade: u8, level: u8| {
        let mut frame = frame(1, game_frame, &[UnitRow { tech, upgrade, ..unit(1, ACADEMY, 2) }]);
        frame.sources |= source::TECHS | source::UPGRADES;
        frame.techs.push(TechRow { player: 2, tech_type: u16::from(STIM), researched, available: 1, in_progress: 0, remaining_frames: 0 });
        frame.upgrades.push(UpgradeRow { player: 2, upgrade_type: ARMOR, level, max_level: 3, in_progress: 0, remaining_frames: 0 });
        frame
    };
    run(&mut detector, &at(1, TECH_NONE, 0, UPGRADE_NONE, 0));
    let events = run(&mut detector, &at(2, STIM, 0, 0, 0));
    assert_eq!(events.iter().map(|event| (event.kind, event.type_id)).collect::<Vec<_>>(), [(RESEARCH_START, 0), (UPGRADE_START, 0)]);
    let events = run(&mut detector, &at(3, TECH_NONE, 1, UPGRADE_NONE, 0));
    assert_eq!(events.iter().map(|event| (event.kind, event.unit)).collect::<Vec<_>>(), [(RESEARCH_COMPLETE, 1), (UPGRADE_CANCEL, 1)]);
    run(&mut detector, &at(4, TECH_NONE, 1, 0, 0));
    let events = run(&mut detector, &at(5, TECH_NONE, 1, UPGRADE_NONE, 1));
    assert_eq!(events.iter().map(|event| (event.kind, event.player, event.value)).collect::<Vec<_>>(), [(UPGRADE_COMPLETE, 2, 1)]);
}

#[test]
fn a_ghost_that_starts_to_track_its_nuke_raises_the_detection_at_its_target() {
    let mut detector = Detector::default();
    let ghost = |order: u8, x: i16| UnitRow { order, order_target_x: x, order_target_y: 64, ..unit(1, UNIT_TYPE_GHOST, 1) };
    run(&mut detector, &frame(1, 1, &[ghost(3, i16::MIN)]));
    assert!(run(&mut detector, &frame(1, 2, &[ghost(ORDER_NUKE_PAINT, 640)])).is_empty());
    let events = run(&mut detector, &frame(1, 3, &[ghost(ORDER_NUKE_TRACK, i16::MIN)]));
    assert_eq!(kinds(&events), [(NUKE_DETECT, 1)]);
    assert_eq!((events[0].x, events[0].y, events[0].player), (640, 64, 1));
    assert!(run(&mut detector, &frame(1, 4, &[ghost(ORDER_NUKE_TRACK, i16::MIN)])).is_empty());
}

#[test]
fn the_match_tells_its_players_pause_result_end_and_a_replay_rewind() {
    let mut detector = Detector::default();
    let at = |match_id: u32, game_frame: u32, paused: u8, victory: u8, left: u8| {
        let mut frame = frame(match_id, game_frame, &[]);
        frame.sources = source::GAME | source::PLAYERS;
        frame.game.paused.push(paused);
        frame.game.local_result.push(u32::from(victory == 3));
        frame.players.push(PlayerRow { id: 1, victory, left_game: left, ..PlayerRow::UNKNOWN });
        frame
    };
    run(&mut detector, &at(1, 1, 0, 0, 0));
    let events = run(&mut detector, &at(1, 2, 1, 3, 1));
    assert_eq!(
        events.iter().map(|event| (event.kind, event.player, event.value)).collect::<Vec<_>>(),
        [(PAUSE, NO_PLAYER, 0), (PLAYER_LEFT, 1, 0), (PLAYER_RESULT, 1, 3)]
    );
    let mut out = Vec::new();
    detector.set_paused(true, ALL, &mut out);
    detector.set_paused(false, ALL, &mut out);
    assert_eq!(kinds(&out), [(RESUME, 0)]);
    out.clear();
    detector.end_match(ALL, &mut out);
    assert_eq!(out.iter().map(|event| (event.kind, event.type_id, event.game_frame)).collect::<Vec<_>>(), [(MATCH_END, 1, 2)]);

    let mut replay = |match_id: u32, game_frame: u32| {
        let mut frame = frame(match_id, game_frame, &[]);
        frame.flags = frame_flag::REPLAY;
        run(&mut detector, &frame)
    };
    assert_eq!(replay(2, 1).iter().map(|event| event.kind).collect::<Vec<_>>(), [MATCH_START]);
    replay(2, 900);
    let events = replay(3, 100);
    assert_eq!(events.iter().map(|event| (event.kind, event.type_id, event.value)).collect::<Vec<_>>(), [(REPLAY_SEEK, 100, 900)]);
}

#[test]
fn a_detector_that_joins_a_running_match_tells_no_start() {
    let mut detector = Detector::default();
    let running = frame(4, 500, &[unit(1, MARINE, 0)]);
    detector.join(&running);
    assert!(run(&mut detector, &running).is_empty());
    assert_eq!(kinds(&run(&mut detector, &frame(4, 501, &[]))), [(UNIT_DESTROY, 1)]);
}

#[test]
fn a_kind_outside_the_mask_is_not_told_and_needs_no_source() {
    let mut detector = Detector::default();
    run(&mut detector, &frame(1, 1, &[unit(1, MARINE, 0)]));
    let mut out = Vec::new();
    detector.observe(&frame(1, 2, &[unit(2, MARINE, 0)]), bit(UNIT_DESTROY), &mut out);
    assert_eq!(kinds(&out), [(UNIT_DESTROY, 1)]);
    assert_eq!(sources(bit(UNIT_DESTROY)), source::UNITS);
    assert_eq!(sources(bit(MATCH_START) | bit(GAME_SOUND)), 0);
    assert_eq!(sources(bit(UNIT_SHOW)), source::UNITS | source::RENDER | source::GAME | source::PLAYERS);
}

#[test]
fn units_read_again_after_a_frame_without_them_start_over_quietly() {
    let mut detector = Detector::default();
    run(&mut detector, &frame(1, 1, &[unit(1, MARINE, 0)]));
    let mut bare = frame(1, 2, &[]);
    bare.sources = 0;
    assert!(run(&mut detector, &bare).is_empty());
    assert!(run(&mut detector, &frame(1, 3, &[unit(2, MARINE, 0)])).is_empty());
    assert_eq!(kinds(&run(&mut detector, &frame(1, 4, &[]))), [(UNIT_DESTROY, 2)]);
}

#[test]
fn pings_come_from_the_recorded_minimap_ping_commands() {
    let mut detector = Detector::default();
    let mut players = frame(1, 1, &[]);
    players.sources = source::PLAYERS;
    players.players.push(PlayerRow { id: 4, storm_id: 2, ..PlayerRow::UNKNOWN });
    run(&mut detector, &players);
    let mut entries = Vec::new();
    for (game_frame, slot, command) in [(7u32, 2u8, vec![0x58, 0x40, 0x01, 0x20, 0x00]), (8, 2, vec![0x13, 0x01]), (9, 6, vec![0x58, 1, 0, 2, 0])] {
        entries.extend_from_slice(&game_frame.to_le_bytes());
        entries.extend_from_slice(&[slot, command.len() as u8]);
        entries.extend_from_slice(&command);
    }
    let mut out = Vec::new();
    detector.commands(&entries, &players, ALL, &mut out);
    assert_eq!(
        out.iter().map(|event| (event.kind, event.game_frame, event.player, event.x, event.y)).collect::<Vec<_>>(),
        [(MINIMAP_PING, 7, 4, 0x140, 0x20), (MINIMAP_PING, 9, NO_PLAYER, 1, 2)]
    );
}

#[test]
fn a_full_pool_of_units_tells_only_what_changed() {
    let mut detector = Detector::default();
    let units: Vec<UnitRow> = (0..1700u16).map(|slot| unit(crate::unit_id(slot, 1), MARINE, (slot % 8) as u8)).collect();
    let mut frame_at = frame(1, 1, &units);
    run(&mut detector, &frame_at);
    for row in 0..units.len() {
        frame_at.units.x[row] += 1;
    }
    frame_at.game_frame = 2;
    assert!(run(&mut detector, &frame_at).is_empty());
    let events = run(&mut detector, &frame(1, 3, &units[..1000]));
    assert_eq!(events.len(), 700);
    assert!(events.iter().all(|event| event.kind == UNIT_DESTROY));
}

#[test]
fn own_and_shared_cloaked_units_stay_in_sight_and_an_enemy_one_shows_when_detected() {
    let mut detector = Detector::default();
    let at = |game_frame: u32, detected_by: u32| {
        let units = [unit(1, MARINE, 0), unit(2, MARINE, 3), unit(3, MARINE, 1)];
        let mut frame = frame(1, game_frame, &units);
        frame.sources |= source::RENDER | source::GAME | source::PLAYERS;
        for id in 1..=3 {
            frame.render.push(RenderRow { unit: id, visible_to: 0b1, ..RenderRow::UNKNOWN });
        }
        frame.units.requires_detection.iter_mut().for_each(|hidden| *hidden = 1);
        frame.units.detected_by.iter_mut().for_each(|by| *by = detected_by);
        frame.players.push(PlayerRow { id: 3, shared_vision: 0b1, ..PlayerRow::UNKNOWN });
        frame.players.push(PlayerRow { id: 1, shared_vision: 0, ..PlayerRow::UNKNOWN });
        frame
    };
    run(&mut detector, &at(1, 0b1));
    let events = run(&mut detector, &at(2, 0));
    assert_eq!(kinds(&events), [(UNIT_HIDE, 3)], "the own and the sharing player's cloaked units stay; the enemy's goes undetected");
    assert_eq!(kinds(&run(&mut detector, &at(3, 0b1))), [(UNIT_SHOW, 3)]);
}

#[test]
fn a_worker_build_an_addon_and_a_building_morph_are_no_training() {
    const SCV: u16 = 7;
    const COMMAND_CENTER: u16 = 106;
    const COMSAT: u16 = 107;
    const HATCHERY: u16 = 131;
    const LAIR: u16 = 132;
    let none = UNIT_TYPE_NONE;
    let queued = |row: UnitRow, entry: u16| UnitRow { train_queue_0: entry, ..row };
    let mut detector = Detector::default();
    let units = |scv: u16, center: u16, hatchery: (u16, u16)| {
        [queued(unit(1, SCV, 0), scv), queued(unit(2, COMMAND_CENTER, 0), center), queued(unit(3, hatchery.0, 0), hatchery.1)]
    };
    run(&mut detector, &frame(1, 1, &units(none, none, (HATCHERY, none))));
    assert!(run(&mut detector, &frame(1, 2, &units(BARRACKS, COMSAT, (HATCHERY, LAIR)))).is_empty());
    let placed =
        run(&mut detector, &frame(1, 3, &[units(none, none, (LAIR, none)).as_slice(), &[UnitRow { completed: 0, ..unit(4, BARRACKS, 0) }]].concat()));
    assert_eq!(kinds(&placed), [(UNIT_MORPH, 3), (UNIT_CREATE, 4)]);
}

#[test]
fn an_egg_that_hatches_finishes_its_entry_and_one_cancelled_back_to_a_larva_cancels_it() {
    const ZERGLING: u16 = 37;
    const LARVA: u16 = 35;
    const EGG: u16 = 36;
    let none = UNIT_TYPE_NONE;
    let zerg = |unit_type: u16, entry: u16| UnitRow { train_queue_0: entry, ..unit(1, unit_type, 0) };
    let step = |detector: &mut Detector, game_frame: u32, row: UnitRow| {
        run(detector, &frame(1, game_frame, &[row])).iter().map(|event| (event.kind, event.type_id)).collect::<Vec<_>>()
    };
    let mut detector = Detector::default();
    step(&mut detector, 1, zerg(LARVA, none));
    assert_eq!(step(&mut detector, 2, zerg(EGG, ZERGLING)), [(UNIT_MORPH, u32::from(EGG)), (TRAIN_START, u32::from(ZERGLING))]);
    assert_eq!(step(&mut detector, 3, zerg(ZERGLING, none)), [(UNIT_MORPH, u32::from(ZERGLING)), (TRAIN_COMPLETE, u32::from(ZERGLING))]);
    step(&mut detector, 4, zerg(LARVA, none));
    step(&mut detector, 5, zerg(EGG, ZERGLING));
    assert_eq!(step(&mut detector, 6, zerg(EGG, ZERGLING)), []);
    assert_eq!(
        step(&mut detector, 7, zerg(ZERGLING, ZERGLING)),
        [(UNIT_MORPH, u32::from(ZERGLING)), (TRAIN_COMPLETE, u32::from(ZERGLING))],
        "a queue the hatch leaves"
    );
    step(&mut detector, 8, zerg(LARVA, none));
    step(&mut detector, 9, zerg(EGG, ZERGLING));
    assert_eq!(step(&mut detector, 10, zerg(LARVA, none)), [(UNIT_MORPH, u32::from(LARVA)), (TRAIN_CANCEL, u32::from(ZERGLING))]);
    step(&mut detector, 11, zerg(EGG, ZERGLING));
    let gone = run(&mut detector, &frame(1, 12, &[])).iter().map(|event| (event.kind, event.type_id)).collect::<Vec<_>>();
    assert_eq!(gone, [(UNIT_DESTROY, u32::from(EGG)), (TRAIN_CANCEL, u32::from(ZERGLING))], "the game removes a cancelled egg");
}
