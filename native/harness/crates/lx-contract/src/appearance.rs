//! Themes: complete ones name every colour, simple ones only an accent and the rest follows.
use crate::{parse_hex_rgb, ThemeTokens};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ThemeCardDto {
    pub id: String,
    pub name: String,
    pub dark: bool,
    /// For the small picture of it.
    pub canvas: String,
    pub sidebar: String,
    pub accent: String,
    /// Has a picture behind the window.
    pub picture: bool,
    /// Made by the user, so it can be changed and removed.
    pub own: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceDto {
    /// The theme in use.
    pub active: String,
    /// Light and dark change with the system.
    pub follow: bool,
    /// The themes for the two.
    pub light: String,
    pub dark: String,
    /// A browser follows its own system with these.
    pub light_theme: ThemeTokens,
    pub dark_theme: ThemeTokens,
    pub themes: Arc<Vec<ThemeCardDto>>,
    /// Fonts that came as plugins. A page loads them from `/api/font?id=`.
    pub fonts: Vec<crate::FontDto>,
    /// The settings of the theme in use, for the editor. Empty when it is not the user's own.
    pub edited: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum AppearanceAction {
    /// While following the system this is the choice for its own half, light or dark.
    Use { id: String },
    Follow { on: bool },
    /// A new theme that starts as a copy of the one in use.
    New {
        #[serde(default)]
        name: String,
    },
    /// Changes the user's own theme in use. `null` takes a colour back to what follows from the others.
    /// `accent`, `dark`, `tint` (0-100), `dim` (0-100), `bg_canvas`, `bg_sidebar`, `text_primary`, …
    Edit { theme: Value },
    Rename { name: String },
    /// A picture behind the window, from a file on this computer. Empty removes it.
    Picture { path: String },
    Remove { id: String },
    /// What the system uses at the moment. Sent by the window.
    #[serde(skip)]
    System { dark: bool },
}

/// Kinds of files that can move behind the window. The first two are pictures with several frames.
pub const MOVING: [(&str, &str); 6] = [("gif", "image/gif"), ("webp", "image/webp"), ("mp4", "video/mp4"), ("m4v", "video/mp4"), ("mov", "video/quicktime"), ("webm", "video/webm")];
/// The ending and the type of a background that may move.
pub fn moving(picture: &str) -> Option<(&'static str, &'static str)> {
    let ending = picture.rsplit_once('.')?.1.to_ascii_lowercase();
    MOVING.into_iter().find(|m| m.0 == ending)
}

/// The colours of the lyrics page, named as in `LayoutTokens`. A theme of the user's own can bring them along.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LyricLook {
    pub lyric_back: String,
    pub lyric_ink: String,
    pub lyric_clear: u32,
    pub lyric_blur: u32,
}
impl Default for LyricLook {
    fn default() -> Self {
        crate::LayoutTokens::default().lyric_look()
    }
}
/// Whether a change of the layout is about one of them.
pub fn is_lyric_look(key: &str) -> bool {
    ["lyric_back", "lyric_ink", "lyric_clear", "lyric_blur"].contains(&key)
}

type Rgb = (u8, u8, u8);
fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2)
}
/// `part` of `with` in `base`, both `#RRGGBB`.
pub fn mix(base: &str, with: &str, part: f32) -> String {
    let (a, b) = (parse_hex_rgb(base), parse_hex_rgb(with));
    let one = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * part.clamp(0., 1.)).round() as u8;
    hex((one(a.0, b.0), one(a.1, b.1), one(a.2, b.2)))
}
/// Hue from 0 to 360, saturation and brightness from 0 to 1.
pub fn to_hsv(c: &str) -> [f32; 3] {
    let (r, g, b) = parse_hex_rgb(c);
    let [r, g, b] = [r, g, b].map(|v| v as f32 / 255.);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let d = most - least;
    let hue = if d == 0. { 0. } else if most == r { (g - b) / d } else if most == g { (b - r) / d + 2. } else { (r - g) / d + 4. };
    [(hue * 60.).rem_euclid(360.), if most == 0. { 0. } else { d / most }, most]
}
pub fn from_hsv([h, s, v]: [f32; 3]) -> String {
    let one = |n: f32| {
        let k = (n + h / 60.).rem_euclid(6.);
        ((v - v * s * k.min(4. - k).clamp(0., 1.)) * 255.).round() as u8
    };
    hex((one(5.), one(3.), one(1.)))
}
/// A colour as people write it: with or without `#`, short or long.
pub fn read_hex(text: &str) -> Option<String> {
    let digits = text.trim().trim_start_matches(['#', '＃']);
    let long: String = if digits.len() == 3 { digits.chars().flat_map(|c| [c, c]).collect() } else { digits.into() };
    let color = format!("#{}", long.to_ascii_uppercase());
    is_hex(&color).then_some(color)
}
/// The middle colour of a picture.
pub fn middle(art: &crate::Artwork) -> String {
    let step = (art.bgra.len() / 4 / 4096).max(1);
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for p in art.bgra.chunks_exact(4).step_by(step) {
        (0..3).for_each(|i| sum[i] += p[i] as u64);
        n += 1;
    }
    let [b, g, r] = sum.map(|v| (v / n.max(1)) as u8);
    hex((r, g, b))
}
#[test]
fn colours_come_back_from_their_parts() {
    for c in ["#353535", "#253661", "#FF0000", "#00FF7F", "#123456", "#FFFFFF", "#000000", "#FF00FE", "#F85839"] {
        assert_eq!(from_hsv(to_hsv(c)), c);
    }
    assert_eq!(to_hsv("#253661").map(|v| v.round()), [223., 1., 0.]);
    for (text, want) in [("353535", Some("#353535")), (" #abc ", Some("#AABBCC")), ("＃f0f0f0", Some("#F0F0F0")), ("12345", None), ("red", None), ("", None), ("中文字", None)] {
        assert_eq!(read_hex(text).as_deref(), want, "{text}");
    }
    let half = crate::Artwork { width: 2, height: 1, bgra: vec![0, 0, 0, 255, 200, 100, 50, 255] };
    assert_eq!(middle(&half), "#193264");
}
fn light(c: &str) -> f32 {
    let one = |v: u8| {
        let v = v as f32 / 255.;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let c = parse_hex_rgb(c);
    0.2126 * one(c.0) + 0.7152 * one(c.1) + 0.0722 * one(c.2)
}
/// How well two colours can be told apart, 1 to 21.
pub fn contrast(a: &str, b: &str) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}
/// The colour, moved towards black or white until it stands out against `on`.
fn readable(color: &str, on: &str, least: f32) -> String {
    let end = if light(on) > 0.4 { "#000000" } else { "#FFFFFF" };
    (0..20).map(|i| mix(color, end, i as f32 * 0.05)).find(|c| contrast(c, on) >= least).unwrap_or_else(|| end.into())
}
pub(crate) fn is_hex(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}
fn is_color(v: &Value) -> bool {
    v.as_str().is_some_and(is_hex)
}
/// The colour that stands out in a picture. Greys count little, near black and near white less.
pub fn dominant(art: &crate::Artwork) -> [f32; 3] {
    let mut bins = [(0f32, [0f32; 3]); 64];
    let step = (art.bgra.len() / 4 / 4096).max(1);
    for p in art.bgra.chunks_exact(4).step_by(step) {
        let c = [p[2] as f32, p[1] as f32, p[0] as f32];
        let (hi, lo) = (c.iter().copied().fold(0., f32::max), c.iter().copied().fold(255., f32::min));
        let weight = 0.04 + (hi - lo) / 255. * (hi / 255.);
        let bin = &mut bins[(p[2] >> 6) as usize * 16 + (p[1] >> 6) as usize * 4 + (p[0] >> 6) as usize];
        bin.0 += weight;
        for i in 0..3 {
            bin.1[i] += c[i] * weight;
        }
    }
    let (weight, sum) = bins.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or_default();
    sum.map(|v| v / weight.max(0.001))
}
/// White or nearly black: the one that stands out more on this colour. `lyricInk` in `pages.js` does the same.
pub fn ink_on(color: &str) -> &'static str {
    if contrast(color, "#FFFFFF") > contrast(color, "#1B1B1F") { "#FFFFFF" } else { "#1B1B1F" }
}
/// The colour a cover gives the top of a page, first for dark themes and then for light ones: never so bright,
/// or so dark, that the text on it is hard to read.
pub fn tones(art: &crate::Artwork) -> [String; 2] {
    let c = dominant(art);
    let bright = c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
    let one = |f: &dyn Fn(f32) -> f32| {
        let v = c.map(|v| f(v).round().clamp(0., 255.) as u8);
        hex((v[0], v[1], v[2]))
    };
    let part = ((214. - bright) / (255. - bright).max(1.)).clamp(0., 1.);
    // Green and yellow are brighter than they are counted here, so the weaker words are tried on it.
    let calm = |base: &str, tone: String, end: &str, words: &str, least: f32| {
        (0..20).map(|i| mix(&tone, end, i as f32 * 0.05)).find(|t| contrast(&mix(base, t, 0.6), words) >= least).unwrap_or_else(|| end.into())
    };
    [
        calm("#1C1C1E", one(&|v| v * 88. / bright.max(88.)), "#000000", "#BEBEC6", 4.5),
        calm("#FFFFFF", one(&|v| v + (255. - v) * part), "#FFFFFF", "#6E6E73", 3.5),
    ]
}
const COLORS: [&str; 12] = [
    "bg_canvas", "bg_sidebar", "bg_surface", "bg_surface_hover", "bg_footer", "border", "text_primary", "text_secondary", "text_muted", "accent", "accent_soft", "accent_text",
];

