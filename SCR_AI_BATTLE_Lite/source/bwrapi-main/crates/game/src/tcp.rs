//! The one way this DLL opens a TCP connection to a server named in the config.

use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Connects to the address within `within` in all, the name's resolution included: the system waits for a name server
/// far longer than a thread of the game may. The time left is shared by the targets the name resolves to.
pub(crate) fn connect(address: &str, within: Duration) -> std::io::Result<TcpStream> {
    let deadline = Instant::now() + within;
    let targets = resolve(address, within)?;
    let mut failure = None;
    for (index, target) in targets.iter().enumerate() {
        let share = deadline.saturating_duration_since(Instant::now()) / (targets.len() - index) as u32;
        match TcpStream::connect_timeout(target, share.max(Duration::from_millis(1))) {
            Ok(stream) => return Ok(stream),
            Err(error) => failure = Some(error),
        }
    }
    Err(failure.unwrap_or_else(|| std::io::Error::new(ErrorKind::InvalidInput, "the address names no target")))
}

/// The resolution runs on a thread of its own that outlives a wait that ran out, as the system's call cannot be cut short.
fn resolve(address: &str, within: Duration) -> std::io::Result<Vec<SocketAddr>> {
    let (send, receive) = std::sync::mpsc::channel();
    let name = address.to_owned();
    std::thread::spawn(move || {
        let _ = send.send(name.to_socket_addrs().map(Iterator::collect));
    });
    receive
        .recv_timeout(within)
        .unwrap_or_else(|_| Err(std::io::Error::new(ErrorKind::TimedOut, format!("the name did not resolve within {} seconds", within.as_secs()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_that_names_no_target_is_an_error() {
        assert_eq!(connect("", Duration::from_secs(1)).unwrap_err().kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn a_listening_address_connects_by_name_or_number() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(connect(&format!("127.0.0.1:{port}"), Duration::from_secs(5)).is_ok());
        assert!(connect(&format!("localhost:{port}"), Duration::from_secs(5)).is_ok());
    }
}
