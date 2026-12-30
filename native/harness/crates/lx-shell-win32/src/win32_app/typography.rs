use super::*;
use std::collections::HashMap;

#[derive(PartialEq, Eq, Hash)]
struct Label {
    font: usize,
    width: i32,
    height: i32,
    color: u32,
    flags: u32,
    text: String,
}

struct Texture(*mut GpBitmap);
impl Drop for Texture {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.0.cast());
        }
    }
}

#[derive(Default)]
struct GlyphCache {
    pixels: usize,
    entries: HashMap<Label, Texture>,
}

thread_local! { static CACHE: RefCell<GlyphCache> = RefCell::new(GlyphCache::default()); }
/// The font everything is measured for. GDI+ draws it well.
pub(super) const USUAL: &str = "Microsoft YaHei UI";
// Not so with every other font: it takes the wrong weight of some, and knows nothing of those that are not installed.
// GDI draws all of them.
thread_local! {
    static OTHER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// How much heavier than usual the user wants all text.
    static MORE: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
    static CHOSEN: RefCell<HashMap<(String, i32), (String, i32)>> = RefCell::default();
}
pub(super) fn family(name: &str, weight: u32) {
    let more = weight as i32 - 400;
    OTHER.set(more != 0 || !name.eq_ignore_ascii_case(USUAL));
    MORE.set(more);
    CHOSEN.with_borrow_mut(HashMap::clear);
}
const WEIGHTS: [(&str, i32); 17] = [
    ("thin", 100), ("extralight", 200), ("ultralight", 200), ("light", 300), ("demilight", 350), ("semilight", 350), ("regular", 400), ("normal", 400), ("book", 400),
    ("medium", 500), ("semibold", 600), ("demibold", 600), ("bold", 700), ("extrabold", 800), ("ultrabold", 800), ("black", 900), ("heavy", 900),
];
/// `Noto Sans SC Medium` is `Noto Sans SC` with a weight of 500.
fn split(family: &str) -> (&str, Option<i32>) {
    let last = family.rsplit_once(' ').and_then(|(stem, word)| Some((stem, WEIGHTS.iter().find(|(name, _)| word.eq_ignore_ascii_case(name))?.1)));
    last.map_or((family, None), |(stem, weight)| (stem, Some(weight)))
}
/// The nearest of the weights there are. Between two, the one further from the usual.
fn nearest(all: &[(String, i32)], wanted: i32) -> Option<&(String, i32)> {
    all.iter().min_by_key(|(_, w)| ((w - wanted).abs(), if wanted < 400 { *w } else { -*w }))
}
/// Windows puts the weights of a font into families of their own, each with its usual one and a bold one. This finds
/// the one for `weight` as the user wants it.
pub(super) unsafe fn face(family: &str, weight: i32) -> (String, i32) {
    if MORE.get() == 0 {
        return (family.into(), weight);
    }
    let key = (family.to_string(), weight);
    if let Some(known) = CHOSEN.with_borrow(|c| c.get(&key).cloned()) {
        return known;
    }
    let (stem, own) = split(family);
    let wanted = (if weight == 400 { own.unwrap_or(400) } else { weight } + MORE.get()).clamp(100, 900);
    let all: Vec<_> = faces("").into_iter().filter(|(name, _)| split(name).0.eq_ignore_ascii_case(stem)).flat_map(|(name, _)| faces(&name)).collect();
    // Without a bold one Windows makes it bolder, as it does for the usual headings.
    let found = nearest(&all, wanted).map_or((family.into(), wanted), |(name, w)| (name.clone(), if wanted >= 600 && *w < 550 { 700 } else { *w }));
    CHOSEN.with_borrow_mut(|c| c.insert(key, found.clone()));
    found
}
/// The weights of a family, or every family.
unsafe fn faces(family: &str) -> Vec<(String, i32)> {
    use windows_sys::Win32::Graphics::Gdi::EnumFontFamiliesExW;
    unsafe extern "system" fn found(font: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, list: isize) -> i32 {
        let raw = &(*font).lfFaceName;
        (*(list as *mut Vec<(String, i32)>)).push((String::from_utf16_lossy(&raw[..raw.iter().position(|c| *c == 0).unwrap_or(raw.len())]), (*font).lfWeight));
        1
    }
    let mut ask: LOGFONTW = std::mem::zeroed();
    ask.lfCharSet = DEFAULT_CHARSET;
    for (to, from) in ask.lfFaceName[..31].iter_mut().zip(family.encode_utf16()) {
        *to = from;
    }
    let mut all = Vec::new();
    let dc = CreateCompatibleDC(null_mut());
    EnumFontFamiliesExW(dc, &ask, Some(found), &mut all as *mut _ as isize, 0);
    DeleteDC(dc);
    all.sort();
    all.dedup();
    all
}
#[test]
fn finds_the_weight_the_user_wants() {
    assert_eq!((split("Noto Sans SC Medium"), split("Microsoft YaHei UI"), split("Light")), (("Noto Sans SC", Some(500)), ("Microsoft YaHei UI", None), ("Light", None)));
    let all = [("A Light".to_string(), 290), ("A".to_string(), 400), ("A".to_string(), 700)];
    let of = |w| nearest(&all, w).map(|f| f.1).unwrap();
    assert_eq!([300, 400, 500, 600, 900].map(of), [290, 400, 400, 700, 700]);
    unsafe {
        family(USUAL, 400);
        assert_eq!(face(USUAL, 700), (USUAL.into(), 700));
        family(USUAL, 600);
        let (name, weight) = face(USUAL, 400);
        assert!(split(&name).0 == USUAL && weight >= 600, "{name} {weight}");
        family(USUAL, 400);
    }
}

