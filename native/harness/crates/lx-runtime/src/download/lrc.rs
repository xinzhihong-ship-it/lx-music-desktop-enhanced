//! One lyrics text out of the four kinds, as the original writes it to files and tags.
use base64::{engine::general_purpose::STANDARD, Engine};
use std::collections::HashSet;

/// Which kinds go in beside the plain one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Kinds {
    pub on: bool,
    pub translation: bool,
    pub roman: bool,
    pub words: bool,
}

/// Leading time stamps and the text behind them.
fn stamps(line: &str) -> (Vec<&str>, &str) {
    let (mut all, mut rest) = (vec![], line.trim());
    while let Some((stamp, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
        if stamp.is_empty() || !stamp.bytes().all(|b| b.is_ascii_digit() || b == b':' || b == b'.') {
            break;
        }
        all.push(stamp);
        rest = after;
    }
    (all, rest.trim())
}
/// `00:01.50` and `0:1.5` are the same time to other players only sometimes, so compare the value.
fn value(stamp: &str) -> Option<u64> {
    crate::media::stamp(stamp)
}
fn matching(times: &HashSet<u64>, track: &str) -> String {
    let lines = track.lines().filter_map(|line| {
        let (all, text) = stamps(line);
        let known: Vec<_> = all.into_iter().filter(|s| value(s).is_some_and(|t| times.contains(&t))).collect();
        (!known.is_empty() && !text.is_empty()).then(|| format!("[{}]{text}", known.join("][")))
    });
    lines.collect::<Vec<_>>().join("\n")
}
/// Kugou's old form has an hour in front.
fn without_hours(lyric: &str) -> String {
    let fix = |line: &str| match line.strip_prefix("[00:") {
        Some(rest) if rest.split(']').next().is_some_and(|s| s.matches(':').count() == 1 && s.contains('.')) => format!("[{rest}"),
        _ => line.to_owned(),
    };
    lyric.lines().map(fix).collect::<Vec<_>>().join("\n")
}
/// `tracks`: plain, translation, roman, word by word.
pub(super) fn build(tracks: &[String; 4], kinds: Kinds) -> String {
    let plain = without_hours(&tracks[0]);
    let mut out = plain.trim().to_owned();
    if tracks[1..].iter().all(|t| t.trim().is_empty()) {
        return out;
    }
    let times: HashSet<u64> = plain.lines().map(stamps).filter(|(_, text)| !text.is_empty()).flat_map(|(all, _)| all).filter_map(value).collect();
    for (wanted, track) in [(kinds.translation, &tracks[1]), (kinds.roman, &tracks[2])] {
        let extra = if wanted { matching(&times, track) } else { String::new() };
        if !extra.is_empty() {
            out.push_str(&format!("\n\n{extra}\n"));
        }
    }
    if kinds.words {
        let parts: Vec<_> = ["lrc", "tlrc", "rlrc", "awlrc"]
            .iter()
            .zip([&plain, &tracks[1], &tracks[2], &tracks[3]])
            .filter(|(_, text)| !text.trim().is_empty())
            .map(|(name, text)| format!("{name}:{}", STANDARD.encode(text.trim())))
            .collect();
        out = format!("{}\n\n[awlrc:{}]\n", out.trim(), parts.join(","));
    }
    out
}
/// With a byte order mark in UTF-8. Letters GBK does not have become question marks.
pub(super) fn encode(text: &str, gbk: bool) -> Vec<u8> {
    if !gbk {
        return [b"\xEF\xBB\xBF", text.as_bytes()].concat();
    }
    let (bytes, _, lost) = encoding_rs::GBK.encode(text);
    if !lost {
        return bytes.into_owned();
    }
    let known = |c: char| !encoding_rs::GBK.encode(c.encode_utf8(&mut [0; 4])).2;
    let plain: String = text.chars().map(|c| if known(c) { c } else { '?' }).collect();
    encoding_rs::GBK.encode(&plain).0.into_owned()
}

#[test]
fn kinds_are_joined_like_in_the_original() {
    let tracks = ["[ti:x]\n[00:01.00]你好\n[00:02.50][00:04.0]再见\n[00:09.00]", "[00:01.00]Hello\n[00:02.5]Bye\n[00:07.00]Lost", "", "[00:01.000]<0,100>你<100,100>好"].map(String::from);
    let plain = build(&tracks, Kinds::default());
    assert_eq!(plain, tracks[0]);
    let all = build(&tracks, Kinds { on: true, translation: true, roman: true, words: true });
    assert!(all.contains("\n\n[00:01.00]Hello\n[00:02.5]Bye\n") && !all.contains("Lost"));
    let packed = all.lines().find(|l| l.starts_with("[awlrc:")).unwrap();
    assert!(packed.contains("awlrc:") && packed.contains("tlrc:") && !packed.contains("rlrc:,"));
    assert_eq!(build(&["[00:01:02.30]a".into(), "x".into(), "".into(), "".into()], Kinds::default()), "[01:02.30]a");
    assert_eq!(encode("词😀", true), [&encoding_rs::GBK.encode("词").0[..], b"?"].concat());
    assert_eq!(&encode("词", false)[..3], b"\xEF\xBB\xBF");
}
