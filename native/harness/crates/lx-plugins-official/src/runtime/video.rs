//! Official plugin `integration.video-stage`: songs with a video play with their picture.
use lx_contract::{PluginGate, VideoAction, VideoDto};
use lx_runtime::{library::Song, mpv, player::Video as Playing, video};

pub(super) const ID: &str = "integration.video-stage";
pub(super) const PREF: &str = "video_quality";

#[derive(Default)]
pub(super) struct Video {
    on: bool,
    /// Empty for "auto".
    wanted: String,
    playing: Option<Playing>,
    note: Option<String>,
    /// Key of the last song asked about, and whether it has a video.
    asked: (String, bool),
    sent: Option<Option<String>>,
}

impl Video {
    pub fn restore(quality: Option<&str>) -> Self {
        let wanted = quality.filter(|q| video::QUALITIES.contains(q)).unwrap_or_default().to_owned();
        Self { wanted, ..Default::default() }
    }
    pub fn apply(&mut self, action: &VideoAction, gate: &dyn PluginGate) -> Result<Option<&str>, String> {
        if !gate.is_plugin_enabled(ID) {
            return Err("视频播放插件已停用，请在插件中心启用".into());
        }
        match action {
            VideoAction::Show { on } => {
                self.on = *on;
                Ok(None)
            }
            VideoAction::Quality { quality } => {
                self.wanted = match quality.as_str() {
                    "auto" => String::new(),
                    q if video::QUALITIES.contains(&q) => q.into(),
                    _ => return Err("没有这个画质".into()),
                };
                Ok(Some(&self.wanted))
            }
        }
    }
    /// What the player has to know, when it changed.
    pub fn poll(&mut self, gate: &dyn PluginGate, song: Option<&Song>) -> Option<Option<String>> {
        let key = song.map(Song::key).unwrap_or_default();
        if key != self.asked.0 {
            self.asked = (key, song.is_some_and(video::available));
        }
        // The window shows pictures with MPV. One that is installed meanwhile begins by itself.
        let want = (self.on && gate.is_plugin_enabled(ID) && (!video::ready() || mpv::installed())).then(|| self.wanted.clone());
        if self.sent.as_ref() == Some(&want) || self.sent.is_none() && want.is_none() {
            return None;
        }
        self.sent = Some(want.clone());
        Some(want)
    }
    pub fn plays(&mut self, playing: Option<Playing>, note: Option<String>) {
        self.playing = playing;
        self.note = note.or(self.note.take());
    }
    /// The picture was asked for, and there is nothing yet that shows it.
    pub fn lacks(&self) -> Option<String> {
        (self.shows() && video::ready() && !mpv::installed()).then(|| {
            if mpv::install::state().running { "MPV 装好后会自动显示画面，先只播放声音".into() } else { mpv::unseen() }
        })
    }
    /// Pages may have the picture.
    pub fn shows(&self) -> bool {
        self.on && self.asked.1
    }
    pub fn wanted(&self) -> &str {
        &self.wanted
    }
    /// Why the song plays without its picture. Told once.
    pub fn trouble(&mut self) -> Option<String> {
        self.note.take()
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> VideoDto {
        let enabled = gate.is_plugin_enabled(ID);
        let mut now = self.playing.clone().unwrap_or_default();
        if let Some((quality, qualities)) = self.playing.is_none().then(|| video::on_page(&self.asked.0)).flatten().filter(|_| self.on) {
            (now.quality, now.qualities) = (quality, qualities);
        }
        VideoDto {
            enabled,
            ready: video::ready(),
            available: enabled && self.asked.1,
            on: enabled && self.on,
            showing: self.playing.is_some(),
            wanted: if self.wanted.is_empty() { "auto".into() } else { self.wanted.clone() },
            quality: now.quality,
            qualities: now.qualities,
            width: now.size.0,
            height: now.size.1,
        }
    }
}
