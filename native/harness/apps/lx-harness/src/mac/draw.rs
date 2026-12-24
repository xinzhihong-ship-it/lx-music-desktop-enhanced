//! Text, shapes and pictures through Core Graphics and Core Text. Everything here counts in points
//! from the top left corner downwards, as in a flipped view.
#![allow(non_snake_case)]
use super::*;
use lx_contract::{karaoke, overlay, scene::{self, Cut, Measure, Scene}, Artwork};
use std::{collections::HashMap, rc::Rc};

/// a b c d x y
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Matrix(pub f64, pub f64, pub f64, pub f64, pub f64, pub f64);

/// AppKit brings these along when it is loaded, so they need no linking.
macro_rules! from_system {
    ($(fn $name:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)*) => {$(
        #[allow(non_snake_case)]
        pub unsafe fn $name($($a: $t),*) $(-> $r)? {
            static AT: OnceLock<usize> = OnceLock::new();
            let at = *AT.get_or_init(|| unsafe { libc::dlsym(libc::RTLD_DEFAULT, concat!(stringify!($name), "\0").as_ptr().cast()) as usize });
            assert!(at != 0, stringify!($name));
            let call: unsafe extern "C" fn($($t),*) $(-> $r)? = std::mem::transmute(at);
            call($($a),*)
        }
    )*};
}
pub(super) use from_system;
from_system! {
    fn CFRelease(o: Id);
    fn CFRetain(o: Id) -> Id;
    fn CGColorSpaceCreateWithName(name: Id) -> Id;
    fn CGColorCreate(space: Id, parts: *const f64) -> Id;
    fn CGBitmapContextCreate(data: *mut c_void, w: usize, h: usize, bits: usize, row: usize, space: Id, info: u32) -> Id;
    fn CGBitmapContextCreateImage(c: Id) -> Id;
    fn CGBitmapContextGetData(c: Id) -> *mut u8;
    fn CGContextSaveGState(c: Id);
    fn CGContextRestoreGState(c: Id);
    fn CGContextTranslateCTM(c: Id, x: f64, y: f64);
    fn CGContextScaleCTM(c: Id, x: f64, y: f64);
    fn CGContextRotateCTM(c: Id, angle: f64);
    fn CGContextConcatCTM(c: Id, m: Matrix);
    fn CGContextClipToRect(c: Id, r: Rect);
    fn CGContextClip(c: Id);
    fn CGContextSetAlpha(c: Id, a: f64);
    fn CGContextSetFillColorWithColor(c: Id, color: Id);
    fn CGContextSetStrokeColorWithColor(c: Id, color: Id);
    fn CGContextSetShadowWithColor(c: Id, offset: Size, blur: f64, color: Id);
    fn CGContextSetTextMatrix(c: Id, m: Matrix);
    fn CGContextSetTextPosition(c: Id, x: f64, y: f64);
    fn CGContextSetLineWidth(c: Id, w: f64);
    fn CGContextSetLineCap(c: Id, kind: i32);
    fn CGContextSetLineJoin(c: Id, kind: i32);
    fn CGContextBeginPath(c: Id);
    fn CGContextMoveToPoint(c: Id, x: f64, y: f64);
    fn CGContextAddLineToPoint(c: Id, x: f64, y: f64);
    fn CGContextClosePath(c: Id);
    fn CGContextStrokePath(c: Id);
    fn CGContextFillPath(c: Id);
    fn CGContextFillEllipseInRect(c: Id, r: Rect);
    fn CGContextAddPath(c: Id, path: Id);
    fn CGContextDrawImage(c: Id, r: Rect, image: Id);
    fn CGPathCreateWithRoundedRect(r: Rect, across: f64, down: f64, m: *const c_void) -> Id;
    fn CTLineCreateWithAttributedString(s: Id) -> Id;
    fn CTLineCreateTruncatedLine(line: Id, width: f64, side: u32, token: Id) -> Id;
    fn CTLineGetTypographicBounds(line: Id, up: *mut f64, down: *mut f64, gap: *mut f64) -> f64;
    fn CTLineGetOffsetForStringIndex(line: Id, i: isize, other: *mut f64) -> f64;
    fn CTLineDraw(line: Id, c: Id);
}
/// A text that a framework exports under this name.
pub unsafe fn named(name: &str) -> Id {
    let at = libc::dlsym(libc::RTLD_DEFAULT, CString::new(name).unwrap().as_ptr());
    if at.is_null() { NIL } else { *(at as *const Id) }
}

