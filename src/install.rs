// The setup program: this same program built with OD_SETUP set, with the files of a clean Vabrik folder attached to its end
// (installer\make.py). It unpacks them with Windows' own tar.exe, makes a Start menu entry and opens Vabrik, whose Setup page
// (ui\setupui.rs) then finds an engine and models for the PC. No administrator rights, nothing outside the chosen folder except
// the Start menu entry and the one in Windows' list of apps, from where it is removed again (remove.rs). Over an older Vabrik it replaces the program's files only: models, projects, settings and sign-ins
// are never in the package, and the runtimes the updater looks after stay as they are. The new files are unpacked beside the
// old ones and then exchanged; if that fails anywhere, the old ones go back.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// the end of the setup file: payload, its sha256, its length, the unpacked size, this mark
const MARK: &[u8; 8] = b"ODSETUP1";
/// a small file that only renews a Vabrik that is there: without what is heavy and rarely changes (make.py, HEAVY)
const UPDATE: &[u8; 8] = b"ODUPDAT1";
/// in such a file: what it leaves out, and what therefore has to be there already
const NEEDS: &str = "update.json";
/// Git's files that are the same under several names: [[the one that came along, its other names ...] ...] (make.py, once)
const SAME: &str = "same.json";
const TAIL: u64 = 32 + 8 + 8 + 8;
/// written into the folder first; says it is ours to update
pub const INSTALLED: &str = "installed.json";
/// the program, seen from its main folder
pub const DESK_EXE: &str = if cfg!(windows) { "desk/vabrik.exe" } else { "desk/vabrik" };
/// what it was called until December 2026, when Vabrik was "Open Desk". A folder that has it gets the new one, and the old one goes
pub const OLD_EXE: &str = "desk/open-desk.exe";
/// `program` in INSTALLED, now and then
pub const NAMES: [&str; 2] = ["Vabrik", "Open Desk"];
/// only a setup that was started as one, and without --no-shortcut, may write into Windows' list of apps: never a test
static LISTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// make.py keeps the paths inside the package short enough that a folder this long, with NEW in it, still fits Windows' 260
pub const DIR_MAX: usize = 60;

#[derive(Clone)]
pub struct Payload {
    file: PathBuf,
    at: u64,
    len: u64,
    sha: [u8; 32],
    pub unpacked: u64,
    /// it only renews a Vabrik that is there
    pub update: bool,
    /// this PC has a card that uses AMD's libraries; elsewhere they are left out
    pub amd: bool,
}

/// the cards that AMD's own engine is used for (the RX 7000 family). The same rule as in updates\hw.py, ROCM
fn for_amd(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let w: Vec<&str> = n.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let is = |w: &str, from: &str, second: &str, tail: &str| {
        let b = w.as_bytes();
        w.starts_with(from) && b.get(from.len()).is_some_and(|c| second.as_bytes().contains(c)) && w[from.len() + 1..].starts_with(tail)
    };
    let digits = |w: &str| is(w, "7", "6789", "") && w.len() >= 4 && w.as_bytes()[2..4].iter().all(|c| c.is_ascii_digit());
    w.iter().enumerate().any(|(i, x)| {
        let before = if i > 0 { w[i - 1] } else { "" };
        before == "rx" && digits(x) || x.strip_prefix("rx").is_some_and(digits) || ["radeon", "pro"].contains(&before) && is(x, "w7", "56789", "00") || before == "radeon" && is(x, "7", "468", "0m")
    })
}
use crate::os::{PLACES, cards, follow, start_menu};
pub use crate::os::{drives, free};

pub fn payload(file: &Path) -> Result<Payload, String> {
    let bad = || "This setup file is not complete. Copy or download it again.".to_string();
    let mut f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let all = f.metadata().map_err(|e| e.to_string())?.len();
    if all < TAIL {
        return Err(bad());
    }
    let mut t = [0u8; TAIL as usize];
    f.seek(SeekFrom::Start(all - TAIL)).and_then(|_| f.read_exact(&mut t)).map_err(|e| e.to_string())?;
    let n = |i: usize| u64::from_le_bytes(t[i..i + 8].try_into().unwrap());
    let len = n(32);
    let update = &t[48..56] == UPDATE;
    if !update && &t[48..56] != MARK || len == 0 || len > all - TAIL {
        return Err(bad());
    }
    Ok(Payload { file: file.into(), at: all - TAIL - len, len, sha: t[..32].try_into().unwrap(), unpacked: n(40), update, amd: cards().iter().any(|c| for_amd(c)) })
}

/// a drive with this much room takes the program and a few models
const ROOM: u64 = 100_000_000_000;
fn home() -> Option<PathBuf> {
    crate::os::home()
}
/// the places the setup's window offers with a press: (its name, the folder above, the room there). On Windows each drive; on Linux the person's own folder, and each
/// further disk that they may write to
pub fn places() -> Vec<(String, PathBuf, u64)> {
    #[cfg(windows)]
    return drives().into_iter().map(|(d, f)| (d.chars().take(2).collect(), PathBuf::from(d), f)).collect();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &Path| std::fs::metadata(p).map(|m| m.dev()).ok();
        let home = home().filter(|h| h.is_dir());
        let mut l: Vec<(String, PathBuf, u64)> = home.iter().map(|h| ("Home folder".into(), h.clone(), free(h).unwrap_or(0))).collect();
        for (d, f) in drives() {
            let p = PathBuf::from(d.trim_end_matches('/'));
            if let Some(n) = p.file_name().filter(|_| crate::os::may_put(&p) && home.as_deref().and_then(dev) != dev(&p)) {
                l.push((n.to_string_lossy().into_owned(), p.clone(), f));
            }
        }
        l
    }
}
/// the folder the setup proposes: where Vabrik is already (Windows' list of apps knows, or it is in a usual place), else one inside the user's own folder, where no other account of this PC can change
/// anything; on another drive only if that one is roomier and the user's own has no room for models
pub fn suggest() -> String {
    let home = home();
    // (at the top of a drive another account could have put a folder with such a mark, to get a program of its own started here)
    suggest_from(home.as_deref(), &crate::remove::listed(crate::remove::REAL), &if cfg!(unix) { vec![] } else { drives() }, &|p| p.join(INSTALLED).is_file() && crate::rights::there(p, home.as_deref()).is_none())
}
fn suggest_from(home: Option<&Path>, listed: &[PathBuf], drives: &[(String, u64)], there: &dyn Fn(&Path) -> bool) -> String {
    let own = home.map(|h| h.join("Vabrik")).filter(|p| p.to_string_lossy().chars().count() <= DIR_MAX);
    let tops: Vec<PathBuf> = drives.iter().map(|d| PathBuf::from(format!("{}Vabrik", d.0))).collect();
    // (where it went as long as it was "Open Desk")
    let before: Vec<PathBuf> = home.map(|h| h.join("OpenDesk")).into_iter().chain(drives.iter().map(|d| PathBuf::from(format!("{}OpenDesk", d.0)))).collect();
    let at = |p: &Path| drives.iter().position(|d| p.to_string_lossy().to_lowercase().starts_with(&d.0.to_lowercase()));
    let p = listed.iter().chain(&own).chain(&tops).chain(&before).find(|p| there(p)).or(own.as_ref().filter(|p| at(p).is_some_and(|i| i == 0 || drives[i].1 >= ROOM))).or(tops.first()).or(own.as_ref());
    p.map(|p| p.to_string_lossy().into_owned()).unwrap_or(crate::os::SOMEWHERE.into())
}

/// the folder for the one that was picked in Windows' own window: a Vabrik that is there, or right under it, else the picked one if
/// it is empty, else a new "Vabrik" inside it. So a drive, or a folder that is in use, can be picked too, and nothing mixes with what is there
pub fn placed(picked: &Path, update: bool) -> PathBuf {
    let under = picked.join("Vabrik");
    let empty = picked.parent().is_some() && std::fs::read_dir(picked).is_ok_and(|mut d| d.next().is_none());
    if picked.join(INSTALLED).is_file() || (!under.join(INSTALLED).is_file() && (update || empty)) { picked.into() } else { under }
}
/// may this file go there? As `check`; and a small update only where a whole Vabrik is
pub fn may(p: &Payload, dir: &Path) -> Result<bool, String> {
    if p.update && dir.is_absolute() {
        if !dir.join(INSTALLED).is_file() {
            return Err("Vabrik is not in that folder. This file only renews one that is there: give its folder, or use the whole setup file.".into());
        }
        if !was_done(dir) {
            return Err("The setup in that folder was never finished. Use the whole setup file.".into());
        }
    }
    check(dir, p.unpacked)
}
fn was_done(dir: &Path) -> bool {
    crate::store::read_state(&dir.join(INSTALLED), Value::is_object).is_some_and(|v| v["done"] == json!(true))
}
/// may it go there? Ok(true) = a Vabrik is there already and gets the new program files
pub fn check(dir: &Path, need: u64) -> Result<bool, String> {
    let s = dir.to_string_lossy();
    if !dir.is_absolute() || s.starts_with(r"\\") {
        return Err(format!("Give a folder on this PC, such as {}.", crate::os::SOMEWHERE));
    }
    if s.chars().count() > DIR_MAX {
        return Err(format!("That path is too long: {} characters at most.", DIR_MAX));
    }
    if dir.parent().is_none() {
        return Err("Give a folder, not a whole drive.".into());
    }
    if dir.is_file() {
        return Err("That is a file.".into());
    }
    let ours = dir.join(INSTALLED).is_file();
    if !ours && std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some()) {
        return Err("That folder already holds other files. Give a new folder.".into());
    }
    // (this only looks, and every two seconds while the setup's window is open. A Vabrik without a window makes room once the files go in: `closed`)
    if let Err(e) = in_use(dir)
        && !crate::ask::makes_room(&dir.join("app").join("state"))
    {
        return Err(e);
    }
    match free(dir) {
        None => Err("There is no such drive.".into()),
        // (what a setup that was closed while it unpacked left there goes before anything new comes)
        Some(f) if f < need.saturating_add(1 << 30) && f.saturating_add(size(&dir.join(NEW))) < need.saturating_add(1 << 30) => {
            let why = if ours && was_done(dir) { "The new files are unpacked beside the old ones first, so an update" } else { "This" };
            Err(format!("{} needs {} free on that drive; {} are free.", why, gb(need.saturating_add(1 << 30)), gb(f)))
        }
        _ => Ok(ours),
    }
}

