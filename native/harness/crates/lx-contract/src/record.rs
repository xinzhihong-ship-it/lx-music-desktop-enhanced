//! Recording the voice and what the computer plays, shared by every shell.
use serde::{Deserialize, Serialize};

/// What a recording can hold: the microphone, the player, or both.
pub const RECORDS: [(&str, &str); 4] = [("both", "两者都录"), ("voice", "只录麦克风"), ("music", "只录播放器"), ("split", "分成两个文件")];

/// Whose sound counts as that of the player.
pub const RECORD_SOURCES: [(&str, &str); 2] = [("player", "只有播放器"), ("computer", "电脑的全部声音")];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordSettingsDto {
    /// The microphone for recordings, for the pitch of the voice and for finding songs. Empty for that of the system.
    pub mic: String,
    /// One of `RECORDS`.
    pub what: String,
    /// One of `RECORD_SOURCES`.
    pub source: String,
    /// The id of a format of `transfers.formats`.
    pub format: String,
    /// Empty for the folder `录音` in that of the downloads.
    pub folder: String,
    /// Per cent.
    pub voice: u16,
    pub music: u16,
    /// Milliseconds the voice goes into the file earlier than it was heard.
    pub ahead: u16,
}
impl Default for RecordSettingsDto {
    fn default() -> Self {
        Self { mic: String::new(), what: "both".into(), source: "player".into(), format: "flac".into(), folder: String::new(), voice: 100, music: 100, ahead: 0 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordDto {
    /// The plugin is on.
    pub enabled: bool,
    pub on: bool,
    /// Milliseconds since 1970. 0 while the devices open, which may wait for a question of the system.
    pub started: u64,
    pub error: String,
    /// The last recording.
    pub last: String,
    /// The folder in use.
    pub folder: String,
    pub settings: RecordSettingsDto,
    /// The microphones of the computer the player runs on, and which one its system uses.
    pub mics: Vec<String>,
    pub usual_mic: String,
    /// The microphone is open for the user to see how loud it is.
    pub testing: bool,
}
impl RecordDto {
    /// The microphones to choose from: what to set and what to show. `say` puts a text into the language of the interface.
    pub fn microphones(&self, say: &dyn Fn(&str) -> String) -> Vec<(String, String)> {
        let now = &self.settings.mic;
        let usual = if self.usual_mic.is_empty() { say("跟随系统") } else { say(&format!("跟随系统（{}）", self.usual_mic)) };
        let gone = (!now.is_empty() && !self.mics.contains(now)).then(|| (now.clone(), say(&format!("{now}（没有连接）"))));
        [(String::new(), usual)].into_iter().chain(self.mics.iter().map(|m| (m.clone(), m.clone()))).chain(gone).collect()
    }
    /// The one in use, by its name.
    pub fn microphone(&self) -> &str {
        let own = &self.settings.mic;
        if !own.is_empty() && (self.mics.is_empty() || self.mics.contains(own)) { own } else { &self.usual_mic }
    }
    /// What is recorded, in the words of the menus.
    pub fn what(&self) -> &'static str {
        RECORDS.iter().find(|r| r.0 == self.settings.what).map_or("", |r| r.1)
    }
    /// Whole seconds so far, `None` while nothing is recorded.
    pub fn seconds(&self) -> Option<u64> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        self.on.then(|| if self.started == 0 { 0 } else { now.saturating_sub(self.started) / 1000 })
    }
    /// What to say beside the button once a recording has ended. `say` puts a text into the language of the interface.
    pub fn news(&self, was: &Self, say: &dyn Fn(&str) -> String) -> Option<String> {
        let ended = was.on && !self.on;
        let name = std::path::Path::new(&self.last).file_name().map(|n| n.to_string_lossy().into_owned());
        match (self.error.as_str(), name) {
            _ if !ended => None,
            ("", name) => name.filter(|_| self.last != was.last).map(|n| format!("{} · {n}", say("录音已保存"))),
            (e, _) => Some(say(e)),
        }
    }
    /// `3:21` or `1:02:03`.
    pub fn time(&self) -> Option<String> {
        let s = self.seconds()?;
        Some(if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum RecordAction {
    Start,
    Stop,
    Toggle,
    /// Only the settings to change.
    Set { settings: serde_json::Value },
    /// Opens the microphone for half a minute, to see that it hears something.
    Test { on: bool },
    /// Looks which microphones there are now.
    Devices,
    /// Shows the last recording in the file manager of the computer the player runs on.
    Reveal,
}

#[test]
fn the_time_is_short() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let at = |ago: u64| RecordDto { on: true, started: now - ago * 1000 - 100, ..Default::default() }.time().unwrap();
    assert_eq!([at(0), at(201), at(3723)], ["0:00", "3:21", "1:02:03"]);
    assert_eq!(RecordDto { on: true, ..Default::default() }.time().unwrap(), "0:00");
    assert_eq!(RecordDto::default().time(), None);
}
