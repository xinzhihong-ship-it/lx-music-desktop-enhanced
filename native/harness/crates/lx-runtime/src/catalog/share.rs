//! Playlists by a shared address, by the id a search returned, or by a Kugou code.
use super::*;

/// A playlist of a platform with everything in it.
#[derive(Default)]
pub struct Shared {
    pub source: String,
    pub name: String,
    pub cover: String,
    pub about: String,
    pub author: String,
    pub plays: u64,
    pub songs: Vec<Song>,
}

const HOSTS: [(&str, &[&str]); 6] = [
    ("wy", &["163.com", "163cn.tv", "music.126.net"]),
    ("tx", &["qq.com", "url.cn", "tencentmusic.com"]),
    ("kg", &["kugou.com"]),
    ("kw", &["kuwo.cn", "bodian.cn"]),
    ("mg", &["migu.cn"]),
    ("qs", &["qishui.douyin.com", "music.douyin.com", "qishui.com"]),
];
const PHONE: &str = "User-Agent: Mozilla/5.0 (iPhone; CPU iPhone OS 9_1 like Mac OS X) AppleWebKit/601.1.46 (KHTML, like Gecko) Version/9.0 Mobile/13B143 Safari/601.1\r\n";

/// The first address in a text that apps put on the clipboard, or the text itself.
pub fn address(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let start = ["https://", "http://"].iter().filter_map(|p| lower.find(p)).min();
    let Some(start) = start else { return text.trim().into() };
    text[start..].chars().take_while(|c| !c.is_whitespace() && !"\"'<>，。、）)】".contains(*c)).collect()
}
/// The platform an address belongs to.
pub fn platform(text: &str) -> Option<&'static str> {
    let link = address(text);
    let host = link.split_once("://")?.1.split(['/', '?', '#', ':']).next()?.to_ascii_lowercase();
    let within = |h: &str| host == h || host.ends_with(&format!(".{h}"));
    let known = HOSTS.iter().find(|(_, all)| all.iter().any(|h| within(h))).map(|h| h.0);
    known.or_else(|| bus::platforms().iter().find(|p| p.links.iter().any(|h| within(h))).map(|p| p.id))
}

/// The run of accepted characters after the first `mark` that is followed by one.
pub(crate) fn after(text: &str, mark: &str, accept: fn(char) -> bool) -> Option<String> {
    text.match_indices(mark).map(|(i, _)| text[i + mark.len()..].chars().take_while(|c| accept(*c)).collect::<String>()).find(|s| !s.is_empty())
}
fn digits(text: &str, marks: &[&str]) -> Option<u64> {
    marks.iter().find_map(|m| after(text, m, |c| c.is_ascii_digit())?.parse().ok())
}
fn listed(source: &str, link: &str) -> Option<u64> {
    match source {
        "wy" => digits(link, &["?id=", "&id=", "/playlist/"]),
        "tx" => digits(link, &["/playlist/", "id="]),
        "kw" => digits(link, &["/playlist/", "/playlist_detail/"]),
        _ => digits(link, &["playlistId=", "?id=", "&id=", "/playlist/"]),
    }
}

/// Blocks. `text` is an address, a shared text, an id of a search result or a Kugou code.
pub fn open(source: &str, text: &str) -> Result<Shared> {
    if bus::platform(source).is_some() {
        // A number is a playlist of a search, everything else is up to the plugin.
        if let Ok(id) = text.trim().parse() {
            return songlists::read(source, id);
        }
    }
    bus::or("open", || json!({ "source": source, "text": address(text) }), |v| bus::shared_in(&v, source), || open_here(source, text))
}
fn open_here(source: &str, text: &str) -> Result<Shared> {
    let mut link = address(text);
    if source == "kg" {
        return crate::account::shared_kugou(&link);
    }
    if source == crate::soda::ID {
        return crate::soda::open(&link);
    }
    if let Some(id) = link.strip_prefix("digest-").and_then(|s| s.split_once("__")) {
        link = id.1.into();
    }
    if let Ok(id) = link.parse() {
        return songlists::read(source, id);
    }
    if source == "kw" && link.contains("/bodian/") {
        return bodian(&link);
    }
    for _ in 0..4 {
        if let Some(id) = listed(source, &link) {
            return songlists::read(source, id);
        }
        if platform(&link) != Some(source) {
            return Err(format!("这不是{}的歌单链接", platform_label(source)).into());
        }
        link = net::exchange(&net::secure(&link), "GET", PHONE, &[], 4 * 1024 * 1024)?.location;
        if link.is_empty() {
            break;
        }
    }
    Err("无法从该链接找到歌单".into())
}

