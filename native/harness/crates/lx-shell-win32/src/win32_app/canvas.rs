//! The picture behind the window, and when to draw it again. Drawing costs far more than looking
//! whether anything changed, so an idle window draws nothing.
use super::*;
use lx_contract::memo::Look;
use std::time::Duration;

/// Text such as "3 分钟前" and the memory use grow old without a change in the snapshot.
const STALE: Duration = Duration::from_secs(10);

/// GDI+ draws several times faster into a DIB section than into a device bitmap.
pub(super) struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    size: (i32, i32),
}
impl Default for Canvas {
    fn default() -> Self {
        Self { dc: null_mut(), bitmap: null_mut(), size: (0, 0) }
    }
}
impl Canvas {
    /// Still has the last picture of this size.
    pub fn holds(&self, w: i32, h: i32) -> bool {
        self.size == (w, h) && !self.dc.is_null()
    }
    pub fn size(&self) -> (i32, i32) {
        self.size
    }
    pub unsafe fn get(&mut self, target: HDC, w: i32, h: i32) -> HDC {
        if self.holds(w, h) {
            return self.dc;
        }
        *self = Self::default();
        self.dc = CreateCompatibleDC(target);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        self.bitmap = CreateDIBSection(self.dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        SelectObject(self.dc, self.bitmap as HGDIOBJ);
        self.size = (w, h);
        self.dc
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            if !self.dc.is_null() {
                DeleteDC(self.dc);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap as HGDIOBJ);
            }
        }
    }
}

/// Many pictures a second only while something moves.
pub(super) unsafe fn pace(hwnd: HWND, st: &mut UiState) {
    let pace = match (st.live, st.bars.alive) {
        // Two pictures of the screen are the finest a timer can do.
        (Some(_), _) if st.live_rest < 33 => 15,
        (None, false) if !st.meters.0.is_empty() && lx_runtime::recognize::level().is_some() => 80,
        (None, false) => 250,
        _ => 33,
    };
    if pace != st.pace && !st.is_screenshot {
        st.pace = pace;
        SetTimer(hwnd, 1, pace, None);
    }
}

/// The timer of the window. Asks for a new picture of what changed, if anything did.
/// The state it saw, for what must not run while `st` is in use.
pub(super) unsafe fn tick(hwnd: HWND, st: &mut UiState) -> Option<KernelSnapshot> {
    let hidden = IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0;
    let snap = st.kernel.lock().unwrap().snapshot("Windows Native · Apple & LX Full Plugins");
    if language::follow(&snap.language) {
        st.look = None;
        // Boxes with a text of their own too.
        RedrawWindow(hwnd, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    }
    desk::follow(hwnd, st, &snap);
    island::follow(hwnd, st, &snap);
    if st.page != "lyrics" || !sing::on(&snap) {
        st.stage.sing.leave();
    }
    if !st.is_screenshot {
        tray::sync(hwnd, tray::enabled(&snap, hotkeys::ID));
        hotkeys::follow(hwnd, st, &snap);
        let searching = st.page == "search";
        st.focus_search |= searching && !st.searching && snap.options.focus_search && !snap.layout.sidebar_hidden;
        if std::mem::replace(&mut st.searching, searching) && !searching && snap.options.clear_search && st.page != "lyrics" {
            SetWindowTextW(st.search_hwnd, [0].as_ptr());
        }
    }
    let look = Look::of(&snap);
    let changed = st.look.as_ref() != Some(&look);
    if changed {
        st.look = Some(look);
    }
    let now = snap.playback.position_ms;
    motion::follow(hwnd, st, &snap, hidden);
    if hidden {
        st.canvas = Canvas::default();
        // Show a fresh picture as soon as the window returns.
        lx_runtime::video::show(false);
        st.drawn_at = None;
        return Some(snap).filter(|_| !st.is_screenshot);
    }

    own::tick(st);
    let covers = covers::arrived();
    let controls = st.screen.controls();
    let over_video = std::mem::replace(&mut st.controls, controls) != controls;
    let age = st.drawn_at.map(|t| t.elapsed());
    let over = match st.live {
        Some((_, until)) => now >= until || now < st.drawn_ms,
        // Every page but the lyrics shows the position only in the player bar.
        None => st.page == "lyrics" && (now < st.drawn_ms || st.still_until.is_some_and(|t| now >= t)),
    };
    let faded = st.notice_until.is_some_and(|t| std::time::Instant::now() >= t);
    if changed || over || faded || over_video || covers != st.covers_seen || age.is_none_or(|t| t >= STALE) {
        st.covers_seen = covers;
        st.drawn_at = Some(std::time::Instant::now());
        st.drawn_ms = now;
        InvalidateRect(hwnd, null(), 0);
        return Some(snap).filter(|_| !st.is_screenshot);
    }
    if let Some((part, _)) = st.live {
        if st.live_at.elapsed().as_millis() as u32 + 4 >= st.live_rest {
            st.live_at = std::time::Instant::now();
            InvalidateRect(hwnd, &part, 0);
        }
    }
    // Once more after the microphone has closed, so that nothing stays in the meter.
    if !st.meters.0.is_empty() && st.meters.1.elapsed() >= Duration::from_millis(75) && lx_runtime::recognize::level().is_some() {
        st.meters.1 = std::time::Instant::now();
        st.meters.0.iter().for_each(|r| { InvalidateRect(hwnd, r, 0); });
    }
    bars::step(hwnd, st);
    pace(hwnd, st);
    if age.is_some_and(|t| t >= Duration::from_secs(3)) && !snap.playback.playing && !motion::on(st) {
        st.canvas = Canvas::default();
    }
    // The bar moves a pixel at a time, the clock once a second.
    if now / 1000 != st.drawn_ms / 1000 {
        deck::step(hwnd, st, &snap);
    }
    if now.abs_diff(st.drawn_ms) >= 500 || now / 1000 != st.drawn_ms / 1000 {
        st.drawn_ms = now;
        InvalidateRect(hwnd, &st.now, 0);
    }
    Some(snap).filter(|_| !st.is_screenshot)
}
