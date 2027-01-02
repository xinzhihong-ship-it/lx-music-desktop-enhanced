//! What Folia may ask for. Names, checks and answers follow `foliaLink/ops.ts` and
//! `useFoliaLink/handlers.ts` of the original application.
use super::*;
use crate::account::similar_songs;
use crate::backup::public_info;
use crate::library::Library;
use crate::store::{Store, HISTORY, LOVE, QUEUE, TRIAL};

type Reply = std::result::Result<Value, Fail>;
/// Names of the play modes in the order of `player::MODES`.
pub(super) const MODES: [&str; 5] = ["list", "listLoop", "random", "singleLoop", "none"];
const QUALITIES: [(&str, &str); 7] = [
    ("128k", "128K 普音"),
    ("320k", "320K 高音"),
    ("flac", "FLAC 无损"),
    ("hires", "Hires 无损24-Bit"),
    ("atmos", "臻品音质"),
    ("atmos_plus", "臻品音质2.0"),
    ("master", "臻品母带"),
];
const LISTED: [&str; 6] = ["kw", "kg", "tx", "wy", "mg", "qs"];
/// The queue Folia made itself.
const FOLIA_QUEUE: &str = "folia__queue";
const PAGE: usize = 100;
const LISTS_PAGE: u64 = 15;
const MAX_BATCH: usize = 1000;

struct Params<'a>(&'a Value);
impl Params<'_> {
    fn text(&self, name: &str, max: usize) -> std::result::Result<String, Fail> {
        match self.0[name].as_str().map(str::trim) {
            Some(t) if !t.is_empty() && self.0[name].as_str().is_some_and(|t| t.encode_utf16().count() <= max) => Ok(t.into()),
            _ => fail("invalid-params", format!("{name} must be a non-empty string")),
        }
    }
    fn maybe(&self, name: &str, max: usize) -> std::result::Result<Option<String>, Fail> {
        if self.0[name].is_null() || self.0[name] == "" { Ok(None) } else { self.text(name, max).map(Some) }
    }
    fn page(&self, max: u64) -> std::result::Result<u64, Fail> {
        let v = &self.0["page"];
        let n = if v.is_null() { Some(1) } else { v.as_u64().or_else(|| v.as_f64().filter(|f| f.fract() == 0. && *f > 0.).map(|f| f as u64)) };
        n.filter(|n| (1..=max).contains(n)).map_or_else(|| fail("invalid-params", format!("page must be an integer in 1..{max}")), Ok)
    }
    fn number(&self, low: f64, high: f64) -> std::result::Result<f64, Fail> {
        let n = self.0["value"].as_f64().filter(|n| (low..=high).contains(n));
        n.map_or_else(|| fail("invalid-params", format!("value must be a number in {low}..{high}")), Ok)
    }
    fn flag(&self, name: &str) -> std::result::Result<Option<bool>, Fail> {
        match &self.0[name] {
            Value::Null => Ok(None),
            Value::Bool(b) => Ok(Some(*b)),
            _ => fail("invalid-params", format!("{name} must be a boolean")),
        }
    }
    fn one_of<'b>(&self, name: &str, all: &[&'b str]) -> std::result::Result<&'b str, Fail> {
        let found = self.0[name].as_str().and_then(|v| all.iter().find(|a| **a == v));
        found.map_or_else(|| fail("invalid-params", format!("{name} must be one of {}", all.join(", "))), |v| Ok(*v))
    }
    fn songs(&self, name: &str) -> std::result::Result<&Vec<Value>, Fail> {
        match self.0[name].as_array() {
            Some(all) if all.len() <= MAX_BATCH => {
                all.iter().try_for_each(checked)?;
                Ok(all)
            }
            _ => fail("invalid-params", format!("{name} must be an array of at most {MAX_BATCH}")),
        }
    }
    fn song(&self) -> std::result::Result<&Value, Fail> {
        checked(&self.0["musicInfo"])?;
        Ok(&self.0["musicInfo"])
    }
    /// Platform and address of a shared playlist.
    fn shared(&self) -> std::result::Result<(&'static str, String), Fail> {
        let text = self.text("text", 2000)?;
        let source = match self.maybe("source", 20)? {
            Some(_) => self.one_of("source", &LISTED)?,
            None => match catalog::share_platform(&text) {
                Some(source) => source,
                None => return fail("unknown-source", "Cannot tell the platform of this link; pick one"),
            },
        };
        Ok((source, catalog::share_address(&text)))
    }
}
fn checked(v: &Value) -> std::result::Result<(), Fail> {
    let named = v["id"].as_str().is_some_and(|id| !id.is_empty()) && v["name"].is_string() && v["source"].is_string();
    // A path on another computer would make this one sign in there.
    let away = v["meta"]["filePath"].as_str().is_some_and(|p| p.replace('/', "\\").starts_with("\\\\"));
    if !named || !v["meta"].is_object() || away {
        return fail("invalid-params", "musicInfo is not a music info");
    }
    Ok(())
}
fn id_of(info: &Value) -> &str {
    info["id"].as_str().unwrap_or_default()
}
fn infos(songs: &[Song]) -> Vec<Value> {
    songs.iter().filter_map(|s| public_info(s).ok()).collect()
}
fn unique(songs: Vec<Song>) -> Vec<Song> {
    let mut seen = std::collections::HashSet::new();
    songs.into_iter().filter(|s| seen.insert(s.key())).collect()
}
fn list_view(songs: Vec<Song>) -> Result<View> {
    Library::Songs(Arc::new(songs)).search("")
}
fn plays(n: u64) -> String {
    match n {
        100_000_001.. => format!("{}亿", (n / 10_000_000) as f64 / 10.),
        10_001.. => format!("{}万", (n / 1000) as f64 / 10.),
        _ => n.to_string(),
    }
}
fn pages(total: u64, size: u64) -> u64 {
    total.div_ceil(size.max(1))
}

