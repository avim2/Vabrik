// A program in a closed room: Windows' AppContainer without any right. It has no network, not even to this PC itself, it opens none of the
// owner's files, and it has what it was started with: pipes, files that are open already (Kid::give), and room() to read in.
// (updates/jail.py does the same for the code of a model that is tried out.) When Windows does not make the room, the program is
// not started: there is no way around it.
use super::run::{Job, Kid};
use crate::util::*;
use std::ffi::OsStr;
use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, GetLastError, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows_sys::Win32::Security::Isolation::{CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows_sys::Win32::Security::{PSID, SECURITY_CAPABILITIES};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

const NAME: &str = "Vabrik.Reader";
const NO: &str = "Windows did not make the closed room in which files are read";

/// the name Windows knows the room by. It is made at the first use, and again when a cleaning program took its folder away
fn sid(anew: bool) -> Result<PSID, String> {
    static ONE: Mutex<usize> = Mutex::new(0);
    let mut one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if *one == 0 || anew {
        let (name, what) = (wide(NAME), wide("Reads files for Vabrik, without any right"));
        let mut p: PSID = std::ptr::null_mut();
        unsafe {
            if anew {
                DeleteAppContainerProfile(name.as_ptr());
            }
            // (as it was called before the app was named Vabrik)
            DeleteAppContainerProfile(wide("OpenDesk.Reader").as_ptr());
            let r = CreateAppContainerProfile(name.as_ptr(), name.as_ptr(), what.as_ptr(), std::ptr::null(), 0, &mut p);
            if r != 0 && DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut p) != 0 || p.is_null() {
                return Err(format!("{} (0x{:08x}).", NO, r));
            }
        }
        *one = p as usize;
    }
    Ok(*one as PSID)
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// the room as Windows writes it in a list of rights
fn who() -> Result<String, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    unsafe {
        let mut s = std::ptr::null_mut();
        if ConvertSidToStringSidW(sid(false)?, &mut s) == 0 {
            return Err(format!("{}.", NO));
        }
        let t = String::from_utf16_lossy(std::slice::from_raw_parts(s, (0..).take_while(|i| *s.add(*i) != 0).count()));
        LocalFree(s as *mut _);
        Ok(t)
    }
}
/// the room may read this, and not write to it
fn may_read(p: &Path, below: &str) -> Result<(), String> {
    let tool = Path::new(&std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())).join("System32").join("icacls.exe");
    exec_out(&tool.to_string_lossy(), &[&p.to_string_lossy(), "/grant", &format!("*{}:{}RX", who()?, below), "/Q"], 30_000);
    Ok(())
}
/// Microsoft's runtime files, which the setup puts beside this program for a PC that has none of its own. In a folder for one account
/// alone the program in the room could not open them, and would not even start there. It may read these three, and nothing else of ours
fn let_in(exe: &Path) {
    static DONE: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if !done.iter().any(|d| d == exe) {
        for f in ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"].map(|f| exe.with_file_name(f)).iter().filter(|f| f.is_file()) {
            let _ = may_read(f, "");
        }
        done.push(exe.into());
    }
}

