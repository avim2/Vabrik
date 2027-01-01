// run_tests: the owner's test command for a project (set on the project page, e.g. `python test_slug.py` or
// `cargo test`). Every role may call the tool run_tests (sub-agents through runtests.ts, Claude's MCP list or the Gemini
// gate; the architect, orchestrator and dispatcher with their Vabrik tools), but Vabrik itself runs it: exactly the
// configured command (cmd /S /C "<command>"), in the caller's folder or worktree (the architect: the project folder, or a
// named sub-agent's / board task's copy), with the clean environment, a time limit (the process tree is killed when it
// runs over) and the output capped. The model cannot change the command: the tool takes no command, and no tool writes
// the setting. Each run is recorded on its board task (and the sub-agent, and the project's last runs).
// sign_off is gated on it (arch.rs): with a test command set, a task whose latest run (after its latest report) failed or
// never ran is signed off only with the architect's untested_reason, which goes on the board and into a header chip.
use crate::arch::ToolCtx;
use crate::core::Shared;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

pub const DEFAULT_TIMEOUT_S: u64 = 300;
pub const MAX_TIMEOUT_S: u64 = 3600;
const OUT_CAP: usize = 8000;
const KEEP_TASK_RUNS: usize = 20;
const KEEP_PROJECT_RUNS: usize = 50;

/// the project's test command and its time limit (seconds), if the owner set one
pub fn test_conf(rec: &Value) -> Option<(String, u64)> {
    let cmd = rec["tests"]["cmd"].as_str()?.trim();
    // (one that the architect named holds only as long as the project may go out: in one that stays on this PC the owner names it)
    if cmd.is_empty() || rec["tests"]["by"] == json!("architect") && rec["boundary"]["mode"] != json!("cloud-ok") {
        return None;
    }
    Some((cmd.to_string(), rec["tests"]["timeoutS"].as_u64().unwrap_or(DEFAULT_TIMEOUT_S).clamp(1, MAX_TIMEOUT_S)))
}

/// long output: the start and the end (failures are usually at the end), with what was cut said in the middle
pub fn cap_output(s: &str) -> String {
    let n = s.chars().count();
    if n <= OUT_CAP {
        return s.to_string();
    }
    let head: String = s.chars().take(1500).collect();
    let tail: String = s.chars().skip(n - (OUT_CAP - 1500)).collect();
    format!("{}\n...[{} characters cut by Vabrik]...\n{}", head, n - OUT_CAP, tail)
}

/// what a command left behind gets this long to end by itself
const LEFT: std::time::Duration = std::time::Duration::from_secs(2);
/// so much of the beginning and of the end is kept while it is read: a test that prints without end must not fill the memory
const HEAD: usize = 64 << 10;
const TAIL: usize = 1 << 20;
struct Kept {
    head: Vec<u8>,
    tail: Vec<u8>,
    cut: usize,
    /// so much of the end is kept
    most: usize,
}
impl Kept {
    fn add(&mut self, b: &[u8]) {
        let n = b.len().min(HEAD - self.head.len());
        self.head.extend_from_slice(&b[..n]);
        self.tail.extend_from_slice(&b[n..]);
        if self.tail.len() / 2 > self.most {
            let n = self.tail.len() - self.most;
            self.tail.drain(..n);
            self.cut += n;
        }
    }
    fn text(&self) -> String {
        let l = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        if self.cut == 0 { l(&[&self.head[..], &self.tail].concat()) } else { format!("{}\n...[{} MB cut by Vabrik]...\n{}", l(&self.head), (self.cut >> 20).max(1), l(&self.tail)) }
    }
}
/// one of the two pipes of a command, read on the side: what came so far can be had at any time
struct Heard(Arc<std::sync::Mutex<Kept>>, std::sync::mpsc::Receiver<()>);
impl Heard {
    fn listen(from: Option<impl std::io::Read + Send + 'static>, most: usize) -> Heard {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let kept = Arc::new(std::sync::Mutex::new(Kept { head: vec![], tail: vec![], cut: 0, most }));
        let k = kept.clone();
        std::thread::spawn(move || {
            let _over = tx;
            let Some(mut f) = from else { return };
            let mut b = vec![0u8; 64 << 10];
            while let Ok(n @ 1..) = f.read(&mut b) {
                k.lock().unwrap_or_else(|e| e.into_inner()).add(&b[..n]);
            }
        });
        Heard(kept, rx)
    }
    /// is the pipe closed? Waits until then
    fn over(&self, until: std::time::Instant) -> bool {
        self.1.recv_timeout(until.saturating_duration_since(std::time::Instant::now())) != Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    }
    fn text(&self) -> String {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).text()
    }
    fn whole(&self) -> Vec<u8> {
        let k = self.0.lock().unwrap_or_else(|e| e.into_inner());
        [&k.head[..], &k.tail].concat()
    }
}
/// A program's whole answer, for one that talks to a host: it may wait for somebody (a passphrase, a sign-in window) who is not there, so it has
/// `ms` and no longer. What it gave out, and what it complained of; Err: it did not start, or its time was over
pub(crate) fn answer_in(cmd: &mut std::process::Command, ms: u64) -> Result<std::process::Output, String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let all = crate::os::Pack::of(&child);
    let (o, e) = (Heard::listen(child.stdout.take(), usize::MAX), Heard::listen(child.stderr.take(), usize::MAX));
    let until = std::time::Instant::now() + std::time::Duration::from_millis(ms);
    let status = loop {
        if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        if std::time::Instant::now() > until {
            all.end();
            let _ = child.wait();
            return Err(format!("{} minutes were not enough, so it was ended. Perhaps it waited for a passphrase or a sign-in.", (ms / 60_000).max(1)));
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    };
    // (something it left behind may hold the pipes: what was said is there)
    let left = std::time::Instant::now() + LEFT;
    let _ = (o.over(left), e.over(left));
    Ok(std::process::Output { status, stdout: o.whole(), stderr: e.whole() })
}

