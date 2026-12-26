//! The calls that reach a game's process: the frames, commands and requests its in-game DLL shares, its window and
//! its web panels.

use std::ffi::CString;
use std::sync::Arc;

use bwrapi_client::json::Value;
use bwrapi_client::{other_build, GameCommands, GamePublication, Mailbox, NotTaken, Panel, Unreachable};
use bwrapi_engine::command::{Refusal, UnitCommand};
use bwrapi_engine::{Engine, Error, Frame};
use bwrapi_protocol::requests::Request;
use bwrapi_protocol::status::{failure_text, hook_state, GameStatus};
use bwrapi_protocol::Lookup;

use super::in_game;
use crate::{fail, invalid, message, require_running, status, BwrRunningGame, BwrSession, BwrStatus, Ended, MODIFIER_KEYS, REQUEST_ID};

/// The shared memory of the game's in-game DLL has another shape than this program expects.
pub(super) const OTHER_BUILD: &str =
    "this game's bwrapi.dll and this program are of different builds: use the bwrapi.dll and the client of one release";

/// The command ring of a game whose in-game DLL installed its hook.
fn open_ring(pid: u32) -> Option<GameCommands> {
    GameStatus::open(pid).is_some_and(|status| status.hook_state == hook_state::INSTALLED).then(|| GameCommands::open(pid)).flatten()
}

#[derive(Default)]
pub(crate) struct Link {
    ring: Option<GameCommands>,
    pub(super) pid: u32,
    mailbox: Option<Mailbox>,
    panels: Vec<PanelLink>,
    pub(super) overlay: Option<bwrapi_client::Overlay>,
    pub(super) queue: Option<super::overlay::OwnQueue>,
    pub(super) queued_text: String,
    pub(super) renders_seen: Option<u64>,
    pub(super) signals: super::signals::SignalLink,
}

struct PanelLink {
    panel: Panel,
    pending: Option<String>,
}

fn unreachable_status(pid: u32, cause: Unreachable) -> (BwrStatus, String) {
    match cause {
        Unreachable::Gone => (BwrStatus::Gone, format!("no process {pid} is running: the game exited, or the process id is not a game's")),
        Unreachable::WiderThanThisProcess => (
            BwrStatus::Unsupported,
            format!("this 32-bit process cannot read the 64-bit game {pid}: open it from a 64-bit process (a 64-bit program, or 64-bit Python)"),
        ),
    }
}

pub(crate) fn open(pid: u32) -> Result<BwrSession, (BwrStatus, String)> {
    let mut engine = Engine::open(pid).map_err(|error| match bwrapi_client::unreachable(pid) {
        Some(cause) => unreachable_status(pid, cause),
        None => (status(&error), error.to_string()),
    })?;
    if let Some(publication) = GamePublication::open(pid) {
        engine.read_published(Box::new(publication));
    }
    let mut session = BwrSession::new(engine);
    session.link.ring = open_ring(pid);
    session.link.pid = pid;
    Ok(session)
}

pub(crate) fn attach_self(session: &mut BwrSession) {
    session.link.ring = GameCommands::open(std::process::id());
    session.link.pid = std::process::id();
}

/// The BWGame root repeats from match to match, so `match_id` follows the ring's match count; the game
/// thread refuses a command made for an earlier match.
fn follow_match_count(session: &mut BwrSession) -> Option<u32> {
    let serial = session.link.ring.as_ref()?.match_serial();
    session.engine.set_match_serial(Some(serial));
    Some(serial)
}

/// A restart between the count and the frame would give the new frame the old match's id, so the count
/// is read again after the frame.
fn acquire_following_matches(session: &mut BwrSession) -> Result<Arc<Frame>, Error> {
    let mut frame = None;
    for _ in 0..3 {
        let serial = follow_match_count(session);
        frame = Some(session.engine.acquire());
        if serial == session.link.ring.as_ref().map(|ring| ring.match_serial()) {
            break;
        }
    }
    frame.expect("one attempt ran")
}

