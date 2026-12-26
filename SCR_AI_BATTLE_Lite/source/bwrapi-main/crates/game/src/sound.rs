//! The sessions' sounds and their rules on the game's own. A session hands over WAV files by number and plays them as
//! voices, mixed on a thread of their own into one output beside the game's, at the game's effect volume and under its
//! sound switches as its settings file holds them. A sound keeps the file's own samples; a voice reads them at its rate.
//! The rules a session sets on the game's sound ids (mute, a volume factor, one of its own sounds instead) are applied
//! by a detour at the entry of the game's play function, which the DLL puts in at its install where the game's code
//! takes patches (`codehook`); the same detour tells the sessions that follow `GAME_SOUND` each sound the game plays.

use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::null;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Condvar, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use bwrapi_engine::events::{kind, GameEvent, NO_POSITION};
use bwrapi_layout::Cdecl;
use bwrapi_memory::ProcessMemoryExt;
use bwrapi_protocol::wave::Sound;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Media::Audio::{
    waveOutClose, waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite, CALLBACK_EVENT, HWAVEOUT, WAVEFORMATEX,
    WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER, WHDR_DONE,
};
use windows_sys::Win32::System::Threading::{CreateEventW, GetCurrentProcessId, WaitForSingleObject};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::lock;
use crate::slots::Original;

const RATE: u32 = 48_000;
const BLOCK_FRAMES: usize = 480;
const BLOCKS: usize = 4;
const VOICES: usize = 64;
const SETTINGS_EVERY: Duration = Duration::from_millis(500);
/// How long the output thread waits before it asks the system for an output device again.
const DEVICE_RETRY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rule {
    Mute,
    Volume(f32),
    /// The owner's sound `sound` plays instead, at the game's volume times `volume`.
    Replace {
        sound: u32,
        volume: f32,
    },
}

struct Voice {
    owner: usize,
    id: u32,
    sound: Arc<Sound>,
    /// Where the voice reads, in frames of the sound, and how far it moves per output frame.
    position: f64,
    step: f64,
    gains: [f32; 2],
    looped: bool,
}

#[derive(Default)]
struct Mixer {
    sounds: HashMap<(usize, u32), Arc<Sound>>,
    voices: Vec<Voice>,
    next_voice: u32,
}

impl Mixer {
    /// Adds the voices' next block to `out`; a voice that reached its end and does not loop leaves.
    fn mix(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        self.voices.retain_mut(|voice| {
            let wave = voice.sound.wave();
            let frames = wave.frames() as f64;
            let after_last = if voice.looped { 0 } else { wave.frames() - 1 };
            for pair in out.chunks_exact_mut(2) {
                if voice.position >= frames {
                    if !voice.looped {
                        return false;
                    }
                    voice.position %= frames;
                }
                let [left, right] = wave.stereo(voice.position, after_last);
                pair[0] += left * voice.gains[0];
                pair[1] += right * voice.gains[1];
                voice.position += voice.step;
            }
            true
        });
    }
}

struct RuleOf {
    owner: usize,
    game_sound: u32,
    rule: Rule,
    order: u64,
}

static MIXER: LazyLock<(Mutex<Mixer>, Condvar)> = LazyLock::new(Default::default);
static OUTPUT: OnceLock<bool> = OnceLock::new();
static RULES: Mutex<Vec<RuleOf>> = Mutex::new(Vec::new());
static RULED: AtomicBool = AtomicBool::new(false);
static RULE_ORDER: AtomicU64 = AtomicU64::new(0);
static DETOUR: OnceLock<bool> = OnceLock::new();
static ORIGINAL_PLAY: Original<Cdecl, (u32, f32, usize, *mut i32, *mut i32), u8> = Original::new();

/// Left and right gains of a voice at `volume`, panned by `pan` from -1 (left) to 1 (right).
fn gains(volume: f32, pan: f32) -> [f32; 2] {
    let pan = pan.clamp(-1.0, 1.0);
    [volume * (1.0 - pan).min(1.0), volume * (1.0 + pan).min(1.0)]
}

