//! The game's cheat bits: the cheat packet carries the set a single player match holds, and the game keeps that set
//! at `ScalarLayout::cheat_flags_offset`.

pub const BLACK_SHEEP_WALL: u32 = 0x1;
pub const OPERATION_CWAL: u32 = 0x2;
pub const POWER_OVERWHELMING: u32 = 0x4;
pub const SOMETHING_FOR_NOTHING: u32 = 0x8;
pub const SHOW_ME_THE_MONEY: u32 = 0x10;
pub const GAME_OVER_MAN: u32 = 0x40;
pub const THERE_IS_NO_COW_LEVEL: u32 = 0x80;
pub const STAYING_ALIVE: u32 = 0x100;
pub const OPHELIA: u32 = 0x200;
pub const THE_GATHERING: u32 = 0x800;
pub const MEDIEVAL_MAN: u32 = 0x1000;
pub const MODIFY_THE_PHASE_VARIANCE: u32 = 0x2000;
pub const WAR_AINT_WHAT_IT_USED_TO_BE: u32 = 0x4000;
pub const FOOD_FOR_THOUGHT: u32 = 0x20000;
pub const WHATS_MINE_IS_MINE: u32 = 0x40000;
pub const BREATHE_DEEP: u32 = 0x80000;
pub const NOGLUES: u32 = 0x20000000;

pub const ALL: [u32; 17] = [
    BLACK_SHEEP_WALL,
    OPERATION_CWAL,
    POWER_OVERWHELMING,
    SOMETHING_FOR_NOTHING,
    SHOW_ME_THE_MONEY,
    GAME_OVER_MAN,
    THERE_IS_NO_COW_LEVEL,
    STAYING_ALIVE,
    OPHELIA,
    THE_GATHERING,
    MEDIEVAL_MAN,
    MODIFY_THE_PHASE_VARIANCE,
    WAR_AINT_WHAT_IT_USED_TO_BE,
    FOOD_FOR_THOUGHT,
    WHATS_MINE_IS_MINE,
    BREATHE_DEEP,
    NOGLUES,
];

/// The cheats that act once when a packet carries them and are not held: the next packet leaves them out, or they
/// would act again.
pub const ONCE: u32 = SOMETHING_FOR_NOTHING | SHOW_ME_THE_MONEY | WHATS_MINE_IS_MINE | BREATHE_DEEP;

/// The set a packet carries to toggle `cheat` from the held set `held`, and the set held after it.
pub const fn toggled(held: u32, cheat: u32) -> (u32, u32) {
    let sent = (held & !ONCE) ^ cheat;
    (sent, sent & !ONCE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cheat_toggles_as_bwapi_sends_it_and_one_that_acts_once_is_never_held() {
        assert_eq!(toggled(0, POWER_OVERWHELMING), (POWER_OVERWHELMING, POWER_OVERWHELMING));
        assert_eq!(toggled(POWER_OVERWHELMING, POWER_OVERWHELMING), (0, 0));
        assert_eq!(toggled(0, SHOW_ME_THE_MONEY), (SHOW_ME_THE_MONEY, 0));
        assert_eq!(
            toggled(POWER_OVERWHELMING | SHOW_ME_THE_MONEY, OPERATION_CWAL),
            (POWER_OVERWHELMING | OPERATION_CWAL, POWER_OVERWHELMING | OPERATION_CWAL)
        );
    }
}
