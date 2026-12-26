//! Source tables. A frame carries the tables of the sources it was asked for.
//! Unit ids are `(slot + 1) | uniqueness << 16` (see `identity`); 0 is "no
//! unit".
//!
//! The `///` comments of the tables and columns are the column reference of
//! the public C ABI: the generated header, bindings and `docs/C-ABI.md`
//! print them. Positions are map pixels unless a comment says build tiles
//! (32 pixels) or walk tiles (8 pixels). Unit types, orders, techs, upgrades
//! and bullet types use the game's ids, which are BWAPI's numbering.

use crate::columns::{table, CellKind, ColumnInfo, Table, Text};

table!(
    /// One row per active player, player ids 0..7; empty and closed slots are
    /// left out, a player or computer that left keeps its row, and the neutral
    /// player (11) has no row.
    Players, PlayerRow {
        /// Game player id 0..7.
        id: u8,
        /// 0 Zerg, 1 Terran, 2 Protoss; other values are the game's race byte
        /// (BWAPI Races numbering).
        race: u8,
        /// What the player chose in the lobby, before the game drew a race
        /// for Random: 0, 1, 2 as `race`, any other value not one of them;
        /// unknown when no source has it or the match start leaves more
        /// than one choice possible.
        lobby_race: u8,
        /// Current minerals.
        minerals: i32,
        /// Current gas.
        gas: i32,
        /// Player name. Empty when unknown.
        name: Text,
        /// The player's type as the game's live player table holds it now
        /// (BWAPI PlayerTypes numbering): a player who left reads PlayerLeft
        /// or ComputerLeft.
        player_type: u8,
        /// Force 1..4; 0 none.
        force: u8,
        /// The player's color as the game's player-color table numbers it;
        /// `unit_colors` holds the palette indexes that color shades with.
        color: u8,
        /// The eight palette indexes the game shades the player's units and
        /// buildings with, the first shade in the lowest byte.
        unit_colors: u64,
        /// Zerg supply used, in half units (twice the supply the game shows).
        supply_used_zerg: u32,
        /// Terran supply used, in half units.
        supply_used_terran: u32,
        /// Protoss supply used, in half units.
        supply_used_protoss: u32,
        /// Zerg supply the player's units provide, in half units; it may pass
        /// `supply_max_zerg`.
        supply_provided_zerg: u32,
        /// Terran supply the player's units provide, in half units.
        supply_provided_terran: u32,
        /// Protoss supply the player's units provide, in half units.
        supply_provided_protoss: u32,
        /// The game's Zerg supply cap, in half units.
        supply_max_zerg: u32,
        /// The game's Terran supply cap, in half units.
        supply_max_terran: u32,
        /// The game's Protoss supply cap, in half units.
        supply_max_protoss: u32,
        /// Start location x in build tiles: the top-left tile of the start
        /// resource depot, which may lie off the map; unknown when the player
        /// has none.
        start_x: i16,
        /// Start location y in build tiles.
        start_y: i16,
        /// Raw victory status byte: 3 victory; 1, 2, 4 and 6 defeat (as BWAPI
        /// reads it, for players 0..7).
        victory: u8,
        /// 1 when `player_type` is PlayerLeft, ComputerLeft or Neutral, as
        /// BWAPI's `leftGame` reads it.
        left_game: u8,
        /// 1 while the network game waits for this player's turn, which is
        /// late: the game does not step and shows its waiting dialog
        /// (`TimeOut`) a few seconds on. 0 outside a network match. It is a value of this game alone, not of the match:
        /// the games of one match differ in it for the frames in which one of them waits for a turn the other has.
        waiting: u8,
        /// Minerals gathered this match.
        gathered_minerals: i32,
        /// Gas gathered this match.
        gathered_gas: i32,
        /// The game's unit score.
        unit_score: i32,
        /// The game's kill score.
        kill_score: i32,
        /// The game's building score.
        building_score: i32,
        /// The game's razing score.
        razing_score: i32,
        /// Score the map's triggers set.
        custom_score: i32,
        /// The game's count of units (buildings excluded) the player lost.
        units_lost: i32,
        /// The game's count of buildings the player lost.
        buildings_lost: i32,
        /// The game's count of production buildings the player lost.
        factories_lost: i32,
        /// The game's count of units (buildings excluded) the player killed.
        units_killed: i32,
        /// The game's count of buildings the player razed.
        buildings_razed: i32,
        /// The game's count of production buildings the player razed.
        factories_razed: i32,
        /// Bit `p` set: allied with player `p`.
        allies: u16,
        /// BWAPI match-start participation: the player owns a unit, or a
        /// trigger whose conditions can be met gives or creates units for
        /// it. Decided on game frame 0, while the start units and trigger
        /// lists are still the match's own, and kept for the match; unknown
        /// when the reader did not read frame 0 of the match and for trigger
        /// modes it cannot read.
        participating: u8,
        /// Minerals paid for repairs this match; unknown without the in-game
        /// DLL.
        repaired_minerals: i32,
        /// Gas paid for repairs this match; unknown without the in-game DLL.
        repaired_gas: i32,
        /// Minerals got back from cancels this match; unknown without the
        /// in-game DLL.
        refunded_minerals: i32,
        /// Gas got back from cancels this match; unknown without the in-game
        /// DLL.
        refunded_gas: i32,
        /// Actions the game counted for the player this match: every command
        /// it ran from the player, selections and group keys included, as it
        /// counts them for its APM display; in a replay too. A computer player
        /// gives no commands, so its count stays 0. Unknown while the game
        /// keeps no count (outside a match).
        actions: i32,
        /// The part of `actions` that changed something: a selection that took
        /// in a new unit, a group key or an order the game carried out.
        effective_actions: i32,
        /// The APM the game shows for the player: actions per minute of game
        /// time, weighted toward recent play (an action's weight halves about
        /// every 31 seconds of game time); unknown as `actions` or when the
        /// frame duration cannot be read.
        apm: i32,
        /// The same rate for `effective_actions`.
        effective_apm: i32,
        /// The game's count of units (buildings excluded) the player has now, units in training and the start units included; a unit that dies leaves it.
        units_total: i32,
        /// The game's count of completed units (buildings excluded) the player has alive now; a unit that dies leaves it.
        units_completed: i32,
        /// The game's count of units (buildings excluded) the player has completed so far, dead ones included, as the score screen's produced.
        units_produced: i32,
        /// The game's count of buildings the player has now, buildings under construction and the start buildings included; a building that is destroyed leaves it.
        buildings_total: i32,
        /// The game's count of completed buildings the player has standing now; a building that is destroyed leaves it.
        buildings_completed: i32,
        /// The game's count of buildings the player has completed so far, destroyed ones included, as the score screen's constructed.
        buildings_constructed: i32,
        /// The game's count of production buildings the player has now, production buildings under construction included; a building that is destroyed or cancelled leaves it.
        factories_total: i32,
        /// The game's count of completed production buildings the player has standing now, the town hall included; a building that is destroyed leaves it.
        factories_completed: i32,
        /// Pauses the player has left.
        pauses_left: u8,
        /// Bit `p` set: allied with player `p` with allied victory, the
        /// game's alliance value 2; `allies` holds these bits too.
        allied_victory: u16,
        /// Bit `p` set: the player shares its vision with player `p`.
        shared_vision: u16,
        /// Storm id of the player's network slot, as the game's player table
        /// holds it; a player that is not a network player has the value the
        /// game put there, usually 255.
        storm_id: u8,
    }
);

