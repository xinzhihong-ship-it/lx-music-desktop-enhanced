//! The playlist square: one platform at a time, page after page.
use super::{platform_plugin, shelf::{self, PAGES}, songlist_cards};
use lx_contract::{memo::Shared, platform_name, PlazaAction, PlazaDto, PlazaGroupDto, PlazaTagDto, PluginGate, SonglistCardDto};
use lx_runtime::catalog::plaza::{self, sources};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

pub(super) const PREF: &str = "plaza";

#[derive(Clone, Default)]
struct Tags {
    hot: Shared<PlazaTagDto>,
    groups: Shared<PlazaGroupDto>,
}
#[derive(Default)]
struct State {
    hidden: bool,
    dates: Option<shelf::Subscription>,
    loads: super::screens::Loads,
    request: Option<lx_runtime::catalog::Request>,
    source: String,
    sort: String,
    tag: PlazaTagDto,
    /// Kept while the program runs. Categories hardly ever change.
    tags: HashMap<String, Tags>,
    asking: Vec<String>,
    /// As the platform gave them.
    lists: Vec<SonglistCardDto>,
    /// In the order chosen here.
    shown: Shared<SonglistCardDto>,
    order: String,
    page: u64,
    /// Pages are loaded one after another up to this one.
    goal: u64,
    more: bool,
    loading: bool,
    error: String,
    /// Grows whenever older answers become useless.
    round: u64,
}
pub(super) struct Plaza(Arc<Mutex<State>>);

fn dto(t: plaza::Tag) -> PlazaTagDto {
    PlazaTagDto { id: t.id, name: t.name }
}
fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}
fn enabled(gate: &dyn PluginGate, source: &str) -> bool {
    platform_plugin(source).is_ok_and(|id| gate.is_plugin_enabled(id))
}

impl State {
    fn leave(&mut self) {
        self.round += 1;
        self.dates = None;
        if let Some(request) = self.request.take() {
            request.cancel();
        }
        self.loading = false;
    }
    fn clear(&mut self) {
        self.leave();
        self.lists.clear();
        self.shown = Default::default();
        (self.page, self.goal, self.more, self.loading) = (0, 0, false, false);
        self.error.clear();
    }
    fn arrange(&mut self) {
        self.shown = shelf::arrange(&self.lists, &self.order);
    }
    fn find(&self, wanted: &str) -> Option<PlazaTagDto> {
        let tags = self.tags.get(&self.source)?;
        let all = || tags.hot.iter().chain(tags.groups.iter().flat_map(|g| &g.tags));
        all().find(|t| t.id == wanted).or_else(|| all().find(|t| t.name == wanted)).cloned()
    }
}

/// Asks for the dates that the pages of some platforms leave out.
fn look_up(shared: &Arc<Mutex<State>>, state: &mut State) {
    if state.hidden {
        state.arrange();
        return;
    }
    let (owner, round) = (Arc::downgrade(shared), state.round);
    state.dates = None;
    state.dates = Some(shelf::look_up(&state.lists, move || {
        let Some(owner) = owner.upgrade() else { return false };
        let mut state = lock(&owner);
        if state.hidden || state.round != round {
            return false;
        }
        state.arrange();
        true
    }));
    state.arrange();
}

impl Drop for Plaza {
    fn drop(&mut self) {
        self.leave();
    }
}

impl Plaza {
    pub fn leave(&self) {
        lock(&self.0).leave();
    }
    pub fn set_visible(&self, visible: bool) {
        let mut state = lock(&self.0);
        state.hidden = !visible;
        if !visible {
            // Keep the running foreground page, but not its date lookups.
            state.dates = None;
        } else if state.dates.is_none() && !state.lists.is_empty() {
            look_up(&self.0, &mut state);
        }
    }

