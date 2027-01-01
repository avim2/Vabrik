// What Vabrik asks of Linux: the same functions as win.rs, with nothing but the system itself (/proc, /sys, a few calls of libc)
// and the small programs every desktop has (xdg-open, notify-send).
use crate::util::LocalTime;
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

pub const PATH_SEP: char = ':';
/// what a program's file is called
pub const EXE: &str = "";
/// where the system keeps its fonts
pub const FONTS: &str = "/usr/share/fonts/truetype";

// ---------------------------------------------------------------- programs
/// a group of its own, so that it can be ended with all it started; `low`: whatever else runs on this PC goes first
pub fn quiet(cmd: &mut Command, low: bool) -> &mut Command {
    cmd.process_group(0);
    if low {
        // SAFETY: one system call, nothing that takes memory
        unsafe {
            cmd.pre_exec(|| {
                libc::nice(19);
                Ok(())
            })
        };
    }
    cmd
}
/// Linux keeps no list beside PATH; where programs of one's own usually go
pub fn path_lists() -> Vec<String> {
    let Some(h) = home() else { return vec![] };
    [".local/bin", ".cargo/bin", "bin"].iter().map(|d| h.join(d).to_string_lossy().into_owned()).chain(["/usr/local/bin".into(), "/snap/bin".into()]).collect()
}
pub fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute())
}

struct Proc {
    pid: u32,
    up: u32,
    group: u32,
    session: u32,
    name: String,
}
/// /proc/<pid>/stat. The name stands in brackets and may have any letter in it, so what follows is counted from the last one
fn stat(pid: u32) -> Option<Proc> {
    let t = String::from_utf8_lossy(&std::fs::read(format!("/proc/{}/stat", pid)).ok()?).into_owned();
    let (a, z) = (t.find('(')?, t.rfind(')')?);
    let w: Vec<&str> = t[z + 1..].split_whitespace().collect();
    // (one that has ended and only waits to be fetched is none any more)
    if matches!(*w.first()?, "Z" | "X") {
        return None;
    }
    let n = |i: usize| w.get(i).and_then(|x| x.parse::<u32>().ok()).unwrap_or(0);
    Some(Proc { pid, up: n(1), group: n(2), session: n(3), name: t[a + 1..z].to_string() })
}
fn all() -> Vec<Proc> {
    let l = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    l.filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok()).filter_map(stat).collect()
}
/// Vabrik's own folders are for the account it runs in alone, wherever they lie: a new file would be readable for everybody
pub fn only_mine(dir: &Path) {
    let _ = std::fs::create_dir_all(dir);
    if std::fs::metadata(dir).is_ok_and(|m| m.is_dir() && m.uid() == me() && m.mode() & 0o077 != 0) {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
}
/// that program takes the place of this one, with its number. It only comes back when that did not work
pub fn becomes(c: &mut Command) -> std::io::Error {
    c.exec()
}
/// nobody has a desktop here: a PC without a screen, or somebody who is signed in from another one
pub fn no_screen() -> bool {
    ["DISPLAY", "WAYLAND_DISPLAY"].iter().all(|k| std::env::var_os(k).is_none_or(|v| v.is_empty()))
}
/// what this PC is called
pub fn pc_name() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default().trim().to_string()
}
/// this PC's own IPv4 addresses, without those that only its containers and guests see
pub fn addrs() -> Vec<String> {
    let (mut v, mut first): (Vec<String>, *mut libc::ifaddrs) = (vec![], std::ptr::null_mut());
    // SAFETY: the list is the system's; each entry is read as what its family says, and the list is given back once
    unsafe {
        if libc::getifaddrs(&mut first) != 0 {
            return v;
        }
        let mut at = first;
        while let Some(e) = at.as_ref() {
            at = e.ifa_next;
            let up = e.ifa_flags & (libc::IFF_UP | libc::IFF_LOOPBACK) as u32 == libc::IFF_UP as u32;
            if !up || e.ifa_addr.is_null() || i32::from((*e.ifa_addr).sa_family) != libc::AF_INET {
                continue;
            }
            let name = std::ffi::CStr::from_ptr(e.ifa_name).to_string_lossy().into_owned();
            let a = std::net::Ipv4Addr::from(u32::from_be((*e.ifa_addr.cast::<libc::sockaddr_in>()).sin_addr.s_addr)).to_string();
            if !["docker", "veth", "br-", "virbr", "podman", "cni", "lxc"].iter().any(|k| name.starts_with(k)) && !v.contains(&a) {
                v.push(a);
            }
        }
        libc::freeifaddrs(first);
    }
    v
}
/// does a person see that program and type into it? It has a terminal, and is the one in front there (what runs behind it, or without one, is none)
pub fn at_terminal(pid: u32) -> bool {
    let t = String::from_utf8_lossy(&std::fs::read(format!("/proc/{}/stat", pid)).unwrap_or_default()).into_owned();
    let Some(z) = t.rfind(')') else { return false };
    // (state, parent, group, session, terminal, the group in front there)
    let w: Vec<i64> = t[z + 1..].split_whitespace().skip(1).take(5).filter_map(|x| x.parse().ok()).collect();
    matches!(w[..], [_, group, _, tty, front] if tty != 0 && group == front)
}
/// a service is told with a signal that it should end; then this turns true, and there is time to put everything away
pub fn told_to_end(on: bool) -> &'static std::sync::atomic::AtomicBool {
    static OVER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    extern "C" fn told(_: i32) {
        OVER.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    if on {
        // SAFETY: a function that stays, and does nothing but this
        unsafe { libc::signal(libc::SIGTERM, told as *const () as libc::sighandler_t) };
    }
    &OVER
}
/// every program that runs now: its number and the name of its file
pub fn programs() -> Vec<(u32, String)> {
    // (the kernel cuts names after 15 letters; the file itself has the whole one)
    all().into_iter().map(|p| (p.pid, place_of(p.pid).and_then(|f| Some(f.rsplit('/').next()?.to_string())).unwrap_or(p.name))).collect()
}
/// every program that runs now, with the one that started it
pub fn tree() -> Vec<(u32, u32)> {
    all().into_iter().map(|p| (p.pid, p.up)).collect()
}
/// the file a running program was started from; None: it cannot be told (another account's)
pub fn place_of(pid: u32) -> Option<String> {
    let f = std::fs::read_link(format!("/proc/{}/exe", pid)).ok()?.to_string_lossy().into_owned();
    Some(f.strip_suffix(" (deleted)").map(str::to_string).unwrap_or(f))
}
/// `pid`, all it started, and what these left behind in their groups
fn family(pid: u32) -> Vec<u32> {
    let all = all();
    let mut of: HashSet<u32> = HashSet::from([pid]);
    loop {
        let n = of.len();
        for p in &all {
            if of.contains(&p.up) || of.contains(&p.group) || of.contains(&p.session) {
                of.insert(p.pid);
            }
        }
        if of.len() == n {
            break;
        }
    }
    let me = std::process::id();
    of.into_iter().filter(|p| *p > 1 && *p != me).collect()
}
/// ends a program and all it started (only ever called for programs this app started)
pub fn kill_tree(pid: u32) {
    // 0 = no program of this PC (a role on another PC, nodes.rs)
    if pid <= 1 || pid == std::process::id() {
        return;
    }
    // (they stand still first, so that none starts another one meanwhile; looked at again until nobody new is there)
    let mut seen: HashSet<u32> = HashSet::new();
    for _ in 0..8 {
        let new: Vec<u32> = family(pid).into_iter().filter(|p| seen.insert(*p)).collect();
        if new.is_empty() {
            break;
        }
        new.iter().for_each(|p| signal(*p, libc::SIGSTOP));
    }
    seen.iter().for_each(|p| signal(*p, libc::SIGKILL));
}
fn signal(pid: u32, what: i32) {
    // SAFETY: a number and a signal; one that is gone is told by an error nobody needs
    unsafe { libc::kill(pid as i32, what) };
}

