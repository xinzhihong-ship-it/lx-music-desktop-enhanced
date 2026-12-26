//! Accounts of the music platforms: QR or cookie login, encrypted sessions, the account's own
//! playlists, daily recommendations and adding or removing songs. Protocols follow the original
//! `src/main/modules/account`. Sessions stay in this module; views never contain a credential.
mod bili;
mod crypto;
mod kg;
mod mqtt;
mod qs;
mod similar;
mod tx;
mod wy;

use crate::{catalog, library::Song, net, secret, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard, RwLock,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub use similar::similar_songs;
/// Addresses of covers by the hashes of Kugou's songs. No account is needed. Blocks.
pub(crate) fn kugou_covers(hashes: &[&str]) -> Result<Vec<(String, String)>> {
    kg::covers(hashes)
}
/// Body of a request to NetEase's `eapi` addresses that needs no account.
pub(crate) fn netease_form(path: &str, value: &Value) -> String {
    crypto::eapi(path, value)
}
/// A `weapi` request to NetEase without an account.
pub(crate) fn netease_web(path: &str, value: &Value, trouble: &str) -> Result<Value> {
    wy::weapi(path, value, &Cookies::new(), trouble)
}

const LIMIT: usize = 16 * 1024 * 1024;
const WEB_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
/// Same order as the original account list.
pub const PLATFORMS: [(&str, &str); 5] = [("tx", "QQ音乐"), ("wy", "网易云"), ("kg", "酷狗"), ("bili", "哔哩哔哩"), ("qs", "汽水音乐")];

type Cookies = BTreeMap<String, String>;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Session {
    cookies: Cookies,
    user: String,
    token: String,
    /// QQ Music separates WeChat (1) from QQ (2) logins.
    #[serde(default)]
    kind: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    pub source: String,
    pub nickname: String,
    pub avatar: String,
}

#[derive(Clone, Debug, Default)]
pub struct Playlist {
    pub id: String,
    /// Directory number used by QQ Music and Kugou for changes.
    pub dir: String,
    pub name: String,
    pub author: String,
    pub cover: String,
    pub count: u64,
    pub editable: bool,
}

struct Login {
    account: Account,
    session: Session,
}
enum Code {
    Text(String),
    Image(Vec<u8>),
}
enum Step {
    Waiting,
    Scanned,
    Expired,
    Failed(String),
    Done(Box<Login>),
}
trait Scan: Send {
    fn code(&self) -> Code;
    fn poll(&mut self) -> Result<Step>;
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}
/// Platforms mix numbers and strings freely.
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn first(v: &Value, keys: &[&str]) -> String {
    keys.iter().map(|k| text(&v[*k])).find(|s| !s.is_empty()).unwrap_or_default()
}
fn count(v: &Value) -> u64 {
    catalog::number(v).unwrap_or_default()
}
fn cookies(raw: &str) -> Cookies {
    const ATTRIBUTES: [&str; 7] = ["path", "domain", "expires", "max-age", "samesite", "secure", "httponly"];
    raw.trim()
        .trim_start_matches("Cookie:")
        .split(['\n', '\r', ';'])
        .filter_map(|part| part.split_once('='))
        .map(|(k, v)| (k.trim(), v.trim()))
        .filter(|(k, v)| {
            !k.is_empty()
                && !ATTRIBUTES.contains(&k.to_ascii_lowercase().as_str())
                // Values end up in a request header.
                && !k.chars().chain(v.chars()).any(char::is_control)
        })
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}
fn received(list: &[String]) -> Cookies {
    list.iter().flat_map(|v| cookies(v.split(';').next().unwrap_or_default())).collect()
}
fn cookie_line(jar: &Cookies) -> String {
    if jar.is_empty() {
        return String::new();
    }
    let all = jar.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
    format!("Cookie: {all}\r\n")
}
fn headers(agent: &str, referer: &str, jar: &Cookies) -> String {
    format!("User-Agent: {agent}\r\nReferer: {referer}\r\n{}", cookie_line(jar))
}
const FORM: &str = "Content-Type: application/x-www-form-urlencoded\r\n";
const JSON: &str = "Content-Type: application/json\r\n";

/// A song that remembers its entry in the platform playlist, as the original does.
fn tagged(song: Song, entry: &str) -> Option<Song> {
    if entry.is_empty() {
        return Some(song);
    }
    let mut info = song.info().ok()?;
    info["meta"]["accountTrackId"] = entry.into();
    Song::from_info(info).ok()
}
fn meta(song: &Song, source: &str) -> Result<Value> {
    let info = song.info()?;
    if info["source"] != source {
        return Err("歌曲来源与目标平台不一致".into());
    }
    Ok(info["meta"].clone())
}

/// What a write that may or may not have reached the server means for the user.
fn unclear(error: &str) -> bool {
    ["超时", "timed out", "os error 12", "找不到服务器", "连不上", "没有正常回应", "连接", "HTTP 5", "缺少", "无法读取"].iter().any(|s| error.contains(s))
}
/// Re-read the playlist to find out whether a change arrived. Kugou serves stale lists for a while.
fn confirm(mut check: impl FnMut() -> Result<bool>) -> Result<()> {
    let mut problem = None;
    for delay in [0, 400, 1000] {
        std::thread::sleep(Duration::from_millis(delay));
        match check() {
            Ok(true) => return Ok(()),
            Ok(false) => problem = None,
            Err(e) => problem = Some(e.to_string()),
        }
    }
    Err(match problem {
        Some(e) => format!("结果待确认：无法重新读取歌单（{e}）").into(),
        None => "结果待确认：请刷新歌单核对云端状态".into(),
    })
}

fn begin(source: &str, wechat: bool) -> Result<Box<dyn Scan>> {
    match source {
        "wy" => wy::scan(),
        "tx" if wechat => tx::scan_wechat(),
        "tx" => tx::scan_qq(),
        "kg" => kg::scan(),
        "bili" => bili::scan(),
        "qs" => qs::scan(),
        _ => Err("该平台不支持账号登录".into()),
    }
}
fn by_cookie(source: &str, raw: &str) -> Result<Login> {
    let jar = cookies(raw);
    if jar.is_empty() {
        return Err("Cookie 格式无效，应类似 名称=值; 名称=值".into());
    }
    match source {
        "wy" => wy::login(jar),
        "tx" => tx::login(jar),
        "kg" => kg::login(jar),
        "bili" => bili::login(jar),
        "qs" => qs::login(jar),
        _ => Err("该平台不支持账号登录".into()),
    }
}
fn playlists(source: &str, s: &Session) -> Result<Vec<Playlist>> {
    match source {
        "wy" => wy::playlists(s),
        "tx" => tx::playlists(s),
        "kg" => kg::playlists(s),
        "qs" => qs::playlists(s),
        _ => bili::playlists(s),
    }
}

/// The signed-in session other parts of the player may use, such as Bilibili streams.
fn shared() -> &'static RwLock<BTreeMap<String, Session>> {
    static SESSIONS: RwLock<BTreeMap<String, Session>> = RwLock::new(BTreeMap::new());
    &SESSIONS
}
pub(crate) fn session(source: &str) -> Option<Session> {
    shared().read().ok()?.get(source).cloned()
}
/// Cookies of the signed-in account, empty without one.
pub(crate) fn shared_kugou(link: &str) -> Result<catalog::Shared> {
    kg::shared(link)
}
pub(crate) fn cookie_of(source: &str) -> Vec<(String, String)> {
    session(source).map(|s| s.cookies.into_iter().collect()).unwrap_or_default()
}

