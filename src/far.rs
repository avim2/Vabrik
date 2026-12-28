// How far a download is while a command of a model runs: "Downloading 1.2 of 3.4 GB, about 2 min left" on the step in the
// chat, on the PC and on the phone. Nothing is asked of the command: Windows counts what each program writes, and the
// programs below the chat's own that were started by this step are looked at once a second. One counts as a download when it
// writes much, reads little, and has a web address in its command line or a connection to a web server.
// How big the whole file is, its server says (one HEAD request to the very address that is being fetched, without cookies or
// a sign-in, only https, only to a public name). For a folder that stays on this PC nothing is asked: the amount so far is shown.
use crate::core::Shared;
use serde_json::json;
use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE, UNICODE_STRING};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Threading::{GetProcessIoCounters, GetProcessTimes, IO_COUNTERS, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

#[link(name = "ntdll", kind = "raw-dylib")]
unsafe extern "system" {
    fn NtQueryInformationProcess(p: HANDLE, what: i32, out: *mut c_void, len: u32, got: *mut u32) -> i32;
}
#[link(name = "iphlpapi", kind = "raw-dylib")]
unsafe extern "system" {
    fn GetExtendedTcpTable(t: *mut c_void, size: *mut u32, order: i32, family: u32, class: i32, r: u32) -> u32;
}

/// less than this is over before anybody wonders
const MUCH: u64 = 4 << 20;
/// from here on it is worth asking how big it is
const ASK: u64 = 16 << 20;

/// is this tool a command line?
pub fn runs(tool: &str) -> bool {
    matches!(tool.to_ascii_lowercase().as_str(), "bash" | "powershell" | "shell" | "exec_command" | "run_command")
}

/// one program that fetches something
#[derive(Debug, Clone, PartialEq)]
struct Load {
    pid: u32,
    wrote: u64,
    urls: Vec<String>,
    /// it goes on with a file that was there in part: what it writes is not all of it
    resumes: bool,
}

struct Open(HANDLE);
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub(crate) fn programs() -> Vec<(u32, u32)> {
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
/// what runs below `known` joins it (a program whose parent is gone meanwhile stays, once it was seen)
fn below(list: &[(u32, u32)], known: &mut HashSet<u32>) {
    loop {
        let n = known.len();
        for (p, up) in list {
            if *p != 0 && known.contains(up) {
                known.insert(*p);
            }
        }
        if known.len() == n {
            return;
        }
    }
}

fn command_line(h: HANDLE) -> String {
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
/// the web addresses in a command line
fn urls(line: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut at = 0;
    while let Some(i) = line[at..].find("http") {
        let from = at + i;
        let rest = &line[from..];
        at = from + 4;
        if !(rest.starts_with("https://") || rest.starts_with("http://")) {
            continue;
        }
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | '|')).unwrap_or(rest.len());
        let u = rest[..end].trim_end_matches([')', ',', ';', ']', '}']).to_string();
        at = from + end.max(4);
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}
fn resumes(line: &str) -> bool {
    line.split_whitespace().any(|w| matches!(w.trim_matches('"'), "-C" | "--continue-at" | "-c" | "--continue" | "--resume"))
        && !line.to_ascii_lowercase().contains("python")
}

/// the programs that have a connection to a web server just now
fn on_the_web() -> HashSet<u32> {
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

fn loads(known: &HashSet<u32>, since: u64) -> Vec<Load> {
    let mut out = vec![];
    let mut web = None;
    for pid in known {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, *pid);
            if h.is_null() {
                continue;
            }
            let h = Open(h);
            let (mut a, mut z): (FILETIME, FILETIME) = std::mem::zeroed();
            let (mut k, mut u) = (z, z);
            let mut io: IO_COUNTERS = std::mem::zeroed();
            if GetProcessTimes(h.0, &mut a, &mut z, &mut k, &mut u) == 0 || GetProcessIoCounters(h.0, &mut io) == 0 {
                continue;
            }
            let began = (a.dwHighDateTime as u64) << 32 | a.dwLowDateTime as u64;
            if began < since || io.WriteTransferCount < MUCH || io.ReadTransferCount > io.WriteTransferCount / 2 {
                continue;
            }
            let line = command_line(h.0);
            let l = urls(&line);
            if l.is_empty() && !web.get_or_insert_with(on_the_web).contains(pid) {
                continue;
            }
            out.push(Load { pid: *pid, wrote: io.WriteTransferCount, resumes: resumes(&line), urls: l });
        }
    }
    out.sort_by_key(|l| l.pid);
    out
}

/// may its server be asked how big this is? (`test`: the tests' own server on this PC)
fn askable(u: &str, test: bool) -> bool {
    let Ok(u) = url::Url::parse(u) else { return false };
    if !u.username().is_empty() || u.password().is_some() {
        return false;
    }
    match u.host() {
        Some(url::Host::Domain(d)) => {
            let d = d.trim_end_matches('.').to_ascii_lowercase();
            u.scheme() == "https" && d.contains('.') && ![".local", ".lan", ".internal", ".localhost", ".home.arpa", ".home", ".corp", ".test"].iter().any(|e| d.ends_with(e))
        }
        Some(url::Host::Ipv4(a)) => test && a.is_loopback(),
        _ => false,
    }
}
/// what its server says the file is long
fn size_of_url(u: &str) -> Option<u64> {
    use windows_sys::Win32::Networking::WinHttp::*;
    let u = url::Url::parse(u).ok()?;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    struct H(*mut c_void);
    impl Drop for H {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let (null, tls) = (std::ptr::null(), u.scheme() == "https");
    let path = match u.query() {
        Some(q) => format!("{}?{}", u.path(), q),
        None => u.path().to_string(),
    };
    unsafe {
        let s = H(WinHttpOpen(wide("Vabrik").as_ptr(), if tls { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY }, null, null, 0));
        if s.0.is_null() {
            return None;
        }
        WinHttpSetTimeouts(s.0, 8_000, 8_000, 8_000, 8_000);
        let c = H(WinHttpConnect(s.0, wide(u.host_str()?).as_ptr(), u.port_or_known_default()?, 0));
        if c.0.is_null() {
            return None;
        }
        let r = H(WinHttpOpenRequest(c.0, wide("HEAD").as_ptr(), wide(&path).as_ptr(), null, null, std::ptr::null(), if tls { WINHTTP_FLAG_SECURE } else { 0 }));
        let off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        if r.0.is_null() || WinHttpSetOption(r.0, WINHTTP_OPTION_DISABLE_FEATURE, &off as *const u32 as *const c_void, 4) == 0 {
            return None;
        }
        if WinHttpSendRequest(r.0, null, 0, std::ptr::null(), 0, 0, 0) == 0 || WinHttpReceiveResponse(r.0, std::ptr::null_mut()) == 0 {
            return None;
        }
        let head = |what: u32| {
            let (mut b, mut n) = ([0u16; 64], 126u32);
            (WinHttpQueryHeaders(r.0, what, null, b.as_mut_ptr() as *mut c_void, &mut n, std::ptr::null_mut()) != 0).then(|| String::from_utf16_lossy(&b[..n as usize / 2])).and_then(|t| t.trim().parse::<u64>().ok())
        };
        (head(WINHTTP_QUERY_STATUS_CODE) == Some(200)).then(|| head(WINHTTP_QUERY_CONTENT_LENGTH)).flatten().filter(|n| *n > 0)
    }
}

/// "640 MB"; with the whole of it "1.2 of 3.4 GB"
fn amount(n: u64, of: Option<u64>) -> String {
    let big = of.unwrap_or(n) as f64;
    let (unit, div, d) = if big >= 1e9 { ("GB", 1e9, 1) } else { ("MB", 1e6, 0) };
    let f = |x: f64| format!("{:.*}", d, x / div);
    match of {
        Some(w) => format!("{} of {} {}", f(n as f64), f(w as f64), unit),
        None => format!("{} {}", f(n as f64), unit),
    }
}
fn left(s: f64) -> String {
    match s {
        s if s < 50.0 => "less than a minute left".into(),
        s if s < 5400.0 => format!("about {} min left", (s / 60.0).round().max(1.0)),
        s => format!("about {} hours left", (s / 3600.0).round()),
    }
}

/// what was seen up to now, and the words for it
#[derive(Default)]
struct Watch {
    seen: VecDeque<(f64, u64)>,
    pids: Vec<u32>,
}
impl Watch {
    /// `now` in seconds; `size`: how big an address is, if known. None: nothing is being fetched
    fn words(&mut self, now: f64, l: &[Load], size: impl Fn(&str) -> Option<u64>) -> Option<String> {
        if l.is_empty() {
            self.seen.clear();
            return None;
        }
        let pids: Vec<u32> = l.iter().map(|x| x.pid).collect();
        if pids != self.pids {
            self.seen.clear();
            self.pids = pids;
        }
        let have: u64 = l.iter().map(|x| x.wrote).sum();
        self.seen.push_back((now, have));
        while self.seen.len() > 2 && now - self.seen[1].0 > 10.0 {
            self.seen.pop_front();
        }
        // (one address for each program; with several of them it cannot be told which one it is at)
        let whole = l.iter().map(|x| if x.resumes || x.urls.len() != 1 { None } else { size(&x.urls[0]).filter(|n| *n >= x.wrote) }).sum::<Option<u64>>();
        let (t0, h0) = self.seen[0];
        let speed = if now - t0 >= 2.0 { Some((have - h0.min(have)) as f64 / (now - t0)) } else { None };
        let still = now - t0 >= 9.0 && have == h0;
        match whole {
            Some(w) if have >= w => None,
            Some(w) => Some(match speed {
                _ if still => format!("Downloading {}, nothing is coming in", amount(have, Some(w))),
                Some(v) if v > 0.0 => format!("Downloading {}, {}", amount(have, Some(w)), left((w - have) as f64 / v)),
                _ => format!("Downloading {}", amount(have, Some(w))),
            }),
            // (it may be done, and at something else)
            None if still => None,
            None => Some(format!("Downloading, {} so far", amount(have, None))),
        }
    }
}

fn filetime_now() -> u64 {
    let mut t = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut t) };
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}

