//! Popular words, suggestions while typing, and results page after page.
use super::{platform_plugin, shelf::{self, Shelf}, songlist_cards, BgResult, CatalogRequest};
use lx_contract::{memo::Shared, platform_name, HotWordsDto, PluginGate, SearchAction, SearchDto, SonglistCardDto};
use lx_runtime::{
    catalog::{self, words},
    library::Song,
};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

const HOT: &str = "library.hot-search";
const TIPS: &str = "library.search-tips";
/// Popular words change during the day.

/// A search and the page it has come to.
#[derive(Clone, Default)]
pub(super) struct Quest {
    pub source: String,
    /// The platforms behind `source`.
    pub sources: Vec<String>,
    pub text: String,
    pub lists: bool,
    pub page: u64,
}
impl Quest {
    pub fn list_id(&self) -> String {
        format!("search:{}:{}", self.source, self.text)
    }
    fn ask(self) -> BgResult {
        let answer = if self.lists {
            let ask = || catalog::find_lists(&self.sources, &self.text, self.page);
            // The servers refuse now and then, more so when page follows page.
            let again = |_| {
                std::thread::sleep(std::time::Duration::from_millis(500));
                ask()
            };
            ask().or_else(again).or_else(again).map(|(cards, more)| (Vec::new(), songlist_cards(cards), more, ""))
        } else {
            catalog::find_songs(&self.sources, &self.text, self.page).map(|(songs, more, note)| (songs, Vec::new(), more, note))
        };
        BgResult::Found(match answer {
            Ok((songs, cards, more, note)) => Found { quest: self, songs, cards, more, note, error: String::new() },
            Err(e) => Found { quest: self, songs: Vec::new(), cards: Vec::new(), more: false, note: "", error: e.to_string() },
        })
    }
    pub fn start(self, to: std::sync::mpsc::Sender<BgResult>) {
        std::thread::spawn(move || {
            let _ = to.send(self.ask());
            lx_runtime::pulse::wake();
        });
    }
}
pub(super) struct Found {
    pub quest: Quest,
    pub songs: Vec<Song>,
    pub cards: Vec<SonglistCardDto>,
    pub more: bool,
    /// Why there is less than usual.
    pub note: &'static str,
    pub error: String,
}

#[derive(Default)]
struct Words {
    /// The source asked for last.
    wanted: String,
    hot: Vec<(Instant, HotWordsDto)>,
    /// The part of `hot` that was asked for, in the order of the platforms.
    shown: Shared<HotWordsDto>,
    asking: usize,
    /// The beginning asked for last. `tips` belongs to `tips_for` until the answer comes.
    typed: String,
    tips_for: String,
    tips: Vec<String>,
    /// Grows whenever older suggestions become useless.
    round: u64,
}
#[derive(Default)]
pub(super) struct Search {
    words: Arc<Mutex<Words>>,
    /// The next page. Dropped by a new search.
    pub request: CatalogRequest,
    pub quest: Quest,
    pub more: bool,
    pub error: String,
    /// The playlists that were found.
    pub shelf: Shelf,
    /// Pages and playlists that are fetched one after another, to be put in order together.
    goal: (u64, usize),
    /// Searches for songs before this one and whether they have more, for when their songs are shown again.
    past: Vec<(Quest, bool)>,
}
pub(super) const ORDER: &str = "search_order";

fn lock(state: &Mutex<Words>) -> MutexGuard<'_, Words> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}
/// Platforms without words of their own borrow those of Kuwo, like the original.
fn lender(source: &str) -> &str {
    if lx_runtime::bus::platform(source).is_some() && lx_runtime::bus::does("hot", source) {
        return source;
    }
    if words::SOURCES.contains(&source) { source } else { "kw" }
}

/// Those of the player, and the platforms of plugins that have it.
fn everyone(part: &str) -> Vec<&'static str> {
    words::SOURCES.into_iter().chain(lx_runtime::bus::platforms().into_iter().map(|p| p.id).filter(|id| lx_runtime::bus::does(part, id))).collect()
}

