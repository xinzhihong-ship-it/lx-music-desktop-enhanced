//! Lists and sources kept in a WebDAV folder, in the files of the original application.
//! The state after the last sync is the base of the next merge, so edits on both sides are joined.
//! Only a first contact with different data on both sides asks the user.
use super::data::{now_ms, Lists, Mode};
use super::{lock, Core};
use crate::{net, secret, store::revision, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LISTS: &str = "playlists.json";
const SOURCES: &str = "user_apis.json";
const LIMIT: usize = 64 * 1024 * 1024;
const NAME: &str = "WebDAV 云端";
/// Other devices may have changed the cloud copy.
const EVERY: Duration = Duration::from_secs(300);
const SETTLE: Duration = Duration::from_secs(3);

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    url: String,
    user: String,
    pass: String,
    path: String,
    auto: bool,
    etag: String,
    last: u64,
}
#[derive(Clone, Debug, Default)]
pub struct CloudView {
    pub url: String,
    pub user: String,
    pub path: String,
    pub pass_set: bool,
    pub auto: bool,
    pub busy: bool,
    pub message: String,
    pub last: u64,
}
/// A custom source as the original stores it.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceScript {
    pub name: String,
    pub text: String,
}
enum Job {
    Test,
    Sync,
    Upload,
    Download,
    UploadSources(Vec<SourceScript>),
    DownloadSources,
}
#[derive(Default)]
struct State {
    busy: bool,
    message: String,
    /// Scripts that wait for the plugin host to install them.
    sources: Vec<SourceScript>,
}
pub struct Cloud {
    core: Arc<Core>,
    config: Mutex<Config>,
    state: Mutex<State>,
    jobs: Mutex<Option<Sender<Job>>>,
    /// Wakes when it changes; an old worker then ends.
    epoch: AtomicU64,
}

impl Cloud {
    pub(super) fn open(core: Arc<Core>) -> Arc<Self> {
        let file = core.folder.join("cloud.json");
        let config: Config = std::fs::read(file).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        let auto = config.auto;
        let this = Arc::new(Self { core, config: Mutex::new(config), state: Mutex::default(), jobs: Mutex::default(), epoch: AtomicU64::new(0) });
        if auto {
            this.start();
        }
        this
    }
    fn save(&self, change: impl FnOnce(&mut Config)) {
        let mut config = lock(&self.config);
        change(&mut config);
        let saved = serde_json::to_vec(&*config).map_err(Into::into).and_then(|d| secret::write_private(&self.core.folder.join("cloud.json"), &d));
        drop(config);
        if let Err(e) = saved {
            lock(&self.state).message = format!("无法保存 WebDAV 设置：{e}");
        }
    }
    fn start(self: &Arc<Self>) -> Sender<Job> {
        let mut jobs = lock(&self.jobs);
        if let Some(jobs) = &*jobs {
            return jobs.clone();
        }
        let (send, work) = channel();
        *jobs = Some(send.clone());
        let (this, epoch) = (self.clone(), self.epoch.load(Ordering::Acquire));
        std::thread::spawn(move || this.run(epoch, &work));
        send
    }
    pub fn stop(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        *lock(&self.jobs) = None;
    }
    fn run(&self, epoch: u64, work: &Receiver<Job>) {
        let alive = || self.epoch.load(Ordering::Acquire) == epoch;
        let (mut seen, mut changed, mut next) = (revision(), None, Instant::now());
        loop {
            // Idle without automatic sync, so that nothing wakes up for no reason.
            let auto = lock(&self.config).auto;
            let job = if auto { work.recv_timeout(Duration::from_secs(1)) } else { work.recv().map_err(|_| RecvTimeoutError::Disconnected) };
            if !alive() {
                return;
            }
            let manual = job.is_ok();
            let job = match job {
                Ok(job) => job,
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {
                    let now = revision();
                    if now != seen {
                        (seen, changed) = (now, Some(Instant::now()));
                    }
                    let settled = changed.is_some_and(|at: Instant| at.elapsed() >= SETTLE);
                    if !settled && Instant::now() < next {
                        continue;
                    }
                    Job::Sync
                }
            };
            lock(&self.state).busy = true;
            let result = self.perform(job, &alive);
            let mut state = lock(&self.state);
            state.busy = false;
            match result {
                Ok(message) if manual => state.message = message,
                Ok(_) => state.message.clear(),
                Err(e) => state.message = if manual { e.to_string() } else { format!("自动同步失败：{e}") },
            }
            (seen, changed, next) = (revision(), None, Instant::now() + EVERY);
        }
    }
    fn perform(&self, job: Job, alive: &dyn Fn() -> bool) -> Result<String> {
        let folder = Folder::new(&lock(&self.config).clone())?;
        Ok(match job {
            Job::Test => {
                folder.test()?;
                "连接成功".into()
            }
            Job::Sync => self.sync(&folder, alive)?.into(),
            Job::Upload => {
                let local = self.core.read::<Lists>()?.visible(false);
                let theirs = folder.get(LISTS, "")?;
                self.upload(&folder, &local, theirs.as_ref())?;
                "已用本机歌单覆盖云端".into()
            }
            Job::Download => {
                let remote = folder.get(LISTS, "")?.ok_or("云端还没有歌单")?;
                let lists = parse(&remote.0)?;
                self.core.edit::<Lists>(Some(NAME), |local| Ok(lists.clone().restore(local, false)))?;
                self.settle(&folder, &lists, &remote.1);
                "已用云端歌单覆盖本机，之前的歌单可在备份中恢复".into()
            }
            Job::UploadSources(all) => {
                if all.is_empty() {
                    return Err("还没有启用自定义音源".into());
                }
                let (mut list, mut scripts) = (Vec::new(), serde_json::Map::new());
                for s in &all {
                    let id = format!("user_api_{}", &crate::catalog::md5_hex(s.text.as_bytes())[..12]);
                    list.push(json!({ "id": id, "name": s.name, "description": "", "allowShowUpdateAlert": true }));
                    scripts.insert(id, s.text.clone().into());
                }
                folder.put(SOURCES, &document(json!({ "list": list, "scripts": scripts })), None)?;
                format!("已上传 {} 个自定义音源", all.len())
            }
            Job::DownloadSources => {
                let remote = folder.get(SOURCES, "")?.ok_or("云端还没有自定义音源")?.0;
                let data = &remote["data"];
                let scripts: Vec<_> = data["list"]
                    .as_array()
                    .ok_or("云端数据格式无效")?
                    .iter()
                    .filter_map(|api| {
                        let text = data["scripts"][api["id"].as_str()?].as_str()?;
                        Some(SourceScript { name: api["name"].as_str()?.into(), text: text.into() })
                    })
                    .collect();
                if scripts.is_empty() {
                    return Err("云端还没有自定义音源".into());
                }
                let message = format!("已下载 {} 个自定义音源", scripts.len());
                lock(&self.state).sources = scripts;
                message
            }
        })
    }

