//! What each device looks at: its list, its search, its playlists of the platforms. What plays, the library and the
//! settings are the same for all. The runtime always holds one of them; the others wait here.
use super::*;
use std::sync::Mutex;

/// At most two foreground jobs per device. A synchronous OS call can still
/// be returning when the next page opens. Keep only the latest waiting job.
#[derive(Default)]
struct Slots {
    running: u8,
    waiting: Option<Box<dyn FnOnce() + Send>>,
}
#[derive(Clone, Default)]
pub(super) struct Loads(Arc<Mutex<Slots>>);

impl Loads {
    fn lock(&self) -> std::sync::MutexGuard<'_, Slots> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn submit(&self, job: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
        let mut state = self.lock();
        if state.running == 2 {
            state.waiting = Some(Box::new(job));
            return Ok(());
        }
        let pool = self.clone();
        std::thread::Builder::new().spawn(move || {
            let mut task: Box<dyn FnOnce() + Send> = Box::new(job);
            loop {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
                lx_runtime::pulse::wake();
                let mut state = pool.lock();
                let Some(next) = state.waiting.take() else {
                    state.running -= 1;
                    break;
                };
                task = next;
            }
        })?;
        state.running += 1;
        Ok(())
    }
}

/// The screen owns the lease. Closing the page releases it immediately
/// even when the old worker is blocked inside a synchronous network read.
struct Pending {
    rx: Receiver<BgResult>,
    request: catalog::Request,
    priority: Option<shelf::Opening>,
    search: bool,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.request.cancel();
    }
}

#[derive(Default)]
pub(super) struct CatalogRequest {
    current: Option<Pending>,
    loads: Loads,
}

pub(super) struct Answer {
    tx: Sender<BgResult>,
    request: catalog::Request,
    loads: Loads,
}

impl Answer {
    pub(super) fn send(self, result: BgResult) -> Result<(), mpsc::SendError<BgResult>> {
        self.tx.send(result)
    }

    pub(super) fn run(self, load: impl FnOnce() -> BgResult + Send + 'static) {
        let Self { tx, request, loads } = self;
        let result = loads.submit(move || {
            if !request.cancelled() {
                let answer = request.run(load);
                let _ = tx.send(answer);
            }
        });
        // A failed spawn disconnects the channel. Let poll report the error.
        if result.is_err() {
            lx_runtime::pulse::wake();
        }
    }
}

impl CatalogRequest {
    pub(super) fn new(loads: &Loads) -> Self {
        Self { current: None, loads: loads.clone() }
    }
    pub(super) fn begin(&mut self) -> Answer {
        let (tx, rx) = mpsc::channel();
        let request = catalog::Request::default();
        self.current = Some(Pending { rx, request: request.clone(), priority: None, search: false });
        Answer { tx, request, loads: self.loads.clone() }
    }
    pub(super) fn prioritize(&mut self, priority: shelf::Opening) {
        if let Some(pending) = &mut self.current {
            pending.priority = Some(priority);
        }
    }
    pub(super) fn mark_search(&mut self) {
        if let Some(pending) = &mut self.current {
            pending.search = true;
        }
    }
    /// A search action can also mean that the user has come back from
    /// another page. Keep a search already in progress on this screen.
    pub(super) fn leaving_tracks(&mut self) -> bool {
        if self.current.as_ref().is_some_and(|p| !p.search) {
            self.cancel();
            return true;
        }
        false
    }
    pub(super) fn cancel(&mut self) {
        self.current = None;
    }
    pub(super) fn waiting(&self) -> bool {
        self.current.is_some()
    }
    pub(super) fn poll(&mut self) -> Option<BgResult> {
        let result = match self.current.as_ref()?.rx.try_recv() {
            Ok(value) => value,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => BgResult::Error("目录加载中断".into()),
        };
        self.current = None;
        Some(result)
    }
}

/// Devices whose place is kept. The one that was away longest is forgotten first.
const KEPT: usize = 12;

pub(super) struct Screen {
    list_id: String,
    title: String,
    plugin: String,
    filter: String,
    songs: Watched<Vec<Song>>,
    view: Option<View>,
    /// The songs as they are shown, made from the ones above.
    tracks: Memo<TracksKey, Shared<Track>>,
    shown_at: u64,
    request: CatalogRequest,
    play_after: Option<Start>,
    plaza: plaza::Plaza,
    search: search::Search,
    query: String,
    source: String,
    lists: bool,
}
#[derive(Default)]
pub(super) struct Screens {
    /// Whose place the runtime holds now. Empty is the window of this computer.
    pub now: String,
    /// Who last did something successfully. Looking at a screen never changes this.
    pub used: String,
    /// The others, the one that was here last at the end.
    away: Vec<(String, Screen)>,
}

