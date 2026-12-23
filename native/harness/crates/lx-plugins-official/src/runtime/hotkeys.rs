//! Official plugin `integration.tray-hotkeys`: which key does what. The window listens for them.
use super::Store;
use lx_contract::{hotkey_label, hotkey_too_plain, memo::Shared, tidy_hotkey, HotkeyAction, HotkeyDto, HotkeyScope, HotkeysDto};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

pub(super) const ID: &str = "integration.tray-hotkeys";
pub(super) const PREF: &str = "hotkeys";

/// Action, name, usual key in the window, usual key everywhere.
type Row = (&'static str, &'static str, &'static str, &'static str);
const GROUPS: [(&str, &[Row]); 3] = [
    ("播放", &[
        ("toggle-play", "播放 / 暂停", "space", "ctrl+alt+f5"),
        ("prev", "上一首", "ctrl+left", "ctrl+alt+left"),
        ("next", "下一首", "ctrl+right", "ctrl+alt+right"),
        ("seek-back", "快退 5 秒", "", ""),
        ("seek-forward", "快进 5 秒", "", ""),
        ("volume-up", "增大音量", "", "ctrl+alt+up"),
        ("volume-down", "减小音量", "", "ctrl+alt+down"),
        ("mute", "静音", "", ""),
        ("love", "收藏到我喜欢", "", ""),
        ("unlove", "取消收藏", "", ""),
        ("dislike", "不喜欢", "", ""),
    ]),
    ("桌面歌词", &[
        ("lyric-visible", "显示 / 关闭", "ctrl+l", "ctrl+alt+0"),
        ("lyric-lock", "锁定 / 解锁", "", "ctrl+alt+-"),
        ("lyric-top", "总在其他窗口之上", "", "ctrl+alt+="),
    ]),
    ("窗口", &[
        ("focus-search", "搜索", "ctrl+f", ""),
        ("toggle-hide", "收到托盘 / 显示", "ctrl+m", ""),
        ("toggle-min", "最小化 / 还原", "", ""),
        ("min", "最小化", "", ""),
        ("close", "退出", "", ""),
        ("add-files", "导入本地歌曲", "ctrl+o", ""),
        ("new-list", "新建歌单", "ctrl+n", ""),
    ]),
];
fn rows() -> impl Iterator<Item = (&'static str, &'static Row)> {
    GROUPS.iter().flat_map(|(group, rows)| rows.iter().map(move |row| (*group, row)))
}
fn row(action: &str) -> Result<&'static Row, String> {
    rows().map(|(_, row)| row).find(|row| row.0 == action).ok_or_else(|| format!("没有「{action}」这个快捷键操作"))
}

/// Only what differs from the usual keys, so actions added later get theirs.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    local_on: bool,
    global_on: bool,
    media: bool,
    local: BTreeMap<String, String>,
    global: BTreeMap<String, String>,
}
impl Default for Saved {
    fn default() -> Self {
        Self { local_on: true, global_on: false, media: true, local: BTreeMap::new(), global: BTreeMap::new() }
    }
}
impl Saved {
    fn key(&self, scope: HotkeyScope, row: &Row) -> String {
        let (own, usual) = match scope {
            HotkeyScope::Local => (&self.local, row.2),
            HotkeyScope::Global => (&self.global, row.3),
        };
        own.get(row.0).cloned().unwrap_or_else(|| match (scope, lx_contract::MAC) {
            // The command key in the window. With M it makes the window small, as in every program.
            (HotkeyScope::Local, true) => usual.replace("ctrl+m", "").replace("ctrl+", "win+"),
            _ => usual.into(),
        })
    }
    fn put(&mut self, scope: HotkeyScope, action: &str, key: &str) {
        match scope {
            HotkeyScope::Local => &mut self.local,
            HotkeyScope::Global => &mut self.global,
        }
        .insert(action.into(), key.into());
    }
}

pub(super) struct Hotkeys {
    saved: Saved,
    taken: Vec<String>,
    list: Shared<HotkeyDto>,
}

