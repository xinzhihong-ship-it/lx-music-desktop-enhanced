//! Playlists found on the platforms: their dates, asked for where a page leaves them out, and the orders to show them in.
use lx_contract::{memo::Shared, PlazaTagDto, SonglistCardDto};
use lx_runtime::catalog::plaza::{self, Detail};
use std::cmp::Reverse;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

/// Orders of the playlists that are here, whatever the platform offers.
const ORDERS: [(&str, &str); 5] = [("", "平台顺序"), ("new", "日期从新到旧"), ("old", "日期从旧到新"), ("plays", "播放量从高到低"), ("songs", "歌曲从多到少")];
/// Pages that are put in order together.
pub(super) const PAGES: u64 = 5;
/// Playlists enough to compare. Several platforms together reach them sooner.
pub(super) const MANY: usize = 150;

type Known = HashMap<(String, u64), Detail>;

fn lock<T>(state: &Mutex<T>) -> MutexGuard<'_, T> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}
/// An order by its identifier or its name.
pub(super) fn order(wanted: &str) -> Result<&'static str, String> {
    Ok(ORDERS.iter().find(|o| o.0 == wanted || o.1 == wanted).ok_or("没有这种排序")?.0)
}
pub(super) fn orders() -> Vec<PlazaTagDto> {
    ORDERS.iter().map(|o| PlazaTagDto { id: o.0.into(), name: o.1.into() }).collect()
}

/// The playlists with what is known of them, in this order.
pub(super) fn arrange(lists: &[SonglistCardDto], order: &str) -> Shared<SonglistCardDto> {
    arranged(lists, order, &lock(&DETAILS).known).into()
}
fn arranged(lists: &[SonglistCardDto], order: &str, known: &Known) -> Vec<SonglistCardDto> {
    let mut all = lists.to_vec();
    for list in &mut all {
        let Some(d) = known.get(&(list.source.clone(), list.id)) else { continue };
        if list.created.max(list.updated) == 0 {
            (list.created, list.updated) = (d.created, d.updated);
        }
        list.play_count = list.play_count.max(d.plays);
        list.track_count = list.track_count.max(d.tracks);
        if list.author.is_empty() {
            list.author.clone_from(&d.author);
        }
    }
    let day = |l: &SonglistCardDto| l.updated.max(l.created);
    // What the platform does not say comes last.
    match order {
        "new" => all.sort_by_key(|l| Reverse(day(l))),
        "old" => all.sort_by_key(|l| if day(l) == 0 { u64::MAX } else { day(l) }),
        "plays" => all.sort_by_key(|l| Reverse(l.play_count)),
        "songs" => all.sort_by_key(|l| Reverse(l.track_count)),
        _ => {}
    }
    all
}

type Id = (String, u64);
/// Only the page owns its subscription. Replacing or closing the page
/// cancels pending work without holding that page (or its player) alive.
pub(super) struct Watch {
    news: Box<dyn Fn() -> bool + Send + Sync>,
    progress: Mutex<Progress>,
    closed: std::sync::atomic::AtomicBool,
}

/// A worker can temporarily hold a strong reference while notifying a
/// page. That reference must not keep the subscription alive after leaving.
pub(super) struct Subscription(Arc<Watch>);

impl Drop for Subscription {
    fn drop(&mut self) {
        self.0.closed.store(true, std::sync::atomic::Ordering::Release);
    }
}

fn subscribed(w: &Weak<Watch>) -> bool {
    w.upgrade().is_some_and(|watch| !watch.closed.load(std::sync::atomic::Ordering::Acquire))
}

#[derive(Default)]
struct Progress {
    remaining: usize,
    last: Option<Instant>,
}

impl Progress {
    /// Show the first and last answers promptly. A burst of answers only
    /// needs one sort, and a slow request must not hold back a new date.
    fn ready(&mut self, now: Instant) -> bool {
        self.remaining -= 1;
        if self.remaining != 0 && self.last.is_some_and(|last| now.duration_since(last) < Duration::from_millis(200)) {
            return false;
        }
        self.last = Some(now);
        true
    }
}

/// One bounded pool for all pages. Workers that finish an earlier page can
/// immediately help the next one. A second viewer shares the running request.
#[derive(Default)]
struct Details {
    known: Known,
    queue: VecDeque<Id>,
    listeners: HashMap<Id, Vec<Weak<Watch>>>,
    workers: usize,
    foreground: HashMap<String, usize>,
}
static DETAILS: LazyLock<Mutex<Details>> = LazyLock::new(Default::default);
const WORKERS_MOST: usize = 8;