/// A session opened before the in-game DLL installed its hook takes its publication and command ring once it has.
pub(crate) fn follow_dll(session: &mut BwrSession) {
    if session.link.ring.is_some() && (session.is_self || session.engine.reads_published()) {
        return;
    }
    let pid = session.link.pid;
    if GameStatus::open(pid).is_none_or(|status| status.hook_state != hook_state::INSTALLED) {
        return;
    }
    if session.link.ring.is_none() {
        session.link.ring = GameCommands::open(pid);
    }
    if !session.is_self && !session.engine.reads_published() {
        if let Some(publication) = GamePublication::open(pid) {
            session.engine.read_published(Box::new(publication));
        }
    }
}

pub(crate) fn acquire(session: &mut BwrSession) -> Result<Arc<Frame>, Error> {
    follow_dll(session);
    // These reach the tables only in the process that runs the frame hook.
    if session.is_self {
        in_game::give_read_inputs(session);
    }
    acquire_following_matches(session)
}

fn command_ring(session: &mut BwrSession) -> Result<&mut GameCommands, BwrStatus> {
    follow_dll(session);
    match session.link.ring {
        Some(ref mut ring) => Ok(ring),
        None => {
            if let Some(status) = install_failed(session) {
                return Err(status);
            }
            let pid = session.link.pid;
            let text = if other_build(pid) { OTHER_BUILD } else { "this game runs no in-game DLL: inject bwrapi.dll to issue commands" };
            Err(fail(session, BwrStatus::NoDll, text))
        }
    }
}

pub(crate) unsafe fn submit(session: &mut BwrSession, parsed: &[UnitCommand], out_ids: *mut u64) -> BwrStatus {
    if let Err(status) = require_running(session) {
        return status;
    }
    let basis = session.engine.command_basis();
    let ring = match command_ring(session) {
        Ok(ring) => ring,
        Err(status) => return status,
    };
    let queued = parsed.iter().enumerate().try_for_each(|(index, command)| {
        *out_ids.add(index) = ring.submit(basis, command, in_game::when_full)?;
        Ok(())
    });
    if ring.made_lane() && session.is_self {
        in_game::take_named_lanes();
    }
    match queued {
        Ok(()) => BwrStatus::Ok,
        Err(NotTaken) => not_posted(
            session,
            "the game did not take the session's command lane: its in-game DLL no longer reads commands, or there is no memory for the lane"
                .to_owned(),
        ),
    }
}

/// The ended state, frame and reason of a command or request id, and what to say for an id never issued.
pub(crate) fn lookup(session: &mut BwrSession, id: u64) -> Result<(Lookup<Ended>, &'static str), BwrStatus> {
    require_running(session)?;
    if id & REQUEST_ID != 0 {
        require_mailbox(session)?;
        let looked = mailbox(session).ok_or(BwrStatus::NoDll)?.result(id & !REQUEST_ID);
        let lookup = looked.map_err(|text| fail(session, BwrStatus::Failed, text))?;
        Ok((lookup.map(|(state, text)| (state, 0, text)), "the game issued no request with that id"))
    } else {
        let lookup = command_ring(session)?.result(id);
        Ok((
            lookup.map(|ended| (ended.state, ended.frame, ended.refusal.map_or("", Refusal::text).to_owned())),
            "the game issued no command with that id",
        ))
    }
}

pub(crate) fn inject(pid: u32, module: Option<&str>, export: Option<&str>) -> Result<(), (BwrStatus, String)> {
    let injected = match (module, export) {
        (Some(module), Some(export)) => bwrapi_client::inject_module(pid, std::path::Path::new(module), export),
        (module, _) => match module.map(std::path::PathBuf::from).or_else(bwrapi_client::library_path) {
            Some(library) => bwrapi_client::inject(pid, &library),
            None => Err("the path of bwrapi.dll is unknown".to_owned()),
        },
    };
    injected.map_err(|text| match bwrapi_client::unreachable(pid) {
        Some(Unreachable::Gone) => unreachable_status(pid, Unreachable::Gone),
        _ => (BwrStatus::Failed, text),
    })
}

