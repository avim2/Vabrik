// Taking Vabrik off a PC: `vabrik.exe --remove`, which Windows' list of apps starts, and the entry in that list. It takes the program. Chats,
// models and sign-ins go only when they are asked for one by one, and stay where they are otherwise: a later setup in the same folder goes on with them.
//
// What it never does: touch anything outside its folder (projects, the programs of others), delete something in the folder that is not
// Vabrik's (it goes by the list PARTS; a file it does not know stays, and so does a project somebody keeps in app\workspace), or go through a
// link into another place: of a link only the link itself goes. A folder that does not look like an installed Vabrik is refused.
use crate::install::{DESK_EXE, INSTALLED, NAMES, OLD_EXE, closed, gb, mark, names};
use crate::util::{comps_lower, hidden, rand_hex, read_json, str_of};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Registry::{self as reg, HKEY};
use windows_sys::Win32::System::Threading as thr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    Program,
    Chats,
    Models,
    SignIns,
}
use Of::*;

/// what lies in a Vabrik folder and whose it is. The longest name that fits counts; `*` = names that begin like this
const PARTS: &[(&str, Of)] = &[
    ("~od-new", Program),
    ("~od-old", Program),
    ("__pycache__", Program),
    ("Back to normal.cmd", Program),
    ("bench", Program),
    ("bin", Program),
    ("chain", Program),
    ("claude-signin.cmd", Program),
    ("codex-signin.cmd", Program),
    ("dl", Program),
    ("lab", Program),
    ("licences.txt", Program),
    ("phone", Program),
    ("pi", Program),
    ("rocm-*", Program),
    ("runtime", Program),
    ("app/extensions", Program),
    ("app/logs", Program),
    // what runs a model stays with the models: without its engine and its card none of them starts
    ("models", Models),
    ("llama.cpp*", Models),
    ("sd.cpp*", Models),
    ("app/cards", Models),
    ("lab/configs.json", Models),
    ("voice", Models),
    ("library", Models),
    ("app/state", Chats),
    // a newer version that was fetched (renew.rs)
    ("app/state/renew", Program),
    ("app/sessions", Chats),
    ("pi/agent", Chats),
    ("state", Chats),
    ("state/claude/.credentials.json", SignIns),
    ("state/claude/.claude.json", SignIns),
    ("state/codex/auth.json", SignIns),
    ("pi/agent/auth.json", SignIns),
    ("app/state/research-keys.json", SignIns),
    // this PC's key and the phones and PCs that were paired with it
    ("app/state/nodes", SignIns),
    ("app/state/control", SignIns),
    // the keys for paid services
    ("app/state/service/keys.dat", SignIns),
    // the key for notices through Google, and the phones' addresses there
    ("app/state/push", SignIns),
];
fn of(rel: &str) -> Option<Of> {
    let fits = |p: &str| match p.strip_suffix('*') {
        Some(start) => rel.starts_with(start),
        None => rel == p || rel.strip_prefix(p).is_some_and(|r| r.starts_with('/')),
    };
    PARTS.iter().filter(|p| fits(p.0)).max_by_key(|p| p.0.len()).map(|p| p.1)
}
/// something in there belongs elsewhere than the folder itself
fn mixed(rel: &str) -> bool {
    PARTS.iter().any(|p| p.0.strip_prefix(rel).is_some_and(|r| r.starts_with('/')))
}

/// what goes along with the program
#[derive(Clone, Copy, Default, Debug)]
pub struct Also {
    pub chats: bool,
    pub models: bool,
    pub signins: bool,
}
impl Also {
    fn takes(&self, o: Of) -> bool {
        match o {
            Program => true,
            Chats => self.chats,
            Models => self.models,
            SignIns => self.signins,
        }
    }
}

/// is that a Vabrik that was installed? Everything here goes by this answer
pub fn ours(dir: &Path) -> Result<(), String> {
    let no = |why: &str| Err(format!("Nothing was removed. {} {}", dir.display(), why));
    if !dir.is_absolute() || dir.parent().is_none() {
        return no("is not a folder of its own.");
    }
    for p in [dir.to_path_buf(), dir.join("desk"), dir.join("app")] {
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_symlink() => return no("is, or holds, a link to another place. Delete it by hand."),
            Ok(m) if m.is_dir() => {}
            _ => return no("holds no installed Vabrik."),
        }
    }
    if !read_json(&dir.join(INSTALLED)).is_some_and(|v| NAMES.contains(&str_of(&v, "program"))) || ![DESK_EXE, OLD_EXE].iter().any(|e| dir.join(e).is_file()) || !dir.join("llmroot.py").is_file() {
        return no("holds no installed Vabrik.");
    }
    if [".git", "desk/.git", "desk/Cargo.toml", "desk/src"].iter().any(|f| dir.join(f).exists()) {
        return no("holds the source of Vabrik, not only the program. Delete it by hand.");
    }
    Ok(())
}

