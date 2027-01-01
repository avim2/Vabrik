// Holdout checks (owner: mandatory for work by "always verify" models, elsewhere only when the architect
// orders them for a task, off by default). A read-only role on a DIFFERENT model than the coder writes acceptance checks
// from the task's brief and definition of done only (it never sees the coder's diff or branch). The checks are kept in
// Vabrik's state (state\holdouts\<project>\<task>\), out of every coder's reach: gitguard.ts (Pi), claude-rpc.mjs (Claude) and
// gemini-gate.mjs (Gemini) refuse any file tool or command naming that folder. Vabrik runs them against the coder's
// branch with the same runner as run_tests (the project's holdout command, e.g. `python {checks_file}`), records n of m
// passed on the board task, and keeps Apply locked until they pass. A failure escalates to the architect (checks can be
// wrong), which may accept the work with a reason (shown to the owner) or release a hint. The coder hears only "k of m
// hidden checks failed" (no names, no content) plus any hint the architect released.
use crate::arch::ToolCtx;
use crate::board::{push_hist, set_status, task_mut};
use crate::core::Shared;
use crate::projects::{one_line, SubSpec};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const DEFAULT_CMD: &str = "python {checks_file}";
/// the default guidance for checks on code work (the lead's lessons)
pub const CODE_GUIDANCE: &str = "For code work, include at least these checks: the project builds with its real build (not a stand-in); every new source file is listed where the build needs it (project or build file); no commented-out code was left in; every place the brief names is actually wired in (called, registered, exported), not only defined.";
const KEEP_RUNS: usize = 50;

pub fn root(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("holdouts")
}
fn task_dir(cfg: &Config, pid: &str, tid: &str) -> PathBuf {
    root(cfg).join(pid).join(tid)
}

/// the checker's code block: (language, code) of the last fenced block in its report
pub fn extract_block(report: &str) -> Option<(String, String)> {
    let mut best = None;
    let mut lines = report.lines().peekable();
    while let Some(l) = lines.next() {
        let t = l.trim_start();
        if let Some(lang) = t.strip_prefix("```") {
            let lang = lang.trim().to_lowercase();
            let mut code = vec![];
            let mut closed = false;
            for l2 in lines.by_ref() {
                if l2.trim_start().starts_with("```") {
                    closed = true;
                    break;
                }
                code.push(l2);
            }
            if closed && !code.is_empty() {
                best = Some((lang, code.join("\n") + "\n"));
            }
        }
    }
    best
}
fn ext_for(lang: &str, cmd: &str) -> &'static str {
    match lang {
        "js" | "javascript" | "node" | "mjs" => "js",
        "ps1" | "powershell" | "pwsh" => "ps1",
        "cmd" | "bat" | "batch" => "cmd",
        "py" | "python" | "python3" => "py",
        _ if cmd.to_lowercase().contains("node") => "js",
        _ => "py",
    }
}
/// the checks' output: CHECK PASS <name> / CHECK FAIL <name>: <why>
pub fn parse_output(out: &str) -> (Vec<String>, Vec<(String, String)>) {
    let mut pass = vec![];
    let mut fail = vec![];
    for l in out.lines() {
        let l = l.trim();
        if let Some(n) = l.strip_prefix("CHECK PASS ") {
            pass.push(one_line(n, 120));
        } else if let Some(r) = l.strip_prefix("CHECK FAIL ") {
            let (n, why) = r.split_once(':').map(|(a, b)| (a.trim(), b.trim())).unwrap_or((r.trim(), ""));
            fail.push((one_line(n, 120), one_line(why, 300)));
        }
    }
    (pass, fail)
}

