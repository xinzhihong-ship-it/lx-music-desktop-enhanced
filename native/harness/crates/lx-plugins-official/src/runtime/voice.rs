//! Takes the voice out while somebody sings along, with a VST3 plugin of the user's choice.
use super::{effects::{self, Effects}, PlayerCmd};
use lx_contract::{PluginGate, SingAction, SingVoiceDto};
use lx_runtime::{
    sing::Score,
    vst3::{voice::{Gives, Remover}, Action, View},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{mpsc::Sender, Arc},
    time::{Duration, Instant},
};

/// Heard songs that are kept, 200 KB for each minute.
const KEPT: usize = 5;
/// The song is not left with its voice for longer than this only because nobody knows what the plugin gives.
const DOUBT: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    gives: String,
    /// What was found out about each plugin: whether it gives the voice, and how much later it is than it says.
    known: BTreeMap<String, (bool, f64)>,
}
#[derive(Default)]
pub(super) struct Voice {
    folder: PathBuf,
    remover: Option<Remover>,
    kept: Kept,
    pub on: bool,
    /// The player sends songs through it, since when.
    routed: Option<Instant>,
    /// The engine of the player can do that.
    local: bool,
    turned: u32,
    scores: Vec<(String, Arc<Score>)>,
    /// How far the listening is, and why it was in vain.
    pub percent: Option<u8>,
    pub trouble: String,
    pub clean: bool,
    said: String,
}

impl Voice {
    /// `wanted` while somebody looks at the sheet.
    pub fn poll(&mut self, gate: &dyn PluginGate, folder: Option<&Path>, effects: &Effects, player: &Sender<PlayerCmd>, wanted: bool) {
        if !wanted && self.remover.is_none() {
            return;
        }
        if !gate.is_plugin_enabled(effects::ID) {
            if let Some(remover) = self.remover.take() {
                self.route(player, false, &remover);
                std::thread::spawn(move || remover.rack().close());
            }
            (self.on, self.percent) = (false, None);
            return;
        }
        let Some(folder) = folder else { return };
        if self.remover.is_none() {
            self.folder = folder.join("vst3-voice");
            self.kept = std::fs::read(self.file()).ok().and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default();
            let remover = Remover::open(self.folder.clone());
            self.remover = Some(remover);
        }
        let Some(remover) = self.remover.clone() else { return };
        self.local = gate.active_in_group("audio-engine").as_deref() == Some("audio.rust-native");
        let view = remover.rack().view();
        let path = view.slots.first().map(|s| s.path.clone()).unwrap_or_default();
        self.on &= !path.is_empty();
        let active = self.on && wanted;
        remover.buffer(effects.found().1);
        remover.switch(active);
        if self.turned != view.turned {
            // Other knobs may give the other half.
            self.turned = view.turned;
            self.kept.known.remove(&path);
        }
        self.route(player, active && self.local, &remover);
        let known = self.known(&path).or_else(|| self.routed.filter(|t| t.elapsed() > DOUBT).map(|_| (Gives::Band, 0.)));
        remover.know(known.map(|k| k.0), known.map_or(0., |k| k.1));
    }
    fn route(&mut self, player: &Sender<PlayerCmd>, on: bool, remover: &Remover) {
        if on != self.routed.is_some() {
            self.routed = on.then(Instant::now);
            let _ = player.send(PlayerCmd::Remover(on.then(|| remover.clone())));
        }
    }
    fn file(&self) -> PathBuf {
        self.folder.join("voice.json")
    }
    fn save(&self) {
        let _ = std::fs::create_dir_all(&self.folder);
        let _ = std::fs::write(self.file(), serde_json::to_vec(&self.kept).unwrap_or_default());
    }
    pub fn known(&self, path: &str) -> Option<(Gives, f64)> {
        let found = self.kept.known.get(path).map(|(voice, extra)| (if *voice { Gives::Voice } else { Gives::Band }, *extra));
        match self.kept.gives.as_str() {
            "band" => Some((Gives::Band, found.map_or(0., |f| f.1))),
            "voice" => Some((Gives::Voice, found.map_or(0., |f| f.1))),
            _ => found,
        }
    }
    /// The plugin with its knobs, once a song can be listened to with it, and a name for both.
    pub fn plugin(&self) -> Option<((String, Option<serde_json::Value>), String)> {
        let remover = self.remover.as_ref().filter(|_| self.on)?;
        let plugin = remover.plugin()?;
        let name = format!("{}|{}|{}", plugin.0, self.turned, self.kept.gives);
        Some((plugin, name))
    }
    pub fn score(&self, key: &str) -> Option<Arc<Score>> {
        self.scores.iter().find(|s| s.0 == key).map(|s| s.1.clone())
    }
    /// What was found out while listening.
    pub fn learn(&mut self, path: &str, gives: Gives, extra: f64) {
        let news = (gives == Gives::Voice, extra);
        // With what the user chose nothing is found out.
        if matches!(self.kept.gives.as_str(), "" | "auto") && self.kept.known.get(path) != Some(&news) {
            self.kept.known.insert(path.into(), news);
            self.save();
        }
    }
    pub fn keep(&mut self, key: String, score: Arc<Score>) {
        self.scores.retain(|s| s.0 != key);
        self.scores.insert(0, (key, score));
        self.scores.truncate(KEPT);
    }

