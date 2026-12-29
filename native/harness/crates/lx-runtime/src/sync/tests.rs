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
        // A song may go between the two steps while the devices talk. Then it is read again.
        let songs = (0..50).find_map(|_| {
            let keys = db.keys(id, "").unwrap();
            db.fetch(id, keys.iter()).ok()
        });
        songs.unwrap().into_iter().map(|s| s.name).collect()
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
    client.connect(&host, "", None).unwrap();
    wait("asks for a code", || client.view().needs_code);
    client.connect(&host, "x", None).unwrap();
    wait("refuses a wrong code", || client.view().needs_code && client.view().message.contains("过期"));
    client.connect(&host, &server.view().code, None).unwrap();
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
    client.connect(&host, "", None).unwrap();
    wait("needs a code again", || client.view().needs_code);
    let text = std::fs::read_to_string(a.folder.join("sync/config.json")).unwrap();
    assert!(!text.contains(&server.view().code));
    server.serve(false, 0).unwrap();
    wait("port is free", || std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
}

#[test]
fn emptied_lists_stay_empty_everywhere() {
    use crate::lists::{Origin, Refreshed};
    let (a, b) = (Place::new("empty-a"), Place::new("empty-b"));
    let chart = [song("一"), song("二"), song("三")];
    let id = a.store().adopt("榜单", &Origin::chart("wy", 7), &chart).unwrap();
    let own = a.store().name(None, "自建").unwrap();
    a.add(&own, &["留", "着"]);
    a.add("favorites", &["爱一", "爱二"]);
    for place in [&a, &b] {
        place.add("queue", &["等"]);
        place.add("history", &["听过"]);
    }
    let (server, client) = (a.open(), b.open());
    let port = free_port();
    let host = format!("127.0.0.1:{port}");
    server.serve(true, port).unwrap();
    wait("server runs", || server.view().running);
    client.connect(&host, &server.view().code, None).unwrap();
    wait("the lists are there", || {
        if server.view().choice.is_some() {
            server.choose(Some("merge_local_remote")).unwrap();
        }
        b.names(&id).len() == 3 && b.names("favorites").len() == 2 && b.names(&own).len() == 2
    });
    let kept = (a.names(&own), b.names(&own));
    for place in [&a, &b] {
        place.store().set_follow(&id, |f| f.auto = true).unwrap();
    }

    // One song goes on a. b still follows, and finds out from the platform that somebody took it out.
    let key = song("二").key();
    assert_eq!(a.store().take_out(&id, Some(std::slice::from_ref(&key))).unwrap(), (1, true));
    wait("one song goes on b", || b.names(&id) == ["一", "三"]);
    let follow = b.store().follows()[&id].clone();
    assert_eq!((follow.auto, follow.removed), (true, vec![key]));
    assert_eq!(b.store().refresh(&id, &chart, follow.cut, true).unwrap(), Refreshed::Stopped);
    assert!(!b.store().follows()[&id].auto);
    assert_eq!((a.names(&id), b.names(&id)), (vec!["一".to_string(), "三".into()], vec!["一".to_string(), "三".into()]));

    // Gone from the platform itself: a reads it first, b goes on following.
    for place in [&a, &b] {
        place.store().set_follow(&id, |f| f.auto = true).unwrap();
    }
    let cut = a.store().follows()[&id].cut;
    assert_eq!(a.store().refresh(&id, &chart[..1], cut, true).unwrap(), Refreshed::Done);
    wait("the change of the platform reaches b", || b.names(&id) == ["一"]);
    let cut = b.store().follows()[&id].cut;
    assert_eq!(b.store().refresh(&id, &chart[..1], cut, true).unwrap(), Refreshed::Done);
    assert!(b.store().follows()[&id].auto);

    // All of it, while both are connected.
    a.store().take_out(&id, None).unwrap();
    wait("emptied on b", || b.names(&id).is_empty());

    // And while b is away. It comes back with its old songs, which stay gone; a copy was made before.
    client.stop();
    wait("left", || server.view().devices.iter().all(|d| !d.connected));
    a.store().take_out("favorites", None).unwrap();
    drop(client);
    let client = b.open();
    wait("emptied after it came back", || b.names("favorites").is_empty());
    std::thread::sleep(Duration::from_millis(600));
    assert!(a.names("favorites").is_empty() && b.names("favorites").is_empty() && a.names(&id).is_empty() && b.names(&id).is_empty());
    assert_eq!((a.names(&own), b.names(&own)), kept);
    assert!(a.store().lists().unwrap().iter().any(|l| l.id == id) && b.store().lists().unwrap().iter().any(|l| l.id == id));
    for place in [&a, &b] {
        assert_eq!((place.names("queue"), place.names("history")), (vec!["等".to_string()], vec!["听过".to_string()]));
    }
    let copy = client.view().history[0].clone();
    client.restore(copy.id).unwrap();
    wait("the copy brings them back", || sorted(a.names("favorites")) == ["爱一", "爱二"]);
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
    client.connect(&format!("http://127.0.0.1:{port}"), &server.view().code, None).unwrap();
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
    let known = Place::new("guard2").open();
    known.connect(&format!("http://127.0.0.1:{port}"), &server.view().code, None).unwrap();
    wait("joined", || known.view().last_sync > 0);
    for _ in 0..10 {
        assert_eq!(address.get("/ah", &[("m", "AAAA")]).unwrap(), (401, wire::AUTH_FAILED.into()));
    }
    assert_eq!(address.get("/ah", &[("m", "AAAA")]).unwrap(), (403, wire::BLOCKED.into()));
    // From other networks all have the same address: those that were let in come back all the same.
    let before = known.view().last_sync;
    known.stop();
    known.connect(&format!("http://127.0.0.1:{port}"), "", None).unwrap();
    wait("known devices come back", || known.view().last_sync > before);
    server.refresh_code().unwrap();
    assert_eq!(address.get("/ah", &[("m", "AAAA")]).unwrap().0, 401);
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

/// What the plugin host does: tell what is there, install what came.
fn sources(place: &Place, sync: &Sync) -> Vec<Thing> {
    let folder = place.folder.join("sources");
    std::fs::create_dir_all(&folder).unwrap();
    for new in sync.new_things() {
        assert_eq!(new.kind, SOURCE);
        std::fs::write(folder.join(&new.name), new.text).unwrap();
    }
    let mut all: Vec<_> = std::fs::read_dir(&folder).unwrap().map(|f| f.unwrap().path()).map(|path| {
        let text = std::fs::read_to_string(&path).unwrap();
        let name: String = path.file_name().unwrap().to_string_lossy().into();
        Thing { kind: SOURCE.into(), key: name.clone(), version: text.rsplit(' ').next().unwrap().into(), enabled: true, files: vec![(name.clone(), path)], name, ..Default::default() }.hashed().unwrap()
    }).collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    sync.set_things(sync.wants(SOURCE).then(|| all.clone()));
    all
}
#[test]
fn custom_sources_follow_and_removals_stay_here() {
    let (a, b) = (Place::new("sources-a"), Place::new("sources-b"));
    let write = |p: &Place, name: &str, text: &str| {
        std::fs::create_dir_all(p.folder.join("sources")).unwrap();
        std::fs::write(p.folder.join("sources").join(name), format!("{name} {text}")).unwrap();
    };
    write(&a, "from a", "1");
    write(&a, "both", "1.9");
    write(&b, "from b", "1");
    write(&b, "both", "1.10");
    let (server, client) = (a.open(), b.open());
    let port = free_port();
    server.serve(true, port).unwrap();
    wait("server runs", || server.view().running);
    client.connect(&format!("http://127.0.0.1:{port}"), &server.view().code, None).unwrap();
    let text = |all: Vec<Thing>| all.into_iter().map(|s| format!("{}={}", s.name, s.version)).collect::<Vec<_>>();
    // Both hosts always run.
    let have = || (text(sources(&a, &server)), text(sources(&b, &client)));
    let both = |want: &[&str]| { let (a, b) = have(); a == want && b == want };
    let run = |ms| { let end = Instant::now() + Duration::from_millis(ms); while Instant::now() < end { have(); std::thread::sleep(Duration::from_millis(50)); } };
    wait("both have all", || both(&["both=1.10", "from a=1", "from b=1"]));
    run(700);

    // A change follows even without a higher number.
    write(&b, "from a", "0.5");
    wait("a change", || both(&["both=1.10", "from a=0.5", "from b=1"]));
    run(700);
    // Removed here: it stays there and does not come back.
    std::fs::remove_file(a.folder.join("sources/from b")).unwrap();
    write(&a, "later", "1");
    wait("a new one", || have().1.contains(&"later=1".to_owned()));
    run(700);
    assert_eq!(have().0, ["both=1.10", "from a=0.5", "later=1"]);
    assert!(have().1.contains(&"from b=1".to_owned()));

    // Switched off on one side nothing moves in either direction; on again everything does.
    client.share(SOURCE, false).unwrap();
    assert!(!client.wants(SOURCE));
    write(&a, "off", "1");
    write(&b, "off b", "1");
    let end = Instant::now() + Duration::from_millis(900);
    while Instant::now() < end {
        assert!(!have().1.contains(&"off=1".to_owned()) && !have().0.contains(&"off b=1".to_owned()));
        std::thread::sleep(Duration::from_millis(50));
    }
    client.share(SOURCE, true).unwrap();
    wait("on again", || have().1.contains(&"off=1".to_owned()) && have().0.contains(&"off b=1".to_owned()));
    assert_eq!((server.view().message, client.view().message), (String::new(), String::new()));
}

#[test]
fn only_what_is_chosen_is_shared() {
    let (a, b) = (Place::new("kinds-a"), Place::new("kinds-b"));
    a.add("favorites", &["a"]);
    Rules::edit(&a.store(), |r| r.add("坏歌", "甲")).unwrap();
    let (server, client) = (a.open(), b.open());
    assert!(client.share("songs", true).is_err());
    client.share("list", false).unwrap();
    let port = free_port();
    server.serve(true, port).unwrap();
    wait("server runs", || server.view().running);
    client.connect(&format!("http://127.0.0.1:{port}"), &server.view().code, None).unwrap();
    wait("only the rules", || Rules::load(&b.store()).text() == "坏歌@甲" && client.view().last_sync > 0);
    a.add("favorites", &["later"]);
    std::thread::sleep(Duration::from_millis(700));
    assert!(b.names("favorites").is_empty());
    // It counts as soon as it is switched, on either side.
    client.share("list", true).unwrap();
    wait("the lists as well", || b.names("favorites").len() == 2);
    wait("connected again", || server.view().devices.iter().any(|d| d.connected));
    server.share("dislike", false).unwrap();
    wait("met again", || server.view().devices.iter().any(|d| d.connected) && client.view().running && client.view().message.is_empty());
    Rules::edit(&a.store(), |r| r.add("", "乙")).unwrap();
    a.add("favorites", &["last"]);
    wait("lists still follow", || b.names("favorites").len() == 3);
    assert_eq!(Rules::load(&b.store()).text(), "坏歌@甲");

    // Single things, and a plugin of several files.
    let folder = a.folder.join("p");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("x.js"), "1").unwrap();
    std::fs::write(folder.join("x.png"), [0, 255, 7]).unwrap();
    let files = ["x.js", "x.png"].map(|n| (format!("s/{n}"), folder.join(n)));
    let plugin = |key: &str| Thing { kind: PLUGIN.into(), key: key.into(), name: key.into(), enabled: true, files: files[..if key == "one" { 2 } else { 1 }].to_vec(), ..Default::default() }.hashed().unwrap();
    server.share(PLUGIN, true).unwrap();
    client.share(PLUGIN, true).unwrap();
    server.pick(PLUGIN, "two", false);
    wait("asked", || server.wants(PLUGIN) && client.wants(PLUGIN));
    server.set_things(Some(vec![plugin("one"), plugin("two")]));
    client.set_things(Some(vec![]));
    let mut came = Vec::new();
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        came.extend(client.new_things());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(came.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["one"]);
    assert_eq!(came[0].files().unwrap(), [("s/x.js".to_owned(), b"1".to_vec()), ("s/x.png".to_owned(), vec![0, 255, 7])]);
    server.pick(PLUGIN, "two", true);
    wait("the other one", || client.new_things().iter().any(|t| t.key == "two"));
}

