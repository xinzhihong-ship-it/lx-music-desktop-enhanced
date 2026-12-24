//! Official plugins `dsp.equalizer`, `dsp.rooms`, `dsp.surround` and `dsp.pitch`.
use super::{PlayerCmd, Store};
use lx_contract::{CurveDto, EqualizerDto, PitchDto, PluginGate, RoomDto, RoomsDto, SoundAction, SoundDto, SurroundDto};
use lx_runtime::sound::{Config, BANDS, PRESETS, REACH, ROOMS};
use serde::{Deserialize, Serialize};
use std::{
    sync::{mpsc::Sender, Arc},
    time::{Duration, Instant},
};

pub(super) const EQ: &str = "dsp.equalizer";
const ROOM: &str = "dsp.rooms";
const SURROUND: &str = "dsp.surround";
const PITCH: &str = "dsp.pitch";
pub(super) const PREF: &str = "sound";
/// As many own entries as in the original.
const OWN: usize = 31;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    bands: [i8; 10],
    room: String,
    dry: u16,
    wet: u16,
    surround: bool,
    distance: u8,
    turn: u8,
    pitch: u16,
    keep: bool,
    curves: Vec<(String, [i8; 10])>,
    /// Name, recording, loudness of the song and of the room.
    rooms: Vec<(String, String, u16, u16)>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            bands: [0; 10],
            room: String::new(),
            dry: 100,
            wet: 0,
            surround: false,
            distance: 5,
            turn: 18,
            pitch: 100,
            keep: true,
            curves: vec![],
            rooms: vec![],
        }
    }
}

pub(super) struct Sound {
    settings: Settings,
    curves: Arc<Vec<CurveDto>>,
    rooms: Arc<Vec<RoomDto>>,
    sent: Option<Config>,
    /// Settings not yet written. Moving a slider changes them many times a second.
    dirty: Option<Instant>,
}

impl Sound {
    pub fn open(db: Option<&Store>) -> Self {
        let mut settings: Settings = db.and_then(|db| db.get(PREF)).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_else(|| {
            // The three band equalizer of earlier versions had five presets.
            let old = db.and_then(|db| db.get("eq_preset")).unwrap_or_default();
            let id = match old.as_str() {
                "1" => "subwoofer",
                "2" => "vocal",
                "3" => "electronic",
                "4" => "soft",
                _ => "flat",
            };
            Settings { bands: PRESETS.iter().find(|p| p.id == id).unwrap().bands.map(|v| v as i8), ..Default::default() }
        });
        settings.bands = settings.bands.map(limit);
        let mut sound = Self { settings, curves: Default::default(), rooms: Default::default(), sent: None, dirty: None };
        sound.list();
        if !sound.rooms.iter().any(|r| r.id == sound.settings.room) {
            sound.settings.room.clear();
        }
        sound
    }

    fn list(&mut self) {
        let own = self.settings.curves.iter().map(|(name, bands)| CurveDto { id: format!("own:{name}"), name: name.clone(), bands: *bands, own: true });
        let built_in = PRESETS.iter().map(|p| CurveDto { id: p.id.into(), name: p.name.into(), bands: p.bands.map(|v| v as i8), own: false });
        self.curves = Arc::new(built_in.chain(own).collect());
        let own = self.settings.rooms.iter().map(|(name, room, dry, wet)| RoomDto { id: format!("own:{name}"), name: name.clone(), room: room.clone(), dry: *dry, wet: *wet, own: true });
        let built_in = ROOMS.iter().map(|r| RoomDto { id: r.id.into(), name: r.name.into(), room: r.id.into(), dry: r.dry, wet: r.wet, own: false });
        self.rooms = Arc::new(built_in.chain(own).collect());
    }

    fn config(&self, gate: &dyn PluginGate, speed: u16) -> Config {
        let s = &self.settings;
        let mut config = Config::default();
        if gate.is_plugin_enabled(EQ) {
            config.bands = s.bands.map(f32::from);
        }
        if gate.is_plugin_enabled(ROOM) {
            let room = self.rooms.iter().find(|r| r.id == s.room).and_then(|r| ROOMS.iter().position(|known| known.id == r.room));
            config.room = room.map(|i| (i, s.dry as f32 / 100., s.wet as f32 / 100.));
        }
        if s.surround && gate.is_plugin_enabled(SURROUND) {
            config.circle = Some((s.distance as f32 / 10., s.turn as f32));
        }
        config.keep = false;
        if gate.is_plugin_enabled(PITCH) {
            config.pitch = s.pitch as f32 / 100.;
            config.keep = s.keep;
            if s.keep {
                config.pitch *= 100. / speed as f32;
            }
        }
        config
    }

