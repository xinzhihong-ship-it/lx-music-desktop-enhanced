//! Between the player and the scripts of the user: what they hear and what they may do.
use lx_contract::{BlockDto, ChangeDto, EntryDto, PageDto, PlayerDto, StyleDto, UiAction, UiDto, KernelCommand, LyricLineDto, OfferDto, PluginGate, ScriptAction, ScriptDto, Shared};
use lx_runtime::{
    bus,
    library::Song,
    scripts::{Host, Order, Phase, Script, Wish},
};
use serde_json::{json, Value};
use std::{path::Path, sync::Arc, time::Instant};

/// Orders of plugins on their way through the kernel, by number.
#[derive(Default)]
pub(super) struct Turns(std::collections::HashMap<u64, Order>, u64);
impl Turns {
    pub fn take(&mut self) -> Vec<(u64, KernelCommand)> {
        let mut out = Vec::new();
        for order in lx_runtime::scripts::orders() {
            match serde_json::from_value(order.cmd.clone()) {
                Ok(cmd) => {
                    self.1 += 1;
                    self.0.insert(self.1, order);
                    out.push((self.1, cmd));
                }
                Err(e) => order.answer(Err(format!("命令无效：{e}"))),
            }
        }
        out
    }
    pub fn finish(&mut self, turn: u64, result: Result<Option<String>, String>) {
        if let Some(order) = self.0.remove(&turn) {
            order.answer(result);
        }
    }
    pub fn take_over(&self, cmd: &KernelCommand, turn: u64) -> bool {
        if !bus::any_command() {
            return false;
        }
        let origin = self.0.get(&turn).map(|o| o.origin.clone()).unwrap_or_default();
        serde_json::to_value(cmd).is_ok_and(|cmd| bus::command(&cmd, origin))
    }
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
    shown: lx_contract::Memo<(u64, u64), Shared<ScriptDto>>,
    ui: lx_contract::Memo<u64, UiDto>,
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
        let list = list.into_iter().map(|s| Script { id: s.id, name: s.name, version: s.version, path: s.path, domains: s.domains, commands: s.commands, programs: s.programs, seal: s.seal, home: s.home }).collect::<Vec<_>>();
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
    pub fn pass_on(&self, name: &str, data: &Value) {
        self.host.pass_on(name, data);
    }
    pub fn act(&self, action: &ScriptAction) -> Result<(), String> {
        match action {
            ScriptAction::Act { id, name } => self.host.act(id, name),
        }
    }
    /// `song` finds a song of the shown list, `list` a playlist.
    pub fn ui_act(&self, action: &UiAction, song: impl Fn(&str) -> Option<Song>, list: Value) -> Result<(), String> {
        match action {
            UiAction::Look { page, args } => {
                bus::ui::look(page, args);
                Ok(())
            }
            UiAction::Press { run, value, tracks, .. } => {
                let songs: Vec<Value> = tracks.iter().take(1000).filter_map(|id| song(id)).map(|s| bus::song_out(&s)).collect();
                bus::ui::press(run, json!({ "value": value, "songs": songs, "list": list }))
            }
            UiAction::Songs { .. } => Ok(()),
        }
    }
    pub fn ui(&self) -> UiDto {
        self.ui.get(bus::version(), || {
            let parts = bus::ui::parts();
            let go = bus::ui::goal();
            UiDto {
                entries: Arc::new(parts.iter().flat_map(|p| read(&p.entries, &p.plugin, "界面", |e: &mut EntryDto| {
                    e.plugin.clone_from(&p.plugin);
                    e.at = lx_contract::settings::moved(&e.at);
                })).collect()),
                changes: Arc::new(parts.iter().flat_map(|p| read(&p.changes, &p.plugin, "界面", |c: &mut ChangeDto| {
                    c.plugin.clone_from(&p.plugin);
                    c.what = lx_contract::settings::moved(&c.what);
                })).collect()),
                styles: Arc::new(parts.iter().filter(|p| !p.style.trim().is_empty()).map(|p| StyleDto { plugin: p.plugin.clone(), css: p.style.clone() }).collect()),
                players: Arc::new(parts.iter().filter(|p| p.player["html"].is_string()).map(|p| PlayerDto { plugin: p.plugin.clone(), html: p.player["html"].as_str().unwrap_or_default().into(), height: p.player["height"].as_f64().unwrap_or_default() }).collect()),
                pages: Arc::new(bus::ui::pages().into_iter().map(page).collect()),
                go: go.0,
                go_to: serde_json::from_value(go.1).unwrap_or_default(),
            }
        })
    }
    pub fn dto(&self) -> Shared<ScriptDto> {
        self.shown.get((self.host.version(), bus::version()), || {
            let offers = bus::offers();
            let mut all = self.host.status().into_iter().map(|(id, s)| {
                let (state, error) = match s.phase {
                    Phase::Starting => ("starting", String::new()),
                    Phase::Running => ("running", String::new()),
                    Phase::Failed(e) => ("failed", e),
                };
                let own = offers.iter().filter(|o| o.1 == id).map(|(name, _, when, about)| OfferDto { name: name.clone(), when: when.clone(), about: about.clone() }).collect();
                let does = does(&id, &offers);
                ScriptDto { id, state: state.into(), error, log: s.log, actions: s.actions, offers: own, does }
            }).collect::<Vec<_>>();
            all.sort_by(|a, b| a.id.cmp(&b.id));
            Arc::new(all)
        })
    }
}

