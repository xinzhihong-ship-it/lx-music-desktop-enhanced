//! Lyrics of online songs from the platforms, with the timing of single words where there is one.
//! Everything comes back as the four tracks the player reads: text, translation, romanised text and
//! `[mm:ss.xxx]<start,length>word…`.
pub mod find;
mod qrc;
use crate::{account, catalog, net, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{fmt::Write, io::Read};

pub(crate) type Tracks = [String; 4];
const NONE: &str = "暂无同步歌词";
const LIMIT: usize = 4 * 1024 * 1024;
const KUGOU: &str = "KG-RC: 1\r\nKG-THash: expand_search_manager.cpp:852736169:451\r\nUser-Agent: KuGou2012-9020-ExpandSearchManager\r\n";
const MIGU: &str = "Referer: https://app.c.nf.migu.cn/\r\nUser-Agent: Mozilla/5.0 (Linux; Android 5.1.1; Nexus 6 Build/LYZ28E) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/59.0.3071.115 Mobile Safari/537.36\r\nchannel: 0146921\r\n";

/// How a platform writes the time of a word.
struct Mark {
    brackets: (u8, u8),
    numbers: usize,
    /// The word stands before its time.
    after: bool,
    /// Counted from the start of the song and not of the line.
    absolute: bool,
}
const QQ: Mark = Mark { brackets: (b'(', b')'), numbers: 2, after: true, absolute: true };
const NETEASE: Mark = Mark { brackets: (b'(', b')'), numbers: 3, after: false, absolute: true };
const KRC: Mark = Mark { brackets: (b'<', b'>'), numbers: 3, after: false, absolute: false };

impl Mark {
    /// Start, length and size of the mark `text` begins with.
    fn read(&self, text: &str) -> Option<(u64, u64, usize)> {
        let bytes = text.as_bytes();
        if bytes.first() != Some(&self.brackets.0) {
            return None;
        }
        let end = bytes.iter().take(40).position(|b| *b == self.brackets.1)?;
        let mut numbers = text[1..end].split(',').map(|n| n.parse::<u64>().ok().filter(|_| n.as_bytes()[0].is_ascii_digit()));
        let (start, length) = (numbers.next()??, numbers.next()??);
        let rest = numbers.collect::<Option<Vec<_>>>()?;
        (rest.len() + 2 == self.numbers).then_some((start, length, end + 1))
    }
    /// The plain text of a line and its words with their times.
    fn split<'a>(&self, line: &'a str) -> (String, Vec<(u64, u64, &'a str)>) {
        let open = self.brackets.0 as char;
        let (mut plain, mut words) = (String::new(), Vec::new());
        let (mut from, mut at, mut last) = (0, 0, None);
        while let Some(found) = line[at..].find(open).map(|n| n + at) {
            let Some((start, length, size)) = self.read(&line[found..]) else {
                at = found + 1;
                continue;
            };
            let text = &line[from..found];
            plain.push_str(text);
            if self.after {
                words.push((start, length, text));
            } else if let Some((start, length)) = last.replace((start, length)) {
                words.push((start, length, text));
            }
            at = found + size;
            from = at;
        }
        plain.push_str(&line[from..]);
        if let Some((start, length)) = last {
            words.push((start, length, &line[from..]));
        }
        (plain, words)
    }
}
fn stamp(ms: u64) -> String {
    format!("[{:02}:{:02}.{:03}]", ms / 60000, ms / 1000 % 60, ms % 1000)
}
/// `[start,length]` at the start of a line.
fn line_time(line: &str) -> Option<(u64, &str)> {
    let (time, text) = line.trim().strip_prefix('[')?.split_once(']')?;
    let (start, length) = time.split_once(',')?;
    length.parse::<u64>().ok()?;
    Some((start.parse().ok()?, text))
}
/// Adds a line to the track of words. `<` starts a time there and may not appear in the text.
fn push_words<'a>(track: &mut String, start: u64, words: impl Iterator<Item = (u64, u64, &'a str)>) {
    track.push_str(&stamp(start));
    for (from, length, text) in words {
        let _ = write!(track, "<{from},{length}>{}", text.replace('<', "‹"));
    }
    track.push('\n');
}
/// Files of other programs: `[00:01.00]<00:01.00>one <00:01.40>two <00:01.90>`, also with `[ ]`
/// between the words. Afterwards the times are written as in the files of LX Music.
pub(crate) fn enhanced(text: &str) -> Option<String> {
    let (mut out, mut found) = (String::new(), false);
    for line in text.lines() {
        let parts = line.trim().strip_prefix('[').and_then(|l| l.split_once(']')).and_then(|(t, rest)| Some((crate::media::stamp(t)?, rest)));
        // Several times before a text say that it is sung more than once.
        let parts = parts.filter(|(_, rest)| !rest.trim_start().starts_with('['));
        let Some((start, rest)) = parts else {
            let _ = writeln!(out, "{line}");
            continue;
        };
        let mut all = vec![(start, String::new())];
        let mut rest = rest;
        while let Some(open) = rest.find(['<', '[']) {
            let close = if rest[open..].starts_with('<') { '>' } else { ']' };
            let time = rest[open + 1..].split_once(close).and_then(|(t, after)| Some((crate::media::stamp(t.trim())?, after)));
            let last = &mut all.last_mut().unwrap().1;
            match time {
                Some((time, after)) => {
                    last.push_str(&rest[..open]);
                    all.push((time.max(start), String::new()));
                    rest = after;
                }
                None => {
                    last.push_str(&rest[..=open]);
                    rest = &rest[open + 1..];
                }
            }
        }
        all.last_mut().unwrap().1.push_str(rest);
        let text: String = all.iter().map(|w| w.1.as_str()).collect();
        if all.len() < 2 || text.trim().is_empty() {
            let _ = writeln!(out, "{line}");
            continue;
        }
        found = true;
        let ends: Vec<u64> = all.iter().skip(1).map(|w| w.0).chain([all.last().unwrap().0 + 600]).collect();
        let timed = all.iter().zip(ends).filter(|(w, _)| !w.1.trim().is_empty());
        push_words(&mut out, start, timed.map(|((from, text), end)| (from - start, end.saturating_sub(*from), text.as_str())));
    }
    found.then_some(out)
}
/// Lines with word times as a plain track and a track of words. Other lines keep their form.
fn timed(text: &str, mark: &Mark) -> (String, String) {
    let (mut plain, mut words) = (String::new(), String::new());
    for line in text.lines() {
        let Some((start, rest)) = line_time(line) else {
            let line = line.trim();
            if line.starts_with('[') && !line.starts_with("[language:") {
                let _ = writeln!(plain, "{line}");
                let _ = writeln!(words, "{}", line.replace('<', "‹"));
            }
            continue;
        };
        let (text, parts) = mark.split(rest);
        let _ = writeln!(plain, "{}{text}", stamp(start));
        if !parts.is_empty() {
            let base = if mark.absolute { start } else { 0 };
            push_words(&mut words, start, parts.into_iter().map(|(from, length, text)| (from.saturating_sub(base), length, text)));
        }
    }
    (plain, words)
}
/// Soda Music has lines with word times, plain ones for some songs, and translations with times.
pub(crate) fn soda(text: &str, translation: String) -> Tracks {
    let (plain, words) = timed(text, &KRC);
    [plain, translation, String::new(), if words.contains('<') { words } else { String::new() }]
}
/// Whether a track has at least one line with a time.
pub(crate) fn has_lines(track: &str) -> bool {
    !crate::media::raw_lines(track).0.is_empty()
}
fn unzip(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(data).take(LIMIT as u64).read_to_end(&mut out)?;
    Ok(out)
}
fn unescape(text: String) -> String {
    if text.contains('&') { catalog::string(&text.into()) } else { text }
}

