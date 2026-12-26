use super::*;
use bwrapi_protocol::draw::target_edge;

const SIZE: [f64; 2] = [1280.0, 960.0];

fn unit(id: u64, collision: Rect) -> Unit {
    Unit { id, collision, picture: None, orders: None }
}

fn frame() -> Frame {
    Frame {
        number: 0,
        size: SIZE,
        game: [640.0, 480.0],
        units: vec![
            unit(7, [100.0, 200.0, 140.0, 260.0]),
            Unit { picture: Some([90.0, 180.0, 150.0, 262.0]), orders: Some((40, 43)), ..unit(9, [1400.0, 10.0, 1440.0, 50.0]) },
        ],
        parts: vec![(part::COMMAND_CARD, [992.0, 708.0, 1280.0, 960.0]), (part::CURSOR, [600.0, 400.0, 640.0, 440.0])],
        controls: vec![("glumain".to_owned(), 12, [0.0, 690.0, 320.0, 730.0])],
        minimap: Some(([12.0, 728.0, 268.0, 920.0], [4096.0, 3072.0])),
    }
}

fn on(kind: u8, id: u64, at: [f32; 2], span: [f32; 2]) -> DrawShape {
    DrawShape { target: kind, target_id: id, target_x: at[0], target_y: at[1], span_x: span[0], span_y: span[1], ..DrawShape::default() }
}

#[test]
fn a_point_and_a_span_are_shares_of_the_targets_rectangle() {
    let frame = frame();
    let bar = frame.anchor(&on(target::UNIT, 7, [0.0, 1.0], [1.0, 0.0]), "").unwrap();
    assert_eq!((bar.at, bar.span, bar.turn), ([100.0, 260.0], [40.0, 0.0], 0.0));
    let middle = frame.anchor(&on(target::PART, u64::from(part::COMMAND_CARD), [0.5, 0.5], [0.0; 2]), "").unwrap();
    assert_eq!(middle.at, [1136.0, 834.0]);
    let outside = frame.anchor(&on(target::SCREEN, 0, [1.25, -0.5], [0.0; 2]), "").unwrap();
    assert_eq!(outside.at, [1600.0, -480.0], "a share past 0 to 1 lies outside the rectangle");
    let cursor = frame.anchor(&on(target::PART, u64::from(part::CURSOR), [1.0, 1.0], [0.0; 2]), "").unwrap();
    assert_eq!(cursor.at, [640.0, 440.0]);
}

#[test]
fn a_control_is_found_by_its_screen_in_any_case_and_the_minimap_counts_map_pixels() {
    let frame = frame();
    let button = on(target::CONTROL, 12, [0.0, 0.0], [1.0, 1.0]);
    assert_eq!(frame.anchor(&button, "GluMain").map(|a| (a.at, a.span)), Some(([0.0, 690.0], [320.0, 40.0])));
    assert_eq!(frame.anchor(&button, "Create"), None, "a screen that is not open");
    assert_eq!(frame.anchor(&on(target::CONTROL, 13, [0.0; 2], [0.0; 2]), "glumain"), None);
    let point = frame.anchor(&on(target::MINIMAP, 0, [2048.0, 3072.0], [1024.0, 0.0]), "").unwrap();
    assert_eq!((point.at, point.span), ([140.0, 920.0], [64.0, 0.0]));
}

#[test]
fn a_tints_rectangle_is_placed_as_a_shape_on_its_target_and_a_negative_span_reaches_back() {
    let frame = frame();
    let card = u64::from(part::COMMAND_CARD);
    assert_eq!(frame.area(target::PART, card, "", [0.0, 0.0, 1.0, 1.0]), Some([992.0, 708.0, 1280.0, 960.0]));
    assert_eq!(frame.area(target::PART, card, "", [0.5, 1.0, 0.25, -0.5]), Some([1136.0, 834.0, 1208.0, 960.0]));
    assert_eq!(frame.area(target::CONTROL, 12, "GLUMAIN", [0.25, 0.0, 0.5, 1.0]), Some([80.0, 690.0, 240.0, 730.0]));
    assert_eq!(frame.area(target::MINIMAP, 0, "", [0.0, 0.0, 2048.0, 1536.0]), Some([12.0, 728.0, 140.0, 824.0]));
    assert_eq!(frame.area(target::SCREEN, 0, "", [0.0, 0.0, 1.0, 1.0]), Some([0.0, 0.0, 1280.0, 960.0]));
    assert_eq!(frame.area(target::PART, u64::from(part::MINIMAP), "", [0.0, 0.0, 1.0, 1.0]), None, "a part that does not show");
}

