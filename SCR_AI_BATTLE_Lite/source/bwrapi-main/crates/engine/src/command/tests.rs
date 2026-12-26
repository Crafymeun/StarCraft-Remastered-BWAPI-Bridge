use bwrapi_layout::orders::*;
use bwrapi_layout::packet;
use bwrapi_layout::unit_status::*;

use super::encode::short;
use super::*;
use crate::unit_id;

fn facts(unit_type: u16) -> UnitFacts {
    UnitFacts { unit_type, x: 100, y: 200, status: 0 }
}

fn target() -> TargetFacts {
    TargetFacts { unit_type: 0, x: 300, y: 400, selection_pointer: 0x5000_0010 }
}

fn packet_of(operation: Operation) -> ([u8; PACKET_BYTES], usize) {
    match operation {
        Operation::Packet { bytes, len } => (bytes, len),
        other => panic!("expected a packet, got {other:?}"),
    }
}

fn bytes_of(kind: u32, source: u16, set: impl FnOnce(&mut UnitCommand)) -> Vec<u8> {
    let mut command = UnitCommand { kind, units: &[1], target: 2, ..UnitCommand::default() };
    set(&mut command);
    assert_eq!(check(&command), Ok(()), "kind {kind}");
    let (bytes, len) = packet_of(build(&command, &facts(source), Some(&target())).unwrap());
    bytes[..len].to_vec()
}

fn order_of(kind: u32, source: u16, set: impl FnOnce(&mut UnitCommand)) -> (u8, bool) {
    let mut command = UnitCommand { kind, units: &[1], target: 2, ..UnitCommand::default() };
    set(&mut command);
    assert_eq!(check(&command), Ok(()), "kind {kind}");
    match build(&command, &facts(source), Some(&target())).unwrap() {
        Operation::TargetOrder { order, queued, .. } => (order, queued),
        other => panic!("expected a target order, got {other:?}"),
    }
}

#[test]
fn simple_unit_commands_encode_their_packets() {
    use command_kind::*;
    let none = |_: &mut UnitCommand| {};
    for (kind, expected) in [
        (HOLD_POSITION, vec![0x2b, 0]),
        (RETURN_CARGO, vec![0x1e, 0]),
        (BURROW, vec![0x2c, 0]),
        (UNBURROW, vec![0x2d, 0]),
        (CLOAK, vec![0x21, 0]),
        (DECLOAK, vec![0x22, 0]),
        (SIEGE, vec![0x26, 0]),
        (UNSIEGE, vec![0x25, 0]),
        (HALT_CONSTRUCTION, vec![0x1a, 0]),
        (CANCEL_CONSTRUCTION, vec![0x18]),
        (CANCEL_ADDON, vec![0x34]),
        (CANCEL_TRAIN, vec![0x20, 0xfe, 0]),
        (CANCEL_RESEARCH, vec![0x31]),
        (CANCEL_UPGRADE, vec![0x33]),
    ] {
        assert_eq!(bytes_of(kind, 7, none), expected, "kind {kind}");
    }
    assert_eq!(bytes_of(HOLD_POSITION, 7, |c| c.queued = true), vec![0x2b, 1]);
    for slot in [3, 0xfe, 0xff, 0x80] {
        assert_eq!(bytes_of(CANCEL_TRAIN_SLOT, 106, |c| c.slot = slot), vec![0x20, slot as u8, 0]);
    }
    assert_eq!(bytes_of(LIFT, 106, none), vec![0x2f, 100, 0, 200, 0]);
    assert_eq!(bytes_of(UNLOAD_ALL, unit_type::BUNKER, none), vec![packet::UNLOAD_ALL, 0]);
    assert_eq!(bytes_of(CANCEL_MORPH, 106, none), vec![0x18]);
    assert_eq!(bytes_of(CANCEL_MORPH, 37, none), vec![0x19]);
    assert_eq!(bytes_of(MORPH, 37, |c| c.type_id = 38), vec![0x23, 38, 0]);
    assert_eq!(bytes_of(MORPH, 37, |c| c.type_id = 131), vec![0x35, 131, 0]);
    assert_eq!(bytes_of(USE_TECH, 7, |c| c.type_id = 0), vec![0x36]);
    assert_eq!(bytes_of(USE_TECH, 5, |c| c.type_id = 5), vec![0x26, 0]);
    assert_eq!(bytes_of(USE_TECH, 30, |c| c.type_id = 5), vec![0x25, 0]);
}

