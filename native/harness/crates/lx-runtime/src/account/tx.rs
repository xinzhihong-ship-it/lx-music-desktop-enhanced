//! QQ Music: QQ codes (announced over MQTT), WeChat codes and cookies.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::json;

const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
const APP: &str = "qqmusic";
const WECHAT_APP: &str = "wx48db31d50e334801";

fn hash33(value: &str) -> u32 {
    value.encode_utf16().fold(5381u32, |h, c| h.wrapping_add(h << 5).wrapping_add(c as u32)) & 0x7fff_ffff
}
fn detail(v: &Value) -> String {
    let data = &v["req_0"]["data"];
    let why = first(data, &["errMsg", "errtip", "errTip2", "tip3", "msg"]);
    if why.is_empty() { [text(&v["req_0"]["message"]), text(&v["message"])].into_iter().find(|s| !s.is_empty()).unwrap_or_default() } else { why }
}
fn result(reply: &net::Reply, what: &str) -> Result<Value> {
    let mut v = reply.json()?;
    if reply.status == 200 && v["code"] == 0 && v["req_0"]["code"] == 0 {
        return Ok(v["req_0"]["data"].take());
    }
    Err(format!("{what}：{}（HTTP {}，code {}，reqCode {}）", detail(&v), reply.status, v["code"], v["req_0"]["code"]).into())
}
/// The login page signs its calls; the plain endpoint refuses them.
fn sign_in(method: &str, param: Value, comm: Value, what: &str) -> Result<Value> {
    let mut body = json!({
        "comm": {"g_tk":0,"uin":0,"format":"json","inCharset":"utf-8","outCharset":"utf-8","notice":0,"platform":"h5","needNewCode":1,"ct":11,"cv":20030508},
        "req_0": {"module":"music.login.LoginServer","method":method,"param":param}
    });
    for (k, v) in comm.as_object().into_iter().flatten() {
        body["comm"][k] = v.clone();
    }
    let body = body.to_string();
    let url = format!("https://u6.y.qq.com/cgi-bin/musics.fcg?_webcgikey={method}&sign={}&_={}", catalog::zzc_sign(&body), now());
    let head = headers(AGENT, "https://y.qq.com/m/client/qr_code_login/index.html", &Cookies::new()) + "Origin: https://y.qq.com\r\n" + FORM;
    result(&net::exchange(&url, "POST", &head, body.as_bytes(), LIMIT)?, what)
}
fn call(s: &Session, module: &str, method: &str, param: Value) -> Result<Value> {
    let kind = s.kind.parse::<u32>().unwrap_or(if s.token.starts_with("W_X") { 1 } else { 2 });
    let body = json!({
        "comm": {"ct":11,"cv":14090008,"v":14090008,"chid":"10003505","uid":s.user,"qq":s.user,"authst":s.token,"tmeAppID":APP,
            "tmeLoginType":kind,"format":"json","inCharset":"utf-8","outCharset":"utf-8"},
        "req_0": {"module":module,"method":method,"param":param}
    });
    let head = headers(AGENT, "https://y.qq.com/portal/profile.html", &s.cookies) + "Origin: https://y.qq.com\r\n" + JSON;
    let reply = net::exchange("https://u.y.qq.com/cgi-bin/musicu.fcg", "POST", &head, body.to_string().as_bytes(), LIMIT)?;
    result(&reply, &format!("QQ 音乐请求失败（{method}）"))
}

