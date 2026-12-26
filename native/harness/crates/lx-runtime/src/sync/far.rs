//! Sync between devices in different networks. One end of a pipe is the server of this module, the other a port that
//! only the own computer reaches, and between them the bytes travel sealed from device to device. So the server and the
//! client do not know about it, and everything that works in one network works here.
//!
//! Both sides find each other through a relay. They try to reach each other directly, and only what cannot travel
//! that way passes the relay, which sees nothing but sealed bytes. Nothing here runs until the user switches it on.
use super::wire::Address;
use super::{lock, Core};
use crate::{net::{decode, encode}, pulse, secret, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use iroh::endpoint::{presets, Connection, Endpoint, RecvStream, RelayMode, SendStream};
use iroh::{EndpointAddr, PublicKey, RelayUrl, SecretKey, Watcher};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, Semaphore};

const PROTOCOL: &[u8] = b"lx-music/sync/1";
const LINK: &str = "lxmusic://sync/join?";
/// Devices at the same time.
const MOST: usize = 16;

/// What the code to scan says: who, where, and the code that lets one device in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Invite {
    pub name: String,
    /// Of the server, so that another one at the same address is not taken for it.
    pub server: String,
    pub code: String,
    /// `address:port` in the own network.
    pub near: Vec<String>,
    /// For other networks: the key of the server and the relay it waits at. Empty when that is off.
    pub far: String,
    pub relay: String,
}
impl Invite {
    pub fn text(&self) -> String {
        let near = self.near.join(",");
        let all = [("s", &self.server), ("n", &self.name), ("c", &self.code), ("a", &near), ("i", &self.far), ("r", &self.relay)];
        let parts: Vec<_> = all.iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| format!("{k}={}", encode(v))).collect();
        LINK.to_owned() + &parts.join("&")
    }
    pub fn read(link: &str) -> Option<Self> {
        let link = link.trim();
        let mut all = Self::default();
        for (key, value) in link.strip_prefix(LINK)?.split('&').take(12).filter_map(|p| p.split_once('=')) {
            let value: String = decode(value).chars().filter(|c| !c.is_control()).take(300).collect();
            match key {
                "s" => all.server = value,
                "n" => all.name = value.chars().take(80).collect(),
                "c" => all.code = value,
                "a" => all.near = value.split(',').filter(|a| a.parse::<SocketAddr>().is_ok()).take(4).map(Into::into).collect(),
                "i" => all.far = value,
                "r" => all.relay = value,
                _ => {}
            }
        }
        (!all.server.is_empty() && !(all.near.is_empty() && all.far.is_empty())).then_some(all)
    }
    /// The address in the own network that answers as this server.
    pub(super) fn nearby(&self) -> Option<Address> {
        let (found, all) = mpsc::channel();
        for near in self.near.clone() {
            let (found, server) = (found.clone(), self.server.clone());
            std::thread::spawn(move || {
                let _ = near.parse().ok().filter(|a| std::net::TcpStream::connect_timeout(a, Duration::from_millis(1500)).is_ok())?;
                let address = Address::parse(&format!("http://{near}")).ok()?;
                let id = address.get("/id", &[]).ok()?.1;
                (id.strip_prefix(super::wire::ID_PREFIX) == Some(&server)).then(|| found.send(address))
            });
        }
        drop(found);
        all.recv().ok()
    }
}

/// A relay of the user, or those of the makers of iroh.
fn relays(own: &str) -> Result<RelayMode> {
    if own.is_empty() {
        return Ok(RelayMode::Default);
    }
    Ok(RelayMode::custom([relay(own)?]))
}
pub(super) fn relay(url: &str) -> Result<RelayUrl> {
    let url = url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("中转服务器的地址以 https:// 开头".into());
    }
    url.parse().map_err(|_| "中转服务器的地址无效".into())
}
fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread().enable_all().build()?)
}
async fn pipe(near: TcpStream, out: SendStream, back: RecvStream) {
    let _ = near.set_nodelay(true);
    let (mut near, mut far) = (near, tokio::io::join(back, out));
    let _ = tokio::io::copy_bidirectional(&mut near, &mut far).await;
}
fn local(port: u16) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, port).into()
}

