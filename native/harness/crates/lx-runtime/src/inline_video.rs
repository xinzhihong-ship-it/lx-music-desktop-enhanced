//! A private request from a local native picture to the script that supplied its page.
//! Only the reference travels to QuickJS. The borrowed answer goes straight to the device,
//! never through ui::press, a snapshot, the HTTP server or the ordinary plugin event log.
use crate::{bus::ui, scripts::Script};
use serde_json::{json, Value};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex, MutexGuard};

type Instance = Arc<AtomicBool>; // The script's closing flag is unique to a particular run.
type SendTo = Arc<dyn Fn(Value) -> bool + Send + Sync>;
type Callback = Arc<dyn Fn(&str, Reply<'_>) + Send + Sync>;

pub enum Reply<'a> {
    Source(&'a str, &'a [u8]),
    Failed,
    Revoked,
}

struct Resolver {
    owner: String,
    instance: Instance,
    domains: Vec<String>,
    send: SendTo,
}
struct Active {
    id: String,
    instance: Instance,
    protected: bool,
    delivered: bool,
    notify: Callback,
    send: SendTo,
}
impl Active {
    fn cancel(self, revoked: bool) {
        if !self.delivered {
            (self.send)(json!({"inline": {"session": self.id, "cancel": true}}));
        }
        if revoked { (self.notify)(&self.id, Reply::Revoked); }
    }
}
struct Registry {
    resolvers: Vec<Resolver>,
    active: Option<Active>,
}
static STATE: Mutex<Registry> = Mutex::new(Registry { resolvers: Vec::new(), active: None });

fn lock() -> MutexGuard<'static, Registry> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn dns(host: &str) -> bool {
    host.len() <= 253 && host.contains('.') && host.split('.').all(|label| {
        !label.is_empty() && label.len() <= 63 && !label.starts_with('-') && !label.ends_with('-')
            && label.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    }) && host.rsplit('.').next().is_some_and(|tld| tld.bytes().any(|c| c.is_ascii_alphabetic())
        && !["local", "localhost", "internal", "lan", "home", "invalid"].contains(&tld))
}

pub(crate) fn register(script: &Script, instance: &Instance, send: impl Fn(Value) -> bool + Send + Sync + 'static) {
    // '*' in fetch permissions is deliberately insufficient for a native media session.
    let domains: Vec<_> = script.domains.iter().map(|d| {
        let name = d.trim();
        name.strip_prefix("*.").unwrap_or(name).to_ascii_lowercase()
    }).filter(|d| dns(d)).collect();
    let mut state = lock();
    if domains.is_empty() || instance.load(Ordering::Acquire) || state.resolvers.iter().any(|p| Arc::ptr_eq(&p.instance, instance)) { return; }
    state.resolvers.push(Resolver { owner: script.id.clone(), instance: instance.clone(), domains, send: Arc::new(send) });
}

pub(crate) fn withdraw(instance: &Instance) {
    let mut state = lock();
    state.resolvers.retain(|p| !Arc::ptr_eq(&p.instance, instance));
    let gone = state.active.take_if(|a| Arc::ptr_eq(instance, &a.instance));
    drop(state);
    if let Some(a) = gone { a.cancel(true); }
}

fn resolver<'a>(state: &'a Registry, page: &str) -> Option<&'a Resolver> {
    let (owner, _) = page.rsplit_once('/')?;
    state.resolvers.iter().find(|p| p.owner == owner && !p.instance.load(Ordering::Acquire))
}
// The host serializes the same (id, args) key as the page cache. An older failed page with
// other arguments must neither disable this one nor grant its caller access to the resolver.
fn checked_page(context: &str) -> Option<String> {
    if context.len() > 65536 { return None; }
    let (page, args): (String, Value) = serde_json::from_str(context).ok()?;
    (page.len() <= 512 && ui::inline_page(&page, &args)).then_some(page)
}
pub fn available(context: &str) -> bool {
    checked_page(context).is_some_and(|page| resolver(&lock(), &page).is_some())
}

/// Only the iOS shell can open a session. A second scene replaces the first.
pub fn open(context: &str, session: &str, reference: &str, protected: bool, notify: impl Fn(&str, Reply<'_>) + Send + Sync + 'static) -> bool {
    if session.len() != 32 || !session.bytes().all(|c| c.is_ascii_hexdigit())
        || !(1..=128).contains(&reference.len()) || !reference.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) { return false; }
    let Some(page) = checked_page(context) else { return false; };
    let mut state = lock();
    let Some(p) = resolver(&state, &page) else { return false; };
    if state.active.as_ref().is_some_and(|a| a.id == session) { return false; }
    let request = Active {
        id: session.into(), instance: p.instance.clone(), protected, delivered: false,
        notify: Arc::new(notify), send: p.send.clone(),
    };
    // The sender only enqueues work; no script or native callback runs under this lock.
    if !(p.send)(json!({"inline": {"session": session, "ref": reference, "protected": protected}})) { return false; }
    let old = state.active.replace(request);
    drop(state);
    if let Some(a) = old { a.cancel(true); }
    true
}

/// Called synchronously from the specific engine's host closure. An answer can be used once.
pub(crate) fn answer(instance: &Instance, session: &str, url: &str, key: &[u8]) {
    let mut state = lock();
    let Some(a) = &mut state.active else { return };
    if a.id != session || a.delivered || !Arc::ptr_eq(instance, &a.instance) || instance.load(Ordering::Acquire) { return; }
    a.delivered = true;
    let ok = !url.is_empty() && url.len() <= 8192 && !url.chars().any(char::is_control)
        && key.len() <= 65536 && a.protected == !key.is_empty();
    let notify = a.notify.clone();
    if !ok { state.active = None; }
    drop(state);
    notify(session, if ok { Reply::Source(url, key) } else { Reply::Failed });
}

/// A queued audio handoff must not pause music after its video was closed or replaced.
pub fn current(session: &str) -> bool {
    lock().active.as_ref().is_some_and(|a| a.id == session && a.delivered && !a.instance.load(Ordering::Acquire))
}

/// Swift checks the URL and sends only the parsed host here, including on each redirect.
pub fn allows(session: &str, host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    if !dns(&host) { return false; }
    let state = lock();
    let Some(a) = &state.active else { return false };
    if a.id != session || !a.delivered || a.instance.load(Ordering::Acquire) { return false; }
    state.resolvers.iter().any(|r| Arc::ptr_eq(&r.instance, &a.instance) && r.domains.iter().any(|d|
        host == *d || host.strip_suffix(d.as_str()).is_some_and(|part| part.ends_with('.'))))
}

pub fn close(session: &str) {
    let gone = lock().active.take_if(|a| a.id == session);
    if let Some(a) = gone { a.cancel(false); }
}