/// Sets the owner's sound `number` to a WAV file; `None` drops it. Voices that play it play on to their end. Fails with
/// `Invalid` for a file that is no playable WAV file and with `Memory` when its copy finds no memory.
pub fn set_sound(owner: usize, number: u32, wav: Option<&[u8]>) -> Result<(), SoundError> {
    let sound = match wav {
        Some(bytes) => Some(Arc::new(Sound::copy(&bwrapi_protocol::wave::parse(bytes).map_err(SoundError::Invalid)?).map_err(SoundError::Memory)?)),
        None => None,
    };
    let mut mixer = lock(&MIXER.0);
    match sound {
        Some(sound) => mixer.sounds.insert((owner, number), sound),
        None => mixer.sounds.remove(&(owner, number)),
    };
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundError {
    Invalid(&'static str),
    Memory(&'static str),
}

impl SoundError {
    pub fn message(self) -> &'static str {
        match self {
            SoundError::Invalid(text) | SoundError::Memory(text) => text,
        }
    }
}

/// Plays the owner's sound `number` as a new voice: `voice` names it when the caller picked a number, else this picks
/// one. The oldest voice makes room when `VOICES` play. It returns at once; the output thread opens the device.
pub fn play(owner: usize, number: u32, volume: f32, pan: f32, looped: bool, voice: Option<u32>) -> Result<u32, &'static str> {
    let sound = lock(&MIXER.0).sounds.get(&(owner, number)).cloned().ok_or("the session has no sound of that number")?;
    output()?;
    let (mixer, wake) = &*MIXER;
    let mut mixer = lock(mixer);
    let id = voice.unwrap_or_else(|| {
        mixer.next_voice = bwrapi_protocol::signals::next_voice(mixer.next_voice);
        mixer.next_voice
    });
    if mixer.voices.len() >= VOICES {
        mixer.voices.remove(0);
    }
    let step = f64::from(sound.wave().rate) / f64::from(RATE);
    mixer.voices.push(Voice { owner, id, sound, position: 0.0, step, gains: gains(volume, pan), looped });
    wake.notify_one();
    Ok(id)
}

pub fn has_sound(owner: usize, number: u32) -> bool {
    lock(&MIXER.0).sounds.contains_key(&(owner, number))
}

/// Stops the owner's voice `voice`, or all of them for `ALL_VOICES`.
pub fn stop(owner: usize, voice: u32) {
    use bwrapi_protocol::signals::ALL_VOICES;
    lock(&MIXER.0).voices.retain(|playing| playing.owner != owner || (voice != ALL_VOICES && playing.id != voice));
}

/// Sets or (`None`) clears the owner's rule on the game sound `game_sound`. The rule set last on a sound wins.
pub fn set_rule(owner: usize, game_sound: u32, rule: Option<Rule>) -> Result<(), &'static str> {
    if !game_sounds_stand() {
        return Err(NO_DETOUR);
    }
    let mut rules = lock(&RULES);
    rules.retain(|known| known.owner != owner || known.game_sound != game_sound);
    if let Some(rule) = rule {
        rules.push(RuleOf { owner, game_sound, rule, order: RULE_ORDER.fetch_add(1, Relaxed) });
    }
    RULED.store(!rules.is_empty(), Release);
    Ok(())
}

pub(crate) const NO_DETOUR: &str = "the game's sound play function takes no detour in this game: its code takes no patches";

/// What the owner left: its sounds, voices and rules.
pub fn remove(owner: usize) {
    {
        let mut mixer = lock(&MIXER.0);
        mixer.sounds.retain(|(of, _), _| *of != owner);
        mixer.voices.retain(|voice| voice.owner != owner);
    }
    let mut rules = lock(&RULES);
    rules.retain(|rule| rule.owner != owner);
    RULED.store(!rules.is_empty(), Release);
}

#[cfg(test)]
pub(crate) fn owners_of(number: u32) -> usize {
    lock(&MIXER.0).sounds.keys().filter(|(_, of)| *of == number).count()
}

/// Detours the game's play function, once, at the install, where the game's code takes patches; a call with no session
/// that follows or rules the game's sounds passes straight through.
pub(crate) fn install(module: usize, layout: &bwrapi_layout::Layout) {
    DETOUR.get_or_init(|| {
        if !crate::codehook::active() {
            return false;
        }
        let target = module + layout.sound.play.rva;
        let replacement = play_hook as unsafe extern "C" fn(u32, f32, usize, *mut i32, *mut i32) -> u8 as usize;
        crate::detour::detour_game(target, replacement, ORIGINAL_PLAY.cell(), crate::boot::writable(target, module)).is_some()
    });
}

