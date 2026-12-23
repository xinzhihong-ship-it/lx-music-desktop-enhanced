//! Recognition services. Each takes 16 kHz mono PCM and returns its best matches first.
use super::{signature, Acrcloud, Match};
use crate::{catalog::md5_hex, net, process, Result};
use serde_json::{json, Value};
use std::time::{SystemTime, UNIX_EPOCH};

const LIMIT: usize = 2 * 1024 * 1024;

fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}
fn post(url: &str, headers: &str, body: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice(&net::catalog_fetch(url, "POST", headers, body, LIMIT)?)?)
}

fn shazam_tag(pcm: &[i16]) -> Result<Option<Match>> {
    let signature = signature::generate(pcm);
    let now = millis();
    let url = format!(
        "https://amp.shazam.com/discovery/v5/zh/CN/android/-/tag/{}/{}?sync=true&webv3=true&sampling=true&connected=&shazamapiversion=v3&sharehub=true&video=v3",
        process::uuid()?.to_uppercase(),
        process::uuid()?
    );
    let stamp = now as u32;
    let body = json!({
        "geolocation": {"altitude": 300, "latitude": 31.2, "longitude": 121.5},
        "signature": {"samplems": signature.millis(), "timestamp": stamp, "uri": signature.uri()},
        "timestamp": stamp, "timezone": "Asia/Shanghai",
    });
    let reply = post(
        &url,
        "Content-Type: application/json\r\nContent-Language: zh_CN\r\nUser-Agent: Dalvik/2.1.0 (Linux; U; Android 10; K)\r\n",
        body.to_string().as_bytes(),
    )?;
    let track = &reply["track"];
    let key = text(&track["key"]);
    if key.is_empty() || reply["matches"].as_array().is_none_or(Vec::is_empty) {
        return Ok(None);
    }
    let album = track["sections"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["type"] == "SONG")
        .flat_map(|s| s["metadata"].as_array().into_iter().flatten())
        .find(|m| m["title"] == "Album")
        .map(|m| text(&m["text"]))
        .unwrap_or_default();
    Ok(Some(Match {
        title: text(&track["title"]),
        artist: text(&track["subtitle"]),
        album,
        cover: text(track["images"].get("coverarthq").unwrap_or(&track["images"]["coverart"])),
        url: text(&track["url"]),
        ..Match::new("shazam", &key, now)
    }))
}

/// A track counts only when two different excerpts agree on it.
pub fn shazam(pcm: &[i16]) -> Result<Vec<Match>> {
    let (rate, excerpt) = (16000, 6 * 16000);
    let parts: Vec<&[i16]> = if pcm.len() < 10 * rate {
        vec![pcm]
    } else {
        vec![pcm, &pcm[..excerpt], &pcm[pcm.len() - excerpt..]]
    };
    let mut seen: Vec<Match> = Vec::new();
    for part in parts {
        if let Some(found) = shazam_tag(part)? {
            if seen.iter().any(|m| m.track == found.track) {
                return Ok(vec![found]);
            }
            seen.push(found);
        }
    }
    Ok(Vec::new())
}

fn halve(pcm: &[i16]) -> Vec<i16> {
    pcm.chunks_exact(2)
        .map(|p| ((f64::from(p[0]) + f64::from(p[1])) / 2. + 0.5).floor() as i16)
        .collect()
}

