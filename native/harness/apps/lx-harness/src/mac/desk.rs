//! Lyrics above the desktop. The position runs on by itself between two looks at the player.
use super::{above::*, draw::*, *};
use lx_contract::{karaoke::{self, Board}, memo::{self, Shared}, overlay::{self, Button}, scene, seconds, sing_sheet, RecordDto, DesktopLyricDto, KernelSnapshot, LyricLineDto, SingLineDto};
use serde_json::json;
use std::{cell::{Cell, RefCell}, rc::Rc};

/// Height of the strip with the buttons, and the part of the window that changes its length.
const BAR: f64 = 36.;
const EDGE: f64 = 7.;
const CELL: f64 = 30.;

#[derive(Clone, Copy, PartialEq)]
enum Bar {
    Hidden,
    /// Only the button that unlocks.
    Unlock,
    Full,
}
#[derive(Clone, Copy, PartialEq)]
enum Pull {
    Whole,
    Begin,
    End,
}
struct Grab {
    mouse: (f64, f64),
    from: Place,
    /// The part of it without the buttons.
    lyrics: Place,
    pull: Pull,
    button: Option<Button>,
    moved: bool,
}
struct Row {
    strip: Rc<Strip>,
    sung: f64,
    left: f64,
    top: f64,
    dim: bool,
}
/// What decides about the picture, so that equal ones are not drawn again.
#[derive(Clone, PartialEq)]
struct Shot {
    rows: Vec<(String, i64, bool)>,
    /// Where the song is, if that alone changes the picture.
    at: u64,
    size: (f64, f64),
    over: Option<Button>,
    bar: Bar,
    before: Option<bool>,
    fade: u8,
    playing: bool,
    recording: bool,
    set: DesktopLyricDto,
    accent: String,
    family: String,
    /// How far the lyrics are moved, and how large live draws its parts.
    look: (i32, u16, u16),
}
struct Desk {
    window: Id,
    view: Id,
    set: DesktopLyricDto,
    accent: String,
    family: String,
    lines: Shared<LyricLineDto>,
    /// The lines with their ends and notes, for live.
    sheet: Shared<SingLineDto>,
    board: Board,
    title: String,
    swap: bool,
    second: bool,
    playing: bool,
    speed: f64,
    at: (u64, Instant),
    place: Place,
    strips: Vec<Rc<Strip>>,
    faces: Faces,
    spots: Vec<(Place, Button)>,
    hover: overlay::Hover<Button>,
    record: RecordDto,
    /// By how much a press moves the lyrics, and how far they are moved, in milliseconds.
    shift: (i32, i32),
    /// Words and bars of live, in per cent.
    sizes: (u16, u16),
    /// What stands beside the button that records, and until when.
    news: Option<(String, Instant)>,
    rows: Vec<Row>,
    scene: Option<scene::Scene>,
    bar: Bar,
    /// The side of the buttons, see `overlay::bar_before`. None until the window has a place.
    before: Option<bool>,
    over: Option<Button>,
    shot: Option<Shot>,
    fade: f64,
    /// Hidden while the music pauses, or on its way there or back. Then the backdrop goes with the words.
    gone: bool,
    grab: Option<Grab>,
    pace: f64,
    through: bool,
    raised: Instant,
    /// Turns of the wheel that do not make a step yet.
    wheel: f64,
}
thread_local! {
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
    /// The last click on the time.
    static CLOCK: Cell<Option<Instant>> = const { Cell::new(None) };
}
fn with<T>(f: impl FnOnce(&mut Desk) -> T) -> Option<T> {
    DESK.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}
pub fn window() -> Option<(Id, Id)> {
    with(|d| (d.window, d.view))
}
pub fn set(settings: serde_json::Value) -> serde_json::Value {
    json!({ "cmd": "desktop-lyric", "action": { "op": "set", "settings": settings } })
}

