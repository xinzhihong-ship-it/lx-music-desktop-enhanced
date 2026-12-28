//! What the lyrics above the desktop and the lyrics island show, for every shell that has windows:
//! which texts, which buttons and how they look. Each shell opens the windows and draws by itself.
use crate::LyricLineDto;
use std::time::{Duration, Instant};

pub const MODES: [(&str, &str); 7] = [("single", "单行"), ("double", "双行"), ("translation", "翻译"), ("flow", "流动"), ("steps", "阶梯"), ("tilt", "倾诉"), ("live", "直播")];
/// Behind the lyrics, for recordings.
pub const BACKDROPS: [(&str, &str); 4] = [("", "透明"), ("#00FF00", "绿幕"), ("#0000FF", "蓝幕"), ("#000000", "黑色")];
pub const COLORS: [(&str, &str); 8] = [
    ("", "跟随主题"),
    ("#FA2D48", "红"),
    ("#FF8A3D", "橙"),
    ("#FFC53D", "黄"),
    ("#07C556", "绿"),
    ("#3B9CFF", "蓝"),
    ("#B37FEB", "紫"),
    ("#FFFFFF", "白"),
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Button {
    Prev,
    Play,
    Next,
    Record,
    Mode,
    Smaller,
    Larger,
    Color,
    Time,
    Turn,
    Lock,
    More,
    Close,
}
/// The buttons that fit side by side. Narrow windows leave out what the menu has as well.
pub fn buttons(room: usize, record: bool) -> Vec<Button> {
    use Button::*;
    let mut all = vec![Prev, Play, Next, Record, Mode, Smaller, Larger, Color, Time, Turn, Lock, More, Close];
    all.retain(|b| record || *b != Record);
    for spare in [Turn, Prev, Next, Color, Mode, Time, Smaller, Larger] {
        if all.len() > room {
            all.retain(|b| *b != spare);
        }
    }
    all
}

/// The side of the buttons: before the lyrics, that is above them or left of upright ones, or behind
/// them. They stand towards the middle of the screen, so that the lyrics can touch its edge.
/// `middle` is that of the lyrics, `from` and `to` the edges of the screen. Around the middle of the
/// screen they stay where they were.
pub fn bar_before(was: Option<bool>, middle: f64, from: f64, to: f64) -> bool {
    let part = (middle - from) / (to - from).max(1.);
    part > match was {
        Some(true) => 0.42,
        Some(false) => 0.58,
        None => 0.5,
    }
}

/// What a button does, in words. `say` puts a text into the language of the interface.
pub fn hint(button: Button, now: &Now, say: &dyn Fn(&str) -> String) -> String {
    say(match button {
        Button::Prev => "上一首",
        Button::Play if now.playing => "暂停",
        Button::Play => "播放",
        Button::Next => "下一首",
        Button::Record => return match now.record {
            Some(time) => format!("{} · {time}", say("停止录音")),
            None => say("开始录音"),
        },
        Button::Mode => {
            let name = MODES.iter().find(|m| m.0 == now.mode).map_or("", |m| m.1);
            return format!("{} · {}", say("切换显示方式"), say(name));
        }
        Button::Smaller => "缩小字号",
        Button::Larger => "放大字号",
        Button::Color => "已唱部分的颜色",
        Button::Time => return format!("{} {} · {}", say("歌词时间"), say(&format!("{} 秒", crate::seconds(now.shift, true))), say("单击填写，双击复原，滚轮调整")),
        Button::Turn if now.upright => "改成横排",
        Button::Turn => "改成竖排",
        Button::Lock if now.locked => "解锁歌词",
        Button::Lock => "锁定歌词，鼠标可以点到后面",
        Button::More => "更多选项",
        Button::Close => "关闭桌面歌词",
    })
}
/// The same for the lyrics island. Nothing for the place in the song, which shows itself.
pub fn spot_hint(spot: Spot, playing: bool, pinned: bool) -> Option<&'static str> {
    Some(match spot {
        Spot::Prev => "上一首",
        Spot::Play if playing => "暂停",
        Spot::Play => "播放",
        Spot::Next => "下一首",
        Spot::Pin if pinned => "不再保持展开",
        Spot::Pin => "保持展开",
        Spot::Seek => return None,
    })
}
/// Size of the letters of a hint, its room to the sides and above, its corners and the way to its button, in DIPs.
pub const HINT: [i32; 5] = [13, 10, 6, 7, 6];
/// So long the mouse rests on a button before its hint comes, and so long the next one comes at once.
pub const REST: Duration = Duration::from_millis(600);
const WARM: Duration = Duration::from_millis(400);

