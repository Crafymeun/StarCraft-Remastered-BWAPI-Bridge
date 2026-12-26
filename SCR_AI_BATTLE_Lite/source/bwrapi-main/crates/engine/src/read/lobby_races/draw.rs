//! A match that is not a replay resolves Random races and shuffles its players over the map's slots as it starts,
//! drawing from the game's random generator right after it is seeded with the match seed. Replaying the draws tells
//! which lobby row each player came from.

use bwrapi_layout::bwgame::BWGAME_PLAYER_COUNT;
use bwrapi_layout::race::{PROTOSS, RANDOM, UNSET, ZERG};
use bwrapi_layout::slot_type;

pub const LOBBY_ROWS: usize = BWGAME_PLAYER_COUNT;

struct Generator(u32);

impl Generator {
    fn below(&mut self, count: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x015a_4e35).wrapping_add(1);
        ((self.0 >> 16 & 0x7fff) as usize * count) >> 15
    }
}

/// What a match starts from: the seed, the player table's rows as the lobby left them (player types and the races the
/// draws find there, Random included), the colors a network match draws between the races and the shuffle (one draw
/// each), the groups of rows it shuffles over their own slots in turn (the other rows keep their slots), and the map's
/// player types.
pub struct LobbyStart<'a> {
    pub seed: u32,
    pub types: [u8; LOBBY_ROWS],
    pub races: [u8; LOBBY_ROWS],
    pub color_draws: usize,
    pub shuffles: &'a [[bool; LOBBY_ROWS]],
    pub map_types: [u8; LOBBY_ROWS],
}

/// A melee match shuffles every row over the whole map.
pub const EVERY_ROW: [bool; LOBBY_ROWS] = [true; LOBBY_ROWS];

/// A Use Map Settings match shuffles only within each force with random start locations, the slots whose race the map
/// lets players choose apart from those it fixes; a slot counts if the map gives it a human or computer.
pub fn force_shuffles(
    force_flags: &[u8],
    map_types: &[u8; LOBBY_ROWS],
    map_forces: &[u8; LOBBY_ROWS],
    selectable: &[u8; LOBBY_ROWS],
) -> Vec<[bool; LOBBY_ROWS]> {
    let mut shuffles = Vec::new();
    for (force, flags) in (1u8..).zip(force_flags) {
        if flags & 1 == 0 {
            continue;
        }
        let member = |row: usize| {
            map_forces[row] == force && matches!(map_types[row], slot_type::MAP_COMPUTER | slot_type::HUMAN | slot_type::COMPUTER | slot_type::OPEN)
        };
        for chosen in [true, false] {
            shuffles.push(std::array::from_fn(|row| member(row) && (selectable[row] != 0) == chosen));
        }
    }
    shuffles
}

/// The race drawn for each row and the player slot each player row moved to.
#[derive(Debug, PartialEq, Eq)]
pub struct LobbyDraw {
    pub races: [u8; LOBBY_ROWS],
    pub moved_to: [Option<usize>; LOBBY_ROWS],
}

pub fn draw(start: &LobbyStart<'_>) -> LobbyDraw {
    let mut generator = Generator(start.seed);
    let races = draw_races(&mut generator, &start.types, &start.races);
    for _ in 0..start.color_draws {
        generator.below(1);
    }
    let mut moved_to = std::array::from_fn(|row| is_participant(start.types[row]).then_some(row));
    let mut slot_types = start.map_types;
    for rows in start.shuffles {
        shuffle(&mut generator, &start.types, rows, &mut slot_types, &mut moved_to);
    }
    LobbyDraw { races, moved_to }
}

fn is_participant(kind: u8) -> bool {
    matches!(kind, slot_type::MAP_COMPUTER..=slot_type::COMPUTER | slot_type::NEUTRAL)
}

/// A human or lobby computer row.
pub fn plays(kind: u8) -> bool {
    matches!(kind, slot_type::HUMAN | slot_type::COMPUTER)
}