/// Whether the play function's detour stands.
pub(crate) fn game_sounds_stand() -> bool {
    DETOUR.get().copied().unwrap_or(false)
}

enum Decision {
    Through(f32),
    Muted,
    Replaced,
}

/// The game's play function, `play(id, volume, unit, x, y)`; it returns 0 when it started no sound.
unsafe extern "C" fn play_hook(id: u32, volume: f32, unit: usize, x: *mut i32, y: *mut i32) -> u8 {
    match std::panic::catch_unwind(|| decide(id, volume, unit, x, y)) {
        Ok(Decision::Muted) => 0,
        Ok(Decision::Replaced) => 1,
        Ok(Decision::Through(volume)) => ORIGINAL_PLAY.function()(id, volume, unit, x, y),
        Err(_) => ORIGINAL_PLAY.function()(id, volume, unit, x, y),
    }
}

fn decide(id: u32, volume: f32, unit: usize, x: *mut i32, y: *mut i32) -> Decision {
    let at = |place: *mut i32| if place.is_null() { NO_POSITION } else { unsafe { place.read_unaligned() } };
    if crate::events::wants(kind::GAME_SOUND) {
        let (match_id, game_frame) = crate::events::now();
        crate::events::deliver(&[GameEvent {
            type_id: id,
            unit: unit_id_of(unit),
            value: (volume * 100.0).round() as i32,
            x: at(x),
            y: at(y),
            ..GameEvent::new(kind::GAME_SOUND, match_id, game_frame)
        }]);
    }
    if !RULED.load(Acquire) {
        return Decision::Through(volume);
    }
    let rule = lock(&RULES).iter().filter(|rule| rule.game_sound == id).max_by_key(|rule| rule.order).map(|rule| (rule.owner, rule.rule));
    match rule {
        None => Decision::Through(volume),
        Some((_, Rule::Mute)) => Decision::Muted,
        Some((_, Rule::Volume(factor))) => Decision::Through(volume * factor),
        Some((owner, Rule::Replace { sound, volume: factor })) => match play(owner, sound, volume * factor, pan_of(at(x)), false, None) {
            Ok(_) => Decision::Replaced,
            Err(_) => Decision::Muted,
        },
    }
}

/// The pan of a sound at map pixel `x` across the local screen; 0 for a sound without a place.
fn pan_of(x: i32) -> f32 {
    let Some((memory, layout)) = crate::hook::game_state().filter(|_| x != NO_POSITION) else { return 0.0 };
    let (Ok(left), Ok(width)) = (memory.module_u32(layout.scalars.viewport_map_x_offset), memory.module_u32(layout.scalars.game_screen_offset))
    else {
        return 0.0;
    };
    let half = (width as f32 / 2.0).max(1.0);
    ((x as f32 - (left as f32 + half)) / half).clamp(-1.0, 1.0)
}

/// The id of the unit record at `pointer` in the game's pool; 0 for no unit or a pointer outside it.
fn unit_id_of(pointer: usize) -> u64 {
    let Some((memory, layout)) = crate::hook::game_state().filter(|_| pointer != 0) else { return 0 };
    let base = bwrapi_engine::match_basis(memory, layout).pool_base;
    let cunit = &layout.cunit;
    [pointer, pointer.wrapping_sub(cunit.selection_ptr_adjustment)]
        .into_iter()
        .find_map(|pointer| {
            let offset = pointer.checked_sub(base).filter(|offset| offset % cunit.record_stride == 0)?;
            let slot = u16::try_from(offset / cunit.record_stride).ok()?;
            let uniqueness = memory.u8_at(pointer + cunit.uniqueness_identifier_offset).ok()?;
            Some(bwrapi_engine::unit_id(slot, uniqueness))
        })
        .unwrap_or(0)
}

/// Starts the output thread at the first play; it opens the device itself, so no caller waits for it.
fn output() -> Result<(), &'static str> {
    let started = *OUTPUT.get_or_init(|| std::thread::Builder::new().name("bwrapi-sound".to_owned()).spawn(run).is_ok());
    started.then_some(()).ok_or("the sound output thread could not start")
}

