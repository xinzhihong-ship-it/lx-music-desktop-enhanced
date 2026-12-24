//! The lyrics somebody chose for a song: those of another song on any platform, a file, or the usual
//! ones moved in time. Searching and scoring follow the original's lyric search.
use super::Tracks;
use crate::{catalog, library::Song, media, store::{self, Store}, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const PLATFORMS: [&str; 6] = ["kg", "tx", "wy", "kw", "mg", "qs"];
/// Enough to take lyrics without asking: the title, the singer and nearly the length.
const SURE: u32 = 65;

/// Kept for one song.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// The song whose lyrics are shown.
    pub song: Option<Value>,
    /// Lyrics of the user's own.
    pub tracks: Option<Tracks>,
    /// Name of the file they came from.
    pub file: String,
    /// Milliseconds the lines come early.
    pub offset: i32,
}
impl Choice {
    fn empty(&self) -> bool {
        self.song.is_none() && self.tracks.is_none() && self.offset == 0
    }
}
fn db() -> Result<Store> {
    Store::open(&store::path()?)
}
pub fn choice(song: &Song) -> Option<Choice> {
    db().ok()?.lyric_choice(&song.key())
}
pub fn choose(song: &Song, choice: &Choice) -> Result<()> {
    db()?.keep_lyric_choice(&song.key(), (!choice.empty()).then_some(choice))
}
/// The lyrics are asked for again the next time.
pub fn forget(song: &Song) -> Result<()> {
    db()?.forget_lyrics(&song.key())
}
/// The lyrics chosen for a song, `None` when the usual ones are to be shown.
pub(crate) fn chosen(song: &Song) -> Option<Tracks> {
    let choice = choice(song)?;
    choice.tracks.or_else(|| of_song(&Song::from_info(choice.song?).ok()?).ok())
}

/// Every kind of lyrics from a text, which has to carry times.
pub fn read(text: &str) -> Result<Tracks> {
    let tracks = media::unpack_tracks(text.trim_start_matches('\u{feff}'));
    if timed(&tracks) { Ok(tracks) } else { Err("没有找到带时间的歌词，需要 [00:12.34] 这样的时间标签".into()) }
}
pub fn read_file(path: &std::path::Path) -> Result<Tracks> {
    let raw = media::bytes(path, 2 * 1024 * 1024).ok_or("无法读取这个文件，歌词文件不能超过 2 MB")?;
    let mut tracks = read(&media::text(raw))?;
    // The other kinds may lie beside it, as downloads leave them.
    for (track, ext) in tracks[1..].iter_mut().zip(["tlrc", "rlrc", "lxlyric"]) {
        if track.is_empty() {
            *track = media::bytes(&path.with_extension(ext), 2 * 1024 * 1024).map(media::text).unwrap_or_default();
        }
    }
    Ok(tracks)
}
fn timed(tracks: &Tracks) -> bool {
    super::has_lines(&tracks[0]) || super::has_lines(&tracks[3])
}
/// The lyrics of a song on a platform, kept once they came.
pub fn of_song(song: &Song) -> Result<Tracks> {
    let db = db()?;
    if let Some(kept) = db.lyrics(&song.key()).filter(timed) {
        return Ok(kept);
    }
    let tracks = super::of(&song.info()?, &mut String::new())?;
    if !timed(&tracks) {
        return Err(super::NONE.into());
    }
    let _ = db.keep_lyrics(&song.key(), &tracks);
    Ok(tracks)
}
pub fn lines(tracks: &Tracks) -> media::Media {
    let mut out = media::Media::default();
    crate::synced::build(&mut out, tracks);
    out
}

#[derive(Debug, Clone)]
pub struct Found {
    pub song: Song,
    pub source: String,
    /// Nothing when the lengths differ too much to be the same recording.
    pub score: Option<u32>,
    pub title_fits: bool,
    /// Seconds longer than the song.
    pub gap: Option<i64>,
    relevance: u32,
}