table!(
    /// One row per unit of the game's active, hidden and revealer lists that has a sprite and an order other than Die, except a hidden Scarab,
    /// and per sub unit (a turret, in no list) such a unit's link names, in pool slot order.
    /// It holds every player's units, those the local player does not see (under the fog of war, cloaked or
    /// burrowed) among them: it is the game's own state, not the player's view of it.
    /// Unit id columns other than `id` are 0 for no unit and unknown when the
    /// game's link names a slot neither the unit lists nor a row's sub unit link reached; a column that
    /// names only live units is 0 for any other. `*_timer` columns are the game's raw timer values,
    /// as BWAPI reports them.
    Units, UnitRow {
        /// Unit id, `(slot + 1) | uniqueness << 16`; stable for the unit's life.
        id: u64,
        /// Unit type (BWAPI UnitTypes numbering).
        unit_type: u16,
        /// Owning player id.
        owner: u8,
        /// Center x in map pixels.
        x: i16,
        /// Center y in map pixels.
        y: i16,
        /// Hit points in 1/256 units; the shown value is this / 256, rounded
        /// up.
        hit_points: i32,
        /// Shields in 1/256 units, rounded up for the shown value; 0 for types
        /// without shields.
        shields: i32,
        /// Energy in 1/256 units, rounded up for the shown value; 0 for types
        /// without energy.
        energy: u16,
        /// Remaining minerals or gas; 0 for non-resource types.
        resources: u16,
        /// Current order (BWAPI Orders numbering).
        order: u8,
        /// Unit the current order targets; 0 none.
        order_target: u64,
        /// Target position x of the current order, map pixels.
        order_target_x: i16,
        /// Target position y of the current order, map pixels.
        order_target_y: i16,
        /// Secondary order, the raw game byte.
        secondary_order: u8,
        /// 1 when the game's own completed flag is set; a morphing unit keeps it.
        raw_completed: u8,
        /// 1 when the unit is seen only by a player who detects it.
        requires_detection: u8,
        /// Bit `p` set: detected by player `p`.
        detected_by: u32,
        /// 1 when the unit is completed; a morphing unit reads 0.
        completed: u8,
        /// 1 when burrowed.
        burrowed: u8,
        /// 1 when cloaked and not burrowed.
        cloaked: u8,
        /// 1 for an air unit or a lifted building.
        in_air: u8,
        /// 1 for a hallucination.
        hallucination: u8,
        /// 1 when the unit accepts new orders.
        interruptible: u8,
        /// 0 when the unit has the unpowered status bit; 1 otherwise.
        powered: u8,
        /// Status bit: the unit cannot be damaged.
        invincible: u8,
        /// 1 inside a transport or a Bunker, or docked in the hangar of a
        /// Carrier or Reaver or on its Vulture (an Interceptor, Scarab or
        /// Spider Mine not launched); unknown when that unit cannot be
        /// resolved.
        loaded: u8,
        /// Transport, Bunker, Carrier, Reaver or Vulture carrying the unit; 0
        /// none.
        transport: u64,
        /// Live addon of a building; 0 none.
        addon: u64,
        /// The unit a larva's link names (its Hatchery, Lair or Hive); 0 none.
        hatchery: u64,
        /// Unit type the current order builds or morphs into; 228 (None) when
        /// none.
        build_type: u16,
        /// Frames left to construct or morph this unit.
        remaining_build_frames: u32,
        /// 1 while the unit researches a tech.
        researching: u8,
        /// 1 while the unit researches an upgrade.
        upgrading: u8,
        /// Spider mines of a Vulture; 0 for other types.
        spider_mines: u8,
        /// Lockdown counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not locked down.
        lockdown_timer: u8,
        /// Maelstrom counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not under Maelstrom.
        maelstrom_timer: u8,
        /// Stasis Field counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not in stasis.
        stasis_timer: u8,
        /// Irradiate counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not irradiated.
        irradiate_timer: u8,
        /// Plague counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not plagued.
        plague_timer: u8,
        /// Ensnare counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not ensnared.
        ensnare_timer: u8,
        /// Defensive Matrix counter left (the game's raw counter, as BWAPI reads it); 0 when the unit has no matrix.
        defense_matrix_timer: u8,
        /// Counter of the time left before a temporary unit (a hallucination,
        /// a Broodling) is removed (the game's raw counter, as BWAPI reads it); 0 for a lasting unit.
        remove_timer: u16,
        /// Rally point x in map pixels as the game stores it, for unit types
        /// that produce units; `INT16_MIN` for other types, which have none.
        rally_x: i16,
        /// Rally point y in map pixels; `INT16_MIN` as `rally_x`.
        rally_y: i16,
        /// Unit the rally point follows; 0 none.
        rally_unit: u64,
        /// Refinery/Extractor/Assimilator a gas worker gathers from; 0 none.
        gas_building: u64,
        /// Frames until a Hatchery, Lair or Hive spawns its next larva, from its
        /// larva timer in any state and with any number of larvae; 0 for other
        /// types.
        larva_frames: u32,
        /// Frames left on the build unit of this unit (the unit it builds or
        /// trains); 0 without one.
        remaining_train_frames: u32,
        /// Build queue entry 0 (front, the active slot), a unit type; 228
        /// (None) from the first empty entry on. A Nuclear Silo building a
        /// nuke holds the Nuclear Missile. Every entry is unknown when the
        /// queue holds a number that is no unit type.
        train_queue_0: u16,
        /// Build queue entry 1, a unit type; 228 (None) from the first empty
        /// entry on.
        train_queue_1: u16,
        /// Build queue entry 2, a unit type; 228 (None) from the first empty
        /// entry on.
        train_queue_2: u16,
        /// Build queue entry 3, a unit type; 228 (None) from the first empty
        /// entry on.
        train_queue_3: u16,
        /// Build queue entry 4, a unit type; 228 (None) from the first empty
        /// entry on.
        train_queue_4: u16,
        /// Tech being researched (BWAPI TechTypes numbering); 44 (None) when
        /// none.
        tech: u8,
        /// Frames left on the research; 0 when none.
        remaining_research_frames: u32,
        /// Upgrade in progress (BWAPI UpgradeTypes numbering); 61 (None) when
        /// none.
        upgrade: u8,
        /// Frames left on the upgrade; 0 when none.
        remaining_upgrade_frames: u32,
        /// Unit this unit is constructing (a building, an addon, a nydus
        /// exit); 0 none.
        build_unit: u64,
        /// Unit the movement heads for; 0 none.
        move_target: u64,
        /// Movement target x in map pixels.
        move_target_x: i16,
        /// Movement target y in map pixels.
        move_target_y: i16,
        /// The unit the sub-unit link names: a Siege Tank's or Goliath's
        /// turret, and a turret's Siege Tank or Goliath; 0 none.
        sub_unit: u64,
        /// Carrier of an Interceptor; 0 none.
        carrier: u64,
        /// Live Nydus Canal exit of a Nydus Canal; 0 none.
        nydus_exit: u64,
        /// Live unit the power-up slot of the record names (the flag or mineral
        /// chunk a worker carries); 0 none.
        power_up: u64,
        /// Counter of the unit's current order (the game's raw counter, as BWAPI reads it).
        order_timer: u16,
        /// Stim Packs counter left (the game's raw counter, as BWAPI reads it); 0 when the unit is not stimmed.
        stim_timer: u8,
        /// Psionic Storm counter (the game's raw counter, as BWAPI reads it); 0 when the unit is not under a storm.
        storm_timer: u8,
        /// Damage the Defensive Matrix still absorbs, in 1/256 units.
        defense_matrix_damage: u16,
        /// Frames until the ground weapon can fire again.
        ground_cooldown: u8,
        /// Frames until the air weapon can fire again.
        air_cooldown: u8,
        /// Counter until the unit can cast a spell again (the game's raw counter, as BWAPI reads it).
        spell_cooldown: u8,
        /// Units this unit killed.
        kill_count: u16,
        /// Acid spores on the unit.
        acid_spores: u8,
        /// Scarabs a Reaver holds; 0 for other types.
        scarabs: u8,
        /// Interceptors a Carrier has, docked or out; 0 for other types.
        interceptors: u8,
        /// Resource group of a resource container; 0 for other types.
        resource_group: u8,
        /// Resource a worker carries: 0 none, 1 gas, 2 minerals.
        carry: u8,
        /// Player that last attacked the unit, the number the game keeps: 8
        /// while nobody has.
        last_attacker: u8,
        /// 1 while the unit was recently attacked (the game flashes it on the
        /// minimap).
        recently_attacked: u8,
        /// Id of the command-button set the unit's command card shows now:
        /// the unit type id whose buttons it shows.
        button_set: u16,
        /// 1 while being healed.
        being_healed: u8,
        /// 1 while a worker gathers.
        gathering: u8,
        /// 1 while a worker gathers from or waits in line at this resource
        /// container.
        being_gathered: u8,
        /// 1 when blinded by Optical Flare.
        blind: u8,
        /// 1 when parasited.
        parasited: u8,
        /// 1 when a Nuclear Silo holds a ready nuke.
        has_nuke: u8,
        /// 1 when the unit is stuck and the game moves it to a legal spot.
        stuck: u8,
        /// 1 while moving.
        moving: u8,
        /// 1 while accelerating.
        accelerating: u8,
        /// 1 while braking.
        braking: u8,
        /// Facing direction 0..255, 1/256 turn per step; BWAPI's angle is
        /// `((facing + 192) % 256) * pi / 128`.
        facing: u16,
        /// Velocity x in 1/256 pixel per frame.
        velocity_x: i32,
        /// Velocity y in 1/256 pixel per frame.
        velocity_y: i32,
        /// Map pixel x of the next waypoint of the unit's path.
        movement_waypoint_x: i16,
        /// Map pixel y of the next waypoint of the unit's path.
        movement_waypoint_y: i16,
        /// Map pixel x of the next waypoint toward the unit's target.
        target_waypoint_x: i16,
        /// Map pixel y of the next waypoint toward the unit's target.
        target_waypoint_y: i16,
        /// Row of `DatFlingy` that moves the unit.
        flingy: u16,
        /// How the unit moves: 0 by its flingy, 1 partly by its weapon, 2 by
        /// its animation script.
        flingy_movement: u8,
        /// Turn radius of the unit's flingy.
        turn_radius: u8,
        /// Halt position x in 1/256 pixel: where the unit stops when it
        /// brakes now.
        halt_x: i32,
        /// Halt position y in 1/256 pixel.
        halt_y: i32,
        /// Top speed of the unit now in 1/256 pixel per frame, upgrades
        /// included.
        top_speed: u32,
        /// Acceleration of the unit now.
        acceleration: u16,
        /// The computer player's action flags of the unit, the raw game byte.
        ai_flags: u8,
        /// The human player's action flags of the unit, the raw game byte.
        user_flags: u8,
        /// Resource a worker carries, in units: 8 minerals, 8 gas; 0 with
        /// none.
        carry_count: u8,
    }
);

