//! A small black capsule at the top of the screen with the line that is sung. Resting the mouse on
//! it opens a small player. It can be dragged anywhere, and docks again near the top centre.
use super::*;
use desk::Surface;
use lx_contract::{memo::Shared, overlay::{self, Spot}, Artwork, LyricLineDto};
use lx_runtime::sound::{bars, BARS};
use serde_json::json;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetCapture;

pub(super) const ID: &str = "lyrics.island";
const CLASS: &str = "LXHarnessIslandWnd";
/// Sizes in DIPs: resting without and with a song, and opened.
const EMPTY: (i32, i32) = (220, 34);
const SMALL: (i32, i32) = (380, 34);
const LARGE: (i32, i32) = (460, 176);
const EDGE: i32 = 14;
const REST: Duration = Duration::from_millis(300);
const GROW: f32 = 0.34;
/// Dropped this close to the top centre, it docks.
const DOCK: (i32, i32) = (160, 48);

struct Grab {
    mouse: POINT,
    /// Centre and top of the capsule.
    from: (i32, i32),
    moved: bool,
}
/// The measured line: ends of the words in pixels with their start and length.
struct Row {
    text: String,
    font: usize,
    width: i32,
    words: Vec<(i32, u64, u64)>,
}
struct Island {
    hwnd: HWND,
    main: HWND,
    kernel: Arc<Mutex<Kernel>>,
    face: String,
    dpi: i32,
    /// Capsule, small, name, line, time.
    fonts: [HFONT; 5],
    surface: Option<Surface>,
    lines: Shared<LyricLineDto>,
    row: Option<Row>,
    title: String,
    artist: String,
    cover: Option<Arc<Artwork>>,
    second: [bool; 2],
    swap: bool,
    playing: bool,
    speed: f32,
    /// Position of the song, and how far the lines are moved.
    at: (u64, Instant),
    shift: i64,
    duration: u64,
    pinned: bool,
    place: Option<[i32; 2]>,
    /// Where the capsule is now: centre and top.
    spot: (i32, i32),
    size: (f32, f32),
    grown: Option<((f32, f32), Instant)>,
    large: bool,
    /// Since when the mouse is on it, or away.
    near: (bool, Instant),
    grab: Option<Grab>,
    seek: Option<f32>,
    spots: Vec<(RECT, Spot)>,
    hover: overlay::Hover<Spot>,
    levels: [f32; 5],
    covered: bool,
    checked: Instant,
    pace: u32,
}
thread_local! { static ISLAND: RefCell<Option<Island>> = const { RefCell::new(None) }; }
fn with<T>(f: impl FnOnce(&mut Island) -> T) -> Option<T> {
    ISLAND.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Called with every tick of the main window.
pub(super) unsafe fn follow(main: HWND, st: &UiState, snap: &KernelSnapshot) {
    if st.is_screenshot || !tray::enabled(snap, ID) {
        close();
        return;
    }
    if ISLAND.with(|cell| cell.borrow().is_none()) {
        create(main, st);
    }
    let play = &snap.playback;
    with(|d| {
        let face = desk::face(st.fonts[0]);
        if face != d.face {
            d.face = face;
            d.load_fonts();
        }
        if !Arc::ptr_eq(&d.lines, &snap.lyrics_lines) {
            d.lines = snap.lyrics_lines.clone();
            d.row = None;
        }
        let song = play.current_track.as_ref();
        d.title = song.map(|t| t.title.clone()).unwrap_or_default();
        d.artist = song.map(|t| t.artist.clone()).unwrap_or_default();
        d.cover = snap.artwork.clone();
        d.second = [play.show_translation, play.show_roman];
        d.swap = snap.options.swap_lyrics;
        d.playing = play.playing && !play.loading;
        d.speed = play.speed_percent as f32 / 100.;
        d.at = (play.position_ms, Instant::now());
        d.shift = play.lyric_offset_ms as i64;
        d.duration = play.duration_sec as u64 * 1000;
        d.pinned = snap.options.island_open;
        if d.grab.is_none() && d.place != snap.options.island_place {
            d.place = snap.options.island_place;
            d.settle();
        }
        // Its own timer draws while something moves.
        if d.pace == 0 || d.pace > 200 {
            d.tick();
        }
    });
}
pub(super) unsafe fn close() {
    if let Some(d) = ISLAND.with(|cell| cell.try_borrow_mut().ok().and_then(|mut d| d.take())) {
        d.fonts.iter().for_each(|f| {
            DeleteObject(*f as HGDIOBJ);
        });
        hint::hide(d.hwnd);
        DestroyWindow(d.hwnd);
    }
}
unsafe fn create(main: HWND, st: &UiState) {
    let module = GetModuleHandleW(null());
    let class = wide(CLASS);
    let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: module, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
    RegisterClassW(&wc);
    let style = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
    let hwnd = CreateWindowExW(style, class.as_ptr(), wide("歌词岛 - LX Music").as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), module, null());
    if hwnd.is_null() {
        return;
    }
    let mut island = Island {
        hwnd,
        main,
        kernel: st.kernel.clone(),
        face: desk::face(st.fonts[0]),
        dpi: st.dpi,
        fonts: [null_mut(); 5],
        surface: None,
        lines: Default::default(),
        row: None,
        title: String::new(),
        artist: String::new(),
        cover: None,
        second: [true; 2],
        swap: false,
        playing: false,
        speed: 1.,
        at: (0, Instant::now()),
        shift: 0,
        duration: 0,
        pinned: false,
        place: None,
        spot: (0, 0),
        size: (EMPTY.0 as f32, EMPTY.1 as f32),
        grown: None,
        large: false,
        near: (false, Instant::now()),
        grab: None,
        seek: None,
        spots: vec![],
        hover: Default::default(),
        levels: [0.; 5],
        covered: false,
        checked: Instant::now(),
        pace: 0,
    };
    island.load_fonts();
    island.settle();
    ISLAND.with(|cell| *cell.borrow_mut() = Some(island));
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
}

