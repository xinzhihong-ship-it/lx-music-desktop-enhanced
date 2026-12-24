use super::*;

fn qq_json(url: &str) -> Result<Value> {
    let bytes = net::catalog_fetch(
        url,
        "GET",
        "Referer: https://y.qq.com/\r\n",
        &[],
        10 * 1024 * 1024,
    )?;
    let data: Value = serde_json::from_str(&String::from_utf8_lossy(&bytes))?;
    if data["code"] != 0 {
        return Err("QQ音乐暂未返回歌单".into());
    }
    Ok(data)
}

/// Playlists on one platform. No match is an empty page.
pub fn find(source: &str, text: &str, page: u64, size: u64) -> Result<Page<OnlineSonglistItem>> {
    let ask = || json!({ "source": source, "text": text, "page": page, "size": size });
    bus::or("songlists", ask, |v| bus::lists_in(&v, source, page, size), || find_here(source, text, page, size))
}
fn find_here(source: &str, text: &str, page: u64, size: u64) -> Result<Page<OnlineSonglistItem>> {
    if source == crate::soda::ID {
        let (items, more) = crate::soda::lists(text, page)?;
        // It does not say how many there are.
        return Ok(Page { total: (page + u64::from(more)) * size, items, note: "" });
    }
    let (q, page) = (net::encode(text), page.clamp(1, 1000));
    let from = page - 1;
    let (v, total) = match source {
        "wy" => (json_url(&format!("{WY}/search/get?s={q}&type=1000&limit={size}&offset={}", from * size))?, "/result/playlistCount"),
        "tx" => (qq_json(&format!("https://c.y.qq.com/soso/fcgi-bin/client_music_search_songlist?page_no={from}&num_per_page={size}&format=json&query={q}&remoteplace=txt.yqq.playlist&inCharset=utf8&outCharset=utf-8"))?, "/data/sum"),
        // `api/v3/search/special` is empty most of the time.
        "kg" => (json_url(&format!("https://songsearch.kugou.com/special_search?keyword={q}&page={page}&pagesize={size}&platform=WebFilter"))?, "/data/total"),
        "kw" => (json_url(&format!("https://search.kuwo.cn/r.s?all={q}&pn={from}&rn={size}&rformat=json&encoding=utf8&ft=playlist&client=kt&vermerge=1&mobi=1"))?, "/TOTAL"),
        "mg" => (migu_search_json(text, &q, page, true)?, "/songListResultData/totalCount"),
        _ => return Err("不支持该歌单平台".into()),
    };
    Ok(Page { items: parse_cards(source, &v)?, total: v.pointer(total).and_then(number).unwrap_or_default(), note: "" })
}

fn parse_cards(source: &str, data: &Value) -> Result<Vec<OnlineSonglistItem>> {
    let (path, id, name, author, plays, count) = match source {
        "wy" => (
            "/result/playlists",
            "id",
            "name",
            "/creator/nickname",
            "playCount",
            "trackCount",
        ),
        "tx" => (
            "/data/list",
            "dissid",
            "dissname",
            "/creator/name",
            "listennum",
            "song_count",
        ),
        "kg" => (
            "/data/lists",
            "specialid",
            "specialname",
            "/nickname",
            "total_play_count",
            "song_count",
        ),
        "kw" => (
            "/abslist",
            "playlistid",
            "name",
            "/nickname",
            "playcnt",
            "songnum",
        ),
        "mg" => (
            "/songListResultData/result",
            "id",
            "name",
            "/userName",
            "playNum",
            "musicNum",
        ),
        _ => return Err("不支持该歌单平台".into()),
    };
    // Platforms leave the list out when there is no match.
    let none = Vec::new();
    let parent = path.rsplit_once('/').map_or("", |p| p.0);
    let rows = match data.pointer(path).and_then(Value::as_array) {
        Some(rows) => rows,
        None if data.pointer(parent).is_some_and(Value::is_object) => &none,
        None => return Err("平台没有返回歌单列表".into()),
    };
    let mut seen = std::collections::HashSet::new();
    let cards = rows
        .iter()
        .filter_map(|row| {
            let id = number(&row[id]).filter(|n| *n > 0)?;
            let name = string(&row[name]);
            if name.trim().is_empty() || !seen.insert(id) {
                return None;
            }
            Some(OnlineSonglistItem {
                source: source.into(),
                id,
                name,
                author: row.pointer(author).map(string).unwrap_or_default(),
                play_count: number(&row[plays]).unwrap_or_default(),
                track_count: number(&row[count]).unwrap_or_default(),
                cover: ["coverImgUrl", "imgurl", "img", "pic", "musicListPicUrl"]
                    .iter()
                    .map(|key| string(&row[*key]))
                    .find(|url| url.starts_with("http"))
                    .map(|url| if source == "kg" { url.replacen("/150/", "/240/", 1) } else { url })
                    .unwrap_or_default(),
                created: ["createtime", "createTime", "publish_time", "publishtime"].iter().map(|key| plaza::moment(&row[*key])).max().unwrap_or(0),
                updated: ["modify_time", "updateTime"].iter().map(|key| plaza::moment(&row[*key])).max().unwrap_or(0),
            })
        })
        .collect::<Vec<_>>();
    Ok(cards)
}

