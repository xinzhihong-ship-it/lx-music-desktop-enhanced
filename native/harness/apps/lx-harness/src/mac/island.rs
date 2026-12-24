//! A small black capsule at the top of the screen with the line that is sung. Resting the mouse on
//! it opens a small player. It can be dragged anywhere, and docks again near the top centre.
use super::{above::*, draw::*, *};
use lx_contract::{memo::Shared, overlay::{self, Spot}, Artwork, KernelSnapshot, LyricLineDto};
use lx_runtime::sound::{bars, BARS};
use serde_json::json;
use std::cell::RefCell;

pub const ID: &str = "lyrics.island";
/// Resting without and with a song, and opened.
const EMPTY: (f64, f64) = (220., 34.);
const SMALL: (f64, f64) = (380., 34.);
const LARGE: (f64, f64) = (460., 176.);
/// Room for the shadow.
const EDGE: f64 = 14.;
const REST: Duration = Duration::from_millis(300);
const GROW: f64 = 0.34;
/// Dropped this close to the top centre, it docks.
const DOCK: (f64, f64) = (160., 48.);

struct Grab {
    mouse: (f64, f64),
    from: (f64, f64),
    moved: bool,
}
struct Row {
    text: String,
    font: usize,
    line: Line,
    words: Vec<(f64, u64, u64)>,
}
struct Island {
    window: Id,
    view: Id,
    family: String,
    /// Capsule, small, name, line, time.
    fonts: Vec<Held>,
    lines: Shared<LyricLineDto>,
    row: Option<Row>,
    title: String,
    artist: String,
    cover: Option<(Arc<Artwork>, Held)>,
    second: [bool; 2],
    swap: bool,
    playing: bool,
    speed: f64,
    /// Position of the song, and how far the lines are moved.
    at: (u64, Instant),
    shift: i64,
    duration: u64,
    pinned: bool,
    own: Option<[i32; 2]>,
    /// Centre and top of the capsule on the screen, and whether that is the edge of the screen.
    spot: (f64, f64),
    hangs: bool,
    size: (f64, f64),
    grown: Option<((f64, f64), Instant)>,
    large: bool,
    /// Since when the mouse is on it, or away.
    near: (bool, Instant),
    grab: Option<Grab>,
    seek: Option<f64>,
    pressed: Option<Spot>,
    hover: overlay::Hover<Spot>,
    levels: [f64; 5],
    checked: Instant,
    pace: f64,
}
thread_local! { static ISLAND: RefCell<Option<Island>> = const { RefCell::new(None) }; }
fn with<T>(f: impl FnOnce(&mut Island) -> T) -> Option<T> {
    ISLAND.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}
pub fn window() -> Option<(Id, Id)> {
    with(|d| (d.window, d.view))
}

