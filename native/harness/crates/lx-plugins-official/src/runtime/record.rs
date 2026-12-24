//! Official plugin `lyrics.recorder`: records the voice and what the computer plays into a file.
use super::Store;
use lx_contract::{PluginGate, RecordAction, RecordDto, RecordSettingsDto, RECORDS, RECORD_SOURCES};
use lx_runtime::{
    convert::Format,
    recognize::{choose_microphone, find_microphones, microphones, Ear},
    record::{Recorder, Settings, What},
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) const ID: &str = "lyrics.recorder";
pub(super) const PREF: &str = "record";

pub(super) struct Recording {
    pub settings: RecordSettingsDto,
    now: Option<Recorder>,
    started: u64,
    error: String,
    last: Option<PathBuf>,
    /// Open so that the user sees how loud it is, and until when.
    test: Option<(Ear, Instant)>,
}
const TEST: Duration = Duration::from_secs(30);

impl Recording {
    pub fn open(db: Option<&Store>) -> Self {
        let mut settings: RecordSettingsDto = db.and_then(|db| db.get(PREF)).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        if check(&mut settings).is_err() {
            settings = Default::default();
        }
        if db.is_some() {
            choose_microphone(&settings.mic);
        }
        Self { settings, now: None, started: 0, error: String::new(), last: None, test: None }
    }
    pub fn on(&self) -> bool {
        self.now.is_some()
    }
    fn folder(&self) -> Result<PathBuf, String> {
        if !self.settings.folder.is_empty() {
            return Ok(self.settings.folder.clone().into());
        }
        lx_runtime::download::folder().map(|f| f.join("录音")).map_err(|e| e.to_string())
    }
    /// What to tell the user, if something has changed.
    pub fn poll(&mut self, gate: &dyn PluginGate) -> Option<String> {
        if let Some((ear, until)) = &self.test {
            let error = ear.error();
            if error.is_some() || *until < Instant::now() {
                self.test = None;
                return error;
            }
        }
        let state = self.now.as_ref()?.state();
        if !gate.is_plugin_enabled(ID) {
            self.now.as_ref()?.stop();
        }
        let began = state.started > 0 && self.started == 0;
        self.started = state.started;
        if !state.done {
            return began.then(|| "开始录音".into());
        }
        self.now = None;
        self.started = 0;
        self.error = state.error;
        if let Some(first) = state.files.first() {
            self.last = Some(first.clone());
        }
        let place = state.files.first().and_then(|f| f.parent()).map(|p| p.display().to_string());
        match (self.error.as_str(), place) {
            ("", None) => None,
            ("", Some(place)) => Some(format!("录音已保存到 {place}{}", state.note)),
            (e, _) => Some(e.into()),
        }
    }
    /// The settings when they have to be saved, and what to tell the user. `output` is the device the player uses.
    pub fn apply(&mut self, action: &RecordAction, gate: &dyn PluginGate, output: &str) -> Result<(Option<String>, Option<String>), String> {
        match action {
            RecordAction::Set { settings } => {
                let mut new: RecordSettingsDto = super::options::merged(&self.settings, settings)?;
                check(&mut new)?;
                let moved = new.mic != self.settings.mic;
                self.settings = new;
                if moved {
                    choose_microphone(&self.settings.mic);
                    find_microphones();
                    // The new one is what the user wants to see now.
                    if let Some((ear, _)) = &mut self.test {
                        *ear = Ear::open();
                    }
                }
                return Ok((serde_json::to_string(&self.settings).ok(), None));
            }
            RecordAction::Devices => find_microphones(),
            RecordAction::Test { on } => self.test = on.then(|| (Ear::open(), Instant::now() + TEST)),
            RecordAction::Reveal => {
                let last = self.last.as_ref().map(|p| if p.is_file() { p.clone() } else { p.with_extension("wav") }).filter(|p| p.is_file());
                let place = match last {
                    Some(file) => file,
                    None => self.folder()?,
                };
                if !place.exists() {
                    return Err("还没有录音".into());
                }
                lx_kernel::show_file(&place)?;
            }
            RecordAction::Stop | RecordAction::Toggle if self.now.is_some() => {
                self.now.iter().for_each(Recorder::stop);
            }
            RecordAction::Stop => {}
            RecordAction::Start | RecordAction::Toggle => {
                if !gate.is_plugin_enabled(ID) {
                    return Err("录音插件已停用，请在插件中心启用".into());
                }
                if self.now.is_some() {
                    return Err("正在录音".into());
                }
                let s = &self.settings;
                let format = Format::named(&s.format).ok_or("不认识这种格式")?;
                // Settings may come from another computer.
                let format = if format.usable() { format } else { Format::Wav };
                let settings = Settings {
                    what: What::named(&s.what).ok_or("不认识这种录音方式")?,
                    format,
                    folder: self.folder()?,
                    voice: f32::from(s.voice) / 100.,
                    music: f32::from(s.music) / 100.,
                    everything: s.source == "computer",
                    ahead: Duration::from_millis(s.ahead.into()),
                    output: output.into(),
                };
                self.error.clear();
                self.started = 0;
                self.test = None;
                self.now = Some(Recorder::start(settings));
            }
        }
        Ok((None, None))
    }
    /// The player ends: the file has to be whole before.
    pub fn close(&mut self) {
        if let Some(now) = self.now.take() {
            now.finish();
        }
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> RecordDto {
        let mics = microphones();
        RecordDto {
            enabled: gate.is_plugin_enabled(ID),
            on: self.now.is_some(),
            started: self.started,
            error: self.error.clone(),
            last: self.last.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            folder: self.folder().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            settings: self.settings.clone(),
            mics: mics.all,
            usual_mic: mics.usual,
            testing: self.test.is_some(),
        }
    }
}

fn check(s: &mut RecordSettingsDto) -> Result<(), String> {
    if !RECORDS.iter().any(|r| r.0 == s.what) {
        return Err("录音内容只能是 both、voice、music 或 split".into());
    }
    if !RECORD_SOURCES.iter().any(|r| r.0 == s.source) {
        return Err("音乐来自哪里只能是 player 或 computer".into());
    }
    if Format::named(&s.format).is_none() {
        return Err("格式只能是 flac、alac、wav、wavpack、mp3 或 aac".into());
    }
    s.mic = s.mic.trim().into();
    s.folder = s.folder.trim().into();
    if !s.folder.is_empty() && !std::path::Path::new(&s.folder).is_absolute() {
        return Err("录音的保存位置必须是完整路径".into());
    }
    s.voice = s.voice.min(300);
    s.music = s.music.min(300);
    s.ahead = s.ahead.min(500);
    Ok(())
}

#[cfg(test)]
struct Off;
#[cfg(test)]
impl PluginGate for Off {
    fn is_plugin_enabled(&self, _: &str) -> bool {
        false
    }
    fn active_in_group(&self, _: &str) -> Option<String> {
        None
    }
    fn lx_scripts(&self) -> Vec<lx_contract::ScriptInfo> {
        vec![]
    }
}
#[test]
fn settings_are_checked_and_merged() {
    let mut r = Recording::open(None);
    let mut set = |v: serde_json::Value| r.apply(&RecordAction::Set { settings: v }, &Off, "");
    assert!(set(serde_json::json!({ "format": "mp3", "voice": 900, "ahead": 60 })).unwrap().0.unwrap().contains("\"voice\":300"));
    for bad in [serde_json::json!({ "what": "x" }), serde_json::json!({ "format": "ogg" }), serde_json::json!({ "folder": "here" }), serde_json::json!({ "tape": 1 })] {
        assert!(set(bad).is_err());
    }
    assert!(r.apply(&RecordAction::Start, &Off, "").is_err());
    assert_eq!((r.settings.format.as_str(), r.settings.ahead), ("mp3", 60));
}
