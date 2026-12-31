//! Singing along: the words with what comes next, and below them a band that runs towards a line.
//! Every bar on it is a word, as long as it is sung and as high as its note. The same figures as
//! `sing.js` of the web page; lengths are in DIPs. This says what stands where, the shells draw.
use crate::{memo::Shared, scene::{unit, Cut, Measure}, LyricLineDto, SingLineDto};
use std::{rc::Rc, sync::Arc, time::Instant};

/// Milliseconds on the band before and after the line, and the pause that is counted down.
const BEFORE: f64 = 2000.;
const AFTER: f64 = 5600.;
const PAUSE: f64 = 1800.;
#[cfg(test)]
const WHITE: [u8; 3] = [255; 3];

/// How high the picture is above the desktop, for letters of this size.
pub fn height(letters: f64) -> f64 {
    (letters * 9.).clamp(240., 640.).round()
}

pub trait Pen: Measure {
    /// Something soft behind a text, for a background nobody knows.
    fn shade(&mut self, _cut: Cut, _size: f64, _x: f64, _y: f64, _text: &Rc<str>, _alpha: f64) {}
    /// From `x` to the right, around the height `y`.
    fn text(&mut self, cut: Cut, size: f64, x: f64, y: f64, text: &Rc<str>, color: [u8; 3], alpha: f64);
    /// Draws only inside: left, top, width, height.
    fn within(&mut self, area: [f64; 4], draw: impl FnOnce(&mut Self)) where Self: Sized;
    /// With round corners. The bars glide, so nothing here is rounded to pixels.
    fn bar(&mut self, area: [f64; 4], round: f64, color: [u8; 3], alpha: f64);
    fn dot(&mut self, x: f64, y: f64, radius: f64, color: [u8; 3], alpha: f64);
}
struct Word {
    at: f64,
    len: f64,
    text: Rc<str>,
    /// Without the space behind it.
    bare: Rc<str>,
}
struct Line {
    at: f64,
    end: f64,
    text: Rc<str>,
    words: Vec<Word>,
    /// When, how long and how high.
    notes: Vec<(f64, f64, f64)>,
}
/// A song on its way through the picture.
#[derive(Default)]
pub struct Board {
    sheet: Shared<SingLineDto>,
    lines: Vec<Line>,
    low: f64,
    high: f64,
    /// The line in the middle, on its way to the next one.
    shown: f64,
    drawn: Option<Instant>,
}
pub struct Order<'a> {
    pub size: (f64, f64),
    /// Place in the lyrics, in milliseconds.
    pub at: f64,
    /// Puts everything where it belongs at once.
    pub still: bool,
    /// Height of the letters of the line that is sung; 0 for what fits.
    pub letters: f64,
    pub scale: f64,
    pub ink: [u8; 3],
    /// What is written and marked in the band of notes.
    pub mark: [u8; 3],
    pub accent: [u8; 3],
    pub level: f64,
    /// How dark the band is.
    pub ground: f64,
    /// What somebody sang: when and how high.
    pub voice: &'a [(f64, f64)],
    pub note: &'a str,
    /// Stands there while there are no lyrics.
    pub title: &'a str,
    pub say: &'a dyn Fn(&str) -> String,
    /// What the user chose for the words below the notes and for the room of the notes, 1 for what fits.
    pub words: f64,
    pub tall: f64,
}

/// Room above the notes for the seconds until a line begins, and between them and the words.
const HEAD: f64 = 22.;
const REST: f64 = 6.;
/// Letters of the words below the notes, their room, and that of the notes.
fn below(o: &Order) -> (f64, f64, f64) {
    let ((w, h), base) = (o.size, if o.letters > 0. { (o.letters * 0.5).clamp(17., 40.) } else { 0. });
    let size = ((w * 0.02).clamp(17., 22.).max(base) * o.words).min(h * 0.16);
    let foot = size * 1.7;
    (size, foot, ((h * 0.2).clamp(50., 112.) * o.tall).min(h * 0.6 - HEAD - REST - foot).max(24.))
}
/// The size at which most words of a line fit in front of the next, from the room each has and its width at size 1.
fn fitting(all: &[(f64, f64)], size: f64) -> f64 {
    let mut fits: Vec<f64> = all.iter().map(|(room, wide)| (room - 4.) / wide.max(0.01)).collect();
    fits.sort_by(f64::total_cmp);
    fits.get(fits.len() / 5).map_or(size, |v| v.clamp(size * 0.62, size))
}