impl OfficialRuntime {
    fn trade(&mut self, s: &mut Screen) {
        use std::mem::swap;
        swap(&mut self.active_playlist_id, &mut s.list_id);
        swap(&mut self.active_playlist_title, &mut s.title);
        swap(&mut self.active_source_plugin, &mut s.plugin);
        swap(&mut self.playlist_filter, &mut s.filter);
        swap(&mut self.current_songs, &mut s.songs);
        swap(&mut self.current_view, &mut s.view);
        swap(&mut self.shown_tracks, &mut s.tracks);
        swap(&mut self.shown_at, &mut s.shown_at);
        swap(&mut self.catalog_request, &mut s.request);
        swap(&mut self.play_after, &mut s.play_after);
        swap(&mut self.plaza, &mut s.plaza);
        swap(&mut self.search, &mut s.search);
        swap(&mut self.last_search_query, &mut s.query);
        swap(&mut self.last_search_source, &mut s.source);
        swap(&mut self.search_lists_mode, &mut s.lists);
    }
    /// A device that was not here before begins with the list that is open now.
    fn another(&self) -> Screen {
        let db = self.store_path.as_ref().and_then(|p| Store::open(p).ok());
        let get = |key| db.as_ref().and_then(|db| db.get(key));
        let loads = Loads::default();
        Screen {
            list_id: self.active_playlist_id.clone(),
            title: self.active_playlist_title.clone(),
            plugin: self.active_source_plugin.clone(),
            filter: String::new(),
            songs: Watched::new(self.current_songs.clone()),
            view: self.current_view.clone(),
            tracks: Default::default(),
            shown_at: self.shown_at,
            request: CatalogRequest::new(&loads),
            play_after: None,
            plaza: plaza::Plaza::restore(get(plaza::PREF).as_deref(), &loads),
            search: search::Search::restore(get(search::ORDER).as_deref(), &loads),
            query: String::new(),
            source: self.last_search_source.clone(),
            lists: false,
        }
    }
    pub(super) fn look_from(&mut self, who: &str) {
        if self.screens.now == who {
            return;
        }
        let mut screen = match self.screens.away.iter().position(|s| s.0 == who) {
            Some(at) => self.screens.away.remove(at).1,
            None => self.another(),
        };
        self.trade(&mut screen);
        let was = std::mem::replace(&mut self.screens.now, who.into());
        self.screens.away.push((was, screen));
        if self.screens.away.len() > KEPT {
            // A stream of new readers must not evict the window or redirect a pending command.
            if let Some(at) = self.screens.away.iter().position(|s| !s.0.is_empty() && s.0 != self.screens.used) {
                let (forgotten, _) = self.screens.away.remove(at);
                self.cards.forget(&forgotten);
            }
        }
    }
    pub(super) fn known_screens(&self) -> Vec<String> {
        std::iter::once(self.screens.now.clone()).chain(self.screens.away.iter().map(|s| s.0.clone())).collect()
    }
    pub(super) fn look_from_last(&mut self) {
        let last = self.screens.used.clone();
        // It may be forgotten by now.
        let there = last == self.screens.now || self.screens.away.iter().any(|s| s.0 == last);
        self.look_from(if there { &last } else { "" });
    }
    /// Does it for every device, each with its own place, and goes back to this one.
    pub(super) fn on_each(&mut self, mut f: impl FnMut(&mut Self)) {
        f(self);
        for at in 0..self.screens.away.len() {
            let (name, mut screen) = self.screens.away.remove(at);
            self.trade(&mut screen);
            f(self);
            self.trade(&mut screen);
            self.screens.away.insert(at, (name, screen));
        }
    }
    /// The same for those that wait for an answer.
    pub(super) fn others_wait(&self) -> bool {
        self.screens.away.iter().any(|(_, s)| s.request.waiting() || s.search.request.waiting())
    }
}

