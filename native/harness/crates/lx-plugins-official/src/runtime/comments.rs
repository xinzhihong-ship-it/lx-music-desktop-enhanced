//! Official plugin `integration.song-comments`. Nothing is asked before the comments are opened.
use lx_contract::{platform_name, CommentAction, CommentDto, CommentPartDto, CommentsDto, PluginGate};
use lx_runtime::{comments, library::Song};
use std::sync::{Arc, Mutex, MutexGuard};

pub(super) const ID: &str = "integration.song-comments";

#[derive(Default)]
struct Part {
    shown: CommentPartDto,
    page: u64,
    token: String,
}
#[derive(Default)]
struct State {
    song: Option<Song>,
    /// Grows whenever older answers become useless.
    round: u64,
    parts: [Part; 2],
}
#[derive(Default)]
pub(super) struct Comments {
    state: Arc<Mutex<State>>,
    /// Shows the comments of whatever plays.
    follow: bool,
}

fn dto(c: comments::Comment) -> CommentDto {
    CommentDto {
        user: c.user,
        avatar: c.avatar,
        text: c.text,
        time: c.time,
        place: c.place,
        likes: c.likes,
        pictures: c.pictures,
        replies: c.replies.into_iter().map(dto).collect(),
    }
}

impl Comments {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn load(&self, hot: bool) {
        let mut state = self.state();
        let Some(song) = state.song.clone() else { return };
        let round = state.round;
        let part = &mut state.parts[usize::from(hot)];
        if part.shown.loading {
            return;
        }
        part.shown.loading = true;
        part.shown.error.clear();
        let (page, token) = (part.page + 1, part.token.clone());
        drop(state);
        let shared = self.state.clone();
        std::thread::spawn(move || {
            // The servers refuse now and then, the original asks three times too.
            let mut answer = comments::page(&song, hot, page, &token);
            for _ in 0..2 {
                if answer.is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(400));
                answer = comments::page(&song, hot, page, &token);
            }
            let mut state = shared.lock().unwrap_or_else(|e| e.into_inner());
            if state.round != round {
                return;
            }
            let part = &mut state.parts[usize::from(hot)];
            part.shown.loading = false;
            match answer {
                Ok(found) => {
                    let mut list = part.shown.list.to_vec();
                    list.extend(found.list.into_iter().map(dto));
                    part.shown.total = found.total.max(list.len() as u64);
                    part.shown.list = list.into();
                    part.shown.more = found.next.is_some();
                    part.page = page;
                    part.token = found.next.unwrap_or_default();
                }
                Err(e) => part.shown.error = e.to_string(),
            }
            drop(state);
            lx_runtime::pulse::wake();
        });
    }
    fn show(&self, song: Song) {
        let mut state = self.state();
        let round = state.round + 1;
        let ask = comments::available(&song);
        *state = State { song: Some(song), round, ..Default::default() };
        drop(state);
        if ask {
            self.load(true);
            self.load(false);
        }
    }
    pub fn close(&mut self) {
        self.follow = false;
        let mut state = self.state();
        let round = state.round + 1;
        *state = State { round, ..Default::default() };
    }
    /// Moves on with the playing song.
    pub fn poll(&mut self, gate: &dyn PluginGate, playing: Option<&Song>) {
        let shown = self.state().song.as_ref().map(Song::key);
        if shown.is_some() && !gate.is_plugin_enabled(ID) {
            return self.close();
        }
        if let (true, Some(song)) = (self.follow, playing) {
            if shown.as_deref() != Some(song.key().as_str()) {
                self.show(song.clone());
            }
        }
    }
    /// `track` finds a song of the current list.
    pub fn apply(&mut self, action: &CommentAction, gate: &dyn PluginGate, playing: Option<&Song>, track: impl Fn(&str) -> Option<Song>) -> Result<(), String> {
        if !gate.is_plugin_enabled(ID) {
            return Err("歌曲评论插件已停用，请在插件中心启用".into());
        }
        match action {
            CommentAction::Open { track_id } => {
                let song = match track_id {
                    Some(id) => track(id).ok_or("当前列表里没有这首歌")?,
                    None => playing.cloned().ok_or("还没有播放歌曲")?,
                };
                self.follow = track_id.is_none();
                let same = self.state().song.as_ref().is_some_and(|s| s.key() == song.key());
                if !same {
                    self.show(song);
                }
            }
            CommentAction::More { hot } => {
                let wanted = {
                    let state = self.state();
                    let part = &state.parts[usize::from(*hot)].shown;
                    part.more || !part.error.is_empty()
                };
                if wanted {
                    self.load(*hot);
                }
            }
            CommentAction::Refresh => {
                let song = self.state().song.clone().ok_or("还没有打开评论")?;
                self.show(song);
            }
            CommentAction::Close => self.close(),
        }
        Ok(())
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> CommentsDto {
        let state = self.state();
        let source = state.song.as_ref().and_then(|s| s.info().ok()).and_then(|v| v["source"].as_str().map(str::to_owned));
        CommentsDto {
            enabled: gate.is_plugin_enabled(ID),
            open: state.song.is_some(),
            available: state.song.as_ref().is_some_and(comments::available),
            title: state.song.as_ref().map(|s| s.name.clone()).unwrap_or_default(),
            platform: source.map(|s| platform_name(&s).into()).unwrap_or_default(),
            hot: state.parts[1].shown.clone(),
            new: state.parts[0].shown.clone(),
        }
    }
}
