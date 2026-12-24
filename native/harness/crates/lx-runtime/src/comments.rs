//! Comments on a song, from the platform it came from. Requests and fields follow the original
//! `musicSdk/*/comment.js`.
use crate::{account, catalog, library::Song, net, Result};
use serde_json::{json, Value};

pub const SIZE: u64 = 20;
const LIMIT: usize = 4 * 1024 * 1024;
const NONE: &str = "没有取得评论";

#[derive(Debug, Clone, Default)]
pub struct Comment {
    pub user: String,
    pub avatar: String,
    pub text: String,
    /// Milliseconds, 0 when the platform does not say.
    pub time: u64,
    pub place: String,
    pub likes: Option<u64>,
    pub pictures: Vec<String>,
    pub replies: Vec<Comment>,
}
#[derive(Debug, Default)]
pub struct Page {
    pub list: Vec<Comment>,
    pub total: u64,
    /// Asks for the page after this one. `None` at the end.
    pub next: Option<String>,
}

const NETEASE: &[(&str, &str)] = &[
    ("大笑", "😃"), ("可爱", "😊"), ("憨笑", "☺️"), ("色", "😍"), ("亲亲", "😙"), ("惊恐", "😱"), ("流泪", "😭"), ("亲", "😚"), ("呆", "😳"),
    ("哀伤", "😔"), ("呲牙", "😁"), ("吐舌", "😝"), ("撇嘴", "😒"), ("怒", "😡"), ("奸笑", "😏"), ("汗", "😓"), ("痛苦", "😖"), ("惶恐", "😰"),
    ("生病", "😨"), ("口罩", "😷"), ("大哭", "😂"), ("晕", "😵"), ("发怒", "👿"), ("开心", "😄"), ("鬼脸", "😜"), ("皱眉", "😞"), ("流感", "😢"),
    ("爱心", "❤️"), ("心碎", "💔"), ("钟情", "💘"), ("星星", "⭐️"), ("生气", "💢"), ("便便", "💩"), ("强", "👍"), ("弱", "👎"), ("拜", "🙏"),
    ("牵手", "👫"), ("跳舞", "👯‍♀️"), ("禁止", "🙅‍♀️"), ("这边", "💁‍♀️"), ("爱意", "💏"), ("示爱", "👩‍❤️‍👨"), ("嘴唇", "👄"), ("狗", "🐶"),
    ("猫", "🐱"), ("猪", "🐷"), ("兔子", "🐰"), ("小鸡", "🐤"), ("公鸡", "🐔"), ("幽灵", "👻"), ("圣诞", "🎅"), ("外星", "👽"), ("钻石", "💎"),
    ("礼物", "🎁"), ("男孩", "👦"), ("女孩", "👧"), ("蛋糕", "🎂"), ("18", "🔞"), ("圈", "⭕"), ("叉", "❌"),
];
const QQ: &[(&str, &str)] = &[
    ("400846", "😘"), ("400874", "😴"), ("400825", "😃"), ("400847", "😙"), ("400835", "😍"), ("400873", "😳"),
    ("400836", "😎"), ("400867", "😭"), ("400832", "😊"), ("400837", "😏"), ("400875", "😫"), ("400831", "😉"),
    ("400855", "😡"), ("400823", "😄"), ("400862", "😨"), ("400844", "😖"), ("400841", "😓"), ("400830", "😈"),
    ("400828", "😆"), ("400833", "😋"), ("400822", "😀"), ("400843", "😕"), ("400829", "😇"), ("400824", "😂"),
    ("400834", "😌"), ("400877", "😷"), ("400132", "🍉"), ("400181", "🍺"), ("401067", "☕️"), ("400186", "🥧"),
    ("400343", "🐷"), ("400116", "🌹"), ("400126", "🍃"), ("400613", "💋"), ("401236", "❤️"), ("400622", "💔"),
    ("400637", "💣"), ("400643", "💩"), ("400773", "🔪"), ("400102", "🌛"), ("401328", "🌞"), ("400420", "👏"),
    ("400914", "🙌"), ("400408", "👍"), ("400414", "👎"), ("401121", "✋"), ("400396", "👋"), ("400384", "👉"),
    ("401115", "✊"), ("400402", "👌"), ("400905", "🙈"), ("400906", "🙉"), ("400907", "🙊"), ("400562", "👻"),
    ("400932", "🙏"), ("400644", "💪"), ("400611", "💉"), ("400185", "🎁"), ("400655", "💰"), ("400325", "🐥"),
    ("400612", "💊"), ("400198", "🎉"), ("401685", "⚡️"), ("400631", "💝"), ("400768", "🔥"), ("400432", "👑"),
];

