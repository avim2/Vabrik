// Who may change Vabrik's files. A new folder at the top of a drive (D:\Vabrik) takes its rights from the drive, and there Windows
// lets everybody who uses this PC change what is in it: another account could put another program in the place of the one this account
// starts, or read its chats. So the setup makes such a folder for this account alone, beside Windows itself and the administrators, who may do
// everything anyway. A folder inside the user's own one (C:\Users\Name) has just these rights already.
use crate::util::inside;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
use windows_sys::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetNamedSecurityInfoW, SE_FILE_OBJECT};
use windows_sys::Win32::Security::{GetTokenInformation, OWNER_SECURITY_INFORMATION, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// an account's number as text (S-1-5-21-...)
unsafe fn number(sid: windows_sys::Win32::Security::PSID) -> Option<String> {
    unsafe {
        let mut s: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(sid, &mut s) == 0 {
            return None;
        }
        let r = String::from_utf16_lossy(std::slice::from_raw_parts(s, (0..).take_while(|i| *s.add(*i) != 0).count()));
        LocalFree(s as *mut _);
        Some(r)
    }
}
/// this account's
pub(crate) fn me() -> Option<String> {
    unsafe {
        let mut t = std::ptr::null_mut();
        if windows_sys::Win32::System::Threading::OpenProcessToken(windows_sys::Win32::System::Threading::GetCurrentProcess(), TOKEN_QUERY, &mut t) == 0 {
            return None;
        }
        // (u64: the answer begins with a pointer)
        let (mut buf, mut n) = ([0u64; 32], 0u32);
        let ok = GetTokenInformation(t, TokenUser, buf.as_mut_ptr() as *mut _, std::mem::size_of_val(&buf) as u32, &mut n);
        CloseHandle(t);
        if ok == 0 { None } else { number((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid) }
    }
}
/// was that folder made by this account, an administrator or Windows? Whoever made it may change everything in it, whatever its rights say
pub fn mine(dir: &Path) -> bool {
    let who = unsafe {
        let (mut sd, mut owner) = (std::ptr::null_mut(), std::ptr::null_mut());
        let z = std::ptr::null_mut;
        if GetNamedSecurityInfoW(wide(&dir.to_string_lossy()).as_ptr(), SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, &mut owner, z(), std::ptr::null_mut(), std::ptr::null_mut(), &mut sd) != 0 {
            return false;
        }
        let w = number(owner);
        LocalFree(sd);
        w
    };
    who.is_some_and(|w| w == "S-1-5-18" || w == "S-1-5-32-544" || Some(w) == me())
}
/// a Vabrik that is there already gets new files: what is to be said about its folder
pub fn there(dir: &Path, home: Option<&Path>) -> Option<String> {
    let safe = home.is_some_and(|h| inside(dir, h)) || !keeps(dir) || mine(dir);
    (!safe).then(|| format!("{} was made by another account of this PC (or by an earlier Windows), which can change the files in it. If that is not you, use a new folder.", dir.display()))
}

/// does that drive keep rights at all? (A USB stick in FAT32 or exFAT does not)
fn keeps(dir: &Path) -> bool {
    let mut flags = 0u32;
    let root: String = dir.to_string_lossy().chars().take(3).collect();
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW(wide(&root).as_ptr(), std::ptr::null_mut(), 0, std::ptr::null_mut(), std::ptr::null_mut(), &mut flags, std::ptr::null_mut(), 0) };
    ok != 0 && flags & 8 != 0 // FILE_PERSISTENT_ACLS
}

/// a new folder for this account, Windows and the administrators alone, from its first moment on; what is made in it later is as well
pub(crate) fn private(dir: &Path) -> Result<(), String> {
    let e = |w: &str| format!("The folder could not be made for you alone: {}", w);
    let text = format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{})", me().ok_or_else(|| e("Windows did not say which account this is"))?);
    unsafe {
        let mut sd = std::ptr::null_mut();
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(&text).as_ptr(), 1, &mut sd, std::ptr::null_mut()) == 0 {
            return Err(e(&std::io::Error::last_os_error().to_string()));
        }
        let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let ok = windows_sys::Win32::Storage::FileSystem::CreateDirectoryW(wide(&dir.to_string_lossy()).as_ptr(), &sa);
        let why = std::io::Error::last_os_error();
        LocalFree(sd);
        if ok == 0 { Err(e(&why.to_string())) } else { Ok(()) }
    }
}

