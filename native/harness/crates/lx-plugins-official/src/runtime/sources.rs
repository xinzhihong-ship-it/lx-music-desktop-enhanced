//! Official plugin `source.lx-sandbox`: order, state and test of the user's scripts.
use lx_contract::{
    platform_name, FetchedSource, PluginGate, ScriptInfo, SourceAbilityDto, SourceAction, SourceScriptDto, SourceTestBlockDto, SourceTestDto,
    SourceTestRowDto, SourcesDto,
};
use lx_runtime::{
    lx_source::{
        self,
        check::{self, Kind},
        Phase,
    },
    quality,
    store::Store,
};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex},
};

use super::renewal::Renewal;

pub(super) const ID: &str = "source.lx-sandbox";
const PLATFORMS: [&str; 5] = ["wy", "tx", "kg", "kw", "mg"];

type Fetched = Vec<Result<FetchedSource, String>>;
#[derive(Default)]
pub(super) struct Sources {
    order: Vec<String>,
    /// Ids whose new versions are not announced.
    quiet: HashSet<String>,
    words: BTreeMap<String, String>,
    /// Announced in this run.
    told: HashSet<PathBuf>,
    fetched: Arc<Mutex<Fetched>>,
    renewal: Renewal,
}

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::Pass => "pass",
        Kind::Less => "less",
        Kind::Unknown => "unknown",
        Kind::Unsupported => "unsupported",
        Kind::Failed => "failed",
    }
}
fn block(b: &check::Block) -> SourceTestBlockDto {
    let n = |k| b.count(k);
    let state = if n(Kind::Pass) > 0 {
        "ok"
    } else if n(Kind::Less) + n(Kind::Unknown) > 0 {
        "warn"
    } else if b.rows.is_empty() {
        ""
    } else {
        "fail"
    };
    let parts = [("达标", n(Kind::Pass)), ("降级", n(Kind::Less)), ("无法确认", n(Kind::Unknown)), ("失败", n(Kind::Failed))];
    SourceTestBlockDto {
        script: b.script.clone(),
        platform: b.platform.clone(),
        label: if b.platform.is_empty() { String::new() } else { platform_name(&b.platform).into() },
        song: b.song.clone(),
        state: state.into(),
        best: b.best().map(|(q, less)| format!("{}{}", if less { "疑似 " } else { "" }, quality::label(q))).unwrap_or_default(),
        summary: parts.iter().filter(|p| p.1 > 0).map(|(name, n)| format!("{name} {n}")).collect::<Vec<_>>().join(" · "),
        rows: b
            .rows
            .iter()
            .map(|r| SourceTestRowDto {
                level: r.level.clone(),
                kind: kind(r.kind).into(),
                got: r.got.map(|q| quality::label(q).into()).unwrap_or_default(),
                detail: r.detail.clone(),
            })
            .collect(),
    }
}

