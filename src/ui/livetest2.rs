// `--live-test2 <out dir>`: the features built since the first live test, end to end with the REAL local models (ISTA
// executor + Glimmer judge; no cloud model). The parent process makes a throwaway git project under
// D:\Vabrik\tmp-local-live\, samples llama-server processes for the whole run, and starts Vabrik twice as child processes
// on the same state folder ("close and reopen"):
//   phase 1  the local architect (ISTA) gets two coding tasks with a test command. It adds board tasks, orders hidden
//            checks (checker "judge" on Glimmer, a different model than the coder), delegates to "coder" (ISTA). The
//            default worktree rule is removed, so the coder's first edit shows the three-button card: the owner's click on
//            "Always allow for this project" makes a rule, and later edits are allowed by it (logged). A hidden check the
//            coder was not told about fails; the coder hears only the count (and the architect's hint). Mid-way through
//            task B's coder (its worktree dirty), the window is closed.
//   phase 2  reopen: the coder restarts from its branch tip, the half-written files are kept as a patch and never applied.
//            The architect asks the judge for a review while the restarted coder runs; a second architect chat asks for
//            the board while a Glimmer request waits (the batching case); then run_tests and the sign-off gate; the merge
//            queue items are applied in order with the Queue tab's Apply (owner click); Rules and Timeline tabs are shot.
// Measurements and checks: <out>\live2-report.json; screenshots <out>\live2-*.png. Not part of --selftest.
use super::super::uitest::{probe_rect, scroll_to};
use crate::ui::App;
use crate::util::{exec_out, find_llmroot, hidden, kill_tree, now_ms, read_json, str_of, write_json, Config};
use eframe::egui::{self, Key, Modifiers, PointerButton};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SLUG: &str = "def slugify(s):\n    \"\"\"Return a URL slug: lower case, words joined by single hyphens, only a-z and 0-9 kept.\"\"\"\n    raise NotImplementedError\n";
const WC: &str = "def count_words(s):\n    \"\"\"Return the number of words in s. A word is a run of letters, digits or apostrophes; anything else separates words.\"\"\"\n    raise NotImplementedError\n";
const T_SLUG: &str = "from slug import slugify\n\n\ndef test_basic():\n    assert slugify(\"Hello World\") == \"hello-world\"\n\n\ndef test_punctuation():\n    assert slugify(\"Hello, World!\") == \"hello-world\"\n\n\ndef test_spaces():\n    assert slugify(\"  many   spaces  here \") == \"many-spaces-here\"\n\n\ndef test_digits():\n    assert slugify(\"Rust 2026 & Python 3\") == \"rust-2026-python-3\"\n";
const T_WC: &str = "from wordcount import count_words\n\n\ndef test_simple():\n    assert count_words(\"hello world\") == 2\n\n\ndef test_spaces():\n    assert count_words(\"  many   spaces  \") == 2\n\n\ndef test_apostrophes():\n    assert count_words(\"it's a dog's life\") == 4\n\n\ndef test_punctuation():\n    assert count_words(\"one,two;three\") == 3\n\n\ndef test_empty():\n    assert count_words(\"\") == 0\n";
const RUNNER: &str = r#"# Runs every test_*.py here. A test whose function is still a stub (NotImplementedError) counts as pending.
# Exit 1 if a test failed or none passed.
import glob
import importlib
import os
import sys

passed = failed = pending = 0
for path in sorted(glob.glob("test_*.py")):
    name = os.path.splitext(os.path.basename(path))[0]
    mod = importlib.import_module(name)
    for fname, f in sorted(vars(mod).items()):
        if fname.startswith("test_") and callable(f):
            try:
                f()
                passed += 1
            except NotImplementedError:
                pending += 1
                print("PENDING %s.%s (not implemented yet)" % (name, fname))
            except Exception as e:
                failed += 1
                print("FAIL %s.%s: %r" % (name, fname, e))
print("%d passed, %d pending, %d failed" % (passed, pending, failed))
sys.exit(1 if failed or not passed else 0)
"#;
const README: &str = "# text tools\n\nTwo tasks. The test command is `python run_tests.py` (a stub that is not implemented yet counts as pending).\n\n- Task A: implement `slugify(s)` in `slug.py`: a URL slug, lower case, words joined by single hyphens, only a-z and 0-9 kept. Tests: `test_slug.py`.\n- Task B: implement `count_words(s)` in `wordcount.py`: the number of words, where a word is a run of letters, digits or apostrophes and anything else separates words. Tests: `test_wordcount.py`.\n";

const M1: &str = "You are the architect. README.md lists two coding tasks. Do them one at a time, A then B, using only Vabrik's tools (do not edit files and do not run shell commands yourself).\n\nFor task A (slugify in slug.py):\n1. board_add with title \"Task A: slugify\", kind \"code\", role \"coder\", a brief taken from README.md, and done \"python run_tests.py exits 0 and every test in test_slug.py passes\".\n2. order_holdout for that task with checker \"judge\" and this guidance: \"Also check the owner's extra acceptance rule: accented Latin letters become their plain letter, so slugify('Crème Brûlée à la mode') must return 'creme-brulee-a-la-mode'.\" Do not tell the coder about this extra rule.\n3. delegate the task to role \"coder\" with the same brief and board_id set to the task id, and tell the coder not to call run_tests (you run the tests).\n4. If Vabrik reports that hidden checks failed, call holdout_hint once with a one-sentence hint, then delegate again with the same board_id. At most two coder attempts; if the checks still fail, decide with holdout_accept and a reason.\n5. run_tests with task set to the task id.\n\nFor task B (count_words in wordcount.py): the same steps 1 to 5, with title \"Task B: count_words\", done \"python run_tests.py exits 0 and every test in test_wordcount.py passes\", and hidden-check guidance \"Check the README's word rule, including apostrophes inside words. Check only count_words' return values (not the file's formatting), and work out every expected count by hand from the README's rule.\"\n\nWhen both are done, sign_off with a summary and tasks set to both task ids, then tell me what you signed off.";
const M3: &str = "Quick status check while the work runs: call board_list once and tell me, one line per task, each task's id, title and status. Do nothing else.";

pub fn m2() -> String {
    "Vabrik was closed while the coder worked on task B and has been opened again; it restarted that coder from its branch, and it is still running. While it runs: ask the judge (the ask tool) to review task A's change. Put task A's diff in the question (inspect or board_get gives it) and ask for an answer that ends with VERDICT: APPROVE or VERDICT: REJECT. Then tell me the verdict and stop; do not touch task B yet.".into()
}
pub fn m4(a: &str, b: &str) -> String {
    format!("Task B's restarted coder has finished; Vabrik ran its hidden checks and queued its branch. If task B's hidden checks failed, handle it as in task A first (one hint and one retry). If they still fail after that, the checks themselves may be wrong: ask the judge (ask, with board_id \"{b}\") whether each failing check's expected value really follows README.md, and if a check is wrong call holdout_accept for \"{b}\" with that reason. Then finish, in this order:\n1. Call sign_off with tasks [\"{b}\"] now, before you run task B's tests. This checks Vabrik's sign-off gate; it may refuse.\n2. run_tests with task \"{a}\", then run_tests with task \"{b}\".\n3. sign_off with a summary and tasks [\"{a}\", \"{b}\"] (whichever are not done yet).\nTell me what Vabrik answered at each step.", a = a, b = b)
}

/// the per-phase state of live test 2 (kept inside LiveTest)
#[derive(Default)]
pub struct Lt2 {
    pub phase: u32,
    pub base: PathBuf,
    hand: Value,
    arch_sid: String,
    chat2_sid: String,
    task_a: String,
    task_b: String,
    /// the coder's first edit card, answered with the UI's "Always allow for this project"
    always: Option<(String, String, String)>,
    always_state: u32,
    always_t: u64,
    /// per session: sent at, saw streaming, quiet since, turn done at
    turns: HashMap<String, (u64, bool, u64, u64)>,
    prompts: Vec<Value>,
    known_sessions: Vec<String>,
    last_dirty_check: u64,
    deadline: u64,
    batch: Value,
    batch_sent: bool,
    morning_done: bool,
    qa: String,
    qb: String,
    q_t: u64,
    pub notes: Vec<String>,
}

fn proj_files(proj: &Path) -> Value {
    let mut m = serde_json::Map::new();
    if let Ok(rd) = std::fs::read_dir(proj) {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.is_file() {
                let b = std::fs::read(&p).unwrap_or_default();
                m.insert(e.file_name().to_string_lossy().into_owned(), json!(crate::egress::sha256_hex(&b)));
            }
        }
    }
    Value::Object(m)
}

