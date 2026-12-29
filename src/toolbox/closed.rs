// A program in a closed room: Windows' AppContainer without any right. It has no network, not even to this PC itself, it opens none of the
// owner's files, and it has what it was started with: pipes, files that are open already (Kid::give), and room() to read in.
// (updates/jail.py does the same for the code of a model that is tried out.) When Windows does not make the room, the program is
// not started: there is no way around it.
use super::run::Kid;
use crate::util::*;
use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::os::may_read;

/// start `exe` in there, within its memory
pub fn start(exe: &Path, args: &[&OsStr], talks: bool, memory_mb: usize) -> Result<Kid, String> {
    crate::os::start_closed(exe, args, talks, memory_mb, &ROOMS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// the folders that were made for it (one; a test has its own)
static ROOMS: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
/// a folder the program in there may read, and not write to: <state>\apart
fn room(cfg: &Config) -> Result<PathBuf, String> {
    let d = cfg.state_dir.join("apart");
    let mut done = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
    if !done.contains(&d) || !d.is_dir() {
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        may_read(&d, "(OI)(CI)")?;
        // (what a crash left behind)
        let old = |f: &std::fs::DirEntry| f.metadata().is_ok_and(|m| m.is_file() && m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 3_600)));
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten().filter(old) {
            let _ = std::fs::remove_file(f.path());
        }
        done.push(d.clone());
    }
    Ok(d)
}
/// a program and what lies beside it, where it can be started in there
pub fn program(cfg: &Config, from: &Path, files: &[&str]) -> Result<PathBuf, String> {
    if cfg!(unix) {
        return Ok(from.join(files[0])); // (there the room opens the system's own programs for reading, os/linux_room.rs)
    }
    let d = room(cfg)?.join("bin");
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    for f in files {
        let is = |p: PathBuf| std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
        if is(from.join(f)).is_none() || is(from.join(f)) != is(d.join(f)) {
            std::fs::copy(from.join(f), d.join(f)).map_err(|e| format!("{}: {}", f, e))?;
        }
    }
    Ok(d.join(files[0]))
}
/// a copy of a file for a program in there that opens it by its place; it goes when this does
pub struct Copy(pub PathBuf);
impl Copy {
    pub fn of(cfg: &Config, p: &Path) -> Result<Copy, String> {
        let c = Copy(room(cfg)?.join(format!("{}.tmp", rand_hex(8))));
        let no = |e: std::io::Error| e.to_string();
        // (its words only: no marks, no rights of the file it comes from)
        std::io::copy(&mut super::opened::the(p).map_err(no)?, &mut File::create(&c.0).map_err(no)?).map_err(no)?;
        Ok(c)
    }
}
impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::run::{Limits, run, run_closed};
    use super::*;
    const L: Limits = Limits { secs: 20, memory_mb: 200, out_mb: 1 };
    const CURL: &str = if cfg!(windows) { "curl.exe" } else { "curl" };
    const FIND: &str = if cfg!(windows) { "findstr.exe" } else { "grep" };
    fn sys(n: &str) -> PathBuf {
        if cfg!(windows) { Path::new(&std::env::var("SystemRoot").unwrap()).join("System32").join(n) } else { Path::new("/usr/bin").join(n) }
    }
    /// what is started in there (pdftotext) reaches no door of this PC; the same program from outside does
    #[test]
    fn no_network() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        door.set_nonblocking(true).unwrap();
        let to = format!("http://{}/", door.local_addr().unwrap());
        let a = ["-s", "-m", "2", &to].map(OsStr::new);
        let r = run_closed(&sys(CURL), &a, L, &|| false).unwrap();
        assert!(r.code.is_some_and(|c| c != 0) && door.accept().is_err(), "{:?}", r);
        run(&Config::load(&|_| None), &sys(CURL), &a, None, L, &|| false).unwrap();
        assert!(door.accept().is_ok());
    }
    /// it reads what lies in its room and nothing beside it, and writes to neither
    #[test]
    fn only_its_room() {
        let d = std::env::temp_dir().join(format!("od_closed_{}", rand_hex(4)));
        let mut c = Config::load(&|_| None);
        c.state_dir = d.join("state");
        std::fs::create_dir_all(&c.state_dir).unwrap();
        std::fs::write(d.join("a.txt"), "seven apples\n").unwrap();
        let find = |p: &Path| String::from_utf8_lossy(&run_closed(&sys(FIND), &[OsStr::new("apples"), p.as_os_str()], L, &|| false).unwrap().out).trim().to_string();
        let copy = Copy::of(&c, &d.join("a.txt")).unwrap();
        assert_eq!((find(&copy.0).as_str(), find(&d.join("a.txt")).as_str()), ("seven apples", ""));
        let (from, new) = (format!("file:///{}", copy.0.to_string_lossy().replace('\\', "/").trim_start_matches('/').replace(' ', "%20")), copy.0.with_extension("new"));
        let a = [OsStr::new("-s"), OsStr::new("-o"), new.as_os_str(), OsStr::new(&from)];
        run_closed(&sys(CURL), &a, L, &|| false).unwrap();
        assert!(!new.exists());
        run(&c, &sys(CURL), &a, None, L, &|| false).unwrap();
        assert!(new.exists());
        let kept = copy.0.clone();
        drop(copy);
        assert!(!kept.exists());
        std::fs::remove_dir_all(d).unwrap();
    }
}
