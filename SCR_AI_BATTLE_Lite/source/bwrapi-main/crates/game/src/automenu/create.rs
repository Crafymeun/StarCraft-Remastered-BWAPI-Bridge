use std::time::Instant;

use bwrapi_engine::lobby::PLAYER_SLOTS;

use crate::dialog::Dialogs;
use crate::lobby::slot_type;
use crate::mapfile::FileKind;
use crate::menu_flow::{rule, CreateStep, Deadline, Due, Phase};
use crate::screen::{
    self,
    controls::create::{slot_entry, RACE_COMBO, SLOT_COMBO},
};

use super::config::Start;
use super::lobby::{SlotKind, SlotWish};
use super::{Menu, MAP_ROOT, SETTLE};

/// The map stands chosen: the slots and races are set next.
fn picked(step: &mut CreateStep, deadline: &mut Deadline, now: Instant) {
    if !matches!(step, CreateStep::Settings | CreateStep::Ready) {
        *step = CreateStep::Settings;
        *deadline = Deadline::start(rule::SINGLE_SLOTS, now);
    }
}

/// Returns `(player type, race)` as shown and whether the slot stands as wished; a slot no one asked for stands as a
/// screen that fixes it shows it. A tick that changed a box is never final: the boxes it brings in (a computer's race)
/// appear a tick later.
fn drive_slot(dialogs: &Dialogs, dialog: usize, index: usize, wish: SlotWish, asked: bool) -> ((u8, u8), bool) {
    let usable = |combo: usize| (dialogs.is_visible(combo) && !dialogs.is_disabled(combo)).then_some(combo);
    let kind_box = |id: i16| dialogs.child(dialog, id + index as i16);
    let mut changed = false;
    if let Some(combo) = kind_box(SLOT_COMBO).filter(|_| index > 0).and_then(usable) {
        let kind = if wish.kind == SlotKind::Computer { slot_entry::COMPUTER } else { slot_entry::CLOSED };
        if dialogs.selected(combo) != kind {
            dialogs.select_index(combo, kind);
            changed = true;
        }
    }
    if let (Some(combo), Some(race), true) = (kind_box(RACE_COMBO).and_then(usable), wish.race, wish.kind != SlotKind::Closed) {
        if dialogs.entry_value(combo, dialogs.selected(combo)) != race {
            dialogs.select_value(combo, race);
            changed = true;
        }
    }
    let (kind, race) = create_slot(dialogs, dialog, index);
    let kind_shown = !asked || index == 0 || kind == wish.kind.slot_type();
    let race_shown = !asked || wish.kind == SlotKind::Closed || wish.race.is_none_or(|wanted| u32::from(race) == wanted);
    ((kind, race), !changed && kind_shown && race_shown)
}

/// `(player type, race)` of a slot as the create screen shows it; a slot whose boxes the map hides is `NONE`.
pub(super) fn create_slot(dialogs: &Dialogs, dialog: usize, index: usize) -> (u8, u8) {
    let kind_box = |id: i16| dialogs.child(dialog, id + index as i16);
    let listed_kind = kind_box(SLOT_COMBO).filter(|combo| index > 0 && dialogs.is_visible(*combo));
    let kind = match (index, listed_kind) {
        (0, _) => slot_type::HUMAN,
        (_, Some(combo)) if dialogs.selected(combo) == slot_entry::COMPUTER => slot_type::COMPUTER,
        (_, Some(_)) => slot_type::CLOSED,
        (_, None) => slot_type::NONE,
    };
    let race = kind_box(RACE_COMBO)
        .filter(|combo| kind != slot_type::NONE && kind != slot_type::CLOSED && dialogs.is_visible(*combo))
        .map_or(u8::MAX, |combo| dialogs.entry_value(combo, dialogs.selected(combo)) as u8);
    (kind, race)
}

impl Menu {
    /// A lobby taken as the game shows it has no map to pick: the screen's stands.
    pub(super) fn create_screen(&mut self, dialogs: &Dialogs, dialog: usize, now: Instant) {
        if self.maps.chosen.is_empty() && self.run.is_none() {
            return;
        }
        let (Some(list), Some(ok)) = (dialogs.child(dialog, screen::controls::create::LIST), dialogs.child(dialog, screen::controls::create::OK))
        else {
            return;
        };
        if !self.pick_map(dialogs, dialog, list, ok, now) {
            return;
        }
        let mut stands = true;
        if self.maps.chosen_kind == FileKind::Map {
            let Some(types) = dialogs.child(dialog, screen::controls::create::GAME_TYPE).filter(|types| dialogs.count(*types) > 0) else { return };
            match self.type_entry(dialogs, types) {
                Some(index) if dialogs.selected(types) != index => {
                    dialogs.select_index(types, index);
                    return;
                }
                None if self.config.game_type.is_some() => {
                    self.fail("the create screen does not list the game type".to_owned());
                    return;
                }
                _ => {}
            }
            if let Some(extra) = dialogs.child(dialog, screen::controls::create::GAME_TYPE_EXTRA) {
                if self.config.game_subtype != 0 && dialogs.is_visible(extra) {
                    if dialogs.count(extra) == 0 {
                        return;
                    }
                    let value = self.config.game_type.and_then(|game_type| dialogs.setting_value(game_type, self.config.game_subtype));
                    let begins_with = |index: &usize| {
                        let text = dialogs.entry_text(extra, *index);
                        text.split(|letter: char| !letter.is_ascii_digit()).next().and_then(|number| number.parse().ok()) == value
                    };
                    let Some(index) = (0..dialogs.count(extra)).find(begins_with).filter(|_| value.is_some()) else {
                        self.fail(format!("the game type has no setting {}", self.config.game_subtype));
                        return;
                    };
                    if dialogs.selected(extra) != index {
                        dialogs.select_index(extra, index);
                        return;
                    }
                }
                if !self.config.game_type_extra.is_empty() && dialogs.is_visible(extra) {
                    if dialogs.count(extra) == 0 {
                        return;
                    }
                    if !dialogs.entry_text(extra, dialogs.selected(extra)).eq_ignore_ascii_case(&self.config.game_type_extra) {
                        dialogs.select_text(extra, &self.config.game_type_extra);
                        return;
                    }
                }
            }
            if self.config.single_player() {
                stands = self.single_player_slots(dialogs, dialog, now);
            }
        }
        if self.config.single_player() {
            let ready = stands && !dialogs.has_acts();
            if let Some(run) = self.run.as_mut() {
                run.ready = ready;
            }
            let started = self.config.start != Start::Asked || self.run.as_ref().is_some_and(|run| run.go);
            if !(ready && started) {
                return;
            }
        }
        if self.front.settled(dialog, SETTLE * 2, now) {
            dialogs.press(ok);
        }
    }