/// The key that others know this device by. Made once.
fn own_key(core: &Core) -> Result<SecretKey> {
    let kept = secret::open(&lock(&core.config).far_key);
    if let Some(key) = STANDARD.decode(kept).ok().and_then(|k| <[u8; 32]>::try_from(k).ok()) {
        return Ok(SecretKey::from_bytes(&key));
    }
    let key = SecretKey::generate();
    let sealed = secret::seal(&STANDARD.encode(key.to_bytes()))?;
    core.configure(|c| c.far_key = sealed);
    Ok(key)
}

/// Lets devices from other networks in until `end`. What it says goes to the status.
pub(super) fn serve(core: &Arc<Core>, stop: &AtomicBool, end: &Notify, port: u16) {
    let show = |far: &str, id: &str, relay: &str| {
        let mut status = lock(&core.status);
        if !stop.load(Ordering::Acquire) && !end_was(core, end) && (&*status.far, &*status.relay) != (far, relay) {
            (status.far, status.far_id, status.relay) = (far.into(), id.into(), relay.into());
            drop(status);
            pulse::wake();
        }
    };
    show("starting", "", "");
    let own = lock(&core.config).relay.clone();
    let work = async {
        let end_point = Endpoint::builder(presets::N0).relay_mode(relays(&own)?).secret_key(own_key(core)?).alpns(vec![PROTOCOL.to_vec()]);
        let point = end_point.bind().await.map_err(|e| format!("无法连接其他网络：{e}"))?;
        let id = point.id().to_string();
        let room = Arc::new(Semaphore::new(MOST));
        // Slow while it works, it only looks whether the relay changed.
        let mut look = tokio::time::interval(Duration::from_secs(3));
        let mut tries = 0u32;
        loop {
            tokio::select! {
                () = end.notified() => break,
                _ = look.tick() => {
                    let relay = point.home_relay_status().get().into_iter().find(|r| r.is_connected()).map(|r| r.url().to_string());
                    match relay {
                        Some(relay) => { tries = 0; show("on", &id, &relay) }
                        None if tries < 4 => tries += 1,
                        None => show("offline", "", ""),
                    }
                }
                came = point.accept() => {
                    let Some(came) = came else { break };
                    let Ok(place) = room.clone().try_acquire_owned() else { came.refuse(); continue };
                    tokio::spawn(async move {
                        let _place = place;
                        let Ok(Ok(peer)) = tokio::time::timeout(Duration::from_secs(20), async { came.accept().map_err(|_| ())?.await.map_err(|_| ()) }).await else { return };
                        while let Ok((out, back)) = peer.accept_bi().await {
                            tokio::spawn(async move {
                                if let Ok(near) = TcpStream::connect(local(port)).await {
                                    pipe(near, out, back).await;
                                }
                            });
                        }
                    });
                }
            }
        }
        point.close().await;
        Ok(())
    };
    let done: Result<()> = runtime().and_then(|r| r.block_on(work));
    if let Err(e) = done {
        show(&e.to_string(), "", "");
    }
}
/// Another one has taken its place.
fn end_was(core: &Core, end: &Notify) -> bool {
    lock(&core.far).as_ref().is_none_or(|now| !std::ptr::eq(&**now, end))
}

