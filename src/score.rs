// Scoreboard and role suggestions. Every finished task
// leaves one record: model, provider, role, kind, the run_tests result, the holdout result, the review verdict, whether the
// architect accepted it, time, tokens and cost. Records are app-wide (state\scoreboard.json) and carry their project, so
// the Score tab shows one project or all of them.
//
// Suggestions: the roster's model picker ranks models for the role's kind (inferred from the role's name, job and
// contract) by measured pass rate, with the sample count, a confidence label and the typical time and cost. With no
// measurements a model is shown from the owner's note on it (when the note speaks to the kind) or from a built-in prior,
// labelled "prior, not measured". Nothing is ever picked automatically.
//
// Test packs: a folder of known-answer tasks (one folder per task: TASK.md + check.cmd, on Linux check.sh; see testpacks\README.md). "Try
// this roster on a test pack" runs the roster on each task in a scratch git repository and records the check's result
// (source "test-pack").
use crate::core::Shared;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

static LOCK: Mutex<()> = Mutex::new(());
const KEEP: usize = 5000;
pub const KINDS: [&str; 6] = ["code", "review", "reading", "design", "writing", "other"];

pub fn file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("scoreboard.json")
}
pub fn load(cfg: &Config) -> Vec<Value> {
    crate::store::read_state(&file(cfg), Value::is_object).and_then(|v| v["records"].as_array().cloned()).unwrap_or_default()
}
fn save(cfg: &Config, recs: &[Value]) {
    let _ = crate::store::save_state(&file(cfg), &json!({"records": recs}));
}

/// a pass: accepted by the architect (or the check, for a test pack) and nothing that checked it said it was wrong
pub fn passed(r: &Value) -> bool {
    r["accepted"] == json!(true) && r["tests"] != json!("fail") && !matches!(str_of(r, "holdout"), "failed" | "fail") && r["verdict"] != json!("REJECT")
}

/// the lower bound of the 95% Wilson interval: a rate that also says how sure it is
pub fn wilson_low(k: usize, n: usize) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let (k, n, z) = (k as f64, n as f64, 1.96f64);
    let p = k / n;
    let d = 1.0 + z * z / n;
    ((p + z * z / (2.0 * n)) - z * ((p * (1.0 - p) + z * z / (4.0 * n)) / n).sqrt()) / d
}
pub fn confidence(n: usize) -> &'static str {
    match n {
        0 => "none",
        1..=4 => "low",
        5..=19 => "medium",
        _ => "high",
    }
}

/// a role's kind of work, from its name, job and contract (the same words the board uses for a task's kind)
pub fn role_kind(role: &Value, contract: Option<&Value>) -> &'static str {
    let text = format!("{} {} {}", str_of(role, "name"), str_of(role, "job"), contract.map(|c| str_of(c, "done").to_string()).unwrap_or_default());
    let k = crate::board::kind_guess(&text, role, "delegate");
    if k == "other" {
        let t = text.to_lowercase();
        if t.contains("plan") || t.contains("architect") {
            return "design";
        }
    }
    k
}

/// built-in priors (never measured; shown as such): a rough expectation per model family and kind
pub fn prior(model_key: &str, kind: &str) -> f64 {
    let k = model_key.to_lowercase();
    let base = if k.contains("mythos") || k.contains("opus") || k.contains("gpt") && (k.contains("astra") || k.contains("sol")) {
        0.85
    } else if k.contains("sonnet") || k.contains("gpt") && k.contains("terra") {
        0.8
    } else if k.contains("neon-high") || k.contains("gemini") && !k.contains("low") {
        0.75
    } else if k.contains("haiku") || k.contains("neon-low") || k.contains("gpt") && k.contains("luna") {
        0.65
    } else if k.starts_with("local/") {
        0.55
    } else {
        0.5
    };
    let adj = match kind {
        "reading" => 0.05,
        "review" if k.starts_with("local/") => -0.05,
        _ => 0.0,
    };
    ((base + adj) as f64).clamp(0.05, 0.95)
}

