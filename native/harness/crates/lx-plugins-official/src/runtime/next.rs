//! The next song as plugins choose it: a mode of their own, or another way for the usual ones.
use super::*;
use lx_runtime::bus;
use serde_json::{json, Value};

/// Asked for as soon as a song begins, so that a plugin has the length of a song to think.
type Key = (String, usize, usize, String);
pub(super) type Plan = Arc<std::sync::Mutex<Option<(Key, Option<usize>)>>>;
/// More songs than this are not sent along each time.
const MANY: usize = 5000;

impl OfficialRuntime {
    /// Place in the list of modes, those of plugins behind the usual ones.
    pub(super) fn mode_now(&self) -> usize {
        let own = self.own_mode.as_ref().and_then(|id| bus::modes().iter().position(|m| m.id == *id));
        own.map_or(self.active_mode_idx, |i| MODES.len() + i)
    }
    fn mode_id(&self) -> String {
        match &self.own_mode {
            Some(id) if self.mode_now() >= MODES.len() => id.clone(),
            _ => MODES[self.active_mode_idx].0.into(),
        }
    }
    fn next_args(&self, view: &View, cur: usize, manual: bool, usual: Option<usize>) -> Value {
        let songs = if view.len() > MANY { Vec::new() } else { view.all_songs().unwrap_or_default() };
        let songs: Vec<Value> = songs.iter().map(|s| json!({ "id": s.key(), "name": s.name, "singer": s.artist, "album": s.album, "duration": parse_duration_sec(&s.length) })).collect();
        json!({ "mode": self.mode_id(), "index": cur, "count": view.len(), "manual": manual, "failed": manual && self.failed, "songs": songs, "played": self.shuffle.past(), "usual": usual })
    }
    fn read_next(said: Option<Result<Value, String>>, len: usize) -> Option<Option<usize>> {
        match said?.ok()? {
            Value::Null => Some(None),
            v => Some(Some(v.as_u64().map(|n| n as usize).filter(|n| *n < len)?)),
        }
    }
    /// What a plugin says. `None` when none is asked or none knows.
    pub(super) fn next_by_plugin(&mut self, view: &View, cur: usize, manual: bool, usual: Option<usize>) -> Option<Option<usize>> {
        let mode = self.mode_id();
        if !bus::takes("next", &json!({ "mode": mode })) {
            return None;
        }
        let key = (self.playback_list.clone(), view.len(), cur, mode);
        let plan = self.plan.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((_, planned)) = plan.filter(|p| !manual && p.0 == key) {
            return Some(planned);
        }
        // The player stands still meanwhile, so not for long.
        let args = self.next_args(view, cur, manual, usual);
        Self::read_next(bus::ask("next", &args, Duration::from_secs(2)), view.len())
    }
    /// Asks ahead for what follows the song that begins now.
    pub(super) fn plan_next(&mut self) {
        *self.plan.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let (Some(view), Some(cur)) = (self.playback_view.clone(), self.current_idx) else { return };
        let mode = self.mode_id();
        if !bus::takes("next", &json!({ "mode": mode })) || cur >= view.len() {
            return;
        }
        let usual = self.compute_next_index(cur, view.len(), false);
        let args = self.next_args(&view, cur, false, usual);
        let (plan, key) = (self.plan.clone(), (self.playback_list.clone(), view.len(), cur, mode));
        std::thread::spawn(move || {
            if let Some(next) = Self::read_next(bus::ask("next", &args, bus::PATIENCE), view.len()) {
                *plan.lock().unwrap_or_else(|e| e.into_inner()) = Some((key, next));
            }
        });
    }
}