#[test]
fn placement_commands_use_their_orders_and_types() {
    use command_kind::*;
    let tile = |c: &mut UnitCommand| {
        c.x = 40;
        c.y = 30;
    };
    assert_eq!(bytes_of(LAND, 106, tile), vec![packet::PLACE, 0x47, 40, 0, 30, 0, 106, 0]);
    assert_eq!(bytes_of(PLACE_COP, 106, tile), vec![packet::PLACE, 155, 40, 0, 30, 0, 106, 0]);
    assert_eq!(bytes_of(BUILD_ADDON, 106, |c| c.type_id = 107), vec![packet::PLACE, 0x24, 5, 0, 5, 0, 107, 0]);
}

#[test]
fn position_orders_carry_their_order_ids() {
    use command_kind::*;
    let at = |c: &mut UnitCommand| {
        c.x = 50;
        c.y = 60;
    };
    let order = |kind, source, set: &dyn Fn(&mut UnitCommand)| {
        let bytes = bytes_of(kind, source, |c| {
            at(c);
            set(c)
        });
        assert_eq!(bytes[0], 0x15);
        (bytes[9], bytes[10])
    };
    assert_eq!(order(SET_RALLY_POSITION, 106, &|_| {}), (40, 0));
    assert_eq!(order(PATROL, 0, &|c| c.queued = true), (152, 1));
    assert_eq!(order(UNLOAD_ALL_POSITION, 11, &|_| {}), (112, 0));
    assert_eq!(order(USE_TECH_POSITION, 1, &|c| c.type_id = 3), (132, 0));
    let bytes = bytes_of(UNLOAD_ALL, 11, |_| {});
    assert_eq!((&bytes[1..5], bytes[9]), (&[100u8, 0, 200, 0][..], 112));
    let click = bytes_of(RIGHT_CLICK_POSITION, 0, |c| {
        at(c);
        c.queued = true;
    });
    assert_eq!(click, vec![packet::RIGHT_CLICK, 50, 0, 60, 0, 0, 0, 0xe4, 0, 1]);
}

#[test]
fn target_orders_carry_their_order_ids() {
    use command_kind::*;
    let none = |_: &mut UnitCommand| {};
    assert_eq!(order_of(SET_RALLY_UNIT, 106, none), (39, false));
    assert_eq!(order_of(FOLLOW, 0, |c| c.queued = true), (49, true));
    assert_eq!(order_of(REPAIR, 7, none), (34, false));
    assert_eq!(order_of(LOAD, unit_type::BUNKER, none), (95, false));
    assert_eq!(order_of(LOAD, 11, |c| c.queued = true), (94, true));
    assert_eq!(order_of(USE_TECH_UNIT, 1, |c| c.type_id = 1), (115, false));
    assert_eq!(order_of(USE_TECH_UNIT, 1, |c| c.type_id = 2), (122, false));
    assert_eq!(order_of(USE_TECH_UNIT, 63, |c| c.type_id = 20), (CUNIT_ORDER_CAST_HALLUCINATION, false));
    let at_position = UnitCommand { kind: USE_TECH_POSITION, type_id: 20, x: 50, y: 60, units: &[1], ..UnitCommand::default() };
    assert_eq!(build(&at_position, &facts(63), None), Err(Refusal::TechShape));
}

#[test]
fn unit_targets_the_game_names_by_wire_id_go_to_the_executor() {
    use command_kind::*;
    let one = |kind| UnitCommand { kind, units: &[1], target: 2, queued: true, ..UnitCommand::default() };
    assert_eq!(
        build(&one(SMART_TARGET_UNIT), &facts(0), Some(&target())),
        Ok(Operation::SmartTarget { x: 300, y: 400, target_selection_pointer: 0x5000_0010, queued: true })
    );
    for carrier in [unit_type::BUNKER, unit_type::DROPSHIP, unit_type::SHUTTLE, unit_type::OVERLORD, unit_type::HERO_YGGDRASILL] {
        let transport = TargetFacts { unit_type: carrier, ..target() };
        assert!(matches!(build(&one(LOAD), &facts(0), Some(&transport)), Ok(Operation::SmartTarget { .. })));
    }
    assert_eq!(build(&one(LOAD), &facts(0), Some(&target())), Err(Refusal::NoCargoSpace));
    assert!(matches!(build(&one(LOAD), &facts(125), Some(&target())), Ok(Operation::TargetOrder { order: 95, .. })));
    let unload = UnitCommand { queued: false, ..one(UNLOAD) };
    assert_eq!(build(&unload, &facts(125), Some(&target())), Ok(Operation::UnloadUnit { target_selection_pointer: 0x5000_0010 }));
}

