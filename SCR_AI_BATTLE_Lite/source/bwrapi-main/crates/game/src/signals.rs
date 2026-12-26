//! The in-game DLL's side of the signals of sessions of other processes: a thread takes them from the game's signal
//! mailslot and passes what each session names, under an owner of its own, to where the game's own sessions put theirs:
//! the event kinds it follows, into its line, the sounds it handed over, its rules on the game's sounds and its plays.
//! The session's end, or its process's, takes them out again.

use std::collections::HashMap;
use std::mem::size_of;
use std::ptr::null;
use std::sync::atomic::Ordering::Release;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use bwrapi_protocol::mailslot::Inbox;
use bwrapi_protocol::mapping::{create_view, open_view, View};
use bwrapi_protocol::names::{signals_line_name, signals_mailslot_name, signals_name, signals_sound_name, signals_wake_name};
use bwrapi_protocol::signals::{play_flag, rule_action, signal, EventLine, Signal, SignalBlock, SIGNALS_VERSION, SOUND_DATA};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Memory::{FILE_MAP_ALL_ACCESS, FILE_MAP_READ};
use windows_sys::Win32::System::Threading::{CreateEventW, GetCurrentProcessId, WaitForSingleObject};

use crate::sound::{self, Rule};

static STARTED: OnceLock<bool> = OnceLock::new();
/// A look even without a wake, for the sessions whose process ended without closing them.
const LOOK_EVERY_MS: u32 = 100;
const GONE_EVERY: Duration = Duration::from_secs(1);

/// Makes the block and the mailslot and starts the thread that serves them, once per process.
pub(crate) fn start() -> bool {
    *STARTED.get_or_init(make)
}

fn make() -> bool {
    let pid = unsafe { GetCurrentProcessId() };
    let Some(view) = create_view(&signals_name(pid), size_of::<SignalBlock>()) else { return false };
    let block: &'static SignalBlock = unsafe { &*view.view.Value.cast::<SignalBlock>() };
    let Some(inbox) = Inbox::create(&signals_mailslot_name(pid)) else { return false };
    let wake = unsafe { CreateEventW(null(), 0, 0, signals_wake_name(pid).as_ptr()) };
    if wake == 0 {
        return false;
    }
    std::mem::forget(view);
    block.version.store(SIGNALS_VERSION, Release);
    let wake = wake as usize;
    std::thread::Builder::new().name("bwrapi-signals".to_owned()).spawn(move || serve(&inbox, wake as HANDLE)).is_ok()
}

pub(crate) fn started() -> bool {
    STARTED.get().copied().unwrap_or(false)
}

fn serve(inbox: &Inbox, wake: HANDLE) {
    let mut sessions = Sessions::default();
    loop {
        unsafe { WaitForSingleObject(wake, LOOK_EVERY_MS) };
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sessions.look(inbox)));
    }
}

#[derive(Default)]
struct Sessions {
    held: HashMap<(u64, u64), Held>,
    looked_at: Option<Instant>,
}

impl Sessions {
    fn look(&mut self, inbox: &Inbox) {
        while let Some(message) = inbox.take() {
            if let Some(signal) = Signal::of(&message) {
                self.take(&signal);
            }
        }
        if self.looked_at.is_none_or(|at| at.elapsed() >= GONE_EVERY) {
            self.looked_at = Some(Instant::now());
            self.end_gone();
        }
    }

    fn end_gone(&mut self) {
        let gone: Vec<(u64, u64)> = self.held.keys().filter(|(holder, _)| bwrapi_protocol::owner::gone(*holder)).copied().collect();
        for key in gone {
            if let Some(held) = self.held.remove(&key) {
                held.end();
            }
        }
    }

    fn take(&mut self, signal: &Signal) {
        let key = (signal.owner, signal.session);
        if signal.kind == signal::OPEN {
            if let Some(held) = Held::open(signal.owner, signal.session) {
                if let Some(old) = self.held.insert(key, held) {
                    old.end();
                }
            }
            return;
        }
        if signal.kind == signal::CLOSE {
            if let Some(held) = self.held.remove(&key) {
                held.end();
            }
            return;
        }
        let Some(held) = self.held.get(&key) else { return };
        let owner = held.owner();
        match signal.kind {
            signal::EVENTS => {
                crate::events::set_shared(owner, signal.mask, held.line);
            }
            signal::SOUND if signal.bytes == 0 => {
                let _ = sound::set_sound(owner, signal.number, None);
            }
            signal::SOUND => {
                if let Some(bytes) = read_sound(signal.owner as u32, signal.token, signal.bytes) {
                    let _ = sound::set_sound(owner, signal.number, Some(&bytes));
                }
            }
            signal::RULE => {
                let _ = sound::set_rule(owner, signal.number, rule_of(signal));
            }
            signal::PLAY => {
                let looped = signal.flags & play_flag::LOOP != 0;
                let _ = sound::play(owner, signal.sound, signal.value, signal.pan, looped, Some(signal.voice));
            }
            signal::STOP => sound::stop(owner, signal.voice),
            _ => {}
        }
    }
}

/// A session of another process.
struct Held {
    /// The owner its events, sounds and rules go by in this process: the address of a box it holds.
    key: Box<u64>,
    _view: View,
    /// The session's line, mapped while it is held; the events stop writing to it before it goes.
    line: &'static EventLine,
}

