//! One line of a song played as a picture instead of a list: its words fly in, stand in steps, or
//! swell letter by letter. Everything random follows from the time of the line, so a line looks the
//! same whenever it comes back. This says what stands where; the shells measure the letters and draw.
use crate::LyricLineDto;
use std::rc::Rc;

/// Width of a text whose letters are one unit high.
pub trait Measure {
    fn width(&mut self, cut: Cut, text: &Rc<str>) -> f64;
}

pub const STYLES: [(&str, &str); 3] = [("flow", "流动"), ("steps", "阶梯"), ("tilt", "倾诉")];
pub fn is(style: &str) -> bool {
    STYLES.iter().any(|s| s.0 == style)
}
/// Words appear this long before they are sung.
const LEAD: f64 = 80.;
const TILT_LEAD: f64 = 250.;
const SPARK: f64 = 0.6;
/// How much a word grows while it is sung.
const SINGING: f64 = 1.4;

fn random(seed: f64, n: f64) -> f64 {
    let x = (seed + n).sin() * 10000.;
    x - x.floor()
}
pub fn unit(v: f64) -> f64 {
    v.clamp(0., 1.)
}
fn between(from: f64, to: f64, part: f64) -> f64 {
    from + (to - from) * part
}
fn ease(t: f64) -> f64 {
    1. - (1. - unit(t)).powi(3)
}
/// A spring let go `t` seconds ago: a little too far, at rest after half a second.
fn spring(t: f64) -> f64 {
    if t <= 0. { 0. } else { 1. - (-10. * t).exp() * ((10. * t).cos() + (10. * t).sin()) }
}
fn mark(c: char) -> bool {
    c.is_ascii_punctuation() && !matches!(c, '$' | '+' | '<' | '=' | '>' | '^' | '`' | '|' | '~')
        || matches!(c, '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{205e}' | '\u{3001}'..='\u{3003}' | '\u{3008}'..='\u{3011}' | '\u{3014}'..='\u{301f}' | '\u{30fb}' | '\u{ff01}'..='\u{ff0f}' | '\u{ff1a}'..='\u{ff20}' | '\u{ff3b}'..='\u{ff3d}' | '\u{ff5b}'..='\u{ff65}' | '¡' | '§' | '«' | '·' | '»' | '¿')
}
pub fn ideograph(c: char) -> bool {
    matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{1100}'..='\u{11ff}' | '\u{3005}'..='\u{3007}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}')
}

#[derive(Debug, Clone, PartialEq)]
struct Word {
    text: String,
    start: f64,
    end: f64,
}
struct Verse {
    start: f64,
    end: f64,
    words: Vec<Word>,
}
fn seen(words: &[Word]) -> usize {
    words.iter().map(|w| w.text.trim().chars().count()).sum()
}

