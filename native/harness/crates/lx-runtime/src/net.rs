//! Synchronous HTTPS used only on workers. The platform part owns certificate validation, DNS,
//! proxy discovery and I/O timeouts. Never share cookies or log a signed URL.
use crate::Result;
use std::io::{self, Read};

pub(crate) fn address_with_http(url: &str, allow_http: bool) -> Result<(&str, u16, String, bool)> {
    if url.len() > 8192
        || url
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
    {
        return Err("无效的音乐地址".into());
    }
    let secure = url.starts_with("https://");
    let raw = url
        .strip_prefix("https://")
        .or_else(|| (allow_http || cfg!(test)).then(|| url.strip_prefix("http://")).flatten())
        .ok_or("只支持 HTTPS 地址")?;
    let end = raw.find(['/', '?', '#']).unwrap_or(raw.len());
    let authority = &raw[..end];
    let default_port = if secure { 443 } else { 80 };
    let (host, port) = match authority.split_once(':') {
        Some((name, n)) => (name, n.parse::<u16>()?),
        None => (authority, default_port),
    };
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        || port == 0
        || (!secure && !allow_http && host != "127.0.0.1")
    {
        return Err("无效的服务器地址".into());
    }
    let target = raw[end..].split('#').next().unwrap_or("");
    let path = if target.starts_with('/') {
        target.to_owned()
    } else {
        format!("/{target}")
    };
    Ok((host, port, path, secure))
}

pub(crate) fn address(url: &str) -> Result<(&str, u16, String, bool)> {
    address_with_http(url, false)
}

/// The user's own proxy, `host:port`. Empty leaves the choice to the system.
static PROXY: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());
/// Takes `host:port`, also with `http://` in front. Empty for none.
pub fn set_proxy(proxy: &str) -> Result<()> {
    let proxy = tidy_proxy(proxy)?;
    *PROXY.write().unwrap_or_else(|e| e.into_inner()) = proxy;
    Ok(())
}
pub fn tidy_proxy(proxy: &str) -> Result<String> {
    let text = proxy.trim().trim_end_matches('/');
    if text.is_empty() {
        return Ok(String::new());
    }
    let bare = text.strip_prefix("http://").unwrap_or(text);
    let (host, port) = bare.rsplit_once(':').ok_or("代理地址的格式是「主机:端口」，例如 127.0.0.1:7890")?;
    if text.contains("://") && bare.len() == text.len() {
        return Err("只支持 HTTP 代理".into());
    }
    let fine = !host.is_empty() && host.len() < 254 && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    match port.parse::<u16>() {
        Ok(port) if fine && port > 0 => Ok(format!("{host}:{port}")),
        _ => Err("代理地址的格式是「主机:端口」，例如 127.0.0.1:7890".into()),
    }
}
/// The user's proxy for this server. Whatever is in the same network is reached directly.
pub(crate) fn proxy_for(host: &str) -> Option<String> {
    let proxy = PROXY.read().unwrap_or_else(|e| e.into_inner()).clone();
    (!proxy.is_empty() && !near(host)).then_some(proxy)
}
pub(crate) fn near(host: &str) -> bool {
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified(),
        Err(_) => !host.contains('.') || host.ends_with(".local") || host.ends_with(".lan"),
    }
}
#[test]
fn addresses_at_home_are_known() {
    for (ip, home) in [("127.0.0.1", true), ("10.1.2.3", true), ("169.254.169.254", true), ("::1", true), ("fd12::1", true), ("fe80::1", true), ("::ffff:192.168.1.2", true), ("1.1.1.1", false), ("2606:4700::1111", false)] {
        assert_eq!(at_home(ip.parse().unwrap()), home, "{ip}");
    }
    assert!(outside("https://192.168.1.1/a.jpg").is_err() && outside("https://localhost/a.jpg").is_err() && outside("https://nas.local/a.jpg").is_err());
}
#[test]
fn a_proxy_is_checked_and_not_used_at_home() {
    for (text, want) in [(" 127.0.0.1:7890 ", "127.0.0.1:7890"), ("http://proxy.example:80/", "proxy.example:80"), ("", "")] {
        assert_eq!(tidy_proxy(text).unwrap(), want);
    }
    for bad in ["127.0.0.1", "a:0", "a:99999", ":80", "socks5://a:1", "a b:1", "a\r\n:1"] {
        assert!(tidy_proxy(bad).is_err(), "{bad}");
    }
    for (host, home) in [("127.0.0.1", true), ("192.168.1.9", true), ("localhost", true), ("nas.local", true), ("8.8.8.8", false), ("music.163.com", false)] {
        assert_eq!(near(host), home, "{host}");
    }
}

