//! The LAN tunnel: with `[relay] room` set, the game's LAN rooms and its sessions' datagrams go through the relay, so
//! players on different networks find each other's rooms and join them as on one LAN (`docs/BWAPI-INI.md`,
//! `[relay]`). The game lists LAN rooms from the DNS-SD records its Bonjour service multicasts and joins a room at the
//! address of the room's host name; the tunnel copies the host's records to the room, multicasts a member's copy again
//! under the host name `bwr-<member>.local` at `127.77.<member>`, and binds a UDP socket at that address for each port a
//! member's game listens on. It changes nothing in the game or in Winsock.

use std::collections::{HashMap, HashSet};
use std::io::{ErrorKind, Read, Write};
use std::mem::size_of;
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::os::windows::io::{AsRawSocket, FromRawSocket, RawSocket};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU16};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::NetworkManagement::IpHelper::{GetExtendedUdpTable, GetIpAddrTable, UDP_TABLE_OWNER_PID};
use windows_sys::Win32::Networking::WinSock::{
    bind, setsockopt, socket, WSAPoll, AF_INET, INVALID_SOCKET, IN_ADDR, IN_ADDR_0, IPPROTO_IP, IPPROTO_UDP, IP_MULTICAST_IF, POLLRDNORM, SOCKADDR,
    SOCKADDR_IN, SOCKET, SOCK_DGRAM, SOL_SOCKET, SO_REUSEADDR, WSAPOLLFD,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

use crate::lock;

const EVERYONE: u16 = 0xFFFF;
const MDNS_PORT: u16 = 5353;
const MDNS_GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
/// The Bonjour service's local port.
const BONJOUR: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 5354);

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);
const RETRY_AFTER: Duration = Duration::from_secs(2);
/// How often the hosted room's records go to the relay again, for a member that joined after they were first sent.
const TICK: Duration = Duration::from_secs(2);
/// A member's room whose records stopped coming this long ago is withdrawn: its host repeats them every `TICK`.
const REMOTE_EXPIRY: Duration = Duration::from_secs(15);
const INTERFACES_EVERY: Duration = Duration::from_secs(10);
const PORTS_REFRESH: Duration = Duration::from_millis(500);
/// The most bytes of a multicast message, under what one Ethernet frame carries so it is not fragmented.
const MESSAGE_LIMIT: usize = 1200;
const MAX_FRAME: usize = 1 << 17;
const POLL_MS: i32 = 100;
/// The other members a `WELCOME` can name (its count is a byte): no more members' addresses are bound.
const MAX_MEMBERS: usize = u8::MAX as usize;
/// A member's game holds two UDP ports at once, its menu's and its session's, and each lobby may take a new session
/// port; past this many the address of the member's port used longest ago is closed.
const MEMBER_PORTS: usize = 4;

/// The first label of the game's room record, `PNM:<room>`, and of the host name the tunnel gives a member, `bwr-<member>`.
const ROOM_RECORD: &[u8] = b"PNM:";
const HOST_PREFIX: &[u8] = b"bwr-";
/// Where the `PNM:` record's `lobby_info` text puts the room's session port.
const LOBBY_ADDRESS: &[u8] = b"0.0.0.0:";

const JOIN: u8 = b'J';
const DATAGRAM: u8 = b'U';
const WELCOME: u8 = b'W';
const FAILURE: u8 = b'E';

mod dns {
    pub(super) type Name = Vec<Vec<u8>>;

    pub(super) const A: u16 = 1;
    pub(super) const PTR: u16 = 12;
    pub(super) const AAAA: u16 = 28;
    pub(super) const SRV: u16 = 33;
    pub(super) const NSEC: u16 = 47;
    const POINTER: u8 = 0xC0;

    #[derive(Clone, Debug, PartialEq)]
    pub(super) enum Data {
        Name(Name),
        Srv { priority: u16, weight: u16, port: u16, target: Name },
        Raw(Vec<u8>),
    }

    #[derive(Clone, Debug, PartialEq)]
    pub(super) struct Record {
        pub owner: Name,
        pub rtype: u16,
        pub class: u16,
        pub ttl: u32,
        pub data: Data,
    }

    pub(super) struct Message {
        pub response: bool,
        pub records: Vec<Record>,
    }

    #[cfg(test)]
    pub(super) fn name(text: &str) -> Name {
        text.split('.').map(|label| label.as_bytes().to_vec()).collect()
    }

    pub(super) fn lower(name: &Name) -> Name {
        name.iter().map(|label| label.to_ascii_lowercase()).collect()
    }

    fn read_name(bytes: &[u8], mut at: usize) -> Option<(Name, usize)> {
        let mut labels = Vec::new();
        let mut end = None;
        let mut jumps = 0;
        loop {
            let length = *bytes.get(at)?;
            if length == 0 {
                at += 1;
                break;
            }
            if length & POINTER == POINTER {
                let low = *bytes.get(at + 1)?;
                end.get_or_insert(at + 2);
                jumps += 1;
                if jumps > 16 {
                    return None;
                }
                at = (usize::from(length & !POINTER) << 8) | usize::from(low);
                continue;
            }
            if length & POINTER != 0 {
                return None;
            }
            let length = usize::from(length);
            labels.push(bytes.get(at + 1..at + 1 + length)?.to_vec());
            if labels.len() > 128 {
                return None;
            }
            at += 1 + length;
        }
        Some((labels, end.unwrap_or(at)))
    }

    fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
        Some(u16::from_be_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
    }

    pub(super) fn parse(bytes: &[u8]) -> Option<Message> {
        let flags = u16_at(bytes, 2)?;
        let questions = u16_at(bytes, 4)?;
        let count: usize = (6..=10).step_by(2).map(|at| u16_at(bytes, at).map(usize::from)).sum::<Option<usize>>()?;
        let mut at = 12;
        for _ in 0..questions {
            at = read_name(bytes, at)?.1 + 4;
        }
        let mut records = Vec::new();
        for _ in 0..count {
            let (owner, next) = read_name(bytes, at)?;
            let rtype = u16_at(bytes, next)?;
            let class = u16_at(bytes, next + 2)?;
            let ttl = u32::from_be_bytes(bytes.get(next + 4..next + 8)?.try_into().ok()?);
            let length = usize::from(u16_at(bytes, next + 8)?);
            let start = next + 10;
            let rdata = bytes.get(start..start + length)?;
            let data = match rtype {
                PTR => Data::Name(read_name(bytes, start)?.0),
                SRV if length >= 7 => Data::Srv {
                    priority: u16_at(bytes, start)?,
                    weight: u16_at(bytes, start + 2)?,
                    port: u16_at(bytes, start + 4)?,
                    target: read_name(bytes, start + 6)?.0,
                },
                _ => Data::Raw(rdata.to_vec()),
            };
            records.push(Record { owner, rtype, class, ttl, data });
            at = start + length;
        }
        Some(Message { response: flags & 0x8000 != 0, records })
    }

    fn encode_name(name: &Name, out: &mut Vec<u8>) {
        for label in name {
            out.push(label.len().min(63) as u8);
            out.extend_from_slice(&label[..label.len().min(63)]);
        }
        out.push(0);
    }

    fn encode(record: &Record) -> Vec<u8> {
        let mut out = Vec::new();
        encode_name(&record.owner, &mut out);
        out.extend_from_slice(&record.rtype.to_be_bytes());
        out.extend_from_slice(&record.class.to_be_bytes());
        out.extend_from_slice(&record.ttl.to_be_bytes());
        let mut data = Vec::new();
        match &record.data {
            Data::Name(name) => encode_name(name, &mut data),
            Data::Srv { priority, weight, port, target } => {
                for field in [priority, weight, port] {
                    data.extend_from_slice(&field.to_be_bytes());
                }
                encode_name(target, &mut data);
            }
            Data::Raw(raw) => data.extend_from_slice(raw),
        }
        out.extend_from_slice(&(data.len() as u16).to_be_bytes());
        out.extend_from_slice(&data);
        out
    }

