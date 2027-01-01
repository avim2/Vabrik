// A role of the team works in the cloud. A role has two numbers then: how many of it work here, and how
// many there. The second one exists only where the project's cloud is on (cloud.rs) and for a role that writes with a model whose maker's cloud Vabrik
// can drive; the owner sets it on the Team page, or the switch does in "I don't write code".
//   The architect says for each task whether it goes there (`cloud: true`): it knows whether the task needs something of this PC.
//   There the worker is a run like those of the project's Git page: it gets the brief as its task and works on a branch of its own on GitHub. This PC
//   waits for its answer and takes its branch into a copy here; from then on its work is like everybody else's (tests, review, merge queue).
//   Stopped here, a run goes on there: only the maker's page can end it. Its work is not brought here then, unless the owner writes to it again.
//   A restart of Vabrik goes on waiting for the same run; nothing is sent twice.
use crate::core::Shared;
use crate::projects::{one_line, SubSpec};
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// so many of a role at most
pub const MOST: u64 = 8;
/// so long without a word from there, and the task counts as failed here
const QUIET: u64 = 6 * 60 * 60_000;
/// so many looks in a row that did not work
const FAILS: u64 = 8;
const GOES_ON: &str = "What runs in the cloud goes on there until it ends. You can end it on claude.ai.";

/// may a role like this have places in the cloud at all?
pub fn can(role: &Value) -> bool {
    role["model"]["provider"] == json!("claude") && matches!(str_of(role, "permission"), "write" | "run")
}
/// how many of this role may work in the cloud
pub fn places(role: &Value) -> u64 {
    if can(role) { role["inCloud"].as_u64().unwrap_or(0).min(MOST) } else { 0 }
}
/// what the architect reads about it, with its team
pub fn rules(rec: &Value) -> &'static str {
    if rec["cloud"]["on"] != json!(true) || !rec["roster"].as_array().is_some_and(|a| a.iter().any(|r| places(r) > 0)) {
        return "";
    }
    "The cloud: a role with places there can do a task on its maker's computers (cloud: true in delegate or fan_out), while this PC does something else; decide that yourself for each task. Only for work that needs nothing of this PC: no program here, no file outside the project, no screen, no graphics card. It sees the project as it is on GitHub, not what is applied here and not committed yet, and its report takes some minutes longer. What builds on other work of this round stays here. When the cloud cannot take a task, the answer says why: give it to the same role without cloud then.\n"
}
/// has it said nothing for too long? Silence counts only where somebody has listened: the PC may have been off all night
fn silent(r: &Value, now: u64) -> bool {
    let last = ["at", "changed"].iter().filter_map(|k| r[*k].as_u64()).chain(r["said"].as_array().into_iter().flatten().filter_map(|s| s["at"].as_u64())).max().unwrap_or(0);
    r["looked"].as_u64().is_some_and(|t| t.saturating_sub(last) > QUIET && now.saturating_sub(t) < QUIET) && r["fails"].as_u64().unwrap_or(0) == 0
}

