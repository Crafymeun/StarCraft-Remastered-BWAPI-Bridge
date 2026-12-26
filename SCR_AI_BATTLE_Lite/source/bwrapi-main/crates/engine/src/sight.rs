//! Which units the game's screen draws: the one rule the events and the in-game DLL's shapes on units follow. Players
//! are bits of the game's own player numbers, as its sprites and units keep them.

/// The players whose sight a screen shows: the local player and every player that shares its sight with it
/// (`sharing`); in a replay and for an observer (no local player) the players it shows (`viewed`), every player when
/// that is not known.
pub fn viewer(local: Option<u8>, viewed: Option<u16>, sharing: u16) -> u16 {
    match local.filter(|player| *player < 8) {
        Some(player) => 1 << player | sharing,
        None => viewed.unwrap_or(0xff),
    }
}

/// Whether the screen that shows the sight of `viewer` draws a unit of `owner` whose sprite `seen_by` sees: one of
/// them sees the sprite, and a cloaked or burrowed unit (`hidden`) is one of theirs or one of them detects it
/// (`detected_by`).
pub fn drawn(viewer: u16, owner: u8, seen_by: u16, hidden: bool, detected_by: u32) -> bool {
    let theirs = owner < 16 && viewer >> owner & 1 != 0;
    seen_by & viewer != 0 && (!hidden || theirs || detected_by & u32::from(viewer) != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_and_shared_cloaked_units_show_and_an_enemy_one_only_when_detected() {
        let me = viewer(Some(1), None, 1 << 3);
        assert_eq!(me, 0b1010);
        assert!(drawn(me, 1, 0b10, true, 0), "an own cloaked or burrowed unit");
        assert!(drawn(me, 3, 0b10, true, 0), "a unit of a player who shares its sight");
        assert!(!drawn(me, 2, 0b10, true, 0), "an enemy cloaked unit nobody of them detects");
        assert!(drawn(me, 2, 0b10, true, 0b10), "detected");
        assert!(!drawn(me, 1, 0b100, false, 0), "a sprite none of them sees");
        let replay = viewer(None, Some(0b100), 0);
        assert!(drawn(replay, 2, 0b100, true, 0) && !drawn(replay, 3, 0b100, true, 0));
        assert_eq!(viewer(None, None, 0), 0xff);
    }
}
