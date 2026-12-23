//! Lyrics as the container Folia reads: `[awlrc:lrc:B64,tlrc:B64,rlrc:B64,awlrc:B64]`. Everything is
//! written anew from the parsed lines, so Folia shows exactly what this player shows.
use crate::media::Media;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::fmt::Write;

pub struct Word<'a> {
    /// Milliseconds after the start of the line.
    pub start: u64,
    pub duration: u64,
    pub text: &'a str,
}
pub struct Verse<'a> {
    pub time: u64,
    pub text: &'a str,
    pub translation: &'a str,
    pub roman: &'a str,
    pub words: Vec<Word<'a>>,
}

fn stamp(ms: u64) -> String {
    format!("[{:02}:{:02}.{:03}]", ms / 60000, ms / 1000 % 60, ms % 1000)
}
/// `<` starts a word mark, so it may not appear in the text.
fn clean(text: &str) -> String {
    text.replace(['\r', '\n'], " ").replace('<', "‹")
}
/// `offset` shifts the lyrics earlier when positive. `None` when there is nothing to show.
pub fn compose<'a>(verses: impl Iterator<Item = Verse<'a>>, offset: i64) -> Option<String> {
    let mut tracks: [String; 4] = Default::default();
    for v in verses {
        let text = clean(v.text);
        if text.trim().is_empty() {
            continue;
        }
        let start = v.time.saturating_add_signed(-offset);
        let mark = stamp(start);
        for (track, line) in tracks.iter_mut().zip([text.as_str(), &clean(v.translation), &clean(v.roman)]) {
            if !line.trim().is_empty() {
                let _ = writeln!(track, "{mark}{}", line.trim());
            }
        }
        if !v.words.is_empty() {
            let _ = write!(tracks[3], "{mark}");
            for w in &v.words {
                let _ = write!(tracks[3], "<{},{}>{}", w.start, w.duration.max(1), clean(w.text));
            }
            tracks[3].push('\n');
        }
    }
    if tracks[0].is_empty() {
        return None;
    }
    let parts = ["lrc", "tlrc", "rlrc", "awlrc"].iter().zip(&tracks).filter(|(_, t)| !t.is_empty());
    let parts = parts.map(|(name, t)| format!("{name}:{}", STANDARD.encode(t.trim_end())));
    Some(format!("[awlrc:{}]", parts.collect::<Vec<_>>().join(",")))
}
pub(super) fn of(media: &Media) -> Option<String> {
    let lines = media.lines.iter().zip(&media.extra).map(|((time, text), extra)| Verse {
        time: *time,
        text,
        translation: &extra.translation,
        roman: &extra.roman,
        words: extra.words.iter().map(|w| Word { start: w.start, duration: w.duration, text: &text[w.from..w.to] }).collect(),
    });
    compose(lines, 0)
}

#[test]
fn container_keeps_all_tracks() {
    let words = vec![Word { start: 0, duration: 300, text: "a<" }, Word { start: 300, duration: 0, text: "b" }];
    let verses = [
        Verse { time: 163970, text: "a<b", translation: "译", roman: "", words },
        Verse { time: 100, text: " ", translation: "x", roman: "", words: vec![] },
    ];
    let text = compose(verses.into_iter(), 500).unwrap();
    let track = |name: &str| {
        let part = text.trim_start_matches("[awlrc:").trim_end_matches(']').split(',').find_map(|p| p.strip_prefix(name));
        part.map(|p| String::from_utf8(STANDARD.decode(p).unwrap()).unwrap())
    };
    assert_eq!(track("lrc:").unwrap(), "[02:43.470]a‹b");
    assert_eq!(track("tlrc:").unwrap(), "[02:43.470]译");
    assert_eq!(track("rlrc:"), None);
    assert_eq!(track("awlrc:").unwrap(), "[02:43.470]<0,300>a‹<300,1>b");
    assert!(compose(std::iter::empty(), 0).is_none());
}
