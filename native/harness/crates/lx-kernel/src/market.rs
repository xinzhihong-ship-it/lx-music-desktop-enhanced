//! Plugins from the market, from files and from addresses. All of them go the same way: the package is
//! read and checked, the user sees what is really in it, and only then anything is written.
use super::*;
use crate::user_plugins::remove_user_plugin_file;
use lx_contract::{line_address, line_name, newer, ArrivedDto, ArrivedPluginDto, GitFile, LineDto, Lines, MarketAction, MarketArrival, MarketDto, MarketEntryDto, MarketIndex, MarketItem, MarketWant, OptionsAction, OptionsDto, PackageFile, Permission, PluginRuntime, LINES, MARKET, PACKAGE_ENDING};
use std::time::{Duration, Instant};

mod upkeep;

/// The usual market.
const USUAL: &str = "https://raw.githubusercontent.com/xinzhihong-ship-it/lx-music-plugins/main/index.json";
/// How long a list is good for who opens the page. It is small, and GitHub itself keeps it for five minutes.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// Settings of a manifest that name a file of the plugin.
const NAMED: [&str; 3] = ["script_file", "font_file", "picture"];

#[derive(Default)]
pub(super) struct Market {
    index: MarketIndex,
    /// How often `index` changed.
    turn: u64,
    /// The address of the user it was asked for, and every way to it with its address there.
    asked: String,
    ways: Vec<(String, String)>,
    /// The line that answered last, and the one the list came by.
    good: String,
    by: String,
    /// What the test of a line gave. None as long as it runs.
    tested: BTreeMap<String, Option<Result<u32, String>>>,
    state: &'static str,
    error: String,
    at: Option<Instant>,
    busy: String,
    /// What the package on its way has to be. None if it is from an address of the user.
    wanted: Option<MarketItem>,
    waiting: Option<Waiting>,
    upkeep: upkeep::Upkeep,
    entries: Memo<(u64, u64, u64), Shared<MarketEntryDto>>,
    pub(super) downloads: BTreeMap<String, Downloads>,
    pub(super) declined: BTreeMap<String, String>,
}
// Counts stay on the device. Retain at most seven UTC day buckets per plugin.
#[derive(Default, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(super) struct Downloads {
    total: u64,
    daily: BTreeMap<u64, u64>,
}
fn today() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs() / 86400
}
impl Downloads {
    fn record(&mut self, day: u64) {
        self.total = self.total.saturating_add(1);
        self.daily.retain(|&d, _| d <= day && day - d < 7);
        let count = self.daily.entry(day).or_default();
        *count = count.saturating_add(1);
    }
    fn week(&self, day: u64) -> u64 {
        self.daily.range(day.saturating_sub(6)..=day).fold(0u64, |n, (_, &v)| n.saturating_add(v))
    }
}
struct Waiting {
    shown: ArrivedDto,
    manifests: Vec<(String, PluginManifest)>,
    files: Vec<PackageFile>,
}

