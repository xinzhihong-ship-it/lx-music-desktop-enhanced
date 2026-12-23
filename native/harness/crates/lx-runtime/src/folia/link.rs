//! The local server. Only programs of this user can find the port and the token, both are in a
//! private file. Requests from browsers are refused.
use super::*;
use crate::{secret, sync::wire::random};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LinkState {
    #[default]
    Off,
    Waiting,
    Connected,
    /// Another LX program on this computer is the one Folia talks to.
    Blocked,
}
const MAX_BODY: u64 = 4 * 1024 * 1024;
const MAX_CLIENTS: usize = 32;
const CHECK: Duration = Duration::from_secs(3);
const PING: Duration = Duration::from_secs(15);

struct Server {
    shared: Arc<Shared>,
    token: String,
    port: u16,
    stop: AtomicBool,
    owned: AtomicBool,
    clients: AtomicUsize,
}
pub struct Link {
    server: Arc<Server>,
    keeper: Option<std::thread::JoinHandle<()>>,
    file: PathBuf,
}

/// The file every version of Folia looks for.
fn location() -> Result<PathBuf> {
    let root = runtime_dir().or_else(crate::store::system_data).ok_or("找不到用户目录")?;
    Ok(root.join("lx-music-folia-link").join("connection.json"))
}
/// True when the connection file is ours afterwards.
fn claim(file: &std::path::Path, server: &Server) -> bool {
    if let Ok(raw) = std::fs::read(file) {
        if let Some((port, token, _)) = read_connection(&raw) {
            if port == server.port && token == server.token {
                return true;
            }
            let answer = call(port, &token, "GET", "/status", "X-LX-Client: native\r\n", None, Duration::from_secs(2));
            if answer.is_ok_and(|a| a.0 == 200) {
                return false;
            }
        }
    }
    let content = json!({
        "version": 1, "pid": std::process::id(), "port": server.port, "baseUrl": format!("http://127.0.0.1:{}", server.port),
        "token": server.token, "appVersion": env!("CARGO_PKG_VERSION"), "native": true,
    });
    secret::write_private(file, content.to_string().as_bytes()).is_ok()
}
impl Link {
    pub fn start(hub: &Hub) -> Result<Self> {
        let file = location()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let server = Arc::new(Server {
            shared: hub.shared.clone(),
            token: URL_SAFE_NO_PAD.encode(random::<32>()),
            port: listener.local_addr()?.port(),
            stop: AtomicBool::new(false),
            owned: AtomicBool::new(false),
            clients: AtomicUsize::new(0),
        });
        let me = server.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if me.stop.load(Ordering::Acquire) {
                    break;
                }
                let Ok(stream) = stream else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                if me.clients.fetch_add(1, Ordering::AcqRel) >= MAX_CLIENTS {
                    me.clients.fetch_sub(1, Ordering::AcqRel);
                    continue;
                }
                let me = me.clone();
                std::thread::spawn(move || {
                    let _ = me.serve(stream);
                    me.clients.fetch_sub(1, Ordering::AcqRel);
                });
            }
        });
        let (me, path) = (server.clone(), file.clone());
        let keeper = std::thread::spawn(move || {
            while !me.stop.load(Ordering::Acquire) {
                let owned = claim(&path, &me);
                if me.owned.swap(owned, Ordering::AcqRel) != owned {
                    pulse::wake();
                }
                std::thread::park_timeout(CHECK);
            }
        });
        Ok(Self { server, keeper: Some(keeper), file })
    }
    pub fn port(&self) -> u16 {
        self.server.port
    }
    pub fn state(&self) -> LinkState {
        if self.server.shared.board().client() {
            LinkState::Connected
        } else if self.server.owned.load(Ordering::Acquire) {
            LinkState::Waiting
        } else {
            LinkState::Blocked
        }
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        self.server.stop.store(true, Ordering::Release);
        self.server.shared.changed.notify_all();
        self.server.shared.board().client = None;
        if let Some(keeper) = self.keeper.take() {
            keeper.thread().unpark();
            let _ = keeper.join();
        }
        let ours = std::fs::read(&self.file).ok().and_then(|raw| read_connection(&raw)).is_some_and(|c| c.1 == self.server.token);
        if ours {
            let _ = std::fs::remove_file(&self.file);
        }
        // Lets the listening thread notice.
        let _ = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.server.port).into(), Duration::from_millis(200));
    }
}

