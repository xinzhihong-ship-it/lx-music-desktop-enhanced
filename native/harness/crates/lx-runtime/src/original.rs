//! The files of the original player: its lists, settings, scripts and lyrics. They are only read.
use crate::{
    library::{self, Song},
    lyrics::find::Choice,
    store::{is_system, Store, LOVE, TRIAL},
    Result,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

const DATABASE: &str = "lx.data.db";
/// Preference with the folder whose lists were taken over.
const MERGED: &str = "original_lists";
const SETTINGS: &str = "config_v2.json";
const LIMIT: u64 = 32 * 1024 * 1024;

/// The folder with the data, from it or from one above it, such as that of the portable version.
pub fn find(folder: &Path) -> Option<PathBuf> {
    ["", "LxDatas", "userData/LxDatas", "portable/userData/LxDatas", "resources/portable/userData/LxDatas"]
        .iter()
        .map(|part| if part.is_empty() { folder.to_owned() } else { folder.join(part) })
        .find(|dir| dir.join(DATABASE).is_file() || dir.join(SETTINGS).is_file())
}
/// The one on this computer.
pub fn usual() -> Option<PathBuf> {
    library::default_dirs().iter().find_map(|dir| find(dir))
}

/// One of its files with settings, such as `config_v2` or `hot_key`.
pub fn file(dir: &Path, name: &str) -> Value {
    let read = || -> Result<Value> {
        let mut text = String::new();
        std::fs::File::open(dir.join(format!("{name}.json")))?.take(LIMIT).read_to_string(&mut text)?;
        Ok(serde_json::from_str(text.trim_start_matches('\u{feff}'))?)
    };
    read().unwrap_or_default()
}
/// Settings by their names, from the file of the original or from a backup.
pub fn settings(dir: &Path) -> Value {
    match file(dir, "config_v2") {
        // The program keeps them under `setting`.
        mut all if all["setting"].is_object() => all["setting"].take(),
        all => all,
    }
}

/// Name and text of the custom sources.
pub fn scripts(dir: &Path) -> Vec<(String, String)> {
    let all = file(dir, "user_api");
    let text = |script: &str| -> Option<String> {
        let Some(packed) = script.strip_prefix("gz_") else { return Some(script.into()) };
        let raw = STANDARD.decode(packed).ok()?;
        let mut text = String::new();
        flate2::read::ZlibDecoder::new(&raw[..]).take(LIMIT).read_to_string(&mut text).ok()?;
        Some(text)
    };
    let apis = all["userApis"].as_array().map(Vec::as_slice).unwrap_or_default();
    apis.iter().filter_map(|api| Some((api["name"].as_str().unwrap_or("音源").to_owned(), text(api["script"].as_str()?)?))).collect()
}

#[derive(Debug, Default, PartialEq)]
pub struct Lists {
    pub lists: usize,
    pub songs: usize,
    /// Not usable here, such as files without a place.
    pub skipped: usize,
}
/// Puts its songs into the lists here. Lists with the same id go together, so it can be done again.
pub fn lists(dir: &Path, db: &Store) -> Result<Lists> {
    let old = library::open(&dir.join(DATABASE))?;
    let mut all = vec![("default".to_owned(), String::new(), Value::Null), ("love".into(), String::new(), Value::Null)];
    let mut stmt = old.prepare("SELECT id,name,source,sourceListId FROM my_list ORDER BY position")?;
    let rows = stmt.query_map([], |r| {
        let from = (r.get::<_, Option<String>>(2)?, r.get::<_, Option<String>>(3)?);
        let info = match from {
            (Some(source), Some(id)) => json!({ "source": source, "sourceListId": id, "locationUpdateTime": null }),
            _ => Value::Null,
        };
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, info))
    })?;
    for row in rows {
        let row = row?;
        // Its own lists come from the program and not from this table.
        if !matches!(row.0.as_str(), "default" | "love" | "temp") && !is_system(&row.0) && row.0.len() <= 200 {
            all.push(row);
        }
    }
    let mut stmt = old.prepare(
        "SELECT i.id,i.name,i.singer,i.source,i.interval,i.meta FROM my_list_music_info i
         LEFT JOIN my_list_music_info_order o ON o.listId=i.listId AND o.musicInfoId=i.id WHERE i.listId=?1 ORDER BY o.\"order\"",
    )?;
    let mut out = Lists::default();
    for (id, name, info) in all {
        let rows = stmt.query_map([&id], |r| {
            let meta: String = r.get(5)?;
            Ok(json!({ "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)?, "singer": r.get::<_, String>(2)?, "source": r.get::<_, String>(3)?,
                "interval": r.get::<_, Option<String>>(4)?, "meta": serde_json::from_str::<Value>(&meta).unwrap_or_default() }))
        })?;
        let mut songs: Vec<Song> = vec![];
        for row in rows {
            match row.map_err(Into::into).and_then(crate::backup::parse_song) {
                Ok(song) => songs.push(song),
                Err(_) => out.skipped += 1,
            }
        }
        let place = match id.as_str() {
            "default" => TRIAL,
            "love" => LOVE,
            own => {
                db.ensure(own, &name, &info)?;
                own
            }
        };
        if songs.is_empty() && matches!(id.as_str(), "default" | "love") {
            continue;
        }
        out.lists += 1;
        out.songs += db.place(place, &songs, false)?;
    }
    let songs = library::downloads(&old)?;
    if !songs.is_empty() {
        db.ensure("lx_downloads", "已下载", &Value::Null)?;
        out.lists += 1;
        out.songs += db.place("lx_downloads", &songs, false)?;
    }
    db.set(MERGED, &dir.display().to_string())?;
    Ok(out)
}
/// Like `lists`, but only the first time, so that songs removed here do not come back.
pub fn lists_once(dir: &Path, db: &Store) -> Result<Option<Lists>> {
    if !dir.join(DATABASE).is_file() || db.get(MERGED).is_some_and(|d| Path::new(&d) == dir) {
        return Ok(None);
    }
    lists(dir, db).map(Some)
}

