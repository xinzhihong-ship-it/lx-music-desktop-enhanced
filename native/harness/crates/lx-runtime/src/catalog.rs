//! Multi-platform public catalog requests (`wy` 网易云, `tx` QQ音乐, `kg` 酷狗, `kw` 酷我, `mg` 咪咕, `qs` 汽水音乐).
//! Responses are normalized to the exact `musicInfo` shape expected by LX Music & custom `.js` sources.

use crate::{
    bus,
    library::Song,
    net,
    online::{Query, Response},
    Result,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use serde_json::{json, Value};

mod album;
mod boards;
pub mod plaza;
mod same;
mod songlists;
mod share;
pub mod words;
pub use album::album;
pub use boards::{board_songs, ALL_BOARDS};
pub(crate) use same::{plain, seconds, singers};
pub use same::{same_songs, surely_same};
pub(crate) use share::after;
pub use share::{address as share_address, open as open_shared, platform as share_platform, Shared};
pub use songlists::{find as find_songlists, find_everywhere as find_lists, open_songlist};
pub(crate) use songlists::{read as read_songlist, IncompletePlaylist, PlaylistTracks};

/// Cancellation belongs to the page, not to the worker. Only synchronous
/// catalogue reads run in this scope. Child workers inherit it explicitly.
#[derive(Clone, Default)]
pub struct Request {
    stopped: std::sync::Arc<std::sync::atomic::AtomicBool>,
    retry: Option<std::sync::Arc<dyn Fn() -> bool + Send + Sync>>,
}

thread_local! {
    static ACTIVE: std::cell::RefCell<Option<Request>> = const { std::cell::RefCell::new(None) };
}
impl Request {
    pub fn cancel(&self) {
        self.stopped.store(true, std::sync::atomic::Ordering::Release);
    }
    pub fn cancelled(&self) -> bool {
        self.stopped.load(std::sync::atomic::Ordering::Acquire)
    }
    /// A shared read may finish after its page closes. A second network
    /// attempt is a new request and must still have an interested reader.
    pub fn retry_while(mut self, wanted: impl Fn() -> bool + Send + Sync + 'static) -> Self {
        self.retry = Some(std::sync::Arc::new(wanted));
        self
    }
    pub(crate) fn may_retry() -> bool {
        ACTIVE.with_borrow(|r| r.as_ref().and_then(|r| r.retry.as_ref()).is_none_or(|f| f()))
    }
    fn current() -> Self {
        ACTIVE.with_borrow(Clone::clone).unwrap_or_default()
    }
    pub fn run<T>(&self, work: impl FnOnce() -> T) -> T {
        struct Restore(Option<Request>);
        impl Drop for Restore {
            fn drop(&mut self) {
                ACTIVE.replace(self.0.take());
            }
        }
        let _restore = Restore(ACTIVE.replace(Some(self.clone())));
        work()
    }
}

pub(crate) fn check_request() -> std::io::Result<()> {
    if ACTIVE.with_borrow(|r| r.as_ref().is_some_and(Request::cancelled)) {
        Err(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "请求已取消"))
    } else {
        Ok(())
    }
}

const LIMIT: u64 = 30;
const WY: &str = "https://music.163.com/api";


#[derive(Debug, Clone)]
pub struct OnlineSonglistItem {
    pub id: u64,
    pub source: String,
    pub name: String,
    pub author: String,
    pub play_count: u64,
    pub track_count: u64,
    pub cover: String,
    /// Seconds since 1970 when it was made and last changed, 0 if the platform does not say.
    pub created: u64,
    pub updated: u64,
}

pub(crate) fn kugou_special(id: u64) -> Result<Shared> {
    songlists::read("kg", id)
}

pub fn platform_label(source: &str) -> &'static str {
    match source {
        "wy" => "网易云",
        "tx" => "QQ音乐",
        "kg" => "酷狗",
        "kw" => "酷我",
        "mg" => "咪咕",
        "bili" => "哔哩哔哩",
        "git" => "歌曲索引",
        "qs" => "汽水音乐",
        "all" => "全网聚合",
        _ => bus::platform(source).map_or("在线", |p| p.short),
    }
}

pub fn search(text: &str, source: &str) -> Query {
    let provider = platform_label(source);
    Query {
        name: format!("{provider}  ·  {text}"),
        op: "catalog",
        params: json!({"source":source,"text":text}),
    }
}

pub fn playlist(name: &str, id: u64) -> Query {
    Query {
        name: name.to_owned(),
        op: "catalog",
        params: json!({"id":id, "board_source":"wy"}),
    }
}

pub fn board(source: &str, name: &str, id: u64) -> Query {
    Query {
        name: name.to_owned(),
        op: "catalog",
        params: json!({"id":id, "board_source":source}),
    }
}

/// One page of a search. `total` counts the matches on every page.
#[derive(Default)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u64,
    /// Why there is less than usual.
    pub note: &'static str,
}
pub const PAGE_SIZE: u64 = LIMIT;

