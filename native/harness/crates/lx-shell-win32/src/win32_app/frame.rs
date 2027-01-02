//! The windows have no title bar: their content reaches up to the edge. The three buttons of the main window
//! lie at the right end of whatever is on top there, and every empty place of that strip moves the window.
use super::*;
use std::cell::Cell;
use windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT};

/// The width of one button.
const BUTTON: i32 = 44;
/// The height of the strip when no bar is on top.
pub(super) const STRIP: i32 = 36;
pub(super) const LEFT: u32 = 0x02A2;

#[derive(Clone, Copy, Default)]
struct Top {
    /// Minimise, maximise, close. Empty on the whole screen.
    buttons: RECT,
    /// Where the window can be taken: beside the sidebar, and in it.
    main: RECT,
    side: RECT,
    /// The search box, which is no empty place.
    field: RECT,
    /// Room a page leaves free above itself, because no bar is there.
    lead: i32,
}
thread_local! {
    static TOP: Cell<Top> = const { Cell::new(Top { buttons: NONE, main: NONE, side: NONE, field: NONE, lead: 0 }) };
    static OVER: Cell<u32> = const { Cell::new(0) };
    static HELD: Cell<u32> = const { Cell::new(0) };
    /// Where the mouse went down on something in the strip.
    static GRAB: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}
const NONE: RECT = RECT { left: 0, top: 0, right: 0, bottom: 0 };

/// The room for the three buttons.
pub(super) fn room(dpi: i32) -> i32 {
    s(BUTTON * 3, dpi)
}
pub(super) fn lead() -> i32 {
    TOP.get().lead
}
pub(super) fn buttons() -> RECT {
    TOP.get().buttons
}
/// Said by every drawing of the window. `bar` is the height of what lies on top at the right.
pub(super) fn place(width: i32, bar: i32, main: RECT, side: RECT, field: RECT, lead: i32, dpi: i32) {
    TOP.set(Top { buttons: rc(width - room(dpi), 0, room(dpi), bar), main, side, field, lead });
}
pub(super) fn none() {
    TOP.set(Top::default());
}

/// How far a window over the whole screen reaches beyond it.
unsafe fn edge(hwnd: HWND) -> i32 {
    let dpi = GetDpiForWindow(hwnd).max(96);
    GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
}
/// `WM_NCCALCSIZE`: the frame at the other sides stays, with its shadow and its edges to pull at.
pub(super) unsafe fn size(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if wparam == 0 || GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_CAPTION != WS_CAPTION {
        return DefWindowProcW(hwnd, WM_NCCALCSIZE, wparam, lparam);
    }
    let r = lparam as *mut RECT;
    let top = (*r).top;
    let done = DefWindowProcW(hwnd, WM_NCCALCSIZE, wparam, lparam);
    (*r).top = top + if IsZoomed(hwnd) != 0 { edge(hwnd) } else { 0 };
    done
}
/// A window asks for its size before `size` is heard for the first time.
pub(super) unsafe fn begin(hwnd: HWND) {
    SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
}

