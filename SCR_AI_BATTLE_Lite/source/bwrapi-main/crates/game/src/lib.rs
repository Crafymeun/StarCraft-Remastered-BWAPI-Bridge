//! The code that runs inside the game: the frame hook and the code patches, the commands and requests it runs at the
//! frame boundary, the menus it drives, and what it draws and captures for the sessions of its process.

#![cfg(windows)]

/// Game member functions take `this` in ecx on x86 (thiscall), the C convention on x64.
#[cfg(target_pointer_width = "64")]
macro_rules! member_fn {
    ($(#[$meta:meta])* unsafe fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? $body:block) => {
        $(#[$meta])* unsafe extern "C" fn $name($($arg: $ty),*) $(-> $ret)? $body
    };
}
#[cfg(target_pointer_width = "32")]
macro_rules! member_fn {
    ($(#[$meta:meta])* unsafe fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)? $body:block) => {
        $(#[$meta])* unsafe extern "thiscall" fn $name($($arg: $ty),*) $(-> $ret)? $body
    };
}

mod anchor;
mod automenu;
mod battlenet;
mod bitmap;
pub mod boot;
mod bwapi;
pub mod callback;
mod chat;
mod clock;
mod codehook;
mod coexist;
mod commands;
mod config;
mod detour;
mod dialog;
mod direct;
pub mod draw;
mod events;
mod fileread;
mod fog_sprites;
mod font;
mod gpu;
mod hook;
mod ini;
mod input;
mod instruction;
mod keyboard;
mod leaves;
mod lobby;
mod local_orders;
pub mod mailbox;
mod mapfile;
mod menu_flow;
mod mouse;
mod outside;
mod panel_pages;
mod pictures;
mod publish;
mod queue;
mod random;
mod replayname;
mod request;
mod resources;
mod scenario;
pub mod scene;
mod screen;
mod sections;
mod signals;
mod slots;
mod sound;
mod tcp;
mod transport;
mod tunnel;
mod world_share;

use bwrapi_protocol::overlay::FontEntry;
pub use callback::FrameCallback;
pub use chat::chat_line;
use chat::ChatLine;
pub use draw::DrawError;
use draw::DrawShape;
pub use events::EventQueue;
pub use hook::{callwndproc, hook_main_thread, on_game_thread};
pub use input::InputCallback;
pub use outside::{read_lists_with, ListParts, ListReader};
pub use pictures::{Picture, PictureError};
pub use queue::InputQueue;
pub use sound::{Rule as SoundRule, SoundError};

pub(crate) use bwrapi_client::system::lock;

/// `None` while another thread holds the lock.
pub(crate) fn try_lock<T>(mutex: &std::sync::Mutex<T>) -> Option<std::sync::MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(std::sync::TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

/// Runs `body` at an entry the game or the system calls into, where a panic would unwind into their frames and abort
/// the process. `None` when it panicked; the first panic of each `site` is logged.
pub(crate) fn contained<R>(site: &'static str, body: impl FnOnce() -> R) -> Option<R> {
    static REPORTED: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).ok();
    if result.is_none() {
        let first = {
            let mut reported = lock(&REPORTED);
            let first = !reported.contains(&site);
            if first {
                reported.push(site);
            }
            first
        };
        if first {
            bwapi::log(&format!("{site}: a panic was caught at the entry; the game goes on without that call's work"));
        }
    }
    result
}

pub(crate) fn game_data() -> Option<&'static bwrapi_casc::Storage> {
    open_game_data().ok()
}

pub(crate) fn open_game_data() -> Result<&'static bwrapi_casc::Storage, String> {
    let exe = std::env::current_exe().map_err(|error| format!("the game's path is unknown: {error}"))?;
    game_data_of(&exe)
}

/// The data of the game install that is `game` or holds it, opened once per install.
pub(crate) fn game_data_of(game: &std::path::Path) -> Result<&'static bwrapi_casc::Storage, String> {
    static OPENED: std::sync::Mutex<Vec<(std::path::PathBuf, &'static bwrapi_casc::Storage)>> = std::sync::Mutex::new(Vec::new());
    let install = Some(game.to_path_buf())
        .filter(|folder| folder.join(".build.info").is_file())
        .or_else(|| bwrapi_casc::install_dir(game))
        .ok_or_else(|| format!("neither {} nor a folder above it holds .build.info", game.display()))?;
    let mut opened = lock(&OPENED);
    if let Some((_, storage)) = opened.iter().find(|(known, _)| *known == install) {
        return Ok(storage);
    }
    let storage: &'static _ = Box::leak(Box::new(bwrapi_casc::Storage::open(&install).map_err(|error| error.to_string())?));
    opened.push((install, storage));
    Ok(storage)
}

pub(crate) fn elapsed_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

pub fn frame_callback_set(owner: usize, callback: Option<FrameCallback>, user: *mut std::ffi::c_void) -> Result<(), String> {
    if !hook::installed() {
        return Err("the frame hook is not installed".to_owned());
    }
    callback::set(owner, callback, user);
    Ok(())
}

pub fn remove_frame_callback(owner: usize) {
    callback::set(owner, None, std::ptr::null_mut());
}

pub fn loop_callback_set(owner: usize, callback: Option<FrameCallback>, user: *mut std::ffi::c_void) -> Result<(), String> {
    if !hook::installed() {
        return Err("the frame hook is not installed".to_owned());
    }
    callback::set_loop(owner, callback, user);
    Ok(())
}

pub fn remove_loop_callback(owner: usize) {
    callback::set_loop(owner, None, std::ptr::null_mut());
}

pub fn input_callback_set(owner: usize, callback: Option<InputCallback>, user: *mut std::ffi::c_void) -> Result<(), String> {
    if !hook::installed() {
        return Err("the frame hook is not installed".to_owned());
    }
    input::set(owner, callback, user);
    Ok(())
}

pub fn remove_input_callback(owner: usize) {
    input::set(owner, None, std::ptr::null_mut());
}

/// The text of the input event offered on this thread; `None` outside an input callback.
pub fn input_text() -> Option<String> {
    input::text()
}

pub fn render_callback_set(owner: usize, callback: Option<FrameCallback>, user: *mut std::ffi::c_void) -> Result<(), String> {
    if !hook::installed() {
        return Err("the frame hook is not installed".to_owned());
    }
    callback::set_render(owner, callback, user);
    if !draw::hooked() {
        hook::wake();
    }
    Ok(())
}

pub fn remove_render_callback(owner: usize) {
    callback::set_render(owner, None, std::ptr::null_mut());
}

pub fn set_chat_capture(owner: usize, enable: bool) -> Result<(), String> {
    if !hook::installed() {
        return Err("the frame hook is not installed".to_owned());
    }
    chat::set_capture(owner, enable);
    Ok(())
}

pub fn remove_chat_capture(owner: usize) {
    chat::set_capture(owner, false);
}

pub fn set_draw(
    owner: usize,
    shapes: &[DrawShape],
    text: &[u8],
    pixels: &[u8],
    palette: bool,
    sharp: bool,
    text_colors: &[u32; draw::TEXT_COLORS],
) -> Result<(), DrawError> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook);
    }
    draw::set(owner, shapes, text, pixels, palette, sharp, text_colors)?;
    if !draw::hooked() {
        hook::wake();
    }
    Ok(())
}

