//! Game events and sounds: what a session follows of the match without comparing the tables itself, the sounds it
//! plays beside the game's, and its rules on the game's own sounds.

use bwrapi_engine::events::{kind, GameEvent};

use crate::{invalid, platform, slice, write_prefix, BwrSession, BwrStatus, Extensible};

constants! {
    /// `BwrEvent.kind` values; a session follows kind `k` with bit `1 << k` of `bwr_events_subscribe`. Fields an event
    /// does not name hold their none: 0 for `unit` and `other_unit`, `UINT32_MAX` for `player`, `other_player` and
    /// `type_id`, 0 for `value` and `INT32_MIN` for `x` and `y`. A unit's event carries its `unit`, its owner in `player`,
    /// its type in `type_id` and its position in `x` and `y`. Units and players already there when a session starts to
    /// follow them, at a match's start or at its subscription, raise no event: it reads them from the tables once.
    /// - `MATCH_START`: The first frame of a match; `player` the local player.
    /// - `MATCH_END`: The game left the match; `type_id` the local player's last result as `Game.local_result` holds it
    ///   (1 victory, 2 defeat, 0 undecided), `game_frame` the match's last frame.
    /// - `PAUSE`: The game paused the match, or a replay stopped.
    /// - `RESUME`: The match runs again.
    /// - `PLAYER_LEFT`: `player` left the match (`Players.left_game`).
    /// - `PLAYER_RESULT`: The game set `player`'s victory byte to `value` (`Players.victory`: `BWR_VICTORY_WON`, or a
    ///   defeat of `BWR_VICTORY_DEFEATS`).
    /// - `REPLAY_SEEK`: A replay went back from frame `value` and plays again from frame `type_id`; units and players
    ///   start over as at a match's start.
    /// - `UNIT_CREATE`: A unit appeared: a unit trained or hatched, a building placed, an egg, a cocoon or a unit a
    ///   trigger made; `value` 1 when it came completed.
    /// - `UNIT_COMPLETE`: The unit's completed flag came on (`Units.completed`).
    /// - `UNIT_MORPH`: The unit changed its type to `type_id` from `value`: a larva to an egg, an egg to its unit, a
    ///   building to its next form, a siege tank sieging.
    /// - `UNIT_DESTROY`: The unit left the game's unit lists: it died, was cancelled or the game removed it (a drone that
    ///   becomes a building takes `UNIT_MORPH` instead); `other_player` the player that attacked it last as
    ///   `Units.last_attacker` held it (`UINT32_MAX` when nobody had).
    /// - `UNIT_OWNER`: The unit changed its owner to `player` from `other_player` (mind control, a trigger).
    /// - `UNIT_LOAD`: The unit went into `other_unit` (`Units.loaded`, `Units.transport`).
    /// - `UNIT_UNLOAD`: The unit left `other_unit`.
    /// - `UNIT_SHOW`: The game's screen came to draw the unit: its sprite is visible to the players whose sight the
    ///   screen shows (the local player and the players that share their vision with it (`Players.shared_vision`), or in
    ///   a replay and for an observer the players it shows, `Game.viewed_players`), and a cloaked or burrowed unit is
    ///   one of theirs or detected by one of them; a new unit drawn raises it right after its `UNIT_CREATE`.
    /// - `UNIT_HIDE`: The screen stopped drawing the unit; a unit that leaves raises `UNIT_DESTROY` alone.
    /// - `NUKE_DETECT`: A Ghost began to guide a nuke; `x` and `y` the target its order named, `INT32_MIN` when the
    ///   session saw no frame of that order.
    /// - `TRAIN_START`: `unit` put the unit type `type_id` at the end of its build queue (`Units.train_queue_*`): a unit
    ///   it trains, or the one it turns into (a larva's, a Hydralisk's or a Mutalisk's morph, carried on by its egg or
    ///   cocoon). A building in the queue is no training: the building a worker goes to build, an addon and a building's
    ///   next form come as `UNIT_CREATE`, `UNIT_MORPH` and `UNIT_COMPLETE` of the units they make.
    /// - `TRAIN_CANCEL`: The type `type_id` left `unit`'s build queue unfinished: cancelled, a cancelled egg or cocoon,
    ///   or its unit destroyed.
    /// - `TRAIN_COMPLETE`: The type `type_id` left the front of `unit`'s queue finished: `unit` became the type (an egg
    ///   or a cocoon hatched), a unit of the type and owner completed in the same frame, or the frames left had run out.
    /// - `RESEARCH_START`: `unit` began to research the tech `type_id`.
    /// - `RESEARCH_CANCEL`: `unit` stopped its research of `type_id` without the player having it.
    /// - `RESEARCH_COMPLETE`: `player` has the tech `type_id` now; `unit` the unit that researched it, 0 when no unit was
    ///   seen at it (a trigger gave it).
    /// - `UPGRADE_START`: `unit` began to upgrade `type_id`.
    /// - `UPGRADE_CANCEL`: `unit` stopped its upgrade of `type_id` without a new level.
    /// - `UPGRADE_COMPLETE`: `player` reached level `value` of the upgrade `type_id`; `unit` as `RESEARCH_COMPLETE`.
    /// - `UNDER_ATTACK`: The game marked the unit as attacked, as it does when it flashes the unit on the minimap and
    ///   sounds the attack alert of its owner (`Units.recently_attacked` came on); `other_player` the attacker. In a
    ///   match the game marks only the local player's units, when another player attacks them.
    /// - `MINIMAP_PING`: A player pinged the minimap at `x`, `y`; `player` the pinging player (`UINT32_MAX` when the
    ///   frame's players name no such storm id), `value` its storm id. Read from the match's recorded commands, so every
    ///   player's pings come, allies' or not.
    /// - `GAME_SOUND`: The game played its sound effect `type_id` (a row of `BWR_SOURCE_SOUND_EFFECTS`): its alerts,
    ///   unit voices and effects; `value` the volume it asked for in percent, `unit` the unit it played at, `x` and `y` the
    ///   position it named. It comes when the game calls its play function, before the rules of `bwr_sound_rule`; one
    ///   the game plays outside a match, in its menus, has `match_id` 0 and `game_frame` `UINT32_MAX`. Needs
    ///   `BWR_CAP_GAME_SOUNDS`.
    pub const EVENT_KINDS: [(&str, u32); 29] = [
        ("MATCH_START", kind::MATCH_START),
        ("MATCH_END", kind::MATCH_END),
        ("PAUSE", kind::PAUSE),
        ("RESUME", kind::RESUME),
        ("PLAYER_LEFT", kind::PLAYER_LEFT),
        ("PLAYER_RESULT", kind::PLAYER_RESULT),
        ("REPLAY_SEEK", kind::REPLAY_SEEK),
        ("UNIT_CREATE", kind::UNIT_CREATE),
        ("UNIT_COMPLETE", kind::UNIT_COMPLETE),
        ("UNIT_MORPH", kind::UNIT_MORPH),
        ("UNIT_DESTROY", kind::UNIT_DESTROY),
        ("UNIT_OWNER", kind::UNIT_OWNER),
        ("UNIT_LOAD", kind::UNIT_LOAD),
        ("UNIT_UNLOAD", kind::UNIT_UNLOAD),
        ("UNIT_SHOW", kind::UNIT_SHOW),
        ("UNIT_HIDE", kind::UNIT_HIDE),
        ("NUKE_DETECT", kind::NUKE_DETECT),
        ("TRAIN_START", kind::TRAIN_START),
        ("TRAIN_CANCEL", kind::TRAIN_CANCEL),
        ("TRAIN_COMPLETE", kind::TRAIN_COMPLETE),
        ("RESEARCH_START", kind::RESEARCH_START),
        ("RESEARCH_CANCEL", kind::RESEARCH_CANCEL),
        ("RESEARCH_COMPLETE", kind::RESEARCH_COMPLETE),
        ("UPGRADE_START", kind::UPGRADE_START),
        ("UPGRADE_CANCEL", kind::UPGRADE_CANCEL),
        ("UPGRADE_COMPLETE", kind::UPGRADE_COMPLETE),
        ("UNDER_ATTACK", kind::UNDER_ATTACK),
        ("MINIMAP_PING", kind::MINIMAP_PING),
        ("GAME_SOUND", kind::GAME_SOUND),
    ];
}

