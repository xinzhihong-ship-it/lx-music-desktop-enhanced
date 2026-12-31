//! A browser asks for the state every second. Lists it already has are left out of the answer.
use lx_contract::{memo::Shared, KernelSnapshot};
use serde::Serialize;
use std::{
    any::Any,
    sync::{Arc, Mutex},
};

/// The list last sent under each name, whether it was empty, and how often it has changed. Holding it keeps its address
/// from being used again, so equal addresses mean equal lists.
static SENT: Mutex<Vec<(&'static str, Arc<dyn Any + Send + Sync>, bool, u64)>> = Mutex::new(Vec::new());

fn stamp<T: Send + Sync + 'static>(name: &'static str, list: &Shared<T>) -> u64 {
    let new: Arc<dyn Any + Send + Sync> = list.clone();
    let mut sent = SENT.lock().unwrap_or_else(|e| e.into_inner());
    match sent.iter_mut().find(|s| s.0 == name) {
        Some((_, old, empty, count)) => {
            if !std::ptr::addr_eq(Arc::as_ptr(old), Arc::as_ptr(&new)) && !(*empty && list.is_empty()) {
                *empty = list.is_empty();
                *old = new;
                *count += 1;
            }
            *count
        }
        None => {
            // Another run of the program must not look like this one.
            let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64 & 0xff_ffff_ffff) * 1000;
            sent.push((name, new, list.is_empty(), start));
            start
        }
    }
}

fn page_id() -> u64 {
    static ID: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *ID.get_or_init(|| {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&(super::UI_HTML, super::PAGES), &mut hash);
        // A number a browser can hold.
        std::hash::Hasher::finish(&hash) >> 12
    })
}

/// `have` is `name:stamp,name:stamp` from an earlier answer. The names left out are in `same`.
pub(super) fn state(mut snap: KernelSnapshot, have: &str) -> Vec<u8> {
    let has = |name: &str, stamp: u64| have.split(',').any(|h| h.split_once(':').is_some_and(|(n, s)| n == name && s.parse() == Ok(stamp)));
    let mut stamps = serde_json::Map::new();
    let mut same = Vec::new();
    macro_rules! each {
        ($($name:literal $($field:ident).+;)*) => {$(
            let now = stamp($name, &snap.$($field).+);
            stamps.insert($name.into(), now.into());
            if has($name, now) {
                snap.$($field).+ = Default::default();
                same.push($name);
            }
        )*};
    }
    each! {
        "plugins" plugins;
        "presets" presets;
        "market.items" market.items;
        "playlists" playlists;
        "sidebar_groups" sidebar_groups;
        "tracks" tracks;
        "recent" recent;
        "home.tracks" home.tracks;
        "scripts" scripts;
        "ui.entries" ui.entries;
        "ui.changes" ui.changes;
        "ui.styles" ui.styles;
        "ui.pages" ui.pages;
        "charts" charts;
        "plaza.hot" plaza.hot;
        "plaza.groups" plaza.groups;
        "plaza.lists" plaza.lists;
        "search_songlists" search_songlists;
        "search.hot" search.hot;
        "hotkeys.list" hotkeys.list;
        "sound.equalizer.curves" sound.equalizer.curves;
        "sound.rooms.list" sound.rooms.list;
        "lyrics_lines" lyrics_lines;
        "sing.lines" sing.lines;
        "downloads" downloads;
        "transfers.formats" transfers.formats;
        "transfers.conversions" transfers.conversions;
        "lyric_finder.found" lyric_finder.found;
        "lyric_finder.preview.lines" lyric_finder.preview.lines;
        "comments.hot.list" comments.hot.list;
        "comments.new.list" comments.new.list;
    }
    #[derive(Serialize)]
    struct Lean {
        stamps: serde_json::Map<String, serde_json::Value>,
        same: Vec<&'static str>,
        /// Another one than the page began with: the program was updated.
        page_id: u64,
        #[serde(flatten)]
        snap: KernelSnapshot,
    }
    serde_json::to_vec(&Lean { stamps, same, page_id: page_id(), snap }).unwrap_or_default()
}

/// Whether a list has this cover. Only then may a page see the picture of a file: naming one is not enough.
pub(super) fn listed(snap: &KernelSnapshot, cover: &str) -> bool {
    snap.playlists.iter().any(|l| l.cover == cover) || snap.tracks.iter().chain(snap.recent.iter()).any(|t| t.cover == cover)
}

/// The cover of the playing song as a bitmap, which needs no encoder.
pub(super) fn cover(snap: &KernelSnapshot) -> Option<Vec<u8>> {
    let art = snap.artwork.as_ref()?;
    let size = 54 + art.bgra.len() as u32;
    let mut out = Vec::with_capacity(size as usize);
    out.extend(b"BM");
    for v in [size, 0, 54, 40, art.width, (art.height as i32).wrapping_neg() as u32, 0x20_0001, 0, 0, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend(&art.bgra);
    Some(out)
}
