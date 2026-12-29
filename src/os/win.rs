// What Vabrik asks of Windows. The same functions are there for Linux (linux.rs); nothing else in the program calls the system for these.
use crate::util::{LocalTime, hidden};
use std::collections::HashSet;
use std::ffi::c_void;
use std::fs::File;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{FILETIME, HANDLE, UNICODE_STRING};
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};

pub const PATH_SEP: char = ';';
/// what a program's file is called
pub const EXE: &str = ".exe";
/// where the system keeps its fonts
pub const FONTS: &str = r"C:\Windows\Fonts";

/// no window opens for it; `low`: whatever else runs on this PC goes first
pub fn quiet(cmd: &mut Command, low: bool) -> &mut Command {
    use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, IDLE_PRIORITY_CLASS};
    cmd.creation_flags(CREATE_NO_WINDOW | if low { IDLE_PRIORITY_CLASS } else { 0 })
}
/// the lists of places for programs that Windows has now (for all accounts, for this one)
pub fn path_lists() -> Vec<String> {
    let now = [(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"), (HKEY_CURRENT_USER, "Environment")];
    now.iter().map(|(root, key)| reg_text(*root, key, "Path").unwrap_or_default()).collect()
}
struct Open(HANDLE);
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}
/// a text of the registry, with the variables in it filled in (read only)
pub fn reg_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (w(key), w(name));
    let mut buf = vec![0u16; 32768];
    let mut n = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut n) };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).min(buf.len())]).trim_end_matches('\0').to_string())
}

/// the memory in use on the graphics card by all programs together, in bytes (the card that uses most). None: Windows does not say.
/// (Vulkan's own number does not count what other programs hold)
pub fn card_memory_used() -> Option<u64> {
    on_card("Adapter", |_| true)?.into_iter().max()
}
/// what this program itself holds there
pub fn card_memory_own() -> Option<u64> {
    let me = format!("pid_{}_", std::process::id());
    on_card("Process", |n| n.starts_with(&me)).map(|l| l.into_iter().sum())
}
/// Windows' counters of the cards' own memory, of each `what` ("Adapter", "Process") whose name is wanted
fn on_card(what: &str, wanted: impl Fn(&str) -> bool) -> Option<Vec<u64>> {
    use windows_sys::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_MORE_DATA,
    };
    let path: Vec<u16> = format!("\\GPU {} Memory(*)\\Dedicated Usage\0", what).encode_utf16().collect();
    let mut all = None;
    unsafe {
        let mut q = std::mem::zeroed();
        if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
            return None;
        }
        let mut c = std::mem::zeroed();
        let (mut size, mut n) = (0u32, 0u32);
        if PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut c) == 0 && PdhCollectQueryData(q) == 0 && PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut size, &mut n, std::ptr::null_mut()) == PDH_MORE_DATA {
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut size, &mut n, items) == 0 {
                let name = |i: &PDH_FMT_COUNTERVALUE_ITEM_W| String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, (0..).take_while(|n| *i.szName.add(*n) != 0).count()));
                all = Some(std::slice::from_raw_parts(items, n as usize).iter().filter(|i| wanted(&name(i))).map(|i| i.FmtValue.Anonymous.largeValue.max(0) as u64).collect());
            }
        }
        PdhCloseQuery(q);
    }
    all
}