/// Playlists of the Bodian app, which belongs to Kuwo.
fn bodian(link: &str) -> Result<Shared> {
    let number = |k: &str| digits(link, &[&format!("?{k}="), &format!("&{k}=")]);
    let (id, kind) = (number("playlistId").ok_or("无法从该链接找到歌单")?, number("source").unwrap_or(4));
    let request: String = crate::process::hex(&crate::process::random_bytes::<16>()?);
    let ask = |path: String| -> Result<Value> {
        let v = json_url_with(&format!("https://bd-api.kuwo.cn/api/{path}"), "plat: h5\r\nUser-Agent: Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/86.0.4240.198 Safari/537.36\r\n")?;
        Ok(v["data"].clone())
    };
    let mut out = Shared { source: "kw".into(), ..Default::default() };
    if kind == 5 {
        if let Ok(v) = ask(format!("ucenter/users/pub/{}?reqId={request}", number("uid").unwrap_or(id))) {
            out.author = string(&v["userInfo"]["nickname"]);
            out.name = format!("{}喜欢的音乐", out.author);
            out.cover = string(&v["userInfo"]["headImg"]);
        }
    } else if let Ok(v) = ask(format!("service/playlist/info/{id}?reqId={request}&source={kind}")) {
        out.name = string(&v["name"]);
        out.cover = string(&v["pic"]);
        out.about = string(&v["description"]);
        out.author = string(&v["creatorName"]);
        out.plays = number_of(&v["playNum"]);
    }
    for page in 1..=100 {
        let v = ask(format!("service/playlist/{id}/musicList?reqId={request}&source={kind}&pn={page}&rn=100"))?;
        let rows = v["list"].as_array().cloned().unwrap_or_default();
        out.songs.extend(rows.iter().filter_map(bodian_song));
        if rows.is_empty() || out.songs.len() as u64 >= number_of(&v["total"]) {
            break;
        }
    }
    if out.songs.is_empty() {
        return Err("歌单为空或曲目未公开".into());
    }
    Ok(out)
}
fn number_of(v: &Value) -> u64 {
    number(v).unwrap_or_default()
}
fn bodian_song(v: &Value) -> Option<Song> {
    let id = number(&v["id"])?.to_string();
    let artists = v["artists"].as_array().into_iter().flatten().map(|a| string(&a["name"])).collect::<Vec<_>>().join("、");
    let (mut types, mut quality) = (Vec::new(), json!({}));
    for audio in v["audios"].as_array().into_iter().flatten().rev() {
        let key = match string(&audio["bitrate"]).as_str() {
            "128" => "128k",
            "320" => "320k",
            "2000" => "flac",
            "4000" => "hires",
            _ => continue,
        };
        let size = string(&audio["size"]).to_uppercase();
        types.push(json!({"type":key,"size":size}));
        quality[key] = json!({"size":size});
    }
    Song::from_info(json!({"id":format!("kw_{id}"),"source":"kw","name":string(&v["name"]),"singer":artists,"interval":clock(number_of(&v["duration"])),
        "meta":{"songId":id,"songmid":id,"albumName":string(&v["album"]),"albumId":v["albumId"],"picUrl":net::secure(&string(&v["albumPic"])),"qualitys":types,"_qualitys":quality}}))
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_and_platforms() {
        let text = "分享歌单「早安」https://y.music.163.com/m/playlist?id=123&userid=9 (来自@网易云音乐)";
        assert_eq!(address(text), "https://y.music.163.com/m/playlist?id=123&userid=9");
        assert_eq!(address(" 42 "), "42");
        for (link, source) in [
            ("http://163cn.tv/abc", Some("wy")),
            ("https://i.y.qq.com/n2/m/share/details/taoge.html?id=7", Some("tx")),
            ("https://t1.kugou.com/x", Some("kg")),
            ("https://h5app.kuwo.cn/m/bodian/collection.html?playlistId=1", Some("kw")),
            ("https://c.migu.cn/00bTY6", Some("mg")),
            ("https://qishui.douyin.com/s/abc/", Some("qs")),
            ("https://www.douyin.com/video/1", None),
            ("https://notqq.com/playlist/1", None),
            ("https://evil.example/?u=qq.com", None),
            ("42", None),
        ] {
            assert_eq!(platform(link), source, "{link}");
        }
        assert_eq!(listed("wy", "https://music.163.com/#/playlist?userid=3&id=5"), Some(5));
        assert_eq!(listed("wy", "https://music.163.com/playlist/19723756/6/x"), Some(19723756));
        assert_eq!(listed("tx", "https://y.qq.com/n/ryqq/playlist/8052190267"), Some(8052190267));
        assert_eq!(listed("kw", "https://www.kuwo.cn/playlist_detail/2849349915?x=1"), Some(2849349915));
        assert_eq!(listed("mg", "https://music.migu.cn/v5/#/playlist?playlistId=221573417"), Some(221573417));
        assert_eq!(listed("mg", "https://c.migu.cn/00bTY6"), None);
        assert!(open("tx", "https://evil.example/a").is_err());
    }

    #[test]
    #[ignore = "contacts public playlists"]
    fn public_links() {
        let mut failed = Vec::new();
        let kugou = songlists::find("kg", "周杰伦", 1, 3).unwrap().items[0].id;
        for (source, link) in [
            ("wy", "https://music.163.com/#/playlist?id=3778678".to_owned()),
            ("tx", "https://y.qq.com/n/ryqq/playlist/8052190267".into()),
            ("kw", "https://www.kuwo.cn/playlist_detail/2849349915".into()),
            ("mg", "https://music.migu.cn/v3/music/playlist/161044573?page=1".into()),
            ("kg", format!("id_{kugou}")),
            ("kg", "https://www.kugou.com/songlist/gcid_3z97pdljzqz0dc/".into()),
            ("kg", "https://m.kugou.com/x?global_collection_id=collection_3_2132029040_287_0".into()),
        ] {
            match open(source, &link) {
                Ok(s) => println!("{source} {} songs, {} / {} / {} plays, cover {}", s.songs.len(), s.name, s.author, s.plays, s.cover),
                Err(e) => failed.push(format!("{link}: {e}")),
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
    }
}
