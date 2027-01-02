//! Modal form in the colours of the active theme. Runs its own message loop, so callers must not
//! hold the UI state. Secrets are returned to the caller and never kept here.
use super::*;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETSEL, ODS_FOCUS, ODS_SELECTED,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{ES_READONLY, WS_VSCROLL};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Text,
    Secret,
    /// Several lines, such as a pasted cookie.
    Lines,
    /// The value is "1" or empty.
    Switch,
}

pub(super) struct Field {
    pub label: &'static str,
    pub value: String,
    pub kind: Kind,
}
impl Field {
    pub fn new(label: &'static str, value: impl Into<String>, kind: Kind) -> Self {
        Self { label, value: value.into(), kind }
    }
}

type Check<'a> = &'a dyn Fn(&[String]) -> Result<(), String>;

struct Form<'a> {
    title: &'a str,
    note: &'a str,
    confirm: &'a str,
    fields: Vec<Field>,
    /// Label and input rectangle of every field, in pixels.
    places: Vec<(RECT, RECT)>,
    note_rect: RECT,
    error: String,
    check: Check<'a>,
    accepted: bool,
    theme: lx_contract::ThemeTokens,
    fonts: [HFONT; 8],
    canvas: HBRUSH,
    surface: HBRUSH,
}

#[repr(C, align(4))]
struct Template {
    dialog: DLGTEMPLATE,
    tail: [u16; 3],
}

const WIDTH: i32 = 452;
const PAD: i32 = 24;
const HEAD: i32 = 62;
const FIRST_FIELD: usize = 100;