fn llama_pids() -> Vec<u32> {
    exec_out("tasklist", &["/FI", "IMAGENAME eq llama-server.exe", "/FO", "CSV", "/NH"], 20000)
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with('"'))
        .filter_map(|l| l.split("\",\"").nth(1).and_then(|p| p.trim_matches('"').parse::<u32>().ok()))
        .collect()
}

fn alive(p: u32) -> bool {
    exec_out("tasklist", &["/FI", &format!("PID eq {}", p), "/FO", "CSV", "/NH"], 20000).contains(&format!("\"{}\"", p))
}

fn py() -> PathBuf {
    find_llmroot().join(crate::os::rel(r"runtime\python\python.exe"))
}

/// the folder's tests with the bundled python: (exit code, output)
fn folder_tests(dir: &Path) -> (i32, String) {
    let mut cmd = Command::new(py());
    cmd.args(["-X", "utf8", "run_tests.py"]).current_dir(dir).stdin(Stdio::null()).env("PYTHONDONTWRITEBYTECODE", "1");
    hidden(&mut cmd);
    match cmd.output() {
        Ok(o) => (o.status.code().unwrap_or(-1), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))),
        Err(e) => (-1, e.to_string()),
    }
}

fn cfg_for(base: &Path) -> Config {
    let b = base.to_path_buf();
    let get = move |k: &str| -> Option<String> {
        match k {
            "QD_SESSIONS" => Some(b.join("sessions").to_string_lossy().into()),
            "QD_STATE" => Some(b.join("state").to_string_lossy().into()),
            "QD_WORKSPACE" => Some(b.join("default-ws").to_string_lossy().into()),
            "QD_SUB_TIMEOUT_MS" => Some((30 * 60 * 1000).to_string()),
            "QD_SCHED_TIMEOUT_MS" => Some((20 * 60 * 1000).to_string()),
            _ => std::env::var(k).ok(),
        }
    };
    Config::load(&get)
}

/// the parent: project, sampler, phase 1 and phase 2 as two Vabrik processes, the final checks and report
pub fn run(out: &Path, args: &[String]) -> i32 {
    crate::updates::HOLD.store(true, Ordering::Relaxed);
    let val = |flag: &str| args.iter().position(|a| a == flag).and_then(|k| args.get(k + 1)).cloned();
    if let (Some(ph), Some(base)) = (val("--phase"), val("--base")) {
        return run_phase(out, ph.parse().unwrap_or(1), Path::new(&base));
    }
    let before = llama_pids();
    if !before.is_empty() {
        println!("FAIL a llama-server is already running ({:?}); the live test needs the card free", before);
        return 1;
    }
    let base = find_llmroot().join("tmp-local-live").join(format!("run-{}", crate::util::iso_for_file(now_ms())));
    let proj = base.join("proj");
    let _ = std::fs::create_dir_all(&proj);
    let _ = std::fs::create_dir_all(out);
    for (f, t) in [("slug.py", SLUG), ("wordcount.py", WC), ("test_slug.py", T_SLUG), ("test_wordcount.py", T_WC), ("run_tests.py", RUNNER), ("README.md", README)] {
        std::fs::write(proj.join(f), t).ok();
    }
    let cfg = cfg_for(&base);
    for a in [vec!["init", "-q", "-b", "main"], vec!["config", "user.name", "Owner Test"], vec!["config", "user.email", "owner@example.invalid"], vec!["add", "-A"], vec!["commit", "-q", "-m", "two tasks"]] {
        let _ = crate::chain::git(&cfg, &a, &proj);
    }
    println!("live test 2 folder: {}", base.display());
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
    let exe = std::env::current_exe().unwrap_or_default();
    let mut codes = vec![];
    let mut gaps = vec![];
    for ph in [1u32, 2] {
        let t0 = now_ms();
        let mut c = Command::new(&exe);
        c.args(["--live-test2", &out.to_string_lossy(), "--phase", &ph.to_string(), "--base", &base.to_string_lossy()]).stdin(Stdio::null()).stdout(Stdio::inherit()).stderr(Stdio::inherit());
        let code = c.status().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
        println!("phase {} exited {} after {:.1} s", ph, code, (now_ms() - t0) as f64 / 1000.0);
        codes.push(code);
        gaps.push(json!({"phase": ph, "start": t0, "end": now_ms()}));
    }
    stop.store(true, Ordering::SeqCst);
    let _ = sampler.join();
    let mut checks: Vec<(bool, String, String)> = vec![];
    let mut report = json!({"folder": base.to_string_lossy(), "phases": gaps});
    let mut pids: Vec<u32> = vec![];
    for ph in [1, 2] {
        let r = read_json(&base.join(format!("phase{}.json", ph))).unwrap_or(json!({}));
        for c in r["checks"].as_array().cloned().unwrap_or_default() {
            checks.push((c["ok"] == json!(true), format!("[phase {}] {}", ph, str_of(&c, "name")), str_of(&c, "detail").to_string()));
        }
        pids.extend(r["pids"].as_array().map(|a| a.iter().filter_map(|p| p.as_u64().map(|x| x as u32)).collect::<Vec<_>>()).unwrap_or_default());
        report[format!("phase{}", ph)] = r["report"].clone();
    }
    std::thread::sleep(Duration::from_millis(1500));
    let mut left = vec![];
    pids.sort();
    pids.dedup();
    for &p in &pids {
        if p != 0 && alive(p) {
            kill_tree(p);
            left.push(p);
        }
    }
    let after = llama_pids();
    let s = samples.lock().unwrap().clone();
    let max_at_once = s.iter().map(|(_, p)| p.len()).max().unwrap_or(0);
    let mut distinct: Vec<u32> = s.iter().flat_map(|(_, p)| p.clone()).collect();
    distinct.sort();
    distinct.dedup();
    let mut add = |ok: bool, name: String, d: String| checks.push((ok, name, d));
    add(codes.iter().all(|c| *c == 0), "both Vabrik windows closed normally".into(), format!("{:?}", codes));
    add(max_at_once <= 1 && !s.is_empty(), format!("never two llama-servers at once ({} samples over both phases, at most {}, {} distinct)", s.len(), max_at_once, distinct.len()), format!("{:?}", distinct));
    add(left.is_empty(), format!("every process Vabrik started is gone at the end ({} PIDs)", pids.len()), format!("had to kill {:?}", left));
    add(after.is_empty(), "no llama-server.exe running at the end".into(), format!("{:?}", after));
    report["sampler"] = json!({"samples": s.len(), "maxAtOnce": max_at_once, "distinctPids": distinct,
        "timeline": s.iter().enumerate().filter(|(i, x)| *i == 0 || s[*i - 1].1 != x.1).map(|(_, x)| json!({"at": x.0, "pids": x.1})).collect::<Vec<_>>()});
    report["checks"] = json!(checks.iter().map(|(ok, n, d)| json!({"ok": ok, "name": n, "detail": d})).collect::<Vec<_>>());
    let _ = write_json(&out.join("live2-report.json"), &report);
    println!("\n==== summary");
    for (ok, n, d) in &checks {
        println!("{} {}{}", if *ok { "PASS" } else { "FAIL" }, n, if *ok || d.is_empty() { String::new() } else { format!(" :: {}", d.chars().take(300).collect::<String>()) });
    }
    let fails = checks.iter().filter(|c| !c.0).count();
    println!("report: {}", out.join("live2-report.json").display());
    if fails == 0 {
        println!("ALL PASS ({} checks)", checks.len());
        0
    } else {
        println!("{} check(s) FAILED, {} passed", fails, checks.len() - fails);
        1
    }
}

fn run_phase(out: &Path, phase: u32, base: &Path) -> i32 {
    let cfg = cfg_for(base);
    let results = Arc::new(Mutex::new(super::LtResults::default()));
    let mut lt = super::LiveTest::blank(out, &base.join("proj"), &base.join("state"), results.clone());
    lt.v2 = Some(Box::new(Lt2 { phase, base: base.to_path_buf(), ..Default::default() }));
    let code = super::super::run_live(cfg, lt);
    let mut res = results.lock().unwrap();
    let rep = json!({"code": code, "pids": res.pids, "report": std::mem::take(&mut res.report),
        "checks": res.checks.iter().map(|(ok, n, d)| json!({"ok": ok, "name": n, "detail": d})).collect::<Vec<_>>()});
    let _ = write_json(&base.join(format!("phase{}.json", phase)), &rep);
    code
}

fn open_card(c: &super::super::convo::Conv) -> Option<String> {
    c.items.iter().rev().find_map(|i| match &i.kind {
        super::super::convo::Kind::Approval(a) if a.answer.is_none() => Some(a.req_id.clone()),
        _ => None,
    })
}