    fn sync(&self, folder: &Folder, alive: &dyn Fn() -> bool) -> Result<&'static str> {
        for _ in 0..3 {
            let base = self.core.recall::<Lists>(&folder.root);
            let etag = lock(&self.config).etag.clone();
            let before = self.core.read::<Lists>()?.visible(false);
            let known = if base.is_some() { etag.as_str() } else { "" };
            let remote = match folder.get(LISTS, known) {
                Err(e) if e.is::<Unchanged>() => {
                    if base.as_ref() == Some(&before) {
                        self.settle(folder, &before, &etag);
                        return Ok("歌单已是最新");
                    }
                    None
                }
                other => Some(other?),
            };
            let remote = match remote {
                Some(None) => {
                    if self.upload(folder, &before, None).is_ok_and(|done| done) {
                        return Ok("已把歌单保存到云端");
                    }
                    continue;
                }
                Some(Some(remote)) => remote,
                // Unchanged: what the cloud had after the last sync.
                None => (Value::Null, etag),
            };
            let theirs = match (&remote.0, &base) {
                (Value::Null, Some(base)) => base.clone(),
                (document, _) => parse(document)?,
            };
            if theirs == before {
                self.settle(folder, &theirs, &remote.1);
                return Ok("歌单已是最新");
            }
            let mut mode = Mode::MergeLocal;
            if base.is_none() && !before.is_empty() && !theirs.is_empty() {
                mode = self.core.ask(NAME, "list", &|| !alive())?;
            }
            let mut merged = Lists::default();
            self.core.edit::<Lists>(Some(NAME), |local| {
                let seen = local.visible(false);
                merged = match &base {
                    Some(base) => super::data::reconcile(&seen, &theirs, base),
                    None => super::data::combine(&seen, &theirs, mode),
                };
                Ok(merged.clone().restore(local, false))
            })?;
            if merged == theirs {
                self.settle(folder, &merged, &remote.1);
                return Ok("已取得云端的更改");
            }
            // Refused when another device was faster; then everything starts again from its version.
            if self.upload(folder, &merged, Some(&remote))? {
                return Ok("歌单同步完成");
            }
        }
        Err("云端歌单一直在变化，请稍后再试".into())
    }
    /// False when the cloud copy is no longer the one in `over`.
    fn upload(&self, folder: &Folder, lists: &Lists, over: Option<&(Value, String)>) -> Result<bool> {
        let mut data = lists.to_value();
        // The original also keeps the list being played there. It is not ours to drop.
        let playing = over.map(|o| o.0["data"]["tempList"].clone()).filter(Value::is_array);
        data["tempList"] = playing.unwrap_or_else(|| json!([]));
        let condition = over.map_or(Some("If-None-Match: *".to_owned()), |(_, etag)| {
            // Weak tags never match here.
            (etag.starts_with('"')).then(|| format!("If-Match: {etag}"))
        });
        let Some(etag) = folder.put(LISTS, &document(data), condition.as_deref())? else { return Ok(false) };
        self.settle(folder, lists, &etag);
        Ok(true)
    }
    fn settle(&self, folder: &Folder, lists: &Lists, etag: &str) {
        self.core.remember::<Lists>(&folder.root, lists);
        let etag = etag.to_owned();
        self.save(|c| (c.etag, c.last) = (etag, now_ms()));
    }

    /// `pass: None` keeps the stored password.
    pub fn configure(self: &Arc<Self>, url: &str, user: &str, pass: Option<&str>, path: &str, auto: bool) -> Result<()> {
        let mut new = Config { url: url.trim().into(), user: user.into(), path: path.trim().into(), auto, ..lock(&self.config).clone() };
        if let Some(pass) = pass {
            new.pass = secret::seal(pass)?;
        }
        if new.url.is_empty() {
            new = Config::default();
        } else {
            Folder::new(&new)?;
        }
        let moved = { let old = lock(&self.config); (&old.url, &old.user, &old.path) != (&new.url, &new.user, &new.path) };
        if moved {
            (new.etag, new.last) = Default::default();
        }
        let ready = !new.url.is_empty();
        self.save(|c| *c = new);
        self.stop();
        *lock(&self.state) = State::default();
        if ready {
            let first = if auto { Job::Sync } else { Job::Test };
            let _ = self.start().send(first);
        }
        Ok(())
    }
    pub fn set_auto(self: &Arc<Self>, auto: bool) -> Result<()> {
        let c = lock(&self.config).clone();
        if c.url.is_empty() {
            return Err("请先设置 WebDAV 地址".into());
        }
        self.configure(&c.url, &c.user, None, &c.path, auto)
    }
    fn ask(self: &Arc<Self>, job: Job) -> Result<()> {
        if lock(&self.config).url.is_empty() {
            return Err("请先设置 WebDAV 地址".into());
        }
        if lock(&self.state).busy {
            return Err("正在同步，请稍后".into());
        }
        lock(&self.state).message.clear();
        self.start().send(job).map_err(|_| "WebDAV 同步没有运行")?;
        Ok(())
    }
    pub fn sync_now(self: &Arc<Self>) -> Result<()> {
        self.ask(Job::Sync)
    }
    pub fn upload_all(self: &Arc<Self>) -> Result<()> {
        self.ask(Job::Upload)
    }
    pub fn download_all(self: &Arc<Self>) -> Result<()> {
        self.ask(Job::Download)
    }
    pub fn upload_sources(self: &Arc<Self>, scripts: Vec<SourceScript>) -> Result<()> {
        self.ask(Job::UploadSources(scripts))
    }
    pub fn download_sources(self: &Arc<Self>) -> Result<()> {
        self.ask(Job::DownloadSources)
    }
    /// Downloaded scripts, once.
    pub fn take_sources(&self) -> Vec<SourceScript> {
        std::mem::take(&mut lock(&self.state).sources)
    }
    pub fn view(&self) -> CloudView {
        let c = lock(&self.config).clone();
        let s = lock(&self.state);
        let path = if c.path.is_empty() { "/LX_Music/".into() } else { c.path };
        CloudView { url: c.url, user: c.user, path, pass_set: !c.pass.is_empty(), auto: c.auto, busy: s.busy, message: s.message.clone(), last: c.last }
    }
}

