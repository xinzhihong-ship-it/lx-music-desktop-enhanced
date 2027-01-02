//! The list that plays, as a list one can look at and change, and playing a whole list at once.
use super::*;
use lx_contract::{PlayQueueDto, PlayingListDto, QueueAction};
use lx_runtime::lists::Taken;
use std::collections::HashMap;

/// A list that no longer is the one it came from, since songs were taken out of it or moved here.
const CHANGED: &str = "playing:";

/// The first playable entry can be behind blocked songs. Keep its database
/// position, not just its title or the assumption that it was at index zero.
#[derive(Clone)]
struct Consumed {
    taken: Taken,
    revision: u64,
}

/// An edit of the live queue is separate from its source playlist. The
/// original view is shared, not copied, and only the deleted item is ever
/// reinserted if another device has since edited this queue.
#[derive(Clone)]
pub(super) struct Removed {
    list: String,
    view: Option<View>,
    neighbours: [Option<String>; 2],
    place: usize,
    song: Song,
    shuffle: shuffle::Shuffle,
    resume_ms: Option<u64>,
    version: u64,
    consumed: Option<Consumed>,
    edit: u64,
    revision: u64,
}

impl Removed {
    pub(super) fn relocated(&mut self, changes: &[(String, Song)]) {
        let changed: HashMap<_, _> = changes.iter().map(|(key, song)| (key.as_str(), song)).collect();
        if let Some(&song) = changed.get(self.song.key().as_str()) {
            self.song = song.clone();
        }
        for key in self.neighbours.iter_mut().flatten() {
            if let Some(song) = changed.get(key.as_str()) {
                *key = song.key();
            }
        }
        // The old view can have other paths that no longer exist. Merge into
        // the updated live view instead of reading old database keys again.
        self.view = None;
        if let Some(consumed) = &mut self.consumed {
            consumed.taken.relocated(&changed);
            // moved_files itself invalidates the waiting list once. Do not
            // forgive any other device's intervening edit to that list.
            consumed.revision += 1;
        }
    }

    fn can_resume(&self, version: u64, waiting: u64) -> bool {
        self.version == version && self.consumed.as_ref().is_none_or(|c| c.revision == waiting)
    }
}

impl OfficialRuntime {
    /// A detached queue no longer follows its source list. Names in it still
    /// follow local files that have moved, without changing the current index.
    pub(super) fn relocate_playing_queue(&mut self, changes: &[(String, Song)]) {
        if !self.playback_list.starts_with(CHANGED) {
            return;
        }
        let Some(view) = &self.playback_view else { return };
        let changed: HashMap<_, _> = changes.iter().map(|(key, song)| (key.as_str(), song)).collect();
        // Detached queues are always in-memory song lists (see own_songs).
        let Ok(mut songs) = view.all_songs() else { return };
        let mut moved = false;
        for song in &mut songs {
            if let Some(&new) = changed.get(song.key().as_str()) {
                *song = new.clone();
                moved = true;
            }
        }
        if moved {
            if let Ok(view) = Library::Songs(Arc::new(songs)).search("") {
                self.playback_view = Some(view);
                self.list_edits += 1;
                self.prepared.clear();
                self.plan_next();
                self.folia.hub.list_changed();
            }
        }
    }

    pub(super) fn step(&mut self, next: bool, manual: bool, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        self.step_with_receipt(next, manual, gate).map(|(message, _)| message)
    }

    /// Return only the entry actually consumed by this step. A queue removal
    /// keeps the receipt for undo, ordinary next/previous commands drop it.
    fn step_with_receipt(&mut self, next: bool, manual: bool, gate: &dyn PluginGate) -> Result<(Option<String>, Option<Consumed>), String> {
        if manual && !self.failed {
            self.chose(PlayOrigin::ManualStep);
        } else {
            self.origin = PlayOrigin::Continuous;
        }
        if next && gate.is_plugin_enabled("library.native-sqlite") {
            if let Some(song) = self.queued_song(gate) {
                let db = self.library(gate)?;
                let taken = db.take(QUEUE, Some(&[song.key()])).map_err(|e| e.to_string())?;
                if taken.is_empty() {
                    return Err("待播清单已经变了，请再试一次".into());
                }
                let revision = store::queue_revision();
                return match self.play_direct_song(song, gate) {
                    Ok(message) => Ok((message, Some(Consumed { taken, revision }))),
                    Err(error) => {
                        db.put_back(&taken).map_err(|e| e.to_string())?;
                        Err(error)
                    }
                };
            }
        }
        self.step_in_list(next, manual, gate).map(|message| (message, None))
    }