/// taskkill /PID <pid> /T /F (only ever called for processes this app started)
pub fn kill_tree(pid: u32) {
    // 0 = no local process (a role on another PC, nodes.rs)
    if pid == 0 {
        return;
    }
    let _ = hidden(Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// (on Windows a folder has the rights of the one it lies in)
pub fn only_mine(_dir: &Path) {}
/// (a service of Vabrik's own is on Linux only: boxpc.rs)
pub fn goes_on(_exe: &Path) -> Result<(), String> {
    Ok(())
}
pub fn becomes(_c: &mut std::process::Command) -> std::io::Error {
    std::io::ErrorKind::Unsupported.into()
}
/// (the setup without a window is on Linux only: wordsetup.rs)
pub fn own_word(_at: &Path, _dir: &Path) -> Result<(), String> {
    Err(String::new())
}
/// (a PC with Windows has one)
pub fn no_screen() -> bool {
    false
}
/// what this PC is called
pub fn pc_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}
/// this PC's own IPv4 addresses, as ipconfig tells them
pub fn addrs() -> Vec<String> {
    let mut v: Vec<String> = vec![];
    for l in crate::util::exec_out("ipconfig", &[], 10000).lines().filter(|l| l.contains("IPv4")) {
        let a = l.split_once(':').map_or("", |x| x.1).trim().trim_end_matches("(Preferred)").trim().to_string();
        if a.parse::<std::net::Ipv4Addr>().is_ok() && !v.contains(&a) {
            v.push(a);
        }
    }
    v
}
/// (a PC without a screen is a Linux PC: boxpc.rs)
pub fn at_terminal(_pid: u32) -> bool {
    false
}
/// (Windows ends a program without asking it)
pub fn told_to_end(_on: bool) -> &'static std::sync::atomic::AtomicBool {
    static NEVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    &NEVER
}
/// every program that runs now: its number and the name of its file (no window, no other program is started for it)
pub fn programs() -> Vec<(u32, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut v = vec![];
    // SAFETY: the record is plain numbers with its size filled in, and the handle is closed once
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return v;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(all, &mut e) != 0;
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            v.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            more = Process32NextW(all, &mut e) != 0;
        }
        CloseHandle(all);
    }
    v
}
fn ms_to_systemtime(ms: u64) -> windows_sys::Win32::Foundation::SYSTEMTIME {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::FileTimeToSystemTime;
    let ticks = (ms + 11_644_473_600_000) * 10_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { FileTimeToSystemTime(&ft, &mut st) };
    st
}

pub fn local_time(ms: u64) -> LocalTime {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let utc = ms_to_systemtime(ms);
    let mut lt: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut lt) };
    let s = if ok != 0 { lt } else { utc };
    LocalTime { year: s.wYear, month: s.wMonth, day: s.wDay, hour: s.wHour, minute: s.wMinute, second: s.wSecond }
}

/// year, month, day, hour, minute, second, thousandths, in world time
pub fn utc(ms: u64) -> (u16, u16, u16, u16, u16, u16, u16) {
    let s = ms_to_systemtime(ms);
    (s.wYear, s.wMonth, s.wDay, s.wHour, s.wMinute, s.wSecond, s.wMilliseconds)
}

// ---------------------------------------------------------------- children end with the app
static JOB: OnceLock<usize> = OnceLock::new();
/// Puts a process this app started into a job that Windows closes with the app, so a crash (or End task) never leaves a
/// model server behind holding the video memory. The process's own children join it.
pub fn tie_to_app(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};
    let job = *JOB.get_or_init(|| unsafe {
        let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if j.is_null() {
            return 0;
        }
        let mut i: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(j, JobObjectExtendedLimitInformation, &i as *const _ as *const _, std::mem::size_of_val(&i) as u32);
        if ok == 0 { 0 } else { j as usize }
    });
    if job == 0 || pid == 0 {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = AssignProcessToJobObject(job as *mut _, h);
        CloseHandle(h);
        ok != 0
    }
}

/// is that process one of those this app started for a model (tie_to_app), or below one?
pub fn in_app(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let job = JOB.get().copied().unwrap_or(0);
    if job == 0 {
        return false;
    }
    // SAFETY: the job lives as long as the app; the handle is closed once
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let mut is = 0;
        // (one that cannot be looked at is none of ours to serve)
        let ok = !h.is_null() && IsProcessInJob(h, job as *mut _, &mut is) != 0;
        if !h.is_null() {
            CloseHandle(h);
        }
        !ok || is != 0
    }
}

/// a file that no other program can open as long as this one has it
pub fn open_alone(p: &Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(p)
}

