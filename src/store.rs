// The owner's records on disk, kept safe: one writer per file at a time, every write complete on the disk before it
// replaces the old file, a last-good copy beside it, and a damaged file set aside and reported instead of being skipped
// or silently replaced by an empty one. Also: one window per state folder, a crash record, and children that end with the app.
use crate::util::{iso_for_file, now_ms};
use serde_json::Value;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// the last-good copy is refreshed at most this often while the app runs (and once when a file is first read)
const BACKUP_EVERY_MS: u64 = 5 * 60 * 1000;

// ---------------------------------------------------------------- incidents (shown to the owner)
#[derive(Clone, Debug)]
pub struct Incident {
    pub at: u64,
    pub file: PathBuf,
    pub text: String,
}
static INCIDENTS: Mutex<Vec<Incident>> = Mutex::new(vec![]);

pub(crate) fn incident(file: &Path, text: String) {
    let mut v = INCIDENTS.lock().unwrap_or_else(|e| e.into_inner());
    // one line per file and message (a full disk fails every save)
    if !v.iter().any(|i| i.file == file && i.text == text) && v.len() < 50 {
        v.push(Incident { at: now_ms(), file: file.to_path_buf(), text });
    }
}
/// what went wrong with files under `root` since the app started (tests run several state folders in one process)
pub fn incidents(root: &Path) -> Vec<Incident> {
    INCIDENTS.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|i| i.file.starts_with(root)).cloned().collect()
}
pub fn incidents_seen(root: &Path) {
    INCIDENTS.lock().unwrap_or_else(|e| e.into_inner()).retain(|i| !i.file.starts_with(root));
}

// ---------------------------------------------------------------- one writer per file
#[derive(Default)]
struct FileSt {
    backup_at: u64,
    /// it was there and could not be read: what is in it is put aside before anything is written over it
    unread: bool,
}
type Locks = Mutex<HashMap<PathBuf, Arc<Mutex<FileSt>>>>;
static LOCKS: OnceLock<Locks> = OnceLock::new();

fn file_lock(p: &Path) -> Arc<Mutex<FileSt>> {
    let key = if cfg!(windows) { PathBuf::from(p.to_string_lossy().to_lowercase().replace('/', "\\")) } else { p.to_path_buf() };
    LOCKS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner()).entry(key).or_default().clone()
}

fn beside(p: &Path, suffix: &str) -> PathBuf {
    let mut t = p.as_os_str().to_owned();
    t.push(suffix);
    PathBuf::from(t)
}
pub fn backup_of(p: &Path) -> PathBuf {
    beside(p, ".bak")
}

/// write everything to a file of its own, flush it to the disk, then put it in place in one step
fn replace(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replace_when(p, bytes, || Ok(()))
}
/// `ready`: a last look at the old file, once the new one is whole on the disk; with an error everything stays as it was
pub fn replace_when(p: &Path, bytes: &[u8], ready: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<()> {
    static N: AtomicU64 = AtomicU64::new(0);
    let t = beside(p, &format!(".{}-{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let r = (|| {
        let mut f = std::fs::File::create(&t)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        ready()?;
        // a virus scanner or an indexer may hold the old file for a moment
        let mut tries = 0;
        loop {
            match std::fs::rename(&t, p) {
                Ok(()) => return Ok(()),
                Err(_) if tries < 6 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(15 * tries));
                }
                Err(e) => return Err(e),
            }
        }
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&t);
    }
    r
}

fn text(v: &Value) -> Vec<u8> {
    serde_json::to_string_pretty(v).unwrap_or_default().into_bytes()
}

/// any JSON file: complete or not at all
pub fn write_json(p: &Path, v: &Value) -> std::io::Result<()> {
    let l = file_lock(p);
    let _g = l.lock().unwrap_or_else(|e| e.into_inner());
    replace(p, &text(v))
}