pub unsafe fn register() {
    view_class(c"LXLyricsIsland", &[
        ("drawRect:", draw as *const c_void, "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"),
        ("mouseDown:", down as *const c_void, "v@:@"),
        ("mouseDragged:", dragged as *const c_void, "v@:@"),
        ("mouseUp:", up as *const c_void, "v@:@"),
        ("rightMouseDown:", right as *const c_void, "v@:@"),
    ]);
}
pub unsafe fn follow(snap: &KernelSnapshot, when: Instant, on: bool) {
    if !on {
        if let Some(d) = ISLAND.with(|cell| cell.try_borrow_mut().ok().and_then(|mut d| d.take())) {
            hint::hide(d.window);
            drop_window(d.window);
        }
        return;
    }
    let fresh = ISLAND.with(|cell| cell.borrow().is_none());
    if fresh {
        // Just above the menu bar.
        let (window, view) = panel("LXLyricsIsland", 26, true);
        let made = Island {
            window,
            view,
            family: String::new(),
            fonts: vec![],
            lines: Default::default(),
            row: None,
            title: String::new(),
            artist: String::new(),
            cover: None,
            second: [true; 2],
            swap: false,
            playing: false,
            speed: 1.,
            at: (0, when),
            shift: 0,
            duration: 0,
            pinned: false,
            own: None,
            spot: (0., 0.),
            hangs: true,
            size: EMPTY,
            grown: None,
            large: false,
            near: (false, when),
            grab: None,
            seek: None,
            pressed: None,
            hover: Default::default(),
            levels: [0.; 5],
            checked: when,
            pace: 0.,
        };
        ISLAND.with(|cell| *cell.borrow_mut() = Some(made));
    }
    let now = &snap.playback;
    with(|d| {
        if fresh || d.family != snap.theme.font_family {
            d.family = snap.theme.font_family.clone();
            d.fonts = [(13., true), (12., false), (14., true), (15., true), (11., false)].iter().map(|(size, bold)| font(&d.family, *size, *bold)).collect();
            d.row = None;
        }
        if !Arc::ptr_eq(&d.lines, &snap.lyrics_lines) {
            d.lines = snap.lyrics_lines.clone();
            d.row = None;
        }
        let song = now.current_track.as_ref();
        d.title = song.map(|t| t.title.clone()).unwrap_or_default();
        d.artist = song.map(|t| t.artist.clone()).unwrap_or_default();
        match (&snap.artwork, &d.cover) {
            (Some(new), Some((old, _))) if Arc::ptr_eq(new, old) => {}
            (new, _) => d.cover = new.as_ref().map(|art| (art.clone(), cover(art))),
        }
        d.second = [now.show_translation, now.show_roman];
        d.swap = snap.options.swap_lyrics;
        d.playing = now.playing && !now.loading;
        d.speed = now.speed_percent as f64 / 100.;
        d.at = (now.position_ms, when);
        d.shift = now.lyric_offset_ms as i64;
        d.duration = now.duration_sec as u64 * 1000;
        d.pinned = snap.options.island_open;
        if d.grab.is_none() && (fresh || d.own != snap.options.island_place) {
            d.own = snap.options.island_place;
            d.settle();
        }
        // Its own timer draws while something moves.
        if d.pace == 0. || d.pace > 0.2 {
            d.look();
        }
    });
    if fresh {
        if let Some((w, _)) = window() {
            send!(w, "orderFrontRegardless"; ());
        }
    }
}
pub unsafe extern "C" fn tick(_: Id, _: Sel, _: Id) {
    pooled(|| {
        with(|d| {
            d.pace = 0.;
            d.look();
        });
    })
}
fn clock(ms: u64) -> String {
    format!("{:02}:{:02}", ms / 60_000, ms / 1000 % 60)
}