fn pick(jar: &Cookies, keys: &[&str]) -> String {
    keys.iter().find_map(|k| jar.get(*k)).cloned().unwrap_or_default()
}
fn build(jar: Cookies) -> Result<Login> {
    let user = pick(&jar, &["qqmusic_uin", "musicid", "uin", "p_uin", "pt2gguin"]).chars().filter(char::is_ascii_digit).collect::<String>();
    let user = user.trim_start_matches('0').to_owned();
    let token = pick(&jar, &["qqmusic_key", "qm_keyst", "musickey", "psrf_musickey", "p_skey", "skey"]);
    if user.is_empty() || token.is_empty() {
        return Err("Cookie 中缺少 QQ 账号或音乐凭证".into());
    }
    let mut kind = pick(&jar, &["tmeLoginType", "login_type"]);
    if kind.is_empty() {
        kind = if token.starts_with("W_X") { "1" } else { "2" }.into();
    }
    Ok(Login {
        account: Account {
            id: format!("tx_{user}"),
            source: "tx".into(),
            nickname: format!("QQ用户 {user}"),
            avatar: format!("https://q1.qlogo.cn/g?b=qq&nk={user}&s=100"),
        },
        session: Session { cookies: jar, user, token, kind },
    })
}
fn named(mut login: Login, strict: bool) -> Result<Login> {
    match playlists(&login.session) {
        Ok(list) => {
            if let Some(name) = list.first().map(|p| p.author.clone()).filter(|n| !n.is_empty()) {
                login.account.nickname = name;
            }
        }
        Err(e) if strict => return Err(e),
        Err(_) => {}
    }
    Ok(login)
}
pub(super) fn login(jar: Cookies) -> Result<Login> {
    named(build(jar)?, true)
}

struct QqCode {
    image: Vec<u8>,
    events: mqtt::Listener,
    expires: Instant,
    scanned: bool,
}
pub(super) fn scan_qq() -> Result<Box<dyn Scan>> {
    let v = sign_in("CreateQRCode", json!({"tmeAppID":APP,"ct":11,"cv":20030508}), json!({}), "获取 QQ 音乐二维码失败")?;
    let id = text(&v["qrcodeID"]);
    let picture = text(&v["qrcode"]);
    let raw = picture.strip_prefix("data:image/png;base64,").ok_or("获取 QQ 音乐二维码失败")?;
    if id.is_empty() {
        return Err("获取 QQ 音乐二维码失败".into());
    }
    let expires = Instant::now() + Duration::from_secs(count(&v["expiresIn"]).clamp(60, 900));
    let events = mqtt::Listener::open("https://mu.y.qq.com/ws/handshake", &id, APP)?;
    Ok(Box::new(QqCode { image: STANDARD.decode(raw)?, events, expires, scanned: false }))
}
impl Scan for QqCode {
    fn code(&self) -> Code {
        Code::Image(self.image.clone())
    }
    fn poll(&mut self) -> Result<Step> {
        while let Some((kind, data)) = self.events.next()? {
            match kind.as_str() {
                "scanned" => self.scanned = true,
                "timeout" => return Ok(Step::Expired),
                "canceled" => return Ok(Step::Failed("已在手机上取消登录".into())),
                "loginFailed" => return Ok(Step::Failed("QQ 音乐登录失败".into())),
                "cookies" => {
                    let v: Value = serde_json::from_slice(&data)?;
                    let get = |k: &str| {
                        let c = &v["cookies"][k];
                        text(if c.is_object() { &c["value"] } else { c })
                    };
                    let (user, key, code) = (get("qqmusic_uin"), get("qqmusic_key"), get("qrcode_id"));
                    if user.is_empty() || key.is_empty() {
                        return Ok(Step::Failed("QQ 音乐登录成功，但未收到有效音乐凭证".into()));
                    }
                    // The pushed key is a one-time ticket for the lasting one.
                    let param = json!({"loginType":6,"needCookie":1,"tmeAppID":APP,"str_musicid":user,"qrCodeID":code,"token":key});
                    return Ok(match sign_in("Login", param, json!({}), "QQ 音乐登录票据交换失败").and_then(|v| exchange(&v, &user)) {
                        Ok(login) => Step::Done(Box::new(login)),
                        Err(e) => Step::Failed(e.to_string()),
                    });
                }
                _ => {}
            }
        }
        Ok(if Instant::now() > self.expires {
            Step::Expired
        } else if self.scanned {
            Step::Scanned
        } else {
            Step::Waiting
        })
    }
}
fn exchange(v: &Value, user: &str) -> Result<Login> {
    let key = text(&v["musickey"]);
    let id = [first(v, &["musicid", "str_musicid"]), user.to_owned()].into_iter().find(|s| !s.is_empty()).unwrap_or_default();
    if key.is_empty() || id.is_empty() {
        return Err("登录成功但未返回音乐凭证".into());
    }
    let kind = first(v, &["tmeLoginType", "loginType"]);
    let jar = [
        ("login_type", "2".to_owned()),
        ("tmeLoginType", if kind.is_empty() { "2".into() } else { kind }),
        ("uin", id.clone()),
        ("qqmusic_uin", id),
        ("euin", text(&v["encryptUin"])),
        ("qm_keyst", key.clone()),
        ("qqmusic_key", key),
        ("refresh_key", first(v, &["refresh_key", "refresh_token"])),
    ]
    .into_iter()
    .filter(|(_, v)| !v.is_empty())
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    named(build(jar)?, false)
}