constants! {
    /// `bwr_sound_play` flags.
    /// - `LOOP`: The voice plays from its start again when it reaches its end, until `bwr_sound_stop`.
    pub const SOUND_FLAGS: [(&str, u32); 1] = [("LOOP", bwrapi_protocol::signals::play_flag::LOOP)];
}

constants! {
    /// `bwr_sound_rule` actions.
    /// - `NONE`: Clears the session's rule on the sound.
    /// - `MUTE`: The game plays nothing for the sound.
    /// - `VOLUME`: The game plays the sound at its volume times `value`.
    /// - `REPLACE`: The session's sound `sound` plays instead, at the game's volume for it times `value`.
    pub const SOUND_RULES: [(&str, u32); 4] = {
        use bwrapi_protocol::signals::rule_action::*;
        [("NONE", NONE), ("MUTE", MUTE), ("VOLUME", VOLUME), ("REPLACE", REPLACE)]
    };
}

abi_struct! {
    /// One game event, as `bwr_events_poll` writes it. What its fields hold depends on its `kind`; see the event kinds.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct BwrEvent {
        /// The bytes of the event `bwrapi.dll` wrote: its own `sizeof(BwrEvent)` (see `bwr_abi_version`).
        pub size: u32,
        /// `BWR_EVENT_*`.
        pub kind: u32,
        /// The match the event belongs to, as `BwrFrame.match_id` names it.
        pub match_id: u32,
        /// The game frame the event was seen at.
        pub game_frame: u32,
        /// The unit the event is of; 0 for none.
        pub unit: u64,
        /// A second unit: the transport of a load or unload; 0 for none.
        pub other_unit: u64,
        /// The player the event is of; `UINT32_MAX` for none.
        pub player: u32,
        /// A second player: the attacker, the former owner; `UINT32_MAX` for none.
        pub other_player: u32,
        /// A unit type, tech, upgrade or sound id, or a frame, as the kind says; `UINT32_MAX` for none.
        pub type_id: u32,
        /// A number the kind names; 0 for none.
        pub value: i32,
        /// Map pixel x; `INT32_MIN` for none.
        pub x: i32,
        /// Map pixel y; `INT32_MIN` for none.
        pub y: i32,
    }
}

