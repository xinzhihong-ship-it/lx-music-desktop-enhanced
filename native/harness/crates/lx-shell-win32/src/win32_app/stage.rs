//! The lyrics page: a large cover beside large lines on a background in the colours of the cover.
use super::*;
use kit::{Pane, CENTER, LEFT};
use lx_contract::{memo::Shared, seconds, Artwork, CommentAction, LyricLineDto, VideoAction};
use std::time::{Duration, Instant};
use tray::Item;

type Rgb = [f32; 3];
const WHITE: Rgb = [255.; 3];
/// The lines stay where the wheel put them for this long.
const BROWSE: Duration = Duration::from_secs(4);

/// Part of a line that fits the width.
pub(super) struct Row {
    pub from: usize,
    pub to: usize,
    pub width: i32,
}
struct Block {
    top: i32,
    height: i32,
    rows: Vec<Row>,
    translation: bool,
    roman: bool,
}
impl Block {
    /// The whole block counts, including wrapped words, translation and romanisation.
    fn centered(&self, screen: i32) -> i32 {
        self.top + self.height / 2 - screen / 2
    }
}

/// The first and last blocks must both reach the guide, even if the song is shorter than the view.
fn browse_offset(blocks: &[Block], screen: i32, offset: f32) -> f32 {
    let (Some(first), Some(last)) = (blocks.first(), blocks.last()) else { return 0. };
    let start = first.centered(screen);
    let end = last.centered(screen).max(start);
    offset.clamp(start as f32, end as f32)
}

#[derive(PartialEq)]
struct Shape {
    width: i32,
    dpi: i32,
    family: String,
    size: u32,
    weight: u32,
    /// Per cent of the usual size.
    scale: i32,
    translation: bool,
    roman: bool,
}

pub(super) struct Stage {
    /// Comments or the search for other lyrics take the place of the lines.
    pub comments: (bool, bool, bool),
    fonts: [HFONT; 2],
    shape: Option<Shape>,
    lines: Shared<LyricLineDto>,
    blocks: Vec<Block>,
    offset: f32,
    drawn: Option<Instant>,
    browsed: Option<Instant>,
    /// The line that tells where one scrolled to was on the last picture.
    aimed: bool,
    cover: Option<(Arc<Artwork>, Rgb)>,
    faces: scene::Faces,
    pub sing: sing::Singing,
    quick: Option<Quick>,
    /// The words beside the cover in the last picture.
    column: Option<RECT>,
}
/// What the last whole picture said about the lines, so that they can move without the rest.
struct Quick {
    area: RECT,
    view: RECT,
    paint: Paint,
    /// Where their places stand among those that can be clicked.
    hits: (usize, usize),
}
impl Default for Stage {
    fn default() -> Self {
        Self {
            comments: (false, false, false),
            fonts: [null_mut(); 2],
            shape: None,
            lines: Default::default(),
            blocks: Vec::new(),
            offset: 0.,
            drawn: None,
            browsed: None,
            aimed: false,
            cover: None,
            faces: Default::default(),
            sing: Default::default(),
            quick: None,
            column: None,
        }
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        for font in self.fonts {
            if !font.is_null() {
                unsafe { DeleteObject(font as HGDIOBJ) };
            }
        }
    }
}

fn mix(a: Rgb, b: Rgb, part: f32) -> Rgb {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
}
fn solid(c: Rgb, alpha: u8) -> u32 {
    argb_rgb(c[0] as u8, c[1] as u8, c[2] as u8, alpha)
}
fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0] as u8, c[1] as u8, c[2] as u8)
}
fn bright(c: Rgb) -> f32 {
    c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11
}
/// Dark enough for white text, whatever the picture looks like.
fn dark(c: Rgb, level: f32) -> Rgb {
    c.map(|v| v * level / bright(c).max(level))
}

/// The same colour as light.
fn light(c: Rgb) -> Rgb {
    mix(c.map(|v| (v * 170. / bright(c).max(12.)).min(255.)), WHITE, 0.25)
}

fn rgb(c: &str) -> Rgb {
    let (r, g, b) = parse_hex_rgb(c);
    [r as f32, g as f32, b as f32]
}
/// What is written on a button filled with the colour of the words.
pub(super) fn over(ink: &str) -> &'static str {
    if bright(rgb(ink)) < 128. { "#FFFFFF" } else { "#2B2226" }
}
/// The colours of the page: behind the words, the words, and what stands out among them.
#[derive(Clone, Copy)]
struct Paint {
    upper: Rgb,
    lower: Rgb,
    ink: Rgb,
    accent: Rgb,
}
impl Paint {
    /// Those of a cover, unless the user or the layout names others. A colour of one's own is taken as it is.
    fn of(base: Rgb, layout: &lx_contract::LayoutTokens, theme: &str) -> Self {
        let own = !layout.lyric_back.is_empty();
        let (upper, lower) = if own { (rgb(&layout.lyric_back), rgb(&layout.lyric_back)) } else { ground(base) };
        let ink = match layout.lyric_ink.as_str() {
            "" if own => rgb(lx_contract::ink_on(&layout.lyric_back)),
            "" => WHITE,
            ink => rgb(ink),
        };
        let paint = Self { upper, lower, ink, accent: WHITE };
        Self { accent: paint.lift(if own { rgb(theme) } else { base }), ..paint }
    }
    /// The same colour, to be seen on this page.
    fn lift(&self, c: Rgb) -> Rgb {
        if lx_contract::ink_on(&hex(self.upper)) == "#FFFFFF" { light(c) } else { dark(c, 90.) }
    }
    fn back(&self, area: RECT, y: i32) -> Rgb {
        mix(self.upper, self.lower, ((y - area.top) as f32 / (area.bottom - area.top).max(1) as f32).clamp(0., 1.))
    }
}
/// How the colours chosen in the settings look together.
pub(super) unsafe fn sample(p: &mut Pane, snap: &KernelSnapshot, r: RECT) {
    let paint = Paint::of([90., 60., 70.], &themes::seen(p.st, snap), &p.th.accent);
    let (dc, g) = (p.dc, p.g);
    if g.is_null() {
        return;
    }
    if !themes::lyrics(p.st, snap, dc, g, r) {
        gradient(g, r, solid(paint.upper, 255), solid(paint.lower, 255));
    }
    let faint = hex(mix(paint.back(r, (r.top + r.bottom) / 2), paint.ink, 0.45));
    let row = |top: i32, height: i32| RECT { left: r.left + p.px(18), right: r.right - p.px(18), top: r.top + top, bottom: r.top + top + height };
    let (first, second) = (row(p.px(12), p.px(32)), row(p.px(46), p.px(24)));
    p.text(kit::HEADING, first, "正在唱的一句", &hex(paint.ink), LEFT);
    p.text(kit::BODY, second, "其他句和译文", &faint, LEFT);
}
/// Whether the page is dark, for the buttons of the window that lie on it.
pub(super) fn is_dark(layout: &lx_contract::LayoutTokens) -> bool {
    layout.lyric_back.is_empty() || lx_contract::ink_on(&layout.lyric_back) == "#FFFFFF"
}

