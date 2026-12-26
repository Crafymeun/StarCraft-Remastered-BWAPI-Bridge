//! The event and sound calls: a `bwr_open_self` session reaches the in-game DLL of its own process, a `bwr_open`
//! session the signal block the game's DLL shares (`bwrapi_client::Signals`).

#[cfg(windows)]
pub(crate) use windows::*;

#[cfg(not(windows))]
pub(crate) use other::*;

#[cfg(windows)]
mod windows {
    use std::sync::Arc;

    use bwrapi_client::{SignalError, Signals, SignalsError};
    use bwrapi_engine::events::{bit, kind, GameEvent};
    use bwrapi_game::{EventQueue, SoundRule};
    use bwrapi_protocol::signals::{rule_action, LineReader, RuleEntry};
    use bwrapi_protocol::status::{feature, GameStatus};

    use super::super::outside::{install_failed, not_posted, OTHER_BUILD};
    use crate::{fail, invalid, require_running, BwrSession, BwrStatus};

    /// What a session holds of events and sounds: the place of another process's game, or the queue of its own.
    #[derive(Default)]
    pub(crate) struct SignalLink {
        remote: Option<Signals>,
        own: Option<(Arc<EventQueue>, LineReader)>,
        /// The owner the session's events and sounds go by in the in-game DLL of this process; 0 before it used them.
        owner: usize,
    }

    impl Drop for SignalLink {
        fn drop(&mut self) {
            if self.owner != 0 {
                bwrapi_game::remove_events(self.owner);
                bwrapi_game::remove_sounds(self.owner);
            }
        }
    }

    /// The session's address keys its events and sounds in this process.
    fn owner(session: &mut BwrSession) -> usize {
        let owner = session as *const BwrSession as usize;
        session.link.signals.owner = owner;
        owner
    }

    fn remote(session: &mut BwrSession) -> Result<&mut Signals, BwrStatus> {
        require_running(session)?;
        if session.link.signals.remote.is_none() {
            let pid = session.link.pid;
            match Signals::open(pid) {
                Ok(signals) => session.link.signals.remote = Some(signals),
                Err(error) => {
                    if let Some(status) = install_failed(session) {
                        return Err(status);
                    }
                    let (status, text) = match error {
                        SignalsError::OtherBuild => (BwrStatus::NoDll, OTHER_BUILD),
                        SignalsError::NoDll if bwrapi_client::other_build(pid) => (BwrStatus::NoDll, OTHER_BUILD),
                        SignalsError::NoDll => (BwrStatus::NoDll, "this game runs no in-game DLL: inject bwrapi.dll for its events and sounds"),
                        SignalsError::Memory => (BwrStatus::Failed, "not enough memory for the session's event line"),
                    };
                    return Err(fail(session, status, text));
                }
            }
        }
        Ok(session.link.signals.remote.as_mut().expect("opened above"))
    }

    /// What a signal that did not go says.
    fn signal_failed(session: &mut BwrSession, error: SignalError) -> BwrStatus {
        match error {
            SignalError::Invalid(text) => invalid(session, text),
            SignalError::Memory(text) => fail(session, BwrStatus::Failed, text),
            SignalError::NotSent => not_posted(session, "the game no longer takes the session's signals: its in-game DLL stopped".to_owned()),
        }
    }

    fn game_sounds(session: &mut BwrSession) -> Result<(), BwrStatus> {
        let possible = GameStatus::open(session.link.pid).is_some_and(|status| status.features & feature::GAME_SOUNDS != 0);
        if possible {
            Ok(())
        } else {
            Err(fail(session, BwrStatus::Unsupported, "this game takes no code patches, so its own sounds cannot be followed or changed"))
        }
    }

    fn self_hook(session: &mut BwrSession) -> Result<(), BwrStatus> {
        if bwrapi_game::frame_hook_installed() {
            Ok(())
        } else {
            Err(fail(session, BwrStatus::Unsupported, "this process runs no frame hook"))
        }
    }

    pub(crate) fn events_subscribe(session: &mut BwrSession, mask: u64) -> BwrStatus {
        if !session.is_self {
            if mask & bit(kind::GAME_SOUND) != 0 {
                if let Err(status) = game_sounds(session) {
                    return status;
                }
            }
            return match remote(session).map(|signals| signals.subscribe(mask)) {
                Ok(Ok(())) => BwrStatus::Ok,
                Ok(Err(error)) => signal_failed(session, error),
                Err(status) => status,
            };
        }
        if let Err(status) = self_hook(session) {
            return status;
        }
        let owner = owner(session);
        match bwrapi_game::set_events(owner, mask) {
            Ok(Some(queue)) => {
                let link = &mut session.link.signals;
                if link.own.as_ref().is_none_or(|(own, _)| !Arc::ptr_eq(own, &queue)) {
                    link.own = Some((Arc::clone(&queue), queue.reader()));
                }
                BwrStatus::Ok
            }
            Ok(None) => {
                session.link.signals.own = None;
                BwrStatus::Ok
            }
            Err(text) => fail(session, BwrStatus::Unsupported, text),
        }
    }

