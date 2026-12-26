use bwrapi_engine::command::{is_game_command, names_units, takes_text, UnitCommand};

constants! {
    /// `BwrCommand.flags` bits.
    /// - `QUEUED`: Adds the order after the unit's queued orders; only the kinds
    ///   marked "Queues" read it, the others ignore it.
    /// - `KEEP_SELECTION`: Does not select the named acting units first; only
    ///   `UNLOAD` reads it, whose packet names the passenger it needs, the others
    ///   ignore it. A command that names no units selects nothing anyway.
    /// - `AS_GROUP`: Gives the order as to a group of units the way BWAPI's command
    ///   optimizer does. An order is picked from the first named unit's type or
    ///   position (`STOP` of a Reaver or Carrier, `ATTACK_POSITION` of an Infested
    ///   Terran, `LIFT`); with this flag it is the order for no particular unit.
    ///   `ATTACK_UNIT`, `LOAD`, `TRAIN`, `UNLOAD_ALL`, `CANCEL_MORPH` and
    ///   `USE_TECH` still pick theirs from the first unit, and the "one unit" kinds,
    ///   which the optimizer gives one unit at a time, ignore the flag.
    pub const COMMAND_FLAGS: [(&str, u32); 3] = [("QUEUED", 1), ("KEEP_SELECTION", 2), ("AS_GROUP", 4)];
}