/// Break before a word that does not fit. Chinese breaks anywhere.
pub(super) fn wrap(text: &str, max: i32, measure: impl Fn(&str) -> i32) -> Vec<Row> {
    let mut rows = Vec::new();
    let (mut from, mut good, mut width) = (0, 0, 0);
    let mut last = '\0';
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        let may_break = at == text.len() || c == ' ' || c >= '\u{2e80}' || last >= '\u{2e80}';
        // Closing marks stay with the word before them.
        let bound = matches!(c, '，' | '。' | '！' | '？' | '、' | '」' | '』' | '）' | '》' | '；' | '：' | '…' | '”' | '’');
        last = c;
        if !may_break || (bound && at != text.len()) || at <= from {
            continue;
        }
        let wide = measure(&text[from..at]);
        if wide > max && good > from {
            rows.push(Row { from, to: good, width });
            from = good + text[good..].len() - text[good..].trim_start().len();
            good = at.max(from);
            width = measure(&text[from..good]);
        } else {
            (good, width) = (at, wide);
        }
    }
    if good > from || rows.is_empty() {
        rows.push(Row { from, to: text.len(), width });
    }
    rows
}

/// Where the second line of a name starts. A name without a space, as many files have, breaks where the line is full.
fn first_row(text: &str, max: i32, measure: impl Fn(&str) -> i32) -> usize {
    let rows = wrap(text, max, &measure);
    if measure(&text[..rows[0].to]) <= max {
        return rows.get(1).map_or(text.len(), |r| r.from);
    }
    text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|&to| measure(&text[..to]) <= max).last().unwrap_or(text.len())
}

impl Stage {
    /// The actual text column, including a custom cover size or a sidebar on the right.
    pub(super) fn preview(&self) -> Option<RECT> {
        self.quick.as_ref().and(self.column)
    }

    pub fn wheel(&mut self, amount: i32) {
        self.offset -= amount as f32;
        self.browsed = Some(Instant::now());
    }
    /// Back to the line that plays.
    pub fn follow(&mut self) {
        self.browsed = None;
    }

    unsafe fn arrange(&mut self, dc: HDC, shape: Shape, lines: &Shared<LyricLineDto>) {
        if self.shape.as_ref() == Some(&shape) && Arc::ptr_eq(&self.lines, lines) {
            return;
        }
        let new_song = !Arc::ptr_eq(&self.lines, lines);
        let fonts_fit = self.shape.as_ref().is_some_and(|s| s.dpi == shape.dpi && s.family == shape.family && s.size == shape.size && s.weight == shape.weight && s.scale == shape.scale);
        if !fonts_fit {
            for font in self.fonts {
                if !font.is_null() {
                    DeleteObject(font as HGDIOBJ);
                }
            }
            typography::clear();
            let family = if shape.family.trim().is_empty() { "Microsoft YaHei UI" } else { &shape.family };
            let size = shape.size.clamp(15, 18) as i32;
            self.fonts = [make_font(shape.dpi, (size + 13) * shape.scale / 100, 700, family), make_font(shape.dpi, (size + 1) * shape.scale / 100, 400, family)];
        }
        let px = |v| s(v, shape.dpi);
        let font = self.fonts[0];
        let measure = |t: &str| typography::width(dc, font, t);
        let (row, note) = (px(ROW) * shape.scale / 100, px(NOTE) * shape.scale / 100);
        let mut top = 0;
        self.blocks = lines
            .iter()
            .map(|line| {
                let rows = wrap(&line.text, shape.width - px(8), measure);
                let has = |on: bool, text: &Option<String>| on && text.as_ref().is_some_and(|t| !t.trim().is_empty());
                let (translation, roman) = (has(shape.translation, &line.translation), has(shape.roman, &line.roman));
                let height = rows.len() as i32 * row + (translation as i32 + roman as i32) * note;
                let block = Block { top, height, rows, translation, roman };
                top += height + px(GAP);
                block
            })
            .collect();
        self.lines = lines.clone();
        self.shape = Some(shape);
        self.browsed = None;
        if new_song {
            self.drawn = None;
        }
    }
}

/// The buttons at the top, and the name of the one that is a picture.
const TOP: i32 = 34;
const MORE: &str = "更多";
/// How far the time of the line one scrolled to stands out to the left of the lines.
const AIM: i32 = 42;
const ROW: i32 = 40;
const NOTE: i32 = 25;
const GAP: i32 = 20;

/// From the right edge. Video and comment controls belong to their own panels.
fn top_buttons(full: bool, offset: i32, popover: &ActivePopover) -> Vec<(String, i32, bool, HitAction)> {
    let open = |what| HitAction::OpenDropdown(what, RECT::default());
    let time = if offset == 0 { "时间".into() } else { format!("{}s", seconds(offset, true)) };
    vec![
        (if full { "退出全屏" } else { "全屏" }.into(), if full { 80 } else { 58 }, false, HitAction::Later(PostAction::FullScreen)),
        (MORE.into(), 38, false, HitAction::Later(PostAction::StageMenu)),
        ("Aa".into(), 44, *popover == ActivePopover::LyricLooks, open(ActivePopover::LyricLooks)),
        (time, 58, offset != 0 || *popover == ActivePopover::LyricTime, open(ActivePopover::LyricTime)),
    ]
}

unsafe fn gradient(g: *mut GpGraphics, r: RECT, top: u32, bottom: u32) {
    let area = RectF { X: r.left as f32, Y: r.top as f32 - 0.5, Width: (r.right - r.left) as f32, Height: (r.bottom - r.top) as f32 + 1. };
    let mut brush: *mut GpLineGradient = null_mut();
    if GdipCreateLineBrushFromRect(&area, top, bottom, LinearGradientModeVertical, WrapModeTileFlipXY, &mut brush) == 0 {
        GdipFillRectangleI(g, brush.cast(), r.left, r.top, r.right - r.left, r.bottom - r.top);
        GdipDeleteBrush(brush.cast());
    }
}