struct Block {
    header: Box<WAVEHDR>,
    samples: Box<[i16]>,
    written: bool,
}

impl Block {
    fn new(device: HWAVEOUT) -> Self {
        let mut samples = vec![0i16; BLOCK_FRAMES * 2].into_boxed_slice();
        let mut header = Box::new(WAVEHDR {
            lpData: samples.as_mut_ptr().cast(),
            dwBufferLength: (samples.len() * 2) as u32,
            dwBytesRecorded: 0,
            dwUser: 0,
            dwFlags: 0,
            dwLoops: 0,
            lpNext: std::ptr::null_mut(),
            reserved: 0,
        });
        unsafe { waveOutPrepareHeader(device, &mut *header, std::mem::size_of::<WAVEHDR>() as u32) };
        Self { header, samples, written: false }
    }

    fn queued(&self) -> bool {
        self.written && unsafe { std::ptr::addr_of!(self.header.dwFlags).read_unaligned() } & WHDR_DONE == 0
    }
}

/// An open output device and its blocks.
struct Device {
    handle: HWAVEOUT,
    blocks: Vec<Block>,
}

impl Device {
    fn open(event: HANDLE) -> Option<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle: HWAVEOUT = 0;
        if unsafe { waveOutOpen(&mut handle, WAVE_MAPPER, &format, event as usize, 0, CALLBACK_EVENT) } != 0 {
            return None;
        }
        Some(Self { handle, blocks: (0..BLOCKS).map(|_| Block::new(handle)).collect() })
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.handle);
            for block in &mut self.blocks {
                waveOutUnprepareHeader(self.handle, &mut *block.header, std::mem::size_of::<WAVEHDR>() as u32);
            }
            waveOutClose(self.handle);
        }
    }
}

/// Converts mixed samples to the output's, at `gain`.
fn to_output(mixed: &[f32], gain: f32, out: &mut [i16]) {
    for (sample, out) in mixed.iter().zip(out) {
        *out = ((sample * gain).clamp(-1.0, 1.0) * 32767.0) as i16;
    }
}

/// Mixes under the lock and writes to the device after it. Without a device the voices that end on their own are
/// dropped, as they would have played out, and the device is asked for again every `DEVICE_RETRY`.
fn run() {
    let event = unsafe { CreateEventW(null(), 0, 0, null()) };
    let mut device: Option<Device> = None;
    let mut asked_at: Option<Instant> = None;
    let mut settings = Settings::default();
    let mut mixed = vec![0f32; BLOCK_FRAMES * 2];
    let mut filled = Vec::with_capacity(BLOCKS);
    let (mixer, wake) = &*MIXER;
    loop {
        settings.refresh();
        let gain = settings.gain(foreground());
        if device.is_none() && event != 0 && asked_at.is_none_or(|at| at.elapsed() >= DEVICE_RETRY) {
            asked_at = Some(Instant::now());
            device = Device::open(event);
        }
        let Some(open) = device.as_mut() else {
            let mut held = lock(mixer);
            held.voices.retain(|voice| voice.looped);
            drop(wake.wait_timeout(held, DEVICE_RETRY));
            continue;
        };
        filled.clear();
        {
            let mut held = lock(mixer);
            if held.voices.is_empty() && !open.blocks.iter().any(Block::queued) {
                drop(wake.wait_timeout(held, SETTINGS_EVERY));
                continue;
            }
            for (index, block) in open.blocks.iter_mut().enumerate().filter(|(_, block)| !block.queued()) {
                if held.voices.is_empty() {
                    break;
                }
                held.mix(&mut mixed);
                to_output(&mixed, gain, &mut block.samples);
                filled.push(index);
            }
        }
        let mut lost = false;
        for &index in &filled {
            let block = &mut open.blocks[index];
            block.written = unsafe { waveOutWrite(open.handle, &mut *block.header, std::mem::size_of::<WAVEHDR>() as u32) } == 0;
            lost |= !block.written;
        }
        if lost {
            device = None;
            continue;
        }
        unsafe { WaitForSingleObject(event, 50) };
    }
}

fn foreground() -> bool {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == unsafe { GetCurrentProcessId() }
}

