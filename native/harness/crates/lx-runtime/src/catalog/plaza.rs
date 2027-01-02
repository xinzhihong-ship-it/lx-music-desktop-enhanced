//! The playlist square of each platform: orders, categories and pages of playlists.
use super::*;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tag {
    pub id: String,
    pub name: String,
}
#[derive(Debug, Clone, Default)]
pub struct Tags {
    pub hot: Vec<Tag>,
    pub groups: Vec<(String, Vec<Tag>)>,
}
#[derive(Debug, Default)]
pub struct Lists {
    pub items: Vec<OnlineSonglistItem>,
    pub more: bool,
}

/// Same order as the search tabs of the original.
pub const SOURCES: [&str; 6] = ["kw", "kg", "tx", "wy", "mg", "qs"];

/// Identifier and name of each order, the usual one first.
pub fn sorts(source: &str) -> &'static [(&'static str, &'static str)] {
    match source {
        "kw" => &[("new", "最新"), ("hot", "最热")],
        "kg" => &[("5", "推荐"), ("6", "最热"), ("7", "最新"), ("3", "热藏"), ("8", "飙升")],
        "tx" => &[("5", "最热"), ("2", "最新")],
        "wy" => &[("hot", "最热")],
        "mg" | "qs" => &[("recommend", "推荐")],
        _ => bus::platform(source).map_or(&[], |p| p.sorts),
    }
}
/// Every platform with a square, those of plugins last.
pub fn sources() -> Vec<&'static str> {
    SOURCES.into_iter().chain(bus::platforms().into_iter().map(|p| p.id).filter(|id| bus::does("plaza", id))).collect()
}

const KUWO: &str = "https://wapi.kuwo.cn/api/pc/classify/playlist";
const KUWO_ID: &str = "loginUid=0&loginSid=0&appUid=76039576";
/// This host has no TLS.
const KUGOU: &str = "http://www2.kugou.kugou.com/yueku/v9/special/getSpecial";
const MIGU: &str = "https://app.c.nf.migu.cn/pc";

fn qq(request: Value) -> Result<Value> {
    let data = net::encode(&request.to_string());
    json_url_with(
        &format!("https://u.y.qq.com/cgi-bin/musicu.fcg?loginUin=0&hostUin=0&format=json&inCharset=utf-8&outCharset=utf-8&notice=0&platform=wk_v15.json&needNewCode=0&data={data}"),
        "Referer: https://y.qq.com/\r\n",
    )
}
fn migu(path: &str) -> Result<Value> {
    migu_json(&format!("{MIGU}{path}"))
}

/// Identifiers are texts or numbers, depending on the platform.
fn text(v: &Value) -> String {
    if v.is_number() { v.to_string() } else { string(v) }
}
fn tag(id: &Value, name: &Value) -> Option<Tag> {
    let tag = Tag { id: text(id), name: string(name).trim().to_owned() };
    (!tag.id.is_empty() && !tag.name.is_empty()).then_some(tag)
}
fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    // Kugou numbers its rows, `{"0":…,"1":…}`.
    v.as_array().into_iter().flatten().chain(v.as_object().into_iter().flat_map(|o| o.values()))
}

