//! The serving side: a small HTTP server for the handshake that turns into web sockets.
use super::data::now_ms;
use super::session::Session;
use super::wire::{self, Head, Peer, Plain};
use super::{lock, Core, Device};
use crate::{secret, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;
use std::collections::HashMap;
use std::io::Write;
use std::net::{IpAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

const MAX_FAILURES: u32 = 10;
const MAX_CONNECTIONS: usize = 64;

/// Addresses other devices can reach, the most likely one first.
fn addresses() -> Vec<String> {
    let mut all = Vec::new();
    // Connecting a datagram socket sends nothing; it only selects the interface.
    if let Ok(socket) = UdpSocket::bind("0.0.0.0:0") {
        if socket.connect("10.254.254.254:9").is_ok() {
            all.extend(socket.local_addr().map(|a| a.ip()));
        }
    }
    all.extend((super::copying::system_name().unwrap_or_default(), 0).to_socket_addrs().into_iter().flatten().map(|a| a.ip()));
    let mut out = Vec::new();
    for ip in all {
        if let IpAddr::V4(v4) = ip {
            if !v4.is_loopback() && !v4.is_unspecified() && !v4.is_link_local() && !out.contains(&v4.to_string()) {
                out.push(v4.to_string());
            }
        }
    }
    out
}

struct Guard {
    /// Wrong codes, since the user last asked for a new one. Devices from other networks all have the address of
    /// this computer, so those that are known already are never kept out for what others did.
    failures: Mutex<(u64, HashMap<IpAddr, u32>)>,
    open: AtomicUsize,
}

pub(super) fn run(core: &Arc<Core>, stop: &Arc<AtomicBool>, port: u16) {
    core.configure(|c| {
        if c.server_id.is_empty() {
            c.server_id = STANDARD.encode(wire::random::<16>());
        }
    });
    let listener = match listen(port) {
        Ok(l) => l,
        Err(e) => return core.message(&format!("无法使用端口 {port}：{e}")),
    };
    {
        let mut status = lock(&core.status);
        if stop.load(Ordering::Acquire) {
            return;
        }
        status.running = true;
        status.message.clear();
        status.addresses = addresses();
        status.code = wire::new_code();
    }
    let guard = Arc::new(Guard { failures: Mutex::default(), open: AtomicUsize::new(0) });
    for stream in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            return;
        }
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        if guard.open.load(Ordering::Acquire) >= MAX_CONNECTIONS {
            continue;
        }
        guard.open.fetch_add(1, Ordering::AcqRel);
        let (core, stop, guard) = (core.clone(), stop.clone(), guard.clone());
        std::thread::spawn(move || {
            let _ = answer(&core, &stop, &guard, stream);
            guard.open.fetch_sub(1, Ordering::AcqRel);
        });
    }
}
/// Retried shortly, because the port stays busy for a moment after a restart.
fn listen(port: u16) -> std::io::Result<TcpListener> {
    let mut result = TcpListener::bind(("0.0.0.0", port));
    for _ in 0..10 {
        if result.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        result = TcpListener::bind(("0.0.0.0", port));
    }
    result
}