#[test]
fn a_unit_box_is_its_pictures_once_found_and_a_unit_off_the_screen_or_unseen_is_not_drawn() {
    let frame = frame();
    let picture = DrawShape { target_box: target_box::PICTURE, ..on(target::UNIT, 9, [0.0; 2], [0.0; 2]) };
    assert_eq!(frame.rect(target::UNIT, target_box::PICTURE, 9, ""), Some([90.0, 180.0, 150.0, 262.0]));
    assert_eq!(frame.rect(target::UNIT, target_box::PICTURE, 7, ""), Some([100.0, 200.0, 140.0, 260.0]), "the collision box until found");
    let off = DrawShape { target_box: target_box::COLLISION, ..picture };
    assert_eq!(frame.anchor(&off, ""), None, "its collision box lies right of the screen");
    assert!(frame.anchor(&picture, "").is_some(), "its pictures reach onto the screen");
    assert_eq!(frame.anchor(&on(target::UNIT, 8, [0.0; 2], [0.0; 2]), ""), None, "a unit the update did not draw");
}

#[test]
fn a_kept_shape_lies_on_the_screens_edge_turned_toward_its_target() {
    let frame = frame();
    let arrow = DrawShape { target_edge: target_edge::KEEP | target_edge::TURN, ..on(target::UNIT, 9, [0.5, 0.5], [0.0; 2]) };
    let kept = frame.anchor(&arrow, "").unwrap();
    assert_eq!((kept.at, kept.kept), ([1280.0, 30.0], true));
    assert!(kept.turn.abs() < 1e-9, "the unit lies straight right");
    let unturned = frame.anchor(&DrawShape { target_edge: target_edge::KEEP, ..arrow }, "").unwrap();
    assert_eq!((unturned.at, unturned.turn), ([1280.0, 30.0], 0.0));
    let below = Frame { units: vec![unit(9, [600.0, 1100.0, 680.0, 1160.0])], ..frame };
    let down = below.anchor(&arrow, "").unwrap();
    assert_eq!(down.at, [640.0, 960.0]);
    assert!((down.turn - 90.0).abs() < 1e-9, "down is 90 degrees clockwise: {}", down.turn);
}

#[test]
fn a_units_collision_box_and_pictures_take_the_screens_place() {
    let screen = scene::Screen { size: [1280.0, 960.0], game_width: 640.0, game_height: 480.0, map: [100.0, 50.0, 640.0, 480.0] };
    let seen = SeenUnit { unit: 7, x: 300, y: 250, unit_type: 0, picture: Some([0.25, 0.5, 0.5, 0.75]), orders: Some((3, 5)) };
    let placed = placed_unit(&seen, [8, 9, 8, 10], &screen);
    let expected = [(292.0 - 100.0) * 2.0, (241.0 - 50.0) * 2.0, (309.0 - 100.0) * 2.0, (261.0 - 50.0) * 2.0];
    assert!(placed.collision.iter().zip(expected).all(|(edge, want)| (edge - want).abs() < 1e-3), "{:?}", placed.collision);
    assert_eq!(placed.picture, Some([320.0, 240.0, 640.0, 480.0]));
    assert_eq!(placed.orders, Some((3, 5)));
}

#[test]
fn each_layer_has_its_target_and_sort_layer_and_a_units_layers_its_orders() {
    for layout in [&Layout::X64, &Layout::X86] {
        let scene = layout.render.scene.unwrap();
        let console = layout.render.layer;
        let frame = frame();
        let slot = |depth: Depth| depth.slot(&scene, console, Some(&frame));
        assert_eq!(slot(Depth::Console), Some((render_target::SCREEN, console, None)));
        assert_eq!(slot(Depth::Layer(layer::TERRAIN)), Some((render_target::WORLD, scene.terrain_layer, None)));
        assert_eq!(slot(Depth::Layer(layer::SPRITES)), Some((render_target::WORLD, scene.sprites_over_layer, None)));
        assert_eq!(slot(Depth::Layer(layer::WORLD)), Some((render_target::SCREEN, scene.world_over_layer, None)));
        assert_eq!(slot(Depth::Layer(layer::CURSOR)), Some((render_target::SCREEN, scene.cursor_over_layer, None)));
        assert_eq!(slot(Depth::Under(9)), Some((render_target::WORLD, scene.sprite_layer, Some(80))));
        assert_eq!(slot(Depth::Over(9)), Some((render_target::WORLD, scene.sprite_layer, Some(88))));
        assert_eq!(slot(Depth::Under(7)), None, "a unit whose pictures were not found");
        assert!(
            scene.terrain_layer < scene.sprite_layer && scene.sprite_layer < scene.sprites_over_layer && scene.sprites_over_layer < scene.world_layer
        );
        assert!(scene.world_layer < scene.world_over_layer && scene.world_over_layer < scene.console_frame_layer && console < scene.cursor_layer);
        assert!(scene.cursor_layer < scene.cursor_over_layer);
    }
}