/// The categories of a platform.
pub fn tags(source: &str) -> Result<Tags> {
    if bus::platform(source).is_some() && !bus::does("tags", source) {
        return Ok(Tags::default());
    }
    bus::or("tags", || json!({ "source": source }), |v| Ok(bus::tags_in(&v)), || tags_here(source))
}
fn tags_here(source: &str) -> Result<Tags> {
    let mut out = Tags::default();
    match source {
        "kw" => {
            let kuwo = |v: &Value| tag(&json!(format!("{}-{}", text(&v["id"]), text(&v["digest"]))), &v["name"]);
            let all = json_url(&format!("{KUWO}/getTagList?cmd=rcm_keyword_playlist&user=0&prod=kwplayer_pc_9.0.5.0&vipver=9.0.5.0&source=kwplayer_pc_9.0.5.0&{KUWO_ID}"))?;
            out.groups = rows(&all["data"]).map(|g| (string(&g["name"]), rows(&g["data"]).filter_map(kuwo).collect())).collect();
            if let Ok(hot) = json_url(&format!("{KUWO}/getRcmTagList?{KUWO_ID}")) {
                out.hot = rows(&hot["data"][0]["data"]).filter_map(kuwo).collect();
            }
        }
        "kg" => {
            let v = json_url(&format!("{KUGOU}?is_smarty=1&"))?;
            let mut hot: Vec<_> = rows(&v["data"]["hotTag"]["data"]).collect();
            hot.sort_by_key(|t| number(&t["sort"]));
            out.hot = hot.into_iter().filter_map(|t| tag(&t["special_id"], &t["special_name"])).collect();
            let groups = v["data"]["tagids"].as_object().ok_or("酷狗暂未返回歌单分类")?;
            out.groups = groups.iter().map(|(name, g)| (name.clone(), rows(&g["data"]).filter_map(|t| tag(&t["id"], &t["name"])).collect())).collect();
        }
        "tx" => {
            let v = qq(json!({"tags":{"method":"get_all_categories","param":{"qq":""},"module":"playlist.PlaylistAllCategoriesServer"}}))?;
            out.groups = rows(&v["tags"]["data"]["v_group"])
                .map(|g| (string(&g["group_name"]), rows(&g["v_item"]).filter_map(|t| tag(&t["id"], &t["name"])).collect()))
                .collect();
            if let Ok(page) = net::catalog_fetch("https://c.y.qq.com/node/pc/wk_v15/category_playlist.html", "GET", "", &[], 1024 * 1024) {
                out.hot = qq_hot(&String::from_utf8_lossy(&page));
            }
        }
        "wy" => {
            let v = crate::account::netease_web("/weapi/playlist/catalogue", &json!({}), "网易云暂未返回歌单分类")?;
            for (key, name) in v["categories"].as_object().into_iter().flatten() {
                let list = rows(&v["sub"]).filter(|t| text(&t["category"]) == *key).filter_map(|t| tag(&t["name"], &t["name"])).collect();
                out.groups.push((string(name), list));
            }
            if let Ok(hot) = crate::account::netease_web("/weapi/playlist/hottags", &json!({}), "") {
                out.hot = rows(&hot["tags"]).filter_map(|t| tag(&t["playlistTag"]["name"], &t["playlistTag"]["name"])).collect();
            }
        }
        "mg" => {
            let v = migu("/v1.0/template/musiclistplaza-taglist/release")?;
            let mut groups = rows(&v["data"]).map(|g| {
                (string(&g["header"]["title"]), rows(&g["content"]).filter_map(|t| tag(&t["texts"][1], &t["texts"][0])).collect::<Vec<_>>())
            });
            out.hot = groups.next().map(|g| g.1).unwrap_or_default();
            out.groups = groups.collect();
        }
        "qs" => {
            let named = |names: &[&str]| names.iter().map(|n| Tag { id: n.to_string(), name: n.to_string() }).collect::<Vec<_>>();
            out.hot = named(&["抖音热歌", "华语", "粤语", "国风", "车载", "助眠"]);
            out.groups = crate::soda::TOPICS.iter().map(|(name, tags)| (name.to_string(), named(tags))).collect();
        }
        _ => return Err("不支持该歌单平台".into()),
    }
    out.groups.retain(|g| !g.1.is_empty());
    if out.groups.is_empty() {
        return Err("平台没有返回歌单分类".into());
    }
    Ok(out)
}
/// `<a … class="c_bg_link js_tag_item" data-id="3270">门店音乐</a>`
fn qq_hot(html: &str) -> Vec<Tag> {
    html.split("js_tag_item\" data-id=\"")
        .skip(1)
        .filter_map(|part| {
            let (id, rest) = part.split_once("\">")?;
            let (name, _) = rest.split_once('<')?;
            id.bytes().all(|b| b.is_ascii_digit()).then(|| tag(&json!(id), &json!(name)))?
        })
        .collect()
}