/// how much lies in there
fn size(p: &Path) -> u64 {
    let Ok(d) = std::fs::read_dir(p) else { return 0 };
    d.flatten().map(|x| match x.metadata() {
        Ok(m) if m.is_dir() => size(&x.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    }).sum()
}
/// the version that is there, when this file would put an older one over it
pub fn older_than(dir: &Path) -> Option<String> {
    let v = crate::store::read_state(&dir.join(INSTALLED), Value::is_object).filter(|v| v["done"] == json!(true))?;
    let v = crate::util::str_of(&v, "version");
    crate::renew::newer(v, crate::renew::VERSION).then(|| v.to_string())
}

#[derive(Default)]
pub struct Progress {
    pub part: f32,
    /// what it is doing
    pub what: &'static str,
    /// the files are being exchanged: from here it goes through, or back, but does not stop halfway
    pub swap: bool,
    /// Ok(Some(..)) = installed, with a remark
    pub done: Option<Result<Option<String>, String>>,
    pub stop: bool,
    /// the old files stay until the new program has shown that it starts; what was exchanged is noted here
    keep: bool,
    kept: Vec<Moved>,
}
pub fn gb(n: u64) -> String {
    let g = n as f64 / 1e9;
    if g >= 10.0 { format!("{:.0} GB", g) } else { format!("{:.1} GB", g) }
}

/// inside the folder, so on the same drive: the new files until they are all there, and the old ones until the new ones are in place
const NEW: &str = "~od-new";
const TOO_OLD: &str = "This Vabrik is too old for the small update";
const OLD: &str = "~od-old";
/// what is exchanged as one: a mix of two versions of these would not work
const WHOLE: [&str; 4] = ["pi/node_modules", "runtime/python", "runtime/git", "runtime/node/node_modules/npm"];
fn whole(rel: &Path) -> bool {
    WHOLE.iter().any(|w| rel == Path::new(w))
}
const PI: &str = "pi/node_modules/@earendil-works/pi-coding-agent/package.json";
fn pi_version(dir: &Path) -> Option<Vec<u64>> {
    let v = crate::util::read_json(&dir.join(PI))?;
    let v: Vec<u64> = crate::util::str_of(&v, "version").split(['-', '+']).next()?.split('.').map_while(|n| n.parse().ok()).collect();
    (v.len() == 3).then_some(v)
}

/// Vabrik runs from there: its program cannot be written to
pub fn closed(dir: &Path) -> Result<(), String> {
    // (one without a window, that answers a terminal, makes room by itself)
    let state = dir.join("app").join("state");
    if crate::ask::make_room(&state) {
        let _ = crate::store::lock_state(&state, 8000);
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    in_use(dir)
}
/// the same, only looked at
fn in_use(dir: &Path) -> Result<(), String> {
    for (exe, name) in [DESK_EXE, OLD_EXE].iter().zip(NAMES).map(|(e, n)| (dir.join(e), n)).filter(|(e, _)| e.is_file()) {
        // (Linux lets a program that runs be written to; which one runs is asked there)
        if cfg!(unix) && crate::os::held(&exe) {
            return Err(format!("{} is open in that folder. Close it first.", name));
        }
        match std::fs::OpenOptions::new().write(true).open(&exe) {
            Ok(_) => {}
            Err(e) if e.raw_os_error() == Some(crate::os::BUSY) => return Err(format!("{} is open in that folder. Close it first.", name)),
            Err(e) => return Err(format!("The program in that folder cannot be replaced: {}", e)),
        }
    }
    Ok(())
}

/// read the package and give it to `to`, from its beginning to its end; only the whole one with the right checksum is Ok(true). Ok(false): `to` had enough
fn feed(p: &Payload, pr: &Mutex<Progress>, from: f32, till: f32, to: &mut dyn FnMut(&[u8]) -> bool) -> Result<bool, String> {
    let e = |x: std::io::Error| format!("The setup file could not be read: {}", x);
    let mut f = std::fs::File::open(&p.file).map_err(e)?;
    f.seek(SeekFrom::Start(p.at)).map_err(e)?;
    let (mut left, mut h, mut buf) = (p.len, Sha256::new(), vec![0u8; 1 << 20]);
    while left > 0 {
        if pr.lock().unwrap().stop {
            return Err("Stopped. Nothing was changed.".into());
        }
        let n = buf.len().min(left as usize);
        f.read_exact(&mut buf[..n]).map_err(e)?;
        h.update(&buf[..n]);
        if !to(&buf[..n]) {
            return Ok(false);
        }
        left -= n as u64;
        pr.lock().unwrap().part = from + (till - from) * (1.0 - left as f32 / p.len as f32);
    }
    if h.finalize().as_slice() != p.sha { Err("This setup file is damaged. Copy or download it again.".into()) } else { Ok(true) }
}

/// move a file or folder on the same drive. A virus scanner holds new files for a moment, so it is tried for a few seconds
pub fn mv(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{} could not be made: {}", p.display(), e))?;
    }
    let mut n = 0;
    loop {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if n < 12 && matches!(e.raw_os_error(), Some(5 | 32)) => {
                n += 1;
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => return Err(format!("{} is in use by another program, or this PC does not let it be changed", from.display())),
            Err(e) => return Err(format!("{} could not be moved: {}", from.display(), e)),
        }
    }
}
pub fn names(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v = std::fs::read_dir(dir).and_then(|d| d.map(|x| x.map(|x| PathBuf::from(x.file_name()))).collect::<Result<Vec<_>, _>>()).map_err(|e| format!("{} could not be read: {}", dir.display(), e))?;
    v.sort();
    Ok(v)
}
fn remove(p: &Path) -> Result<(), String> {
    let r = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
    match r {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{} could not be deleted: {}. Close the programs that use it, or restart this PC, then start the setup again.", p.display(), e)),
        _ => Ok(()),
    }
}

enum Moved {
    Away(PathBuf),
    In(PathBuf),
}
/// put `rel` from the new files in place. What is there moves aside first; folders that both have are merged, so files the package does not know stay
fn place(dir: &Path, rel: &Path, log: &mut Vec<Moved>) -> Result<(), String> {
    let (new, here) = (dir.join(NEW).join(rel), dir.join(rel));
    if new.is_dir() && here.is_dir() && !whole(rel) {
        for n in names(&new)? {
            place(dir, &rel.join(n), log)?;
        }
        return Ok(());
    }
    if here.exists() {
        // the program itself is never missing, not for a moment: it is what finishes an update that was cut off. (A second name keeps the old one; a drive
        // without second names goes the other way)
        let old = dir.join(OLD).join(rel);
        if is_desk(rel) && old.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok()) && std::fs::hard_link(&here, &old).is_ok() {
            mv(&new, &here)?;
            log.extend([Moved::Away(rel.into()), Moved::In(rel.into())]);
            return Ok(());
        }
        mv(&here, &old)?;
        log.push(Moved::Away(rel.into()));
    }
    mv(&new, &here)?;
    log.push(Moved::In(rel.into()));
    Ok(())
}
fn is_desk(rel: &Path) -> bool {
    rel == Path::new(DESK_EXE)
}
fn undo(dir: &Path, log: &[Moved]) -> Result<(), String> {
    for m in log.iter().rev() {
        match m {
            // (the old one takes its place in one step)
            Moved::In(r) if is_desk(r) && dir.join(OLD).join(r).exists() => {}
            Moved::In(r) => mv(&dir.join(r), &dir.join(NEW).join(r))?,
            Moved::Away(r) => mv(&dir.join(OLD).join(r), &dir.join(r))?,
        }
    }
    Ok(())
}
/// after an exchange that was cut off (power, a killed setup): every old file goes back to where it was
fn restore(dir: &Path, rel: &Path) -> Result<(), String> {
    let (old, here) = (dir.join(OLD).join(rel), dir.join(rel));
    if old.is_dir() && here.is_dir() && !whole(rel) {
        for n in names(&old)? {
            restore(dir, &rel.join(n))?;
        }
        return Ok(());
    }
    if !old.exists() {
        return Ok(());
    }
    if here.exists() && !is_desk(rel) {
        mv(&here, &dir.join(NEW).join("~back").join(rel))?;
    }
    mv(&old, &here)
}

/// what the setup file does not carry and the person can switch on in its window: Vabrik fetches it when it opens (updates.rs, `updates_wanted`)
pub const PARTS: [(&str, &str, &str); 2] = [
    ("small", "Small model, 1 GB download", "Answers on any PC, without an account and without internet. Good for short questions."),
    ("voice", "Voice, 0.9 GB download", "Listens to you and reads answers aloud, all on this PC."),
];
/// what was switched on and is not fetched yet
pub fn wanted(dir: &Path) -> Vec<String> {
    let v = crate::store::read_state(&dir.join(INSTALLED), Value::is_object).unwrap_or_default();
    v["wants"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|w| PARTS.iter().any(|p| p.0 == *w)).map(String::from).collect()
}
pub fn want(dir: &Path, l: &[String]) -> Result<(), String> {
    let mut v = crate::store::read_state(&dir.join(INSTALLED), Value::is_object).unwrap_or(json!({}));
    v["wants"] = json!(l);
    crate::store::write_json(&dir.join(INSTALLED), &v).map_err(|e| e.to_string())
}
/// `done`: it was complete once, so what the updater looks after counts. `updating`: files are being exchanged right now. Two things: an update that
/// breaks off does not make a complete one incomplete
pub fn mark(dir: &Path, done: bool, updating: bool) -> Result<(), String> {
    let v = json!({"program": "Vabrik", "version": crate::renew::VERSION, "done": done, "updating": updating, "wants": wanted(dir), "at": crate::util::now_ms()});
    crate::store::write_json(&dir.join(INSTALLED), &v).map_err(|x| x.to_string())
}

