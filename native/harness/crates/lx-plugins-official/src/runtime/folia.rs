//! Official plugins `integration.folia-link` and `integration.folia-stage`.
use lx_contract::{FoliaAction, FoliaDto, FoliaPartDto, PluginGate};
use lx_runtime::folia::{Ask, Hub, Link, LinkState, Stage, StageState};
use lx_runtime::store::Store;
use std::path::Path;
use std::time::{Duration, Instant};

const LINK: &str = "integration.folia-link";
const STAGE: &str = "integration.folia-stage";

#[derive(Default)]
pub(super) struct Folia {
    // The servers go before the hub they use.
    link: Option<Link>,
    stage: Option<Stage>,
    pub hub: Hub,
    /// What the user chose, once it was read.
    wanted: Option<(bool, bool)>,
    plugins: (bool, bool),
    error: String,
    retry: Option<Instant>,
}
impl Folia {
    pub fn poll(&mut self, gate: &dyn PluginGate, db: Option<&Path>) {
        let (link, stage) = *self.wanted.get_or_insert_with(|| {
            let db = db.and_then(|p| Store::open(p).ok());
            let get = |key: &str| db.as_ref().and_then(|db| db.get(key));
            (get("folia_link").as_deref() != Some("false"), get("folia_stage").as_deref() == Some("true"))
        });
        self.plugins = (gate.is_plugin_enabled(LINK), gate.is_plugin_enabled(STAGE));
        if !(link && self.plugins.0) {
            self.link = None;
            self.error.clear();
        } else if self.link.is_none() && self.retry.is_none_or(|t| t.elapsed() > Duration::from_secs(10)) {
            match Link::start(&self.hub) {
                Ok(link) => (self.link, self.retry) = (Some(link), None),
                Err(e) => (self.error, self.retry) = (format!("未能开启：{e}"), Some(Instant::now())),
            }
        }
        if !(stage && self.plugins.1) {
            self.stage = None;
        } else if self.stage.is_none() {
            self.stage = Some(Stage::start(&self.hub));
        }
    }
    /// Somebody may ask for songs or lyrics now.
    pub fn running(&self) -> bool {
        self.link.is_some() || self.stage.is_some()
    }
    pub fn next_ask(&self) -> Option<Ask> {
        self.hub.next_ask()
    }
    /// The preference to save and what to tell the user.
    pub fn apply(&mut self, action: &FoliaAction) -> Result<(&'static str, bool, &'static str), String> {
        let wanted = self.wanted.get_or_insert((true, false));
        match *action {
            FoliaAction::Link { enabled } if self.plugins.0 => {
                (wanted.0, self.retry) = (enabled, None);
                Ok(("folia_link", enabled, if enabled { "已开启 Folia 对接" } else { "已关闭 Folia 对接" }))
            }
            FoliaAction::Stage { enabled } if self.plugins.1 => {
                wanted.1 = enabled;
                Ok(("folia_stage", enabled, if enabled { "已开启 Folia 歌词舞台推送" } else { "已关闭 Folia 歌词舞台推送" }))
            }
            _ => Err("该 Folia 插件已停用，请在插件中心启用".into()),
        }
    }
    pub fn close(&mut self) {
        self.link = None;
        self.stage = None;
    }
    pub fn wanted(&self) -> Option<(bool, bool)> {
        self.wanted
    }
    /// Counts once the plugin is on. Returns the name it is kept under.
    pub fn choose(&mut self, link: bool, on: bool) -> &'static str {
        let wanted = self.wanted.get_or_insert((true, false));
        if link {
            (wanted.0, self.retry) = (on, None);
            "folia_link"
        } else {
            wanted.1 = on;
            "folia_stage"
        }
    }
    pub fn dto(&self) -> FoliaDto {
        let (link, stage) = self.wanted.unwrap_or_default();
        let link_state = match self.link.as_ref().map(Link::state).unwrap_or_default() {
            LinkState::Off => "off",
            LinkState::Waiting => "waiting",
            LinkState::Connected => "connected",
            LinkState::Blocked => "blocked",
        };
        let stage_state = match self.stage.as_ref().map(Stage::state).unwrap_or_default() {
            StageState::Off => "off",
            StageState::Waiting => "waiting",
            StageState::Connected => "connected",
            StageState::Paused => "paused",
        };
        FoliaDto {
            link: FoliaPartDto {
                enabled: self.plugins.0,
                on: link,
                state: link_state.into(),
                port: self.link.as_ref().map_or(0, Link::port),
                error: self.error.clone(),
                ..Default::default()
            },
            stage: FoliaPartDto {
                enabled: self.plugins.1,
                on: stage,
                state: stage_state.into(),
                port: self.stage.as_ref().map_or(0, Stage::port),
                detached: self.stage.as_ref().is_some_and(Stage::detached),
                ..Default::default()
            },
        }
    }
}
