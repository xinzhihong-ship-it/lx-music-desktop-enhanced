//! The search page, and the suggestions below the search box.
use super::*;
use kit::{Pane, Tone, BODY, CAPTION, HEADING, LEFT, RIGHT, SMALL};
use lx_contract::SearchAction;
use std::time::{Duration, Instant};

pub(super) const TIMER: usize = 7;
const PAUSE: u32 = 220;
const BOLD: usize = 2;

/// What the search box knows beyond its text.
#[derive(Default)]
pub(super) struct Entry {
    /// The suggestion picked with the arrow keys.
    pick: Option<usize>,
    /// Popular words are asked for once in a while, not with every picture.
    asked: Option<(String, Instant)>,
}

fn short(id: &str) -> &'static str {
    match id {
        "wy" => "网易云",
        "tx" => "QQ",
        "kg" => "酷狗",
        "kw" => "酷我",
        "mg" => "咪咕",
        "bili" => "B 站",
        "git" => "索引",
        "qs" => "汽水",
        _ => "聚合",
    }
}

// Match the content drawn below. Typing (or clearing the edit on another
// page) must not change which search results the window is showing.
pub(super) fn catalog_view(page: &str, query: &str, lists: bool) -> lx_contract::CatalogView {
    if page == "search" && (query.is_empty() || !lists) {
        lx_contract::CatalogView::Other
    } else {
        lx_contract::CatalogView::from_page(page)
    }
}

#[test]
fn catalog_view_only_resumes_visible_playlist_results() {
    use lx_contract::CatalogView::{Other, Plaza, Search};
    assert_eq!(catalog_view("search", "", true), Other);
    assert_eq!(catalog_view("search", "songs", false), Other);
    assert_eq!(catalog_view("home", "old", true), Other);
    assert_eq!(catalog_view("search", "old", true), Search);
    assert_eq!(catalog_view("songlist", "", false), Plaza);
}

pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    let query = p.st.last_query.clone();
    let lists = p.st.search_lists;
    let count = if lists { snap.search_songlists.len() } else { snap.tracks.len() };
    let note = match (query.is_empty(), snap.catalog_loading, count) {
        (true, ..) => String::new(),
        (_, true, _) => "正在搜索…".into(),
        (.., 0) => String::new(),
        _ => format!("{count}{} {}", if snap.search.more { "+" } else { "" }, if lists { "个歌单" } else { "首歌" }),
    };
    let title = if query.is_empty() { "搜索".to_string() } else { format!("“{query}”") };
    let row = p.header(&title, "");
    let th = p.th;
    let mut right = row.right;
    if !query.is_empty() && !lists && count > 0 && !snap.catalog_loading {
        let r = rc(right - p.px(92), row.top + p.px(3), p.px(92), p.px(28));
        p.button(r, "存为歌单", Tone::Soft, Some(HitAction::Run(KernelCommand::SaveCurrentToPlaylist { name: None })));
        right = p.play_all(r.left - p.px(8), row.top + p.px(3), "") - p.px(4);
    }
    if lists && !query.is_empty() {
        let v = &snap.search;
        let name = v.orders.iter().find(|o| o.id == v.order).map_or("", |o| o.name.as_str());
        let name = format!("{}  ▾", language::say(name));
        let wide = p.chip_width(&name);
        p.chip(right - wide, row.top + p.px(4), &name, !v.order.is_empty(), HitAction::Later(PostAction::SearchMenu));
        right -= wide + p.px(10);
    }
    p.text(CAPTION, rc(right - p.px(120), row.top, p.px(120), p.px(34)), &note, &th.text_muted, RIGHT);

    let (left, y) = (p.area.left, p.area.top);
    let platforms: Vec<_> = snap.platforms.iter().filter(|s| s.enabled).map(|s| (short(&s.id).to_string(), s.id == p.st.search_source, HitAction::SelectPlatform(s.id.clone()))).collect();
    p.segments(left, y, &platforms);
    let kinds = [("单曲".to_string(), !lists, HitAction::SetSearchType(false)), ("歌单".to_string(), lists, HitAction::SetSearchType(true))];
    let x = row.right - p.segments_width(&kinds);
    p.segments(x, y, &kinds);
    p.area.top = y + p.px(42);

    if query.is_empty() {
        words(&mut p, snap);
    } else if lists {
        playlists(p, snap);
    } else {
        tracks::render(p, snap);
    }
}

