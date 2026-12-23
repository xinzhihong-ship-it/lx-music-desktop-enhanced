use super::*;
use crate::transfer::{direct, tests::{server, wave}};

/// Every test has its own data folder, which only a new process can give it.
fn alone(name: &str) -> Option<PathBuf> {
    if std::env::var_os("LX_ISOLATED_DOWNLOAD_TEST").is_some() {
        return None;
    }
    let dir = std::env::temp_dir().join(format!("lx-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    let ok = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("download::tests::{name}")])
        .env("LX_NATIVE_DATA_DIR", &dir)
        .env("LX_ISOLATED_DOWNLOAD_TEST", "1")
        .status()
        .unwrap();
    assert!(ok.success());
    fs::remove_dir_all(&dir).unwrap();
    Some(dir)
}
fn until(what: &str, ready: impl Fn(&[Task]) -> bool) -> Vec<Task> {
    let start = Instant::now();
    loop {
        let all = list().unwrap();
        if ready(&all) {
            return all;
        }
        assert!(start.elapsed() < Duration::from_secs(30), "{what}: {all:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn named(url: &str, name: &str, artist: &str) -> Song {
    let mut song = direct(url).unwrap();
    (song.name, song.artist, song.album) = (name.into(), artist.into(), "专辑".into());
    song
}
fn state(of: &str) -> impl Fn(&[Task]) -> bool + '_ {
    move |all| !all.is_empty() && all.iter().all(|t| t.state == of)
}

#[test]
fn goes_on_where_it_stopped() {
    if alone("goes_on_where_it_stopped").is_some() {
        return;
    }
    let song = named(&server(wave(), true), "歌/名?", "甲、乙");
    let folder = usual_folder().unwrap();
    fs::create_dir_all(&folder).unwrap();
    let id: i64 = open()
        .unwrap()
        .0
        .query_row(
            "INSERT INTO transfers(identity,track,song,state,validator,done) VALUES(?1||'@320k',?1,?2,'running','\"a\"',128) RETURNING id",
            params![song.key(), serde_json::to_string(&song).unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    fs::write(folder.join(format!("{id}.lxpart")), &wave()[..128]).unwrap();
    recover().unwrap();
    assert_eq!(list().unwrap()[0].state, "paused");
    resume(&[id]).unwrap();
    until("resumed", state("done"));
    let path = saved(&song).unwrap();
    assert_eq!(path, folder.join("歌名 - 甲、乙.wav"));
    let file = lofty::read_from_path(&path).unwrap();
    let tag = file.primary_tag().unwrap();
    assert_eq!((tag.title().as_deref(), tag.artist().as_deref(), tag.album().as_deref()), (Some("歌/名?"), Some("甲;乙"), Some("专辑")));
    // The sound is what was sent; tags come after it.
    assert_eq!(fs::read(&path).unwrap()[44..wave().len()], wave()[44..]);
    assert_eq!(add(std::slice::from_ref(&song), "320k", "").unwrap(), Added { have: 1, ..Default::default() });
    remove(&[id]).unwrap();
    assert!(list().unwrap().is_empty() && path.exists() && saved(&song).is_none());
}

#[test]
fn several_songs_names_and_lists() {
    if alone("several_songs_names_and_lists").is_some() {
        return;
    }
    let folder = std::env::var_os("LX_NATIVE_DATA_DIR").map(PathBuf::from).unwrap().join("mine");
    recover().unwrap();
    configure(Settings { folder: Some(folder.clone()), by_list: true, name: "歌手 - 歌名".into(), parallel: 2, convert: Some(Format::Flac), delete_source: true, ..Default::default() });
    let songs: Vec<_> = (0..5).map(|i| named(&server(wave(), false), &format!("歌{}", i % 4), "人")).collect();
    assert_eq!(add(&songs, "", "我的: 列表").unwrap().new, 5);
    let all = until("four songs", state("done"));
    for i in 0..4 {
        assert!(folder.join(format!("我的 列表/人 - 歌{i}.flac")).is_file(), "converted");
        assert!(!folder.join(format!("我的 列表/人 - 歌{i}.wav")).exists(), "source is gone");
    }
    // Two different songs with one name do not get into each other's way.
    assert!(folder.join("我的 列表/人 - 歌0 (2).flac").is_file());
    assert_eq!(all[0].percent(), 100);
    assert!(all[0].song.is_local());
    // Another song that would get the same file name is refused before the transfer.
    remove(&all.iter().map(|t| t.id).collect::<Vec<_>>()).unwrap();
    configure(Settings { folder: Some(folder.clone()), ..Default::default() });
    fs::write(folder.join("歌 - 人.mp3"), [0; 200]).unwrap();
    add(&[named(&server(wave(), false), "歌", "人")], "", "").unwrap();
    let all = until("same name", state("failed"));
    assert!(all[0].note.contains("同名文件"), "{}", all[0].note);
    // A page instead of a song.
    clear().unwrap();
    remove(&[all[0].id]).unwrap();
    let bad = named(&server(b"<html>not audio</html>".to_vec(), false), "坏", "");
    add(&[bad, Song::from_file("d:/a.mp3".into())], "", "").unwrap();
    until("bad address", state("failed"));
    assert_eq!(fs::read_dir(&folder).unwrap().filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|e| e == "wav" || e == "mp3")).count(), 1);
}