constants! {
    /// `BwrCommand.kind` values of the unit commands: the orders (`MOVE` to `PLACE_COP`, numbered as this ABI lists
    /// them from 1, not in BWAPI's UnitCommandTypes order), then the selection and group kinds; 0 is no kind, so a
    /// command left all 0 is refused. Each names the fields it
    /// reads besides `units`; x/y are map pixels (0..65535) unless they say build tiles, and a field a kind does not
    /// name is ignored. "Queues" marks the kinds that read `BWR_COMMAND_FLAG_QUEUED`, "one unit" the kinds that take
    /// exactly one acting unit: the game takes a build, research or upgrade from a selection of one unit, and an
    /// addon, landing or beacon placement is made from that unit's own type and position.
    ///
    /// An order takes 1..24 acting unit ids, which it selects before it gives the order, 12 at a time; the game sends
    /// only the change of the selection, so orders in a row to the same units send one selection. The screen
    /// selection stays as it is, and an order the player then gives through the game's interface still goes to it: the
    /// game is sent the screen selection again before that order.
    ///
    /// With no units (`unit_count` 0) an order goes to the units the local player has selected, as an order the
    /// player gives with the keyboard or a click, and sends the order packet alone: the units are the selection the
    /// game's interface last sent, a `SELECT` or `GROUP_SELECT` before it in the same frame included, and the kind's
    /// other rules apply to them as to named ones.
    ///
    /// The selection and group kinds are the local player's own clicks and group keys, run through the functions of
    /// the game's interface that the input runs, and send the packets that input sends, which the replay records: the
    /// selection packet, or the packet that adds or removes units when only that changed, nothing for the selection
    /// that was sent already, and one hotkey packet for a group kind. The screen selection changes in the frame the
    /// command runs; the player's selection (`PlayerSelections`) and the groups (`Groups`) change the frame after,
    /// when the game runs the packet, so a `GROUP_SELECT` in the frame of a `GROUP_SET` shows the group as it was.
    ///
    /// Like the player's input, they make a selection of two or more units only of the local player's units the game
    /// lets share a selection (not buildings, for example); a selection of one unit may hold any unit that is not
    /// hidden. A command that would make another selection ends `FAILED` and changes nothing.
    ///
    /// In a replay and for a player watching from an observer slot (`BWR_FRAME_FLAG_OBSERVER`), `SELECT`, `SELECT_ADD` and
    /// `SELECT_REMOVE` are the viewer's clicks: they take any player's units, two or more of them when the game lets
    /// each share a selection, and run the interface function the game's own clicks run there, which changes the
    /// screen selection (`BWR_SOURCE_SELECTION`). The group kinds end `FAILED` there, and every kind when no local
    /// player is named otherwise.
    ///
    /// Group N is number key N, for groups 0..9; the game keeps groups 10..17 itself, of earlier selections.
    /// `BWR_SOURCE_GROUPS` reads them all.
    /// - `MOVE`: x, y. Queues.
    /// - `SMART_TARGET_UNIT`: target; a right click on it. Queues.
    /// - `ATTACK_UNIT`: target. Queues.
    /// - `ATTACK_POSITION`: x, y. Queues.
    /// - `SET_RALLY_POSITION`: x, y.
    /// - `BUILD`: type_id (building unit type); x, y the top-left build tile.
    ///   One unit.
    /// - `BUILD_ADDON`: type_id (addon unit type). One unit.
    /// - `TRAIN`: type_id (unit type).
    /// - `RESEARCH`: type_id (tech type). One unit.
    /// - `UPGRADE`: type_id (upgrade type). One unit.
    /// - `LIFT`: No fields.
    /// - `LAND`: x, y the top-left build tile. One unit.
    /// - `STOP`: No fields. Queues.
    /// - `HOLD_POSITION`: No fields. Queues.
    /// - `MORPH`: type_id (unit type).
    /// - `SET_RALLY_UNIT`: target.
    /// - `PATROL`: x, y. Queues.
    /// - `FOLLOW`: target. Queues.
    /// - `GATHER`: target, a mineral field or gas building. Queues.
    /// - `RETURN_CARGO`: No fields. Queues.
    /// - `REPAIR`: target. Queues.
    /// - `BURROW`: No fields.
    /// - `UNBURROW`: No fields.
    /// - `CLOAK`: No fields.
    /// - `DECLOAK`: No fields.
    /// - `SIEGE`: No fields.
    /// - `UNSIEGE`: No fields.
    /// - `LOAD`: target, the transport or Bunker to enter or the unit to take
    ///   in. Queues.
    /// - `UNLOAD`: target, the passenger.
    /// - `UNLOAD_ALL`: No fields. Queues.
    /// - `UNLOAD_ALL_POSITION`: x, y. Queues.
    /// - `RIGHT_CLICK_POSITION`: x, y. Queues.
    /// - `HALT_CONSTRUCTION`: No fields.
    /// - `CANCEL_CONSTRUCTION`: No fields.
    /// - `CANCEL_ADDON`: No fields.
    /// - `CANCEL_TRAIN`: Cancels the last unit of the training queue.
    /// - `CANCEL_TRAIN_SLOT`: slot, the byte of the game's cancel-train order, 0 to 255: the training queue slot from 0, and 254 the last unit of the queue.
    /// - `CANCEL_MORPH`: No fields.
    /// - `CANCEL_RESEARCH`: No fields.
    /// - `CANCEL_UPGRADE`: No fields.
    /// - `USE_TECH`: type_id, a tech without a target: 0 Stim Packs, 5 Tank
    ///   Siege Mode, 9 Personnel Cloaking, 10 Cloaking Field, 11 Burrowing.
    /// - `USE_TECH_POSITION`: type_id (tech type), x, y.
    /// - `USE_TECH_UNIT`: type_id (tech type), target. Archon Warp (23) and
    ///   Dark Archon Meld (28) may leave target 0 to merge the acting units.
    /// - `PLACE_COP`: x, y the top-left build tile. One unit.
    /// - `SELECT`: `units` (1..12) become the local player's selection, as a
    ///   click or a selection box makes it.
    /// - `SELECT_ADD`: Adds `units` (1..12) to the selection, as a shift
    ///   click does. Ends `FAILED` without a change when the selection would
    ///   hold more than 12 units.
    /// - `SELECT_REMOVE`: Takes `units` (1..12) out of the selection, as a
    ///   shift click on a selected unit does; a unit that is not selected is
    ///   passed over, and a command that removes nothing sends nothing.
    /// - `GROUP_SET`: slot, the group 0..17; the selection becomes the group, as
    ///   control and a number key make it. Names no units.
    /// - `GROUP_ADD`: slot, the group 0..17; adds the selection to the group, as
    ///   shift and a number key do. Names no units.
    /// - `GROUP_SELECT`: slot, the group 0..17; selects the group's units the local
    ///   player still owns, as its number key does. Names no units. A recall of
    ///   the same group less than 500 ms after the last also centers the screen on
    ///   it, as a double press does.
    pub const COMMAND_KINDS: [(&str, u32); 50] = {
        use bwrapi_engine::command::command_kind::*;
        [
            ("MOVE", MOVE), ("SMART_TARGET_UNIT", SMART_TARGET_UNIT), ("ATTACK_UNIT", ATTACK_UNIT),
            ("ATTACK_POSITION", ATTACK_POSITION), ("SET_RALLY_POSITION", SET_RALLY_POSITION), ("BUILD", BUILD),
            ("BUILD_ADDON", BUILD_ADDON), ("TRAIN", TRAIN), ("RESEARCH", RESEARCH), ("UPGRADE", UPGRADE),
            ("LIFT", LIFT), ("LAND", LAND), ("STOP", STOP), ("HOLD_POSITION", HOLD_POSITION), ("MORPH", MORPH),
            ("SET_RALLY_UNIT", SET_RALLY_UNIT), ("PATROL", PATROL), ("FOLLOW", FOLLOW), ("GATHER", GATHER),
            ("RETURN_CARGO", RETURN_CARGO), ("REPAIR", REPAIR), ("BURROW", BURROW), ("UNBURROW", UNBURROW),
            ("CLOAK", CLOAK), ("DECLOAK", DECLOAK), ("SIEGE", SIEGE), ("UNSIEGE", UNSIEGE), ("LOAD", LOAD),
            ("UNLOAD", UNLOAD), ("UNLOAD_ALL", UNLOAD_ALL), ("UNLOAD_ALL_POSITION", UNLOAD_ALL_POSITION),
            ("RIGHT_CLICK_POSITION", RIGHT_CLICK_POSITION), ("HALT_CONSTRUCTION", HALT_CONSTRUCTION),
            ("CANCEL_CONSTRUCTION", CANCEL_CONSTRUCTION), ("CANCEL_ADDON", CANCEL_ADDON),
            ("CANCEL_TRAIN", CANCEL_TRAIN), ("CANCEL_TRAIN_SLOT", CANCEL_TRAIN_SLOT),
            ("CANCEL_MORPH", CANCEL_MORPH), ("CANCEL_RESEARCH", CANCEL_RESEARCH),
            ("CANCEL_UPGRADE", CANCEL_UPGRADE), ("USE_TECH", USE_TECH), ("USE_TECH_POSITION", USE_TECH_POSITION),
            ("USE_TECH_UNIT", USE_TECH_UNIT), ("PLACE_COP", PLACE_COP), ("SELECT", SELECT),
            ("SELECT_ADD", SELECT_ADD), ("SELECT_REMOVE", SELECT_REMOVE), ("GROUP_SET", GROUP_SET),
            ("GROUP_ADD", GROUP_ADD), ("GROUP_SELECT", GROUP_SELECT),
        ]
    };
}

