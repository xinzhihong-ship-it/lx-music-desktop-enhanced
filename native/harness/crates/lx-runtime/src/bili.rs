//! Bilibili as a music platform: search, video pages as songs, audio and video streams, subtitles
//! as lyrics. Uses the account of the platform-account plugin when somebody is signed in.
use crate::{
    account,
    catalog::{self, md5_hex, string},
    library::Song,
    lx_source, net, Result,
};
use serde_json::{json, Value};
use std::{
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub(crate) const API: &str = "https://api.bilibili.com";
pub(crate) const REFERER: &str = "https://www.bilibili.com/";
pub(crate) const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/108.0.0.0 Safari/537.36";
const LIMIT: usize = 16 * 1024 * 1024;

pub(crate) fn checked(v: &Value) -> Result<Value> {
    if v["code"] == 0 {
        return Ok(v["data"].clone());
    }
    let message = v["message"].as_str().unwrap_or_default();
    Err(match v["code"].as_i64() {
        Some(-412) | Some(-352) => "哔哩哔哩暂时限制了访问，请稍后再试或登录账号".into(),
        Some(-101) => "哔哩哔哩登录已失效，请重新登录".into(),
        _ if !message.is_empty() => format!("哔哩哔哩：{message}"),
        code => format!("哔哩哔哩请求失败（{}）", code.unwrap_or_default()),
    }
    .into())
}

/// The visitor id the site expects; streams are refused without one.
fn visitor() -> String {
    static VISITOR: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut cached = VISITOR.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((time, value)) = &*cached {
        if time.elapsed() < Duration::from_secs(24 * 3600) {
            return value.clone();
        }
    }
    let head = format!("User-Agent: {AGENT}\r\nReferer: {REFERER}\r\n");
    let value = net::exchange(&format!("{API}/x/frontend/finger/spi"), "GET", &head, &[], LIMIT)
        .and_then(|r| r.json())
        .map(|v| {
            [("buvid3", "b_3"), ("buvid4", "b_4")]
                .iter()
                .filter_map(|(name, key)| Some(format!("{name}={}", v["data"][key].as_str()?)))
                .collect::<Vec<_>>()
                .join("; ")
        })
        .unwrap_or_default();
    if !value.is_empty() {
        *cached = Some((Instant::now(), value.clone()));
    }
    value
}
const LIMITED: &str = "哔哩哔哩暂时限制了本机网络的访问，请稍后再试或登录账号";
fn get(url: &str) -> Result<Value> {
    let mut jar = account::cookie_of("bili");
    for part in visitor().split("; ").filter_map(|p| p.split_once('=')) {
        if !jar.iter().any(|(k, _)| k == part.0) {
            jar.push((part.0.into(), part.1.into()));
        }
    }
    let line = jar.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
    let cookie = if line.is_empty() { String::new() } else { format!("Cookie: {line}\r\n") };
    let r = net::exchange(url, "GET", &format!("User-Agent: {AGENT}\r\nReferer: {REFERER}\r\n{cookie}"), &[], LIMIT)?;
    if r.status == 412 {
        return Err(LIMITED.into());
    }
    let v = r.json()?;
    // An "ok" answer that only holds a captcha ticket. The site wants a person here, so stop.
    if !v["data"]["v_voucher"].is_null() {
        return Err(LIMITED.into());
    }
    Ok(v)
}
fn api(path: &str, query: &str) -> Result<Value> {
    checked(&get(&format!("{API}{path}?{query}"))?)
}

/// Public parameter signature of the site ("WBI").
fn sign(params: &[(&str, String)], key: &str, time: u64) -> String {
    let mut all = params.iter().map(|(k, v)| (*k, v.replace(['!', '\'', '(', ')', '*'], ""))).collect::<Vec<_>>();
    all.push(("wts", time.to_string()));
    all.sort();
    let query = all.iter().map(|(k, v)| format!("{k}={}", net::encode(v))).collect::<Vec<_>>().join("&");
    let hash = md5_hex(format!("{query}{key}").as_bytes());
    format!("{query}&w_rid={hash}")
}
fn signed(path: &str, params: &[(&str, String)]) -> Result<Value> {
    const ORDER: [usize; 32] = [
        46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19, 29, 28, 14, 39, 12, 38, 41, 13,
    ];
    static KEY: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let cached = KEY.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let key = match cached.filter(|(t, _)| t.elapsed() < Duration::from_secs(3600)) {
        Some((_, key)) => key,
        None => {
            // Answers -101 for visitors, but still carries the keys.
            let v = get(&format!("{API}/x/web-interface/nav"))?;
            let stem = |k: &str| {
                let url = v["data"]["wbi_img"][k].as_str().unwrap_or_default();
                url.rsplit('/').next().and_then(|n| n.split('.').next()).unwrap_or_default().to_owned()
            };
            let raw = (stem("img_url") + &stem("sub_url")).into_bytes();
            let key = ORDER.iter().filter_map(|i| raw.get(*i).map(|b| *b as char)).collect::<String>();
            if key.len() != 32 {
                return Err("哔哩哔哩暂未返回访问签名".into());
            }
            *KEY.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), key.clone()));
            key
        }
    };
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    api(path, &sign(params, &key, time))
}