#[test]
fn shape_checks_by_kind() {
    use command_kind::*;
    let one = |kind| UnitCommand { kind, units: &[1], target: 2, ..UnitCommand::default() };
    assert_eq!(bytes_of(SIEGE, 7, |c| c.queued = true), vec![0x26, 0]);
    assert_eq!(bytes_of(STOP, 7, |c| c.text = b"unused"), vec![0x1a, 0]);
    assert_eq!(check(&UnitCommand { units: &[1, 3], ..one(BUILD) }), Err(Refusal::OneActor));
    assert_eq!(check(&UnitCommand { slot: 256, ..one(CANCEL_TRAIN_SLOT) }), Err(Refusal::SlotRange));
    assert_eq!(check(&UnitCommand { x: -1, y: 5, ..one(PLACE_COP) }), Ok(()));
    for kind in [TRAIN, MORPH, LIFT, UNLOAD] {
        assert_eq!(check(&UnitCommand { units: &[1, 3, 4], ..one(kind) }), Ok(()), "kind {kind}");
    }
    for kind in [TRAIN, MORPH, BUILD_ADDON] {
        for type_id in [228, 229, 233, 9999] {
            assert_eq!(check(&UnitCommand { type_id, ..one(kind) }), Err(Refusal::UnknownUnitType), "kind {kind} type {type_id}");
        }
        assert_eq!(check(&UnitCommand { type_id: 227, ..one(kind) }), Ok(()), "kind {kind}");
        assert_eq!(check(&UnitCommand { type_id: 70_000, ..one(kind) }), Err(Refusal::TypeRange16), "kind {kind}");
    }
    assert!(reads_front_unit(LOAD));
    assert!(reads_front_unit(ATTACK_UNIT));
    assert!(reads_front_unit(TRAIN));
    assert!(reads_front_unit(UNLOAD_ALL));
    assert!(reads_front_unit(CANCEL_MORPH));
    assert!(reads_front_unit(USE_TECH));
    assert!(!reads_front_unit(STOP));
    assert!(!reads_front_unit(ATTACK_POSITION));
    assert!(!reads_front_unit(USE_TECH_UNIT));
}

#[test]
fn toggle_techs_follow_the_status_flags() {
    use command_kind::USE_TECH;
    let toggle = |type_id, status| {
        let command = UnitCommand { kind: USE_TECH, type_id, units: &[1], ..UnitCommand::default() };
        let facts = UnitFacts { status, ..facts(0) };
        let (bytes, len) = packet_of(build(&command, &facts, None).unwrap());
        bytes[..len].to_vec()
    };
    for tech in [9, 10] {
        assert_eq!(toggle(tech, 0), vec![0x21, 0]);
        assert_eq!(toggle(tech, CUNIT_STATUS_CLOAKED), vec![0x22, 0]);
        assert_eq!(toggle(tech, CUNIT_STATUS_CLOAKED | CUNIT_STATUS_BURROWED), vec![0x21, 0]);
    }
    assert_eq!(toggle(11, 0), vec![0x2c, 0]);
    assert_eq!(toggle(11, CUNIT_STATUS_BURROWED), vec![0x2d, 0]);
}

#[test]
fn merges_select_the_partner_and_send_the_merge_opcode() {
    use command_kind::USE_TECH_UNIT;
    for (tech, opcode) in [(23, 0x2a), (28, 0x5a)] {
        let command = UnitCommand { kind: USE_TECH_UNIT, type_id: tech, units: &[1], target: 2, ..UnitCommand::default() };
        assert_eq!(check(&command), Ok(()));
        assert_eq!(build(&command, &facts(67), Some(&target())), Ok(Operation::Merge { partner_selection_pointer: 0x5000_0010, opcode }));
        let bare = UnitCommand { target: 0, ..command };
        assert_eq!(check(&bare), Ok(()));
        assert_eq!(build(&bare, &facts(67), None), short(&[opcode]));
        let other = UnitCommand { type_id: 1, target: 0, ..bare };
        assert_eq!(check(&other), Err(Refusal::NeedsTarget));
    }
}