    /// Response messages of at most `limit` bytes (one record may pass it) that hold `records` in order, each starting
    /// with `lead` when given.
    pub(super) fn messages(lead: Option<&Record>, records: &[Record], limit: usize) -> Vec<Vec<u8>> {
        let lead = lead.map(encode);
        let mut messages = Vec::new();
        let mut body = Vec::new();
        let mut count = 0u16;
        let finish = |body: &mut Vec<u8>, count: &mut u16, messages: &mut Vec<Vec<u8>>| {
            let mut message = vec![0, 0, 0x84, 0, 0, 0];
            message.extend_from_slice(&(*count + u16::from(lead.is_some())).to_be_bytes());
            message.extend_from_slice(&[0; 4]);
            if let Some(lead) = &lead {
                message.extend_from_slice(lead);
            }
            message.append(body);
            *count = 0;
            messages.push(message);
        };
        for record in records {
            let encoded = encode(record);
            if count > 0 && body.len() + encoded.len() + lead.as_ref().map_or(0, Vec::len) + 12 > limit {
                finish(&mut body, &mut count, &mut messages);
            }
            body.extend_from_slice(&encoded);
            count += 1;
        }
        if count > 0 {
            finish(&mut body, &mut count, &mut messages);
        }
        messages
    }
}

use dns::{Data, Name, Record};

type Key = (Name, u16, Name);

struct Cached {
    record: Record,
    seen: Instant,
}

/// A room this PC's network lists itself.
struct Listed {
    /// When its records end.
    until: Instant,
    /// This game hosts it: its records go to the relay until the room is withdrawn.
    owned: bool,
}

#[derive(Default)]
struct Rooms {
    local: HashMap<Name, Listed>,
    hosted: HashMap<Key, Cached>,
    remote: HashMap<(u16, Key), Cached>,
}

struct Alias {
    socket: Arc<UdpSocket>,
    /// The `Aliases::uses` count of its last use.
    used: u64,
}

#[derive(Default)]
struct Aliases {
    sockets: HashMap<(u16, u16), Alias>,
    failed: HashSet<(u16, u16)>,
    /// The cap on members was reported and no member has left since.
    crowded: bool,
    generation: u32,
    uses: u64,
}

impl Aliases {
    fn members(&self) -> usize {
        self.sockets.keys().map(|&(member, _)| member).collect::<HashSet<_>>().len()
    }
}

type Sink = dyn Fn(&[u8]) + Send + Sync;
type Ports = dyn Fn() -> Vec<u16> + Send + Sync;

#[derive(Default)]
struct PortCache {
    at: Option<Instant>,
    ports: Vec<u16>,
}

pub(crate) struct Settings {
    pub address: String,
    pub room: Vec<u8>,
    pub silence: Duration,
    pub log: Box<dyn Fn(&str) + Send + Sync>,
    pub inject: Box<Sink>,
    pub own_ports: Box<Ports>,
    pub presence: Box<dyn Fn(bool) + Send + Sync>,
}

pub(crate) struct Tunnel {
    settings: Settings,
    out: Mutex<Option<TcpStream>>,
    joined: AtomicBool,
    /// Set by tests alone: the threads of the tunnel run until the process ends.
    stop: AtomicBool,
    member: AtomicU16,
    rooms: Mutex<Rooms>,
    aliases: Mutex<Aliases>,
    ports: Mutex<PortCache>,
}

static TUNNEL: OnceLock<Arc<Tunnel>> = OnceLock::new();

/// Starts the tunnel when `[relay] room` is set; the game does not wait for it.
pub(crate) fn install(status: &'static bwrapi_protocol::status::StatusBlock) {
    let room = crate::config_string("relay", "room");
    if room.is_empty() {
        return;
    }
    let log = crate::bwapi::log;
    let address = crate::config_string("relay", "server");
    if address.is_empty() {
        log("tunnel: [relay] room is set but [relay] server is not, so there is no relay for the tunnel to join");
        return;
    }
    if room.len() > usize::from(u8::MAX) {
        log("tunnel: [relay] room is longer than 255 bytes, so the tunnel is off");
        return;
    }
    let silence = match crate::transport::relay_silence() {
        Ok(silence) => silence,
        Err(reason) => {
            log(&format!("tunnel: {reason}, so the tunnel is off"));
            return;
        }
    };
    let injector = match Injector::new() {
        Ok(injector) => Arc::new(injector),
        Err(error) => {
            log(&format!("tunnel: no socket to multicast room records ({error}), so the tunnel is off"));
            return;
        }
    };
    let excluded = [MDNS_PORT, injector.port];
    let settings = Settings {
        address,
        room: room.into_bytes(),
        silence,
        log: Box::new(log),
        inject: Box::new(move |message| injector.send(message)),
        own_ports: Box::new(move || own_udp_ports(&excluded)),
        presence: Box::new(move |joined| {
            let bit = bwrapi_protocol::status::feature::LAN_TUNNEL;
            if joined {
                status.features.fetch_or(bit, Release);
            } else {
                status.features.fetch_and(!bit, Release);
            }
        }),
    };
    if TUNNEL.set(Tunnel::new(settings)).is_ok() {
        Tunnel::start(TUNNEL.get().expect("set above"), true);
    }
}

fn alias_address(member: u16) -> Ipv4Addr {
    Ipv4Addr::new(127, 77, (member >> 8) as u8, member as u8)
}

fn host_name(member: u16) -> Name {
    vec![[HOST_PREFIX, member.to_string().as_bytes()].concat(), b"local".to_vec()]
}

fn first_label_is(name: &Name, prefix: &[u8]) -> bool {
    name.first().is_some_and(|label| label.len() >= prefix.len() && label[..prefix.len()].eq_ignore_ascii_case(prefix))
}

/// The room's own name: the name of its `PNM:` records without the prefix.
fn room_of(owner: &Name) -> Name {
    let mut room = owner.clone();
    if first_label_is(owner, ROOM_RECORD) {
        room[0] = room[0][ROOM_RECORD.len()..].to_vec();
    }
    dns::lower(&room)
}

/// The session port a `PNM:` record names in its `lobby_info` text, `0.0.0.0:<port>`.
fn lobby_port(data: &[u8]) -> Option<u16> {
    let start = data.windows(LOBBY_ADDRESS.len()).position(|window| window == LOBBY_ADDRESS)? + LOBBY_ADDRESS.len();
    let digits: Vec<u8> = data[start..].iter().copied().take_while(u8::is_ascii_digit).collect();
    std::str::from_utf8(&digits).ok()?.parse().ok()
}

/// A message this tunnel (or another on the PC) multicast: it names a host `bwr-…` in an A record or an SRV target.
fn injected(records: &[Record]) -> bool {
    records.iter().any(|record| match &record.data {
        Data::Srv { target, .. } => first_label_is(target, HOST_PREFIX),
        _ => record.rtype == dns::A && first_label_is(&record.owner, HOST_PREFIX),
    })
}

fn key_of(record: &Record) -> Key {
    let target = match &record.data {
        Data::Name(name) => dns::lower(name),
        _ => Vec::new(),
    };
    (dns::lower(&record.owner), record.rtype, target)
}

fn carried(record: &Record) -> bool {
    !matches!(record.rtype, dns::A | dns::AAAA | dns::NSEC)
}

/// A record of a room `room` takes: it is a room's own, or a pointer to one.
fn of_rooms(record: &Record, room: impl Fn(&Name) -> bool) -> bool {
    room(&room_of(&record.owner)) || matches!(&record.data, Data::Name(target) if room(&room_of(target)))
}

fn frame(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + payload.len());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

impl Tunnel {
    pub(crate) fn new(settings: Settings) -> Arc<Self> {
        Arc::new(Self {
            settings,
            out: Mutex::new(None),
            joined: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            member: AtomicU16::new(0),
            rooms: Mutex::new(Rooms::default()),
            aliases: Mutex::new(Aliases::default()),
            ports: Mutex::new(PortCache::default()),
        })
    }

    fn log(&self, text: &str) {
        (self.settings.log)(text);
    }