pub(super) unsafe fn show(
    owner: HWND,
    title: &str,
    note: &str,
    confirm: &str,
    fields: Vec<Field>,
    check: Check<'_>,
) -> Option<Vec<String>> {
    let theme = tray::kernel()?.lock().unwrap_or_else(|e| e.into_inner()).active_theme();
    let fonts = STATE.with(|c| c.borrow().as_ref().map(|st| st.fonts))?;
    let mut form = Form {
        title,
        note,
        confirm,
        fields,
        places: Vec::new(),
        note_rect: RECT::default(),
        error: String::new(),
        check,
        accepted: false,
        canvas: CreateSolidBrush(colorref(&theme.bg_canvas)),
        surface: CreateSolidBrush(colorref(&field_color(&theme))),
        theme,
        fonts,
    };
    let template = Template {
        dialog: DLGTEMPLATE {
            style: WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME as u32,
            cx: 200,
            cy: 100,
            ..Default::default()
        },
        tail: [0; 3],
    };
    DialogBoxIndirectParamW(
        GetModuleHandleW(null()),
        &template.dialog,
        owner,
        Some(procedure),
        (&mut form as *mut Form<'_>) as isize,
    );
    DeleteObject(form.canvas as HGDIOBJ);
    DeleteObject(form.surface as HGDIOBJ);
    form.accepted.then(|| form.fields.into_iter().map(|f| f.value).collect())
}

/// One line of text. `None` when cancelled.
pub(super) unsafe fn ask(owner: HWND, title: &str, initial: &str) -> Option<String> {
    let fields = vec![Field::new("", initial, Kind::Text)];
    show(owner, title, "", "确定", fields, &|_| Result::Ok(()))?.pop()
}

/// Leave the title and both buttons on screen even on a small, scaled display.
fn note_limit(work_height: i32, top: i32, dpi: i32) -> i32 {
    (work_height - top - s(18 + 34 + 20 + 40, dpi)).clamp(s(40, dpi), s(300, dpi))
}

unsafe fn create(h: HWND, form: &mut Form<'_>) {
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let px = |v| s(v, dpi);
    let (left, inner) = (px(PAD), px(WIDTH - PAD * 2));
    let owner = GetParent(h);
    let mut monitor: MONITORINFO = std::mem::zeroed();
    monitor.cbSize = size_of::<MONITORINFO>() as u32;
    let work = if GetMonitorInfoW(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST), &mut monitor) != 0 {
        monitor.rcWork
    } else {
        rc(0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    };
    // The name of the form stands where a title bar would be.
    let mut y = px(HEAD);
    let mut first: HWND = null_mut();
    for (i, field) in form.fields.iter().enumerate() {
        let id = (FIRST_FIELD + i) as HMENU;
        let module = GetModuleHandleW(null());
        if field.kind == Kind::Switch {
            let label = rc(left, y, inner - px(50), px(30));
            let r = rc(left + inner - px(40), y + px(3), px(40), px(24));
            CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide(field.label).as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                h,
                id,
                module,
                null(),
            );
            form.places.push((label, r));
            y += px(42);
            continue;
        }
        let label = rc(left, y, inner, px(20));
        if !field.label.is_empty() {
            y += px(24);
        }
        let lines = field.kind == Kind::Lines;
        let r = rc(left, y, inner, px(if lines { 104 } else { 34 }));
        let style = match field.kind {
            Kind::Secret => ES_AUTOHSCROLL | ES_PASSWORD,
            Kind::Lines => ES_MULTILINE | ES_AUTOVSCROLL,
            _ => ES_AUTOHSCROLL,
        } as u32;
        let edit = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            wide(&field.value).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | style,
            r.left + px(11),
            r.top + px(7),
            r.right - r.left - px(22),
            r.bottom - r.top - px(14),
            h,
            id,
            module,
            null(),
        );
        SendMessageW(edit, WM_SETFONT, form.fonts[1] as usize, 1);
        search::usual_keys(edit);
        SendMessageW(edit, EM_SETLIMITTEXT, if lines { 32768 } else { 4096 }, 0);
        if first.is_null() {
            first = edit;
        }
        form.places.push((label, r));
        y = r.bottom + px(16);
    }
    if !form.note.is_empty() {
        let dc = GetDC(h);
        let old = SelectObject(dc, form.fonts[kit::CAPTION] as HGDIOBJ);
        let mut r = rc(left, y, inner, 0);
        let text = wide(&language::say(form.note));
        DrawTextW(dc, text.as_ptr(), -1, &mut r, DT_WORDBREAK | DT_CALCRECT | DT_NOPREFIX);
        SelectObject(dc, old);
        ReleaseDC(h, dc);
        let limit = note_limit(work.bottom - work.top, y, dpi);
        if form.fields.is_empty() && (r.bottom - y > limit || r.right - left > inner || text.len() > 4096) {
            // A list name can be one long word. A read-only multiline edit wraps it and permits
            // scrolling, selection and copying without making the confirmation itself taller.
            let edit = CreateWindowExW(
                0, wide("EDIT").as_ptr(), null(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY) as u32,
                left, y, inner, limit, h, 3 as HMENU, GetModuleHandleW(null()), null(),
            );
            if edit.is_null() {
                EndDialog(h, 0);
                return;
            }
            SendMessageW(edit, WM_SETFONT, form.fonts[kit::CAPTION] as usize, 0);
            SendMessageW(edit, EM_SETLIMITTEXT, text.len(), 0);
            if SetWindowTextW(edit, text.as_ptr()) == 0 || GetWindowTextLengthW(edit) as usize + 1 < text.len() {
                // Do not offer confirmation if Windows could not show all affected lists.
                EndDialog(h, 0);
                return;
            }
            first = edit;
            r.bottom = y + limit;
        } else {
            r.right = left + inner;
            form.note_rect = r;
        }
        y = r.bottom + px(18);
    } else {
        form.note_rect = rc(left, y - px(8), inner, px(20));
        y += px(14);
    }
    // Longer words get a wider button, and what is only told needs no "cancel".
    let words: i32 = language::say(form.confirm).chars().map(|c| if c.is_ascii() { 8 } else { 14 }).sum();
    let wide_one = (words + 36).clamp(92, 220);
    let told = form.fields.is_empty() && form.confirm == "好";
    for (id, label, x, width) in [(2, "取消", WIDTH - PAD - wide_one - 104, 92), (1, form.confirm, WIDTH - PAD - wide_one, wide_one)].into_iter().skip(usize::from(told)) {
        CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            px(x),
            y,
            px(width),
            px(34),
            h,
            id as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
    }
    let mut frame = rc(0, 0, px(WIDTH), y + px(34 + 20));
    AdjustWindowRectEx(&mut frame, GetWindowLongPtrW(h, GWL_STYLE) as u32, 0, 0);
    let (w, height) = (frame.right - frame.left, frame.bottom);
    let mut parent = RECT::default();
    GetWindowRect(owner, &mut parent);
    SetWindowPos(
        h,
        null_mut(),
        ((parent.left + parent.right - w) / 2).clamp(work.left, (work.right - w).max(work.left)),
        ((parent.top + parent.bottom - height) / 2).clamp(work.top, (work.bottom - height).max(work.top)),
        w,
        height,
        SWP_NOZORDER | SWP_FRAMECHANGED,
    );
    let dark = i32::from(form.theme.dark);
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &dark as *const i32 as *const _,
        size_of::<i32>() as u32,
    );
    SetWindowTextW(h, wide(&language::say(form.title)).as_ptr());
    if !first.is_null() {
        SetFocus(first);
        SendMessageW(first, EM_SETSEL, 0, if form.fields.is_empty() { 0 } else { -1 });
    }
}

