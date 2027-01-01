//! Turns settings, of the original player or of this one, into the commands that make them here.
//! Going through commands checks every value the way a click would.
use lx_contract::{KernelCommand, KernelSnapshot};
use lx_runtime::{original, player::MODES, sound::room_of};
use serde_json::{json, Map, Value};
use std::path::Path;

pub(super) const KIND: &str = "lxNativeSetting";
/// Options that belong to one computer, or that a file from somewhere else must not decide.
const PRIVATE: [&str; 6] = ["window", "island_place", "mpv_path", "api_on", "api_lan", "song_index_token"];

struct Script(Vec<KernelCommand>);
impl Script {
    /// A command as the web page writes it.
    fn add(&mut self, cmd: Value) {
        if let Ok(cmd) = serde_json::from_value(cmd) {
            self.0.push(cmd);
        }
    }
    fn act(&mut self, cmd: &str, op: &str, more: Value) {
        let mut action = json!({ "op": op });
        if let (Some(to), Value::Object(from)) = (action.as_object_mut(), more) {
            to.extend(from);
        }
        self.add(json!({ "cmd": cmd, "action": action }));
    }
    /// One command for every setting, so a bad value does not take the others along.
    fn set(&mut self, cmd: &str, settings: Map<String, Value>) {
        for (key, value) in settings {
            self.act(cmd, "set", json!({ "settings": { key: value } }));
        }
    }
    fn plugin(&mut self, now: &KernelSnapshot, id: &str, on: bool) {
        if now.plugins.iter().any(|p| p.manifest.id == id && p.enabled != on) {
            self.add(json!({ "cmd": "toggle-plugin", "plugin_id": id }));
        }
    }
    fn bands(&mut self, bands: &Value) {
        self.act("sound", "bands", json!({ "bands": bands }));
    }
}

/// `rgba(7, 197, 86, 1)` or `#07C556`.
fn color(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() == 7 && text.starts_with('#') {
        return Some(text.to_uppercase());
    }
    let inner = text.strip_prefix("rgba(").or_else(|| text.strip_prefix("rgb("))?.strip_suffix(')')?;
    let mut parts = inner.split(',').map(|p| p.trim().parse::<f32>().ok());
    let mut next = || parts.next().flatten().map(|v| v.clamp(0., 255.) as u8);
    Some(format!("#{:02X}{:02X}{:02X}", next()?, next()?, next()?))
}
const HZ: [&str; 10] = ["hz31", "hz62", "hz125", "hz250", "hz500", "hz1000", "hz2000", "hz4000", "hz8000", "hz16000"];
fn bands(get: impl Fn(&str) -> Option<f64>) -> Option<Value> {
    let all: Vec<i64> = HZ.iter().map(|hz| get(hz).map(|v| v.round() as i64)).collect::<Option<_>>()?;
    Some(json!(all))
}