/// A pure red or blue would glare over the whole page. As bright as before, and calmer colours stay as they are.
fn calm(c: Rgb, level: f32) -> Rgb {
    let spread = c.iter().copied().fold(0., f32::max) - c.iter().copied().fold(255., f32::min);
    mix([bright(c); 3], c, (level * 1.1 / spread.max(1.)).min(1.))
}
fn ground(base: Rgb) -> (Rgb, Rgb) {
    (calm(dark(base, 74.), 74.), calm(dark(base, 34.), 34.))
}
/// The list of what plays, a download or a part of the player lies over the lines: those alone would cover it.
pub(super) fn below(st: &UiState) -> bool {
    let under = |r: &RECT| st.screen.holes.iter().any(|h| h.left < r.right && r.left < h.right && h.top < r.bottom && r.top < h.bottom);
    st.stage.quick.as_ref().is_some_and(|q| under(&q.view))
}
/// Draws the lines alone. Only for a picture in which nothing else changed.
pub(super) unsafe fn quick(st: &mut UiState, dc: HDC, part: RECT) -> bool {
    let covered = below(st);
    let Some(mut quick) = st.stage.quick.take() else { return false };
    let r = quick.view;
    let within = part.left >= r.left - s(AIM, st.dpi) && part.top >= r.top && part.right <= quick.area.right && part.bottom <= r.bottom;
    if !within || covered || st.page != "lyrics" || st.popover != ActivePopover::None || st.notice_until.is_some() || quick.hits.1 > st.hits.len() {
        return false;
    }
    let snap = st.kernel.lock().unwrap().snapshot("Windows Native · Apple & LX Full Plugins");
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        return false;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
    let paint = quick.paint;
    if !themes::lyrics(st, &snap, dc, g, quick.area) {
        gradient(g, quick.area, solid(paint.upper, 255), solid(paint.lower, 255));
    }
    let after = st.hits.split_off(quick.hits.1);
    st.hits.truncate(quick.hits.0);
    let mut stage = std::mem::take(&mut st.stage);
    lines(&mut Pane::new(dc, g, st, &snap, quick.area), &snap, &mut stage, quick.view, paint);
    quick.hits.1 = st.hits.len();
    st.hits.extend(after);
    stage.quick = Some(quick);
    st.stage = stage;
    GdipDeleteGraphics(g);
    true
}

/// `area` is everything beside the sidebar and the player bar.
pub(super) unsafe fn render(mut p: Pane, snap: &KernelSnapshot) {
    if p.g.is_null() {
        return;
    }
    let mut stage = std::mem::take(&mut p.st.stage);
    stage.quick = None;
    draw(&mut p, snap, &mut stage);
    p.st.stage = stage;
}

