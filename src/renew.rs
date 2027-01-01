// Vabrik renews itself from its releases on GitHub.
//
//   - Once a day, and when asked, one small file is read from the release page: release.json (Linux: release-linux.json), the list of what the newest release holds. It is
//     signed. The key that signs stays with the maker of Vabrik; it is not on GitHub and in no setup file. The program knows its public half (KEYS).
//     Somebody who got into the GitHub account could put files there, but none that this program takes.
//   - The small update file of a newer version is fetched and compared with the signed list (size and SHA-256). It goes in at the next start of
//     Vabrik, or with the owner's button. The update file itself exchanges the program (install.rs, by_itself), starts the new one and stays until
//     its window is there. A new one that ends before that is taken back, and that version is not tried again by itself.
//   - Nothing about this PC or its owner is sent: plain requests for public files, without an account.
//   - Only a Vabrik that the setup file put there renews itself. A copy that somebody built has no installed.json, and is left alone.
// The switch is "Vabrik itself" on the page Models and updates (updates.rs, autoOwn); "check" switches off everything that happens by itself.
use crate::core::Shared;
use crate::install;
use crate::service::{self, Place};
use crate::store::{read_state, save_state};
use crate::util::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// (OD_VERSION: only for a try with a program that takes itself for an older one)
pub const VERSION: &str = match option_env!("OD_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
const FROM: &str = "https://github.com/avim2/Vabrik/releases";
/// who may sign a release: the everyday key, and a spare that is kept elsewhere, so that a lost key does not end the updates (installer\release.py)
const KEYS: [&str; 2] = [include_str!("../installer/release-key-1.txt"), include_str!("../installer/release-key-2.txt")];
pub const FILE: &str = if cfg!(unix) { "Vabrik-update-linux" } else { "Vabrik-update.exe" };
pub const LIST: &str = if cfg!(unix) { "release-linux.json" } else { "release.json" };
const LIST_MAX: usize = 64 << 10;
const FILE_MAX: u64 = 800_000_000;
const DAY: u64 = 24 * 3600_000;
const HOUR: u64 = 3600_000;

#[derive(Default)]
pub struct RenewBox {
    m: Mutex<Now>,
    rec: Mutex<()>,
}
#[derive(Default)]
struct Now {
    busy: bool,
    pct: Option<u64>,
    /// when it may look again by itself
    next: u64,
    /// a test's own place and key; never set outside of one
    test: Option<(String, String)>,
}

// ---------------------------------------------------------------- versions and the signed list
/// "1.2.3", and nothing else
pub fn number(v: &str) -> Option<[u32; 3]> {
    let n: Vec<u32> = v.split('.').map(|x| (!x.is_empty() && x.len() < 7 && x.bytes().all(|b| b.is_ascii_digit())).then(|| x.parse().ok()).flatten()).collect::<Option<_>>()?;
    n.try_into().ok()
}
pub(crate) fn newer(a: &str, b: &str) -> bool {
    matches!((number(a), number(b)), (Some(a), Some(b)) if a > b)
}
pub(crate) fn unhex(t: &str) -> Option<Vec<u8>> {
    let t = t.trim();
    (t.is_ascii() && t.len() % 2 == 0).then(|| (0..t.len()).step_by(2).map(|i| u8::from_str_radix(&t[i..i + 2], 16).ok()).collect()).flatten()
}
pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{:02x}", b)).collect()
}

use crate::os::signed;
pub use crate::os::TestKey;

