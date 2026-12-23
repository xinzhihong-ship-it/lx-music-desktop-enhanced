//! Singing along: the words with what comes next, and below them a band that runs towards a line.
//! Every bar on it is a word, as long as it is sung and as high as its note. The same figures as
//! `sing.js` of the web page; lengths are in DIPs.
use super::*;
use kit::{Pane, CAPTION, CENTER, LEFT, RIGHT};
use lx_contract::{memo::Shared, SingLineDto, SoundAction};
use scene::{tone, unit, Cut, Faces, Measure, EM};
use lx_runtime::voice::Voice;
use std::{rc::Rc, time::Instant};

pub(super) const ID: &str = "lyrics.sing";
/// Milliseconds on the band before and after the line, and the pause that is counted down.
const BEFORE: f64 = 2000.;
const AFTER: f64 = 5600.;
const PAUSE: f64 = 1800.;

pub(super) fn on(snap: &KernelSnapshot) -> bool {
    snap.options.lyric_view == "sing" && snap.sing.enabled
}
/// The lines are there too.
pub(super) fn ready(snap: &KernelSnapshot) -> bool {
    on(snap) && !snap.sing.lines.is_empty()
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
#[derive(Default)]
pub(super) struct Singing {
    sheet: Shared<SingLineDto>,
    lines: Vec<Line>,
    low: f64,
    high: f64,
    /// The line in the middle, on its way to the next one.
    shown: f64,
    drawn: Option<Instant>,
    mic: Mic,
}
/// What the user sings, while the microphone is on.
#[derive(Default)]
struct Mic {
    voice: Option<Voice>,
    song: String,
    trace: Vec<(f64, f64)>,
    count: u32,
    hits: u32,
}

/// The range of the notes. A few wrong ones far away would press the others together.
fn range(mut all: Vec<f64>) -> (f64, f64) {
    all.sort_by(f64::total_cmp);
    let at = |part: f64| all.get(((all.len() as f64 * part) as usize).min(all.len().saturating_sub(1))).copied().unwrap_or(60.);
    let (low, high) = (at(0.02), at(0.98));
    let middle = (low + high) / 2.;
    (low.min(middle - 6.) - 1.5, high.max(middle + 6.) + 1.5)
}

impl Singing {
    /// What does not change while a song plays.
    fn open(&mut self, snap: &KernelSnapshot) {
        self.sheet = snap.sing.lines.clone();
        self.lines = self
            .sheet
            .iter()
            .filter_map(|l| {
                let text = &snap.lyrics_lines.get(l.line)?.text;
                let words = l.words.iter().filter_map(|w| {
                    let part = text.get(w.from..w.to)?;
                    Some(Word { at: w.at as f64, len: (w.len as f64).max(1.), text: part.into(), bare: part.trim().into() })
                });
                let notes = l.notes.iter().map(|n| (n.at as f64, (n.len as f64).max(1.), n.pitch as f64)).collect();
                Some(Line { at: l.at as f64, end: l.end as f64, text: text.trim_end().into(), words: words.collect(), notes })
            })
            .collect();
        (self.low, self.high) = range(self.lines.iter().flat_map(|l| &l.notes).map(|n| n.2).collect());
        self.drawn = None;
    }
    /// Notes since the last picture, in the octave of the song: everybody may sing in the one that suits them.
    fn hear(&mut self, snap: &KernelSnapshot, at: f64) {
        let Some(voice) = &self.mic.voice else { return };
        let new = voice.take();
        let id = snap.playback.current_track.as_ref().map_or("", |t| &t.id);
        let mic = &mut self.mic;
        if mic.song != id || mic.trace.last().is_some_and(|v| at < v.0 - 300.) {
            mic.trace.clear();
            if mic.song != id {
                (mic.song, mic.count, mic.hits) = (id.into(), 0, 0);
            }
        }
        mic.trace.retain(|v| v.0 > at - 8000.);
        if !snap.playback.playing || snap.playback.loading {
            return;
        }
        for (when, pitch) in new {
            let at = at - when.elapsed().as_secs_f64() * 1000.;
            let pitch = pitch as f64 - snap.song_key.shift as f64;
            let wanted = self.lines.iter().filter(|l| at >= l.at - 200. && at <= l.end + 200.).flat_map(|l| &l.notes).find(|n| at >= n.0 && at < n.0 + n.1).map(|n| n.2);
            let near = wanted.or(mic.trace.last().map(|v| v.1)).unwrap_or(pitch);
            let heard = near + (pitch - near + 6.).rem_euclid(12.) - 6.;
            if let Some(wanted) = wanted {
                mic.count += 1;
                mic.hits += ((heard - wanted).abs() <= 1.) as u32;
            }
            mic.trace.push((at, heard));
        }
    }
    /// The microphone is only open while the page for singing is.
    pub fn leave(&mut self) {
        self.mic = Mic::default();
    }
    /// The line that is sung, or the next one as soon as one is over.
    fn turn(&self, at: f64) -> usize {
        self.lines.windows(2).take_while(|l| at > (l[0].end + 400.).min(l[1].at)).count()
    }
}

struct Pen<'a> {
    g: *mut GpGraphics,
    faces: &'a mut Faces,
}
impl Pen<'_> {
    fn wide(&mut self, cut: Cut, size: f64, text: &Rc<str>) -> f64 {
        self.faces.width(cut, text) * size
    }
    /// From `x` to the right, around the height `y`.
    unsafe fn text(&mut self, cut: Cut, size: f64, x: f64, y: f64, text: &Rc<str>, color: u32) {
        if color >> 24 == 0 || text.is_empty() {
            return;
        }
        let Some((path, middle)) = self.faces.outline(cut, text) else { return };
        let (mut state, mut brush) = (0, null_mut());
        GdipSaveGraphics(self.g, &mut state);
        let zoom = (size / EM as f64) as f32;
        GdipTranslateWorldTransform(self.g, x as f32, y as f32, MatrixOrderPrepend);
        GdipScaleWorldTransform(self.g, zoom, zoom, MatrixOrderPrepend);
        GdipTranslateWorldTransform(self.g, 0., -middle, MatrixOrderPrepend);
        if GdipCreateSolidFill(color, &mut brush) == 0 {
            GdipFillPath(self.g, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
        }
        GdipRestoreGraphics(self.g, state);
    }
    unsafe fn within(&mut self, x: f64, y: f64, w: f64, h: f64, draw: impl FnOnce(&mut Self)) {
        let mut state = 0;
        GdipSaveGraphics(self.g, &mut state);
        GdipSetClipRect(self.g, x as f32, y as f32, w.max(0.) as f32, h as f32, CombineModeIntersect);
        draw(self);
        GdipRestoreGraphics(self.g, state);
    }
    unsafe fn block(&self, x: f64, y: f64, w: f64, h: f64, color: u32) {
        let mut brush = null_mut();
        if GdipCreateSolidFill(color, &mut brush) == 0 {
            GdipFillRectangle(self.g, brush.cast(), x as f32, y as f32, w as f32, h as f32);
            GdipDeleteBrush(brush.cast());
        }
    }
    /// With round corners. The bars glide, so nothing here is rounded to pixels.
    unsafe fn bar(&self, x: f64, y: f64, w: f64, h: f64, round: f64, color: u32) {
        let (x, y, w, h, d) = (x as f32, y as f32, w as f32, h as f32, (round * 2.).min(w).min(h) as f32);
        let (mut path, mut brush) = (null_mut(), null_mut());
        if GdipCreatePath(FillModeAlternate, &mut path) != 0 {
            return;
        }
        for (x, y, from) in [(x, y, 180.), (x + w - d, y, 270.), (x + w - d, y + h - d, 0.), (x, y + h - d, 90.)] {
            GdipAddPathArc(path, x, y, d, d, from, 90.);
        }
        GdipClosePathFigure(path);
        if GdipCreateSolidFill(color, &mut brush) == 0 {
            GdipFillPath(self.g, brush.cast(), path);
            GdipDeleteBrush(brush.cast());
        }
        GdipDeletePath(path);
    }
}

