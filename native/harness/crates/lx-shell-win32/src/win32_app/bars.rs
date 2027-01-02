//! The bars that move with the music under the cover of the lyrics page. Between two pictures of the
//! window only their own strip is drawn, on a kept copy of what lies behind them.
use super::*;
use canvas::Canvas;
use lx_runtime::sound::{bars, BARS};

pub(super) const ID: &str = "lyrics.visualizer";

#[derive(Default)]
pub(super) struct Bars {
    /// Where they are in the window, while they are on screen.
    place: Option<RECT>,
    ground: Canvas,
    strip: Canvas,
    ink: [u8; 3],
    pub alive: bool,
}

unsafe fn draw(dc: HDC, r: RECT, dpi: i32, ink: [u8; 3]) -> bool {
    let levels = bars();
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return false;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let (width, height) = (r.right - r.left, r.bottom - r.top);
    let wide = s(4, dpi);
    let count = (width / s(7, dpi)).clamp(8, BARS as i32);
    for i in 0..count {
        // Fewer bars than tones: the strongest one stands for its neighbours.
        let (from, to) = (i as usize * BARS / count as usize, ((i as usize + 1) * BARS / count as usize).max(i as usize * BARS / count as usize + 1));
        let level = levels[from..to].iter().copied().fold(0., f32::max);
        let tall = ((height as f32 * level) as i32).max(wide);
        let x = r.left + i * (width - wide) / (count - 1);
        gp_round_rect(g, rc(x, r.bottom - tall, wide, tall), wide as f32 / 2., Some(argb_rgb(ink[0], ink[1], ink[2], 60 + (level * 130.) as u8)), None);
    }
    GdipDeleteGraphics(g);
    levels.iter().any(|l| *l > 0.)
}

/// Part of a picture of the whole window. `r` is where the bars stand.
pub(super) unsafe fn place(st: &mut UiState, dc: HDC, ink: [u8; 3], r: RECT) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let b = &mut st.bars;
    (b.place, b.ink) = (Some(r), ink);
    let mut part = RECT::default();
    GetClipBox(dc, &mut part);
    // Elsewhere in the window something changed, the old picture still holds the last bars.
    if part.left <= r.left && part.top <= r.top && part.right >= r.right && part.bottom >= r.bottom {
        let ground = b.ground.get(dc, w, h);
        BitBlt(ground, 0, 0, w, h, dc, r.left, r.top, SRCCOPY);
        b.alive = draw(dc, r, st.dpi, ink);
    }
}
/// Around a picture of the window: whoever still wants the bars places them again.
pub(super) fn begin(st: &mut UiState) {
    st.bars.place = None;
}
pub(super) fn end(st: &mut UiState) {
    if st.bars.place.is_none() {
        st.bars = Default::default();
    }
}
/// Room for them is only taken where the sound passes through this program.
pub(super) fn wanted(snap: &KernelSnapshot) -> bool {
    tray::enabled(snap, ID) && !snap.playback.active_engine.contains("MPV") && !snap.video.showing
}
pub(super) unsafe fn step(hwnd: HWND, st: &mut UiState) {
    let Some(r) = st.bars.place else { return };
    if st.screen.holes.iter().any(|h| h.left < r.right && r.left < h.right && h.top < r.bottom && r.top < h.bottom) {
        st.bars.alive = false;
        return;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let dc = GetDC(hwnd);
    let b = &mut st.bars;
    let strip = b.strip.get(dc, w, h);
    BitBlt(strip, 0, 0, w, h, b.ground.get(dc, w, h), 0, 0, SRCCOPY);
    b.alive = draw(strip, rc(0, 0, w, h), st.dpi, b.ink);
    GdiFlush();
    BitBlt(dc, r.left, r.top, w, h, strip, 0, 0, SRCCOPY);
    ReleaseDC(hwnd, dc);
}