unsafe fn monitor(handle: HMONITOR) -> RECT {
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(handle, &mut info);
    info.rcMonitor
}
fn mouse() -> POINT {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) };
    p
}
fn clock(ms: u64) -> String {
    format!("{:02}:{:02}", ms / 60_000, ms / 1000 % 60)
}

impl Island {
    fn px(&self, v: i32) -> i32 {
        s(v, self.dpi)
    }
    unsafe fn load_fonts(&mut self) {
        let family = wide(&self.face);
        for (font, (size, weight)) in self.fonts.iter_mut().zip([(13, 600), (12, 400), (14, 700), (15, 700), (11, 400)]) {
            DeleteObject(*font as HGDIOBJ);
            *font = CreateFontW(-s(size, self.dpi), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, ANTIALIASED_QUALITY as u32, 0, family.as_ptr());
        }
        self.row = None;
    }
    fn floating(&self) -> bool {
        self.place.is_some() || self.grab.as_ref().is_some_and(|g| g.moved)
    }
    /// Takes its place: the own one if it is still on a screen, or the top of the screen in use.
    unsafe fn settle(&mut self) {
        if let Some([x, y]) = self.place {
            let handle = MonitorFromPoint(POINT { x, y: y + 4 }, MONITOR_DEFAULTTONULL);
            if !handle.is_null() {
                self.spot = (x, y);
                return;
            }
            self.place = None;
        }
        let m = monitor(MonitorFromPoint(mouse(), MONITOR_DEFAULTTONEAREST));
        self.spot = ((m.left + m.right) / 2, m.top);
    }
    fn position(&self) -> u64 {
        let on = if self.playing { (self.at.1.elapsed().as_millis() as f32 * self.speed) as u64 } else { 0 };
        self.at.0 + on
    }
    /// The capsule on the screen.
    fn place(&self) -> RECT {
        let (w, h) = (self.size.0 * self.dpi as f32 / 96., self.size.1 * self.dpi as f32 / 96.);
        rc(self.spot.0 - w as i32 / 2, self.spot.1, w as i32, h as i32)
    }
    unsafe fn rate(&mut self, pace: u32) {
        if self.pace != pace {
            self.pace = pace;
            SetTimer(self.hwnd, 1, pace, None);
        }
    }