/// `[name]` for NetEase, `[em]e123[/em]` for QQ. Unknown ones keep their text or disappear.
fn faces(text: &str, table: &[(&str, &str)], open: &str, close: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(open) {
        let inside = &rest[at + open.len()..];
        let Some(end) = inside.find(close) else { break };
        out.push_str(&rest[..at]);
        match table.iter().find(|(name, _)| *name == &inside[..end]) {
            Some((_, face)) => out.push_str(face),
            None if open == "[" => {
                // The text may hold brackets of its own.
                out.push('[');
                rest = inside;
                continue;
            }
            None => {}
        }
        rest = &inside[end + close.len()..];
    }
    out + rest
}
fn text(v: &Value) -> String {
    match v {
        Value::Number(n) => n.to_string(),
        _ => catalog::string(v).trim().to_owned(),
    }
}
fn likes(v: &Value) -> Option<u64> {
    catalog::number(v)
}
fn picture(v: &Value) -> Vec<String> {
    let url = text(v);
    let url = if url.contains("%3A") || url.contains("%3a") { net::decode(&url) } else { url };
    if url.starts_with("http") { vec![url] } else { Vec::new() }
}
/// `2023-05-06 07:08:09` in China as milliseconds.
fn clock(v: &Value) -> u64 {
    let digits: Vec<i64> = v.as_str().unwrap_or_default().split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    let [y, m, d, rest @ ..] = &digits[..] else { return 0 };
    let part = |i: usize| rest.get(i).copied().unwrap_or(0);
    let (y2, m2) = if *m <= 2 { (y - 1, m + 9) } else { (*y, m - 3) };
    let days = y2 * 365 + y2 / 4 - y2 / 100 + y2 / 400 + (m2 * 306 + 5) / 10 + d - 1 - 719_468;
    (((days * 24 + part(0) - 8) * 60 + part(1)) * 60 + part(2)).max(0) as u64 * 1000
}
/// Someone answered an older comment: the platforms send the answer with the older text inside.
fn answered(old: Comment, new: Comment) -> Comment {
    Comment { replies: vec![new], ..old }
}
fn list(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}

/// `hot` for the best ones, newest first otherwise. `page` starts at 1, `token` is `next` of the
/// page before.
pub fn page(song: &Song, hot: bool, page: u64, token: &str) -> Result<Page> {
    let ask = || {
        let song = crate::bus::song_out(song);
        json!({ "source": song["source"], "song": song, "hot": hot, "page": page, "token": token })
    };
    crate::bus::or("comments", ask, |v| crate::bus::comments_in(&v), || page_here(song, hot, page, token))
}
fn page_here(song: &Song, hot: bool, page: u64, token: &str) -> Result<Page> {
    let v = song.info()?;
    match v["source"].as_str() {
        Some("wy") => netease(&v, hot, page, token),
        Some("tx") => qq(&v, hot, page),
        Some("kg") => kugou(&v, hot, page),
        Some("kw") => kuwo(&v, hot, page),
        Some("mg") => migu(&v, hot, page, token),
        Some("qs") => crate::soda::comments(&v, hot, token),
        _ => Err("这首歌所在的平台没有评论".into()),
    }
}
pub fn available(song: &Song) -> bool {
    song.info().is_ok_and(|v| ["wy", "tx", "kg", "kw", "mg", "qs"].iter().any(|s| v["source"] == *s) || v["source"].as_str().is_some_and(|s| crate::bus::does("comments", s)))
}
fn finish(list: Vec<Comment>, total: Option<u64>, page: u64, token: String) -> Page {
    let total = total.unwrap_or(list.len() as u64);
    let next = (!list.is_empty() && page * SIZE < total).then_some(token);
    Page { list, total, next }
}

