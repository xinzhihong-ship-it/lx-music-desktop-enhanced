//! Kugou. Every gateway call carries an MD5 signature over its sorted parameters and body.
use super::*;
use crate::{catalog::md5_hex, process};
use serde_json::json;

const APP: u32 = 1005;
const VERSION: u32 = 20489;
const WEB_KEY: &str = "NVPh5oo715z5DIWAeQlhMDsWXXQV4hwt";
const ANDROID_KEY: &str = "OIlwieks28dk2k092lksi2UIkp";
const AGENT: &str = "Android15-1070-11083-46-0-DiscoveryDRADProtocol-wifi";
const GATEWAY: &str = "https://gateway.kugou.com";

type Params = BTreeMap<&'static str, String>;

fn signed(url: &str, params: &Params, key: &str, body: &str) -> String {
    let plain = params.iter().map(|(k, v)| format!("{k}={v}")).collect::<String>();
    let sign = md5_hex(format!("{key}{plain}{body}{key}").as_bytes());
    let query = params.iter().map(|(k, v)| format!("{k}={}&", net::encode(v))).collect::<String>();
    format!("{url}?{query}signature={sign}")
}
fn device(s: Option<&Session>) -> Result<(String, String)> {
    let get = |k: &str| s.and_then(|s| s.cookies.get(k)).cloned();
    let mid = match get("KUGOU_API_MID").or_else(|| get("mid")) {
        Some(v) => v,
        None => process::hex(&process::random_bytes::<16>()?),
    };
    Ok((mid, get("dfid").unwrap_or_else(|| "-".into())))
}
fn common(mid: &str, dfid: &str) -> Params {
    [
        ("dfid", dfid.to_owned()),
        ("mid", mid.to_owned()),
        ("uuid", "-".into()),
        ("appid", APP.to_string()),
        ("clientver", VERSION.to_string()),
        ("clienttime", (now() / 1000).to_string()),
    ]
    .into()
}
fn lines(params: &Params, router: &str) -> String {
    let get = |k: &str| params.get(k).cloned().unwrap_or_default();
    let mut out = format!(
        "User-Agent: {AGENT}\r\ndfid: {}\r\nmid: {}\r\nclienttime: {}\r\nkg-rc: 1\r\nkg-thash: 5d816a0\r\nkg-rec: 1\r\nkg-rf: B9EDA08A64250DEFFBCADDEE00F8F25F\r\n",
        get("dfid"),
        get("mid"),
        get("clienttime")
    );
    if !router.is_empty() {
        out += &format!("x-router: {router}\r\n");
    }
    out
}
fn member(s: &Session) -> Result<Params> {
    let (mid, dfid) = device(Some(s))?;
    let mut p = common(&mid, &dfid);
    p.insert("userid", s.user.clone());
    p.insert("token", s.token.clone());
    Ok(p)
}
fn reason(v: &Value) -> String {
    first(v, &["error", "errmsg", "msg"])
}
fn post(url: &str, params: &Params, router: &str, body: &str, what: &str) -> Result<Value> {
    let head = lines(params, router) + JSON;
    let reply = net::exchange(&signed(url, params, ANDROID_KEY, body), "POST", &head, body.as_bytes(), LIMIT)?;
    let v = reply.json()?;
    if reply.status != 200 || v["status"] != 1 {
        let why = reason(&v);
        let status = &v["status"];
        return Err(format!("{what}{}（HTTP {}，status {status}）", if why.is_empty() { String::new() } else { format!("：{why}") }, reply.status).into());
    }
    Ok(v)
}

fn finish(user: String, token: String, jar: Cookies, name: &str, avatar: &Value) -> Login {
    let picture = |v: &Value| net::secure(&text(v).replace("{size}", "165"));
    let mut account = Account {
        id: format!("kg_{user}"),
        source: "kg".into(),
        nickname: if name.trim().is_empty() { format!("酷狗用户 {user}") } else { name.trim().into() },
        avatar: picture(avatar),
    };
    let session = Session { cookies: jar, user, token, ..Default::default() };
    if account.avatar.is_empty() {
        if let Ok(rows) = rows(&session) {
            account.avatar = rows
                .iter()
                .map(|r| first(r, &["create_user_pic", "user_avatar", "user_pic"]))
                .find(|s| !s.is_empty())
                .map(|s| picture(&s.into()))
                .unwrap_or_default();
        }
    }
    Login { account, session }
}
pub(super) fn login(jar: Cookies) -> Result<Login> {
    let pick = |keys: [&str; 2]| keys.iter().find_map(|k| jar.get(*k)).filter(|v| !v.is_empty()).cloned();
    let (Some(user), Some(token)) = (pick(["userid", "KugooID"]), pick(["token", "t"])) else {
        return Err("Cookie 中缺少 userid 或 token".into());
    };
    let name = jar.get("nickname").cloned().unwrap_or_default();
    let login = finish(user, token, jar, &name, &Value::Null);
    // The original accepted anything here; an unusable login is better reported right away.
    rows(&login.session)?;
    Ok(login)
}