    /// `saved` is `source,sort;order,tag,tag name`.
    pub fn restore(saved: Option<&str>, loads: &super::screens::Loads) -> Self {
        let mut state = State { loads: loads.clone(), ..Default::default() };
        if let Some([source, sort, id, name]) = saved.map(|s| s.splitn(4, ',').collect::<Vec<_>>()).as_deref() {
            // Those of plugins are not there yet at the start.
            if !source.is_empty() {
                let (sort, order) = sort.split_once(';').unwrap_or((sort, ""));
                (state.source, state.sort) = (source.to_string(), sort.to_string());
                state.order = shelf::order(order).unwrap_or("").into();
                state.tag = PlazaTagDto { id: id.to_string(), name: name.to_string() };
            }
        }
        Self(Arc::new(Mutex::new(state)))
    }
    fn load_tags(&self, state: &mut State) {
        let source = state.source.clone();
        if state.tags.contains_key(&source) || state.asking.contains(&source) {
            return;
        }
        state.asking.push(source.clone());
        let shared = self.0.clone();
        std::thread::spawn(move || {
            let found = plaza::tags(&source);
            let mut state = lock(&shared);
            state.asking.retain(|s| *s != source);
            // Without categories the square still shows all playlists. Asked again on the next visit.
            if let Ok(found) = found {
                let tags = Tags {
                    hot: found.hot.into_iter().map(dto).collect::<Vec<_>>().into(),
                    groups: found.groups.into_iter().map(|(name, tags)| PlazaGroupDto { name, tags: tags.into_iter().map(dto).collect() }).collect::<Vec<_>>().into(),
                };
                state.tags.insert(source, tags);
            }
            drop(state);
            lx_runtime::pulse::wake();
        });
    }
    fn load(&self, state: &mut State) {
        state.goal = if state.order.is_empty() { 0 } else { state.page + PAGES };
        Self::next(&self.0, state);
    }
    fn next(shared: &Arc<Mutex<State>>, state: &mut State) {
        if state.loading {
            return;
        }
        state.loading = true;
        state.error.clear();
        let (source, sort, tag, page, round) = (state.source.clone(), state.sort.clone(), state.tag.id.clone(), state.page + 1, state.round);
        let end = plaza::batch_end(&source, &sort, &tag, page, state.goal);
        let shared = shared.clone();
        let request = lx_runtime::catalog::Request::default();
        state.request = Some(request.clone());
        let started = state.loads.submit(move || {
            let fetch = |n| {
                if request.cancelled() {
                    return Err("目录加载中断".into());
                }
                request.run(|| plaza::lists(&source, &sort, &tag, n)).map_err(|e| e.to_string())
            };
            if request.cancelled() { return; }
            std::thread::scope(|scope| {
                // The first page is displayed as soon as it arrives. Later
                // pages may finish first, but cannot overtake it or fill a gap.
                let mut jobs = (page + 1..=end).take_while(|_| !request.cancelled()).map(|n| {
                    let fetch = &fetch;
                    scope.spawn(move || fetch(n))
                });
                let mut running: VecDeque<_> = jobs.by_ref().take(2).collect();
                let first = fetch(page);
                // At most three requests. Do not wait for a whole group to
                // finish before using the slot freed by the previous page.
                let replies = std::iter::once(first).chain(std::iter::from_fn(|| {
                    if let Some(task) = jobs.next() {
                        running.push_back(task);
                    }
                    let task = running.pop_front()?;
                    Some(task.join().unwrap_or_else(|_| Err("咪咕暂未返回歌单".into())))
                }));
                for (n, answer) in (page..=end).zip(replies) {
                    let mut state = lock(&shared);
                    if state.round != round {
                        return;
                    }
                    match answer {
                        Ok(found) => {
                            let before = state.lists.len();
                            let new: Vec<_> = songlist_cards(found.items).into_iter().filter(|new| !state.lists.iter().any(|old| old.id == new.id)).collect();
                            state.lists.extend(new);
                            state.more = found.more && state.lists.len() > before;
                            state.page = n;
                        }
                        Err(e) => state.error = e,
                    }
                    look_up(&shared, &mut state);
                    let next = state.error.is_empty() && state.more && n < state.goal;
                    state.loading = next && n < end;
                    if !state.loading {
                        request.cancel();
                        state.request = None;
                    }
                    if next && n == end {
                        Self::next(&shared, &mut state);
                    }
                    drop(state);
                    lx_runtime::pulse::wake();
                    if !next {
                        return;
                    }
                }
            });
        });
        if started.is_err() {
            state.leave();
            state.error = "目录加载中断".into();
        }
    }
    /// Returns what to remember for the next start.
    pub fn apply(&self, action: &PlazaAction, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let mut state = lock(&self.0);
        match action {
            PlazaAction::Open { source, sort, order, tag } => {
                let current = Some(state.source.clone()).filter(|s| enabled(gate, s));
                let wanted = match source {
                    Some(s) if sources().contains(&s.as_str()) => s.clone(),
                    Some(_) => return Err("该平台没有歌单广场".into()),
                    None => current.or_else(|| sources().iter().find(|s| enabled(gate, s)).map(|s| s.to_string())).ok_or("请先在插件中心启用一个音乐平台")?,
                };
                if !enabled(gate, &wanted) {
                    return Err(format!("{}插件已停用，请在插件中心启用", platform_name(&wanted)));
                }
                let before = (state.source.clone(), state.sort.clone(), state.tag.id.clone());
                if state.source != wanted {
                    state.source = wanted;
                    state.sort.clear();
                    state.tag = Default::default();
                }
                let sorts = plaza::sorts(&state.source);
                if let Some(sort) = sort {
                    state.sort = sorts.iter().find(|s| s.0 == sort || s.1 == sort).ok_or("没有这种排序")?.0.into();
                } else if !sorts.iter().any(|s| s.0 == state.sort) {
                    state.sort = sorts[0].0.into();
                }
                match tag.as_deref().map(str::trim) {
                    None => {}
                    Some("" | "全部") => state.tag = Default::default(),
                    Some(wanted) => {
                        state.tag = match state.find(wanted) {
                            Some(tag) => tag,
                            None if state.tags.contains_key(&state.source) => return Err(format!("没有「{wanted}」这个分类")),
                            // Named before the categories are here. Two platforms use names as identifiers.
                            None if ["wy", "qs"].contains(&state.source.as_str()) => PlazaTagDto { id: wanted.into(), name: wanted.into() },
                            None => {
                                self.load_tags(&mut state);
                                return Err("分类还在加载，请稍后再试".into());
                            }
                        }
                    }
                }
                let ordered = match order {
                    Some(o) => {
                        let new = shelf::order(o)?;
                        std::mem::replace(&mut state.order, new.into()) != new
                    }
                    None => false,
                };
                self.load_tags(&mut state);
                let changed = before != (state.source.clone(), state.sort.clone(), state.tag.id.clone());
                if changed {
                    state.clear();
                }
                if !state.lists.is_empty() && state.dates.is_none() {
                    look_up(&self.0, &mut state);
                }
                if changed || (state.lists.is_empty() && !state.loading) {
                    self.load(&mut state);
                } else if ordered {
                    state.arrange();
                    // One page is too little to compare.
                    if !state.order.is_empty() && state.page < PAGES && (state.more || state.loading) {
                        state.goal = PAGES;
                        Self::next(&self.0, &mut state);
                    }
                }
                if !state.loading && state.more && state.error.is_empty() && state.page < state.goal {
                    Self::next(&self.0, &mut state);
                }
                Ok((changed || ordered).then(|| format!("{},{};{},{},{}", state.source, state.sort, state.order, state.tag.id, state.tag.name)))
            }
            PlazaAction::More => {
                if !state.lists.is_empty() && state.dates.is_none() {
                    look_up(&self.0, &mut state);
                }
                if state.more || !state.error.is_empty() {
                    self.load(&mut state);
                }
                Ok(None)
            }
            PlazaAction::Refresh => {
                if state.source.is_empty() {
                    return Err("还没有打开歌单广场".into());
                }
                state.clear();
                self.load_tags(&mut state);
                self.load(&mut state);
                Ok(None)
            }
        }
    }
    pub fn dto(&self, gate: &dyn PluginGate) -> PlazaDto {
        let state = lock(&self.0);
        let tags = state.tags.get(&state.source).cloned().unwrap_or_default();
        // The square of a platform that was switched off is empty.
        let on = enabled(gate, &state.source);
        PlazaDto {
            sources: sources().iter().filter(|s| enabled(gate, s)).map(|s| PlazaTagDto { id: s.to_string(), name: platform_name(s).into() }).collect(),
            source: if on { state.source.clone() } else { String::new() },
            sorts: plaza::sorts(&state.source).iter().filter(|_| on).map(|s| PlazaTagDto { id: s.0.into(), name: s.1.into() }).collect(),
            sort: state.sort.clone(),
            orders: if on { shelf::orders() } else { Vec::new() },
            order: state.order.clone(),
            tag: state.tag.clone(),
            hot: if on { tags.hot } else { Default::default() },
            groups: if on { tags.groups } else { Default::default() },
            lists: if on { state.shown.clone() } else { Default::default() },
            loading: on && state.loading,
            more: on && state.more,
            error: state.error.clone(),
        }
    }
}

