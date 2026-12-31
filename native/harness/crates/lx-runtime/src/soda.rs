//! Soda Music (汽水音乐) as a music platform: search, charts, playlists, albums, songs, word lyrics
//! and comments, as its public share pages show them. No account, no signature, nothing encrypted.
//! For member songs those pages have a preview only, which does not count as the song.
use crate::{
    catalog::{self, clock, fmt_bytes_mb, number, string, Shared},
    comments,
    library::Song,
    lyrics,
    transfer::Place,
    net, Result,
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub const ID: &str = "qs";
const AGENT: &str = "User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36\r\n";
const LIMIT: usize = 16 * 1024 * 1024;
const WEB: &str = "https://beta-luna.douyin.com/luna";
const APP: &str = "https://api.qishui.com/luna";
const WHO: &str = "device_platform=web&aid=386088";
/// The numbers of the platform are too large for a page in a browser, so charts have short ones here.
const CHARTS: [u64; 4] = [7036274230471712007, 7060812597884869927, 7061475546400005410, 7415959718721494311];

pub(crate) fn checked(v: Value) -> Result<Value> {
    let code = v["status_code"].as_i64().unwrap_or(0);
    if code == 0 {
        return Ok(v);
    }
    if code == 1000016 {
        return Err("汽水音乐的登录已失效，请重新登录".into());
    }
    Err(match v["status_info"]["status_msg"].as_str() {
        Some("ERR_RESOURCE_NOT_FOUND") => "汽水音乐上没有找到，可能已经删除或没有公开".into(),
        _ => format!("汽水音乐请求失败（{code}）"),
    }
    .into())
}
/// The first address that has an answer.
fn ask(urls: &[String]) -> Result<Value> {
    ask_as("", urls)
}
/// `who` is a line with the cookies of an account, or empty.
fn ask_as(who: &str, urls: &[String]) -> Result<Value> {
    let mut error = None;
    for url in urls {
        let answer = net::catalog_fetch(url, "GET", &format!("{AGENT}{who}"), &[], LIMIT)
            .and_then(|raw| serde_json::from_slice(&raw).map_err(|_| "汽水音乐返回的资料无法读取".into()))
            .and_then(checked);
        match answer {
            Ok(v) => return Ok(v),
            Err(e) => error = error.or(Some(e)),
        }
    }
    Err(error.unwrap_or_else(|| "汽水音乐没有回应".into()))
}

pub(crate) fn picture(v: &Value) -> String {
    let (host, path) = (v["urls"][0].as_str().unwrap_or_default(), v["uri"].as_str().unwrap_or_default());
    if host.is_empty() || path.is_empty() {
        return String::new();
    }
    net::secure(&format!("{host}{path}~c5_500x500.jpg"))
}
/// What the platform calls a quality, and what it is here.
fn quality(name: &str) -> Option<&'static str> {
    match name {
        "higher" => Some("128k"),
        "highest" => Some("320k"),
        _ => None,
    }
}
fn made(id: &str, name: String, singer: String, seconds: u64, meta: Value) -> Option<Song> {
    if id.is_empty() || name.is_empty() {
        return None;
    }
    Song::from_info(json!({ "id": format!("{ID}_{id}"), "source": ID, "name": name, "singer": singer, "interval": clock(seconds), "meta": meta })).ok()
}
/// A song of a chart, playlist, album or page.
fn song(v: &Value) -> Option<Song> {
    let id = string(&v["id"]);
    let singer = v["artists"].as_array().into_iter().flatten().map(|a| string(&a["name"])).filter(|n| !n.is_empty()).collect::<Vec<_>>().join("、");
    let (mut types, mut sizes) = (Vec::new(), json!({}));
    for rate in v["bit_rates"].as_array().into_iter().flatten() {
        let Some(ours) = rate["quality"].as_str().and_then(quality) else { continue };
        let size = number(&rate["size"]).map(fmt_bytes_mb);
        types.push(json!({ "type": ours, "size": size }));
        sizes[ours] = json!({ "size": size });
    }
    let meta = json!({
        "songId": id, "albumName": string(&v["album"]["name"]), "albumId": string(&v["album"]["id"]), "picUrl": picture(&v["album"]["url_cover"]),
        "vip": v["label_info"]["only_vip_playable"] == true, "qualitys": types, "_qualitys": sizes,
    });
    made(&id, string(&v["name"]), singer, number(&v["duration"]).unwrap_or(0) / 1000, meta)
}
fn hit(v: &Value) -> Option<Song> {
    if v["media_type"].as_str().is_some_and(|t| t != "music") {
        return None;
    }
    let id = string(&v["item_id"]);
    let cover = string(&v["cover_url"]);
    let cover = cover.split_once('~').map_or(cover.clone(), |(path, _)| format!("{path}~c5_500x500.jpg"));
    let meta = json!({
        "songId": id, "albumName": "", "picUrl": net::secure(&cover), "vip": v["qishui_label_info"]["only_vip_playable"] == true,
        "qualitys": [{ "type": "128k", "size": null }, { "type": "320k", "size": null }], "_qualitys": { "128k": { "size": null }, "320k": { "size": null } },
    });
    made(&id, string(&v["title"]), string(&v["author_info"]["name"]), v["duration"].as_f64().unwrap_or(0.) as u64, meta)
}