    pub(super) fn restore_queue(&mut self, item: Removed, gate: &dyn PluginGate) -> Result<(), String> {
        const CHANGED_LIST: &str = "播放列表已经变了，请再试一次";
        let list = self.playback_list.strip_prefix(CHANGED).ok_or(CHANGED_LIST)?;
        if list != item.list.strip_prefix(CHANGED).unwrap_or(&item.list) {
            return Err(CHANGED_LIST.into());
        }
        let now = self.playback_view.clone().ok_or(CHANGED_LIST)?;
        let key = item.song.key();
        if now.position(&key).is_some() {
            return Err(CHANGED_LIST.into());
        }
        let unchanged = item.can_resume(self.player_tx.version(), store::queue_revision());
        let original = item.view.filter(|_| self.list_edits == item.edit && item.revision == store::revision());
        let same = original.is_some();
        let (view, list, place) = if let Some(view) = original {
            (view, item.list, item.place)
        } else {
            let mut songs = now.all_songs().map_err(|e| e.to_string())?;
            let [before, after] = item.neighbours;
            let place = after.and_then(|k| now.position(&k))
                .or_else(|| before.and_then(|k| now.position(&k)).map(|i| i + 1))
                .unwrap_or(item.place.min(songs.len()));
            songs.insert(place, item.song);
            let view = Library::Songs(Arc::new(songs)).search("").map_err(|e| e.to_string())?;
            (view, self.playback_list.clone(), place)
        };
        if let Some(ms) = item.resume_ms.filter(|_| unchanged) {
            if let Some(consumed) = &item.consumed {
                self.library(gate)?.put_back(&consumed.taken).map_err(|e| e.to_string())?;
            }
            self.chose(PlayOrigin::Selection);
            self.play_index_at(view, place, list, ms, gate)?;
        } else {
            let current = self.current_song.as_ref().filter(|_| !self.interlude).map(Song::key)
                .or_else(|| now.key(self.current_idx?));
            self.current_idx = if self.interlude && item.consumed.is_some() {
                // A later seek/pause kept the interlude. It interrupted the
                // song that just came back, so continue after that song.
                Some(place)
            } else {
                current.and_then(|k| view.position(&k))
            };
            self.playback_view = Some(view);
            self.playback_list = list;
        }
        self.shuffle = if same && unchanged { item.shuffle } else { Default::default() };
        self.list_edits += 1;
        self.plan_next();
        self.folia.hub.list_changed();
        Ok(())
    }