/// Decides when the hint of what is below the mouse is there.
pub struct Hover<T> {
    over: Option<T>,
    /// When its hint comes. Never after a click.
    due: Option<Instant>,
    shown: bool,
    left: Option<Instant>,
}
impl<T> Default for Hover<T> {
    fn default() -> Self {
        Self { over: None, due: None, shown: false, left: None }
    }
}
impl<T: Copy + PartialEq> Hover<T> {
    /// Called again and again with what is below the mouse.
    pub fn see(&mut self, over: Option<T>, now: Instant) -> Option<T> {
        if over != self.over {
            if self.shown {
                self.left = Some(now);
            }
            let warm = self.left.is_some_and(|l| now - l < WARM);
            self.due = Some(if warm { now } else { now + REST });
            (self.over, self.shown) = (over, false);
        }
        self.shown = over.is_some() && self.due.is_some_and(|d| now >= d);
        over.filter(|_| self.shown)
    }
    /// After a click the hint has done its work until the mouse goes elsewhere.
    pub fn hush(&mut self) {
        (self.due, self.shown, self.left) = (None, false, None);
    }
}

/// Left and top of a hint with this `size` beside its button, on the side away from the lyrics and inside
/// the screen. The areas are left, top, right, bottom.
pub fn hint_place(button: [f64; 4], (w, h): (f64, f64), screen: [f64; 4], upright: bool, before: bool, gap: f64) -> (f64, f64) {
    let middle = |a: f64, b: f64, long: f64| (a + b - long) / 2.;
    let within = |v: f64, long: f64, from: f64, to: f64| v.min(to - long).max(from);
    // Where it would leave the screen it goes to the other side.
    let beside = |a: f64, b: f64, long: f64, from: f64, to: f64| {
        let (first, last) = (a - gap - long, b + gap);
        if before && first >= from || last + long > to { first } else { last }
    };
    let [l, t, r, b] = button;
    let (x, y) = if upright { (beside(l, r, w, screen[0], screen[2]), middle(t, b, h)) } else { (middle(l, r, w), beside(t, b, h, screen[1], screen[3])) };
    (within(x, w, screen[0], screen[2]), within(y, h, screen[1], screen[3]))
}