constants! {
    /// Kinds of the commands to the game itself, after the unit kinds. Only
    /// `ADD_FOG_SPRITES` reads `units` and `unit_count`; the others ignore them.
    /// `target` is ignored, and so is `text`
    /// except in `PRINT_TEXT`, `SEND_TEXT` and `SET_MAP`, where it is UTF-8 without
    /// a NUL: a line of any length, which the game's print and chat functions take
    /// (a line may be empty), or a map file name that fits the game's 260-byte path
    /// field.
    /// - `PAUSE`: Pauses the game. `Game.paused` is 1 from then on. Ends `FAILED` in a replay that plays ahead to the
    ///   frame a `SEEK_REPLAY` named, as the game takes no pause there until it gets to that frame.
    /// - `RESUME`: Resumes a paused game: `Game.paused` is 0 from then on, whether a replay was stopped by its pause
    ///   button, by `PAUSE` or by reaching its end. A replay that had reached its end starts again from its first
    ///   frame, running, as its pause button does there.
    /// - `RESTART`: Restarts the match. Not in a network match. In a replay it plays the replay again from its first
    ///   frame, as `SEEK_REPLAY` to frame 0 does, and ends `FAILED` where that does.
    /// - `LEAVE`: Leaves the match as the game's own quit does: a single player
    ///   match returns to the menus, and a network match ends at its results
    ///   screen, so that the game leaves the network. It runs after the other
    ///   commands of its frame boundary.
    /// - `SET_SPEED`: x, the frame delay in ms for every game speed; negative
    ///   restores the game's own delays. y is not used. The delays stay for the
    ///   next matches until set again.
    /// - `SET_FRAME_SKIP`: x, logical frames per screen update, at least 1.
    /// - `PRINT_TEXT`: text, a line shown in the game's message area.
    /// - `SEND_TEXT`: text, a chat line from the local player; type_id 1 sends
    ///   it to allies only, 0 to everyone. A line starting with `/` is a chat
    ///   command, which the game's chat runs as it does a typed one, in any match;
    ///   it is not sent as chat.
    /// - `SET_SCREEN_POSITION`: x, y, the map pixels of the screen's top-left
    ///   corner. Each is taken into 0 to `BwrViewport.screen_max_x` or
    ///   `screen_max_y`, then down to a multiple of 8.
    /// - `SET_ALLIES`: x, a player id 0..11; y, the alliance value the local
    ///   player gets toward it: 0 not allied, 1 allied, 2 allied victory, 3 sent
    ///   as is (the game does not take it); the values toward other players stay.
    ///   Matches only, never the local player.
    /// - `SET_VISION`: x, a player id 0..11; y, 1 shares the local player's
    ///   vision with it, 0 stops. In a replay and for a player watching from an
    ///   observer slot it shows or hides that player's vision on the screen
    ///   instead, as the game's toggle of one player does (it also ends
    ///   `SET_REVEAL_ALL`); `Game.viewed_players` reads the result. A
    ///   player in slot 8 or more has no vision to show there.
    /// - `PING_MINIMAP`: x, y, the map pixels of the ping.
    /// - `SET_REVEAL_ALL`: x, 1 reveals the whole map of a replay or of a player
    ///   watching from an observer slot, 0 restores its vision. Other matches
    ///   refuse it.
    /// - `SET_MAP`: text, the map file the next restart loads. Also runs outside a
    ///   match.
    /// - `SET_GUI`: x, 0 stops the game's screen updates, 1 lets them run again.
    /// - `USE_CHEAT`: x, one `BWR_CHEAT_*` value, toggled as typing its line in
    ///   the game's chat toggles it: a held cheat is dropped, another is held, and
    ///   a cheat that acts once (`SHOW_ME_THE_MONEY`, `SOMETHING_FOR_NOTHING`,
    ///   `WHATS_MINE_IS_MINE`, `BREATHE_DEEP`) acts and is not held. The game holds
    ///   the set, which `Game.cheat_flags` reads; the cheats of one frame boundary
    ///   toggle one after another. A restart or a new match drops the held cheats
    ///   but `OPHELIA` and `NOGLUES`, which the game keeps until its process ends.
    ///   Single player matches only.
    /// - `SET_LOCAL_ORDERS`: x, 0 keeps the orders the local player gives through
    ///   the game's interface from being sent until the match ends, 1 lets them
    ///   through. Either way, until the match ends, the interface's selections
    ///   change the screen selection but send no packet, and each order that
    ///   passes goes after the whole screen selection, as BWAPI's command hook
    ///   sends them. Chat, pause and the game's own packets always pass.
    /// - `PLAY_SOUND`: type_id, the sound id (a row of `SoundEffects`); x, the
    ///   volume in percent, 0 to 100. Plays the effect as the game plays its own
    ///   interface sounds. Ends `FAILED` when the game starts nothing: sound is
    ///   off, or the same effect started a moment ago.
    /// - `SEEK_REPLAY`: x, the frame a playing replay jumps to, as a click on the
    ///   game's replay timeline does; a frame past the replay's end stops at the
    ///   end. A frame behind the current one makes the game build the match anew
    ///   and play it up to that frame: the match counts as a new one (`match_id`
    ///   increases, a BWAPI bot sees `onEnd`, then `onStart`) and the replay
    ///   keeps playing from there (a replay that had reached its end plays on,
    ///   one stopped with its pause button stays stopped). Ends `FAILED` outside a replay and while a
    ///   `PAUSE` command holds the game, where the game's timeline does nothing;
    ///   a replay stopped with its pause button seeks.
    /// - `SET_EXPLORED`: slot, a player id 0..11; type_id, 1 marks tiles
    ///   explored for that player, 0 marks them unexplored; x, y, the region's
    ///   top-left build tile, and width, height, its size in build tiles, each 0
    ///   or more. A `width` and `height` of 0 cover the whole map, a region with
    ///   one side 0 covers nothing, and a region is cut to the map. Only the player's explored bit
    ///   changes, not what it sees now; the game marks the tiles in its sight
    ///   explored again on its own every 100 frames. In a network game every
    ///   player's game must write the same, or the games drift apart. The replay
    ///   does not record the write, so the match replays without it. Ends
    ///   `NOT_EXECUTED` when no player has that id and `FAILED` for a player
    ///   whose slot is 8 or more, which has no tile bit.
    /// - `SET_DAT`: type_id, the DAT table to write, as the bit number of its
    ///   `BWR_SOURCE_DAT_*` source (the Sources table lists the numbers); slot, the
    ///   column's order in that table, counted from 0; x, the row; y, the value. A column
    ///   of 1 or 2 bytes takes `0..=255` or `0..=65535`; one of 4 bytes takes the
    ///   32 bits of y as they are. The cell is written in the game's own DAT
    ///   data, the one the table is read from, and the table is read again from
    ///   the next frame. A value the game takes when it makes a unit or copies
    ///   into the unit then reaches only the units made afterwards, and units that
    ///   exist keep theirs: cost, build time, maximum hit points and a flingy's
    ///   `top_speed`. A value the game reads from the table each time it is used
    ///   applies at once, to units that exist too: a weapon's damage and cooldown.
    ///   The game restores every value from its own data when the next match starts, a `RESTART` included, so the
    ///   change lasts one match. A network game whose players do not all write
    ///   the same drifts apart without the game noticing. The replay does not
    ///   record the write, so the match replays with the game's own values. Ends
    ///   `FAILED` for a row the game's data does not hold or a column the game stores at another width, and `UNAVAILABLE` when the
    ///   game's DAT data cannot be read.
    /// - `SET_PLAYER_COLOR`: x, a player id 0..11; y, the player's color byte,
    ///   0..=255, as `Players.color` reads it; shades, the eight shades of the
    ///   units' color. The game draws the
    ///   player's units and buildings with the new shades from the next screen
    ///   update. Only this process's screen changes: the write reaches no other
    ///   player's game and the replay does not record it. The game fills both
    ///   values from its own data again when the next match starts. Writing the
    ///   `unit_colors` and `color` another player reads gives this player that
    ///   player's color. Ends `NOT_EXECUTED` when no player has that id.
    /// - `SET_LATENCY`: x, the latency setting of the game's options: 0 low, 1 high, 2 extra high; y, 1 keeps the
    ///   game from saying the change in chat, 0 lets it. Network matches only: ends `FAILED` in any other game. The
    ///   command goes to every game of the match in the game's command stream, and each game takes the setting at the
    ///   same frame; `Game.latency` and `Net.depth` show it from then on. The replay does not record it.
    /// - `SET_TURN_RATE`: x, the turns a second the match runs, 1..24; at 24 a turn lasts one frame at the fastest game
    ///   speed. Network matches only: ends `FAILED` in any other game. Goes to every game of the match as `SET_LATENCY`
    ///   does; `Game.turn_rate` and `Game.turn_frames_milli` show it from the frame every game takes it. The replay
    ///   does not record it.
    /// - `SET_NET_DEPTH`: x, how many turns ahead this game keeps its own turns in flight in a match whose turns go
    ///   through the relay, 1..15, where 1 runs a command on the next turn; 0 gives the depth back to the relay's
    ///   directive or, without one, to the game's own latency. Only this game's depth changes, and only for the
    ///   match it is given in. A match that does not go through the relay ends it `FAILED`.
    /// - `ADD_FOG_SPRITES`: units, the units to leave a fog sprite of each (a row of `FogSprites`): the picture the
    ///   game keeps of a building or resource that left the player's sight and draws under the fog. Here it is a copy
    ///   of the unit's pictures as they are now, whether the player ever saw the unit or not, and the game removes it
    ///   when the place comes into sight, as it does its own. A unit the screen shows now, one without a picture, and
    ///   one the game keeps a fog sprite of at its place already are passed over. Only this game's screen changes:
    ///   nothing is sent, the tiles stay unexplored, and what the players' games share stays as it is. Ends
    ///   `NOT_EXECUTED`, before any is left, when a named unit is gone, and `FAILED` at the first unit the game has no
    ///   free record for; the ones before it stay.
    /// - `SET_HUD_APM`: x, the APM the local player's game HUD should show, 0 to 1000000. It rewrites the
    ///   game's decaying action counter for the local player to the same rate the BWAPI server computes for
    ///   `getAPM(false)`, so the HUD stays stable when `/speed` changes the frame delay. The match's action
    ///   totals, the replay and the other players' counters are not changed. This is used by the BWAPI server
    ///   while a client or module owns the local player; clients normally do not submit it themselves.
    pub const GAME_COMMAND_KINDS: [(&str, u32); 27] = {
        use bwrapi_engine::command::game_command_kind::*;
        [
            ("PAUSE", PAUSE), ("RESUME", RESUME), ("RESTART", RESTART), ("LEAVE", LEAVE),
            ("SET_SPEED", SET_SPEED), ("SET_FRAME_SKIP", SET_FRAME_SKIP), ("PRINT_TEXT", PRINT_TEXT),
            ("SEND_TEXT", SEND_TEXT), ("SET_SCREEN_POSITION", SET_SCREEN_POSITION), ("SET_ALLIES", SET_ALLIES),
            ("SET_VISION", SET_VISION), ("PING_MINIMAP", PING_MINIMAP), ("SET_REVEAL_ALL", SET_REVEAL_ALL),
            ("SET_MAP", SET_MAP), ("SET_GUI", SET_GUI), ("USE_CHEAT", USE_CHEAT), ("SET_LOCAL_ORDERS", SET_LOCAL_ORDERS),
            ("PLAY_SOUND", PLAY_SOUND), ("SEEK_REPLAY", SEEK_REPLAY),
            ("SET_EXPLORED", SET_EXPLORED), ("SET_DAT", SET_DAT), ("SET_PLAYER_COLOR", SET_PLAYER_COLOR),
            ("SET_LATENCY", SET_LATENCY), ("SET_TURN_RATE", SET_TURN_RATE), ("SET_NET_DEPTH", SET_NET_DEPTH),
            ("ADD_FOG_SPRITES", ADD_FOG_SPRITES),
            ("SET_HUD_APM", SET_HUD_APM),
        ]
    };
}

