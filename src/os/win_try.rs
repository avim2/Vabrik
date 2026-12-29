// What the program's own tests need of Windows (../selftest*.rs): a real console without a window, a link to a folder, how much memory a
// program took, which programs run and since when.
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
use std::path::Path;
use std::process::{Child, Command};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

use crate::selftest::conpty::Screen;
use crate::util::{exec_out, hidden};

/// `at` leads to the folder `to` (a junction: that needs no right of its own)
pub fn way_to(at: &Path, to: &Path) {
    let _ = hidden(&mut Command::new("cmd.exe")).args(["/c", "mklink", "/J"]).arg(at).arg(to).output();
}
#[repr(C)]
#[derive(Default)]
struct Counters {
    cb: u32,
    faults: u32,
    peak: usize,
    /// (now, four quotas, committed, its peak)
    rest: [usize; 7],
}
unsafe extern "system" {
    fn K32GetProcessMemoryInfo(h: *mut std::ffi::c_void, c: *mut Counters, n: u32) -> i32;
}
fn memory(h: *mut std::ffi::c_void) -> Option<Counters> {
    let mut m = Counters { cb: size_of::<Counters>() as u32, ..Default::default() };
    // SAFETY: a handle that is open, and a record of the size that it names
    (unsafe { K32GetProcessMemoryInfo(h, &mut m, m.cb) } != 0).then_some(m)
}
/// waits until it has ended; the most memory it had, in MB
pub fn over(c: &mut Child) -> Option<usize> {
    let _ = c.wait();
    memory(c.as_raw_handle()).map(|m| m.peak / 1_048_576)
}
/// what this program has taken of the PC's memory, in MB
pub fn own_mb() -> usize {
    // SAFETY: the number that stands for this program
    memory(unsafe { GetCurrentProcess() }).map_or(0, |m| m.rest[5] / 1_048_576)
}
/// every process now: pid -> (parent pid, image name lower-case, creation time yyyyMMddHHmmssfff)
pub fn table() -> HashMap<u32, (u32, String, String)> {
    let ps = "Get-CimInstance Win32_Process | ForEach-Object { '{0}|{1}|{2}|{3}' -f $_.ProcessId, $_.ParentProcessId, $_.Name, $(if ($_.CreationDate) { $_.CreationDate.ToString('yyyyMMddHHmmssfff') } else { '0' }) }";
    let out = exec_out("powershell", &["-NoProfile", "-NonInteractive", "-Command", ps], 60000);
    out.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.trim().split('|').collect();
            if f.len() != 4 {
                return None;
            }
            Some((f[0].parse().ok()?, (f[1].parse().ok()?, f[2].to_lowercase(), f[3].to_string())))
        })
        .collect()
}
/// now, in the clock of `table`
pub fn stamp() -> String {
    exec_out("powershell", &["-NoProfile", "-NonInteractive", "-Command", "(Get-Date).ToString('yyyyMMddHHmmssfff')"], 30000).trim().to_string()
}
/// an archive of these parts of the folder `from`, made by another program than Vabrik
pub fn packed(z: &Path, from: &Path, parts: &[String]) {
    let (z, from) = (z.to_string_lossy(), from.to_string_lossy());
    let a: Vec<&str> = ["-a", "-cf", &z, "-C", &from].into_iter().chain(parts.iter().map(String::as_str)).collect();
    exec_out(&crate::os::tar().to_string_lossy(), &a, 60_000);
}
/// a white picture with these words in it, in big letters
pub fn draw(to: &Path, words: &str, w: u32, h: u32) {
    let draw = format!(
        "Add-Type -AssemblyName System.Drawing; $b = New-Object Drawing.Bitmap {w},{h}; $g = [Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::White); $f = New-Object Drawing.Font 'Arial',{size}; $g.DrawString('{words}', $f, [Drawing.Brushes]::Black, {x}, {y}); $b.Save('{to}'); $b.Dispose()",
        size = h * 9 / 100, x = w / 15, y = h * 3 / 10, to = to.display()
    );
    exec_out("powershell.exe", &["-NoProfile", "-Command", &draw], 60000);
}