/// Draws in DIPs around the middle of a button.
pub trait Pen {
    fn line(&mut self, points: &[(f32, f32)]);
    fn solid(&mut self, points: &[(f32, f32)]);
    /// In the colour of the icon, or in `color` as #RRGGBB.
    fn dot(&mut self, x: f32, y: f32, radius: f32, color: Option<&str>);
    /// Outline of a box: left, top, right, bottom.
    fn frame(&mut self, area: [f32; 4], round: f32);
}
/// The state an icon tells about.
pub struct Now<'a> {
    pub playing: bool,
    pub locked: bool,
    pub upright: bool,
    pub mode: &'a str,
    pub played: &'a str,
    /// How long it has been recording.
    pub record: Option<&'a str>,
    /// Milliseconds that the lyrics are moved.
    pub shift: i32,
}
pub fn icon(pen: &mut dyn Pen, button: Button, now: &Now) {
    match button {
        Button::Prev => {
            pen.solid(&[(5., -5.), (5., 5.), (-3., 0.)]);
            pen.line(&[(-5., -5.), (-5., 5.)]);
        }
        Button::Next => {
            pen.solid(&[(-5., -5.), (-5., 5.), (3., 0.)]);
            pen.line(&[(5., -5.), (5., 5.)]);
        }
        Button::Play if now.playing => {
            pen.solid(&[(-5., -6.), (-1.5, -6.), (-1.5, 6.), (-5., 6.)]);
            pen.solid(&[(1.5, -6.), (5., -6.), (5., 6.), (1.5, 6.)]);
        }
        Button::Play => pen.solid(&[(-4., -6.5), (-4., 6.5), (6.5, 0.)]),
        Button::Record if now.record.is_some() => {
            pen.dot(0., 0., 8., Some("#FF453A"));
            pen.solid(&[(-2.8, -2.8), (2.8, -2.8), (2.8, 2.8), (-2.8, 2.8)]);
        }
        Button::Record => {
            pen.frame([-7., -7., 7., 7.], 7.);
            pen.dot(0., 0., 4., Some("#FF453A"));
        }
        Button::Lock => {
            pen.frame([-5.5, -1., 5.5, 6.5], 2.);
            // Closed when a click would open it.
            if now.locked {
                pen.line(&[(-3., -1.), (-3., -4.), (0., -6.5), (3., -4.), (3., -1.)]);
            } else {
                pen.line(&[(-3., -1.), (-3., -5.), (0., -7.5), (3., -6.)]);
            }
        }
        Button::Mode => match now.mode {
            "single" => pen.line(&[(-6., 0.), (6., 0.)]),
            "live" => {
                pen.dot(-5., -4.5, 1.8, Some(now.played));
                pen.line(&[(0., -4.5), (7., -4.5)]);
                pen.line(&[(-7., 0.5), (3., 0.5)]);
                pen.line(&[(-3., 5.), (7., 5.)]);
            }
            "flow" | "steps" | "tilt" => {
                pen.line(&[(-7., 2.), (-3., 4.)]);
                pen.line(&[(-3., -2.), (4., -4.)]);
                pen.line(&[(3., 3.), (7., 2.)]);
            }
            "translation" => {
                pen.line(&[(-6., -3.), (6., -3.)]);
                pen.line(&[(-4., 3.), (4., 3.)]);
            }
            _ => {
                pen.line(&[(-7., -3.), (3., -3.)]);
                pen.line(&[(-3., 3.), (7., 3.)]);
            }
        },
        Button::Smaller | Button::Larger => {
            pen.line(&[(-8., 5.), (-3.5, -6.), (1., 5.)]);
            pen.line(&[(-6.3, 1.5), (-0.7, 1.5)]);
            pen.line(&[(3.5, 0.), (8.5, 0.)]);
            if button == Button::Larger {
                pen.line(&[(6., -2.5), (6., 2.5)]);
            }
        }
        Button::Color => {
            pen.dot(0., 0., 6.5, None);
            pen.dot(0., 0., 5., Some(now.played));
        }
        Button::Time => {
            pen.frame([-7., -7., 7., 7.], 7.);
            pen.line(&[(0., -4.), (0., 0.5), (3.2, 2.2)]);
            if now.shift != 0 {
                pen.dot(6., -6., 2.4, Some(now.played));
            }
        }
        Button::Turn if now.upright => {
            pen.line(&[(-6., -4.5), (6., -4.5)]);
            pen.line(&[(-6., 0.), (6., 0.)]);
            pen.line(&[(-6., 4.5), (1., 4.5)]);
        }
        Button::Turn => {
            pen.line(&[(4.5, -6.), (4.5, 6.)]);
            pen.line(&[(0., -6.), (0., 6.)]);
            pen.line(&[(-4.5, -6.), (-4.5, 1.)]);
        }
        Button::More => (-1..=1).for_each(|i| pen.dot(i as f32 * 5., 0., 1.6, None)),
        Button::Close => {
            pen.line(&[(-4.5, -4.5), (4.5, 4.5)]);
            pen.line(&[(4.5, -4.5), (-4.5, 4.5)]);
        }
    }
}