/// What [`set_draw`] refuses in a list, for a list another process's game draws.
pub fn check_draw(shapes: &[DrawShape], text: &[u8], pixels: &[u8]) -> Result<(), DrawError> {
    draw::check(shapes, text, pixels)
}

pub fn remove_draw(owner: usize) {
    draw::remove(owner);
}

/// Sets the owner's image `image` to `width` by `height` RGBA `pixels` (`width * height * 4` bytes) drawn as the
/// `image_flag` bits `flags` say; `None` drops it.
pub fn set_image(owner: usize, image: u32, width: usize, height: usize, pixels: Option<&[u8]>, flags: u32) -> Result<(), DrawError> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook);
    }
    draw::set_image(owner, image, width, height, pixels, flags)
}

/// Makes the texture another process shares by `handle` the owner's image `image`, drawn as the `image_flag` bits
/// `flags` say.
pub fn share_image(owner: usize, image: u32, handle: *mut std::ffi::c_void, flags: u32) -> Result<(), DrawError> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook);
    }
    if !draw::hooked() {
        hook::wake();
    }
    draw::share_image(owner, image, handle as isize, flags)
}

/// The width and height `text` (UTF-8) takes as the owner's text shape `shape` draws it in a list of game pixels, or of
/// render pixels when `sharp`. The game's fonts are read on the game's thread only; the owner's fonts on any thread.
pub fn text_size(owner: usize, shape: &DrawShape, text: &[u8], sharp: bool) -> Result<(i32, i32), DrawError> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook);
    }
    draw::text_size(owner, shape, text, sharp)
}

