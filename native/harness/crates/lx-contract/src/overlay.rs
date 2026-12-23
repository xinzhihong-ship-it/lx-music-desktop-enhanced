//! What the lyrics above the desktop and the lyrics island show, for every shell that has windows:
//! which texts, which buttons and how they look. Each shell opens the windows and draws by itself.
use crate::LyricLineDto;

pub const MODES: [(&str, &str); 6] = [("single", "单行"), ("double", "双行"), ("translation", "翻译"), ("flow", "流动"), ("steps", "阶梯"), ("tilt", "倾诉")];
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
    Mode,
    Smaller,
    Larger,
    Color,
    Turn,
    Lock,
    More,
    Close,
}
/// The buttons that fit side by side. Narrow windows leave out what the menu has as well.
pub fn buttons(room: usize) -> Vec<Button> {
    use Button::*;
    let mut all = vec![Prev, Play, Next, Mode, Smaller, Larger, Color, Turn, Lock, More, Close];
    for spare in [Turn, Prev, Next, Color, Mode, Smaller, Larger] {
        if all.len() > room {
            all.retain(|b| *b != spare);
        }
    }
    all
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
    fn narrow_windows_keep_the_important_buttons() {
        assert_eq!(buttons(20).len(), 11);
        assert_eq!(buttons(4), [Button::Play, Button::Lock, Button::More, Button::Close]);
    }
}
