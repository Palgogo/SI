//! Minimal, bounded HTTP/1.1 transport for a trusted local network.
//! No filesystem access, arbitrary routes, external assets or host commands.
use super::{Buzzer, Press};
use std::{
    io::{self, Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const MAX_CONNECTIONS: usize = 16;
const MAX_REQUEST: usize = 4096;
const REQUEST_BUDGET: Duration = Duration::from_secs(2);
const IO_SLICE: Duration = Duration::from_millis(100);
const INDEX: &str = include_str!("player.html");
const SCRIPT: &str = include_str!("player.js");
const STYLE: &str = include_str!("player.css");

/// Opt-in local listener. Dropping this handle stops the listener and joins
/// its bounded worker set. No socket is opened merely by constructing Buzzer.
pub struct BuzzerServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    buzzer: Buzzer,
}

impl BuzzerServer {
    /// For local rehearsal only. Port zero requests an OS-assigned port.
    pub fn loopback(buzzer: Buzzer, port: u16) -> io::Result<Self> {
        Self::start(buzzer, SocketAddr::from(([127, 0, 0, 1], port)))
    }

    /// The caller must explicitly choose a loopback or private interface IP.
    /// Wildcard/public IPs are rejected. The caller should not port-forward it.
    pub fn start(buzzer: Buzzer, addr: SocketAddr) -> io::Result<Self> {
        if !allowed_ip(addr.ip()) || (addr.port() != 0 && addr.port() < 1024) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "buzzer requires an explicit private or loopback IP and an unprivileged port (or zero)",
            ));
        }
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let thread_buzzer = buzzer.clone();
        let worker = thread::Builder::new()
            .name("si-buzzer-http".into())
            .spawn(move || {
                run(listener, addr, thread_buzzer, thread_stop);
            })?;
        Ok(Self {
            addr,
            stop,
            worker: Some(worker),
            buzzer,
        })
    }

    pub fn address(&self) -> SocketAddr {
        self.addr
    }

    /// Give this URL privately to the assigned player. Fragment is not sent
    /// in HTTP requests or referrers; JS uses the token in an auth header.
    pub fn player_url(&self, token: &str) -> String {
        format!("http://{}/#{}", self.addr, token)
    }

    pub fn shutdown(mut self) {
        self.stop_and_join();
    }

    fn stop_and_join(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
        self.buzzer.reset();
    }
}

impl Drop for BuzzerServer {
    fn drop(&mut self) {
        if self.worker.is_some() {
            self.stop_and_join();
        }
    }
}

fn allowed_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || (ip.segments()[0] & 0xfe00 == 0xfc00),
    }
}

fn run(listener: TcpListener, addr: SocketAddr, buzzer: Buzzer, stop: Arc<AtomicBool>) {
    let mut connections: Vec<JoinHandle<()>> = Vec::new();
    while !stop.load(Ordering::Acquire) {
        let mut i = 0;
        while i < connections.len() {
            if connections[i].is_finished() {
                let _ = connections.swap_remove(i).join();
            } else {
                i += 1;
            }
        }
        match listener.accept() {
            Ok((socket, peer)) => {
                if connections.len() >= MAX_CONNECTIONS || !allowed_ip(peer.ip()) {
                    // Drop excess/untrusted connections without spawning more workers.
                    continue;
                }
                let buzzer = buzzer.clone();
                let stop = stop.clone();
                if let Ok(worker) = thread::Builder::new()
                    .name("si-buzzer-request".into())
                    .spawn(move || serve(socket, addr, &buzzer, &stop))
                {
                    connections.push(worker);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10))
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    drop(listener);
    for worker in connections {
        let _ = worker.join();
    }
}

fn serve(mut socket: TcpStream, addr: SocketAddr, buzzer: &Buzzer, stop: &AtomicBool) {
    if socket.set_read_timeout(Some(IO_SLICE)).is_err()
        || socket.set_write_timeout(Some(IO_SLICE)).is_err()
    {
        return;
    }
    let deadline = Instant::now() + REQUEST_BUDGET;
    let mut buffer = Vec::with_capacity(MAX_REQUEST);
    let mut chunk = [0u8; 1024];
    let request = loop {
        if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
            return;
        }
        match socket.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                if buffer.len() + n > MAX_REQUEST {
                    respond(
                        &mut socket,
                        "431 Request Header Fields Too Large",
                        "text/plain",
                        "Request too large",
                        stop,
                        deadline,
                    );
                    return;
                }
                buffer.extend_from_slice(&chunk[..n]);
                if let Some(end) = buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                    if end + 4 != buffer.len() {
                        return;
                    }
                    break std::str::from_utf8(&buffer[..end]).ok();
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(_) => return,
        }
    };
    let Some(request) = request.and_then(|r| Request::parse(r, addr)) else {
        respond(
            &mut socket,
            "400 Bad Request",
            "text/plain",
            "Invalid request",
            stop,
            deadline,
        );
        return;
    };
    if stop.load(Ordering::Acquire) {
        return;
    }
    let (status, kind, body) = route(request, buzzer);
    respond(&mut socket, status, kind, &body, stop, deadline);
}

struct Request<'a> {
    method: &'a str,
    path: &'a str,
    token: Option<&'a str>,
    epoch: Option<u64>,
}

