use std::time::Instant;

use crate::dialog::Dialogs;
use crate::menu_flow::{rule, Due, Kind, Phase};
use crate::screen;

use super::config::{character_refusal, Game};
use super::{Menu, SETTLE};

/// A game list entry shows the game's name, a control character, its players and open player slots as `players/slots`,
/// and then its observers in parentheses.
fn players_full(entry: &str) -> bool {
    let counts = entry.split(char::is_control).nth(1).unwrap_or_default();
    let mut numbers = counts.split(|c: char| !c.is_ascii_digit()).filter(|number| !number.is_empty()).map(str::parse::<u32>);
    match (numbers.next(), numbers.next()) {
        (Some(Ok(players)), Some(Ok(slots))) => players >= slots,
        _ => true,
    }
}

impl Menu {
    pub(super) fn login(&mut self, dialogs: &Dialogs, dialog: usize, now: Instant) {
        let character = self.config.character.clone();
        if character == "WAIT" {
            return;
        }
        if let Some(reason) = character_refusal(&character) {
            self.fail(reason);
            return;
        }
        let (Some(list), Some(ok)) = (dialogs.child(dialog, screen::controls::login::LIST), dialogs.child(dialog, screen::controls::login::OK))
        else {
            return;
        };
        let first = character == "FIRST";
        if dialogs.count(list) == 0 {
            if first {
                self.new_character(dialogs, dialog, now);
            }
            return;
        }
        if !first {
            match dialogs.find_entry(list, &character) {
                Some(index) => {
                    if dialogs.selected(list) != index {
                        dialogs.select_index(list, index);
                        return;
                    }
                }
                None => {
                    self.new_character(dialogs, dialog, now);
                    return;
                }
            }
        }
        if self.front.settled(dialog, SETTLE, now) {
            self.typed = None;
            dialogs.press(ok);
        }
    }

    /// A name typed once that the list still lacks was refused by the game, as one it holds already: it is not typed again.
    fn new_character(&mut self, dialogs: &Dialogs, dialog: usize, now: Instant) {
        let Some(new) = dialogs.child(dialog, screen::controls::login::NEW) else { return };
        if !self.front.settled(dialog, SETTLE, now) {
            return;
        }
        if let Some(name) = self.typed.clone() {
            self.fail(format!("the game did not create the character {name}: the login screen came back without it"));
            return;
        }
        dialogs.press(new);
    }

    /// The entry is found by its provider: the game itself takes the provider whose name is the chosen entry's text.
    pub(super) fn connection(&mut self, dialogs: &Dialogs, dialog: usize, now: Instant) {
        let (Some(list), Some(ok)) =
            (dialogs.child(dialog, screen::controls::connection::LIST), dialogs.child(dialog, screen::controls::connection::OK))
        else {
            return;
        };
        let battle_net = self.config.battle_net;
        let name = dialogs.providers().into_iter().find(|(id, _)| bwrapi_layout::is_battle_net(*id) == battle_net).map(|(_, name)| name);
        let Some(wanted) = name.and_then(|name| dialogs.find_entry(list, &name)) else {
            if dialogs.count(list) > 0 {
                let kind = if battle_net { "Battle.net" } else { "local network" };
                self.fail(format!("the connection list has no {kind} entry"));
            }
            return;
        };
        if dialogs.selected(list) != wanted {
            dialogs.select_index(list, wanted);
            return;
        }
        if self.front.settled(dialog, SETTLE, now) {
            self.enter(Kind::Connecting(dialog, false), now);
            dialogs.press(ok);
        }
    }

    pub(super) fn game_list(&mut self, dialogs: &Dialogs, dialog: usize, now: Instant) {
        let (Some(list), Some(ok)) =
            (dialogs.child(dialog, screen::controls::game_list::LIST), dialogs.child(dialog, screen::controls::game_list::OK))
        else {
            return;
        };
        // The game hides the OK button while it joins the chosen game; another press or choice then starts the join over.
        if !dialogs.is_visible(ok) {
            return;
        }
        let joining = self.config.game != Game::Host;
        let target = match &self.config.game {
            Game::Host => None,
            Game::First => (dialogs.count(list) > 0).then_some(0),
            Game::Named(name) => dialogs.find_game(list, name),
        };
        // The game gives a player who joins the lowest free network id below the map's player count, and at the match start
        // moves an observer holding one above them, which games of the other bit width take at different times. An observer
        // that joins once the player slots are taken gets an id above them.
        if self.config.observer && target.is_some_and(|index| !players_full(&dialogs.entry_text(list, index))) {
            return;
        }
        if joining && target.is_none() {
            // The game may still be announced.
            let Phase::Listing { wait, .. } = &mut self.phase else { return };
            if wait.due(rule::join_wait(self.instance), now) == Due::Wait {
                return;
            }
        }
        if let Some(index) = target {
            self.maps.chosen.clear();
            if dialogs.selected(list) != index {
                dialogs.select_index(list, index);
                return;
            }
            if !dialogs.is_disabled(ok) && self.front.settled(dialog, SETTLE, now) {
                self.hosting = false;
                dialogs.press(ok);
            }
        } else if self.creating() && self.front.settled(dialog, SETTLE, now) {
            if let Some(create) = dialogs.child(dialog, screen::controls::game_list::CREATE) {
                self.hosting = true;
                dialogs.press(create);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_list_entry_is_full_once_its_players_take_its_open_player_slots() {
        assert!(!players_full("bwrapi\u{12}1/2"));
        assert!(!players_full("bwrapi\u{12}1/2 (0/1)"));
        assert!(players_full("bwrapi\u{12}2/2 (0/1)"));
        assert!(players_full("bwrapi\u{12}2/2 (1/1)"));
        assert!(!players_full("4p 8/8\u{12}3/4"));
        assert!(players_full("bwrapi"));
    }
}
