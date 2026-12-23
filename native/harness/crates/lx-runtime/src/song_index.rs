//! Songs of the user's own, listed in a JSON file on a server: a file of GitCode as in the original
//! player, or any other address. Paths in the list start where the list is.
use crate::{catalog, library::Song, net, Result};
use serde_json::{json, Value};
use std::{
    fmt::Write,
    io::Read,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const LIMIT: u64 = 64 * 1024 * 1024;
const FRESH: Duration = Duration::from_secs(3600);

struct Item {
    path: Box<str>,
    title: Box<str>,
    artist: Box<str>,
    album: Box<str>,
    seconds: u64,
    size: u64,
    quality: &'static str,
    picture: Box<str>,
    url: Box<str>,
    lyrics: Box<str>,
}
#[derive(Default)]
struct State {
    url: String,
    token: String,
    list: Option<(Instant, Arc<Vec<Item>>)>,
}
static STATE: Mutex<Option<State>> = Mutex::new(None);
/// One download at a time; the others wait for what it brings.
static LOADING: Mutex<()> = Mutex::new(());

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}
/// The address as it is kept, or why it cannot be. Empty for none.
pub fn check(url: &str, token: &str) -> Result<String> {
    let url = url.trim();
    if url.is_empty() {
        return Ok(String::new());
    }
    let (.., path, secure) = net::address_with_http(url, true)?;
    let names = path.split_once('?').map_or("", |p| p.1).split('&').filter_map(|p| p.split('=').next());
    if names.into_iter().any(|n| ["access_token", "private_token", "token"].contains(&n.to_ascii_lowercase().as_str())) {
        return Err("地址里不要带令牌，请填在令牌一栏".into());
    }
    if !token.trim().is_empty() && !secure {
        return Err("有令牌时地址要以 https:// 开头".into());
    }
    Ok(url.into())
}
pub fn configure(url: &str, token: &str) {
    with(|s| {
        if s.url != url || s.token != token {
            *s = State { url: url.into(), token: token.into(), list: None };
        }
    });
}
pub fn token() -> String {
    with(|s| s.token.clone())
}
/// Whether there is a list to look in.
pub fn ready() -> bool {
    with(|s| !s.url.is_empty())
}
fn host(url: &str) -> Option<String> {
    net::address_with_http(url, true).ok().map(|a| format!("{}:{}", a.0.to_ascii_lowercase(), a.1))
}
/// Whether two addresses are on the same server. A token is only for the one it was given for.
pub fn same_server(a: &str, b: &str) -> bool {
    host(a).is_some_and(|a| host(b) == Some(a))
}
/// A picture there may be fetched.
pub(crate) fn owns(url: &str) -> bool {
    same_server(&with(|s| s.url.clone()), url)
}

/// With the token, if it is for this server.
fn signed(url: &str) -> String {
    let (index, token) = with(|s| (s.url.clone(), s.token.clone()));
    if token.is_empty() || !url.starts_with("https://") || !same_server(&index, url) || url.contains("access_token=") {
        return url.into();
    }
    format!("{url}{}access_token={}", if url.contains('?') { '&' } else { '?' }, net::encode(&token))
}
pub(crate) fn fetch(url: &str, limit: u64) -> Result<Vec<u8>> {
    let response = net::get_media(&signed(url), None, true)?;
    if response.len().is_some_and(|n| n > limit) {
        return Err("文件过大".into());
    }
    let mut out = Vec::new();
    response.take(limit + 1).read_to_end(&mut out)?;
    if out.len() as u64 > limit {
        return Err("文件过大".into());
    }
    Ok(out)
}

