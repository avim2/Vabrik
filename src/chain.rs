// Chain mode: runs D:\Vabrik\chain\qchain.py (plan / run) as an argument array, turns its --events lines into records and UI
// events, and on an explicit Apply copies the changed files back with path, link, conflict and all-or-nothing checks.
use crate::attach;
use crate::core::{keep_tail, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

const MAX_EVENTS: usize = 4000;

pub struct ChainRun {
    pub id: String,
    pub pid: u32,
    pub phase: String,
    pub stopping: bool,
    pub gnum: u64,
}

#[derive(Default)]
pub struct Chains {
    pub recs: BTreeMap<String, Value>,
    pub run: Option<ChainRun>,
    pub dirty: HashSet<String>,
    gnum: u64,
}

pub fn chain_id_ok(s: &str) -> bool {
    s.len() == 13 && s.starts_with('c') && s[1..].chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}
fn hexsha_ok(s: &str) -> bool {
    (40..=64).contains(&s.len()) && s.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'))
}

pub fn chain_status(state: &str) -> &'static str {
    match state {
        "planning" | "running" => "working",
        "plan_ready" => "waiting",
        "failed" | "plan_failed" | "plan_unclean" => "error",
        _ => "idle",
    }
}
pub fn state_name(state: &str) -> &str {
    match state {
        "planning" => "planning",
        "plan_ready" => "plan ready",
        "plan_unclean" => "plan not clean",
        "plan_failed" => "planning failed",
        "running" => "running",
        "done" => "done",
        "failed" => "failed",
        "stopped" => "stopped",
        "interrupted" => "interrupted",
        s => s,
    }
}

pub fn chain_view(r: &Value) -> Value {
    let mut v = r.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove("events");
    }
    v
}

/// a record that was asked for and news about it can cross on their way to the window: news that came first would be lost under an answer
/// that was read before it, and the board would stay as it was then. The newer record stays, with the events of both
pub fn newer_chain(shown: Option<&Value>, answer: Value) -> Value {
    let events = |v: &Value| v["events"].as_array().cloned().unwrap_or_default();
    let no = |v: &Value, k: &str| v[k].as_u64().unwrap_or(0);
    let mut l = events(&answer);
    let last = l.last().map(|e| no(e, "_q")).unwrap_or(0);
    l.extend(shown.map(events).unwrap_or_default().into_iter().filter(|e| no(e, "_q") > last));
    let mut r = shown.filter(|s| no(s, "seq") > no(&answer, "seq")).cloned().unwrap_or(answer);
    r["events"] = json!(l);
    r
}

impl Chains {
    pub fn load(cfg: &Config) -> Chains {
        let dir = cfg.sessions_dir.join("chains");
        let mut ch = Chains::default();
        let Ok(rd) = std::fs::read_dir(&dir) else { return ch };
        for e in rd.filter_map(|e| e.ok()) {
            let f = e.file_name().to_string_lossy().into_owned();
            let Some(stem) = f.strip_suffix(".json") else { continue };
            if !chain_id_ok(stem) {
                continue;
            }
            let Some(mut r) = crate::store::read_state(&e.path(), Value::is_object) else { continue };
            if r["id"] != json!(stem) || !r["events"].is_array() {
                continue;
            }
            let st = str_of(&r, "state").to_string();
            if st == "planning" || st == "running" {
                r["state"] = json!("interrupted");
                r["error"] = json!(format!("The app was closed while this chain was {}.", st));
                r["updated"] = json!(now_ms());
                let _ = crate::store::save_state(&e.path(), &r);
            }
            ch.recs.insert(stem.to_string(), r);
        }
        ch
    }
}

fn chain_file(cfg: &Config, id: &str) -> PathBuf {
    cfg.sessions_dir.join("chains").join(format!("{}.json", id))
}
fn plan_file(cfg: &Config, id: &str) -> PathBuf {
    cfg.sessions_dir.join("chains").join(format!("{}.plan.json", id))
}
/// what the chain program is asked, with the files: too long for a command line
fn request_file(cfg: &Config, id: &str) -> PathBuf {
    cfg.sessions_dir.join("chains").join(format!("{}.request.json", id))
}
/// the files that went along with the request (attach.rs)
fn file_ids(r: &Value) -> Vec<String> {
    r["files"].as_array().into_iter().flatten().map(|f| str_of(f, "id").to_string()).collect()
}
/// a chain's name: the owner's words, or the files' names when there are none
pub fn chain_title(r: &Value) -> String {
    let names = || r["files"].as_array().into_iter().flatten().map(|f| str_of(f, "name")).collect::<Vec<_>>().join(", ");
    match str_of(r, "request") {
        "" => short_title(&names()),
        w => auto_title(w),
    }
}

/// the folder must hold a readable project card; the error names the file
pub fn chain_cwd(cfg: &Config, cwd: Option<&str>) -> Result<PathBuf, String> {
    let ws = cfg.workspace.to_string_lossy().into_owned();
    let dir = resolve(&std::env::current_dir().unwrap_or_default(), cwd.filter(|s| !s.is_empty()).unwrap_or(&ws));
    if !dir.is_dir() {
        return Err(format!("folder does not exist: {}", dir.display()));
    }
    let card = dir.join("qchain.json");
    if !card.is_file() {
        return Err(format!("This folder has no project card (qchain.json): {}", dir.display()));
    }
    match read_json(&card) {
        Some(v) if v.is_object() => Ok(dir),
        _ => Err(format!("The project card is not a valid JSON object: {}", card.display())),
    }
}

/// latin1 view, CRLF -> LF (git may have stored CRLF files as LF)
pub fn same_text(a: &[u8], b: &[u8]) -> bool {
    if a == b {
        return true;
    }
    let norm = |x: &[u8]| {
        let mut o = Vec::with_capacity(x.len());
        let mut i = 0;
        while i < x.len() {
            if x[i] == b'\r' && x.get(i + 1) == Some(&b'\n') {
                i += 1;
                continue;
            }
            o.push(x[i]);
            i += 1;
        }
        o
    };
    norm(a) == norm(b)
}

