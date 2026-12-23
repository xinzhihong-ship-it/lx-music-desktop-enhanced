//! LX compatibility endpoints on the existing local HTTP listener.
use super::*;
use lx_contract::KernelSnapshot;
use serde_json::{json, Value};
use std::{sync::atomic::AtomicBool, time::Duration};

pub(super) fn matches(path: &str) -> bool {
    matches!(
        path,
        "/status"
            | "/lyric"
            | "/lyric-all"
            | "/subscribe-player-status"
            | "/play"
            | "/pause"
            | "/skip-next"
            | "/skip-prev"
            | "/seek"
            | "/collect"
            | "/uncollect"
            | "/volume"
            | "/mute"
    )
}

fn values(s: &KernelSnapshot, filter: &str) -> Value {
    let p = &s.playback;
    let current = p.current_track.as_ref();
    let time = (p.position_ms as i64 + p.lyric_offset_ms as i64).max(0) as u64;
    let line = s.lyrics_lines.iter().rev().find(|l| l.time_ms <= time);
    let mut result = json!({
        "status":if p.playing{"playing"}else if p.position_sec==0{"stoped"}else{"paused"},
        "name":current.map_or("",|t|t.title.as_str()),
        "singer":current.map_or("",|t|t.artist.as_str()),
        "albumName":current.map_or("",|t|t.album.as_str()),
        "progress":p.position_ms as f64/1000.,"duration":p.duration_sec,"playbackRate":p.speed_percent as f64/100.,
        "lyricLineText":line.map_or("",|l|l.text.as_str()),
        "lyricLineAllText":line.map(|l|[Some(l.text.as_str()),l.translation.as_deref(),l.roman.as_deref()].into_iter().flatten().collect::<Vec<_>>().join("\n")).unwrap_or_default(),
        "collect":current.is_some_and(|t|t.liked),"volume":p.volume as f64/100.,"mute":p.muted,
        "picUrl":current.map(|t|t.cover.as_str()).filter(|u|u.starts_with("http")).unwrap_or_default(),"lxlyric":""
    });
    if filter.split(',').any(|k| k == "lxlyric") {
        // `[time]<start,length>word`, as the original writes it.
        let mut text = String::new();
        for l in s.lyrics_lines.iter().filter(|l| !l.words.is_empty()) {
            let t = l.time_ms;
            text += &format!("[{:02}:{:02}.{:03}]", t / 60000, t / 1000 % 60, t % 1000);
            for w in &l.words {
                text += &format!("<{},{}>{}", w.start, w.duration, l.text.get(w.from..w.to).unwrap_or_default());
            }
            text.push('\n');
        }
        result["lxlyric"] = text.trim_end().into();
    }
    for key in ["lyric", "tlyric", "rlyric"] {
        if filter.split(',').any(|k| k == key) {
            let text = s
                .lyrics_lines
                .iter()
                .filter_map(|l| {
                    let content = match key {
                        "tlyric" => l.translation.as_deref()?,
                        "rlyric" => l.roman.as_deref()?,
                        _ => l.text.as_str(),
                    };
                    let t = l.time_ms;
                    Some(format!(
                        "[{:02}:{:02}.{:03}]{}",
                        t / 60000,
                        t / 1000 % 60,
                        t % 1000,
                        content
                    ))
                })
                .collect::<Vec<_>>()
                .join("\n");
            result[key] = text.into();
        }
    }
    let fields = if filter.split(',').any(|k| result.get(k).is_some()) {
        filter
    } else {
        "status,name,singer,albumName,lyricLineText,duration,progress,playbackRate"
    };
    result
        .as_object_mut()
        .unwrap()
        .retain(|k, _| fields.split(',').any(|f| f == k));
    result
}