// ---------------------------------------------------------------- children end with the app
static TIED: Mutex<Vec<u32>> = Mutex::new(vec![]);
static WATCH: OnceLock<Option<Mutex<File>>> = OnceLock::new();
/// What Vabrik started ends with it, also after a crash: a small program of its own (`--watch-over`) learns every number, and when
/// Vabrik is gone, however that came, it ends them and all below them
pub fn tie_to_app(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let mut l = TIED.lock().unwrap_or_else(|e| e.into_inner());
    l.retain(|p| stat(*p).is_some());
    l.push(pid);
    drop(l);
    let w = WATCH.get_or_init(|| {
        // SAFETY: a switch of this program alone: what its children leave behind stays below it (in_app)
        unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
        let mut c = Command::new(crate::util::my_exe().ok()?);
        c.arg("--watch-over").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        let mut ch = c.spawn().ok()?;
        Some(Mutex::new(File::from(OwnedFd::from(ch.stdin.take()?))))
    });
    let Some(w) = w else { return false };
    use std::io::Write;
    writeln!(w.lock().unwrap_or_else(|e| e.into_inner()), "{} {}", pid, begun(pid)).is_ok()
}
/// when that program began, in the kernel's own count: a number is given anew one day, this is not
pub fn begun(pid: u32) -> u64 {
    let t = std::fs::read(format!("/proc/{}/stat", pid)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    t.rfind(')').and_then(|z| t[z + 1..].split_whitespace().nth(19)?.parse().ok()).unwrap_or(0)
}
/// `--watch-over`: reads the numbers until Vabrik is gone
pub fn watch_over() {
    use std::io::BufRead;
    let mut l: Vec<(u32, u64)> = vec![];
    for x in std::io::stdin().lock().lines().map_while(Result::ok) {
        let mut w = x.split_whitespace().filter_map(|n| n.parse::<u64>().ok());
        if let (Some(p), Some(t)) = (w.next(), w.next()) {
            l.retain(|(p, t)| begun(*p) == *t);
            l.push((p as u32, t));
        }
    }
    for (p, t) in l {
        // (the one that was started is gone already: those in its group are not)
        if begun(p) == t || begun(p) == 0 {
            kill_tree(p);
        }
    }
}
/// is that program one of those this app started for a model (tie_to_app), or below one?
pub fn in_app(pid: u32) -> bool {
    let tied = TIED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if tied.is_empty() {
        return false;
    }
    let mut p = pid;
    for _ in 0..64 {
        // (one that cannot be looked at is none of ours to serve)
        let Some(s) = stat(p) else { return p == pid };
        if tied.contains(&p) || tied.contains(&s.group) || tied.contains(&s.session) {
            return true;
        }
        if s.up <= 1 {
            return false;
        }
        p = s.up;
    }
    true
}

// ---------------------------------------------------------------- the card
/// the memory in use on the graphics card by all programs together, in bytes (the card that uses most). None: nobody says
pub fn card_memory_used() -> Option<u64> {
    let amd = std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten().filter_map(|e| std::fs::read_to_string(e.path().join("device/mem_info_vram_used")).ok()?.trim().parse::<u64>().ok()).max();
    amd.or_else(|| {
        let t = crate::util::exec_out("nvidia-smi", &["--query-gpu=memory.used", "--format=csv,noheader,nounits"], 5000);
        t.lines().filter_map(|l| l.trim().parse::<u64>().ok()).max().map(|m| m << 20)
    })
}
/// what this program itself holds there
pub fn card_memory_own() -> Option<u64> {
    // (the kernel counts it for each open door to the card, and says which doors are the same one)
    let mut seen = HashSet::new();
    let mut sum = None;
    for e in std::fs::read_dir("/proc/self/fdinfo").ok()?.flatten() {
        let t = std::fs::read_to_string(e.path()).unwrap_or_default();
        let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
        if let (Some(id), Some(m)) = (get("drm-client-id:"), get("drm-memory-vram:").or_else(|| get("drm-total-vram0:"))) {
            if seen.insert(id) {
                let mut w = m.split_whitespace();
                let n: u64 = w.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                *sum.get_or_insert(0) += n << match w.next() { Some("KiB") => 10, Some("MiB") => 20, _ => 0 };
            }
        }
    }
    sum
}
/// what the graphics cards of this PC are called
pub fn cards() -> Vec<String> {
    let id = |p: &Path, f: &str| std::fs::read_to_string(p.join("device").join(f)).map(|t| t.trim().trim_start_matches("0x").to_lowercase()).unwrap_or_default();
    let list = ["/usr/share/misc/pci.ids", "/usr/share/hwdata/pci.ids"].iter().find_map(|f| std::fs::read(f).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let mut v = vec![];
    for e in std::fs::read_dir("/sys/class/drm").into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if !n.strip_prefix("card").is_some_and(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let (maker, dev) = (id(&e.path(), "vendor"), id(&e.path(), "device"));
        let of = list.split("\n").skip_while(|l| !l.starts_with(&maker) || maker.is_empty()).skip(1).take_while(|l| l.starts_with('\t') || l.starts_with('#'));
        let name = of.filter_map(|l| l.strip_prefix('\t')).find_map(|l| l.strip_prefix(dev.as_str())).map(|l| l.trim().to_string()).unwrap_or(format!("{}:{}", maker, dev));
        v.push(match maker.as_str() { "1002" => format!("AMD {}", name), "10de" => format!("NVIDIA {}", name), "8086" => format!("Intel {}", name), _ => name });
    }
    v
}

// ---------------------------------------------------------------- time
/// year, month, day, hour, minute, second, thousandths, in world time
pub fn utc(ms: u64) -> (u16, u16, u16, u16, u16, u16, u16) {
    let t = broken(ms, false);
    (t.year, t.month, t.day, t.hour, t.minute, t.second, (ms % 1000) as u16)
}
pub fn local_time(ms: u64) -> LocalTime {
    broken(ms, true)
}
fn broken(ms: u64, here: bool) -> LocalTime {
    let s = (ms / 1000) as libc::time_t;
    // SAFETY: plain numbers in, plain numbers out
    let t = unsafe {
        let mut t: libc::tm = std::mem::zeroed();
        if here { libc::localtime_r(&s, &mut t) } else { libc::gmtime_r(&s, &mut t) };
        t
    };
    LocalTime { year: (t.tm_year + 1900) as u16, month: (t.tm_mon + 1) as u16, day: t.tm_mday as u16, hour: t.tm_hour as u16, minute: t.tm_min as u16, second: t.tm_sec as u16 }
}

// ---------------------------------------------------------------- files
/// a file that no other Vabrik can open so as long as this one has it
pub fn open_alone(p: &Path) -> std::io::Result<File> {
    let f = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(p)?;
    f.try_lock().map_err(std::io::Error::other)?;
    f.set_len(0)?;
    Ok(f)
}
fn started(c: &mut Command) -> Result<(), String> {
    let mut ch = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().map_err(|e| e.to_string())?;
    // (somebody has to fetch it when it ends)
    std::thread::spawn(move || ch.wait());
    Ok(())
}
/// shows a file in the file manager, chosen: over the desktop's own way for it, else its folder is opened
pub fn reveal(p: &Path) -> Result<(), String> {
    let (exe, args) = reveal_cmdline(p);
    let asked = Command::new(exe).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if asked { Ok(()) } else { started(Command::new("xdg-open").arg(p.parent().unwrap_or(p))).map_err(|_| "No file manager could be opened here.".into()) }
}
pub fn reveal_cmdline(p: &Path) -> (String, Vec<String>) {
    let say = ["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems"];
    let file = url::Url::from_file_path(p).map(String::from).unwrap_or_default();
    ("dbus-send".into(), say.iter().map(|s| s.to_string()).chain([format!("array:string:{}", file.replace(',', "%2C")), "string:".into()]).collect())
}
/// open a file or a page as somebody does who double-clicks it
pub fn shell(_verb: &str, file: &str, _words: &str) -> Result<(), String> {
    started(Command::new("xdg-open").arg(file)).map_err(|_| "Nothing here opens files (xdg-open is missing).".into())
}
/// start a program in a terminal's window, with its words. (Never by xdg-open: that shows a script in the text editor.)
pub fn in_window(file: &str, words: &str) -> Result<(), String> {
    in_one_of(&TERMINALS, file, words)
}
fn in_one_of(terminals: &[(&str, &str)], file: &str, words: &str) -> Result<(), String> {
    let run = format!("{} {}", quoted(file), words).trim_end().to_string();
    for (t, a) in terminals {
        if started(Command::new(t).args(a.split_whitespace()).args(["sh", "-c", &run])).is_ok() {
            return Ok(());
        }
    }
    Err(format!("There is no terminal window here. Type this into a terminal: {}", run))
}
/// the desktop's own choice first, then those that come with GNOME, KDE, Xfce and the plain one
const TERMINALS: [(&str, &str); 8] =
    [("xdg-terminal-exec", ""), ("x-terminal-emulator", "-e"), ("ptyxis", "--"), ("gnome-terminal", "--"), ("kgx", "--"), ("konsole", "-e"), ("xfce4-terminal", "-x"), ("xterm", "-e")];
#[cfg(test)]
mod window_tests {
    /// the program runs in the first terminal that is there, whatever its folder is called; with none, the line to type is named
    #[test]
    fn a_program_opens_in_a_terminal() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("vabrik own's window {}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let put = |n: &str, t: &str| {
            let p = d.join(n);
            std::fs::write(&p, t).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            p.to_string_lossy().into_owned()
        };
        let term = put("term", "#!/bin/sh\n[ \"$1\" = -e ] || exit 9\nshift\nexec \"$@\"\n");
        let prog = put("sign in.sh", "#!/bin/sh\nprintf '%s|' \"$@\" > \"$(dirname \"$0\")/ran\"\n");
        super::in_one_of(&[("vabrik-no-such-terminal", ""), (term.as_str(), "-e")], &prog, "auth login").unwrap();
        let ran = d.join("ran");
        for _ in 0..100 {
            if std::fs::read_to_string(&ran).is_ok_and(|t| !t.is_empty()) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!(std::fs::read_to_string(&ran).unwrap_or_default(), "auth|login|");
        let e = super::in_one_of(&[("vabrik-no-such-terminal", "-e")], &prog, "").unwrap_err();
        assert!(e.contains("Type this into a terminal: '") && e.ends_with("sign in.sh'"), "{e}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
/// one word for `sh`, whatever is in it
pub fn quoted(w: &str) -> String {
    format!("'{}'", w.replace('\'', "'\\''"))
}
/// a command as the owner typed it
pub fn typed(cmd: &str) -> Command {
    let mut c = Command::new("/bin/sh");
    c.args(["-c", cmd]);
    c
}
/// the desktop's own folders (~/.config/user-dirs.dirs), else as they are usually called
fn folder(key: &str, plain: &str) -> Option<PathBuf> {
    let h = home()?;
    let conf = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or(h.join(".config"));
    let t = std::fs::read_to_string(conf.join("user-dirs.dirs")).unwrap_or_default();
    let said = t.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix("=\"")?.strip_suffix('"').map(str::to_string));
    let p = said.map(|s| match s.strip_prefix("$HOME") { Some(r) => h.join(r.trim_start_matches('/')), None => PathBuf::from(s) }).filter(|p| p.is_absolute() && *p != h);
    Some(p.unwrap_or(h.join(plain)))
}
pub fn documents() -> Option<PathBuf> {
    folder("XDG_DOCUMENTS_DIR", "Documents")
}
pub fn downloads() -> Option<PathBuf> {
    folder("XDG_DOWNLOAD_DIR", "Downloads")
}
pub fn free(dir: &Path) -> Option<u64> {
    let at = dir.ancestors().find(|p| p.is_dir())?;
    let w = std::ffi::CString::new(at.as_os_str().as_bytes()).ok()?;
    // SAFETY: a text that ends with a zero, and a record of plain numbers
    unsafe {
        let mut s: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(w.as_ptr(), &mut s) == 0).then(|| s.f_bavail as u64 * s.f_frsize as u64)
    }
}
/// the disks somebody keeps files on, with their free bytes, the roomiest first
/// may the ordinary person who runs this put something there?
pub fn may_put(dir: &Path) -> bool {
    // SAFETY: a text that ends with a zero
    std::ffi::CString::new(dir.as_os_str().as_bytes()).is_ok_and(|w| unsafe { libc::access(w.as_ptr(), libc::W_OK | libc::X_OK) == 0 })
}
pub fn drives() -> Vec<(String, u64)> {
    const DISK: [&str; 9] = ["ext4", "ext3", "xfs", "btrfs", "f2fs", "zfs", "bcachefs", "ntfs3", "overlay"];
    let t = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mut seen = HashSet::new();
    let mut v: Vec<(String, u64)> = t
        .lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split(' ').collect();
            let at = w.get(1)?.replace("\\040", " ");
            let own = at == "/" || at == "/home" || ["/mnt/", "/media/", "/run/media/", "/data"].iter().any(|p| at.starts_with(p));
            (DISK.contains(w.get(2)?) && own && !w.get(3)?.split(',').any(|o| o == "ro") && seen.insert(w[0].to_string())).then_some(at)
        })
        .filter_map(|d| free(Path::new(&d)).map(|f| (if d.ends_with('/') { d } else { d + "/" }, f)))
        .collect();
    v.sort_by_key(|d| std::cmp::Reverse(d.1));
    v
}

// ---------------------------------------------------------------- the door for a terminal (ask.rs)
/// the other side of it
pub fn to_door(name: &str) -> std::io::Result<File> {
    Ok(File::from(OwnedFd::from(UnixStream::connect(name)?)))
}
/// where terminals come in: a socket in a folder that only this account can enter, and the kernel says who is at the other end
pub struct Door {
    l: UnixListener,
    at: PathBuf,
}
fn me() -> u32 {
    // SAFETY: asks for a number
    unsafe { libc::geteuid() }
}
impl Door {
    pub fn new(name: &str) -> std::io::Result<Door> {
        let at = PathBuf::from(name);
        let d = at.parent().unwrap_or(Path::new("/"));
        match std::fs::create_dir(d) {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
            Ok(()) => std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700))?,
            _ => {}
        }
        // (a folder that somebody else made there could be watched or swapped)
        let m = std::fs::symlink_metadata(d)?;
        if !m.is_dir() || m.uid() != me() || m.mode() & 0o077 != 0 {
            return Err(std::io::Error::other(format!("{} is not a folder of this account alone", d.display())));
        }
        if at.exists() {
            if UnixStream::connect(&at).is_ok() {
                return Err(std::io::Error::other("another Vabrik is asked there already"));
            }
            std::fs::remove_file(&at)?;
        }
        Ok(Door { l: UnixListener::bind(&at)?, at })
    }
    /// waits for the next one: its line to and fro, and the number of its program. None: it was another account's, or `over`
    pub fn next(&mut self, over: &dyn Fn() -> bool) -> Option<(File, u32)> {
        let mut p = libc::pollfd { fd: self.l.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one record, looked at for half a second at a time
        while unsafe { libc::poll(&mut p, 1, 500) } <= 0 {
            if over() {
                return None;
            }
        }
        let (s, _) = self.l.accept().ok()?;
        let mut c = libc::ucred { pid: 0, uid: u32::MAX, gid: 0 };
        let mut n = size_of::<libc::ucred>() as u32;
        // SAFETY: an open socket, and a record as long as `n` says
        let known = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, &mut c as *mut _ as *mut _, &mut n) } == 0;
        (known && c.uid == me()).then(|| (File::from(OwnedFd::from(s)), c.pid as u32))
    }
}
impl Drop for Door {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.at);
    }
}

