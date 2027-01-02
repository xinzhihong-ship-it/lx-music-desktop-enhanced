//! Files of songs that are not there any more. Looked for behind the pages, because a folder of another computer may
//! take long to answer.
use crate::library::{Song, Source};
use std::{
    collections::{HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering::Relaxed},
        LazyLock, Mutex,
    },
};

#[derive(Default)]
struct Checks {
    gone: HashSet<PathBuf>,
    waiting: VecDeque<PathBuf>,
    queued: HashSet<PathBuf>,
    running: bool,
    checking: Option<PathBuf>,
}
static CHECKS: LazyLock<Mutex<Checks>> = LazyLock::new(Default::default);
static REVISION: AtomicU64 = AtomicU64::new(0);

fn checks() -> std::sync::MutexGuard<'static, Checks> {
    CHECKS.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn revision() -> u64 {
    REVISION.load(Relaxed)
}
pub fn is(path: &Path) -> bool {
    checks().gone.contains(path)
}
impl Checks {
    fn mark(&mut self, path: &Path, gone: bool) {
        if if gone { self.gone.insert(path.into()) } else { self.gone.remove(path) } {
            REVISION.fetch_add(1, Relaxed);
        }
    }
    fn enqueue(&mut self, path: &Path) {
        if self.checking.as_deref() != Some(path) && self.queued.insert(path.to_owned()) {
            self.waiting.push_back(path.to_owned());
        }
    }
    fn next(&mut self) -> Option<PathBuf> {
        while let Some(path) = self.waiting.pop_front() {
            if self.queued.remove(&path) {
                self.checking = Some(path.clone());
                return Some(path);
            }
        }
        self.running = false;
        None
    }
    fn cancel(&mut self, path: &Path) {
        self.queued.remove(path);
        if self.checking.as_deref() == Some(path) {
            self.checking = None;
        }
    }
    fn finish(&mut self, path: &Path, gone: bool) {
        if self.checking.take().as_deref() == Some(path) {
            self.mark(path, gone);
        }
    }
}

/// A move/removal invalidates even a probe already blocked on the old path.
pub fn note(path: &Path, gone: bool) {
    let mut state = checks();
    state.cancel(path);
    state.mark(path, gone);
}

/// One worker drains all devices' requests, with at most one probe per path.
pub fn look(songs: &[Song]) {
    let mut state = checks();
    for song in songs {
        if let Source::File(path) = &song.source {
            state.enqueue(path);
        }
    }
    if state.running || state.queued.is_empty() {
        return;
    }
    state.running = true;
    drop(state);
    let work = || loop {
        let next = checks().next();
        let Some(path) = next else { return };
        let gone = !path.is_file();
        let before = revision();
        checks().finish(&path, gone);
        if revision() != before {
            crate::pulse::wake();
        }
    };
    if std::thread::Builder::new().name("missing files".into()).spawn(work).is_err() {
        checks().running = false;
    }
}

#[test]
fn overlapping_scans_keep_both_lists_and_removal_wins_over_a_late_result() {
    let mut work = Checks::default();
    let (a, b) = (Path::new("a"), Path::new("b"));
    work.enqueue(a);
    assert_eq!(work.next().as_deref(), Some(a));
    work.enqueue(a);
    work.enqueue(b);
    work.enqueue(b);
    work.cancel(a);
    work.finish(a, true);
    assert!(!work.gone.contains(a));
    assert_eq!(work.next().as_deref(), Some(b));
    work.finish(b, true);
    assert!(work.gone.contains(b));
    assert!(work.next().is_none());
}

/// Where other lost files are now, after one of them turned up at `new`: those that lie in the same way below the
/// folder that moved. `old` and `new` are the same file.
pub fn moved_along(old: &Path, new: &Path, lost: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let (mut from, mut to) = (old, new);
    while let (Some(a), Some(b)) = (from.file_name(), to.file_name()) {
        if a != b {
            break;
        }
        let (Some(a), Some(b)) = (from.parent(), to.parent()) else { break };
        (from, to) = (a, b);
    }
    // The file itself has another name: only what lay beside it.
    if from == old {
        let (Some(a), Some(b)) = (old.parent(), new.parent()) else { return vec![] };
        (from, to) = (a, b);
    }
    lost.iter()
        .filter(|p| *p != old)
        .filter_map(|p| {
            let there = to.join(p.strip_prefix(from).ok()?);
            (there != *p && there.is_file()).then(|| (p.clone(), there))
        })
        .collect()
}

#[test]
fn a_moved_folder_brings_its_songs_along() {
    let dir = std::env::temp_dir().join(format!("lx-missing-{}", std::process::id()));
    let (old, new) = (dir.join("a/music"), dir.join("b/music"));
    std::fs::create_dir_all(new.join("live")).unwrap();
    for file in ["1.mp3", "live/2.mp3"] {
        std::fs::write(new.join(file), b"x").unwrap();
    }
    let lost = ["1.mp3", "live/2.mp3", "live/3.mp3"].map(|f| old.join(f));
    let found = moved_along(&lost[0], &new.join("1.mp3"), &lost);
    assert_eq!(found, [(lost[1].clone(), dir.join("b").join("music/live/2.mp3"))]);
    assert!(moved_along(&lost[0], &dir.join("else/1.mp3"), &lost).is_empty());
    note(&lost[0], true);
    assert!(is(&lost[0]));
    note(&lost[0], false);
    assert!(!is(&lost[0]));
    std::fs::remove_dir_all(dir).unwrap();
}
