//! Draws what `lx_contract::scene` puts on the stage: measures the letters, keeps their outlines, and
//! lays light and shadow below them. For the page of the lyrics and the lyrics on the desktop.
use super::*;
pub(super) use lx_contract::scene::*;
use std::{collections::HashMap, rc::Rc};
use windows_sys::Win32::Graphics::Gdi as gdi;

/// What was measured, so that a picture needs neither GDI nor new outlines.
#[derive(Default)]
pub(super) struct Faces {
    family: String,
    /// For a picture that is turned afterwards: Chinese letters lie on their side here.
    upright: bool,
    dc: HDC,
    fonts: [HFONT; 3],
    widths: HashMap<(Cut, Rc<str>), f64>,
    paths: HashMap<(Cut, Rc<str>), Outline>,
    halos: HashMap<(Cut, Rc<str>, bool), Rc<Halo>>,
}
/// The light or the shadow around a text: how much of it is where, small because it is soft.
struct Halo {
    size: (i32, i32),
    ink: Vec<u8>,
}
/// Height of the letters in such a picture, and the room around them.
const SMALL: f32 = 28.;
const ROOM: f32 = 8.;

/// The memory a picture is drawn into, and the part of it that may change. GDI+ needs a third of a
/// millisecond for every soft picture it lays over another; a page of lyrics has dozens.
pub(super) struct Sheet {
    pub bits: *mut u32,
    pub size: (i32, i32),
    pub clip: RECT,
}
impl Sheet {
    /// Of a picture whose rows go from top to bottom.
    pub unsafe fn of(dc: HDC, view: RECT) -> Self {
        let mut b: BITMAP = std::mem::zeroed();
        GetObjectW(GetCurrentObject(dc, OBJ_BITMAP as u32), size_of::<BITMAP>() as i32, (&mut b as *mut BITMAP).cast());
        let (mut clip, mut all) = (RECT::default(), RECT::default());
        GetClipBox(dc, &mut all);
        IntersectRect(&mut clip, &all, &view);
        Self { bits: if b.bmBitsPixel == 32 { b.bmBits.cast() } else { null_mut() }, size: (b.bmWidth, b.bmHeight), clip }
    }
    /// `zoom` is the size of one point of the halo, which has its centre at `x` and `y`.
    unsafe fn soak(&self, halo: &Halo, x: f64, y: f64, zoom: f64, color: [u8; 3], force: f64) {
        if self.bits.is_null() {
            return;
        }
        let (w, h) = halo.size;
        let left = x - w as f64 * zoom / 2.;
        let top = y - h as f64 * zoom / 2.;
        let clip = |v: f64, low: i32, high: i32| (v as i32).clamp(low.max(0), high.max(0));
        let (x0, x1) = (clip(left, self.clip.left, self.clip.right.min(self.size.0)), clip(left + w as f64 * zoom, self.clip.left, self.clip.right.min(self.size.0)));
        let (y0, y1) = (clip(top, self.clip.top, self.clip.bottom.min(self.size.1)), clip(top + h as f64 * zoom, self.clip.top, self.clip.bottom.min(self.size.1)));
        let force = (force.clamp(0., 1.) * 256.) as u32;
        let [r, g, b] = color.map(|v| v as u32);
        let step = (256. / zoom) as i32;
        let from = (((x0 as f64 + 0.5 - left) / zoom - 0.5) * 256.) as i32;
        for y in y0..y1 {
            let v = ((((y as f64 + 0.5 - top) / zoom - 0.5) * 256.) as i32).clamp(0, (h - 1) * 256);
            let (row, below, part) = ((v >> 8) * w, ((v >> 8) + 1).min(h - 1) * w, v & 255);
            let line = std::slice::from_raw_parts_mut(self.bits.add((y * self.size.0 + x0) as usize), (x1 - x0).max(0) as usize);
            let mut u = from;
            for dot in line {
                let at = u.clamp(0, (w - 1) * 256);
                u += step;
                let (i, next, side) = (at >> 8, ((at >> 8) + 1).min(w - 1), at & 255);
                let ink = |n: i32| *halo.ink.get_unchecked(n as usize) as i32;
                let upper = ink(row + i) * (256 - side) + ink(row + next) * side;
                let lower = ink(below + i) * (256 - side) + ink(below + next) * side;
                let a = ((upper * (256 - part) + lower * part) >> 16) as u32 * force >> 8;
                if a == 0 {
                    continue;
                }
                let old = *dot;
                let mix = |shift: u32, own: u32| ((own * a + (old >> shift & 255) * (255 - a) + 127) / 255) << shift;
                *dot = mix(24, 255) | mix(16, r) | mix(8, g) | mix(0, b);
            }
        }
    }
}

