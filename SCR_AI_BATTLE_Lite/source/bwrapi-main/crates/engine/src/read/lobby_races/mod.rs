//! Each player's lobby race, by the slot its lobby row moved to as the match started. The game keeps the races as
//! drawn, not as picked, so the picks are estimated by replaying the game's draws (`draw`) from the match seed over
//! every start the lobby could have had. A slot's race stays unknown where the estimate cannot be trusted:
//! the match is a replay or a value the replay needs cannot be read (`Replay::read`), no start's draws reproduce the
//! game's (`Replay::agreed_picks`), or the starts that do reproduce them disagree on the slot.

mod draw;

use bwrapi_layout::bwgame::{
    BWGAME_FORCE_COUNT, BWGAME_PLAYER_COUNT, BWGAME_RANDOM_LOBBY_COLOR, PLAYER_IDENTITY_ENTRY_STRIDE, PLAYER_IDENTITY_RACE_OFFSET,
    PLAYER_IDENTITY_STORM_OFFSET, PLAYER_IDENTITY_TABLE_BYTES, PLAYER_IDENTITY_TEAM_OFFSET, PLAYER_IDENTITY_TYPE_OFFSET,
};
use bwrapi_layout::slot_type;
use bwrapi_layout::USE_MAP_SETTINGS_FLAGS;

use super::i32_at;
use super::players::Identities;
use crate::engine::{LobbyTable, Target};
use draw::{LobbyDraw, LobbyStart, LOBBY_ROWS};

type Picks = [Option<u8>; BWGAME_PLAYER_COUNT];

/// The races are kept in lobby row order: a single-player custom game's picks, else the lobby table the menus last
/// showed, else every pick the drawn races allow with every count of Random colors the match's colors allow. The
/// replayed draws tell where each row went and count only while they reproduce the game's; of several starts that do,
/// a slot keeps the race they all agree on. The game keeps its values after the match, so a replay takes none.
pub(in crate::read) fn lobby_picks(target: &Target, root: &[u8], identities: &Identities, lobby_table: Option<&LobbyTable>) -> Picks {
    let Some(replay) = Replay::read(target, root, lobby_table) else { return Picks::default() };
    let recorded: Picks =
        std::array::from_fn(|slot| storm_lobby_race(target, &identities[slot * PLAYER_IDENTITY_ENTRY_STRIDE..][..PLAYER_IDENTITY_ENTRY_STRIDE]));
    replay.agreed_picks(identities, &recorded).unwrap_or_default()
}

/// A human's lobby race, recorded per storm id; a computer has none.
pub(in crate::read) fn storm_lobby_race(target: &Target, entry: &[u8]) -> Option<u8> {
    let storm = usize::try_from(i32_at(entry, PLAYER_IDENTITY_STORM_OFFSET)).ok().filter(|storm| *storm < BWGAME_PLAYER_COUNT)?;
    let mut race = [0];
    target.read_module(target.layout.lobby_races.by_storm + storm, &mut race).ok()?;
    Some(race[0])
}

/// What the replay starts from, as the match left it in memory.
struct Replay {
    seed: u32,
    types: [u8; LOBBY_ROWS],
    drawn: [u8; LOBBY_ROWS],
    map_races: [u8; LOBBY_ROWS],
    map_types: [u8; LOBBY_ROWS],
    shuffles: Vec<[bool; LOBBY_ROWS]>,
    single_player: bool,
    use_map_settings: bool,
    /// Each start the lobby could have had: its race row and the count of colors drawn between the races and the shuffle.
    starts: Vec<([u8; LOBBY_ROWS], usize)>,
}