pub unsafe fn register() {
    view_class(c"LXDesktopLyrics", &[
        ("drawRect:", draw as *const c_void, "v@:{CGRect={CGPoint=dd}{CGSize=dd}}"),
        ("mouseDown:", down as *const c_void, "v@:@"),
        ("mouseDragged:", dragged as *const c_void, "v@:@"),
        ("mouseUp:", up as *const c_void, "v@:@"),
        ("rightMouseDown:", right as *const c_void, "v@:@"),
        ("scrollWheel:", wheel as *const c_void, "v@:@"),
    ]);
}
pub unsafe fn follow(snap: &KernelSnapshot, when: Instant) {
    let now = &snap.playback;
    if !now.desktop_lyrics_open {
        // The window goes after the state, since it may still want to draw.
        if let Some(d) = DESK.with(|cell| cell.try_borrow_mut().ok().and_then(|mut d| d.take())) {
            hint::hide(d.window);
            drop_window(d.window);
        }
        return;
    }
    let fresh = DESK.with(|cell| cell.borrow().is_none());
    if fresh {
        let (window, view) = panel("LXDesktopLyrics", 25, true);
        // Programs that record list windows by their names.
        send!(window, "setTitle:", Id => text("桌面歌词 - LX Music"); ());
        let made = Desk {
            window,
            view,
            set: snap.desktop_lyric.clone(),
            accent: String::new(),
            family: String::new(),
            lines: Default::default(),
            sheet: Default::default(),
            board: Default::default(),
            title: String::new(),
            swap: false,
            second: true,
            playing: false,
            speed: 1.,
            at: (0, when),
            place: Place { x: 0., y: 0., w: 10., h: 10. },
            strips: vec![],
            faces: Default::default(),
            spots: vec![],
            hover: Default::default(),
            record: Default::default(),
            shift: (500, 0),
            sizes: (100, 100),
            news: None,
            rows: vec![],
            scene: None,
            bar: Bar::Hidden,
            before: None,
            over: None,
            shot: None,
            fade: 1.,
            gone: false,
            grab: None,
            pace: 0.,
            through: false,
            raised: when,
            wheel: 0.,
        };
        DESK.with(|cell| *cell.borrow_mut() = Some(made));
    }
    with(|d| {
        let new = &snap.desktop_lyric;
        // While it is pulled, the window knows better.
        if d.grab.is_none() && (fresh || d.set != *new) {
            // Never moved, it goes on looking for its usual place.
            let placed = fresh || new.place.is_none() || d.set.width != new.width || d.set.place != new.place;
            if d.set.shadow != new.shadow {
                d.faces.forget_shadows();
            }
            if d.set.vertical != new.vertical {
                d.before = None;
            }
            d.set = new.clone();
            d.style();
            d.arrange(placed);
        }
        d.accent = snap.theme.accent.clone();
        d.family = if d.set.font.is_empty() { snap.theme.font_family.clone() } else { d.set.font.clone() };
        let new = !memo::same(&d.lines, &snap.lyrics_lines) || d.sheet.is_empty();
        d.lines = snap.lyrics_lines.clone();
        if !d.live() {
            d.sheet = Default::default();
        } else if !snap.sing.lines.is_empty() {
            d.sheet = snap.sing.lines.clone();
        } else if new {
            d.sheet = Arc::new(sing_sheet(&d.lines, now.current_track.as_ref().map_or("", |t| &t.title)));
        }
        d.swap = snap.options.swap_lyrics;
        d.second = now.show_translation || now.show_roman;
        d.title = match &now.current_track {
            Some(t) if t.artist.is_empty() => t.title.clone(),
            Some(t) => format!("{} - {}", t.title, t.artist),
            None => "LX Music".into(),
        };
        if let Some(news) = snap.record.news(&d.record, &|text| say(text)) {
            d.news = Some((news, Instant::now() + Duration::from_secs(6)));
        }
        d.record = snap.record.clone();
        d.shift = (snap.options.lyric_step.into(), now.lyric_offset_ms);
        d.sizes = (snap.options.sing_words, snap.options.sing_band);
        d.playing = now.playing && !now.loading;
        d.speed = now.speed_percent as f64 / 100.;
        d.at = (now.position_ms.saturating_add_signed(now.lyric_offset_ms as i64), when);
        d.look();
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
            if d.set.raise && d.set.on_top && d.raised.elapsed() > Duration::from_secs(1) {
                d.raised = Instant::now();
                send!(d.window, "orderFrontRegardless"; ());
            }
            d.pace = 0.;
            d.look();
        });
    })
}

