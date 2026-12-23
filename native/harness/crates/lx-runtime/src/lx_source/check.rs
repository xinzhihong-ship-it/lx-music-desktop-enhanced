//! Tries every level of every platform with the chosen scripts and looks at the files that come back,
//! as the source test of the original does.
use super::*;
use crate::{
    library::Song,
    quality::{self, Verdict},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Pass,
    Less,
    Unknown,
    /// Not offered by the script, or not something a script can be asked for.
    Unsupported,
    Failed,
}
#[derive(Clone, Debug)]
pub struct Row {
    /// Name of the platform's level.
    pub level: String,
    pub kind: Kind,
    /// The level that came back.
    pub got: Option<&'static str>,
    pub detail: String,
}
/// One platform of one script.
#[derive(Clone, Debug)]
pub struct Block {
    pub script: String,
    pub platform: String,
    pub words: String,
    pub song: String,
    pub rows: Vec<Row>,
}
impl Block {
    pub fn count(&self, kind: Kind) -> usize {
        self.rows.iter().filter(|r| r.kind == kind).count()
    }
    /// Best level that really came, and whether it only came in place of a better one.
    pub fn best(&self) -> Option<(&'static str, bool)> {
        let best = |kind| {
            let all = self.rows.iter().filter(|r| r.kind == kind).filter_map(|r| r.got);
            all.min_by_key(|q| LEVELS.iter().position(|l| l.contains(q)))
        };
        best(Kind::Pass).map(|q| (q, false)).or_else(|| best(Kind::Less).map(|q| (q, true)))
    }
}
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub running: bool,
    pub stopped: bool,
    pub done: usize,
    pub total: usize,
    pub now: String,
    pub blocks: Vec<Block>,
}

static REPORT: Mutex<Option<Arc<Report>>> = Mutex::new(None);
/// Counts up with every start and stop. A run ends when it is no longer the newest.
static RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
const PAUSE: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_millis(500) };

pub fn report() -> Option<Arc<Report>> {
    locked(&REPORT).clone()
}
/// Name and path of the scripts, platforms with the words to search for.
pub fn start(scripts: Vec<(String, PathBuf)>, words: Vec<(String, String)>) -> Result<()> {
    let words = words.into_iter().map(|(p, w)| (p, w.trim().to_owned())).filter(|(_, w)| !w.is_empty()).collect::<Vec<_>>();
    if scripts.is_empty() {
        return Err("请先选择要测试的音源".into());
    }
    if words.is_empty() {
        return Err("请至少为一个平台填写歌名".into());
    }
    let mut old = locked(&REPORT);
    if old.as_ref().is_some_and(|r| r.running) {
        return Err("音源测试正在进行".into());
    }
    *old = Some(Arc::new(Report { running: true, total: scripts.len() * words.len(), ..Default::default() }));
    drop(old);
    let run = Run(RUN.fetch_add(1, Ordering::Relaxed) + 1);
    std::thread::spawn(move || {
        run.all(&scripts, &words);
        run.edit(|r| (r.running, r.now) = (false, String::new()));
        // Scripts that are switched off ran only for this.
        let active = active_scripts();
        if let Some(sessions) = locked(&SESSIONS).as_mut() {
            sessions.retain(|path, session| active.contains(path) || scripts.iter().all(|s| s.1 != *path) || { session.close(); false });
        }
        locked(&STATES).retain(|path, _| active.contains(path));
    });
    Ok(())
}
pub fn stop() {
    RUN.fetch_add(1, Ordering::Relaxed);
    if let Some(report) = locked(&REPORT).as_mut().filter(|r| r.running) {
        let report = Arc::make_mut(report);
        (report.running, report.stopped) = (false, true);
        report.now.clear();
    }
    crate::pulse::wake();
}

/// Addresses may carry the user's keys.
fn plain(error: &str) -> String {
    let mut out = String::new();
    let mut rest = error;
    while let Some(at) = rest.find("http://").into_iter().chain(rest.find("https://")).min() {
        out += &rest[..at];
        out += "[地址已隐藏]";
        rest = &rest[at..];
        rest = &rest[rest.find(|c: char| c.is_whitespace() || "\"'<>".contains(c)).unwrap_or(rest.len())..];
    }
    out += rest;
    if out.chars().count() > 180 {
        out = out.chars().take(180).chain(['…']).collect();
    }
    out
}