table!(
    /// Unit counts per player and type; rows with every count zero are left out.
    UnitCounts, UnitCountRow {
        /// Player id.
        player: u8,
        /// Unit type (BWAPI UnitTypes numbering).
        unit_type: u16,
        /// Units of the type the player has, incomplete ones included.
        all: u32,
        /// Completed units of the type the player has.
        completed: u32,
        /// Units of the type the player killed.
        killed: u32,
        /// Units of the type the player lost.
        dead: u32,
    }
);

table!(
    /// Upgrade state per active player and upgrade type, with the game's level
    /// bytes as they are; upgrades at level 0 with maximum 0 and no research
    /// in progress are left out.
    Upgrades, UpgradeRow {
        /// Player id.
        player: u8,
        /// Upgrade type (BWAPI UpgradeTypes numbering).
        upgrade_type: u16,
        /// Current level.
        level: u8,
        /// Highest level the player can reach.
        max_level: u8,
        /// 1 while the next level is being researched.
        in_progress: u8,
        /// Frames left while in progress, 0 when not; unknown when no
        /// building is seen working on it.
        remaining_frames: u32,
    }
);

table!(
    /// Tech state per active player and tech type; a tech whose researched or
    /// available byte is not 0 or 1 is left out.
    Techs, TechRow {
        /// Player id.
        player: u8,
        /// Tech type (BWAPI TechTypes numbering).
        tech_type: u16,
        /// 1 when researched.
        researched: u8,
        /// 1 when the player may research it.
        available: u8,
        /// 1 while being researched.
        in_progress: u8,
        /// Frames left while in progress, 0 when not; unknown when no
        /// building is seen working on it.
        remaining_frames: u32,
    }
);

table!(
    /// One row per active bullet: projectiles and weapon effects.
    Bullets, BulletRow {
        /// Bullet id: its pool slot + 1.
        id: u64,
        /// Bullet type (BWAPI BulletTypes numbering).
        bullet_type: u16,
        /// Player of the source unit; unknown without one.
        owner: u8,
        /// Position x in map pixels.
        x: i16,
        /// Position y in map pixels.
        y: i16,
        /// Unit that fired it; 0 none.
        source: u64,
        /// Unit it flies at; 0 none.
        target: u64,
        /// Counter of the time left before the bullet is removed (the game's raw counter, as BWAPI reads it).
        remove_timer: u8,
        /// Bit `p` set: visible to player `p`.
        visible_to: u32,
        /// Target position x in map pixels.
        target_x: i16,
        /// Target position y in map pixels.
        target_y: i16,
        /// Raw velocity x (1/256 pixel per frame).
        velocity_x: i32,
        /// Raw velocity y (1/256 pixel per frame).
        velocity_y: i32,
        /// Raw direction (0..255, 0 = up).
        direction: u8,
        /// Weapon the bullet belongs to (the game's weapons.dat row, BWAPI
        /// WeaponTypes numbering).
        weapon: u8,
    }
);

table!(
    /// One row per build tile, row-major (`y * map_width + x`).
    Vision, VisionRow {
        /// Bit `p` set: tile visible to player `p` (players 0..7).
        visible: u16,
        /// Bit `p` set: tile explored by player `p` (players 0..7).
        explored: u16,
        /// Creep on the tile now: the map's own creep and the creep that
        /// spread during the match.
        creep: u8,
        /// Creep on the tile that spread during the match; creep the map
        /// placed itself is not included.
        temporary_creep: u8,
        /// A building stands on the tile.
        occupied: u8,
    }
);

table!(
    /// One row: the local screen and the cursor.
    Viewport, ViewportRow {
        /// Left edge of the local screen in map pixels.
        x: i32,
        /// Top edge of the local screen in map pixels.
        y: i32,
        /// Cursor x in game screen pixels; unknown when the cursor cannot be
        /// read.
        mouse_x: i32,
        /// Cursor y in game screen pixels; unknown as `mouse_x`.
        mouse_y: i32,
        /// Largest `x` the game moves the screen to: the map width less `width`.
        screen_max_x: i32,
        /// Largest `y` the game moves the screen to: the map height less
        /// `height`.
        screen_max_y: i32,
        /// Width of the map the screen shows, in map pixels: `screen_width`
        /// divided by `zoom` (640 on a 4:3 window and 853 on a 16:9 one at zoom
        /// 1).
        width: i32,
        /// Height of the map the screen shows above the console, in map pixels
        /// (383 at zoom 1, fewer as the zoom grows).
        height: i32,
        /// Chat box mode: 0 closed; 1 open in a single player match; 2 open to
        /// everyone in a network match; other values are the game's own.
        chat_mode: u8,
        /// Zoom factor of the game screen, 1.0 at the game's normal scale; NaN when
        /// it cannot be read.
        zoom: f32,
        /// Width of the game screen in game screen pixels, the unit of BWAPI's
        /// Screen coordinates and of `mouse_x`: `width` times `zoom` rounded, 640
        /// on a 4:3 window and 853 on a 16:9 one, and a pixel off at some zooms
        /// because `width` is whole map pixels. Unknown when `width` or `zoom`
        /// cannot be read.
        screen_width: i32,
        /// Height of the game screen in game screen pixels: 480. The window's
        /// client area stretches it to the window's height.
        screen_height: i32,
        /// Width in pixels of the screen the game draws, the pixels `BWR_RESOLUTION_RENDER` lists count in: the size
        /// the game renders at, which can differ from the window's client area. Unknown until the in-game DLL has
        /// seen the game draw a screen, and without the DLL.
        render_width: i32,
        /// Height in pixels of the screen the game draws; unknown as `render_width`.
        render_height: i32,
        /// 1 while the game draws its HD graphics, 0 while it draws SD; unknown as `render_width`.
        hd: u8,
        /// 1 while a game menu (the F10 game menu and the screens it opens, such as its options) is open over the
        /// match, in a network match too, where it does not pause the game; 0 when only the console shows.
        menu_open: u8,
    }
);

table!(
    /// The screen selection, in selection order: the local player's, and in a replay or for a player watching from an
    /// observer slot the viewer's.
    Selection, SelectionRow {
        /// Selected unit id.
        unit: u64,
    }
);

table!(
    /// Queued orders after each unit's current order, in queue order.
    Orders, OrderRow {
        /// Unit whose queue holds the order.
        unit: u64,
        /// Position in the queue, from 0.
        index: u8,
        /// Queued order (BWAPI Orders numbering).
        order: u8,
        /// Unit type to build, for build orders.
        unit_type: u16,
        /// Target position x in map pixels.
        x: i16,
        /// Target position y in map pixels.
        y: i16,
        /// Target unit; 0 none.
        target: u64,
    }
);

