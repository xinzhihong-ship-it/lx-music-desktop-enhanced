use super::*;
use crate::scripts::{Host, Script};
use std::time::Instant;

fn until(what: &str, mut test: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !test() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// One plugin adds a platform and a mode, another one changes what the first says and offers something of its own.
#[test]
fn plugins_answer_for_the_player() {
    let _turn = crate::scripts::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("lx-bus-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write = |name: &str, code: &str| {
        let path = dir.join(name);
        std::fs::write(&path, code).unwrap();
        Script { id: format!("user.bus.{name}"), name: name.into(), version: "1".into(), path, domains: vec![], commands: vec![], programs: vec![], seal: String::new(), home: Default::default() }
    };
    let first = write("a", r#"
        lx.platform({
            id: 'demo', name: '示例平台', short: '示例', links: ['demo.example'], charts: [{ id: 'top', name: '热歌' }],
            search: ({ text, page }) => ({ songs: [{ id: 7, name: text, singer: '甲', duration: 61, qualities: ['320k'] }, { name: '没有编号' }], total: 41 }),
            chart: ({ id }) => [{ id: id + '1', name: '第一' }],
            url: ({ song, quality }) => `https://demo.example/${song.meta.songId}?q=${quality}`,
            lyrics: ({ song }) => '[00:01.00]' + song.name,
            songlist: async () => { throw new Error('歌单没有公开') },
        })
        lx.mode({ id: 'back', name: '倒着放', next: ({ index }) => index > 0 ? index - 1 : null })
        lx.command('next-track', async (cmd, usual) => { await usual(); return '换了一首' })
        lx.provide('统计.本周', ({ days }) => ({ days, songs: 3 }), { about: '听了几首' })
        lx.on('喂', text => console.log('听到', text))
        console.log('半个字', '😀'.slice(0, 1) + '|\\ud83d|😀')
    "#);
    let second = write("b", r#"
        lx.provide('search', async (ask, usual) => {
            const found = await usual({ ...ask, text: ask.text + '！' })
            found.songs.reverse()
            return found
        }, { when: { source: 'demo' } })
        lx.provide('hot', () => { throw new Error('坏了') }, { when: { source: 'demo' } })
        lx.provide('tips', () => undefined)
        lx.provide('转圈', () => lx.call('转圈'))
        lx.call('统计.本周', { days: 7 }).then(v => { console.log('统计', v.songs, v.days); lx.emit('喂', '你好') })
        lx.call('没有的').catch(e => console.log(e.message))
        lx.run('toggle-plugin').catch(e => console.log(e.message))
    "#);
    let mut host = Host::default();
    host.sync(&[first.clone(), second.clone()], &dir);
    let log = |id: &str, text: &str| host.status().get(id).is_some_and(|s| s.log.iter().any(|l| l.contains(text)));
    until("both answer", || takes("tips", &json!({})) && platform("demo").is_some() && modes().iter().any(|m| m.name == "倒着放"));

    until("half a character", || log("user.bus.a", "半个字 \u{fffd}|\\ud83d|😀"));
    // b comes after a, but only a knows the platform: its answer counts first.
    let page = crate::catalog::find("demo", "晴天", 1).unwrap();
    assert_eq!((page.total, page.items.len()), (41, 1));
    let song = &page.items[0];
    let info = song.info().unwrap();
    assert_eq!((song.name.as_str(), song.length.as_str(), &info["id"]), ("晴天", "01:01", &json!("demo_7")));
    assert_eq!(info["meta"]["_qualitys"]["320k"].is_object(), true);
    assert_eq!(song_in(&song_out(song), "").unwrap().info().unwrap(), info);
    let place = crate::attempts::find(song, "flac", false, false).unwrap();
    assert_eq!(place.url, "https://demo.example/7?q=flac");
    assert_eq!(lyrics(song).unwrap().unwrap()[0], "[00:01.00]晴天");
    let chart = platform("demo").unwrap().charts[0].0;
    assert_eq!(crate::catalog::board_songs("demo", chart).unwrap()[0].info().unwrap()["id"], "demo_top1");
    assert_eq!(crate::catalog::open_songlist("demo", 5).unwrap_err().to_string(), "歌单没有公开");
    assert_eq!(crate::catalog::share_platform("https://www.demo.example/list/3"), Some("demo"));
    assert_eq!(crate::catalog::platform_label("demo"), "示例");

    let mode = modes().into_iter().find(|m| m.name == "倒着放").unwrap().id;
    assert_eq!(call("next", json!({ "mode": mode, "index": 2, "usual": 3 })), Ok(json!(1)));
    assert_eq!(call("next", json!({ "mode": "list", "index": 2, "usual": 3 })), Ok(json!(3)));
    assert_eq!(call("统计.本周", json!({ "days": 1 })).unwrap()["songs"], 3);
    assert!(call("转圈", json!({})).is_err());
    assert!(crate::catalog::words::hot("demo").unwrap_err().to_string().contains("坏了"));

    // The usual way of a command is the player's, without the plugin in front of it.
    let asked = std::thread::spawn(|| ask("command:next-track", &json!({ "cmd": "next-track" }), PATIENCE));
    let mut order = None;
    until("the command", || { order = crate::scripts::orders().pop(); order.is_some() });
    let order = order.unwrap();
    assert_eq!(order.cmd["cmd"], "next-track");
    assert!(!within(order.origin.clone(), || takes("command:next-track", &order.cmd)));
    order.answer(Ok(None));
    assert_eq!(asked.join().unwrap(), Some(Ok(json!("换了一首"))));

    until("a plugin asks another", || log("user.bus.b", "统计 3 7") && log("user.bus.b", "没有「没有的」这个接口") && log("user.bus.b", "插件不能执行「toggle-plugin」"));
    until("and says something", || { for w in host.wishes() { if let crate::scripts::Wish::Say { name, data } = w { host.pass_on(&name, &data) } } log("user.bus.a", "听到 你好") });
    until("mistakes are told", || { host.wishes(); log("user.bus.b", "坏了") });
    host.sync(&[], &dir);
    until("nothing is left", || platform("demo").is_none() && !takes("tips", &json!({})));
    let _ = std::fs::remove_dir_all(dir);
}
/// A video tells its plugin that the next episode began while the page is drawn again: that must not get lost.
#[test]
fn a_video_is_heard_while_its_page_changes() {
    let _turn = crate::scripts::TURN.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("lx-bus-film-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("v");
    std::fs::write(&path, r#"
        let heard = []
        lx.page({ id: 'film', name: '片', show: ({ of }) => [
            { button: true, name: '点', do: () => 'pressed' },
            { video: ['https://a.example/1.mp4'], do: e => { heard.push((of || '') + e.type) } },
            { video: ['https://a.example/2.mp4'], do: e => { heard.push('second ' + e.type) } },
        ] })
        lx.provide('heard', () => heard)
    "#).unwrap();
    let script = Script { id: "user.bus.v".into(), name: "v".into(), version: "1".into(), path, domains: vec![], commands: vec![], programs: vec![], seal: String::new(), home: Default::default() };
    let mut host = Host::default();
    host.sync(&[script], &dir);
    until("it runs", || takes("heard", &json!({})));
    let runs = |args: Value| -> Vec<String> {
        let page = call("page:user.bus.v/film", args).unwrap().to_string();
        page.split("\"run\":\"").skip(1).map(|t| t.split('"').next().unwrap().to_owned()).collect()
    };
    let (first, other) = (runs(json!({})), runs(json!({ "of": "other " })));
    for _ in 0..5 {
        let now = runs(json!({}));
        assert_eq!(now[1..], first[1..]);
        assert_ne!(now[0], first[0]);
    }
    assert!(first[1] != first[2] && !other.contains(&first[1]));
    let press = |run: &str, kind: &str| call("press:user.bus.v", json!({ "run": run.split_once('#').unwrap().1, "value": { "type": kind } }));
    press(&first[1], "play").unwrap();
    press(&first[2], "play").unwrap();
    press(&other[1], "ended").unwrap();
    assert!(press(&first[0], "").is_err());
    assert_eq!(call("heard", json!({})).unwrap(), json!(["play", "second play", "other ended"]));
    host.sync(&[], &dir);
    until("nothing is left", || !takes("heard", &json!({})));
    let _ = std::fs::remove_dir_all(dir);
}
