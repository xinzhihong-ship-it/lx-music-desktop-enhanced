//! Wire formats of the music platforms. The keys below are public protocol constants of NetEase,
//! not secrets, and none of this protects stored data (see `secret`).
use crate::{catalog::md5_hex, process, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;

fn sbox() -> &'static [u8; 256] {
    static TABLE: std::sync::OnceLock<[u8; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u8; 256];
        let (mut p, mut q) = (1u8, 1u8);
        loop {
            p = p ^ (p << 1) ^ if p & 0x80 != 0 { 0x1b } else { 0 };
            q ^= q << 1;
            q ^= q << 2;
            q ^= q << 4;
            if q & 0x80 != 0 {
                q ^= 9;
            }
            table[p as usize] = q ^ q.rotate_left(1) ^ q.rotate_left(2) ^ q.rotate_left(3) ^ q.rotate_left(4) ^ 0x63;
            if p == 1 {
                break;
            }
        }
        table[0] = 0x63;
        table
    })
}

fn encrypt(data: &[u8], key: &[u8; 16], iv: Option<[u8; 16]>) -> Vec<u8> {
    let s = sbox();
    let mut keys = [[0u8; 4]; 44];
    for (word, raw) in keys.iter_mut().zip(key.chunks_exact(4)) {
        word.copy_from_slice(raw);
    }
    let mut round = 1u8;
    for i in 4..44 {
        let mut t = keys[i - 1];
        if i % 4 == 0 {
            t = [s[t[1] as usize] ^ round, s[t[2] as usize], s[t[3] as usize], s[t[0] as usize]];
            round = (round << 1) ^ if round & 0x80 != 0 { 0x1b } else { 0 };
        }
        for n in 0..4 {
            keys[i][n] = keys[i - 4][n] ^ t[n];
        }
    }
    let pad = 16 - data.len() % 16;
    let mut out = data.to_vec();
    out.resize(data.len() + pad, pad as u8);
    let mut chain = iv;
    let twice = |b: u8| (b << 1) ^ if b & 0x80 != 0 { 0x1b } else { 0 };
    for block in out.chunks_exact_mut(16) {
        if let Some(prev) = chain {
            block.iter_mut().zip(prev).for_each(|(b, p)| *b ^= p);
        }
        let add = |block: &mut [u8], n: usize| {
            block.iter_mut().zip(keys[n * 4..n * 4 + 4].as_flattened()).for_each(|(b, k)| *b ^= k)
        };
        add(block, 0);
        for n in 1..=10 {
            let mut t = [0u8; 16];
            for (i, v) in t.iter_mut().enumerate() {
                *v = s[block[(i + 4 * (i % 4)) % 16] as usize];
            }
            if n < 10 {
                for col in t.chunks_exact_mut(4) {
                    let (first, all) = (col[0], col[0] ^ col[1] ^ col[2] ^ col[3]);
                    for i in 0..4 {
                        let next = if i == 3 { first } else { col[i + 1] };
                        col[i] ^= all ^ twice(col[i] ^ next);
                    }
                }
            }
            block.copy_from_slice(&t);
            add(block, n);
        }
        if chain.is_some() {
            chain = Some((&*block).try_into().unwrap());
        }
    }
    out
}