/// What a plugin adds and changes, in a few words.
fn does(id: &str, offers: &[(String, String, String, String)]) -> String {
    let parts = bus::ui::parts();
    let count = |of: fn(&bus::ui::Part) -> &Value| parts.iter().filter(|p| p.plugin == id).filter_map(|p| of(p).as_array()).map(Vec::len).sum::<usize>();
    let own = || offers.iter().filter(|o| o.1 == id).map(|o| (o.0.as_str(), o.2.as_str()));
    let platforms = bus::platforms().into_iter().filter(|p| p.plugin == id).map(|p| format!("source={}", p.id)).collect::<Vec<_>>();
    let usual = |name: &str| bus::usual::ALL.iter().any(|u| u.0 == name);
    let contents = own().filter(|(name, when)| usual(name) && *name != "next" && !platforms.iter().any(|p| p == when)).count();
    [
        ("新平台", platforms.len()),
        ("新播放模式", bus::modes().iter().filter(|m| m.id.rsplit_once('/').is_some_and(|x| x.0 == id)).count()),
        ("新页面", own().filter(|(name, _)| name.starts_with("page:")).count()),
        ("新按钮", count(|p| &p.entries)),
        ("改动界面", count(|p| &p.changes)),
        ("接管操作", own().filter(|(name, _)| name.starts_with("command:")).count()),
        ("接管内容", contents),
        ("提供接口", own().filter(|(name, _)| !usual(name) && !["page:", "press:", "command:"].iter().any(|p| name.starts_with(p))).count()),
    ]
    .iter()
    .filter(|(_, n)| *n > 0)
    .map(|(what, n)| format!("{what} {n}"))
    .chain(parts.iter().any(|p| p.plugin == id && !p.style.trim().is_empty()).then(|| "自己的样式".to_owned()))
    .chain(parts.iter().any(|p| p.plugin == id && p.player["html"].is_string()).then(|| "视频播放器".to_owned()))
    .collect::<Vec<_>>()
    .join(" · ")
}

/// What a plugin sent as a list. One that is written wrongly is left out, not all of them.
fn read<T: serde::de::DeserializeOwned>(list: &Value, plugin: &str, what: &str, fill: impl Fn(&mut T)) -> Vec<T> {
    let mut out = Vec::new();
    for v in list.as_array().into_iter().flatten().take(1000) {
        match serde_json::from_value::<T>(v.clone()) {
            Ok(mut t) => {
                fill(&mut t);
                out.push(t);
            }
            Err(e) => bus::complain(plugin, &format!("{what}里有一项写得不对：{e}")),
        }
    }
    out
}
/// The device of whoever looks fetches the videos, so their addresses are checked like those the script asks itself.
fn only_own_films(b: &mut BlockDto, plugin: &str) {
    b.items.iter_mut().for_each(|b| only_own_films(b, plugin));
    if b.kind != "video" { return }
    let check = |url: &mut Value| {
        let text = url.as_str().filter(|t| !t.is_empty())?;
        if let Err(e) = lx_runtime::scripts::may_show(plugin, text) {
            bus::complain(plugin, &format!("视频没有放：{e}"));
            *url = "".into();
            return Some(e);
        }
        lx_runtime::film::relabel::shown(text);
        None
    };
    for item in b.data["items"].as_array_mut().into_iter().flatten() {
        let mut refused = check(&mut item["url"]);
        if let Some(all) = item["sources"].as_array_mut() {
            all.iter_mut().for_each(|s| refused = check(&mut s["url"]).or(refused.take()));
            all.retain(|s| s["url"] != "");
        }
        // Whoever waits for the picture is told as well.
        if let Some(e) = refused { item["refused"] = e.into() }
    }
}
#[test]
fn videos_come_from_named_servers() {
    let mut b = BlockDto { kind: "group".into(), items: vec![BlockDto { kind: "video".into(), data: json!({ "items": [{ "url": "https://elsewhere.example/a.mp4", "sources": [{ "name": "1", "url": "file:///a" }] }, {}] }), ..Default::default() }], ..Default::default() };
    only_own_films(&mut b, "user.nobody");
    assert_eq!(b.items[0].data["items"][0], json!({ "url": "", "sources": [], "refused": "视频地址要以 https:// 开头" }));
    assert!(b.items[0].data["items"][1].get("refused").is_none());
}
fn page(p: bus::ui::Page) -> PageDto {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let plugin = p.id.rsplit_once('/').map_or("", |x| x.0);
    PageDto {
        name: text(&p.data["name"]),
        note: text(&p.data["note"]),
        parent: text(&p.data["parent"]),
        tabs: serde_json::from_value(p.data["tabs"].clone()).unwrap_or_default(),
        blocks: read(&p.data["blocks"], plugin, "页面", |b: &mut BlockDto| only_own_films(b, plugin)),
        // What it showed before is not what the plugin says now, until it has answered again.
        loading: p.loading || p.old,
        error: p.error,
        id: p.id,
        args: p.args,
    }
}

