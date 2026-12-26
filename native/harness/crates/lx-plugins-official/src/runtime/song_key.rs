//! Official plugin `audio.song-key`: the key of the playing song, and Auto-Tune set to it.
use super::Store;
use lx_contract::{camelot, key_name, KeySegmentDto, PluginGate, SongKeyAction, SongKeyDto};
use lx_runtime::{
    key::{self, Keys, Origin, Segment},
    library::Song,
};
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver},
        Arc,
    },
    time::{Duration, Instant},
};

const ID: &str = "audio.song-key";
pub(super) const PREF: &str = "song_key";
/// Songs that are only skipped through are not listened to.
const PATIENCE: Duration = Duration::from_millis(1200);

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    hand_over: bool,
    retune: u8,
    /// One key for all of a song.
    whole: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self { hand_over: false, retune: 20, whole: false }
    }
}
/// Ends the listening when it is dropped.
struct Task(Receiver<Result<Option<Keys>, String>>, Arc<AtomicBool>);
impl Drop for Task {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
    }
}
pub(super) struct SongKey {
    settings: Settings,
    song: Option<Song>,
    since: Instant,
    keys: Option<Keys>,
    task: Option<Task>,
    error: String,
    open: bool,
    selected: usize,
    port: String,
    told: Option<(u8, bool)>,
    /// How far speed and pitch move the song.
    shift: i32,
    position: u64,
}
/// What plays right now.
pub(super) struct Now<'a> {
    pub song: Option<&'a Song>,
    /// The file, once all of it is here.
    pub file: Option<&'a Path>,
    pub playing: bool,
    pub position_ms: u64,
    /// 1 for the pitch of the recording.
    pub pitch: f32,
}

