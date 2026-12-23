//! Between the player and the scripts of the user: what they hear and what they may do.
use lx_contract::{KernelCommand, LyricLineDto, PluginGate, ScriptAction, ScriptDto, Shared, SoundAction};
use lx_runtime::{
    library::Song,
    scripts::{Host, Phase, Script, Wish},
};
use serde_json::{json, Value};
use std::{path::Path, sync::Arc, time::Instant};

/// Playing, lists and lyrics. Nothing here reads or writes files the user did not name, installs
/// anything or changes what other plugins may do.
const ALLOWED: [&str; 28] = [
    "toggle-play", "play-all", "next-track", "prev-track", "seek", "seek-ms", "set-volume", "set-muted", "set-playback-mode", "set-speed", "set-sleep-timer",
    "play-track", "search-online", "open-playlist", "open-chart", "open-songlist", "load-related", "toggle-like", "add-to-play-queue", "add-track-to-playlist",
    "create-playlist", "toggle-lyric-translation", "toggle-lyric-roman", "toggle-desktop-lyrics", "adjust-lyric-offset", "set-eq-preset", "lists", "sound",
];
fn permitted(cmd: &Value) -> Result<KernelCommand, String> {
    let name = cmd["cmd"].as_str().unwrap_or_default();
    let op = cmd["action"]["op"].as_str().unwrap_or_default();
    if !ALLOWED.contains(&name) || name == "lists" && !["add", "play", "queue"].contains(&op) {
        return Err(format!("插件不能执行「{name}{}{op}」", if op.is_empty() { "" } else { " " }));
    }
    let cmd = serde_json::from_value(cmd.clone()).map_err(|e| format!("命令无效：{e}"))?;
    if let KernelCommand::Sound { action: SoundAction::RemoveCurve { .. } | SoundAction::RemoveRoom { .. } } = &cmd {
        return Err("插件不能删除音效预设".into());
    }
    Ok(cmd)
}

pub(super) struct Now<'a> {
    pub song: Option<&'a Song>,
    pub playing: bool,
    pub volume: u8,
    pub position_ms: u64,
    /// The lines and how much later they are to be shown.
    pub lines: &'a [LyricLineDto],
    pub offset_ms: i32,
}
#[derive(Default)]
struct Told {
    track: Option<String>,
    state: Option<(bool, u8, Instant, u64)>,
    line: Option<Option<usize>>,
}
#[derive(Default)]
pub(super) struct Scripts {
    host: Host,
    told: Told,
    shown: lx_contract::Memo<u64, Shared<ScriptDto>>,
}
fn track(song: &Song) -> Value {
    let info = song.info().unwrap_or(Value::Null);
    json!({
        "id": song.key(), "name": song.name, "singer": song.artist, "album": song.album, "duration": super::parse_duration_sec(&song.length),
        "source": info["source"].as_str().unwrap_or("local"), "cover": info["meta"]["picUrl"].as_str().unwrap_or_default(),
    })
}
impl Scripts {
    /// Tells the scripts what is new and returns what they want.
    pub fn poll(&mut self, gate: &dyn PluginGate, data: Option<&Path>, now: Now) -> Vec<Wish> {
        let list = gate.user_scripts();
        if list.is_empty() && self.host.is_empty() {
            return Vec::new();
        }
        let Some(data) = data else { return Vec::new() };
        let list = list.into_iter().map(|s| Script { id: s.id, name: s.name, version: s.version, path: s.path, domains: s.domains }).collect::<Vec<_>>();
        if self.host.sync(&list, data) {
            self.told = Told::default();
        }
        let key = now.song.map(Song::key).unwrap_or_default();
        if self.told.track.as_ref() != Some(&key) {
            self.host.tell("track", &now.song.map_or(Value::Null, track));
            self.told.line = None;
            self.told.track = Some(key);
        }
        let jumped = self.told.state.is_some_and(|(playing, _, at, position)| {
            let there = position + if playing { at.elapsed().as_millis() as u64 } else { 0 };
            // Faster or slower playing drifts slowly, a jump is at once.
            there.abs_diff(now.position_ms) > 2500
        });
        let same = self.told.state.is_some_and(|s| (s.0, s.1) == (now.playing, now.volume));
        if jumped || !same {
            self.host.tell("state", &json!({ "playing": now.playing, "volume": now.volume, "position": now.position_ms }));
        }
        if jumped || !same || now.playing {
            self.told.state = Some((now.playing, now.volume, Instant::now(), now.position_ms));
        }
        let at = now.position_ms.saturating_add_signed(now.offset_ms.into());
        let line = now.lines.partition_point(|l| l.time_ms <= at).checked_sub(1);
        if self.told.line != Some(line) {
            let data = line.map(|i| &now.lines[i]).map_or(Value::Null, |l| json!({ "text": l.text, "translation": l.translation, "roman": l.roman, "time": l.time_ms }));
            self.host.tell("line", &data);
            self.told.line = Some(line);
        }
        self.host.wishes()
    }
    pub fn permitted(cmd: &Value) -> Result<KernelCommand, String> {
        permitted(cmd)
    }
    pub fn answer(&self, id: &str, key: u64, result: Result<Option<String>, String>) {
        self.host.answer(id, key, result);
    }
    pub fn act(&self, action: &ScriptAction) -> Result<(), String> {
        match action {
            ScriptAction::Act { id, name } => self.host.act(id, name),
        }
    }
    pub fn dto(&self) -> Shared<ScriptDto> {
        self.shown.get(self.host.version(), || {
            let mut all = self.host.status().into_iter().map(|(id, s)| {
                let (state, error) = match s.phase {
                    Phase::Starting => ("starting", String::new()),
                    Phase::Running => ("running", String::new()),
                    Phase::Failed(e) => ("failed", e),
                };
                ScriptDto { id, state: state.into(), error, log: s.log, actions: s.actions }
            }).collect::<Vec<_>>();
            all.sort_by(|a, b| a.id.cmp(&b.id));
            Arc::new(all)
        })
    }
}

#[test]
fn scripts_may_only_play() {
    assert!(matches!(permitted(&json!({ "cmd": "next-track" })), Ok(KernelCommand::NextTrack)));
    assert!(permitted(&json!({ "cmd": "lists", "action": { "op": "play", "list_id": "native:favorites" } })).is_ok());
    for bad in [json!({ "cmd": "save-user-plugin", "relative_path": "a", "content": "" }), json!({ "cmd": "lists", "action": { "op": "export", "list_id": "a", "path": "C:/a" } }), json!({}), json!({ "cmd": "seek-ms" })] {
        assert!(permitted(&bad).is_err(), "{bad}");
    }
    for name in ALLOWED {
        // Every name is one the player knows: only what it needs is missing.
        if let Err(e) = permitted(&json!({ "cmd": name, "action": { "op": "play" } })) {
            assert!(!e.contains("unknown variant `") || e.contains("`play`"), "{name}: {e}");
        }
    }
}
