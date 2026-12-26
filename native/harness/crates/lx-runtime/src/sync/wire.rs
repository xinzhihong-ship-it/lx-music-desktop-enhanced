//! Transport of the sync protocol: its ciphers, plain HTTP, web sockets and remote calls.
use crate::{catalog::{md5_hex, sha1_bytes}, net, Result};
use aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use rsa::pkcs8::{DecodePublicKey, EncodePublicKey};
use rsa::rand_core::{OsRng, RngCore};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const HELLO: &str = "Hello~::^-^::~v4~";
pub const ID_PREFIX: &str = "OjppZDo6";
pub const AUTH: &str = "lx-music auth::";
pub const AUTH_FAILED: &str = "Auth failed";
pub const BLOCKED: &str = "Blocked IP";
pub const CONNECT: &str = "lx-music connect";
pub const NORMAL: u16 = 1000;
/// This connection ends, the service goes on: the other side connects again.
pub const AWAY: u16 = 1001;
pub const FAILED: u16 = 4100;
const MAX_MESSAGE: usize = 64 * 1024 * 1024;
const MAX_HEAD: usize = 64 * 1024;

pub fn random<const N: usize>() -> [u8; N] {
    let mut out = [0; N];
    OsRng.fill_bytes(&mut out);
    out
}
/// Six digits, as the original shows them.
pub fn new_code() -> String {
    format!("{:06}", u64::from_le_bytes(random()) % 1_000_000)
}
pub fn code_key(code: &str) -> String {
    STANDARD.encode(&md5_hex(code.as_bytes())[..16])
}

fn cipher(key: &str) -> Result<aes::Aes128> {
    let key = STANDARD.decode(key)?;
    aes::Aes128::new_from_slice(&key).map_err(|_| "无效的同步密钥".into())
}
pub fn encrypt(text: &str, key: &str) -> Result<String> {
    let cipher = cipher(key)?;
    let mut data = text.as_bytes().to_vec();
    let pad = 16 - data.len() % 16;
    data.resize(data.len() + pad, pad as u8);
    data.chunks_exact_mut(16).for_each(|b| cipher.encrypt_block(GenericArray::from_mut_slice(b)));
    Ok(STANDARD.encode(data))
}
pub fn decrypt(text: &str, key: &str) -> Result<String> {
    let cipher = cipher(key)?;
    let mut data = STANDARD.decode(text)?;
    if data.is_empty() || data.len() % 16 != 0 {
        return Err("无效的同步数据".into());
    }
    data.chunks_exact_mut(16).for_each(|b| cipher.decrypt_block(GenericArray::from_mut_slice(b)));
    let pad = usize::from(data[data.len() - 1]);
    if pad == 0 || pad > 16 || data[data.len() - pad..].iter().any(|b| usize::from(*b) != pad) {
        return Err("无效的同步数据".into());
    }
    data.truncate(data.len() - pad);
    Ok(String::from_utf8(data)?)
}

/// One-time key pair of a device that connects with a code.
pub struct Pair(rsa::RsaPrivateKey);
impl Pair {
    pub fn new() -> Result<Self> {
        Ok(Self(rsa::RsaPrivateKey::new(&mut OsRng, 2048)?))
    }
    pub fn public(&self) -> Result<String> {
        Ok(STANDARD.encode(self.0.to_public_key().to_public_key_der()?.as_bytes()))
    }
    pub fn open(&self, text: &str) -> Result<Vec<u8>> {
        Ok(self.0.decrypt(rsa::Oaep::new::<sha1::Sha1>(), &STANDARD.decode(text)?)?)
    }
}
pub fn seal_for(public: &str, data: &[u8]) -> Result<String> {
    let key = rsa::RsaPublicKey::from_public_key_der(&STANDARD.decode(public)?)?;
    Ok(STANDARD.encode(key.encrypt(&mut OsRng, rsa::Oaep::new::<sha1::Sha1>(), data)?))
}

fn pack(text: String) -> Result<String> {
    if text.len() <= 1024 {
        return Ok(text);
    }
    let mut out = GzEncoder::new(Vec::new(), Compression::fast());
    out.write_all(text.as_bytes())?;
    Ok(format!("cg_{}", STANDARD.encode(out.finish()?)))
}
fn unpack(text: String) -> Result<String> {
    let Some(data) = text.strip_prefix("cg_") else { return Ok(text) };
    let mut out = String::new();
    GzDecoder::new(&STANDARD.decode(data)?[..]).take(MAX_MESSAGE as u64 + 1).read_to_string(&mut out)?;
    if out.len() > MAX_MESSAGE {
        return Err("同步数据过大".into());
    }
    Ok(out)
}