fn text(v: &Value) -> Box<str> {
    match v {
        Value::String(s) => s.trim().into(),
        Value::Number(n) => n.to_string().into(),
        _ => "".into(),
    }
}
fn first(v: &Value, names: &[&str]) -> Box<str> {
    names.iter().map(|n| text(&v[*n])).find(|t| !t.is_empty()).unwrap_or_default()
}
fn quality(v: &Value, path: &str) -> &'static str {
    match text(&v["quality"]).to_ascii_lowercase().as_str() {
        "master" => return "master",
        "atmos_plus" => return "atmos_plus",
        "atmos" => return "atmos",
        "hires" | "flac24bit" => return "hires",
        "flac" | "ape" | "wav" => return "flac",
        "320k" | "192k" => return "320k",
        "128k" => return "128k",
        _ => {}
    }
    let format = first(v, &["format", "ext"]);
    let format = if format.is_empty() { path.rsplit('.').next().unwrap_or_default() } else { &format };
    match format.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "flac" | "wav" | "ape" => "flac",
        "mp3" => "320k",
        _ => "128k",
    }
}
fn item(v: &Value) -> Option<Item> {
    let path = first(v, &["relative_path", "path", "filename"]);
    if path.is_empty() {
        return None;
    }
    let name = first(v, &["filename"]);
    let name = if name.is_empty() { path.rsplit(['/', '\\']).next().unwrap_or_default().into() } else { name };
    let title = match text(&v["title"]) {
        t if t.is_empty() => name.rsplit_once('.').map_or(&*name, |n| n.0).into(),
        t => t,
    };
    Some(Item {
        title,
        artist: text(&v["artist"]),
        album: text(&v["album"]),
        seconds: v["duration"].as_f64().or_else(|| v["duration"].as_str()?.trim().parse().ok()).unwrap_or_default().max(0.) as u64,
        size: catalog::number(&v["filesize"]).unwrap_or_default(),
        quality: quality(v, &path),
        picture: first(v, &["img", "cover"]),
        url: text(&v["download_url"]),
        lyrics: text(&v["lyrics"]),
        path,
    })
}
fn parse(data: &[u8]) -> Result<Vec<Item>> {
    let bad = |_| "歌曲索引不是有效的 JSON 列表";
    // One after another: the whole tree would need several times the memory.
    struct All;
    impl<'de> serde::de::Visitor<'de> for All {
        type Value = Vec<Item>;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut all: A) -> std::result::Result<Vec<Item>, A::Error> {
            let mut out = Vec::new();
            while let Some(v) = all.next_element::<Value>()? {
                out.extend(item(&v));
            }
            Ok(out)
        }
    }
    let data = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    let mut from = serde_json::Deserializer::from_slice(data);
    Ok(serde::Deserializer::deserialize_seq(&mut from, All).map_err(bad)?)
}
fn load() -> Result<Arc<Vec<Item>>> {
    let known = || with(|s| s.list.as_ref().filter(|l| l.0.elapsed() < FRESH).map(|l| l.1.clone()));
    if let Some(list) = known() {
        return Ok(list);
    }
    let _one = LOADING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(list) = known() {
        return Ok(list);
    }
    let url = with(|s| s.url.clone());
    if url.is_empty() {
        return Err("请先在设置中填写歌曲索引的地址".into());
    }
    let list = Arc::new(parse(&fetch(&url, LIMIT).map_err(|e| format!("无法读取歌曲索引：{e}"))?)?);
    with(|s| {
        if s.url == url {
            s.list = Some((Instant::now(), list.clone()));
        }
    });
    Ok(list)
}

