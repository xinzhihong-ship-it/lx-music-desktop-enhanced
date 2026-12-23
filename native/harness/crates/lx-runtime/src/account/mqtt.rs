//! Just enough MQTT 5 over a web socket to hear when a QQ Music login code was scanned.
use crate::{net::Socket, Result};
use std::{
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};

type Pairs<'a> = &'a [(&'a str, &'a str)];

fn string(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u16).to_be_bytes());
    out.extend(s.as_bytes());
}
fn length(out: &mut Vec<u8>, mut n: usize) {
    loop {
        let byte = (n % 128) as u8;
        n /= 128;
        out.push(if n > 0 { byte | 0x80 } else { byte });
        if n == 0 {
            return;
        }
    }
}
fn packet(kind: u8, body: Vec<u8>) -> Vec<u8> {
    let mut out = vec![kind];
    length(&mut out, body.len());
    out.extend(body);
    out
}
fn user_properties(out: &mut Vec<u8>, pairs: Pairs) {
    for (k, v) in pairs {
        out.push(0x26);
        string(out, k);
        string(out, v);
    }
}
fn hello(client: &str, pairs: Pairs) -> Vec<u8> {
    let mut props = vec![0x15];
    string(&mut props, "pass");
    user_properties(&mut props, pairs);
    let mut body = Vec::new();
    string(&mut body, "MQTT");
    body.extend([5, 2, 0, 45]);
    length(&mut body, props.len());
    body.extend(props);
    string(&mut body, client);
    packet(0x10, body)
}
fn subscribe(topic: &str, pairs: Pairs) -> Vec<u8> {
    let mut props = Vec::new();
    user_properties(&mut props, pairs);
    let mut body = vec![0, 1];
    length(&mut body, props.len());
    body.extend(props);
    string(&mut body, topic);
    body.push(0);
    packet(0x82, body)
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn binary(&mut self) -> Option<&'a [u8]> {
        let n = self.take(2)?;
        self.take(u16::from_be_bytes([n[0], n[1]]) as usize)
    }
    fn string(&mut self) -> Option<String> {
        Some(String::from_utf8_lossy(self.binary()?).into_owned())
    }
    fn length(&mut self) -> Option<usize> {
        let mut n = 0;
        for shift in [0, 7, 14, 21] {
            let b = self.byte()?;
            n |= ((b & 0x7f) as usize) << shift;
            if b & 0x80 == 0 {
                return Some(n);
            }
        }
        None
    }
    /// User properties, with the server reference under the empty name.
    fn properties(&mut self) -> Option<Vec<(String, String)>> {
        let n = self.length()?;
        let mut r = Reader(self.take(n)?);
        let mut out = Vec::new();
        while !r.0.is_empty() {
            match r.byte()? {
                0x01 | 0x17 | 0x19 | 0x24 | 0x25 | 0x28 | 0x29 | 0x2a => {
                    r.byte()?;
                }
                0x13 | 0x21 | 0x22 | 0x23 => {
                    r.take(2)?;
                }
                0x02 | 0x11 | 0x18 | 0x27 => {
                    r.take(4)?;
                }
                0x0b => {
                    r.length()?;
                }
                0x1c => out.push((String::new(), r.string()?)),
                0x03 | 0x08 | 0x09 | 0x12 | 0x15 | 0x16 | 0x1a | 0x1f => {
                    r.binary()?;
                }
                0x26 => out.push((r.string()?, r.string()?)),
                _ => return None,
            }
        }
        Some(out)
    }
}

#[derive(Debug, PartialEq)]
enum Message {
    Accepted,
    Refused(u8, String),
    Subscribed(bool),
    Event(String, Vec<u8>),
    Other,
}
/// First complete packet and its size.
fn parse(raw: &[u8]) -> Option<(Message, usize)> {
    let mut r = Reader(raw);
    let kind = r.byte()?;
    let n = r.length()?;
    let mut body = Reader(r.take(n)?);
    let used = raw.len() - r.0.len();
    let mut read = || -> Option<Message> {
        Some(match kind >> 4 {
            2 => {
                body.byte()?;
                match body.byte()? {
                    0 => Message::Accepted,
                    code => {
                        let props = body.properties().unwrap_or_default();
                        Message::Refused(code, props.into_iter().find(|p| p.0.is_empty()).map(|p| p.1).unwrap_or_default())
                    }
                }
            }
            9 => {
                body.take(2)?;
                body.properties()?;
                Message::Subscribed(body.byte()? < 0x80)
            }
            3 => {
                body.string()?;
                if kind & 6 != 0 {
                    body.take(2)?;
                }
                let props = body.properties()?;
                let event = props.into_iter().find(|p| p.0 == "type").map(|p| p.1).unwrap_or_default();
                Message::Event(event, body.0.to_vec())
            }
            _ => Message::Other,
        })
    };
    Some((read().unwrap_or(Message::Other), used))
}