/// Songs on one platform. No match is an empty page.
pub fn find(source: &str, text: &str, page: u64) -> Result<Page<Song>> {
    let page = page.clamp(1, 1000);
    bus::or("search", || json!({ "source": source, "text": text, "page": page }), |v| bus::page_in(&v, source, page), || find_here(source, text, page))
}
fn find_here(source: &str, text: &str, page: u64) -> Result<Page<Song>> {
    let query = net::encode(text);
    let songs = |rows: &Value, parse: fn(&Value) -> Option<Song>, total: &Value| Page {
        items: rows.as_array().into_iter().flatten().filter_map(parse).collect(),
        total: number(total).unwrap_or_default(),
        note: "",
    };
    Ok(match source {
        "tx" => {
            let v = tx_answer(text, page)?;
            if let Some(code) = number(&v["req"]["code"]).filter(|c| *c != 0) {
                // The search box suggestions work while the search itself is refused.
                let items = if code == 2001 && page == 1 { tx_suggestions(text).unwrap_or_default() } else { Vec::new() };
                if items.is_empty() {
                    return Err(format!("QQ音乐搜索请求失败（{code}）").into());
                }
                return Ok(Page { total: items.len() as u64, items, note: "QQ 音乐暂时限制了搜索，只显示联想结果，请稍后再试" });
            }
            let data = &v["req"]["data"];
            let rows = Some(&data["body"]["item_song"]).filter(|r| r.is_array()).unwrap_or(&data["body"]["song"]["list"]);
            songs(rows, tx_song, &data["meta"]["estimate_sum"])
        }
        "kg" => {
            let v = kg_answer(&query, page)?;
            songs(&v["data"]["info"], kg_song, &v["data"]["total"])
        }
        "mg" => {
            let v = migu_search_json(text, &query, page, false)?;
            Page { items: parse_migu_songs(&v), total: number(&v["songResultData"]["totalCount"]).unwrap_or_default(), note: "" }
        }
        "bili" => crate::bili::find(text, page)?,
        "git" => crate::song_index::find(text, page)?,
        "qs" => crate::soda::find(text, page)?,
        "kw" => {
            let v = json_url(&kw_search_url(&query, page))?;
            songs(&v["abslist"], kw, &v["TOTAL"])
        }
        "wy" => {
            let v = json_url(&wy_search_url(&query, page))?;
            songs(&v["result"]["songs"], wy, &v["result"]["songCount"])
        }
        _ => return Err("不支持该音乐平台".into()),
    })
}
fn kw_search_url(query: &str, page: u64) -> String {
    format!("https://search.kuwo.cn/r.s?client=kt&all={query}&pn={}&rn={LIMIT}&ver=kwplayer_ar_9.2.2.1&vipver=1&show_copyright_off=1&newver=1&ft=music&cluster=0&strategy=2012&encoding=utf8&rformat=json&vermerge=1&mobi=1&issubtitle=1", page - 1)
}
fn wy_search_url(query: &str, page: u64) -> String {
    format!("{WY}/cloudsearch/pc?s={query}&type=1&limit={LIMIT}&offset={}", (page - 1) * LIMIT)
}

/// How much two texts have in common, 0 to 1.
fn similarity(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.is_empty() || b.is_empty() {
        return 0.;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = i;
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = (row[j + 1] + 1).min(row[j] + 1).min(corner + usize::from(x != y));
            corner = std::mem::replace(&mut row[j + 1], cost);
        }
    }
    1. - row[b.len()] as f64 / a.len().max(b.len()) as f64
}
/// Results of several platforms in one order: what looks most like the search comes first.
pub(crate) fn sort_by_match<T>(items: &mut [T], text: &str, name: impl Fn(&T) -> String) {
    items.sort_by_cached_key(|i| std::cmp::Reverse((similarity(text, &name(i)) * 1e6) as u64));
}