fn netease(v: &Value, hot: bool, page: u64, token: &str) -> Result<Page> {
    let id = format!("R_SO_4_{}", catalog::number(&v["meta"]["songId"]).ok_or(NONE)?);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis().to_string();
    let reply = if hot {
        let ask = json!({"rid": id, "limit": SIZE, "offset": SIZE * (page - 1), "beforeTime": now});
        account::netease_web(&format!("/weapi/v1/resource/hotcomments/{id}"), &ask, NONE)?
    } else {
        let cursor = if token.is_empty() { now } else { token.to_owned() };
        let ask = json!({"cursor": cursor, "offset": 0, "orderType": 1, "pageNo": page, "pageSize": SIZE, "rid": id, "threadId": id});
        account::netease_web("/weapi/comment/resource/comments/get", &ask, NONE)?
    };
    let one = |c: &Value| Comment {
        user: text(&c["user"]["nickname"]),
        avatar: text(&c["user"]["avatarUrl"]),
        text: faces(&text(&c["content"]), NETEASE, "[", "]"),
        time: c["time"].as_u64().unwrap_or(0),
        place: text(&c["ipLocation"]["location"]),
        likes: likes(&c["likedCount"]),
        ..Default::default()
    };
    let read = |c: &Value| match &c["beReplied"][0] {
        old if old["content"].is_string() => answered(Comment { likes: None, ..one(old) }, one(c)),
        _ => one(c),
    };
    let (rows, total) = if hot { (&reply["hotComments"], &reply["total"]) } else { (&reply["data"]["comments"], &reply["data"]["totalCount"]) };
    Ok(finish(list(rows).map(read).collect(), total.as_u64(), page, text(&reply["data"]["cursor"])))
}

fn qq(v: &Value, hot: bool, page: u64) -> Result<Page> {
    let id = crate::lyrics::qq_id(&v["meta"])?;
    let words = |v: &Value| faces(&text(v), QQ, "[em]e", "[/em]").replace("\\n", "\n");
    let seconds = |v: &Value| catalog::number(v).filter(|n| *n > 1_000_000_000).unwrap_or(0) * 1000;
    if hot {
        let ask = json!({"BizType": 1, "BizId": id.to_string(), "LastCommentSeqNo": "", "PageSize": SIZE, "PageNum": page - 1,
            "HotType": 1, "WithAirborne": 0, "PicEnable": 1});
        let reply = crate::lyrics::qq_ask("music.globalComment.CommentRead", "GetHotCommentList", ask).map_err(|_| NONE)?;
        let one = |c: &Value| Comment {
            user: text(&c["Nick"]),
            avatar: text(&c["Avatar"]),
            text: words(&c["Content"]),
            time: seconds(&c["PubTime"]),
            place: text(&c["Location"]),
            likes: likes(&c["PraiseNum"]),
            pictures: picture(&c["Pic"]),
            replies: Vec::new(),
        };
        let found = &reply["CommentList"];
        let rows = list(&found["Comments"]).map(|c| Comment { replies: list(&c["SubComments"]).map(one).collect(), ..one(c) });
        return Ok(finish(rows.collect(), found["Total"].as_u64(), page, String::new()));
    }
    let form = format!("uin=0&format=json&cid=205360772&reqtype=2&biztype=1&topid={id}&cmd=8&needmusiccrit=1&pagenum={}&pagesize={SIZE}", page - 1);
    let head = "User-Agent: Mozilla/5.0 (compatible; MSIE 9.0; Windows NT 6.1; WOW64; Trident/5.0)\r\nReferer: https://y.qq.com/\r\nContent-Type: application/x-www-form-urlencoded\r\n";
    let reply = net::exchange("https://c.y.qq.com/base/fcgi-bin/fcg_global_comment_h5.fcg", "POST", head, form.as_bytes(), LIMIT)?.json()?;
    if reply["code"] != 0 {
        return Err(NONE.into());
    }
    // Names carry an "@" in front.
    let nick = |v: &Value| text(v).trim_start_matches('@').to_owned();
    let read = |c: &Value| {
        let time = seconds(&c["time"]);
        let root = Comment { user: nick(&c["rootcommentnick"]), text: words(&c["rootcommentcontent"]), ..Default::default() };
        let mut replies: Vec<Comment> = list(&c["middlecommentcontent"])
            .map(|r| Comment { user: nick(&r["replynick"]), text: words(&r["subcommentcontent"]), ..Default::default() })
            .collect();
        // Time, picture and likes belong to the newest text, which comes first.
        match replies.first_mut() {
            Some(newest) => {
                newest.time = time;
                newest.avatar = text(&c["avatarurl"]);
                newest.likes = likes(&c["praisenum"]);
                replies.reverse();
                Comment { replies, ..root }
            }
            None => Comment { time, avatar: text(&c["avatarurl"]), likes: likes(&c["praisenum"]), ..root },
        }
    };
    let found = &reply["comment"];
    Ok(finish(list(&found["commentlist"]).map(read).collect(), catalog::number(&found["commenttotal"]), page, String::new()))
}