unsafe fn draw(p: &mut Pane, snap: &KernelSnapshot, stage: &mut Stage) {
    // The colours reach up to the edge of the window, the rest stays below its buttons.
    let whole = p.area;
    let a = RECT { top: whole.top + frame::lead(), ..whole };
    let play = &snap.playback;
    let base = match &snap.artwork {
        Some(art) => {
            if !stage.cover.as_ref().is_some_and(|(old, _)| Arc::ptr_eq(old, art)) {
                stage.cover = Some((art.clone(), lx_contract::dominant(art)));
            }
            stage.cover.as_ref().unwrap().1
        }
        None => {
            stage.cover = None;
            let (r, g, b) = parse_hex_rgb(&p.th.accent);
            mix([r as f32, g as f32, b as f32], [90., 90., 110.], 0.45)
        }
    };
    let paint = Paint::of(base, &themes::seen(p.st, snap), &p.th.accent);
    let (ink, words) = (paint.ink, hex(paint.ink));
    let back = |y: i32| paint.back(whole, y);
    // The sections do not overlap, so that a partial picture costs little.
    let (dc, g) = (p.dc, p.g);
    if !themes::lyrics(p.st, snap, dc, g, whole) {
        gradient(g, whole, solid(paint.upper, 255), solid(paint.lower, 255));
    }

    let pad = p.px(28);
    let bar = a.top + p.px(16);
    let pill = |p: &mut Pane, r: RECT, label: &str, on: bool, action: HitAction| {
        if own::hidden(label) {
            return;
        }
        let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
        p.fill(r, 99, Some(solid(ink, if on { 230 } else if hover { 56 } else { 30 })), None);
        let color = if !on { words.clone() } else if ink == WHITE && snap.layout.lyric_back.is_empty() { hex(dark(base, 60.)) } else { over(&words).into() };
        p.text(kit::CAPTION, r, label, &color, CENTER);
        p.hit(r, action);
    };
    let inset = pad.min(((a.right - a.left - p.px(260)) / 2).max(p.px(4)));
    let gap = p.px(4);
    let close = p.px(64).min(((a.right - a.left - 2 * inset) / 5 - gap).max(1));
    let r = rc(a.left + inset, bar, close, p.px(TOP));
    pill(p, r, "收起", false, HitAction::ToggleLyricsStage);
    let start = r.right + gap;
    let mut right = a.right - inset;
    let talk = &snap.comments;
    let finding = snap.lyric_finder.open && !talk.open && !snap.video.showing;
    let tuning = snap.song_key.open && !talk.open && !finding && !snap.video.showing;
    if stage.comments != (talk.open, finding, tuning) {
        stage.comments = (talk.open, finding, tuning);
        p.st.scroll_y = 0;
    }
    let film = &snap.video;
    let full = p.st.screen.full.is_some();
    let offset = if snap.lyrics_lines.is_empty() { 0 } else { play.lyric_offset_ms };
    let mut buttons = top_buttons(full, offset, &p.st.popover);
    own::arrange(&mut buttons, |b| b.0.clone());
    let standard = buttons.len();
    for (label, action) in own::buttons("lyrics") {
        let w = (language::width(p.dc, p.st.fonts[kit::CAPTION], &label) * 96 / p.st.dpi + 24).min(160);
        buttons.push((label, w, false, action));
    }
    // Keep the built-in buttons even if larger type or a translation takes extra room.
    let texts: Vec<i32> = buttons.iter().map(|b| language::width(p.dc, p.st.fonts[kit::CAPTION], &b.0) * 96 / p.st.dpi).collect();
    let wide = |i: usize, w: i32| w.max((texts[i] + 20).min(180));
    let tight = p.px(buttons.iter().enumerate().map(|(i, b)| wide(i, b.1) + 8).sum()) > right - start;
    for (i, (label, w, on, action)) in buttons.into_iter().enumerate() {
        let mut width = p.px(if tight { (texts[i] + 10).clamp(28, 170) } else { wide(i, w) });
        if tight && i < standard {
            let remaining = (standard - i) as i32;
            let room = right - start - gap * (remaining - 1);
            let reserve = (room / remaining).min(p.px(34));
            width = width.min(room - reserve * (remaining - 1));
        }
        if right - width < start || width <= 0 {
            break;
        }
        let r = rc(right - width, bar, width, p.px(TOP));
        let action = match action {
            HitAction::OpenDropdown(what, _) => {
                if p.st.popover == what {
                    p.st.popover_anchor = r;
                }
                p.hint(r, if what == ActivePopover::LyricLooks { "歌词样式" } else { "调整时间…" });
                HitAction::OpenDropdown(what, r)
            }
            other => other,
        };
        if label == MORE {
            pill(p, r, "", on, action);
            p.hint(r, "更多");
            draw_apple_icon(p.g, (r.left + r.right) as f32 / 2., (r.top + r.bottom) as f32 / 2., p.px(14) as f32, AppleIcon::More, solid(ink, 235));
        } else {
            pill(p, r, &label, on, action);
        }
        right = r.left - p.px(if tight { 4 } else { 8 });
    }

    let top = bar + p.px(TOP + 14);
    // Cover and names.
    let room = a.bottom - top - p.px(24);
    let w = a.right - a.left - pad * 2;
    let moving = bars::wanted(snap);
    let (title, artist) = match &play.current_track {
        Some(t) => {
            let parts: Vec<&str> = [t.artist.as_str(), t.album.as_str()].into_iter().filter(|v| !v.is_empty()).collect();
            (t.title.clone(), parts.join(" — "))
        }
        None => ("LX Music".into(), "还没有播放歌曲".into()),
    };
    // A long name takes a second line, and what is longer than that ends in dots.
    let font = p.st.fonts[kit::HEADING];
    let (dc, high) = (p.dc, p.px(29));
    let split = |width: i32| {
        first_row(&title, width, |t| typography::width(dc, font, t))
    };
    let under_cover = |rows: i32| 18 + 29 * rows + 24 + if film.showing { 8 } else { 6 + deck::HEIGHT } + if moving { 56 } else { 0 };
    let one = (w * 38 / 100).min(room - p.px(under_cover(1))).clamp(p.px(120), p.px(400));
    let two = !film.showing && split(one) < title.len();
    let names = p.px(under_cover(if two { 2 } else { 1 }));
    let side = (w * 38 / 100).min(room - names).clamp(p.px(120), p.px(400));
    let cover = if film.showing {
        // The picture takes the place of cover and lines, the comments stay beside it.
        let width = if talk.open { w * 60 / 100 } else { w };
        let r = video::fit(rc(a.left + pad, top, width, room - names), film.width, film.height);
        RECT { left: a.left + pad + (width - (r.right - r.left)) / 2, ..r }
    } else {
        rc(a.left + pad, top + (room - side - names).max(0) / 2, side, side)
    };
    let side = cover.right - cover.left;
    let gap = p.px(56).min(w / 14);
    // Where the words stand beside the cover. Singing has no such column, but what keeps clear of it stays where it was.
    stage.column = Some(RECT { left: cover.right + gap, top, right: a.right - pad, bottom: a.bottom });
    if sing::ready(snap) && !(talk.open || finding || tuning || film.showing) {
        // Singing needs the whole width.
        let foot = rc(a.left + pad, a.bottom - p.px(42), a.right - a.left - pad * 2, p.px(28));
        let around = back(foot.top);
        sing::keys(p, snap, &stage.sing, foot, &|level| hex(mix(around, ink, level)));
        let view = RECT { left: foot.left, top, right: foot.right, bottom: foot.top - p.px(12) };
        let from = p.st.hits.len();
        lines(p, snap, stage, view, paint);
        stage.quick = Some(Quick { area: whole, view, paint, hits: (from, p.st.hits.len()) });
        return;
    }
    if full && film.showing && !talk.open {
        // Nothing but the picture until the mouse moves.
        let all = RECT { bottom: p.st.transport.bottom, ..a };
        p.st.screen.area = Some(all);
        p.hit(all, HitAction::Picture);
        if p.st.screen.controls() {
            let strip = RECT { bottom: top - p.px(8), ..a };
            let bar = p.st.transport;
            p.st.screen.holes.extend([strip, bar]);
            // Those of the bar and the buttons come first again.
            let cover = p.st.hits.pop().unwrap();
            p.st.hits.insert(0, cover);
        }
        return;
    }
    gp_soft_shadow(p.g, cover, p.px(14) as f32, true);
    if film.showing {
        p.fill(cover, 0, Some(argb_rgb(0, 0, 0, 255)), None);
        p.st.screen.area = Some(cover);
    } else if !album_image(p.g, snap, cover, p.px(14) as f32) {
        let index = play.current_track.as_ref().and_then(|c| snap.tracks.iter().position(|t| t.id == c.id)).unwrap_or(0);
        draw_apple_art(p.g, p.dc, p.st.fonts[kit::TITLE], cover, index, "", p.px(14) as f32);
    }
    p.hit(cover, if film.showing { HitAction::Picture } else { HitAction::TogglePlay });
    let under = back(cover.bottom + p.px(30));
    let mut y = cover.bottom + p.px(18);
    let cut = if two { split(side) } else { title.len() };
    for part in [&title[..cut], &title[cut..]].into_iter().filter(|t| !t.is_empty()) {
        p.plain(kit::HEADING, rc(cover.left, y, side, high), part, &words, LEFT);
        y += high;
    }
    let line = rc(cover.left, y, side, p.px(28));
    let taken = key::label(p, snap, line, &|level| hex(mix(under, ink, level)));
    p.text(kit::BODY, rc(cover.left, y, side - taken, p.px(24)), &artist, &hex(mix(under, ink, 0.66)), LEFT);
    y += p.px(30);
    if !film.showing {
        let low = back(y + p.px(deck::HEIGHT / 2));
        deck::place(p, snap, rc(cover.left, y, side, p.px(deck::HEIGHT)), ink.map(|v| v as u8), &|level| hex(mix(low, ink, level)));
        y += p.px(deck::HEIGHT);
    }
    // Keep the spectrum visible during a live preview. A card can cover part of it on small displays.
    if moving && matches!(p.st.popover, ActivePopover::None | ActivePopover::LyricLooks | ActivePopover::LyricTime) {
        let dc = p.dc;
        bars::place(p.st, dc, ink.map(|v| v as u8), rc(cover.left, y + p.px(8), side, p.px(44)));
    }

    if film.showing && !talk.open {
        return;
    }
    // Lines.
    let left = if film.showing { a.left + pad + w * 60 / 100 } else { cover.right } + gap;
    let view = RECT { left, top, right: a.right - pad, bottom: a.bottom };
    if view.right - view.left < p.px(80) {
        return;
    }
    if talk.open {
        let mut shown = std::mem::take(&mut p.st.talk);
        let around = back((view.top + view.bottom) / 2);
        let mut p2 = Pane::new(p.dc, p.g, &mut *p.st, snap, view);
        // A colour of the user's own may leave little room between the page and the words.
        let more = if snap.layout.lyric_back.is_empty() { 0. } else { 0.5 };
        talk::render(&mut p2, &mut shown, talk, view, |level| hex(mix(around, ink, level + (1. - level) * more)));
        p.st.talk = shown;
        return;
    }
    if finding {
        let around = back((view.top + view.bottom) / 2);
        let mut p2 = Pane::new(p.dc, p.g, &mut *p.st, snap, view);
        finder::render(&mut p2, snap, view, &|level| hex(mix(around, ink, level)));
        return;
    }
    if tuning {
        let around = back((view.top + view.bottom) / 2);
        // The time in the panel moves on.
        p.st.still_until = Some(play.position_ms / 1000 * 1000 + 1000);
        let mut p2 = Pane::new(p.dc, p.g, &mut *p.st, snap, view);
        key::render(&mut p2, snap, view, &key::Look { shade: &|level| hex(mix(around, ink, level)), card: None });
        return;
    }
    if snap.lyrics_lines.is_empty() {
        let middle = (view.top + view.bottom) / 2;
        let text = if play.current_track.is_some() { "这首歌暂时没有歌词" } else { "播放歌曲后在这里显示歌词" };
        p.text(kit::HEADING, rc(left, middle - p.px(20), view.right - left, p.px(40)), text, &hex(mix(back(middle), ink, 0.5)), LEFT);
        if play.current_track.is_some() && snap.lyric_finder.enabled {
            let r = rc(left, middle + p.px(24), p.px(92), p.px(28));
            pill(p, r, "搜索歌词", false, HitAction::Run(finder::command(lx_contract::LyricFinderAction::Open)));
            let r = rc(r.right + p.px(8), r.top, p.px(124), p.px(28));
            pill(p, r, "导入本地歌词…", false, HitAction::Later(PostAction::LyricFile));
        }
        return;
    }
    let from = p.st.hits.len();
    lines(p, snap, stage, view, paint);
    stage.quick = Some(Quick { area: whole, view, paint, hits: (from, p.st.hits.len()) });
}

