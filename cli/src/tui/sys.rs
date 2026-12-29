// What a terminal says: keys, the mouse, pasted text. How it is asked, its size, and everything put back at the end is each system's own
// (../os), by hand, so that no other library is needed. On Windows a key comes as a record with its Shift, Ctrl and Alt, also in the older
// console window; the mouse comes in the letters terminals send for it, and as records in the older one. On Linux all of it comes as letters.
pub use crate::os::{Raw, copy, listen, size, title};
use std::io::Write;

#[derive(Clone, PartialEq, Debug)]
pub enum Key {
    Char(char),
    Enter,
    Tab,
    Esc,
    Back,
    Del,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    Key(Key, Mods),
    /// text that came at once
    Paste(String),
    /// the wheel: rows, up is less than nothing
    Wheel(i32, usize, usize),
    /// pressed, moved with the button down, let go
    Press(usize, usize),
    Drag(usize, usize),
    Release(usize, usize),
    /// the terminal has another size
    Size,
    /// there is no terminal any more
    Gone,
}

/// what a terminal is told at the start and at the end: a screen of its own, the mouse, pasted text marked as such
pub const IN: &str = "\x1b[?1049h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[?25l";
pub const OUT: &str = "\x1b[?2004l\x1b[?1006l\x1b[?1002l\x1b[?25h\x1b[0m\x1b[?1049l";

