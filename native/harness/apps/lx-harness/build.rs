//! Gives the Windows program its icon and name. Written as an object file here, so that no resource
//! compiler is needed.
use std::{env, fs, path::Path};

fn main() {
    let icon = "../../assets/icons/app.ico";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed=build.rs");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let machine: u16 = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => 0x8664,
        Ok("aarch64") => 0xaa64,
        _ => return,
    };
    let ico = fs::read(icon).expect("assets/icons/app.ico");
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("resources.o");
    fs::write(&out, object(machine, &entries(&ico, &version))).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// Kind, number and data of each resource, in order.
type Entry = (u32, u32, Vec<u8>);
fn entries(ico: &[u8], version: &str) -> Vec<Entry> {
    let word = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
    let long = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = word(4) as usize;
    let mut group = ico[..6].to_vec();
    let mut all = Vec::new();
    for i in 0..count {
        let e = 6 + i * 16;
        // The group names a number where the file has an offset.
        group.extend(&ico[e..e + 12]);
        group.extend((i as u16 + 1).to_le_bytes());
        all.push((3, i as u32 + 1, ico[long(e + 12)..long(e + 12) + long(e + 8)].to_vec()));
    }
    all.push((14, 1, group));
    all.push((16, 1, about(version)));
    all
}
fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
/// Length, length of the value, whether it is a text, name, value, children.
fn node(name: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let pad = |v: &mut Vec<u8>| v.resize(v.len().next_multiple_of(4), 0);
    let mut out = vec![0; 2];
    out.extend((if text { value.len() / 2 } else { value.len() } as u16).to_le_bytes());
    out.extend(u16::from(text).to_le_bytes());
    out.extend(wide(name));
    pad(&mut out);
    out.extend(value);
    for child in children {
        pad(&mut out);
        out.extend(child);
    }
    let size = out.len() as u16;
    out[..2].copy_from_slice(&size.to_le_bytes());
    out
}
fn about(version: &str) -> Vec<u8> {
    let part: Vec<u32> = version.split(['.', '-']).filter_map(|p| p.parse().ok()).chain([0; 4]).take(4).collect();
    let (high, low) = (part[0] << 16 | part[1], part[2] << 16 | part[3]);
    let fixed: Vec<u8> = [0xfeef_04bd, 0x1_0000, high, low, high, low, 0x3f, 0, 0x4_0004, 1, 0, 0, 0].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
    let texts = [("CompanyName", "LX Music"), ("FileDescription", "LX Music"), ("FileVersion", version), ("InternalName", "lx-harness"), ("OriginalFilename", "lx-harness.exe"), ("ProductName", "LX Music"), ("ProductVersion", version)]
        .map(|(k, v)| node(k, true, &wide(v), &[]));
    // Chinese, Unicode.
    let strings = node("StringFileInfo", true, &[], &[node("080404b0", true, &[], &texts)]);
    let language = node("VarFileInfo", true, &[], &[node("Translation", false, &[4, 8, 0xb0, 4], &[])]);
    node("VS_VERSION_INFO", false, &fixed, &[strings, language])
}

/// The three levels of a resource section: kind, number, language.
fn section(all: &[Entry]) -> (Vec<u8>, Vec<u32>) {
    let mut kinds: Vec<u32> = all.iter().map(|e| e.0).collect();
    kinds.dedup();
    let head = |count: usize| { let mut v = vec![0u8; 14]; v.extend((count as u16).to_le_bytes()); v };
    let of = |kind: u32| all.iter().enumerate().filter(move |(_, e)| e.0 == kind);
    let first = 16 + kinds.len() * 8;
    let second: usize = kinds.iter().map(|k| 16 + of(*k).count() * 8).sum();
    let third = first + second;
    let leaves = third + all.len() * 24;
    let mut data = leaves + all.len() * 16;
    let mut out = head(kinds.len());
    let mut at = first;
    for k in &kinds {
        out.extend(k.to_le_bytes());
        out.extend((at as u32 | 1 << 31).to_le_bytes());
        at += 16 + of(*k).count() * 8;
    }
    for k in &kinds {
        out.extend(head(of(*k).count()));
        for (i, e) in of(*k) {
            out.extend(e.1.to_le_bytes());
            out.extend(((third + i * 24) as u32 | 1 << 31).to_le_bytes());
        }
    }
    for i in 0..all.len() {
        out.extend(head(1));
        out.extend(0x804u32.to_le_bytes());
        out.extend(((leaves + i * 16) as u32).to_le_bytes());
    }
    // Where the data lies is only known to the linker.
    let mut fixes = Vec::new();
    for e in all {
        fixes.push(out.len() as u32);
        for v in [data as u32, e.2.len() as u32, 0, 0] {
            out.extend(v.to_le_bytes());
        }
        data += e.2.len().next_multiple_of(8);
    }
    for e in all {
        out.extend(&e.2);
        out.resize(out.len().next_multiple_of(8), 0);
    }
    (out, fixes)
}
fn object(machine: u16, all: &[Entry]) -> Vec<u8> {
    let (body, fixes) = section(all);
    let (data, relocations) = (60usize, 60 + body.len());
    let symbols = relocations + fixes.len() * 10;
    let mut out = Vec::new();
    for v in [machine, 1] { out.extend(v.to_le_bytes()); }
    for v in [0u32, symbols as u32, 1] { out.extend(v.to_le_bytes()); }
    for v in [0u16, 0] { out.extend(v.to_le_bytes()); }
    out.extend(b".rsrc\0\0\0");
    for v in [0, 0, body.len() as u32, data as u32, relocations as u32, 0] { out.extend(v.to_le_bytes()); }
    for v in [fixes.len() as u16, 0] { out.extend(v.to_le_bytes()); }
    // Initialised data that may be read.
    out.extend(0x4000_0040u32.to_le_bytes());
    out.extend(body);
    for at in fixes {
        out.extend(at.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        // An address counted from the start of the program.
        out.extend(if machine == 0x8664 { 3u16 } else { 2 }.to_le_bytes());
    }
    // One symbol, the section itself.
    out.extend(b".rsrc\0\0\0");
    out.extend(0u32.to_le_bytes());
    for v in [1u16, 0] { out.extend(v.to_le_bytes()); }
    out.extend([3, 0]);
    out.extend(4u32.to_le_bytes());
    out
}