/// before the first file of a new install is written: make `dir`, for this account alone when it lies outside `home`. Some(..) = it could not be, and what that means
pub fn make(dir: &Path, home: Option<&Path>) -> Result<Option<String>, String> {
    let plain = || std::fs::create_dir_all(dir).map_err(|x| format!("The folder could not be made: {}", x));
    let open = |why: &str| Some(format!("{} Everybody who uses this PC can change the files in {}. If others use it too, a folder inside your own one is safer.", why, dir.display()));
    if home.is_some_and(|h| inside(dir, h)) {
        return plain().map(|_| None);
    }
    if !keeps(dir) {
        return plain().map(|_| open("That drive keeps no rights."));
    }
    if let Ok(m) = std::fs::symlink_metadata(dir) {
        // an empty folder that is there already is made anew: whoever made it could otherwise give themselves every right again. (A link leads to a place its owner chose)
        if m.is_symlink() || std::fs::remove_dir(dir).is_err() {
            return Ok(open("The folder was there already and keeps its rights."));
        }
    }
    // the topmost folder that is new, so that those between have these rights as well
    let top: PathBuf = dir.ancestors().take_while(|p| !p.exists()).last().unwrap_or(dir).into();
    private(&top)?;
    plain().map(|_| None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::Authorization::ConvertSecurityDescriptorToStringSecurityDescriptorW;

    /// a folder's rights as Windows writes them
    fn rights(p: &Path) -> String {
        unsafe {
            let (mut sd, mut s) = (std::ptr::null_mut(), std::ptr::null_mut());
            let z = std::ptr::null_mut;
            assert_eq!(GetNamedSecurityInfoW(wide(&p.to_string_lossy()).as_ptr(), SE_FILE_OBJECT, 4, z(), z(), std::ptr::null_mut(), std::ptr::null_mut(), &mut sd), 0, "{}", p.display());
            assert!(ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, 1, 4, &mut s, std::ptr::null_mut()) != 0);
            let r = String::from_utf16_lossy(std::slice::from_raw_parts(s, (0..).take_while(|i| *s.add(*i) != 0).count()));
            LocalFree(s as *mut _);
            LocalFree(sd);
            r
        }
    }

    #[test]
    fn a_folder_outside_the_own_one_is_for_this_account_alone() {
        let t = std::env::temp_dir().join(format!("od-rights-{}", crate::util::rand_hex(4)));
        // as at the top of a drive: everybody who is signed in may change what is made in here
        std::fs::create_dir_all(&t).unwrap();
        let o = std::process::Command::new(r"C:\Windows\System32\icacls.exe").arg(&t).args(["/grant", "*S-1-5-11:(OI)(CI)M", "/Q"]).output().unwrap();
        assert!(o.status.success());
        let (home, others) = (t.join("home"), |p: &Path| rights(p).contains(";;;AU)"));
        std::fs::create_dir_all(home.join("x")).unwrap();
        assert!(others(&home.join("x")));
        // a new folder in a new folder; one that was there, empty; and what is made in them afterwards
        std::fs::create_dir_all(t.join("was there")).unwrap();
        for d in [t.join(crate::os::rel(r"new\Vabrik")), t.join("was there")] {
            assert_eq!(make(&d, Some(&home)), Ok(None), "{}", d.display());
            std::fs::create_dir_all(d.join("desk")).unwrap();
            std::fs::write(d.join(crate::os::rel(r"desk\vabrik.exe")), "x").unwrap();
            let mine = format!(";;;{})", me().unwrap());
            for p in [d.clone(), d.join("desk"), d.join(crate::os::rel(r"desk\vabrik.exe"))] {
                let r = rights(&p);
                assert!(!others(&p) && r.contains(";;;SY)") && r.contains(";;;BA)") && r.contains(&mine) && r.matches("(A;").count() == 3, "{} {}", p.display(), r);
            }
            assert!(rights(&d).starts_with("D:P") || !d.ends_with("was there"));
        }
        assert!(rights(&t.join("new")).starts_with("D:P"));
        // inside the own folder nothing is changed; and a folder that is no folder of its own keeps what it has, with a word about it
        assert_eq!(make(&home.join("Vabrik"), Some(&home)), Ok(None));
        assert!(others(&home.join("Vabrik")));
        std::fs::write(t.join(crate::os::rel(r"home\x\a.txt")), "x").unwrap();
        assert!(make(&home.join("x"), None).unwrap().is_some_and(|s| s.contains("Everybody who uses this PC")) && home.join(crate::os::rel(r"x\a.txt")).is_file());
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn a_folder_of_another_account_is_told_apart() {
        let t = std::env::temp_dir();
        assert!(mine(&t) && there(&t, None).is_none());
        // (Windows' own folder belongs to its installer: the one account here that is neither this one nor an administrator)
        let w = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        assert!(!mine(&w) && !mine(&t.join("no such folder")));
        assert!(there(&w, None).is_some_and(|s| s.contains("another account")) && there(&w, w.parent()).is_none());
    }
}