#[test]
fn player_game_commands_check_their_arguments_and_encode_bwapi_packets() {
    use game_command_kind::*;
    let game = |kind, x, y| UnitCommand { kind, x, y, ..UnitCommand::default() };
    assert_eq!(check(&game(SET_ALLIES, 3, 2)), Ok(()));
    assert_eq!(check(&game(SET_ALLIES, 11, 1)), Ok(()));
    assert!(check(&game(SET_ALLIES, 12, 1)).is_err());
    assert_eq!(check(&game(SET_ALLIES, 3, 3)), Ok(()));
    assert!(check(&game(SET_ALLIES, 3, 4)).is_err());
    assert_eq!(check(&game(SET_VISION, 0, 1)), Ok(()));
    assert!(check(&game(SET_VISION, -1, 1)).is_err());
    assert!(check(&game(SET_VISION, 1, 2)).is_err());
    let explored = |slot, type_id, region: [i32; 4]| {
        let [x, y, width, height] = region;
        UnitCommand { kind: SET_EXPLORED, slot, type_id, x, y, width, height, ..UnitCommand::default() }
    };
    assert_eq!(check(&explored(11, 0, [0; 4])), Ok(()));
    assert_eq!(check(&explored(3, 1, [2, 3, 4, 2])), Ok(()));
    assert!(check(&explored(12, 1, [0; 4])).is_err());
    assert!(check(&explored(0, 2, [0; 4])).is_err());
    assert!(check(&explored(0, 1, [-1, 0, 0, 0])).is_err());
    assert!(check(&explored(0, 1, [0, 0, 0, -1])).is_err());
    assert_eq!(check(&game(SET_PLAYER_COLOR, 11, 255)), Ok(()));
    assert!(check(&game(SET_PLAYER_COLOR, 12, 0)).is_err());
    assert!(check(&game(SET_PLAYER_COLOR, -1, 0)).is_err());
    assert!(check(&game(SET_PLAYER_COLOR, 0, 256)).is_err());
    assert!(check(&game(SET_PLAYER_COLOR, 0, -1)).is_err());
    assert_eq!(explored_region(10, 8, &explored(0, 0, [5, 5, 0, 0])), (0..10, 0..8));
    assert_eq!(explored_region(10, 8, &explored(0, 0, [2, 3, 4, 2])), (2..6, 3..5));
    assert_eq!(explored_region(10, 8, &explored(0, 0, [8, 6, 9, 9])), (8..10, 6..8));
    let (columns, rows) = explored_region(10, 8, &explored(0, 0, [20, 20, 1, 1]));
    assert!(columns.is_empty() && rows.is_empty());
    let (columns, _) = explored_region(10, 8, &explored(0, 0, [2, 3, 0, 4]));
    assert!(columns.is_empty());
    assert_eq!(check(&game(SET_REVEAL_ALL, 1, 0)), Ok(()));
    assert!(check(&game(SET_REVEAL_ALL, 2, 0)).is_err());
    assert_eq!(check(&game(PING_MINIMAP, -5, 70_000)), Ok(()));
    assert!(check(&game(SET_MAP, 0, 0)).is_err());
    assert_eq!(check(&game(USE_CHEAT, 0x10, 0)), Ok(()));
    assert_eq!(check(&game(USE_CHEAT, 0x14, 0)), Err(Refusal::CheatValue));
    assert_eq!(check(&game(USE_CHEAT, 0x20, 0)), Err(Refusal::CheatValue));
    assert_eq!(check(&UnitCommand { text: b"maps\\x.scm", ..game(SET_MAP, 0, 0) }), Ok(()));

    let row = 1 | 2 << 4;
    assert_eq!(alliance_packet(row, 2, 0), [0x0e, 1, 0, 0, 0]);
    assert_eq!(alliance_packet(row, 1, 2), [0x0e, 0x29, 0, 0, 0]);
    assert_eq!(alliance_packet(0, 11, 1), [0x0e, 0, 0, 0x40, 0]);
    assert_eq!(alliance_packet(row, 2, 1), [0x0e, 0x11, 0, 0, 0]);
    assert_eq!(alliance_packet(1 << 4, 2, 2), [0x0e, 0x20, 0, 0, 0]);
    assert_eq!(alliance_packet(1 << 4, 2, 3), [0x0e, 0x30, 0, 0, 0]);
    assert_eq!(alliance_packet(2 << 4, 2, 1), [0x0e, 0x10, 0, 0, 0]);
    assert_eq!(vision_packet(0x0001, 3, true), [0x0d, 0x09, 0]);
    assert_eq!(vision_packet(0x0109, 3, false), [0x0d, 0x01, 0x01]);
    assert_eq!(minimap_ping_packet(320, -8), [0x58, 0x40, 0x01, 0xf8, 0xff]);
}

