// Vabrik among the programs of this Windows (install.rs, remove.rs): the list of apps, the Start menu, and the plain boxes that ask while no window
// of Vabrik's own is there. linux_apps.rs does the same there.
use crate::install::{DESK_EXE, OLD_EXE};
use crate::util::{comps_lower, hidden};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Registry::{self as reg, HKEY};
use windows_sys::Win32::System::Threading as thr;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

/// programs that run from in there (this one is not among them: it runs from a copy)
pub fn running(dir: &Path) -> Vec<String> {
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
pub fn list_as(root: HKEY, dir: &Path, bytes: u64, version: &str) -> Result<(), String> {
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
pub fn unlist(root: HKEY, dir: &Path) -> Result<(), String> {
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
pub fn no_menu(dir: &Path, place: &str) -> Result<(), String> {
    let [exe, old] = [DESK_EXE, OLD_EXE].map(|e| dir.join(e).to_string_lossy().replace('/', "\\").replace('\'', "''"));
    let ps = format!(
        "$ErrorActionPreference='Stop'; foreach ($n in 'Vabrik.lnk','Open Desk.lnk') {{ $p=Join-Path ({}) $n; if (Test-Path -LiteralPath $p) {{ if ((New-Object -ComObject WScript.Shell).CreateShortcut($p).TargetPath -in '{}','{}') {{ Remove-Item -LiteralPath $p }} }} }}",
        place, exe, old
    );
    let o = hidden(std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps])).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err("The entry in the Start menu could not be deleted.".into()) }
}

/// Start menu: Vabrik
pub fn start_menu(dir: &Path) -> Result<(), String> {
    let exe = dir.join("desk").join("vabrik.exe");
    let q = |p: &Path| p.to_string_lossy().replace('\'', "''");
    let ps = format!(
        "$ErrorActionPreference='Stop'; $w=New-Object -ComObject WScript.Shell; $l=$w.CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'Vabrik.lnk')); $l.TargetPath='{}'; $l.WorkingDirectory='{}'; $l.Save()",
        q(&exe),
        q(exe.parent().unwrap())
    );
    let mut c = std::process::Command::new("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
    let o = crate::util::hidden(&mut c).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err("The Start menu entry could not be made. Vabrik is desk\\vabrik.exe in that folder.".into()) }
}

/// where entries lie that somebody starts it with: the Start menu, the desktop, the taskbar
pub const PLACES: &str = r"[Environment]::GetFolderPath('Programs'),[Environment]::GetFolderPath('Desktop'),(Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar')";
/// the entries there that lead to this folder's program by its old name lead to the present one, and bear its name (one that is pinned to the taskbar keeps
/// its file name, by which Windows knows it)
pub fn follow(dir: &Path, places: &str) -> Result<(), String> {
    let q = |e: &str| dir.join(e).to_string_lossy().replace('/', "\\").replace('\'', "''");
    let ps = format!(
        "$ErrorActionPreference='Stop'; $w=New-Object -ComObject WScript.Shell; $new='{new}'; foreach ($d in @({places})) {{ if (-not (Test-Path -LiteralPath $d)) {{ continue }}; \
         foreach ($f in @(Get-ChildItem -LiteralPath $d -Filter *.lnk -File)) {{ $l=$w.CreateShortcut($f.FullName); if ($l.TargetPath -ne '{old}') {{ continue }}; $l.TargetPath=$new; \
         if ($l.IconLocation -like '*open-desk.exe*') {{ $l.IconLocation=\"$new,0\" }}; $l.Save(); if ($f.Name -like 'Open Desk*' -and (Split-Path $d -Leaf) -ne 'TaskBar') {{ \
         $n=Join-Path $d ($f.Name -replace '^Open Desk','Vabrik'); if (Test-Path -LiteralPath $n) {{ Remove-Item -LiteralPath $f.FullName }} else {{ Move-Item -LiteralPath $f.FullName -Destination $n }} }} }} }}",
        new = q(DESK_EXE),
        old = q(OLD_EXE)
    );
    let mut c = std::process::Command::new("powershell.exe");
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &ps]);
    let o = crate::util::hidden(&mut c).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(()) } else { Err("An entry that starts the program by its old name, Open Desk, could not be changed. The program is desk\\vabrik.exe in that folder.".into()) }
}

