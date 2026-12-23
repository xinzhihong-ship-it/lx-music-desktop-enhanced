//! Text forms, compression and encryption for scripts, with the results of Node's `Buffer` and `crypto`.
use crate::Result;
use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
use base64::{alphabet, engine::{general_purpose::{GeneralPurpose, GeneralPurposeConfig, STANDARD, URL_SAFE_NO_PAD}, DecodePaddingMode}, Engine};
use std::io::Read;

const LIMIT: u64 = 32 * 1024 * 1024;

pub(super) fn to_text(name: &str, data: &[u8]) -> Result<String> {
    Ok(match name {
        "utf8" => String::from_utf8_lossy(data).into_owned(),
        "hex" => crate::process::hex(data),
        "base64" => STANDARD.encode(data),
        "base64url" => URL_SAFE_NO_PAD.encode(data),
        "latin1" => data.iter().map(|b| *b as char).collect(),
        "utf16le" => String::from_utf16_lossy(&data.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect::<Vec<_>>()),
        _ => {
            let label = name.strip_prefix("label ").ok_or("unknown encoding")?;
            encoding_rs::Encoding::for_label(label.as_bytes()).ok_or("unknown encoding")?.decode(data).0.into_owned()
        }
    })
}
pub(super) fn from_text(name: &str, text: &str) -> Result<Vec<u8>> {
    Ok(match name {
        "utf8" => text.as_bytes().to_vec(),
        // Stops at the first pair that is not a number.
        "hex" => text.as_bytes().chunks_exact(2).map_while(|p| Some(((p[0] as char).to_digit(16)? << 4 | (p[1] as char).to_digit(16)?) as u8)).collect(),
        // Both alphabets, with or without padding.
        "base64" | "base64url" => {
            let mut plain = text.bytes().take_while(|b| *b != b'=').filter_map(|b| match b {
                b'-' => Some(b'+'),
                b'_' => Some(b'/'),
                b if b.is_ascii_alphanumeric() || b == b'+' || b == b'/' => Some(b),
                _ => None,
            }).collect::<Vec<_>>();
            if plain.len() % 4 == 1 {
                plain.pop();
            }
            let config = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true);
            GeneralPurpose::new(&alphabet::STANDARD, config).decode(plain)?
        }
        "latin1" => text.encode_utf16().map(|u| u as u8).collect(),
        "utf16le" => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
        _ => return Err("unknown encoding".into()),
    })
}
/// zlib, gzip or bare deflate.
pub(super) fn inflate(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let read = match data {
        [0x1f, 0x8b, ..] => flate2::read::MultiGzDecoder::new(data).take(LIMIT + 1).read_to_end(&mut out),
        [a, b, ..] if a & 15 == 8 && (u16::from(*a) << 8 | u16::from(*b)) % 31 == 0 => flate2::read::ZlibDecoder::new(data).take(LIMIT + 1).read_to_end(&mut out),
        _ => flate2::read::DeflateDecoder::new(data).take(LIMIT + 1).read_to_end(&mut out),
    };
    read.map_err(|_| "incorrect data")?;
    if out.len() as u64 > LIMIT {
        return Err("the data is too large".into());
    }
    Ok(out)
}
pub(super) fn deflate(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::ZlibEncoder::new(data, flate2::Compression::default()).read_to_end(&mut out)?;
    Ok(out)
}
/// `aes-<bits>-<ecb|cbc|ctr>` with the padding of OpenSSL.
pub(super) fn aes_encrypt(data: &[u8], mode: &str, key: &[u8], iv: &[u8]) -> Result<Vec<u8>> {
    let mut parts = mode.split('-');
    let (Some("aes"), Some(bits), Some(kind), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(format!("Unknown cipher: {mode}").into());
    };
    if bits.parse::<usize>().ok() != Some(key.len() * 8) {
        return Err("Invalid key length".into());
    }
    let cipher: Box<dyn Fn(&mut [u8])> = match key.len() {
        16 => { let c = aes::Aes128::new_from_slice(key)?; Box::new(move |b| c.encrypt_block(GenericArray::from_mut_slice(b))) }
        24 => { let c = aes::Aes192::new_from_slice(key)?; Box::new(move |b| c.encrypt_block(GenericArray::from_mut_slice(b))) }
        32 => { let c = aes::Aes256::new_from_slice(key)?; Box::new(move |b| c.encrypt_block(GenericArray::from_mut_slice(b))) }
        _ => return Err("Invalid key length".into()),
    };
    let mut chain = [0u8; 16];
    if kind != "ecb" {
        chain = iv.try_into().map_err(|_| "Invalid initialization vector")?;
    }
    let mut out = data.to_vec();
    if kind == "ctr" {
        for part in out.chunks_mut(16) {
            let mut stream = chain;
            cipher(&mut stream);
            part.iter_mut().zip(stream).for_each(|(b, s)| *b ^= s);
            chain = u128::from_be_bytes(chain).wrapping_add(1).to_be_bytes();
        }
        return Ok(out);
    }
    if kind != "ecb" && kind != "cbc" {
        return Err(format!("Unknown cipher: {mode}").into());
    }
    let pad = 16 - data.len() % 16;
    out.resize(data.len() + pad, pad as u8);
    for block in out.chunks_exact_mut(16) {
        if kind == "cbc" {
            block.iter_mut().zip(chain).for_each(|(b, c)| *b ^= c);
        }
        cipher(block);
        chain.copy_from_slice(block);
    }
    Ok(out)
}
/// RSA without padding; shorter data gets zeros in front, as in the original.
pub(super) fn rsa_encrypt(data: &[u8], key: &str) -> Result<Vec<u8>> {
    use rsa::{pkcs1::DecodeRsaPublicKey, pkcs8::DecodePublicKey, traits::PublicKeyParts};
    let body = key.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("-----")).collect::<String>();
    // Some scripts keep the whole key on one line.
    let body = body.rsplit_once("KEY-----").map_or(body.as_str(), |(_, rest)| rest);
    let der = from_text("base64", if body.is_empty() { key.split("-----").nth(2).unwrap_or_default() } else { body })?;
    let key = rsa::RsaPublicKey::from_public_key_der(&der).or_else(|_| rsa::RsaPublicKey::from_pkcs1_der(&der)).map_err(|_| "the key cannot be read")?;
    let number = rsa::BigUint::from_bytes_be(data);
    if data.len() > key.size() || number >= *key.n() {
        return Err("data too large for key size".into());
    }
    let out = number.modpow(key.e(), key.n()).to_bytes_be();
    Ok([vec![0; key.size() - out.len()], out].concat())
}