/// The settings of the original that have a counterpart here.
pub(super) fn from_original(old: &Value, now: &KernelSnapshot, trusted: bool) -> Vec<KernelCommand> {
    let mut to = Script(vec![]);
    let text = |key: &str| old[key].as_str().map(str::trim);
    let yes = |key: &str| old[key].as_bool();
    let number = |key: &str| old[key].as_f64().or_else(|| text(key)?.parse().ok());
    let take = |pairs: &[(&str, &str)]| -> Map<String, Value> {
        pairs.iter().filter_map(|(from, to)| Some((to.to_string(), old.get(*from).filter(|v| !v.is_null())?.clone()))).collect()
    };

    let mut options = take(&[
        ("player.isSavePlayTime", "keep_position"),
        ("player.powerSaveBlocker", "keep_awake"),
        ("player.isMediaDeviceRemovedStopPlay", "stop_on_unplug"),
        ("player.waitPlayEndStop", "finish_song"),
        ("player.isAutoCleanPlayedList", "fresh_shuffle"),
        ("player.playErrorRetryCount", "retries"),
        ("player.playErrorApiSourceCount", "scripts"),
        ("player.playErrorStrictQuality", "strict_quality"),
        ("player.isSwapLyricTranslationAndRoma", "swap_lyrics"),
        ("player.isS2t", "traditional"),
        ("player.isShowTaskProgess", "taskbar_progress"),
        ("player.mpv.extraArgs", "mpv_args"),
        ("player.mpv.bitPerfectMode", "mpv_pure"),
        ("player.audioSampleRate", "mpv_rate"),
        ("list.isShowSource", "show_platform"),
        ("odc.isAutoClearSearchInput", "clear_search"),
        ("tray.enable", "close_to_tray"),
        ("common.startInFullscreen", "start_full"),
        ("search.isShowHotSearch", "hot_search"),
        ("search.isFocusSearchBox", "focus_search"),
        ("common.isShowAnimation", "animations"),
        ("island.expanded", "island_open"),
    ]);
    let step = |id: &str| Some(match id {
        "apiSource" => "script",
        "platform" => "platform",
        "quality" => "quality",
        _ => return None,
    });
    let steps = match (text("player.playErrorStrategy"), old["player.playErrorStrategyOrder"].as_array()) {
        // Whatever comes after "the next song" is never tried.
        (Some("auto"), Some(order)) => Some(order.iter().map_while(|v| step(v.as_str()?)).collect::<Vec<_>>()),
        (Some("auto") | None, _) => None,
        (Some(one), _) => Some(step(one).into_iter().collect()),
    };
    if let Some(steps) = steps {
        options.insert("steps".into(), json!(steps));
    }
    if let Some(size) = number("playDetail.style.fontSize") {
        // 140 is the usual size there.
        options.insert("lyric_size".into(), json!((size / 1.4).round().clamp(70., 200.)as u16));
    }
    if let Some(align) = text("playDetail.style.align") {
        options.insert("lyric_align".into(), json!(align));
    }
    if let Some(view) = text("playDetail.lyricView") {
        options.insert("lyric_view".into(), json!(if view == "stage" { text("playDetail.stageStyle").unwrap_or("flow") } else { "scroll" }));
    }
    if let Some(on) = yes("playDetail.stageSparks") {
        options.insert("lyric_sparks".into(), json!(on));
    }
    if let Some(way) = text("player.lyricHighlight") {
        options.insert("lyric_words".into(), json!(way == "word"));
    }
    if let Some(icon) = number("tray.themeId") {
        options.insert("tray_icon".into(), json!(match icon as i32 { 0 => "white", 1 => "origin", 2 => "black", _ => "auto" }));
    }
    match (yes("search.isShowHistorySearch"), number("search.historyLimit")) {
        (Some(false), _) => drop(options.insert("history".into(), json!(0))),
        (_, Some(most)) => drop(options.insert("history".into(), json!(most.clamp(0., 50.) as u8))),
        _ => {}
    }
    to.set("options", options);
    if let (Some(host), Some(port)) = (text("network.proxy.host").filter(|h| !h.is_empty()), number("network.proxy.port")) {
        to.act("options", "set", json!({ "settings": { "proxy": format!("{host}:{port}"), "proxy_on": yes("network.proxy.enable").unwrap_or_default() } }));
    }
    if let Some(url) = text("network.gitcodeMusicDatabaseUrl").filter(|u| !u.trim().is_empty()) {
        to.act("options", "index", json!({ "url": url, "token": text("network.gitcodeMusicAccessToken").filter(|t| !t.trim().is_empty()) }));
    }
    if let Some(port) = number("openAPI.port").filter(|p| (1024. ..65536.).contains(p)) {
        let mut api = json!({ "api_port": port as u16 });
        if trusted {
            api["api_on"] = json!(yes("openAPI.enable").unwrap_or_default());
            api["api_lan"] = json!(yes("openAPI.bindLan").unwrap_or_default());
        }
        to.act("options", "set", json!({ "settings": api }));
    }

    if let Some(id) = text("common.langId").filter(|id| ["zh-cn", "zh-tw", "en-us"].contains(id)) {
        to.0.push(KernelCommand::ActivatePlugin { plugin_id: format!("language.{id}") });
    }

    let mut lyric = take(&[
        ("desktopLyric.isLock", "locked"),
        ("desktopLyric.isAlwaysOnTop", "on_top"),
        ("desktopLyric.isAlwaysOnTopLoop", "raise"),
        ("desktopLyric.isShowTaskbar", "taskbar"),
        ("desktopLyric.fullscreenHide", "fullscreen_hide"),
        ("desktopLyric.pauseHide", "pause_hide"),
        ("desktopLyric.isHoverHide", "hover_fade"),
        ("desktopLyric.isLockScreen", "inside"),
        ("desktopLyric.style.align", "align"),
        ("desktopLyric.style.font", "font"),
        ("desktopLyric.style.lineGap", "gap"),
        ("desktopLyric.style.opacity", "opacity"),
    ]);
    if let Some(mode) = text("desktopLyric.lineMode") {
        lyric.insert("mode".into(), json!(if mode == "extended" { "translation" } else { mode }));
    }
    if let Some(way) = text("desktopLyric.direction") {
        lyric.insert("vertical".into(), json!(way == "vertical"));
    }
    for (from, to) in [("Unplay", "color"), ("Played", "played"), ("Shadow", "shadow")] {
        if let Some(color) = text(&format!("desktopLyric.style.lyric{from}Color")).and_then(color) {
            lyric.insert(to.into(), json!(color));
        }
    }
    to.set("desktop-lyric", lyric);
    if let Some(on) = yes("desktopLyric.enable") {
        to.act("desktop-lyric", "show", json!({ "on": on }));
    }

    let mut download = take(&[
        ("download.isSavePathGroupByListName", "by_list"),
        ("download.savePath", "folder"),
        ("download.fileName", "name"),
        ("download.maxDownloadNum", "parallel"),
        ("download.skipExistFile", "skip_existing"),
        ("download.isDownloadLrc", "file_lyrics"),
        ("download.isDownloadLxLrc", "file_words"),
        ("download.isDownloadTLrc", "file_translation"),
        ("download.isDownloadRLrc", "file_roman"),
        ("download.isEmbedPic", "picture"),
        ("download.isEmbedLyric", "tag_lyrics"),
        ("download.isEmbedLyricLx", "tag_words"),
        ("download.isEmbedLyricT", "tag_translation"),
        ("download.isEmbedLyricR", "tag_roman"),
        ("download.isUseOtherSource", "other_source"),
        ("download.autoConvert", "convert"),
        ("download.convertFormat", "format"),
        ("download.deleteSourceAfterConvert", "delete_source"),
    ]);
    if let Some(code) = text("download.lrcFormat") {
        download.insert("gbk".into(), json!(code == "gbk"));
    }
    to.set("download", download);

    if let Some(top) = text("list.addMusicLocationType") {
        to.act("lists", "add-first", json!({ "on": top == "top" }));
    }
    if let Some(mode) = text("player.togglePlayMethod") {
        mode_command(&mut to, mode);
    }
    if let Some(quality) = text("player.playQuality") {
        let quality = match quality {
            "flac24bit" => "hires",
            "192k" => "320k",
            "ape" | "wav" => "flac",
            other => other,
        };
        to.add(json!({ "cmd": "set-preferred-quality", "quality": quality }));
    }
    if let Some(volume) = number("player.volume") {
        to.add(json!({ "cmd": "set-volume", "volume": (volume * 100.).round().clamp(0., 100.) as u8 }));
    }
    if let Some(speed) = number("player.playbackRate") {
        to.add(json!({ "cmd": "set-speed", "speed_percent": (speed * 100.).round().clamp(50., 200.) as u16 }));
    }
    for (key, cmd, field) in [("player.isMute", "set-muted", "muted"), ("player.startupAutoPlay", "set-startup-auto-play", "enabled"), ("player.autoSkipOnError", "set-auto-skip-on-error", "enabled")] {
        if let Some(on) = yes(key) {
            to.add(json!({ "cmd": cmd, field: on }));
        }
    }
    for (key, cmd, is) in [
        ("player.isShowLyricTranslation", "toggle-lyric-translation", now.playback.show_translation),
        ("player.isShowLyricRoma", "toggle-lyric-roman", now.playback.show_roman),
    ] {
        if yes(key).is_some_and(|on| on != is) {
            to.add(json!({ "cmd": cmd }));
        }
    }
    if text("player.playEngine") == Some("mpv") && lx_runtime::mpv::installed() && now.plugins.iter().any(|p| p.manifest.id == "audio.mpv-adapter" && !p.active) {
        to.add(json!({ "cmd": "activate-plugin", "plugin_id": "audio.mpv-adapter" }));
    }
    if let Some(all) = bands(|hz| number(&format!("player.soundEffect.biquadFilter.{hz}"))) {
        to.bands(&all);
    }
    if let Some(file) = text("player.soundEffect.convolution.fileName") {
        to.act("sound", "room", json!({ "id": room_of(file).unwrap_or_default() }));
        if let (Some(dry), Some(wet), false) = (number("player.soundEffect.convolution.mainGain"), number("player.soundEffect.convolution.sendGain"), file.is_empty()) {
            to.act("sound", "levels", json!({ "dry": (dry * 10.) as u16, "wet": (wet * 10.) as u16 }));
        }
    }
    if let Some(on) = yes("player.soundEffect.panner.enable") {
        let part = |key: &str, most: f64| number(&format!("player.soundEffect.panner.{key}")).map(|v| v.round().clamp(1., most) as u8);
        to.act("sound", "surround", json!({ "on": on, "distance": part("soundR", 30.), "turn": part("speed", 36.) }));
    }
    let pitch = number("player.soundEffect.pitchShifter.playbackRate").map(|v| (v * 100.).round().clamp(50., 150.) as u16);
    to.act("sound", "pitch", json!({ "percent": pitch, "keep": yes("player.preservesPitch") }));
    if let Some(on) = yes("player.songKey.syncPlugin") {
        to.act("song-key", "set", json!({ "hand_over": on, "retune": number("player.songKey.retuneSpeed").map(|v| v.clamp(0., 127.) as u8) }));
    }
    if trusted {
        for folder in old["player.vst3.directories"].as_array().into_iter().flatten() {
            to.act("vst3", "add-folder", json!({ "path": folder }));
        }
    }
    for (key, id) in [("player.audioVisualization", "lyrics.visualizer"), ("island.enable", "lyrics.island")] {
        if yes(key) == Some(true) {
            to.plugin(now, id, true);
        }
    }
    let theme = |id: &str| {
        let id = format!("theme.lx-{}", if id == "naruto" { "leaf".into() } else { id.replace('_', "-") });
        now.appearance.themes.iter().any(|t| t.id == id).then_some(id)
    };
    match text("theme.id") {
        Some("auto") => {
            to.act("appearance", "follow", json!({ "on": true }));
            for key in ["theme.lightId", "theme.darkId"] {
                if let Some(id) = text(key).and_then(theme) {
                    to.act("appearance", "use", json!({ "id": id }));
                }
            }
        }
        Some(id) => {
            if let Some(id) = theme(id) {
                to.act("appearance", "follow", json!({ "on": false }));
                to.act("appearance", "use", json!({ "id": id }));
            }
        }
        None => {}
    }
    if let Some(size) = number("common.fontSize") {
        to.add(json!({ "cmd": "update-layout", "font_size": if size < 15.5 { 15 } else if size < 17. { 16 } else { 18 } }));
    }
    to.0
}
fn mode_command(to: &mut Script, mode: &str) {
    if let Some(index) = MODES.iter().position(|(id, _)| *id == mode) {
        to.add(json!({ "cmd": "set-playback-mode", "index": index }));
    }
}

