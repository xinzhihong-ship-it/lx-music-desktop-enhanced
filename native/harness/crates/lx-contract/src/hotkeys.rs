//! Keyboard shortcuts, in the window and in every program.
use crate::memo::Shared;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeysDto {
    pub local_on: bool,
    pub global_on: bool,
    /// Play, previous and next of the keyboard.
    pub media: bool,
    pub list: Shared<HotkeyDto>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyDto {
    pub action: String,
    pub name: String,
    pub group: String,
    /// Such as `ctrl+alt+left`, empty for none.
    pub local: String,
    pub global: String,
    /// Another program has the global one.
    pub taken: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HotkeyScope {
    Local,
    Global,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum HotkeyAction {
    /// An empty key removes the shortcut.
    Set { scope: HotkeyScope, action: String, #[serde(default)] key: String },
    Enable { scope: HotkeyScope, on: bool },
    Media { on: bool },
    Reset,
    /// Does what the shortcut would do.
    Press { action: String },
    /// The window reports actions whose global shortcut the system refused.
    Taken { actions: Vec<String> },
}

/// This is a Mac. There the command key does what Ctrl does elsewhere. It is `win` here.
pub const MAC: bool = cfg!(target_os = "macos");
const MODIFIERS: [(&str, &str); 4] = if MAC { [("ctrl", "⌃"), ("alt", "⌥"), ("shift", "⇧"), ("win", "⌘")] } else { WORDS };
const WORDS: [(&str, &str); 4] = [("ctrl", "Ctrl"), ("alt", "Alt"), ("shift", "Shift"), ("win", "Win")];
const NAMED: [(&str, &str); 25] = [
    ("space", "空格"), ("left", "←"), ("right", "→"), ("up", "↑"), ("down", "↓"), ("enter", "回车"), ("tab", "Tab"),
    ("home", "Home"), ("end", "End"), ("pageup", "PgUp"), ("pagedown", "PgDn"), ("insert", "Insert"),
    ("delete", "Delete"), ("backspace", "Backspace"),
    ("num0", "小键盘 0"), ("numadd", "小键盘 +"), ("numsub", "小键盘 -"), ("nummul", "小键盘 *"), ("numdiv", "小键盘 /"), ("numdot", "小键盘 ."),
    ("mediaplay", "播放键"), ("medianext", "下一首键"), ("mediaprev", "上一首键"), ("mediastop", "停止键"), ("pause", "Pause"),
];

fn is_key(key: &str) -> bool {
    let number = |head: &str| key.strip_prefix(head).and_then(|n| n.parse::<u8>().ok().filter(|v| v.to_string() == n));
    (key.len() == 1 && key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-=[];',./\\`".contains(&b)))
        || number("f").is_some_and(|n| (1..=24).contains(&n))
        || number("num").is_some_and(|n| n <= 9)
        || NAMED.iter().any(|(name, _)| *name == key)
}

/// The usual spelling: small letters, modifiers in a fixed order, one key at the end.
pub fn tidy_hotkey(text: &str) -> Result<String, String> {
    let bad = || format!("快捷键「{text}」无效，写法如 ctrl+alt+left");
    let mut held = [false; 4];
    let mut key = None;
    for part in text.trim().to_lowercase().split('+').map(str::trim) {
        let part = match part {
            "mod" | "cmdorctrl" if MAC => "win",
            "control" | "mod" | "cmdorctrl" => "ctrl",
            "cmd" | "command" | "meta" => "win",
            "option" => "alt",
            "arrowleft" => "left",
            "arrowright" => "right",
            "arrowup" => "up",
            "arrowdown" => "down",
            "" => return Err(bad()),
            part => part,
        };
        if let Some(i) = MODIFIERS.iter().position(|(name, _)| *name == part) {
            held[i] = true;
        } else if key.is_none() && is_key(part) {
            key = Some(part.to_owned());
        } else {
            return Err(bad());
        }
    }
    let key = key.ok_or_else(bad)?;
    let mut parts: Vec<&str> = MODIFIERS.iter().zip(held).filter(|(_, on)| *on).map(|((name, _), _)| *name).collect();
    parts.push(&key);
    Ok(parts.join("+"))
}

/// Why this cannot be a shortcut for every program: it would take a key people type with.
pub fn hotkey_too_plain(key: &str) -> bool {
    let (held, last) = key.rsplit_once('+').unwrap_or(("", key));
    let function = last.len() > 1 && last.starts_with('f') || last.starts_with("media") || last == "pause";
    !function && !held.split('+').any(|m| m != "shift" && !m.is_empty())
}

/// Volume and position go on while the key is held.
pub fn hotkey_repeats(action: &str) -> bool {
    action.starts_with("volume-") || action.starts_with("seek-")
}

/// As written on the keys.
pub fn hotkey_label(key: &str) -> String {
    let name = |part: &str| {
        MODIFIERS.iter().chain(&NAMED).find(|(name, _)| *name == part).map_or_else(
            || part.strip_prefix("num").map_or_else(|| part.to_uppercase(), |n| format!("小键盘 {n}")),
            |(_, label)| label.to_string(),
        )
    };
    key.split('+').filter(|p| !p.is_empty()).map(name).collect::<Vec<_>>().join(" + ")
}

#[test]
fn keys_are_spelled_one_way() {
    assert_eq!(tidy_hotkey(" Shift+CTRL + ArrowLeft").unwrap(), "ctrl+shift+left");
    assert_eq!(tidy_hotkey("mod+alt+-").unwrap(), "ctrl+alt+-");
    for bad in ["", "ctrl", "ctrl+", "a+b", "f25", "f05", "num10", "ctrl+ä", "esc"] {
        assert!(tidy_hotkey(bad).is_err(), "{bad}");
    }
    assert_eq!(hotkey_label("ctrl+alt+left"), "Ctrl + Alt + ←");
    assert_eq!((hotkey_label("num7"), hotkey_label("shift+f5"), hotkey_label("")), ("小键盘 7".into(), "Shift + F5".into(), String::new()));
    let plain = ["a", "shift+a", "space", "num1"].map(hotkey_too_plain);
    let fine = ["f5", "ctrl+a", "win+shift+a", "medianext", "alt+f"].map(hotkey_too_plain);
    assert_eq!((plain, fine), ([true; 4], [false; 5]));
}