pub(crate) fn running_games() -> Result<Vec<BwrRunningGame>, (BwrStatus, String)> {
    Ok(bwrapi_client::running_games()
        .into_iter()
        .map(|game| BwrRunningGame { pid: game.pid, bits: game.bits, in_game_dll: u32::from(game.in_game_dll), reserved: 0, window: game.window })
        .collect())
}

pub(crate) fn post_key(session: &mut BwrSession, key: u32, action: u32) -> BwrStatus {
    let in_game_dll = gate(session);
    if let Err(status) = in_game_dll {
        if action & MODIFIER_KEYS != 0 {
            return status;
        }
        session.error = CString::default();
    }
    match bwrapi_client::post_key(session.link.pid, key, action, in_game_dll.is_ok()) {
        Ok(()) => BwrStatus::Ok,
        Err(text) => not_posted(session, text),
    }
}

pub(crate) fn post_mouse(session: &mut BwrSession, x: i32, y: i32, action: u32) -> BwrStatus {
    if let Err(status) = gate(session) {
        return status;
    }
    match bwrapi_client::post_mouse(session.link.pid, x, y, action) {
        Ok(()) => BwrStatus::Ok,
        Err(text) => not_posted(session, text),
    }
}

/// A window that is not there yet is no exit of the game.
pub(super) fn not_posted(session: &mut BwrSession, text: String) -> BwrStatus {
    let status = if session.engine.is_alive() { BwrStatus::Failed } else { BwrStatus::Gone };
    fail(session, status, text)
}

pub(crate) fn start(
    executable: &str,
    arguments: &str,
    directory: Option<&str>,
    bwrapi: Option<&str>,
    environment: Option<&[(String, String)]>,
    other_instances: bool,
) -> Result<u32, (BwrStatus, String)> {
    let library = bwrapi.map(std::path::PathBuf::from).or_else(bwrapi_client::library_path);
    let library = library.ok_or((BwrStatus::Failed, "the path of bwrapi.dll is unknown".to_owned()))?;
    let executable = std::path::Path::new(executable);
    let turn = bwrapi_client::StartTurn::take().map_err(|text| (BwrStatus::Failed, text))?;
    if other_instances {
        bwrapi_client::close_instance_events(executable, None);
    } else if bwrapi_client::instance_event_exists() {
        return Err((
            BwrStatus::OtherGame,
            "another StarCraft is already running, and a game started beside it ends at once: close that game, or start this one beside it"
                .to_owned(),
        ));
    }
    let environment = environment.map(|entries| {
        let entries: Vec<_> = entries.iter().map(|(name, value)| (name.into(), value.into())).collect();
        bwrapi_client::environment_block(&entries)
    });
    let pid = bwrapi_client::start(executable, arguments, directory.map(std::path::Path::new), &library, environment.as_deref())
        .map_err(|text| (BwrStatus::Failed, text))?;
    match turn.wait_for_event(executable, pid) {
        bwrapi_client::EventWait::Ended => Err((
            BwrStatus::Failed,
            format!("game {pid} ended before it held its single-instance event: another StarCraft holds it, or this one could not run"),
        )),
        _ => Ok(pid),
    }
}

pub(crate) fn match_id(session: &BwrSession) -> u32 {
    // A session opened before the in-game DLL ran has no ring but can still read the count.
    match session.link.ring.as_ref() {
        Some(ring) => ring.match_serial(),
        None => GameCommands::open(session.link.pid).map_or(u32::MAX, |ring| ring.match_serial()),
    }
}

fn install_failure(code: u32) -> CString {
    message(format!("the in-game DLL could not install its frame hook: {}", failure_text(code)))
}

