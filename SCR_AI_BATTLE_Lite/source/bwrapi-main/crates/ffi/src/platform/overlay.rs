//! The drawing, input and chat calls of a `bwr_open` session: they reach the in-game DLL through the overlay block it shares
//! (`bwrapi_client::Overlay`), and the DLL draws what they hand over among the lists of the game's own sessions. Also the
//! DLL's side of a list: it reads the bytes the session wrote as `bwr_draw` reads a list.

use std::borrow::Cow;
use std::mem::{offset_of, size_of};
use std::sync::Arc;
use std::time::Duration;

use bwrapi_client::{Overlay, OverlayError};
use bwrapi_game::{InputQueue, ListParts};
use bwrapi_protocol::draw::DrawShape;
use bwrapi_protocol::input::InputEvent;
use bwrapi_protocol::overlay::{composer, padded, Capture, EventReader, FilterEntry, FontEntry, ListHead};

use super::in_game::draw_status;
use super::outside::{install_failed, OTHER_BUILD};
use crate::{checked_list, fail, require_running, BwrDrawList, BwrSession, BwrShape, BwrStatus, CheckedList, DRAW_COLORS, DRAW_RESOLUTIONS};

/// The bytes of a caller's list struct from here on carry no pointer, so they go over as they are.
const TAIL: usize = offset_of!(BwrDrawList, reserved) + size_of::<u32>();

/// The queue a `bwr_open_self` session reads its input from.
pub(crate) struct OwnQueue {
    queue: Arc<InputQueue>,
    reader: EventReader,
}

fn opened(session: &mut BwrSession) -> Result<&mut Overlay, BwrStatus> {
    require_running(session)?;
    let standing = match &session.link.overlay {
        Some(overlay) => overlay.standing(),
        None => Overlay::open(session.link.pid).map(|overlay| session.link.overlay = Some(overlay)),
    };
    if let Err(error) = standing {
        return Err(refused(session, error));
    }
    Ok(session.link.overlay.as_mut().expect("opened above"))
}

/// The status of a call the overlay could not hand over; a session the DLL no longer serves is opened anew at the next
/// call.
fn refused(session: &mut BwrSession, error: OverlayError) -> BwrStatus {
    if error == OverlayError::Ended {
        session.link.overlay = None;
    }
    if let Some(status) = install_failed(session) {
        return status;
    }
    let pid = session.link.pid;
    let (status, text) = match error {
        OverlayError::OtherBuild => (BwrStatus::NoDll, OTHER_BUILD.to_owned()),
        OverlayError::NoDll if bwrapi_client::other_build(pid) => (BwrStatus::NoDll, OTHER_BUILD.to_owned()),
        OverlayError::NoDll => (BwrStatus::NoDll, "this game runs no in-game DLL: inject bwrapi.dll to draw on it".to_owned()),
        OverlayError::System(what) => (BwrStatus::Failed, format!("the system could not make {what} of the session")),
        OverlayError::Unreachable => (
            BwrStatus::Unsupported,
            "the game's in-game DLL cannot open the shared memory of this program's session: run the program as the Windows user the game runs as"
                .to_owned(),
        ),
        OverlayError::NoAnswer => (
            BwrStatus::Failed,
            "the game's in-game DLL did not answer the session in 2 seconds: the game may be stopped in a debugger; call again".to_owned(),
        ),
        OverlayError::Ended => (
            BwrStatus::Failed,
            "the game's in-game DLL ended this session's drawing, with its list, images, fonts and input capture: the next call starts anew"
                .to_owned(),
        ),
        OverlayError::Failed(text) => (BwrStatus::Failed, text.to_owned()),
        OverlayError::Invalid(text) => (BwrStatus::Invalid, text.to_owned()),
    };
    fail(session, status, text)
}

fn handed(session: &mut BwrSession, handed: Result<(), OverlayError>) -> BwrStatus {
    match handed {
        Ok(()) => BwrStatus::Ok,
        Err(error) => refused(session, error),
    }
}