pub(super) fn clear() {
    CACHE.with(|cell| *cell.borrow_mut() = GlyphCache::default());
    FACES.with(|cell| {
        for (_, font) in cell.borrow_mut().drain() {
            unsafe { DeleteObject(font as HGDIOBJ) };
        }
    });
}

// The emoji font in the size of each text font.
thread_local! { static FACES: RefCell<HashMap<usize, HFONT>> = RefCell::default(); }

unsafe fn face_font(font: HFONT) -> HFONT {
    FACES.with(|cell| {
        *cell.borrow_mut().entry(font as usize).or_insert_with(|| {
            let mut f: LOGFONTW = std::mem::zeroed();
            GetObjectW(font as HGDIOBJ, size_of::<LOGFONTW>() as i32, (&mut f as *mut LOGFONTW).cast());
            f.lfWeight = 400;
            f.lfFaceName = [0; 32];
            for (to, from) in f.lfFaceName.iter_mut().zip("Segoe UI Emoji".encode_utf16()) {
                *to = from;
            }
            CreateFontIndirectW(&f)
        })
    })
}
fn is_face(c: char) -> bool {
    matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{2604}' | '\u{2607}'..='\u{26ff}' | '\u{2700}'..='\u{2712}' | '\u{2714}'..='\u{27bf}' | '\u{2b50}' | '\u{2b55}')
}
/// Joins and colours of emoji, which the font cannot draw here.
fn is_joint(c: char) -> bool {
    matches!(c, '\u{fe0f}' | '\u{200d}' | '\u{1f3fb}'..='\u{1f3ff}')
}
/// Text and emoji by turns. `true` marks emoji.
fn runs(text: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for c in text.chars().filter(|c| !is_joint(*c)) {
        match out.last_mut() {
            Some((face, run)) if *face == is_face(c) => run.push(c),
            _ => out.push((is_face(c), c.to_string())),
        }
    }
    out
}
unsafe fn plain_width(dc: HDC, font: HFONT, text: &str) -> i32 {
    let old = SelectObject(dc, font as HGDIOBJ);
    let text = wide(text);
    let mut size = SIZE::default();
    GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
    SelectObject(dc, old);
    size.cx
}
pub(super) unsafe fn width(dc: HDC, font: HFONT, text: &str) -> i32 {
    if !text.chars().any(is_face) {
        return plain_width(dc, font, text);
    }
    runs(text).iter().map(|(face, run)| plain_width(dc, if *face { face_font(font) } else { font }, run)).sum()
}