/// The words of the song in `view`, on what is already drawn.
unsafe fn lines(p: &mut Pane, snap: &KernelSnapshot, stage: &mut Stage, view: RECT, paint: Paint) {
    let a = p.area;
    if sing::ready(snap) {
        stage.faces.choose(if p.st.font_family.trim().is_empty() { "Microsoft YaHei UI" } else { &p.st.font_family });
        // Covers without colours would leave the sung part white.
        let bytes = |c: Rgb| c.map(|v| v as u8);
        let accent = paint.lift(rgb(&p.th.accent));
        return sing::draw(p, snap, &mut stage.sing, &mut stage.faces, view, bytes(paint.ink), bytes(accent));
    }
    let play = &snap.playback;
    let (ink, sung) = (paint.ink, colorref(&hex(paint.ink)));
    let back = |y: i32| paint.back(a, y);
    let shape = Shape {
        width: view.right - view.left,
        dpi: p.st.dpi,
        family: p.st.font_family.clone(),
        size: p.st.font_size,
        weight: p.st.font_weight,
        scale: snap.options.lyric_size.into(),
        translation: play.show_translation,
        roman: play.show_roman,
    };
    stage.arrange(p.dc, shape, &snap.lyrics_lines);
    // A partial repaint can see the new song before the rest of the page does.
    if stage.blocks.is_empty() {
        return;
    }
    if scene::is(&snap.options.lyric_view) {
        return perform(p, snap, stage, view, paint, &back);
    }

    let at = play.position_ms.saturating_add_signed(play.lyric_offset_ms as i64);
    let passed = snap.lyrics_lines.partition_point(|l| l.time_ms <= at);
    let active = passed.saturating_sub(1);
    let screen = view.bottom - view.top;
    let browsing = stage.browsed.is_some_and(|t| t.elapsed() < BROWSE);
    let mut moving = false;
    if browsing {
        stage.offset = browse_offset(&stage.blocks, screen, stage.offset);
    } else {
        let target = browse_offset(&stage.blocks, screen, (stage.blocks[active].top - screen * 30 / 100) as f32);
        let step = stage.drawn.map_or(1., |t| t.elapsed().as_secs_f32());
        let far = (target - stage.offset).abs() > screen as f32 * 2.;
        // The first picture after a pause starts the movement, it does not finish it.
        let part = if stage.drawn.is_none() || far || p.st.still || p.st.is_screenshot { 1. } else { 1. - (-step.min(0.05) * 8.).exp() };
        stage.offset += (target - stage.offset) * part;
        moving = (target - stage.offset).abs() > 0.6;
        if !moving {
            stage.offset = target;
        }
    }
    stage.drawn = Some(Instant::now());

    let scale = snap.options.lyric_size as i32;
    let (row_height, note_height) = (p.px(ROW) * scale / 100, p.px(NOTE) * scale / 100);
    let by_word = snap.options.lyric_words;
    let align = match snap.options.lyric_align.as_str() {
        "center" => 1,
        "right" => 2,
        _ => 0,
    };
    let saved = SaveDC(p.dc);
    IntersectClipRect(p.dc, view.left - p.px(4), view.top, a.right, view.bottom);
    let edge = p.px(56);
    let mut sweep = None;
    for (i, block) in stage.blocks.iter().enumerate() {
        let y = view.top + block.top - stage.offset.round() as i32;
        if y + block.height < view.top {
            continue;
        }
        if y > view.bottom {
            break;
        }
        let line = &snap.lyrics_lines[i];
        let on = i == active && passed > 0;
        let around = back(y + block.height / 2);
        // Lines fade towards the edges of the page.
        let near = ((y - view.top).min(view.bottom - y - block.height) as f32 / edge as f32).clamp(0., 1.);
        let near = if on { 1. } else { near };
        let shade = |level: f32| colorref(&hex(mix(around, ink, level * near)));
        let rest = if browsing { 0.62 } else { 0.4 };
        let mut top = y;
        for row in &block.rows {
            let indent = ((view.right - view.left - row.width) * align / 2).max(0);
            let r = rc(view.left + indent, top, row.width + p.px(8), row_height);
            let text = &line.text[row.from..row.to];
            let level = if on && (line.words.is_empty() || !by_word) { 1. } else if on { 0.45 } else { rest };
            draw_plain(p.dc, stage.fonts[0], r, text, shade(level), LEFT);
            if on && by_word && !line.words.is_empty() {
                let end = typography::reach(p.dc, stage.fonts[0], line, (row.from, row.to), at - line.time_ms);
                if end > 0 {
                    let part = SaveDC(p.dc);
                    IntersectClipRect(p.dc, r.left, r.top, r.left + end, r.bottom);
                    draw_plain(p.dc, stage.fonts[0], r, text, sung, LEFT);
                    RestoreDC(p.dc, part);
                }
            }
            top += row_height;
        }
        if on && by_word && line.words.last().is_some_and(|w| line.time_ms + w.start + w.duration > at) {
            sweep = Some(RECT { left: view.left, top: y, right: view.right, bottom: top });
        }
        let note = if on { 0.8 } else { rest * 0.85 };
        let mut notes = [(block.translation, &line.translation), (block.roman, &line.roman)];
        if snap.options.swap_lyrics {
            notes.reverse();
        }
        for text in notes {
            if let (true, Some(text)) = text {
                draw_plain(p.dc, stage.fonts[1], rc(view.left, top, view.right - view.left, note_height), text, shade(note), [LEFT, CENTER, kit::RIGHT][align as usize]);
                top += note_height;
            }
        }
        let seek = line.time_ms.saturating_add_signed(-(play.lyric_offset_ms as i64));
        let r = RECT { left: view.left, top: y.max(view.top), right: view.right, bottom: (y + block.height).min(view.bottom) };
        if r.bottom > r.top {
            p.st.hits.push(HitBox { rect: r, action: HitAction::PlayFrom(seek) });
        }
    }
    RestoreDC(p.dc, saved);
    if browsing {
        aim(p, snap, stage, view, paint);
    }

    // When the picture has to change as a whole again, as a position of the song.
    let next = snap.lyrics_lines.get(passed).map_or(u64::MAX, |l| l.time_ms.saturating_add_signed(-(play.lyric_offset_ms as i64)));
    let whole = if browsing || stage.aimed { RECT { left: view.left - p.px(AIM), right: a.right, ..view } } else { RECT { left: view.left - p.px(4), ..view } };
    stage.aimed = browsing;
    p.st.live = if moving {
        Some((whole, next))
    } else if let (Some(row), true) = (sweep, play.playing) {
        Some((row, next))
    } else {
        p.st.still_until = Some(next);
        None
    };
    if browsing {
        // Go back to the playing line even while nothing plays.
        p.st.live = Some((RECT { bottom: view.top + 1, ..whole }, next));
        if stage.browsed.is_some_and(|t| t.elapsed() + Duration::from_millis(80) >= BROWSE) {
            p.st.live = Some((whole, next));
        }
    }
}

