//! Lyrics above the desktop, in a window with transparency for every pixel. The main window hands
//! over the state a few times a second; in between the position runs on by itself, so drawing
//! needs neither the kernel nor a snapshot.
use super::*;
pub(super) use lx_contract::overlay::{COLORS, MODES};
use lx_contract::{seconds, memo::{self, Shared}, karaoke::{self, Board}, overlay::{self, Button}, sing_sheet, RecordAction, RecordDto, DesktopLyricAction, DesktopLyricDto, LyricLineDto, SingLineDto};
use serde_json::json;
use std::{rc::Rc, time::{Duration, Instant}};
use windows_sys::Win32::Graphics::Gdi as gdi;

const CLASS: &str = "LXHarnessDesktopLyricWnd";
/// Height of the strip with the buttons, in DIPs.
const BAR: i32 = 36;
const EDGE: i32 = 7;

/// A row of text as coverage, with its soft shadow.
pub(super) struct Mask {
    text: String,
    look: Look,
    pub width: i32,
    pub height: i32,
    /// Room around the text for the shadow.
    pub margin: i32,
    pub ink: Vec<u8>,
    shade: Vec<u8>,
    /// End of each word in pixels, with its start and length in milliseconds.
    words: Vec<(i32, u64, u64)>,
}
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    pub face: String,
    pub height: i32,
    pub upright: bool,
    pub weight: i32,
}

pub(super) struct Surface {
    pub dc: HDC,
    bitmap: HBITMAP,
    pub bits: *mut u32,
    pub size: (i32, i32),
}
impl Surface {
    pub unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (w, -h);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        let dc = CreateCompatibleDC(null_mut());
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        SelectObject(dc, bitmap as HGDIOBJ);
        Some(Self { dc, bitmap, bits: bits.cast(), size: (w, h) })
    }
    #[allow(clippy::mut_from_ref)]
    pub unsafe fn pixels(&self) -> &mut [u32] {
        std::slice::from_raw_parts_mut(self.bits, (self.size.0 * self.size.1) as usize)
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap as HGDIOBJ);
        }
    }
}

/// What decides about the picture, so that equal ones are not drawn again.
#[derive(Clone, PartialEq)]
struct Shot {
    rows: Vec<(String, i32, bool)>,
    /// Where the song is, if that alone changes the picture.
    at: u64,
    size: (i32, i32),
    over: Option<Button>,
    bar: Bar,
    before: Option<bool>,
    fade: u8,
    playing: bool,
    recording: bool,
    set: DesktopLyricDto,
    accent: String,
    theme_face: String,
    /// How far the lyrics are moved, and how large live draws its parts.
    look: (i32, u16, u16),
}
#[derive(Clone, Copy, PartialEq)]
enum Bar {
    Hidden,
    /// Only the button that unlocks.
    Unlock,
    Full,
}

struct Desk {
    hwnd: HWND,
    main: HWND,
    kernel: Arc<Mutex<Kernel>>,
    set: DesktopLyricDto,
    accent: String,
    theme_face: String,
    lines: Shared<LyricLineDto>,
    /// The lines with their ends and notes, for live.
    sheet: Shared<SingLineDto>,
    board: Board,
    title: String,
    /// Romanised text before the translation.
    swap: bool,
    second: bool,
    playing: bool,
    speed: f32,
    at: (u64, Instant),
    /// How far the lyrics are moved, in milliseconds.
    shift: i32,
    /// Words and bars of live, in per cent.
    sizes: (u16, u16),
    dpi: i32,
    masks: Vec<Rc<Mask>>,
    faces: scene::Faces,
    surface: Option<Surface>,
    /// A picture that is turned when it is done.
    lying: Option<Surface>,
    spots: Vec<(RECT, Button)>,
    hover: overlay::Hover<Button>,
    record: RecordDto,
    /// What stands beside the button that records, and until when.
    news: Option<(String, Instant)>,
    shot: Option<Shot>,
    /// Hidden behind a program that fills the screen.
    covered: bool,
    checked: Instant,
    fade: f32,
    /// Hidden while the music pauses, or on its way there or back. Then the backdrop goes with the words.
    gone: bool,
    moving: bool,
    /// The side of the buttons, see `overlay::bar_before`. None until the window has a place.
    before: Option<bool>,
    /// The mouse and the lyrics when they were taken.
    held: ((i32, i32), (i32, i32)),
    /// Where the window goes together with its next picture.
    going: Option<POINT>,
    pace: u32,
    through: bool,
}

thread_local! { static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) }; }

fn with<T>(f: impl FnOnce(&mut Desk) -> T) -> Option<T> {
    DESK.with(|cell| cell.try_borrow_mut().ok()?.as_mut().map(f))
}
pub(super) fn set(settings: serde_json::Value) -> KernelCommand {
    KernelCommand::DesktopLyric { action: DesktopLyricAction::Set { settings } }
}

/// Called with every tick of the main window: opens, updates or closes the lyrics.
pub(super) unsafe fn follow(main: HWND, st: &UiState, snap: &KernelSnapshot) {
    let open = snap.playback.desktop_lyrics_open && !st.is_screenshot;
    if !open {
        close();
        return;
    }
    if DESK.with(|cell| cell.borrow().is_none()) {
        create(main, st, snap);
    }
    let play = &snap.playback;
    with(|d| {
        // Never moved, it goes on looking for its usual place.
        let resized = snap.desktop_lyric.place.is_none() || d.set.width != snap.desktop_lyric.width || d.set.place != snap.desktop_lyric.place;
        let changed = d.set != snap.desktop_lyric;
        let styled = changed && (d.listed(), d.set.on_top) != (listed(&snap.desktop_lyric), snap.desktop_lyric.on_top);
        if d.set.vertical != snap.desktop_lyric.vertical {
            d.before = None;
        }
        d.set = snap.desktop_lyric.clone();
        d.accent = snap.theme.accent.clone();
        d.theme_face = face(st.fonts[0]);
        let new = !memo::same(&d.lines, &snap.lyrics_lines) || d.sheet.is_empty();
        d.lines = snap.lyrics_lines.clone();
        d.swap = snap.options.swap_lyrics;
        d.second = play.show_translation || play.show_roman;
        d.title = match &play.current_track {
            Some(t) if t.artist.is_empty() => t.title.clone(),
            Some(t) => format!("{} - {}", t.title, t.artist),
            None => "LX Music".into(),
        };
        if !d.live() {
            d.sheet = Default::default();
        } else if !snap.sing.lines.is_empty() {
            d.sheet = snap.sing.lines.clone();
        } else if new {
            d.sheet = Arc::new(sing_sheet(&d.lines, play.current_track.as_ref().map_or("", |t| &t.title)));
        }
        if let Some(news) = snap.record.news(&d.record, &|text| language::say(text).into_owned()) {
            d.news = Some((news, Instant::now() + Duration::from_secs(6)));
        }
        d.record = snap.record.clone();
        d.playing = play.playing && !play.loading;
        d.speed = play.speed_percent as f32 / 100.;
        d.shift = play.lyric_offset_ms;
        d.sizes = (snap.options.sing_words, snap.options.sing_band);
        d.at = (play.position_ms.saturating_add_signed(play.lyric_offset_ms as i64), Instant::now());
        if styled {
            d.style();
        }
        if changed {
            d.arrange(resized);
        }
        d.draw();
    });
}