constants! {
    /// The game's cheats, `USE_CHEAT` values and the bits of `Game.cheat_flags`, each the cheat of the chat line its
    /// name spells in lower case with spaces (`WAR_AINT_WHAT_IT_USED_TO_BE` is `war aint what it used to be`).
    /// `SOMETHING_FOR_NOTHING`, `SHOW_ME_THE_MONEY`, `WHATS_MINE_IS_MINE` and `BREATHE_DEEP` act once and are not held.
    /// - `BLACK_SHEEP_WALL`: The whole map shows.
    /// - `OPERATION_CWAL`: Buildings, units, researches and upgrades finish fast.
    /// - `POWER_OVERWHELMING`: The player's units take no damage.
    /// - `SOMETHING_FOR_NOTHING`: Every upgrade goes up a level.
    /// - `SHOW_ME_THE_MONEY`: 10000 minerals and 10000 gas.
    /// - `GAME_OVER_MAN`: The player loses the match.
    /// - `THERE_IS_NO_COW_LEVEL`: The player wins the match.
    /// - `STAYING_ALIVE`: The match does not end in a win.
    /// - `OPHELIA`: The chat takes a mission name and goes to that mission.
    /// - `THE_GATHERING`: Abilities cost no energy.
    /// - `MEDIEVAL_MAN`: Every tech the player could research is had.
    /// - `MODIFY_THE_PHASE_VARIANCE`: Every building can be built without the ones it needs.
    /// - `WAR_AINT_WHAT_IT_USED_TO_BE`: No fog of war.
    /// - `FOOD_FOR_THOUGHT`: Units are made past the supply the player has.
    /// - `WHATS_MINE_IS_MINE`: 500 minerals.
    /// - `BREATHE_DEEP`: 500 gas.
    /// - `NOGLUES`: The computer players cast no spells.
    pub const CHEATS: [(&str, u32); 17] = {
        use bwrapi_layout::cheat::*;
        [
            ("BLACK_SHEEP_WALL", BLACK_SHEEP_WALL), ("OPERATION_CWAL", OPERATION_CWAL), ("POWER_OVERWHELMING", POWER_OVERWHELMING),
            ("SOMETHING_FOR_NOTHING", SOMETHING_FOR_NOTHING), ("SHOW_ME_THE_MONEY", SHOW_ME_THE_MONEY), ("GAME_OVER_MAN", GAME_OVER_MAN),
            ("THERE_IS_NO_COW_LEVEL", THERE_IS_NO_COW_LEVEL), ("STAYING_ALIVE", STAYING_ALIVE), ("OPHELIA", OPHELIA),
            ("THE_GATHERING", THE_GATHERING), ("MEDIEVAL_MAN", MEDIEVAL_MAN), ("MODIFY_THE_PHASE_VARIANCE", MODIFY_THE_PHASE_VARIANCE),
            ("WAR_AINT_WHAT_IT_USED_TO_BE", WAR_AINT_WHAT_IT_USED_TO_BE), ("FOOD_FOR_THOUGHT", FOOD_FOR_THOUGHT),
            ("WHATS_MINE_IS_MINE", WHATS_MINE_IS_MINE), ("BREATHE_DEEP", BREATHE_DEEP), ("NOGLUES", NOGLUES),
        ]
    };
}

