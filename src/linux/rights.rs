// Who may change Vabrik's files, on Linux: the same questions as ../rights.rs. A folder belongs to an account, and its mode says what the others
// may do in it: Vabrik's own is for this account alone (0700). A folder inside the user's own one is left as it is made.
use crate::util::inside;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};

fn me() -> u32 {
    // SAFETY: it only says a number
    unsafe { libc::geteuid() }
}
/// was that folder made by this account or by the administrator? Whoever made it may change everything in it
pub fn mine(dir: &Path) -> bool {
    std::fs::metadata(dir).is_ok_and(|m| m.uid() == me() || m.uid() == 0)
}
/// a Vabrik that is there already gets new files: what is to be said about its folder
pub fn there(dir: &Path, home: Option<&Path>) -> Option<String> {
    let safe = home.is_some_and(|h| inside(dir, h)) || !keeps(dir) || mine(dir);
    (!safe).then(|| format!("{} was made by another account of this PC, which can change the files in it. If that is not you, use a new folder.", dir.display()))
}
/// does that drive keep rights at all? (A USB stick in FAT32 or exFAT does not, nor a Windows drive seen from its Linux)
fn keeps(dir: &Path) -> bool {
    let Some(d) = dir.ancestors().find(|d| d.exists()) else { return true };
    let Ok(c) = std::ffi::CString::new(std::os::unix::ffi::OsStrExt::as_bytes(d.as_os_str())) else { return true };
    // SAFETY: a text that ends with a zero and a record it fills in
    let kind = unsafe {
        let mut s: libc::statfs = std::mem::zeroed();
        if libc::statfs(c.as_ptr(), &mut s) != 0 {
            return true;
        }
        s.f_type as i64 & 0xffff_ffff
    };
    // vfat, exFAT, 9p (a Windows drive in WSL)
    ![0x4d44, 0x2011_bab0, 0x0102_1997].contains(&kind)
}
/// a new folder for this account alone, from its first moment on
pub(crate) fn private(dir: &Path) -> Result<(), String> {
    std::fs::DirBuilder::new().mode(0o700).create(dir).map_err(|e| format!("The folder could not be made for you alone: {}", e))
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
        // an empty folder that is there already is made anew, as on Windows. (A link leads to a place its owner chose)
        if m.is_symlink() || std::fs::remove_dir(dir).is_err() {
            return Ok(open("The folder was there already and keeps its rights."));
        }
    }
    let top: PathBuf = dir.ancestors().take_while(|p| !p.exists()).last().unwrap_or(dir).into();
    private(&top)?;
    plain().map(|_| None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_folder_outside_the_own_one_is_for_this_account_alone() {
        let t = std::env::temp_dir().join(format!("od-rights-{}", crate::util::rand_hex(4)));
        let home = t.join("home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(t.join("was there")).unwrap();
        for d in [t.join("new/Vabrik"), t.join("was there")] {
            assert_eq!(make(&d, Some(&home)), Ok(None), "{}", d.display());
        }
        for d in [t.join("new"), t.join("was there")] {
            assert_eq!(std::fs::metadata(&d).unwrap().mode() & 0o777, 0o700, "{}", d.display());
        }
        assert!(mine(&t.join("new")) && there(&t.join("new"), None).is_none());
        // one with something in it stays as it is, and that is said
        std::fs::create_dir_all(t.join("full/x")).unwrap();
        assert!(make(&t.join("full"), Some(&home)).unwrap().unwrap().contains("keeps its rights"));
        let _ = std::fs::remove_dir_all(&t);
    }
}
