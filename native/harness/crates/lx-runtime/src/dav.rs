//! A single user-selected WebDAV music folder. No credentials are serialized.
use crate::{library::Song, net, Result};
use std::{collections::HashSet, io::Read};

pub struct Access {
    allowed: HashSet<String>,
    authorization: String,
}
impl Access {
    pub(crate) fn header(&self, url: &str) -> Option<&str> {
        self.allowed
            .contains(url)
            .then_some(self.authorization.as_str())
    }
}

fn filename(raw: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut input = raw.as_bytes().iter().copied();
    while let Some(c) = input.next() {
        let byte = if c == b'%' {
            let a = (input.next()? as char).to_digit(16)?;
            let b = (input.next()? as char).to_digit(16)?;
            (a * 16 + b) as u8
        } else {
            c
        };
        if byte.is_ascii_control() || matches!(byte, b'/' | b'\\') {
            return None;
        }
        bytes.push(byte);
    }
    let text = String::from_utf8(bytes).ok()?;
    let (stem, ext) = text.rsplit_once('.')?;
    if !matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "opus" | "m4a" | "aiff" | "alac"
    ) {
        return None;
    }
    Some(stem.to_owned())
}

fn entries(url: &str, xml: &str, authorization: String) -> Result<(Access, Vec<Song>)> {
    let (_, _, root, _) = net::address(url)?;
    let origin = url.strip_suffix(&root).ok_or("请输入完整文件夹地址")?;
    let mut access = Access {
        allowed: HashSet::new(),
        authorization,
    };
    let doc = roxmltree::Document::parse(xml)?;
    let mut songs = Vec::new();
    for row in doc
        .root_element()
        .children()
        .filter(|n| n.has_tag_name(("DAV:", "response")))
    {
        let Some(href) = row
            .children()
            .find(|n| n.has_tag_name(("DAV:", "href")))
            .and_then(|n| n.text())
        else {
            continue;
        };
        let path = href.strip_prefix(origin).unwrap_or(href);
        let Some(raw) = path.strip_prefix(&root) else {
            continue;
        };
        if raw.contains(['?', '#', '/']) {
            continue;
        }
        let Some(name) = filename(raw) else {
            continue;
        };
        let full = format!("{origin}{path}");
        if net::address(&full).is_err() || !access.allowed.insert(full.clone()) {
            continue;
        }
        let mut song = crate::transfer::direct(&full)?;
        song.name = name;
        song.album = "WebDAV".into();
        if let crate::library::Source::Online(ref mut v) = song.source {
            v["name"] = song.name.clone().into();
            v["meta"]["albumName"] = "WebDAV".into();
            v["meta"]["webdav"] = true.into();
        }
        songs.push(song);
    }
    songs.sort_by(|a, b| a.name.cmp(&b.name));
    if songs.is_empty() {
        return Err("该 WebDAV 目录下没有支持的音乐文件".into());
    }
    Ok((access, songs))
}
pub fn browse(url: &str, user: &str, pass: &str) -> Result<(Access, Vec<Song>)> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if url.contains(['?', '#']) || user.contains(':') || (user.is_empty() && !pass.is_empty()) {
        return Err("请检查 WebDAV 文件夹地址和用户名".into());
    }
    let url = format!("{}/", url.trim_end_matches('/'));
    net::address(&url)?;
    let auth = if user.is_empty() {
        String::new()
    } else {
        format!(
            "Authorization: Basic {}\r\n",
            STANDARD.encode(format!("{user}:{pass}"))
        )
    };
    let r = net::request(
        &url,
        "PROPFIND",
        &format!("{auth}Depth: 1\r\nContent-Type: application/xml; charset=utf-8\r\n"),
        br#"<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/></d:prop></d:propfind>"#,
    )?;
    if r.status != 207 {
        return Err(format!("WebDAV 目录返回 HTTP {}", r.status).into());
    }
    const MAX: u64 = 4 * 1024 * 1024;
    let mut xml = String::new();
    r.take(MAX + 1).read_to_string(&mut xml)?;
    if xml.len() > MAX as usize {
        return Err("目录过大，请指定子文件夹".into());
    }
    entries(&url, &xml, auth)
}

#[test]
fn only_music_files_in_selected_folder() {
    let xml = r#"<D:multistatus xmlns:D="DAV:">
    <D:response><D:href>/songs/%E6%B5%B7.flac</D:href></D:response>
    <D:response><D:href>https://music.test/songs/jazz.MP3</D:href></D:response>
    <D:response><D:href>https://other.test/songs/secret.mp3</D:href></D:response>
    <D:response><D:href>/songs/..%2Fescape.mp3</D:href></D:response>
    <D:response><D:href>/songs/cover.jpg</D:href></D:response>
    </D:multistatus>"#;
    let (session, songs) = entries("https://music.test/songs/", xml, "private".into()).unwrap();
    assert_eq!(songs.len(), 2);
    assert_eq!(songs[1].name, "海");
    assert_eq!(
        session.header("https://music.test/songs/jazz.MP3"),
        Some("private")
    );
    assert!(session
        .header("https://other.test/songs/secret.mp3")
        .is_none());
    assert!(!songs[1].info().unwrap().to_string().contains("private"));
}
#[test]
fn authenticated_folder_and_audio_buffer() -> Result<()> {
    use std::{
        io::{BufRead, Write},
        net::TcpListener,
        sync::Arc,
        time::Duration,
    };
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}/music/", listener.local_addr()?);
    let worker = std::thread::spawn(move || {
        for listing in [true, false] {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut input = std::io::BufReader::new(&stream);
            let headers = input
                .by_ref()
                .lines()
                .map_while(|l| l.ok())
                .take_while(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
                .to_lowercase();
            assert!(headers.contains("authorization: basic ytpi"));
            let (status, mime, body) = if listing {
                assert!(headers.starts_with("propfind /music/ ") && headers.contains("depth: 1"));
                let len: usize = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                input.read_exact(&mut vec![0; len]).unwrap();
                ("207 Multi-Status","application/xml",br#"<multistatus xmlns="DAV:"><response><href>/music/a.wav</href></response></multistatus>"#.to_vec())
            } else {
                assert!(headers.starts_with("get /music/a.wav "));
                ("200 OK", "audio/wav", crate::transfer::tests::wave())
            };
            write!(stream,"HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: {mime}\r\nConnection: close\r\n\r\n",body.len()).unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    let (access, songs) = browse(&url, "a", "b")?;
    let request = crate::transfer::buffer(&songs[0], Some(Arc::new(access)), true)?;
    let buffer = request.wait(Duration::from_secs(6))?;
    assert_eq!(std::fs::read(&buffer.path)?, crate::transfer::tests::wave());
    worker.join().unwrap();
    Ok(())
}