impl App {
    fn l2(&mut self) -> &mut Lt2 {
        self.lt.as_mut().unwrap().v2.as_mut().unwrap()
    }
    fn l2_subs(&self) -> Vec<Value> {
        self.lt_proj()["subs"].as_array().cloned().unwrap_or_default()
    }
    fn l2_note(&mut self, s: String) {
        println!("note: {}", s);
        self.l2().notes.push(s);
    }

    /// a message typed into the message box of the page that is open (a session continues; the project page starts a chat)
    fn l2_send(&mut self, sid_hint: &str, name: &str, text: &str) {
        self.ut_text(text);
        self.ut_key(Key::Enter, Modifiers::NONE);
        let now = now_ms();
        let l = self.l2();
        l.prompts.push(json!({"name": name, "sid": sid_hint, "at": now, "chars": text.chars().count()}));
        if !sid_hint.is_empty() {
            l.turns.insert(sid_hint.to_string(), (now, false, 0, 0));
        }
    }

    /// has this session's turn ended (it streamed, then nothing for 3 s)? Also records when.
    fn l2_turn_done(&mut self, sid: &str) -> bool {
        let streaming = {
            let c = self.be.lock();
            c.by_sid.get(sid).and_then(|l| c.lives.get(l)).map(|l| l.streaming || !l.odtool.is_empty()).unwrap_or(false)
        };
        let now = now_ms();
        let l = self.l2();
        let Some(t) = l.turns.get_mut(sid) else { return false };
        if t.3 > 0 {
            return true;
        }
        if streaming {
            t.1 = true;
            t.2 = 0;
            return false;
        }
        if !t.1 {
            return false;
        }
        if t.2 == 0 {
            t.2 = now;
        }
        if now - t.2 > 3000 {
            t.3 = t.2;
            let sent = t.0;
            let end = t.3;
            if let Some(p) = l.prompts.iter_mut().rev().find(|p| p["sid"] == json!(sid) && p["doneAt"].is_null()) {
                p["doneAt"] = json!(end);
                p["promptToAnswerSeconds"] = json!((end.saturating_sub(sent)) as f64 / 1000.0);
            }
            return true;
        }
        false
    }

    /// the owner's answers: the coder's first edit is left for the "Always" click; the architect never edits; edits and reads
    /// inside the project folder or this project's worktrees are allowed; everything else is denied
    fn l2_approvals(&mut self) {
        let pend: Vec<(String, String, Value)> = {
            let c = self.be.lock();
            c.lives.values().flat_map(|l| l.pending.iter().map(move |(r, p)| (l.id.clone().unwrap_or_default(), r.clone(), p.clone()))).collect()
        };
        if pend.is_empty() {
            return;
        }
        let p = self.lt_proj();
        let subs = p["subs"].as_array().cloned().unwrap_or_default();
        let owner_rule = p["rules"].as_array().map(|a| a.iter().any(|r| r["by"] == json!("owner"))).unwrap_or(false);
        for (sid, req, card) in pend {
            if self.lt().decided.contains(&req) || self.l2().always.as_ref().map(|a| a.1 == req).unwrap_or(false) {
                continue;
            }
            let sub = subs.iter().find(|s| s["sid"] == json!(sid)).cloned();
            let tool = str_of(&card, "tool").to_string();
            if let Some(s) = &sub {
                if str_of(s, "role") == "coder" && matches!(tool.as_str(), "write" | "edit") && !owner_rule && self.l2().always.is_none() {
                    println!("approval {} {}: left for the owner's Always click", tool, str_of(s, "id"));
                    let now = now_ms();
                    let l = self.l2();
                    l.always = Some((sid.clone(), req.clone(), str_of(s, "id").to_string()));
                    l.always_state = 1;
                    l.always_t = now;
                    continue;
                }
            }
            let (proj, wt) = {
                let lt = self.lt();
                (lt.proj.clone(), lt.state.join("worktrees").join(&lt.pid))
            };
            let (allow, why) = if sub.is_none() && matches!(tool.as_str(), "write" | "edit") {
                (false, "the architect does not edit files: it delegates".to_string())
            } else {
                super::decide(&card, &proj, &wt)
            };
            println!("approval {} {} -> {} ({})", tool, sid.chars().take(13).collect::<String>(), if allow { "allow" } else { "deny" }, why);
            let lt = self.lt();
            lt.decided.insert(req.clone());
            lt.approvals.push(json!({"at": now_ms(), "sid": sid, "role": sub.as_ref().map(|s| s["role"].clone()).unwrap_or(json!("architect")), "tool": card["tool"], "input": card["input"].to_string().chars().take(300).collect::<String>(), "allow": allow, "why": why}));
            let be = self.be.clone();
            std::thread::spawn(move || {
                let _ = be.session_approval(&sid, &req, allow);
            });
        }
    }

    /// the "Always allow for this project" click on the coder's first edit card (its sub-agent page)
    fn l2_always_tick(&mut self) -> bool {
        let Some((sid, req, sub)) = self.l2().always.clone() else { return false };
        let st = self.l2().always_state;
        let el = now_ms().saturating_sub(self.l2().always_t);
        let key = format!("always:{}", req);
        match st {
            1 => {
                if self.cur.as_deref() != Some(sub.as_str()) {
                    self.select(&sub);
                }
                scroll_to(&key, egui::Align::Center);
                let shown = probe_rect(&key).is_some() && self.convs.get(&sid).and_then(open_card).as_deref() == Some(req.as_str());
                if shown {
                    if el > 2500 {
                        self.lt_shoot("live2-always-card.png");
                        self.l2().always_state = 2;
                    }
                } else if el > 45_000 {
                    self.lt_check("UI: the coder's first edit shows the card with \"Always allow for this project\"", false, "the card's Always button never showed; answered through the API".into());
                    let be = self.be.clone();
                    let r = be.session_approval_always(&sid, &req);
                    self.l2_note(format!("Always through the API: {:?}", r.as_ref().map(|v| v["rule"]["label"].clone())));
                    self.l2().always_state = 4;
                }
                true
            }
            2 => {
                self.lt_check("UI: the coder's first edit shows the card with \"Always allow for this project\" (no rule covers it yet)", true, String::new());
                if self.ut_click(&key, PointerButton::Primary) {
                    self.l2().always_state = 3;
                    self.l2().always_t = now_ms();
                }
                true
            }
            3 => {
                let p = self.lt_proj();
                let rule = p["rules"].as_array().and_then(|a| a.iter().find(|r| r["by"] == json!("owner")).cloned());
                if let Some(r) = rule {
                    self.lt_check(&format!("the owner's Always click made a project rule: {} ({}, role {})", str_of(&r, "label"), str_of(&r, "kind"), str_of(&r, "role")), str_of(&r, "kind") == "edit-own-worktree" && str_of(&r, "role") == "coder", r.to_string());
                    self.l2().always_state = 4;
                } else if el > 20_000 {
                    self.lt_check("the owner's Always click made a project rule", false, "no rule by the owner after 20 s".into());
                    self.l2().always_state = 4;
                }
                false
            }
            _ => false,
        }
    }

    fn l2_tasks(&mut self) {
        let p = self.lt_proj();
        for t in p["board"].as_array().cloned().unwrap_or_default() {
            let txt = format!("{} {}", str_of(&t, "title"), str_of(&t, "brief")).to_lowercase();
            let id = str_of(&t, "id").to_string();
            if self.l2().task_a.is_empty() && (txt.contains("slugify") || txt.contains("task a")) {
                self.l2().task_a = id.clone();
            } else if self.l2().task_b.is_empty() && (txt.contains("count_words") || txt.contains("task b") || txt.contains("wordcount")) && self.l2().task_a != id {
                self.l2().task_b = id;
            }
        }
    }

    fn l2_handle_shot(&mut self) -> bool {
        if let Some(slot) = self.lt().shot.clone() {
            let r = slot.lock().unwrap().take();
            match r {
                None => return true,
                Some(r) => {
                    self.lt_check("screenshot written", r.is_ok(), format!("{:?}", r.err()));
                    self.lt().shot = None;
                }
            }
        }
        false
    }

