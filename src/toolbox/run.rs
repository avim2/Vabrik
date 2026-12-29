// A program that a tool of the toolbox starts (pdftotext, Python): always this way, so that a hostile file cannot take the PC
// along. A cleaned environment, no window, a time limit, a memory limit, no programs of its own, and an answer of bounded size.
// Windows ends it with Vabrik (a job object), also after a crash.
// A browser is started the same way for check_page (start_talking), with two more pipes and with processes of its own.
use crate::util::*;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Limits {
    pub secs: u64,
    pub memory_mb: usize,
    /// how much of its answer is kept; it is ended when it says more
    pub out_mb: usize,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// it ended by itself
    Done,
    Time,
    /// it said more than it may
    Answer,
    /// the owner or the model's program stopped it
    Stopped,
}
#[derive(Debug)]
pub struct Ran {
    /// None when it was ended
    pub code: Option<i32>,
    pub out: Vec<u8>,
    /// what it said about errors, at most 20,000 bytes
    pub err: String,
    pub end: End,
}

pub(super) use crate::os::{Kid, start_talking};
use crate::os::start;
/// run `exe` to its end or to one of its limits. `give` is what it reads (its standard input)
pub fn run(cfg: &Config, exe: &Path, args: &[&OsStr], give: Option<Vec<u8>>, limits: Limits, stop: &dyn Fn() -> bool) -> Result<Ran, String> {
    run_of(cfg, exe, args, give, limits, 1, stop)
}
/// the same for a program that may start others: a test in a process of its own, whose papers are read in another one (apart.rs)
pub(super) fn run_of(cfg: &Config, exe: &Path, args: &[&OsStr], give: Option<Vec<u8>>, limits: Limits, programs: u32, stop: &dyn Fn() -> bool) -> Result<Ran, String> {
    Ok(finish(start(cfg, exe, args, give.is_some(), limits.memory_mb, programs)?, give, limits, stop))
}
/// the same in a closed room (closed.rs): without a network and without the owner's files
pub fn run_closed(exe: &Path, args: &[&OsStr], limits: Limits, stop: &dyn Fn() -> bool) -> Result<Ran, String> {
    Ok(finish(super::closed::start(exe, args, false, limits.memory_mb)?, None, limits, stop))
}
fn finish(mut kid: Kid, give: Option<Vec<u8>>, limits: Limits, stop: &dyn Fn() -> bool) -> Ran {
    let writer = give.zip(kid.to.take()).map(|(b, mut to)| std::thread::spawn(move || { let _ = to.write_all(&b); }));
    let full = Arc::new(AtomicBool::new(false));
    let read = |from: Option<File>, most: usize, full: Option<Arc<AtomicBool>>| {
        let all = Arc::new(Mutex::new(vec![]));
        let to = all.clone();
        let t = std::thread::spawn(move || {
            let mut buf = vec![0u8; 1 << 16];
            let Some(mut from) = from else { return };
            while let Ok(n) = from.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut all = to.lock().unwrap_or_else(|e| e.into_inner());
                let room = most.saturating_sub(all.len());
                all.extend_from_slice(&buf[..n.min(room)]);
                if n > room {
                    match &full {
                        Some(f) => {
                            f.store(true, Ordering::Relaxed);
                            break;
                        }
                        // (what is too much of its errors is read and forgotten, so that it does not wait for a reader)
                        None => continue,
                    }
                }
            }
        });
        (t, all)
    };
    let out = read(kid.out.take(), limits.out_mb << 20, Some(full.clone()));
    let err = read(kid.err.take(), 20_000, None);
    let t0 = Instant::now();
    let mut code = None;
    let end = loop {
        if let Some(c) = kid.ended() {
            code = Some(c);
            break End::Done;
        }
        if full.load(Ordering::Relaxed) {
            break End::Answer;
        }
        if t0.elapsed() > Duration::from_secs(limits.secs) {
            break End::Time;
        }
        if stop() {
            break End::Stopped;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    drop(kid);
    writer.map(|w| w.join());
    // (another program that was started in the same moment can hold an end of the pipe: what there is is there soon all the same)
    let all = |(t, all): (std::thread::JoinHandle<()>, Arc<Mutex<Vec<u8>>>)| {
        let t0 = Instant::now();
        while !t.is_finished() && t0.elapsed().as_secs() < 2 {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::mem::take(&mut *all.lock().unwrap_or_else(|e| e.into_inner()))
    };
    let (out, err) = (all(out), all(err));
    // (it can end by itself in the moment its answer is too long)
    let (end, code) = if end == End::Done && full.load(Ordering::Relaxed) { (End::Answer, None) } else { (end, code) };
    Ran { code, out, err: String::from_utf8_lossy(&err).trim().to_string(), end }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn sys(n: &str) -> std::path::PathBuf {
        if cfg!(windows) { Path::new(&std::env::var("SystemRoot").unwrap()).join("System32").join(n) } else { Path::new("/usr/bin").join(n) }
    }
    fn go(args: &[&str], l: Limits, stop: &dyn Fn() -> bool) -> Ran {
        let cfg = Config::load(&|_| None);
        let a: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        run(&cfg, &sys(if cfg!(windows) { "cmd.exe" } else { "sh" }), &a, None, l, stop).unwrap()
    }
    const L: Limits = Limits { secs: 20, memory_mb: 200, out_mb: 1 };
    thread_local! {
        /// what happens between the start of a program and its limits, on the thread of a test
        pub(crate) static BEFORE: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    }
    #[cfg(windows)] // (Linux puts them on before the program is there: os/linux_room.rs, spawn)
    #[test]
    fn nothing_of_it_runs_before_its_limits_hold() {
        let d = super::super::test_dir("run-still");
        let f = d.join("began.txt");
        let early = std::rc::Rc::new(std::cell::Cell::new(false));
        let (seen, at) = (early.clone(), f.clone());
        BEFORE.with(|b| {
            *b.borrow_mut() = Some(Box::new(move || {
                std::thread::sleep(Duration::from_millis(700));
                seen.set(at.exists());
            }))
        });
        let r = go(&["/d", "/c", &format!("echo x>{}", f.display())], L, &|| false);
        BEFORE.with(|b| *b.borrow_mut() = None);
        assert!(r.code == Some(0) && f.exists() && !early.get(), "{r:?} {}", early.get());
        let _ = std::fs::remove_dir_all(d);
    }
    #[cfg(unix)]
    #[test]
    fn a_program_keeps_to_its_limits() {
        unsafe { std::env::set_var("OD_TEST_API_KEY", "x1") };
        let r = go(&["-c", "echo [$OD_TEST_API_KEY]; pwd"], L, &|| false);
        assert!(r.end == End::Done && r.code == Some(0) && r.out == b"[]\n/\n", "{:?}", r);
        // no programs of its own
        let r = go(&["-c", "/usr/bin/id; echo end"], L, &|| false);
        assert!(!String::from_utf8_lossy(&r.out).contains("uid"), "{:?}", r);
        // it talks without end: ended at 1 MB
        let r = go(&["-c", "while :; do echo 0123456789012345678901234567890123456789012345678901234567890123456789; done"], L, &|| false);
        assert!(r.end == End::Answer && r.out.len() == 1 << 20 && r.code.is_none(), "{:?} {}", r.end, r.out.len());
        // it never ends
        let t0 = Instant::now();
        let r = go(&["-c", "while :; do :; done"], Limits { secs: 1, ..L }, &|| false);
        assert!(r.end == End::Time && t0.elapsed().as_secs() < 20, "{:?} {:?}", r.end, t0.elapsed());
        let t0 = Instant::now();
        let r = go(&["-c", "while :; do :; done"], L, &|| t0.elapsed().as_millis() > 1500);
        assert!(r.end == End::Stopped && t0.elapsed().as_secs() < 20, "{:?} {:?}", r.end, t0.elapsed());
    }
    #[cfg(unix)]
    #[test]
    fn a_program_gets_no_more_memory_than_it_may() {
        let cfg = Config::load(&|_| None);
        let ask = |mb: usize| {
            let a = ["-e", "my $b = 'x' x 600_000_000; print 'got it'"].map(OsStr::new);
            String::from_utf8_lossy(&run(&cfg, &sys("perl"), &a, None, Limits { secs: 60, memory_mb: mb, out_mb: 1 }, &|| false).unwrap().out).trim().to_string()
        };
        assert_eq!((ask(4000).as_str(), ask(400).as_str()), ("got it", ""));
    }
    #[cfg(windows)]
    #[test]
    fn a_program_keeps_to_its_limits() {
        unsafe { std::env::set_var("OD_TEST_API_KEY", "x1") };
        let r = go(&["/d", "/c", "echo [%OD_TEST_API_KEY%]&cd"], L, &|| false);
        let t = String::from_utf8_lossy(&r.out).to_lowercase();
        assert!(r.end == End::Done && r.code == Some(0) && !t.contains("x1") && t.contains("windows"), "{:?} {}", r, t);
        // no programs of its own
        let r = go(&["/d", "/c", "whoami.exe"], L, &|| false);
        assert!(r.out.is_empty() && r.code != Some(0), "{:?}", r);
        // it talks without end: ended at 1 MB
        let r = go(&["/d", "/c", "for /l %i in (1,0,2) do @echo 0123456789012345678901234567890123456789012345678901234567890123456789"], L, &|| false);
        assert!(r.end == End::Answer && r.out.len() == 1 << 20 && r.code.is_none(), "{:?} {}", r.end, r.out.len());
        // it never ends
        let t0 = Instant::now();
        let r = go(&["/d", "/c", "for /l %i in (1,0,2) do @rem"], Limits { secs: 1, ..L }, &|| false);
        assert!(r.end == End::Time && t0.elapsed().as_secs() < 20, "{:?} {:?}", r.end, t0.elapsed()); // (room for a busy PC)
        let t0 = Instant::now();
        let r = go(&["/d", "/c", "for /l %i in (1,0,2) do @rem"], L, &|| t0.elapsed().as_millis() > 1500);
        assert!(r.end == End::Stopped && t0.elapsed().as_secs() < 20, "{:?} {:?}", r.end, t0.elapsed());
    }
    #[cfg(windows)]
    #[test]
    fn a_program_gets_no_more_memory_than_it_may() {
        // (PowerShell itself needs under 200 MB; it asks for 600)
        let cfg = Config::load(&|_| None);
        let ps = sys("WindowsPowerShell\\v1.0\\powershell.exe");
        let ask = |mb: usize| {
            let a = ["-NoProfile", "-NonInteractive", "-Command", "try { $b = New-Object byte[] 600MB; 'got it' } catch { 'refused' }"].map(OsStr::new);
            let r = run(&cfg, &ps, &a, None, Limits { secs: 60, memory_mb: mb, out_mb: 1 }, &|| false).unwrap();
            String::from_utf8_lossy(&r.out).trim().to_string()
        };
        assert_eq!((ask(4000).as_str(), ask(400).as_str()), ("got it", "refused"));
    }
}