fn button_at(r: &RECT, x: i32, y: i32) -> Option<u32> {
    let one = (r.right - r.left) / 3;
    (one > 0 && pt_in(r, x, y)).then(|| [HTMINBUTTON, HTMAXBUTTON, HTCLOSE][((x - r.left) / one).clamp(0, 2) as usize])
}
/// `WM_NCHITTEST` of the main window.
pub(super) unsafe fn hit(hwnd: HWND, lparam: LPARAM) -> LRESULT {
    let usual = DefWindowProcW(hwnd, WM_NCHITTEST, 0, lparam);
    let top = TOP.get();
    if usual != HTCLIENT as isize || top.buttons.right == 0 {
        return usual;
    }
    let mut at = POINT { x: lparam as i16 as i32, y: (lparam >> 16) as i16 as i32 };
    ScreenToClient(hwnd, &mut at);
    let (x, y) = (at.x, at.y);
    let grip = edge(hwnd);
    if IsZoomed(hwnd) == 0 && y < grip * 3 / 4 {
        return if x < grip * 2 { HTTOPLEFT } else if x >= top.buttons.right - grip { HTTOPRIGHT } else { HTTOP } as isize;
    }
    if let Some(button) = button_at(&top.buttons, x, y) {
        return button as isize;
    }
    let empty = (pt_in(&top.main, x, y) || pt_in(&top.side, x, y)) && !pt_in(&top.field, x, y);
    let free = empty && STATE.with(|c| c.try_borrow().is_ok_and(|g| g.as_ref().is_some_and(|st| {
        st.popover == ActivePopover::None && !st.arrange.on && st.drag.is_none() && !st.hits.iter().any(|h| pt_in(&h.rect, x, y))
    })));
    if free { HTCAPTION as isize } else { usual }
}
unsafe fn point_at(hwnd: HWND, code: u32) {
    if OVER.replace(code) != code {
        InvalidateRect(hwnd, &TOP.get().buttons, 0);
    }
}
/// The mouse is over the strip, or came back from it.
pub(super) unsafe fn moved(hwnd: HWND, code: u32) {
    point_at(hwnd, if [HTMINBUTTON, HTMAXBUTTON, HTCLOSE].contains(&code) { code } else { 0 });
    if code == 0 {
        return;
    }
    let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: hwnd, dwHoverTime: 0 };
    TrackMouseEvent(&mut track);
    // What the page showed under the mouse is not under it any more.
    let left = STATE.with(|c| c.try_borrow_mut().is_ok_and(|mut g| g.as_mut().is_some_and(|st| st.drag.is_none() && st.hover_pt.take().is_some())));
    if left {
        InvalidateRect(hwnd, null(), 0);
    }
}
/// The strip is nearly full of buttons. Pressed and pulled, they take the window along; only pressed, they do what they do.
pub(super) fn grab(x: i32, y: i32) {
    let top = TOP.get();
    let there = (pt_in(&top.main, x, y) || pt_in(&top.side, x, y)) && !pt_in(&top.field, x, y);
    GRAB.set(there.then_some((x, y)));
}
/// Whether the window goes along from here on.
pub(super) unsafe fn pull(hwnd: HWND, down: bool, x: i32, y: i32) -> bool {
    let Some(from) = GRAB.get().filter(|_| down) else {
        GRAB.set(None);
        return false;
    };
    let far = s(6, GetDpiForWindow(hwnd).max(96) as i32);
    let busy = STATE.with(|c| c.try_borrow().map_or(true, |g| g.as_ref().is_none_or(|st| st.drag.is_some() || st.arrange.on || st.popover != ActivePopover::None)));
    if busy || (x - from.0).abs().max((y - from.1).abs()) < far {
        return false;
    }
    GRAB.set(None);
    ReleaseCapture();
    let mut at = POINT { x: from.0, y: from.1 };
    ClientToScreen(hwnd, &mut at);
    PostMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, (at.y << 16 | at.x & 0xffff) as isize);
    true
}
/// The three buttons, which Windows would draw in its own way. Whether it was one of them.
pub(super) unsafe fn pressed(hwnd: HWND, code: u32, up: bool) -> bool {
    if ![HTMINBUTTON, HTMAXBUTTON, HTCLOSE].contains(&code) {
        HELD.set(0);
        return false;
    }
    hint::hide(hwnd);
    if !up {
        HELD.set(code);
    } else if HELD.replace(0) == code {
        // It is no longer below the mouse once the window has another size.
        point_at(hwnd, 0);
        let what = match code {
            HTMINBUTTON => SC_MINIMIZE,
            HTCLOSE => SC_CLOSE,
            _ if IsZoomed(hwnd) != 0 => SC_RESTORE,
            _ => SC_MAXIMIZE,
        };
        PostMessageW(hwnd, WM_SYSCOMMAND, what as usize, 0);
    }
    true
}
/// The menu of the window, at the mouse.
pub(super) unsafe fn menu(hwnd: HWND) {
    use popup::{Row, What};
    let large = IsZoomed(hwnd) != 0;
    let rows = vec![
        Row::new(if large { "还原" } else { "最大化" }, What::Do(1)),
        Row::new("最小化", What::Do(2)),
        Row::new("", What::Line),
        Row::new("关闭", What::Do(3)),
    ];
    let what = match popup::show(hwnd, rows) {
        1 => if large { SC_RESTORE } else { SC_MAXIMIZE },
        2 => SC_MINIMIZE,
        3 => SC_CLOSE,
        _ => return,
    };
    PostMessageW(hwnd, WM_SYSCOMMAND, what as usize, 0);
}