fn answer(stream: &mut TcpStream, status: u16, body: &Value) -> Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        _ => "Internal Server Error",
    };
    let data = body.to_string();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        data.len()
    );
    stream.write_all(head.as_bytes())?;
    Ok(stream.write_all(data.as_bytes())?)
}
fn refuse(stream: &mut TcpStream, status: u16, code: &str, message: &str) -> Result<()> {
    answer(stream, status, &json!({ "ok": false, "error": { "code": code, "message": message } }))
}
fn status_of(code: &str) -> u16 {
    match code {
        "invalid-params" | "unknown-source" => 400,
        "unknown-op" => 404,
        "unavailable" => 503,
        "timeout" => 504,
        _ => 500,
    }
}
fn alive(stream: &TcpStream) -> bool {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1)));
    match stream.peek(&mut [0]) {
        Ok(n) => n > 0,
        Err(e) => matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut),
    }
}
impl Server {
    fn allows(&self, header: &str) -> bool {
        let given = header.strip_prefix("Bearer ").unwrap_or_default().as_bytes();
        let token = self.token.as_bytes();
        given.len() == token.len() && given.iter().zip(token).fold(0, |d, (a, b)| d | (a ^ b)) == 0
    }
    fn serve(&self, mut stream: TcpStream) -> Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let _ = stream.set_nodelay(true);
        let mut input = BufReader::new(stream.try_clone()?);
        let head = Head::read(&mut input)?;
        let here = ["127.0.0.1", "localhost"].iter().any(|h| head.get("host") == format!("{h}:{}", self.port));
        if head.has("origin") || !here {
            return refuse(&mut stream, 403, "forbidden", "Forbidden");
        }
        if !self.allows(head.get("authorization")) {
            return refuse(&mut stream, 401, "unauthorized", "Unauthorized");
        }
        // Playback commands of other LX programs do not mean that Folia follows playback.
        if head.get("x-lx-client") != "native" {
            let mut board = self.shared.board();
            let news = !board.client();
            board.client = Some(Instant::now());
            drop(board);
            if news {
                self.shared.changed.notify_all();
                pulse::wake();
            }
        }
        let mut words = head.first.split(' ');
        let (method, path) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
        match (method, path.split('?').next().unwrap_or_default()) {
            ("GET", "/status") => {
                let state = self.shared.board().state();
                answer(&mut stream, 200, &json!({ "ok": true, "data": state }))
            }
            ("GET", "/events") => {
                self.shared.board().streams += 1;
                let result = self.events(&mut stream);
                let mut board = self.shared.board();
                board.streams -= 1;
                board.client = None;
                drop(board);
                self.shared.changed.notify_all();
                pulse::wake();
                result
            }
            ("POST", "/rpc") => {
                let length = head.get("content-length").parse::<u64>().ok().filter(|n| *n <= MAX_BODY);
                let mut raw = Vec::new();
                if let Some(length) = length {
                    input.take(length).read_to_end(&mut raw)?;
                }
                let Ok(body) = serde_json::from_slice::<Value>(&raw) else {
                    return refuse(&mut stream, 400, "invalid-params", "Request body must be JSON");
                };
                let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    ops::handle(&self.shared, body["op"].as_str().unwrap_or_default(), &body["params"])
                }));
                match handled.unwrap_or_else(|_| fail("failed", "Internal error")) {
                    Ok(data) => answer(&mut stream, 200, &json!({ "ok": true, "data": data })),
                    Err(e) => refuse(&mut stream, status_of(e.code), e.code, &e.message),
                }
            }
            _ => refuse(&mut stream, 404, "not-found", "Not found"),
        }
    }
    /// Server-sent events until the other side leaves.
    fn events(&self, stream: &mut TcpStream) -> Result<()> {
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n")?;
        let revisions = |b: &Board| [b.lists, b.love, b.queue];
        let send = |stream: &mut TcpStream, name: &str, v: &Value| stream.write_all(format!("event: {name}\ndata: {v}\n\n").as_bytes());
        let (state, mut turn, mut listed) = {
            let b = self.shared.board();
            (b.state(), b.turn, revisions(&b))
        };
        send(stream, "state", &state)?;
        let mut quiet = Instant::now();
        let mut lists_due: Option<Instant> = None;
        loop {
            let limit = lists_due.map_or(Duration::from_secs(1), |t| t.saturating_duration_since(Instant::now()));
            let (now_turn, now_listed) = {
                let same = |b: &mut Board| b.turn == turn && (lists_due.is_some() || revisions(b) == listed) && !self.stop.load(Ordering::Acquire);
                let board = self.shared.board();
                let b = self.shared.changed.wait_timeout_while(board, limit, same).unwrap_or_else(|e| e.into_inner()).0;
                (b.turn, revisions(&b))
            };
            if self.stop.load(Ordering::Acquire) || !alive(stream) {
                return Ok(());
            }
            if now_turn != turn {
                // A new song changes several things in a row.
                std::thread::sleep(Duration::from_millis(40));
                let state = {
                    let b = self.shared.board();
                    turn = b.turn;
                    b.state()
                };
                send(stream, "state", &state)?;
                quiet = Instant::now();
            }
            if now_listed != listed && lists_due.is_none() {
                lists_due = Some(Instant::now() + Duration::from_millis(200));
            }
            if lists_due.is_some_and(|t| t <= Instant::now()) {
                lists_due = None;
                listed = revisions(&self.shared.board());
                send(stream, "lists", &json!({ "listsRev": listed[0], "loveRev": listed[1], "queueRev": listed[2] }))?;
                quiet = Instant::now();
            }
            if quiet.elapsed() >= PING {
                stream.write_all(b": ping\n\n")?;
                quiet = Instant::now();
            }
        }
    }
}