/// Something of Core Foundation that belongs to us.
pub struct Held(pub Id);
impl Drop for Held {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CFRelease(self.0) }
        }
    }
}

pub type Rgb = [u8; 3];
pub const WHITE: Rgb = [255; 3];
pub fn rgb(hex: &str) -> Rgb {
    let part = |i: usize| hex.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(255);
    [part(1), part(3), part(5)]
}
unsafe fn space() -> Id {
    static SPACE: OnceLock<usize> = OnceLock::new();
    *SPACE.get_or_init(|| unsafe { CGColorSpaceCreateWithName(named("kCGColorSpaceSRGB")) as usize }) as Id
}
unsafe fn color(c: Rgb, alpha: f64) -> Held {
    let [r, g, b] = c.map(|v| v as f64 / 255.);
    Held(CGColorCreate(space(), [r, g, b, alpha.clamp(0., 1.)].as_ptr()))
}
pub unsafe fn ink(c: Id, own: Rgb, alpha: f64) {
    CGContextSetFillColorWithColor(c, color(own, alpha).0);
}

/// Memory to draw into: four bytes for a point, blue first, each colour already times its alpha.
pub unsafe fn canvas(w: usize, h: usize) -> Held {
    Held(CGBitmapContextCreate(std::ptr::null_mut(), w.max(1), h.max(1), 8, w.max(1) * 4, space(), 2 | 2 << 12))
}
pub unsafe fn picture(c: Id, image: &Held, r: Rect) {
    CGContextSaveGState(c);
    CGContextTranslateCTM(c, r.0, r.1 + r.3);
    CGContextScaleCTM(c, 1., -1.);
    CGContextDrawImage(c, Rect(0., 0., r.2, r.3), image.0);
    CGContextRestoreGState(c);
}
pub unsafe fn cover(art: &Artwork) -> Held {
    let mut copy = art.bgra.clone();
    let (w, h) = (art.width as usize, art.height as usize);
    if w == 0 || copy.len() < w * h * 4 {
        return Held(NIL);
    }
    // The fourth byte is no alpha here.
    let c = Held(CGBitmapContextCreate(copy.as_mut_ptr().cast(), w, h, 8, w * 4, space(), 6 | 2 << 12));
    Held(CGBitmapContextCreateImage(c.0))
}

unsafe fn round_path(c: Id, r: Rect, round: f64) {
    let round = round.min(r.2 / 2.).min(r.3 / 2.).max(0.);
    let path = Held(CGPathCreateWithRoundedRect(r, round, round, std::ptr::null()));
    CGContextBeginPath(c);
    CGContextAddPath(c, path.0);
}
pub unsafe fn round_box(c: Id, r: Rect, round: f64, own: Rgb, alpha: f64) {
    if r.2 <= 0. || r.3 <= 0. {
        return;
    }
    round_path(c, r, round);
    ink(c, own, alpha);
    CGContextFillPath(c);
}
pub unsafe fn clip_round(c: Id, r: Rect, round: f64) {
    round_path(c, r, round);
    CGContextClip(c);
}
unsafe fn disc(c: Id, x: f64, y: f64, radius: f64) {
    CGContextFillEllipseInRect(c, Rect(x - radius, y - radius, radius * 2., radius * 2.));
}
unsafe fn stroke(c: Id, points: &[(f64, f64)], width: f64, own: Rgb, alpha: f64) {
    CGContextSetStrokeColorWithColor(c, color(own, alpha).0);
    CGContextSetLineWidth(c, width);
    CGContextSetLineCap(c, 1);
    CGContextSetLineJoin(c, 1);
    trace(c, points);
    CGContextStrokePath(c);
}
unsafe fn trace(c: Id, points: &[(f64, f64)]) {
    CGContextBeginPath(c);
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 { CGContextMoveToPoint(c, *x, *y) } else { CGContextAddLineToPoint(c, *x, *y) }
    }
}