pub(super) unsafe fn close() {
    // The window must go after the state, since destroying it sends messages.
    if let Some(desk) = DESK.with(|cell| cell.try_borrow_mut().ok().and_then(|mut d| d.take())) {
        hint::hide(desk.hwnd);
        DestroyWindow(desk.hwnd);
    }
}

pub(super) unsafe fn face(font: HFONT) -> String {
    let mut f: LOGFONTW = std::mem::zeroed();
    GetObjectW(font as HGDIOBJ, size_of::<LOGFONTW>() as i32, (&mut f as *mut LOGFONTW).cast());
    String::from_utf16_lossy(&f.lfFaceName).trim_end_matches('\0').to_string()
}

unsafe fn create(main: HWND, st: &UiState, snap: &KernelSnapshot) {
    let module = GetModuleHandleW(null());
    let class = wide(CLASS);
    let wc = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..std::mem::zeroed() };
    RegisterClassW(&wc);
    let style = WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
    let hwnd = CreateWindowExW(style, class.as_ptr(), wide("桌面歌词 - LX Music").as_ptr(), WS_POPUP, 0, 0, 10, 10, null_mut(), null_mut(), module, null());
    if hwnd.is_null() {
        return;
    }
    let mut desk = Desk {
        hwnd,
        main,
        kernel: st.kernel.clone(),
        set: snap.desktop_lyric.clone(),
        accent: snap.theme.accent.clone(),
        theme_face: face(st.fonts[0]),
        lines: Default::default(),
        sheet: Default::default(),
        board: Default::default(),
        title: String::new(),
        swap: false,
        second: true,
        playing: false,
        speed: 1.,
        at: (0, Instant::now()),
        shift: 0,
        sizes: (100, 100),
        dpi: st.dpi,
        masks: Vec::new(),
        faces: Default::default(),
        surface: None,
        lying: None,
        spots: Vec::new(),
        hover: Default::default(),
        record: Default::default(),
        news: None,
        shot: None,
        covered: false,
        checked: Instant::now(),
        fade: 1.,
        gone: false,
        moving: false,
        before: None,
        held: Default::default(),
        going: None,
        pace: 0,
        through: false,
    };
    desk.style();
    desk.arrange(true);
    DESK.with(|cell| *cell.borrow_mut() = Some(desk));
    ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    with(|d| {
        d.dpi = GetDpiForWindow(d.hwnd).max(96) as i32;
        d.arrange(true);
        d.rate(120);
    });
}

impl Mask {
    pub unsafe fn new(line: Option<&LyricLineDto>, text: &str, look: Look) -> Option<Self> {
        let dc = CreateCompatibleDC(null_mut());
        let family = wide(&format!("{}{}", if look.upright { "@" } else { "" }, look.face));
        // Default charset, grey smoothing.
        let font = CreateFontW(-look.height, 0, 0, 0, look.weight, 0, 0, 0, 1, 0, 0, ANTIALIASED_QUALITY as u32, 0, family.as_ptr());
        SelectObject(dc, font as HGDIOBJ);
        let extent = |part: &str| {
            let part = wide(part);
            let mut size = SIZE::default();
            GetTextExtentPoint32W(dc, part.as_ptr(), part.len() as i32 - 1, &mut size);
            size
        };
        let size = extent(text);
        let margin = look.height / 3 + 2;
        // Longer than any line of a song.
        let (w, h) = (size.cx.clamp(1, 12_000) + margin * 2, size.cy.max(1) + margin * 2);
        let mask = Surface::new(w, h).map(|surface| {
            SelectObject(surface.dc, font as HGDIOBJ);
            SetBkMode(surface.dc, TRANSPARENT as _);
            SetTextColor(surface.dc, 0xFFFFFF);
            let wide = wide(text);
            gdi::TextOutW(surface.dc, margin, margin, wide.as_ptr(), wide.len() as i32 - 1);
            GdiFlush();
            let ink: Vec<u8> = surface.pixels().iter().map(|p| (p >> 8) as u8).collect();
            let shade = scene::blur(&ink, w as usize, h as usize, (look.height as usize / 12).max(1));
            let mut words = Vec::new();
            for word in line.map(|l| l.words.as_slice()).unwrap_or_default() {
                let end = text.get(..word.to).map_or(size.cx, |sung| extent(sung).cx);
                words.push((margin + end, line.map_or(0, |l| l.time_ms) + word.start, word.duration.max(1)));
            }
            Mask { text: text.into(), look, width: w, height: h, margin, ink, shade, words }
        });
        DeleteDC(dc);
        DeleteObject(font as HGDIOBJ);
        mask
    }

    /// How far the line is sung, in pixels.
    fn sung(&self, now: u64, word_by_word: bool) -> i32 {
        if self.words.is_empty() || !word_by_word {
            return self.width;
        }
        let mut from = self.margin;
        let mut at = from;
        for (end, start, length) in &self.words {
            if now < *start {
                break;
            }
            let part = ((now - start) as f32 / *length as f32).min(1.);
            at = from + ((end - from) as f32 * part) as i32;
            from = *end;
        }
        at
    }
}