fn kugou(v: &Value, hot: bool, page: u64) -> Result<Page> {
    const CODE: &str = "fc4be23b4e972707f36b8a828a93ba8a";
    const KEY: &str = "OIlwieks28dk2k092lksi2UIkp";
    let hash = v["meta"]["hash"].as_str().ok_or(NONE)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
    let ask = format!(
        "dfid=0&mid=16249512204336365674023395779019&clienttime={now}&uuid=0&extdata={hash}&appid=1005&code={CODE}&schash={hash}&clientver=11409&p={page}&clienttoken=&pagesize={SIZE}&ver=10&kugouid=0"
    );
    let mut parts: Vec<&str> = ask.split('&').collect();
    parts.sort_unstable();
    let sign = catalog::md5_hex(format!("{KEY}{}{KEY}", parts.concat()).as_bytes());
    let kind = if hot { "topliked" } else { "newest" };
    // This host has no certificate. The request names a song and nothing else.
    let url = format!("http://m.comment.service.kugou.com/r/v1/rank/{kind}?{ask}&signature={sign}");
    let head = "User-Agent: Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/107.0.0.0 Safari/537.36\r\n";
    let reply: Value = serde_json::from_slice(&net::catalog_fetch(&url, "GET", head, &[], LIMIT)?)?;
    if reply["err_code"] != 0 {
        return Err(NONE.into());
    }
    let read = |c: &Value| {
        let mut words = text(&c["content"]);
        for at in list(&c["atlist"]) {
            words = words.replace(&format!("[at={}]", text(&at["id"])), &format!("@{} ", text(&at["name"])));
        }
        let new = Comment {
            user: text(&c["user_name"]),
            avatar: text(&c["user_pic"]),
            text: words,
            time: clock(&c["addtime"]),
            place: text(&c["location"]),
            likes: likes(&c["like"]["likenum"]),
            pictures: list(&c["images"]).flat_map(|i| picture(&i["url"])).collect(),
            replies: Vec::new(),
        };
        match text(&c["pcontent"]) {
            old if old.is_empty() => new,
            old => answered(Comment { user: text(&c["puser"]), text: old, ..Default::default() }, new),
        }
    };
    Ok(finish(list(&reply["list"]).map(read).collect(), catalog::number(&reply["count"]), page, String::new()))
}

fn kuwo(v: &Value, hot: bool, page: u64) -> Result<Page> {
    let id = catalog::number(&v["meta"]["songId"]).ok_or(NONE)?;
    let kind = if hot { "get_rec_comment" } else { "get_comment" };
    let url = format!(
        "https://ncomment.kuwo.cn/com.s?f=web&type={kind}&aapiver=1&prod=kwplayer_ar_10.5.2.0&digest=15&sid={id}&start={}&msgflag=1&count={SIZE}&newver=3&uid=0",
        SIZE * (page - 1)
    );
    let reply: Value = serde_json::from_slice(&net::catalog_fetch(&url, "GET", "User-Agent: Dalvik/2.1.0 (Linux; U; Android 9;)\r\n", &[], LIMIT)?)?;
    if text(&reply["code"]) != "200" {
        return Err(NONE.into());
    }
    let one = |c: &Value| Comment {
        user: text(&c["u_name"]),
        avatar: text(&c["u_pic"]),
        text: text(&c["msg"]),
        time: catalog::number(&c["time"]).unwrap_or(0) * 1000,
        likes: likes(&c["like_num"]),
        pictures: picture(&c["mpic"]),
        ..Default::default()
    };
    let (rows, total) = if hot { ("hot_comments", "hot_comments_counts") } else { ("comments", "comments_counts") };
    let rows = list(&reply[rows]).map(|c| Comment { replies: list(&c["child_comments"]).map(one).collect(), ..one(c) });
    Ok(finish(rows.collect(), catalog::number(&reply[total]), page, String::new()))
}

