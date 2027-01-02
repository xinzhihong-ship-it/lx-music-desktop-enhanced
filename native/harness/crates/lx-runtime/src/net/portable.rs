//! The network without Windows: HTTP/1.1, TLS and web sockets over plain connections. Every request
//! has its own connection, as the callers are few and far between.
use super::*;
use rustls::{
    pki_types::{pem::PemObject, CertificateDer, ServerName},
    ClientConfig, ClientConnection, RootCertStore, StreamOwned,
};
use std::{
    io::{BufRead, BufReader, Write},
    net::{Shutdown, TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, AtomicU16, Ordering},
        Arc, Mutex, MutexGuard, OnceLock,
    },
    time::Duration,
};

const AGENT: &str = "LX-Music-Native/1.0";
const MAX_HEAD: usize = 64 * 1024;

fn timeout() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "连接超时，请稍后再试")
}
fn broken() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionReset, "连接中断，请稍后再试")
}
fn odd() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionReset, "服务器没有正常回应，请稍后再试")
}
/// In words a listener understands.
fn plain(e: io::Error) -> io::Error {
    use io::ErrorKind::*;
    if let Some(tls) = e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>()) {
        let words = match tls {
            rustls::Error::InvalidCertificate(_) => "服务器的安全证书无效".to_owned(),
            other => format!("无法与服务器建立安全连接：{other}"),
        };
        return io::Error::new(InvalidData, words);
    }
    match e.kind() {
        // Already explained.
        TimedOut | ConnectionReset | ConnectionRefused | NotConnected if e.get_ref().is_some() => e,
        TimedOut | WouldBlock => timeout(),
        UnexpectedEof | ConnectionReset | ConnectionAborted | BrokenPipe | NotConnected => broken(),
        _ => e,
    }
}

/// ring needs nothing but a C compiler. The successor it is deprecated for needs far more to build.
#[allow(deprecated)]
fn ciphers() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}
/// The certificates that come along, and those of the system, where people add their own.
fn config() -> Arc<ClientConfig> {
    static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
            let own = std::env::var("SSL_CERT_FILE").ok();
            let usual = ["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt", "/etc/ssl/ca-bundle.pem", "/etc/ssl/cert.pem"];
            for file in own.as_deref().into_iter().chain(usual) {
                if let Ok(all) = CertificateDer::pem_file_iter(file) {
                    roots.add_parsable_certificates(all.filter_map(|c| c.ok()));
                    break;
                }
            }
            let mut config = ClientConfig::builder_with_provider(Arc::new(ciphers()))
                .with_safe_default_protocol_versions()
                .expect("ring has every usual cipher")
                .with_root_certificates(roots)
                .with_no_client_auth();
            config.alpn_protocols = vec![b"http/1.1".to_vec()];
            Arc::new(config)
        })
        .clone()
}

/// The proxies in the network settings of macOS, as `scutil --proxy` tells them.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Default)]
struct Chosen {
    http: Option<String>,
    https: Option<String>,
    except: Vec<String>,
}
#[cfg(any(target_os = "macos", test))]
impl Chosen {
    fn read(text: &str) -> Self {
        let lines: Vec<(&str, &str)> = text.lines().filter_map(|l| l.split_once(" : ")).map(|(k, v)| (k.trim(), v.trim())).collect();
        let value = |name: &str| lines.iter().find(|(k, _)| *k == name).map(|(_, v)| *v);
        let one = |kind: &str| {
            value(&format!("{kind}Enable")).filter(|v| *v == "1")?;
            tidy_proxy(&format!("{}:{}", value(&format!("{kind}Proxy"))?, value(&format!("{kind}Port"))?)).ok().filter(|p| !p.is_empty())
        };
        // The exceptions are numbered.
        let except = lines.iter().filter(|(k, _)| k.bytes().all(|b| b.is_ascii_digit())).map(|(_, v)| v.to_ascii_lowercase()).collect();
        Self { http: one("HTTP"), https: one("HTTPS"), except }
    }
    fn proxy(self, host: &str, tls: bool) -> Option<String> {
        let host = host.to_ascii_lowercase();
        let out = self.except.iter().any(|p| match p.split_once('*') {
            // `*.example.com` and `10.*`, each with one star.
            Some((before, after)) => host.len() >= before.len() + after.len() && host.starts_with(before) && host.ends_with(after),
            None => host == *p,
        });
        if out { None } else if tls { self.https } else { self.http }
    }
    /// Somebody may change them at any time, so they are asked for again after a while.
    #[cfg(target_os = "macos")]
    fn now() -> Self {
        static KNOWN: Mutex<Option<(std::time::Instant, Chosen)>> = Mutex::new(None);
        let mut known = hold(&KNOWN);
        if let Some((_, all)) = known.as_ref().filter(|(at, _)| at.elapsed() < Duration::from_secs(15)) {
            return all.clone();
        }
        let told = std::process::Command::new("/usr/sbin/scutil").arg("--proxy").stdin(std::process::Stdio::null()).output();
        let all = told.map(|o| Self::read(&String::from_utf8_lossy(&o.stdout))).unwrap_or_default();
        *known = Some((std::time::Instant::now(), all.clone()));
        all
    }
}

