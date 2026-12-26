//! The game events of the sessions of this process and of other processes. At each frame boundary that steps a frame,
//! before the frame callbacks, the frame step reads what the sessions follow with the boundary's shared read, the detector
//! tells what changed, and each session's line takes the events of its kinds; the passes between frames tell the pause
//! and the match's end. While no session follows anything, a step costs one atomic load.

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::{Acquire, Relaxed};
use std::sync::{Arc, LazyLock, Mutex};

use bwrapi_engine::events::{bit, kind, sources, Detector, GameEvent, KINDS};
use bwrapi_engine::Engine;
use bwrapi_protocol::signals::{EventLine, LineReader};

use crate::lock;

/// The kinds some session follows.
static WANTED: AtomicU64 = AtomicU64::new(0);
/// The match and game frame of the last frame step, for the events that come between steps.
static NOW: AtomicU64 = AtomicU64::new(OUTSIDE);
/// `NOW` outside a match: match 0, game frame `u32::MAX`.
const OUTSIDE: u64 = u32::MAX as u64;
static SUBSCRIBERS: Mutex<Vec<Subscriber>> = Mutex::new(Vec::new());
static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

const COMMAND_CHUNK: usize = 1 << 16;

/// The line of a session of this process.
pub struct EventQueue {
    line: Box<EventLine>,
}

impl EventQueue {
    fn new() -> Self {
        Self { line: unsafe { Box::<EventLine>::new_zeroed().assume_init() } }
    }

    pub fn reader(&self) -> LineReader {
        LineReader::new(&self.line)
    }

    pub fn read(&self, reader: &mut LineReader, out: &mut [GameEvent]) -> (usize, u64) {
        reader.read(&self.line, out)
    }
}

enum Line {
    Own(Arc<EventQueue>),
    Shared(&'static EventLine),
}

impl Line {
    fn get(&self) -> &EventLine {
        match self {
            Line::Own(queue) => &queue.line,
            Line::Shared(line) => line,
        }
    }
}

struct Subscriber {
    owner: usize,
    mask: u64,
    line: Line,
}

#[derive(Default)]
struct State {
    detector: Detector,
    events: Vec<GameEvent>,
    commands: Vec<u8>,
    command_at: usize,
    /// The match whose recorded commands `command_at` follows; `None` when the next read is a start that tells nothing.
    commands_of: Option<u32>,
}

fn refresh_wanted(subscribers: &[Subscriber]) {
    WANTED.store(subscribers.iter().fold(0, |mask, subscriber| mask | subscriber.mask), Relaxed);
}

/// The kinds of `mask` this game tells: `GAME_SOUND` only where the play function's detour stands.
fn granted(mask: u64) -> Result<u64, &'static str> {
    if mask & !KINDS != 0 {
        return Err("kinds has a bit no BWR_EVENT_ kind sets");
    }
    Ok(if crate::sound::game_sounds_stand() { mask } else { mask & !bit(kind::GAME_SOUND) })
}

/// Follows the kinds of `mask` for a session of this process, which reads its queue; 0 ends it. The queue keeps the
/// events it held over a change of kinds.
pub fn set(owner: usize, mask: u64) -> Result<Option<Arc<EventQueue>>, &'static str> {
    if !crate::hook::installed() {
        return Err("the frame hook is not installed");
    }
    if granted(mask)? != mask {
        return Err(crate::sound::NO_DETOUR);
    }
    let mut subscribers = lock(&SUBSCRIBERS);
    let held = subscribers.iter().position(|subscriber| subscriber.owner == owner);
    let queue = if mask == 0 {
        if let Some(at) = held {
            subscribers.remove(at);
        }
        None
    } else {
        match held {
            Some(at) => {
                subscribers[at].mask = mask;
                match &subscribers[at].line {
                    Line::Own(queue) => Some(Arc::clone(queue)),
                    Line::Shared(_) => None,
                }
            }
            None => {
                let queue = Arc::new(EventQueue::new());
                subscribers.push(Subscriber { owner, mask, line: Line::Own(Arc::clone(&queue)) });
                Some(queue)
            }
        }
    };
    refresh_wanted(&subscribers);
    Ok(queue)
}

/// Follows the kinds of `mask` this game tells for a session of another process, into the line of its place; the kinds
/// it follows. The session's own call refuses what the game does not tell beforehand, by the game's features.
pub(crate) fn set_shared(owner: usize, mask: u64, line: &'static EventLine) -> u64 {
    let mask = granted(mask & KINDS).unwrap_or(0);
    let mut subscribers = lock(&SUBSCRIBERS);
    subscribers.retain(|subscriber| subscriber.owner != owner);
    if mask != 0 {
        subscribers.push(Subscriber { owner, mask, line: Line::Shared(line) });
    }
    refresh_wanted(&subscribers);
    mask
}

pub fn remove(owner: usize) {
    let mut subscribers = lock(&SUBSCRIBERS);
    subscribers.retain(|subscriber| subscriber.owner != owner);
    refresh_wanted(&subscribers);
}

pub(crate) fn wants(kind: u32) -> bool {
    WANTED.load(Relaxed) & bit(kind) != 0
}

/// The match and game frame of the last frame step; match 0 and frame `u32::MAX` outside a match.
pub(crate) fn now() -> (u32, u32) {
    let now = NOW.load(Relaxed);
    ((now >> 32) as u32, now as u32)
}

pub(crate) fn deliver(events: &[GameEvent]) {
    if events.is_empty() {
        return;
    }
    let subscribers = lock(&SUBSCRIBERS);
    for subscriber in subscribers.iter() {
        let line = subscriber.line.get();
        for event in events.iter().filter(|event| subscriber.mask & bit(event.kind) != 0) {
            line.push(event);
        }
    }
}