/// `1725.4万`, or a plain number.
fn plays(v: &Value) -> u64 {
    let written = text(v);
    let (value, unit) = match written.trim() {
        t if t.ends_with('亿') => (t.trim_end_matches('亿'), 1e8),
        t if t.ends_with('万') => (t.trim_end_matches('万'), 1e4),
        t => (t, 1.),
    };
    value.parse::<f64>().map_or(0, |n| (n * unit).round().max(0.) as u64)
}

/// Seconds since 1970 from seconds, milliseconds, `2026-12-23 10:00:00` or `20261223125004`. The platforms
/// count days in China.
pub(crate) fn moment(v: &Value) -> u64 {
    let written = text(v);
    let digits: String = written.chars().filter(char::is_ascii_digit).collect();
    let date = written.contains('-') && digits.len() >= 8 || digits.len() == 14 && digits.starts_with("20");
    let n: u64 = digits.parse().unwrap_or(0);
    let seconds = if date {
        let part = |from: usize, to: usize| digits.get(from..to).and_then(|p| p.parse::<i64>().ok()).unwrap_or(0);
        let (y, m, d) = (part(0, 4), part(4, 6), part(6, 8));
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return 0;
        }
        let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
        let days = y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 1 - 719_468;
        (days * 86400 + part(8, 10) * 3600 + part(10, 12) * 60 + part(12, 14) - 8 * 3600).max(0) as u64
    } else if digits.len() == 13 {
        n / 1000
    } else {
        n
    };
    // Nothing here is older than the platforms.
    if (946_684_800..4_102_444_800).contains(&seconds) { seconds } else { 0 }
}

/// What some platforms only say about a single playlist.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Detail {
    pub created: u64,
    pub updated: u64,
    pub plays: u64,
    pub tracks: u64,
    pub author: String,
}
/// Whether pages of this platform leave the dates out: those of the square, or those of a search.
pub fn has_details(source: &str) -> bool {
    matches!(source, "kw" | "mg" | "wy")
}
pub fn detail(source: &str, id: u64) -> Result<Detail> {
    if source == "kw" {
        let v = json_url(&format!("https://nplserver.kuwo.cn/pl.svc?op=getlistinfo&pid={id}&pn=0&rn=0&encode=utf8&keyset=pl2012&identity=kuwo&newver=1"))?;
        return Ok(Detail { created: moment(&v["ctime"]), updated: moment(&v["abstime"]), plays: plays(&v["playnum"]), ..Default::default() });
    }
    if source == "wy" {
        let v = json_url(&format!("{WY}/v6/playlist/detail?id={id}&n=0&s=0"))?;
        let v = &v["playlist"];
        return Ok(Detail { created: moment(&v["createTime"]), updated: moment(&v["updateTime"]), plays: plays(&v["playCount"]), tracks: number(&v["trackCount"]).unwrap_or(0), author: string(&v["creator"]["nickname"]) });
    }
    let v = migu_json(&format!("https://c.musicapp.migu.cn/MIGUM3.0/resource/playlist/v2.0?playlistId={id}"))?;
    let v = &v["data"];
    let published = moment(&v["publishTime"]);
    let created = if published == 0 { moment(&v["createTime"]) } else { published };
    Ok(Detail { created, updated: 0, plays: plays(&v["opNumItem"]["playNum"]), tracks: number(&v["musicNum"]).unwrap_or(0), author: string(&v["ownerName"]) })
}

const SIZE: u64 = 36;
/// Last page eligible for a rolling window when local sorting needs several
/// numbered pages. User-provided catalogues retain their sequential calls.
pub fn batch_end(source: &str, sort: &str, tag: &str, page: u64, goal: u64) -> u64 {
    if source != "mg" || goal <= page {
        return page;
    }
    let end = goal.min(page.saturating_add(4));
    if (page..=end).any(|n| bus::takes("plaza", &json!({"source":source, "sort":sort, "tag":tag, "page":n}))) {
        return page;
    }
    end
}