impl Sources {
    pub fn open(db: Option<&Store>) -> Self {
        fn read<T: serde::de::DeserializeOwned + Default>(db: Option<&Store>, key: &str) -> T {
            db.and_then(|db| db.get(key)).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
        }
        Self { order: read(db, "source_order"), quiet: read(db, "source_quiet"), words: read(db, "source_test_words"), renewal: Renewal::open(read(db, "source_addresses")), ..Default::default() }
    }
    fn sorted(&self, gate: &dyn PluginGate) -> Vec<ScriptInfo> {
        let mut all = gate.lx_scripts();
        all.sort_by_key(|s| self.order.iter().position(|id| *id == s.id).unwrap_or(usize::MAX));
        all
    }
    /// The enabled scripts in the order in which they are asked.
    pub fn paths(&self, gate: &dyn PluginGate) -> Vec<PathBuf> {
        if !gate.is_plugin_enabled(ID) {
            return Vec::new();
        }
        self.sorted(gate).into_iter().filter(|s| s.enabled).map(|s| s.path).collect()
    }
    /// What to say about a new version, once per run.
    pub fn news(&mut self, gate: &dyn PluginGate, way: &str) -> Option<String> {
        if let Some(news) = self.renewal.poll(gate, &self.quiet, way) {
            return Some(news);
        }
        // Only scripts that ran can have announced something.
        let paths = lx_source::active_scripts();
        let path = paths.into_iter().find(|p| !self.told.contains(p) && lx_source::state(p).update.is_some())?;
        let script = gate.lx_scripts().into_iter().find(|s| s.path == path)?;
        if !self.renewal.may_hear(&script, way) {
            return None;
        }
        self.told.insert(path);
        (!self.quiet.contains(&script.id)).then(|| format!("音源「{}」有新版本，可在「音源」页查看", script.name))
    }
    pub fn fetch(&self, url: &str) -> Result<String, String> {
        let url = url.trim().to_owned();
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Err("请输入以 https:// 或 http:// 开头的音源链接".into());
        }
        let fetched = self.fetched.clone();
        std::thread::spawn(move || {
            let result = lx_source::download(&url).map_err(|e| format!("在线导入失败：{e}"));
            let result = result.map(|text| FetchedSource { name: url.rsplit('/').next().unwrap_or(&url).into(), text, url, ..Default::default() });
            fetched.lock().unwrap_or_else(|e| e.into_inner()).push(result);
            lx_runtime::pulse::wake();
        });
        Ok("正在下载音源…".into())
    }
    /// Whether a song that stopped because of an old script can be tried again. Said once.
    pub fn again(&mut self) -> bool {
        std::mem::take(&mut self.renewal.again)
    }
    /// Scripts that arrived, and what went wrong with others.
    pub fn arrived(&mut self) -> (Vec<FetchedSource>, Option<String>) {
        let all = std::mem::take(&mut *self.fetched.lock().unwrap_or_else(|e| e.into_inner()));
        let (mut good, mut bad) = (self.renewal.take(), None);
        for one in all {
            match one {
                Ok(s) => good.push(s),
                Err(e) => bad = Some(e),
            }
        }
        (good, bad)
    }
    /// The preference to save and the text to show.
    pub fn apply(&mut self, action: &SourceAction, gate: &dyn PluginGate) -> Result<(Option<(&'static str, String)>, String), String> {
        if !gate.is_plugin_enabled(ID) {
            return Err("自定义音源插件已停用，请在插件中心启用".into());
        }
        let all = self.sorted(gate);
        let find = |id: &str| all.iter().position(|s| s.id == id).ok_or("音源不存在");
        match action {
            SourceAction::Start { id } => {
                let script = &all[find(id)?];
                self.renewal.started(script);
                if !script.enabled {
                    return Err("请先启用这个音源".into());
                }
                let path = script.path.clone();
                // The result shows in its state.
                std::thread::spawn(move || lx_source::probe(&path).is_ok());
                Ok((None, format!("正在启动音源「{}」…", script.name)))
            }
            SourceAction::Move { id, delta } => {
                let at = find(id)?;
                let to = (at as i64 + *delta as i64).clamp(0, all.len() as i64 - 1) as usize;
                self.order = all.iter().map(|s| s.id.clone()).collect();
                let id = self.order.remove(at);
                self.order.insert(to, id);
                Ok((Some(("source_order", json(&self.order))), format!("「{}」现在排在第 {} 位", all[at].name, to + 1)))
            }
            SourceAction::Alerts { id, enabled } => {
                let name = &all[find(id)?].name;
                if *enabled { self.quiet.remove(id); } else { self.quiet.insert(id.clone()); }
                Ok((Some(("source_quiet", json(&self.quiet))), format!("「{name}」有新版本时{}提醒", if *enabled { "" } else { "不再" })))
            }
            SourceAction::Check { id } => {
                if !id.is_empty() {
                    find(id)?;
                }
                Ok((None, self.renewal.check(&all, id)?))
            }
            SourceAction::Update { id } => Ok((None, self.renewal.update(&all[find(id)?])?)),
            SourceAction::Address { id, url } => {
                let script = &all[find(id)?];
                let url = url.trim();
                if !url.is_empty() && !(url.starts_with("https://") || url.starts_with("http://")) {
                    return Err("请输入以 https:// 或 http:// 开头的音源链接".into());
                }
                if url.is_empty() || url == script.url { self.renewal.addresses.remove(id); } else { self.renewal.addresses.insert(id.clone(), url.into()); }
                self.renewal.readdressed(id);
                let message = if self.renewal.address(script).is_empty() { "已清除更新网址".into() } else { self.renewal.check(&all, id).unwrap_or_else(|_| "已保存更新网址".into()) };
                Ok((Some(("source_addresses", json(&self.renewal.addresses))), message))
            }
            SourceAction::Test { scripts, words } => {
                let chosen = if scripts.is_empty() {
                    all.iter().filter(|s| s.enabled).collect::<Vec<_>>()
                } else {
                    scripts.iter().map(|id| find(id).map(|at| &all[at])).collect::<Result<_, _>>()?
                };
                let mut words = words.clone();
                words.retain(|p, w| PLATFORMS.contains(&p.as_str()) && !w.trim().is_empty());
                if words.is_empty() {
                    words = self.words.clone();
                }
                let order = PLATFORMS.iter().filter_map(|p| Some((p.to_string(), words.get(*p)?.clone()))).collect();
                check::start(chosen.iter().map(|s| (s.name.clone(), s.path.clone())).collect(), order).map_err(|e| e.to_string())?;
                self.words = words;
                Ok((Some(("source_test_words", json(&self.words))), format!("正在测试 {} 个音源", chosen.len())))
            }
            SourceAction::StopTest => {
                check::stop();
                Ok((None, "已停止音源测试".into()))
            }
        }
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> SourcesDto {
        let on = gate.is_plugin_enabled(ID);
        let script = |s: ScriptInfo| {
            let state = lx_source::state(&s.path);
            let (note, remedy) = self.renewal.note(&s, &state);
            let url = self.renewal.address(&s);
            let (phase, error) = match state.phase {
                _ if !(on && s.enabled) => ("off", String::new()),
                Phase::Unknown => ("unknown", String::new()),
                Phase::Starting => ("starting", String::new()),
                Phase::Ready => ("ready", String::new()),
                Phase::Failed(e) => ("failed", e),
            };
            let ability = |p: &str| {
                let support = state.platforms.get(p).filter(|a| a.actions.iter().any(|a| a == "musicUrl"))?;
                let mut names: Vec<String> = support.qualities.iter().map(|q| quality::short(q).to_string()).collect();
                names.reverse();
                names.dedup();
                Some(SourceAbilityDto { platform: p.into(), label: platform_name(p).into(), qualities: names })
            };
            SourceScriptDto {
                phase: phase.into(),
                error,
                platforms: PLATFORMS.iter().filter_map(|p| ability(p)).collect(),
                local: state.platforms.get("local").is_some_and(|l| !l.actions.is_empty()),
                update_url: state.update.as_ref().map(|u| u.1.clone()).unwrap_or_default(),
                update: state.update.map(|u| u.0),
                alerts: !self.quiet.contains(&s.id),
                note,
                remedy: remedy.into(),
                running: state.running,
                memory_kb: if state.running { state.memory / 1024 } else { 0 },
                id: s.id,
                name: s.name,
                version: s.version,
                author: s.author,
                description: s.description,
                url,
                enabled: s.enabled,
            }
        };
        let report = check::report();
        let test = match report.as_deref() {
            None => SourceTestDto::default(),
            Some(r) => SourceTestDto {
                running: r.running,
                stopped: r.stopped,
                done: r.done,
                total: r.total,
                now: r.now.clone(),
                blocks: r.blocks.iter().map(block).collect(),
                ..Default::default()
            },
        };
        SourcesDto { enabled: on, scripts: self.sorted(gate).into_iter().map(script).collect(), test: SourceTestDto { words: self.words.clone(), ..test } }
    }
    pub fn close(&self) {
        check::stop();
    }
}
fn json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// Text for the playing file: short name, long description, and whether it is less than asked for.
pub(super) fn playing(status: &lx_runtime::player::Status, wanted: &str) -> (String, String, bool) {
    let Some(spec) = &status.spec else { return Default::default() };
    // Only scripts were asked for a certain quality.
    let asked = status.place.as_ref().filter(|p| !p.quality.is_empty()).map(|p| p.quality.as_str());
    let (level, lowered) = spec.against(asked.unwrap_or(""), status.duration as u64);
    let short = level.map(quality::short).unwrap_or_default();
    let short = if short.is_empty() { spec.format.to_uppercase() } else { short.to_string() };
    let mut detail = spec.text();
    if let Some(asked) = asked {
        if lowered {
            detail += &format!("，低于音源所说的{}", quality::label(asked));
        } else if asked != wanted && quality::label(asked) != quality::label(wanted) {
            detail += &format!("，这首歌没有{}", quality::label(wanted));
        }
    }
    (short, detail, lowered)
}