impl Details {
    fn subscribe(&mut self, lists: &[SonglistCardDto], watch: &Arc<Watch>) -> usize {
        let observer = Arc::downgrade(watch);
        let mut count = 0;
        for list in lists {
            if list.created.max(list.updated) != 0 || !plaza::has_details(&list.source) {
                continue;
            }
            let id = (list.source.clone(), list.id);
            if self.known.contains_key(&id) {
                continue;
            }
            let waiting = self.listeners.entry(id.clone()).or_insert_with(|| {
                self.queue.push_back(id);
                Vec::new()
            });
            waiting.retain(subscribed);
            if !waiting.iter().any(|w| w.ptr_eq(&observer)) {
                waiting.push(observer.clone());
                count += 1;
            }
        }
        lock(&watch.progress).remaining = count;
        self.reserve()
    }

    fn reserve(&mut self) -> usize {
        // Prune even when a platform is paused for a long-running song.
        self.queue.retain(|id| {
            let wanted = self.listeners.get(id).is_some_and(|v| v.iter().any(subscribed));
            if !wanted { self.listeners.remove(id); }
            wanted
        });
        let start = self.queue.iter()
            .filter(|id| !self.foreground.contains_key(&id.0))
            .take(WORKERS_MOST - self.workers)
            .count();
        self.workers += start;
        start
    }

    fn next(&mut self) -> Option<Id> {
        while let Some(pos) = self.queue.iter().position(|id| !self.foreground.contains_key(&id.0)) {
            let id = self.queue.remove(pos).unwrap();
            if self.listeners[&id].iter().any(subscribed) {
                return Some(id);
            }
            self.listeners.remove(&id);
        }
        self.workers -= 1;
        None
    }

    fn complete(&mut self, id: Id, detail: Option<Detail>) -> Vec<Weak<Watch>> {
        let waiting = self.listeners.remove(&id).unwrap_or_default();
        if let Some(detail) = detail {
            if self.known.len() > 20_000 {
                self.known.clear();
            }
            self.known.insert(id, detail);
        }
        waiting
    }
}

/// While someone opens a playlist, leave that platform's bandwidth for
/// the tracks. Running requests finish, but no new detail requests start.
pub(super) struct Opening(String);

pub(super) fn opening(source: &str) -> Opening {
    *lock(&DETAILS).foreground.entry(source.to_owned()).or_default() += 1;
    Opening(source.to_owned())
}

impl Drop for Opening {
    fn drop(&mut self) {
        let mut state = lock(&DETAILS);
        let Some(count) = state.foreground.get_mut(&self.0) else { return };
        *count -= 1;
        if *count == 0 {
            state.foreground.remove(&self.0);
            let start = state.reserve();
            drop(state);
            start_workers(start);
        }
    }
}

/// Called by the audio worker only for a selected song, never for prefetch.
pub(super) fn playing(song: &lx_runtime::library::Song) -> Option<Box<dyn Send>> {
    use lx_runtime::library::Source;
    let info;
    let source = match &song.source {
        Source::Online(v) => v["source"].as_str()?,
        Source::List { local: false, .. } => {
            info = song.info().ok()?;
            info["source"].as_str()?
        }
        _ => return None,
    };
    plaza::has_details(source).then(|| Box::new(opening(source)) as Box<dyn Send>)
}

/// A reservation is moved into the closure before spawn. If the OS rejects
/// the thread Rust drops the closure (and therefore this reservation).
struct Worker<'a> {
    pool: &'a Mutex<Details>,
    reserved: bool,
    active: Option<Id>,
}
impl<'a> Worker<'a> {
    fn reserved(pool: &'a Mutex<Details>) -> Self {
        Self { pool, reserved: true, active: None }
    }
    fn take(&mut self) -> Option<&Id> {
        // next() retires an idle slot under the same lock as subscribe().
        self.active = lock(self.pool).next();
        self.reserved = self.active.is_some();
        self.active.as_ref()
    }
    fn finish(&mut self, answer: Option<Detail>) -> Vec<Weak<Watch>> {
        lock(self.pool).complete(self.active.take().unwrap(), answer)
    }
}