/// Mouse, guide and context menu all resume a paused song only after a successful seek.
pub(super) fn play_line(ms: u64, playing: bool, mut send: impl FnMut(KernelCommand) -> bool) {
    if send(KernelCommand::SeekMs { position_ms: ms }) && !playing {
        send(KernelCommand::TogglePlay);
    }
}

/// Where one scrolled to: a thin line in the middle, the time of the words there, and a button that plays from them.
unsafe fn aim(p: &mut Pane, snap: &KernelSnapshot, stage: &Stage, view: RECT, paint: Paint) {
    let screen = view.bottom - view.top;
    let offset = stage.offset.round() as i32;
    let Some(i) = (0..stage.blocks.len()).min_by_key(|i| stage.blocks[*i].centered(screen).abs_diff(offset)) else { return };
    let ms = snap.lyrics_lines[i].time_ms;
    let y = view.top + screen / 2;
    let around = paint.back(p.area, y);
    // The line leaves the words free.
    let (left, wide) = (view.left, view.right - view.left);
    let words = stage.blocks[i].rows.iter().map(|r| r.width).max().unwrap_or(0).min(wide);
    let from = left + match snap.options.lyric_align.as_str() {
        "center" => (wide - words) / 2,
        "right" => wide - words,
        _ => 0,
    };
    for (a, b) in [(left, from - p.px(12)), (from + words + p.px(12), view.right)] {
        if b > a {
            p.fill(rc(a, y, b - a, 1), 0, Some(solid(paint.ink, 80)), None);
        }
    }
    let time = rc(view.left - p.px(AIM), y - p.px(9), p.px(AIM - 8), p.px(18));
    p.plain(kit::CAPTION, time, &format!("{}:{:02}", ms / 60_000, ms / 1000 % 60), &hex(mix(around, paint.ink, 0.8)), kit::RIGHT);
    let side = p.px(28);
    let b = rc(view.right, y - side / 2, side, side);
    let over = p.over(&b);
    p.fill(b, 99, Some(solid(paint.ink, if over { 90 } else { 46 })), None);
    draw_transport_icon(p.g, (b.left + b.right) as f32 / 2. + 1., y as f32, p.px(9) as f32, 0, solid(paint.ink, 255));
    let at = ms.saturating_add_signed(-(snap.playback.lyric_offset_ms as i64));
    p.st.hits.push(HitBox { rect: b, action: HitAction::PlayFrom(at) });
}

/// One line at a time, with its translation and the next line below.
unsafe fn perform(p: &mut Pane, snap: &KernelSnapshot, stage: &mut Stage, view: RECT, paint: Paint, back: &dyn Fn(i32) -> Rgb) {
    let play = &snap.playback;
    let at = play.position_ms.saturating_add_signed(play.lyric_offset_ms as i64);
    let passed = snap.lyrics_lines.partition_point(|l| l.time_ms <= at);
    let hall = RECT { bottom: view.bottom - (view.bottom - view.top) * 18 / 100, ..view };
    stage.faces.choose(if p.st.font_family.trim().is_empty() { "Microsoft YaHei UI" } else { &p.st.font_family });
    let order = scene::Order {
        style: &snap.options.lyric_view,
        lines: &snap.lyrics_lines,
        at,
        size: (hall.right - hall.left, hall.bottom - hall.top),
        unit: p.st.dpi as f32 / 96.,
        letters: 0.,
        scale: snap.options.lyric_size as f32,
        sparks: snap.options.lyric_sparks,
    };
    let scene = scene::set_up(&mut stage.faces, &order);
    let mut state = 0;
    GdipSaveGraphics(p.g, &mut state);
    GdipSetClipRectI(p.g, view.left, view.top, view.right - view.left, view.bottom - view.top, CombineModeIntersect);
    let bytes = |c: Rgb| c.map(|v| v as u8);
    let sheet = scene::Sheet::of(p.dc, view);
    scene::paint(p.g, &sheet, &scene, &mut stage.faces, (hall.left, hall.top), bytes(paint.ink), bytes(paint.accent), 1., None);
    GdipRestoreGraphics(p.g, state);

    let mut y = view.bottom - p.px(24);
    let mut foot = |text: &str, font, height: i32, level: f32| {
        y -= height;
        let color = colorref(&hex(mix(back(y), paint.ink, level)));
        draw_plain(p.dc, font, RECT { top: y, bottom: y + height, ..view }, text, color, CENTER);
    };
    if let Some(next) = snap.lyrics_lines.get(passed) {
        foot(&next.text, stage.fonts[1], p.px(24), 0.32);
    }
    if let Some(line) = passed.checked_sub(1).map(|i| &snap.lyrics_lines[i]) {
        let mut notes = [(play.show_roman, &line.roman), (play.show_translation, &line.translation)];
        if snap.options.swap_lyrics {
            notes.reverse();
        }
        for (on, text) in notes {
            if let (true, Some(text)) = (on, text) {
                foot(text, stage.fonts[1], p.px(26), 0.75);
            }
        }
    }
    if play.playing && !play.loading {
        p.st.live = Some((view, u64::MAX));
        p.st.live_rest = scene.wait;
    } else {
        p.st.still_until = Some(u64::MAX);
    }
    stage.drawn = None;
}

