// `--live-test <out dir>`: phase 1 end to end with the REAL local models (not the stand-in). The window is driven the
// same way as --ui-test (injected clicks and keys on probed widgets); models are started only by Vabrik's own
// scheduler / card start code. A temp git repo with a tiny Python task is the project; the orchestrator (the Qwen4
// ISTA card) is asked to delegate the work to "coder" (Qwen4, write) and to ask "judge" (Glimmer 1.5, read only).
// Approvals are answered the way the owner would: edits (and reads) inside the project folder or the coder's own
// worktree are allowed, everything else is denied. Measurements (scheduler log, swap and load times, tok/s, tool use,
// llama-server process samples) go to <out dir>\live-report.json; screenshots to <out dir>\live-*.png.
// Not part of --selftest: it needs the GPU and takes minutes.
use super::uitest::probe_rect;
use super::App;
use crate::util::{exec_out, find_llmroot, hidden, kill_tree, now_ms, rand_hex, str_of, write_json, Config};
use eframe::egui::{self, Key, Modifiers, PointerButton};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const STUB: &str = "def slugify(s):\n    \"\"\"Return a URL slug: lower case, words joined by single hyphens, only a-z and 0-9 kept.\"\"\"\n    raise NotImplementedError\n";
const TESTS: &str = r#"from slug import slugify


def test_basic():
    assert slugify("Hello World") == "hello-world"


def test_punctuation():
    assert slugify("Hello, World!") == "hello-world"


def test_spaces():
    assert slugify("  many   spaces  here ") == "many-spaces-here"


def test_digits():
    assert slugify("Rust 2026 & Python 3") == "rust-2026-python-3"


if __name__ == "__main__":
    n = 0
    for name, f in list(globals().items()):
        if name.startswith("test_") and callable(f):
            f()
            n += 1
    print(f"{n} passed")
"#;
const README: &str = "# slug\n\nTask: implement `slugify(s)` in `slug.py` so that `python test_slug.py` passes (4 tests).\n";
const PROMPT: &str = "This project has a stub `slugify(s)` in slug.py and its tests in test_slug.py (see README.md). Do not write the code yourself: delegate implementing slugify to the coder role, then ask the judge role whether the coder's change is right. Tell me the judge's verdict.";

#[derive(Default)]
pub struct LtResults {
    pub checks: Vec<(bool, String, String)>,
    pub pids: Vec<u32>,
    pub report: Value,
}

pub struct LiveTest {
    out: PathBuf,
    proj: PathBuf,
    state: PathBuf,
    results: Arc<Mutex<LtResults>>,
    stage: u32,
    t0: u64,
    frames: u32,
    shot: Option<Arc<Mutex<Option<Result<(), String>>>>>,
    qwen: String,
    glimmer: String,
    pid: String,
    sid: String,
    coder: String,
    t_start: u64,
    t_prompt: u64,
    t_turn_end: u64,
    deadline: u64,
    saw_stream: bool,
    quiet_since: u64,
    shot_working: bool,
    decided: HashSet<String>,
    approvals: Vec<Value>,
    events: Vec<Value>,
    git_before: Value,
    tests: Value,
    /// `--live-test2`: the features built since this test (livetest2.rs)
    pub v2: Option<Box<livetest2::Lt2>>,
}

#[path = "livetest2.rs"]
pub mod livetest2;

impl LiveTest {
    pub fn blank(out: &Path, proj: &Path, state: &Path, results: Arc<Mutex<LtResults>>) -> LiveTest {
        LiveTest {
            out: out.to_path_buf(),
            proj: proj.to_path_buf(),
            state: state.to_path_buf(),
            results,
            stage: 0,
            t0: now_ms(),
            frames: 0,
            shot: None,
            qwen: String::new(),
            glimmer: String::new(),
            pid: String::new(),
            sid: String::new(),
            coder: String::new(),
            t_start: now_ms(),
            t_prompt: 0,
            t_turn_end: 0,
            deadline: 0,
            saw_stream: false,
            quiet_since: 0,
            shot_working: false,
            decided: HashSet::new(),
            approvals: vec![],
            events: vec![],
            git_before: Value::Null,
            tests: Value::Null,
            v2: None,
        }
    }
    /// every backend event worth measuring, with a wall-clock time
    pub fn record(&mut self, ev: &Value) {
        let t = str_of(ev, "t");
        if ["msg_end", "tool_start", "tool_end", "notice", "sched", "model", "ctx"].contains(&t) {
            let mut v = ev.clone();
            if t == "model" {
                v = json!({"t": "model", "phase": ev["phase"], "cardId": ev["cardId"], "pid": ev["pid"], "loadSeconds": ev["loadSeconds"], "tps": ev["tps"], "vramMiB": ev["vramMiB"]});
                if self.events.iter().rev().find(|e| e["t"] == json!("model")).map(|e| e["phase"] == v["phase"] && e["cardId"] == v["cardId"] && e["pid"] == v["pid"]).unwrap_or(false) {
                    return;
                }
            }
            if t == "tool_end" {
                let txt: String = str_of(ev, "text").chars().take(600).collect();
                v["text"] = json!(txt);
            }
            v["at"] = json!(now_ms());
            if self.events.len() < 20000 {
                self.events.push(v);
            }
        }
    }
}

