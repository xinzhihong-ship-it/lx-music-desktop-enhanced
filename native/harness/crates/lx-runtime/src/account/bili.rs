//! Bilibili favourites.
use super::*;
use crate::bili as source;

const PASSPORT: &str = "https://passport.bilibili.com/x/passport-login/web/qrcode";

fn api(path: &str, jar: &Cookies) -> Result<Value> {
    let reply = net::exchange(&format!("{}{path}", source::API), "GET", &headers(source::AGENT, source::REFERER, jar), &[], LIMIT)?;
    source::checked(&reply.json()?)
}
pub(super) fn login(jar: Cookies) -> Result<Login> {
    if !jar.contains_key("SESSDATA") {
        return Err("Cookie 中缺少 SESSDATA".into());
    }
    let v = api("/x/web-interface/nav", &jar)?;
    let user = text(&v["mid"]);
    if v["isLogin"] != true || user.is_empty() {
        return Err("登录失败，请检查 Cookie 是否有效".into());
    }
    Ok(Login {
        account: Account {
            id: format!("bili_{user}"),
            source: "bili".into(),
            nickname: text(&v["uname"]),
            avatar: net::secure(&text(&v["face"])),
        },
        session: Session { cookies: jar, user, ..Default::default() },
    })
}

struct Qr {
    url: String,
    key: String,
}
pub(super) fn scan() -> Result<Box<dyn Scan>> {
    let head = headers(source::AGENT, source::REFERER, &Cookies::new());
    let v = source::checked(&net::exchange(&format!("{PASSPORT}/generate"), "GET", &head, &[], LIMIT)?.json()?)?;
    let (url, key) = (text(&v["url"]), text(&v["qrcode_key"]));
    if url.is_empty() || key.is_empty() {
        return Err("获取哔哩哔哩二维码失败".into());
    }
    Ok(Box::new(Qr { url, key }))
}
impl Scan for Qr {
    fn code(&self) -> Code {
        Code::Text(self.url.clone())
    }
    fn poll(&mut self) -> Result<Step> {
        let head = headers(source::AGENT, source::REFERER, &Cookies::new());
        let url = format!("{PASSPORT}/poll?qrcode_key={}", net::encode(&self.key));
        let reply = net::exchange(&url, "GET", &head, &[], LIMIT)?;
        let v = source::checked(&reply.json()?)?;
        Ok(match v["code"].as_i64() {
            Some(86101) => Step::Waiting,
            Some(86090) => Step::Scanned,
            Some(86038) => Step::Expired,
            Some(0) => {
                let mut jar = received(&reply.cookies);
                // The confirmation address repeats the cookies, percent-encoded.
                if let Some((_, query)) = text(&v["url"]).split_once('?') {
                    for (key, value) in cookies(&query.replace('&', ";")) {
                        jar.entry(key).or_insert(value);
                    }
                }
                Step::Done(Box::new(login(jar)?))
            }
            _ => Step::Failed(first(&v, &["message"])),
        })
    }
}

pub(super) fn playlists(s: &Session) -> Result<Vec<Playlist>> {
    let v = api(&format!("/x/v3/fav/folder/created/list-all?up_mid={}", net::encode(&s.user)), &s.cookies)?;
    Ok(v["list"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| Playlist {
            id: text(&p["id"]),
            name: text(&p["title"]),
            author: "哔哩哔哩收藏夹".into(),
            cover: net::secure(&text(&p["cover"])),
            count: count(&p["media_count"]),
            editable: true,
            ..Default::default()
        })
        .collect())
}
pub(super) fn tracks(s: &Session, id: &str) -> Result<Vec<Song>> {
    let mut entries: Vec<(String, String)> = Vec::new();
    for page in 1..=200 {
        let path = format!("/x/v3/fav/resource/list?media_id={}&pn={page}&ps=40&platform=web", net::encode(id));
        let v = api(&path, &s.cookies)?;
        let before = entries.len();
        for media in v["medias"].as_array().into_iter().flatten() {
            let (video, aid) = (text(&media["bvid"]), text(&media["id"]));
            if !video.is_empty() && !aid.is_empty() && !entries.iter().any(|e| e.0 == video) {
                entries.push((video, aid));
            }
        }
        if v["has_more"] != true || entries.len() == before {
            break;
        }
    }
    let videos = entries.iter().map(|e| e.0.clone()).collect::<Vec<_>>();
    let songs = source::details(&videos);
    if songs.is_empty() && !entries.is_empty() {
        return Err("哔哩哔哩暂未返回视频资料，请稍后重试".into());
    }
    Ok(songs
        .into_iter()
        .filter_map(|song| {
            let video = text(&song.info().ok()?["meta"]["platformData"]["bvid"]);
            let entry = entries.iter().find(|e| e.0 == video)?;
            tagged(song, &entry.1)
        })
        .collect())
}
pub(super) fn change(s: &Session, id: &str, songs: &[Song], add: bool) -> Result<()> {
    let csrf = s.cookies.get("bili_jct").ok_or("登录状态缺少 bili_jct，请重新登录")?;
    let head = headers(source::AGENT, source::REFERER, &s.cookies) + FORM;
    for song in songs {
        let m = meta(song, "bili")?;
        let aid = [&m["platformData"]["aid"], &m["accountTrackId"]].into_iter().map(text).find(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()));
        let aid = aid.ok_or_else(|| format!("「{}」缺少视频编号，无法操作收藏夹", song.name))?;
        let body = crypto::form(&[("rid", &aid), ("type", "2"), (if add { "add_media_ids" } else { "del_media_ids" }, id), ("csrf", csrf)]);
        let reply = net::exchange(&format!("{}/x/v3/fav/resource/deal", source::API), "POST", &head, body.as_bytes(), LIMIT)?;
        source::checked(&reply.json()?)?;
    }
    Ok(())
}