/// Undoes `encode`. Anything malformed stays as it is.
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}
pub(crate) fn encode(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for c in s.bytes() {
        if c.is_ascii_alphanumeric() || b"-_.~".contains(&c) {
            out.push(c as char)
        } else {
            write!(&mut out, "%{c:02X}").unwrap()
        }
    }
    out
}
pub(crate) fn secure(url: &str) -> String {
    // These pictures of Kuwo lie on servers whose certificate only fits the shorter name.
    if url.contains(".kwcdn.kuwo.cn/") {
        return secure(&url.replacen(".kwcdn.kuwo.cn/", ".kuwo.cn/", 1));
    }
    if let Some(rest) = url.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        url.to_owned()
    }
}

pub(crate) struct DavReply {
    pub status: u16,
    pub body: Vec<u8>,
    pub etag: String,
}
/// An answer together with what the server asks to remember.
pub(crate) struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    pub cookies: Vec<String>,
    pub location: String,
}
/// An answer with everything a custom source may look at. Header names are in lower case.
pub(crate) struct Answer {
    pub status: u16,
    pub reason: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl Reply {
    pub fn json(&self) -> Result<serde_json::Value> {
        serde_json::from_slice(&self.body).map_err(|_| match self.status {
            200..=299 => "平台返回的资料无法读取".into(),
            status => format!("平台没有接受这次请求（HTTP {status}），请稍后再试").into(),
        })
    }
}

/// Windows brings certificates, proxies and TLS along. `portable-net` uses the other way there too,
/// so that it can be tried without another computer.
#[cfg(all(windows, not(feature = "portable-net")))]
#[path = "net/winhttp.rs"]
mod platform;
#[cfg(any(not(windows), feature = "portable-net"))]
#[path = "net/portable.rs"]
mod platform;
use platform::attempt;
pub(crate) use platform::Socket;

/// An answer whose body is still to be read.
pub(crate) struct Response {
    pub status: u16,
    reason: String,
    /// Names are in lower case.
    headers: Vec<(String, String)>,
    body: platform::Body,
}
impl Read for Response {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.body.read(buf)
    }
}
impl Response {
    /// `head`: the first line and all headers.
    fn new(status: u16, head: &str, body: platform::Body) -> Self {
        let mut lines = head.lines();
        let reason = lines.next().and_then(|l| l.splitn(3, ' ').nth(2)).unwrap_or_default().trim().to_owned();
        let headers = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned())).collect();
        Self { status, reason, headers, body }
    }
    pub(crate) fn header(&self, name: &str) -> Option<String> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
    }
    fn set_cookies(&self) -> Vec<String> {
        self.headers.iter().filter(|(k, _)| k == "set-cookie").map(|(_, v)| v.clone()).collect()
    }
    pub fn len(&self) -> Option<u64> {
        self.header("content-length")?.parse().ok()
    }
    pub fn range(&self) -> Option<String> {
        self.header("content-range")
    }
    pub fn validator(&self) -> Option<String> {
        self.header("etag")
            .filter(|s| s.starts_with('"'))
            .or_else(|| self.header("last-modified"))
            .filter(|s| s.len() <= 256 && s.bytes().all(|c| (32..127).contains(&c)))
    }
    pub fn mime(&self) -> String {
        self.header("content-type").unwrap_or_default().to_lowercase()
    }
}
pub(crate) fn request_ex(url: &str, method: &str, headers: &str, data: &[u8], allow_http: bool) -> Result<Response> {
    request_within(url, method, headers, data, allow_http, 12000)
}
/// Reading again is harmless, so a dropped connection gets one more try. Anything else is sent once.
fn request_within(url: &str, method: &str, headers: &str, data: &[u8], allow_http: bool, patience: i32) -> Result<Response> {
    patiently(method, &[300], || attempt(url, method, headers, data, allow_http, patience))
}
/// Does it once more after each of these milliseconds, as long as the connection is dropped.
fn patiently<T>(method: &str, waits: &[u64], work: impl Fn() -> Result<T>) -> Result<T> {
    let dropped = |e: &Box<dyn std::error::Error>| e.downcast_ref::<io::Error>().is_some_and(|e| e.kind() == io::ErrorKind::ConnectionReset);
    for wait in waits {
        match work() {
            Err(e) if method == "GET" && dropped(&e) => std::thread::sleep(std::time::Duration::from_millis(*wait)),
            other => return other,
        }
    }
    work()
}
pub(crate) fn request(url: &str, method: &str, headers: &str, data: &[u8]) -> Result<Response> {
    request_ex(url, method, headers, data, false)
}
/// Whole answer with any status, for login calls that need the cookies or an error body.
pub(crate) fn exchange(url: &str, method: &str, headers: &str, body: &[u8], limit: usize) -> Result<Reply> {
    let r = request(url, method, headers, body)?;
    let (status, cookies, location) = (r.status, r.set_cookies(), r.header("location"));
    let mut out = Vec::new();
    r.take(limit as u64 + 1).read_to_end(&mut out)?;
    if out.len() > limit {
        return Err("平台响应过大".into());
    }
    Ok(Reply { status, body: out, cookies, location: location.unwrap_or_default() })
}

