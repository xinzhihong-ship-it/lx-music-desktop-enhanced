//! Codes to scan: drawn as rows of modules, and found in pictures.
use crate::Result;

/// Every row as text of `1` for dark and `0` for light, rows apart by a space.
pub fn rows(text: &str) -> Result<String> {
    let code = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Low).map_err(|_| "二维码内容过长")?;
    let row = |y| (0..code.size()).map(|x| if code.get_module(x, y) { '1' } else { '0' }).collect::<String>();
    Ok((0..code.size()).map(row).collect::<Vec<_>>().join(" "))
}
/// What the first readable code in a picture says.
pub fn read(picture: &[u8]) -> Result<Option<String>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(picture)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(12_000), Some(12_000));
    reader.limits(limits);
    let picture = reader.decode()?;
    // Photos are far larger than a code needs. A small code in a large picture is looked for once more as it is.
    for most in [1000, 2400] {
        let grey = if picture.width().max(picture.height()) > most { picture.thumbnail(most, most).to_luma8() } else { picture.to_luma8() };
        let small = grey.width().max(grey.height()) < most;
        let mut found = rqrr::PreparedImage::prepare_from_greyscale(grey.width() as usize, grey.height() as usize, |x, y| grey.get_pixel(x as u32, y as u32).0[0]);
        if let Some(text) = found.detect_grids().into_iter().find_map(|g| g.decode().ok()) {
            return Ok(Some(text.1));
        }
        if small {
            break;
        }
    }
    Ok(None)
}

#[test]
fn codes_are_read_again() {
    let text = format!("lxmusic://sync/join?n=%E4%B9%A6&i={}", "ab01".repeat(16));
    let rows: Vec<_> = rows(&text).unwrap().split(' ').map(str::to_owned).collect();
    assert!(rows.len() > 30 && rows.iter().all(|r| r.len() == rows.len()));
    for scale in [4u32, 12] {
        let side = (rows.len() as u32 + 8) * scale;
        let dark = |x: u32, y: u32| (x / scale).checked_sub(4).zip((y / scale).checked_sub(4)).and_then(|(x, y)| rows.get(y as usize)?.as_bytes().get(x as usize).copied()) == Some(b'1');
        let picture = image::GrayImage::from_fn(side + 60, side + 20, |x, y| image::Luma([if dark(x, y) { 25 } else { 230 }]));
        let mut png = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut png, image::ImageFormat::Png).unwrap();
        assert_eq!(read(png.get_ref()).unwrap().as_deref(), Some(&*text));
    }
    let mut png = std::io::Cursor::new(Vec::new());
    image::GrayImage::new(50, 50).write_to(&mut png, image::ImageFormat::Png).unwrap();
    assert_eq!(read(png.get_ref()).unwrap(), None);
    assert!(read(b"no picture").is_err());
}
