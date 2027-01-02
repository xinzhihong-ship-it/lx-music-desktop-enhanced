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
        check_request()?;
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

const MIGU_PAGE: u64 = 50;

pub(crate) const INCOMPLETE: &str = "平台返回的歌单不完整，请稍后重试";

/// A structurally incomplete answer must not be replaced by a different
/// provider's response, even if the latter is reachable.
#[derive(Debug)]
pub(crate) struct IncompletePlaylist;
impl std::fmt::Display for IncompletePlaylist {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(INCOMPLETE)
    }
}
impl std::error::Error for IncompletePlaylist {}

/// Use the same identity as the library. Count overlaps *before* discarding
/// repeated entries, including across pages in an already flattened reply.
#[derive(Default)]
pub(crate) struct PlaylistTracks {
    seen: std::collections::HashSet<String>,
    songs: Vec<Song>,
    duplicates: usize,
    consecutive: usize,
}
impl PlaylistTracks {
    pub(crate) fn append(&mut self, page: Vec<Song>) -> Result<()> {
        let start = self.songs.len();
        let count = page.len();
        for song in page {
            if self.seen.insert(song.key()) {
                self.consecutive = 0;
                self.songs.push(song);
            } else {
                self.duplicates += 1;
                self.consecutive += 1;
                // A run of eight old IDs is a repeated block, even in a
                // very long list where a whole page is a small fraction.
                if self.consecutive >= 8 {
                    return Err(IncompletePlaylist.into());
                }
            }
        }
        if count > 1 && (self.songs.len() - start) * 2 < count {
            return Err(IncompletePlaylist.into());
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<Vec<Song>> {
        // Also reject dispersed repetitions over one fifth of the rows.
        // A couple of boundary overlaps are normal even on short lists.
        if self.duplicates > 2 && self.duplicates > (self.songs.len() + self.duplicates) / 5 {
            return Err(IncompletePlaylist.into());
        }
        Ok(self.songs)
    }
}

/// Validate the wire page before filtering. A removed song can leave a
/// placeholder and two pages can overlap, but neither explains a missing page.
fn migu_page(data: &Value, page: u64, expected: Option<u64>) -> Result<(u64, Vec<Song>)> {
    let total = number(&data["totalCount"]).filter(|n| *n <= 200 * MIGU_PAGE).ok_or(INCOMPLETE)?;
    let rows = data["songList"].as_array().ok_or(INCOMPLETE)?;
    if total == 0 && rows.is_empty() && page == 1 {
        return Err("歌单为空或曲目未公开".into());
    }
    let required = total.saturating_sub((page - 1) * MIGU_PAGE).min(MIGU_PAGE);
    if expected.is_some_and(|n| n != total) || required == 0 || rows.len() as u64 != required
        || data.get("pageNo").is_some_and(|n| number(n) != Some(page))
        || data["hasMore"].as_bool().is_some_and(|more| more != (page * MIGU_PAGE < total))
    {
        return Err(INCOMPLETE.into());
    }
    // A downlisted track may still have its id, but arbitrary malformed
    // rows are not evidence that the server really sent the entire list.
    let mut songs = Vec::with_capacity(rows.len());
    for row in rows {
        if let Some(song) = mg_song(row) {
            songs.push(song);
        } else if string(&row["songId"]).trim().is_empty() && string(&row["copyrightId"]).trim().is_empty() {
            return Err(INCOMPLETE.into());
        }
    }
    if songs.is_empty() || rows.len() - songs.len() > 1 {
        return Err(INCOMPLETE.into());
    }
    Ok((total, songs))
}

/// Count pages from the raw total. Never publish a prefix, including at
/// the safety limit. Validate all pages before handing songs to cache/store.
fn migu_tracks(fetch: impl Fn(u64) -> Result<Value> + Sync) -> Result<Vec<Song>> {
    let read = |page, expected| -> Result<_> {
        check_request()?;
        let reply = fetch(page)?;
        check_request()?;
        migu_page(&reply["data"], page, expected)
    };
    let (total, first) = read(1, None)?;
    let pages = total.div_ceil(MIGU_PAGE);
    let mut tracks = PlaylistTracks::default();
    tracks.append(first)?;
    for page in (2..=pages).step_by(4) {
        check_request()?;
        std::thread::scope(|scope| -> Result<()> {
            let read = &read;
            let later: Vec<_> = (page + 1..=(page + 3).min(pages)).map(|n| {
                let request = Request::current();
                std::thread::Builder::new().spawn_scoped(scope, move || {
                    request.run(|| read(n, Some(total)).map_err(|e| e.to_string()))
                })
            }).collect::<std::io::Result<_>>()?;
            tracks.append(read(page, Some(total))?.1)?;
            for job in later {
                let (_, next) = job.join().map_err(|_| INCOMPLETE)??;
                check_request()?;
                tracks.append(next)?;
            }
            Ok(())
        })?;
    }
    tracks.finish()
}

pub fn open_songlist(source: &str, id: u64) -> Result<Vec<Song>> {
    Ok(load(source, id, false)?.songs)
}
/// A playlist by its number, with all its songs.
pub(crate) fn read(source: &str, id: u64) -> Result<Shared> {
    load(source, id, true)
}
fn load(source: &str, id: u64, description: bool) -> Result<Shared> {
    if id == 0 {
        return Err("歌单 ID 无效".into());
    }
    bus::or("songlist", || json!({ "source": source, "id": bus::list_text(source, id) }), |v| bus::shared_in(&v, source), || read_here(source, id, description))
}
fn read_here(source: &str, id: u64, description: bool) -> Result<Shared> {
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
            // Opening from the square or search already has a title. Only shared links need the description.
            if description {
                if let Ok(v) = migu_json(&format!("https://c.musicapp.migu.cn/MIGUM3.0/resource/playlist/v2.0?playlistId={id}")) {
                    describe(&v["data"], ["/title", "/imgItem/img", "/summary", "/ownerName", "/opNumItem/playNum"]);
                }
            }
            out.songs = migu_tracks(|page| {
                migu_json(&format!("https://app.c.nf.migu.cn/MIGUM3.0/resource/playlist/song/v2.0?pageNo={page}&pageSize={MIGU_PAGE}&playlistId={id}"))
            })?;
            return Ok(out);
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
        check_request()?;
        let (v, path, total, parse): (Value, &str, &str, fn(&Value) -> Option<Song>) = match source {
            "tx" => (qq_json(&format!("https://c.y.qq.com/qzone/fcg-bin/fcg_ucc_getcdinfo_byids_cp.fcg?type=1&json=1&utf8=1&onlysong=0&new_format=1&disstid={id}&loginUin=0&hostUin=0&format=json&inCharset=utf8&outCharset=utf-8&notice=0&platform=yqq.json&needNewCode=0"))?, "/cdlist/0/songlist", "", tx_song),
            "kg" => (json_url(&format!("https://mobiles.kugou.com/api/v3/special/song?specialid={id}&page={page}&pagesize=500"))?, "/data/info", "/data/total", kg_song),
            "kw" => (json_url(&format!("https://nplserver.kuwo.cn/pl.svc?op=getlistinfo&pid={id}&pn={}&rn=500&encode=utf-8&keyset=pl2012&identity=kuwo&vipver=MUSIC_9.1.1.2_BCS2&newver=1",page-1))?, "/musiclist", "/total", kw),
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
    fn migu_pages_keep_order_and_do_not_publish_a_partial_playlist() {
        use std::sync::Mutex;
        let calls = Mutex::new(Vec::new());
        let track = |n: u64| json!({"songId": n.to_string(), "copyrightId": format!("C{n}"), "name": "N"});
        let page = |n| {
            calls.lock().unwrap().push(n);
            let rows: Vec<_> = (1..=50).map(|i| track((n - 1) * 50 + i)).collect();
            json!({"code": "000000", "data": {"totalCount": "250", "songList": rows}})
        };
        let songs = migu_tracks(|n| {
            let mut v = page(n);
            if n == 2 {
                v["data"]["songList"][0] = track(50);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Ok(v)
        }).unwrap();
        let mut called = calls.into_inner().unwrap();
        called.sort_unstable();
        assert_eq!(called, [1, 2, 3, 4, 5]);
        assert_eq!(songs.iter().map(Song::key).collect::<Vec<_>>(),
            (1..=250).filter(|&i| i != 51).map(|i| format!("id:mg_{i}")).collect::<Vec<_>>());
        let response = || json!({"data": {"totalCount": 101, "songList": [track(1)]}});
        assert!(migu_tracks(|n| if n == 2 { Err("lost page".into()) } else { Ok(response()) }).is_err());
        assert!(migu_tracks(|n| if n == 2 { Ok(json!({"data":{"songList":[]}})) } else { Ok(response()) }).is_err());
        assert!(migu_tracks(|_| Ok(Value::Null)).is_err());
        let songs = migu_tracks(|n| {
            assert_eq!(n, 1);
            Ok(json!({"data": {"totalCount": "1", "songList": [track(2)]}}))
        }).unwrap();
        assert_eq!(songs.len(), 1);
    }

    fn page_data(n: u64, total: u64) -> Value {
        let start = (n - 1) * MIGU_PAGE;
        let rows: Vec<_> = (start + 1..=total.min(start + MIGU_PAGE)).map(|i| {
            json!({ "songId": i.to_string(), "copyrightId": format!("C{i}"), "name": "N" })
        }).collect();
        json!({"data": {"pageNo": n, "totalCount": total, "songList": rows}})
    }

    #[test]
    fn migu_requires_complete_wire_pages_before_deduplication() {
        for total in [1, 49, 50, 51, 101, 120, 233] {
            let tracks = migu_tracks(|n| Ok(page_data(n, total))).unwrap();
            let order: Vec<_> = (1..=total).map(|n| format!("id:mg_{n}")).collect();
            assert_eq!(tracks.into_iter().map(|t| t.key()).collect::<Vec<_>>(), order);
        }
        // Duplicate at a boundary and an identifiable downlisted item.
        let songs = migu_tracks(|n| {
            let mut v = page_data(n, 120);
            if n == 2 {
                v["data"]["songList"][0] = page_data(1, 50)["data"]["songList"][49].take();
                v["data"]["songList"][2] = json!({"songId": "53"});
            }
            Ok(v)
        }).unwrap();
        assert_eq!(songs.len(), 118);
        for case in 0..14 {
            let result = migu_tracks(|n| {
                let mut data = page_data(n, 101);
                let v = &mut data["data"];
                match (case, n) {
                    (0, 1) | (1, 2) | (2, 3) => v["songList"] = json!([]),
                    (3, 2) => v["songList"].as_array_mut().unwrap().truncate(1),
                    (4, 1) | (5, 2) => { v.as_object_mut().unwrap().remove("totalCount"); }
                    (6, 2) => v["totalCount"] = json!(102),
                    (7, 1) => v["totalCount"] = json!(10_001),
                    (8, 3) => v["pageNo"] = json!(2),
                    (9, 2) => v["songList"] = page_data(1, 101)["data"]["songList"].take(),
                    (10, 1) => v["songList"][1] = Value::Null,
                    (11, 1) => v["totalCount"] = json!("invalid"),
                    (12, 3) => v["songList"] = page_data(1, 101)["data"]["songList"].take(),
                    (13, 3) => v["hasMore"] = json!(true),
                    _ => {}
                }
                Ok(data)
            });
            assert_eq!(result.err().unwrap().to_string(), INCOMPLETE, "case {case}");
        }
    }

    #[test]
    fn migu_cancelled_page_stops_before_next_batch_and_restores_scope() {
        use std::sync::atomic::{AtomicU64, Ordering};
        let request = Request::default();
        let last = AtomicU64::new(0);
        let result = request.run(|| migu_tracks(|n| {
            last.fetch_max(n, Ordering::Relaxed);
            if n == 2 { request.cancel(); }
            Ok(page_data(n, 500))
        }));
        assert!(result.is_err());
        assert!((2..=5).contains(&last.load(Ordering::Relaxed)));
        assert!(check_request().is_ok());
        assert_eq!(migu_tracks(|n| Ok(page_data(n, 1))).unwrap().len(), 1);
    }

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