impl Island {
    /// Takes its place: the own one if it is still on a screen, or the top of the screen in use.
    unsafe fn settle(&mut self) {
        let screens = screens();
        if let Some([x, y]) = self.own.map(|p| p.map(f64::from)) {
            if screens.iter().any(|s| s.all.has((x, y + 4.))) {
                (self.spot, self.hangs) = ((x, y), false);
                return self.fit();
            }
            self.own = None;
        }
        let m = mouse();
        if let Some(s) = screens.iter().find(|s| s.all.has(m)).or(screens.first()) {
            // The camera of a laptop would hide the middle of it, so it stays below the menu bar there.
            self.spot = (s.all.x + s.all.w / 2., if s.notch { s.free.y + 4. } else { s.all.y });
            self.hangs = !s.notch;
        }
        self.fit();
    }
    /// The window always has room for the opened player. Its empty parts let the mouse through.
    unsafe fn fit(&self) {
        put(self.window, Place { x: (self.spot.0 - LARGE.0 / 2. - EDGE).round(), y: self.spot.1 - self.above(), w: LARGE.0 + EDGE * 2., h: LARGE.1 + EDGE * 2. });
    }
    fn above(&self) -> f64 {
        if self.hangs { 0. } else { EDGE }
    }
    fn position(&self) -> u64 {
        self.at.0 + if self.playing { (self.at.1.elapsed().as_millis() as f64 * self.speed) as u64 } else { 0 }
    }
    /// The capsule in the view.
    fn capsule(&self) -> Place {
        Place { x: EDGE + (LARGE.0 - self.size.0) / 2., y: self.above(), w: self.size.0, h: self.size.1 }
    }
    fn inner(&self, m: (f64, f64)) -> (f64, f64) {
        (m.0 - (self.spot.0 - LARGE.0 / 2. - EDGE).round(), m.1 - self.spot.1 + self.above())
    }
    fn open(&self) -> bool {
        // Nothing of the large player is drawn before there is room for it.
        self.size.1 > LARGE.1 - 40.
    }
    fn spots(&self) -> Vec<(Place, Spot)> {
        if !self.open() {
            return vec![];
        }
        let c = self.capsule();
        let (middle, at) = (c.x + c.w / 2., |x: f64, y: f64, w: f64, h: f64| Place { x, y: c.y + y, w, h });
        vec![
            (at(c.x + 66., 114., c.w - 132., 16.), Spot::Seek),
            (at(middle - 68., 134., 32., 32.), Spot::Prev),
            (at(middle - 18., 132., 36., 36.), Spot::Play),
            (at(middle + 36., 134., 32., 32.), Spot::Next),
            (at(c.x + c.w - 46., 26., 26., 26.), Spot::Pin),
        ]
    }
    fn hit(&self, at: (f64, f64)) -> Option<Spot> {
        self.spots().into_iter().find(|(p, _)| p.has(at)).map(|(_, s)| s)
    }
    fn ratio(&self, x: f64) -> f64 {
        self.spots().first().map_or(0., |(p, _)| ((x - p.x) / p.w.max(1.)).clamp(0., 1.))
    }