/// The orders of the playlists that were found.
pub(super) unsafe fn menu(h: HWND) {
    let Some(snap) = picked::state() else { return };
    let v = &snap.search;
    let item = |o: &lx_contract::PlazaTagDto| {
        let action = SearchAction::Order { order: o.id.clone() };
        tray::Item::Mark(o.name.clone(), o.id == v.order, HitAction::Run(KernelCommand::Search { action }))
    };
    tray::choose(h, v.orders.iter().map(item).collect());
}

unsafe fn playlists(mut p: Pane, snap: &KernelSnapshot) {
    let th = p.th;
    if snap.search_songlists.is_empty() {
        let r = rc(p.area.left, p.area.top + p.px(8), p.width(), p.px(28));
        let text = if snap.catalog_loading { "正在搜索歌单…" } else if snap.search.error.is_empty() { "没有找到相关歌单" } else { &snap.search.error };
        return p.text(SMALL, r, text, &th.text_secondary, LEFT);
    }
    let grid = kit::Grid::new(&p, snap.search_songlists.len()).lines(3);
    let tail = snap.search.more || snap.search.loading_more || !snap.search.error.is_empty();
    let y = p.scroll(grid.height + p.px(if tail { 48 } else { 12 })) + p.px(6);
    for (i, list) in snap.search_songlists.iter().enumerate() {
        let mut note = vec![short(&list.source).to_string()];
        if snap.search.order == "plays" && list.play_count > 0 {
            note.push(format!("{} 次播放", plaza::count(list.play_count)));
        } else if list.track_count > 0 {
            note.push(format!("{} 首", list.track_count));
        }
        note.extend(Some(list.author.clone()).filter(|a| !a.is_empty()));
        let r = grid.cell(&p, y, i);
        let open = |play| KernelCommand::OpenSonglist { source: list.source.clone(), name: list.name.clone(), playlist_id: list.id, play };
        p.tile(r, &list.cover, i, &list.name, &note.join(" · "), HitAction::RunOn(open(false), "library"));
        if p.visible(&r) {
            let top = r.top + r.right - r.left + p.px(45);
            p.text(CAPTION, rc(r.left, top, r.right - r.left, p.px(18)), &plaza::day(list), &p.th.text_muted, LEFT);
        }
        p.play_over(r, (r.right, r.top + r.right - r.left), open(true));
    }
    if tail {
        let r = rc(p.area.left, y + grid.height, p.width(), p.px(36));
        let text = tracks::more(&mut p, snap, &r);
        p.text(CAPTION, r, text, &th.text_muted, kit::CENTER);
    }
    p.end_scroll();
}