/// The search of the platform gives one page and always the same one.
pub(crate) fn find(text: &str, page: u64) -> Result<catalog::Page<Song>> {
    if page > 1 {
        return Ok(catalog::Page { items: vec![], total: 0, note: "" });
    }
    let url = format!("https://api-vehicle.volcengine.com/v2/search/type?keyword={}&search_source=qishui&search_type=music&limit=50", net::encode(text));
    let items: Vec<Song> = ask(&[url])?["data"]["list"].as_array().into_iter().flatten().filter_map(hit).collect();
    Ok(catalog::Page { total: (items.len() as u64).min(catalog::PAGE_SIZE), items, note: "" })
}

/// The categories of this platform are words to search playlists for, since it has no square of its own.
pub(crate) const TOPICS: [(&str, &[&str]); 5] = [
    ("热门", &["抖音热歌", "网络热歌", "新歌", "经典老歌", "翻唱", "伤感", "甜歌"]),
    ("语种", &["华语", "粤语", "欧美", "日语", "韩语", "闽南语"]),
    ("风格", &["流行", "说唱", "民谣", "摇滚", "电子", "国风", "R&B", "爵士", "轻音乐", "纯音乐", "古典", "DJ"]),
    ("场景", &["学习", "工作", "通勤", "车载", "运动", "睡前", "助眠", "咖啡馆", "旅行", "派对", "KTV"]),
    ("更多", &["治愈", "怀旧", "浪漫", "影视原声", "动漫", "游戏", "儿歌", "00后", "90后", "80后"]),
];
/// Playlists for these words. The platform gives 20 at a time and about 200 in all.
pub(crate) fn lists(text: &str, page: u64) -> Result<(Vec<catalog::OnlineSonglistItem>, bool)> {
    let query = format!("search/playlist?{WHO}&q={}&cursor={}", net::encode(text), (page.max(1) - 1) * 20);
    let v = ask(&[format!("{APP}/pc/{query}"), format!("{WEB}/{query}")])?;
    let Some(group) = v["result_groups"].as_array().into_iter().flatten().find(|g| g["id"] == "playlists") else { return Ok(Default::default()) };
    let one = |row: &Value| {
        let list = &row["entity"]["playlist"];
        let name = Some(string(&list["public_title"])).filter(|t| !t.is_empty()).unwrap_or_else(|| string(&list["title"]));
        Some(catalog::OnlineSonglistItem {
            source: ID.into(),
            id: number(&list["id"]).filter(|n| *n > 0)?,
            name: Some(name).filter(|n| !n.trim().is_empty())?,
            author: string(&list["owner"]["nickname"]),
            play_count: number(&list["stats"]["count_played"]).unwrap_or(0),
            track_count: number(&list["count_tracks"]).unwrap_or(0),
            cover: picture(&list["url_cover"]),
            created: catalog::plaza::moment(&list["create_time"]),
            updated: catalog::plaza::moment(&list["update_time"]),
        })
    };
    Ok((group["data"].as_array().into_iter().flatten().filter_map(one).collect(), group["has_more"] == true))
}

/// `chart` counts from 1.
pub(crate) fn chart(chart: u64) -> Result<Vec<Song>> {
    let id = CHARTS.get((chart as usize).wrapping_sub(1)).ok_or("汽水音乐没有这个榜单")?;
    let v = ask(&[format!("{APP}/pc/charts/{id}?{WHO}"), format!("https://api5-lf.qishui.com/luna/charts/{id}?charge=0")])?;
    Ok(v["chart"]["track_ranks"].as_array().into_iter().flatten().filter_map(|r| song(&r["track"])).collect())
}

