// Architect and dispatcher (design in
// docs/DESIGN.md). Every project has an architect (the owner's chat: plan, verdicts, sign-off) and
// an optional dispatcher. With no dispatcher the architect orchestrates directly with delegate / fan_out / ask, as the
// orchestrator did before (records from before 20 Dec load that way). With one, the architect hands the plan over with
// dispatch(plan, tasks[]); the dispatcher (a child of its own, read only) runs delegate / fan_out / ask for the plan's
// steps and comes back through escalations. Vabrik forces an escalation, whatever the dispatcher's prompt says, at:
//   plan-change    a call for a step that is not in the plan (the call is not run)
//   disagreement   a review ended with VERDICT: REJECT (the reviewed work stays locked)
//   third-failure  the third failed try at one step
//   refusal        a role declined
//   done           the dispatcher's turn ended (it thinks the plan is done; it cannot sign off)
// An escalation blocks the dispatcher until the architect answers (answer(escalation, answer, tasks?)); the architect's
// dispatch / answer call returns when the next escalation arrives. "Done" exists only when the architect calls
// sign_off(summary); the dispatcher has no such tool and Vabrik refuses it from any role but the architect.
use crate::core::{close_live, LiveKind, Shared};
use crate::projects::{mref_of, one_line, refusal_reason, OD_TOOLS};
use crate::util::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub const KINDS: [&str; 8] = ["plan-change", "disagreement", "third-failure", "refusal", "incomplete-report", "holdout-failed", "done", "other"];
/// the board tools (board.rs); the dispatcher gets the first four, limited (it cannot mark a task done)
pub const BOARD_TOOLS: [&str; 7] = ["board_list", "board_get", "board_add", "board_update", "decision_log", "propose_brief", "contract_set"];
/// failed tries at one plan step before Vabrik escalates
pub const MAX_TRIES: u64 = 3;
const MAX_RUNS: usize = 200;
const DIED: &str = "The dispatcher's program ended.";
pub(crate) const MAX_ESC: usize = 500;

/// the Vabrik tools each role gets (the extension registers these; Rust refuses any other)
pub fn role_tools(role: &str) -> &'static [&'static str] {
    match role {
        "architect" => &["dispatch", "answer", "team_wait", "stop_work", "inspect", "sign_off", "board_list", "board_get", "board_add", "board_update", "decision_log", "propose_brief", "contract_set", "run_tests", "propose_rule", "publish_page", "order_holdout", "holdout_accept", "holdout_hint", "team_plan"],
        "dispatcher" => &["delegate", "fan_out", "ask", "escalate", "inspect", "board_list", "board_get", "board_add", "board_update", "run_tests"],
        // a sub-agent (any roster role): only the owner's test command, in its own folder (testrun.rs). The tools of the
        // toolbox, which every chat has, are answered before a call comes here (core.rs, toolbox/way.rs)
        "sub" => &["run_tests"],
        _ => &["delegate", "fan_out", "ask", "team_wait", "stop_work", "inspect", "sign_off", "board_list", "board_get", "board_add", "board_update", "decision_log", "propose_brief", "contract_set", "run_tests", "propose_rule", "publish_page", "order_holdout", "holdout_accept", "holdout_hint", "team_plan"],
    }
}

pub fn disp_roster_file(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.disp.md", pid))
}
pub fn disp_notes_file(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.disp-notes.md", pid))
}

/// who is calling a tool: the architect's session id is `parent` for every role (sub-agents nest under it)
pub struct ToolCtx {
    pub pid: String,
    pub parent: String,
    /// orchestrator (architect with no dispatcher) | architect | dispatcher
    pub role: String,
    /// the dispatcher's own sub-agent record
    pub disp: Option<String>,
    /// a sub-agent calling run_tests: its record id and its working folder (role "sub")
    pub sub: Option<(String, std::path::PathBuf)>,
}
impl ToolCtx {
    pub fn lead(be: &Shared, pid: &str, parent: &str) -> ToolCtx {
        let has = be.lock().projects.recs.get(pid).map(|r| r["dispatcher"].is_object()).unwrap_or(false);
        ToolCtx { pid: pid.into(), parent: parent.into(), role: if has { "architect" } else { "orchestrator" }.into(), disp: None, sub: None }
    }
    pub fn dispatcher(pid: &str, parent: &str, sub: &str) -> ToolCtx {
        ToolCtx { pid: pid.into(), parent: parent.into(), role: "dispatcher".into(), disp: Some(sub.into()), sub: None }
    }
    pub fn sub_agent(pid: &str, parent: &str, sub: &str, cwd: &std::path::Path) -> ToolCtx {
        ToolCtx { pid: pid.into(), parent: parent.into(), role: "sub".into(), disp: None, sub: Some((sub.into(), cwd.to_path_buf())) }
    }
}

fn err(text: impl Into<String>) -> Value {
    json!({"text": text.into(), "isError": true, "taskIds": []})
}
fn ok(text: impl Into<String>) -> Value {
    json!({"text": text.into(), "isError": false, "taskIds": []})
}
fn norm_kind(k: &str) -> &'static str {
    if k == crate::halts::STOPPED {
        return crate::halts::STOPPED;
    }
    let k = k.trim().to_lowercase().replace([' ', '_'], "-");
    KINDS.iter().find(|x| **x == k).copied().unwrap_or("other")
}
fn steps_of(run: &Value) -> usize {
    run["tasks"].as_array().map(|a| a.len()).unwrap_or(0).max(1)
}