/// History and popular words, before anything was searched.
unsafe fn words(p: &mut Pane, snap: &KernelSnapshot) {
    let th = p.th;
    let source = p.st.search_source.clone();
    let stale = p.st.search_box.asked.as_ref().is_none_or(|(s, t)| *s != source || t.elapsed() > Duration::from_secs(60));
    if tray::enabled(snap, "library.hot-search") && snap.options.hot_search && stale && !p.st.is_screenshot {
        p.st.search_box.asked = Some((source.clone(), Instant::now()));
        let _ = p.st.kernel.lock().unwrap().execute(KernelCommand::Search { action: SearchAction::Hot { source } });
    }
    let width = p.width();
    let hot: &[_] = if snap.options.hot_search { &snap.search.hot } else { &[] };
    // Several platforms stand side by side, a single one fills two columns.
    let columns: Vec<(&str, usize, &[String])> = match hot {
        [one] => one.words.chunks(10).take(2).enumerate().map(|(i, w)| (if i == 0 { one.name.as_str() } else { "" }, i * 10, w)).collect(),
        many => many.iter().map(|h| (h.name.as_str(), 0, &h.words[..h.words.len().min(10)])).collect(),
    };
    let across = (width / p.px(190)).clamp(1, columns.len().max(1) as i32);
    let rows = (columns.len() as i32 + across - 1) / across;
    let (line, head) = (p.px(34), p.px(38));
    let block = head + line * 10 + p.px(18);

    // The history wraps, so its height comes first.
    let mut chips = Vec::new();
    let (mut x, mut y) = (0, 0);
    for word in &snap.search_history {
        let w = p.chip_width(word).min(width);
        if x + w > width && x > 0 {
            (x, y) = (0, y + p.px(34));
        }
        chips.push((x, y, word));
        x += w + p.px(8);
    }
    let history = if chips.is_empty() { 0 } else { p.px(38) + y + p.px(34) + p.px(22) };
    let left = p.area.left;
    let mut y = p.scroll(history + p.px(36) + rows * block) + p.px(2);
    if !chips.is_empty() {
        p.text(HEADING, rc(left, y, p.px(200), p.px(28)), "最近搜索", &th.text_primary, LEFT);
        let r = rc(left + width - p.px(60), y, p.px(60), p.px(28));
        p.button(r, "清空", Tone::Quiet, Some(HitAction::ClearHistory));
        for (x, dy, word) in chips {
            p.chip(left + x, y + p.px(38) + dy, word, false, HitAction::QuickSearchKeyword(word.clone()));
        }
        y += history;
    }
    if hot.is_empty() {
        if snap.search.hot_loading && snap.options.hot_search {
            p.text(SMALL, rc(left, y, width, p.px(28)), "正在读取热门搜索…", &th.text_muted, LEFT);
        } else if snap.search_history.is_empty() {
            p.text(SMALL, rc(left, y, width, p.px(28)), "在左上角输入歌名、歌手，或粘贴歌单链接", &th.text_muted, LEFT);
        }
        return p.end_scroll();
    }
    p.text(HEADING, rc(left, y, p.px(200), p.px(28)), "热门搜索", &th.text_primary, LEFT);
    y += p.px(32);
    let step = width / across;
    for (i, (name, from, words)) in columns.into_iter().enumerate() {
        let x = left + i as i32 % across * step;
        let top = y + i as i32 / across * block;
        let w = step - p.px(14);
        p.text(CAPTION, rc(x, top, w, p.px(26)), name, &th.text_muted, LEFT);
        for (k, word) in words.iter().enumerate() {
            let r = rc(x - p.px(6), top + p.px(28) + k as i32 * line, w + p.px(6), line);
            if !p.visible(&r) {
                continue;
            }
            if p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y)) {
                let fill = p.tint(false);
                p.fill(r, 12, Some(fill), None);
            }
            let rank = from + k + 1;
            p.text(BOLD, rc(x, r.top, p.px(24), line), &rank.to_string(), if rank <= 3 { &th.accent } else { &th.text_muted }, LEFT);
            p.text(BODY, rc(x + p.px(30), r.top, w - p.px(34), line), word, &th.text_primary, LEFT);
            p.hit(r, HitAction::QuickSearchKeyword(word.clone()));
        }
    }
    p.end_scroll();
}

