//! Plugins from the network and from files: the index of a market, and packages. Everything is read as it
//! comes, checked, and handed on in memory: nothing is written here.
use lx_contract::{MarketArrival, MarketIndex, MarketWant, PackageFile, PluginManifest, PACKAGE_ENDING};
use lx_runtime::{
    market::{check, fetch, read_zip, sum, write_zip},
    Result,
};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Fonts are the largest of what a package may have.
const LARGEST: u64 = 64 << 20;
const UNPACKED: u64 = 160 << 20;
const FILES: usize = 4000;
const INDEX: u64 = 4 << 20;
/// How long one address may say nothing, or take with what it sends, before another one is asked as well.
const SILENT: Duration = Duration::from_millis(1500);
const SLOW: Duration = Duration::from_secs(8);
/// How long the other lines have for a later list once one has answered.
const LATER: Duration = Duration::from_millis(1500);

/// The lines work, but what is asked for is not there.
pub(super) const MISSING: &str = "线路连得上，但上面没有这个文件，可能还没有发布";

static ARRIVED: Mutex<Vec<MarketArrival>> = Mutex::new(Vec::new());
/// A package that was given up does not arrive any more.
static TURN: AtomicU64 = AtomicU64::new(0);

pub fn start(want: MarketWant) -> std::result::Result<(), String> {
    let run: Box<dyn FnOnce() + Send> = match want {
        MarketWant::Index(urls) => {
            safe(urls.iter())?;
            Box::new(move || arrive(MarketArrival::Index(newest_of(urls, || true, index, MarketIndex::after))))
        }
        MarketWant::Package { urls, sha256 } => {
            safe(urls.iter())?;
            let turn = TURN.fetch_add(1, Ordering::AcqRel) + 1;
            let wanted = move || TURN.load(Ordering::Acquire) == turn;
            Box::new(move || {
                let got = first_of(urls, wanted, move |url, go_on| package(url, &sha256, go_on)).map(|(_, files)| files);
                if wanted() {
                    arrive(MarketArrival::Package(got));
                }
            })
        }
        MarketWant::Lines(lines) => {
            safe(lines.iter().map(|l| &l.1))?;
            for (line, url) in lines {
                spawn(move || {
                    let begun = Instant::now();
                    let result = index(&url, &|| begun.elapsed() < Duration::from_secs(15)).map(|_| begun.elapsed().as_millis() as u32).map_err(|e| e.to_string());
                    arrive(MarketArrival::Line(line, result));
                })?;
            }
            return Ok(());
        }
    };
    spawn(run)
}
fn safe<'a>(mut urls: impl Iterator<Item = &'a String>) -> std::result::Result<(), String> {
    urls.try_for_each(|url| check(url)).map_err(|e| e.to_string())
}
fn spawn(run: impl FnOnce() + Send + 'static) -> std::result::Result<(), String> {
    std::thread::Builder::new().name("lx-market".into()).spawn(run).map(drop).map_err(|e| e.to_string())
}
fn arrive(news: MarketArrival) {
    ARRIVED.lock().unwrap_or_else(|e| e.into_inner()).push(news);
    lx_runtime::pulse::wake();
}
/// What the first of these addresses gives that has it. The next one is asked when the one before failed or
/// keeps silent, and also when it is slow: nobody waits for a server that cannot be reached.
pub(super) fn first_of<T: Send + 'static>(urls: Vec<String>, wanted: impl Fn() -> bool + Send + Sync + Clone + 'static, get: impl Fn(&str, &dyn Fn() -> bool) -> Result<T> + Send + Sync + 'static) -> std::result::Result<(String, T), String> {
    let (tell, news) = mpsc::channel();
    let (get, done, many) = (Arc::new(get), Arc::new(AtomicBool::new(false)), urls.len());
    let mut left = urls.into_iter();
    let (mut running, mut why, mut missing) = (0, String::from("没有下载地址"), 0);
    // Whether the newest one has begun to answer.
    let mut answers = Arc::new(AtomicBool::new(false));
    let mut begun = Instant::now();
    let mut next = true;
    let result = loop {
        if !wanted() {
            break Err("已取消".into());
        }
        if next {
            if let Some(url) = left.next() {
                (answers, begun) = (Arc::new(AtomicBool::new(false)), Instant::now());
                let (tell, get, done, seen, wanted) = (tell.clone(), get.clone(), done.clone(), answers.clone(), wanted.clone());
                spawn(move || {
                    let go_on = || { seen.store(true, Ordering::Release); wanted() && !done.load(Ordering::Acquire) };
                    let got = get(&url, &go_on).map_err(|e| e.to_string());
                    let _ = tell.send((url, got));
                })?;
                running += 1;
            } else if running == 0 {
                break Err(nobody(many, missing, why));
            }
        }
        match news.recv_timeout(Duration::from_millis(100)) {
            Ok((url, Ok(got))) => break Ok((url, got)),
            Ok((_, Err(e))) => {
                missing += usize::from(e.ends_with("HTTP 404"));
                (running, why, next) = (running - 1, e, true);
            }
            Err(_) => next = running < 3 && left.len() > 0 && begun.elapsed() > if answers.load(Ordering::Acquire) { SLOW } else { SILENT },
        }
    };
    done.store(true, Ordering::Release);
    result
}
/// Some mirrors say 404 for whatever they cannot reach, so one alone proves nothing.
fn nobody(many: usize, missing: usize, why: String) -> String {
    if missing * 2 > many { MISSING.into() } else if many > 1 { format!("{many} 条线路都没有连上：{why}") } else { why }
}
/// The latest of what these addresses give, for small files that change. Every line keeps what it once had,
/// from minutes to half a day, so all are asked at once. Of equal ones the first to answer is taken.
pub(super) fn newest_of<T: Send + 'static>(urls: Vec<String>, wanted: impl Fn() -> bool + Send + Sync + Clone + 'static, get: impl Fn(&str, &dyn Fn() -> bool) -> Result<T> + Send + Sync + 'static, after: impl Fn(&T, &T) -> bool) -> std::result::Result<(String, T), String> {
    let (tell, news) = mpsc::channel();
    let (get, done, many) = (Arc::new(get), Arc::new(AtomicBool::new(false)), urls.len());
    for url in urls {
        let (tell, get, done, wanted) = (tell.clone(), get.clone(), done.clone(), wanted.clone());
        spawn(move || {
            let got = get(&url, &|| wanted() && !done.load(Ordering::Acquire)).map_err(|e| e.to_string());
            let _ = tell.send((url, got));
        })?;
    }
    let (mut running, mut why, mut missing) = (many, String::from("没有下载地址"), 0);
    let mut best: Option<(String, T)> = None;
    let mut since = Instant::now();
    while running > 0 && wanted() && (best.is_none() || since.elapsed() < LATER) {
        match news.recv_timeout(Duration::from_millis(100)) {
            Ok((url, Ok(got))) => {
                running -= 1;
                match &best {
                    None => (best, since) = (Some((url, got)), Instant::now()),
                    Some((_, have)) if after(&got, have) => best = Some((url, got)),
                    _ => {}
                }
            }
            Ok((_, Err(e))) => {
                missing += usize::from(e.ends_with("HTTP 404"));
                (running, why) = (running - 1, e);
            }
            Err(_) => {}
        }
    }
    done.store(true, Ordering::Release);
    if !wanted() {
        return Err("已取消".into());
    }
    best.ok_or_else(|| nobody(many, missing, why))
}
/// The package on its way is not wanted any more.
pub fn give_up() {
    TURN.fetch_add(1, Ordering::AcqRel);
}
pub fn arrived() -> Vec<MarketArrival> {
    std::mem::take(&mut ARRIVED.lock().unwrap_or_else(|e| e.into_inner()))
}