struct Qr {
    key: String,
    mid: String,
    dfid: String,
}
fn sign_in(path: &str, params: &Params) -> Result<Value> {
    let url = signed(&format!("https://login-user.kugou.com/v2/{path}"), params, WEB_KEY, "");
    net::exchange(&url, "GET", &lines(params, ""), &[], LIMIT)?.json()
}
pub(super) fn scan() -> Result<Box<dyn Scan>> {
    let mid = process::hex(&process::random_bytes::<16>()?);
    let dfid = process::hex(&process::random_bytes::<8>()?);
    let mut p = common(&mid, &dfid);
    p.insert("appid", "1014".into());
    p.insert("type", "1".into());
    p.insert("plat", "4".into());
    p.insert("srcappid", "2919".into());
    p.insert("qrcode_txt", format!("https://h5.kugou.com/apps/loginQRCode/html/index.html?appid={APP}&"));
    let v = sign_in("qrcode", &p)?;
    let key = text(&v["data"]["qrcode"]);
    if v["status"] != 1 || key.is_empty() {
        let why = reason(&v);
        return Err(if why.is_empty() { "获取酷狗二维码失败".into() } else { why }.into());
    }
    Ok(Box::new(Qr { key, mid, dfid }))
}
impl Scan for Qr {
    fn code(&self) -> Code {
        Code::Text(format!("https://h5.kugou.com/apps/loginQRCode/html/index.html?qrcode={}", net::encode(&self.key)))
    }
    fn poll(&mut self) -> Result<Step> {
        let mut p = common(&self.mid, &self.dfid);
        p.insert("plat", "4".into());
        p.insert("srcappid", "2919".into());
        p.insert("qrcode", self.key.clone());
        let v = sign_in("get_userinfo_qrcode", &p)?;
        let data = &v["data"];
        let state = if data["status"].is_null() { &v["status"] } else { &data["status"] };
        Ok(match catalog::number(state) {
            Some(1) => Step::Waiting,
            Some(2) => Step::Scanned,
            Some(0) => Step::Expired,
            Some(4) => {
                let (user, token) = (text(&data["userid"]), text(&data["token"]));
                if user.is_empty() || token.is_empty() {
                    return Ok(Step::Failed("登录成功但未获取到凭证".into()));
                }
                let jar = [("userid", &user), ("token", &token), ("KUGOU_API_MID", &self.mid), ("mid", &self.mid), ("dfid", &self.dfid)]
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v.clone()))
                    .collect();
                let name = first(data, &["nickname", "username"]);
                let avatar = first(data, &["user_pic", "user_avatar", "avatar", "pic"]);
                Step::Done(Box::new(finish(user, token, jar, &name, &avatar.into())))
            }
            _ => Step::Failed(reason(&v)),
        })
    }
}

fn rows(s: &Session) -> Result<Vec<Value>> {
    let mut p = member(s)?;
    p.insert("plat", "1".into());
    let body = json!({"userid":s.user,"token":s.token,"total_ver":979,"type":2,"page":1,"pagesize":1000}).to_string();
    let v = post(&format!("{GATEWAY}/v7/get_all_list"), &p, "cloudlist.service.kugou.com", &body, "获取酷狗歌单失败")?;
    let list = [&v["data"]["info"], &v["data"]["list"], &v["info"]].into_iter().find_map(Value::as_array);
    Ok(list.cloned().unwrap_or_default())
}
pub(super) fn playlists(s: &Session) -> Result<Vec<Playlist>> {
    Ok(rows(s)?
        .iter()
        .map(|p| Playlist {
            id: first(p, &["global_collection_id", "listid", "specialid"]),
            dir: text(&p["listid"]),
            name: first(p, &["listname", "specialname", "name"]),
            author: first(p, &["list_create_username", "nickname", "username"]),
            cover: net::secure(&first(p, &["pic", "img", "imgurl"]).replace("{size}", "240")),
            count: count(&json!(first(p, &["count", "m_count", "songcount", "trackcount"]))),
            editable: !text(&p["listid"]).is_empty(),
        })
        .filter(|p| !p.id.is_empty())
        .collect())
}