#[test]
fn game_commands_name_no_units_and_text_kinds_need_text() {
    use game_command_kind::*;
    let game = |kind| UnitCommand { kind, ..UnitCommand::default() };
    assert_eq!(check(&game(PAUSE)), Ok(()));
    assert_eq!(game_packet(PAUSE), Some(packet::PAUSE));
    assert_eq!(game_packet(LEAVE), None);
    assert_eq!(check(&UnitCommand { units: &[1], target: 2, ..game(RESUME) }), Ok(()));
    assert_eq!(check(&game(PRINT_TEXT)), Ok(()));
    assert_eq!(check(&game(SEND_TEXT)), Ok(()));
    assert_eq!(check(&UnitCommand { text: b"gg", ..game(SEND_TEXT) }), Ok(()));
    assert!(check(&UnitCommand { text: &[0xff], ..game(SEND_TEXT) }).is_err());
    assert_eq!(check(&UnitCommand { text: &[b'm'; 259], ..game(SET_MAP) }), Ok(()));
    assert!(check(&UnitCommand { text: &[b'm'; 260], ..game(SET_MAP) }).is_err());
    assert_eq!(check(&UnitCommand { text: &[0; 300], ..game(PAUSE) }), Ok(()));
    let euro_signs = String::from_utf8(vec![0xe2, 0x82, 0xac]).unwrap().repeat(510);
    assert_eq!(check(&UnitCommand { text: euro_signs.as_bytes(), ..game(PRINT_TEXT) }), Ok(()));
    assert_eq!(check(&UnitCommand { text: &[b'p'; 5000], ..game(PRINT_TEXT) }), Ok(()));
    assert!(check(&UnitCommand { text: b"a\0b", ..game(PRINT_TEXT) }).is_err());
    assert!(check(&game(SET_FRAME_SKIP)).is_err());
    assert_eq!(check(&UnitCommand { x: -1, ..game(SET_SPEED) }), Ok(()));
}

#[test]
fn only_unload_keeps_the_selection() {
    let unload = UnitCommand { kind: command_kind::UNLOAD, target: 2, units: &[1], keep_selection: true, ..UnitCommand::default() };
    assert_eq!(check(&unload), Ok(()));
    assert!(keeps_selection(&unload));
    let stop = UnitCommand { kind: command_kind::STOP, target: 0, ..unload };
    assert_eq!(check(&stop), Ok(()));
    assert!(!keeps_selection(&stop));
}

#[test]
fn move_and_attack_position_encode_the_order_wire_format() {
    let move_command = UnitCommand { kind: command_kind::MOVE, x: 640, y: 96, queued: true, units: &[1], ..UnitCommand::default() };
    let mut expected = [0u8; PACKET_BYTES];
    expected[0] = 0x15;
    expected[1..3].copy_from_slice(&640u16.to_le_bytes());
    expected[3..5].copy_from_slice(&96u16.to_le_bytes());
    expected[7..9].copy_from_slice(&MARKER_NONE.to_le_bytes());
    expected[9] = 6;
    expected[10] = 1;
    assert_eq!(packet_of(build(&move_command, &facts(7), None).unwrap()), (expected, 11));

    let attack = UnitCommand { kind: command_kind::ATTACK_POSITION, x: 100, y: 100, units: &[1], ..UnitCommand::default() };
    let (bytes, _) = packet_of(build(&attack, &facts(0), None).unwrap());
    assert_eq!(bytes[9], 14);
    let (bytes, _) = packet_of(build(&attack, &facts(unit_type::INFESTED_TERRAN), None).unwrap());
    assert_eq!(bytes[9], 8);
}

#[test]
fn attack_unit_and_gather_become_target_orders() {
    let mut attack = UnitCommand { kind: command_kind::ATTACK_UNIT, target: 2, units: &[1], ..UnitCommand::default() };
    match build(&attack, &facts(0), Some(&target())).unwrap() {
        Operation::TargetOrder { x, y, target_selection_pointer, order, queued } => {
            assert_eq!((x, y, target_selection_pointer, order, queued), (300, 400, 0x5000_0010, 8, false));
        }
        _ => panic!("expected a target order"),
    }
    for (source, order) in [(7u16, 8u8), (72, 53), (81, 59), (106, 19)] {
        match build(&attack, &facts(source), Some(&target())) {
            Ok(Operation::TargetOrder { order: got, .. }) => assert_eq!(got, order),
            _ => panic!("expected a target order"),
        }
    }
    attack.kind = command_kind::GATHER;
    attack.queued = true;
    match build(&attack, &facts(41), Some(&target())).unwrap() {
        Operation::TargetOrder { order, queued, .. } => assert_eq!((order, queued), (79, true)),
        _ => panic!("expected a target order"),
    }
}

