//! LX Harness Microkernel (`lx-kernel`).

pub mod preset;
pub mod security;
pub mod user_plugins;

mod categories;
mod config;
mod fonts;
mod market;
mod official;
mod reveal;
mod themes;
mod weigh;
pub use reveal::show as show_file;
pub use user_plugins::GUIDE_FILE;
use lx_contract::{
    default_sidebar_items, CapabilityRuntime, FetchedSource, KernelCommand, KernelSnapshot, LayoutTokens,
    PlaybackSnapshot, PlaylistSummary, PluginGate, PluginGroup, PluginManifest, PluginRecord,
    PresetConfig, RuntimeProjection, ScriptInfo, SecurityLevel, SidebarGroupSummary, SourcePlatformDto,
    ThemeTokens, Track, Memo, Shared, Watched,
};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub trait PluginBundle {
    fn manifests(&self) -> Vec<PluginManifest>;
    fn initial_playlists(&self) -> Vec<PlaylistSummary> {
        vec![]
    }
    fn initial_tracks(&self) -> Vec<Track> {
        vec![]
    }
}

struct GateView<'a> {
    records: &'a BTreeMap<String, PluginRecord>,
    allowed: &'a BTreeMap<String, String>,
    plugins_dir: &'a Path,
}

impl<'a> PluginGate for GateView<'a> {
    fn is_plugin_enabled(&self, plugin_id: &str) -> bool {
        self.records
            .get(plugin_id)
            .is_some_and(|r| r.enabled && !matches!(r.security, SecurityLevel::Blocked(_)))
    }
    fn active_in_group(&self, group_id: &str) -> Option<String> {
        self.records
            .values()
            .find(|r| r.manifest.group.id() == group_id && r.active)
            .map(|r| r.manifest.id.clone())
    }
    fn lx_scripts(&self) -> Vec<ScriptInfo> {
        let of = |rec: &PluginRecord| {
            let m = &rec.manifest;
            let path = self.plugins_dir.join(m.config["script_file"].as_str().filter(|rel| security::is_safe_plugin_relpath(rel))?);
            Some(ScriptInfo {
                id: m.id.clone(),
                name: m.name.clone(),
                version: m.version.clone(),
                author: m.author.clone(),
                description: m.description.clone(),
                url: m.config["import_source"]["url"].as_str().unwrap_or_default().into(),
                seal: m.config["import_source"]["sha256"].as_str().unwrap_or_default().into(),
                enabled: rec.enabled && !matches!(rec.security, SecurityLevel::Blocked(_)) && path.is_file(),
                path,
            })
        };
        self.records.values().filter(|r| r.manifest.group == PluginGroup::Source).filter_map(of).collect()
    }
    fn user_scripts(&self) -> Vec<lx_contract::UserScript> {
        let of = |rec: &PluginRecord| {
            let m = &rec.manifest;
            let own = (if m.group.is_exclusive() { rec.active } else { rec.enabled }) && m.runtime == lx_contract::PluginRuntime::SandboxedScript && m.group != PluginGroup::Source && !matches!(rec.security, SecurityLevel::Blocked(_));
            let rel = m.config["script_file"].as_str().filter(|rel| own && security::is_safe_plugin_relpath(rel))?;
            let domains = m.permissions.iter().filter_map(|p| if let lx_contract::Permission::NetDomains(d) = p { Some(d.clone()) } else { None }).flatten().collect();
            let commands = m.permissions.iter().filter_map(|p| if let lx_contract::Permission::Commands(c) = p { Some(c.clone()) } else { None }).flatten().collect();
            Some(lx_contract::UserScript { id: m.id.clone(), name: m.name.clone(), version: m.version.clone(), path: self.plugins_dir.join(rel), domains, commands, programs: programs(m), home: self.plugins_dir.to_path_buf(), seal: self.allowed.get(&m.id).cloned().unwrap_or_default() })
        };
        self.records.values().filter_map(of).collect()
    }
}

/// What a snapshot shows of the plugins, built again only when one of them changes.
#[derive(Clone)]
struct Views {
    plugins: Shared<PluginRecord>,
    uninstalled: Shared<PluginRecord>,
    groups: Shared<SidebarGroupSummary>,
    theme: ThemeTokens,
    appearance: Arc<lx_contract::AppearanceDto>,
    language: Arc<lx_contract::LanguageDto>,
    layout: LayoutTokens,
}

/// The player as one device sees it, until this goes. Everybody else who locks the kernel is at the window.
pub struct Seen<'a>(std::sync::MutexGuard<'a, Kernel>);
/// `who` names the device. `None` follows the last successful user action.
pub fn seen<'a>(kernel: &'a std::sync::Mutex<Kernel>, who: Option<&str>) -> Seen<'a> {
    Seen::at(kernel.lock().unwrap(), who)
}
/// An assistant must never create a screen for a misspelled or expired id. Check and use it under one lock.
pub fn seen_existing<'a>(kernel: &'a std::sync::Mutex<Kernel>, who: Option<&str>) -> Result<Seen<'a>, String> {
    let kernel = kernel.lock().unwrap();
    if who.is_some_and(|name| !kernel.screen_ids().iter().any(|s| s == name)) {
        return Err("找不到这台设备，请用 lx_get_state 查看 screens 后重新选择 who".into());
    }
    Ok(Seen::at(kernel, who))
}
impl<'a> Seen<'a> {
    fn at(mut kernel: std::sync::MutexGuard<'a, Kernel>, who: Option<&str>) -> Self {
        if let Some(rt) = kernel.runtime.as_mut() {
            rt.look_as(who);
        }
        Self(kernel)
    }
}
impl std::ops::Deref for Seen<'_> {
    type Target = Kernel;
    fn deref(&self) -> &Kernel {
        &self.0
    }
}
impl std::ops::DerefMut for Seen<'_> {
    fn deref_mut(&mut self) -> &mut Kernel {
        &mut self.0
    }
}
impl Drop for Seen<'_> {
    fn drop(&mut self) {
        if let Some(rt) = self.0.runtime.as_mut() {
            rt.look_as(Some(""));
        }
    }
}