/// A playlist with everything in it that is public.
pub(crate) fn playlist(id: u64) -> Result<Shared> {
    let list = list(id, "")?;
    if list.songs.is_empty() {
        return Err("歌单为空或曲目未公开".into());
    }
    Ok(list)
}
/// A playlist as the account behind `who` sees it.
pub(crate) fn list(id: u64, who: &str) -> Result<Shared> {
    let mut out = Shared { source: ID.into(), ..Default::default() };
    let mut cursor = String::new();
    for _ in 0..50 {
        let query = format!("playlist/detail?playlist_id={id}&{WHO}&count=100&cursor={}", net::encode(&cursor));
        let mut urls = [format!("{WEB}/{query}"), format!("{APP}/pc/{query}")];
        if !who.is_empty() {
            // The session belongs to the second one alone.
            urls.swap(0, 1);
        }
        let v = ask_as(who, if who.is_empty() { &urls } else { &urls[..1] })?;
        if cursor.is_empty() {
            let list = &v["playlist"];
            out.name = Some(string(&list["public_title"])).filter(|t| !t.is_empty()).unwrap_or_else(|| string(&list["title"]));
            out.cover = picture(&list["url_cover"]);
            out.about = string(&list["desc"]);
            out.author = string(&list["owner"]["nickname"]);
        }
        let rows = v["media_resources"].as_array().map(Vec::as_slice).unwrap_or_default();
        out.songs.extend(rows.iter().filter_map(|r| song(&r["entity"]["track_wrapper"]["track"]).or_else(|| song(&r["entity"]["track"]))));
        let next = string(&v["next_cursor"]);
        if v["has_more"] != true || next.is_empty() || next == cursor {
            break;
        }
        cursor = next;
    }
    Ok(out)
}
pub(crate) fn album(id: u64) -> Result<Shared> {
    let v = ask(&[format!("{APP}/albums/{id}?{WHO}"), format!("{APP}/pc/albums/{id}?{WHO}")])?;
    let info = &v["album_info"];
    let songs: Vec<Song> = v["tracks"].as_array().into_iter().flatten().filter_map(song).collect();
    if songs.is_empty() {
        return Err("专辑为空或曲目未公开".into());
    }
    Ok(Shared { source: ID.into(), name: string(&info["name"]), cover: picture(&info["url_cover"]), author: string(&info["artists"][0]["name"]), songs, ..Default::default() })
}

/// What an address of the platform names.
#[derive(Debug, PartialEq)]
enum Named {
    Playlist(u64),
    Album(u64),
    Track(u64),
}
fn named(link: &str) -> Option<Named> {
    let get = |mark: &str| catalog::after(link, mark, |c| c.is_ascii_digit())?.parse::<u64>().ok();
    get("playlist_id=").map(Named::Playlist).or_else(|| get("track_id=").map(Named::Track)).or_else(|| get("album_id=").map(Named::Album))
}
/// The songs behind a shared address, or of the playlist with this number.
pub(crate) fn open(link: &str) -> Result<Shared> {
    if let Ok(id) = link.parse() {
        return playlist(id);
    }
    let mut link = link.to_owned();
    for _ in 0..4 {
        match named(&link) {
            Some(Named::Playlist(id)) => return playlist(id),
            Some(Named::Album(id)) => return album(id),
            Some(Named::Track(id)) => {
                let song = page(id)?.song.clone();
                return Ok(Shared { source: ID.into(), name: song.name.clone(), author: song.artist.clone(), songs: vec![song], ..Default::default() });
            }
            None => {}
        }
        if catalog::share_platform(&link) != Some(ID) {
            break;
        }
        link = net::exchange(&net::secure(&link), "GET", AGENT, &[], LIMIT)?.location;
    }
    Err("无法从该链接找到汽水音乐的歌单、专辑或歌曲".into())
}

