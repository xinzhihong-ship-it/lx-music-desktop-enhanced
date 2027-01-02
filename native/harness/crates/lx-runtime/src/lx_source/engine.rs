//! One script in its own QuickJS engine. The script has no files, no processes and no modules; it
//! reaches the player only through the numbered calls in `Host::call`.
use super::codec;
use crate::{net, process, Result};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    ffi::{c_char, c_int, c_void, CString},
    sync::{atomic::{AtomicBool, Ordering}, Arc},
    time::{Duration, Instant},
};

/// Script frames may use this much of the thread's stack, which is `STACK`.
const FRAMES: usize = 2 * 1024 * 1024;
pub(crate) const STACK: usize = 6 * 1024 * 1024;
/// A script that computes longer than this without a pause is stopped.
const SLICE: Duration = Duration::from_secs(if cfg!(test) { 4 } else { 8 });
const ANSWER: usize = 16 * 1024 * 1024;
const REQUESTS: usize = 32;

#[repr(C)]
struct Js {
    _private: [u8; 0],
}
#[repr(C)]
struct Out {
    _private: [u8; 0],
}
type HostCall = extern "C" fn(*mut c_void, c_int, *const c_char, usize, *const u8, usize, *mut Out);
type Put = extern "C" fn(*mut c_void, *const c_char, usize);
extern "C" {
    fn lx_js_new(host: HostCall, stop: extern "C" fn(*mut c_void) -> c_int, user: *mut c_void, memory: usize, stack: usize,
        prelude: *const c_char, prelude_len: usize, about: *const c_char, about_len: usize, put: Put, to: *mut c_void) -> *mut Js;
    fn lx_js_free(js: *mut Js);
    fn lx_js_eval(js: *mut Js, code: *const c_char, len: usize, name: *const c_char, put: Put, to: *mut c_void) -> c_int;
    fn lx_js_deliver(js: *mut Js, kind: *const c_char, text: *const c_char, len: usize, bytes: *const u8, bytes_len: usize, put: Put, to: *mut c_void) -> c_int;
    fn lx_js_job(js: *mut Js, put: Put, to: *mut c_void) -> c_int;
    fn lx_js_reply(out: *mut Out, kind: c_int, data: *const u8, len: usize);
    fn lx_js_memory(js: *mut Js) -> usize;
}
extern "C" fn keep_text(to: *mut c_void, text: *const c_char, len: usize) {
    let bytes = unsafe { std::slice::from_raw_parts(text.cast::<u8>(), len) };
    unsafe { *to.cast::<String>() = String::from_utf8_lossy(bytes).into_owned() };
}
unsafe fn part<'a>(data: *const u8, len: usize) -> &'a [u8] {
    if data.is_null() { &[] } else { std::slice::from_raw_parts(data, len) }
}

