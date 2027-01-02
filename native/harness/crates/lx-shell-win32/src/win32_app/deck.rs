//! Under the cover of the lyrics page: how far the song is, and the keys one wants while looking at it. The time moves
//! on by itself once a second, on a kept copy of what lies behind it, so the page is not drawn again for it.
use super::*;
use canvas::Canvas;
use kit::{Pane, CAPTION, LEFT, RIGHT};
use slide::Slide;

/// All of it, and the part with the time.
pub(super) const HEIGHT: i32 = 92;
const LINE: i32 = 36;

#[derive(Default)]
pub(super) struct Deck {
    place: Option<RECT>,
    ground: Canvas,
    strip: Canvas,
    ink: [u8; 3],
    soft: String,
}

fn clock(sec: u32) -> String {
    format!("{}:{:02}", sec / 60, sec % 60)
}
unsafe fn line(dc: HDC, st: &UiState, r: RECT, pb: &lx_contract::PlaybackSnapshot, ink: [u8; 3], soft: &str, length: bool) {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let px = |v| s(v, st.dpi);
    let end = pb.duration_sec.max(1);
    let held = st.drag.filter(|d| matches!(d.kind, Slide::Seek(_)));
    let ratio = held.map_or((pb.position_ms as f32 / 1000. / end as f32).clamp(0., 1.), |d| d.ratio);
    let bar = track(r, st.dpi);
    let shade = |alpha| Some(argb_rgb(ink[0], ink[1], ink[2], alpha));
    let round = px(2) as f32;
    gp_round_rect(g, bar, round, shade(56), None);
    let done = ((bar.right - bar.left) as f32 * ratio) as i32;
    if done > 0 {
        gp_round_rect(g, RECT { right: bar.left + done.max(px(4)), ..bar }, round, shade(235), None);
    }
    gp_circle(g, (bar.left + done) as f32, (bar.top + bar.bottom) as f32 / 2., px(if held.is_some() { 6 } else { 4 }) as f32, argb_rgb(ink[0], ink[1], ink[2], 255));
    GdipDeleteGraphics(g);
    let at = (end as f32 * ratio) as u32;
    let words = RECT { top: bar.bottom + px(5), bottom: bar.bottom + px(21), ..bar };
    draw_plain(dc, st.fonts[CAPTION], words, &clock(at), colorref(soft), LEFT);
    if pb.duration_sec > 0 {
        draw_plain(dc, st.fonts[CAPTION], words, &if length { clock(end) } else { format!("-{}", clock(end - at.min(end))) }, colorref(soft), RIGHT);
    }
}
fn track(r: RECT, dpi: i32) -> RECT {
    // The knob may stand at either end.
    let inset = s(6, dpi);
    rc(r.left + inset, r.top + s(9, dpi), r.right - r.left - inset * 2, s(4, dpi))
}

