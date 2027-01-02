//! Keyboard shortcuts: in the window, in every program, and choosing them in the settings.
use super::*;
use lx_contract::{memo::Shared, HotkeyAction, HotkeyDto, HotkeyScope};
use std::cell::{Cell, RefCell};
use windows_sys::Win32::UI::Controls::EM_SETSEL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub(super) const ID: &str = "integration.tray-hotkeys";

/// Actions with the keys the system should know, and whether it knows them.
type Wanted = Vec<(String, String)>;
thread_local! {
    static WANTED: RefCell<Wanted> = const { RefCell::new(Vec::new()) };
    /// The list `WANTED` was made from, to notice a new one without comparing it.
    static SEEN: RefCell<Option<(bool, bool, Shared<HotkeyDto>)>> = const { RefCell::new(None) };
    static RECORDING: RefCell<Option<(HotkeyScope, String)>> = const { RefCell::new(None) };
    static LOCAL: Cell<bool> = const { Cell::new(false) };
}

const MEDIA: [(&str, u16); 3] = [("toggle-play", VK_MEDIA_PLAY_PAUSE), ("prev", VK_MEDIA_PREV_TRACK), ("next", VK_MEDIA_NEXT_TRACK)];
const NAMED: [(&str, u16); 36] = [
    ("space", VK_SPACE), ("left", VK_LEFT), ("right", VK_RIGHT), ("up", VK_UP), ("down", VK_DOWN), ("enter", VK_RETURN), ("tab", VK_TAB),
    ("home", VK_HOME), ("end", VK_END), ("pageup", VK_PRIOR), ("pagedown", VK_NEXT), ("insert", VK_INSERT), ("delete", VK_DELETE), ("backspace", VK_BACK),
    ("numadd", VK_ADD), ("numsub", VK_SUBTRACT), ("nummul", VK_MULTIPLY), ("numdiv", VK_DIVIDE), ("numdot", VK_DECIMAL),
    ("mediaplay", VK_MEDIA_PLAY_PAUSE), ("medianext", VK_MEDIA_NEXT_TRACK), ("mediaprev", VK_MEDIA_PREV_TRACK), ("mediastop", VK_MEDIA_STOP), ("pause", VK_PAUSE),
    ("-", VK_OEM_MINUS), ("=", VK_OEM_PLUS), ("[", VK_OEM_4), ("]", VK_OEM_6), (";", VK_OEM_1), ("'", VK_OEM_7), (",", VK_OEM_COMMA), (".", VK_OEM_PERIOD), ("/", VK_OEM_2), ("\\", VK_OEM_5), ("`", VK_OEM_3),
    ("num0", VK_NUMPAD0),
];

fn code(key: &str) -> Option<u16> {
    if let Some((_, vk)) = NAMED.iter().find(|(name, _)| *name == key) {
        return Some(*vk);
    }
    let number = |head: &str| key.strip_prefix(head)?.parse::<u16>().ok();
    match key.as_bytes() {
        [c] if c.is_ascii_alphanumeric() => Some(c.to_ascii_uppercase().into()),
        _ => number("num").map(|n| VK_NUMPAD0 + n).or_else(|| number("f").map(|n| VK_F1 + n - 1)),
    }
}
fn name(vk: u16) -> Option<String> {
    if let Some((name, _)) = NAMED.iter().find(|(_, code)| *code == vk) {
        return Some(name.to_string());
    }
    match vk {
        0x30..=0x39 | 0x41..=0x5a => Some(char::from(vk as u8).to_ascii_lowercase().into()),
        VK_NUMPAD0..=VK_NUMPAD9 => Some(format!("num{}", vk - VK_NUMPAD0)),
        VK_F1..=VK_F24 => Some(format!("f{}", vk - VK_F1 + 1)),
        _ => None,
    }
}
/// The pressed key with what is held down, spelled as in the settings.
unsafe fn pressed(vk: u16) -> Option<String> {
    let mut text = String::new();
    for (keys, name) in [(&[VK_CONTROL][..], "ctrl+"), (&[VK_MENU], "alt+"), (&[VK_SHIFT], "shift+"), (&[VK_LWIN, VK_RWIN], "win+")] {
        if keys.iter().any(|k| GetKeyState(i32::from(*k)) < 0) {
            text += name;
        }
    }
    Some(text + &name(vk)?)
}