/// The length Migu insists on.
const PAGE: u64 = 30;
/// One page of playlists of these platforms, and whether another one follows. The platforms take turns.
pub fn find_everywhere(sources: &[String], text: &str, page: u64) -> Result<(Vec<OnlineSonglistItem>, bool)> {
    // Some platforms have songs only. They say so when nobody else is asked.
    let with: Vec<String> = sources.iter().filter(|s| plaza::SOURCES.contains(&s.as_str())).cloned().collect();
    let pages = everywhere(if with.is_empty() { sources } else { &with }, |s| find(s, text, page, PAGE))?;
    let more = pages.iter().any(|p| !p.items.is_empty() && p.total > page * PAGE);
    let mut rows: Vec<_> = pages.into_iter().map(|p| p.items.into_iter()).collect();
    let mut items = Vec::new();
    loop {
        let before = items.len();
        items.extend(rows.iter_mut().filter_map(Iterator::next));
        if items.len() == before {
            return Ok((items, more));
        }
    }
}

fn netease_tracks(list: &Value, fetch: impl Fn(&[u64]) -> Result<Value>) -> Result<Vec<Song>> {
    use std::collections::HashMap;
    let initial = list["tracks"].as_array().ok_or("平台没有返回歌单曲目")?;
    let Some(ids) = list["trackIds"].as_array().filter(|ids| !ids.is_empty()) else {
        return Ok(initial.iter().filter_map(wy).collect());
    };
    let mut tracks = HashMap::new();
    for row in initial {
        if let (Some(id), Some(song)) = (number(&row["id"]), wy(row)) {
            tracks.insert(id, song);
        }
    }
    let order = ids
        .iter()
        .filter_map(|row| number(&row["id"]))
        .take(10_000)
        .collect::<Vec<_>>();
    let missing = order
        .iter()
        .copied()
        .filter(|id| !tracks.contains_key(id))
        .collect::<Vec<_>>();
    for batch in missing.chunks(200) {
        let extra = fetch(batch)?;
        for row in extra["songs"].as_array().ok_or("无法获取歌单曲目信息")? {
            if let (Some(id), Some(song)) = (number(&row["id"]), wy(row)) {
                tracks.insert(id, song);
            }
        }
    }
    Ok(order
        .into_iter()
        .filter_map(|id| tracks.remove(&id))
        .collect())
}