/// Chinese, Japanese and Korean by letters, the rest by spaces, which stay with the word before.
fn split(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    for c in text.chars() {
        if c.is_whitespace() {
            if !word.is_empty() {
                word.push(' ');
                out.push(std::mem::take(&mut word));
            }
        } else if ideograph(c) {
            if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
            out.push(c.to_string());
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

fn verse(lines: &[LyricLineDto], i: usize) -> Verse {
    let line = &lines[i];
    let start = line.time_ms as f64;
    let mut words = Vec::new();
    for (n, w) in line.words.iter().enumerate() {
        // What stands between two words belongs to the first.
        let from = if n == 0 { 0 } else { w.from };
        let to = line.words.get(n + 1).map_or(line.text.len(), |next| next.from);
        if let Some(text) = line.text.get(from..to).filter(|t| !t.is_empty()) {
            let at = start + w.start as f64;
            words.push(Word { text: text.into(), start: at, end: at + w.duration as f64 });
        }
    }
    if words.is_empty() {
        let parts = split(&line.text);
        let count = |t: &str| t.trim().chars().count();
        let total = parts.iter().map(|p| count(p)).sum::<usize>().max(1) as f64;
        let next = lines[i + 1..].iter().map(|l| l.time_ms as f64).find(|t| *t > start).unwrap_or(f64::MAX);
        // Singing takes most of the time until the next line, but no more than a slow song needs.
        let span = (next - start).min(1500. + total * 600.) * 0.85;
        let mut at = start;
        for text in parts {
            let end = at + span * count(&text) as f64 / total;
            words.push(Word { text, start: at.round(), end: end.round() });
            at = end;
        }
    }
    Verse { start, end: words.last().map_or(start, |w| w.end), words }
}

/// Words that stay together, as ranges. Long passages without a mark are cut to about four letters.
fn units(words: &[Word]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    for (i, word) in words.iter().enumerate() {
        if i == from && !out.is_empty() && word.text.trim().chars().all(mark) {
            out.last_mut().unwrap().1 = i + 1;
            from = i + 1;
            continue;
        }
        let last = word.text.chars().last().unwrap_or(' ');
        let stop = (last.is_whitespace() || mark(last)) && !matches!(last, '\'' | '’' | '-');
        if i + 1 == words.len() || stop {
            let length = i + 1 - from;
            let pieces = if length <= 6 { 1 } else { length.div_ceil(4) };
            out.extend((0..pieces).map(|k| (from + length * k / pieces, from + length * (k + 1) / pieces)));
            from = i + 1;
        }
    }
    out
}

#[derive(Clone, Copy, Default)]
struct Shape {
    x: f64,
    y: f64,
    turn: f64,
    scale: f64,
    drift: f64,
    /// Room after the word for its growth.
    margin: f64,
}
/// Small letters scatter less, or they would cover each other.
fn loose(size: f64) -> f64 {
    (size / 64.).min(1.)
}
/// Distances that keep the words apart while they are `large` times their size.
fn apart(mut out: Vec<Shape>, widths: &[f64], gap: f64, large: f64) -> Vec<Shape> {
    for i in 0..out.len() {
        let grow = |i: usize| widths[i] * (out[i].scale * large - 1.) / 2.;
        let next = if i + 1 < out.len() { grow(i + 1) + out[i].x - out[i + 1].x } else { 0. };
        out[i].margin = (2. * gap).max(grow(i) + next + gap);
    }
    out
}
fn shapes(seed: f64, widths: &[f64], size: f64) -> Vec<Shape> {
    let out = (0..widths.len())
        .map(|i| {
            let r = |n| random(seed + i as f64, n) - 0.5;
            Shape { x: r(1.) * 36. * loose(size), y: r(2.) * 36. * loose(size), turn: r(3.) * 10., scale: 1.2 + r(4.) * 0.2, drift: r(5.) * 10., margin: 0. }
        })
        .collect();
    apart(out, widths, size * 0.08, SINGING)
}
struct Pose {
    x: f64,
    y: f64,
    scale: f64,
    turn: f64,
    alpha: f64,
    glow: f64,
}
/// Small, aside and unseen before; springs in and glows; sinks back and drifts when it is over.
fn pose(word: &Word, shape: &Shape, at: f64) -> Pose {
    let start = word.start - LEAD;
    let end = word.end.max(word.start + 150.);
    let (since, after) = ((at - start) / 1000., (at - end) / 1000.);
    let singing = ((end - word.start) / 1000.).max(0.08);
    let grown = shape.scale * SINGING;
    let e = spring(since);
    let mut p = Pose {
        x: shape.x + shape.y.sin() * 100. * (1. - e),
        y: shape.y + shape.x.cos() * 50. * (1. - e),
        scale: between(0.5, grown, e),
        turn: shape.turn + 20. * (1. - e),
        alpha: unit(since / 0.1) * between(0.5, 1., unit(since / singing)),
        glow: unit(since / (0.3 * singing).max(0.08)),
    };
    if after > 0. {
        let q = ease(after / 0.5);
        p.scale = between(grown, shape.scale, q);
        p.turn = shape.turn + shape.drift * unit(after / 5.);
        p.alpha = between(1., 0.82, q) * between(1., 0.5, ease(after / 0.8));
        p.glow = 1. - unit(after / 0.9);
    }
    p
}

#[derive(Debug, Clone, PartialEq)]
struct Step {
    from: usize,
    to: usize,
    x: f64,
    y: f64,
    scale: f64,
    left: bool,
}
fn steps(verse: &Verse, height: f64) -> Vec<Step> {
    let units = units(&verse.words);
    if units.is_empty() {
        return vec![];
    }
    let seed = verse.start / 1000.;
    let mut k = 0.;
    let mut next = || {
        k += 1.;
        random(seed, k)
    };
    let count = units.len().min(((height * 0.65 / 100.) as usize).max(1));
    let (mut rows, mut left, mut at) = (Vec::new(), units.len(), 0);
    for i in 0..count {
        let mut n = left;
        if i + 1 < count {
            let usual = left as f64 / (count - i) as f64;
            n = ((usual + (next() - 0.5) * usual).round() as usize).max(1).min((usual * 1.5).ceil() as usize);
        }
        let n = n.min(left - (count - i - 1)).max(1);
        let aside = 20. + next() * 80.;
        let on_left = i % 2 == 0;
        rows.push(Step {
            from: units[at].0,
            to: units[at + n - 1].1,
            x: if on_left { -aside } else { aside },
            y: (i as f64 - (count - 1) as f64 / 2.) * 2.5,
            scale: 0.8 + next() * 0.9,
            left: on_left,
        });
        at += n;
        left -= n;
    }
    rows
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Part {
    from: usize,
    to: usize,
    lean: bool,
    /// A short end of the line, shown larger.
    tail: bool,
}
fn cut(words: &[Word], units: &[(usize, usize)], n: usize) -> Vec<Part> {
    let total = seen(words) as f64;
    let mut before = vec![0.];
    for (from, to) in units {
        before.push(before.last().unwrap() + seen(&words[*from..*to]) as f64);
    }
    let mut parts = Vec::new();
    let mut from = 0;
    for k in 1..n {
        let mut best: Option<(f64, usize)> = None;
        for at in from + 1..=units.len() - (n - k) {
            let mut far = (before[at] - total * k as f64 / n as f64).abs();
            if words[units[at - 1].1 - 1].text.trim().chars().last().is_some_and(mark) {
                far -= total * 0.15;
            }
            if best.is_none_or(|b| far < b.0) {
                best = Some((far, at));
            }
        }
        let at = best.map_or(from + 1, |b| b.1);
        parts.push(Part { from: units[from].0, to: units[at - 1].1, ..Default::default() });
        from = at;
    }
    parts.push(Part { from: units[from].0, to: units[units.len() - 1].1, ..Default::default() });
    parts
}
fn parts(verse: &Verse, fits: impl Fn(&[Part]) -> bool) -> Vec<Part> {
    let units = units(&verse.words);
    if units.is_empty() {
        return vec![];
    }
    let seed = verse.start / 1000.;
    let score = (seen(&verse.words) as f64 + 4.).ln() / 24f64.ln() * (random(seed, 1.) * 0.6 + 0.7) * 0.75;
    let mut n = [0.45, 1.05, 1.7].iter().position(|limit| score < *limit).unwrap_or(3) + 1;
    let mut out;
    loop {
        out = cut(&verse.words, &units, n.min(units.len()));
        let lean: Vec<usize> = (0..out.len()).filter(|i| random(seed, 100. + *i as f64) < 0.35).collect();
        if !lean.is_empty() {
            out[lean[(random(seed, 200.) * lean.len() as f64) as usize]].lean = true;
        }
        if n >= 4 || n >= units.len() || fits(&out) {
            break;
        }
        n += 1;
    }
    if let [.., before, last] = &mut out[..] {
        let (short, long) = (seen(&verse.words[last.from..last.to]), seen(&verse.words[before.from..before.to]));
        last.tail = !last.lean && short <= 2 && short * 2 <= long;
    }
    out
}
/// How far a letter swells: a wave while it is sung, a rest of it afterwards.
fn swell(since: f64, length: f64) -> f64 {
    let d = length.clamp(0.2, 0.9);
    match since {
        s if s < 0. => 0.,
        s if s <= d => (s / d * std::f64::consts::PI).sin(),
        s => 0.25 * unit((s - d) / (d * 1.2)),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cut {
    Heavy,
    Usual,
    Lean,
}
/// Text around its centre.
pub struct Glyph {
    pub text: Rc<str>,
    pub cut: Cut,
    pub x: f64,
    pub y: f64,
    pub size: f64,
    pub scale: f64,
    pub turn: f64,
    pub alpha: f64,
    pub glow: f64,
}
pub struct Guide {
    pub left: bool,
    pub lit: bool,
    pub alpha: f64,
    /// The corner at the bottom, and how far the lines reach from it.
    pub corner: (f64, f64),
    pub reach: (f64, f64),
}
pub struct Ray {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub width: f64,
    pub alpha: f64,
}
#[derive(Default)]
pub struct Scene {
    pub glyphs: Vec<Glyph>,
    pub guides: Vec<Guide>,
    /// Breathing dots while nobody sings: how bright each is, and how large.
    pub dots: Option<([f64; 3], f64)>,
    pub rays: Vec<Ray>,
    /// The picture stays right for so many milliseconds of the song.
    pub wait: u32,
    pub middle: (f64, f64),
}

impl Scene {
    /// A smaller line at the bottom.
    pub fn note(&mut self, faces: &mut dyn Measure, text: &str, area: (i32, i32), size: f64) {
        if !text.is_empty() {
            let text: Rc<str> = text.into();
            let long = faces.width(Cut::Usual, &text) * size;
            let scale = (area.0 as f64 * 0.92 / long.max(1.)).min(1.);
            self.glyphs.push(Glyph { text, cut: Cut::Usual, x: area.0 as f64 / 2., y: area.1 as f64 - size * 0.9, size, scale, turn: 0., alpha: 0.9, glow: 0. });
        }
    }
}

pub struct Order<'a> {
    pub style: &'a str,
    pub lines: &'a [LyricLineDto],
    /// Position in the lyrics.
    pub at: u64,
    pub size: (i32, i32),
    /// Pixels of a DIP.
    pub unit: f32,
    /// Height of the letters in DIPs, 0 to fit the width.
    pub letters: f32,
    /// Per cent.
    pub scale: f32,
    pub sparks: bool,
}

/// Everything of one line at one moment. `gone` is 1 for the line being sung and falls to 0 after it.
fn play(scene: &mut Scene, faces: &mut dyn Measure, o: &Order, verse: &Verse, gone: f64) {
    let u = o.unit as f64;
    let (w, h) = (o.size.0 as f64 / u, o.size.1 as f64 / u);
    let at = o.at as f64;
    let usual = if o.letters > 0. { o.letters as f64 } else { (w * 0.045).clamp(36., 64.) * o.scale as f64 / 100. };
    let texts: Vec<Rc<str>> = verse.words.iter().map(|w| w.text.trim_end().into()).collect();
    // The spaces after words count for the distance.
    let wides = |faces: &mut dyn Measure, size: f64| -> Vec<f64> {
        verse.words.iter().zip(&texts).map(|(w, t)| faces.width(Cut::Heavy, t) * size + if w.text.ends_with(' ') { size * 0.28 } else { 0. }).collect()
    };
    let mut sparks = Vec::new();
    let from = scene.glyphs.len();
    match o.style {
        "steps" => {
            let mut size = usual * 0.8;
            if seen(&verse.words) > 40 {
                size *= 0.8;
            }
            let rows = steps(verse, h);
            let all = wides(faces, size);
            let made: Vec<(Vec<Shape>, f64, f64)> = rows
                .iter()
                .map(|row| {
                    let seed = verse.words[row.from].start / 1000.;
                    let wide = &all[row.from..row.to];
                    let list = (0..wide.len())
                        .map(|i| {
                            let r = |n| random(seed + i as f64 * 7.13, n) - 0.5;
                            Shape { x: r(1.) * 12., y: r(2.) * 12., turn: r(3.) * 6., scale: row.scale, drift: r(8.) * 20., margin: 0. }
                        })
                        .collect();
                    let mut list = apart(list, wide, size * 0.1, 1.2);
                    list.last_mut().unwrap().margin = 0.;
                    let long = wide.iter().sum::<f64>() + list.iter().map(|s| s.margin).sum::<f64>() + 16.;
                    (list, long, (size * (row.scale * SINGING - 1.) / 2.).max(0.))
                })
                .collect();
            let tall = size * 1.25 + 6.;
            let full: f64 = made.iter().map(|m| tall + m.2 * 2. + 10.).sum();
            let widest = made.iter().zip(&rows).map(|(m, r)| m.1 + r.x.abs() * 2. + 40.).fold(1., f64::max);
            // Small windows show the same picture smaller.
            let fit = (w / widest).min(h * 0.96 / full).min(1.);
            let grow = fit * (1. + 0.05 * (1. - gone));
            let mut y = -full / 2.;
            for (row, (list, long, pad)) in rows.iter().zip(&made) {
                let words = &verse.words[row.from..row.to];
                let last = words.last().unwrap();
                let since = (at - (words[0].start - LEAD)) / 1000.;
                let end = (at - last.end.max(last.start + 150.)) / 1000.;
                let side = if row.left { -40. } else { 40. };
                let e = spring(since);
                let (scale, alpha) = (0.85 + 0.15 * e, unit(since / 0.1) * gone);
                let (cx, cy) = (row.x + side * (1. - e), y + pad + tall / 2. + row.y);
                let place = |x: f64, y: f64| (w / 2. + (cx + x * scale) * grow, h / 2. + (cy + y * scale) * grow);
                let reach = ease(since / 0.4);
                if since > 0. {
                    let state = if end > 0. { 0.22 } else { 1. };
                    let corner = place(if row.left { -long / 2. - 16. } else { long / 2. + 16. }, tall / 2. + 8.);
                    let span = |v: f64| v * reach * scale * grow;
                    scene.guides.push(Guide { left: row.left, lit: end <= 0., alpha: state * reach * alpha, corner, reach: (span(long + 36.), span(32.)) });
                }
                let mut x = -long / 2. + 8.;
                for (i, word) in words.iter().enumerate() {
                    let (p, wide) = (pose(word, &list[i], at), all[row.from + i]);
                    let (gx, gy) = place(x + wide / 2. + p.x, p.y);
                    scene.glyphs.push(Glyph { text: texts[row.from + i].clone(), cut: Cut::Heavy, x: gx, y: gy, size, scale: p.scale * scale * grow, turn: p.turn, alpha: p.alpha * alpha, glow: p.glow });
                    sparks.push((gx, gy, wide * grow, size * 1.25 * grow, word.start, row.from + i + 1 == verse.words.len()));
                    x += wide + list[i].margin;
                }
                y += tall + pad * 2. + 10.;
            }
        }
        "tilt" => {
            let mut size = if o.letters > 0. { o.letters as f64 * 1.1 } else { (w * 0.06875).min(90.) * o.scale as f64 / 100. };
            let room = w * 0.85;
            let faces = std::cell::RefCell::new(faces);
            let long = |part: &Part, size: f64| {
                let text: String = verse.words[part.from..part.to].iter().map(|w| w.text.as_str()).collect();
                let text = text.trim();
                let gap = if part.lean { 0.15 } else { 0.08 };
                (faces.borrow_mut().width(if part.lean { Cut::Lean } else { Cut::Usual }, &text.into()) + text.chars().count() as f64 * gap) * size * if part.tail { 1.18 } else { 1. }
            };
            let widest = |list: &[Part], size: f64| list.iter().map(|p| long(p, size)).fold(1., f64::max);
            let list = parts(verse, |list| widest(list, size) <= room);
            size *= (room / widest(&list, size)).clamp(0.3, 1.);
            let tall = |p: &Part| size * if p.tail { 1.18 } else { 1. } * if p.lean { 1.25 } else { 1.35 };
            let full: f64 = list.iter().map(tall).sum::<f64>() + 14. * list.len().saturating_sub(1) as f64;
            let fit = (h * 0.96 / full.max(1.)).min(1.);
            let soft = |t: f64| 1. - (1. - unit(t)).powi(2);
            let mut y = -full / 2.;
            for part in &list {
                let lean = part.lean;
                let since = (at - (verse.words[part.from].start - TILT_LEAD)) / 1000.;
                let come = soft(since / if lean { 0.6 } else { 0.55 });
                let rise = (if lean { 24. } else { 20. }) * (1. - come);
                let scale = if lean { 0.92 + 0.08 * come } else { 1. };
                let each = size * if part.tail { 1.18 } else { 1. };
                let (gap, blank) = if lean { (0.15, 0.35) } else { (0.08, 0.25) };
                let cut = if lean { Cut::Lean } else { Cut::Usual };
                // Letters with their place, then the row is put in the middle.
                let mut letters = Vec::new();
                let mut x = 0.;
                for (n, word) in verse.words[part.from..part.to].iter().enumerate() {
                    let text = word.text.trim_end();
                    let one = (word.end - word.start) / text.chars().count().max(1) as f64;
                    for (i, c) in text.chars().enumerate() {
                        if c.is_whitespace() {
                            x += each * blank;
                            continue;
                        }
                        let text: Rc<str> = c.to_string().into();
                        let wide = faces.borrow_mut().width(cut, &text) * each;
                        letters.push((text, x + wide / 2., word.start + i as f64 * one, one, (i == 0).then_some(part.from + n)));
                        x += wide + each * gap;
                    }
                    if text.len() != word.text.len() {
                        x += each * blank;
                    }
                }
                let half = (x - each * gap) / 2.;
                let middle = y + tall(part) / 2. + rise - 12. * (1. - gone);
                for (k, (text, x, start, one, first)) in letters.into_iter().enumerate() {
                    let shown = soft((since - k as f64 * if lean { 0.05 } else { 0.04 }) / 0.5);
                    let shift = if lean { each / 6. * (2. - shown) * if k % 2 == 0 { -1. } else { 1. } } else { 0. };
                    let big = 1. + swell((at - start) / 1000., one / 1000.) * if lean { 0.18 } else { 0.15 };
                    let (gx, gy) = (w / 2. + (x - half) * scale * fit, h / 2. + (middle + shift * scale) * fit);
                    if let Some(n) = first {
                        sparks.push((gx, gy, each * fit, each * fit, verse.words[n].start, n + 1 == verse.words.len()));
                    }
                    scene.glyphs.push(Glyph { text, cut, x: gx, y: gy, size: each, scale: big * scale * fit, turn: 0., alpha: shown * come * gone, glow: 0. });
                }
                y += tall(part) + 14.;
            }
        }
        _ => {
            // Rows as wide as four fifths of the page. Rather smaller than out of the picture.
            let mut size = usual;
            let (all, list, rows) = loop {
                let all = wides(faces, size);
                let list = shapes(verse.start, &all, size);
                let mut rows: Vec<(usize, usize, f64)> = Vec::new();
                for (i, wide) in all.iter().enumerate() {
                    let wide = wide + list[i].margin;
                    match rows.last_mut() {
                        Some(row) if row.2 + wide <= w * 0.8 => (row.1, row.2) = (i + 1, row.2 + wide),
                        _ => rows.push((i, i + 1, wide)),
                    }
                }
                if size < 14. || rows.len() as f64 * size * 1.25 + size * 0.8 <= h {
                    break (all, list, rows);
                }
                size *= 0.9;
            };
            let place = (verse.start.abs() as i64 % 3) as f64 / 2.;
            let lift = [-0.14, 0., 0.12][((verse.start * 2.).abs() as i64 % 3) as usize];
            let tall = size * 1.25;
            let spare = (h - rows.len() as f64 * tall).max(0.) / 2.;
            let lift = (lift * h).clamp(-spare, spare);
            for (n, (first, last, long)) in rows.iter().enumerate() {
                let mut x = w * 0.1 + (w * 0.8 - long).max(0.) * place;
                let y = h / 2. + lift + (n as f64 - (rows.len() - 1) as f64 / 2.) * tall;
                for i in *first..*last {
                    let p = pose(&verse.words[i], &list[i], at);
                    let (gx, gy) = (x + all[i] / 2. + p.x, y + p.y);
                    scene.glyphs.push(Glyph { text: texts[i].clone(), cut: Cut::Heavy, x: gx, y: gy, size, scale: p.scale, turn: p.turn, alpha: p.alpha * gone, glow: p.glow });
                    sparks.push((gx, gy, all[i], tall, verse.words[i].start, i + 1 == verse.words.len()));
                    x += all[i] + list[i].margin;
                }
            }
        }
    }
    // In pixels from here on.
    for g in &mut scene.glyphs[from..] {
        (g.x, g.y, g.size) = (g.x * u, g.y * u, g.size * u);
    }
    if !o.sparks {
        return;
    }
    for (x, y, wide, tall, start, last) in sparks {
        let since = (at - start) / 1000.;
        if !(0. ..SPARK).contains(&since) {
            continue;
        }
        let count = if last { 16 } else { 9 };
        let far = wide.max(tall) * 0.75 * if last { 1.6 } else { 1. };
        let t = since / SPARK;
        let out = 1. - (1. - t).powi(3);
        for n in 0..count {
            let n = n as f64;
            let (dy, dx) = (std::f64::consts::TAU * (n + random(start, n) * 0.7) / count as f64).sin_cos();
            let edge = wide * 0.35 * dx.abs() + tall * 0.35 * dy.abs();
            let head = edge + far * (0.55 + 0.45 * random(start, n + 50.)) * out;
            let tail = edge.max(head - far * 0.3 * (1. - t));
            let to = |d: f64| ((x + dx * d) * u, (y + dy * d) * u);
            scene.rays.push(Ray { from: to(tail), to: to(head), width: (0.8 + 1.6 * (1. - t)) * u, alpha: 0.9 * (1. - t).powi(2) });
        }
    }
}

/// Milliseconds until something looks different.
fn rest(verses: &[Verse], at: f64, lead: f64) -> u32 {
    let mut next = 250f64;
    let mut drifting = false;
    for word in verses.iter().flat_map(|v| &v.words) {
        let start = word.start - lead;
        let end = word.end.max(word.start + 150.);
        if at >= start && at < (start + 700.).max(end + 900.) {
            return 0;
        }
        if at >= end && at < end + 5000. {
            drifting = true;
        } else if at < start {
            next = next.min(start - at);
        }
    }
    (if drifting { next.min(100.) } else { next }).max(1.) as u32
}

pub fn set_up(faces: &mut dyn Measure, o: &Order) -> Scene {
    let mut scene = Scene { middle: (o.size.0 as f64 / 2., o.size.1 as f64 / 2.), wait: 250, ..Default::default() };
    if o.lines.is_empty() || o.size.0 < 40 || o.size.1 < 20 {
        return scene;
    }
    let at = o.at as f64;
    let passed = o.lines.partition_point(|l| l.time_ms <= o.at);
    let around: Vec<Verse> = (passed.saturating_sub(2)..(passed + 1).min(o.lines.len())).map(|i| verse(o.lines, i)).collect();
    let breath = 1. + 0.12 * (at / 420.).sin();
    let dots = |from: f64, to: f64| {
        let part = unit((at - from) / (to - from).max(100.));
        Some(([0., 1., 2.].map(|i| 0.2 + 0.7 * unit(part * 3. - i)), breath))
    };
    scene.wait = rest(&around, at, if o.style == "tilt" { TILT_LEAD } else { LEAD });
    let Some(current) = passed.checked_sub(1) else {
        scene.dots = dots(0., around[0].start);
        scene.wait = scene.wait.min(50);
        return scene;
    };
    let now = around.len() - 1 - (passed < o.lines.len()) as usize;
    if now > 0 {
        let gone = (at - around[now].start) / 400.;
        if gone < 1. {
            play(&mut scene, faces, o, &around[now - 1], 1. - ease(gone));
            scene.wait = 0;
        }
    }
    let end = around[now].end;
    match around.get(now + 1) {
        Some(next) if at > end + 1000. && next.start - end > 4000. => {
            scene.dots = dots(end, next.start);
            scene.wait = scene.wait.min(50);
        }
        _ => play(&mut scene, faces, o, &around[now], 1.),
    }
    debug_assert!(o.lines[current].time_ms <= o.at);
    scene
}

/// Two passes of a moving average in both directions, which look like a soft shadow.
pub fn blur(from: &[u8], w: usize, h: usize, reach: usize) -> Vec<u8> {
    let mut a = from.to_vec();
    let mut b = vec![0u8; a.len()];
    let span = (reach * 2 + 1) as u32;
    for _ in 0..2 {
        for (from, to, count, length, step, next) in [(0, 1, h, w, 1, w), (1, 0, w, h, w, 1)] {
            let (src, dst): (&[u8], &mut [u8]) = if (from, to) == (0, 1) { (&a, &mut b) } else { (&b, &mut a) };
            for line in 0..count {
                let at = |i: usize| line * next + i * step;
                let mut sum: u32 = (0..reach.min(length)).map(|i| src[at(i)] as u32).sum();
                for i in 0..length {
                    if i + reach < length {
                        sum += src[at(i + reach)] as u32;
                    }
                    dst[at(i)] = (sum / span) as u8;
                    if i >= reach {
                        sum -= src[at(i - reach)] as u32;
                    }
                }
            }
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LyricWordDto;

    /// Letters as wide as in most fonts.
    struct Plain;
    impl Measure for Plain {
        fn width(&mut self, _: Cut, text: &Rc<str>) -> f64 {
            text.chars().map(|c| if ideograph(c) || !c.is_ascii() { 1. } else { 0.5 }).sum()
        }
    }

    fn line(time_ms: u64, text: &str) -> LyricLineDto {
        LyricLineDto { words: vec![], time_ms, text: text.into(), translation: None, roman: None }
    }
    fn order<'a>(style: &'a str, lines: &'a [LyricLineDto], at: u64) -> Order<'a> {
        Order { style, lines, at, size: (900, 500), unit: 1., letters: 0., scale: 100., sparks: true }
    }

    #[test]
    fn splits_a_line_into_words() {
        assert_eq!(split("我说 hello world，好"), ["我", "说", "hello ", "world，", "好"]);
        let lines = [line(1000, "晴天 rain"), line(3000, "x")];
        let v = verse(&lines, 0);
        assert_eq!(v.words.iter().map(|w| w.text.as_str()).collect::<String>(), "晴天rain");
        assert_eq!((v.words[0].start, v.end), (1000., 2700.));
        let mut timed = line(500, "over the hill");
        timed.words = vec![LyricWordDto { start: 0, duration: 200, from: 0, to: 4 }, LyricWordDto { start: 300, duration: 100, from: 5, to: 8 }, LyricWordDto { start: 400, duration: 300, from: 9, to: 13 }];
        let v = verse(&[timed], 0);
        assert_eq!(v.words[0], Word { text: "over ".into(), start: 500., end: 700. });
        assert_eq!(v.end, 1200.);
    }

    #[test]
    fn every_word_stands_in_one_row() {
        for (time, text) in [(12_340, "故事的小黄花 从出生那年就飘着"), (99_001, "童年的荡秋千，随记忆一直晃到现在"), (5, "Take me to your heart, take me to your soul"), (77, "啊")] {
            let v = verse(&[line(time, text)], 0);
            let covered = |ranges: Vec<(usize, usize)>| {
                assert_eq!(ranges.first().unwrap().0, 0, "{text}");
                assert!(ranges.windows(2).all(|p| p[0].1 == p[1].0) && ranges.iter().all(|r| r.0 < r.1), "{ranges:?}");
                assert_eq!(ranges.last().unwrap().1, v.words.len());
            };
            covered(units(&v.words));
            covered(steps(&v, 500.).iter().map(|r| (r.from, r.to)).collect());
            for wide in [true, false] {
                let list = parts(&v, |_| wide);
                assert!(list.len() <= 4 && list.iter().filter(|p| p.lean).count() <= 1);
                covered(list.iter().map(|r| (r.from, r.to)).collect());
            }
        }
    }

    #[test]
    fn stays_inside_and_repeats_itself() {
        let lines = [line(2000, "故事的小黄花"), line(5000, "从出生那年就飘着 童年的荡秋千 随记忆一直晃到现在"), line(30_000, "end")];
        let mut faces = Plain;
        for (style, _) in STYLES {
            let mut before = Vec::new();
            for at in [0, 1999, 2400, 5100, 6000, 9000, 25_000, 31_000] {
                let o = order(style, &lines, at);
                let s = set_up(&mut faces, &o);
                assert_eq!(s.dots.is_some(), matches!(at, 0 | 1999 | 25_000), "{style} {at}");
                // At rest every word is within the picture.
                if at == 9000 {
                    for g in &s.glyphs {
                        assert!(g.x > 0. && g.x < 900. && g.y > 0. && g.y < 500., "{style} {} {} {}", g.text, g.x, g.y);
                    }
                    before = s.glyphs.iter().map(|g| (g.x, g.y)).collect();
                    assert_eq!(before.len() >= 4, true);
                    let again: Vec<_> = set_up(&mut faces, &o).glyphs.iter().map(|g| (g.x, g.y)).collect();
                    assert_eq!(before, again);
                }
            }
            assert!(!before.is_empty());
        }
        assert_eq!(set_up(&mut faces, &order("flow", &lines, 5050)).wait, 0);
        assert!(set_up(&mut faces, &order("flow", &lines, 25_000)).wait > 20);
    }
}