impl SongKey {
    pub fn open(db: Option<&Store>) -> Self {
        Self {
            settings: db.and_then(|db| db.get(PREF)).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default(),
            song: None,
            since: Instant::now(),
            keys: None,
            task: None,
            error: String::new(),
            open: false,
            selected: 0,
            port: String::new(),
            told: None,
            shift: 0,
            position: 0,
        }
    }
    pub fn close(&mut self) {
        self.open = false;
    }
    pub fn poll(&mut self, gate: &dyn PluginGate, now: Now) {
        if !gate.is_plugin_enabled(ID) {
            if self.song.is_some() {
                *self = Self { settings: self.settings.clone(), ..Self::open(None) };
            }
            return;
        }
        if self.song.as_ref().map(Song::key) != now.song.map(Song::key) {
            self.song = now.song.cloned();
            self.since = Instant::now();
            (self.keys, self.task, self.selected) = (now.song.and_then(key::known), None, 0);
            self.error.clear();
        }
        self.position = now.position_ms;
        self.shift = if now.pitch > 0. { (12. * now.pitch.log2()).round() as i32 } else { 0 };
        if let Some(answer) = self.task.as_ref().and_then(|t| t.0.try_recv().ok()) {
            self.task = None;
            match (answer, &self.song) {
                (Ok(Some(keys)), Some(song)) => {
                    let keys = match self.keys.take() {
                        // What the user chose stays.
                        Some(old) if old.origin == Origin::User && !old.segments.is_empty() => Keys { whole: keys.whole, found: keys.segments, ..old },
                        Some(old) => Keys { own: old.own, united: old.united, auto: old.auto, ..keys },
                        None => keys,
                    };
                    let _ = key::keep(song, &keys);
                    self.keys = Some(keys);
                }
                (Err(e), _) => self.error = e,
                _ => self.error = "这首歌听不出调性".into(),
            }
        }
        let missing = |k: &Keys| k.auto && k.is_own() && self.song.as_ref().is_some_and(|s| k.automatic(s).segments.is_empty());
        // Nobody listens to a song whose key the user set.
        let wanted = !self.by_hand() && self.keys.as_ref().is_none_or(|k| k.segments.is_empty() || missing(k) || k.origin != Origin::Library && k.own.is_none() && k.whole.is_none());
        if wanted && self.task.is_none() && self.error.is_empty() && now.playing && self.since.elapsed() >= PATIENCE {
            if let Some(file) = now.file {
                self.listen(file);
            }
        }
        if self.settings.hand_over {
            self.tell();
        }
    }
    fn listen(&mut self, file: &Path) {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (file, stopped) = (file.to_path_buf(), stop.clone());
        std::thread::spawn(move || {
            lx_runtime::quiet_thread();
            let answer = key::of_file(&file, || stopped.load(Ordering::Relaxed)).map_err(|e| format!("无法分析这首歌：{e}"));
            let _ = tx.send(answer);
            lx_runtime::pulse::wake();
        });
        self.task = Some(Task(rx, stop));
    }
    /// One key counts for all of the song.
    pub fn setting(&self, key: &str) -> Option<serde_json::Value> {
        serde_json::to_value(&self.settings).ok()?.get(key).cloned()
    }
    /// The user set the key of this song, and wants it.
    fn by_hand(&self) -> bool {
        self.keys.as_ref().is_some_and(|k| k.is_own() && !k.auto)
    }
    /// What counts: the own choice, unless the user prefers what was found.
    fn used(&self) -> Option<Keys> {
        let keys = self.keys.as_ref()?;
        Some(match &self.song {
            Some(song) if keys.auto && keys.is_own() => keys.automatic(song),
            _ if keys.is_own() => keys.by_hand(),
            _ => keys.clone(),
        })
    }
    fn whole(&self) -> bool {
        match &self.keys {
            Some(k) => k.united.unwrap_or(self.settings.whole && !(k.origin == Origin::User && k.segments.len() > 1)),
            None => self.settings.whole,
        }
    }
    /// The segments that count, only one if it is for all of the song.
    fn parts(&self) -> Vec<Segment> {
        let Some(keys) = self.used() else { return vec![] };
        if self.whole() || keys.segments.is_empty() { keys.one().into_iter().collect() } else { keys.segments }
    }
    fn tell(&mut self) {
        let parts = self.parts();
        let second = self.position as f64 / 1000.;
        let Some(s) = parts.iter().rfind(|s| s.at <= second).or(parts.first()) else { return };
        let heard = ((s.note as i32 + self.shift).rem_euclid(12) as u8, s.minor);
        if self.told.replace(heard) != Some(heard) {
            std::thread::spawn(move || key::hand_over(heard.0, heard.1).map_err(|e| e.to_string()));
        }
    }

    fn select_now(&mut self) {
        let second = self.position as f64 / 1000.;
        self.selected = self.parts().iter().rposition(|s| s.at <= second).unwrap_or(0);
    }