impl Desk {
    fn now(&self) -> u64 {
        self.at.0 + if self.playing { (self.at.1.elapsed().as_millis() as f64 * self.speed) as u64 } else { 0 }
    }
    fn staged(&self) -> bool {
        scene::is(&self.set.mode)
    }
    fn upright(&self) -> bool {
        self.set.vertical
    }
    fn live(&self) -> bool {
        self.set.mode == "live"
    }
    /// Where the lyrics begin in the window.
    fn origin(&self) -> (f64, f64) {
        match (self.before.unwrap_or(true), self.upright()) {
            (false, _) => (0., 0.),
            (_, true) => (BAR, 0.),
            _ => (0., BAR),
        }
    }
    /// Where they begin seen from the place in the settings, whatever side the buttons are on.
    fn home(&self) -> (f64, f64) {
        if self.upright() { (0., 0.) } else { (0., BAR) }
    }
    /// What the settings call the place of the window.
    fn spot(&self) -> (i32, i32) {
        let ((dx, dy), (hx, hy)) = (self.origin(), self.home());
        ((self.place.x + dx - hx) as i32, (self.place.y + dy - hy) as i32)
    }
    fn count(&self) -> f64 {
        if self.set.mode == "single" { 1. } else { 2. }
    }
    fn played(&self) -> &str {
        if self.set.played.is_empty() { &self.accent } else { &self.set.played }
    }
    /// Size along and across the text, without the buttons.
    fn paper(&self) -> (f64, f64) {
        let (long, size) = (self.set.width as f64, self.set.size as f64);
        if self.live() {
            return (long, karaoke::height(size));
        }
        if self.staged() {
            return (long, size * 6.5);
        }
        (long, (size * 4. / 3. * self.count() + self.set.gap as f64 / 2. * (self.count() - 1.) + size / 2.).round())
    }
    unsafe fn style(&self) {
        let level = match (self.set.on_top, self.set.raise) {
            (false, _) => 0,
            // Above the menu bar and the Dock.
            (_, false) => 25,
            _ => 101,
        };
        send!(self.window, "setLevel:", isize => level; ());
        spaces(self.window, self.set.fullscreen_hide && !self.live());
    }
    /// Gives the window its size and, if asked, its place.
    unsafe fn arrange(&mut self, placed: bool) {
        // Everything is about the lyrics; the buttons are not to keep them from the edge of the screen.
        let (along, across) = self.paper();
        let (w, h) = if self.upright() { (across, along) } else { (along, across) };
        let from = self.origin();
        let mut p = Place { x: self.place.x + from.0, y: self.place.y + from.1, w, h };
        if placed {
            (p.x, p.y) = match (self.set.place, screens().first()) {
                (Some((x, y)), _) => (x as f64 + self.home().0, y as f64 + self.home().1),
                (_, Some(s)) if self.upright() => (s.free.x + s.free.w - w - 24., s.free.y + (s.free.h - h) / 2.),
                (_, Some(s)) => (s.free.x + (s.free.w - w) / 2., s.free.y + s.free.h - h - 24.),
                _ => (p.x, p.y),
            };
        }
        // A screen that is gone must not take the lyrics with it.
        let lost = !screens().iter().any(|s| s.all.meets(&p));
        if lost || self.set.inside {
            if let Some(s) = screen_of(&p) {
                p.x = p.x.min(s.all.x + s.all.w - w).max(s.all.x);
                p.y = p.y.min(s.all.y + s.all.h - h).max(s.all.y);
            }
        }
        (p.x, p.y) = (p.x.round(), p.y.round());
        self.around(p);
        put(self.window, self.place);
    }
    /// The window for lyrics in this place, with the buttons on the side that has room.
    unsafe fn around(&mut self, lyrics: Place) {
        if let Some(s) = screen_of(&lyrics) {
            let (middle, from, long) = if self.upright() { (lyrics.x + lyrics.w / 2., s.all.x, s.all.w) } else { (lyrics.y + lyrics.h / 2., s.all.y, s.all.h) };
            self.before = Some(overlay::bar_before(self.before, middle, from, from + long));
        }
        let (dx, dy) = self.origin();
        let (w, h) = if self.upright() { (lyrics.w + BAR, lyrics.h) } else { (lyrics.w, lyrics.h + BAR) };
        self.place = Place { x: lyrics.x - dx, y: lyrics.y - dy, w, h };
    }