const KIND_WORDS: [(&str, &[&str]); 5] = [
    ("code", &["code", "coding", "coder", "implement", "program", "bug", "fix", "rust", "python"]),
    ("review", &["review", "judge", "verdict", "critic", "check"]),
    ("reading", &["read", "summar", "research", "survey", "find"]),
    ("design", &["design", "plan", "architect"]),
    ("writing", &["writ", "doc", "prose", "readme"]),
];

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Some(v[v.len() / 2])
}

/// models ranked for a kind: measured ones first (by the Wilson lower bound, then the sample count), then the ones the
/// owner's note speaks to, then priors. `pid` limits the measurements to one project.
pub fn rank(records: &[Value], kind: &str, pid: Option<&str>, catalogue: &[Value]) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    let models: Vec<Value> = catalogue.iter().filter(|m| m["enabled"] == json!(true)).cloned().collect();
    let key_of = |m: &Value| format!("{}/{}", str_of(m, "provider"), str_of(m, "id"));
    let mut keys: Vec<String> = models.iter().map(key_of).collect();
    for r in records {
        let k = format!("{}/{}", str_of(&r["model"], "provider"), str_of(&r["model"], "id"));
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    for k in keys {
        let mine: Vec<&Value> = records
            .iter()
            .filter(|r| format!("{}/{}", str_of(&r["model"], "provider"), str_of(&r["model"], "id")) == k && str_of(r, "kind") == kind && pid.map(|p| r["pid"] == json!(p)).unwrap_or(true))
            .collect();
        let m = models.iter().find(|m| key_of(m) == k);
        let label = m.map(|m| str_of(m, "label").to_string()).or_else(|| mine.first().map(|r| str_of(r, "modelLabel").to_string())).unwrap_or_else(|| k.clone());
        let provider = k.split('/').next().unwrap_or("").to_string();
        let n = mine.len();
        if n > 0 {
            let pass = mine.iter().filter(|r| passed(r)).count();
            let ms = median(mine.iter().filter_map(|r| r["ms"].as_f64()).collect());
            let cost = median(mine.iter().filter_map(|r| r["costUsd"].as_f64()).collect());
            out.push(json!({"key": k, "label": label, "provider": provider, "n": n, "pass": pass, "rate": pass as f64 / n as f64, "low": wilson_low(pass, n),
                "confidence": confidence(n), "medianMs": ms, "medianCost": cost, "basis": "measured",
                "packs": mine.iter().filter(|r| r["source"] == json!("test-pack")).count()}));
            continue;
        }
        let Some(m) = m else { continue };
        let note = str_of(m, "ownerNote").trim().to_string();
        let words = KIND_WORDS.iter().find(|(kk, _)| *kk == kind).map(|(_, w)| *w).unwrap_or(&[]);
        let low = note.to_lowercase();
        if !note.is_empty() && words.iter().any(|w| low.contains(w)) {
            let neg = ["not ", "bad", "poor", "weak", "avoid", "never"].iter().any(|x| low.contains(x));
            out.push(json!({"key": k, "label": label, "provider": provider, "n": 0, "basis": "owner-note", "confidence": "none", "note": note.chars().take(160).collect::<String>(),
                "prior": if neg { 0.3 } else { 0.7 }, "trust": m["trust"]}));
        } else {
            out.push(json!({"key": k, "label": label, "provider": provider, "n": 0, "basis": "prior", "confidence": "none", "prior": prior(&k, kind), "note": "prior, not measured"}));
        }
    }
    let order = |v: &Value| match str_of(v, "basis") {
        "measured" => 0,
        "owner-note" => 1,
        _ => 2,
    };
    out.sort_by(|a, b| {
        order(a).cmp(&order(b)).then_with(|| {
            let (x, y) = if order(a) == 0 { (a["low"].as_f64().unwrap_or(0.0), b["low"].as_f64().unwrap_or(0.0)) } else { (a["prior"].as_f64().unwrap_or(0.0), b["prior"].as_f64().unwrap_or(0.0)) };
            y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal).then_with(|| b["n"].as_u64().cmp(&a["n"].as_u64()))
        })
    });
    out
}