#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub version: String,
    pub date: String,
    /// what is new, in a few short lines
    pub says: Vec<String>,
    pub bytes: u64,
    pub sha: String,
}
/// nothing of the list is looked at before its signature was
fn read_list(b: &[u8], keys: &[String]) -> Result<List, String> {
    let no = || "What is on the release page is not signed by Vabrik's maker. Nothing of it was used.".to_string();
    let v: Value = serde_json::from_slice(b).map_err(|_| no())?;
    let (t, sig) = (v["list"].as_str().ok_or_else(no)?, v["signature"].as_str().and_then(unhex).ok_or_else(no)?);
    if !keys.iter().any(|k| signed(t.as_bytes(), &sig, k)) {
        return Err(no());
    }
    let odd = || "The list of the newest release cannot be read by this version.".to_string();
    let l: Value = serde_json::from_str(t).map_err(|_| odd())?;
    let f = &l["update"];
    let r = List {
        version: str_of(&l, "version").into(),
        date: str_of(&l, "date").chars().take(10).collect(),
        says: l["says"].as_array().into_iter().flatten().filter_map(Value::as_str).take(6).map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect()).collect(),
        bytes: f["bytes"].as_u64().unwrap_or(0),
        sha: str_of(f, "sha256").to_lowercase(),
    };
    let fine = str_of(&l, "program") == "Vabrik" && number(&r.version).is_some() && (1..=FILE_MAX).contains(&r.bytes) && r.sha.len() == 64 && r.sha.bytes().all(|b| b.is_ascii_hexdigit());
    if fine { Ok(r) } else { Err(odd()) }
}

// ---------------------------------------------------------------- the network
/// GitHub's own places, over https; in a test the stand-in on this PC
fn site(at: &str, test: Option<&str>) -> Result<Place, String> {
    let no = || "The release page sent us to another site, so nothing was fetched.".to_string();
    let u = url::Url::parse(at).map_err(|_| no())?;
    let host = u.host_str().unwrap_or("").to_lowercase();
    let theirs = u.scheme() == "https" && u.port().is_none() && u.username().is_empty() && (host == "github.com" || host.ends_with(".githubusercontent.com"));
    if theirs && test.is_none() || test.is_some_and(|t| at.starts_with(t) && host == "127.0.0.1" && u.scheme() == "http") {
        return Ok(Place::exact(&u));
    }
    Err(no())
}
/// a public file, piece by piece. Ok(false): there is none
fn get(at: &str, test: Option<&str>, on: &mut dyn FnMut(&[u8]) -> bool) -> Result<bool, String> {
    let mut at = at.to_string();
    for _ in 0..5 {
        let (p, mut status, mut to) = (site(&at, test)?, 0, None);
        service::send(&p, "GET", "", "Accept: */*\r\n", &[], Duration::from_secs(60), &mut |h, b| {
            status = h.status;
            to = h.to.clone();
            status == 200 && (b.is_empty() || on(b))
        })?;
        match (status, to) {
            (200, _) => return Ok(true),
            (301 | 302 | 303 | 307 | 308, Some(t)) => at = url::Url::parse(&at).and_then(|u| u.join(&t)).map_err(|_| "The release page sent us nowhere.".to_string())?.into(),
            (404, _) => return Ok(false),
            (403 | 429, _) => return Err("GitHub asked us to wait. It is tried again later.".into()),
            (n, _) => return Err(format!("GitHub answered {}. It is tried again later.", n)),
        }
    }
    Err("The release page sent us in circles.".into())
}
use crate::os::metered;