/// one of the owner's records: `latest` is read once this writer's turn comes, so of two changes made at the same moment
/// the newer record is the one that stays on the disk. None = the record is gone, nothing is written.
pub fn save_with(p: &Path, latest: impl FnOnce() -> Option<Value>) -> std::io::Result<()> {
    let l = file_lock(p);
    let mut g = l.lock().unwrap_or_else(|e| e.into_inner());
    let Some(v) = latest() else { return Ok(()) };
    if g.unread {
        let kept = beside(p, &format!(".unread-{}", iso_for_file(now_ms())));
        match std::fs::copy(p, &kept) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                incident(p, format!("Could not save {}: another program holds it ({}). Your last change is only in memory: close that program, then change anything on that page to save again.", name(p), e));
                return Err(e);
            }
            Ok(_) => incident(p, format!("{} could not be read when Vabrik started. What was in it is kept as {}.", name(p), name(&kept))),
            _ => {}
        }
        g.unread = false;
    }
    if now_ms().saturating_sub(g.backup_at) > BACKUP_EVERY_MS {
        // the file about to be replaced becomes the last-good copy, if it is good
        if let Some(old) = std::fs::read(p).ok().filter(|b| serde_json::from_slice::<Value>(b).is_ok()) {
            if replace(&backup_of(p), &old).is_ok() {
                g.backup_at = now_ms();
            }
        }
    }
    let r = replace(p, &text(&v));
    if let Err(e) = &r {
        incident(p, format!("Could not save {}: {}. Your last change is only in memory: free some space or check the folder, then change anything on that page to save again.", name(p), e));
    }
    r
}
/// one of the owner's records that is about to be changed. Err: it is there and cannot be read just now (another program holds it, say). Then
/// nobody may begin a new one in its place, nor change the last good copy, which may be older
pub fn read_to_change(p: &Path, shape: fn(&Value) -> bool) -> Result<Option<Value>, String> {
    let v = read_state(p, shape);
    let unread = file_lock(p).lock().unwrap_or_else(|e| e.into_inner()).unread;
    match v {
        _ if unread => Err(format!("{} cannot be read just now, so nothing was written. Try again in a moment.", name(p))),
        None if !matches!(p.try_exists(), Ok(false)) => Err(format!("{} cannot be read just now, so nothing was written. Try again in a moment.", name(p))),
        v => Ok(v),
    }
}
pub fn save_state(p: &Path, v: &Value) -> std::io::Result<()> {
    save_with(p, || Some(v.clone()))
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// what an older version wrote in another way
fn of_today(mut v: Value) -> Value {
    crate::gemini::tidy(&mut v);
    v
}

/// what is in a file, if it is whole and of the right shape
fn good(p: &Path, shape: fn(&Value) -> bool) -> Option<(Vec<u8>, Value)> {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok().filter(shape).map(|v| (b, v)))
}
/// one of the owner's records. No file: None. A damaged file (or one of the wrong shape) is moved aside, never deleted,
/// and the last-good copy takes its place; either way the owner is told.
pub fn read_state(p: &Path, shape: fn(&Value) -> bool) -> Option<Value> {
    let l = file_lock(p);
    let mut g = l.lock().unwrap_or_else(|e| e.into_inner());
    let t0 = std::time::Instant::now();
    let bytes = loop {
        match std::fs::read(p) {
            Ok(b) => break b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            // (a virus scanner or a backup may hold it for a moment)
            Err(_) if t0.elapsed().as_millis() < 2000 => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(e) => {
                g.unread = true;
                let bak = good(&backup_of(p), shape);
                incident(p, format!("Could not read {}: {}.{}", name(p), e, if bak.is_some() { " Vabrik took its last good copy." } else { "" }));
                return bak.map(|(_, v)| of_today(v));
            }
        }
    };
    g.unread = false;
    if let Some(v) = serde_json::from_slice::<Value>(&bytes).ok().filter(shape).map(of_today) {
        if g.backup_at == 0 && replace(&backup_of(p), &bytes).is_ok() {
            g.backup_at = now_ms();
        }
        return Some(v);
    }
    let kept = beside(p, &format!(".damaged-{}", iso_for_file(now_ms())));
    let moved = std::fs::rename(p, &kept).is_ok();
    let kept_text = if moved { format!("The damaged file is kept as {}.", name(&kept)) } else { "The damaged file could not be moved aside.".into() };
    match good(&backup_of(p), shape) {
        Some((b, v)) => {
            let when = std::fs::metadata(backup_of(p)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| crate::util::local_datetime_string(d.as_millis() as u64)).unwrap_or_else(|| "an earlier time".into());
            if moved {
                let _ = replace(p, &b);
            }
            incident(p, format!("{} was damaged. Vabrik went back to its last good copy, from {}. {}", name(p), when, kept_text));
            Some(of_today(v))
        }
        None => {
            incident(p, format!("{} was damaged and there is no good copy of it. {}", name(p), kept_text));
            None
        }
    }
}