/// nearest existing ancestor, resolved, must be the base or inside it
pub fn real_inside(dest: &Path, base_real: &Path) -> bool {
    // a link to another computer is never followed
    if link_off_pc(dest).is_some() {
        return false;
    }
    let mut p = dest.to_path_buf();
    loop {
        match realpath(&p) {
            Ok(real) => return same_path(&real, base_real) || inside(&real, base_real),
            Err(_) => match p.parent() {
                Some(up) if up != p => p = up.to_path_buf(),
                _ => return false,
            },
        }
    }
}

/// one entry of `git diff --name-status`: validated for use as a path inside the original folder
pub fn validate_change(cwd: &Path, work: &Path, status: &str, rel: &str) -> Result<(PathBuf, PathBuf), String> {
    if !["A", "M", "D"].contains(&status) {
        return Err(format!("Cannot apply: unsupported change \"{}\" for {}", status, rel));
    }
    let segs: Vec<&str> = rel.split('/').collect();
    let bad_seg = |s: &str| {
        s.is_empty() || s == "." || s == ".." || s.eq_ignore_ascii_case(".git") || s.chars().any(|c| (c as u32) < 0x20 || ":*?\"<>|".contains(c))
    };
    let drive = rel.len() >= 2 && rel.as_bytes()[0].is_ascii_alphabetic() && rel.as_bytes()[1] == b':';
    if rel.is_empty() || rel.contains('\\') || Path::new(rel).is_absolute() || rel.starts_with('/') || drive || segs.iter().any(|s| bad_seg(s)) {
        return Err(format!("Cannot apply: unsafe path in the change: {}", serde_json::to_string(rel).unwrap()));
    }
    let mut dest = normalize(cwd);
    let mut src = normalize(work);
    for s in &segs {
        dest.push(s);
        src.push(s);
    }
    let dest = normalize(&dest);
    let src = normalize(&src);
    if !inside(&dest, cwd) || !inside(&src, work) {
        return Err(format!("Cannot apply: path leaves the folder: {}", serde_json::to_string(rel).unwrap()));
    }
    Ok((dest, src))
}

/// Git does not commit because it knows no name for whoever does
fn nameless(e: &str) -> bool {
    ["Please tell me who you are", "empty ident name", "unable to auto-detect email address"].iter().any(|w| e.contains(w))
}
/// what Git said, without its remarks about line endings, which would push the reason out of sight
fn why_not(e: &str) -> String {
    let l: Vec<&str> = e.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let real: Vec<&str> = l.iter().copied().filter(|l| !l.starts_with("warning:") && !l.starts_with("The file will have its original line endings")).collect();
    (if real.is_empty() { l } else { real }).join("\n").chars().take(300).collect()
}
pub fn git(cfg: &Config, args: &[&str], cwd: &Path) -> Result<Vec<u8>, String> {
    let out = git_whole(cfg, args, cwd)?;
    if out.len() > 32 * 1024 * 1024 {
        return Err("stdout maxBuffer length exceeded".into());
    }
    Ok(out)
}
/// ... however much it says: one file of the project, which is in memory anyway
fn git_whole(cfg: &Config, args: &[&str], cwd: &Path) -> Result<Vec<u8>, String> {
    let mut cmd = Command::new(&cfg.git);
    cmd.arg("-c").arg("core.quotepath=off").args(args).current_dir(cwd).stdin(Stdio::null());
    apply_clean_env(&mut cmd, cfg);
    // (a mere look at the folder takes no lock: a model or a person may be committing there in this moment, and theirs would fail)
    // (and what it says is read here: in English, whatever the PC speaks)
    cmd.env("GIT_OPTIONAL_LOCKS", "0").env("LANGUAGE", "en");
    hidden(&mut cmd);
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        let e = String::from_utf8_lossy(&out.stderr).into_owned();
        // (on a PC where Git was never given a name it commits nothing: then Vabrik's stands there, as it does on the work it puts together)
        if nameless(&e) && !args.iter().any(|a| a.starts_with("user.email=")) {
            return git_whole(cfg, &[&["-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost"][..], args].concat(), cwd);
        }
        return Err(why_not(&e));
    }
    Ok(out.stdout)
}

struct Change {
    status: String,
    rel: String,
    dest: PathBuf,
    src: PathBuf,
}

/// the finished result of a chain: its work copy and the baseline commit (both from qchain's own "done" event)
pub fn chain_done(r: &Value) -> Result<(PathBuf, String), String> {
    let d = &r["result"];
    let work = d["work"].as_str();
    let root = d["root"].as_str().unwrap_or("");
    if r["state"] != json!("done") || d["ok"] != json!(true) || work.is_none() || !hexsha_ok(root) {
        return Err("This chain has no finished result.".into());
    }
    let work = resolve(&std::env::current_dir().unwrap_or_default(), work.unwrap());
    if same_path(&work, Path::new(str_of(r, "cwd"))) || !work.join(".git").exists() {
        return Err(format!("The work copy is gone or is not a git work copy: {}", work.display()));
    }
    Ok((work, root.to_string()))
}

fn chain_changes(cfg: &Config, r: &Value) -> Result<(Vec<Change>, PathBuf, String), String> {
    let (work, root) = chain_done(r)?;
    let out = git(cfg, &["diff", "--name-status", "-z", "--no-renames", &root, "HEAD", "--"], &work)?;
    let s = String::from_utf8_lossy(&out).into_owned();
    let tok: Vec<&str> = s.split('\0').collect();
    let cwd = PathBuf::from(str_of(r, "cwd"));
    let mut list = vec![];
    let mut i = 0;
    while i + 1 < tok.len() {
        let (status, rel) = (tok[i], tok[i + 1]);
        let (dest, src) = validate_change(&cwd, &work, status, rel)?;
        list.push(Change { status: status.into(), rel: rel.into(), dest, src });
        i += 2;
    }
    Ok((list, work, root))
}