/// One page of every platform at the same time. A platform that fails is left out while another answers.
pub(crate) fn everywhere<T: Send>(sources: &[String], ask: impl Fn(&str) -> Result<Page<T>> + Sync) -> Result<Vec<Page<T>>> {
    let answers: Vec<std::result::Result<Page<T>, String>> = std::thread::scope(|scope| {
        let asked: Vec<_> = sources.iter().map(|s| {
            let request = Request::current();
            let ask = &ask;
            scope.spawn(move || request.run(|| {
                check_request().map_err(|e| e.to_string())?;
                ask(s).map_err(|e| e.to_string())
            }))
        }).collect();
        asked.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut failed = None;
    let mut pages = Vec::new();
    for answer in answers {
        match answer {
            Ok(page) => pages.push(page),
            Err(e) => failed = failed.or(Some(e)),
        }
    }
    match failed {
        Some(e) if pages.iter().all(|p| p.items.is_empty()) => Err(e.into()),
        _ => Ok(pages),
    }
}
/// One page of songs of these platforms, whether another one follows, and what is missing.
pub fn find_songs(sources: &[String], text: &str, page: u64) -> Result<(Vec<Song>, bool, &'static str)> {
    let pages = everywhere(sources, |s| find(s, text, page))?;
    let more = pages.iter().any(|p| !p.items.is_empty() && p.total > page * LIMIT);
    let note = pages.iter().map(|p| p.note).find(|n| !n.is_empty()).unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    let mut songs: Vec<Song> = pages.into_iter().flat_map(|p| p.items).filter(|s| seen.insert(s.key())).collect();
    if sources.len() > 1 {
        sort_by_match(&mut songs, text, |s| format!("{} {}", s.name, s.artist));
    }
    Ok((songs, more, note))
}

/// Parse an external playlist URL or numeric ID (e.g. `https://music.163.com/#/playlist?id=19723756` or `19723756`).
pub fn parse_external_playlist_id(input: &str) -> Option<u64> {
    let trimmed = input.trim();
    if let Ok(n) = trimmed.parse::<u64>() {
        return Some(n);
    }
    if let Some(pos) = trimmed.find("id=") {
        let rest = &trimmed[pos + 3..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u64>() {
            return Some(n);
        }
    }
    if let Some(pos) = trimmed.find("/playlist/") {
        let rest = &trimmed[pos + 10..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<u64>() {
            return Some(n);
        }
    }
    None
}

pub(crate) fn json_url(url: &str) -> Result<Value> {
    json_url_with(url, "")
}
pub(crate) fn json_url_with(url: &str, headers: &str) -> Result<Value> {
    let raw = net::catalog_fetch(url, "GET", headers, &[], 10 * 1024 * 1024)?;
    let v = serde_json::from_slice::<Value>(&raw).map_err(|_| "平台返回的资料格式无法读取")?;
    if let Some(code) = v["code"].as_i64().filter(|n| *n != 200 && *n != 0) {
        return Err(format!("平台暂未开放该请求（{code}）").into());
    }
    Ok(v)
}

pub(crate) fn string(s: &Value) -> String {
    s.as_str()
        .unwrap_or("")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&#32;", " ")
        .replace("&nbsp;", " ")
}

pub(crate) fn number(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

pub(crate) fn clock(t: u64) -> String {
    format!("{:02}:{:02}", t / 60, t % 60)
}

pub(crate) fn fmt_bytes_mb(bytes: u64) -> String {
    format!("{:.2}M", bytes as f64 / 1048576.0)
}

/// Songs saved by earlier versions had ids that other LX programs do not know. True when changed.
pub(crate) fn repair(v: &mut Value) -> bool {
    let id = v["id"].as_str().unwrap_or_default().to_owned();
    match v["source"].as_str() {
        Some("kg") if id.starts_with("kg_") => v["id"] = id[3..].into(),
        Some("mg") => {
            let song = string(&v["meta"]["songId"]);
            if song.is_empty() || id == format!("mg_{song}") {
                return false;
            }
            v["id"] = format!("mg_{song}").into();
        }
        Some("tx") if v["meta"]["songId"].is_number() && id.starts_with("tx_") => {
            v["meta"]["id"] = v["meta"]["songId"].take();
            v["meta"]["songId"] = id[3..].into();
        }
        _ => return false,
    }
    true
}

pub fn related(song: &Song, artist: bool) -> Option<Query> {
    let v = song.info().ok()?;
    if v["source"] != "wy" {
        return None;
    }
    let meta = &v["meta"];
    let (name, params) = if artist {
        (
            format!("歌手热门 · {}", meta["artistName"].as_str()?),
            json!({"artist":number(&meta["artistId"])?}),
        )
    } else {
        (
            format!("相似歌曲 · {}", song.name),
            json!({"similar":number(&meta["songId"])?}),
        )
    };
    Some(Query {
        name,
        op: "catalog",
        params,
    })
}

pub(crate) fn wy(v: &Value) -> Option<Song> {
    let id = number(&v["id"])?;
    let a = v.get("al").unwrap_or(&v["album"]);
    let lead = &v.get("ar").unwrap_or(&v["artists"])[0];
    let artists = v
        .get("ar")
        .unwrap_or(&v["artists"])
        .as_array()?
        .iter()
        .filter_map(|a| a["name"].as_str())
        .collect::<Vec<_>>()
        .join("、");
    let mut types = vec![];
    let mut quality = json!({});
    for (short, long, key) in [
        ("l", "lMusic", "128k"),
        ("h", "hMusic", "320k"),
        ("sq", "sqMusic", "flac"),
        ("hr", "hrMusic", "hires"),
    ] {
        if let Some(bytes) = number(&v.get(short).unwrap_or(&v[long])["size"]).filter(|&b| b > 0) {
            let size = fmt_bytes_mb(bytes);
            types.push(json!({"type":key,"size":size}));
            quality[key] = json!({"size":size});
        }
    }
    let t = number(&v["dt"])
        .or_else(|| number(&v["duration"]))
        .unwrap_or_default();
    let id_str = id.to_string();
    Song::from_info(
        json!({"id":format!("wy_{id}"),"source":"wy","name":v["name"].as_str()?,"singer":artists,
        "interval":clock(t/1000),"meta":{"songId":id,"songmid":id_str,"albumName":a["name"],"albumId":a["id"],
        "artistName":lead["name"],"artistId":lead["id"],"picUrl":net::secure(&string(&a["picUrl"])),"qualitys":types,"_qualitys":quality}}),
    )
    .ok()
}

fn kw(v: &Value) -> Option<Song> {
    let raw_rid = v["MUSICRID"]
        .as_str()
        .and_then(|s| s.strip_prefix("MUSIC_"))
        .and_then(|s| s.parse().ok());
    let id = raw_rid.or_else(|| number(&v["id"]))?.to_string();
    let mut types = vec![];
    let mut quality = json!({});
    let minfo = v["N_MINFO"]
        .as_str()
        .or_else(|| v["n_minfo"].as_str())
        .unwrap_or("");
    for item in minfo.split(';').rev() {
        let field = |name: &str| item.split(',').find_map(|k| k.strip_prefix(name));
        let key = match field("bitrate:") {
            Some("128") => "128k",
            Some("320") => "320k",
            Some("2000") => "flac",
            Some("4000") => "hires",
            _ => continue,
        };
        let size = field("size:").unwrap_or("").to_uppercase();
        types.push(json!({"type":key,"size":size}));
        quality[key] = json!({"size":size});
    }
    let name = {
        let s = string(&v["SONGNAME"]);
        if s.is_empty() { string(&v["name"]) } else { s }
    };
    if name.is_empty() {
        return None;
    }
    let artist_raw = {
        let s = string(&v["ARTIST"]);
        if s.is_empty() { string(&v["artist"]) } else { s }
    };
    let album_raw = {
        let s = string(&v["ALBUM"]);
        if s.is_empty() { string(&v["album"]) } else { s }
    };
    let dur = number(&v["DURATION"])
        .or_else(|| number(&v["duration"]))
        .unwrap_or_default();
    let pic = match (v["pic"].as_str().filter(|p| p.starts_with("http")), v["web_albumpic_short"].as_str().and_then(|p| p.split_once('/'))) {
        (Some(pic), _) => net::secure(pic),
        // `120/s4s41/7/4011550271.jpg`: the first part is the size.
        (_, Some((_, path))) if !path.is_empty() => format!("https://img1.kuwo.cn/star/albumcover/500/{path}"),
        _ => String::new(),
    };
    Song::from_info(json!({"id":format!("kw_{id}"),"source":"kw","name":name,
        "singer":artist_raw.replace('&',"、"),"interval":clock(dur),
        "meta":{"songId":id,"songmid":id,"albumName":album_raw,"albumId":v.get("ALBUMID").or(v.get("albumId")),"picUrl":pic,"qualitys":types,"_qualitys":quality}})).ok()
}

pub(crate) fn tx_song(item: &Value) -> Option<Song> {
    let mid = item["mid"].as_str().filter(|s| !s.is_empty())?;
    let song_id = number(&item["id"]).unwrap_or(0);
    let title = item["title"]
        .as_str()
        .or_else(|| item["name"].as_str())
        .filter(|s| !s.is_empty())?;
    let singers = item["singer"]
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s["name"].as_str())
                .collect::<Vec<_>>()
                .join("、")
        })
        .unwrap_or_default();
    let album_name = item["album"]["name"].as_str().unwrap_or("");
    let album_mid = item["album"]["mid"].as_str().unwrap_or("");
    let media_mid = item["file"]["media_mid"].as_str().unwrap_or(mid);
    let dur = number(&item["interval"]).unwrap_or(0);

    let mut types = vec![];
    let mut quality = json!({});
    let file = &item["file"];
    for (fld, key) in [
        ("size_128mp3", "128k"),
        ("size_320mp3", "320k"),
        ("size_flac", "flac"),
        ("size_hires", "hires"),
    ] {
        if let Some(b) = number(&file[fld]).filter(|&n| n > 0) {
            let sz = fmt_bytes_mb(b);
            types.push(json!({"type": key, "size": sz}));
            quality[key] = json!({"size": sz});
        }
    }
    for (place, key) in [(1, "atmos"), (2, "atmos_plus"), (0, "master")] {
        if let Some(b) = number(&file["size_new"][place]).filter(|&n| n > 0) {
            let sz = fmt_bytes_mb(b);
            types.push(json!({"type": key, "size": sz}));
            quality[key] = json!({"size": sz});
        }
    }
    let pic = if !album_mid.is_empty() && album_mid != "空" {
        format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{album_mid}.jpg")
    } else if let Some(singer) = item["singer"][0]["mid"].as_str().filter(|s| !s.is_empty()) {
        format!("https://y.gtimg.cn/music/photo_new/T001R500x500M000{singer}.jpg")
    } else {
        String::new()
    };

    Song::from_info(json!({
        "id": format!("tx_{mid}"),
        "source": "tx",
        "name": title,
        "singer": singers,
        "interval": clock(dur),
        "meta": {
            "songId": mid,
            "songmid": mid,
            "id": song_id,
            "strMediaMid": media_mid,
            "albumName": album_name,
            "albumId": album_mid,
            "albumMid": album_mid,
            "picUrl": pic,
            "qualitys": types,
            "_qualitys": quality
        }
    }))
    .ok()
}

pub(crate) fn kg_song(item: &Value) -> Option<Song> {
    let hash = item["hash"]
        .as_str()
        .or_else(|| item["FileHash"].as_str())
        .filter(|s| !s.is_empty())?;
    let audio_id = number(&item["audio_id"])
        .or_else(|| number(&item["Audioid"]))
        .unwrap_or(0);
    let (name, singer) = if let Some(sn) = item["songname"].as_str().filter(|s| !s.is_empty()) {
        // Searches name the singers in one text, charts in a list. The file name has them in both.
        let mut singer = string(&item["singername"]).replace('&', "、");
        if singer.is_empty() {
            let all = item["authors"].as_array().map(Vec::as_slice).unwrap_or_default();
            singer = all.iter().map(|a| string(&a["author_name"])).filter(|n| !n.is_empty()).collect::<Vec<_>>().join("、");
        }
        if singer.is_empty() {
            let file = item["filename"].as_str().and_then(|f| f.split_once(" - "));
            singer = file.map(|(who, _)| string(&json!(who)).trim().to_string()).unwrap_or_default();
        }
        (string(&json!(sn)), singer)
    } else if let Some(fnm) = item["filename"].as_str() {
        if let Some((ar, nm)) = fnm.split_once(" - ") {
            (nm.trim().to_string(), ar.trim().to_string())
        } else {
            (fnm.trim().to_string(), String::new())
        }
    } else {
        return None;
    };

    let album_name = item["album_name"]
        .as_str()
        .or_else(|| item["remark"].as_str())
        .unwrap_or("");
    let album_id = item["album_id"].as_str().unwrap_or("");
    let dur = number(&item["duration"]).unwrap_or(0);

    let mut types = vec![];
    let mut quality = json!({});
    for (sz_fld, h_fld, key) in [
        ("filesize", "hash", "128k"),
        ("320filesize", "320hash", "320k"),
        ("sqfilesize", "sqhash", "flac"),
        ("filesize_high", "hash_high", "hires"),
    ] {
        if let Some(b) = number(&item[sz_fld]).filter(|&n| n > 0) {
            let h_val = item[h_fld].as_str().unwrap_or(hash);
            if !h_val.is_empty() {
                let sz = fmt_bytes_mb(b);
                types.push(json!({"type": key, "size": sz, "hash": h_val}));
                quality[key] = json!({"size": sz, "hash": h_val});
            }
        }
    }

    let id_part = if audio_id > 0 {
        format!("{}_{}", audio_id, hash)
    } else {
        hash.to_string()
    };

    Song::from_info(json!({
        "id": id_part,
        "source": "kg",
        "name": name,
        "singer": singer,
        "interval": clock(dur),
        "meta": {
            "songId": audio_id,
            "songmid": audio_id.to_string(),
            "hash": hash,
            "albumName": album_name,
            "albumId": album_id,
            "picUrl": net::secure(&string(&item["trans_param"]["union_cover"]).replace("{size}", "480")),
            "qualitys": types,
            "_qualitys": quality
        }
    }))
    .ok()
}

fn mg_song(data: &Value) -> Option<Song> {
    let copyright_id = data["copyrightId"].as_str().filter(|s| !s.is_empty())?;
    let song_id = data["songId"].as_str().unwrap_or(copyright_id);
    let name = data["songName"].as_str().or_else(|| data["name"].as_str()).filter(|s| !s.is_empty())?;
    let singers = data["singerList"]
        .as_array()
        .or_else(|| data["singers"].as_array())
        .or_else(|| data["artists"].as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s["name"].as_str())
                .collect::<Vec<_>>()
                .join("、")
        })
        .unwrap_or_default();
    let album_name = data["album"].as_str().unwrap_or("");
    let album_id = data["albumId"].as_str().unwrap_or("");
    // Charts write the length as text and keep pictures and qualities under other names.
    let written = data["length"].as_str().and_then(|t| t.get(t.len().checked_sub(5)?..)).filter(|t| t.as_bytes()[2] == b':');
    let length = written.map_or_else(|| clock(number(&data["duration"]).unwrap_or(0)), str::to_owned);

    let pic = ["img3", "img2", "img1"].iter().map(|k| string(&data[*k])).find(|s| !s.is_empty());
    let pic = pic.unwrap_or_else(|| string(&data["albumImgs"][0]["img"]));
    let pic = if pic.starts_with('/') { format!("https://d.musicapp.migu.cn{pic}") } else { net::secure(&pic) };

    let mut types = vec![];
    let mut quality = json!({});
    if let Some(arr) = data["audioFormats"].as_array().or_else(|| data["newRateFormats"].as_array()) {
        for fmt in arr {
            let key = match fmt["formatType"].as_str() {
                Some("PQ") => "128k",
                Some("HQ") => "320k",
                Some("SQ") => "flac",
                Some("ZQ24") | Some("ZQ") => "hires",
                _ => continue,
            };
            let b = ["asize", "isize", "size", "androidSize"].iter().find_map(|k| number(&fmt[*k])).unwrap_or(0);
            let sz = if b > 0 { fmt_bytes_mb(b) } else { String::new() };
            types.push(json!({"type": key, "size": sz}));
            quality[key] = json!({"size": sz});
        }
    }

    Song::from_info(json!({
        "id": format!("mg_{song_id}"),
        "source": "mg",
        "name": name,
        "singer": singers,
        "interval": length,
        "meta": {
            "songId": song_id,
            "songmid": song_id,
            "copyrightId": copyright_id,
            "albumName": album_name,
            "albumId": album_id,
            "picUrl": pic,
            "lrcUrl": data["lrcUrl"],
            "mrcUrl": data.get("mrcUrl").or(data.get("mrcurl")),
            "trcUrl": data["trcUrl"],
            "qualitys": types,
            "_qualitys": quality
        }
    }))
    .ok()
}

