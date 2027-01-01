// What is Linux' own in the program for a terminal: the socket to Vabrik, starting it, and the terminal. win.rs does the same on Windows.
use crate::tui::sys::{Event, IN, OUT, Parser, write};
use std::fs::File;
use std::io::{IsTerminal, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};

pub const PROGRAM: &str = "vabrik";
pub const KEYS: &str = "/dev/tty";
pub const HOME: &str = "HOME";
/// folders of the system: nobody works in there by chance
pub const SYSTEM: &[&str] = &["/usr", "/etc", "/bin", "/sbin", "/lib", "/boot", "/dev", "/proc", "/sys", "/run", "/var"];

/// (whoever has to wait is let in by the system, one after the other)
pub fn open(name: &str) -> std::io::Result<File> {
    Ok(File::from(OwnedFd::from(UnixStream::connect(name)?)))
}
/// a program that outlives this one and its terminal
pub fn apart(c: &mut Command, _window: bool) -> &mut Command {
    // SAFETY: only setsid between fork and exec: it is not ended with this terminal
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        })
    }
}
/// what was typed so far is forgotten: it was no answer to a question that nobody had seen yet
pub fn forget_keys() {
    use std::os::fd::AsRawFd;
    if let Ok(f) = File::open(KEYS) {
        // SAFETY: the terminal's own end, open for this call
        unsafe { libc::tcflush(f.as_raw_fd(), libc::TCIFLUSH) };
    }
}
/// (somebody still reads a line of an earlier question: here forget_keys empties that too)
pub fn end_line() {}
/// is there no desktop here on which a window could open?
pub fn no_screen() -> bool {
    ["DISPLAY", "WAYLAND_DISPLAY"].iter().all(|k| std::env::var_os(k).is_none_or(|v| v.is_empty()))
}
/// (a program that is double-clicked has no terminal here at all)
pub fn alone() -> bool {
    false
}
/// a signal only writes one letter into this pipe; whoever waits at its other end does the rest
static BELL: AtomicI32 = AtomicI32::new(-1);
extern "C" fn rang(sig: i32) {
    let b = sig as u8;
    // SAFETY: write is allowed in here
    unsafe { libc::write(BELL.load(SeqCst), (&b as *const u8).cast(), 1) };
}
fn bell(l: &[i32]) -> i32 {
    static OTHER: AtomicI32 = AtomicI32::new(-1);
    if OTHER.load(SeqCst) < 0 {
        let mut p = [0i32; 2];
        // SAFETY: room for the two ends
        if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) } == 0 {
            BELL.store(p[1], SeqCst);
            OTHER.store(p[0], SeqCst);
        }
    }
    for s in l {
        // SAFETY: a function that stays
        unsafe { libc::signal(*s, rang as *const () as libc::sighandler_t) };
    }
    OTHER.load(SeqCst)
}
/// Ctrl+C, and the terminal's end
pub fn on_break(f: fn() -> !) {
    let b = bell(&[libc::SIGINT, libc::SIGTERM, libc::SIGHUP]);
    std::thread::spawn(move || {
        let mut c = 0u8;
        // SAFETY: room for one letter
        if unsafe { libc::read(b, (&mut c as *mut u8).cast(), 1) } == 1 {
            // (Vabrik may not answer the goodbye: a second Ctrl+C ends this at once)
            // SAFETY: the system's own way for these
            unsafe { [libc::SIGINT, libc::SIGTERM, libc::SIGHUP].map(|s| libc::signal(s, libc::SIG_DFL)) };
            f()
        }
    });
}