/// The lobby races a match could have started from when only its drawn races are known: each human and lobby computer
/// row either picked the race it drew or Random, unless the map fixes the race (`map_fixes_races`, Use Map Settings);
/// the other rows keep the map's races.
pub fn possible_lobby_races(
    types: &[u8; LOBBY_ROWS],
    drawn: &[u8; LOBBY_ROWS],
    map_races: &[u8; LOBBY_ROWS],
    map_fixes_races: bool,
) -> Vec<[u8; LOBBY_ROWS]> {
    let fixed = |row: usize| map_fixes_races && matches!(map_races[row], ZERG..=PROTOSS | RANDOM);
    let players: Vec<usize> = (0..LOBBY_ROWS).filter(|row| plays(types[*row]) && !fixed(*row)).collect();
    (0..1usize << players.len())
        .map(|random| {
            let mut races = *map_races;
            for (bit, row) in players.iter().enumerate() {
                races[*row] = if random >> bit & 1 == 1 { RANDOM } else { drawn[*row] };
            }
            races
        })
        .collect()
}

/// A single-player custom game writes its picks (slot 0 the local player's, then lobby slots 1..7, 7 where no computer
/// is) over the map's races: the computers' picks, in lobby slot order, go to the computer rows from the last.
pub fn single_player_races(types: &[u8; LOBBY_ROWS], picks: &[u8; LOBBY_ROWS], map_races: &[u8; LOBBY_ROWS]) -> [u8; LOBBY_ROWS] {
    let mut races = *map_races;
    let computers = (0..LOBBY_ROWS).rev().filter(|row| types[*row] == slot_type::COMPUTER);
    for (row, pick) in computers.zip(picks[1..].iter().filter(|pick| **pick != UNSET)) {
        races[row] = *pick;
    }
    for row in (0..LOBBY_ROWS).filter(|row| types[*row] == slot_type::HUMAN) {
        races[row] = picks[0];
    }
    races
}

/// Every row whose race is Random draws, from the last row up. A computer's Random draws any race; humans' and lobby
/// computers' are dealt from a bag of the three races, refilled when it runs out, and the dealt races are then mixed
/// among those rows.
fn draw_races(generator: &mut Generator, types: &[u8; LOBBY_ROWS], picked: &[u8; LOBBY_ROWS]) -> [u8; LOBBY_ROWS] {
    let mut races = picked.map(|race| if race == UNSET { RANDOM } else { race });
    let random_rows: Vec<usize> = (0..LOBBY_ROWS).rev().filter(|row| races[*row] == RANDOM).collect();
    let dealt_rows: Vec<usize> = random_rows.iter().copied().filter(|row| matches!(types[*row], slot_type::HUMAN | slot_type::COMPUTER)).collect();
    let total = dealt_rows.len();
    let mut taken = [false; 3];
    let mut left = 3;
    let mut dealt = Vec::with_capacity(total);
    for row in random_rows {
        if !dealt_rows.contains(&row) {
            races[row] = generator.below(3) as u8;
            continue;
        }
        let mut race;
        if left == 1 {
            race = taken.iter().position(|taken| !taken).unwrap_or(2);
            taken = [false; 3];
            left = 3;
            if matches!((dealt.len(), total), (2, 3) | (5, 6)) {
                race = generator.below(3);
            }
        } else {
            let pick = generator.below(left);
            race = (0..3).filter(|race| !taken[*race]).nth(pick).unwrap_or(2);
            if (dealt.len(), total) == (1, 2) && generator.below(8) == 4 {
                race = generator.below(3);
            }
            taken[race] = true;
            left -= 1;
        }
        dealt.push(race as u8);
    }
    if total > 0 {
        for _ in 0..16 {
            let (a, b) = (generator.below(total), generator.below(total));
            dealt.swap(a, b);
        }
    }
    for (row, race) in dealt_rows.into_iter().zip(dealt) {
        races[row] = race;
    }
    races
}