/// One request with what it may use.
struct Desk<'a> {
    shared: &'a Shared,
    access: Access,
}
pub(super) fn handle(shared: &Shared, op: &str, params: &Value) -> Reply {
    let empty = json!({});
    let params = if params.is_null() { &empty } else { params };
    if !params.is_object() {
        return fail("invalid-params", "params must be an object");
    }
    let desk = Desk { shared, access: shared.board().access.clone() };
    let p = Params(params);
    match op {
        "state" => Ok(shared.board().state()),
        "info" => Ok(desk.info()),
        "search" => desk.search(&p.text("text", 200)?, &p.text("source", 20)?, p.page(1000)?),
        "songlistSearch" => desk.find_lists(&p.text("text", 200)?, &p.text("source", 20)?, p.page(1000)?),
        "songlistDetail" => {
            let ((source, text), page) = (p.shared()?, p.page(10000)?);
            desk.list_page(source, &text, page as usize)
        }
        "songlistAll" => {
            let (source, text) = p.shared()?;
            let list = desk.shared_list(source, &text)?;
            Ok(json!({ "source": source, "id": text, "list": infos(&list.songs) }))
        }
        "songlistCollect" => {
            let (source, text) = p.shared()?;
            desk.collect(source, &text, p.maybe("name", 200)?)
        }
        "lyric" => desk.lyric(p.song()?),
        "pic" => Ok(cover::of(&desk.own_song(p.song()?)?).unwrap_or_default()),
        "play" => desk.play(&p),
        "control" => desk.control(&p),
        "queue" => desk.queue(),
        "lists" => desk.lists(),
        "listMusics" => {
            let id = p.text("listId", 200)?;
            Ok(if id == "temp" { desk.temporary()? } else { desk.entries(&id)?.into_iter().map(|e| e.2).collect() })
        }
        "listAdd" => {
            let id = desk.writable(&p.text("listId", 200)?)?;
            let songs = desk.own_songs(p.songs("musicInfos")?)?;
            desk.store()?.add(&id, &songs)?;
            desk.edited()
        }
        "listRemove" => {
            let id = p.text("listId", 200)?;
            let gone = params["ids"].as_array().filter(|a| a.len() <= MAX_BATCH && a.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty())));
            let Some(gone) = gone else { return fail("invalid-params", "ids must be an array of strings") };
            let id = desk.writable(&id)?;
            let gone: std::collections::HashSet<&str> = gone.iter().filter_map(Value::as_str).collect();
            let keys: Vec<String> = desk.store()?.entries(&id)?.into_iter().filter(|e| gone.contains(id_of(&e.2))).map(|e| e.0).collect();
            desk.store()?.take_out(&id, Some(&keys))?;
            desk.edited()
        }
        "likedIds" => Ok(desk.entries("love")?.iter().map(|e| id_of(&e.2)).collect()),
        "accountLists" => Ok(desk.account_lists()),
        "accountListMusics" => desk.account_songs(&p),
        "boards" => {
            let source = p.one_of("source", &LISTED)?;
            let list: Vec<Value> = catalog::ALL_BOARDS
                .iter()
                .filter(|b| b.0 == source && desk.enabled(source))
                .map(|b| json!({ "id": format!("{source}__{}", b.2), "name": b.1, "source": source }))
                .collect();
            if list.is_empty() { fail("not-found", "Charts unavailable") } else { Ok(json!({ "list": list })) }
        }
        "boardTracks" => {
            let (source, id, page) = (p.one_of("source", &LISTED)?, p.text("id", 200)?, p.page(1000)? as usize);
            let Some(number) = id.strip_prefix(source).and_then(|s| s.strip_prefix("__")).filter(|s| !s.is_empty()) else {
                return fail("invalid-params", "invalid chart id");
            };
            let Some(board) = catalog::ALL_BOARDS.iter().find(|b| b.0 == source && desk.enabled(source) && b.2.to_string() == number) else {
                return fail("not-found", "Unknown chart");
            };
            let list = desk.cached(&format!("chart {id}"), || {
                let songs = catalog::board_songs(source, board.2)?;
                Ok(catalog::Shared { source: source.into(), name: board.1.into(), songs, ..Default::default() })
            })?;
            let part: Vec<Song> = list.songs.iter().skip((page - 1) * PAGE).take(PAGE).cloned().collect();
            Ok(json!({ "list": infos(&part), "maxPage": list.songs.len().div_ceil(PAGE), "page": page }))
        }
        "similarSongs" => {
            if !p.song()?["singer"].is_string() {
                return fail("invalid-params", "missing singer");
            }
            Ok(json!({ "list": infos(&similar_songs(&desk.own_song(p.song()?)?)?) }))
        }
        _ => fail("unknown-op", format!("Unknown op: {op}")),
    }
}