/// Programs that record only find windows that are in the taskbar.
fn listed(set: &DesktopLyricDto) -> bool {
    set.taskbar || set.mode == "live"
}
fn rgb(hex: &str) -> [u32; 3] {
    let (r, g, b) = parse_hex_rgb(hex);
    [r as u32, g as u32, b as u32]
}

/// A row in the picture that is being made.
struct Row {
    mask: Rc<Mask>,
    sung: i32,
    /// Position of the text and the part of the mask that is left out at its start.
    left: i32,
    top: i32,
    dim: bool,
}

impl Desk {
    fn px(&self, v: i32) -> i32 {
        s(v, self.dpi)
    }
    fn now(&self) -> u64 {
        self.at.0 + if self.playing { (self.at.1.elapsed().as_millis() as f32 * self.speed) as u64 } else { 0 }
    }
    fn upright(&self) -> bool {
        self.set.vertical
    }
    /// One line at a time as a picture.
    fn staged(&self) -> bool {
        scene::is(&self.set.mode)
    }
    fn live(&self) -> bool {
        self.set.mode == "live"
    }
    fn listed(&self) -> bool {
        listed(&self.set)
    }
    /// Where the lyrics begin in the window.
    fn origin(&self) -> (i32, i32) {
        match (self.before.unwrap_or(true), self.upright()) {
            (false, _) => (0, 0),
            (_, true) => (self.px(BAR), 0),
            _ => (0, self.px(BAR)),
        }
    }
    /// Where they begin seen from the place in the settings, whatever side the buttons are on.
    fn home(&self) -> (i32, i32) {
        if self.upright() { (0, 0) } else { (0, self.px(BAR)) }
    }
    fn rows(&self) -> i32 {
        if self.set.mode == "single" { 1 } else { 2 }
    }
    /// Size along and across the text, without the buttons.
    fn paper(&self) -> (i32, i32) {
        let size = self.px(self.set.size as i32);
        if self.live() {
            return (self.px(self.set.width as i32), (karaoke::height(self.set.size as f64) * self.dpi as f64 / 96.) as i32);
        }
        if self.staged() {
            return (self.px(self.set.width as i32), size * 13 / 2);
        }
        (self.px(self.set.width as i32), size * 4 / 3 * self.rows() + self.px(self.set.gap as i32) / 2 * (self.rows() - 1) + size / 2)
    }
    fn wanted(&self) -> (i32, i32) {
        let ((along, across), bar) = (self.paper(), self.px(BAR));
        if self.upright() { (across + bar, along) } else { (along, across + bar) }
    }