impl Hotkeys {
    pub fn open(db: Option<&Store>) -> Self {
        let saved = db.and_then(|db| db.get(PREF)).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let mut own = Self { saved, taken: vec![], list: Default::default() };
        own.build();
        own
    }
    fn build(&mut self) {
        self.list = Arc::new(rows().map(|(group, row)| HotkeyDto {
            action: row.0.into(),
            name: row.1.into(),
            group: group.into(),
            local: self.saved.key(HotkeyScope::Local, row),
            global: self.saved.key(HotkeyScope::Global, row),
            taken: self.taken.iter().any(|a| a == row.0),
        }).collect());
    }
    pub fn dto(&self) -> HotkeysDto {
        HotkeysDto { local_on: self.saved.local_on, global_on: self.saved.global_on, media: self.saved.media, list: self.list.clone() }
    }
    pub fn stored(&self) -> String {
        serde_json::to_string(&self.saved).unwrap_or_default()
    }

    /// What to tell the user. `Press` is up to the caller.
    pub fn apply(&mut self, action: &HotkeyAction) -> Result<Option<String>, String> {
        let mut news = None;
        match action {
            HotkeyAction::Set { scope, action, key } => {
                let own = row(action)?;
                let key = if key.trim().is_empty() { String::new() } else { tidy_hotkey(key)? };
                if *scope == HotkeyScope::Global && !key.is_empty() && hotkey_too_plain(&key) {
                    return Err(format!("「{}」在其他程序里要用来打字，全局快捷键请加上 {}", hotkey_label(&key), if lx_contract::MAC { "⌘、⌃ 或 ⌥" } else { "Ctrl、Alt 或 Win" }));
                }
                // A key does one thing, wherever it is pressed.
                if !key.is_empty() {
                    for (_, other) in rows() {
                        for place in [HotkeyScope::Local, HotkeyScope::Global] {
                            if (other.0 != own.0 || place != *scope) && self.saved.key(place, other) == key {
                                self.saved.put(place, other.0, "");
                                if other.0 != own.0 {
                                    news = Some(format!("{} 原来用于「{}」，现已改为「{}」", hotkey_label(&key), other.1, own.1));
                                }
                            }
                        }
                    }
                }
                self.saved.put(*scope, own.0, &key);
            }
            HotkeyAction::Enable { scope: HotkeyScope::Local, on } => self.saved.local_on = *on,
            HotkeyAction::Enable { scope: HotkeyScope::Global, on } => self.saved.global_on = *on,
            HotkeyAction::Media { on } => self.saved.media = *on,
            HotkeyAction::Reset => self.saved = Saved::default(),
            HotkeyAction::Taken { actions } => self.taken = actions.clone(),
            HotkeyAction::Press { action } => return row(action).map(|_| None),
        }
        if !self.saved.global_on {
            self.taken.clear();
        }
        self.build();
        Ok(news)
    }
}

#[test]
fn a_key_does_one_thing() {
    let mut keys = Hotkeys::open(None);
    let key = |k: &Hotkeys, action: &str| k.list.iter().find(|h| h.action == action).map(|h| (h.local.clone(), h.global.clone())).unwrap();
    let set = |scope, action: &str, key: &str| HotkeyAction::Set { scope, action: action.into(), key: key.into() };
    assert_eq!(key(&keys, "next"), ("ctrl+right".into(), "ctrl+alt+right".into()));
    let news = keys.apply(&set(HotkeyScope::Local, "mute", "CTRL+Right")).unwrap().unwrap();
    assert!(news.contains("下一首") && news.contains("静音"), "{news}");
    assert_eq!((key(&keys, "next").0, key(&keys, "mute").0), (String::new(), "ctrl+right".into()));
    // The same key in the other scope moves there.
    assert!(keys.apply(&set(HotkeyScope::Global, "mute", "ctrl+right")).unwrap().is_none());
    assert_eq!(key(&keys, "mute"), (String::new(), "ctrl+right".into()));
    assert!(keys.apply(&set(HotkeyScope::Global, "mute", "m")).is_err());
    assert!(keys.apply(&set(HotkeyScope::Local, "nothing", "m")).is_err());
    let saved: Saved = serde_json::from_str(&keys.stored()).unwrap();
    assert_eq!((saved.key(HotkeyScope::Global, row("mute").unwrap()), saved.key(HotkeyScope::Local, row("prev").unwrap())), ("ctrl+right".into(), "ctrl+left".into()));
    keys.apply(&HotkeyAction::Reset).unwrap();
    assert_eq!(key(&keys, "next").0, "ctrl+right");
    // No key is given out twice.
    let mut all: Vec<_> = keys.list.iter().flat_map(|h| [h.local.clone(), h.global.clone()]).filter(|k| !k.is_empty()).collect();
    let count = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), count);
    assert!(all.iter().all(|k| tidy_hotkey(k).as_deref() == Ok(k)));
}
