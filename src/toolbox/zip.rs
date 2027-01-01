// What is inside a zip archive (Office files, OpenDocument, e-books), read in this program so that every byte is counted while
// it is unpacked. The size an archive states is never believed: a small file can unpack to 10 GB (tests).
use super::opened::{self, Opened};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// the most one part may unpack to; what comes after it is left out, and the reader is told
pub const PART: u64 = 64 << 20;
/// the most all parts of one archive may unpack to together
pub const ALL: u64 = 256 << 20;
const NAMES: usize = 50_000;

struct Entry {
    at: u64,
    packed: u64,
    /// the checksum of what comes out
    sum: u32,
    method: u16,
    locked: bool,
}
pub struct Zip {
    file: RefCell<Opened>,
    list: HashMap<String, Entry>,
    left: Cell<u64>,
    /// something was left out because it was too much
    pub cut: Cell<bool>,
    /// a part that was asked for did not come out as it was put in
    pub damaged: Cell<bool>,
}
fn u16_at(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as u64).unwrap_or(0)
}
fn u32_at(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as u64).unwrap_or(0)
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u32_at(b, i) | u32_at(b, i + 4) << 32
}
/// this in a size or a place says that the real number stands further on. Large archives need it, and Java's programs write it into small ones too
const FURTHER: u64 = 0xffff_ffff;
/// size, packed size and place of an entry of the list; `more`: what stands behind its name
fn wide(short: [u64; 3], more: &[u8]) -> [u64; 3] {
    let mut i = 0;
    while i + 4 <= more.len() {
        let (kind, n) = (u16_at(more, i), u16_at(more, i + 2) as usize);
        if kind == 1 {
            // (only those that are missing, in this order)
            let mut at = i + 4;
            return short.map(|s| if s == FURTHER && at + 8 <= (i + 4 + n).min(more.len()) { at += 8; u64_at(more, at - 8) } else { s });
        }
        i += 4 + n;
    }
    short
}