unsafe fn rasterize(dc: HDC, label: &Label) -> Option<Texture> {
    let mut bitmap = null_mut();
    if GdipCreateBitmapFromScan0(label.width, label.height, 0, 0xe200b, null(), &mut bitmap) != 0 {
        return None;
    }
    let image = Texture(bitmap);
    let mut graphics = null_mut();
    if GdipGetImageGraphicsContext(bitmap.cast(), &mut graphics) != 0 {
        return None;
    }
    let single = label.flags & DT_SINGLELINE != 0;
    if single && label.text.chars().any(is_face) {
        let done = draw_runs(dc, graphics, label);
        GdipDeleteGraphics(graphics);
        return done.then_some(image);
    }
    let mut font = null_mut();
    let mut format = null_mut();
    let mut brush = null_mut();
    let (r, g, b) = (
        label.color as u8,
        (label.color >> 8) as u8,
        (label.color >> 16) as u8,
    );
    let mut success = false;
    if GdipCreateFontFromDC(dc, &mut font) == 0
        && GdipStringFormatGetGenericTypographic(&mut format) == 0
        && GdipCreateSolidFill(argb_rgb(r, g, b, 255), &mut brush) == 0
    {
        let wrap = if single {
            StringFormatFlagsNoWrap
        } else {
            StringFormatFlagsLineLimit
        };
        GdipSetStringFormatFlags(format, wrap | StringFormatFlagsNoFitBlackBox);
        GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
        GdipSetStringFormatLineAlign(
            format,
            if single {
                StringAlignmentCenter
            } else {
                StringAlignmentNear
            },
        );
        GdipSetStringFormatAlign(
            format,
            match label.flags & (DT_CENTER | DT_RIGHT) {
                DT_CENTER => StringAlignmentCenter,
                DT_RIGHT => StringAlignmentFar,
                _ => StringAlignmentNear,
            },
        );
        GdipSetTextRenderingHint(graphics, TextRenderingHintAntiAliasGridFit);
        let rect = RectF {
            X: 0.,
            Y: 0.,
            Width: label.width as f32,
            Height: label.height as f32,
        };
        // The Chinese font sits differently in its line than the Latin one. An invisible Chinese space
        // gives lines without Chinese the same baseline as their neighbours.
        let text = if single && !label.text.chars().any(|c| c >= '\u{2e80}') { wide(&format!("{}\u{3000}", label.text)) } else { wide(&label.text) };
        success = GdipDrawString(
            graphics,
            text.as_ptr(),
            -1,
            font,
            &rect,
            format,
            brush.cast(),
        ) == 0;
    }
    if !brush.is_null() {
        GdipDeleteBrush(brush.cast());
    }
    if !format.is_null() {
        GdipDeleteStringFormat(format);
    }
    if !font.is_null() {
        GdipDeleteFont(font);
    }
    GdipDeleteGraphics(graphics);
    success.then_some(image)
}

