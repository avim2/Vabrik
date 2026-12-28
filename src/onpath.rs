// "Use vabrik in terminals": the folder with the small program for a terminal (bin) among those where Windows looks for programs, for this
// account alone. Only the owner's press puts it there; removing Vabrik takes it out. Every other entry stays as it was written.
use crate::util::Config;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Registry as reg;

const KEY: &str = "Environment";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn bin(root: &Path) -> PathBuf {
    root.join("bin")
}
/// the entry as it is written: %names% stay names. None: there is none. Err: it is there, but not as text
fn read(root: reg::HKEY) -> Result<Option<(String, u32)>, String> {
    let (mut kind, mut len) = (0u32, 0u32);
    let flags = reg::RRF_RT_REG_SZ | reg::RRF_RT_REG_EXPAND_SZ | reg::RRF_NOEXPAND;
    // SAFETY: first the size alone, then a buffer of that size; the texts end with a zero
    unsafe {
        let ask = |b: *mut u16, kind: &mut u32, len: &mut u32| reg::RegGetValueW(root, wide(KEY).as_ptr(), wide("Path").as_ptr(), flags, kind, b.cast(), len);
        match ask(std::ptr::null_mut(), &mut kind, &mut len) {
            0 => {}
            2 => return Ok(None),
            c => return Err(std::io::Error::from_raw_os_error(c as i32).to_string()),
        }
        let mut b = vec![0u16; len as usize / 2 + 2];
        len = b.len() as u32 * 2;
        match ask(b.as_mut_ptr(), &mut kind, &mut len) {
            0 => {}
            c => return Err(std::io::Error::from_raw_os_error(c as i32).to_string()),
        }
        let n = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        String::from_utf16(&b[..n]).map(|t| Some((t, kind))).map_err(|e| e.to_string())
    }
}
fn is(entry: &str, dir: &Path) -> bool {
    let e = entry.trim().trim_matches('"');
    !e.is_empty() && crate::util::same_path(Path::new(e), dir)
}
/// the list with `dir` at its end, or without it
fn changed(old: &str, dir: &Path, on: bool) -> String {
    let mut l: Vec<&str> = old.split(';').filter(|e| !is(e, dir)).collect();
    while l.last().is_some_and(|e| e.trim().is_empty()) {
        l.pop();
    }
    let d = dir.to_string_lossy();
    if on {
        l.push(&d);
    }
    l.join(";")
}
pub fn put(root: reg::HKEY, at: &Path, on: bool) -> Result<(), String> {
    let bad = |e: String| format!("Windows' list of folders for programs could not be changed: {}", e);
    let dir = bin(at);
    if dir.to_string_lossy().contains(';') {
        return Err(bad("the folder's name has a ; in it".into()));
    }
    let old = read(root).map_err(bad)?;
    let there = old.as_ref().is_some_and(|(t, _)| t.split(';').any(|e| is(e, &dir)));
    if there == on {
        return Ok(());
    }
    let (t, kind) = old.unwrap_or((String::new(), reg::REG_EXPAND_SZ));
    let v = wide(&changed(&t, &dir, on));
    // SAFETY: the value's length is the buffer's
    let c = unsafe { reg::RegSetKeyValueW(root, wide(KEY).as_ptr(), wide("Path").as_ptr(), kind, v.as_ptr().cast(), v.len() as u32 * 2) };
    if c == 0 { Ok(()) } else { Err(bad(std::io::Error::from_raw_os_error(c as i32).to_string())) }
}
/// terminals that are opened from now on hear of it
fn tell() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE};
    let w = wide(KEY);
    // SAFETY: the text lives until every window was told, or did not listen for a moment
    unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, w.as_ptr() as isize, SMTO_ABORTIFHUNG, 200, std::ptr::null_mut()) };
}

/// is there a program for a terminal beside this Vabrik?
pub fn can(cfg: &Config) -> bool {
    bin(&cfg.llm_root).join("vabrik.exe").is_file() || cfg.test_mode
}
/// (a test has a file for it and never touches this account's list)
pub fn on(cfg: &Config) -> bool {
    if cfg.test_mode {
        return cfg.state_dir.join("onpath-test").exists();
    }
    read(reg::HKEY_CURRENT_USER).ok().flatten().is_some_and(|(t, _)| t.split(';').any(|e| is(e, &bin(&cfg.llm_root))))
}
pub fn set(cfg: &Config, on: bool) -> Result<(), String> {
    if cfg.test_mode {
        let f = cfg.state_dir.join("onpath-test");
        return if on { std::fs::write(f, "") } else { std::fs::remove_file(f) }.map_err(|e| e.to_string());
    }
    put(reg::HKEY_CURRENT_USER, &cfg.llm_root, on)?;
    // (a window that does not answer would hold this one up)
    std::thread::spawn(tell);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_other_folders_stay_as_they_are_written() {
        let d = Path::new(r"D:\Vabrik\bin");
        let old = r"%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;C:\Tools (x86);;";
        let new = changed(old, d, true);
        assert_eq!(new, r"%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;C:\Tools (x86);D:\Vabrik\bin");
        assert_eq!(changed(&new, d, true), new);
        assert_eq!(changed(&new, d, false), r"%USERPROFILE%\AppData\Local\Microsoft\WindowsApps;C:\Tools (x86)");
        assert_eq!(changed(r#"C:\a;"d:\vabrik\BIN\";C:\b"#, d, false), r"C:\a;C:\b");
        assert_eq!(changed("", d, true), r"D:\Vabrik\bin");
    }
    #[test]
    fn it_goes_into_windows_list_and_out_again() {
        // a registry file of the test's own: never this account's real one
        let f = std::env::temp_dir().join(format!("vabrik-path-{}.dat", crate::util::rand_hex(4)));
        let mut root: reg::HKEY = std::ptr::null_mut();
        assert_eq!(unsafe { reg::RegLoadAppKeyW(wide(&f.to_string_lossy()).as_ptr(), &mut root, reg::KEY_ALL_ACCESS, reg::REG_PROCESS_APPKEY, 0) }, 0);
        let at = Path::new(r"D:\Vabrik");
        assert_eq!(read(root), Ok(None));
        assert!(put(root, at, false).is_ok() && read(root) == Ok(None), "nothing is written where nothing changes");
        put(root, at, true).unwrap();
        assert_eq!(read(root), Ok(Some((r"D:\Vabrik\bin".into(), reg::REG_EXPAND_SZ))));
        // a long one with names in it, of the other kind
        let long = format!(r"%SystemRoot%\x;{}", r"C:\some folder\bin;".repeat(300));
        let v = wide(&long);
        assert_eq!(unsafe { reg::RegSetKeyValueW(root, wide(KEY).as_ptr(), wide("Path").as_ptr(), reg::REG_SZ, v.as_ptr().cast(), v.len() as u32 * 2) }, 0);
        put(root, at, true).unwrap();
        assert_eq!(read(root), Ok(Some((format!(r"{}D:\Vabrik\bin", long), reg::REG_SZ))));
        put(root, at, false).unwrap();
        assert_eq!(read(root), Ok(Some((long.trim_end_matches(';').into(), reg::REG_SZ))));
        // one that is no text is left alone
        assert_eq!(unsafe { reg::RegSetKeyValueW(root, wide(KEY).as_ptr(), wide("Path").as_ptr(), reg::REG_DWORD, (&7u32 as *const u32).cast(), 4) }, 0);
        assert!(put(root, at, true).is_err());
        unsafe { reg::RegCloseKey(root) };
        let _ = std::fs::remove_file(&f);
    }
}
