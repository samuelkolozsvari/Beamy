//! Lets Bitfocus Companion switch scenes over the local network with plain HTTP.

use crate::output::Shared;
use crate::show::Show;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 8765;

const RETRY: Duration = Duration::from_secs(2);
/// How long one client may take in total to send its request.
const TIMEOUT: Duration = Duration::from_secs(2);
const MAX_REQUEST: usize = 8 * 1024;
const MAX_CLIENTS: usize = 32;

pub fn spawn(shared: Arc<Mutex<Shared>>) {
    std::thread::spawn(move || listen(shared, (Ipv4Addr::UNSPECIFIED, PORT).into()));
}

fn listen(shared: Arc<Mutex<Shared>>, address: SocketAddr) {
    let mut listener = None;
    let mut last_try: Option<Instant> = None;
    // Every client thread holds a clone, so the count is the number of clients.
    let clients = Arc::new(());
    loop {
        if !shared.lock().unwrap().show.network {
            listener = None;
            last_try = None;
        } else if listener.is_none() && last_try.is_none_or(|t| t.elapsed() >= RETRY) {
            last_try = Some(Instant::now());
            let error = match bind(address) {
                Ok(bound) => {
                    listener = Some(bound);
                    None
                }
                Err(e) if e.kind() == ErrorKind::AddrInUse => {
                    Some(format!("Port {} is used by another program.", address.port()))
                }
                Err(e) => Some(format!("Port {} could not be opened: {e}", address.port())),
            };
            shared.lock().unwrap().network_error = error;
        }
        let Some(Ok((stream, _))) = listener.as_ref().map(|l| l.accept()) else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        if Arc::strong_count(&clients) <= MAX_CLIENTS {
            let (shared, client) = (shared.clone(), clients.clone());
            std::thread::spawn(move || {
                // An error means the client went away, so there is nobody to tell.
                let _ = serve(stream, &shared);
                drop(client);
            });
        }
    }
}

fn bind(address: SocketAddr) -> std::io::Result<TcpListener> {
    let listener = TcpListener::bind(address)?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

fn serve(mut stream: TcpStream, shared: &Mutex<Shared>) -> std::io::Result<()> {
    // On macOS it inherits non-blocking from the listener.
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let deadline = Instant::now() + TIMEOUT;
    let mut content_type = "application/json";
    let (status, body) = match read_header(&mut stream, deadline) {
        Ok(header) => {
            let mut shared = shared.lock().unwrap();
            if !shared.show.network {
                return Ok(());
            }
            if header.starts_with("GET / ") {
                content_type = "text/html; charset=utf-8";
                ("200 OK", include_str!("web.html").to_string())
            } else {
                let (status, json) = answer(&mut shared.show, &header);
                (status, json.to_string())
            }
        }
        Err(status) => (status, failure(status, "Request not understood").1.to_string()),
    };
    let length = body.len();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {length}\r\n\
         Allow: GET, POST\r\nConnection: close\r\n\r\n{body}"
    )?;
    // Closing with unread data, such as a POST body, would reset the connection
    // and could lose the answer.
    stream.shutdown(std::net::Shutdown::Write)?;
    while read(&mut stream, &mut [0; 1024], deadline)? > 0 {}
    Ok(())
}

/// Fails once the deadline has passed, because a zero timeout is an error.
fn read(stream: &mut TcpStream, buffer: &mut [u8], deadline: Instant) -> std::io::Result<usize> {
    stream.set_read_timeout(Some(deadline.saturating_duration_since(Instant::now())))?;
    stream.read(buffer)
}

/// Returns everything up to the empty line, or the HTTP status to refuse with.
fn read_header(stream: &mut TcpStream, deadline: Instant) -> Result<String, &'static str> {
    let mut header = Vec::new();
    let mut buffer = [0; 1024];
    loop {
        match read(stream, &mut buffer, deadline) {
            Ok(0) => return Err("400 Bad Request"),
            Ok(n) => header.extend(&buffer[..n]),
            Err(_) => return Err("408 Request Timeout"),
        }
        if let Some(end) = header.windows(4).position(|w| w == b"\r\n\r\n") {
            header.truncate(end);
            return Ok(String::from_utf8_lossy(&header).into_owned());
        }
        if header.len() > MAX_REQUEST {
            return Err("431 Request Header Fields Too Large");
        }
    }
}

fn failure(status: &'static str, error: &str) -> (&'static str, Value) {
    (status, json!({ "error": error }))
}

fn answer(show: &mut Show, header: &str) -> (&'static str, Value) {
    let words: Vec<_> = header.lines().next().unwrap_or_default().split(' ').collect();
    let [method, path, version] = words[..] else {
        return failure("400 Bad Request", "Request not understood");
    };
    if !version.starts_with("HTTP/1.") {
        return failure("400 Bad Request", "Request not understood");
    }
    if method != "GET" && method != "POST" {
        return failure("405 Method Not Allowed", "Use GET or POST");
    }
    let not_found = failure("404 Not Found", "Address not found");
    let body = match path.split('/').collect::<Vec<_>>()[..] {
        ["", "scenes"] => {
            let on: BTreeMap<_, _> = show.scenes.iter().map(|s| (s.id, s.on)).collect();
            let scenes: Vec<_> = show.scenes.iter().map(|s| scene_json(show, s.id)).collect();
            json!({ "blackout": show.blackout, "scenes": scenes, "on": on })
        }
        ["", "blackout", action] => {
            show.blackout = match action {
                "toggle" => !show.blackout,
                "on" => true,
                "off" => false,
                _ => return not_found,
            };
            json!({ "blackout": show.blackout })
        }
        ["", "scene", id, action] => {
            let Some(id) = id.parse().ok().filter(|id| show.scene(*id).is_some()) else {
                return failure("404 Not Found", "Scene not found");
            };
            match action {
                "toggle" => show.toggle_scene(id),
                "on" => show.play_scene(id),
                "off" => show.stop_scene(id),
                _ => return not_found,
            }
            scene_json(show, id)
        }
        _ => return not_found,
    };
    ("200 OK", body)
}

