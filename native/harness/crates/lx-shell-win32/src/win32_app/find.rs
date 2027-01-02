//! Fields in the page that find while one types: one for the list on the page, one for the player's list, one for the plugins. A real box
//! for text lies over the one that is typed into, so there is only ever one.
use super::*;
use kit::{Pane, BODY, LEFT, SMALL};
use windows_sys::Win32::UI::{Controls::EM_SETSEL, Input::KeyboardAndMouse::{GetFocus, SetFocus}};

pub(super) const TIMER: usize = 10;
pub(super) const ID: usize = 203;
/// The page drew no field to type into any more. Said as if by the box.
pub(super) const GONE: u32 = 0x7f00;
const PAUSE: u32 = 160;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Where {
    List,
    Queue,
    Settings,
    Plugins,
}
#[derive(Default)]
pub(super) struct Find {
    open: Option<Where>,
    /// Where the box lies.
    at: RECT,
    drawn: bool,
    /// The list that was on the page when the typing began. The words are for no other.
    list: String,
}
thread_local! {
    static EDIT: std::cell::Cell<HWND> = const { std::cell::Cell::new(null_mut()) };
    static USUAL: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

fn label(to: Where) -> &'static str {
    match to {
        Where::List => "筛选歌曲",
        Where::Queue => "搜索播放列表",
        Where::Settings => "搜索设置",
        Where::Plugins => "查找插件",
    }
}
/// `words` are what is looked for now.
pub(super) unsafe fn field(p: &mut Pane, r: RECT, to: Where, words: &str) {
    if !own::drawn(&r, label(to)) {
        return;
    }
    let th = p.th;
    // A box of Windows knows nothing of the edge of a page that scrolls.
    let whole = to != Where::List || r.top >= p.area.top && r.bottom <= p.area.bottom;
    let typing = p.st.find.open == Some(to) && whole;
    p.fill(r, 99, Some(argb(&field_color(th), 255)), typing.then(|| argb(&th.accent, 160)));
    let middle = (r.top + r.bottom) as f32 / 2.;
    if !p.g.is_null() {
        draw_apple_icon(p.g, (r.left + p.px(15)) as f32, middle, p.px(11) as f32, AppleIcon::Search, argb(&th.text_muted, 255));
    }
    let edit = EDIT.get();
    let filled = if typing { GetWindowTextLengthW(edit) > 0 } else { !words.is_empty() };
    let high = p.px(20);
    let text = rc(r.left + p.px(27), (r.top + r.bottom - high) / 2, r.right - r.left - p.px(if filled { 57 } else { 38 }), high);
    p.hit(r, HitAction::Later(PostAction::Find(to)));
    if typing {
        let find = &mut p.st.find;
        find.drawn = true;
        let same = |a: &RECT, b: &RECT| (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom);
        if !same(&find.at, &text) {
            find.at = text;
            MoveWindow(edit, text.left, text.top, text.right - text.left, high, 1);
            ShowWindow(edit, SW_SHOW);
        }
    } else if words.is_empty() {
        p.text(SMALL, text, label(to), &th.text_muted, LEFT);
    } else {
        p.plain(BODY, text, words, &th.text_primary, LEFT);
    }
    if filled {
        let cross = rc(r.right - p.px(28), r.top, p.px(28), r.bottom - r.top);
        if own::drawn(&cross, "清空") && !p.g.is_null() {
            let ink = if p.over(&cross) { &th.text_primary } else { &th.text_muted };
            draw_apple_icon(p.g, (cross.left + p.px(13)) as f32, middle, p.px(11) as f32, AppleIcon::Remove, argb(ink, 255));
        }
        p.hint(cross, "清空");
        p.hit(cross, HitAction::Later(PostAction::FindAll(to)));
    }
}
/// Before and after a picture of the window.
pub(super) fn begin(st: &mut UiState, list: &str) {
    st.find.drawn = false;
    if !["settings", "lyrics"].contains(&st.page.as_str()) {
        st.settings_find.clear();
    }
    if st.find.open == Some(Where::List) && st.find.list != list {
        st.find.open = None;
    }
}
pub(super) unsafe fn finish(h: HWND, st: &mut UiState) {
    if !st.find.drawn && !EDIT.get().is_null() && IsWindowVisible(EDIT.get()) != 0 {
        PostMessageW(h, WM_COMMAND, ID | (GONE as usize) << 16, 0);
    }
}
pub(super) unsafe fn font(font: HFONT) {
    if !EDIT.get().is_null() {
        SendMessageW(EDIT.get(), WM_SETFONT, font as usize, 1);
    }
}
pub(super) unsafe fn colours() {
    if !EDIT.get().is_null() {
        InvalidateRect(EDIT.get(), null(), 1);
    }
}

