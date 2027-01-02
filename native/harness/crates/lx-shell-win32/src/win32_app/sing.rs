//! The page for singing along: draws what `lx_contract::karaoke` puts where, listens to the microphone,
//! and has the keys below it.
use super::*;
use kit::{Pane, CAPTION, CENTER, LEFT, RIGHT};
use lx_contract::{karaoke::{self, Board}, SingAction, SoundAction};
use scene::{tone, Cut, Faces, Measure, EM};
use lx_runtime::voice::Voice;
use std::rc::Rc;

pub(super) const ID: &str = "lyrics.sing";

pub(super) fn on(snap: &KernelSnapshot) -> bool {
    snap.options.lyric_view == "sing" && snap.sing.enabled
}
/// The lines are there too.
pub(super) fn ready(snap: &KernelSnapshot) -> bool {
    on(snap) && !snap.sing.lines.is_empty()
}

#[derive(Default)]
pub(super) struct Singing {
    board: Board,
    mic: Mic,
    /// What the notes come from, when there is no room for it beside the buttons.
    aside: std::cell::RefCell<String>,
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

impl Singing {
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
            let wanted = self.board.wanted(at);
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
}

/// Draws in DIPs on a canvas that is scaled already.
pub(super) struct Pen<'a> {
    pub g: *mut GpGraphics,
    pub faces: &'a mut Faces,
    pub shade: Option<scene::Shade>,
}
impl Measure for Pen<'_> {
    fn width(&mut self, cut: Cut, text: &Rc<str>) -> f64 {
        self.faces.width(cut, text)
    }
}
impl karaoke::Pen for Pen<'_> {
    fn shade(&mut self, cut: Cut, size: f64, x: f64, y: f64, text: &Rc<str>, alpha: f64) {
        if let Some(shade) = &self.shade {
            let half = self.faces.width(cut, text) * size / 2.;
            unsafe { shade.lay(self.g, self.faces, (cut, text), size, x + half, y, alpha) };
        }
    }
    fn text(&mut self, cut: Cut, size: f64, x: f64, y: f64, text: &Rc<str>, color: [u8; 3], alpha: f64) {
        if alpha < 0.01 || text.is_empty() {
            return;
        }
        unsafe {
            let Some((path, middle)) = self.faces.outline(cut, text) else { return };
            let (mut state, mut brush) = (0, null_mut());
            GdipSaveGraphics(self.g, &mut state);
            let zoom = (size / EM as f64) as f32;
            GdipTranslateWorldTransform(self.g, x as f32, y as f32, MatrixOrderPrepend);
            GdipScaleWorldTransform(self.g, zoom, zoom, MatrixOrderPrepend);
            GdipTranslateWorldTransform(self.g, 0., -middle, MatrixOrderPrepend);
            if GdipCreateSolidFill(tone(color, alpha), &mut brush) == 0 {
                GdipFillPath(self.g, brush.cast(), path);
                GdipDeleteBrush(brush.cast());
            }
            GdipRestoreGraphics(self.g, state);
        }
    }
    fn within(&mut self, [x, y, w, h]: [f64; 4], draw: impl FnOnce(&mut Self)) {
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.g, &mut state);
            GdipSetClipRect(self.g, x as f32, y as f32, w.max(0.) as f32, h as f32, CombineModeIntersect);
            draw(self);
            GdipRestoreGraphics(self.g, state);
        }
    }
    fn bar(&mut self, [x, y, w, h]: [f64; 4], round: f64, color: [u8; 3], alpha: f64) {
        let (x, y, w, h, d) = (x as f32, y as f32, w as f32, h as f32, (round * 2.).min(w).min(h) as f32);
        let (mut path, mut brush) = (null_mut(), null_mut());
        unsafe {
            if GdipCreateSolidFill(tone(color, alpha), &mut brush) != 0 {
                return;
            }
            if d <= 0. {
                GdipFillRectangle(self.g, brush.cast(), x, y, w, h);
            } else if GdipCreatePath(FillModeAlternate, &mut path) == 0 {
                for (x, y, from) in [(x, y, 180.), (x + w - d, y, 270.), (x + w - d, y + h - d, 0.), (x, y + h - d, 90.)] {
                    GdipAddPathArc(path, x, y, d, d, from, 90.);
                }
                GdipClosePathFigure(path);
                GdipFillPath(self.g, brush.cast(), path);
                GdipDeletePath(path);
            }
            GdipDeleteBrush(brush.cast());
        }
    }
    fn dot(&mut self, x: f64, y: f64, radius: f64, color: [u8; 3], alpha: f64) {
        unsafe { gp_circle(self.g, x as f32, y as f32, radius as f32, tone(color, alpha)) }
    }
}

