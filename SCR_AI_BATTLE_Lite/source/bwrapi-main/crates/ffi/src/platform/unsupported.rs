//! Other systems run no game: every call that would reach one is unsupported.

use std::ffi::c_void;
use std::sync::Arc;

use bwrapi_engine::command::UnitCommand;
use bwrapi_engine::{Error, Frame};

use bwrapi_protocol::requests::Request;
use bwrapi_protocol::Lookup;

use crate::{fail, BwrDrawList, BwrInputCallback, BwrRunningGame, BwrSession, BwrShape, BwrStatus, CheckedList, Ended};

const WINDOWS: &str = "the game and its in-game DLL run on Windows only";

fn unsupported(session: &mut BwrSession) -> BwrStatus {
    fail(session, BwrStatus::Unsupported, WINDOWS)
}

pub(crate) fn open(_pid: u32) -> Result<BwrSession, (BwrStatus, String)> {
    Err((BwrStatus::Unsupported, WINDOWS.to_owned()))
}

pub(crate) fn attach_self(_session: &mut BwrSession) {}

pub(crate) fn frame_callback_set(session: &mut BwrSession, _callback: Option<extern "C" fn(*mut c_void)>, _user: *mut c_void) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn loop_callback_set(session: &mut BwrSession, _callback: Option<extern "C" fn(*mut c_void)>, _user: *mut c_void) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn input_callback_set(session: &mut BwrSession, _callback: Option<BwrInputCallback>, _user: *mut c_void) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn input_text(_session: &BwrSession) -> Option<String> {
    None
}

pub(crate) fn panel_html_set(session: &mut BwrSession, _panel: &str, _html: Option<&[u8]>) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn input_capture(session: &mut BwrSession, _capture: bwrapi_protocol::overlay::Capture) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn input_poll(session: &mut BwrSession, _out: &mut [bwrapi_protocol::input::InputEvent]) -> Result<(usize, u64), BwrStatus> {
    Err(unsupported(session))
}

pub(crate) fn render_wait(session: &mut BwrSession, _timeout: std::time::Duration) -> Result<u64, BwrStatus> {
    Err(unsupported(session))
}

pub(crate) fn image_state(session: &mut BwrSession, _image: u32) -> Result<u32, BwrStatus> {
    Err(unsupported(session))
}

pub(crate) fn render_callback_set(session: &mut BwrSession, _callback: Option<extern "C" fn(*mut c_void)>, _user: *mut c_void) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn follow_dll(_session: &mut BwrSession) {}

pub(crate) fn acquire(session: &mut BwrSession) -> Result<Arc<Frame>, Error> {
    session.engine.acquire()
}

pub(crate) fn on_game_thread() -> bool {
    false
}

pub(crate) unsafe fn submit(session: &mut BwrSession, _parsed: &[UnitCommand], _out_ids: *mut u64) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn lookup(session: &mut BwrSession, _id: u64) -> Result<(Lookup<Ended>, &'static str), BwrStatus> {
    Err(unsupported(session))
}

pub(crate) fn inject(_pid: u32, _module: Option<&str>, _export: Option<&str>) -> Result<(), (BwrStatus, String)> {
    Err((BwrStatus::Unsupported, WINDOWS.to_owned()))
}

pub(crate) fn config_string(_section: &str, _key: &str) -> String {
    String::new()
}

pub(crate) fn config_int(_section: &str, _key: &str, default: i32) -> i32 {
    default
}

pub(crate) fn instance_number() -> u32 {
    1
}

pub(crate) fn running_games() -> Result<Vec<BwrRunningGame>, (BwrStatus, String)> {
    Err((BwrStatus::Unsupported, WINDOWS.to_owned()))
}

pub(crate) fn post_key(session: &mut BwrSession, _key: u32, _action: u32) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn post_mouse(session: &mut BwrSession, _x: i32, _y: i32, _action: u32) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn capture_chat(session: &mut BwrSession, _enable: bool) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn next_chat(_session: &mut BwrSession) -> Option<(u32, u32, Vec<u8>)> {
    None
}