pub const NOTHING: &str = "The chain changed no files.";
/// how a refused Apply begins
pub const REFUSED: &str = "Not applied: ";
/// why nothing was written, short enough for a phone: the first three files and how many more
fn changed_since(l: &[String]) -> String {
    let more = l.len().saturating_sub(3);
    let named = l[..l.len() - more].join(", ");
    format!(
        "{}{} in your folder changed after this work began, and nothing of yours is overwritten. {}{}",
        REFUSED,
        if l.len() == 1 { "1 file".to_string() } else { format!("{} files", l.len()) },
        named,
        if more > 0 { format!(" and {} more", more) } else { String::new() }
    )
}
/// copy the chain's change into its folder; refused (nothing written) when any file differs from the baseline
pub fn chain_apply_record(cfg: &Config, r: &mut Value) -> Result<Value, String> {
    if !r["applied"].is_null() {
        let at = r["applied"]["at"].as_u64().unwrap_or(0);
        return Err(format!("This chain was already applied ({}).", local_datetime_string(at)));
    }
    let (list, work, root) = chain_changes(cfg, r)?;
    if list.is_empty() {
        return Err(NOTHING.into());
    }
    let base_real = realpath(Path::new(str_of(r, "cwd"))).map_err(|e| e.to_string())?;
    let mut conflicts = vec![];
    // (`there`: the folder holds this very version already, so there is nothing to write and nothing of the owner's to lose)
    let mut there: Vec<Change> = vec![];
    let mut plan: Vec<(Change, Option<Vec<u8>>)> = vec![];
    for c in list {
        if !real_inside(&c.dest, &base_real) {
            return Err(format!("Cannot apply: a link inside the folder leads outside it: {}", c.rel));
        }
        let mut cur: Option<Vec<u8>> = None;
        if let Ok(md) = std::fs::symlink_metadata(&c.dest) {
            if md.file_type().is_symlink() || !md.is_file() {
                conflicts.push(format!("{} (not a regular file)", c.rel));
                continue;
            }
            cur = std::fs::read(&c.dest).ok();
        }
        let mut data = None;
        if c.status != "D" {
            let ok = std::fs::symlink_metadata(&c.src).map(|m| m.is_file() && !m.file_type().is_symlink()).unwrap_or(false);
            let d = if ok { std::fs::read(&c.src).ok() } else { None };
            match d {
                Some(d) => data = Some(d),
                None => return Err(format!("Cannot apply: the work copy has no regular file {}", c.rel)),
            }
        }
        if c.status == "A" {
            if let Some(cur) = &cur {
                if !same_text(cur, data.as_ref().unwrap()) {
                    conflicts.push(format!("{} (exists with other content)", c.rel));
                    continue;
                }
            }
        } else {
            if match (&cur, &data) {
                (Some(cur), Some(d)) => same_text(cur, d),
                (None, None) => c.status == "D",
                _ => false,
            } {
                there.push(c);
                continue;
            }
            let Some(cur) = &cur else {
                conflicts.push(format!("{} (missing in the folder)", c.rel));
                continue;
            };
            let baseline = git_whole(cfg, &["show", &format!("{}:{}", root, c.rel)], &work)?;
            if !same_text(cur, &baseline) {
                conflicts.push(format!("{} (changed)", c.rel));
                continue;
            }
        }
        plan.push((c, data));
    }
    if !conflicts.is_empty() {
        return Err(changed_since(&conflicts));
    }
    for (c, data) in &plan {
        if c.status == "D" {
            std::fs::remove_file(&c.dest).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(p) = c.dest.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        let mut tmp = c.dest.as_os_str().to_owned();
        tmp.push(".qd-tmp");
        std::fs::write(&tmp, data.as_ref().unwrap()).map_err(|e| e.to_string())?;
        // (a script stays one that can be started)
        #[cfg(unix)]
        if let Ok(m) = std::fs::metadata(&c.src) {
            let _ = std::fs::set_permissions(&tmp, m.permissions());
        }
        std::fs::rename(&tmp, &c.dest).map_err(|e| e.to_string())?;
    }
    let applied = json!({"at": now_ms(), "files": plan.iter().map(|(c, _)| c).chain(&there).map(|c| json!({"path": c.rel, "status": c.status})).collect::<Vec<_>>()});
    r["applied"] = applied.clone();
    Ok(applied)
}

fn step_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 80
        && !name.chars().all(|c| c == '.')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

/// one step / repair session: the Pi .jsonl files in the folder named by one of THIS chain's events, inside its work copy
pub fn step_history(cfg: &Config, r: &Value, name: &str) -> Result<Value, String> {
    if !step_name_ok(name) {
        return Err("bad session name".into());
    }
    let evs = r["events"].as_array().cloned().unwrap_or_default();
    const KINDS: [&str; 6] = ["step_try", "repair", "step_attempt", "repair_start", "test_fix_start", "test_fix"];
    let ev = evs.iter().find(|e| {
        KINDS.contains(&str_of(e, "ev")) && e["sessions"].as_str().map(|s| basename(s) == name).unwrap_or(false)
    });
    let Some(ev) = ev else { return Err("no such session in this chain".into()) };
    let cwd = std::env::current_dir().unwrap_or_default();
    let mut roots: Vec<PathBuf> = vec![];
    for e in &evs {
        let w = match str_of(e, "ev") {
            "work" => e["path"].as_str(),
            "plan" | "done" => e["work"].as_str(),
            _ => None,
        };
        if let Some(w) = w.filter(|s| !s.is_empty()) {
            let p = resolve(&cwd, w);
            if !roots.iter().any(|x| same_path(x, &p)) {
                roots.push(p);
            }
        }
    }
    let dir = resolve(&cwd, str_of(ev, "sessions"));
    if !roots.iter().any(|w| inside(&dir, w)) {
        return Err("that session folder is not inside the chain's work copy".into());
    }
    let mut files: Vec<String> = match std::fs::read_dir(&dir) {
        Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|f| f.ends_with(".jsonl")).collect(),
        Err(_) => return Ok(json!({"name": name, "history": [], "files": 0})),
    };
    files.sort();
    let mut msgs = vec![];
    for f in &files {
        let p = dir.join(f);
        let Ok(md) = std::fs::symlink_metadata(&p) else { continue };
        if !md.is_file() || md.file_type().is_symlink() || md.len() > 20_000_000 {
            continue;
        }
        let text = std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        for ln in text.split('\n') {
            if !ln.contains("\"message\"") {
                continue;
            }
            let Ok(o) = serde_json::from_str::<Value>(ln) else { continue };
            if o["type"] == json!("message") && o["message"].is_object() {
                msgs.push(o["message"].clone());
            }
        }
    }
    Ok(json!({"name": name, "history": crate::core::to_history(cfg, &msgs), "files": files.len()}))
}