/// What is not needed every day.
pub(super) unsafe fn menu(h: HWND) {
    let Some(k) = tray::kernel() else { return };
    let snap = k.lock().unwrap().snapshot("Windows");
    let (play, film, talk) = (&snap.playback, &snap.video, &snap.comments);
    let later = HitAction::Later;
    let find = |action| HitAction::Run(finder::command(action));
    let mut items = vec![];
    if let Some(t) = &play.current_track {
        items.push(Item::Head(t.title.clone(), t.artist.clone(), t.cover.clone(), 0));
        items.push(Item::Do("添加到歌单…".into(), later(PostAction::Collect)));
        if snap.lyric_finder.enabled {
            items.push(Item::Do("换歌词…".into(), find(lx_contract::LyricFinderAction::Open)));
        }
        items.push(Item::Sub("歌词文件".into(), vec![
            Item::Do("导入本地歌词…".into(), later(PostAction::LyricImport)),
            Item::Do("导出歌词文件…".into(), later(PostAction::ExportLrc)),
            Item::Do("复制全部歌词".into(), later(PostAction::LyricCopy)),
            Item::Do("恢复自动歌词".into(), find(lx_contract::LyricFinderAction::Restore)),
        ]));
        if talk.enabled {
            let action = if talk.open { CommentAction::Close } else { CommentAction::Open { track_id: None } };
            items.push(Item::Do(if talk.open { "收起评论" } else { "歌曲评论" }.into(), HitAction::Run(talk::command(action))));
        }
        if film.available && film.ready {
            let action = if film.on || snap.mpv.found { HitAction::Run(video::command(VideoAction::Show { on: !film.on })) } else { later(PostAction::FirstFilm) };
            items.push(Item::Do(if film.on { "只听声音" } else { "看视频" }.into(), action));
            if film.showing && !film.qualities.is_empty() {
                items.push(Item::Do(format!("画质：{}…", film.quality), later(PostAction::VideoMenu)));
            }
        }
        if snap.song_key.enabled {
            items.push(Item::Do("歌曲调性…".into(), later(PostAction::Key)));
        }
        items.push(Item::Line);
    }
    items.push(Item::Mark("桌面歌词".into(), play.desktop_lyrics_open, HitAction::Run(KernelCommand::ToggleDesktopLyrics)));
    items.push(Item::Do("全部歌词设置…".into(), later(PostAction::Settings("lyrics"))));
    tray::choose(h, items);
}
/// The right mouse button on the lyrics. Whether it was on them.
pub(super) unsafe fn right_click(h: HWND, x: i32, y: i32) -> bool {
    let Some(snap) = picked::state() else { return false };
    let at = STATE.with(|c| {
        let c = c.try_borrow().ok()?;
        let st = c.as_ref()?;
        let on = st.page == "lyrics" && st.stage.quick.as_ref().is_some_and(|q| pt_in(&q.view, x, y));
        on.then(|| st.hits.iter().rev().find(|hit| pt_in(&hit.rect, x, y)).and_then(|hit| if let HitAction::PlayFrom(ms) = hit.action { Some(ms) } else { None }))
    });
    let Some(at) = at else { return false };
    let Some(t) = &snap.playback.current_track else { return true };
    let shift = -(snap.playback.lyric_offset_ms as i64);
    let own = |l: &LyricLineDto| l.time_ms.saturating_add_signed(shift);
    let index = match at {
        Some(ms) => snap.lyrics_lines.iter().position(|l| own(l) == ms),
        // Where one line is sung at a time it is meant.
        None if scene::is(&snap.options.lyric_view) => snap.lyrics_lines.partition_point(|l| own(l) <= snap.playback.position_ms).checked_sub(1),
        None => None,
    };
    let set = |key: &str, value: &str| HitAction::Run(tray::options(serde_json::json!({ key: value })));
    let mut items = vec![];
    if let Some(l) = index.map(|i| &snap.lyrics_lines[i]) {
        let ms = l.time_ms;
        let title = if l.text.trim().is_empty() { "♪".into() } else { l.text.clone() };
        items.push(Item::Head(title, format!("{}:{:02}", ms / 60_000, ms / 1000 % 60), t.cover.clone(), 0));
        items.push(Item::Do("从这句播放".into(), HitAction::Later(PostAction::PlayFrom(own(l)))));
        let more = l.translation.as_ref().filter(|t| snap.playback.show_translation && !t.trim().is_empty());
        items.push(Item::Do("复制这句".into(), HitAction::Later(PostAction::CopyText([Some(&l.text), more].into_iter().flatten().cloned().collect::<Vec<_>>().join("\r\n")))));
    }
    items.extend([
        Item::Do("复制全部歌词".into(), HitAction::Later(PostAction::LyricCopy)),
        Item::Line,
        Item::Do("调整时间…".into(), HitAction::Later(PostAction::Panel(ActivePopover::LyricTime))),
    ]);
    if snap.lyric_finder.enabled {
        items.push(Item::Do("换歌词…".into(), HitAction::Run(finder::command(lx_contract::LyricFinderAction::Open))));
    }
    items.push(Item::Line);
    let align = &snap.options.lyric_align;
    items.push(Item::Sub("对齐".into(), [("left", "靠左"), ("center", "居中"), ("right", "靠右")].map(|(id, name)| Item::Mark(name.into(), align == id, set("lyric_align", id))).into()));
    items.push(Item::Mark("译文".into(), snap.playback.show_translation, HitAction::Run(KernelCommand::ToggleLyricTranslation)));
    items.push(Item::Mark("罗马音".into(), snap.playback.show_roman, HitAction::Run(KernelCommand::ToggleLyricRoman)));
    tray::choose(h, items);
    true
}
/// In the small bar of the desktop lyrics, where there is no room for more buttons: one click on the time types it, two
/// put it back. The mouse is told so.
pub(super) unsafe fn clock_click(h: HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
    thread_local!(static LAST: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) });
    unsafe extern "system" fn single(h: HWND, _: u32, id: usize, _: u32) {
        KillTimer(h, id);
        if LAST.with(|l| l.take()).is_some() {
            type_time(h);
        }
    }
    const WAIT: usize = 0x4c43;
    if LAST.with(|l| l.take()).is_some() {
        KillTimer(h, WAIT);
        return tray::run(h, KernelCommand::AdjustLyricOffset { delta_ms: 0, reset: true, to_ms: None });
    }
    LAST.with(|l| l.set(Some(std::time::Instant::now())));
    SetTimer(h, WAIT, GetDoubleClickTime().min(400), Some(single));
}
/// By how much one press moves the lyrics.
fn steps(snap: &KernelSnapshot) -> Vec<Item> {
    let now = snap.options.lyric_step;
    let mut all = lx_contract::LYRIC_STEPS.to_vec();
    if !all.contains(&now) {
        all.push(now);
        all.sort_unstable();
    }
    let mut items: Vec<Item> = all.into_iter().map(|ms| Item::Mark(format!("{} 秒", seconds(ms.into(), false)), ms == now, HitAction::Run(tray::options(serde_json::json!({ "lyric_step": ms }))))).collect();
    items.extend([Item::Line, Item::Do("自定义…".into(), HitAction::Later(PostAction::LyricStep))]);
    items
}
pub(super) unsafe fn step_menu(h: HWND) {
    if let Some(snap) = transfers::snapshot() {
        tray::choose(h, steps(&snap));
    }
}
pub(super) unsafe fn type_step(h: HWND) {
    let Some(snap) = transfers::snapshot() else { return };
    let typed = form::ask(h, "每按一次移动多少秒", &seconds(snap.options.lyric_step.into(), false));
    if let Some(ms) = typed.and_then(|t| lx_contract::typed_seconds(&t)).filter(|ms| *ms > 0) {
        tray::run(h, tray::options(serde_json::json!({ "lyric_step": ms.min(10_000) })));
    }
}
pub(super) unsafe fn type_time(h: HWND) {
    let Some(snap) = transfers::snapshot() else { return };
    let typed = form::ask(h, "歌词提前多少秒，延后填负数", &seconds(snap.playback.lyric_offset_ms, false));
    if let Some(to) = typed.and_then(|t| lx_contract::typed_seconds(&t)) {
        tray::run(h, KernelCommand::AdjustLyricOffset { delta_ms: 0, reset: false, to_ms: Some(to) });
    }
}
pub(super) unsafe fn copy(h: HWND) {
    let Some(snap) = transfers::snapshot() else { return };
    let (roman, translation) = (snap.playback.show_roman, snap.playback.show_translation);
    let kinds = |l: &LyricLineDto| [Some(l.text.clone()), l.translation.clone().filter(|_| translation), l.roman.clone().filter(|_| roman)];
    let text = snap.lyrics_lines.iter().flat_map(kinds).flatten().collect::<Vec<_>>().join("\r\n");
    if !text.is_empty() {
        tray::copy(h, &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_lyric_buttons_keep_their_order_and_actions() {
        let buttons = top_buttons(false, 0, &ActivePopover::None);
        assert_eq!(buttons.iter().rev().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["时间", "Aa", "更多", "全屏"]);
        let full = top_buttons(true, -500, &ActivePopover::LyricLooks);
        assert_eq!(full[0].0, "退出全屏");
        assert!(full[2].2 && full[3].2);
        assert!(matches!(full[3].3, HitAction::OpenDropdown(ActivePopover::LyricTime, _)));
    }

    #[test]
    fn a_lyric_click_resumes_only_a_paused_song_after_seeking() {
        for (playing, success, resume) in [(false, true, true), (true, true, false), (false, false, false)] {
            let mut sent = vec![];
            play_line(1234, playing, |cmd| { sent.push(cmd); success });
            assert!(matches!(sent.first(), Some(KernelCommand::SeekMs { position_ms: 1234 })));
            assert_eq!(sent.len(), if resume { 2 } else { 1 });
            assert_eq!(matches!(sent.get(1), Some(KernelCommand::TogglePlay)), resume);
        }
    }

    #[test]
    fn one_or_two_blocks_can_reach_the_guide_on_tall_displays() {
        for (dpi, height) in [(96, 720), (96, 2160), (144, 1441), (192, 2160), (288, 4321)] {
            let px = |v| s(v, dpi);
            let block = |top, height| Block { top, height, rows: vec![], translation: false, roman: false };
            let first = block(0, px(ROW));
            let last = block(first.height + px(GAP), px(ROW) * 2 + px(NOTE));
            let blocks = [first, last];
            assert_eq!(browse_offset(&[], height, 1.), 0.);
            for lines in [&blocks[..1], &blocks[..]] {
                for (wheel, expected) in [(-1e6, &lines[0]), (1e6, lines.last().unwrap())] {
                    let offset = browse_offset(lines, height, wheel);
                    assert_eq!(expected.top + expected.height / 2 - offset as i32, height / 2);
                }
            }
            let mid = (blocks[0].centered(height) + blocks[1].centered(height)) as f32 / 2.;
            assert_eq!(browse_offset(&blocks, height, mid), mid);
        }
    }

    fn rows(text: &str, max: i32) -> Vec<String> {
        // Chinese characters are two wide, others one.
        let measure = |t: &str| t.chars().map(|c| if c >= '\u{2e80}' { 2 } else { 1 }).sum();
        wrap(text, max, measure).iter().map(|r| text[r.from..r.to].to_string()).collect()
    }

    #[test]
    fn breaks_lines_between_words() {
        assert_eq!(rows("一二三四五", 6), ["一二三", "四五"]);
        assert_eq!(rows("over the hills we go", 9), ["over the", "hills we", "go"]);
        assert_eq!(rows("我说 hello，你好", 8), ["我说", "hello，", "你好"]);
        assert_eq!(rows("incomprehensible", 5), ["incomprehensible"]);
        assert_eq!(rows("", 5), [""]);
    }

    #[test]
    fn a_long_name_takes_two_lines() {
        let measure = |t: &str| t.chars().count() as i32;
        let split = |text: &str, max: i32| { let at = first_row(text, max, measure); (text[..at].to_string(), text[at..].to_string()) };
        assert_eq!(split("Stem_mix_123_456", 8), ("Stem_mix".into(), "_123_456".into()));
        assert_eq!(split("over the hills", 9), ("over the ".into(), "hills".into()));
        assert_eq!(split("short", 9), ("short".into(), "".into()));
        assert_eq!(split("", 9), ("".into(), "".into()));
    }

    #[test]
    fn finds_the_colour_of_a_cover() {
        let mut bgra = [20u8, 20, 20, 255].repeat(700);
        bgra.extend([200u8, 80, 30, 255].repeat(300));
        let c = lx_contract::dominant(&Artwork { width: 100, height: 10, bgra });
        assert!(c[2] > 150. && c[0] < 60., "{c:?}");
        assert!(bright(dark(WHITE, 74.)) < 75.);
        assert_eq!(dark([10., 10., 10.], 74.), [10.; 3]);
    }

    #[test]
    fn colours_of_ones_own_are_taken_as_they_are() {
        let red = [230., 10., 20.];
        let paint = |back: &str, ink: &str| Paint::of(red, &lx_contract::LayoutTokens { lyric_back: back.into(), lyric_ink: ink.into(), ..Default::default() }, "#FF4060");
        let usual = paint("", "");
        assert_eq!(((usual.upper, usual.lower), usual.ink, usual.accent), (ground(red), WHITE, light(red)));
        // No calmer, no darker, and the same from top to bottom.
        let own = paint("#B00000", "");
        assert_eq!((own.upper, own.lower, own.ink), ([176., 0., 0.], [176., 0., 0.], WHITE));
        let paper = paint("#F4EFE6", "");
        assert!(bright(paper.ink) < 40. && bright(paper.accent) < 95.);
        // The line that plays, the others and their translations keep their order.
        let far = |level: f32| (bright(mix(paper.upper, paper.ink, level)) - bright(paper.upper)).abs();
        assert!(far(1.) > far(0.8) && far(0.8) > far(0.4) && far(0.4) > far(0.34) && far(0.34) > 60.);
        assert_eq!(hex(paint("", "#80C0FF").ink), "#80C0FF");
        assert_eq!((over("#FFFFFF"), over("#1B1B1F")), ("#2B2226", "#FFFFFF"));
    }

    #[test]
    fn no_cover_makes_a_glaring_page() {
        let spread = |c: Rgb| c.iter().copied().fold(0., f32::max) - c.iter().copied().fold(255., f32::min);
        for base in [[230., 10., 20.], [20., 20., 250.], [10., 200., 40.], [230., 20., 200.], [250., 120., 10.]] {
            let (upper, lower) = ground(base);
            for (c, level) in [(upper, 74.), (lower, 34.)] {
                assert!(spread(c) <= level * 1.1 + 0.1, "{base:?} {c:?}");
                assert!((bright(c) - bright(dark(base, level))).abs() < 0.1, "{base:?} {c:?}");
            }
            // Still the same colour.
            let most = |c: Rgb| (0..3).max_by(|&a, &b| c[a].total_cmp(&c[b]));
            assert_eq!(most(upper), most(base));
        }
        for base in [[60., 110., 120.], [120., 90., 70.], [90., 90., 95.], [0.; 3], WHITE] {
            let (now, before) = (ground(base).0, dark(base, 74.));
            assert!((0..3).all(|i| (now[i] - before[i]).abs() < 0.01), "{base:?} {now:?}");
        }
    }
}