/// per model and kind: the scoreboard table
pub fn table(records: &[Value], pid: Option<&str>) -> Vec<Value> {
    let mut groups: Vec<(String, String, Vec<&Value>)> = vec![];
    for r in records.iter().filter(|r| pid.map(|p| r["pid"] == json!(p)).unwrap_or(true)) {
        let k = format!("{}/{}", str_of(&r["model"], "provider"), str_of(&r["model"], "id"));
        let kind = str_of(r, "kind").to_string();
        match groups.iter_mut().find(|g| g.0 == k && g.1 == kind) {
            Some(g) => g.2.push(r),
            None => groups.push((k, kind, vec![r])),
        }
    }
    let mut out: Vec<Value> = groups
        .into_iter()
        .map(|(k, kind, rs)| {
            let n = rs.len();
            let pass = rs.iter().filter(|r| passed(r)).count();
            json!({"key": k, "label": str_of(rs[0], "modelLabel"), "provider": str_of(&rs[0]["model"], "provider"), "kind": kind, "n": n, "pass": pass,
                "rate": pass as f64 / n as f64, "low": wilson_low(pass, n), "confidence": confidence(n),
                "medianMs": median(rs.iter().filter_map(|r| r["ms"].as_f64()).collect()), "medianCost": median(rs.iter().filter_map(|r| r["costUsd"].as_f64()).collect()),
                "tokens": rs.iter().filter_map(|r| r["tokens"].as_u64()).sum::<u64>(), "packs": rs.iter().filter(|r| r["source"] == json!("test-pack")).count()})
        })
        .collect();
    out.sort_by(|a, b| str_of(a, "kind").cmp(str_of(b, "kind")).then_with(|| b["low"].as_f64().unwrap_or(0.0).partial_cmp(&a["low"].as_f64().unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal)));
    out
}

/// one test-pack task: TASK.md (optional "kind:", "role:" and "timeout:" lines at the top) and check.cmd
pub struct PackTask {
    pub name: String,
    pub dir: PathBuf,
    pub text: String,
    pub kind: String,
    pub role: Option<String>,
    pub timeout_s: u64,
}
pub fn read_pack(dir: &Path) -> Result<Vec<PackTask>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("Vabrik cannot read the test pack {}: {}", dir.display(), e))?;
    let mut v = vec![];
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_dir() || !p.join("TASK.md").is_file() {
            continue;
        }
        let check = &crate::os::CHECK[2..];
        if !p.join(check).is_file() {
            return Err(format!("{} has TASK.md but no {} (each task needs both).", p.display(), check));
        }
        let text = std::fs::read_to_string(p.join("TASK.md")).unwrap_or_default();
        let mut kind = "code".to_string();
        let mut role = None;
        let mut timeout_s = 600;
        for ln in text.lines().take(8) {
            let l = ln.trim();
            if let Some(x) = l.strip_prefix("kind:") {
                let x = x.trim().to_lowercase();
                if KINDS.contains(&x.as_str()) {
                    kind = x;
                }
            } else if let Some(x) = l.strip_prefix("role:") {
                role = Some(x.trim().to_string()).filter(|s| !s.is_empty());
            } else if let Some(x) = l.strip_prefix("timeout:") {
                timeout_s = x.trim().trim_end_matches('s').parse().unwrap_or(600).clamp(10, 7200);
            }
        }
        v.push(PackTask { name: e.file_name().to_string_lossy().into_owned(), dir: p, text, kind, role, timeout_s });
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
    if v.is_empty() {
        return Err(format!("{} holds no task folders (each needs TASK.md and {}).", dir.display(), &crate::os::CHECK[2..]));
    }
    Ok(v)
}

pub(crate) fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let p = e.path();
        let d = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &d)?;
        } else {
            std::fs::copy(&p, &d)?;
        }
    }
    Ok(())
}