/// The id of the original player, made of the path.
fn id(path: &str) -> String {
    let hash = path.encode_utf16().fold(0i32, |h, c| (h << 5).wrapping_sub(h).wrapping_add(c.into()));
    let (mut n, mut out) = (i64::from(hash).unsigned_abs(), Vec::new());
    loop {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    format!("gitcode_{}", String::from_utf8_lossy(&out))
}
fn song(i: &Item) -> Option<Song> {
    let id = id(&i.path);
    let size = if i.size > 0 { json!(catalog::fmt_bytes_mb(i.size)) } else { Value::Null };
    Song::from_info(json!({
        "id": format!("git_{id}"), "source": "git", "name": i.title, "singer": if i.artist.is_empty() { "未知歌手" } else { &i.artist },
        "interval": catalog::clock(i.seconds),
        "meta": {
            "songId": id, "albumName": i.album, "albumId": i.album, "picUrl": i.picture,
            "qualitys": [{ "type": i.quality, "size": size }], "_qualitys": { i.quality: { "size": size } },
            "platformData": { "relativePath": i.path, "lyrics": i.lyrics },
        },
    }))
    .ok()
}
pub(crate) fn find(text: &str, page: u64) -> Result<catalog::Page<Song>> {
    let words: Vec<String> = text.to_lowercase().split_whitespace().map(str::to_owned).collect();
    let list = load()?;
    let fits = |i: &&Item| {
        let all = [&i.title, &i.artist, &i.album, &i.path].map(|t| t.to_lowercase());
        words.iter().all(|w| all.iter().any(|t| t.contains(w)))
    };
    let found: Vec<&Item> = list.iter().filter(fits).collect();
    let start = (page.max(1) - 1) as usize * catalog::PAGE_SIZE as usize;
    Ok(catalog::Page { total: found.len() as u64, items: found.into_iter().skip(start).take(catalog::PAGE_SIZE as usize).filter_map(song).collect(), note: "" })
}

/// A path of the list on its server.
fn beside(index: &str, path: &str) -> String {
    let (base, query) = index.split_once('?').map_or((index, ""), |p| p);
    // The raw files of a repository are named from its top.
    let root = match base.find("/raw/") {
        Some(at) => &base[..at + 5],
        None => &base[..=base.rfind('/').filter(|at| *at > 8).unwrap_or(base.len() - 1)],
    };
    let mut out = format!("{root}{}", if root.ends_with('/') { "" } else { "/" });
    for (n, part) in path.split(['/', '\\']).filter(|p| !p.is_empty() && *p != "." && *p != "..").enumerate() {
        let _ = write!(out, "{}{}", if n > 0 { "/" } else { "" }, net::encode(part));
    }
    if !query.is_empty() {
        let _ = write!(out, "?{query}");
    }
    out
}
/// Where the file of a song is, and its quality.
pub(crate) fn place(info: &Value) -> Result<(String, &'static str)> {
    let list = load()?;
    let path = info["meta"]["platformData"]["relativePath"].as_str().unwrap_or_default();
    let named = info["meta"]["songId"].as_str().unwrap_or_default();
    let found = list.iter().find(|i| if path.is_empty() { id(&i.path) == named } else { *i.path == *path }).ok_or("歌曲索引里已经没有这首歌")?;
    let url = if found.url.is_empty() { beside(&with(|s| s.url.clone()), &found.path) } else { found.url.to_string() };
    net::address_with_http(&url, true)?;
    Ok((signed(&url), found.quality))
}
pub(crate) fn lyrics(info: &Value) -> [String; 4] {
    [info["meta"]["platformData"]["lyrics"].as_str().unwrap_or_default().into(), String::new(), String::new(), String::new()]
}

#[test]
fn a_list_becomes_songs() {
    let list = parse(
        "\u{feff}[{\"title\":\"晴天\",\"artist\":\"周杰伦\",\"relative_path\":\"周杰伦/晴 天.flac\",\"duration\":269.4,\"filesize\":30000000,\"lyrics\":\"[00:01.00]故事\"},
          {\"filename\":\"b.MP3\",\"duration\":\"61\"},{\"title\":\"没有文件\"},{\"path\":\"c.m4a\",\"quality\":\"flac24bit\",\"download_url\":\"https://a.example/c\"}]"
            .as_bytes(),
    )
    .unwrap();
    assert_eq!(list.iter().map(|i| (&*i.title, i.quality, i.seconds)).collect::<Vec<_>>(), [("晴天", "flac", 269), ("b", "320k", 61), ("c", "hires", 0)]);
    let s = song(&list[0]).unwrap();
    let info = s.info().unwrap();
    assert_eq!((s.name.as_str(), s.length.as_str(), info["source"].as_str()), ("晴天", "04:29", Some("git")));
    assert_eq!(lyrics(&info)[0], "[00:01.00]故事");
    // The same as `generateSongId` of the original.
    assert_eq!((id("a"), id("audio/test.mp3")), ("gitcode_2p".into(), "gitcode_wpnn83".into()));
    assert!(parse(b"{}").is_err() && parse(b"[1").is_err());
}
#[test]
fn paths_start_where_the_list_is() {
    assert_eq!(beside("https://a.example/music/list.json", "x y/1.flac"), "https://a.example/music/x%20y/1.flac");
    assert_eq!(beside("https://api.gitcode.com/api/v5/repos/o/r/raw/db/list.json?ref=main", "/x/../1.flac"), "https://api.gitcode.com/api/v5/repos/o/r/raw/x/1.flac?ref=main");
    assert_eq!(beside("http://127.0.0.1:8000", "1.flac"), "http://127.0.0.1:8000/1.flac");
    assert!(check("https://a.example/l.json?token=1", "").is_err() && check("http://a.example/l.json", "secret").is_err());
    assert_eq!((check(" https://a.example/l.json ", "secret").unwrap().as_str(), check("", "x").unwrap().as_str()), ("https://a.example/l.json", ""));
    assert!(same_server("https://A.example/1", "https://a.example/2") && !same_server("https://a.example/1", "https://a.example:444/1") && !same_server("", ""));
}
