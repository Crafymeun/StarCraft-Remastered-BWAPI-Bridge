//! The game's web panels load their pages from the game's own HTTP server on 127.0.0.1, which answers through Winsock
//! in the game's process. A detour on `WSASend` adds the HTML the sessions registered for a panel to its page on the way
//! out: a response is held per socket from its status line until its `Content-Length` body is whole, then goes out in
//! one piece with the HTML before `</head>` and the length to match. `closesocket` first sends what a socket still holds.
//! Both are detours at the entry of system functions, so a game the DLL entered late takes them too.

use std::ffi::c_void;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows_sys::Win32::Networking::WinSock::{
    WSAGetLastError, WSAPoll, WSASetLastError, POLLWRNORM, SOCKET, SOCKET_ERROR, WSABUF, WSAEWOULDBLOCK, WSAPOLLFD,
};

/// A header not whole by here, or a body longer than this, goes out as the game wrote it.
const HEADER_LIMIT: usize = 8 << 10;
const BODY_LIMIT: usize = 64 << 10;
/// The responses held at once; one more goes out as the game wrote it.
const HOLDERS: usize = 8;
/// How long a send of a held response waits for a socket whose buffer is full before it fails as the game's own would.
const SEND_WAIT: Duration = Duration::from_secs(5);

type WsaSend = unsafe extern "system" fn(SOCKET, *const WSABUF, u32, *mut u32, u32, *mut c_void, *mut c_void) -> i32;
type CloseSocket = unsafe extern "system" fn(SOCKET) -> i32;

static SEND: AtomicUsize = AtomicUsize::new(0);
static CLOSE: AtomicUsize = AtomicUsize::new(0);
/// Registered pages plus held responses: while it is 0 the detours pass every call straight on.
static WATCH: AtomicUsize = AtomicUsize::new(0);
static REGISTERED: AtomicUsize = AtomicUsize::new(0);
static PAGES: Mutex<Pages> = Mutex::new(Pages(Vec::new()));

struct Holder {
    socket: AtomicUsize,
    bytes: Mutex<Vec<u8>>,
}

static HELD: [Holder; HOLDERS] = [const { Holder { socket: AtomicUsize::new(0), bytes: Mutex::new(Vec::new()) } }; HOLDERS];

pub(crate) fn install() {
    if SEND.load(Acquire) != 0 || CLOSE.load(Acquire) != 0 {
        return;
    }
    // `closesocket` first: a response may be held only where its socket's close sends it.
    let detoured = crate::detour::detour("ws2_32.dll", b"closesocket\0", close_socket as *const () as usize, &CLOSE)
        .and_then(|()| crate::detour::detour("ws2_32.dll", b"WSASend\0", wsa_send as *const () as usize, &SEND));
    if let Err(refusal) = detoured {
        crate::bwapi::log(&format!("panel pages: cannot detour Winsock: {refusal}"));
    }
}

/// Whether the detours stand, so registered HTML reaches the panels' pages.
pub(crate) fn stands() -> bool {
    SEND.load(Acquire) != 0 && CLOSE.load(Acquire) != 0
}

/// Registers `html` for the owner's page of `panel`, or with `None` takes it off.
pub(crate) fn set(owner: usize, panel: &str, html: Option<&[u8]>) -> Result<(), &'static str> {
    if !stands() {
        return Err("the in-game DLL could not detour the game's sends to its web panels");
    }
    let mut pages = crate::lock(&PAGES);
    pages.set(owner, panel, html);
    counted(&pages);
    Ok(())
}

/// Makes `entries` the owner's pages, a page it kept staying in its place among the others.
pub(crate) fn replace(owner: usize, entries: &[(String, Vec<u8>)]) {
    let mut pages = crate::lock(&PAGES);
    pages.replace(owner, entries);
    counted(&pages);
}

pub(crate) fn remove(owner: usize) {
    replace(owner, &[]);
}

fn counted(pages: &Pages) {
    let now = pages.0.len();
    let before = REGISTERED.swap(now, AcqRel);
    if now > before {
        WATCH.fetch_add(now - before, AcqRel);
    } else {
        WATCH.fetch_sub(before - now, AcqRel);
    }
}

struct Page {
    owner: usize,
    panel: String,
    html: Vec<u8>,
}

/// The registered pages in the order they were first registered.
struct Pages(Vec<Page>);

impl Pages {
    fn set(&mut self, owner: usize, panel: &str, html: Option<&[u8]>) {
        let at = self.0.iter().position(|page| page.owner == owner && page.panel == panel);
        match (at, html) {
            (Some(at), Some(html)) => self.0[at].html = html.to_vec(),
            (Some(at), None) => {
                self.0.remove(at);
            }
            (None, Some(html)) => self.0.push(Page { owner, panel: panel.to_owned(), html: html.to_vec() }),
            (None, None) => {}
        }
    }

