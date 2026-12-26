pub(crate) use bwrapi_layout::dialogs::controls;
pub(crate) use bwrapi_layout::dialogs::{
    battle_chat, battle_join, battle_toon, briefing, chat, confirm, connection, create, delete, end, game_list, login, main_menu, mission, passing,
    race_selection, POPUPS,
};

/// A popup is its position in [`POPUPS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Screen {
    Confirm,
    Delete,
    NewName,
    Popup(usize),
    Title,
    SignIn,
    Password,
    MainMenu,
    RaceSelection,
    Login,
    Create,
    ConnSel,
    GameSel,
    BattleJoin,
    BattleToon,
    BattleChat,
    Chat,
    End,
    Won,
    Lost,
    Briefing,
}

impl Screen {
    pub(crate) fn named(name: &str) -> Option<Self> {
        let is = |wanted: &str| name.eq_ignore_ascii_case(wanted);
        if let Some(popup) = POPUPS.iter().position(|(popup, _)| is(popup)) {
            return Some(Self::Popup(popup));
        }
        let table = [
            (confirm::NAME, Self::Confirm),
            (delete::NAME, Self::Delete),
            (login::NEW_NAME_POPUP, Self::NewName),
            (passing::TITLES[0], Self::Title),
            (passing::TITLES[1], Self::Title),
            (passing::SIGN_IN, Self::SignIn),
            (passing::PASSWORD, Self::Password),
            (main_menu::NAME, Self::MainMenu),
            (race_selection::NAME, Self::RaceSelection),
            (login::NAME, Self::Login),
            (create::NAME, Self::Create),
            (connection::NAME, Self::ConnSel),
            (game_list::NAME, Self::GameSel),
            (battle_join::NAME, Self::BattleJoin),
            (battle_toon::NAME, Self::BattleToon),
            (battle_chat::NAME, Self::BattleChat),
            (chat::NAME, Self::Chat),
            (end::NAME, Self::End),
            (mission::WON, Self::Won),
            (mission::LOST, Self::Lost),
            (briefing::TERRAN_READY_ROOM, Self::Briefing),
        ];
        table
            .into_iter()
            .find(|(wanted, _)| is(wanted))
            .map(|(_, screen)| screen)
            .or_else(|| name.to_ascii_lowercase().starts_with("ready").then_some(Self::Briefing))
    }
}

/// The screen the menus act on when several are open, first match first. `Popup(0)` stands for the open popup with the lowest position.
pub(crate) const FRONT: [Screen; 21] = [
    Screen::Confirm,
    Screen::Delete,
    Screen::NewName,
    Screen::Popup(0),
    Screen::Title,
    Screen::SignIn,
    Screen::Password,
    Screen::MainMenu,
    Screen::RaceSelection,
    Screen::Login,
    Screen::Create,
    Screen::ConnSel,
    Screen::GameSel,
    Screen::BattleJoin,
    Screen::BattleToon,
    Screen::BattleChat,
    Screen::Chat,
    Screen::End,
    Screen::Won,
    Screen::Lost,
    Screen::Briefing,
];

/// Each screen with the button that leaves it, in the order they are backed out of.
pub(crate) const BACK_OUT: [(Screen, i16); 11] = [
    (Screen::Confirm, confirm::CANCEL),
    (Screen::Delete, delete::CANCEL),
    (Screen::Chat, chat::LEAVE),
    (Screen::Create, create::CANCEL),
    (Screen::BattleJoin, battle_join::CANCEL),
    (Screen::GameSel, game_list::CANCEL),
    (Screen::BattleChat, battle_chat::LEAVE),
    (Screen::BattleToon, battle_toon::CANCEL),
    (Screen::ConnSel, connection::CANCEL),
    (Screen::Login, login::CANCEL),
    (Screen::RaceSelection, race_selection::CANCEL),
];
