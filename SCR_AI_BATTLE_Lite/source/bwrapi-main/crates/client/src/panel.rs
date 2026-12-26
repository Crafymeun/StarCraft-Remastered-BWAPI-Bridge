//! A client of the game's web panels, which it serves from its own HTTP server on 127.0.0.1 over a WebSocket at
//! `/panel/<Panel>/<guid>`. The game answers only the newest connection to a panel; an older one stays unanswered until the
//! game loads the panel again.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::json::Value;

const CONNECT_WAIT: Duration = Duration::from_millis(1000);
const HANDSHAKE_WAIT: Duration = Duration::from_millis(2000);
const WRITE_WAIT: Duration = Duration::from_secs(5);
const MAX_HEAD: usize = 16 * 1024;
const MAX_MESSAGE: usize = 32 * 1024 * 1024;
/// A scan reads the browser's whole writable memory, so the next one waits this long, or four times as long as the scan took.
#[cfg(windows)]
const RESCAN: Duration = Duration::from_secs(1);

pub struct Panel {
    name: String,
    stream: TcpStream,
    frames: FrameReader,
    noise: Noise,
    request: u64,
}

impl Panel {
    /// The live instance among the candidates the browser's memory holds; the game answers a stale guid with 404. The
    /// candidates of an earlier scan are tried first.
    #[cfg(windows)]
    pub fn open(pid: u32, name: &str) -> Result<Self, String> {
        type Candidates = Vec<(u16, u32)>;
        struct Scan {
            pid: u32,
            name: String,
            candidates: Candidates,
            at: Instant,
            gap: Duration,
        }
        static KNOWN: std::sync::Mutex<Vec<Scan>> = std::sync::Mutex::new(Vec::new());
        let live = |candidates: &[(u16, u32)]| candidates.iter().find_map(|(port, guid)| Self::connect(*port, name, *guid).ok().flatten());
        let (known, due) = {
            let known = crate::system::lock(&KNOWN);
            let entry = known.iter().find(|scan| scan.pid == pid && scan.name == name);
            (entry.map(|scan| scan.candidates.clone()), entry.is_none_or(|scan| scan.at.elapsed() >= scan.gap))
        };
        if let Some(panel) = known.as_deref().and_then(&live) {
            return Ok(panel);
        }
        if !due {
            return Err(format!("the game shows no {name} panel"));
        }
        let began = Instant::now();
        let candidates = locate::candidates(pid, name)?;
        let gap = RESCAN.max(began.elapsed() * 4);
        let panel = live(&candidates);
        let scan = Scan { pid, name: name.to_owned(), candidates, at: Instant::now(), gap };
        let mut known = crate::system::lock(&KNOWN);
        match known.iter_mut().find(|known| known.pid == pid && known.name == name) {
            Some(entry) => *entry = scan,
            None => known.push(scan),
        }
        panel.ok_or_else(|| format!("the game shows no {name} panel"))
    }

