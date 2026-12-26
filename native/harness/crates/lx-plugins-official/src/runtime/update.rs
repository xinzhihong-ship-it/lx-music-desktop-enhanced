//! Looks for new versions of the player now and then, fetches one by the lines the market uses as well, and has
//! it ready for the next start. How it takes its place is in `lx_runtime::update`.
use super::market::first_of;
use lx_contract::{Lines, OptionsDto, PluginGate, UpdateAction, UpdateDto, RELEASE, UPDATER};
use lx_runtime::{
    market::fetch,
    mirror::{self, Step, Wanted},
    update::{self as new, News},
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{channel, Receiver},
        Arc,
    },
    time::{Duration, Instant},
};

const LIST: &str = "https://raw.githubusercontent.com/xinzhihong-ship-it/lx-music-plugins/main/update.json";
const LARGEST: u64 = 256 << 10;
/// The start has enough to do without this.
const FIRST: Duration = Duration::from_secs(40);
const OFTEN: Duration = Duration::from_secs(12 * 3600);
const AGAIN: Duration = Duration::from_secs(3600);

enum Arrival {
    /// With the address that answered.
    News(Result<(String, News), String>),
    Package(Result<usize, String>),
}
#[derive(Clone, Copy, PartialEq)]
enum State {
    Nothing,
    Checking,
    Latest,
    /// Nobody has published a list yet.
    Unpublished,
    Found,
    Loading,
    Ready,
    Failed,
}
pub(super) struct Update {
    since: Instant,
    checked: Option<Instant>,
    state: State,
    news: Option<News>,
    error: String,
    by: String,
    /// The lines that answered last, for the list and for packages.
    good: [String; 2],
    ways: Vec<(String, String)>,
    task: Option<Receiver<Arrival>>,
    stop: Arc<AtomicBool>,
    have: Arc<AtomicU64>,
    /// The version the user heard of.
    told: (u32, State),
    tidied: bool,
}
impl Update {
    pub fn open() -> Self {
        let (ready, error) = if new::kind().is_some() { new::waiting(RELEASE) } else { (None, String::new()) };
        Self {
            since: Instant::now(),
            checked: None,
            state: if ready.is_some() { State::Ready } else if error.is_empty() { State::Nothing } else { State::Failed },
            told: (ready.as_ref().map_or(0, |n| n.release), State::Ready),
            news: ready,
            error,
            by: String::new(),
            good: Default::default(),
            ways: Vec::new(),
            task: None,
            stop: Default::default(),
            have: Default::default(),
            tidied: false,
        }
    }
    /// What to tell the user.
    pub fn poll(&mut self, gate: &dyn PluginGate, options: &OptionsDto) -> Option<String> {
        let on = gate.is_plugin_enabled(UPDATER);
        new::at_end(on && options.update == "auto" && self.state == State::Ready);
        if !on {
            self.stop.store(true, Ordering::Release);
            return None;
        }
        if !self.tidied && self.since.elapsed() > FIRST {
            self.tidied = true;
            let _ = std::thread::Builder::new().name("lx-update".into()).spawn(new::tidy);
        }
        let soon = std::env::var_os("LX_UPDATE_SOON").is_some();
        let due = self.checked.map_or(soon || self.since.elapsed() > FIRST, |at| at.elapsed() > if self.state == State::Failed { AGAIN } else { OFTEN });
        // A version that waits is not looked at again: the next one comes after it.
        if options.update != "off" && due && self.task.is_none() && self.state != State::Ready {
            self.check(options);
        }
        let news = self.task.as_ref()?.try_recv().ok()?;
        self.task = None;
        match news {
            // Nothing is wrong here, and asking again soon is of no use.
            Arrival::News(Err(e)) if e == super::market::MISSING => self.state = State::Unpublished,
            Arrival::News(Err(e)) => (self.state, self.error) = (State::Failed, e),
            Arrival::News(Ok((from, news))) => {
                self.learn(0, &from);
                self.by = self.good[0].clone();
                self.state = if news.release > RELEASE { State::Found } else { State::Latest };
                let fits = new::kind().is_some_and(|k| news.files.contains_key(k));
                self.news = Some(news);
                if self.state == State::Found && fits && options.update == "auto" {
                    self.load(options);
                }
            }
            Arrival::Package(Ok(way)) => {
                if let Some(from) = self.ways.get(way).map(|w| w.1.clone()) {
                    self.learn(1, &from);
                }
                self.state = State::Ready;
            }
            Arrival::Package(Err(e)) if e == mirror::STOPPED => self.state = State::Found,
            Arrival::Package(Err(e)) => (self.state, self.error) = (State::Failed, e),
        }
        self.word(options)
    }
    fn word(&mut self, options: &OptionsDto) -> Option<String> {
        let (title, release) = self.news.as_ref().map(|n| (n.title.clone(), n.release))?;
        if !matches!(self.state, State::Found | State::Ready) || self.told == (release, self.state) {
            return None;
        }
        self.told = (release, self.state);
        Some(match self.state {
            State::Ready if new::kind() == Some("android") => format!("{title} 已经下载好，在设置的「关于」里安装"),
            State::Ready if options.update == "auto" => format!("{title} 已经下载好，退出时自动装上"),
            State::Ready => format!("{title} 已经下载好，重启就能用"),
            _ => format!("有新版本：{title}，在设置的「关于」里更新"),
        })
    }
    fn learn(&mut self, which: usize, from: &str) {
        if let Some(way) = self.ways.iter().find(|w| w.1 == from) {
            self.good[which] = way.0.clone();
        }
    }
    fn check(&mut self, options: &OptionsDto) {
        let list = std::env::var("LX_UPDATE_LIST").unwrap_or_else(|_| LIST.into());
        self.checked = Some(Instant::now());
        self.ways = Lines::of(options).to(&list, &self.good[0]);
        self.error.clear();
        self.stop = Default::default();
        let (urls, stop, (tell, news)) = (self.ways.iter().map(|w| w.1.clone()).collect(), self.stop.clone(), channel());
        let started = std::thread::Builder::new().name("lx-update".into()).spawn(move || {
            let _ = tell.send(Arrival::News(first_of(urls, move || !stop.load(Ordering::Acquire), |url, go_on| new::read(&fetch(url, LARGEST, go_on)?))));
            lx_runtime::pulse::wake();
        });
        self.state = if started.is_ok() { State::Checking } else { State::Failed };
        self.task = started.is_ok().then_some(news);
    }
    fn load(&mut self, options: &OptionsDto) {
        let Some((news, package)) = self.news.clone().and_then(|n| Some((n.clone(), n.files.get(new::kind()?)?.clone()))) else { return };
        self.ways = Lines::of(options).to(&package.url, if self.good[1].is_empty() { &self.good[0] } else { &self.good[1] });
        self.error.clear();
        self.stop = Default::default();
        self.have.store(0, Ordering::Release);
        let urls: Vec<String> = self.ways.iter().map(|w| w.1.clone()).collect();
        let (stop, have, (tell, end)) = (self.stop.clone(), self.have.clone(), channel());
        let started = std::thread::Builder::new().name("lx-update".into()).spawn(move || {
            let run = || -> lx_runtime::Result<usize> {
                let wanted = Wanted { urls: &urls, bytes: package.size, sum: &package.sha256, to: &new::part()? };
                let told = |step: Step| have.store(match step { Step::Have(n) | Step::Again(n) => n, }, Ordering::Release);
                let way = mirror::get(&wanted, &|| !stop.load(Ordering::Acquire), &told)?;
                new::prepare(&news)?;
                Ok(way)
            };
            let _ = tell.send(Arrival::Package(run().map_err(|e| e.to_string())));
            lx_runtime::pulse::wake();
        });
        self.state = if started.is_ok() { State::Loading } else { State::Failed };
        self.task = started.is_ok().then_some(end);
    }
    pub fn apply(&mut self, action: &UpdateAction, gate: &dyn PluginGate, options: &OptionsDto) -> Result<Option<String>, String> {
        if !gate.is_plugin_enabled(UPDATER) {
            return Err("软件更新已停用，请在插件中心启用".into());
        }
        match action {
            UpdateAction::Check => {
                if self.task.is_none() && self.state != State::Ready {
                    self.check(options);
                }
                Ok(None)
            }
            UpdateAction::Download => match new::kind() {
                None => Err("这里不能自己更新，请到发布页下载".into()),
                Some(_) if self.state == State::Ready || self.state == State::Loading => Ok(None),
                Some(kind) => {
                    let news = self.news.as_ref().filter(|n| n.release > RELEASE).ok_or("没有新版本")?;
                    if !news.files.contains_key(kind) {
                        return Err("这个版本没有适合这台设备的安装包，请到发布页看看".into());
                    }
                    self.load(options);
                    Ok(None)
                }
            },
            UpdateAction::Cancel => {
                self.stop.store(true, Ordering::Release);
                Ok(None)
            }
            UpdateAction::Install if self.state != State::Ready => Err("新版本还没有下载好".into()),
            UpdateAction::Install if new::kind() == Some("android") => Err("请在装着播放器的设备上点「安装」".into()),
            UpdateAction::Install => {
                new::now();
                Ok(Some("正在重启…".into()))
            }
        }
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> UpdateDto {
        if !gate.is_plugin_enabled(UPDATER) {
            return UpdateDto::default();
        }
        let news = self.news.clone().unwrap_or_default();
        let package = new::kind().and_then(|k| news.files.get(k));
        let size = package.map_or(0, |p| p.size);
        UpdateDto {
            enabled: true,
            kind: new::kind().filter(|_| package.is_some() || self.news.is_none()).unwrap_or_default().into(),
            now: format!("预览版 {RELEASE}"),
            state: match self.state {
                State::Nothing => "",
                State::Checking => "checking",
                State::Latest => "latest",
                State::Unpublished => "unpublished",
                State::Found => "found",
                State::Loading => "loading",
                State::Ready => "ready",
                State::Failed => "failed",
            }.into(),
            title: news.title,
            date: news.date,
            notes: news.notes,
            page: news.page,
            megabytes: (size as f64 / 1e6).ceil() as u32,
            percent: (self.have.load(Ordering::Acquire) * 100 / size.max(1)).min(100) as u8,
            note: self.error.clone(),
            by: if self.by.is_empty() { String::new() } else { lx_contract::line_name(&self.by).into() },
        }
    }
}
/// The list lies where the lines can reach it.
#[test]
fn every_line_has_the_list() {
    let file = lx_contract::GitFile::of(LIST).unwrap();
    assert!(lx_contract::LINES.iter().all(|l| file.on(l.1).is_some_and(|u| u.contains("update.json"))));
}