pub(crate) fn run(q: Query) -> Result<Response> {
    let p = &q.params;
    if let Some(src) = p["songlist_source"].as_str() {
        let songs = open_songlist(src, number(&p["id"]).ok_or("缺少歌单 ID")?)?;
        return Ok(Response::Songs(q.name, songs, None));
    }
    // 1. Multi-platform Board / Playlist by ID
    if let Some(id) = p["id"].as_u64() {
        let songs = board_songs(p["board_source"].as_str().unwrap_or("wy"), id)?;
        return Ok(Response::Songs(q.name, songs, None));
    }

    // 2. Multi-platform Online Search
    if let Some(text) = p["text"].as_str() {
        let songs = find(p["source"].as_str().unwrap_or("wy"), text, 1)?.items;
        if songs.is_empty() {
            return Err("没有匹配的歌曲".into());
        }
        return Ok(Response::Songs(q.name, songs, None));
    }
    let url = if let Some(id) = p["artist"].as_u64() {
        format!("{WY}/artist/{id}")
    } else {
        format!("{WY}/discovery/simiSong?songid={}&limit=20", number(&p["similar"]).ok_or("缺少歌曲 ID")?)
    };
    parse(q, json_url(&url)?)
}

fn tx_answer(raw_text: &str, page: u64) -> Result<Value> {
    // The public directory can intermittently return 2001 for a valid query.
    // Retry on the catalog worker only. Other failures remain visible immediately.
    let mut v=fetch_tx_page(raw_text,page)?;
    for delay in [300,900] {
        if number(&v["req"]["code"])!=Some(2001) {break;}
        std::thread::sleep(std::time::Duration::from_millis(delay));
        v=fetch_tx_page(raw_text,page)?;
    }
    Ok(v)
}

