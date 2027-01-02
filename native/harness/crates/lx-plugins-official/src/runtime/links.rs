//! `lxmusic://` links and the start options `-search=` and `-play=`, as the original has them.
use super::{BgResult, OfficialRuntime, PlayOrigin};
use lx_contract::{CapabilityRuntime, KernelCommand, PluginGate};
use lx_runtime::{
    catalog,
    library::Song,
    store::{self, Store, QUEUE},
};
use serde_json::{json, Value};

pub(super) const ID: &str = "integration.links";

/// What a link asks for.
#[derive(Debug, PartialEq)]
pub(super) enum Wish {
    Search { text: String, source: String },
    /// Song data in the old form of the platforms.
    Play(Box<Value>),
    /// The song is looked for on all platforms. `later` puts it into the queue.
    Find { name: String, singer: String, album: String, length: String, later: bool },
    /// `input` as for an online playlist. `play` starts at this place, beginning with 0.
    Songlist { input: String, play: Option<usize> },
    /// One of the user's own lists.
    Own { name: String, play: usize },
    Player(&'static str),
    /// Another device invites this one to sync.
    Join(String),
}

fn text(v: &Value, key: &str, most: usize) -> String {
    let all = match &v[key] {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    // Names arrive with the entities of the pages they were taken from.
    let plain = [("&nbsp;", " "), ("&quot;", "\""), ("&apos;", "'"), ("&#039;", "'"), ("&#39;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")].iter().fold(all, |t, (from, to)| t.replace(from, to));
    plain.chars().take(most).collect()
}
fn platform(source: &str) -> Result<&str, String> {
    ["wy", "tx", "kg", "kw", "mg", "qs"].contains(&source).then_some(source).ok_or_else(|| format!("链接里的平台「{source}」无效"))
}
fn songlist(source: &str, id: &str, play: Option<usize>) -> Result<Wish, String> {
    let source = platform(source)?;
    if id.is_empty() || id.len() > 500 {
        return Err("链接里没有歌单编号或地址".into());
    }
    Ok(Wish::Songlist { input: if id.starts_with("http") { id.into() } else { format!("{source}:{id}") }, play })
}

pub(super) fn read(link: &str) -> Result<Wish, String> {
    let link = link.trim();
    if link.len() > 20_000 {
        return Err("链接过长".into());
    }
    if let Some(words) = link.strip_prefix("-search=") {
        return search(words.trim_matches('"'), "");
    }
    if let Some(what) = link.strip_prefix("-play=") {
        return start_option(what.trim_matches('"'));
    }
    let rest = link.strip_prefix("lxmusic://").ok_or("不是 lxmusic:// 链接")?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let mut parts = path.split('/').map(lx_runtime::net::decode);
    let (kind, action) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let paths: Vec<String> = parts.filter(|p| !p.is_empty()).collect();
    let data = query.split('&').find_map(|p| p.strip_prefix("data=")).map(lx_runtime::net::decode);
    let data: Value = data.map(|d| serde_json::from_str(&d).map_err(|_| "链接里的数据无法读取")).transpose()?.unwrap_or_default();
    let at = |i: usize| paths.get(i).map(String::as_str).unwrap_or_default();
    match (kind.as_str(), action.trim_end_matches('/')) {
        ("music", "search") if data.is_object() => search(&text(&data, "keywords", 128), &text(&data, "source", 8)),
        ("music", "search") if paths.len() > 1 => search(at(1), at(0)),
        ("music", "search") => search(at(0), ""),
        ("music", "play") => {
            platform(data["source"].as_str().unwrap_or_default())?;
            if text(&data, "name", 200).is_empty() || text(&data, "songmid", 64).is_empty() {
                return Err("链接里缺少歌名或歌曲编号".into());
            }
            Ok(Wish::Play(Box::new(data)))
        }
        ("music", "searchPlay") => {
            let (name, singer) = if data.is_object() { (text(&data, "name", 200), text(&data, "singer", 200)) } else {
                at(0).split_once('-').map_or_else(|| (at(0).trim().to_owned(), String::new()), |(n, s)| (n.trim().into(), s.trim().into()))
            };
            if name.is_empty() {
                return Err("链接里缺少歌名".into());
            }
            Ok(Wish::Find { name, singer, album: text(&data, "albumName", 200), length: text(&data, "interval", 64), later: data["playLater"] == true })
        }
        ("songlist", "open") if data.is_object() => songlist(&text(&data, "source", 8), &first(&data), None),
        ("songlist", "open") => songlist(at(0), at(1), None),
        ("songlist", "play") if data.is_object() => songlist(&text(&data, "source", 8), &first(&data), Some(data["index"].as_u64().unwrap_or(0) as usize)),
        ("songlist", "play") => songlist(at(0), at(1), Some(at(2).parse().unwrap_or(0))),
        ("sync", "join") => Ok(Wish::Join(link.into())),
        ("player", action) => Ok(Wish::Player(match action {
            "play" => "play",
            "pause" => "pause",
            "skipNext" => "next",
            "skipPrev" => "prev",
            "togglePlay" => "toggle-play",
            "collect" => "love",
            "uncollect" => "unlove",
            "dislike" => "dislike",
            other => return Err(format!("链接里的操作「{other}」无效")),
        })),
        (kind, action) => Err(format!("链接「{kind}/{action}」无效")),
    }
}
fn first(data: &Value) -> String {
    Some(text(data, "id", 64)).filter(|id| !id.is_empty()).unwrap_or_else(|| text(data, "url", 500))
}
fn search(words: &str, source: &str) -> Result<Wish, String> {
    let text: String = words.trim().chars().take(128).collect();
    if text.is_empty() {
        return Err("链接里没有要搜索的内容".into());
    }
    let source = if lx_runtime::bus::BUILT_IN.contains(&source) || lx_runtime::bus::platform(source).is_some() { source } else { "all" };
    Ok(Wish::Search { text, source: source.into() })
}
/// `type=songList&source=kw&link=1&index=2` or `type=songList&source=myList&name=x`. Places begin with 1.
fn start_option(what: &str) -> Result<Wish, String> {
    let get = |key: &str| what.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| lx_runtime::net::decode(v)).unwrap_or_default();
    if get("type") != "songList" {
        return Err("-play 只支持 type=songList".into());
    }
    let place = get("index").parse::<usize>().unwrap_or(1).max(1) - 1;
    match get("source").as_str() {
        "myList" if get("name").is_empty() => Err("-play 缺少歌单名称".into()),
        "myList" => Ok(Wish::Own { name: get("name"), play: place }),
        source => songlist(source, &get("link"), Some(place)),
    }
}

/// A song from data in the old form, which custom sources still use.
pub(super) fn song(data: &Value) -> Result<Song, String> {
    let source = data["source"].as_str().unwrap_or_default();
    let id = text(data, "songmid", 64);
    let mut levels = serde_json::Map::new();
    let mut names = Vec::new();
    for level in data["types"].as_array().into_iter().flatten().take(12) {
        if let Some(kind) = level["type"].as_str().filter(|k| k.len() < 16) {
            names.push(json!({ "type": kind, "size": level["size"] }));
            levels.insert(kind.into(), json!({ "size": level["size"], "hash": level["hash"] }));
        }
    }
    let picture = text(data, "img", 1024);
    let mut meta = json!({
        "songId": data["songmid"], "albumName": text(data, "albumName", 200), "albumId": data["albumId"],
        "picUrl": if picture.starts_with("http") { json!(picture) } else { Value::Null },
        "qualitys": names, "_qualitys": levels,
    });
    let whole = match source {
        "kg" => {
            meta["hash"] = json!(text(data, "hash", 64));
            format!("{id}_{}", text(data, "hash", 64))
        }
        "tx" => {
            meta["strMediaMid"] = json!(text(data, "strMediaMid", 64));
            meta["albumMid"] = json!(text(data, "albumMid", 64));
            format!("tx_{id}")
        }
        "mg" => {
            for key in ["lrcUrl", "mrcUrl", "trcUrl"] {
                meta[key] = json!(text(data, key, 1024));
            }
            meta["copyrightId"] = json!(text(data, "copyrightId", 64));
            format!("mg_{}", text(data, "copyrightId", 64))
        }
        _ => format!("{source}_{id}"),
    };
    let song = json!({ "id": whole, "name": text(data, "name", 200), "singer": text(data, "singer", 200), "source": source, "interval": text(data, "interval", 64), "meta": meta });
    Song::from_info(song).map_err(|e| e.to_string())
}

impl OfficialRuntime {
    pub(super) fn open_link(&mut self, link: &str, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        if !gate.is_plugin_enabled(ID) {
            return Err("链接插件已停用，请在插件中心启用".into());
        }
        match read(link)? {
            Wish::Search { text, source } => self.handle(&KernelCommand::SearchOnline { query: text, source, search_lists: false }, gate),
            Wish::Play(data) => self.play_direct_song(song(&data)?, gate),
            Wish::Songlist { input, play } => {
                let done = self.handle(&KernelCommand::ImportOnlinePlaylist { input }, gate)?;
                self.play_after = play.map(super::Start::At);
                Ok(done)
            }
            Wish::Own { name, play } => {
                let all = self.build_playlists(gate);
                // Links made before the list of the songs to play next got its new name.
                let old = || all.iter().find(|l| name == store::QUEUE_ONCE && l.id == format!("native:{QUEUE}"));
                let list = all.iter().find(|l| l.name == name).or_else(old).cloned().ok_or_else(|| format!("没有名为「{name}」的歌单"))?;
                self.handle(&KernelCommand::OpenPlaylist { playlist_id: list.id }, gate)?;
                self.play_shown(play, gate)
            }
            Wish::Player(what @ ("play" | "pause")) => {
                if (what == "play") == (self.playing || self.loading) {
                    return Ok(None);
                }
                self.handle(&KernelCommand::TogglePlay, gate)
            }
            Wish::Player(what) => self.press(what, gate),
            Wish::Join(link) => self.devices.ask(&link).map(Some),
            Wish::Find { name, singer, album, length, later } => {
                let platforms: Vec<String> = Self::enabled_platform_sources(gate).into_iter().filter(|p| p != "bili").collect();
                if platforms.is_empty() {
                    return Err("请在插件中心启用至少一个平台".into());
                }
                let like = json!({ "id": "link", "source": "link", "name": name, "singer": singer, "interval": length, "meta": { "albumName": album } });
                let like = Song::from_info(like).map_err(|e| e.to_string())?;
                let message = format!("正在查找「{name}」…");
                self.status_message = Some(message.clone());
                let tx = self.bg_tx.clone();
                std::thread::spawn(move || {
                    let found = catalog::same_songs(&like, &platforms).into_iter().next();
                    let _ = tx.send(BgResult::Linked { name, song: found.map(Box::new), later });
                });
                Ok(Some(message))
            }
        }
    }
    /// The song of a link was looked for on the platforms.
    pub(super) fn linked(&mut self, name: String, song: Option<Song>, later: bool, gate: &dyn PluginGate) {
        let Some(song) = song else {
            self.status_message = Some(format!("没有找到「{name}」"));
            return;
        };
        let done = if later {
            self.store_path.as_ref().ok_or("曲库不可用".to_owned()).and_then(|p| Store::open(p).and_then(|db| db.add("queue", std::slice::from_ref(&song))).map_err(|e| e.to_string()))
                .map(|_| Some(format!("已加入「下一首播放」：「{}」", song.name)))
        } else {
            self.play_direct_song(song, gate)
        };
        match done {
            Ok(Some(news)) | Err(news) => self.status_message = Some(news),
            Ok(None) => {}
        }
    }
    /// Plays the list on screen from this place on, or its last song.
    pub(super) fn play_shown(&mut self, place: usize, gate: &dyn PluginGate) -> Result<Option<String>, String> {
        let view = self.current_view.clone().filter(|v| v.len() > 0).ok_or("歌单里没有歌曲")?;
        let place = place.min(view.len() - 1);
        self.chose(PlayOrigin::Selection);
        self.play_index(view, place, self.active_playlist_id.clone(), gate)
    }
}

#[test]
fn links_are_read_like_the_original() {
    let list = |input: &str, play| Ok(Wish::Songlist { input: input.into(), play });
    for (link, wish) in [
        ("lxmusic://music/search/%E6%99%B4%E5%A4%A9", Ok(Wish::Search { text: "晴天".into(), source: "all".into() })),
        ("lxmusic://music/search/kw/a%20b", Ok(Wish::Search { text: "a b".into(), source: "kw".into() })),
        ("lxmusic://music/search?data=%7B%22keywords%22%3A%22x%22%2C%22source%22%3A%22tx%22%7D", Ok(Wish::Search { text: "x".into(), source: "tx".into() })),
        ("lxmusic://music/searchPlay/a-b", Ok(Wish::Find { name: "a".into(), singer: "b".into(), album: String::new(), length: String::new(), later: false })),
        ("lxmusic://songlist/open/kw/123", list("kw:123", None)),
        ("lxmusic://songlist/play/wy/https%3A%2F%2Fmusic.163.com%2F%23%2Fplaylist%3Fid%3D1/3", list("https://music.163.com/#/playlist?id=1", Some(3))),
        ("lxmusic://songlist/play?data=%7B%22source%22%3A%22mg%22%2C%22id%22%3A9%2C%22index%22%3A2%7D", list("mg:9", Some(2))),
        ("lxmusic://player/skipNext", Ok(Wish::Player("next"))),
        ("-search=\"歌\"", Ok(Wish::Search { text: "歌".into(), source: "all".into() })),
        ("-play=type=songList&source=myList&name=我喜欢&index=2", Ok(Wish::Own { name: "我喜欢".into(), play: 1 })),
        ("-play=type=songList&source=kw&link=5", list("kw:5", Some(0))),
    ] {
        assert_eq!(read(link), wish, "{link}");
    }
    for bad in ["http://a", "lxmusic://", "lxmusic://player/x", "lxmusic://songlist/open/xx/1", "lxmusic://songlist/open/kw", "lxmusic://music/play", "lxmusic://music/search", "lxmusic://music/play?data=%7B", "-play=type=x"] {
        assert!(read(bad).is_err(), "{bad}");
    }
    let one = song(&json!({ "source": "kg", "name": "a &amp; b", "singer": "c", "songmid": 7, "hash": "AB", "types": [{ "type": "320k", "size": "1M" }] })).unwrap();
    let info = one.info().unwrap();
    assert_eq!((one.name.as_str(), info["id"].as_str(), info["meta"]["hash"].as_str()), ("a & b", Some("7_AB"), Some("AB")));
    assert!(info["meta"]["_qualitys"]["320k"].is_object());
}