impl Desk<'_> {
    fn enabled(&self, source: &str) -> bool {
        self.access.sources.iter().any(|s| s == source)
    }
    fn store(&self) -> std::result::Result<Store, Fail> {
        match &self.access.db {
            Some(path) => Ok(Store::open(path)?),
            None => fail("unavailable", "The library is turned off"),
        }
    }
    fn edited(&self) -> Reply {
        self.shared.order(Order::Edited)?;
        Ok(Value::Null)
    }
    /// The list a program means, in the names used here.
    fn list_id(id: &str) -> std::result::Result<&str, Fail> {
        match id {
            "love" => Ok(LOVE),
            HISTORY | QUEUE | LOVE => fail("not-found", "That list does not exist"),
            _ => Ok(id),
        }
    }
    fn writable(&self, id: &str) -> std::result::Result<String, Fail> {
        let id = Self::list_id(id)?;
        if id != LOVE && id != TRIAL && !self.store()?.lists()?.iter().any(|l| l.id == id) {
            return fail("not-found", "That list does not exist");
        }
        Ok(id.into())
    }
    fn entries(&self, id: &str) -> std::result::Result<Vec<(String, Song, Value)>, Fail> {
        Ok(self.store()?.entries(Self::list_id(id)?)?)
    }
    /// The songs that play now when they are no list of the user.
    fn temporary(&self) -> Reply {
        let temporary = shown_list(&self.shared.board().now.list) == "temp";
        let view = self.access.view.as_ref().filter(|_| temporary);
        Ok(view.map(View::all_songs).transpose()?.map(|s| infos(&s)).unwrap_or_default().into())
    }
    /// The song behind a music info. Addresses of direct links were kept back, so they are looked up.
    fn own_song(&self, v: &Value) -> std::result::Result<Song, Fail> {
        if v["source"] != "https" {
            let mut v = v.clone();
            crate::catalog::repair(&mut v);
            return Ok(Song::from_info(v)?);
        }
        let id = id_of(v);
        let playing = self.shared.board().now.song.clone().map(|s| (*s).clone());
        let mut known: Vec<Song> = playing.into_iter().collect();
        if let Some(view) = &self.access.view {
            known.extend(view.all_songs().unwrap_or_default());
        }
        if let Ok(db) = self.store() {
            for list in db.lists()? {
                known.extend(db.entries(&list.id)?.into_iter().map(|e| e.1));
            }
        }
        let found = known.into_iter().find(|s| public_info(s).is_ok_and(|i| id_of(&i) == id));
        found.map_or_else(|| fail("not-found", "This direct link is no longer known"), Ok)
    }
    fn own_songs(&self, all: &[Value]) -> std::result::Result<Vec<Song>, Fail> {
        all.iter().map(|v| self.own_song(v)).collect()
    }
    fn cached(&self, key: &str, load: impl FnOnce() -> Result<catalog::Shared>) -> std::result::Result<Arc<catalog::Shared>, Fail> {
        const KEEP: Duration = Duration::from_secs(300);
        let lock = || self.shared.lists.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = lock().iter().find(|l| l.0 == key && l.1.elapsed() < KEEP) {
            return Ok(hit.2.clone());
        }
        let list = Arc::new(load()?);
        let mut all = lock();
        all.retain(|l| l.0 != key && l.1.elapsed() < KEEP);
        if all.len() >= 4 {
            all.remove(0);
        }
        all.push((key.into(), Instant::now(), list.clone()));
        Ok(list)
    }
    fn shared_list(&self, source: &str, text: &str) -> std::result::Result<Arc<catalog::Shared>, Fail> {
        self.cached(&format!("{source}__{text}"), || catalog::open_shared(source, text))
    }

    fn info(&self) -> Value {
        let quality = self.shared.board().now.quality.clone();
        let mut qualities: Vec<Value> = QUALITIES.iter().map(|(id, name)| json!({ "id": id, "name": name })).collect();
        if !quality.is_empty() && QUALITIES.iter().all(|q| q.0 != quality) {
            qualities.push(json!({ "id": quality, "name": if quality == "flac24bit" { "FLAC 24-Bit" } else { &quality } }));
        }
        let sources: Vec<Value> = self
            .access
            .sources
            .iter()
            .map(|id| {
                json!({ "id": id, "name": source_name(id), "search": true, "songList": LISTED.contains(&id.as_str()),
                    "playable": self.access.scripts || matches!(id.as_str(), "bili" | "git" | "qs") })
            })
            .collect();
        json!({ "sources": sources, "quality": quality, "qualities": qualities })
    }
    /// The platforms to ask, and whether that is all of them.
    fn asked(&self, source: &str, able: &[&str]) -> std::result::Result<(Vec<String>, bool), Fail> {
        let able = |s: &str| able.is_empty() || able.contains(&s);
        if source == "all" {
            return Ok((self.access.sources.iter().filter(|s| able(s)).cloned().collect(), true));
        }
        if !self.enabled(source) || !able(source) {
            return fail("invalid-params", format!("Cannot search {source}"));
        }
        Ok((vec![source.into()], false))
    }
    fn search(&self, text: &str, source: &str, page: u64) -> Reply {
        let (sources, all) = self.asked(source, &[])?;
        let (mut found, mut total) = (Vec::new(), 0);
        for (_, result) in at_once(&sources, |s| catalog::find(s, text, page)) {
            match result {
                Ok(part) => {
                    total = total.max(part.total);
                    if !all || page <= pages(part.total, catalog::PAGE_SIZE).max(1) {
                        found.extend(part.items);
                    }
                }
                Err(e) if !all => return Err(e.into()),
                Err(_) => {}
            }
        }
        let mut found = unique(found);
        if all {
            catalog::sort_by_match(&mut found, text, |s| format!("{} {}", s.name, s.artist));
        }
        Ok(json!({ "list": infos(&found), "page": page, "maxPage": pages(total, catalog::PAGE_SIZE), "total": total }))
    }
    fn find_lists(&self, text: &str, source: &str, page: u64) -> Reply {
        let (sources, all) = self.asked(source, &LISTED)?;
        let (mut found, mut total, mut most) = (Vec::new(), 0, 0);
        for (source, result) in at_once(&sources, |s| catalog::find_songlists(s, text, page, LISTS_PAGE)) {
            match result {
                Ok(part) => {
                    // This platform has its own page size.
                    let last = pages(part.total, if source == "mg" { catalog::PAGE_SIZE } else { LISTS_PAGE });
                    (total, most) = (total.max(part.total), most.max(last));
                    if !all || part.total == 0 || page <= last {
                        found.extend(part.items);
                    }
                }
                Err(e) if !all => return Err(e.into()),
                Err(_) => {}
            }
        }
        if all {
            catalog::sort_by_match(&mut found, text, |c| c.name.clone());
        }
        let list: Vec<Value> = found
            .iter()
            .map(|c| {
                let id = if c.source == "kg" { format!("id_{}", c.id) } else { c.id.to_string() };
                json!({ "id": id, "source": c.source, "name": c.name, "img": c.cover, "author": c.author, "desc": "",
                    "total": c.track_count, "play_count": plays(c.play_count) })
            })
            .collect();
        Ok(json!({ "list": list, "page": page, "maxPage": most, "total": total }))
    }
    fn list_page(&self, source: &str, text: &str, page: usize) -> Reply {
        let list = self.shared_list(source, text)?;
        let part: Vec<Song> = list.songs.iter().skip((page - 1) * PAGE).take(PAGE).cloned().collect();
        let info = json!({ "name": list.name, "img": list.cover, "desc": list.about, "author": list.author, "play_count": plays(list.plays) });
        Ok(json!({ "source": source, "id": text, "info": info, "list": infos(&part), "page": page, "limit": PAGE, "total": list.songs.len() }))
    }
    fn collect(&self, source: &str, text: &str, name: Option<String>) -> Reply {
        if let Some((id, name)) = self.store()?.collected(source, text)? {
            return Ok(json!({ "listId": id, "name": name, "existed": true }));
        }
        let list = self.shared_list(source, text)?;
        let name = name.or_else(|| Some(list.name.clone()).filter(|n| !n.is_empty())).unwrap_or_else(|| text.into());
        let id = self.store()?.collect(&name, source, text, &list.songs)?;
        self.edited()?;
        Ok(json!({ "listId": id, "name": name, "existed": false }))
    }
    fn lyric(&self, info: &Value) -> Reply {
        {
            let board = self.shared.board();
            if board.id.as_deref() == Some(id_of(info)) {
                if let Some(text) = &board.now.lyric {
                    return Ok(json!({ "content": (!text.is_empty()).then(|| text.to_string()) }));
                }
            }
        }
        let media = crate::media::load_selected(&self.own_song(info)?, true, false, false)?;
        Ok(json!({ "content": lyric::of(&media) }))
    }

    fn play(&self, p: &Params) -> Reply {
        match p.one_of("target", &["list", "search", "songlist", "later", "queue"])? {
            "list" => {
                let (list, id) = (p.text("listId", 200)?, p.text("musicId", 500)?);
                if list == "temp" {
                    let songs = self.access.view.clone();
                    let index = self.temporary()?.as_array().and_then(|all| all.iter().position(|v| id_of(v) == id));
                    let name = self.shared.board().now.list.clone();
                    return self.start(songs.zip(index), name, "The song is not in that list");
                }
                let native = Self::list_id(&list)?;
                self.from_list(native, &id)
            }
            "search" => {
                let song = self.own_song(p.song()?)?;
                self.store()?.add(TRIAL, std::slice::from_ref(&song))?;
                self.edited()?;
                self.from_list(TRIAL, id_of(p.song()?))
            }
            "songlist" => {
                let (source, text) = p.shared()?;
                let wanted = p.maybe("musicId", 500)?;
                let list = self.shared_list(source, &text)?;
                let index = match &wanted {
                    Some(id) => infos(&list.songs).iter().position(|v| id_of(v) == id),
                    None => (!list.songs.is_empty()).then_some(0),
                };
                let view = list_view(list.songs.clone())?;
                self.start(Some(view).zip(index), format!("{source}__{text}"), "The song is not in that song list")
            }
            "queue" => {
                let all = p.songs("musicInfos")?;
                if all.is_empty() {
                    return fail("invalid-params", "musicInfos must not be empty");
                }
                let id = p.text("musicId", 500)?;
                let index = all.iter().position(|v| id_of(v) == id);
                self.start(Some(list_view(self.own_songs(all)?)?).zip(index), FOLIA_QUEUE.into(), "The song is not in that queue")
            }
            _ => {
                let songs = if p.0["musicInfos"].is_null() { vec![self.own_song(p.song()?)?] } else { self.own_songs(p.songs("musicInfos")?)? };
                if songs.is_empty() {
                    return fail("invalid-params", "musicInfos must not be empty");
                }
                let (top, now) = (p.flag("top")?, p.flag("now")? == Some(true));
                self.store()?.place(QUEUE, &songs, now || top != Some(false))?;
                self.shared.order(Order::Later { only_idle: !now })?;
                Ok(Value::Null)
            }
        }
    }
    fn from_list(&self, list: &str, id: &str) -> Reply {
        let path = self.access.db.clone().ok_or_else(|| Fail { code: "unavailable", message: "The library is turned off".into() })?;
        let key = self.store()?.entries(list)?.into_iter().find(|e| id_of(&e.2) == id).map(|e| e.0);
        let view = Library::Saved(path, list.into()).search("")?;
        let index = key.and_then(|k| view.position(&k));
        self.start(Some(view).zip(index), format!("native:{list}"), "The song is not in that list")
    }
    fn start(&self, at: Option<(View, usize)>, list: String, missing: &str) -> Reply {
        let Some((view, index)) = at else { return fail("not-found", missing) };
        self.shared.order(Order::Play { view, index, list })?;
        Ok(Value::Null)
    }
    fn control(&self, p: &Params) -> Reply {
        const ACTIONS: [&str; 11] = ["play", "pause", "toggle", "next", "prev", "seek", "volume", "mute", "rate", "playMode", "quality"];
        let order = match p.one_of("action", &ACTIONS)? {
            "play" => Control::Pause(false),
            "pause" => Control::Pause(true),
            "toggle" => Control::Toggle,
            "next" => Control::Next,
            "prev" => Control::Previous,
            "seek" => Control::Seek((p.number(0., 604800.)? * 1000.) as u64),
            "volume" => Control::Volume((p.number(0., 1.)? * 100.).round() as u8),
            "mute" => Control::Mute(p.flag("value")?.map_or_else(|| fail("invalid-params", "value must be a boolean"), Ok)?),
            "rate" => Control::Speed((p.number(0.5, 2.)? * 100.).round() as u16),
            "playMode" => {
                let name = p.one_of("value", &MODES)?;
                Control::Mode(MODES.iter().position(|m| *m == name).unwrap_or_default())
            }
            _ => Control::Quality(p.one_of("value", &QUALITIES.map(|q| q.0))?.into()),
        };
        self.shared.order(Order::Control(order))?;
        Ok(Value::Null)
    }

    fn queue(&self) -> Reply {
        let (list, later, some) = {
            let board = self.shared.board();
            (board.now.list.clone(), board.now.later, board.id.is_some())
        };
        if !some {
            return Ok(json!({ "listId": null, "isTempPlay": false, "tempListId": null, "list": [], "playLater": [] }));
        }
        let shown = shown_list(&list);
        let songs = match self.access.view.as_ref() {
            Some(view) => infos(&view.all_songs()?),
            None => Vec::new(),
        };
        let waiting: Vec<Value> = match self.store() {
            Ok(db) => db.entries(QUEUE)?.into_iter().map(|e| e.2).collect(),
            Err(_) => Vec::new(),
        };
        Ok(json!({ "listId": shown, "isTempPlay": later, "tempListId": (shown == "temp").then_some(&list), "list": songs, "playLater": waiting }))
    }
    fn lists(&self) -> Reply {
        let db = self.store()?;
        let mut stmt = db.0.prepare("SELECT info FROM albums WHERE id=?1")?;
        let mut all = Vec::new();
        for list in db.lists()? {
            let kind = match list.id.as_str() {
                HISTORY | QUEUE => continue,
                LOVE => "love",
                TRIAL => "default",
                _ => "user",
            };
            let raw: String = stmt.query_row([&list.id], |r| r.get(0))?;
            let info: Value = serde_json::from_str(&raw).unwrap_or_default();
            all.push(json!({ "id": if kind == "love" { "love" } else { &list.id }, "name": list.name, "kind": kind, "count": list.count,
                "source": info["source"], "sourceListId": info["sourceListId"] }));
        }
        all.sort_by_key(|l| match l["kind"].as_str() {
            Some("default") => 0,
            Some("love") => 1,
            _ => 2,
        });
        Ok(all.into())
    }
    fn account_lists(&self) -> Value {
        let Some(accounts) = &self.access.accounts else { return json!([]) };
        let known: Vec<_> = accounts.view().accounts.into_iter().map(|a| a.0).collect();
        let read = at_once(&known, |a| accounts.read(&a.id));
        read.into_iter()
            .map(|(a, lists)| {
                let daily = (a.source != "bili").then_some("每日推荐");
                let mut out = json!({ "id": a.id, "source": a.source, "sourceName": source_name(&a.source), "nickname": a.nickname, "daily": daily, "playlists": [] });
                match lists {
                    Ok(lists) => {
                        let row = |l: &crate::account::Playlist| {
                            json!({ "id": l.id, "name": l.name, "img": l.cover, "desc": "", "author": l.author, "total": l.count,
                                "dirId": (!l.dir.is_empty()).then_some(&l.dir) })
                        };
                        out["playlists"] = lists.iter().map(row).collect();
                    }
                    Err(e) => out["error"] = e.to_string().into(),
                }
                out
            })
            .collect()
    }
    fn account_songs(&self, p: &Params) -> Reply {
        let id = p.text("accountId", 200)?;
        let accounts = self.access.accounts.as_ref().filter(|a| a.view().accounts.iter().any(|(a, _)| a.id == id));
        let Some(accounts) = accounts else { return fail("not-found", "That platform account is not signed in") };
        let songs = if p.0["daily"] == true {
            accounts.daily(&id)?
        } else {
            accounts.tracks(&id, &p.text("playlistId", 500)?, &p.maybe("dirId", 500)?.unwrap_or_default())?
        };
        Ok(json!({ "list": infos(&songs) }))
    }
}