/// Versions of the same recording. A remix or a cover is something else.
const NOTES: [&str; 23] = [
    "live", "现场", "現場", "伴奏", "纯音乐", "純音樂", "instrumental", "inst", "off vocal", "伴唱", "铃声", "鈴聲", "完整版", "正式版", "原版", "官方版", "高音质", "无损", "無損", "mv", "radio edit", "explicit", "clean",
];
fn narrow(text: &str) -> String {
    let half = |c: char| match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{3000}' => ' ',
        _ => c,
    };
    text.chars().map(half).collect::<String>().to_lowercase()
}
fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}
fn title(text: &str) -> String {
    let text = narrow(text);
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find(['(', '[', '【', '「', '『', '<', '《']) {
        out.push_str(&rest[..at]);
        let open = rest[at..].chars().next().unwrap();
        let inner = &rest[at + open.len_utf8()..];
        let Some(end) = inner.find([')', ']', '】', '」', '』', '>', '》']) else {
            rest = inner;
            break;
        };
        let note = inner[..end].trim();
        let guest = ["feat", "ft.", "ft "].iter().any(|n| note.starts_with(n));
        if !guest && !NOTES.iter().any(|n| note.starts_with(n)) {
            out.push_str(note);
        }
        rest = &inner[end + inner[end..].chars().next().unwrap().len_utf8()..];
    }
    out.push_str(rest);
    if let Some(at) = [" feat. ", " feat ", " ft. ", " ft ", " featuring "].iter().filter_map(|n| out.find(n)).min() {
        out.truncate(at);
    }
    letters(&out)
}
fn singers(text: &str) -> Vec<String> {
    let mut text = narrow(text);
    for word in [" feat.", " feat ", " ft.", " ft ", " vs.", " vs ", " and ", " x "] {
        text = text.replace(word, "/");
    }
    let mut all: Vec<String> = text.split(['、', '&', ';', '/', ',', '|', '和', '与', '與']).map(letters).filter(|s| !s.is_empty()).collect();
    all.dedup();
    all
}
fn within(a: &str, b: &str) -> bool {
    a.chars().count() >= 2 && b.contains(a)
}

/// Title 40, singer 25, length 20.
fn rate(want: &Song, other: &Song) -> (u32, u32, u32, Option<i64>) {
    let (a, b) = (title(&want.name), title(&other.name));
    let name = if a.is_empty() || b.is_empty() { 0 } else if a == b { 40 } else if within(&a, &b) || within(&b, &a) { 25 } else { 0 };
    let (a, b) = (singers(&want.artist), singers(&other.artist));
    let artist = if a.is_empty() { 12 } else if a.iter().any(|a| b.iter().any(|b| a == b || within(a, b) || within(b, a))) { 25 } else { 0 };
    let (a, b) = (catalog::seconds(&want.length) as i64, catalog::seconds(&other.length) as i64);
    let gap = (a > 0 && b > 0).then_some(b - a);
    let length = match gap.map(i64::abs) {
        None => 5,
        Some(0..=2) => 20,
        Some(3..=5) => 10,
        _ => 0,
    };
    (name, artist, length, gap)
}
fn judge(want: &Song, song: Song, source: &str) -> Found {
    let (name, artist, length, gap) = rate(want, &song);
    let far = gap.is_some_and(|g| g.abs() > 10);
    Found {
        source: source.into(),
        score: (!far).then_some(name + artist + length),
        title_fits: name > 0,
        gap,
        // One with another title never comes first. Another length only comes later.
        relevance: if name > 0 { 100 } else { 0 } + name + artist + if far { 0 } else { length + 1 },
        song,
    }
}