    pub(in crate::ui) fn lt2_tick(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(50));
        if !self.inject.is_empty() || self.l2_handle_shot() {
            return;
        }
        let phase = self.l2().phase;
        if self.lt().stage >= 1 && self.lt().stage < 90 {
            self.l2_approvals();
        }
        if phase == 1 {
            self.lt2_phase1(ctx);
        } else {
            self.lt2_phase2(ctx);
        }
    }

    fn l2_next(&mut self, s: u32) {
        let lt = self.lt();
        lt.stage = s;
        lt.t0 = now_ms();
        lt.frames = 0;
    }
    fn l2_el(&mut self) -> f64 {
        let lt = self.lt();
        lt.frames += 1;
        (now_ms() - lt.t0) as f64 / 1000.0
    }

    /// cards: ISTA for the architect and coder, Glimmer for the judge
    fn l2_cards(&mut self) -> Option<(String, String)> {
        let valid: Vec<String> = self.cards.iter().filter(|c| c["valid"] == json!(true)).map(|c| str_of(c, "id").to_string()).collect();
        let pick = |pref: &str, part: &str| -> String { valid.iter().find(|c| *c == pref).or_else(|| valid.iter().find(|c| c.contains(part))).cloned().unwrap_or_default() };
        let (q, g) = (pick("ista-131k", "ista"), pick("glimmer15-131k", "glimmer"));
        if q.is_empty() || g.is_empty() {
            self.lt_check("real cards: ISTA and Glimmer", false, format!("{:?}", valid));
            return None;
        }
        let lt = self.lt();
        lt.qwen = q.clone();
        lt.glimmer = g.clone();
        Some((q, g))
    }

    // ================================================================ phase 1
    fn lt2_phase1(&mut self, ctx: &egui::Context) {
        let el = self.l2_el();
        let stage = self.lt().stage;
        let frames = self.lt().frames;
        let now = now_ms();
        match stage {
            0 => {
                if !(self.hello && !self.cards.is_empty()) {
                    if el > 30.0 {
                        self.lt_check("window loaded the real cards", false, String::new());
                        self.l2_next(90);
                    }
                    return;
                }
                let Some((q, g)) = self.l2_cards() else { return self.l2_next(90) };
                self.lt_check(&format!("real cards: architect and coder = {}, judge = {}", q, g), true, String::new());
                let can = self.model["canStart"] == json!(true) && self.model["phase"] != json!("ready");
                self.lt_check("model card free (qwen-mode on, no other server)", can, self.model.to_string());
                if !can {
                    return self.l2_next(90);
                }
                let proj = self.lt().proj.to_string_lossy().into_owned();
                let made = self.be.project_create("Live test 2 (two tasks)", &proj, &json!({"provider": "local", "id": q}), Some(&json!({"mode": "local-only"})));
                let pid = made.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
                let roster = vec![
                    json!({"name": "coder", "model": {"provider": "local", "id": q}, "maxCopies": 1, "permission": "write", "job": "implements code changes in the project's files"}),
                    json!({"name": "judge", "model": {"provider": "local", "id": g}, "maxCopies": 1, "permission": "read", "job": "reviews changes and writes hidden acceptance checks; reads only"}),
                ];
                let ro = if pid.is_empty() { Err("no project".to_string()) } else { self.be.project_set_roster(&pid, &roster) };
                let tc = self.be.project_tests_set(&pid, "python run_tests.py", 120);
                // no default worktree rule: the coder's first edit shows the three-button card
                let rr = self.be.project_rule_remove(&pid, "r-default-worktree");
                let mode = self.be.project_get(&pid).map(|p| str_of(&p["queue"], "mode").to_string()).unwrap_or_default();
                self.lt_check(
                    &format!("project: architect ISTA, coder (write, ISTA), judge (read, Glimmer), test command `python run_tests.py`, default worktree rule removed, merge queue mode \"{}\"", if mode.is_empty() { "click (default)" } else { &mode }),
                    ro.is_ok() && tc.is_ok() && rr.is_ok() && (mode.is_empty() || mode == "click"),
                    format!("{:?} {:?} {:?} {:?}", made.as_ref().err(), ro.as_ref().err(), tc.as_ref().err(), rr.as_ref().err()),
                );
                if ro.is_err() {
                    return self.l2_next(90);
                }
                let files = proj_files(&self.lt().proj);
                let l = self.lt();
                l.pid = pid;
                l.git_before = files;
                self.l2().deadline = now + 80 * 60 * 1000;
                self.l2_next(1);
            }
            1 => {
                let k = format!("proj:{}", self.lt().pid);
                if !self.ut_click(&k, PointerButton::Primary) {
                    if el > 10.0 {
                        self.lt_check("project row in the sidebar", false, String::new());
                        self.l2_next(90);
                    }
                    return;
                }
                self.l2_next(2);
            }
            2 => {
                let pid = self.lt().pid.clone();
                if frames < 15 || self.cur.as_deref() != Some(pid.as_str()) {
                    if el > 15.0 {
                        self.lt_check("project page opens", false, format!("cur {:?}", self.cur));
                        self.l2_next(90);
                    }
                    return;
                }
                if !self.ut_click("msgbox", PointerButton::Primary) {
                    if el > 10.0 {
                        self.lt_check("message box on the project page", false, String::new());
                        self.l2_next(90);
                    }
                    return;
                }
                self.l2_send("", "M1 (architect: two tasks)", M1);
                self.l2_next(3);
            }
            3 => {
                let p = self.lt_proj();
                let sid = p["sessions"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()).unwrap_or("").to_string();
                if sid.is_empty() {
                    if el > 60.0 {
                        self.lt_check("the message starts an architect session", false, String::new());
                        self.l2_next(90);
                    }
                    return;
                }
                let at = self.l2().prompts.last().and_then(|p| p["at"].as_u64()).unwrap_or(now);
                let l = self.l2();
                l.arch_sid = sid.clone();
                l.turns.insert(sid.clone(), (at, false, 0, 0));
                if let Some(p) = l.prompts.last_mut() {
                    p["sid"] = json!(sid);
                }
                self.lt().sid = sid;
                self.l2_next(5);
            }
            5 => {
                // the run: approvals above, the Always click, and the close once task B's coder has half-written work
                if self.l2_always_tick() {
                    return;
                }
                self.l2_tasks();
                let tb = self.l2().task_b.clone();
                let subs = self.l2_subs();
                if !tb.is_empty() && now - self.l2().last_dirty_check > 300 {
                    self.l2().last_dirty_check = now;
                    if let Some(s) = subs.iter().rev().find(|s| str_of(s, "role") == "coder" && s["board"] == json!(tb) && str_of(s, "status") == "working" && s["worktree"].is_object()) {
                        let wt = PathBuf::from(str_of(&s["worktree"], "path"));
                        let st = crate::chain::git(&self.be.cfg, &["status", "--porcelain"], &wt).map(|o| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default();
                        if !st.trim().is_empty() {
                            let id = str_of(s, "id").to_string();
                            self.lt_check(&format!("Vabrik closed while task B's coder {} had half-written work ({})", id, st.trim().replace('\n', "; ")), true, String::new());
                            self.l2().hand = json!({"subB": id, "worktree": s["worktree"], "dirty": st.trim(), "at": now});
                            return self.l2_next(10);
                        }
                    }
                }
                let arch = self.l2().arch_sid.clone();
                let active = subs.iter().any(|s| matches!(str_of(s, "status"), "queued" | "working" | "waiting"));
                if self.l2_turn_done(&arch) && !active {
                    self.lt_check("Vabrik closed while task B's coder had half-written work (the architect's turn ended first)", false, format!("board {}", self.lt_proj()["board"]));
                    return self.l2_next(10);
                }
                if now > self.l2().deadline {
                    self.lt_check("phase 1 within its time box (80 min)", false, String::new());
                    return self.l2_next(10);
                }
            }
            10 => {
                // what the owner's folder and the queue look like at the close
                let p = self.lt_proj();
                let files = proj_files(&self.lt().proj);
                let same = files == self.lt().git_before;
                self.lt_check("nothing reached the owner's folder before any Apply (files unchanged at the close)", same, files.to_string());
                let sb = str_of(&self.l2().hand, "subB").to_string();
                let (ta, tb) = (self.l2().task_a.clone(), self.l2().task_b.clone());
                let mut h = self.l2().hand.clone();
                h["files"] = files;
                h["taskA"] = json!(ta);
                h["taskB"] = json!(tb);
                h["archSid"] = json!(self.l2().arch_sid.clone());
                h["queue"] = p["queue"].clone();
                h["pid"] = json!(self.lt().pid.clone());
                h["cards"] = json!({"qwen": self.lt().qwen.clone(), "glimmer": self.lt().glimmer.clone()});
                self.l2().hand = h;
                if !sb.is_empty() {
                    self.select(&sb);
                }
                self.l2_next(11);
            }
            11 => {
                if frames < 30 {
                    return;
                }
                self.lt_shoot("live2-before-close.png");
                self.l2_next(12);
            }
            12 => {
                let h = self.l2().hand.clone();
                let base = self.l2().base.clone();
                let _ = write_json(&base.join("handoff.json"), &h);
                self.l2_finish();
                self.l2_next(99);
            }
            90 => {
                self.l2_finish();
                self.l2_next(99);
            }
            99 => {
                let mut pids: Vec<u32> = self.be.lock().lives.values().map(|l| l.pid).collect();
                pids.extend(self.be.spawned_pids());
                self.lt().results.lock().unwrap().pids.extend(pids);
                self.lt().stage = 100;
                // the owner closes Vabrik mid-run
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    // ================================================================ phase 2
    fn lt2_phase2(&mut self, ctx: &egui::Context) {
        let el = self.l2_el();
        let stage = self.lt().stage;
        let frames = self.lt().frames;
        let now = now_ms();
        macro_rules! fail_to {
            ($name:expr, $secs:expr, $to:expr) => {{
                if el > $secs as f64 {
                    self.lt_check($name, false, format!("timed out after {} s at stage {}", $secs, stage));
                    self.l2_next($to);
                }
                return;
            }};
        }
        match stage {
            0 => {
                if !(self.hello && !self.cards.is_empty()) {
                    fail_to!("window loaded the real cards (reopen)", 30, 90);
                }
                let base = self.l2().base.clone();
                let h = read_json(&base.join("handoff.json")).unwrap_or(json!({}));
                if self.l2_cards().is_none() || h["pid"].as_str().is_none() {
                    self.lt_check("the handoff from phase 1 is there", false, h.to_string());
                    return self.l2_next(90);
                }
                let l = self.l2();
                l.task_a = str_of(&h, "taskA").to_string();
                l.task_b = str_of(&h, "taskB").to_string();
                l.arch_sid = str_of(&h, "archSid").to_string();
                l.hand = h.clone();
                l.deadline = now + 80 * 60 * 1000;
                let lt = self.lt();
                lt.pid = str_of(&h, "pid").to_string();
                lt.sid = str_of(&h, "archSid").to_string();
                lt.git_before = h["files"].clone();
                self.l2_next(1);
            }
            1 => {
                // the reopen: the interrupted coder starts again from its branch tip (runs.rs, a thread at startup)
                let sb = str_of(&self.l2().hand, "subB").to_string();
                if sb.is_empty() {
                    self.lt_check("phase 1 closed Vabrik with task B's coder mid-task", false, "no sub-agent recorded".into());
                    return self.l2_next(2);
                }
                let subs = self.l2_subs();
                let old = subs.iter().find(|s| s["id"] == json!(sb)).cloned().unwrap_or(json!({}));
                if old["resumedAt"].is_null() {
                    fail_to!("the interrupted coder is restarted on reopen", 40, 2);
                }
                let newid = subs.iter().rev().find(|s| str_of(s, "role") == "coder" && s["board"] == old["board"] && s["id"] != json!(sb) && s["created"].as_u64().unwrap_or(0) >= old["resumedAt"].as_u64().unwrap_or(u64::MAX)).map(|s| str_of(s, "id").to_string()).unwrap_or_default();
                let patch = str_of(&old["resume"], "patch").to_string();
                let plen = std::fs::metadata(&patch).map(|m| m.len()).unwrap_or(0);
                let oldwt = PathBuf::from(str_of(&old["worktree"], "path"));
                self.lt_check(
                    &format!("reopen: {} was interrupted and restarted from its branch tip; the half-written files are kept as a patch ({} bytes), its worktree is gone and its branch is marked discarded", sb, plen),
                    str_of(&old, "status") == "interrupted" && old["resumable"] == json!(false) && old["worktree"]["discarded"] == json!(true) && plen > 0 && !oldwt.exists() && !newid.is_empty(),
                    format!("status {} resumable {} discarded {} patch {} ({} bytes) worktree exists {} new {}", str_of(&old, "status"), old["resumable"], old["worktree"]["discarded"], patch, plen, oldwt.exists(), newid),
                );
                let projdir = self.lt().proj.clone();
                let tip = crate::chain::git(&self.be.cfg, &["rev-parse", "--verify", &format!("{}^{{commit}}", str_of(&old["worktree"], "branch"))], &projdir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
                let nb = subs.iter().find(|s| s["id"] == json!(newid)).map(|s| str_of(&s["worktree"], "base").to_string()).unwrap_or_default();
                if !nb.is_empty() {
                    self.lt_check("the restarted coder's worktree starts from the old branch's last commit", nb == tip, format!("new base {} old tip {}", nb, tip));
                }
                let files = proj_files(&self.lt().proj);
                let same = files == self.lt().git_before;
                self.lt_check("reopen: nothing half-written reached the owner's folder (files as before the run)", same, files.to_string());
                let ap = self.be.sub_apply(&sb);
                self.lt_check("the interrupted sub-agent's branch can never be applied", ap.is_err(), format!("{:?}", ap.as_ref().err()));
                let log = self.be.runs_log();
                let re = log.iter().rev().find(|e| e["ev"] == json!("reopen")).cloned().unwrap_or(json!({}));
                self.lt_check(&format!("reopen logged: {} restarted, {} waiting", re["restarted"], re["waiting"]), re["restarted"].as_u64().unwrap_or(0) >= 1, re.to_string());
                let mut h = self.l2().hand.clone();
                h["subB2"] = json!(newid);
                self.l2().hand = h;
                self.l2_next(2);
            }
            2 => {
                // the "Since Vabrik was closed" summary: a picture, then out of the way
                if !self.l2().morning_done {
                    if self.pj.ext.morning.is_some() && probe_rect("morning").is_some() {
                        if frames < 20 {
                            return;
                        }
                        self.l2().morning_done = true;
                        self.lt_shoot("live2-reopen-summary.png");
                        return;
                    }
                    if el < 8.0 {
                        return;
                    }
                    self.l2().morning_done = true;
                    self.l2_note("no morning summary window after the reopen".into());
                }
                self.pj.ext.morning = None;
                let be = self.be.clone();
                std::thread::spawn(move || {
                    let _ = be.runs_dismiss_summary();
                });
                let sid = self.l2().arch_sid.clone();
                self.select(&sid);
                self.l2_next(3);
            }
            3 => {
                let sid = self.l2().arch_sid.clone();
                if frames < 15 || self.cur.as_deref() != Some(sid.as_str()) {
                    if el > 15.0 {
                        self.lt_check("the architect's chat opens after the reopen", false, format!("cur {:?}", self.cur));
                        self.l2_next(90);
                    }
                    return;
                }
                if !self.ut_click("msgbox", PointerButton::Primary) {
                    fail_to!("message box on the architect's chat", 10, 90);
                }
                self.l2_send(&sid, "M2 (same chat after reopen: judge review while the coder runs)", &m2());
                self.l2_next(4);
            }
            4 | 23 => {
                // chat 1 works; a second chat asks for the board while a Glimmer request waits and ISTA is held
                let (q, g) = (self.lt().qwen.clone(), self.lt().glimmer.clone());
                if stage == 4 && !self.l2().batch_sent {
                    let sv = self.be.sched_view();
                    let (cur, phase) = {
                        let c = self.be.lock();
                        (c.model.card_id.clone().unwrap_or_default(), c.model.phase.clone())
                    };
                    let g_waits = sv["queue"].as_array().map(|a| a.iter().any(|x| x["card"] == json!(g))).unwrap_or(false);
                    let q_held = sv["leases"].as_array().map(|a| a.iter().any(|x| x["card"] == json!(q) && x["n"].as_u64().unwrap_or(0) > 0)).unwrap_or(false);
                    if g_waits && q_held && cur == q && phase == "ready" && sv["swapping"].is_null() {
                        self.l2().batch = json!({"at": now, "sched": sv});
                        self.l2_note("a Glimmer request waits while ISTA is held: the second chat asks now".into());
                        return self.l2_next(20);
                    }
                }
                let a = self.l2().arch_sid.clone();
                let c2 = self.l2().chat2_sid.clone();
                let d1 = self.l2_turn_done(&a);
                let d2 = c2.is_empty() || self.l2_turn_done(&c2);
                let tb = self.l2().task_b.clone();
                let subs = self.l2_subs();
                let b_active = subs.iter().any(|s| s["board"] == json!(tb) && matches!(str_of(s, "status"), "queued" | "working" | "waiting"));
                let p = self.lt_proj();
                let qb = p["queue"]["items"].as_array().and_then(|a| a.iter().rev().find(|i| i["task"] == json!(tb)).cloned());
                // the restarted coder ended without work to queue: nothing will settle in the queue for it
                let b_bad = subs.iter().rev().find(|s| s["board"] == json!(tb) && str_of(s, "role") == "coder").map(|s| matches!(str_of(s, "status"), "failed" | "stopped" | "refused" | "interrupted") || (str_of(s, "status") == "done" && !s["worktree"].is_object())).unwrap_or(false);
                let q_settled = b_bad || qb.as_ref().map(|i| matches!(str_of(i, "state"), "ready" | "bounced" | "applied" | "discarded")).unwrap_or(false);
                let any_active = subs.iter().any(|s| matches!(str_of(s, "status"), "queued" | "working" | "waiting"));
                if d1 && d2 && !b_active && !any_active && q_settled {
                    if stage == 4 && !self.l2().batch_sent {
                        self.l2_note("no moment with a Glimmer request waiting while ISTA was held: the second chat asks after the fact".into());
                        return self.l2_next(20);
                    }
                    return self.l2_next(24);
                }
                if now > self.l2().deadline {
                    self.lt_check("phase 2 within its time box (80 min)", false, format!("d1 {} d2 {} b_active {} queue {:?}", d1, d2, b_active, qb));
                    return self.l2_next(30);
                }
            }
            20 => {
                let k = format!("proj:{}", self.lt().pid);
                let known: Vec<String> = self.lt_proj()["sessions"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default();
                self.l2().known_sessions = known;
                if !self.ut_click(&k, PointerButton::Primary) {
                    fail_to!("project row (second chat)", 10, 23);
                }
                self.l2_next(21);
            }
            21 => {
                let pid = self.lt().pid.clone();
                if frames < 10 || self.cur.as_deref() != Some(pid.as_str()) {
                    if el > 10.0 {
                        self.lt_check("project page (second chat)", false, String::new());
                        self.l2_next(23);
                    }
                    return;
                }
                if !self.ut_click("msgbox", PointerButton::Primary) {
                    fail_to!("message box on the project page (second chat)", 10, 23);
                }
                self.l2_send("", "M3 (second chat: board status)", M3);
                self.l2().batch_sent = true;
                self.l2_next(22);
            }
            22 => {
                let known = self.l2().known_sessions.clone();
                let sid = self.lt_proj()["sessions"].as_array().and_then(|a| a.iter().filter_map(|v| v.as_str()).find(|s| !known.iter().any(|k| k == s)).map(String::from)).unwrap_or_default();
                if sid.is_empty() {
                    fail_to!("the second chat starts a new architect session", 60, 23);
                }
                let at = self.l2().prompts.last().and_then(|p| p["at"].as_u64()).unwrap_or(now);
                let l = self.l2();
                l.chat2_sid = sid.clone();
                l.turns.insert(sid.clone(), (at, false, 0, 0));
                if let Some(p) = l.prompts.last_mut() {
                    p["sid"] = json!(sid);
                }
                self.l2_next(23);
            }
            24 => {
                let sid = self.l2().arch_sid.clone();
                self.select(&sid);
                self.l2_next(25);
            }
            25 => {
                let sid = self.l2().arch_sid.clone();
                if frames < 15 || self.cur.as_deref() != Some(sid.as_str()) {
                    if el > 15.0 {
                        self.lt_check("the architect's chat (sign-off message)", false, String::new());
                        self.l2_next(30);
                    }
                    return;
                }
                if !self.ut_click("msgbox", PointerButton::Primary) {
                    fail_to!("message box on the architect's chat (sign-off)", 10, 30);
                }
                let (a, b) = (self.l2().task_a.clone(), self.l2().task_b.clone());
                self.l2_send(&sid, "M4 (sign-off gate, run_tests, sign_off)", &m4(&a, &b));
                self.l2_next(26);
            }
            26 => {
                let a = self.l2().arch_sid.clone();
                let d = self.l2_turn_done(&a);
                let active = self.l2_subs().iter().any(|s| matches!(str_of(s, "status"), "queued" | "working" | "waiting"));
                if d && !active {
                    if frames < 20 {
                        return;
                    }
                    self.lt_shoot("live2-signoff.png");
                    return self.l2_next(30);
                }
                if now > self.l2().deadline {
                    self.lt_check("the architect finished the sign-off message within the time box", false, String::new());
                    self.l2_next(30);
                }
            }
            30 => {
                let k = format!("proj:{}", self.lt().pid);
                if !self.ut_click(&k, PointerButton::Primary) {
                    fail_to!("project row (queue)", 10, 40);
                }
                self.l2_next(31);
            }
            31 => {
                let pid = self.lt().pid.clone();
                if frames < 10 || self.cur.as_deref() != Some(pid.as_str()) {
                    return;
                }
                if !self.ut_click("tab:queue", PointerButton::Primary) {
                    fail_to!("Queue tab", 10, 40);
                }
                self.l2_next(32);
            }
            32 => {
                // the latest item of each task; both must be ready (the queue processes them in order)
                let p = self.lt_proj();
                let items = p["queue"]["items"].as_array().cloned().unwrap_or_default();
                let (ta, tb) = (self.l2().task_a.clone(), self.l2().task_b.clone());
                let last = |t: &str| items.iter().rev().find(|i| i["task"] == json!(t)).cloned();
                let (ia, ib) = (last(&ta), last(&tb));
                let ready = |i: &Option<Value>| i.as_ref().map(|i| str_of(i, "state") == "ready").unwrap_or(false);
                if !(ready(&ia) && ready(&ib)) {
                    if el > 240.0 {
                        self.lt_check("merge queue: the latest item of task A and of task B are both green (ready)", false, json!(items.iter().map(|i| json!({"id": i["id"], "task": i["task"], "state": i["state"], "reason": i["reason"], "note": i["note"]})).collect::<Vec<_>>()).to_string());
                        if ready(&ia) {
                            // still exercise the owner's Apply on the one green item
                            let l = self.l2();
                            l.qa = str_of(ia.as_ref().unwrap(), "id").to_string();
                            l.qb = String::new();
                            self.l2_next(33);
                        } else {
                            self.l2_next(40);
                        }
                    }
                    return;
                }
                let summary: Vec<String> = items.iter().map(|i| format!("{} {} {}{}", str_of(i, "id"), str_of(i, "task"), str_of(i, "state"), i["reason"].as_str().map(|r| format!(" ({})", r)).unwrap_or_default())).collect();
                self.lt_check(&format!("merge queue: items in order: {}", summary.join("; ")), true, String::new());
                let (qa, qb) = (str_of(ia.as_ref().unwrap(), "id").to_string(), str_of(ib.as_ref().unwrap(), "id").to_string());
                let l = self.l2();
                l.qa = qa;
                l.qb = qb;
                self.l2_next(33);
            }
            33 => {
                let k = format!("queue:apply:{}", self.l2().qa);
                scroll_to(&k, egui::Align::Center);
                if frames < 20 {
                    return;
                }
                if frames == 20 {
                    self.lt_shoot("live2-queue-ready.png");
                    return;
                }
                if !self.ut_click(&k, PointerButton::Primary) {
                    fail_to!("the Queue tab's Apply on task A's item", 15, 40);
                }
                self.l2().q_t = now;
                self.l2_next(34);
            }
            34 => {
                let p = self.lt_proj();
                let (qa, qb) = (self.l2().qa.clone(), self.l2().qb.clone());
                let it = |q: &str| p["queue"]["items"].as_array().and_then(|a| a.iter().find(|i| i["id"] == json!(q)).cloned()).unwrap_or(json!({}));
                let (a, b) = (it(&qa), it(&qb));
                if qb.is_empty() {
                    if str_of(&a, "state") != "applied" || frames < 10 {
                        fail_to!("task A's item applied", 300, 40);
                    }
                    self.lt_check(&format!("Apply (owner click) applied {} (task B had no green item)", qa), str_of(&a, "appliedBy") != "vabrik (auto)", a.to_string());
                    self.lt_shoot("live2-queue-applied.png");
                    self.l2_next(40);
                    return;
                }
                if str_of(&a, "state") != "applied" || str_of(&b, "state") != "ready" || !str_of(&b, "note").contains(&qa) || frames < 10 {
                    fail_to!("task A's item applied, task B's item merged again onto the new state and green", 300, 40);
                }
                self.lt_check(
                    &format!("Apply (owner click) applied {} first; {} went back into the queue (\"{}\") and came back green on the new state", qa, qb, str_of(&b, "note")),
                    str_of(&a, "appliedBy") != "vabrik (auto)" && str_of(&b, "note").contains(&qa),
                    format!("{} / {}", a, b),
                );
                let k = format!("queue:apply:{}", qb);
                scroll_to(&k, egui::Align::Center);
                if !self.ut_click(&k, PointerButton::Primary) {
                    fail_to!("the Queue tab's Apply on task B's item", 15, 40);
                }
                self.l2_next(35);
            }
            35 => {
                let p = self.lt_proj();
                let (qa, qb) = (self.l2().qa.clone(), self.l2().qb.clone());
                let it = |q: &str| p["queue"]["items"].as_array().and_then(|a| a.iter().find(|i| i["id"] == json!(q)).cloned()).unwrap_or(json!({}));
                let (a, b) = (it(&qa), it(&qb));
                if str_of(&b, "state") != "applied" {
                    fail_to!("task B's item applied", 60, 40);
                }
                if frames < 25 {
                    return;
                }
                self.lt_check("merge queue applied in order (A then B, owner clicks)", a["appliedAt"].as_u64().unwrap_or(u64::MAX) < b["appliedAt"].as_u64().unwrap_or(0), format!("{} {}", a["appliedAt"], b["appliedAt"]));
                let proj = self.lt().proj.clone();
                let (code, out) = folder_tests(&proj);
                self.lt_check(&format!("the owner's folder after both Applies: `python run_tests.py` -> {}", out.trim().lines().last().unwrap_or("")), code == 0 && out.contains(" 0 pending, 0 failed"), out.chars().take(800).collect());
                let mut h = self.l2().hand.clone();
                h["folderTests"] = json!({"code": code, "output": out, "slug.py": std::fs::read_to_string(proj.join("slug.py")).unwrap_or_default(), "wordcount.py": std::fs::read_to_string(proj.join("wordcount.py")).unwrap_or_default()});
                self.l2().hand = h;
                self.lt_shoot("live2-queue-applied.png");
                self.l2_next(40);
            }
            40 => {
                let k = format!("proj:{}", self.lt().pid);
                if !self.ut_click(&k, PointerButton::Primary) {
                    fail_to!("project row (rules)", 10, 50);
                }
                self.l2_next(41);
            }
            41 => {
                let pid = self.lt().pid.clone();
                if frames < 10 || self.cur.as_deref() != Some(pid.as_str()) {
                    return;
                }
                if !self.ut_click("tab:rules", PointerButton::Primary) {
                    fail_to!("Rules tab", 10, 50);
                }
                self.l2_next(42);
            }
            42 => {
                if frames < 30 {
                    return;
                }
                self.lt_shoot("live2-rules.png");
                self.l2_next(43);
            }
            43 => {
                if !self.ut_click("tab:timeline", PointerButton::Primary) {
                    fail_to!("Timeline tab", 10, 50);
                }
                let pid = self.lt().pid.clone();
                let v = self.pj.tl.views.entry(pid.clone()).or_default();
                v.run = Some(None);
                v.init = false;
                if let Some(l) = self.pj.tl.logs.get_mut(&pid) {
                    l.dirty = true;
                }
                self.l2_next(44);
            }
            44 => {
                if frames < 60 {
                    return;
                }
                let pid = self.lt().pid.clone();
                let v = self.pj.tl.views.entry(pid.clone()).or_default();
                if v.run != Some(None) {
                    v.run = Some(None);
                    v.init = false;
                    if let Some(l) = self.pj.tl.logs.get_mut(&pid) {
                        l.dirty = true;
                    }
                    return;
                }
                self.lt_shoot("live2-timeline.png");
                self.l2_next(50);
            }
            50 => {
                let be = self.be.clone();
                std::thread::spawn(move || {
                    be.stop_model();
                });
                self.l2_next(51);
            }
            51 => {
                let gone = self.be.lock().model.pid.is_none();
                if !gone {
                    fail_to!("model server stopped by Vabrik's stop path", 70, 90);
                }
                self.lt_check("model server stopped by Vabrik's stop path", true, String::new());
                self.l2_next(90);
            }
            90 => {
                self.l2_checks_end();
                self.l2_finish();
                self.l2_next(99);
            }
            99 => {
                let mut pids: Vec<u32> = self.be.lock().lives.values().map(|l| l.pid).collect();
                pids.extend(self.be.spawned_pids());
                self.lt().results.lock().unwrap().pids.extend(pids);
                self.lt().stage = 100;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => {}
        }
    }

    /// the checks read from the records at the end of phase 2 (rules log, hidden checks, gate, timeline)
    fn l2_checks_end(&mut self) {
        // swaps batched: while a Glimmer request waited, the ready ISTA card served the second chat without a swap
        let slog = self.be.sched_log();
        let nb = slog.iter().filter(|e| e["ev"] == json!("grant") && e["batched"] == json!(true)).count();
        let moment = self.l2().batch.clone();
        self.lt_check(&format!("model swaps batched: {} grant(s) of the loaded card while another card's request waited (scheduler log)", nb), nb > 0, moment.to_string());
        let p = self.lt_proj();
        let pid = self.lt().pid.clone();
        let (ta, tb) = (self.l2().task_a.clone(), self.l2().task_b.clone());
        let subs = p["subs"].as_array().cloned().unwrap_or_default();
        let board = p["board"].as_array().cloned().unwrap_or_default();
        let task = |t: &str| board.iter().find(|x| x["id"] == json!(t)).cloned().unwrap_or(json!({}));
        // approval rules: the owner's rule and its automatic yeses
        let rule = p["rules"].as_array().and_then(|a| a.iter().find(|r| r["by"] == json!("owner")).cloned()).unwrap_or(json!({}));
        let rid = str_of(&rule, "id").to_string();
        let log = p["ruleLog"].as_array().cloned().unwrap_or_default();
        let by_rule: Vec<&Value> = log.iter().filter(|e| e["rule"] == json!(rid)).collect();
        let first_rule_at = rule["at"].as_u64().unwrap_or(0);
        let later_subs: HashSet<String> = by_rule.iter().filter(|e| e["at"].as_u64().unwrap_or(0) > first_rule_at).filter_map(|e| e["sub"].as_str().map(String::from)).collect();
        self.lt_check(
            &format!("later edits were allowed automatically by the owner's rule {} and logged ({} automatic yeses, by {} later sub-agent(s))", rid, by_rule.len(), later_subs.len()),
            !rid.is_empty() && !by_rule.is_empty(),
            format!("rule {} log {}", rule, json!(log.iter().rev().take(5).collect::<Vec<_>>())),
        );
        // hidden checks: ordered, written by the judge on Glimmer, run on the coder's branch; the coder heard only a count
        let qwen = self.lt().qwen.clone();
        let glim = self.lt().glimmer.clone();
        for (name, t) in [("A", &ta), ("B", &tb)] {
            let h = task(t)["holdout"].clone();
            let runs = h["runs"].as_array().cloned().unwrap_or_default();
            self.lt_check(
                &format!("task {}: hidden checks ordered by the architect, written by {} on {}, {} run(s), last {} of {} ({})", name, str_of(&h, "checker"), str_of(&h, "checkerLabel"), runs.len(), runs.last().map(|r| r["passed"].clone()).unwrap_or(Value::Null), runs.last().map(|r| r["total"].clone()).unwrap_or(Value::Null), str_of(&h, "status")),
                h["required"] == json!(true)
                    && h["checkerModel"]["id"] == json!(glim)
                    && !runs.is_empty()
                    && subs.iter().filter(|s| s["board"] == json!(t) && str_of(s, "role") == "coder").all(|s| s["model"]["id"] == json!(qwen) && s["model"]["id"] != h["checkerModel"]["id"]),
                h.to_string(),
            );
        }
        let view = self.be.holdout_view(&pid, &ta).unwrap_or(json!({}));
        let failed_names: Vec<String> = view["runs"].as_array().map(|a| a.iter().flat_map(|r| r["failed"].as_array().cloned().unwrap_or_default()).map(|f| str_of(&f, "name").to_string()).filter(|n| n.len() > 3).collect()).unwrap_or_default();
        let coders_a: Vec<Value> = subs.iter().filter(|s| s["board"] == json!(ta) && str_of(s, "role") == "coder").cloned().collect();
        if failed_names.is_empty() {
            self.lt_check("task A: a hidden check failed on the first attempt (the fail path)", false, format!("no failed hidden check in {} run(s)", view["runs"].as_array().map(|a| a.len()).unwrap_or(0)));
        } else if let Some(retry) = coders_a.get(1) {
            let file = str_of(retry, "file").to_string();
            let first_user = std::fs::read_to_string(&file).unwrap_or_default().lines().find(|l| l.contains("\"role\":\"user\"")).unwrap_or("").to_string();
            let count_only = first_user.contains("hidden checks failed") && !failed_names.iter().any(|n| first_user.contains(n.as_str())) && !first_user.contains("CHECK PASS") && !first_user.contains("CHECK FAIL");
            self.lt_check(
                &format!("task A's retry coder heard only the count (\"... hidden checks failed\") and the architect's hint, never the failing checks' names ({})", failed_names.join(", ")),
                count_only,
                first_user.chars().take(1500).collect(),
            );
        } else {
            self.lt_check("task A: after the failing hidden checks the architect sent the task back to the coder", false, format!("{} coder attempt(s) on task A; holdout {}", coders_a.len(), task(&ta)["holdout"]));
        }
        // run_tests and the sign-off gate
        for (name, t) in [("A", &ta), ("B", &tb)] {
            let tt = task(t);
            let last = tt["tests"].as_array().and_then(|a| a.last()).cloned().unwrap_or(json!({}));
            self.lt_check(&format!("task {}: run_tests recorded on the board task ({} run(s), last pass = {}) and the task is {}", name, tt["tests"].as_array().map(|a| a.len()).unwrap_or(0), last["pass"], str_of(&tt, "status")), last["pass"] == json!(true) && str_of(&tt, "status") == "done", tt["tests"].to_string().chars().take(600).collect());
        }
        let sid = self.lt().sid.clone();
        let tools = self.lt().events.iter().filter(|e| e["t"] == json!("tool_end") && e["sid"] == json!(sid) && e["name"] == json!("sign_off")).map(|e| str_of(e, "text").to_string()).collect::<Vec<_>>();
        let is_ref = |t: &String| t.contains("Sign-off refused") || t.contains("Nothing was signed off") || t.contains("Not signed off");
        let refused = tools.iter().any(is_ref);
        self.lt_check(&format!("sign-off gate: {} sign_off call(s) in this window, {} refused (tests or hidden checks)", tools.len(), tools.iter().filter(|t| is_ref(t)).count()), refused, tools.join(" | ").chars().take(800).collect());
        // the timeline recorded the run
        let tl = self.be.cfg.state_dir.join("projects").join(format!("{}.timeline.jsonl", pid));
        let mut kinds: HashMap<String, u64> = HashMap::new();
        for l in std::fs::read_to_string(&tl).unwrap_or_default().lines() {
            if let Ok(v) = serde_json::from_str::<Value>(l) {
                *kinds.entry(str_of(&v, "k").to_string()).or_insert(0) += 1;
            }
        }
        let need = ["tool", "ask", "auto", "pass", "merge", "sign", "swap", "work", "queue", "mqq", "mqrun", "boot", "end"];
        let missing: Vec<&str> = need.iter().filter(|k| !kinds.contains_key(**k)).copied().collect();
        let mut kv: Vec<String> = kinds.iter().map(|(k, n)| format!("{} {}", k, n)).collect();
        kv.sort();
        self.lt_check(&format!("the Timeline log recorded the whole run across the restart ({})", kv.join(", ")), missing.is_empty(), format!("missing kinds: {:?}", missing));
        let mut h = self.l2().hand.clone();
        h["timelineKinds"] = json!(kinds);
        self.l2().hand = h;
    }

    /// measurements of this window's run into the phase report
    fn l2_finish(&mut self) {
        let p = self.lt_proj();
        let log = self.be.sched_log();
        let subs = p["subs"].as_array().cloned().unwrap_or_default();
        let lt = self.lt.as_ref().unwrap();
        let l2 = lt.v2.as_ref().unwrap();
        let mut role_of: HashMap<String, String> = HashMap::new();
        role_of.insert(l2.arch_sid.clone(), "architect".into());
        if !l2.chat2_sid.is_empty() {
            role_of.insert(l2.chat2_sid.clone(), "architect (chat 2)".into());
        }
        for s in &subs {
            if let Some(sid) = s["sid"].as_str() {
                role_of.insert(sid.to_string(), format!("{} ({})", str_of(s, "role"), str_of(s, "kind")));
            }
        }
        let mut loads = vec![];
        for (i, e) in log.iter().enumerate() {
            if e["ev"] == json!("start") {
                let card = str_of(e, "card");
                let t_start = e["t"].as_u64().unwrap_or(0);
                let ready = log[i..].iter().find(|x| x["ev"] == json!("ready") && x["card"] == json!(card)).and_then(|x| x["t"].as_u64());
                let stopped = if i > 0 && log[i - 1]["ev"] == json!("stopped") { Some(&log[i - 1]) } else { None };
                let release = stopped.and_then(|_| log[..i - 1].iter().rev().find(|x| x["ev"] == json!("release")).and_then(|x| x["t"].as_u64()));
                loads.push(json!({"card": card, "loadSeconds": ready.map(|r| (r - t_start) as f64 / 1000.0),
                    "stopSeconds": stopped.and_then(|s| s["t"].as_u64()).and_then(|s| release.map(|r| s.saturating_sub(r) as f64 / 1000.0)),
                    "swapSeconds": release.and_then(|r| ready.map(|x| (x.saturating_sub(r)) as f64 / 1000.0)),
                    "from": stopped.map(|s| s["card"].clone())}));
            }
        }
        let grants = log.iter().filter(|e| e["ev"] == json!("grant")).count();
        let batched: Vec<Value> = log.iter().filter(|e| e["ev"] == json!("grant") && e["batched"] == json!(true)).cloned().collect();
        let mut per: HashMap<String, (usize, f64, u64, f64)> = HashMap::new();
        for e in lt.events.iter().filter(|e| e["t"] == json!("msg_end")) {
            let role = role_of.get(str_of(e, "sid")).cloned().unwrap_or_else(|| format!("? {}", str_of(e, "sid")));
            let role = role.split(" (").next().unwrap_or("").to_string() + if role.contains("holdout") { " (checks)" } else if role.contains("(ask)") { " (review)" } else { "" };
            let tps = e["tps"].as_f64().unwrap_or(0.0);
            let outt = e["usage"]["output"].as_u64().unwrap_or(0);
            let x = per.entry(role).or_insert((0, 0.0, 0, 0.0));
            x.0 += 1;
            x.2 += outt;
            if tps > 0.0 {
                x.1 += tps * outt as f64;
                x.3 += outt as f64;
            }
        }
        let per_role: Vec<Value> = per.iter().map(|(r, x)| json!({"role": r, "messages": x.0, "outputTokens": x.2, "tpsWeighted": if x.3 > 0.0 { Some((x.1 / x.3 * 10.0).round() / 10.0) } else { None }})).collect();
        let steps: Vec<Value> = subs.iter().map(|s| json!({"id": s["id"], "role": s["role"], "kind": s["kind"], "board": s["board"], "model": s["modelLabel"], "status": s["status"], "error": s["error"],
            "queuedToStartSeconds": s["started"].as_u64().and_then(|st| s["created"].as_u64().map(|c| st.saturating_sub(c) as f64 / 1000.0)),
            "runSeconds": s["ended"].as_u64().and_then(|e| s["started"].as_u64().map(|st| e.saturating_sub(st) as f64 / 1000.0)),
            "changed": s["changed"], "worktree": s["worktree"], "resume": s["resume"], "resumedAs": s["resumedAs"],
            "task": str_of(s, "task").chars().take(500).collect::<String>(), "report": str_of(s, "report").chars().take(1200).collect::<String>()})).collect();
        let arch_tools: Vec<Value> = lt.events.iter().filter(|e| e["t"] == json!("tool_start") && (e["sid"] == json!(l2.arch_sid) || (!l2.chat2_sid.is_empty() && e["sid"] == json!(l2.chat2_sid)))).map(|e| json!({"at": e["at"], "sid": e["sid"], "name": e["name"], "args": e["args"].to_string().chars().take(300).collect::<String>()})).collect();
        let arch_results: Vec<Value> = lt.events.iter().filter(|e| e["t"] == json!("tool_end") && (e["sid"] == json!(l2.arch_sid) || (!l2.chat2_sid.is_empty() && e["sid"] == json!(l2.chat2_sid)))).map(|e| json!({"at": e["at"], "name": e["name"], "text": e["text"]})).collect();
        let report = json!({
            "phase": l2.phase, "when": now_ms(), "folder": lt.proj.to_string_lossy(), "cards": {"architect": lt.qwen, "coder": lt.qwen, "judge": lt.glimmer},
            "tasks": {"A": l2.task_a, "B": l2.task_b}, "prompts": l2.prompts, "loads": loads, "grants": grants, "batchedGrants": batched, "batchMoment": l2.batch,
            "perRole": per_role, "steps": steps, "architectTools": arch_tools, "architectResults": arch_results, "approvals": lt.approvals,
            "board": p["board"], "queue": p["queue"], "rules": p["rules"], "ruleLog": p["ruleLog"], "signoffs": p["signoffs"], "testRuns": p["testRuns"],
            "schedLog": log, "notes": l2.notes, "handoff": l2.hand, "runsLog": self.be.runs_log(),
            "events": lt.events.iter().filter(|e| e["t"] == json!("model") || e["t"] == json!("notice")).cloned().collect::<Vec<_>>(),
        });
        for l in &loads {
            println!("load {}", l);
        }
        for r in &per_role {
            println!("role {}", r);
        }
        println!("grants {} batched {}", grants, batched.len());
        self.lt().results.lock().unwrap().report = report;
    }
}
