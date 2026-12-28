//! Official plugin `lyrics.sing`: the sheet of the playing song for singing along, while somebody looks at it.
use lx_contract::{memo::Shared, sing_by_word, sing_sheet, LyricLineDto, PluginGate, SingDto, SingLineDto, SingNoteDto};
use super::{effects::Effects, voice::Voice, PlayerCmd};
use lx_runtime::{library::Song, sing::{self, Apart, Score, Tune}, vst3::voice::Gives};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc,
    },
    time::{Duration, Instant},
};

pub(super) const ID: &str = "lyrics.sing";
/// Songs that are only skipped through are not listened to, and an offset is changed in several steps.
const PATIENCE: Duration = Duration::from_millis(900);

enum News {
    /// The notes, heard from the song as it is.
    Song(Result<Option<Vec<SingLineDto>>, String>),
    /// On the way: percent, what the plugin gives, and the notes that are known better by now.
    Part(u8, Gives, f64, Vec<SingLineDto>),
    /// All of it. The lines are missing when no voice was found.
    Voice(Result<Option<(Arc<Score>, Option<Vec<SingLineDto>>)>, String>),
}
/// Ends the listening when it is dropped.
struct Task(Receiver<News>, Arc<AtomicBool>);
impl Drop for Task {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub(super) struct Sing {
    pub voice: Voice,
    song: String,
    lyrics: Shared<LyricLineDto>,
    offset: i32,
    since: Option<Instant>,
    /// The sheet as the lyrics have it, and with what was heard.
    plain: Shared<SingLineDto>,
    sheet: Shared<SingLineDto>,
    by_word: bool,
    task: Option<Task>,
    heard: bool,
    /// Not yet listened to with these lyrics and this offset.
    fresh: bool,
    /// The song and the plugin whose voice is on the sheet or on its way.
    parted: String,
    error: String,
}
pub(super) struct Now<'a> {
    pub song: Option<&'a Song>,
    /// The file, once all of it is here.
    pub file: Option<&'a Path>,
    pub lyrics: &'a Shared<LyricLineDto>,
    pub offset_ms: i32,
    /// Somebody chose this way to show the lyrics.
    pub wanted: bool,
    pub position_ms: u64,
    pub folder: Option<&'a Path>,
    pub effects: &'a Effects,
    pub player: &'a Sender<PlayerCmd>,
}

/// The lines of the lyrics and where they are in the song. `ahead` is how many milliseconds the lyrics run before the song.
#[derive(Clone)]
struct Order {
    sheet: Shared<SingLineDto>,
    timed: bool,
    ahead: i64,
}
impl Order {
    fn song(&self, t: u64) -> u64 {
        t.saturating_add_signed(-self.ahead)
    }
    fn spans(&self) -> Vec<(u64, u64)> {
        self.sheet.iter().map(|l| (self.song(l.at), self.song(l.end))).collect()
    }
    fn words<'a>(&self, lines: impl Iterator<Item = &'a SingLineDto>) -> Vec<(u64, u64)> {
        if self.timed { lines.flat_map(|l| &l.words).map(|w| (self.song(w.at), self.song(w.at + w.len as u64))).collect() } else { vec![] }
    }
    /// One line with its notes, moved to where the voice is.
    fn line(&self, line: &SingLineDto, tune: &Tune) -> SingLineDto {
        let mut line = line.clone();
        // A guessed word says nothing about where a note starts.
        let parts: Vec<(u64, u64)> = if self.timed { line.words.iter().map(|w| (w.at, w.at + w.len as u64)).collect() } else { vec![(line.at, line.end)] };
        let notes = parts.iter().flat_map(|p| tune.notes(self.song(p.0), self.song(p.1), self.timed));
        // Now it is known how much too early the words are.
        let behind = tune.behind();
        line.notes = notes.map(|n| SingNoteDto { at: n.at.saturating_add_signed(self.ahead) + behind, len: n.len, pitch: n.pitch }).collect();
        (line.at, line.end) = (line.at + behind, line.end + behind);
        line.words.iter_mut().for_each(|w| w.at += behind);
        line
    }
    /// From the song as it is.
    fn listen(&self, path: &Path, useless: &dyn Fn() -> bool) -> lx_runtime::Result<Option<Vec<SingLineDto>>> {
        let Some(tune) = sing::hear(path, &self.spans(), &self.words(self.sheet.iter()), useless)? else { return Ok(None) };
        Ok(Some(self.sheet.iter().map(|l| self.line(l, &tune)).collect()))
    }
    /// From the voice alone, as far as it is known. The other lines stay as they are in `other`.
    fn part(&self, score: &Score, other: &[SingLineDto]) -> Vec<SingLineDto> {
        let spans = self.spans();
        let known: Vec<bool> = spans.iter().map(|s| score.covers(&[*s]) > 0.97).collect();
        let pick = |i: &usize| known[*i];
        let near: Vec<_> = (0..spans.len()).filter(pick).map(|i| spans[i]).collect();
        let words = self.words((0..spans.len()).filter(pick).map(|i| &self.sheet[i]));
        let Some(tune) = score.tune(&near, &words).filter(|_| !near.is_empty()) else { return other.to_vec() };
        self.sheet.iter().enumerate().map(|(i, l)| if known[i] { self.line(l, &tune) } else { other.get(i).unwrap_or(l).clone() }).collect()
    }
}