#[test]
fn train_picks_its_opcode_from_the_source_type() {
    let mut train = UnitCommand { kind: command_kind::TRAIN, type_id: 7, units: &[1], ..UnitCommand::default() };
    for (source, opcode) in [(35u16, 0x23u8), (131, 0x35), (72, packet::TRAIN_FIGHTER), (106, packet::TRAIN)] {
        let (bytes, len) = packet_of(build(&train, &facts(source), None).unwrap());
        assert_eq!(bytes[0], opcode);
        assert_eq!((len, &bytes[1..3]), if opcode == packet::TRAIN_FIGHTER { (1, &[0u8, 0][..]) } else { (3, &[7u8, 0][..]) });
    }
    train.type_id = 0x102;
    let (bytes, _) = packet_of(build(&train, &facts(106), None).unwrap());
    assert_eq!(&bytes[1..3], &[0x02, 0x01]);
}

#[test]
fn packet_lengths_match_the_game_command_table() {
    use bwrapi_layout::command_length;
    let mut packets = vec![(cheat_packet(0).to_vec(), cheat_packet(0).len())];
    for source in [35u16, 72, 106, 125] {
        for kind in [command_kind::TRAIN, command_kind::UNLOAD_ALL, command_kind::RIGHT_CLICK_POSITION, command_kind::BUILD] {
            let command = UnitCommand { kind, type_id: 109, x: 40, y: 30, units: &[1], ..UnitCommand::default() };
            if let Ok(Operation::Packet { bytes, len }) = build(&command, &facts(source), None) {
                packets.push((bytes[..len].to_vec(), len));
            }
        }
    }
    for kind in [game_command_kind::PAUSE, game_command_kind::RESUME, game_command_kind::RESTART] {
        packets.push((vec![game_packet(kind).unwrap()], 1));
    }
    assert!(packets.len() > 8);
    for (bytes, len) in packets {
        assert_eq!(command_length(bytes[0], bytes[1..].first().copied().unwrap_or(0)), Some(len), "packet {:#x}", bytes[0]);
    }
}

#[test]
fn build_picks_the_placement_order_of_the_type() {
    let mut build_command = UnitCommand { kind: command_kind::BUILD, type_id: 109, x: 40, y: 30, units: &[1], ..UnitCommand::default() };
    let (bytes, _) = packet_of(build(&build_command, &facts(7), None).unwrap());
    assert_eq!(&bytes[..8], &[packet::PLACE, 30, 40, 0, 30, 0, 109, 0]);

    build_command.type_id = 156;
    let (bytes, _) = packet_of(build(&build_command, &facts(64), None).unwrap());
    assert_eq!(bytes[1], 31);

    build_command.type_id = 107;
    let (bytes, _) = packet_of(build(&build_command, &facts(7), None).unwrap());
    assert_eq!(bytes[1], 0x24);

    build_command.type_id = 134;
    let (bytes, _) = packet_of(build(&build_command, &facts(134), None).unwrap());
    assert_eq!(bytes[1], 0x2e);

    for (type_id, order) in [(0, 30), (35, 25), (64, 31), (128, 0), (176, 0), (189, 31), (190, 30), (201, 25)] {
        build_command.type_id = type_id;
        let (bytes, _) = packet_of(build(&build_command, &facts(7), None).unwrap());
        assert_eq!(bytes[1], order, "type {type_id}");
    }
}

#[test]
fn research_upgrade_and_stop_encode_fixed_packets() {
    let mut command = UnitCommand { kind: command_kind::RESEARCH, type_id: 2, units: &[1], ..UnitCommand::default() };
    assert_eq!(&packet_of(build(&command, &facts(112), None).unwrap()).0[..2], &[0x30, 2]);
    command.kind = command_kind::UPGRADE;
    command.type_id = 16;
    assert_eq!(&packet_of(build(&command, &facts(122), None).unwrap()).0[..2], &[0x32, 16]);
    command.kind = command_kind::STOP;
    assert_eq!(&packet_of(build(&command, &facts(7), None).unwrap()).0[..2], &[0x1a, 0]);
    assert_eq!(&packet_of(build(&command, &facts(81), None).unwrap()).0[..1], &[0x1c]);
    command.queued = true;
    assert_eq!(&packet_of(build(&command, &facts(7), None).unwrap()).0[..2], &[0x1a, 1]);
}

