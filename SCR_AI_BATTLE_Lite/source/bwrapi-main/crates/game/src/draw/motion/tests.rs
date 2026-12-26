use super::*;
use bwrapi_protocol::draw::coordinates;

fn list(shapes: Vec<DrawShape>, text: &str) -> Arc<DrawList> {
    Arc::new(DrawList { shapes, text: text.as_bytes().to_vec().into(), sharp: true, ..DrawList::new(5) })
}

fn boxed(key: u32, x: i32) -> DrawShape {
    DrawShape {
        kind: shape_kind::BOX,
        coordinates: coordinates::SCREEN,
        solid: 1,
        x1: x,
        y1: 0,
        x2: x + 10,
        y2: 10,
        color: 0xff00_00ff,
        key,
        duration: 1000,
        enter_alpha: 255,
        ..DrawShape::default()
    }
}

fn shown(motion: &mut Motion, now: f64, list: &Arc<DrawList>) -> Arc<DrawList> {
    motion.frame(now, std::slice::from_ref(list)).remove(0)
}

fn live(list: &DrawList, index: usize) -> Live {
    list.live(index)
}

#[test]
fn a_keyed_shape_moves_to_where_its_new_list_puts_it_over_its_duration_and_rests_there() {
    let mut motion = Motion::default();
    let first = list(vec![boxed(1, 0)], "");
    shown(&mut motion, 0.0, &first);
    assert!(Arc::ptr_eq(&shown(&mut motion, 2.0, &first), &first), "a list at rest is drawn as it is");
    let second = list(vec![boxed(1, 100)], "");
    assert_eq!(shown(&mut motion, 2.0, &second).shapes[0].x1, 0);
    let half = shown(&mut motion, 2.25, &second);
    assert_eq!((half.shapes[0].x1, half.shapes[0].x2), (25, 35));
    assert!((live(&half, 0).exact[0] - 25.0).abs() < 1e-9 && live(&half, 0).moving);
    let later = shown(&mut motion, 2.3, &second);
    assert_eq!(later.serial, half.serial, "the same shapes keep moving");
    assert!(Arc::ptr_eq(&shown(&mut motion, 3.0, &second), &second));
}

#[test]
fn a_list_that_comes_while_shapes_move_takes_them_on_from_where_they_show() {
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![boxed(1, 0)], ""));
    shown(&mut motion, 1.0, &list(vec![boxed(1, 100)], ""));
    shown(&mut motion, 1.5, &list(vec![boxed(1, 100)], ""));
    let back = list(vec![boxed(1, 0)], "");
    assert_eq!(shown(&mut motion, 1.5, &back).shapes[0].x1, 50);
    assert_eq!(shown(&mut motion, 2.0, &back).shapes[0].x1, 25);
}

#[test]
fn a_key_comes_in_from_its_enter_columns_and_goes_away_to_them_where_it_stood() {
    let entering = DrawShape { enter_alpha: 0, enter_x: -40, enter_scale: -50, duration: 400, ..boxed(2, 0) };
    let plain = DrawShape { key: 0, ..boxed(0, 300) };
    let mut motion = Motion::default();
    let both = list(vec![entering, plain], "");
    let start = shown(&mut motion, 0.0, &both);
    assert_eq!(live(&start, 0).look, Pose { offset: [-40.0, 0.0], scale: 0.5, alpha: 0.0, turn: 0.0, ink: None });
    let half = live(&shown(&mut motion, 0.2, &both), 0).look;
    assert!((half.alpha - 0.5).abs() < 1e-9 && (half.offset[0] + 20.0).abs() < 1e-9 && (half.scale - 0.75).abs() < 1e-9);
    shown(&mut motion, 1.0, &both);
    let left = list(vec![plain], "");
    let leaving = shown(&mut motion, 1.2, &left);
    assert_eq!(leaving.shapes.len(), 2);
    assert_eq!((leaving.shapes[0].key, leaving.shapes[1].x1), (2, 300), "it stays where it stood among the shapes");
    assert!((live(&leaving, 0).look.alpha - 1.0).abs() < 1e-9, "it starts to go when its list left it out");
    let going = shown(&mut motion, 1.4, &left);
    assert!((live(&going, 0).look.alpha - 0.5).abs() < 1e-9);
    assert!(Arc::ptr_eq(&shown(&mut motion, 1.7, &left), &left), "gone");
}