fn scene_json(show: &Show, id: u32) -> Value {
    show.scene(id).map(|s| json!({ "id": id, "name": s.name, "on": s.on })).into()
}

/// This computer's address on the network. Connecting a UDP socket sends nothing.
fn lan_ip() -> std::io::Result<std::net::IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80))?;
    Ok(socket.local_addr()?.ip())
}

pub fn ip() -> std::net::IpAddr {
    lan_ip().unwrap_or(Ipv4Addr::LOCALHOST.into())
}

/// The full address of a path, for a browser or Companion.
pub fn address(path: &str) -> String {
    format!("http://{}:{PORT}{path}", ip())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::Status;
    use crate::show::Role;
    use std::collections::BTreeSet;

    /// Scenes 1 and 2 are joined, and 2 is on.
    fn show() -> Show {
        let mut show = Show::default();
        show.add_lamp("A".into(), 1, vec![Role::Dimmer]);
        show.save_scene(&BTreeSet::new());
        show.save_scene(&BTreeSet::new());
        show.scene_mut(2).unwrap().place = (crate::show::BUTTON.0, 0);
        show.play_scene(2);
        show
    }

    #[test]
    fn addresses_control_the_show() {
        let mut show = show();
        let mut get = |path: &str| answer(&mut show, &format!("GET {path} HTTP/1.1\r\nHost: x"));
        let scene = |on: bool| ("200 OK", json!({ "id": 1, "name": "Scene 1", "on": on }));
        assert_eq!(get("/scene/1/toggle"), scene(true));
        assert_eq!(get("/scene/1/toggle"), scene(false));
        assert_eq!(get("/scene/1/on"), scene(true));
        assert_eq!(get("/scene/1/on"), scene(true));
        assert_eq!(get("/blackout/toggle").1, json!({ "blackout": true }));
        assert_eq!(get("/blackout/on").1, json!({ "blackout": true }));
        let all = json!({
            "blackout": true,
            "scenes": [
                { "id": 1, "name": "Scene 1", "on": true },
                { "id": 2, "name": "Scene 2", "on": false },
            ],
            "on": { "1": true, "2": false },
        });
        assert_eq!(get("/scenes"), ("200 OK", all));
        assert_eq!(get("/scene/1/off"), scene(false));
        assert_eq!(get("/blackout/off").1, json!({ "blackout": false }));
        for path in ["/", "/scene/9/on", "/scene/x/on", "/scene/1/jump", "/scene/1", "/blackout/x"] {
            assert_eq!(get(path).0, "404 Not Found", "{path}");
        }
        assert_eq!(answer(&mut show, "POST /scene/1/on HTTP/1.1"), scene(true));
        assert_eq!(answer(&mut show, "PUT /scene/1/off HTTP/1.1").0, "405 Method Not Allowed");
        for garbage in ["", "hello", "GET /scenes", "GET /scenes FTP/1.0"] {
            assert_eq!(answer(&mut show, garbage).0, "400 Bad Request", "{garbage}");
        }
    }

    fn send(address: SocketAddr, request: &[u8]) -> String {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.write_all(request).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    fn wait_until(what: &str, done: impl Fn() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(1), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn server_survives_bad_clients_and_follows_the_switch() {
        let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = taken.local_addr().unwrap();
        let shared = Arc::new(Mutex::new(Shared {
            show: show(),
            file: Default::default(),
            status: Status::NotFound,
            ports: Vec::new(),
            notice: None,
            network_error: None,
        }));
        let server = shared.clone();
        std::thread::spawn(move || listen(server, address));
        let failed = || shared.lock().unwrap().network_error.is_some();
        let switch = |on| shared.lock().unwrap().show.network = on;
        wait_until("a taken port is reported", failed);
        drop(taken);
        // Off and on again binds at once instead of after the retry pause.
        switch(false);
        std::thread::sleep(Duration::from_millis(100));
        switch(true);
        wait_until("the error clears", || !failed());

        let start = Instant::now();
        let mut silent = TcpStream::connect(address).unwrap();
        let mut half = TcpStream::connect(address).unwrap();
        half.write_all(b"GET /sce").unwrap();
        assert!(send(address, b"\x00\xff\x16garbage\r\n\r\n").starts_with("HTTP/1.1 400 "));
        assert!(send(address, &[b'x'; 100_000]).starts_with("HTTP/1.1 431 "));
        let page = send(address, b"GET / HTTP/1.1\r\n\r\n");
        assert!(page.contains("text/html") && page.ends_with("</html>\n"));
        let post = b"POST /scene/1/toggle HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}";
        let answer = send(address, post);
        assert!(answer.starts_with("HTTP/1.1 200 OK\r\n"));
        let (header, body) = answer.split_once("\r\n\r\n").unwrap();
        assert!(header.contains(&format!("Content-Length: {}\r\n", body.len())));
        assert_eq!(body, r#"{"id":1,"name":"Scene 1","on":true}"#);
        assert!(shared.lock().unwrap().show.scene(1).unwrap().on);
        assert!(start.elapsed() < Duration::from_secs(1), "a silent client blocks the others");
        let mut refused = String::new();
        silent.read_to_string(&mut refused).unwrap();
        assert!(refused.starts_with("HTTP/1.1 408 "));

        switch(false);
        wait_until("the port closes", || TcpStream::connect(address).is_err());
    }
}