impl Drop for Worker<'_> {
    fn drop(&mut self) {
        if !self.reserved {
            return;
        }
        // Failed spawn or unwind. Do not restart recursively on a machine
        // that cannot create threads. A later subscription can retry.
        let mut state = lock(self.pool);
        state.workers -= 1;
        let mut missed = Vec::new();
        if let Some(id) = self.active.take() {
            missed.extend(state.complete(id, None));
        }
        if state.workers == 0 {
            // Suspended platforms still have a future wakeup on lease drop.
            let queue = std::mem::take(&mut state.queue);
            for id in queue {
                if state.foreground.contains_key(&id.0) {
                    state.queue.push_back(id);
                } else {
                    missed.extend(state.complete(id, None));
                }
            }
        }
        drop(state);
        // The thread may have failed to start while the caller holds a
        // page lock. Only account for missed answers here, never call it.
        for watch in missed.into_iter().filter_map(|w| w.upgrade()) {
            let mut progress = lock(&watch.progress);
            progress.remaining = progress.remaining.saturating_sub(1);
        }
    }
}

fn start_workers(count: usize) {
    for _ in 0..count {
        let worker = Worker::reserved(&DETAILS);
        if std::thread::Builder::new().spawn(move || work(worker)).is_err() {
            // This slot has been returned. Other reservations can still start.
            continue;
        }
    }
}

pub(super) fn look_up(lists: &[SonglistCardDto], news: impl Fn() -> bool + Send + Sync + 'static) -> Subscription {
    let watch = Arc::new(Watch { news: Box::new(news), progress: Mutex::default(), closed: Default::default() });
    let start = lock(&DETAILS).subscribe(lists, &watch);
    start_workers(start);
    Subscription(watch)
}

fn work(mut worker: Worker<'_>) {
    loop {
        // Neither network I/O nor page updates may run under the shared lock.
        let Some(id) = worker.take() else { return };
        let key = id.clone();
        let request = lx_runtime::catalog::Request::default().retry_while(move || {
            let state = lock(&DETAILS);
            !state.foreground.contains_key(&key.0)
                && state.listeners.get(&key).is_some_and(|v| v.iter().any(subscribed))
        });
        let answer = request.run(|| plaza::detail(&id.0, id.1)).ok();
        notify(worker.finish(answer));
    }
}

// The worker no longer owns these listeners. Account for each result before
// invoking that page, and keep notifying the others even if one page fails.
fn notify(waiting: Vec<Weak<Watch>>) {
    for watch in waiting.into_iter().filter_map(|w| w.upgrade()) {
        let refresh = lock(&watch.progress).ready(Instant::now());
        if refresh && !watch.closed.load(std::sync::atomic::Ordering::Acquire) {
            let changed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (watch.news)()));
            if matches!(changed, Ok(true)) {
                lx_runtime::pulse::wake();
            }
        }
    }
}

#[derive(Default)]
struct Content {
    hidden: bool,
    dates: Option<Subscription>,
    /// As the platforms gave them.
    lists: Vec<SonglistCardDto>,
    shown: Shared<SonglistCardDto>,
    order: &'static str,
    /// Grows whenever older answers become useless.
    round: u64,
}
/// The playlists of a search.
#[derive(Clone, Default)]
pub(super) struct Shelf(Arc<Mutex<Content>>);

impl Shelf {
    #[cfg(test)]
    pub(super) fn subscribed(&self) -> bool {
        lock(&self.0).dates.is_some()
    }
    pub fn clear(&self) {
        let mut c = lock(&self.0);
        c.round += 1;
        c.dates = None;
        c.lists.clear();
        c.shown = Default::default();
    }
    pub fn add(&self, new: Vec<SonglistCardDto>) {
        let mut c = lock(&self.0);
        for list in new {
            // Pages overlap when something new came in between.
            if !c.lists.iter().any(|old| (old.id, &old.source) == (list.id, &list.source)) {
                c.lists.push(list);
            }
        }
        c.shown = arrange(&c.lists, c.order);
    }
    pub fn leave(&self) {
        let mut c = lock(&self.0);
        c.round += 1;
        c.dates = None;
    }
    pub fn set_visible(&self, visible: bool) {
        let mut c = lock(&self.0);
        c.hidden = !visible;
        if c.hidden {
            c.round += 1;
            c.dates = None;
        } else {
            drop(c);
            self.resume();
        }
    }
    pub fn resume(&self) {
        let c = lock(&self.0);
        if !c.hidden && c.dates.is_none() && !c.lists.is_empty() {
            drop(c);
            self.look_up();
        }
    }
    pub fn look_up(&self) {
        let mut c = lock(&self.0);
        // A page of results may arrive after switching to a different tab.
        if c.hidden {
            return;
        }
        let (own, round) = (Arc::downgrade(&self.0), c.round);
        c.dates = None;
        c.dates = Some(look_up(&c.lists, move || {
            let Some(own) = own.upgrade() else { return false };
            let mut c = lock(&own);
            if c.round != round {
                return false;
            }
            c.shown = arrange(&c.lists, c.order);
            true
        }));
        // A shared request may have finished since the cards were added.
        c.shown = arrange(&c.lists, c.order);
    }
    pub fn set_order(&self, wanted: &str) -> Result<(), String> {
        let mut c = lock(&self.0);
        c.order = order(wanted)?;
        c.shown = arrange(&c.lists, c.order);
        Ok(())
    }
    pub fn order(&self) -> &'static str {
        lock(&self.0).order
    }
    pub fn len(&self) -> usize {
        lock(&self.0).lists.len()
    }
    pub fn shown(&self) -> Shared<SonglistCardDto> {
        lock(&self.0).shown.clone()
    }
}