fn picture(v: &Value) -> String {
    let raw = v.as_str().unwrap_or_default();
    if raw.starts_with("//") { format!("https:{raw}") } else { net::secure(raw) }
}
fn seconds(v: &Value) -> u64 {
    catalog::number(v).unwrap_or_else(|| {
        v.as_str().unwrap_or_default().split(':').fold(0, |sum, part| sum * 60 + part.trim().parse::<u64>().unwrap_or_default())
    })
}
struct Page {
    number: u64,
    cid: u64,
    name: String,
    length: u64,
}
fn song(v: &Value, owner: &str, album: &str, page: Option<&Page>) -> Option<Song> {
    let video = v["bvid"].as_str().filter(|s| !s.is_empty())?;
    let title = plain(&string(&v["title"]));
    let number = page.map_or(1, |p| p.number);
    let id = if number > 1 { format!("{video}_p{number}") } else { video.to_owned() };
    let name = page.map(|p| plain(&p.name)).filter(|s| !s.is_empty()).unwrap_or_else(|| title.clone());
    let cid = page.map(|p| p.cid).or_else(|| catalog::number(&v["cid"])).unwrap_or_default();
    Song::from_info(json!({
        "id": format!("bili_{id}"), "source": "bili", "name": name,
        "singer": if owner.is_empty() { "未知UP主" } else { owner },
        "interval": catalog::clock(page.map_or_else(|| seconds(&v["duration"]), |p| p.length)),
        "meta": {"songId":id,"songmid":id,"albumName":if album.is_empty() {"Bilibili"} else {album},"albumId":"","picUrl":picture(&v["pic"]),
            "qualitys":[{"type":"128k","size":null}],"_qualitys":{"128k":{"size":null}},
            "platformData":{"bvid":video,"aid":v["aid"],"cid":cid,"page":number,"upName":owner,"videoTitle":title}}
    }))
    .ok()
}
fn plain(text: &str) -> String {
    let mut inside = false;
    text.chars()
        .filter(|c| {
            let keep = !inside && *c != '<';
            inside = if *c == '<' { true } else { inside && *c != '>' };
            keep
        })
        .collect::<String>()
        .trim()
        .to_owned()
}
fn pages(view: &Value) -> Vec<Page> {
    view["pages"]
        .as_array()
        .into_iter()
        .flatten()
        .take(200)
        .map(|p| Page {
            number: catalog::number(&p["page"]).unwrap_or(1),
            cid: catalog::number(&p["cid"]).unwrap_or_default(),
            name: string(&p["part"]),
            length: catalog::number(&p["duration"]).unwrap_or_default(),
        })
        .collect()
}
fn view(video: &str) -> Result<Value> {
    let key = if video.len() > 2 && video[..2].eq_ignore_ascii_case("av") { format!("aid={}", net::encode(&video[2..])) } else { format!("bvid={}", net::encode(video)) };
    api("/x/web-interface/view", &key)
}
/// Runs a few requests at a time; more would trigger the rate limit.
fn parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let mut out = Vec::with_capacity(items.len());
    for part in items.chunks(5) {
        out.extend(std::thread::scope(|scope| {
            part.iter().map(|item| scope.spawn(|| work(item))).collect::<Vec<_>>().into_iter().filter_map(|h| h.join().ok()).collect::<Vec<_>>()
        }));
    }
    out
}
/// Videos as songs, in order; deleted ones are left out.
pub(crate) fn details(videos: &[String]) -> Vec<Song> {
    parallel(videos, |video| {
        let v = view(video).ok()?;
        song(&v, v["owner"]["name"].as_str().unwrap_or_default(), v["tname"].as_str().unwrap_or_default(), None)
    })
    .into_iter()
    .flatten()
    .collect()
}