/// The box changed. Suggestions follow after a short pause.
pub(super) unsafe fn edited(h: HWND, edit: HWND) {
    if windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus() == edit {
        SetTimer(h, TIMER, PAUSE, None);
    }
    // The cross comes with the first letter and goes with the last.
    let filled = GetWindowTextLengthW(edit) > 0;
    if FILLED.replace(filled) != filled {
        InvalidateRect(h, null(), 0);
    }
}
thread_local! {static FILLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };}
/// Empties the box. The page shows the words to begin with again.
pub(super) unsafe fn clear(st: &mut UiState) {
    close(st);
    SetWindowTextW(st.search_hwnd, [0].as_ptr());
    if st.page == "search" {
        st.last_query.clear();
        st.scroll_y = 0;
    }
}
/// What every box for text does, but the old one of Windows does not: Ctrl+A chooses everything, Ctrl+Backspace
/// takes a word away.
pub(super) unsafe fn usual_key(edit: HWND, msg: u32, key: usize) -> bool {
    use windows_sys::Win32::UI::Controls::{EM_GETSEL, EM_REPLACESEL, EM_SETSEL};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU};
    match (msg, key) {
        // AltGr is Ctrl with Alt.
        (WM_KEYDOWN, 0x41) if GetKeyState(VK_CONTROL as i32) < 0 && GetKeyState(VK_MENU as i32) >= 0 => _ = SendMessageW(edit, EM_SETSEL, 0, -1),
        // The letters these make. The box would beep, or write a square.
        (WM_CHAR, 1) => {}
        (WM_CHAR, 0x7f) => {
            let (mut from, mut to) = (0u32, 0u32);
            SendMessageW(edit, EM_GETSEL, &mut from as *mut _ as usize, &mut to as *mut _ as isize);
            if from == to {
                let mut text = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
                GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32);
                let blank = |i: u32| text.get(i as usize - 1).is_none_or(|c| matches!(c, 9 | 10 | 13 | 32 | 0x3000));
                while from > 0 && blank(from) {
                    from -= 1;
                }
                while from > 0 && !blank(from) {
                    from -= 1;
                }
                SendMessageW(edit, EM_SETSEL, from as usize, to as isize);
            }
            SendMessageW(edit, EM_REPLACESEL, 1, [0u16].as_ptr() as isize);
        }
        _ => return false,
    }
    true
}
/// Gives these keys to a box that has none of its own.
pub(super) unsafe fn usual_keys(edit: HWND) {
    unsafe extern "system" fn with(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if usual_key(h, msg, w) {
            return 0;
        }
        let usual: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = std::mem::transmute(GetWindowLongPtrW(h, GWLP_USERDATA));
        CallWindowProcW(Some(usual), h, msg, w, l)
    }
    let usual = GetWindowLongPtrW(edit, GWLP_WNDPROC);
    SetWindowLongPtrW(edit, GWLP_USERDATA, usual);
    SetWindowLongPtrW(edit, GWLP_WNDPROC, with as *const () as isize);
}
pub(super) unsafe fn suggest(h: HWND) {
    KillTimer(h, TIMER);
    with(|st| {
        let text = get_search_text(st.search_hwnd).trim().to_owned();
        if text.is_empty() {
            close(st);
        } else {
            st.popover = ActivePopover::SearchTips;
        }
        st.search_box.pick = None;
        let action = SearchAction::Tips { source: st.search_source.clone(), text };
        let _ = st.kernel.lock().unwrap().execute(KernelCommand::Search { action });
    });
    InvalidateRect(h, null(), 0);
}
pub(super) fn close(st: &mut UiState) {
    if st.popover == ActivePopover::SearchTips {
        st.popover = ActivePopover::None;
    }
}
unsafe fn with<T>(f: impl FnOnce(&mut UiState) -> T) -> Option<T> {
    STATE.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}
pub(super) unsafe fn left(h: HWND) {
    KillTimer(h, TIMER);
    with(close);
    InvalidateRect(h, null(), 0);
}
/// Arrow keys and Esc while the suggestions are open. Returns whether the key was used.
pub(super) unsafe fn key(h: HWND, key: u16) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_UP};
    let used = with(|st| {
        let tips = st.kernel.lock().unwrap().snapshot("").search.tips.len();
        if st.popover != ActivePopover::SearchTips || tips == 0 {
            if key == VK_ESCAPE && GetWindowTextLengthW(st.search_hwnd) > 0 {
                clear(st);
                return true;
            }
            return false;
        }
        let pick = st.search_box.pick;
        match key {
            VK_DOWN => st.search_box.pick = Some(pick.map_or(0, |i| (i + 1) % tips)),
            VK_UP => st.search_box.pick = Some(pick.map_or(tips - 1, |i| (i + tips - 1) % tips)),
            VK_ESCAPE => close(st),
            _ => return false,
        }
        true
    });
    if used == Some(true) {
        InvalidateRect(h, null(), 0);
    }
    used == Some(true)
}
/// The suggestion Enter would take.
pub(super) fn picked(st: &UiState) -> Option<String> {
    let i = st.search_box.pick.filter(|_| st.popover == ActivePopover::SearchTips)?;
    st.kernel.lock().unwrap().snapshot("").search.tips.get(i).cloned()
}