const _: () = {
    let mut at = 0;
    while at < CHEATS.entries.len() {
        assert!(CHEATS.entries[at].1 == bwrapi_layout::cheat::ALL[at], "CHEATS follows the game's cheats");
        at += 1;
    }
};

/// Where a parameter of a command kind goes in `BwrCommand`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    TypeId,
    Slot,
    X,
    Y,
    Target,
    Text,
    Width,
    Height,
    Shades,
}

/// The fields each kind reads besides `units` and `flags`, under the names its constructor takes them by, in their
/// order; the reference, the header's `bwr_command_*` constructors and the bindings' constructors are made from it.
pub const COMMAND_PARAMETERS: [(&str, &[(&str, Field)]); 77] = {
    use Field::*;
    const XY: &[(&str, Field)] = &[("x", X), ("y", Y)];
    const TILE: &[(&str, Field)] = &[("tile_x", X), ("tile_y", Y)];
    const TARGET: &[(&str, Field)] = &[("target", Target)];
    const NONE: &[(&str, Field)] = &[];
    const GROUP: &[(&str, Field)] = &[("group", Slot)];
    [
        ("MOVE", XY),
        ("SMART_TARGET_UNIT", TARGET),
        ("ATTACK_UNIT", TARGET),
        ("ATTACK_POSITION", XY),
        ("SET_RALLY_POSITION", XY),
        ("BUILD", &[("unit_type", TypeId), ("tile_x", X), ("tile_y", Y)]),
        ("BUILD_ADDON", &[("unit_type", TypeId)]),
        ("TRAIN", &[("unit_type", TypeId)]),
        ("RESEARCH", &[("tech", TypeId)]),
        ("UPGRADE", &[("upgrade", TypeId)]),
        ("LIFT", NONE),
        ("LAND", TILE),
        ("STOP", NONE),
        ("HOLD_POSITION", NONE),
        ("MORPH", &[("unit_type", TypeId)]),
        ("SET_RALLY_UNIT", TARGET),
        ("PATROL", XY),
        ("FOLLOW", TARGET),
        ("GATHER", TARGET),
        ("RETURN_CARGO", NONE),
        ("REPAIR", TARGET),
        ("BURROW", NONE),
        ("UNBURROW", NONE),
        ("CLOAK", NONE),
        ("DECLOAK", NONE),
        ("SIEGE", NONE),
        ("UNSIEGE", NONE),
        ("LOAD", TARGET),
        ("UNLOAD", TARGET),
        ("UNLOAD_ALL", NONE),
        ("UNLOAD_ALL_POSITION", XY),
        ("RIGHT_CLICK_POSITION", XY),
        ("HALT_CONSTRUCTION", NONE),
        ("CANCEL_CONSTRUCTION", NONE),
        ("CANCEL_ADDON", NONE),
        ("CANCEL_TRAIN", NONE),
        ("CANCEL_TRAIN_SLOT", &[("slot", Slot)]),
        ("CANCEL_MORPH", NONE),
        ("CANCEL_RESEARCH", NONE),
        ("CANCEL_UPGRADE", NONE),
        ("USE_TECH", &[("tech", TypeId)]),
        ("USE_TECH_POSITION", &[("tech", TypeId), ("x", X), ("y", Y)]),
        ("USE_TECH_UNIT", &[("tech", TypeId), ("target", Target)]),
        ("PLACE_COP", TILE),
        ("SELECT", NONE),
        ("SELECT_ADD", NONE),
        ("SELECT_REMOVE", NONE),
        ("GROUP_SET", GROUP),
        ("GROUP_ADD", GROUP),
        ("GROUP_SELECT", GROUP),
        ("PAUSE", NONE),
        ("RESUME", NONE),
        ("RESTART", NONE),
        ("LEAVE", NONE),
        ("SET_SPEED", &[("delay_ms", X)]),
        ("SET_FRAME_SKIP", &[("frames", X)]),
        ("PRINT_TEXT", &[("text", Text)]),
        ("SEND_TEXT", &[("text", Text), ("allies", TypeId)]),
        ("SET_SCREEN_POSITION", XY),
        ("SET_ALLIES", &[("player", X), ("alliance", Y)]),
        ("SET_VISION", &[("player", X), ("shared", Y)]),
        ("PING_MINIMAP", XY),
        ("SET_REVEAL_ALL", &[("reveal", X)]),
        ("SET_MAP", &[("path", Text)]),
        ("SET_GUI", &[("enabled", X)]),
        ("USE_CHEAT", &[("cheat", X)]),
        ("SET_LOCAL_ORDERS", &[("enabled", X)]),
        ("PLAY_SOUND", &[("sound", TypeId), ("volume", X)]),
        ("SEEK_REPLAY", &[("frame", X)]),
        ("SET_EXPLORED", &[("player", Slot), ("explored", TypeId), ("left", X), ("top", Y), ("width", Width), ("height", Height)]),
        ("SET_DAT", &[("table_bit", TypeId), ("column", Slot), ("row", X), ("value", Y)]),
        ("SET_PLAYER_COLOR", &[("player", X), ("color", Y), ("shades", Shades)]),
        ("SET_LATENCY", &[("latency", X), ("silent", Y)]),
        ("SET_TURN_RATE", &[("rate", X)]),
        ("SET_NET_DEPTH", &[("depth", X)]),
        ("ADD_FOG_SPRITES", NONE),
        ("SET_HUD_APM", &[("apm", X)]),
    ]
};