/// Places in the opened island.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Spot {
    Prev,
    Play,
    Next,
    Pin,
    Seek,
}
pub fn spot_icon(pen: &mut dyn Pen, spot: Spot, playing: bool) {
    match spot {
        Spot::Prev => {
            pen.solid(&[(6., -6.), (6., 6.), (-3., 0.)]);
            pen.solid(&[(-6., -6.), (-4., -6.), (-4., 6.), (-6., 6.)]);
        }
        Spot::Next => {
            pen.solid(&[(-6., -6.), (-6., 6.), (3., 0.)]);
            pen.solid(&[(4., -6.), (6., -6.), (6., 6.), (4., 6.)]);
        }
        Spot::Play if playing => {
            pen.solid(&[(-6., -8.), (-2., -8.), (-2., 8.), (-6., 8.)]);
            pen.solid(&[(2., -8.), (6., -8.), (6., 8.), (2., 8.)]);
        }
        Spot::Play => pen.solid(&[(-5., -8.5), (-5., 8.5), (9., 0.)]),
        Spot::Pin => {
            pen.solid(&[(-3., -7.), (3., -7.), (2., -1.), (5., 2.), (-5., 2.), (-2., -1.)]);
            pen.solid(&[(-0.7, 2.), (0.7, 2.), (0.7, 7.), (-0.7, 7.)]);
        }
        Spot::Seek => {}
    }
}

/// The lyrics and how the user wants to read them.
pub struct Sheet<'a> {
    pub lines: &'a [LyricLineDto],
    pub mode: &'a str,
    pub title: &'a str,
    /// Romanised text before the translation.
    pub swap: bool,
    /// Whether one of them is wanted at all.
    pub second: bool,
}
impl Sheet<'_> {
    fn current(&self, now: u64) -> Option<usize> {
        self.lines.partition_point(|l| l.time_ms <= now).checked_sub(1)
    }
    /// The translation or the romanised text of the line that is sung.
    pub fn below(&self, now: u64) -> Option<&str> {
        let l = &self.lines[self.current(now).filter(|_| self.second)?];
        let (first, other) = if self.swap { (&l.roman, &l.translation) } else { (&l.translation, &l.roman) };
        first.as_deref().or(other.as_deref()).filter(|t| !t.is_empty())
    }
    /// Text of the rows, the line they belong to, and whether they are being sung.
    pub fn rows(&self, now: u64) -> Vec<(String, Option<usize>, bool)> {
        let line = |i: usize, active| self.lines.get(i).map_or((String::new(), None, false), |l| (l.text.clone(), Some(i), active));
        let title = || (self.title.to_string(), None, true);
        let Some(current) = self.current(now) else {
            return match (self.mode == "single", self.lines.is_empty()) {
                (true, _) => vec![title()],
                (_, true) => vec![title(), Default::default()],
                _ => vec![line(0, false), line(1, false)],
            };
        };
        match self.mode {
            "single" => vec![line(current, true)],
            "translation" => match self.below(now) {
                Some(second) => vec![line(current, true), (second.into(), None, false)],
                None => vec![line(current, true), line(current + 1, false)],
            },
            // Every line keeps its row, the next one waits in the other.
            _ if current % 2 == 0 => vec![line(current, true), line(current + 1, false)],
            _ => vec![line(current + 1, false), line(current, true)],
        }
    }
}