/// run the command once: exit code, pass (exit 0 and not timed out), output (stdout then stderr), time
pub fn exec(cfg: &Config, cmd: &str, cwd: &Path, timeout_ms: u64) -> Value {
    exec_env(cfg, cmd, cwd, timeout_ms, &[])
}

/// `exec` with extra environment variables (the hidden checks: the working copy on PYTHONPATH)
pub fn exec_env(cfg: &Config, cmd: &str, cwd: &Path, timeout_ms: u64, extra: &[(String, String)]) -> Value {
    exec_until(cfg, cmd, cwd, timeout_ms, extra, &|| false)
}

/// the same, given up when `stop` says so
pub fn exec_until(cfg: &Config, cmd: &str, cwd: &Path, timeout_ms: u64, extra: &[(String, String)], stop: &dyn Fn() -> bool) -> Value {
    let started = now_ms();
    let mut c = crate::os::typed(cmd);
    c.current_dir(cwd);
    apply_clean_env(&mut c, cfg);
    for (k, v) in extra {
        c.env(k, v);
    }
    // a test run should not leave byte-code caches in a worktree that Vabrik commits
    c.env("PYTHONDONTWRITEBYTECODE", "1");
    // the program named first comes from PATH, never from the (model-written) folder: a planted python.cmd in a worktree
    // must not stand in for `python`. A script in the folder is named with its path: .\check.cmd
    c.env("NoDefaultCurrentDirectoryInExePath", "1");
    hidden(&mut c);
    let child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let mut child = match child {
        Ok(ch) => ch,
        Err(e) => return json!({"exit": null, "pass": false, "timedOut": false, "ms": 0, "output": format!("Vabrik could not start the test command: {}", e)}),
    };
    let pid = child.id();
    // whatever the tests start ends with the app at the latest
    crate::store::tie_to_app(pid);
    let all = crate::os::Pack::of(&child);
    let (o, e) = (Heard::listen(child.stdout.take(), TAIL), Heard::listen(child.stderr.take(), TAIL));
    let (mut timed_out, mut stopped) = (false, false);
    let code = loop {
        if let Ok(Some(st)) = child.try_wait() {
            break st.code();
        }
        stopped = stop();
        // (a clock that is set back meanwhile makes it longer, not endless)
        if stopped || now_ms().saturating_sub(started) > timeout_ms {
            timed_out = !stopped;
            all.end();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    };
    // (a program that the command left behind holds the pipes open, a server for hours: it is not waited for, and goes too)
    let until = std::time::Instant::now() + LEFT;
    if !(o.over(until) && e.over(until)) {
        all.end();
        let until = std::time::Instant::now() + LEFT;
        let _ = (o.over(until), e.over(until));
    }
    let (out, err) = (o.text(), e.text());
    let mut text = out;
    if !err.trim().is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&err);
    }
    if timed_out {
        text.push_str(&format!("\n[Vabrik stopped the test command after {} s: over the project's time limit]", timeout_ms / 1000));
    }
    let mut r = json!({"exit": code, "pass": !timed_out && code == Some(0), "timedOut": timed_out, "ms": now_ms().saturating_sub(started), "output": cap_output(text.trim_end())});
    if stopped {
        r["stopped"] = json!(true);
    }
    r
}