/// The proxy other programs of this system use, from the usual variables or the settings of macOS.
fn system_proxy(host: &str, tls: bool) -> Option<String> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let kind = if tls { ["https_proxy", "HTTPS_PROXY"] } else { ["http_proxy", "HTTP_PROXY"] };
    if near(host) || var("no_proxy").or_else(|| var("NO_PROXY")).is_some_and(|list| excluded(host, &list)) {
        return None;
    }
    let proxy = kind.into_iter().chain(["all_proxy", "ALL_PROXY"]).find_map(var);
    #[cfg(target_os = "macos")]
    if proxy.is_none() {
        return Chosen::now().proxy(host, tls);
    }
    tidy_proxy(&proxy?).ok()
}
fn excluded(host: &str, list: &str) -> bool {
    list.split(',').map(|p| p.trim().trim_start_matches('*').trim_start_matches('.')).filter(|p| !p.is_empty()).any(|p| {
        host.eq_ignore_ascii_case(p) || host.len() > p.len() && host.is_char_boundary(host.len() - p.len()) && host[host.len() - p.len()..].eq_ignore_ascii_case(p) && host.as_bytes()[host.len() - p.len() - 1] == b'.'
    }) || list.trim() == "*"
}

fn dial(host: &str, port: u16, stop: Option<&RequestStop>) -> io::Result<TcpStream> {
    let missing = |_| io::Error::new(io::ErrorKind::NotConnected, "找不到服务器，请检查网络");
    let mut all: Vec<_> = (host, port).to_socket_addrs().map_err(missing)?.collect();
    // Containers often have an IPv6 name server but no way out.
    all.sort_by_key(|a| a.is_ipv6());
    let mut late = false;
    for address in all.into_iter().take(4) {
        if let Some(stop) = stop { stop.check()?; }
        match TcpStream::connect_timeout(&address, Duration::from_secs(6)) {
            Ok(stream) => {
                if let Some(stop) = stop {
                    let mut current = hold(&stop.socket);
                    stop.check()?;
                    *current = Some(stream.try_clone()?);
                }
                stream.set_nodelay(true)?;
                stream.set_write_timeout(Some(Duration::from_secs(12)))?;
                stream.set_read_timeout(Some(Duration::from_secs(12)))?;
                return Ok(stream);
            }
            Err(e) => late = e.kind() == io::ErrorKind::TimedOut,
        }
    }
    Err(if late { timeout() } else { io::Error::new(io::ErrorKind::ConnectionRefused, "连不上服务器，请检查网络或代理") })
}

enum Line {
    Plain(TcpStream),
    Secure(Box<StreamOwned<ClientConnection, TcpStream>>),
}
impl Read for Line {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Secure(s) => s.read(buf),
        }
    }
}
impl Write for Line {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Secure(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Secure(s) => s.flush(),
        }
    }
}
impl Line {
    fn raw(&self) -> &TcpStream {
        match self {
            Self::Plain(s) => s,
            Self::Secure(s) => &s.sock,
        }
    }
}