/// Sets the owner's font `number` (above 0) to `font`, its faces from the game's memory or data where it comes from
/// them; `None` drops it.
pub fn set_font(owner: usize, number: u32, font: Option<&FontEntry>) -> Result<(), DrawError> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook);
    }
    set_font_of(None, owner, number, font)
}

pub(crate) fn set_font_in_game(owner: usize, number: u32, font: Option<&FontEntry>) -> Result<(), DrawError> {
    set_font_of(None, owner, number, font)
}

/// Sets a font of a session of this process that draws on the game of process `pid`, so it measures text here as the
/// game draws it: the faces of a game font are read from that game's memory, a font file from its data.
pub fn set_font_here(pid: u32, owner: usize, number: u32, font: Option<&FontEntry>) -> Result<(), DrawError> {
    set_font_of(Some(pid), owner, number, font)
}

/// Sets the owner's font `number`, reading a game font or a file of the game's data from the game of process `pid`
/// (`None`: this process's).
fn set_font_of(pid: Option<u32>, owner: usize, number: u32, font: Option<&FontEntry>) -> Result<(), DrawError> {
    use bwrapi_protocol::overlay::font_source;
    let Some(entry) = font else {
        return font::set(owner, number, None, 0.0, 0, false).map_err(draw::font_error);
    };
    let (size, weight, italic) = (entry.size, entry.weight, entry.italic);
    let set = match entry.source {
        font_source::SYSTEM => font::set(owner, number, Some(&entry.name), size, weight, italic),
        font_source::GAME_DATA => {
            let data = game_storage(pid).ok_or(draw::font_error(font::FontError::FontFileNotFound))?;
            let install = std::ptr::from_ref(data) as usize;
            font::set_file(owner, number, install, &entry.name, || data.read(&entry.name).ok(), size, weight, italic)
        }
        font_source::GAME => {
            let faces = game_font(pid, entry.game_font as usize).ok_or(DrawError::NoGameFont)?;
            font::set_game(owner, number, &faces, size, weight, italic)
        }
        _ => return Err(DrawError::NoFont),
    };
    set.map_err(draw::font_error)
}

/// Game font `font` (0 to 3) of the game of process `pid` (`None`: this process's) as it stands in its memory.
pub fn game_font(pid: Option<u32>, font: usize) -> Option<bwrapi_engine::game_font::GameFont> {
    match pid {
        Some(pid) => {
            let (memory, _) = game_process(pid)?;
            let layout = bwrapi_engine::detect_layout(&memory).ok()?;
            bwrapi_engine::game_font::read(&memory, layout, font)
        }
        None => {
            let (memory, layout) = hook::game_state()?;
            bwrapi_engine::game_font::read(memory, layout, font)
        }
    }
}

pub fn remove_fonts(owner: usize) {
    draw::remove_fonts(owner);
}

/// The game executable of process `pid` and the reader of its memory.
fn game_process(pid: u32) -> Option<(bwrapi_memory::WindowsProcessAttachment, std::path::PathBuf)> {
    let memory = bwrapi_memory::WindowsProcessAttachment::attach_by_pid(bwrapi_memory::ProcessId(pid)).ok()?;
    let game = std::path::PathBuf::from(memory.image_path().ok()?);
    Some((memory, game))
}