/// Its rules, one per line.
pub fn dislikes(dir: &Path) -> Result<String> {
    let old = library::open(&dir.join(DATABASE))?;
    let mut stmt = old.prepare("SELECT content FROM dislike_list")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.join("\n"))
}

/// Lyrics the user changed there, for songs without own ones here.
pub fn lyrics(dir: &Path, db: &Store) -> Result<usize> {
    let old = library::open(&dir.join(DATABASE))?;
    let mut stmt = old.prepare("SELECT id,type,text FROM lyric WHERE source='edited' ORDER BY id")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
    let mut all: std::collections::BTreeMap<String, [String; 4]> = Default::default();
    for row in rows {
        let (id, kind, text) = row?;
        let Some(at) = ["lyric", "tlyric", "rlyric", "lxlyric"].iter().position(|k| *k == kind) else { continue };
        let text = STANDARD.decode(text).ok().and_then(|raw| String::from_utf8(raw).ok()).unwrap_or_default();
        all.entry(id).or_default()[at] = text;
    }
    let mut n = 0;
    for (id, tracks) in all {
        // Songs on the disk are known by their place here, and by `local_` and their place there.
        let key = id.strip_prefix("local_").filter(|p| Path::new(p).is_absolute()).map_or_else(|| format!("id:{id}"), |p| format!("path:{p}"));
        if tracks[0].is_empty() || db.lyric_choice(&key).is_some_and(|c| c.tracks.is_some()) {
            continue;
        }
        let kept = db.lyric_choice(&key).unwrap_or_default();
        db.keep_lyric_choice(&key, Some(&Choice { tracks: Some(tracks), file: "原版中编辑的歌词".into(), ..kept }))?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
pub(crate) fn sample(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let db = rusqlite::Connection::open(dir.join(DATABASE)).unwrap();
    db.execute_batch(
        r#"CREATE TABLE my_list(id TEXT,name TEXT,source TEXT,sourceListId TEXT,position INTEGER,locationUpdateTime INTEGER);
        CREATE TABLE my_list_music_info(id TEXT,listId TEXT,name TEXT,singer TEXT,source TEXT,interval TEXT,meta TEXT);
        CREATE TABLE my_list_music_info_order(listId TEXT,musicInfoId TEXT,"order" INTEGER);
        CREATE TABLE lyric(id TEXT,source TEXT,type TEXT,text TEXT);
        CREATE TABLE dislike_list(type TEXT,content TEXT,meta TEXT);
        INSERT INTO my_list VALUES('userlist_1','跑步',NULL,NULL,1,NULL),('wy__9','云歌单','wy','9',0,NULL);
        INSERT INTO my_list_music_info VALUES
          ('kw_1','love','晴天','周杰伦','kw','04:29','{"songId":"1","albumName":"叶惠美"}'),
          ('kw_2','userlist_1','乙','某','kw',NULL,'{"songId":"2"}'),
          ('kw_1','userlist_1','晴天','周杰伦','kw','04:29','{"songId":"1","albumName":"叶惠美"}'),
          ('bad','userlist_1','坏','','local',NULL,'{}'),
          ('wy_3','wy__9','丙','','wy','01:00','{"songId":3}');
        INSERT INTO my_list_music_info_order VALUES('love','kw_1',0),('userlist_1','kw_1',0),('userlist_1','kw_2',1),('userlist_1','bad',2),('wy__9','wy_3',0);
        INSERT INTO dislike_list VALUES('music','丁@某',NULL),('music','@某人',NULL);"#,
    )
    .unwrap();
    db.execute("INSERT INTO lyric VALUES('kw_1','edited','lyric',?1),('kw_1','raw','lyric','eA==')", [STANDARD.encode("[00:01.00]改过")]).unwrap();
    std::fs::write(dir.join("user_api.json"), json!({ "userApis": [{ "name": "甲", "script": format!("gz_{}", {
        let mut packed = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
        std::io::Write::write_all(&mut packed, b"/** @name x */").unwrap();
        STANDARD.encode(packed.finish().unwrap())
    }) }, { "name": "乙" }] }).to_string()).unwrap();
    std::fs::write(dir.join(SETTINGS), r#"{"version":"2.1.0","setting":{"player.volume":0.4}}"#).unwrap();
}

#[test]
fn everything_moves_in_and_stays_whole() {
    let root = std::env::temp_dir().join(format!("lx-original-{}", std::process::id()));
    let dir = root.join("portable/userData/LxDatas");
    sample(&dir);
    assert_eq!(find(&root).as_deref(), Some(dir.as_path()));
    assert_eq!(find(&root.join("portable/userData")).as_deref(), Some(dir.as_path()));
    assert_eq!(find(&root.join("elsewhere")), None);
    let db = Store::open(&root.join("new.sqlite")).unwrap();
    assert_eq!(lists_once(&dir, &db).unwrap(), Some(Lists { lists: 3, songs: 4, skipped: 1 }));
    // Not by itself a second time, another folder is something else.
    assert_eq!(lists_once(&dir, &db).unwrap(), None);
    assert_eq!(lists_once(&root.join("elsewhere"), &db).unwrap(), None);
    // Once more adds nothing.
    assert_eq!(lists(&dir, &db).unwrap().songs, 0);
    // Downloads that are still there become a list.
    let kept = root.join("kept.mp3");
    std::fs::write(&kept, b"x").unwrap();
    let old = rusqlite::Connection::open(dir.join(DATABASE)).unwrap();
    old.execute_batch("CREATE TABLE download_list(id TEXT,isComplate INTEGER,filePath TEXT,musicInfo TEXT,position INTEGER)").unwrap();
    for (i, (path, done)) in [(&kept, 1), (&root.join("gone.mp3"), 1), (&kept, 0)].into_iter().enumerate() {
        old.execute("INSERT INTO download_list VALUES(?1,?2,?3,?4,?1)", rusqlite::params![i, done, path.display().to_string(), r#"{"name":"留下的","singer":"某"}"#]).unwrap();
    }
    drop(old);
    assert_eq!(lists(&dir, &db).unwrap(), Lists { lists: 4, songs: 1, skipped: 1 });
    assert_eq!(db.entries("lx_downloads").unwrap()[0].1.name, "留下的");
    let all = db.details().unwrap();
    let run = all.iter().find(|l| l.name == "跑步").unwrap();
    let names: Vec<String> = db.entries(&run.id).unwrap().into_iter().map(|e| e.1.name).collect();
    assert_eq!(names, ["晴天", "乙"]);
    assert_eq!(all.iter().find(|l| l.name == "云歌单").and_then(|l| l.origin.clone()).map(|o| o.id), Some("9".into()));
    assert_eq!(db.entries(LOVE).unwrap().len(), 1);
    assert_eq!(dislikes(&dir).unwrap(), "丁@某\n@某人");
    assert_eq!((lyrics(&dir, &db).unwrap(), lyrics(&dir, &db).unwrap()), (1, 0));
    assert_eq!(db.lyric_choice("id:kw_1").unwrap().tracks.unwrap()[0], "[00:01.00]改过");
    assert_eq!(scripts(&dir), [("甲".to_owned(), "/** @name x */".to_owned())]);
    assert_eq!(settings(&dir)["player.volume"], 0.4);
    drop(db);
    let _ = std::fs::remove_dir_all(root);
}