/// programs that run from in there (this one is not among them: it runs from a copy)
fn running(dir: &Path) -> Vec<String> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let real = std::fs::canonicalize(dir).map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"))).unwrap_or(dir.into());
    let mut v = vec![];
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = all != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE && Process32FirstW(all, &mut e) != 0;
        while more {
            let h = thr::OpenProcess(thr::PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID);
            if !h.is_null() {
                let (mut b, mut n) = ([0u16; 1024], 1024u32);
                if thr::QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n) != 0 {
                    let p = PathBuf::from(String::from_utf16_lossy(&b[..n as usize]));
                    if crate::util::inside(&p, dir) || crate::util::inside(&p, &real) {
                        v.push(p.file_name().unwrap_or_default().to_string_lossy().into_owned());
                    }
                }
                CloseHandle(h);
            }
            more = Process32NextW(all, &mut e) != 0;
        }
        CloseHandle(all);
    }
    v.sort();
    v.dedup();
    v
}

/// one file, one folder with everything in it, or one link without what it leads to
fn gone(p: &Path) -> Result<(), String> {
    let m = match std::fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        m => m.map_err(|e| format!("{}: {}", p.display(), e))?,
    };
    let mut n = 0;
    loop {
        // (remove_dir_all does not go through links either)
        let r = if m.is_symlink() { std::fs::remove_dir(p).or_else(|_| std::fs::remove_file(p)) } else if m.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        match r {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if n < 8 => {
                n += 1;
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            Err(e) => return Err(format!("{} could not be deleted: {}", p.display(), e)),
        }
    }
}

/// `rel` with everything in it, as far as `also` says; what stays is noted. True = nothing of it is left
fn clear(dir: &Path, rel: &str, also: Also, stays: &mut Vec<String>) -> Result<bool, String> {
    let p = dir.join(rel);
    let Ok(m) = std::fs::symlink_metadata(&p) else { return Ok(true) };
    let low = rel.to_lowercase();
    if mixed(&low) && m.is_dir() && !m.is_symlink() {
        let mut all = true;
        for n in names(&p)? {
            all &= clear(dir, &format!("{}/{}", rel, n.to_string_lossy()), also, stays)?;
        }
        return Ok(all && std::fs::remove_dir(&p).is_ok());
    }
    if of(&low).is_some_and(|o| also.takes(o)) {
        return gone(&p).map(|_| true);
    }
    // (an empty folder is nothing that anybody keeps)
    if m.is_dir() && !m.is_symlink() && std::fs::remove_dir(&p).is_ok() {
        return Ok(true);
    }
    stays.push(rel.into());
    Ok(false)
}

/// what is left in the folder, one name each
pub fn remove(dir: &Path, also: Also) -> Result<Vec<String>, String> {
    use std::os::windows::fs::OpenOptionsExt;
    ours(dir)?;
    closed(dir)?;
    let open = running(dir);
    if !open.is_empty() {
        return Err(format!("Nothing was removed. From that folder these are still running: {}. Close Vabrik first.", open.join(", ")));
    }
    let mut stays = vec![];
    {
        let one = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).custom_flags(0x0400_0000).open(dir.join("~od-lock"));
        let _one = one.map_err(|e| if e.raw_os_error() == Some(32) { "Nothing was removed. A setup is working in that folder.".to_string() } else { format!("Nothing was removed: {}", e) })?;
        let half = |e: String| format!("{}. Part of Vabrik is still there. Close what uses that folder, or restart this PC, and remove it again.", e);
        // what `ours` asks for goes last, so that a removal that was cut off can be started again
        let last = ["desk", "llmroot.py", "~od-lock"];
        for n in names(dir)?.iter().map(|n| n.to_string_lossy().into_owned()).filter(|n| !last.contains(&n.to_lowercase().as_str()) && !n.starts_with(INSTALLED)) {
            clear(dir, &n, also, &mut stays).map_err(half)?;
        }
        let exe = dir.join(DESK_EXE);
        for n in names(&dir.join("desk"))?.into_iter().map(|n| dir.join("desk").join(n)).filter(|n| !crate::util::same_path(n, &exe)).chain([exe.clone(), dir.join("desk"), dir.join("llmroot.py")]) {
            gone(&n).map_err(half)?;
        }
        if stays.is_empty() {
            for n in names(dir)?.iter().filter(|n| n.to_string_lossy().starts_with(INSTALLED)) {
                gone(&dir.join(n)).map_err(half)?;
            }
        } else {
            // the mark stays, so that a later setup takes the folder for the one it is and goes on with what is in it
            mark(dir, false, false).map_err(half)?;
        }
    }
    let _ = std::fs::remove_dir(dir); // (only when it is empty)
    Ok(stays)
}