const _: () = {
    let mut at = 0;
    while at < COMMAND_PARAMETERS.len() {
        let name = COMMAND_PARAMETERS[at].0;
        let (unit, game) = if at < COMMAND_KINDS.entries.len() {
            (COMMAND_KINDS.entries[at].0, "")
        } else {
            ("", GAME_COMMAND_KINDS.entries[at - COMMAND_KINDS.entries.len()].0)
        };
        assert!(crate::same_name(name, unit) || crate::same_name(name, game), "COMMAND_PARAMETERS follows the kind tables");
        at += 1;
    }
};

constants! {
    /// `BwrResult.state` values, of commands and requests alike; `bwr_result_message` says why one did not end `OK`.
    /// - `PENDING`: Not ended yet: a command queued for the next frame boundary, a request the game thread still runs.
    /// - `OK`: A command: the game's command functions ran, and whether the order changes the game shows in later
    ///   frames. A request: its effect shows in the game.
    /// - `FAILED`: A command: a field the kind reads does not fit it (missing or out of range, a
    ///   type the kind cannot use, an order without units while nothing fits it is selected), or the game refuses it
    ///   here (cheats in a network match or replay, restart in a network match, alliances in a replay or with oneself,
    ///   reveal-all outside a replay, a unit command in a replay, a map file that cannot be opened). A request: it ended
    ///   without its effect.
    /// - `UNAVAILABLE`: A command that nothing could execute: no match ran at the frame boundary, or not the match of
    ///   the frame it was submitted against (a `LEAVE` ended the match at an earlier boundary), the queue stayed full
    ///   for 250 ms (at once on the game thread outside a frame callback), or the game did not give a value the command
    ///   needs. `SET_MAP` needs no match.
    /// - `NOT_EXECUTED`: A command whose named unit is no longer the unit the caller saw (it died, or its slot holds a
    ///   new unit), or whose named player is not in the game; no part of the command ran.
    /// - `EXPIRED`: The id was issued, but its result is older than the newest 1024 command results the game keeps, or
    ///   it is a request whose outcome was read or whose session closed, and more than 64 such outcomes that ended after
    ///   it are kept.
    pub const RESULT_STATES: [(&str, u32); 6] = {
        use bwrapi_engine::command::outcome::*;
        [
            ("PENDING", bwrapi_protocol::requests::state::PENDING),
            ("OK", OK),
            ("FAILED", FAILED),
            ("UNAVAILABLE", UNAVAILABLE),
            ("NOT_EXECUTED", NOT_EXECUTED),
            ("EXPIRED", 5),
        ]
    };
}

