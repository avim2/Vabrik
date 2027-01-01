// What is Windows' own in the program for a terminal: the pipe to Vabrik, starting it, and the console.
use crate::tui::sys::{Event, IN, OUT, Parser, write};
use std::fs::File;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::time::{Duration, Instant};

/// the program beside `bin`, in `desk`
pub const PROGRAM: &str = "vabrik.exe";
/// the keys of this terminal, also when something was piped in
pub const KEYS: &str = "CONIN$";
/// where the folder of the person is named, and folders of the system
pub const HOME: &str = "USERPROFILE";
pub const SYSTEM: &[&str] = &[];

unsafe extern "system" {
    fn SetConsoleCtrlHandler(f: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    fn GetStdHandle(which: u32) -> *mut core::ffi::c_void;
    fn GetConsoleProcessList(list: *mut u32, n: u32) -> u32;
    fn FlushConsoleInputBuffer(h: *mut core::ffi::c_void) -> i32;
    fn WriteConsoleInputW(h: *mut core::ffi::c_void, l: *const Rec, n: u32, done: *mut u32) -> i32;
    fn SetHandleInformation(h: *mut core::ffi::c_void, mask: u32, flags: u32) -> i32;
}
/// what is started from here outlives this program, so it must not hold on to where this one writes: whoever reads that
/// (`vabrik ask ... | clip`) would wait for the end of Vabrik, not of the answer
fn let_go() {
    for which in [-10i32, -11, -12] {
        // SAFETY: this program's own three ends; only whether a child gets them is changed
        unsafe { SetHandleInformation(GetStdHandle(which as u32), 1, 0) };
    }
}

/// a program that outlives this one and its terminal; `window`: it has one of its own
pub fn apart(c: &mut Command, window: bool) -> &mut Command {
    let_go();
    c.creation_flags(if window { 0x0000_0208 } else { 0x0800_0208 })
}
static STOP: std::sync::OnceLock<fn() -> !> = std::sync::OnceLock::new();
unsafe extern "system" fn broke(_: u32) -> i32 {
    if let Some(f) = STOP.get() {
        f()
    }
    0
}
/// Ctrl+C, and the terminal's end
pub fn on_break(f: fn() -> !) {
    let _ = STOP.set(f);
    // SAFETY: a function that stays
    unsafe { SetConsoleCtrlHandler(Some(broke), 1) };
}
pub fn open(name: &str) -> std::io::Result<File> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(name) {
            // (every end of the pipe is taken for a moment)
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            r => return r,
        }
    }
}
fn keys() -> Option<File> {
    std::fs::OpenOptions::new().read(true).write(true).open(KEYS).ok()
}
/// what was typed so far is forgotten: it was no answer to a question that nobody had seen yet
pub fn forget_keys() {
    use std::os::windows::io::AsRawHandle;
    if let Some(f) = keys() {
        // SAFETY: this console's own end, open for this call
        unsafe { FlushConsoleInputBuffer(f.as_raw_handle().cast()) };
    }
}
/// somebody still reads a line of a question that is over: an Enter ends it, or its letters would go into the next answer
pub fn end_line() {
    use std::os::windows::io::AsRawHandle;
    let Some(f) = keys() else { return };
    // (KEY_EVENT_RECORD: down, once, VK_RETURN, its scan code, its letter)
    let mut r = Rec { kind: 1, _pad: 0, d: [0; 16] };
    (r.d[0], r.d[4], r.d[6], r.d[8], r.d[10]) = (1, 1, 13, 28, 13);
    let mut n = 0;
    // SAFETY: one record, and room for the count
    unsafe { WriteConsoleInputW(f.as_raw_handle().cast(), &r, 1, &mut n) };
}
pub fn no_screen() -> bool {
    false
}
/// does this console belong to this program alone, as after a double-click? Then there is no terminal to stay in
pub fn alone() -> bool {
    let mut l = [0u32; 4];
    // SAFETY: room for four numbers, and their count
    unsafe { GetConsoleProcessList(l.as_mut_ptr(), 4) == 1 }
}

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
/// how the console was, for a program that ends in the middle (nothing is dropped then)
static WAS: std::sync::OnceLock<(u32, u32, u32)> = std::sync::OnceLock::new();
pub fn give_back() {
    if let Some(w) = WAS.get() {
        drop(Raw { was: *w });
    }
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
            let _ = WAS.set((mi, mo, cp));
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
/// put a text on the clipboard. None: not done
pub fn copy(t: &str) -> Option<&'static str> {
    let w: Vec<u16> = t.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain([0]).collect();
    // SAFETY: the memory is as large as the text, filled before it is handed over, and freed if the clipboard does not take it
    unsafe {
        // (another program may hold it for a moment)
        if !(0..10).any(|i| OpenClipboard(std::ptr::null_mut()) != 0 || { std::thread::sleep(std::time::Duration::from_millis(5 * i)); false }) {
            return None;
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
        ok.then_some("Copied")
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
                to(Event::Gone);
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

