use super::outcome;

macro_rules! refusals {
    ($($name:ident $state:ident $text:literal,)*) => {
        /// Why a command did not run: the result state it ends in and a sentence that tells the caller what to change.
        /// The numbers stay inside one build; the ABI hands out the sentence.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u16)]
        pub enum Refusal {
            $($name,)*
        }

        impl Refusal {
            pub const ALL: &'static [Refusal] = &[$(Refusal::$name,)*];

            pub const fn text(self) -> &'static str {
                match self {
                    $(Refusal::$name => $text,)*
                }
            }

            pub const fn state(self) -> u32 {
                match self {
                    $(Refusal::$name => outcome::$state,)*
                }
            }

            pub fn from_number(number: u32) -> Option<Self> {
                Self::ALL.get(number as usize).copied()
            }
        }
    };
}

refusals! {
    UnknownKind FAILED "kind is not a BWR_COMMAND_ value",
    NoActors FAILED "the order has no acting unit: name units, or have some selected",
    OneActor FAILED "this kind takes exactly one acting unit",
    NotUnitId FAILED "a unit id is not one of the ids a frame hands out",
    NeedsTarget FAILED "this kind needs a target unit",
    XRange FAILED "x must be 0 to 65535",
    YRange FAILED "y must be 0 to 65535",
    TileXRange FAILED "the build tile x must be -32768 to 32767",
    TileYRange FAILED "the build tile y must be -32768 to 32767",
    TypeRange16 FAILED "type_id must be 0 to 65535",
    TypeRange8 FAILED "type_id must be 0 to 255",
    SlotRange FAILED "slot must be 0 to 255",
    SelectionSize FAILED "a selection kind names 1 to 12 units",
    GroupUnits FAILED "a group kind acts on the selection and names no units",
    GroupRange FAILED "the group must be 0 to 17",
    DatTable FAILED "type_id must be the bit number of a BWR_SOURCE_DAT_ source",
    DatColumn FAILED "the DAT table has no column of that number",
    DatRow FAILED "the DAT row must not be negative",
    DatValue FAILED "the value does not fit the width of the DAT column",
    NeedsText FAILED "this kind needs text",
    TextLength FAILED "the text is too long or holds a NUL",
    ChatText FAILED "a chat line must be UTF-8 and type_id 0 or 1",
    FrameSkip FAILED "the frame skip must be at least 1",
    AlliesValue FAILED "SET_ALLIES takes a player id 0 to 11 and an alliance value 0 to 3",
    VisionValue FAILED "SET_VISION takes a player id 0 to 11 and 0 or 1",
    RevealValue FAILED "SET_REVEAL_ALL takes 0 or 1",
    GuiValue FAILED "SET_GUI takes 0 or 1",
    VolumeValue FAILED "the volume must be 0 to 100",
    SeekValue FAILED "the frame to seek to must not be negative",
    ExploredValue FAILED "SET_EXPLORED takes a player id 0 to 11 in slot, 0 or 1 in type_id, and a region of 0 or more",
    ColorValue FAILED "SET_PLAYER_COLOR takes a player id 0 to 11 and a color byte 0 to 255",
    LatencyValue FAILED "SET_LATENCY takes a latency 0 to 2 and silent 0 or 1",
    TurnRateValue FAILED "SET_TURN_RATE takes a turn rate 1 to 24",
    NetDepthValue FAILED "SET_NET_DEPTH takes a depth 1 to 15, or 0 to give the depth back to the relay and the game",
    ApmValue FAILED "SET_HUD_APM takes a non-negative APM no larger than 1000000",
    NoFogSpriteUnits FAILED "ADD_FOG_SPRITES names the units to leave a fog sprite of",
    CheatValue FAILED "USE_CHEAT takes one BWR_CHEAT_ value",
    NoTargetTech FAILED "USE_TECH takes a tech without a target: Stim Packs, Tank Siege Mode, a cloak or Burrowing",
    TechShape FAILED "the tech does not take that kind of target",
    NoCargoSpace FAILED "LOAD needs a Bunker or a transport as the acting unit or the target",
    UnknownUnitType FAILED "the unit type is not one the game knows",
    UnitPosition FAILED "the acting unit stands where the game's order cannot name its place",
    TargetPosition FAILED "the target unit stands where the game's order cannot name its place",
    InReplay FAILED "unit commands do not run in a replay",
    NoLocalPlayer FAILED "the game names no local player, as in a replay or for an observer",
    SelectionFull FAILED "the selection would hold more than 12 units",
    SelectionNotMade FAILED "the game's input does not make that selection: two or more units must be the local player's, able to share a selection, and none hidden",
    NetworkRestart FAILED "a network match cannot restart",
    NetworkCheat FAILED "cheats run only in a single player match",
    NotNetworkMatch FAILED "SET_LATENCY and SET_TURN_RATE change a network match, and this game is not one",
    NotRelayMatch FAILED "SET_NET_DEPTH sets the depth of a match whose turns go through the relay, and this game plays none",
    ReplayAlliance FAILED "alliances and shared vision do not change in a replay",
    SelfAlliance FAILED "the local player has no alliance or shared vision with itself",
    NoExploredBit FAILED "a player in slot 8 or more has no explored tiles",
    NoVisionBit FAILED "a player in slot 8 or more has no replay vision to show",
    NoFogSpriteRecord FAILED "the game has no free fog sprite, sprite or image record left",
    RevealOutsideReplay FAILED "SET_REVEAL_ALL runs only in a replay or for a player watching from an observer slot",
    NoSuchSound FAILED "no sound effect has that id",
    SoundNotStarted FAILED "the game started no sound: sound is off, or the same effect started a moment ago",
    SeekOutsideReplay FAILED "SEEK_REPLAY runs only in a replay",
    SeekPaused FAILED "the game is paused by a PAUSE command, and the game's timeline does nothing then",
    ReplaySeeking FAILED "the replay plays ahead to the frame a seek named, and the game takes no pause until it gets there",
    MapPath FAILED "the map file cannot be opened",
    DatCell FAILED "the game's DAT data has no such row, or keeps the column at another width",
    OtherMatch UNAVAILABLE "no match ran at the frame boundary, or not the match of the frame the command was submitted against",
    LaneFull UNAVAILABLE "the command lane stayed full: the game thread did not take the commands in time",
    NoUnitTable UNAVAILABLE "the game gave no unit table just now",
    NoTargetId UNAVAILABLE "the game gave no id for the target unit",
    NoPlayerTable UNAVAILABLE "the game gave no player table just now",
    NoAllianceState UNAVAILABLE "the game gave no alliance or vision state just now",
    NoMatchData UNAVAILABLE "the game gave no match data just now",
    NoMapTiles UNAVAILABLE "the game gave no map size or tiles just now",
    NoDatData UNAVAILABLE "the game's DAT data cannot be read",
    NoSoundTable UNAVAILABLE "the game gave no sound table",
    NoScreenBounds UNAVAILABLE "the game gave no screen bounds just now",
    NoChat UNAVAILABLE "the game gave no chat just now",
    UnitGone NOT_EXECUTED "a named unit is no longer the unit of the frame the command was submitted against",
    TargetGone NOT_EXECUTED "the target unit is no longer the unit of the frame the command was submitted against",
    NoSuchPlayer NOT_EXECUTED "no player has that id",
}