struct WechatCode {
    id: String,
    image: Vec<u8>,
    expires: Instant,
}
pub(super) fn scan_wechat() -> Result<Box<dyn Scan>> {
    let back = net::encode("https://y.qq.com/portal/wx_redirect.html?login_type=2&surl=https%3A%2F%2Fy.qq.com%2F");
    let page = format!("https://open.weixin.qq.com/connect/qrconnect?appid={WECHAT_APP}&redirect_uri={back}&response_type=code&scope=snsapi_login&state=STATE");
    let html = net::exchange(&page, "GET", &headers(WEB_UA, "https://y.qq.com/", &Cookies::new()), &[], LIMIT)?.body;
    let html = String::from_utf8_lossy(&html);
    let id = html
        .split_once("uuid=")
        .map(|(_, rest)| rest.chars().take_while(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).collect::<String>())
        .filter(|s| !s.is_empty())
        .ok_or("获取微信二维码失败")?;
    let image = net::exchange(&format!("https://open.weixin.qq.com/connect/qrcode/{id}"), "GET", &headers(WEB_UA, "https://open.weixin.qq.com/", &Cookies::new()), &[], LIMIT)?.body;
    Ok(Box::new(WechatCode { id, image, expires: Instant::now() + Duration::from_secs(120) }))
}
impl Scan for WechatCode {
    fn code(&self) -> Code {
        Code::Image(self.image.clone())
    }
    fn poll(&mut self) -> Result<Step> {
        if Instant::now() > self.expires {
            return Ok(Step::Expired);
        }
        let url = format!("https://lp.open.weixin.qq.com/connect/l/qrconnect?uuid={}&_={}", net::encode(&self.id), now());
        let raw = match net::exchange(&url, "GET", &headers(WEB_UA, "https://open.weixin.qq.com/", &Cookies::new()), &[], LIMIT) {
            Ok(r) => r.body,
            // The server holds the request open until something happens.
            Err(e) if e.to_string().contains("12002") => return Ok(Step::Waiting),
            Err(e) => return Err(e),
        };
        let page = String::from_utf8_lossy(&raw);
        let state = page.split_once("wx_errcode=").map(|(_, r)| r.chars().take_while(char::is_ascii_digit).collect::<String>()).unwrap_or_default();
        Ok(match state.as_str() {
            "404" => Step::Scanned,
            "402" | "403" => Step::Expired,
            "405" => {
                let code = page.split_once("wx_code='").and_then(|(_, r)| r.split('\'').next()).unwrap_or_default();
                if code.is_empty() {
                    return Ok(Step::Failed("微信登录未返回授权码".into()));
                }
                let param = json!({"strAppid":WECHAT_APP,"code":code});
                match sign_in("Login", param, json!({"tmeAppID":APP,"tmeLoginType":"1"}), "微信登录票据交换失败").and_then(|v| exchange(&v, "")) {
                    Ok(login) => Step::Done(Box::new(login)),
                    Err(e) => Step::Failed(e.to_string()),
                }
            }
            _ => Step::Waiting,
        })
    }
}