/// every program that runs now, with the one that started it
pub fn tree() -> Vec<(u32, u32)> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut out = vec![];
    unsafe {
        let s = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if s == INVALID_HANDLE_VALUE {
            return out;
        }
        let s = Open(s);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(s.0, &mut e) != 0;
        while ok {
            out.push((e.th32ProcessID, e.th32ParentProcessID));
            ok = Process32NextW(s.0, &mut e) != 0;
        }
    }
    out
}
/// the file a running program was started from; None: it cannot be told (another account's, Windows' own)
pub fn place_of(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
    let (mut b, mut n) = ([0u16; 1024], 1024u32);
    // SAFETY: the buffer is as long as `n` says, and the handle is closed once
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n) != 0;
        CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
}
/// Show in Explorer: explorer.exe with the raw argument /select,"<path>"
pub fn reveal_cmdline(p: &Path) -> (String, String) {
    ("explorer.exe".into(), format!("/select,\"{}\"", p.display()))
}
pub fn reveal(p: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let (exe, arg) = reveal_cmdline(p);
    std::process::Command::new(exe).raw_arg(arg).spawn().map(|_| ()).map_err(|e| e.to_string())
}
/// open a file, a page or a program as somebody does who double-clicks it
pub fn shell(verb: &str, file: &str, words: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (v, f, a) = (w(verb), w(file), w(words));
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), v.as_ptr(), f.as_ptr(), if words.is_empty() { std::ptr::null() } else { a.as_ptr() }, std::ptr::null(), 1) };
    if (r as isize) <= 32 {
        return Err(format!("Windows could not open the file (code {}).", r as isize));
    }
    Ok(())
}
/// start a program in a window of its own, with its words
pub fn in_window(file: &str, words: &str) -> Result<(), String> {
    shell("open", file, words)
}

fn known(what: &windows_sys::core::GUID) -> Option<PathBuf> {
    #[link(name = "ole32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn CoTaskMemFree(p: *const std::ffi::c_void);
    }
    let mut p: *mut u16 = std::ptr::null_mut();
    let r = unsafe { windows_sys::Win32::UI::Shell::SHGetKnownFolderPath(what, 0, std::ptr::null_mut(), &mut p) };
    let d = (r == 0 && !p.is_null()).then(|| unsafe {
        let n = (0..).take_while(|i| *p.add(*i) != 0).count();
        PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
    });
    unsafe { CoTaskMemFree(p.cast()) };
    d.filter(|d| d.is_absolute())
}
pub fn documents() -> Option<PathBuf> {
    known(&windows_sys::Win32::UI::Shell::FOLDERID_Documents)
}
pub fn downloads() -> Option<PathBuf> {
    known(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads)
}

/// a command as the owner typed it. /S: cmd strips the outer quotes and runs the rest exactly so
pub fn typed(cmd: &str) -> Command {
    let mut c = Command::new("cmd");
    c.args(["/D", "/S", "/C"]).raw_arg(format!("\"{}\"", cmd));
    c
}

/// what Windows calls the graphics cards of this PC
pub fn cards() -> Vec<String> {
    let at = |i: u32| format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{:04}", i);
    (0..32).filter_map(|i| reg_text(HKEY_LOCAL_MACHINE, &at(i), "DriverDesc")).collect()
}

/// fixed drives and their free bytes, the roomiest first
pub fn drives() -> Vec<(String, u64)> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    let mut v: Vec<(String, u64)> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|d| {
            let w: Vec<u16> = d.encode_utf16().chain([0]).collect();
            unsafe { GetDriveTypeW(w.as_ptr()) == 3 }
        })
        .filter_map(|d| free(Path::new(&d)).map(|f| (d, f)))
        .collect();
    v.sort_by_key(|d| std::cmp::Reverse(d.1));
    v
}

pub fn free(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let at = dir.ancestors().find(|p| p.is_dir())?;
    let w: Vec<u16> = at.as_os_str().encode_wide().chain([0]).collect();
    let mut n = 0u64;
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(n)
}