    unsafe fn strip(&mut self, line: Option<usize>, words: &str) -> Rc<Strip> {
        self.strip_of(line, words, self.set.size as f64)
    }
    unsafe fn strip_of(&mut self, line: Option<usize>, words: &str, size: f64) -> Rc<Strip> {
        let look = Look {
            family: self.family.clone(),
            size,
            upright: self.upright(),
            scale: send!(self.window, "backingScaleFactor"; f64).max(1.),
            plain: rgb(&self.set.color),
            bright: rgb(self.played()),
            dark: rgb(&self.set.shadow),
        };
        // Word by word is part of the line, so a plain copy of the same text must not serve for it.
        let timed = line.and_then(|i| self.lines.get(i)).filter(|l| l.text == words);
        let count = timed.map_or(0, |l| l.words.len());
        let start = timed.and_then(|l| l.words.first().map(|w| l.time_ms + w.start));
        let known = self.strips.iter().position(|m| m.text == words && m.look == look && m.words.len() == count && m.words.first().map(|w| w.1) == start);
        let strip = match known {
            Some(i) => self.strips.remove(i),
            None => Rc::new(Strip::new(timed, words, look)),
        };
        self.strips.insert(0, strip.clone());
        self.strips.truncate(5);
        strip
    }

    fn place_buttons(&mut self) {
        self.spots.clear();
        let (long, end) = if self.upright() { (self.place.h, self.place.w) } else { (self.place.w, self.place.h) };
        let start = if self.before.unwrap_or(true) { 0. } else { end - BAR };
        let shown = match self.bar {
            Bar::Hidden => return,
            Bar::Unlock => vec![Button::Lock],
            Bar::Full => overlay::buttons(((long - 16.) / CELL) as usize, self.live() && self.record.enabled),
        };
        let (from, inset) = ((long - shown.len() as f64 * CELL) / 2., (BAR - CELL) / 2.);
        for (i, button) in shown.into_iter().enumerate() {
            let at = from + i as f64 * CELL;
            let (x, y) = if self.upright() { (start + inset, at) } else { (at, start + inset) };
            self.spots.push((Place { x, y, w: CELL, h: CELL }, button));
        }
    }
    fn hit(&self, at: (f64, f64)) -> Option<Button> {
        self.spots.iter().find(|(p, _)| p.has(at)).map(|(_, b)| *b)
    }

    /// What the buttons show.
    fn state<'a>(&'a self, record: &'a Option<String>) -> overlay::Now<'a> {
        overlay::Now { shift: self.shift.1, record: record.as_deref(), playing: self.playing, locked: self.set.locked, upright: self.upright(), mode: &self.set.mode, played: self.played() }
    }
    /// Says what the button does once the mouse has rested on it.
    unsafe fn hint(&mut self) {
        let over = self.over.filter(|_| self.grab.as_ref().is_none_or(|g| !g.moved));
        let rested = self.hover.see(over, Instant::now());
        let news = self.news.take_if(|n| n.1 < Instant::now() || self.record.on).map_or(self.news.as_ref(), |_| None);
        let shown = if news.is_some() { Some(Button::Record) } else { rested };
        let time = self.record.time();
        let wish = self.spots.iter().find(|s| shown == Some(s.1)).map(|(p, button)| {
            let words = news.map_or_else(|| overlay::hint(*button, &self.state(&time), &|text| say(text)), |n| n.0.clone());
            let button_there = Place { x: p.x + self.place.x, y: p.y + self.place.y, ..*p };
            (words, hint::Side { button: button_there, upright: self.upright(), before: self.before.unwrap_or(true) })
        });
        hint::show(self.window, wish, &self.family);
    }

