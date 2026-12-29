// What the program's own tests need of Linux (../selftest*.rs): a terminal without a window, a link to a folder, how much memory a program
// took, which programs run and since when.
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::selftest::conpty::Screen;
use crate::util::exec_out;

/// `at` leads to the folder `to`
pub fn way_to(at: &Path, to: &Path) {
    let _ = std::os::unix::fs::symlink(to, at);
}
/// waits until it has ended; the most memory it had, in MB
pub fn over(c: &mut Child) -> Option<usize> {
    let (mut st, mut u) = (0, unsafe { std::mem::zeroed::<libc::rusage>() });
    // SAFETY: a child of this program, asked for once; the records live until the call is over
    let r = unsafe { libc::wait4(c.id() as i32, &mut st, 0, &mut u) };
    (r > 0).then_some(u.ru_maxrss as usize / 1024)
}
/// what this program has taken of the PC's memory, in MB
pub fn own_mb() -> usize {
    let t = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let n = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.split_whitespace().next()?.parse::<usize>().ok()).unwrap_or(0);
    (n("RssAnon:") + n("VmSwap:")) / 1024
}
/// every process now: pid -> (parent pid, name lower-case, when it began in the kernel's count, 17 digits)
pub fn table() -> HashMap<u32, (u32, String, String)> {
    let up: HashMap<u32, u32> = crate::os::tree().into_iter().collect();
    crate::os::programs().into_iter().map(|(p, n)| (p, (up.get(&p).copied().unwrap_or(0), n.to_lowercase(), format!("{:017}", crate::os::begun(p))))).collect()
}
/// now, in the clock of `table`
pub fn stamp() -> String {
    format!("{:017}", crate::os::begins())
}
/// an archive of these parts of the folder `from`, made by another program than Vabrik
pub fn packed(z: &Path, from: &Path, parts: &[String]) {
    let (z, from) = (z.to_string_lossy(), from.to_string_lossy());
    let make = "import os,sys,zipfile\nz=zipfile.ZipFile(sys.argv[1],'w',zipfile.ZIP_DEFLATED)\nfor p in sys.argv[3:]: z.write(os.path.join(sys.argv[2],p),p)\nz.close()";
    let a: Vec<&str> = ["-I", "-c", make, &z, &from].into_iter().chain(parts.iter().map(String::as_str)).collect();
    exec_out("python3", &a, 60_000);
}
/// a white picture with these words in it, in big letters: a page that is drawn
pub fn draw(to: &Path, words: &str, w: u32, h: u32) {
    let s = format!("BT /F1 {} Tf {} {} Td ({}) Tj ET", h * 12 / 100, w / 15, h * 6 / 10, words);
    let objs = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_string(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Contents 5 0 R /Resources << /Font << /F1 3 0 R >> >> >>", w, h),
        format!("<< /Length {} >>\nstream\n{}\nendstream", s.len(), s),
    ];
    let (mut b, mut at) = (String::from("%PDF-1.4\n"), vec![]);
    for (i, o) in objs.iter().enumerate() {
        at.push(b.len());
        b.push_str(&format!("{} 0 obj\n{}\nendobj\n", i + 1, o));
    }
    let x = b.len();
    b.push_str("xref\n0 6\n0000000000 65535 f \n");
    at.iter().for_each(|a| b.push_str(&format!("{:010} 00000 n \n", a)));
    b.push_str(&format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", x));
    let f = to.with_extension("page.pdf");
    let r = std::fs::write(&f, b).map_err(|e| e.to_string()).and_then(|_| crate::media::Pdf::open(&f, 20)).and_then(|p| p.draw(0, [0.0, 0.0, 1.0, 1.0], w.max(h), 20));
    let _ = std::fs::remove_file(&f);
    if let Err(e) = r.and_then(|(p, ..)| crate::media::save_png(&p, to)) {
        println!("    (the test's picture could not be drawn: {})", e);
    }
}

// ---------------------------------------------------------------- a terminal
pub struct Console {
    proc: Mutex<Child>,
    pub pid: u32,
    keys: Arc<Mutex<File>>,
    screen: Arc<Mutex<Screen>>,
}
impl Console {
    pub fn start(exe: &Path, args: &[&str], dir: &Path, env: &[(String, String)], w: usize, h: usize) -> Option<Console> {
        let mut c = Command::new(exe);
        c.args(args).current_dir(dir).env("TERM", "xterm-256color").envs(env.iter().cloned());
        Self::with(c, w, h)
    }
    /// the same with these surroundings and no others
    pub fn only(exe: &Path, args: &[&str], dir: &Path, vars: Vec<(String, String)>, w: usize, h: usize) -> Option<Console> {
        let mut c = Command::new(exe);
        c.args(args).current_dir(dir).env_clear().env("TERM", "xterm-256color").envs(vars);
        Self::with(c, w, h)
    }
    fn with(mut c: Command, w: usize, h: usize) -> Option<Console> {
        let size = libc::winsize { ws_row: h as u16, ws_col: w as u16, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: the kernel's own calls for such a terminal; each end becomes one File, which closes it
        let (or, theirs) = unsafe {
            let m = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC);
            if m < 0 {
                return None;
            }
            let m = File::from_raw_fd(m);
            let mut name = [0 as libc::c_char; 100];
            if libc::grantpt(m.as_raw_fd()) != 0 || libc::unlockpt(m.as_raw_fd()) != 0 || libc::ptsname_r(m.as_raw_fd(), name.as_mut_ptr(), 100) != 0 {
                return None;
            }
            libc::ioctl(m.as_raw_fd(), libc::TIOCSWINSZ, &size);
            let s = libc::open(name.as_ptr(), libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC);
            if s < 0 {
                return None;
            }
            (m, File::from_raw_fd(s))
        };
        c.stdin(Stdio::from(theirs.try_clone().ok()?)).stdout(Stdio::from(theirs.try_clone().ok()?)).stderr(Stdio::from(theirs));
        // SAFETY: two system calls: a session of its own, and this terminal as its own
        unsafe {
            c.pre_exec(|| {
                if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            })
        };
        let p = c.spawn().ok()?;
        drop(c);
        let (keys, screen) = (Arc::new(Mutex::new(or.try_clone().ok()?)), Arc::new(Mutex::new(Screen::new(w, h))));
        let (k, s, mut or) = (keys.clone(), screen.clone(), or);
        std::thread::spawn(move || {
            let mut b = [0u8; 16384];
            while let Ok(n) = or.read(&mut b) {
                if n == 0 {
                    return;
                }
                let say = s.lock().unwrap().hear(&b[..n]);
                if !say.is_empty() {
                    let _ = k.lock().unwrap().write_all(say.as_bytes());
                }
            }
        });
        Some(Console { pid: p.id(), proc: Mutex::new(p), keys, screen })
    }
    pub fn size(&self, w: usize, h: usize) {
        *self.screen.lock().unwrap() = Screen::new(w, h);
        let size = libc::winsize { ws_row: h as u16, ws_col: w as u16, ws_xpixel: 0, ws_ypixel: 0 };
        // SAFETY: a terminal that is open
        unsafe { libc::ioctl(self.keys.lock().unwrap().as_raw_fd(), libc::TIOCSWINSZ, &size) };
    }
    /// the number it ended with, if it does within that time
    pub fn code(&self, ms: u32) -> Option<u32> {
        let end = Instant::now() + Duration::from_millis(ms as u64);
        loop {
            if let Ok(Some(s)) = self.proc.lock().unwrap().try_wait() {
                return Some(s.code().unwrap_or(128 + s.signal().unwrap_or(0)) as u32);
            }
            if Instant::now() >= end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    pub fn keys(&self, t: &str) {
        let _ = self.keys.lock().unwrap().write_all(t.as_bytes());
    }
    pub fn text(&self) -> String {
        self.screen.lock().unwrap().text()
    }
    pub fn until(&self, ms: u64, f: impl Fn(&str) -> bool) -> bool {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            if f(&self.text()) {
                return true;
            }
            if Instant::now() > end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}
impl Drop for Console {
    fn drop(&mut self) {
        if self.code(0).is_none() {
            crate::util::kill_tree(self.pid);
            let _ = self.code(2000);
        }
    }
}
/// a file that would run when it is opened
pub const RUNS: &str = "run.sh";
/// the owner's test command in a made-up project (CHECK). `flags`: a folder outside the project where slow.flag and fail.flag make it slow or red (not in the copies of a gate, q-...)
pub fn put_check(to: &Path, flags: Option<&Path>) {
    use std::os::unix::fs::PermissionsExt;
    let t = flags.map(|f| {
        format!(
            "#!/bin/sh\ncase \"$PWD\" in\n*/q-*) ;;\n*)\n  [ -e '{f}/slow.flag' ] && sleep 40\n  if [ -e '{f}/fail.flag' ]; then echo 'FAILING: 1 of 3 tests'; exit 1; fi ;;\nesac\necho ALL 3 TESTS PASSED\n",
            f = f.display()
        )
    });
    let p = to.join("check.sh");
    std::fs::write(&p, t.unwrap_or("#!/bin/sh\necho ALL TESTS PASSED\n".into())).ok();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).ok();
}
/// a program that is on every PC, to stand in for another one's file
pub const SOME: &str = "/bin/bash";
/// a place as Windows writes it, where a test needs one that nobody has: C:\\a\\b is /c/a/b here
#[cfg(test)]
pub fn placed(p: &str) -> String {
    let t = p.replace('\\', "/");
    match t.split_once(":/") {
        Some((d, rest)) if d.len() == 1 => format!("/{}/{}", d.to_lowercase(), rest).trim_end_matches('/').to_string(),
        _ => t,
    }
}
/// the system's own programs for words in pictures and for films are here
#[cfg(test)]
pub fn reads_all() -> bool {
    let is = |n: &str| Path::new("/usr/bin").join(n).is_file();
    let all = is("tesseract") && is("ffmpeg") && is("pdftotext");
    if !all {
        println!("NOT TRIED: tesseract, ffmpeg or pdftotext is not here");
    }
    all
}