/// A reader of the files of the data of the game install that is `game` or holds it (its executable), by name.
pub fn game_files(game: &std::path::Path) -> Result<impl Fn(&str) -> Option<Vec<u8>>, String> {
    let data = game_data_of(game)?;
    Ok(move |name: &str| data.read(name).ok())
}

/// The data of the game install of process `pid` (`None`: this process's game), opened once per install.
fn game_storage(pid: Option<u32>) -> Option<&'static bwrapi_casc::Storage> {
    match pid {
        Some(pid) => game_data_of(&game_process(pid)?.1).ok(),
        None => game_data(),
    }
}

/// The size of `text` in a font of [`set_font_here`]; the game's fonts are measured only inside the game.
pub fn text_size_here(owner: usize, shape: &DrawShape, text: &[u8]) -> Result<(i32, i32), DrawError> {
    if shape.font == 0 {
        return Err(DrawError::GameFontOutside);
    }
    draw::text_size(owner, shape, text, false)
}

/// An `image_state` value for the owner's image `image`.
pub fn image_state(owner: usize, image: u32) -> Result<u32, DrawError> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook);
    }
    Ok(draw::image_state(owner, image))
}

/// Starts, changes or (with `None` or an empty capture) ends the owner's input queue; the queue it reads from.
pub fn set_input_capture(owner: usize, capture: Option<bwrapi_protocol::overlay::Capture>) -> Result<Option<std::sync::Arc<InputQueue>>, String> {
    if !hook::installed() {
        return Err("the frame hook is not installed".to_owned());
    }
    match capture.filter(|capture| !capture.is_empty()) {
        Some(capture) => {
            let queue = queue::of(owner).unwrap_or_else(|| {
                let queue = std::sync::Arc::new(InputQueue::own());
                queue::set(owner, Some(std::sync::Arc::clone(&queue)));
                queue
            });
            queue.capture(capture);
            Ok(Some(queue))
        }
        None => {
            queue::set(owner, None);
            Ok(None)
        }
    }
}

pub fn remove_input_capture(owner: usize) {
    queue::set(owner, None);
}

/// Follows the game event kinds of `mask` (`1 << kind` each) for the owner, into the queue it reads; 0 ends it.
pub fn set_events(owner: usize, mask: u64) -> Result<Option<std::sync::Arc<EventQueue>>, &'static str> {
    events::set(owner, mask)
}

pub fn remove_events(owner: usize) {
    events::remove(owner);
}

/// Sets the owner's sound `number` to the WAV file `wav`; `None` drops it.
pub fn set_sound(owner: usize, number: u32, wav: Option<&[u8]>) -> Result<(), SoundError> {
    sound::set_sound(owner, number, wav)
}

/// Plays the owner's sound `number` at `volume` and `pan`; the voice that plays it.
pub fn play_sound(owner: usize, number: u32, volume: f32, pan: f32, looped: bool) -> Result<u32, &'static str> {
    sound::play(owner, number, volume, pan, looped, None)
}

pub fn has_sound(owner: usize, number: u32) -> bool {
    sound::has_sound(owner, number)
}

/// Stops the owner's voice `voice`, or all of them for `ALL_VOICES`.
pub fn stop_sound(owner: usize, voice: u32) {
    sound::stop(owner, voice);
}

/// Sets or clears the owner's rule on the game's sound `game_sound`.
pub fn set_sound_rule(owner: usize, game_sound: u32, rule: Option<SoundRule>) -> Result<(), &'static str> {
    sound::set_rule(owner, game_sound, rule)
}

pub fn remove_sounds(owner: usize) {
    sound::remove(owner);
}

/// The screen updates the game drew, and a wait for the next one past `seen` (`None` when `timeout` passed first).
pub fn renders() -> u64 {
    outside::renders()
}

pub fn wait_render(seen: u64, timeout: std::time::Duration) -> Option<u64> {
    outside::wait_render(seen, timeout)
}