fn norm(p: &str) -> String {
    p.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}
fn under(p: &str, root: &Path) -> bool {
    let (p, r) = (norm(p), norm(&root.to_string_lossy()));
    p == r || p.starts_with(&(r + "\\"))
}

/// the owner's answer: edits (and reads) inside the project folder or this project's worktrees, nothing else
fn decide(p: &Value, proj: &Path, wt_root: &Path) -> (bool, String) {
    let tool = str_of(p, "tool");
    let cwd = str_of(p, "cwd");
    let inside_root = under(cwd, proj) || under(cwd, wt_root);
    let raw = p["input"]["path"].as_str().or(p["input"]["file_path"].as_str()).unwrap_or("");
    let target = if raw.is_empty() { cwd.to_string() } else if Path::new(raw).is_absolute() { raw.to_string() } else { Path::new(cwd).join(raw).to_string_lossy().into_owned() };
    let target_ok = under(&target, proj) || under(&target, wt_root);
    match tool {
        "write" | "edit" if inside_root && target_ok => (true, format!("edit inside the project: {}", target)),
        "read" | "grep" | "find" | "ls" if target_ok => (true, format!("read inside the project: {}", target)),
        _ => (false, format!("{} not allowed by the owner's rule (edits inside the project folder only)", tool)),
    }
}

fn git_cmd(cfg: &Config, dir: &Path, args: &[&str]) {
    let _ = crate::chain::git(cfg, args, dir);
}

/// count llama-server.exe processes (any owner)
fn llama_pids() -> Vec<u32> {
    exec_out("tasklist", &["/FI", "IMAGENAME eq llama-server.exe", "/FO", "CSV", "/NH"], 20000)
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('"'))
        .filter_map(|l| l.split("\",\"").nth(1).and_then(|p| p.trim_matches('"').parse::<u32>().ok()))
        .collect()
}

