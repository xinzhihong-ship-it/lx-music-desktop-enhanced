//! What a button does, in words beside it once the mouse has rested there: for the windows above the
//! desktop, which have nothing but icons.
use super::*;
use desk::{Look, Mask, Surface};
use lx_contract::overlay::{self, HINT};

const CLASS: &str = "LXHarnessHintWnd";

/// Where a hint belongs: its button on the screen, and the side that is free, see `overlay::hint_place`.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Side {
    pub button: [i32; 4],
    pub upright: bool,
    pub before: bool,
}
struct Hint {
    hwnd: HWND,
    /// The window it speaks for.
    of: HWND,
    shown: Option<(String, Side, String, i32)>,
}
thread_local! { static HINT_WINDOW: RefCell<Option<Hint>> = const { RefCell::new(None) }; }

/// Shows the text, which is in the language of the interface already, or takes the hint of this window away.
pub(super) unsafe fn show(of: HWND, wish: Option<(String, Side)>, face: &str, dpi: i32) {
    let Some((words, side)) = wish else { return hide(of) };
    let new = Some((words, side, face.to_string(), dpi));
    let Some(hwnd) = HINT_WINDOW.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.is_none() {
            *cell = create().map(|hwnd| Hint { hwnd, of, shown: None });
        }
        let hint = cell.as_mut().filter(|h| h.of != of || h.shown != new)?;
        (hint.of, hint.shown) = (of, new.clone());
        Some(hint.hwnd)
    }) else { return };
    let (words, side, ..) = new.unwrap_or_else(|| unreachable!());
    let [letters, room, above, corner, gap] = HINT.map(|v| s(v, dpi));
    let look = Look { face: face.into(), height: letters, upright: false, weight: 400 };
    let Some(mask) = Mask::new(None, &words, look) else { return };
    let (w, h) = (mask.width - mask.margin * 2 + room * 2, mask.height - mask.margin * 2 + above * 2);
    let Some(surface) = Surface::new(w, h) else { return };
    let (mut image, mut g) = (null_mut(), null_mut());
    if GdipCreateBitmapFromScan0(w, h, w * 4, 0xe200b, surface.bits.cast(), &mut image) == 0 {
        if GdipGetImageGraphicsContext(image.cast(), &mut g) == 0 {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            gp_round_rect(g, rc(0, 0, w - 1, h - 1), corner as f32, Some(argb_rgb(24, 24, 28, 240)), Some(argb_rgb(255, 255, 255, 40)));
            GdipDeleteGraphics(g);
        }
        GdipDisposeImage(image.cast());
    }
    let picture = surface.pixels();
    for y in 0..h {
        for x in 0..w {
            let (mx, my) = (x - room + mask.margin, y - above + mask.margin);
            if !(0..mask.width).contains(&mx) || !(0..mask.height).contains(&my) {
                continue;
            }
            let ink = mask.ink[(my * mask.width + mx) as usize] as u32;
            if ink > 0 {
                let to = &mut picture[(y * w + x) as usize];
                *to = [0, 8, 16, 24].map(|i| (ink + (*to >> i & 255) * (255 - ink) / 255) << i).iter().sum();
            }
        }
    }
    let [l, t, r, b] = side.button;
    let m = desk::screen(MonitorFromPoint(POINT { x: (l + r) / 2, y: (t + b) / 2 }, MONITOR_DEFAULTTONEAREST));
    let place = overlay::hint_place(side.button.map(f64::from), (w as f64, h as f64), [m.left, m.top, m.right, m.bottom].map(f64::from), side.upright, side.before, gap as f64);
    let (at, from, size) = (POINT { x: place.0 as i32, y: place.1 as i32 }, POINT { x: 0, y: 0 }, SIZE { cx: w, cy: h });
    let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
    UpdateLayeredWindow(hwnd, null_mut(), &at, &size, surface.dc, &from, 0, &blend, ULW_ALPHA);
    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
}
/// For the main window, a few times a second: what the button does the mouse has stayed on since the last time.
pub(super) unsafe fn rest(main: HWND, st: &mut UiState) {
    let mut at = POINT { x: 0, y: 0 };
    GetCursorPos(&mut at);
    let over = WindowFromPoint(at) == main && st.popover == ActivePopover::None && st.drag.is_none() && !st.arrange.on;
    ScreenToClient(main, &mut at);
    let found = st.hints.iter().rev().find(|(r, _)| over && pt_in(r, at.x, at.y)).cloned();
    let stayed = found.as_ref().is_some_and(|(r, _)| st.hinted.is_some_and(|b| (b.left, b.top) == (r.left, r.top)));
    st.hinted = found.as_ref().map(|f| f.0);
    let Some((r, words)) = found.filter(|_| stayed) else { return hide(main) };
    let (mut a, mut b) = (POINT { x: r.left, y: r.top }, POINT { x: r.right, y: r.bottom });
    ClientToScreen(main, &mut a);
    ClientToScreen(main, &mut b);
    let side = Side { button: [a.x, a.y, b.x, b.y], upright: false, before: false };
    show(main, Some((language::say(&words).into_owned(), side)), &desk::face(st.fonts[kit::CAPTION]), st.dpi);
}
pub(super) unsafe fn hide(of: HWND) {
    let gone = HINT_WINDOW.with(|cell| cell.borrow_mut().take_if(|h| h.of == of));
    if let Some(hint) = gone {
        DestroyWindow(hint.hwnd);
    }
}

unsafe fn create() -> Option<HWND> {
    let module = GetModuleHandleW(null());
    let class = wide(CLASS);
    let wc = WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: module, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
    RegisterClassW(&wc);
    // The mouse goes through it.
    let style = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT;
    let hwnd = CreateWindowExW(style, class.as_ptr(), null(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), module, null());
    (!hwnd.is_null()).then_some(hwnd)
}