#[test]
fn catalog_view_tracks_each_page_and_tips_never_cancel_the_foreground() {
    use lx_contract::{CatalogView, SearchAction, SonglistCardDto};
    struct Disabled;
    impl PluginGate for Disabled {
        fn is_plugin_enabled(&self, _: &str) -> bool { false }
        fn active_in_group(&self, _: &str) -> Option<String> { None }
        fn lx_scripts(&self) -> Vec<lx_contract::ScriptInfo> { vec![] }
    }
    let mut rt = OfficialRuntime::new();
    let hint = KernelCommand::Search { action: SearchAction::Tips { source: "mg".into(), text: "x".into() } };
    let fill = |rt: &mut OfficialRuntime| {
        // Dated cards need no network read but still own a subscription.
        rt.search.quest.lists = true;
        rt.search.quest.page = 1;
        rt.search.shelf.add(vec![SonglistCardDto { source: "mg".into(), id: 7, created: 1, ..Default::default() }]);
        rt.search.shelf.look_up();
    };
    fill(&mut rt);
    rt.look_from("phone");
    fill(&mut rt);
    rt.search.leave();
    let tx = rt.catalog_request.begin();
    rt.handle(&hint, &Disabled).unwrap();
    assert!(rt.catalog_request.waiting());
    assert!(!rt.search.shelf.subscribed());
    rt.catalog_view(CatalogView::Search);
    assert!(rt.search.shelf.subscribed());
    for page in ["home", "settings", "shelf", "songlist", "lyrics"] {
        rt.catalog_view(CatalogView::from_page(page));
        rt.search.go_on(); // a late reply cannot restart the work
        assert!(!rt.search.shelf.subscribed());
        assert_eq!(rt.search.shelf.shown()[0].id, 7);
        rt.catalog_view(CatalogView::Search);
        assert!(rt.search.shelf.subscribed());
    }
    rt.catalog_view(CatalogView::Other);
    assert!(rt.catalog_request.waiting());
    rt.look_from("");
    assert!(rt.search.shelf.subscribed());
    assert_eq!(rt.screens.used, "");
    rt.look_from("phone");
    assert!(!rt.search.shelf.subscribed());
    drop(tx);
}

#[test]
fn catalog_order_is_independent_on_each_screen() {
    let mut kernel = lx_kernel::Kernel::new(Default::default());
    kernel.mount_runtime(Box::new(OfficialRuntime::new()));
    let kernel = std::sync::Mutex::new(kernel);
    let accept = |who: &str, epoch, seq| lx_kernel::seen(&kernel, Some(who)).accept_catalog_view(epoch, seq);
    assert!(accept("a", 10, 5));
    assert!(accept("b", 8, 1));
    assert!(accept("", 1, 1));
    assert!(!accept("a", 10, 4));
    assert!(accept("a", 11, 1));
    assert!(!accept("a", 10, 100));
    assert!(accept("b", 8, 2));
    assert!(accept("", 1, 2));
    use lx_kernel::CatalogSearch::*;
    let search = |who: &str, epoch, seq| lx_kernel::seen(&kernel, Some(who)).accept_catalog_search(epoch, seq);
    assert_eq!(search("a", 11, 2), UpdateView);
    assert_eq!(search("b", 8, 1), KeepView);
    lx_kernel::seen(&kernel, Some("a")).advance_catalog_epoch(18);
    assert_eq!(search("a", 11, 900), Superseded);
    assert!(!accept("a", 11, 901));
    assert_eq!(search("b", 8, 3), UpdateView);
    assert_eq!(search("", 1, 3), UpdateView);
    assert_eq!(lx_kernel::seen(&kernel, None).screen(), "");
}

#[test]
fn catalog_hot_and_new_search_never_resume_the_previous_shelf() {
    use lx_contract::{CatalogView, SearchAction, SonglistCardDto};
    struct HotOnly;
    impl PluginGate for HotOnly {
        fn is_plugin_enabled(&self, name: &str) -> bool { name == "library.hot-search" }
        fn active_in_group(&self, _: &str) -> Option<String> { None }
        fn lx_scripts(&self) -> Vec<lx_contract::ScriptInfo> { vec![] }
    }
    let mut rt = OfficialRuntime::new();
    let card = |id| SonglistCardDto { source: "mg".into(), id, created: 1, ..Default::default() };
    rt.search.quest.lists = true;
    rt.search.quest.page = 1;
    rt.search.shelf.add(vec![card(1)]);
    rt.search.leave();

    // A hot-word request can arrive before the shell sends the page change.
    let hot = KernelCommand::Search { action: SearchAction::Hot { source: "all".into() } };
    rt.handle(&hot, &HotOnly).unwrap();
    assert!(!rt.search.shelf.subscribed());
    rt.catalog_view(CatalogView::Other);
    rt.search.go_on();
    assert!(!rt.search.shelf.subscribed());
    assert_eq!(rt.search.shelf.shown()[0].id, 1);
    rt.catalog_view(CatalogView::Search);
    assert!(rt.search.shelf.subscribed());

    rt.catalog_view(CatalogView::Other);
    let mut next = rt.search.quest.clone();
    next.text = "next".into();
    rt.search.begin(next);
    assert!(rt.search.shelf.shown().is_empty());
    rt.search.shelf.add(vec![card(2)]);
    rt.search.go_on();
    assert!(!rt.search.shelf.subscribed());
    rt.catalog_view(CatalogView::Search);
    assert!(rt.search.shelf.subscribed());
    assert_eq!(rt.search.shelf.shown().len(), 1);
    assert_eq!(rt.search.shelf.shown()[0].id, 2);
}