#[test]
fn playlist_square_leave_cancels_loading_without_discarding_the_page() {
    let plaza = Plaza::restore(None, &Default::default());
    let request = lx_runtime::catalog::Request::default();
    {
        let mut state = lock(&plaza.0);
        state.request = Some(request.clone());
        state.loading = true;
        state.page = 2;
        state.order = "new".into();
        state.lists.push(SonglistCardDto { id: 42, created: 3, ..Default::default() });
        look_up(&plaza.0, &mut state);
    }
    plaza.leave();
    let state = lock(&plaza.0);
    assert!(request.cancelled() && !state.loading && state.dates.is_none());
    assert_eq!((state.page, state.order.as_str(), state.shown[0].id), (2, "new", 42));
}

#[test]
fn playlist_square_hidden_page_ignores_late_date_requests_until_visible() {
    let square = Plaza::restore(None, &super::screens::Loads::default());
    square.set_visible(false);
    {
        let mut state = lock(&square.0);
        state.order = "songs".into();
        state.lists.push(SonglistCardDto { source: "mg".into(), id: 8, created: 1, ..Default::default() });
        look_up(&square.0, &mut state);
        assert!(state.dates.is_none());
        assert_eq!(state.shown[0].id, 8);
    }
    square.set_visible(true);
    assert!(lock(&square.0).dates.is_some());
    square.set_visible(false);
    let state = lock(&square.0);
    assert!(state.dates.is_none());
    assert_eq!((state.order.as_str(), state.shown[0].id), ("songs", 8));
}