/// Over everything else, so that no page can cover them.
pub(super) unsafe fn draw(hwnd: HWND, g: *mut GpGraphics, color: &str, dpi: i32) {
    let all = TOP.get().buttons;
    if g.is_null() || all.right == 0 {
        return;
    }
    let one = room(dpi) / 3;
    for (i, code) in [HTMINBUTTON, HTMAXBUTTON, HTCLOSE].into_iter().enumerate() {
        let (cx, cy) = (all.left + one * i as i32 + one / 2, (all.top + all.bottom) / 2);
        let over = OVER.get() == code;
        if over {
            let r = rc(cx - s(18, dpi), cy - s(15, dpi), s(36, dpi), s(30, dpi));
            gp_round_rect(g, r, s(12, dpi) as f32, Some(if code == HTCLOSE { argb_rgb(232, 48, 58, 255) } else { argb(color, 28) }), None);
        }
        let ink = if over && code == HTCLOSE { argb_rgb(255, 255, 255, 255) } else { argb(color, if over { 255 } else { 190 }) };
        cross(g, code, cx as f32, cy as f32, dpi, ink, IsZoomed(hwnd) != 0);
    }
}
/// The sign of one button.
pub(super) unsafe fn cross(g: *mut GpGraphics, code: u32, cx: f32, cy: f32, dpi: i32, ink: u32, large: bool) {
    let u = dpi as f32 / 96.;
    let mut pen: *mut GpPen = null_mut();
    if GdipCreatePen1(ink, 1.25 * u, UnitPixel, &mut pen) != 0 {
        return;
    }
    GdipSetPenStartCap(pen, LineCapRound);
    GdipSetPenEndCap(pen, LineCapRound);
    let square = |x: f32, y: f32, size: f32| {
        let r = RECT { left: (cx + x * u).round() as i32, top: (cy + y * u).round() as i32, right: (cx + (x + size) * u).round() as i32, bottom: (cy + (y + size) * u).round() as i32 };
        let path = make_round_path(r, 2. * u);
        GdipDrawPath(g, pen, path);
        GdipDeletePath(path);
    };
    match code {
        HTMINBUTTON => _ = GdipDrawLine(g, pen, cx - 5. * u, cy, cx + 5. * u, cy),
        HTMAXBUTTON if large => {
            square(-5., -3., 8.);
            GdipDrawLine(g, pen, cx - 2. * u, cy - 5.5 * u, cx + 4. * u, cy - 5.5 * u);
            GdipDrawLine(g, pen, cx + 5.5 * u, cy - 4. * u, cx + 5.5 * u, cy + 2. * u);
        }
        HTMAXBUTTON => square(-5., -5., 10.),
        _ => {
            GdipDrawLine(g, pen, cx - 4.5 * u, cy - 4.5 * u, cx + 4.5 * u, cy + 4.5 * u);
            GdipDrawLine(g, pen, cx + 4.5 * u, cy - 4.5 * u, cx - 4.5 * u, cy + 4.5 * u);
        }
    }
    GdipDeletePen(pen);
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::GetPixel;

    #[test]
    fn the_button_under_the_mouse_shows_it() {
        unsafe {
            let (mut token, input) = (0, GdiplusStartupInput { GdiplusVersion: 1, ..std::mem::zeroed() });
            GdiplusStartup(&mut token, &input, null_mut());
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, 400, 54);
            SelectObject(dc, bitmap as HGDIOBJ);
            place(400, 54, rc(0, 0, 400, 54), NONE, NONE, 0, 96);
            assert_eq!([269, 300, 330, 399].map(|x| button_at(&buttons(), x, 20)), [Some(HTMINBUTTON), Some(HTMINBUTTON), Some(HTMAXBUTTON), Some(HTCLOSE)]);
            assert_eq!([button_at(&buttons(), 267, 20), button_at(&buttons(), 399, 54)], [None, None]);
            let mut colors = vec![];
            for over in [0, HTCLOSE, HTMAXBUTTON] {
                fill_solid(dc, rc(0, 0, 400, 54), 0);
                OVER.set(over);
                let mut g: *mut GpGraphics = null_mut();
                GdipCreateFromHDC(dc, &mut g);
                draw(null_mut(), g, "#FFFFFF", 96);
                GdipDeleteGraphics(g);
                colors.push([334 - 13, 378 - 13].map(|x| GetPixel(dc, x, 27)));
            }
            assert_eq!(colors[0], [0, 0]);
            assert_eq!(colors[1], [0, 48 << 8 | 58 << 16 | 232]);
            assert!(colors[2][0] != 0 && colors[2][1] == 0);
            DeleteDC(dc);
            DeleteObject(bitmap as HGDIOBJ);
            ReleaseDC(null_mut(), screen);
            GdiplusShutdown(token);
        }
    }
}