// ---------------------------------------------------------------- open files
/// where an open file really lies, asked of the file itself
pub fn place(f: &File) -> std::io::Result<PathBuf> {
    std::fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd()))
}
/// for reading. (Linux lets others rename or delete it meanwhile: what is open here stays this file all the same)
pub fn open_held(p: &Path) -> std::io::Result<File> {
    File::open(p)
}
/// the place of it for another program: the open file itself, whatever lies under its name by then
pub fn held_at(p: &Path, f: Option<&File>) -> PathBuf {
    f.map_or_else(|| p.to_path_buf(), |f| PathBuf::from(format!("/proc/{}/fd/{}", std::process::id(), f.as_raw_fd())))
}
/// ... and nobody can change it: it is looked at in a copy that has no name any more
pub fn open_firm(p: &Path) -> std::io::Result<File> {
    use std::io::Seek;
    use std::os::unix::fs::OpenOptionsExt;
    let d = p.parent().unwrap_or(Path::new("."));
    let open = || { let mut o = std::fs::OpenOptions::new(); o.read(true).write(true).mode(0o600); o };
    // (a drive of Windows' kind, NTFS or exFAT, knows no file without a name: there it has one for a moment)
    let mut to = open().custom_flags(libc::O_TMPFILE).open(d).or_else(|_| {
        let n = d.join(format!(".vabrik-{}", crate::util::rand_hex(8)));
        let f = open().create_new(true).open(&n)?;
        std::fs::remove_file(&n)?;
        Ok::<_, std::io::Error>(f)
    })?;
    std::io::copy(&mut File::open(p)?, &mut to)?;
    to.rewind()?;
    Ok(to)
}
pub fn read_at(f: &File, b: &mut [u8], at: u64) -> std::io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, b, at)
}
/// the closed room may read a folder without more: Landlock is told of it at each start (linux_room.rs)
pub fn may_read(_p: &Path, _below: &str) -> Result<(), String> {
    Ok(())
}