impl Shared {
    fn chain_save(&self, r: &mut Value) {
        r["updated"] = json!(now_ms());
        let _ = crate::store::save_state(&chain_file(&self.cfg, str_of(r, "id")), r);
    }
    fn chain_save_soon(self: &Arc<Self>, id: &str) {
        self.lock().chains.dirty.insert(id.to_string());
        if self.chain_sched.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            me.chain_sched.store(false, Ordering::SeqCst);
            me.flush_chains();
        });
    }
    pub fn flush_chains(&self) {
        let mut c = self.lock();
        let ids: Vec<String> = c.chains.dirty.drain().collect();
        for id in ids {
            if let Some(mut r) = c.chains.recs.get(&id).cloned() {
                self.chain_save(&mut r);
                c.chains.recs.insert(id, r);
            }
        }
    }
    fn chain_set_state(self: &Arc<Self>, id: &str, state: &str, error: Option<Option<String>>) {
        let view = {
            let mut c = self.lock();
            c.chains.dirty.remove(id);
            let Some(mut r) = c.chains.recs.get(id).cloned() else { return };
            r["state"] = json!(state);
            // (counted like an event: of two records the one with the higher number is the newer, see newer_chain)
            r["seq"] = json!(r["seq"].as_u64().unwrap_or(0) + 1);
            if let Some(e) = error {
                r["error"] = json!(e);
            }
            self.chain_save(&mut r);
            let v = chain_view(&r);
            let over = crate::atwork::chain_over(&mut c, id, state, r["error"].as_str());
            self.save_index(&c);
            c.chains.recs.insert(id.to_string(), r);
            (v, over)
        };
        self.emit(json!({"t": "chain", "chain": view.0}));
        if let Some(e) = view.1 {
            self.emit(e);
        }
        self.push_sessions();
    }
    fn chain_add_event(self: &Arc<Self>, id: &str, mut ev: Value) {
        {
            let mut c = self.lock();
            let Some(r) = c.chains.recs.get_mut(id) else { return };
            let seq = r["seq"].as_u64().unwrap_or(0) + 1;
            r["seq"] = json!(seq);
            if let Some(o) = ev.as_object_mut() {
                o.insert("_q".into(), json!(seq));
                o.insert("ph".into(), r["phase"].clone());
            }
            let list = r["events"].as_array_mut().unwrap();
            list.push(ev.clone());
            if list.len() > MAX_EVENTS {
                let i = list.iter().position(|e| e["ev"] == json!("log")).unwrap_or(0);
                list.remove(i);
            }
        }
        self.chain_save_soon(id);
        self.emit(json!({"t": "chain_ev", "cid": id, "ev": ev}));
    }
    fn chain_line(self: &Arc<Self>, id: &str, ln: &str) {
        let o = if ln.starts_with('{') { serde_json::from_str::<Value>(ln).ok() } else { None };
        let o = o.filter(|o| o.is_object() && o["ev"].is_string());
        let Some(o) = o else {
            {
                let mut c = self.lock();
                if let Some(r) = c.chains.recs.get_mut(id) {
                    r["lastLog"] = json!(ln.chars().take(300).collect::<String>());
                }
            }
            return self.chain_add_event(id, json!({"ev": "log", "text": ln.chars().take(2000).collect::<String>(), "t": now_ms() as f64 / 1000.0}));
        };
        {
            let mut c = self.lock();
            if let Some(r) = c.chains.recs.get_mut(id) {
                let phase = str_of(r, "phase").to_string();
                if o["ev"] == json!("plan") && phase == "plan" {
                    let steps = if o["steps"].is_array() { o["steps"].clone() } else { json!([]) };
                    let clean = o["clean"] == json!(true) && !steps.as_array().unwrap().is_empty();
                    r["plan"] = json!({"clean": clean, "lint": o["lint"], "acceptance": o["acceptance"], "steps": steps,
                        "work": if o["work"].is_string() { o["work"].clone() } else { Value::Null }});
                }
                if o["ev"] == json!("done") && phase == "run" {
                    r["result"] = o.clone();
                }
                if o["ev"] == json!("chain_stopped") && phase == "run" {
                    r["stoppedEv"] = o.clone();
                }
            }
        }
        self.chain_add_event(id, o);
    }

    fn chain_model_args(&self, cwd: &Path) -> Result<Vec<String>, String> {
        // (the tutorial's chain is made by the tutorial's model, whatever else is loaded: practice.rs)
        if let Some(card) = self.card_json(crate::practice::CARD).filter(|_| same_path(cwd, &self.practice_folder())) {
            let ep = str_of(&card["endpoint"], "baseUrl").trim_end_matches("/v1").to_string();
            let dir = self.agent_dir_for(&card).to_string_lossy().into_owned();
            return Ok(vec!["--endpoint".into(), ep, "--agent-dir".into(), dir, "--model".into(), format!("local/{}", str_of(&card["api"], "modelId"))]);
        }
        let c = self.lock();
        let m = &c.model;
        let Some(card) = m.card.as_ref().filter(|_| m.phase == "ready") else {
            return Err("No model is running. Start a model card first: chain mode needs it.".into());
        };
        let ep = if m.kind.as_deref() == Some("endpoint") {
            let e = m.endpoint.clone().unwrap_or_default();
            let e = e.strip_suffix('/').unwrap_or(&e).to_string();
            e.strip_suffix("/v1").map(String::from).unwrap_or(e)
        } else {
            format!("http://127.0.0.1:{}", m.port.unwrap_or(0))
        };
        Ok(vec![
            "--endpoint".into(),
            ep,
            "--agent-dir".into(),
            self.cfg.gen_agent_dir.to_string_lossy().into_owned(),
            "--model".into(),
            format!("local/{}", str_of(&card["api"], "modelId")),
        ])
    }

    fn chain_command(&self, cwd: &Path) -> (PathBuf, Vec<String>) {
        // (the tests' stand-in. The practice model answers the real one, so the tutorial is tested with that)
        if let Some(stub) = self.cfg.chain_cmd.as_ref().filter(|_| !same_path(cwd, &self.practice_folder())) {
            return (self.cfg.node.clone(), vec![stub.to_string_lossy().into_owned()]);
        }
        let script = self.cfg.llm_root.join("chain").join("qchain.py").to_string_lossy().into_owned();
        let py = crate::os::python_in(&self.cfg.llm_root);
        if py.is_file() {
            (py, vec!["-X".into(), "utf8".into(), script])
        } else {
            let (py, three) = crate::os::PYTHON;
            (PathBuf::from(py), three.iter().map(|x| x.to_string()).chain(["-X".into(), "utf8".into(), script]).collect())
        }
    }

    /// what the chain program is asked: the owner's words, every extra instruction, and the files that went along, as the
    /// running model takes them (it may be another one than at the last start). Gives the words alone, the request with its
    /// pictures, and the files for the window, each with what the model gets of it in a sentence
    fn chain_ask(&self, r: &Value, extra: &str) -> Result<(String, Value, Value), String> {
        let mut words = str_of(r, "request").to_string();
        for x in r["extras"].as_array().into_iter().flatten().filter_map(Value::as_str).chain(Some(extra).filter(|x| !x.is_empty())) {
            words.push_str("\n\nAdditional instruction: ");
            words.push_str(x);
        }
        let ids = file_ids(r);
        let atts = self.attach_take(&ids, str_of(r, "cwd"))?;
        let can = self.attach_can_chain();
        let (text, pictures) = attach::compose(words.trim_start(), &atts, &can)?;
        let files: Value = ids
            .iter()
            .zip(attach::plan(&atts, &can))
            .map(|(i, (_, say, good))| {
                let mut f = attach::shown(&self.cfg, i);
                f["say"] = json!(say);
                f["good"] = json!(good);
                f
            })
            .collect();
        Ok((words, json!({"request": text, "pictures": pictures}), files))
    }

    /// start qchain for a chain: phase "plan" (with an extra instruction, or none) or "run" (gate: review after the steps)
    fn chain_start(self: &Arc<Self>, id: &str, phase: &str, extra: &str, gate: bool) -> Result<(), String> {
        if self.lock().chains.run.is_some() {
            return Err("Another chain is busy (planning or running). Wait for it or stop it.".into());
        }
        let rec = self.chain_get(id)?;
        let cwd = str_of(&rec, "cwd").to_string();
        let margs = self.chain_model_args(Path::new(&cwd))?;
        let (words, ask, files) = self.chain_ask(&rec, extra)?;
        let rf = request_file(&self.cfg, id);
        std::fs::create_dir_all(rf.parent().unwrap_or(&rf)).and_then(|_| std::fs::write(&rf, ask.to_string())).map_err(|e| format!("The request could not be written down: {}", e))?;
        let pf = plan_file(&self.cfg, id).to_string_lossy().into_owned();
        let mut args: Vec<String> = if phase == "plan" {
            let _ = std::fs::remove_file(&pf);
            vec!["plan".into(), cwd.clone(), "--out".into(), pf]
        } else {
            vec!["run".into(), cwd.clone(), "--plan".into(), pf]
        };
        args.extend(["--request-file".into(), rf.to_string_lossy().into_owned(), "--events".into()]);
        args.extend(margs);
        if phase == "run" && !gate {
            args.push("--no-gate".into());
        }
        let (exe, base) = self.chain_command(Path::new(&cwd));
        let mut cmd = Command::new(&exe);
        cmd.args(&base).args(&args).current_dir(&cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, &self.cfg);
        hidden(&mut cmd);
        let spawned = cmd.spawn();
        if let Ok(ch) = &spawned {
            crate::store::tie_to_app(ch.id());
        }
        let gnum;
        {
            let mut c = self.lock();
            c.chains.gnum += 1;
            gnum = c.chains.gnum;
            let pid = spawned.as_ref().map(|ch| ch.id()).unwrap_or(0);
            c.chains.run = Some(ChainRun { id: id.into(), pid, phase: phase.into(), stopping: false, gnum });
            let r = c.chains.recs.get_mut(id).unwrap();
            r["phase"] = json!(phase);
            r["files"] = files;
            if let Some(a) = r["extras"].as_array_mut().filter(|_| !extra.is_empty()) {
                a.push(json!(extra));
            }
            r["error"] = Value::Null;
            r["stderr"] = json!("");
            r["lastLog"] = json!("");
            if phase == "plan" {
                r["plan"] = Value::Null;
            }
            r["result"] = Value::Null;
            r["stoppedEv"] = Value::Null;
            r["applied"] = Value::Null;
        }
        let first = if phase == "plan" {
            json!({"ev": "plan_start", "request": words, "extra": extra})
        } else {
            json!({"ev": "run_start", "gate": gate, "t": now_ms() as f64 / 1000.0})
        };
        self.chain_add_event(id, first);
        self.chain_set_state(id, if phase == "plan" { "planning" } else { "running" }, None);
        let me = self.clone();
        let id = id.to_string();
        let phase = phase.to_string();
        match spawned {
            Err(e) => {
                let msg = format!("Could not start qchain: {}", e);
                std::thread::spawn(move || me.chain_finish(&id, &phase, gnum, None, Some(msg), LineFramer::default()));
            }
            Ok(mut child) => {
                let stdout = child.stdout.take().unwrap();
                let stderr = child.stderr.take().unwrap();
                let me2 = self.clone();
                let id2 = id.clone();
                let errt = std::thread::spawn(move || {
                    let mut e = stderr;
                    let mut buf = vec![0u8; 8192];
                    loop {
                        let n = match e.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        let s = String::from_utf8_lossy(&buf[..n]).into_owned();
                        let mut c = me2.lock();
                        if let Some(r) = c.chains.recs.get_mut(&id2) {
                            let mut cur = str_of(r, "stderr").to_string();
                            cur.push_str(&s);
                            keep_tail(&mut cur, 4000);
                            r["stderr"] = json!(cur);
                        }
                    }
                });
                std::thread::spawn(move || {
                    let mut out = stdout;
                    let mut fr = LineFramer::default();
                    let mut buf = vec![0u8; 65536];
                    loop {
                        let n = match out.read(&mut buf) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        for ln in fr.push(&buf[..n]) {
                            if !ln.trim().is_empty() {
                                me.chain_line(&id, &ln);
                            }
                        }
                        if fr.pending_len() > 4_000_000 {
                            fr.clear();
                        }
                    }
                    let code = child.wait().ok().and_then(|s| s.code());
                    let _ = errt.join();
                    me.chain_finish(&id, &phase, gnum, code, None, fr);
                });
            }
        }
        Ok(())
    }

    fn chain_finish(self: &Arc<Self>, id: &str, phase: &str, gnum: u64, code: Option<i32>, err: Option<String>, mut fr: LineFramer) {
        if self.quitting.load(Ordering::SeqCst) {
            // the app is closing: the record stays "planning"/"running" on disk and shows as interrupted on the next start
            return;
        }
        let tail = fr.take_rest();
        let tail = tail.trim();
        if !tail.is_empty() {
            self.chain_line(id, tail);
        }
        let (stopping, rec) = {
            let mut c = self.lock();
            let mut stopping = false;
            if c.chains.run.as_ref().map(|r| r.gnum == gnum).unwrap_or(false) {
                stopping = c.chains.run.as_ref().unwrap().stopping;
                c.chains.run = None;
            }
            (stopping, c.chains.recs.get(id).cloned())
        };
        let Some(r) = rec else { return };
        let why = err.clone().filter(|s| !s.is_empty()).or_else(|| r["lastLog"].as_str().filter(|s| !s.is_empty()).map(String::from)).unwrap_or_else(|| {
            let lines: Vec<&str> = str_of(&r, "stderr").trim().lines().filter(|l| !l.trim().is_empty()).collect();
            let last: Vec<&str> = lines[lines.len().saturating_sub(3)..].to_vec();
            if last.is_empty() {
                format!("qchain ended with exit code {} and no result", code.map(|c| c.to_string()).unwrap_or("null".into()))
            } else {
                last.join(" | ")
            }
        });
        if stopping {
            return self.chain_set_state(id, "stopped", Some(Some("Stopped by you.".into())));
        }
        if phase == "plan" {
            if r["plan"].is_object() {
                let st = if r["plan"]["clean"] == json!(true) { "plan_ready" } else { "plan_unclean" };
                return self.chain_set_state(id, st, Some(None));
            }
            return self.chain_set_state(id, "plan_failed", Some(Some(why)));
        }
        if r["result"]["ok"] == json!(true) {
            return self.chain_set_state(id, "done", Some(None));
        }
        let msg = if r["stoppedEv"].is_object() {
            format!("Stopped at step {}: {}", js_string(&r["stoppedEv"]["step"]), js_string(&r["stoppedEv"]["reason"]))
        } else {
            why
        };
        self.chain_set_state(id, "failed", Some(Some(msg)))
    }

    fn chain_get(&self, id: &str) -> Result<Value, String> {
        if !chain_id_ok(id) {
            return Err("unknown chain".into());
        }
        self.lock().chains.recs.get(id).cloned().ok_or_else(|| "unknown chain".into())
    }

    // ---------------------------------------------------------------- operations (former /api/chain/* routes)
    pub fn chain_card(&self, cwd: Option<&str>) -> Value {
        match chain_cwd(&self.cfg, cwd) {
            Ok(d) => json!({"ok": true, "cwd": d.to_string_lossy()}),
            Err(e) => json!({"ok": false, "reason": e}),
        }
    }

    /// `files`: ids of files that were taken in (attach.rs). The limit is for the owner's own words; a file has none here
    pub fn chain_plan(self: &Arc<Self>, cwd: Option<&str>, request: &str, files: &[String]) -> Result<Value, String> {
        let dir = chain_cwd(&self.cfg, cwd)?;
        let request = request.trim();
        if request.is_empty() && files.is_empty() {
            return Err("The request is empty.".into());
        }
        if request.encode_utf16().count() > 8000 {
            return Err("The request is too long (8000 characters at most).".into());
        }
        self.chain_model_args(&dir)?;
        if self.lock().chains.run.is_some() {
            return Err("Another chain is busy (planning or running). Wait for it or stop it.".into());
        }
        let id = format!("c{}", rand_hex(6));
        let dir_s = dir.to_string_lossy().into_owned();
        let r = json!({"id": id, "cwd": dir_s, "request": request, "extras": [], "files": files.iter().map(|i| json!({"id": i})).collect::<Vec<_>>(), "created": now_ms(), "updated": now_ms(), "state": "planning",
            "phase": "plan", "seq": 0, "events": [], "plan": null, "result": null, "stoppedEv": null, "applied": null, "error": null});
        self.lock().chains.recs.insert(id.clone(), r);
        if let Err(e) = self.chain_start(&id, "plan", "", true) {
            self.lock().chains.recs.remove(&id);
            crate::store::remove(&chain_file(&self.cfg, &id));
            let _ = std::fs::remove_file(request_file(&self.cfg, &id));
            return Err(e);
        }
        attach::mark_sent(&self.cfg, files);
        {
            let mut c = self.lock();
            self.add_recent(&mut c, &dir_s);
        }
        let view = chain_view(&self.chain_get(&id)?);
        Ok(json!({"id": id, "chain": view}))
    }

    pub fn chain_replan(self: &Arc<Self>, id: &str, extra: &str) -> Result<Value, String> {
        let r = self.chain_get(id)?;
        if self.lock().chains.run.is_some() {
            return Err("Another chain is busy (planning or running). Wait for it or stop it.".into());
        }
        let st = str_of(&r, "state");
        if st == "planning" || st == "running" {
            return Err("This chain is busy.".into());
        }
        let extra = extra.trim();
        if extra.encode_utf16().count() > 4000 {
            return Err("The extra instruction is too long (4000 characters at most).".into());
        }
        chain_cwd(&self.cfg, Some(str_of(&r, "cwd")))?;
        self.chain_start(id, "plan", extra, true)?;
        Ok(json!({"ok": true, "chain": chain_view(&self.chain_get(id)?)}))
    }

    pub fn chain_run(self: &Arc<Self>, id: &str, gate: bool) -> Result<Value, String> {
        let r = self.chain_get(id)?;
        if self.lock().chains.run.is_some() {
            return Err("Another chain is busy (planning or running). Wait for it or stop it.".into());
        }
        let st = str_of(&r, "state");
        let steps = r["plan"]["steps"].as_array().map(|a| a.len()).unwrap_or(0);
        if !["plan_ready", "failed", "stopped", "interrupted"].contains(&st) || r["plan"]["clean"] != json!(true) || steps == 0 {
            return Err("There is no clean plan to run. Plan first (or plan again).".into());
        }
        if !plan_file(&self.cfg, id).exists() {
            return Err("The plan file is missing; plan again.".into());
        }
        chain_cwd(&self.cfg, Some(str_of(&r, "cwd")))?;
        self.chain_start(id, "run", "", gate)?;
        Ok(json!({"ok": true, "chain": chain_view(&self.chain_get(id)?)}))
    }

    pub fn chain_stop(self: &Arc<Self>, id: &str) -> Result<Value, String> {
        self.chain_get(id)?;
        let pid = {
            let mut c = self.lock();
            match c.chains.run.as_mut() {
                Some(run) if run.id == id => {
                    run.stopping = true;
                    run.pid
                }
                _ => return Err("This chain is not running.".into()),
            }
        };
        kill_tree(pid);
        Ok(json!({"ok": true}))
    }

    pub fn chain_delete(self: &Arc<Self>, id: &str) -> Result<Value, String> {
        let files = file_ids(&self.chain_get(id)?);
        let pid = {
            let mut c = self.lock();
            match c.chains.run.as_mut() {
                Some(run) if run.id == id => {
                    run.stopping = true;
                    let p = run.pid;
                    c.chains.run = None;
                    Some(p)
                }
                _ => None,
            }
        };
        if let Some(p) = pid {
            kill_tree(p);
        }
        {
            let mut c = self.lock();
            c.chains.recs.remove(id);
            c.chains.dirty.remove(id);
            for k in ["titles", "pinned", "archived"] {
                c.index[k].as_object_mut().map(|m| m.remove(id));
            }
            let _ = crate::store::save_state(&self.cfg.sessions_dir.join("index.json"), &c.index);
        }
        crate::store::remove(&chain_file(&self.cfg, id));
        let _ = std::fs::remove_file(plan_file(&self.cfg, id));
        let _ = std::fs::remove_file(request_file(&self.cfg, id));
        attach::remove(&self.cfg, &files);
        self.emit(json!({"t": "chain_gone", "cid": id}));
        self.push_sessions();
        Ok(json!({"ok": true}))
    }

    pub fn chain_full(&self, id: &str) -> Result<Value, String> {
        self.chain_get(id)
    }
    pub fn chain_step(&self, id: &str, name: &str) -> Result<Value, String> {
        step_history(&self.cfg, &self.chain_get(id)?, name)
    }
    pub fn chain_diff(&self, id: &str) -> Result<Value, String> {
        let r = self.chain_get(id)?;
        let (work, root) = chain_done(&r)?;
        let out = git(&self.cfg, &["diff", "--no-color", "--no-ext-diff", "-U3", &root, "HEAD", "--"], &work)?;
        let s = String::from_utf8_lossy(&out).into_owned();
        const MAXC: usize = 1_500_000;
        let n = s.chars().count();
        let (diff, trunc) = if n > MAXC { (s.chars().take(MAXC).collect::<String>(), true) } else { (s, false) };
        Ok(json!({"diff": diff, "truncated": trunc, "work": work.to_string_lossy(), "root": root}))
    }
    pub fn chain_apply(self: &Arc<Self>, id: &str) -> Result<Value, String> {
        let mut r = self.chain_get(id)?;
        let applied = chain_apply_record(&self.cfg, &mut r)?;
        {
            let mut c = self.lock();
            if let Some(cur) = c.chains.recs.get_mut(id) {
                cur["applied"] = r["applied"].clone();
            }
        }
        let st = str_of(&r, "state").to_string();
        self.chain_set_state(id, &st, None);
        Ok(json!({"ok": true, "applied": applied}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("qd-{}-{}", tag, rand_hex(4)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn g(dir: &Path, args: &[&str]) -> String {
        let o = crate::util::hidden(&mut Command::new("git")).args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "core.autocrlf=false"]).args(args).current_dir(dir).output().unwrap();
        assert!(o.status.success(), "git {:?}: {}", args, String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).trim().to_string()
    }

    #[test]
    fn why_git_did_not_do_it() {
        let w = "warning: in the working copy of 'a.html', LF will be replaced by CRLF the next time Git touches it";
        assert_eq!(why_not(&format!("{}\n{}\nfatal: no such path\n", w, w)), "fatal: no such path");
        assert_eq!(why_not(w), w);
        assert!(nameless("Author identity unknown\n\n*** Please tell me who you are.\n") && !nameless("fatal: not a git repository"));
    }
    #[test]
    fn news_that_crosses_an_answer_is_not_lost() {
        let ev = |q: u64| json!({"ev": "log", "_q": q});
        let nums = |v: &Value| v["events"].as_array().unwrap().iter().map(|e| e["_q"].as_u64().unwrap()).collect::<Vec<_>>();
        // read while it was planning; the plan and its state came to the window first
        let early = json!({"state": "planning", "seq": 1, "plan": null, "events": [ev(1)]});
        let shown = json!({"state": "plan_ready", "seq": 5, "plan": {"steps": [1, 2, 3]}, "events": [ev(3), ev(4)]});
        let r = super::newer_chain(Some(&shown), early.clone());
        assert_eq!((str_of(&r, "state"), r["plan"]["steps"].as_array().map(|a| a.len()), nums(&r)), ("plan_ready", Some(3), vec![1, 3, 4]));
        // the usual way round: the answer is the newer one, and has all events already
        let full = json!({"state": "done", "seq": 9, "events": [ev(1), ev(3), ev(4), ev(8)]});
        let r = super::newer_chain(Some(&shown), full);
        assert_eq!((str_of(&r, "state"), nums(&r)), ("done", vec![1, 3, 4, 8]));
        // an answer without events keeps the ones that are shown; the first record of all has none
        let r = super::newer_chain(Some(&shown), json!({"state": "running", "seq": 6}));
        assert_eq!((str_of(&r, "state"), nums(&r)), ("running", vec![3, 4]));
        assert_eq!(super::newer_chain(None, json!({"seq": 0}))["events"], json!([]));
    }
    #[test]
    fn path_validation() {
        let (cwd, work) = (crate::os::placed(r"D:\x\orig"), crate::os::placed(r"D:\x\work"));
        let (cwd, work) = (Path::new(&cwd), Path::new(&work));
        assert!(validate_change(cwd, work, "M", "a/b.txt").is_ok());
        assert_eq!(validate_change(cwd, work, "M", "a/b.txt").unwrap().0, PathBuf::from(crate::os::placed(r"D:\x\orig\a\b.txt")));
        assert_eq!(validate_change(cwd, work, "R100", "a").unwrap_err(), "Cannot apply: unsupported change \"R100\" for a");
        for bad in ["", "../x", "a/../../x", "a\\b", "/etc/x", "C:x", "c:/x", ".git/config", "a/.GIT/x", "a//b", "./a", "a/b:c", "a/b*", "a/b?", "a/\u{1}b", "a/b|c", "a/<b>"] {
            let e = validate_change(cwd, work, "A", bad).unwrap_err();
            assert!(e.starts_with("Cannot apply: unsafe path in the change: "), "{bad} -> {e}");
        }
        assert!(same_text(b"a\r\nb", b"a\nb"));
        assert!(!same_text(b"a\nb", b"a\nc"));
    }

    #[test]
    fn apply_conflicts_and_success() {
        let cfg = Config::from_env();
        let base = tmp("apply");
        let orig = base.join("orig");
        let work = base.join("work");
        std::fs::create_dir_all(orig.join("sub")).unwrap();
        for (f, t) in [("keep.txt", "k\n"), ("mod.txt", "old\n"), ("del.txt", "bye\n"), ("sub/x.txt", "x\n")] {
            std::fs::write(orig.join(f), t).unwrap();
        }
        // work copy: a git repo made from the folder, then changed
        std::fs::create_dir_all(&work).unwrap();
        for f in ["keep.txt", "mod.txt", "del.txt", "sub/x.txt"] {
            std::fs::create_dir_all(work.join(f).parent().unwrap()).unwrap();
            std::fs::copy(orig.join(f), work.join(f)).unwrap();
        }
        g(&work, &["init", "-q"]);
        g(&work, &["add", "-A"]);
        g(&work, &["commit", "-q", "-m", "base"]);
        let root = g(&work, &["rev-parse", "HEAD"]);
        std::fs::write(work.join("mod.txt"), "new\n").unwrap();
        std::fs::remove_file(work.join("del.txt")).unwrap();
        std::fs::write(work.join("sub/added.txt"), "added\n").unwrap();
        g(&work, &["add", "-A"]);
        g(&work, &["commit", "-q", "-m", "change"]);
        let mut r = json!({"id": "c000000000001", "cwd": orig.to_string_lossy(), "state": "done", "applied": null,
            "result": {"ok": true, "work": work.to_string_lossy(), "root": root}});

        // a newer edit in the folder: refused, nothing written
        std::fs::write(orig.join("mod.txt"), "user edit\n").unwrap();
        std::fs::write(orig.join("sub/added.txt"), "other\n").unwrap();
        let e = chain_apply_record(&cfg, &mut r).unwrap_err();
        assert!(e.starts_with("Not applied: 2 files in your folder changed"), "{e}");
        assert!(e.contains("mod.txt (changed)") && e.contains("sub/added.txt (exists with other content)"), "{e}");
        assert!(orig.join("del.txt").exists());
        assert_eq!(std::fs::read_to_string(orig.join("mod.txt")).unwrap(), "user edit\n");

        // a missing file
        std::fs::write(orig.join("mod.txt"), "old\r\n").unwrap(); // CRLF counts as the same text
        std::fs::remove_file(orig.join("sub/added.txt")).unwrap();
        std::fs::remove_file(orig.join("mod.txt")).unwrap();
        let e = chain_apply_record(&cfg, &mut r).unwrap_err();
        assert!(e.contains("1 file in your folder") && e.contains("mod.txt (missing in the folder)"), "{e}");
        std::fs::write(orig.join("mod.txt"), "old\r\n").unwrap();

        // what is in the folder already counts: a file that is gone as it should be, and one that has its new words. Nothing is written there
        std::fs::remove_file(orig.join("del.txt")).unwrap();
        std::fs::write(orig.join("sub/added.txt"), "added\r\n").unwrap();
        let had = std::fs::metadata(orig.join("mod.txt")).unwrap().len();
        assert_eq!(had, 5);

        // clean: applied, once
        let a = chain_apply_record(&cfg, &mut r).unwrap();
        assert_eq!(a["files"].as_array().unwrap().len(), 3);
        assert_eq!(std::fs::read_to_string(orig.join("mod.txt")).unwrap(), "new\n");
        assert_eq!(std::fs::read_to_string(orig.join("sub/added.txt")).unwrap().trim(), "added");
        assert!(!orig.join("del.txt").exists());
        assert_eq!(std::fs::read_to_string(orig.join("keep.txt")).unwrap(), "k\n");
        assert!(!orig.join("mod.txt.qd-tmp").exists());
        assert!(chain_apply_record(&cfg, &mut r).unwrap_err().starts_with("This chain was already applied ("));

        // not done / work copy same as folder
        let mut r2 = json!({"cwd": orig.to_string_lossy(), "state": "failed", "applied": null, "result": null});
        assert_eq!(chain_apply_record(&cfg, &mut r2).unwrap_err(), "This chain has no finished result.");
        let mut r3 = json!({"cwd": work.to_string_lossy(), "state": "done", "applied": null, "result": {"ok": true, "work": work.to_string_lossy(), "root": root}});
        assert!(chain_apply_record(&cfg, &mut r3).unwrap_err().starts_with("The work copy is gone or is not a git work copy"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn step_names() {
        assert!(step_name_ok("s1-a.b_c"));
        assert!(!step_name_ok(".."));
        assert!(!step_name_ok("a/b"));
        assert!(!step_name_ok(""));
        let cfg = Config::load(&|_| None);
        let r = json!({"events": [{"ev": "work", "path": r"D:\w"}, {"ev": "step_try", "sessions": r"D:\elsewhere\s1"}]});
        assert_eq!(step_history(&cfg, &r, "s1").unwrap_err(), "that session folder is not inside the chain's work copy");
        assert_eq!(step_history(&cfg, &r, "s2").unwrap_err(), "no such session in this chain");
    }
}