const FLAG_QUEUED: u32 = named!(COMMAND_FLAGS, "QUEUED");
const FLAG_KEEP_SELECTION: u32 = named!(COMMAND_FLAGS, "KEEP_SELECTION");
const FLAG_AS_GROUP: u32 = named!(COMMAND_FLAGS, "AS_GROUP");

pub const RESULT_PENDING: u32 = named!(RESULT_STATES, "PENDING");
pub const RESULT_EXPIRED: u32 = named!(RESULT_STATES, "EXPIRED");
const _: () = {
    use bwrapi_engine::command::outcome::*;
    assert!(named!(RESULT_STATES, "OK") == OK && named!(RESULT_STATES, "FAILED") == FAILED);
    assert!(named!(RESULT_STATES, "UNAVAILABLE") == UNAVAILABLE);
    assert!(named!(RESULT_STATES, "NOT_EXECUTED") == NOT_EXECUTED);
};

abi_struct! {
    /// One command for `bwr_submit`, an element of its array. `kind` is a `BWR_COMMAND_*` value; each
    /// field is read only by the kinds that name it, as listed per field and
    /// per kind, and is ignored otherwise.
    #[repr(C)]
    pub struct BwrCommand {
        /// `BWR_COMMAND_*`.
        #[csharp = "BwrCommandKind"]
        pub kind: u32,
        /// `BWR_COMMAND_FLAG_*` bits.
        #[csharp = "BwrCommandFlags"]
        pub flags: u32,
        /// A type, id or number of the kinds that read it.
        pub type_id: u32,
        /// A slot, group, player or column of the kinds that read it.
        pub slot: u32,
        /// Map pixels, build tiles or a number of the kinds that read it.
        pub x: i32,
        /// Map pixels, build tiles or a number of the kinds that read it.
        pub y: i32,
        /// The target unit id of the kinds that take a target, 0 for none.
        pub target: u64,
        /// Acting unit ids of the frame the command is submitted against: 1..24
        /// for an order, or none to give it to the selection; 1..12 for SELECT,
        /// SELECT_ADD and SELECT_REMOVE; none for the group kinds; 1 or more for
        /// ADD_FOG_SPRITES; ignored by the other game kinds. May be NULL when
        /// `unit_count` is 0.
        pub units: *const u64,
        /// NUL-terminated UTF-8 text of PRINT_TEXT, SEND_TEXT and SET_MAP;
        /// ignored by the other kinds.
        pub text: *const std::ffi::c_char,
        /// Ids at `units`; ignored by the game kinds that read none.
        pub unit_count: u32,
        /// A width in build tiles of the kinds that read it.
        pub width: i32,
        /// A height in build tiles of the kinds that read it.
        pub height: i32,
        /// 0.
        pub reserved: u32,
        /// The eight shades of a player's unit color of `SET_PLAYER_COLOR`, one palette index per byte, shade 0 in the
        /// lowest byte, as `Players.unit_colors` reads them.
        pub shades: u64,
    }
}