// ---------------------------------------------------------------- the door for a terminal (ask.rs)
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// one more end of the pipe, for this account alone and for no other computer
fn pipe(name: &str, first: bool) -> std::io::Result<File> {
    use windows_sys::Win32::Foundation::{INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::{CreateNamedPipeW, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT};
    let me = crate::rights::me().ok_or_else(|| std::io::Error::other("Windows did not say which account this is"))?;
    // SAFETY: the texts end with a zero and live through the calls; the descriptor is freed once; the handle goes to its File
    unsafe {
        let mut sd = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(&format!("D:P(A;;GA;;;{})", me)).as_ptr(), 1, &mut sd, std::ptr::null_mut()) == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let open = PIPE_ACCESS_DUPLEX | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 };
        let h = CreateNamedPipeW(wide(name).as_ptr(), open, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 65536, 65536, 0, &sa);
        let why = std::io::Error::last_os_error();
        LocalFree(sd);
        if h == INVALID_HANDLE_VALUE { Err(why) } else { Ok(File::from_raw_handle(h as _)) }
    }
}
/// the other side of it
pub fn to_door(name: &str) -> std::io::Result<File> {
    File::options().read(true).write(true).open(name)
}
/// where terminals come in, one after the other
pub struct Door {
    name: String,
    f: File,
}
impl Door {
    pub fn new(name: &str) -> std::io::Result<Door> {
        Ok(Door { name: name.into(), f: pipe(name, true)? })
    }
    /// waits for the next one: its line to and fro, and the number of its program. None: nobody came after all, or `over`
    pub fn next(&mut self, over: &dyn Fn() -> bool) -> Option<(File, u32)> {
        // SAFETY: an open pipe, asked from this thread alone
        let came = unsafe { windows_sys::Win32::System::Pipes::ConnectNamedPipe(self.f.as_raw_handle() as _, std::ptr::null_mut()) } != 0
            || std::io::Error::last_os_error().raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_PIPE_CONNECTED as i32);
        if over() {
            return None;
        }
        // (the next end is there before this one is served: the name never goes away in between)
        let next = loop {
            match pipe(&self.name, false) {
                Ok(n) => break n,
                Err(_) if over() => return None,
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(500)),
            }
        };
        let now = std::mem::replace(&mut self.f, next);
        let mut pid = 0u32;
        // SAFETY: an open pipe with somebody at its other end, and a number for the answer
        came.then(|| unsafe { windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId(now.as_raw_handle() as _, &mut pid) })?;
        Some((now, pid))
    }
}

// ---------------------------------------------------------------- open files
/// where an open file really lies, asked of the file itself
pub fn place(f: &File) -> std::io::Result<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut b = vec![0u16; 1024];
    loop {
        // SAFETY: the handle is open as long as `f` is, and the length is that of the buffer
        let n = unsafe { GetFinalPathNameByHandleW(f.as_raw_handle(), b.as_mut_ptr(), b.len() as u32, 0) } as usize;
        match n {
            0 => return Err(std::io::Error::last_os_error()),
            n if n < b.len() => return Ok(crate::util::short_form(PathBuf::from(String::from_utf16_lossy(&b[..n])))),
            n => b.resize(n + 1, 0),
        }
    }
}
/// the place of it for another program: its own (while it is open here nobody renames it)
pub fn held_at(p: &Path, _: Option<&File>) -> PathBuf {
    p.to_path_buf()
}
/// for reading; as long as it is open nobody renames or deletes it, nor a folder on the way
pub fn open_held(p: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const READ_AND_WRITE: u32 = 3;
    File::options().read(true).share_mode(READ_AND_WRITE).open(p)
}
/// ... and nobody changes it either
pub fn open_firm(p: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options().read(true).share_mode(1).open(p)
}
pub fn read_at(f: &File, b: &mut [u8], at: u64) -> std::io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, b, at)
}

// ---------------------------------------------------------------- what a program does (far.rs)
#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtQueryInformationProcess(p: HANDLE, what: i32, out: *mut c_void, len: u32, got: *mut u32) -> i32;
}
#[link(name = "iphlpapi", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetExtendedTcpTable(t: *mut c_void, size: *mut u32, order: i32, family: u32, class: i32, r: u32) -> u32;
}


/// when a program that starts now begins, in Windows' own count
pub fn begins() -> u64 {
    let mut t = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut t) };
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