pub(crate) unsafe fn draw(session: &mut BwrSession, _list: *const BwrDrawList, _checked: &CheckedList) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn image_set(session: &mut BwrSession, _image: u32, _width: usize, _height: usize, _pixels: Option<&[u8]>, _flags: u32) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn text_size(session: &mut BwrSession, _shape: &BwrShape, _text: &[u8], _resolution: u32) -> Result<(i32, i32), BwrStatus> {
    Err(unsupported(session))
}

pub(crate) fn font_set(session: &mut BwrSession, _font: u32, _entry: Option<bwrapi_protocol::overlay::FontEntry>) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn image_share(session: &mut BwrSession, _image: u32, _handle: *mut c_void, _flags: u32) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn ui_hide(session: &mut BwrSession, _parts: u32) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn menu_hide(session: &mut BwrSession, _screen: &str, _id: i16, _hidden: bool) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn tint_set(session: &mut BwrSession, _tints: Vec<bwrapi_protocol::overlay::TintEntry>) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn cursor_scale(session: &mut BwrSession, _scale: Option<(f32, [f32; 2])>) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn world_share(session: &mut BwrSession, _share: Option<f32>) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn unexplored_shade(session: &mut BwrSession, _shade: Option<f32>) -> BwrStatus {
    unsupported(session)
}

#[derive(Clone, Copy)]
pub(crate) struct Cursor {
    pub(crate) place: bwrapi_protocol::scene::CursorPlace,
    pub(crate) hidden: bool,
}

pub(crate) fn cursor_place(session: &mut BwrSession) -> Result<Option<Cursor>, BwrStatus> {
    Err(unsupported(session))
}

pub(crate) fn target_read(
    session: &mut BwrSession,
    _key: &bwrapi_protocol::overlay::TargetKey,
) -> Result<Option<bwrapi_protocol::scene::CursorPlace>, BwrStatus> {
    Err(unsupported(session))
}

pub(crate) fn target_unwatch(session: &mut BwrSession, _key: &bwrapi_protocol::overlay::TargetKey) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn image_game(session: &mut BwrSession, _image: u32, _kind: u32, _id: u32, _flags: u32) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn filter_set(session: &mut BwrSession, _kind: u32, _strength: f32, _params: &[f32]) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn start(
    _executable: &str,
    _arguments: &str,
    _directory: Option<&str>,
    _bwrapi: Option<&str>,
    _environment: Option<&[(String, String)]>,
    _other_instances: bool,
) -> Result<u32, (BwrStatus, String)> {
    Err((BwrStatus::Unsupported, WINDOWS.to_owned()))
}

pub(crate) fn match_id(_session: &BwrSession) -> u32 {
    u32::MAX
}

pub(crate) fn capabilities(session: &mut BwrSession) -> Result<u64, BwrStatus> {
    Err(unsupported(session))
}

pub(crate) unsafe fn post(session: &mut BwrSession, _request: Request, _out_id: *mut u64) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn lobby_shown(_session: &mut BwrSession) -> Result<Option<crate::lobby::ShownLobby>, BwrStatus> {
    Ok(None)
}

pub(crate) fn panel_open(session: &mut BwrSession, _name: &str) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn panel_send(session: &mut BwrSession, _name: &str, _endpoint: &str, _data: &str) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn panel_next(session: &mut BwrSession, _name: &str, _timeout: std::time::Duration, _take: &mut dyn FnMut(&str) -> bool) -> BwrStatus {
    unsupported(session)
}

pub(crate) fn panel_close(_session: &mut BwrSession, _name: &str) {}

pub(crate) fn dat_read(_game: &std::path::Path, _sources: u64) -> Result<Arc<Frame>, (BwrStatus, String)> {
    Err((BwrStatus::Unsupported, WINDOWS.to_owned()))
}

pub(crate) fn picture_read(
    _game: &std::path::Path,
    _kind: u32,
    _ids: &[u32],
    _side: u32,
    _flags: u32,
) -> Result<Vec<crate::ReadPicture>, (BwrStatus, String)> {
    Err((BwrStatus::Unsupported, WINDOWS.to_owned()))
}