/// `hot_key.json`. What has no key there has none here.
pub(super) fn hotkeys(file: &Value) -> Vec<KernelCommand> {
    const NAMES: [(&str, &str); 19] = [
        ("player_toggle_play", "toggle-play"),
        ("player_prev", "prev"),
        ("player_next", "next"),
        ("player_seekbackward", "seek-back"),
        ("player_seekforward", "seek-forward"),
        ("player_volume_up", "volume-up"),
        ("player_volume_down", "volume-down"),
        ("player_volume_mute", "mute"),
        ("player_music_love", "love"),
        ("player_music_unlove", "unlove"),
        ("player_music_dislike", "dislike"),
        ("desktop_lyric_toggle_visible", "lyric-visible"),
        ("desktop_lyric_toggle_lock", "lyric-lock"),
        ("desktop_lyric_toggle_always_top", "lyric-top"),
        ("common_focus_search_input", "focus-search"),
        ("common_toggle_hide", "toggle-hide"),
        ("common_toggle_min", "toggle-min"),
        ("common_min", "min"),
        ("common_toggle_close", "close"),
    ];
    let mut to = Script(vec![]);
    let mut keys = vec![];
    for scope in ["local", "global"] {
        let Some(all) = file[scope]["keys"].as_object() else { continue };
        for (theirs, action) in NAMES {
            to.act("hotkeys", "set", json!({ "scope": scope, "action": action, "key": "" }));
            if let Some(key) = all.iter().find(|(_, v)| v["action"] == theirs).map(|(key, _)| key) {
                keys.push(json!({ "scope": scope, "action": action, "key": key }));
            }
        }
    }
    // Emptying comes first: a key of one action may belong to another one now.
    keys.into_iter().for_each(|key| to.act("hotkeys", "set", key));
    for scope in ["local", "global"] {
        if let Some(on) = file[scope]["enable"].as_bool() {
            to.act("hotkeys", "enable", json!({ "scope": scope, "on": on }));
        }
    }
    to.0
}

