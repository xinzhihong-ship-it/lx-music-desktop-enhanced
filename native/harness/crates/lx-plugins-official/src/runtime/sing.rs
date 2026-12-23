//! Official plugin `lyrics.sing`: the sheet of the playing song for singing along, while somebody looks at it.
use lx_contract::{memo::Shared, sing_by_word, sing_sheet, LyricLineDto, PluginGate, SingDto, SingLineDto, SingNoteDto};
use lx_runtime::{library::Song, sing};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver},
        Arc,
    },
    time::{Duration, Instant},
};

pub(super) const ID: &str = "lyrics.sing";
/// Songs that are only skipped through are not listened to, and an offset is changed in several steps.
const PATIENCE: Duration = Duration::from_millis(900);

/// Ends the listening when it is dropped.
struct Task(Receiver<Result<Option<Vec<SingLineDto>>, String>>, Arc<AtomicBool>);
impl Drop for Task {
    fn drop(&mut self) {
        self.1.store(true, Ordering::Relaxed);
    }
}
#[derive(Default)]
pub(super) struct Sing {
    song: String,
    lyrics: Shared<LyricLineDto>,
    offset: i32,
    since: Option<Instant>,
    sheet: Shared<SingLineDto>,
    by_word: bool,
    task: Option<Task>,
    heard: bool,
    /// Not yet listened to with these lyrics and this offset.
    fresh: bool,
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
}

/// Fills in the notes. `ahead` is how many milliseconds the lyrics run before the song.
fn listen(path: &Path, mut sheet: Vec<SingLineDto>, timed: bool, ahead: i64, useless: &dyn Fn() -> bool) -> lx_runtime::Result<Option<Vec<SingLineDto>>> {
    let song = |t: u64| t.saturating_add_signed(-ahead);
    let spans: Vec<(u64, u64)> = sheet.iter().map(|l| (song(l.at), song(l.end))).collect();
    let words: Vec<(u64, u64)> = if timed { sheet.iter().flat_map(|l| &l.words).map(|w| (song(w.at), song(w.at + w.len as u64))).collect() } else { vec![] };
    let Some(tune) = sing::hear(path, &spans, &words, useless)? else { return Ok(None) };
    for line in &mut sheet {
        // A guessed word says nothing about where a note starts.
        let parts: Vec<(u64, u64)> = if timed { line.words.iter().map(|w| (w.at, w.at + w.len as u64)).collect() } else { vec![(line.at, line.end)] };
        let notes = parts.iter().flat_map(|p| tune.notes(song(p.0), song(p.1), timed));
        line.notes = notes.map(|n| SingNoteDto { at: n.at.saturating_add_signed(ahead), len: n.len, pitch: n.pitch }).collect();
    }
    // Now it is known how much too early the words are.
    let behind = tune.behind();
    for line in &mut sheet {
        (line.at, line.end) = (line.at + behind, line.end + behind);
        line.words.iter_mut().for_each(|w| w.at += behind);
        line.notes.iter_mut().for_each(|n| n.at += behind);
    }
    Ok(Some(sheet))
}

impl Sing {
    pub fn poll(&mut self, gate: &dyn PluginGate, now: Now) {
        if !now.wanted || !gate.is_plugin_enabled(ID) {
            if self.since.is_some() {
                *self = Self::default();
            }
            return;
        }
        let song = now.song.map(Song::key).unwrap_or_default();
        if self.since.is_none() || self.song != song || self.offset != now.offset_ms || !Arc::ptr_eq(&self.lyrics, now.lyrics) {
            let sheet = sing_sheet(now.lyrics, now.song.map_or("", |s| &s.name));
            *self = Self { song, lyrics: now.lyrics.clone(), offset: now.offset_ms, since: Some(Instant::now()), by_word: sing_by_word(now.lyrics), sheet: sheet.into(), fresh: true, ..Self::default() };
        }
        if let Some(answer) = self.task.as_ref().and_then(|t| t.0.try_recv().ok()) {
            self.task = None;
            match answer {
                Ok(Some(sheet)) => (self.sheet, self.heard) = (sheet.into(), true),
                Ok(None) => {}
                Err(e) => self.error = e,
            }
        }
        let Some(file) = now.file else { return };
        if self.fresh && self.task.is_none() && self.error.is_empty() && !self.sheet.is_empty() && self.since.is_some_and(|t| t.elapsed() >= PATIENCE) {
            self.fresh = false;
            let (tx, rx) = channel();
            let stop = Arc::new(AtomicBool::new(false));
            let (file, sheet, timed, ahead, stopped) = (file.to_path_buf(), self.sheet.to_vec(), self.by_word, self.offset as i64, stop.clone());
            std::thread::spawn(move || {
                lx_runtime::quiet_thread();
                let answer = listen(&file, sheet, timed, ahead, &|| stopped.load(Ordering::Relaxed)).map_err(|e| format!("听不出这首歌的音高：{e}"));
                let _ = tx.send(answer);
                lx_runtime::pulse::wake();
            });
            self.task = Some(Task(rx, stop));
        }
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> SingDto {
        SingDto {
            enabled: gate.is_plugin_enabled(ID),
            busy: self.task.is_some(),
            heard: self.heard,
            error: self.error.clone(),
            by_word: self.by_word,
            lines: self.sheet.clone(),
        }
    }
}