/// the new files beside the old ones, in NEW
fn unpack(p: &Payload, dir: &Path, complete: bool, pr: &Mutex<Progress>) -> Result<(), String> {
    let to = dir.join(NEW);
    std::fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(crate::os::tar());
    cmd.args(["-xzf", "-"]).current_dir(&to).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped());
    for keep in ["runtime/python", "runtime/node", "runtime/git"] {
        if complete && dir.join(keep).is_dir() {
            crate::os::leave(&mut cmd, keep); // (only at the top, not a folder of that name further down)
        }
    }
    // (the engine for the processor: its version is in its name, and it is not unpacked over itself)
    for n in names(dir)?.iter().filter_map(|n| n.to_str()).filter(|n| complete && n.starts_with("llama.cpp-cpu-")) {
        crate::os::leave(&mut cmd, n);
    }
    if !p.amd {
        crate::os::leave(&mut cmd, "rocm-*");
    }
    crate::util::hidden(&mut cmd);
    let mut ch = cmd.spawn().map_err(|x| format!("The system's own unpacker (tar) did not start: {}", x))?;
    let mut to = ch.stdin.take().unwrap();
    let mut err = ch.stderr.take().unwrap();
    let said = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let fed = feed(p, pr, 0.15, 0.95, &mut |b| to.write_all(b).is_ok());
    drop(to);
    if fed.is_err() {
        let _ = ch.kill();
    }
    let ok = ch.wait().map_err(|e| e.to_string())?.success();
    let said = said.join().unwrap_or_default();
    if !fed? || !ok {
        // (its first line names the file and what was wrong, a full drive say; the last one only says that something was)
        return Err(format!("Unpacking failed: {}", said.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("tar gave no reason")));
    }
    names_again(&dir.join(NEW).join("runtime/git"))
}

/// Git has the same file under several names, and only one of each came along. The others are second names of it on the disk (hard links, the way Git's
/// own setup does it), or copies where the disk knows no such thing
fn names_again(git: &Path) -> Result<(), String> {
    let f = git.join(SAME);
    if !f.is_file() {
        return Ok(());
    }
    let bad = || "This setup file is not complete. Copy or download it again.".to_string();
    let v = crate::util::read_json(&f).ok_or_else(bad)?;
    for g in v.as_array().ok_or_else(bad)? {
        let g: Vec<&str> = g.as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect();
        let (first, more) = g.split_first().ok_or_else(bad)?;
        let first = git.join(first);
        for m in more {
            let to = git.join(m);
            let made = std::fs::create_dir_all(to.parent().unwrap_or(git)).and_then(|_| std::fs::hard_link(&first, &to).or_else(|_| std::fs::copy(&first, &to).map(|_| ())));
            made.map_err(|e| format!("{} could not be made: {}", to.display(), e))?;
        }
    }
    remove(&f)
}

/// what of the new files is not wanted here
fn leave_out(dir: &Path, complete: bool) -> Result<(), String> {
    let new = dir.join(NEW);
    // the updater keeps Pi current: a newer or equal one stays, with everything it was installed with
    if complete && pi_version(dir).is_some_and(|h| pi_version(&new).is_none_or(|n| h >= n)) {
        for f in ["pi/node_modules", "pi/package.json", "pi/package-lock.json"] {
            remove(&new.join(f))?;
        }
    }
    // the owner's own list of settings to try
    if dir.join("lab/configs.json").exists() {
        remove(&new.join("lab/configs.json"))?;
    }
    // AMD's libraries: the folder's name is their version, and the one here may hold more than ours. Only what is missing is added
    fn missing_only(new: &Path, here: &Path) -> Result<(), String> {
        for n in names(new)? {
            let (n, h) = (new.join(&n), here.join(&n));
            if n.is_dir() && h.is_dir() {
                missing_only(&n, &h)?;
            } else if h.exists() {
                remove(&n)?;
            }
        }
        Ok(())
    }
    for n in names(&new)?.into_iter().filter(|n| n.to_string_lossy().starts_with("rocm-") && dir.join(n).is_dir()) {
        missing_only(&new.join(&n), &dir.join(&n))?;
    }
    Ok(())
}

/// a small update: is everything here that it leaves out? Looked at before anything is exchanged
fn fits(dir: &Path, amd: bool) -> Result<(), String> {
    let f = dir.join(NEW).join(NEEDS);
    let v = crate::util::read_json(&f).filter(|v| v["files"].is_object() && v["dirs"].is_array()).ok_or("This update file is not complete. Copy or download it again.")?;
    remove(&f)?;
    let dirs = v["dirs"].as_array().unwrap().iter().filter_map(|d| d.as_str()).filter(|d| !dir.join(d).is_dir());
    // (0: any file of that name will do, as with the whole setup file)
    let same = |f: &str, n: u64| std::fs::metadata(dir.join(f)).is_ok_and(|m| m.is_file() && (n == 0 || m.len() == n));
    let files = v["files"].as_object().unwrap().iter().filter(|(f, _)| amd || !f.starts_with("rocm-")).filter(|(f, n)| !same(f, n.as_u64().unwrap_or(0))).map(|(f, _)| f.as_str());
    let mut no: Vec<&str> = dirs.chain(files).collect();
    let pi: Vec<u64> = v["pi"].as_array().into_iter().flatten().filter_map(|n| n.as_u64()).collect();
    if pi_version(dir).is_none_or(|h| h < pi) {
        no.push("pi");
    }
    match no.first() {
        None => Ok(()),
        Some(f) => {
            let n = if no.len() == 1 { "1 part here is".to_string() } else { format!("{} parts here are", no.len()) };
            let first = crate::os::native(f);
            Err(format!("{TOO_OLD}: {} missing or older than it needs ({}). Nothing was changed. Use the whole setup file this once; chats, models and settings stay.", n, first))
        }
    }
}