/// Icons around their middle.
pub struct Ink {
    pub c: Id,
    pub middle: (f64, f64),
    pub alpha: f64,
}
impl Ink {
    fn at(&self, points: &[(f32, f32)]) -> Vec<(f64, f64)> {
        points.iter().map(|(x, y)| (self.middle.0 + *x as f64, self.middle.1 + *y as f64)).collect()
    }
}
impl overlay::Pen for Ink {
    fn line(&mut self, points: &[(f32, f32)]) {
        unsafe { stroke(self.c, &self.at(points), 1.5, WHITE, self.alpha) }
    }
    fn solid(&mut self, points: &[(f32, f32)]) {
        unsafe {
            trace(self.c, &self.at(points));
            CGContextClosePath(self.c);
            ink(self.c, WHITE, self.alpha);
            CGContextFillPath(self.c);
        }
    }
    fn dot(&mut self, x: f32, y: f32, radius: f32, own: Option<&str>) {
        unsafe {
            ink(self.c, own.map_or(WHITE, rgb), if own.is_some() { 1. } else { self.alpha });
            disc(self.c, self.middle.0 + x as f64, self.middle.1 + y as f64, radius as f64);
        }
    }
    fn frame(&mut self, [l, t, r, b]: [f32; 4], round: f32) {
        unsafe {
            round_path(self.c, Rect(self.middle.0 + l as f64, self.middle.1 + t as f64, (r - l) as f64, (b - t) as f64), round as f64);
            CGContextSetStrokeColorWithColor(self.c, color(WHITE, self.alpha).0);
            CGContextSetLineWidth(self.c, 1.5);
            CGContextStrokePath(self.c);
        }
    }
}

/// The first family of a list as in CSS that this computer has, or the font of the system.
pub unsafe fn font(family: &str, size: f64, bold: bool) -> Held {
    let all = send!(class("NSFontManager"), "sharedFontManager");
    for name in family.split(',').map(|n| n.trim().trim_matches(['"', '\''])).filter(|n| !n.is_empty()) {
        if name.starts_with('-') || matches!(name, "system-ui" | "BlinkMacSystemFont" | "sans-serif" | "serif" | "ui-sans-serif") {
            break;
        }
        for (traits, weight) in [(2usize, 9isize), (0, 5)].into_iter().skip(usize::from(!bold)) {
            let found = send!(all, "fontWithFamily:traits:weight:size:", Id => text(name), usize => traits, isize => weight, f64 => size);
            if !found.is_null() {
                return Held(CFRetain(found));
            }
        }
    }
    Held(CFRetain(send!(class("NSFont"), "systemFontOfSize:weight:", f64 => size, f64 => if bold { 0.4 } else { 0. })))
}

/// One row of text.
pub struct Line {
    line: Held,
    pub width: f64,
    pub up: f64,
    pub down: f64,
}
impl Line {
    /// `upright` turns the letters for a line that will run downwards.
    pub unsafe fn new(words: &str, font: &Held, upright: bool) -> Self {
        let look = send!(class("NSMutableDictionary"), "dictionary");
        let yes = send!(class("NSNumber"), "numberWithBool:", bool => true);
        send!(look, "setObject:forKey:", Id => font.0, Id => text("NSFont"); ());
        send!(look, "setObject:forKey:", Id => yes, Id => named("kCTForegroundColorFromContextAttributeName"); ());
        let whole = send!(send!(class("NSMutableAttributedString"), "alloc"), "initWithString:attributes:", Id => text(words), Id => look);
        if upright {
            // Chinese letters stand upright, words of other languages lie on their side with their middle in the same line.
            let lower = send!(class("NSNumber"), "numberWithDouble:", f64 => send!(font.0, "capHeight"; f64) / -2.);
            let mut at = 0;
            for c in words.chars() {
                let part = [at, c.len_utf16()];
                at += part[1];
                let (name, value) = if scene::ideograph(c) || matches!(c, '\u{3000}'..='\u{303f}' | '\u{ff00}'..='\u{ff60}') { ("kCTVerticalFormsAttributeName", yes) } else { ("kCTBaselineOffsetAttributeName", lower) };
                let name = named(name);
                if !name.is_null() {
                    send!(whole, "addAttribute:value:range:", Id => name, Id => value, [usize; 2] => part; ());
                }
            }
        }
        let line = Held(CTLineCreateWithAttributedString(whole));
        send!(whole, "release"; ());
        Self::of(line)
    }
    unsafe fn of(line: Held) -> Self {
        let (mut up, mut down, mut gap) = (0., 0., 0.);
        let width = CTLineGetTypographicBounds(line.0, &mut up, &mut down, &mut gap);
        Self { line, width, up, down }
    }
    /// Where the text up to the byte `to` ends.
    pub unsafe fn end(&self, words: &str, to: usize) -> f64 {
        words.get(..to).map_or(self.width, |part| CTLineGetOffsetForStringIndex(self.line.0, part.encode_utf16().count() as isize, std::ptr::null_mut()))
    }
    /// `y` is where the letters stand.
    pub unsafe fn draw(&self, c: Id, x: f64, y: f64, lean: bool) {
        CGContextSaveGState(c);
        CGContextConcatCTM(c, Matrix(1., 0., if lean { 0.21 } else { 0. }, -1., x, y));
        CGContextSetTextMatrix(c, Matrix(1., 0., 0., 1., 0., 0.));
        CGContextSetTextPosition(c, 0., 0.);
        CTLineDraw(self.line.0, c);
        CGContextRestoreGState(c);
    }
    /// Within a box, in the middle of its height, with an ellipsis when it is too long.
    pub unsafe fn fit(&self, c: Id, r: Rect, font: &Held, right: bool) {
        let cut;
        let shown = if self.width > r.2 + 0.5 {
            let dots = Line::new("…", font, false);
            let short = CTLineCreateTruncatedLine(self.line.0, r.2, 1, dots.line.0);
            if short.is_null() {
                return;
            }
            cut = Line::of(Held(short));
            &cut
        } else {
            self
        };
        let x = if right { r.0 + r.2 - shown.width } else { r.0 };
        shown.draw(c, x, r.1 + (r.3 + shown.up - shown.down) / 2., false);
    }
}