fn clock(ms: f64) -> String {
    let s = (ms / 1000.) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

/// The moving part, on what is already drawn. `still` puts everything where it belongs at once.
pub(super) unsafe fn draw(p: &mut Pane, snap: &KernelSnapshot, st: &mut Singing, faces: &mut Faces, view: RECT, accent: [u8; 3]) {
    let play = &snap.playback;
    if !Arc::ptr_eq(&st.sheet, &snap.sing.lines) {
        st.open(snap);
    }
    let u = p.st.dpi as f64 / 96.;
    let (w, h) = ((view.right - view.left) as f64 / u, (view.bottom - view.top) as f64 / u);
    if st.lines.is_empty() || w < 40. || h < 60. {
        return;
    }
    let at = play.position_ms.saturating_add_signed(play.lyric_offset_ms as i64) as f64;
    st.hear(snap, at);
    let now = st.turn(at);
    let step = st.drawn.replace(Instant::now()).map(|t| t.elapsed().as_secs_f64());
    let far = now as f64 - st.shown;
    st.shown = match step {
        Some(step) if play.playing && !p.st.still && !p.st.is_screenshot && far.abs() <= 2. && far.abs() > 0.004 => st.shown + far * (1. - (-step.min(0.1) * 9.).exp()),
        _ => now as f64,
    };
    let shown = st.shown;

    let mut state = 0;
    GdipSaveGraphics(p.g, &mut state);
    GdipSetSmoothingMode(p.g, SmoothingModeAntiAlias);
    GdipSetClipRectI(p.g, view.left, view.top, view.right - view.left, view.bottom - view.top, CombineModeIntersect);
    GdipTranslateWorldTransform(p.g, view.left as f32, view.top as f32, MatrixOrderPrepend);
    GdipScaleWorldTransform(p.g, u as f32, u as f32, MatrixOrderPrepend);
    let mut pen = Pen { g: p.g, faces };
    let white = |alpha: f64| tone([255; 3], alpha);
    let lit = |alpha: f64| tone(accent, alpha);

    // The words.
    let band = (h * 0.4).min(230.);
    let hall = h - band - 14.;
    let big = (w * 0.043).clamp(30., 58.).min(hall * 0.24) * (snap.options.lyric_size as f64 / 100.).min(1.4);
    let gap = (big * 1.75).min(hall * 0.27);
    let middle = hall * 0.42;
    for i in now.saturating_sub(2)..(now + 5).min(st.lines.len()) {
        let line = &st.lines[i];
        let far = i as f64 - shown;
        let near = 1. - unit(far.abs());
        let y = middle + if far > 0. { gap * 0.35 * unit(far) } else { 0. } + far * gap * 0.86;
        if y < big * 0.3 || y > hall {
            continue;
        }
        let cut = if near > 0.5 { Cut::Heavy } else { Cut::Usual };
        let each = pen.wide(cut, 1., &line.text).max(1.);
        let size = (big * (0.56 + 0.44 * near)).min(w * 0.88 / each);
        let long = each * size;
        let x = (w - long) / 2.;
        let edge = unit((hall - y) / (gap * 0.5)) * unit((y - big * 0.2) / (gap * 0.5));
        let old = if i < now { 0.6 } else { 1. };
        pen.text(cut, size, x, y, &line.text, white((0.42 + 0.58 * near) * edge * old));
        if at > line.at && !(at >= line.end && near < 0.3) {
            // Sung so far. The widths of the words are those of the text only together.
            let all: Vec<f64> = line.words.iter().map(|q| pen.wide(cut, size, &q.text)).collect();
            let fit = long / all.iter().sum::<f64>().max(1.);
            let done: f64 = line.words.iter().zip(&all).map(|(q, wide)| wide * unit((at - q.at) / q.len)).sum::<f64>() * fit.min(1.05);
            pen.within(0., y - size, x + done, size * 2., |pen| pen.text(cut, size, x, y, &line.text, lit(edge * old)));
        }
        // When the next lines start.
        if i > now || at < line.at - 3000. {
            let (size, text) = ((size * 0.3).max(11.), Rc::from(clock(line.at)));
            let wide = pen.wide(Cut::Usual, size, &text);
            if x > wide + 24. {
                pen.text(Cut::Usual, size, x - 14. - wide, y, &text, white(0.45 * edge));
            }
        }
        // Counting down before the voice comes in.
        let left = line.at - at;
        let before = if i > 0 { st.lines[i - 1].end } else { 0. };
        if i == now && left > 0. && line.at - before > PAUSE {
            let r = (big * 0.13).clamp(4.5, 8.);
            let top = y - size * 0.5 - r * 3.4;
            for k in 0..3 {
                let on = unit((left - k as f64 * 1000.) / 250.);
                let color = if on > 0. { lit(0.25 + 0.75 * on) } else { white(0.25) };
                gp_circle(p.g, (x + r + k as f64 * r * 3.4) as f32, top as f32, (r * (0.75 + 0.25 * on)) as f32, color);
            }
            let seconds = (left / 1000.).ceil();
            let text = if left > 3000. { language::say(&format!("{seconds} 秒后开始唱")).into_owned() } else { seconds.to_string() };
            pen.text(Cut::Heavy, (big * 0.34).max(13.), x + r * 10.6, top, &text.into(), white(0.9));
        }
    }

    // The band.
    let (head, foot, top) = (22., 24., h - band);
    let floor = h - foot - 6.;
    let field = floor - top - head;
    let scale = w / (BEFORE + AFTER);
    let start = w * 0.27;
    let place = |t: f64| start + (t - at) * scale;
    let thick = (field / (st.high - st.low) * 0.95).clamp(6., 13.);
    let height = |pitch: f64| floor - unit((pitch - st.low) / (st.high - st.low)) * (field - thick) - thick;
    pen.bar(0., top, w, band, 14., tone([0; 3], 0.2));
    for i in 0..5 {
        pen.block(0., (top + head + field * i as f64 / 4.).round(), w, 1., white(0.07));
    }
    let mut free = f64::MIN;
    for line in &st.lines {
        if place(line.end) < -60. {
            continue;
        }
        let x = place(line.at);
        if x > w + 60. {
            break;
        }
        // The place where a line begins, with the time until then.
        pen.block(x - 0.5, top + 6., 1., floor - top - 2., white(if line.at > at { 0.5 } else { 0.16 }));
        if line.at > at {
            let text = language::say(&format!("{:.1} 秒", (line.at - at) / 1000.)).into_owned();
            // Outlines of numbers that change all the time are not worth keeping.
            let mut left = x + 6.;
            for part in text.chars() {
                let part: Rc<str> = part.to_string().into();
                pen.text(Cut::Heavy, 12., left, top + 13., &part, white(0.92));
                left += pen.wide(Cut::Heavy, 12., &part);
            }
        }
        let level = (st.low + st.high) / 2.;
        let blank: Vec<_> = if line.notes.is_empty() { line.words.iter().map(|q| (q.at, q.len, level)).collect() } else { vec![] };
        for (from, len, pitch) in line.notes.iter().chain(&blank).copied() {
            let (x, y, wide) = (place(from), height(pitch), (len * scale - 2.).max(thick));
            if x > w || x + wide < 0. {
                continue;
            }
            let part = unit((at - from) / len);
            pen.bar(x, y, wide, thick, thick / 2., if part >= 1. { lit(0.34) } else { white(0.62) });
            if part > 0. && part < 1. {
                pen.within(x, y, start - x, thick, |pen| pen.bar(x, y, wide, thick, thick / 2., lit(1.)));
            }
        }
        for q in &line.words {
            let x = place(q.at);
            if x < free.max(-30.) || x > w || q.bare.is_empty() {
                continue;
            }
            let color = if at >= q.at && at < q.at + q.len { lit(1.) } else { white(if at >= q.at { 0.35 } else { 0.72 }) };
            pen.text(Cut::Usual, 12.5, x, h - foot / 2. - 1., &q.bare, color);
            free = x + pen.wide(Cut::Usual, 12.5, &q.bare) + 3.;
        }
    }
    // What the singer sang.
    for v in &st.mic.trace {
        let x = place(v.0);
        if x > -5. {
            gp_circle(p.g, x as f32, (height(v.1) + thick / 2.) as f32, 2.4, 0xf27c_f5b4);
        }
    }
    pen.block(start - 1., top, 2., floor - top + 4., lit(1.));
    if let Some(v) = st.mic.trace.last().filter(|v| at - v.0 < 200.) {
        gp_circle(p.g, start as f32, (height(v.1) + thick / 2.) as f32, 6., white(1.));
    }
    if st.mic.count > 60 {
        let text: Rc<str> = language::say(&format!("音准 {}%", (st.mic.hits as f32 / st.mic.count as f32 * 100.).round())).into();
        let wide = pen.wide(Cut::Usual, 12., &text);
        pen.text(Cut::Usual, 12., w - 12. - wide, top + 13., &text, white(0.8));
    }
    GdipRestoreGraphics(p.g, state);
    if play.playing && !play.loading {
        p.st.live = Some((view, u64::MAX));
        p.st.live_rest = 0;
    } else {
        p.st.still_until = Some(u64::MAX);
    }
}

/// Turns the microphone on or off.
pub(super) fn voice(st: &mut UiState) {
    let mic = &mut st.stage.sing.mic;
    let on = mic.voice.is_none();
    *mic = Mic { voice: on.then(Voice::start), ..Default::default() };
}

fn semitones(percent: u16) -> i32 {
    ((percent.max(1) as f32 / 100.).log2() * 12.).round() as i32
}
/// Below the band: the key to sing in, a version without a voice, and where the notes come from.
pub(super) unsafe fn keys(p: &mut Pane, snap: &KernelSnapshot, st: &Singing, r: RECT, shade: &dyn Fn(f32) -> String) {
    let mut x = r.left;
    let mut chip = |p: &mut Pane, label: &str, wide: i32, (on, off): (bool, bool), action: HitAction| {
        let w = if wide > 0 { p.px(wide) } else { language::width(p.dc, p.st.fonts[CAPTION], label) + p.px(24) };
        let r = rc(x, r.top, w, p.px(26));
        let hover = !off && p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
        p.fill(r, 13, Some(argb_rgb(255, 255, 255, if on { 230 } else if hover { 56 } else { 30 })), None);
        p.text(CAPTION, r, label, &if on { "#2B2226".to_string() } else { shade(if off { 0.35 } else { 0.95 }) }, CENTER);
        if !off {
            p.hit(r, action);
        }
        x = r.right + p.px(6);
    };
    if snap.sound.pitch.enabled {
        let n = semitones(snap.sound.pitch.percent);
        let turn = |n: i32| {
            let percent = Some((100. * 2f32.powf(n as f32 / 12.)).round() as u16);
            HitAction::Run(KernelCommand::Sound { action: SoundAction::Pitch { percent, keep: None } })
        };
        chip(p, "降调", 0, (false, n <= -12), turn(n - 1));
        chip(p, &if n == 0 { "原调".to_string() } else { format!("{n:+}") }, 52, (false, n == 0), turn(0));
        chip(p, "升调", 0, (false, n >= 7), turn(n + 1));
    }
    chip(p, "麦克风音高", 0, (st.mic.voice.is_some(), false), HitAction::Later(PostAction::SingVoice));
    if let Some(song) = &snap.playback.current_track {
        let name = song.title.split(['(', '（', '[', '【']).next().unwrap_or_default().trim();
        let query = format!("{} 伴奏", if name.is_empty() { &song.title } else { name });
        chip(p, "找伴奏", 0, (false, false), HitAction::RunOn(KernelCommand::SearchOnline { query, source: "all".into(), search_lists: false }, "search"));
    }
    let d = &snap.sing;
    let failed = st.mic.voice.as_ref().and_then(Voice::error);
    let state = if let Some(e) = &failed {
        e
    } else if d.busy {
        "正在听音高…"
    } else if !d.error.is_empty() {
        &d.error
    } else if d.heard {
        "音高由程序听出，仅供参考"
    } else {
        "歌曲缓冲完后显示音高"
    };
    p.text(CAPTION, RECT { left: x + p.px(6), bottom: r.top + p.px(26), ..r }, state, &shade(0.55), if r.right - x > p.px(420) { RIGHT } else { LEFT });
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
        assert_eq!((semitones(100), semitones(106), semitones(50), semitones(150)), (0, 1, -12, 7));
    }

    #[test]
    fn turns_to_the_next_line_when_one_is_over() {
        let line = |at, end| Line { at, end, text: "".into(), words: vec![], notes: vec![] };
        let st = Singing { lines: vec![line(1000., 2000.), line(2100., 3000.), line(9000., 9500.)], ..Default::default() };
        assert_eq!([0., 2050., 2101., 3300., 3401., 20_000.].map(|at| st.turn(at)), [0, 0, 1, 1, 2, 2]);
    }
}
