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

fn incident(file: &Path, text: String) {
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
}
type Locks = Mutex<HashMap<PathBuf, Arc<Mutex<FileSt>>>>;
static LOCKS: OnceLock<Locks> = OnceLock::new();

fn file_lock(p: &Path) -> Arc<Mutex<FileSt>> {
    let key = PathBuf::from(p.to_string_lossy().to_lowercase().replace('/', "\\"));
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
    static N: AtomicU64 = AtomicU64::new(0);
    let t = beside(p, &format!(".{}-{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    let r = (|| {
        let mut f = std::fs::File::create(&t)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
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
pub fn save_state(p: &Path, v: &Value) -> std::io::Result<()> {
    save_with(p, || Some(v.clone()))
}

fn name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// one of the owner's records. No file: None. A damaged file (or one of the wrong shape) is moved aside, never deleted,
/// and the last-good copy takes its place; either way the owner is told.
pub fn read_state(p: &Path, shape: fn(&Value) -> bool) -> Option<Value> {
    let l = file_lock(p);
    let mut g = l.lock().unwrap_or_else(|e| e.into_inner());
    let bytes = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            incident(p, format!("Could not read {}: {}.", name(p), e));
            return None;
        }
    };
    if let Some(v) = serde_json::from_slice::<Value>(&bytes).ok().filter(shape) {
        if g.backup_at == 0 && replace(&backup_of(p), &bytes).is_ok() {
            g.backup_at = now_ms();
        }
        return Some(v);
    }
    let kept = beside(p, &format!(".damaged-{}", iso_for_file(now_ms())));
    let moved = std::fs::rename(p, &kept).is_ok();
    let kept_text = if moved { format!("The damaged file is kept as {}.", name(&kept)) } else { "The damaged file could not be moved aside.".into() };
    let bak = std::fs::read(backup_of(p)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok().filter(shape).map(|v| (b, v)));
    match bak {
        Some((b, v)) => {
            let when = std::fs::metadata(backup_of(p)).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| crate::util::local_datetime_string(d.as_millis() as u64)).unwrap_or_else(|| "an earlier time".into());
            if moved {
                let _ = replace(p, &b);
            }
            incident(p, format!("{} was damaged. Vabrik went back to its last good copy, from {}. {}", name(p), when, kept_text));
            Some(v)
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
    use std::os::windows::fs::OpenOptionsExt;
    let _ = std::fs::create_dir_all(dir);
    let t0 = now_ms();
    loop {
        match std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(dir.join("open-desk.lock")) {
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
        let _ = std::fs::write(&f, format!("Vabrik {}\r\nthread: {}\r\nat: {}\r\n\r\n{}\r\n", env!("CARGO_PKG_VERSION"), thread, at, msg));
        // (a window that could not be drawn is opened again: ui/again.rs)
        if thread == "main" && info.location().is_some_and(|l| crate::ui::again::draws(l.file())) {
            crate::ui::again::DRAWING.store(true, std::sync::atomic::Ordering::SeqCst);
            return;
        }
        incident(&state.join("crash"), format!("Something inside Vabrik failed ({}). The details are in {}. Nothing on disk was lost; restart Vabrik if a page stops responding.", at, f.display()));
        old(info);
    }));
}

// ---------------------------------------------------------------- children end with the app
static JOB: OnceLock<usize> = OnceLock::new();
/// Puts a process this app started into a job that Windows closes with the app, so a crash (or End task) never leaves a
/// model server behind holding the video memory. The process's own children join it.
pub fn tie_to_app(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SET_QUOTA, PROCESS_TERMINATE};
    let job = *JOB.get_or_init(|| unsafe {
        let j = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if j.is_null() {
            return 0;
        }
        let mut i: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        i.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let ok = SetInformationJobObject(j, JobObjectExtendedLimitInformation, &i as *const _ as *const _, std::mem::size_of_val(&i) as u32);
        if ok == 0 { 0 } else { j as usize }
    });
    if job == 0 || pid == 0 {
        return false;
    }
    unsafe {
        let h = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = AssignProcessToJobObject(job as *mut _, h);
        CloseHandle(h);
        ok != 0
    }
}

/// is that process one of those this app started for a model (tie_to_app), or below one?
pub fn in_app(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::IsProcessInJob;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let job = JOB.get().copied().unwrap_or(0);
    if job == 0 {
        return false;
    }
    // SAFETY: the job lives as long as the app; the handle is closed once
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let mut is = 0;
        // (one that cannot be looked at is none of ours to serve)
        let ok = !h.is_null() && IsProcessInJob(h, job as *mut _, &mut is) != 0;
        if !h.is_null() {
            CloseHandle(h);
        }
        !ok || is != 0
    }
}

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
