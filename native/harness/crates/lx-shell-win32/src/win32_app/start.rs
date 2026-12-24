//! The question before the first window: this window, or the page in a browser.
use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::DrawIconEx;

pub(super) const CLASS: &str = "LXMusicStart";
const SIZE: (i32, i32) = (480, 344);
struct Ask {
    theme: lx_contract::ThemeTokens,
    /// Which card the keyboard is on.
    at: usize,
    hover: Option<usize>,
    remember: bool,
    answer: Option<bool>,
}
thread_local! {static ASK: std::cell::RefCell<Option<Ask>> = const { std::cell::RefCell::new(None) };}

/// Two cards, the line below them, and what closes the window.
fn places(dpi: i32) -> [RECT; 4] {
    let px = |v| s(v, dpi);
    [rc(px(24), px(132), px(210), px(132)), rc(px(246), px(132), px(210), px(132)), rc(px(24), px(284), px(300), px(30)), rc(px(SIZE.0 - 46), px(10), px(36), px(30))]
}
/// Whether the page in the browser was chosen, and whether to keep the choice. `None` when the window was closed.
pub fn ask(theme: lx_contract::ThemeTokens, language: &Arc<lx_contract::LanguageDto>) -> Option<(bool, bool)> {
    unsafe {
        language::follow(language);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut token = 0;
        let input = GdiplusStartupInput { GdiplusVersion: 1, ..std::mem::zeroed() };
        GdiplusStartup(&mut token, &input, null_mut());
        let (class, module) = (wide(CLASS), GetModuleHandleW(null()));
        let wc = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module, hIcon: tray::icon(32), hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&wc);
        let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForSystem() as i32;
        let style = WS_CAPTION | WS_SYSMENU;
        let mut r = rc(0, 0, s(SIZE.0, dpi), s(SIZE.1, dpi));
        windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut r, style, 0, 0, dpi as u32);
        let (w, h) = (r.right - r.left, r.bottom);
        let dark = i32::from(theme.dark);
        ASK.set(Some(Ask { theme, at: 0, hover: None, remember: false, answer: None }));
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("LX Music").as_ptr(), style, (GetSystemMetrics(SM_CXSCREEN) - w) / 2, (GetSystemMetrics(SM_CYSCREEN) - h) * 2 / 5, w, h, null_mut(), null_mut(), module, null());
        if !hwnd.is_null() {
            DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&dark as *const i32).cast(), 4);
            instance::mark(hwnd);
            frame::begin(hwnd);
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            let mut msg: MSG = std::mem::zeroed();
            while IsWindow(hwnd) != 0 && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        typography::clear();
        GdiplusShutdown(token);
        let done = ASK.take()?;
        if hwnd.is_null() {
            return Some((false, false));
        }
        done.answer.map(|browser| (browser, done.remember))
    }
}
fn with(act: impl FnOnce(&mut Ask)) {
    ASK.with_borrow_mut(|a| if let Some(a) = a { act(a) });
}

