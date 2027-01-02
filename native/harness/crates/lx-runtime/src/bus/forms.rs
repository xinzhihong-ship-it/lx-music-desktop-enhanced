//! What goes to plugins and comes back: plain objects with few fields, and forgiving about what is missing.
use super::*;
use crate::{
    catalog::{self, plaza, OnlineSonglistItem, Page, Shared},
    comments,
    library::{Song, Source},
    transfer::Place,
};

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_owned(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn number(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_f64().filter(|n| *n >= 0.).map(|n| n as u64)).or_else(|| v.as_str()?.trim().parse().ok()).unwrap_or_default()
}
fn first<'a>(v: &'a Value, names: &[&str]) -> &'a Value {
    names.iter().map(|n| &v[*n]).find(|v| !v.is_null()).unwrap_or(&Value::Null)
}
fn rows<'a>(v: &'a Value, names: &[&str]) -> Result<&'a Vec<Value>> {
    v.as_array().or_else(|| first(v, names).as_array()).ok_or_else(|| format!("要返回列表，或 {{ {}: [...] }}", names[0]).into())
}
fn address(v: &Value) -> String {
    Some(text(v)).filter(|s| s.starts_with("http://") || s.starts_with("https://")).unwrap_or_default()
}

/// A song as plugins see it. Where a file lies on this computer is left out.
pub fn song_out(song: &Song) -> Value {
    let info = song.info().unwrap_or(Value::Null);
    let local = !matches!(song.source, Source::Online(_)) && info["source"].as_str().is_none_or(|s| s == "local");
    json!({
        "id": song.key(), "name": song.name, "singer": song.artist, "album": song.album,
        "duration": catalog::seconds(&song.length), "source": if local { "local" } else { info["source"].as_str().unwrap_or("local") },
        "cover": info["meta"]["picUrl"].as_str().unwrap_or_default(), "meta": if local { json!({}) } else { info["meta"].clone() },
    })
}
/// `source`: the platform when the song does not name one.
pub fn song_in(v: &Value, source: &str) -> Result<Song> {
    let own = text(&v["source"]);
    let source = if own.is_empty() { source } else { &own };
    let known = BUILT_IN.contains(&source) || source == "https" || platform(source).is_some();
    if !known {
        return Err(format!("歌曲的平台「{source}」不能用").into());
    }
    let name = text(&v["name"]);
    if name.is_empty() {
        return Err("歌曲没有名称（name）".into());
    }
    let id = text(&v["id"]);
    let id = id.strip_prefix("id:").unwrap_or(&id);
    let bare = id.strip_prefix(source).and_then(|r| r.strip_prefix('_')).unwrap_or(id);
    if bare.is_empty() {
        return Err(format!("「{name}」没有编号（id）").into());
    }
    let mut meta = v["meta"].as_object().cloned().unwrap_or_default();
    let mut add = |key: &str, value: Value| {
        meta.entry(key).or_insert(value);
    };
    add("songId", bare.into());
    add("albumName", text(first(v, &["album", "albumName"])).into());
    add("picUrl", address(first(v, &["cover", "picUrl"])).into());
    let levels: Vec<&str> = v["qualities"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|q| crate::quality::known(q)).collect();
    add("qualitys", levels.iter().map(|q| json!({ "type": q, "size": null })).collect::<Vec<_>>().into());
    add("_qualitys", levels.iter().map(|q| (q.to_string(), json!({ "size": null }))).collect::<Map<_, _>>().into());
    if source == "https" && !text(&meta["url"]).starts_with("https://") {
        return Err(format!("「{name}」要在 meta.url 里写 https 地址").into());
    }
    let length = match first(v, &["duration", "interval"]) {
        Value::String(s) if s.contains(':') => s.clone(),
        v => Some(number(v)).filter(|n| *n > 0).map(catalog::clock).unwrap_or_default(),
    };
    Song::from_info(json!({ "id": format!("{source}_{bare}"), "source": source, "name": name, "singer": text(first(v, &["singer", "artist"])), "interval": length, "meta": meta }))
}
fn songs(v: &Value, source: &str) -> Result<Vec<Song>> {
    let rows = rows(v, &["songs", "list"])?;
    let all: Vec<_> = rows.iter().map(|r| song_in(r, source)).collect();
    // One bad song does not spoil the others, but a list of nothing else says why.
    if let (Some(Err(e)), false) = (all.first(), all.iter().any(|s| s.is_ok())) {
        return Err(e.to_string().into());
    }
    Ok(all.into_iter().filter_map(|s| s.ok()).collect())
}
/// How many there are when the plugin does not say: one more page as long as pages are full.
fn total(v: &Value, count: usize, page: u64, size: u64) -> u64 {
    match first(v, &["total"]) {
        Value::Null if count as u64 >= size || v["more"] == true => page * size + 1,
        Value::Null => (page - 1) * size + count as u64,
        n => number(n),
    }
}
pub(crate) fn page_in(v: &Value, source: &str, page: u64) -> Result<Page<Song>> {
    let items = songs(v, source)?;
    Ok(Page { total: total(v, items.len(), page.max(1), catalog::PAGE_SIZE), items, note: "" })
}

