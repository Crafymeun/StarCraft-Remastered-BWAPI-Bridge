//! Battle.net's create and join screens keep their settings in the game's web panels (see [`bwrapi_client::Panel`]). A worker
//! thread talks to them so that the game thread never waits on a socket. A change sent through a panel connection holds
//! only while that connection is open.

use bwrapi_client::json::Value;

mod driver;
pub(crate) use driver::Driver;

const DYNAMIC_TURN_RATE: u32 = u32::MAX;

const INVALID_PASSWORD: &str = "bnet_joinGame_error_invalidPassword";

/// An empty `name` and a `turn_rate` of 0 keep the screen's own.
#[derive(Clone, Debug, Default)]
pub(crate) struct Settings {
    pub name: String,
    pub password: String,
    pub private: bool,
    pub turn_rate: u32,
}

#[derive(Clone, Debug)]
struct Entry {
    id: Value,
    title: String,
    folder: bool,
}

impl Entry {
    fn read(data: &Value) -> Option<Self> {
        let entry = data.get("entry")?;
        Some(Self {
            id: entry.get("id")?.clone(),
            title: entry.get("fileBrowserEntryTitle").and_then(Value::as_str).unwrap_or_default().to_owned(),
            folder: entry.get("isFolder").and_then(Value::as_bool).unwrap_or(false),
        })
    }

    fn names(&self, name: &str) -> bool {
        same_name(&self.title, name)
    }

    fn names_folder(&self, folder: &str) -> bool {
        let title = self.title.trim();
        let bare = title.strip_prefix('[').and_then(|title| title.strip_suffix(']')).unwrap_or(title);
        self.folder && same_name(bare, folder)
    }
}

fn same_name(shown: &str, wanted: &str) -> bool {
    shown.trim().to_lowercase() == wanted.trim().to_lowercase()
}

#[derive(Default)]
struct CreateState {
    recent: Vec<Entry>,
    types: Option<Vec<i64>>,
    selected: Option<Entry>,
    game_type: Option<i64>,
    name: Option<String>,
    password: Option<String>,
    public: Option<bool>,
    /// Turn rate ids the screen takes, with the rate as it shows it: a number, or the dynamic rate's name (id -1) in the game's language.
    turn_rates: Vec<(Value, String)>,
    turn_rate: Option<String>,
}

impl CreateState {
    fn take(&mut self, endpoint: &str, data: &Value) {
        let text = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_owned);
        match endpoint {
            "OnFileBrowserContentChanging" => self.recent.clear(),
            "OnRecentFilesContentAdded" => self.recent.extend(Entry::read(data)),
            "OnFileBrowserSelectionChanged" => self.selected = Entry::read(data),
            "OnGameTypeChanged" => self.game_type = data.get("id").and_then(Value::as_i64),
            "OnGameNameChanged" => self.name = text("gameName"),
            "OnPasswordChanged" => self.password = text("password"),
            "OnPrivacyChanged" => self.public = data.get("public").and_then(Value::as_bool),
            "OnTurnRateChanged" => self.turn_rate = text("turnRate"),
            "PopulateTurnRates" => {
                let rates = data.get("turnRates").map(Value::as_array).unwrap_or_default();
                self.turn_rates = rates.iter().filter_map(|rate| Some((rate.get("id")?.clone(), rate.get("rate")?.as_str()?.to_owned()))).collect();
            }
            "PopulateGameTypes" => {
                let types = data.get("gameTypes").map(Value::as_array).unwrap_or_default();
                self.types = Some(types.iter().filter_map(|kind| kind.get("id").and_then(Value::as_i64)).collect());
            }
            _ => {}
        }
    }
}

#[derive(Default)]
struct Listing {
    location: String,
    entries: Vec<Entry>,
    started: bool,
    complete: bool,
}