impl Shared {
    /// can the cloud take a task for this role now? Why not, in words that the architect can act on
    pub(crate) fn cloud_takes(&self, rec: &Value, role: &Value) -> Result<(), String> {
        let name = str_of(role, "name");
        if !self.cloud_on(rec) {
            return Err("Running in the cloud is off for this project. Give the task without cloud: then it is done here.".into());
        }
        if places(role) == 0 {
            return Err(format!("The role \"{}\" has no place in the cloud. Give the task without cloud: then it is done here.", name));
        }
        self.cloud_ready(Path::new(str_of(rec, "folder"))).map(|_| ()).map_err(|e| format!("The cloud cannot take it now. {} Or give the task without cloud: then it is done here.", e))
    }
    /// what the worker there reads: it knows nothing of this PC, and nobody answers it before its report
    fn cloud_brief(&self, rec: &Value, sp: &SubSpec) -> String {
        let role = str_of(&sp.role, "name");
        let own = crate::notes::note_of(&self.model_notes(), &crate::notes::mkey(&sp.role["model"])).0;
        let mut task = if crate::policies::file_value(&self.cfg, &sp.pid, "subOwnNote") == json!(true) { sp.task.clone() } else { crate::notes::redact_note(&sp.task, &own) };
        if let Some(l) = sp.board.as_ref().and_then(|t| self.holdout_brief_line(&sp.pid, t)) {
            task.push_str(&format!("\n\n{}", l));
        }
        let b = crate::projects::brief(str_of(rec, "name"), role, &task, &sp.files, &sp.kind, str_of(&sp.role, "permission"), None);
        let end = "\nWhen done, reply with your report.";
        let block = crate::board::contract_block(&sp.done, sp.contract.as_ref());
        // (its report says it, and the architect can have it added)
        let new = self.cloud_new(Path::new(str_of(rec, "folder"))).len();
        let task_new = if new == 0 { String::new() } else { format!("\n\n{} of the project {} not in git yet, so you do not have {}. If your task needs one of them, say so in your report.", if new == 1 { "1 new file".into() } else { format!("{} new files", new) }, if new == 1 { "is" } else { "are" }, if new == 1 { "it" } else { "them" }) };
        let b = b.replacen(end, &format!("{}{}", block, end), 1);
        let job = one_line(str_of(&sp.role, "job"), 300);
        format!(
            "You are the {} of a team{}. You work in the cloud, on a copy of the project from GitHub: nothing of the owner's PC is there. Commit your work on your own branch and push it. Open no pull request, and do not ask what to do next: nobody answers before your report.\n\n{}",
            role,
            if job.is_empty() { String::new() } else { format!(" (your job: {})", job.trim_end_matches('.')) },
            b
        ) + &task_new
    }
    /// one task done there, from sending it to its work in a copy here. `run`: a run that was sent before a restart, else ""
    pub(crate) fn cloud_worker(self: &Arc<Self>, sp: &SubSpec, id: &str, run: &str, stop: &dyn Fn() -> bool) -> Result<String, String> {
        let (rec, dir) = self.pull_rec(&sp.pid)?;
        let run = if run.is_empty() {
            self.cloud_takes(&rec, &sp.role)?;
            // (from here on it may have begun there: closed in the middle, it is not sent a second time by itself)
            self.sub_update(&sp.pid, id, |s| s["sending"] = json!(true));
            let r = self.cloud_send(&sp.pid, &self.cloud_brief(&rec, sp), str_of(&sp.role["model"], "id"), Some((id, str_of(&sp.role, "name"), &sp.task)), true)?;
            if let Some(l) = self.cloud_lacks(&dir) {
                self.emit(json!({"t": "notice", "sid": sp.parent, "level": "warn", "text": format!("The {} in the cloud does not have the new files of your folder that are not on GitHub: {}.", str_of(&sp.role, "name"), l)}));
            }
            str_of(&r, "id").to_string()
        } else {
            self.cloud_mark(&sp.pid, run, |r| r["sub"] = json!(id))?;
            run.to_string()
        };
        self.sub_update(&sp.pid, id, |s| {
            (s["cloudRun"], s["sending"]) = (json!(run), Value::Null);
            s["status"] = json!("working");
            s["started"] = json!(now_ms());
        });
        if let Ok((_, s)) = self.find_sub(id) {
            self.tl(&sp.pid, crate::timeline::bar(&crate::timeline::sub_stub(&s), "queue", "e", &format!("{}:queue", id), ""));
        }
        let parts: Vec<String> = sp.contract.as_ref().and_then(|c| c["parts"].as_array()).map(|a| a.iter().map(js_string).filter(|s| !s.trim().is_empty()).collect()).unwrap_or_default();
        let mut first: Option<String> = None;
        let (text, work) = loop {
            let Some(r) = self.cloud_rests(&sp.pid, &run, stop)? else {
                if !self.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    self.sub_update(&sp.pid, id, |s| s["error"] = json!(format!("Stopped by you here. {}", GOES_ON)));
                }
                return Ok("stopped".into());
            };
            let said = r["chat"].as_array().and_then(|a| a.iter().rev().find(|x| x["who"] == json!("claude"))).map(|x| str_of(x, "text").to_string()).unwrap_or_default();
            // (a part of its report is missing: asked for once, as with everybody else)
            let missing = if parts.is_empty() || crate::projects::refusal_reason(&said, "").is_some() || crate::projects::blocked_reason(&said, "").is_some() { vec![] } else { crate::board::missing_parts(&said, &parts) };
            if !missing.is_empty() && first.is_none() && !stop() && self.cloud_say_as(&sp.pid, &run, &crate::board::reask_text(&missing, &parts), Some(id)).is_ok() {
                first = Some(said);
                self.sub_update(&sp.pid, id, |s| s["contract"] = json!({"status": "asked", "missing": missing, "asked": true}));
                continue;
            }
            if !parts.is_empty() {
                let st = if missing.is_empty() { "complete" } else { "incomplete" };
                self.sub_update(&sp.pid, id, |s| s["contract"] = json!({"status": st, "missing": missing, "asked": first.is_some()}));
            }
            break (match first {
                Some(f) => format!("{}\n\n(After Vabrik's reminder about the missing parts:)\n{}", f.trim_end(), said),
                None => said,
            }, r);
        };
        let refused = crate::projects::refusal_reason(&text, "").is_some();
        let report: String = text.chars().take(20000).collect();
        self.sub_update(&sp.pid, id, |s| s["report"] = json!(report));
        let tip = str_of(&work["work"], "tip").to_string();
        if !tip.is_empty() {
            let base = self.cloud_base(&dir, &work, &tip);
            let (role, model) = (str_of(&sp.role, "name"), &sp.role["model"]);
            let label = self.find_sub(id).map(|(_, s)| str_of(&s, "modelLabel").to_string()).unwrap_or_default();
            let (wt, changed) = self.cloud_copy(&sp.pid, id, &dir, &base, &tip, (role, model, &label)).map_err(|e| format!("Its work is on GitHub ({}), but it could not be brought here: {}", str_of(&work["work"], "branch"), e))?;
            let n = changed.as_array().map_or(0, Vec::len);
            self.sub_update(&sp.pid, id, |s| (s["worktree"], s["changed"]) = (wt, changed));
            self.cloud_mark(&sp.pid, &run, |r| r["piece"] = json!({"tip": tip, "sub": if n > 0 { json!(id) } else { Value::Null }, "files": n}))?;
        }
        if let Some(why) = crate::projects::blocked_reason(&text, "") {
            return Err(crate::projects::blocked_say(&why));
        }
        Ok(if refused { "refused".into() } else { "done".into() })
    }
    /// The worker is over and brought nothing here, while the run may still be at work there: what it does later comes by itself, like the work
    /// of a run that the owner began. (After a Stop it stays there: the owner did not want it)
    pub(crate) fn cloud_left(self: &Arc<Self>, pid: &str, id: &str, r: &Result<String, String>) {
        let run = self.lock().projects.recs.get(pid).and_then(|x| x["cloud"]["runs"].as_array()?.iter().find(|r| r["sub"] == json!(id) && r["piece"].is_null()).map(|r| str_of(r, "id").to_string()));
        if let Some(run) = run.filter(|_| r.as_deref() != Ok("stopped")) {
            let _ = self.cloud_mark(pid, &run, |r| r["sub"] = Value::Null);
        }
    }
    /// waits until the run has answered: its record then. None: stopped here
    fn cloud_rests(self: &Arc<Self>, pid: &str, run: &str, stop: &dyn Fn() -> bool) -> Result<Option<Value>, String> {
        loop {
            if stop() {
                return Ok(None);
            }
            let rec = self.lock().projects.recs.get(pid).cloned().ok_or("The project is gone.")?;
            if !self.cloud_on(&rec) {
                return Err(format!("The cloud was switched off for this project. {}", GOES_ON));
            }
            let r = rec["cloud"]["runs"].as_array().and_then(|a| a.iter().find(|r| r["id"] == json!(run)).cloned()).ok_or("This run in the cloud is not in the project's list any more.")?;
            if r["state"] == json!("rests") {
                return Ok(Some(r));
            }
            if r["fails"].as_u64().unwrap_or(0) >= FAILS {
                return Err(format!("It could not be looked after in the cloud: {} {}", str_of(&r, "why"), GOES_ON));
            }
            if silent(&r, now_ms()) {
                return Err(format!("It has said nothing for {} hours. {}", QUIET / 3_600_000, GOES_ON));
            }
            if self.cfg.test_mode || crate::cloud::due(&r, now_ms()) {
                let _ = self.cloud_look(pid, run);
            }
            let end = now_ms() + if self.cfg.test_mode { 200 } else { 2000 };
            while now_ms() < end && !stop() {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_writer_with_claude_has_places_there() {
        let r = |p: &str, may: &str, n: u64| json!({"name": "coder", "model": {"provider": p, "id": "m"}, "permission": may, "inCloud": n});
        assert_eq!((places(&r("claude", "write", 1)), places(&r("claude", "run", 99))), (1, MOST));
        for x in [r("claude", "read", 3), r("local", "write", 3), r("codex", "run", 3), json!({"name": "coder", "model": {"provider": "claude"}, "permission": "write"})] {
            assert_eq!(places(&x), 0, "{}", x);
        }
    }
    #[test]
    fn the_architect_hears_of_it_only_where_it_is_on() {
        let rec = |on: bool, n: u64| json!({"cloud": {"on": on}, "roster": [{"name": "coder", "model": {"provider": "claude", "id": "m"}, "permission": "write", "inCloud": n}]});
        assert!(rules(&rec(true, 1)).contains("cloud: true"));
        assert!(rules(&rec(false, 1)).is_empty() && rules(&rec(true, 0)).is_empty());
    }
    /// a night without a look is no silence
    #[test]
    fn silence_counts_only_where_somebody_listened() {
        let t = 1_000 * QUIET;
        assert!(!silent(&json!({"at": t}), t + 3 * QUIET) && !silent(&json!({"at": t, "looked": t + 60_000}), t + 3 * QUIET));
        assert!(!silent(&json!({"at": t, "looked": t + 3 * QUIET, "fails": 2}), t + 3 * QUIET));
        assert!(silent(&json!({"at": t, "looked": t + 3 * QUIET}), t + 3 * QUIET + 5_000));
        assert!(!silent(&json!({"at": t, "changed": t + 2 * QUIET, "looked": t + 3 * QUIET - 1}), t + 3 * QUIET));
    }
    /// its worker gave up while the run is still at work there: what comes later is the project's all the same. After a Stop it is not
    #[test]
    fn a_run_whose_worker_gave_up_is_not_lost() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("gave-up");
        let be = team(cfg, &repo);
        let run = |id: &str, sub: &str, piece: Value| json!({"id": id, "sub": sub, "piece": piece});
        be.with_proj(pid(), |r| { r["cloud"] = json!({"on": true, "runs": [run("a", "sub-1", Value::Null), run("b", "sub-2", Value::Null), run("c", "sub-3", json!({"tip": "x"}))]}); Ok(()) }).unwrap();
        be.cloud_left(pid(), "sub-1", &Err("It could not be looked after".into()));
        be.cloud_left(pid(), "sub-2", &Ok("stopped".into()));
        be.cloud_left(pid(), "sub-3", &Ok("done".into()));
        let r = rec(&be)["cloud"]["runs"].clone();
        assert_eq!((&r[0]["sub"], &r[1]["sub"], &r[2]["sub"]), (&Value::Null, &json!("sub-2"), &json!("sub-3")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