    pub(crate) fn events_poll(session: &mut BwrSession, out: &mut [GameEvent]) -> Result<(usize, u64), BwrStatus> {
        if session.is_self {
            return Ok(match session.link.signals.own.as_mut() {
                Some((queue, reader)) => queue.read(reader, out),
                None => (0, 0),
            });
        }
        if session.link.signals.remote.is_none() {
            return Ok((0, 0));
        }
        Ok(remote(session)?.poll(out))
    }

    pub(crate) fn sound_set(session: &mut BwrSession, sound: u32, data: Option<&[u8]>) -> BwrStatus {
        if !session.is_self {
            return match remote(session).map(|signals| signals.sound(sound, data)) {
                Ok(Ok(())) => BwrStatus::Ok,
                Ok(Err(error)) => signal_failed(session, error),
                Err(status) => status,
            };
        }
        if let Err(status) = self_hook(session) {
            return status;
        }
        let owner = owner(session);
        match bwrapi_game::set_sound(owner, sound, data) {
            Ok(()) => BwrStatus::Ok,
            Err(bwrapi_game::SoundError::Invalid(text)) => invalid(session, text),
            Err(bwrapi_game::SoundError::Memory(text)) => fail(session, BwrStatus::Failed, text),
        }
    }

    pub(crate) fn sound_play(session: &mut BwrSession, sound: u32, volume: f32, pan: f32, flags: u32) -> Result<u32, BwrStatus> {
        let looped = flags & bwrapi_protocol::signals::play_flag::LOOP != 0;
        if !session.is_self {
            return match remote(session)?.play(sound, volume, pan, flags) {
                Ok(voice) => Ok(voice),
                Err(error) => Err(signal_failed(session, error)),
            };
        }
        self_hook(session)?;
        let owner = owner(session);
        if !bwrapi_game::has_sound(owner, sound) {
            return Err(invalid(session, "the session has no sound of that number"));
        }
        bwrapi_game::play_sound(owner, sound, volume, pan, looped).map_err(|text| fail(session, BwrStatus::Failed, text))
    }

    pub(crate) fn sound_stop(session: &mut BwrSession, voice: u32) -> BwrStatus {
        if !session.is_self && session.link.signals.remote.is_none() {
            return BwrStatus::Ok;
        }
        if !session.is_self {
            return match remote(session).map(|signals| signals.stop(voice)) {
                Ok(Ok(())) => BwrStatus::Ok,
                Ok(Err(error)) => signal_failed(session, error),
                Err(status) => status,
            };
        }
        let owner = owner(session);
        bwrapi_game::stop_sound(owner, voice);
        BwrStatus::Ok
    }

    pub(crate) fn sound_rule(session: &mut BwrSession, entry: RuleEntry) -> BwrStatus {
        if !session.is_self {
            if let Err(status) = game_sounds(session) {
                return status;
            }
            let signals = match remote(session) {
                Ok(signals) => signals,
                Err(status) => return status,
            };
            if entry.action == rule_action::REPLACE && !signals.has_sound(entry.sound) {
                return invalid(session, "the session has no sound of that number to play instead");
            }
            return match signals.rule(entry) {
                Ok(()) => BwrStatus::Ok,
                Err(error) => signal_failed(session, error),
            };
        }
        if let Err(status) = self_hook(session) {
            return status;
        }
        let owner = owner(session);
        let rule = match entry.action {
            rule_action::MUTE => Some(SoundRule::Mute),
            rule_action::VOLUME => Some(SoundRule::Volume(entry.value)),
            rule_action::REPLACE if !bwrapi_game::has_sound(owner, entry.sound) => {
                return invalid(session, "the session has no sound of that number to play instead");
            }
            rule_action::REPLACE => Some(SoundRule::Replace { sound: entry.sound, volume: entry.value }),
            _ => None,
        };
        match bwrapi_game::set_sound_rule(owner, entry.game_sound, rule) {
            Ok(()) => BwrStatus::Ok,
            Err(text) => fail(session, BwrStatus::Unsupported, text),
        }
    }
}

#[cfg(not(windows))]
mod other {
    use bwrapi_engine::events::GameEvent;
    use bwrapi_protocol::signals::RuleEntry;

    use crate::{BwrSession, BwrStatus};

    fn unsupported(session: &mut BwrSession) -> BwrStatus {
        crate::fail(session, BwrStatus::Unsupported, "the game and its in-game DLL run on Windows only")
    }

    pub(crate) fn events_subscribe(session: &mut BwrSession, _mask: u64) -> BwrStatus {
        unsupported(session)
    }

    pub(crate) fn events_poll(session: &mut BwrSession, _out: &mut [GameEvent]) -> Result<(usize, u64), BwrStatus> {
        Err(unsupported(session))
    }

    pub(crate) fn sound_set(session: &mut BwrSession, _sound: u32, _data: Option<&[u8]>) -> BwrStatus {
        unsupported(session)
    }

    pub(crate) fn sound_play(session: &mut BwrSession, _sound: u32, _volume: f32, _pan: f32, _flags: u32) -> Result<u32, BwrStatus> {
        Err(unsupported(session))
    }

    pub(crate) fn sound_stop(session: &mut BwrSession, _voice: u32) -> BwrStatus {
        unsupported(session)
    }

    pub(crate) fn sound_rule(session: &mut BwrSession, _entry: RuleEntry) -> BwrStatus {
        unsupported(session)
    }
}
