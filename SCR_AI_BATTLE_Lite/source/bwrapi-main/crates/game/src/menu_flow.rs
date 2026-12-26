//! The auto-menu's decisions apart from the game: which open screen is in front, which phase follows it, and when a retry is due.

use std::time::{Duration, Instant};

use crate::screen::{self, Screen, FRONT};

mod phase;
pub(crate) use phase::{CreateStep, LobbyStep, Phase, RECOVER};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Network {
    SinglePlayer,
    Host,
    Join,
}

/// BWAPI's `lan_mode` names an entry of the connection list. The game lists Battle.net and one local network, which
/// every other name (the other local networks, a direct cable, a modem) stands for.
pub(crate) fn names_battle_net(lan_mode: &str) -> bool {
    lan_mode.trim().to_ascii_lowercase().starts_with("battle.net")
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Retry {
    every: Duration,
    tries: u32,
}

impl Retry {
    const FOREVER: u32 = u32::MAX;

    const fn new(every: Duration, tries: u32) -> Self {
        Self { every, tries }
    }
}

pub(crate) mod rule {
    use super::Retry;
    use std::time::Duration;

    /// The single player create screen has this long to show the asked slots.
    pub const SINGLE_SLOTS: Retry = Retry::new(Duration::from_secs(4), 0);
    /// BWAPI asks for the race every 300 ms.
    pub const RACE: Retry = Retry::new(Duration::from_millis(300), 20);
    pub const HOST_SLOTS: Retry = Retry::new(Duration::from_secs(2), 5);
    /// A move to an observer slot is asked again until the player sits there: the host may open a slot later.
    pub const WATCH: Retry = Retry::new(Duration::from_secs(2), Retry::FOREVER);

    /// BWAPI waits this long for the game to join to be listed.
    pub fn join_wait(instance: usize) -> Retry {
        Retry::new(Duration::from_millis(3000 * (instance as u64 + 1)), Retry::FOREVER)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Deadline {
    at: Instant,
    left: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Due {
    Wait,
    Again,
    Over,
}

impl Deadline {
    pub(crate) fn start(rule: Retry, now: Instant) -> Self {
        Self { at: now + rule.every, left: rule.tries }
    }

    pub(crate) fn now(rule: Retry, now: Instant) -> Self {
        Self { at: now, left: rule.tries }
    }

    pub(crate) fn due(&mut self, rule: Retry, now: Instant) -> Due {
        if now < self.at {
            return Due::Wait;
        }
        if self.left == 0 {
            return Due::Over;
        }
        if self.left != Retry::FOREVER {
            self.left -= 1;
        }
        self.at = now + rule.every;
        Due::Again
    }
}

/// A screen is acted on only once it has stood still for a while.
pub(crate) struct Front {
    dialog: usize,
    since: Instant,
}

impl Front {
    pub(crate) fn new(now: Instant) -> Self {
        Self { dialog: 0, since: now }
    }

    pub(crate) fn watch(&mut self, dialog: usize, now: Instant) {
        if self.dialog != dialog {
            self.dialog = dialog;
            self.since = now;
        }
    }

    pub(crate) fn settled(&mut self, dialog: usize, wait: Duration, now: Instant) -> bool {
        self.watch(dialog, now);
        if now.duration_since(self.since) < wait {
            return false;
        }
        self.since = now;
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Settle {
    Half,
    Full,
}

const BATTLE_NET: [Screen; 3] = [Screen::BattleChat, Screen::BattleJoin, Screen::BattleToon];

pub(crate) struct Seen {
    pub open: Vec<(Screen, usize)>,
    /// A create screen with the single player slot boxes.
    pub single_create: bool,
    pub popup_ok: Option<usize>,
    /// An open screen the menus do not know, by name.
    pub stranger: Option<(String, usize)>,
}

impl Seen {
    pub(crate) fn addr(&self, screen: Screen) -> Option<usize> {
        self.open.iter().find(|(open, _)| *open == screen).map(|(_, dialog)| *dialog)
    }

    pub(crate) fn has(&self, screen: Screen) -> bool {
        self.addr(screen).is_some()
    }

    /// Whether `dialog` is still one of `screens`: another screen can take the place of a closed one.
    fn holds(&self, dialog: usize, screens: &[Screen]) -> bool {
        self.open.iter().any(|(open, at)| *at == dialog && screens.contains(open))
    }

    /// The popup at the lowest position in [`screen::POPUPS`].
    pub(crate) fn popup(&self) -> Option<(usize, usize)> {
        self.open
            .iter()
            .filter_map(|(screen, dialog)| match screen {
                Screen::Popup(position) => Some((*position, *dialog)),
                _ => None,
            })
            .min_by_key(|(position, _)| *position)
    }

    /// Popups and the lobby itself are not part of the walk.
    fn walks(&self) -> bool {
        self.open.iter().any(|(screen, _)| !matches!(screen, Screen::Popup(_) | Screen::Chat))
    }

    pub(crate) fn network_create(&self) -> bool {
        self.has(Screen::Create) && !self.single_create
    }

    fn any(&self, screens: &[Screen]) -> bool {
        screens.iter().any(|screen| self.has(*screen))
    }

    /// A screen of the way to a Battle.net game is open.
    pub(crate) fn battle_net(&self) -> bool {
        self.any(&BATTLE_NET)
    }

    fn elsewhere(&self, (network, battle): (Network, bool)) -> bool {
        const LAN: [Screen; 1] = [Screen::GameSel];
        const SINGLE: [Screen; 1] = [Screen::RaceSelection];
        match (network, battle) {
            (Network::SinglePlayer, _) => {
                self.network_create() || self.any(&[Screen::Chat, Screen::ConnSel]) || self.any(&LAN) || self.any(&BATTLE_NET)
            }
            (_, true) => self.single_create || self.any(&SINGLE) || self.any(&LAN),
            (_, false) => self.single_create || self.any(&SINGLE) || self.any(&BATTLE_NET),
        }
    }

    pub(crate) fn front(&self, want: &Want) -> Option<(Screen, usize)> {
        FRONT.into_iter().find_map(|kind| {
            let found = match kind {
                Screen::Popup(_) => self.popup().map(|(position, dialog)| (Screen::Popup(position), dialog)),
                _ => self.open.iter().find(|(open, _)| *open == kind).copied(),
            };
            found.filter(|(screen, _)| match screen {
                Screen::NewName => self.has(Screen::Login),
                Screen::Won | Screen::Lost => want.request.is_some(),
                _ => true,
            })
        })
    }
}

pub(crate) struct Want {
    pub single: bool,
    pub request: Option<(Network, bool)>,
    pub creating: bool,
    pub rejoins_left: u32,
    /// The refusal popup in front was already taken from `rejoins_left`: it is answered again until it closes.
    pub refused: bool,
    pub errored: bool,
    pub restarts: bool,
    pub host_ready: bool,
}

impl Want {
    fn battle_host(&self) -> bool {
        self.request == Some((Network::Host, true))
    }

    fn battle_join(&self) -> bool {
        self.request == Some((Network::Join, true))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Begin,
    Walking,
    /// The request cancels the screens of another kind of lobby, one by one, until the main menu. The login after the single player
    /// chooser is cancelled too: its OK goes back to the chooser.
    ToMainMenu,
    Listing(usize),
    /// The connection screen's OK was pressed. True once the game answered it with a screen of its own (a sign-in or a
    /// message): the connection screen staying in front then means the connection ended there. After a sign-in the game
    /// shows it for a moment before the next screen.
    Connecting(usize, bool),
    /// A refused join is tried again, and a request that finds a network lobby open makes its own.
    Leaving(usize),
    Creating(usize),
    Battle,
    Lobby(usize),
    BackingOut,
}

impl Kind {
    fn bound(self) -> Option<(usize, &'static [Screen])> {
        match self {
            Self::Listing(dialog) => Some((dialog, &[Screen::GameSel])),
            Self::Connecting(dialog, _) => Some((dialog, &[Screen::ConnSel])),
            Self::Leaving(dialog) => Some((dialog, &[Screen::GameSel, Screen::Chat])),
            Self::Creating(dialog) => Some((dialog, &[Screen::Create])),
            Self::Lobby(dialog) => Some((dialog, &[Screen::Chat])),
            _ => None,
        }
    }
}

pub(crate) enum Popup {
    Rejoin,
    Fail,
    Chat,
    Create,
    List,
    Plain,
}

pub(crate) enum Act {
    Wait,
    BackOut,
    /// The phase becomes `then` with the press.
    Press {
        screen: Screen,
        button: i16,
        settle: Settle,
        then: Kind,
    },
    NewName,
    Popup {
        how: Popup,
        then: Kind,
    },
    Login,
    Connection,
    ConnectionEnded,
    /// A request stands on a screen it has no way out of.
    Stuck,
    GameList,
    Create,
    Lobby,
    Host,
    Join,
}

/// A press moves the phase on only when it is done, so its target is `then`.
pub(crate) fn next(kind: Kind, seen: &Seen, want: &Want) -> (Kind, Act) {
    let mut kind = kind;
    if kind.bound().is_some_and(|(dialog, screens)| !seen.open.is_empty() && !seen.holds(dialog, screens)) {
        kind = Kind::Walking;
    }
    if kind == Kind::BackingOut {
        return (kind, Act::BackOut);
    }
    if want.request.is_some_and(|request| seen.elsewhere(request)) {
        kind = Kind::ToMainMenu;
    }
    if kind == Kind::ToMainMenu {
        if !seen.has(Screen::MainMenu) {
            let backs_out = screen::BACK_OUT.into_iter().any(|(screen, _)| seen.has(screen));
            return (kind, if backs_out { Act::BackOut } else { idle(seen, want) });
        }
        kind = Kind::Walking;
    }
    if kind == Kind::Begin {
        if let Some(chat) = seen.addr(Screen::Chat) {
            kind = Kind::Leaving(chat);
        } else if seen.walks() {
            kind = Kind::Walking;
        }
    }
    const ENDS_BATTLE: [Screen; 5] = [Screen::Chat, Screen::BattleChat, Screen::MainMenu, Screen::ConnSel, Screen::Login];
    if kind == Kind::Battle && (want.request.is_none() || want.errored || ENDS_BATTLE.into_iter().any(|screen| seen.has(screen))) {
        kind = Kind::Walking;
    }
    let Some((front, dialog)) = seen.front(want) else { return (kind, idle(seen, want)) };
    if let (Kind::Connecting(connection, false), Screen::Popup(_) | Screen::SignIn) = (kind, front) {
        kind = Kind::Connecting(connection, true);
    }
    let press = |screen, button, settle, then| (kind, Act::Press { screen, button, settle, then });
    match front {
        // Its OK deletes the chosen character and its saved games.
        Screen::Confirm => press(front, screen::confirm::CANCEL, Settle::Half, kind),
        Screen::Delete => press(front, screen::delete::CONFIRM, Settle::Half, kind),
        Screen::NewName => (kind, Act::NewName),
        Screen::Popup(_) => popup(kind, seen, want),
        Screen::Title | Screen::SignIn | Screen::Password => (kind, Act::Wait),
        Screen::MainMenu => {
            let button = if want.single { screen::main_menu::SINGLE_PLAYER } else { screen::main_menu::NETWORK };
            (Kind::Walking, Act::Press { screen: front, button, settle: Settle::Full, then: Kind::Walking })
        }
        Screen::RaceSelection => press(front, screen::race_selection::OK, Settle::Full, kind),
        Screen::Login => (kind, Act::Login),
        Screen::Create if want.battle_host() => match kind {
            Kind::Battle => (kind, Act::Wait),
            _ if want.host_ready && !want.errored => (kind, Act::Host),
            _ => (kind, Act::Wait),
        },
        Screen::Create => (Kind::Creating(dialog), Act::Create),
        Screen::ConnSel => match kind {
            Kind::Connecting(connection, true) if connection == dialog => (kind, Act::ConnectionEnded),
            Kind::Connecting(connection, false) if connection == dialog => (kind, Act::Wait),
            _ => (kind, Act::Connection),
        },
        Screen::GameSel if kind == Kind::Leaving(dialog) => press(front, screen::game_list::CANCEL, Settle::Half, kind),
        Screen::GameSel => (Kind::Listing(dialog), Act::GameList),
        Screen::BattleJoin if want.battle_join() => match kind {
            Kind::Battle => (kind, Act::Wait),
            _ if !want.errored => (kind, Act::Join),
            _ => (kind, Act::Wait),
        },
        Screen::BattleJoin => (kind, Act::Wait),
        Screen::BattleToon if want.request.is_some_and(|(_, battle)| battle) => press(front, screen::battle_toon::OK, Settle::Full, kind),
        Screen::BattleChat => match want.request {
            Some((network, true)) => {
                let button = if network == Network::Host { screen::battle_chat::CREATE } else { screen::battle_chat::JOIN };
                press(front, button, Settle::Full, kind)
            }
            _ => (kind, Act::Wait),
        },
        Screen::Chat if kind == Kind::Leaving(dialog) => press(front, screen::chat::LEAVE, Settle::Full, kind),
        Screen::Chat => (Kind::Lobby(dialog), Act::Lobby),
        Screen::End if want.restarts => press(front, screen::end::RESTART, Settle::Full, Kind::Walking),
        Screen::Won | Screen::Lost => press(front, screen::mission::END, Settle::Half, Kind::Walking),
        Screen::Briefing => press(front, screen::briefing::PLAY, Settle::Full, Kind::Walking),
        Screen::BattleToon | Screen::End => (kind, Act::Wait),
    }
}

/// Nothing in front to act on: a request on a screen the menus do not know cannot go on from there.
fn idle(seen: &Seen, want: &Want) -> Act {
    if want.request.is_some() && seen.stranger.is_some() {
        Act::Stuck
    } else {
        Act::Wait
    }
}

fn popup(kind: Kind, seen: &Seen, want: &Want) -> (Kind, Act) {
    // A popup that only waits for the game (creating a game) has no visible OK; one that reports an error has.
    if seen.popup_ok.is_none() {
        return (kind, Act::Wait);
    }
    let chat = seen.addr(Screen::Chat);
    let list = seen.addr(Screen::GameSel);
    let create = seen.addr(Screen::Create);
    let (how, then) = if let Some((network, _)) = want.request {
        let rejoin = network == Network::Join && (want.rejoins_left > 0 || want.refused);
        match (rejoin, chat, list) {
            (true, Some(chat), _) => (Popup::Rejoin, Kind::Leaving(chat)),
            (true, None, Some(list)) => (Popup::Rejoin, Kind::Leaving(list)),
            (true, None, None) if create.is_none() => (Popup::Rejoin, Kind::Walking),
            _ => (Popup::Fail, kind),
        }
    } else {
        match (chat, create, list) {
            (Some(chat), _, _) => (Popup::Chat, Kind::Lobby(chat)),
            (None, Some(create), _) if want.creating => (Popup::Create, Kind::Creating(create)),
            (None, _, Some(list)) => (Popup::List, Kind::Leaving(list)),
            _ => (Popup::Plain, kind),
        }
    };
    (kind, Act::Popup { how, then })
}

const BEFORE_LOBBY: [Screen; 9] = [
    Screen::MainMenu,
    Screen::RaceSelection,
    Screen::Login,
    Screen::ConnSel,
    Screen::GameSel,
    Screen::BattleChat,
    Screen::BattleJoin,
    Screen::BattleToon,
    Screen::Create,
];

/// The lobby is left when its screen is gone, or is another screen now, and a screen of the way to a lobby is open instead.
/// While the match loads after the start there is none, so that is not a leaving.
pub(crate) fn left(lobby: Option<usize>, seen: &Seen) -> bool {
    let Some(lobby) = lobby else { return false };
    let stands = seen.open.iter().any(|(screen, dialog)| *dialog == lobby && matches!(screen, Screen::Chat | Screen::Create));
    !stands && seen.open.iter().any(|(screen, _)| BEFORE_LOBBY.contains(screen))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: fn(u64) -> Duration = Duration::from_millis;

    fn seen(names: &[(&str, usize)]) -> Seen {
        let open = names.iter().filter_map(|(name, dialog)| Screen::named(name).map(|screen| (screen, *dialog))).collect();
        let stranger = names.iter().find(|(name, _)| Screen::named(name).is_none()).map(|(name, dialog)| ((*name).to_owned(), *dialog));
        Seen { open, single_create: false, popup_ok: None, stranger }
    }

    fn want() -> Want {
        Want { single: false, request: None, creating: false, rejoins_left: 3, refused: false, errored: false, restarts: false, host_ready: true }
    }

    fn requesting(network: Network, battle: bool) -> Want {
        Want { request: Some((network, battle)), ..want() }
    }

    fn front(names: &[(&str, usize)], want: &Want) -> Option<Screen> {
        seen(names).front(want).map(|(screen, _)| screen)
    }

    fn press_of(act: &Act) -> Option<(Screen, i16, Kind)> {
        match act {
            Act::Press { screen, button, then, .. } => Some((*screen, *button, *then)),
            _ => None,
        }
    }

    #[test]
    fn front_follows_the_priority_table() {
        let all = [
            ("gluPOkCancel", 30),
            ("Delete", 1),
            ("gluPEdit", 2),
            ("gluPOk", 3),
            ("TitleDlg", 20),
            ("WebAuthenticationPopup", 21),
            ("IDD_PASSWORD_POPUP", 22),
            ("MainMenu", 4),
            ("RaceSelection", 5),
            ("Login", 6),
            ("Create", 7),
            ("ConnSel", 8),
            ("GameSel", 9),
            ("JoinMultiBattlenet", 10),
            ("BattlenetToonRegistry", 11),
            ("ID_BATTLENET_CHAT", 12),
            ("Chat", 13),
            ("End", 14),
            ("WMission", 15),
            ("LMission", 16),
            ("TerranRR", 17),
        ];
        let want = requesting(Network::Join, false);
        for skip in 0..all.len() {
            let rest: Vec<_> = all[skip..].to_vec();
            assert_eq!(front(&rest, &want), Screen::named(rest[0].0), "{}", rest[0].0);
        }
    }

    #[test]
    fn front_gates() {
        assert_eq!(front(&[("gluPEdit", 1)], &want()), None);
        assert_eq!(front(&[("gluPEdit", 1), ("Login", 2)], &want()), Some(Screen::NewName));
        assert_eq!(front(&[("WMission", 1)], &want()), None);
        assert_eq!(front(&[("LMission", 1)], &requesting(Network::SinglePlayer, false)), Some(Screen::Lost));
        assert_eq!(front(&[("LMission", 1), ("WMission", 2)], &requesting(Network::SinglePlayer, false)), Some(Screen::Won));
        assert_eq!(front(&[("ReadyZ", 1)], &want()), Some(Screen::Briefing));
        assert_eq!(front(&[("readyt", 1), ("End", 2)], &want()), Some(Screen::End));
        assert_eq!(front(&[("Unknown", 1)], &want()), None);
    }

    #[test]
    fn front_prefers_the_lowest_popup() {
        let both = [("dlgFatal", 1), ("gluPOkSplit", 2), ("Chat", 3)];
        assert_eq!(seen(&both).front(&want()), Some((Screen::Popup(1), 2)));
        assert_eq!(seen(&[("GLUPOK", 1), ("gluPOkSplit", 2)]).front(&want()), Some((Screen::Popup(0), 1)));
    }

    #[test]
    fn debounce_waits_again_for_another_screen() {
        let start = Instant::now();
        let mut front = Front::new(start);
        assert!(!front.settled(1, MS(100), start));
        assert!(!front.settled(1, MS(100), start + MS(99)));
        assert!(front.settled(1, MS(100), start + MS(100)));
        assert!(!front.settled(1, MS(100), start + MS(150)));
        assert!(!front.settled(2, MS(100), start + MS(250)));
        assert!(!front.settled(2, MS(100), start + MS(349)));
        assert!(front.settled(2, MS(100), start + MS(350)));
        front.watch(3, start + MS(400));
        assert!(!front.settled(3, MS(100), start + MS(450)));
        assert!(front.settled(3, MS(100), start + MS(500)));
    }

    #[test]
    fn deadline_bounds() {
        let rule = Retry::new(MS(100), 2);
        let start = Instant::now();
        let mut deadline = Deadline::start(rule, start);
        assert_eq!(deadline.due(rule, start + MS(99)), Due::Wait);
        assert_eq!(deadline.due(rule, start + MS(100)), Due::Again);
        assert_eq!(deadline.due(rule, start + MS(150)), Due::Wait);
        assert_eq!(deadline.due(rule, start + MS(200)), Due::Again);
        assert_eq!(deadline.due(rule, start + MS(300)), Due::Over);
        assert_eq!(deadline.due(rule, start + MS(400)), Due::Over);
    }

    #[test]
    fn deadline_without_tries_is_over_once_it_passes() {
        let start = Instant::now();
        let mut deadline = Deadline::start(rule::SINGLE_SLOTS, start);
        assert_eq!(deadline.due(rule::SINGLE_SLOTS, start + Duration::from_millis(3999)), Due::Wait);
        assert_eq!(deadline.due(rule::SINGLE_SLOTS, start + Duration::from_secs(4)), Due::Over);
        assert_eq!(Deadline::now(rule::SINGLE_SLOTS, start).due(rule::SINGLE_SLOTS, start), Due::Over);
    }

    #[test]
    fn deadline_forever_never_ends() {
        let rule = rule::join_wait(1);
        let start = Instant::now();
        let mut deadline = Deadline::start(rule, start);
        assert_eq!(deadline.due(rule, start + MS(5999)), Due::Wait);
        let mut at = start;
        for _ in 0..50 {
            at += MS(6000);
            assert_eq!(deadline.due(rule, at), Due::Again);
        }
    }

    #[test]
    fn a_move_to_an_observer_slot_is_asked_at_once_and_again_every_two_seconds() {
        let start = Instant::now();
        let mut deadline = Deadline::now(rule::WATCH, start);
        assert_eq!(deadline.due(rule::WATCH, start), Due::Again);
        assert_eq!(deadline.due(rule::WATCH, start + MS(1999)), Due::Wait);
        for seconds in 1..50 {
            assert_eq!(deadline.due(rule::WATCH, start + Duration::from_secs(2 * seconds)), Due::Again);
        }
    }

    #[test]
    fn host_slots_send_five_times_then_fail() {
        let start = Instant::now();
        let mut deadline = Deadline::now(rule::HOST_SLOTS, start);
        let mut at = start;
        let mut sent = 0;
        while deadline.due(rule::HOST_SLOTS, at) == Due::Again {
            sent += 1;
            at += Duration::from_secs(2);
        }
        assert_eq!(sent, 5);
    }

    #[test]
    fn race_retries_twenty_times_before_it_is_over() {
        let start = Instant::now();
        let mut deadline = Deadline::now(rule::RACE, start);
        let mut at = start;
        let mut tried = 0;
        while deadline.due(rule::RACE, at) == Due::Again {
            tried += 1;
            at += MS(300);
        }
        assert_eq!(tried, 20);
    }

    fn kind_and(next: (Kind, Act)) -> (Kind, &'static str) {
        let act = match next.1 {
            Act::BackOut => "back out",
            Act::Wait => "wait",
            Act::Create => "create",
            Act::Lobby => "lobby",
            Act::GameList => "game list",
            Act::Stuck => "stuck",
            Act::Connection => "connection",
            Act::ConnectionEnded => "connection ended",
            _ => "other",
        };
        (next.0, act)
    }

    #[test]
    fn a_network_request_leaves_the_single_player_screens_through_the_login() {
        let want = requesting(Network::Host, false);
        let mut single = seen(&[("Create", 1)]);
        single.single_create = true;
        assert_eq!(kind_and(next(Kind::Begin, &single, &want)), (Kind::ToMainMenu, "back out"));
        assert_eq!(kind_and(next(Kind::Begin, &seen(&[("RaceSelection", 2)]), &want)), (Kind::ToMainMenu, "back out"));
        assert_eq!(kind_and(next(Kind::ToMainMenu, &seen(&[("Login", 3)]), &want)), (Kind::ToMainMenu, "back out"));
        assert_eq!(kind_and(next(Kind::ToMainMenu, &seen(&[]), &want)), (Kind::ToMainMenu, "wait"));
        let (kind, act) = next(Kind::ToMainMenu, &seen(&[("MainMenu", 4)]), &want);
        assert_eq!(kind, Kind::Walking);
        assert_eq!(press_of(&act), Some((Screen::MainMenu, screen::main_menu::NETWORK, Kind::Walking)));
        let (kind, act) = next(kind, &seen(&[("Login", 5)]), &want);
        assert_eq!((kind, matches!(act, Act::Login)), (Kind::Walking, true));
        assert_eq!(kind_and(next(kind, &seen(&[("RaceSelection", 6)]), &want)), (Kind::ToMainMenu, "back out"));
    }

    #[test]
    fn race_selection_confirms_for_single_player_and_ini() {
        for want in [requesting(Network::SinglePlayer, false), want()] {
            let (kind, act) = next(Kind::Walking, &seen(&[("RaceSelection", 1)]), &want);
            assert_eq!(kind, Kind::Walking);
            assert_eq!(press_of(&act), Some((Screen::RaceSelection, screen::race_selection::OK, Kind::Walking)));
        }
    }

    #[test]
    fn main_menu_takes_the_single_player_entry_when_asked() {
        let (_, act) = next(Kind::Walking, &seen(&[("MainMenu", 1)]), &Want { single: true, ..want() });
        assert_eq!(press_of(&act).map(|press| press.1), Some(screen::main_menu::SINGLE_PLAYER));
    }

    #[test]
    fn a_network_lobby_open_when_the_request_begins_is_left_for_the_screen_before_it() {
        let lan = requesting(Network::Host, false);
        let (kind, act) = next(Kind::Begin, &seen(&[("Chat", 1)]), &lan);
        assert_eq!(kind, Kind::Leaving(1));
        assert_eq!(press_of(&act), Some((Screen::Chat, screen::chat::LEAVE, Kind::Leaving(1))));
        assert_eq!(next(Kind::Begin, &seen(&[("gluPOk", 2), ("Chat", 1)]), &lan).0, Kind::Leaving(1));
        assert_eq!(kind_and(next(Kind::Leaving(1), &seen(&[("GameSel", 2)]), &lan)), (Kind::Listing(2), "game list"));
        let battle = requesting(Network::Host, true);
        assert_eq!(kind_and(next(Kind::Leaving(1), &seen(&[("GameSel", 2)]), &battle)), (Kind::ToMainMenu, "back out"));
        let (kind, act) = next(Kind::Leaving(1), &seen(&[("ID_BATTLENET_CHAT", 2)]), &battle);
        assert_eq!((kind, press_of(&act).map(|press| press.1)), (Kind::Walking, Some(screen::battle_chat::CREATE)));
        assert_eq!(kind_and(next(Kind::Leaving(1), &seen(&[("ID_BATTLENET_CHAT", 2)]), &lan)), (Kind::ToMainMenu, "back out"));
        assert_eq!(kind_and(next(Kind::Begin, &seen(&[("Chat", 1), ("GameSel", 2)]), &lan)), (Kind::Listing(2), "game list"));
        assert_eq!(kind_and(next(Kind::Walking, &seen(&[("Chat", 1)]), &lan)), (Kind::Lobby(1), "lobby"));
    }

    #[test]
    fn screens_of_the_other_kind_of_lobby_are_left_for_the_main_menu() {
        let single = requesting(Network::SinglePlayer, false);
        for name in ["Chat", "GameSel", "ConnSel", "Create", "ID_BATTLENET_CHAT", "JoinMultiBattlenet", "BattlenetToonRegistry"] {
            assert_eq!(kind_and(next(Kind::Walking, &seen(&[(name, 1)]), &single)), (Kind::ToMainMenu, "back out"), "{name}");
        }
        assert_eq!(kind_and(next(Kind::Begin, &with_ok(&[("gluPOk", 2), ("Chat", 1)]), &single)), (Kind::ToMainMenu, "back out"));
        let (kind, act) = next(Kind::ToMainMenu, &seen(&[("MainMenu", 3)]), &Want { single: true, ..requesting(Network::SinglePlayer, false) });
        assert_eq!((kind, press_of(&act).map(|press| press.1)), (Kind::Walking, Some(screen::main_menu::SINGLE_PLAYER)));
        let mut with_boxes = seen(&[("Create", 1)]);
        with_boxes.single_create = true;
        assert_eq!(kind_and(next(Kind::Begin, &with_boxes, &single)), (Kind::Creating(1), "create"));
        assert_eq!(kind_and(next(Kind::Walking, &with_boxes, &requesting(Network::Join, true))), (Kind::ToMainMenu, "back out"));
        assert_eq!(kind_and(next(Kind::Walking, &seen(&[("Create", 1)]), &requesting(Network::Host, false))), (Kind::Creating(1), "create"));
    }

    #[test]
    fn backing_out_stays_until_ended() {
        let (kind, act) = next(Kind::BackingOut, &seen(&[("Chat", 1)]), &requesting(Network::Host, false));
        assert_eq!(kind, Kind::BackingOut);
        assert!(matches!(act, Act::BackOut));
        assert!(matches!(next(Kind::BackingOut, &seen(&[]), &want()).1, Act::BackOut));
    }

    #[test]
    fn battle_phase_ends_on_the_screens_after_it() {
        let want = requesting(Network::Host, true);
        for name in ["ID_BATTLENET_CHAT", "MainMenu", "ConnSel", "Login"] {
            assert_eq!(next(Kind::Battle, &seen(&[(name, 1)]), &want).0, Kind::Walking, "{name}");
        }
        assert_eq!(next(Kind::Battle, &seen(&[("Chat", 1)]), &want).0, Kind::Lobby(1));
        let (kind, act) = next(Kind::Battle, &seen(&[("Create", 1)]), &want);
        assert_eq!(kind, Kind::Battle);
        assert!(matches!(act, Act::Wait));
        assert_eq!(next(Kind::Battle, &seen(&[("Create", 1)]), &Want { errored: true, ..requesting(Network::Host, true) }).0, Kind::Walking);
        assert_eq!(next(Kind::Battle, &seen(&[("Create", 1)]), &self::want()).0, Kind::Creating(1));
    }

    #[test]
    fn battle_host_and_join_start_their_drivers() {
        let host = requesting(Network::Host, true);
        assert!(matches!(next(Kind::Walking, &seen(&[("Create", 1)]), &host).1, Act::Host));
        assert!(matches!(next(Kind::Walking, &seen(&[("Create", 1)]), &Want { host_ready: false, ..requesting(Network::Host, true) }).1, Act::Wait));
        assert!(matches!(next(Kind::Walking, &seen(&[("Create", 1)]), &Want { errored: true, ..requesting(Network::Host, true) }).1, Act::Wait));
        let join = requesting(Network::Join, true);
        assert!(matches!(next(Kind::Walking, &seen(&[("JoinMultiBattlenet", 1)]), &join).1, Act::Join));
        assert!(matches!(next(Kind::Walking, &seen(&[("JoinMultiBattlenet", 1)]), &want()).1, Act::Wait));
        assert!(matches!(next(Kind::Walking, &seen(&[("JoinMultiBattlenet", 1)]), &requesting(Network::Join, false)).1, Act::BackOut));
        let (_, act) = next(Kind::Walking, &seen(&[("BattlenetToonRegistry", 1)]), &join);
        assert_eq!(press_of(&act).map(|press| press.1), Some(screen::battle_toon::OK));
        assert!(matches!(next(Kind::Walking, &seen(&[("BattlenetToonRegistry", 1)]), &want()).1, Act::Wait));
        assert!(matches!(next(Kind::Walking, &seen(&[("BattlenetToonRegistry", 1)]), &requesting(Network::Join, false)).1, Act::BackOut));
        let (_, act) = next(Kind::Walking, &seen(&[("ID_BATTLENET_CHAT", 1)]), &host);
        assert_eq!(press_of(&act).map(|press| press.1), Some(screen::battle_chat::CREATE));
        let (_, act) = next(Kind::Walking, &seen(&[("ID_BATTLENET_CHAT", 1)]), &join);
        assert_eq!(press_of(&act).map(|press| press.1), Some(screen::battle_chat::JOIN));
        assert!(matches!(next(Kind::Walking, &seen(&[("ID_BATTLENET_CHAT", 1)]), &want()).1, Act::Wait));
    }

    #[test]
    fn game_list_is_listed_then_left_by_its_cancel() {
        let want = requesting(Network::Join, false);
        let (kind, act) = next(Kind::Walking, &seen(&[("GameSel", 7)]), &want);
        assert_eq!(kind, Kind::Listing(7));
        assert!(matches!(act, Act::GameList));
        let (kind, act) = next(Kind::Leaving(7), &seen(&[("GameSel", 7)]), &want);
        assert_eq!(kind, Kind::Leaving(7));
        assert_eq!(press_of(&act), Some((Screen::GameSel, screen::game_list::CANCEL, Kind::Leaving(7))));
        assert_eq!(next(Kind::Leaving(7), &seen(&[("GameSel", 8)]), &want).0, Kind::Listing(8));
    }

    #[test]
    fn a_phase_ends_with_its_screen_but_not_with_an_empty_step() {
        assert_eq!(next(Kind::Lobby(5), &seen(&[]), &want()).0, Kind::Lobby(5));
        assert_eq!(next(Kind::Lobby(5), &seen(&[("End", 6)]), &want()).0, Kind::Walking);
        assert_eq!(next(Kind::Creating(5), &seen(&[("Create", 6)]), &want()).0, Kind::Creating(6));
        assert_eq!(next(Kind::Lobby(5), &seen(&[("Chat", 5)]), &want()).0, Kind::Lobby(5));
        assert_eq!(next(Kind::Leaving(5), &seen(&[("MainMenu", 6)]), &want()).0, Kind::Walking);
    }

    #[test]
    fn chat_is_left_by_its_button_when_a_join_is_retried() {
        let (kind, act) = next(Kind::Leaving(3), &seen(&[("Chat", 3)]), &requesting(Network::Join, false));
        assert_eq!(kind, Kind::Leaving(3));
        assert_eq!(press_of(&act), Some((Screen::Chat, screen::chat::LEAVE, Kind::Leaving(3))));
    }

    fn popup_of(act: Act) -> (&'static str, Kind) {
        match act {
            Act::Popup { how, then } => (
                match how {
                    Popup::Rejoin => "rejoin",
                    Popup::Fail => "fail",
                    Popup::Chat => "chat",
                    Popup::Create => "create",
                    Popup::List => "list",
                    Popup::Plain => "plain",
                },
                then,
            ),
            Act::Wait => ("wait", Kind::Begin),
            _ => ("other", Kind::Begin),
        }
    }

    fn with_ok(names: &[(&str, usize)]) -> Seen {
        let mut open = seen(names);
        open.popup_ok = Some(99);
        open
    }

    #[test]
    fn a_popup_without_its_ok_waits() {
        assert_eq!(popup_of(next(Kind::Walking, &seen(&[("gluPOk", 1), ("Chat", 2)]), &want()).1).0, "wait");
    }

    #[test]
    fn join_popups_rejoin_three_times_then_fail() {
        let join = requesting(Network::Join, false);
        assert_eq!(popup_of(next(Kind::Lobby(2), &with_ok(&[("gluPOk", 1), ("Chat", 2)]), &join).1), ("rejoin", Kind::Leaving(2)));
        assert_eq!(popup_of(next(Kind::Listing(2), &with_ok(&[("gluPOk", 1), ("GameSel", 2)]), &join).1), ("rejoin", Kind::Leaving(2)));
        assert_eq!(
            popup_of(next(Kind::Battle, &with_ok(&[("gluPOk", 1), ("JoinMultiBattlenet", 2)]), &requesting(Network::Join, true)).1),
            ("rejoin", Kind::Walking)
        );
        let spent = Want { rejoins_left: 0, ..requesting(Network::Join, false) };
        assert_eq!(popup_of(next(Kind::Lobby(2), &with_ok(&[("gluPOk", 1), ("Chat", 2)]), &spent).1), ("fail", Kind::Lobby(2)));
        assert_eq!(popup_of(next(Kind::Walking, &with_ok(&[("gluPOk", 1), ("Create", 2)]), &join).1).0, "fail");
        assert_eq!(popup_of(next(Kind::Listing(2), &with_ok(&[("BattlenetPopup", 1)]), &join).1), ("rejoin", Kind::Walking));
        assert_eq!(popup_of(next(Kind::Lobby(2), &with_ok(&[("gluPOk", 1), ("Chat", 2)]), &requesting(Network::Host, false)).1).0, "fail");
    }

    #[test]
    fn a_refused_join_is_answered_left_and_tried_again_until_the_rejoins_are_spent() {
        let mut left = 3;
        let mut kind = Kind::Listing(1);
        for round in 0..4 {
            let want = Want { rejoins_left: left, ..requesting(Network::Join, false) };
            let (_, act) = next(kind, &with_ok(&[("gluPOkSplit", 9), ("Chat", 2)]), &want);
            if round == 3 {
                assert_eq!(popup_of(act), ("fail", Kind::Walking));
                break;
            }
            let (how, then) = popup_of(act);
            assert_eq!((how, then), ("rejoin", Kind::Leaving(2)));
            left -= 1;
            let (stays, act) = next(then, &seen(&[("Chat", 2)]), &want);
            assert_eq!(press_of(&act), Some((Screen::Chat, screen::chat::LEAVE, Kind::Leaving(2))));
            let (kind_after, act) = next(stays, &seen(&[("GameSel", 3)]), &want);
            assert_eq!(kind_after, Kind::Listing(3));
            assert!(matches!(act, Act::GameList));
            kind = kind_after;
        }
    }

    #[test]
    fn a_refusal_already_counted_is_answered_again_without_a_rejoin_left() {
        let counted = Want { rejoins_left: 0, refused: true, ..requesting(Network::Join, false) };
        assert_eq!(popup_of(next(Kind::Lobby(2), &with_ok(&[("gluPOk", 1), ("Chat", 2)]), &counted).1), ("rejoin", Kind::Leaving(2)));
    }

    #[test]
    fn ini_popups_recover_by_screen() {
        assert_eq!(popup_of(next(Kind::Walking, &with_ok(&[("gluPOk", 1), ("Chat", 2)]), &want()).1), ("chat", Kind::Lobby(2)));
        let creating = Want { creating: true, ..want() };
        assert_eq!(popup_of(next(Kind::Creating(3), &with_ok(&[("gluPOk", 1), ("Create", 3)]), &creating).1), ("create", Kind::Creating(3)));
        assert_eq!(popup_of(next(Kind::Walking, &with_ok(&[("gluPOk", 1), ("Create", 3)]), &want()).1), ("plain", Kind::Walking));
        assert_eq!(popup_of(next(Kind::Listing(4), &with_ok(&[("gluPOk", 1), ("GameSel", 4)]), &want()).1), ("list", Kind::Leaving(4)));
        assert_eq!(popup_of(next(Kind::Walking, &with_ok(&[("gluPOk", 1), ("MainMenu", 4)]), &want()).1), ("plain", Kind::Walking));
    }

    #[test]
    fn the_delete_confirmation_is_cancelled() {
        for want in [want(), requesting(Network::Join, false)] {
            let (_, act) = next(Kind::Walking, &seen(&[("gluPOkCancel", 2), ("Login", 1)]), &want);
            assert_eq!(press_of(&act), Some((Screen::Confirm, screen::confirm::CANCEL, Kind::Walking)));
        }
    }

    #[test]
    fn delete_and_results_and_briefing() {
        let (_, act) = next(Kind::Walking, &seen(&[("Delete", 1), ("Login", 2)]), &want());
        assert_eq!(press_of(&act).map(|press| press.1), Some(screen::delete::CONFIRM));
        assert!(matches!(act, Act::Press { settle: Settle::Half, .. }));
        let request = requesting(Network::SinglePlayer, false);
        let (_, act) = next(Kind::Walking, &seen(&[("LMission", 1)]), &request);
        assert_eq!(press_of(&act), Some((Screen::Lost, screen::mission::END, Kind::Walking)));
        assert!(matches!(act, Act::Press { settle: Settle::Half, .. }));
        assert!(matches!(next(Kind::Walking, &seen(&[("LMission", 1)]), &want()).1, Act::Wait));
        let (_, act) = next(Kind::Walking, &seen(&[("ReadyT", 1)]), &want());
        assert_eq!(press_of(&act), Some((Screen::Briefing, screen::briefing::PLAY, Kind::Walking)));
        assert!(matches!(act, Act::Press { settle: Settle::Full, .. }));
        assert!(matches!(next(Kind::Walking, &seen(&[("End", 1)]), &want()).1, Act::Wait));
        let (_, act) = next(Kind::Walking, &seen(&[("End", 1)]), &Want { restarts: true, ..want() });
        assert_eq!(press_of(&act).map(|press| press.1), Some(screen::end::RESTART));
    }

    #[test]
    fn create_screen_enters_creating_with_its_address() {
        let (kind, act) = next(Kind::Walking, &seen(&[("Create", 9)]), &want());
        assert_eq!(kind, Kind::Creating(9));
        assert!(matches!(act, Act::Create));
        assert_eq!(next(Kind::Creating(9), &seen(&[("Create", 9)]), &want()).0, Kind::Creating(9));
    }

    #[test]
    fn lan_mode_names_battle_net_or_the_local_network() {
        assert!(names_battle_net("Battle.net") && names_battle_net(" battle.NET\u{ae}"));
        for other in ["Local Area Network (UDP)", "Local Area Network (IPX)", "Direct Cable Connection", "Modem", ""] {
            assert!(!names_battle_net(other), "{other}");
        }
    }

    #[test]
    fn a_connection_waits_for_the_game_to_answer_and_ends_when_the_connection_screen_returns() {
        let want = requesting(Network::Host, true);
        assert_eq!(kind_and(next(Kind::Walking, &seen(&[("ConnSel", 1)]), &want)), (Kind::Walking, "connection"));
        assert_eq!(kind_and(next(Kind::Connecting(1, false), &seen(&[("ConnSel", 1)]), &want)), (Kind::Connecting(1, false), "wait"));
        let signing = seen(&[("ConnSel", 1), ("WebAuthenticationPopup", 2)]);
        assert_eq!(kind_and(next(Kind::Connecting(1, false), &signing, &want)), (Kind::Connecting(1, true), "wait"));
        let working = seen(&[("BattlenetPopup", 3), ("ConnSel", 1)]);
        assert_eq!(kind_and(next(Kind::Connecting(1, false), &working, &want)), (Kind::Connecting(1, true), "wait"));
        assert_eq!(kind_and(next(Kind::Connecting(1, true), &signing, &want)), (Kind::Connecting(1, true), "wait"));
        assert_eq!(kind_and(next(Kind::Connecting(1, true), &seen(&[("ConnSel", 1)]), &want)), (Kind::Connecting(1, true), "connection ended"));
        assert_eq!(next(Kind::Connecting(1, true), &seen(&[("ID_BATTLENET_CHAT", 4)]), &want).0, Kind::Walking);
        assert_eq!(kind_and(next(Kind::Connecting(1, true), &seen(&[("ConnSel", 5)]), &want)), (Kind::Walking, "connection"));
    }

    #[test]
    fn the_screens_the_game_leaves_by_itself_are_waited_for() {
        let want = requesting(Network::Join, true);
        for name in ["TitleDlg", "krLegalWarningScreen", "WebAuthenticationPopup"] {
            assert_eq!(kind_and(next(Kind::Walking, &seen(&[(name, 1), ("MainMenu", 2)]), &want)).1, "wait", "{name}");
        }
        assert_eq!(kind_and(next(Kind::Battle, &seen(&[("IDD_PASSWORD_POPUP", 1), ("JoinMultiBattlenet", 2)]), &want)), (Kind::Battle, "wait"));
    }

    #[test]
    fn a_request_on_a_screen_the_menus_do_not_know_is_stuck() {
        let want = requesting(Network::Host, false);
        assert_eq!(kind_and(next(Kind::Begin, &seen(&[("IDD_HOTKEYS", 1)]), &want)), (Kind::Begin, "stuck"));
        assert_eq!(kind_and(next(Kind::ToMainMenu, &seen(&[("IDD_HOTKEYS", 1)]), &want)), (Kind::ToMainMenu, "stuck"));
        assert_eq!(kind_and(next(Kind::Begin, &seen(&[("IDD_HOTKEYS", 1)]), &self::want())).1, "wait");
        assert_eq!(kind_and(next(Kind::Begin, &seen(&[]), &want)).1, "wait");
        assert_eq!(kind_and(next(Kind::Begin, &seen(&[("krLegalWarningScreen", 1)]), &want)).1, "wait");
        assert!(matches!(next(Kind::Walking, &seen(&[("IDD_HOTKEYS", 1), ("MainMenu", 2)]), &want).1, Act::Press { .. }));
    }

    #[test]
    fn lobby_is_left_when_its_screen_is_replaced_by_one_before_it() {
        assert!(!left(None, &seen(&[("GameSel", 1)])));
        assert!(left(Some(5), &seen(&[("GameSel", 1)])));
        assert!(!left(Some(5), &seen(&[])));
        assert!(!left(Some(5), &seen(&[("Chat", 5), ("GameSel", 1)])));
        assert!(!left(Some(5), &seen(&[("End", 1)])));
        assert!(left(Some(5), &seen(&[("Login", 5)])));
        assert!(!left(Some(5), &seen(&[("Create", 5)])));
        assert!(left(Some(5), &seen(&[("Create", 6)])));
    }
}