pub fn install(p: &Payload, dir: &Path, shortcut: bool, pr: &Mutex<Progress>) -> Result<Option<String>, String> {
    let real = LISTED.load(std::sync::atomic::Ordering::Relaxed);
    let menu: &dyn Fn(&Path) -> Result<(), String> = &start_menu;
    let list = |d: &Path| crate::remove::list(crate::remove::REAL, d, p.unpacked);
    let list: &dyn Fn(&Path) -> Result<(), String> = &list;
    let lead: &dyn Fn(&Path) -> Result<(), String> = &|d| follow(d, PLACES);
    // (a service that made room for this setup goes on)
    let on: &dyn Fn(&Path) -> Result<(), String> = &|d| crate::os::goes_on(&d.join(DESK_EXE));
    let relist: &dyn Fn(&Path) -> Result<(), String> = &|d| crate::remove::relist(crate::remove::REAL, d, crate::renew::VERSION);
    let after: Vec<_> = if p.update {
        // (its entries are as the whole setup made them, or as the owner wanted them; those with the old name get the new one)
        [real.then_some(lead), real.then_some(relist), real.then_some(on)].into_iter().flatten().collect()
    } else {
        [shortcut.then_some(menu), real.then_some(list), real.then_some(lead), real.then_some(on)].into_iter().flatten().collect()
    };
    let r = install_with(p, dir, home().as_deref(), &after, pr);
    // (one that made room goes on as it was, too)
    if r.is_err() && real {
        let _ = on(dir);
    }
    r
}
fn install_with(p: &Payload, dir: &Path, home: Option<&Path>, after: &[&dyn Fn(&Path) -> Result<(), String>], pr: &Mutex<Progress>) -> Result<Option<String>, String> {
    let say = |what: &'static str, swap: bool| {
        let mut p = pr.lock().unwrap();
        (p.what, p.swap) = (what, swap);
    };
    may(p, dir)?;
    // a damaged file is found before anything is touched
    say("Checking the setup file", false);
    feed(p, pr, 0.0, 0.15, &mut |_| true)?;
    closed(dir)?;
    let (made, first) = (!dir.exists(), !dir.join(INSTALLED).is_file());
    let open = if first { crate::rights::make(dir, home)? } else { crate::rights::there(dir, home) };
    let r = {
        // one setup at a time in one folder; the file goes when this one ends, however it ends
        let _one = crate::os::alone(&dir.join("~od-lock")).map_err(|e| if e.raw_os_error() == Some(crate::os::BUSY) { "Another setup is working in that folder.".to_string() } else { format!("Nothing can be written in that folder: {}", e) })?;
        renew(p, dir, pr, &say)
    };
    // nothing of a first install is there: neither is its mark. (With anything left the mark stays, or the next setup would take it for someone else's folder)
    if r.is_err() && first && names(dir).is_ok_and(|n| n.iter().all(|n| n == Path::new(INSTALLED))) {
        let _ = std::fs::remove_file(dir.join(INSTALLED));
        if made {
            let _ = std::fs::remove_dir(dir); // (only when it is empty)
        }
    }
    r?;
    // everything is in place: an entry in the Start menu or in Windows' list that cannot be made is a remark, not a failure
    let said: Vec<String> = open.into_iter().chain(after.iter().filter_map(|m| m(dir).err())).collect();
    Ok((!said.is_empty()).then(|| said.join(" ")))
}
fn renew(p: &Payload, dir: &Path, pr: &Mutex<Progress>, say: &dyn Fn(&'static str, bool)) -> Result<(), String> {
    let was = crate::store::read_state(&dir.join(INSTALLED), Value::is_object).unwrap_or(json!({}));
    let complete = was["done"] == json!(true);
    if was["updating"] == json!(true) && dir.join(OLD).is_dir() {
        say("Putting an interrupted update back first", true);
        for n in names(&dir.join(OLD))? {
            restore(dir, &n)?;
        }
    }
    mark(dir, complete, false)?;
    remove(&dir.join(OLD))?;
    remove(&dir.join(NEW))?;
    say("Unpacking", false);
    let ready = unpack(p, dir, complete, pr).and_then(|_| if p.update { fits(dir, p.amd) } else { Ok(()) }).and_then(|_| leave_out(dir, complete)).and_then(|_| {
        // (it may have been opened, or stopped, meanwhile)
        let (stop, keep) = {
            let pr = pr.lock().unwrap();
            (pr.stop, pr.keep)
        };
        if stop {
            return Err("Stopped. Nothing was changed.".into());
        }
        if keep {
            settled(&dir.join(NEW))?;
        }
        closed(dir)
    });
    if let Err(e) = ready {
        let _ = remove(&dir.join(NEW));
        return Err(e);
    }
    say("Putting the files in place", true);
    crate::own::aside(dir);
    mark(dir, complete, true)?;
    // the program itself last
    let mut all = names(&dir.join(NEW))?;
    all.sort_by_key(|n| n == Path::new("desk"));
    let mut log = vec![];
    let mut put = all.iter().try_for_each(|n| place(dir, n, &mut log));
    // the program by its old name goes with the old files
    if put.is_ok() && dir.join(DESK_EXE).is_file() && dir.join(OLD_EXE).is_file() {
        put = mv(&dir.join(OLD_EXE), &dir.join(OLD).join(OLD_EXE)).map(|_| log.push(Moved::Away(OLD_EXE.into())));
    }
    if let Err(e) = put {
        if let Err(u) = undo(dir, &log) {
            // (the mark still says that it is half done: the next start of the setup puts it back)
            return Err(format!("{}, and putting the old files back did not work either: {}. Close all programs that use that folder and start the setup again: it puts them back first.", e, u));
        }
        mark(dir, complete, false)?;
        let _ = (remove(&dir.join(NEW)), remove(&dir.join(OLD)));
        return Err(format!("{}. Everything is as it was before. Close it and try again.", e));
    }
    mark(dir, true, false)?;
    let keep = {
        let mut pr = pr.lock().unwrap();
        pr.part = 1.0;
        if pr.keep {
            pr.kept = log;
        }
        pr.keep
    };
    let _ = remove(&dir.join(NEW));
    if !keep {
        let _ = remove(&dir.join(OLD));
    }
    Ok(())
}
/// what was unpacked is really on the disk, not only on its way there: after a power cut the old files are gone and these are all there is
fn settled(dir: &Path) -> Result<(), String> {
    for n in names(dir)? {
        let p = dir.join(n);
        if p.is_dir() {
            settled(&p)?;
        } else {
            let mut o = std::fs::OpenOptions::new();
            o.write(true).open(&p).and_then(|f| f.sync_all()).map_err(|e| format!("{} could not be written: {}", p.display(), e))?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- started by Vabrik itself (renew.rs)
/// how long a new program may take until its window is there; longer than that it runs, and is left alone
const UP: u64 = 120;
/// waits until Vabrik is closed, exchanges the files, starts the new program and stays until its window is there. One that ends before that is taken
/// back, and the version before starts. What went wrong is left for Vabrik to tell (failed.json). Err: nothing could be started, so this window says it
pub fn by_itself(p: &Payload, dir: &Path, wait: u64, start: &dyn Fn(&Path) -> Result<std::process::Child, String>, pr: &Mutex<Progress>) -> Result<(), String> {
    let desk = dir.join("app").join("state").join("renew");
    // (`own`: this version itself does not work here. Anything else may pass)
    let failed = |why: &str, own: bool| {
        let _ = crate::store::write_json(&desk.join("failed.json"), &json!({"version": crate::renew::VERSION, "why": why, "own": own, "at": crate::util::now_ms()}));
    };
    let shut = |secs: u64| {
        let t0 = std::time::Instant::now();
        loop {
            match closed(dir) {
                Err(_) if t0.elapsed().as_secs() < secs => std::thread::sleep(std::time::Duration::from_millis(300)),
                r => return r,
            }
        }
    };
    pr.lock().unwrap().what = "Waiting until Vabrik is closed";
    if !p.update {
        return Err("This is not an update file.".into());
    }
    // (still open, in a terminal say: nothing was touched, and it goes in at a later start)
    if shut(wait).is_err() {
        failed("The update did not go in, because another Vabrik was still open, in a terminal for example. Close it, then restart Vabrik.", false);
        return start(dir).map(|_| ());
    }
    // nobody opens it meanwhile. (Somebody just did, or another update is at work: then there is nothing to do here)
    let Some(hold) = crate::store::lock_state(&dir.join("app").join("state"), 1500) else { return Ok(()) };
    let mut before = crate::store::read_state(&dir.join(INSTALLED), Value::is_object).unwrap_or(json!({}));
    before["updating"] = json!(false);
    pr.lock().unwrap().keep = true;
    let done = install(p, dir, false, pr);
    drop(hold);
    if let Err(e) = done {
        failed(&e, e.starts_with(TOO_OLD));
        return start(dir).map(|_| ()).map_err(|s| format!("{} {}", e, s));
    }
    pr.lock().unwrap().what = "Opening the new version";
    let _ = std::fs::remove_file(desk.join("up.json"));
    let _ = crate::store::write_json(&desk.join("go.json"), &json!({"version": crate::renew::VERSION, "from": before["version"]}));
    let up = || crate::util::read_json(&desk.join("up.json")).is_some_and(|v| v.is_object());
    let why = match start(dir) {
        Err(e) => Some(e),
        Ok(mut child) => {
            let t0 = std::time::Instant::now();
            loop {
                if up() {
                    break None;
                }
                if let Ok(Some(s)) = child.try_wait() {
                    // (it may have written the word and ended right then)
                    break (!up()).then(|| format!("It ended before {} ({}).", if crate::os::no_screen() { "it was up" } else { "its window opened" }, s));
                }
                if t0.elapsed().as_secs() > UP {
                    break None;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    };
    let Some(why) = why else {
        let _ = (remove(&dir.join(OLD)), std::fs::remove_file(desk.join("up.json")));
        return Ok(());
    };
    failed(&why, true);
    pr.lock().unwrap().what = "Putting the version before back";
    let _ = std::fs::remove_file(desk.join("go.json"));
    let log = std::mem::take(&mut pr.lock().unwrap().kept);
    shut(20)?;
    mark(dir, true, true)?;
    undo(dir, &log).map_err(|e| format!("The new version did not start, and the one before could not be put back: {}. Start the setup file: chats, models and settings stay.", e))?;
    crate::store::write_json(&dir.join(INSTALLED), &before).map_err(|e| e.to_string())?;
    let _ = (remove(&dir.join(NEW)), remove(&dir.join(OLD)));
    if LISTED.load(std::sync::atomic::Ordering::Relaxed) {
        let _ = crate::remove::relist(crate::remove::REAL, dir, crate::util::str_of(&before, "version"));
    }
    start(dir).map(|_| ())
}

pub fn begin(dir: &Path) -> Result<std::process::Child, String> {
    let exe = dir.join(DESK_EXE);
    // (--as-is: it does not look for an update to put in first)
    std::process::Command::new(&exe).arg("--as-is").current_dir(exe.parent().unwrap()).spawn().map_err(|e| format!("Vabrik did not start: {}", e))
}

/// `--quiet --dir <folder> [--with small,voice] [--no-shortcut]` installs without a window (--no-shortcut: nothing in the Start menu, nor in Windows' list of apps); `--shots <dir>` is the window's own test
pub fn main(args: &[String]) -> i32 {
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let exe = get("--package").map(PathBuf::from).or_else(|| std::env::current_exe().ok()).unwrap_or_default();
    let p = payload(&exe);
    let bare = args.iter().any(|a| a == "--no-shortcut");
    LISTED.store(!bare, std::sync::atomic::Ordering::Relaxed);
    // Vabrik fetched this file and closes now: no question is asked, and it opens again by itself
    if args.iter().any(|a| a == "--renew") {
        if args.iter().any(|a| a == "--box") {
            return by_box(p, Path::new(&get("--dir").unwrap_or_default()));
        }
        return crate::ui::installui::renew(p, get("--dir").unwrap_or_default(), get("--wait").and_then(|w| w.parse().ok()).unwrap_or(90));
    }
    let wants: Vec<String> = get("--with").iter().flat_map(|w| w.split(',')).map(String::from).collect();
    if args.iter().any(|a| a == "--quiet") {
        crate::attach_console();
        let r = p.and_then(|p| {
            let dir = get("--dir").ok_or("--dir is missing")?;
            if let Some(w) = wants.iter().find(|w| PARTS.iter().all(|p| p.0 != w.as_str())) {
                return Err(format!("--with takes {}, not {}.", PARTS.map(|p| p.0).join(" or "), w));
            }
            if let Some(v) = older_than(Path::new(&dir)) {
                return Err(format!("Vabrik {} is there, and this file holds the older {}. Nothing was changed.", v, crate::renew::VERSION));
            }
            let r = install(&p, Path::new(&dir), !bare, &Mutex::new(Progress::default()))?;
            if !wants.is_empty() {
                want(Path::new(&dir), &wants)?;
            }
            Ok(r)
        });
        return match r {
            Ok(note) => {
                println!("installed{}", note.map(|n| format!(". {}", n)).unwrap_or_default());
                0
            }
            Err(e) => {
                eprintln!("{}", e);
                1
            }
        };
    }
    if get("--shots").is_none() && crate::os::no_screen() {
        return crate::wordsetup::run(p, get("--dir"), !bare);
    }
    crate::ui::installui::run(p, get("--dir").or_else(|| Some(suggest())), !bare, wants, get("--shots").map(PathBuf::from))
}

/// the same on a PC without a screen: this program stands in the service's place. The new Vabrik is started once to see whether it does, ends again,
/// and then the service starts what is there now (boxunit.rs, AGAIN)
fn by_box(p: Result<Payload, String>, dir: &Path) -> i32 {
    let begin = |dir: &Path| {
        let exe = dir.join(DESK_EXE);
        std::process::Command::new(&exe).args(["--serve", "--stay", "--as-is"]).current_dir(exe.parent().unwrap()).spawn().map_err(|e| format!("Vabrik did not start: {}", e))
    };
    if let Err(e) = p.and_then(|p| by_itself(&p, dir, 10, &begin, &Mutex::new(Progress::default()))) {
        eprintln!("{}", e);
    }
    let state = dir.join("app").join("state");
    if crate::ask::make_room(&state) {
        let _ = crate::store::lock_state(&state, 20_000);
    }
    crate::boxunit::AGAIN
}
/// by_itself, beside the window that shows it
pub fn start_by_itself(p: Payload, dir: PathBuf, wait: u64, pr: Arc<Mutex<Progress>>) -> std::thread::JoinHandle<Result<(), String>> {
    std::thread::spawn(move || {
        let r = by_itself(&p, &dir, wait, &begin, &pr);
        pr.lock().unwrap().done = Some(r.clone().map(|_| None));
        r
    })
}
/// in the background, for the window
pub fn start(p: Payload, dir: PathBuf, shortcut: bool, wants: Vec<String>, pr: Arc<Mutex<Progress>>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let r = install(&p, &dir, shortcut, &pr).and_then(|n| if wants.is_empty() { Ok(n) } else { want(&dir, &wants).map(|_| n) });
        pr.lock().unwrap().done = Some(r);
        wake();
    });
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::os::windows::fs::OpenOptionsExt;

    /// a folder of its own for one test, gone afterwards
    struct Box_(PathBuf);
    impl Box_ {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("odi-{}-{}", name, std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            // (the tests say nothing on a PC whose temp folder has a long path, so they must not pass there either)
            assert!(d.join("a b").to_string_lossy().chars().count() <= DIR_MAX, "the temp folder's path is too long for this test: {}", d.display());
            Box_(d)
        }
        fn to(&self) -> PathBuf {
            self.0.join("a b")
        }
    }
    impl Drop for Box_ {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn put(d: &Path, files: &[(&str, &str)]) {
        for (f, t) in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
    }
    fn pi(v: &str) -> String {
        format!("{{\"version\":\"{}\"}}", v)
    }
    const PACKED: [(&str, &str); 16] = [
        ("llama.cpp-cpu-b5/llama-server.exe", "new"),
        ("desk/vabrik.exe", "new"),
        ("desk/extensions/a.ts", "new"),
        ("desk/x/runtime/git/keep.txt", "new"),
        ("llmroot.py", "new"),
        ("lab/configs.json", "{}"),
        ("lab/qlab.py", "new"),
        ("pi/package.json", "new"),
        ("pi/extensions/loopguard-core.ts", "new"),
        ("pi/node_modules/a.js", "new"),
        ("rocm-10.0/bin/hipblas.dll", "ours"),
        ("rocm-10.0/bin/rocblas/library/k.dat", "ours"),
        ("runtime/git/git.exe", "new"),
        ("runtime/git/same.json", r#"[["git.exe", "bin/git-a.exe", "libexec/x/git-b.exe"]]"#),
        ("runtime/node/node.exe", "new"),
        ("runtime/vc/c.dll", "new"),
    ];
    fn pack(d: &Path, broken: bool) -> Payload {
        let src = d.join("src");
        let _ = std::fs::remove_dir_all(&src);
        put(&src, &PACKED);
        put(&src, &[(PI, &pi("1.2.0"))]);
        std::fs::create_dir_all(src.join("app/state")).unwrap();
        let gz = d.join("p.tgz");
        assert!(std::process::Command::new(r"C:\Windows\System32\tar.exe").args(["-czf"]).arg(&gz).arg("-C").arg(&src).args(["app", "desk", "lab", "llama.cpp-cpu-b5", "llmroot.py", "pi", "rocm-10.0", "runtime"]).status().unwrap().success());
        seal(d, &std::fs::read(&gz).unwrap(), broken)
    }
    /// the small update of the same files: without Pi, the run-times, AMD's libraries and the small model, and with the list of what it left out
    fn pack_small(d: &Path, needs: Value) -> Payload {
        let d = &d.join("small"); // (beside the whole setup file, not over it)
        let src = d.join("src");
        let _ = std::fs::remove_dir_all(&src);
        put(&src, &PACKED.iter().copied().filter(|f| ["desk/", "lab/", "llmroot.py", "pi/ext", "runtime/vc"].iter().any(|x| f.0.starts_with(x))).collect::<Vec<_>>());
        put(&src, &[(NEEDS, &needs.to_string())]);
        let gz = d.join("p.tgz");
        assert!(std::process::Command::new(r"C:\Windows\System32\tar.exe").args(["-czf"]).arg(&gz).arg("-C").arg(&src).args(["desk", "lab", "llmroot.py", "pi", "runtime", NEEDS]).status().unwrap().success());
        let p = seal(d, &std::fs::read(&gz).unwrap(), false);
        let mut b = std::fs::read(&p.file).unwrap();
        let n = b.len();
        b[n - 8..].copy_from_slice(UPDATE);
        let s = d.join("update.exe");
        std::fs::write(&s, b).unwrap();
        Payload { amd: true, ..payload(&s).unwrap() }
    }
    fn seal(d: &Path, z: &[u8], broken: bool) -> Payload {
        let mut o = b"MZ the program itself".to_vec();
        o.extend(z);
        let mut h: [u8; 32] = Sha256::digest(z).into();
        if broken {
            h[0] ^= 1;
        }
        o.extend(h);
        o.extend((z.len() as u64).to_le_bytes());
        o.extend(1000u64.to_le_bytes());
        o.extend(MARK);
        let s = d.join("setup.exe");
        std::fs::write(&s, o).unwrap();
        Payload { amd: true, ..payload(&s).unwrap() }
    }
    /// what of PACKED is there afterwards: the list of Git's other names is used up
    fn kept() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
        PACKED.iter().filter(|f| f.0 != "runtime/git/same.json")
    }
    /// every file with its text; the mark only as what it says
    fn all(d: &Path) -> BTreeMap<String, String> {
        fn walk(d: &Path, at: &Path, m: &mut BTreeMap<String, String>) {
            for x in std::fs::read_dir(at).unwrap().flatten() {
                let (p, r) = (x.path(), x.path().strip_prefix(d).unwrap().to_string_lossy().replace('\\', "/"));
                if p.is_dir() {
                    walk(d, &p, m);
                } else if r == INSTALLED {
                    let v = crate::util::read_json(&p).unwrap();
                    m.insert(r, format!("done {} updating {}", v["done"], v["updating"]));
                } else if !r.starts_with(INSTALLED) {
                    m.insert(r, String::from_utf8_lossy(&std::fs::read(p).unwrap()).into());
                }
            }
        }
        let mut m = BTreeMap::new();
        walk(d, d, &mut m);
        m
    }
    fn go(p: &Payload, to: &Path) -> Result<Option<String>, String> {
        install_with(p, to, to.parent(), &[], &Mutex::new(Progress::default()))
    }
    /// a Vabrik that was installed, then used and updated by its owner; Pi `v`
    fn used(p: &Payload, to: &Path, v: &str) {
        go(p, to).unwrap();
        put(to, &[(PI, &pi(v)), ("pi/node_modules/old.js", "old"), ("pi/package.json", "old")]);
        put(to, &[("desk/vabrik.exe", "old"), ("desk/extensions/a.ts", "old"), ("desk/extensions/own.ts", "mine"), ("llmroot.py", "old"), ("lab/configs.json", "mine"), ("pi/extensions/loopguard-core.ts", "old"), ("app/state/s.json", "mine"), ("owner.txt", "mine")]);
        put(to, &[("runtime/node/node.exe", "updated"), ("rocm-10.0/bin/hipblas.dll", "full"), ("rocm-10.0/bin/more.dll", "full")]);
        std::fs::remove_file(to.join("rocm-10.0/bin/rocblas/library/k.dat")).unwrap();
    }

    #[test]
    fn installs_and_updates_only_the_program() {
        let b = Box_::new("a");
        let (p, to) = (pack(&b.0, false), b.to());
        assert_eq!(go(&p, &to), Ok(None));
        let a = all(&to);
        assert!(kept().all(|(f, t)| a[*f] == *t) && to.join("app/state").is_dir() && a[INSTALLED] == "done true updating false" && a.len() == PACKED.len() + 3, "{:?}", a);
        // Git's other names are there, and take no room: a word written into one stands in all
        assert!(a["runtime/git/bin/git-a.exe"] == "new" && a["runtime/git/libexec/x/git-b.exe"] == "new");
        std::fs::OpenOptions::new().append(true).open(to.join("runtime/git/bin/git-a.exe")).and_then(|mut f| f.write_all(b"er")).unwrap();
        assert_eq!(all(&to)["runtime/git/git.exe"], "newer");

        // a newer Pi stays, all of it; its extension of ours is still replaced
        used(&p, &to, "1.10.0");
        go(&p, &to).unwrap();
        let a = all(&to);
        for (f, t) in [("desk/vabrik.exe", "new"), ("desk/extensions/a.ts", "new"), ("llmroot.py", "new"), ("pi/extensions/loopguard-core.ts", "new"), ("desk/x/runtime/git/keep.txt", "new")] {
            assert_eq!(a[f], t, "{} is the program's: replaced", f);
        }
        for (f, t) in [("pi/node_modules/old.js", "old"), ("pi/package.json", "old"), ("desk/extensions/own.ts", "mine"), ("lab/configs.json", "mine"), ("app/state/s.json", "mine"), ("owner.txt", "mine"), ("runtime/node/node.exe", "updated")] {
            assert_eq!(a[f], t, "{} is the owner's or the updater's: stays", f);
        }
        // AMD's libraries: a fuller folder keeps every file it has, and gets what it lacks
        assert_eq!((a["rocm-10.0/bin/hipblas.dll"].as_str(), a["rocm-10.0/bin/more.dll"].as_str(), a["rocm-10.0/bin/rocblas/library/k.dat"].as_str()), ("full", "full", "ours"));
        assert!(!to.join(NEW).exists() && !to.join(OLD).exists());

        // an older Pi is replaced as a whole: nothing of the old one is left in between; the same one stays
        used(&p, &to, "1.1.9");
        std::fs::remove_file(to.join("lab/configs.json")).unwrap();
        go(&p, &to).unwrap();
        let a = all(&to);
        assert!(!a.contains_key("pi/node_modules/old.js") && a["pi/node_modules/a.js"] == "new" && a["pi/package.json"] == "new" && a[PI] == pi("1.2.0") && a["lab/configs.json"] == "{}", "{:?}", a);
        used(&p, &to, "1.2.0");
        go(&p, &to).unwrap();
        assert_eq!(all(&to)["pi/node_modules/old.js"], "old");
    }

    /// a PC without a card for them does not get AMD's libraries, and its small update does not ask for them; those that are there stay
    #[test]
    fn amds_libraries_only_where_they_are_used() {
        let b = Box_::new("amd");
        let (mut p, to) = (pack(&b.0, false), b.to());
        p.amd = false;
        go(&p, &to).unwrap();
        let a = all(&to);
        assert!(!a.keys().any(|f| f.starts_with("rocm-")) && kept().filter(|f| !f.0.starts_with("rocm-")).all(|(f, t)| a[*f] == *t), "{:?}", a);
        let needs = json!({"pi": [1, 2, 0], "dirs": [], "files": {"rocm-10.0/bin/hipblas.dll": 0}});
        let mut small = pack_small(&b.0, needs);
        small.amd = false;
        assert_eq!(go(&small, &to), Ok(None));
        // the card came later: the small update says what is missing, the whole setup file brings it
        small.amd = true;
        assert!(go(&small, &to).unwrap_err().contains("whole setup file"));
        p.amd = true;
        go(&p, &to).unwrap();
        assert_eq!(all(&to)["rocm-10.0/bin/hipblas.dll"], "ours");
        p.amd = false;
        go(&p, &to).unwrap();
        assert_eq!(all(&to)["rocm-10.0/bin/hipblas.dll"], "ours");
        for n in ["AMD Radeon RX 7900 XTX", "AMD Radeon RX 7600M XT", "Radeon RX7800 XT", "AMD Radeon PRO W7900", "AMD Radeon W7500", "AMD Radeon 780M Graphics", "AMD Radeon 740M"] {
            assert!(for_amd(n), "{}", n);
        }
        for n in ["AMD Radeon RX 6800 XT", "AMD Radeon RX 9070 XT", "AMD Radeon RX 7500", "AMD Radeon(TM) Graphics", "NVIDIA GeForce RTX 4070", "NVIDIA GeForce GTX 760M", "Intel(R) UHD Graphics 770", "AMD Radeon 890M", ""] {
            assert!(!for_amd(n), "{}", n);
        }
    }

    /// the small update: the program's files are new, all else is untouched; and where a part is missing that it does not bring, nothing is changed at all
    #[test]
    fn the_small_update_renews_only_what_it_brings() {
        let b = Box_::new("u");
        let to = b.to();
        let (whole, needs) = (pack(&b.0, false), json!({"pi": [1, 2, 0], "dirs": ["pi/node_modules", "runtime/node"], "files": {"runtime/node/node.exe": 7, "rocm-10.0/bin/hipblas.dll": 0}}));
        let small = pack_small(&b.0, needs.clone());
        assert!(small.update && !whole.update);
        // no Vabrik there: nothing is made; nor in a folder with other things, nor where a first setup broke off
        assert!(go(&small, &to).unwrap_err().contains("not in that folder") && !to.exists());
        put(&b.0, &[("other/x", "x")]);
        assert!(go(&small, &b.0.join("other")).unwrap_err().contains("not in that folder"));
        mark_new(&b.0.join("half"));
        assert!(go(&small, &b.0.join("half")).unwrap_err().contains("never finished"));

        used(&whole, &to, "1.10.0");
        let was = all(&to);
        assert_eq!(go(&small, &to), Ok(None));
        let a = all(&to);
        for f in ["desk/vabrik.exe", "desk/extensions/a.ts", "llmroot.py", "pi/extensions/loopguard-core.ts", "runtime/vc/c.dll"] {
            assert_eq!(a[f], "new", "{} is the program's: replaced", f);
        }
        let brought = |f: &str| PACKED.iter().any(|p| p.0 == f && a[f] == p.1);
        assert!(was.iter().all(|(f, t)| &a[f] == t || brought(f)) && a.len() == was.len() && !a.contains_key(NEEDS), "{:?}", a);
        assert!(!to.join(NEW).exists() && !to.join(OLD).exists());

        // too old for it: another size, a folder gone, an older Pi. It says so, and all is as it was
        for (what, n) in [("size", json!({"pi": [1, 2, 0], "dirs": [], "files": {"runtime/node/node.exe": 8}})), ("dir", json!({"pi": [1, 2, 0], "dirs": ["voice/models"], "files": {}})), ("pi", json!({"pi": [1, 11, 0], "dirs": [], "files": {}})), ("list", json!({}))] {
            put(&to, &[("desk/vabrik.exe", "old")]);
            let (was, e) = (all(&to), go(&pack_small(&b.0, n), &to).unwrap_err());
            assert!(if what == "list" { e.contains("not complete") } else { e.contains("too old for the small update: 1 part here is missing") && e.contains("whole setup file") }, "{}: {}", what, e);
            assert!(all(&to) == was && !to.join(NEW).exists(), "{}", what);
        }
    }
    /// a folder in which a first setup was cut off
    fn mark_new(d: &Path) {
        std::fs::create_dir_all(d).unwrap();
        mark(d, false, false).unwrap();
    }

    /// the small model and the voice are the person's choice: a setup never brings, changes or takes them away. What was switched on in its window is
    /// written down for Vabrik, and an update forgets none of it
    #[test]
    fn what_was_switched_on_is_kept_until_it_is_there() {
        let b = Box_::new("s");
        let (p, to) = (pack(&b.0, false), b.to());
        go(&p, &to).unwrap();
        assert!(wanted(&to).is_empty() && to.join("llama.cpp-cpu-b5").is_dir());
        want(&to, &["small".into(), "voice".into(), "../x".into()]).unwrap();
        put(&to, &[("app/cards/lfm3-1.7b.json", "mine"), ("models/lfm3-1.7b/m.gguf", "mine"), ("llama.cpp-cpu-b5/llama-server.exe", "here"), ("voice/models/model.onnx", "mine")]);
        go(&p, &to).unwrap();
        assert_eq!(wanted(&to), ["small", "voice"]);
        let a = all(&to);
        let s = |f: &str| a.get(f).map(String::as_str);
        assert_eq!((s("app/cards/lfm3-1.7b.json"), s("models/lfm3-1.7b/m.gguf"), s("voice/models/model.onnx"), s("llama.cpp-cpu-b5/llama-server.exe"), s("desk/vabrik.exe")), (Some("mine"), Some("mine"), Some("mine"), Some("here"), Some("new")));
        // an engine that was taken away comes back: the model needs it
        std::fs::remove_dir_all(to.join("llama.cpp-cpu-b5")).unwrap();
        want(&to, &[]).unwrap();
        go(&p, &to).unwrap();
        assert!(to.join("llama.cpp-cpu-b5/llama-server.exe").is_file() && wanted(&to).is_empty());
    }

    #[test]
    fn a_bad_file_or_a_wrong_folder_changes_nothing() {
        let b = Box_::new("b");
        let (p, to) = (pack(&b.0, false), b.to());
        used(&p, &to, "1.1.0");
        let was = all(&to);
        let bad = pack(&b.0, true);
        assert!(go(&bad, &to).unwrap_err().contains("damaged"));
        assert_eq!(all(&to), was);
        assert!(go(&bad, &b.0.join("c")).unwrap_err().contains("damaged") && !b.0.join("c").exists(), "nothing is made for a damaged file");
        // stopped by the owner
        let p = pack(&b.0, false);
        let stop = Mutex::new(Progress { stop: true, ..Default::default() });
        assert!(install_with(&p, &to, to.parent(), &[], &stop).unwrap_err().contains("Nothing was changed") && all(&to) == was);
        // someone else's folder, a cut-off file, too little room, no folder at all
        put(&b.0, &[("other/x", "x")]);
        assert!(go(&p, &b.0.join("other")).unwrap_err().contains("other files"));
        let whole = std::fs::read(b.0.join("setup.exe")).unwrap();
        std::fs::write(b.0.join("cut.exe"), &whole[..whole.len() - 9]).unwrap();
        assert!(payload(&b.0.join("cut.exe")).is_err());
        let room = check(&to, 1 << 60).unwrap_err();
        assert!(room.contains("beside the old ones") && room.contains(" GB free"), "{}", room);
        // what a setup left that was closed while it unpacked does not stand in its own way; and nothing older is spoken of where none is
        let half = b.0.join("half");
        put(&half, &[("~od-new/a/b", "12345678"), ("~od-new/c", "12"), (INSTALLED, r#"{"done": false}"#)]);
        assert_eq!((size(&half.join(NEW)), size(&half.join("none"))), (10, 0));
        assert!(check(&half, 1 << 60).unwrap_err().starts_with("This needs"));
        // a newer version is not replaced by an older one without a word
        assert_eq!(older_than(&to), None);
        put(&half, &[(INSTALLED, r#"{"done": true, "version": "999.0.0"}"#)]);
        assert_eq!(older_than(&half).as_deref(), Some("999.0.0"));
        std::fs::remove_dir_all(&half).unwrap();
        assert!(check(Path::new("D:\\"), 0).is_err() && check(Path::new("x"), 0).is_err());
        // a folder that was picked: a Vabrik stays where it is, an empty one is taken, anything else gets a new folder inside it
        std::fs::create_dir_all(b.0.join("empty")).unwrap();
        let other = b.0.join("other");
        assert!(placed(&to, false) == to && placed(&b.0.join("empty"), false) == b.0.join("empty") && placed(&other, false) == other.join("Vabrik"));
        assert!(check(&placed(&other, false), 0) == Ok(false) && placed(Path::new("D:\\"), false).parent() == Some(Path::new("D:\\")));
        // the small update goes only where one is: it says so for the picked folder itself
        assert!(placed(&other, true) == other && placed(&to, true) == to);
        put(&b.0, &[("up/Vabrik/x", "x")]);
        std::fs::copy(to.join(INSTALLED), b.0.join("up/Vabrik").join(INSTALLED)).unwrap();
        assert!([true, false].iter().all(|u| placed(&b.0.join("up"), *u) == b.0.join("up").join("Vabrik")));
        // two setups in one folder
        let _one = std::fs::OpenOptions::new().write(true).create(true).truncate(true).share_mode(0).open(to.join("~od-lock")).unwrap();
        assert!(go(&p, &to).unwrap_err().contains("Another setup"));
    }

    #[test]
    fn a_failure_midway_goes_back() {
        let b = Box_::new("c");
        let (p, to) = (pack(&b.0, false), b.to());
        used(&p, &to, "1.1.0");
        let was = all(&to);
        // held open by another program: found only when most of the new files are in place already
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(to.join("runtime/vc/c.dll")).unwrap();
        let e = go(&p, &to).unwrap_err();
        assert!(e.contains("c.dll is in use") && e.contains("as it was before"), "{}", e);
        assert_eq!(all(&to), was);
        assert!(!to.join(NEW).exists() && !to.join(OLD).exists());
        drop(held);
        go(&p, &to).unwrap();
        assert_eq!(all(&to)["runtime/vc/c.dll"], "new");
        // a package that passes its checksum but does not unpack: a first install leaves nothing behind, a used one stays as it was
        let p = seal(&b.0, b"not an archive at all", false);
        let was = all(&to);
        assert!(go(&p, &to).unwrap_err().contains("Unpacking failed") && all(&to) == was);
        assert!(go(&p, &b.0.join("q")).is_err() && !b.0.join("q").exists());
    }

    /// a program that Vabrik's own update starts: `ends` at once, or stays for some seconds and, when its window is there, says so
    fn starts(to: &Path, ends: bool, says: bool, n: &std::cell::Cell<u32>) -> Result<std::process::Child, String> {
        n.set(n.get() + 1);
        let r = to.join("app").join("state").join("renew");
        assert!(ends || r.join("go.json").is_file());
        if says {
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(400));
                std::fs::write(r.join("up.json"), "{\"version\":\"x\"}").unwrap();
            });
        }
        let mut c = std::process::Command::new(r"C:\Windows\System32\ping.exe");
        crate::util::hidden(&mut c).args(["-n", if ends { "1" } else { "4" }, "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().map_err(|e| e.to_string())
    }
    fn small_and_used(name: &str) -> (Box_, PathBuf, Payload) {
        let b = Box_::new(name);
        let to = b.to();
        let whole = pack(&b.0, false);
        let small = pack_small(&b.0, json!({"pi": [1, 2, 0], "dirs": ["pi/node_modules", "runtime/node"], "files": {}}));
        used(&whole, &to, "1.10.0");
        std::fs::create_dir_all(to.join("app/state/renew")).unwrap();
        // (whoever was open left this file)
        drop(crate::store::lock_state(&to.join("app/state"), 0).unwrap());
        (b, to, small)
    }
    #[test]
    fn an_update_by_itself_stays_when_the_new_program_starts() {
        let (_b, to, small) = small_and_used("w1");
        let n = std::cell::Cell::new(0);
        assert_eq!(by_itself(&small, &to, 1, &|d| starts(d, false, true, &n), &Mutex::new(Progress::default())), Ok(()));
        let a = all(&to);
        assert!(a["desk/vabrik.exe"] == "new" && a["desk/extensions/own.ts"] == "mine" && n.get() == 1 && !to.join(OLD).exists() && !to.join(NEW).exists());
        assert!(!to.join("app/state/renew/failed.json").exists() && !to.join("app/state/renew/up.json").exists());
    }
    #[test]
    fn an_update_by_itself_goes_back_when_the_new_program_does_not_start() {
        let (_b, to, small) = small_and_used("w2");
        std::fs::write(to.join(INSTALLED), r#"{"program":"Vabrik","version":"0.0.7","done":true,"updating":false}"#).unwrap();
        let (was, n) = (all(&to), std::cell::Cell::new(0));
        assert_eq!(by_itself(&small, &to, 1, &|d| starts(d, true, false, &n), &Mutex::new(Progress::default())), Ok(()));
        let mut a = all(&to);
        let f: Value = serde_json::from_str(&a.remove("app/state/renew/failed.json").unwrap()).unwrap();
        assert_eq!(a, was, "everything is as it was");
        assert!(crate::util::str_of(&f, "why").contains("before its window opened") && f["own"] == json!(true) && n.get() == 2, "{f} {}", n.get());
        assert_eq!(crate::util::read_json(&to.join(INSTALLED)).unwrap()["version"], json!("0.0.7"));
        assert!(!to.join(OLD).exists() && !to.join(NEW).exists());
        // the same when it cannot even be started; then the one before is
        let again = std::cell::Cell::new(0);
        let start = |d: &Path| if again.get() == 0 { again.set(1); Err("Vabrik did not start: x".to_string()) } else { starts(d, true, false, &again) };
        assert_eq!(by_itself(&small, &to, 1, &start, &Mutex::new(Progress::default())), Ok(()));
        let mut a = all(&to);
        a.remove("app/state/renew/failed.json").unwrap();
        assert!(a == was && again.get() == 2);
        // an update that had been cut off before does not stay "cut off" for ever: the next start would put the bad one in again
        std::fs::write(to.join(INSTALLED), r#"{"program":"Vabrik","version":"0.0.7","done":true,"updating":true}"#).unwrap();
        assert_eq!(by_itself(&small, &to, 1, &|d| starts(d, true, false, &n), &Mutex::new(Progress::default())), Ok(()));
        assert_eq!(crate::util::read_json(&to.join(INSTALLED)).unwrap()["updating"], json!(false));
    }
    #[test]
    fn the_program_is_never_missing_during_an_exchange() {
        let (_b, to, small) = small_and_used("w4");
        let (exe, over) = (to.join(DESK_EXE), std::sync::atomic::AtomicBool::new(false));
        let (seen, gone) = std::thread::scope(|s| {
            let look = s.spawn(|| {
                let (mut seen, mut gone) = (0u32, 0u32);
                while !over.load(std::sync::atomic::Ordering::Relaxed) {
                    seen += 1;
                    gone += (std::fs::symlink_metadata(&exe).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)) as u32;
                }
                (seen, gone)
            });
            let n = std::cell::Cell::new(0);
            // there and back again
            by_itself(&small, &to, 1, &|d| starts(d, true, false, &n), &Mutex::new(Progress::default())).unwrap();
            over.store(true, std::sync::atomic::Ordering::Relaxed);
            look.join().unwrap()
        });
        assert!(seen > 50 && gone == 0, "{seen} looks, {gone} times missing");
    }
    #[test]
    fn an_update_by_itself_touches_nothing_while_vabrik_is_open_or_when_it_does_not_fit() {
        let (b, to, small) = small_and_used("w3");
        let (was, n) = (all(&to), std::cell::Cell::new(0));
        let open = std::fs::OpenOptions::new().read(true).share_mode(1).open(to.join("desk/vabrik.exe")).unwrap();
        assert_eq!(by_itself(&small, &to, 1, &|d| starts(d, true, false, &n), &Mutex::new(Progress::default())), Ok(()));
        let mut a = all(&to);
        let f = a.remove("app/state/renew/failed.json").unwrap_or_default();
        assert!(a == was && n.get() == 1, "open: left alone, no fault of the new version, and Vabrik is shown again");
        assert!(f.contains("still open") && f.contains(r#""own": false"#), "and it is said: {f}");
        std::fs::remove_file(to.join("app/state/renew/failed.json")).unwrap();
        drop(open);
        // one that needs more than is there says so, and the old program opens again
        let big = pack_small(&b.0, json!({"pi": [99, 0, 0], "dirs": ["pi/node_modules"], "files": {}}));
        assert_eq!(by_itself(&big, &to, 1, &|d| starts(d, true, false, &n), &Mutex::new(Progress::default())), Ok(()));
        let mut a = all(&to);
        let f = a.remove("app/state/renew/failed.json").unwrap();
        assert!(f.contains("too old for the small update") && f.contains(r#""own": true"#) && a == was && n.get() == 2, "{f} {}", n.get());
        // while an update or a window has the records, another one leaves everything alone and starts nothing
        let held = crate::store::lock_state(&to.join("app/state"), 0).unwrap();
        assert_eq!(by_itself(&small, &to, 1, &|d| starts(d, true, false, &n), &Mutex::new(Progress::default())), Ok(()));
        assert!(n.get() == 2 && !to.join(OLD).exists());
        drop(held);
        // the whole setup file is no update
        assert!(by_itself(&pack(&b.0, false), &to, 1, &|d| starts(d, true, false, &n), &Mutex::new(Progress::default())).is_err() && n.get() == 2);
    }
    #[test]
    fn a_cut_off_update_is_put_back_first() {
        let b = Box_::new("d");
        let (p, to) = (pack(&b.0, false), b.to());
        used(&p, &to, "1.1.0");
        let was = all(&to);
        // the PC went off in the middle: some new files in place, the old ones aside, the mark says so
        mark(&to, true, true).unwrap();
        put(&to, &[("~od-new/desk/vabrik.exe", "new")]);
        let mut log = vec![];
        for f in ["llmroot.py", "desk/extensions/a.ts", "pi/node_modules"] {
            put(&to, &[("~od-new/llmroot.py", "new"), ("~od-new/desk/extensions/a.ts", "new"), ("~od-new/pi/node_modules/a.js", "new")]);
            place(&to, Path::new(f), &mut log).unwrap();
        }
        assert!(!to.join("pi/node_modules/old.js").exists() && all(&to)["llmroot.py"] == "new");
        for n in names(&to.join(OLD)).unwrap() {
            restore(&to, &n).unwrap();
        }
        mark(&to, true, false).unwrap();
        let mut now = all(&to);
        now.retain(|f, _| !f.starts_with("~od-"));
        assert_eq!(now, was);
        // the setup does that by itself, and its Pi counts: the install was complete once
        put(&to, &[(PI, &pi("9.0.0"))]);
        mark(&to, true, true).unwrap();
        put(&to, &[("~od-old/llmroot.py", "old")]);
        go(&p, &to).unwrap();
        let a = all(&to);
        assert!(a["llmroot.py"] == "new" && a[PI] == pi("9.0.0") && a[INSTALLED] == "done true updating false" && !to.join(OLD).exists(), "{:?}", a);
        // old files that only were not deleted yet are not put back
        put(&to, &[("~od-old/llmroot.py", "ancient")]);
        assert!(go(&pack(&b.0, false), &to).is_ok() && all(&to)["llmroot.py"] == "new");
    }

    /// a folder from the time when it was called Open Desk: the program by its old name goes, everything else stays; and when the exchange fails it is back
    #[test]
    fn the_program_by_its_old_name_goes_with_the_update() {
        let b = Box_::new("n");
        let (p, to) = (pack(&b.0, false), b.to());
        used(&p, &to, "1.10.0");
        for small in [false, true] {
            std::fs::rename(to.join(DESK_EXE), to.join(OLD_EXE)).unwrap();
            let p = if small { pack_small(&b.0, json!({"pi": [1, 2, 0], "dirs": [], "files": {}})) } else { pack(&b.0, false) };
            // open under the old name: nothing is touched
            let held = { use std::os::windows::fs::OpenOptionsExt; std::fs::OpenOptions::new().read(true).share_mode(1).open(to.join(OLD_EXE)).unwrap() };
            assert!(go(&p, &to).unwrap_err().contains("Open Desk is open in that folder") && !to.join(DESK_EXE).exists());
            drop(held);
            let was = all(&to);
            assert_eq!(go(&p, &to), Ok(None));
            let a = all(&to);
            assert_eq!(a[DESK_EXE], "new");
            assert!(!to.join(OLD_EXE).exists() && !to.join(OLD).exists() && was.keys().all(|f| f == OLD_EXE || a.contains_key(f)), "small {}: {:?}", small, a);
        }
    }

    /// the entries that somebody starts it with, in places of the test's own
    #[test]
    fn entries_with_the_old_name_lead_to_the_present_program() {
        let b = Box_::new("l");
        let (to, menu, bar) = (b.0.join("it's here"), b.0.join("menu"), b.0.join("TaskBar"));
        for (d, f) in [(&menu, "Open Desk.lnk"), (&menu, "mine.lnk"), (&bar, "Open Desk.lnk"), (&menu, "Open Desk other.lnk")] {
            put(d, &[(f, "")]);
            std::fs::remove_file(d.join(f)).unwrap();
            let at = if f.contains("other") { b.0.join("another").join(OLD_EXE) } else { to.join(OLD_EXE) };
            let s = |p: &Path| p.to_string_lossy().replace('/', "\\").replace('\'', "''");
            let make = format!("$l=(New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $l.TargetPath='{}'; $l.IconLocation='{},0'; $l.Save()", s(&d.join(f)), s(&at), s(&at));
            assert!(crate::util::hidden(std::process::Command::new("powershell.exe").args(["-NoProfile", "-Command", &make])).status().unwrap().success());
        }
        let s = |p: &Path| p.to_string_lossy().replace('\'', "''");
        let places = format!("'{}','{}','{}'", s(&menu), s(&b.0.join("not there")), s(&bar));
        for _ in 0..2 {
            follow(&to, &places).unwrap();
            assert_eq!(names(&menu).unwrap(), [PathBuf::from("Open Desk other.lnk"), PathBuf::from("Vabrik.lnk"), PathBuf::from("mine.lnk")]);
            assert_eq!(names(&bar).unwrap(), [PathBuf::from("Open Desk.lnk")]);
        }
        let has = |f: PathBuf, w: &str| String::from_utf16_lossy(&std::fs::read(f).unwrap().chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).contains(w) || String::from_utf8_lossy(&std::fs::read(menu.join("mine.lnk")).unwrap()).contains(w);
        assert!(has(menu.join("Vabrik.lnk"), "vabrik.exe"));
    }

    #[test]
    fn an_open_program_is_seen_before_anything_is_touched() {
        let b = Box_::new("e");
        let (p, to) = (pack(&b.0, false), b.to());
        used(&p, &to, "1.1.0");
        let exe = to.join("desk/vabrik.exe");
        std::fs::copy(r"C:\Windows\System32\PING.EXE", &exe).unwrap();
        let was = all(&to);
        let mut ch = std::process::Command::new(&exe).args(["-n", "60", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let r = go(&p, &to);
        let same = all(&to) == was;
        let _ = (ch.kill(), ch.wait());
        assert!(r.as_ref().is_err_and(|e| e.contains("is open in that folder")) && same, "{:?}", r);
        assert_eq!(go(&p, &to), Ok(None));
    }

    #[test]
    fn no_start_menu_entry_is_only_a_remark() {
        let b = Box_::new("f");
        let (p, to) = (pack(&b.0, false), b.to());
        // (never the real one here: it would change this PC's Start menu)
        let no = |_: &Path| Err("no entry".to_string());
        assert_eq!(install_with(&p, &to, to.parent(), &[&no], &Mutex::new(Progress::default())), Ok(Some("no entry".into())));
        assert_eq!(all(&to)[INSTALLED], "done true updating false");
    }

    #[test]
    fn it_proposes_the_own_folder_first() {
        let d = |v: &[(&str, u64)]| v.iter().map(|x| (format!("{}:\\", x.0), x.1 * 1_000_000_000)).collect::<Vec<_>>();
        let (home, none) = (Path::new(r"c:\Users\Name"), |_: &Path| false);
        // (the roomiest first, as drives() gives them)
        assert_eq!(suggest_from(Some(home), &[], &d(&[("D", 900), ("C", 200)]), &none), r"c:\Users\Name\Vabrik");
        assert_eq!(suggest_from(Some(home), &[], &d(&[("C", 40), ("D", 30)]), &none), r"c:\Users\Name\Vabrik");
        // no room for models there: the other drive
        assert_eq!(suggest_from(Some(home), &[], &d(&[("D", 900), ("C", 40)]), &none), r"D:\Vabrik");
        // where it is already, however full that drive is by now
        assert_eq!(suggest_from(Some(home), &[], &d(&[("D", 900), ("C", 40)]), &|p| p.starts_with(r"c:\Users")), r"c:\Users\Name\Vabrik");
        assert_eq!(suggest_from(Some(home), &[], &d(&[("C", 900), ("D", 40)]), &|p| p.starts_with(r"D:\")), r"D:\Vabrik");
        // somewhere else, where Windows' list says it is; but not where it only was once
        let at = [PathBuf::from(r"E:\gone"), PathBuf::from(r"E:\Tools\Desk")];
        assert_eq!(suggest_from(Some(home), &at, &d(&[("D", 900), ("C", 200)]), &|p| p.ends_with("Desk") || p.starts_with(r"D:\")), r"E:\Tools\Desk");
        // a folder from the time when it was called Open Desk
        assert_eq!(suggest_from(Some(home), &[], &d(&[("D", 900), ("C", 200)]), &|p| p == Path::new(r"D:\OpenDesk")), r"D:\OpenDesk");
        // a path too long for what is in the package; and nothing known at all
        let long = PathBuf::from(format!(r"C:\Users\{}", "n".repeat(50)));
        assert_eq!(suggest_from(Some(&long), &[], &d(&[("C", 900)]), &none), r"C:\Vabrik");
        assert_eq!(suggest_from(None, &[], &[], &none), r"C:\Vabrik");
    }

    #[test]
    fn a_new_folder_outside_the_own_one_gets_its_rights_first() {
        let b = Box_::new("g");
        let (p, to) = (pack(&b.0, false), b.to());
        // a folder that is a link keeps its rights, and the answer says what that means
        std::fs::create_dir_all(b.0.join("real")).unwrap();
        let o = crate::util::hidden(&mut std::process::Command::new("cmd")).args(["/c", "mklink", "/J"]).arg(&to).arg(b.0.join("real")).output().unwrap();
        assert!(o.status.success());
        let r = install_with(&p, &to, Some(&b.0.join("home")), &[], &Mutex::new(Progress::default()));
        assert!(r.as_ref().is_ok_and(|n| n.as_ref().is_some_and(|n| n.contains("Everybody who uses this PC"))) && b.0.join(crate::os::rel(r"real\llmroot.py")).is_file(), "{:?}", r);
        std::fs::remove_dir(&to).unwrap();
        assert_eq!(install_with(&p, &to, Some(&b.0.join("home")), &[], &Mutex::new(Progress::default())), Ok(None));
        let o = std::process::Command::new(r"C:\Windows\System32\icacls.exe").arg(&to).output().unwrap();
        assert!(!String::from_utf8_lossy(&o.stdout).contains("(I)"), "{}", String::from_utf8_lossy(&o.stdout));
    }
}