#[derive(Clone, PartialEq)]
pub struct Look {
    pub family: String,
    pub size: f64,
    pub upright: bool,
    /// Dots of the screen for a point.
    pub scale: f64,
    pub plain: Rgb,
    pub bright: Rgb,
    pub dark: Rgb,
}
/// A row of the lyrics with its shadow, drawn once before it is sung and once after.
pub struct Strip {
    pub text: String,
    pub look: Look,
    pub width: f64,
    pub height: f64,
    /// Room around the text for the shadow.
    pub margin: f64,
    /// End of each word with its start and length in milliseconds.
    pub words: Vec<(f64, u64, u64)>,
    before: Held,
    after: Held,
}
impl Strip {
    pub unsafe fn new(line: Option<&lx_contract::LyricLineDto>, words: &str, look: Look) -> Self {
        let font = font(&look.family, look.size, true);
        let row = Line::new(words, &font, look.upright);
        let margin = look.size / 3. + 2.;
        // Longer than any line of a song.
        let (width, height) = (row.width.min(6000.) + margin * 2., row.up + row.down + margin * 2.);
        let make = |own: Rgb| {
            let c = canvas((width * look.scale).ceil() as usize, (height * look.scale).ceil() as usize);
            CGContextTranslateCTM(c.0, 0., (height * look.scale).ceil());
            CGContextScaleCTM(c.0, look.scale, -look.scale);
            CGContextSetShadowWithColor(c.0, Size(0., 0.), look.size / 5. * look.scale, color(look.dark, 0.9).0);
            ink(c.0, own, 1.);
            row.draw(c.0, margin, margin + row.up, false);
            Held(CGBitmapContextCreateImage(c.0))
        };
        let timed = line.map(|l| l.words.iter().map(|w| (margin + row.end(words, w.to), l.time_ms + w.start, w.duration.max(1))).collect());
        Self { before: make(look.plain), after: make(look.bright), text: words.into(), width, height, margin, words: timed.unwrap_or_default(), look }
    }
    /// How far the line is sung.
    pub fn sung(&self, now: u64, word_by_word: bool) -> f64 {
        if self.words.is_empty() || !word_by_word { self.width } else { overlay::sung(&self.words, self.margin, now) }
    }
    /// The text begins at `x`, its box at `y`.
    pub unsafe fn draw(&self, c: Id, x: f64, y: f64, sung: f64, alpha: f64) {
        let place = Rect(x - self.margin, y - self.margin, self.width, self.height);
        let soft = self.look.size / 5. + 1.;
        // Parts meet between two dots of the screen, or a seam would show.
        let whole = |v: f64| ((place.0 + v) * self.look.scale).round() / self.look.scale - place.0;
        let part = |from: f64, to: f64, image: &Held, alpha: f64| {
            let (from, to) = (whole(from), whole(to));
            if to > from {
                CGContextSaveGState(c);
                CGContextClipToRect(c, Rect(place.0 + from, place.1, to - from, place.3));
                CGContextSetAlpha(c, alpha);
                picture(c, image, place);
                CGContextRestoreGState(c);
            }
        };
        if sung >= self.width {
            return part(0., self.width, &self.after, alpha);
        }
        // One colour goes over into the other.
        let (from, to) = ((sung - soft / 2.).max(0.), (sung + soft / 2.).min(self.width));
        part(0., from, &self.after, alpha);
        part(from, self.width, &self.before, alpha);
        const STEPS: usize = 6;
        for i in 0..STEPS {
            let at = |i: usize| from + (to - from) * i as f64 / STEPS as f64;
            part(at(i), at(i + 1), &self.after, alpha * (1. - (i as f64 + 0.5) / STEPS as f64));
        }
    }
}