fn list_of(v: &Value) -> Vec<Value> {
    for root in [&v["data"], v] {
        if let Some(list) = root.as_array() {
            return list.clone();
        }
        if let Some(list) = ["songs", "info", "list", "files", "data"].iter().find_map(|k| root[*k].as_array()) {
            return list.clone();
        }
    }
    Vec::new()
}
fn hash_of(v: &Value) -> String {
    let own = first(v, &["hash", "Hash", "FileHash", "filehash"]);
    if own.is_empty() { text(&v["audio_info"]["hash"]) } else { own }
}
/// Part of a list by its global id, with a description. Works without an account.
fn public(mut p: Params, id: &str, begin: usize, size: usize) -> Result<Value> {
    for (k, v) in [("area_code", "1"), ("type", "1"), ("mode", "1"), ("personal_switch", "1"), ("module", "CloudMusic"),
        ("extend_fields", "abtags,hot_cmt,popularization"), ("need_sort", "1"), ("need_rd", "0")] {
        p.insert(k, v.into());
    }
    p.insert("begin_idx", begin.to_string());
    p.insert("pagesize", size.to_string());
    p.insert("global_collection_id", id.into());
    let url = signed(&format!("{GATEWAY}/pubsongs/v2/get_other_list_file_nofilt"), &p, ANDROID_KEY, "");
    let v = net::exchange(&url, "GET", &lines(&p, ""), &[], LIMIT)?.json()?;
    if v["status"] != 1 {
        return Err(format!("获取酷狗歌单歌曲失败：{}", reason(&v)).into());
    }
    Ok(v)
}
/// (hash, entry number) of every song in display order.
fn entries(s: &Session, id: &str, dir: &str) -> Result<Vec<(String, String)>> {
    const PAGE: usize = 300;
    let own = dir.parse::<u64>().ok().filter(|n| *n > 0);
    let mut out: Vec<(String, String, Option<i64>)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let (mut begin, mut total) = (0, 0);
    for page in 1..=200 {
        let mut p = member(s)?;
        p.insert("plat", "1".into());
        let v = if let Some(list) = own {
            let body = json!({"listid":list,"userid":s.user,"area_code":1,"show_relate_goods":0,"pagesize":PAGE,
                "allplatform":1,"show_cover":1,"type":0,"token":s.token,"page":page})
            .to_string();
            post(&format!("{GATEWAY}/v4/get_list_all_file"), &p, "cloudlist.service.kugou.com", &body, "获取酷狗歌单歌曲失败")?
        } else {
            public(p, id, begin, PAGE)?
        };
        let songs = list_of(&v);
        let before = seen.len();
        for song in &songs {
            let hash = hash_of(song);
            if hash.is_empty() || !seen.insert(hash.to_lowercase()) {
                continue;
            }
            let sort = ["sort", "list_sort", "listSort"].iter().find_map(|k| text(&song[*k]).parse::<i64>().ok());
            out.push((hash, first(song, &["fileid", "file_id", "FileID"]), sort));
        }
        for root in [&v["data"], &v] {
            for key in ["count", "total", "song_count", "songcount", "total_count"] {
                total = total.max(count(&root[key]) as usize);
            }
        }
        // The server may cap a page, so a short page ends the list only when no total is known.
        if seen.len() == before || (total > 0 && seen.len() >= total) || (total == 0 && songs.len() < PAGE) {
            break;
        }
        begin += songs.len();
    }
    // The display rank of the user's own lists counts down to the newest song.
    if own.is_some() && out.iter().all(|e| e.2.is_some()) {
        out.sort_by_key(|e| e.2);
    }
    Ok(out.into_iter().map(|e| (e.0, e.1)).collect())
}