fn gtk(s: &Session) -> u32 {
    hash33(["p_skey", "skey"].iter().find_map(|k| s.cookies.get(*k)).unwrap_or(&s.token))
}
pub(super) fn playlists(s: &Session) -> Result<Vec<Playlist>> {
    let user = net::encode(&s.user);
    let url = format!(
        "https://c.y.qq.com/rsc/fcgi-bin/fcg_user_created_diss?hostUin=0&hostuin={user}&sin=0&size=1000&g_tk={}&loginUin={user}&format=json&platform=yqq.json",
        gtk(s)
    );
    let v = net::exchange(&url, "GET", &headers(AGENT, "https://y.qq.com/portal/profile.html", &s.cookies), &[], LIMIT)?.json()?;
    if v["code"] != 0 {
        let why = first(&v, &["message", "msg"]);
        return Err(if why.is_empty() { format!("获取 QQ 音乐歌单失败（code {}），登录可能已失效", v["code"]) } else { why }.into());
    }
    let author = text(&v["data"]["hostname"]);
    Ok(v["data"]["disslist"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| Playlist {
            id: first(p, &["tid", "disstid", "dissid"]),
            dir: text(&p["dirid"]),
            name: first(p, &["diss_name", "dissname"]),
            author: author.clone(),
            cover: net::secure(&first(p, &["diss_cover", "diss_pic", "logo"])),
            count: first(p, &["song_cnt", "songnum"]).parse().unwrap_or_default(),
            editable: true,
        })
        .filter(|p| !p.id.is_empty())
        .collect())
}
pub(super) fn tracks(s: &Session, id: &str, dir: &str) -> Result<Vec<Song>> {
    let mut songs: Vec<Song> = Vec::new();
    if id == "0" {
        return Ok(songs);
    }
    let mut seen = std::collections::HashSet::new();
    let mut begin = 0;
    for _ in 0..200 {
        let v = call(
            s,
            "music.srfDissInfo.DissInfo",
            "CgiGetDiss",
            json!({"disstid":id.parse::<u64>()?,"dirid":dir.parse::<u64>().unwrap_or(0),"tag":true,"song_begin":begin,"song_num":500,
                "userinfo":true,"orderlist":true,"onlysonglist":false}),
        )?;
        let rows = v["songlist"].as_array().cloned().unwrap_or_default();
        let before = seen.len();
        for row in &rows {
            let row = ["Track", "track"].iter().map(|k| &row[*k]).find(|v| v.is_object()).unwrap_or(row);
            if seen.insert(text(&row["mid"])) {
                songs.extend(catalog::tx_song(row).and_then(|song| tagged(song, &text(&row["id"]))));
            }
        }
        begin += rows.len();
        let total = count(&v["total_song_num"]) as usize;
        let more = match catalog::number(&v["hasmore"]) {
            Some(n) => n == 1,
            None if total > 0 => seen.len() < total,
            None => rows.len() == 500,
        };
        if !more || seen.len() == before || (total > 0 && seen.len() >= total) {
            break;
        }
    }
    Ok(songs)
}
pub(super) fn daily(s: &Session) -> Result<Vec<Song>> {
    let mut songs: Vec<Song> = Vec::new();
    for page in 1..=3 {
        let v = call(s, "music.recommend.TrackRelationServer", "GetRadarSong", json!({"Page":page,"ReqType":0,"FavSongs":[],"EntranceSongs":[]}))?;
        let rows = v["VecSongs"].as_array().cloned().unwrap_or_default();
        for song in rows.iter().filter_map(|r| catalog::tx_song(if r["Track"].is_object() { &r["Track"] } else { r })) {
            if !songs.iter().any(|o| o.key() == song.key()) {
                songs.push(song)
            }
        }
        let more = v["HasMore"] == true || catalog::number(&v["HasMore"]).is_some_and(|n| n > 0);
        if !more || rows.is_empty() {
            break;
        }
    }
    Ok(songs)
}