/// How far a line is sung: `words` has the end of each word with its start and length in milliseconds.
pub fn sung(words: &[(f64, u64, u64)], from: f64, now: u64) -> f64 {
    let (mut from, mut at) = (from, from);
    for (end, start, length) in words {
        if now < *start {
            break;
        }
        at = from + (end - from) * ((now - start) as f64 / (*length).max(1) as f64).min(1.);
        from = *end;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_follow_the_song() {
        let line = |time_ms, text: &str, more: Option<&str>| LyricLineDto { words: vec![], time_ms, text: text.into(), translation: more.map(Into::into), roman: Some("r".into()) };
        let lines = [line(1000, "a", Some("甲")), line(2000, "b", None), line(3000, "c", None)];
        let see = |mode, now, second| Sheet { lines: &lines, mode, title: "t", swap: false, second }.rows(now).into_iter().map(|r| (r.0, r.2)).collect::<Vec<_>>();
        let is = |all: &[(&str, bool)]| all.iter().map(|(t, on)| (t.to_string(), *on)).collect::<Vec<_>>();
        assert_eq!(see("double", 0, true), is(&[("a", false), ("b", false)]));
        assert_eq!(see("double", 1500, true), is(&[("a", true), ("b", false)]));
        assert_eq!(see("double", 2000, true), is(&[("c", false), ("b", true)]));
        assert_eq!(see("double", 9000, true), is(&[("c", true), ("", false)]));
        assert_eq!(see("single", 0, true), is(&[("t", true)]));
        assert_eq!(see("translation", 1000, true), is(&[("a", true), ("甲", false)]));
        assert_eq!(see("translation", 1000, false), is(&[("a", true), ("b", false)]));
        assert_eq!(see("translation", 2000, true), is(&[("b", true), ("r", false)]));
    }

    #[test]
    fn a_word_is_sung_bit_by_bit() {
        let words = [(40., 100, 100), (100., 300, 200)];
        assert_eq!([0, 150, 250, 400, 900].map(|now| sung(&words, 0., now)), [0., 20., 40., 70., 100.]);
    }

    #[test]
    fn the_buttons_face_the_middle_of_the_screen() {
        let at = |was, middle| bar_before(was, middle, 1000., 2000.);
        assert_eq!([1000., 1400., 1600., 2000.].map(|m| at(None, m)), [false, false, true, true]);
        assert_eq!([1000., 1450., 1550., 2000.].map(|m| at(Some(true), m)), [false, true, true, true]);
        assert_eq!([1000., 1450., 1550., 2000.].map(|m| at(Some(false), m)), [false, false, false, true]);
    }

    #[test]
    fn a_hint_comes_after_a_rest_and_the_next_at_once() {
        let start = Instant::now();
        let mut hover = Hover::default();
        let mut see = |over, ms| hover.see(over, start + Duration::from_millis(ms));
        assert_eq!([see(Some(1), 0), see(Some(1), 500), see(Some(1), 600)], [None, None, Some(1)]);
        assert_eq!([see(Some(2), 700), see(None, 800), see(Some(3), 1100)], [Some(2), None, Some(3)]);
        assert_eq!([see(None, 1200), see(Some(3), 1700), see(Some(3), 2400)], [None, None, Some(3)]);
        hover.hush();
        assert_eq!(hover.see(Some(3), start + Duration::from_secs(9)), None);
        assert_eq!(hover.see(Some(1), start + Duration::from_secs(10)), None);
        assert_eq!(hover.see(Some(1), start + Duration::from_secs(11)), Some(1));
    }

    #[test]
    fn a_hint_stays_on_the_screen() {
        let screen = [0., 0., 1000., 800.];
        let at = |button, upright, before| hint_place(button, (100., 20.), screen, upright, before, 5.);
        assert_eq!(at([500., 400., 530., 430.], false, true), (465., 375.));
        assert_eq!(at([500., 400., 530., 430.], false, false), (465., 435.));
        assert_eq!(at([500., 400., 530., 430.], true, true), (395., 405.));
        assert_eq!(at([500., 400., 530., 430.], true, false), (535., 405.));
        // At the edges.
        assert_eq!(at([0., 10., 30., 40.], false, true), (0., 45.));
        assert_eq!(at([970., 770., 1000., 800.], false, false), (900., 745.));
        assert_eq!(at([960., 0., 990., 10.], true, false), (855., 0.));
    }

    #[test]
    fn narrow_windows_keep_the_important_buttons() {
        assert_eq!(buttons(20, false).len(), 12);
        assert_eq!(buttons(5, true), [Button::Play, Button::Record, Button::Lock, Button::More, Button::Close]);
        assert_eq!(buttons(4, false), [Button::Play, Button::Lock, Button::More, Button::Close]);
    }
}