/// The letters of `scene`, measured and kept.
#[derive(Default)]
pub struct Faces {
    family: String,
    /// For a picture that is turned afterwards.
    upright: bool,
    fonts: Option<[Held; 2]>,
    lines: HashMap<(Cut, Rc<str>), Rc<Line>>,
    halos: HashMap<(Cut, Rc<str>, Option<Rgb>), Rc<Halo>>,
}
struct Halo {
    size: (f64, f64),
    image: Held,
}
/// Letters are measured this high, and this high in the pictures of light and shadow.
const EM: f64 = 100.;
const SMALL: f64 = 28.;
const ROOM: f64 = 8.;
impl Faces {
    pub unsafe fn choose(&mut self, family: &str, upright: bool) {
        if self.fonts.is_none() || self.family != family || self.upright != upright {
            *self = Self { family: family.into(), upright, fonts: Some([font(family, EM, true), font(family, EM, false)]), ..Default::default() };
        }
    }
    unsafe fn line(&mut self, cut: Cut, words: &Rc<str>) -> Rc<Line> {
        if self.lines.len() > 1500 {
            self.lines.clear();
        }
        let font = &self.fonts.as_ref().expect("a font was chosen")[usize::from(cut != Cut::Heavy)];
        let make = || {
            let mut line = Line::new(words, font, self.upright);
            if self.upright {
                // Their middle is where the letters of other lines stand.
                (line.up, line.down) = (EM * 0.62, EM * 0.62);
            }
            Rc::new(line)
        };
        self.lines.entry((cut, words.clone())).or_insert_with(make).clone()
    }
    /// The light of a word in one colour, or its shadow in another.
    unsafe fn halo(&mut self, cut: Cut, words: &Rc<str>, own: Rgb, light: bool) -> Rc<Halo> {
        let line = self.line(cut, words);
        if self.halos.len() > 300 {
            self.halos.clear();
        }
        // The shadow has one colour for the whole song.
        let key = (cut, words.clone(), light.then_some(own));
        if let Some(h) = self.halos.get(&key) {
            return h.clone();
        }
        let zoom = SMALL / EM;
        let (w, h) = ((line.width * zoom + ROOM * 2.).ceil() as usize, ((line.up + line.down) * zoom + ROOM * 2.).ceil() as usize);
        let c = canvas(w, h);
        CGContextTranslateCTM(c.0, ROOM, h as f64 - ROOM);
        CGContextScaleCTM(c.0, zoom, -zoom);
        ink(c.0, WHITE, 1.);
        line.draw(c.0, 0., line.up, cut == Cut::Lean);
        let dots = std::slice::from_raw_parts_mut(CGBitmapContextGetData(c.0), w * h * 4);
        let (reach, times) = if light { (3, 5) } else { (1, 3) };
        let soft = scene::blur(&dots.chunks_exact(4).map(|d| d[3]).collect::<Vec<_>>(), w, h, reach);
        for (dot, a) in dots.chunks_exact_mut(4).zip(soft) {
            let a = (a as u32 * times / 2).min(255);
            let of = |v: u8| (v as u32 * a / 255) as u8;
            dot.copy_from_slice(&[of(own[2]), of(own[1]), of(own[0]), a as u8]);
        }
        let halo = Rc::new(Halo { size: (w as f64, h as f64), image: Held(CGBitmapContextCreateImage(c.0)) });
        self.halos.insert(key, halo.clone());
        halo
    }
    pub fn forget_shadows(&mut self) {
        self.halos.clear();
    }
}
impl Measure for Faces {
    fn width(&mut self, cut: Cut, text: &Rc<str>) -> f64 {
        unsafe { self.line(cut, text).width / EM }
    }
}