unsafe fn register(h: HWND, id: i32, key: &str, repeat: bool) -> bool {
    let (held, last) = key.rsplit_once('+').unwrap_or(("", key));
    let Some(vk) = code(last) else { return false };
    let held = held.split('+').fold(if repeat { 0 } else { MOD_NOREPEAT }, |all, m| all | match m {
        "ctrl" => MOD_CONTROL,
        "alt" => MOD_ALT,
        "shift" => MOD_SHIFT,
        "win" => MOD_WIN,
        _ => 0,
    });
    RegisterHotKey(h, id, held, vk.into()) != 0
}
/// Tells the system which keys are wanted, also while the window is hidden.
pub(super) unsafe fn follow(h: HWND, st: &mut UiState, snap: &KernelSnapshot) {
    let on = tray::enabled(snap, ID) && !st.is_screenshot;
    let keys = &snap.hotkeys;
    LOCAL.set(on && keys.local_on);
    // Pressing a key that is in use has to reach the settings.
    let free = on && RECORDING.with_borrow(Option::is_none);
    let (media, global) = (free && keys.media && !system::has_card(), free && keys.global_on);
    let same = SEEN.with_borrow(|s| s.as_ref().is_some_and(|(m, g, list)| (*m, *g) == (media, global) && Arc::ptr_eq(list, &keys.list)));
    if same {
        return;
    }
    SEEN.set(Some((media, global, keys.list.clone())));
    let mut wanted: Wanted = vec![];
    if media {
        wanted.extend(MEDIA.iter().map(|(action, vk)| (action.to_string(), name(*vk).unwrap_or_default())));
    }
    if global {
        wanted.extend(keys.list.iter().filter(|k| !k.global.is_empty()).map(|k| (k.action.clone(), k.global.clone())));
    }
    if WANTED.with_borrow(|old| *old == wanted) {
        return;
    }
    release(h);
    let mut taken = vec![];
    for (i, (action, key)) in wanted.iter().enumerate() {
        // The media keys are often in use by another player, which is no news.
        if !register(h, 100 + i as i32, key, lx_contract::hotkey_repeats(action)) && !key.starts_with("media") {
            taken.push(action.clone());
        }
    }
    WANTED.set(wanted);
    let known: Vec<&String> = keys.list.iter().filter(|k| k.taken).map(|k| &k.action).collect();
    if free && !taken.iter().eq(known) {
        let _ = st.kernel.lock().unwrap().execute(KernelCommand::Hotkeys { action: HotkeyAction::Taken { actions: taken } });
    }
}
pub(super) unsafe fn release(h: HWND) {
    let count = WANTED.take().len();
    for i in 0..count {
        UnregisterHotKey(h, 100 + i as i32);
    }
}
pub(super) unsafe fn everywhere(h: HWND, id: usize) {
    let action = WANTED.with_borrow(|w| id.checked_sub(100).and_then(|i| Some(w.get(i)?.0.clone())));
    if let Some(action) = action {
        act(h, &action);
    }
}

/// A key pressed in the window. Whether it was used.
pub(super) unsafe fn key(h: HWND, vk: u16, again: bool) -> bool {
    if let Some((scope, action)) = RECORDING.with_borrow(Clone::clone) {
        if [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN].contains(&vk) || again {
            return true;
        }
        let key = match pressed(vk) {
            _ if vk == VK_ESCAPE => {
                stop(h);
                return true;
            }
            Some(key) if key == "delete" || key == "backspace" => String::new(),
            Some(key) => key,
            None => return true,
        };
        stop(h);
        tray::run(h, KernelCommand::Hotkeys { action: HotkeyAction::Set { scope, action, key } });
        return true;
    }
    if !LOCAL.get() {
        return false;
    }
    let Some(key) = pressed(vk) else { return false };
    let action = SEEN.with_borrow(|s| s.as_ref().and_then(|s| Some(s.2.iter().find(|k| k.local == key)?.action.clone())));
    match action {
        Some(action) => {
            if !again || lx_contract::hotkey_repeats(&action) {
                act(h, &action);
            }
            true
        }
        None => false,
    }
}

unsafe fn act(h: HWND, action: &str) {
    match action {
        "min" => {
            ShowWindow(h, SW_MINIMIZE);
        }
        "toggle-min" if IsIconic(h) == 0 && IsWindowVisible(h) != 0 => {
            ShowWindow(h, SW_MINIMIZE);
        }
        "toggle-min" => tray::show(h),
        "toggle-hide" if IsIconic(h) == 0 && IsWindowVisible(h) != 0 => {
            if let Err(e) = tray::hide(h) {
                if let Some(k) = tray::kernel() {
                    k.lock().unwrap().set_notice(e);
                }
            }
        }
        "toggle-hide" => tray::show(h),
        "close" => tray::quit(h),
        "focus-search" => {
            tray::show(h);
            way::unfold(h);
            let edit = STATE.with(|c| c.try_borrow().ok()?.as_ref().map(|st| st.search_hwnd));
            if let Some(edit) = edit {
                SetFocus(edit);
                SendMessageW(edit, EM_SETSEL, 0, -1);
            }
        }
        "add-files" => run_post_action(h, PostAction::PickLocalAudio),
        "new-list" => {
            tray::show(h);
            lists::edit(h);
        }
        _ => tray::run(h, KernelCommand::Hotkeys { action: HotkeyAction::Press { action: action.into() } }),
    }
}

/// The next key pressed becomes the shortcut.
pub(super) unsafe fn record(h: HWND, scope: HotkeyScope, action: String) {
    RECORDING.set(Some((scope, action)));
    SetFocus(h);
    InvalidateRect(h, null(), 0);
}
pub(super) unsafe fn stop(h: HWND) {
    if RECORDING.take().is_some() {
        InvalidateRect(h, null(), 0);
    }
}
pub(super) fn recording(scope: HotkeyScope, action: &str) -> bool {
    RECORDING.with_borrow(|r| r.as_ref().is_some_and(|(s, a)| *s == scope && a == action))
}

#[test]
fn every_key_has_a_code_and_back() {
    for key in ["a", "0", "-", "f1", "f24", "num0", "num9", "left", "medianext", "numdot", "`"] {
        assert_eq!(lx_contract::tidy_hotkey(key).as_deref().ok(), Some(key));
        assert_eq!(code(key).and_then(name).as_deref(), Some(key));
    }
}