    /// Changes the own keys of the song.
    fn edit(&mut self, change: impl FnOnce(&mut Vec<Segment>, &mut usize) -> Result<(), String>) -> Result<(), String> {
        let song = self.song.as_ref().ok_or("还没有播放歌曲")?;
        if self.whole() {
            return Err("现在整首歌用同一个调，请先切换到分段设置".into());
        }
        let mut segments = self.parts();
        if segments.is_empty() {
            segments.push(Segment { at: 0., note: 0, minor: false, sure: 1. });
        }
        let mut selected = self.selected.min(segments.len() - 1);
        change(&mut segments, &mut selected)?;
        let chosen = segments.get(selected).map(|s| s.at.round());
        segments.iter_mut().for_each(|s| s.sure = 1.);
        let before = self.keys.clone().unwrap_or(Keys::new(Origin::User, vec![]));
        let found = if before.origin == Origin::Analysis { before.segments.clone() } else { before.found.clone() };
        let keys = Keys { origin: Origin::User, segments: key::tidy(segments), united: Some(false), found, auto: false, ..before };
        key::keep(song, &keys).map_err(|e| e.to_string())?;
        self.selected = keys.segments.iter().position(|s| Some(s.at) == chosen).unwrap_or(0);
        self.keys = Some(keys);
        self.task = None;
        self.error.clear();
        Ok(())
    }
    /// Returns the settings when they have to be saved.
    pub fn apply(&mut self, action: &SongKeyAction, gate: &dyn PluginGate, length_ms: u64) -> Result<Option<String>, String> {
        if !gate.is_plugin_enabled(ID) {
            return Err("歌曲调性插件已停用，请在插件中心启用".into());
        }
        let position = self.position;
        match action {
            SongKeyAction::Open => {
                self.song.as_ref().ok_or("还没有播放歌曲")?;
                self.open = true;
                self.port = key::midi_port().unwrap_or_default();
                self.select_now();
            }
            SongKeyAction::Close => self.open = false,
            SongKeyAction::Look => {
                self.song.as_ref().ok_or("还没有播放歌曲")?;
                self.port = key::midi_port().unwrap_or_default();
                self.select_now();
            }
            SongKeyAction::Whole { on } => {
                self.settings.whole = *on;
                if let (Some(keys), Some(song)) = (self.keys.as_mut().filter(|k| k.is_own()), &self.song) {
                    keys.united = Some(*on);
                    key::keep(song, keys).map_err(|e| e.to_string())?;
                }
                self.select_now();
                return Ok(serde_json::to_string(&self.settings).ok());
            }
            SongKeyAction::Use { own } => {
                let song = self.song.as_ref().ok_or("还没有播放歌曲")?;
                let (whole, parts) = (self.whole(), self.parts());
                match self.keys.as_mut() {
                    Some(keys) if keys.is_own() => keys.auto = !own,
                    // What was found is where the own choice begins.
                    Some(keys) if *own && !parts.is_empty() => {
                        let mine = parts.into_iter().map(|s| Segment { sure: 1., ..s });
                        if whole {
                            keys.own = mine.into_iter().next();
                        } else {
                            if keys.origin == Origin::Analysis {
                                keys.found = std::mem::take(&mut keys.segments);
                            }
                            (keys.origin, keys.segments) = (Origin::User, mine.collect());
                        }
                        (keys.united, keys.auto) = (Some(whole), false);
                    }
                    _ if *own => return Err("还没有识别出调性，直接点一个音名就是手动设置".into()),
                    _ => return Ok(None),
                }
                if let Some(keys) = &self.keys {
                    key::keep(song, keys).map_err(|e| e.to_string())?;
                }
                if *own {
                    self.task = None;
                }
                self.error.clear();
                self.select_now();
            }
            SongKeyAction::Select { index } => {
                if *index >= self.parts().len() {
                    return Err("没有这一段".into());
                }
                self.selected = *index;
            }
            SongKeyAction::Note { note, minor } => {
                if *note > 11 {
                    return Err("音名只能是 0（C）到 11（B）".into());
                }
                if self.whole() {
                    let song = self.song.as_ref().ok_or("还没有播放歌曲")?;
                    let before = self.keys.clone().unwrap_or(Keys::new(Origin::Analysis, vec![]));
                    let keys = Keys { own: Some(Segment { at: 0., note: *note, minor: *minor, sure: 1. }), united: Some(true), auto: false, ..before };
                    key::keep(song, &keys).map_err(|e| e.to_string())?;
                    self.keys = Some(keys);
                    return Ok(None);
                }
                self.edit(|all, i| {
                    (all[*i].note, all[*i].minor) = (*note, *minor);
                    Ok(())
                })?;
            }
            SongKeyAction::Split { at_ms } => {
                let at = (at_ms.unwrap_or(position) as f64 / 1000.).round();
                if length_ms > 0 && at * 1000. >= length_ms as f64 {
                    return Err("超出歌曲长度".into());
                }
                self.edit(|all, i| {
                    if let Some(old) = all.iter().position(|s| s.at.round() == at) {
                        *i = old;
                        return Err("这里已经是一段的开头".into());
                    }
                    let before = all.iter().rposition(|s| s.at < at).unwrap_or(0);
                    all.insert(before + 1, Segment { at, ..all[before] });
                    *i = before + 1;
                    Ok(())
                })?;
            }
            SongKeyAction::Move { at_ms } => self.edit(|all, i| {
                let at = (*at_ms as f64 / 1000.).round();
                if *i == 0 {
                    return Err("第一段总是从头开始".into());
                }
                if all.iter().enumerate().any(|(n, s)| n != *i && s.at.round() == at) || length_ms > 0 && at * 1000. >= length_ms as f64 {
                    return Err("这个时间不能作为一段的开头".into());
                }
                all[*i].at = at;
                Ok(())
            })?,
            SongKeyAction::Remove { index } => self.edit(|all, i| {
                if all.len() < 2 || *index >= all.len() {
                    return Err("至少要有一段".into());
                }
                all.remove(*index);
                *i = i.saturating_sub(usize::from(*index <= *i)).min(all.len() - 1);
                Ok(())
            })?,
            // The own choice stays, to go back to.
            SongKeyAction::Listen if self.keys.as_ref().is_some_and(Keys::is_own) => {
                let song = self.song.as_ref().ok_or("还没有播放歌曲")?;
                if let Some(keys) = &mut self.keys {
                    (keys.auto, keys.found, keys.whole) = (true, vec![], None);
                    if keys.origin == Origin::Analysis {
                        keys.segments.clear();
                    }
                    key::keep(song, keys).map_err(|e| e.to_string())?;
                }
                (self.task, self.selected) = (None, 0);
                self.error.clear();
            }
            SongKeyAction::Listen | SongKeyAction::Restore => {
                let song = self.song.as_ref().ok_or("还没有播放歌曲")?;
                let before = self.keys.take();
                key::forget(song).map_err(|e| e.to_string())?;
                if matches!(action, SongKeyAction::Restore) {
                    let heard = before.map(|k| Keys { united: None, ..k.automatic(song) }).filter(|k| !k.segments.is_empty());
                    if let Some(keys) = &heard {
                        key::keep(song, keys).map_err(|e| e.to_string())?;
                    }
                    self.keys = heard.or_else(|| key::known(song));
                }
                (self.task, self.selected) = (None, 0);
                self.error.clear();
            }
            SongKeyAction::Set { hand_over, retune } => {
                if let Some(on) = hand_over {
                    self.settings.hand_over = *on;
                    self.told = None;
                }
                if let Some(speed) = retune {
                    self.settings.retune = (*speed).min(100);
                }
                if self.settings.hand_over && (retune.is_some() || *hand_over == Some(true)) {
                    self.port = key::midi_port().unwrap_or_default();
                    if !self.port.is_empty() {
                        let _ = key::retune(self.settings.retune);
                    }
                }
                return Ok(serde_json::to_string(&self.settings).ok());
            }
        }
        Ok(None)
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> SongKeyDto {
        if !gate.is_plugin_enabled(ID) {
            return SongKeyDto::default();
        }
        let segment = |s: &Segment| {
            let heard = (s.note as i32 + self.shift).rem_euclid(12) as u8;
            KeySegmentDto { at_ms: (s.at * 1000.) as u64, note: s.note, minor: s.minor, name: key_name(heard, s.minor), camelot: camelot(heard, s.minor), sure: (s.sure * 100.).round() as u8 }
        };
        let whole = self.whole();
        let used = self.used();
        SongKeyDto {
            enabled: true,
            open: self.open && self.song.is_some(),
            busy: self.task.is_some(),
            error: self.error.clone(),
            own: self.keys.as_ref().is_some_and(Keys::is_own),
            auto: self.keys.as_ref().is_some_and(|k| k.auto),
            origin: used.as_ref().map_or("", |k| match k.origin {
                Origin::User => "user",
                _ if whole && k.whole.is_some() => "analysis",
                Origin::Library => "library",
                Origin::Analysis => "analysis",
            }).into(),
            whole,
            segments: self.parts().iter().map(segment).collect(),
            selected: if whole { 0 } else { self.selected },
            shift: self.shift,
            hand_over: self.settings.hand_over,
            retune: self.settings.retune,
            retune_to: self.port.clone(),
        }
    }
}