table!(
    /// One row: the running game.
    Game, GameRow {
        /// BWAPI GameTypes numbering; unknown while the game's replay header
        /// holds none.
        game_type: u8,
        /// Records the CUnit pool of this game holds.
        unit_slots: u16,
        /// 1 in a network match.
        multiplayer: u8,
        /// 1 in a Battle.net game.
        battle_net: u8,
        /// 1 while the game is paused, a replay that stands still on its pause button included.
        paused: u8,
        /// Raw latency setting (0 low, 1 high, 2 extra high).
        latency: u8,
        /// Game speed index, 0 slowest to 6 fastest.
        game_speed: u8,
        /// The frames a turn lasts at the game speed, times 1000, from the
        /// game's per-speed table; 1000 outside network games. A command goes
        /// out with the next turn and runs `Net.depth` turns after it: at
        /// most ceil((depth + 1) × turn_frames_milli / 1000) frames later.
        turn_frames_milli: u32,
        /// Turns the game has sent; it sends one right before each frame it
        /// steps and keeps sending while paused.
        turns_sent: u32,
        /// QPC of the last turn send. Unknown when the in-game DLL is not
        /// loaded. The game sends no turn while it waits for a player
        /// (`Players.waiting`), so the time since it is how long the wait has
        /// lasted.
        last_turn_qpc: u64,
        /// Milliseconds per game frame at the current speed.
        frame_ms: u32,
        /// Game time in seconds, as the game counts it.
        elapsed_seconds: i32,
        /// Random seed the match started with.
        random_seed: u32,
        /// Frame count of the loaded replay.
        replay_frames: u32,
        /// Seconds left on the map's countdown timer.
        countdown_seconds: u32,
        /// 1 while the countdown timer is paused by a Pause Timer action, 0
        /// after Unpause Timer.
        countdown_paused: u8,
        /// Tick count (ms) of the local player's last save, 0 before the
        /// first.
        save_tick: u32,
        /// Name of the local player's last save.
        save_name: Text,
        /// Turn rate the game was created with; 0 when the game picks it.
        turn_rate: u32,
        /// The local player's result in this match, from the victory status
        /// the game keeps for its slot (the Players `victory` column): 1
        /// victory, 2 defeat, 0 until it is decided, for a player who
        /// watches and in a replay. The last frame of an ended match holds
        /// that match's result.
        local_result: u32,
        /// Bit set of the cheats a single player match holds, `BWR_CHEAT_*` bits.
        /// A restart or a new match drops them, but `OPHELIA` and `NOGLUES`,
        /// which the game keeps until its process ends.
        cheat_flags: u32,
        /// Race byte of the neutral player (player 11, BWAPI Races
        /// numbering); unknown when the identity table cannot be read.
        neutral_race: u8,
        /// Color index of the neutral player; unknown when the game's table
        /// cannot be read.
        neutral_color: u8,
        /// Map file name without its directory.
        map_file: Text,
        /// Map file path as the game holds it.
        map_path: Text,
        /// Map title.
        map_title: Text,
        /// SHA-1 of the map's `scenario.chk` in lowercase hex; empty when the
        /// in-game DLL could not read it.
        scenario_sha1: Text,
        /// Tileset of the map: 0 Badlands, 1 Space Platform, 2 Installation,
        /// 3 Ashworld, 4 Jungle, 5 Desert, 6 Arctic, 7 Twilight.
        tileset: u16,
        /// The campaign mission's number as the game numbers them (original
        /// Terran 1 is 2, Zerg 1 is 12, Protoss 1 is 22, Brood War Terran 1
        /// is 40); 0 outside a campaign.
        campaign_mission: u16,
        /// Map string number (from 1) of the mission objectives text; 0 for
        /// none. Numbers as `TriggerActions.text_string`.
        objectives_string: u32,
        /// 1 when the leaderboard also lists computer players.
        leaderboard_computers: u8,
        /// The game's action number of the Leader Board trigger action run
        /// last (17 control, 19 resources, 20 kills, 21 points, 36 goal
        /// kills and so on); 0 for none.
        leaderboard_action: u16,
        /// What that action ranks: a unit type, a resource kind or a score
        /// kind, as the action names it.
        leaderboard_subject: u16,
        /// The goal the leaderboard counts towards, for the actions that
        /// have one.
        leaderboard_goal: u32,
        /// Map string number (from 1) of the leaderboard's label; 0 for none.
        leaderboard_label_string: u32,
        /// SHA-1 of the whole file `map_path` names, in lowercase hex, read
        /// once at the match start: the path as the game holds it, else, for
        /// a relative path, under the executable's folder, the folder above
        /// it and `Documents\StarCraft`, where the game keeps maps. Empty
        /// when the in-game DLL found no such file or could not read it.
        map_sha1: Text,
        /// In a replay and for a player watching from an observer slot: bit `p` set when the screen shows player `p`'s
        /// vision, as the game's vision toggles and `SET_VISION` set it. Unknown in any other match.
        viewed_players: u16,
        /// In a replay and for a player watching from an observer slot: 1 while the whole map is revealed
        /// (`SET_REVEAL_ALL`, or the game's own toggle). Unknown in any other match.
        reveal_all: u8,
    }
);

table!(
    /// The map's forces (teams).
    Forces, ForceRow {
        /// 1..4.
        id: u8,
        /// Force name.
        name: Text,
    }
);

table!(
    /// Start locations of the map in slot order; unused ones are left out.
    StartLocations, StartLocationRow {
        /// Top-left build tile x of the start resource depot.
        x: i16,
        /// Top-left build tile y of the start resource depot.
        y: i16,
        /// Slot of the location in the game's player table.
        slot: u8,
        /// Id of the player in that slot, as `Players.id`; unknown when no
        /// active player has the slot.
        player: u8,
        /// The slot's race in the map's SIDE chunk; unknown when the in-game
        /// DLL could not read the map.
        map_race: u8,
        /// The slot's owner type in the map's OWNR chunk; unknown as `map_race`.
        map_owner: u8,
    }
);

table!(
    /// Whether each active player may build each unit type.
    UnitAvailability, UnitAvailabilityRow {
        /// Player id.
        player: u8,
        /// Unit type (BWAPI UnitTypes numbering).
        unit_type: u16,
        /// 1 when the player may build the type.
        available: u8,
    }
);

table!(
    /// Map tiles that do not change during a match, one row per build tile,
    /// row-major (`y * map_width + x`). Read once per match and shared by
    /// every frame.
    Terrain, TerrainRow {
        /// 1 when buildings may be placed on the tile.
        buildable: u8,
        /// 0 low, 1 low doodad, 2 high, 3 high doodad, 4 very high, 5 very high doodad.
        ground_height: u8,
        /// Region of the tile (`Regions.id`), or of its first part when the
        /// tile is split.
        region: u16,
        /// Region of the second part of a split tile; equals `region` otherwise.
        region2: u16,
        /// Mini-tiles (4x4, bit `y*4+x`) that belong to `region2`.
        split_mask: u16,
        /// The tile's entry in the game's region grid as the game holds it:
        /// a region id, or, with any of the bits 0xe000 set, a split tile,
        /// whose entry in the game's split table is the low 13 bits plus the
        /// top two bits shifted right by one (`region`, `region2` and
        /// `split_mask` are that entry).
        region_entry: u16,
    }
);

table!(
    /// One row per walk tile (8 pixels), row-major over `map_width*4` columns
    /// and `map_height*4` rows. Read once per match.
    Walkability, WalkabilityRow {
        /// 1 when ground units can walk on the walk tile.
        walkable: u8,
    }
);

table!(
    /// Pathing regions; read once per match.
    Regions, RegionRow {
        /// Region id, as `Terrain.region` names it.
        id: u16,
        /// Regions in one group connect by ground.
        group: u16,
        /// Center x in map pixels.
        center_x: i16,
        /// Center y in map pixels.
        center_y: i16,
        /// Left edge of the bounding box, map pixels.
        left: i16,
        /// Top edge of the bounding box, map pixels.
        top: i16,
        /// Right edge of the bounding box, map pixels.
        right: i16,
        /// Bottom edge of the bounding box, map pixels.
        bottom: i16,
        /// 1 when ground units can stand in the region.
        accessible: u8,
        /// 1 for higher ground (BWAPI Region isHigherGround).
        higher_ground: u8,
        /// Defense priority (BWAPI Region defensePriority).
        priority: u8,
        /// First row of this region's neighbors in `RegionNeighbors`.
        neighbor_start: u32,
        /// Number of this region's rows in `RegionNeighbors`.
        neighbor_count: u16,
    }
);

table!(
    /// Neighbor lists of all regions, one neighbor per row;
    /// `Regions.neighbor_start` and `neighbor_count` select a region's rows.
    /// Read once per match.
    RegionNeighbors, RegionNeighborRow {
        /// Neighboring region id.
        region: u16,
    }
);

table!(
    /// The game's sound effect table, read once per match: one row per sound
    /// effect, in the order of the ids `BWR_COMMAND_PLAY_SOUND` takes.
    SoundEffects, SoundEffectRow {
        /// Sound id: its row in the game's table.
        id: u32,
        /// Name of the effect, such as `SND_NONE`.
        name: Text,
    }
);