pub(super) struct Listener {
    socket: Arc<Socket>,
    events: mpsc::Receiver<std::result::Result<Message, String>>,
    pinged: Instant,
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.socket.close();
    }
}
impl Listener {
    pub fn open(address: &str, code: &str, app: &str) -> Result<Self> {
        let mut server = String::new();
        for _ in 0..4 {
            let url = if server.is_empty() { address.to_owned() } else { format!("{address}/{server}") };
            let headers = "Origin: https://y.qq.com\r\nReferer: https://y.qq.com/\r\nSec-WebSocket-Protocol: mqtt\r\n";
            let socket = Arc::new(Socket::connect(&url, headers, false)?);
            let (tx, events) = mpsc::channel();
            let reader = socket.clone();
            std::thread::spawn(move || {
                let mut pending = Vec::new();
                loop {
                    match reader.receive(1024 * 1024) {
                        Ok(Some(data)) => pending.extend(data),
                        Ok(None) => return,
                        Err(e) => {
                            let _ = tx.send(Err(e.to_string()));
                            return;
                        }
                    }
                    while let Some((message, used)) = parse(&pending) {
                        pending.drain(..used);
                        if tx.send(Ok(message)).is_err() {
                            return;
                        }
                    }
                }
            });
            let me = Self { socket, events, pinged: Instant::now() };
            let client = format!("{}{:04}", super::now(), crate::process::random_bytes::<1>()?[0] as u32 + 1000);
            me.socket.send(
                &hello(&client, &[("tmeAppID", app), ("business", "management"), ("hashTag", code), ("clientTag", "management.user"), ("userID", code)]),
                false,
            )?;
            match me.wait()? {
                Message::Accepted => {}
                Message::Refused(0x9c | 0x9d, to) if !to.is_empty() => {
                    server = to;
                    continue;
                }
                other => return Err(format!("QQ 音乐扫码服务拒绝连接（{other:?}）").into()),
            }
            me.socket.send(&subscribe(&format!("management.qrcode_login/{code}"), &[("authorization", "tmelogin"), ("pubsub", "unicast")]), false)?;
            return match me.wait()? {
                Message::Subscribed(true) => Ok(me),
                _ => Err("订阅 QQ 音乐扫码状态失败".into()),
            };
        }
        Err("QQ 音乐扫码服务重定向次数过多".into())
    }
    fn wait(&self) -> Result<Message> {
        self.events.recv_timeout(Duration::from_secs(15)).map_err(|_| "连接 QQ 音乐扫码服务超时")?.map_err(Into::into)
    }
    /// Newest event, if any: its type and JSON text.
    pub fn next(&mut self) -> Result<Option<(String, Vec<u8>)>> {
        if self.pinged.elapsed() > Duration::from_secs(30) {
            self.pinged = Instant::now();
            self.socket.send(&[0xc0, 0], false)?;
        }
        loop {
            match self.events.try_recv() {
                Ok(Ok(Message::Event(kind, data))) => return Ok(Some((kind, data))),
                Ok(Ok(_)) => {}
                Ok(Err(e)) => return Err(e.into()),
                Err(mpsc::TryRecvError::Empty) => return Ok(None),
                Err(_) => return Err("QQ 音乐扫码连接已断开".into()),
            }
        }
    }
}

#[test]
fn packets_round_trip() {
    let connect = hello("id", &[("a", "b")]);
    assert_eq!(connect[..2], [0x10, (connect.len() - 2) as u8]);
    assert_eq!(connect[2..12], [0, 4, b'M', b'Q', b'T', b'T', 5, 2, 0, 45]);
    assert_eq!(connect[connect.len() - 4..], [0, 2, b'i', b'd']);
    // A publish split across two messages, followed by a ping answer.
    let mut body = Vec::new();
    string(&mut body, "topic");
    let mut props = vec![0x01, 1];
    user_properties(&mut props, &[("type", "scanned")]);
    length(&mut body, props.len());
    body.extend(props);
    body.extend(b"{}");
    let mut raw = packet(0x30, body);
    let size = raw.len();
    raw.extend([0xd0, 0]);
    assert!(parse(&raw[..size - 1]).is_none());
    assert_eq!(parse(&raw), Some((Message::Event("scanned".into(), b"{}".to_vec()), size)));
    assert_eq!(parse(&raw[size..]), Some((Message::Other, 2)));
    // Moved to another server.
    assert_eq!(parse(&[0x20, 7, 0, 0x9c, 4, 0x1c, 0, 1, b'x']), Some((Message::Refused(0x9c, "x".into()), 9)));
}