    /// `None` when the game has no such panel instance.
    pub fn connect(port: u16, name: &str, guid: u32) -> Result<Option<Self>, String> {
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let mut stream = TcpStream::connect_timeout(&address, CONNECT_WAIT).map_err(|error| error.to_string())?;
        stream.set_nodelay(true).map_err(|error| error.to_string())?;
        stream.set_read_timeout(Some(HANDSHAKE_WAIT)).map_err(|error| error.to_string())?;
        stream.set_write_timeout(Some(WRITE_WAIT)).map_err(|error| error.to_string())?;
        let mut noise = Noise::new();
        let key = base64(&std::array::from_fn::<u8, 16, _>(|_| noise.byte()));
        let request = format!(
            "GET /panel/{name}/{guid} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\nOrigin: http://127.0.0.1:{port}\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).map_err(|error| error.to_string())?;
        let mut head = Vec::new();
        let mut chunk = [0u8; 4096];
        let end = loop {
            if let Some(at) = head.windows(4).position(|window| window == b"\r\n\r\n") {
                break at + 4;
            }
            if head.len() > MAX_HEAD {
                return Err("the panel's answer has no end".to_owned());
            }
            match stream.read(&mut chunk) {
                Ok(0) => return Ok(None),
                Ok(read) => head.extend_from_slice(&chunk[..read]),
                Err(error) => return Err(error.to_string()),
            }
        };
        let status = head.split(|byte| *byte == b' ').nth(1).unwrap_or_default();
        if status != b"101" {
            return Ok(None);
        }
        let mut frames = FrameReader::default();
        frames.buffer.extend_from_slice(&head[end..]);
        Ok(Some(Self { name: name.to_owned(), stream, frames, noise, request: 0 }))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn send(&mut self, endpoint: &str, data: Value) -> Result<(), String> {
        self.request += 1;
        let message = Value::object([
            ("requestId", Value::String(format!("panel/{}:{}", self.name, self.request))),
            ("routes", Value::Array(vec![Value::string("allExceptMe")])),
            ("data", Value::object([("endpoint", Value::string(endpoint)), ("data", data)])),
        ]);
        self.write_frame(opcode::TEXT, message.to_text().as_bytes())
    }

    /// The next message of the game, `{"endpoint":...,"data":...}`; `None` when none came within `timeout`.
    pub fn next(&mut self, timeout: Duration) -> Result<Option<Value>, String> {
        let deadline = Instant::now() + timeout;
        let mut chunk = [0u8; 16 * 1024];
        loop {
            while let Some(frame) = self.frames.take()? {
                match frame {
                    Incoming::Message(opcode::TEXT, text) => {
                        let parsed = std::str::from_utf8(&text).ok().and_then(|text| Value::parse(text).ok());
                        if let Some(data) = parsed.and_then(|message| message.get("data").cloned()) {
                            return Ok(Some(data));
                        }
                    }
                    Incoming::Message(..) => {}
                    Incoming::Ping(payload) => self.write_frame(opcode::PONG, &payload)?,
                    Incoming::Close => {
                        let _ = self.write_frame(opcode::CLOSE, &[]);
                        return Err(self.closed());
                    }
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            let read = if left.is_zero() {
                self.stream.set_nonblocking(true).map_err(|error| error.to_string())?;
                let read = self.stream.read(&mut chunk);
                self.stream.set_nonblocking(false).map_err(|error| error.to_string())?;
                read
            } else {
                self.stream.set_read_timeout(Some(left)).map_err(|error| error.to_string())?;
                self.stream.read(&mut chunk)
            };
            match read {
                Ok(0) => return Err(self.closed()),
                Ok(count) => self.frames.buffer.extend_from_slice(&chunk[..count]),
                Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Ok(None),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error.to_string()),
            }
        }
    }

    fn closed(&self) -> String {
        format!("the game closed its {} panel connection", self.name)
    }

    fn write_frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mask = std::array::from_fn(|_| self.noise.byte());
        self.stream.write_all(&client_frame(opcode, payload, mask)).map_err(|error| error.to_string())
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let _ = self.write_frame(opcode::CLOSE, &[]);
    }
}

mod opcode {
    pub const CONTINUATION: u8 = 0;
    pub const TEXT: u8 = 1;
    pub const CLOSE: u8 = 8;
    pub const PING: u8 = 9;
    pub const PONG: u8 = 10;
}

fn client_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | opcode);
    match payload.len() {
        length @ 0..=125 => frame.push(0x80 | length as u8),
        length @ 126..=0xFFFF => {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(length as u16).to_be_bytes());
        }
        length => {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(length as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(index, byte)| byte ^ mask[index % 4]));
    frame
}

#[derive(Debug, PartialEq, Eq)]
enum Incoming {
    Message(u8, Vec<u8>),
    Ping(Vec<u8>),
    Close,
}

#[derive(Default)]
struct FrameReader {
    buffer: Vec<u8>,
    message: Vec<u8>,
    message_opcode: u8,
}

impl FrameReader {
    fn take(&mut self) -> Result<Option<Incoming>, String> {
        loop {
            let Some((fin, opcode, payload)) = self.frame()? else { return Ok(None) };
            if opcode >= opcode::CLOSE {
                match opcode {
                    opcode::CLOSE => return Ok(Some(Incoming::Close)),
                    opcode::PING => return Ok(Some(Incoming::Ping(payload))),
                    _ => continue,
                }
            }
            if opcode != opcode::CONTINUATION {
                self.message_opcode = opcode;
                self.message.clear();
            }
            if self.message.len() + payload.len() > MAX_MESSAGE {
                return Err("a panel message is too long".to_owned());
            }
            self.message.extend_from_slice(&payload);
            if fin {
                return Ok(Some(Incoming::Message(self.message_opcode, std::mem::take(&mut self.message))));
            }
        }
    }