    pub fn apply(&mut self, action: &SingAction, gate: &dyn PluginGate, effects: &Effects) -> Result<String, String> {
        if !gate.is_plugin_enabled(effects::ID) {
            return Err("消音要用「VST3 效果器机架」，请在插件中心启用".into());
        }
        let remover = self.remover.clone().ok_or("先在歌词页选择 K 歌")?;
        let view = remover.rack().view();
        let name = view.slots.first().map(|s| s.name.clone());
        let need = || name.clone().ok_or("先选择一个消音插件".to_string());
        match action {
            SingAction::Voice { on } => {
                if *on {
                    need()?;
                }
                (self.on, self.percent) = (*on, None);
                Ok(if *on { "消音已打开" } else { "消音已关闭" }.into())
            }
            SingAction::Plugin { path } => {
                (self.percent, self.clean) = (None, false);
                self.trouble.clear();
                if path.is_empty() {
                    self.on = false;
                    remover.choose(None).map_err(|e| e.to_string())?;
                    return Ok("不再用插件消音".into());
                }
                // Only what a scan found can be loaded, never any path.
                let all = effects.found().0;
                let plugin = all.iter().find(|p| p.path == *path && p.usable()).ok_or("请先扫描插件，再从列表中选择")?;
                remover.choose(Some(plugin)).map_err(|e| e.to_string())?;
                self.on = true;
                Ok(format!("用「{}」消音", plugin.name))
            }
            SingAction::Gives { what } => {
                if !["auto", "band", "voice"].contains(&what.as_str()) {
                    return Err("只能是 auto、band 或 voice".into());
                }
                self.kept.gives = what.clone();
                self.save();
                Ok("已更改".into())
            }
            SingAction::Editor => {
                need()?;
                self.on = true;
                remover.switch(true);
                remover.rack().apply(Action::Editor(view.slots[0].id.clone(), true)).map_err(|e| e.to_string())
            }
            SingAction::Again => {
                need()?;
                self.scores.clear();
                self.kept.known.remove(&view.slots[0].path);
                self.save();
                self.on = true;
                Ok("重新听这首歌".into())
            }
        }
    }

    /// What it does now or what is wrong, and whether something is.
    fn state(&self, view: &View) -> (String, bool) {
        let Some(slot) = view.slots.first().filter(|_| self.on) else { return Default::default() };
        let name = &slot.name;
        let load = self.remover.as_ref().map_or(0, |r| r.load());
        if let Some(e) = &view.error {
            (e.clone(), true)
        } else if view.loading || !view.kept {
            (format!("正在加载「{name}」…"), false)
        } else if !self.trouble.is_empty() {
            (self.trouble.clone(), true)
        } else if load > 95 {
            (format!("「{name}」太慢，跟不上播放，声音会断断续续"), true)
        } else if let Some(percent) = self.percent {
            (format!("正在用「{name}」分离人声 {percent}%"), false)
        } else if self.clean {
            (if self.local { "音高来自分离出的人声" } else { "音高来自分离出的人声，当前引擎播放时不能消音" }.into(), false)
        } else {
            (String::new(), false)
        }
    }
    /// Something the user should hear about, once.
    pub fn news(&mut self) -> Option<String> {
        let view = self.remover.as_ref()?.rack().view();
        let (text, trouble) = self.state(&view);
        let text = if trouble { text } else { String::new() };
        if self.said == text {
            return None;
        }
        self.said = text.clone();
        Some(text).filter(|t| !t.is_empty())
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> SingVoiceDto {
        if !gate.is_plugin_enabled(effects::ID) {
            return Default::default();
        }
        let base = SingVoiceDto { enabled: true, gives: if self.kept.gives.is_empty() { "auto".into() } else { self.kept.gives.clone() }, ..Default::default() };
        let Some(remover) = &self.remover else { return base };
        let view = remover.rack().view();
        let (state, trouble) = self.state(&view);
        let Some(slot) = view.slots.first() else { return base };
        let found = self.known(&slot.path);
        SingVoiceDto {
            on: self.on,
            path: slot.path.clone(),
            name: slot.name.clone(),
            found: found.map_or("", |f| if f.0 == Gives::Voice { "voice" } else { "band" }).into(),
            playing: self.routed.is_some() && view.active && remover.known().is_some(),
            clean: self.clean,
            percent: self.percent.filter(|_| self.on),
            latency_ms: view.latency as f32 * 1000. / view.rate.max(1) as f32 + found.map_or(0., |f| f.1 as f32 * 1000.),
            load: remover.load(),
            state,
            trouble,
            ..base
        }
    }
    pub fn close(&mut self) {
        if let Some(remover) = self.remover.take() {
            remover.rack().close();
        }
    }
}