table!(
    /// The units.dat rules, read once per match: one row per unit type
    /// (BWAPI UnitTypes numbering). A column the game keeps for fewer unit
    /// types than 228 is unknown beyond them. Hit points are in 1/256 units,
    /// sound and string ids index the game's tables, weapon, unit, order and
    /// flingy columns hold the ids of their `Dat` rows; each column says which
    /// id means none.
    /// A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.
    DatUnits, DatUnitRow {
        /// Row of `DatFlingy` that moves the unit.
        flingy: u8,
        /// First subunit of the unit type, such as a tank's turret; 228 none.
        subunit1: u16,
        /// Second subunit of the unit type.
        subunit2: u16,
        /// Unit type a building turns into when infested; unknown for other
        /// types.
        infestation: u16,
        /// Id of the animation a building shows while under construction.
        construction_animation: u32,
        /// Direction a new unit faces, 0..255.
        unit_direction: u8,
        /// 1 when the unit has shields.
        shield_enable: u8,
        /// Shield points of the unit type; the game keeps 100 for a type
        /// without shields (`shield_enable` 0).
        shield_amount: u16,
        /// Hit points in 1/256 units.
        hit_points: u32,
        /// Elevation level the unit is drawn at.
        elevation_level: u8,
        /// Unknown byte of the game's table.
        unknown_10: u8,
        /// Id of the unit's sublabel string.
        sublabel: u8,
        /// Order a computer player's idle unit takes.
        comp_ai_idle: u8,
        /// Order a human player's idle unit takes.
        human_ai_idle: u8,
        /// Order the unit returns to after another.
        return_to_idle: u8,
        /// Order the unit takes when told to attack a unit.
        attack_unit: u8,
        /// Order the unit takes when told to attack-move.
        attack_move: u8,
        /// Weapon the unit attacks ground targets with; 130 none.
        ground_weapon: u8,
        /// Times the ground weapon hits per attack.
        max_ground_hits: u8,
        /// Weapon the unit attacks air targets with; 130 none.
        air_weapon: u8,
        /// Times the air weapon hits per attack.
        max_air_hits: u8,
        /// Flags of how the computer player's script uses the unit.
        ai_internal: u8,
        /// Bit flags of the unit type's abilities and kind.
        special_ability_flags: u32,
        /// Range in build tiles the unit looks for targets in.
        target_acquisition_range: u8,
        /// Sight range in build tiles.
        sight_range: u8,
        /// Upgrade that raises the unit's armor.
        armor_upgrade: u8,
        /// 0 independent, 1 small, 2 medium, 3 large.
        unit_size: u8,
        /// Armor points of the unit type.
        armor: u8,
        /// What a right click on the unit does for others.
        right_click_action: u8,
        /// First sound id of the unit's ready sounds; unknown past unit type
        /// 105.
        ready_sound: u16,
        /// First sound id of the unit's selection sounds; the last is
        /// `what_sound_end`.
        what_sound_start: u16,
        /// Last sound id of the unit's selection sounds.
        what_sound_end: u16,
        /// First sound id of the unit's annoyed sounds; unknown past unit
        /// type 105.
        piss_sound_start: u16,
        /// Last sound id of the unit's annoyed sounds; unknown past unit type
        /// 105.
        piss_sound_end: u16,
        /// First sound id of the unit's order acknowledgement sounds; unknown
        /// past unit type 105.
        yes_sound_start: u16,
        /// Last sound id of the unit's order acknowledgement sounds; unknown
        /// past unit type 105.
        yes_sound_end: u16,
        /// Width of the unit's placement box in pixels.
        placement_width: u16,
        /// Height of the unit's placement box in pixels.
        placement_height: u16,
        /// Horizontal pixel offset of the addon a building takes; unknown for
        /// other types.
        addon_horizontal: u16,
        /// Vertical pixel offset of the addon a building takes; unknown for
        /// other types.
        addon_vertical: u16,
        /// Pixels the unit's box reaches left of its center.
        dimension_left: u16,
        /// Pixels the unit's box reaches above its center.
        dimension_up: u16,
        /// Pixels the unit's box reaches right of its center.
        dimension_right: u16,
        /// Pixels the unit's box reaches below its center.
        dimension_down: u16,
        /// Row of the game's portraits the unit shows.
        portrait: u16,
        /// Mineral cost.
        mineral_cost: u16,
        /// Gas cost.
        vespene_cost: u16,
        /// Build time in game frames.
        build_time: u16,
        /// Offset of the unit's requirements in the game's table.
        requirements: u16,
        /// Flags of how the map editor groups the unit.
        staredit_group_flags: u8,
        /// Supply the unit provides, in half units.
        supply_provided: u8,
        /// Supply the unit requires, in half units.
        supply_required: u8,
        /// Transport space the unit takes.
        space_required: u8,
        /// Transport space the unit provides.
        space_provided: u8,
        /// Score for building the unit.
        build_score: u16,
        /// Score for destroying the unit.
        destroy_score: u16,
        /// Id of the unit's name string.
        unit_map_string: u16,
        /// 1 for the units Brood War added.
        broodwar_flag: u8,
        /// Flags of where the map editor offers the unit.
        staredit_availability_flags: u16,
    }
);

table!(
    /// The weapons.dat rules, read once per match: one row per weapon type
    /// (BWAPI WeaponTypes numbering).
    DatWeapons, DatWeaponRow {
        /// Id of the weapon's name string.
        label: u16,
        /// Row of `DatFlingy` that moves the weapon's projectile.
        flingy: u32,
        /// Unknown byte of the game's table.
        unused: u8,
        /// Bit flags of what the weapon can target.
        target_flags: u16,
        /// Minimum range in pixels.
        min_range: u32,
        /// Maximum range in pixels.
        max_range: u32,
        /// Upgrade that raises the weapon's damage.
        damage_upgrade: u8,
        /// Damage type: 0 independent, 1 explosive, 2 concussive, 3 normal,
        /// 4 ignore armor.
        damage_type: u8,
        /// How the projectile flies.
        weapon_behavior: u8,
        /// Frames after which the projectile is removed.
        remove_after: u8,
        /// How the weapon explodes, BWAPI's ExplosionTypes: 0 none, 1 normal,
        /// 2 radial splash, 3 enemy splash, 4 lockdown, 5 nuclear missile,
        /// 6 parasite, 7 broodlings, 8 EMP shockwave, 9 irradiate, 10 ensnare,
        /// 11 plague, 12 stasis field, 13 dark swarm, 14 consume, 15 Yamato
        /// Gun, 16 restoration, 17 disruption web, 18 corrosive acid,
        /// 19 mind control, 20 feedback, 21 optical flare, 22 maelstrom,
        /// 23 unused, 24 air splash.
        explosion_type: u8,
        /// Inner splash radius in pixels.
        inner_splash: u16,
        /// Medium splash radius in pixels.
        medium_splash: u16,
        /// Outer splash radius in pixels.
        outer_splash: u16,
        /// Damage of one hit.
        damage_amount: u16,
        /// Damage added by each damage upgrade level.
        damage_bonus: u16,
        /// Frames between two attacks.
        cooldown: u8,
        /// Times the damage applies per hit.
        damage_factor: u8,
        /// Angle in 1/256 turns the shooter may be off its target.
        attack_angle: u8,
        /// Spin of the projectile's launch.
        launch_spin: u8,
        /// Pixels the projectile starts away from the shooter, along x.
        x_offset: u8,
        /// Pixels the projectile starts away from the shooter, along y.
        y_offset: u8,
        /// Id of the string shown when the weapon cannot fire.
        error_message: u16,
        /// Row of the game's icons the weapon shows.
        icon: u16,
    }
);

table!(
    /// The upgrades.dat rules, read once per match: one row per upgrade type
    /// (BWAPI UpgradeTypes numbering).
    /// A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.
    DatUpgrades, DatUpgradeRow {
        /// Mineral cost of the first level.
        mineral_cost_base: u16,
        /// Mineral cost added by each further level.
        mineral_cost_factor: u16,
        /// Gas cost of the first level.
        vespene_cost_base: u16,
        /// Gas cost added by each further level.
        vespene_cost_factor: u16,
        /// Research time of the first level in game frames.
        research_time_base: u16,
        /// Research time added by each further level.
        research_time_factor: u16,
        /// Unknown word of the game's table.
        unknown_6: u16,
        /// Row of the game's icons the upgrade shows.
        icon: u16,
        /// Id of the upgrade's name string.
        label: u16,
        /// Race of the upgrade: 0 Zerg, 1 Terran, 2 Protoss.
        race: u8,
        /// Levels the upgrade has.
        max_repeats: u8,
        /// 1 for the upgrades Brood War added.
        broodwar_flag: u8,
    }
);

table!(
    /// The techdata.dat rules, read once per match: one row per tech type
    /// (BWAPI TechTypes numbering).
    /// A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.
    DatTech, DatTechRow {
        /// Mineral cost.
        mineral_cost: u16,
        /// Gas cost.
        vespene_cost: u16,
        /// Research time in game frames.
        research_time: u16,
        /// Energy cost of using the tech.
        energy_cost: u16,
        /// Unknown double word of the game's table.
        unknown_4: u32,
        /// Unknown double word of the game's table.
        unknown_5: u32,
        /// Row of the game's icons the tech shows.
        icon: u16,
        /// Id of the tech's name string.
        label: u16,
        /// Race of the tech: 0 Zerg, 1 Terran, 2 Protoss.
        race: u8,
        /// Unknown byte of the game's table.
        unknown_9: u8,
        /// 1 for the techs Brood War added.
        broodwar_flag: u8,
    }
);

table!(
    /// The flingy.dat rules, read once per match: one row per flingy, the
    /// object that moves units and projectiles.
    DatFlingy, DatFlingyRow {
        /// Row of `DatSprites` the flingy shows.
        sprite: u16,
        /// Top speed in 1/256 pixel per frame.
        top_speed: u32,
        /// Acceleration.
        acceleration: u16,
        /// Distance in 1/256 pixel the flingy needs to halt.
        halt_distance: u32,
        /// Turn radius.
        turn_radius: u8,
        /// Unknown byte of the game's table.
        unused: u8,
        /// How the flingy moves: 0 by its own rules, 1 partly by its weapon,
        /// 2 by its animation script.
        movement_control: u8,
    }
);