struct Run(u64);
impl Run {
    fn on(&self) -> bool {
        RUN.load(Ordering::Relaxed) == self.0
    }
    fn edit(&self, change: impl FnOnce(&mut Report)) {
        let mut report = locked(&REPORT);
        if self.on() {
            if let Some(report) = report.as_mut() {
                change(Arc::make_mut(report));
            }
        }
        drop(report);
        crate::pulse::wake();
    }
    fn all(&self, scripts: &[(String, PathBuf)], words: &[(String, String)]) {
        let mut songs: HashMap<&str, std::result::Result<Song, String>> = HashMap::new();
        for (at, (name, path)) in scripts.iter().enumerate() {
            if !self.on() {
                return;
            }
            self.edit(|r| r.now = format!("{name} · 启动"));
            let platforms = match probe(path) {
                Ok(state) => state.platforms,
                Err(e) => {
                    let row = Row { level: "启动".into(), kind: Kind::Failed, got: None, detail: plain(&e.to_string()) };
                    self.edit(|r| {
                        r.done += words.len();
                        r.blocks.push(Block { script: name.clone(), platform: String::new(), words: String::new(), song: String::new(), rows: vec![row] });
                    });
                    continue;
                }
            };
            for (platform, text) in words {
                if !self.on() {
                    return;
                }
                let label = crate::catalog::platform_label(platform);
                self.edit(|r| r.now = format!("{name} · {label} · 搜索"));
                let song = songs.entry(platform).or_insert_with(|| {
                    let found = crate::catalog::find(platform, text, 1).map_err(|e| format!("搜索失败：{}", plain(&e.to_string())))?;
                    found.items.into_iter().next().ok_or_else(|| "搜索结果为空".into())
                });
                let title = song.as_ref().map(|s| format!("{} - {}", s.name, s.artist)).unwrap_or_default();
                self.edit(|r| r.blocks.push(Block { script: name.clone(), platform: platform.clone(), words: text.clone(), song: title, rows: Vec::new() }));
                let gone = match song {
                    Err(e) => {
                        self.row(Row { level: "搜索".into(), kind: Kind::Failed, got: None, detail: e.clone() });
                        false
                    }
                    Ok(song) => self.platform(name, path, platform, platforms.get(platform.as_str()), song),
                };
                self.edit(|r| r.done += 1);
                std::thread::sleep(PAUSE);
                if gone {
                    // It no longer answers; the next script may.
                    self.edit(|r| r.done = (at + 1) * words.len());
                    break;
                }
            }
        }
    }
    fn row(&self, row: Row) {
        self.edit(|r| if let Some(block) = r.blocks.last_mut() { block.rows.push(row) });
    }
    /// True when the script has stopped answering.
    fn platform(&self, name: &str, path: &Path, platform: &str, support: Option<&Support>, song: &Song) -> bool {
        let unsupported = |level: &str, why: &str| Row { level: level.into(), kind: Kind::Unsupported, got: None, detail: why.into() };
        let Some(support) = support.filter(|s| s.actions.iter().any(|a| a == "musicUrl")) else {
            self.row(unsupported("全部", "该音源不支持此平台"));
            return false;
        };
        let Ok(info) = song.info() else { return false };
        let info = old_form(platform, &info);
        let seconds = song.length.split(':').fold(0, |sum, part| sum * 60 + part.trim().parse::<u64>().unwrap_or(0));
        // One file answers all levels that ask for the same.
        let mut seen: HashMap<String, std::result::Result<quality::Spec, String>> = HashMap::new();
        for level in quality::levels(platform) {
            if !self.on() {
                return false;
            }
            let said = level.ours.and_then(|ours| {
                let same = LEVELS.iter().find(|l| l.contains(&ours))?;
                same.iter().find(|q| support.qualities.iter().any(|s| s == *q))
            });
            let Some(quality) = said else {
                self.row(unsupported(level.name, if level.ours.is_some() { "音源没有声明该档位" } else { "平台专有档位，无法请求" }));
                continue;
            };
            self.edit(|r| r.now = format!("{name} · {} · {}", crate::catalog::platform_label(platform), level.name));
            let result = seen.entry(quality.to_string()).or_insert_with(|| {
                std::thread::sleep(PAUSE);
                let url = ask(path, platform, "musicUrl", json!({"type": quality, "musicInfo": info})).map_err(|e| e.to_string())?;
                let url = url.as_str().filter(|u| crate::net::address_with_http(u, true).is_ok()).ok_or("没有返回有效的播放地址")?;
                quality::probe(url).map_err(|e| e.to_string())
            });
            let row = match result {
                Err(e) => Row { level: level.name.into(), kind: Kind::Failed, got: None, detail: plain(e) },
                Ok(spec) => {
                    let (verdict, got) = level.judge(spec, seconds);
                    let mut detail = spec.text();
                    if verdict == Verdict::Unknown {
                        detail += " · 无法凭文件确认";
                    }
                    if !level.note.is_empty() {
                        detail += &format!(" · {}", level.note);
                    }
                    Row { level: level.name.into(), kind: match verdict { Verdict::Pass => Kind::Pass, Verdict::Less => Kind::Less, Verdict::Unknown => Kind::Unknown }, got, detail }
                }
            };
            let gone = row.detail.contains("音源请求超时") || row.detail.contains("音源没有回应");
            self.row(row);
            if gone {
                return true;
            }
        }
        false
    }
}
/// One platform with a song that is known already.
#[cfg(test)]
pub(super) fn try_one(name: &str, path: &Path, platform: &str, song: Song) {
    *locked(&REPORT) = Some(Arc::new(Report { running: true, ..Default::default() }));
    let run = Run(RUN.fetch_add(1, Ordering::Relaxed) + 1);
    run.edit(|r| r.blocks.push(Block { script: name.into(), platform: platform.into(), words: String::new(), song: String::new(), rows: Vec::new() }));
    let state = probe(path).unwrap();
    assert!(!run.platform(name, path, platform, state.platforms.get(platform), &song));
}