/// Whether the game's Direct3D 11 device composes the lists.
pub fn composer_ready() -> bool {
    outside::composer_ready()
}

pub fn remove_images(owner: usize) {
    draw::remove_images(owner);
}

pub fn set_hidden_control(owner: usize, screen: &str, id: i16, hidden: bool) -> Result<(), &'static str> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook.message());
    }
    scene::hide_control(owner, screen, id, hidden);
    if !draw::hooked() {
        hook::wake();
    }
    Ok(())
}

pub fn set_hidden_ui(owner: usize, parts: u32) -> Result<(), &'static str> {
    use bwrapi_protocol::scene::{HUD, WORLD};
    let screen_parts = parts & !(WORLD | HUD);
    if screen_parts != 0 {
        scene_ready()?;
    } else if !hook::installed() {
        return Err(DrawError::NoFrameHook.message());
    }
    draw::ui_hide(owner, parts & (WORLD | HUD));
    scene::hide(owner, screen_parts);
    if !draw::hooked() {
        hook::wake();
    }
    Ok(())
}

/// Whether the frame hook is installed and the game's build names where its own screen parts are drawn.
pub fn scene_supported() -> bool {
    scene_ready().is_ok()
}

/// Fails while the frame hook is not installed or the game's build names no `SceneLayout`.
fn scene_ready() -> Result<(), &'static str> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook.message());
    }
    match hook::game_state() {
        Some((_, layout)) if layout.render.scene.is_none() => Err("this game build has no known place of its own screen parts in the draw queue"),
        _ => Ok(()),
    }
}

/// Replaces the owner's tints of the game's own screen with `tints`.
pub fn set_tints(owner: usize, tints: &[bwrapi_protocol::overlay::TintEntry]) -> Result<(), &'static str> {
    scene_ready()?;
    scene::set_tints(owner, tints);
    if !draw::hooked() {
        hook::wake();
    }
    Ok(())
}

pub fn set_cursor_scale(owner: usize, scale: Option<scene::CursorScale>) -> Result<(), &'static str> {
    scene_ready()?;
    scene::scale_cursor(owner, scale);
    if !draw::hooked() {
        hook::wake();
    }
    Ok(())
}

/// Sets the owner's share of the game screen's height the world takes, 0.5 to 1; `None` takes the owner's off.
pub fn set_world_share(owner: usize, share: Option<f32>) -> Result<(), &'static str> {
    scene_ready()?;
    world_share::set(owner, share);
    Ok(())
}

/// Sets the owner's shade of the parts of the map the player has not explored, 0 to below 1; `None` takes the owner's off.
pub fn set_unexplored_shade(owner: usize, shade: Option<f32>) -> Result<(), &'static str> {
    scene_ready()?;
    scene::shade_unexplored(owner, shade);
    if !draw::hooked() {
        hook::wake();
    }
    Ok(())
}

/// The game cursor of the last screen update; `Err` before the first update after the first call.
pub fn cursor_place(owner: usize) -> Result<Option<scene::Cursor>, &'static str> {
    scene_ready()?;
    if !draw::hooked() {
        hook::wake();
    }
    scene::cursor_place(owner).ok_or("the game has drawn no screen since the cursor was first asked for: ask again after its next screen update")
}

pub fn filter_set(owner: usize, kind: u32, strength: f32, params: &[f32]) -> Result<(), DrawError> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook);
    }
    draw::filter_set(owner, kind, strength, params);
    if !draw::hooked() {
        hook::wake();
    }
    Ok(())
}

pub fn remove_filter(owner: usize) {
    draw::clear_filter(owner);
}

pub fn remove_hidden_ui(owner: usize) {
    draw::unhide_ui(owner);
    scene::forget(owner);
    anchor::forget(owner);
    world_share::set(owner, None);
}