impl Replay {
    fn read(target: &Target, root: &[u8], lobby_table: Option<&LobbyTable>) -> Option<Self> {
        if target.module_u32(target.layout.scenario.is_replay)? != 0 {
            return None;
        }
        let mut seed = [0; 4];
        let mut map = [0; PLAYER_IDENTITY_TABLE_BYTES];
        target.read_module(target.layout.scalars.random_seed_source_offset, &mut seed).ok()?;
        target.read_module(target.layout.lobby_races.map_players, &mut map).ok()?;
        let b = &target.layout.bwgame;
        let bytes = |offset: usize| -> Option<[u8; LOBBY_ROWS]> { root.get(offset..offset + LOBBY_ROWS)?.try_into().ok() };
        let map_field = |field: usize| std::array::from_fn(|row| map[row * PLAYER_IDENTITY_ENTRY_STRIDE + field]);
        let types = bytes(b.start_row_types_offset)?;
        let drawn = bytes(b.start_row_races_offset)?;
        let map_races = map_field(PLAYER_IDENTITY_RACE_OFFSET);
        let network = target.module_u8(target.layout.scalars.session_network_in_match_offset)? == 1;
        let use_map_settings = use_map_settings(target)?;
        let map_types = map_field(PLAYER_IDENTITY_TYPE_OFFSET);
        let shuffles = if use_map_settings {
            let mut selectable = [0; LOBBY_ROWS];
            target.read_module(target.layout.lobby_races.selectable, &mut selectable).ok()?;
            let forces = root.get(b.force_flags_offset..b.force_flags_offset + BWGAME_FORCE_COUNT)?;
            draw::force_shuffles(forces, &map_types, &map_field(PLAYER_IDENTITY_TEAM_OFFSET), &selectable)
        } else {
            vec![draw::EVERY_ROW]
        };
        let random_colors = |colors: &[u8]| if network { colors.iter().filter(|color| **color == BWGAME_RANDOM_LOBBY_COLOR).count() } else { 0 };
        let single_player = single_player_custom(target, root)?;
        let starts: Vec<([u8; LOBBY_ROWS], usize)> = if single_player && !use_map_settings {
            vec![(draw::single_player_races(&types, &bytes(b.lobby_race_picks_offset)?, &map_races), 0)]
        } else if let Some(table) = lobby_table {
            vec![(table.races, random_colors(&table.colors))]
        } else {
            // A melee match has colored the players' rows and left the other rows' lobby colors; a match on the map's
            // settings has recolored every row.
            let (fewest, most) = if !use_map_settings {
                let colors = bytes(b.lobby_colors_offset)?;
                let players = (0..LOBBY_ROWS).filter(|row| draw::plays(types[*row])).count();
                let kept: Vec<u8> = (0..LOBBY_ROWS).filter(|row| !draw::plays(types[*row])).map(|row| colors[row]).collect();
                let fewest = random_colors(&kept);
                (fewest, if network { fewest + players } else { fewest })
            } else {
                (0, if network { LOBBY_ROWS } else { 0 })
            };
            let races = draw::possible_lobby_races(&types, &drawn, &map_races, use_map_settings && !single_player);
            races.into_iter().flat_map(|races| (fewest..=most).map(move |draws| (races, draws))).collect()
        };
        Some(Self { seed: u32::from_le_bytes(seed), types, drawn, map_races, map_types, shuffles, single_player, use_map_settings, starts })
    }

    /// Each slot's race that every start reproducing the game's draws agrees on; `None` while no start does.
    fn agreed_picks(&self, identities: &Identities, recorded: &Picks) -> Option<Picks> {
        let mut agreed: Option<Picks> = None;
        for (races, color_draws) in &self.starts {
            let start = LobbyStart {
                seed: self.seed,
                types: self.types,
                races: *races,
                color_draws: *color_draws,
                shuffles: &self.shuffles,
                map_types: self.map_types,
            };
            let Some(picks) = self.moved_picks(&draw::draw(&start), races, identities, recorded) else { continue };
            agreed = Some(match agreed {
                None => picks,
                Some(earlier) => std::array::from_fn(|slot| earlier[slot].filter(|race| picks[slot] == Some(*race))),
            });
        }
        agreed
    }

    /// Each moved row's chosen race by its slot, if the draws reproduce the game's: the drawn races, each slot's race, and
    /// a human's race as recorded for its storm id.
    fn moved_picks(&self, draw: &LobbyDraw, races: &[u8; LOBBY_ROWS], identities: &Identities, recorded: &Picks) -> Option<Picks> {
        if draw.races != self.drawn {
            return None;
        }
        let chosen = self.chosen(races);
        let mut picks = [None; BWGAME_PLAYER_COUNT];
        for (row, slot) in draw.moved_to.iter().enumerate() {
            let Some(slot) = *slot else { continue };
            let race = identities[slot * PLAYER_IDENTITY_ENTRY_STRIDE + PLAYER_IDENTITY_RACE_OFFSET];
            if race != self.drawn[row] || recorded[slot].is_some_and(|recorded| recorded != races[row]) {
                return None;
            }
            picks[slot] = Some(chosen[row]);
        }
        Some(picks)
    }

    /// A single-player game on the map's settings offers no race choice for a computer, so its lobby race is the map's
    /// (7 where the map lets the slot choose); once the local player's slot offers a choice the lobby has already drawn
    /// the Random rows, and the match draws from those races.
    fn chosen(&self, races: &[u8; LOBBY_ROWS]) -> [u8; LOBBY_ROWS] {
        std::array::from_fn(|row| {
            if self.single_player && self.use_map_settings && self.types[row] == slot_type::COMPUTER {
                self.map_races[row]
            } else {
                races[row]
            }
        })
    }
}

fn use_map_settings(target: &Target) -> Option<bool> {
    let template = target.layout.lobby_races.game_template;
    USE_MAP_SETTINGS_FLAGS.iter().try_fold(true, |all, flag| Some(all && target.module_u8(template + flag)? == 0))
}

/// The game writes a single-player custom game's picks over the rows as the match starts, unless it uses the map's settings; it keeps the flag after the
/// match, so it counts only while single player is the network provider.
fn single_player_custom(target: &Target, root: &[u8]) -> Option<bool> {
    Some(*root.get(target.layout.bwgame.single_player_custom_offset)? == 1 && target.module_u32(target.layout.network_provider)? == 0)
}