    fn frame(&mut self) -> Result<Option<(bool, u8, Vec<u8>)>, String> {
        let buffer = &self.buffer;
        if buffer.len() < 2 {
            return Ok(None);
        }
        let (fin, opcode, masked) = (buffer[0] & 0x80 != 0, buffer[0] & 0x0F, buffer[1] & 0x80 != 0);
        let (length, mut at) = match buffer[1] & 0x7F {
            126 if buffer.len() >= 4 => (u64::from(u16::from_be_bytes([buffer[2], buffer[3]])), 4),
            127 if buffer.len() >= 10 => (u64::from_be_bytes(buffer[2..10].try_into().expect("8 bytes")), 10),
            126 | 127 => return Ok(None),
            length => (u64::from(length), 2),
        };
        let length = usize::try_from(length).ok().filter(|length| *length <= MAX_MESSAGE).ok_or("a panel frame is too long")?;
        let mask = if masked {
            let Some(mask) = buffer.get(at..at + 4) else { return Ok(None) };
            at += 4;
            Some([mask[0], mask[1], mask[2], mask[3]])
        } else {
            None
        };
        if buffer.len() - at < length {
            return Ok(None);
        }
        let mut payload = buffer[at..at + length].to_vec();
        if let Some(mask) = mask {
            payload.iter_mut().enumerate().for_each(|(index, byte)| *byte ^= mask[index % 4]);
        }
        self.buffer.drain(..at + length);
        Ok(Some((fin, opcode, payload)))
    }
}

/// The masks of a client's frames; a xorshift seeded from the clock, the stack and the process.
struct Noise(u64);