impl<'a> Request<'a> {
    fn parse(raw: &'a str, addr: SocketAddr) -> Option<Self> {
        let mut lines = raw.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let method = first.next()?;
        let path = first.next()?;
        if first.next()? != "HTTP/1.1" || first.next().is_some() {
            return None;
        }
        let (mut host, mut origin, mut authorization, mut epoch, mut length) =
            (None, None, None, None, None);
        for line in lines {
            let (key, value) = line.split_once(':')?;
            if !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                return None;
            }
            let value = value.trim();
            let slot = if key.eq_ignore_ascii_case("host") {
                &mut host
            } else if key.eq_ignore_ascii_case("origin") {
                &mut origin
            } else if key.eq_ignore_ascii_case("authorization") {
                &mut authorization
            } else if key.eq_ignore_ascii_case("x-buzzer-epoch") {
                &mut epoch
            } else if key.eq_ignore_ascii_case("content-length") {
                &mut length
            } else if key.eq_ignore_ascii_case("transfer-encoding") {
                return None;
            } else {
                continue;
            };
            if slot.replace(value).is_some() {
                return None;
            }
        }
        if length.is_some_and(|v| v != "0") {
            return None;
        }
        let host = host?;
        let exact = addr.to_string();
        let localhost = format!("localhost:{}", addr.port());
        // Require the literal listening address, not an attacker-controlled DNS name.
        if host != exact && !(addr.ip().is_loopback() && host == localhost) {
            return None;
        }
        if origin.is_some_and(|v| v != format!("http://{host}")) {
            return None;
        }
        Some(Self {
            method,
            path,
            token: authorization.and_then(|v| v.strip_prefix("Bearer ")),
            epoch: epoch.and_then(|v| v.parse().ok()),
        })
    }
}

fn route(request: Request<'_>, buzzer: &Buzzer) -> (&'static str, &'static str, String) {
    const TEXT: &str = "text/plain; charset=utf-8";
    const OK: &str = "200 OK";
    const DENIED: &str = "401 Unauthorized";
    match (request.method, request.path) {
        ("GET", "/") => (OK, "text/html; charset=utf-8", INDEX.into()),
        ("GET", "/player.js") => (OK, "application/javascript; charset=utf-8", SCRIPT.into()),
        ("GET", "/player.css") => (OK, "text/css; charset=utf-8", STYLE.into()),
        ("GET", "/state") => {
            let Some((player, state)) = request.token.and_then(|t| buzzer.player_snapshot(t))
            else {
                return (DENIED, TEXT, "Unauthorized".into());
            };
            let phase = if state.winner.is_some() {
                "won"
            } else if state.armed {
                "armed"
            } else {
                "closed"
            };
            let (slot, winner) = state.winner.map_or((String::new(), String::new()), |w| {
                (w.slot.to_string(), w.name)
            });
            (
                OK,
                TEXT,
                format!(
                    "{}\n{}\n{}\n{}\n{}\n{}",
                    state.epoch, phase, slot, winner, player.name, player.slot
                ),
            )
        }
        ("POST", "/press") => {
            let (Some(token), Some(epoch)) = (request.token, request.epoch) else {
                return (
                    "400 Bad Request",
                    TEXT,
                    "Missing capability or epoch".into(),
                );
            };
            let result = buzzer.press(token, epoch);
            match result {
                Press::Accepted => (OK, TEXT, "accepted".into()),
                Press::AlreadyWon => ("409 Conflict", TEXT, "already-won".into()),
                Press::Stale => ("409 Conflict", TEXT, "stale".into()),
                Press::Closed => ("409 Conflict", TEXT, "closed".into()),
                Press::Unauthorized => (DENIED, TEXT, "Unauthorized".into()),
            }
        }
        _ => ("404 Not Found", TEXT, "Not found".into()),
    }
}

fn respond(
    socket: &mut TcpStream,
    status: &str,
    kind: &str,
    body: &str,
    stop: &AtomicBool,
    deadline: Instant,
) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'\r\n\r\n{body}",
        body.len()
    );
    let mut bytes = response.as_bytes();
    while !bytes.is_empty() && !stop.load(Ordering::Acquire) && Instant::now() < deadline {
        match socket.write(bytes) {
            Ok(0) => break,
            Ok(n) => bytes = &bytes[n..],
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_public_bind_and_wildcard_without_opening_socket() {
        for ip in ["0.0.0.0", "8.8.8.8", "::", "2001:4860:4860::8888"] {
            assert!(!allowed_ip(ip.parse().unwrap()));
        }
        assert!(allowed_ip("127.0.0.1".parse().unwrap()));
        assert!(allowed_ip("192.168.1.2".parse().unwrap()));
    }

    #[test]
    fn validates_host_origin_framing_and_duplicate_headers() {
        let addr = "127.0.0.1:8000".parse().unwrap();
        assert!(Request::parse("GET / HTTP/1.1\r\nHost: 127.0.0.1:8000", addr).is_some());
        assert!(Request::parse("GET / HTTP/1.1\r\nHost: evil.test:8000", addr).is_none());
        assert!(
            Request::parse(
                "POST /press HTTP/1.1\r\nHost: 127.0.0.1:8000\r\nOrigin: http://evil.test",
                addr
            )
            .is_none()
        );
        assert!(
            Request::parse(
                "GET / HTTP/1.1\r\nHost: 127.0.0.1:8000\r\nHost: localhost:8000",
                addr
            )
            .is_none()
        );
        assert!(
            Request::parse(
                "POST /press HTTP/1.1\r\nHost: 127.0.0.1:8000\r\nContent-Length: 1",
                addr
            )
            .is_none()
        );
    }
}