fn ids() -> std::sync::MutexGuard<'static, Option<HashMap<String, String>>> {
    IDS.lock().unwrap_or_else(|e| e.into_inner())
}
fn ids_file() -> Option<std::path::PathBuf> {
    Some(crate::store::path().ok()?.parent()?.join("scripts").join("ids.json"))
}
/// Playlists have numbers here. A text gets one that stays the same.
pub fn list_id(source: &str, id: &Value) -> u64 {
    if let Some(n) = id.as_u64().or_else(|| id.as_str()?.parse().ok()).filter(|n| *n > 0 && *n < 1 << 53) {
        return n;
    }
    let id = text(id);
    if id.is_empty() {
        return 0;
    }
    let key = id.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)) & ((1 << 52) - 1) | 1 << 52;
    ids().get_or_insert_with(load_ids).entry(format!("{source}:{key}")).or_insert(id);
    key
}
fn load_ids() -> HashMap<String, String> {
    ids_file().and_then(|p| std::fs::read(p).ok()).and_then(|raw| serde_json::from_slice(&raw).ok()).unwrap_or_default()
}
/// The text behind the number, remembered from now on because somebody opened it.
pub(crate) fn list_text(source: &str, id: u64) -> Value {
    if id >> 52 == 0 {
        return id.into();
    }
    let name = format!("{source}:{id}");
    let mut all = ids();
    let all = all.get_or_insert_with(load_ids);
    let Some(text) = all.get(&name).cloned() else { return id.into() };
    if let Some(path) = ids_file() {
        let mut kept = load_ids();
        if kept.insert(name, text.clone()).is_none() {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
            let _ = serde_json::to_vec(&kept).map(|raw| std::fs::write(&path, raw));
        }
    }
    text.into()
}
fn card_in(v: &Value, source: &str) -> Option<OnlineSonglistItem> {
    let (id, name) = (list_id(source, &v["id"]), text(&v["name"]));
    (id > 0 && !name.is_empty()).then(|| OnlineSonglistItem {
        id,
        source: source.into(),
        name,
        author: text(&v["author"]),
        play_count: number(&v["plays"]),
        track_count: number(&v["count"]),
        cover: address(&v["cover"]),
        created: number(&v["created"]),
        updated: number(&v["updated"]),
    })
}
fn card_out(c: &OnlineSonglistItem) -> Value {
    json!({ "id": list_text(&c.source, c.id), "source": c.source, "name": c.name, "author": c.author, "plays": c.play_count, "count": c.track_count, "cover": c.cover, "created": c.created, "updated": c.updated })
}
pub fn lists_out(all: &[OnlineSonglistItem]) -> Value {
    all.iter().map(card_out).collect::<Vec<_>>().into()
}
pub(crate) fn lists_in(v: &Value, source: &str, page: u64, size: u64) -> Result<Page<OnlineSonglistItem>> {
    let items: Vec<_> = rows(v, &["lists", "list"])?.iter().filter_map(|c| card_in(c, source)).collect();
    Ok(Page { total: total(v, items.len(), page.max(1), size), items, note: "" })
}
pub(crate) fn tags_in(v: &Value) -> plaza::Tags {
    let tag = |t: &Value| {
        let name = text(if t.is_object() { &t["name"] } else { t });
        let id = if t.is_object() { text(&t["id"]) } else { name.clone() };
        (!id.is_empty() && !name.is_empty()).then_some(plaza::Tag { id, name })
    };
    let all = |v: &Value| v.as_array().into_iter().flatten().filter_map(tag).collect::<Vec<_>>();
    let groups = v["groups"].as_array().into_iter().flatten().map(|g| (text(&g["name"]), all(&g["tags"])));
    let mut out = plaza::Tags { hot: all(&v["hot"]), groups: groups.filter(|g| !g.1.is_empty()).collect() };
    if v.is_array() {
        out.groups.push(("分类".into(), all(v)));
    }
    out
}
pub(crate) fn shared_in(v: &Value, source: &str) -> Result<Shared> {
    // Legacy plugins return just an array. When a plugin does declare a
    // total, the whole-playlist contract must not accept a single page.
    let count = rows(v, &["songs", "list"])?.len() as u64;
    let declared = [v.get("total"), v.get("totalCount")].into_iter().flatten().filter(|n| !n.is_null());
    if v["more"] == true || v["hasMore"] == true || declared.clone().any(|n| catalog::number(n) != Some(count)) {
        return Err(catalog::IncompletePlaylist.into());
    }
    let songs = songs(v, source)?;
    if declared.count() > 0 && songs.len() as u64 != count {
        return Err(catalog::IncompletePlaylist.into());
    }
    let mut tracks = catalog::PlaylistTracks::default();
    tracks.append(songs)?;
    let songs = tracks.finish()?;
    Ok(Shared { source: source.into(), name: text(&v["name"]), cover: address(&v["cover"]), about: text(&v["about"]), author: text(&v["author"]), plays: number(&v["plays"]), songs })
}
#[test]
fn shared_playlists_refuse_a_declared_partial_result() {
    let row = json!({"id": "1", "name": "N", "source":"mg"});
    for list in [json!([row]), json!({"songs":[row],"total":"1"})] {
        assert_eq!(shared_in(&list, "mg").unwrap().songs.len(), 1);
    }
    for list in [json!({"songs":[row],"total":3}), json!({"songs":[row],"totalCount":2}), json!({"list":[row],"more":true})] {
        assert_eq!(shared_in(&list, "mg").err().unwrap().to_string(), catalog::IncompletePlaylist.to_string());
    }
}
#[test]
fn shared_playlists_detect_repeated_blocks_before_storage() {
    let rows = |n: usize| (0..n).map(|id| json!({"id":id.to_string(),"name":"N"})).collect::<Vec<_>>();
    for length in [101, 120, 233, 1000] {
        let mut page = rows(length);
        page[50] = json!({"id":"id:mg_49","name":"renamed"});
        let ok = shared_in(&json!({"songs":page,"total":length}), "mg").unwrap();
        let expected = (0..length).filter(|i| *i != 50).map(|id| format!("id:mg_{id}")).collect::<Vec<_>>();
        assert_eq!(ok.songs.iter().map(Song::key).collect::<Vec<_>>(), expected);
        page[50..100].clone_from_slice(&rows(50));
        for result in [json!({"songs":page,"totalCount":length}),json!(page)] {
            assert!(shared_in(&result, "mg").err().unwrap().is::<catalog::IncompletePlaylist>());
        }
    }
    let mut mixed = rows(101);
    for i in (1..101).step_by(2) {
        mixed[i] = mixed[i-1].clone();
    }
    assert!(shared_in(&json!({"list":mixed,"total":101}), "mg").is_err());
}
pub(crate) fn words_in(v: &Value) -> Result<Vec<String>> {
    Ok(rows(v, &["words", "list"])?.iter().map(text).filter(|w| !w.is_empty()).take(50).collect())
}
/// A text, or every kind by its name.
pub fn tracks_in(v: &Value) -> Result<[String; 4]> {
    let all = match v {
        Value::String(s) => crate::media::unpack_tracks(s),
        v => [first(v, &["lyric", "text"]), &v["translation"], &v["roman"], &v["words"]].map(|t| t.as_str().unwrap_or_default().to_owned()),
    };
    if crate::lyrics::has_lines(&all[0]) || crate::lyrics::has_lines(&all[3]) { Ok(all) } else { Err("歌词要有 [00:12.34] 这样的时间".into()) }
}
pub fn tracks_out(t: &[String; 4]) -> Value {
    json!({ "lyric": t[0], "translation": t[1], "roman": t[2], "words": t[3] })
}
pub fn place_in(v: &Value) -> Result<Place> {
    let url = address(if v.is_object() { &v["url"] } else { v });
    if url.is_empty() {
        return Err("要返回 http 或 https 地址".into());
    }
    let spare = v["spare"].as_array().into_iter().flatten().map(address).filter(|u| !u.is_empty()).take(8).collect();
    Ok(Place { url, spare, quality: text(&v["quality"]), ..Default::default() })
}
fn comment_in(v: &Value) -> Option<comments::Comment> {
    let said = text(&v["text"]);
    let pictures: Vec<String> = v["pictures"].as_array().into_iter().flatten().map(address).filter(|u| !u.is_empty()).collect();
    (!said.is_empty() || !pictures.is_empty()).then(|| comments::Comment {
        user: text(&v["user"]),
        avatar: address(&v["avatar"]),
        text: said,
        time: number(&v["time"]),
        place: text(&v["place"]),
        likes: v["likes"].as_u64(),
        pictures,
        replies: v["replies"].as_array().into_iter().flatten().filter_map(comment_in).collect(),
    })
}
pub(crate) fn comments_in(v: &Value) -> Result<comments::Page> {
    let list: Vec<_> = rows(v, &["list", "comments"])?.iter().filter_map(comment_in).collect();
    Ok(comments::Page { total: number(&v["total"]).max(list.len() as u64), list, next: Some(text(&v["next"])).filter(|n| !n.is_empty()) })
}
pub(super) fn comments_out(p: &comments::Page) -> Value {
    fn one(c: &comments::Comment) -> Value {
        json!({ "user": c.user, "avatar": c.avatar, "text": c.text, "time": c.time, "place": c.place, "likes": c.likes, "pictures": c.pictures, "replies": c.replies.iter().map(one).collect::<Vec<_>>() })
    }
    json!({ "list": p.list.iter().map(one).collect::<Vec<_>>(), "total": p.total, "next": p.next })
}
pub(super) fn shared_out(s: &Shared) -> Value {
    json!({ "name": s.name, "cover": s.cover, "about": s.about, "author": s.author, "plays": s.plays, "source": s.source, "songs": songs_out(&s.songs) })
}
pub(super) fn songs_out(all: &[Song]) -> Value {
    all.iter().map(song_out).collect::<Vec<_>>().into()
}