impl Held {
    fn open(holder: u64, session: u64) -> Option<Self> {
        let pid = unsafe { GetCurrentProcessId() };
        let view = open_view(&signals_line_name(pid, holder as u32, session), FILE_MAP_ALL_ACCESS, size_of::<EventLine>())
            .filter(|view| view.len >= size_of::<EventLine>())?;
        let line = unsafe { &*view.view.Value.cast::<EventLine>() };
        Some(Self { key: Box::new(0), _view: view, line })
    }

    fn owner(&self) -> usize {
        std::ptr::addr_of!(*self.key) as usize
    }

    fn end(self) {
        crate::events::remove(self.owner());
        sound::remove(self.owner());
    }
}

/// The bytes of a sound a holder handed over; `None` when its mapping is gone or holds another length.
fn read_sound(holder: u32, token: u32, bytes: u32) -> Option<Vec<u8>> {
    let pid = unsafe { GetCurrentProcessId() };
    let length = bytes as usize;
    let view = open_view(&signals_sound_name(pid, holder, token), FILE_MAP_READ, SOUND_DATA.checked_add(length)?)
        .filter(|view| view.len >= SOUND_DATA + length)?;
    let base = view.view.Value.cast::<u8>().cast_const();
    unsafe { (base.cast::<u64>().read() == length as u64).then(|| std::slice::from_raw_parts(base.add(SOUND_DATA), length).to_vec()) }
}

fn rule_of(signal: &Signal) -> Option<Rule> {
    match signal.action {
        rule_action::MUTE => Some(Rule::Mute),
        rule_action::VOLUME => Some(Rule::Volume(signal.value)),
        rule_action::REPLACE => Some(Rule::Replace { sound: signal.sound, volume: signal.value }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_engine::events::{bit, kind, GameEvent};

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// One test: the mailslot is per process.
    #[test]
    fn a_session_of_another_process_follows_its_kinds_and_hands_over_its_sounds_until_it_closes() {
        use bwrapi_client::SignalError;
        const NUMBER: u32 = 0x7777;
        assert!(start());
        let mut session = bwrapi_client::Signals::open(std::process::id()).expect("a session");
        session.subscribe(bit(kind::PLAYER_LEFT) | bit(kind::UNIT_CREATE)).unwrap();
        assert_eq!(session.sound(NUMBER, Some(b"RIFF")), Err(SignalError::Invalid("the sound is no RIFF WAVE file")));
        for number in 0..300 {
            session.sound(NUMBER + number, Some(&crate::sound::tests::mono_wav())).unwrap();
        }
        assert_eq!(session.play(NUMBER - 1, 1.0, 0.0, 0), Err(SignalError::Invalid("the session has no sound of that number")));
        wait_until("the DLL took the kinds and every sound", || {
            crate::events::wants(kind::PLAYER_LEFT) && (0..300).all(|number| crate::sound::owners_of(NUMBER + number) == 1)
        });

        crate::events::deliver(&[
            GameEvent::new(kind::PLAYER_LEFT, 1, 1),
            GameEvent::new(kind::MATCH_START, 1, 2),
            GameEvent::new(kind::UNIT_CREATE, 1, 3),
        ]);
        let mut out = [GameEvent::default(); 8];
        let (count, lost) = session.poll(&mut out);
        assert_eq!((count, lost), (2, 0));
        assert_eq!([out[0].kind, out[1].kind], [kind::PLAYER_LEFT, kind::UNIT_CREATE]);
        assert_eq!(session.poll(&mut out), (0, 0));

        session.sound(NUMBER, None).unwrap();
        wait_until("the DLL dropped the sound", || crate::sound::owners_of(NUMBER) == 0);
        session.sound(NUMBER, Some(&crate::sound::tests::mono_wav())).unwrap();
        wait_until("the DLL took the sound again", || crate::sound::owners_of(NUMBER) == 1);
        drop(session);
        wait_until("the session's end took out its kinds and sounds", || {
            !crate::events::wants(kind::PLAYER_LEFT) && crate::sound::owners_of(NUMBER) == 0
        });
    }

    #[test]
    fn a_session_whose_process_ended_without_closing_it_ends() {
        let pid = std::process::id();
        let gone = bwrapi_protocol::owner::this_process() ^ 1 << 32;
        let _line = bwrapi_protocol::mapping::create_new_view(&signals_line_name(pid, gone as u32, u64::MAX), size_of::<EventLine>()).unwrap();
        let mut sessions = Sessions::default();
        sessions.take(&Signal { kind: signal::OPEN, owner: gone, session: u64::MAX, ..Signal::default() });
        sessions.take(&Signal { kind: signal::EVENTS, owner: gone, session: u64::MAX, mask: bit(kind::UNIT_OWNER), ..Signal::default() });
        assert!(crate::events::wants(kind::UNIT_OWNER));
        sessions.end_gone();
        assert!(!crate::events::wants(kind::UNIT_OWNER));
        assert!(sessions.held.is_empty());
    }

    #[test]
    fn a_sound_mapping_of_another_length_is_not_read() {
        let holder = 0x7fff_0001;
        let pid = unsafe { GetCurrentProcessId() };
        let view = create_view(&signals_sound_name(pid, holder, 5), SOUND_DATA + 8).unwrap();
        unsafe { view.view.Value.cast::<u64>().write(8) };
        assert_eq!(read_sound(holder, 5, 8).map(|bytes| bytes.len()), Some(8));
        assert_eq!(read_sound(holder, 5, 4), None);
        assert_eq!(read_sound(holder, 5, u32::MAX), None);
    }
}
