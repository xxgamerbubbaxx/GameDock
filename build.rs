//! Gives the program a name and a picture of its own in Windows, such as in Task Manager and on
//! alerts. Written by hand, because it is small and needs no extra tools.

use std::{env, fs, path::Path};

const VERSION: u16 = 16;
const ICON: u16 = 3;
const ICON_GROUP: u16 = 14;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let dev = env::var_os("CARGO_FEATURE_DEV").is_some();
    let ico = fs::read(if dev { "assets/dev.ico" } else { "assets/app.ico" }).expect("the app's picture");
    let mut out = entry(0, 0, &[]);
    let word = |at: usize| u16::from_le_bytes([ico[at], ico[at + 1]]);
    let long = |at: usize| u32::from_le_bytes(ico[at..at + 4].try_into().unwrap()) as usize;
    let count = word(4);
    let mut group = ico[..6].to_vec();
    for n in 0..count as usize {
        let e = 6 + n * 16;
        let (size, from) = (long(e + 8), long(e + 12));
        out.extend(entry(ICON, n as u16 + 1, &ico[from..from + size]));
        // The same line, but with the picture's number where the file has its place.
        group.extend(&ico[e..e + 12]);
        group.extend((n as u16 + 1).to_le_bytes());
    }
    out.extend(entry(ICON_GROUP, 1, &group));
    out.extend(entry(VERSION, 1, &version(if dev { "OneLobby Dev" } else { "OneLobby" })));
    let file = Path::new(&env::var_os("OUT_DIR").unwrap()).join("onelobby.res");
    fs::write(&file, out).unwrap();
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

fn pad(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0);
    }
}

/// One resource in a .res file.
fn entry(kind: u16, name: u16, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend((data.len() as u32).to_le_bytes());
    v.extend(32u32.to_le_bytes());
    for id in [kind, name] {
        v.extend(0xffffu16.to_le_bytes());
        v.extend(id.to_le_bytes());
    }
    v.extend(0u32.to_le_bytes());
    // The empty first entry only marks the format.
    v.extend(if kind == 0 { 0u16 } else { 0x1030 }.to_le_bytes());
    v.extend(if kind == 0 { 0u16 } else { 0x0409 }.to_le_bytes());
    v.extend([0; 8]);
    v.extend(data);
    pad(&mut v);
    v
}

/// A named block of the version information, with its value and what is inside it.
fn block(name: &str, value: &[u8], text: bool, inside: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    v.extend((if text { value.len() / 2 } else { value.len() } as u16).to_le_bytes());
    v.extend(u16::from(text).to_le_bytes());
    v.extend(wide(name));
    pad(&mut v);
    v.extend(value);
    for i in inside {
        pad(&mut v);
        v.extend(i);
    }
    let len = (v.len() as u16).to_le_bytes();
    v[..2].copy_from_slice(&len);
    v
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn version(name: &str) -> Vec<u8> {
    let text = env::var("CARGO_PKG_VERSION").unwrap();
    let mut n = text.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let (a, b, c) = (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0));
    let (high, low) = (a << 16 | b, c << 16);
    let fixed: Vec<u8> = [0xfeef_04bd, 0x0001_0000, high, low, high, low, 0x3f, 0, 0x0004_0004, 1, 0, 0, 0u32].iter().flat_map(|w| w.to_le_bytes()).collect();
    let line = |k: &str, v: &str| block(k, &wide(v), true, &[]);
    let lines = [line("CompanyName", "OneLobby"), line("FileDescription", name), line("FileVersion", &text), line("ProductName", name), line("ProductVersion", &text)];
    let table = block("StringFileInfo", &[], true, &[block("040904b0", &[], true, &lines)]);
    let words = block("VarFileInfo", &[], true, &[block("Translation", &[0x09, 0x04, 0xb0, 0x04], false, &[])]);
    block("VS_VERSION_INFO", &fixed, false, &[table, words])
}