impl Shared {
    /// one Vabrik tool call, checked against the caller's role
    pub fn run_tool_as(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let tool = str_of(p, "tool");
        let allowed = role_tools(&ctx.role);
        if !allowed.contains(&tool) {
            let text = match (ctx.role.as_str(), tool) {
                ("dispatcher", "sign_off") => {
                    self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "warn", "text": "Vabrik refused a sign-off from the dispatcher: only the architect can sign off."}));
                    "Only the architect can sign off. Reply with your summary instead: Vabrik passes it to the architect, who checks the work and decides.".to_string()
                }
                ("dispatcher", "dispatch" | "answer") => "Only the architect hands out plans and answers escalations. Use escalate(kind, text) to ask it.".to_string(),
                ("dispatcher", "decision_log" | "propose_brief" | "contract_set" | "propose_rule" | "publish_page" | "order_holdout" | "holdout_accept" | "holdout_hint") => "Decisions, contracts and brief proposals are the architect's. Use escalate(kind, text) to ask it.".to_string(),
                ("architect", "delegate" | "fan_out" | "ask") => "This project has a dispatcher: hand the work over with dispatch(plan, tasks[]); the dispatcher runs delegate, fan_out and ask. (Start a new architect chat if the project just got its dispatcher.)".to_string(),
                (r, t) if OD_TOOLS.contains(&t) => format!("The {} has no {} tool. Its Vabrik tools: {}.", r, t, allowed.join(", ")),
                (r, t) => format!("Unknown Vabrik tool \"{}\". The {} has {} only; commits and pushes are the owner's buttons.", t, r, allowed.join(", ")),
            };
            return err(text);
        }
        match tool {
            // (one that goes on beside its team never comes here with it: abreast.rs)
            crate::abreast::WAIT => ok("Nobody is at work for you: every report has come with its hand-out."),
            crate::stopwork::TOOL => self.stop_work(ctx, p).map_or_else(err, ok),
            "inspect" => self.arch_inspect(ctx, p),
            "sign_off" => self.arch_sign_off(ctx, p),
            "dispatch" => self.arch_dispatch(ctx, p),
            "answer" => self.arch_answer(ctx, p),
            "escalate" => self.disp_escalate(ctx, p),
            "run_tests" => self.run_tests_tool(ctx, p),
            crate::autoteam::NAME => self.team_plan(ctx, p),
            "propose_rule" => self.rules_propose(ctx, p),
            "publish_page" => self.page_publish(ctx, p),
            "order_holdout" => self.holdout_order(ctx, p),
            "holdout_accept" => self.holdout_accept(ctx, p),
            "holdout_hint" => self.holdout_hint(ctx, p),
            t if BOARD_TOOLS.contains(&t) => self.board_tool(ctx, p),
            _ if ctx.role == "dispatcher" => self.disp_work(ctx, p),
            _ => {
                let mut res = self.run_work(ctx, p);
                // the architect orchestrating directly sees a REJECT or an incomplete report itself; each is still recorded
                // as an escalation (and on the board's task)
                let rejects: Vec<String> = res["rejects"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
                let incomplete: Vec<String> = res["incomplete"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
                let seen = |kind: &str, text: String, subs: &[String]| {
                    let eid = self.new_escalation(&ctx.pid, None, &ctx.parent, kind, &text, "vabrik", true, "none", None, None);
                    let _ = self.with_proj(&ctx.pid, |r| {
                        if let Some(e) = esc_mut(r, &eid) {
                            e["answer"] = json!({"text": "(seen directly by the architect: no dispatcher)", "at": now_ms()});
                            e["delivered"] = json!(true);
                        }
                        Ok(())
                    });
                    self.board_escalation(&ctx.pid, &self.board_tids_for_subs(&ctx.pid, subs), &eid, kind);
                    eid
                };
                if !rejects.is_empty() {
                    seen("disagreement", format!("A review ended with VERDICT: REJECT on {}.", rejects.join(", ")), &rejects);
                }
                if !incomplete.is_empty() {
                    let eid = seen("incomplete-report", format!("The report of {} is incomplete after one reminder (its contract's required parts are missing).", incomplete.join(", ")), &incomplete);
                    res["text"] = json!(format!("{}\n(Escalation {}: incomplete report, recorded for you and the owner.)", str_of(&res, "text"), eid));
                }
                res
            }
        }
    }

    // ---- escalations
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_escalation(self: &Arc<Self>, pid: &str, run: Option<&str>, sid: &str, kind: &str, text: &str, from: &str, forced: bool, blocking: &str, sub: Option<&str>, step: Option<u64>) -> String {
        let id = format!("e-{}", rand_hex(3));
        let e = json!({"id": id, "run": run, "sid": sid, "kind": norm_kind(kind), "text": text.chars().take(20000).collect::<String>(), "from": from, "forced": forced,
            "blocking": blocking, "sub": sub, "step": step, "at": now_ms(), "delivered": false, "answer": null});
        let _ = self.with_proj(pid, |r| {
            if !r["escalations"].is_array() {
                r["escalations"] = json!([]);
            }
            let a = r["escalations"].as_array_mut().unwrap();
            a.push(e.clone());
            let n = a.len();
            if n > MAX_ESC {
                a.drain(..n - MAX_ESC);
            }
            if let Some(run) = run.and_then(|rid| run_mut(r, rid)) {
                if run["status"] == json!("running") {
                    run["status"] = json!(if blocking == "turn-end" { "reported" } else { "escalated" });
                }
            }
            Ok(())
        });
        // (that the work stopped, its chat says already)
        if kind != crate::halts::STOPPED {
            self.emit(json!({"t": "notice", "sid": sid, "level": "warn", "text": format!("Escalation {} ({}{}) to the architect: {}", id, norm_kind(kind), if forced { ", forced by Vabrik" } else { "" }, one_line(text, 300))}));
        }
        self.push_sessions();
        id
    }

    /// the dispatcher waits for the architect's answer to one escalation (or a stop)
    fn wait_answer(self: &Arc<Self>, pid: &str, eid: &str, disp: &str) -> Result<String, String> {
        let mut end = now_ms() + self.cfg.sub_timeout_ms;
        let mut looked = now_ms();
        loop {
            {
                let c = self.lock();
                let Some(r) = c.projects.recs.get(pid) else { return Err("The project is gone.".into()) };
                // (a project that is paused has nobody who could answer)
                let since = now_ms().saturating_sub(std::mem::replace(&mut looked, now_ms()));
                if crate::pause::is(r) {
                    end += since;
                }
                if let Some(e) = r["escalations"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(eid))) {
                    if e["answer"].is_object() && e["answer"]["over"] != json!(true) {
                        return Ok(str_of(&e["answer"], "text").to_string());
                    }
                } else {
                    return Err("The escalation is gone.".into());
                }
                if c.projects.cancel.contains(disp) || self.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    return Err("Stopped by the owner.".into());
                }
                let run_open = r["dispatches"].as_array().map(|a| a.iter().any(|d| d["sub"] == json!(disp) && matches!(str_of(d, "status"), "running" | "escalated" | "reported"))).unwrap_or(false);
                if !run_open {
                    return Err("The dispatcher run was closed.".into());
                }
            }
            if now_ms() > end {
                return Err("No answer from the architect in time.".into());
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    /// the architect's dispatch / answer call returns when the run has news: the next escalation, or its end
    fn arch_wait(self: &Arc<Self>, pid: &str, run_id: &str) -> Value {
        loop {
            let (news, disp, status, why) = {
                let c = self.lock();
                let Some(r) = c.projects.recs.get(pid) else { return err("The project is gone.") };
                let Some(run) = r["dispatches"].as_array().and_then(|a| a.iter().find(|d| d["id"] == json!(run_id))).cloned() else { return err("The dispatcher run is gone.") };
                let disp = str_of(&run, "sub").to_string();
                let news = r["escalations"].as_array().and_then(|a| a.iter().find(|e| e["run"] == json!(run_id) && e["answer"].is_null() && e["delivered"] != json!(true)).cloned());
                let stop = c.projects.cancel.contains(&disp) || self.quitting.load(std::sync::atomic::Ordering::SeqCst);
                (news, disp, if stop { "stop".to_string() } else { str_of(&run, "status").to_string() }, run["why"].as_str().map(|w| format!(": {}", w)).unwrap_or_default())
            };
            if status == "stop" {
                self.stop_run(pid, run_id, "Stopped by the owner.");
                return json!({"text": format!("The dispatcher run {} was stopped by the owner.", run_id), "isError": true, "stop": true, "taskIds": []});
            }
            if let Some(e) = news {
                let eid = str_of(&e, "id").to_string();
                let _ = self.with_proj(pid, |r| {
                    if let Some(x) = esc_mut(r, &eid) {
                        x["delivered"] = json!(true);
                    }
                    Ok(())
                });
                return ok(self.esc_text(pid, run_id, &disp, &e));
            }
            if matches!(status.as_str(), "stopped" | "interrupted" | "signed-off" | "superseded") {
                return err(format!("The dispatcher run {} has ended ({}{}).", run_id, status, why));
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }

    /// what the architect reads for one escalation: the dispatcher's words, the run's sub-agents with their ids
    fn esc_text(&self, pid: &str, run_id: &str, disp: &str, e: &Value) -> String {
        let subs: Vec<Value> = self.lock().projects.recs.get(pid).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default().into_iter().filter(|s| s["via"] == json!(disp)).collect();
        let eid = str_of(e, "id");
        let mut t = if e["kind"] == json!("done") {
            format!("The dispatcher reports run {} done (escalation {}, forced by Vabrik: only you can sign off). Its summary:\n{}\n", run_id, eid, str_of(e, "text"))
        } else {
            format!(
                "ESCALATION {} from the dispatcher (kind: {}{}) in run {}{}:\n{}\n",
                eid,
                str_of(e, "kind"),
                if e["forced"] == json!(true) { ", forced by Vabrik" } else { "" },
                run_id,
                e["step"].as_u64().map(|s| format!(", step {}", s)).unwrap_or_default(),
                str_of(e, "text")
            )
        };
        if subs.is_empty() {
            t.push_str("No sub-agents have run in this run yet.\n");
        } else {
            t.push_str("Sub-agents in this run (inspect(id) shows a report and diff):\n");
            for s in subs.iter().rev().take(40).collect::<Vec<_>>().into_iter().rev() {
                t.push_str(&format!(
                    "- {} {} on {}, step {}, {}{}{}: {}\n",
                    str_of(s, "id"),
                    str_of(s, "role"),
                    str_of(s, "modelLabel"),
                    s["step"].as_u64().map(|x| x.to_string()).unwrap_or("-".into()),
                    str_of(s, "status"),
                    s["verdict"].as_str().map(|v| format!(", verdict {}", v)).unwrap_or_default(),
                    if crate::notes::rejected(s) { ", REJECTED by a review (locked)" } else { "" },
                    one_line(str_of(s, "task"), 100)
                ));
            }
        }
        if e["kind"] == json!("done") {
            t.push_str(&format!("Check the work, then sign_off(summary) to accept it, or answer(\"{}\", what to change[, tasks]) to send it back.", eid));
        } else {
            t.push_str(&format!("Reply with answer(\"{}\", your decision[, tasks]); tasks adds steps to the plan.", eid));
        }
        t
    }

    /// the dispatcher's program ended in the middle of its run: nobody would ever answer the architect who waits for it
    pub(crate) fn disp_died(self: &Arc<Self>, pid: &str, disp: &str) {
        if let Some(run) = self.disp_run(pid, disp).filter(|r| matches!(str_of(r, "status"), "running" | "escalated")) {
            self.stop_run(pid, str_of(&run, "id"), DIED);
        }
    }
    /// the run is over (owner's stop, a new plan): the dispatcher's child closes, its record says why
    pub(crate) fn stop_run(self: &Arc<Self>, pid: &str, run_id: &str, why: &str) {
        let disp = self.lock().projects.recs.get(pid).and_then(|r| r["dispatches"].as_array().and_then(|a| a.iter().find(|d| d["id"] == json!(run_id)).map(|d| str_of(d, "sub").to_string())));
        let st = if why.starts_with("Stopped") || why == DIED { "stopped" } else { "superseded" };
        let _ = self.with_proj(pid, |r| {
            if let Some(d) = run_mut(r, run_id) {
                if matches!(str_of(d, "status"), "running" | "escalated" | "reported") {
                    (d["status"], d["why"]) = (json!(st), json!(why));
                    d["ended"] = json!(now_ms());
                }
            }
            esc_over(r);
            Ok(())
        });
        if let Some(d) = disp {
            self.close_dispatcher(pid, &d, if st == "stopped" { "stopped" } else { "done" }, Some(why));
        }
    }

    /// a chat was deleted: its dispatcher has nobody to come back to, and what waited for an answer there hears none any more
    pub(crate) fn asks_gone(self: &Arc<Self>, sid: &str) {
        let of = |x: &Value| str_of(x, "sid") == sid;
        let waits = |e: &Value| of(e) && e["answer"].is_null() && e["run"].is_null();
        let all: Vec<(String, Vec<String>, bool)> = self.lock().projects.recs.iter().map(|(p, r)| (p.clone(), rows(r, "dispatches").filter(|d| of(d) && run_open(d)).map(|d| str_of(d, "id").to_string()).collect(), rows(r, "escalations").any(waits))).collect();
        for (pid, runs, asks) in all {
            for run in runs {
                self.stop_run(&pid, &run, "Stopped: its chat was deleted.");
            }
            if asks {
                let _ = self.with_proj(&pid, |r| {
                    for e in r["escalations"].as_array_mut().into_iter().flatten().filter(|e| waits(e)) {
                        e["answer"] = json!({"text": "Its chat was deleted.", "at": now_ms(), "by": "vabrik"});
                    }
                    Ok(())
                });
            }
        }
    }

    fn close_dispatcher(self: &Arc<Self>, pid: &str, disp: &str, status: &str, why: Option<&str>) {
        let lid = {
            let mut c = self.lock();
            c.projects.cancel.remove(disp);
            c.projects.sub_lids.remove(disp)
        };
        if let Some(lid) = lid {
            self.abort_live(lid);
            let mut c = self.lock();
            close_live(&mut c, lid);
        }
        let why = why.map(String::from);
        self.sub_update(pid, disp, |s| {
            if matches!(str_of(s, "status"), "working" | "queued" | "waiting") {
                s["status"] = json!(status);
                s["ended"] = json!(now_ms());
                if status == "stopped" {
                    s["error"] = json!(why);
                }
            }
        });
    }

    // ---- architect tools
    fn arch_dispatch(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return err("The project is gone.") };
        if !rec["dispatcher"].is_object() {
            return err("This project has no dispatcher: use delegate, fan_out and ask yourself.");
        }
        let plan = str_of(p, "plan").trim().to_string();
        if plan.is_empty() {
            return err("dispatch needs the plan.");
        }
        let tasks: Vec<String> = p["tasks"].as_array().map(|a| a.iter().map(js_string).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()).unwrap_or_default();
        if tasks.len() > 32 {
            return err("A plan has at most 32 steps.");
        }
        for d in rec["dispatches"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            if d["sid"] == json!(ctx.parent) {
                match str_of(d, "status") {
                    "running" | "escalated" => {
                        return err(format!("Run {} is still open: answer its escalation (or wait for its report) before dispatching a new plan.", str_of(d, "id")));
                    }
                    "reported" => self.stop_run(&ctx.pid, str_of(d, "id"), "Replaced by a new plan from the architect."),
                    _ => {}
                }
            }
        }
        // (the plan is read by another maker's model first: second.rs)
        if let Err(t) = self.second_look(ctx, &plan, &tasks, None) {
            return ok(t);
        }
        let run_id = format!("d-{}", rand_hex(3));
        let disp = match self.disp_start(ctx, &rec, &run_id, &plan) {
            Ok(d) => d,
            Err(e) => return err(format!("The dispatcher did not start: {}", e)),
        };
        let steps = if tasks.is_empty() { vec![plan.clone()] } else { tasks.clone() };
        let board = self.board_add_steps(&ctx.pid, &ctx.parent, &run_id, &steps, 1);
        let run = json!({"id": run_id, "sid": ctx.parent, "sub": disp.0, "plan": plan, "tasks": tasks, "tries": {}, "status": "running", "started": now_ms(), "ended": null, "signoff": null, "boardTasks": board});
        let _ = self.with_proj(&ctx.pid, |r| {
            if !r["dispatches"].is_array() {
                r["dispatches"] = json!([]);
            }
            let a = r["dispatches"].as_array_mut().unwrap();
            a.push(run.clone());
            let n = a.len();
            if n > MAX_RUNS {
                a.drain(..n - MAX_RUNS);
            }
            Ok(())
        });
        self.sub_update(&ctx.pid, &disp.0, |s| s["run"] = json!(run_id));
        self.write_board_digest(&ctx.pid, None);
        let mut brief = format!("Plan from the architect (run {}):\n{}\n\nSteps:\n", run_id, plan);
        if tasks.is_empty() {
            brief.push_str("1. The plan above.\n");
        }
        for (i, t) in tasks.iter().enumerate() {
            brief.push_str(&format!("{}. {}{}\n", i + 1, t, board.get(i).map(|b| format!(" (board task {})", b)).unwrap_or_default()));
        }
        if tasks.is_empty() {
            if let Some(b) = board.first() {
                brief.push_str(&format!("(board task {})\n", b));
            }
        }
        brief.push_str("\nRun the steps with delegate / fan_out / ask, giving step=<number> on every call. When every step is done (or you are stuck), reply with a short summary that names the sub-agent ids; the architect checks the work and signs off.");
        if let Err(e) = self.request(disp.1, "prompt", json!({"message": brief}), 15000) {
            self.stop_run(&ctx.pid, &run_id, "Stopped: the dispatcher did not take the plan.");
            return err(format!("The dispatcher did not take the plan: {}", e));
        }
        self.push_sessions();
        self.arch_wait(&ctx.pid, &run_id)
    }

    /// the dispatcher's child: a worker under the architect's session, recorded as a sub-agent of kind "dispatch"
    fn disp_start(self: &Arc<Self>, ctx: &ToolCtx, rec: &Value, run_id: &str, plan: &str) -> Result<(String, u64), String> {
        let m = rec["dispatcher"].clone();
        let (_, mid) = mref_of(&m);
        let card = self.card_for(&m).ok_or_else(|| format!("The dispatcher's model \"{}\" is missing or invalid.", mid))?;
        self.write_roster_file(&ctx.pid);
        let id = format!("sub-{}", rand_hex(5));
        let mut opts = self.lead_opts(&card, "dispatcher", &disp_roster_file(&self.cfg, &ctx.pid), &disp_notes_file(&self.cfg, &ctx.pid), LiveKind::Disp { pid: ctx.pid.clone(), parent: ctx.parent.clone(), sub: id.clone() })?;
        let sess = self.cfg.sessions_dir.join("subs").join(&ctx.pid);
        let _ = std::fs::create_dir_all(&sess);
        opts.session_dir = Some(sess);
        let key = crate::notes::mkey(&m);
        let label = self.labels().get(&key).cloned().unwrap_or(mid.clone());
        let (note, verify) = crate::notes::note_of(&self.model_notes(), &key);
        let rec0 = json!({"id": id, "parent": ctx.parent, "role": "dispatcher", "model": {"provider": m["provider"], "id": m["id"]}, "modelLabel": label, "task": plan, "files": [],
            "kind": "dispatch", "taskId": crate::projects::task_id(plan), "permission": "read", "status": "working", "created": now_ms(), "started": now_ms(), "ended": null,
            "report": "", "sid": null, "file": null, "worktree": null, "applied": null, "error": null, "changed": [], "call": "", "notesApplied": !note.is_empty(),
            "verify": verify, "review": null, "override": null, "reviewAttempts": [], "via": null, "step": null, "run": run_id});
        let _ = self.with_proj(&ctx.pid, |r| {
            r["subs"].as_array_mut().unwrap().push(rec0.clone());
            Ok(())
        });
        let th = str_of(&m, "thinking");
        let th = crate::cards::fit_level(Some(&card), th);
        let folder = str_of(rec, "folder").to_string();
        let lid = match self.open_live_opts(None, &folder, None, Some(&th), &opts) {
            Ok(l) => l,
            Err(e) => {
                self.sub_update(&ctx.pid, &id, |s| {
                    s["status"] = json!("failed");
                    s["error"] = json!(e);
                    s["ended"] = json!(now_ms());
                });
                return Err(e);
            }
        };
        let (sid, file) = {
            let mut c = self.lock();
            c.projects.sub_lids.insert(id.clone(), lid);
            let l = c.lives.get(&lid).ok_or("the dispatcher exited")?;
            (l.id.clone(), l.file.clone())
        };
        self.sub_update(&ctx.pid, &id, |s| {
            s["sid"] = json!(sid);
            s["file"] = json!(file);
        });
        Ok((id, lid))
    }

    fn arch_answer(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let eid = str_of(p, "escalation").trim().to_string();
        let ans = str_of(p, "answer").trim().to_string();
        if ans.is_empty() {
            return err("answer needs the escalation id and your answer.");
        }
        let tasks: Vec<String> = p["tasks"].as_array().map(|a| a.iter().map(js_string).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()).unwrap_or_default();
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return err("The project is gone.") };
        let Some(e) = rec["escalations"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(eid))).cloned() else {
            return err(format!("There is no escalation \"{}\".", eid));
        };
        if e["answer"].is_object() {
            return err(format!("Escalation {} is already answered.", eid));
        }
        let Some(run_id) = e["run"].as_str().map(String::from) else { return err("That escalation belongs to no dispatcher run.") };
        let Some(run) = rec["dispatches"].as_array().and_then(|a| a.iter().find(|d| d["id"] == json!(run_id))).cloned() else { return err("The dispatcher run is gone.") };
        if !matches!(str_of(&run, "status"), "running" | "escalated" | "reported") {
            return err(format!("The dispatcher run {} has ended ({}).", run_id, str_of(&run, "status")));
        }
        let disp = str_of(&run, "sub").to_string();
        let turn_end = e["blocking"] == json!("turn-end");
        // the answer first: the owner may be answering the same one from another device, and only one of the two counts
        let first = match self.with_proj(&ctx.pid, |r| {
            esc_claim(r, &eid, json!({"text": ans, "at": now_ms(), "tasks": tasks}))?;
            let mut n = 1;
            if let Some(d) = run_mut(r, &run_id) {
                if let Some(a) = d["tasks"].as_array_mut() {
                    n = a.len() + 1;
                    a.extend(tasks.iter().map(|t| json!(t)));
                }
                d["status"] = json!("running");
            }
            Ok(n)
        }) {
            Ok(n) => n,
            Err(x) => return err(x),
        };
        let added = if tasks.is_empty() { vec![] } else { self.board_add_steps(&ctx.pid, &ctx.parent, &run_id, &tasks, first) };
        let _ = self.with_proj(&ctx.pid, |r| {
            if let Some(d) = run_mut(r, &run_id) {
                if !d["boardTasks"].is_array() {
                    d["boardTasks"] = json!([]);
                }
                if let Some(b) = d["boardTasks"].as_array_mut() {
                    b.extend(added.iter().map(|t| json!(t)));
                }
            }
            Ok(())
        });
        self.write_board_digest(&ctx.pid, None);
        self.push_sessions();
        if turn_end {
            // the dispatcher had finished its turn: the answer is its next prompt
            let lid = self.lock().projects.sub_lids.get(&disp).copied();
            let Some(lid) = lid else { return err("The dispatcher's child is gone; dispatch the plan again.") };
            let n = steps_of(&self.lock().projects.recs.get(&ctx.pid).and_then(|r| r["dispatches"].as_array().and_then(|a| a.iter().find(|d| d["id"] == json!(run_id)).cloned())).unwrap_or(json!({})));
            let mut msg = format!("The architect answers ({}):\n{}\n", eid, ans);
            if !tasks.is_empty() {
                msg.push_str(&format!("New plan steps (the plan now has {} steps):\n", n));
                for (i, t) in tasks.iter().enumerate() {
                    msg.push_str(&format!("{}. {}\n", n - tasks.len() + i + 1, t));
                }
            }
            if let Err(x) = self.request(lid, "prompt", json!({"message": msg}), 15000) {
                return err(format!("The dispatcher did not take the answer: {}", x));
            }
        }
        self.arch_wait(&ctx.pid, &run_id)
    }

    fn arch_sign_off(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let summary = str_of(p, "summary").trim().to_string();
        if summary.is_empty() {
            return err("sign_off needs a summary of what you accept.");
        }
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return err("The project is gone.") };
        let run = rec["dispatches"].as_array().and_then(|a| a.iter().rev().find(|d| d["sid"] == json!(ctx.parent) && matches!(str_of(d, "status"), "running" | "escalated" | "reported")).cloned());
        if let Some(run) = &run {
            let rid = str_of(run, "id");
            if str_of(run, "status") == "running" {
                return err(format!("The dispatcher is still working on run {}: wait for its report (the result of dispatch or answer) before signing off.", rid));
            }
            if let Some(e) = rec["escalations"].as_array().and_then(|a| a.iter().find(|e| e["run"] == json!(rid) && e["answer"].is_null() && e["kind"] != json!("done"))) {
                return err(format!("Escalation {} ({}) is still open: answer it before signing off.", str_of(e, "id"), str_of(e, "kind")));
            }
        }
        let head = crate::notes::arch_of(&rec).clone();
        let label = self.labels().get(&crate::notes::mkey(&head)).cloned().unwrap_or_default();
        let run_id = run.as_ref().map(|r| str_of(r, "id").to_string());
        // the board: the named tasks (or every task in review) become done; this is the only way to "done"
        let want: Option<Vec<String>> = p["tasks"].as_array().map(|a| a.iter().map(js_string).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect());
        // the owner's test command gates the sign-off (testrun.rs): every task it would mark done needs a passing
        // run_tests after its latest report, or the architect's reason, which the owner sees
        let mut waived: Vec<(String, String)> = vec![];
        let reason = p["untested_reason"].as_str().or(p["reason"].as_str()).map(|s| s.trim().to_string()).unwrap_or_default();
        if crate::testrun::test_conf(&rec).is_some() {
            let board = rec["board"].as_array().cloned().unwrap_or_default();
            let ids: Vec<String> = match &want {
                Some(v) => v.clone(),
                None => board.iter().filter(|t| t["status"] == json!("review")).map(|t| str_of(t, "id").to_string()).collect(),
            };
            let mut bad: Vec<(String, String)> = vec![];
            for id in &ids {
                if let Some(t) = board.iter().find(|t| t["id"] == json!(id)) {
                    if matches!(str_of(t, "status"), "done" | "queued" | "running") {
                        continue;
                    }
                    // (what was found runs by itself wherever there is code: only what fails is in the way)
                    if let Some(why) = crate::testrun::untested_why(t).filter(|_| !crate::tested::found(&rec) || crate::tested::failed_last(t)) {
                        bad.push((id.clone(), why));
                    }
                }
            }
            if ids.is_empty() {
                // nothing on the board: the project's latest run counts
                let last = rec["testRuns"].as_array().and_then(|a| a.last()).cloned();
                let found = crate::tested::found(&rec);
                if last.map(|r| r["pass"] != json!(true) && !(found && r["before"] == json!(true))).unwrap_or(!found) {
                    bad.push(("(project)".into(), "no passing run_tests on the project".into()));
                }
            }
            if !bad.is_empty() {
                if reason.is_empty() {
                    let list = bad.iter().map(|(i, w)| format!("{}: {}", i, w)).collect::<Vec<_>>().join("; ");
                    return err(format!(
                        "Sign-off refused: this project has a test command and {}. Run run_tests (task or sub) and fix what fails, or call sign_off again with untested_reason saying why you sign off without passing tests (the owner sees it on the board).",
                        list
                    ));
                }
                waived = bad;
            }
        }
        // and somebody has to have judged what was done last for it (judged.rs), or the reason says why not
        let review: Vec<String> = want.clone().unwrap_or_else(|| rec["board"].as_array().into_iter().flatten().filter(|t| t["status"] == json!("review")).map(|t| str_of(t, "id").to_string()).collect());
        let alone: Vec<(String, String)> = review.iter().filter_map(|id| crate::judged::missing(&rec, id).map(|w| (id.clone(), w))).collect();
        if !alone.is_empty() && reason.is_empty() {
            return err(format!(
                "Sign-off refused: {}. Have what was rejected fixed (delegate with its board_id), or ask the {} about it with \"review of <that id>\" in the question. Or call sign_off again with untested_reason saying why you sign it off anyway (the owner sees it on the board).",
                alone.iter().map(|(i, w)| format!("{}: {}", i, w)).collect::<Vec<_>>().join("; "),
                crate::judged::judge_of(&rec, &Value::Null).map(|j| str_of(j, "name").to_string()).unwrap_or("judge".into())
            ));
        }
        let named = want.as_ref().map(|v| !v.is_empty()).unwrap_or(false);
        let (done_ids, not_done) = self.board_signoff(&ctx.pid, want, &summary, &ctx.role);
        // the named tasks could not be signed off (hidden checks, still running, unknown): nothing is recorded
        if named && done_ids.is_empty() && !not_done.is_empty() {
            return err(format!("Nothing was signed off: {}.", not_done.join("; ")));
        }
        if !waived.is_empty() {
            let w2 = waived.clone();
            let (rsn, by, sid) = (reason.clone(), ctx.role.clone(), ctx.parent.clone());
            let _ = self.with_proj(&ctx.pid, |r| {
                for (id, why) in &w2 {
                    if let Some(t) = crate::board::task_mut(r, id) {
                        t["untested"] = json!({"reason": rsn, "why": why, "by": by, "at": now_ms()});
                        crate::board::push_hist(t, &by, &format!("signed off WITHOUT passing tests ({}): {}", why, one_line(&rsn, 160)));
                    }
                }
                if !r["testWaivers"].is_array() {
                    r["testWaivers"] = json!([]);
                }
                r["testWaivers"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": by, "sid": sid, "reason": rsn, "tasks": w2.iter().map(|(i, w)| json!({"id": i, "why": w})).collect::<Vec<_>>(), "seen": false}));
                Ok(())
            });
            self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "warn", "text": format!("Signed off without passing tests ({}): {}", waived.iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>().join(", "), one_line(&reason, 200))}));
        }
        let alone: Vec<(String, String)> = alone.into_iter().filter(|(i, _)| done_ids.contains(i)).collect();
        if !alone.is_empty() {
            let _ = self.with_proj(&ctx.pid, |r| {
                for (id, why) in &alone {
                    if let Some(t) = crate::board::task_mut(r, id) {
                        t["unjudged"] = json!({"reason": reason, "why": why, "by": ctx.role, "at": now_ms()});
                        crate::board::push_hist(t, &ctx.role, &format!("signed off although {}: {}", why, one_line(&reason, 160)));
                    }
                }
                Ok(())
            });
            self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "warn", "text": format!("Signed off without a judge's yes ({}): {}", alone.iter().map(|(i, _)| i.as_str()).collect::<Vec<_>>().join(", "), one_line(&reason, 200))}));
        }
        let so = json!({"summary": summary, "at": now_ms(), "sid": ctx.parent, "run": run_id, "model": head, "modelLabel": label, "role": ctx.role, "tasks": done_ids});
        let _ = self.with_proj(&ctx.pid, |r| {
            if let Some(rid) = &run_id {
                if let Some(a) = r["escalations"].as_array_mut() {
                    for e in a.iter_mut().filter(|e| e["run"] == json!(rid) && e["answer"].is_null()) {
                        e["answer"] = json!({"text": "(signed off)", "at": now_ms()});
                        e["delivered"] = json!(true);
                    }
                }
                if let Some(d) = run_mut(r, rid) {
                    d["status"] = json!("signed-off");
                    d["ended"] = json!(now_ms());
                    d["signoff"] = so.clone();
                }
            }
            if !r["signoffs"].is_array() {
                r["signoffs"] = json!([]);
            }
            r["signoffs"].as_array_mut().unwrap().push(so.clone());
            Ok(())
        });
        {
            let stub = self.tl_ctx_stub(ctx);
            let x = if done_ids.is_empty() { "sign_off".to_string() } else { format!("sign_off {}", done_ids.join(", ")) };
            let untested: Vec<&String> = waived.iter().map(|(i, _)| i).collect();
            self.tl(&ctx.pid, crate::timeline::mark(&stub, "sign", &x, json!({"summary": crate::timeline::cap_value(&json!(summary), 400), "tasks": done_ids, "untested": untested, "runId": run_id, "notDone": not_done})));
        }
        if let Some(run) = &run {
            self.close_dispatcher(&ctx.pid, str_of(run, "sub"), "done", None);
        }
        if !done_ids.is_empty() {
            self.pulls_next(&ctx.pid);
        }
        self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "info", "text": format!("Signed off by the {} ({}): {}", ctx.role, label, one_line(&summary, 200))}));
        self.push_sessions();
        let mut t = format!("Signed off{}. The owner sees it on the project page; applying diffs, commits and pushes stay the owner's, or Vabrik does them where the owner has set that.", run_id.map(|r| format!(" (run {})", r)).unwrap_or_default());
        if !done_ids.is_empty() {
            t.push_str(&format!("\nBoard tasks now done: {}.", done_ids.join(", ")));
            // (their copies have nothing any more that is not in the folder or on a branch: tidy.rs)
            let (me, pid, l) = (self.clone(), ctx.pid.clone(), done_ids.clone());
            std::thread::spawn(move || me.copies_clear(&pid, &l));
        }
        let idle = crate::judged::unused(&rec);
        if !idle.is_empty() {
            t.push_str(&format!("\nThese roles have done nothing in this project so far: {}. If the owner meant them to have a part in it, it is not finished yet.", idle.join(", ")));
        }
        if !not_done.is_empty() {
            t.push_str(&format!("\nNot signed off: {}.", not_done.join("; ")));
        }
        // (what was signed off goes in first: what is not there yet cannot be tried out)
        if !done_ids.is_empty() {
            let stops = self.stops_of(&ctx.parent);
            let over = || self.stops_of(&ctx.parent) != stops || self.quitting.load(std::sync::atomic::Ordering::SeqCst);
            self.finish_waits(&ctx.pid, &over);
            self.mq_settled(&ctx.pid, &over);
        }
        // (while there is time, it is not the end but the next round)
        let more = self.rounds_next(ctx, p, &done_ids);
        t.push_str(&match &more {
            Some(m) => m.clone(),
            None => self.played(ctx),
        });
        // (a card that says "ready" comes when nothing follows any more; one that the architect names comes at once)
        if !(crate::rounds::goes(&self.lock().projects.recs.get(&ctx.pid).cloned().unwrap_or_default(), &ctx.parent) && str_of(p, "milestone").trim().is_empty()) {
            t.push_str(&self.checkin_put(ctx, p));
        }
        ok(t)
    }

    fn arch_inspect(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let id = str_of(p, "id").trim().to_string();
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return err("The project is gone.") };
        if let Some(s) = rec["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(id))) {
            let mut t = format!(
                "{} {} on {} ({}), status {}{}\nTask: {}\n",
                id,
                str_of(s, "role"),
                str_of(s, "modelLabel"),
                str_of(s, "kind"),
                str_of(s, "status"),
                s["step"].as_u64().map(|x| format!(", step {}", x)).unwrap_or_default(),
                str_of(s, "task")
            );
            if let Some(v) = s["verdict"].as_str() {
                t.push_str(&format!("Its verdict: {}\n", v));
            }
            if crate::notes::rejected(s) {
                t.push_str(&format!("A review by {} ended with VERDICT: REJECT: Apply is locked (inspect(\"{}\") shows why).\n", str_of(&s["rejected"], "role"), str_of(&s["rejected"], "by")));
            } else if crate::notes::unverified(s) {
                t.push_str("UNVERIFIED (always-verify model, not reviewed yet): Apply is locked.\n");
            }
            if !s["error"].is_null() {
                t.push_str(&format!("Error: {}\n", str_of(s, "error")));
            }
            t.push_str(&format!("Report:\n{}\n", str_of(s, "report")));
            if s["worktree"].is_object() && s["worktree"]["discarded"] != json!(true) {
                if let Ok(d) = self.sub_diff(&id) {
                    let cut: String = str_of(&d, "diff").chars().take(8000).collect();
                    if !cut.trim().is_empty() {
                        t.push_str(&format!("Diff (branch {}):\n```diff\n{}\n```\n", str_of(&s["worktree"], "branch"), cut.trim_end()));
                    }
                }
            }
            return ok(t);
        }
        if let Some(e) = rec["escalations"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(id))) {
            return ok(format!("{} ({}, from {}): {}\nAnswer: {}", id, str_of(e, "kind"), str_of(e, "from"), str_of(e, "text"), if e["answer"].is_object() { str_of(&e["answer"], "text").to_string() } else { "(open)".into() }));
        }
        if let Some(d) = rec["dispatches"].as_array().and_then(|a| a.iter().find(|d| d["id"] == json!(id))) {
            let tasks: Vec<String> = d["tasks"].as_array().map(|a| a.iter().enumerate().map(|(i, t)| format!("{}. {}", i + 1, js_string(t))).collect()).unwrap_or_default();
            return ok(format!("Run {} ({}), dispatcher {}\nPlan: {}\nSteps:\n{}\nFailed tries per step: {}", id, str_of(d, "status"), str_of(d, "sub"), str_of(d, "plan"), tasks.join("\n"), d["tries"]));
        }
        err(format!("Nothing with the id \"{}\" in this project (sub-agent, escalation or run ids).", id))
    }

    // ---- dispatcher tools
    fn disp_run(&self, pid: &str, disp: &str) -> Option<Value> {
        self.lock().projects.recs.get(pid).and_then(|r| r["dispatches"].as_array().and_then(|a| a.iter().rev().find(|d| d["sub"] == json!(disp)).cloned()))
    }

    fn disp_escalate(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let disp = ctx.disp.clone().unwrap_or_default();
        let Some(run) = self.disp_run(&ctx.pid, &disp) else { return err("No dispatcher run is open.") };
        let text = str_of(p, "text").trim().to_string();
        if text.is_empty() {
            return err("escalate needs a kind and a text.");
        }
        let kind = norm_kind(str_of(p, "kind"));
        let eid = self.new_escalation(&ctx.pid, Some(str_of(&run, "id")), &ctx.parent, kind, &text, "dispatcher", false, "tool", Some(&disp), p["step"].as_u64());
        match self.wait_answer(&ctx.pid, &eid, &disp) {
            Ok(a) => ok(format!("The architect answers ({}):\n{}", eid, a)),
            Err(e) => json!({"text": format!("No answer to {}: {}", eid, e), "isError": true, "stop": true, "taskIds": []}),
        }
    }

    /// delegate / fan_out / ask from the dispatcher: the step must be in the plan; failures, refusals and REJECT
    /// verdicts are counted and escalated by Vabrik before the dispatcher sees the result
    fn disp_work(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let disp = ctx.disp.clone().unwrap_or_default();
        let Some(run) = self.disp_run(&ctx.pid, &disp) else { return err("No dispatcher run is open.") };
        let run_id = str_of(&run, "id").to_string();
        let n = steps_of(&run);
        let step = p["step"].as_u64().or_else(|| p["step"].as_str().and_then(|s| s.trim().parse().ok())).or(if n == 1 { Some(1) } else { None });
        let what = match str_of(p, "tool") {
            "fan_out" => p["tasks"].as_array().map(|a| a.iter().map(js_string).collect::<Vec<_>>().join(" | ")).unwrap_or_default(),
            "ask" => str_of(p, "question").to_string(),
            _ => str_of(p, "task").to_string(),
        };
        if !matches!(step, Some(s) if s >= 1 && s as usize <= n) {
            let text = format!(
                "The dispatcher's {} call for the role \"{}\" is not a step of the plan (step given: {}; the plan has {} step{}). Its task: {}",
                str_of(p, "tool"),
                str_of(p, "role"),
                if p["step"].is_null() { "none".to_string() } else { p["step"].to_string() },
                n,
                if n == 1 { "" } else { "s" },
                one_line(&what, 600)
            );
            let eid = self.new_escalation(&ctx.pid, Some(&run_id), &ctx.parent, "plan-change", &text, "vabrik", true, "tool", Some(&disp), step);
            return match self.wait_answer(&ctx.pid, &eid, &disp) {
                Ok(a) => {
                    let n2 = self.disp_run(&ctx.pid, &disp).map(|r| steps_of(&r)).unwrap_or(n);
                    err(format!("Vabrik did not run this call: it is not a step of the architect's plan, so it went to the architect as a plan change ({}). The architect answers:\n{}\n(The plan now has {} step{}.)", eid, a, n2, if n2 == 1 { "" } else { "s" }))
                }
                Err(e) => json!({"text": format!("Vabrik did not run this call (not a step of the plan); no answer from the architect: {}", e), "isError": true, "stop": true, "taskIds": []}),
            };
        }
        let step = step.unwrap();
        let mut p2 = p.clone();
        p2["step"] = json!(step);
        // a call for a plan step works on that step's board task unless it names another
        if p2["board_id"].as_str().map(|s| s.trim().is_empty()).unwrap_or(true) {
            let tid = self.lock().projects.recs.get(&ctx.pid).and_then(|r| {
                r["board"].as_array().and_then(|a| a.iter().rev().find(|t| t["run"] == json!(run_id) && t["step"] == json!(step) && t["status"] != json!("done")).map(|t| str_of(t, "id").to_string()))
            });
            if let Some(t) = tid {
                p2["board_id"] = json!(t);
            }
        }
        let mut res = self.run_work(ctx, &p2);
        let subs = res["subs"].as_array().cloned().unwrap_or_default();
        let failed = subs.iter().filter(|s| matches!(str_of(s, "status"), "failed" | "stopped" | "interrupted")).count() as u64;
        let refused: Vec<&Value> = subs.iter().filter(|s| s["status"] == json!("refused")).collect();
        let rejects: Vec<String> = res["rejects"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
        let add = failed + if rejects.is_empty() { 0 } else { 1 };
        let mut tries = 0;
        let _ = self.with_proj(&ctx.pid, |r| {
            if let Some(d) = run_mut(r, &run_id) {
                if !d["tries"].is_object() {
                    d["tries"] = json!({});
                }
                let k = step.to_string();
                tries = d["tries"][&k].as_u64().unwrap_or(0) + add;
                d["tries"][&k] = json!(tries);
            }
            Ok(())
        });
        // stopped by the owner: no escalation, the run is being stopped
        if self.lock().projects.cancel.contains(&disp) {
            return res;
        }
        let mut reasons: Vec<(&str, String)> = vec![];
        if !refused.is_empty() {
            reasons.push(("refusal", format!("{} declined step {}: {}", refused.iter().map(|s| format!("{} ({}, {})", str_of(s, "role"), str_of(s, "modelLabel"), str_of(s, "id"))).collect::<Vec<_>>().join(", "), step, one_line(str_of(refused[0], "report"), 400))));
        }
        if add > 0 && tries >= MAX_TRIES {
            reasons.push(("third-failure", format!("Step {} has now failed {} times (Vabrik escalates at the third failed try).", step, tries)));
        }
        if !rejects.is_empty() {
            reasons.push(("disagreement", format!("A review ended with VERDICT: REJECT on {} (step {}): the work stays locked.", rejects.join(", "), step)));
        }
        let incomplete: Vec<String> = res["incomplete"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
        if !incomplete.is_empty() {
            reasons.push(("incomplete-report", format!("The report of {} (step {}) is incomplete after one reminder: its contract's required parts are missing. It is stored as incomplete on the board.", incomplete.join(", "), step)));
        }
        if reasons.is_empty() {
            return res;
        }
        let kind = reasons[0].0;
        let mut text = reasons.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join("\n");
        text.push_str(&format!("\n\nThe dispatcher's call ({} to \"{}\"): {}", str_of(p, "tool"), str_of(p, "role"), one_line(&what, 400)));
        let eid = self.new_escalation(&ctx.pid, Some(&run_id), &ctx.parent, kind, &text, "vabrik", true, "tool", Some(&disp), Some(step));
        let mut involved: Vec<String> = subs.iter().map(|s| str_of(s, "id").to_string()).collect();
        involved.extend(rejects.iter().cloned());
        self.board_escalation(&ctx.pid, &self.board_tids_for_subs(&ctx.pid, &involved), &eid, kind);
        let add_text = match self.wait_answer(&ctx.pid, &eid, &disp) {
            Ok(a) => format!("\n\nVabrik escalated this to the architect ({}, {}). The architect answers:\n{}", eid, kind, a),
            Err(e) => {
                res["stop"] = json!(true);
                format!("\n\nVabrik escalated this to the architect ({}, {}); no answer: {}", eid, kind, e)
            }
        };
        res["text"] = json!(format!("{}{}", str_of(&res, "text"), add_text));
        res
    }

    /// the dispatcher's turn ended: Vabrik escalates "done" (or the refusal / failure) to the architect
    pub fn disp_turn_end(self: &Arc<Self>, lid: u64, aborted: bool) {
        let info = {
            let c = self.lock();
            c.lives.get(&lid).and_then(|l| match &l.kind {
                LiveKind::Disp { pid, parent, sub } => Some((pid.clone(), parent.clone(), sub.clone())),
                _ => None,
            })
        };
        let Some((pid, parent, disp)) = info else { return };
        let Some(run) = self.disp_run(&pid, &disp) else { return };
        let run_id = str_of(&run, "id").to_string();
        let stopping = self.lock().projects.cancel.contains(&disp) || self.quitting.load(std::sync::atomic::Ordering::SeqCst);
        if stopping {
            self.stop_run(&pid, &run_id, "Stopped by the owner.");
            return;
        }
        if !matches!(str_of(&run, "status"), "running" | "escalated") {
            return;
        }
        // (its plan is used up and another account goes on in the same conversation: this comes again when that is done)
        if self.account_worker(lid, None, &|| false).is_some() {
            return;
        }
        let msgs = self.request(lid, "get_messages", json!({}), 15000).ok();
        let list = msgs.as_ref().and_then(|m| m["data"]["messages"].as_array().cloned()).unwrap_or_default();
        let last = list.iter().rev().find(|m| m["role"] == json!("assistant")).cloned().unwrap_or(json!({}));
        let text: String = last["content"].as_array().map(|a| a.iter().filter(|b| b["type"] == json!("text")).map(|b| str_of(b, "text").to_string()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
        let sr = str_of(&last, "stopReason").to_string();
        let (kind, body) = if refusal_reason(&text, &sr).is_some() {
            ("refusal", format!("The dispatcher declined the plan: {}", text.trim()))
        } else if sr == "error" && text.trim().is_empty() {
            ("other", format!("The dispatcher's model failed: {}", str_of(&last, "errorMessage")))
        } else if aborted && text.trim().is_empty() {
            ("other", "The dispatcher's turn was cut short without a summary.".to_string())
        } else {
            ("done", if text.trim().is_empty() { "(no summary)".to_string() } else { text.trim().to_string() })
        };
        let rep: String = text.chars().take(20000).collect();
        self.sub_update(&pid, &disp, |s| s["report"] = json!(rep));
        self.new_escalation(&pid, Some(&run_id), &parent, kind, &body, "vabrik", true, "turn-end", Some(&disp), None);
    }
}

impl Shared {
    /// the owner answers an open escalation from the phone: the same effect as the architect's answer() (the dispatcher's
    /// wait ends; a turn-end escalation becomes its next prompt), recorded with who answered. "done" is signed off by the
    /// architect only, so it is not answered here.
    pub(crate) fn esc_answer_by_owner(self: &Arc<Self>, pid: &str, eid: &str, text: &str, by: &str) -> Result<Value, String> {
        self.esc_answer(pid, eid, None, text, by)
    }
    /// `rev`: which words of a step that can be tried it is about (checkin.rs)
    pub(crate) fn esc_answer(self: &Arc<Self>, pid: &str, eid: &str, rev: Option<u64>, text: &str, by: &str) -> Result<Value, String> {
        let ans = text.trim().to_string();
        if ans.is_empty() {
            return Err("Write an answer first.".into());
        }
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let e = rec["escalations"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(eid))).cloned().ok_or_else(|| format!("There is no escalation \"{}\".", eid))?;
        if e["answer"].is_object() {
            return Err(format!("Escalation {} is already answered.", eid));
        }
        if crate::checkin::is(&e) {
            return self.checkin_answer(pid, eid, rev, &ans, by);
        }
        if e["kind"] == json!("done") {
            return Err("Only the architect signs work off as done: answer it in the architect's chat instead.".into());
        }
        // (no dispatcher waits for it: the architect gets it as the owner's message)
        let Some(run_id) = e["run"].as_str().map(String::from) else { return self.halt_answer(pid, &e, &ans, by) };
        let run = rec["dispatches"].as_array().and_then(|a| a.iter().find(|d| d["id"] == json!(run_id))).cloned().ok_or("The dispatcher run is gone.")?;
        if !matches!(str_of(&run, "status"), "running" | "escalated" | "reported") {
            return Err(format!("The dispatcher run {} has ended ({}).", run_id, str_of(&run, "status")));
        }
        let disp = str_of(&run, "sub").to_string();
        let turn_end = e["blocking"] == json!("turn-end");
        self.with_proj(pid, |r| {
            esc_claim(r, eid, json!({"text": ans, "at": now_ms(), "by": by}))?;
            if let Some(d) = run_mut(r, &run_id) {
                d["status"] = json!("running");
            }
            Ok(())
        })?;
        self.write_board_digest(pid, None);
        self.push_sessions();
        if turn_end {
            let lid = self.lock().projects.sub_lids.get(&disp).copied().ok_or("The dispatcher's child is gone; dispatch the plan again.")?;
            self.request(lid, "prompt", json!({"message": format!("The owner answers ({}):\n{}\n", eid, ans)}), 15000).map_err(|x| format!("The dispatcher did not take the answer: {}", x))?;
        }
        self.emit(json!({"t": "notice", "sid": run["sid"], "level": "info", "text": format!("Escalation {} answered by the {}: {}", eid, by, one_line(&ans, 300))}));
        Ok(json!({"ok": true, "escalation": eid}))
    }
}

fn rows<'a>(r: &'a Value, of: &str) -> impl Iterator<Item = &'a Value> {
    r[of].as_array().into_iter().flatten()
}
/// is somebody left who would hear an answer?
fn run_open(d: &Value) -> bool {
    matches!(str_of(d, "status"), "running" | "escalated" | "reported")
}
/// a question of a dispatcher whose run is over: nobody would hear the answer
pub(crate) fn esc_dead(r: &Value, e: &Value) -> bool {
    e["run"].as_str().is_some_and(|id| !rows(r, "dispatches").any(|d| d["id"] == json!(id) && run_open(d)))
}
/// what the dispatchers of runs that are over still asked waits for nobody any more. True when there was something
pub(crate) fn esc_over(r: &mut Value) -> bool {
    let dead: Vec<Value> = rows(r, "escalations").filter(|e| e["answer"].is_null() && esc_dead(r, e)).map(|e| e["id"].clone()).collect();
    for e in r["escalations"].as_array_mut().into_iter().flatten().filter(|e| e["answer"].is_null() && dead.contains(&e["id"])) {
        (e["answer"], e["delivered"]) = (json!({"text": "The work it was about is over.", "at": now_ms(), "by": "vabrik", "over": true}), json!(true));
    }
    !dead.is_empty()
}
fn run_mut<'a>(r: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    r["dispatches"].as_array_mut().and_then(|a| a.iter_mut().find(|d| d["id"] == json!(id)))
}
fn esc_mut<'a>(r: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    r["escalations"].as_array_mut().and_then(|a| a.iter_mut().find(|e| e["id"] == json!(id)))
}
/// an answer, or none again when it could not be handed on
pub(crate) fn esc_put(r: &mut Value, id: &str, answer: Value) -> Result<(), String> {
    if answer.is_null() {
        let e = esc_mut(r, id).ok_or("It is gone.")?;
        (e["answer"], e["delivered"]) = (Value::Null, json!(false));
        return Ok(());
    }
    esc_claim(r, id, answer)
}
/// write an escalation's answer if it has none yet; called with the project held, so of two answers one is refused
fn esc_claim(r: &mut Value, id: &str, answer: Value) -> Result<(), String> {
    let e = esc_mut(r, id).ok_or_else(|| format!("There is no escalation \"{}\".", id))?;
    if e["answer"].is_object() {
        return Err(format!("Escalation {} is already answered.", id));
    }
    e["answer"] = answer;
    e["delivered"] = json!(true);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_and_kinds() {
        assert!(!role_tools("dispatcher").contains(&"sign_off") && role_tools("architect").contains(&"sign_off") && role_tools("orchestrator").contains(&"sign_off"));
        assert!(!role_tools("architect").contains(&"delegate") && role_tools("dispatcher").contains(&"escalate"));
        assert_eq!(norm_kind("Third failure"), "third-failure");
        assert_eq!(norm_kind("plan_change"), "plan-change");
        assert_eq!(norm_kind("whatever"), "other");
        assert_eq!(steps_of(&json!({"tasks": []})), 1);
        assert_eq!(steps_of(&json!({"tasks": ["a", "b"]})), 2);
    }

    /// a question whose run is over has nobody who would hear the answer; one of a run that goes on, and one without a run, wait
    #[test]
    fn what_a_run_asked_ends_with_it() {
        let e = |id: &str, run: Value| json!({"id": id, "run": run, "answer": null});
        let mut r = json!({"dispatches": [{"id": "run-1", "status": "interrupted"}, {"id": "run-2", "status": "escalated"}],
            "escalations": [e("e-1", json!("run-1")), e("e-2", json!("run-2")), e("e-3", Value::Null), e("e-4", json!("run-gone"))]});
        assert!(esc_over(&mut r));
        let open: Vec<&str> = rows(&r, "escalations").filter(|e| e["answer"].is_null()).map(|e| str_of(e, "id")).collect();
        assert_eq!(open, ["e-2", "e-3"]);
        assert!(!esc_over(&mut r));
    }
    #[test]
    fn an_escalation_is_answered_once() {
        let mut r = json!({"escalations": [{"id": "e-1", "answer": null, "delivered": false}]});
        assert!(esc_claim(&mut r, "e-2", json!({"text": "x"})).is_err());
        assert!(esc_claim(&mut r, "e-1", json!({"text": "first", "by": "owner"})).is_ok());
        assert!(esc_claim(&mut r, "e-1", json!({"text": "second"})).unwrap_err().contains("already answered"));
        assert_eq!(r["escalations"][0]["answer"]["text"], json!("first"));
        assert_eq!(r["escalations"][0]["delivered"], json!(true));
    }
    /// its program ended in the middle: the architect who waits for it hears that, and why
    #[test]
    fn a_dispatcher_that_died_keeps_nobody_waiting() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("died");
        let be = team(cfg, &repo);
        be.with_proj(pid(), |r| {
            r["subs"] = json!([{"id": "sub-1", "status": "working", "kind": "dispatch", "parent": "chat-1"}]);
            r["dispatches"] = json!([{"id": "run-1", "sub": "sub-1", "status": "running", "tasks": ["a"], "tries": {}}]);
            Ok(())
        }).unwrap();
        let (me, p, waits) = (be.clone(), pid(), std::time::Instant::now());
        let h = std::thread::spawn(move || me.arch_wait(p, "run-1"));
        be.disp_died(pid(), "sub-1");
        assert!(until(|| h.is_finished()), "nobody told it");
        let v = h.join().unwrap();
        assert!(v["isError"] == json!(true) && v.to_string().contains("program ended") && waits.elapsed().as_secs() < 20, "{}", v);
        assert_eq!(rec(&be)["dispatches"][0]["status"], json!("stopped"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
