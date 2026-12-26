use super::*;

const SIZE: [u32; 2] = [200, 100];

fn square(rect: [f32; 4]) -> Prim {
    Prim::round_rect(rect, 0.0, 0.0, 0.0, [1.0; 4])
}

fn unit(id: u64) -> Reference {
    Reference::Target { kind: 1, unit_box: 0, edge: 0, id, name: 0, at: [0; 2] }
}

fn item(place: Option<Depth>, reference: Reference, origin: [f32; 2], prim: &Prim, version: u64, index: u32) -> Item {
    Item { place, reference, origin, alpha: 1.0, bounds: prim.bounds(), version, shape: (1, index), live: false, glass: false }
}

fn scaled(rect: [f32; 4]) -> [f32; 4] {
    [rect[0] / 200.0, rect[1] / 100.0, rect[2] / 200.0, rect[3] / 100.0]
}

#[test]
fn groups_of_each_place_and_reference_are_cut_to_the_screen_and_laid_on_sheets() {
    let cursor = Depth::Layer(bwrapi_protocol::draw::layer::CURSOR);
    let prims = [
        square([10.0, 10.0, 50.0, 50.0]),
        square([0.0, 0.0, 40.0, 40.0]),
        Prim::Clip(Some([0.0, 0.0, 130.0, 100.0])),
        square([0.0, 0.0, 200.0, 100.0]),
        square([5.0, 10.0, 30.0, 20.0]),
    ];
    let items = [
        item(Some(Depth::Console), Reference::Screen, [0.0; 2], &prims[0], 1, 0),
        item(Some(Depth::Under(7)), unit(7), [120.0, 20.0], &prims[1], 2, 1),
        item(None, Reference::Screen, [0.0; 2], &prims[2], 3, 2),
        item(Some(cursor), Reference::Screen, [0.0; 2], &prims[3], 4, 3),
        item(Some(Depth::Under(7)), unit(7), [120.0, 20.0], &prims[4], 5, 4),
    ];
    let mut sheets = Sheets::default();
    let (parts, work) = sheets.arrange(&prims, &items, SIZE, &[], false).unwrap();
    assert_eq!(
        parts,
        [
            SheetPart { place: Depth::Console, sheet: 0, from: scaled([0.0, 0.0, 42.0, 42.0]), to: scaled([9.0, 9.0, 51.0, 51.0]), alpha: 1.0 },
            SheetPart {
                place: Depth::Under(7),
                sheet: 0,
                from: scaled([64.0, 0.0, 106.0, 42.0]),
                to: scaled([119.0, 19.0, 161.0, 61.0]),
                alpha: 1.0
            },
            SheetPart { place: cursor, sheet: 1, from: scaled([0.0, 0.0, 130.0, 100.0]), to: scaled([0.0, 0.0, 130.0, 100.0]), alpha: 1.0 },
        ]
    );
    assert_eq!(work[0].regions, [[0, 0, 42, 42], [64, 0, 106, 42]]);
    assert_eq!(
        *work[0].prims,
        [
            Prim::Clip(Some([0.0, 0.0, 42.0, 42.0])),
            square([1.0, 1.0, 41.0, 41.0]),
            Prim::Clip(None),
            Prim::Clip(Some([64.0, 0.0, 106.0, 42.0])),
            square([65.0, 1.0, 105.0, 41.0]),
            Prim::Clip(Some([64.0, 0.0, 75.0, 42.0])),
            square([70.0, 11.0, 95.0, 21.0]),
            Prim::Clip(None),
        ]
    );
    assert_eq!(
        work[1].prims[..3],
        [Prim::Clip(Some([0.0, 0.0, 130.0, 100.0])), Prim::Clip(Some([0.0, 0.0, 130.0, 100.0])), square([0.0, 0.0, 200.0, 100.0])]
    );
    let away = [square([0.0, 0.0, 40.0, 40.0])];
    let off = [item(Some(Depth::Under(1)), unit(1), [310.0, 10.0], &away[0], 1, 0)];
    assert!(Sheets::default().arrange(&away, &off, SIZE, &[], false).unwrap().0.is_empty(), "a group wholly off the screen");
}

#[test]
fn a_group_that_only_moves_keeps_its_place_and_is_not_composed_again() {
    let prims = [square([0.0, 0.0, 40.0, 40.0])];
    let at = |x: f32| [item(Some(Depth::Under(3)), unit(3), [x, 10.3], &prims[0], 9, 0)];
    let mut sheets = Sheets::default();
    let (first, work) = sheets.arrange(&prims, &at(10.0), SIZE, &[], false).unwrap();
    assert_eq!(work[0].regions.len(), 1);
    let (moved, work) = sheets.arrange(&prims, &at(37.6), SIZE, &[true], false).unwrap();
    assert_eq!((first[0].from, moved[0].to), (moved[0].from, scaled([37.0, 9.0, 79.0, 51.0])));
    assert!(work[0].regions.is_empty(), "the quad moves, the sheet stays");
    let (_, work) = sheets.arrange(&prims, &at(37.6), SIZE, &[false], false).unwrap();
    assert_eq!(work[0].regions.len(), 1, "a sheet whose texture is new is composed whole");
    let (_, work) = sheets.arrange(&prims, &at(37.6), SIZE, &[true], true).unwrap();
    assert_eq!(work[0].regions.len(), 1, "everything again");
}