/// One line with emoji. Each run gets its own font, side by side.
unsafe fn draw_runs(dc: HDC, graphics: *mut GpGraphics, label: &Label) -> bool {
    let font = label.font as HFONT;
    let total = width(dc, font, &label.text);
    let mut x = match label.flags & (DT_CENTER | DT_RIGHT) {
        DT_CENTER => ((label.width - total) / 2).max(0),
        DT_RIGHT => (label.width - total).max(0),
        _ => 0,
    };
    GdipSetTextRenderingHint(graphics, TextRenderingHintAntiAliasGridFit);
    let mut ok = true;
    for (face, run) in runs(&label.text) {
        let own = if face { face_font(font) } else { font };
        let w = plain_width(dc, own, &run);
        let old = SelectObject(dc, own as HGDIOBJ);
        let (mut gp, mut format, mut brush) = (null_mut(), null_mut(), null_mut());
        let color = argb_rgb(label.color as u8, (label.color >> 8) as u8, (label.color >> 16) as u8, 255);
        if GdipCreateFontFromDC(dc, &mut gp) == 0
            && GdipStringFormatGetGenericTypographic(&mut format) == 0
            && GdipCreateSolidFill(color, &mut brush) == 0
        {
            GdipSetStringFormatFlags(format, StringFormatFlagsNoWrap | StringFormatFlagsNoFitBlackBox | StringFormatFlagsMeasureTrailingSpaces);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            let rest = (label.width - x) as f32;
            let last = x + w >= label.width;
            GdipSetStringFormatTrimming(format, if last { StringTrimmingEllipsisCharacter } else { StringTrimmingNone });
            let rect = RectF { X: x as f32, Y: 0., Width: if last { rest } else { w as f32 + 8. }, Height: label.height as f32 };
            let same = if !face && !run.chars().any(|c| c >= '\u{2e80}') { format!("{run}\u{3000}") } else { run };
            let text = wide(&same);
            ok &= GdipDrawString(graphics, text.as_ptr(), -1, gp, &rect, format, brush.cast()) == 0;
        }
        if !brush.is_null() {
            GdipDeleteBrush(brush.cast());
        }
        if !format.is_null() {
            GdipDeleteStringFormat(format);
        }
        if !gp.is_null() {
            GdipDeleteFont(gp);
        }
        SelectObject(dc, old);
        x += w;
        if x >= label.width {
            break;
        }
    }
    ok
}

pub(super) unsafe fn draw(
    dc: HDC,
    font: HFONT,
    rect: RECT,
    text: &str,
    color: u32,
    flags: u32,
) -> bool {
    if OTHER.get() {
        return false;
    }
    let w = rect.right - rect.left;
    let h = rect.bottom - rect.top;
    let pixels = w as usize * h as usize;
    if pixels > 1_200_000 {
        return false;
    }
    let key = Label {
        font: font as usize,
        width: w,
        height: h,
        color,
        flags,
        text: text.into(),
    };
    CACHE.with(|cell| {
        let mut cache = cell.borrow_mut();
        if !cache.entries.contains_key(&key) {
            let Some(image) = rasterize(dc, &key) else {
                return false;
            };
            if cache.pixels + pixels > 1_800_000 || cache.entries.len() >= 512 {
                *cache = GlyphCache::default();
            }
            cache.pixels += pixels;
            let bitmap = image.0;
            cache.entries.insert(key, image);
            return paint(dc, bitmap, rect, w, h);
        }
        paint(dc, cache.entries[&key].0, rect, w, h)
    })
}

unsafe fn paint(dc: HDC, bitmap: *mut GpBitmap, rect: RECT, w: i32, h: i32) -> bool {
    let mut g = null_mut();
    if GdipCreateFromHDC(dc, &mut g) != 0 {
        return false;
    }
    GdipSetInterpolationMode(g, InterpolationModeNearestNeighbor);
    let ok = GdipDrawImageRectRectI(
        g,
        bitmap.cast(),
        rect.left,
        rect.top,
        w,
        h,
        0,
        0,
        w,
        h,
        UnitPixel,
        null(),
        0,
        null_mut(),
    ) == 0;
    GdipDeleteGraphics(g);
    ok
}

/// How far the singing has come in the part `row` of a line, in pixels.
pub(super) unsafe fn reach(dc: HDC, font: HFONT, line: &lx_contract::LyricLineDto, row: (usize, usize), ms: u64) -> i32 {
    let i = line.words.partition_point(|w| w.start <= ms);
    if i == 0 {
        return 0;
    }
    let word = &line.words[i - 1];
    let width = |end: usize| width(dc, font, line.text.get(row.0..end.clamp(row.0, row.1)).unwrap_or_default());
    let from = width(word.from);
    let fraction = ((ms - word.start) as f64 / word.duration.max(1) as f64).min(1.);
    let end = from + ((width(word.to) - from) as f64 * fraction).round() as i32;
    // The last pixels of a letter may reach over its measured width.
    if fraction >= 1. && word.to >= row.1 { i32::MAX / 4 } else { end }
}