    /// Decides what the window shows now and when to look again.
    unsafe fn look(&mut self) {
        let m = mouse();
        let inside = self.grab.is_some() || m.0.is_nan() || self.place.has(m);
        // It waits for the mouse to leave, and once gone it is not in the way.
        let away = self.set.pause_hide && !self.live() && !self.playing && !(inside && self.fade > 0.01);
        self.bar = match (inside && !away, self.set.locked) {
            (false, _) => Bar::Hidden,
            (_, true) => Bar::Unlock,
            _ => Bar::Full,
        };
        self.place_buttons();
        self.over = self.hit((m.0 - self.place.x, m.1 - self.place.y));
        self.hint();
        // Locked, the mouse only finds the button that unlocks.
        let through = away || self.set.locked && self.over.is_none();
        if through != self.through || self.shot.is_none() {
            self.through = through;
            send!(self.window, "setIgnoresMouseEvents:", bool => through; ());
        }
        let to = if away { 0. } else if (self.set.locked && self.set.hover_fade && inside) || (self.set.pause_fade && !self.live() && !self.playing && !inside) { 0.12 } else { 1. };
        let fading = (self.fade - to).abs() > 0.01;
        self.fade = if fading { self.fade + (to - self.fade) * 0.3 } else { to };
        self.gone = away || self.gone && fading;

        let now = self.now();
        self.rows.clear();
        self.scene = None;
        let mut rest = 0.15;
        let sheet = overlay::Sheet { lines: &self.lines, mode: &self.set.mode, title: &self.title, swap: self.swap, second: self.second };
        if self.staged() {
            let below = sheet.below(now).unwrap_or_default().to_string();
            let scene = self.stage(now, &below);
            if self.playing {
                rest = scene.wait.clamp(33, 150) as f64 / 1000.;
            }
            self.scene = Some(scene);
        } else if self.live() {
            self.board.open(&self.sheet, &self.lines);
            if self.playing && !self.board.is_empty() {
                // The band glides.
                rest = 1. / 60.;
            }
        } else {
            let texts = sheet.rows(now);
            self.set_rows(texts, now);
        }
        let alive = self.playing && self.set.words && self.rows.iter().any(|r| !r.strip.words.is_empty());
        self.wake(if fading || alive { rest.min(0.033) } else if inside { rest.min(0.06) } else if self.playing { rest } else { 0.25 });

        let shot = Shot {
            rows: self.rows.iter().map(|r| (r.strip.text.clone(), (r.sung * 2.) as i64, r.dim)).collect(),
            at: if self.scene.is_some() || self.live() { now } else { 0 },
            size: (self.place.w, self.place.h),
            over: self.over,
            bar: self.bar,
            before: self.before,
            fade: (self.fade * 255.) as u8,
            playing: self.playing,
            recording: self.record.on,
            set: self.set.clone(),
            accent: self.accent.clone(),
            family: self.family.clone(),
            look: (self.shift.1, self.sizes.0, self.sizes.1),
        };
        if self.shot.as_ref() != Some(&shot) {
            self.shot = Some(shot);
            redraw(self.view);
        }
    }
    unsafe fn wake(&mut self, pace: f64) {
        if self.pace == 0. || pace < self.pace {
            self.pace = pace;
            later("lxDeskTick:", pace);
        }
    }
    unsafe fn set_rows(&mut self, texts: Vec<(String, Option<usize>, bool)>, now: u64) {
        let (along, size) = (self.paper().0, self.set.size as f64);
        let (pad, tall) = (12., size * 4. / 3.);
        let step = tall + self.set.gap as f64 / 2.;
        for (i, (words, line, active)) in texts.into_iter().enumerate() {
            if words.is_empty() {
                continue;
            }
            let strip = self.strip(line, &words);
            let sung = if active { strip.sung(now, self.set.words) } else { 0. };
            let (width, room) = (strip.width - strip.margin * 2., along - pad * 2.);
            let left = if width > room {
                // A long line moves along with the song.
                pad - (sung - strip.margin - room / 2.).clamp(0., width - room)
            } else {
                match (self.set.align.as_str(), self.count() == 2., i) {
                    ("left", ..) | ("center", true, 0) => pad,
                    ("right", ..) | ("center", true, _) => pad + room - width,
                    _ => pad + (room - width) / 2.,
                }
            };
            // Fonts leave more or less room above and below.
            let top = size / 4. + step * i as f64 + (tall - (strip.height - strip.margin * 2.)) / 2.;
            self.rows.push(Row { left, top, sung, dim: !active, strip });
        }
    }
    unsafe fn stage(&mut self, now: u64, below: &str) -> scene::Scene {
        self.faces.choose(&self.family, self.set.vertical);
        let (along, across) = self.paper();
        let name = [LyricLineDto { words: vec![], time_ms: 0, text: self.title.clone(), translation: None, roman: None }];
        // Without lyrics the title stands there, long since sung.
        let (lines, at): (&[LyricLineDto], u64) = if self.lines.is_empty() { (&name, 60_000) } else { (&self.lines, now) };
        let order = scene::Order {
            style: &self.set.mode,
            lines,
            at,
            size: (along as i32, if below.is_empty() { across } else { across * 0.76 } as i32),
            unit: 1.,
            letters: self.set.size as f32,
            scale: 100.,
            sparks: false,
        };
        let mut scene = scene::set_up(&mut self.faces, &order);
        scene.note(&mut self.faces, below, (along as i32, across as i32), self.set.size as f64 * 0.5);
        scene
    }