/// what a removed Vabrik takes out of Windows; what could not be done
pub fn forget(dir: &Path) -> Vec<Result<(), String>> {
    vec![unlist(REAL, dir), crate::onpath::put(REAL, dir, false), no_menu(dir, "[Environment]::GetFolderPath('Programs')")]
}
/// that program is gone, or `ms` are over
pub fn wait_gone(id: u32, ms: u32) {
    unsafe {
        let h = thr::OpenProcess(0x0010_0000, 0, id); // SYNCHRONIZE
        if !h.is_null() {
            thr::WaitForSingleObject(h, ms);
            CloseHandle(h);
        }
    }
}
/// a folder this program runs from goes when it has ended
pub fn goes_later(d: &Path) {
    let ps = format!("Wait-Process -Id {} -Timeout 60 -ErrorAction SilentlyContinue; Start-Sleep 1; Remove-Item -LiteralPath '{}' -Recurse -Force", std::process::id(), d.to_string_lossy().replace('\'', "''"));
    let _ = hidden(std::process::Command::new("powershell.exe").current_dir(std::env::temp_dir()).args(["-NoProfile", "-NonInteractive", "-Command", &ps])).spawn();
}

// ---------------------------------------------------------------- boxes
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Asks {
    Note,
    Warn,
    /// OK or Cancel
    Go,
    /// Yes, No or Cancel
    YesNo,
    /// Try again or Cancel
    Again,
}
/// Some(true): OK, Yes, Again; Some(false): No; None: Cancel
pub fn ask(text: &str, how: Asks) -> Option<bool> {
    let h = match how {
        Asks::Note => wm::MB_ICONINFORMATION,
        Asks::Warn => wm::MB_ICONWARNING,
        Asks::Go => wm::MB_OKCANCEL | wm::MB_ICONQUESTION | wm::MB_DEFBUTTON2,
        Asks::YesNo => wm::MB_YESNOCANCEL | wm::MB_ICONQUESTION | wm::MB_DEFBUTTON2,
        Asks::Again => wm::MB_RETRYCANCEL | wm::MB_ICONWARNING,
    };
    match unsafe { wm::MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("Remove Vabrik").as_ptr(), h | wm::MB_SETFOREGROUND) } {
        wm::IDOK | wm::IDYES | wm::IDRETRY => Some(true),
        wm::IDNO => Some(false),
        _ => None,
    }
}

// ---------------------------------------------------------------- setting up
/// a folder that a person could give
pub const SOMEWHERE: &str = r"C:\Vabrik";
/// Windows' own unpacker
pub fn tar() -> PathBuf {
    PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())).join(r"System32\tar.exe")
}
/// ... leaves that out, at the top of the package only
pub fn leave(cmd: &mut std::process::Command, what: &str) {
    cmd.args(["--exclude", &format!("^{}", what)]);
}
/// does that program run?
pub fn held(exe: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(exe).is_err_and(|e| matches!(e.raw_os_error(), Some(5 | 32)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::rand_hex;

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Self {
            let d = std::env::temp_dir().join(format!("oda-{}", rand_hex(3)));
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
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
        std::fs::create_dir_all(to.join("desk")).unwrap();
        std::fs::write(to.join("desk/vabrik.exe"), "x").unwrap();
        let place = format!("'{}'", d.0.display());
        let make = format!("$l=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $l.TargetPath='{}'; $l.Save()", lnk.display(), to.join(crate::os::rel(r"desk\vabrik.exe")).to_string_lossy().replace('\'', "''"));
        assert!(crate::util::hidden(&mut std::process::Command::new("powershell.exe")).args(["-NoProfile", "-Command", &make]).status().unwrap().success() && lnk.is_file());
        no_menu(&d.0.join("another"), &place).unwrap();
        assert!(lnk.is_file());
        no_menu(&to, &place).unwrap();
        assert!(!lnk.exists());
        assert_eq!(no_menu(&to, &place), Ok(()));
    }
}