pub fn kugou(pcm: &[i16]) -> Result<Vec<Match>> {
    const KEY: &str = "OIlwieks28dk2k092lksi2UIkp";
    let body: Vec<u8> = halve(pcm).iter().flat_map(|v| v.to_le_bytes()).collect();
    let now = millis();
    // The Android client reads the MD5 device mark as one large decimal number.
    let mid = u128::from_str_radix(&md5_hex(b"-"), 16)?.to_string();
    let seconds = (now / 1000).to_string();
    let mut params = [
        ("dfid", "-".to_string()),
        ("mid", mid.clone()),
        ("uuid", md5_hex(format!("-{mid}").as_bytes())),
        ("appid", "1005".into()),
        ("clientver", "20489".into()),
        ("clienttime", seconds.clone()),
        ("fpid", now.to_string()),
        ("area_code", "1".into()),
        ("include_unpublish", "1".into()),
        ("useid", "0".into()),
        ("multi_result", "1".into()),
    ];
    params.sort();
    let mut signed = KEY.as_bytes().to_vec();
    for (k, v) in &params {
        signed.extend(format!("{k}={v}").bytes());
    }
    signed.extend(&body);
    signed.extend(KEY.bytes());
    let query: String = params.iter().map(|(k, v)| format!("{k}={v}&")).collect();
    let url = format!(
        "https://gateway.kugou.com/fingerprint.service/v1/music_trackid_mulit?{query}signature={}",
        md5_hex(&signed)
    );
    let headers = format!(
        "Content-Type: application/octet-stream\r\nUser-Agent: KuGou/11490 (Android)\r\ndfid: -\r\nmid: {mid}\r\nclienttime: {seconds}\r\nkg-rc: 1\r\nkg-thash: 5d816a0\r\nkg-rec: 1\r\nkg-rf: B9EDA08A64250DEFFBCADDEE00F8F25F\r\n"
    );
    Ok(parse_kugou(&post(&url, &headers, &body)?, now))
}
fn parse_kugou(reply: &Value, now: u64) -> Vec<Match> {
    let data = &reply["data"];
    let list = [data, &data["list"], &data["songs"]]
        .into_iter()
        .find_map(Value::as_array);
    let first = |item: &Value, keys: &[&str]| {
        keys.iter().map(|k| text(&item[*k])).find(|s| !s.is_empty()).unwrap_or_default()
    };
    list.into_iter()
        .flatten()
        .filter_map(|item| {
            let mut title = first(item, &["songname", "song_name"]);
            if title.is_empty() {
                return None;
            }
            let suffix = first(item, &["songNameSuffix", "song_name_suffix"]);
            if !suffix.is_empty() {
                title += &format!(" ({suffix})");
            }
            let mut artist = first(item, &["singername", "singer_name"]);
            if artist.is_empty() {
                let names: Vec<_> = item["authors"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| first(a, &["name", "author_name"]))
                    .filter(|s| !s.is_empty())
                    .collect();
                artist = names.join("、");
            }
            let album = item["album"].get(0).unwrap_or(&item["album"]);
            let mut album = if album.is_string() { text(album) } else { first(album, &["albumname", "album_name", "name"]) };
            if album.is_empty() {
                album = first(item, &["album_name"]);
            }
            let id = first(item, &["mixsongid", "songid", "song_id", "hash_128", "hash128"]);
            Some(Match {
                artist,
                album,
                cover: first(item, &["union_cover"]).replace("{size}", "400"),
                ..Match::new("kg", if id.is_empty() { &title } else { &id }, now)
            }
            .titled(title))
        })
        .take(5)
        .collect()
}