/// Blocks. `art` receives the cover when a platform names it along the way.
pub(crate) fn of(v: &Value, art: &mut String) -> Result<Tracks> {
    let m = &v["meta"];
    let id = || catalog::number(&m["songId"]).ok_or(NONE);
    let found = match v["source"].as_str() {
        Some("bili") => crate::bili::lyrics(v),
        Some("git") => Ok(crate::song_index::lyrics(v)),
        Some("qs") => crate::soda::lyrics(v),
        Some("wy") => netease(id()?),
        Some("tx") => qq(m),
        Some("kg") => kugou(v),
        Some("kw") => kuwo(id()?).or_else(|_| kuwo_page(id()?, art)),
        Some("mg") => migu(m),
        Some(own) if crate::bus::platform(own).is_some() => crate::bus::song_lyrics(v),
        _ => Err(NONE.into()),
    }?;
    if has_lines(&found[0]) || has_lines(&found[3]) { Ok(found) } else { Err(NONE.into()) }
}

/// NetEase puts credits as JSON objects between the lines.
fn credits(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        if line.starts_with("{\"") {
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            let words = v["c"].as_array().into_iter().flatten().filter_map(|c| c["tx"].as_str()).collect::<String>();
            let _ = writeln!(out, "{}{words}", stamp(v["t"].as_u64().unwrap_or(0)));
        } else {
            let _ = writeln!(out, "{line}");
        }
    }
    out
}
fn netease_tracks(v: &Value) -> Result<Tracks> {
    let field = |key: &str| credits(v[key]["lyric"].as_str().unwrap_or_default());
    let (plain, words) = timed(&field("yrc"), &NETEASE);
    if words.contains('<') {
        let or = |new: &str, old: &str| Some(field(new)).filter(|t| has_lines(t)).unwrap_or_else(|| field(old));
        return Ok([plain, or("ytlrc", "tlyric"), or("yromalrc", "romalrc"), words]);
    }
    Ok([field("lrc"), field("tlyric"), field("romalrc"), String::new()])
}
pub(crate) fn netease(id: u64) -> Result<Tracks> {
    let word_lyrics = || -> Result<Tracks> {
        let ask = json!({"id": id, "cp": false, "tv": 0, "lv": 0, "rv": 0, "kv": 0, "yv": 0, "ytv": 0, "yrv": 0});
        let head = "Content-Type: application/x-www-form-urlencoded\r\nOrigin: https://music.163.com\r\nUser-Agent: Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/60.0.3112.90 Safari/537.36\r\n";
        let body = account::netease_form("/api/song/lyric/v1", &ask);
        let raw = net::catalog_fetch("https://interface3.music.163.com/eapi/song/lyric/v1", "POST", head, body.as_bytes(), LIMIT)?;
        let v = serde_json::from_slice::<Value>(&raw)?;
        let tracks = netease_tracks(&v)?;
        if has_lines(&tracks[0]) { Ok(tracks) } else { Err(NONE.into()) }
    };
    word_lyrics().or_else(|_| {
        netease_tracks(&catalog::json_url(&format!("https://music.163.com/api/song/lyric?id={id}&lv=1&kv=1&tv=1&rv=1"))?)
    })
}

