// A program that a tool of the toolbox starts (pdftotext, Python): always this way, so that a hostile file cannot take the PC
// along. A cleaned environment, no window, a time limit, a memory limit, no programs of its own, and an answer of bounded size.
// Windows ends it with Vabrik (a job object), also after a crash.
// A browser is started the same way for check_page (start_talking), with two more pipes and with processes of its own.
use crate::util::*;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::Path;
use std::fs::File;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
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

/// a job that ends its process when it is dropped
pub(super) struct Job(usize);
impl Job {
    /// `programs`: how many there may be in it, the one that is started counted
    pub(super) fn of(process: std::os::windows::io::RawHandle, memory_mb: usize, programs: u32) -> Option<Job> {
        use windows_sys::Win32::System::JobObjects::*;
        unsafe {
            let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if j.is_null() {
                return None;
            }
            let job = Job(j as usize);
            let mut i: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY | JOB_OBJECT_LIMIT_ACTIVE_PROCESS | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
            i.BasicLimitInformation.ActiveProcessLimit = programs;
            i.ProcessMemoryLimit = memory_mb << 20;
            let ok = SetInformationJobObject(j, JobObjectExtendedLimitInformation, &i as *const _ as *const _, std::mem::size_of_val(&i) as u32) != 0;
            (ok && AssignProcessToJobObject(j, process as *mut _) != 0).then_some(job)
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0 as *mut _);
        }
    }
}

/// a program that runs, with its pipes. It ends when this goes
pub(super) struct Kid {
    pub process: OwnedHandle,
    pub job: Option<Job>,
    pub to: Option<File>,
    pub out: Option<File>,
    pub err: Option<File>,
}
impl Kid {
    /// what it ended with, once it has
    pub fn ended(&self) -> Option<i32> {
        use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
        let mut c = 0u32;
        unsafe { (WaitForSingleObject(self.process.as_raw_handle(), 0) == 0 && GetExitCodeProcess(self.process.as_raw_handle(), &mut c) != 0).then_some(c as i32) }
    }
    /// a file that is open here, as it is called in there
    pub fn give(&self, f: &File) -> Option<usize> {
        use windows_sys::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle};
        let mut h = std::ptr::null_mut();
        let me = unsafe { windows_sys::Win32::System::Threading::GetCurrentProcess() };
        (unsafe { DuplicateHandle(me, f.as_raw_handle(), self.process.as_raw_handle(), &mut h, 0, 0, DUPLICATE_SAME_ACCESS) } != 0).then_some(h as usize)
    }
}
impl Drop for Kid {
    fn drop(&mut self) {
        self.job.take();
        unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(self.process.as_raw_handle(), 3_000) };
    }
}
#[link(name = "ntdll")]
unsafe extern "system" {
    /// lets a program go on that was started standing still (std keeps its thread to itself, so ResumeThread cannot be used)
    fn NtResumeProcess(process: std::os::windows::io::RawHandle) -> i32;
}
/// start `exe` with a cleaned environment, without a window and within its memory. `talks`: something is written to it
fn start(cfg: &Config, exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize, programs: u32) -> Result<Kid, String> {
    let mut c = Command::new(exe);
    apply_clean_env(&mut c, cfg);
    // (Windows' own folder: a program planted in a project's folder is never found first)
    c.args(args).current_dir(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()));
    c.stdin(if talks { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let name = exe.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // (it stands still until it is in its job: a browser starts others at once, and one started before that would have no limits and would
    // not end with it)
    use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};
    let mut child = c.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED).spawn().map_err(|e| format!("{} did not start: {}", name, e))?;
    #[cfg(test)]
    tests::BEFORE.with(|f| f.borrow().as_ref().map(|f| f()));
    let job = Job::of(child.as_raw_handle(), memory_mb, programs);
    let Some(job) = job.filter(|_| unsafe { NtResumeProcess(child.as_raw_handle()) } >= 0) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("{} could not be given its limits, so it was not used.", name));
    };
    let file = |h: Option<OwnedHandle>| h.map(File::from);
    let (to, out, err) = (file(child.stdin.take().map(Into::into)), file(child.stdout.take().map(Into::into)), file(child.stderr.take().map(Into::into)));
    Ok(Kid { process: child.into(), job: Some(job), to, out, err })
}
/// start a program that is talked to over two pipes of its own: `flags` says how it is told of them (its end to read from, its end to write
/// to). What it prints is not kept. Back: the program, our end to write to, our end to read from
pub(super) fn start_talking(cfg: &Config, exe: &Path, args: &[String], flags: impl FnOnce(usize, usize) -> Vec<String>, memory_mb: usize, programs: u32) -> Result<(Kid, File, File), String> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    let pipe = || unsafe {
        let (mut r, mut w) = (std::ptr::null_mut(), std::ptr::null_mut());
        (windows_sys::Win32::System::Pipes::CreatePipe(&mut r, &mut w, std::ptr::null(), 1 << 16) != 0).then(|| (File::from_raw_handle(r), File::from_raw_handle(w)))
    };
    let (Some((its_in, to)), Some((from, its_out))) = (pipe(), pipe()) else { return Err("There are no pipes to talk to it.".into()) };
    for h in [&its_in, &its_out] {
        unsafe { SetHandleInformation(h.as_raw_handle(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) };
    }
    let all: Vec<String> = args.iter().cloned().chain(flags(its_in.as_raw_handle() as usize, its_out.as_raw_handle() as usize)).collect();
    let mut kid = start(cfg, exe, &all.iter().map(OsStr::new).collect::<Vec<_>>(), false, memory_mb, programs)?;
    // (its ends are its own now: with ours closed the pipe ends when it does)
    (kid.out, kid.err) = (None, None);
    Ok((kid, to, from))
}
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
    let end = if end == End::Done && full.load(Ordering::Relaxed) { End::Answer } else { end };
    Ran { code, out, err: String::from_utf8_lossy(&err).trim().to_string(), end }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sys(n: &str) -> std::path::PathBuf {
        Path::new(&std::env::var("SystemRoot").unwrap()).join("System32").join(n)
    }
    fn go(args: &[&str], l: Limits, stop: &dyn Fn() -> bool) -> Ran {
        let cfg = Config::load(&|_| None);
        let a: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        run(&cfg, &sys("cmd.exe"), &a, None, l, stop).unwrap()
    }
    const L: Limits = Limits { secs: 20, memory_mb: 200, out_mb: 1 };
    thread_local! {
        /// what happens between the start of a program and its limits, on the thread of a test
        pub(super) static BEFORE: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    }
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