    /// True once every slot stands as wished; a slot that does not within its time is given up.
    fn single_player_slots(&mut self, dialogs: &Dialogs, dialog: usize, now: Instant) -> bool {
        let mut wrong = None;
        for index in 0..PLAYER_SLOTS {
            let (shown, stands) = drive_slot(dialogs, dialog, index, self.seats.wish[index], self.seats.asked[index]);
            self.seats.shown[index] = shown;
            if !stands {
                wrong.get_or_insert(index);
            }
        }
        let Phase::Creating { step, deadline, .. } = &mut self.phase else { return wrong.is_none() };
        let Some(slot) = wrong else {
            self.seats.slots_shown();
            *step = CreateStep::Ready;
            *deadline = Deadline::start(rule::SINGLE_SLOTS, now);
            return true;
        };
        if *step == CreateStep::Ready {
            *step = CreateStep::Settings;
        }
        if deadline.due(rule::SINGLE_SLOTS, now) == Due::Over {
            *deadline = Deadline::start(rule::SINGLE_SLOTS, now);
            let wish = self.seats.wish[slot];
            let (kind, race) = self.seats.shown[slot];
            let race_asked = wish.race.map_or_else(|| "its race".to_owned(), |race| format!("race {race}"));
            self.give_up_slot(slot);
            self.fail(if kind == slot_type::NONE {
                format!("the map hides the boxes of slot {slot}, so it cannot be set to {:?}", wish.kind)
            } else if wish.kind != SlotKind::Closed && race == u8::MAX {
                format!("the create screen shows no race box for slot {slot}, so {race_asked} cannot be set")
            } else {
                format!("the create screen does not show slot {slot} as {:?} with {race_asked}", wish.kind)
            });
        }
        false
    }

    fn type_entry(&self, dialogs: &Dialogs, types: usize) -> Option<usize> {
        let wanted = self.config.game_type?;
        let listed: &[u32] = if self.config.single_player() { &screen::create::SINGLE_PLAYER_TYPES } else { &screen::create::NETWORK_TYPES };
        if listed.len() != dialogs.count(types) {
            return None;
        }
        listed.iter().position(|kind| *kind == wanted)
    }

    /// True once the chosen map stands selected.
    fn pick_map(&mut self, dialogs: &Dialogs, dialog: usize, list: usize, ok: usize, now: Instant) -> bool {
        let Phase::Creating { step, deadline, opened_from, .. } = &mut self.phase else { return false };
        if self.maps.chosen.is_empty() {
            picked(step, deadline, now);
            return true;
        }
        let label = dialogs.child(dialog, screen::controls::create::MAP_LABEL).map(|label| dialogs.name(label)).unwrap_or_default();
        if self.copy.is_some() || opened_from.as_ref() == Some(&label) {
            return false;
        }
        *opened_from = None;
        match *step {
            CreateStep::Climb => {
                if label.eq_ignore_ascii_case(MAP_ROOT) {
                    *step = CreateStep::Descend(0);
                } else if dialogs.count(list) > 0 {
                    dialogs.select_index(list, 0);
                    dialogs.press(ok);
                    *opened_from = Some(label);
                }
                false
            }
            CreateStep::Descend(done) => {
                let Some(folder) = self.maps.folders.get(done) else {
                    *step = CreateStep::Pick;
                    return false;
                };
                match dialogs.find_entry(list, &format!("[{folder}]")) {
                    Some(index) => {
                        dialogs.select_index(list, index);
                        dialogs.press(ok);
                        *opened_from = Some(label);
                        *step = CreateStep::Descend(done + 1);
                    }
                    None => self.map_failed(),
                }
                false
            }
            CreateStep::Pick | CreateStep::Settings | CreateStep::Ready => match dialogs.find_entry(list, &self.maps.chosen) {
                Some(index) if dialogs.selected(list) == index => {
                    picked(step, deadline, now);
                    true
                }
                Some(index) => {
                    dialogs.select_index(list, index);
                    *step = CreateStep::Pick;
                    false
                }
                None => {
                    self.map_failed();
                    false
                }
            },
        }
    }

    pub(super) fn copy_failed(&mut self, reason: String) {
        self.fail(reason);
        if self.run.is_none() {
            self.failures += 1;
            self.choose_new_map();
        }
    }

    fn map_failed(&mut self) {
        if self.run.is_some() {
            let reason = format!("the game's map list does not hold {}", self.maps.chosen);
            self.fail(reason);
            return;
        }
        self.failures += 1;
        self.choose_new_map();
        self.restart_pick();
    }
}