impl Shared {
    /// step `tool` of a chat's child began: its thread goes when the step is over (Live::far)
    pub(crate) fn far_watch(self: &Arc<Self>, lid: u64, tool: String, ask: bool) {
        // (a step that asks for a card waits first; what it starts comes later than now)
        let since = filetime_now();
        let me = self.clone();
        std::thread::spawn(move || {
            let mut known: HashSet<u32> = HashSet::new();
            let sizes: Arc<Mutex<HashMap<String, Option<u64>>>> = Default::default();
            let (mut w, mut last, t0) = (Watch::default(), String::new(), Instant::now());
            loop {
                std::thread::sleep(Duration::from_millis(1000));
                let (pid, sid) = {
                    let c = me.lock();
                    match c.lives.get(&lid).filter(|l| l.far.contains(&tool)) {
                        Some(l) => (l.pid, l.id.clone()),
                        None => return,
                    }
                };
                known.insert(pid);
                below(&programs(), &mut known);
                let l = loads(&known, since);
                for x in l.iter().filter(|x| ask && x.wrote >= ASK && x.urls.len() == 1 && !x.resumes) {
                    let u = x.urls[0].clone();
                    if sizes.lock().unwrap().contains_key(&u) || !askable(&u, me.cfg.test_mode) {
                        continue;
                    }
                    sizes.lock().unwrap().insert(u.clone(), None);
                    let s = sizes.clone();
                    std::thread::spawn(move || {
                        let n = size_of_url(&u);
                        s.lock().unwrap().insert(u, n);
                    });
                }
                let t = w.words(t0.elapsed().as_secs_f64(), &l, |u| sizes.lock().unwrap().get(u).copied().flatten()).unwrap_or_default();
                if t != last {
                    if let Some(l) = me.lock().lives.get_mut(&lid) {
                        l.tool_now = Some((tool.clone(), t.clone()));
                    }
                    me.emit(json!({"t": "tool_now", "sid": sid, "id": tool, "text": t}));
                    last = t;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_in_a_command_line() {
        assert_eq!(urls(r#"curl -sS -f --retry 3 -o up.dgl "https://a.example/x/up.dgl?download=true" -L"#), ["https://a.example/x/up.dgl?download=true"]);
        assert_eq!(urls("py -c \"r.urlretrieve('http://b.example/f.bin','f.bin')\" https://b.example/g, httpd"), ["http://b.example/f.bin", "https://b.example/g"]);
        assert!(urls("cargo build --release").is_empty());
        assert!(resumes("curl -C - -o a https://x.example/a") && !resumes("python -c \"import x\" https://x.example/a"));
    }
    #[test]
    fn who_may_be_asked() {
        for u in ["https://huggingface.co/a/resolve/main/b.gguf", "https://cdn.example.com:8443/b"] {
            assert!(askable(u, false), "{}", u);
        }
        for u in ["http://huggingface.co/b", "https://me:pw@host.example/b", "https://192.168.0.2/b", "https://[::1]/b", "http://127.0.0.1:81/b", "https://nas/b", "https://nas.local/b", "https://box.lan./b", "ftp://a.example/b"] {
            assert!(!askable(u, false), "{}", u);
        }
        assert!(askable("http://127.0.0.1:81/b", true) && !askable("http://192.168.0.2/b", true));
    }
    #[test]
    fn what_the_step_says() {
        let one = |n: u64| vec![Load { pid: 5, wrote: n, urls: vec!["u".into()], resumes: false }];
        let mut w = Watch::default();
        let size = |_: &str| Some(3_400_000_000u64);
        assert_eq!(w.words(1.0, &one(100_000_000), size).unwrap(), "Downloading 0.1 of 3.4 GB");
        assert_eq!(w.words(4.0, &one(400_000_000), size).unwrap(), "Downloading 0.4 of 3.4 GB, less than a minute left");
        assert_eq!(w.words(5.0, &one(410_000_000), size).unwrap(), "Downloading 0.4 of 3.4 GB, less than a minute left");
        assert_eq!(w.words(30.0, &one(430_000_000), size).unwrap(), "Downloading 0.4 of 3.4 GB, about 62 min left");
        for t in 31..42 {
            w.words(t as f64, &one(430_000_000), size);
        }
        assert_eq!(w.words(42.0, &one(430_000_000), size).unwrap(), "Downloading 0.4 of 3.4 GB, nothing is coming in");
        // all of it is there: the step is at something else
        assert_eq!(w.words(43.0, &one(3_400_000_000), size), None);
        // nobody knows how much it is
        let mut w = Watch::default();
        assert_eq!(w.words(1.0, &one(640_000_000), |_| None).unwrap(), "Downloading, 640 MB so far");
        assert_eq!(w.words(11.0, &one(640_000_000), |_| None), None);
        assert_eq!(w.words(12.0, &one(1_640_000_000), |_| None).unwrap(), "Downloading, 1.6 GB so far");
        // the server named a smaller size than what came: it is not believed
        assert_eq!(w.words(13.0, &one(1_700_000_000), |_| Some(5)).unwrap(), "Downloading, 1.7 GB so far");
        // two at once count together, unless the size of one is not known
        let two = |a, b| [Load { pid: 5, wrote: a, urls: vec!["a".into()], resumes: false }, Load { pid: 6, wrote: b, urls: vec!["b".into()], resumes: false }];
        let mut w = Watch::default();
        assert_eq!(w.words(1.0, &two(20_000_000, 30_000_000), |_| Some(100_000_000)).unwrap(), "Downloading 50 of 200 MB");
        assert_eq!(w.words(2.0, &two(20_000_000, 40_000_000), |u| (u == "a").then_some(100_000_000)).unwrap(), "Downloading, 60 MB so far");
        assert_eq!(w.words(3.0, &[], |_| None), None);
    }
    #[test]
    fn what_runs_below() {
        let mut k = HashSet::from([10]);
        below(&[(12, 11), (11, 10), (13, 12), (0, 10), (20, 1)], &mut k);
        assert_eq!(k, HashSet::from([10, 11, 12, 13]));
        // the one between is gone: what was seen once stays
        below(&[(13, 12), (14, 13)], &mut k);
        assert!(k.contains(&14));
    }
}