#[test]
fn playlists_are_put_in_order() {
    let list = |id, created, play_count, track_count| SonglistCardDto { source: "wy".into(), id, created, play_count, track_count, ..Default::default() };
    let lists = [list(1, 50, 9, 1), list(2, 0, 7, 3), list(3, 80, 8, 2), list(4, 0, 1, 1)];
    let known = Known::from([(("wy".to_string(), 2), Detail { created: 10, updated: 60, ..Default::default() })]);
    let ids = |order| arranged(&lists, order, &known).iter().map(|l| l.id).collect::<Vec<_>>();
    assert_eq!(ids(""), [1, 2, 3, 4]);
    // The fourth has no date and stays last both ways.
    assert_eq!(ids("new"), [3, 2, 1, 4]);
    assert_eq!(ids("old"), [1, 2, 3, 4]);
    assert_eq!(ids("plays"), [1, 3, 2, 4]);
    assert_eq!(ids("songs"), [2, 3, 1, 4]);
    assert_eq!((order("日期从新到旧"), order("new")), (Ok("new"), Ok("new")));
    assert!(order("?").is_err());

    let shelf = Shelf::default();
    shelf.add(lists.to_vec());
    shelf.add(vec![list(3, 80, 8, 2), list(5, 90, 0, 0)]);
    shelf.set_order("new").unwrap();
    assert_eq!((shelf.len(), shelf.shown()[0].id), (5, 5));
    shelf.clear();
    assert!(shelf.shown().is_empty() && shelf.order() == "new");
}

#[test]
fn playlist_detail_workers_share_pages_cancel_old_work_and_retry_errors() {
    let list = |id| SonglistCardDto { source: "mg".into(), id, ..Default::default() };
    let watch = || Arc::new(Watch { news: Box::new(|| true), progress: Mutex::default(), closed: Default::default() });
    let mut state = Details::default();
    let first = watch();
    let cards = (1..=40).map(list).collect::<Vec<_>>();
    assert_eq!(state.subscribe(&cards, &first), WORKERS_MOST);
    let id = state.next().unwrap();
    assert_eq!(id.1, 1);
    let second = watch();
    assert_eq!(state.subscribe(&[list(1), list(1), list(2), list(41)], &second), 0);
    assert_eq!(lock(&second.progress).remaining, 3);
    assert_eq!(state.complete(id, Some(Detail::default())).len(), 2);
    drop(first);
    let two = state.next().unwrap();
    assert_eq!(two.1, 2);
    state.complete(two, None);
    // Abandoned jobs 3..40 no longer need requests. An idle worker can take page two.
    let last = state.next().unwrap();
    assert_eq!(last.1, 41);
    state.complete(last, Some(Detail::default()));
    for _ in 0..WORKERS_MOST {
        assert!(state.next().is_none());
    }
    assert_eq!(state.workers, 0);
    assert!(state.listeners.is_empty());
    let retry = watch();
    assert_eq!(state.subscribe(&[list(1), list(2), list(41)], &retry), 1);
    assert_eq!(state.next().unwrap().1, 2);
}

#[test]
fn detail_notify_isolates_panics_and_finishes_every_subscriber() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let first = Arc::new(Watch {
        news: Box::new(|| panic!("first page failed")), progress: Mutex::default(), closed: Default::default(),
    });
    let count = calls.clone();
    let second = Arc::new(Watch {
        news: Box::new(move || { count.fetch_add(1, Ordering::SeqCst); true }),
        progress: Mutex::default(), closed: Default::default(),
    });
    let pool = Mutex::new(Details::default());
    let cards = [SonglistCardDto { source: "mg".into(), id: 987, ..Default::default() }];
    assert_eq!(lock(&pool).subscribe(&cards, &first), 1);
    let mut worker = Worker::reserved(&pool);
    assert_eq!(worker.take().unwrap().1, 987);
    assert_eq!(lock(&pool).subscribe(&cards, &second), 0);
    notify(worker.finish(Some(Detail::default())));
    assert_eq!(lock(&first.progress).remaining, 0);
    assert_eq!(lock(&second.progress).remaining, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(worker.take().is_none());
    assert_eq!(lock(&pool).workers, 0);
    assert!(lock(&pool).listeners.is_empty());
}