/// The list buffer of a list `bwr_draw` took: its head, the tail of the caller's struct, the caller's shapes as they are,
/// its text and its pixels.
struct ListBytes<'a> {
    head: ListHead,
    tail: &'a [u8],
    shapes: &'a [u8],
    text: &'a [u8],
    pixels: &'a [u8],
}

impl<'a> ListBytes<'a> {
    /// # Safety
    /// `list` is NULL or the list `checked` was read from.
    unsafe fn of(list: *const BwrDrawList, checked: &CheckedList<'a>) -> Self {
        let (shape_size, shapes, tail): (usize, &[u8], &[u8]) = match list.is_null() {
            true => (size_of::<BwrShape>(), &[], &[]),
            false => {
                let size = list.cast::<u32>().read_unaligned() as usize;
                let list_ref = &*list;
                let shape_size = list_ref.shape_size as usize;
                let shapes = crate::slice(list_ref.shapes.cast::<u8>(), checked.shapes.len() * shape_size);
                let tail = if size > TAIL { crate::slice(list.cast::<u8>().add(TAIL), size - TAIL) } else { &[] };
                (shape_size, shapes, tail)
            }
        };
        let mut bytes = Self {
            head: ListHead {
                bytes: 0,
                count: (shapes.len() / shape_size.max(1)) as u32,
                shape_size: shape_size as u32,
                text_bytes: checked.text.len() as u32,
                pixel_bytes: checked.pixels.len() as u32,
                colors: checked.colors,
                resolution: checked.resolution,
                reserved: 0,
                text_colors: checked.text_colors,
                tail_bytes: tail.len() as u32,
                padding: 0,
            },
            tail,
            shapes,
            text: checked.text,
            pixels: checked.pixels,
        };
        bytes.head.bytes = bytes.places().4 as u32;
        bytes
    }

    /// Where the tail, the shapes, the text and the pixels start, and the length of it all.
    fn places(&self) -> (usize, usize, usize, usize, usize) {
        let tail = size_of::<ListHead>();
        let shapes = padded(tail + self.tail.len());
        let text = padded(shapes + self.shapes.len());
        let pixels = padded(text + self.text.len());
        (tail, shapes, text, pixels, pixels + self.pixels.len())
    }

    fn write(&self, out: &mut [u8]) {
        let (tail, shapes, text, pixels, _) = self.places();
        out[..tail].copy_from_slice(unsafe { std::slice::from_raw_parts((&self.head as *const ListHead).cast::<u8>(), tail) });
        out[tail..tail + self.tail.len()].copy_from_slice(self.tail);
        out[shapes..shapes + self.shapes.len()].copy_from_slice(self.shapes);
        out[text..text + self.text.len()].copy_from_slice(self.text);
        out[pixels..].copy_from_slice(self.pixels);
    }
}

/// # Safety
/// `list` is NULL or the list `checked` was read from.
pub(crate) unsafe fn draw(session: &mut BwrSession, list: *const BwrDrawList, checked: &CheckedList) -> BwrStatus {
    let shapes = std::slice::from_raw_parts(checked.shapes.as_ptr().cast::<DrawShape>(), checked.shapes.len());
    if let Err(error) = bwrapi_game::check_draw(shapes, checked.text, checked.pixels) {
        session.error = crate::message(error.message());
        return draw_status(error);
    }
    let bytes = ListBytes::of(list, checked);
    let overlay = match opened(session) {
        Ok(overlay) => overlay,
        Err(status) => return status,
    };
    let published = overlay.draw(bytes.head.bytes as usize, |out| bytes.write(out));
    handed(session, published)
}

