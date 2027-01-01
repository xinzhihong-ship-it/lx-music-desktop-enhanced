//! Choices about playing and the window, and the state that outlives the program: volume and last song.
use super::Store;
use lx_contract::{OptionsAction, OptionsDto, STEPS};
use lx_runtime::library::Song;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub(super) const PREF: &str = "options";
pub(super) const LAST: &str = "last_song";
pub(super) const POSITION: &str = "last_position";
pub(super) const INDEX_TOKEN: &str = "song_index_token";
pub(super) const VOLUME: &str = "volume";

/// The settings with some fields replaced.
pub(super) fn merged<T: Serialize + DeserializeOwned>(old: &T, changes: &serde_json::Value) -> Result<T, String> {
    let changes = changes.as_object().ok_or("设置格式无效")?;
    let mut all = serde_json::to_value(old).map_err(|e| e.to_string())?;
    for (key, value) in changes {
        match all.get_mut(key) {
            Some(old) => *old = value.clone(),
            None => return Err(format!("没有「{key}」这个设置")),
        }
    }
    serde_json::from_value(all).map_err(|e| format!("设置无效: {e}"))
}

pub(super) fn open(db: Option<&Store>) -> OptionsDto {
    let mut all: OptionsDto = db.and_then(|db| db.get(PREF)).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
    tidy(&mut all);
    apply_steps(&all);
    all
}
pub(super) fn open_index(all: &mut OptionsDto, db: &Store) {
    let token = db.get(INDEX_TOKEN).map(|t| lx_runtime::secret::open(&t)).unwrap_or_default();
    all.song_index_token = !token.is_empty();
    lx_runtime::song_index::configure(&all.song_index, &token);
}
/// The sealed token to keep, if it is a new one.
pub(super) fn change(all: &mut OptionsDto, action: &OptionsAction) -> Result<Option<String>, String> {
    let mut sealed = None;
    let mut new = match action {
        OptionsAction::Set { settings } => {
            let mut new: OptionsDto = merged(all, settings)?;
            (new.song_index, new.song_index_token) = (all.song_index.clone(), all.song_index_token);
            if let Some(bad) = new.steps.iter().find(|s| !STEPS.iter().any(|(id, _)| id == s)) {
                return Err(format!("没有「{bad}」这个步骤，只能是 script、quality 或 platform"));
            }
            lx_runtime::net::tidy_proxy(&new.proxy).map_err(|e| e.to_string())?;
            lx_runtime::mpv::check_args(&new.mpv_args)?;
            if !new.market.trim().is_empty() && new.market != all.market {
                lx_runtime::market::check(new.market.trim()).map_err(|e| e.to_string())?;
            }
            for line in &mut new.lines {
                *line = lx_contract::line_address(line)?;
                let sample = lx_contract::GitFile::of("https://github.com/a/b/blob/main/index.json").and_then(|f| f.on(line)).unwrap_or_default();
                lx_runtime::market::check(&sample).map_err(|e| e.to_string())?;
            }
            if new.lines.len() > lx_contract::OWN_LINES {
                return Err(format!("最多添加 {} 条线路", lx_contract::OWN_LINES));
            }
            if new.mpv_path != all.mpv_path {
                lx_runtime::mpv::check_path(&new.mpv_path)?;
            }
            if new.api_port < 1024 {
                return Err("端口要在 1024 到 65535 之间".into());
            }
            if new.proxy_on && new.proxy.trim().is_empty() {
                return Err("请先填写代理地址".into());
            }
            new
        }
        OptionsAction::Index { url, token } => {
            use lx_runtime::song_index;
            // A token never goes to another server than the one it was given for.
            let keeps = token.is_none() && all.song_index_token && song_index::same_server(&all.song_index, url.trim());
            let token = if keeps { song_index::token() } else { token.as_deref().unwrap_or_default().trim().to_owned() };
            let url = song_index::check(url, &token).map_err(|e| e.to_string())?;
            let token = if url.is_empty() { String::new() } else { token };
            sealed = Some(lx_runtime::secret::seal(&token).map_err(|e| e.to_string())?);
            song_index::configure(&url, &token);
            OptionsDto { song_index: url, song_index_token: !token.is_empty(), ..all.clone() }
        }
        OptionsAction::EmptySongs => return Ok(None),
        OptionsAction::Reset => OptionsDto { window: all.window, song_index: all.song_index.clone(), song_index_token: all.song_index_token, ..Default::default() },
    };
    tidy(&mut new);
    apply_steps(&new);
    *all = new;
    Ok(sealed)
}
fn tidy(all: &mut OptionsDto) {
    all.proxy = lx_runtime::net::tidy_proxy(&all.proxy).unwrap_or_default();
    all.market = all.market.trim().to_owned();
    let usual = |l: &String| lx_contract::LINES.iter().any(|u| u.1 == l);
    let mut had = Vec::new();
    all.lines.retain(|l| !usual(l) && !had.contains(l) && { had.push(l.clone()); true });
    let known = |l: &String| usual(l) || had.contains(l);
    all.lines_off.retain(known);
    all.lines_off.sort();
    all.lines_off.dedup();
    if !known(&all.line_first) {
        all.line_first.clear();
    }
    if !["auto", "tell", "off"].contains(&all.plugin_update.as_str()) {
        all.plugin_update = OptionsDto::default().plugin_update;
    }
    if !["auto", "tell", "off"].contains(&all.source_update.as_str()) {
        all.source_update = OptionsDto::default().source_update;
    }
    if !["auto", "tell", "off"].contains(&all.update.as_str()) {
        all.update = OptionsDto::default().update;
    }
    all.mpv_args = lx_runtime::mpv::check_args(&all.mpv_args).unwrap_or_default();
    all.mpv_rate = if all.mpv_rate == 0 { 0 } else { all.mpv_rate.clamp(8000, 768_000) };
    all.retries = all.retries.min(5);
    all.song_cache = all.song_cache.min(1024 * 1024);
    all.lyric_step = all.lyric_step.clamp(10, 10_000);
    all.lyric_size = all.lyric_size.clamp(70, 200);
    all.sing_words = all.sing_words.clamp(60, 250);
    all.sing_band = all.sing_band.clamp(40, 200);
    if !["left", "center", "right"].contains(&all.lyric_align.as_str()) {
        all.lyric_align = "left".into();
    }
    if !["auto", "on", "off"].contains(&all.car.as_str()) {
        all.car = "auto".into();
    }
    if !["scroll", "flow", "steps", "tilt", "sing"].contains(&all.lyric_view.as_str()) {
        all.lyric_view = "scroll".into();
    }
    if !["", "window", "browser"].contains(&all.start_in.as_str()) {
        all.start_in.clear();
    }
    if !["app", "origin", "white", "black", "auto"].contains(&all.tray_icon.as_str()) {
        all.tray_icon = "app".into();
    }
    all.history = all.history.min(50);
    let mut seen = Vec::new();
    all.steps.retain(|s| STEPS.iter().any(|(id, _)| id == s) && !seen.contains(s) && { seen.push(s.clone()); true });
    all.window = all.window.filter(|w| w[2] >= 200 && w[3] >= 150);
}
fn apply_steps(all: &OptionsDto) {
    // One given at the start counts when the settings name none.
    let own = if all.proxy_on { all.proxy.clone() } else { std::env::var("LX_PROXY").unwrap_or_default() };
    let _ = lx_runtime::net::set_proxy(&own);
    lx_runtime::mpv::set_extras(lx_runtime::mpv::Extras {
        path: all.mpv_path.clone(),
        args: all.mpv_args.clone(),
        pure: all.mpv_pure,
        exclusive: all.mpv_exclusive,
        rate: all.mpv_rate,
    });
    {
        use lx_runtime::attempts::{set_plan, Plan, Step};
        let steps = all.steps.iter().map(|s| match s.as_str() {
            "script" => Step::Script,
            "quality" => Step::Quality,
            _ => Step::Platform,
        });
        set_plan(Plan { steps: steps.collect(), scripts: all.scripts.into(), strict: all.strict_quality });
    }
}