/// Soft and dark behind a text that is drawn afterwards. `x` is its middle.
pub(super) struct Shade {
    pub sheet: Sheet,
    pub color: [u8; 3],
    /// Pixels of a DIP, and where the picture begins.
    pub unit: f64,
    pub origin: (f64, f64),
}
impl Shade {
    pub unsafe fn lay(&self, g: *mut GpGraphics, faces: &mut Faces, (cut, text): (Cut, &Rc<str>), size: f64, x: f64, y: f64, force: f64) {
        if force < 0.02 || text.is_empty() {
            return;
        }
        if let Some(halo) = faces.halo(cut, text, false) {
            // GDI+ may have work waiting for the same memory.
            GdipFlush(g, FlushIntentionSync);
            self.sheet.soak(&halo, self.origin.0 + x * self.unit, self.origin.1 + y * self.unit, size * self.unit / SMALL as f64, self.color, force * 0.75);
        }
    }
}

struct Outline(*mut GpPath, f32);
impl Drop for Outline {
    fn drop(&mut self) {
        unsafe { GdipDeletePath(self.0) };
    }
}
impl Drop for Faces {
    fn drop(&mut self) {
        self.close();
    }
}
/// Outlines are made this high and scaled when they are drawn.
pub(super) const EM: i32 = 100;

