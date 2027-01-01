// How a tool of the toolbox starts a program on Windows (toolbox/run.rs): in a job, and in the closed room (toolbox/closed.rs) in an
// AppContainer as well. linux_room.rs does the same there.
use crate::util::*;
use std::ffi::OsStr;
use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, GetLastError, HANDLE, HANDLE_FLAG_INHERIT, LocalFree, SetHandleInformation};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::Isolation::{CreateAppContainerProfile, DeleteAppContainerProfile, DeriveAppContainerSidFromAppContainerName};
use windows_sys::Win32::Security::{PSID, SECURITY_CAPABILITIES};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

/// a job that ends its process when it is dropped
pub struct Job(usize);
impl Job {
    /// `programs`: how many there may be in it, the one that is started counted
    pub fn of(process: std::os::windows::io::RawHandle, memory_mb: usize, programs: u32) -> Option<Job> {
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

/// all that one program starts, so that it can be ended together, also when the program itself is gone by then
pub struct Pack(Option<usize>, u32);
impl Pack {
    /// (tie_to_app comes first: a job that is empty can be put inside another one, not around it)
    pub fn of(child: &std::process::Child) -> Pack {
        use windows_sys::Win32::System::JobObjects::*;
        // SAFETY: the job is ours, and is closed when this goes
        unsafe {
            let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if !j.is_null() && AssignProcessToJobObject(j, child.as_raw_handle() as *mut _) == 0 {
                CloseHandle(j);
                return Pack(None, child.id());
            }
            Pack((!j.is_null()).then_some(j as usize), child.id())
        }
    }
    pub fn end(&self) {
        kill_tree(self.1);
        if let Some(j) = self.0 {
            // SAFETY: as above
            unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(j as *mut _, 1) };
        }
    }
}
impl Drop for Pack {
    fn drop(&mut self) {
        if let Some(j) = self.0 {
            // SAFETY: closed once
            unsafe { CloseHandle(j as *mut _) };
        }
    }
}

/// a program that runs, with its pipes. It ends when this goes
pub struct Kid {
    pub process: OwnedHandle,
    pub job: Option<Job>,
    pub to: Option<File>,
    pub out: Option<File>,
    pub err: Option<File>,
}
impl Kid {
    /// what it ended with, once it has
    pub fn ended(&self) -> Option<i32> {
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
pub fn start(cfg: &Config, exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize, programs: u32) -> Result<Kid, String> {
    let mut c = Command::new(exe);
    apply_clean_env(&mut c, cfg);
    // (Windows' own folder: a program planted in a project's folder is never found first)
    c.args(args).current_dir(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()));
    c.stdin(if talks { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    let name = exe.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // (it stands still until it is in its job: a browser starts others at once, and one started before that would have no limits and would
    // not end with it)
    let mut child = c.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED).spawn().map_err(|e| format!("{} did not start: {}", name, e))?;
    #[cfg(test)]
    crate::toolbox::run::tests::BEFORE.with(|f| f.borrow().as_ref().map(|f| f()));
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
pub fn start_talking(cfg: &Config, exe: &Path, args: &[String], flags: impl FnOnce(usize, usize) -> Vec<String>, memory_mb: usize, programs: u32) -> Result<(Kid, File, File), String> {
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
/// the other side of `give`: the file, by the number it has in there
pub fn given(handle: usize) -> Option<File> {
    // SAFETY: a file that was opened for this program and given to it, once
    Some(unsafe { File::from_raw_handle(handle as *mut _) })
}

// ---------------------------------------------------------------- the closed room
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
pub fn may_read(p: &Path, below: &str) -> Result<(), String> {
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
pub fn start_closed(exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize, _rooms: &[PathBuf]) -> Result<Kid, String> {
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