/// Reads a list buffer as `bwr_draw` reads the caller's list: the struct rebuilt with its pointers into the buffer.
fn read_list(bytes: &[u8]) -> Option<ListParts<'_>> {
    let head = unsafe { bytes.get(..size_of::<ListHead>())?.as_ptr().cast::<ListHead>().read_unaligned() };
    let part = |at: usize, len: usize| bytes.get(at..at.checked_add(len)?);
    let tail = part(size_of::<ListHead>(), head.tail_bytes as usize)?;
    let shapes_at = padded(size_of::<ListHead>() + tail.len());
    let shapes = part(shapes_at, (head.count as usize).checked_mul(head.shape_size as usize)?)?;
    let text_at = padded(shapes_at + shapes.len());
    let text = part(text_at, head.text_bytes as usize)?;
    let pixels = part(padded(text_at + text.len()), head.pixel_bytes as usize)?;
    let list = BwrDrawList {
        size: (TAIL + tail.len()) as u32,
        count: head.count,
        shapes: shapes.as_ptr().cast(),
        text: text.as_ptr(),
        pixels: pixels.as_ptr(),
        shape_size: head.shape_size,
        text_bytes: head.text_bytes,
        pixel_bytes: head.pixel_bytes,
        colors: head.colors,
        text_colors: head.text_colors,
        resolution: head.resolution,
        reserved: head.reserved,
    };
    let mut native = vec![0u8; (TAIL + tail.len()).max(size_of::<BwrDrawList>())];
    unsafe { std::ptr::copy_nonoverlapping((&list as *const BwrDrawList).cast::<u8>(), native.as_mut_ptr(), size_of::<BwrDrawList>()) };
    native[TAIL..TAIL + tail.len()].copy_from_slice(tail);
    let checked = unsafe { checked_list(native.as_ptr().cast::<BwrDrawList>()) }.ok()?;
    // `BwrShape` and `DrawShape` have one layout, checked beside `BwrShape`.
    let shapes = match checked.shapes {
        Cow::Borrowed(shapes) => Cow::Borrowed(unsafe { std::slice::from_raw_parts(shapes.as_ptr().cast::<DrawShape>(), shapes.len()) }),
        Cow::Owned(shapes) => Cow::Owned(shapes.iter().map(|shape| unsafe { std::mem::transmute::<BwrShape, DrawShape>(*shape) }).collect()),
    };
    Some(ListParts {
        shapes,
        text: checked.text,
        pixels: checked.pixels,
        palette: checked.colors == named!(DRAW_COLORS, "PALETTE"),
        sharp: checked.resolution == named!(DRAW_RESOLUTIONS, "RENDER"),
        text_colors: checked.text_colors,
    })
}

/// In the game: the in-game DLL reads the lists of other processes' sessions with [`read_list`].
pub(crate) fn serve_outside() {
    bwrapi_game::read_lists_with(read_list);
}

fn owner(session: &BwrSession) -> usize {
    session as *const BwrSession as usize
}

pub(crate) fn image_set(session: &mut BwrSession, image: u32, width: usize, height: usize, pixels: Option<&[u8]>, flags: u32) -> BwrStatus {
    let overlay = match opened(session) {
        Ok(overlay) => overlay,
        Err(status) => return status,
    };
    let result = match pixels {
        Some(pixels) => overlay.image_pixels(image, width as u32, height as u32, pixels, flags),
        None => overlay.image_remove(image),
    };
    handed(session, result)
}

pub(crate) fn image_share(session: &mut BwrSession, image: u32, handle: u64, flags: u32) -> BwrStatus {
    let overlay = match opened(session) {
        Ok(overlay) => overlay,
        Err(status) => return status,
    };
    let result = overlay.image_share(image, handle, flags);
    handed(session, result)
}

pub(crate) fn image_state(session: &mut BwrSession, image: u32) -> Result<u32, BwrStatus> {
    Ok(opened(session)?.image_state(image))
}

