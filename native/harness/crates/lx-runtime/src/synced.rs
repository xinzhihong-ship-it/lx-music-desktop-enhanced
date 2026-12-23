use crate::media::{raw_lines, Media};

#[derive(Debug, Default)]
pub struct Line {
    pub translation: String,
    pub roman: String,
    pub words: Vec<Word>,
}
#[derive(Debug)]
pub struct Word {
    pub start: u64,
    pub duration: u64,
    pub from: usize,
    pub to: usize,
}
fn words(s: &str) -> Option<(String, Vec<Word>)> {
    let mut text = String::new();
    let mut timed = Vec::new();
    let mut rest = s;
    while !rest.is_empty() {
        let (tag, tail) = rest.strip_prefix('<')?.split_once('>')?;
        let (ms, length) = tag.split_once(',')?;
        let start = ms.parse::<u32>().ok()? as u64;
        let duration = length.parse::<u32>().ok()?.max(1) as u64;
        let end = tail.find('<').unwrap_or(tail.len());
        let from = text.len();
        text.push_str(&tail[..end]);
        if from != text.len() {
            timed.push(Word {
                start,
                duration,
                from,
                to: text.len(),
            })
        }
        rest = &tail[end..];
    }
    if timed.is_empty() || timed.windows(2).any(|t| t[0].start > t[1].start) {
        return None;
    }
    Some((text, timed))
}
fn attach(info: &mut Media, extra: &str, roman: bool) {
    for (ms, text) in raw_lines(extra).0 {
        if text == "//" {
            continue;
        }
        let index = info.lines.partition_point(|(t, _)| *t < ms);
        let Some((i, gap)) = [index.saturating_sub(1), index]
            .into_iter()
            .filter_map(|i| Some((i, info.lines.get(i)?.0.abs_diff(ms))))
            .min_by_key(|e| e.1)
        else {
            continue;
        };
        if gap > 1500 {
            continue;
        }
        let row = &mut info.extra[i];
        let field = if roman {
            &mut row.roman
        } else {
            &mut row.translation
        };
        if field.is_empty() {
            *field = text
        }
    }
}
/// A file with one track may give a line its translation, then its romanised text, by repeating the time.
fn fold(lines: Vec<(u64, String)>) -> (Vec<(u64, String)>, Vec<Line>) {
    let (mut out, mut extra) = (Vec::with_capacity(lines.len()), Vec::new());
    for same in lines.chunk_by(|a, b| a.0 == b.0) {
        // Credits share the start of a song, and so do lists of names.
        if same[0].0 == 0 || same.len() > 3 {
            extra.extend(same.iter().map(|_| Line::default()));
            out.extend_from_slice(same);
            continue;
        }
        let at = |i: usize| same.get(i).map(|l| l.1.clone()).filter(|t| *t != same[0].1).unwrap_or_default();
        extra.push(Line { translation: at(1), roman: at(2), words: vec![] });
        out.push(same[0].clone());
    }
    (out, extra)
}
pub(crate) fn build(info: &mut Media, tracks: &[String; 4]) {
    let [raw, translation, roma, word] = tracks;
    let written = if word.is_empty() { crate::lyrics::enhanced(raw) } else { None };
    let (base, offset) = raw_lines(written.as_deref().unwrap_or(raw));
    let (mut candidates, word_offset) = raw_lines(word);
    let offset = if raw.is_empty() { word_offset } else { offset };
    let mut parsed = Vec::new();
    for (_, line) in &mut candidates {
        let mut extra = Line::default();
        if let Some((text, timed)) = words(line) {
            *line = text;
            extra.words = timed
        }
        parsed.push(extra);
    }
    if !candidates.is_empty()
        && parsed.iter().filter(|s| !s.words.is_empty()).count() * 2 >= parsed.len()
    {
        info.lines = candidates;
        info.extra = parsed;
    } else {
        (info.lines, info.extra) = fold(base);
        for ((_, text), line) in info.lines.iter_mut().zip(&mut info.extra) {
            if let Some((clean, timed)) = words(text) {
                *text = clean;
                line.words = timed
            }
        }
    }
    attach(info, translation, false);
    attach(info, roma, true);
    for (time, _) in &mut info.lines {
        *time = time.saturating_add_signed(-offset)
    }
    info.has_words = info.extra.iter().any(|s| !s.words.is_empty());
    info.has_translation = info.extra.iter().any(|s| !s.translation.is_empty());
    info.has_roman = info.extra.iter().any(|s| !s.roman.is_empty());
}
#[test]
fn tracks_offsets_and_bad_word_fallback() {
    let mut m = Media::default();
    let mut src = [
        "[00:02]原文\n[00:05]乙",
        "[00:02.02]译文\n[00:10]过远",
        "[00:02]yi",
        "[00:02]<0,400>原<400,100>文\n[00:05]<0,120>乙",
    ]
    .map(String::from);
    build(&mut m, &src);
    assert_eq!(m.lines[0].1, "原文");
    assert_eq!(m.extra[0].translation, "译文");
    assert_eq!(m.extra[0].roman, "yi");
    assert_eq!(m.extra[0].words[1].from, 3);
    assert!(m.extra[1].translation.is_empty());
    src[0].push_str("\n[offset:+1750]");
    build(&mut m, &src);
    assert_eq!(m.lines[0].0, 250);
    assert!(m
        .render_lrc(200, true, false)
        .starts_with("[00:00.050]原文\n[00:00.050]译文\n"));
    assert!(m.has_words);
    assert_eq!(m.extra[0].translation, "译文");
    src[3] = "[00:02]<bad>坏".to_owned();
    build(&mut m, &src);
    assert_eq!(m.lines[0].1, "原文");
    assert!(m.extra[0].words.is_empty());
}
#[test]
fn repeated_times_are_other_tracks() {
    let mut m = Media::default();
    let file = "[00:00]词：甲\n[00:00]曲：乙\n[00:02]One\n[00:02]一\n[00:05]Two\n[00:08]Three\n[00:05]二\n[00:05]er\n[00:08]Three";
    build(&mut m, &[file.into(), String::new(), String::new(), String::new()]);
    assert_eq!(m.lines.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["词：甲", "曲：乙", "One", "Two", "Three"]);
    assert_eq!(m.extra.iter().map(|l| (l.translation.as_str(), l.roman.as_str())).collect::<Vec<_>>(), [("", ""), ("", ""), ("一", ""), ("二", "er"), ("", "")]);
    assert!(m.has_translation && m.has_roman);
}
