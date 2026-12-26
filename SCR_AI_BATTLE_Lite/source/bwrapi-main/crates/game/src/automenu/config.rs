use bwrapi_engine::lobby::{PLAYER_SLOTS, SLOTS};

use crate::config::{game_type_value, pick_for_instance, race, Race};
use crate::ini;
use crate::lobby::slot_type;
use crate::menu_flow::{self, Network};

use super::lobby::{Lobby, SlotKind, SlotWish};
use super::{Picked, CHARACTER_BYTES, CHARACTER_PUNCTUATION};

pub(super) fn character_refusal(name: &str) -> Option<String> {
    if name.len() > CHARACTER_BYTES {
        return Some(format!("character_name {name} has {} bytes, and the game's player name holds {CHARACTER_BYTES}", name.len()));
    }
    let character = name.chars().find(|character| !character.is_ascii_alphanumeric() && !CHARACTER_PUNCTUATION.contains(*character))?;
    Some(format!(
        "character_name {name} has {character:?}, which the game does not take in a character name: use ASCII letters, digits and the characters {CHARACTER_PUNCTUATION:?}"
    ))
}

/// What the menus are driven to: nothing, a single player game, or a game of the connection entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Off,
    SinglePlayer,
    Network,
}

/// The order the maps of a pattern are played in; `None` in a `Config` plays none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MapOrder {
    Random,
    Sequence,
}

/// The game a network lobby goes to: its own, the first the list shows, or one by name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) enum Game {
    #[default]
    Host,
    First,
    Named(String),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Config {
    pub(super) mode: Mode,
    pub(super) restart: bool,
    pub(super) game: Game,
    pub(super) character: String,
    pub(super) map: String,
    pub(super) iteration: Option<MapOrder>,
    /// The connection entry: Battle.net's, or else the local network's.
    pub(super) battle_net: bool,
    pub(super) race: Option<Race>,
    pub(super) enemy_races: [Option<Race>; 8],
    pub(super) enemy_count: u32,
    pub(super) game_type: Option<u32>,
    pub(super) game_type_extra: String,
    pub(super) game_subtype: u32,
    pub(super) start: Start,
    pub(super) observer: bool,
    /// A host opens its lobby's observer slots, which the game starts closed, so that players can join to watch.
    pub(super) opens_observers: bool,
}

/// When a host starts the match of its lobby.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Start {
    /// When the request to start comes.
    #[default]
    Asked,
    /// BWAPI's `wait_for_min_players`, `wait_for_max_players` and `wait_for_time`.
    Players { min: u32, max: u32, wait_ms: i32 },
}

impl Start {
    /// BWAPI's rule, which counts the players in the player slots, and the observers here too: the host does not start
    /// before `min` are in the lobby unless no slot is open, and then starts once `max` are in, or no player slot is open,
    /// or the time is over.
    pub(super) fn due(self, asked: bool, rows: &[(u8, u8)], waited: impl FnOnce(i32) -> bool) -> bool {
        let Self::Players { min, max, wait_ms } = self else { return asked };
        let (players, observers) = rows.split_at(PLAYER_SLOTS.min(rows.len()));
        let count = |slots: &[(u8, u8)], kind: u8| slots.iter().filter(|(shown, _)| *shown == kind).count() as u32;
        let people = count(players, slot_type::HUMAN) + count(observers, slot_type::OBSERVER);
        let open_players = count(players, slot_type::OPEN);
        let open = open_players + count(observers, slot_type::OBSERVER_OPEN);
        (people >= min || open == 0) && (people >= max || open_players == 0 || waited(wait_ms))
    }
}