    /// Plays the list on screen or one of the own lists, from its first song or mixed.
    pub(super) fn play_all(&mut self, shuffle: bool, list_id: &str, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let (view, list) = match list_id.strip_prefix("native:") {
            None if list_id == LOCAL => {
                let songs = self.library(gate)?.of_this_computer().map_err(|e| e.to_string())?;
                (Library::Songs(std::sync::Arc::new(songs)).search("").ok(), list_id.to_owned())
            }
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
        self.chose(PlayOrigin::Continuous);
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
                self.chose(PlayOrigin::Selection);
                self.play_index(view, *place, self.playback_list.clone(), gate)
            }
            QueueAction::Remove { place, track_id } => {
                let view = seen(self, *place, track_id)?;
                if view.len() == 1 {
                    return Err("播放列表里只剩这一首了".into());
                }
                let mut songs = view.all_songs().map_err(error)?;
                let song = songs.remove(*place);
                let list = self.playback_list.clone();
                let shuffle = self.shuffle.clone();
                let active = self.current_idx == Some(*place) && !self.interlude && (self.playing || self.loading);
                let resume_ms = active.then(|| self.position_now());
                let consumed = if active { self.step_with_receipt(true, true, gate)?.1 } else { None };
                let left = songs.len();
                self.own_songs(songs, gate)?;
                self.current_idx = self.current_idx.map(|at| if at > *place { at - 1 } else { at.min(left - 1) });
                self.shuffle = Default::default();
                let neighbours = [place.checked_sub(1).and_then(|i| view.key(i)), view.key(*place + 1)];
                self.cards.removed(&self.screens.now, Removed {
                    list, view: Some(view), neighbours, place: *place, song, shuffle, resume_ms,
                    version: self.player_tx.version(), consumed,
                    edit: self.list_edits, revision: store::revision(),
                });
                self.plan_next();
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
                self.chose(PlayOrigin::Selection);
                let done = self.play_direct_song(song.clone(), gate)?;
                self.forget_later(&song)?;
                Ok(done)
            }
            QueueAction::RemoveLater { track_id } => {
                let song = self.waiting(gate).into_iter().find(|s| s.key() == *track_id).ok_or(GONE)?;
                let db = self.library(gate)?;
                let taken = db.take(QUEUE, Some(&[song.key()])).map_err(error)?;
                self.cards.taken(&self.screens.now, "已从待播清单移除", taken);
                self.prepared.clear();
                self.reload_shared();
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

#[cfg(test)]
mod tests {
    use super::*;

    fn removed() -> Removed {
        let [before, song, after] = ["first.wav", "second.wav", "third.wav"].map(|p| Song::from_file(p.into()));
        let neighbours = [Some(before.key()), Some(after.key())];
        let view = Library::Songs(Arc::new(vec![before, song.clone(), after])).search("").unwrap();
        Removed {
            list: LOCAL.into(), view: Some(view), neighbours, place: 1, song,
            shuffle: Default::default(), resume_ms: Some(3000), version: 5,
            consumed: None, edit: 2, revision: 3,
        }
    }

    #[test]
    fn a_later_playback_decision_wins_even_on_the_same_song() {
        let mut item = removed();
        assert!(item.can_resume(5, 20));
        assert!(!item.can_resume(6, 20));
        // A pause followed by a resume can leave the visible state identical.
        assert!(!item.can_resume(7, 20));
        item.consumed = Some(Consumed { taken: Taken::default(), revision: 20 });
        assert!(item.can_resume(5, 20));
        assert!(!item.can_resume(6, 20));
        assert!(!item.can_resume(5, 21));
    }

    #[test]
    fn a_waiting_song_returns_in_place_and_follows_relocation() {
        let mut item = removed();
        let db = Store::open(Path::new(":memory:")).unwrap();
        let [blocked, next, last] = ["blocked.wav", "next.wav", "last.wav"].map(|p| Song::from_file(p.into()));
        db.add(QUEUE, &[blocked.clone(), next.clone(), last.clone()]).unwrap();
        let taken = db.take(QUEUE, Some(&[next.key()])).unwrap();
        assert_eq!(db.keys(QUEUE, "").unwrap(), [blocked.key(), last.key()]);
        item.consumed = Some(Consumed { taken, revision: 20 });
        let [before, song, after, waiting] = ["new-first.wav", "new-second.wav", "new-third.wav", "new-next.wav"]
            .map(|p| Song::from_file(p.into()));
        item.relocated(&[
            (item.neighbours[0].clone().unwrap(), before.clone()),
            (item.song.key(), song.clone()),
            (item.neighbours[1].clone().unwrap(), after.clone()),
            (next.key(), waiting.clone()),
        ]);
        assert!(item.view.is_none());
        assert_eq!(item.song.key(), song.key());
        assert_eq!(item.neighbours, [Some(before.key()), Some(after.key())]);
        assert!(item.can_resume(5, 21));
        assert!(!item.can_resume(5, 22));
        db.put_back(&item.consumed.unwrap().taken).unwrap();
        let keys = db.keys(QUEUE, "").unwrap();
        assert_eq!(keys, [blocked.key(), waiting.key(), last.key()]);
        assert_eq!(db.fetch(QUEUE, keys.iter()).unwrap()[1].key(), waiting.key());
    }
}