impl Faces {
    fn close(&mut self) {
        unsafe {
            if !self.dc.is_null() {
                DeleteDC(self.dc);
                for font in self.fonts {
                    DeleteObject(font as HGDIOBJ);
                }
            }
        }
        self.dc = null_mut();
    }
    pub fn choose(&mut self, family: &str) {
        self.choose_as(family, false);
    }
    pub fn choose_as(&mut self, family: &str, upright: bool) {
        if self.family == family && self.upright == upright && !self.dc.is_null() {
            return;
        }
        self.upright = upright;
        self.close();
        self.widths.clear();
        self.paths.clear();
        self.halos.clear();
        self.family = family.into();
        let name = wide(&format!("{}{family}", if upright { "@" } else { "" }));
        unsafe {
            self.dc = CreateCompatibleDC(null_mut());
            self.fonts = [(700, 0), (400, 0), (400, 1)].map(|(weight, italic)| CreateFontW(-EM, 0, 0, 0, weight, italic, 0, 0, 1, 0, 0, ANTIALIASED_QUALITY as u32, 0, name.as_ptr()));
        }
    }
}
impl Measure for Faces {
    /// Of one pixel high letters.
    fn width(&mut self, cut: Cut, text: &Rc<str>) -> f64 {
        if let Some(w) = self.widths.get(&(cut, text.clone())) {
            return *w;
        }
        if self.widths.len() > 2000 {
            self.widths.clear();
        }
        let part = wide(text);
        let mut size = SIZE::default();
        unsafe {
            SelectObject(self.dc, self.fonts[cut as usize] as HGDIOBJ);
            GetTextExtentPoint32W(self.dc, part.as_ptr(), part.len() as i32 - 1, &mut size);
        }
        let w = size.cx as f64 / EM as f64;
        self.widths.insert((cut, text.clone()), w);
        w
    }
}
impl Faces {
    pub unsafe fn outline(&mut self, cut: Cut, text: &Rc<str>) -> Option<(*mut GpPath, f32)> {
        if let Some(o) = self.paths.get(&(cut, text.clone())) {
            return Some((o.0, o.1));
        }
        if self.paths.len() > 400 {
            self.paths.clear();
        }
        if self.upright || !self.family.eq_ignore_ascii_case(typography::USUAL) {
            let (path, middle) = self.lying(cut, text)?;
            self.paths.insert((cut, text.clone()), Outline(path, middle));
            return Some((path, middle));
        }
        let (mut family, mut format, mut path) = (null_mut(), null_mut(), null_mut());
        // Some fonts are unknown to GDI+.
        for name in [self.family.as_str(), "Microsoft YaHei UI", "Microsoft YaHei", "Segoe UI"] {
            if GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut family) == 0 {
                break;
            }
        }
        // The usual format belongs to everybody and is changed elsewhere.
        let mut shared = null_mut();
        if family.is_null() || GdipStringFormatGetGenericTypographic(&mut shared) != 0 || GdipCloneStringFormat(shared, &mut format) != 0 {
            return None;
        }
        GdipSetStringFormatAlign(format, StringAlignmentNear);
        GdipSetStringFormatLineAlign(format, StringAlignmentNear);
        if GdipCreatePath(FillModeWinding, &mut path) != 0 {
            GdipDeleteStringFormat(format);
            return None;
        }
        let style = match cut {
            Cut::Heavy => FontStyleBold,
            Cut::Usual => FontStyleRegular,
            Cut::Lean => FontStyleItalic,
        };
        let (mut em, mut up, mut down) = (1u16, 1u16, 0u16);
        GdipGetEmHeight(family, style, &mut em);
        GdipGetCellAscent(family, style, &mut up);
        GdipGetCellDescent(family, style, &mut down);
        let words = wide(text);
        let area = RectF { X: 0., Y: 0., Width: 100_000., Height: 1000. };
        GdipAddPathString(path, words.as_ptr(), words.len() as i32 - 1, family, style, EM as f32, &area, format);
        GdipDeleteStringFormat(format);
        GdipDeleteFontFamily(family);
        let middle = (up as f32 + down as f32) / em.max(1) as f32 * EM as f32 / 2.;
        self.paths.insert((cut, text.clone()), Outline(path, middle));
        Some((path, middle))
    }
    /// GDI knows how to lay the letters of a vertical line, commas and brackets as well.
    unsafe fn lying(&self, cut: Cut, text: &Rc<str>) -> Option<(*mut GpPath, f32)> {
        let words = wide(text);
        let mut size: TEXTMETRICW = std::mem::zeroed();
        SelectObject(self.dc, self.fonts[cut as usize] as HGDIOBJ);
        GetTextMetricsW(self.dc, &mut size);
        SetBkMode(self.dc, TRANSPARENT as _);
        gdi::BeginPath(self.dc);
        gdi::TextOutW(self.dc, 0, 0, words.as_ptr(), words.len() as i32 - 1);
        gdi::EndPath(self.dc);
        let count = gdi::GetPath(self.dc, null_mut(), null_mut(), 0).max(0);
        let (mut points, mut kinds) = (vec![POINT::default(); count as usize], vec![0u8; count as usize]);
        gdi::GetPath(self.dc, points.as_mut_ptr(), kinds.as_mut_ptr(), count);
        let points: Vec<PointF> = points.iter().map(|p| PointF { X: p.x as f32, Y: p.y as f32 }).collect();
        // Begin 6, line 2, curve 4, and 1 for the last of a figure; there 0, 1, 3 and 128.
        for k in &mut kinds {
            let end = if *k & 1 != 0 { 128 } else { 0 };
            *k = match *k & 6 { 6 => 0, 2 => 1, _ => 3 } | end;
        }
        let mut path = null_mut();
        let made = GdipCreatePath2(points.as_ptr(), kinds.as_ptr(), count, FillModeWinding, &mut path) == 0;
        (made && !path.is_null()).then_some((path, size.tmHeight as f32 / 2.))
    }
    unsafe fn halo(&mut self, cut: Cut, text: &Rc<str>, light: bool) -> Option<Rc<Halo>> {
        let key = (cut, text.clone(), light);
        if let Some(h) = self.halos.get(&key) {
            return Some(h.clone());
        }
        if self.halos.len() > 300 {
            self.halos.clear();
        }
        let long = self.width(cut, text) as f32 * SMALL;
        let (path, middle) = self.outline(cut, text)?;
        let zoom = SMALL / EM as f32;
        let (w, h) = ((long + ROOM * 2.).ceil() as i32, (middle * 2. * zoom + ROOM * 2.).ceil() as i32);
        let mut dots = vec![0u32; (w * h) as usize];
        let (mut image, mut g, mut brush) = (null_mut(), null_mut(), null_mut());
        if GdipCreateBitmapFromScan0(w, h, w * 4, 0xe200b, dots.as_mut_ptr().cast(), &mut image) != 0 {
            return None;
        }
        if GdipGetImageGraphicsContext(image.cast(), &mut g) == 0 && GdipCreateSolidFill(u32::MAX, &mut brush) == 0 {
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipTranslateWorldTransform(g, ROOM, ROOM, MatrixOrderPrepend);
            GdipScaleWorldTransform(g, zoom, zoom, MatrixOrderPrepend);
            GdipFillPath(g, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
            GdipDeleteGraphics(g);
        }
        GdipDisposeImage(image.cast());
        let ink: Vec<u8> = dots.iter().map(|d| (d >> 24) as u8).collect();
        let (reach, times) = if light { (3, 5) } else { (1, 3) };
        let ink = blur(&ink, w as usize, h as usize, reach).into_iter().map(|v| (v as u32 * times / 2).min(255) as u8).collect();
        let halo = Rc::new(Halo { size: (w, h), ink });
        self.halos.insert(key, halo.clone());
        Some(halo)
    }
}

