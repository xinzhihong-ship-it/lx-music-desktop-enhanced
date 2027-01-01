//! The list that plays, as a list one can look at and change, and playing a whole list at once.
use super::*;
use lx_contract::{PlayQueueDto, PlayingListDto, QueueAction};

/// A list that no longer is the one it came from, since songs were taken out of it or moved here.
const CHANGED: &str = "playing:";

impl OfficialRuntime {
    /// Plays the list on screen or one of the own lists, from its first song or mixed.
    pub(super) fn play_all(&mut self, shuffle: bool, list_id: &str, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let (view, list) = match list_id.strip_prefix("native:") {
            None if !list_id.is_empty() => return Err("歌单不存在".into()),
            None => (self.current_view.clone(), self.active_playlist_id.clone()),
            Some(id) => {
                let error = |e: Box<dyn std::error::Error>| e.to_string();
                if !self.library(gate)?.lists().map_err(error)?.iter().any(|l| l.id == id) {
                    return Err("歌单不存在".into());
                }
                (Some(Library::Saved(self.store_path.clone().unwrap_or_default(), id.into()).search("").map_err(error)?), list_id.to_owned())
            }
        };
        let view = view.filter(|v| !v.is_empty()).ok_or("列表里还没有歌曲")?;
        // Mixed, one song over and over, or stopping after one song is not the whole list.
        let mode = match self.active_mode_idx {
            _ if shuffle => 2,
            2..=4 => 1,
            mode => mode,
        };
        // The mode of a plugin decides for itself what comes after the first song.
        let stays = !shuffle && self.mode_now() >= lx_runtime::player::MODES.len();
        if !stays && mode != self.mode_now() {
            self.handle(&KernelCommand::SetPlaybackMode { index: mode }, gate)?;
        }
        self.shuffle = Default::default();
        self.error_skip_streak = 0;
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().subsec_nanos() as usize;
        let start = if shuffle { (seed / 97) % view.len() } else { 0 };
        for at in (start..view.len()).chain(0..start) {
            if !self.hides(&view.song(at).map_err(|e| e.to_string())?, gate) {
                return self.play_index(view, at, list, gate);
            }
        }
        Err("当前列表的歌曲已全部屏蔽".into())
    }
    pub(super) fn playing_list(&self) -> PlayingListDto {
        PlayingListDto {
            id: self.playback_list.clone(),
            len: self.playback_view.as_ref().map_or(0, View::len),
            at: self.current_idx.filter(|_| !self.interlude),
            rev: self.list_edits + store::queue_revision(),
        }
    }
    fn waiting(&self, gate: &dyn PluginGate) -> Vec<Song> {
        let songs = || {
            let db = Store::open(self.store_path.as_ref()?).ok()?;
            let keys = db.keys(QUEUE, "").ok()?;
            db.fetch(QUEUE, keys.iter().take(200)).ok()
        };
        gate.is_plugin_enabled("library.native-sqlite").then(songs).flatten().unwrap_or_default()
    }
    pub(super) fn show_queue(&self, first: Option<usize>, count: usize, gate: &dyn PluginGate) -> PlayQueueDto {
        let title = || {
            let own = self.playback_list.strip_prefix("native:")?;
            let lists = Store::open(self.store_path.as_ref()?).ok()?.lists().ok()?;
            lists.into_iter().find(|l| l.id == own).map(|l| store::shown_name(&l.id, l.name))
        };
        let title = title().unwrap_or_else(|| if self.playback_list == "downloads:done" { "已下载的歌曲".into() } else { self.playback_title.clone() });
        let later = self.waiting(gate).iter().map(|s| self.song_to_track(s)).collect();
        let Some(view) = &self.playback_view else { return PlayQueueDto { title, later, ..Default::default() } };
        let count = count.clamp(1, 500);
        let first = first.unwrap_or_else(|| self.current_idx.unwrap_or(0).saturating_sub(count / 5)).min(view.len().saturating_sub(count));
        let songs = view.part(first, count).unwrap_or_default().iter().map(|s| self.song_to_track(s)).collect();
        PlayQueueDto { title, total: view.len(), first, songs, now: self.playing_list().at, later, ..Default::default() }
    }
    pub(super) fn find_queued(&self, words: &str, count: usize, gate: &dyn PluginGate) -> PlayQueueDto {
        let mut out = self.show_queue(Some(0), 1, gate);
        out.songs.clear();
        let words = words.trim().to_lowercase();
        out.later.retain(|t| [&t.title, &t.artist, &t.album].iter().any(|s| s.to_lowercase().contains(&words)));
        let mut found = 0;
        if let Some(songs) = self.playback_view.as_ref().and_then(|v| v.all_songs().ok()) {
            for (place, song) in songs.iter().enumerate().filter(|(_, s)| has(s, &words)) {
                found += 1;
                if out.songs.len() < count.clamp(1, 500) {
                    out.places.push(place);
                    out.songs.push(self.song_to_track(song));
                }
            }
        }
        out.found = Some(found);
        out
    }
    pub(super) fn change_queue(&mut self, action: &QueueAction, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        const GONE: &str = "播放列表已经变了，请再试一次";
        let error = |e: Box<dyn std::error::Error>| e.to_string();
        let seen = |rt: &Self, place: usize, id: &str| {
            let view = rt.playback_view.clone().filter(|v| v.key(place).as_deref() == Some(id));
            view.ok_or_else(|| GONE.to_string())
        };
        match action {
            QueueAction::Play { place, track_id } => {
                let view = seen(self, *place, track_id)?;
                self.error_skip_streak = 0;
                self.play_index(view, *place, self.playback_list.clone(), gate)
            }
            QueueAction::Remove { place, track_id } => {
                let view = seen(self, *place, track_id)?;
                if view.len() == 1 {
                    return Err("播放列表里只剩这一首了".into());
                }
                // The song that sounds makes way for the next one first.
                if self.current_idx == Some(*place) && !self.interlude && (self.playing || self.loading) {
                    self.step(true, true, gate)?;
                }
                let mut songs = view.all_songs().map_err(error)?;
                songs.remove(*place);
                let left = songs.len();
                self.own_songs(songs, gate)?;
                self.current_idx = self.current_idx.map(|at| if at > *place { at - 1 } else { at.min(left - 1) });
                self.shuffle = Default::default();
                Ok(None)
            }
            QueueAction::Move { place, track_id, to } => {
                let view = seen(self, *place, track_id)?;
                let to = (*to).min(view.len() - 1);
                if to == *place {
                    return Ok(None);
                }
                let mut songs = view.all_songs().map_err(error)?;
                let song = songs.remove(*place);
                songs.insert(to, song);
                self.own_songs(songs, gate)?;
                self.current_idx = self.current_idx.map(|at| shuffle::shifted(at, *place, to));
                self.shuffle.moved(&self.playback_list, *place, to);
                Ok((self.active_mode_idx == 2).then(|| "顺序已调整，随机播放时不按这个顺序".into()))
            }
            QueueAction::PlayLater { track_id } => {
                let song = self.waiting(gate).into_iter().find(|s| s.key() == *track_id).ok_or(GONE)?;
                let done = self.play_direct_song(song.clone(), gate)?;
                self.forget_later(&song)?;
                Ok(done)
            }
            QueueAction::RemoveLater { track_id } => {
                let song = self.waiting(gate).into_iter().find(|s| s.key() == *track_id).ok_or(GONE)?;
                self.forget_later(&song)?;
                Ok(None)
            }
            QueueAction::MoveLater { track_id, to } => {
                if !self.waiting(gate).iter().any(|s| s.key() == *track_id) {
                    return Err(GONE.into());
                }
                let db = Store::open(self.store_path.as_ref().ok_or("没有打开曲库")?).map_err(error)?;
                db.put_at(QUEUE, std::slice::from_ref(track_id), *to).map_err(error)?;
                self.prepared.clear();
                self.reload_shared();
                Ok(None)
            }
            QueueAction::ClearLater => {
                let action = lx_contract::ListsAction::Clear { list_id: format!("native:{QUEUE}") };
                self.handle(&KernelCommand::Lists { action }, gate)
            }
        }
    }
    /// What plays is a list of its own from here on, no longer the one it came from.
    fn own_songs(&mut self, songs: Vec<Song>, gate: &dyn PluginGate) -> Result<(), String> {
        self.playback_view = Some(Library::Songs(Arc::new(songs)).search("").map_err(|e| e.to_string())?);
        if !self.playback_list.starts_with(CHANGED) {
            self.playback_title = self.show_queue(None, 1, gate).title;
            self.playback_list.insert_str(0, CHANGED);
        }
        self.list_edits += 1;
        // Another song may come next now.
        self.prepared.clear();
        self.folia.hub.list_changed();
        Ok(())
    }
    fn forget_later(&mut self, song: &Song) -> Result<(), String> {
        let db = Store::open(self.store_path.as_ref().ok_or("没有打开曲库")?).map_err(|e| e.to_string())?;
        db.remove(QUEUE, song).map_err(|e| e.to_string())?;
        // The list may be on screen.
        self.reload_shared();
        Ok(())
    }
}