impl Zip {
    pub fn open(p: &Path) -> Result<Zip, String> {
        let no = |_| "this file is damaged: the list of what is in it cannot be read".to_string();
        let mut f = opened::open(p).map_err(|e| e.to_string())?;
        let long = f.len;
        // the list stands at the end, before a remark of up to 64 KB
        let tail = long.min(65_557);
        f.seek(SeekFrom::Start(long - tail)).map_err(no)?;
        let mut b = vec![];
        (&mut f).take(tail).read_to_end(&mut b).map_err(no)?;
        let end = (0..b.len().saturating_sub(21)).rev().find(|i| b[*i..].starts_with(b"PK\x05\x06")).ok_or("this file is damaged: it breaks off")?;
        let (mut size, mut at) = (u32_at(&b, end + 12), u32_at(&b, end + 16));
        // (then a larger record of the end stands before this one, and right before it where)
        if (size == FURTHER || at == FURTHER) && end >= 20 && b[end - 20..].starts_with(b"PK\x06\x07") {
            let mut r = [0u8; 56];
            f.seek(SeekFrom::Start(u64_at(&b, end - 12))).and_then(|_| f.read_exact(&mut r)).map_err(no)?;
            if r.starts_with(b"PK\x06\x06") {
                (size, at) = (u64_at(&r, 40), u64_at(&r, 48));
            }
        }
        if at.saturating_add(size) > long || size > 32 << 20 {
            return Err("this file is damaged: the list of what is in it cannot be read".into());
        }
        f.seek(SeekFrom::Start(at)).map_err(no)?;
        let mut d = vec![];
        (&mut f).take(size).read_to_end(&mut d).map_err(no)?;
        let mut list = HashMap::new();
        let mut i = 0;
        while d.get(i..i + 4) == Some(b"PK\x01\x02") && list.len() < NAMES {
            let (n, x, c) = (u16_at(&d, i + 28) as usize, u16_at(&d, i + 30) as usize, u16_at(&d, i + 32) as usize);
            let Some(name) = d.get(i + 46..i + 46 + n) else { break };
            let more = d.get(i + 46 + n..i + 46 + n + x).unwrap_or(&[]);
            let [_, packed, at] = wide([u32_at(&d, i + 24), u32_at(&d, i + 20), u32_at(&d, i + 42)], more);
            let e = Entry { at, packed, sum: u32_at(&d, i + 16) as u32, method: u16_at(&d, i + 10) as u16, locked: u16_at(&d, i + 8) & 1 == 1 };
            list.entry(String::from_utf8_lossy(name).replace('\\', "/")).or_insert(e);
            i += 46 + n + x + c;
        }
        Ok(Zip { file: RefCell::new(f), list, left: Cell::new(ALL), cut: Cell::new(false), damaged: Cell::new(false) })
    }
    pub fn has(&self, name: &str) -> bool {
        self.list.contains_key(name)
    }
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.list.keys().map(String::as_str)
    }
    pub fn locked(&self) -> bool {
        self.list.values().any(|e| e.locked)
    }
    /// one part, as far as it may be unpacked; None when it is not there or damaged from its first byte
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let e = self.list.get(name).filter(|e| !e.locked)?;
        let r = self.unpack(e);
        if r.is_none() {
            self.damaged.set(true);
        }
        r
    }
    fn unpack(&self, e: &Entry) -> Option<Vec<u8>> {
        let mut f = self.file.borrow_mut();
        let mut h = [0u8; 30];
        f.seek(SeekFrom::Start(e.at)).ok()?;
        f.read_exact(&mut h).ok()?;
        if !h.starts_with(b"PK\x03\x04") {
            return None;
        }
        f.seek(SeekFrom::Current((u16_at(&h, 26) + u16_at(&h, 28)) as i64)).ok()?;
        let most = PART.min(self.left.get());
        let packed = (&mut *f).take(e.packed);
        let mut out = vec![];
        // (what was unpacked before a damaged place is kept)
        let r = match e.method {
            0 => packed.take(most + 1).read_to_end(&mut out),
            8 => flate2::read::DeflateDecoder::new(std::io::BufReader::new(packed)).take(most + 1).read_to_end(&mut out),
            _ => return None,
        };
        if out.len() as u64 > most {
            out.truncate(most as usize);
            self.cut.set(true);
        } else {
            // (half the rows of a sheet look like a whole sheet: only the checksum knows)
            let mut c = flate2::Crc::new();
            c.update(&out);
            if r.is_err() || c.sum() != e.sum {
                self.damaged.set(true);
            }
        }
        self.left.set(self.left.get() - out.len() as u64);
        (r.is_ok() || !out.is_empty()).then_some(out)
    }
    /// one part as text
    pub fn text(&self, name: &str) -> String {
        let before = (self.cut.take(), self.damaged.take());
        let mut b = self.read(name).unwrap_or_default();
        if self.cut.get() || self.damaged.get() {
            whole_letters(&mut b);
        }
        self.cut.set(self.cut.get() || before.0);
        self.damaged.set(self.damaged.get() || before.1);
        crate::attach::decode(&b)
    }
}
/// a text that was cut may end in the middle of a letter: that one is left out, or the whole text would be read as another alphabet
pub fn whole_letters(b: &mut Vec<u8>) {
    if let Err(e) = std::str::from_utf8(b) && e.error_len().is_none() {
        b.truncate(e.valid_up_to());
    }
}