#[test]
fn spread_sprites_leave_room_under_and_over_each_picture() {
    for entry_bytes in [8, 16] {
        let entries: [(u16, u16); 5] = [(1, 0), (8, 0), (8, 1), (8, 2), (11, 0)];
        let mut sort = vec![0u8; entries.len() * entry_bytes];
        for (i, (layer, order)) in entries.iter().enumerate() {
            sort[i * entry_bytes..][..2].copy_from_slice(&layer.to_le_bytes());
            sort[i * entry_bytes + 2..][..2].copy_from_slice(&order.to_le_bytes());
        }
        let orders =
            |sort: &[u8]| (0..entries.len()).map(|i| u16::from_le_bytes([sort[i * entry_bytes + 2], sort[i * entry_bytes + 3]])).collect::<Vec<_>>();
        assert!(unsafe { spread_sprites(sort.as_mut_ptr() as usize, entries.len(), entry_bytes, 8) });
        assert_eq!(orders(&sort), [0, 1, 3, 5, 0]);
        let (under, over) = (2, 4);
        assert!(under > 1 && under < 3 && over > 3 && over < 5, "just under and over the picture of order 1");
        sort[entry_bytes + 2..][..2].copy_from_slice(&(u16::MAX / 2).to_le_bytes());
        let before = sort.clone();
        assert!(!unsafe { spread_sprites(sort.as_mut_ptr() as usize, entries.len(), entry_bytes, 8) }, "an order that would not fit");
        assert_eq!(sort, before);
    }
}

#[test]
fn a_watch_answers_from_the_update_after_it_and_lasts_until_its_owner_goes() {
    let _turn = crate::scene::WISHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let owner = 0x5eed;
    let key = |id: u64| TargetKey { kind: target::UNIT, target_box: target_box::COLLISION, id, name: String::new() };
    let next_update = || set_frame(Some(Frame { number: UPDATES.fetch_add(1, Ordering::AcqRel) + 1, ..frame() }));
    next_update();
    assert_eq!(watch(owner, &key(7)), None, "the first ask starts the watch");
    assert!(units().contains(&7));
    assert_eq!(watch(owner, &key(7)), None, "the update before the watch did not look for it");
    next_update();
    let place = watch(owner, &key(7)).unwrap().unwrap();
    assert_eq!(place.render, [100.0, 200.0, 140.0, 260.0]);
    assert_eq!(place.game, [50.0, 100.0, 70.0, 130.0]);
    assert_eq!(watch(owner, &key(8)), None);
    assert_eq!(watch(owner, &key(8)), None);
    next_update();
    assert_eq!(watch(owner, &key(8)), Some(None), "a unit that does not show");
    assert!(watch(owner, &key(7)).unwrap().is_some(), "an older watch answers from every update");
    for id in 100..1100 {
        watch(owner, &key(id));
    }
    assert!(units().contains(&7) && units().contains(&1099), "every watch goes on");
    forget(owner);
    assert!(!units().contains(&7) && !units().contains(&100));
    set_frame(None);
}

#[test]
fn watches_set_again_keep_the_start_of_the_keys_they_kept() {
    let _turn = crate::scene::WISHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let owner = 0x5eef;
    let key = |id: u64| TargetKey { kind: target::UNIT, target_box: target_box::COLLISION, id, name: String::new() };
    let first = set_watches(owner, &[key(7)]);
    UPDATES.fetch_add(1, Ordering::AcqRel);
    let again = set_watches(owner, &[key(7), key(8)]);
    assert!(again[0] == first[0] && again[1] > first[0], "the kept key keeps its start, the new one starts now: {first:?} {again:?}");
    forget(owner);
}

#[test]
fn the_lists_and_the_watches_want_their_targets_together() {
    let mut lists = Wanted::default();
    lists.add(target::UNIT, 5, "");
    lists.add(target::UNIT, 3, "");
    lists.add(target::PART, u64::from(part::CURSOR | part::TEXT), "");
    lists.add(target::CONTROL, 4, "GluMain");
    lists.add(target::SCREEN, 0, "");
    let mut watched = Wanted::default();
    watched.add(target::UNIT, 5, "");
    watched.add(target::UNIT, 4, "");
    watched.add(target::MINIMAP, 0, "");
    let wanted = lists.joined(&watched);
    assert_eq!(wanted.units, [3, 4, 5]);
    assert_eq!(wanted.parts, part::CURSOR, "no part a shape cannot be placed on");
    assert_eq!(wanted.controls, [("glumain".to_owned(), 4)]);
    assert!(wanted.minimap && !Wanted::default().joined(&Wanted::default()).minimap);
    let mut screen = Wanted::default();
    screen.add(target::SCREEN, 0, "");
    assert!(!screen.joined(&Wanted::default()).is_empty(), "a list placed only on the screen still wants the screen update's targets");
}