#[test]
fn check_rejects_shape_errors_and_kinds_outside_the_supported_set() {
    let base = UnitCommand { kind: command_kind::MOVE, x: 5, y: 5, units: &[1], ..UnitCommand::default() };
    assert!(check(&base).is_ok());
    assert_eq!(check(&UnitCommand { units: &[], ..base.clone() }), Err(Refusal::NoActors));
    assert_eq!(check(&UnitCommand { x: -1, ..base.clone() }), Err(Refusal::XRange));
    assert_eq!(check(&UnitCommand { units: &[0], ..base.clone() }), Err(Refusal::NotUnitId));
    assert_eq!(check(&UnitCommand { units: &[1 << 24], ..base.clone() }), Err(Refusal::NotUnitId));
    assert_eq!(check(&UnitCommand { kind: 99, ..base.clone() }), Err(Refusal::UnknownKind));
    assert_eq!(check(&UnitCommand { kind: 9999, units: &[], ..base.clone() }), Err(Refusal::UnknownKind));
    let train = UnitCommand { kind: command_kind::TRAIN, type_id: 7, units: &[1], ..UnitCommand::default() };
    let queued_train = UnitCommand { queued: true, ..train.clone() };
    assert_eq!(check(&queued_train), Ok(()));
    assert_eq!(build(&queued_train, &facts(106), None), build(&train, &facts(106), None));
    assert_eq!(check(&UnitCommand { type_id: 256, kind: command_kind::RESEARCH, units: &[1], ..UnitCommand::default() }), Err(Refusal::TypeRange8));
    let gather = UnitCommand { kind: command_kind::GATHER, units: &[1], ..UnitCommand::default() };
    assert_eq!(check(&gather), Err(Refusal::NeedsTarget));
    assert!(check(&UnitCommand { target: 2, ..gather.clone() }).is_ok());
    assert_eq!(check(&UnitCommand { target: 1 << 24, ..gather.clone() }), Err(Refusal::NotUnitId));
    let stray = UnitCommand { target: 1 << 24, ..base.clone() };
    assert_eq!((check(&stray), named_target(&stray)), (Ok(()), None));
    assert_eq!(named_target(&UnitCommand { target: 2, ..gather }), Some(2));
    assert_eq!(check(&UnitCommand { units: &(1..=3400u64).collect::<Vec<_>>(), kind: command_kind::STOP, ..UnitCommand::default() }), Ok(()));
}

#[test]
fn selection_kinds_name_up_to_a_selection_and_group_kinds_name_a_group() {
    use command_kind::*;
    let ids: Vec<u64> = (1..=13).collect();
    let named = |kind, count: usize| UnitCommand { kind, units: &ids[..count], ..UnitCommand::default() };
    for kind in [SELECT, SELECT_ADD, SELECT_REMOVE] {
        assert_eq!(check(&named(kind, 1)), Ok(()));
        assert_eq!(check(&named(kind, 12)), Ok(()));
        assert_eq!(check(&named(kind, 0)), Err(Refusal::SelectionSize));
        assert_eq!(check(&named(kind, 13)), Err(Refusal::SelectionSize));
        assert!(check(&UnitCommand { units: &[1 << 24], ..named(kind, 1) }).is_err());
    }
    for kind in [GROUP_SET, GROUP_ADD, GROUP_SELECT] {
        assert_eq!(check(&UnitCommand { slot: 17, ..named(kind, 0) }), Ok(()));
        assert_eq!(check(&UnitCommand { slot: 18, ..named(kind, 0) }), Err(Refusal::GroupRange));
        assert!(check(&UnitCommand { slot: 1, ..named(kind, 1) }).is_err());
        assert!(!acts_on_selection(&named(kind, 0)));
    }
    assert!(acts_on_selection(&named(MOVE, 0)));
    assert!(acts_on_selection(&named(PLACE_COP, 0)));
    assert!(!acts_on_selection(&named(MOVE, 1)));
    assert!(!acts_on_selection(&named(game_command_kind::PAUSE, 0)));
}

/// A command to a set of units takes its order from the first named unit, for each group of 12 it selects; a group the
/// command optimizer flushes has no first unit but for its six kinds, also for a group of one.
#[test]
fn an_optimizer_group_takes_the_order_for_no_particular_unit() {
    let sent = |kind, unit_type, as_group| {
        let command = UnitCommand { kind, units: &[1, 2], x: 50, y: 60, as_group, ..UnitCommand::default() };
        let front = facts(unit_type);
        let (bytes, len) = packet_of(build(&command, &order_facts(&command, &front), None).unwrap());
        bytes[..len].to_vec()
    };
    assert_eq!(sent(command_kind::STOP, unit_type::REAVER, false), vec![packet::REAVER_STOP]);
    assert_eq!(sent(command_kind::STOP, unit_type::CARRIER, true), vec![packet::STOP, 0]);
    assert_eq!(sent(command_kind::ATTACK_POSITION, unit_type::INFESTED_TERRAN, false)[9], CUNIT_ORDER_ATTACK_1);
    assert_eq!(sent(command_kind::ATTACK_POSITION, unit_type::INFESTED_TERRAN, true)[9], CUNIT_ORDER_ATTACK_MOVE);
    let train = UnitCommand { kind: command_kind::TRAIN, type_id: 73, units: &[1], as_group: true, ..UnitCommand::default() };
    assert_eq!(order_facts(&train, &facts(72)).unit_type, 72);
}

