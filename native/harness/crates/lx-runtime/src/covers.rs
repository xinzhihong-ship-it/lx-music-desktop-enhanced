//! Covers of songs that were saved without the address of one. Lists of the original leave it out for
//! several platforms, and so do the lists of a Kugou account.
//!
//! A list shows such a song with a `find:` address, which says what to ask for. Only what is on screen
//! is asked for, many at once where the platform allows it.
use crate::{account, catalog, net};
use serde_json::Value;
use std::{collections::HashMap, sync::{LazyLock, Mutex}, time::{Duration, Instant}};

const MARK: &str = "find:";
/// A song without a cover is not asked for again before this.
const RETRY: Duration = Duration::from_secs(120);
const KEPT: usize = 20_000;
type Known = HashMap<String, Result<String, Instant>>;
static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);

pub fn is_wanted(cover: &str) -> bool {
    cover.starts_with(MARK)
}
/// The address of the cover, a `find:` address, or nothing if there is no way to find one.
pub fn of(v: &Value) -> String {
    let m = &v["meta"];
    if let Some(known) = m["picUrl"].as_str().filter(|s| s.starts_with("http")) {
        return if crate::song_index::owns(known) { known.to_owned() } else { net::secure(known) };
    }
    let word = |k: &str| m[k].as_str().filter(|s| !s.is_empty() && s.len() <= 64 && s.bytes().all(|c| c.is_ascii_alphanumeric()));
    let number = || catalog::number(&m["songId"]).filter(|n| *n > 0).map(|n| n.to_string());
    let source = v["source"].as_str().unwrap_or_default();
    let what = match source {
        "tx" => match word("albumMid") {
            Some(mid) => return tencent(mid),
            None => word("songmid").or_else(|| word("songId")).map(str::to_owned),
        },
        "kg" => word("hash").map(str::to_owned),
        "kw" | "wy" => number(),
        _ => None,
    };
    what.map(|what| format!("{MARK}{source}:{what}")).unwrap_or_default()
}
/// The addresses behind some `find:` addresses, empty for those without one. Blocks.
pub fn find(wanted: &[String]) -> Vec<String> {
    let mut ask: HashMap<&str, Vec<&str>> = HashMap::new();
    {
        let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        for one in wanted {
            let fresh = known.get(one).is_some_and(|k| k.as_ref().map_or_else(|at| at.elapsed() < RETRY, |_| true));
            if let Some((source, id)) = one.strip_prefix(MARK).and_then(|w| w.split_once(':')).filter(|_| !fresh) {
                let ids = ask.entry(source).or_default();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
    }
    for (source, ids) in ask {
        let found = match source {
            "kg" => in_parts(&ids, 100, |part| account::kugou_covers(part).unwrap_or_default()),
            "wy" => in_parts(&ids, 200, |part| netease(part).unwrap_or_default()),
            "kw" => in_parts(&ids, 1, |part| kuwo(part[0]).map(|url| (part[0].to_owned(), url)).into_iter().collect()),
            "tx" => in_parts(&ids, 50, |part| qq(part).unwrap_or_default()),
            _ => continue,
        };
        let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        if known.len() > KEPT {
            known.clear();
        }
        for id in ids {
            let url = found.iter().find(|(k, _)| k.eq_ignore_ascii_case(id)).map(|(_, url)| url).filter(|u| u.starts_with("http"));
            known.insert(format!("{MARK}{source}:{id}"), url.map(|u| net::secure(&u.replace("{size}", "480"))).ok_or_else(Instant::now));
        }
    }
    let known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    wanted.iter().map(|w| known.get(w).and_then(|k| k.clone().ok()).unwrap_or_default()).collect()
}
/// Asks for `size` at a time, four requests side by side.
fn in_parts(ids: &[&str], size: usize, ask: impl Fn(&[&str]) -> Vec<(String, String)> + Sync) -> Vec<(String, String)> {
    let parts = ids.chunks(size).collect::<Vec<_>>();
    if let [one] = parts[..] {
        return ask(one);
    }
    let (next, found) = (std::sync::atomic::AtomicUsize::new(0), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..parts.len().min(4) {
            s.spawn(|| {
                while let Some(part) = parts.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let some = ask(part);
                    found.lock().unwrap_or_else(|e| e.into_inner()).extend(some);
                }
            });
        }
    });
    found.into_inner().unwrap_or_else(|e| e.into_inner())
}