/// A request of a custom source: any server, plain http too, no redirects.
pub(crate) fn ask_any(url: &str, method: &str, headers: &str, body: &[u8], patience: u32, limit: usize) -> Result<Answer> {
    // Proxies drop a connection now and then, sometimes in the middle of an answer. A song should not fail for that.
    patiently(method, &[300, 1000, 2000], || {
        let r = attempt(url, method, headers, body, true, patience.clamp(1000, 60_000) as i32)?;
        let (status, reason, headers) = (r.status, r.reason.clone(), r.headers.clone());
        let mut out = Vec::new();
        r.take(limit as u64 + 1).read_to_end(&mut out)?;
        if out.len() > limit {
            return Err("响应过大".into());
        }
        Ok(Answer { status, reason, headers, body: out })
    })
}

pub(crate) fn catalog_fetch(
    url: &str,
    method: &str,
    extra_headers: &str,
    body: &[u8],
    limit: usize,
) -> Result<Vec<u8>> {
    let allow_http = url.starts_with("http://mobilecdn.kugou.com/")
        || url.starts_with("http://mobilecdnbj.kugou.com/")
        || url.starts_with("http://m.comment.service.kugou.com/")
        || url.starts_with("http://www2.kugou.kugou.com/")
        || url.starts_with("http://kbangserver.kuwo.cn/");
    let mut hdrs = String::from("Accept: application/json, text/plain, */*\r\n");
    hdrs.push_str(extra_headers);
    let resp = request_ex(url, method, &hdrs, body, allow_http)?;
    if resp.status != 200 || resp.len().is_some_and(|n| n > limit as u64) {
        return Err(format!("平台接口返回 HTTP {}", resp.status).into());
    }
    let mut out = Vec::new();
    resp.take(limit as u64 + 1).read_to_end(&mut out)?;
    if out.len() > limit {
        return Err("平台响应过大".into());
    }
    Ok(out)
}
pub(crate) fn get_media(url: &str, resume: Option<(u64, &str)>, allow_http: bool) -> Result<Response> {
    let accept = if url.starts_with("https://api.github.com/repos/") { "application/vnd.github.raw+json" } else { "*/*" };
    let mut headers = format!("Accept: {accept}\r\n");
    if let Some((n, tag)) = resume {
        if tag.is_empty() || tag.len() > 256 || !tag.bytes().all(|c| (32..127).contains(&c)) {
            return Err("无效的续传标记".into());
        }
        headers.push_str(&format!("Range: bytes={n}-\r\nIf-Range: {tag}\r\n"))
    }
    follow(url, &headers, allow_http)
}
/// Some bytes of a song on any server. Servers may answer with all of it.
pub(crate) fn get_part(url: &str, from: u64, count: u64) -> Result<Response> {
    follow(url, &format!("Accept: */*\r\nRange: bytes={from}-{}\r\n", from + count - 1), true)
}
pub(crate) fn follow(url: &str, headers: &str, allow_http: bool) -> Result<Response> {
    follow_where(url, headers, allow_http, |_| Ok(()))
}
/// `fine` is asked about every address on the way.
fn follow_where(url: &str, headers: &str, allow_http: bool, fine: impl Fn(&str) -> Result<()>) -> Result<Response> {
    let mut next = url.to_owned();
    for _ in 0..6 {
        fine(&next)?;
        let response = request_ex(&next, "GET", headers, &[], allow_http)?;
        match response.status {
            200 | 206 => return Ok(response),
            301 | 302 | 303 | 307 | 308 => {
                let loc = response
                    .header("location")
                    .ok_or("缺少重定向地址")?;
                next = if let Some(rest) = loc.strip_prefix("//") {
                    format!("https://{rest}")
                } else if loc.starts_with('/') {
                    let (host, port, _, tls) = address_with_http(&next, allow_http)?;
                    format!(
                        "{}://{host}:{port}{loc}",
                        if tls { "https" } else { "http" }
                    )
                } else if allow_http {
                    loc
                } else {
                    secure(&loc)
                };
            }
            n => return Err(format!("服务器返回 HTTP {n}").into()),
        }
    }
    Err("重定向次数过多".into())
}
/// One WebDAV request; the caller judges the status. The user may have typed an http address.
pub(crate) fn dav(url: &str, method: &str, headers: &str, body: &[u8], limit: usize) -> Result<DavReply> {
    let r = request_ex(url, method, headers, body, true)?;
    let (status, etag) = (r.status, r.header("etag").unwrap_or_default());
    let mut out = Vec::new();
    r.take(limit as u64 + 1).read_to_end(&mut out)?;
    if out.len() > limit {
        return Err("云端文件超过大小限制".into());
    }
    Ok(DavReply { status, body: out, etag })
}
pub(crate) fn webdav(
    url: &str,
    user: &str,
    pass: &str,
    body: Option<&[u8]>,
    limit: usize,
) -> Result<Vec<u8>> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if user.contains(':') || (user.is_empty() && !pass.is_empty()) {
        return Err("无效的 WebDAV 用户名".into());
    }
    let mut headers = if user.is_empty() {
        String::new()
    } else {
        format!(
            "Authorization: Basic {}\r\n",
            STANDARD.encode(format!("{user}:{pass}"))
        )
    };
    let method = if body.is_some() {
        headers
            .push_str("Content-Type: application/json; charset=utf-8\r\nIf-None-Match: *\r\n");
        "PUT"
    } else {
        "GET"
    };
    let r = request(url, method, &headers, body.unwrap_or_default())?;
    match r.status {
        412 => return Err("云端已存在同名文件，请更换文件名".into()),
        200 | 201 | 204 if body.is_some() => return Ok(Vec::new()),
        200 if body.is_none() => {}
        code => return Err(format!("WebDAV 返回 HTTP {code}").into()),
    }
    let mut out = Vec::new();
    r.take(limit as u64 + 1).read_to_end(&mut out)?;
    if out.len() > limit {
        return Err("云端备份超过大小限制".into());
    }
    Ok(out)
}
pub(crate) fn get(url: &str) -> Result<Response> {
    follow(url, "Accept: */*\r\n", false)
}
pub(crate) fn bytes(url: &str, limit: usize) -> Result<Vec<u8>> {
    whole(get(url)?, limit)
}
/// The same for an address a page has named: nothing is asked in the network of the user, wherever the servers send us.
pub(crate) fn bytes_outside(url: &str, limit: usize) -> Result<Vec<u8>> {
    whole(follow_where(url, "Accept: */*\r\n", false, outside)?, limit)
}
fn outside(url: &str) -> Result<()> {
    use std::net::ToSocketAddrs;
    let (host, port, ..) = address(url)?;
    // Behind a proxy it is the proxy that looks for the server.
    let home = near(host) || proxy_for(host).is_none() && (host, port).to_socket_addrs()?.any(|a| at_home(a.ip()));
    if home { Err("地址在本地网络里".into()) } else { Ok(()) }
}
fn at_home(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ip) => near(&ip.to_string()),
        std::net::IpAddr::V6(ip) => match ip.to_ipv4_mapped() {
            Some(ip) => near(&ip.to_string()),
            None => ip.is_loopback() || ip.is_unspecified() || ip.segments()[0] & 0xfe00 == 0xfc00 || ip.segments()[0] & 0xffc0 == 0xfe80,
        },
    }
}
fn whole(response: Response, limit: usize) -> Result<Vec<u8>> {
    if response.status != 200 || response.len().is_some_and(|n| n > limit as u64) {
        return Err("响应不完整或过大".into());
    }
    let mut out = Vec::new();
    response.take(limit as u64 + 1).read_to_end(&mut out)?;
    if out.len() > limit {
        return Err("响应过大".into());
    }
    Ok(out)
}