/// Lists from the original keep the text id in `songId` and the number in `id`.
fn numbers(m: &Value) -> Option<u64> {
    ["accountTrackId", "id", "songId"].iter().find_map(|k| catalog::number(&m[*k])).filter(|n| *n > 0)
}
fn mid(m: &Value) -> String {
    let own = text(&m["songmid"]);
    if own.is_empty() { text(&m["songId"]) } else { own }
}
fn legacy(s: &Session, path: &str, fields: &[(&str, &str)]) -> Result<()> {
    let key = gtk(s).to_string();
    let common = [("loginUin", s.user.as_str()), ("hostUin", "0"), ("format", "json"), ("inCharset", "utf8"), ("outCharset", "utf-8"),
        ("notice", "0"), ("needNewCode", "0"), ("uin", &s.user), ("formsender", "4"), ("source", "103"), ("utf8", "1"), ("g_tk", &key)];
    let body = crypto::form(&[&common, fields].concat());
    let head = headers(AGENT, "https://y.qq.com/", &s.cookies) + "Origin: https://y.qq.com\r\n" + FORM;
    let reply = net::exchange(&format!("https://c.y.qq.com/{path}?g_tk={key}"), "POST", &head, body.as_bytes(), LIMIT)?;
    let v = reply.json()?;
    if catalog::number(&v["code"]) == Some(0) {
        return Ok(());
    }
    Err(format!("{}（HTTP {}，code {}）", first(&v, &["msg", "message"]), reply.status, v["code"]).into())
}
pub(super) fn change(s: &Session, id: &str, dir: &str, songs: &[Song], add: bool) -> Result<()> {
    let (list, folder) = (id.parse::<u64>().map_err(|_| "QQ 音乐歌单 ID 无效")?, dir.parse::<u64>().map_err(|_| "QQ 音乐歌单缺少目录 ID")?);
    let metas = songs.iter().map(|song| meta(song, "tx")).collect::<Result<Vec<_>>>()?;
    let ids = metas.iter().filter_map(numbers).collect::<Vec<_>>();
    let mids = metas.iter().map(mid).filter(|m| !m.is_empty() && !m.bytes().all(|b| b.is_ascii_digit())).collect::<Vec<_>>();
    let applied = || {
        let now = tracks(s, id, dir)?;
        let now = now.iter().filter_map(|song| song.info().ok()).map(|v| mid(&v["meta"])).collect::<Vec<_>>();
        Ok(metas.iter().all(|m| now.contains(&mid(m)) == add))
    };
    let mut problem = "部分歌曲缺少数字歌曲 ID".to_owned();
    if ids.len() == songs.len() {
        let list_of = ids.iter().map(|n| json!({"songId":n,"songType":0})).collect::<Vec<_>>();
        let sent = call(
            s,
            "music.musicasset.PlaylistDetailWrite",
            if add { "AddSonglist" } else { "DelSonglist" },
            json!({"dirId":folder,"tid":list,"bFmtUtf8":true,"v_songInfo":list_of}),
        )
        .and_then(|v| {
            let code = [&v["retCode"], &v["ret_code"], &v["result"]["retCode"], &v["result"]["ret_code"]].into_iter().map(text).find(|s| !s.is_empty());
            match code.as_deref() {
                Some("0") => Ok(()),
                Some(code) => Err(format!("retCode {code}").into()),
                None => Err("响应缺少 retCode".into()),
            }
        });
        match sent {
            Ok(()) => return confirm(applied),
            Err(e) if unclear(&e.to_string()) => return confirm(applied),
            Err(e) => problem = e.to_string(),
        }
    }
    // The older web interface needs the browser's own login cookies.
    if !s.cookies.contains_key("p_skey") && !s.cookies.contains_key("skey") {
        return Err(format!("QQ 音乐歌单修改失败：{problem}。可在浏览器登录 y.qq.com 后，用 Cookie 重新添加账号再试").into());
    }
    let sent = if add {
        let kinds = vec!["13"; mids.len()].join(",");
        legacy(s, "splcloud/fcgi-bin/fcg_music_add2songdir.fcg", &[("hostuin", &s.user), ("platform", "yqq.json"), ("midlist", &mids.join(",")),
            ("typelist", &kinds), ("dirid", dir), ("addtype", ""), ("r2", "0"), ("r3", "1")])
    } else {
        let kinds = vec!["3"; ids.len()].join(",");
        let ids = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        legacy(s, "qzone/fcgi-bin/fcg_music_delbatchsong.fcg", &[("platform", "yqq.post"), ("dirid", dir), ("ids", &ids), ("types", &kinds), ("flag", "2"), ("from", "3")])
    };
    match sent {
        Err(e) if !unclear(&e.to_string()) => Err(format!("QQ 音乐歌单修改失败：{problem}；兼容接口：{e}").into()),
        _ => confirm(applied),
    }
}