    unsafe fn paint(&mut self, c: Id) {
        let (w, h) = (self.place.w, self.place.h);
        const GREY: Rgb = [24, 24, 28];
        if !self.set.backdrop.is_empty() {
            round_box(c, Rect(0., 0., w, h), 0., rgb(&self.set.backdrop), if self.gone { self.fade } else { 1. });
        }
        match self.bar {
            Bar::Full => round_box(c, Rect(0., 0., w, h), 12., GREY, 0.59),
            Bar::Unlock => self.spots.iter().for_each(|(p, _)| round_box(c, Rect(p.x, p.y, p.w, p.h), 15., GREY, 0.78)),
            Bar::Hidden => {}
        }
        let time = self.record.time();
        let now = self.state(&time);
        for (p, button) in &self.spots {
            if self.over == Some(*button) {
                round_box(c, Rect(p.x, p.y, p.w, p.h), 8., WHITE, 0.17);
            }
            overlay::icon(&mut Ink { c, middle: (p.x + p.w / 2., p.y + p.h / 2.), alpha: 0.92 }, *button, &now);
        }
        let level = self.fade * self.set.opacity as f64 / 100.;
        let (along, across) = self.paper();
        CGContextSaveGState(c);
        let (left, top) = self.origin();
        CGContextTranslateCTM(c, left, top);
        if self.upright() {
            // A quarter turn: the text runs down, the first row is on the right.
            CGContextConcatCTM(c, Matrix(0., 1., -1., 0., across, 0.));
        }
        CGContextClipToRect(c, Rect(0., 0., along, across));
        if let Some(scene) = self.scene.take() {
            let tones = Tones { ink: rgb(&self.set.color), accent: rgb(self.played()), shade: rgb(&self.set.shadow), level };
            perform(c, &scene, &mut self.faces, &tones);
            self.scene = Some(scene);
        }
        if self.live() {
            self.faces.choose(&self.family, self.set.vertical);
            let order = karaoke::Order {
                size: (along, across),
                at: self.now() as f64,
                still: !self.playing,
                letters: self.set.size as f64,
                scale: 1.,
                ink: rgb(&self.set.color),
                mark: [255; 3],
                accent: rgb(if self.set.played.is_empty() { &self.accent } else { &self.set.played }),
                level,
                // Half of a colour that is to be cut out would stay in the recording.
                ground: if self.set.backdrop.is_empty() { 0.55 } else { 1. },
                voice: &[],
                note: "",
                title: &self.title,
                say: &|text| say(text),
                words: self.sizes.0 as f64 / 100.,
                tall: self.sizes.1 as f64 / 100.,
            };
            self.board.draw(&mut Song { c, faces: &mut self.faces, shade: rgb(&self.set.shadow) }, &order);
        }
        for row in &self.rows {
            // Lines not sung yet are a little weaker.
            row.strip.draw(c, row.left, row.top, row.sung, if row.dim { level * 0.78 } else { level });
        }
        CGContextRestoreGState(c);
    }
}