    pub(crate) fn start(this: &Arc<Self>, discovery: bool) {
        let link = Arc::clone(this);
        std::thread::spawn(move || link.link_loop());
        let sockets = Arc::clone(this);
        std::thread::spawn(move || sockets.alias_loop());
        if discovery {
            let rooms = Arc::clone(this);
            std::thread::spawn(move || rooms.discovery_loop());
        }
    }

    #[cfg(test)]
    pub(crate) fn stop(&self) {
        self.stop.store(true, Release);
        self.close_link();
    }

    fn set_joined(&self, joined: bool) {
        if self.joined.swap(joined, Release) != joined {
            (self.settings.presence)(joined);
        }
    }

    fn close_link(&self) {
        self.set_joined(false);
        if let Some(stream) = lock(&self.out).take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    // ---- the relay connection ----

    fn link_loop(&self) {
        let mut reported = false;
        while !self.stop.load(Acquire) {
            match crate::tcp::connect(&self.settings.address, CONNECT_TIMEOUT) {
                Ok(stream) => {
                    reported = false;
                    if self.session(stream) {
                        return;
                    }
                }
                Err(error) if !reported => {
                    reported = true;
                    self.log(&format!("tunnel: cannot reach {} ({error}); trying again", self.settings.address));
                }
                Err(_) => {}
            }
            std::thread::sleep(RETRY_AFTER);
        }
    }

    /// Reads the connection until it ends; whether the tunnel is off for good.
    fn session(&self, mut stream: TcpStream) -> bool {
        let _ = stream.set_nodelay(true);
        let _ = stream.set_read_timeout(Some(self.settings.silence));
        let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
        let mut join = vec![JOIN, self.settings.room.len() as u8];
        join.extend_from_slice(&self.settings.room);
        let writer = stream.try_clone().and_then(|mut writer| writer.write_all(&frame(&join)).map(|()| writer));
        let Ok(writer) = writer else {
            self.log("tunnel: the relay took no join; trying again");
            return false;
        };
        *lock(&self.out) = Some(writer);
        let ended = loop {
            match read_frame(&mut stream) {
                Ok(payload) => {
                    if self.frame_in(&payload) {
                        self.close_link();
                        return true;
                    }
                }
                Err(error) => break error,
            }
            if self.stop.load(Acquire) {
                return true;
            }
        };
        if !self.stop.load(Acquire) {
            let why = match ended.kind() {
                ErrorKind::UnexpectedEof => "the relay closed it".to_owned(),
                ErrorKind::TimedOut | ErrorKind::WouldBlock => "the relay sent nothing for too long".to_owned(),
                _ => ended.to_string(),
            };
            self.log(&format!("tunnel: left the room, the connection ended ({why}); joining again with a new member number"));
        }
        self.close_link();
        false
    }

    /// Handles one frame; whether the relay turned the tunnel off.
    fn frame_in(&self, payload: &[u8]) -> bool {
        match payload.first() {
            Some(&WELCOME) if payload.len() >= 4 => {
                let member = u16::from_le_bytes([payload[1], payload[2]]);
                let others: Vec<u16> =
                    payload[4..].chunks_exact(2).take(usize::from(payload[3])).map(|word| u16::from_le_bytes([word[0], word[1]])).collect();
                self.keep_members(&others);
                self.member.store(member, Relaxed);
                self.set_joined(true);
                self.log(&format!("tunnel: in the room as member {member} with {} others", payload[3]));
            }
            Some(&DATAGRAM) if payload.len() >= 9 => {
                let word = |at: usize| u16::from_le_bytes([payload[at], payload[at + 1]]);
                let length = usize::from(word(7));
                if payload.len() == 9 + length {
                    self.datagram_in(word(1), word(3), word(5), &payload[9..]);
                }
            }
            Some(&FAILURE) => {
                let code = payload.get(1).copied().unwrap_or(0);
                let why = if code == 4 { "it has no such room or the room is full" } else { "it refused the connection" };
                self.log(&format!("tunnel: the relay refused the room (code {code}: {why}), so the tunnel is off"));
                return true;
            }
            _ => {}
        }
        false
    }

    fn send_datagram(&self, to: u16, from_port: u16, to_port: u16, data: &[u8]) {
        let mut payload = Vec::with_capacity(9 + data.len());
        payload.push(DATAGRAM);
        for word in [to, from_port, to_port, data.len() as u16] {
            payload.extend_from_slice(&word.to_le_bytes());
        }
        payload.extend_from_slice(data);
        let mut out = lock(&self.out);
        let Some(stream) = out.as_mut() else { return };
        if stream.write_all(&frame(&payload)).is_err() {
            let _ = stream.shutdown(Shutdown::Both);
            *out = None;
        }
    }

    // ---- the members' addresses ----

    fn datagram_in(&self, from: u16, from_port: u16, to_port: u16, data: &[u8]) {
        match (from_port, to_port) {
            (0, _) => {}
            (_, 0) => {
                self.alias(from, from_port);
            }
            (MDNS_PORT, MDNS_PORT) => self.remote_records(from, data),
            _ if self.is_own_port(to_port) => {
                if let Some(socket) = self.alias(from, from_port) {
                    let _ = socket.send_to(data, SocketAddrV4::new(Ipv4Addr::LOCALHOST, to_port));
                }
            }
            _ => {}
        }
    }

    /// The socket at `member`'s address and port, bound when first asked for.
    fn alias(&self, member: u16, port: u16) -> Option<Arc<UdpSocket>> {
        let mut aliases = lock(&self.aliases);
        aliases.uses += 1;
        let used = aliases.uses;
        if let Some(alias) = aliases.sockets.get_mut(&(member, port)) {
            alias.used = used;
            return Some(Arc::clone(&alias.socket));
        }
        if aliases.sockets.keys().all(|&(bound, _)| bound != member) && aliases.members() >= MAX_MEMBERS {
            if !aliases.crowded {
                aliases.crowded = true;
                drop(aliases);
                self.log(&format!("tunnel: more than {MAX_MEMBERS} members in the room; member {member} cannot be reached"));
            }
            return None;
        }
        let address = SocketAddrV4::new(alias_address(member), port);
        let bound = UdpSocket::bind(address).and_then(|socket| socket.set_nonblocking(true).map(|()| socket));
        match bound {
            Ok(socket) => {
                let socket = Arc::new(socket);
                let held: Vec<((u16, u16), u64)> =
                    aliases.sockets.iter().filter(|((bound, _), _)| *bound == member).map(|(key, alias)| (*key, alias.used)).collect();
                if held.len() >= MEMBER_PORTS {
                    if let Some((oldest, _)) = held.into_iter().min_by_key(|&(_, used)| used) {
                        aliases.sockets.remove(&oldest);
                    }
                }
                aliases.sockets.insert((member, port), Alias { socket: Arc::clone(&socket), used });
                aliases.generation = aliases.generation.wrapping_add(1);
                Some(socket)
            }
            Err(error) => {
                if aliases.failed.insert((member, port)) {
                    drop(aliases);
                    self.log(&format!(
                        "tunnel: cannot bind {address} for member {member} ({error}); the game cannot reach that member's port {port}"
                    ));
                }
                None
            }
        }
    }

    /// A join names the members in the room: the addresses of any other member are no longer bound.
    fn keep_members(&self, members: &[u16]) {
        let mut aliases = lock(&self.aliases);
        let before = aliases.sockets.len();
        aliases.sockets.retain(|(member, _), _| members.contains(member));
        aliases.failed.retain(|(member, _)| members.contains(member));
        aliases.crowded = false;
        if aliases.sockets.len() != before {
            aliases.generation = aliases.generation.wrapping_add(1);
        }
    }

    /// Reads every member socket and sends what the game wrote there to that member.
    fn alias_loop(&self) {
        let mut generation = u32::MAX;
        let mut sockets: Vec<((u16, u16), Arc<UdpSocket>)> = Vec::new();
        let mut buffer = vec![0u8; 65536];
        while !self.stop.load(Acquire) {
            {
                let aliases = lock(&self.aliases);
                if aliases.generation != generation {
                    generation = aliases.generation;
                    sockets = aliases.sockets.iter().map(|(key, alias)| (*key, Arc::clone(&alias.socket))).collect();
                }
            }
            if sockets.is_empty() {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            let mut polls: Vec<WSAPOLLFD> =
                sockets.iter().map(|(_, socket)| WSAPOLLFD { fd: socket.as_raw_socket() as SOCKET, events: POLLRDNORM, revents: 0 }).collect();
            let ready = unsafe { WSAPoll(polls.as_mut_ptr(), polls.len() as u32, POLL_MS) };
            if ready <= 0 {
                if ready < 0 {
                    std::thread::sleep(Duration::from_millis(20));
                }
                continue;
            }
            for (poll, ((member, port), socket)) in polls.iter().zip(&sockets) {
                if poll.revents == 0 {
                    continue;
                }
                while let Ok((length, from)) = socket.recv_from(&mut buffer) {
                    self.send_datagram(*member, from.port(), *port, &buffer[..length]);
                }
            }
        }
    }

    // ---- the rooms' records ----

    fn is_own_port(&self, port: u16) -> bool {
        let mut ports = lock(&self.ports);
        if !ports.ports.contains(&port) && ports.at.is_none_or(|at| at.elapsed() >= PORTS_REFRESH) {
            ports.ports = (self.settings.own_ports)();
            ports.at = Some(Instant::now());
        }
        ports.ports.contains(&port)
    }

    /// The records of the rooms the PC's network lists; those of the room this game hosts, which this PC's Bonjour
    /// service multicast (`from_this_pc`), go to the relay. A room withdrawn leaves the list after the records of its
    /// message, and a room this game hosted is withdrawn from the relay whole.
    pub(crate) fn local_records(&self, message: &[u8], from_this_pc: bool) {
        let Some(message) = dns::parse(message) else { return };
        if !message.response || injected(&message.records) {
            return;
        }
        let mut rooms = lock(&self.rooms);
        let Rooms { local, hosted, .. } = &mut *rooms;
        let mut withdrawn = Vec::new();
        for record in message.records.iter().filter(|record| first_label_is(&record.owner, ROOM_RECORD)) {
            let room = room_of(&record.owner);
            if record.ttl == 0 {
                withdrawn.push(room);
                continue;
            }
            let until = Instant::now() + Duration::from_secs(u64::from(record.ttl));
            let listed = local.entry(room).or_insert(Listed { until, owned: false });
            listed.until = until;
            if let (true, Data::Raw(data)) = (from_this_pc, &record.data) {
                listed.owned |= lobby_port(data).is_some_and(|port| self.is_own_port(port));
            }
        }
        let owned = |room: &Name| local.get(room).is_some_and(|listed| listed.owned);
        let mut changed = Vec::new();
        for record in message.records.iter().filter(|record| carried(record)) {
            if !of_rooms(record, owned) {
                continue;
            }
            let key = key_of(record);
            if record.ttl == 0 {
                hosted.remove(&key);
                changed.push(record.clone());
                continue;
            }
            match hosted.get_mut(&key) {
                Some(cached) if cached.record.data == record.data => {
                    cached.seen = Instant::now();
                    cached.record.ttl = record.ttl;
                }
                _ => {
                    hosted.insert(key, Cached { record: record.clone(), seen: Instant::now() });
                    changed.push(record.clone());
                }
            }
        }
        for room in withdrawn {
            if local.remove(&room).is_some_and(|listed| listed.owned) {
                hosted.retain(|_, cached| {
                    let of_room = of_rooms(&cached.record, |name| *name == room);
                    if of_room {
                        changed.push(Record { ttl: 0, ..cached.record.clone() });
                    }
                    !of_room
                });
            }
        }
        drop(rooms);
        self.send_records(&changed);
    }

    fn send_records(&self, records: &[Record]) {
        for message in dns::messages(None, records, MESSAGE_LIMIT) {
            self.send_datagram(EVERYONE, MDNS_PORT, MDNS_PORT, &message);
        }
    }

    /// The records of the rooms another member sent, as a host sends its own: kept, every one, and
    /// multicast on this PC's network as that member's room. The member's rooms are those it sent `PNM:` records of.
    fn remote_records(&self, from: u16, message: &[u8]) {
        let Some(message) = dns::parse(message) else { return };
        let mut kept = Vec::new();
        {
            let mut rooms = lock(&self.rooms);
            let hosted: HashSet<Name> = rooms
                .remote
                .keys()
                .filter_map(|(member, (owner, ..))| (*member == from).then_some(owner))
                .chain(message.records.iter().map(|record| &record.owner))
                .filter(|owner| first_label_is(owner, ROOM_RECORD))
                .map(room_of)
                .collect();
            for record in message.records.into_iter().filter(|record| carried(record) && of_rooms(record, |room| hosted.contains(room))) {
                let key = (from, key_of(&record));
                if record.ttl == 0 {
                    rooms.remote.remove(&key);
                } else {
                    rooms.remote.insert(key, Cached { record: record.clone(), seen: Instant::now() });
                }
                kept.push(record);
            }
        }
        self.inject_member(from, &kept);
    }

    /// Multicasts a member's records again unless this PC's network lists the room itself: the same room name from two
    /// sources would be a conflict that the host's Bonjour service answers by dropping the room.
    fn inject_member(&self, member: u16, records: &[Record]) {
        let records: Vec<&Record> = {
            let rooms = lock(&self.rooms);
            let listed = |name: &Name| rooms.local.get(&room_of(name)).is_some_and(|listed| listed.until > Instant::now());
            records.iter().filter(|record| !listed(&record.owner) && !matches!(&record.data, Data::Name(target) if listed(target))).collect()
        };
        if records.is_empty() {
            return;
        }
        let address =
            Record { owner: host_name(member), rtype: dns::A, class: 0x8001, ttl: 120, data: Data::Raw(alias_address(member).octets().to_vec()) };
        let moved: Vec<Record> = records
            .into_iter()
            .map(|record| match &record.data {
                Data::Srv { priority, weight, port, .. } => {
                    Record { data: Data::Srv { priority: *priority, weight: *weight, port: *port, target: host_name(member) }, ..record.clone() }
                }
                _ => record.clone(),
            })
            .collect();
        for message in dns::messages(Some(&address), &moved, MESSAGE_LIMIT) {
            (self.settings.inject)(&message);
        }
    }

    /// Every two seconds: the rooms of others whose records ended off the list, the hosted room again to the relay, the
    /// members' rooms again to this PC, and the rooms of a member that stopped repeating them withdrawn.
    pub(crate) fn repeat(&self) {
        let now = Instant::now();
        lock(&self.rooms).local.retain(|_, listed| listed.owned || listed.until > now);
        if !self.joined.load(Acquire) {
            return;
        }
        let hosted: Vec<Record> = lock(&self.rooms).hosted.values().map(|cached| cached.record.clone()).collect();
        self.send_records(&hosted);
        let mut by_member: HashMap<u16, Vec<Record>> = HashMap::new();
        let mut gone: HashMap<u16, Vec<Record>> = HashMap::new();
        {
            let mut rooms = lock(&self.rooms);
            rooms.remote.retain(|(member, _), cached| {
                if cached.seen.elapsed() > REMOTE_EXPIRY {
                    gone.entry(*member).or_default().push(Record { ttl: 0, ..cached.record.clone() });
                    return false;
                }
                by_member.entry(*member).or_default().push(cached.record.clone());
                true
            });
        }
        for (member, records) in gone.iter().chain(by_member.iter()) {
            self.inject_member(*member, records);
        }
        for port in (self.settings.own_ports)() {
            self.send_datagram(EVERYONE, port, 0, &[]);
        }
    }

    fn discovery_loop(&self) {
        if TcpStream::connect_timeout(&BONJOUR, Duration::from_millis(500)).is_err() {
            self.log("tunnel: the Bonjour service does not answer on 127.0.0.1:5354; the game lists no LAN rooms without it, so the tunnel has none to carry");
        }
        let socket = match reusable_socket(MDNS_PORT) {
            Ok(socket) => socket,
            Err(error) => {
                self.log(&format!("tunnel: cannot listen for room records on UDP port 5353 ({error}), so the tunnel carries no rooms"));
                return;
            }
        };
        let _ = socket.set_read_timeout(Some(Duration::from_millis(200)));
        let mut joined: HashSet<Ipv4Addr> = HashSet::new();
        let mut failed: HashSet<Ipv4Addr> = HashSet::new();
        let mut none_reported = false;
        let mut interfaces_at: Option<Instant> = None;
        let mut tick = Instant::now();
        let mut buffer = vec![0u8; 9000];
        while !self.stop.load(Acquire) {
            if interfaces_at.is_none_or(|at| at.elapsed() >= INTERFACES_EVERY) {
                interfaces_at = Some(Instant::now());
                let current = interfaces();
                if current.is_empty() && !none_reported {
                    self.log("tunnel: this PC has no network interface up, so the tunnel hears no room records yet");
                }
                none_reported = current.is_empty();
                joined.retain(|address| current.contains(address));
                failed.retain(|address| current.contains(address));
                for address in current {
                    if joined.contains(&address) {
                        continue;
                    }
                    match socket.join_multicast_v4(&MDNS_GROUP, &address) {
                        Ok(()) => {
                            joined.insert(address);
                            failed.remove(&address);
                        }
                        Err(error) => {
                            if failed.insert(address) {
                                self.log(&format!("tunnel: cannot listen for room records on {address} ({error}); trying again"));
                            }
                        }
                    }
                }
            }
            if let Ok((length, from)) = socket.recv_from(&mut buffer) {
                if self.joined.load(Acquire) {
                    let from_this_pc = matches!(from.ip(), IpAddr::V4(address) if joined.contains(&address));
                    self.local_records(&buffer[..length], from_this_pc);
                }
            }
            if tick.elapsed() >= TICK {
                tick = Instant::now();
                self.repeat();
            }
        }
    }
}

fn read_frame(stream: &mut TcpStream) -> std::io::Result<Vec<u8>> {
    let mut length = [0u8; 4];
    stream.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(std::io::Error::new(ErrorKind::InvalidData, "the relay sent a frame longer than any frame of the tunnel"));
    }
    let mut payload = vec![0u8; length];
    stream.read_exact(&mut payload)?;
    Ok(payload)
}

// ---- this PC's network ----

/// The IPv4 addresses of this PC's interfaces that are connected, loopback ones left out.
fn interfaces() -> Vec<Ipv4Addr> {
    let mut size = 0u32;
    let mut table = Vec::<u8>::new();
    for _ in 0..4 {
        match unsafe { GetIpAddrTable(table.as_mut_ptr().cast(), &mut size, 0) } {
            0 => return usable_addresses(&table),
            122 => table = vec![0u8; size as usize],
            _ => break,
        }
    }
    Vec::new()
}

/// The addresses of a `MIB_IPADDRTABLE`: a row count, then rows of `[address, index, mask, broadcast, reassembly]` dwords,
/// an unused word and the word of the address's type, whose bits 3, 6 and 7 mark an address that is disconnected,
/// deleted or transient.
fn usable_addresses(table: &[u8]) -> Vec<Ipv4Addr> {
    const ROW: usize = 24;
    const NOT_IN_USE: u16 = 0x08 | 0x40 | 0x80;
    let rows = table.get(..4).map_or(0, |count| u32::from_ne_bytes(count.try_into().expect("four bytes")) as usize);
    let mut found: Vec<Ipv4Addr> = (0..rows)
        .filter_map(|row| table.get(4 + row * ROW..4 + (row + 1) * ROW))
        .filter(|row| u16::from_ne_bytes([row[22], row[23]]) & NOT_IN_USE == 0)
        .map(|row| Ipv4Addr::new(row[0], row[1], row[2], row[3]))
        .filter(|address| !address.is_loopback() && !address.is_unspecified())
        .collect();
    found.sort();
    found.dedup();
    found
}

/// The UDP ports the game's process listens on at every address, less `excluded`.
fn own_udp_ports(excluded: &[u16]) -> Vec<u16> {
    const ROW: usize = 12;
    let pid = unsafe { GetCurrentProcessId() };
    let mut size = 0u32;
    let mut table = Vec::<u8>::new();
    for _ in 0..4 {
        let status = unsafe { GetExtendedUdpTable(table.as_mut_ptr().cast(), &mut size, 0, u32::from(AF_INET), UDP_TABLE_OWNER_PID, 0) };
        match status {
            0 => break,
            122 => table = vec![0u8; size as usize + 256],
            _ => return Vec::new(),
        }
    }
    let word = |at: usize| table.get(at..at + 4).map_or(0, |bytes| u32::from_ne_bytes(bytes.try_into().expect("four bytes")));
    let rows = word(0) as usize;
    (0..rows)
        .map(|row| 4 + row * ROW)
        .filter(|&at| word(at) == 0 && word(at + 8) == pid)
        .map(|at| u16::from_be(word(at + 4) as u16))
        .filter(|port| *port != 0 && !excluded.contains(port))
        .collect()
}

/// A UDP socket on every address of this PC that other sockets may share: the Bonjour service's own sockets at port
/// 5353 share it the same way, and Windows lets a port be shared only by sockets that all ask for it.
fn reusable_socket(port: u16) -> std::io::Result<UdpSocket> {
    // Winsock stands only after the standard library made its first socket.
    drop(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?);
    unsafe {
        let handle = socket(i32::from(AF_INET), SOCK_DGRAM, IPPROTO_UDP);
        if handle == INVALID_SOCKET {
            return Err(std::io::Error::last_os_error());
        }
        let socket = UdpSocket::from_raw_socket(handle as RawSocket);
        let on: i32 = 1;
        if setsockopt(handle, SOL_SOCKET, SO_REUSEADDR, (&on as *const i32).cast(), size_of::<i32>() as i32) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let address =
            SOCKADDR_IN { sin_family: AF_INET, sin_port: port.to_be(), sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: 0 } }, sin_zero: [0; 8] };
        if bind(handle, (&address as *const SOCKADDR_IN).cast::<SOCKADDR>(), size_of::<SOCKADDR_IN>() as i32) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(socket)
    }
}