#[test]
fn url_safety() {
    assert!(address("http://example.com/song").is_err());
    assert!(address("https://user:secret@example.com").is_err());
    assert!(address("https://example.com/\r\nHeader").is_err());
    assert_eq!(
        address("https://audio.test:8443?key=x#value").unwrap(),
        ("audio.test", 8443, "/?key=x".into(), true)
    );
    assert_eq!(encode("甲 &?"), "%E7%94%B2%20%26%3F");
}

#[cfg(test)]
#[test]
fn a_dropped_connection_is_tried_again() -> Result<()> {
    use std::{io::BufRead, io::Write, net::TcpListener};
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/", listener.local_addr()?);
    // Garbage, half an answer, then a real one; later garbage for a POST, which must not be repeated.
    let server = std::thread::spawn(move || {
        for reply in ["what?\r\n\r\n", "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\nhalf", "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok", "what?\r\n\r\n"] {
            let (mut conn, _) = listener.accept().unwrap();
            let lines = std::io::BufReader::new(&conn).lines().map_while(|l| l.ok()).take_while(|l| !l.is_empty()).count();
            assert!(lines > 0);
            conn.write_all(reply.as_bytes()).unwrap();
        }
        listener.set_nonblocking(true).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(700));
        assert!(listener.accept().is_err(), "a POST was sent twice");
    });
    assert_eq!(ask_any(&url, "GET", "", &[], 5000, 64)?.body, b"ok");
    let e = ask_any(&url, "POST", "", &[], 5000, 64).err().unwrap().to_string();
    assert!(e.contains("服务器没有正常回应"), "{e}");
    server.join().unwrap();
    Ok(())
}