extensible!(BwrEvent, y);

const _: () = assert!(std::mem::size_of::<BwrEvent>() == std::mem::size_of::<GameEvent>());

/// How many events a poll moves in one step.
const POLL_STEP: usize = 64;

export! {
    /// Follows the game events of the kinds whose bit `1 << BWR_EVENT_*` is set in `kinds`; 0 stops. The events come
    /// in the order the game frames show them, from the next frame the game steps, and `bwr_events_poll` takes them;
    /// `GAME_SOUND` alone comes when the game plays the sound, in the middle of a frame or in the menus, so it stands
    /// before the other events of the frame boundary that follows it. A change of kinds keeps the events already queued.
    ///
    /// The in-game DLL tells them at each frame boundary that steps a frame, before the frame callbacks: a frame
    /// callback of a `bwr_open_self` session polls the events of its own frame. It reads what they need with the read
    /// the boundary shares with the frames it publishes: the units for the unit, training and research kinds, their
    /// sprites and `Game` for `UNIT_SHOW` and `UNIT_HIDE`, `Players` for the player kinds and the pings, `Techs` and
    /// `Upgrades` for the research and upgrade kinds; while no session follows a kind it reads nothing for it.
    ///
    /// Works on a `bwr_open_self` session in a game running the frame hook and on a `bwr_open` session of a game
    /// running the in-game DLL (`BWR_CAP_EVENTS`). Fails with `BWR_INVALID` for a bit no kind sets, with
    /// `BWR_UNSUPPORTED` for `GAME_SOUND` without `BWR_CAP_GAME_SOUNDS`, with `BWR_NO_DLL` when the game runs no in-game
    /// DLL, with `BWR_FAILED` when there is no memory for the session's event line, and with `BWR_FAILED` or `BWR_GONE`
    /// when the game no longer takes the session's signals.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_events_subscribe(session: *mut BwrSession, kinds: u64) -> BwrStatus {
        crate::guarded(session, |session| {
            if kinds & !bwrapi_engine::events::KINDS != 0 {
                return invalid(session, "kinds has a bit no BWR_EVENT_ kind sets");
            }
            platform::events_subscribe(session, kinds)
        })
    }
}