pub(crate) fn find(text: &str, page: u64) -> Result<catalog::Page<Song>> {
    let params = [
        ("search_type", "video".to_owned()),
        ("keyword", text.to_owned()),
        ("page", page.to_string()),
        ("page_size", "30".to_owned()),
        ("order", "totalrank".to_owned()),
    ];
    let v = signed("/x/web-interface/wbi/search/type", &params)?;
    let rows = v["result"].as_array().cloned().unwrap_or_default();
    // Collections become one song per part.
    let songs = parallel(&rows, |row| {
        let (owner, album) = (string(&row["author"]), string(&row["typename"]));
        let title = string(&row["title"]);
        let many = row["episode_count_text"].as_str().is_some_and(|s| !s.is_empty()) || ["合集", "全集", "分P", "分p", "多P", "多p"].iter().any(|s| title.contains(s));
        let parts = if many { row["bvid"].as_str().and_then(|id| view(id).ok()).map(|v| pages(&v)).unwrap_or_default() } else { Vec::new() };
        if parts.len() > 1 {
            parts.iter().filter_map(|p| song(row, &owner, &album, Some(p))).collect()
        } else {
            song(row, &owner, &album, None).into_iter().collect::<Vec<_>>()
        }
    })
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    Ok(catalog::Page { items: songs, total: catalog::number(&v["numResults"]).unwrap_or_default(), note: "" })
}
pub(crate) fn similar(video: &str) -> Result<Vec<Song>> {
    let v = api("/x/web-interface/archive/related", &format!("bvid={}", net::encode(video)))?;
    Ok(v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| song(r, r["owner"]["name"].as_str().unwrap_or_default(), r["tname"].as_str().unwrap_or_default(), None))
        .take(50)
        .collect())
}

/// `BV…`, `av…`, a video address or a b23.tv short link.
pub fn parse_video(input: &str) -> Option<(String, u64)> {
    let id = |s: &str| {
        let ok = s.len() > 2 && s.is_ascii() && s[2..].bytes().all(|b| b.is_ascii_alphanumeric());
        let kind = s.get(..2)?.to_ascii_lowercase();
        (ok && (kind == "bv" || kind == "av" && s[2..].bytes().all(|b| b.is_ascii_digit())))
            .then(|| if kind == "av" { format!("av{}", &s[2..]) } else { format!("BV{}", &s[2..]) })
    };
    let input = input.trim();
    if let Some(video) = id(input) {
        return Some((video, 1));
    }
    let raw = input.split_once("://").map_or(input, |v| v.1);
    let (host, rest) = raw.split_once('/')?;
    if !["bilibili.com", "www.bilibili.com", "m.bilibili.com", "b23.tv"].contains(&host.to_ascii_lowercase().as_str()) {
        return None;
    }
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let page = query.split('&').find_map(|p| p.strip_prefix("p=")?.parse().ok()).filter(|n| *n > 0).unwrap_or(1);
    let name = path.strip_prefix("video/").unwrap_or(path).trim_end_matches('/');
    id(name).map(|v| (v, page))
}
/// Every part of a video address, or only the part the address names.
pub fn open_video(input: &str) -> Result<Vec<Song>> {
    let mut target = parse_video(input);
    if target.is_none() && input.contains("b23.tv/") {
        let url = net::secure(input.trim());
        let url = if url.contains("://") { url } else { format!("https://{url}") };
        let reply = net::exchange(&url, "GET", &format!("User-Agent: {AGENT}\r\n"), &[], LIMIT)?;
        target = parse_video(&reply.location);
    }
    let (video, page) = target.ok_or("无法识别哔哩哔哩视频地址")?;
    let v = view(&video)?;
    let (owner, album) = (string(&v["owner"]["name"]), string(&v["tname"]));
    let parts = pages(&v);
    let songs = if parts.len() > 1 {
        parts.iter().filter(|p| page == 1 || p.number == page).filter_map(|p| song(&v, &owner, &album, Some(p))).collect()
    } else {
        song(&v, &owner, &album, None).into_iter().collect::<Vec<_>>()
    };
    if songs.is_empty() {
        return Err("哔哩哔哩视频不存在或无法访问".into());
    }
    Ok(songs)
}