fn tx_suggestions(text:&str)->Result<Vec<Song>>{
    let url=format!("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?is_xml=0&format=json&key={}&loginUin=0&hostUin=0&inCharset=utf8&outCharset=utf-8&notice=0&platform=yqq&needNewCode=0",net::encode(text));
    let raw=net::catalog_fetch(&url,"GET","Referer: https://y.qq.com/portal/player.html\r\n",&[],1024*1024)?;
    let response:Value=serde_json::from_slice(&raw)?;
    let rows=response["data"]["song"]["itemlist"].as_array().ok_or("未返回 QQ 音乐搜索建议")?;
    Ok(rows.iter().filter_map(|item|tx_song(&json!({
        "mid":item["mid"], "id":item["id"], "name":item["name"],
        "singer":[{"name":item["singer"]}]
    }))).collect())
}

fn fetch_tx_page(raw_text:&str,page:u64)->Result<Value>{
    let search_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros().to_string())
        .unwrap_or_else(|_| "123456789012345".into());
    let payload = json!({
        "comm": {
            "ct": "11",
            "cv": "14090508",
            "v": "14090508",
            "tmeAppID": "qqmusic",
            "phonetype": "EBG-AN10",
            "deviceScore": "553.47",
            "devicelevel": "50",
            "newdevicelevel": "20",
            "rom": "HuaWei/EMOTION/EmotionUI_14.2.0",
            "os_ver": "12",
            "OpenUDID": "0",
            "OpenUDID2": "0",
            "QIMEI36": "0",
            "udid": "0",
            "chid": "0",
            "aid": "0",
            "oaid": "0",
            "taid": "0",
            "tid": "0",
            "wid": "0",
            "uid": "0",
            "sid": "0",
            "modeSwitch": "6",
            "teenMode": "0",
            "ui_mode": "2",
            "nettype": "1020",
            "v4ip": ""
        },
        "req": {
            "module": "music.search.SearchCgiService",
            "method": "DoSearchForQQMusicMobile",
            "param": {
                "search_type": 0,
                "searchid": search_id,
                "query": raw_text,
                "page_num": page,
                "num_per_page": LIMIT,
                "highlight": 0,
                "nqc_flag": 0,
                "multi_zhida": 0,
                "cat": 2,
                "grp": 1,
                "sin": 0,
                "sem": 0
            }
        }
    });
    let body_str = serde_json::to_string(&payload)?;
    let sign = zzc_sign(&body_str);
    let url = format!("https://u.y.qq.com/cgi-bin/musics.fcg?sign={sign}");
    let headers = "User-Agent: QQMusic 14090508(android 12)\r\nContent-Type: application/json; charset=utf-8\r\n";
    let raw = net::catalog_fetch(&url, "POST", headers, body_str.as_bytes(), 10 * 1024 * 1024)?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| "QQ音乐返回格式无法解析")?;
    Ok(v)
}