pub(crate) fn qq_ask(module: &str, method: &str, param: Value) -> Result<Value> {
    let body = json!({"comm": {"ct": "19", "cv": "1859", "uin": "0"}, "req": {"module": module, "method": method, "param": param}});
    let head = "Referer: https://y.qq.com\r\nContent-Type: application/json\r\nUser-Agent: Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/86.0.4240.198 Safari/537.36\r\n";
    let raw = net::catalog_fetch("https://u.y.qq.com/cgi-bin/musicu.fcg", "POST", head, body.to_string().as_bytes(), LIMIT)?;
    let mut v = serde_json::from_slice::<Value>(&raw)?;
    if v["code"] != 0 || v["req"]["code"] != 0 {
        return Err(NONE.into());
    }
    Ok(v["req"]["data"].take())
}
fn qq_text(field: &str) -> Result<String> {
    let text = qrc::open(field)?;
    let body = text.split_once("LyricContent=\"").map_or(text.as_str(), |(_, rest)| rest.split_once("\"/>").map_or(rest, |(body, _)| body));
    Ok(unescape(body.replace('\r', "")))
}
/// The number of a QQ song. Older lists only have its letters.
pub(crate) fn qq_id(m: &Value) -> Result<u64> {
    if let Some(id) = catalog::number(&m["id"]).filter(|n| *n > 0) {
        return Ok(id);
    }
    let mid = m["songmid"].as_str().or(m["songId"].as_str()).ok_or("歌曲缺少编号")?;
    let v = qq_ask("music.pf_song_detail_svr", "get_song_detail_yqq", json!({"song_type": 0, "song_mid": mid}))?;
    Ok(catalog::number(&v["track_info"]["id"]).ok_or("歌曲缺少编号")?)
}
fn qq(m: &Value) -> Result<Tracks> {
    let id = qq_id(m)?;
    let ask = |words: u8| {
        let param = json!({"format": "json", "crypt": words, "ct": 19, "cv": 1873, "interval": 0, "lrc_t": 0, "qrc": words, "qrc_t": 0,
            "roma": 1, "roma_t": 0, "songID": id, "trans": 1, "trans_t": 0, "type": -1});
        qq_ask("music.musichallSong.PlayLyricInfo", "GetPlayLyricInfo", param)
    };
    let coded = || -> Result<Tracks> {
        let v = ask(1)?;
        let field = |key: &str| qq_text(v[key].as_str().unwrap_or_default());
        let (plain, words) = timed(&field("lyric")?, &QQ);
        if !has_lines(&plain) {
            return Err(NONE.into());
        }
        // The text alone is still useful when an extra cannot be read.
        Ok([plain, field("trans").unwrap_or_default(), timed(&field("roma").unwrap_or_default(), &QQ).0, words])
    };
    coded().or_else(|_| {
        let v = ask(0)?;
        let plain = |key: &str| {
            let raw = STANDARD.decode(v[key].as_str().unwrap_or_default()).unwrap_or_default();
            unescape(String::from_utf8(raw).unwrap_or_default())
        };
        Ok([plain("lyric"), plain("trans"), String::new(), String::new()])
    })
}