unsafe extern "C" fn draw(view: Id, _: Sel, _: Rect) {
    if with(|d| d.paint(context())).is_none() {
        // It is being changed right now, and drawn afterwards.
        redraw(view);
    }
}
unsafe extern "C" fn down(view: Id, _: Sel, event: Id) {
    let at = spot_of(event, view);
    with(|d| {
        let (along, long) = if d.upright() { (at.1, d.place.h) } else { (at.0, d.place.w) };
        let pull = if along < EDGE { Pull::Begin } else if along >= long - EDGE { Pull::End } else { Pull::Whole };
        let ((x, y), (long, across)) = (d.origin(), d.paper());
        let (w, h) = if d.upright() { (across, long) } else { (long, across) };
        let lyrics = Place { x: d.place.x + x, y: d.place.y + y, w, h };
        d.hover.hush();
        hint::hide(d.window);
        d.grab = Some(Grab { mouse: mouse(), from: d.place, lyrics, pull, button: d.hit(at), moved: false });
    });
}
unsafe extern "C" fn dragged(_: Id, _: Sel, _: Id) {
    with(|d| {
        let (m, upright) = (mouse(), d.upright());
        let Some(g) = &mut d.grab else { return };
        let by = (m.0 - g.mouse.0, m.1 - g.mouse.1);
        if g.button.is_some() || d.set.locked || !g.moved && by.0.abs().max(by.1.abs()) < 3. {
            return;
        }
        g.moved = true;
        let mut p = g.from;
        if g.pull == Pull::Whole {
            let lyrics = g.lyrics;
            d.around(Place { x: lyrics.x + by.0, y: lyrics.y + by.1, ..lyrics });
            p = d.place;
        } else {
            let (old, by) = if upright { (g.from.h, by.1) } else { (g.from.w, by.0) };
            let long = (if g.pull == Pull::End { old + by } else { old - by }).clamp(240., 3000.).round();
            let back = if g.pull == Pull::Begin { old - long } else { 0. };
            if upright { (p.y, p.h) = (p.y + back, long) } else { (p.x, p.w) = (p.x + back, long) }
            d.set.width = long as u16;
        }
        d.place = p;
        put(d.window, p);
        d.look();
    });
}
unsafe extern "C" fn up(view: Id, _: Sel, event: Id) {
    let at = spot_of(event, view);
    let done = with(|d| {
        let g = d.grab.take()?;
        if g.moved {
            d.arrange(false);
            // Nothing else has changed, so the next look at the player leaves the window here.
            d.set.place = Some(d.spot());
            return Some(Err(set(json!({ "place": d.set.place, "width": d.set.width }))));
        }
        g.button.filter(|b| d.hit(at) == Some(*b)).map(Ok)
    });
    match done.flatten() {
        Some(Ok(button)) => press(button),
        Some(Err(command)) => act_now(command),
        None => {}
    }
}
unsafe extern "C" fn right(_: Id, _: Sel, _: Id) {
    press(Button::More);
}
unsafe extern "C" fn wheel(_: Id, _: Sel, event: Id) {
    // Fingers send many small steps, and more after they have left.
    if send!(event, "momentumPhase"; usize) != 0 {
        return;
    }
    let by = send!(event, "scrollingDeltaY"; f64) / if send!(event, "hasPreciseScrollingDeltas"; bool) { 14. } else { 1. };
    let step = with(|d| {
        d.wheel = if d.wheel * by < 0. { by } else { d.wheel + by };
        let step = d.wheel.trunc().clamp(-1., 1.);
        if step != 0. {
            d.wheel = 0.;
        }
        step
    });
    // Over the clock it moves the lyrics.
    if let (Some(s), Some(by)) = (step.filter(|s| *s != 0.), with(|d| (d.over == Some(Button::Time)).then_some(d.shift.0)).flatten()) {
        return act_now(json!({ "cmd": "adjust-lyric-offset", "delta_ms": if s > 0. { by } else { -by } }));
    }
    match step {
        Some(s) if s > 0. => press(Button::Larger),
        Some(s) if s < 0. => press(Button::Smaller),
        _ => {}
    }
}