#[test]
fn every_device_keeps_its_own_list() {
    let song = |n: i32| Song::from_info(serde_json::json!({ "id": format!("s{n}"), "name": format!("歌 {n}"), "singer": "谁", "source": "kw", "interval": "01:00", "meta": {} })).unwrap();
    let mut rt = OfficialRuntime::new();
    let show = |rt: &mut OfficialRuntime, name: &str, n: i32| {
        rt.active_playlist_id = name.into();
        *rt.current_songs = vec![song(n)];
    };
    show(&mut rt, "native:a", 1);
    rt.look_from("phone");
    assert_eq!((rt.active_playlist_id.as_str(), rt.current_songs.len(), rt.screens.used.as_str()), ("native:a", 1, ""));
    show(&mut rt, "native:b", 2);
    rt.screen_used();
    let tx = rt.catalog_request.begin();
    rt.look_from("");
    assert_eq!((rt.active_playlist_id.as_str(), rt.others_wait(), rt.catalog_request.waiting()), ("native:a", true, false));
    let mut seen = Vec::new();
    rt.on_each(|rt| seen.push(rt.active_playlist_id.clone()));
    assert_eq!((seen, rt.active_playlist_id.as_str()), (vec!["native:a".to_owned(), "native:b".into()], "native:a"));
    rt.look_from_last();
    assert_eq!((rt.active_playlist_id.as_str(), rt.current_songs[0].name.as_str()), ("native:b", "歌 2"));
    drop(tx);
    rt.look_from("");
    for n in 0..20 {
        rt.look_from(&format!("d{n}"));
        rt.look_from("");
    }
    assert_eq!((rt.screens.away.len(), rt.active_playlist_id.as_str()), (KEPT, "native:a"));
    assert!(!rt.known_screens().iter().any(|s| s == "d0"));
    rt.look_from_last();
    assert_eq!((rt.screens.now.as_str(), rt.active_playlist_id.as_str()), ("phone", "native:b"));
    rt.look_from("");
    rt.screen_used();
    for n in 0..KEPT {
        rt.look_from(&format!("other{n}"));
        rt.look_from("");
    }
    assert!(!rt.known_screens().iter().any(|s| s == "phone"));
    rt.look_from("phone");
    assert_eq!(rt.active_playlist_id, "native:a");
    rt.look_from_last();
    assert_eq!(rt.screens.now, "");
}

#[test]
fn catalog_burst_has_two_workers_one_waiter_and_no_stale_priority() {
    use std::sync::mpsc::channel;
    let mut queries = CatalogRequest::default();
    let mut blockers = Vec::new();
    let mut stops = Vec::new();
    let (saw, events) = channel();
    for n in 1..=12 {
        let tx = queries.begin();
        let stopped = tx.request.clone();
        stops.push(stopped.clone());
        let (allow, wait) = channel();
        blockers.push(allow);
        let saw = saw.clone();
        tx.run(move || {
            saw.send(n).unwrap();
            if n <= 2 {
                wait.recv_timeout(Duration::from_secs(5)).unwrap();
                assert!(stopped.cancelled());
            }
            BgResult::Error(n.to_string())
        });
        if n <= 2 { assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), n); }
    }
    assert!(stops[..11].iter().all(|s| s.cancelled()));
    assert!(!stops[11].cancelled());
    assert_eq!(queries.loads.lock().running, 2);
    assert!(events.try_recv().is_err());
    // A different screen is never behind the two in-flight reads.
    let (other, done) = channel();
    Loads::default().submit(move || other.send(()).unwrap()).unwrap();
    done.recv_timeout(Duration::from_secs(2)).unwrap();
    blockers[0].send(()).unwrap();
    assert_eq!(events.recv_timeout(Duration::from_secs(2)).unwrap(), 12);
    blockers[1].send(()).unwrap();
    let end = Instant::now() + Duration::from_secs(2);
    while queries.loads.lock().running != 0 {
        assert!(Instant::now() < end);
        std::thread::yield_now();
    }
    assert!(matches!(queries.poll(), Some(BgResult::Error(s)) if s == "12"));
    assert!(events.try_recv().is_err());
    let abandoned = queries.begin();
    queries.prioritize(shelf::opening("screen-test"));
    assert!(queries.leaving_tracks());
    assert!(abandoned.request.cancelled());
    let search = queries.begin();
    queries.mark_search();
    assert!(!queries.leaving_tracks());
    assert!(!search.request.cancelled());
    drop(queries);
    assert!(search.request.cancelled());
    assert!(abandoned.send(BgResult::Error(String::new())).is_err());
}