#[test]
fn an_opacity_that_goes_away_takes_the_shapes_after_it_its_list_left_out() {
    let panel = DrawShape {
        kind: shape_kind::OPACITY,
        coordinates: 0,
        color: 0xff00_0000,
        duration: 400,
        enter_alpha: 0,
        enter_y: 30,
        key: 3,
        ..DrawShape::default()
    };
    let inside = DrawShape { key: 0, ..boxed(0, 10) };
    let outside = DrawShape { key: 9, ..boxed(9, 100) };
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![panel, inside], ""));
    shown(&mut motion, 1.0, &list(vec![panel, inside], ""));
    let rest = list(vec![outside], "");
    let gone = shown(&mut motion, 1.2, &rest);
    let kinds: Vec<_> = gone.shapes.iter().map(|shape| (shape.kind, shape.key)).collect();
    assert_eq!(
        kinds,
        [(shape_kind::OPACITY, 3), (shape_kind::BOX, 0), (shape_kind::OPACITY, 0), (shape_kind::CLIP, 0), (shape_kind::BOX, 9)],
        "the panel, its box, then the list's own state again"
    );
    assert!((live(&gone, 0).look.alpha - 1.0).abs() < 1e-9 && live(&gone, 1).look == Pose::REST);
    let half = shown(&mut motion, 1.4, &rest);
    assert!((live(&half, 0).look.alpha - 0.5).abs() < 1e-9 && (live(&half, 0).look.offset[1] - 15.0).abs() < 1e-9);
    assert_eq!(shown(&mut motion, 1.6, &rest).shapes.len(), 1);
}

#[test]
fn repeats_swing_to_their_far_state_and_back_count_their_periods_and_spin() {
    let blink = DrawShape { key: 0, pulse_period: 1000, pulse_fade: 255, ..boxed(0, 0) };
    let square = DrawShape { wave: wave::SQUARE, pulse_count: 2, ..blink };
    let spinning = DrawShape { spin: 90.0, ..boxed(0, 0) };
    let mut motion = Motion::default();
    let all = list(vec![blink, square, spinning], "");
    shown(&mut motion, 10.0, &all);
    let at = |motion: &mut Motion, time: f64| {
        let shown = shown(motion, 10.0 + time, &all);
        [0, 1, 2].map(|index| live(&shown, index).look)
    };
    let [sine, square_wave, turn] = at(&mut motion, 0.5);
    assert!(sine.alpha.abs() < 1e-9 && square_wave.alpha.abs() < 1e-9 && (turn.turn - 45.0).abs() < 1e-9);
    let [sine, square_wave, _] = at(&mut motion, 1.25);
    assert!((sine.alpha - 0.5).abs() < 1e-9 && (square_wave.alpha - 1.0).abs() < 1e-9);
    let [_, after, _] = at(&mut motion, 2.75);
    assert_eq!(after.alpha, 1.0, "two periods and it rests");
}