/// Answers what the plugin host would.
fn host_of(sync: &Sync, own: &str) {
    if sync.settings_wanted() {
        sync.set_settings(own.into());
    }
}
#[test]
fn everything_goes_the_way_the_user_wants() {
    let (a, b) = (Place::new("way-a"), Place::new("way-b"));
    let (server, client) = (a.open(), b.open());
    server.set_name("客厅");
    client.set_name("手机");
    client.set_kind("phone");
    let port = free_port();
    let host = format!("127.0.0.1:{port}");
    server.serve(true, port).unwrap();
    wait("server runs", || server.view().running);
    assert!(server.invitation().0.contains("n="));
    let source = |place: &Place, name: &str, text: &str| {
        let path = place.folder.join(format!("{name}.js"));
        std::fs::write(&path, text).unwrap();
        Thing { kind: SOURCE.into(), key: name.into(), name: name.into(), version: "1".into(), enabled: true, files: vec![(String::new(), path)], ..Default::default() }.hashed().unwrap()
    };
    let turn = || {
        host_of(&server, "设置甲");
        host_of(&client, "设置乙");
    };
    let own = |sync: &Sync| std::cell::RefCell::new((sync.new_things(), sync.new_settings()));
    let (at_a, at_b) = (own(&server), own(&client));
    let look = |sync: &Sync, all: &std::cell::RefCell<(Vec<NewThing>, Option<NewSettings>)>| {
        turn();
        let mut all = all.borrow_mut();
        all.0.extend(sync.new_things());
        if let Some(new) = sync.new_settings() {
            all.1 = Some(new);
        }
        all.1.is_some()
    };

    // The client becomes like the server: nobody is asked, and what only the client had is in a backup.
    a.add("favorites", &["a", "both"]);
    b.add("favorites", &["b", "both"]);
    server.set_things(Some(vec![source(&a, "共有", "server"), source(&a, "甲", "a")]));
    client.set_things(Some(vec![source(&b, "共有", "client"), source(&b, "乙", "b")]));
    assert!(client.connect(&host, "x", Some("sideways")).is_err());
    client.connect(&host, &server.view().code, Some("take")).unwrap();
    wait("settings come", || look(&client, &at_b));
    assert_eq!(b.names("favorites"), a.names("favorites"));
    assert_eq!(sorted(a.names("favorites")), ["a", "both"]);
    let (things, settings) = at_b.take();
    let settings = settings.unwrap();
    assert_eq!((settings.from.as_str(), settings.text.as_str()), ("客厅", "设置甲"));
    assert_eq!(sorted(things.into_iter().map(|t| t.key).collect()), ["共有", "甲"], "all that differ, whatever the version");
    assert!(client.view().history.iter().any(|k| k.songs == 2) && server.view().history.is_empty());
    wait("the server knows", || server.notes().iter().any(|n| n == "「手机」已换成这台设备的设置、2 个音源"));
    assert!(server.new_things().is_empty() && server.view().choice.is_none(), "one way only");
    let seen = server.view().devices[0].clone();
    assert_eq!((seen.name.as_str(), seen.kind.as_str(), seen.connected, seen.copies), ("手机", "phone", true, true));
    let seen = client.view().devices[0].clone();
    assert_eq!((seen.name.as_str(), seen.kind.as_str(), seen.connected, seen.copies), ("客厅", "computer", true, true));

    // Edits still go both ways.
    b.add("favorites", &["later"]);
    wait("live", || a.names("favorites").iter().any(|n| n == "later"));

    // From the list of devices, on either side and either way.
    client.set_things(Some(vec![source(&b, "共有", "changed on the client")]));
    assert!(server.copy("nobody", "take").is_err());
    server.copy(&server.view().devices[0].id, "take").unwrap();
    wait("the server takes", || look(&server, &at_a));
    let (things, settings) = at_a.take();
    assert_eq!((settings.unwrap().text.as_str(), things.len()), ("设置乙", 1));
    wait("connected", || client.view().devices.len() == 1);
    client.copy(&client.view().devices[0].id, "give").unwrap();
    wait("the client gives", || look(&server, &at_a));
    assert!(client.new_settings().is_none());

    // Both keep their settings, or one does not give them away.
    wait("connected again", || client.view().devices.len() == 1);
    server.share(SETTINGS, false).unwrap();
    assert!(!server.shared().0.iter().any(|k| k == SETTINGS));
    client.copy(&client.view().devices[0].id, "take").unwrap();
    wait("says so", || { turn(); client.notes().iter().any(|n| n.contains("没有打开「设置」的同步")) });
    assert!(client.new_settings().is_none());

    // A backup of settings comes back as settings.
    client.keep_settings("与「客厅」同步前", "旧设置").unwrap();
    let kept = client.view().history[0].clone();
    assert!(kept.settings);
    client.restore(kept.id).unwrap();
    client.new_things();
    let back = client.new_settings().unwrap();
    assert_eq!((back.from.as_str(), back.text.as_str()), ("", "旧设置"));
}
#[test]
fn an_empty_device_takes_nothing_away() {
    let (a, b) = (Place::new("way-c"), Place::new("way-d"));
    b.add("favorites", &["b"]);
    let (server, client) = (a.open(), b.open());
    let port = free_port();
    server.serve(true, port).unwrap();
    wait("server runs", || server.view().running);
    client.connect(&format!("127.0.0.1:{port}"), &server.view().code, Some("take")).unwrap();
    wait("joined", || a.names("favorites") == ["b"]);
    assert_eq!(b.names("favorites"), ["b"]);
}
