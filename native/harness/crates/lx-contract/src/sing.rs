//! The sheet for singing along: when every line starts and ends, and how high its words are.
use crate::{memo::Shared, LyricLineDto};
use serde::{Deserialize, Serialize};

/// When a page for streaming asked last, in seconds of the clock.
static WATCHED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs())
}
/// Somebody outside looks at the sheet.
pub fn sing_watched() {
    WATCHED.store(seconds(), std::sync::atomic::Ordering::Relaxed);
}
pub fn sing_is_watched() -> bool {
    seconds() < WATCHED.load(std::sync::atomic::Ordering::Relaxed) + 10
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SingWordDto {
    pub at: u64,
    pub len: u32,
    /// Bytes of the text of the line.
    pub from: usize,
    pub to: usize,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SingNoteDto {
    pub at: u64,
    pub len: u32,
    /// 60 is the C in the middle, one for every semitone.
    pub pitch: u8,
}
/// Times are those of the lyrics, before the user's offset.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SingLineDto {
    /// Its place in `lyrics_lines`. Lines that nobody sings, such as the names of the writers, are left out.
    pub line: usize,
    pub at: u64,
    pub end: u64,
    /// Always covers the whole line, estimated when the lyrics only know when lines start.
    pub words: Vec<SingWordDto>,
    /// Empty until the song was listened to.
    pub notes: Vec<SingNoteDto>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SingDto {
    pub enabled: bool,
    /// Listening to the song.
    pub busy: bool,
    /// The notes are those of the song.
    pub heard: bool,
    pub error: String,
    /// The lyrics know when every word is sung.
    pub by_word: bool,
    #[serde(default)]
    pub voice: SingVoiceDto,
    pub lines: Shared<SingLineDto>,
}

/// Taking the voice out with a VST3 plugin of the user, to sing over the band and to hear the notes better.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SingVoiceDto {
    /// This device can run such plugins.
    pub enabled: bool,
    pub on: bool,
    /// The chosen plugin, empty for none.
    pub path: String,
    pub name: String,
    /// What the plugin gives: `band`, `voice`, or `auto` to find out. `found` is what it is taken for now.
    pub gives: String,
    pub found: String,
    /// The song is heard without the voice now.
    pub playing: bool,
    /// The notes are heard from the voice alone. Percent while that is not done.
    pub clean: bool,
    pub percent: Option<u8>,
    /// Milliseconds that the plugin holds the sound back, which is made up for, and how much of the time it needs.
    pub latency_ms: f32,
    pub load: u32,
    /// What it does now, or why it does not work, for the user.
    pub state: String,
    pub trouble: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum SingAction {
    /// Take the voice out or leave it in.
    Voice { on: bool },
    /// Use this VST3 plugin for it, one of those in the list of effects. Empty for none.
    Plugin { path: String },
    /// `auto`, `band` or `voice`.
    Gives { what: String },
    /// Opens the window of the plugin on the computer that plays.
    Editor,
    /// Listens to the song once more.
    Again,
}
/// Who wrote and recorded a song stands before its lyrics, timed like lines of them.
fn credit(text: &str) -> bool {
    const BY: [&str; 45] = [
        "词", "詞", "曲", "编", "編", "制作", "製作", "监制", "監製", "混音", "母带", "母帶", "录音", "錄音", "吉他", "贝斯", "貝斯", "鼓", "键盘", "鍵盤", "钢琴", "鋼琴", "弦乐", "弦樂", "和声", "和聲", "和音", "出品", "发行", "發行", "企划", "企劃", "统筹", "版权", "未经", "人声", "配唱",
        "lyric", "compos", "arrang", "produc", "mixed", "mixing", "master", "written",
    ];
    const SHORT: [&str; 4] = ["op", "sp", "isrc", "℗"];
    let Some((name, _)) = text.split_once([':', '：']) else { return false };
    let name = name.trim().to_lowercase();
    name.chars().count() <= 24 && (BY.iter().any(|b| name.contains(b)) || SHORT.iter().any(|s| name == *s))
}
fn title(text: &str, song: &str) -> bool {
    let song = song.split(['(', '（']).next().unwrap_or_default().trim();
    !song.is_empty() && text.contains(song) && [" - ", " – ", "-", "—"].iter().any(|d| text.contains(d))
}
/// Chinese, Japanese and Korean by letters, the rest by spaces. What is between belongs to the word before.
fn split(text: &str) -> Vec<(usize, usize)> {
    let wide = |c: char| matches!(c, '\u{3005}'..='\u{3007}' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}');
    let mut starts = Vec::new();
    let mut before = ' ';
    for (i, c) in text.char_indices() {
        if c.is_alphanumeric() && (wide(c) || wide(before) || !before.is_alphanumeric() && !matches!(before, '\'' | '’' | '-')) {
            starts.push(i);
        }
        before = c;
    }
    if let Some(first) = starts.first_mut() {
        *first = 0;
    }
    starts.iter().enumerate().map(|(n, from)| (*from, starts.get(n + 1).copied().unwrap_or(text.len()))).collect()
}

/// Every line that is sung. Without the times of words, singing is thought to take most of the time until the next line.
pub fn sing_sheet(lines: &[LyricLineDto], song: &str) -> Vec<SingLineDto> {
    let mut all = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        if !line.text.chars().any(char::is_alphanumeric) || credit(&line.text) || n < 3 && title(&line.text, song) {
            continue;
        }
        let next = lines[n + 1..].iter().map(|l| l.time_ms).find(|t| *t > line.time_ms).unwrap_or(u64::MAX);
        let mut words: Vec<SingWordDto> = Vec::new();
        for (i, w) in line.words.iter().enumerate() {
            let from = if i == 0 { 0 } else { w.from };
            let to = line.words.get(i + 1).map_or(line.text.len(), |w| w.from);
            if line.text.get(from..to).is_some_and(|t| !t.is_empty()) {
                words.push(SingWordDto { at: line.time_ms + w.start, len: w.duration as u32, from, to });
            }
        }
        if words.is_empty() {
            let parts = split(&line.text);
            let size = |p: &(usize, usize)| line.text[p.0..p.1].chars().filter(|c| c.is_alphanumeric()).count() as f64;
            let total: f64 = parts.iter().map(size).sum::<f64>().max(1.);
            let span = ((next - line.time_ms) as f64).min(1500. + total * 600.) * 0.85;
            let mut at = line.time_ms as f64;
            for p in parts {
                let len = span * size(&p) / total;
                words.push(SingWordDto { at: at as u64, len: len as u32, from: p.0, to: p.1 });
                at += len;
            }
        }
        let (Some(first), Some(last)) = (words.first(), words.last()) else { continue };
        all.push(SingLineDto { line: n, at: first.at, end: (last.at + last.len as u64).max(first.at + 1), words, notes: vec![] });
    }
    all
}
/// The lyrics know when every word is sung.
pub fn sing_by_word(lines: &[LyricLineDto]) -> bool {
    lines.iter().any(|l| l.words.len() > 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time_ms: u64, text: &str) -> LyricLineDto {
        LyricLineDto { words: vec![], time_ms, text: text.into(), translation: None, roman: None }
    }
    #[test]
    fn leaves_out_what_nobody_sings() {
        let all = [line(0, "晴天 (Live) - 周杰伦"), line(900, "词：周杰伦"), line(1000, "Produced by：somebody"), line(1100, "OP：x"), line(5000, "男：故事的小黄花"), line(8000, "　"), line(9000, "Don't you - oh baby：")];
        let sheet = sing_sheet(&all, "晴天 (Live)");
        assert_eq!(sheet.iter().map(|l| l.line).collect::<Vec<_>>(), [4, 6]);
        assert!(sheet[0].end > 6000 && sheet[0].end < 8000, "{:?}", sheet[0]);
    }
    #[test]
    fn words_cover_the_line() {
        for text in ["我说 hello world，好", "（啊）Don't stop!", "a", "晴天"] {
            let words = split(text);
            assert_eq!((words[0].0, words.last().unwrap().1), (0, text.len()));
            assert!(words.windows(2).all(|p| p[0].1 == p[1].0), "{words:?}");
        }
        assert_eq!(split("我说 hello world，好").len(), 5);
        assert_eq!(split("Don't stop").len(), 2);
    }
}