fn kg_answer(encoded_text: &str, page: u64) -> Result<Value> {
    let url = format!(
        "https://mobiles.kugou.com/api/v3/search/song?format=json&keyword={encoded_text}&page={page}&pagesize={LIMIT}&showtype=1"
    );
    let raw = net::catalog_fetch(&url, "GET", "", &[], 10 * 1024 * 1024)?;
    Ok(serde_json::from_slice(&raw).map_err(|_| "酷狗音乐返回格式无法解析")?)
}

/// Migu's JSON often includes the same metadata on every track.
fn migu_json(url: &str) -> Result<Value> {
    let raw = net::catalog_get_compressed(url, "Referer: https://m.music.migu.cn/\r\n", 10 * 1024 * 1024)?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| "咪咕音乐返回格式无法解析")?;
    if v["code"] != "000000" {
        return Err("咪咕暂未返回歌单".into());
    }
    Ok(v)
}

/// Older lists carry only the copyright number of a Migu song.
pub(crate) fn migu_song_id(copyright: &str) -> Result<String> {
    let url = "https://c.musicapp.migu.cn/MIGUM2.0/v1.0/content/resourceinfo.do?resourceType=2";
    let form = format!("resourceId={}", net::encode(copyright));
    let raw = net::catalog_fetch(url, "POST", "Content-Type: application/x-www-form-urlencoded\r\n", form.as_bytes(), 1024 * 1024)?;
    let v: Value = serde_json::from_slice(&raw)?;
    let id = string(&v["resource"][0]["songId"]);
    if id.is_empty() { Err("找不到这首咪咕歌曲".into()) } else { Ok(id) }
}
fn migu_search_json(raw_text: &str, encoded_text: &str, page: u64, lists: bool) -> Result<Value> {
    let time_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis().to_string())
        .unwrap_or_else(|_| "1700000000000".into());
    let device_id = "963B7AA0D21511ED807EE5846EC87D20";
    let sign_input = format!(
        "{raw_text}6cdc72a439cef99a3418d2a78aa28c73yyapp2d16148780a1dcc7408e06336b98cfd50{device_id}{time_ms}"
    );
    let sign = md5_hex(sign_input.as_bytes());
    let fields = net::encode(&json!({
        "song": u8::from(!lists), "album": 0, "singer": 0, "tagSong": u8::from(!lists),
        "mvSong": 0, "bestShow": u8::from(!lists), "songlist": u8::from(lists), "lyricSong": 0
    }).to_string());
    let correct = u8::from(lists);
    let url = format!("https://jadeite.migu.cn/music_search/v3/search/searchAll?isCorrect={correct}&isCopyright=1&searchSwitch={fields}&pageSize={LIMIT}&text={encoded_text}&pageNo={page}&sort=0&sid=USS");
    let headers = format!(
        "uiVersion: A_music_3.6.1\r\ndeviceId: {device_id}\r\ntimestamp: {time_ms}\r\nsign: {sign}\r\nchannel: 0146921\r\nUser-Agent: Mozilla/5.0 (Linux; Android 11) Mobile Safari/534.30\r\n"
    );
    let raw = net::catalog_get_compressed(&url, &headers, 10 * 1024 * 1024)?;
    let v: Value = serde_json::from_slice(&raw).map_err(|_| "咪咕音乐返回格式无法解析")?;
    Ok(v)
}

