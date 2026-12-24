//! Official plugin `lyrics.finder`: other lyrics for the playing song, from a platform or a file.
use lx_contract::{memo::Shared, platform_name, LyricFinderAction, LyricFinderDto, LyricFoundDto, LyricPreviewDto, PluginGate};
use lx_runtime::{library::Song, lyrics::find::{self, Choice, Found}};
use std::sync::{Arc, Mutex, MutexGuard};

pub(super) const ID: &str = "lyrics.finder";

#[derive(Default)]
struct State {
    song: Option<Song>,
    /// Grows whenever older answers become useless.
    round: u64,
    text: String,
    source: String,
    waiting: usize,
    failed: Vec<String>,
    found: Vec<Found>,
    shown: Shared<LyricFoundDto>,
    preview: Option<LyricPreviewDto>,
    /// To be used as soon as its lyrics are here.
    wanted: String,
}
#[derive(Default)]
pub(super) struct Finder {
    state: Arc<Mutex<State>>,
    /// Name of what the playing song shows instead of its own lyrics.
    chosen: String,
}
type Guard<'a> = MutexGuard<'a, State>;

fn lock(state: &Mutex<State>) -> Guard<'_> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}
fn card(f: &Found) -> LyricFoundDto {
    LyricFoundDto {
        id: f.song.key(),
        source: f.source.clone(),
        platform: platform_name(&f.source).into(),
        title: f.song.name.clone(),
        artist: f.song.artist.clone(),
        album: f.song.album.clone(),
        length: f.song.length.clone(),
        gap: f.gap,
        doubtful: !f.title_fits || f.score.is_none(),
    }
}
/// What the user sees of a choice.
pub(super) fn describe(choice: &Choice) -> String {
    match (&choice.song, &choice.tracks) {
        (_, Some(_)) if choice.file.is_empty() => "自己填写的歌词".into(),
        (_, Some(_)) => choice.file.clone(),
        (Some(v), None) => {
            let part = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
            format!("{} · {} - {}", platform_name(&part("source")), part("name"), part("singer"))
        }
        _ => String::new(),
    }
}