fn action(s: &KernelSnapshot, path: &str, q: &str) -> Result<Option<KernelCommand>, String> {
    use KernelCommand::*;
    let p = &s.playback;
    Ok(Some(match path {
        "/play" if !p.playing && !p.loading => TogglePlay,
        "/pause" if p.playing => TogglePlay,
        "/skip-next" => NextTrack,
        "/skip-prev" => PrevTrack,
        "/seek" => SeekMs {
            position_ms: extract_query_param(q, "offset")
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| *v >= 0. && *v <= p.duration_sec as f64)
                .ok_or("Invalid offset")?
                .mul_add(1000., 0.)
                .round() as u64,
        },
        "/volume" => SetVolume {
            volume: extract_query_param(q, "volume")
                .and_then(|v| v.parse::<u8>().ok())
                .filter(|n| *n <= 100)
                .ok_or("Invalid volume")?,
        },
        "/mute" => SetMuted {
            muted: extract_query_param(q, "mute")
                .and_then(|v| v.parse::<bool>().ok())
                .ok_or("Invalid mute value")?,
        },
        "/collect" | "/uncollect" => {
            let track = p.current_track.as_ref().ok_or("No current track")?;
            if track.liked == (path == "/collect") {
                return Ok(None);
            }
            ToggleLike {
                track_id: track.id.clone(),
            }
        }
        _ => return Ok(None),
    }))
}

pub(super) fn reply(stream: &mut TcpStream, cors: bool, status: &str, kind: &str, body: &[u8]) -> std::io::Result<()> {
    if !cors {
        return write_response(stream, status, kind, body);
    }
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len())?;
    stream.write_all(body)?;
    stream.flush()
}

pub(super) fn serve(
    stream: &mut TcpStream,
    kernel: Arc<Mutex<Kernel>>,
    platform: &str,
    path: &str,
    q: &str,
    stop: Option<&AtomicBool>,
) -> std::io::Result<()> {
    // Only the port of its own is open to every page.
    let cors = stop.is_some();
    const TEXT: &str = "text/plain; charset=utf-8";
    let filter = match path {
        "/lyric" => "lyric".into(),
        "/lyric-all" => "lyric,tlyric,rlyric,lxlyric".into(),
        _ => extract_query_param(q, "filter").unwrap_or_default(),
    };
    let mut previous = Value::Null;
    stream.set_write_timeout(Some(Duration::from_secs(4)))?;
    loop {
        if stop.is_some_and(|s| s.load(std::sync::atomic::Ordering::Relaxed)) {
            return Ok(());
        }
        let mut k = kernel.lock().unwrap();
        let snap = k.snapshot(platform);
        if !snap
            .plugins
            .iter()
            .any(|p| p.manifest.id == "integration.open-api" && p.enabled)
        {
            drop(k);
            return if previous.is_null() {
                reply(stream, cors, "404 Not Found", TEXT, b"OpenAPI disabled")
            } else {
                Ok(())
            };
        }
        if !matches!(
            path,
            "/status" | "/lyric" | "/lyric-all" | "/subscribe-player-status"
        ) {
            let result =
                action(&snap, path, q).and_then(|cmd| cmd.map(|c| k.execute(c)).transpose());
            drop(k);
            return match result {
                Ok(_) => reply(stream, cors, "200 OK", TEXT, b"OK"),
                Err(e) => reply(stream, cors, "400 Bad Request", TEXT, e.as_bytes()),
            };
        }
        drop(k);
        let data = values(&snap, &filter);
        match path {
            "/lyric" => {
                return reply(
                    stream,
                    cors,
                    "200 OK",
                    TEXT,
                    data["lyric"].as_str().unwrap_or_default().as_bytes(),
                )
            }
            "/subscribe-player-status" => {
                if previous.is_null() {
                    let open = if cors { "Access-Control-Allow-Origin: *\r\n" } else { "" };
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n{open}Cache-Control: no-store\r\nConnection: close\r\n\r\n")?;
                }
                for (key, v) in data.as_object().unwrap() {
                    if previous.get(key) != Some(v) {
                        write!(stream, "event: {key}\ndata: {v}\n\n")?;
                    }
                }
                stream.write_all(b": keepalive\n\n")?;
                previous = data;
                drop(snap);
                thread::sleep(Duration::from_millis(850));
            }
            _ => {
                return reply(
                    stream,
                    cors,
                    "200 OK",
                    "application/json; charset=utf-8",
                    data.to_string().as_bytes(),
                )
            }
        }
    }
}