pub(super) unsafe fn tips(mut p: Pane, snap: &KernelSnapshot, below: RECT) {
    let tips = &snap.search.tips;
    if tips.is_empty() {
        return;
    }
    let th = p.th;
    let row = p.px(32);
    let r = rc(below.left, below.bottom + p.px(6), (below.right - below.left).max(p.px(300)), row * tips.len() as i32 + p.px(12));
    let left = r.right.min(p.area.right - p.px(8)) - (r.right - r.left);
    let r = rc(left, r.top, r.right - r.left, r.bottom - r.top);
    p.st.screen.holes.push(r);
    if !p.g.is_null() {
        gp_soft_shadow(p.g, r, p.px(16) as f32, th.dark);
    }
    let line = p.hairline();
    p.fill(r, 16, Some(argb(&th.bg_surface, 255)), Some(line));
    // Between the rows a click must not reach the page below.
    p.hit(r, HitAction::Nothing);
    for (i, word) in tips.iter().enumerate() {
        let line = rc(r.left + p.px(6), r.top + p.px(6) + i as i32 * row, r.right - r.left - p.px(12), row);
        let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&line, x, y));
        if p.st.search_box.pick == Some(i) || hover {
            let fill = p.tint(false);
            p.fill(line, 12, Some(fill), None);
        }
        if !p.g.is_null() {
            draw_apple_icon(p.g, (line.left + p.px(14)) as f32, (line.top + row / 2) as f32, p.px(10) as f32, AppleIcon::Search, argb(&th.text_muted, 230));
        }
        p.text(SMALL, rc(line.left + p.px(30), line.top, line.right - line.left - p.px(38), row), word, &th.text_primary, LEFT);
        p.hit(line, HitAction::QuickSearchKeyword(word.clone()));
    }
}

/// Written into the empty box.
pub(super) unsafe fn hint(edit: HWND, words: &str) {
    if GetWindowTextLengthW(edit) > 0 {
        return;
    }
    STATE.with(|c| {
        let Result::Ok(state) = c.try_borrow() else { return };
        let Some(st) = state.as_ref() else { return };
        let dc = GetDC(edit);
        let old = SelectObject(dc, st.fonts[SMALL] as HGDIOBJ);
        SetBkMode(dc, TRANSPARENT as _);
        // Halfway between the text and the box.
        let mix = |shift: u32| (((st.edit_fg_color >> shift) & 255) + ((st.edit_bg_color >> shift) & 255)) / 2;
        SetTextColor(dc, mix(0) | mix(8) << 8 | mix(16) << 16);
        let mut r = RECT::default();
        GetClientRect(edit, &mut r);
        r.left += s(2, st.dpi);
        DrawTextW(dc, wide(&language::say(words)).as_ptr(), -1, &mut r, LEFT | DT_END_ELLIPSIS);
        SelectObject(dc, old);
        ReleaseDC(edit, dc);
    });
}

#[test]
fn a_box_knows_the_usual_keys() {
    use windows_sys::Win32::UI::Controls::EM_GETSEL;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetKeyboardState, VK_CONTROL};
    unsafe {
        let edit = CreateWindowExW(0, wide("EDIT").as_ptr(), wide("one 两个 字").as_ptr(), WS_POPUP, 0, 0, 100, 20, null_mut(), null_mut(), null_mut(), null());
        usual_keys(edit);
        let chosen = || {
            let (mut from, mut to) = (0u32, 0u32);
            SendMessageW(edit, EM_GETSEL, &mut from as *mut _ as usize, &mut to as *mut _ as isize);
            (from, to)
        };
        SendMessageW(edit, WM_KEYDOWN, 0x41, 0);
        assert_eq!(chosen(), (0, 0), "A alone is a letter");
        let mut keys = [0u8; 256];
        keys[VK_CONTROL as usize] = 0x80;
        SetKeyboardState(keys.as_ptr());
        SendMessageW(edit, WM_KEYDOWN, 0x41, 0);
        SendMessageW(edit, WM_CHAR, 1, 0);
        assert_eq!(chosen(), (0, 8));
        SetKeyboardState([0u8; 256].as_ptr());
        SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_SETSEL, 8, 8);
        for left in ["one 两个 ", "one ", "", ""] {
            SendMessageW(edit, WM_CHAR, 0x7f, 0);
            assert_eq!(get_search_text(edit), left);
        }
        DestroyWindow(edit);
    }
}