/// First line and headers. Reads nothing beyond them.
fn read_head(input: &mut impl BufRead) -> io::Result<(u16, String)> {
    let mut raw = Vec::new();
    loop {
        let start = raw.len();
        input.by_ref().take((MAX_HEAD - start) as u64).read_until(b'\n', &mut raw)?;
        if raw.is_empty() {
            return Err(broken());
        }
        // An answer that is none does not deserve waiting for its end.
        if start == 0 && !raw.starts_with(b"HTTP/1.") || !raw.ends_with(b"\n") {
            return Err(odd());
        }
        if matches!(&raw[start..], b"\r\n" | b"\n") {
            break;
        }
    }
    let text = String::from_utf8_lossy(&raw).into_owned();
    let status = text.split(' ').nth(1).and_then(|s| s.trim().parse().ok()).filter(|n| (100..1000).contains(n)).ok_or_else(odd)?;
    Ok((status, text))
}

/// Connects and sends a request; the answer is still to be read.
fn send(url: &str, method: &str, headers: &str, data: &[u8], allow_http: bool, extra: &str, stop: Option<&RequestStop>) -> Result<BufReader<Line>> {
    let (host, port, path, tls) = address_with_http(url, allow_http)?;
    let proxy = proxy_for(host).or_else(|| system_proxy(host, tls));
    let mut stream = match &proxy {
        Some(proxy) => {
            let (name, port) = proxy.rsplit_once(':').ok_or("无效的代理地址")?;
            dial(name, port.parse()?, stop)?
        }
        None => dial(host, port, stop)?,
    };
    let mut target: String = path.bytes().map(|b| if b.is_ascii() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    if proxy.is_some() && tls {
        write!(stream, "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n").map_err(plain)?;
        // Nothing follows the answer until this side speaks, so the reader takes no byte too many.
        let (status, _) = read_head(&mut BufReader::with_capacity(1, &stream)).map_err(plain)?;
        if status != 200 {
            return Err(format!("代理没有接通服务器（HTTP {status}）").into());
        }
    } else if proxy.is_some() {
        target = format!("http://{host}:{port}{target}");
    }
    let mut line = if tls {
        let name = ServerName::try_from(host.to_owned())?;
        Line::Secure(Box::new(StreamOwned::new(ClientConnection::new(config(), name)?, stream)))
    } else {
        Line::Plain(stream)
    };
    let has = |name: &str| headers.lines().filter_map(|l| l.split_once(':')).any(|(k, _)| k.trim().eq_ignore_ascii_case(name));
    let mut text = format!("{method} {target} HTTP/1.1\r\n");
    if !has("host") {
        text += &if port == if tls { 443 } else { 80 } { format!("Host: {host}\r\n") } else { format!("Host: {host}:{port}\r\n") };
    }
    if !has("user-agent") {
        text += &format!("User-Agent: {AGENT}\r\n");
    }
    if !has("content-length") && (!data.is_empty() || !matches!(method, "GET" | "HEAD")) {
        text += &format!("Content-Length: {}\r\n", data.len());
    }
    for l in headers.lines().map(str::trim).filter(|l| !l.is_empty()) {
        text += l;
        text += "\r\n";
    }
    text += extra;
    text += "\r\n";
    let mut raw = text.into_bytes();
    raw.extend_from_slice(data);
    line.write_all(&raw).and_then(|_| line.flush()).map_err(plain)?;
    Ok(BufReader::with_capacity(16 * 1024, line))
}

enum Left {
    Sized(u64),
    /// Bytes left in this chunk, and whether one came before.
    Chunk(u64, bool),
    /// Until the server hangs up.
    Open,
    None,
}
pub(super) struct Body {
    input: BufReader<Line>,
    left: Left,
}
impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if let Left::Chunk(0, later) = self.left {
            self.left = match next_chunk(&mut self.input, later).map_err(plain)? {
                0 => Left::None,
                n => Left::Chunk(n, true),
            };
        }
        let most = match self.left {
            Left::None | Left::Sized(0) => return Ok(0),
            Left::Sized(n) | Left::Chunk(n, _) => n,
            Left::Open => u64::MAX,
        };
        let most = most.min(buf.len() as u64) as usize;
        let n = match self.input.read(&mut buf[..most]) {
            // Many servers cut a secure connection without a word.
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => 0,
            other => other.map_err(plain)?,
        };
        match &mut self.left {
            Left::Open => {}
            Left::Sized(left) | Left::Chunk(left, _) if n > 0 => *left -= n as u64,
            _ => return Err(broken()),
        }
        Ok(n)
    }
}
fn next_chunk(input: &mut impl BufRead, later: bool) -> io::Result<u64> {
    let mut line = |most: u64| -> io::Result<Vec<u8>> {
        let mut raw = Vec::new();
        input.by_ref().take(most).read_until(b'\n', &mut raw)?;
        if raw.ends_with(b"\n") { Ok(raw) } else { Err(broken()) }
    };
    if later && !matches!(&line(2)?[..], b"\r\n" | b"\n") {
        return Err(odd());
    }
    let raw = line(1024)?;
    let size = String::from_utf8_lossy(&raw);
    let size = u64::from_str_radix(size.split(';').next().unwrap_or_default().trim(), 16).map_err(|_| odd())?;
    if size == 0 {
        // Whatever follows the last chunk is of no interest, the connection ends here.
        while line(8192)?.len() > 2 {}
    }
    Ok(size)
}