fn song(info: &Value, requested: &str) -> Option<Song> {
    let audio = &info["audio_info"];
    let hash = if requested.is_empty() { text(&audio["hash"]) } else { requested.to_owned() };
    let (id, name) = (count(&audio["audio_id"]), catalog::string(&info["songname"]));
    if hash.is_empty() || name.is_empty() {
        return None;
    }
    let mut types = Vec::new();
    let mut quality = json!({});
    for (size, key, label) in [("filesize", "hash", "128k"), ("filesize_320", "hash_320", "320k"), ("filesize_flac", "hash_flac", "flac"), ("filesize_high", "hash_high", "hires")] {
        let (bytes, file) = (count(&audio[size]), text(&audio[key]));
        if bytes > 0 && !file.is_empty() {
            let size = catalog::fmt_bytes_mb(bytes);
            types.push(json!({"type":label,"size":size,"hash":file}));
            quality[label] = json!({"size":size,"hash":file});
        }
    }
    Song::from_info(json!({
        "id": format!("{id}_{hash}"), "source": "kg", "name": name,
        "singer": catalog::string(&info["author_name"]), "interval": catalog::clock(count(&audio["timelength"]) / 1000),
        "meta": {"songId":id,"songmid":id.to_string(),"hash":hash,"albumName":catalog::string(&info["album_info"]["album_name"]),
            "albumId":text(&info["album_info"]["album_id"]),"picUrl":picture(info),"qualitys":types,"_qualitys":quality}
    }))
    .ok()
}
fn picture(info: &Value) -> String {
    let album = text(&info["album_info"]["sizable_cover"]);
    let url = if album.is_empty() { text(&info["audio_info"]["trans_param"]["union_cover"]) } else { album };
    net::secure(&url.replace("{size}", "480"))
}
/// What Kugou knows about up to a hundred files, in order.
fn about(hashes: &[&str]) -> Result<Vec<Value>> {
    let body = json!({"area_code":"1","show_privilege":1,"show_album_info":"1","is_publish":"","appid":1005,"clientver":11451,
        "mid":"1","dfid":"-","clienttime":now(),"key":ANDROID_KEY,
        "fields":"album_info,author_name,audio_info,ori_audio_name,base,songname,classification",
        "data":hashes.iter().map(|hash| json!({"hash":hash})).collect::<Vec<_>>()});
    let head = "KG-THash: 13a3164\r\nKG-RC: 1\r\nKG-Fake: 0\r\nKG-RF: 00869891\r\nUser-Agent: Android712-AndroidPhone-11451-376-0-FeeCacheUpdate-wifi\r\nx-router: kmr.service.kugou.com\r\n".to_owned() + JSON;
    let mut v = net::exchange(&format!("{GATEWAY}/v3/album_audio/audio"), "POST", &head, body.to_string().as_bytes(), LIMIT)?.json()?;
    match v["data"].take() {
        Value::Array(rows) => Ok(rows),
        _ => Err("酷狗暂未返回歌曲资料".into()),
    }
}
/// The hashes with the addresses of their covers.
pub(super) fn covers(hashes: &[&str]) -> Result<Vec<(String, String)>> {
    Ok(about(hashes)?.iter().zip(hashes).map(|(row, hash)| ((*hash).to_owned(), picture(&row[0]))).collect())
}
/// Details for `(hash, entry)` pairs, in order.
fn details(entries: &[(String, String)]) -> Result<Vec<Song>> {
    let mut out = Vec::new();
    for part in entries.chunks(100) {
        let rows = about(&part.iter().map(|e| e.0.as_str()).collect::<Vec<_>>())?;
        for (row, (hash, entry)) in rows.iter().zip(part) {
            out.extend(song(&row[0], hash).and_then(|s| tagged(s, entry)));
        }
    }
    Ok(out)
}
pub(super) fn tracks(s: &Session, id: &str, dir: &str) -> Result<Vec<Song>> {
    details(&entries(s, id, dir)?)
}
pub(super) fn daily(s: &Session) -> Result<Vec<Song>> {
    let mut p = member(s)?;
    p.insert("platform", "ios".into());
    let v = post(&format!("{GATEWAY}/everyday_song_recommend"), &p, "everydayrec.service.kugou.com", "", "获取酷狗每日推荐失败")?;
    let list = [&v["data"]["song_list"], &v["data"]["info"], &v["info"], &v["data"]["list"]].into_iter().find_map(Value::as_array).cloned().unwrap_or_default();
    let ids = list.iter().map(|s| (hash_of(s), String::new())).filter(|e| !e.0.is_empty()).collect::<Vec<_>>();
    details(&ids)
}

const PHONE: &str = "User-Agent: Mozilla/5.0 (iPhone; CPU iPhone OS 11_0 like Mac OS X) AppleWebKit/604.1.38 (KHTML, like Gecko) Version/11.0 Mobile/15A372 Safari/604.1\r\n";

