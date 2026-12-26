//! NetEase Cloud Music.
use super::*;
use crate::process;
use serde_json::json;

const BASE: &str = "https://music.163.com";
const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
const DESKTOP: &str = "NeteaseMusic/9.1.65.240927161425 CFNetwork/1496.0.7 Darwin/23.5.0";

fn visitor() -> Result<Cookies> {
    let id = process::hex(&process::random_bytes::<16>()?);
    Ok([
        ("__remember_me", "true".into()),
        ("_ntes_nnid", format!("{id},{}", now())),
        ("_ntes_nuid", id),
        ("deviceId", process::hex(&process::random_bytes::<26>()?).to_uppercase()),
        ("os", "pc".into()),
        ("osver", "Microsoft-Windows-10-Professional-build-19045-64bit".into()),
        ("appver", "3.1.17.204416".into()),
        ("channel", "netease".into()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect())
}

fn checked(reply: &net::Reply, fallback: &str) -> Result<Value> {
    let v = reply.json()?;
    if reply.status == 200 && v["code"] == 200 {
        return Ok(v);
    }
    let message = first(&v, &["message", "msg"]);
    if v["code"] == 301 {
        return Err("网易云登录已失效，请重新登录".into());
    }
    Err(if message.is_empty() { format!("{fallback}（HTTP {}，code {}）", reply.status, v["code"]) } else { message }.into())
}
pub(super) fn weapi(path: &str, data: &Value, jar: &Cookies, fallback: &str) -> Result<Value> {
    let head = headers(AGENT, "https://music.163.com/", jar) + FORM;
    checked(&net::exchange(&format!("{BASE}{path}"), "POST", &head, crypto::weapi(data)?.as_bytes(), LIMIT)?, fallback)
}

fn eapi(path: &str, mut data: Value, jar: &Cookies) -> Result<net::Reply> {
    let or = |key: &str, other: &str| jar.get(key).cloned().unwrap_or_else(|| other.into());
    let mut head: Cookies = [
        ("osver", or("osver", "Microsoft-Windows-10-Professional-build-19045-64bit")),
        ("deviceId", or("deviceId", "")),
        ("os", or("os", "pc")),
        ("appver", or("appver", "3.1.17.204416")),
        ("versioncode", or("versioncode", "140")),
        ("mobilename", String::new()),
        ("buildver", (now() / 1000).to_string()),
        ("resolution", "1920x1080".into()),
        ("__csrf", or("__csrf", "")),
        ("channel", or("channel", "netease")),
        ("requestId", format!("{}_{:04}", now(), now() % 1000)),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    for key in ["MUSIC_U", "MUSIC_A"] {
        if let Some(v) = jar.get(key) {
            head.insert(key.into(), v.clone());
        }
    }
    data["e_r"] = false.into();
    data["header"] = serde_json::to_value(&head)?;
    let encoded = head.iter().map(|(k, v)| (net::encode(k), net::encode(v))).collect();
    let url = format!("https://interface.music.163.com{}", path.replacen("/api", "/eapi", 1));
    let lines = format!("User-Agent: {DESKTOP}\r\n{}{FORM}", cookie_line(&encoded));
    net::exchange(&url, "POST", &lines, crypto::eapi(path, &data).as_bytes(), LIMIT)
}

pub(super) fn login(jar: Cookies) -> Result<Login> {
    if !jar.contains_key("MUSIC_U") && !jar.contains_key("MUSIC_A") {
        return Err("Cookie 中缺少 MUSIC_U 或 MUSIC_A".into());
    }
    let reply = net::exchange(&format!("{BASE}/api/nuser/account/get"), "GET", &headers(AGENT, "https://music.163.com/", &jar), &[], LIMIT)?;
    let v = checked(&reply, "登录失败，请检查 Cookie 是否有效")?;
    let user = text(&v["profile"]["userId"]);
    if user.is_empty() {
        return Err("登录失败，请检查 Cookie 是否有效".into());
    }
    Ok(Login {
        account: Account {
            id: format!("wy_{user}"),
            source: "wy".into(),
            nickname: text(&v["profile"]["nickname"]),
            avatar: net::secure(&text(&v["profile"]["avatarUrl"])),
        },
        session: Session { cookies: jar, user, ..Default::default() },
    })
}

struct Qr {
    key: String,
    jar: Cookies,
}
pub(super) fn scan() -> Result<Box<dyn Scan>> {
    let mut jar = visitor()?;
    let reply = eapi("/api/login/qrcode/unikey", json!({"type":3}), &jar)?;
    let v = checked(&reply, "获取二维码失败")?;
    let key = [&v["data"]["unikey"], &v["unikey"]].into_iter().map(text).find(|s| !s.is_empty()).ok_or("获取二维码失败")?;
    jar.extend(received(&reply.cookies));
    Ok(Box::new(Qr { key, jar }))
}
impl Scan for Qr {
    fn code(&self) -> Code {
        Code::Text(format!("{BASE}/login?codekey={}", self.key))
    }
    fn poll(&mut self) -> Result<Step> {
        let reply = eapi("/api/login/qrcode/client/login", json!({"key":self.key,"type":3}), &self.jar)?;
        let v = reply.json()?;
        Ok(match v["code"].as_i64() {
            Some(801) => Step::Waiting,
            Some(802) => Step::Scanned,
            Some(800) => Step::Expired,
            Some(803) => {
                let mut jar = self.jar.clone();
                jar.extend(received(&reply.cookies));
                jar.extend(cookies(&text(&v["cookie"])));
                Step::Done(Box::new(login(jar)?))
            }
            code => {
                let message = first(&v, &["message", "msg"]);
                Step::Failed(if message.is_empty() { format!("登录失败（code {}）", code.unwrap_or_default()) } else { message })
            }
        })
    }
}

pub(super) fn playlists(s: &Session) -> Result<Vec<Playlist>> {
    let v = weapi("/weapi/user/playlist", &json!({"uid":s.user,"limit":1000,"offset":0}), &s.cookies, "获取用户歌单失败")?;
    Ok(v["playlist"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| Playlist {
            id: text(&p["id"]),
            dir: String::new(),
            name: text(&p["name"]),
            author: text(&p["creator"]["nickname"]),
            cover: net::secure(&text(&p["coverImgUrl"])),
            count: count(&p["trackCount"]),
            editable: text(&p["creator"]["userId"]) == s.user,
        })
        .collect())
}

/// Details in the order asked for. Songs that are gone are left out.
pub(super) fn details(ids: &[String], jar: &Cookies) -> Result<Vec<Song>> {
    let mut found = BTreeMap::new();
    for part in ids.chunks(500) {
        let c = part.iter().map(|id| format!("{{\"id\":{id}}}")).collect::<Vec<_>>().join(",");
        let v = weapi(
            "/weapi/v3/song/detail",
            &json!({"c":format!("[{c}]"),"ids":format!("[{}]", part.join(","))}),
            jar,
            "获取歌曲详情失败",
        )?;
        for row in v["songs"].as_array().into_iter().flatten() {
            let mut row = row.clone();
            // Uploaded to the user's cloud disk: the names are kept apart.
            if row["pc"].is_object() {
                let pc = row["pc"].take();
                row["name"] = first(&pc, &["sn"]).into();
                row["ar"] = json!([{"name":text(&pc["ar"])}]);
                row["al"]["name"] = text(&pc["alb"]).into();
            }
            let id = text(&row["id"]);
            if let Some(song) = catalog::wy(&row).filter(|s| !s.name.trim().is_empty()) {
                found.insert(id, song);
            }
        }
    }
    Ok(ids.iter().filter_map(|id| tagged(found.remove(id)?, id)).collect())
}
fn numeric(ids: Vec<String>) -> Vec<String> {
    ids.into_iter().filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).collect()
}
/// The numbers of all songs of a playlist. NetEase closed the address the original asks, so there are
/// two that take turns.
fn members(id: &str, jar: &Cookies) -> Result<Vec<String>> {
    const TROUBLE: &str = "获取歌单歌曲失败";
    // The songs themselves are asked for later; one row is the least that is sent along.
    let ask = json!({"id":id,"n":1,"s":0});
    let v = weapi("/weapi/v6/playlist/detail", &ask, jar, TROUBLE)
        .or_else(|first| checked(&eapi("/api/v6/playlist/detail", ask.clone(), jar)?, TROUBLE).map_err(|_| first))?;
    Ok(v["playlist"]["trackIds"].as_array().into_iter().flatten().map(|t| text(&t["id"])).collect())
}
pub(super) fn tracks(s: &Session, id: &str) -> Result<Vec<Song>> {
    details(&numeric(members(id, &s.cookies)?), &s.cookies)
}
pub(super) fn daily(s: &Session) -> Result<Vec<Song>> {
    let v = weapi("/weapi/v3/discovery/recommend/songs", &json!({}), &s.cookies, "获取每日推荐失败")?;
    let ids = v["data"]["dailySongs"].as_array().into_iter().flatten().map(|t| text(&t["id"])).collect();
    details(&numeric(ids), &s.cookies)
}
pub(super) fn change(s: &Session, id: &str, songs: &[Song], add: bool) -> Result<()> {
    let ids = songs
        .iter()
        .map(|song| Ok(text(&meta(song, "wy")?["songId"])))
        .collect::<Result<Vec<_>>>()?;
    let data = json!({"op":if add {"add"} else {"del"},"pid":id,"trackIds":serde_json::to_string(&ids)?,"imme":"true"});
    weapi("/weapi/playlist/manipulate/tracks", &data, &s.cookies, if add { "添加歌曲失败" } else { "删除歌曲失败" })?;
    Ok(())
}
pub(super) fn similar(id: &str) -> Result<Vec<Song>> {
    let jar = session("wy").map_or_else(visitor, |s| Ok(s.cookies))?;
    let v = weapi("/weapi/v1/discovery/simiSong", &json!({"songid":id,"limit":50,"offset":0}), &jar, "获取相似歌曲失败")?;
    Ok(v["songs"].as_array().into_iter().flatten().filter_map(catalog::wy).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "contacts NetEase"]
    fn public_playlists_open() {
        let jar = visitor().unwrap();
        for (id, least) in [("3778678", 150), ("397398135", 140), ("19723756", 90)] {
            let ids = numeric(members(id, &jar).unwrap());
            let songs = details(&ids, &jar).unwrap();
            println!("{id}: {} numbers, {} songs, {} covers", ids.len(), songs.len(), songs.iter().filter(|s| s.info().unwrap()["meta"]["picUrl"].as_str().is_some_and(|u| u.starts_with("http"))).count());
            assert!(songs.len() >= least);
        }
    }
    #[test]
    #[ignore = "contacts NetEase"]
    fn public_details_keep_the_order() {
        let ids = ["186016", "1", "347230"].map(String::from);
        let songs = details(&ids, &Cookies::new()).unwrap();
        println!("{:?}", songs.iter().map(|s| &s.name).collect::<Vec<_>>());
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[1].info().unwrap()["meta"]["accountTrackId"], "347230");
    }
}
