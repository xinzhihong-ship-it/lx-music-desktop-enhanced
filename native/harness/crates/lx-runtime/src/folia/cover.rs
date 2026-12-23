//! Covers in the form Folia takes: an address, or the picture itself for songs on this computer.
use crate::library::Song;
use crate::media;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

/// Folia accepts 2 MiB together with the lyrics.
const MAX: usize = 1_200_000;

fn kind(raw: &[u8]) -> Option<&'static str> {
    Some(match raw {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        _ => return None,
    })
}
fn picture(raw: Vec<u8>) -> Option<Value> {
    let raw = if raw.len() <= MAX && kind(&raw).is_some() { raw } else { media::smaller_picture(&raw)? };
    let mime = kind(&raw).filter(|_| raw.len() <= MAX)?;
    Some(json!({ "cover": { "mimeType": mime, "data": STANDARD.encode(raw) } }))
}
/// `{coverUrl}` or `{cover: {mimeType, data}}`. Blocks.
pub(super) fn of(song: &Song) -> Option<Value> {
    if song.is_local() {
        return picture(media::local_picture(&song.local_path().ok()?)?);
    }
    let address = media::cover_address(&song.info().ok()?)?;
    (address.len() <= 4096).then(|| json!({ "coverUrl": address }))
}