unsafe fn with<T>(f: impl FnOnce(&mut UiState) -> T) -> Option<T> {
    STATE.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}
/// The cursor goes into the field, which begins with what is looked for now or, with `all`, empty.
pub(super) unsafe fn open(h: HWND, to: Where, all: bool) {
    if EDIT.get().is_null() {
        let style = WS_CHILD | ES_AUTOHSCROLL as u32;
        let edit = CreateWindowExW(0, wide("EDIT").as_ptr(), wide("").as_ptr(), style, 0, 0, 10, 10, h, ID as HMENU, GetModuleHandleW(null()), null());
        if edit.is_null() {
            return;
        }
        USUAL.set(SetWindowLongPtrW(edit, GWLP_WNDPROC, keys as *const () as isize));
        EDIT.set(edit);
        if let Some(f) = with(|st| st.fonts[BODY]) {
            font(f);
        }
    }
    let edit = EDIT.get();
    let words = with(|st| {
        let list = st.kernel.lock().unwrap().snapshot("").active_playlist_id.clone();
        st.find = Find { open: Some(to), list, ..Default::default() };
        match to {
            _ if all => String::new(),
            Where::List => st.kernel.lock().unwrap().snapshot("").playlist_filter.clone(),
            Where::Queue => st.queue.find.clone(),
            Where::Settings => st.settings_find.clone(),
            Where::Plugins => st.plugin_query.clone(),
        }
    });
    let Some(words) = words else { return };
    SetWindowTextW(edit, wide(&words).as_ptr());
    if all {
        look(h);
    }
    KillTimer(h, TIMER);
    // Drawing puts the box in its place.
    InvalidateRect(h, null(), 0);
    UpdateWindow(h);
    SetFocus(edit);
    SendMessageW(edit, EM_SETSEL, words.encode_utf16().count(), -1);
}
/// Something was typed, or the cursor went elsewhere.
pub(super) unsafe fn told(h: HWND, what: u32) {
    match what {
        EN_CHANGE if GetFocus() == EDIT.get() => {
            SetTimer(h, TIMER, PAUSE, None);
            // For the cross.
            InvalidateRect(h, null(), 0);
        }
        EN_KILLFOCUS | GONE => {
            if KillTimer(h, TIMER) != 0 {
                look(h);
            }
            with(|st| st.find.open = None);
            if GetFocus() == EDIT.get() {
                SetFocus(h);
            }
            ShowWindow(EDIT.get(), SW_HIDE);
            InvalidateRect(h, null(), 0);
        }
        _ => {}
    }
}
/// The mouse was pressed somewhere in the window, but not in the box.
pub(super) unsafe fn elsewhere(h: HWND) {
    if !EDIT.get().is_null() && GetFocus() == EDIT.get() {
        SetFocus(h);
    }
}
/// Looks for what is in the box.
pub(super) unsafe fn look(h: HWND) {
    KillTimer(h, TIMER);
    let words = get_search_text(EDIT.get()).trim().to_owned();
    with(|st| match st.find.open {
        Some(Where::List) => {
            let mut k = st.kernel.lock().unwrap();
            if k.snapshot("").playlist_filter != words {
                st.scroll_y = 0;
                if let Err(e) = k.execute(KernelCommand::FilterCurrentPlaylist { keyword: words }) {
                    k.set_notice(e);
                }
            }
        }
        Some(Where::Queue) => st.queue.look_for(words),
        Some(Where::Settings) => {
            if st.settings_find != words {
                (st.settings_find, st.scroll_y) = (words, 0);
            }
        }
        Some(Where::Plugins) if st.plugin_query != words => (st.plugin_query, st.scroll_y) = (words, 0),
        Some(Where::Plugins) => {}
        None => {}
    });
    InvalidateRect(h, null(), 0);
}
unsafe extern "system" fn keys(edit: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let h = GetParent(edit);
    match (msg, w) {
        _ if search::usual_key(edit, msg, w) => return 0,
        (WM_KEYDOWN, 13) => {
            look(h);
            return 0;
        }
        (WM_KEYDOWN, 27) => {
            if GetWindowTextLengthW(edit) > 0 {
                SetWindowTextW(edit, [0].as_ptr());
                look(h);
            } else {
                SetFocus(h);
            }
            return 0;
        }
        // A box of one line beeps at these.
        (WM_CHAR, 13 | 27) => return 0,
        _ => {}
    }
    let usual: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = std::mem::transmute(USUAL.get());
    let done = CallWindowProcW(Some(usual), edit, msg, w, l);
    if msg == WM_PAINT {
        if let Some(to) = STATE.with(|c| c.try_borrow().ok()?.as_ref()?.find.open) {
            search::hint(edit, label(to));
        }
    }
    done
}
