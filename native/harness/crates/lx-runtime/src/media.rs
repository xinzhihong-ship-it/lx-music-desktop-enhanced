pub use crate::synced::{Line, Word};
use crate::{bridge::Bridge, catalog, covers, library::Song, net, store::{self, Store}, synced, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use lofty::{config::ParseOptions, prelude::*, probe::Probe};
use rodio::{Decoder, Source};
use std::{
    fs::File,
    io::{BufWriter, Read},
    path::{Path, PathBuf},
};

pub fn tags(path: PathBuf) -> Song {
    let mut song = Song::from_file(path.clone());
    if let Ok(file) =
        Probe::open(path).and_then(|p| p.options(ParseOptions::new().read_cover_art(false)).read())
    {
        let secs = file.properties().duration().as_secs();
        song.length = format!("{:02}:{:02}", secs / 60, secs % 60);
        if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
            if let Some(name) = tag.title().filter(|s| !s.is_empty()) {
                song.name = name.into_owned()
            }
            song.artist = tag.artist().unwrap_or_default().into_owned();
            song.album = tag.album().unwrap_or_default().into_owned();
        }
    }
    song
}
#[derive(Default)]
pub struct Media {
    pub lines: Vec<(u64, String)>,
    pub extra: Vec<Line>,
    pub has_translation: bool,
    pub has_roman: bool,
    pub has_words: bool,
    pub cover: Option<std::sync::Arc<image::RgbaImage>>,
    pub note: String,
}
impl Media {
    pub fn render_lrc(&self, offset: i64, translation: bool, roman: bool) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        for (i, (ms, text)) in self.lines.iter().enumerate() {
            let t = ms.saturating_add_signed(offset.saturating_neg());
            let mut emit = |line: &str| {
                if !line.is_empty() {
                    let _ = writeln!(
                        out,
                        "[{:02}:{:02}.{:03}]{}",
                        t / 60000,
                        t / 1000 % 60,
                        t % 1000,
                        line
                    );
                }
            };
            emit(text);
            if let Some(extra) = self.extra.get(i) {
                if translation {
                    emit(&extra.translation)
                }
                if roman {
                    emit(&extra.roman)
                }
            }
        }
        out
    }
}
pub(crate) fn stamp(s: &str) -> Option<u64> {
    let (m, s) = s.split_once(':')?;
    let (s, decimal) = s.split_once(['.', ':']).unwrap_or((s, ""));
    let m = m.parse::<u32>().ok()?;
    let s = s.parse::<u32>().ok()?;
    if s >= 60 || !decimal.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let ms = decimal
        .bytes()
        .chain([b'0'; 3])
        .take(3)
        .fold(0u64, |a, b| a * 10 + u64::from(b - b'0'));
    Some(m as u64 * 60000 + s as u64 * 1000 + ms)
}
pub fn parse_lrc(raw: &str) -> Vec<(u64, String)> {
    let (mut out, offset) = raw_lines(raw);
    for (time, _) in &mut out {
        *time = time.saturating_add_signed(-offset)
    }
    out
}
pub(crate) fn raw_lines(raw: &str) -> (Vec<(u64, String)>, i64) {
    let mut out = vec![];
    let mut offset = 0i32;
    let mut text_bytes = 0usize;
    for row in raw.trim_start_matches('\u{feff}').lines() {
        let mut text = row.trim();
        let mut times = vec![];
        while let Some((tag, tail)) = text.strip_prefix('[').and_then(|s| s.split_once(']')) {
            if let Some(n) = tag.strip_prefix("offset:") {
                offset = n.trim().parse().unwrap_or(0);
            } else if let Some(time) = stamp(tag) {
                times.push(time)
            } else {
                break;
            }
            text = tail.trim_start();
        }
        if !text.is_empty() {
            for t in times {
                if out.len() >= 20000
                    || text.len() > 4096
                    || text_bytes + text.len() > 4 * 1024 * 1024
                {
                    break;
                }
                text_bytes += text.len();
                out.push((t, text.to_owned()));
            }
        }
    }
    out.sort_by_key(|line| line.0);
    (out, i64::from(offset))
}
fn decode(s: &str) -> Option<String> {
    String::from_utf8(STANDARD.decode(s).ok()?).ok()
}
pub fn unpack(s: &str) -> Option<String> {
    let raw = s.strip_prefix("[awlrc:")?.strip_suffix(']')?;
    decode(raw.split(',').find_map(|part| part.strip_prefix("lrc:"))?)
}
pub(crate) fn bytes(p: &Path, limit: u64) -> Option<Vec<u8>> {
    let f = File::open(p).ok()?;
    if f.metadata().ok()?.len() > limit {
        return None;
    }
    let mut data = vec![];
    f.take(limit).read_to_end(&mut data).ok()?;
    Some(data)
}
fn cover(bytes: &[u8]) -> Option<std::sync::Arc<image::RgbaImage>> {
    if bytes.len() > 12 * 1024 * 1024 {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let data = reader.decode().ok()?;
    let edge = data.width().min(data.height());
    if edge == 0 {
        return None;
    }
    // Keep enough detail for the 342-DIP sleeve at 200%, without upscaling
    // small artwork or retaining a full-resolution photograph.
    let square = data.crop_imm(
        (data.width() - edge) / 2,
        (data.height() - edge) / 2,
        edge,
        edge,
    );
    let out = if edge > 768 {
        square.resize_exact(768, 768, image::imageops::FilterType::Lanczos3)
    } else {
        square
    };
    Some(std::sync::Arc::new(out.into_rgba8()))
}
/// Takes apart lyrics that carry the other kinds in a line of their own, usually the last one.
pub(crate) fn unpack_tracks(s: &str) -> [String; 4] {
    let packed = |line: &str| Some(line.trim().strip_prefix("[awlrc:")?.strip_suffix(']')?.to_owned());
    let Some(body) = s.lines().find_map(packed) else {
        return [s.to_owned(), String::new(), String::new(), String::new()];
    };
    let mut tracks = ["lrc:", "tlrc:", "rlrc:", "awlrc:"].map(|key| {
        body.split(',')
            .find_map(|v| v.strip_prefix(key))
            .and_then(decode)
            .unwrap_or_default()
    });
    if tracks[0].is_empty() {
        tracks[0] = s.lines().filter(|line| packed(line).is_none()).collect::<Vec<_>>().join("\n");
    }
    tracks
}
/// Text in UTF-8, or in GBK as many Chinese players write it.
pub(crate) fn text(raw: Vec<u8>) -> String {
    match String::from_utf8(raw) {
        Ok(text) => text.trim_start_matches('\u{feff}').to_owned(),
        Err(e) => encoding_rs::GB18030.decode(e.as_bytes()).0.into_owned(),
    }
}
/// Every kind of lyrics of an online song. Blocks.
pub(crate) fn tracks_of(song: &Song, other: bool) -> [String; 4] {
    if let Some(mut tracks) = crate::lyrics::find::chosen(song) {
        let early = crate::lyrics::find::choice(song).map_or(0, |c| c.offset);
        for track in tracks.iter_mut().filter(|t| early != 0 && !t.is_empty()) {
            // Counts together with a shift the lyrics already have.
            let sum = i64::from(early) + raw_lines(track).1;
            *track = format!("[offset:{sum}]\n{}", track.lines().filter(|l| !l.trim_start().starts_with("[offset:")).collect::<Vec<_>>().join("\n"));
        }
        return tracks;
    }
    if let Some(Ok(tracks)) = crate::bus::lyrics(song) {
        return tracks;
    }
    let known = song.lyric_tracks().map(|v| v.and_then(|raw| decode(&raw)).unwrap_or_default());
    let empty = |t: &[String; 4]| t[0].trim().is_empty() && t[3].trim().is_empty();
    if !empty(&known) {
        return if known[0].contains("[awlrc:") { unpack_tracks(&known[0]) } else { known };
    }
    if let Some(kept) = store::path().and_then(|p| Store::open(&p)).ok().and_then(|db| db.lyrics(&song.key())).filter(|t| !empty(t)) {
        return kept;
    }
    let own = song.info().and_then(|v| crate::lyrics::of(&v, &mut String::new())).unwrap_or_default();
    if !empty(&own) {
        keep(song, &own);
        return own;
    }
    others(song, other).iter().find_map(|v| crate::lyrics::of(v, &mut String::new()).ok()).unwrap_or_default()
}
/// The cover of an online song as it comes, JPEG or PNG. Blocks.
pub(crate) fn picture_of(song: &Song, other: bool) -> Option<Vec<u8>> {
    let fetch = |v: &serde_json::Value| {
        let mut url = cover_address(v)?;
        if url.contains(".music.126.net") && !url.contains('?') {
            url.push_str("?param=500y500");
        }
        let data = net::bytes(&url, 12 * 1024 * 1024).ok()?;
        (data.starts_with(b"\xFF\xD8\xFF") || data.starts_with(b"\x89PNG")).then_some(data)
    };
    fetch(&song.info().ok()?).or_else(|| others(song, other).iter().find_map(fetch))
}
/// The same song on the other platforms.
fn others(song: &Song, wanted: bool) -> Vec<serde_json::Value> {
    if !wanted {
        return Vec::new();
    }
    let own = song.info().ok().and_then(|v| Some(v["source"].as_str()?.to_owned())).unwrap_or_default();
    let platforms = crate::transfer::platforms().into_iter().filter(|p| *p != own && p != "bili").collect::<Vec<_>>();
    catalog::same_songs(song, &platforms).iter().filter_map(|s| s.info().ok()).collect()
}
fn remote_cover(url: &str, thumb: bool) -> Option<std::sync::Arc<image::RgbaImage>> {
    remote_cover_by(url, thumb, net::bytes)
}
fn remote_cover_by(url: &str, thumb: bool, load: fn(&str, usize) -> crate::Result<Vec<u8>>) -> Option<std::sync::Arc<image::RgbaImage>> {
    if crate::song_index::owns(url) {
        return cover(&crate::song_index::fetch(url, 12 * 1024 * 1024).ok()?);
    }
    let mut url = net::secure(url);
    let host = net::address(&url).ok()?.0.to_ascii_lowercase();
    if host.ends_with(".music.126.net") {
        if !url.contains('?') {
            url.push_str(if thumb {
                "?param=240y240"
            } else {
                "?param=768y768"
            })
        }
    } else if net::near(&host) {
        // Songs of plugins may have pictures anywhere, but nothing is asked in the network of the user.
        return None;
    } else if thumb {
        // Ask for a small version where the server can make one.
        if host.ends_with(".hdslb.com") && !url.contains('@') {
            url.push_str("@240w_240h_1c.jpg");
        }
        url = url.replace("R500x500M000", "R150x150M000").replace("~c5_500x500", "~c5_240x240").replace("{size}", "150");
        if host.ends_with(".kuwo.cn") {
            url = url.replace("/albumcover/500/", "/albumcover/150/");
        }
    }
    cover(&load(&url, if thumb { 1024 * 1024 } else { 12 * 1024 * 1024 }).ok()?)
}
fn beside(path: &Path) -> [PathBuf; 5] {
    [
        path.with_extension("jpg"),
        path.with_extension("png"),
        path.with_file_name("cover.jpg"),
        path.with_file_name("cover.png"),
        path.with_file_name("folder.jpg"),
    ]
}
/// The picture of a song on this computer as it is stored.
pub(crate) fn local_picture(path: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok().and_then(|f| f.tags().iter().find_map(|t| Some(t.pictures().first()?.data().to_vec())));
    tagged.or_else(|| beside(path).iter().find_map(|p| bytes(p, 12 * 1024 * 1024)))
}
/// A picture for behind the window, no larger than a usual screen.
pub fn window_picture(raw: &[u8]) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(raw)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12_000);
    limits.max_image_height = Some(12_000);
    limits.max_alloc = Some(400 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let large = image.width() > 1920 || image.height() > 1200;
    Some(if large { image.resize(1920, 1200, image::imageops::FilterType::Triangle) } else { image }.into_rgba8())
}
/// Blurs a picture for behind the words, 1 to 100, once and for all: whoever shows it only makes it larger. It comes back
/// as small as the blur allows, which also keeps this quick.
pub fn soften(image: &image::RgbaImage, blur: u32) -> image::RgbaImage {
    use image::imageops::{blur as soft, resize, FilterType};
    // As if on a picture 1920 wide.
    let reach = blur.clamp(1, 100) as f32 * 0.6;
    let width = ((1920. * 3. / reach).round() as u32).clamp(1, image.width());
    let height = (image.height() as u64 * width as u64 / image.width().max(1) as u64).max(1) as u32;
    soft(&resize(image, width, height, FilterType::Triangle), (reach * width as f32 / 1920.).max(0.3))
}
/// The same for the points of a picture as the window draws it, with its new size. The order of the colours does not matter here.
pub fn soften_points(width: u32, height: u32, points: &[u8], blur: u32) -> Option<(u32, u32, Vec<u8>)> {
    let soft = soften(&image::RgbaImage::from_raw(width, height, points.to_vec())?, blur);
    Some((soft.width(), soft.height(), soft.into_raw()))
}
#[test]
fn a_blurred_picture_is_small_and_keeps_its_middle() {
    let half = image::RgbaImage::from_fn(1600, 900, |x, _| image::Rgba(if x < 800 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }));
    let far = soften(&half, 100);
    assert_eq!(far.dimensions(), (96, 54));
    let at = |i: &image::RgbaImage, part: f32| i.get_pixel((i.width() as f32 * part) as u32, i.height() / 2)[0];
    assert!(at(&far, 0.02) < 10 && at(&far, 0.98) > 245 && (90..165).contains(&at(&far, 0.5)), "{} {} {}", at(&far, 0.02), at(&far, 0.98), at(&far, 0.5));
    let near = soften(&half, 5);
    assert!(near.width() >= 1200 && at(&near, 0.48) < 5 && at(&near, 0.52) > 250);
    assert_eq!(soften(&image::RgbaImage::new(1, 1), 100).dimensions(), (1, 1));
}
/// The ending for a GIF or WebP with several frames.
pub fn frames(raw: &[u8]) -> Option<&'static str> {
    use image::{codecs::{gif::GifDecoder, webp::WebPDecoder}, AnimationDecoder};
    let raw = std::io::Cursor::new(raw);
    match image::guess_format(raw.get_ref()).ok()? {
        image::ImageFormat::Gif => (GifDecoder::new(raw).ok()?.into_frames().take(2).filter(|f| f.is_ok()).count() > 1).then_some("gif"),
        image::ImageFormat::WebP => WebPDecoder::new(raw).ok()?.has_animation().then_some("webp"),
        _ => None,
    }
}
/// The frames of such a file, one after the other, with how long each stays.
pub fn play_frames(path: &Path) -> Option<impl Iterator<Item = (std::time::Duration, image::RgbaImage)>> {
    use image::{codecs::{gif::GifDecoder, webp::WebPDecoder}, AnimationDecoder};
    let file = std::io::BufReader::new(File::open(path).ok()?);
    let all = if path.extension()?.eq_ignore_ascii_case("gif") { GifDecoder::new(file).ok()?.into_frames() } else { WebPDecoder::new(file).ok()?.into_frames() };
    Some(all.map_while(|f| f.ok()).map(|f| {
        // Browsers do not believe in very short ones either.
        let stays = std::time::Duration::from(f.delay());
        (if stays.as_millis() <= 10 { std::time::Duration::from_millis(100) } else { stays }, f.into_buffer())
    }))
}
/// The same as a small file. What is transparent becomes white.
pub fn picture_file(raw: &[u8]) -> Option<Vec<u8>> {
    let mut image = window_picture(raw)?;
    for p in image.pixels_mut() {
        let a = u32::from(p[3]);
        for c in 0..3 {
            p[c] = ((u32::from(p[c]) * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    let mut out = Vec::new();
    let coder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 84);
    image::DynamicImage::ImageRgba8(image).into_rgb8().write_with_encoder(coder).ok()?;
    Some(out)
}
/// A square JPEG that is small enough to pass on.
pub(crate) fn smaller_picture(raw: &[u8]) -> Option<Vec<u8>> {
    let image = image::DynamicImage::ImageRgba8((*cover(raw)?).clone()).into_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}
/// Address of the cover of an online song. Some platforms leave it out of their lists. Blocks.
pub(crate) fn cover_address(v: &serde_json::Value) -> Option<String> {
    if let Some(url) = crate::bus::cover(v) {
        return Some(url);
    }
    let known = covers::of(v);
    if covers::is_wanted(&known) {
        return covers::find(&[known]).pop().filter(|url| !url.is_empty());
    }
    let own = crate::song_index::owns(&known);
    (!known.is_empty()).then(|| if own { known } else { net::secure(&known.replace("{size}", "480")) })
}
fn local_cover(path: &Path) -> Option<std::sync::Arc<image::RgbaImage>> {
    beside(path)
    .iter()
    .find_map(|p| cover(&bytes(p, 12 * 1024 * 1024)?))
}
/// A small square picture for lists. `source` is an address, one of `covers`, or `file:` and the path of a song.
pub fn small_picture(source: &str, side: u32) -> Option<image::RgbaImage> {
    small_picture_by(source, side, net::bytes)
}
/// The same for an address a page has named. It may lead to no file and nowhere in the network of the user.
pub fn outside_picture(source: &str, side: u32) -> Option<image::RgbaImage> {
    if source.starts_with("file:") { None } else { small_picture_by(source, side, net::bytes_outside) }
}
/// The picture of a song on this computer for a page, as big as a list shows it. `source` is `file:` and its path.
pub fn song_picture(source: &str) -> Option<Vec<u8>> {
    source.strip_prefix("file:")?;
    jpeg(small_picture(source, 480)?)
}
pub fn jpeg(image: image::RgbaImage) -> Option<Vec<u8>> {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85).encode_image(&image::DynamicImage::from(image).into_rgb8()).ok()?;
    Some(jpeg)
}
fn small_picture_by(source: &str, side: u32, load: fn(&str, usize) -> crate::Result<Vec<u8>>) -> Option<image::RgbaImage> {
    let image = if let Some(path) = source.strip_prefix("file:") {
        let path = Path::new(path);
        local_cover(path).or_else(|| {
            lofty::read_from_path(path).ok()?.tags().iter().find_map(|t| cover(t.pictures().first()?.data()))
        })?
    } else if covers::is_wanted(source) {
        remote_cover(&covers::find(&[source.to_owned()]).pop().filter(|url| !url.is_empty())?, true)?
    } else {
        remote_cover_by(source, true, load)?
    };
    let edge = image.width().min(image.height());
    let square = image::imageops::crop_imm(&*image, (image.width() - edge) / 2, (image.height() - edge) / 2, edge, edge).to_image();
    Some(if edge > side { image::imageops::resize(&square, side, side, image::imageops::FilterType::Triangle) } else { square })
}
pub fn png_address(image: &image::RgbaImage) -> Option<String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(format!("data:image/png;base64,{}", STANDARD.encode(png.into_inner())))
}
pub fn thumbnail(song: &Song) -> Option<std::sync::Arc<image::RgbaImage>> {
    let image = if song.is_local() {
        let path = song.local_path().ok()?;
        local_cover(&path).or_else(|| {
            lofty::read_from_path(path)
                .ok()?
                .tags()
                .iter()
                .find_map(|t| cover(t.pictures().first()?.data()))
        })?
    } else {
        remote_cover(&cover_address(&song.info().ok()?)?, true)?
    };
    if image.width() <= 96 {
        Some(image)
    } else {
        Some(std::sync::Arc::new(image::imageops::resize(
            image.as_ref(),
            96,
            96,
            image::imageops::FilterType::Triangle,
        )))
    }
}
fn keep(song: &Song, tracks: &[String; 4]) {
    if !tracks[0].is_empty() || !tracks[3].is_empty() {
        let _ = store::path().and_then(|p| Store::open(&p)).and_then(|db| db.keep_lyrics(&song.key(), tracks));
    }
}
/// Lyrics and cover for a file on this computer that has none of its own: from a custom source that
/// offers them, otherwise from the same song on a platform. `early` gets the lyrics when the cover
/// takes longer. Like the original, `a-b` in the title or
/// the file name is read as title and singer both ways.
fn online(song: &Song, path: &Path, lyrics: bool, artwork: bool, early: &mut dyn FnMut(&[String; 4])) -> ([String; 4], Option<std::sync::Arc<image::RgbaImage>>) {
    let mut found = (Default::default(), None);
    let platforms = crate::transfer::platforms().into_iter().filter(|p| p != "bili").collect::<Vec<_>>();
    let file = path.file_stem().unwrap_or_default().to_string_lossy();
    let id = path.to_string_lossy();
    let info = serde_json::json!({"id": id, "name": song.name, "singer": song.artist, "source": "local", "interval": song.length,
        "meta": {"songId": id, "albumName": song.album, "filePath": id, "ext": path.extension().unwrap_or_default().to_string_lossy()}});
    if lyrics {
        if let Some(v) = crate::lx_source::for_local(&info, "lyric") {
            found.0 = ["lyric", "tlyric", "rlyric", "lxlyric"].map(|k| v[k].as_str().unwrap_or_default().to_owned());
        }
    }
    if artwork {
        found.1 = crate::lx_source::for_local(&info, "pic").and_then(|v| remote_cover(v.as_str()?, false));
    }
    if !lyrics || found.0.iter().any(|t: &String| !t.is_empty()) {
        if lyrics && artwork && found.1.is_none() {
            early(&found.0);
        }
        if !artwork || found.1.is_some() {
            return found;
        }
    }
    let mut names = vec![(song.name.clone(), song.artist.clone())];
    for text in [song.name.as_str(), &file] {
        if let Some((a, b)) = text.split_once('-').map(|(a, b)| (a.trim().to_owned(), b.trim().to_owned())) {
            let split = [(a.clone(), b.clone()), (b, a)];
            // With spaces around it the name surely has two parts.
            let at = if text.contains(" - ") && song.artist.is_empty() { 0 } else { names.len() };
            names.splice(at..at, split);
        } else if text != song.name {
            names.push((text.to_owned(), String::new()));
        }
    }
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| !n.0.is_empty() && seen.insert(n.clone()));
    for (name, artist) in names {
        let (silent, bare) = (lyrics && found.0.iter().all(String::is_empty), artwork && found.1.is_none());
        if platforms.is_empty() || !silent && !bare {
            break;
        }
        let like = Song { name, artist, album: song.album.clone(), length: song.length.clone(), source: song.source.clone() };
        let same = crate::lyrics::find::alike(&like);
        if silent {
            if let Some(tracks) = same.iter().take(3).find_map(|s| crate::lyrics::find::of_song(s).ok()) {
                if bare {
                    early(&tracks);
                }
                found.0 = tracks;
            }
        }
        if bare {
            found.1 = same.iter().take(3).filter_map(|s| s.info().ok()).find_map(|v| remote_cover(&cover_address(&v)?, false));
        }
        if !same.is_empty() {
            break;
        }
    }
    found
}
pub fn load(song: &Song) -> Result<Media> {
    load_selected(song,true,true,true)
}
pub fn load_selected(song:&Song,lyrics:bool,artwork:bool,folia:bool)->Result<Media>{
    load_in_steps(song,lyrics,artwork,folia,&mut |_|())
}
/// Hands the lyrics to `early` when the cover still has to come over the network.
pub fn load_in_steps(song:&Song,lyrics:bool,artwork:bool,folia:bool,early:&mut dyn FnMut(Media))->Result<Media>{
    let mut ready=|tracks:&[String;4]|{
        let mut info=Media::default();
        if tracks[0].contains("[awlrc:") {
            synced::build(&mut info,&unpack_tracks(&tracks[0]));
        }else{
            synced::build(&mut info,tracks);
        }
        if !info.lines.is_empty(){early(info);}
    };
    if !lyrics {
        return Ok(Media{cover:if artwork{thumbnail(song)}else{None},..Default::default()});
    }
    let mut info = Media::default();
    let mut tracks = crate::lyrics::find::chosen(song)
        .or_else(|| crate::bus::lyrics(song)?.ok())
        .unwrap_or_else(|| song.lyric_tracks().map(|v| v.and_then(|raw| decode(&raw)).unwrap_or_default()));
    let own = tracks[0].is_empty() && tracks[3].is_empty();
    if song.is_local() {
        let path = song.local_path()?;
        for (i, ext) in ["lrc", "tlrc", "rlrc", "lxlyric"].iter().enumerate() {
            if own && tracks[i].is_empty() {
                tracks[i] = bytes(&path.with_extension(ext), 1024 * 1024)
                    .map(text)
                    .unwrap_or_default()
            }
        }
        let lyrics = &mut tracks[0];
        if let Ok(file) = lofty::read_from_path(&path) {
            for tag in file.tags() {
                if lyrics.is_empty() {
                    *lyrics = tag
                        .get_string(&ItemKey::Lyrics)
                        .unwrap_or_default()
                        .to_owned()
                }
                if artwork && info.cover.is_none() {
                    info.cover = tag.pictures().first().and_then(|p| cover(p.data()))
                }
            }
        }
        if artwork && info.cover.is_none() {
            info.cover = local_cover(&path);
        }
        let kept = || Store::open(&store::path().ok()?).ok()?.lyrics(&song.key());
        if tracks[0].is_empty() && tracks[3].is_empty() {
            tracks = kept().unwrap_or_default();
        }
        let silent = tracks[0].is_empty() && tracks[3].is_empty();
        if silent || artwork && info.cover.is_none() {
            if !silent {
                ready(&tracks);
            }
            let found = online(song, &path, silent, artwork && info.cover.is_none(), &mut ready);
            if silent {
                tracks = found.0;
                keep(song, &tracks);
            }
            info.cover = info.cover.or(found.1);
        }
    } else {
        let v = song.info()?;
        let mut art = v["meta"]["picUrl"].as_str().unwrap_or_default().to_string();
        if tracks[0].is_empty() && tracks[3].is_empty() && v["source"] != "https" {
            if folia {if let Ok(reply) =
                Bridge::connect().and_then(|b| b.rpc("lyric", serde_json::json!({"musicInfo":v})))
            {
                tracks = unpack_tracks(reply["content"].as_str().unwrap_or_default());
            }
            }
            if tracks[0].is_empty() && tracks[3].is_empty() {
                let kept = store::path().and_then(|p| Store::open(&p)).ok().and_then(|db| db.lyrics(&song.key()));
                if let Some(kept) = kept {
                    tracks = kept
                } else if let Ok(raw) = crate::lyrics::of(&v, &mut art) {
                    tracks = raw;
                    keep(song, &tracks);
                } else if let Some(raw) = crate::lyrics::find::matched(song) {
                    tracks = raw;
                    keep(song, &tracks);
                }
            }
        }
        if artwork {
            ready(&tracks);
            let own = crate::bus::cover(&v).and_then(|url| remote_cover(&url, false));
            info.cover = own.or_else(|| remote_cover(&art, false)).or_else(|| remote_cover(&cover_address(&v)?, false));
        }
    }
    if tracks[0].contains("[awlrc:") {
        tracks = unpack_tracks(&tracks[0]);
    }
    synced::build(&mut info, &tracks);
    if info.lines.is_empty() {
        info.note = if song.is_local() {
            "同目录放入同名 LRC 即可显示歌词"
        } else {
            "暂无同步歌词"
        }
        .into();
    }
    Ok(info)
}
pub fn export(song: &Song, path: &Path) -> Result<()> {
    let audio = Decoder::try_from(File::open(song.local_path()?)?)?;
    let spec = hound::WavSpec {
        channels: audio.channels(),
        sample_rate: audio.sample_rate(),
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let file = File::create_new(path)?;
    let write = || -> Result<()> {
        let mut writer = hound::WavWriter::new(BufWriter::new(file), spec)?;
        for sample in audio {
            writer.write_sample((sample.clamp(-1., 1.) * 32767.).round() as i16)?;
        }
        writer.finalize()?;
        Ok(())
    };
    let result = write();
    if result.is_err() {
        let _ = std::fs::remove_file(path);
    }
    result
}