fn krc(content: &str) -> Result<Tracks> {
    const KEY: [u8; 16] = [0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e, 0x69];
    let raw = STANDARD.decode(content)?;
    let raw = raw.get(4..).ok_or(NONE)?.iter().zip(KEY.iter().cycle()).map(|(b, k)| b ^ k).collect::<Vec<_>>();
    Ok(krc_tracks(&unescape(String::from_utf8_lossy(&unzip(&raw)?).trim_start_matches('\u{feff}').to_owned())))
}
fn krc_tracks(text: &str) -> Tracks {
    let (plain, words) = timed(text, &KRC);
    let extra = || -> Option<Value> {
        let (_, rest) = text.split_once("[language:")?;
        serde_json::from_slice(&STANDARD.decode(rest.split_once(']')?.0.trim()).ok()?).ok()
    }();
    let mut tracks = [plain, String::new(), String::new(), words];
    for part in extra.iter().flat_map(|v| v["content"].as_array()).flatten() {
        let slot = match part["type"].as_u64() {
            Some(0) => 2,
            Some(1) => 1,
            _ => continue,
        };
        // One entry for each timed line, in the same order.
        let starts = text.lines().filter_map(line_time).map(|(start, _)| start);
        tracks[slot].clear();
        for (start, line) in starts.zip(part["lyricContent"].as_array().into_iter().flatten()) {
            let line = line.as_array().into_iter().flatten().filter_map(Value::as_str).collect::<String>();
            let _ = writeln!(tracks[slot], "{}{line}", stamp(start));
        }
    }
    tracks.map(unescape)
}
fn kugou(v: &Value) -> Result<Tracks> {
    let length = v["interval"].as_str().unwrap_or_default().split(':').fold(0u64, |sum, part| sum * 60 + part.parse::<u64>().unwrap_or(0));
    let url = format!(
        "https://lyrics.kugou.com/search?ver=1&man=yes&client=pc&keyword={}&hash={}&timelength={length}&lrctxt=1",
        net::encode(v["name"].as_str().unwrap_or_default()),
        net::encode(v["meta"]["hash"].as_str().ok_or(NONE)?)
    );
    let ask = |url: &str| -> Result<Value> { Ok(serde_json::from_slice(&net::catalog_fetch(url, "GET", KUGOU, &[], LIMIT)?)?) };
    let found = ask(&url)?;
    let best = &found["candidates"][0];
    let id = catalog::number(&best["id"]).ok_or(NONE)?;
    let format = if best["krctype"] == 1 && best["contenttype"] != 1 { "krc" } else { "lrc" };
    let key = net::encode(best["accesskey"].as_str().ok_or(NONE)?);
    let answer = ask(&format!("https://lyrics.kugou.com/download?ver=1&client=pc&id={id}&accesskey={key}&fmt={format}&charset=utf8"))?;
    let content = answer["content"].as_str().ok_or(NONE)?;
    if answer["fmt"] == "krc" {
        krc(content)
    } else {
        Ok([String::from_utf8_lossy(&STANDARD.decode(content)?).into_owned(), String::new(), String::new(), String::new()])
    }
}