unsafe fn paint(h: HWND, dc: HDC, form: &Form<'_>) {
    let mut all = RECT::default();
    GetClientRect(h, &mut all);
    FillRect(dc, &all, form.canvas);
    let th = &form.theme;
    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(dc, &mut g);
    if !g.is_null() {
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    }
    let dpi = GetDpiForWindow(h) as i32;
    let radius = s(12, dpi) as f32;
    draw_text(dc, form.fonts[kit::HEADING], rc(s(PAD, dpi), s(18, dpi), s(WIDTH - PAD * 2, dpi), s(30, dpi)), form.title, colorref(&th.text_primary), kit::LEFT);
    for (field, (label, input)) in form.fields.iter().zip(&form.places) {
        let (font, color) = if field.kind == Kind::Switch {
            (kit::SMALL, &th.text_primary)
        } else {
            (kit::CAPTION, &th.text_secondary)
        };
        draw_text(dc, form.fonts[font], *label, field.label, colorref(color), kit::LEFT);
        if field.kind != Kind::Switch && !g.is_null() {
            gp_round_rect(g, *input, radius, Some(argb(&field_color(th), 255)), None);
        }
    }
    if !g.is_null() {
        GdipDeleteGraphics(g);
    }
    let (text, color) = if form.error.is_empty() {
        (form.note, &th.text_muted)
    } else {
        (form.error.as_str(), &th.accent)
    };
    if !text.is_empty() && form.note_rect.bottom > form.note_rect.top {
        let old = SelectObject(dc, form.fonts[kit::CAPTION] as HGDIOBJ);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, colorref(color));
        let mut r = form.note_rect;
        DrawTextW(dc, wide(&language::say(text)).as_ptr(), -1, &mut r, DT_WORDBREAK | DT_NOPREFIX);
        SelectObject(dc, old);
    }
}

#[test]
fn long_questions_leave_room_for_confirmation_on_scaled_displays() {
    for (dpi, work) in [(96, 720), (144, 720), (192, 768), (288, 900)] {
        let top = s(HEAD, dpi);
        let limit = note_limit(work, top, dpi);
        assert!(limit >= s(40, dpi));
        assert!(top + limit + s(18 + 34 + 20, dpi) <= work);
    }
}

