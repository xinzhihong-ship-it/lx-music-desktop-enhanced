//! Small pictures for lists, loaded in the background and kept within a fixed budget.
use lx_contract::Artwork;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

const BUDGET: usize = 10 * 1024 * 1024;
const WORKERS: usize = 6;
/// Requests older than this many newer ones have scrolled away.
const QUEUE: usize = 48;
const RETRY: Duration = Duration::from_secs(60);
/// A server that did not answer is asked again, after the pictures that wait.
const TRIES: u8 = 3;

type Key = (String, u32);
enum Entry {
    Waiting,
    Ready(Arc<Artwork>, u64),
    Missing(Instant),
}
#[derive(Default)]
struct Store {
    entries: HashMap<Key, Entry>,
    queue: Vec<(Key, u8)>,
    workers: usize,
    clock: u64,
    bytes: usize,
    arrived: u64,
}
static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Default::default);

/// Grows with every picture that arrives.
pub(super) fn arrived() -> u64 {
    STORE.lock().unwrap_or_else(|e| e.into_inner()).arrived
}

/// The square picture behind `source`, or nothing while it loads or when there is none.
pub(super) fn get(source: &str, side: i32) -> Option<Arc<Artwork>> {
    if source.is_empty() || side <= 0 {
        return None;
    }
    let mut store = STORE.lock().unwrap_or_else(|e| e.into_inner());
    store.clock += 1;
    let clock = store.clock;
    let key = (source.to_owned(), side as u32);
    match store.entries.get_mut(&key) {
        Some(Entry::Ready(art, used)) => {
            *used = clock;
            return Some(art.clone());
        }
        Some(Entry::Waiting) => return None,
        Some(Entry::Missing(at)) if at.elapsed() < RETRY => return None,
        _ => {}
    }
    store.entries.insert(key.clone(), Entry::Waiting);
    store.queue.push((key, 1));
    if store.queue.len() > QUEUE {
        let old = store.queue.remove(0).0;
        store.entries.remove(&old);
    }
    if store.workers < WORKERS {
        store.workers += 1;
        if std::thread::Builder::new().name("covers".into()).stack_size(1 << 20).spawn(work).is_err() {
            store.workers -= 1;
        }
    }
    None
}

/// The picture behind `source` in a size that is there already.
pub(super) fn any(source: &str) -> Option<Arc<Artwork>> {
    let store = STORE.lock().unwrap_or_else(|e| e.into_inner());
    store.entries.iter().find_map(|(key, entry)| match entry {
        Entry::Ready(art, _) if key.0 == source => Some(art.clone()),
        _ => None,
    })
}

fn work() {
    loop {
        let (key, tries) = {
            let mut store = STORE.lock().unwrap_or_else(|e| e.into_inner());
            let Some(next) = store.queue.pop() else {
                store.workers -= 1;
                return;
            };
            next
        };
        if tries > 1 {
            std::thread::sleep(Duration::from_millis(400));
        }
        let art = std::panic::catch_unwind(|| load(&key.0, key.1)).ok().flatten();
        let mut store = STORE.lock().unwrap_or_else(|e| e.into_inner());
        store.clock += 1;
        let clock = store.clock;
        let entry = match art {
            Some(art) => {
                store.bytes += art.bgra.len();
                store.arrived += 1;
                Entry::Ready(Arc::new(art), clock)
            }
            None if tries < TRIES && ["https:", "find:"].iter().any(|k| key.0.starts_with(k)) && store.queue.len() < QUEUE => {
                store.queue.insert(0, (key, tries + 1));
                continue;
            }
            None => Entry::Missing(Instant::now()),
        };
        store.entries.insert(key, entry);
        store.trim();
    }
}

/// Asks for the addresses of all covers that wait together with this one, which is one request for most
/// platforms. The others then find them known.
fn look_up(source: &str) {
    let platform = source.rfind(':').map_or(source, |at| &source[..=at]);
    // Kuwo has to be asked for one at a time anyway.
    if platform == "find:kw:" {
        return;
    }
    static ASKING: [Mutex<()>; 3] = [const { Mutex::new(()) }; 3];
    let at = ["find:kg:", "find:wy:"].iter().position(|p| *p == platform).unwrap_or(2);
    let _one = ASKING[at].lock().unwrap_or_else(|e| e.into_inner());
    let mut all = vec![source.to_owned()];
    let store = STORE.lock().unwrap_or_else(|e| e.into_inner());
    all.extend(store.queue.iter().map(|q| &q.0.0).filter(|s| s.starts_with(platform) && *s != source).cloned());
    drop(store);
    lx_runtime::covers::find(&all);
}

fn load(source: &str, side: u32) -> Option<Artwork> {
    if lx_runtime::covers::is_wanted(source) {
        look_up(source);
    }
    let image = lx_runtime::media::small_picture(source, side)?;
    let (width, height) = image.dimensions();
    let mut bgra = image.into_raw();
    bgra.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
    Some(Artwork { width, height, bgra })
}

impl Store {
    fn trim(&mut self) {
        while self.bytes > BUDGET {
            let oldest = self.entries.iter().filter_map(|(k, e)| match e {
                Entry::Ready(_, used) => Some((*used, k)),
                _ => None,
            });
            let Some(key) = oldest.min_by_key(|e| e.0).map(|e| e.1.clone()) else { return };
            if let Some(Entry::Ready(art, _)) = self.entries.remove(&key) {
                self.bytes -= art.bgra.len();
            }
        }
        if self.entries.len() > 2000 {
            self.entries.retain(|_, e| !matches!(e, Entry::Missing(_)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_pictures_within_the_budget() {
        let mut store = Store::default();
        for i in 0..200u64 {
            let art = Artwork { width: 160, height: 160, bgra: vec![0; 160 * 160 * 4] };
            store.bytes += art.bgra.len();
            store.entries.insert((i.to_string(), 160), Entry::Ready(Arc::new(art), i));
            store.trim();
        }
        assert!(store.bytes <= BUDGET);
        assert!(store.entries.contains_key(&("199".into(), 160)));
        assert!(!store.entries.contains_key(&("0".into(), 160)));
    }
}