/// The colours that follow from an accent. `tint` is how much of it the greys take on.
fn derived(dark: bool, accent: &str, tint: f32, own: impl Fn(&str) -> Option<String>) -> ThemeTokens {
    let grey = |key: &str, base: &str, most: f32| own(key).unwrap_or_else(|| mix(base, accent, most * tint));
    let canvas = grey("bg_canvas", if dark { "#1C1C1E" } else { "#FFFFFF" }, if dark { 0.10 } else { 0.03 });
    let text = own("text_primary").unwrap_or_else(|| if dark { "#FFFFFF" } else { "#1D1D1F" }.into());
    let (sidebar, surface, hover, footer, border) = if dark {
        ("#242426", "#2C2C2E", "#3A3A3C", "#28282B", "#38383A")
    } else {
        ("#F5F5F7", "#FBFBFD", "#ECECEE", "#F9F9FB", "#E5E5EA")
    };
    // A background of the user's own takes the other surfaces along.
    let near = |key: &str, base: &str, most: f32, step: f32| match (own(key), own("bg_canvas")) {
        (Some(c), _) => c,
        (None, Some(canvas)) => mix(&canvas, &text, step),
        _ => mix(base, accent, most * tint),
    };
    let accent = readable(accent, &canvas, 3.);
    let quiet = |key: &str, part: f32, least: f32| own(key).unwrap_or_else(|| readable(&mix(&text, &canvas, part), &canvas, least));
    ThemeTokens {
        dark,
        bg_sidebar: near("bg_sidebar", sidebar, if dark { 0.12 } else { 0.14 }, 0.04),
        bg_surface: near("bg_surface", surface, if dark { 0.14 } else { 0.05 }, if dark { 0.08 } else { 0.02 }),
        bg_surface_hover: near("bg_surface_hover", hover, 0.18, 0.12),
        bg_footer: near("bg_footer", footer, if dark { 0.12 } else { 0.06 }, 0.05),
        border: near("border", border, 0.18, 0.14),
        text_secondary: quiet("text_secondary", if dark { 0.28 } else { 0.34 }, 4.5),
        text_muted: quiet("text_muted", if dark { 0.40 } else { 0.46 }, 3.8),
        accent_soft: own("accent_soft").unwrap_or_else(|| mix(&canvas, &accent, if dark { 0.2 } else { 0.12 })),
        accent_text: own("accent_text").unwrap_or_else(|| if contrast(&accent, "#FFFFFF") >= 2.8 { "#FFFFFF" } else { "#1D1D1F" }.into()),
        accent,
        bg_canvas: canvas,
        text_primary: text,
        ..Default::default()
    }
}
/// The theme a plugin describes. Without `text_muted` and the like it is a simple one.
pub fn theme_of(config: &Value) -> Option<ThemeTokens> {
    let all = config.as_object()?;
    // Files are written by hand too. What cannot be read there leaves the lyrics page to the layout.
    let lyric = all.get("lyric").filter(|l| l.is_object()).and_then(|l| serde_json::from_value::<LyricLook>(l.clone()).ok());
    if COLORS.iter().all(|c| all.contains_key(*c)) {
        let mut all = all.clone();
        all.remove("lyric");
        return serde_json::from_value(Value::Object(all)).ok().map(|theme| ThemeTokens { lyric, ..theme });
    }
    let own = |key: &str| all.get(key).filter(|v| is_color(v)).and_then(|v| v.as_str()).map(str::to_uppercase);
    let dark = all.get("dark").and_then(Value::as_bool).unwrap_or(true);
    let tint = all.get("tint").and_then(Value::as_f64).unwrap_or(40.).clamp(0., 100.) as f32 / 100.;
    let mut theme = derived(dark, &own("accent").unwrap_or_else(|| "#F34462".into()), tint, own);
    if let Some(font) = all.get("font_family").and_then(Value::as_str).filter(|f| !f.is_empty()) {
        theme.font_family = font.into();
    }
    if let Some(radius) = all.get("radius_px").and_then(Value::as_u64) {
        theme.radius_px = radius.min(24) as u32;
    }
    theme.picture = all.get("picture").and_then(Value::as_str).unwrap_or_default().into();
    theme.dim = all.get("dim").and_then(Value::as_u64).unwrap_or(80).min(100) as u8;
    theme.lyric = lyric;
    Some(theme)
}
/// Replaces some settings of a simple theme.
pub fn edit_theme(config: &mut Value, changes: &Value) -> Result<(), String> {
    let changes = changes.as_object().ok_or("主题设置格式无效")?;
    let mut new = config.as_object().cloned().unwrap_or_default();
    for (key, value) in changes {
        let fine = match key.as_str() {
            _ if value.is_null() => key != "accent" && key != "dark",
            "dark" => value.is_boolean(),
            "lyric" => value.as_object().is_some_and(|all| all.iter().all(|(key, v)| match key.as_str() {
                "lyric_back" | "lyric_ink" => v == "" || is_color(v),
                key => is_lyric_look(key) && v.as_u64().is_some_and(|n| n <= 100),
            })),
            "tint" | "dim" => value.as_u64().is_some_and(|n| n <= 100),
            "radius_px" => value.as_u64().is_some_and(|n| n <= 24),
            "font_family" => value.as_str().is_some_and(|s| s.len() < 300 && !s.contains([';', '{', '}'])),
            key if COLORS.contains(&key) => is_color(value),
            _ => return Err(format!("主题没有「{key}」这个设置")),
        };
        if !fine {
            return Err(format!("「{key}」的值无效"));
        }
        if value.is_null() {
            new.remove(key);
        } else {
            new.insert(key.clone(), value.clone());
        }
    }
    *config = Value::Object(new);
    Ok(())
}
/// The few settings a copy starts with. The greys follow from the accent again.
pub fn simple(theme: &ThemeTokens, config: &Value) -> Value {
    let mut all = serde_json::json!({ "dark": theme.dark, "accent": theme.accent, "tint": 0 });
    for key in ["accent", "tint", "picture", "dim", "font_family", "lyric", "bg_canvas", "bg_sidebar", "text_primary"] {
        // A complete theme names all of them, which would leave nothing to follow.
        let complete = config.get("text_muted").is_some() && matches!(key, "bg_canvas" | "bg_sidebar" | "text_primary");
        if let Some(value) = config.get(key).filter(|_| !complete) {
            all[key] = value.clone();
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_can_be_read_on_every_colour() {
        for r in (0..=255).step_by(17) {
            for g in (0..=255).step_by(17) {
                for b in (0..=255).step_by(17) {
                    let color = format!("#{r:02X}{g:02X}{b:02X}");
                    assert!(contrast(&color, ink_on(&color)) >= 4., "{color}");
                }
            }
        }
    }
    #[test]
    fn covers_give_a_colour_text_can_be_read_on() {
        let steps = || (0..=255u8).step_by(51);
        for c in steps().flat_map(|r| steps().flat_map(move |g| steps().map(move |b| [r, g, b]))).chain([[250, 240, 40], [10, 10, 60], [200, 30, 40], [90, 160, 220]]) {
            let bgra = [c[2], c[1], c[0], 255].repeat(64);
            let [dark, light] = tones(&crate::Artwork { width: 8, height: 8, bgra });
            // As strong as the look with covers draws it.
            assert!(contrast(&mix("#1C1C1E", &dark, 0.6), "#BEBEC6") >= 4.5, "{c:?} {dark}");
            assert!(contrast(&mix("#FFFFFF", &light, 0.6), "#6E6E73") >= 3.5, "{c:?} {light}");
        }
    }
    use serde_json::json;

    #[test]
    fn everything_stays_readable() {
        for accent in ["#000000", "#FFFFFF", "#F5AB35", "#F1828D", "#39654C", "#9EBE99", "#4F62D0", "#FFFF00", "#0000FF"] {
            for (dark, tint) in [(true, 0), (true, 100), (false, 0), (false, 100)] {
                let t = theme_of(&json!({ "dark": dark, "accent": accent, "tint": tint })).unwrap();
                for (on, color, least) in [
                    (&t.bg_canvas, &t.text_primary, 10.), (&t.bg_sidebar, &t.text_primary, 8.), (&t.bg_canvas, &t.text_secondary, 4.5), (&t.bg_canvas, &t.text_muted, 3.5),
                    (&t.bg_canvas, &t.accent, 3.), (&t.accent, &t.accent_text, 2.7), (&t.bg_surface, &t.text_secondary, 3.8),
                ] {
                    let got = contrast(on, color);
                    assert!(got >= least, "{accent} {dark} {tint}: {color} on {on} {got}");
                }
            }
        }
    }
    #[test]
    fn a_theme_is_changed_step_by_step() {
        let mut all = json!({ "dark": false, "accent": "#4DAF7C" });
        edit_theme(&mut all, &json!({ "bg_canvas": "#102030", "text_primary": "#ffffff", "dark": true, "tint": 10 })).unwrap();
        let t = theme_of(&all).unwrap();
        assert_eq!((t.bg_canvas.as_str(), t.text_primary.as_str(), t.dark), ("#102030", "#FFFFFF", true));
        assert!(contrast(&t.bg_sidebar, &t.bg_canvas) < 1.3);
        edit_theme(&mut all, &json!({ "bg_canvas": null })).unwrap();
        assert_ne!(theme_of(&all).unwrap().bg_canvas, "#102030");
        for bad in [json!({ "accent": "red" }), json!({ "accent": null }), json!({ "tint": 101 }), json!({ "what": 1 }), json!([]), json!({ "font_family": "a;}b" }), json!({ "picture": "../x" })] {
            assert!(edit_theme(&mut all, &bad).is_err(), "{bad}");
        }
        // The lyrics page can come along. Nonsense in a file does not take the theme away.
        let look = json!({ "lyric_back": "#102030", "lyric_ink": "", "lyric_clear": 30, "lyric_blur": 0 });
        edit_theme(&mut all, &json!({ "lyric": look })).unwrap();
        assert_eq!(serde_json::to_value(theme_of(&all).unwrap().lyric).unwrap(), look);
        assert_eq!(simple(&theme_of(&all).unwrap(), &all)["lyric"], look);
        for bad in [json!({ "lyric": { "lyric_back": "red" } }), json!({ "lyric": { "lyric_blur": 101 } }), json!({ "lyric": { "font_size": 15 } }), json!({ "lyric": 1 })] {
            assert!(edit_theme(&mut all, &bad).is_err(), "{bad}");
        }
        edit_theme(&mut all, &json!({ "lyric": null })).unwrap();
        assert_eq!(theme_of(&all).unwrap().lyric, None);
        let mut by_hand = serde_json::to_value(ThemeTokens::default()).unwrap();
        for (lyric, want) in [(json!({ "lyric_back": 5 }), None), (json!({ "lyric_back": "#102030" }), Some(LyricLook { lyric_back: "#102030".into(), ..Default::default() }))] {
            by_hand["lyric"] = lyric;
            assert_eq!(theme_of(&by_hand).unwrap(), ThemeTokens { lyric: want, ..Default::default() });
        }
        let complete = serde_json::to_value(ThemeTokens::default()).unwrap();
        assert_eq!(theme_of(&complete).unwrap(), ThemeTokens::default());
        assert_eq!(simple(&ThemeTokens::default(), &complete)["bg_canvas"], Value::Null);
    }
}