/// The range of the notes. A few wrong ones far away would press the others together.
fn range(mut all: Vec<f64>) -> (f64, f64) {
    all.sort_by(f64::total_cmp);
    let at = |part: f64| all.get(((all.len() as f64 * part) as usize).min(all.len().saturating_sub(1))).copied().unwrap_or(60.);
    let (low, high) = (at(0.02), at(0.98));
    let middle = (low + high) / 2.;
    (low.min(middle - 6.) - 1.5, high.max(middle + 6.) + 1.5)
}
fn clock(ms: f64) -> String {
    let s = (ms / 1000.) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Board {
    /// What does not change while a song plays.
    pub fn open(&mut self, sheet: &Shared<SingLineDto>, lyrics: &[LyricLineDto]) {
        if Arc::ptr_eq(&self.sheet, sheet) {
            return;
        }
        self.sheet = sheet.clone();
        let of = |l: &SingLineDto| {
            let text = &lyrics.get(l.line)?.text;
            let words = l.words.iter().filter_map(|w| {
                let part = text.get(w.from..w.to)?;
                Some(Word { at: w.at as f64, len: (w.len as f64).max(1.), text: part.into(), bare: part.trim().into() })
            });
            let notes = l.notes.iter().map(|n| (n.at as f64, (n.len as f64).max(1.), n.pitch as f64)).collect();
            Some(Line { at: l.at as f64, end: l.end as f64, text: text.trim_end().into(), words: words.collect(), notes })
        };
        self.lines = sheet.iter().filter_map(of).collect();
        (self.low, self.high) = range(self.lines.iter().flat_map(|l| &l.notes).map(|n| n.2).collect());
        self.drawn = None;
    }
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    /// The note that is to be sung now.
    pub fn wanted(&self, at: f64) -> Option<f64> {
        self.lines.iter().filter(|l| at >= l.at - 200. && at <= l.end + 200.).flat_map(|l| &l.notes).find(|n| at >= n.0 && at < n.0 + n.1).map(|n| n.2)
    }
    /// The line that is sung, or the next one as soon as one is over.
    fn turn(&self, at: f64) -> usize {
        self.lines.windows(2).take_while(|l| at > (l[0].end + 400.).min(l[1].at)).count()
    }

    pub fn draw<P: Pen>(&mut self, pen: &mut P, o: &Order) {
        let ((w, h), at) = (o.size, o.at);
        if w < 40. || h < 60. {
            return;
        }
        if self.lines.is_empty() {
            let title: Rc<str> = o.title.into();
            let wide = pen.width(Cut::Heavy, &title).max(1.);
            let size = (o.letters * o.scale).min(w * 0.88 / wide);
            let (x, y) = ((w - wide * size) / 2., h / 2.);
            pen.shade(Cut::Heavy, size, x, y, &title, o.level);
            return pen.text(Cut::Heavy, size, x, y, &title, o.accent, o.level);
        }
        let now = self.turn(at);
        let step = self.drawn.replace(Instant::now()).map(|t| t.elapsed().as_secs_f64());
        let far = now as f64 - self.shown;
        self.shown = match step {
            Some(step) if !o.still && far.abs() <= 2. && far.abs() > 0.004 => self.shown + far * (1. - (-step.min(0.1) * 9.).exp()),
            _ => now as f64,
        };
        let (_, foot, field) = below(o);
        let band = HEAD + field + REST + foot;
        self.words(pen, o, now, h - band - 14.);
        self.band(pen, o, h - band, band);
    }
    fn words<P: Pen>(&self, pen: &mut P, o: &Order, now: usize, hall: f64) {
        let (w, at) = (o.size.0, o.at);
        let fits = if o.letters > 0. { o.letters.min(hall * 0.3) } else { (w * 0.043).clamp(30., 58.).min(hall * 0.24) };
        let big = fits * o.scale;
        let gap = (big * 1.75).min(hall * 0.27);
        let middle = hall * 0.42;
        // Above the desktop there is no dark page behind the lines that wait.
        let least = if o.letters > 0. { 0.68 } else { 0.42 };
        for i in now.saturating_sub(2)..(now + 5).min(self.lines.len()) {
            let line = &self.lines[i];
            let far = i as f64 - self.shown;
            let near = 1. - unit(far.abs());
            let y = middle + if far > 0. { gap * 0.35 * unit(far) } else { 0. } + far * gap * 0.86;
            if y < big * 0.3 || y > hall {
                continue;
            }
            let cut = if near > 0.5 { Cut::Heavy } else { Cut::Usual };
            let each = pen.width(cut, &line.text).max(1.);
            let size = (big * (0.56 + 0.44 * near)).min(w * 0.88 / each);
            let long = each * size;
            let x = (w - long) / 2.;
            let edge = unit((hall - y) / (gap * 0.5)) * unit((y - big * 0.2) / (gap * 0.5)) * o.level;
            let old = if i < now { 0.6 } else { 1. };
            let weak = (least + (1. - least) * near) * edge * old;
            pen.shade(cut, size, x, y, &line.text, weak);
            pen.text(cut, size, x, y, &line.text, o.ink, weak);
            if at > line.at && !(at >= line.end && near < 0.3) {
                // Sung so far. The widths of the words are those of the text only together.
                let all: Vec<f64> = line.words.iter().map(|q| pen.width(cut, &q.text) * size).collect();
                let fit = long / all.iter().sum::<f64>().max(1.);
                let done: f64 = line.words.iter().zip(&all).map(|(q, wide)| wide * unit((at - q.at) / q.len)).sum::<f64>() * fit.min(1.05);
                pen.within([0., y - size, x + done, size * 2.], |pen| pen.text(cut, size, x, y, &line.text, o.accent, edge * old));
            }
            // When the next lines start.
            if i > now || at < line.at - 3000. {
                let (size, text) = ((size * 0.3).max(11.), Rc::from(clock(line.at)));
                let wide = pen.width(Cut::Usual, &text) * size;
                if x > wide + 24. {
                    pen.shade(Cut::Usual, size, x - 14. - wide, y, &text, 0.45 * edge);
                    pen.text(Cut::Usual, size, x - 14. - wide, y, &text, o.ink, 0.45 * edge);
                }
            }
            // Counting down before the voice comes in.
            let left = line.at - at;
            let before = if i > 0 { self.lines[i - 1].end } else { 0. };
            if i == now && left > 0. && line.at - before > PAUSE {
                let r = (big * 0.13).clamp(4.5, 8.);
                let top = y - size * 0.5 - r * 3.4;
                for k in 0..3 {
                    let on = unit((left - k as f64 * 1000.) / 250.);
                    let (color, alpha) = if on > 0. { (o.accent, 0.25 + 0.75 * on) } else { (o.ink, 0.25) };
                    pen.dot(x + r + k as f64 * r * 3.4, top, r * (0.75 + 0.25 * on), color, alpha * o.level);
                }
                let seconds = (left / 1000.).ceil();
                let text = if left > 3000. { (o.say)(&format!("{seconds} 秒后开始唱")) } else { seconds.to_string() };
                let (size, text) = ((big * 0.34).max(13.), text.into());
                pen.shade(Cut::Heavy, size, x + r * 10.6, top, &text, o.level);
                pen.text(Cut::Heavy, size, x + r * 10.6, top, &text, o.ink, 0.9 * o.level);
            }
        }
    }
    fn band<P: Pen>(&self, pen: &mut P, o: &Order, top: f64, band: f64) {
        let ((w, h), at) = (o.size, o.at);
        let ((letters, foot, field), head) = (below(o), HEAD);
        let floor = h - foot - REST;
        let scale = w / (BEFORE + AFTER);
        let start = w * 0.27;
        let place = |t: f64| start + (t - at) * scale;
        let thick = (field / (self.high - self.low) * 0.95).clamp(4., 13.);
        let height = |pitch: f64| floor - unit((pitch - self.low) / (self.high - self.low)) * (field - thick) - thick;
        let level = o.level;
        pen.bar([0., top, w, band], 14., [0; 3], o.ground * level);
        for i in 0..5 {
            pen.bar([0., (top + head + field * i as f64 / 4.).round(), w, 1.], 0., o.mark, 0.07 * level);
        }
        let mut free = f64::MIN;
        let noted = if o.note.is_empty() { f64::MAX } else { w - 12. - pen.width(Cut::Usual, &o.note.into()) * 12. };
        for line in &self.lines {
            if place(line.end) < -60. {
                continue;
            }
            let x = place(line.at);
            if x > w + 60. {
                break;
            }
            // The place where a line begins, with the time until then.
            if x >= 0. {
                pen.bar([x - 0.5, top + 6., 1., floor - top - 2.], 0., o.mark, if line.at > at { 0.5 } else { 0.16 } * level);
            }
            // Not where the note stands, in the same row at the right.
            if line.at > at && x < noted - 56. {
                let text = (o.say)(&format!("{:.1} 秒", (line.at - at) / 1000.));
                // Outlines of numbers that change all the time are not worth keeping.
                let mut left = x + 6.;
                for part in text.chars() {
                    let part: Rc<str> = part.to_string().into();
                    pen.text(Cut::Heavy, 12., left, top + 13., &part, o.mark, 0.92 * level);
                    left += pen.width(Cut::Heavy, &part) * 12.;
                }
            }
            let flat = (self.low + self.high) / 2.;
            // As long as the notes are not known, thin lines only show how long the words are.
            let (bold, seen) = if line.notes.is_empty() { (2., 0.55) } else { (thick, 1.) };
            let blank: Vec<_> = if line.notes.is_empty() { line.words.iter().map(|q| (q.at, q.len, flat)).collect() } else { vec![] };
            for (from, len, pitch) in line.notes.iter().chain(&blank).copied() {
                let (x, y, wide) = (place(from), height(pitch) + (thick - bold) / 2., (len * scale - 2.).max(bold));
                if x > w || x + wide < 0. {
                    continue;
                }
                let part = unit((at - from) / len);
                let (color, alpha) = if part >= 1. { (o.accent, 0.34) } else { (o.mark, 0.62) };
                pen.bar([x, y, wide, bold], bold / 2., color, alpha * seen * level);
                if part > 0. && part < 1. {
                    pen.within([x, y, start - x, bold], |pen| pen.bar([x, y, wide, bold], bold / 2., o.accent, seen * level));
                }
            }
            let wide: Vec<f64> = line.words.iter().map(|q| pen.width(Cut::Usual, &q.bare)).collect();
            let rooms: Vec<_> = line.words.iter().zip(&wide).enumerate().filter(|(_, p)| *p.1 > 0.)
                .map(|(i, (q, wide))| (line.words.get(i + 1).map_or(q.len, |n| (n.at - q.at).max(q.len)) * scale, *wide)).collect();
            let size = fitting(&rooms, letters);
            for (q, wide) in line.words.iter().zip(&wide) {
                // A word that has no room moves on a little; none is left out.
                let x = place(q.at).max(free);
                if x + wide * size < 0. || x > w || q.bare.is_empty() {
                    if !q.bare.is_empty() {
                        free = x + wide * size + 3.;
                    }
                    continue;
                }
                let sung = at >= q.at && at < q.at + q.len;
                let (color, alpha) = if sung { (o.accent, 1.) } else { (o.mark, if at >= q.at { 0.35 } else { 0.72 }) };
                pen.text(if sung { Cut::Heavy } else { Cut::Usual }, size, x, h - foot / 2. - 1., &q.bare, color, alpha * level);
                free = x + wide * size + 3.;
            }
        }
        // What the singer sang.
        for v in o.voice {
            let x = place(v.0);
            if x > -5. {
                pen.dot(x, height(v.1) + thick / 2., 2.4, [0x7c, 0xf5, 0xb4], 0.95 * level);
            }
        }
        pen.bar([start - 1., top, 2., floor - top + 4.], 0., o.accent, level);
        if let Some(v) = o.voice.last().filter(|v| at - v.0 < 200.) {
            pen.dot(start, height(v.1) + thick / 2., 6., o.mark, level);
        }
        if !o.note.is_empty() {
            let text: Rc<str> = o.note.into();
            pen.text(Cut::Usual, 12., noted, top + 13., &text, o.mark, 0.8 * level);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_wrong_notes_out_of_the_range() {
        let mut all = vec![60., 62., 64., 67., 72.].repeat(30);
        assert_eq!(range(all.clone()), (58.5, 73.5));
        all.push(20.);
        assert_eq!(range(all), (58.5, 73.5));
        assert_eq!(range(vec![]), (52.5, 67.5));
    }
    #[test]
    fn the_words_have_more_room_than_before() {
        let order = |size, letters, words, tall| Order { size, at: 0., still: true, letters, scale: 1., ink: WHITE, mark: WHITE, accent: WHITE, level: 1., ground: 0.2, voice: &[], note: "", title: "", say: &|t| t.into(), words, tall };
        let (size, foot, field) = below(&order((1069., 700.), 0., 1., 1.));
        assert!(size > 21. && HEAD + field + REST + foot < 185., "{size} {foot} {field}");
        for (size, letters) in [((380., 420.), 0.), ((900., 288.), 32.), ((2400., 640.), 96.)] {
            for (words, tall) in [(0.6, 0.4), (1., 1.), (2.5, 2.)] {
                let (letters, foot, field) = below(&order(size, letters, words, tall));
                assert!(letters >= 10. && field >= 24. && HEAD + field + REST + foot <= size.1 * 0.62, "{size:?} {words} {tall}: {letters} {foot} {field}");
            }
        }
        assert_eq!(fitting(&[(100., 1.); 5], 22.), 22.);
        assert_eq!(fitting(&[(20., 1.); 5], 22.), 16.);
        assert_eq!(fitting(&[(1., 1.); 5], 20.), 12.4);
        assert_eq!(fitting(&[], 20.), 20.);
    }
    #[test]
    fn turns_to_the_next_line_when_one_is_over() {
        let line = |at, end| Line { at, end, text: "".into(), words: vec![], notes: vec![] };
        let st = Board { lines: vec![line(1000., 2000.), line(2100., 3000.), line(9000., 9500.)], ..Default::default() };
        assert_eq!([0., 2050., 2101., 3300., 3401., 20_000.].map(|at| st.turn(at)), [0, 0, 1, 1, 2, 2]);
    }
}