fn stream(info: &Value, quality: u32) -> Result<Value> {
    let data = &info["meta"]["platformData"];
    let id = info["meta"]["songId"].as_str().unwrap_or_default();
    let (base, part) = id.split_once("_p").map_or((id, 1), |(a, b)| (a, b.parse().unwrap_or(1)));
    let video = data["bvid"].as_str().unwrap_or(base);
    let page = catalog::number(&data["page"]).unwrap_or(part);
    let ask = |cid: u64, quality: u32| {
        api("/x/player/playurl", &format!("bvid={}&cid={cid}&fnval=4048&fnver=0&fourk=1&qn={quality}", net::encode(video)))
    };
    if let Some(v) = catalog::number(&data["cid"]).filter(|n| *n > 0).and_then(|cid| ask(cid, quality).ok()) {
        return Ok(v);
    }
    // Saved part numbers go stale when a video is replaced.
    let v = view(video)?;
    let cid = pages(&v).iter().find(|p| p.number == page).map(|p| p.cid).or_else(|| catalog::number(&v["cid"])).ok_or("找不到该视频")?;
    ask(cid, quality).or_else(|_| ask(cid, 64))
}
fn addresses(v: &Value) -> Vec<String> {
    let mut list = ["url", "baseUrl", "base_url"].iter().filter_map(|k| v[*k].as_str()).map(str::to_owned).collect::<Vec<_>>();
    for key in ["backupUrl", "backup_url"] {
        list.extend(v[key].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned));
    }
    list.retain(|u| u.starts_with("http"));
    // Peer-to-peer nodes often refuse players; use them last. The servers of Akamai give pieces only, which MPV does not ask for.
    list.sort_by_key(|u| if u.contains(".mcdn.bilivideo.cn") { 2 } else { u8::from(u.contains(".akamaized.net/")) });
    list.dedup();
    list
}
fn rank(quality: &str) -> usize {
    ["master", "atmos_plus", "atmos", "hires", "flac24bit", "flac", "320k", "192k", "128k"].iter().position(|q| *q == quality).unwrap_or(9)
}
fn audio(v: &Value, wanted: &str) -> Option<(String, Vec<String>)> {
    let dash = &v["dash"];
    let mut all = Vec::new();
    // Dolby tracks need a decoder this player does not have.
    for a in dash["audio"].as_array().into_iter().flatten().chain([&dash["flac"]["audio"]]) {
        let quality = match a["id"].as_u64() {
            Some(30280) => "192k",
            Some(30251) => "hires",
            Some(30250) | None => continue,
            _ => "128k",
        };
        let urls = addresses(a);
        if !urls.is_empty() {
            all.push((rank(quality), std::cmp::Reverse(a["bandwidth"].as_u64().unwrap_or_default()), quality, urls));
        }
    }
    all.sort();
    let at = all.iter().position(|a| a.0 >= rank(wanted)).unwrap_or(all.len().checked_sub(1)?);
    all.into_iter().nth(at).map(|a| (a.2.to_owned(), a.3))
}
/// Address of the best audio up to the preferred quality.
/// Where the sound is, the best place first. Never empty.
pub(crate) fn audio_urls(info: &Value) -> Result<Vec<String>> {
    let v = stream(info, 64)?;
    Ok(audio(&v, &lx_source::preferred_quality()).ok_or("该视频没有可用的音频流")?.1)
}
/// Why a media server refused, in words the listener can act on.
pub(crate) fn refusal(status: u16) -> String {
    match status {
        412 => LIMITED.into(),
        403 | 567 => format!("哔哩哔哩的服务器拒绝了请求（HTTP {status}），请稍后再试或登录账号"),
        _ => format!("音频服务器返回 HTTP {status}"),
    }
}
/// What the media servers insist on, if `url` is one of theirs.
pub fn media_headers(url: &str) -> Option<String> {
    let host = net::address(url).ok()?.0.to_ascii_lowercase();
    [".bilivideo.com", ".bilivideo.cn", ".akamaized.net", ".hdslb.com"]
        .iter()
        .any(|s| host.ends_with(s))
        .then(|| format!("User-Agent: {AGENT}\r\nReferer: {REFERER}\r\n"))
}