fn asked(pid: u32) -> Option<Open> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    (!h.is_null()).then_some(Open(h))
}
/// when it began, what it read and what it wrote, in bytes
pub fn counted(pid: u32) -> Option<(u64, u64, u64)> {
    use windows_sys::Win32::System::Threading::{GetProcessIoCounters, GetProcessTimes, IO_COUNTERS};
    let h = asked(pid)?;
    unsafe {
        let (mut a, mut z): (FILETIME, FILETIME) = std::mem::zeroed();
        let (mut k, mut u) = (z, z);
        let mut io: IO_COUNTERS = std::mem::zeroed();
        if GetProcessTimes(h.0, &mut a, &mut z, &mut k, &mut u) == 0 || GetProcessIoCounters(h.0, &mut io) == 0 {
            return None;
        }
        Some(((a.dwHighDateTime as u64) << 32 | a.dwLowDateTime as u64, io.ReadTransferCount, io.WriteTransferCount))
    }
}
pub fn command_line(pid: u32) -> String {
    asked(pid).map(|h| line_of(h.0)).unwrap_or_default()
}
fn line_of(h: HANDLE) -> String {
    unsafe {
        let mut n = 0u32;
        NtQueryInformationProcess(h, 60, std::ptr::null_mut(), 0, &mut n);
        if n == 0 || n > 1 << 20 {
            return String::new();
        }
        let mut b = vec![0u64; (n as usize).div_ceil(8) + 1];
        if NtQueryInformationProcess(h, 60, b.as_mut_ptr() as *mut c_void, n, &mut n) != 0 {
            return String::new();
        }
        let u = &*(b.as_ptr() as *const UNICODE_STRING);
        if u.Buffer.is_null() {
            return String::new();
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(u.Buffer, u.Length as usize / 2))
    }
}
/// the programs that have a connection to a web server just now
pub fn on_the_web() -> HashSet<u32> {
    let mut out = HashSet::new();
    // (family, bytes of a row, where in it are: state, the other side's address, its port, the program; in 32-bit steps)
    for (family, row, state, addr, port, pid) in [(2u32, 6usize, 0usize, 3usize, 4usize, 5usize), (23, 14, 12, 6, 11, 13)] {
        let mut n = 0u32;
        unsafe { GetExtendedTcpTable(std::ptr::null_mut(), &mut n, 0, family, 4, 0) };
        let mut b = vec![0u32; n as usize / 4 + 1024];
        n = (b.len() * 4) as u32;
        if unsafe { GetExtendedTcpTable(b.as_mut_ptr() as *mut c_void, &mut n, 0, family, 4, 0) } != 0 {
            continue;
        }
        let rows = b[0] as usize;
        for r in b[1..].chunks_exact(row).take(rows) {
            let p = (r[port] as u16).swap_bytes();
            let here = if family == 2 { r[addr] & 0xff == 127 } else { r[addr..addr + 4] == [0, 0, 0, 1u32.swap_bytes()] };
            if r[state] == 5 && matches!(p, 443 | 80) && !here {
                out.insert(r[pid]);
            }
        }
    }
    out
}


/// is it a program that a press could start, whatever its name is?
pub fn may_be_started(_p: &Path) -> bool {
    // (Windows goes by the name alone: projects.rs, runnable)
    false
}
/// this file is a program that its owner may start (on Windows its name says so)
pub fn may_run(_p: &Path) -> std::io::Result<()> {
    Ok(())
}
/// a path with this system's own strokes in it
pub fn native(p: &str) -> String {
    p.replace('/', "\\")
}
/// a place inside Vabrik's folder, as this source writes it ("app\\state")
pub fn rel(p: &str) -> PathBuf {
    PathBuf::from(p)
}
/// Node beside this Vabrik
pub fn node_in(llm: &Path) -> PathBuf {
    llm.join("runtime").join("node").join("node.exe")
}
/// Git beside it
pub fn git_in(llm: &Path) -> PathBuf {
    llm.join("runtime").join("git").join("cmd").join("git.exe")
}

// ---------------------------------------------------------------- the browser for pages (pagewin.rs)
/// Edge, else Chrome, from where they install themselves or where Windows has them registered; never searched for by name
pub fn find_browser() -> Option<PathBuf> {
    let known = |vars: &[&str], rest: &str| vars.iter().filter_map(|v| std::env::var_os(v)).map(|d| PathBuf::from(d).join(rest)).find(|p| usable(p));
    known(&["ProgramFiles(x86)", "ProgramFiles"], r"Microsoft\Edge\Application\msedge.exe")
        .or_else(|| registered("msedge.exe"))
        .or_else(|| known(&["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"], r"Google\Chrome\Application\chrome.exe"))
        .or_else(|| registered("chrome.exe"))
}
fn usable(p: &Path) -> bool {
    p.is_absolute() && !crate::util::off_pc(p) && p.is_file()
}
/// the program's place in Windows' App Paths list (read only)
fn registered(exe: &str) -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let key: Vec<u16> = format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", exe).encode_utf16().chain([0]).collect();
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|root| {
        let mut buf = [0u16; 1024];
        let mut n = std::mem::size_of_val(&buf) as u32;
        let r = unsafe { RegGetValueW(root, key.as_ptr(), std::ptr::null(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut n) };
        if r != 0 {
            return None;
        }
        let s = String::from_utf16_lossy(&buf[..(n as usize / 2).min(buf.len())]);
        let p = PathBuf::from(s.trim_end_matches('\0').trim_matches('"'));
        (p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(exe)) && usable(&p)).then_some(p)
    })
}