pub fn write(t: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(t.as_bytes());
    let _ = o.flush();
}
/// makes events out of what came: records of keys, and letters in which a terminal speaks of the mouse and of pasted text
#[derive(Default)]
pub struct Parser {
    got: Vec<(Key, Mods)>,
    done: Vec<Event>,
    /// the first half of a sign that comes in two
    half: Option<u16>,
    pasting: bool,
    /// letters that are the beginning of something
    #[cfg_attr(windows, allow(dead_code))]
    raw: Vec<u8>,
}
impl Parser {
    /// what a terminal on Linux sent: letters, and a key without a letter as an Esc with a few behind it
    #[cfg_attr(windows, allow(dead_code))]
    pub fn letters(&mut self, b: &[u8]) {
        self.raw.extend(b);
        let raw = std::mem::take(&mut self.raw);
        let mut at = 0;
        while at < raw.len() {
            let Some(n) = self.one(&raw[at..]) else { break };
            at += n;
        }
        self.raw = raw[at..].to_vec();
    }
    /// one key from the beginning of `b`, and how many letters it took. None: it is not whole yet
    fn one(&mut self, b: &[u8]) -> Option<usize> {
        let no = Mods::default();
        let ctrl = |c: u8| match c {
            b'\r' => (Key::Enter, no),
            // (Ctrl+J: a new line in what is being written. In a paste a line end is a line end)
            b'\n' => (Key::Enter, Mods { shift: !self.pasting && !self.pasted(), ..no }),
            b'\t' => (Key::Tab, no),
            0x7f => (Key::Back, no),
            0x08 => (Key::Back, Mods { ctrl: true, ..no }),
            c => (Key::Char((c + 96) as char), Mods { ctrl: true, ..no }),
        };
        match b[0] {
            0x1b => {
                let Some(&next) = b.get(1) else { return None };
                match next {
                    b'[' | b'O' => {
                        let end = 2 + b[2..].iter().position(|c| (0x40..=0x7e).contains(c))?;
                        let t = std::str::from_utf8(&b[2..end]).unwrap_or("");
                        self.named(next, t, b[end]);
                        Some(end + 1)
                    }
                    0x1b => {
                        self.got.push((Key::Esc, no));
                        Some(1)
                    }
                    // with Alt held
                    _ => {
                        let n = self.one(&b[1..])?;
                        if let Some(k) = self.got.last_mut() {
                            // (Alt+Enter is a new line, for terminals that do not tell Shift+Enter from Enter)
                            if k.0 == Key::Enter { k.1.shift = true } else { k.1.alt = true }
                        }
                        Some(n + 1)
                    }
                }
            }
            0 => Some(1),
            c if c < 0x20 || c == 0x7f => {
                let k = ctrl(c);
                self.got.push(k);
                Some(1)
            }
            c => {
                let n = match c { 0..=0x7f => 1, 0xc0..=0xdf => 2, 0xe0..=0xef => 3, 0xf0..=0xf7 => 4, _ => return Some(1) };
                if b.len() < n {
                    return None;
                }
                let Some(c) = std::str::from_utf8(&b[..n]).ok().and_then(|t| t.chars().next()) else { return Some(1) };
                if !c.is_control() {
                    self.got.push((Key::Char(c), no));
                }
                Some(n)
            }
        }
    }
    /// a paste has begun in what came last?
    fn pasted(&self) -> bool {
        let find = |w: &str| {
            let w: Vec<Key> = w.chars().map(|c| if c == '\x1b' { Key::Esc } else { Key::Char(c) }).collect();
            self.got.windows(w.len()).rposition(|x| x.iter().map(|k| &k.0).eq(w.iter()))
        };
        find("\x1b[200~").is_some_and(|a| find("\x1b[201~").is_none_or(|b| b < a))
    }
    /// a key that has a name: its numbers and its last letter
    fn named(&mut self, kind: u8, t: &str, end: u8) {
        // (the mouse and the ends of a paste are read further on, as the letters they are)
        if kind == b'[' && (t.starts_with('<') || end == b'~' && matches!(t, "200" | "201")) {
            self.got.push((Key::Esc, Mods::default()));
            self.got.extend(format!("[{}{}", t, end as char).chars().map(|c| (Key::Char(c), Mods::default())));
            return;
        }
        // (`code:shifted;held:how;text`: only the code, what is held, and whether it was let go)
        let part = |i: usize, j: usize| t.split(';').nth(i).and_then(|p| p.split(':').nth(j)).and_then(|n| n.parse::<u32>().ok());
        if part(1, 1) == Some(3) {
            return;
        }
        let held = |i: usize| { let m = part(i, 0).unwrap_or(1).max(1) - 1; Mods { shift: m & 1 != 0, alt: m & 2 != 0, ctrl: m & 4 != 0 } };
        let by_code = |c: u32| match c {
            13 | 57414 => Some(Key::Enter),
            9 => Some(Key::Tab),
            27 => Some(Key::Esc),
            127 | 8 => Some(Key::Back),
            c => char::from_u32(c).filter(|c| !c.is_control() && !('\u{e000}'..='\u{f8ff}').contains(c)).map(Key::Char),
        };
        let (k, m) = match (end, part(0, 0).unwrap_or(0)) {
            (b'A', _) => (Some(Key::Up), held(1)),
            (b'B', _) => (Some(Key::Down), held(1)),
            (b'C', _) => (Some(Key::Right), held(1)),
            (b'D', _) => (Some(Key::Left), held(1)),
            (b'H', _) => (Some(Key::Home), held(1)),
            (b'F', _) => (Some(Key::End), held(1)),
            (b'P'..=b'S', _) => (Some(Key::F(end - b'P' + 1)), held(1)),
            (b'M', _) if kind == b'O' => (Some(Key::Enter), held(1)),
            (b'Z', _) => (Some(Key::Tab), Mods { shift: true, ..Mods::default() }),
            (b'u', c) => (by_code(c), held(1)),
            (b'~', 27) => (part(2, 0).and_then(by_code), held(1)),
            (b'~', 1 | 7) => (Some(Key::Home), held(1)),
            (b'~', 4 | 8) => (Some(Key::End), held(1)),
            (b'~', 3) => (Some(Key::Del), held(1)),
            (b'~', 5) => (Some(Key::PageUp), held(1)),
            (b'~', 6) => (Some(Key::PageDown), held(1)),
            (b'~', n @ 11..=15) => (Some(Key::F(n as u8 - 10)), held(1)),
            (b'~', n @ 17..=21) => (Some(Key::F(n as u8 - 11)), held(1)),
            (b'~', n @ 23..=24) => (Some(Key::F(n as u8 - 12)), held(1)),
            _ => (None, Mods::default()),
        };
        // (a letter with Shift alone is that letter as it is written)
        let (k, m) = match (k, m) {
            (Some(Key::Char(c)), m) if m.shift && !m.ctrl && !m.alt => (Some(Key::Char(c.to_uppercase().next().unwrap_or(c))), Mods::default()),
            x => x,
        };
        self.got.extend(k.map(|k| (k, m)));
    }
    #[cfg_attr(unix, allow(dead_code))]
    pub fn record(&mut self, kind: u16, d: &[u8; 16]) {
        let u16_at = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]);
        let u32_at = |i: usize| u32::from_le_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
        match kind {
            // a key: down (4), how often (2), its number (2), its place (2), its letter (2), what is held (4)
            1 => {
                let (down, times, vk, ch, held) = (u32_at(0) != 0, u16_at(4).max(1), u16_at(6), u16_at(10), u32_at(12));
                // (a sign typed with Alt and numbers comes when Alt goes up)
                if !down && !(vk == 0x12 && ch != 0) {
                    return;
                }
                let m = Mods { shift: held & 0x10 != 0, ctrl: held & 0xc != 0, alt: held & 3 != 0 };
                // (AltGr is Ctrl and Alt: it makes a letter and is not held for a command)
                let m = if m.ctrl && m.alt && ch >= 0x20 { Mods { ctrl: false, alt: false, ..m } } else { m };
                let k = match vk {
                    0x0d => Some(Key::Enter),
                    0x09 => Some(Key::Tab),
                    0x1b => Some(Key::Esc),
                    0x08 => Some(Key::Back),
                    0x2e => Some(Key::Del),
                    0x25 => Some(Key::Left),
                    0x27 => Some(Key::Right),
                    0x26 => Some(Key::Up),
                    0x28 => Some(Key::Down),
                    0x24 => Some(Key::Home),
                    0x23 => Some(Key::End),
                    0x21 => Some(Key::PageUp),
                    0x22 => Some(Key::PageDown),
                    0x70..=0x7b => Some(Key::F((vk - 0x6f) as u8)),
                    0x41..=0x5a if m.ctrl => Some(Key::Char((vk as u8 + 32) as char)),
                    _ => match ch {
                        0 => None,
                        // (letters without a key: what a terminal says, or a paste)
                        0x0d | 0x0a => Some(Key::Enter),
                        0x09 => Some(Key::Tab),
                        0x1b => Some(Key::Esc),
                        0x08 | 0x7f => Some(Key::Back),
                        1..=26 => Some(Key::Char((ch as u8 + 96) as char)),
                        0xd800..=0xdbff => {
                            self.half = Some(ch);
                            None
                        }
                        0xdc00..=0xdfff => self.half.take().and_then(|h| char::decode_utf16([h, ch]).next()).and_then(Result::ok).map(Key::Char),
                        _ => char::from_u32(ch as u32).filter(|c| !c.is_control()).map(Key::Char),
                    },
                };
                if let Some(k) = k {
                    let m = if vk == 0 && (1..=26).contains(&ch) && matches!(k, Key::Char(_)) { Mods { ctrl: true, ..m } } else { m };
                    (0..times).for_each(|_| self.got.push((k.clone(), m)));
                }
            }
            // the mouse in the older console window: where (4), buttons (4), held (4), what happened (4)
            2 => {
                let (x, y, b, what) = (u16_at(0) as usize, u16_at(2) as usize, u32_at(4), u32_at(12));
                self.settle();
                self.done.extend(match what {
                    0 if b & 1 != 0 => Some(Event::Press(x, y)),
                    0 => Some(Event::Release(x, y)),
                    1 if b & 1 != 0 => Some(Event::Drag(x, y)),
                    4 => Some(Event::Wheel(if (b >> 16) as i16 > 0 { -3 } else { 3 }, x, y)),
                    _ => None,
                });
            }
            4 => {
                self.settle();
                self.done.push(Event::Size);
            }
            _ => {}
        }
    }
    /// the last thing that came is an Esc, or something that began with one and is not whole
    pub fn open(&self) -> bool {
        self.pasting || !self.raw.is_empty() || self.got.iter().rposition(|k| k.0 == Key::Esc).is_some_and(|i| said(&self.got[i..]).is_none())
    }
    pub fn take(&mut self) -> Vec<Event> {
        // (nothing more came: it was the Esc key, or that key and others)
        match std::mem::take(&mut self.raw)[..] {
            [] => {}
            [0x1b] => self.got.push((Key::Esc, Mods::default())),
            [0x1b, c] if c > 0x20 => self.got.push((Key::Char(c as char), Mods { alt: true, ..Mods::default() })),
            // (the middle of a longer one is not kept, or its rest would be typed)
            _ => {}
        }
        self.settle();
        std::mem::take(&mut self.done)
    }
    fn settle(&mut self) {
        let got = std::mem::take(&mut self.got);
        // text that came at once, with line ends in it, was pasted, whether the terminal says so or not
        let letter = |k: &(Key, Mods)| match &k.0 {
            Key::Char(c) if !k.1.ctrl && !k.1.alt => Some(*c),
            Key::Enter if !k.1.shift && !k.1.ctrl => Some('\n'),
            Key::Tab if !k.1.shift => Some('\t'),
            _ => None,
        };
        let mut i = 0;
        let mut text = String::new();
        let mut paste = String::new();
        while i < got.len() {
            if got[i].0 == Key::Esc {
                if let Some((n, s)) = said(&got[i..]) {
                    self.flush(&mut text);
                    match s {
                        Said::Paste(on) => {
                            if !on && self.pasting {
                                self.done.push(Event::Paste(std::mem::take(&mut paste)));
                            }
                            self.pasting = on;
                        }
                        Said::Mouse(e) => self.done.extend(e),
                    }
                    i += n;
                    continue;
                }
            }
            match letter(&got[i]) {
                Some(c) if self.pasting => paste.push(c),
                Some(c) => text.push(c),
                None if self.pasting => {}
                None => {
                    self.flush(&mut text);
                    self.done.push(Event::Key(got[i].0.clone(), got[i].1));
                }
            }
            i += 1;
        }
        if self.pasting && !paste.is_empty() {
            self.done.push(Event::Paste(paste));
        }
        self.flush(&mut text);
    }
    fn flush(&mut self, text: &mut String) {
        let t = std::mem::take(text);
        let n = t.chars().count();
        if n > 2 && t.trim_end_matches('\n').contains('\n') || n > 12 {
            self.done.push(Event::Paste(t));
            return;
        }
        self.done.extend(t.chars().map(|c| {
            Event::Key(
                match c {
                    '\n' => Key::Enter,
                    '\t' => Key::Tab,
                    c => Key::Char(c),
                },
                Mods::default(),
            )
        }));
    }
}
enum Said {
    Paste(bool),
    Mouse(Option<Event>),
}
/// what a terminal says from an Esc on: how many letters it took, and what it is
fn said(k: &[(Key, Mods)]) -> Option<(usize, Said)> {
    let t: String = k.iter().skip(1).take(24).map_while(|x| if let Key::Char(c) = x.0 { Some(c) } else { None }).collect();
    for (w, on) in [("[200~", true), ("[201~", false)] {
        if t.starts_with(w) {
            return Some((1 + w.len(), Said::Paste(on)));
        }
    }
    let r = t.strip_prefix("[<")?;
    let end = r.find(['M', 'm'])?;
    let n: Vec<usize> = r[..end].split(';').filter_map(|x| x.parse().ok()).collect();
    let [b, x, y] = n[..] else { return Some((3 + end + 1, Said::Mouse(None))) };
    let (x, y) = (x.saturating_sub(1), y.saturating_sub(1));
    let e = match (b & !0b11100, r.as_bytes()[end]) {
        (64, _) => Some(Event::Wheel(-3, x, y)),
        (65, _) => Some(Event::Wheel(3, x, y)),
        (32, _) => Some(Event::Drag(x, y)),
        (0, b'M') => Some(Event::Press(x, y)),
        (0, _) => Some(Event::Release(x, y)),
        _ => None,
    };
    Some((3 + end + 1, Said::Mouse(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a key as Windows gives it
    fn key(p: &mut Parser, vk: u16, ch: u16, held: u32) {
        let mut d = [0u8; 16];
        d[0] = 1;
        d[4] = 1;
        d[6..8].copy_from_slice(&vk.to_le_bytes());
        d[10..12].copy_from_slice(&ch.to_le_bytes());
        d[12..16].copy_from_slice(&held.to_le_bytes());
        p.record(1, &d);
    }
    fn typed(p: &mut Parser, t: &str) {
        t.encode_utf16().for_each(|c| key(p, 0, c, 0));
    }

    #[test]
    fn keys_with_what_is_held() {
        let mut p = Parser::default();
        key(&mut p, 0x41, 'a' as u16, 0);
        key(&mut p, 0x0d, 13, 0x10);
        key(&mut p, 0x43, 3, 8);
        key(&mut p, 0x51, '@' as u16, 9); // AltGr
        let n = Mods::default();
        assert_eq!(p.take(), [Event::Key(Key::Char('a'), n), Event::Key(Key::Enter, Mods { shift: true, ..n }), Event::Key(Key::Char('c'), Mods { ctrl: true, ..n }), Event::Key(Key::Char('@'), n)]);
        typed(&mut p, "\u{1f600}");
        assert_eq!(p.take(), [Event::Key(Key::Char('\u{1f600}'), n)]);
        key(&mut p, 0x1b, 27, 0);
        assert!(p.open());
        assert_eq!(p.take(), [Event::Key(Key::Esc, n)]);
    }

    #[test]
    fn a_paste_never_sends_by_itself() {
        let mut p = Parser::default();
        typed(&mut p, "\x1b[200~one\rtwo\r\x1b[201~");
        assert_eq!(p.take(), [Event::Paste("one\ntwo\n".into())]);
        // a terminal that does not mark it: several lines at once
        typed(&mut p, "one\rtwo\r");
        assert_eq!(p.take(), [Event::Paste("one\ntwo\n".into())]);
        // quick typing with Enter at the end is typing
        typed(&mut p, "y\r");
        assert_eq!(p.take(), [Event::Key(Key::Char('y'), Mods::default()), Event::Key(Key::Enter, Mods::default())]);
    }

    /// what terminals on Linux send, in the pieces in which it may come
    #[test]
    fn letters_from_linux() {
        let n = Mods::default();
        let read = |b: &[u8], piece: usize| {
            let mut p = Parser::default();
            b.chunks(piece).for_each(|c| p.letters(c));
            p.take()
        };
        let key = |k: Key, m: Mods| Event::Key(k, m);
        let (shift, ctrl, alt) = (Mods { shift: true, ..n }, Mods { ctrl: true, ..n }, Mods { alt: true, ..n });
        for piece in [1, 3, 100] {
            assert_eq!(read("aß\u{1f600}\r".as_bytes(), piece), [key(Key::Char('a'), n), key(Key::Char('ß'), n), key(Key::Char('\u{1f600}'), n), key(Key::Enter, n)]);
            assert_eq!(read(b"\x1b[A\x1bOB\x1b[1;5C\x1b[3~\x1b[Z\x1b[15~\x1bOP", piece), [key(Key::Up, n), key(Key::Down, n), key(Key::Right, ctrl), key(Key::Del, n), key(Key::Tab, shift), key(Key::F(5), n), key(Key::F(1), n)]);
            // a new line: Shift+Enter where the terminal tells it, Alt+Enter and Ctrl+J everywhere
            assert_eq!(read(b"\x1b[13;2u\x1b[27;2;13~\x1b\r\n", piece), vec![key(Key::Enter, shift); 4]);
            assert_eq!(read(b"\x03\x1b[99;5u\x1b[27u\x1bb\x7f\x1b[97;2u\x1b[97;1:3u", piece), [key(Key::Char('c'), ctrl), key(Key::Char('c'), ctrl), key(Key::Esc, n), key(Key::Char('b'), alt), key(Key::Back, n), key(Key::Char('A'), n)]);
            assert_eq!(read(b"\x1b[<0;5;3M\x1b[<0;5;3m\x1b[<65;1;1M", piece), [Event::Press(4, 2), Event::Release(4, 2), Event::Wheel(3, 0, 0)]);
            // a paste is a paste, whatever stands in it, and sends nothing
            assert_eq!(read(b"\x1b[200~one\ntwo\rthree\x1b[201~", piece), [Event::Paste("one\ntwo\nthree".into())]);
        }
        // the Esc key alone, and the beginning of something that never came
        assert_eq!((read(b"\x1b", 1), read(b"\x1b[<0;5", 1)), (vec![key(Key::Esc, n)], vec![]));
        let mut p = Parser::default();
        p.letters(b"\x1b[<0;5");
        assert!(p.open());
        p.letters(b";3M");
        assert!(!p.open() && p.take() == [Event::Press(4, 2)]);
    }

    #[test]
    fn the_mouse() {
        let mut p = Parser::default();
        typed(&mut p, "\x1b[<0;5;3M\x1b[<32;7;3M\x1b[<0;7;3m\x1b[<64;1;1M");
        assert_eq!(p.take(), [Event::Press(4, 2), Event::Drag(6, 2), Event::Release(6, 2), Event::Wheel(-3, 0, 0)]);
        typed(&mut p, "\x1b[<0;5");
        assert!(p.open());
        typed(&mut p, ";3M");
        assert!(!p.open());
        assert_eq!(p.take(), [Event::Press(4, 2)]);
    }
}
