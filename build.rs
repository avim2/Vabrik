// voice (whisper.cpp) imports vulkan-1.dll, which comes with a graphics driver. A PC without one must still be able to open
// Vabrik, so the import is resolved on first use; src\voice\stt.rs looks for the file before it gets there.
// The program's own icon and name (Explorer, the taskbar, Task Manager, Windows' firewall question) are worked out here from the
// logo's one description and handed to the linker as a compiled resource; no tool of the Windows SDK is asked for.
#[path = "src/ui/logo.rs"]
mod logo;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/ui/logo.rs");
    println!("cargo:rerun-if-env-changed=OD_SETUP");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if msvc && std::env::var("CARGO_FEATURE_VOICE").is_ok() {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:vulkan-1.dll");
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
    }
    if msvc {
        let to = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("vabrik.res");
        std::fs::write(&to, resources()).unwrap();
        println!("cargo:rustc-link-arg-bins={}", to.display());
    }
}

/// a compiled resource file: an empty entry, then each one with its kind and number
fn resources() -> Vec<u8> {
    let mut o = vec![];
    entry(&mut o, 0, 0, 0, &[]);
    let sizes = [16usize, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut group = [0u16, 1, sizes.len() as u16].map(u16::to_le_bytes).concat();
    for (i, n) in sizes.into_iter().enumerate() {
        let d = icon(n);
        group.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]); // (256 is written as 0)
        group.extend((d.len() as u32).to_le_bytes());
        group.extend((i as u16 + 1).to_le_bytes());
        entry(&mut o, 3, i as u16 + 1, 0x409, &d);
    }
    entry(&mut o, 14, 1, 0x409, &group);
    entry(&mut o, 16, 1, 0x409, &version());
    o
}
fn entry(o: &mut Vec<u8>, kind: u16, id: u16, lang: u16, d: &[u8]) {
    o.extend((d.len() as u32).to_le_bytes());
    o.extend(32u32.to_le_bytes());
    for v in [0xffff, kind, 0xffff, id, 0, 0, 0, lang, 0, 0, 0, 0] {
        o.extend(u16::to_le_bytes(v));
    }
    o.extend(d);
    o.resize(o.len().next_multiple_of(4), 0);
}
/// one size of the icon: by day, in Vabrik's own colours; five thick threads up to 40 points, the cloth above
fn icon(n: usize) -> Vec<u8> {
    let rgb = |v: u32| [v >> 16, v >> 8, v].map(|c| (c & 255) as f32 / 255.0);
    let px = logo::rgba(&logo::Loom::new(n as f32), n, rgb(0x7aa2ff), rgb(0xb58cf5), None, logo::STILL);
    let mask = n.div_ceil(32) * 4 * n;
    let mut o = vec![];
    for v in [40, n as u32, 2 * n as u32, 1 | 32 << 16, 0, (n * n * 4 + mask) as u32, 0, 0, 0, 0] {
        o.extend(v.to_le_bytes());
    }
    // the lowest row first, blue first
    for p in px.chunks_exact(n * 4).rev().flat_map(|r| r.chunks_exact(4)) {
        o.extend([p[2], p[1], p[0], p[3]]);
    }
    o.resize(o.len() + mask, 0);
    o
}
fn version() -> Vec<u8> {
    let v: Vec<u16> = std::env::var("CARGO_PKG_VERSION").unwrap().split('.').map(|x| x.parse().unwrap_or(0)).chain([0; 4]).take(4).collect();
    let setup = std::env::var("OD_SETUP").is_ok();
    let mut fixed = vec![];
    let (hi, lo) = ((v[0] as u32) << 16 | v[1] as u32, (v[2] as u32) << 16 | v[3] as u32);
    for x in [0xfeef04bd, 0x10000, hi, lo, hi, lo, 0x3f, 0, 0x40004, 1, 0, 0, 0u32] {
        fixed.extend(x.to_le_bytes());
    }
    let text = |k: &str, t: &str| {
        let t: Vec<u8> = t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        node(k, (t.len() / 2) as u16, 1, &t, &[])
    };
    let number = v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(".");
    let table = [
        text("FileDescription", if setup { "Vabrik setup" } else { "Vabrik" }),
        text("FileVersion", &number),
        text("ProductName", "Vabrik"),
        text("ProductVersion", &number),
    ];
    let strings = node("StringFileInfo", 0, 1, &[], &[node("040904b0", 0, 1, &[], &table)]);
    let var = node("VarFileInfo", 0, 1, &[], &[node("Translation", 4, 0, &[0x09, 0x04, 0xb0, 0x04], &[])]);
    node("VS_VERSION_INFO", fixed.len() as u16, 0, &fixed, &[strings, var])
}
/// a piece of the version: its length, its value's length, whether that is text, its name, the value, the pieces in it
fn node(key: &str, len: u16, text: u16, value: &[u8], inner: &[Vec<u8>]) -> Vec<u8> {
    let mut o = [0, len, text].map(u16::to_le_bytes).concat();
    o.extend(key.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    for part in std::iter::once(value).chain(inner.iter().map(|x| &x[..])).filter(|x| !x.is_empty()) {
        o.resize(o.len().next_multiple_of(4), 0);
        o.extend(part);
    }
    let n = (o.len() as u16).to_le_bytes();
    o[..2].copy_from_slice(&n);
    o
}