pub(super) unsafe fn place(p: &mut Pane, snap: &KernelSnapshot, r: RECT, ink: [u8; 3], shade: &dyn Fn(f32) -> String) {
    let pb = &snap.playback;
    let strip = RECT { bottom: r.top + p.px(LINE), ..r };
    let (w, h) = (strip.right - strip.left, strip.bottom - strip.top);
    let soft = shade(0.66);
    let mut part = RECT::default();
    GetClipBox(p.dc, &mut part);
    let d = &mut p.st.deck;
    (d.place, d.ink, d.soft) = (Some(strip), ink, soft.clone());
    if part.left <= strip.left && part.top <= strip.top && part.right >= strip.right && part.bottom >= strip.bottom {
        GdiFlush();
        BitBlt(d.ground.get(p.dc, w, h), 0, 0, w, h, p.dc, strip.left, strip.top, SRCCOPY);
    }
    line(p.dc, p.st, strip, pb, ink, &soft, snap.options.lyric_length);
    if pb.current_track.is_some() && pb.duration_sec > 0 {
        let bar = track(strip, p.st.dpi);
        p.hit(RECT { top: strip.top, bottom: bar.bottom + p.px(4), ..bar }, HitAction::Slide(bar, Slide::Seek(pb.duration_sec)));
        let time = RECT { left: bar.right - p.px(52), top: bar.bottom + p.px(4), right: bar.right, bottom: strip.bottom };
        p.hint(time, if snap.options.lyric_length { "显示剩余时间" } else { "显示歌曲总时长" });
        p.hit(time, HitAction::Run(tray::options(serde_json::json!({ "lyric_length": !snap.options.lyric_length }))));
    }

    // Like, the three keys, and what comes next.
    let Some(t) = &pb.current_track else { return };
    let middle = strip.bottom + p.px(26);
    let center = (r.left + r.right) / 2;
    let gap = ((r.right - r.left) / 5).clamp(p.px(28), p.px(62));
    let keys = [
        (-2, 34, if t.liked { "取消喜欢" } else { "喜欢" }, HitAction::ToggleLike(t.id.clone())),
        (-1, 40, "上一首", HitAction::PrevTrack),
        (0, 40, if pb.playing { "暂停" } else { "播放" }, HitAction::TogglePlay),
        (1, 40, "下一首", HitAction::NextTrack),
        (2, 34, "添加到歌单", HitAction::Later(PostAction::Collect)),
    ];
    for (at, size, name, action) in keys {
        let side = p.px(size).min(if gap >= p.px(40) { p.px(40) } else if gap >= p.px(34) { p.px(34) } else { p.px(28) });
        let b = rc(center + at * gap - side / 2, middle - side / 2, side, side);
        if !own::drawn(&b, name) {
            continue;
        }
        if p.over(&b) {
            p.fill(b, 99, Some(argb(&shade(1.), 36)), None);
        }
        let color = argb(&shade(if at.abs() == 2 && !(at == -2 && t.liked) { 0.72 } else { 1. }), 255);
        if !p.g.is_null() {
            let (x, y) = ((b.left + b.right) as f32 / 2., middle as f32);
            match at {
                -2 => draw_apple_icon(p.g, x, y, p.px(16) as f32, if t.liked { AppleIcon::HeartFull } else { AppleIcon::Heart }, color),
                2 => draw_apple_icon(p.g, x, y, p.px(16) as f32, AppleIcon::AddTo, color),
                -1 => draw_transport_icon(p.g, x, y, p.px(16) as f32, 2, color),
                1 => draw_transport_icon(p.g, x, y, p.px(16) as f32, 3, color),
                _ => draw_transport_icon(p.g, x, y, p.px(23) as f32, if pb.playing { 1 } else { 0 }, color),
            }
        }
        p.hint(b, name);
        p.hit(b, action);
    }
}
/// Around a picture of the window: whoever still wants it places it again.
pub(super) fn begin(st: &mut UiState) {
    st.deck.place = None;
}
pub(super) fn end(st: &mut UiState) {
    if st.deck.place.is_none() {
        st.deck = Default::default();
    }
}
/// A second has passed.
pub(super) unsafe fn step(hwnd: HWND, st: &mut UiState, snap: &KernelSnapshot) {
    let Some(r) = st.deck.place else { return };
    let under = |h: &RECT| h.left < r.right && r.left < h.right && h.top < r.bottom && r.top < h.bottom;
    if st.popover != ActivePopover::None || motion::on(st) || st.screen.holes.iter().any(under) {
        return;
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let dc = GetDC(hwnd);
    let mut deck = std::mem::take(&mut st.deck);
    let strip = deck.strip.get(dc, w, h);
    BitBlt(strip, 0, 0, w, h, deck.ground.get(dc, w, h), 0, 0, SRCCOPY);
    line(strip, st, rc(0, 0, w, h), &snap.playback, deck.ink, &deck.soft, snap.options.lyric_length);
    GdiFlush();
    BitBlt(dc, r.left, r.top, w, h, strip, 0, 0, SRCCOPY);
    st.deck = deck;
    ReleaseDC(hwnd, dc);
}