/// what stays, in words
fn told(dir: &Path, stays: &[String]) -> String {
    if stays.is_empty() {
        return "Vabrik is removed.".into();
    }
    let has = |o: Of| stays.iter().any(|s| of(&s.to_lowercase()) == Some(o));
    let mut v: Vec<String> = [(Chats, "chats and settings"), (Models, "models and voices"), (SignIns, "sign-ins")].into_iter().filter(|x| has(x.0)).map(|x| x.1.into()).collect();
    v.extend(stays.iter().filter(|s| of(&s.to_lowercase()).is_none()).map(|s| s.replace('/', "\\")));
    format!("Vabrik is removed. In {} there still is: {}. Install Vabrik into that folder again to go on with it, or delete the folder.", dir.display(), v.join(", "))
}

/// bytes of a kind, without what a link leads to
fn size(dir: &Path, o: Of) -> u64 {
    fn walk(p: &Path, rel: &str, o: Of) -> u64 {
        match std::fs::symlink_metadata(p) {
            Ok(m) if m.is_symlink() => 0,
            Ok(m) if m.is_dir() => names(p).unwrap_or_default().iter().map(|n| walk(&p.join(n), &format!("{}/{}", rel, n.to_string_lossy().to_lowercase()), o)).sum(),
            Ok(m) if of(rel) == Some(o) => m.len().max(1),
            _ => 0,
        }
    }
    names(dir).unwrap_or_default().iter().map(|n| walk(&dir.join(n), &n.to_string_lossy().to_lowercase(), o)).sum()
}

// ---------------------------------------------------------------- Windows' list of apps (this account's own)
const LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// two Vabriks in two folders are two entries
fn key(dir: &Path) -> String {
    key_as("Vabrik", dir)
}
/// the same folder's entry from the time when it was called Open Desk
fn old_key(dir: &Path) -> String {
    key_as("OpenDesk", dir)
}
fn key_as(name: &str, dir: &Path) -> String {
    format!(r"{}\{}-{}", LIST, name, Sha256::digest(comps_lower(dir).join("\\")).iter().take(4).map(|b| format!("{:02x}", b)).collect::<String>())
}
fn entry(dir: &Path, bytes: u64, version: &str) -> (Vec<(&'static str, String)>, Vec<(&'static str, u32)>) {
    let (exe, at) = (dir.join(DESK_EXE).to_string_lossy().replace('/', "\\"), dir.to_string_lossy().into_owned());
    let texts = vec![
        ("DisplayName", "Vabrik".into()),
        ("DisplayVersion", version.into()),
        ("Publisher", "Vabrik".into()),
        ("InstallLocation", at),
        ("DisplayIcon", exe.clone()),
        ("UninstallString", format!("\"{}\" --remove", exe)),
        ("QuietUninstallString", format!("\"{}\" --remove --quiet", exe)),
    ];
    (texts, vec![("NoModify", 1), ("NoRepair", 1), ("EstimatedSize", (bytes / 1024).min(u32::MAX as u64) as u32)])
}
pub fn list(root: HKEY, dir: &Path, bytes: u64) -> Result<(), String> {
    list_as(root, dir, bytes, crate::renew::VERSION)
}
fn list_as(root: HKEY, dir: &Path, bytes: u64, version: &str) -> Result<(), String> {
    let bad = |c: u32| format!("Vabrik could not be put into Windows' list of apps: {}", std::io::Error::from_raw_os_error(c as i32));
    let (texts, numbers) = entry(dir, bytes, version);
    unsafe {
        let mut k: HKEY = std::ptr::null_mut();
        let c = reg::RegCreateKeyExW(root, wide(&key(dir)).as_ptr(), 0, std::ptr::null(), 0, reg::KEY_SET_VALUE, std::ptr::null(), &mut k, std::ptr::null_mut());
        if c != 0 {
            return Err(bad(c));
        }
        let mut c = 0;
        for (n, v) in texts {
            let v = wide(&v);
            c = c.max(reg::RegSetValueExW(k, wide(n).as_ptr(), 0, reg::REG_SZ, v.as_ptr() as *const u8, v.len() as u32 * 2));
        }
        for (n, v) in numbers {
            c = c.max(reg::RegSetValueExW(k, wide(n).as_ptr(), 0, reg::REG_DWORD, &v as *const u32 as *const u8, 4));
        }
        reg::RegCloseKey(k);
        if c != 0 {
            return Err(bad(c));
        }
        // (one folder, one entry)
        match reg::RegDeleteTreeW(root, wide(&old_key(dir)).as_ptr()) {
            0 | 2 => Ok(()),
            c => Err(bad(c)),
        }
    }
}
/// the small update makes no entry, but one that is there says the version that is there now, and one that still says Open Desk becomes one that says Vabrik
pub fn relist(root: HKEY, dir: &Path, version: &str) -> Result<(), String> {
    let kb = |key: String| {
        let (mut kb, mut len) = (0u32, 4u32);
        (unsafe { reg::RegGetValueW(root, wide(&key).as_ptr(), wide("EstimatedSize").as_ptr(), reg::RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut kb as *mut u32 as *mut _, &mut len) } == 0).then_some(kb)
    };
    match kb(key(dir)).or_else(|| kb(old_key(dir))) {
        Some(kb) => list_as(root, dir, kb as u64 * 1024, version),
        None => Ok(()),
    }
}
/// the folders in which Vabrik is, as that list says
pub fn listed(root: HKEY) -> Vec<PathBuf> {
    use std::ptr::null_mut as nul;
    let mut v = vec![];
    unsafe {
        let mut k: HKEY = nul();
        if reg::RegOpenKeyExW(root, wide(LIST).as_ptr(), 0, reg::KEY_READ, &mut k) != 0 {
            return v;
        }
        for i in 0.. {
            let (mut n, mut len) = ([0u16; 256], 256u32);
            // (234: a name longer than 255 letters is none of ours)
            match reg::RegEnumKeyExW(k, i, n.as_mut_ptr(), &mut len, nul(), nul(), nul(), nul()) {
                0 => {}
                234 => continue,
                _ => break,
            }
            let name = String::from_utf16_lossy(&n[..len as usize]);
            let (mut b, mut len) = ([0u16; 300], 600u32);
            if ["Vabrik-", "OpenDesk-"].iter().any(|n| name.starts_with(n)) && reg::RegGetValueW(k, wide(&name).as_ptr(), wide("InstallLocation").as_ptr(), reg::RRF_RT_REG_SZ, nul(), b.as_mut_ptr() as *mut _, &mut len) == 0 {
                v.push(PathBuf::from(String::from_utf16_lossy(&b[..(len as usize / 2).saturating_sub(1)])));
            }
        }
        reg::RegCloseKey(k);
    }
    v
}
fn unlist(root: HKEY, dir: &Path) -> Result<(), String> {
    for k in [key(dir), old_key(dir)] {
        match unsafe { reg::RegDeleteTreeW(root, wide(&k).as_ptr()) } {
            0 | 2 => {} // (2: it is not in there)
            c => return Err(format!("Windows' list of apps still names it: {}", std::io::Error::from_raw_os_error(c as i32))),
        }
    }
    Ok(())
}
pub const REAL: HKEY = reg::HKEY_CURRENT_USER;