#[test]
fn secrets_never_reach_a_plugin() {
    use lx_contract::{AccountAction, CloudAction, SyncAction};
    use lx_runtime::scripts::{is_secret, may_take};
    for cmd in [
        KernelCommand::Account { action: AccountAction::Cookie { source: "tx".into(), cookie: "a".into() } },
        KernelCommand::Sync { action: SyncAction::Connect { host: "a".into(), code: "b".into(), way: None } },
        KernelCommand::Cloud { action: CloudAction::Configure { url: "a".into(), user: "b".into(), pass: Some("c".into()), path: String::new(), auto: false } },
    ] {
        assert!(is_secret(&serde_json::to_value(&cmd).unwrap()));
    }
    // These two are not even written down.
    assert!(serde_json::to_value(KernelCommand::BrowseWebDav { url: "a".into(), user: "b".into(), pass: "c".into() }).is_err());
    assert!(may_take("account") && may_take("vst3") && !may_take("toggle-plugin"));
}
/// For programs outside. Commands have their own way, which knows what they may do.
pub(super) fn ask(name: &str, args: Value) -> Result<Value, String> {
    if ["command:", "press:", "page:"].iter().any(|own| name.starts_with(own)) {
        return Err("命令请发到 /api/command".into());
    }
    bus::call(name, args)
}
pub(super) fn interfaces() -> Vec<lx_contract::InterfaceDto> {
    let text = |t: &str| t.to_owned();
    let usual = bus::usual::ALL.iter().filter(|u| !["command:命令名", "mcp", "menu", "next"].contains(&u.0));
    let usual = usual.map(|(name, about, takes, gives)| lx_contract::InterfaceDto { name: text(name), about: text(about), takes: text(takes), gives: text(gives), ..Default::default() });
    let own = bus::offers().into_iter().filter(|o| !["press:", "page:", "command:"].iter().any(|p| o.0.starts_with(p)));
    usual.chain(own.map(|(name, plugin, when, about)| lx_contract::InterfaceDto { name, plugin, when, about, ..Default::default() })).collect()
}

#[test]
fn both_sides_mean_the_same() {
    let programs = ["mpv".to_owned(), "C:/a b".to_owned()];
    assert_eq!(lx_contract::seal(&programs, b"code", ".".as_ref()), lx_runtime::program::seal(&programs, b"code", ".".as_ref()));
}
#[test]
fn scripts_may_only_play() {
    use lx_runtime::scripts::may_run;
    let run = |cmd: Value| may_run(&cmd, &["download".into(), "account".into(), "record".into()]);
    for fine in [json!({ "cmd": "next-track" }), json!({ "cmd": "lists", "action": { "op": "play", "list_id": "native:favorites" } }), json!({ "cmd": "download", "action": { "op": "clear" } }), json!({ "cmd": "record", "action": { "op": "start" } })] {
        assert!(run(fine.clone()).is_ok(), "{fine}");
    }
    for bad in [json!({ "cmd": "save-user-plugin", "relative_path": "a", "content": "" }), json!({ "cmd": "lists", "action": { "op": "export", "list_id": "a", "path": "C:/a" } }), json!({}), json!({ "cmd": "account" }), json!({ "cmd": "record", "action": { "op": "set", "settings": {} } }), json!({ "cmd": "toggle-plugin" }), json!({ "cmd": "appearance" })] {
        assert!(run(bad.clone()).is_err(), "{bad}");
    }
}