fn source_name(id: &str) -> &str {
    match id {
        "kw" => "酷我音乐",
        "kg" => "酷狗音乐",
        "tx" => "QQ音乐",
        "wy" => "网易音乐",
        "mg" => "咪咕音乐",
        "bili" => "Bilibili",
        "git" => "歌曲索引",
        "qs" => "汽水音乐",
        _ => id,
    }
}
/// Ask several places at the same time. Errors become texts because they cross threads.
fn at_once<K: Sync + Clone, T: Send>(all: &[K], ask: impl Fn(&K) -> Result<T> + Sync) -> Vec<(K, std::result::Result<T, String>)> {
    std::thread::scope(|scope| {
        let ask = &ask;
        let running: Vec<_> = all.iter().map(|k| scope.spawn(move || ask(k).map_err(|e| e.to_string()))).collect();
        let done = running.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("failed".into())));
        all.iter().cloned().zip(done).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Value {
        json!({ "id": id, "name": id, "singer": "s", "source": "wy", "interval": "01:00", "meta": { "songId": id, "albumName": "a" } })
    }
    #[test]
    fn wrong_requests_are_told_apart() {
        let hub = Hub::default();
        let code = |op: &str, p: Value| handle(&hub.shared, op, &p).unwrap_err().code;
        assert_eq!(code("nothing", json!({})), "unknown-op");
        assert_eq!(code("search", json!({ "text": " ", "source": "wy" })), "invalid-params");
        assert_eq!(code("search", json!({ "text": "a", "source": "wy", "page": 1.5 })), "invalid-params");
        assert_eq!(code("search", json!({ "text": "a", "source": "xx" })), "invalid-params");
        assert_eq!(code("control", json!({ "action": "volume", "value": 1.1 })), "invalid-params");
        assert_eq!(code("control", json!({ "action": "mute", "value": 1 })), "invalid-params");
        assert_eq!(code("songlistDetail", json!({ "text": "https://example.com/1" })), "unknown-source");
        assert_eq!(code("boardTracks", json!({ "source": "wy", "id": "kg__1" })), "invalid-params");
        assert_eq!(code("lists", json!({})), "unavailable");
        let far = json!({ "id": "x", "name": "x", "source": "local", "meta": { "filePath": "//host/a.mp3" } });
        assert_eq!(code("pic", json!({ "musicInfo": far })), "invalid-params");
        assert_eq!(code("state", json!([])), "invalid-params");
        assert_eq!((plays(100_000_001), plays(12_345), plays(9)), ("1亿".into(), "1.2万".into(), "9".into()));
    }
    #[test]
    fn catalog_failed_load_never_enters_the_five_minute_cache() {
        let hub = Hub::default();
        let shared = &hub.shared;
        let desk = Desk { shared, access: shared.board().access.clone() };
        let key = "mg__incomplete";
        let partial: Vec<_> = (0..52).map(|id| song(&id.to_string())).collect();
        let failed = desk.cached(key, || crate::bus::shared_in(&json!({
            "songs": partial, "totalCount": 101
        }), "mg"));
        assert!(failed.is_err());
        assert!(shared.lists.lock().unwrap().is_empty());
        let repeated: Vec<_> = (1..=50).chain(1..=51).map(|id| song(&id.to_string())).collect();
        let failed = desk.cached(key, || crate::bus::shared_in(&json!({
            "songs": repeated, "totalCount": 101
        }), "wy"));
        assert!(failed.is_err());
        assert!(shared.lists.lock().unwrap().is_empty());
        let complete = desk.cached(key, || Ok(catalog::Shared {
            name: "complete".into(),
            songs: vec![Song::from_info(song("1"))?],
            ..Default::default()
        })).ok().unwrap();
        let reused = desk.cached(key, || panic!("cache missed")).ok().unwrap();
        assert!(Arc::ptr_eq(&complete, &reused));
    }

    #[test]
    fn lists_and_playback_orders() {
        let dir = std::env::temp_dir().join(format!("lx-folia-ops-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("library.sqlite");
        let hub = Hub::default();
        hub.set_access(Access { db: Some(path.clone()), ..Default::default() });
        let shared = hub.shared.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let done = stop.clone();
        let runtime = std::thread::spawn(move || {
            let mut seen = Vec::new();
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                if let Some(ask) = hub.next_ask() {
                    seen.push(match &ask.order {
                        Order::Play { index, list, view } => format!("{list} {index}/{}", view.len()),
                        Order::Later { only_idle } => format!("later {only_idle}"),
                        Order::Control(c) => format!("{c:?}"),
                        Order::Edited => "edited".into(),
                    });
                    ask.done(Ok(()));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            seen
        });
        let ask = |op: &str, p: Value| handle(&shared, op, &p).unwrap();
        ask("listAdd", json!({ "listId": "love", "musicInfos": [song("a"), song("b")] }));
        assert_eq!(ask("likedIds", json!({})), json!(["a", "b"]));
        ask("listRemove", json!({ "listId": "love", "ids": ["a", "zz"] }));
        assert_eq!(ask("likedIds", json!({})), json!(["b"]));
        assert_eq!(ask("listMusics", json!({ "listId": "love" })), json!([song("b")]));
        // A list that follows its platform does so no longer, or the song would come back.
        let db = Store::open(&path).unwrap();
        let of = |id: &str| Song::from_info(song(id)).unwrap();
        let chart = db.adopt("榜", &crate::lists::Origin::chart("wy", 7), &[of("a"), of("b")]).unwrap();
        db.set_follow(&chart, |f| f.auto = true).unwrap();
        ask("listRemove", json!({ "listId": chart, "ids": ["a"] }));
        assert_eq!((db.keys(&chart, "").unwrap().len(), db.follows()[&chart].auto), (1, false));
        db.delete(&chart).unwrap();
        let missing = handle(&shared, "listAdd", &json!({ "listId": "nope", "musicInfos": [] })).unwrap_err();
        assert_eq!(missing.code, "not-found");
        ask("play", json!({ "target": "list", "listId": "love", "musicId": "b" }));
        ask("play", json!({ "target": "search", "musicInfo": song("c") }));
        ask("play", json!({ "target": "queue", "musicInfos": [song("x"), song("y")], "musicId": "y" }));
        ask("play", json!({ "target": "later", "musicInfos": [song("m"), song("n")] }));
        ask("play", json!({ "target": "later", "musicInfo": song("o"), "now": true }));
        ask("control", json!({ "action": "seek", "value": 1.5 }));
        ask("control", json!({ "action": "playMode", "value": "singleLoop" }));
        let lists = ask("lists", json!({}));
        assert_eq!((&lists[0]["id"], &lists[0]["count"], &lists[1]["id"]), (&json!("default"), &json!(1), &json!("love")));
        let waiting: Vec<String> = Store::open(&path).unwrap().entries(QUEUE).unwrap().into_iter().map(|e| id_of(&e.2).to_owned()).collect();
        assert_eq!(waiting, ["o", "m", "n"]);
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(
            runtime.join().unwrap(),
            ["edited", "edited", "edited", "native:favorites 0/1", "edited", "native:default 0/1", "folia__queue 1/2", "later true", "later false", "Seek(1500)", "Mode(3)"]
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
