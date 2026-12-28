// The terminal itself: raw input, its size, and everything put back at the end. By hand on Windows' own console calls, so that no
// other library is needed. A key comes as a record with its Shift, Ctrl and Alt, also in the older console window; the mouse comes in
// the letters terminals send for it, and as records in the older one.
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
}

/// what a terminal is told at the start and at the end: a screen of its own, the mouse, pasted text marked as such
const IN: &str = "\x1b[?1049h\x1b[?1002h\x1b[?1006h\x1b[?2004h\x1b[?25l";
const OUT: &str = "\x1b[?2004l\x1b[?1006l\x1b[?1002l\x1b[?25h\x1b[0m\x1b[?1049l";

type Handle = *mut core::ffi::c_void;
#[repr(C)]
#[derive(Clone, Copy)]
struct Rec {
    kind: u16,
    _pad: u16,
    /// KEY_EVENT_RECORD or MOUSE_EVENT_RECORD, both 16 bytes
    d: [u8; 16],
}
#[repr(C)]
#[derive(Default)]
struct ScreenInfo {
    size: [i16; 2],
    cursor: [i16; 2],
    attr: u16,
    window: [i16; 4],
    most: [i16; 2],
}
unsafe extern "system" {
    fn GetStdHandle(which: u32) -> Handle;
    fn GetConsoleMode(h: Handle, mode: *mut u32) -> i32;
    fn SetConsoleMode(h: Handle, mode: u32) -> i32;
    fn GetConsoleOutputCP() -> u32;
    fn SetConsoleOutputCP(cp: u32) -> i32;
    fn GetConsoleScreenBufferInfo(h: Handle, i: *mut ScreenInfo) -> i32;
    fn ReadConsoleInputW(h: Handle, r: *mut Rec, n: u32, got: *mut u32) -> i32;
    fn GetNumberOfConsoleInputEvents(h: Handle, n: *mut u32) -> i32;
    fn SetConsoleTitleW(t: *const u16) -> i32;
}
fn ends() -> (Handle, Handle) {
    // SAFETY: this program's own two ends
    unsafe { (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32)) }
}

/// while it lives the terminal is ours; dropped, it is as it was
pub struct Raw {
    was: (u32, u32, u32),
}
impl Raw {
    /// None: this is no terminal, or one that cannot draw
    pub fn on() -> Option<Raw> {
        let (i, o) = ends();
        let (mut mi, mut mo) = (0, 0);
        // SAFETY: plain console calls on our own handles with places for the answers
        unsafe {
            if GetConsoleMode(i, &mut mi) == 0 || GetConsoleMode(o, &mut mo) == 0 {
                return None;
            }
            let cp = GetConsoleOutputCP();
            // out: the letters that move and colour (4), no line end added by itself (8), as written (1). In: size (8), mouse (16), and not the quick edit that eats it (128 with 64 off)
            if SetConsoleMode(o, 1 | 4 | 8) == 0 || SetConsoleMode(i, 8 | 16 | 128) == 0 {
                SetConsoleMode(o, mo);
                return None;
            }
            SetConsoleOutputCP(65001);
            write(IN);
            Some(Raw { was: (mi, mo, cp) })
        }
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        write(OUT);
        let (i, o) = ends();
        // SAFETY: as above
        unsafe {
            SetConsoleMode(i, self.was.0);
            SetConsoleMode(o, self.was.1);
            SetConsoleOutputCP(self.was.2);
        }
    }
}
pub fn write(t: &str) {
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(t.as_bytes());
    let _ = o.flush();
}
pub fn title(t: &str) {
    let w: Vec<u16> = crate::safe(t).chars().filter(|c| !c.is_control()).take(120).collect::<String>().encode_utf16().chain([0]).collect();
    // SAFETY: the text ends with a zero
    unsafe { SetConsoleTitleW(w.as_ptr()) };
}
/// columns and rows
pub fn size() -> (usize, usize) {
    let mut i = ScreenInfo::default();
    // SAFETY: a place for the answer
    if unsafe { GetConsoleScreenBufferInfo(ends().1, &mut i) } == 0 {
        return (80, 24);
    }
    ((i.window[2] - i.window[0] + 1).max(1) as usize, (i.window[3] - i.window[1] + 1).max(1) as usize)
}

#[link(name = "user32")]
unsafe extern "system" {
    fn OpenClipboard(w: Handle) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(kind: u32, m: Handle) -> Handle;
    fn CloseClipboard() -> i32;
}
unsafe extern "system" {
    fn GlobalAlloc(how: u32, n: usize) -> Handle;
    fn GlobalLock(m: Handle) -> *mut core::ffi::c_void;
    fn GlobalUnlock(m: Handle) -> i32;
    fn GlobalFree(m: Handle) -> Handle;
}
/// put a text on the clipboard
pub fn copy(t: &str) -> bool {
    let w: Vec<u16> = t.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    // SAFETY: the memory is as large as the text, filled before it is handed over, and freed if the clipboard does not take it
    unsafe {
        // (another program may hold it for a moment)
        if !(0..10).any(|i| OpenClipboard(std::ptr::null_mut()) != 0 || { std::thread::sleep(std::time::Duration::from_millis(5 * i)); false }) {
            return false;
        }
        EmptyClipboard();
        let m = GlobalAlloc(2, w.len() * 2);
        let p = GlobalLock(m) as *mut u16;
        let mut ok = false;
        if !p.is_null() {
            std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
            GlobalUnlock(m);
            ok = !SetClipboardData(13, m).is_null();
        }
        if !ok && !m.is_null() {
            GlobalFree(m);
        }
        CloseClipboard();
        ok
    }
}

/// waits for keys and hands them on, for as long as somebody listens
pub fn listen(mut to: impl FnMut(Event) -> bool + Send + 'static) {
    std::thread::spawn(move || {
        let i = ends().0;
        let mut p = Parser::default();
        loop {
            let mut r = [Rec { kind: 0, _pad: 0, d: [0; 16] }; 512];
            let (mut n, mut more) = (0u32, 0u32);
            // SAFETY: room for 512 records, and the number that came
            if unsafe { ReadConsoleInputW(i, r.as_mut_ptr(), 512, &mut n) } == 0 {
                return;
            }
            r[..n as usize].iter().for_each(|x| p.record(x.kind, &x.d));
            unsafe { GetNumberOfConsoleInputEvents(i, &mut more) };
            if more > 0 {
                continue; // (one paste can come in several parts)
            }
            // an Esc key, or the beginning of something the terminal says? What belongs together comes within a moment
            if p.open() {
                std::thread::sleep(std::time::Duration::from_millis(12));
                unsafe { GetNumberOfConsoleInputEvents(i, &mut more) };
                if more > 0 {
                    continue;
                }
            }
            for e in p.take() {
                if !to(e) {
                    return;
                }
            }
        }
    });
}

/// makes events out of what came: records of keys, and letters in which a terminal speaks of the mouse and of pasted text
#[derive(Default)]
pub struct Parser {
    got: Vec<(Key, Mods)>,
    done: Vec<Event>,
    /// the first half of a sign that comes in two
    half: Option<u16>,
    pasting: bool,
}
impl Parser {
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
        self.pasting || self.got.iter().rposition(|k| k.0 == Key::Esc).is_some_and(|i| said(&self.got[i..]).is_none())
    }
    pub fn take(&mut self) -> Vec<Event> {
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