pub fn run(out: &Path) -> i32 {
    crate::updates::HOLD.store(true, Ordering::Relaxed);
    let before = llama_pids();
    if !before.is_empty() {
        println!("FAIL a llama-server is already running ({:?}); the live test needs the card free", before);
        return 1;
    }
    let base = std::env::temp_dir().join(format!("vabrik-live-{}", rand_hex(4)));
    let proj = base.join("slugproj");
    let _ = std::fs::create_dir_all(&proj);
    let _ = std::fs::create_dir_all(out);
    let state = base.join("state");
    let get = |k: &str| -> Option<String> {
        match k {
            "QD_SESSIONS" => Some(base.join("sessions").to_string_lossy().into()),
            "QD_STATE" => Some(state.to_string_lossy().into()),
            "QD_WORKSPACE" => Some(base.join("default-ws").to_string_lossy().into()),
            "QD_SUB_TIMEOUT_MS" => Some((30 * 60 * 1000).to_string()),
            "QD_SCHED_TIMEOUT_MS" => Some((15 * 60 * 1000).to_string()),
            // real cards, real Pi agent folder, real qwen-mode flag and llama-server guard: the defaults
            _ => std::env::var(k).ok(),
        }
    };
    let cfg = Config::load(&get);
    std::fs::write(proj.join("slug.py"), STUB).ok();
    std::fs::write(proj.join("test_slug.py"), TESTS).ok();
    std::fs::write(proj.join("README.md"), README).ok();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.name", "Owner Test"],
        vec!["config", "user.email", "owner@example.invalid"],
        vec!["add", "-A"],
        vec!["commit", "-q", "-m", "slug task"],
    ] {
        git_cmd(&cfg, &proj, &args);
    }
    println!("live test folder: {}", base.display());

    // llama-server sampler: every 500 ms, the set of running server processes
    let stop = Arc::new(AtomicBool::new(false));
    let samples: Arc<Mutex<Vec<(u64, Vec<u32>)>>> = Arc::new(Mutex::new(vec![]));
    let (st2, sa2) = (stop.clone(), samples.clone());
    let sampler = std::thread::spawn(move || {
        while !st2.load(Ordering::SeqCst) {
            let p = llama_pids();
            sa2.lock().unwrap().push((now_ms(), p));
            std::thread::sleep(Duration::from_millis(500));
        }
    });

    let results = Arc::new(Mutex::new(LtResults::default()));
    let lt = LiveTest::blank(out, &proj, &state, results.clone());
    let code = super::run_live(cfg, lt);
    stop.store(true, Ordering::SeqCst);
    let _ = sampler.join();

    let mut res = results.lock().unwrap();
    // every process Vabrik started is gone (Pi children, llama-servers)
    std::thread::sleep(Duration::from_millis(1500));
    let mut left = vec![];
    for &p in &res.pids {
        if exec_out("tasklist", &["/FI", &format!("PID eq {}", p), "/FO", "CSV", "/NH"], 20000).contains(&format!("\"{}\"", p)) {
            kill_tree(p);
            left.push(p);
        }
    }
    std::thread::sleep(Duration::from_millis(1000));
    let after = llama_pids();
    let s = samples.lock().unwrap().clone();
    let max_at_once = s.iter().map(|(_, p)| p.len()).max().unwrap_or(0);
    let distinct: Vec<u32> = {
        let mut d: Vec<u32> = s.iter().flat_map(|(_, p)| p.clone()).collect();
        d.sort();
        d.dedup();
        d
    };
    let mut checks = std::mem::take(&mut res.checks);
    let mut add = |ok: bool, name: &str, d: String| {
        println!("{} {}{}", if ok { "PASS" } else { "FAIL" }, name, if ok || d.is_empty() { String::new() } else { format!(" :: {}", d) });
        checks.push((ok, name.to_string(), d));
    };
    add(code == 0, "window closed normally", code.to_string());
    add(max_at_once <= 1 && !s.is_empty(), &format!("never two llama-servers at once ({} samples, at most {} at a time, {} distinct)", s.len(), max_at_once, distinct.len()), format!("{:?}", distinct));
    add(left.is_empty(), &format!("every process Vabrik started is gone at the end ({} PIDs)", res.pids.len()), format!("had to kill {:?}", left));
    add(after.is_empty(), "no llama-server.exe running at the end", format!("{:?}", after));
    let mut report = std::mem::take(&mut res.report);
    report["sampler"] = json!({"samples": s.len(), "maxAtOnce": max_at_once, "distinctPids": distinct,
        "timeline": s.iter().enumerate().filter(|(i, x)| *i == 0 || s[*i - 1].1 != x.1).map(|(_, x)| json!({"at": x.0, "pids": x.1})).collect::<Vec<_>>()});
    report["checks"] = json!(checks.iter().map(|(ok, n, d)| json!({"ok": ok, "name": n, "detail": d})).collect::<Vec<_>>());
    let _ = write_json(&out.join("live-report.json"), &report);
    let fails = checks.iter().filter(|c| !c.0).count();
    println!("report: {}", out.join("live-report.json").display());
    if fails == 0 {
        println!("ALL PASS ({} checks)", checks.len());
        0
    } else {
        println!("{} check(s) FAILED, {} passed", fails, checks.len() - fails);
        1
    }
}

impl App {
    fn lt(&mut self) -> &mut LiveTest {
        self.lt.as_mut().unwrap()
    }
    fn lt_check(&mut self, name: &str, ok: bool, detail: String) {
        println!("{} {}{}", if ok { "PASS" } else { "FAIL" }, name, if ok || detail.is_empty() { String::new() } else { format!(" :: {}", detail) });
        self.lt().results.lock().unwrap().checks.push((ok, name.to_string(), detail));
    }
    fn lt_shoot(&mut self, name: &str) {
        let file = self.lt().out.join(name);
        let slot = Arc::new(Mutex::new(None));
        let s2 = slot.clone();
        let c2 = self.ctx.clone();
        self.ctx.request_screenshot(move |img| {
            *s2.lock().unwrap() = Some(super::save_png(&file, &img));
            c2.request_repaint();
        });
        println!("screenshot {}", name);
        self.lt().shot = Some(slot);
    }
    fn lt_proj(&self) -> Value {
        let pid = &self.lt.as_ref().unwrap().pid;
        self.be.project_get(pid).unwrap_or(json!({}))
    }

    /// answer open approval cards anywhere (orchestrator or sub-agents) by the owner's rule
    fn lt_approvals(&mut self) {
        let pend: Vec<(String, String, Value)> = {
            let c = self.be.lock();
            c.lives.values().flat_map(|l| l.pending.iter().map(move |(r, p)| (l.id.clone().unwrap_or_default(), r.clone(), p.clone()))).collect()
        };
        for (sid, req, p) in pend {
            if self.lt().decided.contains(&req) {
                continue;
            }
            let (proj, wt) = {
                let lt = self.lt();
                (lt.proj.clone(), lt.state.join("worktrees").join(&lt.pid))
            };
            let (allow, why) = decide(&p, &proj, &wt);
            println!("approval {} {} -> {} ({})", str_of(&p, "tool"), sid.chars().take(13).collect::<String>(), if allow { "allow" } else { "deny" }, why);
            let lt = self.lt();
            lt.decided.insert(req.clone());
            lt.approvals.push(json!({"at": now_ms(), "sid": sid, "tool": p["tool"], "input": p["input"].to_string().chars().take(300).collect::<String>(), "cwd": p["cwd"], "warn": p["warn"], "allow": allow, "why": why}));
            let be = self.be.clone();
            std::thread::spawn(move || {
                let _ = be.session_approval(&sid, &req, allow);
            });
        }
    }