export! {
    /// Takes the events queued for `session` since its last poll, oldest first: writes up to `capacity` of them to
    /// `events`, each `event_size` bytes (the caller's `sizeof(BwrEvent)`, see `bwr_abi_version`), their count to
    /// `*out_count` and to `*out_lost` the count of events lost before them. The queue holds the last 1024 events; the
    /// older ones are lost when the session does not poll in time. A session that lost events (`*out_lost` above 0) reads
    /// the tables of a frame again for what they told, as at its subscription. A session that follows no kind reads none.
    ///
    /// Fails with `BWR_INVALID` when `events` is NULL or `event_size` is below the `BwrEvent` of ABI 1.0 with a `capacity`
    /// above 0, or an out pointer is NULL, and as `bwr_events_subscribe` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `events` is NULL or valid for `capacity * event_size` bytes of
    /// writes; `out_count` and `out_lost` for one write each.
    pub unsafe extern "C" fn bwr_events_poll(
        session: *mut BwrSession,
        events: *mut BwrEvent,
        event_size: u32,
        capacity: u32,
        out_count: *mut u32,
        out_lost: *mut u64,
    ) -> BwrStatus {
        crate::guarded(session, |session| {
            if out_count.is_null() || out_lost.is_null() {
                return invalid(session, "out_count and out_lost must not be NULL");
            }
            *out_count = 0;
            *out_lost = 0;
            if events.is_null() && capacity != 0 {
                return invalid(session, "events is NULL with a capacity above 0");
            }
            if capacity != 0 && (event_size as usize) < <BwrEvent as Extensible>::MIN_SIZE {
                return invalid(session, "event_size is below the BwrEvent of ABI 1.0: set it to sizeof(BwrEvent)");
            }
            let mut step = [GameEvent::default(); POLL_STEP];
            let capacity = capacity as usize;
            let mut count = 0;
            loop {
                let asked = (capacity - count).min(POLL_STEP);
                let (taken, lost) = match platform::events_poll(session, &mut step[..asked]) {
                    Ok(taken) => taken,
                    Err(status) if count == 0 => return status,
                    Err(_) => break,
                };
                for (index, event) in step[..taken].iter().enumerate() {
                    // `BwrEvent` and `GameEvent` have one layout, checked beside `BwrEvent`.
                    let mut event = std::mem::transmute::<GameEvent, BwrEvent>(*event);
                    event.size = (event_size as usize).min(std::mem::size_of::<BwrEvent>()) as u32;
                    write_prefix(events.cast::<u8>().add((count + index) * event_size as usize), event_size as usize, &event);
                }
                count += taken;
                *out_lost += lost;
                if taken < asked || count == capacity {
                    break;
                }
            }
            *out_count = count as u32;
            BwrStatus::Ok
        })
    }
}

export! {
    /// Sets the session's sound `sound` (above 0) to the WAV file of `bytes` bytes at `data`, which the call copies; NULL
    /// with 0 bytes drops it, and voices that play it play on. A WAV file holds integer PCM of 8, 16, 24 or 32 bits or
    /// 32-bit float samples, one or more channels at any rate; the first two channels play left and right, one channel
    /// plays on both. The in-game DLL keeps the file's own samples, so a sound takes no more memory than its file, and a
    /// voice reads them at the file's rate. A session of another process hands the file over in shared memory once;
    /// plays name it by its number.
    ///
    /// Fails with `BWR_INVALID` for a `sound` of 0, a NULL `data` with `bytes` above 0 or a file that is
    /// no such WAV file (the message says why), with `BWR_FAILED` when there is no memory for its copy, and as
    /// `bwr_events_subscribe` does when the game cannot be reached (`BWR_CAP_SOUND`). A session holds any number of sounds.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `data` is NULL or valid for `bytes` bytes of reads.
    pub unsafe extern "C" fn bwr_sound_set(session: *mut BwrSession, sound: u32, data: *const u8, bytes: u32) -> BwrStatus {
        crate::guarded(session, |session| {
            if sound == 0 {
                return invalid(session, "sound must be above 0");
            }
            if data.is_null() && bytes != 0 {
                return invalid(session, "data is NULL with bytes above 0");
            }
            platform::sound_set(session, sound, (!data.is_null()).then(|| slice(data, bytes as usize)))
        })
    }
}