pub struct Video {
    pub quality: String,
    /// Where the picture and the sound are, the best place first. No sound of its own when the picture has it.
    pub video: Vec<String>,
    pub audio: Vec<String>,
    /// Every quality this account may watch, best first.
    pub qualities: Vec<String>,
}
const VIDEO: [(u32, &str); 9] = [
    (127, "8K"), (120, "4K"), (116, "1080p60"), (112, "1080p+"), (80, "1080p"), (74, "720p60"), (64, "720p"), (32, "480p"), (16, "360p"),
];
/// Picture and sound of a song's video, at most `wanted`; empty means the best one offered.
/// Browsers do not know every coding, so for a page the one that all of them know comes first.
pub fn video(song: &Song, wanted: &str, page: bool) -> Result<Video> {
    let info = song.info()?;
    if info["source"] != "bili" {
        return Err("该歌曲没有视频".into());
    }
    let ceiling = VIDEO.iter().position(|q| q.1 == wanted).unwrap_or(0);
    let v = stream(&info, if wanted.is_empty() { 80 } else { VIDEO[ceiling].0 })?;
    let sound = audio(&v, &lx_source::preferred_quality()).map(|a| a.1).unwrap_or_default();
    let mut all = Vec::new();
    for row in v["dash"]["video"].as_array().into_iter().flatten() {
        let Some(at) = VIDEO.iter().position(|q| Some(q.0 as u64) == row["id"].as_u64()) else { continue };
        let urls = addresses(row);
        if !urls.is_empty() {
            // 7 is H.264, 12 H.265, 13 AV1.
            let coding = if page { row["codecid"].as_u64().unwrap_or(99) } else { 0 };
            all.push((at, (coding, std::cmp::Reverse(row["bandwidth"].as_u64().unwrap_or_default())), urls));
        }
    }
    if all.is_empty() {
        // Old uploads come as one file with sound.
        let urls = v["durl"].as_array().and_then(|l| l.first()).map(addresses).unwrap_or_default();
        if urls.is_empty() {
            return Err("该视频没有可用的视频流".into());
        }
        let quality = VIDEO.iter().find(|q| Some(q.0 as u64) == v["quality"].as_u64()).map_or("480p", |q| q.1).to_owned();
        return Ok(Video { qualities: vec![quality.clone()], quality, video: urls, audio: Vec::new() });
    }
    all.sort();
    let mut qualities = all.iter().map(|a| VIDEO[a.0].1.to_owned()).collect::<Vec<_>>();
    qualities.dedup();
    let best = all.iter().find(|a| a.0 >= ceiling).unwrap_or(&all[all.len() - 1]);
    Ok(Video { quality: VIDEO[best.0].1.into(), video: best.2.clone(), audio: sound, qualities })
}