fn answer(core: &Arc<Core>, stop: &AtomicBool, guard: &Guard, mut stream: TcpStream) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(20)))?;
    stream.set_nodelay(true)?;
    let ip = stream.peer_addr()?.ip();
    let head = Head::read(&mut stream)?;
    let target = head.first.split(' ').nth(1).unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let failures = || {
        let mut all = lock(&guard.failures);
        let now = core.codes_asked.load(Ordering::Acquire);
        if all.0 != now {
            *all = (now, HashMap::new());
        }
        all
    };

    if head.get("upgrade").eq_ignore_ascii_case("websocket") {
        let query: HashMap<&str, String> = query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (k, wire::unescape(v))).collect();
        let id = query.get("i").cloned().unwrap_or_default();
        let Some(device) = device(core, &id).filter(|d| query.get("t").and_then(|t| wire::decrypt(t, &secret::open(&d.key)).ok()).as_deref() == Some(wire::CONNECT)) else {
            write!(stream, "HTTP/1.1 401 Unauthorized\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")?;
            return Ok(());
        };
        let accept = wire::accept(head.get("sec-websocket-key"));
        write!(stream, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n")?;
        serve(core, stop, id, device, stream)
    } else {
        let (status, text) = match path.rsplit('/').next().unwrap_or_default() {
            "hello" => ("200 OK", wire::HELLO.to_owned()),
            "id" => ("200 OK", format!("{}{}", wire::ID_PREFIX, lock(&core.config).server_id)),
            "ah" if head.get("i").is_empty() && failures().1.get(&ip).is_some_and(|n| *n >= MAX_FAILURES) => ("403 Forbidden", wire::BLOCKED.into()),
            "ah" => {
                let (id, sealed) = (head.get("i"), head.get("m"));
                let reply = if id.is_empty() { by_code(core, sealed) } else { by_key(core, id, sealed) };
                match reply {
                    Some(text) => ("200 OK", text),
                    None => {
                        if id.is_empty() {
                            *failures().1.entry(ip).or_default() += 1;
                        }
                        ("401 Unauthorized", wire::AUTH_FAILED.into())
                    }
                }
            }
            _ => ("401 Unauthorized", "Forbidden".into()),
        };
        write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len())?;
        Ok(())
    }
}
fn device(core: &Core, id: &str) -> Option<Device> {
    lock(&core.config).devices.get(id).cloned()
}
fn by_code(core: &Core, sealed: &str) -> Option<String> {
    let code = lock(&core.status).code.clone();
    if code.is_empty() {
        return None;
    }
    let text = wire::decrypt(sealed, &wire::code_key(&code)).ok()?;
    let mut lines = text.strip_prefix(wire::AUTH)?.split('\n').skip(1);
    let public = lines.next()?;
    let name = lines.next().filter(|n| !n.is_empty()).unwrap_or("未知设备");
    let mobile = lines.next() == Some("lx_music_mobile");
    let (id, key) = (STANDARD.encode(wire::random::<16>()), STANDARD.encode(wire::random::<16>()));
    let reply = json!({ "clientId": id, "key": key, "serverName": core.name() });
    let reply = wire::seal_for(public, reply.to_string().as_bytes()).ok()?;
    let device = Device { name: name.chars().take(80).collect(), mobile, kind: String::new(), key: secret::seal(&key).ok()?, last: now_ms() };
    core.configure(|c| c.devices.insert(id, device));
    // A code lets one device in.
    lock(&core.status).code = wire::new_code();
    Some(reply)
}
fn by_key(core: &Core, id: &str, sealed: &str) -> Option<String> {
    let known = device(core, id)?;
    let key = secret::open(&known.key);
    let text = wire::decrypt(sealed, &key).ok()?;
    let name = text.strip_prefix(wire::AUTH)?;
    if !name.is_empty() && name != known.name {
        core.configure(|c| {
            if let Some(d) = c.devices.get_mut(id) {
                d.name = name.chars().take(80).collect();
            }
        });
    }
    wire::encrypt(wire::HELLO, &key).ok()
}

fn serve(core: &Arc<Core>, stop: &AtomicBool, id: String, device: Device, stream: TcpStream) -> Result<()> {
    core.configure(|c| {
        if let Some(d) = c.devices.get_mut(&id) {
            d.last = now_ms();
        }
    });
    let peer = Peer::new(Box::new(Plain::new(stream, false)?));
    let session = Session::new(id, device.name, device.mobile, secret::open(&device.key), peer.clone());
    for old in lock(&core.sessions).iter().filter(|s| s.id == session.id) {
        old.peer.close(wire::NORMAL);
    }
    core.enter(&session);
    if stop.load(Ordering::Acquire) {
        peer.close(wire::NORMAL);
    }
    let (tasks, work) = mpsc::channel();
    let worker = {
        let (core, session) = (core.clone(), session.clone());
        std::thread::spawn(move || session.lead(&core, &work))
    };
    peer.run(|id, name, args| session.answer_client(core, &tasks, id, name, args));
    let _ = worker.join();
    core.leave(&session);
    Ok(())
}
