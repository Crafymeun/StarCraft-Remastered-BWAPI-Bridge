use super::{step, Held};

const OWN: f32 = 0.798;

#[test]
fn a_share_is_set_once_and_again_after_the_game_sets_its_own() {
    let mut held = None;
    assert_eq!(step(Some(1.0), OWN, &mut held), Some(1.0));
    assert_eq!(held, Some(Held { game: OWN, written: 1.0 }));
    assert_eq!(step(Some(1.0), 1.0, &mut held), None);
    assert_eq!(step(Some(1.0), OWN, &mut held), Some(1.0));
    assert_eq!(step(Some(1.0), 0.86, &mut held), Some(1.0));
    assert_eq!(held, Some(Held { game: 0.86, written: 1.0 }));
}

#[test]
fn a_new_share_keeps_the_game_s_own_from_before_the_first() {
    let mut held = None;
    step(Some(1.0), OWN, &mut held);
    assert_eq!(step(Some(0.9), 1.0, &mut held), Some(0.9));
    assert_eq!(held, Some(Held { game: OWN, written: 0.9 }));
    assert_eq!(step(None, 0.9, &mut held), Some(OWN));
    assert_eq!(held, None);
}

#[test]
fn the_game_s_own_comes_back_only_while_the_set_share_stands() {
    let mut held = None;
    step(Some(1.0), OWN, &mut held);
    assert_eq!(step(None, 1.0, &mut held), Some(OWN));
    assert_eq!(step(None, OWN, &mut held), None);

    step(Some(1.0), OWN, &mut held);
    assert_eq!(step(None, 0.86, &mut held), None);
    assert_eq!(held, None);
}

#[test]
fn a_share_the_game_already_has_is_not_set_nor_given_back() {
    let mut held = None;
    assert_eq!(step(Some(1.0), 1.0, &mut held), None);
    assert_eq!(held, Some(Held { game: 1.0, written: 1.0 }));
    assert_eq!(step(None, 1.0, &mut held), None);
    assert_eq!(step(None, 1.0, &mut held), None);
}