/// `value ^ 65537 mod n` with 1024-bit little-endian limbs.
fn rsa(value: &[u8]) -> Vec<u8> {
    type Num = [u32; 32];
    let load = |bytes: &[u8]| {
        let mut n: Num = [0; 32];
        for (i, b) in bytes.iter().rev().enumerate() {
            n[i / 4] |= (*b as u32) << (8 * (i % 4));
        }
        n
    };
    let less = |a: &Num, b: &Num| a.iter().rev().lt(b.iter().rev());
    let sub = |a: &mut Num, b: &Num| {
        let mut borrow = 0i64;
        for (x, y) in a.iter_mut().zip(b) {
            let d = *x as i64 - *y as i64 + borrow;
            *x = d as u32;
            borrow = d >> 32;
        }
    };
    let modulus = load(&modulus());
    let double_add = |acc: &mut Num, add: Option<&Num>| {
        for step in 0..2 {
            let mut carry = 0u64;
            for i in 0..32 {
                let other = if step == 0 { acc[i] } else { add.map_or(0, |a| a[i]) };
                let sum = acc[i] as u64 + other as u64 + carry;
                acc[i] = sum as u32;
                carry = sum >> 32;
            }
            if carry != 0 || !less(acc, &modulus) {
                sub(acc, &modulus);
            }
        }
    };
    let multiply = |a: &Num, b: &Num| {
        let mut acc: Num = [0; 32];
        for i in (0..1024).rev() {
            double_add(&mut acc, (b[i / 32] >> (i % 32) & 1 == 1).then_some(a));
        }
        acc
    };
    let base = load(value);
    let mut power = base;
    for _ in 0..16 {
        power = multiply(&power, &power);
    }
    multiply(&power, &base).iter().rev().flat_map(|w| w.to_be_bytes()).collect()
}

fn modulus() -> Vec<u8> {
    // DER public key; the modulus is the 128 bytes before the exponent.
    const PUBLIC: &str = "MIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDgtQn2JZ34ZC28NWYpAUd98iZ37BUrX/aKzmFbt7clFSs6sXqHauqKWqdtLkF2KexO40H1YTX8z2lSgBBOAxLsvaklV8k4cBFK9snQXE9/DDaFt6Rr7iVZMldczhC0JNgTz+SHXT6CBHuX3e9SdB1Ua44oncaTWz7OBGLbCiK45wIDAQAB";
    let der = STANDARD.decode(PUBLIC).unwrap();
    der[der.len() - 133..der.len() - 5].to_vec()
}

pub(super) fn form(fields: &[(&str, &str)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", crate::net::encode(k), crate::net::encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn weapi_with(text: &str, secret: [u8; 16]) -> String {
    let iv = Some(*b"0102030405060708");
    let first = STANDARD.encode(encrypt(text.as_bytes(), b"0CoJUm6Qyw8W8jud", iv));
    let params = STANDARD.encode(encrypt(first.as_bytes(), &secret, iv));
    let reversed = secret.iter().rev().copied().collect::<Vec<_>>();
    form(&[("params", &params), ("encSecKey", &process::hex(&rsa(&reversed)))])
}
pub(super) fn weapi(value: &Value) -> Result<String> {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let secret = process::random_bytes::<16>()?.map(|b| LETTERS[b as usize % 62]);
    Ok(weapi_with(&value.to_string(), secret))
}
pub(super) fn linuxapi(value: &Value) -> String {
    form(&[("eparams", &process::hex(&encrypt(value.to_string().as_bytes(), b"rFgB&h#%2?^eDg:Q", None)).to_uppercase())])
}
pub(super) fn eapi(path: &str, value: &Value) -> String {
    let text = value.to_string();
    let digest = md5_hex(format!("nobody{path}use{text}md5forencrypt").as_bytes());
    let data = format!("{path}-36cd479b6b5-{text}-36cd479b6b5-{digest}");
    form(&[("params", &process::hex(&encrypt(data.as_bytes(), b"e82ckenh8dichen8", None)).to_uppercase())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn matches_the_original_encryption() {
        // FIPS-197 example.
        let key: [u8; 16] = std::array::from_fn(|i| i as u8);
        let plain: [u8; 16] = std::array::from_fn(|i| (i * 17) as u8);
        assert_eq!(process::hex(&encrypt(&plain, &key, None))[..32], *"69c4e0d86a7b0430d8cdb78070b4c55a");
        // Values from the original neteaseCrypto.ts.
        let value = json!({"a":"中文 & x","b":1});
        let checks: Value = serde_json::from_str(include_str!("../../assets/netease-crypto.json")).unwrap();
        assert_eq!(linuxapi(&value), checks["linuxapi"].as_str().unwrap());
        assert_eq!(eapi("/api/login/qrcode/unikey", &value), checks["eapi"].as_str().unwrap());
        assert_eq!(weapi_with(&value.to_string(), *b"abcdefghijklmnop"), checks["weapi"].as_str().unwrap());
    }
}
