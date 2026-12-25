//! Snapshots are taken many times a second. Parts that did not change are shared, not built again.
use std::{
    cell::RefCell,
    ops::{Deref, DerefMut},
    sync::Arc,
};

pub type Shared<T> = Arc<Vec<T>>;

/// Counts how often its value may have changed.
#[derive(Debug, Default)]
pub struct Watched<T> {
    value: T,
    version: u64,
}
impl<T> Watched<T> {
    pub fn new(value: T) -> Self {
        Self { value, version: 0 }
    }
    pub fn version(&self) -> u64 {
        self.version
    }
}
impl<T> Deref for Watched<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}
impl<T> DerefMut for Watched<T> {
    fn deref_mut(&mut self) -> &mut T {
        self.version += 1;
        &mut self.value
    }
}

/// The last result of a computation, kept while its key stays the same.
#[derive(Debug)]
pub struct Memo<K, V>(RefCell<Option<(K, V)>>);
impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Self(RefCell::new(None))
    }
}
impl<K: PartialEq, V: Clone> Memo<K, V> {
    pub fn get(&self, key: K, make: impl FnOnce() -> V) -> V {
        if let Some((old, value)) = &*self.0.borrow() {
            if *old == key {
                return value.clone();
            }
        }
        let value = make();
        *self.0.borrow_mut() = Some((key, value.clone()));
        value
    }
    pub fn clear(&self) {
        *self.0.borrow_mut() = None;
    }
}
#[test]
fn computes_once_per_key() {
    let (memo, calls) = (Memo::default(), std::cell::Cell::new(0));
    let mut list = Watched::new(vec![1]);
    let get = |list: &Watched<Vec<i32>>| memo.get(list.version(), || { calls.set(calls.get() + 1); Arc::new(list.to_vec()) });
    assert!(Arc::ptr_eq(&get(&list), &get(&list)));
    list.push(2);
    assert_eq!((get(&list).len(), calls.get()), (2, 2));
}

/// The very same list, or nothing both times.
pub fn same<T>(a: &Shared<T>, b: &Shared<T>) -> bool {
    Arc::ptr_eq(a, b) || a.is_empty() && b.is_empty()
}
macro_rules! lists {
    ($($($name:ident).+),+ $(,)?) => {
        fn without_lists(snap: &crate::KernelSnapshot) -> crate::KernelSnapshot {
            let mut rest = snap.clone();
            $(rest.$($name).+ = Default::default();)+
            rest
        }
        /// Names of the lists that are not the very same.
        fn other_lists(a: &crate::KernelSnapshot, b: &crate::KernelSnapshot) -> Vec<&'static str> {
            let mut out = Vec::new();
            $(if !same(&a.$($name).+, &b.$($name).+) { out.push(stringify!($($name).+)); })+
            out
        }
    };
}
lists! {
    plugins,
    market.items,
    presets,
    playlists,
    sidebar_groups,
    tracks,
    recent,
    scripts,
    ui.entries,
    ui.changes,
    ui.styles,
    ui.pages,
    charts,
    plaza.hot,
    plaza.groups,
    plaza.lists,
    search_songlists,
    search.hot,
    hotkeys.list,
    sound.equalizer.curves,
    sound.rooms.list,
    audio_devices,
    lyrics_lines,
    sing.lines,
    downloads,
    transfers.formats,
    transfers.conversions,
    lyric_finder.found,
    lyric_finder.preview.lines,
    comments.hot.list,
    comments.new.list,
}

/// What a snapshot looks like on screen, apart from the playing position.
pub struct Look {
    seen: crate::KernelSnapshot,
    rest: String,
}
impl Look {
    pub fn of(snap: &crate::KernelSnapshot) -> Self {
        let mut rest = without_lists(snap);
        rest.audit_log.clear();
        rest.playback.position_ms = 0;
        rest.playback.position_sec = 0;
        // Holding on to the lists keeps their addresses from being used again.
        Self { seen: snap.clone(), rest: serde_json::to_string(&rest).unwrap_or_default() }
    }
    /// What is not the same, for finding out why a window keeps drawing.
    pub fn changes(&self, other: &Self) -> Vec<String> {
        let mut out: Vec<String> = other_lists(&self.seen, &other.seen).into_iter().map(String::from).collect();
        let parts = |l: &Self| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&l.rest).unwrap_or_default();
        let (a, b) = (parts(self), parts(other));
        out.extend(a.iter().filter(|(k, v)| b.get(*k) != Some(v)).map(|(k, v)| format!("{k}: {v} -> {}", b.get(k).cloned().unwrap_or_default())));
        out
    }
}
impl PartialEq for Look {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (&self.seen, &other.seen);
        other_lists(a, b).is_empty()
            && match (&a.artwork, &b.artwork) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
            && self.rest == other.rest
    }
}