/// A search changes the result set. Only a newer view may change which
/// list gets its dates filled in. Both decisions are made under the kernel lock.
#[derive(Default)]
struct CatalogOrder {
    last_search: (u64, u64),
    last_view: (u64, u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogSearch {
    Superseded,
    KeepView,
    UpdateView,
}

pub struct Kernel {
    plugins_dir: PathBuf,
    /// Nothing was chosen here before.
    fresh: bool,
    builtin_manifests: Vec<PluginManifest>,
    builtin_ids: HashSet<String>,
    records: Watched<BTreeMap<String, PluginRecord>>,
    /// Official plugins the user took out. They stay to be had in the market.
    uninstalled: BTreeMap<String, PluginRecord>,
    views: Memo<(u64, u64, u64), Views>,
    categories: Watched<Vec<lx_contract::PluginCategory>>,
    /// The groups the user moved plugins to.
    places: Watched<BTreeMap<String, String>>,
    presets: Shared<PresetConfig>,
    active_preset: String,
    runtime: Option<Box<dyn CapabilityRuntime>>,
    catalog_orders: BTreeMap<String, CatalogOrder>,
    open_api_state: lx_contract::OpenApiDto,
    fallback_playlists: Vec<PlaylistSummary>,
    fallback_tracks: Vec<Track>,
    audit_log: Vec<String>,
    last_plugins_fingerprint: u64,
    last_watch_check: std::time::Instant,
    kernel_notice: Option<(String, std::time::Instant)>,
    halves: themes::Halves,
    system_font: String,
    /// Whether the system is dark, once a window has said so.
    system_dark: Option<bool>,
    /// The settings in the file of a built-in plugin when it and the player last agreed.
    agreed: BTreeMap<String, serde_json::Value>,
    /// Plugins that may run programs, with what the user agreed to.
    allowed: BTreeMap<String, String>,
    /// What is wrong with files of built-in plugins. True if the file cannot be read at all.
    problems: BTreeMap<String, (bool, String)>,
    /// What was chosen before is restored: files may be compared.
    settled: bool,
    /// Settings of another device are being put in place, or handed out.
    copying: bool,
    /// Polling, or a step within another operation. Neither counts as an action on this screen.
    internal: bool,
    /// Chosen plugins whose files are gone or cannot be read, in groups that need one.
    gone: BTreeMap<PluginGroup, String>,
    market: market::Market,
    /// The player is from before this look and gets it now.
    old_look: bool,
    /// Files that came with a plugin besides those it names.
    packages: BTreeMap<String, Vec<String>>,
}

#[derive(Default, serde::Deserialize, serde::Serialize)]
struct PluginChoices {
    preset: String,
    changes: BTreeMap<String,bool>,
    #[serde(default)]
    themes: themes::Halves,
    #[serde(default)]
    categories: Vec<lx_contract::PluginCategory>,
    #[serde(default)]
    places: BTreeMap<String, String>,
    /// The font of the system that was chosen last.
    #[serde(default)]
    font: String,
    #[serde(default)]
    agreed: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    allowed: BTreeMap<String, String>,
    #[serde(default)]
    packages: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    uninstalled: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    market_downloads: BTreeMap<String, market::Downloads>,
    /// The new versions the user does not want, by plugin.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    declined: BTreeMap<String, String>,
    /// The latest look this player was given, see `LOOK`.
    #[serde(default)]
    look: u32,
}
/// 1: covers. Players from before get it once, with what their user had set.
const LOOK: u32 = 1;
const COVERS: &str = "layout.cover";

/// The copy of an official plugin the user edits holds its settings and texts. What the plugin can do
/// is in the program, so an older copy must not go on saying what was true then.
fn as_of_now(copy: &mut PluginManifest, official: &PluginManifest) {
    let b = official.clone();
    (copy.version, copy.group, copy.runtime, copy.author) = (b.version, b.group, b.runtime, b.author);
    (copy.provides, copy.requires, copy.permissions, copy.platforms) = (b.provides, b.requires, b.permissions, b.platforms);
    // Another one is the usual one by now.
    if copy.group == PluginGroup::Layout && copy.name.strip_suffix("（默认）") == Some(b.name.as_str()) {
        copy.name = b.name;
    }
}

/// The programs a plugin wants to run.
fn programs(m: &PluginManifest) -> Vec<String> {
    m.permissions.iter().filter_map(|p| if let lx_contract::Permission::Programs(names) = p { Some(names.clone()) } else { None }).flatten().collect()
}

/// What the player speaks until another language is chosen.
const USUAL_LANGUAGE: &str = "language.zh-cn";

impl Kernel {
    fn restore_choices(&mut self) {
        let file = self.plugins_dir.join("active-plugins.json");
        self.fresh = !file.exists();
        let choices = std::fs::read(file).ok()
            .and_then(|raw| serde_json::from_slice::<PluginChoices>(&raw).ok())
            .unwrap_or_default();
        self.halves = choices.themes.clone();
        self.system_font = choices.font.clone();
        *self.categories = choices.categories;
        *self.places = choices.places;
        self.agreed = choices.agreed;
        self.allowed = choices.allowed;
        self.packages = choices.packages;
        self.market.downloads = choices.market_downloads;
        self.market.declined = choices.declined;
        for id in &choices.uninstalled {
            if self.can_go(id).is_ok() {
                self.put_away(id);
            }
        }
        self.ask_for_programs();
        self.old_look = !self.fresh && choices.look < LOOK;
        let before = choices.changes.iter().filter(|c| *c.1).map(|c| c.0.clone()).find(|id| self.records.get(id).is_some_and(|r| r.manifest.group == PluginGroup::Layout));
        let preset = if self.presets.iter().any(|p|p.id==choices.preset) {
            choices.preset
        } else {self.active_preset.clone()};
        self.apply_preset(&preset);
        for (id, enabled) in choices.changes {
            let Some(record) = self.records.get(&id) else {continue};
            if record.enabled == enabled || matches!(record.security, SecurityLevel::Blocked(_)) {continue;}
            if enabled { self.activate_plugin(&id); }
            else if !record.manifest.group.is_exclusive() { self.toggle_plugin(&id); }
        }
        if self.old_look {
            // The layout of these presets was another one.
            if before.is_none() && ["preset.official-original", "preset.apple-light"].contains(&self.active_preset.as_str()) {
                self.activate_plugin("layout.apple-music");
            }
            self.dress();
        }
        self.settle_theme();
    }
    /// Gives an older player the look with covers. Its own layout stays as it is, and can be chosen again.
    fn dress(&mut self) {
        let before = self.active_layout_id();
        if before == COVERS || !self.records.contains_key(COVERS) {
            self.old_look = false;
            return self.write_choices();
        }
        let look = self.kept_layout().with_covers();
        self.activate_plugin(COVERS);
        let same = |a: &LayoutTokens, b: &LayoutTokens| serde_json::to_value(a).ok() == serde_json::to_value(b).ok();
        if !same(&look, &self.kept_layout()) {
            if let Err(e) = self.write_layout(&look) {
                // Nothing the user has set may be lost: the old look stays, and the next start tries it again.
                self.log(format!("布局未能保存：{e}"));
                self.activate_plugin(&before);
                return self.write_choices();
            }
        }
        self.old_look = false;
        self.write_choices();
        // For a while: the window may only be opened later.
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        self.kernel_notice = Some(("界面换成了新外观。想换回去，在「设置 › 外观 › 界面样式 › 布局」里选".into(), until));
    }

    /// Whoever chooses a layout keeps it, also when the new look could not be given before.
    fn layout_chosen(&mut self, id: &str) {
        self.old_look &= !self.records.get(id).is_some_and(|r| r.active && r.manifest.group == PluginGroup::Layout);
    }
    fn save_choices(&mut self) {
        self.gone.clear();
        self.write_choices();
        self.last_plugins_fingerprint=compute_dir_fingerprint(&self.plugins_dir);
    }
    fn write_choices(&mut self) {
        let Some(preset)=self.presets.iter().find(|p|p.id==self.active_preset) else {return};
        let mut choices = PluginChoices { preset:self.active_preset.clone(), themes:self.halves.clone(), font:self.system_font.clone(), categories:self.categories.to_vec(), places:self.places.clone(), agreed:self.agreed.clone(), allowed:self.allowed.clone(), packages:self.packages.clone(), uninstalled:self.uninstalled.keys().cloned().collect(), ..Default::default() };
        choices.market_downloads = self.market.downloads.clone();
        choices.declined = self.market.declined.clone();
        choices.look = if self.old_look { 0 } else { LOOK };
        for (id,record) in self.records.iter() {
            if matches!(record.security, SecurityLevel::Blocked(_)) {continue;}
            let exclusive=record.manifest.group.is_exclusive();
            let default_on = preset.enabled_plugins.contains(id) ||
                preset.exclusive_slots.values().any(|p|p==id) ||
                (id.starts_with("user.source.") && preset.enabled_plugins.iter().any(|p|p=="source.lx-sandbox"));
            if default_on != record.enabled && (!exclusive || record.enabled) {
                choices.changes.insert(id.clone(),record.enabled);
            }
        }
        let file=self.plugins_dir.join("active-plugins.json");
        let temp=file.with_extension("json.tmp");
        let result = (|| -> std::io::Result<()> {
            std::fs::write(&temp,serde_json::to_vec_pretty(&choices)?)?;
            std::fs::rename(&temp,file)
        })();
        if result.is_err() {self.set_notice("插件选择仅本次有效，无法写入插件目录");}
    }

    pub fn new(plugins_dir: PathBuf) -> Self {
        let mut kernel = Self {
            plugins_dir,
            fresh: false,
            builtin_manifests: Vec::new(),
            builtin_ids: HashSet::new(),
            records: Watched::default(),
            uninstalled: BTreeMap::new(),
            presets: preset::default_presets().into(),
            views: Memo::default(),
            categories: Watched::default(),
            places: Watched::default(),
            active_preset: "preset.official-original".into(),
            runtime: None,
            catalog_orders: BTreeMap::new(),
            open_api_state: Default::default(),
            fallback_playlists: Vec::new(),
            fallback_tracks: Vec::new(),
            audit_log: Vec::new(),
            last_plugins_fingerprint: 0,
            last_watch_check: std::time::Instant::now(),
            kernel_notice: None,
            halves: Default::default(),
            system_font: String::new(),
            system_dark: None,
            agreed: BTreeMap::new(),
            allowed: BTreeMap::new(),
            problems: BTreeMap::new(),
            settled: false,
            copying: false,
            internal: false,
            gone: BTreeMap::new(),
            market: Default::default(),
            old_look: false,
            packages: BTreeMap::new(),
        };
        kernel.log("微内核启动 · lx-kernel v0.3 (无特权全插件 + MCP 协同)");
        kernel
    }

    pub fn plugins_dir(&self) -> &Path {
        &self.plugins_dir
    }
    pub fn screen(&self) -> String {
        self.runtime.as_ref().map(|rt| rt.screen()).unwrap_or_default()
    }
    fn catalog_order(&mut self) -> &mut CatalogOrder {
        let screen = self.screen();
        if !self.catalog_orders.contains_key(&screen) {
            let live = self.screen_ids();
            self.catalog_orders.retain(|id, _| live.contains(id));
        }
        self.catalog_orders.entry(screen).or_default()
    }

    /// Reserve the new document before its first snapshot leaves the host.
    pub fn advance_catalog_epoch(&mut self, epoch: u64) {
        let order = self.catalog_order();
        order.last_search = order.last_search.max((epoch, 0));
        order.last_view = order.last_view.max((epoch, 0));
    }

    pub fn accept_catalog_view(&mut self, epoch: u64, seq: u64) -> bool {
        let order = self.catalog_order();
        if (epoch, seq) <= order.last_view {
            return false;
        }
        order.last_view = (epoch, seq);
        true
    }

    pub fn accept_catalog_search(&mut self, epoch: u64, seq: u64) -> CatalogSearch {
        let order = self.catalog_order();
        if (epoch, seq) <= order.last_search {
            return CatalogSearch::Superseded;
        }
        order.last_search = (epoch, seq);
        if (epoch, seq) <= order.last_view {
            return CatalogSearch::KeepView;
        }
        order.last_view = (epoch, seq);
        CatalogSearch::UpdateView
    }

    pub fn catalog_view(&mut self, view: lx_contract::CatalogView) {
        if let Some(rt) = self.runtime.as_mut() {
            rt.catalog_view(view);
        }
    }
    pub fn screen_ids(&self) -> Vec<String> {
        self.runtime.as_ref().map_or_else(|| vec![String::new()], |rt| rt.screen_ids())
    }
    pub fn removal_confirmation(&self) -> Option<String> {
        self.runtime.as_ref()?.removal_confirmation()
    }
    pub fn pending_relocation(&mut self) -> Option<std::sync::mpsc::Receiver<Result<String, String>>> {
        self.runtime.as_mut()?.pending_relocation()
    }

    /// What asks the functions of plugins. It is used without the kernel, which they may need themselves.
    pub fn caller(&self) -> Option<lx_contract::Caller> {
        self.runtime.as_ref()?.caller()
    }
    pub fn interfaces(&self) -> Vec<lx_contract::InterfaceDto> {
        self.runtime.as_ref().map(|r| r.interfaces()).unwrap_or_default()
    }
    pub fn is_mcp_enabled(&self) -> bool {
        self.records
            .get("integration.mcp-server")
            .is_some_and(|r| r.enabled && !matches!(r.security, SecurityLevel::Blocked(_)))
    }

    pub fn mount_bundle(&mut self, bundle: &dyn PluginBundle) {
        for mut manifest in bundle.manifests() {
            // Every single plugin is editable (built-ins fork into plugins/overrides/ on demand!)
            manifest.editable = true;
            if manifest.group == PluginGroup::Layout && manifest.config.is_object() && manifest.config.get("layout_version").is_none() {
                manifest.config["layout_version"] = LayoutTokens::VERSION.into();
            }
            self.builtin_ids.insert(manifest.id.clone());
            self.builtin_manifests.push(manifest.clone());
            self.register_manifest(manifest, false);
        }
        self.fallback_playlists.extend(bundle.initial_playlists());
        self.fallback_tracks.extend(bundle.initial_tracks());
    }

    pub fn mount_runtime(&mut self, runtime: Box<dyn CapabilityRuntime>) {
        self.runtime = Some(runtime);
        self.learn_usual();
        self.show_fonts();
        self.log("官方插件运行时已就绪");
    }

    pub fn bootstrap(&mut self) {
        if let Err(e) = user_plugins::ensure_starter_user_plugins(&self.plugins_dir) {
            self.log(format!("初始化用户插件目录失败: {}", e));
        }
        self.reload_user_plugins();
        self.restore_choices();
        self.poll_runtime();
        self.settled = true;
        self.take_files();
    }

    pub fn poll_runtime(&mut self) {
        self.without_screen_change(Self::poll_plugins);
    }

    fn poll_plugins(&mut self) {
        // Automatic hot-reload whenever the user saves any plugin file in Notepad / IDE (~1.2s interval)
        if self.last_watch_check.elapsed() >= std::time::Duration::from_millis(1200) {
            self.last_watch_check = std::time::Instant::now();
            let fp = compute_dir_fingerprint(&self.plugins_dir);
            if self.last_plugins_fingerprint != 0 && fp != self.last_plugins_fingerprint {
                self.last_plugins_fingerprint = fp;
                self.reload_by_hand();
                self.log("检测到插件文件改动，已自动热重载");
            } else {
                self.last_plugins_fingerprint = fp;
                if self.settled {
                    self.follow_settings();
                }
            }
        }
        let gate = GateView {
            records: &self.records,
            allowed: &self.allowed,
            plugins_dir: &self.plugins_dir,
        };
        let Some(rt) = self.runtime.as_mut() else { return };
        rt.poll(&gate);
        let orders = rt.take_orders();
        // What a plugin opens is for who pressed something of it.
        let screen = (!orders.is_empty()).then(|| rt.screen());
        if screen.is_some() {
            rt.look_as(None);
        }
        for (turn, cmd) in orders {
            // Plugins may change how the player looks, not which plugins run.
            let looks = |id: &str| self.records.get(id).is_some_and(|r| matches!(r.manifest.group, PluginGroup::Theme | PluginGroup::Layout | PluginGroup::Language | PluginGroup::Font));
            let result = match &cmd {
                KernelCommand::ActivatePlugin { plugin_id } if !looks(plugin_id) => Err("插件只能切换主题、布局、语言和字体".into()),
                _ => self.execute_as(cmd, turn).map(|text| Some(text).filter(|t| t != "ok")),
            };
            if let Some(rt) = self.runtime.as_mut() {
                rt.finish_order(turn, result);
            }
        }
        if let (Some(screen), Some(rt)) = (screen, self.runtime.as_mut()) {
            rt.look_as(Some(&screen));
        }
        let Some(rt) = self.runtime.as_mut() else { return };
        let engine = rt.take_engine();
        let mut shared: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for FetchedSource { name, text, url, from, renews } in rt.take_sources() {
            let result = if !renews.is_empty() {
                self.renew_source(&renews, &url, &text)
            } else if url.is_empty() || !from.is_empty() {
                let mut hash = std::collections::hash_map::DefaultHasher::new();
                std::hash::Hash::hash(&name, &mut hash);
                let stem = format!("cloud-{:08x}", std::hash::Hasher::finish(&hash) as u32);
                // One of the same name is replaced, whatever its file is called.
                let gate = GateView { records: &self.records, plugins_dir: &self.plugins_dir, allowed: &self.allowed };
                let mut there: Vec<_> = gate.lx_scripts().into_iter().filter(|s| s.name == name).collect();
                there.sort_by_key(|s| !s.enabled);
                let own = there.iter().find_map(|s| s.id.strip_prefix("user.source.").filter(|stem| s.path == self.plugins_dir.join(format!("sources/{stem}.js"))));
                let stem = own.map_or(stem, str::to_owned);
                match self.install_lx_source_content(&text, &stem, Some(url.as_str()).filter(|u| !u.is_empty()), from.is_empty()) {
                    // Here already, only under another file name.
                    Err(e) if e.contains("相同") => continue,
                    result => result,
                }
            } else {
                self.install_fetched_lx_source(&url, &text)
            };
            match result {
                Err(e) => self.set_notice(format!("音源「{name}」未能安装：{e}")),
                Ok(_) if !from.is_empty() => shared.entry(from).or_default().push(name),
                Ok(_) => {}
            }
        }
        for (from, names) in shared {
            self.set_notice(format!("已从「{from}」同步音源「{}」", names.join("」「")));
        }
        self.poll_shared();
        self.poll_settings();
        if let Some(id) = engine {
            self.activate_plugin(&id);
            self.save_choices();
        }
        self.poll_market();
    }

    pub fn is_fresh(&self) -> bool {
        self.fresh
    }
    pub fn sound(&self, sound: u64) -> Option<lx_contract::OpenSound> {
        self.runtime.as_ref()?.sound(sound)
    }
    pub fn pause_local(&self, browser: bool, current: impl Fn() -> bool + Send + 'static) -> Option<std::sync::mpsc::Receiver<()>> {
        self.runtime.as_ref()?.pause_local(browser, Box::new(current))
    }
    pub fn film(&self, song: &str) -> Option<lx_contract::OpenSound> {
        self.runtime.as_ref()?.film(song)
    }
    pub fn episode(&self, url: &str, always: bool) -> Option<lx_contract::OpenEpisode> {
        self.runtime.as_ref()?.episode(url, always)
    }

    pub fn queue(&self, first: Option<usize>, count: usize) -> lx_contract::PlayQueueDto {
        let gate = GateView { records: &self.records, plugins_dir: &self.plugins_dir, allowed: &self.allowed };
        self.runtime.as_ref().map(|r| r.queue(first, count, &gate)).unwrap_or_default()
    }
    pub fn find_in_queue(&self, words: &str, count: usize) -> lx_contract::PlayQueueDto {
        let gate = GateView { records: &self.records, plugins_dir: &self.plugins_dir, allowed: &self.allowed };
        self.runtime.as_ref().map(|r| r.find_in_queue(words, count, &gate)).unwrap_or_default()
    }

    pub fn open_api(&self) -> Option<(u16, bool)> {
        self.records.get("integration.open-api").filter(|r| r.enabled)?;
        self.runtime.as_ref()?.open_api()
    }
    /// Called by the service that answers on the port.
    pub fn tell_open_api(&mut self, state: lx_contract::OpenApiDto) {
        self.open_api_state = state;
    }

    /// Looks up covers that a list lacks, without holding the kernel meanwhile.
    pub fn find_covers(&self) -> Option<fn(&[String]) -> Vec<String>> {
        self.runtime.as_ref()?.find_covers()
    }
    /// Blurs the picture behind the window, without holding the kernel meanwhile.
    pub fn soft_picture(&self) -> Option<fn(&[u8], u32) -> Option<Vec<u8>>> {
        self.runtime.as_ref()?.soft_picture()
    }
    /// Reads the picture of a song on this computer, without holding the kernel meanwhile.
    pub fn song_picture(&self) -> Option<fn(&str) -> Option<Vec<u8>>> {
        self.runtime.as_ref()?.song_picture()
    }
    /// Reads the colours of a cover, without holding the kernel meanwhile.
    pub fn tones(&self) -> Option<fn(&str) -> Option<[String; 2]>> {
        self.runtime.as_ref()?.tones()
    }
    pub fn microphone(&self) -> Option<u8> {
        self.runtime.as_ref()?.microphone()
    }
    pub fn spectrum(&self) -> Option<Vec<u8>> {
        self.records.get("lyrics.visualizer").filter(|r| r.enabled)?;
        self.runtime.as_ref()?.spectrum()
    }

    fn register_manifest(&mut self, mut manifest: PluginManifest, is_override: bool) {
        manifest.editable = true;
        // Built-in overrides retain VerifiedOfficial unless they downgrade to script/external
        let security = if is_override && self.builtin_ids.contains(&manifest.id) {
            match security::audit_manifest(&manifest) {
                SecurityLevel::Blocked(r) => SecurityLevel::Blocked(r),
                _ => SecurityLevel::SandboxedStrict,
            }
        } else {
            security::audit_manifest(&manifest)
        };
        let id = manifest.id.clone();
        let blocked = matches!(security, SecurityLevel::Blocked(_));
        if let SecurityLevel::Blocked(ref reason) = security {
            self.log(format!("安全拦截 [{}]: {}", id, reason));
        }
        // A copy that was only opened, not changed, is no change.
        let is_overridden = is_override && self.builtin_manifests.iter().any(|b| b.id == id && (b.config != manifest.config || b.name != manifest.name || b.description != manifest.description));
        let existing = self.records.get(&id).cloned();
        let record = PluginRecord {
            manifest,
            enabled: if blocked {
                false
            } else {
                existing.as_ref().is_some_and(|e| e.enabled)
            },
            active: if blocked {
                false
            } else {
                existing.as_ref().is_some_and(|e| e.active)
            },
            security,
            load_ms: 1,
            is_overridden,
            problem: String::new(),
            asks: Vec::new(),
            built_in: self.builtin_ids.contains(&id),
        };
        self.records.insert(id, record);
    }

    /// The files were changed outside of the player. What it writes itself, such as a layout that is moved, needs no word.
    fn reload_by_hand(&mut self) {
        if self.settled {
            self.kernel_notice = Some(("插件文件已更新，马上生效".into(), std::time::Instant::now()));
        }
        self.reload_user_plugins();
    }
    pub fn reload_user_plugins(&mut self) {
        let prev_states: BTreeMap<String, (bool, bool)> = self
            .records
            .iter()
            .map(|(k, v)| (k.clone(), (v.enabled, v.active)))
            .collect();
        let chosen: Vec<(PluginGroup, String)> = self
            .records
            .values()
            .filter(|r| r.active && r.manifest.group.is_exclusive())
            .map(|r| (r.manifest.group.clone(), r.manifest.id.clone()))
            .collect();

        // Reset to built-in baselines first so deleted overrides cleanly restore factory defaults
        self.records.clear();
        for m in self.builtin_manifests.clone() {
            let id = m.id.clone();
            if self.uninstalled.contains_key(&id) {
                continue;
            }
            self.register_manifest(m, false);
            if let Some(&(en, act)) = prev_states.get(&id) {
                if let Some(rec) = self.records.get_mut(&id) {
                    rec.enabled = en;
                    rec.active = act;
                }
            }
        }

        // Overlay all user & override files from disk
        let (disk_manifests, warnings) = user_plugins::scan_user_plugins(&self.plugins_dir);
        self.problems.clear();
        let hot = self.settled.then(std::time::Instant::now);
        for (rel, why) in warnings {
            self.log(format!("{rel} 有错：{why}"));
            self.kernel_notice = hot.map(|now| (format!("{rel} 有错，没有生效：{why}"), now)).or(self.kernel_notice.take());
            if let Some(b) = self.builtin_manifests.iter().find(|b| config::file_name(&b.id) == rel) {
                let id = b.id.clone();
                if let Some(rec) = self.records.get_mut(&id) {
                    rec.problem = why.clone();
                }
                self.problems.insert(id, (true, why));
            }
        }
        let count = disk_manifests.len();
        for mut m in disk_manifests {
            let id = m.id.clone();
            // What the user changed in it is there again when it comes back.
            if self.uninstalled.contains_key(&id) {
                continue;
            }
            let is_ov = self.builtin_ids.contains(&id);
            if let Some(official) = self.builtin_manifests.iter().find(|b| b.id == id) {
                as_of_now(&mut m, official);
            }
            self.register_manifest(m, is_ov);
            if let Some(&(en, act)) = prev_states.get(&id) {
                if let Some(rec) = self.records.get_mut(&id) {
                    if !matches!(rec.security, SecurityLevel::Blocked(_)) {
                        rec.enabled = en;
                        rec.active = act;
                    }
                }
            }
        }
        self.ask_for_programs();
        self.fill_groups(chosen);
        self.show_fonts();
        self.take_files();
        self.last_plugins_fingerprint = compute_dir_fingerprint(&self.plugins_dir);
        self.log(format!("热重载插件目录 ({} 个可编辑文件)", count));
    }

    /// What the user would agree to for this plugin as it is now.
    fn seal_of(&self, m: &PluginManifest) -> Option<String> {
        let programs = programs(m);
        let rel = m.config["script_file"].as_str().filter(|rel| !programs.is_empty() && security::is_safe_plugin_relpath(rel))?;
        Some(lx_contract::seal(&programs, &std::fs::read(self.plugins_dir.join(rel)).ok()?, &self.plugins_dir))
    }
    fn ask_for_programs(&mut self) {
        let new: Vec<(String, Vec<String>)> = self.records.values().filter(|r| !programs(&r.manifest).is_empty() || !r.asks.is_empty()).map(|r| {
            let id = &r.manifest.id;
            let fine = self.seal_of(&r.manifest).is_some_and(|now| self.allowed.get(id) == Some(&now));
            (id.clone(), if fine { Vec::new() } else { programs(&r.manifest) })
        }).collect();
        for (id, asks) in new {
            if let Some(rec) = self.records.get_mut(&id) {
                rec.asks = asks;
            }
        }
    }
    fn allow_program(&mut self, id: &str, allow: bool) -> Result<String, String> {
        let rec = self.records.get(id).ok_or("插件不存在")?;
        let name = rec.manifest.name.clone();
        if allow {
            let seal = self.seal_of(&rec.manifest).ok_or("这个插件不需要运行程序")?;
            self.allowed.insert(id.into(), seal);
        } else {
            self.allowed.remove(id);
        }
        self.ask_for_programs();
        self.save_choices();
        self.poll_runtime();
        let message = if allow { format!("已允许「{name}」运行程序") } else { format!("「{name}」不能再运行程序") };
        self.set_notice(message.clone());
        Ok(message)
    }

    /// Something has to be active in groups that hold one plugin. What was chosen returns with its file.
    fn fill_groups(&mut self, chosen: Vec<(PluginGroup, String)>) {
        let usable = |k: &Self, id: &str| k.records.get(id).is_some_and(|r| !matches!(r.security, SecurityLevel::Blocked(_)));
        for (group, id) in chosen {
            if !usable(self, &id) {
                self.gone.entry(group).or_insert(id);
            }
        }
        for group in PluginGroup::built_in_all().iter().filter(|g| g.is_exclusive()) {
            if let Some(id) = self.gone.get(group).filter(|id| usable(self, id)).cloned() {
                self.gone.remove(group);
                self.activate_plugin(&id);
                continue;
            }
            if self.records.values().any(|r| r.manifest.group == *group && r.active) {
                continue;
            }
            let of_preset = self.presets.iter().find(|p| p.id == self.active_preset).into_iter().flat_map(|p| p.exclusive_slots.values());
            let usual = self.records.get(USUAL_LANGUAGE).map(|r| &r.manifest.id);
            let id = of_preset
                .chain(usual)
                .chain(self.records.values().filter(|r| r.manifest.group == *group).map(|r| &r.manifest.id))
                .find(|id| usable(self, id) && self.records[id.as_str()].manifest.group == *group)
                .cloned();
            if let Some(id) = id {
                self.activate_plugin(&id);
            }
        }
    }

    /// Return the best absolute file path to open in an external editor when the user
    /// clicks 「编辑源码」: imported LX `.js` source plugins open their `.js` script directly;
    /// all other plugins materialize/open their `.plugin.json` manifest.
    pub fn editable_file_for_user(&mut self, plugin_id: &str) -> Result<PathBuf, String> {
        if let Some(rel_js) = self
            .records
            .get(plugin_id)
            .and_then(|r| r.manifest.config.get("script_file"))
            .and_then(|v| v.as_str())
            .map(String::from)
        {
            let full_js = self.plugins_dir.join(&rel_js);
            if full_js.is_file() {
                self.kernel_notice = Some((
                    format!("已在编辑器打开脚本 plugins/{}（保存后自动热重载）", rel_js),
                    std::time::Instant::now(),
                ));
                return Ok(full_js);
            }
        }
        let rel = self.fork_plugin_for_edit(plugin_id)?;
        self.kernel_notice = Some((
            format!("已在编辑器打开 plugins/{}（保存后自动热重载）", rel),
            std::time::Instant::now(),
        ));
        Ok(self.plugins_dir.join(rel))
    }

    /// Materialize ANY plugin (even built-in official ones) to an editable file on disk
    /// so every single plugin in Plugin Hub supports "编辑源码" and AI MCP editing!
    pub fn fork_plugin_for_edit(&mut self, plugin_id: &str) -> Result<String, String> {
        if self.settled {
            self.follow_settings();
        }
        let rec = self
            .records
            .get(plugin_id)
            .ok_or_else(|| format!("未找到插件: {}", plugin_id))?
            .clone();
        if let Some(rel) = rec.manifest.source_path {
            return Ok(rel);
        }
        let rel_path = config::file_name(plugin_id);
        let mut manifest = rec.manifest;
        manifest.editable = true;
        manifest.source_path = Some(rel_path.clone());
        let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        // One that cannot be read stays for the user to repair.
        if !self.plugins_dir.join(&rel_path).exists() {
            if self.is_module(plugin_id) {
                self.write_module(&manifest)?;
                self.agreed.insert(plugin_id.into(), manifest.config.clone());
                self.write_choices();
            } else {
                user_plugins::write_user_plugin_file(&self.plugins_dir, &rel_path, &json)?;
            }
            let notice = self.kernel_notice.take();
            self.reload_user_plugins();
            self.kernel_notice = notice;
        }
        self.log(format!("已导出可编辑源码: plugins/{}", rel_path));
        Ok(rel_path)
    }

    pub fn reset_plugin_override(&mut self, plugin_id: &str) -> Result<String, String> {
        if !self.builtin_ids.contains(plugin_id) {
            return Err("仅官方内置插件支持恢复出厂默认".into());
        }
        let module = self.is_module(plugin_id);
        if module {
            self.reset_module(plugin_id)?;
        }
        let broken = config::file_name(plugin_id);
        if let Some(rel) = self
            .records
            .get(plugin_id)
            .and_then(|r| r.manifest.source_path.clone())
            .or_else(|| self.plugins_dir.join(&broken).exists().then_some(broken))
        {
            let full = self.plugins_dir.join(&rel);
            if full.exists() {
                std::fs::remove_file(&full).map_err(|e| e.to_string())?;
            }
            self.reload_user_plugins();
            self.log(format!("已恢复官方默认实现: {}", plugin_id));
            return Ok(format!("已恢复 {} 默认配置", plugin_id));
        }
        if module {
            self.follow_settings();
            return Ok(format!("已恢复 {} 默认配置", plugin_id));
        }
        Ok("当前已是官方默认配置".into())
    }

    pub fn apply_preset(&mut self, preset_id: &str) {
        let Some(preset) = self.presets.iter().find(|p| p.id == preset_id).cloned() else {
            self.log(format!("未找到预设: {}", preset_id));
            return;
        };

        // A preset is about how the player looks and works, not which language it speaks or how its letters look.
        for rec in self.records.values_mut().filter(|r| ![PluginGroup::Language, PluginGroup::Font].contains(&r.manifest.group)) {
            rec.enabled = false;
            rec.active = false;
        }

        for (_slot, pid) in &preset.exclusive_slots {
            if let Some(rec) = self.records.get_mut(pid) {
                if !matches!(rec.security, SecurityLevel::Blocked(_)) {
                    rec.enabled = true;
                    rec.active = true;
                }
            }
        }

        for pid in &preset.enabled_plugins {
            if let Some(rec) = self.records.get_mut(pid) {
                if !matches!(rec.security, SecurityLevel::Blocked(_)) {
                    rec.enabled = true;
                    rec.active = true;
                }
            }
        }

        // Keep user-imported LX .js sources enabled whenever the preset enables `source.lx-sandbox`
        if preset.enabled_plugins.iter().any(|p| p == "source.lx-sandbox") {
            for rec in self.records.values_mut() {
                if rec.manifest.id.starts_with("user.source.")
                    && rec.manifest.config.get("script_file").is_some()
                    && !matches!(rec.security, SecurityLevel::Blocked(_))
                {
                    rec.enabled = true;
                    rec.active = true;
                }
            }
        }

        for group in PluginGroup::built_in_all() {
            if group.is_exclusive() {
                let has_active = self
                    .records
                    .values()
                    .any(|r| r.manifest.group == *group && r.active);
                if !has_active {
                    let fits = |r: &PluginRecord| r.manifest.group == *group && !matches!(r.security, SecurityLevel::Blocked(_));
                    let usual = self.records.values().find(|r| r.manifest.id == USUAL_LANGUAGE && fits(r)).map(|r| r.manifest.id.clone());
                    if let Some(first) = self.records.values_mut().find(|r| fits(r) && usual.as_ref().is_none_or(|id| *id == r.manifest.id)) {
                        first.enabled = true;
                        first.active = true;
                    }
                }
            }
        }

        self.active_preset = preset.id.clone();
        self.log(format!("已切换预设: {}", preset.name));
    }

    pub fn activate_plugin(&mut self, plugin_id: &str) {
        let Some((group, blocked, name)) = self.records.get(plugin_id).map(|r| {
            (
                r.manifest.group.clone(),
                matches!(r.security, SecurityLevel::Blocked(_)),
                r.manifest.name.clone(),
            )
        }) else {
            return;
        };
        if blocked {
            self.log(format!("无法启用被安全拦截的插件: {}", name));
            return;
        }
        if group.is_exclusive() {
            for rec in self.records.values_mut() {
                if rec.manifest.group == group {
                    rec.active = false;
                    rec.enabled = false;
                }
            }
        }
        if let Some(rec) = self.records.get_mut(plugin_id) {
            rec.enabled = true;
            rec.active = true;
        }
        self.log(format!("槽位热切换 [{}] -> {}", group.short_label(), name));
    }

    pub fn toggle_plugin(&mut self, plugin_id: &str) {
        let Some((group, currently_enabled, blocked, name)) = self.records.get(plugin_id).map(|r| {
            (
                r.manifest.group.clone(),
                r.enabled,
                matches!(r.security, SecurityLevel::Blocked(_)),
                r.manifest.name.clone(),
            )
        }) else {
            return;
        };
        if blocked {
            self.log(format!("安全门禁拒绝启用: {}", name));
            return;
        }
        if group.is_exclusive() {
            self.activate_plugin(plugin_id);
            return;
        }
        if let Some(rec) = self.records.get_mut(plugin_id) {
            rec.enabled = !currently_enabled;
            rec.active = rec.enabled;
        }
        self.log(format!(
            "{}插件 [{}]: {}",
            if currently_enabled { "已卸载/停用" } else { "已挂载" },
            group.short_label(),
            name
        ));
    }

    /// Save plugin state and stop helper processes. Call once before exiting.
    pub fn shutdown(&mut self) {
        if let Some(rt) = self.runtime.as_mut() {
            rt.shutdown();
        }
    }

    fn without_screen_change<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
        let previous = std::mem::replace(&mut self.internal, true);
        let result = work(self);
        self.internal = previous;
        result
    }
    /// Intermediate commands must not claim a device if the operation later fails.
    pub fn execute_step(&mut self, cmd: KernelCommand) -> Result<String, String> {
        self.without_screen_change(|k| k.execute_as(cmd, 0))
    }
    /// Failures are also shown in the status bar, so shells need not repeat them.
    pub fn execute(&mut self, cmd: KernelCommand) -> Result<String, String> {
        use lx_contract::{AppearanceAction, ListsAction, MarketAction, PlazaAction, RecordAction, SearchAction, SongKeyAction, SourceAction, UiAction, UpdateAction};
        // A page can send these on its own. The worker confirms a relocation only after the move succeeds.
        let user = !self.internal && !matches!(&cmd,
            KernelCommand::Heard { .. } | KernelCommand::ForkPluginForEdit { .. }
            | KernelCommand::Lists { action: ListsAction::AskRemove { .. } | ListsAction::Relocate { .. } }
            | KernelCommand::Ui { action: UiAction::Look { .. } }
            | KernelCommand::SongKey { action: SongKeyAction::Look }
            | KernelCommand::Search { action: SearchAction::Hot { .. } | SearchAction::Tips { .. } | SearchAction::More }
            | KernelCommand::Plaza { action: PlazaAction::More }
            | KernelCommand::Appearance { action: AppearanceAction::System { .. } }
            | KernelCommand::Record { action: RecordAction::Devices }
            | KernelCommand::Market { action: MarketAction::Refresh { .. } | MarketAction::Check }
            | KernelCommand::Sources { action: SourceAction::Check { .. } }
            | KernelCommand::Update { action: UpdateAction::Check | UpdateAction::Refused { .. } }
        );
        let result = self.execute_step(cmd);
        if user && result.is_ok() {
            if let Some(rt) = self.runtime.as_mut() {
                rt.screen_used();
            }
        }
        result
    }
    /// Every command comes by here, whoever gives it. A plugin that takes it does it from now on by itself.
    fn execute_as(&mut self, cmd: KernelCommand, turn: u64) -> Result<String, String> {
        if self.runtime.as_mut().is_some_and(|rt| rt.take_over(&cmd, turn)) {
            return Ok("ok".into());
        }
        let result = self.dispatch(cmd);
        if let Err(e) = &result {
            self.set_notice(e.clone());
        }
        result
    }

    fn dispatch(&mut self, cmd: KernelCommand) -> Result<String, String> {
        match cmd {
            // One that was taken out comes back when it is wanted.
            KernelCommand::ActivatePlugin { plugin_id } | KernelCommand::TogglePlugin { plugin_id } if self.uninstalled.contains_key(&plugin_id) => {
                let news = self.install_official(&plugin_id)?;
                self.activate_plugin(&plugin_id);
                self.layout_chosen(&plugin_id);
                self.theme_chosen();
                self.save_choices();
                self.poll_runtime();
                Ok(news)
            }
            KernelCommand::ActivatePlugin { plugin_id } | KernelCommand::TogglePlugin { plugin_id }
                if self.records.get(&plugin_id).is_none_or(|r| matches!(r.security, SecurityLevel::Blocked(_))) =>
            {
                Err("插件不存在或已被安全检查拦截，请在插件中心确认".into())
            }
            KernelCommand::ActivatePlugin { plugin_id } => {
                self.activate_plugin(&plugin_id);
                self.layout_chosen(&plugin_id);
                self.theme_chosen();
                self.save_choices();
                self.poll_runtime();
                if self.records.get(&plugin_id).is_some_and(|r| r.manifest.group == PluginGroup::AudioEngine) {
                    let note = self.snapshot("").playback.engine_note;
                    if !note.is_empty() {
                        return Ok(note);
                    }
                }
                Ok("ok".into())
            }
            KernelCommand::TogglePlugin { plugin_id } => {
                self.toggle_plugin(&plugin_id);
                self.layout_chosen(&plugin_id);
                self.theme_chosen();
                self.save_choices();
                self.poll_runtime();
                Ok("ok".into())
            }
            KernelCommand::ApplyPreset { preset_id } => {
                if !self.presets.iter().any(|p| p.id == preset_id) {
                    return Err("没有这个预设，请重新选择".into());
                }
                self.old_look = false;
                self.apply_preset(&preset_id);
                self.theme_chosen();
                self.save_choices();
                self.poll_runtime();
                Ok("ok".into())
            }
            KernelCommand::Appearance { action } => self.change_appearance(action),
            KernelCommand::Moving { action } => {
                let now = self.snapshot("");
                let moved = self.runtime.as_mut().ok_or("运行时未就绪")?.moving(&action, &now)?;
                let failed = moved.commands.into_iter().filter(|c| !matches!(c, KernelCommand::Moving { .. })).filter_map(|c| self.execute(c).err()).count();
                let text = if failed > 0 { format!("{}，{failed} 项设置在这里用不了，已跳过", moved.text) } else { moved.text };
                self.set_notice(text.clone());
                Ok(text)
            }
            KernelCommand::ReloadUserPlugins => {
                self.reload_by_hand();
                Ok("ok".into())
            }
            KernelCommand::ForkPluginForEdit { plugin_id } => self.fork_plugin_for_edit(&plugin_id),
            KernelCommand::ResetPluginOverride { plugin_id } => {
                self.reset_plugin_override(&plugin_id)
            }
            KernelCommand::UpdateLayout {
                font_size,
                sidebar_width,
                sidebar_position,
                row_height,
                show_audio_bar,
                show_charts_shelf,
                show_platform_tabs,
                show_sidebar_playlists,
                transport_position,
                density,
                toggle_sidebar_item,
                move_sidebar_item_up,
                rename_sidebar_item,
            } => {
                let mut layout = self.kept_layout();
                if let Some(size)=font_size{layout.font_size=size.clamp(15,18);}
                if let Some(w) = sidebar_width {
                    layout.sidebar_width = w.clamp(180, 320);
                }
                if let Some(spos) = sidebar_position {
                    if spos == "left" || spos == "right" {
                        layout.sidebar_position = spos;
                    }
                }
                if let Some(h) = row_height {
                    layout.row_height = h.clamp(38, 68);
                }
                if let Some(b) = show_audio_bar {
                    layout.show_audio_bar = b;
                }
                if let Some(b) = show_charts_shelf {
                    layout = layout.with(&serde_json::json!({ "show_charts_shelf": b }))?;
                }
                if let Some(b) = show_platform_tabs {
                    layout.show_platform_tabs = b;
                }
                if let Some(b) = show_sidebar_playlists {
                    layout.show_sidebar_playlists = b;
                }
                if let Some(pos) = transport_position {
                    if pos == "top" || pos == "bottom" {
                        layout.transport_position = pos;
                    }
                }
                if let Some(d) = density {
                    layout.density = d;
                }
                if let Some(item_id) = toggle_sidebar_item {
                    if let Some(it) = layout.sidebar_items.iter_mut().find(|i| i.id == item_id) {
                        it.visible = !it.visible;
                    }
                }
                if let Some(item_id) = move_sidebar_item_up {
                    if let Some(idx) = layout.sidebar_items.iter().position(|i| i.id == item_id) {
                        if idx > 0 {
                            layout.sidebar_items.swap(idx, idx - 1);
                        } else if layout.sidebar_items.len() > 1 {
                            let first = layout.sidebar_items.remove(0);
                            layout.sidebar_items.push(first);
                        }
                    }
                }
                if let Some((item_id, new_lbl)) = rename_sidebar_item {
                    let trimmed = new_lbl.trim();
                    if !trimmed.is_empty() {
                        if let Some(it) = layout.sidebar_items.iter_mut().find(|i| i.id == item_id) {
                            it.label = trimmed.to_string();
                        }
                    }
                }
                self.write_layout(&layout)?;
                Ok("布局已实时更新".into())
            }
            KernelCommand::Layout { action } => self.change_layout(action),
            KernelCommand::SaveUserPlugin {
                relative_path,
                content,
            } => {
                self.check_file(&relative_path, &content)?;
                user_plugins::write_user_plugin_file(&self.plugins_dir, &relative_path, &content)?;
                self.reload_user_plugins();
                self.log(format!("已保存并热重载插件: {}", relative_path));
                Ok(relative_path)
            }
            KernelCommand::CreateUserPlugin {
                group_id,
                slug,
                name,
                starter,
            } => {
                // In a group of the user it is a script, which also stands with the other scripts.
                let own = self.categories.iter().position(|c| c.id == group_id);
                let kind = if own.is_some() { "integration" } else { &group_id };
                let (pid, rel) = user_plugins::scaffold_user_plugin(&self.plugins_dir, kind, &slug, &name, &starter)?;
                if let Some(i) = own {
                    self.categories[i].plugins.push(pid.clone());
                }
                self.reload_user_plugins();
                // One that wants to run programs waits until the user has agreed.
                if self.records.get(&pid).is_none_or(|r| r.asks.is_empty()) {
                    self.activate_plugin(&pid);
                }
                self.save_choices();
                self.log(format!("已新建插件「{}」", name));
                Ok(rel)
            }
            KernelCommand::ImportLxSourceScript { path } => {
                let src = PathBuf::from(&path);
                if !src.is_file() {
                    return Err(format!("找不到落雪源文件: {}", path));
                }
                let raw = std::fs::read(&src).map_err(|e| format!("读取失败: {}", e))?;
                let raw = String::from_utf8_lossy(&raw);
                let stem = src
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("lx-source");
                self.install_lx_source_content(&raw, stem, None, true)
            }
            KernelCommand::RemoveUserPlugin { plugin_id } => {
                if self.builtin_ids.contains(&plugin_id) {
                    return self.uninstall_official(&plugin_id);
                }
                let rec = self.records.get(&plugin_id).ok_or("插件不存在")?;
                let name = rec.manifest.name.clone();
                let files = [rec.manifest.source_path.clone(), rec.manifest.config["script_file"].as_str().map(String::from), rec.manifest.config["font_file"].as_str().map(String::from)];
                let own = self.only_its(&rec.manifest);
                self.hide_font(&plugin_id);
                for rel in files.into_iter().flatten().chain(self.forget_package(&plugin_id)) {
                    user_plugins::remove_user_plugin_file(&self.plugins_dir, &rel)?;
                }
                for rel in own.iter().filter(|rel| self.plugins_dir.join(rel).is_file()) {
                    let _ = user_plugins::remove_user_plugin_file(&self.plugins_dir, rel);
                }
                self.reload_user_plugins();
                self.save_choices();
                self.poll_runtime();
                let message = format!("已删除「{name}」，文件保留在插件目录的 .removed 文件夹");
                self.set_notice(message.clone());
                Ok(message)
            }
            KernelCommand::Font { action } => self.change_font(action),
            // It is in the program already, so the market need not even be on.
            KernelCommand::Market { action: lx_contract::MarketAction::Install { id } } if self.uninstalled.contains_key(&id) => self.install_official(&id),
            KernelCommand::Market { action } => self.change_market(action),
            KernelCommand::Update { action: lx_contract::UpdateAction::Later } => self.not_this_player(),
            KernelCommand::Category { action } => self.change_categories(action),
            KernelCommand::AllowProgram { plugin_id, allow } => self.allow_program(&plugin_id, allow),
            KernelCommand::RevealPlugin { plugin_id } => self.reveal_plugin(&plugin_id),
            KernelCommand::ExportSource { plugin_id, target_path } => {
                let gate = GateView { records: &self.records, plugins_dir: &self.plugins_dir, allowed: &self.allowed };
                let script = gate.lx_scripts().into_iter().find(|s| s.id == plugin_id).ok_or("音源不存在")?;
                std::fs::copy(&script.path, &target_path).map_err(|e| format!("导出失败：{e}"))?;
                let message = format!("已导出音源「{}」", script.name);
                self.set_notice(message.clone());
                Ok(message)
            }
            other => {
                if let KernelCommand::SetActiveLxSource { ref source_id } = other {
                    if source_id.starts_with("user.source.") {
                        self.activate_plugin(source_id);
                    }
                }
                self.kernel_notice = None;
                let gate = GateView {
                    records: &self.records,
                    allowed: &self.allowed,
                    plugins_dir: &self.plugins_dir,
                };
                if let Some(rt) = self.runtime.as_mut() {
                    let res = rt.handle(&other, &gate)?;
                    rt.poll(&gate);
                    if let Some(note) = res {
                        self.log(note.clone());
                        return Ok(note);
                    }
                    Ok("ok".into())
                } else {
                    Err("当前未挂载播放与曲库运行时插件".into())
                }
            }
        }
    }

    pub fn set_notice(&mut self, msg: impl Into<String>) {
        let m = msg.into();
        self.log(m.clone());
        self.kernel_notice = Some((m, std::time::Instant::now()));
    }

    pub fn install_fetched_lx_source(&mut self, url: &str, raw: &str) -> Result<String, String> {
        let trimmed = url.trim();
        let url_no_query = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
        let tail = url_no_query
            .rsplit('/')
            .next()
            .unwrap_or("online-lx-source.js");
        let stem = tail.strip_suffix(".js").unwrap_or(tail);
        let stem = if stem.trim().is_empty() {
            "online-lx-source"
        } else {
            stem
        };
        self.install_lx_source_content(raw, stem, Some(trimmed), true)
    }

    /// A new version in the place of the old one: its order, its switch and its id stay. The old text is kept once.
    fn renew_source(&mut self, id: &str, url: &str, text: &str) -> Result<String, String> {
        let about = user_plugins::script_header(text)?;
        let rec = self.records.get(id).filter(|r| r.manifest.group == PluginGroup::Source && !r.built_in).ok_or("音源不存在")?;
        let (mut m, was) = (rec.manifest.clone(), rec.manifest.version.clone());
        let script = m.config["script_file"].as_str().filter(|rel| security::is_safe_plugin_relpath(rel)).ok_or("音源不存在")?.to_owned();
        let manifest = m.source_path.clone().ok_or("音源不存在")?;
        let bin = self.plugins_dir.join(".removed");
        let name = script.rsplit(['/', '\\']).next().unwrap_or("source.js");
        std::fs::create_dir_all(&bin).and_then(|_| std::fs::copy(self.plugins_dir.join(&script), bin.join(format!("last-{name}.bak")))).map_err(|e| e.to_string())?;
        for (key, value) in about {
            match key.as_str() {
                "name" => m.name = value,
                "version" => m.version = value,
                "author" => m.author = value,
                "description" => m.description = value,
                _ => m.config["homepage"] = value.into(),
            }
        }
        m.config["import_source"] = serde_json::json!({ "type": "online", "url": url, "sha256": lx_contract::seal_of(text.as_bytes()) });
        user_plugins::write_user_plugin_file(&self.plugins_dir, &script, text)?;
        user_plugins::write_user_plugin_file(&self.plugins_dir, &manifest, &serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?)?;
        self.reload_user_plugins();
        self.poll_runtime();
        // One that is switched off only learns that it is new.
        let _ = self.execute(KernelCommand::Sources { action: lx_contract::SourceAction::Start { id: id.into() } });
        let news = if m.version.is_empty() || m.version == was { format!("已更新音源「{}」", m.name) } else { format!("已更新音源「{}」到 {}", m.name, m.version) };
        self.set_notice(news.clone());
        Ok(news)
    }

    fn install_lx_source_content(
        &mut self,
        raw: &str,
        stem: &str,
        online_url: Option<&str>,
        first: bool,
    ) -> Result<String, String> {
        let about = user_plugins::script_header(raw)?;
        let field = |key: &str| about.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        let name = field("name").unwrap_or_else(|| stem.to_string());

        let mut slug: String =
            stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(60).collect();
        if slug.trim_matches('_').is_empty() {
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(stem, &mut hash);
            slug = format!("lx-src-{:08x}", std::hash::Hasher::finish(&hash) as u32);
        }
        let gate = GateView { records: &self.records, plugins_dir: &self.plugins_dir, allowed: &self.allowed };
        let present = gate.lx_scripts();
        for script in &present {
            if std::fs::read(&script.path).is_ok_and(|old| old == raw.as_bytes()) && script.name == name {
                return Err(format!("脚本内容与已有的音源「{}」相同", script.name));
            }
        }
        // A script of the same name is an update. Others keep their place: many scripts are called `index.js`.
        let base = slug.clone();
        let mut n = 1;
        while present.iter().any(|s| s.id == format!("user.source.{slug}") && s.name != name) {
            n += 1;
            slug = format!("{base}-{n}");
        }
        let pid = format!("user.source.{slug}");
        let updated = present.iter().any(|s| s.id == pid);
        let js_rel = format!("sources/{slug}.js");
        user_plugins::write_user_plugin_file(&self.plugins_dir, &js_rel, raw)?;

        let manifest_rel = format!("sources/{slug}.plugin.json");
        let manifest = PluginManifest {
            id: pid.clone(),
            name: name.clone(),
            version: field("version").unwrap_or_default(),
            group: PluginGroup::Source,
            runtime: lx_contract::PluginRuntime::SandboxedScript,
            author: field("author").unwrap_or_default(),
            description: field("description").unwrap_or_else(|| "自定义音源".into()),
            provides: vec!["media.source.lx".into()],
            requires: vec![],
            permissions: vec![lx_contract::Permission::NetDomains(vec!["user-imported-lx-source".into()])],
            platforms: ["windows", "macos", "linux", "web", "docker", "android", "ios"].map(String::from).to_vec(),
            editable: true,
            source_path: Some(manifest_rel.clone()),
            config: serde_json::json!({
                "lx_api_version": "2.0",
                "script_file": js_rel,
                "homepage": field("homepage").unwrap_or_default(),
                "import_source": match online_url {
                    Some(u) => serde_json::json!({ "type": "online", "url": u, "sha256": lx_contract::seal_of(raw.as_bytes()) }),
                    None => serde_json::json!({ "type": "local" }),
                },
            }),
        };
        let json = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        user_plugins::write_user_plugin_file(&self.plugins_dir, &manifest_rel, &json)?;
        self.reload_user_plugins();
        self.activate_plugin(&pid);
        self.save_choices();
        // Ask the newest one first, unless it only came along from another device, and learn what it can do.
        if first || !present.iter().any(|s| s.enabled) {
            let _ = self.execute(KernelCommand::SetActiveLxSource { source_id: pid.clone() });
        }
        self.poll_runtime();
        let _ = self.execute(KernelCommand::Sources { action: lx_contract::SourceAction::Start { id: pid } });
        self.log(format!("已导入音源「{name}」({js_rel})"));
        let notice = if updated { format!("已更新音源「{name}」") } else { format!("已导入音源「{name}」，优先使用") };
        self.kernel_notice = Some((notice.clone(), std::time::Instant::now()));
        Ok(notice)
    }

    pub fn read_plugin_source(&self, rel_path: &str) -> Result<String, String> {
        user_plugins::read_user_plugin_file(&self.plugins_dir, rel_path)
    }

    fn active_layout_id(&self) -> String {
        self.records.values().find(|r| r.manifest.group == PluginGroup::Layout && r.active).map_or_else(|| COVERS.into(), |r| r.manifest.id.clone())
    }
    /// What is on screen: the layout, and the colours of the lyrics page that the theme brings along.
    pub fn active_layout(&self) -> LayoutTokens {
        let mut tokens = self.kept_layout();
        if let Some(look) = self.theme_lyric() {
            tokens.wear(look);
            tokens.settle();
        }
        tokens
    }
    /// The layout as its file has it. Only this may be written back.
    fn kept_layout(&self) -> LayoutTokens {
        let used = self.records.values().find(|r| r.manifest.group == PluginGroup::Layout && r.active).map(|r| &r.manifest);
        let mut tokens = used.and_then(|m| serde_json::from_value::<LayoutTokens>(m.config.clone()).ok()).unwrap_or_default();
        // Pages added by an update also appear in layouts saved before it.
        let known = default_sidebar_items();
        let (joined, mut found) = (tokens.sidebar_items.iter().any(|i| i.id == "discover"), false);
        for (at, item) in known.iter().enumerate() {
            if !tokens.sidebar_items.iter().any(|i| i.id == item.id) {
                // Below the one it usually follows, wherever the user has put that.
                let after = known[..at].iter().rev().find_map(|k| tokens.sidebar_items.iter().position(|i| i.id == k.id));
                tokens.sidebar_items.insert(after.map_or(0, |n| n + 1), item.clone());
            }
        }
        // One entry instead of the two there were, and none for who wanted neither.
        if !joined {
            for item in tokens.sidebar_items.iter_mut().filter(|i| ["songlist", "charts"].contains(&i.id.as_str())) {
                found |= std::mem::take(&mut item.visible);
            }
            if let Some(item) = tokens.sidebar_items.iter_mut().find(|i| i.id == "discover") {
                item.visible = found;
            }
        }
        let version = used.map_or(LayoutTokens::VERSION, |m| m.config["layout_version"].as_u64().unwrap_or_default());
        tokens.settle_version(version, used.is_some_and(|m| m.id == COVERS));
        tokens
    }
    /// Into the file of the layout in use. An official one gets a file of its own first.
    fn write_layout(&mut self, layout: &LayoutTokens) -> Result<(), String> {
        let id = self.active_layout_id();
        let rel_path = self.fork_plugin_for_edit(&id)?;
        let mut m = self.records.get(&id).ok_or("当前布局不存在")?.manifest.clone();
        m.config = serde_json::to_value(layout).map_err(|e| e.to_string())?;
        m.config["layout_version"] = LayoutTokens::VERSION.into();
        let json = serde_json::to_string_pretty(&m).map_err(|e| e.to_string())?;
        user_plugins::write_user_plugin_file(&self.plugins_dir, &rel_path, &json)?;
        self.reload_user_plugins();
        self.log(format!("布局已保存到 plugins/{rel_path}"));
        Ok(())
    }
    fn change_layout(&mut self, action: lx_contract::LayoutAction) -> Result<String, String> {
        use lx_contract::LayoutAction::*;
        let mut layout = self.kept_layout();
        match action {
            Set { layout: mut change } => {
                if self.theme_lyric().is_some() {
                    // The theme keeps these. The rest is checked first, so that a mistake changes nothing at all.
                    let new = self.active_layout().with(&change)?;
                    let all = change.as_object_mut().ok_or("布局应为 JSON 对象")?;
                    let before = all.len();
                    all.retain(|key, _| !lx_contract::is_lyric_look(key));
                    if all.len() < before {
                        self.keep_theme_lyric(new.lyric_look())?;
                    }
                    if all.is_empty() {
                        return Ok("ok".into());
                    }
                }
                self.write_layout(&layout.with(&change)?)?;
                Ok("ok".into())
            }
            Move { part, zone, place, x, y } => {
                layout.put_part(&part, &zone, place, [x, y])?;
                self.write_layout(&layout)?;
                Ok("ok".into())
            }
            Save { name } => {
                let name: String = name.trim().chars().take(40).collect();
                if name.is_empty() {
                    return Err("请填写预设名称".into());
                }
                // The same name again means the same preset, as long as it is one of the user's.
                let own = |r: &&PluginRecord| r.manifest.group == PluginGroup::Layout && !self.builtin_ids.contains(&r.manifest.id);
                let known = self.records.values().filter(own).find(|r| r.manifest.name == name).map(|r| r.manifest.id.clone());
                let id = match known {
                    Some(id) => id,
                    None => {
                        let (id, _) = user_plugins::scaffold_user_plugin(&self.plugins_dir, "layout", "", &name, "")?;
                        self.reload_user_plugins();
                        id
                    }
                };
                self.activate_plugin(&id);
                self.write_layout(&layout)?;
                self.layout_chosen(&id);
                self.save_choices();
                let message = format!("已保存布局预设「{name}」");
                self.set_notice(message.clone());
                Ok(message)
            }
            Reset => {
                let id = self.active_layout_id();
                if self.builtin_ids.contains(&id) {
                    self.reset_plugin_override(&id)?;
                } else {
                    self.write_layout(&LayoutTokens::default())?;
                }
                self.set_notice("布局已恢复默认");
                Ok("布局已恢复默认".into())
            }
        }
    }

    fn active_audio_engine_name(&self) -> String {
        self.records
            .values()
            .find(|r| r.manifest.group == PluginGroup::AudioEngine && r.active)
            .map(|r| r.manifest.name.clone())
            .unwrap_or_else(|| "未挂载播放引擎".into())
    }

    fn active_dsp_names(&self) -> Vec<String> {
        self.records
            .values()
            .filter(|r| r.manifest.group == PluginGroup::AudioDsp && r.enabled)
            .map(|r| r.manifest.name.clone())
            .collect()
    }

    fn views(&self) -> Views {
        let mut group_order: Vec<PluginGroup> = PluginGroup::built_in_all().to_vec();
        let mut inside: BTreeMap<String, Vec<&PluginRecord>> = BTreeMap::new();
        for rec in self.records.values() {
            // Its own group stays, so that it can go back.
            if !group_order.contains(&rec.manifest.group) {
                group_order.push(rec.manifest.group.clone());
            }
            inside.entry(self.place_of(rec)).or_default().push(rec);
        }

        let sidebar_groups: Vec<SidebarGroupSummary> = group_order
            .into_iter()
            .map(|g| {
                let members = inside.remove(&g.id()).unwrap_or_default();
                let enabled_count = members.iter().filter(|r| r.enabled).count();
                let active_names = members
                    .iter()
                    .filter(|r| r.active)
                    .map(|r| r.manifest.name.clone())
                    .collect();
                SidebarGroupSummary {
                    id: g.id(),
                    label: g.label_zh(),
                    short_label: g.short_label(),
                    exclusive: g.is_exclusive(),
                    total_count: members.len(),
                    enabled_count,
                    active_names,
                    own: false,
                    plugins: members.iter().map(|r| r.manifest.id.clone()).collect(),
                }
            })
            .chain(self.own_groups())
            .collect();
        Views {
            plugins: Arc::new(self.records.values().cloned().collect()),
            uninstalled: Arc::new(self.uninstalled.values().cloned().collect()),
            groups: Arc::new(sidebar_groups),
            theme: self.active_theme(),
            appearance: Arc::new(self.appearance()),
            language: Arc::new(self.records.values().find(|r| r.manifest.group == PluginGroup::Language && r.active).map(|r| lx_contract::LanguageDto::of(&r.manifest.id, &r.manifest.config)).unwrap_or_default()),
            layout: self.active_layout(),
        }
    }

    pub fn snapshot(&mut self, platform_label: &str) -> KernelSnapshot {
        self.poll_runtime();

        let views = self.views.get((self.records.version(), self.categories.version(), self.places.version()), || self.views());

        let proj: RuntimeProjection = {
            let gate = GateView {
                records: &self.records,
                allowed: &self.allowed,
                plugins_dir: &self.plugins_dir,
            };
            if let Some(rt) = self.runtime.as_ref() {
                rt.projection(&gate)
            } else {
                RuntimeProjection {
                    playlists: self.fallback_playlists.clone().into(),
                    active_playlist_id: "default".into(),
                    active_playlist_title: "曲库".into(),
                    tracks: self.fallback_tracks.clone().into(),
                    volume: 75,
                    speed_percent: 100,
                    ..Default::default()
                }
            }
        };

        let mode_label = proj
            .playback_modes
            .get(proj.active_mode_idx)
            .cloned()
            .unwrap_or_else(|| "顺序播放".into());

        let is_on = |pid: &str| {
            self.records
                .get(pid)
                .is_some_and(|r| r.enabled && !matches!(r.security, SecurityLevel::Blocked(_)))
        };
        let plat_specs = [
            ("wy", "网易云音乐", "网易云", "source.netease-public"),
            ("tx", "QQ音乐", "QQ音乐", "source.qq-public"),
            ("kg", "酷狗音乐", "酷狗", "source.kugou-public"),
            ("kw", "酷我音乐", "酷我", "source.kuwo-public"),
            ("mg", "咪咕音乐", "咪咕", "source.migu-public"),
            ("qs", "汽水音乐", "汽水", "source.soda-public"),
            ("bili", "哔哩哔哩", "B站", "source.bilibili-public"),
            ("git", "歌曲索引", "索引", "source.song-index"),
        ];
        let any_plat = plat_specs.iter().any(|(_, _, _, pid)| is_on(pid)) || !proj.platforms.is_empty();
        let mut platforms = Vec::new();
        for (id, label, short, pid) in plat_specs {
            platforms.push(SourcePlatformDto {
                id: id.into(),
                label: label.into(),
                short: short.into(),
                plugin_id: pid.into(),
                enabled: is_on(pid) && (id != "git" || !proj.options.song_index.is_empty()),
            });
        }
        platforms.extend(proj.platforms);
        platforms.push(SourcePlatformDto {
            id: "all".into(),
            label: "聚合搜索".into(),
            short: "聚合".into(),
            plugin_id: "source.lx-sandbox".into(),
            enabled: any_plat,
        });

        let market = self.market_dto(&proj.options);
        let offers = self.offers(&market, &proj.update, &proj.options);
        let jobs = proj.jobs.into_iter().chain(offers).collect();
        KernelSnapshot {
            app_name: "LX Music".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            platform: platform_label.into(),
            system: std::env::consts::OS.into(),
            active_preset: self.active_preset.clone(),
            presets: self.presets.clone(),
            theme: views.theme,
            appearance: views.appearance,
            language: views.language,
            layout: views.layout,
            sidebar_groups: views.groups,
            platforms,
            plugins: views.plugins,
            uninstalled: views.uninstalled,
            playlists: proj.playlists,
            local_songs: proj.local_songs,
            recent: proj.recent,
            home: proj.home,
            active_playlist_id: proj.active_playlist_id,
            active_playlist_title: proj.active_playlist_title,
            playlist_filter: proj.playlist_filter,
            tracks: proj.tracks,
            charts: proj.charts,
            plaza: proj.plaza,
            search: proj.search,
            sound: proj.sound,
            desktop_lyric: proj.desktop_lyric,
            hotkeys: proj.hotkeys,
            options: proj.options,
            last_search_query: proj.last_search_query,
            last_search_source: proj.last_search_source,
            search_history:proj.search_history,
            disliked_count:proj.disliked_count,
            kept_songs: proj.kept_songs,
            dislike_rules: proj.dislike_rules,
            artwork:proj.artwork,
            search_lists_mode: proj.search_lists_mode,
            catalog_loading: proj.catalog_loading,
            search_songlists: proj.search_songlists,
            eq_presets: proj.eq_presets,
            playback_modes: proj.playback_modes,
            audio_devices: proj.audio_devices,
            lyrics_lines: proj.lyrics_lines,
            downloads: proj.downloads,
            downloads_dir: proj.downloads_dir,
            transfers: proj.transfers,
            lists: proj.lists,
            effects: proj.effects,
            recognition: proj.recognition,
            comments: proj.comments,
            lyric_finder: proj.lyric_finder,
            open_api: self.open_api_state.clone(),
            original_dir: self.runtime.as_ref().map(|rt| rt.original_dir()).unwrap_or_default(),
            song_key: proj.song_key,
            update: proj.update,
            mpv: proj.mpv,
            market,
            jobs,
            sing: proj.sing,
            record: proj.record,
            scripts: proj.scripts,
                ui: proj.ui,
            video: proj.video,
            sync: proj.sync,
            cloud: proj.cloud,
            folia: proj.folia,
            accounts: proj.accounts,
            sources: proj.sources,
            playback: PlaybackSnapshot {
                playing: proj.playing,
                loading: proj.loading,
                current_track: proj.current_track,
                kept_in: proj.kept_in,
                position_sec: proj.position_sec,
                position_ms:proj.position_ms,
                duration_sec: proj.duration_sec,
                volume: proj.volume,
                muted:proj.muted,
                mode: mode_label,
                active_mode_idx: proj.active_mode_idx,
                speed_percent: proj.speed_percent,
                active_eq_preset: proj.active_eq_preset,
                active_device: proj.active_device,
                active_engine: self.active_audio_engine_name(),
                active_dsps: self.active_dsp_names(),
                preferred_quality: if proj.preferred_quality.is_empty() {
                    "320k".into()
                } else {
                    proj.preferred_quality
                },
                sleep_timer_rem_sec: proj.sleep_timer_rem_sec,
                lyric_offset_ms: proj.lyric_offset_ms,
                show_translation: proj.show_translation,
                show_roman: proj.show_roman,
                desktop_lyrics_open: proj.desktop_lyrics_open,
                queue_count: proj.queue_count,
                list: proj.list,
                active_lx_source: if proj.active_lx_source.is_empty() {
                    "auto".into()
                } else {
                    proj.active_lx_source
                },
                auto_skip_on_error: proj.auto_skip_on_error,
                startup_auto_play: proj.startup_auto_play,
                quality: proj.quality,
                quality_detail: proj.quality_detail,
                quality_lowered: proj.quality_lowered,
                browser: proj.browser,
                host_sound: proj.host_sound,
                engine_note: proj.engine_note,
            },
            plugins_dir: self.plugins_dir.to_string_lossy().into_owned(),
            mcp_enabled: self.is_mcp_enabled(),
            status_message: self
                .kernel_notice
                .as_ref()
                .filter(|(_, ts)| ts.elapsed() < std::time::Duration::from_secs(8))
                .map(|(m, _)| m.clone())
                .or(proj.status_message),
            audit_log: self.audit_log.iter().rev().take(16).cloned().collect(),
        }
    }

    fn log(&mut self, entry: impl Into<String>) {
        self.audit_log.push(entry.into());
        if self.audit_log.len() > 64 {
            let drain = self.audit_log.len() - 64;
            self.audit_log.drain(0..drain);
        }
    }
}

fn compute_dir_fingerprint(dir: &Path) -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