fn index(url: &str, go_on: &dyn Fn() -> bool) -> Result<MarketIndex> {
    let raw = fetch(url, INDEX, go_on)?;
    let index: MarketIndex = serde_json::from_slice(raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&raw)).map_err(|_| "这个地址不是插件市场的列表")?;
    match index.format {
        1 => Ok(index),
        0 => Err("这个地址不是插件市场的列表".into()),
        _ => Err("这个市场需要更新的播放器".into()),
    }
}
fn package(url: &str, sha256: &str, go_on: &dyn Fn() -> bool) -> Result<Vec<PackageFile>> {
    let raw = fetch(url, LARGEST, go_on)?;
    if !sha256.is_empty() && !sum(&raw).eq_ignore_ascii_case(sha256) {
        return Err("下载的文件与市场登记的不一致，没有安装".into());
    }
    unpack(&raw)
}

/// The files of a package. A single `.plugin.json` is a package with one file.
pub fn unpack(raw: &[u8]) -> Result<Vec<PackageFile>> {
    if raw.len() as u64 > LARGEST {
        return Err(format!("插件包超过 {} MB", LARGEST >> 20).into());
    }
    let text = raw.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(raw);
    if text.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
        let m: PluginManifest = serde_json::from_slice(text).map_err(|e| format!("插件文件有错：{e}"))?;
        if let Some(file) = ["script_file", "font_file"].iter().find_map(|k| m.config[k].as_str()) {
            return Err(format!("这个插件还要用到 {file}，请选择打包好的 .{} 文件", PACKAGE_ENDING).into());
        }
        let name: String = m.id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        let folder = match m.group.id().as_str() {
            "theme" => "themes",
            "layout" => "layouts",
            "language" => "languages",
            "font" => "fonts",
            _ => "integrations",
        };
        return Ok(vec![PackageFile { path: format!("{folder}/{name}.plugin.json"), data: text.to_vec() }]);
    }
    if !raw.starts_with(b"PK") {
        let page = text.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<');
        return Err(if page { "这个地址是网页，不是插件包".into() } else { format!("这不是插件包，插件包是 .{} 或 .zip 文件", PACKAGE_ENDING) }.into());
    }
    let mut all: Vec<PackageFile> = read_zip(raw, UNPACKED, FILES)?.into_iter().map(|(path, data)| PackageFile { path, data }).collect();
    // One folder around everything, as archives of GitHub and of many programs have it.
    let outer = all.iter().find(|f| f.path.ends_with(".plugin.json")).filter(|f| f.path.matches('/').count() > 1).and_then(|f| Some(format!("{}/", f.path.split_once('/')?.0)));
    if let Some(outer) = outer.filter(|o| all.iter().all(|f| f.path.starts_with(o.as_str()))) {
        for f in &mut all {
            f.path.drain(..outer.len());
        }
    }
    Ok(all)
}

