//! A session's side of the signals a game's in-game DLL takes: the line it reads the events of the kinds it follows from,
//! the sounds it hands over in mappings of its own, its rules on the game's sounds, and its plays, all sent as signals
//! to the game's signal mailslot.

use std::mem::size_of;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::{Acquire, Relaxed};

use bwrapi_engine::events::GameEvent;
use bwrapi_protocol::mailslot::Outbox;
use bwrapi_protocol::mapping::{create_new_view, open_view, View};
use bwrapi_protocol::names::{signals_line_name, signals_mailslot_name, signals_name, signals_sound_name, signals_wake_name};
use bwrapi_protocol::owner::this_process;
use bwrapi_protocol::signals::{signal, EventLine, LineReader, RuleEntry, Signal, SignalBlock, SIGNALS_VERSION, SOUND_DATA};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Memory::FILE_MAP_READ;
use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};

#[derive(Debug, PartialEq, Eq)]
pub enum SignalsError {
    /// The game runs no in-game DLL that takes signals.
    NoDll,
    /// Its in-game DLL is of another build.
    OtherBuild,
    /// The system had no memory for the session's line.
    Memory,
}

/// Why a signal of a session did not go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalError {
    /// What the call names is not what it takes.
    Invalid(&'static str),
    /// The system had no memory for a copy of the sound.
    Memory(&'static str),
    /// The game no longer takes signals: its in-game DLL stopped, or the game exited.
    NotSent,
}

struct Handed {
    number: u32,
    _bytes: View,
}

pub struct Signals {
    pid: u32,
    session: u64,
    outbox: Outbox,
    wake: HANDLE,
    line: View,
    reader: LineReader,
    sounds: Vec<Handed>,
    next_voice: u32,
    following: bool,
}

// The line is shared memory reached through its atomics, and the event handle any thread may use.
unsafe impl Send for Signals {}

static SESSIONS: AtomicU64 = AtomicU64::new(0);
static TOKEN: AtomicU32 = AtomicU32::new(0);

fn token() -> u32 {
    loop {
        let token = TOKEN.fetch_add(1, Relaxed).wrapping_add(1);
        if token != 0 {
            return token;
        }
    }
}

impl Signals {
    pub fn open(pid: u32) -> Result<Self, SignalsError> {
        let block = open_view(&signals_name(pid), FILE_MAP_READ, size_of::<SignalBlock>()).ok_or(SignalsError::NoDll)?;
        if unsafe { &*block.view.Value.cast::<SignalBlock>() }.version.load(Acquire) != SIGNALS_VERSION {
            return Err(SignalsError::OtherBuild);
        }
        let outbox = Outbox::open(&signals_mailslot_name(pid)).ok_or(SignalsError::NoDll)?;
        let session = SESSIONS.fetch_add(1, Relaxed);
        let line = create_new_view(&signals_line_name(pid, this_process() as u32, session), size_of::<EventLine>()).ok_or(SignalsError::Memory)?;
        let wake = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, signals_wake_name(pid).as_ptr()) };
        if wake == 0 {
            return Err(SignalsError::NoDll);
        }
        let reader = LineReader::new(unsafe { &*line.view.Value.cast::<EventLine>() });
        let signals = Self { pid, session, outbox, wake, line, reader, sounds: Vec::new(), next_voice: 0, following: false };
        signals.send(Signal { kind: signal::OPEN, ..Signal::default() }).map_err(|_| SignalsError::NoDll)?;
        Ok(signals)
    }

    fn line(&self) -> &EventLine {
        unsafe { &*self.line.view.Value.cast::<EventLine>() }
    }

    fn send(&self, signal: Signal) -> Result<(), SignalError> {
        let signal = Signal { owner: this_process(), session: self.session, ..signal };
        if !self.outbox.send(&signal.bytes()) {
            return Err(SignalError::NotSent);
        }
        unsafe { SetEvent(self.wake) };
        Ok(())
    }

    /// Follows the kinds of `mask` from now on; the line keeps what it held.
    pub fn subscribe(&mut self, mask: u64) -> Result<(), SignalError> {
        self.send(Signal { kind: signal::EVENTS, mask, ..Signal::default() })?;
        if !self.following && mask != 0 {
            self.reader = LineReader::new(self.line());
        }
        self.following = mask != 0;
        Ok(())
    }

    pub fn poll(&mut self, out: &mut [GameEvent]) -> (usize, u64) {
        let line = unsafe { &*self.line.view.Value.cast::<EventLine>() };
        self.reader.read(line, out)
    }

    /// Hands over the WAV file `bytes` as the sound `number`, or (`None`) drops it.
    pub fn sound(&mut self, number: u32, bytes: Option<&[u8]>) -> Result<(), SignalError> {
        let Some(bytes) = bytes else {
            self.send(Signal { kind: signal::SOUND, number, ..Signal::default() })?;
            self.sounds.retain(|handed| handed.number != number);
            return Ok(());
        };
        bwrapi_protocol::wave::parse(bytes).map_err(SignalError::Invalid)?;
        let length = u32::try_from(bytes.len()).map_err(|_| SignalError::Invalid("the sound is larger than 4 GiB"))?;
        let token = token();
        let holder = this_process() as u32;
        let view = create_new_view(&signals_sound_name(self.pid, holder, token), SOUND_DATA + bytes.len())
            .ok_or(SignalError::Memory("not enough memory for a copy of the sound"))?;
        unsafe {
            let base = view.view.Value.cast::<u8>();
            base.cast::<u64>().write(bytes.len() as u64);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), base.add(SOUND_DATA), bytes.len());
        }
        self.send(Signal { kind: signal::SOUND, number, token, bytes: length, ..Signal::default() })?;
        self.sounds.retain(|handed| handed.number != number);
        self.sounds.push(Handed { number, _bytes: view });
        Ok(())
    }

    pub fn has_sound(&self, number: u32) -> bool {
        self.sounds.iter().any(|handed| handed.number == number)
    }

    /// Plays the sound `number`; the voice number the session gave it.
    pub fn play(&mut self, number: u32, volume: f32, pan: f32, flags: u32) -> Result<u32, SignalError> {
        if !self.has_sound(number) {
            return Err(SignalError::Invalid("the session has no sound of that number"));
        }
        let voice = bwrapi_protocol::signals::next_voice(self.next_voice);
        self.send(Signal { kind: signal::PLAY, sound: number, voice, value: volume, pan, flags, ..Signal::default() })?;
        self.next_voice = voice;
        Ok(voice)
    }

    /// Stops the voice `voice`, or every voice of the session for `ALL_VOICES`.
    pub fn stop(&mut self, voice: u32) -> Result<(), SignalError> {
        self.send(Signal { kind: signal::STOP, voice, ..Signal::default() })
    }

    /// Sets the rule on the game sound `entry.game_sound`; an action of `NONE` clears it.
    pub fn rule(&mut self, entry: RuleEntry) -> Result<(), SignalError> {
        let signal = Signal {
            kind: signal::RULE,
            number: entry.game_sound,
            action: entry.action,
            value: entry.value,
            sound: entry.sound,
            ..Signal::default()
        };
        self.send(signal)
    }
}

impl Drop for Signals {
    fn drop(&mut self) {
        let _ = self.send(Signal { kind: signal::CLOSE, ..Signal::default() });
        unsafe { CloseHandle(self.wake) };
    }
}