/// Sends a record message to the mDNS group on every interface of this PC, for this PC alone: the Bonjour service hears
/// it through multicast loopback, and a copy that reached the room's host would conflict with the host's own records.
/// The socket's outgoing interface is set for each send, so one send at a time holds the lock.
struct Injector {
    socket: UdpSocket,
    port: u16,
    interfaces: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    at: Option<Instant>,
    addresses: Vec<Ipv4Addr>,
}

impl Injector {
    fn new() -> std::io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_multicast_ttl_v4(0)?;
        let port = socket.local_addr()?.port();
        Ok(Self { socket, port, interfaces: Mutex::new(Known::default()) })
    }

    fn send(&self, message: &[u8]) {
        let group = SocketAddrV4::new(MDNS_GROUP, MDNS_PORT);
        let mut known = lock(&self.interfaces);
        if known.addresses.is_empty() || known.at.is_none_or(|at| at.elapsed() >= INTERFACES_EVERY) {
            *known = Known { at: Some(Instant::now()), addresses: interfaces() };
        }
        if known.addresses.is_empty() {
            let _ = self.socket.send_to(message, group);
        }
        for address in &known.addresses {
            let raw = u32::from_ne_bytes(address.octets());
            let set = unsafe {
                setsockopt(self.socket.as_raw_socket() as SOCKET, IPPROTO_IP, IP_MULTICAST_IF, (&raw as *const u32).cast(), size_of::<u32>() as i32)
            };
            if set == 0 {
                let _ = self.socket.send_to(message, group);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dns::{messages, name, parse};
    use std::net::TcpListener;

    fn record(owner: &str, rtype: u16, ttl: u32, data: Data) -> Record {
        Record { owner: name(owner), rtype, class: 1, ttl, data }
    }

    fn pnm(room: &str, port: u16, ttl: u32) -> Record {
        record(&format!("PNM:{room}._blizzard._udp.local"), 66, ttl, Data::Raw(format!("\x0a\x10lobby_info 0.0.0.0:{port} x").into_bytes()))
    }

    fn srv(room: &str, ttl: u32) -> Record {
        record(
            &format!("{room}._blizzard._udp.local"),
            dns::SRV,
            ttl,
            Data::Srv { priority: 0, weight: 0, port: 4000, target: name("host-pc.local") },
        )
    }

    fn ptr(room: &str, ttl: u32) -> Record {
        record("_blizzard._udp.local", dns::PTR, ttl, Data::Name(name(&format!("{room}._blizzard._udp.local"))))
    }

    fn one(records: &[Record]) -> Vec<u8> {
        let mut all = messages(None, records, usize::MAX);
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    #[derive(Default, Clone)]
    struct Capture(Arc<Mutex<Vec<Vec<u8>>>>);

    fn tunnel(address: String, room: &str, ports: Vec<u16>) -> (Arc<Tunnel>, Capture, Arc<Mutex<Vec<String>>>) {
        let injected = Capture::default();
        let logged = Arc::new(Mutex::new(Vec::new()));
        let (sink, lines) = (injected.clone(), Arc::clone(&logged));
        let settings = Settings {
            address,
            room: room.as_bytes().to_vec(),
            silence: Duration::from_secs(5),
            log: Box::new(move |text| lock(&lines).push(text.to_owned())),
            inject: Box::new(move |message| lock(&sink.0).push(message.to_vec())),
            own_ports: Box::new(move || ports.clone()),
            presence: Box::new(|_| {}),
        };
        (Tunnel::new(settings), injected, logged)
    }

    fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
        for _ in 0..200 {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        panic!("timed out waiting for {what}");
    }

    fn read_payload(stream: &mut TcpStream) -> Vec<u8> {
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        read_frame(stream).unwrap()
    }

    fn welcome(stream: &mut TcpStream, member: u16, others: &[u16]) {
        let mut payload = vec![WELCOME];
        payload.extend_from_slice(&member.to_le_bytes());
        payload.push(others.len() as u8);
        for other in others {
            payload.extend_from_slice(&other.to_le_bytes());
        }
        stream.write_all(&frame(&payload)).unwrap();
    }

    fn datagram_frame(from: u16, from_port: u16, to_port: u16, data: &[u8]) -> Vec<u8> {
        let mut payload = vec![DATAGRAM];
        for word in [from, from_port, to_port, data.len() as u16] {
            payload.extend_from_slice(&word.to_le_bytes());
        }
        payload.extend_from_slice(data);
        frame(&payload)
    }

    #[test]
    fn names_with_compression_pointers_are_read_and_written_out_whole() {
        let mut bytes = vec![0, 0, 0x84, 0, 0, 0, 0, 2, 0, 0, 0, 0];
        bytes.extend_from_slice(&[6, b'_', b'b', b'l', b'z', b'z', b'd', 5, b'l', b'o', b'c', b'a', b'l', 0]);
        bytes.extend_from_slice(&[0, 12, 0, 1, 0, 0, 0, 5, 0, 5, 2, b'r', b'm', 0xC0, 12]);
        bytes.extend_from_slice(&[0xC0, 19, 0, 33, 0x80, 1, 0, 0, 0, 9, 0, 8, 0, 0, 0, 0, 0x0f, 0xa0, 0xC0, 12]);
        let message = parse(&bytes).expect("a message with pointers");
        assert!(message.response);
        assert_eq!(message.records.len(), 2);
        assert_eq!(message.records[0].data, Data::Name(vec![b"rm".to_vec(), b"_blzzd".to_vec(), b"local".to_vec()]));
        assert_eq!(message.records[1].class, 0x8001);
        assert!(matches!(&message.records[1].data, Data::Srv { port: 4000, target, .. } if target == &name("_blzzd.local")));
        let again = parse(&one(&message.records)).unwrap();
        assert_eq!(again.records, message.records);
    }

    #[test]
    fn the_records_of_a_message_with_a_question_are_counted_without_it() {
        let mut bytes = vec![0, 0, 0x84, 0, 0, 1, 0, 2, 0, 0, 0, 0];
        bytes.extend_from_slice(&[1, b'a', 5, b'l', b'o', b'c', b'a', b'l', 0, 0, 12, 0, 1]);
        for text in [b'x', b'y'] {
            bytes.extend_from_slice(&[1, text, 0, 0, 16, 0, 1, 0, 0, 0, 5, 0, 1, 7]);
        }
        let message = parse(&bytes).expect("a message with a question");
        assert_eq!(message.records.len(), 2);
        assert_eq!(message.records[1].owner, vec![b"y".to_vec()]);
    }

    #[test]
    fn the_addresses_of_the_interfaces_are_those_in_use_and_not_loopback() {
        let row = |address: [u8; 4], kind: u16| {
            let mut row = [0u8; 24];
            row[..4].copy_from_slice(&address);
            row[22..].copy_from_slice(&kind.to_ne_bytes());
            row
        };
        let rows =
            [row([192, 168, 1, 5], 1), row([127, 0, 0, 1], 1), row([169, 254, 3, 4], 0x08), row([10, 0, 0, 2], 0x04), row([192, 168, 1, 5], 0)];
        let mut table = (rows.len() as u32).to_ne_bytes().to_vec();
        rows.iter().for_each(|row| table.extend_from_slice(row));
        assert_eq!(usable_addresses(&table), [Ipv4Addr::new(10, 0, 0, 2), Ipv4Addr::new(192, 168, 1, 5)]);
        assert!(usable_addresses(&[]).is_empty());
    }

    #[test]
    fn a_pointer_loop_or_a_cut_message_is_no_message() {
        let mut looped = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 0];
        looped.extend_from_slice(&[0xC0, 12, 0, 1, 0, 1, 0, 0, 0, 1, 0, 0]);
        assert!(parse(&looped).is_none());
        assert!(parse(&one(&[ptr("a", 4500)])[..20]).is_none());
    }

    #[test]
    fn long_record_lists_split_into_messages_that_each_start_with_the_lead() {
        let records: Vec<Record> = (0..40).map(|index| ptr(&format!("room{index}"), 4500)).collect();
        let lead = record("bwr-3.local", dns::A, 120, Data::Raw(vec![127, 77, 0, 3]));
        let all = messages(Some(&lead), &records, 300);
        assert!(all.len() > 1);
        let mut total = 0;
        for message in &all {
            assert!(message.len() <= 300);
            let parsed = parse(message).unwrap();
            assert_eq!(parsed.records[0], lead);
            total += parsed.records.len() - 1;
        }
        assert_eq!(total, 40);
    }

    #[test]
    fn a_member_is_the_address_127_77_with_its_number_in_the_last_two_bytes() {
        assert_eq!(alias_address(0), Ipv4Addr::new(127, 77, 0, 0));
        assert_eq!(alias_address(7), Ipv4Addr::new(127, 77, 0, 7));
        assert_eq!(alias_address(0x0102), Ipv4Addr::new(127, 77, 1, 2));
    }

    #[test]
    fn only_the_room_whose_session_port_is_the_games_own_is_hosted_and_a_closed_room_is_withdrawn() {
        let (tunnel, _, _) = tunnel("127.0.0.1:1".into(), "key", vec![6112]);
        let (stream, mut peer) = pair();
        *lock(&tunnel.out) = Some(stream);
        tunnel.joined.store(true, Release);
        let others = [pnm("other", 5000, 4500), srv("other", 120), ptr("other", 4500)];
        let mine = [pnm("Mine", 6112, 4500), srv("MINE", 120), ptr("mine", 4500), record("host-pc.local", dns::A, 120, Data::Raw(vec![1, 2, 3, 4]))];
        tunnel.local_records(&one(&others), true);
        tunnel.local_records(&one(&mine), true);
        let sent = read_payload(&mut peer);
        assert_eq!(&sent[..1], &[DATAGRAM]);
        assert_eq!(u16::from_le_bytes([sent[1], sent[2]]), EVERYONE);
        assert_eq!(u16::from_le_bytes([sent[3], sent[4]]), 5353);
        let forwarded = parse(&sent[9..]).unwrap().records;
        assert_eq!(forwarded.len(), 3);
        assert!(forwarded.iter().all(|record| record.rtype != dns::A));
        assert!(forwarded.iter().all(|record| !first_label_is(&record.owner, b"other")));
        assert_eq!(lock(&tunnel.rooms).hosted.len(), 3);
        tunnel.local_records(&one(&mine), true);
        assert!(peer.set_read_timeout(Some(Duration::from_millis(200))).is_ok());
        assert!(read_frame(&mut peer).is_err(), "an unchanged record is not sent again at once");
        tunnel.local_records(&one(&[srv("mine", 0), ptr("mine", 0)]), true);
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let goodbye = parse(&read_payload(&mut peer)[9..]).unwrap().records;
        assert!(goodbye.iter().all(|record| record.ttl == 0));
        assert_eq!(lock(&tunnel.rooms).hosted.len(), 1);
    }

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        (near, listener.accept().unwrap().0)
    }

    #[test]
    fn what_the_tunnel_multicast_itself_is_not_taken_for_a_room_of_this_game() {
        let (tunnel, _, _) = tunnel("127.0.0.1:1".into(), "key", vec![6112]);
        let copy = [
            pnm("far", 6112, 4500),
            record("far._blizzard._udp.local", dns::SRV, 120, Data::Srv { priority: 0, weight: 0, port: 1, target: name("bwr-2.local") }),
        ];
        tunnel.local_records(&one(&copy), true);
        assert!(lock(&tunnel.rooms).local.values().all(|listed| !listed.owned));
    }

    #[test]
    fn a_members_room_is_multicast_again_under_its_alias_and_withdrawn_with_a_ttl_of_zero() {
        let (tunnel, injected, _) = tunnel("127.0.0.1:1".into(), "key", Vec::new());
        tunnel.remote_records(4, &one(&[pnm("far", 6112, 4500), srv("far", 120), ptr("far", 4500)]));
        let sent = lock(&injected.0).clone();
        assert_eq!(sent.len(), 1);
        let records = parse(&sent[0]).unwrap().records;
        assert_eq!(records[0].owner, name("bwr-4.local"));
        assert_eq!((records[0].class, records[0].ttl, &records[0].data), (0x8001, 120, &Data::Raw(vec![127, 77, 0, 4])));
        assert!(matches!(&records[2].data, Data::Srv { port: 4000, target, .. } if target == &name("bwr-4.local")));
        assert_eq!(records[1].data, pnm("far", 6112, 4500).data);
        assert!(injected_records(&sent[0]));
        tunnel.remote_records(4, &one(&[srv("far", 0), ptr("far", 0)]));
        let goodbye = parse(&lock(&injected.0)[1]).unwrap().records;
        assert!(goodbye[1..].iter().all(|record| record.ttl == 0));
        assert!(lock(&tunnel.rooms).remote.len() == 1);
    }

    #[test]
    fn a_room_another_pc_multicast_is_not_hosted_even_at_the_games_own_port() {
        let (tunnel, _, _) = tunnel("127.0.0.1:1".into(), "key", vec![6112]);
        tunnel.joined.store(true, Release);
        tunnel.local_records(&one(&[pnm("lan", 6112, 4500), srv("lan", 120), ptr("lan", 4500)]), false);
        let rooms = lock(&tunnel.rooms);
        assert!(rooms.local.values().all(|listed| !listed.owned) && rooms.hosted.is_empty());
    }

    #[test]
    fn a_hosted_room_withdrawn_leaves_the_relay_whole_and_the_rooms_of_others_leave_the_list_when_their_records_end() {
        let (tunnel, _, _) = tunnel("127.0.0.1:1".into(), "key", vec![6112]);
        let (stream, mut peer) = pair();
        *lock(&tunnel.out) = Some(stream);
        tunnel.joined.store(true, Release);
        peer.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        tunnel.local_records(&one(&[pnm("mine", 6112, 4500), srv("mine", 120), ptr("mine", 4500)]), true);
        read_payload(&mut peer);
        tunnel.local_records(&one(&[pnm("mine", 6112, 0)]), true);
        let goodbye = parse(&read_payload(&mut peer)[9..]).unwrap().records;
        assert_eq!(goodbye.len(), 3);
        assert!(goodbye.iter().all(|record| record.ttl == 0));
        let rooms = lock(&tunnel.rooms);
        assert!(rooms.local.is_empty() && rooms.hosted.is_empty());
        drop(rooms);

        tunnel.local_records(&one(&[pnm("other", 5000, 1), pnm("ours", 6112, 1)]), true);
        for listed in lock(&tunnel.rooms).local.values_mut() {
            listed.until = Instant::now() - Duration::from_secs(1);
        }
        tunnel.repeat();
        assert_eq!(lock(&tunnel.rooms).local.keys().cloned().collect::<Vec<_>>(), [name("ours._blizzard._udp.local")]);
    }

    #[test]
    fn the_service_types_this_pc_lists_do_not_hold_back_a_members_room() {
        let (tunnel, injected, _) = tunnel("127.0.0.1:1".into(), "key", Vec::new());
        let types = record("_services._dns-sd._udp.local", dns::PTR, 4500, Data::Name(name("_blizzard._udp.local")));
        tunnel.local_records(&one(&[types, pnm("me", 7000, 4500), ptr("me", 4500)]), true);
        tunnel.remote_records(4, &one(&[pnm("far", 6112, 4500), srv("far", 120), ptr("far", 4500)]));
        let records = parse(&lock(&injected.0)[0]).unwrap().records;
        assert!(records.iter().any(|record| record.rtype == dns::PTR));
    }

    #[test]
    fn a_room_this_pcs_network_lists_itself_is_not_multicast_again_until_it_is_withdrawn() {
        let (tunnel, injected, _) = tunnel("127.0.0.1:1".into(), "key", Vec::new());
        tunnel.local_records(&one(&[pnm("far", 7000, 4500), srv("far", 120), ptr("far", 4500)]), false);
        tunnel.remote_records(4, &one(&[pnm("far", 6112, 4500), srv("far", 120), ptr("far", 4500)]));
        assert!(lock(&injected.0).is_empty());
        tunnel.remote_records(4, &one(&[pnm("other", 6112, 4500), srv("other", 120)]));
        assert_eq!(lock(&injected.0).len(), 1);
        tunnel.local_records(&one(&[pnm("far", 7000, 0), ptr("far", 0)]), false);
        tunnel.remote_records(4, &one(&[srv("far", 120)]));
        assert_eq!(lock(&injected.0).len(), 2);
    }

    fn injected_records(message: &[u8]) -> bool {
        injected(&parse(message).unwrap().records)
    }

    #[test]
    fn a_member_sends_only_the_records_of_its_rooms_and_every_one_of_them_is_kept() {
        let (tunnel, injected, _) = tunnel("127.0.0.1:1".into(), "key", Vec::new());
        tunnel.remote_records(4, &one(&[srv("far", 120), ptr("far", 4500)]));
        assert!(lock(&injected.0).is_empty() && lock(&tunnel.rooms).remote.is_empty());
        tunnel.remote_records(4, &one(&[pnm("far", 6112, 4500)]));
        let many: Vec<Record> = (0..100).map(|index| record("far._blizzard._udp.local", 1000 + index, 120, Data::Raw(vec![0]))).collect();
        tunnel.remote_records(4, &one(&[&[pnm("far", 6112, 4500)][..], &many].concat()));
        tunnel.remote_records(4, &one(&[srv("far", 120)]));
        assert_eq!(lock(&tunnel.rooms).remote.len(), 102);
        tunnel.remote_records(5, &one(&[pnm("near", 6112, 4500), srv("near", 120)]));
        assert_eq!(lock(&tunnel.rooms).remote.len(), 104);
    }

    #[test]
    fn a_member_that_stops_repeating_its_room_is_withdrawn() {
        let (tunnel, injected, _) = tunnel("127.0.0.1:1".into(), "key", Vec::new());
        tunnel.joined.store(true, Release);
        tunnel.remote_records(2, &one(&[pnm("far", 6112, 4500), srv("far", 120)]));
        for cached in lock(&tunnel.rooms).remote.values_mut() {
            cached.seen = Instant::now() - REMOTE_EXPIRY - Duration::from_secs(1);
        }
        tunnel.repeat();
        let last = lock(&injected.0).last().cloned().unwrap();
        assert!(parse(&last).unwrap().records[1..].iter().all(|record| record.ttl == 0));
        assert!(lock(&tunnel.rooms).remote.is_empty());
    }

    #[test]
    fn datagrams_go_between_the_game_and_the_room_through_the_address_of_a_member() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let game = UdpSocket::bind("127.0.0.1:0").unwrap();
        game.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let game_port = game.local_addr().unwrap().port();
        let other = UdpSocket::bind("127.0.0.1:0").unwrap();
        other.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
        let (tunnel, _, _) = tunnel(relay.local_addr().unwrap().to_string(), "the room", vec![game_port]);
        Tunnel::start(&tunnel, false);
        let (mut link, _) = relay.accept().unwrap();
        assert_eq!(read_payload(&mut link), [&[JOIN, 8][..], b"the room"].concat());
        welcome(&mut link, 5, &[2]);
        wait_for("the join", || tunnel.joined.load(Acquire));
        link.write_all(&datagram_frame(2, 6112, other.local_addr().unwrap().port(), b"to another program")).unwrap();
        link.write_all(&datagram_frame(2, 6112, game_port, b"to the game")).unwrap();
        let mut buffer = [0u8; 64];
        let (length, from) = game.recv_from(&mut buffer).unwrap();
        assert_eq!(&buffer[..length], b"to the game");
        assert_eq!(from, SocketAddr::from((alias_address(2), 6112)));
        game.send_to(b"to the member", from).unwrap();
        let sent = read_payload(&mut link);
        assert_eq!(sent[0], DATAGRAM);
        assert_eq!(u16::from_le_bytes([sent[1], sent[2]]), 2);
        assert_eq!(u16::from_le_bytes([sent[3], sent[4]]), game_port);
        assert_eq!(u16::from_le_bytes([sent[5], sent[6]]), 6112);
        assert_eq!(&sent[9..], b"to the member");
        assert!(other.recv_from(&mut buffer).is_err());
        tunnel.stop();
    }

    #[test]
    fn a_port_a_member_announces_is_bound_before_the_game_sends_to_it() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let (tunnel, _, _) = tunnel(relay.local_addr().unwrap().to_string(), "key", Vec::new());
        Tunnel::start(&tunnel, false);
        let (mut link, _) = relay.accept().unwrap();
        read_payload(&mut link);
        welcome(&mut link, 1, &[]);
        let port = 41234;
        link.write_all(&datagram_frame(3, port, 0, &[])).unwrap();
        wait_for("the bind", || lock(&tunnel.aliases).sockets.contains_key(&(3, port)));
        let game = UdpSocket::bind("127.0.0.1:0").unwrap();
        game.send_to(b"first", (alias_address(3), port)).unwrap();
        let sent = read_payload(&mut link);
        assert_eq!(&sent[9..], b"first");
        tunnel.stop();
    }

    #[test]
    fn a_port_of_zero_binds_nothing_and_members_beyond_the_most_a_join_names_are_not_bound() {
        let (tunnel, _, logged) = tunnel("127.0.0.1:1".into(), "key", Vec::new());
        tunnel.datagram_in(4, 0, 0, &[]);
        assert!(lock(&tunnel.aliases).sockets.is_empty());
        let port = 47311;
        for member in 1..=MAX_MEMBERS as u16 {
            assert!(tunnel.alias(member, port).is_some(), "member {member}");
        }
        assert!(tunnel.alias(1, port + 1).is_some());
        assert!(tunnel.alias(0, port).is_none());
        assert!(tunnel.alias(0, port).is_none());
        assert_eq!(lock(&logged).len(), 1);
    }

    #[test]
    fn a_member_keeps_the_addresses_of_the_ports_it_used_last_and_the_oldest_is_closed() {
        let (tunnel, _, _) = tunnel("127.0.0.1:1".into(), "key", Vec::new());
        let first = 47400;
        let past = first + MEMBER_PORTS as u16;
        for port in first..past {
            assert!(tunnel.alias(5, port).is_some());
        }
        assert!(tunnel.alias(5, first).is_some());
        assert!(tunnel.alias(5, past).is_some());
        let bound: HashSet<u16> = lock(&tunnel.aliases).sockets.keys().map(|&(_, port)| port).collect();
        assert_eq!(bound, (first..=past).filter(|&port| port != first + 1).collect());
        assert!(UdpSocket::bind((alias_address(5), first + 1)).is_ok());
    }

    #[test]
    fn the_members_a_join_names_keep_their_sockets_and_the_others_are_dropped() {
        let (tunnel, _, _) = tunnel("127.0.0.1:1".into(), "key", Vec::new());
        assert!(tunnel.alias(2, 47321).is_some());
        assert!(tunnel.alias(9, 47321).is_some());
        let generation = lock(&tunnel.aliases).generation;
        tunnel.keep_members(&[2, 3]);
        let aliases = lock(&tunnel.aliases);
        assert_eq!(aliases.sockets.keys().copied().collect::<Vec<_>>(), [(2, 47321)]);
        assert_ne!(aliases.generation, generation);
    }

    #[test]
    fn an_address_another_socket_holds_is_logged_once_and_the_rest_goes_on() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let (tunnel, _, logged) = tunnel(relay.local_addr().unwrap().to_string(), "key", Vec::new());
        let held = UdpSocket::bind((alias_address(6), 0)).unwrap();
        let port = held.local_addr().unwrap().port();
        assert!(tunnel.alias(6, port).is_none());
        assert!(tunnel.alias(6, port).is_none());
        let lines = lock(&logged).clone();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("cannot bind 127.77.0.6"), "{lines:?}");
        assert!(tunnel.alias(7, port).is_some());
        assert!(tunnel.alias(0, port).is_some());
    }

    #[test]
    fn a_relay_that_refuses_the_room_turns_the_tunnel_off_and_nothing_else() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let (tunnel, _, logged) = tunnel(relay.local_addr().unwrap().to_string(), "key", Vec::new());
        Tunnel::start(&tunnel, false);
        let (mut link, _) = relay.accept().unwrap();
        read_payload(&mut link);
        link.write_all(&frame(&[FAILURE, 4])).unwrap();
        wait_for("the log", || lock(&logged).iter().any(|line| line.contains("code 4")));
        assert!(!tunnel.joined.load(Acquire));
        relay.set_nonblocking(true).unwrap();
        std::thread::sleep(RETRY_AFTER + Duration::from_millis(500));
        assert!(relay.accept().is_err(), "the tunnel does not join again");
    }

    #[test]
    fn a_connection_that_ends_is_joined_again() {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let (tunnel, _, _) = tunnel(relay.local_addr().unwrap().to_string(), "key", Vec::new());
        Tunnel::start(&tunnel, false);
        let (mut first, _) = relay.accept().unwrap();
        read_payload(&mut first);
        welcome(&mut first, 1, &[]);
        wait_for("the join", || tunnel.joined.load(Acquire));
        drop(first);
        wait_for("the end", || !tunnel.joined.load(Acquire));
        let (mut second, _) = relay.accept().unwrap();
        assert_eq!(read_payload(&mut second), [&[JOIN, 3][..], b"key"].concat());
        welcome(&mut second, 9, &[]);
        wait_for("the second join", || tunnel.joined.load(Acquire));
        assert_eq!(tunnel.member.load(Relaxed), 9);
        tunnel.stop();
    }

    #[test]
    fn the_session_port_is_read_from_the_lobby_info_text() {
        assert_eq!(lobby_port(b"\x12\x0e0.0.0.0:6112\"x"), Some(6112));
        assert_eq!(lobby_port(b"no port here"), None);
    }
}