pub fn open_songlist(source: &str, id: u64) -> Result<Vec<Song>> {
    Ok(read(source, id)?.songs)
}
/// A playlist by its number, with all its songs.
pub(crate) fn read(source: &str, id: u64) -> Result<Shared> {
    if id == 0 {
        return Err("歌单 ID 无效".into());
    }
    bus::or("songlist", || json!({ "source": source, "id": bus::list_text(source, id) }), |v| bus::shared_in(&v, source), || read_here(source, id))
}
fn read_here(source: &str, id: u64) -> Result<Shared> {
    if source == crate::soda::ID {
        return crate::soda::playlist(id);
    }
    let mut out = Shared { source: source.into(), ..Default::default() };
    let mut describe = |v: &Value, keys: [&str; 5]| {
        let text = |k: &str| v.pointer(k).map(string).unwrap_or_default();
        out.name = text(keys[0]);
        out.cover = net::secure(&text(keys[1]).replace("{size}", "240"));
        out.about = text(keys[2]).replace("<br>", "\n");
        out.author = text(keys[3]);
        out.plays = v.pointer(keys[4]).and_then(number).unwrap_or_default();
    };
    if source == "wy" {
        let data = json_url(&format!("{WY}/v6/playlist/detail?id={id}&n=500"))?;
        let list = &data["playlist"];
        describe(list, ["/name", "/coverImgUrl", "/description", "/creator/nickname", "/playCount"]);
        out.songs = netease_tracks(list, |batch| {
            let query = net::encode(&serde_json::to_string(batch)?);
            json_url(&format!("{WY}/song/detail?ids={query}"))
        })?;
        if out.songs.is_empty() {
            return Err("歌单为空或曲目未公开".into());
        }
        return Ok(out);
    }
    // Two platforms describe a list apart from its songs. Songs matter more than that.
    match source {
        "mg" => {
            if let Ok(v) = json_url(&format!("https://c.musicapp.migu.cn/MIGUM3.0/resource/playlist/v2.0?playlistId={id}")) {
                describe(&v["data"], ["/title", "/imgItem/img", "/summary", "/ownerName", "/opNumItem/playNum"]);
            }
        }
        "kg" => {
            if let Ok(v) = json_url(&format!("https://mobiles.kugou.com/api/v3/special/info?specialid={id}")) {
                describe(&v["data"], ["/specialname", "/imgurl", "/intro", "/nickname", "/playcount"]);
            }
        }
        _ => {}
    }
    let mut songs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for page in 1..=200 {
        let (v, path, total, parse): (Value, &str, &str, fn(&Value) -> Option<Song>) = match source {
            "tx" => (qq_json(&format!("https://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg?type=1&json=1&utf8=1&onlysong=0&new_format=1&disstid={id}&loginUin=0&hostUin=0&format=json&inCharset=utf8&outCharset=utf-8&notice=0&platform=yqq.json&needNewCode=0"))?, "/cdlist/0/songlist", "", tx_song),
            "kg" => (json_url(&format!("https://mobiles.kugou.com/api/v3/special/song?specialid={id}&page={page}&pagesize=500"))?, "/data/info", "/data/total", kg_song),
            "kw" => (json_url(&format!("https://nplserver.kuwo.cn/pl.svc?op=getlistinfo&pid={id}&pn={}&rn=500&encode=utf-8&keyset=pl2012&identity=kuwo&vipver=MUSIC_9.1.1.2_BCS2&newver=1",page-1))?, "/musiclist", "/total", kw),
            "mg" => (json_url(&format!("https://app.c.nf.migu.cn/MIGUM3.0/resource/playlist/song/v2.0?pageNo={page}&pageSize=50&playlistId={id}"))?, "/data/songList", "/data/totalCount", mg_song),
            _ => return Err("不支持该歌单平台".into()),
        };
        if page == 1 {
            match source {
                "tx" => describe(&v["cdlist"][0], ["/dissname", "/logo", "/desc", "/nickname", "/visitnum"]),
                "kw" => describe(&v, ["/title", "/pic", "/info", "/uname", "/playnum"]),
                _ => {}
            }
        }
        let rows = v
            .pointer(path)
            .and_then(Value::as_array)
            .ok_or("平台没有返回歌单曲目")?;
        let before = songs.len();
        songs.extend(
            rows.iter()
                .filter_map(parse)
                .filter(|song| seen.insert(song.key())),
        );
        if before == songs.len()
            || songs.len() as u64 >= v.pointer(total).and_then(number).unwrap_or_default()
        {
            break;
        }
    }
    if songs.is_empty() {
        return Err("歌单为空或曲目未公开".into());
    }
    out.songs = songs;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn netease_fills_missing_tracks_in_playlist_order() {
        let list = json!({
            "trackIds": [{"id":1},{"id":2},{"id":3},{"id":4}],
            "tracks": [{"id":1, "name":"A", "ar":[]}]
        });
        let songs = netease_tracks(&list, |ids| {
            assert_eq!(ids, &[2, 3, 4]);
            Ok(json!({"songs":[{"id":4,"name":"D","artists":[]},{"id":2,"name":"B","artists":[]}]}))
        })
        .unwrap();
        assert_eq!(
            songs.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["A", "B", "D"]
        );
    }

    #[test]
    fn playlist_cards_keep_provider_and_id() {
        for (src, v) in [
            (
                "wy",
                json!({"result":{"playlists":[{"id":123,"name":"A","trackCount":7}]}}),
            ),
            (
                "tx",
                json!({"data":{"list":[{"dissid":"123","dissname":"A","song_count":7}]}}),
            ),
            (
                "kg",
                json!({"data":{"lists":[{"specialid":123,"specialname":"A","song_count":7}]}}),
            ),
            (
                "kw",
                json!({"abslist":[{"playlistid":"123","name":"A","songnum":"7"}]}),
            ),
            (
                "mg",
                json!({"songListResultData":{"result":[{"id":"123","name":"A","musicNum":"7"}]}}),
            ),
        ] {
            let cards = parse_cards(src, &v).unwrap();
            assert_eq!(cards.len(), 1);
            assert_eq!(
                (cards[0].source.as_str(), cards[0].id, cards[0].track_count),
                (src, 123, 7)
            );
        }
        assert!(parse_cards("tx", &json!({"result":{"playlists":[]}})).is_err());
        assert!(parse_cards("tx", &json!({"data":{}})).unwrap().is_empty());
        assert!(open_songlist("all", 123).is_err());
    }

    #[test]
    #[ignore = "contacts public playlists"]
    fn public_playlists() {
        let mut failed = Vec::new();
        for src in ["wy", "tx", "kg", "kw", "mg"] {
            let result = find(src, "周杰伦", 1, 24).and_then(|page| {
                let cards = page.items;
                let first = &cards[0];
                println!(
                    "{src} {} cards, first {} {}",
                    cards.len(),
                    first.id,
                    first.name
                );
                open_songlist(src, first.id)
            });
            match result {
                Ok(songs) => {
                    println!("{src} {} tracks, first {}", songs.len(), songs[0].name);
                    assert!(songs
                        .iter()
                        .all(|song| song.info().unwrap()["source"] == src));
                }
                Err(err) => failed.push(format!("{src} {err}")),
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
    }
}