fn document(data: Value) -> Value {
    json!({ "version": "2", "lastModified": now_ms(), "data": data })
}
fn parse(document: &Value) -> Result<Lists> {
    let data = &document["data"];
    let whole = ["defaultList", "loveList", "userList"].iter().all(|k| data[k].is_array());
    if !whole || data["userList"].as_array().is_some_and(|l| l.iter().any(|l| !l["id"].is_string() || !l["name"].is_string())) {
        // Reading a damaged file as empty would delete every list here.
        return Err("云端数据格式无效".into());
    }
    Ok(Lists::from_value(data))
}

#[derive(Debug)]
struct Unchanged;
impl std::fmt::Display for Unchanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unchanged")
    }
}
impl std::error::Error for Unchanged {}

struct Folder {
    /// Address with the folder and a slash at the end.
    root: String,
    server: String,
    parts: Vec<String>,
    login: String,
}
impl Folder {
    fn new(c: &Config) -> Result<Self> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        if c.url.contains(['?', '#']) || net::address_with_http(&c.url, true).is_err() {
            return Err("请输入正确的 WebDAV 地址，以 https:// 或 http:// 开头".into());
        }
        if c.user.contains(':') || c.user.chars().any(char::is_control) {
            return Err("无效的 WebDAV 用户名".into());
        }
        let path = if c.path.is_empty() { "/LX_Music/" } else { &c.path };
        let parts: Vec<_> = path.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
        if parts.iter().any(|p| [".", ".."].contains(p) || p.chars().any(char::is_control)) {
            return Err("无效的同步路径".into());
        }
        let parts: Vec<String> = parts.into_iter().map(net::encode).collect();
        let server = format!("{}/", c.url.trim_end_matches('/'));
        let root = parts.iter().fold(server.clone(), |r, p| r + p + "/");
        let login = if c.user.is_empty() { String::new() } else { format!("Authorization: Basic {}\r\n", STANDARD.encode(format!("{}:{}", c.user, secret::open(&c.pass)))) };
        Ok(Self { root, server, parts, login })
    }
    fn request(&self, method: &str, url: &str, headers: &str, body: &[u8]) -> Result<net::DavReply> {
        let reply = net::dav(url, method, &format!("{}{headers}", self.login), body, LIMIT)?;
        match reply.status {
            401 | 403 => Err("WebDAV 用户名或密码不正确，或没有权限".into()),
            _ => Ok(reply),
        }
    }
    fn fine(reply: &net::DavReply) -> Result<()> {
        if (200..300).contains(&reply.status) { Ok(()) } else { Err(format!("WebDAV 返回 HTTP {}", reply.status).into()) }
    }
    fn test(&self) -> Result<()> {
        Self::fine(&self.request("PROPFIND", &self.server, "Depth: 0\r\n", &[])?)
    }
    /// Content and tag. `Unchanged` when the file still has the tag `known`.
    fn get(&self, name: &str, known: &str) -> Result<Option<(Value, String)>> {
        let condition = if known.is_empty() { String::new() } else { format!("If-None-Match: {known}\r\n") };
        let reply = self.request("GET", &format!("{}{name}", self.root), &format!("Cache-Control: no-cache\r\n{condition}"), &[])?;
        match reply.status {
            404 | 409 => Ok(None),
            304 => Err(Unchanged.into()),
            _ => {
                Self::fine(&reply)?;
                let text = reply.body.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&reply.body);
                Ok(Some((serde_json::from_slice(text).map_err(|_| "云端数据格式无效")?, reply.etag)))
            }
        }
    }
    /// The new tag, or `None` when the condition did not hold.
    fn put(&self, name: &str, value: &Value, condition: Option<&str>) -> Result<Option<String>> {
        let body = serde_json::to_vec(value)?;
        if body.len() > LIMIT {
            return Err("歌单超过 64 MiB".into());
        }
        let headers = format!("Content-Type: application/json; charset=utf-8\r\n{}", condition.map(|c| format!("{c}\r\n")).unwrap_or_default());
        let url = format!("{}{name}", self.root);
        let mut reply = self.request("PUT", &url, &headers, &body)?;
        if [404, 405, 409].contains(&reply.status) {
            let mut folder = self.server.clone();
            for part in &self.parts {
                folder += &format!("{part}/");
                self.request("MKCOL", &folder, "", &[])?;
            }
            reply = self.request("PUT", &url, &headers, &body)?;
        }
        if reply.status == 412 {
            return Ok(None);
        }
        Self::fine(&reply)?;
        Ok(Some(reply.etag))
    }
}