/// while it lives the terminal is ours; dropped, it is as it was
pub struct Raw {
    was: libc::termios,
}
/// how the terminal was, for a program that ends in the middle (nothing is dropped then)
static WAS: std::sync::OnceLock<libc::termios> = std::sync::OnceLock::new();
pub fn give_back() {
    if let Some(w) = WAS.get() {
        write(LESS);
        write(OUT);
        // SAFETY: the terminal's own record
        unsafe { libc::tcsetattr(0, libc::TCSANOW, w) };
    }
}
/// keys that a terminal tells only when it is asked (Shift+Enter), and the title it had
const MORE: &str = "\x1b[>1u\x1b[22;0t";
const LESS: &str = "\x1b[<u\x1b[23;0t";
impl Raw {
    /// None: this is no terminal, or one that cannot draw
    pub fn on() -> Option<Raw> {
        if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() || std::env::var("TERM").is_ok_and(|t| t == "dumb") {
            return None;
        }
        // SAFETY: plain calls on our own terminal with a record for the answer
        unsafe {
            let mut was: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut was) != 0 {
                return None;
            }
            let _ = WAS.set(was);
            let mut now = was;
            libc::cfmakeraw(&mut now);
            if libc::tcsetattr(0, libc::TCSANOW, &now) != 0 {
                return None;
            }
            write(IN);
            write(MORE);
            Some(Raw { was })
        }
    }
}
impl Drop for Raw {
    fn drop(&mut self) {
        write(LESS);
        write(OUT);
        // SAFETY: as above
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.was) };
    }
}
pub fn title(t: &str) {
    write(&format!("\x1b]0;{}\x07", crate::safe(t).chars().filter(|c| !c.is_control()).take(120).collect::<String>()));
}
/// columns and rows
pub fn size() -> (usize, usize) {
    // SAFETY: a record for the answer
    let w = unsafe {
        let mut w: libc::winsize = std::mem::zeroed();
        if libc::ioctl(1, libc::TIOCGWINSZ, &mut w) != 0 { None } else { Some(w) }
    };
    w.filter(|w| w.ws_col > 0 && w.ws_row > 0).map_or((80, 24), |w| (w.ws_col as usize, w.ws_row as usize))
}
/// put a text on the clipboard: by the desktop's own program where there is a desktop, else the terminal is asked to, which also works from
/// afar. (It never says whether it did.) None: not done
pub fn copy(t: &str) -> Option<&'static str> {
    let there = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    let far = there("SSH_CONNECTION") || there("SSH_TTY");
    let tools: &[(&str, &[&str])] = if far { &[] } else if there("WAYLAND_DISPLAY") { &[("wl-copy", &[])] } else if there("DISPLAY") { &[("xclip", &["-selection", "clipboard"]), ("xsel", &["-ib"])] } else { &[] };
    for (c, a) in tools {
        let Ok(mut ch) = Command::new(c).args(*a).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { continue };
        let sent = ch.stdin.take().is_some_and(|mut i| i.write_all(t.as_bytes()).is_ok());
        if sent && ch.wait().is_ok_and(|s| s.success()) {
            return Some("Copied");
        }
    }
    // (terminals take no more than about this much)
    if t.len() > 74_000 {
        return None;
    }
    write(&format!("\x1b]52;c;{}\x07", base64(t.as_bytes())));
    Some("Given to your terminal to copy, if it allows that")
}
fn base64(b: &[u8]) -> String {
    const L: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..4).for_each(|i| o.push(if i <= c.len() { L[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }));
    }
    o
}

/// waits for keys and hands them on, for as long as somebody listens
pub fn listen(mut to: impl FnMut(Event) -> bool + Send + 'static) {
    let b = bell(&[libc::SIGWINCH, libc::SIGTERM, libc::SIGHUP]);
    std::thread::spawn(move || {
        let mut p = Parser::default();
        let ready = |ms: i32| {
            let mut l = [libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: b, events: libc::POLLIN, revents: 0 }];
            // SAFETY: two records
            unsafe { libc::poll(l.as_mut_ptr(), if b < 0 { 1 } else { 2 }, ms) };
            (l[0].revents != 0, l[1].revents != 0)
        };
        let mut buf = [0u8; 65536];
        loop {
            let (keys, size) = ready(-1);
            if size {
                // SAFETY: room for what came
                let n = unsafe { libc::read(b, buf.as_mut_ptr().cast(), 64) };
                if buf[..n.max(0) as usize].iter().any(|s| *s != libc::SIGWINCH as u8) {
                    to(Event::Gone);
                    return;
                }
                if !to(Event::Size) {
                    return;
                }
            }
            if !keys {
                continue;
            }
            loop {
                // SAFETY: as much room as is said
                let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
                if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                if n <= 0 {
                    // (the terminal is gone)
                    to(Event::Gone);
                    return;
                }
                p.letters(&buf[..n as usize]);
                // an Esc key, or the beginning of something the terminal says? What belongs together comes within a moment
                if !ready(if p.open() { 40 } else { 0 }).0 {
                    break;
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_text_for_the_terminals_clipboard() {
        assert_eq!(["", "a", "ab", "abc", "abcd"].map(|t| super::base64(t.as_bytes())), ["", "YQ==", "YWI=", "YWJj", "YWJjZA=="]);
    }
}