#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    #[serde(flatten)]
    account: Account,
    session: String,
}
#[derive(Default, Serialize, Deserialize)]
struct File {
    accounts: Vec<Saved>,
    #[serde(default)]
    selected: String,
}
#[derive(Clone, Debug, Default)]
pub struct Lists {
    pub items: Vec<Playlist>,
    pub loading: bool,
    pub loaded: bool,
    pub error: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Stage {
    #[default]
    Starting,
    Waiting,
    Scanned,
    Expired,
    Failed(String),
    Done(String),
}
#[derive(Clone)]
pub struct Scanning {
    pub source: String,
    pub wechat: bool,
    /// False for a pasted cookie.
    pub scan: bool,
    pub stage: Stage,
    pub image: Option<Arc<image::RgbaImage>>,
    run: u64,
}
#[derive(Clone)]
pub struct View {
    pub accounts: Vec<(Account, Lists)>,
    pub selected: String,
    pub login: Option<Scanning>,
}
#[derive(Default)]
struct Inner {
    file: File,
    lists: BTreeMap<String, Lists>,
    login: Option<Scanning>,
}
struct Shared {
    path: PathBuf,
    state: Mutex<Inner>,
    run: AtomicU64,
}
/// Everything the account plugin owns. Dropping the last handle ends a pending login.
#[derive(Clone)]
pub struct Accounts(Arc<Shared>);

fn picture(code: Code) -> Result<image::RgbaImage> {
    match code {
        Code::Image(raw) => Ok(image::load_from_memory(&raw)?.to_rgba8()),
        Code::Text(content) => {
            let qr = qrcodegen::QrCode::encode_text(&content, qrcodegen::QrCodeEcc::Medium)
                .map_err(|_| "二维码内容过长")?;
            const SCALE: i32 = 8;
            const BORDER: i32 = 2;
            let side = ((qr.size() + BORDER * 2) * SCALE) as u32;
            Ok(image::RgbaImage::from_fn(side, side, |x, y| {
                let dark = qr.get_module(x as i32 / SCALE - BORDER, y as i32 / SCALE - BORDER);
                image::Rgba(if dark { [0, 0, 0, 255] } else { [255; 4] })
            }))
        }
    }
}

impl Accounts {
    pub fn open(path: PathBuf) -> Self {
        let file: File =
            std::fs::read(&path).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
        let me = Self(Arc::new(Shared {
            path,
            state: Mutex::new(Inner { file, ..Default::default() }),
            run: AtomicU64::new(1),
        }));
        me.publish(&me.lock());
        me
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn publish(&self, state: &Inner) {
        let mut map = BTreeMap::new();
        for saved in &state.file.accounts {
            if let Ok(session) = serde_json::from_str::<Session>(&secret::open(&saved.session)) {
                map.entry(saved.account.source.clone()).or_insert(session);
            }
        }
        if let Ok(mut all) = shared().write() {
            *all = map;
        }
    }
    /// Forget the sessions in memory when the plugin is switched off; the file stays.
    pub fn close(&self) {
        self.cancel();
        if let Ok(mut all) = shared().write() {
            all.clear();
        }
    }
    fn save(&self, state: &Inner) -> Result<()> {
        secret::write_private(&self.0.path, &serde_json::to_vec_pretty(&state.file)?)?;
        self.publish(state);
        Ok(())
    }
    pub fn view(&self) -> View {
        let state = self.lock();
        let mut accounts = state
            .file
            .accounts
            .iter()
            .map(|s| (s.account.clone(), state.lists.get(&s.account.id).cloned().unwrap_or_default()))
            .collect::<Vec<_>>();
        accounts.sort_by_key(|(a, _)| PLATFORMS.iter().position(|p| p.0 == a.source));
        let selected = accounts
            .iter()
            .map(|(a, _)| &a.id)
            .find(|id| **id == state.file.selected)
            .or(accounts.first().map(|(a, _)| &a.id))
            .cloned()
            .unwrap_or_default();
        View { accounts, selected, login: state.login.clone() }
    }
    fn session(&self, id: &str) -> Result<(String, Session)> {
        let state = self.lock();
        let saved = state.file.accounts.iter().find(|s| s.account.id == id).ok_or("账号不存在")?;
        let session = serde_json::from_str(&secret::open(&saved.session)).map_err(|_| "登录状态已失效，请重新登录")?;
        Ok((saved.account.source.clone(), session))
    }
    fn keep(&self, login: Login) -> Result<()> {
        let sealed = secret::seal(&serde_json::to_string(&login.session)?)?;
        let id = login.account.id.clone();
        {
            let mut state = self.lock();
            let entry = Saved { account: login.account, session: sealed };
            match state.file.accounts.iter_mut().find(|s| s.account.id == id) {
                Some(old) => *old = entry,
                None => state.file.accounts.push(entry),
            }
            state.file.selected = id.clone();
            self.save(&state)?;
        }
        self.refresh(&id);
        Ok(())
    }
    /// Change the login shown on screen unless a newer one replaced it.
    fn step(&self, run: u64, change: impl FnOnce(&mut Scanning)) -> bool {
        match self.lock().login.as_mut().filter(|l| l.run == run) {
            Some(login) => {
                change(login);
                true
            }
            None => false,
        }
    }
    fn prepare(&self, source: &str, wechat: bool, scan: bool) -> Result<u64> {
        if !PLATFORMS.iter().any(|p| p.0 == source) {
            return Err("该平台不支持账号登录".into());
        }
        let run = self.0.run.fetch_add(1, Ordering::SeqCst);
        self.lock().login =
            Some(Scanning { source: source.into(), wechat, scan, stage: Stage::Starting, image: None, run });
        Ok(run)
    }
    fn finish(&self, run: u64, login: Login) {
        let name = login.account.nickname.clone();
        // A login cancelled in the meantime must not add an account.
        if !self.step(run, |_| {}) {
            return;
        }
        let stage = match self.keep(login) {
            Ok(()) => Stage::Done(name),
            Err(e) => Stage::Failed(e.to_string()),
        };
        self.step(run, |l| {
            l.image = None;
            l.stage = stage
        });
    }
    pub fn scan(&self, source: &str, wechat: bool) -> Result<()> {
        let run = self.prepare(source, wechat, true)?;
        let (weak, source) = (Arc::downgrade(&self.0), source.to_owned());
        std::thread::spawn(move || {
            let me = || weak.upgrade().map(Accounts);
            let fail = |e: String| {
                if let Some(me) = me() {
                    me.step(run, |l| l.stage = Stage::Failed(e));
                }
            };
            let mut scan = match begin(&source, wechat) {
                Ok(scan) => scan,
                Err(e) => return fail(e.to_string()),
            };
            let image = match picture(scan.code()) {
                Ok(image) => Arc::new(image),
                Err(e) => return fail(e.to_string()),
            };
            if !me().is_some_and(|me| {
                me.step(run, |l| {
                    l.image = Some(image);
                    l.stage = Stage::Waiting
                })
            }) {
                return;
            }
            let started = Instant::now();
            let mut errors = 0;
            loop {
                std::thread::sleep(Duration::from_millis(1500));
                if !me().is_some_and(|me| me.step(run, |_| {})) {
                    return;
                }
                let step = if started.elapsed() > Duration::from_secs(600) { Ok(Step::Expired) } else { scan.poll() };
                let Some(me) = me() else { return };
                let stage = match step {
                    Ok(Step::Done(login)) => return me.finish(run, *login),
                    Ok(Step::Waiting) => Stage::Waiting,
                    Ok(Step::Scanned) => Stage::Scanned,
                    Ok(Step::Expired) => Stage::Expired,
                    Ok(Step::Failed(e)) => Stage::Failed(e),
                    // One lost request is no reason to throw the code away.
                    Err(_) if errors < 4 => {
                        errors += 1;
                        continue;
                    }
                    Err(e) => Stage::Failed(e.to_string()),
                };
                errors = 0;
                let go_on = matches!(stage, Stage::Waiting | Stage::Scanned);
                me.step(run, |l| {
                    if !go_on {
                        l.image = None
                    }
                    l.stage = stage
                });
                if !go_on {
                    return;
                }
            }
        });
        Ok(())
    }
    pub fn cookie(&self, source: &str, raw: &str) -> Result<()> {
        if raw.len() > 32 * 1024 {
            return Err("Cookie 过长".into());
        }
        let run = self.prepare(source, false, false)?;
        let (me, source, raw) = (self.clone(), source.to_owned(), raw.to_owned());
        std::thread::spawn(move || match by_cookie(&source, &raw) {
            Ok(login) => me.finish(run, login),
            Err(e) => {
                me.step(run, |l| l.stage = Stage::Failed(e.to_string()));
            }
        });
        Ok(())
    }
    pub fn cancel(&self) {
        self.lock().login = None;
    }
    pub fn select(&self, id: &str) -> Result<()> {
        let load = {
            let mut state = self.lock();
            if !state.file.accounts.iter().any(|s| s.account.id == id) {
                return Err("账号不存在".into());
            }
            state.file.selected = id.into();
            self.save(&state)?;
            !state.lists.get(id).is_some_and(|l| l.loaded)
        };
        if load {
            self.refresh(id);
        }
        Ok(())
    }
    pub fn logout(&self, id: &str) -> Result<()> {
        let mut state = self.lock();
        let before = state.file.accounts.len();
        state.file.accounts.retain(|s| s.account.id != id);
        if state.file.accounts.len() == before {
            return Err("账号不存在".into());
        }
        state.lists.remove(id);
        self.save(&state)
    }
    /// Reload the playlists in the background; the old ones stay visible meanwhile.
    pub fn refresh(&self, id: &str) {
        {
            let mut state = self.lock();
            let lists = state.lists.entry(id.into()).or_default();
            if std::mem::replace(&mut lists.loading, true) {
                return;
            }
        }
        let (me, id) = (self.clone(), id.to_owned());
        std::thread::spawn(move || {
            let result = me.session(&id).and_then(|(source, s)| playlists(&source, &s));
            let mut state = me.lock();
            let Some(lists) = state.lists.get_mut(&id) else { return };
            lists.loading = false;
            lists.loaded = true;
            match result {
                Ok(items) => {
                    lists.items = items;
                    lists.error.clear()
                }
                Err(e) => lists.error = e.to_string(),
            }
        });
    }
    /// Playlists are read the first time somebody looks at them.
    pub fn ensure(&self) {
        let view = self.view();
        if let Some((account, lists)) = view.accounts.iter().find(|(a, _)| a.id == view.selected) {
            if !lists.loaded && !lists.loading {
                self.refresh(&account.id)
            }
        }
    }
    /// Reads the playlists now. Blocks; call from a worker.
    pub fn read(&self, id: &str) -> Result<Vec<Playlist>> {
        let (source, s) = self.session(id)?;
        playlists(&source, &s)
    }
    /// Blocks; call from a worker.
    pub fn tracks(&self, id: &str, playlist: &str, dir: &str) -> Result<Vec<Song>> {
        let (source, s) = self.session(id)?;
        match source.as_str() {
            "wy" => wy::tracks(&s, playlist),
            "tx" => tx::tracks(&s, playlist, dir),
            "kg" => kg::tracks(&s, playlist, dir),
            "qs" => qs::tracks(&s, playlist),
            _ => bili::tracks(&s, playlist),
        }
    }
    /// Blocks; call from a worker.
    pub fn daily(&self, id: &str) -> Result<Vec<Song>> {
        let (source, s) = self.session(id)?;
        match source.as_str() {
            "wy" => wy::daily(&s),
            "tx" => tx::daily(&s),
            "kg" => kg::daily(&s),
            "qs" => Err("汽水音乐暂不支持每日推荐".into()),
            _ => Err("哔哩哔哩暂不支持每日推荐".into()),
        }
    }
    /// Blocks; call from a worker.
    pub fn change(&self, id: &str, playlist: &str, dir: &str, songs: &[Song], add: bool) -> Result<()> {
        if songs.is_empty() {
            return Ok(());
        }
        let (source, s) = self.session(id)?;
        match source.as_str() {
            "wy" => wy::change(&s, playlist, songs, add),
            "tx" => tx::change(&s, playlist, dir, songs, add),
            "kg" => kg::change(&s, playlist, dir, songs, add),
            "qs" => Err("汽水音乐的歌单只能读取，不能修改".into()),
            _ => bili::change(&s, playlist, songs, add),
        }?;
        self.refresh(id);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cookies_from_browsers_and_servers() {
        let jar = cookies("Cookie: MUSIC_U=a=b==; Path=/ ;\n x = 1;HttpOnly");
        assert_eq!(jar.len(), 2);
        assert_eq!((jar["MUSIC_U"].as_str(), jar["x"].as_str()), ("a=b==", "1"));
        assert_eq!(cookie_line(&jar), "Cookie: MUSIC_U=a=b==; x=1\r\n");
        assert_eq!(received(&["SID=v; Domain=.a.com; Path=/".into()])["SID"], "v");
        assert!(cookies("nothing").is_empty());
    }
    #[test]
    fn accounts_survive_a_restart_without_plain_credentials() {
        let dir = std::env::temp_dir().join(format!("lx-accounts-{}", std::process::id()));
        let path = dir.join("accounts.json");
        let me = Accounts::open(path.clone());
        let login = |id: &str, source: &str| Saved {
            account: Account { id: id.into(), source: source.into(), nickname: "测试".into(), ..Default::default() },
            session: secret::seal(r#"{"cookies":{"k":"super-secret"},"user":"1","token":"t"}"#).unwrap(),
        };
        {
            let mut state = me.lock();
            state.file.accounts = vec![login("wy_1", "wy"), login("tx_1", "tx")];
            me.save(&state).unwrap();
        }
        assert!(!std::fs::read_to_string(&path).unwrap().contains("super-secret"));
        let again = Accounts::open(path);
        let view = again.view();
        assert_eq!(view.accounts.iter().map(|a| a.0.id.as_str()).collect::<Vec<_>>(), ["tx_1", "wy_1"]);
        assert_eq!(view.selected, "tx_1");
        assert_eq!(again.session("wy_1").unwrap().1.cookies["k"], "super-secret");
        again.logout("tx_1").unwrap();
        assert!(again.session("tx_1").is_err() && again.logout("tx_1").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    #[ignore = "contacts the login servers"]
    fn login_codes_wait_for_a_scan() {
        let mut failed = Vec::new();
        for (source, wechat) in [("wy", false), ("kg", false), ("bili", false), ("qs", false), ("tx", false), ("tx", true)] {
            let result = begin(source, wechat).and_then(|mut scan| {
                let image = picture(scan.code())?;
                std::thread::sleep(Duration::from_secs(2));
                let state = match scan.poll()? {
                    Step::Waiting => "waiting".to_owned(),
                    Step::Failed(e) => return Err(e.into()),
                    _ => return Err("unexpected state".into()),
                };
                println!("{source} {wechat}: {}x{} {state}", image.width(), image.height());
                Ok(())
            });
            if let Err(e) = result {
                failed.push(format!("{source} {wechat}: {e}"));
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
    }
}
