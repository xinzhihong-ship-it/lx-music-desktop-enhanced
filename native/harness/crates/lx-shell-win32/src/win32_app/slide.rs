//! Sliders: press anywhere on one, then drag with the button held, also outside of it.
use super::*;
use lx_contract::SoundAction;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Slide {
    /// Length of the song in seconds. Jumps when the button is released.
    Seek(u32),
    Volume,
    Band(usize),
    Dry,
    Wet,
    Distance,
    Turn,
    Pitch,
    LyricSize,
    LyricGap,
    LyricOpacity,
    ThemeTint,
    ThemeDim,
    /// Hue, saturation or brightness of a colour of the lyrics page: of the words, or behind them.
    LyricTone(bool, usize),
    LyricClear,
    LyricBlur,
    Retune,
    RecordVoice,
    RecordMusic,
    RecordAhead,
    /// One of a plugin, set when the button is released.
    Own(usize),
    /// The bar beside what can be scrolled: how far that goes, and how long the bar is.
    Bar(Scrolled, i32, i32),
}
/// What a bar moves.
#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Scrolled {
    #[default]
    Page,
    Queue,
    Key,
}

impl Slide {
    /// `ratio` runs from the left or from the bottom.
    pub fn command(self, ratio: f32) -> KernelCommand {
        let between = |low: f32, high: f32| (low + (high - low) * ratio).round();
        let action = match self {
            Slide::Own(index) => return own::slide_command(index, ratio).unwrap_or(KernelCommand::Ui { action: lx_contract::ui::UiAction::Look { page: String::new(), args: serde_json::Value::Null } }),
            // Moves nothing but the window, see `send`.
            Slide::Bar(..) => return KernelCommand::Ui { action: lx_contract::ui::UiAction::Look { page: String::new(), args: serde_json::Value::Null } },
            Slide::Seek(duration) => return KernelCommand::SeekMs { position_ms: (duration as f64 * 1000. * ratio as f64) as u64 },
            Slide::Volume => return KernelCommand::SetVolume { volume: between(0., 100.) as u8 },
            Slide::LyricSize => return desk::set(serde_json::json!({ "size": between(12., 96.) as u16 })),
            Slide::LyricGap => return desk::set(serde_json::json!({ "gap": between(0., 80.) as u16 })),
            Slide::LyricOpacity => return desk::set(serde_json::json!({ "opacity": between(10., 100.) as u16 })),
            Slide::RecordVoice => return settings::record_set(serde_json::json!({ "voice": between(0., 60.) as u16 * 5 })),
            Slide::RecordMusic => return settings::record_set(serde_json::json!({ "music": between(0., 60.) as u16 * 5 })),
            Slide::RecordAhead => return settings::record_set(serde_json::json!({ "ahead": between(0., 100.) as u16 * 5 })),
            Slide::ThemeTint => return themes::edit(serde_json::json!({ "tint": between(0., 100.) as u8 })),
            Slide::ThemeDim => return themes::edit(serde_json::json!({ "dim": between(0., 100.) as u8 })),
            Slide::LyricTone(ink, part) => return settings::layout(serde_json::json!({ settings::tone_key(ink): lx_contract::from_hsv(settings::turned(ink, part, ratio)) })),
            Slide::LyricClear => return settings::layout(serde_json::json!({ "lyric_clear": between(0., 100.) as u8 })),
            Slide::LyricBlur => return settings::layout(serde_json::json!({ "lyric_blur": between(0., 100.) as u8 })),
            Slide::Retune => return key::command(lx_contract::SongKeyAction::Set { hand_over: None, retune: Some(between(0., 100.) as u8) }),
            Slide::Band(index) => SoundAction::Band { index, gain: between(-15., 15.) as i8 },
            Slide::Dry => SoundAction::Levels { dry: Some(between(0., 50.) as u16 * 10), wet: None },
            Slide::Wet => SoundAction::Levels { dry: None, wet: Some(between(0., 50.) as u16 * 10) },
            Slide::Distance => SoundAction::Surround { on: None, distance: Some(between(1., 30.) as u8), turn: None },
            Slide::Turn => SoundAction::Surround { on: None, distance: None, turn: Some(between(1., 36.) as u8) },
            Slide::Pitch => SoundAction::Pitch { percent: Some(between(50., 150.) as u16), keep: None },
        };
        KernelCommand::Sound { action }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Drag {
    track: RECT,
    pub kind: Slide,
    pub ratio: f32,
}

fn ratio(track: &RECT, x: i32, y: i32) -> f32 {
    let (w, h) = (track.right - track.left, track.bottom - track.top);
    let r = if h > w { (track.bottom - y) as f32 / h as f32 } else { (x - track.left) as f32 / w.max(1) as f32 };
    r.clamp(0., 1.)
}

fn scrolled(st: &mut UiState, over: Scrolled) -> &mut i32 {
    match over {
        Scrolled::Page => &mut st.scroll_y,
        Scrolled::Queue => &mut st.queue.scroll,
        Scrolled::Key => &mut st.key_scroll,
    }
}
/// Where the mouse goes from the start to the end of what is scrolled. Taken at the bar it stays under the mouse,
/// beside it the middle of the bar comes there.
fn way(track: &RECT, range: i32, size: i32, now: i32, y: i32) -> RECT {
    let free = (track.bottom - track.top - size).max(1);
    let top = track.top + (free as i64 * now as i64 / range.max(1) as i64) as i32;
    let hold = if (top..top + size).contains(&y) { y - top } else { size / 2 };
    // Without a width, so that it always counts as one that stands.
    RECT { top: track.top + hold, bottom: track.top + hold + free, left: track.left, right: track.left }
}
/// The button went down. True when it took hold of a slider.
pub(super) unsafe fn press(h: HWND, st: &mut UiState, x: i32, y: i32) -> bool {
    let Some(HitAction::Slide(track, kind)) = st.hits.iter().rev().find(|hit| pt_in(&hit.rect, x, y)).map(|hit| hit.action.clone()) else {
        return false;
    };
    let track = if let Slide::Bar(over, range, size) = kind { way(&track, range, size, *scrolled(st, over), y) } else { track };
    st.drag = Some(Drag { track, kind, ratio: ratio(&track, x, y) });
    SetCapture(h);
    send(st);
    true
}
pub(super) fn moved(st: &mut UiState, x: i32, y: i32) -> bool {
    let Some(drag) = &mut st.drag else { return false };
    let to = ratio(&drag.track, x, y);
    if to != drag.ratio {
        drag.ratio = to;
        send(st);
    }
    true
}
/// The button came up again.
pub(super) fn release(st: &mut UiState) -> bool {
    let Some(drag) = st.drag.take() else { return false };
    if let Slide::Seek(_) | Slide::Own(_) = drag.kind {
        let _ = st.kernel.lock().unwrap().execute(drag.kind.command(drag.ratio));
    }
    unsafe { ReleaseCapture() };
    true
}
fn send(st: &mut UiState) {
    if let Some(Drag { kind: Slide::Bar(over, range, _), ratio, .. }) = st.drag {
        // Sliders that stand begin at their lower end.
        *scrolled(st, over) = ((1. - ratio as f64) * range as f64).round() as i32;
        st.glide = None;
        return;
    }
    if let Some(drag) = st.drag.filter(|d| !matches!(d.kind, Slide::Seek(_) | Slide::Own(_))) {
        let _ = st.kernel.lock().unwrap().execute(drag.kind.command(drag.ratio));
        if let Slide::LyricTone(ink, part) = drag.kind {
            settings::turn(ink, part, drag.ratio);
        }
    }
}

#[test]
fn a_bar_stays_under_the_mouse() {
    let track = RECT { left: 0, top: 100, right: 10, bottom: 500 };
    let at = |way: &RECT, y| ((1. - ratio(way, 0, y)) * 1000.).round() as i32;
    // 400 high, the bar 100 of it: 300 lead through 1000. In the middle it begins at 250.
    let held = way(&track, 1000, 100, 500, 270);
    assert_eq!([at(&held, 270), at(&held, 300), at(&held, 0), at(&held, 900)], [500, 600, 0, 1000]);
    let beside = way(&track, 1000, 100, 500, 450);
    assert_eq!([at(&beside, 450), at(&beside, 300)], [1000, 500]);
    // A page hardly higher than the window leaves the bar less way than it is wide.
    let short = way(&track, 8, 392, 0, 200);
    assert_eq!([at(&short, 200), at(&short, 204), at(&short, 208)], [0, 500, 1000]);
}

impl kit::Pane<'_> {
    /// `middle` is where the filled part begins, such as 0 dB.
    pub unsafe fn slider(&mut self, r: RECT, value: f32, middle: f32, kind: Slide) {
        let (th, bar, knob) = (self.th, self.px(4), self.px(14));
        let upright = r.bottom - r.top > r.right - r.left;
        let grey = if th.dark { argb_rgb(255, 255, 255, 38) } else { argb_rgb(0, 0, 0, 28) };
        let held = self.st.drag.is_some_and(|d| d.kind == kind);
        let size = if held { knob + self.px(3) } else { knob };
        let (low, high) = (value.min(middle), value.max(middle));
        if upright {
            let x = (r.left + r.right) / 2;
            let at = |v: f32| r.bottom - ((r.bottom - r.top) as f32 * v) as i32;
            self.fill(rc(x - bar / 2, r.top, bar, r.bottom - r.top), 2, Some(grey), None);
            self.fill(rc(x - bar / 2, at(high), bar, at(low) - at(high)), 2, Some(argb(&th.accent, 255)), None);
            self.knob(x, at(value), size);
            self.hit(RECT { top: r.top - knob / 2, bottom: r.bottom + knob / 2, ..r }, HitAction::Slide(r, kind));
        } else {
            let y = (r.top + r.bottom) / 2;
            let at = |v: f32| r.left + ((r.right - r.left) as f32 * v) as i32;
            if let Slide::LyricTone(ink, part) = kind {
                // What it makes of the colour along its way.
                let (high, pieces) = (self.px(8), 48);
                for i in 0..pieces {
                    let (from, to) = (at(i as f32 / pieces as f32), at((i + 1) as f32 / pieces as f32));
                    let v = (i as f32 + 0.5) / pieces as f32;
                    let color = lx_contract::from_hsv(if part == 0 { [v * 360., 1., 1.] } else { settings::turned(ink, part, v) });
                    self.fill(rc(from, y - high / 2, to - from, high), 0, Some(argb(&color, 255)), None);
                }
            } else {
                self.fill(rc(r.left, y - bar / 2, r.right - r.left, bar), 2, Some(grey), None);
                self.fill(rc(at(low), y - bar / 2, at(high) - at(low), bar), 2, Some(argb(&th.accent, 255)), None);
            }
            self.knob(at(value), y, size);
            self.hit(RECT { left: r.left - knob / 2, right: r.right + knob / 2, ..r }, HitAction::Slide(r, kind));
        }
    }
    unsafe fn knob(&self, x: i32, y: i32, size: i32) {
        if !self.g.is_null() {
            gp_circle(self.g, x as f32, y as f32 + 1., size as f32 / 2. + 1., argb_rgb(0, 0, 0, 46));
            gp_circle(self.g, x as f32, y as f32, size as f32 / 2., argb_rgb(255, 255, 255, 255));
        }
    }
}