impl Noise {
    fn new() -> Self {
        let clock = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos() as u64);
        let place = &clock as *const u64 as u64;
        Self((clock ^ place.rotate_left(32) ^ u64::from(std::process::id())) | 1)
    }

    fn byte(&mut self) -> u8 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) as u8
    }
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for group in bytes.chunks(3) {
        let value = group.iter().enumerate().fold(0u32, |value, (index, byte)| value | u32::from(*byte) << (16 - 8 * index));
        for index in 0..4 {
            out.push(if index <= group.len() { ALPHABET[(value >> (18 - 6 * index) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Every `(port, guid)` that follows `/<Panel>/<Panel>.html?` in `bytes`.
#[cfg(any(windows, test))]
fn panel_queries(bytes: &[u8], needle: &[u8], found: &mut Vec<(u16, u32)>) {
    find_all(bytes, needle, |at| {
        let query = &bytes[at + needle.len()..];
        let length = query.iter().position(|byte| !(byte.is_ascii_alphanumeric() || b"=&_-.%".contains(byte))).unwrap_or(query.len());
        let mut port = None;
        let mut guid = None;
        for pair in query[..length].split(|byte| *byte == b'&') {
            let number = |prefix: &[u8]| pair.strip_prefix(prefix).and_then(|digits| std::str::from_utf8(digits).ok()?.parse().ok());
            port = port.or_else(|| number(b"port=").and_then(|port: u32| u16::try_from(port).ok()));
            guid = guid.or_else(|| number(b"guid="));
        }
        if let (Some(port), Some(guid)) = (port, guid) {
            found.push((port, guid));
        }
    });
}

#[cfg(any(windows, test))]
fn find_all(haystack: &[u8], needle: &[u8], mut found: impl FnMut(usize)) {
    let length = needle.len();
    if length == 0 || haystack.len() < length {
        return;
    }
    let mut skip = [length; 256];
    for (index, byte) in needle[..length - 1].iter().enumerate() {
        skip[usize::from(*byte)] = length - 1 - index;
    }
    let last = needle[length - 1];
    let mut at = 0;
    while at + length <= haystack.len() {
        let end = haystack[at + length - 1];
        if end == last && &haystack[at..at + length] == needle {
            found(at);
        }
        at += skip[usize::from(end)];
    }
}

/// Newest guids first: they count up as the game builds panels.
#[cfg(any(windows, test))]
fn ordered(mut found: Vec<(u16, u32)>) -> Vec<(u16, u32)> {
    found.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    found.dedup();
    found
}

#[cfg(windows)]
mod locate {
    use bwrapi_memory::{MemoryRegion, ProcessId, ProcessMemory, WindowsProcessAttachment};

    const CHUNK: usize = 4 << 20;
    const QUERY_BYTES: usize = 128;

    /// The game's browser process holds the panel URLs too and is a small fraction of the game's memory.
    const BROWSER: &str = bwrapi_layout::process::BROWSER_EXECUTABLE;

    pub(super) fn candidates(pid: u32, name: &str) -> Result<Vec<(u16, u32)>, String> {
        let needle = format!("/{name}/{name}.html?");
        let browser = child(pid, BROWSER).ok_or("the game runs no browser for its web panels")?;
        let memory = WindowsProcessAttachment::attach_by_pid(ProcessId(browser)).map_err(|error| error.to_string())?;
        Ok(super::ordered(scan(&memory, &memory.private_writable_regions(), needle.as_bytes())))
    }

    fn child(parent: u32, exe: &str) -> Option<u32> {
        let mut found = None;
        crate::system::visit_processes(|pid, parent_pid, name| {
            if parent_pid == parent && name.eq_ignore_ascii_case(exe) {
                found = Some(pid);
            }
            found.is_some()
        });
        found
    }

    fn scan(memory: &impl ProcessMemory, regions: &[MemoryRegion], needle: &[u8]) -> Vec<(u16, u32)> {
        let overlap = needle.len() + QUERY_BYTES;
        let mut buffer = vec![0u8; CHUNK];
        let mut found = Vec::new();
        for region in regions {
            let mut offset = 0;
            while offset < region.size {
                let length = CHUNK.min(region.size - offset);
                let chunk = &mut buffer[..length];
                if memory.read_into(region.base_address + offset, chunk).is_ok() {
                    super::panel_queries(chunk, needle, &mut found);
                }
                if offset + length >= region.size {
                    break;
                }
                offset += length - overlap;
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(reader: &mut FrameReader, bytes: &[u8]) -> Vec<Incoming> {
        let mut out = Vec::new();
        for byte in bytes {
            reader.buffer.push(*byte);
            while let Some(frame) = reader.take().unwrap() {
                out.push(frame);
            }
        }
        out
    }

    fn server_frame(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mut frame = client_frame(opcode, payload, [0; 4]);
        frame[0] = if fin { 0x80 | opcode } else { opcode };
        frame[1] &= 0x7F;
        let mask_at = frame.len() - payload.len() - 4;
        frame.drain(mask_at..mask_at + 4);
        frame
    }

    #[test]
    fn client_frames_are_masked_with_each_length_form() {
        let mask = [0x37, 0xfa, 0x21, 0x3d];
        assert_eq!(client_frame(opcode::TEXT, b"Hello", mask), [0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58]);
        let medium = client_frame(opcode::TEXT, &[0; 300], mask);
        assert_eq!(&medium[..4], &[0x81, 0x80 | 126, 0x01, 0x2c]);
        assert_eq!(medium.len(), 4 + 4 + 300);
        let long = client_frame(opcode::TEXT, &vec![0; 70_000], mask);
        assert_eq!(&long[..10], &[0x81, 0x80 | 127, 0, 0, 0, 0, 0, 0x01, 0x11, 0x70]);
        let mut reader = FrameReader::default();
        assert_eq!(feed(&mut reader, &client_frame(opcode::TEXT, b"Hello", mask)), [Incoming::Message(opcode::TEXT, b"Hello".to_vec())]);
    }

    #[test]
    fn server_frames_are_read_across_split_reads() {
        let short = br#"{"data":{"endpoint":"A","data":{}}}"#.to_vec();
        let medium = vec![b'm'; 1000];
        let long = vec![b'l'; 70_000];
        let mut stream = server_frame(true, opcode::TEXT, &short);
        stream.extend(server_frame(true, opcode::PING, b"p"));
        stream.extend(server_frame(true, opcode::TEXT, &medium));
        stream.extend(server_frame(false, opcode::TEXT, &long[..30_000]));
        stream.extend(server_frame(true, opcode::PONG, b""));
        stream.extend(server_frame(true, opcode::CONTINUATION, &long[30_000..]));
        stream.extend(server_frame(true, opcode::CLOSE, b""));
        let mut reader = FrameReader::default();
        assert_eq!(
            feed(&mut reader, &stream),
            [
                Incoming::Message(opcode::TEXT, short),
                Incoming::Ping(b"p".to_vec()),
                Incoming::Message(opcode::TEXT, medium),
                Incoming::Message(opcode::TEXT, long),
                Incoming::Close,
            ]
        );
        assert!(reader.buffer.is_empty());
    }

    #[test]
    fn base64_pads_as_the_handshake_key_needs() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"the sample nonce"), "dGhlIHNhbXBsZSBub25jZQ==");
    }

    #[test]
    fn panel_urls_give_port_and_guid_newest_first() {
        let needle = b"/GameCreatePanel/GameCreatePanel.html?";
        let memory = b"\0\0webui/dist/GameCreatePanel/GameCreatePanel.html?locale=koKR&port=2178&guid=153\0junk\
            http://127.0.0.1:2178/gamedata/webui/dist/GameCreatePanel/GameCreatePanel.html?locale=koKR&port=2178&guid=7867\"x\
            /GameCreatePanel/GameCreatePanel.html?locale=koKR\0/GameCreatePanel/GameCreatePanel.html?guid=12&port=99999\0\
            /GameCreatePanel/GameCreatePanel.html?port=2178&guid=153";
        let mut found = Vec::new();
        panel_queries(memory, needle, &mut found);
        assert_eq!(ordered(found), [(2178, 7867), (2178, 153)]);
    }

    fn serve(answer: &'static str, then: impl FnOnce(&mut TcpStream) + Send + 'static) -> (u16, std::thread::JoinHandle<String>) {
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                head.push(byte[0]);
            }
            stream.write_all(answer.as_bytes()).unwrap();
            then(&mut stream);
            String::from_utf8(head).unwrap()
        });
        (port, server)
    }

    #[test]
    fn a_live_panel_talks_json_over_the_socket() {
        let (port, server) = serve("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n", |stream| {
            let state = br#"{"originRoutePath":"app","requestId":"app-1","data":{"endpoint":"OnGameSpeedChanged","data":{"speed":6}}}"#;
            stream.write_all(&server_frame(true, opcode::PING, b"hi")).unwrap();
            stream.write_all(&server_frame(true, opcode::TEXT, state)).unwrap();
            let mut reader = FrameReader::default();
            let mut received = Vec::new();
            let mut chunk = [0u8; 1024];
            while received.len() < 2 {
                let count = stream.read(&mut chunk).unwrap();
                reader.buffer.extend_from_slice(&chunk[..count]);
                while let Some(frame) = reader.frame().unwrap() {
                    received.push(frame);
                }
            }
            assert_eq!(received[0], (true, opcode::PONG, b"hi".to_vec()));
            assert_eq!(received[1].1, opcode::TEXT);
            assert_eq!(
                std::str::from_utf8(&received[1].2).unwrap(),
                r#"{"requestId":"panel/GameCreatePanel:1","routes":["allExceptMe"],"data":{"endpoint":"StartGame","data":{}}}"#
            );
            stream.write_all(&server_frame(true, opcode::CLOSE, b"")).unwrap();
        });
        let mut panel = Panel::connect(port, "GameCreatePanel", 7867).unwrap().unwrap();
        let state = panel.next(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(state.to_text(), r#"{"endpoint":"OnGameSpeedChanged","data":{"speed":6}}"#);
        panel.send("StartGame", Value::Object(Vec::new())).unwrap();
        assert!(panel.next(Duration::from_secs(5)).is_err());
        let head = server.join().unwrap();
        assert!(head.starts_with("GET /panel/GameCreatePanel/7867 HTTP/1.1\r\n"), "{head}");
        assert!(head.contains("Sec-WebSocket-Version: 13\r\n"));
    }

    #[test]
    fn a_stale_guid_is_no_panel() {
        let (port, server) = serve("HTTP/1.0 404 Not Found\r\n\r\n", |_| {});
        assert!(Panel::connect(port, "GameCreatePanel", 153).unwrap().is_none());
        server.join().unwrap();
    }

    #[test]
    fn finds_every_occurrence() {
        let mut at = Vec::new();
        find_all(b"abcabcababcab", b"abcab", |position| at.push(position));
        assert_eq!(at, [0, 3, 8]);
    }
}