    fn replace(&mut self, owner: usize, entries: &[(String, Vec<u8>)]) {
        self.0.retain(|page| page.owner != owner || entries.iter().any(|(panel, _)| *panel == page.panel));
        for (panel, html) in entries {
            self.set(owner, panel, Some(html));
        }
    }

    /// The HTML of every page of `panel`, in order.
    fn html(&self, panel: &str) -> Vec<u8> {
        self.0.iter().filter(|page| page.panel == panel).flat_map(|page| page.html.iter().copied()).collect()
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|window| window == needle)
}

fn header_end(bytes: &[u8]) -> Option<usize> {
    find(bytes, b"\r\n\r\n").map(|at| at + 4)
}

fn content_length(header: &[u8]) -> Option<usize> {
    header.split(|byte| *byte == b'\n').find_map(|line| {
        let (name, value) = line.split_at(line.iter().position(|byte| *byte == b':')?);
        name.eq_ignore_ascii_case(b"content-length").then(|| std::str::from_utf8(&value[1..]).ok()?.trim().parse().ok()).flatten()
    })
}

fn status_ok(header: &[u8]) -> bool {
    header.split(|byte| *byte == b' ').nth(1) == Some(b"200")
}

/// The panel a page is for, from its `<route path="panel/<Name>">`.
fn panel_of(body: &[u8]) -> Option<&str> {
    const ROUTE: &[u8] = b"<route path=\"panel/";
    let at = find(body, ROUTE)? + ROUTE.len();
    let end = at + body[at..].iter().position(|byte| *byte == b'"')?;
    let name = &body[at..end];
    let named = !name.is_empty() && name.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_');
    named.then(|| std::str::from_utf8(name).ok()).flatten()
}

/// The response with the HTML `html_of` gives for its panel before `</head>` and its `Content-Length` to match; `None`
/// when it is no panel page or no HTML is registered for its panel.
fn with_html(response: &[u8], html_of: impl FnOnce(&str) -> Vec<u8>) -> Option<Vec<u8>> {
    let end = header_end(response)?;
    let header = &response[..end];
    let length = content_length(header)?;
    let body = response.get(end..end.checked_add(length)?)?;
    let head_end = find(body, b"</head>")?;
    let html = html_of(panel_of(body)?);
    if html.is_empty() {
        return None;
    }
    let mut out = Vec::with_capacity(response.len() + html.len() + 8);
    for line in header[..end - 2].split_inclusive(|byte| *byte == b'\n') {
        match line.iter().position(|byte| *byte == b':') {
            Some(colon) if line[..colon].eq_ignore_ascii_case(b"content-length") => {
                out.extend_from_slice(&line[..colon]);
                out.extend_from_slice(format!(": {}\r\n", length + html.len()).as_bytes());
            }
            _ => out.extend_from_slice(line),
        }
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(&body[..head_end]);
    out.extend_from_slice(&html);
    out.extend_from_slice(&response[end + head_end..]);
    Some(out)
}

/// Whether the bytes a socket holds wait for more of their response.
fn waits(held: &[u8]) -> bool {
    let Some(end) = header_end(held) else { return held.len() <= HEADER_LIMIT };
    let header = &held[..end];
    status_ok(header) && content_length(header).is_some_and(|length| length <= BODY_LIMIT && held.len() < end + length)
}

/// Adds `data` to what a socket holds: what goes out now, or `None` while the response waits for more.
fn feed<'a>(held: &mut Vec<u8>, data: impl IntoIterator<Item = &'a [u8]>, html_of: impl FnOnce(&str) -> Vec<u8>) -> Option<Vec<u8>> {
    data.into_iter().for_each(|part| held.extend_from_slice(part));
    if waits(held) {
        return None;
    }
    let response = std::mem::take(held);
    Some(with_html(&response, html_of).unwrap_or(response))
}

fn starts_response<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> bool {
    const START: &[u8] = b"HTTP/1.";
    let mut at = 0;
    for part in parts {
        let take = part.len().min(START.len() - at);
        if part[..take] != START[at..at + take] {
            return false;
        }
        at += take;
        if at == START.len() {
            return true;
        }
    }
    false
}

fn holder_of(socket: SOCKET) -> Option<&'static Holder> {
    HELD.iter().find(|holder| holder.socket.load(Acquire) == socket)
}

fn claim(socket: SOCKET) -> Option<&'static Holder> {
    if socket == 0 {
        return None;
    }
    let holder = HELD.iter().find(|holder| holder.socket.compare_exchange(0, socket, AcqRel, Relaxed).is_ok())?;
    WATCH.fetch_add(1, AcqRel);
    Some(holder)
}

