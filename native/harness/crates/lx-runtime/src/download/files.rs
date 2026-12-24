//! Where a song is written and what the file is called. Follows the original.
use crate::library::{Song, Source};
use std::path::{Path, PathBuf};

const LONGEST_NAME: usize = 150;
const LONGEST_SINGERS: usize = 50;

/// Counts like the original: UTF-16 units.
fn cut(text: &str, most: usize) -> String {
    let mut left = most;
    text.chars()
        .take_while(|c| {
            let fits = c.len_utf16() <= left;
            left = left.saturating_sub(c.len_utf16());
            fits
        })
        .collect()
}
/// Without the characters Windows does not take in names, and without the names it keeps for itself.
pub(super) fn clean(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control() && !r##"\/:*?#"<>|"##.contains(*c)).collect();
    let name = name.trim().trim_end_matches(['.', ' ']);
    let device = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let reserved = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || device.len() == 4 && (device.starts_with("COM") || device.starts_with("LPT")) && device.ends_with(|c: char| c.is_ascii_digit());
    match name {
        "" => "未命名".into(),
        _ if reserved => format!("_{name}"),
        _ => name.into(),
    }
}
/// What a file is named after.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct About<'a> {
    pub title: &'a str,
    pub singers: &'a str,
    pub album: &'a str,
    pub platform: &'a str,
    pub quality: &'a str,
}
impl<'a> About<'a> {
    pub fn new(song: &'a Song, quality: &str) -> Self {
        let platform = match &song.source {
            Source::Online(info) => match info["source"].as_str().unwrap_or_default() {
                "wy" => "网易云音乐",
                "tx" => "QQ音乐",
                "kg" => "酷狗音乐",
                "kw" => "酷我音乐",
                "mg" => "咪咕音乐",
                "bili" => "哔哩哔哩",
                "qs" => "汽水音乐",
                other => crate::bus::platform(other).map_or("", |p| p.name),
            },
            _ => "",
        };
        Self { title: &song.name, singers: &song.artist, album: &song.album, platform, quality: crate::quality::short(quality) }
    }
}
/// `pattern` is any text with 歌名, 歌手, 专辑, 平台 and 音质 in it.
pub(super) fn stem(pattern: &str, song: About<'_>) -> String {
    let mut short = String::new();
    if song.singers.encode_utf16().count() <= LONGEST_SINGERS {
        short.push_str(song.singers);
    } else {
        for name in song.singers.split('、') {
            if short.is_empty() {
                short.push_str(name);
            } else if short.encode_utf16().count() + name.encode_utf16().count() > LONGEST_SINGERS {
                break;
            } else {
                short.push('、');
                short.push_str(name);
            }
        }
    }
    let words = [("歌名", song.title), ("歌手", &short), ("专辑", song.album), ("專輯", song.album), ("平台", song.platform), ("音质", song.quality), ("音質", song.quality)];
    // One pass, so that a song called 歌名 stays what it is.
    let mut out = String::new();
    let mut rest = pattern;
    // Nothing is left hanging around a word that says nothing for this song.
    let mut missing = false;
    while let Some(c) = rest.chars().next() {
        if let Some((next, value)) = words.iter().find_map(|(word, value)| Some((rest.strip_prefix(word)?, *value))) {
            missing |= value.trim().is_empty();
            out.push_str(if value.trim().is_empty() { GAP } else { value });
            rest = next;
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    if missing {
        for around in ["()", "[]", "（）", "【】", "「」"] {
            let mut ends = around.chars();
            let (open, close) = (ends.next().unwrap(), ends.next().unwrap());
            out = out.replace(&format!("{open}{GAP}{close}"), GAP);
        }
        for between in [" - ", "-", "_"] {
            out = out.replace(&format!("{between}{GAP}"), "");
            if let Some(rest) = out.strip_prefix(GAP).and_then(|r| r.strip_prefix(between)) {
                out = rest.into();
            }
        }
        out = out.replace(GAP, "").split_whitespace().collect::<Vec<_>>().join(" ");
    }
    clean(&cut(out.trim().trim_matches('-'), LONGEST_NAME))
}
const GAP: &str = "\u{0}";
/// What a file would be called, for the settings.
pub fn example(pattern: &str) -> String {
    stem(pattern, About { title: "晴天", singers: "周杰伦", album: "叶惠美", platform: "QQ音乐", quality: "无损" }) + ".flac"
}
pub(super) fn folder(base: &Path, list: &str, by_list: bool) -> PathBuf {
    if by_list {
        base.join(clean(&cut(if list.is_empty() { "试听列表" } else { list }, LONGEST_NAME)))
    } else {
        base.to_owned()
    }
}
/// The kind of file a level of quality comes in.
pub(super) fn ext(quality: &str) -> &'static str {
    match quality {
        "ape" => "ape",
        "wav" => "wav",
        "flac" | "flac24bit" | "hires" | "atmos" | "atmos_plus" | "master" => "flac",
        _ => "mp3",
    }
}
pub(super) fn is_there(path: &Path) -> bool {
    path.metadata().is_ok_and(|m| m.is_file() && m.len() > 100)
}

#[test]
fn names() {
    let stem = |pattern: &str, title: &str, singers: &str| stem(pattern, About { title, singers, ..Default::default() });
    assert_eq!(stem("歌名 - 歌手", "晴天", "周杰伦"), "晴天 - 周杰伦");
    assert_eq!(stem("歌手 - 歌名", "a/b:c?", ""), "abc");
    assert_eq!(stem("歌名", "歌手", "x"), "歌手");
    assert_eq!(stem("歌名 - 歌手", "S.O.S.", ""), "S.O.S");
    assert_eq!(stem("歌名", "con", ""), "_con");
    assert_eq!(stem("歌名", "???", ""), "未命名");
    let many = vec!["一二三四五六七八九十"; 9].join("、");
    assert_eq!(stem("歌手", "", &many).chars().filter(|c| *c == '、').count(), 3);
    assert_eq!(stem("歌名", &"长".repeat(400), "").chars().count(), 150);
    assert_eq!(folder(Path::new("d"), "..\\a", true), Path::new("d").join("..a"));
    assert_eq!(folder(Path::new("d"), "..", true), Path::new("d").join("未命名"));
}
#[test]
fn names_with_more_words() {
    assert_eq!(example("歌手 - 专辑 - 歌名 [音质]"), "周杰伦 - 叶惠美 - 晴天 [无损].flac");
    assert_eq!(example("平台_歌名"), "QQ音乐_晴天.flac");
    let song = About { title: "专辑", singers: "甲", ..Default::default() };
    assert_eq!(stem("歌手 - 专辑 - 歌名 [音质]", song), "甲 - 专辑");
    assert_eq!(stem("歌名_专辑_歌手（平台）", song), "专辑_甲");
}