// ---------------------------------------------------------------- on this PC
fn home(state: &Path) -> PathBuf {
    state.join("renew")
}
fn installed(root: &Path) -> Value {
    read_state(&root.join(install::INSTALLED), Value::is_object).unwrap_or(Value::Null)
}
fn record(state: &Path) -> Value {
    read_state(&home(state).join("state.json"), Value::is_object).unwrap_or(json!({}))
}
fn official() -> Vec<String> {
    KEYS.iter().map(|k| k.trim().to_string()).collect()
}
fn sum(f: &mut std::fs::File) -> Option<(u64, String)> {
    let (mut h, mut n, mut b) = (Sha256::new(), 0u64, vec![0u8; 1 << 20]);
    loop {
        match f.read(&mut b).ok()? {
            0 => return Some((n, hex(&h.finalize()))),
            k => {
                h.update(&b[..k]);
                n += k as u64;
            }
        }
    }
}
/// the fetched file, if it is the one of the signed list that lies beside it. It stays open, so that nobody changes it before it runs
fn fetched(state: &Path, keys: &[String]) -> Option<(List, std::fs::File)> {
    let l = read_list(&std::fs::read(home(state).join(LIST)).ok()?, keys).ok()?;
    let mut f = crate::os::open_firm(&home(state).join(FILE)).ok()?;
    (sum(&mut f)? == (l.bytes, l.sha.clone())).then_some((l, f))
}
fn put(state: &Path, f: impl FnOnce(&mut Value)) -> Result<(), String> {
    let mut v = record(state);
    f(&mut v);
    let _ = std::fs::create_dir_all(home(state));
    save_state(&home(state).join("state.json"), &v).map_err(|e| e.to_string())
}
fn drop_key(v: &mut Value, keys: &[&str]) {
    if let Some(m) = v.as_object_mut() {
        keys.iter().for_each(|k| {
            m.remove(*k);
        });
    }
}
/// the update file takes over: it waits so many seconds until this program is closed. `mend`: it finishes what was cut off, and then has to be the very
/// version that was going in; otherwise only a newer one than this program goes in. `boxed`: a PC without a screen (boxpc.rs). There the update takes this
/// program's place, so that the service goes on, and shows no window
fn hand_over(root: &Path, state: &Path, keys: &[String], mend: bool, wait: u64, boxed: bool) -> Result<(), String> {
    let forget = || put(state, |v| drop_key(v, &["ready", "tried"]));
    let Some((l, _open)) = fetched(state, keys) else {
        let _ = forget();
        return Err("The fetched update is not whole any more. It can be fetched again.".into());
    };
    if if mend { installed(root)["version"] != json!(l.version) } else { !newer(&l.version, VERSION) } {
        let _ = forget();
        return Err(format!("Vabrik {} is not newer than what is here.", l.version));
    }
    put(state, |v| {
        v["tried"] = json!(l.version);
        drop_key(v, &["asked"]);
    })?;
    crate::os::may_run(&home(state).join(FILE)).map_err(|e| format!("The update did not start: {}", e))?;
    let mut c = std::process::Command::new(home(state).join(FILE));
    c.current_dir(root).args(["--renew", "--wait", &wait.to_string(), "--dir"]).arg(root);
    let bad = |e: std::io::Error| format!("The update did not start: {}", e);
    if boxed {
        return Err(bad(crate::os::becomes(c.arg("--box"))));
    }
    c.spawn().map(|_| ()).map_err(bad)
}
/// a setup that broke off while it exchanged the files, in words
fn cut_off(version: &str) -> String {
    format!("A setup of Vabrik {} was cut off before it was done. Vabrik {} runs now, but some of its files may be of the other version. Start the setup file again: it puts that right. Chats, models and settings stay.", version, VERSION)
}
/// the update file runs right now
fn at_it(state: &Path) -> bool {
    crate::os::held(&home(state).join(FILE))
}
/// may the version that lies ready go in at this start? Some(true): it finishes what was cut off. `here`: the mark in the folder, `r`: what was looked up and
/// fetched, `failed`: the last try left word
fn goes_in(here: &Value, r: &Value, auto: bool, failed: bool) -> Option<bool> {
    let v = str_of(&r["new"], "version");
    if v.is_empty() || str_of(&r["bad"], "version") == v {
        return None;
    }
    // (once: when that failed, the program opens and says why. A whole setup of another version that was cut off is not this file's to finish: this
    // one then goes in the usual way, and puts the old files back first)
    if here["updating"] == json!(true) && here["version"] == json!(v) && !failed {
        return Some(true);
    }
    ((auto || r["asked"] == json!(v)) && here["done"] == json!(true) && r["ready"] == json!(true) && newer(v, VERSION) && r["tried"] != json!(v)).then_some(false)
}
/// before the window opens: a version that is ready goes in now. true: this program ends, and the update starts it again
pub fn at_start(cfg: &Config, boxed: bool) -> bool {
    let (root, state) = (&cfg.llm_root, &cfg.state_dir);
    if cfg.test_mode || !home(state).join(FILE).is_file() {
        return false;
    }
    let (here, r) = (installed(root), record(state));
    // (an update that was cut off, by a power cut say, left a mix of two versions: the same file finishes it, whatever the switch says)
    let set = read_state(&state.join("updates").join("settings.json"), Value::is_object).unwrap_or(json!({}));
    let auto = set["check"] != json!(false) && set["autoOwn"] != json!(false);
    let Some(mend) = goes_in(&here, &r, auto, home(state).join("failed.json").is_file()) else { return false };
    // a second start while Vabrik is open only shows that window; and while the update is at work, that opens Vabrik when it is done
    if crate::store::lock_state(state, 0).is_none() {
        return at_it(state);
    }
    hand_over(root, state, &official(), mend, 10, boxed).is_ok()
}
/// the window is there. The update that started it waits for this word (install.rs)
pub fn is_up(cfg: &Config) {
    let h = home(&cfg.state_dir);
    // (these are words between two programs, not records: no backup copies of them)
    if let Some(go) = read_json(&h.join("go.json")).filter(Value::is_object) {
        let _ = crate::store::write_json(&h.join("up.json"), &json!({"version": VERSION, "at": now_ms()}));
        let _ = std::fs::remove_file(h.join("go.json"));
        let _ = put(&cfg.state_dir, |v| {
            drop_key(v, &["ready", "tried", "error", "asked"]);
            if go["version"] == json!(VERSION) {
                drop_key(v, &["new", "bad"]);
                v["done"] = json!({"version": VERSION, "from": go["from"], "at": now_ms()});
            } else {
                // (a release that was put together wrongly: without this it would go in again every day)
                v["bad"] = json!({"version": go["version"], "why": format!("The update file holds version {}.", VERSION), "at": now_ms()});
            }
        });
    }
}