/// NetEase publishes its fingerprint only as WebAssembly, so this engine needs Node.js,
/// the same runtime that custom music sources use.
fn netease_print(samples: &[f32]) -> Result<String> {
    use std::{io::Write, process::{Command, Stdio}};
    const RUN: &str = "const c=[];process.stdin.on('data',d=>c.push(d)).on('end',()=>{const b=Buffer.concat(c),n=b.readUInt32LE(0),j=JSON.parse(b.subarray(4,4+n));const w={},e={};new Function('exports','require',j.wasm)(w,()=>w);new Function('exports','require','WASM_BINARY',j.code)(e,()=>w,w.WASM_BINARY);const p=b.subarray(4+n);const f=new Float32Array(p.buffer.slice(p.byteOffset,p.byteOffset+p.length));e.GenerateFP(f).then(r=>{process.stdout.write(r,()=>process.exit(0))},()=>process.exit(1))})";
    let head = json!({
        "code": include_str!("../../assets/afp/afp.js"),
        "wasm": include_str!("../../assets/afp/afp.wasm.js"),
    })
    .to_string();
    let mut cmd = Command::new("node");
    cmd.args(["-e", RUN]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    process::hide_window(&mut cmd);
    let mut child = cmd.spawn().map_err(|_| "网易云识曲需要安装 Node.js")?;
    let mut data = (head.len() as u32).to_le_bytes().to_vec();
    data.extend(head.bytes());
    data.extend(samples.iter().flat_map(|v| v.to_le_bytes()));
    child.stdin.take().ok_or("无法启动指纹计算")?.write_all(&data)?;
    let output = child.wait_with_output()?;
    let print = String::from_utf8(output.stdout)?;
    if !output.status.success() || print.is_empty() {
        return Err("网易云指纹计算失败".into());
    }
    Ok(print)
}
pub fn netease(pcm: &[i16]) -> Result<Vec<Match>> {
    let samples: Vec<f32> = pcm
        .chunks_exact(2)
        .take(15 * 8000)
        .map(|p| (f32::from(p[0]) + f32::from(p[1])) / 2. / 32768.)
        .collect();
    let url = format!(
        "https://interface.music.163.com/api/music/audio/match?sessionId=0123456789abcdef&algorithmCode=shazam_v2&duration={:.3}&rawdata={}&times=1&decrypt=1",
        samples.len() as f64 / 8000.,
        net::encode(&netease_print(&samples)?)
    );
    let raw = net::catalog_fetch(
        &url,
        "GET",
        "User-Agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36\r\nReferer: https://music.163.com/\r\n",
        &[],
        LIMIT,
    )?;
    Ok(parse_netease(&serde_json::from_slice(&raw)?, millis()))
}
fn parse_netease(reply: &Value, now: u64) -> Vec<Match> {
    let data = &reply["data"];
    [&data["result"], &data["data"]["result"]]
        .into_iter()
        .find_map(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let song = &item["song"];
            let id = text(&song["id"]);
            let title = text(&song["name"]);
            if id.is_empty() || title.is_empty() {
                return None;
            }
            let artists = song.get("artists").unwrap_or(&song["ar"]);
            let album = song.get("album").unwrap_or(&song["al"]);
            let names: Vec<_> = artists.as_array()?.iter().map(|a| text(&a["name"])).filter(|n| !n.is_empty()).collect();
            Some(Match {
                artist: names.join("、"),
                album: text(&album["name"]),
                cover: net::secure(&text(&album["picUrl"])),
                ..Match::new("wy", &id, now)
            }
            .titled(title))
        })
        .take(5)
        .collect()
}

fn hmac_sha1(key: &[u8], data: &[u8]) -> [u8; 20] {
    use crate::catalog::sha1_bytes;
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..20].copy_from_slice(&sha1_bytes(key));
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let inner = [&block.map(|b| b ^ 0x36)[..], data].concat();
    sha1_bytes(&[&block.map(|b| b ^ 0x5c)[..], &sha1_bytes(&inner)[..]].concat())
}