pub(crate) fn font_set(session: &mut BwrSession, font: u32, entry: Option<FontEntry>) -> BwrStatus {
    if let Err(status) = opened(session) {
        return status;
    }
    if let Err(error) = bwrapi_game::set_font_here(session.link.pid, owner(session), font, entry.as_ref()) {
        session.error = crate::message(error.message());
        return draw_status(error);
    }
    let published = match opened(session) {
        Ok(overlay) => overlay.font(font, entry),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn text_size(session: &mut BwrSession, shape: &DrawShape, text: &[u8]) -> Result<(i32, i32), BwrStatus> {
    opened(session)?;
    bwrapi_game::text_size_here(owner(session), shape, text).map_err(|error| {
        session.error = crate::message(error.message());
        draw_status(error)
    })
}

/// The overlay of a session whose game's DLL tells the game's own screen parts apart, when `needed`.
fn with_parts(session: &mut BwrSession, needed: bool) -> Result<&mut Overlay, BwrStatus> {
    if opened(session)?.screen_parts() || !needed {
        return opened(session);
    }
    Err(fail(session, BwrStatus::Unsupported, "this game build has no known place of its own screen parts in the draw queue"))
}

pub(crate) fn ui_hide(session: &mut BwrSession, parts: u32) -> BwrStatus {
    use bwrapi_protocol::scene::{HUD, WORLD};
    let published = match with_parts(session, parts & !(WORLD | HUD) != 0) {
        Ok(overlay) => overlay.hide(parts),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn menu_hide(session: &mut BwrSession, screen: &str, id: i16, hidden: bool) -> BwrStatus {
    let published = match opened(session) {
        Ok(overlay) => overlay.hide_control(screen, id, hidden),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn tint_set(session: &mut BwrSession, tints: Vec<bwrapi_protocol::overlay::TintEntry>) -> BwrStatus {
    let published = match with_parts(session, true) {
        Ok(overlay) => overlay.tints(tints),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn cursor_scale(session: &mut BwrSession, scale: Option<(f32, [f32; 2])>) -> BwrStatus {
    let published = match with_parts(session, true) {
        Ok(overlay) => overlay.cursor_scale(scale),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn world_share(session: &mut BwrSession, share: Option<f32>) -> BwrStatus {
    let published = match with_parts(session, true) {
        Ok(overlay) => overlay.world_share(share),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn unexplored_shade(session: &mut BwrSession, shade: Option<f32>) -> BwrStatus {
    let published = match with_parts(session, true) {
        Ok(overlay) => overlay.unexplored_shade(shade),
        Err(status) => return status,
    };
    handed(session, published)
}

/// The cursor the DLL copied at the last screen update after the session's first call; `BWR_FAILED` before one.
pub(crate) fn cursor_place(session: &mut BwrSession) -> Result<Option<bwrapi_game::scene::Cursor>, BwrStatus> {
    let read = with_parts(session, true)?.cursor();
    match read {
        Ok(Some(copy)) => Ok(copy.drawn.then_some(bwrapi_game::scene::Cursor { place: copy.place, hidden: copy.hidden })),
        Ok(None) => Err(fail(
            session,
            BwrStatus::Failed,
            "the game has drawn no screen since the cursor was first asked for: ask again after its next screen update",
        )),
        Err(error) => Err(refused(session, error)),
    }
}

/// The target's rectangle the DLL copied at the last screen update after the session's first call for it; `BWR_FAILED`
/// before one.
pub(crate) fn target_read(
    session: &mut BwrSession,
    key: &bwrapi_protocol::overlay::TargetKey,
) -> Result<Option<bwrapi_protocol::scene::CursorPlace>, BwrStatus> {
    let read = with_parts(session, true)?.target(key);
    match read {
        Ok(Some(place)) => Ok(place),
        Ok(None) => Err(fail(
            session,
            BwrStatus::Failed,
            "the game has drawn no screen since this target was first asked for: ask again after its next screen update",
        )),
        Err(error) => Err(refused(session, error)),
    }
}

pub(crate) fn target_unwatch(session: &mut BwrSession, key: &bwrapi_protocol::overlay::TargetKey) -> BwrStatus {
    let handed_over = match with_parts(session, true) {
        Ok(overlay) => overlay.unwatch_target(key),
        Err(status) => return status,
    };
    handed(session, handed_over)
}

pub(crate) fn panel_html_set(session: &mut BwrSession, panel: &str, html: Option<&[u8]>) -> BwrStatus {
    use bwrapi_protocol::status::{feature, GameStatus};
    if let Err(status) = opened(session) {
        return status;
    }
    if GameStatus::open(session.link.pid).is_none_or(|status| status.features & feature::PANEL_HTML == 0) {
        return fail(session, BwrStatus::Unsupported, "the game's in-game DLL could not detour the game's sends to its web panels");
    }
    let published = match opened(session) {
        Ok(overlay) => overlay.panel_html(panel, html),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn image_game(session: &mut BwrSession, image: u32, kind: u32, id: u32, flags: u32) -> BwrStatus {
    let overlay = match opened(session) {
        Ok(overlay) => overlay,
        Err(status) => return status,
    };
    let result = overlay.image_game(image, kind, id, flags);
    handed(session, result)
}

pub(crate) fn filter_set(session: &mut BwrSession, kind: u32, strength: f32, params: &[f32]) -> BwrStatus {
    let filter = (kind != 0 && strength > 0.0).then(|| {
        let mut values = [0.0; bwrapi_protocol::draw::FILTER_PARAMS];
        values.iter_mut().zip(params).for_each(|(value, param)| *value = *param);
        FilterEntry { kind, strength, params: values }
    });
    let published = match opened(session) {
        Ok(overlay) => overlay.filter(filter),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn input_capture(session: &mut BwrSession, capture: Capture) -> BwrStatus {
    if session.is_self {
        return match bwrapi_game::set_input_capture(owner(session), Some(capture)) {
            Ok(Some(queue)) => {
                if session.link.queue.as_ref().is_none_or(|own| !Arc::ptr_eq(&own.queue, &queue)) {
                    session.link.queue = Some(OwnQueue { reader: EventReader::new(queue.ring()), queue });
                }
                BwrStatus::Ok
            }
            Ok(None) => {
                session.link.queue = None;
                BwrStatus::Ok
            }
            Err(text) => fail(session, BwrStatus::Unsupported, text),
        };
    }
    let published = match opened(session) {
        Ok(overlay) => overlay.capture(capture),
        Err(status) => return status,
    };
    handed(session, published)
}

/// The events queued for the session since its last poll and the count it lost; an event with text ends them.
pub(crate) fn input_poll(session: &mut BwrSession, out: &mut [InputEvent]) -> Result<(usize, u64), BwrStatus> {
    if session.is_self {
        let link = &mut session.link;
        return Ok(match link.queue.as_mut() {
            Some(own) => own.reader.read(own.queue.ring(), out, &mut link.queued_text),
            None => (0, 0),
        });
    }
    Ok(opened(session)?.poll(out))
}

pub(crate) fn capture_chat(session: &mut BwrSession, enable: bool) -> BwrStatus {
    if session.is_self {
        return match bwrapi_game::set_chat_capture(owner(session), enable) {
            Ok(()) => BwrStatus::Ok,
            Err(text) => fail(session, BwrStatus::Unsupported, text),
        };
    }
    let published = match opened(session) {
        Ok(overlay) => overlay.chat(enable),
        Err(status) => return status,
    };
    handed(session, published)
}

pub(crate) fn next_chat(session: &mut BwrSession) -> Option<(u32, u32, Vec<u8>)> {
    let line = match session.is_self {
        true => bwrapi_game::next_chat(owner(session)),
        false => session.link.overlay.as_mut()?.chat_next(),
    };
    line.map(|line| (line.kind, line.player, line.text))
}

/// The text of the last event `bwr_input_poll` handed out with text; `None` before one.
pub(crate) fn polled_text(session: &BwrSession) -> Option<String> {
    match session.is_self {
        true => session.link.queue.as_ref().map(|_| session.link.queued_text.clone()),
        false => session.link.overlay.as_ref().map(|overlay| overlay.text().to_owned()),
    }
}

pub(crate) fn render_wait(session: &mut BwrSession, timeout: Duration) -> Result<u64, BwrStatus> {
    if session.is_self {
        if bwrapi_game::on_game_thread() {
            return Err(fail(
                session,
                BwrStatus::Invalid,
                "bwr_render_wait waits for the game thread, which draws the screen: call it on another thread",
            ));
        }
        if !bwrapi_game::frame_hook_installed() {
            return Err(fail(session, BwrStatus::Unsupported, "this process runs no frame hook"));
        }
        let seen = *session.link.renders_seen.get_or_insert_with(bwrapi_game::renders);
        return match bwrapi_game::wait_render(seen, timeout) {
            Some(renders) => {
                session.link.renders_seen = Some(renders);
                Ok(renders)
            }
            None => Err(fail(session, BwrStatus::Timeout, "the game drew no screen update in the time given")),
        };
    }
    match opened(session)?.wait_render(timeout) {
        Some(renders) => Ok(renders),
        None => Err(fail(session, BwrStatus::Timeout, "the game drew no screen update in the time given")),
    }
}

/// What the DLL of a game a session can draw on does: compose with the game's Direct3D 11 device, and tell the game's own
/// screen parts apart.
pub(crate) struct Screen {
    pub(crate) composed: bool,
    pub(crate) parts: bool,
}

pub(crate) fn screen(pid: u32) -> Option<Screen> {
    Overlay::probe(pid).map(|(state, parts)| Screen { composed: state == composer::READY, parts })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list_of(shapes: &[BwrShape], text: &[u8], pixels: &[u8]) -> BwrDrawList {
        let mut list: BwrDrawList = unsafe { std::mem::zeroed() };
        (list.size, list.count, list.shapes, list.shape_size) =
            (size_of::<BwrDrawList>() as u32, shapes.len() as u32, shapes.as_ptr(), size_of::<BwrShape>() as u32);
        (list.text, list.text_bytes, list.pixels, list.pixel_bytes) = (text.as_ptr(), text.len() as u32, pixels.as_ptr(), pixels.len() as u32);
        (list.resolution, list.text_colors[3]) = (named!(DRAW_RESOLUTIONS, "RENDER"), 0xff00_ff00);
        list
    }

    unsafe fn carried(list: *const BwrDrawList) -> Vec<u8> {
        let checked = checked_list(list).unwrap();
        let bytes = ListBytes::of(list, &checked);
        let mut out = vec![0u8; bytes.head.bytes as usize];
        bytes.write(&mut out);
        out
    }

    #[test]
    fn a_list_reads_back_in_the_game_as_the_draw_call_read_it() {
        let text = BwrShape { kind: 1, coordinates: 1, data_len: 5, font: 2, wrap_width: 40, ..BwrShape::default() };
        let image = BwrShape { kind: 8, coordinates: 1, extra1: 1, extra2: 2, data_len: 8, ..BwrShape::default() };
        let shapes = [text, image];
        let pixels = [9u8; 8];
        let list = list_of(&shapes, b"hello", &pixels);
        let bytes = unsafe { carried(&list) };
        let read = read_list(&bytes).unwrap();
        assert!(matches!(read.shapes, Cow::Borrowed(_)), "shapes of this build are read where they lie");
        assert_eq!(read.shapes.len(), 2);
        assert_eq!((read.shapes[0].font, read.shapes[0].wrap_width, read.shapes[1].extra2), (2, 40, 2));
        assert_eq!((read.text, read.pixels, read.sharp, read.palette, read.text_colors[3]), (&b"hello"[..], &pixels[..], true, false, 0xff00_ff00));
        assert!(read_list(&bytes[..bytes.len() - 1]).is_none(), "a cut buffer is no list");
    }

    #[test]
    fn shapes_and_lists_of_other_sizes_go_over_as_the_caller_wrote_them() {
        let stride = size_of::<BwrShape>() + 8;
        let shapes: Vec<u8> = (0..3)
            .flat_map(|index| {
                let shape = BwrShape { kind: 2, coordinates: 1, x2: index + 1, y2: 4, ..BwrShape::default() };
                let mut bytes = unsafe { std::slice::from_raw_parts((&shape as *const BwrShape).cast::<u8>(), size_of::<BwrShape>()) }.to_vec();
                bytes.resize(stride, 0);
                bytes
            })
            .collect();
        let mut list = list_of(&[], b"", &[]);
        (list.shapes, list.count, list.shape_size) = (shapes.as_ptr().cast(), 3, stride as u32);
        let read_back = |list: &[u8]| {
            let bytes = unsafe { carried(list.as_ptr().cast()) };
            let read = read_list(&bytes).unwrap();
            assert!(matches!(read.shapes, Cow::Owned(_)));
            read.shapes.iter().map(|shape| (shape.x2, shape.font)).collect::<Vec<_>>()
        };
        let plain = unsafe { std::slice::from_raw_parts((&list as *const BwrDrawList).cast::<u8>(), size_of::<BwrDrawList>()) }.to_vec();
        assert_eq!(read_back(&plain), [(1, 0), (2, 0), (3, 0)]);
        let mut longer = plain.clone();
        longer.extend_from_slice(&[0; 8]);
        longer[..4].copy_from_slice(&((size_of::<BwrDrawList>() + 8) as u32).to_le_bytes());
        assert_eq!(read_back(&longer), [(1, 0), (2, 0), (3, 0)], "columns a newer caller adds go over unread");
        let bytes = unsafe { carried(longer.as_ptr().cast()) };
        let head = unsafe { bytes.as_ptr().cast::<ListHead>().read_unaligned() };
        assert_eq!(head.tail_bytes as usize, size_of::<BwrDrawList>() + 8 - TAIL);
    }

    #[test]
    fn a_list_goes_whole_through_the_swap_and_reads_back_as_the_draw_call_read_it() {
        use bwrapi_protocol::overlay::{SessionNames, Swap, SwapReader, SwapWriter};
        let names = SessionNames { pid: std::process::id(), holder: std::process::id(), session: 0x11_0001 };
        let swap = Swap { middle: Default::default(), generations: Default::default() };
        swap.reset();
        let (mut writer, mut reader) = (SwapWriter::new("list"), SwapReader::new("list"));
        let shapes = [
            BwrShape { kind: 1, coordinates: 1, data_len: 2, ..BwrShape::default() },
            BwrShape { kind: 2, coordinates: 1, x2: 9, ..BwrShape::default() },
        ];
        for text in [&b"hi"[..], b"yo"] {
            let list = list_of(&shapes, text, &[]);
            let checked = unsafe { checked_list(&list) }.unwrap();
            let bytes = unsafe { ListBytes::of(&list, &checked) };
            assert!(writer.publish(&swap, &names, bytes.head.bytes as usize, |out| bytes.write(out)));
        }
        let read = read_list(reader.take(&swap, &names).unwrap()).unwrap();
        assert_eq!((read.shapes.len(), read.shapes[1].x2, read.text), (2, 9, &b"yo"[..]));
    }

    #[test]
    fn a_head_that_names_more_than_its_buffer_is_no_list() {
        let list = list_of(&[BwrShape { kind: 2, coordinates: 1, ..BwrShape::default() }], b"", &[]);
        let bytes = unsafe { carried(&list) };
        for (at, value) in [(1, u32::MAX), (2, u32::MAX), (3, u32::MAX), (4, u32::MAX), (40, u32::MAX)] {
            let mut garbage = bytes.clone();
            garbage[at * 4..at * 4 + 4].copy_from_slice(&value.to_le_bytes());
            if at == 1 {
                garbage[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
            }
            assert!(read_list(&garbage).is_none(), "{at}");
        }
    }

    #[test]
    fn a_list_another_process_draws_is_refused_as_the_game_refuses_it() {
        let shapes = [BwrShape { kind: 1, coordinates: 1, data_offset: 1, data_len: 5, ..BwrShape::default() }];
        let list = list_of(&shapes, b"abc", &[]);
        let checked = unsafe { checked_list(&list) }.unwrap();
        let shapes = unsafe { std::slice::from_raw_parts(checked.shapes.as_ptr().cast::<DrawShape>(), checked.shapes.len()) };
        let error = bwrapi_game::check_draw(shapes, checked.text, checked.pixels).unwrap_err();
        assert_eq!(draw_status(error), BwrStatus::Invalid);
    }

    #[test]
    fn a_list_the_draw_call_refuses_is_not_drawn() {
        let shapes = [BwrShape { kind: 2, coordinates: 1, ..BwrShape::default() }];
        let list = list_of(&shapes, b"", &[]);
        let mut bytes = unsafe { carried(&list) };
        let kind_at = padded(size_of::<ListHead>());
        bytes[kind_at] = 99;
        assert!(read_list(&bytes).is_none());
    }
}