fn yeelion(data: &[u8]) -> Vec<u8> {
    data.iter().zip(b"yeelion".iter().cycle()).map(|(b, k)| b ^ k).collect()
}
fn kuwo(id: u64) -> Result<Tracks> {
    let ask = STANDARD.encode(yeelion(format!("user=12345,web,web,web&requester=localhost&req=1&rid=MUSIC_{id}&lrcx=1").as_bytes()));
    let raw = net::catalog_fetch(&format!("https://newlyric.kuwo.cn/newlyric.lrc?{ask}"), "GET", "", &[], LIMIT)?;
    let head = raw.windows(4).position(|w| w == b"\r\n\r\n").filter(|_| raw.starts_with(b"tp=content")).ok_or(NONE)?;
    let packed = unzip(&raw[head + 4..])?;
    let text = yeelion(&STANDARD.decode(packed.trim_ascii())?);
    kuwo_tracks(&unescape(encoding_rs::GB18030.decode(&text).0.into_owned()))
}
/// The text without `<a,b>` and `<a,b,c>`, whose numbers may be negative, and the numbers by word.
fn kuwo_words(line: &str) -> (String, Vec<(i64, i64, &str)>) {
    let mut marks = Vec::new();
    let mut at = 0;
    while let Some(open) = line[at..].find('<').map(|n| n + at) {
        let mark = line[open + 1..].find('>').and_then(|n| {
            let numbers = line[open + 1..open + 1 + n].split(',').map(|n| n.parse::<i32>().ok().map(i64::from)).collect::<Option<Vec<_>>>()?;
            (2..=3).contains(&numbers.len()).then(|| (open, open + n + 2, numbers[0], numbers[1]))
        });
        at = mark.map_or(open + 1, |m| m.1);
        marks.extend(mark);
    }
    let ends = marks.iter().skip(1).map(|m| m.0).chain([line.len()]);
    let words = marks.iter().zip(ends).map(|(m, end)| (m.2, m.3, &line[m.1..end])).collect::<Vec<_>>();
    let mut plain = line[..marks.first().map_or(line.len(), |m| m.0)].to_owned();
    plain.extend(words.iter().map(|w| w.2));
    (plain, words)
}
/// Kuwo writes a translation as the line after the text, with the time of the next line.
fn kuwo_tracks(text: &str) -> Result<Tracks> {
    let mut lines: Vec<(u64, &str)> = Vec::new();
    let mut translated: Vec<(u64, &str)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut scale = Some((1i64, 1i64));
    let mut has_words = false;
    for row in text.lines().map(str::trim) {
        if let Some(code) = row.strip_prefix("[kuwo:").and_then(|r| r.split(']').next()) {
            let code = i64::from_str_radix(code.trim(), 8).unwrap_or(0);
            scale = Some((code / 10, code % 10)).filter(|(a, b)| *a != 0 && *b != 0);
        }
        let Some((time, line)) = row.strip_prefix('[').and_then(|r| r.split_once(']')).and_then(|(t, l)| Some((crate::media::stamp(t)?, l.trim()))) else {
            continue;
        };
        if !seen.insert(time) {
            if lines.len() < 2 {
                continue;
            }
            let last = lines.pop().unwrap().1;
            translated.push((lines[lines.len() - 1].0, last));
        }
        lines.push((time, line));
        has_words |= line.starts_with('<');
    }
    if lines.is_empty() || !has_words && translated.len() * 10 > lines.len() * 3 && lines.len() > translated.len() + 6 {
        return Err(NONE.into());
    }
    let mut tracks = Tracks::default();
    for (time, line) in lines {
        let (plain, marks) = kuwo_words(line);
        let _ = writeln!(tracks[0], "{}{plain}", stamp(time));
        let Some((a, b)) = scale.filter(|_| !marks.is_empty()) else { continue };
        let mut words: Vec<(i64, i64, &str)> = Vec::new();
        for (first, second, text) in marks {
            let start = ((first + second) / (a * 2)).abs();
            let end = ((first - second) / (b * 2)).abs() + start;
            if let Some(last) = words.last_mut().filter(|w| start < w.1) {
                last.1 = start;
                last.0 = last.0.min(start);
            }
            words.push((start, end, text));
        }
        push_words(&mut tracks[3], time, words.into_iter().map(|(start, end, text)| (start as u64, (end - start) as u64, text)));
    }
    for (time, line) in translated {
        let _ = writeln!(tracks[1], "{}{}", stamp(time), kuwo_words(line).0);
    }
    Ok(tracks)
}
/// The page for phones: no words, but also lyrics the other address does not have.
fn kuwo_page(id: u64, art: &mut String) -> Result<Tracks> {
    let result = catalog::json_url(&format!("https://m.kuwo.cn/newh5/singles/songinfoandlrc?musicId={id}"))?;
    if let Some(pic) = result["data"]["songinfo"]["pic"].as_str() {
        *art = pic.into()
    }
    let mut tracks = Tracks::default();
    for row in result["data"]["lrclist"].as_array().into_iter().flatten() {
        let Some(sec) = row["time"].as_str().and_then(|v| v.parse::<f64>().ok()).or_else(|| row["time"].as_f64()) else {
            continue;
        };
        for (i, key) in ["lineLyric", "lineLyricTranslation"].iter().enumerate() {
            if let Some(line) = row[*key].as_str() {
                let _ = writeln!(tracks[i], "{}{line}", stamp((sec.max(0.) * 1000.).round() as u64));
            }
        }
    }
    Ok(tracks)
}