/// when a task's report came in last (a test run before it does not count for that work)
fn last_report_at(t: &Value) -> u64 {
    t["reports"].as_array().map(|a| a.iter().filter_map(|r| r["at"].as_u64()).max().unwrap_or(0)).unwrap_or(0)
}

/// the sub-agent whose report came in last
fn last_report_sub(t: &Value) -> Option<String> {
    t["reports"].as_array().and_then(|a| a.iter().max_by_key(|r| r["at"].as_u64().unwrap_or(0))).and_then(|r| r["sub"].as_str().map(String::from))
}

/// why a task may not be signed off without a reason: its latest run (after its latest report, or made by the sub-agent
/// that wrote that report while it worked) failed, or none ran
pub fn untested_why(t: &Value) -> Option<String> {
    let after = last_report_at(t);
    let by = last_report_sub(t);
    let counts = |r: &&Value| r["at"].as_u64().unwrap_or(0) >= after || (by.is_some() && r["sub"].as_str() == by.as_deref());
    let runs: Vec<&Value> = t["tests"].as_array().map(|a| a.iter().filter(counts).collect()).unwrap_or_default();
    match runs.last() {
        None if t["tests"].as_array().map(|a| !a.is_empty()).unwrap_or(false) => Some("its tests last ran before its latest report".into()),
        None => Some("run_tests never ran for it".into()),
        Some(r) if r["pass"] == json!(true) => None,
        Some(r) if r["timedOut"] == json!(true) => Some("its latest run_tests timed out".into()),
        Some(r) => Some(format!("its latest run_tests failed (exit {})", r["exit"].as_i64().map(|c| c.to_string()).unwrap_or_else(|| "none".into()))),
    }
}