pub(super) fn attempt(url: &str, method: &str, headers: &str, data: &[u8], allow_http: bool, patience: i32) -> Result<Response> {
    with_stop(url, method, headers, data, allow_http, patience, None)
}
pub(super) fn with_stop(url: &str, method: &str, headers: &str, data: &[u8], allow_http: bool, patience: i32, stop: Option<&RequestStop>) -> Result<Response> {
    let mut input = send(url, method, headers, data, allow_http, "Connection: close\r\n", stop)?;
    input.get_ref().raw().set_read_timeout(Some(Duration::from_millis(patience.max(1) as u64)))?;
    let (status, head) = loop {
        let (status, head) = read_head(&mut input).map_err(plain)?;
        if status >= 200 {
            break (status, head);
        }
    };
    let mut response = Response::new(status, &head, Body { input, left: Left::Open });
    let chunked = response.header("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    response.body.left = if method == "HEAD" || matches!(status, 204 | 304) {
        Left::None
    } else if chunked {
        Left::Chunk(0, false)
    } else {
        response.len().map_or(Left::Open, Left::Sized)
    };
    Ok(response)
}

/// Client web socket. One thread may receive while another sends.
pub(crate) struct Socket {
    raw: TcpStream,
    /// Taken before `output`; what it produced has to leave in the same order.
    tls: Option<Mutex<ClientConnection>>,
    output: Mutex<TcpStream>,
    input: Mutex<Vec<u8>>,
    closed: AtomicBool,
    code: AtomicU16,
}
fn hold<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}
impl Drop for Socket {
    fn drop(&mut self) {
        self.close();
    }
}
impl Socket {
    /// `url` uses http or https; `allow_http` permits unencrypted servers the user typed in.
    pub fn connect(url: &str, headers: &str, allow_http: bool) -> Result<Self> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        let key = STANDARD.encode(crate::sync::wire::random::<16>());
        let extra = format!("Upgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n");
        let mut input = send(url, "GET", headers, &[], allow_http, &extra, None)?;
        let (status, head) = read_head(&mut input).map_err(plain)?;
        let accept = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("sec-websocket-accept"));
        if status != 101 || accept.is_none_or(|(_, v)| v.trim() != crate::sync::wire::accept(&key)) {
            return Err("服务器拒绝了实时连接".into());
        }
        let early = input.buffer().to_vec();
        let (raw, tls) = match input.into_inner() {
            Line::Plain(s) => (s, None),
            Line::Secure(s) => (s.sock, Some(Mutex::new(s.conn))),
        };
        // The other side, or the ping of this one, speaks every half minute.
        raw.set_read_timeout(Some(Duration::from_secs(90)))?;
        raw.set_write_timeout(Some(Duration::from_secs(20)))?;
        let output = Mutex::new(raw.try_clone()?);
        Ok(Self { raw, tls, output, input: Mutex::new(early), closed: AtomicBool::new(false), code: AtomicU16::new(1006) })
    }
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }
    fn write(&self, data: &[u8]) -> io::Result<()> {
        let Some(tls) = &self.tls else {
            return hold(&self.output).write_all(data);
        };
        for part in data.chunks(16 * 1024) {
            let mut tls = hold(tls);
            tls.writer().write_all(part)?;
            self.pass_on(tls)?;
        }
        Ok(())
    }
    /// Sends what the encryption has ready.
    fn pass_on(&self, mut tls: MutexGuard<'_, ClientConnection>) -> io::Result<()> {
        let mut out = Vec::new();
        while tls.wants_write() {
            tls.write_tls(&mut out)?;
        }
        if out.is_empty() {
            return Ok(());
        }
        let mut output = hold(&self.output);
        drop(tls);
        output.write_all(&out)
    }
    fn frame(&self, kind: u8, data: &[u8]) -> io::Result<()> {
        let mut out = Vec::with_capacity(data.len() + 14);
        out.push(0x80 | kind);
        match data.len() {
            n @ 0..=125 => out.push(0x80 | n as u8),
            n @ 126..=65535 => {
                out.push(0x80 | 126);
                out.extend((n as u16).to_be_bytes());
            }
            n => {
                out.push(0x80 | 127);
                out.extend((n as u64).to_be_bytes());
            }
        }
        let mask: [u8; 4] = crate::sync::wire::random();
        out.extend(mask);
        out.extend(data.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
        self.write(&out)
    }
    pub fn send(&self, data: &[u8], text: bool) -> Result<()> {
        if self.is_closed() {
            return Err("连接已关闭".into());
        }
        Ok(self.frame(if text { 1 } else { 2 }, data).map_err(plain)?)
    }
    /// Shows a quiet connection to be alive.
    pub fn ping(&self) -> Result<()> {
        Ok(self.frame(9, &[]).map_err(plain)?)
    }
    /// Waits for more bytes. `false` at the end.
    fn more(&self, input: &mut Vec<u8>) -> io::Result<bool> {
        let mut raw = [0; 16 * 1024];
        let n = (&self.raw).read(&mut raw)?;
        let Some(tls) = &self.tls else {
            input.extend_from_slice(&raw[..n]);
            return Ok(n > 0);
        };
        let mut tls = hold(tls);
        let mut rest = &raw[..n];
        loop {
            tls.read_tls(&mut rest)?;
            let state = tls.process_new_packets().map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            let start = input.len();
            input.resize(start + state.plaintext_bytes_to_read(), 0);
            if input.len() > start {
                tls.reader().read_exact(&mut input[start..])?;
            }
            if rest.is_empty() {
                break;
            }
        }
        self.pass_on(tls)?;
        Ok(n > 0)
    }
    fn need(&self, input: &mut Vec<u8>, n: usize) -> io::Result<()> {
        while input.len() < n {
            if !self.more(input)? {
                return Err(broken());
            }
        }
        Ok(())
    }
    /// Next whole message; `None` once the server has closed the connection.
    pub fn receive(&self, limit: usize) -> Result<Option<Vec<u8>>> {
        let mut input = hold(&self.input);
        let result = self.next(&mut input, limit);
        if self.is_closed() { Ok(None) } else { result }
    }
    fn next(&self, input: &mut Vec<u8>, limit: usize) -> Result<Option<Vec<u8>>> {
        let mut message = Vec::new();
        loop {
            self.need(input, 2).map_err(plain)?;
            let (last, kind) = (input[0] & 0x80 != 0, input[0] & 15);
            if input[0] & 0x70 != 0 || input[1] & 0x80 != 0 {
                return Err("服务器的实时消息无效".into());
            }
            let (head, length) = match input[1] & 127 {
                126 => {
                    self.need(input, 4).map_err(plain)?;
                    (4, u64::from(u16::from_be_bytes([input[2], input[3]])))
                }
                127 => {
                    self.need(input, 10).map_err(plain)?;
                    (10, u64::from_be_bytes(input[2..10].try_into()?))
                }
                n => (2, u64::from(n)),
            };
            if length > limit.saturating_sub(message.len()) as u64 || kind >= 8 && (length > 125 || !last) {
                return Err("实时消息过大".into());
            }
            let end = head + length as usize;
            self.need(input, end).map_err(plain)?;
            let data = &input[head..end];
            match kind {
                0..=2 => message.extend_from_slice(data),
                8 => {
                    self.code.store(data.get(..2).map_or(1005, |c| u16::from_be_bytes([c[0], c[1]])), Ordering::SeqCst);
                    let _ = self.frame(8, data);
                    return Ok(None);
                }
                9 => self.frame(10, data).map_err(plain)?,
                _ => {}
            }
            input.drain(..end);
            if kind <= 2 && last {
                return Ok(Some(message));
            }
        }
    }
    /// Code the server closed with; 1006 when it did not say.
    pub fn close_code(&self) -> u16 {
        if self.is_closed() { 1006 } else { self.code.load(Ordering::SeqCst) }
    }
    /// Ends a pending `receive` in another thread too.
    pub fn close(&self) {
        if !self.closed.swap(true, Ordering::SeqCst) {
            let _ = self.raw.set_write_timeout(Some(Duration::from_millis(500)));
            if self.output.try_lock().is_ok() {
                let _ = self.frame(8, &1000u16.to_be_bytes());
            }
            let _ = self.raw.shutdown(Shutdown::Both);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Answers one request and returns what was asked.
    fn once(answer: &'static [u8]) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut text = String::new();
            let mut input = BufReader::new(conn.try_clone().unwrap());
            while input.read_line(&mut text).unwrap() > 2 {}
            conn.write_all(answer).unwrap();
            text
        });
        (url, asked)
    }
    fn body(answer: &'static [u8]) -> io::Result<String> {
        let mut out = String::new();
        attempt(&once(answer).0, "GET", "", &[], true, 3000).map_err(|e| io::Error::other(e.to_string()))?.read_to_string(&mut out)?;
        Ok(out)
    }
    #[test]
    fn every_kind_of_body() {
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabcd").unwrap(), "abc");
        assert_eq!(body(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\n\r\nto the end").unwrap(), "to the end");
        assert_eq!(body(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3;x=1\r\nabc\r\nA\r\n0123456789\r\n0\r\nEtag: x\r\n\r\n").unwrap(), "abc0123456789");
        assert_eq!(body(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap(), "");
        for cut in [&b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc"[..], b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\nabc", b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc"] {
            assert_eq!(body(cut).unwrap_err().kind(), io::ErrorKind::ConnectionReset);
        }
        assert!(body(b"SSH-2.0-x\r\n").unwrap_err().to_string().contains("没有正常回应"));
    }
    #[test]
    fn requests_say_what_they_should() {
        let (url, asked) = once(b"HTTP/1.1 200 \r\n\r\n");
        attempt(&format!("{url}/a?b=歌"), "POST", "X-One: 1\r\nuser-agent: me\r\n", b"xy", true, 3000).unwrap();
        let text = asked.join().unwrap();
        assert!(text.starts_with("POST /a?b=%E6%AD%8C HTTP/1.1\r\nHost: 127.0.0.1:"), "{text}");
        assert!(text.contains("\r\nX-One: 1\r\nuser-agent: me\r\n") && text.contains("Content-Length: 2\r\n") && !text.contains(AGENT), "{text}");
    }
    #[test]
    fn some_servers_are_not_for_the_proxy() {
        for (list, out) in [("example.com", true), (".example.com", true), ("*.example.com", true), ("a.com, music.example.com", true), ("*", true), ("ample.com", false), ("", false)] {
            assert_eq!(excluded("music.example.com", list), out, "{list}");
        }
    }
    #[test]
    fn the_settings_of_macos() {
        let told = "<dictionary> {\n  ExceptionsList : <array> {\n    0 : 192.168.0.0/16\n    1 : *.Example.com\n    2 : one.net\n    3 : 10.*\n  }\n  HTTPEnable : 1\n  HTTPPort : 7890\n  HTTPProxy : 127.0.0.1\n  HTTPSEnable : 1\n  HTTPSPort : 7891\n  HTTPSProxy : 127.0.0.1\n  SOCKSEnable : 1\n  SOCKSPort : 7890\n}\n";
        let ask = |text: &str, host: &str, tls| Chosen::read(text).proxy(host, tls);
        assert_eq!(ask(told, "github.com", true).as_deref(), Some("127.0.0.1:7891"));
        assert_eq!(ask(told, "github.com", false).as_deref(), Some("127.0.0.1:7890"));
        for out in ["music.example.com", "ONE.net", "10.1.2.3"] {
            assert_eq!(ask(told, out, true), None, "{out}");
        }
        assert!(ask(told, "two.net", true).is_some());
        let off = told.replace("HTTPSEnable : 1", "HTTPSEnable : 0");
        assert_eq!(ask(&off, "github.com", true), None);
        assert_eq!(ask("<dictionary> {\n}\n", "github.com", true), None);
    }
    #[test]
    fn a_socket_talks_both_ways() -> Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}/socket", listener.local_addr()?);
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut input = BufReader::new(conn.try_clone().unwrap());
            let (mut line, mut key) = (String::new(), String::new());
            while input.read_line(&mut line).unwrap() > 2 {
                if let Some(k) = line.strip_prefix("Sec-WebSocket-Key: ") {
                    key = k.trim().into();
                }
                line.clear();
            }
            let accept = crate::sync::wire::accept(&key);
            // The first message is in the same packet, in two parts, with a ping between them.
            let mut out = format!("HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").into_bytes();
            out.extend(b"\x01\x02he\x89\x01!\x80\x03llo\x82\x7e\x01\x00");
            out.extend([7; 256]);
            conn.write_all(&out).unwrap();
            let mut read = |n: usize| {
                let mut raw = vec![0; n + 6];
                input.read_exact(&mut raw).unwrap();
                let mask: [u8; 4] = raw[2..6].try_into().unwrap();
                (raw[0], raw[6..].iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m).collect::<Vec<u8>>())
            };
            assert_eq!(read(1), (0x8a, b"!".to_vec()));
            assert_eq!(read(2), (0x81, b"hi".to_vec()));
            conn.write_all(b"\x88\x02\x10\x04").unwrap();
            assert_eq!(read(2), (0x88, b"\x10\x04".to_vec()));
        });
        let socket = Socket::connect(&url, "", true)?;
        assert_eq!(socket.receive(1000)?.as_deref(), Some(&b"hello"[..]));
        assert_eq!(socket.receive(1000)?, Some(vec![7; 256]));
        socket.send(b"hi", true)?;
        assert_eq!((socket.receive(1000)?, socket.close_code()), (None, 0x1004));
        server.join().unwrap();
        Ok(())
    }
    /// `cargo test -- --ignored`: needs the network.
    #[test]
    #[ignore]
    fn real_servers_answer() {
        for url in ["https://music.163.com/", "https://u.y.qq.com/", "https://www.kugou.com/", "https://www.kuwo.cn/", "https://music.migu.cn/", "https://api.bilibili.com/", "https://mobilecdn.kugou.com/", "https://songsearch.kugou.com/", "https://search.kuwo.cn/", "https://c.musicapp.migu.cn/"] {
            println!("{url}: {:?}", attempt(url, "GET", "", &[], true, 8000).map(|r| r.status).map_err(|e| e.to_string()));
        }
        let expired = attempt("https://expired.badssl.com/", "GET", "", &[], false, 8000);
        println!("{:?}", expired.map(|r| r.status).map_err(|e| e.to_string()));
    }
}
