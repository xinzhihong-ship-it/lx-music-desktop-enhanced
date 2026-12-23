//! Songs like a given one, straight from the platforms. Works without an account; a signed-in one
//! only makes the choice more personal.
use super::*;

/// At most this many songs.
const MOST: usize = 50;

/// What one platform puts beside a song of its own.
fn beside(song: &Song) -> Result<Vec<Song>> {
    let info = song.info()?;
    let m = &info["meta"];
    match info["source"].as_str().unwrap_or_default() {
        "wy" => wy::similar(&text(&m["songId"])),
        "tx" => tx::similar(m),
        "kg" => kg::similar(&text(&m["hash"]), &text(&m["songId"])),
        "bili" => crate::bili::similar(&text(&m["platformData"]["bvid"])),
        _ => Ok(Vec::new()),
    }
}
/// Songs like this one from every platform that recommends any and is switched on, each asked for the
/// same song of its own. Files on this computer work too. Blocks.
pub fn similar_songs(song: &Song) -> Result<Vec<Song>> {
    let own = song.info().map(|v| text(&v["source"])).unwrap_or_default();
    // Videos beside a video are no songs, so Bilibili only helps out for its own.
    let others = crate::transfer::platforms().into_iter().filter(|p| *p != own && ["wy", "tx", "kg"].contains(&p.as_str())).collect::<Vec<_>>();
    let (first, more) = std::thread::scope(|s| {
        let first = s.spawn(|| beside(song).map_err(|e| e.to_string()));
        let seeds = catalog::same_songs(song, &others);
        let more = seeds.into_iter().map(|seed| s.spawn(move || beside(&seed).ok())).collect::<Vec<_>>();
        let more = more.into_iter().filter_map(|t| t.join().ok()?).collect::<Vec<_>>();
        (first.join().unwrap_or_else(|_| Err("查询中断".into())), more)
    });
    let (first, trouble) = match first {
        Ok(songs) => (songs, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let songs = merge(song, std::iter::once(first).chain(more).collect());
    if songs.is_empty() {
        return Err(trouble.unwrap_or_else(|| "平台没有找到相似歌曲".into()).into());
    }
    Ok(songs)
}
/// The same for all recordings of a song by the same people.
fn mark(song: &Song) -> (String, String) {
    let mut name = String::new();
    let mut depth = 0;
    for c in song.name.chars() {
        match c {
            '(' | '（' => depth += 1,
            ')' | '）' if depth > 0 => depth -= 1,
            _ if depth == 0 => name.push(c),
            _ => {}
        }
    }
    let name = catalog::plain(&name);
    // All of the name may stand in brackets.
    (if name.is_empty() { catalog::plain(&song.name) } else { name }, catalog::singers(&song.artist))
}
/// The lists take turns, without the song itself and without doubles.
fn merge(song: &Song, lists: Vec<Vec<Song>>) -> Vec<Song> {
    let mut seen = std::collections::HashSet::from([mark(song)]);
    let longest = lists.iter().map(Vec::len).max().unwrap_or_default();
    let mut lists = lists.into_iter().map(Vec::into_iter).collect::<Vec<_>>();
    let mut out = Vec::new();
    for _ in 0..longest {
        for next in lists.iter_mut().filter_map(Iterator::next) {
            if out.len() < MOST && seen.insert(mark(&next)) {
                out.push(next);
            }
        }
    }
    out
}

#[test]
fn lists_take_turns_without_doubles() {
    let song = |source: &str, name: &str, artist: &str| Song::from_info(serde_json::json!({"id": format!("{source}_{name}"), "source": source, "name": name, "singer": artist, "interval": "03:00", "meta": {"songId": name, "albumName": ""}})).unwrap();
    let lists = vec![
        vec![song("wy", "晴天 (Live)", "周杰伦"), song("wy", "七里香", "周杰伦"), song("wy", "合唱", "甲、乙")],
        vec![song("tx", "稻香", "周杰伦"), song("tx", "合唱", "乙/甲"), song("tx", "晴天", "别人")],
        vec![],
    ];
    let names = |all: Vec<Song>| all.into_iter().map(|s| (s.name, s.artist)).collect::<Vec<_>>();
    let got = names(merge(&song("kw", "晴天", "周杰伦"), lists));
    let want = [("稻香", "周杰伦"), ("七里香", "周杰伦"), ("合唱", "乙/甲"), ("晴天", "别人")];
    assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
    let many = |source: &str| (0..80).map(|i| song(source, &format!("{source}{i}"), "人")).collect::<Vec<_>>();
    assert_eq!(merge(&song("kw", "x", ""), vec![many("wy"), many("tx")]).len(), MOST);
}
#[test]
#[ignore = "contacts the platforms"]
fn every_platform_recommends() {
    let mut failed = Vec::new();
    // With the others on, songs of platforms that recommend nothing find some too.
    for (source, on) in [("wy", false), ("tx", false), ("kg", false), ("bili", false), ("kw", true), ("mg", true), ("wy", true)] {
        crate::transfer::set_platforms(if on { ["wy", "tx", "kg"].map(String::from).into() } else { vec![] });
        let songs = catalog::search("周杰伦 晴天", source).run().and_then(|r| match r {
            crate::online::Response::Songs(_, songs, _) => similar_songs(&songs[0]),
            _ => Err("no songs".into()),
        });
        match songs {
            Ok(list) => {
                let from = |p: &str| list.iter().filter(|s| s.info().is_ok_and(|v| v["source"] == p)).count();
                println!("{source} {} {} - {} | wy {} tx {} kg {}", list.len(), list[0].name, list[0].artist, from("wy"), from("tx"), from("kg"));
            },
            Err(e) => failed.push(format!("{source}: {e}")),
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}