/// `《song》- singer` in a video title.
fn hint(title: &str) -> Option<(String, String)> {
    let (_, rest) = title.split_once('《')?;
    let (name, rest) = rest.split_once('》')?;
    let rest = rest.trim_start().trim_start_matches(['-', '–', '—', '~']).trim_start();
    let singer = rest.split(['-', '–', '—', '~', '【', '】', '“', '”', '"', '\'']).next()?.trim();
    (!name.trim().is_empty() && (1..=30).contains(&singer.chars().count())).then(|| (name.trim().into(), singer.into()))
}
/// Subtitles, otherwise the lyrics of the song the title names on NetEase.
pub(crate) fn lyrics(info: &Value) -> Result<[String; 4]> {
    let data = &info["meta"]["platformData"];
    let video = data["bvid"].as_str().unwrap_or_default();
    let subtitles = || -> Result<String> {
        let mut cid = catalog::number(&data["cid"]).unwrap_or_default();
        if cid == 0 {
            cid = catalog::number(&view(video)?["cid"]).ok_or("找不到该视频")?;
        }
        let v = signed("/x/player/wbi/v2", &[("bvid", video.to_owned()), ("cid", cid.to_string())])?;
        let list = v["subtitle"]["subtitles"].as_array().cloned().unwrap_or_default();
        let best = list.iter().find(|s| s["lan"].as_str().is_some_and(|l| l.starts_with("zh"))).or(list.first()).ok_or("没有字幕")?;
        let body = get(&picture(&best["subtitle_url"]))?;
        Ok(body["body"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|line| {
                let from = line["from"].as_f64().unwrap_or_default().max(0.);
                format!("[{:02}:{:05.2}]{}\n", (from / 60.) as u64, from % 60., line["content"].as_str().unwrap_or_default().replace('\n', " "))
            })
            .collect())
    };
    if let Ok(text) = subtitles() {
        if !text.is_empty() {
            return Ok([text, String::new(), String::new(), String::new()]);
        }
    }
    let title = data["videoTitle"].as_str().or(info["name"].as_str()).unwrap_or_default();
    let (name, singer) = hint(title).ok_or("暂无同步歌词")?;
    let length = seconds(&info["interval"]);
    let crate::online::Response::Songs(_, songs, _) = catalog::search(&format!("{name} {singer}"), "wy").run()? else {
        return Err("暂无同步歌词".into());
    };
    let like = |a: &str, b: &str| a.contains(b) || b.contains(a);
    let song = songs
        .iter()
        .find(|s| {
            let other = seconds(&s.length.as_str().into());
            like(&s.name, &name) && like(&s.artist, &singer) && (length == 0 || other == 0 || other.abs_diff(length) < 8)
        })
        .ok_or("暂无同步歌词")?;
    crate::lyrics::netease(catalog::number(&song.info()?["meta"]["songId"]).ok_or("暂无同步歌词")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses_titles_and_signature() {
        assert_eq!(parse_video("https://www.bilibili.com/video/BV1xx411c7mD/?p=3&x=1"), Some(("BV1xx411c7mD".into(), 3)));
        assert_eq!(parse_video("av170001"), Some(("av170001".into(), 1)));
        assert_eq!(parse_video("https://example.com/video/BV1xx411c7mD"), None);
        assert_eq!(parse_video("https://b23.tv/abc"), None);
        assert_eq!(hint("【4K】《晴天》- 周杰伦【MV】"), Some(("晴天".into(), "周杰伦".into())));
        assert_eq!(hint("普通视频"), None);
        assert_eq!(plain("a<em class=\"x\">b</em>c"), "abc");
        // Example from the public description of the signature.
        let params = [("foo", "114".to_owned()), ("bar", "514".to_owned()), ("zab", "1919810".to_owned())];
        assert_eq!(
            sign(&params, "ea1db124af3c7062474693fa704f4ff8", 1702204169),
            "bar=514&foo=114&wts=1702204169&zab=1919810&w_rid=8f6f2b5b3d485fe1886cec6a0be8c5d4"
        );
    }
    #[test]
    fn picks_audio_within_the_preference() {
        let v = json!({"dash":{"audio":[{"id":30216,"bandwidth":60,"baseUrl":"https://a/1"},{"id":30280,"bandwidth":190,"baseUrl":"https://x.mcdn.bilivideo.cn/2","backupUrl":["https://b/2"]}],
            "flac":{"audio":{"id":30251,"bandwidth":900,"base_url":"https://a/3"}}}});
        assert_eq!(audio(&v, "hires").unwrap().1, ["https://a/3"]);
        assert_eq!(audio(&v, "320k").unwrap().1[0], "https://b/2");
        assert_eq!(audio(&v, "128k").unwrap().1, ["https://a/1"]);
        assert!(audio(&json!({}), "128k").is_none());
        // MPV gets everything from the first of these, but nothing from the second.
        let v = json!({"dash":{"audio":[{"id":30280,"bandwidth":190,"baseUrl":"https://upos-hz.akamaized.net/1","backupUrl":["https://upos-sz.bilivideo.com/2"]}]}});
        assert_eq!(audio(&v, "320k").unwrap().1, ["https://upos-sz.bilivideo.com/2", "https://upos-hz.akamaized.net/1"]);
    }
    #[test]
    #[ignore = "contacts Bilibili"]
    fn finds_and_plays_a_video() {
        let songs = find("周杰伦 晴天", 1).unwrap().items;
        println!("{} songs, first {} - {} {}", songs.len(), songs[0].name, songs[0].artist, songs[0].length);
        let info = songs[0].info().unwrap();
        let url = audio_urls(&info).unwrap().remove(0);
        assert!(media_headers(&url).is_some(), "{url}");
        let mv = video(&songs[0], "", false).unwrap();
        println!("video {} of {:?}, separate sound {}", mv.quality, mv.qualities, !mv.audio.is_empty());
        println!("lyrics {:?}", lyrics(&info).map(|t| t[0].chars().take(80).collect::<String>()));
    }
}
