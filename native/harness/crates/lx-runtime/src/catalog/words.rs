//! Words for the search box: what many listeners search for, and how a beginning may go on.
use super::*;

/// Platforms with such words. The others borrow those of Kuwo, like the original.
pub const SOURCES: [&str; 5] = ["wy", "tx", "kg", "kw", "mg"];
const QQ: &str = "Referer: https://y.qq.com/portal/player.html\r\n";

fn words<'a>(rows: &'a Value, pick: impl Fn(&'a Value) -> String) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for word in rows.as_array().into_iter().flatten().map(pick) {
        let word = word.trim().to_owned();
        if !word.is_empty() && word.chars().count() <= 60 && !list.contains(&word) {
            list.push(word);
        }
    }
    list
}
/// `song - singer`, or the song alone.
fn song(name: String, singer: String) -> String {
    if singer.is_empty() { name } else { format!("{name} - {singer}") }
}

pub fn hot(source: &str) -> Result<Vec<String>> {
    bus::or("hot", || json!({ "source": source }), |v| bus::words_in(&v), || hot_here(source))
}
fn hot_here(source: &str) -> Result<Vec<String>> {
    let list = match source {
        "kw" => {
            let v = json_url("https://hotword.kuwo.cn/hotword.s?prod=kwplayer_ar_9.3.0.1&corp=kuwo&newver=2&vipver=9.3.0.1&source=kwplayer_ar_9.3.0.1_40.apk&p2p=1&notrace=0&uid=0&plat=kwplayer_ar&rformat=json&encoding=utf8&tabid=1")?;
            words(&v["tagvalue"], |r| string(&r["key"]))
        }
        "kg" => {
            // The signature covers these very headers.
            let v = json_url_with(
                "https://gateway.kugou.com/api/v3/search/hot_tab?signature=ee44edb9d7155821412d220bcaf509dd&appid=1005&clientver=10026&plat=0",
                "User-Agent: Android9-AndroidPhone-10020-130-0-searchrecommendprotocol-wifi\r\ndfid: 1ssiv93oVqMp27cirf2CvoF1\r\nmid: 156798703528610303473757548878786007104\r\nclienttime: 1584257267\r\nx-router: msearch.kugou.com\r\nkg-rc: 1\r\n",
            )?;
            let mut all = Vec::new();
            for tab in v["data"]["list"].as_array().into_iter().flatten() {
                all.extend(words(&tab["keywords"], |r| string(&r["keyword"])).into_iter().filter(|w| !all.contains(w)).collect::<Vec<_>>());
            }
            all
        }
        "tx" => {
            let ask = json!({
                "comm": { "ct": "19", "cv": "1803", "guid": "0", "patch": "118", "uin": "0", "wid": "0", "tmeAppID": "qqmusic", "tmeLoginType": 0 },
                "hotkey": { "module": "tencent_musicsoso_hotkey.HotkeyService", "method": "GetHotkeyForQQMusicPC", "param": { "search_id": "", "uin": 0 } },
            });
            let bytes = net::catalog_fetch("https://u.y.qq.com/cgi-bin/musicu.fcg", "POST", QQ, ask.to_string().as_bytes(), 4 << 20)?;
            let v: Value = serde_json::from_slice(&bytes)?;
            words(&v["hotkey"]["data"]["vec_hotkey"], |r| string(&r["query"]))
        }
        "wy" => {
            let v = json_url(&format!("{WY}/search/chart/detail?id=HOT_SEARCH_SONG%23%40%23"))?;
            words(&v["data"]["itemList"], |r| string(&r["searchWord"]))
        }
        "mg" => {
            let v = json_url("https://jadeite.migu.cn/music_search/v3/search/hotword")?;
            // Advertisements stand between the songs.
            words(&v["data"]["hotwords"][0]["hotwordList"], |r| if r["resourceType"] == "song" && r["url"].is_null() { string(&r["word"]) } else { String::new() })
        }
        _ => return Err("该平台没有热门搜索".into()),
    };
    if list.is_empty() { Err("平台暂未返回热门搜索".into()) } else { Ok(list) }
}

pub fn tips(source: &str, text: &str) -> Result<Vec<String>> {
    bus::or("tips", || json!({ "source": source, "text": text }), |v| bus::words_in(&v), || tips_here(source, text))
}
fn tips_here(source: &str, text: &str) -> Result<Vec<String>> {
    let q = net::encode(text);
    let mut list = match source {
        "kw" => {
            let v = json_url(&format!("https://tips.kuwo.cn/t.s?corp=kuwo&newver=3&p2p=1&notrace=0&c=mbox&w={q}&encoding=utf8&rformat=json"))?;
            words(&v["WORDITEMS"], |r| string(&r["RELWORD"]))
        }
        "kg" => {
            let v = json_url_with(&format!("https://searchtip.kugou.com/getSearchTip?MusicTipCount=10&keyword={q}"), "Referer: https://www.kugou.com/\r\n")?;
            words(&v["data"][0]["RecordDatas"], |r| string(&r["HintInfo"]))
        }
        "tx" => {
            let v = json_url_with(&format!("https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg?is_xml=0&format=json&key={q}&loginUin=0&hostUin=0&inCharset=utf8&outCharset=utf-8&notice=0&platform=yqq&needNewCode=0"), QQ)?;
            words(&v["data"]["song"]["itemlist"], |r| song(string(&r["name"]), string(&r["singer"])))
        }
        "wy" => {
            let v = json_url(&format!("{WY}/search/suggest/web?s={q}"))?;
            words(&v["result"]["songs"], |r| {
                let singers: Vec<String> = r["artists"].as_array().into_iter().flatten().map(|a| string(&a["name"])).collect();
                song(string(&r["name"]), singers.join("、"))
            })
        }
        "mg" => {
            let v = json_url(&format!("https://app.u.nf.migu.cn/pc/resource/content/tone_search_suggest/v1.0?text={q}"))?;
            let mut all = words(&v["data"]["singerList"], |r| string(&r["singerName"]));
            all.extend(words(&v["data"]["songList"], |r| string(&r["songName"])));
            all
        }
        _ => return Err("该平台没有搜索联想".into()),
    };
    list.truncate(10);
    Ok(list)
}

#[test]
#[ignore = "asks the real platforms"]
fn every_platform_has_words() {
    std::thread::scope(|s| {
        for source in SOURCES {
            s.spawn(move || {
                let hot = hot(source).unwrap_or_else(|e| panic!("{source} hot: {e}"));
                let tips = tips(source, "周杰").unwrap_or_else(|e| panic!("{source} tips: {e}"));
                println!("{source}: {} hot, first {:?}; tips {tips:?}", hot.len(), &hot[..3.min(hot.len())]);
                assert!(hot.len() > 5 && !tips.is_empty(), "{source}");
            });
        }
    });
}