fn parse_migu_songs(v: &Value) -> Vec<Song> {
    let mut seen = std::collections::HashSet::new();
    let rows = v["songResultData"]["resultList"].as_array().into_iter().flatten();
    // Versions of one song stand together in a list of their own.
    let each = rows.flat_map(|group| group.as_array().map_or(std::slice::from_ref(group), Vec::as_slice));
    each.filter_map(mg_song).filter(|s| seen.insert(s.key())).collect()
}

fn parse(q: Query, v: Value) -> Result<Response> {
    let rows = match &q.params {
        p if p["artist"].is_u64() => &v["hotSongs"],
        p if p["similar"].is_u64() => &v["songs"],
        _ => &v["result"]["tracks"],
    };
    let songs: Vec<Song> = rows.as_array().ok_or("平台没有返回歌曲列表")?.iter().filter_map(wy).collect();
    if songs.is_empty() {
        return Err("没有匹配的公开歌曲".into());
    }
    Ok(Response::Songs(q.name, songs, None))
}

// === Pure-Rust Tencent zzcSign (SHA-1) & Migu Signature (MD5) — Zero extra crate bloat! ===

pub(crate) fn zzc_sign(text: &str) -> String {
    const P1: [usize; 8] = [23, 14, 6, 36, 16, 40, 7, 19];
    const P2: [usize; 8] = [16, 1, 32, 12, 19, 27, 8, 5];
    const SC: [u8; 20] = [
        89, 39, 179, 150, 218, 82, 58, 252, 177, 52, 186, 123, 120, 64, 242, 133, 143, 161, 121, 179,
    ];
    let digest = sha1_bytes(text.as_bytes());
    let hex_chars: Vec<char> = digest
        .iter()
        .flat_map(|b| format!("{b:02x}").chars().collect::<Vec<_>>())
        .collect();
    let pick = |idxs: &[usize]| -> String {
        idxs.iter()
            .filter_map(|&i| hex_chars.get(i).copied())
            .collect()
    };
    let part1 = pick(&P1);
    let part2 = pick(&P2);
    let mut part3 = [0u8; 20];
    for i in 0..20 {
        part3[i] = SC[i] ^ digest[i];
    }
    let b64: String = BASE64
        .encode(part3)
        .chars()
        .filter(|c| !matches!(c, '/' | '\\' | '+' | '='))
        .collect();
    format!("zzc{part1}{b64}{part2}").to_ascii_lowercase()
}

