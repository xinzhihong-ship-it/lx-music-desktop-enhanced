//! The album a song is on.
use super::*;
use crate::library::Song;

/// The number of the album, as the platform of the song writes it.
fn number_of(song: &Song) -> Option<String> {
    let info = song.info().ok()?;
    let id = &info["meta"]["albumId"];
    let id = id.as_str().map(str::to_owned).or_else(|| id.as_u64().map(|n| n.to_string()))?;
    Some(id.trim().to_owned()).filter(|id| !matches!(id.as_str(), "" | "0" | "空"))
}
/// Songs of charts and old lists come without it. Another look at the same song tells.
fn looked_up(source: &str, song: &Song) -> Option<String> {
    let found = same_songs(song, &[source.to_owned()]);
    let key = song.key();
    let same = found.iter().find(|s| s.key() == key || !song.album.is_empty() && s.album == song.album)?;
    number_of(same)
}

/// Blocks. `id` may be empty, then it is the one of the song.
pub fn album(source: &str, id: &str, song: &Song) -> Result<Shared> {
    let own = if id.is_empty() { number_of(song).unwrap_or_default() } else { id.to_owned() };
    let ask = || json!({ "source": source, "id": own, "song": bus::song_out(song) });
    let mut found = bus::or("album", ask, |v| bus::shared_in(&v, source), || {
        if !["wy", "tx", "kg", "kw", "mg", "qs"].contains(&source) {
            return Err(format!("{}没有专辑页面", platform_label(source)).into());
        }
        let id = if own.is_empty() { looked_up(source, song).ok_or("没有找到这首歌的专辑")? } else { own.clone() };
        read(source, &id, &song.album)
    })?;
    if found.name.is_empty() {
        found.name = if song.album.is_empty() { song.name.clone() } else { song.album.clone() };
    }
    Ok(found)
}
/// `called` is what the album is called where the platform does not say.
fn read(source: &str, id: &str, called: &str) -> Result<Shared> {
    // It becomes a part of an address.
    if !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("专辑编号无效".into());
    }
    if source == crate::soda::ID {
        return crate::soda::album(id.parse()?);
    }
    let mut songs: Vec<Song> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut name = String::new();
    for page in 1..=20u64 {
        let v = match source {
            "wy" => json_url(&format!("https://music.163.com/api/v1/album/{id}"))?,
            "tx" => {
                let ask = json!({ "comm": { "ct": 24, "cv": 0 }, "a": { "module": "music.musichallAlbum.AlbumSongList", "method": "GetAlbumSongList",
                    "param": { "albumMid": id, "begin": songs.len(), "num": 100, "order": 2 } } });
                net::exchange("https://u.y.qq.com/cgi-bin/musicu.fcg", "POST", "Content-Type: application/json\r\nReferer: https://y.qq.com/\r\n", ask.to_string().as_bytes(), 10 * 1024 * 1024)?.json()?
            }
            "kg" => json_url(&format!("https://mobiles.kugou.com/api/v3/album/song?version=9108&albumid={id}&plat=0&pagesize=200&area_code=1&page={page}"))?,
            "kw" => json_url(&format!("https://search.kuwo.cn/r.s?pn={}&rn=200&stype=albuminfo&albumid={id}&show_copyright_off=1&encoding=utf8&rformat=json&mobi=1&vipver=MUSIC_9.1.0", page - 1))?,
            _ => json_url(&format!("https://app.c.nf.migu.cn/MIGUM3.0/resource/album/song/v2.0?albumId={id}&pageNo={page}&pageSize=50"))?,
        };
        let (rows, total) = match source {
            "wy" => (&v["songs"], &Value::Null),
            "tx" => (&v["a"]["data"]["songList"], &v["a"]["data"]["totalNum"]),
            "kg" => (&v["data"]["info"], &v["data"]["total"]),
            "kw" => (&v["musiclist"], &v["songnum"]),
            _ => (&v["data"]["songList"], &v["data"]["totalCount"]),
        };
        if page == 1 {
            name = string(if source == "wy" { &v["album"]["name"] } else { &v["name"] });
            if name.is_empty() {
                name = called.into();
            }
        }
        let before = songs.len();
        let parse = |row: &Value| match source {
            "wy" => wy(row),
            "tx" => tx_song(&row["songInfo"]),
            "kg" => {
                let mut row = row.clone();
                if row["album_name"].as_str().unwrap_or_default().is_empty() {
                    row["album_name"] = name.as_str().into();
                }
                kg_song(&row)
            }
            // The album as a whole knows what its rows leave out.
            "kw" => {
                let mut row = row.clone();
                for (key, from) in [("album", "name"), ("albumId", "albumid"), ("pic", "img")] {
                    if row[key].as_str().unwrap_or_default().is_empty() {
                        row[key] = v[from].clone();
                    }
                }
                kw(&row)
            }
            _ => mg_song(row),
        };
        songs.extend(rows.as_array().into_iter().flatten().filter_map(parse).filter(|s| seen.insert(s.key())));
        if songs.len() == before || source == "wy" || songs.len() as u64 >= number(total).unwrap_or(u64::MAX) {
            break;
        }
    }
    if songs.is_empty() {
        return Err("专辑为空或曲目未公开".into());
    }
    Ok(Shared { source: source.into(), name, songs, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(source: &str, album: Value) -> Song {
        Song::from_info(json!({ "id": "a", "source": source, "name": "以父之名", "singer": "周杰伦", "interval": "05:42", "meta": { "songId": 1, "albumName": "叶惠美", "albumId": album } })).unwrap()
    }
    #[test]
    fn numbers_of_albums() {
        assert_eq!(number_of(&song("wy", json!(18905))).as_deref(), Some("18905"));
        assert_eq!(number_of(&song("tx", json!("000MkMni19ClKG"))).as_deref(), Some("000MkMni19ClKG"));
        for none in [json!(null), json!(""), json!("0"), json!(0), json!("空")] {
            assert_eq!(number_of(&song("tx", none)), None);
        }
        assert!(album("bili", "", &song("bili", json!(""))).is_err());
        assert!(read("wy", "1/../../x?", "").is_err(), "it does not lead elsewhere");
    }
    #[test]
    #[ignore = "contacts public albums"]
    fn public_albums() {
        for (source, id) in [("wy", json!(18905)), ("tx", json!("000MkMni19ClKG")), ("kg", json!("966846")), ("kw", json!("1293")), ("mg", json!("8592")), ("kw", json!(null)), ("tx", json!(null))] {
            let found = album(source, "", &song(source, id.clone())).unwrap_or_else(|e| panic!("{source} {id}: {e}"));
            println!("{source} {id} {} {:?}", found.name, found.songs.iter().map(|s| format!("{}/{}/{}/{}", s.name, s.artist, s.album, s.length)).collect::<Vec<_>>());
            assert_eq!((found.name.as_str(), found.songs.len()), ("叶惠美", 11), "{source}");
            assert!(found.songs.iter().all(|s| !s.artist.is_empty() && s.length != "00:00" && s.album == "叶惠美" && number_of(s).is_some()), "{source}");
        }
    }
}
