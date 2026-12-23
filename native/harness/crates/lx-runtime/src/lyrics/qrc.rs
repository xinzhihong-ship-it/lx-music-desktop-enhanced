//! The word lyrics QQ Music sends: hex, then triple DES, then zlib. Its DES differs from the
//! standard one in two S-box entries, in the second half of every round key and in byte order.
use crate::Result;
use std::io::Read;

const KEYS: [&[u8; 8]; 3] = [b"!@#)(*$%", b"123ZXC!@", b"!@#)(NHL"];
/// One hex digit for each output.
const BOXES: [&[u8; 64]; 8] = [
    b"e4d12fb83a6c59070f74e2d1a6cb953841e8d62bfc973a50fc8249175b3ea06d",
    b"f18e6b34972dc05a3d47f28fc01a69b50e7ba4d158c6932fd8a13f42b67c05e9",
    b"a09e63f51dc7b428d709346a285ecbf1d6498f30b12c5ae71ad069874fe3b52c",
    b"7de3069a1285bc4fd8b56f03472c1ae9a690cb7df13e52843f06aad8945bc72e",
    b"2c417ab6853fd0e9eb2c47d150fa3986421bad78f9c5630eb8c71e2d6f09a453",
    b"c1af92680d34e75baf427c9561de0b389ef528c3704a1db6432c95fabe17608d",
    b"4b2ef08d3c975a61d0b7491ae35c2f8614bdc37eaf6805926bd814a7950fe23c",
    b"d2846fb1a93e50c71fd8a374c56b0e927b419ce206adf35821e74a8dfc90356b",
];
const SPREAD: [u8; 32] =
    [15, 6, 19, 20, 28, 11, 27, 16, 0, 14, 22, 25, 4, 17, 30, 9, 1, 7, 23, 13, 31, 26, 2, 8, 18, 12, 29, 5, 21, 10, 3, 24];
const FIRST: [u8; 56] = [
    56, 48, 40, 32, 24, 16, 8, 0, 57, 49, 41, 33, 25, 17, 9, 1, 58, 50, 42, 34, 26, 18, 10, 2, 59, 51, 43, 35, 62, 54, 46, 38, 30, 22, 14, 6,
    61, 53, 45, 37, 29, 21, 13, 5, 60, 52, 44, 36, 28, 20, 12, 4, 27, 19, 11, 3,
];
const SECOND: [u8; 48] = [
    13, 16, 10, 23, 0, 4, 2, 27, 14, 5, 20, 9, 22, 18, 11, 3, 25, 7, 15, 6, 26, 19, 12, 1, 40, 51, 30, 36, 46, 54, 29, 39, 50, 44, 32, 47, 43,
    48, 38, 55, 33, 52, 45, 41, 49, 35, 28, 31,
];
type Rounds = [u64; 16];

/// Position of output bit `i` in the input of the first permutation. Bit 0 is the highest.
fn initial(i: usize) -> usize {
    let row = i / 8;
    (if row < 4 { 57 + 2 * row } else { 56 + 2 * (row - 4) }) - 8 * (i % 8)
}
fn word(block: &[u8]) -> u64 {
    let half = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    u64::from(half(block)) << 32 | u64::from(half(&block[4..]))
}
fn rounds(key: &[u8; 8]) -> Rounds {
    let key = word(key);
    let half = |from: usize| FIRST[from..from + 28].iter().fold(0u32, |v, b| v << 1 | (key >> (63 - b) & 1) as u32);
    let (mut c, mut d) = (half(0), half(28));
    std::array::from_fn(|i| {
        for _ in 0..if [0, 1, 8, 15].contains(&i) { 1 } else { 2 } {
            c = (c << 1 | c >> 27) & 0xfffffff;
            d = (d << 1 | d >> 27) & 0xfffffff;
        }
        SECOND.iter().enumerate().fold(0u64, |v, (n, b)| {
            // The second half reads one position late; past the end there is a zero.
            let bit = if n < 24 { c >> (27 - b) & 1 } else { 27u8.checked_sub(b - 27).map_or(0, |s| d >> s & 1) };
            v << 1 | u64::from(bit)
        })
    })
}
fn mix(half: u32, key: u64) -> u32 {
    let mut out = 0u32;
    for (i, table) in BOXES.iter().enumerate() {
        let six = (half.rotate_left(4 * i as u32 + 5) as u64 ^ key >> (42 - 6 * i)) as usize & 63;
        let digit = table[six & 32 | (six & 1) << 4 | six >> 1 & 15];
        out = out << 4 | u32::from(if digit > b'9' { digit - b'a' + 10 } else { digit - b'0' });
    }
    SPREAD.iter().fold(0, |v, b| v << 1 | out >> (31 - b) & 1)
}
fn pass(block: u64, keys: impl Iterator<Item = u64>) -> u64 {
    let mixed = (0..64).fold(0u64, |v, i| v << 1 | block >> (63 - initial(i)) & 1);
    let (mut left, mut right) = ((mixed >> 32) as u32, mixed as u32);
    for key in keys {
        (left, right) = (right, left ^ mix(right, key));
    }
    let last = u64::from(right) << 32 | u64::from(left);
    (0..64).fold(0u64, |v, i| v | (last >> (63 - i) & 1) << (63 - initial(i)))
}

/// Text of a field of the answer; empty when there is none.
pub(super) fn open(field: &str) -> Result<String> {
    if field.is_empty() {
        return Ok(String::new());
    }
    let digit = |b: u8| (b as char).to_digit(16).ok_or("歌词格式无法读取");
    let mut data = field.as_bytes().chunks_exact(2).map(|p| Ok((digit(p[0])? << 4 | digit(p[1])?) as u8)).collect::<Result<Vec<u8>>>()?;
    let [a, b, c] = KEYS.map(rounds);
    for block in data.chunks_exact_mut(8) {
        let v = pass(word(block), c.iter().rev().copied());
        let v = pass(v, b.iter().copied());
        let v = pass(v, a.iter().rev().copied());
        block[..4].copy_from_slice(&((v >> 32) as u32).to_le_bytes());
        block[4..].copy_from_slice(&(v as u32).to_le_bytes());
    }
    let mut out = String::new();
    flate2::read::ZlibDecoder::new(&data[..]).take(4 * 1024 * 1024).read_to_string(&mut out)?;
    Ok(out)
}
