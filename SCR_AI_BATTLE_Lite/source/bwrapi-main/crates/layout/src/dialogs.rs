//! Names of the game's menu dialogs and the ids of their controls, the same on both builds.

/// Screens the game leaves by itself: the start's title screens, Battle.net's web sign-in and a joined game's password
/// screen, which the join answers through its web panel.
pub mod passing {
    pub const TITLES: [&str; 2] = ["TitleDlg", "krLegalWarningScreen"];
    pub const SIGN_IN: &str = "WebAuthenticationPopup";
    pub const PASSWORD: &str = "IDD_PASSWORD_POPUP";
}

pub mod main_menu {
    pub const NAME: &str = "MainMenu";
    pub const SINGLE_PLAYER: i16 = 3;
    pub const NETWORK: i16 = 4;
}

pub mod race_selection {
    pub const NAME: &str = "RaceSelection";
    pub const CANCEL: i16 = 9;
    pub const OK: i16 = 10;
}

pub mod login {
    pub const NAME: &str = "Login";
    pub const NEW_NAME_POPUP: &str = "gluPEdit";
    pub const CANCEL: i16 = 5;
}

/// The popup with OK and Cancel, which the login screen's delete button opens to ask before it deletes the character and
/// its saved games.
pub mod confirm {
    pub const NAME: &str = "gluPOkCancel";
    pub const CANCEL: i16 = 3;
}

pub mod delete {
    pub const NAME: &str = "Delete";
    pub const CANCEL: i16 = 3;
    pub const CONFIRM: i16 = 7;
}

pub mod connection {
    pub const NAME: &str = "ConnSel";
    pub const CANCEL: i16 = 10;
}

pub mod game_list {
    pub const NAME: &str = "GameSel";
    pub const CANCEL: i16 = 15;
}

pub mod create {
    pub const NAME: &str = "Create";
    pub const CANCEL: i16 = 13;

    /// The game types the type combo box lists, in the order the game lists them. The entries' text depends on the language
    /// and their numbers count up over every screen the game has built, so the position is what names a type.
    pub const SINGLE_PLAYER_TYPES: [u32; 3] = [2, 3, 10];
    pub const NETWORK_TYPES: [u32; 12] = [15, 2, 3, 4, 10, 5, 6, 7, 8, 11, 12, 13];
}

pub mod chat {
    pub const NAME: &str = "Chat";
    pub const LEAVE: i16 = 10;
}

pub mod battle_join {
    pub const NAME: &str = "JoinMultiBattlenet";
    pub const CANCEL: i16 = 10;
}

pub mod battle_toon {
    pub const NAME: &str = "BattlenetToonRegistry";
    pub const OK: i16 = 5;
    pub const CANCEL: i16 = 6;
}

pub mod battle_chat {
    pub const NAME: &str = "ID_BATTLENET_CHAT";
    pub const CREATE: i16 = 12;
    pub const JOIN: i16 = 13;
    pub const LEAVE: i16 = 14;
}

pub mod end {
    pub const NAME: &str = "End";
    pub const RESTART: i16 = 7;
}

pub mod mission {
    pub const WON: &str = "WMission";
    pub const LOST: &str = "LMission";
    pub const END: i16 = -2;
}

pub mod briefing {
    pub const TERRAN_READY_ROOM: &str = "TerranRR";
    pub const PLAY: i16 = 13;
}

/// Popups with their OK button. A popup that only shows the game at work (`BattlenetPopup` while it connects, signs in or
/// creates a game) hides its OK and closes by itself; one that tells a message shows it.
pub const POPUPS: [(&str, i16); 4] = [("gluPOk", 1), ("gluPOkSplit", 1), ("BattlenetPopup", 1), ("dlgFatal", -2)];

/// Controls the menu code presses or reads.
pub mod controls {
    pub mod login {
        pub const OK: i16 = 4;
        pub const NEW: i16 = 6;
        pub const LIST: i16 = 8;
    }

    pub mod connection {
        pub const LIST: i16 = 5;
        pub const OK: i16 = 9;
    }

    pub mod game_list {
        pub const LIST: i16 = 6;
        pub const OK: i16 = 14;
        pub const CREATE: i16 = 16;
    }

    pub mod create {
        pub const LIST: i16 = 5;
        pub const MAP_LABEL: i16 = 6;
        pub const OK: i16 = 12;
        pub const GAME_TYPE: i16 = 17;
        pub const GAME_TYPE_EXTRA: i16 = 18;
        /// The local player's slot (single player screen only; the other slots follow it), then the races.
        pub const SLOT_COMBO: i16 = 20;
        pub const RACE_COMBO: i16 = 28;

        /// The entries of a slot's combo box on the single player screen.
        pub mod slot_entry {
            pub const CLOSED: usize = 0;
            pub const COMPUTER: usize = 1;
        }
    }

    pub mod chat {
        pub const START: i16 = 9;
        /// Its text is the start countdown's seconds left.
        pub const COUNTDOWN: i16 = 24;
    }

    pub mod time_out {
        pub const NAME: &str = "TimeOut";
        pub const DROP: i16 = 2;
    }
}

/// The flag bits and the kinds of a dialog control.
pub mod control {
    pub const FLAG_DISABLED: u32 = 0x1;
    pub const FLAG_VISIBLE: u32 = 0x2;
    pub const KIND_DEFAULT_BUTTON: u16 = 1;
    pub const KIND_BUTTON: u16 = 2;
    pub const KIND_OPTION: u16 = 3;
    pub const KIND_CHECKBOX: u16 = 4;
    pub const KIND_LIST_BOX: u16 = 12;
    pub const KIND_COMBO_BOX: u16 = 13;
    pub const KIND_LIGHT_UP_BUTTON: u16 = 14;
}