/// the entry in the Start menu, when it is this folder's
fn no_menu(dir: &Path, place: &str) -> Result<(), String> {
    let [exe, old] = [DESK_EXE, OLD_EXE].map(|e| dir.join(e).to_string_lossy().replace('/', "\\").replace('\'', "''"));
    let ps = format!(
        "$ErrorActionPreference='Stop'; foreach ($n in 'Vabrik.lnk','Open Desk.lnk') {{ $p=Join-Path ({}) $n; if (Test-Path -LiteralPath $p) {{ if ((New-Object -ComObject WScript.Shell).CreateShortcut($p).TargetPath -in '{}','{}') {{ Remove-Item -LiteralPath $p }} }} }}",
        place, exe, old
    );
    let o = hidden(std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps])).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err("The entry in the Start menu could not be deleted.".into()) }
}

// ---------------------------------------------------------------- the questions, in Windows' own boxes
use windows_sys::Win32::UI::WindowsAndMessaging as wm;
pub fn ask(text: &str, how: u32) -> i32 {
    unsafe { wm::MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Remove Vabrik").as_ptr(), how | wm::MB_SETFOREGROUND) }
}
/// None = the owner thought better of it
fn questions(dir: &Path) -> Option<Also> {
    if ask(&format!("Remove Vabrik from this PC?\n\n{}\n\nYour projects' own folders are not touched. You are asked about chats, models and sign-ins next.", dir.display()), wm::MB_OKCANCEL | wm::MB_ICONQUESTION | wm::MB_DEFBUTTON2) != wm::IDOK {
        return None;
    }
    let one = |o: Of, text: &dyn Fn(u64) -> String| match size(dir, o) {
        0 => Some(false),
        n => match ask(&format!("{}\n\nNo: they stay in the folder.", text(n)), wm::MB_YESNOCANCEL | wm::MB_ICONQUESTION | wm::MB_DEFBUTTON2) {
            wm::IDYES => Some(true),
            wm::IDNO => Some(false),
            _ => None,
        },
    };
    Some(Also {
        chats: one(Chats, &|_| "Delete your chats and settings too?\n\nThe records of your projects go with them, and work of helpers that was not taken over into a project yet.".into())?,
        models: one(Models, &|n| format!("Delete the models and voices too? They take {}.", gb(n)))?,
        signins: one(SignIns, &|_| "Delete the sign-ins too?\n\nThat is Claude, Codex, the keys of search services and of the notices through Google, and the phones and PCs you paired.".into())?,
    })
}

const COPY: &str = "vabrik-remove-";
/// a program cannot delete itself: a copy in the folder for temporary files does it, and that copy goes when it is done
fn from_a_copy(dir: &Path, args: &[String]) -> Result<(), String> {
    let e = |x: std::io::Error| format!("Nothing was removed: {}", x);
    let to = std::env::temp_dir().join(format!("{}{}", COPY, rand_hex(8)));
    std::fs::create_dir(&to).map_err(e)?;
    let exe = to.join("vabrik.exe");
    std::fs::copy(std::env::current_exe().map_err(e)?, &exe).map_err(e)?;
    let rest = args.iter().filter(|a| ["--quiet", "--chats", "--models", "--sign-ins", "--no-shortcut"].contains(&a.as_str()));
    std::process::Command::new(exe).current_dir(&to).args(["--remove", "--dir"]).arg(dir).args(["--after", &std::process::id().to_string()]).args(rest).spawn().map_err(e)?;
    Ok(())
}
fn copy_goes() {
    let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) else { return };
    if d.parent().is_some_and(|p| crate::util::same_path(p, &std::env::temp_dir())) && d.file_name().is_some_and(|n| n.to_string_lossy().starts_with(COPY)) {
        let ps = format!("Wait-Process -Id {} -Timeout 60 -ErrorAction SilentlyContinue; Start-Sleep 1; Remove-Item -LiteralPath '{}' -Recurse -Force", std::process::id(), d.to_string_lossy().replace('\'', "''"));
        let _ = hidden(std::process::Command::new("powershell.exe").current_dir(std::env::temp_dir()).args(["-NoProfile", "-NonInteractive", "-Command", &ps])).spawn();
    }
}

