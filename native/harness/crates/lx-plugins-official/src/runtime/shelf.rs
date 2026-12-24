//! Playlists found on the platforms: their dates, asked for where a page leaves them out, and the orders to show them in.
use lx_contract::{memo::Shared, PlazaTagDto, SonglistCardDto};
use lx_runtime::catalog::plaza::{self, Detail};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::{atomic::{AtomicUsize, Ordering::Relaxed}, Arc, LazyLock, Mutex, MutexGuard};

/// Orders of the playlists that are here, whatever the platform offers.
const ORDERS: [(&str, &str); 5] = [("", "平台顺序"), ("new", "日期从新到旧"), ("old", "日期从旧到新"), ("plays", "播放量从高到低"), ("songs", "歌曲从多到少")];
/// Pages that are put in order together.
pub(super) const PAGES: u64 = 5;
/// Playlists enough to compare. Several platforms together reach them sooner.
pub(super) const MANY: usize = 150;

type Known = HashMap<(String, u64), Detail>;
/// Kept while the program runs, by platform and identifier.
static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);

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
    arranged(lists, order, &lock(&KNOWN)).into()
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
/// Asked for at this moment or soon, so that pages coming one after another ask only once.
static ASKED: LazyLock<Mutex<HashSet<Id>>> = LazyLock::new(Default::default);
/// Threads that ask, for all lists together.
static WORKERS: AtomicUsize = AtomicUsize::new(0);
const WORKERS_MOST: usize = 8;

/// The playlists still to be asked about. What nobody asks any more may be asked again.
struct Queue(Mutex<Vec<Id>>);
impl Drop for Queue {
    fn drop(&mut self) {
        let mut asked = lock(&ASKED);
        for id in lock(&self.0).iter() {
            asked.remove(id);
        }
    }
}

/// Asks for the dates that the pages of some platforms leave out, a few at a time.
/// `news` is told whether something was found, and says whether the rest is still wanted.
pub(super) fn look_up(lists: &[SonglistCardDto], news: impl Fn(bool) -> bool + Send + Sync + 'static) {
    let missing = |l: &&SonglistCardDto| l.created.max(l.updated) == 0 && plaza::has_details(&l.source);
    let ids: Vec<Id> = {
        let (known, mut asked) = (lock(&KNOWN), lock(&ASKED));
        // Taken from the end, so the first ones on the page come first.
        lists.iter().rev().filter(missing).map(|l| (l.source.clone(), l.id)).filter(|id| !known.contains_key(id) && asked.insert(id.clone())).collect()
    };
    if ids.is_empty() {
        return;
    }
    let workers = ids.len().min(WORKERS_MOST.saturating_sub(WORKERS.load(Relaxed)).max(1));
    let (queue, news) = (Arc::new(Queue(Mutex::new(ids))), Arc::new(news));
    for _ in 0..workers {
        let (queue, news) = (queue.clone(), news.clone());
        WORKERS.fetch_add(1, Relaxed);
        std::thread::spawn(move || {
            work(&queue, &*news);
            WORKERS.fetch_sub(1, Relaxed);
        });
    }
}
fn work(queue: &Queue, news: &dyn Fn(bool) -> bool) {
    let mut found = Vec::new();
    loop {
        let next = lock(&queue.0).pop();
        let last = next.is_none();
        if let Some(id) = next {
            let answer = plaza::detail(&id.0, id.1);
            if answer.is_err() {
                lock(&ASKED).remove(&id);
            }
            found.extend(answer.ok().map(|d| (id, d)));
        }
        // Not after every answer, the page would never rest.
        if last || found.len() >= 6 {
            let some = !found.is_empty();
            {
                let (mut known, mut asked) = (lock(&KNOWN), lock(&ASKED));
                if known.len() > 20_000 {
                    known.clear();
                }
                for (id, d) in found.drain(..) {
                    asked.remove(&id);
                    known.insert(id, d);
                }
            }
            let wanted = news(some);
            if some && wanted {
                lx_runtime::pulse::wake();
            }
            if last || !wanted {
                return;
            }
        }
    }
}

#[derive(Default)]
struct Content {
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
    pub fn clear(&self) {
        let mut c = lock(&self.0);
        c.round += 1;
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
    pub fn look_up(&self) {
        let c = lock(&self.0);
        let (own, round) = (self.clone(), c.round);
        look_up(&c.lists, move |some| {
            let mut c = lock(&own.0);
            if c.round == round && some {
                c.shown = arrange(&c.lists, c.order);
            }
            c.round == round
        });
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