pub(super) fn similar(m: &Value) -> Result<Vec<Song>> {
    let guest = || Session { user: "12345678".into(), ..Default::default() };
    let s = session("tx").unwrap_or_else(guest);
    let id = match numbers(m) {
        Some(id) => id,
        None => {
            let v = call(&s, "music.trackInfo.UniformRuleCtrl", "GetTrackInfo", json!({"songMid":[mid(m)]}))?;
            catalog::number(&v["tracks"][0]["id"]).filter(|n| *n > 0).ok_or("QQ 音乐歌曲缺少数字 ID")?
        }
    };
    let mut songs: Vec<Song> = Vec::new();
    let mut collect = |rows: &Value| {
        for row in rows.as_array().into_iter().flatten() {
            let row = ["Track", "track"].iter().map(|k| &row[*k]).find(|v| v.is_object()).unwrap_or(row);
            if let Some(song) = catalog::tx_song(row).filter(|s| !songs.iter().any(|o| o.key() == s.key())) {
                songs.push(song);
            }
        }
        songs.len()
    };
    let body = json!({"comm":{"g_tk":5381,"format":"json","inCharset":"utf-8","outCharset":"utf-8","notice":0,"platform":"h5","needNewCode":1},
        "req_0":{"module":"rcmusic.similarSongRadioServer","method":"get_simsongs","param":{"songid":id}}});
    let head = headers(AGENT, "https://y.qq.com/", &Cookies::new()) + JSON;
    let first_try = net::exchange("https://u.y.qq.com/cgi-bin/musicu.fcg", "POST", &head, body.to_string().as_bytes(), LIMIT)
        .and_then(|r| result(&r, "相似歌曲"));
    let mut found = 0;
    if let Ok(v) = first_try {
        for key in ["songInfoList", "vecSong", "tracks", "songlist"] {
            found = collect(&v[key]);
            if found > 0 {
                break;
            }
        }
    }
    if found == 0 {
        let v = call(&s, "music.radioProxy.MbTrackRadioSvr", "get_radio_track",
            json!({"id":99,"num":50,"from":0,"scene":0,"song_ids":[id],"ext":{"bluetooth":""},"should_count_down":1}))?;
        if collect(&v["tracks"]) == 0 {
            collect(&v["songlist"]);
        }
    }
    songs.truncate(50);
    Ok(songs)
}

#[test]
fn login_hash_and_cookie_accounts() {
    assert_eq!(hash33("abc"), 193485963);
    let login = build(cookies("uin=o0123456; qm_keyst=W_X_key")).unwrap();
    assert_eq!((login.account.id.as_str(), login.session.kind.as_str()), ("tx_123456", "1"));
    assert!(build(cookies("uin=o0123456")).is_err());
}