/// The page of a song: where its sound is and its lyrics.
struct Page {
    song: Song,
    /// Quality here and addresses, the best first.
    files: Vec<(&'static str, Vec<String>)>,
    /// Seconds of the preview that takes the place of the song.
    preview: Option<u64>,
    lyrics: lyrics::Tracks,
}
fn read(v: &Value) -> Result<Page> {
    let track = &v["seo_track"]["track"];
    let song = song(track).ok_or("汽水音乐没有公开这首歌")?;
    let video: Value = v["track_player"]["video_model"].as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let mut files = Vec::new();
    for name in ["highest", "higher"] {
        // A file with a key is not for everyone.
        let fits = |f: &&Value| f["video_meta"]["quality"] == name && f["encrypt_info"]["encrypt"] != true && f["encrypt"] != true;
        let Some(file) = video["video_list"].as_array().into_iter().flatten().find(fits) else { continue };
        let urls: Vec<String> = ["main_url", "backup_url"].iter().map(|k| net::secure(&string(&file[*k]))).filter(|u| net::address(u).is_ok()).collect();
        if let (Some(ours), false) = (quality(name), urls.is_empty()) {
            files.push((ours, urls));
        }
    }
    let (whole, got) = (number(&track["duration"]).unwrap_or(0) as f64 / 1000., video["video_duration"].as_f64().unwrap_or(0.));
    let preview = (got > 0. && got + 5. < whole).then_some(got.round() as u64);
    let words = &v["lyric"];
    let other = words["translations"].as_object().and_then(|t| t.get("cn").or_else(|| t.values().next())).map(string).unwrap_or_default();
    Ok(Page { song, files, preview, lyrics: lyrics::soda(&string(&words["content"]), other) })
}
/// Playing asks for the sound, the lyrics and the cover, one after the other.
fn page(id: u64) -> Result<Arc<Page>> {
    static SEEN: Mutex<Vec<(u64, Instant, Arc<Page>)>> = Mutex::new(Vec::new());
    let seen = || SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, page)) = seen().iter().find(|(n, at, _)| *n == id && at.elapsed() < Duration::from_secs(1800)) {
        return Ok(page.clone());
    }
    let query = format!("h5/seo_track?track_id={id}&{WHO}");
    let page = Arc::new(read(&ask(&[format!("{WEB}/{query}"), format!("{APP}/{query}")])?)?);
    let mut all = seen();
    all.retain(|(n, ..)| *n != id);
    all.truncate(7);
    all.insert(0, (id, Instant::now(), page.clone()));
    Ok(page)
}
fn number_of(info: &Value) -> Result<u64> {
    number(&info["meta"]["songId"]).ok_or_else(|| "缺少歌曲编号".into())
}
/// Where the file of a song is.
pub(crate) fn place(info: &Value, wanted: &str) -> Result<Place> {
    let page = page(number_of(info)?)?;
    if let Some(seconds) = page.preview {
        return Err(format!("汽水音乐只公开了这首歌的 {seconds} 秒试听（会员歌曲），完整播放需要换平台或启用支持汽水音乐的自定义音源").into());
    }
    let at = if wanted == "128k" { page.files.last() } else { page.files.first() };
    let mut urls = at.ok_or("汽水音乐没有公开这首歌的音频")?.1.clone();
    Ok(Place { url: urls.remove(0), spare: urls, ..Default::default() })
}
pub(crate) fn lyrics(info: &Value) -> Result<lyrics::Tracks> {
    Ok(page(number_of(info)?)?.lyrics.clone())
}