    pub(super) fn lt_tick(&mut self, ctx: &egui::Context) {
        if self.lt().v2.is_some() {
            return self.lt2_tick(ctx);
        }
        ctx.request_repaint_after(Duration::from_millis(50));
        if !self.inject.is_empty() {
            return;
        }
        if self.lt().stage >= 1 {
            self.lt_approvals();
        }
        if let Some(slot) = self.lt().shot.clone() {
            let r = slot.lock().unwrap().take();
            match r {
                None => return,
                Some(r) => {
                    self.lt_check("screenshot written", r.is_ok(), format!("{:?}", r.err()));
                    self.lt().shot = None;
                }
            }
        }
        let now = now_ms();
        let (stage, el) = {
            let lt = self.lt();
            lt.frames += 1;
            (lt.stage, (now - lt.t0) as f64 / 1000.0)
        };
        macro_rules! next {
            () => {{
                let lt = self.lt();
                lt.stage += 1;
                lt.t0 = now;
                lt.frames = 0;
            }};
            ($s:expr) => {{
                let lt = self.lt();
                lt.stage = $s;
                lt.t0 = now;
                lt.frames = 0;
            }};
        }
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr, $skip:expr) => {{
                if !$cond {
                    if el > $secs as f64 {
                        self.lt_check($name, false, format!("timed out after {} s at stage {}", $secs, stage));
                        next!($skip);
                    }
                    return;
                }
            }};
        }
        let frames = self.lt().frames;
        const VERIFY: u32 = 20;
        const STOP: u32 = 40;
        const END: u32 = 99;
        match stage {
            0 => {
                wait!(self.hello && !self.cards.is_empty(), 30.0, "window loaded the real cards", END);
                let valid: Vec<String> = self.cards.iter().filter(|c| c["valid"] == json!(true)).map(|c| str_of(c, "id").to_string()).collect();
                let pick = |pref: &str, part: &str| -> String {
                    valid.iter().find(|c| *c == pref).or_else(|| valid.iter().find(|c| c.contains(part))).cloned().unwrap_or_default()
                };
                let (mut q, mut g) = (pick("ista-131k", "ista"), pick("glimmer15-131k", "glimmer"));
                if q.is_empty() {
                    // another PC, or a folder just set up: the first model works, another one judges
                    q = if g.is_empty() { valid.first().cloned().unwrap_or_default() } else { g.clone() };
                    g = valid.iter().find(|c| **c != q).cloned().unwrap_or_else(|| q.clone());
                }
                let ok = !q.is_empty() && !g.is_empty();
                self.lt_check(&format!("real cards from Vabrik's list: orchestrator/coder = {}, judge = {}", q, g), ok, format!("{:?}", valid));
                let can = self.model["canStart"] == json!(true) && self.model["phase"] != json!("ready");
                self.lt_check("model card free (qwen-mode on, no other server)", can, self.model.to_string());
                if !ok || !can {
                    next!(END);
                    return;
                }
                let proj = self.lt().proj.to_string_lossy().into_owned();
                let made = self.be.project_create("Live test (slugify)", &proj, &json!({"provider": "local", "id": q}), Some(&json!({"mode": "local-only"})));
                let pid = made.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
                let roster = vec![
                    json!({"name": "coder", "model": {"provider": "local", "id": q}, "maxCopies": 1, "permission": "write", "job": "implements code changes in the project's files"}),
                    json!({"name": "judge", "model": {"provider": "local", "id": g}, "maxCopies": 1, "permission": "read", "job": "reviews a change and says whether it is right"}),
                ];
                let ro = if pid.is_empty() { Err("no project".to_string()) } else { self.be.project_set_roster(&pid, &roster) };
                self.lt_check("project created with orchestrator + coder (write) + judge (read)", ro.is_ok(), format!("{:?} / {:?}", made.as_ref().err(), ro.as_ref().err()));
                if ro.is_err() {
                    next!(END);
                    return;
                }
                let gb = self.be.project_git(&pid).unwrap_or(Value::Null);
                let lt = self.lt();
                lt.qwen = q;
                lt.glimmer = g;
                lt.pid = pid;
                lt.git_before = gb;
                next!();
            }
            1 => {
                let k = format!("proj:{}", self.lt().pid);
                wait!(self.ut_click(&k, PointerButton::Primary), 10.0, "project row in the sidebar", END);
                next!();
            }
            2 => {
                let pid = self.lt().pid.clone();
                wait!(self.cur.as_deref() == Some(pid.as_str()) && self.ut_click("tab:team", PointerButton::Primary), 10.0, "project page opens (Team tab)", END);
                next!();
            }
            3 => {
                if frames < 20 {
                    return;
                }
                self.lt_shoot("live-team.png");
                next!();
            }
            4 => {
                wait!(self.ut_click("msgbox", PointerButton::Primary), 10.0, "message box on the project page", END);
                self.ut_text(PROMPT);
                self.ut_key(Key::Enter, Modifiers::NONE);
                let lt = self.lt();
                lt.t_prompt = now;
                lt.deadline = now + 80 * 60 * 1000;
                next!();
            }
            5 => {
                let p = self.lt_proj();
                let sid = p["sessions"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()).unwrap_or("").to_string();
                wait!(!sid.is_empty(), 60.0, "message on the project starts an orchestrator session", STOP);
                self.lt_check("message on the project starts an orchestrator session", true, String::new());
                self.lt().sid = sid;
                next!();
            }
            6 => {
                // the orchestrator works: approvals are answered above; finish when its turn settled and no sub-agent runs
                let sid = self.lt().sid.clone();
                let (streaming, alive) = {
                    let c = self.be.lock();
                    match c.by_sid.get(&sid).and_then(|l| c.lives.get(l)) {
                        Some(l) => (l.streaming || !l.odtool.is_empty(), true),
                        None => (false, false),
                    }
                };
                if streaming {
                    self.lt().saw_stream = true;
                }
                let p = self.lt_proj();
                let subs = p["subs"].as_array().cloned().unwrap_or_default();
                let active = subs.iter().any(|s| matches!(str_of(s, "status"), "queued" | "working" | "waiting"));
                // a picture of the session with a sub-agent at work (once, while the session is open)
                if !self.lt().shot_working && subs.iter().any(|s| str_of(s, "status") == "working") && self.cur.as_deref() == Some(sid.as_str()) && probe_rect(&format!("sub:{}", str_of(subs.iter().find(|s| str_of(s, "status") == "working").unwrap(), "id"))).is_some() {
                    self.lt().shot_working = true;
                    self.lt_shoot("live-session-working.png");
                    return;
                }
                if self.lt().saw_stream && !streaming && !active {
                    if self.lt().quiet_since == 0 {
                        self.lt().quiet_since = now;
                    }
                    if now - self.lt().quiet_since > 3000 {
                        let lt = self.lt();
                        lt.t_turn_end = now;
                        self.lt_check("orchestrator turn finished", alive, String::new());
                        next!(VERIFY);
                    }
                    return;
                }
                self.lt().quiet_since = 0;
                if now > self.lt().deadline {
                    self.lt_check("orchestrator finished within the time box (80 min)", false, "aborted".into());
                    let be = self.be.clone();
                    std::thread::spawn(move || {
                        let _ = be.session_abort(&sid);
                    });
                    self.lt().t_turn_end = now;
                    next!(VERIFY);
                }
            }
            VERIFY => {
                let sid = self.lt().sid.clone();
                let k = format!("row:{}", sid);
                if self.cur.as_deref() != Some(sid.as_str()) {
                    wait!(self.ut_click(&k, PointerButton::Primary), 10.0, "orchestrator session row", 22);
                }
                next!();
            }
            21 => {
                if frames < 25 {
                    return;
                }
                let p = self.lt_proj();
                let subs = p["subs"].as_array().cloned().unwrap_or_default();
                let rows: Vec<String> = subs.iter().map(|s| str_of(s, "id").to_string()).filter(|id| probe_rect(&format!("sub:{}", id)).is_some()).collect();
                self.lt_check(&format!("sub-agent rows appear under the session ({} of {} sub-agents shown)", rows.len(), subs.len()), !subs.is_empty() && rows.len() == subs.len(), String::new());
                self.lt_shoot("live-session.png");
                next!();
            }
            22 => {
                let p = self.lt_proj();
                let coder = p["subs"].as_array().cloned().unwrap_or_default().into_iter().rev().find(|s| str_of(s, "role") == "coder" && str_of(s, "status") == "done" && s["worktree"].is_object());
                let Some(c) = coder else {
                    self.lt_check("coder finished with its work on its own branch", false, format!("subs: {}", p["subs"]));
                    next!(30);
                    return;
                };
                let id = str_of(&c, "id").to_string();
                self.lt_check(&format!("coder finished with its work on its own branch ({})", str_of(&c["worktree"], "branch")), true, String::new());
                self.lt().coder = id.clone();
                wait!(self.ut_click(&format!("sub:{}", id), PointerButton::Primary), 10.0, "coder's sub-agent row", 30);
                next!();
            }
            23 => {
                let id = self.lt().coder.clone();
                let diff = self.pj.diffs.get(&id).and_then(|d| d.as_ref()).and_then(|d| d.as_ref().ok()).map(|v| str_of(v, "diff").to_string());
                if diff.is_some() && probe_rect("subapply").is_none() && frames % 10 == 0 {
                    // the Apply button sits under the report and the diff: scroll to it as the owner would
                    self.scroll_probe = Some("subapply".into());
                }
                wait!(diff.is_some() && probe_rect("subapply").is_some(), 30.0, "coder's page shows the diff and Apply", 30);
                if frames < 25 {
                    return;
                }
                let d = diff.unwrap();
                self.lt_check("coder's page shows a diff of slug.py and Apply", d.contains("slug.py") && d.contains("def slugify"), d.chars().take(300).collect());
                self.lt_shoot("live-coder-diff.png");
                next!();
            }
            24 => {
                // a judge that rejected the work locks Apply: that is what must happen then, and nothing may reach the folder
                let id = self.lt().coder.clone();
                let locked = self.be.projects_list().into_iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).any(|s| s["id"] == json!(id) && s["rejected"].to_string().to_lowercase().contains("true"));
                if locked {
                    self.ut_click("subapply", PointerButton::Primary);
                    let same = std::fs::read_to_string(self.lt().proj.join("slug.py")).unwrap_or_default() == STUB;
                    self.lt_check("the judge rejected the work: Apply is locked and the folder is unchanged", same, String::new());
                    next!(30);
                    return;
                }
                self.ut_click("subapply", PointerButton::Primary);
                next!();
            }
            25 => {
                let f = self.lt().proj.join("slug.py");
                let now_text = std::fs::read_to_string(&f).unwrap_or_default();
                wait!(now_text != STUB && !now_text.is_empty(), 20.0, "Apply writes the coder's slug.py into the folder", 30);
                self.lt_check("Apply writes the coder's slug.py into the folder", true, String::new());
                // the tests, with the bundled python
                let py = find_llmroot().join(crate::os::rel(r"runtime\python\python.exe"));
                let proj = self.lt().proj.clone();
                let mut cmd = Command::new(&py);
                cmd.args(["-X", "utf8", "test_slug.py"]).current_dir(&proj).stdin(Stdio::null());
                hidden(&mut cmd);
                let o = cmd.output();
                let (code, outp) = match &o {
                    Ok(o) => (o.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))),
                    Err(e) => (-1, e.to_string()),
                };
                let tail: String = outp.chars().rev().take(800).collect::<String>().chars().rev().collect();
                self.lt_check("tests pass after Apply (bundled python, 4 asserts)", code == 0 && outp.contains("4 passed"), tail.clone());
                self.lt().tests = json!({"code": code, "output": tail, "slug.py": now_text});
                next!(30);
            }
            30 => {
                let k = format!("proj:{}", self.lt().pid);
                wait!(self.ut_click(&k, PointerButton::Primary), 10.0, "project row", 34);
                next!();
            }
            31 => {
                let pid = self.lt().pid.clone();
                wait!(self.cur.as_deref() == Some(pid.as_str()) && self.ut_click("tab:files", PointerButton::Primary), 10.0, "Created files tab", 34);
                next!();
            }
            32 => {
                let p = self.lt_proj();
                let has = p["files"].as_array().map(|a| a.iter().any(|f| f["path"] == json!("slug.py"))).unwrap_or(false);
                wait!(has && probe_rect("file:0:open").is_some(), 15.0, "created-files list shows slug.py", 34);
                if frames < 25 {
                    return;
                }
                let rows: Vec<String> = p["files"].as_array().cloned().unwrap_or_default().iter().map(|f| format!("{} ({}, {}, {})", str_of(f, "path"), str_of(f, "role"), str_of(f, "where"), str_of(f, "change"))).collect();
                self.lt_check(&format!("created-files list shows slug.py: {}", rows.join("; ")), true, String::new());
                self.lt_shoot("live-files.png");
                next!();
            }
            33 => {
                let pid = self.lt().pid.clone();
                let g = self.pj.git.get(&pid).and_then(|g| g.as_ref()).and_then(|g| g.as_ref().ok()).cloned();
                let before = self.lt().git_before["changed"].as_u64().unwrap_or(99);
                let ok = g.as_ref().map(|g| g["changed"].as_u64().unwrap_or(0) >= 1 && g["branch"] == json!("main")).unwrap_or(false);
                if !ok {
                    if el > 15.0 {
                        self.lt_check("git header updates (changed files after Apply)", false, format!("before {} after {:?}", before, g));
                        next!();
                    }
                    if frames % 40 == 0 {
                        self.load_git(&pid);
                    }
                    return;
                }
                self.lt_check(&format!("git header updates: {} changed file(s) after Apply (was {})", g.unwrap()["changed"], before), before == 0, String::new());
                next!();
            }
            34 => {
                // the judge on Glimmer and the scheduler's swaps
                let (q, gl) = (self.lt().qwen.clone(), self.lt().glimmer.clone());
                let p = self.lt_proj();
                let subs = p["subs"].as_array().cloned().unwrap_or_default();
                let judge = subs.iter().find(|s| str_of(s, "role") == "judge");
                let jok = judge.map(|s| s["model"]["id"] == json!(gl) && str_of(s, "status") == "done").unwrap_or(false);
                self.lt_check("judge ran on Glimmer and finished", jok, judge.map(|s| format!("{} {} {}", s["model"], str_of(s, "status"), str_of(s, "error"))).unwrap_or("no judge sub-agent".into()));
                let log = self.be.sched_log();
                let starts: Vec<String> = log.iter().filter(|e| e["ev"] == json!("start")).map(|e| str_of(e, "card").to_string()).collect();
                let swap_to_g = starts.windows(2).any(|w| w[0] == q && w[1] == gl) && log.iter().any(|e| e["ev"] == json!("stopped") && e["card"] == json!(q));
                self.lt_check(&format!("scheduler swapped Qwen -> Glimmer (starts: {})", starts.join(" -> ")), swap_to_g, String::new());
                let back = starts.windows(2).any(|w| w[0] == gl && w[1] == q);
                let orch_after = self.orch_continued_after_judge();
                if orch_after {
                    self.lt_check("scheduler swapped back Glimmer -> Qwen for the orchestrator", back, String::new());
                }
                next!(STOP);
            }
            STOP => {
                // stop the model through Vabrik's own stop path and wait for the process to go
                let be = self.be.clone();
                std::thread::spawn(move || {
                    be.stop_model();
                });
                next!();
            }
            41 => {
                let gone = {
                    let c = self.be.lock();
                    c.model.pid.is_none()
                };
                wait!(gone, 70.0, "model server stopped by Vabrik", 42);
                self.lt_check("model server stopped by Vabrik's stop path", true, String::new());
                next!();
            }
            42 => {
                self.lt_finish();
                next!(END);
            }
            END => {
                if self.lt().results.lock().unwrap().report.is_null() {
                    self.lt_finish();
                }
                let mut pids: Vec<u32> = self.be.lock().lives.values().map(|l| l.pid).collect();
                pids.extend(self.be.spawned_pids());
                self.lt().results.lock().unwrap().pids.extend(pids);
                self.lt().stage = END + 1;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    /// did the orchestrator get a turn's worth of model time after the judge ended (needs the Qwen card back)
    fn orch_continued_after_judge(&mut self) -> bool {
        let p = self.lt_proj();
        let jend = p["subs"].as_array().and_then(|a| a.iter().filter(|s| str_of(s, "role") == "judge").filter_map(|s| s["ended"].as_u64()).max()).unwrap_or(u64::MAX);
        let sid = self.lt().sid.clone();
        self.lt().events.iter().any(|e| e["t"] == json!("msg_end") && e["sid"] == json!(sid) && e["at"].as_u64().unwrap_or(0) > jend)
    }

    /// measurements into the report
    fn lt_finish(&mut self) {
        let p = self.lt_proj();
        let log = self.be.sched_log();
        let lt = self.lt.as_ref().unwrap();
        let subs = p["subs"].as_array().cloned().unwrap_or_default();
        let mut role_of: HashMap<String, String> = HashMap::new();
        role_of.insert(lt.sid.clone(), "orchestrator".into());
        for s in &subs {
            if let Some(sid) = s["sid"].as_str() {
                role_of.insert(sid.to_string(), format!("{} ({})", str_of(s, "role"), str_of(s, "kind")));
            }
        }
        // model loads and swaps from the scheduler log
        let mut loads = vec![];
        for (i, e) in log.iter().enumerate() {
            if e["ev"] == json!("start") {
                let card = str_of(e, "card");
                let t_start = e["t"].as_u64().unwrap_or(0);
                let ready = log[i..].iter().find(|x| x["ev"] == json!("ready") && x["card"] == json!(card)).and_then(|x| x["t"].as_u64());
                let stopped = log[..i].iter().rev().find(|x| x["ev"] == json!("stopped")).filter(|_| i > 0 && log[i - 1]["ev"] == json!("stopped"));
                let release = stopped.and_then(|st| {
                    let k = log.iter().position(|x| std::ptr::eq(x, st)).unwrap_or(0);
                    log[..k].iter().rev().find(|x| x["ev"] == json!("release")).and_then(|x| x["t"].as_u64())
                });
                loads.push(json!({"card": card, "loadSeconds": ready.map(|r| (r - t_start) as f64 / 1000.0),
                    "stopSeconds": stopped.and_then(|s| s["t"].as_u64()).and_then(|s| release.map(|r| (s.saturating_sub(r)) as f64 / 1000.0)),
                    "swapSeconds": release.and_then(|r| ready.map(|x| (x - r) as f64 / 1000.0)),
                    "from": stopped.map(|s| s["card"].clone())}));
            }
        }
        // tokens/s and tokens per role
        let mut per: HashMap<String, (usize, f64, u64, f64)> = HashMap::new();
        let mut msgs = vec![];
        for e in lt.events.iter().filter(|e| e["t"] == json!("msg_end")) {
            let role = role_of.get(str_of(e, "sid")).cloned().unwrap_or_else(|| format!("? {}", str_of(e, "sid")));
            let tps = e["tps"].as_f64().unwrap_or(0.0);
            let outt = e["usage"]["output"].as_u64().unwrap_or(0);
            let x = per.entry(role.clone()).or_insert((0, 0.0, 0, 0.0));
            x.0 += 1;
            x.2 += outt;
            if tps > 0.0 {
                x.1 += tps * outt as f64;
                x.3 += outt as f64;
            }
            msgs.push(json!({"at": e["at"], "role": role, "tps": e["tps"], "stop": e["stopReason"], "usage": e["usage"]}));
        }
        let per_role: Vec<Value> = per.iter().map(|(r, x)| json!({"role": r, "messages": x.0, "outputTokens": x.2, "tpsWeighted": if x.3 > 0.0 { Some(x.1 / x.3) } else { None }})).collect();
        let orch_tools: Vec<Value> = lt.events.iter().filter(|e| e["t"] == json!("tool_start") && e["sid"] == json!(lt.sid)).map(|e| json!({"at": e["at"], "name": e["name"], "args": e["args"].to_string().chars().take(400).collect::<String>()})).collect();
        let sub_tools: Vec<Value> = lt.events.iter().filter(|e| e["t"] == json!("tool_start") && e["sid"] != json!(lt.sid)).map(|e| json!({"at": e["at"], "role": role_of.get(str_of(e, "sid")), "name": e["name"]})).collect();
        let names: Vec<String> = orch_tools.iter().map(|t| str_of(t, "name").to_string()).collect();
        let used_delegate = orch_tools.iter().any(|t| t["name"] == json!("delegate") && str_of(t, "args").contains("coder"));
        let used_ask = orch_tools.iter().any(|t| (t["name"] == json!("ask") || t["name"] == json!("delegate")) && str_of(t, "args").contains("judge"));
        let did_itself = orch_tools.iter().any(|t| matches!(str_of(t, "name"), "write" | "edit"));
        let steps: Vec<Value> = subs.iter().map(|s| json!({"role": s["role"], "kind": s["kind"], "model": s["modelLabel"], "status": s["status"], "error": s["error"],
            "queuedToStartSeconds": s["started"].as_u64().and_then(|st| s["created"].as_u64().map(|c| (st.saturating_sub(c)) as f64 / 1000.0)),
            "runSeconds": s["ended"].as_u64().and_then(|e| s["started"].as_u64().map(|st| (e.saturating_sub(st)) as f64 / 1000.0)),
            "changed": s["changed"], "worktree": s["worktree"], "task": str_of(s, "task").chars().take(600).collect::<String>(),
            "report": str_of(s, "report").chars().take(1500).collect::<String>()})).collect();
        let last_text: String = self.convs.get(&lt.sid).map(|c| {
            let mut s = String::new();
            if let Some(it) = c.items.iter().rev().find(|i| matches!(i.kind, super::convo::Kind::Asst(_))) {
                if let super::convo::Kind::Asst(parts) = &it.kind {
                    for p in parts {
                        if let super::convo::Part::Text { text, .. } = p {
                            s.push_str(text);
                        }
                    }
                }
            }
            s
        }).unwrap_or_default();
        let report = json!({
            "when": crate::util::now_ms(), "folder": lt.proj.to_string_lossy(), "cards": {"orchestrator": lt.qwen, "coder": lt.qwen, "judge": lt.glimmer},
            "prompt": PROMPT,
            "times": {"promptToTurnEndSeconds": if lt.t_turn_end > lt.t_prompt && lt.t_prompt > 0 { Some((lt.t_turn_end - lt.t_prompt) as f64 / 1000.0) } else { None },
                "wholeRunSeconds": (now_ms() - lt.t_start) as f64 / 1000.0},
            "loads": loads, "steps": steps, "perRole": per_role, "messages": msgs,
            "orchestrator": {"toolCalls": orch_tools, "toolNames": names, "usedDelegateForCoder": used_delegate, "usedAskForJudge": used_ask, "editedFilesItself": did_itself,
                "finalText": last_text.chars().take(3000).collect::<String>()},
            "subTools": sub_tools, "approvals": lt.approvals, "tests": lt.tests, "schedLog": log,
            "events": lt.events.iter().filter(|e| e["t"] == json!("model") || e["t"] == json!("notice")).cloned().collect::<Vec<_>>(),
        });
        println!("orchestrator tools: {:?}; delegate->coder {} ask->judge {} edited itself {}", names, used_delegate, used_ask, did_itself);
        for l in &loads {
            println!("load {}", l);
        }
        for r in &per_role {
            println!("role {}", r);
        }
        self.lt().results.lock().unwrap().report = report;
    }
}