pub fn pack(files: &[PackageFile]) -> Result<Vec<u8>> {
    let raw = write_zip(&files.iter().map(|f| (f.path.as_str(), f.data.as_slice())).collect::<Vec<_>>())?;
    if raw.len() as u64 > LARGEST {
        return Err(format!("打包后超过 {} MB", LARGEST >> 20).into());
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(path: &str, data: &[u8]) -> PackageFile {
        PackageFile { path: path.into(), data: data.into() }
    }

    #[test]
    fn the_latest_list_wins() {
        // Each address says how long it takes, and what it has.
        let ask = |all: &[&str]| {
            let get = |url: &str, _: &dyn Fn() -> bool| -> Result<u32> {
                let (wait, has) = url.split_once(':').unwrap();
                std::thread::sleep(Duration::from_millis(wait.parse().unwrap()));
                has.parse().map_err(|_| has.to_owned().into())
            };
            newest_of(all.iter().map(|u| (*u).to_owned()).collect(), || true, get, |a, b| a > b)
        };
        let begun = Instant::now();
        assert_eq!(ask(&["0:18", "300:22", "100:21"]).unwrap().1, 22, "an old list that comes first is not the last word");
        assert_eq!(ask(&["200:22", "0:22"]).unwrap().0, "0:22", "the faster one of equals");
        assert_eq!(ask(&["0:broken", "100:7"]).unwrap().1, 7);
        assert!(begun.elapsed() < LATER, "nobody waits when all have answered");
        let begun = Instant::now();
        assert_eq!(ask(&["0:5", "6000:9"]).unwrap().1, 5);
        assert!(begun.elapsed() < Duration::from_secs(4), "a silent line holds nothing up");
        assert_eq!(ask(&["0:HTTP 404", "0:HTTP 404"]).unwrap_err(), MISSING);
        assert!(ask(&["0:no", "0:no"]).unwrap_err().contains("2 条线路"));
        assert!(ask(&[]).is_err());
    }

    #[test]
    fn what_was_packed_comes_out_again() {
        let files = vec![file("scripts/甲.js", "lx.log('你好')".repeat(300).as_bytes()), file("scripts/a.plugin.json", b"{}"), file("readme.md", b"")];
        let raw = pack(&files).unwrap();
        assert!(raw.len() < 1200, "it is packed: {}", raw.len());
        assert_eq!(unpack(&raw).unwrap(), files);
        let around: Vec<_> = files.iter().map(|f| file(&format!("repo-main/{}", f.path), &f.data)).collect();
        assert_eq!(unpack(&pack(&around).unwrap()).unwrap(), files, "a folder around everything is left out");
        for bad in ["../a.js", "/a.js", "C:/a.js", "a\\b.js"] {
            assert!(pack(&[file(bad, b"x")]).and_then(|raw| unpack(&raw)).is_err(), "{bad}");
        }
        assert!(unpack(b"<html>").unwrap_err().to_string().contains("网页"));
        assert!(unpack(b"MZ").is_err() && unpack(b"").is_err() && unpack(b"PK").is_err());
    }
}