impl Listing {
    /// Activating a folder is answered by an end before its listing begins; only an end after a beginning ends a listing.
    fn take(&mut self, endpoint: &str, data: &Value) -> bool {
        match endpoint {
            "OnFileBrowserContentChanging" => {
                *self = Self::default();
                self.location = data.get("locationTitle").and_then(Value::as_str).unwrap_or_default().to_owned();
                self.started = true;
            }
            "OnFileBrowserContentAdded" => self.entries.extend(Entry::read(data)),
            "OnFileBrowserContentChanged" => self.complete = self.started,
            _ => {}
        }
        self.complete
    }
}

impl Settings {
    fn changes(&self, state: &CreateState) -> Result<Vec<(&'static str, Value)>, String> {
        let mut changes = Vec::new();
        if !self.name.is_empty() && state.name.as_deref() != Some(self.name.as_str()) {
            changes.push(("OnGameNameChanged", Value::object([("name", Value::string(&self.name))])));
        }
        if state.public != Some(!self.private) {
            let visibility = if self.private { "private" } else { "public" };
            changes.push(("OnGameVisibilityChanged", Value::object([("visibility", Value::string(visibility))])));
        }
        if state.password.as_deref().unwrap_or_default() != self.password {
            changes.push(("OnPasswordChanged", Value::object([("password", Value::string(&self.password))])));
        }
        if self.turn_rate != 0 {
            let offered = state.turn_rates.iter().find(|(id, rate)| match self.turn_rate {
                DYNAMIC_TURN_RATE => id.as_i64() == Some(-1),
                wanted => rate.trim().parse::<u32>() == Ok(wanted),
            });
            let Some((id, rate)) = offered else {
                let rates: Vec<&str> = state.turn_rates.iter().map(|(_, rate)| rate.as_str()).collect();
                return Err(format!("the create screen does not offer turn rate {} (it offers {})", self.turn_rate, rates.join(", ")));
            };
            if state.turn_rate.as_deref() != Some(rate.as_str()) {
                changes.push(("OnTurnRateChanged", Value::object([("turnRate", id.clone())])));
            }
        }
        Ok(changes)
    }
}

#[derive(Default)]
struct GameList {
    games: Vec<(Value, String)>,
}

impl GameList {
    fn take(&mut self, endpoint: &str, data: &Value) {
        let game = |info: Option<&Value>| info.and_then(|info| Some((info.get("gameID")?.clone(), info.get("gameName")?.as_str()?.to_owned())));
        match endpoint {
            "GameListInsert" => self.games.extend(game(data.get("GameInfo"))),
            "GameListUpdate" => {
                let previous = game(data.get("PrevGameInfo")).map(|(id, _)| id);
                if let Some((id, name)) = game(data.get("CurrGameInfo")) {
                    let key = previous.unwrap_or_else(|| id.clone());
                    match self.games.iter_mut().find(|(listed, _)| *listed == key) {
                        Some(listed) => *listed = (id, name),
                        None => self.games.push((id, name)),
                    }
                }
            }
            "GameListDelete" => {
                if let Some(id) = data.get("GameInfo").and_then(|info| info.get("gameID")) {
                    self.games.retain(|(listed, _)| listed != id);
                }
            }
            _ => {}
        }
    }

    fn pick(&self, game: &str) -> Option<Value> {
        let mut games = self.games.iter();
        let found = if game.is_empty() { games.next() } else { games.find(|(_, name)| same_name(name, game)) };
        found.map(|(id, _)| id.clone())
    }
}

fn deletes(endpoint: &str, data: &Value, id: &Value) -> bool {
    endpoint == "GameListDelete" && data.get("GameInfo").and_then(|info| info.get("gameID")) == Some(id)
}

fn string_text(data: &Value, id: &str) -> Option<String> {
    let strings = data.get("strings")?.as_array();
    let entry = strings.iter().find(|entry| entry.get("id").and_then(Value::as_str) == Some(id))?;
    entry.get("value")?.as_str().map(str::to_owned)
}

pub(crate) fn is_refusal(message: &str, refusal: Option<&str>) -> bool {
    refusal.is_some_and(|text| !text.trim().is_empty() && message.trim() == text.trim())
}