/// Draws a song running by, in points.
pub struct Song<'a> {
    pub c: Id,
    pub faces: &'a mut Faces,
    pub shade: Rgb,
}
impl Measure for Song<'_> {
    fn width(&mut self, cut: Cut, text: &Rc<str>) -> f64 {
        self.faces.width(cut, text)
    }
}
impl karaoke::Pen for Song<'_> {
    fn shade(&mut self, cut: Cut, size: f64, x: f64, y: f64, text: &Rc<str>, alpha: f64) {
        if alpha < 0.03 || text.is_empty() {
            return;
        }
        unsafe {
            let halo = self.faces.halo(cut, text, self.shade, false);
            let (zoom, half) = (size / SMALL, self.faces.width(cut, text) * size / 2.);
            let (w, h) = (halo.size.0 * zoom, halo.size.1 * zoom);
            CGContextSaveGState(self.c);
            CGContextSetAlpha(self.c, alpha.min(1.) * 0.75);
            picture(self.c, &halo.image, Rect(x + half - w / 2., y - h / 2., w, h));
            CGContextRestoreGState(self.c);
        }
    }
    fn text(&mut self, cut: Cut, size: f64, x: f64, y: f64, text: &Rc<str>, own: Rgb, alpha: f64) {
        if alpha < 0.01 || text.is_empty() {
            return;
        }
        unsafe {
            let line = self.faces.line(cut, text);
            CGContextSaveGState(self.c);
            CGContextTranslateCTM(self.c, x, y);
            CGContextScaleCTM(self.c, size / EM, size / EM);
            ink(self.c, own, alpha);
            line.draw(self.c, 0., (line.up - line.down) / 2., false);
            CGContextRestoreGState(self.c);
        }
    }
    fn within(&mut self, [x, y, w, h]: [f64; 4], draw: impl FnOnce(&mut Self)) {
        unsafe {
            CGContextSaveGState(self.c);
            CGContextClipToRect(self.c, Rect(x, y, w.max(0.), h));
            draw(self);
            CGContextRestoreGState(self.c);
        }
    }
    fn bar(&mut self, [x, y, w, h]: [f64; 4], round: f64, own: Rgb, alpha: f64) {
        unsafe { round_box(self.c, Rect(x, y, w, h), round, own, alpha) }
    }
    fn dot(&mut self, x: f64, y: f64, radius: f64, own: Rgb, alpha: f64) {
        unsafe {
            ink(self.c, own, alpha);
            disc(self.c, x, y, radius);
        }
    }
}

pub struct Tones {
    pub ink: Rgb,
    pub accent: Rgb,
    pub shade: Rgb,
    pub level: f64,
}
pub unsafe fn perform(c: Id, scene: &Scene, faces: &mut Faces, t: &Tones) {
    for v in &scene.glyphs {
        for (own, force, light) in [(t.shade, 0.75, false), (t.accent, v.glow * 0.85, true)] {
            let force = force * v.alpha * t.level;
            if force < 0.02 || v.text.is_empty() {
                continue;
            }
            let halo = faces.halo(v.cut, &v.text, own, light);
            let zoom = v.size * v.scale / SMALL;
            let (w, h) = (halo.size.0 * zoom, halo.size.1 * zoom);
            CGContextSaveGState(c);
            CGContextSetAlpha(c, force.min(1.));
            picture(c, &halo.image, Rect(v.x - w / 2., v.y - h / 2., w, h));
            CGContextRestoreGState(c);
        }
    }
    for v in &scene.guides {
        let (x, y) = v.corner;
        let far = x + if v.left { v.reach.0 } else { -v.reach.0 };
        stroke(c, &[(x, y - v.reach.1), (x, y), (far, y)], 1.3, if v.lit { t.accent } else { t.ink }, v.alpha * t.level);
    }
    for v in &scene.glyphs {
        if v.alpha * t.level < 0.01 || v.text.is_empty() {
            continue;
        }
        let line = faces.line(v.cut, &v.text);
        let (lean, zoom) = (v.cut == Cut::Lean, v.size * v.scale / EM);
        CGContextSaveGState(c);
        CGContextTranslateCTM(c, v.x, v.y);
        CGContextRotateCTM(c, v.turn.to_radians());
        CGContextScaleCTM(c, zoom, zoom);
        ink(c, if lean { t.accent } else { t.ink }, v.alpha * t.level);
        line.draw(c, -line.width / 2., (line.up - line.down) / 2., lean);
        CGContextRestoreGState(c);
    }
    for v in &scene.rays {
        stroke(c, &[v.from, v.to], v.width, t.accent, v.alpha * t.level);
    }
    if let Some((dots, breath)) = scene.dots {
        let u = (scene.middle.0 / 60.).clamp(5., 11.);
        for (i, alpha) in dots.into_iter().enumerate() {
            ink(c, t.ink, alpha * t.level);
            disc(c, scene.middle.0 + (i as f64 - 1.) * u * 4.2, scene.middle.1, u * breath);
        }
    }
}
