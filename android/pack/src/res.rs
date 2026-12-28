// The app's few resources, written as Android's compiled table (resources.arsc) without aapt: the launcher icon (an adaptive
// icon: the logo's threads on its two colours, also usable as a themed icon), the notification icon, and a theme whose window
// and system bars have the app's colours, so opening it does not flash.
use std::io::Write;

pub const FG: u32 = 0x7f01_0000;
/// res/note.png, the notification icon; src\platform.rs uses this id
#[allow(dead_code)]
pub const NOTE: u32 = 0x7f01_0001;
/// res/ground.png, what the launcher icon's V hangs on
pub const GROUND: u32 = 0x7f01_0002;
pub const ICON: u32 = 0x7f02_0000;
pub const BG_COLOR: u32 = 0x7f03_0000;
pub const THEME: u32 = 0x7f04_0000;
/// res/stays.xml: what Android may take along into a backup or to a new phone (nothing)
pub const STAYS: u32 = 0x7f05_0000;
const BG: u32 = 0xff14_1b19;
const DESK: u32 = 0xff0c_1211;

const REF: u8 = 0x01;
const STRING: u8 = 0x03;
const ARGB8: u8 = 0x1c;

fn p16(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}
fn p32(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}
/// a string pool chunk (UTF-16)
pub fn pool(strings: &[String]) -> Vec<u8> {
    let (mut offs, mut data) = (vec![], vec![]);
    for s in strings {
        p32(&mut offs, data.len() as u32);
        let u: Vec<u16> = s.encode_utf16().collect();
        p16(&mut data, u.len() as u16);
        for c in u {
            p16(&mut data, c);
        }
        p16(&mut data, 0);
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let mut o = vec![];
    p16(&mut o, 1);
    p16(&mut o, 28);
    for v in [(28 + offs.len() + data.len()) as u32, strings.len() as u32, 0, 0, (28 + offs.len()) as u32, 0] {
        p32(&mut o, v);
    }
    o.extend(offs);
    o.extend(data);
    o
}

fn value(o: &mut Vec<u8>, ty: u8, data: u32) {
    p16(o, 8);
    o.push(0);
    o.push(ty);
    p32(o, data);
}
/// what a type holds in one configuration: its values, or (for a style) its parent and items
enum Entry {
    Value(u8, u32),
    Style(u32, Vec<(u32, u8, u32)>),
}
/// `density`/`sdk`: the configuration all its values are for
fn typ(id: u8, density: u16, sdk: u16, entries: &[(u32, Entry)]) -> Vec<u8> {
    let mut o = vec![];
    // the spec: no entry varies by configuration in a way a running app must be told about
    p16(&mut o, 0x0202);
    p16(&mut o, 16);
    p32(&mut o, (16 + 4 * entries.len()) as u32);
    o.extend_from_slice(&[id, 0, 0, 0]);
    p32(&mut o, entries.len() as u32);
    for _ in entries {
        p32(&mut o, 0);
    }
    // the values
    let (mut offs, mut data) = (vec![], vec![]);
    for (key, e) in entries {
        p32(&mut offs, data.len() as u32);
        match e {
            Entry::Value(ty, v) => {
                p16(&mut data, 8);
                p16(&mut data, 0);
                p32(&mut data, *key);
                value(&mut data, *ty, *v);
            }
            Entry::Style(parent, items) => {
                p16(&mut data, 16);
                p16(&mut data, 1);
                p32(&mut data, *key);
                p32(&mut data, *parent);
                p32(&mut data, items.len() as u32);
                for (attr, ty, v) in items {
                    p32(&mut data, *attr);
                    value(&mut data, *ty, *v);
                }
            }
        }
    }
    const HEAD: usize = 20 + 64;
    p16(&mut o, 0x0201);
    p16(&mut o, HEAD as u16);
    p32(&mut o, (HEAD + offs.len() + data.len()) as u32);
    o.extend_from_slice(&[id, 0, 0, 0]);
    p32(&mut o, entries.len() as u32);
    p32(&mut o, (HEAD + offs.len()) as u32);
    let mut cfg = [0u8; 64];
    cfg[0..4].copy_from_slice(&64u32.to_le_bytes());
    cfg[14..16].copy_from_slice(&density.to_le_bytes());
    cfg[24..26].copy_from_slice(&sdk.to_le_bytes());
    o.extend_from_slice(&cfg);
    o.extend(offs);
    o.extend(data);
    o
}

/// resources.arsc, and the files it points at (the icon's XML is made by the caller's binary XML writer)
pub fn table(pkg: &str, parent_theme: u32, attr: impl Fn(&str) -> u32) -> Vec<u8> {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    let values = pool(&s(&["res/fg.png", "res/note.png", "res/icon.xml", "res/stays.xml", "res/ground.png"]));
    let types = pool(&s(&["drawable", "mipmap", "color", "style", "xml"]));
    let keys = pool(&s(&["fg", "note", "icon", "bg", "App", "stays", "ground"]));
    let mut body = vec![];
    body.extend(typ(1, 640, 0, &[(0, Entry::Value(STRING, 0)), (1, Entry::Value(STRING, 1)), (6, Entry::Value(STRING, 4))]));
    body.extend(typ(2, 0xfffe, 26, &[(2, Entry::Value(STRING, 2))]));
    body.extend(typ(3, 0, 0, &[(3, Entry::Value(ARGB8, BG))]));
    let mut items = vec![(attr("windowBackground"), REF, BG_COLOR), (attr("statusBarColor"), ARGB8, BG), (attr("navigationBarColor"), ARGB8, DESK)];
    items.sort();
    body.extend(typ(4, 0, 0, &[(4, Entry::Style(parent_theme, items))]));
    body.extend(typ(5, 0, 0, &[(5, Entry::Value(STRING, 3))]));
    let mut p = vec![];
    p16(&mut p, 0x0200);
    p16(&mut p, 288);
    p32(&mut p, (288 + types.len() + keys.len() + body.len()) as u32);
    p32(&mut p, 0x7f);
    let mut name: Vec<u16> = pkg.encode_utf16().take(127).collect();
    name.resize(128, 0);
    for c in name {
        p16(&mut p, c);
    }
    for v in [288, 5, (288 + types.len()) as u32, 6, 0] {
        p32(&mut p, v);
    }
    p.extend(types);
    p.extend(keys);
    p.extend(body);
    let mut o = vec![];
    p16(&mut o, 2);
    p16(&mut o, 12);
    p32(&mut o, (12 + values.len() + p.len()) as u32);
    p32(&mut o, 1);
    o.extend(values);
    o.extend(p);
    o
}

/// the logo (the PC app's own description of it)
#[path = "../../../src/ui/logo.rs"]
mod logo;
/// the logo: a rounded tile `side` pixels wide that blends colour `a` into `b` corner to corner, in the middle of a `size` x `size`
/// picture. The V in it is a hole and the cloth a thin place: what lies behind the picture shows through. `bold`: for a small place
pub fn logo_png(size: usize, side: f32, bold: bool, a: [u8; 3], b: [u8; 3]) -> Vec<u8> {
    let loom = logo::Loom::of(side, bold);
    png(size, side, |u, v| {
        let [tile, cloth, thread] = loom.at(u, v, logo::STILL);
        (blend(a, b, u, v), tile * (1.0 - cloth) * (1.0 - thread))
    })
}
/// the launcher icon in two layers, for whatever shape the launcher cuts: the two colours over the whole of it, and on them the threads
/// alone in `ink`, which is also what a phone colours that themes its icons. `side`: as if there were a tile
pub fn ground_png(size: usize, side: f32, a: [u8; 3], b: [u8; 3]) -> Vec<u8> {
    png(size, side, |u, v| (blend(a, b, u, v), 1.0))
}
pub fn threads_png(size: usize, side: f32, ink: [u8; 3]) -> Vec<u8> {
    let loom = logo::Loom::of(side, false);
    png(size, side, |u, v| {
        let [_, cloth, thread] = loom.at(u, v, logo::STILL);
        (ink, 1.0 - (1.0 - cloth) * (1.0 - thread))
    })
}
/// from `a` to `b`, corner to corner of the tile
fn blend(a: [u8; 3], b: [u8; 3], u: f32, v: f32) -> [u8; 3] {
    let t = ((u + v) / 2.0 + 0.5).clamp(0.0, 1.0);
    [0, 1, 2].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t).round() as u8)
}
/// a picture `size` pixels square, from the colour of each point and how solid it is; points count in tiles, from the middle
fn png(size: usize, side: f32, at: impl Fn(f32, f32) -> ([u8; 3], f32)) -> Vec<u8> {
    let mut raw = Vec::with_capacity(size * (size * 4 + 1));
    for j in 0..size {
        raw.push(0);
        for i in 0..size {
            let (c, o) = at((i as f32 + 0.5 - size as f32 / 2.0) / side, (j as f32 + 0.5 - size as f32 / 2.0) / side);
            raw.extend(c);
            raw.push((o * 255.0).round() as u8);
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
    z.write_all(&raw).unwrap();
    let mut o = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |ty: &[u8; 4], d: &[u8]| {
        o.extend_from_slice(&(d.len() as u32).to_be_bytes());
        let b = [&ty[..], d].concat();
        o.extend_from_slice(&b);
        o.extend_from_slice(&crc32fast::hash(&b).to_be_bytes());
    };
    let n = (size as u32).to_be_bytes();
    chunk(b"IHDR", &[&n[..], &n[..], &[8, 6, 0, 0, 0]].concat());
    chunk(b"IDAT", &z.finish().unwrap());
    chunk(b"IEND", &[]);
    o
}