extensible!(BwrCommand, shades);

abi_struct! {
    /// What became of a command or a request, from `bwr_result_poll` and `bwr_result_wait`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct BwrResult {
        /// The caller's `sizeof(BwrResult)`, set before the call; the call sets it
        /// to the bytes it wrote (see `bwr_abi_version`).
        pub size: u32,
        /// `BWR_RESULT_*`.
        #[csharp = "BwrResultState"]
        pub state: u32,
        /// The command or request id.
        pub id: u64,
        /// A command: the game frame of the frame it was submitted against, normally
        /// the submitter's last acquired one; 0 when the result was set before
        /// the command reached the game thread, and for a request.
        pub frame_hint: u32,
        /// 0.
        pub reserved: u32,
    }
}

extensible!(BwrResult, reserved);

const _: () = {
    use std::mem::{offset_of, size_of};
    let pointer = size_of::<usize>();
    assert!(offset_of!(BwrCommand, target) == 24 && offset_of!(BwrCommand, units) == 32);
    assert!(offset_of!(BwrCommand, text) == 32 + pointer && offset_of!(BwrCommand, unit_count) == 32 + 2 * pointer);
    assert!(offset_of!(BwrCommand, width) == 36 + 2 * pointer && offset_of!(BwrCommand, shades) == 48 + 2 * pointer);
    assert!(size_of::<BwrCommand>() == 56 + 2 * pointer);
    assert!(offset_of!(BwrResult, id) == 8 && offset_of!(BwrResult, frame_hint) == 16 && size_of::<BwrResult>() == 24);
};

/// # Safety
/// `command.units` is valid for `unit_count` reads in a kind that names units;
/// `command.text` is NULL or NUL-terminated in a text kind. Both stay valid while the result is used.
pub(crate) unsafe fn convert<'a>(command: &BwrCommand) -> Result<UnitCommand<'a>, &'static str> {
    let known = |table: &[(&str, u32)]| table.iter().any(|(_, kind)| *kind == command.kind);
    if !known(&COMMAND_KINDS.entries) && !known(&GAME_COMMAND_KINDS.entries) {
        return Err("kind is not a BWR_COMMAND_* value");
    }
    if command.flags & !(FLAG_QUEUED | FLAG_KEEP_SELECTION | FLAG_AS_GROUP) != 0 {
        return Err("flags has a bit no BWR_COMMAND_FLAG_ sets");
    }
    if command.reserved != 0 {
        return Err("reserved is not 0");
    }
    let units = if is_game_command(command.kind) && !names_units(command.kind) || command.unit_count == 0 {
        &[]
    } else if command.units.is_null() {
        return Err("a command of a kind that names units has unit_count above 0 and NULL units");
    } else {
        std::slice::from_raw_parts(command.units, command.unit_count as usize)
    };
    let text = if takes_text(command.kind) && !command.text.is_null() { std::ffi::CStr::from_ptr(command.text).to_bytes() } else { &[] };
    Ok(UnitCommand {
        kind: command.kind,
        queued: command.flags & FLAG_QUEUED != 0,
        keep_selection: command.flags & FLAG_KEEP_SELECTION != 0,
        as_group: command.flags & FLAG_AS_GROUP != 0,
        type_id: command.type_id,
        slot: command.slot,
        x: command.x,
        y: command.y,
        target: command.target,
        width: command.width,
        height: command.height,
        shades: command.shades,
        units,
        text,
    })
}