    /// How much higher the song sounds than it was recorded, 1 for not at all.
    pub fn heard(&self, gate: &dyn PluginGate, speed: u16) -> f32 {
        self.config(gate, speed).pitch * speed as f32 / 100.
    }

    pub fn poll(&mut self, gate: &dyn PluginGate, speed: u16, player: &Sender<PlayerCmd>) {
        let config = self.config(gate, speed);
        if self.sent.as_ref() != Some(&config) {
            let _ = player.send(PlayerCmd::Sound(config.clone()));
            self.sent = Some(config);
        }
    }
    /// Returns the settings when it is time to write them.
    pub fn due(&mut self) -> Option<String> {
        self.dirty.filter(|since| since.elapsed() > Duration::from_millis(600))?;
        self.unsaved()
    }
    pub fn unsaved(&mut self) -> Option<String> {
        self.dirty.take()?;
        serde_json::to_string(&self.settings).ok()
    }

    /// A setting under the name it has in the file of its plugin.
    pub fn value(&self, plugin: &str, key: &str) -> Option<serde_json::Value> {
        let s = &self.settings;
        Some(match (plugin, key) {
            (EQ, _) => s.bands.to_vec().into(),
            (ROOM, "room") => s.room.clone().into(),
            (ROOM, "dry") => s.dry.into(),
            (ROOM, _) => s.wet.into(),
            (SURROUND, "on") => s.surround.into(),
            (SURROUND, "distance") => s.distance.into(),
            (SURROUND, _) => s.turn.into(),
            (PITCH, "percent") => s.pitch.into(),
            (PITCH, _) => s.keep.into(),
            _ => return None,
        })
    }
    /// Position of the curve in use, or one past the last.
    pub fn curve(&self) -> usize {
        self.curves.iter().position(|c| c.bands == self.settings.bands).unwrap_or(self.curves.len())
    }
    pub fn curves(&self) -> Vec<String> {
        self.curves.iter().map(|c| c.name.clone()).collect()
    }
    pub fn curve_id(&self, index: usize) -> Option<String> {
        self.curves.get(index).map(|c| c.id.clone())
    }

