//! Fonts: those of the system, and files the user brings along as plugins.
use serde::{Deserialize, Serialize};

/// A font of the computer the player runs on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FontDto {
    /// The name programs ask for.
    pub family: String,
    /// The name in the language of the system.
    pub name: String,
    /// Has Chinese characters.
    pub chinese: bool,
    /// Of a plugin, which can be removed. Empty for those of the system.
    #[serde(default)]
    pub plugin: String,
    /// One file with every weight.
    #[serde(default)]
    pub variable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum FontAction {
    /// The font of the player. Empty for the one of the theme.
    Use { family: String },
    /// A `.ttf`, `.otf` or `.ttc` file becomes a plugin and is used, unless `apply` is false.
    Import {
        path: String,
        #[serde(default = "yes")]
        apply: bool,
    },
}
fn yes() -> bool {
    true
}

/// A name that may stand in a style sheet and in the settings of a system.
pub fn is_font_name(name: &str) -> bool {
    !name.trim().is_empty() && name.chars().count() <= 100 && !name.contains(['"', '\\', ';', '{', '}', '<', '>', ',']) && !name.chars().any(char::is_control)
}
/// The names in a font file: the one programs ask for, the Chinese one if there is one, and the
/// name of the whole family where the first is only that of one weight.
#[derive(Debug, Clone, PartialEq)]
pub struct FontNames {
    pub family: String,
    pub name: String,
    pub wide: String,
    /// One file with every weight. Its own name is often that of the thinnest, so `family` is that of the whole.
    pub variable: bool,
}
pub fn font_names(file: &[u8]) -> Option<FontNames> {
    let two = |at: usize| Some(u16::from_be_bytes(file.get(at..at + 2)?.try_into().ok()?) as usize);
    let four = |at: usize| Some(u32::from_be_bytes(file.get(at..at + 4)?.try_into().ok()?) as usize);
    // A collection starts with the places of its fonts.
    let start = if file.get(..4)? == b"ttcf" { four(12)? } else { 0 };
    if ![&[0, 1, 0, 0][..], b"OTTO", b"true"].contains(&file.get(start..start + 4)?) {
        return None;
    }
    let rows = two(start + 4)?;
    let table = |name: &[u8]| (0..rows).map(|i| start + 12 + i * 16).find(|at| file.get(*at..at + 4) == Some(name));
    read(file.get(four(table(b"name")? + 8)?..)?, table(b"fvar").is_some())
}
/// The names in the `name` table of a font.
pub fn names_in(file: &[u8]) -> Option<FontNames> {
    read(file, false)
}
fn read(file: &[u8], variable: bool) -> Option<FontNames> {
    let two = |at: usize| Some(u16::from_be_bytes(file.get(at..at + 2)?.try_into().ok()?) as usize);
    let texts = two(4)?;
    let mut found: Vec<(usize, usize, String)> = Vec::new();
    for row in (0..two(2)?.min(2000)).map(|i| 6 + i * 12) {
        let (platform, language, kind) = (two(row)?, two(row + 4)?, two(row + 6)?);
        if ![1, 16].contains(&kind) || ![0, 1, 3].contains(&platform) {
            continue;
        }
        let from = texts + two(row + 10)?;
        let raw = file.get(from..from + two(row + 8)?)?;
        let text = if platform == 1 {
            if !raw.is_ascii() {
                continue;
            }
            String::from_utf8_lossy(raw).into_owned()
        } else {
            String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>())
        };
        // One language for all of the older kinds of names.
        found.push((kind, if platform == 3 { language } else { 0x409 }, text.trim().to_owned()));
    }
    found.retain(|(_, _, name)| is_font_name(name));
    let of = |kind: usize, languages: &[usize]| languages.iter().find_map(|l| found.iter().find(|f| f.0 == kind && f.1 == *l)).map(|f| f.2.clone());
    let family = of(1, &[0x409]).or_else(|| found.iter().find(|f| f.0 == 1).map(|f| f.2.clone()))?;
    let wide = of(16, &[0x409]).unwrap_or_else(|| family.clone());
    if variable {
        let name = of(16, &[0x804, 0x404, 0xC04]).unwrap_or_else(|| wide.clone());
        return Some(FontNames { family: wide.clone(), name, wide, variable });
    }
    let name = of(1, &[0x804, 0x404, 0xC04]).or_else(|| of(16, &[0x804, 0x404])).unwrap_or_else(|| family.clone());
    Some(FontNames { family, name, wide, variable })
}
/// `Family` in front of the fonts of a theme, which have what it lacks.
pub fn font_list(first: &[&str], rest: &str) -> String {
    let mut all: Vec<String> = Vec::new();
    for name in first.iter().filter(|n| is_font_name(n)) {
        let name = format!("\"{name}\"");
        if !all.contains(&name) {
            all.push(name);
        }
    }
    all.push(rest.into());
    all.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font(names: &[(u16, u16, u16, &str)]) -> Vec<u8> {
        let (mut rows, mut texts) = (Vec::new(), Vec::new());
        for (platform, language, kind, text) in names {
            let raw: Vec<u8> = if *platform == 1 { text.bytes().collect() } else { text.encode_utf16().flat_map(u16::to_be_bytes).collect() };
            for v in [*platform, 1, *language, *kind, raw.len() as u16, texts.len() as u16] {
                rows.extend(v.to_be_bytes());
            }
            texts.extend(raw);
        }
        let mut file = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        file.extend(b"name");
        for v in [0u32, 28, 0] {
            file.extend(v.to_be_bytes());
        }
        for v in [0, names.len() as u16, 6 + rows.len() as u16] {
            file.extend(v.to_be_bytes());
        }
        file.extend(rows);
        file.extend(texts);
        file
    }
    #[test]
    fn reads_the_names_of_a_font() {
        let names = font_names(&font(&[(1, 0, 1, "Wen Kai Light"), (3, 0x409, 1, "Wen Kai Light"), (3, 0x804, 1, "文楷 细"), (3, 0x409, 16, "Wen Kai"), (3, 0x409, 4, "x")])).unwrap();
        assert_eq!(names, FontNames { family: "Wen Kai Light".into(), name: "文楷 细".into(), wide: "Wen Kai".into(), variable: false });
        // One file with every weight goes by the name of the whole.
        let mut every = font(&[(3, 0x409, 1, "Noto Thin"), (3, 0x804, 1, "思源 细"), (3, 0x409, 16, "Noto"), (3, 0x804, 16, "思源")]);
        every[5] = 2;
        every.splice(28..28, *b"fvar\0\0\0\0\0\0\0\0\0\0\0\0");
        every[23] += 16;
        assert_eq!(font_names(&every).unwrap(), FontNames { family: "Noto".into(), name: "思源".into(), wide: "Noto".into(), variable: true });
        let plain = font_names(&font(&[(1, 0, 1, "Mono")])).unwrap();
        assert_eq!((plain.family.as_str(), plain.name.as_str(), plain.wide.as_str()), ("Mono", "Mono", "Mono"));
        // Names that would break out of a style sheet, other files, and files that end early.
        assert_eq!(font_names(&font(&[(3, 0x409, 1, "a\";}b")])), None);
        assert_eq!(font_names(b"wOF2 something else that is long enough"), None);
        let whole = font(&[(3, 0x409, 1, "Mono")]);
        for n in 0..whole.len() {
            assert!(font_names(&whole[..n]).is_none());
        }
    }
    #[test]
    fn stands_in_front_of_the_theme() {
        assert_eq!(font_list(&["A B", "A B", "a;b"], "Inter, sans-serif"), "\"A B\", Inter, sans-serif");
        assert_eq!(font_list(&[], "Inter"), "Inter");
    }
}