// ---------------------------------------------------------------- memory, and is anybody there?
#[repr(C)]
struct MemStatus {
    len: u32,
    load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page: u64,
    avail_page: u64,
    total_virt: u64,
    avail_virt: u64,
    avail_ext: u64,
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(p: *mut MemStatus) -> i32;
}
/// free physical RAM in bytes
pub fn free_ram() -> Option<u64> {
    let mut m = MemStatus { len: std::mem::size_of::<MemStatus>() as u32, load: 0, total_phys: 0, avail_phys: 0, total_page: 0, avail_page: 0, total_virt: 0, avail_virt: 0, avail_ext: 0 };
    let ok = unsafe { GlobalMemoryStatusEx(&mut m) };
    if ok != 0 { Some(m.avail_phys) } else { None }
}

/// memory in use by all programs together, in bytes
pub fn used_ram() -> Option<u64> {
    let mut m = MemStatus { len: std::mem::size_of::<MemStatus>() as u32, load: 0, total_phys: 0, avail_phys: 0, total_page: 0, avail_page: 0, total_virt: 0, avail_virt: 0, avail_ext: 0 };
    let ok = unsafe { GlobalMemoryStatusEx(&mut m) };
    (ok != 0).then(|| m.total_phys.saturating_sub(m.avail_phys))
}

#[repr(C)]
struct LastInput {
    size: u32,
    time: u32,
}
#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetLastInputInfo(p: *mut LastInput) -> i32;
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetTickCount() -> u32;
}
/// how long nobody has touched this PC's mouse or keyboard
pub fn idle_ms() -> u64 {
    let mut l = LastInput { size: 8, time: 0 };
    unsafe { if GetLastInputInfo(&mut l) == 0 { 0 } else { GetTickCount().wrapping_sub(l.time) as u64 } }
}

/// is there a driver for the graphics card with Vulkan?
pub fn has_vulkan() -> bool {
    let vk: Vec<u16> = "vulkan-1.dll\0".encode_utf16().collect();
    !unsafe { windows_sys::Win32::System::LibraryLoader::LoadLibraryW(vk.as_ptr()) }.is_null()
}

// ---------------------------------------------------------------- letters
/// the letters a form or a joined pair stands for, as Windows knows them
pub fn plain(c: char) -> String {
    use windows_sys::Win32::Globalization::{NormalizationKC, NormalizeString};
    let (mut a, mut b) = ([0u16; 2], [0u16; 64]);
    let a = c.encode_utf16(&mut a);
    let n = unsafe { NormalizeString(NormalizationKC, a.as_ptr(), a.len() as i32, b.as_mut_ptr(), b.len() as i32) };
    if n > 0 { String::from_utf16_lossy(&b[..n as usize]).trim().to_string() } else { c.to_string() }
}

/// text in one of Windows' alphabets, by its number
pub fn letters(b: &[u8], page: u32) -> Option<String> {
    use windows_sys::Win32::Globalization::MultiByteToWideChar;
    unsafe {
        let n = MultiByteToWideChar(page, 0, b.as_ptr(), b.len() as i32, std::ptr::null_mut(), 0);
        if n <= 0 {
            return None;
        }
        let mut w = vec![0u16; n as usize];
        MultiByteToWideChar(page, 0, b.as_ptr(), b.len() as i32, w.as_mut_ptr(), n);
        Some(String::from_utf16_lossy(&w))
    }
}

