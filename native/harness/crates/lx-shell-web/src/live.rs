//! What the page for streaming programs asks for: the lyrics once, the place in the song often.
use lx_contract::{font_list, lang::{nearest, Language}, sing_sheet, sing_watched, KernelSnapshot, SingLineDto};
use serde_json::{json, Value};
use std::hash::{DefaultHasher, Hash, Hasher};

pub(crate) const PAGE: &str = concat!(include_str!("live.html"), "<script>\n", include_str!("sing.js"), "</script>\n");

/// `have` is the key of the lyrics the page has, `locale` the language of its browser.
pub(crate) fn state(snap: &KernelSnapshot, have: &str, locale: &str) -> Value {
    let (p, d) = (&snap.playback, &snap.desktop_lyric);
    let song = p.current_track.as_ref();
    let mut mark = DefaultHasher::new();
    // The notes are only listened to while somebody wants to see them.
    sing_watched();
    let heard = &snap.sing.lines;
    (heard.len(), snap.sing.heard, heard.iter().map(|l| l.notes.len()).sum::<usize>()).hash(&mut mark);
    song.map(|t| &t.id).hash(&mut mark);
    for l in snap.lyrics_lines.iter() {
        (l.time_ms, &l.text, l.words.len(), l.words.last().map(|w| w.start)).hash(&mut mark);
    }
    let key = format!("{:x}", mark.finish());
    let title = song.map_or("LX Music".into(), |t| [t.title.as_str(), &t.artist].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" - "));
    let base = if snap.language.base == "auto" { nearest(locale) } else { &snap.language.base };
    let words = Language::open(base, &snap.language.strings);
    let say = |text: &str| words.as_ref().and_then(|w| w.say(text)).map_or(text.to_owned(), |t| t.to_string());
    let mut all = json!({
        "title": title,
        "at": p.position_ms.saturating_add_signed(p.lyric_offset_ms as i64),
        "playing": p.playing && !p.loading,
        "speed": p.speed_percent,
        "words": snap.options.sing_words, "tall": snap.options.sing_band,
        "size": d.size, "opacity": d.opacity,
        "color": d.color, "shadow": d.shadow,
        "played": if d.played.is_empty() { &snap.theme.accent } else { &d.played },
        "font": font_list(&[&d.font], &snap.theme.font_family),
        "fonts": snap.appearance.fonts,
        "soon": say("{} 秒后开始唱"),
        "seconds": say("{} 秒"),
        "key": key,
    });
    if have != key {
        all["lines"] = {
            let own = if heard.is_empty() { sing_sheet(&snap.lyrics_lines, song.map_or("", |t| &t.title)) } else { vec![] };
            let line = |l: &SingLineDto| Some(json!({ "text": snap.lyrics_lines.get(l.line)?.text, "at": l.at, "end": l.end, "words": l.words, "notes": l.notes }));
            heard.iter().chain(&own).filter_map(line).collect()
        };
    }
    all
}