#[test]
fn colors_move_through_their_alpha_and_a_palette_list_takes_its_new_colors_at_once() {
    let red = DrawShape { color: 0xff00_00ff, ..boxed(1, 0) };
    let clear_blue = DrawShape { color: 0x00ff_0000, ..boxed(1, 0) };
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![red], ""));
    shown(&mut motion, 1.0, &list(vec![clear_blue], ""));
    let half = shown(&mut motion, 1.5, &list(vec![clear_blue], ""));
    assert_eq!(half.shapes[0].color, 0x8000_00ff, "red fading out, not purple");
    let palette = |shape: DrawShape| Arc::new(DrawList { shapes: vec![shape], palette: true, sharp: true, ..DrawList::new(5) });
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &palette(DrawShape { color: 3, ..boxed(1, 0) }));
    shown(&mut motion, 1.0, &palette(DrawShape { color: 7, ..boxed(1, 0) }));
    let later = palette(DrawShape { color: 7, ..boxed(1, 50) });
    assert_eq!(shown(&mut motion, 1.5, &later).shapes[0].color, 7);
}

#[test]
fn a_text_that_changes_fades_over_the_old_one() {
    let text = |offset: u32| DrawShape { kind: shape_kind::TEXT, data_offset: offset, data_len: 1, ..boxed(4, 0) };
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![text(0)], "a"));
    shown(&mut motion, 1.0, &list(vec![text(0)], "a"));
    let new = list(vec![text(1)], "xb");
    let both = shown(&mut motion, 1.5, &new);
    let words: Vec<&[u8]> = both.shapes.iter().map(|shape| both.text_of(shape).unwrap()).collect();
    assert_eq!(words, [&b"a"[..], &b"b"[..]], "the old text under the new one");
    assert!(live(&both, 0).moving && (live(&both, 1).look.alpha - 1.0).abs() < 1e-9);
    let fading = DrawShape { enter_alpha: 0, ..text(0) };
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![fading], "a"));
    shown(&mut motion, 2.0, &list(vec![fading], "a"));
    let changed = list(vec![DrawShape { data_offset: 1, ..fading }], "xb");
    shown(&mut motion, 2.5, &changed);
    let crossed = shown(&mut motion, 3.0, &changed);
    assert!((live(&crossed, 0).look.alpha - 0.5).abs() < 1e-9 && (live(&crossed, 1).look.alpha - 0.5).abs() < 1e-9);
}

#[test]
fn the_eases_start_at_0_end_at_1_and_the_spring_goes_past_its_end() {
    for kind in [ease::LINEAR, ease::IN, ease::OUT, ease::IN_OUT, ease::SPRING] {
        assert!(eased(kind, 0.0).abs() < 1e-9, "{kind}");
        assert!((eased(kind, 1.0) - 1.0).abs() < 1e-3, "{kind}");
    }
    assert!(eased(ease::OUT, 0.5) > 0.5 && eased(ease::IN, 0.5) < 0.5);
    assert!(eased(ease::SPRING, 1.0 / 3.0) > 1.05);
}

#[test]
fn a_list_that_puts_a_key_where_it_goes_already_leaves_its_motion_and_its_rest() {
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![boxed(1, 0), boxed(2, 0)], ""));
    shown(&mut motion, 1.0, &list(vec![boxed(1, 100), boxed(2, 0)], ""));
    let again = list(vec![boxed(1, 100), boxed(2, 0)], "");
    let half = shown(&mut motion, 1.5, &again);
    assert_eq!(half.shapes[0].x1, 50, "the sent again key goes on where it was");
    assert!(!live(&half, 1).moving, "the key at rest stays at rest");
    for step in 0..50 {
        shown(&mut motion, 2.0 + f64::from(step) * 0.01, &list(vec![boxed(1, 100), boxed(2, 0)], ""));
    }
    let resent = list(vec![boxed(1, 100), boxed(2, 0)], "");
    assert!(Arc::ptr_eq(&shown(&mut motion, 2.6, &resent), &resent), "a list sent at every update rests once its keys arrived");
}