// ---------------------------------------------------------------- files, and what else is asked
/// another program has it open
pub const BUSY: i32 = 32;
/// a file that says "one at a time": it is there as long as this is, and nobody else gets it meanwhile (BUSY)
pub fn alone(p: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    // (FILE_FLAG_DELETE_ON_CLOSE)
    File::options().write(true).create(true).truncate(true).share_mode(0).custom_flags(0x0400_0000).open(p)
}
/// to be looked at once more and written, and nobody else has it meanwhile
pub fn open_to_change(p: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options().read(true).write(true).share_mode(0).open(p)
}
/// a folder itself, to give it another time
#[cfg(test)]
pub fn open_folder(p: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    File::options().write(true).custom_flags(0x0200_0000).open(p)
}
/// may things move on this screen? (Settings, Accessibility, Visual effects)
pub fn moves() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW};
    let mut on: i32 = 1;
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&mut on as *mut i32).cast(), 0) };
    ok == 0 || on != 0
}
/// this program ends now. Not the usual way out (main.rs says why)
pub fn end(code: i32) -> ! {
    unsafe {
        windows_sys::Win32::System::Threading::TerminateProcess(windows_sys::Win32::System::Threading::GetCurrentProcess(), code as u32);
    }
    std::process::exit(code)
}
pub fn attach_console() {
    // a GUI-subsystem exe has no console; borrow the parent's so --selftest can print (pipes work without this)
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
    }
}
/// "<MB on the graphics card> <MB of memory>" of a running model
pub fn weighs(pid: u32) -> String {
    let ps = format!(
        "$v=0; try{{$v=[int](((Get-Counter '\\GPU Adapter Memory(*)\\Dedicated Usage' -ErrorAction Stop).CounterSamples | Measure-Object CookedValue -Maximum).Maximum/1MB)}}catch{{}}; $p=Get-Process -Id {} -ErrorAction SilentlyContinue; $r=0; if($p){{$r=[int]($p.WorkingSet64/1MB)}}; \"$v $r\"",
        pid
    );
    crate::util::exec_out("powershell", &["-NoProfile", "-Command", &ps], 30000)
}

// ---------------------------------------------------------------- sleep
#[repr(C)]
struct NotifyParams {
    callback: Option<unsafe extern "system" fn(*const std::ffi::c_void, u32, *const std::ffi::c_void) -> u32>,
    context: *mut std::ffi::c_void,
}

#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn SetThreadExecutionState(flags: u32) -> u32;
}
#[link(name = "powrprof", kind = "raw-dylib")]
unsafe extern "system" {
    fn PowerRegisterSuspendResumeNotification(flags: u32, recipient: *mut std::ffi::c_void, handle: *mut *mut std::ffi::c_void) -> u32;
}
static SLEEP: std::sync::OnceLock<fn(&'static str)> = std::sync::OnceLock::new();
unsafe extern "system" fn power_cb(_ctx: *const c_void, typ: u32, _setting: *const c_void) -> u32 {
    // PBT_APMSUSPEND; PBT_APMRESUMESUSPEND, PBT_APMRESUMEAUTOMATIC
    let ev = match typ { 4 => "suspend", 7 | 0x12 => "resume", _ => return 0 };
    if let Some(f) = SLEEP.get() {
        f(ev);
    }
    0
}
/// `f` hears when this PC goes to sleep ("suspend") and when it is back ("resume"). 0 = Windows will say so
pub fn on_power(f: fn(&'static str)) -> u32 {
    let _ = SLEEP.set(f);
    let params = Box::leak(Box::new(NotifyParams { callback: Some(power_cb), context: std::ptr::null_mut() }));
    let mut h: *mut c_void = std::ptr::null_mut();
    // (2: DEVICE_NOTIFY_CALLBACK)
    unsafe { PowerRegisterSuspendResumeNotification(2, params as *mut NotifyParams as *mut c_void, &mut h) }
}
/// this PC does not go to sleep by itself, for as long as the thread that says so lives; what held before
pub fn keep_awake(on: bool) -> u32 {
    // ES_CONTINUOUS, ES_SYSTEM_REQUIRED
    unsafe { SetThreadExecutionState(0x8000_0000 | on as u32) }
}

// ---------------------------------------------------------------- what lies where
/// the folder of the person this program runs for
pub fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_absolute())
}
/// Vabrik's own Python, and what is called where that is missing
pub fn python_in(llm: &Path) -> PathBuf {
    llm.join(r"runtime\python\python.exe")
}
pub const PYTHON: (&str, &[&str]) = ("py", &["-3"]);
/// Vabrik's own bash
pub fn bash_in(llm: &Path) -> PathBuf {
    llm.join(r"runtime\git\bin\bash.exe")
}
/// the program that takes the words out of a PDF, and what belongs to it
pub fn pdf_words(llm: &Path) -> PathBuf {
    llm.join(r"runtime\git\mingw64\bin\pdftotext.exe")
}
pub const PDF_WORDS: &[&str] = &["pdftotext.exe", "libgcc_s_seh-1.dll", "libstdc++-6.dll", "libwinpthread-1.dll"];
/// the known answer of a task in a test pack (score.rs), as it is started in the task's folder
pub const CHECK: &str = ".\\check.cmd";