/// Runs without holding on to the state, since menus and commands come back here.
unsafe fn press(button: Button) {
    let Some((now, record, (step, moved))) = with(|d| {
        d.hover.hush();
        hint::hide(d.window);
        (d.set.clone(), d.record.clone(), d.shift)
    }) else { return };
    let recording = |op: &str| json!({ "cmd": "record", "action": { "op": op } });
    let close = json!({ "cmd": "desktop-lyric", "action": { "op": "show", "on": false } });
    act_now(match button {
        Button::Prev => json!({ "cmd": "prev-track" }),
        Button::Play => json!({ "cmd": "toggle-play" }),
        Button::Next => json!({ "cmd": "next-track" }),
        Button::Record => recording("toggle"),
        Button::Lock => set(json!({ "locked": !now.locked })),
        Button::Mode => {
            let i = overlay::MODES.iter().position(|m| m.0 == now.mode).map_or(0, |i| (i + 1) % overlay::MODES.len());
            set(json!({ "mode": overlay::MODES[i].0 }))
        }
        Button::Smaller => set(json!({ "size": now.size.saturating_sub(2) })),
        Button::Larger => set(json!({ "size": now.size + 2 })),
        Button::Turn => set(json!({ "vertical": !now.vertical, "place": null })),
        Button::Close => close,
        // There is no field to type in here, so it offers what is usual. Two clicks put it back.
        Button::Time => {
            if CLOCK.with(|c| c.replace(Some(Instant::now()))).is_some_and(|t| t.elapsed() < Duration::from_millis(400)) {
                json!({ "cmd": "adjust-lyric-offset", "reset": true })
            } else {
                let to = |ms: i32| (say(&format!("{} 秒", seconds(ms, true))), ms == moved, Some(Pick::Act(json!({ "cmd": "adjust-lyric-offset", "to_ms": ms }))));
                let mut all = vec![-5000, -3000, -2000, -1500, -1000, -500, 0, 500, 1000, 1500, 2000, 3000, 5000, moved];
                all.sort_unstable();
                all.dedup();
                return menu(all.into_iter().rev().map(to).collect());
            }
        }
        Button::Color => {
            let mut items: Vec<_> = overlay::COLORS.iter().map(|(hex, name)| (say(name), *hex == now.played, Some(Pick::Act(set(json!({ "played": hex })))))).collect();
            items.push((say("自定义…"), false, Some(Pick::Palette)));
            return menu(items);
        }
        Button::More => {
            let entry = |name: &str, on: bool, command| (say(name), on, Some(Pick::Act(command)));
            let rule = || (String::new(), false, None);
            let mut items: Vec<_> = overlay::MODES.iter().map(|(id, name)| entry(name, now.mode == *id, set(json!({ "mode": id })))).collect();
            if record.enabled && now.mode == "live" {
                items.extend([
                    rule(),
                    entry(if record.on { "停止录音" } else { "开始录音" }, false, recording("toggle")),
                ]);
                if !record.on {
                    items.extend(lx_contract::RECORDS.map(|(id, name)| entry(name, record.settings.what == id, json!({ "cmd": "record", "action": { "op": "set", "settings": { "what": id } } }))));
                }
                items.extend([
                    entry("打开录音所在位置", false, recording("reveal")),
                    (say("录音设置…"), false, Some(Pick::Settings)),
                ]);
            }
            items.extend([
                rule(),
                entry("逐字点亮", now.words, set(json!({ "words": !now.words }))),
                entry("竖排", now.vertical, set(json!({ "vertical": !now.vertical, "place": null }))),
                entry("总在最前", now.on_top, set(json!({ "on_top": !now.on_top }))),
                entry("锁定歌词", now.locked, set(json!({ "locked": !now.locked }))),
                rule(),
                entry(&format!("歌词提前 {} 秒", seconds(step, false)), false, json!({ "cmd": "adjust-lyric-offset", "delta_ms": step })),
                entry(&format!("歌词延后 {} 秒", seconds(step, false)), false, json!({ "cmd": "adjust-lyric-offset", "delta_ms": -step })),
            ]);
            if moved != 0 {
                items.push(entry(&format!("恢复原来的时间（现在 {} 秒）", seconds(moved, true)), false, json!({ "cmd": "adjust-lyric-offset", "reset": true })));
            }
            items.extend([
                rule(),
                (say("桌面歌词设置…"), false, Some(Pick::Settings)),
                entry("关闭桌面歌词", false, close),
            ]);
            return menu(items);
        }
    });
}