// ---------------------------------------------------------------- a console
/// one word of a command line as Windows' programs take it apart again: quotes and the backslashes before them survive
fn quoted(a: &str) -> String {
    let (mut o, mut n) = (String::from("\""), 0);
    for c in a.chars() {
        match c {
            '\\' => n += 1,
            '"' => {
                o.push_str(&"\\".repeat(2 * n + 1));
                n = 0;
                o.push(c);
            }
            c => {
                o.push_str(&"\\".repeat(n));
                n = 0;
                o.push(c);
            }
        }
    }
    o + &"\\".repeat(2 * n) + "\""
}
#[cfg(test)]
#[test]
fn a_word_with_quotes_stays_one_word() {
    for (a, b) in [("plain", r#""plain""#), (r#"say "hi""#, r#""say \"hi\"""#), (r"D:\a b\", r#""D:\a b\\""#), (r#"x\"y"#, r#""x\\\"y""#), ("", r#""""#)] {
        assert_eq!(quoted(a), b);
    }
}
pub struct Console {
    pc: HPCON,
    proc: HANDLE,
    pub pid: u32,
    keys: Arc<Mutex<File>>,
    screen: Arc<Mutex<Screen>>,
}
impl Console {
    pub fn start(exe: &Path, args: &[&str], dir: &Path, env: &[(String, String)], w: usize, h: usize) -> Option<Console> {
        let mut vars: Vec<(String, String)> = std::env::vars().filter(|(k, _)| !k.starts_with('=') && !env.iter().any(|e| e.0.eq_ignore_ascii_case(k))).collect();
        vars.extend(env.iter().cloned());
        Self::only(exe, args, dir, vars, w, h)
    }
    /// the same with these surroundings and no others
    pub fn only(exe: &Path, args: &[&str], dir: &Path, mut vars: Vec<(String, String)>, w: usize, h: usize) -> Option<Console> {
        let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
        vars.sort_by_key(|x| x.0.to_uppercase());
        let block: Vec<u16> = vars.iter().flat_map(|(k, v)| wide(&format!("{}={}", k, v))).chain([0]).collect();
        let mut line = wide(&std::iter::once(exe.to_string_lossy().into_owned()).chain(args.iter().map(|a| a.to_string())).map(|a| quoted(&a)).collect::<Vec<_>>().join(" "));
        // SAFETY: every pointer is to something that lives until the call is over; each handle is closed once or goes to its File
        unsafe {
            let (mut ir, mut iw, mut or, mut ow): (HANDLE, HANDLE, HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if CreatePipe(&mut ir, &mut iw, std::ptr::null(), 0) == 0 || CreatePipe(&mut or, &mut ow, std::ptr::null(), 0) == 0 {
                return None;
            }
            let mut pc: HPCON = 0;
            let made = CreatePseudoConsole(COORD { X: w as i16, Y: h as i16 }, ir, ow, 0, &mut pc);
            CloseHandle(ir);
            CloseHandle(ow);
            let (iw, mut or) = (File::from_raw_handle(iw as RawHandle), File::from_raw_handle(or as RawHandle));
            if made != 0 {
                return None;
            }
            let mut n = 0usize;
            InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut n);
            let mut list = vec![0usize; n.div_ceil(size_of::<usize>())];
            let l = list.as_mut_ptr() as LPPROC_THREAD_ATTRIBUTE_LIST;
            let mut si: STARTUPINFOEXW = std::mem::zeroed();
            si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            // (three ends that are none: otherwise it would get those of the test instead of the console's)
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            si.lpAttributeList = l;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let up = InitializeProcThreadAttributeList(l, 1, 0, &mut n) != 0
                && UpdateProcThreadAttribute(l, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, pc as *const _, size_of::<HPCON>(), std::ptr::null_mut(), std::ptr::null()) != 0
                && CreateProcessW(std::ptr::null(), line.as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT, block.as_ptr() as _, wide(&dir.to_string_lossy()).as_ptr(), &si.StartupInfo, &mut pi) != 0;
            DeleteProcThreadAttributeList(l);
            if !up {
                ClosePseudoConsole(pc);
                return None;
            }
            CloseHandle(pi.hThread);
            let (keys, screen) = (Arc::new(Mutex::new(iw)), Arc::new(Mutex::new(Screen::new(w, h))));
            let (k, s) = (keys.clone(), screen.clone());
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
            Some(Console { pc, proc: pi.hProcess, pid: pi.dwProcessId, keys, screen })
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
    pub fn size(&self, w: usize, h: usize) {
        *self.screen.lock().unwrap() = Screen::new(w, h);
        // SAFETY: a console that is open
        unsafe { ResizePseudoConsole(self.pc, COORD { X: w as i16, Y: h as i16 }) };
    }
    /// the number it ended with, if it does within that time
    pub fn code(&self, ms: u32) -> Option<u32> {
        // SAFETY: a program's handle that is open
        unsafe {
            let mut c = 0;
            (WaitForSingleObject(self.proc, ms) == 0 && GetExitCodeProcess(self.proc, &mut c) != 0).then_some(c)
        }
    }
}
impl Drop for Console {
    fn drop(&mut self) {
        if self.code(0).is_none() {
            crate::util::kill_tree(self.pid);
        }
        // SAFETY: both are open, and closed once
        unsafe {
            CloseHandle(self.proc);
            ClosePseudoConsole(self.pc);
        }
    }
}
/// a file that would run when it is opened
pub const RUNS: &str = "run.cmd";
/// the owner's test command in a made-up project (CHECK). `flags`: a folder outside the project where slow.flag and fail.flag make it slow or red (not in the copies of a gate, q-...)
pub fn put_check(to: &Path, flags: Option<&Path>) {
    let t = flags.map(|f| {
        format!(
            "@echo off\r\nset \"_q=%CD:\\q-=%\"\r\nif not \"%_q%\"==\"%CD%\" goto ok\r\nif exist \"{f}\\slow.flag\" ping -n 40 127.0.0.1 >nul\r\nif exist \"{f}\\fail.flag\" (\r\n  echo FAILING: 1 of 3 tests\r\n  exit /b 1\r\n)\r\n:ok\r\necho ALL 3 TESTS PASSED\r\n",
            f = f.display()
        )
    });
    std::fs::write(to.join("check.cmd"), t.unwrap_or("@echo off\r\necho ALL TESTS PASSED\r\n".into())).ok();
}
/// a program that is on every PC, to stand in for another one's file
pub const SOME: &str = r"C:\Windows\System32\where.exe";
/// a place where a test needs one that nobody has (Linux writes it in its own way)
#[cfg(test)]
pub fn placed(p: &str) -> String {
    p.into()
}
/// what reads pictures and films is a part of Windows
#[cfg(test)]
pub fn reads_all() -> bool {
    true
}