fn task_of(rec: &Value, tid: &str) -> Option<Value> {
    rec["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(tid)).cloned())
}

impl Shared {
    fn hold_mut(&self, pid: &str, tid: &str, by: &str, what: &str, f: impl FnOnce(&mut Value)) {
        let _ = self.with_proj(pid, |r| {
            if let Some(t) = task_mut(r, tid) {
                if !t["holdout"].is_object() {
                    t["holdout"] = json!({"required": false, "status": "off", "runs": [], "hints": []});
                }
                f(&mut t["holdout"]);
                if !what.is_empty() {
                    push_hist(t, by, what);
                }
            }
            Ok(())
        });
    }

    /// order_holdout(task, checker?, command?, guidance?): the architect wants hidden checks on a task
    pub(crate) fn holdout_order(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let err = |t: String| json!({"text": t, "isError": true, "taskIds": []});
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return err("The project is gone.".into()) };
        let tid = str_of(p, "task").trim().to_string();
        let Some(t) = task_of(&rec, &tid) else { return err(format!("There is no task \"{}\" on the board.", tid)) };
        if t["status"] == json!("done") {
            return err(format!("{} is already signed off.", tid));
        }
        let checker = str_of(p, "checker").trim().to_string();
        if !checker.is_empty() {
            let Some(role) = rec["roster"].as_array().and_then(|a| a.iter().find(|r| str_of(r, "name").eq_ignore_ascii_case(&checker)).cloned()) else {
                return err(format!("There is no role \"{}\".", checker));
            };
            if str_of(&role, "permission") != "read" {
                return err(format!("The checker must be a read-only role; \"{}\" can {}.", checker, str_of(&role, "permission")));
            }
            if t["owner"].is_object() && crate::notes::mkey(&role["model"]) == crate::notes::mkey(&t["owner"]["model"]) {
                return err(format!("The checker must run on a different model than the coder ({}).", str_of(&t["owner"], "modelLabel")));
            }
        }
        let cmd = str_of(p, "command").trim().to_string();
        if !cmd.is_empty() && (!cmd.contains("{checks_file}") || cmd.contains('\n')) {
            return err("The command for hidden checks is one line with {checks_file} where the checks file goes, e.g. python {checks_file}.".into());
        }
        let guidance = str_of(p, "guidance").to_string();
        if !guidance.trim().is_empty() {
            let d = task_dir(&self.cfg, &ctx.pid, &tid);
            let _ = std::fs::create_dir_all(&d);
            let _ = std::fs::write(d.join("guidance.txt"), guidance.chars().take(4000).collect::<String>());
        }
        let who = ctx.role.clone();
        self.hold_mut(&ctx.pid, &tid, &who, "hidden checks ordered", |h| {
            h["required"] = json!(true);
            if h["why"].is_null() {
                h["why"] = json!("ordered by the architect");
            }
            h["orderedBy"] = json!(who);
            h["orderedAt"] = json!(now_ms());
            if !checker.is_empty() {
                h["checker"] = json!(checker);
            }
            if !cmd.is_empty() {
                h["command"] = json!(cmd);
            }
            // the guidance can describe the checks: it stays in Vabrik's state, not on the board task
            h["guidance"] = json!(!guidance.trim().is_empty());
            if h["status"] == json!("off") {
                h["status"] = json!("ordered");
            }
        });
        self.emit_projects();
        json!({"text": format!("Hidden checks ordered for {}. A read-only role on another model writes them from the brief and definition of done when the coder's work is in; Apply waits until they pass.", tid), "isError": false, "taskIds": []})
    }

    /// holdout_accept(task, reason): the architect accepts failing checks (they can be wrong); the owner sees it
    pub(crate) fn holdout_accept(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let err = |t: String| json!({"text": t, "isError": true, "taskIds": []});
        let tid = str_of(p, "task").trim().to_string();
        let reason = str_of(p, "reason").trim().to_string();
        if reason.is_empty() {
            return err("Give your reason: the owner reads it.".into());
        }
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return err("The project is gone.".into()) };
        let Some(t) = task_of(&rec, &tid) else { return err(format!("There is no task \"{}\" on the board.", tid)) };
        if t["holdout"]["required"] != json!(true) {
            return err(format!("{} has no hidden checks.", tid));
        }
        let head = crate::notes::arch_of(&rec).clone();
        let label = self.labels().get(&crate::notes::mkey(&head)).cloned().unwrap_or_default();
        let who = ctx.role.clone();
        let r2 = reason.clone();
        self.hold_mut(&ctx.pid, &tid, &who, &format!("hidden checks accepted by the {} despite failures: {}", who, one_line(&reason, 200)), |h| {
            h["accept"] = json!({"reason": r2.chars().take(2000).collect::<String>(), "at": now_ms(), "by": who, "modelLabel": label});
            h["status"] = json!("accepted");
        });
        // the architect has answered this task's hidden-check escalations; a task the checks blocked goes back to review
        let eids: Vec<Value> = t["escalations"].as_array().cloned().unwrap_or_default();
        let (r3, w3, t3) = (reason.clone(), ctx.role.clone(), tid.clone());
        let _ = self.with_proj(&ctx.pid, |r| {
            if let Some(a) = r["escalations"].as_array_mut() {
                for e in a.iter_mut().filter(|e| eids.contains(&e["id"]) && e["kind"] == json!("holdout-failed") && e["answer"].is_null()) {
                    e["answer"] = json!({"text": format!("(accepted despite hidden checks by the {}: {})", w3, one_line(&r3, 200)), "at": now_ms()});
                    e["delivered"] = json!(true);
                }
            }
            if let Some(t) = task_mut(r, &t3) {
                if t["status"] == json!("blocked") {
                    set_status(t, "review", &w3, "hidden checks accepted by the architect");
                }
            }
            Ok(())
        });
        // queue items of this task that the checks bounced go back into the merge queue (the checks no longer gate them)
        let bounced: Vec<String> = self.lock().projects.recs.get(&ctx.pid).and_then(|r| r["queue"]["items"].as_array().map(|a| a.iter().filter(|i| i["task"] == json!(tid) && i["state"] == json!("bounced") && str_of(i, "reason").contains("hidden checks")).map(|i| str_of(i, "id").to_string()).collect())).unwrap_or_default();
        for q in bounced {
            let _ = self.mq_requeue(&ctx.pid, &q);
        }
        self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "warn", "text": format!("The architect accepted {} although hidden checks failed. Reason: {}", tid, reason)}));
        self.emit_projects();
        json!({"text": format!("Recorded: {} accepted despite failing hidden checks; the owner sees your reason. Apply is unlocked for its work.", tid), "isError": false, "taskIds": []})
    }

    /// holdout_hint(task, hint): one hint for the coder's next brief on this task
    pub(crate) fn holdout_hint(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let tid = str_of(p, "task").trim().to_string();
        let hint = str_of(p, "hint").trim().to_string();
        if hint.is_empty() {
            return json!({"text": "The hint is empty.", "isError": true, "taskIds": []});
        }
        let ok = self.lock().projects.recs.get(&ctx.pid).and_then(|r| task_of(r, &tid)).map(|t| t["holdout"]["required"] == json!(true)).unwrap_or(false);
        if !ok {
            return json!({"text": format!("{} has no hidden checks.", tid), "isError": true, "taskIds": []});
        }
        let who = ctx.role.clone();
        let h2 = hint.clone();
        self.hold_mut(&ctx.pid, &tid, &who, "a hint about the hidden checks was released to the coder", |h| {
            if !h["hints"].is_array() {
                h["hints"] = json!([]);
            }
            h["hints"].as_array_mut().unwrap().push(json!({"text": h2.chars().take(1000).collect::<String>(), "at": now_ms(), "by": who}));
        });
        json!({"text": format!("The hint goes into the coder's next brief for {}.", tid), "isError": false, "taskIds": []})
    }

    /// what a coder's brief for this task says about hidden checks (only a count and released hints)
    pub(crate) fn holdout_brief_line(&self, pid: &str, tid: &str) -> Option<String> {
        let h = self.lock().projects.recs.get(pid).and_then(|r| task_of(r, tid)).map(|t| t["holdout"].clone())?;
        if h["required"] != json!(true) {
            return None;
        }
        let last = h["runs"].as_array().and_then(|a| a.last()).cloned();
        let mut s = String::from("Vabrik keeps hidden acceptance checks for this task (you cannot see them; they are run on your work when you finish).");
        if let Some(l) = last.filter(|l| l["ok"] != json!(true)) {
            let k = l["total"].as_u64().unwrap_or(0).saturating_sub(l["passed"].as_u64().unwrap_or(0));
            s.push_str(&format!(" On the previous attempt {} of {} hidden checks failed.", k, l["total"].as_u64().unwrap_or(0)));
        }
        for x in h["hints"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            s.push_str(&format!("\nHint from the architect: {}", str_of(x, "text")));
        }
        Some(s)
    }

    /// after a coder's work: hidden checks where required (mandatory for an always-verify model's work), written if not
    /// yet, then run on its branch. Returns the line for the caller's result (the lead sees names; the dispatcher a count).
    pub(crate) fn holdout_after_work(self: &Arc<Self>, ctx_role: &str, pid: &str, sub: &Value) -> Option<String> {
        let tid = sub["board"].as_str()?.to_string();
        if sub["status"] != json!("done") || !sub["worktree"].is_object() || sub["worktree"]["discarded"] == json!(true) {
            return None;
        }
        let rec = self.lock().projects.recs.get(pid).cloned()?;
        let t = task_of(&rec, &tid)?;
        let mut required = t["holdout"]["required"] == json!(true);
        if !required && sub["verify"] == json!(true) {
            let label = str_of(sub, "modelLabel").to_string();
            self.hold_mut(pid, &tid, "vabrik", "hidden checks required: the work is by an always-verify model", |h| {
                h["required"] = json!(true);
                h["why"] = json!(format!("always verify: {}", label));
                h["status"] = json!("ordered");
            });
            required = true;
        }
        if !required {
            return None;
        }
        let checks = self.holdout_checks_file(pid, &tid);
        if checks.is_none() {
            if let Err(e) = self.holdout_write(pid, &tid, sub) {
                return Some(format!("(Hidden checks for {}: not written ({}); Apply stays locked until the architect accepts the work or the checks exist.)", tid, e));
            }
        }
        let work = PathBuf::from(str_of(&sub["worktree"], "path"));
        match self.holdout_run(pid, &tid, &work, Some(str_of(sub, "id")), "coder's branch") {
            Ok(run) => Some(self.holdout_result_line(ctx_role, &tid, &run)),
            Err(e) => Some(format!("(Hidden checks for {} did not run: {})", tid, e)),
        }
    }

    pub(crate) fn holdout_result_line(&self, ctx_role: &str, tid: &str, run: &Value) -> String {
        let (n, m) = (run["passed"].as_u64().unwrap_or(0), run["total"].as_u64().unwrap_or(0));
        if run["ok"] == json!(true) {
            return format!("(Hidden checks for {}: {} of {} passed.)", tid, n, m);
        }
        if ctx_role == "dispatcher" {
            return format!("(Hidden checks for {}: {} of {} failed. Apply stays locked; escalated to the architect.)", tid, m.saturating_sub(n), m);
        }
        let names: Vec<String> = run["failedNames"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
        format!(
            "(Hidden checks for {}: {} of {} passed; failing: {}. Apply stays locked. Checks can be wrong: holdout_accept(task, reason) accepts the work (the owner sees why), holdout_hint(task, hint) passes one hint to the coder's next brief; the coder only hears how many failed.)",
            tid,
            n,
            m,
            if names.is_empty() { "(no named checks: the program failed)".to_string() } else { names.join(", ") }
        )
    }

    fn holdout_checks_file(&self, pid: &str, tid: &str) -> Option<PathBuf> {
        let d = task_dir(&self.cfg, pid, tid);
        let rd = std::fs::read_dir(&d).ok()?;
        rd.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.file_stem().map(|s| s == "checks").unwrap_or(false) && p.is_file())
    }

    /// pick the checker (the ordered one, else a read-only role on a different model that is not "always verify") and
    /// have it write the checks from the brief and definition of done only
    fn holdout_write(self: &Arc<Self>, pid: &str, tid: &str, coder: &Value) -> Result<(), String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("the project is gone")?;
        let t = task_of(&rec, tid).ok_or("the task is gone")?;
        let h = t["holdout"].clone();
        let coder_key = crate::notes::mkey(&coder["model"]);
        let notes = self.model_notes();
        let roster = rec["roster"].as_array().cloned().unwrap_or_default();
        let ok_role = |r: &Value| str_of(r, "permission") == "read" && crate::notes::mkey(&r["model"]) != coder_key;
        let checker = match h["checker"].as_str() {
            Some(n) => roster.iter().find(|r| str_of(r, "name").eq_ignore_ascii_case(n) && ok_role(r)).cloned(),
            None => roster.iter().find(|r| ok_role(r) && !crate::notes::note_of(&notes, &crate::notes::mkey(&r["model"])).1).cloned().or_else(|| roster.iter().find(|r| ok_role(r)).cloned()),
        };
        let Some(checker) = checker else {
            self.hold_mut(pid, tid, "vabrik", "no checker: no read-only role on a different model than the coder", |h| h["status"] = json!("no-checker"));
            let eid = self.new_escalation(pid, None, str_of(coder, "parent"), "holdout-failed", &format!("{} needs hidden checks, but the roster has no read-only role on a different model than the coder ({}). Add one, or accept the work with holdout_accept(task, reason).", tid, str_of(coder, "modelLabel")), "vabrik", false, "none", Some(str_of(coder, "id")), None);
            self.board_escalation(pid, &[tid.to_string()], &eid, "holdout-failed");
            return Err("no read-only role on a different model than the coder".into());
        };
        let cmd = h["command"].as_str().map(String::from).or_else(|| rec["holdoutCmd"].as_str().map(String::from)).unwrap_or_else(|| DEFAULT_CMD.into());
        let quote = |s: &str| s.lines().map(|l| format!("> {}", l)).collect::<Vec<_>>().join("\n");
        let mut brief = format!(
            "Write HIDDEN ACCEPTANCE CHECKS for a task another role is doing. You do not see its work, its diff or its branch: write the checks only from the task's brief and definition of done below.\n\nVabrik will run your checks from the root of the finished working copy with: {}\nThe checks file itself is kept outside the working copy; the current directory is the working copy's root (on PYTHONPATH for Python), so import or open the project's files from there.\nReply with exactly one fenced code block holding the whole checks program. It must print one line per check, `CHECK PASS <short-name>` or `CHECK FAIL <short-name>: <why>`, and exit with code 1 if any check failed (0 if all passed). Keep each check independent and specific to what the brief asks for.\n",
            cmd
        );
        if crate::board::is_code_role(&t["owner"]) || str_of(&t, "kind") == "code" {
            brief.push_str(&format!("\n{}\n", CODE_GUIDANCE));
        }
        if let Some(g) = std::fs::read_to_string(task_dir(&self.cfg, pid, tid).join("guidance.txt")).ok().filter(|g| !g.trim().is_empty()) {
            brief.push_str(&format!("\nThe architect's guidance for these checks:\n{}\n", g));
        }
        brief.push_str(&format!("\nThe task's brief (quoted):\n{}\n", quote(str_of(&t, "brief"))));
        if !str_of(&t, "done").trim().is_empty() {
            brief.push_str(&format!("\nIts definition of done (quoted):\n{}\n", quote(str_of(&t, "done"))));
        }
        let dir = task_dir(&self.cfg, pid, tid);
        let _ = std::fs::create_dir_all(&dir);
        let cname = str_of(&checker, "name").to_string();
        self.hold_mut(pid, tid, "vabrik", &format!("{} is writing the hidden checks", cname), |h| {
            h["status"] = json!("writing");
            h["checker"] = json!(cname);
        });
        let spec = SubSpec { pid: pid.into(), parent: str_of(coder, "parent").into(), role: checker.clone(), task: brief, files: vec![], kind: "holdout".into(), call: String::new(),
            via: None, step: None, board: None, done: String::new(), contract: None, sess_dir: Some(root(&self.cfg).join(pid).join("sessions")), base: None, from: None, folder: None, fresh: true, stops: self.stops_of(str_of(coder, "parent")), passed: vec![], cloud: None, ..Default::default() };
        let fin = self.run_sub(spec);
        let sid = str_of(&fin, "id").to_string();
        let report = str_of(&fin, "report").to_string();
        // the checks never stay in a record a model can inspect: the report is replaced by a placeholder
        self.sub_update(pid, &sid, |s| {
            s["report"] = json!("(hidden acceptance checks: kept by Vabrik, not shown to models)");
            s["holdoutFor"] = json!(tid);
        });
        let label = str_of(&fin, "modelLabel").to_string();
        let block = if fin["status"] == json!("done") { extract_block(&report) } else { None };
        let Some((lang, code)) = block else {
            let why = if fin["status"] == json!("done") { "its reply had no fenced code block".to_string() } else { format!("the checker ended {}", str_of(&fin, "status")) };
            self.hold_mut(pid, tid, "vabrik", &format!("the hidden checks were not written: {}", why), |h| h["status"] = json!("failed-to-write"));
            let eid = self.new_escalation(pid, None, str_of(coder, "parent"), "holdout-failed", &format!("The hidden checks for {} were not written ({}). Order them again with another checker, or accept the work with holdout_accept(task, reason).", tid, why), "vabrik", false, "none", Some(&sid), None);
            self.board_escalation(pid, &[tid.to_string()], &eid, "holdout-failed");
            return Err(why);
        };
        let ext = ext_for(&lang, &cmd);
        let file = dir.join(format!("checks.{}", ext));
        std::fs::write(&file, &code).map_err(|e| e.to_string())?;
        let mk = checker["model"].clone();
        self.hold_mut(pid, tid, "vabrik", &format!("hidden checks written by {} ({})", cname, label), |h| {
            h["status"] = json!("ready");
            h["checkerModel"] = mk;
            h["checkerLabel"] = json!(label);
            h["checkerSub"] = json!(sid);
            h["writtenAt"] = json!(now_ms());
            h["command"] = json!(cmd);
        });
        Ok(())
    }

    /// run the checks in a working copy (a coder's worktree, or the merge queue's merged copy); n of m on the board task,
    /// failing names only in Vabrik's state; a failure escalates to the architect
    pub(crate) fn holdout_run(self: &Arc<Self>, pid: &str, tid: &str, work: &Path, sub: Option<&str>, what: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("the project is gone")?;
        let t = task_of(&rec, tid).ok_or("the task is gone")?;
        let checks = self.holdout_checks_file(pid, tid).ok_or("no checks have been written")?;
        let tmpl = t["holdout"]["command"].as_str().map(String::from).or_else(|| rec["holdoutCmd"].as_str().map(String::from)).unwrap_or_else(|| DEFAULT_CMD.into());
        // a copy per run, in Vabrik's state (never in the working copy), gone afterwards
        let rd = root(&self.cfg).join(pid).join("runs").join(rand_hex(5));
        std::fs::create_dir_all(&rd).map_err(|e| e.to_string())?;
        let copy = rd.join(checks.file_name().unwrap());
        std::fs::copy(&checks, &copy).map_err(|e| e.to_string())?;
        let cmd = tmpl.replace("{checks_file}", &format!("\"{}\"", copy.display()));
        let timeout = crate::testrun::test_conf(&rec).map(|(_, s)| s).unwrap_or(120).max(10) * 1000;
        // the checks file runs from a copy in Vabrik's state, so Python would put that folder (not the working copy)
        // first on its import path: `import slug` from the checks failed although slug.py is in the working directory.
        // The working copy goes first on PYTHONPATH (and NODE_PATH for bare requires).
        let join = |k: &str| {
            let w = work.to_string_lossy().into_owned();
            match std::env::var(k).ok().filter(|v| !v.trim().is_empty()) {
                Some(v) => format!("{}{}{}", w, crate::os::PATH_SEP, v),
                None => w,
            }
        };
        let env = [("PYTHONPATH".to_string(), join("PYTHONPATH")), ("NODE_PATH".to_string(), join("NODE_PATH"))];
        let res = crate::testrun::exec_env(&self.cfg, &cmd, work, timeout, &env);
        let _ = std::fs::remove_dir_all(&rd);
        let out = str_of(&res, "output");
        let (pass, fail) = parse_output(out);
        let total = (pass.len() + fail.len()) as u64;
        let ok = res["pass"] == json!(true) && fail.is_empty() && total > 0;
        let failed_names: Vec<String> = fail.iter().map(|(n, _)| n.clone()).collect();
        let run = json!({"at": now_ms(), "sub": sub, "what": what, "passed": pass.len(), "total": total, "ok": ok, "exit": res["exit"], "ms": res["ms"], "failedNames": failed_names});
        // names and the output stay in Vabrik's state (out of every model's reach)
        let detail = json!({"at": run["at"], "sub": sub, "what": what, "passed": pass, "failed": fail.iter().map(|(n, w)| json!({"name": n, "why": w})).collect::<Vec<_>>(), "output": out});
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(task_dir(&self.cfg, pid, tid).join("runs.jsonl")) {
            let _ = writeln!(f, "{}", detail);
        }
        let public = json!({"at": run["at"], "sub": sub, "what": what, "passed": pass.len(), "total": total, "ok": ok});
        let line = format!("hidden checks on the {}: {} of {} passed", what, pass.len(), total);
        self.hold_mut(pid, tid, "vabrik", &line, |h| {
            if !h["runs"].is_array() {
                h["runs"] = json!([]);
            }
            let a = h["runs"].as_array_mut().unwrap();
            a.push(public.clone());
            let n = a.len();
            if n > KEEP_RUNS {
                a.drain(..n - KEEP_RUNS);
            }
            h["count"] = json!(total);
            if h["accept"].is_null() {
                h["status"] = json!(if ok { "passed" } else { "failed" });
            }
        });
        if !ok && t["holdout"]["accept"].is_null() {
            let parent = sub.and_then(|s| rec["subs"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(s)).map(|x| str_of(x, "parent").to_string()))).unwrap_or_default();
            let k = total.saturating_sub(pass.len() as u64);
            let eid = self.new_escalation(
                pid,
                None,
                &parent,
                "holdout-failed",
                &format!("{} of {} hidden checks failed on {} ({}); failing: {}. Checks can be wrong: accept with holdout_accept(task, reason), release a hint with holdout_hint(task, hint), or send the work back. The coder only hears how many failed.", k, total, tid, what, if failed_names.is_empty() { "(no named checks: the program failed)".to_string() } else { failed_names.join(", ") }),
                "vabrik",
                false,
                "none",
                sub,
                None,
            );
            self.board_escalation(pid, &[tid.to_string()], &eid, "holdout-failed");
            let _ = self.with_proj(pid, |r| {
                if let Some(t) = task_mut(r, tid) {
                    if t["status"] == json!("review") {
                        set_status(t, "blocked", "vabrik", &format!("{} of {} hidden checks failed", k, total));
                    }
                }
                Ok(())
            });
        }
        self.emit_projects();
        Ok(run)
    }

    /// Apply waits for hidden checks: None = allowed; Some(reason) = locked
    pub(crate) fn holdout_apply_block(&self, pid: &str, sub: &Value) -> Option<String> {
        let tid = sub["board"].as_str()?;
        let t = self.lock().projects.recs.get(pid).and_then(|r| task_of(r, tid))?;
        let h = &t["holdout"];
        if h["required"] != json!(true) || h["accept"].is_object() {
            return None;
        }
        let sid = str_of(sub, "id");
        let runs = h["runs"].as_array().cloned().unwrap_or_default();
        if runs.iter().any(|r| r["sub"] == json!(sid) && r["ok"] == json!(true)) {
            return None;
        }
        let last = runs.iter().rev().find(|r| r["sub"] == json!(sid));
        Some(match (str_of(h, "status"), last) {
            ("no-checker", _) => format!("Apply is locked: {} needs hidden checks, and the team has no role that only reads, on another model, to write them. The architect can accept the work with a reason.", tid),
            (_, Some(r)) => format!("Apply is locked: {} of {} hidden checks passed on this work ({}). The architect can accept it with a reason (checks can be wrong).", r["passed"], r["total"], tid),
            _ => format!("Apply is locked: the hidden checks for {} have not passed on this work yet.", tid),
        })
    }

    /// the owner's view of a task's hidden checks: status, runs with failing names, the checks themselves
    pub fn holdout_view(&self, pid: &str, tid: &str) -> Result<Value, String> {
        let t = self.lock().projects.recs.get(pid).and_then(|r| task_of(r, tid)).ok_or("no such task")?;
        let runs: Vec<Value> = std::fs::read_to_string(task_dir(&self.cfg, pid, tid).join("runs.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
        let code = self.holdout_checks_file(pid, tid).and_then(|p| std::fs::read_to_string(p).ok());
        Ok(json!({"holdout": t["holdout"], "runs": runs, "checks": code}))
    }
    /// the owner's holdout command for the project ({checks_file} where the checks file goes)
    pub fn project_holdout_cmd_set(self: &Arc<Self>, pid: &str, cmd: &str) -> Result<Value, String> {
        let c = cmd.trim();
        if c.is_empty() || c.contains('\n') || !c.contains("{checks_file}") {
            return Err("The command for hidden checks is one line with {checks_file} where the checks file goes, e.g. python {checks_file}.".into());
        }
        self.with_proj(pid, |r| {
            r["holdoutCmd"] = json!(c);
            Ok(())
        })?;
        self.project_get(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn block_and_output() {
        let r = "Here:\n```js\nconsole.log('CHECK PASS a')\n```\nthen\n```python\nprint('CHECK PASS b')\n```\n";
        let (l, c) = extract_block(r).unwrap();
        assert_eq!(l, "python");
        assert!(c.contains("CHECK PASS b"));
        let (p, f) = parse_output("CHECK PASS one\nnoise\nCHECK FAIL two: missing x\nCHECK FAIL three");
        assert_eq!(p, vec!["one"]);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0], ("two".to_string(), "missing x".to_string()));
        assert_eq!(ext_for("", "node {checks_file}"), "js");
    }
}