/// start `exe` in there, within its memory
pub fn start(exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize) -> Result<Kid, String> {
    let_in(exe);
    let mut l = format!("\"{}\"", exe.display());
    args.iter().for_each(|a| l.push_str(&format!(" \"{}\"", a.to_string_lossy())));
    match one(exe, &l, talks, memory_mb, sid(false)?) {
        Err(ERROR_FILE_NOT_FOUND) if exe.is_file() => one(exe, &l, talks, memory_mb, sid(true)?),
        r => r,
    }
    .map_err(|e| format!("{} (error {}).", NO, e))
}
fn one(exe: &Path, line: &str, talks: bool, memory_mb: usize, sid: PSID) -> Result<Kid, u32> {
    unsafe {
        let last = || GetLastError();
        // three pipes, each with an end for the program and one for us
        let mut ends: Vec<(OwnedHandle, OwnedHandle)> = vec![];
        for reads in [true, false, false] {
            let (mut r, mut w): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
            if CreatePipe(&mut r, &mut w, std::ptr::null(), if reads { 0 } else { 1 << 16 }) == 0 {
                return Err(last());
            }
            let (r, w) = (OwnedHandle::from_raw_handle(r), OwnedHandle::from_raw_handle(w));
            let (its, ours) = if reads { (r, w) } else { (w, r) };
            SetHandleInformation(its.as_raw_handle(), HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT);
            ends.push((its, ours));
        }
        let its: Vec<HANDLE> = ends.iter().map(|e| e.0.as_raw_handle()).collect();
        // no right at all, and no handle but these three
        let rights = SECURITY_CAPABILITIES { AppContainerSid: sid, Capabilities: std::ptr::null_mut(), CapabilityCount: 0, Reserved: 0 };
        let mut n = 0usize;
        InitializeProcThreadAttributeList(std::ptr::null_mut(), 2, 0, &mut n);
        let mut room = vec![0u64; n / 8 + 1];
        let list = room.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
        if InitializeProcThreadAttributeList(list, 2, 0, &mut n) == 0
            || UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize, &rights as *const _ as *const _, std::mem::size_of_val(&rights), std::ptr::null_mut(), std::ptr::null()) == 0
            || UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, its.as_ptr() as *const _, std::mem::size_of_val(&its[..]), std::ptr::null_mut(), std::ptr::null()) == 0
        {
            return Err(last());
        }
        let mut si: STARTUPINFOEXW = std::mem::zeroed();
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        (si.StartupInfo.hStdInput, si.StartupInfo.hStdOutput, si.StartupInfo.hStdError) = (its[0], its[1], its[2]);
        si.lpAttributeList = list;
        // nothing of the owner's surroundings, only what Windows itself needs
        let get = |k: &str, or: &str| std::env::var(k).unwrap_or_else(|_| or.into());
        let root = get("SystemRoot", "C:\\Windows");
        // (LOCALAPPDATA: Windows asks for it and puts the room's own folder in its place)
        let env: String = [("LOCALAPPDATA", get("LOCALAPPDATA", "")), ("NUMBER_OF_PROCESSORS", get("NUMBER_OF_PROCESSORS", "1")), ("ProgramData", get("ProgramData", "C:\\ProgramData")), ("SystemDrive", get("SystemDrive", "C:")), ("SystemRoot", root.clone()), ("windir", root.clone())].iter().map(|(k, v)| format!("{}={}\0", k, v)).collect();
        let (app, mut line, env, at) = (wide(&exe.to_string_lossy()), wide(line), wide(&env), wide(&root));
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
        // (it does nothing before it is in its job)
        let how = CREATE_SUSPENDED | windows_sys::Win32::System::Threading::CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT;
        let ok = CreateProcessW(app.as_ptr(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 1, how, env.as_ptr() as *const _, at.as_ptr(), &si as *const _ as *const STARTUPINFOW, &mut pi) != 0;
        let e = last();
        DeleteProcThreadAttributeList(list);
        if !ok {
            return Err(e);
        }
        let process = OwnedHandle::from_raw_handle(pi.hProcess);
        let job = Job::of(pi.hProcess, memory_mb, 1);
        let e = last();
        if job.is_none() {
            TerminateProcess(pi.hProcess, 1);
        } else {
            ResumeThread(pi.hThread);
        }
        CloseHandle(pi.hThread);
        let mut ours = ends.into_iter().map(|e| File::from(e.1));
        let (to, out, err) = (ours.next().filter(|_| talks), ours.next(), ours.next());
        job.map(|job| Kid { process, job: Some(job), to, out, err }).ok_or(e)
    }
}