/// A finished request of the script.
pub(crate) struct Response {
    id: u64,
    result: std::result::Result<net::Answer, String>,
}
enum Given {
    Text(String),
    Bytes(Vec<u8>),
}
struct Host {
    events: VecDeque<Value>,
    timers: Vec<(Instant, u64)>,
    requests: HashMap<u64, Arc<net::RequestStop>>,
    slice: Instant,
    closing: Arc<AtomicBool>,
    /// The only servers it may ask, with those below them. `None` for any.
    domains: Option<Vec<String>>,
    respond: Box<dyn Fn() -> Box<dyn FnOnce(Response) + Send>>,
}
/// Whether this address belongs to one of these servers or those below them.
pub(crate) fn among(domains: &[String], url: &str) -> Result<()> {
    let (host, ..) = net::address_with_http(url.trim(), true)?;
    let host = host.to_ascii_lowercase();
    let own = |d: &String| host == *d || host.strip_suffix(d.as_str()).is_some_and(|rest| rest.ends_with('.'));
    if domains.iter().any(own) { Ok(()) } else { Err(format!("没有访问 {host} 的权限，请把它写进插件清单的 permissions").into()) }
}
/// The servers of a manifest in the form that is compared, or `None` for any.
pub(crate) fn servers(domains: &[String]) -> Option<Vec<String>> {
    let all: Vec<String> = domains.iter().map(|d| d.trim().trim_start_matches("*.").to_ascii_lowercase()).collect();
    (!all.iter().any(|d| d == "*")).then_some(all)
}
impl Host {
    fn allowed(&self, url: &str) -> Result<()> {
        let Some(domains) = &self.domains else { return Ok(()) };
        among(domains, url)
    }
    fn call(&mut self, op: c_int, text: &str, bytes: &[u8]) -> Result<Given> {
        let nothing = || Ok(Given::Text(String::new()));
        match op {
            1 => {
                let (id, time) = text.split_once(':').ok_or("bad timer")?;
                if self.timers.len() >= 2000 {
                    return Err("too many timers".into());
                }
                let time = time.parse::<f64>().unwrap_or(0.).clamp(0., 86_400_000.);
                self.timers.push((Instant::now() + Duration::from_millis(time as u64), id.parse()?));
                nothing()
            }
            2 => {
                let id = text.parse::<u64>()?;
                self.timers.retain(|t| t.1 != id);
                nothing()
            }
            3 => {
                let ask = serde_json::from_str::<Value>(text)?;
                let id = ask["id"].as_u64().ok_or("bad request")?;
                if self.requests.len() >= REQUESTS {
                    return Err("too many requests".into());
                }
                let stop = Arc::new(net::RequestStop::default());
                self.requests.insert(id, stop.clone());
                if let Err(error) = self.allowed(ask["url"].as_str().unwrap_or_default()) {
                    (self.respond)()(Response { id, result: Err(error.to_string()) });
                    return nothing();
                }
                let (body, respond) = (bytes.to_vec(), (self.respond)());
                std::thread::Builder::new().name("lx-source-net".into()).spawn(move || {
                    let result = fetch(&ask, &body, &stop).map_err(|e| e.to_string());
                    respond(Response { id, result });
                })?;
                nothing()
            }
            4 => {
                if let Some(stop) = self.requests.remove(&text.parse::<u64>()?) { stop.cancel(); }
                nothing()
            }
            5 => {
                if self.events.len() < 2000 {
                    self.events.push_back(serde_json::from_str(text)?);
                }
                nothing()
            }
            6 => {
                let size = text.parse::<usize>().ok().filter(|n| *n <= 65536).ok_or("bad size")?;
                let mut out = Vec::with_capacity(size + 32);
                while out.len() < size {
                    out.extend(process::random_bytes::<32>()?);
                }
                out.truncate(size);
                Ok(Given::Bytes(out))
            }
            7 => Ok(Given::Text(crate::catalog::md5_hex(bytes))),
            8 => {
                let mut parts = text.split(':').map(|p| p.to_owned());
                let (mode, key, iv) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
                Ok(Given::Bytes(codec::aes_encrypt(bytes, &mode, &codec::from_text("hex", &key)?, &codec::from_text("hex", &iv)?)?))
            }
            9 => Ok(Given::Bytes(codec::rsa_encrypt(bytes, text)?)),
            10 => Ok(Given::Bytes(codec::inflate(bytes)?)),
            11 => Ok(Given::Bytes(codec::deflate(bytes)?)),
            12 => Ok(Given::Text(codec::to_text(text, bytes)?)),
            13 => {
                let (name, text) = text.split_once(':').ok_or("bad text")?;
                Ok(Given::Bytes(codec::from_text(name, text)?))
            }
            // The bytes are borrowed only for this call. Never put them on the ordinary event queue.
            #[cfg(any(target_os = "ios", test))]
            14 => {
                if let Some((session, url)) = text.split_once('\n') {
                    crate::inline_video::answer(&self.closing, session, url, bytes);
                }
                nothing()
            }
            _ => Err("unknown call".into()),
        }
    }
}
extern "C" fn host_call(user: *mut c_void, op: c_int, text: *const c_char, text_len: usize, bytes: *const u8, bytes_len: usize, out: *mut Out) {
    // The engine runs on one thread and never enters this call twice at once.
    let host = unsafe { &mut *user.cast::<Host>() };
    let given = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let (text, bytes) = unsafe { (part(text.cast(), text_len), part(bytes, bytes_len)) };
        host.call(op, &String::from_utf8_lossy(text), bytes)
    }))
    .unwrap_or_else(|_| Err("the call failed".into()));
    let (kind, data) = match given {
        Ok(Given::Text(s)) => (0, s.into_bytes()),
        Ok(Given::Bytes(b)) => (1, b),
        Err(e) => (2, e.to_string().into_bytes()),
    };
    unsafe { lx_js_reply(out, kind, data.as_ptr(), data.len()) }
}
extern "C" fn host_stop(user: *mut c_void) -> c_int {
    let host = unsafe { &*user.cast::<Host>() };
    (host.closing.load(Ordering::Relaxed) || Instant::now() > host.slice) as c_int
}