impl Finder {
    fn search(&self, mut state: Guard) {
        let Some(song) = state.song.clone() else { return };
        state.round += 1;
        let (round, text) = (state.round, state.text.clone());
        let sources: Vec<&str> = find::platforms().into_iter().filter(|p| state.source == "all" || state.source == *p).collect();
        state.waiting = sources.len();
        state.failed.clear();
        state.found.clear();
        state.shown = Default::default();
        state.preview = None;
        state.wanted.clear();
        drop(state);
        for source in sources {
            let (shared, song, text) = (self.state.clone(), song.clone(), text.clone());
            std::thread::spawn(move || {
                let answer = find::search(&song, &text, source);
                let mut state = lock(&shared);
                if state.round != round {
                    return;
                }
                state.waiting -= 1;
                match answer {
                    Ok(new) => {
                        for f in new {
                            if !state.found.iter().any(|o| o.song.key() == f.song.key()) {
                                state.found.push(f);
                            }
                        }
                        find::sort(&mut state.found);
                        state.shown = state.found.iter().map(card).collect::<Vec<_>>().into();
                    }
                    Err(_) => state.failed.push(platform_name(source).into()),
                }
                drop(state);
                lx_runtime::pulse::wake();
            });
        }
    }
    fn preview(&self, id: &str) -> Result<(), String> {
        let mut state = lock(&self.state);
        let song = state.found.iter().find(|f| f.song.key() == id).ok_or("请先搜索歌词")?.song.clone();
        state.preview = Some(LyricPreviewDto { id: id.into(), loading: true, ..Default::default() });
        let round = state.round;
        drop(state);
        let shared = self.state.clone();
        std::thread::spawn(move || {
            let answer = find::of_song(&song);
            let mut state = lock(&shared);
            let Some(shown) = state.preview.take().filter(|p| p.id == song.key()) else { return };
            if state.round != round {
                return;
            }
            let mut new = LyricPreviewDto { loading: false, ..shown };
            match answer {
                Ok(tracks) => {
                    let media = find::lines(&tracks);
                    (new.words, new.translation, new.roman) = (media.has_words, media.has_translation, media.has_roman);
                    new.lines = super::lyric_lines(media).into();
                }
                Err(e) => new.error = e.to_string(),
            }
            state.preview = Some(new);
            drop(state);
            lx_runtime::pulse::wake();
        });
        Ok(())
    }
    pub fn close(&self) {
        let mut state = lock(&self.state);
        let round = state.round + 1;
        *state = State { round, ..Default::default() };
    }
    /// Called with every new song. Returns how far its lines are moved.
    pub fn playing(&mut self, song: &Song, gate: &dyn PluginGate) -> i32 {
        let choice = find::choice(song).filter(|_| gate.is_plugin_enabled(ID)).unwrap_or_default();
        self.chosen = describe(&choice);
        // The search belongs to the song before.
        if lock(&self.state).song.as_ref().is_some_and(|s| s.key() != song.key()) {
            self.close();
        }
        choice.offset
    }
    /// The lyrics to use now that they have arrived.
    pub fn poll(&self, gate: &dyn PluginGate) -> Option<LyricFinderAction> {
        let mut state = lock(&self.state);
        if state.song.is_none() {
            return None;
        }
        if !gate.is_plugin_enabled(ID) {
            drop(state);
            self.close();
            return None;
        }
        let ready = state.preview.as_ref().is_some_and(|p| !p.loading && p.id == state.wanted);
        let id = ready.then(|| std::mem::take(&mut state.wanted)).filter(|id| !id.is_empty())?;
        state.preview.as_ref().is_some_and(|p| p.error.is_empty()).then_some(LyricFinderAction::Use { id })
    }
    /// Keeps how far the lines of a song are moved.
    pub fn moved(&self, song: &Song, offset: i32, gate: &dyn PluginGate) -> Result<(), String> {
        if !gate.is_plugin_enabled(ID) {
            return Ok(());
        }
        let choice = Choice { offset, ..find::choice(song).unwrap_or_default() };
        find::choose(song, &choice).map_err(|e| e.to_string())
    }
    /// `true` when the lyrics of the playing song have to be loaded again.
    pub fn apply(&mut self, action: &LyricFinderAction, gate: &dyn PluginGate, playing: Option<&Song>) -> Result<bool, String> {
        if !gate.is_plugin_enabled(ID) {
            return Err("歌词搜索插件已停用，请在插件中心启用".into());
        }
        let song = || playing.ok_or("还没有播放歌曲");
        let choose = |choice: Choice| -> Result<bool, String> {
            find::choose(song()?, &choice).map_err(|e| e.to_string())?;
            Ok(true)
        };
        match action {
            LyricFinderAction::Open => {
                let song = song()?;
                let mut state = lock(&self.state);
                if state.song.as_ref().is_some_and(|s| s.key() == song.key()) {
                    return Ok(false);
                }
                state.text = find::words(song);
                state.source = "all".into();
                state.song = Some(song.clone());
                self.search(state);
            }
            LyricFinderAction::Search { text, source } => {
                let song = song()?;
                if !matches!(source.as_str(), "" | "all") && !find::platforms().contains(&source.as_str()) {
                    return Err("没有这个平台".into());
                }
                let mut state = lock(&self.state);
                if state.song.as_ref().is_none_or(|s| s.key() != song.key()) {
                    state.text = find::words(song);
                    state.source = "all".into();
                    state.song = Some(song.clone());
                }
                if !text.trim().is_empty() {
                    state.text = text.trim().chars().take(100).collect();
                }
                if !source.is_empty() {
                    state.source = source.clone();
                }
                self.search(state);
            }
            LyricFinderAction::Preview { id } => self.preview(id)?,
            LyricFinderAction::Use { id } => {
                let ready = lock(&self.state).preview.as_ref().is_some_and(|p| p.id == *id && !p.lines.is_empty());
                if !ready {
                    self.preview(id)?;
                    lock(&self.state).wanted = id.clone();
                    return Ok(false);
                }
                let found = lock(&self.state).found.iter().find(|f| f.song.key() == *id).map(|f| f.song.clone()).ok_or("请先搜索歌词")?;
                return choose(Choice { song: Some(found.info().map_err(|e| e.to_string())?), ..Default::default() });
            }
            LyricFinderAction::Import { path } => {
                let path = std::path::Path::new(path);
                let tracks = find::read_file(path).map_err(|e| e.to_string())?;
                let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                return choose(Choice { tracks: Some(tracks), file, ..Default::default() });
            }
            LyricFinderAction::Write { text, file } => {
                if text.len() > 2 * 1024 * 1024 {
                    return Err("歌词不能超过 2 MB".into());
                }
                return choose(Choice { tracks: Some(find::read(text).map_err(|e| e.to_string())?), file: file.chars().take(200).collect(), ..Default::default() });
            }
            LyricFinderAction::Restore => {
                find::forget(song()?).map_err(|e| e.to_string())?;
                return choose(Choice::default());
            }
            LyricFinderAction::Close => self.close(),
        }
        Ok(false)
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> LyricFinderDto {
        let state = lock(&self.state);
        let song = state.song.as_ref();
        LyricFinderDto {
            enabled: gate.is_plugin_enabled(ID),
            open: song.is_some(),
            title: song.map(|s| s.name.clone()).unwrap_or_default(),
            artist: song.map(|s| s.artist.clone()).unwrap_or_default(),
            text: state.text.clone(),
            source: state.source.clone(),
            loading: state.waiting > 0,
            failed: state.failed.clone(),
            found: state.shown.clone(),
            preview: state.preview.clone().unwrap_or_default(),
            chosen: self.chosen.clone(),
        }
    }
}
