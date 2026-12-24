//! Soda Music: the playlists of the user, only to read. The sign-in is that of its website, by a code
//! for the phone. Songs still play as the public pages offer them: nothing is signed or decrypted here.
use super::*;
use crate::soda as source;
use base64::{engine::general_purpose::STANDARD, Engine};

const NAME: &str = "汽水音乐";
const HOST: &str = "https://api.qishui.com";
const PASSPORT: &str = "passport_jssdk_version=2.4.13&passport_jssdk_type=normal&is_from_ttaccountsdk=1&aid=386088";

fn api(path: &str, jar: &Cookies) -> Result<Value> {
    let reply = net::exchange(&format!("{HOST}/luna/pc/{path}"), "GET", &headers(WEB_UA, HOST, jar), &[], LIMIT)?;
    source::checked(reply.json()?)
}
pub(super) fn login(jar: Cookies) -> Result<Login> {
    if !["sessionid", "sessionid_ss"].iter().any(|k| jar.contains_key(*k)) {
        return Err("Cookie 中缺少 sessionid".into());
    }
    let v = api("me?aid=386088&device_platform=web", &jar)?;
    let me = &v["my_info"];
    let user = text(&me["id"]);
    if user.is_empty() {
        return Err("登录失败，请检查 Cookie 是否有效".into());
    }
    let face = ["medium_avatar_url", "thumb_avatar_url", "larger_avatar_url"].iter().map(|k| text(&me[*k]["urls"][0])).find(|u| !u.is_empty());
    Ok(Login {
        account: Account {
            id: format!("qs_{user}"),
            source: source::ID.into(),
            nickname: Some(first(me, &["nickname", "public_name", "name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| NAME.into()),
            avatar: net::secure(&face.unwrap_or_default()),
        },
        session: Session { cookies: jar, user, ..Default::default() },
    })
}

struct Qr {
    image: Vec<u8>,
    token: String,
    jar: Cookies,
}
pub(super) fn scan() -> Result<Box<dyn Scan>> {
    let url = format!("{HOST}/passport/web/get_qrcode/?{PASSPORT}&next={}&need_logo=false&need_short_url=false&is_new_login=1", net::encode(HOST));
    let reply = net::exchange(&url, "GET", &headers(WEB_UA, HOST, &Cookies::new()), &[], LIMIT)?;
    let data = reply.json()?["data"].take();
    let image = data["qrcode"].as_str().map(|t| t.strip_prefix("data:image/png;base64,").unwrap_or(t)).and_then(|t| STANDARD.decode(t.trim()).ok());
    match (image.filter(|i| !i.is_empty()), text(&data["token"])) {
        (Some(image), token) if !token.is_empty() => Ok(Box::new(Qr { image, token, jar: received(&reply.cookies) })),
        _ => Err("获取汽水音乐二维码失败".into()),
    }
}
/// What an answer about the code means. `true` once the phone has confirmed.
fn state(data: &Value) -> std::result::Result<bool, Step> {
    match data["error_code"].as_i64().unwrap_or(0) {
        0 => {}
        // The site wants a person to pass a check of its own. That is not for a player to go around.
        2046 => return Err(Step::Failed("汽水音乐要求再做一次安全验证，播放器里无法完成。请过一段时间再试".into())),
        code => return Err(Step::Failed(Some(first(data, &["description", "captcha"])).filter(|t| !t.is_empty()).unwrap_or_else(|| format!("汽水音乐登录失败（{code}）")))),
    }
    match text(&data["status"]).as_str() {
        "new" | "1" => Err(Step::Waiting),
        "scanned" | "2" => Err(Step::Scanned),
        "confirmed" | "3" => Ok(true),
        "expired" | "5" => Err(Step::Expired),
        _ => Err(Step::Failed("登录已取消".into())),
    }
}
impl Scan for Qr {
    fn code(&self) -> Code {
        Code::Image(self.image.clone())
    }
    fn poll(&mut self) -> Result<Step> {
        let body = crypto::form(&[("need_logo", "false"), ("need_short_url", "false"), ("is_frontier", "true"), ("token", &self.token), ("is_new_login", "1"), ("next", HOST)]);
        let url = format!("{HOST}/passport/web/check_qrconnect/?{PASSPORT}");
        let reply = net::exchange(&url, "POST", &(headers(WEB_UA, HOST, &self.jar) + FORM), body.as_bytes(), LIMIT)?;
        self.jar.extend(received(&reply.cookies));
        let data = reply.json()?["data"].take();
        Ok(match state(&data) {
            Err(step) => step,
            Ok(_) => {
                self.jar.extend(cookies(&text(&data["session_cookie"])));
                Step::Done(Box::new(login(self.jar.clone())?))
            }
        })
    }
}

/// Playlists stand in a list of their own, or one by one among other things the user keeps.
fn found(v: &Value, user: &str, out: &mut Vec<Playlist>) {
    let rows = ["playlists", "mixed_collections"].iter().filter_map(|k| v[*k].as_array()).flatten();
    for row in rows {
        let p = if row["playlist"].is_object() { &row["playlist"] } else { row };
        let (id, name) = (text(&p["id"]), first(p, &["title", "public_title", "name"]));
        if name.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) || id.is_empty() || out.iter().any(|l| l.id == id) {
            continue;
        }
        let owner = &p["owner"];
        let own = text(&owner["id"]).is_empty() || text(&owner["id"]) == user;
        out.push(Playlist {
            id,
            name,
            author: if own { String::new() } else { first(owner, &["nickname", "public_name"]) },
            cover: source::picture(&p["url_cover"]),
            count: ["count_tracks", "track_count"].iter().map(|k| count(&p[*k])).max().unwrap_or(0),
            ..Default::default()
        });
    }
}
pub(super) fn playlists(s: &Session) -> Result<Vec<Playlist>> {
    let mut out = Vec::new();
    for (i, path) in ["me/playlist", "me/collection/mixed"].iter().enumerate() {
        let mut cursor = String::new();
        for _ in 0..20 {
            let v = match api(&format!("{path}?aid=386088&device_platform=web&count=50&cursor={}", net::encode(&cursor)), &s.cookies) {
                Ok(v) => v,
                // Those of others are a bonus.
                Err(_) if i > 0 => break,
                Err(e) => return Err(e),
            };
            found(&v, &s.user, &mut out);
            let next = text(&v["next_cursor"]);
            if v["has_more"] != true || next.is_empty() || next == cursor {
                break;
            }
            cursor = next;
        }
    }
    Ok(out)
}
pub(super) fn tracks(s: &Session, id: &str) -> Result<Vec<Song>> {
    let id = id.parse().map_err(|_| "歌单编号无效")?;
    Ok(source::list(id, &cookie_line(&s.cookies))?.songs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn answers_about_the_code() {
        let of = |v: Value| match state(&v) {
            Ok(_) => "done".to_owned(),
            Err(Step::Waiting) => "waiting".into(),
            Err(Step::Scanned) => "scanned".into(),
            Err(Step::Expired) => "expired".into(),
            Err(Step::Failed(why)) => why,
            Err(Step::Done(_)) => unreachable!(),
        };
        assert_eq!(["new", "scanned", "confirmed", "expired"].map(|s| of(json!({ "error_code": 0, "status": s }))), ["waiting", "scanned", "done", "expired"]);
        assert!(of(json!({ "error_code": 2046 })).contains("安全验证"));
        assert_eq!(of(json!({ "error_code": 7, "description": "太频繁" })), "太频繁");
    }
    #[test]
    fn lists_of_both_kinds() {
        let mut out = Vec::new();
        found(&json!({ "playlists": [{ "id": "7434803282197954611", "title": "我的", "count_tracks": 12, "owner": { "id": "5", "nickname": "我" }, "url_cover": { "uri": "tos/x", "urls": ["https://p.example/img/"] } }] }), "5", &mut out);
        found(&json!({ "mixed_collections": [{ "item_type": "track", "track": { "id": "1" } }, { "item_type": "playlist", "playlist": { "id": 8, "title": "别人的", "owner": { "id": "6", "nickname": "某" } } }, { "playlist": { "id": "7434803282197954611", "title": "我的" } }] }), "5", &mut out);
        assert_eq!(out.iter().map(|l| (l.id.as_str(), l.name.as_str(), l.author.as_str(), l.count)).collect::<Vec<_>>(), [("7434803282197954611", "我的", "", 12), ("8", "别人的", "某", 0)]);
        assert!(out[0].cover.starts_with("https://p.example/img/tos/x") && !out[0].editable);
    }
}