    fn walk(path: &Path, items: &mut Vec<(String, u64, u128)>) {
        let Ok(rd) = std::fs::read_dir(path) else {
            return;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk(&p, items);
            } else if p.is_file() {
                let name = p.to_string_lossy().to_string();
                if name.ends_with(".plugin.json") || name.ends_with(".js") {
                    if let Ok(meta) = entry.metadata() {
                        let mtime = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                            .map(|d| d.as_nanos())
                            .unwrap_or(0);
                        items.push((name, meta.len(), mtime));
                    }
                }
            }
        }
    }

    let mut items = Vec::new();
    walk(dir, &mut items);
    items.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = DefaultHasher::new();
    items.hash(&mut hasher);
    hasher.finish().max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_may_ask_every_server_but_no_nonsense() {
        let mut one = PluginManifest {
            id: "bad.source".into(),
            name: "Bad".into(),
            version: "0.1.0".into(),
            group: PluginGroup::Source,
            runtime: lx_contract::PluginRuntime::SandboxedScript,
            author: "x".into(),
            description: "x".into(),
            provides: vec!["media.source".into()],
            requires: vec![],
            permissions: vec![lx_contract::Permission::NetDomains(vec!["*".into()])],
            platforms: vec![],
            editable: true,
            source_path: None,
            config: serde_json::json!({}),
        };
        assert!(!matches!(security::audit_manifest(&one), SecurityLevel::Blocked(_)));
        one.permissions = vec![lx_contract::Permission::NetDomains(vec!["a..b".into()])];
        assert!(matches!(security::audit_manifest(&one), SecurityLevel::Blocked(_)));
    }
}