/// The lines with the notes of `heard`, which are `by` milliseconds later in the lyrics now.
fn moved(plain: &[SingLineDto], heard: &[SingLineDto], by: i64) -> Shared<SingLineDto> {
    let notes = |old: &SingLineDto| old.notes.iter().map(|n| SingNoteDto { at: n.at.saturating_add_signed(by), len: n.len, pitch: n.pitch }).collect();
    let lines: Vec<SingLineDto> = plain.iter().zip(heard).map(|(new, old)| SingLineDto { notes: notes(old), ..new.clone() }).collect();
    lines.into()
}

impl Sing {
    /// Returns what the user should hear about.
    pub fn poll(&mut self, gate: &dyn PluginGate, now: Now) -> Option<String> {
        let wanted = now.wanted && gate.is_plugin_enabled(ID);
        self.voice.poll(gate, now.folder, now.effects, now.player, wanted);
        if !wanted {
            if self.since.is_some() {
                *self = Self { voice: std::mem::take(&mut self.voice), ..Self::default() };
                (self.voice.percent, self.voice.clean) = (None, false);
                self.voice.trouble.clear();
            }
            return None;
        }
        let song = now.song.map(Song::key).unwrap_or_default();
        if self.since.is_none() || self.song != song || self.offset != now.offset_ms || !Arc::ptr_eq(&self.lyrics, now.lyrics) {
            let plain: Shared<SingLineDto> = sing_sheet(now.lyrics, now.song.map_or("", |s| &s.name)).into();
            // Moved lyrics leave the voice where it is, so the notes only move along until they are cut into lines again.
            let same = self.heard && self.song == song && Arc::ptr_eq(&self.lyrics, now.lyrics) && plain.len() == self.sheet.len();
            let sheet = if same { moved(&plain, &self.sheet, now.offset_ms as i64 - self.offset as i64) } else { plain.clone() };
            *self = Self {
                voice: std::mem::take(&mut self.voice), song, lyrics: now.lyrics.clone(), offset: now.offset_ms, since: Some(Instant::now()), by_word: sing_by_word(now.lyrics),
                plain, sheet, heard: same, fresh: true, ..Self::default()
            };
            (self.voice.percent, self.voice.clean) = (None, false);
            self.voice.trouble.clear();
        }
        while let Some(news) = self.task.as_ref().and_then(|t| t.0.try_recv().ok()) {
            self.take(news);
        }
        let plugin = self.voice.plugin();
        let key = plugin.as_ref().map(|p| format!("{}|{}", self.song, p.1)).unwrap_or_default();
        if self.parted != key && !self.parted.is_empty() {
            // Another plugin or other knobs. What was heard stays until there is something better.
            if self.voice.percent.take().is_some() {
                self.task = None;
            }
            self.parted.clear();
            self.voice.trouble.clear();
            self.voice.clean &= key.is_empty();
        }
        let Some(file) = now.file.filter(|_| self.task.is_none() && !self.plain.is_empty() && self.since.is_some_and(|t| t.elapsed() >= PATIENCE)) else { return self.voice.news() };
        let order = Order { sheet: self.plain.clone(), timed: self.by_word, ahead: self.offset as i64 };
        let file = file.to_path_buf();
        // A voice that is known already is better than the song.
        if self.fresh && plugin.is_some() && self.voice.score(&key).is_some_and(|s| s.works() && s.covers(&order.spans()) > 0.97) {
            self.fresh = false;
        }
        if self.fresh {
            self.fresh = false;
            self.start(move |useless, tell| {
                tell(News::Song(order.listen(&file, useless).map_err(|e| format!("听不出这首歌的音高：{e}"))));
            });
        } else if let Some((plugin, _)) = plugin.filter(|_| self.parted != key) {
            self.parted = key.clone();
            self.voice.percent = Some(0);
            let (known, other, from) = (self.voice.known(&plugin.0), self.sheet.clone(), now.position_ms);
            let have = self.voice.score(&key).filter(|s| s.covers(&order.spans()) > 0.97);
            self.start(move |useless, tell| {
                let done = |score: Arc<Score>| {
                    let lines = score.works().then(|| order.part(&score, &other));
                    News::Voice(Ok(Some((score, lines))))
                };
                if let Some(score) = have {
                    return tell(done(score));
                }
                let spans = order.spans();
                let work = Apart { plugin, song: &file, spans: &spans, from, known };
                let heard = work.listen(useless, &mut |part, score| {
                    let lines = if score.works() { order.part(score, &other) } else { vec![] };
                    tell(News::Part((part * 100.) as u8, score.gives, score.extra, lines));
                });
                tell(match heard {
                    Ok(Some(score)) => done(score.into()),
                    Ok(None) => News::Voice(Ok(None)),
                    Err(e) => News::Voice(Err(format!("分离人声失败：{e}"))),
                });
            });
        }
        self.voice.news()
    }
    fn start(&mut self, work: impl FnOnce(&dyn Fn() -> bool, &dyn Fn(News)) + Send + 'static) {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::spawn(move || {
            lx_runtime::quiet_thread();
            work(&|| stopped.load(Ordering::Relaxed), &|news| {
                let _ = tx.send(news);
                lx_runtime::pulse::wake();
            });
        });
        self.task = Some(Task(rx, stop));
    }
    fn take(&mut self, news: News) {
        let path = self.parted.strip_prefix(&format!("{}|", self.song)).and_then(|k| k.split('|').next()).unwrap_or_default().to_owned();
        match news {
            News::Song(answer) => {
                self.task = None;
                match answer {
                    Ok(Some(sheet)) => (self.sheet, self.heard) = (sheet.into(), true),
                    Ok(None) => {}
                    Err(e) => self.error = e,
                }
            }
            News::Part(percent, gives, extra, lines) => {
                self.voice.percent = Some(percent.min(99));
                self.voice.learn(&path, gives, extra);
                if !lines.is_empty() {
                    (self.sheet, self.heard) = (lines.into(), true);
                }
            }
            News::Voice(answer) => {
                self.task = None;
                self.voice.percent = None;
                match answer {
                    Ok(Some((score, lines))) => {
                        self.voice.learn(&path, score.gives, score.extra);
                        match lines {
                            Some(lines) => (self.sheet, self.heard, self.voice.clean) = (lines.into(), true, true),
                            None => self.voice.trouble = if score.gives == Gives::Voice { "插件没有给出人声，打开它的界面调一下" } else { "插件没有去掉人声，打开它的界面把人声关掉" }.into(),
                        }
                        self.voice.keep(self.parted.clone(), score);
                    }
                    Ok(None) => {}
                    Err(e) => self.voice.trouble = e,
                }
            }
        }
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> SingDto {
        let enabled = gate.is_plugin_enabled(ID);
        SingDto {
            enabled,
            busy: self.task.is_some() && self.voice.percent.is_none(),
            heard: self.heard,
            error: self.error.clone(),
            by_word: self.by_word,
            voice: if enabled { self.voice.dto(gate) } else { Default::default() },
            lines: self.sheet.clone(),
        }
    }
}