// ---------------------------------------------------------------- what a program does (far.rs)
/// when a program that starts now begins, in the kernel's own count since the PC was started
pub fn begins() -> u64 {
    // SAFETY: a number, and a record of two
    unsafe {
        let mut t: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t);
        let hz = libc::sysconf(libc::_SC_CLK_TCK).max(1) as u64;
        t.tv_sec as u64 * hz + t.tv_nsec as u64 * hz / 1_000_000_000
    }
}
/// when it began, what it read and what it wrote, in bytes
pub fn counted(pid: u32) -> Option<(u64, u64, u64)> {
    let t = std::fs::read_to_string(format!("/proc/{}/io", pid)).ok()?;
    let n = |k: &str| t.lines().find_map(|l| l.strip_prefix(k)?.trim().parse::<u64>().ok()).unwrap_or(0);
    Some((begun(pid), n("rchar:"), n("wchar:")))
}
pub fn command_line(pid: u32) -> String {
    let b = std::fs::read(format!("/proc/{}/cmdline", pid)).unwrap_or_default();
    String::from_utf8_lossy(&b).trim_end_matches('\0').replace('\0', " ")
}
/// the programs that have a connection to a web server just now
pub fn on_the_web() -> HashSet<u32> {
    let mut doors: HashSet<String> = HashSet::new();
    for f in ["/proc/net/tcp", "/proc/net/tcp6"] {
        for l in std::fs::read_to_string(f).unwrap_or_default().lines().skip(1) {
            let w: Vec<&str> = l.split_whitespace().collect();
            let Some((addr, port)) = w.get(2).and_then(|a| a.split_once(':')) else { continue };
            let here = addr.ends_with("7F") && addr.len() == 8 || addr == "00000000000000000000000001000000";
            if w.get(3) == Some(&"01") && matches!(port, "01BB" | "0050") && !here {
                doors.extend(w.get(9).map(|i| format!("socket:[{}]", i)));
            }
        }
    }
    let has = |p: &u32| std::fs::read_dir(format!("/proc/{}/fd", p)).into_iter().flatten().flatten().any(|e| std::fs::read_link(e.path()).is_ok_and(|t| doors.contains(&*t.to_string_lossy())));
    if doors.is_empty() { doors.iter().map(|_| 0).collect() } else { all().into_iter().map(|p| p.pid).filter(has).collect() }
}