pub(crate) fn capabilities(session: &mut BwrSession) -> Result<u64, BwrStatus> {
    require_running(session)?;
    match GameStatus::open(session.link.pid) {
        Some(status) if status.hook_state == hook_state::FAILED => {
            session.error = install_failure(status.failure);
            Err(BwrStatus::InstallFailed)
        }
        Some(status) if status.hook_state == hook_state::INSTALLED => {
            let pid = session.link.pid;
            if other_build(pid) {
                return Err(fail(session, BwrStatus::NoDll, OTHER_BUILD));
            }
            use crate::lobby::{
                CAP_CHAT, CAP_COMMANDS, CAP_COMPOSER, CAP_EVERY_FRAME, CAP_IN_GAME, CAP_LAN_TUNNEL, CAP_RELAY, CAP_SCREEN, CAP_SCREEN_PARTS,
            };
            use crate::lobby::{CAP_GAME_SOUNDS, CAP_PANEL_HTML, CAP_SIGNALS};
            use bwrapi_protocol::status::feature::{EVERY_FRAME, GAME_SOUNDS, LAN_TUNNEL, PANEL_HTML, RELAY, SIGNALS};
            let in_game = if session.is_self && in_game::frame_hook_installed() { CAP_IN_GAME } else { 0 };
            let feature = |bit: u32, cap: u64| if status.features & bit != 0 { cap } else { 0 };
            let screen = match super::overlay::screen(pid) {
                Some(screen) => {
                    let bit = |on: bool, cap: u64| if on { cap } else { 0 };
                    CAP_SCREEN | CAP_CHAT | bit(screen.composed, CAP_COMPOSER) | bit(screen.parts, CAP_SCREEN_PARTS)
                }
                None => 0,
            };
            Ok(CAP_COMMANDS
                | in_game
                | screen
                | feature(EVERY_FRAME, CAP_EVERY_FRAME)
                | feature(RELAY, CAP_RELAY)
                | feature(LAN_TUNNEL, CAP_LAN_TUNNEL)
                | feature(SIGNALS, CAP_SIGNALS)
                | feature(GAME_SOUNDS, CAP_GAME_SOUNDS)
                | feature(PANEL_HTML, CAP_PANEL_HTML))
        }
        _ if other_build(session.link.pid) => Err(fail(session, BwrStatus::NoDll, OTHER_BUILD)),
        _ => Ok(0),
    }
}

fn gate(session: &mut BwrSession) -> Result<(), BwrStatus> {
    require_running(session)?;
    if let Some(status) = install_failed(session) {
        return Err(status);
    }
    require_mailbox(session)
}

pub(super) fn install_failed(session: &mut BwrSession) -> Option<BwrStatus> {
    let status = GameStatus::open(session.link.pid).filter(|status| status.hook_state == hook_state::FAILED)?;
    session.error = install_failure(status.failure);
    Some(BwrStatus::InstallFailed)
}

fn require_mailbox(session: &mut BwrSession) -> Result<(), BwrStatus> {
    if mailbox(session).is_none() {
        let pid = session.link.pid;
        let text = if other_build(pid) { OTHER_BUILD } else { "this game runs no in-game DLL: start it with bwr_start or inject bwrapi.dll" };
        return Err(fail(session, BwrStatus::NoDll, text));
    }
    Ok(())
}

fn mailbox(session: &mut BwrSession) -> Option<&mut Mailbox> {
    if session.link.mailbox.is_none() {
        session.link.mailbox = Mailbox::open(session.link.pid);
    }
    session.link.mailbox.as_mut()
}

pub(crate) unsafe fn post(session: &mut BwrSession, request: Request, out_id: *mut u64) -> BwrStatus {
    if let Err(status) = gate(session) {
        return status;
    }
    let Some(mailbox) = mailbox(session) else { return BwrStatus::NoDll };
    match mailbox.post(&request) {
        Some(id) => {
            *out_id = id | REQUEST_ID;
            BwrStatus::Ok
        }
        None => not_posted(session, "the game did not take the request: its in-game DLL no longer reads requests".to_owned()),
    }
}