/// What played last, to begin with it again.
#[derive(Serialize, Deserialize)]
pub(super) struct Last {
    pub list: String,
    pub song: Song,
}

/// Volume and mute, written once the slider rests.
#[derive(Default)]
pub(super) struct Loudness {
    written: Option<(u8, bool)>,
    seen: Option<((u8, bool), std::time::Instant)>,
}
impl Loudness {
    pub fn restore(db: &Store) -> Option<(u8, bool)> {
        serde_json::from_str(&db.get(VOLUME)?).ok().map(|(v, m): (u8, bool)| (v.min(100), m))
    }
    pub fn known(now: Option<(u8, bool)>) -> Self {
        Self { written: now, seen: None }
    }
    /// What to write, if anything.
    pub fn due(&mut self, now: (u8, bool), at_once: bool) -> Option<String> {
        if self.written == Some(now) {
            self.seen = None;
            return None;
        }
        let since = match self.seen {
            Some((value, since)) if value == now => since,
            _ => self.seen.insert((now, std::time::Instant::now())).1,
        };
        if !at_once && since.elapsed().as_millis() < 500 {
            return None;
        }
        self.written = Some(now);
        serde_json::to_string(&now).ok()
    }
}

#[test]
fn options_are_checked() {
    let mut all = OptionsDto::default();
    let set = |all: &mut OptionsDto, settings| change(all, &OptionsAction::Set { settings });
    set(&mut all, serde_json::json!({ "retries": 99, "steps": ["platform", "platform", "script"], "window": [1, 2, 900, 700, 0] })).unwrap();
    assert_eq!((all.retries, all.steps.len(), all.window), (5, 2, Some([1, 2, 900, 700, 0])));
    for bad in [serde_json::json!({ "steps": ["next"] }), serde_json::json!({ "what": 1 }), serde_json::json!({ "retries": -1 })] {
        assert!(set(&mut all, bad).is_err());
    }
    assert!(set(&mut all, serde_json::json!({ "proxy_on": true })).is_err() && set(&mut all, serde_json::json!({ "proxy": "socks5://a:1" })).is_err());
    set(&mut all, serde_json::json!({ "proxy": "http://a.example:8080" })).unwrap();
    assert_eq!(all.proxy, "a.example:8080");
    change(&mut all, &OptionsAction::Reset).unwrap();
    assert_eq!((all.steps.len(), all.window.is_some()), (3, true));
    let mut loud = Loudness::known(Some((70, false)));
    assert!(loud.due((70, false), true).is_none() && loud.due((40, false), false).is_none());
    assert_eq!(loud.due((40, true), true).as_deref(), Some("[40,true]"));
}