unsafe extern "system" fn procedure(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let dpi = GetDpiForWindow(h).max(96) as i32;
    let mouse = || ((l & 0xffff) as i16 as i32, (l >> 16 & 0xffff) as i16 as i32);
    let hit = |(x, y)| places(dpi).iter().position(|r| pt_in(r, x, y));
    let choose = |card: usize| {
        with(|a| a.answer = Some(card == 1));
        DestroyWindow(h);
    };
    match msg {
        WM_NCCALCSIZE => frame::size(h, w, l),
        WM_NCHITTEST => {
            let usual = DefWindowProcW(h, msg, w, l);
            let mut at = POINT { x: l as i16 as i32, y: (l >> 16) as i16 as i32 };
            ScreenToClient(h, &mut at);
            if usual == HTCLIENT as isize && at.y < s(96, dpi) && hit((at.x, at.y)).is_none() { HTCAPTION as isize } else { usual }
        }
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            let screen = BeginPaint(h, &mut ps);
            let mut r = RECT::default();
            GetClientRect(h, &mut r);
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, r.right, r.bottom);
            let before = SelectObject(dc, bitmap as HGDIOBJ);
            ASK.with_borrow(|a| if let Some(a) = a { paint(dc, r, dpi, a) });
            BitBlt(screen, 0, 0, r.right, r.bottom, dc, 0, 0, SRCCOPY);
            SelectObject(dc, before);
            DeleteObject(bitmap as HGDIOBJ);
            DeleteDC(dc);
            EndPaint(h, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let over = hit(mouse());
            with(|a| if a.hover != over {
                a.hover = over;
                InvalidateRect(h, null(), 0);
            });
            let mut track = windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT { cbSize: size_of::<windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32, dwFlags: 2, hwndTrack: h, dwHoverTime: 0 };
            windows_sys::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut track);
            0
        }
        // The mouse left.
        0x02A3 => {
            with(|a| a.hover = None);
            InvalidateRect(h, null(), 0);
            0
        }
        WM_LBUTTONUP => {
            match hit(mouse()) {
                Some(2) => {
                    with(|a| a.remember = !a.remember);
                    InvalidateRect(h, null(), 0);
                }
                Some(3) => _ = DestroyWindow(h),
                Some(card) => choose(card),
                None => {}
            }
            0
        }
        WM_KEYDOWN => {
            match w as u16 {
                // Left, right, tab.
                0x25 => with(|a| a.at = 0),
                0x27 => with(|a| a.at = 1),
                0x09 => with(|a| a.at = 1 - a.at),
                0x20 => with(|a| a.remember = !a.remember),
                0x0D => {
                    let mut card = 0;
                    with(|a| card = a.at);
                    choose(card);
                    return 0;
                }
                0x1B => { DestroyWindow(h); }
                _ => return DefWindowProcW(h, msg, w, l),
            }
            InvalidateRect(h, null(), 0);
            0
        }
        // Wakes the loop, which then sees that the window is gone.
        WM_DESTROY => {
            PostMessageW(null_mut(), WM_NULL, 0, 0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}

unsafe fn paint(dc: HDC, r: RECT, dpi: i32, a: &Ask) {
    let px = |v| s(v, dpi);
    let th = &a.theme;
    fill_solid(dc, r, colorref(&th.bg_canvas));
    let fonts = [(15, 600), (13, 400), (20, 700)].map(|(size, weight)| make_font(dpi, size, weight, "Microsoft YaHei UI"));
    let [strong, small, large] = fonts;
    let icon = tray::icon(px(56));
    DrawIconEx(dc, px(24), px(26), icon, px(56), px(56), 0, null_mut(), 3);
    DestroyIcon(icon);
    let (dark, soft) = (colorref(&th.text_primary), colorref(&th.text_secondary));
    let line = DT_SINGLELINE | DT_VCENTER;
    draw_text(dc, large, rc(px(96), px(26), px(360), px(32)), "打开 LX Music", dark, line);
    draw_text(dc, small, rc(px(96), px(58), px(360), px(24)), "两种方式用的是同一份歌单和设置", soft, line);

    let mut g: *mut GpGraphics = null_mut();
    GdipCreateFromHDC(dc, &mut g);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let [left, right, check, close] = places(dpi);
    for (i, (card, title, note)) in [(left, "应用窗口", "独立的窗口，可收到托盘"), (right, "网页", "在浏览器里打开，可留在后台播放")].into_iter().enumerate() {
        let chosen = a.hover.filter(|v| *v < 2).unwrap_or(a.at) == i;
        gp_round_rect(g, card, px(16) as f32, Some(if chosen { argb(&th.accent_soft, 255) } else { argb(&th.text_primary, 16) }), chosen.then(|| argb(&th.accent, 255)));
        let mut pen: *mut GpPen = null_mut();
        GdipCreatePen1(argb(&th.accent, 255), px(2) as f32, UnitPixel, &mut pen);
        let (x, y, u) = ((card.left + px(18)) as f32, (card.top + px(18)) as f32, px(32) as f32);
        if i == 0 {
            // A window with its bar.
            let frame = make_round_path(RECT { left: x as i32, top: y as i32 + px(3), right: (x + u) as i32, bottom: (y + u) as i32 - px(3) }, px(5) as f32);
            GdipDrawPath(g, pen, frame);
            GdipDeletePath(frame);
            GdipDrawLine(g, pen, x, y + u * 0.36, x + u, y + u * 0.36);
        } else {
            // A globe.
            GdipDrawEllipse(g, pen, x, y, u, u);
            GdipDrawEllipse(g, pen, x + u * 0.29, y, u * 0.42, u);
            GdipDrawLine(g, pen, x, y + u / 2., x + u, y + u / 2.);
        }
        GdipDeletePen(pen);
        let width = card.right - card.left - px(30);
        draw_text(dc, strong, rc(card.left + px(18), card.top + px(60), width, px(26)), title, dark, line);
        draw_text(dc, small, RECT { left: card.left + px(18), top: card.top + px(87), right: card.right - px(12), bottom: card.bottom - px(4) }, note, soft, DT_WORDBREAK);
    }
    let over = a.hover == Some(3);
    if over {
        gp_round_rect(g, close, px(10) as f32, Some(argb_rgb(232, 48, 58, 255)), None);
    }
    let ink = if over { argb_rgb(255, 255, 255, 255) } else { argb(&th.text_primary, 190) };
    frame::cross(g, HTCLOSE, (close.left + close.right) as f32 / 2., (close.top + close.bottom) as f32 / 2., dpi, ink, false);
    let square = rc(check.left, check.top + px(6), px(18), px(18));
    let edge = if a.hover == Some(2) { &th.accent } else { &th.text_muted };
    gp_round_rect(g, square, px(5) as f32, Some(argb(if a.remember { &th.accent } else { &th.bg_surface }, 255)), Some(argb(if a.remember { &th.accent } else { edge }, 255)));
    if a.remember {
        let mut pen: *mut GpPen = null_mut();
        GdipCreatePen1(argb(&th.accent_text, 255), px(2) as f32, UnitPixel, &mut pen);
        let at = |x: i32, y: i32| (square.left + px(x), square.top + px(y));
        for (from, to) in [(at(4, 9), at(8, 13)), (at(8, 13), at(14, 5))] {
            GdipDrawLineI(g, pen, from.0, from.1, to.0, to.1);
        }
        GdipDeletePen(pen);
    }
    GdipDeleteGraphics(g);
    draw_text(dc, small, rc(square.right + px(9), check.top, px(400), px(30)), "记住选择，以后直接打开（在设置里可以改）", soft, line);
    typography::clear();
    for font in fonts {
        DeleteObject(font as HGDIOBJ);
    }
}