table!(
    /// The sprites.dat rules, read once per match: one row per sprite type.
    /// The health bar and select circle columns cover sprite types 130 and
    /// above only.
    /// A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.
    DatSprites, DatSpriteRow {
        /// Row of `DatImages` that is the sprite's main image.
        image: u16,
        /// Length of the health bar; unknown below sprite type 130.
        health_bar: u8,
        /// Unknown byte of the game's table.
        unknown_2: u8,
        /// 1 when the sprite is drawn.
        is_visible: u8,
        /// Row of `DatImages` that is the select circle; unknown below sprite
        /// type 130.
        select_circle_image: u8,
        /// Vertical offset of the select circle in pixels; unknown below
        /// sprite type 130.
        select_circle_offset: u8,
    }
);

table!(
    /// The images.dat rules, read once per match: one row per image type.
    DatImages, DatImageRow {
        /// Directions the image has frames for.
        gfx_turns: u8,
        /// 1 when the image can be clicked.
        clickable: u8,
        /// 1 when the image runs its whole animation script.
        use_full_iscript: u8,
        /// 1 when the image is drawn while its unit is cloaked.
        draw_if_cloaked: u8,
        /// Draw function, the game's id.
        draw_function: u8,
        /// Remapping palette used by the draw function.
        remapping: u8,
        /// Id of the image's animation script.
        iscript_id: u32,
    }
);

table!(
    /// The orders.dat rules, read once per match: one row per order
    /// (BWAPI Orders numbering).
    /// A column whose meaning is not confirmed is named `unknown_N` by its place in the game's table.
    DatOrders, DatOrderRow {
        /// Id of the order's name string.
        label: u16,
        /// 1 when the order targets by its weapon.
        use_weapon_targeting: u8,
        /// Unknown byte of the game's table.
        unknown_2: u8,
        /// Unknown byte of the game's table.
        unknown_3: u8,
        /// Unknown byte of the game's table.
        unknown_4: u8,
        /// Unknown byte of the game's table.
        unknown_5: u8,
        /// 1 when another order may interrupt the order.
        interruptible: u8,
        /// Unknown byte of the game's table.
        unknown_7: u8,
        /// 1 when the order can be queued.
        queueable: u8,
        /// Unknown byte of the game's table.
        unknown_9: u8,
        /// Unknown byte of the game's table.
        unknown_10: u8,
        /// Unknown byte of the game's table.
        unknown_11: u8,
        /// Unknown byte of the game's table.
        unknown_12: u8,
        /// Weapon the order aims; 130 none.
        targeting: u8,
        /// Tech whose energy the order spends; 44 none.
        energy: u8,
        /// Animation the order plays.
        animation: u8,
        /// Row of the game's icons the order shows.
        highlight: u16,
        /// Unknown word of the game's table.
        unknown_17: u16,
        /// Order a unit takes in place of this one while it is hidden.
        obscured_order: u8,
    }
);

table!(
    /// The map's triggers, read once per match: one row per trigger of each
    /// player's trigger list, in list order. An extension; BWAPI has no
    /// trigger access. The rows are what the map defines, not what has run.
    /// Frames do not carry the trigger tables while the game's lists do not
    /// hold the map's triggers (the case in which `Players.participating`
    /// is unknown) or when a list fails its checks; a map without triggers
    /// gives empty tables. `TriggerConditions` and `TriggerActions` hold the
    /// conditions and actions of each trigger.
    Triggers, TriggerRow {
        /// Player id 0..7 whose list holds the trigger, the player that
        /// runs it.
        player: u8,
        /// Position of the trigger in that player's list, from 0.
        index: u16,
        /// The trigger's execution flags, as the game keeps them.
        execution_flags: u32,
        /// Bit `i` set: the game's execute-for byte `i` is not 0 (the
        /// players and groups the trigger runs for).
        execute_for: u32,
        /// Index of the action the trigger runs next.
        current_action: u8,
        /// Conditions of the trigger, up to its first empty slot.
        conditions: u8,
        /// Actions of the trigger, up to its first empty slot.
        actions: u8,
    }
);

table!(
    /// The conditions of the map's triggers, read once per match, in the
    /// order of `Triggers`. An extension; BWAPI has no trigger access. Carried
    /// as `Triggers` is.
    TriggerConditions, TriggerConditionRow {
        /// Player id 0..7 whose list holds the trigger.
        player: u8,
        /// Position of the trigger in that player's list (`Triggers.index`).
        trigger: u16,
        /// Position of the condition in the trigger, from 0.
        slot: u8,
        /// Location the condition checks, the map's location number plus 1;
        /// 0 none.
        location: u32,
        /// Player or group the condition counts for, the game's group id.
        group: u32,
        /// Quantity the condition compares to.
        count: u32,
        /// Unit type the condition counts (BWAPI UnitTypes numbering).
        unit_type: u16,
        /// How the condition compares: 0 at least, 1 at most, 10 exactly.
        comparison: u8,
        /// The condition's type, the game's id.
        condition: u8,
        /// The condition's extra byte; what it means depends on the
        /// condition type.
        extra: u8,
        /// The condition's flag byte as the game keeps it; bit 1 (value 2)
        /// disables it.
        flags: u8,
    }
);

table!(
    /// The actions of the map's triggers, read once per match, in the order
    /// of `Triggers`. An extension; BWAPI has no trigger access. Carried as
    /// `Triggers` is.
    TriggerActions, TriggerActionRow {
        /// Player id 0..7 whose list holds the trigger.
        player: u8,
        /// Position of the trigger in that player's list (`Triggers.index`).
        trigger: u16,
        /// Position of the action in the trigger, from 0.
        slot: u8,
        /// Location the action works on, the map's location number plus 1;
        /// 0 none.
        source_location: u32,
        /// Id of the map string the action shows; 0 none.
        text_string: u32,
        /// Id of the map string naming the sound the action plays; 0 none.
        wav_string: u32,
        /// Duration in milliseconds, or the action's other time value.
        time: u32,
        /// Player or group the action works on, the game's group id.
        source_group: u32,
        /// The action's number: a quantity, a second location or group, a
        /// switch number, depending on the action.
        extra: u32,
        /// Unit type, or the action's other 16-bit value (BWAPI UnitTypes
        /// numbering for unit actions).
        unit_type: u16,
        /// The action's type, the game's id.
        action: u8,
        /// The action's modifier byte; what it means depends on the action
        /// type.
        modifier: u8,
        /// The action's flag byte as the game keeps it; bit 1 (value 2)
        /// disables it.
        flags: u8,
    }
);

pub struct TableInfo {
    pub name: &'static str,
    pub type_name: &'static str,
    pub doc: &'static str,
    /// What a source that takes another source's rows holds instead; empty for a source of its own rows.
    pub rows: &'static str,
    pub columns: &'static [ColumnInfo],
}

impl TableInfo {
    /// Whether a column holds text, so the table hands out the text its cells point into.
    pub const fn has_text(&self) -> bool {
        let mut index = 0;
        while index < self.columns.len() {
            if matches!(self.columns[index].kind, CellKind::Text) {
                return true;
            }
            index += 1;
        }
        false
    }
}

const fn index_of(name: &str) -> usize {
    let mut index = 0;
    while index < TABLES.len() {
        if same_text(TABLES[index].name, name) {
            return index;
        }
        index += 1;
    }
    panic!("no table has this name")
}

const fn same_text(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut at = 0;
    while at < a.len() {
        if a[at] != b[at] {
            return false;
        }
        at += 1;
    }
    true
}

