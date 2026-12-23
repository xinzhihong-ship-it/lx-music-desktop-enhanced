//! Popular words, suggestions while typing, and results page after page.
use super::{platform_plugin, songlist_cards, BgResult, CatalogRequest};
use lx_contract::{memo::Shared, platform_name, HotWordsDto, PluginGate, SearchAction, SearchDto, SonglistCardDto};
use lx_runtime::{
    catalog::{self, words},
    library::Song,
};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const HOT: &str = "library.hot-search";
const TIPS: &str = "library.search-tips";
/// Popular words change during the day.
const FRESH: Duration = Duration::from_secs(30 * 60);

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
            catalog::find_lists(&self.sources, &self.text, self.page).map(|(cards, more)| (Vec::new(), songlist_cards(cards), more, ""))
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
}

fn lock(state: &Mutex<Words>) -> MutexGuard<'_, Words> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}
/// Platforms without words of their own borrow those of Kuwo, like the original.
fn lender(source: &str) -> &str {
    if words::SOURCES.contains(&source) { source } else { "kw" }
}

impl Words {
    fn show(&mut self) {
        let wanted = words::SOURCES.iter().filter(|s| self.wanted == "all" || **s == lender(&self.wanted));
        let list = wanted.filter_map(|s| self.hot.iter().find(|h| h.1.source == *s));
        self.shown = list.map(|h| h.1.clone()).collect::<Vec<_>>().into();
    }
}

impl Search {
    pub fn begin(&mut self, quest: Quest) {
        self.request = Default::default();
        self.quest = quest;
        self.more = false;
        self.error.clear();
    }
    /// `open` is the list on screen: more songs only follow the songs they belong to.
    pub fn apply(&mut self, action: &SearchAction, open: &str, gate: &dyn PluginGate) -> Result<(), String> {
        match action {
            SearchAction::Hot { source } => {
                if !gate.is_plugin_enabled(HOT) {
                    return Err("热门搜索插件已停用".into());
                }
                let mut state = lock(&self.words);
                state.hot.retain(|h| h.0.elapsed() < FRESH);
                if state.wanted != *source {
                    state.wanted = source.clone();
                    state.show();
                }
                if state.asking > 0 {
                    return Ok(());
                }
                for source in words::SOURCES {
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
                quest.start(self.request.begin());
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
        }
    }
}