/// The group's players, from the last row, each take a random one of the group's map slots still open to players.
fn shuffle(
    generator: &mut Generator,
    types: &[u8; LOBBY_ROWS],
    rows: &[bool; LOBBY_ROWS],
    slot_types: &mut [u8; LOBBY_ROWS],
    moved_to: &mut [Option<usize>; LOBBY_ROWS],
) {
    for row in (0..LOBBY_ROWS).rev().filter(|row| rows[*row] && is_participant(types[*row])) {
        let free: Vec<usize> =
            (0..LOBBY_ROWS).filter(|slot| rows[*slot] && (slot_type::RESCUE_PASSIVE..=slot_type::NEUTRAL).contains(&slot_types[*slot])).collect();
        if free.is_empty() {
            break;
        }
        let slot = free[generator.below(free.len())];
        slot_types[slot] = if types[row] == slot_type::COMPUTER { slot_type::MAP_COMPUTER } else { types[row] };
        moved_to[row] = Some(slot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(seed: u32, types: [u8; 8], picks: [u8; 8], map_types: [u8; 8], map_races: [u8; 8]) -> LobbyDraw {
        draw(&LobbyStart { seed, types, races: single_player_races(&types, &picks, &map_races), color_draws: 0, shuffles: &[EVERY_ROW], map_types })
    }

    #[test]
    fn computers_with_random_and_fixed_picks_move_over_an_eight_slot_map() {
        let types = [2, 6, 5, 5, 5, 5, 5, 5];
        assert_eq!(single_player_races(&types, &[6, 7, 1, 6, 0, 6, 2, 0], &[7; 8]), [6, 7, 0, 2, 6, 0, 6, 1]);
        let drawn = start(0x6af5_3520, types, [6, 7, 1, 6, 0, 6, 2, 0], [6; 8], [7; 8]);
        assert_eq!(drawn.races, [1, 1, 0, 2, 1, 0, 0, 1]);
        assert_eq!(drawn.moved_to, [Some(7), None, Some(3), Some(1), Some(0), Some(6), Some(2), Some(4)]);
    }

    #[test]
    fn a_random_human_shares_the_computers_bag() {
        let drawn = start(0x6af5_349b, [2, 6, 6, 5, 5, 5, 5, 5], [6, 1, 2, 6, 7, 6, 2, 7], [6; 8], [7; 8]);
        assert_eq!(drawn.races, [1, 1, 1, 2, 0, 2, 2, 1]);
        assert_eq!(drawn.moved_to, [Some(0), None, None, Some(4), Some(1), Some(7), Some(6), Some(2)]);
    }

    #[test]
    fn the_bag_deals_the_races_still_in_it() {
        let drawn = start(0x6af5_3a3a, [2, 6, 5, 5, 5, 5, 5, 5], [6, 6, 6, 6, 6, 2, 7, 1], [6; 8], [7; 8]);
        assert_eq!(drawn.races, [0, 0, 1, 2, 1, 2, 2, 0]);
        assert_eq!(drawn.moved_to, [Some(7), None, Some(6), Some(4), Some(5), Some(2), Some(1), Some(3)]);
    }

    #[test]
    fn same_race_computers_keep_apart() {
        let types = [2, 6, 5, 5, 5, 5, 5, 5];
        assert_eq!(single_player_races(&types, &[2, 6, 0, 6, 7, 6, 2, 2], &[7; 8]), [2, 7, 2, 2, 6, 6, 0, 6]);
        let drawn = start(0x6af5_34fa, types, [2, 6, 0, 6, 7, 6, 2, 2], [6; 8], [7; 8]);
        assert_eq!(drawn.races, [2, 2, 2, 2, 0, 2, 0, 0]);
        assert_eq!(drawn.moved_to, [Some(6), None, Some(7), Some(2), Some(5), Some(0), Some(4), Some(3)]);
    }

    #[test]
    fn a_four_slot_map_keeps_its_unused_slots() {
        let map_races = [7, 7, 7, 7, 0, 2, 1, 0];
        let drawn = start(0x6af5_3482, [2, 6, 5, 5, 0, 0, 0, 0], [1, 1, 6, 7, 7, 7, 7, 7], [6, 6, 6, 6, 0, 0, 0, 0], map_races);
        assert_eq!(drawn.races, [1, 0, 1, 1, 0, 2, 1, 0]);
        assert_eq!(drawn.moved_to, [Some(1), None, Some(2), Some(3), None, None, None, None]);
    }
}