fn fetch(ask: &Value, body: &[u8], stop: &net::RequestStop) -> Result<net::Answer> {
    let mut headers = String::new();
    for pair in ask["headers"].as_array().into_iter().flatten() {
        let (Some(name), Some(value)) = (pair[0].as_str(), pair[1].as_str()) else { continue };
        let plain = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b));
        if plain && !value.contains(['\r', '\n', '\0']) && !["content-length", "transfer-encoding", "connection", "host"].contains(&name) {
            headers.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    let method = ask["method"].as_str().unwrap_or("get").to_ascii_uppercase();
    if method.is_empty() || !method.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("bad method".into());
    }
    // Like a browser, but `%` stays as it is.
    let url = ask["url"].as_str().unwrap_or_default().trim();
    let url = url.chars().map(|c| if c.is_ascii_graphic() && c != '\\' { c.to_string() } else { net::encode(&c.to_string()) }).collect::<String>();
    let timeout = ask["timeout"].as_u64().unwrap_or(60_000);
    let mut answer = net::ask_any(&url, &method, &headers, body, timeout as u32, ANSWER, stop)?;
    let packed = answer.headers.iter().find(|(name, _)| name == "content-encoding").map(|h| h.1.to_ascii_lowercase());
    if matches!(packed.as_deref(), Some("gzip" | "x-gzip" | "deflate")) {
        answer.body = codec::inflate(&answer.body)?;
    }
    Ok(answer)
}