fn migu(v: &Value, hot: bool, page: u64, token: &str) -> Result<Page> {
    let mut id = text(&v["meta"]["songId"]);
    let copyright = text(&v["meta"]["copyrightId"]);
    if id.is_empty() || id == copyright {
        id = catalog::migu_song_id(&copyright)?;
    }
    let part = if hot { format!("queryType=2&hotCommentStart={}", (page - 1) * SIZE) } else { format!("queryType=1&commentId={}", net::encode(token)) };
    let url = format!("https://app.c.nf.migu.cn/MIGUM3.0/user/comment/stack/v1.0?pageSize={SIZE}&resourceId={}&resourceType=2&{part}", net::encode(&id));
    let head = "User-Agent: Mozilla/5.0 (iPhone; CPU iPhone OS 13_2_3 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/13.0.3 Mobile/15E148 Safari/604.1\r\n";
    let reply: Value = serde_json::from_slice(&net::catalog_fetch(&url, "GET", head, &[], LIMIT)?)?;
    if text(&reply["code"]) != "000000" {
        return Err(NONE.into());
    }
    let one = |c: &Value, words: &str, time: &str| Comment {
        user: text(&c["user"]["nickName"]),
        avatar: ["middleIcon", "bigIcon", "smallIcon"].iter().map(|k| text(&c["user"][*k])).find(|u| !u.is_empty()).unwrap_or_default(),
        text: text(&c[words]),
        time: clock(&c[time]),
        likes: likes(&c["opNumItem"]["thumbNum"]),
        ..Default::default()
    };
    let (rows, total) = if hot { ("hotComments", "cfgHotCount") } else { ("comments", "commentNums") };
    let rows = &reply["data"][rows];
    let found = list(rows).map(|c| Comment {
        replies: list(&c["replyComments"]).map(|r| Comment { likes: None, ..one(r, "replyInfo", "replyTime") }).collect(),
        ..one(c, "commentInfo", "commentTime")
    });
    let last = rows.as_array().and_then(|r| r.last()).map(|c| text(&c["commentId"])).unwrap_or_default();
    Ok(finish(found.collect(), catalog::number(&reply["data"][total]), page, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_faces_and_times() {
        assert_eq!(faces("好[大笑][没有这个]听[爱心", NETEASE, "[", "]"), "好😃[没有这个]听[爱心");
        assert_eq!(faces("a[em]e400846[/em]b[em]e1[/em]", QQ, "[em]e", "[/em]"), "a😘b");
        assert_eq!(clock(&json!("1970-01-01 08:00:01")), 1000);
        assert_eq!(clock(&json!("2024-02-29 08:00:00")), 1_709_164_800_000);
        assert_eq!(clock(&json!("")), 0);
    }

    #[test]
    #[ignore = "contacts the platforms"]
    fn reads_every_platform() {
        let mut bad = Vec::new();
        for (source, words) in [("wy", "晴天 周杰伦"), ("tx", "晴天 周杰伦"), ("kg", "晴天 周杰伦"), ("kw", "晴天 周杰伦"), ("mg", "晴天 周杰伦")] {
            let songs = catalog::find(source, words, 1).unwrap().items;
            for hot in [true, false] {
                let run = || -> Result<()> {
                    let song = &songs[0];
                    let first = page(song, hot, 1, "")?;
                    println!("{source} hot={hot} {}: total {} next {:?}", song.name, first.total, first.next);
                    for c in first.list.iter().take(2) {
                        println!("   {c:?}");
                    }
                    if let Some(token) = &first.next {
                        let second = page(song, hot, 2, token)?;
                        println!("   second page {} {:?}", second.list.len(), second.list.first().map(|c| &c.text));
                        if second.list.first().map(|c| &c.text) == first.list.first().map(|c| &c.text) {
                            return Err("same page again".into());
                        }
                    }
                    if first.list.is_empty() { Err("empty".into()) } else { Ok(()) }
                };
                if let Err(e) = run() {
                    println!("{source} {hot}: {e}");
                    bad.push((source, hot));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }
}