#[cfg(test)]
#[test]
fn dav_read_create_only_and_conflict() -> Result<()> {
    use std::{io::BufRead, io::Write, net::TcpListener};
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/playlists.json", listener.local_addr()?);
    let server = std::thread::spawn(move || {
        for i in 0..3 {
            let (mut conn, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(&conn);
            let headers = reader
                .by_ref()
                .lines()
                .map_while(|line| line.ok())
                .take_while(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();
            assert!(headers.contains("authorization: basic ytpi"));
            if i != 0 {
                assert!(
                    headers.starts_with("put /playlists.json ")
                        && headers.contains("if-none-match: *")
                );
                let mut buf = [0; 2];
                reader.read_exact(&mut buf).unwrap();
                assert_eq!(&buf, b"{}");
            } else {
                assert!(headers.starts_with("get /playlists.json "))
            }
            let status = ["200 OK", "201 Created", "412 Precondition Failed"][i];
            write!(
                conn,
                "HTTP/1.1 {status}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            )
            .unwrap();
        }
    });
    assert_eq!(webdav(&url, "a", "b", None, 512)?, b"{}");
    webdav(&url, "a", "b", Some(b"{}"), 512)?;
    assert!(webdav(&url, "a", "b", Some(b"{}"), 512).is_err());
    server.join().unwrap();
    Ok(())
}
