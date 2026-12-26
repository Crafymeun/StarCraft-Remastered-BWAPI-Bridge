use super::*;

const PAGE: &[u8] = b"<!DOCTYPE html><html><head><route path=\"panel/OptionsPanel\"></route><script src=\"OptionsPanel.js\"></script></head><body><div id=\"root\"></div></body></html>";

fn response(body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.0 200 OK\r\nContent-Length: {}\r\nCache-Control: private, max-age=86400\r\n\r\n", body.len()).into_bytes();
    out.extend_from_slice(body);
    out
}

fn options_html(panel: &str) -> Vec<u8> {
    match panel {
        "OptionsPanel" => b"<script src=\"http://127.0.0.1:1/tab.js\"></script>".to_vec(),
        _ => Vec::new(),
    }
}

fn expected(html: &[u8]) -> Vec<u8> {
    let at = find(PAGE, b"</head>").unwrap();
    response(&[&PAGE[..at], html, &PAGE[at..]].concat())
}

/// What the wire gets for `sends`, each a call's buffers, and after which send it went out.
fn wire(sends: &[&[&[u8]]], html_of: fn(&str) -> Vec<u8>) -> Vec<(usize, Vec<u8>)> {
    let mut held = Vec::new();
    sends.iter().enumerate().filter_map(|(index, parts)| feed(&mut held, parts.iter().copied(), html_of).map(|out| (index, out))).collect()
}

#[test]
fn a_panel_page_sent_in_pieces_goes_out_whole_with_the_html_and_its_length() {
    let whole = response(PAGE);
    let header_end = header_end(&whole).unwrap();
    let out = wire(&[&[&whole[..9]], &[&whole[9..header_end]], &[&whole[header_end..]]], options_html);
    let html = options_html("OptionsPanel");
    assert_eq!(out, [(2, expected(&html))]);
    let text = String::from_utf8(out[0].1.clone()).unwrap();
    assert!(text.contains(&format!("Content-Length: {}\r\n", PAGE.len() + html.len())));
    assert!(text.contains("Cache-Control: private, max-age=86400\r\n\r\n<!DOCTYPE"));
}

#[test]
fn the_buffers_of_one_send_read_as_one() {
    let whole = response(PAGE);
    let out = wire(&[&[&whole[..4], &whole[4..30], &whole[30..]]], options_html);
    assert_eq!(out, [(0, expected(&options_html("OptionsPanel")))]);
}

#[test]
fn several_pages_of_a_panel_go_in_their_order() {
    let mut pages = Pages(Vec::new());
    pages.set(1, "OptionsPanel", Some(b"<a>"));
    pages.set(2, "OptionsPanel", Some(b"<b>"));
    pages.set(2, "GameCreatePanel", Some(b"<x>"));
    pages.set(1, "OptionsPanel", Some(b"<A>"));
    assert_eq!(pages.html("OptionsPanel"), b"<A><b>");
    let out = with_html(&response(PAGE), |panel| pages.html(panel)).unwrap();
    assert_eq!(out, expected(b"<A><b>"));
}

#[test]
fn what_is_no_page_of_a_registered_panel_goes_out_as_it_came() {
    let other = PAGE.swapped(b"panel/OptionsPanel", b"panel/MainMenuPanel");
    let no_head = PAGE.swapped(b"</head>", b"</hea_>");
    for body in [&other[..], &no_head, b"var x = 1;", b"{\"routes\":[]}"] {
        let whole = response(body);
        assert_eq!(wire(&[&[&whole]], options_html), [(0, whole.clone())], "{}", String::from_utf8_lossy(body));
    }
    let script = vec![b'x'; BODY_LIMIT + 1];
    let large = response(&script);
    let end = header_end(&large).unwrap();
    assert_eq!(wire(&[&[&large[..end]]], options_html), [(0, large[..end].to_vec())], "a large body goes out with its header");
    let no_length = b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n".to_vec();
    assert_eq!(wire(&[&[&no_length]], options_html), [(0, no_length.clone())]);
    let missing = b"HTTP/1.0 404 Not Found\r\nContent-Length: 9\r\n\r\n".to_vec();
    assert_eq!(wire(&[&[&missing]], options_html), [(0, missing.clone())], "only a 200 waits for its body");
    let endless = [b"HTTP/1.0 200 OK\r\nX: ".to_vec(), vec![b'y'; HEADER_LIMIT]].concat();
    assert_eq!(wire(&[&[&endless]], options_html), [(0, endless.clone())], "a header that does not end goes out");
}