/// The useful part of an answer. Kugou names both the error and the content in several ways.
fn content(v: Value) -> Result<Value> {
    let code = ["error_code", "errcode", "err_code"].iter().map(|k| &v[*k]).find(|c| !c.is_null());
    if code.is_some_and(|c| text(c) != "0") {
        return Err(format!("酷狗暂未返回该歌单{}", reason(&v)).into());
    }
    Ok(match (&v["data"], &v["info"]) {
        (Value::Null | Value::Bool(false), Value::Array(_)) => v,
        (Value::Null | Value::Bool(false), info) => info.clone(),
        (data, _) => data.clone(),
    })
}
fn fetch(url: &str, extra: &str) -> Result<Value> {
    content(net::exchange(url, "GET", &format!("{PHONE}{extra}"), &[], LIMIT)?.json()?)
}
fn songs_of(rows: &Value) -> Result<Vec<Song>> {
    let mut seen = std::collections::HashSet::new();
    let ids = rows.as_array().into_iter().flatten().map(|s| (hash_of(s), String::new()));
    let songs = details(&ids.filter(|e| !e.0.is_empty() && seen.insert(e.0.to_lowercase())).collect::<Vec<_>>())?;
    if songs.is_empty() {
        return Err("歌单为空或曲目未公开".into());
    }
    Ok(songs)
}
fn describe(v: &Value, songs: Vec<Song>) -> catalog::Shared {
    catalog::Shared {
        source: "kg".into(),
        name: first(v, &["specialname", "name", "listname"]),
        cover: net::secure(&first(v, &["imgurl", "img", "pic"]).replace("{size}", "240")),
        about: text(&v["intro"]),
        author: first(v, &["nickname", "username", "list_create_username"]),
        plays: count(&v["playcount"]),
        songs,
    }
}
/// A list by its global id.
fn collection(id: &str) -> Result<catalog::Shared> {
    let guest = Session::default();
    let info = public(member(&guest)?, id, 0, 1)?["data"]["list_info"].take();
    let songs = details(&entries(&guest, id, "")?)?;
    if songs.is_empty() {
        return Err("歌单为空或曲目未公开".into());
    }
    Ok(describe(&info, songs))
}
/// The first JSON value after `mark`.
fn embedded(page: &str, mark: &str) -> Option<Value> {
    let at = page.find(mark)? + mark.len();
    serde_json::Deserializer::from_str(page[at..].trim_start_matches([' ', '='])).into_iter().next()?.ok()
}
/// Web pages of lists name the list in one way or another.
fn from_page(page: &str) -> Option<Result<catalog::Shared>> {
    let info = embedded(page, "\"listinfo\":").unwrap_or_default();
    let global = text(&info["global_collection_id"]);
    if !global.is_empty() {
        return Some(collection(&global));
    }
    let number = count(&info["specialid"]);
    if number > 0 {
        return Some(special(number));
    }
    let grab = |mark: &str| catalog::after(page, mark, |c| c.is_ascii_alphanumeric() || c == '_');
    grab("\"global_collection_id\":\"").map(|id| collection(&id))
}
/// A short list id from an address.
fn decoded(gcid: &str) -> Result<catalog::Shared> {
    let page = net::exchange(&format!("https://m.kugou.com/songlist/{gcid}/"), "GET", PHONE, &[], LIMIT)?.body;
    if let Some(list) = from_page(&String::from_utf8_lossy(&page)) {
        return list;
    }
    let p: Params = [("dfid", "-"), ("appid", "1005"), ("mid", "0"), ("clientver", "20109"), ("clienttime", "640612895"), ("uuid", "-")]
        .map(|(k, v)| (k, v.to_owned()))
        .into();
    let body = json!({"ret_info":1,"data":[{"id":gcid,"id_type":2}]}).to_string();
    let head = format!("{PHONE}Referer: https://m.kugou.com/\r\n{JSON}");
    let url = signed("https://t.kugou.com/v1/songlist/batch_decode", &p, ANDROID_KEY, &body);
    let v = content(net::exchange(&url, "POST", &head, body.as_bytes(), LIMIT)?.json()?)?;
    let id = text(&v["list"][0]["global_collection_id"]);
    if id.is_empty() {
        return Err("酷狗无法识别该歌单".into());
    }
    collection(&id)
}
/// The digits or letters people copy from the Kugou app.
fn code(id: &str) -> Result<catalog::Shared> {
    let head = "KG-RC: 1\r\nKG-THash: network_super_call.cpp:3676261689:379\r\n".to_owned() + JSON;
    let ask = |url: &str, data: Value| -> Result<Value> {
        let body = json!({"appid":1001,"clientver":9020,"mid":"21511157a05844bd085308bc76ef3343","clienttime":640612895,
            "key":"36164c4015e704673c588ee202b9ecb8","data":data}).to_string();
        content(net::exchange(url, "POST", &head, body.as_bytes(), LIMIT)?.json()?)
    };
    let v = ask("https://t.kugou.com/command/", json!(id))?;
    let info = &v["info"];
    let global = text(&info["global_collection_id"]);
    if !global.is_empty() {
        return collection(&global);
    }
    if info["type"] == 2 {
        return special(count(&info["id"]));
    }
    let mut list = v["list"].clone();
    if !info["userid"].is_null() {
        let data = json!({"id":info["id"],"type":3,"userid":info["userid"],"collect_type":0,"page":1,"pagesize":info["count"]});
        if let Ok(rows) = ask("https://www2.kugou.kugou.com/apps/kucodeAndShare/app/", data) {
            list = rows;
        }
    }
    Ok(describe(info, songs_of(&list)?))
}
fn special(id: u64) -> Result<catalog::Shared> {
    catalog::kugou_special(id)
}
fn chain(id: &str) -> Result<catalog::Shared> {
    let v = fetch(&format!("https://m.kugou.com/schain/transfer?pagesize=10000&chain={id}&su=1&page=1&n=0.7928855356604456"), "")?;
    if v["list"].is_array() {
        return Ok(describe(&v["info"], songs_of(&v["list"])?));
    }
    let global = text(&v["global_collection_id"]);
    if !global.is_empty() {
        return collection(&global);
    }
    // The pages themselves carry the data.
    let script = |url: &str, mark: &str| -> Option<Value> {
        let page = net::exchange(url, "GET", PHONE, &[], LIMIT).ok()?.body;
        embedded(&String::from_utf8_lossy(&page), mark)
    };
    let info = script(&format!("https://m.kugou.com/share/?chain={id}&id={id}"), "var phpParam").unwrap_or_default();
    let global = text(&info["global_collection_id"]);
    if !global.is_empty() {
        return collection(&global);
    }
    let list = script(&format!("https://www.kugou.com/share/{id}.html"), "var dataFromSmarty").ok_or("无法从该链接找到歌单")?;
    Ok(describe(&info, songs_of(&list)?))
}
/// Albums of songs a member shares from the app.
fn shelf(link: &str) -> Result<catalog::Shared> {
    let query = link.split_once('?').map_or("", |q| q.1);
    let query = query.split('&').filter(|p| !p.starts_with("page=") && !p.starts_with("pagesize=")).collect::<Vec<_>>().join("&");
    let (mut info, mut rows) = (Value::Null, Vec::new());
    for page in 1..=100 {
        let url = format!("https://m3ws.kugou.com/zlist/list?{query}&pagesize=90&page={page}");
        let v = net::exchange(&url, "GET", &format!("{PHONE}Referer: {url}\r\n"), &[], LIMIT)?.json()?;
        if text(&v["errcode"]) != "0" {
            return Err("酷狗暂未返回该歌单".into());
        }
        info = if v["info"][0].is_null() { v["info"]["0"].clone() } else { v["info"][0].clone() };
        let part = v["list"]["info"].as_array().cloned().unwrap_or_default();
        let size = part.len();
        rows.extend(part);
        if size == 0 || rows.len() as u64 >= count(&info["count"]) {
            break;
        }
    }
    Ok(describe(&info, songs_of(&json!(rows))?))
}
/// Blocks. Every form of address and code that Kugou hands out.
pub(super) fn shared(input: &str) -> Result<catalog::Shared> {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let grab = |s: &str, mark: &str| catalog::after(s, mark, |c| c.is_ascii_alphanumeric() || c == '_');
    if let Some(id) = input.strip_prefix("id_").and_then(|s| s.parse().ok()) {
        return special(id);
    }
    if input.starts_with("gcid_") {
        return decoded(input);
    }
    if !input.contains("://") {
        return if !input.is_empty() && input.chars().all(word) { code(input) } else { Err("请输入酷狗歌单链接或酷狗码".into()) };
    }
    let mut link = net::secure(input.split('#').next().unwrap_or_default());
    for _ in 0..4 {
        if let Some(id) = grab(&link, "special/single/").and_then(|s| s.parse().ok()) {
            return special(id);
        }
        if let Some(id) = grab(&link, "global_collection_id=") {
            return collection(&id);
        }
        if let Some(id) = grab(&link, "gcid_") {
            return decoded(&format!("gcid_{id}"));
        }
        if let Some(id) = grab(&link, "chain=") {
            return chain(&id);
        }
        if link.contains("zlist.html") || link.contains("/zlist/list") {
            return shelf(&link);
        }
        let path = link.split('?').next().unwrap_or_default();
        if let Some(id) = path.strip_suffix(".html").filter(|p| !p.ends_with("song")).and_then(|p| p.rsplit('/').next()).filter(|s| s.chars().all(word)) {
            return chain(id);
        }
        if catalog::share_platform(&link) != Some("kg") {
            break;
        }
        let reply = net::exchange(&link, "GET", &format!("{PHONE}Referer: {link}\r\n"), &[], LIMIT)?;
        if reply.location.is_empty() {
            let page = String::from_utf8_lossy(&reply.body);
            if let Some(list) = from_page(&page) {
                return list;
            }
            if let Some(id) = grab(&page, "\"encode_gic\":\"").or_else(|| grab(&page, "\"encode_src_gid\":\"")) {
                return decoded(&id);
            }
            break;
        }
        link = net::secure(&reply.location);
    }
    Err("无法从该链接找到酷狗歌单".into())
}