/// First line and headers of a request or an answer; names are lower case.
pub struct Head {
    pub first: String,
    headers: HashMap<String, String>,
}
impl Head {
    pub fn read(input: &mut impl Read) -> Result<Self> {
        let mut raw = Vec::new();
        let mut byte = [0];
        while !raw.ends_with(b"\r\n\r\n") {
            if raw.len() >= MAX_HEAD || input.read(&mut byte)? == 0 {
                return Err("连接被中断".into());
            }
            raw.push(byte[0]);
        }
        let text = String::from_utf8_lossy(&raw);
        let mut lines = text.lines();
        let first = lines.next().unwrap_or_default().to_owned();
        let headers = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()));
        Ok(Self { first, headers: headers.collect() })
    }
    pub fn has(&self, name: &str) -> bool {
        self.headers.contains_key(name)
    }
    pub fn get(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
}
pub fn unescape(text: &str) -> String {
    let raw = text.as_bytes();
    let digit = |i: usize| raw.get(i).and_then(|b| char::from(*b).to_digit(16));
    let (mut out, mut i) = (Vec::with_capacity(raw.len()), 0);
    while i < raw.len() {
        match (raw[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Address of a sync server as typed by the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Address {
    pub secure: bool,
    /// Host, port and an optional path without a slash at the end.
    pub rest: String,
}
impl Address {
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim().trim_end_matches('/');
        let (secure, rest) = match text.split_once("://") {
            Some(("http", rest)) => (false, rest),
            Some(("https", rest)) => (true, rest),
            None => (false, text),
            _ => return Err("地址应以 http:// 或 https:// 开头".into()),
        };
        let address = Self { secure, rest: rest.into() };
        if rest.contains(['?', '#', '@', ' ']) || net::address_with_http(&address.url(""), true).is_err() {
            return Err("请输入正确的同步服务地址，例如 http://192.168.1.10:23332".into());
        }
        Ok(address)
    }
    pub fn url(&self, path: &str) -> String {
        format!("{}://{}{path}", if self.secure { "https" } else { "http" }, self.rest)
    }
    fn dial(&self, path: &str) -> Result<(TcpStream, String, String)> {
        let url = self.url(path);
        let (host, port, target, _) = net::address_with_http(&url, true)?;
        let mut error = "找不到同步服务的地址".into();
        for address in (host, port).to_socket_addrs().map_err(|_| "找不到同步服务的地址")? {
            match TcpStream::connect_timeout(&address, Duration::from_secs(6)) {
                Ok(stream) => {
                    stream.set_read_timeout(Some(Duration::from_secs(12)))?;
                    stream.set_write_timeout(Some(Duration::from_secs(20)))?;
                    stream.set_nodelay(true)?;
                    return Ok((stream, format!("{host}:{port}"), target));
                }
                Err(e) => error = format!("无法连接同步服务：{e}"),
            }
        }
        Err(error.into())
    }
    /// Status and text of a small answer.
    pub fn get(&self, path: &str, headers: &[(&str, &str)]) -> Result<(u16, String)> {
        let lines: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
        if self.secure {
            let reply = net::exchange(&self.url(path), "GET", &lines, &[], MAX_HEAD)?;
            return Ok((reply.status, String::from_utf8_lossy(&reply.body).into_owned()));
        }
        let (mut stream, host, target) = self.dial(path)?;
        write!(stream, "GET {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{lines}\r\n")?;
        let mut input = BufReader::new(stream);
        let head = Head::read(&mut input)?;
        let status = head.first.split(' ').nth(1).and_then(|s| s.parse().ok()).ok_or("同步服务的响应无效")?;
        let mut body = Vec::new();
        if let Ok(length) = head.get("content-length").parse::<u64>() {
            input.take(length.min(MAX_HEAD as u64)).read_to_end(&mut body)?;
        } else {
            input.take(MAX_HEAD as u64).read_to_end(&mut body)?;
            if head.get("transfer-encoding").eq_ignore_ascii_case("chunked") {
                body = unchunk(&body).ok_or("同步服务的响应无效")?;
            }
        }
        Ok((status, String::from_utf8_lossy(&body).into_owned()))
    }
    pub fn connect(&self, path: &str) -> Result<Box<dyn Link>> {
        if self.secure {
            return Ok(Box::new(Secure(net::Socket::connect(&self.url(path), "", false)?)));
        }
        let (mut stream, host, target) = self.dial(path)?;
        let key = STANDARD.encode(random::<16>());
        write!(stream, "GET {target} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n")?;
        let link = Plain::new(stream, true)?;
        let head = Head::read(&mut *link.input.lock().unwrap())?;
        if head.first.split(' ').nth(1) != Some("101") || head.get("sec-websocket-accept") != accept(&key) {
            return Err("同步服务拒绝了连接".into());
        }
        Ok(Box::new(link))
    }
}
pub fn unchunk(mut d: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let end = d.windows(2).position(|w| w == b"\r\n")?;
        let size = usize::from_str_radix(std::str::from_utf8(&d[..end]).ok()?.split(';').next()?.trim(), 16).ok()?;
        if size == 0 {
            return Some(out);
        }
        out.extend(d.get(end + 2..end + 2 + size)?);
        d = d.get(end + 4 + size..)?;
    }
}
pub fn accept(key: &str) -> String {
    STANDARD.encode(sha1_bytes(format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes()))
}

/// A web socket. One thread receives while others send.
pub trait Link: Send + Sync {
    fn send(&self, text: &str) -> Result<()>;
    /// The next text, or the code the other side closed with.
    fn receive(&self) -> Result<std::result::Result<String, u16>>;
    fn ping(&self) -> Result<()>;
    fn close(&self, code: u16);
}

struct Secure(net::Socket);
impl Link for Secure {
    fn send(&self, text: &str) -> Result<()> {
        self.0.send(text.as_bytes(), true)
    }
    fn receive(&self) -> Result<std::result::Result<String, u16>> {
        Ok(match self.0.receive(MAX_MESSAGE)? {
            Some(data) => Ok(String::from_utf8(data)?),
            None => Err(self.0.close_code()),
        })
    }
    fn ping(&self) -> Result<()> {
        self.0.ping()
    }
    fn close(&self, _: u16) {
        self.0.close();
    }
}

pub struct Plain {
    input: Mutex<BufReader<TcpStream>>,
    output: Mutex<TcpStream>,
    raw: TcpStream,
    /// Clients mask what they send.
    client: bool,
    closed: AtomicBool,
}
impl Plain {
    /// The other side pings every 30 seconds, so a minute of silence means that it is gone.
    pub fn new(stream: TcpStream, client: bool) -> Result<Self> {
        stream.set_read_timeout(Some(Duration::from_secs(70)))?;
        stream.set_write_timeout(Some(Duration::from_secs(20)))?;
        Ok(Self { input: Mutex::new(BufReader::new(stream.try_clone()?)), output: Mutex::new(stream.try_clone()?), raw: stream, client, closed: AtomicBool::new(false) })
    }
    fn frame(&self, kind: u8, data: &[u8]) -> Result<()> {
        let mut out = Vec::with_capacity(data.len() + 14);
        out.push(0x80 | kind);
        let flag = if self.client { 0x80 } else { 0 };
        match data.len() {
            n @ 0..=125 => out.push(flag | n as u8),
            n @ 126..=65535 => {
                out.push(flag | 126);
                out.extend((n as u16).to_be_bytes());
            }
            n => {
                out.push(flag | 127);
                out.extend((n as u64).to_be_bytes());
            }
        }
        if self.client {
            let mask: [u8; 4] = random();
            out.extend(mask);
            out.extend(data.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
        } else {
            out.extend(data);
        }
        self.output.lock().unwrap_or_else(|e| e.into_inner()).write_all(&out)?;
        Ok(())
    }
}
impl Link for Plain {
    fn send(&self, text: &str) -> Result<()> {
        self.frame(1, text.as_bytes())
    }
    fn receive(&self) -> Result<std::result::Result<String, u16>> {
        let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
        let mut message = Vec::new();
        loop {
            let mut head = [0; 2];
            input.read_exact(&mut head)?;
            let (last, kind) = (head[0] & 0x80 != 0, head[0] & 15);
            if head[0] & 0x70 != 0 || (head[1] & 0x80 != 0) == self.client {
                return Err("无效的同步数据".into());
            }
            let length = match head[1] & 127 {
                126 => {
                    let mut n = [0; 2];
                    input.read_exact(&mut n)?;
                    u64::from(u16::from_be_bytes(n))
                }
                127 => {
                    let mut n = [0; 8];
                    input.read_exact(&mut n)?;
                    u64::from_be_bytes(n)
                }
                n => u64::from(n),
            };
            if length > (MAX_MESSAGE - message.len()) as u64 || kind >= 8 && (length > 125 || !last) {
                return Err("同步数据过大".into());
            }
            let mut mask = [0; 4];
            if !self.client {
                input.read_exact(&mut mask)?;
            }
            // Grows as data arrives; the stated length alone allocates nothing.
            let mut data = Vec::new();
            (&mut *input).take(length).read_to_end(&mut data)?;
            if data.len() as u64 != length {
                return Err("连接被中断".into());
            }
            data.iter_mut().zip(mask.iter().cycle()).for_each(|(b, m)| *b ^= m);
            match kind {
                0..=2 => {
                    message.append(&mut data);
                    if last {
                        return Ok(Ok(String::from_utf8(message)?));
                    }
                }
                8 => {
                    let code = data.get(..2).map_or(1005, |c| u16::from_be_bytes([c[0], c[1]]));
                    self.close(if code == 1005 { NORMAL } else { code });
                    return Ok(Err(code));
                }
                9 => self.frame(10, &data)?,
                _ => {}
            }
        }
    }
    fn ping(&self) -> Result<()> {
        self.frame(9, &[])
    }
    fn close(&self, code: u16) {
        if !self.closed.swap(true, Ordering::AcqRel) {
            // A stalled send may hold the stream for long; then the connection is simply cut.
            let free = (0..20).any(|_| self.output.try_lock().is_ok() || { std::thread::sleep(Duration::from_millis(10)); false });
            if free && self.frame(8, &code.to_be_bytes()).is_ok() {
                let _ = self.raw.shutdown(std::net::Shutdown::Write);
            } else {
                let _ = self.raw.shutdown(std::net::Shutdown::Both);
            }
        }
    }
}

type Waiting = SyncSender<std::result::Result<Value, String>>;
/// Calls in both directions over one link (`message2call` of the original).
pub struct Peer {
    link: Box<dyn Link>,
    waiting: Mutex<HashMap<String, Waiting>>,
    count: AtomicU64,
    closed: AtomicBool,
}
/// What a call from the other side produced. `None` means that `answer` follows later.
pub type Answer = Option<std::result::Result<Value, String>>;

impl Peer {
    pub fn new(link: Box<dyn Link>) -> Arc<Self> {
        Arc::new(Self { link, waiting: Mutex::default(), count: AtomicU64::new(0), closed: AtomicBool::new(false) })
    }
    fn waiting(&self) -> std::sync::MutexGuard<'_, HashMap<String, Waiting>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }
    pub fn ping(&self, phone: bool) {
        if self.link.ping().is_ok() && phone {
            let _ = self.link.send("ping");
        }
    }
    pub fn close(&self, code: u16) {
        self.closed.store(true, Ordering::Release);
        self.link.close(code);
        self.waiting().clear();
    }
    /// Blocks until the other side answers.
    pub fn call(&self, name: &str, args: Value) -> Result<Value> {
        let id = format!("{name}__{}{}", self.count.fetch_add(1, Ordering::Relaxed), u32::from_le_bytes(random()));
        let (send, answer) = sync_channel(1);
        self.waiting().insert(id.clone(), send);
        // Checked after the insert: `run` clears the map once it has set the flag.
        let sent = if self.is_closed() { Err("连接已断开".into()) } else {
            pack(json!({ "name": id, "path": [name], "data": args }).to_string()).and_then(|t| self.link.send(&t))
        };
        let reply = sent.and_then(|()| Ok(answer.recv_timeout(Duration::from_secs(120)).map_err(|_| if self.is_closed() { "连接已断开" } else { "同步设备没有响应" })?));
        self.waiting().remove(&id);
        Ok(reply??)
    }
    pub fn answer(&self, id: &str, result: std::result::Result<Value, String>) {
        let message = match result {
            Ok(data) => json!({ "name": id, "error": null, "data": data }),
            Err(error) => json!({ "name": id, "error": error }),
        };
        if pack(message.to_string()).and_then(|t| self.link.send(&t)).is_err() {
            self.close(FAILED);
        }
    }
    /// Serve the link until it closes. Returns the close code, or 1006 for a broken connection.
    pub fn run(&self, mut handle: impl FnMut(&str, &str, &[Value]) -> Answer) -> u16 {
        let code = loop {
            let text = match self.link.receive() {
                Ok(Ok(text)) if text == "ping" => continue,
                Ok(Ok(text)) => text,
                Ok(Err(code)) => break code,
                Err(_) => break 1006,
            };
            let Some(message) = unpack(text).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
                self.close(FAILED);
                break FAILED;
            };
            let id = message["name"].as_str().unwrap_or_default();
            if let Some(name) = message["path"].as_array().filter(|p| !p.is_empty()).map(|p| p[p.len() - 1].as_str().unwrap_or_default()) {
                let args = message["data"].as_array().map_or(&[][..], |a| a);
                if let Some(result) = handle(id, name, args) {
                    self.answer(id, result);
                }
            } else if let Some(waiting) = self.waiting().remove(id) {
                let _ = waiting.send(match message["error"].as_str() {
                    Some(error) => Err(error.into()),
                    None => Ok(message["data"].clone()),
                });
            }
        };
        self.close(code);
        code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ciphers_match_node() {
        // aes-128-ecb and md5 key derivation computed with node:crypto.
        let key = code_key("123456");
        assert_eq!(key, "ZTEwYWRjMzk0OWJhNTlhYg==");
        let sealed = encrypt("lx-music connect", &key).unwrap();
        assert_eq!(sealed, include_str!("../../assets/sync-aes.txt").trim());
        assert_eq!(decrypt(&sealed, &key).unwrap(), "lx-music connect");
        assert!(decrypt(&sealed, &code_key("123457")).is_err());
        for bad in ["", "AAAA", "%"] {
            assert!(decrypt(bad, &key).is_err());
        }
        let pair = Pair::new().unwrap();
        let text = seal_for(&pair.public().unwrap(), "密钥".as_bytes()).unwrap();
        assert_eq!(pair.open(&text).unwrap(), "密钥".as_bytes());
        assert_eq!(accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }
    #[test]
    fn addresses_and_escapes() {
        assert_eq!(Address::parse("192.168.1.2:23332/").unwrap().url("/hello"), "http://192.168.1.2:23332/hello");
        assert_eq!(Address::parse("https://a.example/lx/").unwrap().url("/id"), "https://a.example/lx/id");
        for bad in ["", "ftp://a", "http://a b", "http://a?b=1", "http://u@a"] {
            assert!(Address::parse(bad).is_err(), "{bad}");
        }
        assert_eq!(unescape("a%2Bb%3D%3d%zz%4"), "a+b==%zz%4");
        assert_eq!(unchunk(b"5\r\nhello\r\n1;x=1\r\n!\r\n0\r\n\r\n").unwrap(), b"hello!");
        assert!(unchunk(b"5\r\nhel").is_none());
    }
    #[test]
    fn calls_cross_a_real_socket_both_ways() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = Address::parse(&server.local_addr().unwrap().to_string()).unwrap();
        let far = std::thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let head = Head::read(&mut stream).unwrap();
            write!(stream, "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n", accept(head.get("sec-websocket-key"))).unwrap();
            let peer = Peer::new(Box::new(Plain::new(stream, false).unwrap()));
            let back = peer.clone();
            peer.run(move |id, name, args| match name {
                "echo" => Some(Ok(args[0].clone())),
                "later" => {
                    let (peer, id) = (back.clone(), id.to_owned());
                    std::thread::spawn(move || {
                        let sum = peer.call("add", json!([1, 2]));
                        peer.answer(&id, sum.map_err(|e| e.to_string()));
                    });
                    None
                }
                _ => Some(Err(format!("{name} is not defined"))),
            })
        });
        let peer = Peer::new(address.connect("/socket").unwrap());
        let mine = peer.clone();
        let reader = std::thread::spawn(move || {
            mine.run(|_, _, args| Some(Ok(json!(args[0].as_i64().unwrap() + args[1].as_i64().unwrap()))))
        });
        for size in [3, 125, 126, 1025, 70_000, 900_000] {
            let text: String = (0..size).map(|i| char::from(b'a' + (i * 7 % 26) as u8)).collect();
            assert_eq!(peer.call("echo", json!([text])).unwrap(), text);
        }
        peer.ping(true);
        assert_eq!(peer.call("later", json!([])).unwrap(), 3);
        assert_eq!(peer.call("none", json!([])).unwrap_err().to_string(), "none is not defined");
        peer.close(FAILED);
        assert_eq!(far.join().unwrap(), FAILED);
        reader.join().unwrap();
        assert!(peer.call("echo", json!([1])).is_err());
    }
}