/// a record the owner deleted: its copy goes too, so it can never come back
pub fn remove(p: &Path) {
    let l = file_lock(p);
    let _g = l.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::fs::remove_file(p);
    let _ = std::fs::remove_file(backup_of(p));
}

// ---------------------------------------------------------------- one window per state folder
/// held for as long as the app runs; Windows lets go of it when the process ends, however it ends
pub struct Lock {
    _f: std::fs::File,
}
pub fn lock_state(dir: &Path, wait_ms: u64) -> Option<Lock> {
    let _ = std::fs::create_dir_all(dir);
    let t0 = now_ms();
    loop {
        match crate::os::open_alone(&dir.join("open-desk.lock")) {
            Ok(mut f) => {
                let _ = write!(f, "{}", std::process::id());
                return Some(Lock { _f: f });
            }
            Err(_) if now_ms() - t0 < wait_ms => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(_) => return None,
        }
    }
}

// ---------------------------------------------------------------- crash record
/// a panic on any thread is written to logs\crash-<time>.txt (this PC only) and, if the window is still up, shown to the owner
pub fn install_crash_log(logs: PathBuf, state: PathBuf) {
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "unknown error".into());
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("background").to_string();
        let f = logs.join(format!("crash-{}.txt", iso_for_file(now_ms())));
        let _ = std::fs::create_dir_all(&logs);
        let _ = std::fs::write(&f, format!("Vabrik {}\r\nthread: {}\r\nat: {}\r\n\r\n{}\r\n", crate::renew::VERSION, thread, at, msg));
        // (a window that could not be drawn is opened again: ui/again.rs)
        if thread == "main" && info.location().is_some_and(|l| crate::ui::again::draws(l.file())) {
            crate::ui::again::DRAWING.store(true, std::sync::atomic::Ordering::SeqCst);
            return;
        }
        incident(&state.join("crash"), format!("Something inside Vabrik failed ({}). The details are in {}. Nothing on disk was lost; restart Vabrik if a page stops responding.", at, f.display()));
        old(info);
    }));
}