pub(super) fn tone(c: [u8; 3], alpha: f64) -> u32 {
    argb_rgb(c[0], c[1], c[2], (alpha * 255.).clamp(0., 255.) as u8)
}
/// `shade` puts something dark behind the letters, for a background nobody knows.
#[allow(clippy::too_many_arguments)]
pub(super) unsafe fn paint(g: *mut GpGraphics, sheet: &Sheet, scene: &Scene, faces: &mut Faces, origin: (i32, i32), ink: [u8; 3], accent: [u8; 3], level: f64, shade: Option<[u8; 3]>) {
    let mut state = 0;
    GdipSaveGraphics(g, &mut state);
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipTranslateWorldTransform(g, origin.0 as f32, origin.1 as f32, MatrixOrderPrepend);
    let line = |points: &[(f64, f64)], width: f64, color: u32| {
        let points: Vec<PointF> = points.iter().map(|p| PointF { X: p.0 as f32, Y: p.1 as f32 }).collect();
        let mut pen = null_mut();
        if GdipCreatePen1(color, width as f32, UnitPixel, &mut pen) == 0 {
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            GdipDrawLines(g, pen, points.as_ptr(), points.len() as i32);
            GdipDeletePen(pen);
        }
    };
    // Below everything else, and before GDI+ has work waiting for the same memory.
    GdipFlush(g, FlushIntentionSync);
    GdiFlush();
    for v in &scene.glyphs {
        for (color, force, light) in [(shade.unwrap_or_default(), if shade.is_some() { 0.75 } else { 0. }, false), (accent, v.glow * 0.85, true)] {
            let force = force * v.alpha * level;
            if force < 0.02 || v.text.is_empty() {
                continue;
            }
            if let Some(halo) = faces.halo(v.cut, &v.text, light) {
                sheet.soak(&halo, v.x + origin.0 as f64, v.y + origin.1 as f64, v.size * v.scale / SMALL as f64, color, force);
            }
        }
    }
    for v in &scene.guides {
        let (x, y) = v.corner;
        let far = x + if v.left { v.reach.0 } else { -v.reach.0 };
        line(&[(x, y - v.reach.1), (x, y), (far, y)], 1.3, tone(if v.lit { accent } else { ink }, v.alpha * level));
    }
    for v in &scene.glyphs {
        if v.alpha * level < 0.01 || v.text.is_empty() {
            continue;
        }
        let half = faces.width(v.cut, &v.text) * EM as f64 / 2.;
        let Some((path, middle)) = faces.outline(v.cut, &v.text) else { continue };
        let mut inner = 0;
        GdipSaveGraphics(g, &mut inner);
        let zoom = (v.size * v.scale / EM as f64) as f32;
        GdipTranslateWorldTransform(g, v.x as f32, v.y as f32, MatrixOrderPrepend);
        GdipRotateWorldTransform(g, v.turn as f32, MatrixOrderPrepend);
        GdipScaleWorldTransform(g, zoom, zoom, MatrixOrderPrepend);
        GdipTranslateWorldTransform(g, -half as f32, -middle, MatrixOrderPrepend);
        let mut brush = null_mut();
        if GdipCreateSolidFill(tone(if v.cut == Cut::Lean { accent } else { ink }, v.alpha * level), &mut brush) == 0 {
            GdipFillPath(g, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
        }
        GdipRestoreGraphics(g, inner);
    }
    for v in &scene.rays {
        line(&[v.from, v.to], v.width, tone(accent, v.alpha * level));
    }
    if let Some((dots, breath)) = scene.dots {
        let u = (scene.middle.0 / 60.).clamp(5., 11.);
        for (i, alpha) in dots.into_iter().enumerate() {
            gp_circle(g, (scene.middle.0 + (i as f64 - 1.) * u * 4.2) as f32, scene.middle.1 as f32, (u * breath) as f32, tone(ink, alpha * level));
        }
    }
    GdipRestoreGraphics(g, state);
}

#[cfg(test)]
mod tests {
    use super::*;
    use lx_contract::LyricLineDto;

    fn line(time_ms: u64, text: &str) -> LyricLineDto {
        LyricLineDto { words: vec![], time_ms, text: text.into(), translation: None, roman: None }
    }
    fn order<'a>(style: &'a str, lines: &'a [LyricLineDto], at: u64) -> Order<'a> {
        Order { style, lines, at, size: (900, 500), unit: 1., letters: 0., scale: 100., sparks: true }
    }

    /// `cargo test --release -p lx-shell-win32 cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn cost_of_a_picture() {
        unsafe {
            let mut token = 0;
            let input = GdiplusStartupInput { GdiplusVersion: 1, ..std::mem::zeroed() };
            GdiplusStartup(&mut token, &input, null_mut());
            let (mut image, mut g) = (null_mut(), null_mut());
            let mut dots = vec![0u32; 900 * 500];
            let sheet = Sheet { bits: dots.as_mut_ptr(), size: (900, 500), clip: rc(0, 0, 900, 500) };
            GdipCreateBitmapFromScan0(900, 500, 3600, 0xe200b, dots.as_mut_ptr().cast(), &mut image);
            GdipGetImageGraphicsContext(image.cast(), &mut g);
            let mut faces = Faces::default();
            faces.choose("Microsoft YaHei UI");
            let lines = [line(0, "从出生那年就飘着 童年的荡秋千 随记忆一直晃到现在"), line(6000, "end")];
            for (style, _) in STYLES {
                for shade in [None, Some([0; 3])] {
                    let (mut made, mut drawn) = (0, 0);
                    for i in 0..600 {
                        let t = std::time::Instant::now();
                        let scene = set_up(&mut faces, &order(style, &lines, i * 10));
                        made += t.elapsed().as_micros();
                        let t = std::time::Instant::now();
                        paint(g, &sheet, &scene, &mut faces, (0, 0), [255; 3], [90, 200, 120], 1., shade);
                        drawn += t.elapsed().as_micros();
                    }
                    println!("{style} {:?}: made {} us, drawn {} us", shade.is_some(), made / 600, drawn / 600);
                }
            }
        }
    }
}