pub(crate) fn lobby_shown(session: &mut BwrSession) -> Result<Option<crate::lobby::ShownLobby>, BwrStatus> {
    require_running(session)?;
    Ok(mailbox(session).and_then(|mailbox| {
        let block = mailbox.block();
        let state = block.lobby_state.load(std::sync::atomic::Ordering::Acquire);
        (state != crate::lobby::LOBBY_STATE_NONE).then(|| (state, block.slots()))
    }))
}

pub(crate) fn panel_open(session: &mut BwrSession, name: &str) -> BwrStatus {
    if let Err(status) = require_running(session) {
        return status;
    }
    panel_close(session, name);
    match Panel::open(session.link.pid, name) {
        Ok(panel) => {
            session.link.panels.push(PanelLink { panel, pending: None });
            BwrStatus::Ok
        }
        Err(error) => fail(session, BwrStatus::Failed, error),
    }
}

fn panel_link(session: &mut BwrSession, name: &str) -> Result<usize, BwrStatus> {
    match session.link.panels.iter().position(|link| link.panel.name() == name) {
        Some(index) => Ok(index),
        None => Err(fail(session, BwrStatus::Failed, "the session has no connection to that panel: open it with bwr_panel_open")),
    }
}

fn panel_lost(session: &mut BwrSession, index: usize, error: String) -> BwrStatus {
    session.link.panels.remove(index);
    fail(session, BwrStatus::Failed, error)
}

pub(crate) fn panel_send(session: &mut BwrSession, name: &str, endpoint: &str, data: &str) -> BwrStatus {
    let data = match Value::parse(data) {
        Ok(data) => data,
        Err(error) => return invalid(session, &format!("data_json: {error}")),
    };
    let index = match panel_link(session, name) {
        Ok(index) => index,
        Err(status) => return status,
    };
    match session.link.panels[index].panel.send(endpoint, data) {
        Ok(()) => BwrStatus::Ok,
        Err(error) => panel_lost(session, index, error),
    }
}

pub(crate) fn panel_next(session: &mut BwrSession, name: &str, timeout: std::time::Duration, take: &mut dyn FnMut(&str) -> bool) -> BwrStatus {
    let index = match panel_link(session, name) {
        Ok(index) => index,
        Err(status) => return status,
    };
    let link = &mut session.link.panels[index];
    if link.pending.is_none() {
        match link.panel.next(timeout) {
            Ok(Some(message)) => link.pending = Some(message.to_text()),
            Ok(None) => return BwrStatus::Timeout,
            Err(error) => return panel_lost(session, index, error),
        }
    }
    if link.pending.as_deref().is_some_and(take) {
        link.pending = None;
    }
    BwrStatus::Ok
}

pub(crate) fn panel_close(session: &mut BwrSession, name: &str) {
    session.link.panels.retain(|link| link.panel.name() != name);
}

/// Reads the DAT tables of `sources` from the data files of the install `game` is or lies in, in the calling thread.
pub(crate) fn dat_read(game: &std::path::Path, sources: u64) -> Result<Arc<Frame>, (BwrStatus, String)> {
    let files = bwrapi_game::game_files(game).map_err(|text| (BwrStatus::Failed, text))?;
    Ok(bwrapi_engine::read_dat_files(sources, &files))
}

/// Reads the game's data files in the calling thread, from the install `game` is or lies in.
pub(crate) fn picture_read(
    game: &std::path::Path,
    kind: u32,
    ids: &[u32],
    side: u32,
    flags: u32,
) -> Result<Vec<crate::ReadPicture>, (BwrStatus, String)> {
    let pictures = bwrapi_game::read_game_pictures(game, kind, ids, side, flags).map_err(|text| (BwrStatus::Failed, text))?;
    Ok(pictures
        .into_iter()
        .map(|read| match read {
            Ok(picture) => Ok((picture.width as u32, picture.height as u32, picture.rgba)),
            Err(error) => Err(if error.no_such_picture() { BwrStatus::Invalid } else { BwrStatus::Failed }),
        })
        .collect())
}