impl Words {
    fn show(&mut self) {
        let all = everyone("hot");
        let wanted = all.iter().filter(|s| self.wanted == "all" || **s == lender(&self.wanted));
        let list = wanted.filter_map(|s| self.hot.iter().find(|h| h.1.source == *s));
        self.shown = list.map(|h| h.1.clone()).collect::<Vec<_>>().into();
    }
}

impl Search {
    /// Keeps what is needed to go on with the search that another one takes the place of.
    fn put_by(&mut self) {
        if self.quest.lists || self.quest.page == 0 {
            return;
        }
        let id = self.quest.list_id();
        self.past.retain(|p| p.0.list_id() != id);
        self.past.push((self.quest.clone(), self.more));
        if self.past.len() > super::BEEN.0 {
            self.past.remove(0);
        }
    }
    /// The songs of a search are on screen again: `More` goes on with that one. Playlists that were found since stay.
    pub fn resume(&mut self, id: &str) {
        if self.quest.lists || self.quest.page > 0 && self.quest.list_id() == id {
            return;
        }
        let Some(at) = self.past.iter().position(|p| p.0.list_id() == id) else { return };
        let (quest, more) = self.past.remove(at);
        self.begin(quest);
        self.more = more;
    }
    pub fn begin(&mut self, quest: Quest) {
        self.put_by();
        self.request = Default::default();
        self.quest = quest;
        self.more = false;
        self.error.clear();
        self.shelf.clear();
        self.aim();
    }
    pub fn restore(order: Option<&str>) -> Self {
        let search = Self::default();
        let _ = search.shelf.set_order(order.unwrap_or(""));
        search
    }
    /// One page is too little to compare.
    fn aim(&mut self) {
        let ordered = self.quest.lists && !self.shelf.order().is_empty();
        self.goal = if ordered { ((self.quest.page / shelf::PAGES + 1) * shelf::PAGES, self.shelf.len() + shelf::MANY) } else { (0, 0) };
    }
    /// Playlists of a page have come, or did not come. Asks for the next one while there are too few to compare.
    pub fn go_on(&mut self) {
        let few = self.quest.page < self.goal.0 && self.shelf.len() < self.goal.1;
        if self.more && self.error.is_empty() && few && self.request.0.is_none() {
            let quest = Quest { page: self.quest.page + 1, ..self.quest.clone() };
            quest.start(self.request.begin());
        }
        self.shelf.look_up();
    }
    /// `open` is the list on screen: more songs only follow the songs they belong to.
    pub fn apply(&mut self, action: &SearchAction, open: &str, gate: &dyn PluginGate) -> Result<(), String> {
        match action {
            SearchAction::Hot { source } => {
                if !gate.is_plugin_enabled(HOT) {
                    return Err("热门搜索插件已停用".into());
                }
                let mut state = lock(&self.words);
                state.hot.retain(|h| h.0.elapsed().as_secs() < 60 * lx_runtime::limits::HOT_MINUTES.get());
                if state.wanted != *source {
                    state.wanted = source.clone();
                    state.show();
                }
                if state.asking > 0 {
                    return Ok(());
                }
                for source in everyone("hot") {
                    let on = platform_plugin(source).is_ok_and(|id| gate.is_plugin_enabled(id));
                    let wanted = if state.wanted == "all" { on } else { source == lender(&state.wanted) };
                    if !wanted || state.hot.iter().any(|h| h.1.source == source) {
                        continue;
                    }
                    state.asking += 1;
                    let shared = self.words.clone();
                    std::thread::spawn(move || {
                        let found = words::hot(source).or_else(|_| words::hot(source));
                        let mut state = lock(&shared);
                        state.asking -= 1;
                        // Without popular words the page still has the history. Asked again on the next visit.
                        if let Ok(mut words) = found {
                            words.truncate(30);
                            state.hot.push((Instant::now(), HotWordsDto { source: source.into(), name: platform_name(source).into(), words }));
                            state.show();
                        }
                        drop(state);
                        lx_runtime::pulse::wake();
                    });
                }
            }
            SearchAction::Tips { source, text } => {
                let text = text.trim().to_owned();
                let mut state = lock(&self.words);
                if state.typed == text {
                    return Ok(());
                }
                state.round += 1;
                state.typed = text.clone();
                // An address is opened, not searched.
                if text.is_empty() || text.chars().count() > 60 || text.contains("://") || !gate.is_plugin_enabled(TIPS) {
                    state.tips.clear();
                    state.tips_for = text;
                    return Ok(());
                }
                let (shared, round, source) = (self.words.clone(), state.round, lender(source).to_owned());
                std::thread::spawn(move || {
                    let found = words::tips(&source, &text).unwrap_or_default();
                    let mut state = lock(&shared);
                    if state.round != round {
                        return;
                    }
                    (state.tips, state.tips_for) = (found, text);
                    drop(state);
                    lx_runtime::pulse::wake();
                });
            }
            SearchAction::More => {
                if self.request.0.is_some() || !(self.more || !self.error.is_empty() && self.quest.page > 0) {
                    return Ok(());
                }
                if !self.quest.lists && open != self.quest.list_id() {
                    return Err("搜索结果已经关闭，请重新搜索".into());
                }
                let sources = self.quest.sources.iter().filter(|s| platform_plugin(s).is_ok_and(|id| gate.is_plugin_enabled(id)));
                let quest = Quest { sources: sources.cloned().collect(), page: self.quest.page + 1, ..self.quest.clone() };
                if quest.sources.is_empty() {
                    return Err("该平台插件已停用，请在插件中心启用".into());
                }
                self.error.clear();
                self.aim();
                quest.start(self.request.begin());
            }
            SearchAction::Order { order } => {
                self.shelf.set_order(order)?;
                if self.quest.lists && self.quest.page > 0 && self.shelf.len() < shelf::MANY && self.quest.page < shelf::PAGES {
                    self.aim();
                    self.go_on();
                }
            }
        }
        Ok(())
    }
    pub fn dto(&self, open: &str, gate: &dyn PluginGate) -> SearchDto {
        let state = lock(&self.words);
        let tips = gate.is_plugin_enabled(TIPS);
        SearchDto {
            hot: if gate.is_plugin_enabled(HOT) { state.shown.clone() } else { Default::default() },
            hot_loading: state.asking > 0,
            tips_for: if tips { state.tips_for.clone() } else { String::new() },
            tips: if tips { state.tips.clone() } else { Vec::new() },
            more: self.more && (self.quest.lists || open == self.quest.list_id()),
            loading_more: self.request.0.is_some(),
            error: self.error.clone(),
            orders: shelf::orders(),
            order: self.shelf.order().into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quest(text: &str, lists: bool, page: u64) -> Quest {
        Quest { source: "wy".into(), sources: vec!["wy".into()], text: text.into(), lists, page }
    }
    #[test]
    fn a_search_goes_on_where_it_was() {
        let mut search = Search::default();
        search.begin(quest("a", false, 3));
        search.more = true;
        search.begin(quest("b", false, 1));
        assert!(!search.more);
        search.resume("search:wy:a");
        assert_eq!((search.quest.text.as_str(), search.quest.page, search.more), ("a", 3, true));
        search.resume("search:wy:b");
        assert_eq!((search.quest.text.as_str(), search.quest.page, search.more), ("b", 1, false));
        // Nothing is known of this one, so nothing changes.
        search.resume("search:wy:c");
        assert_eq!(search.quest.text, "b");
        // The playlists that were found are still shown.
        search.begin(quest("a", true, 2));
        search.resume("search:wy:b");
        assert!(search.quest.lists);
        for n in 0..20 {
            search.begin(quest(&n.to_string(), false, 1));
        }
        assert_eq!(search.past.len(), super::super::BEEN.0);
    }
}