#[test]
fn like_node() {
    // Values from Node 26: createCipheriv(…), Buffer.from(…).
    let hex = |b: Vec<u8>| crate::process::hex(&b);
    let (key, iv) = (b"0123456789abcdef", b"fedcba9876543210");
    assert_eq!(hex(aes_encrypt("你好".as_bytes(), "aes-128-cbc", key, iv).unwrap()), CHECKS[0]);
    assert_eq!(hex(aes_encrypt(b"0123456789abcdef", "aes-128-ecb", key, b"").unwrap()), CHECKS[1]);
    assert_eq!(hex(aes_encrypt(b"a longer text than one block", "aes-256-ctr", &[*key, *iv].concat(), iv).unwrap()), CHECKS[2]);
    assert!(aes_encrypt(b"", "aes-256-cbc", key, iv).is_err());
    let pem = "-----BEGIN PUBLIC KEY-----\nMIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDgtQn2JZ34ZC28NWYpAUd98iZ37BUrX/aKzmFbt7clFSs6sXqHauqKWqdtLkF2KexO40H1YTX8z2lSgBBOAxLsvaklV8k4cBFK9snQXE9/DDaFt6Rr7iVZMldczhC0JNgTz+SHXT6CBHuX3e9SdB1Ua44oncaTWz7OBGLbCiK45wIDAQAB\n-----END PUBLIC KEY-----";
    assert_eq!(hex(rsa_encrypt(b"abcdefghijklmnop", pem).unwrap()), CHECKS[3]);
    assert_eq!(hex(rsa_encrypt(b"abcdefghijklmnop", &pem.replace('\n', "")).unwrap()), CHECKS[3]);
    assert_eq!(from_text("base64", "5L2g_-8").unwrap(), [0xe4, 0xbd, 0xa0, 0xff, 0xef]);
    assert_eq!(from_text("hex", "0aFFzz11").unwrap(), [10, 255]);
    assert_eq!(to_text("label gbk", &[0xc4, 0xe3]).unwrap(), "你");
    assert_eq!(inflate(&deflate(b"abc").unwrap()).unwrap(), b"abc");
}
#[cfg(test)]
const CHECKS: [&str; 4] = [
    "84fa90568e695ceb77afd8d5bb60b0e5",
    "72727e881edcfd0100a718687909b565377222e061a924c591cd9c27ea163ed4",
    "d8de544364076675b0172dc541da18161fac685425cd2e4c4754b931",
    "9df4b31c1c8a9336bae7b12d17bef2aaebff40f867b875935d4a5c4324593c87e63ee2489e2f463432ce71e5667a73ca3e26bad55eff852c86182cf4047933b257c6785254936cf2b7518a7067cf4d55aa1e48cd119db0c9dbd2d3adec41c94a711eae94578cea17a3d32e0005b4372b5d09d5700f23c5727a6a6fe89a03c869",
];
