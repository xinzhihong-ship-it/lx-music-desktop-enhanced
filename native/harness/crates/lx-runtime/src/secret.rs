//! Credentials at rest. Windows ties them to the signed-in user (DPAPI). Elsewhere the file mode
//! is the only protection, which matches the original application.
use crate::Result;
use base64::{engine::general_purpose::STANDARD, Engine};

#[cfg(windows)]
fn convert(data: &[u8], protect: bool) -> Result<Vec<u8>> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len())?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let null = std::ptr::null();
    let flags = CRYPTPROTECT_UI_FORBIDDEN;
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, null, std::ptr::null(), null.cast(), std::ptr::null(), flags, &mut output)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), null.cast(), std::ptr::null(), flags, &mut output)
        };
        if ok == 0 {
            return Err("无法读取已保存的凭据，请重新填写".into());
        }
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(out)
    }
}

pub fn seal(text: &str) -> Result<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    #[cfg(windows)]
    return Ok(format!("dpapi:{}", STANDARD.encode(convert(text.as_bytes(), true)?)));
    #[cfg(not(windows))]
    Ok(format!("plain:{}", STANDARD.encode(text)))
}

/// Unreadable values, such as a copied profile from another account, come back empty.
pub fn open(sealed: &str) -> String {
    let raw = match sealed.split_once(':') {
        #[cfg(windows)]
        Some(("dpapi", data)) => STANDARD.decode(data).ok().and_then(|d| convert(&d, false).ok()),
        #[cfg(not(windows))]
        Some(("plain", data)) => STANDARD.decode(data).ok(),
        _ => None,
    };
    raw.and_then(|v| String::from_utf8(v).ok()).unwrap_or_default()
}

/// Replace a private file in one step so that a crash cannot truncate it.
pub fn write_private(path: &std::path::Path, data: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = path.with_extension("tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temp)?;
        std::io::Write::write_all(&mut file, data)?;
    }
    #[cfg(not(unix))]
    std::fs::write(&temp, data)?;
    std::fs::rename(temp, path)?;
    Ok(())
}

#[test]
fn sealed_values_round_trip_and_hide_the_text() {
    let sealed = seal("密钥 secret").unwrap();
    assert!(!sealed.contains("secret"));
    assert_eq!(open(&sealed), "密钥 secret");
    assert_eq!(seal("").unwrap(), "");
    for bad in ["", "secret", "dpapi:AAAA", "plain"] {
        assert_eq!(open(bad), "");
    }
}