#[test]
fn a_one_unit_placement_flagged_as_a_group_is_still_made_from_its_unit() {
    use command_kind::*;
    for (kind, type_id, source) in [(LAND, 0, 106), (PLACE_COP, 0, 214), (BUILD_ADDON, 107, 106), (BUILD, 134, 134)] {
        let alone = UnitCommand { kind, type_id, x: 40, y: 30, units: &[1], ..UnitCommand::default() };
        let grouped = UnitCommand { as_group: true, ..alone.clone() };
        let front = facts(source);
        assert_eq!(build(&grouped, &order_facts(&grouped, &front), None), build(&alone, &front, None), "kind {kind}");
    }
}

#[test]
fn build_fails_without_a_target_when_the_kind_needs_one() {
    let attack = UnitCommand { kind: command_kind::ATTACK_UNIT, target: 2, units: &[1], ..UnitCommand::default() };
    assert_eq!(build(&attack, &facts(0), None), Err(Refusal::NeedsTarget));
}

#[test]
fn network_settings_check_their_domain_and_encode_the_game_packets() {
    use game_command_kind::*;
    let game = |kind, x, y| UnitCommand { kind, x, y, ..UnitCommand::default() };
    for (setting, silent) in [(0, 0), (1, 0), (2, 1)] {
        assert_eq!(check(&game(SET_LATENCY, setting, silent)), Ok(()));
    }
    for (setting, silent) in [(3, 0), (-1, 0), (0, 2), (0, -1)] {
        assert_eq!(check(&game(SET_LATENCY, setting, silent)), Err(Refusal::LatencyValue));
    }
    assert_eq!(check(&game(SET_TURN_RATE, 1, 0)), Ok(()));
    assert_eq!(check(&game(SET_TURN_RATE, 24, 0)), Ok(()));
    for rate in [0, 25, -1, 256] {
        assert_eq!(check(&game(SET_TURN_RATE, rate, 0)), Err(Refusal::TurnRateValue));
    }
    for depth in [0, 1, 15] {
        assert_eq!(check(&game(SET_NET_DEPTH, depth, 0)), Ok(()));
    }
    for depth in [-1, 16] {
        assert_eq!(check(&game(SET_NET_DEPTH, depth, 0)), Err(Refusal::NetDepthValue));
    }
    for apm in [0, 1, 1_000_000] {
        assert_eq!(check(&game(SET_HUD_APM, apm, 0)), Ok(()));
    }
    for apm in [-1, 1_000_001] {
        assert_eq!(check(&game(SET_HUD_APM, apm, 0)), Err(Refusal::ApmValue));
    }
    assert!(
        [SET_LATENCY, SET_TURN_RATE, SET_NET_DEPTH, ADD_FOG_SPRITES, SET_HUD_APM].into_iter().all(is_game_command)
            && !is_game_command(SET_HUD_APM + 1)
    );
    let fog_sprites = |units| UnitCommand { kind: ADD_FOG_SPRITES, units, ..UnitCommand::default() };
    let (named, unnamed) = ([unit_id(3, 1), unit_id(1699, 0)], [unit_id(3, 1), 0]);
    assert_eq!(check(&fog_sprites(&named)), Ok(()));
    assert_eq!(check(&fog_sprites(&[])), Err(Refusal::NoFogSpriteUnits));
    assert_eq!(check(&fog_sprites(&unnamed)), Err(Refusal::NotUnitId));
    assert_eq!(latency_packet(2, false), [0x55, 2]);
    assert_eq!(latency_packet(0, true), [0x55, 0x80]);
    assert_eq!(latency_packet(1, true), [0x55, 0x81]);
    assert_eq!(turn_rate_packet(12), [0x5f, 12]);
    assert_eq!(packet::command_length(0x55, 0), Some(2));
    assert_eq!(packet::command_length(0x5f, 0), Some(2));
}