impl Shared {
    pub fn score_records(&self) -> Vec<Value> {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        load(&self.cfg)
    }
    fn score_upsert(&self, rec: Value) {
        {
            let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut all = load(&self.cfg);
            all.retain(|r| !(r["pid"] == rec["pid"] && r["task"] == rec["task"] && r["source"] == rec["source"]));
            all.push(rec);
            let n = all.len();
            if n > KEEP {
                all.drain(..n - KEEP);
            }
            save(&self.cfg, &all);
        }
        self.emit_score();
    }
    pub fn emit_score(&self) {
        let recs = self.score_records();
        self.emit(json!({"t": "scoreboard", "records": recs}));
    }

    /// a board task reached an end (signed off, failed, refused): its record on the scoreboard
    pub(crate) fn score_task(&self, pid: &str, tid: &str) {
        let (rec, subs, pname) = {
            let c = self.lock();
            let Some(r) = c.projects.recs.get(pid) else { return };
            let Some(t) = r["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(tid))).cloned() else { return };
            (t, r["subs"].as_array().cloned().unwrap_or_default(), str_of(r, "name").to_string())
        };
        let linked: Vec<Value> = rec["subs"].as_array().map(|a| a.iter().filter_map(|x| subs.iter().find(|s| &s["id"] == x).cloned()).collect()).unwrap_or_default();
        let Some(last) = linked.iter().rev().find(|s| s["status"] == json!("done")).or(linked.last()).cloned() else { return };
        let tests = match rec["tests"].as_array().and_then(|a| a.last()) {
            Some(r) if r["pass"] == json!(true) => "pass",
            Some(_) => "fail",
            None => "none",
        };
        let holdout = rec["holdout"]["status"].as_str().unwrap_or("none").to_string();
        let verdict = rec["verdicts"].as_array().and_then(|a| a.last()).map(|v| str_of(v, "verdict").to_string()).unwrap_or_else(|| "none".into());
        let cost: f64 = linked.iter().filter_map(|s| s["usage"]["costUsd"].as_f64()).sum();
        let accepted = rec["status"] == json!("done") && rec["signoff"].is_object();
        let r = json!({"pid": pid, "project": pname, "task": tid, "title": rec["title"], "kind": rec["kind"], "role": last["role"], "model": last["model"],
            "modelLabel": last["modelLabel"], "provider": last["model"]["provider"], "tests": tests, "holdout": holdout, "verdict": verdict, "accepted": accepted,
            "outcome": rec["status"], "ms": rec["cost"]["ms"], "tokens": rec["cost"]["tokens"], "costUsd": if cost > 0.0 { json!(cost) } else { Value::Null },
            "at": now_ms(), "source": "task", "sub": last["id"]});
        let mut r = r;
        r["pass"] = json!(passed(&r));
        // (what became of each piece: track.rs)
        r["pieces"] = json!(crate::track::pieces(&linked));
        self.score_upsert(r);
    }

    /// what the Score tab shows
    pub fn score_view(&self, pid: Option<&str>) -> Value {
        let recs = self.score_records();
        let mine: Vec<Value> = recs.iter().filter(|r| pid.map(|p| r["pid"] == json!(p)).unwrap_or(true)).rev().take(300).cloned().collect();
        json!({"table": table(&recs, pid), "recent": mine, "n": recs.len()})
    }

    /// suggestions for one role of a project (never applied: the owner picks)
    pub fn score_suggest(&self, pid: &str, role: &Value) -> Value {
        let rec = self.lock().projects.recs.get(pid).cloned().unwrap_or(json!({}));
        let kind = role_kind(role, crate::board::contract_for(&rec, str_of(role, "name")));
        let cat = self.catalogue();
        let recs = self.score_records();
        json!({"kind": kind, "list": rank(&recs, kind, None, &cat)})
    }

    /// "Try this roster on a test pack": runs in the background; results go to the scoreboard (source "test-pack") and to
    /// <run folder>\results.json
    pub fn testpack_start(self: &Arc<Self>, pid: &str, pack: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let roster = rec["roster"].as_array().cloned().unwrap_or_default();
        if roster.is_empty() {
            return Err("The roster is empty: add roles first.".into());
        }
        let tasks = read_pack(Path::new(pack))?;
        let run = format!("tp-{}", rand_hex(4));
        let me = self.clone();
        let (p2, pack2, run2) = (pid.to_string(), pack.to_string(), run.clone());
        std::thread::spawn(move || {
            let r = me.testpack_run(&p2, &pack2, &run2, tasks);
            me.emit(json!({"t": "testpack", "pid": p2, "run": run2, "done": true, "result": match r { Ok(v) => v, Err(e) => json!({"error": e}) }}));
        });
        Ok(json!({"ok": true, "run": run, "tasks": read_pack(Path::new(pack)).map(|t| t.len()).unwrap_or(0)}))
    }

    pub(crate) fn testpack_run(self: &Arc<Self>, pid: &str, pack: &str, run: &str, tasks: Vec<PackTask>) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let roster = rec["roster"].as_array().cloned().unwrap_or_default();
        let dir = self.cfg.state_dir.join("testpacks").join(run);
        let _ = std::fs::create_dir_all(&dir);
        for t in &tasks {
            copy_dir(&t.dir, &dir.join(&t.name)).map_err(|e| format!("copying {}: {}", t.name, e))?;
        }
        let g = |args: &[&str]| crate::chain::git(&self.cfg, args, &dir);
        g(&["init", "-q", "-b", "main"]).map_err(|e| format!("git init: {}", e))?;
        let _ = g(&["-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost", "add", "-A"]);
        g(&["-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost", "-c", "commit.gpgsign=false", "commit", "-q", "--no-verify", "-m", "test pack"]).map_err(|e| format!("git commit: {}", e))?;
        let pname = basename(pack);
        let tp = self.project_create(&format!("test pack {} ({})", pname, run), &dir.to_string_lossy(), &rec["architect"], if rec["boundary"].is_object() { Some(&rec["boundary"]) } else { None })?;
        let tpid = str_of(&tp, "id").to_string();
        self.emit(json!({"t": "testpack", "pid": pid, "run": run, "done": false, "text": format!("Running {} task(s) from {}", tasks.len(), pname)}));
        let out = (|| -> Result<Vec<Value>, String> {
            self.project_set_roster(&tpid, &roster)?;
            let mut results = vec![];
            for (i, t) in tasks.iter().enumerate() {
                let role = t
                    .role
                    .as_ref()
                    .and_then(|n| roster.iter().find(|r| str_of(r, "name").eq_ignore_ascii_case(n)))
                    .or_else(|| roster.iter().find(|r| role_kind(r, crate::board::contract_for(&rec, str_of(r, "name"))) == t.kind))
                    .or_else(|| roster.iter().find(|r| str_of(r, "permission") != "read"))
                    .or(roster.first())
                    .cloned()
                    .unwrap_or(json!({}));
                let rname = str_of(&role, "name").to_string();
                self.emit(json!({"t": "testpack", "pid": pid, "run": run, "done": false, "text": format!("Task {}/{} {} -> {}", i + 1, tasks.len(), t.name, rname)}));
                let brief = format!(
                    "Test pack task \"{}\". Your task's folder is {}{} (relative to your working folder); work only there. Its TASK.md says:\n\n{}\n\nWhen you are done, say what you changed.",
                    t.name, t.name, std::path::MAIN_SEPARATOR, t.text.trim()
                );
                let started = now_ms();
                let ctx = crate::arch::ToolCtx::lead(self, &tpid, &format!("testpack-{}", run));
                let res = self.run_tool_as(&ctx, &json!({"tool": "delegate", "role": rname, "task": brief}));
                let sub_id = res["subs"].as_array().and_then(|a| a.first()).map(|s| str_of(s, "id").to_string()).unwrap_or_default();
                let sub = self.lock().projects.recs.get(&tpid).and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub_id)).cloned())).unwrap_or(json!({}));
                let work = if sub["worktree"].is_object() { PathBuf::from(str_of(&sub["worktree"], "path")) } else { dir.clone() };
                let check = crate::testrun::exec(&self.cfg, crate::os::CHECK, &work.join(&t.name), t.timeout_s * 1000);
                let pass = check["pass"] == json!(true) && sub["status"] == json!("done");
                let ms = now_ms().saturating_sub(started);
                let r = json!({"pid": pid, "project": str_of(&rec, "name"), "task": format!("{}:{}", pname, t.name), "title": t.name, "kind": t.kind, "role": rname,
                    "model": role["model"], "modelLabel": sub["modelLabel"], "provider": role["model"]["provider"], "tests": if check["pass"] == json!(true) { "pass" } else { "fail" },
                    "holdout": "none", "verdict": "none", "accepted": pass, "outcome": sub["status"], "ms": ms, "tokens": sub["tokens"],
                    "costUsd": sub["usage"]["costUsd"], "at": now_ms(), "source": "test-pack", "pack": pname, "run": run, "pass": pass,
                    "check": {"exit": check["exit"], "timedOut": check["timedOut"], "output": str_of(&check, "output").chars().rev().take(1500).collect::<Vec<_>>().into_iter().rev().collect::<String>()}});
                self.score_upsert(r.clone());
                results.push(r);
            }
            Ok(results)
        })();
        // the scratch project goes (its worktrees with it); the run folder stays with results.json
        // (taken out first: held any longer, the window stands still while git clears up)
        let r = self.lock().projects.recs.get(&tpid).cloned();
        if let Some(r) = r {
            for s in r["subs"].as_array().cloned().unwrap_or_default() {
                if s["worktree"].is_object() {
                    let _ = g(&["worktree", "remove", "--force", str_of(&s["worktree"], "path")]);
                }
            }
        }
        let _ = g(&["worktree", "prune"]);
        let _ = std::fs::remove_dir_all(self.cfg.state_dir.join("worktrees").join(&tpid));
        let _ = self.project_delete(&tpid);
        let results = out?;
        let summary = json!({"run": run, "pack": pack, "pid": pid, "folder": dir.to_string_lossy(), "results": results,
            "passed": results.iter().filter(|r| r["pass"] == json!(true)).count(), "total": results.len()});
        let _ = write_json(&dir.join("results.json"), &summary);
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wilson_and_rank() {
        assert!(wilson_low(0, 0) == 0.0);
        assert!(wilson_low(9, 10) > wilson_low(1, 1), "9/10 is surer than 1/1");
        assert!(wilson_low(18, 20) > wilson_low(9, 10));
        let rec = |m: &str, kind: &str, ok: bool| json!({"pid": "p1", "model": {"provider": "local", "id": m}, "modelLabel": m, "kind": kind, "accepted": ok, "tests": if ok { "pass" } else { "fail" }, "verdict": "none", "holdout": "none", "ms": 1000, "costUsd": null});
        let mut recs = vec![];
        for i in 0..10 {
            recs.push(rec("a", "code", i < 9));
        }
        recs.push(rec("b", "code", true));
        let cat = vec![json!({"provider": "local", "id": "a", "label": "A", "enabled": true}), json!({"provider": "local", "id": "b", "label": "B", "enabled": true}),
            json!({"provider": "claude", "id": "claude-opus-5-5", "label": "Opus", "enabled": true, "ownerNote": "great at code reviews and fixing bugs"}),
            json!({"provider": "gemini", "id": "gemini-4-neon-low", "label": "Neon low", "enabled": true})];
        let r = rank(&recs, "code", None, &cat);
        assert_eq!(str_of(&r[0], "key"), "local/a");
        assert_eq!(r[0]["n"], json!(10));
        assert_eq!(str_of(&r[0], "confidence"), "medium");
        assert_eq!(str_of(&r[1], "key"), "local/b");
        assert_eq!(str_of(&r[2], "basis"), "owner-note");
        assert_eq!(str_of(&r[3], "basis"), "prior");
        assert_eq!(str_of(&r[3], "note"), "prior, not measured");
        let tb = table(&recs, Some("p1"));
        assert_eq!(tb.len(), 2);
        assert_eq!(role_kind(&json!({"name": "judge", "job": "reviews diffs"}), None), "review");
        assert_eq!(role_kind(&json!({"name": "coder", "permission": "write"}), None), "code");
    }
}