/// a folder the program in there may read, and not write to: <state>\apart
fn room(cfg: &Config) -> Result<PathBuf, String> {
    let d = cfg.state_dir.join("apart");
    static DONE: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if !done.contains(&d) || !d.is_dir() {
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        may_read(&d, "(OI)(CI)")?;
        // (what a crash left behind)
        let old = |f: &std::fs::DirEntry| f.metadata().is_ok_and(|m| m.is_file() && m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 3_600)));
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten().filter(old) {
            let _ = std::fs::remove_file(f.path());
        }
        done.push(d.clone());
    }
    Ok(d)
}
/// a program and what lies beside it, where it can be started in there
pub fn program(cfg: &Config, from: &Path, files: &[&str]) -> Result<PathBuf, String> {
    let d = room(cfg)?.join("bin");
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    for f in files {
        let is = |p: PathBuf| std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
        if is(from.join(f)).is_none() || is(from.join(f)) != is(d.join(f)) {
            std::fs::copy(from.join(f), d.join(f)).map_err(|e| format!("{}: {}", f, e))?;
        }
    }
    Ok(d.join(files[0]))
}
/// a copy of a file for a program in there that opens it by its place; it goes when this does
pub struct Copy(pub PathBuf);
impl Copy {
    pub fn of(cfg: &Config, p: &Path) -> Result<Copy, String> {
        let c = Copy(room(cfg)?.join(format!("{}.tmp", rand_hex(8))));
        let no = |e: std::io::Error| e.to_string();
        // (its words only: no marks, no rights of the file it comes from)
        std::io::copy(&mut super::opened::the(p).map_err(no)?, &mut File::create(&c.0).map_err(no)?).map_err(no)?;
        Ok(c)
    }
}
impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::run::{Limits, run, run_closed};
    use super::*;
    const L: Limits = Limits { secs: 20, memory_mb: 200, out_mb: 1 };
    fn sys(n: &str) -> PathBuf {
        Path::new(&std::env::var("SystemRoot").unwrap()).join("System32").join(n)
    }
    /// what is started in there (pdftotext) reaches no door of this PC; the same program from outside does
    #[test]
    fn no_network() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        door.set_nonblocking(true).unwrap();
        let to = format!("http://{}/", door.local_addr().unwrap());
        let a = ["-s", "-m", "2", &to].map(OsStr::new);
        let r = run_closed(&sys("curl.exe"), &a, L, &|| false).unwrap();
        assert!(r.code.is_some_and(|c| c != 0) && door.accept().is_err(), "{:?}", r);
        run(&Config::load(&|_| None), &sys("curl.exe"), &a, None, L, &|| false).unwrap();
        assert!(door.accept().is_ok());
    }
    /// it reads what lies in its room and nothing beside it, and writes to neither
    #[test]
    fn only_its_room() {
        let d = std::env::temp_dir().join(format!("od_closed_{}", rand_hex(4)));
        let mut c = Config::load(&|_| None);
        c.state_dir = d.join("state");
        std::fs::create_dir_all(&c.state_dir).unwrap();
        std::fs::write(d.join("a.txt"), "seven apples\n").unwrap();
        let find = |p: &Path| String::from_utf8_lossy(&run_closed(&sys("findstr.exe"), &[OsStr::new("apples"), p.as_os_str()], L, &|| false).unwrap().out).trim().to_string();
        let copy = Copy::of(&c, &d.join("a.txt")).unwrap();
        assert_eq!((find(&copy.0).as_str(), find(&d.join("a.txt")).as_str()), ("seven apples", ""));
        let (from, new) = (format!("file:///{}", copy.0.to_string_lossy().replace('\\', "/").replace(' ', "%20")), copy.0.with_extension("new"));
        let a = [OsStr::new("-s"), OsStr::new("-o"), new.as_os_str(), OsStr::new(&from)];
        run_closed(&sys("curl.exe"), &a, L, &|| false).unwrap();
        assert!(!new.exists());
        run(&c, &sys("curl.exe"), &a, None, L, &|| false).unwrap();
        assert!(new.exists());
        let kept = copy.0.clone();
        drop(copy);
        assert!(!kept.exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