/// Migu's word lyrics: hex of 64-bit numbers, enciphered as one block, UTF-16 inside.
fn mrc(text: &str) -> Option<String> {
    const DELTA: i64 = 2654435769;
    const KEY: [i64; 9] = [
        27303562373562475, 18014862372307051, 22799692160172081, 34058940340699235, 30962724186095721, 27303523720101991, 27303523720101998,
        31244139033526382, 28992395054481524,
    ];
    let text = text.trim();
    if text.len() < 32 {
        return None;
    }
    let mut data = text.as_bytes().chunks_exact(16).map(|c| u64::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok().map(|n| n as i64)).collect::<Option<Vec<_>>>()?;
    let count = data.len();
    let mut next = data[0];
    let mut sum = (6 + 52 / count as i64).wrapping_mul(DELTA);
    while sum != 0 {
        let e = sum >> 2 & 3;
        for i in (0..count).rev() {
            let before = data[if i == 0 { count - 1 } else { i - 1 }];
            let shifts = (before >> 5 ^ next << 2).wrapping_add(next >> 3 ^ before << 4);
            let keyed = (next ^ sum).wrapping_add(before ^ KEY[(3 & i as i64 ^ e) as usize]);
            data[i] = data[i].wrapping_sub(keyed ^ shifts);
            next = data[i];
        }
        sum = sum.wrapping_sub(DELTA);
    }
    let units = data.iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>();
    let units = units.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>();
    Some(String::from_utf16_lossy(&units).trim_end_matches('\0').to_owned())
}
fn migu(m: &Value) -> Result<Tracks> {
    let mut links = m.clone();
    let has = |v: &Value, key: &str| v[key].as_str().is_some_and(|s| !s.is_empty());
    if !has(m, "mrcUrl") {
        let id = m["copyrightId"].as_str().ok_or(NONE)?;
        let head = "Content-Type: application/x-www-form-urlencoded\r\n";
        let url = "https://c.musicapp.migu.cn/MIGUM2.0/v1.0/content/resourceinfo.do?resourceType=2";
        let answer = net::catalog_fetch(url, "POST", head, format!("resourceId={}", net::encode(id)).as_bytes(), LIMIT);
        if let Some(v) = answer.ok().and_then(|raw| serde_json::from_slice::<Value>(&raw).ok()) {
            links = v["resource"][0].clone();
        }
        if !has(&links, "mrcUrl") && !has(&links, "lrcUrl") {
            links = m.clone();
        }
    }
    let text = |key: &str| -> Result<String> {
        let link = links[key].as_str().filter(|s| !s.is_empty()).ok_or(NONE)?;
        let raw = net::catalog_fetch(&net::secure(link), "GET", MIGU, &[], LIMIT)?;
        Ok(String::from_utf8_lossy(&raw).trim_start_matches('\u{feff}').to_owned())
    };
    let (plain, words) = match text("mrcUrl").ok().and_then(|t| mrc(&t)).map(|t| timed(&t, &QQ)) {
        Some(both) if has_lines(&both.0) => both,
        _ => (text("lrcUrl")?, String::new()),
    };
    Ok([plain, text("trcUrl").unwrap_or_default(), String::new(), words])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_times_of_every_platform() {
        let (plain, words) = timed("[ti:a]\n[offset:0]\n[1000,500]你(1000,200)(好)(1200,300)", &QQ);
        assert_eq!(plain, "[ti:a]\n[offset:0]\n[00:01.000]你(好)\n");
        assert_eq!(words, "[ti:a]\n[offset:0]\n[00:01.000]<0,200>你<200,300>(好)\n");
        let (plain, words) = timed("[61005,500](61005,200,0)a (61205,300,0)<b", &NETEASE);
        assert_eq!((plain.as_str(), words.as_str()), ("[01:01.005]a <b\n", "[01:01.005]<0,200>a <200,300>‹b\n"));
        let language = STANDARD.encode(r#"{"content":[{"type":0,"lyricContent":[["ni ","hao"],["a"]]},{"type":1,"lyricContent":[["hello"],[""]]}]}"#);
        let [plain, translated, roman, words] = krc_tracks(&format!("[id:$1]\n[language:{language}]\n[0,900]<0,300,0>你<300,600,0>好\n[1000,9]<0,9,0>啊"));
        assert_eq!(plain, "[id:$1]\n[00:00.000]你好\n[00:01.000]啊\n");
        assert_eq!(translated, "[00:00.000]hello\n[00:01.000]\n");
        assert_eq!(roman, "[00:00.000]ni hao\n[00:01.000]a\n");
        assert!(words.ends_with("[00:00.000]<0,300>你<300,600>好\n[00:01.000]<0,9>啊\n"));
    }
    #[test]
    fn kuwo_words_and_translation() {
        let text = "[kuwo:017]\n[00:01.00]<0,0>甲<400,-400>乙\n[00:02.00]<0,0>译一\n[00:02.00]<10,10>丙 <x>\n[00:03.00]<0,0>译二\n[00:03.00]<0,0>丁\n";
        // `017` is octal for 15: divisors 1 and 5.
        let [plain, translated, _, words] = kuwo_tracks(text).unwrap();
        assert_eq!(plain, "[00:01.000]甲乙\n[00:02.000]丙 <x>\n[00:03.000]丁\n");
        assert_eq!(translated, "[00:01.000]译一\n[00:02.000]译二\n");
        assert_eq!(words, "[00:01.000]<0,0>甲<0,80>乙\n[00:02.000]<10,0>丙 ‹x>\n[00:03.000]<0,0>丁\n");
    }
    #[test]
    fn netease_credits_and_fallback() {
        let v = json!({"yrc":{"lyric":"{\"t\":0,\"c\":[{\"tx\":\"作词: \"},{\"tx\":\"某\"}]}\n[1000,500](1000,500,0)啊"},
            "lrc":{"lyric":"[00:01]啊"},"tlyric":{"lyric":"[00:01]ah"}});
        let [plain, translated, _, words] = netease_tracks(&v).unwrap();
        assert_eq!(plain, "[00:00.000]作词: 某\n[00:01.000]啊\n");
        assert_eq!(translated, "[00:01]ah\n");
        assert!(words.ends_with("[00:01.000]<0,500>啊\n"));
        assert_eq!(netease_tracks(&json!({"lrc":{"lyric":"[00:01]啊"}})).unwrap()[0], "[00:01]啊\n");
    }
    /// Live: `cargo test -p lx-runtime -- --ignored lyrics_of_all_platforms --nocapture`.
    #[test]
    #[ignore]
    fn lyrics_of_all_platforms() {
        let songs = [("wy", "海阔天空 Beyond"), ("wy", "孤勇者 陈奕迅"), ("wy", "Lemon 米津玄師"), ("tx", "晴天 周杰伦"), ("tx", "Lemon 米津玄師"), ("kg", "Lemon 米津玄師"),
            ("kw", "晴天 周杰伦"), ("kw", "Lemon 米津玄師"), ("mg", "晴天 周杰伦"), ("mg", "泡沫 邓紫棋"), ("mg", "")];
        let check = |source: &str, text: &str| -> (bool, bool, String) {
            // Migu names word lyrics in its charts and no longer in its search.
            let song = if text.is_empty() {
                let all = catalog::run(catalog::board(source, "", 27553319)).unwrap();
                let crate::online::Response::Songs(_, songs, _) = all else { panic!() };
                songs.into_iter().find(|s| s.info().unwrap()["meta"]["mrcUrl"].as_str().is_some_and(|u| !u.is_empty())).unwrap()
            } else {
                catalog::find(source, text, 1).unwrap().items.swap_remove(0)
            };
            let media = crate::media::load_selected(&song, true, false, false).unwrap();
            let at = media.lines.len() / 2;
            let shape = (media.lines.len(), media.has_words, media.has_translation, media.has_roman);
            let line = media.lines.get(at).map(|(ms, line)| (ms, line, &media.extra[at].translation, &media.extra[at].roman));
            (media.lines.len() >= 10, media.has_words, format!("{source} {} - {}: {shape:?} {line:?}", song.name, song.artist))
        };
        let results = std::thread::scope(|s| {
            let all = songs.map(|(source, text)| s.spawn(move || check(source, text)));
            all.map(|t| t.join().unwrap())
        });
        for (_, _, text) in &results {
            println!("{text}");
        }
        assert!(results.iter().all(|r| r.0));
        // One of each platform has the words.
        for source in ["wy", "tx", "kg", "kw", "mg"] {
            assert!(results.iter().any(|r| r.2.starts_with(source) && r.1), "{source}");
        }
    }
}