/// Frees a holder whose bytes were taken; its lock is still held, so the next claim finds them empty.
fn release(holder: &Holder) {
    holder.socket.store(0, Release);
    WATCH.fetch_sub(1, AcqRel);
}

unsafe fn original_send() -> WsaSend {
    std::mem::transmute(SEND.load(Acquire))
}

/// Sends all of `bytes` through the original `WSASend`, waiting while a non-blocking socket's buffer is full; the error
/// of the failing send otherwise.
unsafe fn send_all(socket: SOCKET, mut bytes: &[u8], flags: u32) -> Result<(), i32> {
    let deadline = Instant::now() + SEND_WAIT;
    while !bytes.is_empty() {
        let buffer = WSABUF { len: bytes.len().min(u32::MAX as usize) as u32, buf: bytes.as_ptr().cast_mut() };
        let mut sent = 0u32;
        if original_send()(socket, &buffer, 1, &mut sent, flags, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
            bytes = &bytes[(sent as usize).min(bytes.len())..];
            continue;
        }
        let error = WSAGetLastError();
        let left = deadline.saturating_duration_since(Instant::now());
        if error != WSAEWOULDBLOCK || left.is_zero() {
            return Err(error);
        }
        let mut poll = WSAPOLLFD { fd: socket, events: POLLWRNORM, revents: 0 };
        WSAPoll(&mut poll, 1, left.as_millis() as i32);
    }
    Ok(())
}

/// The bytes of a `WSASend`'s buffers, where they lie.
unsafe fn parts<'a>(buffers: *const WSABUF, count: u32) -> impl Iterator<Item = &'a [u8]> + Clone {
    let buffers = if buffers.is_null() { &[][..] } else { std::slice::from_raw_parts(buffers, count as usize) };
    buffers
        .iter()
        .filter(|buffer| !buffer.buf.is_null() && buffer.len != 0)
        .map(|buffer| std::slice::from_raw_parts(buffer.buf.cast_const(), buffer.len as usize))
}

/// The answer of a `WSASend` that took a response's bytes, or `None` to pass the call on as it came.
unsafe fn held_send(socket: SOCKET, buffers: *const WSABUF, count: u32, sent: *mut u32, flags: u32, overlapped: *mut c_void) -> Option<i32> {
    let data = parts(buffers, count);
    let holder = match holder_of(socket) {
        Some(holder) => holder,
        None if overlapped.is_null() && REGISTERED.load(Acquire) != 0 && starts_response(data.clone()) => claim(socket)?,
        None => return None,
    };
    let mut held = crate::lock(&holder.bytes);
    let out = if overlapped.is_null() {
        let total: usize = data.clone().map(<[u8]>::len).sum();
        let out = feed(&mut held, data, |panel| crate::lock(&PAGES).html(panel));
        if !sent.is_null() {
            *sent = total as u32;
        }
        let Some(out) = out else { return Some(0) };
        out
    } else {
        // An overlapped send goes after the bytes the game took as sent.
        std::mem::take(&mut *held)
    };
    release(holder);
    drop(held);
    match send_all(socket, &out, flags) {
        Ok(()) if overlapped.is_null() => Some(0),
        Ok(()) => None,
        Err(error) => {
            WSASetLastError(error);
            Some(SOCKET_ERROR)
        }
    }
}

/// Lets go of the bytes a socket holds, for the call that held them goes on as the game wrote it.
fn drop_held(socket: SOCKET) {
    if let Some(holder) = holder_of(socket) {
        let mut held = crate::lock(&holder.bytes);
        held.clear();
        release(holder);
    }
}

unsafe extern "system" fn wsa_send(
    socket: SOCKET,
    buffers: *const WSABUF,
    count: u32,
    sent: *mut u32,
    flags: u32,
    overlapped: *mut c_void,
    routine: *mut c_void,
) -> i32 {
    if WATCH.load(Acquire) != 0 {
        match crate::contained("panel pages", || held_send(socket, buffers, count, sent, flags, overlapped)) {
            Some(Some(answer)) => return answer,
            Some(None) => {}
            None => drop_held(socket),
        }
    }
    original_send()(socket, buffers, count, sent, flags, overlapped, routine)
}

unsafe extern "system" fn close_socket(socket: SOCKET) -> i32 {
    if WATCH.load(Acquire) != 0 {
        let _ = crate::contained("panel pages", || {
            if let Some(holder) = holder_of(socket) {
                let mut held = crate::lock(&holder.bytes);
                let bytes = std::mem::take(&mut *held);
                release(holder);
                drop(held);
                let _ = send_all(socket, &bytes, 0);
            }
        });
    }
    let original: CloseSocket = std::mem::transmute(CLOSE.load(Acquire));
    original(socket)
}

#[cfg(test)]
mod tests;
