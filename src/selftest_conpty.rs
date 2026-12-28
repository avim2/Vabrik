// A console of Windows' own without a window (a "pseudo console"), for the terminal's program: real keys go in, what it draws comes out,
// and is put together to the screen a person would see.
use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{FromRawHandle, RawHandle};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

/// as much of a terminal as Windows' console asks of one
struct Screen {
    w: usize,
    h: usize,
    at: (usize, usize),
    cells: Vec<char>,
    rest: Vec<u8>,
}
impl Screen {
    fn new(w: usize, h: usize) -> Screen {
        Screen { w, h, at: (0, 0), cells: vec![' '; w * h], rest: vec![] }
    }
    fn clear(&mut self, from: usize, to: usize) {
        let n = self.cells.len();
        self.cells[from.min(n)..to.min(n)].fill(' ');
    }
    /// gives what the terminal has to answer
    fn hear(&mut self, b: &[u8]) -> String {
        self.rest.extend_from_slice(b);
        // (a letter of several bytes may come in two parts)
        let ok = match std::str::from_utf8(&self.rest) {
            Ok(t) => t.len(),
            Err(e) => e.valid_up_to(),
        };
        let all: Vec<char> = String::from_utf8_lossy(&self.rest[..ok]).chars().collect();
        let (mut i, mut say) = (0, String::new());
        while i < all.len() {
            let c = all[i];
            if c == '\x1b' {
                let Some(k) = all.get(i + 1) else { break };
                if *k == '[' {
                    let Some(n) = all[i + 2..].iter().position(|c| ('@'..='~').contains(c)) else { break };
                    let args: String = all[i + 2..i + 2 + n].iter().collect();
                    let v: Vec<usize> = args.split(';').map(|x| x.parse().unwrap_or(0)).collect();
                    let one = v[0].max(1);
                    let here = self.at.1 * self.w + self.at.0;
                    let row = self.at.1 * self.w;
                    match all[i + 2 + n] {
                        'H' => self.at = (v.get(1).copied().unwrap_or(1).max(1) - 1, one - 1),
                        'A' => self.at.1 = self.at.1.saturating_sub(one),
                        'B' => self.at.1 += one,
                        'C' => self.at.0 += one,
                        'D' => self.at.0 = self.at.0.saturating_sub(one),
                        'G' => self.at.0 = one - 1,
                        'K' => self.clear(here, row + self.w),
                        'X' => self.clear(here, here + one),
                        'J' if v[0] == 2 => self.clear(0, usize::MAX),
                        'J' => self.clear(here, usize::MAX),
                        'n' if v[0] == 6 => say.push_str("\x1b[1;1R"),
                        'c' if args.is_empty() => say.push_str("\x1b[?61;4c"),
                        _ => {}
                    }
                    self.at = (self.at.0.min(self.w - 1), self.at.1.min(self.h - 1));
                    i += n + 3;
                } else if *k == ']' {
                    let Some(n) = all[i..].iter().position(|c| *c == '\x07' || *c == '\\') else { break };
                    i += n + 1;
                } else {
                    i += 2;
                }
                continue;
            }
            match c {
                '\r' => self.at.0 = 0,
                '\n' => self.at.1 = (self.at.1 + 1).min(self.h - 1),
                '\x08' => self.at.0 = self.at.0.saturating_sub(1),
                c if c.is_control() => {}
                c => {
                    if self.at.0 >= self.w {
                        self.at = (0, (self.at.1 + 1).min(self.h - 1));
                    }
                    let n = self.at.1 * self.w + self.at.0;
                    self.cells[n] = c;
                    self.at.0 += 1;
                }
            }
            i += 1;
        }
        let left: String = all[i..].iter().collect();
        self.rest = left.into_bytes().into_iter().chain(self.rest[ok..].to_vec()).collect();
        say
    }
    fn text(&self) -> String {
        self.cells.chunks(self.w).map(|r| r.iter().collect::<String>().trim_end().to_string()).collect::<Vec<_>>().join("\n")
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
        let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let mut vars: Vec<(String, String)> = std::env::vars().filter(|(k, _)| !k.starts_with('=') && !env.iter().any(|e| e.0.eq_ignore_ascii_case(k))).collect();
        vars.extend(env.iter().cloned());
        vars.sort_by_key(|x| x.0.to_uppercase());
        let block: Vec<u16> = vars.iter().flat_map(|(k, v)| wide(&format!("{}={}", k, v))).chain([0]).collect();
        let mut line = wide(&std::iter::once(exe.to_string_lossy().into_owned()).chain(args.iter().map(|a| a.to_string())).map(|a| format!("\"{}\"", a)).collect::<Vec<_>>().join(" "));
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