    unsafe fn tick(&mut self) {
        if self.checked.elapsed() > Duration::from_millis(900) {
            self.checked = Instant::now();
            let covered = desk::full_screen(self.hwnd);
            if covered != self.covered {
                self.covered = covered;
                ShowWindow(self.hwnd, if covered { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            if self.place.is_none() && self.grab.is_none() && !self.near.0 {
                self.settle();
            }
        }
        if self.covered {
            hint::hide(self.hwnd);
            return self.rate(1000);
        }

        let place = self.place();
        let slack = self.px(6);
        let m = mouse();
        let near = self.grab.is_some() || self.seek.is_some() || pt_in(&RECT { left: place.left - slack, top: place.top - slack, right: place.right + slack, bottom: place.bottom + slack }, m.x, m.y);
        if near != self.near.0 {
            self.near = (near, Instant::now());
        }
        let hovered = if self.near.1.elapsed() >= REST { near && self.grab.is_none() } else { self.large && !self.pinned || self.large && near };
        self.large = self.pinned || hovered;
        let goal = if self.large { LARGE } else if self.title.is_empty() { EMPTY } else { SMALL };
        let goal = (goal.0 as f32, goal.1 as f32);
        if goal != self.size && self.grown.is_none_or(|g| g.0 != goal) {
            self.grown = Some((goal, Instant::now()));
        }
        if let Some((to, since)) = self.grown {
            let t = (since.elapsed().as_secs_f32() / GROW).min(1.);
            // Every step covers a part of the way that is left, so a change of mind stays smooth.
            let part = if t >= 1. { 1. } else { 0.18 + 0.5 * t };
            self.size.0 += (to.0 - self.size.0) * part;
            self.size.1 += (to.1 - self.size.1) * part;
            if t >= 1. {
                self.grown = None;
            }
        }

        let heard = if self.playing { bars() } else { [0.; BARS] };
        let silent = heard.iter().all(|v| *v == 0.);
        let beat = self.position() as f32 / 1000.;
        for (i, level) in self.levels.iter_mut().enumerate() {
            // Another program may play: then they only show that something does.
            *level = match (self.playing, silent) {
                (false, _) => *level * 0.7,
                (true, true) => 0.45 + 0.35 * (beat * 5. + i as f32 * 1.7).sin(),
                _ => heard[i * 9..i * 9 + 9].iter().copied().fold(0., f32::max),
            };
            if *level < 0.02 {
                *level = 0.;
            }
        }
        let moving = self.grown.is_some() || self.grab.is_some() || self.seek.is_some();
        let fading = !self.playing && self.levels.iter().any(|l| *l > 0.);
        self.rate(if moving { 16 } else if self.playing || fading || near != self.large { 45 } else if near { 100 } else { 1000 });
        self.draw();
        self.hint();
    }
    /// Says what the button does once the mouse has rested on it.
    unsafe fn hint(&mut self) {
        let over = self.over().filter(|_| self.large && self.grown.is_none() && self.grab.is_none() && self.seek.is_none());
        let rested = self.hover.see(over, Instant::now());
        let inner = self.inner(POINT { x: 0, y: 0 });
        let wish = self.spots.iter().find(|s| rested == Some(s.1)).and_then(|(b, spot)| {
            let words = language::say(overlay::spot_hint(*spot, self.playing, self.pinned)?).into_owned();
            Some((words, hint::Side { button: [b.left - inner.0, b.top - inner.1, b.right - inner.0, b.bottom - inner.1], upright: false, before: false }))
        });
        hint::show(self.hwnd, wish, &self.face, self.dpi);
    }

    unsafe fn measure(&mut self, dc: HDC, text: &str, font: usize, line: Option<usize>) {
        if self.row.as_ref().is_some_and(|r| r.text == text && r.font == font) {
            return;
        }
        let extent = |part: &str| typography::width(dc, self.fonts[font], part);
        let words = line.and_then(|i| self.lines.get(i)).map(|l| l.words.iter().map(|w| (text.get(..w.to).map_or(0, extent), l.time_ms + w.start, w.duration.max(1))).collect());
        self.row = Some(Row { text: text.into(), font, width: extent(text), words: words.unwrap_or_default() });
    }
    /// One line of text, lit as far as it is sung. A long one moves along.
    unsafe fn sing(&self, dc: HDC, r: RECT, now: u64) {
        let Some(row) = &self.row else { return };
        let mut lit = if row.words.is_empty() { row.width } else { 0 };
        let mut from = 0;
        for (end, start, length) in &row.words {
            if now < *start {
                break;
            }
            lit = from + ((end - from) as f32 * ((now - start) as f32 / *length as f32).min(1.)) as i32;
            from = *end;
        }
        let room = r.right - r.left;
        let moved = if row.width > room && !row.words.is_empty() { (lit - room / 2).clamp(0, row.width - room) } else { 0 };
        let all = RECT { left: r.left - moved, right: r.left - moved + row.width.max(room) + 2, ..r };
        let font = self.fonts[row.font];
        if row.words.is_empty() {
            draw_text(dc, font, r, &row.text, 0xFFFFFF, kit::LEFT);
            return;
        }
        for (color, right) in [(0x6B6B6B, r.right), (0xFFFFFF, r.right.min(all.left + lit))] {
            let saved = SaveDC(dc);
            IntersectClipRect(dc, r.left, r.top, right, r.bottom);
            draw_text(dc, font, all, &row.text, color, kit::LEFT);
            RestoreDC(dc, saved);
        }
    }

    unsafe fn draw(&mut self) {
        let place = self.place();
        let (w, h) = (place.right - place.left, place.bottom - place.top);
        let edge = self.px(EDGE);
        let above = if self.floating() { edge } else { 0 };
        let size = (w + edge * 2, h + edge + above);
        if self.surface.as_ref().is_none_or(|s| s.size != size) {
            self.surface = Surface::new(size.0, size.1);
        }
        let Some(surface) = self.surface.take() else { return };
        GdiFlush();
        surface.pixels().fill(0);
        let capsule = rc(edge, above, w, h);
        let dpi = self.dpi;
        let dip = |v: i32| s(v, dpi);
        let (x, y) = (capsule.left, capsule.top);
        self.spots.clear();
        let now = self.position();
        let shown = self.seek.map_or(now, |r| (r as f64 * self.duration as f64) as u64).min(self.duration.max(now));
        // Nothing of the large player is drawn before there is room for it.
        let open = self.size.1 > (LARGE.1 - 40) as f32;
        let closed = self.size.1 < (SMALL.1 + 6) as f32;

        let mut image = null_mut();
        let mut g = null_mut();
        if GdipCreateBitmapFromScan0(size.0, size.1, size.0 * 4, 0xe200b, surface.bits.cast(), &mut image) == 0 {
            if GdipGetImageGraphicsContext(image.cast(), &mut g) == 0 {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                let round = (self.size.1 / 2.).min(24.) * self.dpi as f32 / 96.;
                // Docked, it grows out of the edge of the screen.
                let body = RECT { top: if above > 0 { capsule.top } else { -(round as i32) - 2 }, ..capsule };
                for i in 1..=6 {
                    let grow = dip(i * 2);
                    let shade = RECT { left: body.left - grow, top: body.top - grow / 2, right: body.right + grow, bottom: body.bottom + grow };
                    gp_round_rect(g, shade, round + grow as f32, Some(argb_rgb(0, 0, 0, 10)), None);
                }
                gp_round_rect(g, body, round, Some(argb_rgb(0, 0, 0, 255)), None);
                let picture = if open { Some((rc(x + dip(22), y + dip(16), dip(44), dip(44)), 10)) } else if closed { Some((rc(x + dip(8), y + dip(6), dip(22), dip(22)), 6)) } else { None };
                if let Some((r, corner)) = picture {
                    let corner = dip(corner) as f32;
                    if !self.cover.as_ref().is_some_and(|art| draw_picture(g, art, r, corner, true)) {
                        gp_round_rect(g, r, corner, Some(argb_rgb(255, 255, 255, 36)), None);
                    }
                    let (count, tall, thick) = if open { (5, dip(20), dip(3)) } else { (4, dip(14), dip(3)) };
                    let right = capsule.right - if open { dip(56) } else { dip(14) };
                    let base = r.top + (r.bottom - r.top + tall) / 2;
                    for i in 0..count {
                        let high = ((tall as f32 * self.levels[i as usize]) as i32).max(thick);
                        let left = right - (count - i) * (thick + dip(2));
                        gp_round_rect(g, rc(left, base - high, thick, high), thick as f32 / 2., Some(argb_rgb(255, 255, 255, 205)), None);
                    }
                }
                if open {
                    self.controls(g, capsule, shown);
                }
                GdipDeleteGraphics(g);
            }
            GdipDisposeImage(image.cast());
        }

        // Text of GDI has no transparency. All of it lies on the opaque capsule.
        let mut written = vec![];
        let sung = now.saturating_add_signed(self.shift);
        let current = self.lines.partition_point(|l| l.time_ms <= sung).checked_sub(1).filter(|i| !self.lines[*i].text.is_empty());
        let name = match (self.title.as_str(), self.artist.as_str()) {
            ("", _) => language::say("还没有播放歌曲").into_owned(),
            (t, "") => t.into(),
            (t, a) => format!("{t} - {a}"),
        };
        let line = current.map_or(name, |i| self.lines[i].text.clone());
        SetBkMode(surface.dc, TRANSPARENT as _);
        if closed {
            self.measure(surface.dc, &line, 0, current);
            let r = RECT { left: x + dip(40), top: y + dip(4), right: capsule.right - dip(44), bottom: y + dip(30) };
            self.sing(surface.dc, r, sung);
            written.push(r);
        } else if open {
            let right = capsule.right - dip(22);
            let mut text = |r: RECT, font: usize, text: &str, color: u32, align: u32| {
                draw_plain(surface.dc, self.fonts[font], r, text, color, align);
                written.push(r);
            };
            let empty = language::say("还没有播放歌曲");
            let title = if self.title.is_empty() { &empty } else { self.title.as_str() };
            text(RECT { left: x + dip(78), top: y + dip(16), right: right - dip(70), bottom: y + dip(38) }, 2, title, 0xFFFFFF, kit::LEFT);
            text(RECT { left: x + dip(78), top: y + dip(38), right: right - dip(70), bottom: y + dip(58) }, 1, &self.artist, 0x8C8C8C, kit::LEFT);
            text(rc(x + dip(22), y + dip(114), dip(40), dip(16)), 4, &clock(shown), 0x8C8C8C, kit::LEFT);
            text(rc(right - dip(40), y + dip(114), dip(40), dip(16)), 4, &clock(self.duration), 0x8C8C8C, kit::RIGHT);
            if let Some(l) = current.map(|i| &self.lines[i]) {
                let mut more = [(self.second[0], &l.translation), (self.second[1], &l.roman)];
                if self.swap {
                    more.reverse();
                }
                if let Some(other) = more.iter().find_map(|(on, t)| t.as_ref().filter(|t| *on && !t.is_empty())) {
                    text(RECT { left: x + dip(22), top: y + dip(92), right, bottom: y + dip(110) }, 1, other, 0x808080, kit::LEFT);
                }
            }
            self.measure(surface.dc, &line, 3, current);
            let r = RECT { left: x + dip(22), top: y + dip(68), right, bottom: y + dip(92) };
            self.sing(surface.dc, r, sung);
            written.push(r);
        }
        GdiFlush();
        let pixels = surface.pixels();
        for r in written {
            for y in r.top.max(0)..r.bottom.min(size.1) {
                let row = (y * size.0) as usize;
                pixels[row + r.left.max(0) as usize..row + r.right.clamp(r.left.max(0), size.0) as usize].iter_mut().for_each(|p| *p |= 0xFF00_0000);
            }
        }

        let to = POINT { x: place.left - edge, y: place.top - above };
        let extent = SIZE { cx: size.0, cy: size.1 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        UpdateLayeredWindow(self.hwnd, null_mut(), &to, &extent, surface.dc, &POINT::default(), 0, &blend, ULW_ALPHA);
        self.surface = Some(surface);
    }

    unsafe fn controls(&mut self, g: *mut GpGraphics, capsule: RECT, shown: u64) {
        let dpi = self.dpi;
        let dip = |v: i32| s(v, dpi);
        let (x, y, middle) = (capsule.left, capsule.top, (capsule.left + capsule.right) / 2);
        let (left, right) = (x + dip(66), capsule.right - dip(66));
        let track = rc(left, y + dip(114), right - left, dip(16));
        self.spots = vec![
            (track, Spot::Seek),
            (rc(middle - dip(68), y + dip(134), dip(32), dip(32)), Spot::Prev),
            (rc(middle - dip(18), y + dip(132), dip(36), dip(36)), Spot::Play),
            (rc(middle + dip(36), y + dip(134), dip(32), dip(32)), Spot::Next),
            (rc(capsule.right - dip(46), y + dip(26), dip(26), dip(26)), Spot::Pin),
        ];
        let over = self.over();
        let bar = if over == Some(Spot::Seek) || self.seek.is_some() { dip(5) } else { dip(3) };
        let top = (track.top + track.bottom - bar) / 2;
        gp_round_rect(g, rc(left, top, right - left, bar), bar as f32 / 2., Some(argb_rgb(255, 255, 255, 46)), None);
        if self.duration > 0 {
            let done = ((right - left) as f64 * (shown as f64 / self.duration as f64).min(1.)) as i32;
            gp_round_rect(g, rc(left, top, done.max(bar), bar), bar as f32 / 2., Some(argb_rgb(255, 255, 255, 230)), None);
        }
        let u = dpi as f32 / 96.;
        for (r, spot) in &self.spots[1..] {
            let on = *spot == Spot::Pin && self.pinned;
            if over == Some(*spot) || on {
                gp_round_rect(g, *r, (r.bottom - r.top) as f32 / 2., Some(argb_rgb(255, 255, 255, 36)), None);
            }
            let (cx, cy) = ((r.left + r.right) as f32 / 2., (r.top + r.bottom) as f32 / 2.);
            let white = argb_rgb(255, 255, 255, if *spot == Spot::Pin && !on { 130 } else { 235 });
            overlay::spot_icon(&mut desk::Ink { g, pen: null_mut(), color: white, middle: (cx, cy), unit: u }, *spot, self.playing);
        }
    }
    /// A point of the screen as one of the picture.
    fn inner(&self, p: POINT) -> (i32, i32) {
        let place = self.place();
        let above = if self.floating() { self.px(EDGE) } else { 0 };
        (p.x - place.left + self.px(EDGE), p.y - place.top + above)
    }
    fn over(&self) -> Option<Spot> {
        let (x, y) = self.inner(mouse());
        self.hit(x, y)
    }
    /// Messages of the mouse carry the place in the window, which is the one in the picture.
    fn hit(&self, x: i32, y: i32) -> Option<Spot> {
        self.spots.iter().find(|(r, _)| pt_in(r, x, y)).map(|(_, s)| *s)
    }
    fn ratio(&self, x: i32) -> f32 {
        let track = self.spots.iter().find(|s| s.1 == Spot::Seek).map_or(rc(0, 0, 1, 1), |s| s.0);
        ((x - track.left) as f32 / (track.right - track.left).max(1) as f32).clamp(0., 1.)
    }
    fn send(&self) -> impl Fn(KernelCommand) {
        let (kernel, main) = (self.kernel.clone(), self.main);
        move |cmd| unsafe {
            let _ = kernel.lock().unwrap().execute(cmd);
            PostMessageW(main, WM_TIMER, 1, 0);
        }
    }
}

unsafe fn menu(h: HWND) {
    let Some((send, main, pinned, docked)) = with(|d| (d.send(), d.main, d.pinned, d.place.is_none())) else { return };
    let labels = [if pinned { "✓  保持展开" } else { "     保持展开" }, "     放回屏幕顶部", "     打开 LX Music", "", "     关闭歌词岛"].map(String::from);
    match tray::menu(h, &labels) {
        1 => send(tray::options(json!({ "island_open": !pinned }))),
        2 if !docked => send(tray::options(json!({ "island_place": null }))),
        3 => tray::show(main),
        5 => send(KernelCommand::TogglePlugin { plugin_id: ID.into() }),
        _ => {}
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let (x, y) = (lparam as i16 as i32, (lparam >> 16) as i16 as i32);
    match msg {
        WM_TIMER => {
            with(|d| d.tick());
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_LBUTTONDOWN => {
            with(|d| {
                d.hover.hush();
                match d.hit(x, y) {
                    Some(Spot::Seek) if d.duration > 0 => {
                        d.seek = Some(d.ratio(x));
                        SetCapture(h);
                    }
                    Some(_) => {}
                    None => {
                        d.grab = Some(Grab { mouse: mouse(), from: d.spot, moved: false });
                        SetCapture(h);
                    }
                }
                d.tick();
            });
            0
        }
        WM_MOUSEMOVE => {
            with(|d| {
                if d.seek.is_some() {
                    d.seek = Some(d.ratio(x));
                }
                let (m, far) = (mouse(), d.px(4));
                if let Some(g) = &mut d.grab {
                    let by = (m.x - g.mouse.x, m.y - g.mouse.y);
                    if g.moved || by.0.abs().max(by.1.abs()) >= far {
                        g.moved = true;
                        d.spot = (g.from.0 + by.0, g.from.1 + by.1);
                    }
                }
                // Wakes the timer, which then watches the mouse.
                if d.pace == 0 || d.pace > 100 || d.grab.is_some() || d.seek.is_some() {
                    d.tick();
                }
            });
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let kept = GetCapture() == h;
            let done = with(|d| {
                let (seek, grab) = (d.seek.take(), d.grab.take());
                let send = d.send();
                if grab.as_ref().is_some_and(|g| g.moved) {
                    let m = monitor(MonitorFromPoint(POINT { x: d.spot.0, y: d.spot.1 + 4 }, MONITOR_DEFAULTTONEAREST));
                    let dock = (d.spot.1 - m.top).abs() <= d.px(DOCK.1) && (d.spot.0 - (m.left + m.right) / 2).abs() <= d.px(DOCK.0);
                    d.place = if dock { None } else { Some([d.spot.0.clamp(m.left, m.right), d.spot.1.clamp(m.top, m.bottom - d.px(40))]) };
                    d.settle();
                    d.near = (false, Instant::now());
                    return Some((send, tray::options(json!({ "island_place": d.place }))));
                }
                if let Some(to) = seek {
                    let ms = (to as f64 * d.duration as f64) as u64;
                    d.at = (ms, Instant::now());
                    return Some((send, KernelCommand::SeekMs { position_ms: ms }));
                }
                if msg != WM_LBUTTONUP || grab.is_some() {
                    return None;
                }
                let cmd = match d.hit(x, y)? {
                    Spot::Prev => KernelCommand::PrevTrack,
                    Spot::Play => KernelCommand::TogglePlay,
                    Spot::Next => KernelCommand::NextTrack,
                    Spot::Pin => tray::options(json!({ "island_open": !d.pinned })),
                    Spot::Seek => return None,
                };
                Some((send, cmd))
            });
            if kept {
                ReleaseCapture();
            }
            if let Some(Some((send, cmd))) = done {
                send(cmd);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            if let Some((main, None)) = with(|d| (d.main, d.hit(x, y))) {
                tray::show(main);
            }
            0
        }
        WM_RBUTTONUP => {
            menu(h);
            0
        }
        WM_DISPLAYCHANGE => {
            with(|d| d.settle());
            0
        }
        WM_DPICHANGED => {
            with(|d| {
                d.dpi = (wparam & 0xFFFF) as i32;
                d.load_fonts();
            });
            0
        }
        WM_CLOSE => 0,
        _ => DefWindowProcW(h, msg, wparam, lparam),
    }
}
