//! The playlist square: one platform at a time, page after page.
use super::{platform_plugin, songlist_cards};
use lx_contract::{memo::Shared, platform_name, PlazaAction, PlazaDto, PlazaGroupDto, PlazaTagDto, PluginGate, SonglistCardDto};
use lx_runtime::catalog::plaza::{self, SOURCES};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

pub(super) const PREF: &str = "plaza";

/// Orders of the playlists that are here, whatever the platform offers.
const ORDERS: [(&str, &str); 5] = [("", "平台顺序"), ("new", "日期从新到旧"), ("old", "日期从旧到新"), ("plays", "播放量从高到低"), ("songs", "歌曲从多到少")];
/// Pages that are put in order together.
const PAGES: u64 = 5;

#[derive(Clone, Default)]
struct Tags {
    hot: Shared<PlazaTagDto>,
    groups: Shared<PlazaGroupDto>,
}
#[derive(Default)]
struct State {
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
    /// Kept while the program runs, by platform and identifier.
    details: HashMap<(String, u64), plaza::Detail>,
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
    fn clear(&mut self) {
        self.round += 1;
        self.lists.clear();
        self.shown = Default::default();
        (self.page, self.goal, self.more, self.loading) = (0, 0, false, false);
        self.error.clear();
    }
    fn arrange(&mut self) {
        let mut all = self.lists.clone();
        for list in &mut all {
            let Some(d) = self.details.get(&(list.source.clone(), list.id)) else { continue };
            (list.created, list.updated) = (d.created, d.updated);
            list.play_count = list.play_count.max(d.plays);
            list.track_count = list.track_count.max(d.tracks);
            if list.author.is_empty() {
                list.author.clone_from(&d.author);
            }
        }
        let day = |l: &SonglistCardDto| l.updated.max(l.created);
        // What the platform does not say comes last.
        match self.order.as_str() {
            "new" => all.sort_by_key(|l| std::cmp::Reverse(day(l))),
            "old" => all.sort_by_key(|l| if day(l) == 0 { u64::MAX } else { day(l) }),
            "plays" => all.sort_by_key(|l| std::cmp::Reverse(l.play_count)),
            "songs" => all.sort_by_key(|l| std::cmp::Reverse(l.track_count)),
            _ => {}
        }
        self.shown = all.into();
    }
    fn find(&self, wanted: &str) -> Option<PlazaTagDto> {
        let tags = self.tags.get(&self.source)?;
        let all = || tags.hot.iter().chain(tags.groups.iter().flat_map(|g| &g.tags));
        all().find(|t| t.id == wanted).or_else(|| all().find(|t| t.name == wanted)).cloned()
    }
}

/// Asks for the dates that the pages of some platforms leave out, a few at a time.
fn look_up(shared: &Arc<Mutex<State>>, state: &State) {
    let source = state.source.clone();
    if !plaza::has_details(&source) {
        return;
    }
    let ids: Vec<u64> = state.lists.iter().map(|l| l.id).filter(|id| !state.details.contains_key(&(source.clone(), *id))).collect();
    let round = state.round;
    let queue = Arc::new(Mutex::new(ids));
    for _ in 0..6 {
        let (queue, shared, source) = (queue.clone(), shared.clone(), source.clone());
        std::thread::spawn(move || {
            let mut found = Vec::new();
            loop {
                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
                if let Some(d) = next.and_then(|id| Some((id, plaza::detail(&source, id).ok()?))) {
                    found.push(d);
                }
                // Not after every answer, the page would never rest.
                if next.is_none() || found.len() >= 6 {
                    let mut state = lock(&shared);
                    let current = state.round == round;
                    let news = !found.is_empty();
                    state.details.extend(found.drain(..).map(|(id, d)| ((source.clone(), id), d)));
                    if current && news {
                        state.arrange();
                        lx_runtime::pulse::wake();
                    }
                    if next.is_none() || !current {
                        return;
                    }
                }
            }
        });
    }
}

impl Plaza {
    /// `saved` is `source,sort;order,tag,tag name`.
    pub fn restore(saved: Option<&str>) -> Self {
        let mut state = State::default();
        if let Some([source, sort, id, name]) = saved.map(|s| s.splitn(4, ',').collect::<Vec<_>>()).as_deref() {
            if SOURCES.contains(source) {
                let (sort, order) = sort.split_once(';').unwrap_or((sort, ""));
                (state.source, state.sort) = (source.to_string(), sort.to_string());
                state.order = ORDERS.iter().find(|o| o.0 == order).map_or("", |o| o.0).into();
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
        let shared = shared.clone();
        std::thread::spawn(move || {
            // The servers refuse now and then, the original asks three times too.
            let mut answer = plaza::lists(&source, &sort, &tag, page);
            for _ in 0..2 {
                if answer.is_ok() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(400));
                answer = plaza::lists(&source, &sort, &tag, page);
            }
            let mut state = lock(&shared);
            if state.round != round {
                return;
            }
            state.loading = false;
            match answer {
                Ok(found) => {
                    let before = state.lists.len();
                    // Pages overlap when something new came in between.
                    let new: Vec<_> = songlist_cards(found.items).into_iter().filter(|new| !state.lists.iter().any(|old| old.id == new.id)).collect();
                    state.lists.extend(new);
                    state.more = found.more && state.lists.len() > before;
                    state.page = page;
                    state.arrange();
                    look_up(&shared, &state);
                    if state.more && page < state.goal {
                        Self::next(&shared, &mut state);
                    }
                }
                Err(e) => state.error = e.to_string(),
            }
            drop(state);
            lx_runtime::pulse::wake();
        });
    }
    /// Returns what to remember for the next start.
    pub fn apply(&self, action: &PlazaAction, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let mut state = lock(&self.0);
        match action {
            PlazaAction::Open { source, sort, order, tag } => {
                let current = Some(state.source.clone()).filter(|s| enabled(gate, s));
                let wanted = match source {
                    Some(s) if SOURCES.contains(&s.as_str()) => s.clone(),
                    Some(_) => return Err("该平台没有歌单广场".into()),
                    None => current.or_else(|| SOURCES.iter().find(|s| enabled(gate, s)).map(|s| s.to_string())).ok_or("请先在插件中心启用一个音乐平台")?,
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
                        let new = ORDERS.iter().find(|x| x.0 == o || x.1 == o).ok_or("没有这种排序")?.0;
                        std::mem::replace(&mut state.order, new.into()) != new
                    }
                    None => false,
                };
                self.load_tags(&mut state);
                let changed = before != (state.source.clone(), state.sort.clone(), state.tag.id.clone());
                if changed {
                    state.clear();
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
                Ok((changed || ordered).then(|| format!("{},{};{},{},{}", state.source, state.sort, state.order, state.tag.id, state.tag.name)))
            }
            PlazaAction::More => {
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
            sources: SOURCES.iter().filter(|s| enabled(gate, s)).map(|s| PlazaTagDto { id: s.to_string(), name: platform_name(s).into() }).collect(),
            source: if on { state.source.clone() } else { String::new() },
            sorts: plaza::sorts(&state.source).iter().filter(|_| on).map(|s| PlazaTagDto { id: s.0.into(), name: s.1.into() }).collect(),
            sort: state.sort.clone(),
            orders: ORDERS.iter().filter(|_| on).map(|o| PlazaTagDto { id: o.0.into(), name: o.1.into() }).collect(),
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