/// The game's sound settings as its settings file holds them: the effect volume 0 to 100, the sound and effect switches,
/// and whether sound plays while the game is in the background.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Values {
    effects: f32,
    sound: bool,
    effects_on: bool,
    background: bool,
}

/// What plays before the settings file names the game's sound settings, and for a key the file does not hold.
impl Default for Values {
    fn default() -> Self {
        Self { effects: 100.0, sound: true, effects_on: true, background: false }
    }
}

impl Values {
    /// The values of a settings file; `None` for text that is no JSON object, such as a file the game is writing.
    fn parse(text: &str) -> Option<Self> {
        use bwrapi_client::json::Value;
        let settings = Value::parse(text.strip_prefix('\u{feff}').unwrap_or(text)).ok().filter(|value| matches!(value, Value::Object(_)))?;
        let flag = |key: &str, default: bool| settings.get(key).and_then(Value::as_bool).unwrap_or(default);
        let fallback = Self::default();
        let number = |key: &str| match settings.get(key) {
            Some(Value::Number(text)) => text.parse::<f64>().ok().filter(|value| value.is_finite()),
            _ => None,
        };
        Some(Self {
            effects: number("sfx").map_or(fallback.effects, |value| value.clamp(0.0, 100.0) as f32),
            sound: flag("SoundEnabled", fallback.sound),
            effects_on: flag("SfxEnabled", fallback.effects_on),
            background: flag("SoundInBackground", fallback.background),
        })
    }

    fn gain(&self, foreground: bool) -> f32 {
        if !self.sound || !self.effects_on || !(foreground || self.background) {
            return 0.0;
        }
        self.effects / 100.0
    }
}

#[derive(Default)]
struct Settings {
    values: Values,
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
    read_at: Option<Instant>,
}

impl Settings {
    /// Reads the file again when it changed since the last read, at most every `SETTINGS_EVERY`. A file that cannot be
    /// read whole leaves the values as they were and is read again at the next look.
    fn refresh(&mut self) {
        if self.read_at.is_some_and(|at| at.elapsed() < SETTINGS_EVERY) {
            return;
        }
        self.read_at = Some(Instant::now());
        let path = self.path.get_or_insert_with(|| crate::ini::documents_directory().unwrap_or_default().join("StarCraft").join("CSettings.json"));
        let modified = std::fs::metadata(&*path).and_then(|meta| meta.modified()).ok();
        if modified.is_none() || modified == self.modified {
            return;
        }
        if let Some(values) = std::fs::read_to_string(&*path).ok().as_deref().and_then(Values::parse) {
            (self.values, self.modified) = (values, modified);
        }
    }