fn kuwo(id: &str) -> Option<String> {
    let url = format!("https://artistpicserver.kuwo.cn/pic.web?corp=kuwo&type=rid_pic&pictype=500&size=500&rid={id}");
    Some(String::from_utf8(net::bytes(&url, 4096).ok()?).ok()?.trim().to_owned())
}
fn tencent(album: &str) -> String {
    format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{album}.jpg")
}
fn qq(ids: &[&str]) -> crate::Result<Vec<(String, String)>> {
    let v = crate::lyrics::qq_ask("music.trackInfo.UniformRuleCtrl", "CgiGetTrackInfo", serde_json::json!({ "mids": ids, "types": vec![0; ids.len()] }))?;
    let one = |row: &Value| Some((row["mid"].as_str()?.to_owned(), tencent(row["album"]["mid"].as_str().filter(|mid| !mid.is_empty())?)));
    Ok(v["tracks"].as_array().into_iter().flatten().filter_map(one).collect())
}
fn netease(ids: &[&str]) -> crate::Result<Vec<(String, String)>> {
    let v = catalog::json_url(&format!("https://music.163.com/api/song/detail?ids={}", net::encode(&format!("[{}]", ids.join(",")))))?;
    let one = |row: &Value| Some((catalog::number(&row["id"])?.to_string(), row["album"]["picUrl"].as_str()?.to_owned()));
    Ok(v["songs"].as_array().into_iter().flatten().filter_map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn says_what_to_ask_for() {
        let song = |source: &str, meta: Value| of(&json!({ "source": source, "meta": meta }));
        assert_eq!(song("kg", json!({"picUrl":"https://a.b/c.jpg","hash":"AB"})), "https://a.b/c.jpg");
        assert_eq!(song("kg", json!({"picUrl":"","hash":"AB12"})), "find:kg:AB12");
        assert_eq!(song("kw", json!({"picUrl":null,"songId":"228908"})), "find:kw:228908");
        assert_eq!(song("wy", json!({"songId":186016})), "find:wy:186016");
        assert_eq!(song("tx", json!({"albumMid":"003DFRzD192KKD"})), "https://y.gtimg.cn/music/photo_new/T002R500x500M000003DFRzD192KKD.jpg");
        // Nothing of a list can lead a request elsewhere.
        assert_eq!(song("kg", json!({"hash":"AB\",\"x"})), "");
        assert_eq!(song("tx", json!({"songmid":"0039MnYb0qxYhV"})), "find:tx:0039MnYb0qxYhV");
        assert_eq!(song("tx", json!({"songmid":"1&x=2"})), "");
        assert_eq!(song("bili", json!({"songId":1})), "");
        assert!(find(&["https://a.b/c.jpg".into(), "find:none:1".into()]).iter().all(String::is_empty));
    }
    #[test]
    #[ignore = "contacts the platforms"]
    fn covers_arrive() {
        // As found, and as saved without an address.
        std::thread::scope(|s| {
            for source in ["kg", "kw", "wy", "tx"] {
                s.spawn(move || {
                    let songs = match catalog::find(source, "周杰伦", 1) {
                        Ok(page) => page.items,
                        Err(e) => return println!("{source}: {e}"),
                    };
                    let start = Instant::now();
                    for bare in [false, true] {
                        let wanted = songs.iter().take(12).map(|song| {
                            let mut v = song.info().unwrap();
                            if bare {
                                v["meta"]["picUrl"] = "".into();
                                v["meta"]["albumMid"] = "".into();
                            }
                            of(&v)
                        }).collect::<Vec<_>>();
                        let asked = wanted.iter().filter(|w| is_wanted(w)).count();
                        let there = wanted.iter().filter(|w| crate::media::small_picture(w, 40).is_some()).count();
                        println!("{source} bare {bare}: {there} of {} arrive, {asked} asked for, {:?} | {}", wanted.len(), start.elapsed(), wanted.first().cloned().unwrap_or_default());
                    }
                });
            }
        });
    }
}