impl Shared {
    /// the owner sets (or clears, with an empty command) the project's test command; no model can
    pub fn project_tests_set(self: &Arc<Self>, pid: &str, cmd: &str, timeout_s: u64) -> Result<Value, String> {
        let cmd = cmd.trim();
        if cmd.contains('\n') || cmd.contains('\r') {
            return Err("The test command is one line.".into());
        }
        if cmd.chars().count() > 1000 {
            return Err("The test command is too long (1000 characters at most).".into());
        }
        let timeout_s = if timeout_s == 0 { DEFAULT_TIMEOUT_S } else { timeout_s.clamp(5, MAX_TIMEOUT_S) };
        let c2 = cmd.to_string();
        self.with_proj(pid, |r| {
            // (only the time was changed: the command that was found stays)
            if c2.is_empty() && crate::tested::found(r) {
                r["tests"]["timeoutS"] = json!(timeout_s);
                return Ok(());
            }
            let old = r["tests"].clone();
            if !r["testsHistory"].is_array() {
                r["testsHistory"] = json!([]);
            }
            r["testsHistory"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": "owner", "before": old}));
            // (taken out by the owner: no model puts one there again, autoteam.rs)
            if r["auto"].is_object() {
                r["auto"]["noCmd"] = json!(c2.is_empty() && !old.is_null());
                r["auto"]["last"] = Value::Null;
            }
            r["tests"] = if c2.is_empty() { Value::Null } else { json!({"cmd": c2, "timeoutS": timeout_s, "setAt": now_ms(), "by": "owner"}) };
            Ok(())
        })?;
        self.project_get(pid)
    }

    /// the owner has read the untested sign-offs (the header chip goes; the board keeps them)
    pub fn project_waivers_seen(self: &Arc<Self>, pid: &str) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            if let Some(a) = r["testWaivers"].as_array_mut() {
                for w in a.iter_mut() {
                    w["seen"] = json!(true);
                }
            }
            Ok(())
        })?;
        self.project_get(pid)
    }

    /// the run_tests tool: where it runs and which board task it is recorded on, then run and record
    pub(crate) fn run_tests_tool(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let err = |t: String| json!({"text": t, "isError": true, "taskIds": []});
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return err("The project is gone.".into()) };
        let Some((cmd, tmo)) = test_conf(&rec) else {
            return err("This project has no tests that Vabrik knows of yet. It finds them by itself once they lie where the language keeps them; only the owner can name another command (the project's Settings page, More options). If you may run commands, build and try your work with one instead; if not, say in your report that no tests could be run.".into());
        };
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let subs = rec["subs"].as_array().cloned().unwrap_or_default();
        let find_sub = |id: &str| subs.iter().find(|s| s["id"] == json!(id)).cloned();
        // a sub-agent's copy: its worktree while it exists, else the project folder
        let copy_of = |s: &Value| -> Option<PathBuf> {
            if s["worktree"].is_object() && s["worktree"]["discarded"] != json!(true) {
                let p = PathBuf::from(str_of(&s["worktree"], "path"));
                if p.is_dir() {
                    return Some(p);
                }
            }
            None
        };
        let (cwd, task, sub): (PathBuf, Option<String>, Option<String>) = if let Some((sid, cwd)) = &ctx.sub {
            // a sub-agent: its own folder, its own board task (it cannot name another)
            // (a judge tests the piece it judges, so that task: judged.rs)
            let t = find_sub(sid).and_then(|s| if s["of"].is_string() { find_sub(str_of(&s, "of")) } else { Some(s) }).and_then(|s| s["board"].as_str().map(String::from));
            (cwd.clone(), t, Some(sid.clone()))
        } else {
            let want_task = p["task"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let want_sub = p["sub"].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            if let Some(sid) = &want_sub {
                let Some(s) = find_sub(sid) else { return err(format!("No sub-agent {} on this project.", sid)) };
                let t = want_task.clone().or_else(|| s["board"].as_str().map(String::from));
                (copy_of(&s).unwrap_or_else(|| folder.clone()), t, Some(sid.clone()))
            } else if let Some(tid) = &want_task {
                let Some(t) = rec["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(tid))).cloned() else {
                    return err(format!("No board task {}.", tid));
                };
                // the task's diff (its writer's copy), else its latest sub-agent's copy, else the folder
                let s = t["diff"]["sub"].as_str().map(String::from).or_else(|| t["subs"].as_array().and_then(|a| a.last()).and_then(|x| x.as_str().map(String::from)));
                let w = s.as_deref().and_then(find_sub).and_then(|s| copy_of(&s));
                (w.unwrap_or_else(|| folder.clone()), Some(tid.clone()), s)
            } else {
                (folder.clone(), None, None)
            }
        };
        if !cwd.is_dir() {
            return err(format!("The folder to test is gone: {}", cwd.display()));
        }
        let by = match &ctx.sub {
            Some((sid, _)) => find_sub(sid).map(|s| str_of(&s, "role").to_string()).unwrap_or_else(|| "sub-agent".into()),
            None => ctx.role.clone(),
        };
        let mut run = exec(&self.cfg, &cmd, &cwd, tmo * 1000);
        run["at"] = json!(now_ms());
        run["cmd"] = json!(cmd);
        run["cwd"] = json!(cwd.to_string_lossy());
        run["by"] = json!(by);
        run["sub"] = json!(sub);
        run["task"] = json!(task);
        self.record_test_run(&ctx.pid, &run);
        let pass = run["pass"] == json!(true);
        {
            // the run timeline: passed / failed on the caller's lane, pointing at the task and the copy it tested
            let mut stub = self.tl_ctx_stub(ctx);
            if run["task"].is_string() {
                stub["task"] = run["task"].clone();
            }
            let x = if run["timedOut"] == json!(true) { "tests timed out".to_string() } else if pass { "tests passed".to_string() } else { format!("tests failed (exit {})", run["exit"].as_i64().map(|c| c.to_string()).unwrap_or_else(|| "none".into())) };
            let out = str_of(&run, "output");
            let tail: String = out.chars().rev().take(800).collect::<Vec<_>>().into_iter().rev().collect();
            self.tl(&ctx.pid, crate::timeline::mark(&stub, if pass { "pass" } else { "fail" }, &x, json!({"cmd": run["cmd"], "exit": run["exit"], "ms": run["ms"], "timedOut": run["timedOut"], "tested": run["sub"], "output": tail})));
        }
        let head = if run["timedOut"] == json!(true) {
            format!("run_tests TIMED OUT after {} s (the limit the owner set)", tmo)
        } else {
            format!("run_tests {} (exit {}, {:.1} s)", if pass { "PASSED" } else { "FAILED" }, run["exit"].as_i64().map(|c| c.to_string()).unwrap_or_else(|| "none".into()), run["ms"].as_u64().unwrap_or(0) as f64 / 1000.0)
        };
        let rec_on = match &task {
            Some(t) => format!("Recorded on board task {}.", t),
            None => "Not recorded on a board task (name task or sub to test a task's work).".into(),
        };
        let text = format!("{}\nCommand ({}): {}\nFolder: {}\n{}\n--- output ---\n{}", head, if crate::tested::found(&rec) { "found by Vabrik" } else if rec["tests"]["by"] == json!("architect") { "named by the architect" } else { "the owner's" }, cmd, cwd.display(), rec_on, str_of(&run, "output"));
        json!({"text": text, "isError": false, "taskIds": task.map(|t| vec![t]).unwrap_or_default(), "pass": pass})
    }

    /// one run on its board task (with a history line), its sub-agent and the project's last runs
    pub(crate) fn record_test_run(self: &Arc<Self>, pid: &str, run: &Value) {
        let pass = run["pass"] == json!(true);
        let line = format!(
            "run_tests {} by the {}{}",
            if run["timedOut"] == json!(true) { "timed out".to_string() } else if pass { "passed".to_string() } else { format!("failed (exit {})", run["exit"].as_i64().map(|c| c.to_string()).unwrap_or_else(|| "none".into())) },
            str_of(run, "by"),
            run["sub"].as_str().map(|s| format!(" ({})", s)).unwrap_or_default()
        );
        let _ = self.with_proj(pid, |r| {
            let short = {
                let mut s = run.clone();
                s["output"] = json!(str_of(run, "output").chars().rev().take(4000).collect::<Vec<_>>().into_iter().rev().collect::<String>());
                s
            };
            if let Some(tid) = run["task"].as_str() {
                if let Some(t) = crate::board::task_mut(r, tid) {
                    if !t["tests"].is_array() {
                        t["tests"] = json!([]);
                    }
                    let a = t["tests"].as_array_mut().unwrap();
                    a.push(short.clone());
                    let n = a.len();
                    if n > KEEP_TASK_RUNS {
                        a.drain(..n - KEEP_TASK_RUNS);
                    }
                    crate::board::push_hist(t, "vabrik", &line);
                }
            }
            if let Some(sid) = run["sub"].as_str() {
                if let Some(s) = r["subs"].as_array_mut().and_then(|a| a.iter_mut().find(|s| s["id"] == json!(sid))) {
                    s["lastTests"] = json!({"at": run["at"], "pass": pass, "exit": run["exit"], "timedOut": run["timedOut"], "by": run["by"]});
                }
            }
            if !r["testRuns"].is_array() {
                r["testRuns"] = json!([]);
            }
            let a = r["testRuns"].as_array_mut().unwrap();
            a.push(short);
            let n = a.len();
            if n > KEEP_PROJECT_RUNS {
                a.drain(..n - KEEP_PROJECT_RUNS);
            }
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untested_rules() {
        let t = json!({"reports": [{"at": 100}], "tests": []});
        assert!(untested_why(&t).unwrap().contains("never ran"));
        let t = json!({"reports": [{"at": 100}], "tests": [{"at": 50, "pass": true}]});
        assert!(untested_why(&t).unwrap().contains("before its latest report"));
        let t = json!({"reports": [{"at": 100}], "tests": [{"at": 150, "pass": false, "exit": 1}]});
        assert!(untested_why(&t).unwrap().contains("failed (exit 1)"));
        let t = json!({"reports": [{"at": 100}], "tests": [{"at": 150, "pass": false, "exit": 1}, {"at": 160, "pass": true, "exit": 0}]});
        assert!(untested_why(&t).is_none());
        // the reporting sub-agent's own run while it worked counts for its report; another sub-agent's earlier run does not
        let t = json!({"reports": [{"at": 100, "sub": "sub-a"}], "tests": [{"at": 90, "pass": true, "sub": "sub-a"}]});
        assert!(untested_why(&t).is_none());
        let t = json!({"reports": [{"at": 100, "sub": "sub-b"}], "tests": [{"at": 90, "pass": true, "sub": "sub-a"}]});
        assert!(untested_why(&t).is_some());
        let t = json!({"tests": [{"at": 1, "pass": false, "timedOut": true}]});
        assert!(untested_why(&t).unwrap().contains("timed out"));
        let long = "x".repeat(20000);
        let c = cap_output(&long);
        assert!(c.chars().count() < 8100 && c.contains("characters cut"));
        assert!(test_conf(&json!({"tests": {"cmd": "  "}})).is_none());
        assert_eq!(test_conf(&json!({"tests": {"cmd": "cargo test", "timeoutS": 99999}})), Some(("cargo test".to_string(), MAX_TIMEOUT_S)));
    }
    /// a test that starts a server and leaves it: the run is over with the test, and the server goes
    #[test]
    fn what_a_command_leaves_behind_is_not_waited_for() {
        let (cfg, d, repo) = crate::saved::tests::place("left");
        let cmd = if cfg!(windows) { "start /b ping -n 40 127.0.0.1 & echo done" } else { "sleep 40 & echo done" };
        let t = std::time::Instant::now();
        let r = exec(&cfg, cmd, &repo, 60_000);
        assert!(r["pass"] == json!(true) && str_of(&r, "output").contains("done") && t.elapsed().as_secs() < 20, "{} {:?}", r, t.elapsed());
        // and one that never ends is over with its time, whatever it started
        let cmd = if cfg!(windows) { "ping -n 40 127.0.0.1" } else { "sleep 40" };
        let t = std::time::Instant::now();
        let r = exec(&cfg, cmd, &repo, 1000);
        assert!(r["timedOut"] == json!(true) && t.elapsed().as_secs() < 20, "{}", r);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_test_that_prints_without_end_does_not_fill_the_memory() {
        let mut k = Kept { head: vec![], tail: vec![], cut: 0, most: TAIL };
        k.add(b"the first line\n");
        for _ in 0..200 {
            k.add(&vec![b'x'; 64 << 10]);
            assert!(k.head.len() + k.tail.len() <= HEAD + 2 * TAIL + (64 << 10));
        }
        k.add(b"\nthe last line");
        let t = k.text();
        assert!(t.starts_with("the first line") && t.ends_with("the last line") && t.contains("MB cut by Vabrik"));
    }
    /// only the time is changed: the command that was found stays
    #[test]
    fn another_time_for_the_command_that_was_found() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("time");
        let be = team(cfg, &repo);
        be.with_proj(pid(), |r| { r["tests"] = json!({"cmd": "cargo test", "timeoutS": 300, "by": "found"}); Ok(()) }).unwrap();
        be.project_tests_set(pid(), "", 900).unwrap();
        assert_eq!((&rec(&be)["tests"]["cmd"], &rec(&be)["tests"]["timeoutS"]), (&json!("cargo test"), &json!(900)));
        be.project_tests_set(pid(), "make check", 60).unwrap();
        be.project_tests_set(pid(), "", 60).unwrap();
        assert!(rec(&be)["tests"].is_null());
        let _ = std::fs::remove_dir_all(&d);
    }
    /// a program that talks to a host and waits for somebody who is not there
    #[test]
    fn one_that_waits_for_a_password_is_not_waited_for() {
        let (cmd, a): (&str, &[&str]) = if cfg!(windows) { ("ping", &["-n", "40", "127.0.0.1"]) } else { ("sleep", &["40"]) };
        let t = std::time::Instant::now();
        assert!(answer_in(crate::util::hidden(std::process::Command::new(cmd).args(a)), 700).unwrap_err().contains("not enough") && t.elapsed().as_secs() < 20);
        let (cmd, a): (&str, &[&str]) = if cfg!(windows) { ("cmd", &["/c", "echo yes"]) } else { ("sh", &["-c", "echo yes"]) };
        let o = answer_in(crate::util::hidden(std::process::Command::new(cmd).args(a)), 20_000).unwrap();
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "yes");
    }
}
