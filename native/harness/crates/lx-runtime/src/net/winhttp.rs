//! The network through WinHTTP.
use super::*;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use windows_sys::Win32::Networking::WinHttp::*;
struct Handle(*mut c_void);
// WinHTTP lets every thread use a handle, and this one has a single owner.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
/// The last WinHTTP error in words a listener understands.
fn failure() -> io::Error {
    let e = io::Error::last_os_error();
    explain(e.raw_os_error().unwrap_or_default() as u32).unwrap_or(e)
}
fn explain(code: u32) -> Option<io::Error> {
    use io::ErrorKind::*;
    let (kind, words) = match code {
        ERROR_WINHTTP_TIMEOUT => (TimedOut, "连接超时，请稍后再试"),
        ERROR_WINHTTP_NAME_NOT_RESOLVED => (NotConnected, "找不到服务器，请检查网络"),
        ERROR_WINHTTP_CANNOT_CONNECT => (ConnectionRefused, "连不上服务器，请检查网络或代理"),
        ERROR_WINHTTP_CONNECTION_ERROR => (ConnectionReset, "连接中断，请稍后再试"),
        ERROR_WINHTTP_INVALID_SERVER_RESPONSE => (ConnectionReset, "服务器没有正常回应，请稍后再试"),
        ERROR_WINHTTP_SECURE_FAILURE => (InvalidData, "服务器的安全证书无效"),
        ERROR_WINHTTP_OPERATION_CANCELLED => (Interrupted, "请求已取消"),
        _ => return None,
    };
    Some(io::Error::new(kind, words))
}
fn handle(ptr: *mut c_void) -> io::Result<Handle> {
    if ptr.is_null() {
        Err(failure())
    } else {
        Ok(Handle(ptr))
    }
}
fn check(value: i32) -> io::Result<()> {
    if value == 0 {
        Err(failure())
    } else {
        Ok(())
    }
}
/// A session that reaches `host` the way the user wants.
fn open(host: &str, tls: bool) -> io::Result<Handle> {
    start(proxy_for(host), tls)
}
/// The same for reading. Windows keeps the connections of a session for the next request to that server,
/// which saves the greeting: with many small pictures that is most of the time. Whatever changes
/// something on the server gets a connection of its own, as a kept one may turn out to be cut.
fn shared(host: &str, tls: bool) -> io::Result<Arc<Handle>> {
    type Kept = (Option<String>, bool, Instant, Arc<Handle>);
    /// Somebody may change the network settings at any time.
    const FRESH: Duration = Duration::from_secs(60);
    static KEPT: Mutex<Vec<Kept>> = Mutex::new(Vec::new());
    let proxy = proxy_for(host);
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    kept.retain(|k| k.2.elapsed() < FRESH);
    if let Some(k) = kept.iter().find(|k| k.0 == proxy && k.1 == tls) {
        return Ok(k.3.clone());
    }
    let session = Arc::new(start(proxy.clone(), tls)?);
    kept.push((proxy, tls, Instant::now(), session.clone()));
    Ok(session)
}
fn start(proxy: Option<String>, tls: bool) -> io::Result<Handle> {
    let own = proxy.map(|p| wide(&p));
    let kind = match &own {
        Some(_) => WINHTTP_ACCESS_TYPE_NAMED_PROXY,
        None if tls => WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        None => WINHTTP_ACCESS_TYPE_NO_PROXY,
    };
    handle(unsafe { WinHttpOpen(wide("LX-Music-Native/1.0").as_ptr(), kind, own.as_ref().map_or(null(), |p| p.as_ptr()), null(), 0) })
}
fn wide(v: &str) -> Vec<u16> {
    v.encode_utf16().chain([0]).collect()
}
// Drop request before its connection and session.
pub(super) struct Body {
    req: Handle,
    _conn: Handle,
    _session: Arc<Handle>,
    /// What the server still owes, if it said how much there is.
    left: Option<u64>,
}
impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut n = 0;
        unsafe {
            check(WinHttpReadData(
                self.req.0,
                buf.as_mut_ptr().cast(),
                buf.len().min(65536) as u32,
                &mut n,
            ))?
        }
        // WinHTTP calls it the end when a connection is cut.
        if n == 0 && self.left.is_some_and(|l| l > 0) {
            return Err(explain(ERROR_WINHTTP_CONNECTION_ERROR).unwrap_or_else(|| io::ErrorKind::ConnectionReset.into()));
        }
        self.left = self.left.map(|l| l.saturating_sub(n.into()));
        Ok(n as usize)
    }
}
/// The first line and all headers.
fn head(req: &Handle) -> io::Result<String> {
    unsafe {
        let mut bytes = 0;
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_RAW_HEADERS_CRLF, null(), null_mut(), &mut bytes, null_mut());
        let mut buf = vec![0u16; bytes as usize / 2 + 1];
        bytes = (buf.len() * 2) as u32;
        check(WinHttpQueryHeaders(req.0, WINHTTP_QUERY_RAW_HEADERS_CRLF, null(), buf.as_mut_ptr().cast(), &mut bytes, null_mut()))?;
        Ok(String::from_utf16_lossy(&buf[..bytes as usize / 2]))
    }
}
pub(super) fn attempt(url: &str, method: &str, headers: &str, data: &[u8], allow_http: bool, patience: i32) -> Result<Response> {
    let (host, port, path, tls) = address_with_http(url, allow_http)?;
    let size = u32::try_from(data.len())?;
    unsafe {
        let session = if method == "GET" { shared(host, tls)? } else { Arc::new(open(host, tls)?) };
        let conn = handle(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
        let req = handle(WinHttpOpenRequest(
            conn.0,
            wide(method).as_ptr(),
            wide(&path).as_ptr(),
            null(),
            null(),
            null(),
            if tls { WINHTTP_FLAG_SECURE } else { 0 },
        ))?;
        check(WinHttpSetTimeouts(req.0, 5000, 6000, 12000, patience))?;
        let disable = WINHTTP_DISABLE_AUTHENTICATION
            | WINHTTP_DISABLE_COOKIES
            | WINHTTP_DISABLE_REDIRECTS;
        check(WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&disable as *const u32).cast(),
            4,
        ))?;
        check(WinHttpSendRequest(
            req.0,
            wide(headers).as_ptr(),
            headers.encode_utf16().count() as u32,
            if data.is_empty() {
                null()
            } else {
                data.as_ptr().cast()
            },
            size,
            size,
            0,
        ))?;
        check(WinHttpReceiveResponse(req.0, null_mut()))?;
        let head = head(&req)?;
        let status = head.split(' ').nth(1).ok_or("服务器没有返回状态")?.trim().parse()?;
        let mut response = Response::new(status, &head, Body { req, _conn: conn, _session: session, left: None });
        response.body.left = response.len().filter(|_| method != "HEAD" && !matches!(status, 204 | 304) && response.header("transfer-encoding").is_none());
        Ok(response)
    }
}
/// Client web socket. One thread may receive while another sends.
pub(crate) struct Socket {
    socket: *mut c_void,
    closed: std::sync::atomic::AtomicBool,
    _conn: Handle,
    _session: Handle,
}
// WinHTTP handles are free-threaded.
unsafe impl Send for Socket {}
unsafe impl Sync for Socket {}
impl Drop for Socket {
    fn drop(&mut self) {
        self.close();
    }
}
impl Socket {
    /// `url` uses http or https; `allow_http` permits unencrypted servers the user typed in.
    pub fn connect(url: &str, headers: &str, allow_http: bool) -> Result<Self> {
        let (host, port, path, tls) = address_with_http(url, allow_http)?;
        unsafe {
            let session = open(host, tls)?;
            check(WinHttpSetTimeouts(session.0, 5000, 6000, 12000, 12000))?;
            let conn = handle(WinHttpConnect(session.0, wide(host).as_ptr(), port, 0))?;
            let req = handle(WinHttpOpenRequest(
                conn.0,
                wide("GET").as_ptr(),
                wide(&path).as_ptr(),
                null(),
                null(),
                null(),
                if tls { WINHTTP_FLAG_SECURE } else { 0 },
            ))?;
            check(WinHttpSetOption(req.0, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET, null(), 0))?;
            check(WinHttpSendRequest(req.0, wide(headers).as_ptr(), headers.encode_utf16().count() as u32, null(), 0, 0, 0))?;
            check(WinHttpReceiveResponse(req.0, null_mut()))?;
            let socket = WinHttpWebSocketCompleteUpgrade(req.0, 0);
            if socket.is_null() {
                return Err("服务器拒绝了实时连接".into());
            }
            Ok(Self { socket, closed: Default::default(), _conn: conn, _session: session })
        }
    }
    pub fn send(&self, data: &[u8], text: bool) -> Result<()> {
        if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("连接已关闭".into());
        }
        let kind = if text { WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE } else { WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE };
        let code = unsafe { WinHttpWebSocketSend(self.socket, kind, data.as_ptr().cast(), u32::try_from(data.len())?) };
        if code == 0 { Ok(()) } else { Err(explain(code).unwrap_or_else(|| io::Error::from_raw_os_error(code as i32)).into()) }
    }
    /// Windows keeps the connection alive itself.
    pub fn ping(&self) -> Result<()> {
        Ok(())
    }
    /// Next whole message; `None` once the server has closed the connection.
    pub fn receive(&self, limit: usize) -> Result<Option<Vec<u8>>> {
        let mut out = Vec::new();
        let mut buf = vec![0u8; 16384];
        loop {
            if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
                return Ok(None);
            }
            let (mut n, mut kind) = (0, 0);
            let code = unsafe {
                WinHttpWebSocketReceive(self.socket, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n, &mut kind)
            };
            if code != 0 {
                return Err(explain(code).unwrap_or_else(|| io::Error::from_raw_os_error(code as i32)).into());
            }
            if kind == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
                return Ok(None);
            }
            out.extend_from_slice(&buf[..n as usize]);
            if out.len() > limit {
                return Err("实时消息过大".into());
            }
            if kind == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE || kind == WINHTTP_WEB_SOCKET_BINARY_MESSAGE_BUFFER_TYPE {
                return Ok(Some(out));
            }
        }
    }
    /// Code the server closed with; 1006 when it did not say.
    pub fn close_code(&self) -> u16 {
        let (mut code, mut reason, mut n) = (0, [0u8; 128], 0);
        let ok = !self.closed.load(std::sync::atomic::Ordering::SeqCst)
            && unsafe { WinHttpWebSocketQueryCloseStatus(self.socket, &mut code, reason.as_mut_ptr().cast(), 123, &mut n) } == 0;
        if ok { code } else { 1006 }
    }
    /// Ends a pending `receive` in another thread too.
    pub fn close(&self) {
        if !self.closed.swap(true, std::sync::atomic::Ordering::SeqCst) {
            unsafe {
                WinHttpCloseHandle(self.socket);
            }
        }
    }
}