pub(crate) fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64) * 8;
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

pub(crate) fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];
    let mut a0: u32 = 0x67452301;
    let mut b0: u32 = 0xefcdab89;
    let mut c0: u32 = 0x98badcfe;
    let mut d0: u32 = 0x10325476;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            m[i] = u32::from_le_bytes([word[0], word[1], word[2], word[3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let tmp = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(K[i])
                    .wrapping_add(m[g])
                    .rotate_left(S[i]),
            );
            a = tmp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut raw = [0u8; 16];
    raw[0..4].copy_from_slice(&a0.to_le_bytes());
    raw[4..8].copy_from_slice(&b0.to_le_bytes());
    raw[8..12].copy_from_slice(&c0.to_le_bytes());
    raw[12..16].copy_from_slice(&d0.to_le_bytes());
    raw.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_both_catalogs() -> Result<()> {
        let s = kw(&json!({"MUSICRID":"MUSIC_17","SONGNAME":"海","ARTIST":"甲&amp;乙","DURATION":"201","N_MINFO":"level:h,bitrate:320,format:mp3,size:3.5m"})).unwrap();
        assert_eq!((s.key().as_str(), s.length.as_str(), s.artist.as_str()), ("id:kw_17", "03:21", "甲、乙"));
        assert_eq!(s.info()?["meta"]["_qualitys"]["320k"]["size"], "3.5M");
        let Response::Songs(_, s, None) = parse(
            playlist("榜单", 123),
            json!({"result":{"tracks":[{"name":"风","id":42,"artists":[{"name":"甲"}],"album":{"name":"湖"},"duration":180000}]}}),
        )?
        else {
            panic!()
        };
        assert_eq!(s[0].key(), "id:wy_42");
        assert_eq!(s[0].album, "湖");
        Ok(())
    }

    #[test]
    fn tx_kg_mg_parsers_and_signatures() {
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        let zzc = zzc_sign(r#"{"test":1}"#);
        assert!(zzc.starts_with("zzc") && zzc.len() > 20);
        assert_eq!(
            parse_external_playlist_id("https://music.163.com/#/playlist?id=19723756&userid=1"),
            Some(19723756)
        );
        let tx = tx_song(&json!({
            "id": 102, "mid": "0039MnYb0qxYhV", "title": "晴天",
            "singer": [{"name": "周杰伦"}], "album": {"name": "叶惠美", "mid": "000MkMni19ClKG"},
            "interval": 269, "file": {"media_mid": "0039MnYb0qxYhV", "size_320mp3": 10760000}
        })).unwrap();
        assert_eq!(tx.key(), "id:tx_0039MnYb0qxYhV");
        let kg = kg_song(&json!({
            "hash": "ABCDEF123", "audio_id": 99, "songname": "发如雪", "singername": "周杰伦",
            "album_name": "十一月的萧邦", "duration": 299, "filesize": 4800000
        })).unwrap();
        assert_eq!(kg.artist, "周杰伦");
        // As the charts answer.
        let chart = |authors: Value| kg_song(&json!({
            "hash": "ABC", "audio_id": 1, "songname": "葡萄成熟时", "filename": "陈奕迅 - 葡萄成熟时", "remark": "U-87", "authors": authors,
            "duration": 277, "filesize": 4433911, "filesize_high": 33258942, "hash_high": "E12"
        })).unwrap();
        assert_eq!(chart(json!([{"author_name": "陈奕迅"}, {"author_name": "王菲"}])).artist, "陈奕迅、王菲");
        assert_eq!(chart(json!([])).artist, "陈奕迅");
        assert_eq!(chart(json!([])).info().unwrap()["meta"]["_qualitys"]["hires"]["hash"], "E12");
    }

    #[test]
    #[ignore = "contacts public catalogs"]
    fn public_catalogs() -> Result<()> {
        for q in [
            search("钢琴", "wy"),
            search("钢琴", "tx"),
            search("钢琴", "kg"),
            search("钢琴", "kw"),
            search("钢琴", "mg"),
            playlist("飙升榜", 19723756),
        ] {
            let name = q.name.clone();
            let count = match q.run()? {
                Response::Songs(_, s, _) => s.len(),
                Response::Choices(c) => c.len(),
            };
            eprintln!("{name}: {count}");
            assert!(count > 0);
        }
        Ok(())
    }
}
