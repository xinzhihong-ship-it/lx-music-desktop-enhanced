//! LX gzip/JSON playlists. Import is additive and atomic: one invalid item
//! rolls back the whole file and an existing playlist is never overwritten.
use crate::{
    library::{Song, Source, View, PAGE},
    lists::Origin,
    store::{keep_local, writing, Store, HISTORY, LOVE, QUEUE, TRIAL},
    Result,
};
use flate2::{read::GzDecoder, write::GzEncoder, Compression};
use rusqlite::params;
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};
const MAX: usize = 64 * 1024 * 1024;
pub(crate) fn music_info(song: &Song) -> Result<Value> {
    if let Source::File(path) = &song.source {
        return Ok(
            json!({"id":format!("local_{}",path.display()),"source":"local","name":song.name,
            "singer":song.artist,"interval":song.length,"meta":{"songId":path,"filePath":path,
            "albumName":song.album,"ext":path.extension().and_then(|v|v.to_str()).unwrap_or_default(),"picUrl":null}}),
        );
    }
    let v = song.info()?;
    if v["source"] == "https" {
        return Err("歌单含直链，可能带有私人凭据，请移除直链后再导出".into());
    }
    Ok(v)
}
/// For other programs on this computer: an audio address may carry a password, so it stays here.
pub(crate) fn public_info(song: &Song) -> Result<Value> {
    match &song.source {
        Source::Online(v) if v["source"] == "https" => {
            let id = format!("https_{}", crate::catalog::md5_hex(song.key().as_bytes()));
            Ok(json!({"id":id,"source":"https","name":song.name,"singer":song.artist,"interval":song.length,
                "meta":{"songId":id,"albumName":song.album,"picUrl":null}}))
        }
        Source::Online(v) => Ok(v.clone()),
        _ => music_info(song),
    }
}
fn read_limited(input: impl Read) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    input.take((MAX + 1) as u64).read_to_end(&mut raw)?;
    if raw.len() > MAX {
        return Err("备份超过 64 MiB".into());
    }
    Ok(raw)
}
fn decode(input: &[u8]) -> Result<Vec<Value>> {
    let data;
    let bytes = if input.starts_with(&[31, 139]) {
        data = read_limited(GzDecoder::new(input))?;
        &data[..]
    } else {
        input
    };
    let mut doc: Value =
        serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?;
    if let Some(s) = doc.as_str() {
        doc = serde_json::from_str(s)?
    }
    let mut out = match doc["type"].as_str() {
        Some("playListPart_v2" | "playListPart" | "defautlList") => {
            return Ok(vec![doc["data"].take()])
        }
        Some("allData_v2" | "allData") => doc["playList"].take(),
        Some("playList_v2" | "playList") => doc["data"].take(),
        _ if doc["version"] == "2" && doc["data"]["userList"].is_array() => {
            let data = &mut doc["data"];
            let mut lists = data["userList"].take();
            let rows = lists.as_array_mut().unwrap();
            for (key, name) in [
                ("defaultList", "试听列表"),
                ("loveList", "我的收藏"),
                ("tempList", "临时列表"),
            ] {
                if data[key].as_array().is_some_and(|v| !v.is_empty()) {
                    rows.push(json!({"name":name,"list":data[key].take()}));
                }
            }
            lists
        }
        _ => return Err("没有找到可导入的 LX 歌单".into()),
    };
    let lists = out.as_array_mut().ok_or("无效的歌单备份")?;
    Ok(std::mem::take(lists))
}
pub(crate) fn parse_song(mut v: Value) -> Result<Song> {
    if v["meta"].is_null() && !v["songmid"].is_null() {
        let source = v["source"].as_str().ok_or("缺少音源")?;
        let mid = v["songmid"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| v["songmid"].to_string());
        let id = if source == "kg" {
            format!("{mid}_{}", v["hash"].as_str().unwrap_or(""))
        } else {
            format!("{source}_{mid}")
        };
        let path = v.get("filePath").unwrap_or(&v["songmid"]);
        let meta = json!({"songId":v["songmid"],"albumId":v["albumId"],"albumName":v["albumName"],"picUrl":v["img"],
            "qualitys":v["types"],"_qualitys":v["_types"],"hash":v["hash"],"filePath":path,"ext":v["ext"],
            "strMediaMid":v["strMediaMid"],"id":v["songId"],"albumMid":v["albumMid"],"copyrightId":v["copyrightId"]});
        v = json!({"id":id,"source":source,"name":v["name"],"singer":v["singer"],"interval":v["interval"],"meta":meta})
    }
    if v["source"] == "https" {
        return Err("不能从备份导入音频直链".into());
    }
    let song = Song::from_info(v)?;
    if let Source::File(path) = &song.source {
        let s = path.to_string_lossy();
        if s.starts_with(['\\', '/']) && cfg!(windows) || s.contains('\0') {
            return Err("不能从备份导入网络文件路径".into());
        }
    }
    Ok(song)
}
pub fn import(db: &Store, raw: &[u8]) -> Result<(usize, usize)> {
    let lists = decode(raw)?;
    if lists.is_empty() || lists.len() > 4096 {
        return Err("歌单为空或超过 4096 个".into());
    }
    let lock = writing();
    let tx = db.change()?;
    let mut count = 0;
    let n = lists.iter().filter(|l| l["id"] != LOCAL).count();
    // Only older backups need to infer local songs from playlists. Their copies
    // may be in a different order, have older tags or only belong to the queue.
    let infer_local = n == lists.len();
    let mut names: std::collections::HashSet<_> = db.lists()?.into_iter().map(|l| l.name).collect();
    for mut item in lists {
        if item["id"] == LOCAL {
            for v in item["list"].as_array_mut().ok_or("歌单缺少歌曲列表")? {
                count += keep_local(&tx, &parse_song(v.take())?, None)?;
            }
            continue;
        }
        let title = item["name"].as_str().unwrap_or("导入歌单").trim();
        let base: String = title.chars().filter(|c| !c.is_control()).take(54).collect();
        let base = if base.is_empty() { "新歌单" } else { &base };
        let mut name = base.to_owned();
        for i in 2.. {
            if names.insert(name.clone()) {
                break;
            }
            name = format!("{base} ({i})")
        }
        let id = db.name_as(None, &name)?;
        if item["source"].is_string() && item["sourceListId"].is_string() {
            // Lists from a platform can be updated after they moved to another computer.
            let info = json!({"source":item["source"],"sourceListId":item["sourceListId"],"locationUpdateTime":null});
            tx.execute("UPDATE albums SET info=?1 WHERE id=?2", params![info.to_string(), id])?;
        }
        for v in item["list"].as_array_mut().ok_or("歌单缺少歌曲列表")? {
            let s = parse_song(v.take())?;
            if infer_local {
                keep_local(&tx, &s, None)?;
            }
            count+=tx.execute("INSERT INTO tracks(album,identity,song) VALUES(?1,?2,?3) ON CONFLICT(album,identity) DO NOTHING",params![id,s.key(),serde_json::to_string(&s)?])?;
        }
    }
    tx.commit()?;
    lock.changed();
    Ok((n, count))
}
/// A backup as it is: lists, settings or both.
pub fn read_file(path: &Path) -> Result<Value> {
    let raw = read_limited(File::open(path)?)?;
    let raw = if raw.starts_with(&[31, 139]) { read_limited(GzDecoder::new(&raw[..]))? } else { raw };
    let doc: Value = serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)).map_err(|_| "这不是 LX Music 的备份文件")?;
    Ok(match doc.as_str() {
        Some(text) => serde_json::from_str(text)?,
        None => doc,
    })
}
pub fn save_json(path: &Path, doc: &Value) -> Result<()> {
    save(path, |out| Ok(serde_json::to_writer_pretty(out, doc)?))
}
/// Names, artists and albums of all lists for a table or a text editor, by the ending of the path.
fn export_text(path: &Path, lists: impl IntoIterator<Item = Vec<Song>>) -> Result<()> {
    let csv = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    let cell = |text: &str| {
        // A table program would run a cell that begins like a formula.
        let text = if text.starts_with(['=', '+', '-', '@']) { format!("'{text}") } else { text.into() };
        if text.contains([',', '"', '\n']) { format!("\"{}\"", text.replace('"', "\"\"")) } else { text }
    };
    let mut out = std::io::BufWriter::new(File::create_new(path)?);
    out.write_all(b"\xef\xbb\xbf")?;
    if csv {
        out.write_all("歌曲,歌手,专辑\r\n".as_bytes())?;
    }
    for (i, songs) in lists.into_iter().enumerate() {
        if i > 0 && !csv {
            out.write_all(b"\r\n")?;
        }
        for s in songs {
            match csv {
                true => write!(out, "{},{},{}\r\n", cell(&s.name), cell(&s.artist), cell(&s.album))?,
                false => write!(out, "{}\r\n", format!("{}  {}  {}", s.name, s.artist, s.album).trim_end())?,
            }
        }
    }
    Ok(out.flush()?)
}
fn is_text(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["txt", "csv"].iter().any(|t| e.eq_ignore_ascii_case(t)))
}
pub fn import_file(db: &Store, path: &Path) -> Result<(usize, usize)> {
    import(db, &read_limited(File::open(path)?)?)
}
fn save(path: &Path, write: impl FnOnce(&mut dyn Write) -> Result<()>) -> Result<()> {
    let file = File::create_new(path)?;
    let result = (|| {
        if path
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("json"))
        {
            let mut writer = std::io::BufWriter::new(file);
            write(&mut writer)?;
            writer.flush()?;
        } else {
            let mut writer = GzEncoder::new(file, Compression::fast());
            write(&mut writer)?;
            writer.finish()?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}
fn origin_text(origin: Option<&Origin>) -> String {
    origin.map(|o| format!("\"source\":{},\"sourceListId\":{},", json!(o.source), json!(o.id))).unwrap_or_default()
}
/// One list as `.lxmc`, which the original reads as well. A path ending in `.json` is left unpacked.
pub fn export_view(path: &Path, title: &str, origin: Option<&Origin>, view: &View) -> Result<()> {
    if is_text(path) {
        return export_text(path, [view.all_songs()?]);
    }
    save(path, |file| {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis();
        write!(file,"{{\"type\":\"playListPart_v2\",\"data\":{{\"id\":\"native-{stamp}\",\"name\":{},{}\"list\":[",serde_json::to_string(title)?,origin_text(origin))?;
        let mut first = true;
        for i in (0..view.len()).step_by(PAGE) {
            for s in view.page(i)? {
                if !first {
                    file.write_all(b",")?
                }
                first = false;
                serde_json::to_writer(&mut *file, &music_info(&s)?)?;
            }
        }
        file.write_all(b"]}}")?;
        Ok(())
    })
}
/// In a backup the songs of this computer are a list as well, which other LX programs take for one of the user.
const LOCAL: &str = "local_songs";
fn archive(db: &Store, webdav: bool, mut out: impl Write) -> Result<()> {
    let tx = db.change()?;
    let lists = db.details()?;
    let items = |key: &str, file: &mut dyn Write| -> Result<()> {
        let mut stmt = tx.prepare("SELECT song FROM tracks WHERE album=?1 ORDER BY seq")?;
        let mut rows = stmt.query([key])?;
        file.write_all(b"[")?;
        let mut first = true;
        while let Some(row) = rows.next()? {
            if !first {
                file.write_all(b",")?
            }
            first = false;
            let song: Song = serde_json::from_str(&row.get::<_, String>(0)?)?;
            serde_json::to_writer(&mut *file, &music_info(&song)?)?;
        }
        file.write_all(b"]")?;
        Ok(())
    };
    if webdav {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis();
        write!(
            out,
            "{{\"version\":\"2\",\"lastModified\":{now},\"data\":{{\"defaultList\":"
        )?;
        items(TRIAL, &mut out)?;
        out.write_all(b",\"loveList\":")?;
        items(LOVE, &mut out)?;
        out.write_all(b",\"tempList\":[],\"userList\":[")?;
    } else {
        out.write_all(b"{\"type\":\"playList_v2\",\"data\":[")?
    }
    let mut first = true;
    for l in lists {
        let id = match l.id.as_str() {
            HISTORY => continue,
            QUEUE | TRIAL | LOVE if webdav => continue,
            QUEUE | TRIAL if l.count == 0 => continue,
            LOVE => "love",
            id => id,
        };
        if !first {
            out.write_all(b",")?
        }
        first = false;
        write!(
            out,
            "{{\"id\":{},\"name\":{},{}\"locationUpdateTime\":null,\"list\":",
            serde_json::to_string(id)?,
            serde_json::to_string(&l.name)?,
            origin_text(l.origin.as_ref()),
        )?;
        items(&l.id, &mut out)?;
        out.write_all(b"}")?;
    }
    let local = db.of_this_computer()?;
    if !local.is_empty() {
        let songs = local.iter().map(music_info).collect::<Result<Vec<_>>>()?;
        let list = json!({"id":LOCAL,"name":"本地音乐","locationUpdateTime":null,"list":songs});
        write!(out, "{}{list}", if first { "" } else { "," })?;
    }
    out.write_all(if webdav { b"]}}" } else { b"]}" })?;
    tx.commit()?;
    Ok(())
}

pub fn export_all(path: &Path, db: &Store) -> Result<()> {
    if is_text(path) {
        let lists = db.details()?.into_iter().filter(|l| l.id != HISTORY && l.count > 0);
        let mut songs = lists.map(|l| Ok(db.entries(&l.id)?.into_iter().map(|e| e.1).collect())).collect::<Result<Vec<Vec<Song>>>>()?;
        let local = db.of_this_computer()?;
        if !local.is_empty() {
            songs.push(local);
        }
        return export_text(path, songs);
    }
    save(path, |file| archive(db, false, file))
}
pub enum Work {
    Import(PathBuf),
    Export(PathBuf, String, View),
    All(PathBuf),
    WebDav {
        url: String,
        user: String,
        pass: String,
        upload: bool,
    },
}
impl Work {
    pub fn run(self, db: &Store) -> Result<String> {
        let (n, c) = match self {
            Self::Import(path) => import_file(db, &path)?,
            Self::Export(path, title, view) => {
                export_view(&path, &title, None, &view)?;
                return Ok(format!("已导出 {} 首歌曲到歌单文件", view.len()));
            }
            Self::All(path) => {
                export_all(&path, db)?;
                return Ok("已备份原生收藏、下一首播放和自建歌单".into());
            }
            Self::WebDav {
                url,
                user,
                pass,
                upload,
            } => {
                if upload {
                    let mut body = Vec::new();
                    archive(db, true, &mut body)?;
                    if body.len() > MAX {
                        return Err("歌单备份超过 64 MiB".into());
                    }
                    crate::net::webdav(&url, &user, &pass, Some(&body), MAX)?;
                    return Ok("已在 WebDAV 新建歌单备份".into());
                } else {
                    let data = crate::net::webdav(&url, &user, &pass, None, MAX)?;
                    import(db, &data)?
                }
            }
        };
        Ok(format!("已导入 {n} 个新歌单，共 {c} 首歌曲"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_text_formats_include_files_outside_playlists() -> Result<()> {
        let db = Store::open(Path::new(":memory:"))?;
        let dir = std::env::temp_dir().join(format!("lx-local-export-{}", std::process::id()));
        let song = Song {
            name: "甲,乙".into(),
            artist: "歌手甲".into(),
            album: "专辑甲".into(),
            ..Song::from_file(dir.join("only.wav"))
        };
        db.add_local(&[song])?;
        std::fs::create_dir(&dir)?;
        for (ext, expected) in [
            ("csv", "歌曲,歌手,专辑\r\n\"甲,乙\",歌手甲,专辑甲\r\n"),
            ("txt", "甲,乙  歌手甲  专辑甲\r\n"),
        ] {
            let path = dir.join(format!("all.{ext}"));
            export_all(&path, &db)?;
            assert_eq!(std::fs::read_to_string(&path)?, format!("\u{feff}{expected}"));
            std::fs::remove_file(path)?;
        }
        std::fs::remove_dir(dir)?;
        Ok(())
    }

    #[test]
    fn local_backup_keeps_its_own_order_and_tags_when_merged() -> Result<()> {
        let db = Store::open(Path::new(":memory:"))?;
        let file = |name: &str| Song::from_file(std::env::temp_dir().join(name));
        let one = file("one.wav");
        let two = Song {
            name: "新歌名".into(),
            artist: "新歌手".into(),
            album: "新专辑".into(),
            length: "03:21".into(),
            ..file("two.wav")
        };
        db.add_local(&[one.clone(), two.clone()])?;
        let list = db.name(None, "旅行")?;
        db.add(&list, &[file("two.wav")])?;
        db.add(QUEUE, &[file("queue-only.wav")])?;
        for webdav in [false, true] {
            let mut raw = Vec::new();
            archive(&db, webdav, &mut raw)?;
            let restored = Store::open(Path::new(":memory:"))?;
            import(&restored, &raw)?;
            assert_eq!(json!(restored.of_this_computer()?), json!([one, two]));
            let trip = restored.lists()?.into_iter().find(|l| l.name == "旅行").unwrap();
            assert_eq!(restored.entries(&trip.id)?[0].1.name, "two");
            assert!(restored.entries(TRIAL)?.is_empty());

            let merged = Store::open(Path::new(":memory:"))?;
            let existing = [file("old.wav"), file("two.wav")];
            merged.add_local(&existing)?;
            import(&merged, &raw)?;
            assert_eq!(json!(merged.of_this_computer()?), json!([existing[0], existing[1], one]));
        }
        Ok(())
    }

    #[test]
    fn only_backups_without_a_local_list_infer_files_from_playlists() -> Result<()> {
        let song = Song::from_file(std::env::temp_dir().join("old.wav"));
        let mut doc = json!({"type":"playList_v2","data":[{"name":"旅行","list":[music_info(&song)?]}]});
        let old = Store::open(Path::new(":memory:"))?;
        assert_eq!(import(&old, &serde_json::to_vec(&doc)?)?, (1, 1));
        assert_eq!(json!(old.of_this_computer()?), json!([song]));

        let restored = Store::open(Path::new(":memory:"))?;
        doc["data"].as_array_mut().unwrap().push(json!({"id":LOCAL,"list":[]}));
        assert_eq!(import(&restored, &serde_json::to_vec(&doc)?)?, (1, 1));
        assert!(restored.of_this_computer()?.is_empty());
        let before = restored.lists()?;
        doc["data"][1]["list"] = json!([music_info(&song)?, {"id":"bad"}]);
        assert!(import(&restored, &serde_json::to_vec(&doc)?).is_err());
        assert_eq!(restored.lists()?, before);
        assert!(restored.of_this_computer()?.is_empty());
        Ok(())
    }

    #[test]
    fn lxmc_json_webdav_and_rollback() -> Result<()> {
        let db = Store::open(Path::new(":memory:"))?;
        let song = Song::from_info(
            json!({"id":"wy_41","name":"山","singer":"A","source":"wy","meta":{"songId":41}}),
        )?;
        let key = db.name(None, "旅行")?;
        db.add(&key, std::slice::from_ref(&song))?;
        db.add(LOVE, std::slice::from_ref(&song))?;
        let dir = std::env::temp_dir().join(format!(
            "lx-archive-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis()
        ));
        std::fs::create_dir(&dir)?;
        let path = dir.join("test.lxmc");
        export_all(&path, &db)?;
        assert!(export_all(&path, &db).is_err());
        let decoded = decode(&std::fs::read(&path)?)?;
        assert_eq!(decoded[0]["id"], "love");
        assert_eq!(decoded[0]["list"][0]["id"], "wy_41");
        assert_eq!(import_file(&db, &path)?, (2, 2));
        assert_eq!(db.lists()?.last().unwrap().name, "旅行 (2)");
        let mut buf = Vec::new();
        archive(&db, true, &mut buf)?;
        assert_eq!(import(&db, &buf)?, (4, 4));
        let file = dir.join("part.json");
        let view = crate::library::Library::Songs(std::sync::Arc::new(vec![song])).search("")?;
        export_view(&file, "另一个列表", None, &view)?;
        assert_eq!(import_file(&db, &file)?, (1, 1));
        let before = db.lists()?;
        assert!(import(
            &db,
            br#"{"type":"playList_v2","data":[{"name":"test","list":[]},{"list":[{"id":"bad"}]}]}"#
        )
        .is_err());
        assert_eq!(db.lists()?, before);
        std::fs::remove_file(path)?;
        std::fs::remove_file(file)?;
        std::fs::remove_dir(dir)?;
        Ok(())
    }
}
