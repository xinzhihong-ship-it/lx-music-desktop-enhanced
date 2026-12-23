use super::*;
use crate::library::Song;
use std::time::Instant;

struct Place {
    folder: PathBuf,
    db: PathBuf,
}
impl Place {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("lx-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Self { db: folder.join("library.sqlite"), folder }
    }
    fn open(&self) -> Sync {
        Sync::open(self.db.clone(), self.folder.join("sync"), true, true)
    }
    fn store(&self) -> Store {
        Store::open(&self.db).unwrap()
    }
    fn names(&self, id: &str) -> Vec<String> {
        let db = self.store();
        let keys = db.keys(id, "").unwrap();
        db.fetch(id, keys.iter()).unwrap().into_iter().map(|s| s.name).collect()
    }
    fn add(&self, list: &str, names: &[&str]) {
        self.store().add(list, &names.iter().map(|n| song(n)).collect::<Vec<_>>()).unwrap();
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}
fn song(name: &str) -> Song {
    Song::from_other_device(&json!({ "id": format!("wy_{name}"), "name": name, "singer": "歌手", "source": "wy", "interval": "03:00",
        "meta": { "songId": name, "albumName": "专辑", "picUrl": "", "qualitys": [], "_qualitys": {} } }))
}
fn wait(what: &str, ok: impl Fn() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}
fn sorted(mut v: Vec<String>) -> Vec<String> {
    v.sort();
    v
}

#[test]
fn two_devices_from_code_to_reconnect() {
    let (a, b) = (Place::new("server"), Place::new("client"));
    a.add("favorites", &["a", "both"]);
    b.add("favorites", &["b", "both"]);
    b.store().name(None, "自建").unwrap();
    Rules::edit(&a.store(), |r| r.add("坏歌", "甲")).unwrap();
    let (server, client) = (a.open(), b.open());
    let port = free_port();
    let host = format!("127.0.0.1:{port}");
    server.serve(true, port).unwrap();
    wait("server runs", || server.view().running);

    // Without a code, then with a wrong one.
    client.connect(&host, "").unwrap();
    wait("asks for a code", || client.view().needs_code);
    client.connect(&host, "x").unwrap();
    wait("refuses a wrong code", || client.view().needs_code && client.view().message.contains("无效"));
    client.connect(&host, &server.view().code).unwrap();
    wait("asks how to join", || server.view().choice.is_some());
    assert_eq!(server.view().choice.unwrap().1, "list");
    server.choose(Some("merge_local_remote")).unwrap();
    wait("first sync", || server.view().devices.iter().any(|d| d.connected) && client.view().last_sync > 0);
    assert_eq!(client.view().message, "");
    for place in [&a, &b] {
        assert_eq!(sorted(place.names("favorites")), ["a", "b", "both"]);
        assert_eq!(Rules::load(&place.store()).text(), "坏歌@甲");
        assert!(place.store().lists().unwrap().iter().any(|l| l.name == "自建"));
    }

    // Live edits in both directions, also at the same time.
    let (ga, gb) = (server.generation(), client.generation());
    a.add("favorites", &["live a"]);
    b.add("default", &["live b"]);
    Rules::edit(&b.store(), |r| r.add("", "乙")).unwrap();
    wait("live", || {
        b.names("favorites").iter().any(|n| n == "live a") && a.names("default") == ["live b"] && Rules::load(&a.store()).text() == "坏歌@甲\n@乙"
    });
    assert!(server.generation() > ga && client.generation() > gb);

    // Offline edits on both sides meet again without a question.
    client.stop();
    wait("left", || server.view().devices.iter().all(|d| !d.connected));
    a.store().remove("favorites", &song("both")).unwrap();
    b.add("favorites", &["offline b"]);
    drop(client);
    let client = b.open();
    let same = |x: &str| {
        let (x, y) = (a.names(x), b.names(x));
        x == y
    };
    wait("rejoined", || a.names("favorites").iter().any(|n| n == "offline b") && same("favorites"));
    assert!(!b.names("favorites").iter().any(|n| n == "both"));
    assert!(server.view().choice.is_none());

    // The song that vanished on b is in the copy made before.
    wait("connected again", || server.view().devices.iter().any(|d| d.connected));
    let kept = client.view().history[0].clone();
    client.restore(kept.id).unwrap();
    wait("restored everywhere", || a.names("favorites").iter().any(|n| n == "both") && same("favorites"));

    // A removed device needs a new code, and secrets never lie in the open.
    let id = server.view().devices[0].id.clone();
    server.remove(&id).unwrap();
    wait("ended", || !client.view().running);
    client.connect(&host, "").unwrap();
    wait("needs a code again", || client.view().needs_code);
    let text = std::fs::read_to_string(a.folder.join("sync/config.json")).unwrap();
    assert!(!text.contains(&server.view().code));
    server.serve(false, 0).unwrap();
    wait("port is free", || std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
}

#[test]
fn a_cancelled_choice_changes_nothing() {
    let (a, b) = (Place::new("server2"), Place::new("client2"));
    a.add("favorites", &["a"]);
    b.add("favorites", &["b"]);
    let (server, client) = (a.open(), b.open());
    let port = free_port();
    server.serve(true, port).unwrap();
    wait("server runs", || server.view().running);
    client.connect(&format!("http://127.0.0.1:{port}"), &server.view().code).unwrap();
    wait("asks", || server.view().choice.is_some());
    server.choose(None).unwrap();
    wait("still joined", || client.view().last_sync > 0);
    assert!(server.view().message.contains("取消"), "{}", server.view().message);
    a.add("favorites", &["later"]);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!((a.names("favorites").len(), b.names("favorites").len()), (2, 1));
}

#[test]
fn strangers_are_blocked() {
    let a = Place::new("guard");
    let server = a.open();
    let port = free_port();
    server.serve(true, port).unwrap();
    wait("server runs", || server.view().running);
    let address = wire::Address::parse(&format!("127.0.0.1:{port}")).unwrap();
    assert_eq!(address.get("/x/hello", &[]).unwrap().1, wire::HELLO);
    assert_eq!(address.get("/", &[]).unwrap(), (401, "Forbidden".into()));
    assert!(address.connect("/socket?i=a&t=b").is_err());
    for _ in 0..9 {
        assert_eq!(address.get("/ah", &[("m", "AAAA")]).unwrap(), (401, wire::AUTH_FAILED.into()));
    }
    assert_eq!(address.get("/ah", &[("m", "AAAA")]).unwrap(), (403, wire::BLOCKED.into()));
}

/// A tiny WebDAV server: one folder, tags, conditions.
struct Dav {
    url: String,
    files: Arc<Mutex<BTreeMap<String, (u32, Vec<u8>)>>>,
    log: Arc<Mutex<Vec<String>>>,
}
fn dav() -> Dav {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/dav", server.local_addr().unwrap());
    let (files, log) = (Arc::new(Mutex::new(BTreeMap::<String, (u32, Vec<u8>)>::new())), Arc::new(Mutex::new(Vec::new())));
    let (all, lines) = (files.clone(), log.clone());
    std::thread::spawn(move || {
        let (mut count, mut folder) = (0, false);
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let Ok(head) = wire::Head::read(&mut stream) else { continue };
            let mut body = vec![0; head.get("content-length").parse().unwrap_or(0)];
            stream.read_exact(&mut body).unwrap();
            let mut words = head.first.split(' ');
            let (method, path) = (words.next().unwrap(), words.next().unwrap().to_owned());
            lock(&lines).push(format!("{method} {path}"));
            let mut files = lock(&all);
            let tag = files.get(&path).map_or(String::new(), |f| format!("\"{}\"", f.0));
            let mut out = Vec::new();
            let status = match method {
                _ if head.get("authorization") != "Basic dTpw" => 401,
                "PROPFIND" => 207,
                "MKCOL" => { folder = true; 201 }
                "GET" if tag.is_empty() => 404,
                "GET" if head.get("if-none-match") == tag => 304,
                "GET" => { out = files[&path].1.clone(); 200 }
                "PUT" if !folder => 409,
                "PUT" if head.get("if-none-match") == "*" && !tag.is_empty() || !head.get("if-match").is_empty() && head.get("if-match") != tag => 412,
                _ => { count += 1; files.insert(path.clone(), (count, body)); 204 }
            };
            let tag = files.get(&path).map_or(String::new(), |f| format!("ETag: \"{}\"\r\n", f.0));
            use std::io::Write;
            let _ = write!(stream, "HTTP/1.1 {status} X\r\n{tag}Content-Length: {}\r\nConnection: close\r\n\r\n", out.len());
            let _ = stream.write_all(&out);
        }
    });
    Dav { url, files, log }
}

#[cfg(windows)]
#[test]
fn cloud_merges_edits_of_two_devices() {
    let dav = dav();
    let (a, b) = (Place::new("cloud-a"), Place::new("cloud-b"));
    a.add("favorites", &["a"]);
    b.add("favorites", &["b"]);
    let (one, two) = (a.open(), b.open());
    let (ca, cb) = (one.cloud.clone().unwrap(), two.cloud.clone().unwrap());
    let idle = |c: &Cloud| wait("cloud idle", || { std::thread::sleep(Duration::from_millis(30)); !c.view().busy && (!c.view().message.is_empty()) });
    assert!(ca.sync_now().is_err());
    assert!(ca.configure("ftp://x", "u", Some("p"), "", false).is_err());
    assert!(ca.configure(&dav.url, "u", Some("p"), "/a/../b", false).is_err());
    ca.configure(&dav.url, "u", Some("wrong"), "", false).unwrap();
    idle(&ca);
    assert!(ca.view().message.contains("密码"), "{}", ca.view().message);
    ca.configure(&dav.url, "u", Some("p"), "/我的 歌单/", false).unwrap();
    idle(&ca);
    assert_eq!(ca.view().message, "连接成功");
    let run = |c: &Arc<Cloud>| { c.sync_now().unwrap(); idle(c); c.view().message };
    assert_eq!(run(&ca), "已把歌单保存到云端");
    let file = "/dav/%E6%88%91%E7%9A%84%20%E6%AD%8C%E5%8D%95/playlists.json";
    assert!(lock(&dav.files).contains_key(file), "{:?}", lock(&dav.log));

    // Different lists on first contact: the user decides.
    cb.configure(&dav.url, "u", Some("p"), "/我的 歌单/", false).unwrap();
    idle(&cb);
    cb.sync_now().unwrap();
    wait("asks", || two.view().choice.is_some());
    two.choose(Some("merge_local_remote")).unwrap();
    idle(&cb);
    assert_eq!(cb.view().message, "歌单同步完成");
    assert_eq!(run(&ca), "已取得云端的更改");
    assert_eq!(sorted(a.names("favorites")), ["a", "b"]);
    assert_eq!(run(&ca), "歌单已是最新");

    // Both change something; the last state both had tells what was removed and what is new.
    a.store().remove("favorites", &song("b")).unwrap();
    b.add("favorites", &["c"]);
    assert_eq!(run(&ca), "歌单同步完成");
    assert_eq!(run(&cb), "歌单同步完成");
    assert_eq!(run(&ca), "已取得云端的更改");
    assert_eq!((sorted(a.names("favorites")), sorted(b.names("favorites"))), (vec!["a".into(), "c".into()], vec!["a".into(), "c".into()]));
    // The list the original is playing stays in the file.
    let mut stored: Value = serde_json::from_slice(&lock(&dav.files)[file].1).unwrap();
    stored["data"]["tempList"] = json!([{ "id": "temp" }]);
    lock(&dav.files).insert(file.into(), (900, stored.to_string().into_bytes()));
    a.add("favorites", &["d"]);
    assert_eq!(run(&ca), "歌单同步完成");
    let stored: Value = serde_json::from_slice(&lock(&dav.files)[file].1).unwrap();
    assert_eq!(stored["data"]["tempList"][0]["id"], "temp");

    // A damaged file never empties the lists.
    lock(&dav.files).insert(file.into(), (901, b"{\"data\":{}}".to_vec()));
    assert!(run(&cb).contains("格式无效"));
    assert_eq!(b.names("favorites").len(), 2);
    ca.upload_all().unwrap();
    idle(&ca);
    cb.download_all().unwrap();
    idle(&cb);
    assert_eq!(sorted(b.names("favorites")), ["a", "c", "d"]);

    let scripts = vec![SourceScript { name: "源".into(), text: "/** @name 源 */".into() }];
    ca.upload_sources(scripts.clone()).unwrap();
    idle(&ca);
    cb.download_sources().unwrap();
    idle(&cb);
    assert_eq!(cb.take_sources(), scripts);
    assert!(!std::fs::read_to_string(a.folder.join("sync/cloud.json")).unwrap().contains("\"p\""));

    // Automatic: an edit reaches the cloud by itself.
    ca.configure(&dav.url, "u", None, "/我的 歌单/", true).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    a.add("favorites", &["automatic"]);
    wait("uploaded", || String::from_utf8_lossy(&lock(&dav.files)[file].1).contains("automatic"));
}