/// The port, or why there is none.
type Told = std::result::Result<u16, String>;
/// The way to a server in another network, as a port of this computer.
pub(super) struct Tunnel {
    pub port: u16,
    end: Arc<Notify>,
    alive: Arc<AtomicBool>,
    /// 0 unknown, 1 direct, 2 over the relay.
    way: Arc<AtomicU8>,
}
impl Tunnel {
    pub fn open(invite: &Invite, own_relay: &str) -> Result<Self> {
        let id: PublicKey = invite.far.parse().map_err(|_| "二维码里的设备编号无效")?;
        let mut to = EndpointAddr::new(id);
        if !invite.relay.is_empty() {
            to = to.with_relay_url(relay(&invite.relay)?);
        }
        // A relay of the other user is the only one both know.
        let public = invite.relay.is_empty() || invite.relay.contains(".iroh.link");
        let mode = relays(if public { own_relay } else { &invite.relay })?;
        let (end, alive, way) = (Arc::new(Notify::new()), Arc::new(AtomicBool::new(true)), Arc::new(AtomicU8::new(0)));
        let (tell, told) = mpsc::channel::<Told>();
        {
            let (end, alive, way) = (end.clone(), alive.clone(), way.clone());
            std::thread::Builder::new().name("lx-far".into()).spawn(move || {
                let work = async {
                    let point = Endpoint::builder(presets::N0).relay_mode(mode).bind().await.map_err(|e| e.to_string())?;
                    let peer = tokio::select! {
                        () = end.notified() => return Ok(()),
                        r = tokio::time::timeout(Duration::from_secs(25), point.connect(to, PROTOCOL)) => r.map_err(|_| "对方没有响应".to_owned()).and_then(|r| r.map_err(|e| e.to_string())),
                    };
                    let done = match peer {
                        Ok(peer) => carry(&peer, &end, &way, &tell).await,
                        Err(e) => Err(e),
                    };
                    point.close().await;
                    done
                };
                let done = runtime().map_err(|e| e.to_string()).and_then(|r| r.block_on(work));
                alive.store(false, Ordering::Release);
                if let Err(e) = done {
                    let _ = tell.send(Err(e));
                }
            })?;
        }
        let port = told.recv().map_err(|_| "连接已取消")??;
        Ok(Self { port, end, alive, way })
    }
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }
    pub fn way(&self) -> Arc<AtomicU8> {
        self.way.clone()
    }
}
impl Drop for Tunnel {
    fn drop(&mut self) {
        self.end.notify_one();
    }
}
async fn carry(peer: &Connection, end: &Notify, way: &AtomicU8, tell: &mpsc::Sender<Told>) -> std::result::Result<(), String> {
    let listener = TcpListener::bind(local(0)).await.map_err(|e| e.to_string())?;
    let _ = tell.send(Ok(listener.local_addr().map_err(|e| e.to_string())?.port()));
    let mut look = tokio::time::interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            () = end.notified() => break,
            _ = peer.closed() => break,
            _ = look.tick() => {
                let now = peer.paths().iter().find(|p| p.is_selected()).map_or(0, |p| if p.is_relay() { 2 } else { 1 });
                if way.swap(now, Ordering::AcqRel) != now {
                    pulse::wake();
                }
            }
            came = listener.accept() => {
                let Ok((near, _)) = came else { continue };
                let peer = peer.clone();
                tokio::spawn(async move {
                    if let Ok((out, back)) = peer.open_bi().await {
                        pipe(near, out, back).await;
                    }
                });
            }
        }
    }
    peer.close(0u32.into(), b"");
    Ok(())
}

#[test]
fn invites_survive_the_way() {
    let all = Invite { name: "书房 & 电脑".into(), server: "a+b/c==".into(), code: "123456".into(), near: vec!["192.168.1.10:23332".into(), "10.0.0.2:23332".into()], far: "k".repeat(64), relay: "https://relay.example/".into() };
    assert_eq!(Invite::read(&all.text()), Some(all.clone()));
    assert_eq!(Invite::read(&format!(" {}\n", all.text())), Some(all.clone()));
    let near = Invite { far: String::new(), relay: String::new(), ..all.clone() };
    assert_eq!(Invite::read(&near.text()), Some(near));
    for bad in ["", "http://a", LINK, "lxmusic://sync/join?s=x", "lxmusic://sync/join?a=1.2.3.4:5", "lxmusic://sync/join?s=x&a=evil.example:80"] {
        assert_eq!(Invite::read(bad), None, "{bad}");
    }
    assert!(relay("ftp://x").is_err() && relays("nothing").is_err() && relays("").is_ok());
}