/// Lists every table: per-frame tables, then match-long ones that frames share through an `Arc`, then the per-frame
/// tables added since, each with its own rows of the row type it names.
macro_rules! tables {
    (
        $($source:ident $name:ident: $ty:ident,)* ;
        $($shared_source:ident $shared:ident: $shared_ty:ident,)* ;
        $($late_source:ident $late:ident: $late_ty:ident $late_rows:literal,)*
    ) => {
        /// Source bits for `Engine::subscribe`: the bit of a table's source is its place in [`TABLES`].
        pub mod source {
            $(pub const $source: u64 = 1 << super::index_of(stringify!($name));)*
            $(pub const $shared_source: u64 = 1 << super::index_of(stringify!($shared));)*
            $(pub const $late_source: u64 = 1 << super::index_of(stringify!($late));)*
        }

        /// Every table, in source bit order: table `i` belongs to source `1 << i`.
        pub const TABLES: &[TableInfo] = &[
            $(TableInfo { name: stringify!($name), type_name: stringify!($ty), doc: $ty::DOC, rows: "", columns: $ty::COLUMNS },)*
            $(TableInfo { name: stringify!($shared), type_name: stringify!($shared_ty), doc: $shared_ty::DOC, rows: "", columns: $shared_ty::COLUMNS },)*
            $(TableInfo { name: stringify!($late), type_name: stringify!($late_ty), doc: $late_ty::DOC, rows: $late_rows, columns: $late_ty::COLUMNS },)*
        ];

        const SHARED_FIRST: usize = [$(stringify!($name),)*].len();

        /// The sources of the match-long tables; every other source is read each frame.
        pub const MATCH_SOURCES: u64 = ((1 << (SHARED_FIRST + [$(stringify!($shared),)*].len())) - 1) & !((1 << SHARED_FIRST) - 1);

        pub const FRAME_SOURCES: u64 = ((1 << TABLES.len()) - 1) & !MATCH_SOURCES;

        #[derive(Clone, Debug, Default)]
        pub struct MatchTables {
            $(pub $shared: std::sync::Arc<$shared_ty>,)*
        }

        impl MatchTables {
            /// Match table of source `1 << index`, unshared first so frames
            /// still holding the old one keep it unchanged.
            pub(crate) fn table_mut(&mut self, index: usize) -> Option<&mut dyn crate::columns::ColumnsMut> {
                const UNSHARE: &[fn(&mut MatchTables) -> Option<&mut dyn crate::columns::ColumnsMut>] = &[$(
                    |tables| {
                        if std::sync::Arc::get_mut(&mut tables.$shared).is_none() {
                            tables.$shared = Default::default();
                        }
                        std::sync::Arc::get_mut(&mut tables.$shared).map(|table| table as _)
                    },
                )*];
                let unshare = UNSHARE.get(index.checked_sub(SHARED_FIRST)?)?;
                unshare(self)
            }
        }

        type FrameTableMut = Option<fn(&mut crate::Frame) -> &mut dyn crate::columns::ColumnsMut>;

        impl crate::Frame {
            pub fn table(&self, index: usize) -> Option<&dyn crate::columns::Columns> {
                const TABLE: &[fn(&crate::Frame) -> &dyn crate::columns::Columns] = &[
                    $(|frame| &frame.$name,)*
                    $(|frame| &*frame.shared.$shared,)*
                    $(|frame| &frame.$late,)*
                ];
                TABLE.get(index).map(|table| table(self))
            }

            pub(crate) fn table_mut(&mut self, index: usize) -> Option<&mut dyn crate::columns::ColumnsMut> {
                const TABLE_MUT: &[FrameTableMut] = &[
                    $(Some(|frame| &mut frame.$name),)*
                    $({ stringify!($shared); None },)*
                    $(Some(|frame| &mut frame.$late),)*
                ];
                let table = (*TABLE_MUT.get(index)?)?;
                Some(table(self))
            }

            pub(crate) fn clear_tables(&mut self, sources: u64) {
                const CLEAR: &[Option<fn(&mut crate::Frame)>] = &[
                    $(Some(|frame| frame.$name.clear()),)*
                    $({ stringify!($shared); None },)*
                    $(Some(|frame| frame.$late.clear()),)*
                ];
                for (at, clear) in CLEAR.iter().enumerate() {
                    if let (Some(clear), true) = (clear, sources & 1 << at != 0) {
                        clear(self);
                    }
                }
            }
        }
    };
}
table!(
    /// Each live unit's sprite: where it is drawn, in map pixels (it differs
    /// from the unit position while the sprite is offset, for example lifting),
    /// and who sees it.
    Render, RenderRow {
        /// Unit whose sprite this is.
        unit: u64,
        /// Map pixel x of the top left corner of the main image's drawn frame, not the unit's center.
        x: i16,
        /// Map pixel y of the top left corner of the main image's drawn frame, not the unit's center.
        y: i16,
        /// Bit `p` set: the sprite is visible to player `p`.
        visible_to: u16,
        /// Iscript animation the sprite's main image plays (0 init,
        /// 2/3 ground/air attack init, 5/6 ground/air attack repeat, ...).
        animation: u8,
        /// Frame set the main image shows.
        frame_set: u16,
        /// Id of the sprite that is the unit's sprite (`Sprites.id`).
        sprite: u32,
    }
);

table!(
    /// Every player's current selection, one row per selected unit, in
    /// selection order.
    PlayerSelections, PlayerSelectionRow {
        /// Command player id 0..7; the local player's row is `Selection`.
        player: u8,
        /// Selected unit id.
        unit: u64,
    }
);

table!(
    /// The header of the replay the game records or plays: one row. The game
    /// fills it when a match starts; the frame count of a recording stays 0
    /// until the match ends.
    ReplayHeader, ReplayHeaderRow {
        /// 0 for a Starcraft replay, 1 for a Brood War replay.
        engine: u8,
        /// Frames of the replay; 0 while a match records it.
        frames: u32,
        /// Name of the game.
        title: Text,
        /// Map width in build tiles.
        map_width: u16,
        /// Map height in build tiles.
        map_height: u16,
        /// Player slots the game offers.
        slots: u8,
        /// Game speed, 0 slowest to 6 fastest.
        speed: u8,
        /// BWAPI GameTypes numbering.
        game_type: u16,
        /// The game type's variation, such as the players per team.
        game_sub_type: u16,
        /// Name of the player that hosted the game.
        host: Text,
        /// Name of the map.
        map_name: Text,
    }
);

table!(
    /// Every sprite the game draws: one row per active sprite, in the order of
    /// the map rows they stand on.
    Sprites, SpriteRow {
        /// Sprite id: its pool slot + 1.
        id: u32,
        /// Sprite type (the game's sprites.dat row).
        sprite_type: u16,
        /// Player the sprite belongs to.
        player: u8,
        /// Bit `p` set: the sprite is visible to player `p`.
        visible_to: u16,
        /// Elevation level the sprite is drawn at.
        elevation: u8,
        /// The sprite's flag byte, as the game keeps it.
        flags: u8,
        /// Map pixel x of the sprite's main image.
        x: i16,
        /// Map pixel y of the sprite's main image.
        y: i16,
        /// Image id of the sprite's main image (`Images.id`); 0 with none.
        main_image: u32,
    }
);

table!(
    /// Every image of the active sprites, sprite by sprite, in the order the
    /// sprite draws them.
    Images, ImageRow {
        /// Image id: its pool slot + 1.
        id: u32,
        /// Sprite the image belongs to (`Sprites.id`).
        sprite: u32,
        /// Image type (the game's images.dat row).
        image_type: u16,
        /// Draw function, the raw game byte.
        draw_function: u8,
        /// Direction the image faces, 0..255.
        direction: u8,
        /// The image's flag word, as the game keeps it.
        flags: u16,
        /// Offset x from the sprite in pixels.
        offset_x: i16,
        /// Offset y from the sprite in pixels.
        offset_y: i16,
        /// Iscript animation the image plays.
        animation: u8,
        /// Frames the animation script waits.
        wait: u8,
        /// Frame set the image shows.
        frame_set: u16,
        /// Frame of the frame set the image shows.
        frame: u16,
        /// Map pixel x of the image.
        x: i16,
        /// Map pixel y of the image.
        y: i16,
    }
);

table!(
    /// The game's unit finder as it keeps it: two lists of unit edges in
    /// ascending order of the edge, read as the game holds them, one row per
    /// position. A unit inside a transport or still being trained is in
    /// neither list, and a unit stands in each twice, by its two edges.
    UnitFinder, FinderRow {
        /// Unit of the entry of the x list: its pool slot + 1, which is the
        /// low 16 bits of Units.id.
        x_unit: u32,
        /// Left or right edge of that unit, in map pixels.
        x_edge: i32,
        /// Unit of the entry of the y list: its pool slot + 1.
        y_unit: u32,
        /// Top or bottom edge of that unit, in map pixels.
        y_edge: i32,
    }
);

table!(
    /// Every player's groups as the game keeps them, one row per unit, in the
    /// order of each group. Group N of 0..9 is number key N; the game keeps
    /// groups 10..17 itself, of earlier selections. A group changes the frame
    /// after the command that changed it, when the game runs its packet. A
    /// place that does not name a live unit (the unit died, or its slot holds
    /// a new unit) is left out, as the game leaves it out of a recall.
    Groups, GroupRow {
        /// Player id 0..7 whose group it is, as `PlayerSelections.player`.
        player: u8,
        /// Group number 0..17.
        group: u8,
        /// Unit id.
        unit: u64,
    }
);

table!(
    /// The map's 256 switches, one row each, as the triggers set and clear them.
    Switches, SwitchRow {
        /// Switch number 0..255.
        id: u8,
        /// 1 when the switch is set.
        set: u8,
    }
);

table!(
    /// The map's 255 locations, one row each. A trigger's Move Location action
    /// changes a location during the match. `TriggerConditions.location` and
    /// `TriggerActions.source_location` hold the location number plus one.
    Locations, LocationRow {
        /// Location number 0..254.
        id: u8,
        /// Left edge in map pixels.
        left: i32,
        /// Top edge in map pixels.
        top: i32,
        /// Right edge in map pixels.
        right: i32,
        /// Bottom edge in map pixels.
        bottom: i32,
        /// Map string number (from 1) of the location's name; 0 for none.
        name_string: u16,
        /// The location's flag word, as the game keeps it.
        flags: u16,
    }
);