#[test]
fn playlist_dates_are_visible_while_slow_requests_are_pending() {
    let start = Instant::now();
    let mut progress = Progress { remaining: 4, last: None };
    assert!(progress.ready(start));
    assert!(!progress.ready(start + Duration::from_millis(20)));
    assert!(progress.ready(start + Duration::from_millis(250)));
    assert!(progress.ready(start + Duration::from_millis(255)));
}

#[test]
fn opening_tracks_only_pauses_details_on_the_same_platform() {
    let mut state = Details::default();
    let watch = Arc::new(Watch { news: Box::new(|| true), progress: Mutex::default(), closed: Default::default() });
    state.foreground.insert("mg".into(), 1);
    let list = |source: &str| SonglistCardDto { source: source.into(), id: 1, ..Default::default() };
    assert_eq!(state.subscribe(&[list("mg"), list("wy")], &watch), 1);
    let ready = state.next().unwrap();
    assert_eq!(ready.0, "wy");
    state.complete(ready, None);
    assert!(state.next().is_none());
    assert_eq!(state.reserve(), 0);
    state.foreground.remove("mg");
    assert_eq!(state.reserve(), 1);
    assert_eq!(state.next().unwrap().0, "mg");
}

#[test]
fn detail_worker_failed_spawn_and_unwind_return_slots_and_listeners() {
    let pool = Mutex::new(Details::default());
    let cards = [SonglistCardDto { source: "mg".into(), id: 17, ..Default::default() }];
    let make = || Arc::new(Watch { news: Box::new(|| panic!("no callback under page lock")), progress: Mutex::default(), closed: Default::default() });
    let first = make();
    assert_eq!(lock(&pool).subscribe(&cards, &first), 1);
    // Failed spawn drops the closure before it can enter work().
    let slot = Worker::reserved(&pool);
    drop(move || work(slot));
    assert_eq!(lock(&first.progress).remaining, 0);
    let second = make();
    assert_eq!(lock(&pool).subscribe(&cards, &second), 1);
    assert!(std::panic::catch_unwind(|| {
        let mut worker = Worker::reserved(&pool);
        assert_eq!(worker.take().unwrap().1, 17);
        panic!("simulated detail failure");
    }).is_err());
    assert_eq!(lock(&second.progress).remaining, 0);
    let mut state = lock(&pool);
    assert_eq!(state.workers, 0);
    assert!(state.listeners.is_empty() && state.queue.is_empty() && state.known.is_empty());
    assert_eq!(state.subscribe(&cards, &make()), 1);
}

#[test]
fn detail_leave_preserves_order_and_cancels_only_its_own_watch() {
    let shelf = Shelf::default();
    shelf.set_order("songs").unwrap();
    shelf.add(vec![SonglistCardDto { source: "mg".into(), id: 90011, ..Default::default() }]);
    let priority = opening("mg");
    shelf.look_up();
    let old = lock(&shelf.0).dates.as_ref().unwrap().0.clone();
    let observer = Arc::downgrade(&old);
    assert!(subscribed(&observer));
    shelf.leave();
    assert!(!subscribed(&observer) && !(old.news)());
    assert_eq!((shelf.order(), shelf.shown()[0].id), ("songs", 90011));
    shelf.resume();
    assert!(lock(&shelf.0).dates.is_some());
    shelf.leave();
    drop(priority);
}

#[test]
fn opening_song_priority_is_per_platform_and_balanced() {
    let song = lx_runtime::library::Song::from_info(serde_json::json!({
        "name":"test", "source":"kw", "id":"kw_1", "meta":{}
    })).unwrap();
    let before = || *lock(&DETAILS).foreground.get("kw").unwrap_or(&0);
    let n = before();
    let a = playing(&song).unwrap();
    let b = playing(&song).unwrap();
    assert_eq!(before(), n + 2);
    drop(a);
    assert_eq!(before(), n + 1);
    drop(b);
    assert_eq!(before(), n);
}
