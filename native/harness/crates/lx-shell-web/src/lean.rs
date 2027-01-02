//! A browser asks for the state every second. Lists it already has are left out of the answer.
use lx_contract::{memo::Shared, KernelSnapshot};
use serde::Serialize;
use std::{
    any::Any,
    sync::{atomic::{AtomicU64, Ordering}, Arc, Mutex},
};

/// The list last sent under each name, whether it was empty, and how often it has changed. Holding it keeps its address
/// from being used again, so equal addresses mean equal lists.
/// Every device has its own.
static SENT: Mutex<Vec<(String, Lists)>> = Mutex::new(Vec::new());
type Lists = Vec<(&'static str, Arc<dyn Any + Send + Sync>, bool, u64)>;
/// Devices it is kept for. The one that was away longest gets everything again.
const KEPT: usize = 12;

fn stamp<T: Send + Sync + 'static>(sent: &mut Lists, name: &'static str, list: &Shared<T>) -> u64 {
    let new: Arc<dyn Any + Send + Sync> = list.clone();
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

/// HTTP replies can overtake one another. Number the state under the kernel
/// lock, before serializing either form of the reply. Even idle snapshots
/// and snapshots from another audio engine participate in the same order.
#[derive(Serialize)]
pub(super) struct Snapshot {
    web_run: u64,
    pub(super) web_seq: u64,
    #[serde(flatten)]
    snap: KernelSnapshot,
}

static NEXT: AtomicU64 = AtomicU64::new(1);

fn current_web_run() -> u64 {
    use std::sync::OnceLock;
    static RUN: OnceLock<u64> = OnceLock::new();
    *RUN.get_or_init(|| std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_micros() as u64))
}

/// Old pages send no order at all. Partial, duplicate and foreign orders
/// must never fall through to that path, even after NEXT restarts at one.
pub(super) fn catalog_order(who: Option<&str>, query: &str) -> Result<Option<(u64, u64)>, ()> {
    let (mut run, mut epoch, mut seq) = (None, None, None);
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let slot = match key {
            "view_run" => &mut run,
            "view_epoch" => &mut epoch,
            "view_seq" => &mut seq,
            _ => continue,
        };
        if slot.is_some() || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(());
        }
        *slot = Some(value.parse::<u64>().map_err(|_| ())?);
    }
    match (run, epoch, seq) {
        (None, None, None) => Ok(None),
        (Some(r), Some(e), Some(s)) if who.is_some() && r == current_web_run()
            && e > 0 && e < NEXT.load(Ordering::Relaxed) && s > 0 => Ok(Some((e, s))),
        _ => Err(()),
    }
}

pub(super) fn capture(kernel: &mut lx_kernel::Kernel, platform: &str) -> Snapshot {
    let web_run = current_web_run();
    Snapshot { web_run, web_seq: NEXT.fetch_add(1, Ordering::Relaxed), snap: kernel.snapshot(platform) }
}

/// `have` is `name:stamp,name:stamp` from an earlier answer. The names left out are in `same`.
pub(super) fn state(mut captured: Snapshot, have: &str, who: &str) -> Vec<u8> {
    let snap = &mut captured.snap;
    let mut all = SENT.lock().unwrap_or_else(|e| e.into_inner());
    let mut mine = all.iter().position(|s| s.0 == who).map_or_else(|| (who.to_owned(), Vec::new()), |at| all.remove(at));
    if all.len() >= KEPT {
        all.remove(0);
    }
    let has = |name: &str, stamp: u64| have.split(',').any(|h| h.split_once(':').is_some_and(|(n, s)| n == name && s.parse() == Ok(stamp)));
    let mut stamps = serde_json::Map::new();
    let mut same = Vec::new();
    macro_rules! each {
        ($($name:literal $($field:ident).+;)*) => {$(
            let now = stamp(&mut mine.1, $name, &snap.$($field).+);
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
    all.push(mine);
    drop(all);
    #[derive(Serialize)]
    struct Lean {
        stamps: serde_json::Map<String, serde_json::Value>,
        same: Vec<&'static str>,
        /// Another one than the page began with: the program was updated.
        page_id: u64,
        #[serde(flatten)]
        snap: Snapshot,
    }
    serde_json::to_vec(&Lean { stamps, same, page_id: page_id(), snap: captured }).unwrap_or_default()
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

#[test]
fn catalog_order_handles_late_commands_views_and_reload() {
    use lx_kernel::CatalogSearch::*;
    let mut kernel = lx_kernel::Kernel::new(Default::default());
    kernel.advance_catalog_epoch(10);
    assert_eq!(kernel.accept_catalog_search(10, 3), UpdateView);
    assert_eq!(kernel.accept_catalog_search(10, 2), Superseded);
    assert_eq!(kernel.accept_catalog_search(10, 3), Superseded);
    assert!(!kernel.accept_catalog_view(10, 2));
    assert!(kernel.accept_catalog_view(10, 5)); // lyrics before the search arrives
    assert_eq!(kernel.accept_catalog_search(10, 4), KeepView);
    assert_eq!(kernel.accept_catalog_search(10, 4), Superseded);
    assert!(!kernel.accept_catalog_view(10, 5));
    assert!(kernel.accept_catalog_view(10, 6)); // back to the results
    kernel.advance_catalog_epoch(11); // no new view has arrived yet
    assert_eq!(kernel.accept_catalog_search(10, 99), Superseded);
    assert!(!kernel.accept_catalog_view(10, 100));
    assert_eq!(kernel.accept_catalog_search(11, 1), UpdateView);
    assert!(!kernel.accept_catalog_view(11, 1));
    assert!(kernel.accept_catalog_view(11, 2));
}

#[test]
fn catalog_order_rejects_incomplete_and_unissued_numbers() {
    let epoch = NEXT.fetch_add(1, Ordering::Relaxed);
    let run = current_web_run();
    let pair = format!("view_epoch={epoch}&view_seq=1");
    let valid = format!("view_run={run}&{pair}");
    assert_eq!(catalog_order(None, ""), Ok(None));
    assert_eq!(catalog_order(Some(""), "who=&page=search"), Ok(None));
    assert_eq!(catalog_order(Some(""), &valid), Ok(Some((epoch, 1))));
    assert_eq!(catalog_order(None, &valid), Err(()));
    assert_eq!(catalog_order(Some("a"), &pair), Err(()));
    assert_eq!(catalog_order(Some("a"), &format!("view_run={}&{pair}", run - 1)), Err(()));
    for invalid in ["", "view_epoch=1", "view_seq=1", "view_epoch=0&view_seq=1",
                    "view_epoch=1&view_seq=0", "view_epoch=1&view_seq=invalid",
                    "view_epoch=18446744073709551615&view_seq=1"] {
        assert_eq!(catalog_order(Some("a"), &format!("view_run={run}&{invalid}")), Err(()));
    }
    for extra in ["view_epoch", "view_run", "view_seq", "view_seq=5", "view_run=1", "view_epoch=1"] {
        assert_eq!(catalog_order(Some("a"), extra), Err(()));
        assert_eq!(catalog_order(Some("a"), &format!("{valid}&{extra}")), Err(()));
    }
}