unsafe fn paint_button(item: &DRAWITEMSTRUCT, form: &Form<'_>, dpi: i32) {
    let th = &form.theme;
    let r = item.rcItem;
    FillRect(item.hDC, &r, form.canvas);
    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(item.hDC, &mut g);
    if g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let focus = item.itemState & ODS_FOCUS != 0;
    let ring = focus.then(|| argb(&th.accent, 170));
    let id = item.CtlID as usize;
    if let Some(field) = id.checked_sub(FIRST_FIELD).and_then(|i| form.fields.get(i)) {
        let on = !field.value.is_empty();
        let track = rc(1, 1, s(38, dpi), s(22, dpi));
        let fill = if on { argb(&th.accent, 255) } else { argb_rgb(120, 120, 128, 90) };
        gp_round_rect(g, track, s(12, dpi) as f32, Some(fill), ring);
        let cx = if on { track.right - s(11, dpi) } else { track.left + s(11, dpi) };
        gp_circle(g, cx as f32, 1. + s(11, dpi) as f32, s(9, dpi) as f32, argb_rgb(255, 255, 255, 255));
    } else {
        let main = id == 1;
        let body = RECT { right: r.right - 1, bottom: r.bottom - 1, ..r };
        let round = (body.bottom - body.top) as f32 / 2.;
        gp_round_rect(g, body, round, Some(if main { argb(&th.accent, 255) } else { argb(&th.text_primary, 22) }), ring);
        if item.itemState & ODS_SELECTED != 0 {
            gp_round_rect(g, body, round, Some(argb_rgb(0, 0, 0, 50)), None);
        }
        let label = if main { form.confirm } else { "取消" };
        let color = if main { &th.accent_text } else { &th.text_primary };
        draw_text(item.hDC, form.fonts[kit::SMALL], r, label, colorref(color), kit::CENTER);
    }
    GdipDeleteGraphics(g);
}

unsafe extern "system" fn procedure(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    if msg == WM_NCCALCSIZE {
        let done = frame::size(h, w, l);
        SetWindowLongPtrW(h, 0, done);
        return 1;
    }
    if msg == WM_INITDIALOG {
        SetWindowLongPtrW(h, GWLP_USERDATA, l);
        create(h, &mut *(l as *mut Form<'_>));
        return 0;
    }
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Form<'_>;
    if ptr.is_null() {
        return 0;
    }
    match msg {
        // It can be moved by the place of its name.
        WM_NCHITTEST => {
            let mut at = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
            ScreenToClient(h, &mut at);
            let bar = at.y >= 0 && at.y < s(HEAD - 6, GetDpiForWindow(h) as i32);
            SetWindowLongPtrW(h, 0, if bar { HTCAPTION as isize } else { DefWindowProcW(h, msg, w, l) });
            1
        }
        WM_ERASEBKGND => {
            paint(h, w as HDC, &*ptr);
            // A dialog procedure hands message results back through this slot.
            SetWindowLongPtrW(h, 0, 1);
            1
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            SetTextColor(w as HDC, colorref(&(*ptr).theme.text_primary));
            SetBkColor(w as HDC, colorref(&field_color(&(*ptr).theme)));
            (*ptr).surface as isize
        }
        WM_CTLCOLORBTN => (*ptr).canvas as isize,
        WM_DRAWITEM => {
            paint_button(&*(l as *const DRAWITEMSTRUCT), &*ptr, GetDpiForWindow(h) as i32);
            1
        }
        WM_COMMAND if w & 0xffff == 1 => {
            let form = &mut *ptr;
            for (i, field) in form.fields.iter_mut().enumerate() {
                if field.kind != Kind::Switch {
                    let raw = get_search_text(GetDlgItem(h, (FIRST_FIELD + i) as i32));
                    field.value = raw.trim().into();
                }
            }
            let values: Vec<String> = form.fields.iter().map(|f| f.value.clone()).collect();
            match (form.check)(&values) {
                Result::Ok(()) => {
                    form.accepted = true;
                    EndDialog(h, 1);
                }
                Err(e) => {
                    form.error = e;
                    InvalidateRect(h, null(), 1);
                }
            }
            1
        }
        WM_CLOSE => {
            EndDialog(h, 0);
            1
        }
        WM_COMMAND if w & 0xffff == 2 => {
            EndDialog(h, 0);
            1
        }
        WM_COMMAND if (w >> 16) as u32 == BN_CLICKED => {
            if let Some(field) = (w & 0xffff).checked_sub(FIRST_FIELD).and_then(|i| (&mut *ptr).fields.get_mut(i)) {
                if field.kind == Kind::Switch {
                    field.value = if field.value.is_empty() { "1".into() } else { String::new() };
                    InvalidateRect(l as HWND, null(), 0);
                }
            }
            1
        }
        _ => 0,
    }
}
