use super::*;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
pub(super) const EVENT: u32 = WM_APP + 5;
thread_local! {static ENABLED:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
thread_local! {static RESTART:std::cell::Cell<u32>=const{std::cell::Cell::new(0)};}
// Which icon the tray shows, if any.
thread_local! {static SONG:std::cell::RefCell<String>=const{std::cell::RefCell::new(String::new())};}
// Whether the tray does not know yet what plays.
thread_local! {static LATE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
thread_local! {static SHOWN:std::cell::Cell<&'static str>=const{std::cell::Cell::new("")};}
pub(super) unsafe fn icon(size: i32) -> HICON {
    drawn(include_bytes!("../../../../assets/icons/app.ico"), size)
}
unsafe fn drawn(ico: &[u8], size: i32) -> HICON {
    let entry = ico[6..]
        .as_chunks::<16>()
        .0
        .iter()
        .take(ico[4] as usize)
        // 0 stands for 256. Making a picture smaller looks better than making it larger.
        .min_by_key(|item| match (i32::from(item[0]) + 255) % 256 + 1 - size { d if d < 0 => -d * 4, d => d })
        .unwrap();
    let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
    let count = u32::from_le_bytes(entry[8..12].try_into().unwrap());
    let bytes = &ico[offset..offset + count as usize];
    CreateIconFromResourceEx(
        bytes.as_ptr(),
        count,
        1,
        0x30000,
        size,
        size,
        LR_DEFAULTCOLOR,
    )
}
fn wanted() -> &'static str {
    let choice = picked::state().map(|s| s.options.tray_icon.clone()).unwrap_or_default();
    match choice.as_str() {
        "auto" if themes::system_dark(true) => "white",
        "auto" | "black" => "black",
        "white" => "white",
        "origin" => "origin",
        _ => "app",
    }
}
fn tray_file(name: &str, size: i32) -> Option<&'static [u8]> {
    macro_rules! pair {
        ($file:literal) => {
            if size > 16 { &include_bytes!(concat!("../../../../../../src/static/images/tray/", $file, "@2x.ico"))[..] } else { &include_bytes!(concat!("../../../../../../src/static/images/tray/", $file, ".ico"))[..] }
        };
    }
    Some(match name {
        "white" => include_bytes!("../../../../assets/icons/tray-white.ico"),
        "black" => include_bytes!("../../../../assets/icons/tray-black.ico"),
        "origin" => pair!("tray_origin"),
        _ => return None,
    })
}
unsafe fn small(name: &str) -> HICON {
    let size = GetSystemMetrics(SM_CXSMICON);
    tray_file(name, size).map_or_else(|| icon(size), |file| drawn(file, size))
}
/// What plays, for the window, the taskbar and the tray.
fn song(snap: &KernelSnapshot) -> String {
    let words = snap.playback.current_track.as_ref().filter(|t| !t.title.is_empty()).map(|t| {
        let artist = if t.artist == "未知歌手" { "" } else { &t.artist };
        [&t.title, artist].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" - ")
    });
    words.unwrap_or_else(|| "LX Music".into())
}
/// The icon also stays while the window is open.
fn always() -> bool {
    ENABLED.get() && picked::state().is_some_and(|s| s.options.tray_always)
}
/// Another icon was chosen, the taskbar changed between light and dark, or another song plays.
pub(super) unsafe fn look(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let song = song(&snap);
    let new = SONG.with_borrow(|old| *old != song);
    if new {
        SetWindowTextW(h, wide(&song).as_ptr());
        SONG.set(song);
        LATE.set(true);
    }
    if IsWindowVisible(h) != 0 && always() != (RESTART.get() != 0) {
        // A taskbar that is not there yet is asked again.
        if always() { _ = add(h) } else { remove(h) }
        return;
    }
    let name = wanted();
    if RESTART.get() == 0 || SHOWN.get() == name && !LATE.get() {
        return;
    }
    let mut data = descriptor(h);
    data.uFlags = NIF_ICON | NIF_TIP;
    data.hIcon = small(name);
    data.szTip = tip();
    if Shell_NotifyIconW(NIM_MODIFY, &data) != 0 {
        SHOWN.set(name);
        LATE.set(false);
    }
    DestroyIcon(data.hIcon);
}
fn tip() -> [u16; 128] {
    let mut out = [0; 128];
    SONG.with_borrow(|song| {
        let song = if song.is_empty() { "LX Music" } else { song };
        // Never half a letter.
        let mut at = 0;
        for c in song.chars().take_while(|c| { at += c.len_utf16(); at < 128 }) {
            let from = out.iter().position(|c| *c == 0).unwrap_or(0);
            c.encode_utf16(&mut out[from..]);
        }
    });
    out
}
fn descriptor(h: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        ..Default::default()
    }
}
/// The window goes, the icon stays.
pub(super) unsafe fn hide(h: HWND) -> Result<(), String> {
    if RESTART.get() == 0 {
        add(h)?;
    }
    ShowWindow(h, SW_HIDE);
    Result::Ok(())
}
unsafe fn add(h: HWND) -> Result<(), String> {
    let mut data = descriptor(h);
    data.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON;
    data.uCallbackMessage = EVENT;
    let name = wanted();
    data.hIcon = small(name);
    data.szTip = tip();
    RESTART.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    // Windows also says that the taskbar is new when it kept the icon, then there is nothing to add.
    let shown = RESTART.get() != 0 && (Shell_NotifyIconW(NIM_ADD, &data) != 0 || Shell_NotifyIconW(NIM_MODIFY, &data) != 0);
    DestroyIcon(data.hIcon);
    if !shown {
        RESTART.set(0);
        return Err("系统托盘不可用".into());
    }
    SHOWN.set(name);
    LATE.set(false);
    Result::Ok(())
}
pub(super) fn restart(msg: u32) -> bool {
    msg != 0 && msg == RESTART.get()
}
pub(super) unsafe fn remove(h: HWND) {
    Shell_NotifyIconW(NIM_DELETE, &descriptor(h));
    RESTART.set(0);
}
/// The taskbar began anew and lost the icon.
pub(super) unsafe fn again(h: HWND) {
    RESTART.set(0);
    if IsWindowVisible(h) == 0 && add(h).is_err() {
        show(h);
    }
    look(h);
}
pub(super) unsafe fn show(h: HWND) {
    if !always() {
        remove(h);
    }
    ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
    SetForegroundWindow(h);
}
/// Asked for from another program. Windows may refuse to give it the keyboard, then it is at least on top.
pub(super) unsafe fn raise(h: HWND) {
    show(h);
    if GetForegroundWindow() != h {
        for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
            SetWindowPos(h, place, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}
// The page in a browser is used instead of the window.
thread_local! {static BROWSER:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub(super) unsafe fn in_browser(h: HWND) {
    BROWSER.set(true);
    page(h);
}
/// Opens the page in a browser, or the window when there is no page.
unsafe fn page(h: HWND) {
    match STATE.with(|c| c.borrow().as_ref().and_then(|st| st.web_url.clone())) {
        Some(url) => run_post_action(h, PostAction::OpenUrl(url)),
        None => show(h),
    }
}
/// Somebody wants to see the player.
pub(super) unsafe fn come(h: HWND) {
    if BROWSER.get() && IsWindowVisible(h) == 0 { page(h) } else { show(h) }
}
thread_local! {static QUIT:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
/// Ends the program, whatever closing the window does.
pub(super) unsafe fn quit(h: HWND) {
    QUIT.set(true);
    PostMessageW(h, WM_CLOSE, 0, 0);
}
/// The window is being closed. Whether it only went to the tray.
pub(super) unsafe fn stays(h: HWND) -> bool {
    let wanted = !QUIT.get() && ENABLED.get() && picked::state().is_some_and(|s| s.options.close_to_tray);
    wanted && hide(h).is_ok()
}
/// Writes down where the window is.
pub(super) unsafe fn place(h: HWND) {
    let mut now = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..std::mem::zeroed() };
    let Some(snap) = picked::state() else { return };
    if GetWindowPlacement(h, &mut now) == 0 {
        return;
    }
    let r = now.rcNormalPosition;
    let large = now.showCmd == SW_SHOWMAXIMIZED as u32 || (now.showCmd == SW_SHOWMINIMIZED as u32 && now.flags & WPF_RESTORETOMAXIMIZED != 0);
    let new = [r.left, r.top, r.right - r.left, r.bottom - r.top, large as i32];
    if snap.options.window != Some(new) {
        run(h, options(serde_json::json!({ "window": new })));
    }
}
/// The size and place of the last time, unless no screen shows it any more.
pub(super) unsafe fn put_back(h: HWND, place: Option<[i32; 5]>, hidden: bool) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
    let Some([x, y, w, height, large]) = place else { return false };
    // The title bar has to be within reach.
    let bar = rc(x + 40, y + 8, w - 80, 20);
    if MonitorFromRect(&bar, MONITOR_DEFAULTTONULL).is_null() {
        return false;
    }
    let to = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        showCmd: if hidden { SW_HIDE } else if large != 0 { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL } as u32,
        rcNormalPosition: rc(x, y, w, height),
        ..std::mem::zeroed()
    };
    SetWindowPlacement(h, &to) != 0
}
pub(super) fn options(settings: serde_json::Value) -> KernelCommand {
    KernelCommand::Options { action: lx_contract::OptionsAction::Set { settings } }
}

pub(super) fn enabled(snap: &KernelSnapshot, id: &str) -> bool {
    snap.plugins
        .iter()
        .any(|p| p.enabled && p.manifest.id == id)
}
pub(super) unsafe fn sync(h: HWND, on: bool) {
    if ENABLED.replace(on) == on {
        return;
    }
    if !on && RESTART.get() != 0 {
        if IsWindowVisible(h) != 0 { remove(h) } else { show(h) }
    }
}
/// Shows a menu of plain entries; an empty one is a rule. The number of the chosen one, 0 for none.
pub(super) unsafe fn menu(h: HWND, labels: &[String]) -> usize {
    menu_by(h, labels, popup::show)
}
unsafe fn menu_by(h: HWND, labels: &[String], show: unsafe fn(HWND, Vec<popup::Row>) -> usize) -> usize {
    let _in = own::inside(&["菜单"]);
    let rows = labels.iter().enumerate().filter(|(_, label)| !own::hidden(label)).map(|(i, label)| {
        let what = if label.is_empty() { popup::What::Line } else { popup::What::Do(i + 1) };
        let mut row = popup::Row::new(label.trim_start_matches(['✓', ' ']), what);
        row.mark = (label.starts_with(['✓', ' '])).then(|| label.starts_with('✓'));
        row
    });
    let id = show(h, rows.collect());
    PostMessageW(h, WM_NULL, 0, 0);
    id
}
/// An entry of a menu. Nested ones open to the side.
pub(super) enum Item {
    Line,
    /// Only to be read.
    Note(String),
    /// What the menu is about: title, below it, cover, and which colours stand in for one.
    Head(String, String, String, usize),
    Do(String, HitAction),
    /// With a mark in front when it is on.
    Mark(String, bool, HitAction),
    /// The name of a list, never taken for a command.
    List(String, HitAction),
    /// One with a mark when the song is in it.
    Kept(String, bool, HitAction),
    Sub(String, Vec<Item>),
}
pub(super) fn rows(items: Vec<Item>, actions: &mut Vec<HitAction>) -> Vec<popup::Row> {
    use popup::{Row, What};
    fn number(actions: &mut Vec<HitAction>, action: HitAction) -> What {
        actions.push(action);
        What::Do(actions.len())
    }
    let mut out = Vec::new();
    for item in items {
        out.push(match item {
            Item::Line => Row::new("", What::Line),
            Item::Note(text) => Row::new(&text, What::Note),
            Item::Head(title, note, cover, seed) => Row::new(&title, What::Head(note, cover, seed)),
            Item::Do(label, action) => Row::new(&label, number(actions, action)),
            Item::Mark(label, on, action) => Row { mark: Some(on), ..Row::new(&label, number(actions, action)) },
            Item::List(label, action) => Row { icon: popup::songs(), risky: false, ..Row::new(&label, number(actions, action)) },
            Item::Kept(label, on, action) => Row { mark: Some(on), icon: popup::songs(), risky: false, ..Row::new(&label, number(actions, action)) },
            Item::Sub(label, items) => {
                let inner = rows(items, actions);
                Row::new(&label, What::Sub(inner))
            }
        });
    }
    out
}
/// Shows a menu at the mouse and does what was chosen. False when nothing was.
pub(super) unsafe fn choose(h: HWND, items: Vec<Item>) -> bool {
    choose_about(h, items, "", own::About::default())
}
/// The same for songs (`kind` is `song`) or a list of them (`list`), where plugins may have entries of their own.
pub(super) unsafe fn choose_about(h: HWND, items: Vec<Item>, kind: &str, about: own::About) -> bool {
    let _in = own::menu_place(kind);
    let items = own::menu(items, kind, about);
    let mut actions = Vec::new();
    let rows = rows(items, &mut actions);
    let id = popup::show(h, rows);
    PostMessageW(h, WM_NULL, 0, 0);
    if id == 0 || id > actions.len() {
        return false;
    }
    act(h, actions.swap_remove(id - 1));
    true
}
/// Actions a menu can have.
pub(super) unsafe fn act(h: HWND, action: HitAction) {
    match action {
        HitAction::Run(cmd) => run(h, cmd),
        HitAction::Later(next) => run_post_action(h, next),
        HitAction::RunOn(cmd, page) => {
            STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() { run_on(st, cmd, page) });
            InvalidateRect(h, null(), 0);
        }
        HitAction::SwitchPage(page) => {
            STATE.with(|c| if let Some(st) = c.borrow_mut().as_mut() { (st.page, st.scroll_y) = (page, 0) });
            InvalidateRect(h, null(), 0);
        }
        _ => debug_assert!(false, "not for menus"),
    }
}
pub(super) fn kernel() -> Option<Arc<Mutex<Kernel>>> {
    STATE.with(|cell| Some(cell.try_borrow().ok()?.as_ref()?.kernel.clone()))
}
pub(super) unsafe fn run(h: HWND, cmd: KernelCommand) {
    if let Some(k) = kernel() {
        let mut k = k.lock().unwrap();
        if let Err(e) = k.execute(cmd) {
            k.set_notice(e);
        }
    }
    InvalidateRect(h, null(), 0);
}
pub(super) unsafe fn control(h: HWND, id: usize) {
    if !ENABLED.get() {
        return;
    }
    match id {
        1 => run(h, KernelCommand::TogglePlay),
        2 => run(h, KernelCommand::PrevTrack),
        3 => run(h, KernelCommand::NextTrack),
        4 => run(h, KernelCommand::ToggleDesktopLyrics),
        5 => show(h),
        6 => page(h),
        7 => quit(h),
        _ => {}
    }
}
pub(super) unsafe fn clicked(h: HWND, msg: u32) {
    match msg {
        WM_LBUTTONUP => come(h),
        WM_RBUTTONUP => control(
            h,
            menu_by(
                h,
                &[
                    "播放 / 暂停",
                    "上一首",
                    "下一首",
                    "桌面歌词",
                    "打开应用窗口",
                    "在浏览器中打开",
                    "退出",
                ]
                .map(String::from),
                popup::show_outside,
            ),
        ),
        _ => {}
    }
}
pub(super) unsafe fn track_menu(h: HWND, x: i32, y: i32) {
    if queue::menu(h, x, y) || hub::right_click(h, x, y) || stage::right_click(h, x, y) {
        return;
    }
    let modes = STATE.with(|c| {
        let mut c = c.try_borrow_mut().ok()?;
        let st = c.as_mut()?;
        st.popover_anchor = st.hits.iter().rev().find_map(|hit| if let HitAction::NextMode(r) = hit.action { pt_in(&r, x, y).then_some(r) } else { None })?;
        st.popover = ActivePopover::Mode;
        Some(())
    });
    if modes.is_some() {
        InvalidateRect(h, null(), 0);
        return;
    }
    let list = STATE.with(|c| {
        c.try_borrow()
            .ok()?
            .as_ref()?
            .hits
            .iter()
            .rev()
            .find_map(|hit| {
                if let HitAction::OpenPlaylist(id) = &hit.action {
                    if pt_in(&hit.rect, x, y) {
                        return Some(id.clone());
                    }
                }
                None
            })
    });
    if let Some(list) = list {
        lists::menu(h, &list);
        return;
    }
    let id = STATE.with(|c| {
        let cell = c.try_borrow().ok()?;
        let hits = &cell.as_ref()?.hits;
        // The button over the songs is not one of them.
        if hits.iter().rev().find(|hit| pt_in(&hit.rect, x, y)).is_some_and(|hit| matches!(hit.action, HitAction::Later(PostAction::Locate))) {
            return None;
        }
        hits.iter().rev().find_map(|hit| match &hit.action {
            HitAction::PlayTrack(id) if pt_in(&hit.rect, x, y) => Some(id.clone()),
            _ => None,
        })
    });
    let (Some(id), Some(snap)) = (id, picked::state()) else { return };
    let ids = picked::under(&id, &snap);
    let about = own::About { tracks: ids.clone(), ..Default::default() };
    choose_about(h, picked::menu(&snap, ids), "song", about);
}
pub(super) unsafe fn copy(h: HWND, text: &str) -> bool {
    use windows_sys::Win32::System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
    };
    let text = wide(text);
    if OpenClipboard(h) == 0 {
        return false;
    }
    EmptyClipboard();
    let mut ok = false;
    let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2);
    if !memory.is_null() {
        let target = GlobalLock(memory) as *mut u16;
        if !target.is_null() {
            std::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len());
            GlobalUnlock(memory);
            // 13 is CF_UNICODETEXT. The clipboard owns the memory from here on.
            ok = !SetClipboardData(13, memory).is_null();
        }
    }
    CloseClipboard();
    ok
}
#[test]
fn every_icon_opens() {
    for name in ["app", "origin", "white", "black"] {
        for size in [16, 20, 24, 32] {
            let file = tray_file(name, size);
            unsafe {
                let icon = file.map_or_else(|| icon(size), |f| drawn(f, size));
                assert!(!icon.is_null(), "{name} {size}");
                DestroyIcon(icon);
            }
        }
    }
}