pub(crate) struct Engine {
    js: *mut Js,
    /// Boxed: the script engine keeps its address.
    host: Box<Host>,
}
impl Drop for Engine {
    fn drop(&mut self) {
        for stop in self.host.requests.values() { stop.cancel(); }
        unsafe { lx_js_free(self.js) }
    }
}
impl Engine {
    /// `respond` makes the way back for one request. The engine must stay on the thread that made it.
    pub fn new(about: &Value, closing: Arc<AtomicBool>, respond: impl Fn() -> Box<dyn FnOnce(Response) + Send> + 'static) -> Result<Self> {
        // The engine reads one byte past the end and expects a zero there.
        const PRELUDE: &str = concat!(include_str!("prelude.js"), "\0");
        let mut host = Box::new(Host {
            events: VecDeque::new(),
            timers: Vec::new(),
            requests: HashMap::new(),
            slice: Instant::now() + SLICE,
            closing,
            domains: None,
            respond: Box::new(respond),
        });
        let about = about.to_string();
        let mut error = String::new();
        let js = unsafe {
            lx_js_new(host_call, host_stop, (&mut *host as *mut Host).cast(), (crate::limits::SCRIPT_MB.get() as usize) << 20, FRAMES, PRELUDE.as_ptr().cast(), PRELUDE.len() - 1,
                about.as_ptr().cast(), about.len(), keep_text, (&mut error as *mut String).cast())
        };
        if js.is_null() {
            return Err(format!("脚本引擎无法启动：{error}").into());
        }
        Ok(Self { js, host })
    }
    /// Limits its requests to these servers and those below them.
    pub fn only(&mut self, domains: Vec<String>) {
        // `*.example.com` says the same as `example.com`, and `*` means all of them.
        self.host.domains = servers(&domains);
    }
    fn begin(&mut self) {
        self.host.slice = Instant::now() + SLICE;
    }
    fn explain(&self, error: String) -> String {
        if Instant::now() > self.host.slice { "脚本运行时间过长".into() } else { error }
    }
    pub fn run(&mut self, code: &str) -> Result<()> {
        self.begin();
        let code = CString::new(code.replace('\0', ""))?;
        let mut error = String::new();
        let bad = unsafe { lx_js_eval(self.js, code.as_ptr(), code.as_bytes().len(), c"source.js".as_ptr(), keep_text, (&mut error as *mut String).cast()) };
        if bad != 0 { Err(self.explain(error).into()) } else { self.jobs() }
    }
    fn deliver(&mut self, kind: &std::ffi::CStr, text: &str, bytes: Option<&[u8]>) -> Result<()> {
        self.begin();
        let mut error = String::new();
        let (data, size) = bytes.map_or((std::ptr::null(), 0), |b| (b.as_ptr(), b.len()));
        let bad = unsafe { lx_js_deliver(self.js, kind.as_ptr(), text.as_ptr().cast(), text.len(), data, size, keep_text, (&mut error as *mut String).cast()) };
        if bad != 0 { Err(self.explain(error).into()) } else { self.jobs() }
    }
    /// Runs everything that waits for a promise.
    fn jobs(&mut self) -> Result<()> {
        let mut error = String::new();
        loop {
            let ran = unsafe { lx_js_job(self.js, keep_text, (&mut error as *mut String).cast()) };
            if ran == 0 {
                return Ok(());
            }
            if Instant::now() > self.host.slice {
                return Err("脚本运行时间过长".into());
            }
        }
    }
    pub fn ask(&mut self, ask: &Value) -> Result<()> {
        self.deliver(c"ask", &ask.to_string(), None)
    }
    pub fn respond(&mut self, response: Response) -> Result<()> {
        if self.host.requests.remove(&response.id).is_none() {
            return Ok(());
        }
        match response.result {
            Err(error) => self.deliver(c"response", &json!({"id": response.id, "error": error}).to_string(), None),
            Ok(answer) => {
                let mut headers: HashMap<String, Value> = HashMap::new();
                for (name, value) in answer.headers {
                    if name == "set-cookie" {
                        let list = headers.entry(name).or_insert_with(|| json!([]));
                        list.as_array_mut().unwrap().push(value.into());
                    } else {
                        headers.entry(name).and_modify(|v| *v = format!("{}, {value}", v.as_str().unwrap_or_default()).into()).or_insert_with(|| value.clone().into());
                    }
                }
                let text = json!({"id": response.id, "status": answer.status, "reason": answer.reason, "headers": headers}).to_string();
                self.deliver(c"response", &text, Some(&answer.body))
            }
        }
    }
    /// Runs the timers that are due.
    pub fn tick(&mut self) -> Result<()> {
        let now = Instant::now();
        let mut due = self.host.timers.iter().copied().filter(|t| t.0 <= now).collect::<Vec<_>>();
        due.sort();
        for (_, id) in due {
            let before = self.host.timers.len();
            self.host.timers.retain(|t| t.1 != id);
            if self.host.timers.len() < before {
                self.deliver(c"timer", &id.to_string(), None)?;
            }
        }
        Ok(())
    }
    pub fn next_timer(&self) -> Option<Instant> {
        self.host.timers.iter().map(|t| t.0).min()
    }
    pub fn event(&mut self) -> Option<Value> {
        self.host.events.pop_front()
    }
    pub fn memory(&self) -> usize {
        unsafe { lx_js_memory(self.js) }
    }
}