    fn gain(&self, foreground: bool) -> f32 {
        self.values.gain(foreground)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A WAV file of 32-bit float frames at 48 kHz, `channels` samples each.
    fn float_wav(channels: u16, samples: &[f32]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let mut out = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x03\0".to_vec();
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&RATE.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(channels * 4).to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    fn voice(id: u32, file: &[u8], gains: [f32; 2], looped: bool) -> Voice {
        let sound = Arc::new(Sound::copy(&bwrapi_protocol::wave::parse(file).unwrap()).unwrap());
        Voice { owner: 1, id, sound, position: 0.0, step: 1.0, gains, looped }
    }

    #[test]
    fn voices_add_up_by_their_gains_and_leave_at_their_end_unless_they_loop() {
        let mut mixer = Mixer::default();
        mixer.voices.push(voice(1, &float_wav(2, &[0.5, 0.5, 0.25, 0.25]), gains(1.0, -1.0), false));
        mixer.voices.push(voice(2, &float_wav(2, &[0.25, 0.5]), gains(0.5, 0.0), true));
        let mut out = [0f32; 6];
        mixer.mix(&mut out);
        assert_eq!(out, [0.625, 0.25, 0.375, 0.25, 0.125, 0.25]);
        assert_eq!(mixer.voices.iter().map(|voice| voice.id).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn a_voice_of_another_rate_reads_between_its_frames() {
        let mut mixer = Mixer::default();
        let mut slow = voice(1, &float_wav(1, &[0.0, 1.0]), gains(1.0, 0.0), false);
        slow.step = 0.5;
        mixer.voices.push(slow);
        let mut out = [0f32; 10];
        mixer.mix(&mut out);
        assert_eq!(out, [0.0, 0.0, 0.5, 0.5, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0]);
        assert!(mixer.voices.is_empty());
    }

    #[test]
    fn the_game_settings_decide_the_gain() {
        let parse = |text: &str| Values::parse(text).unwrap();
        let values = parse(r#"{"sfx": 75, "SfxEnabled": true, "SoundEnabled": true, "SoundInBackground": false, "music": 40}"#);
        assert_eq!((values.gain(true), values.gain(false)), (0.75, 0.0));
        assert_eq!(parse(r#"{"sfx": 75, "SfxEnabled": false}"#).gain(true), 0.0);
        assert_eq!(parse(r#"{"sfx": 75, "SoundEnabled": false}"#).gain(true), 0.0);
        assert_eq!(parse(r#"{"sfx": 30, "SoundInBackground": true}"#).gain(false), 0.3);
        assert_eq!(parse("\u{feff}{\"sfx\": 50.0}").gain(true), 0.5, "a byte order mark and a fraction");
        assert_eq!(parse(r#"{"sfx": 250}"#).gain(true), 1.0);
        assert_eq!(Values::parse("{\"sfx\": 7"), None, "a file cut short keeps the values read before");
        assert_eq!(Values::parse("[]"), None);
    }

    #[test]
    fn output_samples_are_clipped_to_the_sample_range() {
        let mut out = [0i16; 3];
        to_output(&[0.5, 4.0, -4.0], 0.5, &mut out);
        assert_eq!(out, [8191, 32767, -32767]);
    }

    #[test]
    fn a_rule_set_last_wins_and_an_owner_takes_its_rules_with_it() {
        let mut rules = lock(&RULES);
        rules.push(RuleOf { owner: 0x6000_0001, game_sound: 900_001, rule: Rule::Volume(0.5), order: RULE_ORDER.fetch_add(1, Relaxed) });
        rules.push(RuleOf { owner: 0x6000_0002, game_sound: 900_001, rule: Rule::Mute, order: RULE_ORDER.fetch_add(1, Relaxed) });
        RULED.store(true, Release);
        drop(rules);
        assert!(matches!(decide(900_001, 1.0, 0, std::ptr::null_mut(), std::ptr::null_mut()), Decision::Muted));
        remove(0x6000_0002);
        assert!(matches!(decide(900_001, 1.0, 0, std::ptr::null_mut(), std::ptr::null_mut()), Decision::Through(volume) if volume == 0.5));
        remove(0x6000_0001);
        assert!(matches!(decide(900_001, 0.8, 0, std::ptr::null_mut(), std::ptr::null_mut()), Decision::Through(volume) if volume == 0.8));
        assert_eq!(set_rule(0x6000_0003, 1, Some(Rule::Mute)), Err(NO_DETOUR), "no detour stands in a test");
    }

    #[test]
    fn a_sound_keeps_its_files_samples_and_a_play_names_a_set_sound() {
        let owner = 0x6000_0010;
        assert_eq!(set_sound(owner, 1, Some(b"RIFF")), Err(SoundError::Invalid("the sound is no RIFF WAVE file")));
        assert_eq!(play(owner, 1, 1.0, 0.0, false, None), Err("the session has no sound of that number"));
        set_sound(owner, 1, Some(&mono_wav())).unwrap();
        assert_eq!(lock(&MIXER.0).sounds.get(&(owner, 1)).map(|sound| sound.wave().data.len()), Some(4), "two 16-bit samples");
        remove(owner);
        assert!(!lock(&MIXER.0).sounds.contains_key(&(owner, 1)));
    }

    /// A mono 16-bit WAV file of two samples at 24 kHz.
    pub(crate) fn mono_wav() -> Vec<u8> {
        let data: Vec<u8> = [0i16, 1000].iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        for half in [1u16, 1] {
            out.extend_from_slice(&half.to_le_bytes());
        }
        out.extend_from_slice(&24_000u32.to_le_bytes());
        out.extend_from_slice(&48_000u32.to_le_bytes());
        for half in [2u16, 16] {
            out.extend_from_slice(&half.to_le_bytes());
        }
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&data);
        out
    }
}