export! {
    /// Plays the session's sound `sound` as a new voice, at `volume` (1 the file's own level) panned by `pan` from -1
    /// (left) to 1 (right), with the `BWR_SOUND_FLAG_*` `flags`, and writes the voice's number (1 to `UINT32_MAX - 1`) to
    /// `*out_voice` unless it is NULL. The voices of every session mix into one output of the in-game DLL beside the game's own sounds, at the
    /// game's effect volume: silent while the game's sound or its effects are off in its settings, and while the game's
    /// window is in the background unless the game plays sound there. 64 voices play at once; a new one stops the
    /// oldest. Voices overlap; each plays to its end, or until `bwr_sound_stop`.
    ///
    /// The call returns at once; a `bwr_open` session queues the play to the in-game DLL, and its voices are numbered by
    /// the session. The DLL's sound thread opens the system's output device itself and asks again every two seconds while
    /// the system gives none; until then the voices that end on their own are dropped. Fails with `BWR_INVALID` for a
    /// sound the session did not set, a `volume` below 0 or not finite, a `pan` outside -1 to 1 or a flag no
    /// `BWR_SOUND_FLAG_*` sets, with `BWR_FAILED` when the DLL could not start its sound thread, and as
    /// `bwr_events_subscribe` does when the game cannot be reached.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`; `out_voice` is NULL or valid for one write.
    pub unsafe extern "C" fn bwr_sound_play(
        session: *mut BwrSession,
        sound: u32,
        volume: f32,
        pan: f32,
        #[csharp = "BwrSoundFlags flags"] flags: u32,
        out_voice: *mut u32,
    ) -> BwrStatus {
        crate::guarded(session, |session| {
            if !(volume.is_finite() && volume >= 0.0) {
                return invalid(session, "volume must be a finite number of 0 or more");
            }
            if !(-1.0..=1.0).contains(&pan) {
                return invalid(session, "pan must lie from -1 to 1");
            }
            if flags & !named!(SOUND_FLAGS, "LOOP") != 0 {
                return invalid(session, "flags has a bit no BWR_SOUND_FLAG_ sets");
            }
            match platform::sound_play(session, sound, volume, pan, flags) {
                Ok(voice) => {
                    if !out_voice.is_null() {
                        *out_voice = voice;
                    }
                    BwrStatus::Ok
                }
                Err(status) => status,
            }
        })
    }
}

export! {
    /// Stops the session's voice `voice` (a number `bwr_sound_play` gave, from 1 on), or every voice of the session for
    /// `UINT32_MAX`. A voice that ended already is no error. Closing the session stops its voices. Fails with
    /// `BWR_INVALID` for a `voice` of 0, which names no voice.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_sound_stop(session: *mut BwrSession, voice: u32) -> BwrStatus {
        crate::guarded(session, |session| {
            if voice == 0 {
                return invalid(session, "voice 0 names no voice: UINT32_MAX stops every voice of the session");
            }
            platform::sound_stop(session, voice)
        })
    }
}

export! {
    /// Sets the session's rule on the game's own sound effect `game_sound` (a row of `BWR_SOURCE_SOUND_EFFECTS`, such as
    /// an alert or a unit voice): `BWR_SOUND_RULE_*` `action`, with `value` the volume factor of `VOLUME` and `REPLACE`
    /// and `sound` the session's sound of `REPLACE`. The game's every call to play the sound follows the rule, the
    /// sounds of `BWR_COMMAND_PLAY_SOUND` too; the rule set last on a sound, of any session, wins, and closing the session
    /// takes its rules out. `GAME_SOUND` events tell which sounds the game plays.
    ///
    /// Needs a game whose play function the in-game DLL detoured at its install, where the game's code takes its patches
    /// (`BWR_CAP_GAME_SOUNDS`). Fails with `BWR_UNSUPPORTED` without it, with
    /// `BWR_INVALID` for an action no `BWR_SOUND_RULE_*` names, a `value` below 0 or not finite, or a `REPLACE` sound the
    /// session did not set, and as `bwr_events_subscribe` does when the game cannot be reached. A session sets a rule on
    /// any number of game sounds.
    ///
    /// # Safety
    /// `session` is from `bwr_open` or `bwr_open_self`.
    pub unsafe extern "C" fn bwr_sound_rule(
        session: *mut BwrSession,
        game_sound: u32,
        #[csharp = "BwrSoundRule action"] action: u32,
        value: f32,
        sound: u32,
    ) -> BwrStatus {
        crate::guarded(session, |session| {
            if !SOUND_RULES.entries.iter().any(|(_, known)| *known == action) {
                return invalid(session, "action is no BWR_SOUND_RULE_ value");
            }
            if !(value.is_finite() && value >= 0.0) {
                return invalid(session, "value must be a finite number of 0 or more");
            }
            platform::sound_rule(session, bwrapi_protocol::signals::RuleEntry { game_sound, action, value, sound })
        })
    }
}