table!(
    /// The path the game found for each unit that has one: one row per live
    /// unit with a path. A unit ordered to a place it cannot reach gets an end
    /// point that is a reachable place the game chose, not the place ordered.
    Paths, PathRow {
        /// Unit the path belongs to.
        unit: u64,
        /// Map pixel x the path starts at.
        start_x: i16,
        /// Map pixel y the path starts at.
        start_y: i16,
        /// Map pixel x of the next waypoint.
        next_x: i16,
        /// Map pixel y of the next waypoint.
        next_y: i16,
        /// Map pixel x of the path's end point.
        end_x: i16,
        /// Map pixel y of the path's end point.
        end_y: i16,
        /// Game frame the path was made.
        created_frame: u32,
        /// Waypoints of the path in `PathPoints`, at most 24.
        points: u8,
        /// Number of the waypoint the unit moves to now.
        current: u8,
    }
);

table!(
    /// The waypoints of every row of `Paths`, in the order of `Paths` and of
    /// each path.
    PathPoints, PathPointRow {
        /// Unit the path belongs to (`Paths.unit`).
        unit: u64,
        /// Waypoint number in its path, from 0.
        index: u8,
        /// Map pixel x of the waypoint.
        x: i16,
        /// Map pixel y of the waypoint.
        y: i16,
    }
);

table!(
    /// The buildings and resources the player saw that left sight, which the
    /// game draws under the fog of this player's screen, one row each in the
    /// game's list order. The game adds a row some frames after the unit leaves
    /// sight and removes it when the place is seen again.
    FogSprites, FogSpriteRow {
        /// Unit type of the building or resource.
        unit_type: u16,
        /// Sprite id of its picture (`Sprites.id`); 0 when the record's sprite
        /// is not in the sprite pool.
        sprite: u32,
        /// Player the picture's sprite belongs to.
        player: u8,
        /// Map pixel x of the picture.
        x: i16,
        /// Map pixel y of the picture.
        y: i16,
    }
);

table!(
    /// The units alive at the first frame of the match that the in-game DLL ran in, frame 0 unless the DLL was loaded
    /// into a running match, in the order of `Units` then; the same rows for every frame of the match. A frame of a game
    /// without the in-game DLL does not carry the source.
    InitialUnits, InitialUnitRow {
        /// Unit id (`Units.id`); the unit may be dead since.
        unit: u64,
        /// Unit type then (BWAPI UnitTypes numbering).
        unit_type: u16,
        /// Owning player id then.
        owner: u8,
        /// Center x in map pixels then.
        x: i16,
        /// Center y in map pixels then.
        y: i16,
        /// Hit points then, in 1/256 units.
        hit_points: i32,
        /// Remaining minerals or gas then; 0 for non-resource types.
        resources: u16,
    }
);

table!(
    /// How the match's turns travel and how long they take. The first row is the game itself, `local` 1; a relay that
    /// measures its slots adds a row for each other slot it names, in slot order. `turn_rate`, `latency`, `depth` and
    /// `depth_source` are known in every match; `link` is known with the in-game DLL, and the other columns come from the
    /// relay that carries the match's turns (a `[relay]` server in a game with code patches) and are unknown without
    /// one. Times are microseconds.
    Net, NetRow {
        /// The relay slot of the row: the game's network id of the player, or of the observer slot. Unknown in the
        /// game's own row when no relay carries the match.
        slot: u8,
        /// 1 in the game's own row, 0 in the row of another slot.
        local: u8,
        /// Turn rate the game was created with, as `Game.turn_rate`; 0 when the game picks it. The game's own row.
        turn_rate: u32,
        /// Raw latency setting of the game (0 low, 1 high, 2 extra high); the game's own row.
        latency: u8,
        /// The game's own row: how many turns ahead the game sends its own turns, and so how many turns a command
        /// waits before it runs.
        depth: u32,
        /// Where `depth` comes from: 0 the game's own rule (its latency setting), 1 a depth the relay directed, 2 the
        /// depth this game set (`SET_NET_DEPTH` or `[relay] depth`). The game's own row.
        depth_source: u8,
        /// The game's own row: 0 no relay carries the game's turns (none is configured, or this game cannot use it), 1
        /// connected to the relay, 2 not connected (not reached yet, or the connection ended): the game keeps trying
        /// and a network match waits, 3 the relay refused the running match, which waits and can only be left.
        /// Unknown in the rows of other slots, and in every row when the in-game DLL is not loaded.
        link: u8,
        /// The game's own row: how many times the connection to the relay was made again.
        reconnects: u32,
        /// The game's own row: turns sent to the relay that no step run holds yet.
        in_flight: u32,
        /// The game's own row: steps the match took from the relay.
        steps_run: u32,
        /// The game's own row: how many times the game stood still because the relay had not given the next step. The
        /// wait for the match's first step, which waits for every player to join, is not counted; a wait in the first
        /// seconds after it, while a slower game finishes loading, is.
        stalls: u32,
        /// The game's own row: the time of the finished waits added up.
        stall_us: u64,
        /// The game's own row: the length of the last finished wait; 0 if the game never waited.
        last_stall_us: u32,
        /// The game's own row: how long before the game asked for a step it was whole at the game, for the last step.
        /// Negative when the game had to wait for it: the wait began that long before the step came.
        slack_us: i32,
        /// The game's own row: the least `slack_us` of the match.
        slack_min_us: i32,
        /// The round trip between the slot and the relay: this game's own measurement in its own row, the slot's
        /// report to the relay in the others.
        rtt_us: u32,
        /// How late the slot's turn was at the relay: the time from the first turn of the slot's last whole step to
        /// the slot's own, so the latest slot has the largest value and the first has 0.
        late_us: u32,
        /// The relay's state of the slot: 0 absent (not yet in the match), 1 in, 2 left, 3 dropped (its connection did
        /// not come back in time).
        state: u8,
    }
);

tables! {
    PLAYERS players: Players,
    UNITS units: Units,
    UPGRADES upgrades: Upgrades,
    TECHS techs: Techs,
    UNIT_COUNTS unit_counts: UnitCounts,
    BULLETS bullets: Bullets,
    VISION vision: Vision,
    VIEWPORT viewport: Viewport,
    SELECTION selection: Selection,
    ORDERS orders: Orders,
    RENDER render: Render,
    GAME game: Game,
    FORCES forces: Forces,
    START_LOCATIONS start_locations: StartLocations,
    UNIT_AVAILABILITY unit_availability: UnitAvailability,
    PLAYER_SELECTIONS player_selections: PlayerSelections,
    REPLAY_HEADER replay_header: ReplayHeader,
    SPRITES sprites: Sprites,
    IMAGES images: Images,
    UNIT_FINDER unit_finder: UnitFinder,
    GROUPS groups: Groups,
    SWITCHES switches: Switches,
    LOCATIONS locations: Locations,
    PATHS paths: Paths,
    PATH_POINTS path_points: PathPoints,
    FOG_SPRITES fog_sprites: FogSprites,
    ;
    TERRAIN terrain: Terrain,
    WALKABILITY walkability: Walkability,
    REGIONS regions: Regions,
    REGION_NEIGHBORS region_neighbors: RegionNeighbors,
    SOUND_EFFECTS sound_effects: SoundEffects,
    DAT_UNITS dat_units: DatUnits,
    DAT_WEAPONS dat_weapons: DatWeapons,
    DAT_UPGRADES dat_upgrades: DatUpgrades,
    DAT_TECH dat_tech: DatTech,
    DAT_FLINGY dat_flingy: DatFlingy,
    DAT_SPRITES dat_sprites: DatSprites,
    DAT_IMAGES dat_images: DatImages,
    DAT_ORDERS dat_orders: DatOrders,
    TRIGGERS triggers: Triggers,
    TRIGGER_CONDITIONS trigger_conditions: TriggerConditions,
    TRIGGER_ACTIONS trigger_actions: TriggerActions,
    ;
    SLOT_PLAYERS slot_players: Players "One row for each of the game's 12 player slots, in slot order, `id` the slot (11 the neutral player's): the `PLAYERS` row of the player a slot holds, and for a slot no player holds the type, race, name and team the game's player table keeps there and the slot's own entries of the game's player tables. The masks name slots, every slot included. A slot the game's player table maps to no place has only its `id`.",
    SLOT_UPGRADES slot_upgrades: Upgrades "The `UPGRADES` rows of every player slot of `SLOT_PLAYERS`, `player` the slot.",
    SLOT_TECHS slot_techs: Techs "The `TECHS` rows of every player slot of `SLOT_PLAYERS`, `player` the slot.",
    SLOT_UNIT_AVAILABILITY slot_unit_availability: UnitAvailability "The `UNIT_AVAILABILITY` rows of every player slot of `SLOT_PLAYERS`, `player` the slot.",
    SLOT_UNIT_COUNTS slot_unit_counts: UnitCounts "The `UNIT_COUNTS` rows of every player slot of `SLOT_PLAYERS`, `player` the slot.",
    INITIAL_UNITS initial_units: InitialUnits "",
    NET net: Net "",
}