fn password_reply(password: &str) -> (&'static str, Value, Option<&'static str>) {
    if password.is_empty() {
        ("Exit", Value::Object(Vec::new()), Some("the game needs a password"))
    } else {
        ("ConfirmPassword", Value::object([("password", Value::string(password))]), None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Value {
        Value::parse(text).unwrap()
    }

    #[test]
    fn the_game_list_follows_inserts_updates_and_deletes() {
        let mut list = GameList::default();
        list.take("GameListInsert", &parse(r#"{"GameInfo":{"gameID":11,"gameName":"first","mapName":"a"}}"#));
        list.take("GameListInsert", &parse(r#"{"GameInfo":{"gameID":12,"gameName":"Bwrapi Test"}}"#));
        assert_eq!(list.pick(""), Some(Value::number(11)));
        assert_eq!(list.pick(" bwrapi test"), Some(Value::number(12)));
        list.take(
            "GameListUpdate",
            &parse(r#"{"PrevGameInfo":{"gameID":12,"gameName":"Bwrapi Test"},"CurrGameInfo":{"gameID":12,"gameName":"renamed"}}"#),
        );
        assert_eq!(list.pick("bwrapi test"), None);
        list.take("GameListDelete", &parse(r#"{"GameInfo":{"gameID":11,"gameName":"first"}}"#));
        assert_eq!(list.pick(""), Some(Value::number(12)));
    }

    #[test]
    fn a_join_ends_when_its_game_is_deleted_from_the_list() {
        let id = Value::number(12);
        let gone = parse(r#"{"GameInfo":{"gameID":12,"gameName":"x"}}"#);
        assert!(deletes("GameListDelete", &gone, &id));
        assert!(!deletes("GameListInsert", &gone, &id));
        assert!(!deletes("GameListDelete", &parse(r#"{"GameInfo":{"gameID":13}}"#), &id));
    }

    #[test]
    fn the_password_screen_is_confirmed_with_the_password_or_left() {
        let (reply, data, failure) = password_reply("secret");
        assert_eq!((reply, data.to_text().as_str(), failure), ("ConfirmPassword", r#"{"password":"secret"}"#, None));
        let (reply, _, failure) = password_reply("");
        assert_eq!((reply, failure), ("Exit", Some("the game needs a password")));
    }

    #[test]
    fn a_strings_response_gives_the_text_by_id() {
        let id = INVALID_PASSWORD;
        assert_eq!(
            string_text(&parse(&format!(r#"{{"strings":[{{"id":"{id}","value":"Invalid password."}}]}}"#)), id).as_deref(),
            Some("Invalid password.")
        );
        assert_eq!(string_text(&parse(r#"{"strings":[]}"#), id), None);
        assert!(is_refusal(" Invalid password.\n", Some("Invalid password.")));
        assert!(!is_refusal("Game full.", Some("Invalid password.")));
        assert!(!is_refusal("", Some("")) && !is_refusal("x", None));
    }

    #[test]
    fn listings_and_entries_read_as_the_browser_sends_them() {
        let mut listing = Listing::default();
        assert!(!listing.take("OnFileBrowserContentChanged", &parse("{}")));
        assert!(!listing.take("OnFileBrowserContentChanging", &parse(r#"{"locationTitle":"Maps"}"#)));
        listing.take("OnFileBrowserContentAdded", &parse(r#"{"entry":{"id":3,"fileBrowserEntryTitle":"[Ladder]","isFolder":true}}"#));
        listing.take("OnFileBrowserContentAdded", &parse(r#"{"entry":{"id":4,"fileBrowserEntryTitle":" (2)Destination.scx","isFolder":false}}"#));
        assert!(listing.take("OnFileBrowserContentChanged", &parse(r#"{"selectedId":4}"#)));
        assert_eq!(listing.location, "Maps");
        assert_eq!((listing.entries[0].id.as_i64(), listing.entries[1].id.as_i64()), (Some(3), Some(4)));
        assert!(listing.entries[0].names_folder("ladder"));
        assert!(!listing.entries[1].names_folder("(2)Destination.scx"));
        assert!(listing.entries[1].names("(2)destination.SCX"));
    }

    #[test]
    fn the_create_state_keeps_recent_maps_and_game_types() {
        let mut state = CreateState::default();
        state.take("OnRecentFilesContentAdded", &parse(r#"{"entry":{"id":9,"fileBrowserEntryTitle":"old.scx"}}"#));
        state.take("OnFileBrowserContentChanging", &parse("{}"));
        state.take("OnRecentFilesContentAdded", &parse(r#"{"entry":{"id":7,"fileBrowserEntryTitle":" new.scm","isMap":true}}"#));
        state.take("PopulateGameTypes", &parse(r#"{"gameTypes":[{"id":2,"name":"Melee"},{"id":10}]}"#));
        assert_eq!(state.recent.len(), 1);
        assert!(state.recent[0].names("new.scm"));
        assert_eq!(state.types, Some(vec![2, 10]));
    }

    #[test]
    fn the_create_state_reads_the_turn_rates_as_the_screen_names_them() {
        let mut state = CreateState::default();
        state.take("PopulateTurnRates", &parse(r#"{"turnRates":[{"id":-1,"rate":"Dynamic"},{"id":0,"rate":"8"},{"id":6,"rate":"24"}]}"#));
        state.take("OnTurnRateChanged", &parse(r#"{"turnRate":"24"}"#));
        state.take("OnPrivacyChanged", &parse(r#"{"public":false}"#));
        state.take("OnGameNameChanged", &parse(r#"{"gameName":"bwrapi"}"#));
        let rates: Vec<(Option<i64>, &str)> = state.turn_rates.iter().map(|(id, rate)| (id.as_i64(), rate.as_str())).collect();
        assert_eq!(rates, [(Some(-1), "Dynamic"), (Some(0), "8"), (Some(6), "24")]);
        assert_eq!((state.turn_rate.as_deref(), state.public, state.name.as_deref()), (Some("24"), Some(false), Some("bwrapi")));
    }

    #[test]
    fn only_the_settings_the_screen_does_not_show_are_sent() {
        let mut state = CreateState::default();
        state.take("PopulateTurnRates", &parse(r#"{"turnRates":[{"id":-1,"rate":"Dynamic"},{"id":4,"rate":"16"},{"id":6,"rate":"24"}]}"#));
        state.take("OnTurnRateChanged", &parse(r#"{"turnRate":"24"}"#));
        state.take("OnGameNameChanged", &parse(r#"{"gameName":"lobby"}"#));
        state.take("OnPrivacyChanged", &parse(r#"{"public":true}"#));
        let sent = |settings: Settings| -> Vec<String> {
            settings.changes(&state).unwrap().iter().map(|(endpoint, data)| format!("{endpoint} {}", data.to_text())).collect()
        };
        assert!(sent(Settings::default()).is_empty());
        assert!(sent(Settings { name: "lobby".to_owned(), turn_rate: 24, ..Settings::default() }).is_empty());
        let all = Settings { name: "bwrapi".to_owned(), password: "k".to_owned(), private: true, turn_rate: DYNAMIC_TURN_RATE };
        assert_eq!(sent(all).len(), 4);
        assert_eq!(sent(Settings { turn_rate: 16, ..Settings::default() }), [r#"OnTurnRateChanged {"turnRate":4}"#]);
        assert!(Settings { turn_rate: 15, ..Settings::default() }.changes(&state).unwrap_err().contains("Dynamic, 16, 24"));
    }

    #[test]
    fn privacy_follows_the_password() {
        let mut state = CreateState::default();
        state.take("OnPrivacyChanged", &parse(r#"{"public":false}"#));
        state.take("OnPasswordChanged", &parse(r#"{"password":"old"}"#));
        let public = Settings::default().changes(&state).unwrap();
        let sent: Vec<String> = public.iter().map(|(endpoint, data)| format!("{endpoint} {}", data.to_text())).collect();
        assert_eq!(sent, [r#"OnGameVisibilityChanged {"visibility":"public"}"#, r#"OnPasswordChanged {"password":""}"#]);
    }
}