#[test]
fn a_key_that_comes_back_while_it_goes_away_comes_back_from_where_it_shows_and_keeps_one_ghost() {
    let fading = DrawShape { enter_alpha: 0, ..boxed(1, 0) };
    let with = list(vec![fading, boxed(2, 50)], "");
    let without = list(vec![boxed(2, 50)], "");
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &with);
    shown(&mut motion, 2.0, &without);
    let back = shown(&mut motion, 2.5, &list(vec![fading, boxed(2, 50)], ""));
    assert_eq!(back.shapes.len(), 2, "no ghost beside the key that came back");
    assert!((live(&back, 0).look.alpha - 0.5).abs() < 1e-9, "it comes back from half gone");
    let mut now = 3.0;
    for _ in 0..200 {
        shown(&mut motion, now, &list(vec![boxed(2, 50)], ""));
        now += 0.01;
        shown(&mut motion, now, &list(vec![fading, boxed(2, 50)], ""));
        now += 0.01;
    }
    let session = &motion.sessions[&5];
    assert!(session.ghosts.is_empty() && session.tracks.len() == 2, "{} ghosts", session.ghosts.len());
    let gone = shown(&mut motion, now, &list(vec![boxed(2, 50)], ""));
    assert_eq!((gone.shapes.len(), motion.sessions[&5].ghosts.len()), (2, 1));
}

#[test]
fn a_ghost_whose_neighbour_goes_away_stays_where_it_stood() {
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![boxed(1, 0), boxed(2, 10), boxed(3, 20)], ""));
    shown(&mut motion, 2.0, &list(vec![boxed(1, 0), boxed(3, 20)], ""));
    let later = shown(&mut motion, 2.1, &list(vec![boxed(3, 20)], ""));
    let keys: Vec<u32> = later.shapes.iter().map(|shape| shape.key).collect();
    assert_eq!(keys, [1, 2, 3], "under the kept key, not over every shape");
}

#[test]
fn turns_take_the_short_way() {
    let turned = |rotation: f32| DrawShape { rotation, ..boxed(1, 0) };
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![turned(350.0)], ""));
    shown(&mut motion, 2.0, &list(vec![turned(10.0)], ""));
    let half = shown(&mut motion, 2.5, &list(vec![turned(10.0)], ""));
    let rotation = f64::from(half.shapes[0].rotation).rem_euclid(360.0);
    assert!(!(1e-3..=360.0 - 1e-3).contains(&rotation), "350 to 10 through 0, not 180: {rotation}");
}

#[test]
fn an_image_going_away_keeps_the_pixels_of_its_list() {
    let image = DrawShape { kind: shape_kind::IMAGE, data_offset: 4, data_len: 4, extra1: 1, extra2: 1, ..boxed(1, 0) };
    let with = Arc::new(DrawList { shapes: vec![image], pixels: Arc::new(vec![0; 8]), pixels_id: 7, sharp: true, ..DrawList::new(5) });
    let without = Arc::new(DrawList { shapes: vec![boxed(2, 0)], pixels_id: 8, sharp: true, text: Arc::new(b"abcdef".to_vec()), ..DrawList::new(5) });
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &with);
    let going = shown(&mut motion, 2.0, &without);
    assert_eq!((going.shapes[0].kind, going.shapes[0].data_offset, live(&going, 0).pixels), (shape_kind::IMAGE, 4, 7));
}

#[test]
fn a_keyed_shape_on_a_target_keeps_it_wanted_until_it_has_gone_away() {
    let on_unit = DrawShape { target: target::UNIT, target_id: 9, ..boxed(1, 0) };
    let mut motion = Motion::default();
    shown(&mut motion, 0.0, &list(vec![on_unit, boxed(2, 0)], ""));
    assert_eq!(motion.targets().map(|wanted| wanted.units), Some(vec![9]));
    assert_eq!(motion.targets(), None, "unchanged");
    let left = list(vec![boxed(2, 0)], "");
    shown(&mut motion, 1.0, &left);
    assert_eq!(motion.targets().map(|wanted| wanted.units), Some(vec![9]), "while it goes away");
    shown(&mut motion, 2.5, &left);
    assert_eq!(motion.targets().map(|wanted| wanted.units), Some(vec![]));
}