    unsafe fn look(&mut self) {
        if self.checked.elapsed() > Duration::from_millis(900) {
            self.checked = Instant::now();
            if self.own.is_none() && self.grab.is_none() && !self.near.0 {
                self.settle();
            }
        }
        let (c, m) = (self.capsule(), mouse());
        let wide = Place { x: c.x - 6., y: c.y - 6., w: c.w + 12., h: c.h + 12. };
        let near = self.grab.is_some() || self.seek.is_some() || m.0.is_nan() || wide.has(self.inner(m));
        if near != self.near.0 {
            self.near = (near, Instant::now());
        }
        let hovered = if self.near.1.elapsed() >= REST { near && self.grab.as_ref().is_none_or(|g| !g.moved && self.large) } else { self.large };
        self.large = self.pinned || hovered;
        let goal = if self.large { LARGE } else if self.title.is_empty() { EMPTY } else { SMALL };
        if goal != self.size && self.grown.is_none_or(|g| g.0 != goal) {
            self.grown = Some((goal, Instant::now()));
        }
        if let Some((to, since)) = self.grown {
            let t = (since.elapsed().as_secs_f64() / GROW).min(1.);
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
        let beat = self.position() as f64 / 1000.;
        for (i, level) in self.levels.iter_mut().enumerate() {
            // Another program may play: then they only show that something does.
            *level = match (self.playing, silent) {
                (false, _) => *level * 0.7,
                (true, true) => 0.45 + 0.35 * (beat * 5. + i as f64 * 1.7).sin(),
                _ => heard[i * 9..i * 9 + 9].iter().copied().fold(0., f32::max) as f64,
            };
            if *level < 0.02 {
                *level = 0.;
            }
        }
        let moving = self.grown.is_some() || self.grab.is_some() || self.seek.is_some();
        let fading = !self.playing && self.levels.iter().any(|l| *l > 0.);
        let pace = if moving { 0.016 } else if self.playing || fading || near != self.large { 0.045 } else if near { 0.1 } else { 0.4 };
        if self.pace == 0. || pace < self.pace {
            self.pace = pace;
            later("lxIslandTick:", pace);
        }
        redraw(self.view);
        self.hint();
    }
    /// Says what the button does once the mouse has rested on it.
    unsafe fn hint(&mut self) {
        let over = self.hit(self.inner(mouse())).filter(|_| self.grown.is_none() && self.grab.is_none() && self.seek.is_none());
        let rested = self.hover.see(over, Instant::now());
        let zero = self.inner((0., 0.));
        let wish = self.spots().into_iter().find(|s| rested == Some(s.1)).and_then(|(p, spot)| {
            let words = say(overlay::spot_hint(spot, self.playing, self.pinned)?);
            Some((words, hint::Side { button: Place { x: p.x - zero.0, y: p.y - zero.1, ..p }, upright: false, before: false }))
        });
        hint::show(self.window, wish, &self.family);
    }

    unsafe fn measure(&mut self, text: &str, font: usize, line: Option<usize>) {
        if self.row.as_ref().is_some_and(|r| r.text == text && r.font == font) {
            return;
        }
        let made = Line::new(text, &self.fonts[font], false);
        let words = line.and_then(|i| self.lines.get(i)).map(|l| l.words.iter().map(|w| (made.end(text, w.to), l.time_ms + w.start, w.duration.max(1))).collect());
        self.row = Some(Row { text: text.into(), font, line: made, words: words.unwrap_or_default() });
    }
    /// One line of text, lit as far as it is sung. A long one moves along.
    unsafe fn sing(&self, c: Id, r: Rect, now: u64) {
        let Some(row) = &self.row else { return };
        if row.words.is_empty() {
            ink(c, WHITE, 1.);
            return row.line.fit(c, r, &self.fonts[row.font], false);
        }
        let lit = overlay::sung(&row.words, 0., now);
        let wide = row.line.width;
        let moved = if wide > r.2 { (lit - r.2 / 2.).clamp(0., wide - r.2) } else { 0. };
        let y = r.1 + (r.3 + row.line.up - row.line.down) / 2.;
        for (own, right) in [([0x6B; 3], r.2), (WHITE, (lit - moved).clamp(0., r.2))] {
            CGContextSaveGState(c);
            CGContextClipToRect(c, Rect(r.0, r.1, right, r.3));
            ink(c, own, 1.);
            row.line.draw(c, r.0 - moved, y, false);
            CGContextRestoreGState(c);
        }
    }

    unsafe fn paint(&mut self, c: Id) {
        let cap = self.capsule();
        let (x, y, right) = (cap.x, cap.y, cap.x + cap.w);
        let now = self.position();
        let shown = self.seek.map_or(now, |r| (r * self.duration as f64) as u64).min(self.duration.max(now));
        let (open, closed) = (self.open(), self.size.1 < SMALL.1 + 6.);
        const BLACK: Rgb = [0; 3];

        let round = (cap.h / 2.).min(24.);
        // Docked, it grows out of the edge of the screen.
        let lift = if self.hangs { round + 2. } else { 0. };
        for i in 1..=6 {
            let grow = i as f64 * 2.;
            round_box(c, Rect(x - grow, y - lift - grow / 2., cap.w + grow * 2., cap.h + lift + grow * 1.5), round + grow, BLACK, 0.04);
        }
        round_box(c, Rect(x, y - lift, cap.w, cap.h + lift), round, BLACK, 1.);
        let art = if open { Some((Rect(x + 22., y + 16., 44., 44.), 10.)) } else if closed { Some((Rect(x + 8., y + 6., 22., 22.), 6.)) } else { None };
        if let Some((r, corner)) = art {
            round_box(c, r, corner, WHITE, 0.14);
            if let Some((art, image)) = self.cover.as_ref().filter(|(_, image)| !image.0.is_null()) {
                CGContextSaveGState(c);
                clip_round(c, r, corner);
                let zoom = (r.2 / art.width as f64).max(r.3 / art.height as f64);
                let (w, h) = (art.width as f64 * zoom, art.height as f64 * zoom);
                picture(c, image, Rect(r.0 + (r.2 - w) / 2., r.1 + (r.3 - h) / 2., w, h));
                CGContextRestoreGState(c);
            }
            let (count, tall, end) = if open { (5, 20., right - 56.) } else { (4, 14., right - 14.) };
            let base = r.1 + (r.3 + tall) / 2.;
            for i in 0..count {
                let high = (tall * self.levels[i]).max(3.);
                round_box(c, Rect(end - (count - i) as f64 * 5., base - high, 3., high), 1.5, WHITE, 0.8);
            }
        }

        let sung = now.saturating_add_signed(self.shift);
        let current = self.lines.partition_point(|l| l.time_ms <= sung).checked_sub(1).filter(|i| !self.lines[*i].text.is_empty());
        let empty = say("还没有播放歌曲");
        let name = match (self.title.as_str(), self.artist.as_str()) {
            ("", _) => empty.clone(),
            (t, "") => t.into(),
            (t, a) => format!("{t} - {a}"),
        };
        let line = current.map_or(name, |i| self.lines[i].text.clone());
        if closed {
            self.measure(&line, 0, current);
            self.sing(c, Rect(x + 40., y + 4., cap.w - 84., 26.), sung);
        } else if open {
            self.controls(c, shown);
            const GREY: Rgb = [0x8C; 3];
            let write = |r: Rect, font: usize, text: &str, own: Rgb, right: bool| {
                if !text.is_empty() {
                    ink(c, own, 1.);
                    Line::new(text, &self.fonts[font], false).fit(c, r, &self.fonts[font], right);
                }
            };
            let title = if self.title.is_empty() { &empty } else { &self.title };
            write(Rect(x + 78., y + 16., cap.w - 170., 22.), 2, title, WHITE, false);
            write(Rect(x + 78., y + 38., cap.w - 170., 20.), 1, &self.artist, GREY, false);
            write(Rect(x + 22., y + 114., 40., 16.), 4, &clock(shown), GREY, false);
            write(Rect(right - 62., y + 114., 40., 16.), 4, &clock(self.duration), GREY, true);
            if let Some(l) = current.map(|i| &self.lines[i]) {
                let mut more = [(self.second[0], &l.translation), (self.second[1], &l.roman)];
                if self.swap {
                    more.reverse();
                }
                if let Some(other) = more.iter().find_map(|(on, t)| t.as_ref().filter(|t| *on && !t.is_empty())) {
                    write(Rect(x + 22., y + 92., cap.w - 44., 18.), 1, other, [0x80; 3], false);
                }
            }
            self.measure(&line, 3, current);
            self.sing(c, Rect(x + 22., y + 68., cap.w - 44., 24.), sung);
        }
    }
    unsafe fn controls(&self, c: Id, shown: u64) {
        let spots = self.spots();
        let over = self.hit(self.inner(mouse()));
        for (p, spot) in &spots {
            if *spot == Spot::Seek {
                let bar = if over == Some(Spot::Seek) || self.seek.is_some() { 5. } else { 3. };
                let top = p.y + (p.h - bar) / 2.;
                round_box(c, Rect(p.x, top, p.w, bar), bar / 2., WHITE, 0.18);
                if self.duration > 0 {
                    let done = p.w * (shown as f64 / self.duration as f64).min(1.);
                    round_box(c, Rect(p.x, top, done.max(bar), bar), bar / 2., WHITE, 0.9);
                }
                continue;
            }
            let on = *spot == Spot::Pin && self.pinned;
            if over == Some(*spot) || on {
                round_box(c, Rect(p.x, p.y, p.w, p.h), p.h / 2., WHITE, 0.14);
            }
            let alpha = if *spot == Spot::Pin && !on { 0.5 } else { 0.92 };
            overlay::spot_icon(&mut Ink { c, middle: (p.x + p.w / 2., p.y + p.h / 2.), alpha }, *spot, self.playing);
        }
    }
}

unsafe extern "C" fn draw(view: Id, _: Sel, _: Rect) {
    if with(|d| d.paint(context())).is_none() {
        redraw(view);
    }
}
unsafe extern "C" fn down(view: Id, _: Sel, event: Id) {
    let at = spot_of(event, view);
    if send!(event, "clickCount"; isize) == 2 && with(|d| d.hit(at).is_none()) == Some(true) {
        with(|d| d.grab = None);
        return super::window(NIL, std::ptr::null(), NIL);
    }
    with(|d| {
        d.pressed = d.hit(at);
        d.hover.hush();
        match d.pressed {
            Some(Spot::Seek) if d.duration > 0 => d.seek = Some(d.ratio(at.0)),
            Some(_) => {}
            None => d.grab = Some(Grab { mouse: mouse(), from: d.spot, moved: false }),
        }
        d.look();
    });
}
unsafe extern "C" fn dragged(view: Id, _: Sel, event: Id) {
    let at = spot_of(event, view);
    with(|d| {
        if d.seek.is_some() {
            d.seek = Some(d.ratio(at.0));
        }
        let m = mouse();
        if let Some(g) = &mut d.grab {
            let by = (m.0 - g.mouse.0, m.1 - g.mouse.1);
            if g.moved || by.0.abs().max(by.1.abs()) >= 4. {
                g.moved = true;
                (d.spot, d.hangs) = ((g.from.0 + by.0, g.from.1 + by.1), false);
                d.fit();
            }
        }
        d.look();
    });
}
unsafe extern "C" fn up(view: Id, _: Sel, event: Id) {
    let at = spot_of(event, view);
    let done = with(|d| {
        let (seek, grab, pressed) = (d.seek.take(), d.grab.take(), d.pressed.take());
        if grab.is_some_and(|g| g.moved) {
            let s = screen_of(&Place { x: d.spot.0, y: d.spot.1 + 4., w: 0., h: 0. })?;
            let dock = (d.spot.1 - s.all.y).abs() <= DOCK.1 && (d.spot.0 - s.all.x - s.all.w / 2.).abs() <= DOCK.0;
            let own = [d.spot.0.clamp(s.all.x, s.all.x + s.all.w), d.spot.1.clamp(s.all.y, s.all.y + s.all.h - 40.)];
            d.own = (!dock).then_some(own.map(|v| v as i32));
            d.settle();
            d.near = (false, Instant::now());
            return Some(options(json!({ "island_place": d.own })));
        }
        if let Some(to) = seek {
            let ms = (to * d.duration as f64) as u64;
            d.at = (ms, Instant::now());
            return Some(json!({ "cmd": "seek-ms", "position_ms": ms }));
        }
        match pressed.filter(|s| d.hit(at) == Some(*s))? {
            Spot::Prev => Some(json!({ "cmd": "prev-track" })),
            Spot::Play => Some(json!({ "cmd": "toggle-play" })),
            Spot::Next => Some(json!({ "cmd": "next-track" })),
            Spot::Pin => Some(options(json!({ "island_open": !d.pinned }))),
            Spot::Seek => None,
        }
    });
    if let Some(Some(command)) = done {
        act_now(command);
    }
}
unsafe extern "C" fn right(_: Id, _: Sel, _: Id) {
    let Some(pinned) = with(|d| d.pinned) else { return };
    menu(vec![
        (say("保持展开"), pinned, Some(Pick::Act(options(json!({ "island_open": !pinned }))))),
        (say("放回屏幕顶部"), false, Some(Pick::Act(options(json!({ "island_place": null }))))),
        (say("打开 LX Music"), false, Some(Pick::Window)),
        (String::new(), false, None),
        (say("关闭歌词岛"), false, Some(Pick::Act(json!({ "cmd": "toggle-plugin", "plugin_id": ID })))),
    ]);
}