/// What to search for: the title and the first singer.
pub fn words(song: &Song) -> String {
    let first = song.artist.split(['、', '&', '＆', ';', '；', '/', '／', ',', '，', '|']).map(str::trim).find(|s| !s.is_empty());
    format!("{} {}", song.name.trim(), first.unwrap_or_default()).trim().to_owned()
}
/// One platform's answer. Blocks.
pub fn search(song: &Song, text: &str, source: &str) -> Result<Vec<Found>> {
    Ok(catalog::find(source, text, 1)?.items.into_iter().filter(|s| !s.name.is_empty()).take(15).map(|s| judge(song, s, source)).collect())
}
pub fn sort(found: &mut [Found]) {
    found.sort_by_key(|f| std::cmp::Reverse(f.relevance));
}
/// The platforms whose plugins are on.
pub fn platforms() -> Vec<&'static str> {
    let on = crate::transfer::platforms();
    let added = crate::bus::platforms().into_iter().map(|p| p.id).filter(|p| crate::bus::does("search", p) && crate::bus::does("lyrics", p));
    PLATFORMS.into_iter().chain(added).filter(|p| on.iter().any(|o| o == p)).collect()
}
/// Lyrics from another platform that surely belong to the song. Blocks.
pub(crate) fn matched(song: &Song) -> Option<Tracks> {
    alike(song).iter().take(3).find_map(|s| of_song(s).ok())
}
/// What surely is the same recording on another platform, best first. Blocks.
pub(crate) fn alike(song: &Song) -> Vec<Song> {
    if song.name.trim().is_empty() {
        return Vec::new();
    }
    let own = song.info().ok().and_then(|v| Some(v["source"].as_str()?.to_owned())).unwrap_or_default();
    let text = words(song);
    let mut all = std::thread::scope(|s| {
        let asked: Vec<_> = platforms().into_iter().filter(|p| *p != own).map(|p| s.spawn({ let text = &text; move || search(song, text, p).unwrap_or_default() })).collect();
        asked.into_iter().filter_map(|t| t.join().ok()).flatten().collect::<Vec<_>>()
    });
    all.retain(|f| f.score.is_some_and(|s| s >= SURE));
    all.sort_by_key(|f| std::cmp::Reverse(f.score));
    all.into_iter().map(|f| f.song).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn song(name: &str, artist: &str, length: &str) -> Song {
        Song::from_info(serde_json::json!({"id": "kw_1", "source": "kw", "name": name, "singer": artist, "interval": length, "meta": {"songId": 1}})).unwrap()
    }
    #[test]
    fn scores_like_the_original() {
        let want = song("晴天（Live）", "周杰伦、杨瑞代", "04:29");
        let score = |n, a, l| judge(&want, song(n, a, l), "kw").score;
        assert_eq!(score("晴天", "周杰伦", "04:30"), Some(85));
        assert_eq!(score("晴天 (feat. 某人)", "周杰伦", "04:33"), Some(75));
        assert_eq!(score("晴天 (Remix)", "周杰伦", "04:29"), Some(70));
        assert_eq!(score("晴天", "别人", "04:29"), Some(60));
        assert_eq!(score("晴天", "周杰伦", "05:29"), None);
        assert_eq!(score("晴天", "周杰伦", ""), Some(70));
        assert_eq!(judge(&want, song("晴天", "周杰伦", "05:00"), "kw").gap, Some(31));
        let mut all = vec![judge(&want, song("雨天", "周杰伦", "04:29"), "kw"), judge(&want, song("晴天", "周杰伦", "09:00"), "kw"), judge(&want, song("晴天", "周杰伦", "04:29"), "kw")];
        sort(&mut all);
        assert_eq!(all.iter().map(|f| (f.song.name.as_str(), f.gap)).collect::<Vec<_>>(), [("晴天", Some(0)), ("晴天", Some(271)), ("雨天", Some(0))]);
        assert_eq!(words(&want), "晴天（Live） 周杰伦");
        assert_eq!(title("ＡＢＣ - Ｄ"), "abcd");
        assert_eq!(title("没有结尾 (括号"), "没有结尾括号");
        assert_eq!(singers("A feat. B & C x D"), ["a", "b", "c", "d"]);
    }
    #[test]
    fn reads_words_as_other_programs_write_them() {
        let text = "[ti:x]\n[00:01.00]<00:01.00>一 <00:01.40>二<00:02.00>\n[00:03.00]three [00:03.50]four\n[00:05.00][00:09.00]again\n[00:07.00]a <b> [c]";
        let all = lines(&read(text).unwrap());
        assert_eq!(all.lines.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["一 二", "three four", "again", "a <b> [c]", "again"]);
        let words = |i: usize| all.extra[i].words.iter().map(|w| (w.start, w.duration)).collect::<Vec<_>>();
        assert_eq!(words(0), [(0, 400), (400, 600)]);
        assert_eq!(words(1), [(0, 500), (500, 600)]);
        assert!(words(2).is_empty() && words(3).is_empty());
    }
    #[test]
    fn reads_only_text_with_times() {
        assert!(read("只有文字\n没有时间").is_err());
        assert_eq!(lines(&read("\u{feff}[00:01.00]一\n[00:02.00]二").unwrap()).lines.len(), 2);
    }
}
