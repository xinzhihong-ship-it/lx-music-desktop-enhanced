//! The connecting side: handshake with a code or the stored key, then reconnect until told to stop.
use super::session::Session;
use super::wire::{self, Address, Peer};
use super::far::{Invite, Tunnel};
use super::{lock, Core, Known, Way};
use crate::{net::encode, secret, Result};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

enum Failure {
    /// Trying again cannot help.
    Final(String),
    /// The server wants a connection code.
    Code(String),
    Retry(String),
}

pub(super) fn run(core: &Arc<Core>, stop: &AtomicBool, host: &str, mut code: Option<String>) {
    // A stopped run must not touch the status of the next one.
    let show = |change: &dyn Fn(&mut super::Status)| {
        let mut status = lock(&core.status);
        if !stop.load(Ordering::Acquire) {
            change(&mut status);
        }
    };
    show(&|s| s.message = "正在连接…".into());
    let mut failures = 0u64;
    let mut tunnel = None;
    while !stop.load(Ordering::Acquire) {
        let text = match once(core, stop, host, &mut tunnel, &mut code, &mut failures) {
            Ok(wire::NORMAL) => return show(&|s| *s = super::Status { message: "同步服务已结束连接".into(), ..Default::default() }),
            Ok(wire::FAILED) => {
                return show(&|s| {
                    let kept = if s.message.is_empty() { "同步服务中断了同步".into() } else { s.message.clone() };
                    *s = super::Status { message: kept, ..Default::default() };
                })
            }
            Ok(_) => "连接已断开，正在重新连接…".into(),
            Err(Failure::Final(e)) => return show(&|s| s.message = e.clone()),
            Err(Failure::Code(e)) => {
                return show(&|s| {
                    s.needs_code = true;
                    s.message = e.clone();
                })
            }
            Err(Failure::Retry(e)) => format!("{e}，稍后自动重试"),
        };
        show(&|s| {
            s.running = false;
            s.message = text.clone();
        });
        failures += 1;
        for _ in 0..(2 + failures / 2 * 3).min(30) * 5 {
            if stop.load(Ordering::Acquire) {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn login(core: &Core, address: &Address, code: &mut Option<String>) -> std::result::Result<(String, Known), Failure> {
    let retry = |e: Box<dyn std::error::Error>| Failure::Retry(e.to_string());
    let get = |path: &str, headers: &[(&str, &str)]| address.get(path, headers);
    if get("/hello", &[]).map_err(retry)?.1 != wire::HELLO {
        return Err(Failure::Final("该地址不是 LX Music 同步服务，或双方版本不兼容".into()));
    }
    let id = get("/id", &[]).map_err(retry)?.1;
    let id = id.strip_prefix(wire::ID_PREFIX).ok_or_else(|| Failure::Final("无法读取同步服务的标识".into()))?.to_owned();
    let refused = |text: &str| match text {
        wire::BLOCKED => Failure::Final("多次验证失败，本机已被拒绝。请在服务端换一个连接码".into()),
        _ => Failure::Code("连接码或密码不对，也可能已经用过或过期。请核对后再输入，或者重新扫码".into()),
    };
    let name = core.name();
    let Some(typed) = code.as_deref() else {
        let known = lock(&core.config).servers.get(&id).cloned().ok_or_else(|| Failure::Code("请输入服务端显示的连接码".into()))?;
        let key = secret::open(&known.key);
        let sealed = wire::encrypt(&format!("{}{name}", wire::AUTH), &key).map_err(|_| refused(""))?;
        let (status, text) = get("/ah", &[("i", &known.client_id), ("m", &sealed)]).map_err(retry)?;
        return if status == 200 && wire::decrypt(&text, &key).is_ok_and(|t| t == wire::HELLO) { Ok((id, known)) } else { Err(refused(&text)) };
    };
    let pair = wire::Pair::new().map_err(retry)?;
    let hello = format!("{}\n{}\n{name}\nlx_music_desktop", wire::AUTH, pair.public().map_err(retry)?);
    let sealed = wire::encrypt(&hello, &wire::code_key(typed)).map_err(retry)?;
    let (status, text) = get("/ah", &[("m", &sealed)]).map_err(retry)?;
    let info = Some(text.as_str()).filter(|_| status == 200).and_then(|t| pair.open(t).ok()).and_then(|t| serde_json::from_slice::<Value>(&t).ok());
    let info = info.ok_or_else(|| refused(&text))?;
    let field = |k: &str| info[k].as_str().unwrap_or_default();
    let known = Known { client_id: field("clientId").into(), key: secret::seal(field("key")).map_err(retry)?, name: field("serverName").into(), kind: String::new() };
    core.configure(|c| c.servers.insert(id.clone(), known.clone()));
    // Used up; from now on the key is enough.
    *code = None;
    Ok((id, known))
}

/// Where the server is now: at its address, in this network, or else through a tunnel.
fn find(core: &Core, host: &str, tunnel: &mut Option<Tunnel>) -> std::result::Result<(Address, Way), Failure> {
    let parse = |host: &str| Address::parse(host).map_err(|e| Failure::Final(e.to_string()));
    let Some(invite) = Invite::read(host) else { return Ok((parse(host)?, Way::Near)) };
    if let Some(address) = invite.nearby() {
        *tunnel = None;
        return Ok((address, Way::Near));
    }
    if invite.far.is_empty() {
        return Err(Failure::Retry(format!("在当前网络里找不到「{}」。要在不同网络之间同步，请在那台设备上打开「不同网络也能连接」，再扫一次", invite.name)));
    }
    let open = match tunnel.take().filter(Tunnel::alive) {
        Some(open) => open,
        None => {
            let relay = lock(&core.config).relay.clone();
            Tunnel::open(&invite, &relay).map_err(|e| Failure::Retry(format!("连不上「{}」：{e}", invite.name)))?
        }
    };
    let found = (parse(&format!("http://127.0.0.1:{}", open.port))?, Way::Far(open.way()));
    *tunnel = Some(open);
    Ok(found)
}

fn once(core: &Arc<Core>, stop: &AtomicBool, host: &str, tunnel: &mut Option<Tunnel>, code: &mut Option<String>, failures: &mut u64) -> std::result::Result<u16, Failure> {
    let retry = |e: Box<dyn std::error::Error>| Failure::Retry(e.to_string());
    let (address, way) = find(core, host, tunnel)?;
    let (server, known) = login(core, &address, code)?;
    let token = || -> Result<String> { wire::encrypt(wire::CONNECT, &secret::open(&known.key)) };
    let path = format!("/socket?i={}&t={}", encode(&known.client_id), encode(&token().map_err(retry)?));
    let peer = Peer::new(address.connect(&path).map_err(retry)?);
    let session = Session::new(format!("server:{server}"), known.name.clone(), false, secret::open(&known.key), peer.clone());
    core.enter(&session);
    {
        let mut status = lock(&core.status);
        if stop.load(Ordering::Acquire) {
            peer.close(wire::NORMAL);
        } else {
            status.running = true;
            status.way = way;
            status.needs_code = false;
            status.server = known.name.clone();
            status.message = super::SYNCING.into();
        }
    }
    let (_tasks, work) = mpsc::channel();
    let worker = {
        let (core, session) = (core.clone(), session.clone());
        std::thread::spawn(move || session.follow_server(&core, &work))
    };
    let closed = peer.run(|id, name, args| session.answer_server(core, id, name, args));
    let _ = worker.join();
    core.leave(&session);
    if session.ready.load(Ordering::Acquire) {
        *failures = 0;
    }
    Ok(closed)
}