impl Config {
    pub(crate) fn load(instance: usize) -> Self {
        let upper = |key: &str, default: &str| ini::upper("auto_menu", key, default);
        let text = |key: &str, default: &str| ini::string("auto_menu", key, default);
        let mut enemy_races: [String; 8] = Default::default();
        enemy_races[0] = upper("enemy_race", "RANDOM");
        for (index, race) in enemy_races.iter_mut().enumerate().skip(1) {
            *race = upper(&format!("enemy_race_{index}"), "DEFAULT");
        }
        let first = enemy_races[0].clone();
        for race in enemy_races.iter_mut().skip(1).filter(|race| race.as_str() == "DEFAULT") {
            race.clone_from(&first);
        }
        let mode = upper("auto_menu", "OFF");
        let restart = upper("auto_restart", "OFF");
        Self {
            battle_net: mode == "BATTLE_NET" || menu_flow::names_battle_net(&text("lan_mode", "Local Area Network (UDP)")),
            mode: match mode.as_str() {
                "" | "OFF" => Mode::Off,
                "SINGLE_PLAYER" => Mode::SinglePlayer,
                _ => Mode::Network,
            },
            restart: !restart.is_empty() && restart != "OFF",
            game: match text("game", "").as_str() {
                "" => Game::Host,
                "JOIN_FIRST" => Game::First,
                name => Game::Named(name.to_owned()),
            },
            character: text("character_name", "FIRST"),
            map: text("map", "").replace('/', "\\"),
            iteration: match upper("mapiteration", "RANDOM").as_str() {
                "RANDOM" => Some(MapOrder::Random),
                "SEQUENCE" => Some(MapOrder::Sequence),
                _ => None,
            },
            race: Race::named(&pick_for_instance(&upper("race", "RANDOM"), instance)),
            enemy_races: enemy_races.map(|name| Race::named(&name)),
            enemy_count: (ini::int("auto_menu", "enemy_count", 1) as u32).min(7),
            game_type: game_type_value(&upper("game_type", "MELEE")),
            game_type_extra: text("game_type_extra", ""),
            game_subtype: 0,
            start: Start::Players {
                min: ini::int("auto_menu", "wait_for_min_players", 2) as u32,
                max: ini::int("auto_menu", "wait_for_max_players", 8) as u32,
                wait_ms: ini::int("auto_menu", "wait_for_time", 30000),
            },
            observer: upper("observer", "OFF") == "ON",
            opens_observers: true,
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.mode != Mode::Off
    }

    pub(super) fn single_player(&self) -> bool {
        self.mode == Mode::SinglePlayer
    }

    pub(super) fn restarts(&self) -> bool {
        self.restart
    }

    pub(super) fn lobby(lobby: &Lobby) -> Self {
        Self {
            mode: if lobby.network == Network::SinglePlayer { Mode::SinglePlayer } else { Mode::Network },
            restart: true,
            game: match lobby.network {
                Network::Join if lobby.game.is_empty() => Game::First,
                Network::Join => Game::Named(lobby.game.clone()),
                _ => Game::Host,
            },
            character: "FIRST".to_owned(),
            map: lobby.map.replace('/', "\\"),
            iteration: Some(MapOrder::Sequence),
            battle_net: lobby.battle_net_entry,
            race: Some(Race::number(lobby.race)),
            enemy_races: [Some(Race::number(race::RANDOM)); 8],
            enemy_count: 1,
            game_type: Some(lobby.game_type),
            game_type_extra: String::new(),
            game_subtype: lobby.subtype,
            start: Start::Asked,
            observer: false,
            opens_observers: false,
        }
    }

    /// The local player in slot 0 with its race, `enemy_count` computers after it with theirs, and every other slot closed.
    pub(super) fn slots(&self, picked: &Picked) -> [SlotWish; SLOTS] {
        std::array::from_fn(|slot| match slot {
            0 => SlotWish { kind: SlotKind::Human, race: picked.own },
            _ if slot <= self.enemy_count as usize => SlotWish { kind: SlotKind::Computer, race: picked.enemy[slot] },
            _ => SlotWish { kind: SlotKind::Closed, race: None },
        })
    }
}

#[cfg(test)]
mod tests {
    use bwrapi_engine::lobby::{PLAYER_SLOTS, SLOTS};

    use crate::lobby::slot_type;

    use super::*;

    fn lobby_rows(players: &[u8], observers: &[u8]) -> Vec<(u8, u8)> {
        let mut rows = vec![(slot_type::NONE, 0); SLOTS];
        for (row, kind) in rows.iter_mut().zip(players) {
            row.0 = *kind;
        }
        for (row, kind) in rows[PLAYER_SLOTS..].iter_mut().zip(observers) {
            row.0 = *kind;
        }
        rows
    }

    #[test]
    fn the_settings_start_counts_the_observers_and_waits_for_them_while_an_observer_slot_is_open() {
        use slot_type::{HUMAN, OBSERVER, OBSERVER_OPEN, OPEN};
        let rule = |min, max| Start::Players { min, max, wait_ms: 30000 };
        let due = |rule: Start, rows: &[(u8, u8)], waited: bool| rule.due(false, rows, |_| waited);
        let full = lobby_rows(&[HUMAN, HUMAN], &[OBSERVER_OPEN; 4]);
        assert!(due(rule(2, 8), &full, false));
        assert!(!due(rule(3, 8), &full, true));
        let watched = lobby_rows(&[HUMAN, HUMAN], &[OBSERVER, OBSERVER_OPEN, OBSERVER_OPEN, OBSERVER_OPEN]);
        assert!(due(rule(3, 8), &watched, false));
        assert!(!due(rule(4, 8), &watched, true));
        let open = lobby_rows(&[HUMAN, HUMAN, OPEN, OPEN], &[OBSERVER, OBSERVER_OPEN]);
        assert!(!due(rule(3, 8), &open, false));
        assert!(due(rule(3, 8), &open, true));
        assert!(due(rule(3, 3), &open, false));
        assert!(!due(rule(4, 8), &open, true));
        let closed = lobby_rows(&[HUMAN, OPEN], &[]);
        assert!(!due(rule(2, 8), &closed, true));
        assert!(due(rule(1, 8), &closed, true));
        assert!(Start::Asked.due(true, &[], |_| false) && !Start::Asked.due(false, &full, |_| true));
    }

    #[test]
    fn a_character_name_has_only_what_the_game_keeps() {
        for name in ["FIRST", "", "bwapi", "a b_c.d", "Name(1)@[x]`{y}~!#$%',"] {
            assert_eq!(character_refusal(name), None, "{name}");
        }
        for name in ["a-b", "a&b", "a+b", "a^b", "한글", "naïve"] {
            assert!(character_refusal(name).is_some_and(|reason| reason.contains("character_name")), "{name}");
        }
    }

    #[test]
    fn a_name_longer_than_the_games_player_name_is_refused() {
        assert_eq!(character_refusal("abcdefghijklmnopqrstuvwx"), None);
        assert!(character_refusal("abcdefghijklmnopqrstuvwxy").is_some_and(|reason| reason.contains("25 bytes")));
    }
}