/// is it a program or a script that a press could start? (On a disk of another system every file has the right to be started, so its first
/// letters count too)
pub fn may_be_started(p: &Path) -> bool {
    let right = std::fs::metadata(p).is_ok_and(|m| m.is_file() && std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0);
    let mut b = [0; 4];
    right && File::open(p).and_then(|mut f| f.read(&mut b)).is_ok_and(|n| b[..n] == *b"\x7fELF" || b[..n].starts_with(b"#!"))
}
/// this file is a program that its owner may start (a fetched one is not until it is said)
pub fn may_run(p: &Path) -> std::io::Result<()> {
    std::fs::set_permissions(p, std::os::unix::fs::PermissionsExt::from_mode(0o700))
}
/// a path with this system's own strokes in it
pub fn native(p: &str) -> String {
    p.into()
}
/// a place inside Vabrik's folder, as this source writes it ("app\\state")
pub fn rel(p: &str) -> PathBuf {
    PathBuf::from(p.replace('\\', "/"))
}
/// Node beside this Vabrik
pub fn node_in(llm: &Path) -> PathBuf {
    llm.join("runtime/node/bin/node")
}
/// Git is this PC's own here
pub fn git_in(llm: &Path) -> PathBuf {
    llm.join("runtime/git/bin/git")
}