impl Shared {
    fn renew_where(&self) -> (String, Option<String>, Vec<String>) {
        match self.renew.m.lock().unwrap().test.clone().filter(|_| self.cfg.test_mode) {
            Some((at, key)) => (at.clone(), Some(at), vec![key]),
            None => (FROM.into(), None, official()),
        }
    }
    /// a test's stand-in for the release page, and the key it signs with
    pub fn renew_for_a_test(&self, at: &str, key: &str) {
        if self.cfg.test_mode {
            self.renew.m.lock().unwrap().test = Some((at.into(), key.into()));
        }
    }
    fn renew_put(&self, f: impl FnOnce(&mut Value)) {
        let _one = self.renew.rec.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = put(&self.cfg.state_dir, f) {
            eprintln!("renew: {}", e);
        }
    }
    pub fn renew_view(&self) -> Value {
        let mut v = record(&self.cfg.state_dir);
        let n = self.renew.m.lock().unwrap();
        v["version"] = json!(VERSION);
        v["installed"] = json!(installed(&self.cfg.llm_root)["done"] == json!(true));
        v["busy"] = json!(n.busy);
        v["pct"] = json!(n.pct);
        // (what the owner changed in Vabrik itself, and what an update put back. own.rs)
        if let Some((title, text, gone)) = crate::own::told(&self.cfg) {
            v["changed"] = json!({"title": title, "text": text, "gone": gone});
        }
        v
    }
    /// looks at the release page. `get`: a newer version is fetched too, also one that was taken back
    pub fn renew_look(self: &Arc<Self>, get: bool) -> Result<Value, String> {
        {
            let mut n = self.renew.m.lock().unwrap();
            if n.busy {
                return Err("It is at that already.".into());
            }
            (n.busy, n.pct) = (true, None);
        }
        self.emit(json!({"t": "renew"}));
        let r = self.renew_look_in(get);
        self.renew_put(|v| match &r {
            Ok(()) => {
                v["looked"] = json!(now_ms());
                drop_key(v, &["error"]);
            }
            Err(e) => v["error"] = json!(e),
        });
        {
            let mut n = self.renew.m.lock().unwrap();
            (n.busy, n.pct, n.next) = (false, None, now_ms() + if r.is_ok() { DAY } else { HOUR });
        }
        self.emit(json!({"t": "renew"}));
        r.map(|_| self.renew_view())
    }
    fn renew_look_in(self: &Arc<Self>, get_it: bool) -> Result<(), String> {
        let (from, test, keys) = self.renew_where();
        let mut raw = vec![];
        let there = get(&format!("{}/latest/download/{}", from, LIST), test.as_deref(), &mut |b| {
            raw.extend_from_slice(b);
            raw.len() <= LIST_MAX
        })?;
        // (a release without the list for this system says nothing about what was fetched before)
        if !there {
            return Ok(());
        }
        let l = Some(read_list(&raw, &keys)?);
        let h = home(&self.cfg.state_dir);
        let Some(l) = l.filter(|l| newer(&l.version, VERSION)) else {
            // (nothing newer, so nothing is kept. An older one is never offered)
            for f in [FILE, LIST] {
                let _ = std::fs::remove_file(h.join(f));
            }
            self.renew_put(|v| drop_key(v, &["new", "ready", "tried"]));
            return Ok(());
        };
        let was = record(&self.cfg.state_dir);
        let back = str_of(&was["bad"], "version") == l.version;
        self.renew_put(|v| {
            if str_of(&v["new"], "version") != l.version {
                drop_key(v, &["ready", "tried"]);
            }
            v["new"] = json!({"version": l.version, "date": l.date, "says": l.says, "bytes": l.bytes});
        });
        if installed(&self.cfg.llm_root)["done"] != json!(true) {
            return Ok(());
        }
        let auto = self.updates_settings()["autoOwn"] != json!(false);
        if !get_it && (!auto || back) {
            return Ok(());
        }
        std::fs::create_dir_all(&h).and_then(|_| std::fs::write(h.join(LIST), &raw)).map_err(|e| e.to_string())?;
        if fetched(&self.cfg.state_dir, &keys).is_none() {
            self.renew_fetch(&l, &from, test.as_deref())?;
        }
        self.renew_put(|v| {
            drop_key(v, &["bad", "tried"]);
            v["ready"] = json!(true);
        });
        Ok(())
    }
    /// the update file of that version, into the folder `renew`; kept only when it is exactly what the signed list says
    fn renew_fetch(&self, l: &List, from: &str, test: Option<&str>) -> Result<(), String> {
        let h = home(&self.cfg.state_dir);
        let (part, file) = (h.join("part"), h.join(FILE));
        let _ = std::fs::remove_file(&file);
        if install::free(&h).is_some_and(|f| f < l.bytes + 500_000_000) {
            return Err(format!("Vabrik {} needs {} on this drive, and 0.5 GB beside it.", l.version, install::gb(l.bytes)));
        }
        let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
        let (mut n, mut hash, mut bad) = (0u64, Sha256::new(), None);
        let r = get(&format!("{}/download/v{}/{}", from, l.version, FILE), test, &mut |b| {
            n += b.len() as u64;
            hash.update(b);
            if let Err(e) = f.write_all(b) {
                bad = Some(e.to_string());
            }
            let pct = n * 100 / l.bytes;
            let mut now = self.renew.m.lock().unwrap();
            if now.pct != Some(pct) {
                now.pct = Some(pct.min(100));
                drop(now);
                self.emit(json!({"t": "renew"}));
            }
            bad.is_none() && n <= l.bytes && !self.quitting.load(Ordering::SeqCst)
        });
        drop(f);
        let r = match (r, bad) {
            (_, Some(e)) => Err(format!("The update could not be written: {}", e)),
            (Err(e), _) => Err(e),
            (Ok(false), _) => Err(format!("The release page has no update file for {}.", l.version)),
            _ if n != l.bytes || hex(&hash.finalize()) != l.sha => Err("The update file is not the one that was signed, or did not come whole. It was deleted.".into()),
            _ => match install::payload(&part) {
                Ok(p) if p.update => install::mv(&part, &file),
                _ => Err("The update file is not one that renews Vabrik. It was deleted.".into()),
            },
        };
        let _ = std::fs::remove_file(&part);
        r
    }
    /// the owner's button: the update takes over as soon as this program is closed
    pub fn renew_now(&self) -> Result<(), String> {
        if let Some(w) = self.runs_busy() {
            return Err(w);
        }
        hand_over(&self.cfg.llm_root, &self.cfg.state_dir, &self.renew_where().2, false, 90, false)?;
        // (a terminal that sees this one end would start one of its own, and the update would find Vabrik still open)
        self.asks.soon.store(now_ms() + 120_000, Ordering::SeqCst);
        Ok(())
    }
    /// the owner asked for this version by hand (`vabrik box update`), also where new ones do not go in by themselves
    pub(crate) fn renew_asked(&self, version: &Value) {
        self.renew_put(|v| v["asked"] = version.clone());
    }
    /// a newer version lies ready and may go in by itself
    pub fn renew_ready(&self) -> bool {
        let (r, s) = (record(&self.cfg.state_dir), self.updates_settings());
        let v = str_of(&r["new"], "version");
        r["ready"] == json!(true) && newer(v, VERSION) && r["tried"] != json!(v) && str_of(&r["bad"], "version") != v && s["check"] != json!(false) && s["autoOwn"] != json!(false)
    }
    /// after a start: what the last update left, and why it was taken back
    pub fn renew_begin(&self) {
        let h = home(&self.cfg.state_dir);
        if let Some(f) = read_json(&h.join("failed.json")).filter(Value::is_object) {
            self.renew_put(|v| {
                // (its own fault: not again by itself. Anything else, a full disk say, passes: it is tried again after the next look, or with the button)
                if f["own"] == json!(true) {
                    drop_key(v, &["ready", "tried"]);
                    v["bad"] = json!({"version": f["version"], "why": f["why"], "at": f["at"]});
                } else {
                    // (the page says that it goes in at the next start, so it does. A PC without a screen would go on trying every ten minutes: there after the next look)
                    if !self.asks.stay.load(Ordering::SeqCst) {
                        drop_key(v, &["tried"]);
                    }
                    v["error"] = f["why"].clone();
                }
            });
            let _ = std::fs::remove_file(h.join("failed.json"));
        }
        // (the mark of an exchange that did not come to its end. A small update that was cut off is finished before the window opens: at_start)
        let here = installed(&self.cfg.llm_root);
        if here["updating"] == json!(true) && !self.cfg.test_mode {
            crate::store::incident(&self.cfg.llm_root.join(install::INSTALLED), cut_off(str_of(&here, "version")));
        }
        // a setup by hand was quicker, or the file is gone
        let r = record(&self.cfg.state_dir);
        if r["new"].is_object() && !newer(str_of(&r["new"], "version"), VERSION) {
            self.renew_put(|v| drop_key(v, &["new", "ready", "tried", "bad"]));
        } else if r["ready"] == json!(true) && !h.join(FILE).is_file() {
            self.renew_put(|v| drop_key(v, &["ready", "tried"]));
        }
        self.renew.m.lock().unwrap().next = now_ms() + 90_000;
    }
    /// a test does not wait for tomorrow
    pub fn renew_due_for_a_test(&self) {
        if self.cfg.test_mode {
            self.renew.m.lock().unwrap().next = 0;
        }
    }
    /// every ten seconds
    pub fn renew_tick(self: &Arc<Self>) {
        let (r, now) = (record(&self.cfg.state_dir), now_ms());
        {
            let mut n = self.renew.m.lock().unwrap();
            if n.busy || now < n.next {
                return;
            }
            n.next = now + 10 * 60_000;
            let looked = r["looked"].as_u64().unwrap_or(0);
            if looked <= now && now < looked + DAY {
                n.next = looked + DAY;
                return;
            }
        }
        let s = self.updates_settings();
        if s["check"] != json!(true) || installed(&self.cfg.llm_root)["done"] != json!(true) || (s["onMetered"] != json!(true) && metered()) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let _ = me.renew_look(false);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn list(v: &str) -> Value {
        json!({"program": "Vabrik", "version": v, "date": "2026-12-28", "says": ["One  thing", "Another"], "update": {"bytes": 5, "sha256": "ab".repeat(32)}})
    }
    #[test]
    fn what_goes_in_at_a_start() {
        let r = json!({"new": {"version": "999.1.0"}, "ready": true});
        let with = |k: &str, v: Value| { let mut r = r.clone(); r[k] = v; r };
        let here = json!({"done": true, "updating": false, "version": VERSION});
        assert_eq!(goes_in(&here, &r, true, false), Some(false));
        assert_eq!(goes_in(&here, &with("tried", json!("999.1.0")), true, false), None);
        assert_eq!(goes_in(&here, &with("bad", json!({"version": "999.1.0"})), true, false), None);
        // the switch is off: only the version that was asked for by hand
        assert_eq!(goes_in(&here, &r, false, false), None);
        assert_eq!(goes_in(&here, &with("asked", json!("999.1.0")), false, false), Some(false));
        assert_eq!(goes_in(&here, &with("asked", json!("999.0.0")), false, false), None);
        // cut off: the same version finishes itself, whatever the switch says; after a whole setup of another one the usual way stays open
        let cut = |v: &str| json!({"done": true, "updating": true, "version": v});
        assert_eq!((goes_in(&cut("999.1.0"), &r, false, false), goes_in(&cut("999.1.0"), &r, false, true)), (Some(true), None));
        assert_eq!((goes_in(&cut("0.0.1"), &r, true, false), goes_in(&cut("0.0.1"), &r, false, false)), (Some(false), None));
        assert_eq!(goes_in(&here, &json!({}), true, false), None);
    }
    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(newer("0.10.0", "0.9.9") && newer("1.0.0", "0.99.99") && !newer("0.1.0", "0.1.0") && !newer("0.0.9", "0.1.0"));
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "v1.2.3", "1.2.-3", "1..3", "1.2.3 ", "1.2.99999999"] {
            assert!(number(bad).is_none(), "{bad:?}");
        }
        assert!(number(VERSION).is_some());
    }
    #[test]
    fn only_a_list_with_the_right_signature_is_read() {
        let (k, other) = (TestKey::made().unwrap(), TestKey::made().unwrap());
        let (mine, b) = (vec![other.1.clone(), k.1.clone()], k.list(&list("9.0.0")));
        let l = read_list(&b, &mine).unwrap();
        assert_eq!((l.version.as_str(), l.says.clone(), l.bytes), ("9.0.0", vec!["One thing".to_string(), "Another".into()], 5));
        assert!(read_list(&b, &[other.1.clone()]).is_err(), "another key");
        assert!(read_list(&b, &[]).is_err() && read_list(&b, &["".into(), "00".repeat(64)]).is_err());
        // one letter changed in the list, one in the signature, no signature, and the plain list
        let t = String::from_utf8(b.clone()).unwrap();
        assert!(read_list(t.replace("9.0.0", "9.0.1").as_bytes(), &mine).is_err());
        let v: Value = serde_json::from_slice(&b).unwrap();
        let s = str_of(&v, "signature");
        let turned = format!("{}{}", if s.starts_with('0') { "1" } else { "0" }, &s[1..]);
        assert!(read_list(json!({"list": v["list"], "signature": turned}).to_string().as_bytes(), &mine).is_err());
        assert!(read_list(json!({"list": v["list"]}).to_string().as_bytes(), &mine).is_err() && read_list(list("9.0.0").to_string().as_bytes(), &mine).is_err() && read_list(b"", &mine).is_err());
        // signed, but not something to go by
        for f in [|l: &mut Value| l["program"] = json!("Other"), |l: &mut Value| l["version"] = json!("9"), |l: &mut Value| l["update"]["bytes"] = json!(0), |l: &mut Value| l["update"]["bytes"] = json!(FILE_MAX + 1), |l: &mut Value| l["update"]["sha256"] = json!("ab")] {
            let mut x = list("9.0.0");
            f(&mut x);
            assert!(read_list(&k.list(&x), &mine).is_err(), "{x}");
        }
    }
    #[test]
    fn only_githubs_own_places_are_asked() {
        for ok in ["https://github.com/avim2/Vabrik/releases/latest/download/release.json", "https://release-assets.githubusercontent.com/x?sp=r&sig=a%2Bb"] {
            assert!(site(ok, None).is_ok(), "{ok}");
        }
        for bad in ["http://github.com/x", "https://github.com.evil.example/x", "https://evilgithubusercontent.com/x", "https://github.com:8443/x", "https://a@github.com/x", "https://127.0.0.1/x", "http://127.0.0.1:9/x", "file:///c:/x", "x"] {
            assert!(site(bad, None).is_err(), "{bad}");
        }
        assert!(site("http://127.0.0.1:9/r/x", Some("http://127.0.0.1:9/r")).is_ok() && site("https://github.com/x", Some("http://127.0.0.1:9/r")).is_err());
    }
    #[test]
    fn both_keys_are_there_and_differ() {
        let k = official();
        assert!(k.iter().all(|k| unhex(k).is_some_and(|b| b.len() == 64)) && k[0] != k[1]);
        // (a public key that the system does not take would refuse every release)
        assert!(k.iter().all(|k| crate::os::takes_key(k)));
    }
}