/// `sound_effect.json`: curves and rooms the user saved. Afterwards it sounds as before.
pub(super) fn effects(file: &Value, now: &KernelSnapshot) -> (Vec<KernelCommand>, usize) {
    let mut to = Script(vec![]);
    let mut n = 0;
    let name = |v: &Value| v["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).map(String::from);
    for own in file["eqPreset"].as_array().into_iter().flatten() {
        let Some((name, all)) = name(own).zip(bands(|hz| own[hz].as_f64())) else { continue };
        if !now.sound.equalizer.curves.iter().any(|c| c.name == name) {
            to.bands(&all);
            to.act("sound", "save-curve", json!({ "name": name }));
            n += 1;
        }
    }
    let curves = n;
    for own in file["convolutionPreset"].as_array().into_iter().flatten() {
        let Some((name, room)) = name(own).zip(own["source"].as_str().and_then(room_of)) else { continue };
        if !now.sound.rooms.list.iter().any(|r| r.name == name) {
            let percent = |key: &str| (own[key].as_f64().unwrap_or(10.) * 10.).clamp(0., 500.) as u16;
            to.act("sound", "room", json!({ "id": room }));
            to.act("sound", "levels", json!({ "dry": percent("mainGain"), "wet": percent("sendGain") }));
            to.act("sound", "save-room", json!({ "name": name }));
            n += 1;
        }
    }
    if curves > 0 {
        to.bands(&json!(now.sound.equalizer.bands));
    }
    if n > curves {
        sounding_room(&mut to, now);
    }
    (to.0, n)
}
fn sounding_room(to: &mut Script, now: &KernelSnapshot) {
    let rooms = &now.sound.rooms;
    to.act("sound", "room", json!({ "id": rooms.active }));
    if !rooms.active.is_empty() {
        to.act("sound", "levels", json!({ "dry": rooms.dry, "wet": rooms.wet }));
    }
}

/// The settings of this program, for `from_own`.
pub(super) fn own(now: &KernelSnapshot) -> Value {
    let mut options = json!(now.options);
    for key in PRIVATE {
        options.as_object_mut().unwrap().remove(key);
    }
    let mut lyric = json!(now.desktop_lyric);
    lyric.as_object_mut().unwrap().remove("place");
    let p = &now.playback;
    let sound = &now.sound;
    let keys: Vec<Value> = now.hotkeys.list.iter().map(|h| json!({ "action": h.action, "local": h.local, "global": h.global })).collect();
    json!({
        "type": KIND,
        "version": env!("CARGO_PKG_VERSION"),
        "data": {
            "options": options,
            "desktop_lyric": lyric,
            "download": now.transfers.settings,
            "playback": {
                "mode": MODES.get(p.active_mode_idx).map(|m| m.0), "quality": p.preferred_quality, "volume": p.volume, "speed": p.speed_percent,
                "auto_skip": p.auto_skip_on_error, "startup": p.startup_auto_play, "translation": p.show_translation, "roman": p.show_roman, "add_first": now.lists.add_first,
            },
            "sound": {
                "bands": sound.equalizer.bands, "curves": sound.equalizer.curves.iter().filter(|c| c.own).collect::<Vec<_>>(),
                "rooms": sound.rooms.list.iter().filter(|r| r.own).collect::<Vec<_>>(), "room": sound.rooms.active, "dry": sound.rooms.dry, "wet": sound.rooms.wet,
                "surround": { "on": sound.surround.on, "distance": sound.surround.distance, "turn": sound.surround.turn },
                "pitch": { "percent": sound.pitch.percent, "keep": sound.pitch.keep },
            },
            "hotkeys": { "local_on": now.hotkeys.local_on, "global_on": now.hotkeys.global_on, "media": now.hotkeys.media, "list": keys },
            "theme": { "active": now.appearance.active, "follow": now.appearance.follow, "light": now.appearance.light, "dark": now.appearance.dark },
            "layout": now.layout,
            // One of each kind, such as the engine that plays.
            "active": now.plugins.iter().filter(|p| p.active && p.manifest.group.is_exclusive() && p.manifest.group.id() != "theme").map(|p| &p.manifest.id).collect::<Vec<_>>(),
            "plugins": now.plugins.iter().filter(|p| p.manifest.id != "integration.mcp-server" && !p.manifest.group.is_exclusive()).map(|p| (p.manifest.id.clone(), json!(p.enabled))).collect::<Map<_, _>>(),
        }
    })
}
/// Leaves only what is not that way here already: every command writes to the disk, which takes its time in a car.
fn news(all: &Value, now: &KernelSnapshot) -> Value {
    let (mut all, here) = (all.clone(), own(now)["data"].take());
    if !all.is_object() {
        return Value::Null;
    }
    for part in ["options", "desktop_lyric", "download", "playback", "plugins"] {
        if let (Some(new), Some(old)) = (all[part].as_object_mut(), here[part].as_object()) {
            new.retain(|key, value| old.get(key) != Some(value));
        }
    }
    if let Some(keys) = all["hotkeys"].as_object_mut() {
        let here = &here["hotkeys"];
        if let Some(rows) = keys.get_mut("list").and_then(Value::as_array_mut) {
            rows.retain(|row| !here["list"].as_array().is_some_and(|old| old.contains(row)));
        }
        keys.retain(|key, value| here[key] != *value);
    }
    for part in ["sound", "theme", "layout"] {
        if all[part] == here[part] {
            all[part].take();
        }
    }
    all
}
pub(super) fn from_own(all: &Value, now: &KernelSnapshot) -> Vec<KernelCommand> {
    let all = &news(all, now);
    let mut to = Script(vec![]);
    let part = |key: &str| all[key].as_object().cloned().unwrap_or_default();
    // Plugins first: a plugin that is off refuses its settings.
    let known = |id: &str| now.plugins.iter().any(|p| p.manifest.id == id && !p.manifest.group.is_exclusive());
    let (on, off): (Vec<_>, Vec<_>) = part("plugins").into_iter().filter(|(id, v)| v.is_boolean() && id != "integration.mcp-server" && known(id)).partition(|(_, v)| v == true);
    on.iter().for_each(|(id, _)| to.plugin(now, id, true));
    for id in all["active"].as_array().into_iter().flatten() {
        if now.plugins.iter().any(|p| *id == p.manifest.id && !p.active && p.manifest.group.is_exclusive()) {
            to.add(json!({ "cmd": "activate-plugin", "plugin_id": id }));
        }
    }

    let mut options = part("options");
    if let Some(url) = options.remove("song_index").filter(|u| *u != "" && *u != json!(now.options.song_index)) {
        to.act("options", "index", json!({ "url": url }));
    }
    let proxy = (options.remove("proxy"), options.remove("proxy_on"));
    options.retain(|key, _| !PRIVATE.contains(&key.as_str()));
    to.set("options", options);
    if let (Some(proxy), Some(on)) = proxy {
        to.act("options", "set", json!({ "settings": { "proxy": proxy, "proxy_on": on } }));
    }
    let mut lyric = part("desktop_lyric");
    lyric.remove("place");
    to.set("desktop-lyric", lyric);
    to.set("download", part("download"));

    let p = &all["playback"];
    if let Some(mode) = p["mode"].as_str() {
        mode_command(&mut to, mode);
    }
    for (key, cmd, field) in [
        ("quality", "set-preferred-quality", "quality"),
        ("volume", "set-volume", "volume"),
        ("speed", "set-speed", "speed_percent"),
        ("auto_skip", "set-auto-skip-on-error", "enabled"),
        ("startup", "set-startup-auto-play", "enabled"),
    ] {
        if !p[key].is_null() {
            to.add(json!({ "cmd": cmd, field: p[key] }));
        }
    }
    for (key, cmd, is) in [("translation", "toggle-lyric-translation", now.playback.show_translation), ("roman", "toggle-lyric-roman", now.playback.show_roman)] {
        if p[key].as_bool().is_some_and(|on| on != is) {
            to.add(json!({ "cmd": cmd }));
        }
    }
    if p["add_first"].is_boolean() {
        to.act("lists", "add-first", json!({ "on": p["add_first"] }));
    }

    let s = &all["sound"];
    for curve in s["curves"].as_array().into_iter().flatten().filter(|c| !now.sound.equalizer.curves.iter().any(|x| c["name"] == x.name)) {
        to.bands(&curve["bands"]);
        to.act("sound", "save-curve", json!({ "name": curve["name"] }));
    }
    for room in s["rooms"].as_array().into_iter().flatten().filter(|r| !now.sound.rooms.list.iter().any(|x| r["name"] == x.name)) {
        to.act("sound", "room", json!({ "id": room["room"] }));
        to.act("sound", "levels", json!({ "dry": room["dry"], "wet": room["wet"] }));
        to.act("sound", "save-room", json!({ "name": room["name"] }));
    }
    if s.is_object() {
        to.bands(&s["bands"]);
        // An own room has another id on every computer.
        let id = s["rooms"].as_array().into_iter().flatten().find(|r| r["id"] == s["room"]).map_or(&s["room"], |r| &r["name"]);
        to.act("sound", "room", json!({ "id": id }));
        if id != "" {
            to.act("sound", "levels", json!({ "dry": s["dry"], "wet": s["wet"] }));
        }
        to.act("sound", "surround", s["surround"].clone());
        to.act("sound", "pitch", s["pitch"].clone());
    }

    let keys = &all["hotkeys"];
    for empty in [true, false] {
        for row in keys["list"].as_array().into_iter().flatten() {
            for scope in ["local", "global"] {
                let key = if empty { &json!("") } else { &row[scope] };
                if empty || key != "" {
                    to.act("hotkeys", "set", json!({ "scope": scope, "action": row["action"], "key": key }));
                }
            }
        }
    }
    for (key, op, more) in [("local_on", "enable", json!({ "scope": "local" })), ("global_on", "enable", json!({ "scope": "global" })), ("media", "media", json!({}))] {
        if keys[key].is_boolean() {
            let mut more = more;
            more["on"] = keys[key].clone();
            to.act("hotkeys", op, more);
        }
    }

    let theme = &all["theme"];
    let has = |id: &Value| now.appearance.themes.iter().any(|t| *id == t.id);
    if theme["follow"].is_boolean() {
        to.act("appearance", "follow", json!({ "on": theme["follow"] }));
        let ids: &[&str] = if theme["follow"] == true { &["light", "dark"] } else { &["active"] };
        for id in ids.iter().map(|k| &theme[k]).filter(|id| has(id)) {
            to.act("appearance", "use", json!({ "id": id }));
        }
    }
    let layout = &all["layout"];
    if layout.is_object() && *layout != json!(now.layout) {
        to.act("layout", "set", json!({ "layout": layout }));
    }
    off.iter().for_each(|(id, _)| to.plugin(now, id, false));
    to.0
}

/// Options about this machine, its system or its network, of no use to another device.
const LOCAL: [&str; 26] = [
    "proxy", "proxy_on", "song_index", "song_cache", "api_port", "mpv_args", "mpv_pure", "mpv_exclusive", "mpv_rate", "island_open", "start_in", "start_full", "close_to_tray", "tray_always", "tray_icon",
    "taskbar_progress", "media_card", "menu_bar", "menu_lyric", "links", "files", "car", "boot", "title_lyric", "update", "line_first",
];
/// Plugins that connect a device with others or with its system, and the one that keeps the lists.
const LOCAL_PLUGINS: [&str; 12] = [
    "library.native-sqlite", "library.local-folder", "integration.device-sync", "integration.webdav-sync", "integration.open-api", "integration.folia-link", "integration.folia-stage", "integration.lx-relay",
    "integration.links", "integration.car", "integration.tray-hotkeys", "integration.mcp-server",
];
const WINDOWS: [&str; 2] = ["lyrics.desktop-overlay", "lyrics.island"];
const MOBILE: bool = cfg!(any(target_os = "android", target_os = "ios"));

/// Takes out what belongs to one device only. `windows` is false if one of the two has no desktop.
fn common(data: &mut Value, windows: bool) {
    let mut drop = |part: &str, keys: &[&str]| {
        if let Some(part) = data[part].as_object_mut() {
            part.retain(|key, _| !keys.contains(&key.as_str()));
        }
    };
    drop("options", &PRIVATE);
    drop("options", &LOCAL);
    // How loud it is and how fast it plays right now is no choice about the player.
    drop("playback", &["volume", "speed"]);
    drop("download", &["folder"]);
    drop("desktop_lyric", &["place", "width"]);
    drop("plugins", &LOCAL_PLUGINS);
    if !windows {
        drop("plugins", &WINDOWS);
        if let Some(all) = data.as_object_mut() {
            all.remove("desktop_lyric");
            all.remove("hotkeys");
        }
    }
    // What plays the sound depends on the machine.
    if let Some(active) = data["active"].as_array_mut() {
        active.retain(|id| !id.as_str().unwrap_or("audio.").starts_with("audio."));
    }
}
/// The settings of this device for a connected one.
pub(super) fn for_another(now: &KernelSnapshot) -> Value {
    let mut doc = own(now);
    common(&mut doc["data"], !MOBILE);
    doc["mobile"] = MOBILE.into();
    doc
}
pub(super) fn from_another(doc: &Value, now: &KernelSnapshot) -> Option<Vec<KernelCommand>> {
    if doc["type"] != KIND || !doc["data"].is_object() {
        return None;
    }
    let mut data = doc["data"].clone();
    // Whatever the other one sent, it does not decide about this machine.
    common(&mut data, !MOBILE && doc["mobile"] != true);
    Some(from_own(&data, now))
}

/// The settings inside a backup file, if it has any.
pub(super) fn from_file(doc: &Value, now: &KernelSnapshot) -> Option<Vec<KernelCommand>> {
    match doc["type"].as_str()? {
        KIND => Some(from_own(&doc["data"], now)),
        "setting_v2" | "setting" => Some(from_original(&doc["data"], now, false)),
        "allData_v2" | "allData" if doc["setting"].is_object() => Some(from_original(&doc["setting"], now, false)),
        _ => None,
    }
}

pub(super) fn folder(folder: &str) -> Result<std::path::PathBuf, String> {
    if folder.trim().is_empty() {
        return original::usual().ok_or_else(|| "没有在这台电脑上找到原版 LX Music 的数据，可以手动选择文件夹".into());
    }
    original::find(Path::new(folder.trim())).ok_or_else(|| "这个文件夹里没有原版 LX Music 的数据".into())
}

#[test]
fn settings_become_commands() {
    let now = KernelSnapshot::default();
    let old = json!({
        "player.volume": 0.4, "player.playErrorStrategy": "auto", "player.playErrorStrategyOrder": ["platform", "next", "quality"],
        "desktopLyric.style.lyricPlayedColor": "rgba(7, 197, 86, 1)", "network.proxy.host": "127.0.0.1", "network.proxy.port": "7890",
        "openAPI.enable": true, "openAPI.port": "23330", "player.togglePlayMethod": "random", "player.soundEffect.convolution.fileName": "bright-hall.wav",
        "player.soundEffect.convolution.mainGain": 8, "player.soundEffect.convolution.sendGain": 24,
    });
    let all = |trusted| json!(from_original(&old, &now, trusted)).to_string();
    let text = all(true);
    for part in [r#""steps":["platform"]"#, r##""played":"#07C556""##, r#""proxy":"127.0.0.1:7890""#, r#""api_on":true"#, r#""volume":40"#, r#""id":"bright_hall""#, r#""dry":80"#] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert!(!all(false).contains("api_on"));
    let file = json!({ "local": { "enable": true, "keys": { "mod+f5": { "action": "player_toggle_play" } } } });
    let keys = json!(hotkeys(&file)).to_string();
    assert!(keys.contains(r#""action":"toggle-play","key":"mod+f5""#) && !keys.contains("global"), "{keys}");
    // Whatever is saved can be read.
    let saved = own(&now);
    assert!(saved["data"]["options"].get("mpv_path").is_none());
    assert_eq!(json!(from_own(&saved["data"], &now)), json!([]), "nothing to do");
    let mut other = saved["data"].clone();
    other["options"]["lyric_size"] = 120.into();
    other["playback"]["volume"] = 7.into();
    other["sound"]["pitch"]["percent"] = 110.into();
    other["hotkeys"]["list"] = json!([{ "action": "next", "local": "mod+9", "global": "" }]);
    let text = json!(from_own(&other, &now)).to_string();
    for part in [r#""lyric_size":120"#, r#""volume":7"#, r#""percent":110"#, r#""key":"mod+9""#] {
        assert!(text.contains(part), "{part} in {text}");
    }
    assert!(!text.contains("lyric_view") && text.matches("hotkeys").count() <= 3, "{text}");
    // Another device gets the taste of the user, not what belongs to this machine.
    let mut far = for_another(&now);
    assert!(far["data"]["options"].get("proxy").is_none() && far["data"]["options"]["lyric_view"] == "scroll" && far["data"]["playback"].get("volume").is_none());
    far["mobile"] = true.into();
    far["data"]["options"]["proxy"] = "1.2.3.4:5".into();
    far["data"]["options"]["mpv_path"] = "bad.exe".into();
    far["data"]["options"]["lyric_size"] = 130.into();
    far["data"]["active"] = json!(["audio.mpv-adapter"]);
    let text = json!(from_another(&far, &now).unwrap()).to_string();
    assert!(text.contains(r#""lyric_size":130"#), "{text}");
    for bad in ["proxy", "mpv", "hotkeys", "desktop-lyric", "set-volume", "folder"] {
        assert!(!text.contains(bad), "{bad} in {text}");
    }
    // Nonsense is no reason to fall over.
    for bad in [json!([]), json!("x"), json!({ "options": 3, "hotkeys": "a", "sound": [1], "theme": 4, "layout": "b", "playback": [], "plugins": 1, "active": {} }), json!({ "hotkeys": { "list": [1, {}] } })] {
        from_file(&json!({ "type": KIND, "data": bad }), &now);
        from_another(&json!({ "type": KIND, "data": bad }), &now);
    }
    assert!(from_another(&json!({ "type": "setting_v2", "data": {} }), &now).is_none());
    assert!(from_file(&json!({ "type": "playList_v2", "data": [] }), &now).is_none());
    assert!(from_file(&json!({ "type": "allData_v2", "setting": { "player.isMute": true } }), &now).is_some());
}