    pub fn apply(&mut self, action: &SoundAction, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        use SoundAction::*;
        let (plugin, name) = match action {
            Band { .. } | Bands { .. } | Curve { .. } | SaveCurve { .. } | RemoveCurve { .. } => (EQ, "均衡器"),
            Room { .. } | Levels { .. } | SaveRoom { .. } | RemoveRoom { .. } => (ROOM, "环境混响"),
            Surround { .. } => (SURROUND, "3D 环绕"),
            Pitch { .. } => (PITCH, "升降调"),
            Reset => ("", ""),
        };
        if !plugin.is_empty() && !gate.is_plugin_enabled(plugin) {
            return Err(format!("{name}插件已停用，请在插件中心启用"));
        }
        let s = &mut self.settings;
        let mut news = None;
        match action {
            Band { index, gain } => *s.bands.get_mut(*index).ok_or("均衡器只有 10 个频段")? = limit(*gain),
            Bands { bands } => s.bands = bands.map(limit),
            Curve { id } => {
                let curve = self.curves.iter().find(|c| c.id == *id || c.name == *id).ok_or("没有这个均衡器预设")?;
                s.bands = curve.bands;
                news = Some(format!("均衡器：{}", curve.name));
            }
            SaveCurve { name } => {
                let name = own_name(name, self.curves.iter().filter(|c| !c.own).map(|c| &c.name))?;
                let bands = s.bands;
                match s.curves.iter().position(|c| c.0 == name) {
                    Some(i) => s.curves[i].1 = bands,
                    None if s.curves.len() >= OWN => return Err(format!("最多保存 {OWN} 个预设")),
                    None => s.curves.push((name.clone(), bands)),
                }
                news = Some(format!("已保存均衡器预设「{name}」"));
            }
            RemoveCurve { id } => {
                let before = s.curves.len();
                s.curves.retain(|c| format!("own:{}", c.0) != *id);
                if s.curves.len() == before {
                    return Err("只能删除自己保存的预设".into());
                }
            }
            Room { id } if id.is_empty() => s.room.clear(),
            Room { id } => {
                let room = self.rooms.iter().find(|r| r.id == *id || r.name == *id).ok_or("没有这个混响环境")?;
                (s.room, s.dry, s.wet) = (room.id.clone(), room.dry, room.wet);
                news = Some(format!("环境混响：{}", room.name));
            }
            Levels { dry, wet } => {
                if s.room.is_empty() {
                    return Err("请先选择一个混响环境".into());
                }
                s.dry = dry.unwrap_or(s.dry).min(500);
                s.wet = wet.unwrap_or(s.wet).min(500);
            }
            SaveRoom { name } => {
                let name = own_name(name, self.rooms.iter().filter(|r| !r.own).map(|r| &r.name))?;
                let room = self.rooms.iter().find(|r| r.id == s.room).ok_or("请先选择一个混响环境")?.room.clone();
                let entry = (name.clone(), room, s.dry, s.wet);
                match s.rooms.iter().position(|r| r.0 == name) {
                    Some(i) => s.rooms[i] = entry,
                    None if s.rooms.len() >= OWN => return Err(format!("最多保存 {OWN} 个预设")),
                    None => s.rooms.push(entry),
                }
                s.room = format!("own:{name}");
                news = Some(format!("已保存混响预设「{name}」"));
            }
            RemoveRoom { id } => {
                let before = s.rooms.len();
                s.rooms.retain(|r| format!("own:{}", r.0) != *id);
                if s.rooms.len() == before {
                    return Err("只能删除自己保存的预设".into());
                }
                if s.room == *id {
                    s.room.clear();
                }
            }
            Surround { on, distance, turn } => {
                s.surround = on.unwrap_or(s.surround);
                s.distance = distance.unwrap_or(s.distance).clamp(1, 30);
                s.turn = turn.unwrap_or(s.turn).clamp(1, 36);
            }
            Pitch { percent, keep } => {
                s.pitch = percent.unwrap_or(s.pitch).clamp(50, 150);
                s.keep = keep.unwrap_or(s.keep);
            }
            Reset => {
                let own = (std::mem::take(&mut s.curves), std::mem::take(&mut s.rooms));
                *s = Settings { curves: own.0, rooms: own.1, ..Default::default() };
                news = Some("音效已恢复为原声".into());
            }
        }
        if matches!(action, SaveCurve { .. } | RemoveCurve { .. } | SaveRoom { .. } | RemoveRoom { .. }) {
            self.list();
        }
        let since = self.dirty.get_or_insert_with(Instant::now);
        if !matches!(action, Band { .. } | Levels { .. } | Surround { on: None, .. } | Pitch { keep: None, .. }) {
            *since = since.checked_sub(Duration::from_secs(1)).unwrap_or(*since);
        }
        Ok(news)
    }

    pub fn dto(&self, gate: &dyn PluginGate) -> SoundDto {
        let s = &self.settings;
        let engine = match gate.active_in_group("audio-engine").as_deref() {
            Some("audio.rust-native") => "all",
            Some("audio.mpv-adapter") => "equalizer",
            _ => "none",
        };
        let chosen = self.rooms.iter().find(|r| r.id == s.room);
        SoundDto {
            engine: engine.into(),
            equalizer: EqualizerDto {
                enabled: gate.is_plugin_enabled(EQ),
                hz: BANDS.map(|hz| hz as u16),
                bands: s.bands,
                curve: self.curves.get(self.curve()).map(|c| c.id.clone()).unwrap_or_default(),
                curves: self.curves.clone(),
            },
            rooms: RoomsDto {
                enabled: gate.is_plugin_enabled(ROOM),
                active: s.room.clone(),
                dry: s.dry,
                wet: s.wet,
                changed: chosen.is_some_and(|r| (r.dry, r.wet) != (s.dry, s.wet)),
                list: self.rooms.clone(),
            },
            surround: SurroundDto { enabled: gate.is_plugin_enabled(SURROUND), on: s.surround, distance: s.distance, turn: s.turn },
            pitch: PitchDto { enabled: gate.is_plugin_enabled(PITCH), percent: s.pitch, keep: s.keep },
        }
    }
}

fn limit(gain: i8) -> i8 {
    gain.clamp(-REACH as i8, REACH as i8)
}
fn own_name<'a>(name: &str, mut taken: impl Iterator<Item = &'a String>) -> Result<String, String> {
    let name: String = name.trim().chars().take(20).collect();
    if name.is_empty() {
        return Err("请填写预设名称".into());
    }
    if taken.any(|t| *t == name) {
        return Err(format!("「{name}」是内置预设，请换一个名称"));
    }
    Ok(name)
}