pub fn acrcloud(pcm: &[i16], config: &Acrcloud) -> Result<Vec<Match>> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let now = millis();
    let stamp = (now / 1000).to_string();
    let sign = ["POST", "/v1/identify", &config.key, "audio", "1", &stamp].join("\n");
    let signature = STANDARD.encode(hmac_sha1(config.secret.as_bytes(), sign.as_bytes()));
    let mut wav = Vec::with_capacity(44 + pcm.len() * 2);
    let size = pcm.len() as u32 * 2;
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(16000u32.to_le_bytes());
    wav.extend(32000u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend(size.to_le_bytes());
    wav.extend(pcm.iter().flat_map(|v| v.to_le_bytes()));
    let boundary = format!("----acrcloud-{}", process::uuid()?);
    let mut body = Vec::new();
    for (name, value) in [
        ("access_key", config.key.as_str()),
        ("data_type", "audio"),
        ("signature_version", "1"),
        ("signature", &signature),
        ("timestamp", &stamp),
        ("sample_bytes", &wav.len().to_string()),
    ] {
        body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
    }
    body.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"sample\"; filename=\"sample.wav\"\r\nContent-Type: audio/wav\r\n\r\n").bytes());
    body.extend(wav);
    body.extend(format!("\r\n--{boundary}--\r\n").bytes());
    let reply = post(
        &format!("https://{}/v1/identify", config.host),
        &format!("Content-Type: multipart/form-data; boundary={boundary}\r\n"),
        &body,
    )?;
    match reply["status"]["code"].as_i64() {
        Some(0) => Ok(parse_acrcloud(&reply["metadata"], now)),
        Some(1001) => Ok(Vec::new()),
        code => Err(format!("ACRCloud 识别失败（{}）{}", code.unwrap_or(-1), text(&reply["status"]["msg"])).into()),
    }
}
fn parse_acrcloud(metadata: &Value, now: u64) -> Vec<Match> {
    // Exact recordings first, then covers and live versions.
    ["music", "humming"]
        .iter()
        .flat_map(|kind| metadata[*kind].as_array().into_iter().flatten())
        .filter_map(|item| {
            let title = text(&item["title"]);
            let names: Vec<_> = item["artists"].as_array().into_iter().flatten().map(|a| text(&a["name"])).filter(|n| !n.is_empty()).collect();
            let id = text(&item["acrid"]);
            (!title.is_empty()).then(|| {
                Match {
                    artist: names.join("、"),
                    album: text(&item["album"]["name"]),
                    ..Match::new("acrcloud", if id.is_empty() { &title } else { &id }, now)
                }
                .titled(title)
            })
        })
        .take(5)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_2202() {
        assert_eq!(process::hex(&hmac_sha1(b"Jefe", b"what do ya want for nothing?")), "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79");
        assert_eq!(process::hex(&hmac_sha1(&[0xaa; 80], b"Test Using Larger Than Block-Size Key - Hash Key First")), "aa4ae5e15272d00e95705637ce8a3b55ed402112");
    }

    #[test]
    fn service_replies_are_normalized() {
        let kg = parse_kugou(&json!({"status":1,"data":[
            {"songname":"夜曲","song_name_suffix":"Live","authors":[{"author_name":"甲"},{"name":"乙"}],"mixsongid":42,
             "union_cover":"https://c/{size}/a.jpg","album":[{"albumname":"专辑"}]}, {"songid":1}]}), 7);
        assert_eq!(kg.len(), 1);
        assert_eq!((kg[0].title.as_str(), kg[0].artist.as_str(), kg[0].album.as_str()), ("夜曲 (Live)", "甲、乙", "专辑"));
        assert_eq!((kg[0].cover.as_str(), kg[0].track.as_str()), ("https://c/400/a.jpg", "kg:42"));
        assert!(parse_kugou(&json!({"status":0,"data":""}), 7).is_empty());
        let wy = parse_netease(&json!({"data":{"result":[{"song":{"id":9,"name":"晴天","ar":[{"name":"丙"}],"al":{"name":"叶","picUrl":"http://p/x"}}}]}}), 7);
        assert_eq!((wy[0].track.as_str(), wy[0].cover.as_str()), ("wy:9", "https://p/x"));
        let acr = parse_acrcloud(&json!({"music":[{"title":"A","acrid":"1","artists":[{"name":"B"}]}],"humming":[{"title":"C"}]}), 7);
        assert_eq!(acr.iter().map(|m| m.track.as_str()).collect::<Vec<_>>(), ["acrcloud:1", "acrcloud:C"]);
    }

    #[test]
    #[ignore = "contacts Shazam, Kugou and NetEase; LX_RECOGNIZE_FILE is a song"]
    fn recognizes_a_file() {
        let file = std::fs::File::open(std::env::var("LX_RECOGNIZE_FILE").unwrap()).unwrap();
        let source = rodio::Decoder::try_from(file).unwrap();
        use rodio::Source;
        let (rate, channels) = (source.sample_rate() as f64, source.channels() as usize);
        let raw: Vec<f32> = source.skip((rate as usize) * channels * 40).take((rate as usize) * channels * 12).collect();
        let step = rate / 16000.;
        let pcm: Vec<i16> = (0..(raw.len() as f64 / channels as f64 / step) as usize)
            .map(|i| {
                let (a, b) = ((i as f64 * step) as usize, ((i + 1) as f64 * step) as usize);
                let part = &raw[a * channels..b * channels];
                (part.iter().sum::<f32>() / part.len() as f32 * 32767.) as i16
            })
            .collect();
        for (name, result) in [("shazam", shazam(&pcm)), ("kg", kugou(&pcm)), ("wy", netease(&pcm))] {
            println!("{name}: {:?}", result.map(|l| l.into_iter().map(|m| format!("{} - {}", m.title, m.artist)).collect::<Vec<_>>()).map_err(|e| e.to_string()));
        }
    }
}