/// for tests: an archive with these parts, and one part whose packed bytes are given as they are
#[cfg(test)]
pub fn made(to: &Path, parts: &[(&str, &str)], raw: Option<(&str, &[u8])>) {
    use std::io::Write;
    let (mut out, mut list) = (vec![], vec![]);
    let mut add = |name: &str, body: &[u8], long: usize, sum: u32| {
        let at = out.len() as u32;
        let mut h = vec![20, 0, 0, 8, 8, 0, 0, 0, 0, 0];
        h.extend(sum.to_le_bytes());
        h.extend((body.len() as u32).to_le_bytes());
        h.extend((long as u32).to_le_bytes());
        h.extend((name.len() as u16).to_le_bytes());
        h.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&h);
        out.extend(name.as_bytes());
        out.extend(body);
        list.extend(b"PK\x01\x02\x14\0");
        list.extend(&h);
        list.extend([0; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    };
    for (n, t) in parts {
        let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        z.write_all(t.as_bytes()).unwrap();
        let mut c = flate2::Crc::new();
        c.update(t.as_bytes());
        add(n, &z.finish().unwrap(), t.len(), c.sum());
    }
    if let Some((n, b)) = raw {
        // (the checksum of what these bytes unpack to, as far as they do)
        let (mut t, mut c) = (vec![], flate2::Crc::new());
        let _ = flate2::read::DeflateDecoder::new(b).take(PART).read_to_end(&mut t);
        c.update(&t);
        add(n, b, 1000, c.sum());
    }
    let (at, size, n) = (out.len() as u32, list.len() as u32, (parts.len() + raw.is_some() as usize) as u16);
    out.extend(list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(n.to_le_bytes());
    out.extend(n.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    std::fs::write(to, out).unwrap();
}
/// for tests: packed bytes that unpack to `head` and then `gb` times 1 GB of blanks
#[cfg(test)]
pub fn bomb(head: &str, gb: usize) -> Vec<u8> {
    use flate2::{Compress, Compression, FlushCompress};
    let pack = |b: &[u8], f: FlushCompress| {
        let mut o = Vec::with_capacity(b.len() + 1000);
        Compress::new(Compression::best(), false).compress_vec(b, &mut o, f).unwrap();
        o
    };
    let one = pack(&vec![b' '; 1 << 20], FlushCompress::Full);
    let mut out = pack(head.as_bytes(), FlushCompress::Full);
    out.extend(one.repeat(1024 * gb));
    out.extend(pack(b"", FlushCompress::Finish));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// as Java's programs write one: every size and place says "further on", and the end has a larger record of its own
    #[test]
    fn numbers_of_64_bits_are_read() {
        let d = crate::toolbox::test_dir("zip64");
        let f = d.join("export.xlsx");
        let (n, t) = (b"a.txt", b"one");
        let mut c = flate2::Crc::new();
        c.update(t);
        let (w16, w32, w64) = (|b: &mut Vec<u8>, v: u16| b.extend(v.to_le_bytes()), |b: &mut Vec<u8>, v: u32| b.extend(v.to_le_bytes()), |b: &mut Vec<u8>, v: u64| b.extend(v.to_le_bytes()));
        let mut b = b"something before".to_vec();
        let at = b.len() as u64;
        b.extend(b"PK\x03\x04");
        [45, 0, 0, 0, 0].iter().for_each(|v| w16(&mut b, *v));
        [c.sum(), 3, 3].iter().for_each(|v| w32(&mut b, *v));
        [n.len() as u16, 0].iter().for_each(|v| w16(&mut b, *v));
        b.extend(n);
        b.extend(t);
        let list = b.len() as u64;
        b.extend(b"PK\x01\x02");
        [45, 45, 0, 0, 0, 0].iter().for_each(|v| w16(&mut b, *v));
        [c.sum(), u32::MAX, u32::MAX].iter().for_each(|v| w32(&mut b, *v));
        [n.len() as u16, 34, 0, 0, 0].iter().for_each(|v| w16(&mut b, *v));
        [0, u32::MAX].iter().for_each(|v| w32(&mut b, *v));
        b.extend(n);
        // (another remark of two letters stands before the numbers)
        [0x9999, 2, 0, 1, 24].iter().for_each(|v| w16(&mut b, *v));
        [3, 3, at].iter().for_each(|v| w64(&mut b, *v));
        let end = b.len() as u64;
        b.extend(b"PK\x06\x06");
        w64(&mut b, 44);
        [45, 45].iter().for_each(|v| w16(&mut b, *v));
        [0, 0].iter().for_each(|v| w32(&mut b, *v));
        [1, 1, end - list, list].iter().for_each(|v| w64(&mut b, *v));
        b.extend(b"PK\x06\x07");
        w32(&mut b, 0);
        w64(&mut b, end);
        w32(&mut b, 1);
        b.extend(b"PK\x05\x06");
        [0, 0, u16::MAX, u16::MAX].iter().for_each(|v| w16(&mut b, *v));
        [u32::MAX, u32::MAX].iter().for_each(|v| w32(&mut b, *v));
        w16(&mut b, 0);
        std::fs::write(&f, &b).unwrap();
        let z = Zip::open(&f).unwrap();
        assert_eq!((z.text("a.txt"), z.damaged.get()), ("one".to_string(), false));
        // a place far behind the end is no place
        let far = b.len() - 22 - 20 - 8;
        b[far..far + 8].copy_from_slice(&u64::MAX.to_le_bytes());
        std::fs::write(&f, &b).unwrap();
        assert!(Zip::open(&f).is_err());
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn a_small_file_that_unpacks_to_10_gb_is_cut() {
        let d = crate::toolbox::test_dir("zip");
        let f = d.join("bomb.zip");
        made(&f, &[("a.txt", "one")], Some(("big.xml", &bomb("<start>", 10))));
        assert!(std::fs::metadata(&f).unwrap().len() < 20 << 20);
        let t0 = std::time::Instant::now();
        let z = Zip::open(&f).unwrap();
        assert_eq!(z.text("a.txt"), "one");
        let b = z.read("big.xml").unwrap();
        assert!(b.starts_with(b"<start>   ") && b.len() as u64 == PART && z.cut.get(), "{}", b.len());
        // however often it is asked: all of one archive together has a limit
        for _ in 0..10 {
            z.read("big.xml");
        }
        assert!(z.left.get() == 0 && z.read("big.xml").is_none_or(|b| b.is_empty()));
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
        // broken off, or no archive at all
        let whole = std::fs::read(&f).unwrap();
        for n in [0, 3, 30, whole.len() - 30] {
            std::fs::write(&f, &whole[..n]).unwrap();
            assert!(Zip::open(&f).is_err(), "{}", n);
        }
        // cut inside a letter: the rest is still read in its own alphabet; and one part that is cut says nothing of the next
        made(&f, &[("a.xml", "M\u{fc}ller zahlt 5 \u{20ac}\u{fc}"), ("b.xml", "\u{fc}")], None);
        for (left, want) in [(21, "M\u{fc}ller zahlt 5 \u{20ac}\u{fc}"), (20, "M\u{fc}ller zahlt 5 \u{20ac}"), (18, "M\u{fc}ller zahlt 5 "), (17, "M\u{fc}ller zahlt 5 ")] {
            let z = Zip::open(&f).unwrap();
            z.left.set(left);
            assert_eq!((z.text("a.xml").as_str(), z.cut.get()), (want, left < 21), "{}", left);
            z.left.set(ALL);
            assert_eq!((z.text("b.xml").as_str(), z.cut.get()), ("\u{fc}", left < 21));
        }
        // one letter is not what it was: told, and what there is comes all the same
        made(&f, &[("a.txt", "one two three")], None);
        assert!(Zip::open(&f).is_ok_and(|z| z.text("a.txt") == "one two three" && !z.damaged.get()));
        let mut b = std::fs::read(&f).unwrap();
        let i = b.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        b[i + 16] ^= 1;
        std::fs::write(&f, b).unwrap();
        assert!(Zip::open(&f).is_ok_and(|z| z.text("a.txt") == "one two three" && z.damaged.get()));
        std::fs::remove_dir_all(d).unwrap();
    }
}