fn write(s: &Session, url: &str, router: &str, extra: &[(&'static str, String)], body: Value) -> Result<Value> {
    let mut p = member(s)?;
    p.extend(extra.iter().cloned());
    let v = post(&format!("{GATEWAY}{url}"), &p, router, &body.to_string(), "酷狗歌单操作失败")?;
    for root in [&v["data"], &v] {
        for key in ["retCode", "ret_code", "error_code", "err_code"] {
            if !root[key].is_null() && text(&root[key]) != "0" {
                return Err(format!("酷狗歌单操作失败（{key} {}）{}", root[key], reason(root)).into());
            }
        }
    }
    if !v["data"]["status"].is_null() && v["data"]["status"] != 1 {
        return Err(format!("酷狗歌单操作失败{}", reason(&v["data"])).into());
    }
    Ok(v)
}
pub(super) fn change(s: &Session, id: &str, dir: &str, songs: &[Song], add: bool) -> Result<()> {
    if dir.is_empty() {
        return Err("酷狗歌单缺少列表 ID".into());
    }
    let metas = songs.iter().map(|song| meta(song, "kg")).collect::<Result<Vec<_>>>()?;
    let hashes = metas.iter().map(|m| text(&m["hash"]).to_lowercase()).collect::<Vec<_>>();
    if hashes.iter().any(String::is_empty) {
        return Err("部分歌曲缺少酷狗歌曲 Hash".into());
    }
    if add {
        let data = songs.iter().zip(&metas).map(|(song, m)| {
            json!({"number":1,"name":song.name,"hash":m["hash"],"size":0,"sort":0,"timelen":0,"bitrate":0,
                "album_id":count(&m["albumId"]),"mixsongid":count(&m["songId"])})
        });
        let body = json!({"userid":s.user,"token":s.token,"listid":dir,"list_ver":0,"type":0,"slow_upload":1,"scene":"false;null","data":data.collect::<Vec<_>>()});
        let extra = [("last_time", (now() / 1000).to_string()), ("last_area", "gztx".to_owned())];
        match write(s, "/cloudlist.service/v6/add_song", "", &extra, body) {
            Ok(v) => {
                let saved = list_of(&v).iter().map(|r| hash_of(r).to_lowercase()).collect::<Vec<_>>();
                if hashes.iter().all(|h| saved.contains(h)) {
                    return Ok(());
                }
            }
            Err(e) if unclear(&e.to_string()) => {}
            Err(e) => return Err(e),
        }
        return confirm(|| {
            let now = entries(s, id, dir)?;
            Ok(hashes.iter().all(|h| now.iter().any(|e| e.0.eq_ignore_ascii_case(h))))
        });
    }
    let known = metas.iter().map(|m| text(&m["accountTrackId"])).collect::<Vec<_>>();
    let files = if known.iter().all(|v| v.parse::<u64>().is_ok()) {
        known
    } else {
        let now = entries(s, id, dir)?;
        hashes
            .iter()
            .zip(songs)
            .map(|(h, song)| {
                now.iter()
                    .find(|e| e.0.eq_ignore_ascii_case(h) && !e.1.is_empty())
                    .map(|e| e.1.clone())
                    .ok_or_else(|| format!("歌单中找不到「{}」", song.name).into())
            })
            .collect::<Result<Vec<_>>>()?
    };
    let data = files.iter().filter_map(|f| f.parse::<u64>().ok()).map(|n| json!({"fileid":n})).collect::<Vec<_>>();
    let body = json!({"listid":dir,"userid":s.user,"data":data,"type":0,"token":s.token,"list_ver":0});
    match write(s, "/v4/delete_songs", "cloudlist.service.kugou.com", &[], body) {
        // The new song count is the server's commitment for the entries we sent.
        Ok(v) if catalog::number(&v["data"]["count"]).is_some() => return Ok(()),
        Ok(_) => {}
        Err(e) if unclear(&e.to_string()) => {}
        Err(e) => return Err(e),
    }
    confirm(|| Ok(!entries(s, id, dir)?.iter().any(|e| files.contains(&e.1))))
}

fn recommended(v: &Value) -> Option<Song> {
    let hash = first(v, &["hash", "FileHash"]);
    let id = first(v, &["mixsongid", "audio_id", "Audioid", "album_audio_id", "songid"]);
    let name = first(v, &["songname", "official_songname", "SongName", "name"]);
    if hash.is_empty() || name.is_empty() {
        return None;
    }
    let singers = [&v["Singers"], &v["singers"], &v["authors"]].into_iter().find_map(Value::as_array).map(|list| {
        list.iter().map(|s| first(s, &["name", "author_name"])).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("、")
    });
    let singer = singers.filter(|s| !s.is_empty()).unwrap_or_else(|| first(v, &["author_name", "SingerName", "singer"]));
    let seconds = match count(&v["timelength"]) {
        0 => count(&v["Duration"]),
        ms => ms / 1000,
    };
    let mut types = Vec::new();
    let mut quality = json!({});
    for (label, files, sizes) in [
        ("128k", vec!["hash_128", "hash", "FileHash"], vec!["filesize_128", "file_size"]),
        ("320k", vec!["hash_320", "HQFileHash"], vec!["filesize_320"]),
        ("flac", vec!["hash_flac", "sqhash", "SQFileHash"], vec!["filesize_flac"]),
        ("hires", vec!["hash_high", "ResFileHash"], vec!["filesize_high", "ResFileSize"]),
    ] {
        let file = first(v, &files);
        if !file.is_empty() {
            let bytes = first(v, &sizes).parse::<u64>().unwrap_or_default();
            let size = if bytes > 0 { json!(catalog::fmt_bytes_mb(bytes)) } else { Value::Null };
            types.push(json!({"type":label,"size":size,"hash":file}));
            quality[label] = json!({"size":size,"hash":file});
        }
    }
    let key = if id.is_empty() { hash.clone() } else { id };
    Song::from_info(json!({"id":format!("{key}_{hash}"),"source":"kg","name":name,"singer":singer,"interval":catalog::clock(seconds),
        "meta":{"songId":key,"songmid":key,"hash":hash,"albumId":first(v,&["album_id","AlbumID"]),"albumName":first(v,&["album_name","AlbumName"]),
            "picUrl":net::secure(&first(&v["trans_param"], &["union_cover"]).replace("{size}", "480")),"qualitys":types,"_qualitys":quality}}))
    .ok()
}
pub(super) fn similar(hash: &str, id: &str) -> Result<Vec<Song>> {
    let s = session("kg");
    let (mid, dfid) = device(s.as_ref())?;
    let key = |time: u64| md5_hex(format!("{APP}{ANDROID_KEY}{VERSION}{time}").as_bytes());
    let user = s.as_ref().map(|s| s.user.clone()).unwrap_or_default();
    // Similar songs first, the personal radio when there are none.
    let ai = || -> Result<Vec<Value>> {
        let time = now();
        let body = json!({"platform":"ios","clientver":VERSION,"clienttime":time,"userid":user.parse::<u64>().unwrap_or(0),"client_playlist":[],
            "source_type":2,"playlist_ver":2,"area_code":1,"appid":APP,"key":key(time),"mid":mid,"recommend_source":[{"ID":id.parse::<u64>().unwrap_or(0)}]})
        .to_string();
        let head = lines(&common(&mid, &dfid), "songlistairec.kugou.com") + JSON;
        let url = signed(&format!("{GATEWAY}/recommend"), &Params::new(), ANDROID_KEY, &body);
        let v = net::exchange(&url, "POST", &head, body.as_bytes(), LIMIT)?.json()?;
        Ok(v["data"]["song_list"].as_array().cloned().unwrap_or_default())
    };
    let mut out: Vec<Song> = Vec::new();
    let mut collect = |rows: Vec<Value>| {
        for song in rows.iter().filter_map(recommended) {
            if !out.iter().any(|o| o.key() == song.key()) && out.len() < 50 {
                out.push(song)
            }
        }
        out.len()
    };
    if collect(ai().unwrap_or_default()) == 0 {
        for _ in 0..6 {
            let time = now();
            let mut p = common(&mid, &dfid);
            let mut body = json!({"appid":APP,"clienttime":time,"mid":mid,"action":"play","recommend_source_locked":0,"song_pool_id":1,"callerid":0,
                "m_type":1,"platform":"ios","area_code":1,"remain_songcnt":0,"clientver":VERSION,"is_overplay":0,"mode":"normal",
                "fakem":"ca981cfc583a4c37f28d2d49000013c16a0a","key":key(time),"hash":hash,"songid":id,"playtime":0});
            if let Some(s) = &s {
                body["userid"] = s.user.clone().into();
                body["kguid"] = s.user.clone().into();
                body["token"] = s.token.clone().into();
                p.insert("userid", s.user.clone());
                p.insert("token", s.token.clone());
            }
            let v = post(&format!("{GATEWAY}/v2/personal_recommend"), &p, "persnfm.service.kugou.com", &body.to_string(), "酷狗相似歌曲请求失败")?;
            let rows = ["songs", "song_list", "info"].iter().find_map(|k| v["data"][*k].as_array()).cloned().unwrap_or_default();
            if rows.is_empty() || collect(rows) >= 50 {
                break;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signature_covers_sorted_parameters_and_body() {
        let p: Params = [("b", "2 x".to_owned()), ("a", "1".to_owned())].into();
        let url = signed("https://x", &p, "K", "{}");
        assert_eq!(url, format!("https://x?a=1&b=2%20x&signature={}", md5_hex(b"Ka=1b=2 x{}K")));
    }
    #[test]
    #[ignore = "contacts Kugou"]
    fn public_details_keep_the_order() {
        let found = catalog::search("晴天 周杰伦", "kg").run().unwrap();
        let crate::online::Response::Songs(_, songs, _) = found else { panic!() };
        let mut hashes = songs.iter().take(4).map(|s| (text(&s.info().unwrap()["meta"]["hash"]), "7".to_owned())).collect::<Vec<_>>();
        hashes.reverse();
        let songs = details(&hashes).unwrap();
        println!("{:?}", songs.iter().map(|s| (&s.name, &s.artist, &s.length)).collect::<Vec<_>>());
        assert_eq!(songs.len(), 4);
        let info = songs[0].info().unwrap();
        assert_eq!((text(&info["meta"]["hash"]), text(&info["meta"]["accountTrackId"])), hashes[0]);
    }
}