/// The frame boundary of a stepped frame, `serial` the match count the publication names it by, `started` whether the
/// match started with it.
pub(crate) fn frame_step(engine: &Mutex<Engine>, serial: u32, started: bool) {
    let mask = WANTED.load(Acquire);
    if mask == 0 {
        return;
    }
    let mut engine = lock(engine);
    engine.set_match_serial(Some(serial));
    crate::give_read_inputs(&mut engine);
    let Ok(frame) = acquire_with(&mut engine, sources(mask)) else { return };
    NOW.store(u64::from(frame.match_id) << 32 | u64::from(frame.game_frame), Relaxed);
    let mut state = lock(&STATE);
    let State { detector, events, commands, command_at, commands_of } = &mut *state;
    events.clear();
    if !started {
        detector.join(&frame);
    }
    detector.observe(&frame, mask, events);
    if mask & bit(kind::MINIMAP_PING) == 0 {
        *commands_of = None;
    } else {
        let quiet = *commands_of != detector.match_id();
        if quiet {
            (*command_at, *commands_of) = (0, detector.match_id());
        }
        commands.resize(COMMAND_CHUNK, 0);
        while let Ok(Some((written, next))) = engine.replay_commands(*command_at, commands) {
            if !quiet {
                detector.commands(&commands[..written], &frame, mask, events);
            }
            let moved = next != *command_at;
            *command_at = next;
            if !moved || written == 0 {
                break;
            }
        }
    }
    drop(engine);
    deliver(events);
}

/// A read of the game thread's shared engine that also takes `sources`, while its subscription stays the publication's
/// readers': theirs stay in the read, so the boundary's later reads share it.
pub(crate) fn acquire_with(engine: &mut Engine, sources: u64) -> Result<Arc<bwrapi_engine::Frame>, bwrapi_engine::Error> {
    let standing = engine.sources();
    engine.subscribe(standing | sources);
    let read = engine.acquire();
    engine.subscribe(standing);
    read
}

/// A pass that stepped no frame: the pause of a running match, or the end of the match the detector followed, after
/// which the next match starts anew whatever kinds are followed.
pub(crate) fn idle_step(in_match: bool, paused: impl FnOnce() -> bool) {
    if !in_match {
        NOW.store(OUTSIDE, Relaxed);
    }
    let mask = WANTED.load(Acquire);
    if mask == 0 || in_match && mask & (bit(kind::PAUSE) | bit(kind::RESUME)) == 0 {
        return;
    }
    let mut state = lock(&STATE);
    let State { detector, events, .. } = &mut *state;
    events.clear();
    if in_match {
        detector.set_paused(paused(), mask, events);
    } else {
        detector.end_match(mask, events);
    }
    deliver(events);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bwrapi_engine::events::kind::*;

    fn read(queue: &EventQueue, reader: &mut LineReader) -> Vec<u32> {
        let mut out = [GameEvent::default(); 16];
        let (count, _) = queue.read(reader, &mut out);
        out[..count].iter().map(|event| event.kind).collect()
    }

    #[test]
    fn each_session_takes_the_events_of_its_own_kinds_until_it_stops() {
        let (first, second) = (0x5000_0001usize, 0x5000_0002usize);
        let shared: &'static EventLine = Box::leak(unsafe { Box::<EventLine>::new_zeroed().assume_init() });
        let mut subscribers = lock(&SUBSCRIBERS);
        let own = Arc::new(EventQueue::new());
        subscribers.push(Subscriber { owner: first, mask: bit(PAUSE), line: Line::Own(Arc::clone(&own)) });
        refresh_wanted(&subscribers);
        drop(subscribers);
        assert_eq!(set_shared(second, bit(PAUSE) | bit(RESUME), shared), bit(PAUSE) | bit(RESUME));
        assert!(wants(RESUME) && wants(PAUSE) && !wants(NUKE_DETECT));
        let (mut own_reader, mut shared_reader) = (own.reader(), LineReader::new(shared));
        deliver(&[GameEvent::new(PAUSE, 1, 1), GameEvent::new(RESUME, 1, 2)]);
        assert_eq!(read(&own, &mut own_reader), [PAUSE]);
        let mut out = [GameEvent::default(); 4];
        assert_eq!(shared_reader.read(shared, &mut out).0, 2);
        remove(second);
        assert!(!wants(RESUME));
        assert_eq!(
            set_shared(second, 1 << 63 | bit(PAUSE) | bit(GAME_SOUND), shared),
            bit(PAUSE),
            "a bit no kind sets and a sound the game cannot tell"
        );
        remove(second);
        remove(first);
        assert!(!wants(PAUSE));
    }

    #[test]
    fn leaving_a_match_ends_it_for_the_detector_whatever_kinds_are_followed() {
        let owner = 0x5000_0003usize;
        let shared: &'static EventLine = Box::leak(unsafe { Box::<EventLine>::new_zeroed().assume_init() });
        assert_eq!(set_shared(owner, bit(UNIT_DESTROY), shared), bit(UNIT_DESTROY));
        NOW.store(7 << 32 | 100, Relaxed);
        let mut running = bwrapi_engine::Frame::default();
        running.match_id = 7;
        lock(&STATE).detector.join(&running);
        idle_step(true, || false);
        assert_eq!(lock(&STATE).detector.match_id(), Some(7));
        idle_step(false, || false);
        assert_eq!(lock(&STATE).detector.match_id(), None, "the next replay starts with MATCH_START, not REPLAY_SEEK");
        assert_eq!(now(), (0, u32::MAX), "a sound in the menus belongs to no match");
        remove(owner);
    }
}