/// The moving part, on what is already drawn. `still` puts everything where it belongs at once.
pub(super) unsafe fn draw(p: &mut Pane, snap: &KernelSnapshot, st: &mut Singing, faces: &mut Faces, view: RECT, ink: [u8; 3], accent: [u8; 3]) {
    let play = &snap.playback;
    st.board.open(&snap.sing.lines, &snap.lyrics_lines);
    let u = p.st.dpi as f64 / 96.;
    if st.board.is_empty() {
        return;
    }
    let at = play.position_ms.saturating_add_signed(play.lyric_offset_ms as i64) as f64;
    st.hear(snap, at);
    let mut state = 0;
    GdipSaveGraphics(p.g, &mut state);
    GdipSetSmoothingMode(p.g, SmoothingModeAntiAlias);
    GdipSetClipRectI(p.g, view.left, view.top, view.right - view.left, view.bottom - view.top, CombineModeIntersect);
    GdipTranslateWorldTransform(p.g, view.left as f32, view.top as f32, MatrixOrderPrepend);
    GdipScaleWorldTransform(p.g, u as f32, u as f32, MatrixOrderPrepend);
    let mic = &st.mic;
    let note = if mic.count > 60 { language::say(&format!("音准 {}%", (mic.hits as f32 / mic.count as f32 * 100.).round())).into_owned() } else { st.aside.borrow().clone() };
    let order = karaoke::Order {
        size: ((view.right - view.left) as f64 / u, (view.bottom - view.top) as f64 / u),
        at,
        still: !play.playing || p.st.still || p.st.is_screenshot,
        letters: 0.,
        scale: (snap.options.lyric_size as f64 / 100.).min(1.4),
        ink,
        mark: ink,
        accent,
        level: 1.,
        ground: 0.2,
        words: snap.options.sing_words as f64 / 100.,
        tall: snap.options.sing_band as f64 / 100.,
        voice: &mic.trace,
        note: &note,
        title: "",
        say: &|text| language::say(text).into_owned(),
    };
    st.board.draw(&mut Pen { g: p.g, faces, shade: None }, &order);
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

fn voice_act(action: SingAction) -> HitAction {
    HitAction::Run(KernelCommand::Sing { action })
}
/// Which plugin takes the voice out. How it does that is set in its own window.
pub(super) unsafe fn voice_menu(h: HWND) {
    use tray::Item;
    let Some(snap) = transfers::snapshot() else { return };
    let v = &snap.sing.voice;
    let scan = Item::Do("扫描电脑上的插件".into(), HitAction::Run(KernelCommand::Vst3 { action: lx_contract::EffectAction::Scan { full: false } }));
    let all: Vec<_> = snap.effects.plugins.iter().filter(|p| p.error.is_empty()).collect();
    if all.is_empty() {
        tray::choose(h, vec![if snap.effects.scanning.is_some() { Item::Note("正在扫描插件…".into()) } else { scan }]);
        return;
    }
    let one = |p: &lx_contract::EffectPluginDto| Item::Mark(p.name.clone(), p.path == v.path, voice_act(SingAction::Plugin { path: p.path.clone() }));
    // By maker, or the list would be longer than the screen.
    let mut makers: std::collections::BTreeMap<String, Vec<Item>> = Default::default();
    for p in &all {
        makers.entry(if p.vendor.trim().is_empty() { "其他".into() } else { p.vendor.trim().to_string() }).or_default().push(one(p));
    }
    let list = makers.into_iter().map(|(name, list)| Item::Sub(name, list));
    let items = if v.path.is_empty() {
        std::iter::once(Item::Note("选一个能去掉人声的插件".into())).chain(list).chain([Item::Line, scan]).collect()
    } else {
        vec![
            Item::Do("打开插件界面".into(), voice_act(SingAction::Editor)),
            Item::Sub("换一个插件".into(), list.collect()),
            Item::Do("不用插件".into(), voice_act(SingAction::Plugin { path: String::new() })),
            Item::Line,
            scan,
        ]
    };
    tray::choose(h, items);
}
/// The sizes of what runs by.
pub(super) unsafe fn sizes(h: HWND) {
    use tray::Item;
    let Some(snap) = transfers::snapshot() else { return };
    let o = &snap.options;
    let list = |name: &str, key: &str, now: u16, all: &[u16]| {
        let mut all = all.to_vec();
        all.push(now);
        all.sort_unstable();
        all.dedup();
        Item::Sub(name.into(), all.into_iter().map(|n| Item::Mark(format!("{n}%"), n == now, HitAction::Run(tray::options(serde_json::json!({ key: n }))))).collect())
    };
    tray::choose(h, vec![
        list("下方的字", "sing_words", o.sing_words, &[60, 80, 100, 125, 150, 200, 250]),
        list("音高区高度", "sing_band", o.sing_band, &[40, 60, 80, 100, 125, 150, 200]),
        list("上方的歌词", "lyric_size", o.lyric_size, &[70, 85, 100, 120, 140]),
    ]);
}

fn semitones(percent: u16) -> i32 {
    ((percent.max(1) as f32 / 100.).log2() * 12.).round() as i32
}
/// A round button at `x`, which moves on behind it.
#[allow(clippy::too_many_arguments)]
unsafe fn pill(p: &mut Pane, x: &mut i32, r: RECT, label: &str, wide: i32, (on, off): (bool, bool), action: HitAction, shade: &dyn Fn(f32) -> String) {
    if own::hidden(label.trim_end_matches([' ', '▾'])) {
        return;
    }
    let w = if wide > 0 { p.px(wide) } else { language::width(p.dc, p.st.fonts[CAPTION], label) + p.px(24) };
    let r = rc(*x, r.top, w, p.px(28));
    let hover = !off && p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
    p.fill(r, 12, Some(argb(&shade(1.), if on { 230 } else if hover { 56 } else { 30 })), None);
    p.text(CAPTION, r, label, &if on { stage::over(&shade(1.)).to_string() } else { shade(if off { 0.35 } else { 0.95 }) }, CENTER);
    if !off {
        p.hit(r, action);
    }
    *x = r.right + p.px(6);
}
/// Below the band: the key to sing in, a version without a voice, and where the notes come from.
pub(super) unsafe fn keys(p: &mut Pane, snap: &KernelSnapshot, st: &Singing, r: RECT, shade: &dyn Fn(f32) -> String) {
    let mut x = r.left;
    let mut chip = |p: &mut Pane, label: &str, wide: i32, (on, off): (bool, bool), action: HitAction| pill(p, &mut x, r, label, wide, (on, off), action, shade);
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
    let v = &snap.sing.voice;
    if v.enabled && v.path.is_empty() {
        chip(p, "消音 ▾", 0, (false, false), HitAction::Later(PostAction::VoiceMenu));
    } else if v.enabled {
        chip(p, "消音", 0, (v.on, false), voice_act(SingAction::Voice { on: !v.on }));
        let name: String = if v.name.chars().count() > 14 { v.name.chars().take(13).chain(['…']).collect() } else { v.name.clone() };
        chip(p, &format!("{name} ▾"), 0, (false, false), HitAction::Later(PostAction::VoiceMenu));
    }
    if snap.record.enabled && !own::hidden("麦克风") {
        // One microphone for the pitch and for recordings. Its name is always there, and how loud it is.
        lx_runtime::recognize::want_microphones();
        let name = if snap.record.microphone().is_empty() { "麦克风" } else { snap.record.microphone() };
        let label = format!("{name} ▾");
        let (meter, most) = (p.px(34), p.px(210));
        let text = language::width(p.dc, p.st.fonts[CAPTION], &label).min(most);
        let r = rc(x, r.top, text + meter + p.px(31), p.px(28));
        let hover = p.st.hover_pt.is_some_and(|(x, y)| pt_in(&r, x, y));
        p.fill(r, 12, Some(argb(&shade(1.), if hover { 56 } else { 30 })), None);
        p.meter(rc(r.left + p.px(12), (r.top + r.bottom) / 2 - p.px(3), meter, p.px(6)));
        Pane::plain(p, CAPTION, RECT { left: r.left + p.px(19) + meter, ..r }, &label, &shade(0.95), LEFT);
        p.hit(r, HitAction::Later(PostAction::MicMenu));
        x = r.right + p.px(6);
    }
    let mut chip = |p: &mut Pane, label: &str, wide: i32, (on, off): (bool, bool), action: HitAction| pill(p, &mut x, r, label, wide, (on, off), action, shade);
    chip(p, "麦克风音高", 0, (st.mic.voice.is_some(), false), HitAction::Later(PostAction::SingVoice));
    if snap.record.enabled {
        let label = snap.record.time().map_or("录音".to_string(), |t| format!("停止 {t}"));
        chip(p, &label, if snap.record.on { 88 } else { 0 }, (snap.record.on, false), HitAction::Run(KernelCommand::Record { action: lx_contract::RecordAction::Toggle }));
        if !snap.record.on {
            chip(p, &format!("{} ▾", language::say(snap.record.what())), 0, (false, false), HitAction::Later(PostAction::RecordMenu));
        }
    }
    if let Some(song) = &snap.playback.current_track {
        let name = song.title.split(['(', '（', '[', '【']).next().unwrap_or_default().trim();
        let query = format!("{} 伴奏", if name.is_empty() { &song.title } else { name });
        chip(p, "找伴奏", 0, (false, false), HitAction::RunOn(KernelCommand::SearchOnline { query, source: "all".into(), search_lists: false }, "search"));
    }
    chip(p, "大小 ▾", 0, (false, false), HitAction::Later(PostAction::SingSizes));
    let d = &snap.sing;
    let scan = snap.effects.scanning.as_ref().filter(|_| v.path.is_empty()).map(|s| format!("正在扫描插件 {s}"));
    let failed = st.mic.voice.as_ref().and_then(Voice::error);
    let state = if let Some(e) = &failed {
        e
    } else if let Some(scan) = &scan {
        scan
    } else if v.on && !v.state.is_empty() {
        &v.state
    } else if d.busy {
        "正在听音高…"
    } else if !d.error.is_empty() {
        &d.error
    } else if d.heard {
        "音高由程序听出，仅供参考"
    } else {
        "歌曲缓冲完后显示音高"
    };
    let wide = language::width(p.dc, p.st.fonts[CAPTION], state);
    let fits = wide + p.px(8) < r.right - x;
    *st.aside.borrow_mut() = if fits { String::new() } else { language::say(state).into_owned() };
    if !fits {
        return;
    }
    p.text(CAPTION, RECT { left: x + p.px(6), bottom: r.top + p.px(26), ..r }, state, &shade(0.55), if r.right - x > p.px(420) { RIGHT } else { LEFT });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_in_semitones() {
        assert_eq!((semitones(100), semitones(106), semitones(50), semitones(150)), (0, 1, -12, 7));
    }
}