// ---------------------------------------------------------------- the browser for pages (pagewin.rs)
/// Edge, Chrome or Chromium, from where they install themselves; never searched for by name
pub fn find_browser() -> Option<PathBuf> {
    ["/usr/bin/microsoft-edge", "/usr/bin/microsoft-edge-stable", "/usr/bin/google-chrome", "/usr/bin/google-chrome-stable", "/opt/google/chrome/chrome", "/usr/bin/chromium", "/usr/bin/chromium-browser", "/snap/bin/chromium"].iter().map(PathBuf::from).find(|p| p.is_file())
}

// ---------------------------------------------------------------- memory, and is anybody there?
fn meminfo(k: &str) -> Option<u64> {
    let t = std::fs::read_to_string("/proc/meminfo").ok()?;
    t.lines().find_map(|l| l.strip_prefix(k)?.trim().trim_end_matches(" kB").parse::<u64>().ok()).map(|n| n << 10)
}
/// free physical RAM in bytes
pub fn free_ram() -> Option<u64> {
    meminfo("MemAvailable:")
}
/// memory in use by all programs together, in bytes
pub fn used_ram() -> Option<u64> {
    Some(meminfo("MemTotal:")?.saturating_sub(free_ram()?))
}
/// how long nobody has touched this PC's mouse or keyboard. GNOME says it; without a desktop the last word in any terminal counts
pub fn idle_ms() -> u64 {
    let desk = std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some();
    if desk {
        let t = crate::util::exec_out("gdbus", &["call", "--session", "--dest", "org.gnome.Mutter.IdleMonitor", "--object-path", "/org/gnome/Mutter/IdleMonitor/Core", "--method", "org.gnome.Mutter.IdleMonitor.GetIdletime"], 3000);
        if let Some(n) = t.split_whitespace().find_map(|w| w.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().ok().filter(|_| w.ends_with(",)"))) {
            return n;
        }
        // (a desktop that says nothing: somebody may be there, whatever the terminals say)
        return 0;
    }
    let typed = |d: &str| std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().chars().next().is_some_and(|c| c.is_ascii_digit())).filter_map(|e| e.metadata().ok()?.accessed().ok()?.elapsed().ok()).min();
    match typed("/dev/pts") {
        Some(t) => t.as_millis() as u64,
        None => u64::MAX / 2,
    }
}
/// is there a driver for the graphics card with Vulkan?
pub fn has_vulkan() -> bool {
    // SAFETY: the system's own library, by its fixed name; it stays loaded
    !unsafe { libc::dlopen(c"libvulkan.so.1".as_ptr(), libc::RTLD_LAZY) }.is_null()
}
/// "<MB on the graphics card> <MB of memory>" of a running model
pub fn weighs(pid: u32) -> String {
    let t = std::fs::read_to_string(format!("/proc/{}/status", pid)).unwrap_or_default();
    let own = t.lines().find_map(|l| l.strip_prefix("VmRSS:")?.trim().trim_end_matches(" kB").parse::<u64>().ok()).unwrap_or(0) >> 10;
    format!("{} {}", card_memory_used().unwrap_or(0) >> 20, own)
}