#[test]
fn migu_groups_only_the_pages_requested_for_sorting() {
    assert_eq!(batch_end("mg", "recommend", "", 1, 0), 1);
    assert_eq!(batch_end("mg", "recommend", "", 1, 5), 5);
    assert_eq!(batch_end("mg", "recommend", "", 1, 12), 5);
    assert_eq!(batch_end("mg", "recommend", "", 4, 5), 5);
    assert_eq!(batch_end("mg", "recommend", "", 5, 5), 5);
    assert_eq!(batch_end("wy", "hot", "", 1, 5), 1);
}

/// A page of playlists. An empty `tag` means all of them.
pub fn lists(source: &str, sort: &str, tag: &str, page: u64) -> Result<Lists> {
    let page = page.clamp(1, 1000);
    let sort = sorts(source).iter().find(|s| s.0 == sort).or(sorts(source).first()).ok_or("不支持该歌单平台")?.0;
    let ask = || json!({ "source": source, "sort": sort, "tag": tag, "page": page });
    let read = |v: Value| bus::lists_in(&v, source, page, SIZE).map(|found| Lists { more: if v["more"].is_boolean() { v["more"] == true } else { found.total > page * SIZE }, items: found.items });
    bus::or("plaza", ask, read, || lists_here(source, sort, tag, page))
}
fn lists_here(source: &str, sort: &str, tag: &str, page: u64) -> Result<Lists> {
    if source == "qs" {
        let (items, more) = crate::soda::lists(if tag.is_empty() { "热门歌单" } else { tag }, page)?;
        return Ok(Lists { items, more });
    }
    if !tag.is_empty() && source != "wy" && !tag.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
        return Err("歌单分类无效".into());
    }
    let mut out = Lists::default();
    let mut add = |id: &Value, name: &Value, author: &Value, cover: &Value, count: &Value, play: &Value, created: &Value, updated: &Value| {
        let (Some(id), name) = (number(id).filter(|n| *n > 0), string(name)) else { return };
        if name.trim().is_empty() || out.items.iter().any(|i: &OnlineSonglistItem| i.id == id) {
            return;
        }
        out.items.push(OnlineSonglistItem {
            source: source.into(),
            id,
            name: plain(&name),
            author: plain(&string(author)),
            play_count: plays(play),
            track_count: number(count).unwrap_or_default(),
            cover: Some(string(cover)).filter(|c| c.starts_with("http")).unwrap_or_default(),
            created: moment(created),
            updated: moment(updated),
        });
    };
    let total = match source {
        "kw" => {
            let (id, kind) = tag.split_once('-').unwrap_or((tag, ""));
            if kind == "43" {
                // A page made by hand, with albums and singers between the playlists.
                if page > 1 {
                    return Ok(out);
                }
                let v = json_url(&format!("https://mobileinterfaces.kuwo.cn/er.s?type=get_pc_qz_data&f=web&id={id}&prod=pc"))?;
                for item in rows(&v).filter(|g| !string(&g["label"]).is_empty()).flat_map(|g| rows(&g["list"])).filter(|i| text(&i["digest"]) == "8") {
                    add(&item["id"], &item["name"], &item["uname"], &item["img"], &item["total"], &item["listencnt"], &Value::Null, &Value::Null);
                }
                0
            } else {
                let v = json_url(&if id.is_empty() {
                    format!("{KUWO}/getRcmPlayList?{KUWO_ID}&pn={page}&rn={SIZE}&order={sort}")
                } else {
                    format!("{KUWO}/getTagPlayList?{KUWO_ID}&pn={page}&id={id}&rn={SIZE}")
                })?;
                for item in rows(&v["data"]["data"]).filter(|i| text(&i["digest"]) == "8") {
                    add(&item["id"], &item["name"], &item["uname"], &item["img"], &item["total"], &item["listencnt"], &Value::Null, &Value::Null);
                }
                number(&v["data"]["total"]).unwrap_or_default().div_ceil(SIZE)
            }
        }
        "kg" => {
            let v = json_url(&format!("{KUGOU}?is_ajax=1&cdn=cdn&t={sort}&c={tag}&p={page}"))?;
            for item in rows(&v["special_db"]) {
                let play = [&item["total_play_count"], &item["play_count"]].into_iter().find(|v| plays(v) > 0).unwrap_or(&Value::Null);
                add(&item["specialid"], &item["specialname"], &item["nickname"], &item["img"], &item["songcount"], play, &item["publish_time"], &Value::Null);
            }
            // Says how many there are on another page only. Pages stay empty after the last one.
            u64::MAX
        }
        "tx" if tag.is_empty() => {
            let order = sort.parse::<u64>().unwrap_or(5);
            let v = qq(json!({"comm":{"cv":1602,"ct":20},"playlist":{"method":"get_playlist_by_tag","module":"playlist.PlayListPlazaServer",
                "param":{"id":10000000,"sin":SIZE*(page-1),"size":SIZE,"order":order,"cur_page":page}}}))?;
            let data = &v["playlist"]["data"];
            for item in rows(&data["v_playlist"]) {
                let count = json!(item["song_ids"].as_array().map_or(0, Vec::len));
                add(&item["tid"], &item["title"], &item["creator_info"]["nick"], &item["cover_url_medium"], &count, &item["access_num"], &item["create_time"], &item["modify_time"]);
            }
            number(&data["total"]).unwrap_or_default().div_ceil(SIZE)
        }
        "tx" => {
            let id = tag.parse::<u64>().map_err(|_| "歌单分类无效")?;
            let v = qq(json!({"comm":{"cv":1602,"ct":20},"playlist":{"method":"get_category_content","module":"playlist.PlayListCategoryServer",
                "param":{"titleid":id,"caller":"0","category_id":id,"size":SIZE,"page":page-1,"use_page":1}}}))?;
            let content = &v["playlist"]["data"]["content"];
            for item in rows(&content["v_item"]).map(|i| &i["basic"]) {
                let cover = ["medium_url", "default_url"].iter().map(|k| &item["cover"][k]).find(|c| !string(c).is_empty()).unwrap_or(&Value::Null);
                add(&item["tid"], &item["title"], &item["creator"]["nick"], cover, &item["song_cnt"], &item["play_cnt"], &item["create_time"], &item["modify_time"]);
            }
            number(&content["total_cnt"]).unwrap_or_default().div_ceil(SIZE)
        }
        "wy" => {
            let cat = if tag.is_empty() { "全部" } else { tag };
            let v = crate::account::netease_web(
                "/weapi/playlist/list",
                &json!({"cat":cat,"order":sort,"limit":SIZE,"offset":SIZE*(page-1),"total":true}),
                "网易云暂未返回歌单",
            )?;
            for item in rows(&v["playlists"]) {
                add(&item["id"], &item["name"], &item["creator"]["nickname"], &item["coverImgUrl"], &item["trackCount"], &item["playCount"], &item["createTime"], &item["updateTime"]);
            }
            number(&v["total"]).unwrap_or_default().div_ceil(SIZE)
        }
        "mg" => {
            let v = migu(&if tag.is_empty() {
                format!("/bmw/page-data/playlist-square-recommend/v1.0?templateVersion=2&pageNo={page}")
            } else {
                format!("/v1.0/template/musiclistplaza-listbytag/release?pageNumber={page}&templateVersion=2&tagId={tag}")
            })?;
            if tag.is_empty() {
                fn walk<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
                    for item in rows(v) {
                        if item["contents"].is_array() {
                            walk(&item["contents"], out)
                        } else if text(&item["resType"]) == "2021" {
                            out.push(item)
                        }
                    }
                }
                let mut found = Vec::new();
                walk(&v["data"]["contents"], &mut found);
                for item in found {
                    add(&item["resId"], &item["txt"], &Value::Null, &item["img"], &Value::Null, &Value::Null, &Value::Null, &Value::Null);
                }
            } else {
                for item in rows(&v["data"]["contentItemList"]).flat_map(|g| rows(&g["itemList"])).filter(|i| text(&i["logEvent"]["contentType"]) == "2021") {
                    add(&item["logEvent"]["contentId"], &item["title"], &Value::Null, &item["imageUrl"], &Value::Null, &item["barList"][0]["title"], &Value::Null, &Value::Null);
                }
            }
            u64::MAX
        }
        _ => return Err("不支持该歌单平台".into()),
    };
    out.more = !out.items.is_empty() && page < total;
    Ok(out)
}
/// Names come with HTML entities from some platforms.
fn plain(text: &str) -> String {
    let mut out = text.trim().to_owned();
    if out.contains('&') {
        for (from, to) in [("&nbsp;", " "), ("&#39;", "'"), ("&apos;", "'"), ("&quot;", "\""), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")] {
            out = out.replace(from, to);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_counts_and_names() {
        assert_eq!(plays(&json!("1725.4万")), 17_254_000);
        assert_eq!((plays(&json!("1.2亿")), plays(&json!(35)), plays(&json!("35")), plays(&Value::Null)), (120_000_000, 35, 35, 0));
        // 2026-12-23 12:50:04 in China, and midnight of that day.
        assert_eq!((moment(&json!("20261223125004")), moment(&json!("2026-12-23"))), (1_798_001_404, 1_797_955_200));
        assert_eq!((moment(&json!(1_797_820_059u64)), moment(&json!(1_797_820_059_123u64)), moment(&json!("1797820059"))), (1_797_820_059, 1_797_820_059, 1_797_820_059));
        assert_eq!((moment(&json!(0)), moment(&json!("")), moment(&Value::Null), moment(&json!("0000-00-00"))), (0, 0, 0, 0));
        assert_eq!(plain("a&amp;b &quot;c&quot;"), "a&b \"c\"");
        let html = r#"<a href="x" class="c_bg_link js_tag_item" data-id="3270">门店音乐</a> <a class="c_bg_link js_tag_item" data-id="59">经典老歌</a>"#;
        assert_eq!(qq_hot(html).iter().map(|t| (t.id.as_str(), t.name.as_str())).collect::<Vec<_>>(), [("3270", "门店音乐"), ("59", "经典老歌")]);
        assert!(lists("kw", "", "1&x=2", 1).is_err());
        assert!(lists("bili", "", "", 1).is_err());
    }

    #[test]
    #[ignore = "contacts public playlist squares"]
    fn reads_every_square() {
        let work = SOURCES.map(|source| {
            std::thread::spawn(move || -> std::result::Result<String, String> {
                let run = || -> Result<String> {
                    let tags = tags(source)?;
                    let mut note = format!("{source}: {} hot, {:?}", tags.hot.len(), tags.groups.iter().map(|g| (g.0.as_str(), g.1.len())).collect::<Vec<_>>());
                    let first = tags.hot.first().ok_or("no hot tags")?.id.clone();
                    let special = tags.groups[0].1[0].id.clone();
                    for (sort, tag, page) in sorts(source).iter().map(|s| (s.0, String::new(), 1)).chain([(sorts(source)[0].0, String::new(), 2), (sorts(source)[0].0, first.clone(), 1), (sorts(source)[0].0, first, 2), (sorts(source)[0].0, special, 1)]) {
                        let got = lists(source, sort, &tag, page)?;
                        let one = got.items.first().ok_or_else(|| format!("{sort} {tag} {page} is empty"))?;
                        note += &format!("\n   {sort} [{tag}] {page}: {} more {} | {} | {} | {} plays, {} songs {} {:?}", got.items.len(), got.more, one.name, one.author, one.play_count, one.track_count, !one.cover.is_empty(), if has_details(source) { detail(source, one.id).map(|d| (d.created, d.updated)).map_err(|e| e.to_string())? } else { (one.created, one.updated) });
                    }
                    Ok(note)
                };
                run().map_err(|e| format!("{source}: {e}"))
            })
        });
        let done = work.map(|w| w.join().unwrap());
        for d in &done {
            println!("{}", d.as_ref().unwrap_or_else(|e| e));
        }
        assert!(done.iter().all(|d| d.is_ok()));
    }
}