    unsafe fn style(&mut self) {
        let mut style = WS_EX_LAYERED | WS_EX_NOACTIVATE;
        style |= if self.listed() { WS_EX_APPWINDOW } else { WS_EX_TOOLWINDOW };
        if self.through {
            style |= WS_EX_TRANSPARENT;
        }
        SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style as isize);
        self.raise();
    }
    unsafe fn raise(&self) {
        let order = if self.set.on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        SetWindowPos(self.hwnd, order, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }

    /// Turns the buttons to the side that has room. `x` and `y` are where the lyrics begin.
    unsafe fn turn(&mut self, (x, y): (i32, i32), screen: &RECT) {
        let ((_, across), m) = (self.paper(), screen);
        let (middle, from, to) = if self.upright() { (x + across / 2, m.left, m.right) } else { (y + across / 2, m.top, m.bottom) };
        self.before = Some(overlay::bar_before(self.before, middle as f64, from as f64, to as f64));
    }
    /// Gives the window its size and, if asked, its place.
    unsafe fn arrange(&mut self, place: bool) {
        if self.moving {
            return;
        }
        // Everything is about the lyrics; the buttons are not to keep them from the edge of the screen.
        let ((along, across), upright) = (self.paper(), self.upright());
        let (w, h) = if upright { (across, along) } else { (along, across) };
        let mut r = RECT::default();
        GetWindowRect(self.hwnd, &mut r);
        let (dx, dy) = self.origin();
        let (mut x, mut y) = (r.left + dx, r.top + dy);
        let mut area = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
        if place {
            let (dx, dy) = self.home();
            (x, y) = match self.set.place {
                Some((x, y)) => (x + dx, y + dy),
                None if upright => (area.right - w - self.px(24), area.top + (area.bottom - area.top - h) / 2),
                None => (area.left + (area.right - area.left - w) / 2, area.bottom - h - self.px(24)),
            };
        }
        // A screen that is gone must not take the lyrics with it.
        let here = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let lost = MonitorFromRect(&here, MONITOR_DEFAULTTONULL).is_null();
        let m = screen(MonitorFromRect(&here, MONITOR_DEFAULTTONEAREST));
        if lost || self.set.inside {
            x = x.min(m.right - w).max(m.left);
            y = y.min(m.bottom - h).max(m.top);
        }
        self.turn((x, y), &m);
        let ((dx, dy), (w, h)) = (self.origin(), self.wanted());
        (x, y) = (x - dx, y - dy);
        if (x, y, w, h) != (r.left, r.top, r.right - r.left, r.bottom - r.top) {
            SetWindowPos(self.hwnd, null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    /// The mouse carries the window; `r` is where Windows would put it.
    unsafe fn carry(&mut self, r: &mut RECT) {
        let mut mouse = POINT::default();
        GetCursorPos(&mut mouse);
        let (from, lyrics) = self.held;
        let (x, y) = (lyrics.0 + mouse.x - from.0, lyrics.1 + mouse.y - from.1);
        let was = self.before;
        self.turn((x, y), &screen(MonitorFromPoint(mouse, MONITOR_DEFAULTTONEAREST)));
        let ((dx, dy), w, h) = (self.origin(), r.right - r.left, r.bottom - r.top);
        *r = RECT { left: x - dx, top: y - dy, right: x - dx + w, bottom: y - dy + h };
        if was != self.before {
            self.going = Some(POINT { x: r.left, y: r.top });
            self.draw();
        }
    }

    unsafe fn mask(&mut self, line: Option<usize>, text: &str) -> Option<Rc<Mask>> {
        self.mask_of(line, text, self.set.size as i32)
    }
    unsafe fn mask_of(&mut self, line: Option<usize>, text: &str, size: i32) -> Option<Rc<Mask>> {
        let family = if self.set.font.is_empty() { &self.theme_face } else { &self.set.font };
        let look = Look { face: family.clone(), height: self.px(size), upright: self.upright(), weight: 700 };
        // Word by word is part of the line, so a plain copy of the same text must not serve for it.
        let timed = line.and_then(|i| self.lines.get(i)).filter(|l| l.text == text);
        let count = timed.map_or(0, |l| l.words.len());
        let start = timed.and_then(|l| l.words.first().map(|w| l.time_ms + w.start));
        if let Some(i) = self.masks.iter().position(|m| m.text == text && m.look == look && m.words.len() == count && m.words.first().map(|w| w.1) == start) {
            let hit = self.masks.remove(i);
            self.masks.insert(0, hit.clone());
            return Some(hit);
        }
        let mask = Rc::new(Mask::new(timed, text, look)?);
        self.masks.insert(0, mask.clone());
        self.masks.truncate(5);
        Some(mask)
    }

    fn sheet(&self) -> overlay::Sheet<'_> {
        overlay::Sheet { lines: &self.lines, mode: &self.set.mode, title: &self.title, swap: self.swap, second: self.second }
    }

    unsafe fn tick(&mut self) {
        if self.checked.elapsed() > Duration::from_millis(900) {
            self.checked = Instant::now();
            let covered = self.set.fullscreen_hide && !self.live() && full_screen(self.hwnd);
            if covered != self.covered {
                self.covered = covered;
                ShowWindow(self.hwnd, if covered { SW_HIDE } else { SW_SHOWNOACTIVATE });
            }
            if self.set.raise && self.set.on_top && !covered {
                self.raise();
            }
        }
        if self.covered {
            hint::hide(self.hwnd);
            self.rate(500);
            return;
        }
        self.draw();
    }
    unsafe fn rate(&mut self, pace: u32) {
        if self.pace != pace {
            self.pace = pace;
            SetTimer(self.hwnd, 1, pace, None);
        }
    }

    unsafe fn draw(&mut self) {
        let mut r = RECT::default();
        GetWindowRect(self.hwnd, &mut r);
        let size = (r.right - r.left, r.bottom - r.top);
        let mut mouse = POINT::default();
        GetCursorPos(&mut mouse);
        let inside = self.moving || pt_in(&r, mouse.x, mouse.y);
        // It waits for the mouse to leave, and once gone it is not in the way.
        let away = self.set.pause_hide && !self.live() && !self.playing && !(inside && self.fade > 0.01);
        let bar = match (inside && !away, self.set.locked) {
            (false, _) => Bar::Hidden,
            (_, true) => Bar::Unlock,
            _ => Bar::Full,
        };
        self.place_buttons(size, bar);
        let over = self.spots.iter().find(|(b, _)| pt_in(b, mouse.x - r.left, mouse.y - r.top)).map(|(_, b)| *b);
        self.hint(over.filter(|_| !self.moving), (r.left, r.top));
        // Locked, the mouse only finds the button that unlocks.
        let through = away || self.set.locked && over.is_none();
        if through != self.through {
            self.through = through;
            self.style();
        }

        let to = if away { 0. } else if (self.set.locked && self.set.hover_fade && inside) || (self.set.pause_fade && !self.live() && !self.playing && !inside) { 0.12 } else { 1. };
        let fading = (self.fade - to).abs() > 0.01;
        self.fade = if fading { self.fade + (to - self.fade) * 0.3 } else { to };
        self.gone = away || self.gone && fading;

        let now = self.now();
        let mut rows = Vec::new();
        let (along, _) = self.paper();
        let (pad, step) = (self.px(12), self.px(self.set.size as i32) * 4 / 3 + self.px(self.set.gap as i32) / 2);
        let play = if self.staged() { Some(self.scene(now)) } else { None };
        let figure = play.is_some() || self.live();
        let texts = if figure { vec![] } else { self.sheet().rows(now) };
        for (i, (text, line, active)) in texts.into_iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            let Some(mask) = self.mask(line, &text) else { continue };
            let sung = if active { mask.sung(now, self.set.words) } else { 0 };
            let (width, room) = (mask.width - mask.margin * 2, along - pad * 2);
            let two = self.rows() == 2;
            let left = if width > room {
                // A long line moves along with the song.
                pad - (sung - mask.margin - room / 2).clamp(0, width - room)
            } else {
                match (self.set.align.as_str(), two, i) {
                    ("left", ..) | ("center", true, 0) => pad,
                    ("right", ..) | ("center", true, _) => pad + room - width,
                    _ => pad + (room - width) / 2,
                }
            };
            let top = self.px(self.set.size as i32) / 4 + step * i as i32;
            rows.push(Row { left, top, sung, dim: !active, mask });
        }
        let alive = self.playing && self.set.words && rows.iter().any(|r| !r.mask.words.is_empty());
        let rest = match &play {
            _ if !self.playing => 150,
            // The band glides.
            None if self.live() && !self.sheet.is_empty() => 16,
            Some(p) => p.0.wait.clamp(33, 150),
            None => 150,
        };
        self.rate(rest.min(if fading || alive { 33 } else if inside { 60 } else { 150 }));

        let shot = Shot {
            rows: rows.iter().map(|r| (r.mask.text.clone(), r.sung, r.dim)).collect(),
            at: if figure { now } else { 0 },
            size,
            over,
            bar,
            before: self.before,
            fade: (self.fade * 255.) as u8,
            playing: self.playing,
            recording: self.record.on,
            set: self.set.clone(),
            accent: self.accent.clone(),
            theme_face: self.theme_face.clone(),
            look: (self.shift, self.sizes.0, self.sizes.1),
        };
        if self.shot.as_ref() == Some(&shot) {
            return;
        }
        self.shot = Some(shot);
        self.paint(size, &rows, play, bar, over);
        let to = self.going.take();
        let origin = POINT { x: 0, y: 0 };
        let extent = SIZE { cx: size.0, cy: size.1 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        if let Some(surface) = &self.surface {
            UpdateLayeredWindow(self.hwnd, null_mut(), to.as_ref().map_or(null(), |p| p), &extent, surface.dc, &origin, 0, &blend, ULW_ALPHA);
        }
    }

    /// What the buttons show.
    fn state<'a>(&'a self, record: &'a Option<String>) -> overlay::Now<'a> {
        overlay::Now {
            shift: self.shift,
            record: record.as_deref(),
            playing: self.playing,
            locked: self.set.locked,
            upright: self.upright(),
            mode: &self.set.mode,
            played: if self.set.played.is_empty() { &self.accent } else { &self.set.played },
        }
    }
    /// Says what the button does once the mouse has rested on it.
    unsafe fn hint(&mut self, over: Option<Button>, (x, y): (i32, i32)) {
        let rested = self.hover.see(over, Instant::now());
        let news = self.news.take_if(|n| n.1 < Instant::now() || self.record.on).map_or(self.news.as_ref(), |_| None);
        let shown = if news.is_some() { Some(Button::Record) } else { rested };
        let time = self.record.time();
        let wish = self.spots.iter().find(|s| shown == Some(s.1)).map(|(b, button)| {
            let words = news.map_or_else(|| overlay::hint(*button, &self.state(&time), &|text| language::say(text).into_owned()), |n| n.0.clone());
            let side = hint::Side { button: [b.left + x, b.top + y, b.right + x, b.bottom + y], upright: self.upright(), before: self.before.unwrap_or(true) };
            (words, side)
        });
        hint::show(self.hwnd, wish, &self.theme_face, self.dpi);
    }
    fn place_buttons(&mut self, size: (i32, i32), bar: Bar) {
        self.spots.clear();
        let (cell, strip) = (self.px(30), self.px(BAR));
        let (length, end) = if self.upright() { (size.1, size.0) } else { (size.0, size.1) };
        let start = if self.before.unwrap_or(true) { 0 } else { end - strip } + (strip - cell) / 2;
        let shown: Vec<Button> = match bar {
            Bar::Hidden => return,
            Bar::Unlock => vec![Button::Lock],
            Bar::Full => overlay::buttons(((length - self.px(16)) / cell).max(0) as usize, self.live() && self.record.enabled),
        };
        let from = (length - shown.len() as i32 * cell) / 2;
        for (i, button) in shown.into_iter().enumerate() {
            let at = from + i as i32 * cell;
            let r = if self.upright() { rc(start, at, cell, cell) } else { rc(at, start, cell, cell) };
            self.spots.push((r, button));
        }
    }

    /// The line on its stage and what stands below it.
    fn scene(&mut self, now: u64) -> (scene::Scene, String) {
        let family = if self.set.font.is_empty() { &self.theme_face } else { &self.set.font };
        self.faces.choose_as(family, self.set.vertical);
        let below = self.sheet().below(now).map(String::from);
        let (along, across) = self.paper();
        let line = [LyricLineDto { words: vec![], time_ms: 0, text: self.title.clone(), translation: None, roman: None }];
        // Without lyrics the title stands there, long since sung.
        let (lines, at): (&[LyricLineDto], u64) = if self.lines.is_empty() { (&line, 60_000) } else { (&self.lines, now) };
        let order = scene::Order {
            style: &self.set.mode,
            lines,
            at,
            size: (along, if below.is_some() { across * 76 / 100 } else { across }),
            unit: self.dpi as f32 / 96.,
            letters: self.set.size as f32,
            scale: 100.,
            sparks: false,
        };
        (scene::set_up(&mut self.faces, &order), below.unwrap_or_default())
    }

    /// Draws one line on its stage, or the song running by, into a picture that has room for it at `origin`.
    unsafe fn figure(&mut self, bits: *mut u32, size: (i32, i32), origin: (i32, i32), play: Option<(scene::Scene, String)>) {
        let bytes = |hex: &str| rgb(hex).map(|v| v as u8);
        let (ink, shade) = (bytes(&self.set.color), bytes(&self.set.shadow));
        let accent = bytes(if self.set.played.is_empty() { &self.accent } else { &self.set.played });
        let level = self.fade as f64 * self.set.opacity as f64 / 100.;
        let (along, across) = self.paper();
        let small = self.px(self.set.size as i32) as f64 * 0.5;
        let sheet = scene::Sheet { bits, size, clip: rc(0, 0, size.0, size.1) };
        let (mut image, mut g) = (null_mut(), null_mut());
        if GdipCreateBitmapFromScan0(size.0, size.1, size.0 * 4, 0xe200b, bits.cast(), &mut image) != 0 {
            return;
        }
        if GdipGetImageGraphicsContext(image.cast(), &mut g) == 0 {
            if let Some((mut scene, below)) = play {
                scene.note(&mut self.faces, &below, (along, across), small);
                scene::paint(g, &sheet, &scene, &mut self.faces, origin, ink, accent, level, Some(shade));
            } else {
                let family = if self.set.font.is_empty() { &self.theme_face } else { &self.set.font };
                self.faces.choose_as(family, self.set.vertical);
                let u = self.dpi as f64 / 96.;
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                GdipTranslateWorldTransform(g, origin.0 as f32, origin.1 as f32, MatrixOrderPrepend);
                GdipScaleWorldTransform(g, u as f32, u as f32, MatrixOrderPrepend);
                self.board.open(&self.sheet, &self.lines);
                let order = karaoke::Order {
                    size: (along as f64 / u, across as f64 / u),
                    at: self.now() as f64,
                    still: !self.playing,
                    letters: self.set.size as f64,
                    scale: 1.,
                    ink,
                    mark: [255; 3],
                    accent,
                    level,
                    // Half of a colour that is to be cut out would stay in the recording.
                    ground: if self.set.backdrop.is_empty() { 0.55 } else { 1. },
                    voice: &[],
                    note: "",
                    title: &self.title,
                    say: &|text| language::say(text).into_owned(),
                    words: self.sizes.0 as f64 / 100.,
                    tall: self.sizes.1 as f64 / 100.,
                };
                let shade = scene::Shade { sheet, color: shade, unit: u, origin: (origin.0 as f64, origin.1 as f64) };
                self.board.draw(&mut sing::Pen { g, faces: &mut self.faces, shade: Some(shade) }, &order);
            }
            GdipDeleteGraphics(g);
        }
        GdipDisposeImage(image.cast());
    }

    unsafe fn paint(&mut self, size: (i32, i32), rows: &[Row], play: Option<(scene::Scene, String)>, bar: Bar, over: Option<Button>) {
        if self.surface.as_ref().is_none_or(|s| s.size != size) {
            self.surface = Surface::new(size.0.max(1), size.1.max(1));
        }
        let Some(surface) = &self.surface else { return };
        GdiFlush();
        let picture = surface.pixels();
        let back = rgb(&self.set.backdrop);
        let full = if self.gone { (self.fade * 255.) as u32 } else { 255 };
        let part = |c: u32| c * full / 255;
        picture.fill(if self.set.backdrop.is_empty() { 0 } else { full << 24 | part(back[0]) << 16 | part(back[1]) << 8 | part(back[2]) });
        let (w, h) = size;
        let (ox, oy) = self.origin();
        let (along, across) = self.paper();

        // Panel and buttons, drawn with premultiplied alpha straight into the picture.
        let mut image = null_mut();
        let mut g = null_mut();
        if bar != Bar::Hidden && GdipCreateBitmapFromScan0(w, h, w * 4, 0xe200b, surface.bits.cast(), &mut image) == 0 {
            if GdipGetImageGraphicsContext(image.cast(), &mut g) == 0 {
                GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
                if bar == Bar::Full {
                    gp_round_rect(g, rc(0, 0, w, h), self.px(12) as f32, Some(argb_rgb(24, 24, 28, 150)), None);
                } else if let Some((r, _)) = self.spots.first() {
                    gp_round_rect(g, *r, self.px(15) as f32, Some(argb_rgb(24, 24, 28, 200)), None);
                }
                for (r, button) in &self.spots {
                    if over == Some(*button) {
                        gp_round_rect(g, *r, self.px(8) as f32, Some(argb_rgb(255, 255, 255, 44)), None);
                    }
                    self.icon(g, r, *button);
                }
                GdipDeleteGraphics(g);
            }
            GdipDisposeImage(image.cast());
        }

        if play.is_some() || self.live() {
            let bits = surface.bits;
            if !self.upright() {
                return self.figure(bits, size, (ox, oy), play);
            }
            // A quarter turn: the text runs down, what is above comes to the right.
            if self.lying.as_ref().is_none_or(|s| s.size != (along, across)) {
                self.lying = Surface::new(along, across);
            }
            let Some(lying) = self.lying.take() else { return };
            lying.pixels().fill(0);
            self.figure(lying.bits, lying.size, (0, 0), play);
            GdiFlush();
            let picture = std::slice::from_raw_parts_mut(bits, (w * h) as usize);
            for (y, row) in lying.pixels().chunks_exact(along as usize).enumerate() {
                let to = ox + across - 1 - y as i32;
                if !(0..w).contains(&to) {
                    continue;
                }
                for (dot, below) in row.iter().zip(picture[to as usize..].iter_mut().step_by(w as usize)) {
                    let rest = 255 - (dot >> 24);
                    if rest == 255 {
                        continue;
                    }
                    // Two colours at a time; both are multiplied with their alpha already.
                    let part = |v: u32| (v * rest + 0x0080_0080) >> 8 & 0x00FF_00FF;
                    *below = if rest == 0 { *dot } else { dot + (part(*below & 0x00FF_00FF) | part(*below >> 8 & 0x00FF_00FF) << 8) };
                }
            }
            self.lying = Some(lying);
            return;
        }
        let level = (self.fade * self.set.opacity as f32 / 100. * 256.) as u32;
        let plain = rgb(&self.set.color);
        let bright = rgb(if self.set.played.is_empty() { &self.accent } else { &self.set.played });
        let dark = rgb(&self.set.shadow);
        let soft = self.px(self.set.size as i32) / 5 + 1;
        for row in rows {
            let m = &row.mask;
            // Lines not sung yet are a little weaker.
            let force = if row.dim { level * 78 / 100 } else { level };
            for my in 0..m.height {
                let y = row.top + my - m.margin;
                if y < 0 || y >= across {
                    continue;
                }
                for mx in 0..m.width {
                    let x = row.left + mx - m.margin;
                    if x < 0 || x >= along {
                        continue;
                    }
                    let i = (my * m.width + mx) as usize;
                    let shade = (m.shade[i] as u32 * 3 / 2).min(200);
                    let ink = m.ink[i] as u32;
                    if shade == 0 && ink == 0 {
                        continue;
                    }
                    let part = if row.sung >= m.width { 256 } else { ((row.sung - mx + soft / 2) * 256 / soft).clamp(0, 256) as u32 };
                    let at = if self.upright() { (x * w + ox + across - 1 - y) as usize } else { ((y + oy) * w + x) as usize };
                    let below = picture[at];
                    // Ink over shadow over what is there, each with its alpha.
                    let a = (ink * 255 + shade * (255 - ink)) / 255;
                    let a = a * force / 256;
                    let mut out = (a + (below >> 24) * (255 - a) / 255) << 24;
                    for (n, shift) in [(0, 16), (1, 8), (2, 0)] {
                        let color = (plain[n] * (256 - part) + bright[n] * part) / 256;
                        let own = (color * ink + dark[n] * shade * (255 - ink) / 255) / 255 * force / 256;
                        out |= (own + (below >> shift & 255) * (255 - a) / 255).min(255) << shift;
                    }
                    picture[at] = out;
                }
            }
        }
    }

    unsafe fn icon(&self, g: *mut GpGraphics, r: &RECT, button: Button) {
        let white = argb_rgb(255, 255, 255, 235);
        let (cx, cy) = ((r.left + r.right) as f32 / 2., (r.top + r.bottom) as f32 / 2.);
        let u = self.dpi as f32 / 96.;
        let mut pen = null_mut();
        if GdipCreatePen1(white, 1.5 * u, UnitPixel, &mut pen) != 0 {
            return;
        }
        GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
        overlay::icon(&mut Ink { g, pen, color: white, middle: (cx, cy), unit: u }, button, &self.state(&self.record.time()));
        GdipDeletePen(pen);
    }
}
/// Draws an icon around its middle.
pub(super) struct Ink {
    pub g: *mut GpGraphics,
    /// None for icons without lines.
    pub pen: *mut GpPen,
    pub color: u32,
    pub middle: (f32, f32),
    /// Pixels of a DIP.
    pub unit: f32,
}
impl Ink {
    fn at(&self, points: &[(f32, f32)]) -> Vec<PointF> {
        points.iter().map(|(x, y)| PointF { X: self.middle.0 + x * self.unit, Y: self.middle.1 + y * self.unit }).collect()
    }
}
impl overlay::Pen for Ink {
    fn line(&mut self, points: &[(f32, f32)]) {
        let points = self.at(points);
        unsafe { GdipDrawLines(self.g, self.pen, points.as_ptr(), points.len() as i32) };
    }
    fn solid(&mut self, points: &[(f32, f32)]) {
        unsafe { fill_shape(self.g, &self.at(points), self.color) };
    }
    fn dot(&mut self, x: f32, y: f32, radius: f32, color: Option<&str>) {
        unsafe { gp_circle(self.g, self.middle.0 + x * self.unit, self.middle.1 + y * self.unit, radius * self.unit, color.map_or(self.color, |hex| argb(hex, 255))) };
    }
    fn frame(&mut self, [l, t, r, b]: [f32; 4], round: f32) {
        let at = |c: f32, v: f32| (c + v * self.unit) as i32;
        let area = RECT { left: at(self.middle.0, l), top: at(self.middle.1, t), right: at(self.middle.0, r), bottom: at(self.middle.1, b) };
        unsafe { gp_round_rect(self.g, area, round * self.unit, None, Some(self.color)) };
    }
}
unsafe fn fill_shape(g: *mut GpGraphics, points: &[PointF], color: u32) {
    let mut brush = null_mut();
    if GdipCreateSolidFill(color, &mut brush) == 0 {
        GdipFillPolygon2(g, brush.cast(), points.as_ptr(), points.len() as i32);
        GdipDeleteBrush(brush.cast());
    }
}

pub(super) unsafe fn screen(monitor: HMONITOR) -> RECT {
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(monitor, &mut info);
    info.rcMonitor
}
/// Another program fills the whole screen the lyrics are on.
pub(super) unsafe fn full_screen(lyrics: HWND) -> bool {
    let front = GetForegroundWindow();
    if front.is_null() || front == GetDesktopWindow() || front == GetShellWindow() {
        return false;
    }
    let mut name = [0u16; 32];
    let length = GetClassNameW(front, name.as_mut_ptr(), 32);
    if matches!(String::from_utf16_lossy(&name[..length as usize]).as_str(), "WorkerW" | "Progman") {
        return false;
    }
    let monitor = MonitorFromWindow(lyrics, MONITOR_DEFAULTTONEAREST);
    if MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) != monitor {
        return false;
    }
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    let mut r = RECT::default();
    GetMonitorInfoW(monitor, &mut info);
    GetWindowRect(front, &mut r);
    let m = info.rcMonitor;
    r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

/// Runs without holding on to the state, since menus and commands send messages.
unsafe fn act(button: Button) {
    let Some((h, main, kernel, now)) = with(|d| {
        d.hover.hush();
        hint::hide(d.hwnd);
        (d.hwnd, d.main, d.kernel.clone(), d.set.clone())
    }) else { return };
    let send = |cmd| {
        let _ = kernel.lock().unwrap().execute(cmd);
    };
    match button {
        Button::Prev => send(KernelCommand::PrevTrack),
        Button::Play => send(KernelCommand::TogglePlay),
        Button::Next => send(KernelCommand::NextTrack),
        Button::Record => {
            if let Err(e) = kernel.lock().unwrap().execute(KernelCommand::Record { action: RecordAction::Toggle }) {
                with(|d| d.news = Some((language::say(&e).into_owned(), Instant::now() + Duration::from_secs(6))));
            }
        }
        Button::Lock => send(set(json!({ "locked": !now.locked }))),
        Button::Mode => {
            let i = MODES.iter().position(|m| m.0 == now.mode).map_or(0, |i| (i + 1) % MODES.len());
            send(set(json!({ "mode": MODES[i].0 })));
        }
        Button::Smaller => send(set(json!({ "size": now.size.saturating_sub(2) }))),
        Button::Larger => send(set(json!({ "size": now.size + 2 }))),
        Button::Turn => send(set(json!({ "vertical": !now.vertical, "place": null }))),
        Button::Color => {
            let mut labels: Vec<String> = COLORS.iter().map(|(hex, name)| format!("{}{name}", if *hex == now.played { "✓  " } else { "     " })).collect();
            labels.push("     自定义…".into());
            match tray::menu(h, &labels) {
                0 => {}
                i if i <= COLORS.len() => send(set(json!({ "played": COLORS[i - 1].0 }))),
                _ => {
                    if let Some(color) = pick_color(h, &now.played) {
                        send(set(json!({ "played": color })));
                    }
                }
            }
        }
        Button::Time => stage::clock_click(main),
        Button::More => menu(h, main, &kernel),
        Button::Close => send(KernelCommand::DesktopLyric { action: DesktopLyricAction::Show { on: false } }),
    }
    PostMessageW(main, WM_TIMER, 1, 0);
}

unsafe fn menu(h: HWND, main: HWND, kernel: &Arc<Mutex<Kernel>>) {
    let (now, offset, step, record) = {
        let snap = kernel.lock().unwrap().snapshot("Win32");
        (snap.desktop_lyric.clone(), snap.playback.lyric_offset_ms, snap.options.lyric_step as i32, snap.record.clone())
    };
    let mark = |on: bool, text: &str| format!("{}{text}", if on { "✓  " } else { "     " });
    let mut items: Vec<(String, Option<KernelCommand>)> = Vec::new();
    for (id, name) in MODES {
        items.push((mark(now.mode == id, name), Some(set(json!({ "mode": id })))));
    }
    items.push((String::new(), None));
    if record.enabled && now.mode == "live" {
        let act = |action| Some(KernelCommand::Record { action });
        items.push((if record.on { "     停止录音" } else { "     开始录音" }.into(), act(RecordAction::Toggle)));
        if !record.on {
            let set = |what: &str| act(RecordAction::Set { settings: json!({ "what": what }) });
            items.extend(lx_contract::RECORDS.map(|(id, name)| (mark(record.settings.what == id, name), set(id))));
        }
        items.push(("     打开录音所在位置".into(), act(RecordAction::Reveal)));
        items.push(("     录音设置…".into(), None));
        items.push((String::new(), None));
    }
    items.push((mark(now.words, "逐字点亮"), Some(set(json!({ "words": !now.words })))));
    items.push((mark(now.vertical, "竖排"), Some(set(json!({ "vertical": !now.vertical, "place": null })))));
    items.push((mark(now.on_top, "总在最前"), Some(set(json!({ "on_top": !now.on_top })))));
    items.push((mark(now.locked, "锁定歌词"), Some(set(json!({ "locked": !now.locked })))));
    items.push((String::new(), None));
    let (by, at) = (seconds(step, false), seconds(offset, true));
    let shift = |delta_ms, reset| Some(KernelCommand::AdjustLyricOffset { delta_ms, reset, to_ms: None });
    items.push((format!("     歌词提前 {by} 秒"), shift(step, false)));
    items.push((format!("     歌词延后 {by} 秒"), shift(-step, false)));
    if offset != 0 {
        items.push((format!("     恢复原来的时间（现在 {at} 秒）"), shift(0, true)));
    }
    items.push((String::new(), None));
    items.push(("     桌面歌词设置…".into(), None));
    items.push(("     关闭桌面歌词".into(), Some(KernelCommand::DesktopLyric { action: DesktopLyricAction::Show { on: false } })));
    let labels: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
    let Some(chosen) = tray::menu(h, &labels).checked_sub(1) else { return };
    match items.swap_remove(chosen).1 {
        Some(cmd) => {
            let _ = kernel.lock().unwrap().execute(cmd);
        }
        None => settings::open(main, "desktop"),
    }
}

/// The colour dialog of Windows. `None` when cancelled.
pub(super) unsafe fn pick_color(h: HWND, old: &str) -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::{ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW};
    thread_local! { static OWN: RefCell<[u32; 16]> = const { RefCell::new([0xFFFFFF; 16]) }; }
    let mut own = OWN.with(|c| *c.borrow());
    let mut dialog: CHOOSECOLORW = std::mem::zeroed();
    dialog.lStructSize = size_of::<CHOOSECOLORW>() as u32;
    dialog.hwndOwner = h;
    dialog.rgbResult = colorref(if old.is_empty() { "#FA2D48" } else { old });
    dialog.lpCustColors = own.as_mut_ptr();
    dialog.Flags = CC_FULLOPEN | CC_RGBINIT;
    let ok = ChooseColorW(&mut dialog) != 0;
    OWN.with(|c| *c.borrow_mut() = own);
    let c = dialog.rgbResult;
    ok.then(|| format!("#{:02X}{:02X}{:02X}", c & 255, c >> 8 & 255, c >> 16 & 255))
}

unsafe extern "system" fn proc(h: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let point = || ((lparam & 0xFFFF) as i16 as i32, (lparam >> 16 & 0xFFFF) as i16 as i32);
    match msg {
        WM_TIMER => {
            with(|d| d.tick());
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_NCHITTEST => with(|d| {
            let (x, y) = point();
            let mut r = RECT::default();
            GetWindowRect(h, &mut r);
            if d.spots.iter().any(|(b, _)| pt_in(b, x - r.left, y - r.top)) {
                return HTCLIENT;
            }
            let edge = d.px(EDGE);
            match d.upright() {
                _ if d.set.locked => HTTRANSPARENT as u32,
                false if x < r.left + edge => HTLEFT,
                false if x >= r.right - edge => HTRIGHT,
                true if y < r.top + edge => HTTOP,
                true if y >= r.bottom - edge => HTBOTTOM,
                _ => HTCAPTION,
            }
        })
        .unwrap_or(HTCLIENT) as i32 as LRESULT,
        WM_LBUTTONUP => {
            let (x, y) = point();
            if let Some(Some(button)) = with(|d| d.spots.iter().find(|(r, _)| pt_in(r, x, y)).map(|(_, b)| *b)) {
                act(button);
            }
            0
        }
        WM_RBUTTONUP | WM_NCRBUTTONUP => {
            act(Button::More);
            0
        }
        // A double click on the caption would fill the screen.
        WM_NCLBUTTONDBLCLK => 0,
        WM_MOUSEWHEEL => {
            let (mut at, up) = (POINT { x: lparam as i16 as i32, y: (lparam >> 16) as i16 as i32 }, (wparam >> 16) as i16 > 0);
            ScreenToClient(h, &mut at);
            // Over the clock it moves the lyrics, elsewhere it sets the letters.
            match with(|d| d.spots.iter().any(|(r, b)| *b == Button::Time && pt_in(r, at.x, at.y)).then(|| d.kernel.clone())).flatten() {
                Some(kernel) => {
                    let mut kernel = kernel.lock().unwrap();
                    let step = kernel.snapshot("Win32").options.lyric_step as i32;
                    let _ = kernel.execute(KernelCommand::AdjustLyricOffset { delta_ms: if up { step } else { -step }, reset: false, to_ms: None });
                }
                None => act(if up { Button::Larger } else { Button::Smaller }),
            }
            0
        }
        WM_ENTERSIZEMOVE => {
            with(|d| {
                d.moving = true;
                let (mut mouse, mut r, (dx, dy)) = (POINT::default(), RECT::default(), d.origin());
                GetCursorPos(&mut mouse);
                GetWindowRect(h, &mut r);
                d.held = ((mouse.x, mouse.y), (r.left + dx, r.top + dy));
            });
            0
        }
        WM_MOVING => {
            with(|d| d.carry(&mut *(lparam as *mut RECT)));
            1
        }
        WM_SIZE => {
            with(|d| {
                if d.moving {
                    let length = if d.upright() { point().1 } else { point().0 };
                    d.set.width = (length * 96 / d.dpi).clamp(240, 3000) as u16;
                    d.draw();
                }
            });
            0
        }
        WM_EXITSIZEMOVE => {
            let done = with(|d| {
                d.moving = false;
                d.arrange(false);
                let mut r = RECT::default();
                GetWindowRect(h, &mut r);
                let ((dx, dy), (hx, hy)) = (d.origin(), d.home());
                (d.kernel.clone(), set(json!({ "place": [r.left + dx - hx, r.top + dy - hy], "width": d.set.width })))
            });
            if let Some((kernel, cmd)) = done {
                let _ = kernel.lock().unwrap().execute(cmd);
            }
            0
        }
        WM_DPICHANGED => {
            with(|d| {
                d.dpi = (wparam & 0xFFFF) as i32;
                let moving = std::mem::replace(&mut d.moving, false);
                d.arrange(false);
                d.moving = moving;
            });
            0
        }
        WM_CLOSE => {
            act(Button::Close);
            0
        }
        _ => DefWindowProcW(h, msg, wparam, lparam),
    }
}