/// The rectangle of the target `key` at the last screen update, `None` while it does not show; `Err` before the first
/// update after the owner's first call for it.
pub fn target_rect(owner: usize, key: &bwrapi_protocol::overlay::TargetKey) -> Result<Option<bwrapi_protocol::scene::CursorPlace>, &'static str> {
    scene_ready()?;
    if !draw::hooked() {
        hook::wake();
    }
    anchor::watch(owner, key).ok_or("the game has drawn no screen since this target was first asked for: ask again after its next screen update")
}

/// Ends the owner's watch of the target `key`; `Err` while the scene is not supported.
pub fn target_unwatch(owner: usize, key: &bwrapi_protocol::overlay::TargetKey) -> Result<(), &'static str> {
    scene_ready()?;
    anchor::unwatch(owner, key);
    Ok(())
}

/// The pictures `ids` of the `game_image` kind `kind` of the game install that is `game` or holds it (its executable),
/// read from its data in the calling thread and scaled down to `side` pixels on their longer side (0: as the data holds
/// them), turned by the `image_flag` bits `TINT` and `SD` as a game image is. `Err` when the data cannot be opened.
pub fn read_game_pictures(
    game: &std::path::Path,
    kind: u32,
    ids: &[u32],
    side: u32,
    flags: u32,
) -> Result<Vec<Result<Picture, PictureError>>, String> {
    Ok(pictures::read_scaled(game_data_of(game)?, kind, ids, side, flags))
}

/// Sets the owner's image `image` to the game's own picture `id` of the `game_image` kind `kind`.
pub fn set_game_image(owner: usize, image: u32, kind: u32, id: u32, flags: u32) -> Result<(), DrawError> {
    if !hook::installed() {
        return Err(DrawError::NoFrameHook);
    }
    draw::set_game_image(owner, image, kind, id, flags)
}

/// Gives an engine of this process what its reads take from outside the game memory. Every reader on the game
/// thread gives the same, so the readers of one frame boundary share one read.
pub fn give_read_inputs(engine: &mut bwrapi_engine::Engine) {
    engine.set_turn_watch(hook::turn_watch());
    engine.set_resource_totals(resources::totals());
    engine.set_lobby_races(lobby::races());
    engine.set_scenario(scenario::current());
    engine.set_initial_units(scenario::initial_units());
    engine.set_net(Some(transport::measured()));
    engine.set_render(draw::render_input());
}

pub fn config_string(section: &str, key: &str) -> String {
    ini::string(section, key, "")
}

pub fn config_int(section: &str, key: &str, default: i32) -> i32 {
    ini::int(section, key, default)
}

pub fn instance_number() -> u32 {
    ini::instance_number() as u32
}

pub fn next_chat(owner: usize) -> Option<ChatLine> {
    chat::next(owner)
}

/// Adds `html` before `</head>` of the page of the game's web panel `panel` each time the game serves it, for the owner;
/// `None` takes it off. The pages of several owners go in the order they were first set.
pub fn set_panel_html(owner: usize, panel: &str, html: Option<&[u8]>) -> Result<(), &'static str> {
    panel_pages::set(owner, panel, html)
}

pub fn remove_panel_html(owner: usize) {
    panel_pages::remove(owner);
}

fn features() -> u32 {
    use bwrapi_protocol::status::feature;
    (u32::from(codehook::active()) * feature::EVERY_FRAME)
        | (u32::from(transport::installed()) * feature::RELAY)
        | (u32::from(signals::started()) * feature::SIGNALS)
        | (u32::from(sound::game_sounds_stand()) * feature::GAME_SOUNDS)
        | (u32::from(panel_pages::stands()) * feature::PANEL_HTML)
}

/// The game thread inside a frame callback drains the command lanes here, so a full lane takes a command again.
/// Takes the command lanes named to the game so far, as its watcher does: a session in this process that made a lane
/// has its commands run at the next frame boundary, the one after its frame callback among them.
pub fn take_named_lanes() {
    hook::take_named_lanes();
}

pub fn drain_in_callback() -> bool {
    hook::drain_in_callback()
}

/// Whether this process runs the frame hook, which the callbacks, drawing and chat capture of its sessions need.
pub fn frame_hook_installed() -> bool {
    hook::installed()
}