// ---------------------------------------------------------------- letters
/// the letters a form or a joined pair stands for
pub fn plain(c: char) -> String {
    let t = icu_normalizer::ComposingNormalizerBorrowed::new_nfkc().normalize(c.encode_utf8(&mut [0; 4])).trim().to_string();
    if t.is_empty() { c.to_string() } else { t }
}
/// text in one of Windows' alphabets, by its number (the C library's own tables)
pub fn letters(b: &[u8], page: u32) -> Option<String> {
    let from = std::ffi::CString::new(match page { 10000 => "MACINTOSH".into(), 20866 => "KOI8-R".into(), 21866 => "KOI8-U".into(), 20932 => "EUC-JP".into(), 50220 => "ISO-2022-JP".into(), 65000 => "UTF-7".into(), 28591..=28606 => format!("ISO-8859-{}", page - 28590), 54936 => "GB18030".into(), p => format!("CP{}", p) }).ok()?;
    // SAFETY: iconv moves both places forward and counts both rooms down; what it wrote lies in `out`
    unsafe {
        let h = libc::iconv_open(c"UTF-8".as_ptr(), from.as_ptr());
        if h as isize == -1 {
            return None;
        }
        let mut out = vec![0u8; b.len() * 4 + 16];
        let (mut i, mut il) = (b.as_ptr() as *mut libc::c_char, b.len());
        let (mut o, mut ol) = (out.as_mut_ptr() as *mut libc::c_char, out.len());
        while il > 0 && ol >= 4 {
            if libc::iconv(h, &mut i, &mut il, &mut o, &mut ol) == usize::MAX && il > 0 {
                // (a byte that stands for nothing: the sign for that, and on)
                for x in "\u{fffd}".bytes() {
                    *o = x as libc::c_char;
                    o = o.add(1);
                }
                (i, il, ol) = (i.add(1), il - 1, ol - 3);
            }
        }
        libc::iconv_close(h);
        let n = out.len() - ol;
        out.truncate(n);
        String::from_utf8(out).ok()
    }
}