#[test]
fn only_the_group_that_changed_is_composed_again_and_a_forgotten_one_next_time() {
    let prims = [square([0.0, 0.0, 10.0, 10.0]), square([0.0, 0.0, 10.0, 10.0])];
    let items = |version: u64| {
        [
            item(Some(Depth::Console), Reference::Screen, [0.0; 2], &prims[0], 1, 0),
            item(Some(Depth::Console), Reference::Mouse, [50.0, 50.0], &prims[1], version, 1),
        ]
    };
    let mut sheets = Sheets::default();
    sheets.arrange(&prims, &items(2), SIZE, &[], false).unwrap();
    let (_, work) = sheets.arrange(&prims, &items(3), SIZE, &[true], false).unwrap();
    assert_eq!(work[0].regions, [[32, 0, 44, 12]]);
    sheets.forget(&work[0]);
    let (_, work) = sheets.arrange(&prims, &items(3), SIZE, &[true], false).unwrap();
    assert_eq!(work[0].regions, [[32, 0, 44, 12]]);
    let (_, work) = sheets.arrange(&prims, &items(3), SIZE, &[true], false).unwrap();
    assert!(work[0].regions.is_empty());
}

#[test]
fn groups_beyond_every_sheet_are_refused_and_a_live_group_is_composed_at_every_update() {
    let whole = square([0.0, 0.0, 200.0, 100.0]);
    let prims = vec![whole.clone(); MAX_SHEETS + 1];
    let items: Vec<Item> = (0..=MAX_SHEETS).map(|at| item(Some(Depth::Under(at as u64)), unit(at as u64), [0.0; 2], &whole, 1, at as u32)).collect();
    let mut sheets = Sheets::default();
    assert_eq!(sheets.arrange(&prims, &items, SIZE, &[], false), Err(Overflow));
    assert_eq!(sheets.count(), 0);
    let (parts, _) = sheets.arrange(&prims[..MAX_SHEETS], &items[..MAX_SHEETS], SIZE, &[], false).unwrap();
    assert_eq!((parts.len(), sheets.count()), (MAX_SHEETS, MAX_SHEETS));

    let live = [Item { live: true, ..items[0] }];
    let mut sheets = Sheets::default();
    sheets.arrange(&prims[..1], &live, SIZE, &[], false).unwrap();
    let (_, work) = sheets.arrange(&prims[..1], &live, SIZE, &[true], false).unwrap();
    assert_eq!(work[0].regions.len(), 1);
}

#[test]
fn a_group_that_grows_a_little_keeps_its_place_and_one_that_outgrows_it_moves() {
    let mut sheets = Sheets::default();
    let lay = |sheets: &mut Sheets, right: f32, version: u64| {
        let prims = [square([0.0, 0.0, right, 10.0]), square([0.0, 0.0, 10.0, 10.0])];
        let items = [
            item(Some(Depth::Console), Reference::Screen, [0.0; 2], &prims[0], version, 0),
            item(Some(Depth::Console), Reference::Mouse, [0.0; 2], &prims[1], 1, 1),
        ];
        sheets.arrange(&prims, &items, SIZE, &[true], false).unwrap().0
    };
    let first = lay(&mut sheets, 10.0, 1);
    let grown = lay(&mut sheets, 20.0, 2);
    assert_eq!((first[0].from[0], first[1].from), (grown[0].from[0], grown[1].from));
    let outgrown = lay(&mut sheets, 40.0, 3);
    assert_ne!(outgrown[0].from[0], first[0].from[0]);
}

#[test]
fn rooms_of_groups_that_went_are_given_back_so_a_long_animation_keeps_its_sheets() {
    let mut sheets = Sheets::default();
    let still = square([0.0, 0.0, 40.0, 40.0]);
    let moving = square([0.0, 0.0, 90.0, 60.0]);
    for frame in 0..2000u32 {
        let mut prims = vec![still.clone(); 4];
        prims.push(moving.clone());
        let mut items: Vec<Item> = (0..4).map(|at| item(Some(Depth::Under(at)), unit(at), [at as f32 * 45.0, 0.0], &still, 1, at as u32)).collect();
        items.push(item(Some(Depth::Console), Reference::Moving(frame), [10.0, 30.0], &moving, u64::from(frame) + 10, 100 + frame));
        let (_, work) = sheets.arrange(&prims, &items, SIZE, &vec![true; sheets.count()], false).unwrap();
        if frame > 0 {
            assert_eq!(work.iter().map(|work| work.regions.len()).sum::<usize>(), 1, "only the new group, at frame {frame}");
        }
        assert!(sheets.count() <= 2, "{} sheets at frame {frame}", sheets.count());
    }
}