#[test]
fn only_a_send_that_starts_a_response_is_held() {
    assert!(starts_response([&b"HTTP/1.0 "[..]]));
    assert!(starts_response([&b"HT"[..], b"TP/1.1 200"]));
    assert!(!starts_response([&b"HTTP"[..]]));
    assert!(!starts_response([&b"GET / HTTP/1.1"[..]]));
    assert!(!starts_response([&b"\x81\x05hello"[..]]));
    assert!(!starts_response(std::iter::empty()));
}

#[test]
fn a_session_takes_its_pages_off_and_keeps_the_others_in_place() {
    let mut pages = Pages(Vec::new());
    pages.set(1, "OptionsPanel", Some(b"1"));
    pages.set(2, "OptionsPanel", Some(b"2"));
    pages.set(3, "OptionsPanel", Some(b"3"));
    pages.set(2, "GameCreatePanel", Some(b"g"));
    pages.replace(2, &[("GameCreatePanel".to_owned(), b"G".to_vec()), ("OptionsPanel".to_owned(), b"two".to_vec())]);
    assert_eq!(pages.html("OptionsPanel"), b"1two3");
    pages.replace(2, &[("OptionsPanel".to_owned(), b"2".to_vec())]);
    assert_eq!((pages.html("OptionsPanel"), pages.html("GameCreatePanel")), (b"123".to_vec(), Vec::new()));
    pages.set(1, "OptionsPanel", None);
    pages.set(9, "OptionsPanel", None);
    assert_eq!(pages.html("OptionsPanel"), b"23");
    pages.replace(3, &[]);
    pages.replace(2, &[]);
    assert!(pages.0.is_empty());
}

#[test]
fn the_detour_sends_a_held_page_whole_and_passes_the_rest_and_ends_with_its_sessions() {
    use std::io::Read;
    use std::os::windows::io::AsRawSocket;

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let client = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (mut server, _) = listener.accept().unwrap();
    let socket = client.as_raw_socket() as SOCKET;
    let real_send = bwrapi_client::system::procedure("ws2_32.dll", b"WSASend\0").unwrap();
    let real_close = bwrapi_client::system::procedure("ws2_32.dll", b"closesocket\0").unwrap();
    SEND.store(real_send, Release);
    CLOSE.store(real_close, Release);
    let owner = &PAGES as *const _ as usize;
    set(owner, "OptionsPanel", Some(b"<x>")).unwrap();
    assert_eq!(WATCH.load(Acquire), 1);

    let call = |parts: &[&[u8]]| unsafe {
        let buffers: Vec<WSABUF> = parts.iter().map(|part| WSABUF { len: part.len() as u32, buf: part.as_ptr().cast_mut() }).collect();
        let mut sent = 0u32;
        let status = wsa_send(socket, buffers.as_ptr(), buffers.len() as u32, &mut sent, 0, std::ptr::null_mut(), std::ptr::null_mut());
        (status, sent)
    };
    let whole = response(PAGE);
    let end = header_end(&whole).unwrap();
    assert_eq!(call(&[&whole[..9]]), (0, 9));
    assert_eq!(WATCH.load(Acquire), 2, "the response is held");
    assert_eq!(call(&[&whole[9..20], &whole[20..end]]), (0, end as u32 - 9));
    assert_eq!(call(&[&whole[end..]]), (0, PAGE.len() as u32));
    assert_eq!(WATCH.load(Acquire), 1);
    assert_eq!(call(&[b"ping"]), (0, 4), "other bytes pass");
    let want = [expected(b"<x>"), b"ping".to_vec()].concat();
    let mut got = vec![0u8; want.len()];
    server.read_exact(&mut got).unwrap();
    assert_eq!(got, want);

    assert_eq!(call(&[&whole[..end]]), (0, end as u32));
    unsafe { close_socket(socket) };
    std::mem::forget(client);
    let mut tail = Vec::new();
    server.read_to_end(&mut tail).unwrap();
    assert_eq!(tail, &whole[..end], "a close sends what the socket held");

    remove(owner);
    assert_eq!((WATCH.load(Acquire), REGISTERED.load(Acquire)), (0, 0));
    assert!(HELD.iter().all(|holder| holder.socket.load(Acquire) == 0));
}

trait Swapped {
    fn swapped(&self, from: &[u8], to: &[u8]) -> Vec<u8>;
}

impl Swapped for [u8] {
    fn swapped(&self, from: &[u8], to: &[u8]) -> Vec<u8> {
        let at = find(self, from).unwrap();
        [&self[..at], to, &self[at + from.len()..]].concat()
    }
}
