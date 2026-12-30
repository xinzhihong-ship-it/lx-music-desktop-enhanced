//! The picture of a video on the lyrics page, and the lyrics page on the whole screen.
//! MPV draws into a child window; menus and the player bar show through holes in it.
use super::*;
use lx_contract::VideoAction;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, GetFocus, SetFocus};

/// The controls of a full screen video stay this long after the mouse moved.
const CONTROLS: Duration = Duration::from_millis(2500);

pub(super) struct Screen {
    host: HWND,
    /// Where the page wants the picture. Set again with every drawing.
    pub area: Option<RECT>,
    /// What the picture must not cover.
    pub holes: Vec<RECT>,
    placed: Option<(RECT, Vec<RECT>)>,
    /// Style and place of the window before it filled the screen.
    pub full: Option<(isize, WINDOWPLACEMENT)>,
    moved: Option<Instant>,
    pub pointer: (i32, i32),
    clicked: Option<Instant>,
}
impl Default for Screen {
    fn default() -> Self {
        Self { host: null_mut(), area: None, holes: Vec::new(), placed: None, full: None, moved: None, pointer: (0, 0), clicked: None }
    }
}

impl Screen {
    pub unsafe fn new(parent: HWND) -> Self {
        let class = wide("LXVideoHost");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(DefWindowProcW),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(null()),
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);
        // Mouse input over a disabled window goes to its parent, also from the window MPV puts inside.
        let style = WS_CHILD | WS_DISABLED | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
        let host = CreateWindowExW(0, class.as_ptr(), null(), style, 0, 0, 16, 9, parent, null_mut(), wc.hInstance, null());
        lx_runtime::video::lend(host as isize);
        Self { host, ..Default::default() }
    }
    /// Bar and buttons are visible: always, except over a video that fills the screen.
    pub fn controls(&self) -> bool {
        self.full.is_none() || self.moved.is_some_and(|t| t.elapsed() < CONTROLS)
    }
    /// The mouse went somewhere. True when hidden controls appear.
    pub fn moved_to(&mut self, x: i32, y: i32) -> bool {
        if self.pointer == (x, y) {
            return false;
        }
        self.pointer = (x, y);
        let hidden = !self.controls();
        self.moved = Some(Instant::now());
        hidden
    }
    /// True for the second click of two.
    pub fn click(&mut self) -> bool {
        let limit = Duration::from_millis(unsafe { GetDoubleClickTime() } as u64);
        let double = self.clicked.take().is_some_and(|t| t.elapsed() < limit);
        self.clicked = (!double).then(Instant::now);
        double
    }
    /// Puts the picture where the page left room for it. True when that uncovered something.
    pub unsafe fn place(&mut self) -> bool {
        if self.host.is_null() {
            return false;
        }
        lx_runtime::video::show(self.area.is_some());
        let Some(area) = self.area else {
            let shown = self.placed.take().is_some();
            if shown {
                ShowWindow(self.host, SW_HIDE);
            }
            return shown;
        };
        let holes: Vec<RECT> = self
            .holes
            .iter()
            .map(|h| RECT { left: h.left.max(area.left), top: h.top.max(area.top), right: h.right.min(area.right), bottom: h.bottom.min(area.bottom) })
            .filter(|h| h.right > h.left && h.bottom > h.top)
            .collect();
        let same = |a: &RECT, b: &RECT| (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom);
        let old = self.placed.take();
        let kept = old.as_ref().is_some_and(|(r, h)| same(r, &area) && h.len() == holes.len() && h.iter().zip(&holes).all(|(a, b)| same(a, b)));
        if !kept {
            MoveWindow(self.host, area.left, area.top, area.right - area.left, area.bottom - area.top, 0);
            // The system keeps the region it is given.
            let region = if holes.is_empty() {
                null_mut()
            } else {
                let whole = CreateRectRgn(0, 0, area.right - area.left, area.bottom - area.top);
                for h in &holes {
                    let part = CreateRectRgn(h.left - area.left, h.top - area.top, h.right - area.left, h.bottom - area.top);
                    CombineRgn(whole, whole, part, RGN_DIFF);
                    DeleteObject(part as HGDIOBJ);
                }
                whole
            };
            SetWindowRgn(self.host, region, 0);
        }
        if old.is_none() {
            SetWindowPos(self.host, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        self.placed = Some((area, holes));
        !kept
    }
}

/// The largest rectangle with the shape of the picture.
pub(super) fn fit(room: RECT, width: u32, height: u32) -> RECT {
    let (w, h) = ((room.right - room.left).max(1) as i64, (room.bottom - room.top).max(1) as i64);
    let (pw, ph) = if width == 0 || height == 0 { (16, 9) } else { (width as i64, height as i64) };
    let (fw, fh) = if w * ph > h * pw { (h * pw / ph, h) } else { (w, w * ph / pw) };
    rc(room.left + ((w - fw) / 2) as i32, room.top + ((h - fh) / 2) as i32, fw.max(1) as i32, fh.max(1) as i32)
}

/// From the bar: the picture is on the page of the lyrics.
pub(super) unsafe fn from_bar(h: HWND) {
    let on = STATE.with(|c| c.borrow_mut().as_mut().is_some_and(|st| {
        let there = st.page == "lyrics";
        let on = st.kernel.lock().unwrap().snapshot("Windows").video.on;
        if !there {
            st.prev_page = std::mem::replace(&mut st.page, "lyrics".into());
        }
        !(there && on)
    }));
    if on { first(h) } else { tray::run(h, command(VideoAction::Show { on })) }
}
/// Shows the picture, after MPV was fetched if there is none. The song goes on meanwhile.
pub(super) unsafe fn first(h: HWND) {
    let Some(m) = picked::state().map(|snap| snap.mpv) else { return };
    let go = m.found || m.installing || {
        let note = if m.megabytes > 0 { format!("从 mpv 官方下载，约 {} MB，装好后自动显示画面。下载时可以继续听歌。", m.megabytes) } else { m.offer.clone() };
        let yes = if m.megabytes > 0 { "下载安装" } else { "好" };
        form::show(h, "看视频需要 MPV，要现在安装吗？", &note, yes, vec![], &|_| Result::Ok(())).is_some() && m.megabytes > 0
    };
    if !go {
        return;
    }
    if !m.found && !m.installing {
        tray::run(h, KernelCommand::Mpv { action: lx_contract::MpvAction::Install { then_use: false } });
    }
    tray::run(h, command(VideoAction::Show { on: true }));
}
pub(super) fn command(action: VideoAction) -> KernelCommand {
    KernelCommand::Video { action }
}

pub(super) unsafe fn menu(h: HWND) {
    let Some(k) = tray::kernel() else { return };
    let v = k.lock().unwrap().snapshot("Windows").video;
    let mark = |on: bool, text: &str| format!("{}{text}", if on { "✓ " } else { "    " });
    let mut labels = vec![mark(v.wanted == "auto", "自动")];
    labels.extend(v.qualities.iter().map(|q| {
        let playing = if *q == v.quality && v.wanted != *q { "（正在播放）" } else { "" };
        mark(v.wanted == *q, &format!("{q}{playing}"))
    }));
    let quality = match tray::menu(h, &labels) as usize {
        0 => return,
        1 => "auto".to_string(),
        n => v.qualities[n - 2].clone(),
    };
    tray::run(h, command(VideoAction::Quality { quality }));
}

/// The lyrics page on the whole screen and back.
pub(super) unsafe fn toggle_full(h: HWND) {
    let was = STATE.with(|c| c.borrow_mut().as_mut().and_then(|st| st.screen.full.take()));
    if let Some((style, place)) = was {
        SetWindowLongPtrW(h, GWL_STYLE, style);
        SetWindowPlacement(h, &place);
        SetWindowPos(h, null_mut(), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED);
    } else {
        let mut place: WINDOWPLACEMENT = std::mem::zeroed();
        place.length = size_of::<WINDOWPLACEMENT>() as u32;
        let mut screen: MONITORINFO = std::mem::zeroed();
        screen.cbSize = size_of::<MONITORINFO>() as u32;
        if GetWindowPlacement(h, &mut place) == 0 || GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut screen) == 0 {
            return;
        }
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        STATE.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.screen.full = Some((style, place));
                st.screen.moved = Some(Instant::now());
                st.popover = ActivePopover::None;
                if st.page != "lyrics" {
                    st.prev_page = std::mem::replace(&mut st.page, "lyrics".into());
                }
            }
        });
        let r = screen.rcMonitor;
        SetWindowLongPtrW(h, GWL_STYLE, style & !(WS_OVERLAPPEDWINDOW as isize));
        SetWindowPos(h, HWND_TOP, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_FRAMECHANGED);
        // The search box is out of sight now.
        if GetFocus() != h {
            SetFocus(h);
        }
    }
    InvalidateRect(h, null(), 0);
}
/// Only the lyrics page fills the screen.
pub(super) unsafe fn settle(h: HWND) {
    let leave = STATE.with(|c| c.try_borrow().is_ok_and(|g| g.as_ref().is_some_and(|st| st.screen.full.is_some() && st.page != "lyrics")));
    if leave {
        toggle_full(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_shape_of_the_picture() {
        let room = rc(10, 20, 1600, 600);
        let r = fit(room, 1920, 1080);
        assert_eq!((r.top, r.bottom), (20, 620));
        assert_eq!(r.right - r.left, 1066);
        assert_eq!(r.left - room.left, 267);
        let tall = fit(rc(0, 0, 100, 1000), 0, 0);
        assert_eq!((tall.right, tall.bottom - tall.top), (100, 56));
    }
}