/// The servers it may ask, `*` for all of them. Nobody limits those of a source, whatever its manifest says.
fn domains(m: &PluginManifest) -> Vec<String> {
    if m.group == PluginGroup::Source {
        return vec!["*".into()];
    }
    m.permissions.iter().filter_map(|p| if let Permission::NetDomains(d) = p { Some(d.clone()) } else { None }).flatten().collect()
}
fn commands(m: &PluginManifest) -> Vec<String> {
    m.permissions.iter().filter_map(|p| if let Permission::Commands(c) = p { Some(c.clone()) } else { None }).flatten().collect()
}
/// The files a manifest names.
fn named(m: &PluginManifest) -> Vec<String> {
    NAMED.iter().filter_map(|k| m.config[*k].as_str()).filter(|rel| security::is_safe_plugin_relpath(rel) && Path::new(rel).extension().is_some()).map(|rel| rel.replace('\\', "/")).collect()
}
fn is_script(name: &str) -> bool {
    name.len() > 3 && name.is_char_boundary(name.len() - 3) && name[name.len() - 3..].eq_ignore_ascii_case(".js")
}
/// The manifest of a source without the address it came from: that is often made for one person.
fn for_others(manifest: &[u8]) -> Option<Vec<u8>> {
    let mut m: serde_json::Value = serde_json::from_slice(manifest.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(manifest)).ok()?;
    m["config"]["import_source"] = serde_json::json!({ "type": "local" });
    if m["version"].as_str().is_none_or(|v| v.trim().is_empty()) {
        m["version"] = "1.0.0".into();
    }
    serde_json::to_vec_pretty(&m).ok()
}
fn same_path(a: &str, b: &str) -> bool {
    a.replace('\\', "/").to_lowercase() == b.replace('\\', "/").to_lowercase()
}
/// Whatever lies in a folder belongs to the plugin. What lies beside the folders is about the package.
fn fits_a_plugin(path: &str) -> bool {
    path.contains('/')
}
/// A file beside the index, or anywhere else.
fn beside(index: &str, file: &str) -> Option<String> {
    if file.starts_with("https://") {
        return Some(file.into());
    }
    let index = index.split(['?', '#']).next()?;
    (security::is_safe_plugin_relpath(file)).then(|| format!("{}/{}", index.rsplit_once('/').map_or(index, |i| i.0), file.split('/').map(escaped).collect::<Vec<_>>().join("/")))
}
fn escaped(part: &str) -> String {
    part.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

impl Kernel {
    pub(super) fn market_dto(&self, options: &OptionsDto) -> MarketDto {
        let m = &self.market;
        let address = options.market.as_str();
        // Another address was written into the settings meanwhile.
        let known = m.asked == address;
        let day = today();
        let local_stats = known && !m.index.plugins.iter().any(|i| i.downloads.is_some() || i.downloads_7d.is_some());
        let items = m.entries.get((m.turn, self.records.version(), day), || {
            let of = |item: &MarketItem| {
                let mut item = item.clone();
                if local_stats {
                    let counts = m.downloads.get(&item.id);
                    item.downloads = counts.map(|c| c.total);
                    item.downloads_7d = counts.map(|c| c.week(day));
                }
                let installed = self.records.get(&item.id).filter(|r| !r.built_in).map(|r| r.manifest.version.clone());
                let update = installed.as_ref().is_some_and(|v| newer(&item.version, v));
                MarketEntryDto {
                    kind: PluginGroup::from_id(&item.group).label_zh(),
                    installed: installed.map(|v| if v.is_empty() { "?".into() } else { v }).unwrap_or_default(),
                    update,
                    too_old: newer(&item.player, env!("CARGO_PKG_VERSION")),
                    item,
                }
            };
            Arc::new(m.index.plugins.iter().map(of).collect())
        });
        MarketDto {
            name: if m.index.name.is_empty() || !known { "插件市场".into() } else { m.index.name.clone() },
            address: address.into(),
            submit: if known { m.index.submit.clone() } else { String::new() },
            state: if known { m.state.into() } else { String::new() },
            error: if known { m.error.clone() } else { String::new() },
            updates: if known { items.iter().filter(|i| i.update && !i.too_old).count() } else { 0 },
            items: if known { items } else { Default::default() },
            local_stats,
            busy: m.busy.clone(),
            updating: self.updating(),
            waiting: m.waiting.as_ref().map(|w| w.shown.clone()),
            by: if known && !m.by.is_empty() { line_name(&m.by).into() } else { String::new() },
            lines: self.lines_dto(options),
        }
    }
    fn lines_dto(&self, options: &OptionsDto) -> Vec<LineDto> {
        let lines = Lines::of(options);
        let one = |(address, on): (&str, bool)| {
            let (state, ms, error) = match self.market.tested.get(address) {
                None => ("", 0, ""),
                Some(None) => ("testing", 0, ""),
                Some(Some(Ok(ms))) => ("ok", *ms, ""),
                Some(Some(Err(e))) => ("failed", 0, e.as_str()),
            };
            LineDto { address: address.into(), name: line_name(address).into(), own: !LINES.iter().any(|l| l.1 == address), on, first: address == lines.first, state: state.into(), ms, error: error.into() }
        };
        lines.all().map(one).collect()
    }
    fn lines(&self) -> Lines {
        let Some(set) = self.runtime.as_ref().map(|rt| rt.config(MARKET)) else { return Lines::default() };
        let texts = |key: &str| set[key].as_array().into_iter().flatten().filter_map(|l| Some(l.as_str()?.to_owned())).collect();
        Lines { own: texts("lines"), off: texts("lines_off"), first: set["line_first"].as_str().unwrap_or_default().into() }
    }
    /// Every address of a file, without the names of the lines.
    fn ways_to(&self, url: &str) -> Vec<String> {
        self.lines().to(url, &self.market.good).into_iter().map(|w| w.1).collect()
    }
    fn set_lines(&mut self, settings: serde_json::Value) -> Result<(), String> {
        self.execute(KernelCommand::Options { action: OptionsAction::Set { settings } }).map(drop)
    }
    /// A line that was named by its address, however that was typed.
    fn known_line(&self, typed: &str) -> Result<(Lines, String), String> {
        let (lines, line) = (self.lines(), line_address(typed)?);
        if lines.all().any(|l| l.0 == line) { Ok((lines, line)) } else { Err("没有这条线路".into()) }
    }
    fn test_lines(&mut self, only: Option<&str>) -> Result<(), String> {
        let file = GitFile::of(USUAL).ok_or("地址无效")?;
        let all: Vec<(String, String)> = self.lines().all().filter(|l| only.is_none_or(|o| o == l.0)).filter_map(|l| Some((l.0.to_owned(), file.on(l.0)?))).collect();
        self.runtime.as_mut().ok_or("运行时未就绪")?.market_fetch(MarketWant::Lines(all.clone()))?;
        self.market.tested.extend(all.into_iter().map(|l| (l.0, None)));
        Ok(())
    }
    /// Other lines may reach what could not be reached before.
    fn try_again(&mut self) {
        if self.market.state == "failed" {
            let _ = self.change_market(MarketAction::Refresh { quiet: false });
        }
    }
    fn market_address(&self) -> String {
        self.runtime.as_ref().and_then(|rt| Some(rt.config(MARKET)["market"].as_str()?.to_owned())).unwrap_or_default()
    }

    pub(super) fn change_market(&mut self, action: MarketAction) -> Result<String, String> {
        let on = self.records.get(MARKET).is_some_and(|r| r.enabled);
        if !on && !matches!(action, MarketAction::Import { .. } | MarketAction::Confirm | MarketAction::Cancel | MarketAction::Pack { .. }) {
            return Err("插件市场已停用，请在插件中心启用".into());
        }
        match action {
            MarketAction::Refresh { quiet } => {
                let address = self.market_address();
                let m = &self.market;
                let old = m.at.is_none_or(|at| at.elapsed() > if m.state == "ready" { FRESH } else { Duration::from_secs(20) });
                if m.asked == address && (m.state == "loading" || quiet && !old) {
                    return Ok("ok".into());
                }
                let ways = self.lines().to_list(if address.is_empty() { USUAL } else { &address }, &self.market.good);
                let urls = ways.iter().map(|w| w.1.clone()).collect();
                let rt = self.runtime.as_mut().ok_or("运行时未就绪")?;
                let begun = rt.market_fetch(MarketWant::Index(urls));
                let m = &mut self.market;
                if m.asked != address {
                    m.index = MarketIndex::default();
                    m.turn += 1;
                }
                (m.asked, m.ways) = (address, ways);
                m.at = Some(Instant::now());
                match begun {
                    Ok(()) => (m.state, m.error) = ("loading", String::new()),
                    Err(e) => (m.state, m.error) = ("failed", e),
                }
                Ok("ok".into())
            }
            MarketAction::Address { url } => {
                let url = url.trim().to_owned();
                self.execute(KernelCommand::Options { action: lx_contract::OptionsAction::Set { settings: serde_json::json!({ "market": url }) } })?;
                self.change_market(MarketAction::Refresh { quiet: false })?;
                Ok(if url.is_empty() { "已换回默认的插件市场" } else { "已更换插件市场" }.into())
            }
            MarketAction::AddLine { address } => {
                let (mut lines, line) = (self.lines(), line_address(&address)?);
                let name = line_name(&line).to_owned();
                if lines.all().any(|l| l.0 == line) {
                    return Err(format!("已经有「{name}」这条线路了"));
                }
                lines.own.push(line.clone());
                self.set_lines(serde_json::json!({ "lines": lines.own }))?;
                self.test_lines(Some(&line))?;
                self.try_again();
                Ok(format!("已添加线路「{name}」"))
            }
            MarketAction::RemoveLine { address } => {
                let (mut lines, line) = self.known_line(&address)?;
                if !lines.own.contains(&line) {
                    return Err("内置的线路不能删除，可以停用".into());
                }
                if lines.all().filter(|l| l.1 && l.0 != line).count() == 0 {
                    return Err("至少要留一条线路".into());
                }
                lines.own.retain(|l| *l != line);
                self.set_lines(serde_json::json!({ "lines": lines.own }))?;
                self.market.tested.remove(&line);
                Ok(format!("已删除线路「{}」", line_name(&line)))
            }
            MarketAction::SwitchLine { address, on } => {
                let (mut lines, line) = self.known_line(&address)?;
                lines.off.retain(|l| *l != line);
                if !on {
                    lines.off.push(line.clone());
                    if !lines.all().any(|l| l.1) {
                        return Err("至少要留一条线路".into());
                    }
                }
                let first = if !on && lines.first == line { String::new() } else { lines.first };
                self.set_lines(serde_json::json!({ "lines_off": lines.off, "line_first": first }))?;
                if on {
                    self.try_again();
                }
                Ok("ok".into())
            }
            MarketAction::FirstLine { address } if address.trim().is_empty() => {
                self.set_lines(serde_json::json!({ "line_first": "" }))?;
                Ok("下载线路改为自动选择".into())
            }
            MarketAction::FirstLine { address } => {
                let (mut lines, line) = self.known_line(&address)?;
                lines.off.retain(|l| *l != line);
                self.set_lines(serde_json::json!({ "lines_off": lines.off, "line_first": line }))?;
                self.try_again();
                Ok(format!("以后先走「{}」，连不上时自动换其他线路", line_name(&line)))
            }
            MarketAction::TestLines => {
                self.test_lines(None)?;
                Ok("ok".into())
            }
            MarketAction::Install { id } => {
                self.step_aside();
                self.fetch_item(&id)
            }
            MarketAction::Check => self.check_versions(),
            MarketAction::UpdateAll => self.update_all(),
            MarketAction::Later => self.not_these(),
            MarketAction::Import { url, path } if path.is_empty() => {
                let url = url.trim().to_owned();
                if url.split(['?', '#']).next().is_some_and(is_script) {
                    return self.execute(KernelCommand::ImportLxSourceOnline { url });
                }
                self.step_aside();
                self.fetch_package(MarketWant::Package { urls: self.ways_to(&url), sha256: String::new() }, url)?;
                self.market.wanted = None;
                Ok("ok".into())
            }
            MarketAction::Import { path, .. } => {
                let path = PathBuf::from(path.trim());
                let raw = std::fs::read(&path).map_err(|e| format!("读取失败：{e}"))?;
                self.take_package(&raw, &path.file_name().unwrap_or_default().to_string_lossy())
            }
            MarketAction::Confirm => {
                let waiting = self.market.waiting.take().ok_or("没有等待安装的插件")?;
                let result = self.install_held(&waiting);
                if let Ok(news) = &result {
                    if !self.update_agreed(&waiting.shown.from) {
                        self.set_notice(news.clone());
                    }
                }
                result
            }
            MarketAction::Cancel => {
                self.cancel_updates();
                if let Some(rt) = self.runtime.as_mut() {
                    rt.market_give_up();
                }
                let m = &mut self.market;
                (m.waiting, m.wanted) = (None, None);
                m.busy.clear();
                Ok("ok".into())
            }
            MarketAction::Pack { plugin_id, target_path } => {
                let (name, raw) = self.package_of(&plugin_id)?;
                std::fs::write(&target_path, raw).map_err(|e| format!("保存失败：{e}"))?;
                let news = format!("已打包「{name}」");
                self.set_notice(news.clone());
                Ok(news)
            }
        }
    }
    fn fetch_item(&mut self, id: &str) -> Result<String, String> {
        let item = self.market.index.plugins.iter().find(|i| i.id == id).cloned().ok_or("市场里没有这个插件，请刷新")?;
        if newer(&item.player, env!("CARGO_PKG_VERSION")) {
            return Err(format!("「{}」需要播放器 {} 或更新的版本", item.name, item.player));
        }
        if item.sha256.len() != 64 {
            return Err("市场没有登记这个插件的校验值，不能安装".into());
        }
        let index = if self.market.asked.is_empty() { USUAL } else { &self.market.asked };
        let urls = self.ways_to(&beside(index, &item.file).ok_or("市场登记的文件地址无效")?);
        self.fetch_package(MarketWant::Package { urls, sha256: item.sha256.clone() }, id.to_owned())?;
        self.market.wanted = Some(item);
        Ok("ok".into())
    }
    fn fetch_package(&mut self, want: MarketWant, busy: String) -> Result<(), String> {
        self.runtime.as_mut().ok_or("运行时未就绪")?.market_fetch(want)?;
        self.market.waiting = None;
        self.market.busy = busy;
        Ok(())
    }

    /// What came over the network since the last time.
    pub(super) fn poll_market(&mut self) {
        let all = self.runtime.as_mut().map(|rt| rt.market_arrived()).unwrap_or_default();
        for one in all {
            match one {
                // The address was changed meanwhile.
                MarketArrival::Index(Ok((from, _))) if !self.market.ways.iter().any(|w| w.1 == from) => {}
                MarketArrival::Index(Ok((from, mut index))) => {
                    let mut seen = HashSet::new();
                    index.plugins.retain(|p| !p.id.is_empty() && !self.builtin_ids.contains(&p.id) && seen.insert(p.id.clone()));
                    let m = &mut self.market;
                    m.by = m.ways.iter().find(|w| w.1 == from).map(|w| w.0.clone()).unwrap_or_default();
                    if !m.by.is_empty() {
                        m.good = m.by.clone();
                    }
                    (m.index, m.state) = (index, "ready");
                    m.turn += 1;
                    m.error.clear();
                    self.heard_of_versions(None);
                }
                MarketArrival::Index(Err(e)) => {
                    self.heard_of_versions(Some(&e));
                    (self.market.state, self.market.error) = ("failed", e);
                }
                MarketArrival::Line(line, result) => {
                    // It may have been removed meanwhile.
                    if let Some(one) = self.market.tested.get_mut(&line) {
                        *one = Some(result);
                    }
                }
                MarketArrival::Package(got) => {
                    let from = std::mem::take(&mut self.market.busy);
                    let item = self.market.wanted.take();
                    let shown = item.as_ref().map_or(from, |i| i.name.clone());
                    if let Some(done) = got.as_ref().ok().filter(|_| item.is_none()).and_then(|files| self.official_package(files)) {
                        if let Err(e) = done {
                            self.set_notice(e);
                        }
                        continue;
                    }
                    let result = got.and_then(|files| self.look_into(files, &shown, item.as_ref()));
                    // Count one verified market download, never a local import, failed
                    // integrity check, relay retry, confirmation or activation.
                    if let (Ok(_), Some(offered)) = (&result, &item) {
                        self.market.downloads.entry(offered.id.clone()).or_default().record(today());
                        self.market.turn += 1;
                        self.write_choices();
                    }
                    match self.update_came(item.as_ref(), result) {
                        Some(Ok(waiting)) => self.market.waiting = Some(waiting),
                        Some(Err(e)) => self.set_notice(format!("插件没有安装：{e}")),
                        None => {}
                    }
                }
            }
        }
        self.keep_up();
    }

    /// Plugins of connected devices, and those of this one for them.
    pub(super) fn poll_shared(&mut self) {
        let Some(rt) = self.runtime.as_mut() else { return };
        let (new, wanted) = (rt.take_plugins(), rt.wants_plugins());
        let mut done: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for one in new {
            let fits = |w: Waiting| if w.manifests.len() == 1 && w.manifests[0].1.id == one.id { Ok(w) } else { Err("内容与名称不符".to_owned()) };
            match self.look_into(one.files, &one.from, None).and_then(fits).and_then(|w| self.install(&w)) {
                Ok(_) => done.entry(one.from).or_default().push(one.name),
                Err(e) => self.set_notice(format!("插件「{}」未能同步：{e}", one.name)),
            }
        }
        for (from, names) in done {
            self.set_notice(format!("已从「{from}」同步插件「{}」", names.join("」「")));
        }
        if !wanted {
            return;
        }
        let of = |r: &PluginRecord| {
            let m = &r.manifest;
            let mut files: Vec<(String, PathBuf)> = Vec::new();
            for rel in self.files_of(m).into_iter().map(|rel| rel.replace('\\', "/")).filter(|rel| security::is_safe_plugin_relpath(rel)) {
                if !files.iter().any(|f| same_path(&f.0, &rel)) {
                    files.push((rel.clone(), self.plugins_dir.join(rel)));
                }
            }
            // Of a theme or a font only one is in use, and the others are wanted as well.
            lx_contract::SharedPlugin { id: m.id.clone(), name: m.name.clone(), version: m.version.clone(), enabled: r.enabled || m.group.is_exclusive(), files }
        };
        let own = |r: &&PluginRecord| !r.built_in && r.manifest.group != PluginGroup::Source && !matches!(r.security, SecurityLevel::Blocked(_)) && r.problem.is_empty();
        let all = self.records.values().filter(own).map(of).collect();
        if let Some(rt) = self.runtime.as_mut() {
            rt.share_plugins(all);
        }
    }

    /// Settings of a connected device, once the sources and plugins that came with them are in place.
    pub(super) fn poll_settings(&mut self) {
        // A look at the state and every command come by here again.
        if self.copying || !self.runtime.as_mut().is_some_and(|rt| rt.wants_settings()) {
            return;
        }
        self.copying = true;
        let now = self.snapshot("");
        if let Some(moved) = self.runtime.as_mut().and_then(|rt| rt.settings(&now)) {
            for cmd in moved.commands {
                // Another kind of device does not have everything. That is no news for the user.
                let _ = self.execute(cmd);
            }
            if !moved.text.is_empty() {
                self.set_notice(moved.text);
            }
        }
        self.copying = false;
    }

    /// A package the user has as a file. It waits for `confirm` then. A source is often just its script.
    pub fn take_package(&mut self, raw: &[u8], name: &str) -> Result<String, String> {
        if is_script(name) {
            return self.install_lx_source_content(&String::from_utf8_lossy(raw), &name[..name.len() - 3], None, true);
        }
        let files = self.runtime.as_ref().ok_or("运行时未就绪")?.unpack(raw)?;
        if let Some(done) = self.official_package(&files) {
            return done;
        }
        let waiting = self.look_into(files, name, None)?;
        self.market.waiting = Some(waiting);
        Ok("ok".into())
    }

    /// All files of a plugin that is here.
    fn files_of(&self, m: &PluginManifest) -> Vec<String> {
        let more = self.packages.get(&m.id).into_iter().flatten().cloned();
        let programs = programs(m).into_iter().filter_map(|name| {
            let path = lx_contract::brought(&name, &self.plugins_dir).filter(|p| p.is_file())?;
            Some(path.strip_prefix(&self.plugins_dir).ok()?.to_string_lossy().replace('\\', "/"))
        });
        let mut all: Vec<String> = Vec::new();
        for rel in m.source_path.iter().cloned().chain(named(m)).chain(more).chain(programs).chain(self.beside_it(m)) {
            if !all.iter().any(|a| same_path(a, &rel)) {
                all.push(rel);
            }
        }
        all
    }
    /// Whatever its maker put into the folder with its name: `scripts/shows/` beside `scripts/shows.plugin.json`.
    fn beside_it(&self, m: &PluginManifest) -> Vec<String> {
        let Some(own) = m.source_path.as_deref().and_then(|p| p.strip_suffix(".plugin.json")) else { return Vec::new() };
        let (mut folders, mut all) = (vec![own.replace('\\', "/")], Vec::new());
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(self.plugins_dir.join(&folder)).into_iter().flatten().flatten() {
                let Some(name) = entry.file_name().to_str().filter(|n| !n.starts_with('.')).map(|n| format!("{folder}/{n}")) else { continue };
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() && name.matches('/').count() < 12 => folders.push(name),
                    Ok(kind) if kind.is_file() && !name.ends_with(".plugin.json") && all.len() < 4000 => all.push(name),
                    _ => {}
                }
            }
        }
        all.sort();
        all
    }
    pub(super) fn offered(&self, id: &str) -> Option<&MarketItem> {
        self.market.index.plugins.iter().find(|i| i.id == id)
    }
    /// The files only this plugin uses.
    pub(super) fn only_its(&self, m: &PluginManifest) -> Vec<String> {
        let others: Vec<String> = self.records.values().filter(|r| !r.built_in && r.manifest.id != m.id).flat_map(|r| self.files_of(&r.manifest)).collect();
        self.files_of(m).into_iter().filter(|f| !others.iter().any(|o| same_path(o, f))).collect()
    }

    fn look_into(&self, files: Vec<PackageFile>, from: &str, item: Option<&MarketItem>) -> Result<Waiting, String> {
        let size = files.iter().map(|f| f.data.len() as u64).sum();
        // `OTHERP~1.JS` is a second name that Windows gives to a file with a long one.
        let short = |path: &str| path.as_bytes().windows(2).any(|w| w[0] == b'~' && w[1].is_ascii_digit());
        let hidden = |path: &str| path.starts_with("__MACOSX/") || path.split('/').any(|p| p.starts_with('.'));
        let mut files: Vec<PackageFile> = files.into_iter().filter(|f| security::is_safe_plugin_relpath(&f.path) && !hidden(&f.path) && !short(&f.path)).collect();
        let mut manifests: Vec<(String, PluginManifest)> = Vec::new();
        for f in files.iter().filter(|f| f.path.ends_with(".plugin.json")) {
            let text = f.data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&f.data);
            let m: PluginManifest = serde_json::from_slice(text).map_err(|e| format!("{} 有错，{}", f.path, config::explain(&e)))?;
            if f.path.starts_with("overrides/") || self.builtin_ids.contains(&m.id) {
                return Err(format!("「{}」与内置插件同名，不能从包里安装", m.name));
            }
            let fine = m.id.len() <= 100 && m.id.contains('.') && m.id.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
            if !fine || m.name.trim().is_empty() {
                return Err(format!("{} 的 id 或名称无效", f.path));
            }
            if matches!(m.runtime, PluginRuntime::NativeBuiltin | PluginRuntime::ExternalProcess) {
                return Err(format!("「{}」的运行方式播放器不认识。脚本写 sandboxed-script，要启动程序就在 permissions 里写 programs", m.name));
            }
            if let SecurityLevel::Blocked(why) = security::audit_manifest(&m) {
                return Err(format!("「{}」没有通过安全检查：{why}", m.name));
            }
            if manifests.iter().any(|(_, o)| o.id == m.id) {
                return Err(format!("包里有两个「{}」", m.id));
            }
            if let Some(rel) = ["script_file", "font_file"].iter().filter_map(|k| m.config[*k].as_str()).find(|rel| !files.iter().any(|f| f.path == *rel)) {
                return Err(format!("「{}」缺少文件 {rel}", m.name));
            }
            manifests.push((f.path.clone(), m));
        }
        if manifests.is_empty() {
            return Err("包里没有插件，缺少 .plugin.json 文件".into());
        }
        if let Some(item) = item {
            if !manifests.iter().any(|(_, m)| m.id == item.id && m.version == item.version) {
                return Err("包里的插件与市场登记的不一致".into());
            }
        }
        files.retain(|f| manifests.iter().any(|(path, m)| *path == f.path || named(m).contains(&f.path)) || fits_a_plugin(&f.path) && !f.path.ends_with(".plugin.json"));
        // Two names for one file on systems where capital letters do not count.
        for (i, f) in files.iter().enumerate() {
            if files[..i].iter().any(|o| same_path(&o.path, &f.path)) {
                return Err(format!("包里有两个 {}", f.path));
            }
        }
        for rec in self.records.values().filter(|r| !r.built_in && !manifests.iter().any(|(_, m)| m.id == r.manifest.id)) {
            let own = self.files_of(&rec.manifest);
            if let Some(f) = files.iter().find(|f| own.iter().any(|o| same_path(o, &f.path))) {
                return Err(format!("包里的 {} 会覆盖插件「{}」的文件", f.path, rec.manifest.name));
            }
        }
        let plugins = manifests.iter().map(|(_, m)| {
            let old = self.records.get(&m.id).map(|r| &r.manifest);
            let (hosts, before) = (domains(m), old.map(domains).unwrap_or_default());
            ArrivedPluginDto {
                id: m.id.clone(),
                name: m.name.clone(),
                version: m.version.clone(),
                author: m.author.clone(),
                description: m.description.clone(),
                kind: m.group.label_zh(),
                replaces: old.map(|o| if o.version.is_empty() { "?".into() } else { o.version.clone() }).unwrap_or_default(),
                new_hosts: if old.is_some() { hosts.iter().filter(|h| !before.contains(h)).cloned().collect() } else { Vec::new() },
                hosts,
                commands: commands(m),
                programs: programs(m),
                chosen_later: m.group.is_exclusive(),
            }
        });
        let shown = ArrivedDto { from: from.into(), checked: item.is_some(), size, files: files.len(), plugins: plugins.collect(), notes: weigh::arrived(&files) };
        Ok(Waiting { shown, manifests, files })
    }

    /// Writes all files or none.
    fn install(&mut self, waiting: &Waiting) -> Result<String, String> {
        let dir = self.plugins_dir.clone();
        let old: Vec<String> = waiting.manifests.iter().filter_map(|(_, m)| self.records.get(&m.id)).flat_map(|r| self.files_of(&r.manifest)).collect();
        let shared = |k: &Self, rel: &str| k.records.values().any(|r| !waiting.manifests.iter().any(|(_, m)| m.id == r.manifest.id) && k.files_of(&r.manifest).iter().any(|o| same_path(o, rel)));
        let same = |f: &PackageFile| std::fs::read(dir.join(&f.path)).is_ok_and(|now| now == f.data);
        let new: Vec<&PackageFile> = waiting.files.iter().filter(|f| !same(f)).collect();
        for (_, m) in &waiting.manifests {
            self.hide_font(&m.id);
        }
        // First everything beside its place, then all at once.
        let stage = dir.join(".incoming");
        let _ = std::fs::remove_dir_all(&stage);
        let staged = std::fs::create_dir_all(&stage).and_then(|()| new.iter().enumerate().try_for_each(|(i, f)| std::fs::write(stage.join(i.to_string()), &f.data)));
        if let Err(e) = staged {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(format!("写入失败：{e}"));
        }
        let mut away: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut placed: Vec<PathBuf> = Vec::new();
        let done = (|| -> std::io::Result<()> {
            for f in &new {
                let full = dir.join(&f.path);
                if full.exists() {
                    let copy = stage.join(format!("old-{}", away.len()));
                    std::fs::rename(&full, &copy)?;
                    away.push((full, copy));
                }
            }
            for (i, f) in new.iter().enumerate() {
                let full = dir.join(&f.path);
                if let Some(parent) = full.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::rename(stage.join(i.to_string()), &full)?;
                placed.push(full);
            }
            Ok(())
        })();
        if let Err(e) = done {
            for full in placed {
                let _ = std::fs::remove_file(full);
            }
            for (full, copy) in away {
                let _ = std::fs::rename(copy, full);
            }
            let _ = std::fs::remove_dir_all(&stage);
            self.show_fonts();
            return Err(format!("写入失败：{e}，原来的插件没有改动"));
        }
        // What was there before stays to be had, like removed plugins.
        for (full, copy) in away {
            let _ = std::fs::rename(copy, self.place_in_bin(&full));
        }
        let _ = std::fs::remove_dir_all(&stage);
        for rel in old.iter().filter(|rel| !waiting.files.iter().any(|f| same_path(&f.path, rel)) && !shared(self, rel)) {
            let _ = remove_user_plugin_file(&dir, rel);
        }

        let all_named: Vec<String> = waiting.manifests.iter().flat_map(|(path, m)| named(m).into_iter().chain([path.clone()])).collect();
        let more: Vec<String> = waiting.files.iter().map(|f| f.path.clone()).filter(|p| !all_named.contains(p)).collect();
        let fresh: Vec<&PluginManifest> = waiting.manifests.iter().map(|(_, m)| m).filter(|m| !self.records.contains_key(&m.id)).collect();
        for (_, m) in &waiting.manifests {
            if more.is_empty() { self.packages.remove(&m.id) } else { self.packages.insert(m.id.clone(), more.clone()) };
        }
        self.reload_user_plugins();
        for (_, m) in &waiting.manifests {
            self.may_be_run(m);
        }
        // The one that was asked first stays the first.
        let alone = !self.records.values().any(|r| r.manifest.group == PluginGroup::Source && !r.built_in && r.enabled);
        let mut later = Vec::new();
        for m in &fresh {
            // One that wants to run programs waits until the user has agreed.
            let asks = self.records.get(&m.id).is_none_or(|r| !r.asks.is_empty());
            if m.group.is_exclusive() || asks {
                later.push(m.name.clone());
            } else {
                self.activate_plugin(&m.id);
            }
        }
        self.save_choices();
        let sources: Vec<String> = fresh.iter().filter(|m| m.group == PluginGroup::Source).map(|m| m.id.clone()).collect();
        if let Some(first) = sources.first().filter(|_| alone) {
            let _ = self.execute(KernelCommand::SetActiveLxSource { source_id: first.clone() });
        }
        self.poll_runtime();
        // Learns what they can do.
        for id in sources {
            let _ = self.execute(KernelCommand::Sources { action: lx_contract::SourceAction::Start { id } });
        }
        let names = waiting.manifests.iter().map(|(_, m)| format!("「{}」", m.name)).collect::<String>();
        // Where to look for it, if that is one place.
        let places: std::collections::BTreeSet<String> = waiting.manifests.iter().filter_map(|(_, m)| Some(PluginGroup::from_id(&self.place_of(self.records.get(&m.id)?)).label_zh())).collect();
        let place = places.first().filter(|_| places.len() == 1).map(|p| format!("，在「{p}」分类里")).unwrap_or_default();
        Ok(match (fresh.is_empty(), later.is_empty()) {
            (true, _) => format!("已更新{names}"),
            (_, true) => format!("已安装{names}{place}"),
            _ => format!("已安装{names}{place}，选用后生效"),
        })
    }
    /// Programs that came in the package have to be marked as such where the system wants it.
    #[cfg(unix)]
    fn may_be_run(&self, m: &PluginManifest) {
        use std::os::unix::fs::PermissionsExt;
        for path in programs(m).iter().filter_map(|name| lx_contract::brought(name, &self.plugins_dir)) {
            if let Ok(about) = std::fs::metadata(&path) {
                let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(about.permissions().mode() | 0o500));
            }
        }
    }
    #[cfg(not(unix))]
    fn may_be_run(&self, _: &PluginManifest) {}
    fn place_in_bin(&self, full: &Path) -> PathBuf {
        let bin = self.plugins_dir.join(".removed");
        let _ = std::fs::create_dir_all(&bin);
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let name = full.file_name().and_then(|n| n.to_str()).unwrap_or("plugin");
        (0..).map(|n| bin.join(format!("{}-{name}.bak", stamp + n))).find(|p| !p.exists()).expect("a free name")
    }
    /// The files that came with a plugin besides those it names, unless another one uses them.
    pub(super) fn forget_package(&mut self, id: &str) -> Vec<String> {
        let files = self.packages.remove(id).unwrap_or_default();
        files.into_iter().filter(|f| !self.packages.values().flatten().any(|o| same_path(o, f))).collect()
    }

    /// A plugin of the user as a package, with its name.
    pub fn package_of(&self, id: &str) -> Result<(String, Vec<u8>), String> {
        let rec = self.records.get(id).ok_or("插件不存在")?;
        let m = &rec.manifest;
        if rec.built_in {
            return Err("内置插件不用打包，每个播放器都有".into());
        }
        let raw = self.runtime.as_ref().ok_or("运行时未就绪")?.pack(&self.files_for(m)?)?;
        Ok((m.name.clone(), raw))
    }
    /// Its files as others get them.
    pub(super) fn files_for(&self, m: &PluginManifest) -> Result<Vec<PackageFile>, String> {
        let mut files: Vec<PackageFile> = Vec::new();
        for rel in self.files_of(m) {
            let rel = rel.replace('\\', "/");
            if files.iter().any(|f| same_path(&f.path, &rel)) || !security::is_safe_plugin_relpath(&rel) {
                continue;
            }
            let mut data = std::fs::read(self.plugins_dir.join(&rel)).map_err(|e| format!("读取 {rel} 失败：{e}"))?;
            if m.group == PluginGroup::Source && m.source_path.as_ref().is_some_and(|own| same_path(own, &rel)) {
                data = for_others(&data).ok_or("插件清单有错")?;
            }
            files.push(PackageFile { path: rel, data });
        }
        Ok(files)
    }
    /// What the file of the package is called: the last part of the id and the version.
    pub fn package_name(&self, id: &str) -> String {
        let version = self.records.get(id).map(|r| r.manifest.version.clone()).unwrap_or_default();
        let name = format!("{}-{version}", id.rsplit('.').next().unwrap_or(id));
        let name: String = name.trim_end_matches('-').chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
        format!("{name}.{PACKAGE_ENDING}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn counts_roll_over_without_losing_the_total() {
        let mut c = Downloads::default();
        for day in 1..=10 { c.record(day); }
        c.record(10);
        assert_eq!((c.total, c.daily.len(), c.week(10), c.week(11), c.week(17)), (11, 7, 8, 7, 0));
        let old: MarketItem = serde_json::from_value(json!({"id":"user.a"})).unwrap();
        let new: MarketItem = serde_json::from_value(json!({"id":"user.b","downloads":81,"downloads_7d":0})).unwrap();
        assert_eq!((old.downloads, new.downloads, new.downloads_7d), (None, Some(81), Some(0)));
    }

    fn kernel(name: &str) -> Kernel {
        let dir = std::env::temp_dir().join(format!("lx-market-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Kernel::new(dir)
    }
    fn manifest(id: &str, version: &str, more: serde_json::Value) -> serde_json::Value {
        let mut m = json!({
            "id": id, "name": "甲", "version": version, "group": "integration", "runtime": "sandboxed-script", "author": "a", "description": "", "provides": [],
            "permissions": [{ "kind": "net-domains", "scope": ["a.example"] }], "platforms": [], "editable": true, "config": { "script_file": "scripts/a.js" }
        });
        m.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        m
    }
    fn file(path: &str, data: impl ToString) -> PackageFile {
        PackageFile { path: path.into(), data: data.to_string().into_bytes() }
    }
    fn package(version: &str, script: &str) -> Vec<PackageFile> {
        vec![file("scripts/a.plugin.json", manifest("user.x.a", version, json!({}))), file("scripts/a.js", script)]
    }

    #[test]
    fn a_plugin_comes_changes_and_goes() {
        let mut k = kernel("life");
        let mut files = package("1.0", "one");
        files.extend([file("a/pic.png", "p"), file("a/run.exe", "MZ"), file("run.exe", "MZ"), file("readme.md", "x"), file(".hidden/a.js", "x"), file("__MACOSX/a/b.js", "x")]);
        let waiting = k.look_into(files, "x", None).unwrap();
        assert_eq!(waiting.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["scripts/a.plugin.json", "scripts/a.js", "a/pic.png", "a/run.exe"]);
        assert!(!k.plugins_dir.join("scripts").exists(), "nothing is written before the user agrees");
        k.install(&waiting).unwrap();
        assert!(k.records["user.x.a"].enabled);
        assert!(!k.plugins_dir.join(".incoming").exists());
        k.toggle_plugin("user.x.a");

        // The next version asks another server and has no picture any more.
        let mut next = package("1.1", "two");
        next[0] = file("scripts/a.plugin.json", manifest("user.x.a", "1.1", json!({ "permissions": [{ "kind": "net-domains", "scope": ["a.example", "b.example"] }] })));
        let waiting = k.look_into(next, "x", None).unwrap();
        assert_eq!((waiting.shown.plugins[0].replaces.as_str(), &waiting.shown.plugins[0].new_hosts), ("1.0", &vec!["b.example".to_string()]));
        k.install(&waiting).unwrap();
        assert_eq!(std::fs::read(k.plugins_dir.join("scripts/a.js")).unwrap(), b"two");
        assert!(!k.plugins_dir.join("a/pic.png").exists() && !k.records["user.x.a"].enabled, "an update leaves the choice of the user");
        let kept: Vec<_> = std::fs::read_dir(k.plugins_dir.join(".removed")).unwrap().flatten().filter_map(|f| std::fs::read(f.path()).ok()).collect();
        assert!(kept.contains(&b"one".to_vec()) && kept.contains(&b"p".to_vec()));

        k.dispatch(KernelCommand::RemoveUserPlugin { plugin_id: "user.x.a".into() }).unwrap();
        assert!(!k.records.contains_key("user.x.a") && !k.plugins_dir.join("scripts/a.js").exists());
        std::fs::remove_dir_all(&k.plugins_dir).unwrap();
    }

    #[test]
    fn a_package_is_looked_into() {
        let mut k = kernel("bad");
        k.builtin_ids.insert("theme.x".into());
        let waiting = k.look_into(package("1", "x"), "x", None).unwrap();
        k.install(&waiting).unwrap();
        let bad = |files: Vec<PackageFile>, why: &str| {
            let e = k.look_into(files, "x", None).err().unwrap_or_default();
            assert!(e.contains(why), "{why}: {e}");
        };
        let with = |id: &str, more| vec![file("scripts/b.plugin.json", manifest(id, "1", more)), file("scripts/b.js", "")];
        let own = json!({ "config": { "script_file": "scripts/b.js" } });
        bad(vec![file("scripts/a.js", "")], "没有插件");
        bad(vec![file("a.plugin.json", "{")], "有错");
        bad(with("theme.x", own.clone()), "内置插件同名");
        bad(with("b", own.clone()), "id 或名称无效");
        bad(with("user.b/../c", own.clone()), "id 或名称无效");
        bad(with("user.b", json!({ "config": { "script_file": "scripts/none.js" } })), "缺少文件");
        bad(with("user.b", json!({ "runtime": "external-process" })), "运行方式播放器不认识");
        bad(with("user.b", json!({ "permissions": [{ "kind": "net-domains", "scope": ["a..b"] }] })), "安全检查");
        bad(with("user.b", json!({ "permissions": [{ "kind": "desktop-shell" }] })), "安全检查");
        bad([with("user.b", own.clone()), vec![file("Scripts/B.js", "")]].concat(), "两个");
        bad([with("user.b", own.clone()), vec![file("scripts/A.js", "")]].concat(), "会覆盖插件「甲」");
        let item = MarketItem { id: "user.b".into(), version: "2".into(), ..Default::default() };
        assert!(k.look_into(with("user.b", own.clone()), "x", Some(&item)).err().unwrap().contains("不一致"));
        assert!(k.look_into(with("user.b", own), "x", None).is_ok());
        let any = k.look_into(with("user.b", json!({ "permissions": [{ "kind": "net-domains", "scope": ["*"] }], "config": { "script_file": "scripts/b.js" } })), "x", None).unwrap();
        assert_eq!(any.shown.plugins[0].hosts, ["*"]);
        std::fs::remove_dir_all(&k.plugins_dir).unwrap();
    }

    #[test]
    fn what_the_maker_put_beside_it_goes_along() {
        let mut k = kernel("own");
        let new = |k: &mut Kernel| k.dispatch(KernelCommand::CreateUserPlugin { group_id: "integration".into(), slug: String::new(), name: "甲".into(), starter: String::new() }).unwrap();
        let (one, two) = (new(&mut k), new(&mut k));
        assert_ne!(one, two, "nobody else has the same name");
        let folder = one.trim_end_matches(".plugin.json").to_owned();
        let id = format!("user.integration.{}", folder.rsplit('/').next().unwrap());
        assert!(id.contains(".my-") && k.records.contains_key(&id), "{id}");
        std::fs::create_dir_all(k.plugins_dir.join(&folder).join("deep")).unwrap();
        for name in ["a.png", "deep/b.txt", ".hidden"] {
            std::fs::write(k.plugins_dir.join(&folder).join(name), name).unwrap();
        }
        let m = k.records[&id].manifest.clone();
        let paths: Vec<String> = k.files_for(&m).unwrap().into_iter().map(|f| f.path).collect();
        assert_eq!(paths, [one.clone(), format!("{folder}.js"), format!("{folder}/a.png"), format!("{folder}/deep/b.txt")]);
        let checked = k.check_plugin(&id).unwrap();
        assert!(checked.files == 4 && checked.advice.iter().any(|a| a.contains("作者")) && !checked.advice.iter().any(|a| a.contains("互相覆盖")), "{checked:?}");
        k.dispatch(KernelCommand::RemoveUserPlugin { plugin_id: id }).unwrap();
        assert!(!k.plugins_dir.join(&folder).join("deep/b.txt").exists() && k.plugins_dir.join(two).exists());
        std::fs::remove_dir_all(&k.plugins_dir).unwrap();
    }

    #[test]
    fn a_source_is_a_plugin_like_others() {
        let mut k = kernel("source");
        k.take_package(b"/*\n * @name Mine\n */\nlx.x()", "my.js").unwrap();
        let id = k.records.values().find(|r| r.manifest.group == PluginGroup::Source).unwrap().manifest.id.clone();
        // Where it was loaded from may hold the key of one person.
        let own = k.plugins_dir.join("sources/my.plugin.json");
        let mut m: serde_json::Value = serde_json::from_slice(&std::fs::read(&own).unwrap()).unwrap();
        m["config"]["import_source"] = json!({ "type": "online", "url": "https://a.example/s.js?key=secret" });
        let told = for_others(&serde_json::to_vec(&m).unwrap()).unwrap();
        assert!(!String::from_utf8(told.clone()).unwrap().contains("secret"));
        let files = vec![file("sources/my.plugin.json", String::from_utf8(told).unwrap()), file("sources/my.js", "/*\n * @name Mine\n */\nlx.y()")];
        k.dispatch(KernelCommand::RemoveUserPlugin { plugin_id: id.clone() }).unwrap();
        let waiting = k.look_into(files, "x", None).unwrap();
        assert_eq!((waiting.shown.plugins[0].hosts.as_slice(), waiting.shown.plugins[0].version.as_str()), (&["*".to_string()][..], "1.0.0"));
        k.install(&waiting).unwrap();
        assert!(k.records[&id].enabled);
        std::fs::remove_dir_all(&k.plugins_dir).unwrap();
    }

    #[test]
    fn a_name_is_the_file_it_says() {
        let k = kernel("names");
        // Windows would write all of these as another file than the one that was looked at.
        let all = ["x/b.plugin.json.", "x/b.plugin.json ", "scripts/a.js.", "x./b.txt", "scripts/OTHER~1.JS", "x/a\u{7}.txt"];
        let files = package("1.0.0", "lx.log(1)").into_iter().chain(all.map(|n| file(n, "{}"))).collect();
        let waiting = k.look_into(files, "x", None).unwrap();
        assert_eq!(waiting.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["scripts/a.plugin.json", "scripts/a.js"]);
        std::fs::remove_dir_all(&k.plugins_dir).unwrap();
    }

    #[test]
    fn every_way_to_a_file_in_order() {
        let mut lines = Lines { own: vec!["https://own.example".into()], off: vec![LINES[1].1.into()], first: LINES[3].1.into() };
        let ways = lines.to(USUAL, LINES[2].1);
        let names: Vec<_> = ways.iter().map(|w| line_name(&w.0)).collect();
        assert_eq!(names[..4], ["JSDMirror", "GH-Proxy", "own.example", "GitHub 直连"]);
        assert!(ways.len() == LINES.len() && !names.contains(&"jsDelivr"));
        assert!(ways[2].1.starts_with("https://own.example/https://raw.githubusercontent.com/") && ways[3].1 == USUAL);
        assert_eq!(lines.to("https://a.example/index.json", ""), [(String::new(), "https://a.example/index.json".to_string())], "others are asked themselves");
        // Only those that take a whole address have files of a release.
        lines.off = LINES.iter().filter(|l| !l.1.ends_with("/gh")).map(|l| l.1.to_string()).chain(["https://own.example".into()]).collect();
        let release = "https://github.com/a/b/releases/download/v1/c.lxplugin";
        assert_eq!(lines.to(release, ""), [(String::new(), release.to_string())]);
    }

    #[test]
    fn a_file_lies_beside_its_index() {
        assert_eq!(beside("https://a.example/m/index.json?x=1", "packages/a b.lxplugin").unwrap(), "https://a.example/m/packages/a%20b.lxplugin");
        assert_eq!(beside("https://a.example/index.json", "https://b.example/c").unwrap(), "https://b.example/c");
        for bad in ["../a", "http://b.example/c", "/a", ""] {
            assert!(beside("https://a.example/m/index.json", bad).is_none(), "{bad}");
        }
    }
}