pub use crate::os::{in_app, tie_to_app};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("od-store-{}-{}", n, crate::util::rand_hex(4)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn damaged_file_goes_back_to_last_good_copy_and_is_kept() {
        let d = dir("bak");
        let f = d.join("index.json");
        save_state(&f, &json!({"titles": {"a": "one"}})).unwrap();
        assert!(read_state(&f, Value::is_object).is_some()); // first read keeps a copy
        std::fs::write(&f, "{\"titles\": {\"a\": \"on").unwrap();
        let v = read_state(&f, Value::is_object).unwrap();
        assert_eq!(v["titles"]["a"], json!("one"));
        // the file itself is whole again, the damaged one is still there, and the owner is told once
        assert_eq!(crate::util::read_json(&f).unwrap()["titles"]["a"], json!("one"));
        assert!(std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".damaged-")));
        assert_eq!(incidents(&d).len(), 1);
        incidents_seen(&d);
        assert!(incidents(&d).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    /// a virus scanner or a backup holds the file: that is no empty record
    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir("held");
        let f = d.join("index.json");
        save_state(&f, &json!({"titles": {"a": "one"}})).unwrap();
        assert!(read_state(&f, Value::is_object).is_some());
        write_json(&f, &json!({"titles": {"a": "two"}})).unwrap();
        let hold = || std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        // for a moment: it is waited for
        let h = hold();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            drop(h);
        });
        assert_eq!(read_state(&f, Value::is_object).unwrap()["titles"]["a"], json!("two"));
        t.join().unwrap();
        assert!(incidents(&d).is_empty());
        // for longer: the last good copy counts, nothing goes over the file while it is held, and what was in it is kept
        let h = hold();
        assert_eq!(read_state(&f, Value::is_object).unwrap()["titles"]["a"], json!("one"));
        assert!(save_state(&f, &json!({"titles": {}})).is_err());
        drop(h);
        assert_eq!(crate::util::read_json(&f).unwrap()["titles"]["a"], json!("two"));
        save_state(&f, &json!({"titles": {"a": "one", "b": "new"}})).unwrap();
        let kept = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).find(|p| p.to_string_lossy().contains(".unread-")).unwrap();
        assert_eq!(crate::util::read_json(&kept).unwrap()["titles"]["a"], json!("two"));
        incidents_seen(&d);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn damaged_without_copy_is_reported_not_silent() {
        let d = dir("nobak");
        let f = d.join("p1.json");
        std::fs::write(&f, "").unwrap(); // what a power cut leaves behind
        assert!(read_state(&f, Value::is_object).is_none());
        assert_eq!(incidents(&d).len(), 1);
        assert!(read_state(&f, Value::is_object).is_none());
        assert_eq!(incidents(&d).len(), 1); // a missing file is not an incident
        let _ = std::fs::remove_dir_all(d);
    }

    /// one that is there and cannot be read (a folder of that name does for it on every system) is never taken for one that is not there
    #[test]
    fn what_cannot_be_read_is_not_begun_anew() {
        let d = dir("shut");
        let f = d.join("own.json");
        assert_eq!(read_to_change(&f, Value::is_object), Ok(None));
        save_state(&f, &json!({"a": 1})).unwrap();
        assert_eq!(read_to_change(&f, Value::is_object).unwrap().unwrap()["a"], json!(1));
        std::fs::remove_file(&f).unwrap();
        std::fs::create_dir(&f).unwrap();
        assert!(read_to_change(&f, Value::is_object).unwrap_err().contains("cannot be read just now"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn deleted_record_does_not_come_back() {
        let d = dir("del");
        let f = d.join("p1.json");
        save_state(&f, &json!({"id": "p1"})).unwrap();
        read_state(&f, Value::is_object);
        assert!(backup_of(&f).is_file());
        remove(&f);
        assert!(read_state(&f, Value::is_object).is_none() && !backup_of(&f).is_file() && incidents(&d).is_empty());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn many_writers_leave_the_newest_whole_record() {
        let d = dir("race");
        let f = Arc::new(d.join("p1.json"));
        let rec = Arc::new(Mutex::new(json!({"n": 0, "pad": "x".repeat(20_000)})));
        let hs: Vec<_> = (0..8)
            .map(|_| {
                let (f, rec) = (f.clone(), rec.clone());
                std::thread::spawn(move || {
                    for _ in 0..25 {
                        {
                            let mut r = rec.lock().unwrap();
                            r["n"] = json!(r["n"].as_u64().unwrap() + 1);
                        }
                        save_with(&f, || Some(rec.lock().unwrap().clone())).unwrap();
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(crate::util::read_json(&f).unwrap()["n"], json!(200));
        assert!(!std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".tmp")));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn second_window_is_refused_until_the_first_closes() {
        let d = dir("lock");
        let a = lock_state(&d, 0);
        assert!(a.is_some() && lock_state(&d, 0).is_none());
        drop(a);
        assert!(lock_state(&d, 0).is_some());
        let _ = std::fs::remove_dir_all(d);
    }
}