/// `--remove [--dir <folder>] [--quiet [--chats] [--models] [--sign-ins]] [--no-shortcut]`. Quiet asks nothing and keeps what is not named;
/// --no-shortcut leaves the Start menu and Windows' list alone, as in the setup
pub fn main(args: &[String]) -> i32 {
    let has = |k: &str| args.iter().any(|a| a == k);
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let quiet = has("--quiet");
    if quiet {
        crate::attach_console();
    }
    let dir = get("--dir").map(PathBuf::from).unwrap_or_else(crate::util::find_llmroot);
    let say = |ok: bool, t: &str| match (quiet, ok) {
        (true, true) => println!("{}", t),
        (true, false) => eprintln!("{}", t),
        _ => drop(ask(t, if ok { wm::MB_ICONINFORMATION } else { wm::MB_ICONWARNING })),
    };
    if let Err(e) = ours(&dir) {
        say(false, &e);
        return 1;
    }
    if std::env::current_exe().is_ok_and(|e| crate::util::inside(&e, &dir)) {
        return from_a_copy(&dir, args).map(|_| 0).unwrap_or_else(|e| {
            say(false, &e);
            1
        });
    }
    // the one that started this copy has to be gone
    if let Some(id) = get("--after").and_then(|s| s.parse().ok()) {
        unsafe {
            let h = thr::OpenProcess(0x0010_0000, 0, id); // SYNCHRONIZE
            if !h.is_null() {
                thr::WaitForSingleObject(h, 20_000);
                CloseHandle(h);
            }
        }
    }
    // what max mode switched off goes back on first: afterwards nobody would know how it was (maxmode.rs)
    if let Err(e) = crate::maxmode::normal(&dir) {
        say(false, &e);
        return 1;
    }
    let also = if quiet { Some(Also { chats: has("--chats"), models: has("--models"), signins: has("--sign-ins") }) } else { questions(&dir) };
    let code = match also {
        None => 2,
        Some(also) => {
            let mut r = remove(&dir, also);
            while !quiet && r.as_ref().is_err_and(|e| ask(e, wm::MB_RETRYCANCEL | wm::MB_ICONWARNING) == wm::IDRETRY) {
                r = remove(&dir, also);
            }
            match r {
                Ok(stays) => {
                    let mut t = told(&dir, &stays);
                    if !has("--no-shortcut") {
                        for e in [unlist(REAL, &dir), crate::onpath::put(REAL, &dir, false), no_menu(&dir, "[Environment]::GetFolderPath('Programs')")].into_iter().filter_map(Result::err) {
                            t = format!("{}\n\n{}", t, e);
                        }
                    }
                    say(true, &t);
                    0
                }
                Err(e) => {
                    if quiet {
                        say(false, &e);
                    }
                    1
                }
            }
        }
    };
    copy_goes();
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let d = std::env::temp_dir().join(format!("odr-{}", rand_hex(3)));
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn put(d: &Path, files: &[&str]) {
        for f in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
    }
    fn link(at: &Path, to: &Path) {
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        assert!(crate::util::hidden(&mut std::process::Command::new("cmd")).args(["/c", "mklink", "/J"]).arg(at).arg(to).output().unwrap().status.success());
    }
    /// every file, a link as itself
    fn all(d: &Path) -> BTreeSet<String> {
        fn walk(d: &Path, at: &Path, v: &mut BTreeSet<String>) {
            for x in std::fs::read_dir(at).unwrap().flatten() {
                let (p, m) = (x.path(), x.metadata().unwrap());
                if m.is_dir() && !m.is_symlink() {
                    walk(d, &p, v);
                } else if !x.file_name().to_string_lossy().starts_with(INSTALLED) {
                    v.insert(p.strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/"));
                }
            }
        }
        let mut v = BTreeSet::new();
        walk(d, d, &mut v);
        v
    }
    const PROGRAM: &[&str] = &["desk/vabrik.exe", "desk/extensions/a.mjs", "llmroot.py", "LICENCES.txt", "pi/node_modules/a.js", "pi/package.json", "runtime/git/cmd/git.exe", "rocm-10.0/bin/a.dll", "app/extensions/approve.ts",
        "app/logs/a.log", "lab/qlab.py", "chain/qchain.py", "phone/vabrik-phone.apk", "dl/a.zip", "claude-signin.cmd"];
    const CHATS: &[&str] = &["app/sessions/a.jsonl", "app/state/projects/p1/p.json", "app/state/worktrees/p1/a/.git", "state/claude/projects/a/b.jsonl", "state/codex/config.toml", "pi/agent/settings.json"];
    const MODELS: &[&str] = &["models/A/a.gguf", "llama.cpp-vulkan-b200/llama-server.exe", "sd.cpp-vulkan-b1/sd-server.exe", "app/cards/a.json", "voice/models/model.onnx", "library/w.zim", "lab/configs.json"];
    const SIGNINS: &[&str] = &["state/claude/.credentials.json", "state/claude/.claude.json", "state/codex/auth.json", "pi/agent/auth.json", "app/state/research-keys.json", "app/state/service/keys.dat", "app/state/nodes/identity.json", "app/state/push/sender.dat"];
    fn used(to: &Path) {
        for v in [PROGRAM, CHATS, MODELS, SIGNINS] {
            put(to, v);
        }
        mark(to, true, false).unwrap();
    }

    #[test]
    fn it_takes_the_program_and_what_was_named_and_nothing_else() {
        let d = Dir::new();
        // somebody's own things: outside, reached through links from inside; and inside, where the setup made no such file
        let out = d.0.join("outside");
        put(&out, &["project/main.rs", "more models/b.gguf"]);
        let far = all(&out);
        let own = ["app/workspace/Mine/a.txt", "my notes.txt", "app/other/b.txt"];
        for n in 0..8 {
            let also = Also { chats: n & 1 != 0, models: n & 2 != 0, signins: n & 4 != 0 };
            let to = d.0.join(format!("a {}", n));
            used(&to);
            put(&to, &own);
            link(&to.join("app/state/worktrees/p1/a/node_modules"), &out.join("project"));
            link(&to.join("models/far"), &out.join("more models"));
            link(&to.join("runtime/here"), &out);
            // (git writes such files)
            let ro = to.join("runtime/git/cmd/git.exe");
            let mut p = std::fs::metadata(&ro).unwrap().permissions();
            p.set_readonly(true);
            std::fs::set_permissions(&ro, p).unwrap();
            let stays = remove(&to, also).unwrap();
            let mut want: BTreeSet<String> = own.iter().map(|s| s.to_string()).collect();
            for (kept, files, l) in [(!also.chats, CHATS, "app/state/worktrees/p1/a/node_modules"), (!also.models, MODELS, "models/far"), (!also.signins, SIGNINS, "")] {
                if kept {
                    want.extend(files.iter().chain(&[l]).filter(|s| !s.is_empty()).map(|s| s.to_string()));
                }
            }
            assert_eq!(all(&to), want, "{:?}", also);
            assert_eq!(all(&out), far, "{:?}: something outside is gone", also);
            let t = told(&to, &stays);
            assert!(t.contains("app\\workspace") && t.contains("my notes.txt") && t.contains("chats and settings") == !also.chats && t.contains("models and voices") == !also.models && t.contains("sign-ins") == !also.signins, "{}", t);
            // it is no installed one any more, but a setup goes on in it
            assert!(ours(&to).is_err() && read_json(&to.join(INSTALLED)).unwrap()["done"] == serde_json::json!(false));
            assert_eq!(crate::install::check(&to, 1), Ok(true));
        }
        // with nothing of anybody's in it the folder goes too
        let to = d.0.join("last");
        used(&to);
        std::fs::create_dir_all(to.join("app/workspace")).unwrap();
        assert_eq!(remove(&to, Also { chats: true, models: true, signins: true }), Ok(vec![]));
        assert!(!to.exists() && told(&to, &[]) == "Vabrik is removed.");
    }

    #[test]
    fn any_other_folder_is_refused_and_stays_as_it_is() {
        let d = Dir::new();
        let every = Also { chats: true, models: true, signins: true };
        let no = |to: &Path, says: &str| {
            // (never through the drive itself)
            let look = || if to.starts_with(&d.0) && to.is_dir() { all(to) } else { BTreeSet::new() };
            let was = look();
            let e = remove(to, every).unwrap_err();
            assert!(e.contains(says) && e.starts_with("Nothing was removed") && look() == was, "{} {}", to.display(), e);
        };
        let new = |n: &str| {
            let to = d.0.join(n);
            used(&to);
            to
        };
        no(Path::new("C:\\"), "not a folder of its own");
        no(Path::new("desk"), "not a folder of its own");
        no(&d.0.join("none"), "holds no installed Vabrik");
        // no mark of ours (a Vabrik that was put together by hand, as the owner's), or somebody else's
        let to = new("a");
        std::fs::remove_file(to.join(INSTALLED)).unwrap();
        no(&to, "holds no installed Vabrik");
        std::fs::write(to.join(INSTALLED), r#"{"program": "Another"}"#).unwrap();
        no(&to, "holds no installed Vabrik");
        for f in ["desk/vabrik.exe", "llmroot.py"] {
            let to = new(&format!("b{}", f.len()));
            std::fs::remove_file(to.join(f)).unwrap();
            no(&to, "holds no installed Vabrik");
        }
        let to = new("c");
        put(&to, &["desk/Cargo.toml"]);
        no(&to, "holds the source");
        // a link in the place of the folder, or of one that everything is looked up in
        let to = new("d");
        link(&d.0.join("e"), &to);
        no(&d.0.join("e"), "a link to another place");
        std::fs::rename(to.join("app"), d.0.join("app")).unwrap();
        link(&to.join("app"), &d.0.join("app"));
        no(&to, "a link to another place");
        assert!(d.0.join("app/state/projects/p1/p.json").is_file());
        // a setup at work there
        let to = new("f");
        use std::os::windows::fs::OpenOptionsExt;
        let one = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(to.join("~od-lock")).unwrap();
        assert!(remove(&to, every).unwrap_err().contains("A setup is working"));
        drop(one);
        // a program from there is running: its own window's, or a model's
        for f in ["desk/vabrik.exe", "llama.cpp-vulkan-b200/llama-server.exe"] {
            let to = new(&format!("g{}", f.len()));
            std::fs::copy(r"C:\Windows\System32\PING.EXE", to.join(f)).unwrap();
            let mut ch = std::process::Command::new(to.join(f)).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
            let (r, was) = (remove(&to, every), all(&to).len());
            let _ = (ch.kill(), ch.wait());
            assert!(r.as_ref().is_err_and(|e| e.contains("Close")) && was == PROGRAM.len() + CHATS.len() + MODELS.len() + SIGNINS.len(), "{:?} {}", r, was);
        }
    }

    #[test]
    fn a_removal_that_was_held_up_can_be_started_again() {
        let d = Dir::new();
        let to = d.0.join("a b");
        used(&to);
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(to.join("runtime/git/cmd/git.exe")).unwrap();
        let e = remove(&to, Also::default()).unwrap_err();
        assert!(e.contains("Part of Vabrik is still there") && ours(&to).is_ok(), "{}", e);
        drop(held);
        assert!(remove(&to, Also::default()).is_ok() && !to.join("runtime").exists() && to.join("models/A/a.gguf").is_file());
    }

    #[test]
    fn windows_list_gets_one_entry_and_loses_only_that() {
        // a registry file of the test's own, which no other program sees: never this account's real one
        let d = Dir::new();
        let mut root: HKEY = std::ptr::null_mut();
        assert_eq!(unsafe { reg::RegLoadAppKeyW(wide(&d.0.join("own.dat").to_string_lossy()).as_ptr(), &mut root, reg::KEY_ALL_ACCESS, reg::REG_PROCESS_APPKEY, 0) }, 0);
        let get = |to: &Path, n: &str| {
            let (mut b, mut len) = ([0u16; 300], 600u32);
            let c = unsafe { reg::RegGetValueW(root, wide(&key(to)).as_ptr(), wide(n).as_ptr(), reg::RRF_RT_REG_SZ | reg::RRF_RT_REG_DWORD, std::ptr::null_mut(), b.as_mut_ptr() as *mut _, &mut len) };
            (c == 0).then(|| if len == 4 && n != "DisplayName" { (b[0] as u32 | (b[1] as u32) << 16).to_string() } else { String::from_utf16_lossy(&b[..len as usize / 2 - 1]) })
        };
        let (a, b) = (Path::new(r"D:\Vabrik"), Path::new(r"C:\Users\Jürgen\Vabrik"));
        for x in [a, b, a] {
            list(root, x, 3 << 30).unwrap();
        }
        assert_eq!(get(a, "DisplayName").as_deref(), Some("Vabrik"));
        assert_eq!(get(a, "UninstallString").as_deref(), Some(r#""D:\Vabrik\desk\vabrik.exe" --remove"#));
        assert_eq!(get(b, "InstallLocation").as_deref(), Some(r"C:\Users\Jürgen\Vabrik"));
        assert_eq!((get(b, "EstimatedSize").as_deref(), get(b, "NoModify").as_deref()), (Some("3145728"), Some("1")));
        let mut l = listed(root);
        l.sort();
        assert_eq!(l, [b, a]);
        // (however the folder is written)
        unlist(root, Path::new(r"d:\vabrik\")).unwrap();
        assert!(get(a, "DisplayName").is_none() && get(b, "DisplayName").is_some() && listed(root) == [b]);
        assert_eq!(unlist(root, a), Ok(()));
        // an entry from the time when it was called Open Desk: known, and the small update turns it into one of today, with its size
        let was = |d: &Path| unsafe {
            let mut k: HKEY = std::ptr::null_mut();
            assert_eq!(reg::RegCreateKeyExW(root, wide(&old_key(d)).as_ptr(), 0, std::ptr::null(), 0, reg::KEY_SET_VALUE, std::ptr::null(), &mut k, std::ptr::null_mut()), 0);
            let (at, kb) = (wide(&d.to_string_lossy()), 4711u32);
            assert_eq!(reg::RegSetValueExW(k, wide("InstallLocation").as_ptr(), 0, reg::REG_SZ, at.as_ptr() as *const u8, at.len() as u32 * 2), 0);
            assert_eq!(reg::RegSetValueExW(k, wide("EstimatedSize").as_ptr(), 0, reg::REG_DWORD, &kb as *const u32 as *const u8, 4), 0);
            reg::RegCloseKey(k);
        };
        let c = Path::new(r"D:\OpenDesk");
        assert!(relist(root, c, "0.9.1").is_ok() && listed(root) == [b]);
        was(c);
        assert_eq!(listed(root).len(), 2);
        relist(root, c, "0.9.1").unwrap();
        // the next update: the same entry, with the version that is there then (or that came back)
        for v in ["0.9.2", "0.9.1"] {
            assert!(relist(root, c, v).is_ok() && get(c, "DisplayVersion").as_deref() == Some(v) && listed(root).len() == 2);
        }
        assert_eq!((get(c, "DisplayName").as_deref(), get(c, "EstimatedSize").as_deref(), listed(root).len()), (Some("Vabrik"), Some("4711"), 2));
        was(c);
        list(root, c, 1 << 30).unwrap();
        assert_eq!(listed(root).len(), 2);
        was(c);
        unlist(root, c).unwrap();
        assert_eq!(listed(root), [b]);
        unsafe { reg::RegCloseKey(root) };
    }

    #[test]
    fn the_start_menu_loses_only_this_ones_entry() {
        // (a folder of the test's own in the place of the real Start menu)
        let d = Dir::new();
        let (to, lnk) = (d.0.join("it's here"), d.0.join("Vabrik.lnk"));
        put(&to, &["desk/vabrik.exe"]);
        let place = format!("'{}'", d.0.display());
        let make = format!("$l=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $l.TargetPath='{}'; $l.Save()", lnk.display(), to.join(r"desk\vabrik.exe").to_string_lossy().replace('\'', "''"));
        assert!(crate::util::hidden(&mut std::process::Command::new("powershell.exe")).args(["-NoProfile", "-Command", &make]).status().unwrap().success() && lnk.is_file());
        no_menu(&d.0.join("another"), &place).unwrap();
        assert!(lnk.is_file());
        no_menu(&to, &place).unwrap();
        assert!(!lnk.exists());
        assert_eq!(no_menu(&to, &place), Ok(()));
    }
}