pub(crate) fn comments(info: &Value, hot: bool, token: &str) -> Result<comments::Page> {
    let id = number_of(info)?;
    let sort = if hot { "&sort_type=1" } else { "" };
    let v = ask(&[format!("{APP}/pc/comments?group_id={id}&count={}&{WHO}{sort}&cursor={}", comments::SIZE, net::encode(token))])?;
    let one = |c: &Value| comments::Comment {
        user: string(&c["user"]["nickname"]),
        avatar: string(&c["user"]["thumb_avatar_url"]["urls"][0]),
        text: string(&c["content"]).trim().to_owned(),
        time: number(&c["time_created"]).unwrap_or(0) * 1000,
        place: string(&c["ip_label"]),
        likes: number(&c["count_digged"]),
        ..Default::default()
    };
    let list: Vec<_> = v["comments"].as_array().into_iter().flatten().map(one).collect();
    let next = (v["has_more"] == true && !list.is_empty()).then(|| v["cursor"].as_str().map_or_else(|| v["cursor"].to_string(), str::to_owned));
    Ok(comments::Page { total: number(&v["count"]).unwrap_or(list.len() as u64), list, next })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(video: f64) -> Value {
        let file = |quality: &str, host: &str| json!({ "main_url": format!("https://{host}/{quality}"), "backup_url": "https://b.example/x", "video_meta": { "quality": quality } });
        let video = json!({ "video_duration": video, "video_list": [file("medium", "a.example"), file("highest", "a.example"), file("higher", "a.example")] });
        json!({
            "seo_track": { "track": { "id": "77", "name": "群青", "duration": 248444, "artists": [{ "name": "甲" }, { "name": "乙" }],
                "album": { "id": "5", "name": "专辑", "url_cover": { "uri": "tos/x", "urls": ["https://p3.example/img/"] } },
                "bit_rates": [{ "quality": "medium", "size": 1 }, { "quality": "higher", "size": 1048576 }, { "quality": "highest", "size": 2097152 }] } },
            "lyric": { "content": "[1390,2370]<0,350,0>嗚<350,250,0>呼", "translations": { "cn": "[00:01.39]啊啊" } },
            "track_player": { "video_model": video.to_string() },
        })
    }
    #[test]
    fn a_page_becomes_a_song() {
        let page = read(&answer(248.4)).unwrap();
        let info = page.song.info().unwrap();
        assert_eq!((page.song.name.as_str(), page.song.artist.as_str(), page.song.album.as_str(), page.song.length.as_str()), ("群青", "甲、乙", "专辑", "04:08"));
        assert_eq!((info["id"].as_str(), info["meta"]["picUrl"].as_str()), (Some("qs_77"), Some("https://p3.example/img/tos/x~c5_500x500.jpg")));
        assert_eq!(info["meta"]["_qualitys"]["320k"]["size"], "2.00M");
        assert_eq!(page.files, [("320k", vec!["https://a.example/highest".to_owned(), "https://b.example/x".into()]), ("128k", vec!["https://a.example/higher".to_owned(), "https://b.example/x".into()])]);
        assert_eq!(page.preview, None);
        assert_eq!(page.lyrics[0], "[00:01.390]嗚呼\n");
        assert_eq!(page.lyrics[3], "[00:01.390]<0,350>嗚<350,250>呼\n");
        assert_eq!(page.lyrics[1], "[00:01.39]啊啊");
        assert_eq!(read(&answer(30.)).unwrap().preview, Some(30));
        assert!(read(&json!({})).is_err());
    }
    #[test]
    fn addresses_and_hits() {
        assert_eq!(named("https://music.douyin.com/qishui/share/playlist?playlist_id=7434803282197954611&x=1"), Some(Named::Playlist(7434803282197954611)));
        assert_eq!(named("https://music.douyin.com/qishui/share/track?a=1&track_id=77"), Some(Named::Track(77)));
        assert_eq!(named("https://qishui.douyin.com/s/abc/"), None);
        let found = hit(&json!({ "item_id": "9", "title": "晴天", "media_type": "music", "author_info": { "name": "某" }, "duration": 82, "cover_url": "https://p6.example/img/a~tplv-x:0:360.image", "qishui_label_info": { "only_vip_playable": true } })).unwrap();
        let info = found.info().unwrap();
        assert_eq!((found.length.as_str(), info["meta"]["picUrl"].as_str(), info["meta"]["vip"].as_bool()), ("01:22", Some("https://p6.example/img/a~c5_500x500.jpg"), Some(true)));
        assert!(hit(&json!({ "item_id": "9", "title": "晴天", "media_type": "video" })).is_none());
        assert!(checked(json!({ "status_code": 1000005, "status_info": { "status_msg": "ERR_RESOURCE_NOT_FOUND" } })).is_err());
    }
    #[test]
    #[ignore = "contacts the platform"]
    fn the_platform_answers() {
        let found = find("稻香", 1).unwrap();
        assert!(found.items.len() > 10);
        for n in 1..=CHARTS.len() as u64 {
            println!("chart {n}: {}", chart(n).unwrap().len());
        }
        let (first, more) = lists("华语", 1).unwrap();
        let (second, _) = lists("华语", 2).unwrap();
        assert!(more && first.len() > 10 && second.iter().all(|l| first.iter().all(|f| f.id != l.id)) && first.iter().all(|l| l.cover.starts_with("https://")));
        assert!(!playlist(first[0].id).unwrap().songs.is_empty());
        let list = open("https://music.douyin.com/qishui/share/playlist?playlist_id=7434803282197954611").unwrap();
        println!("{} / {} / {} / {}", list.name, list.author, list.songs.len(), list.cover);
        assert!(open("7203983736064622592").unwrap().songs.len() > 300);
        assert_eq!(open("https://music.douyin.com/qishui/share/album?album_id=6863011758060079106").unwrap().songs.len(), 1);
        let free = found.items.iter().map(|s| s.info().unwrap()).find(|v| v["meta"]["vip"] == false).unwrap();
        let place = place(&free, "320k").unwrap();
        println!("{} {:?}", place.url, crate::quality::probe(&place.url).unwrap());
        let member = open("https://music.douyin.com/qishui/share/track?track_id=6863011758265600002").unwrap().songs[0].info().unwrap();
        println!("{}", super::place(&member, "320k").err().unwrap());
        assert!(lyrics(&member).unwrap()[1].contains("啊啊"));
        let said = comments(&member, true, "").unwrap();
        assert_eq!((said.list.len(), said.next.as_deref()), (20, Some("20")));
    }
}