// ---------------------------------------------------------------- files, and what else is asked
/// another program has it
pub const BUSY: i32 = libc::EWOULDBLOCK;
fn lock(f: File) -> std::io::Result<File> {
    // SAFETY: a lock on a file that is open
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 { Ok(f) } else { Err(std::io::Error::last_os_error()) }
}
/// a file that says "one at a time": it is there as long as this is, and nobody else gets it meanwhile (BUSY)
pub struct Alone(PathBuf, #[allow(dead_code)] File);
impl Drop for Alone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
pub fn alone(p: &Path) -> std::io::Result<Alone> {
    loop {
        let f = lock(File::options().write(true).create(true).truncate(false).open(p)?)?;
        // (the one before took its file away between the two steps: this one has no name any more)
        if std::fs::metadata(p).is_ok_and(|m| f.metadata().is_ok_and(|g| (g.dev(), g.ino()) == (m.dev(), m.ino()))) {
            return Ok(Alone(p.into(), f));
        }
    }
}
/// to be looked at once more and written. (Linux keeps nobody else out: only programs that ask for the lock wait)
pub fn open_to_change(p: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    lock(File::options().read(true).write(true).custom_flags(libc::O_NOFOLLOW).open(p)?)
}
/// a folder itself, to give it another time
#[cfg(test)]
pub fn open_folder(p: &Path) -> std::io::Result<File> {
    File::open(p)
}
/// may things move on this screen?
pub fn moves() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| crate::util::exec_out("gsettings", &["get", "org.gnome.desktop.interface", "enable-animations"], 2000).trim() != "false")
}
/// this program ends now
pub fn end(code: i32) -> ! {
    std::process::exit(code)
}
/// (a program has its terminal here from the start)
pub fn attach_console() {}

// ---------------------------------------------------------------- sleep
/// `f` hears "resume" when this PC is back. That it goes to sleep is not said to every program; the clock tells afterwards: one of the two
/// goes on while the PC sleeps
pub fn on_power(f: fn(&'static str)) -> u32 {
    let clock = |which| {
        // SAFETY: a record of two numbers
        unsafe {
            let mut t: libc::timespec = std::mem::zeroed();
            libc::clock_gettime(which, &mut t);
            t.tv_sec as i64 * 1000 + t.tv_nsec as i64 / 1_000_000
        }
    };
    std::thread::spawn(move || {
        let slept = || clock(libc::CLOCK_BOOTTIME) - clock(libc::CLOCK_MONOTONIC);
        let mut before = slept();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let now = slept();
            if now - before > 2000 {
                f("suspend");
                f("resume");
            }
            before = now;
        }
    });
    0
}
/// this PC does not go to sleep by itself while `on`. systemd is asked by a program that lives as long as this is wanted
pub fn keep_awake(on: bool) -> u32 {
    static HELD: Mutex<Option<std::process::Child>> = Mutex::new(None);
    let mut h = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(mut c) = h.take() {
        kill_tree(c.id());
        let _ = c.wait();
    }
    if on {
        let mut c = Command::new("systemd-inhibit");
        c.args(["--what=idle:sleep", "--who=Vabrik", "--why=Models are at work", "--mode=block", "sleep", "infinity"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        *h = quiet(&mut c, false).spawn().ok();
        if let Some(c) = h.as_ref() {
            tie_to_app(c.id());
        }
    }
    0
}

// ---------------------------------------------------------------- what lies where
/// Vabrik's own Python, and what is called where that is missing
pub fn python_in(llm: &Path) -> PathBuf {
    llm.join("runtime/python/bin/python3")
}
pub const PYTHON: (&str, &[&str]) = ("python3", &[]);
pub fn bash_in(_llm: &Path) -> PathBuf {
    "/bin/bash".into()
}
/// the program that takes the words out of a PDF (Ubuntu's poppler-utils)
pub fn pdf_words(_llm: &Path) -> PathBuf {
    "/usr/bin/pdftotext".into()
}
pub const PDF_WORDS: &[&str] = &["pdftotext"];
/// the known answer of a task in a test pack (score.rs), as it is started in the task's folder
pub const CHECK: &str = "./check.sh";
