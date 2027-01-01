// Task board, role contracts and project memory (decided on 20 Dec:
// "a task board is very needed, especially because some of these models have memory issues").
//
// Board. Each project keeps its tasks in its record (`board`, saved on every change, so it survives restarts, compaction
// and a new model at the helm). Every delegate / fan_out / ask is a task (linked by `board_id`, or made by Vabrik when
// the call names none). A sub-agent's report is stored on its task in full; the caller's tool result carries a summary of
// at most SUMMARY_MAX characters and the task id. "done" exists only through the architect's sign_off (board_update refuses
// it from every role; the dispatcher has no sign_off). On every architect turn Vabrik writes a digest (open tasks,
// blocked items, what changed since that architect's last turn, recent decisions) that orchestrate.ts puts into the
// conversation on every request (and claude-rpc.mjs in front of each prompt), so a model with weak memory reads its state
// from the board.
//
// Contracts. The architect writes each role's contract (definition of done + required report parts) with contract_set;
// the owner can edit it on the Team tab. For delegate / fan_out to a role with a contract, the brief lists the parts and
// Vabrik checks the report: a missing part -> the sub-agent is asked once; still missing -> stored as incomplete, the
// task is blocked and the architect gets an escalation (kind incomplete-report).
//
// Memory. The owner's project brief (goals, conventions, don'ts) goes into every role's standing prompt: the architect's
// and dispatcher's (OD_MEMORY_FILE, re-attached after a compaction like the owner's notes), each sub-agent's system prompt.
// The architect keeps a decisions log (decision_log) and may propose brief changes (propose_brief); only the owner's
// Accept changes the brief.
use crate::arch::ToolCtx;
use crate::core::Shared;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

pub const STATUSES: [&str; 9] = ["planned", "queued", "running", "blocked", "review", "done", "failed", "refused", "stopped"];
pub const TASK_KINDS: [&str; 6] = ["code", "review", "reading", "design", "writing", "other"];
/// statuses a model may set with board_update ("done" is the architect's sign_off; "refused" is Vabrik's)
pub const MODEL_STATUSES: [&str; 7] = ["planned", "queued", "running", "blocked", "review", "failed", "stopped"];
pub const DEFAULT_PARTS: [&str; 4] = ["Files changed", "Tests run", "What I did NOT do", "Open questions"];
/// the owner's code trial (20 Dec): what "done" means for every code role unless its contract says more
pub const CODE_DONE: [&str; 4] = [
    "It builds in the real build (the project's own build command, not a stand-alone compile of one file).",
    "Every new file is listed in the build.",
    "No code is commented out (and no test disabled) to make tests pass.",
    "Every place the task names is wired in, not only shown.",
];
pub const OTHER_DONE: &str = "The brief's question is answered with evidence (paths, lines, commands and what they printed), and nothing outside the brief was changed.";
pub const SUMMARY_MAX: usize = 600;
pub const DIGEST_HEAD: &str = "## Task board (Vabrik keeps it: read your state here, not from memory)";
pub const MEMORY_HEAD: &str = "## Project brief (written by the owner; only the owner changes it)";
pub const PARTS_TAG: &str = "REQUIRED REPORT PARTS:";
pub const REASK: &str = "is missing these required parts";
const MAX_TASKS: usize = 1000;
const MAX_DECISIONS: usize = 500;
const MAX_HISTORY: usize = 80;
pub(crate) const MAX_BRIEF: usize = 8000;
const MAX_REPORT: usize = 20000;
const MAX_PROPOSALS: usize = 100;

pub fn memory_file(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.memory.md", pid))
}
pub fn board_file(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.board.md", pid))
}
pub fn disp_board_file(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.disp-board.md", pid))
}

// ---------------------------------------------------------------- pure helpers
fn norm(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// required parts a report lacks: a part is present when a line starts with its name (case, markdown marks and list
/// numbers ignored), followed by a colon or the end of the line
pub fn missing_parts(report: &str, parts: &[String]) -> Vec<String> {
    let heads: Vec<String> = report
        .lines()
        .map(|l| {
            let t = l.trim().trim_start_matches(|c: char| matches!(c, '#' | '*' | '-' | '_' | '>' | '`' | '.' | ')') || c.is_whitespace() || c.is_ascii_digit());
            norm(t.split(':').next().unwrap_or(""))
        })
        .collect();
    parts.iter().filter(|p| !norm(p).is_empty() && !heads.iter().any(|h| *h == norm(p))).cloned().collect()
}

/// what goes back into the caller's context for one report
pub fn summary_of(report: &str) -> String {
    let t = report.trim();
    if t.chars().count() <= SUMMARY_MAX {
        return t.to_string();
    }
    let s: String = t.chars().take(SUMMARY_MAX - 1).collect();
    format!("{}…", s.trim_end())
}

pub fn is_code_role(role: &Value) -> bool {
    if matches!(str_of(role, "permission"), "write" | "run") {
        return true;
    }
    let t = format!("{} {}", str_of(role, "name"), str_of(role, "job")).to_lowercase();
    ["code", "coder", "develop", "implement", "programm", "engineer", "fix bug"].iter().any(|k| t.contains(k))
}

pub fn default_contract(role: &Value) -> Value {
    let done = if is_code_role(role) { CODE_DONE.join("\n") } else { OTHER_DONE.to_string() };
    json!({"done": done, "parts": DEFAULT_PARTS, "by": "default", "updated": now_ms()})
}

/// a task's kind from the call and the role (the architect can change it with board_update)
pub fn kind_guess(text: &str, role: &Value, tool: &str) -> &'static str {
    let t = text.to_lowercase();
    let rn = format!("{} {}", str_of(role, "name"), str_of(role, "job")).to_lowercase();
    if !crate::notes::sub_ids_in(text).is_empty() || t.contains("review") || t.contains("verdict") || rn.contains("judge") || rn.contains("review") {
        return "review";
    }
    if tool != "ask" && is_code_role(role) {
        return "code";
    }
    if t.contains("design") || t.contains("architecture") || rn.contains("design") {
        return "design";
    }
    if t.contains("write up") || t.contains("document") || t.contains("readme") || rn.contains("writer") {
        return "writing";
    }
    if t.contains("read") || t.contains("summar") || t.contains("survey") || t.contains("find") || rn.contains("read") {
        return "reading";
    }
    "other"
}

pub fn contract_for<'a>(rec: &'a Value, role: &str) -> Option<&'a Value> {
    rec["contracts"].get(role.to_lowercase()).filter(|c| c.is_object())
}

fn parts_of(c: &Value) -> Vec<String> {
    c["parts"].as_array().map(|a| a.iter().map(js_string).map(|s| one_line(&s, 60)).filter(|s| !s.is_empty()).collect()).unwrap_or_default()
}

/// the definition-of-done and report-parts block of a brief
pub fn contract_block(done: &str, contract: Option<&Value>) -> String {
    let mut b = String::new();
    if !done.trim().is_empty() {
        b.push_str(&format!("\nDefinition of done for this task (from the architect):\n{}\n", done.trim()));
    }
    if let Some(c) = contract {
        let cd = str_of(c, "done").trim();
        if !cd.is_empty() {
            b.push_str(&format!("\nYour role's contract, what done always means for you:\n{}\n", cd));
        }
        let parts = parts_of(c);
        if !parts.is_empty() {
            b.push_str(&format!(
                "\n{} {}\nYour report must contain each of these parts as a line that starts with the part's name and a colon (write \"none\" after the colon if a part does not apply). Vabrik checks this.\n",
                PARTS_TAG,
                parts.join(" | ")
            ));
        }
    }
    b
}

pub fn reask_text(missing: &[String], parts: &[String]) -> String {
    format!(
        "Vabrik: your report {}: {}. Reply again with your complete report, every required part on a line that starts with its name and a colon (write \"none\" after the colon if a part does not apply). This is the only reminder.\n{} {}",
        REASK,
        missing.join(", "),
        PARTS_TAG,
        parts.join(" | ")
    )
}

/// the owner's brief for a standing prompt (empty when there is none)
pub fn memory_text(rec: &Value) -> String {
    let b = str_of(rec, "brief").trim();
    let mut s = if b.is_empty() { String::new() } else { format!("{}\nFollow it in every plan, brief and decision.{}\n{}\n", MEMORY_HEAD, if crate::fillin::its_own(rec) { "" } else { " Propose changes with propose_brief; the owner decides." }, b) };
    // the flow of the playbook this project was set up from (playbooks.rs): followed by default, deviations logged
    let flow: Vec<String> = rec["playbook"]["flow"].as_array().map(|a| a.iter().map(js_string).filter(|x| !x.trim().is_empty()).collect()).unwrap_or_default();
    if !flow.is_empty() {
        s.push_str(&format!("{} \"{}\"; the owner chose it)\nFollow these steps by default. When you deviate, log it with decision_log and the reason first.\n", FLOW_HEAD, one_line(str_of(&rec["playbook"], "name"), 80)));
        for (i, f) in flow.iter().enumerate() {
            s.push_str(&format!("{}. {}\n", i + 1, one_line(f, 300)));
        }
    }
    s
}
pub const FLOW_HEAD: &str = "## Playbook flow (from the playbook";

/// a sub-agent's share of the project memory: the brief and the latest decisions
pub fn sub_memory(rec: &Value) -> String {
    let mut s = String::new();
    let b = str_of(rec, "brief").trim();
    if !b.is_empty() {
        s.push_str(&format!("\n\n{}\n{}\n", MEMORY_HEAD, b));
    }
    let ds = rec["decisions"].as_array().cloned().unwrap_or_default();
    if !ds.is_empty() {
        s.push_str("\nDecisions the architect has made on this project (latest last):\n");
        for d in ds.iter().rev().take(8).collect::<Vec<_>>().into_iter().rev() {
            s.push_str(&format!("- {} (because {})\n", one_line(str_of(d, "decision"), 200), one_line(str_of(d, "reason"), 160)));
        }
    }
    s
}

fn task_line(t: &Value) -> String {
    let owner = if t["owner"].is_object() { format!(", {} on {}", str_of(&t["owner"], "role"), str_of(&t["owner"], "modelLabel")) } else { String::new() };
    format!("- {} [{}] {}{}: {}{}", str_of(t, "id"), str_of(t, "status"), str_of(t, "kind"), owner, one_line(str_of(t, "title"), 90), if str_of(t, "done").trim().is_empty() { " (no definition of done)" } else { "" })
}

/// the compact board digest a model reads each turn; `since` = the reader's last turn (0: no "changed" section)
pub fn digest(rec: &Value, since: u64, for_disp: bool) -> String {
    let tasks = rec["board"].as_array().cloned().unwrap_or_default();
    let count = |s: &str| tasks.iter().filter(|t| t["status"] == json!(s)).count();
    let open: Vec<&Value> = tasks.iter().filter(|t| !matches!(str_of(t, "status"), "done" | "failed" | "refused" | "stopped")).collect();
    let mut s = format!("{}\n", DIGEST_HEAD);
    if tasks.is_empty() {
        s.push_str("The board is empty. Put each piece of work on it (board_add, or any delegate / fan_out / ask: Vabrik adds the task and links the report).\n");
    } else {
        s.push_str(&format!(
            "Open {} (planned {}, queued {}, running {}, blocked {}, review {}); done {}, failed {}, refused {}.\n",
            open.len(),
            count("planned"),
            count("queued"),
            count("running"),
            count("blocked"),
            count("review"),
            count("done"),
            count("failed"),
            count("refused")
        ));
        if count("stopped") > 0 {
            s.push_str(&format!("Stopped on purpose: {}.\n", count("stopped")));
        }
    }
    if since > 0 {
        let mut ch: Vec<(u64, String)> = vec![];
        for t in &tasks {
            for h in t["history"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                let at = h["at"].as_u64().unwrap_or(0);
                if at > since {
                    ch.push((at, format!("- {}: {}{}", str_of(t, "id"), if h["by"] == json!("owner") { "OWNER: " } else { "" }, one_line(str_of(h, "what"), 220))));
                }
            }
        }
        ch.sort_by_key(|x| x.0);
        if ch.is_empty() {
            s.push_str("Changed since your last turn: nothing.\n");
        } else {
            s.push_str("Changed since your last turn:\n");
            let n = ch.len();
            for (_, l) in ch.into_iter().skip(n.saturating_sub(15)) {
                s.push_str(&l);
                s.push('\n');
            }
        }
    }
    let needs: Vec<String> = tasks
        .iter()
        .filter_map(|t| match str_of(t, "status") {
            "blocked" => Some(format!(
                "- {} blocked{}{}",
                str_of(t, "id"),
                if t["reportStatus"] == json!("incomplete") { format!(": report incomplete (missing {})", t["missing"].as_array().map(|a| a.iter().map(js_string).collect::<Vec<_>>().join(", ")).unwrap_or_default()) } else { String::new() },
                t["escalations"].as_array().filter(|a| !a.is_empty()).map(|a| format!("; escalation {}", js_string(a.last().unwrap()))).unwrap_or_default()
            )),
            "review" if !for_disp => Some(format!("- {} in review: check it, then sign_off(summary, tasks) or send it back", str_of(t, "id"))),
            _ => None,
        })
        .collect();
    if !needs.is_empty() {
        s.push_str(if for_disp { "Blocked:\n" } else { "Needs you:\n" });
        for l in needs.iter().take(15) {
            s.push_str(l);
            s.push('\n');
        }
    }
    let notes: Vec<String> = open.iter().filter_map(|t| t["notes"].as_array().and_then(|a| a.last()).map(|n| format!("- {}: {}", str_of(t, "id"), one_line(str_of(n, "text"), 240)))).collect();
    if !notes.is_empty() {
        s.push_str("Owner's notes on open tasks (latest each):\n");
        for l in notes.iter().take(10) {
            s.push_str(l);
            s.push('\n');
        }
    }
    if !open.is_empty() {
        s.push_str("Open tasks:\n");
        let n = open.len();
        for t in open.iter().skip(n.saturating_sub(25)) {
            s.push_str(&task_line(t));
            s.push('\n');
        }
    }
    let ds = rec["decisions"].as_array().cloned().unwrap_or_default();
    if !ds.is_empty() {
        s.push_str("Recent decisions (decision log):\n");
        for d in ds.iter().rev().take(6).collect::<Vec<_>>().into_iter().rev() {
            s.push_str(&format!("- {}: {} (because {}){}\n", str_of(d, "id"), one_line(str_of(d, "decision"), 160), one_line(str_of(d, "reason"), 120), d["task"].as_str().map(|t| format!(" [{}]", t)).unwrap_or_default()));
        }
    }
    if !for_disp {
        let props: Vec<&Value> = rec["briefProposals"].as_array().map(|a| a.iter().filter(|p| p["status"] == json!("open")).collect()).unwrap_or_default();
        if !props.is_empty() {
            s.push_str(&format!("Brief changes you proposed, waiting for the owner: {}.\n", props.iter().map(|p| str_of(p, "id")).collect::<Vec<_>>().join(", ")));
        }
        let missing: Vec<String> = rec["roster"].as_array().map(|a| a.iter().map(|r| str_of(r, "name").to_string()).filter(|n| contract_for(rec, n).is_none()).collect()).unwrap_or_default();
        if !missing.is_empty() {
            s.push_str(&format!("Roles without a contract (write one with contract_set before giving them work): {}.\n", missing.join(", ")));
        }
        s.push_str("board_get(id) shows a task with its full report; board_add / board_update keep the board current; give delegate / fan_out / ask a board_id and a done line. Only sign_off(summary, tasks) makes a task done.\n");
    } else {
        s.push_str("board_get(id) shows a task with its full report; pass board_id on delegate / fan_out / ask. You cannot mark a task done: the architect signs off.\n");
    }
    let s: String = s.chars().take(6000).collect();
    s
}

pub(crate) fn push_hist(t: &mut Value, by: &str, what: &str) {
    if !t["history"].is_array() {
        t["history"] = json!([]);
    }
    let a = t["history"].as_array_mut().unwrap();
    a.push(json!({"at": now_ms(), "by": by, "what": what}));
    let n = a.len();
    if n > MAX_HISTORY {
        a.drain(..n - MAX_HISTORY);
    }
    t["updated"] = json!(now_ms());
}
pub(crate) fn set_status(t: &mut Value, st: &str, by: &str, why: &str) {
    let old = str_of(t, "status").to_string();
    if old == st {
        if !why.is_empty() {
            push_hist(t, by, why);
        }
        return;
    }
    t["status"] = json!(st);
    if st == "running" && t["started"].is_null() {
        t["started"] = json!(now_ms());
    }
    if matches!(st, "done" | "failed" | "refused" | "stopped") {
        t["ended"] = json!(now_ms());
    }
    push_hist(t, by, &format!("{} -> {}{}", old, st, if why.is_empty() { String::new() } else { format!(": {}", why) }));
}
pub(crate) fn task_mut<'a>(r: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    r["board"].as_array_mut().and_then(|a| a.iter_mut().find(|t| t["id"] == json!(id)))
}
/// a task for a role that names one of the board: with what stands there about it, always whole. What a role is told of its earlier tasks
/// is shortened (keeps.rs), or not told at all, so nothing is left out because it "had it before"
pub(crate) fn with_brief(rec: &Value, id: &str, role: &str, task: String) -> String {
    let Some(t) = rec["board"].as_array().into_iter().flatten().find(|t| !id.is_empty() && t["id"] == json!(id)) else { return task };
    let b = str_of(t, "brief").trim();
    let words = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let (have, said) = (words(&task), words(b));
    if said.is_empty() || have.contains(&said) || said.contains(&have) && said.len() < have.len() + 40 {
        return task;
    }
    let again = rec["subs"].as_array().into_iter().flatten().any(|s| s["board"] == json!(id) && s["role"] == json!(role) && s["status"] == json!("done"));
    // (a mark in front of each line keeps what is only for looking things up apart from what is to be done now)
    let (how, b) = if again {
        ("You worked on it before: do only what the lines above ask, this is for looking things up", b.lines().map(|l| format!("> {}", l).trim_end().to_string()).collect::<Vec<_>>().join("\n"))
    } else {
        ("Where the lines above say something else, they count", b.to_string())
    };
    format!("{}\n\nWhat stands on the board about {} ({}), word for word. {}:\n{}", task, id, one_line(str_of(t, "title"), 120), how, b)
}
pub(crate) fn new_task(r: &mut Value, title: &str, kind: &str, by: &str, sid: &str) -> String {
    let n = r["boardSeq"].as_u64().unwrap_or(0) + 1;
    r["boardSeq"] = json!(n);
    let id = format!("t-{}", n);
    let t = json!({"id": id, "title": one_line(title, 160), "kind": kind, "owner": null, "status": "planned", "brief": "", "done": "", "report": "", "reports": [],
        "reportStatus": null, "missing": [], "summary": "", "subs": [], "diff": null, "checks": [], "verdicts": [], "escalations": [], "cost": {"ms": 0, "tokens": 0},
        "created": now_ms(), "updated": now_ms(), "started": null, "ended": null, "by": by, "sid": sid, "history": [{"at": now_ms(), "by": by, "what": "added"}], "notes": []});
    if !r["board"].is_array() {
        r["board"] = json!([]);
    }
    let a = r["board"].as_array_mut().unwrap();
    a.push(t);
    let k = a.len();
    if k > MAX_TASKS {
        a.drain(..k - MAX_TASKS);
    }
    id
}
fn first_line(t: &str) -> String {
    let l = t.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    one_line(l, 100)
}
fn err(text: impl Into<String>) -> Value {
    json!({"text": text.into(), "isError": true, "taskIds": []})
}
fn ok(text: impl Into<String>) -> Value {
    json!({"text": text.into(), "isError": false, "taskIds": []})
}

impl Shared {
    // ---------------------------------------------------------------- standing files
    /// the owner's brief for the architect and the dispatcher (OD_MEMORY_FILE)
    pub(crate) fn write_memory_file(&self, pid: &str) {
        let rec = self.lock().projects.recs.get(pid).cloned();
        if let Some(r) = rec {
            // (one file for the architect and the dispatcher: if either is a company's, it holds what may go to one)
            let of = |k: &str| crate::projects::is_cloud_provider(str_of(&r[k], "provider"));
            let ruled = crate::toolbox::ruled::told(&self.cfg, pid, of("architect") || of("orchestrator") || of("dispatcher"));
            let _ = std::fs::write(memory_file(&self.cfg, pid), format!("{}{}", memory_text(&r), ruled));
        }
    }

    /// the board digest for an architect turn (what changed since this session's last turn) and for the dispatcher
    pub(crate) fn write_board_digest(&self, pid: &str, sid: Option<&str>) {
        let (rec, since) = {
            let mut c = self.lock();
            let Some(r) = c.projects.recs.get_mut(pid) else { return };
            let since = sid.and_then(|s| r["boardSeen"][s].as_u64()).unwrap_or(0);
            if let Some(s) = sid {
                if !r["boardSeen"].is_object() {
                    r["boardSeen"] = json!({});
                }
                r["boardSeen"][s] = json!(now_ms());
            }
            (r.clone(), since)
        };
        if sid.is_some() {
            // (the "seen" mark is saved with the record's next change)
            let team = sid.map(|s| self.team_line(pid, s)).unwrap_or_default();
            let _ = std::fs::write(board_file(&self.cfg, pid), digest(&rec, since.max(1), false) + &team + &crate::track::told(&self.score_records(), &rec));
        }
        let _ = std::fs::write(disp_board_file(&self.cfg, pid), digest(&rec, 0, true));
    }

    // ---------------------------------------------------------------- tools
    pub(crate) fn board_tool(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Value {
        let tool = str_of(p, "tool");
        let r = match tool {
            "board_list" => self.board_list(ctx, p),
            "board_get" => self.board_get(ctx, p),
            "board_add" => self.board_add(ctx, p),
            "board_update" => self.board_update(ctx, p),
            "decision_log" => self.decision_log(ctx, p),
            "propose_brief" => self.propose_brief(ctx, p),
            "contract_set" => self.contract_set_tool(ctx, p),
            _ => Err(format!("Unknown board tool \"{}\".", tool)),
        };
        match r {
            Ok(t) => ok(t),
            Err(e) => err(e),
        }
    }

    fn rec_of(&self, pid: &str) -> Result<Value, String> {
        self.lock().projects.recs.get(pid).cloned().ok_or_else(|| "The project is gone.".to_string())
    }

    fn board_list(&self, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let rec = self.rec_of(&ctx.pid)?;
        let want = str_of(p, "status").trim().to_lowercase();
        if !want.is_empty() && want != "all" && want != "open" && !STATUSES.contains(&want.as_str()) {
            return Err(format!("Status must be open, all, or one of {}.", STATUSES.join(", ")));
        }
        let tasks = rec["board"].as_array().cloned().unwrap_or_default();
        let list: Vec<String> = tasks.iter().filter(|t| want.is_empty() || want == "all" || str_of(t, "status") == want || (want == "open" && !matches!(str_of(t, "status"), "done" | "failed" | "refused" | "stopped"))).map(task_line).collect();
        if list.is_empty() {
            return Ok(format!("No tasks{}.", if want.is_empty() { String::new() } else { format!(" with status {}", want) }));
        }
        let n = list.len();
        Ok(format!("{} task{}{}:\n{}", n, if n == 1 { "" } else { "s" }, if n > 60 { " (last 60 shown)" } else { "" }, list.into_iter().skip(n.saturating_sub(60)).collect::<Vec<_>>().join("\n")))
    }

    fn board_get(&self, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let rec = self.rec_of(&ctx.pid)?;
        let id = str_of(p, "id").trim();
        let t = rec["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(id))).cloned().ok_or_else(|| format!("There is no task \"{}\" on the board.", id))?;
        let mut s = format!("{}\nTitle: {}\nKind: {}\n", task_line(&t), str_of(&t, "title"), str_of(&t, "kind"));
        if !str_of(&t, "brief").is_empty() {
            s.push_str(&format!("Brief:\n{}\n", str_of(&t, "brief").chars().take(4000).collect::<String>()));
        }
        if !str_of(&t, "done").is_empty() {
            s.push_str(&format!("Definition of done:\n{}\n", str_of(&t, "done")));
        }
        if let Some(rs) = t["reportStatus"].as_str() {
            s.push_str(&format!("Report: {}{}\n", rs, t["missing"].as_array().filter(|a| !a.is_empty()).map(|a| format!(" (missing {})", a.iter().map(js_string).collect::<Vec<_>>().join(", "))).unwrap_or_default()));
        }
        // (the newest report whole; of the ones before it what they begin with, and where the rest is)
        let reps = t["reports"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
        if let Some((last, older)) = reps.split_last().filter(|_| !t["reportBy"].is_string()) {
            for r in older {
                let (all, sum) = (str_of(r, "report").trim(), summary_of(str_of(r, "report")));
                s.push_str(&format!("Earlier report of {}{}:\n{}\n", str_of(r, "sub"), if sum.chars().count() < all.chars().count() { format!(" (its beginning; inspect(\"{}\") shows it whole)", str_of(r, "sub")) } else { String::new() }, sum));
            }
            s.push_str(&format!("{}\n{}\n", if older.is_empty() { "Full report:".to_string() } else { format!("Newest report, whole ({}):", str_of(last, "sub")) }, str_of(last, "report")));
        } else if !str_of(&t, "report").is_empty() {
            s.push_str(&format!("Full report:\n{}\n", str_of(&t, "report")));
        }
        if let Some(subs) = t["subs"].as_array().filter(|a| !a.is_empty()) {
            s.push_str(&format!("Sub-agents: {} (inspect(id) shows one with its diff)\n", subs.iter().map(js_string).collect::<Vec<_>>().join(", ")));
        }
        if t["diff"].is_object() {
            s.push_str(&format!("Diff: branch {} ({} files)\n", str_of(&t["diff"], "branch"), t["diff"]["files"].as_array().map(|a| a.len()).unwrap_or(0)));
        }
        for v in t["verdicts"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            s.push_str(&format!("Verdict: {} by {} (inspect(\"{}\") shows why){}\n", str_of(v, "verdict"), str_of(v, "role"), str_of(v, "by"), if v["counts"] == json!(false) { ". It does not count: nothing had changed since a REJECT" } else { "" }));
        }
        for e in t["escalations"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            s.push_str(&format!("Escalation: {}\n", js_string(e)));
        }
        for n in t["notes"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            s.push_str(&format!("Owner's note: {}\n", str_of(n, "text")));
        }
        s.push_str(&format!("Cost: {} s, {} tokens\n", t["cost"]["ms"].as_u64().unwrap_or(0) / 1000, t["cost"]["tokens"].as_u64().unwrap_or(0)));
        Ok(s)
    }

    fn role_owner(&self, rec: &Value, role: &str) -> Result<Value, String> {
        if role.trim().is_empty() {
            return Ok(Value::Null);
        }
        let r = rec["roster"].as_array().and_then(|a| a.iter().find(|r| str_of(r, "name").to_lowercase() == role.trim().to_lowercase())).cloned().ok_or_else(|| format!("There is no role \"{}\".", role))?;
        let key = crate::notes::mkey(&r["model"]);
        let label = self.labels().get(&key).cloned().unwrap_or(key);
        Ok(json!({"role": r["name"], "model": r["model"], "modelLabel": label}))
    }

    fn board_add(&self, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let title = one_line(str_of(p, "title"), 160);
        if title.is_empty() {
            return Err("board_add needs a title.".into());
        }
        let rec = self.rec_of(&ctx.pid)?;
        let owner = self.role_owner(&rec, str_of(p, "role"))?;
        let kind = str_of(p, "kind").trim().to_lowercase();
        let kind = if TASK_KINDS.contains(&kind.as_str()) { kind } else if owner.is_object() { kind_guess(&title, &rec["roster"].as_array().and_then(|a| a.iter().find(|r| r["name"] == owner["role"])).cloned().unwrap_or(json!({})), "delegate").to_string() } else { "other".into() };
        let by = ctx.role.clone();
        let id = self.with_proj(&ctx.pid, |r| {
            let id = new_task(r, &title, &kind, &by, &ctx.parent);
            let t = task_mut(r, &id).unwrap();
            t["owner"] = owner.clone();
            t["brief"] = json!(str_of(p, "brief").chars().take(MAX_BRIEF).collect::<String>());
            t["done"] = json!(str_of(p, "done").chars().take(2000).collect::<String>());
            Ok(id)
        })?;
        Ok(format!("Added {} (planned): {}. Pass board_id=\"{}\" when you hand it out.", id, title, id))
    }

    fn board_update(&self, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let id = str_of(p, "id").trim().to_string();
        let st = match str_of(p, "status").trim().to_lowercase().as_str() {
            "cancelled" | "canceled" | "dropped" | "cancel" | "stop" | "abandoned" | "obsolete" => "stopped".to_string(),
            s => s.to_string(),
        };
        if st == "done" {
            self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "warn", "text": format!("Vabrik refused to mark {} done for the {}: only the architect's sign_off makes a task done.", id, ctx.role)}));
            return Err(if ctx.role == "dispatcher" {
                "Only the architect can mark a task done (with sign_off). Report what was done; the architect checks it and signs off.".into()
            } else {
                format!("A task becomes done only through sign_off(summary, tasks=[\"{}\"]), after you have checked it.", id)
            });
        }
        if !st.is_empty() && !MODEL_STATUSES.contains(&st.as_str()) {
            return Err(format!("Status must be one of {} (\"done\" only through sign_off; \"refused\" is set by Vabrik).", MODEL_STATUSES.join(", ")));
        }
        let rec = self.rec_of(&ctx.pid)?;
        let cur = rec["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(id))).cloned().ok_or_else(|| format!("There is no task \"{}\" on the board.", id))?;
        if matches!(str_of(&cur, "status"), "done") && !st.is_empty() {
            return Err(format!("{} is signed off (done); add a new task for more work.", id));
        }
        if st == "stopped" && rec["subs"].as_array().into_iter().flatten().any(|s| s["board"] == json!(id) && matches!(str_of(s, "status"), "queued" | "working" | "waiting")) {
            return Err(format!("Somebody is at work on {}. {}(\"{}\", why) stops them and sets this, too.", id, crate::stopwork::TOOL, id));
        }
        let disp = ctx.role == "dispatcher";
        let edits = ["title", "kind", "brief", "done", "report"].iter().filter(|k| p[**k].is_string()).copied().collect::<Vec<_>>();
        if disp && !edits.is_empty() {
            return Err(format!("The dispatcher may change a task's status, owner and notes only (not {}); escalate to the architect for the rest.", edits.join(", ")));
        }
        let owner = if p["role"].is_string() { Some(self.role_owner(&rec, str_of(p, "role"))?) } else { None };
        let kind = str_of(p, "kind").trim().to_lowercase();
        if p["kind"].is_string() && !TASK_KINDS.contains(&kind.as_str()) {
            return Err(format!("Kind must be one of {}.", TASK_KINDS.join(", ")));
        }
        let by = ctx.role.clone();
        let mut changed: Vec<String> = vec![];
        self.with_proj(&ctx.pid, |r| {
            let t = task_mut(r, &id).ok_or("gone")?;
            for k in &edits {
                let v: String = str_of(p, k).chars().take(if *k == "report" { MAX_REPORT } else { MAX_BRIEF }).collect();
                t[*k] = json!(if *k == "kind" { kind.clone() } else { v });
                if *k == "report" {
                    t["reportBy"] = json!(by);
                }
                changed.push(k.to_string());
            }
            if let Some(o) = &owner {
                t["owner"] = o.clone();
                changed.push("owner".into());
            }
            if !changed.is_empty() {
                push_hist(t, &by, &format!("{} changed {}", by, changed.join(", ")));
            }
            if !st.is_empty() {
                set_status(t, &st, &by, &one_line(str_of(p, "note"), 200));
                changed.push(format!("status {}", st));
            } else if !str_of(p, "note").trim().is_empty() {
                push_hist(t, &by, &format!("{}: {}", by, one_line(str_of(p, "note"), 300)));
                changed.push("note".into());
            }
            Ok(())
        })?;
        if changed.is_empty() {
            return Err("Nothing to change: give status, role, note (and for the architect: title, kind, brief, done, report).".into());
        }
        Ok(format!("Updated {}: {}.", id, changed.join(", ")))
    }

    fn decision_log(&self, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let d = str_of(p, "decision").trim().to_string();
        let why = str_of(p, "reason").trim().to_string();
        if d.is_empty() || why.is_empty() {
            return Err("decision_log needs the decision and its reason.".into());
        }
        let task = str_of(p, "task").trim().to_string();
        let rec = self.rec_of(&ctx.pid)?;
        if !task.is_empty() && !rec["board"].as_array().map(|a| a.iter().any(|t| t["id"] == json!(task))).unwrap_or(false) {
            return Err(format!("There is no task \"{}\" on the board.", task));
        }
        let head = crate::notes::arch_of(&rec).clone();
        let label = self.labels().get(&crate::notes::mkey(&head)).cloned().unwrap_or_default();
        let role = ctx.role.clone();
        let id = self.with_proj(&ctx.pid, |r| {
            let n = r["decisionSeq"].as_u64().unwrap_or(0) + 1;
            r["decisionSeq"] = json!(n);
            let id = format!("dec-{}", n);
            if !r["decisions"].is_array() {
                r["decisions"] = json!([]);
            }
            let a = r["decisions"].as_array_mut().unwrap();
            a.push(json!({"id": id, "decision": d.chars().take(2000).collect::<String>(), "reason": why.chars().take(2000).collect::<String>(), "task": if task.is_empty() { Value::Null } else { json!(task) },
                "at": now_ms(), "by": role, "model": head, "modelLabel": label, "sid": ctx.parent}));
            let k = a.len();
            if k > MAX_DECISIONS {
                a.drain(..k - MAX_DECISIONS);
            }
            if !task.is_empty() {
                if let Some(t) = task_mut(r, &task) {
                    push_hist(t, &role, &format!("decision {}: {}", id, one_line(&d, 160)));
                }
            }
            Ok(id)
        })?;
        Ok(format!("Logged {}. Every role sees the latest decisions with the project brief.", id))
    }

    fn propose_brief(&self, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let text = str_of(p, "text").trim().to_string();
        if text.is_empty() {
            return Err("propose_brief needs the full proposed brief text.".into());
        }
        // (where the architect set everything up and no person wrote a brief, it is the architect's: fillin.rs)
        let tries = crate::fillin::steps(&p["try"]);
        if let Some(said) = self.brief_taken(ctx, &text, &tries)? {
            return Ok(said);
        }
        let why = str_of(p, "reason").trim().to_string();
        let role = ctx.role.clone();
        let id = self.with_proj(&ctx.pid, |r| {
            let n = r["proposalSeq"].as_u64().unwrap_or(0) + 1;
            r["proposalSeq"] = json!(n);
            let id = format!("bp-{}", n);
            if !r["briefProposals"].is_array() {
                r["briefProposals"] = json!([]);
            }
            let before = r["brief"].clone();
            let a = r["briefProposals"].as_array_mut().unwrap();
            a.push(json!({"id": id, "text": text.chars().take(MAX_BRIEF).collect::<String>(), "reason": why, "try": tries, "before": before, "status": "open", "at": now_ms(), "by": role, "sid": ctx.parent}));
            let k = a.len();
            if k > MAX_PROPOSALS {
                a.drain(..k - MAX_PROPOSALS);
            }
            Ok(id)
        })?;
        self.emit(json!({"t": "notice", "sid": ctx.parent, "level": "info", "text": format!("The {} proposed a change to the project brief ({}). Accept or reject it under \"Brief, rules and memory\", in the project's Settings.", ctx.role, id)}));
        Ok(format!("Proposed as {}. The brief does not change until the owner accepts it on the project page.", id))
    }

    fn contract_set_tool(&self, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let role = str_of(p, "role").trim().to_string();
        let parts: Option<Vec<String>> = p["parts"].as_array().map(|a| a.iter().map(js_string).collect());
        let c = self.contract_set_as(&ctx.pid, &role, p["done"].as_str(), parts, &ctx.role)?;
        Ok(format!(
            "Contract for \"{}\" saved. Done means:\n{}\nRequired report parts: {}. Vabrik checks every delegate / fan_out report of this role against it.",
            role,
            str_of(&c, "done"),
            parts_of(&c).join(" | ")
        ))
    }

    /// a role's contract (from the architect's tool or the owner's editor); missing fields take the defaults
    fn contract_set_as(&self, pid: &str, role: &str, done: Option<&str>, parts: Option<Vec<String>>, by: &str) -> Result<Value, String> {
        let rec = self.rec_of(pid)?;
        let r = rec["roster"].as_array().and_then(|a| a.iter().find(|r| str_of(r, "name").to_lowercase() == role.to_lowercase())).cloned().ok_or_else(|| format!("There is no role \"{}\".", role))?;
        let def = default_contract(&r);
        let done = done.map(|d| d.trim().to_string()).filter(|d| !d.is_empty()).unwrap_or_else(|| str_of(&def, "done").to_string());
        let parts: Vec<String> = match parts {
            Some(v) => v.iter().map(|s| one_line(s, 60)).filter(|s| !s.is_empty()).collect(),
            None => DEFAULT_PARTS.iter().map(|s| s.to_string()).collect(),
        };
        if parts.len() > 12 {
            return Err("At most 12 report parts.".into());
        }
        let c = json!({"done": done.chars().take(3000).collect::<String>(), "parts": parts, "by": by, "updated": now_ms()});
        let key = role.to_lowercase();
        let c2 = c.clone();
        self.with_proj(pid, |r| {
            if !r["contracts"].is_object() {
                r["contracts"] = json!({});
            }
            r["contracts"][&key] = c2;
            Ok(())
        })?;
        self.write_roster_file(pid);
        Ok(c)
    }

    // ---------------------------------------------------------------- the board follows the work
    /// the task a delegate / fan_out / ask copy works on: the one named by board_id, or a new one
    pub(crate) fn board_link_work(&self, ctx: &ToolCtx, tool: &str, role: &Value, task: &str, board_id: Option<&str>, done: &str) -> Result<String, String> {
        let key = crate::notes::mkey(&role["model"]);
        let label = self.labels().get(&key).cloned().unwrap_or(key);
        let owner = json!({"role": role["name"], "model": role["model"], "modelLabel": label});
        let by = ctx.role.clone();
        self.with_proj(&ctx.pid, |r| {
            let id = match board_id {
                Some(b) => {
                    let t = task_mut(r, b).ok_or_else(|| format!("There is no task \"{}\" on the board.", b))?;
                    if matches!(str_of(t, "status"), "done") {
                        return Err(format!("{} is already signed off (done): add a new task for more work.", b));
                    }
                    b.to_string()
                }
                None => new_task(r, &first_line(task), kind_guess(task, role, tool), &by, &ctx.parent),
            };
            let t = task_mut(r, &id).unwrap();
            t["owner"] = owner.clone();
            if str_of(t, "brief").is_empty() || board_id.is_none() {
                t["brief"] = json!(task.chars().take(MAX_BRIEF).collect::<String>());
            }
            if !done.trim().is_empty() {
                t["done"] = json!(done.trim());
            }
            set_status(t, "queued", &by, &format!("{} to {}", tool, str_of(role, "name")));
            Ok(id)
        })
    }

    /// a dispatched plan's steps go on the board as planned tasks (the dispatcher's calls for a step link to it)
    pub(crate) fn board_add_steps(&self, pid: &str, sid: &str, run: &str, steps: &[String], first: usize) -> Vec<String> {
        self.with_proj(pid, |r| {
            let mut ids = vec![];
            for (i, s) in steps.iter().enumerate() {
                let id = new_task(r, &first_line(s), "other", "architect", sid);
                let t = task_mut(r, &id).unwrap();
                t["brief"] = json!(s.chars().take(MAX_BRIEF).collect::<String>());
                t["run"] = json!(run);
                t["step"] = json!(first + i);
                ids.push(id);
            }
            Ok(ids)
        })
        .unwrap_or_default()
    }

    pub(crate) fn board_sub_start(&self, pid: &str, tid: &str, sub: &str) {
        let _ = self.with_proj(pid, |r| {
            if let Some(t) = task_mut(r, tid) {
                if !t["subs"].is_array() {
                    t["subs"] = json!([]);
                }
                t["subs"].as_array_mut().unwrap().push(json!(sub));
                set_status(t, "running", "vabrik", &format!("{} started", sub));
            }
            Ok(())
        });
    }

    /// a sub-agent ended: its full report on the task, the report check, the diff, the cost, the task's status
    pub(crate) fn board_sub_end(&self, pid: &str, tid: &str, fin: &Value) {
        let all_subs: Vec<Value> = self.lock().projects.recs.get(pid).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default();
        let sid = str_of(fin, "id").to_string();
        let _ = self.with_proj(pid, |r| {
            let Some(t) = task_mut(r, tid) else { return Ok(()) };
            let st = str_of(fin, "status");
            let rep = str_of(fin, "report");
            if !t["reports"].is_array() {
                t["reports"] = json!([]);
            }
            t["reports"].as_array_mut().unwrap().retain(|x| x["sub"] != json!(sid));
            t["reports"].as_array_mut().unwrap().push(json!({"sub": sid, "status": st, "report": rep, "contract": fin["contract"], "at": now_ms()}));
            let reps = t["reports"].as_array().cloned().unwrap_or_default();
            let joined = if reps.len() == 1 { str_of(&reps[0], "report").to_string() } else { reps.iter().map(|x| format!("[{}]\n{}", str_of(x, "sub"), str_of(x, "report"))).collect::<Vec<_>>().join("\n\n") };
            // (too long for all of them: the newest stay whole, for they say how it stands)
            let n = joined.chars().count();
            t["report"] = json!(if n > MAX_REPORT * 2 { format!("(earlier reports are left out here)\n{}", joined.chars().skip(n - MAX_REPORT * 2).collect::<String>()) } else { joined.clone() });
            t["reportBy"] = Value::Null;
            t["summary"] = json!(summary_of(&joined));
            // the contract check (incomplete wins over complete; no contract = not checked)
            // (of each role the newest one counts: what was missing in the first try is in the second)
            let mut by: Vec<Value> = vec![];
            let mut checks: Vec<&Value> = reps.iter().rev().filter(|x| x["contract"].is_object()).filter(|x| {
                let who = if x["sub"] == json!(sid) { fin["role"].clone() } else { all_subs.iter().find(|s| s["id"] == x["sub"]).map(|s| s["role"].clone()).unwrap_or(x["sub"].clone()) };
                let new = !by.contains(&who);
                by.push(who);
                new
            }).map(|x| &x["contract"]).collect();
            checks.reverse();
            if !checks.is_empty() {
                let inc: Vec<String> = checks.iter().filter(|c| c["status"] == json!("incomplete")).flat_map(|c| c["missing"].as_array().cloned().unwrap_or_default()).map(|v| js_string(&v)).collect();
                t["reportStatus"] = json!(if inc.is_empty() { "complete" } else { "incomplete" });
                let mut m: Vec<String> = vec![];
                for x in inc {
                    if !m.contains(&x) {
                        m.push(x);
                    }
                }
                t["missing"] = json!(m);
                if let Some(c) = fin["contract"].as_object() {
                    if !t["checks"].is_array() {
                        t["checks"] = json!([]);
                    }
                    t["checks"].as_array_mut().unwrap().push(json!({"kind": "report-parts", "sub": sid, "result": c.get("status"), "missing": c.get("missing"), "asked": c.get("asked"), "at": now_ms()}));
                }
            } else if st == "done" && t["reportStatus"].is_null() {
                t["reportStatus"] = json!("not checked (no contract)");
            }
            if fin["worktree"].is_object() && fin["worktree"]["discarded"] != json!(true) {
                let files: Vec<Value> = fin["changed"].as_array().cloned().unwrap_or_default();
                t["diff"] = json!({"sub": sid, "branch": fin["worktree"]["branch"], "base": fin["worktree"]["base"], "files": files});
            } else if fin["changed"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
                t["diff"] = json!({"sub": sid, "branch": null, "files": fin["changed"]});
            }
            // cost: every linked sub-agent's time and tokens
            let linked: Vec<String> = t["subs"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
            let mut ms = 0u64;
            let mut tok = 0u64;
            let mut states: Vec<String> = vec![];
            // (a try that broke off before the task was handed out again says nothing about how it stands now)
            let of = |l: &String| if *l == sid { Some(fin) } else { all_subs.iter().find(|s| s["id"] == json!(l)) };
            let last = linked.iter().filter_map(of).filter_map(|s| s["created"].as_u64()).max().unwrap_or(0);
            let over = |s: &Value| s["lost"].is_object() || matches!(str_of(s, "status"), "failed" | "stopped" | "interrupted") && s["ended"].as_u64().is_some_and(|e| e <= last);
            for l in &linked {
                let s = if *l == sid { Some(fin.clone()) } else { all_subs.iter().find(|s| s["id"] == json!(l)).cloned() };
                if let Some(s) = s {
                    if let (Some(a), Some(b)) = (s["started"].as_u64(), s["ended"].as_u64()) {
                        ms += b.saturating_sub(a);
                    }
                    tok += s["tokens"].as_u64().unwrap_or(0);
                    // (declined, and somebody else took it over: that one's end counts. passon.rs)
                    if !s["passed"].is_object() && !over(&s) {
                        states.push(str_of(&s, "status").to_string());
                    }
                }
            }
            t["cost"] = json!({"ms": ms, "tokens": tok});
            let what = format!("{} {}{}", sid, st, if st == "done" { format!(", report in ({} characters)", rep.chars().count()) } else { String::new() });
            if states.is_empty() || states.iter().any(|s| matches!(s.as_str(), "queued" | "working" | "waiting")) {
                push_hist(t, "vabrik", &what);
            } else {
                let next = if states.iter().any(|s| s == "refused") {
                    "refused"
                } else if st == "stopped" && states.iter().all(|s| matches!(s.as_str(), "stopped" | "done")) {
                    "stopped"
                } else if t["reportStatus"] == json!("incomplete") {
                    "blocked"
                } else if states.iter().all(|s| s == "done") {
                    "review"
                } else {
                    "failed"
                };
                set_status(t, next, "vabrik", &what);
            }
            Ok(())
        });
        // a task that ended failed or refused counts on the scoreboard too (a signed-off one counts at sign-off)
        let st = self.lock().projects.recs.get(pid).and_then(|r| r["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(tid)).map(|t| str_of(t, "status").to_string()))).unwrap_or_default();
        if matches!(st.as_str(), "failed" | "refused") {
            self.score_task(pid, tid);
        }
    }

    /// the board tasks the given sub-agents worked on
    pub(crate) fn board_tids_for_subs(&self, pid: &str, subs: &[String]) -> Vec<String> {
        let c = self.lock();
        let Some(r) = c.projects.recs.get(pid) else { return vec![] };
        let mut v: Vec<String> = vec![];
        for t in r["board"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            if t["subs"].as_array().map(|a| a.iter().any(|x| subs.iter().any(|s| x == &json!(s)))).unwrap_or(false) {
                v.push(str_of(t, "id").to_string());
            }
        }
        v
    }

    /// an escalation about some tasks (incomplete report, REJECT, refusal, third failure): linked both ways
    pub(crate) fn board_escalation(&self, pid: &str, tids: &[String], eid: &str, kind: &str) {
        if tids.is_empty() {
            return;
        }
        let _ = self.with_proj(pid, |r| {
            for tid in tids {
                if let Some(t) = task_mut(r, tid) {
                    if !t["escalations"].is_array() {
                        t["escalations"] = json!([]);
                    }
                    if !t["escalations"].as_array().unwrap().contains(&json!(eid)) {
                        t["escalations"].as_array_mut().unwrap().push(json!(eid));
                    }
                    push_hist(t, "vabrik", &format!("escalated to the architect: {} ({})", eid, kind));
                }
            }
            if let Some(e) = r["escalations"].as_array_mut().and_then(|a| a.iter_mut().find(|e| e["id"] == json!(eid))) {
                e["tasks"] = json!(tids);
            }
            Ok(())
        });
    }

    /// a review's verdict lands on the reviewed work's task (REJECT sends it back to blocked)
    pub(crate) fn board_verdict(&self, pid: &str, reviewer: &Value, verdict: &str) {
        let named = crate::judged::named(reviewer);
        if named.is_empty() {
            return;
        }
        let mut v = json!({"verdict": verdict, "by": reviewer["id"], "role": reviewer["role"], "modelLabel": reviewer["modelLabel"], "at": now_ms()});
        let _ = self.with_proj(pid, |r| {
            let void = crate::judged::void(r["subs"].as_array().map(|a| a.as_slice()).unwrap_or(&[]), reviewer).is_some();
            if void {
                v["counts"] = json!(false);
            }
            let tids: Vec<String> = r["board"].as_array().map(|a| a.iter().filter(|t| t["subs"].as_array().map(|s| s.iter().any(|x| named.iter().any(|n| x == &json!(n)))).unwrap_or(false)).map(|t| str_of(t, "id").to_string()).collect()).unwrap_or_default();
            for tid in tids {
                if let Some(t) = task_mut(r, &tid) {
                    if !t["verdicts"].is_array() {
                        t["verdicts"] = json!([]);
                    }
                    t["verdicts"].as_array_mut().unwrap().push(v.clone());
                    if verdict == "REJECT" && matches!(str_of(t, "status"), "review" | "running") {
                        set_status(t, "blocked", "vabrik", &format!("VERDICT: REJECT by {} ({})", str_of(reviewer, "role"), str_of(reviewer, "id")));
                    } else {
                        push_hist(t, "vabrik", &format!("VERDICT: {} by {} ({}){}", verdict, str_of(reviewer, "role"), str_of(reviewer, "id"), if void { ", does not count: nothing has changed since a REJECT" } else { "" }));
                    }
                }
            }
            Ok(())
        });
    }

    /// sign_off: the named tasks (or every task in review) become done; returns (done ids, lines about the rest)
    pub(crate) fn board_signoff(self: &Arc<Self>, pid: &str, tasks: Option<Vec<String>>, summary: &str, by: &str) -> (Vec<String>, Vec<String>) {
        let mut done = vec![];
        let mut other = vec![];
        let _ = self.with_proj(pid, |r| {
            let ids: Vec<String> = match &tasks {
                Some(v) => v.clone(),
                None => r["board"].as_array().map(|a| a.iter().filter(|t| t["status"] == json!("review")).map(|t| str_of(t, "id").to_string()).collect()).unwrap_or_default(),
            };
            for id in ids {
                let Some(t) = task_mut(r, &id) else {
                    other.push(format!("{}: no such task", id));
                    continue;
                };
                match str_of(t, "status") {
                    "done" => other.push(format!("{}: already done", id)),
                    "queued" | "running" => other.push(format!("{}: still {}; wait for its report", id, str_of(t, "status"))),
                    // hidden checks that have not passed keep Apply locked for good: the task is not done until they pass
                    // or the architect accepts them with a reason the owner sees (live test 2: a sign-off listed a task whose
                    // checks failed, the task became done, and its branch could never be applied)
                    _ if t["holdout"]["required"] == json!(true) && t["holdout"]["accept"].is_null() && str_of(&t["holdout"], "status") != "passed" => {
                        let last = t["holdout"]["runs"].as_array().and_then(|a| a.last()).map(|r| format!(" ({} of {} passed)", r["passed"], r["total"])).unwrap_or_default();
                        other.push(format!(
                            "{}: its hidden checks have not passed{}; accept them with holdout_accept(task, reason) (the owner sees why), or send the work back",
                            id, last
                        ));
                    }
                    _ => {
                        set_status(t, "done", by, &format!("signed off: {}", one_line(summary, 160)));
                        t["signoff"] = json!({"by": by, "summary": summary, "at": now_ms()});
                        done.push(id);
                    }
                }
            }
            Ok(())
        });
        // the scoreboard: one record per accepted task (score.rs)
        for id in &done {
            self.score_task(pid, id);
        }
        self.hooks_tasks(pid, &done);
        (done, other)
    }

    // ---------------------------------------------------------------- the owner's controls
    /// the owner writes the project brief (no model can)
    pub fn project_brief_set(self: &Arc<Self>, pid: &str, text: &str) -> Result<Value, String> {
        let text: String = text.trim().chars().take(MAX_BRIEF).collect();
        self.with_proj(pid, |r| {
            if !r["briefHistory"].is_array() {
                r["briefHistory"] = json!([]);
            }
            let old = r["brief"].clone();
            r["briefHistory"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": "owner", "before": old}));
            r["brief"] = json!(text);
            r["briefBy"] = json!("owner");
            r["briefUpdated"] = json!(now_ms());
            Ok(())
        })?;
        self.write_roster_file(pid);
        self.project_get(pid)
    }

    /// Accept / Reject on a brief-change card
    pub fn brief_proposal_decide(self: &Arc<Self>, pid: &str, id: &str, accept: bool) -> Result<Value, String> {
        let rec = self.rec_of(pid)?;
        let p = rec["briefProposals"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(id))).cloned().ok_or("unknown proposal")?;
        if p["status"] != json!("open") {
            return Err(format!("{} was already {}.", id, str_of(&p, "status")));
        }
        self.with_proj(pid, |r| {
            if accept {
                if !r["briefHistory"].is_array() {
                    r["briefHistory"] = json!([]);
                }
                let old = r["brief"].clone();
                r["briefHistory"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": "owner", "before": old, "proposal": id}));
                r["brief"] = p["text"].clone();
                r["briefBy"] = json!("owner");
                if p["try"].as_array().is_some_and(|l| !l.is_empty()) {
                    r["try"] = p["try"].clone();
                }
                r["briefUpdated"] = json!(now_ms());
            }
            if let Some(x) = r["briefProposals"].as_array_mut().and_then(|a| a.iter_mut().find(|x| x["id"] == json!(id))) {
                x["status"] = json!(if accept { "accepted" } else { "rejected" });
                x["decided"] = json!(now_ms());
            }
            Ok(())
        })?;
        self.write_roster_file(pid);
        self.project_get(pid)
    }

    /// a task from the owner: planned, for the architect to hand out (it reads it in its next digest)
    pub fn board_owner_add(self: &Arc<Self>, pid: &str, title: &str, about: &str) -> Result<String, String> {
        let whole = title.trim();
        let title = one_line(whole, 160);
        if title.is_empty() {
            return Err("Write what is to be done first.".into());
        }
        // (the phone has one box: what does not fit into a title stands under it, whole)
        let cut = whole.lines().count() > 1 || one_line(whole, usize::MAX) != title;
        let about = if cut { format!("{}\n\n{}", whole, about.trim()) } else { about.into() };
        let about: String = about.trim().chars().take(MAX_BRIEF).collect();
        let kind = kind_guess(&format!("{}\n{}", title, about), &Value::Null, "");
        let id = self.with_proj(pid, |r| {
            let id = new_task(r, &title, kind, "owner", "");
            if let Some(t) = task_mut(r, &id) {
                t["brief"] = json!(about);
            }
            Ok(id)
        })?;
        self.emit_projects();
        Ok(id)
    }

    /// the owner's note on a task (the architect reads it in its next digest)
    pub fn board_owner_note(self: &Arc<Self>, pid: &str, tid: &str, text: &str) -> Result<Value, String> {
        let text: String = text.trim().chars().take(2000).collect();
        if text.is_empty() {
            return Err("Write the note first.".into());
        }
        self.with_proj(pid, |r| {
            let t = task_mut(r, tid).ok_or_else(|| "unknown task".to_string())?;
            if !t["notes"].is_array() {
                t["notes"] = json!([]);
            }
            t["notes"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": "owner", "text": text}));
            push_hist(t, "owner", &format!("note: {}", one_line(&text, 200)));
            Ok(())
        })?;
        self.project_get(pid)
    }

    /// the owner edits a role's contract on the Team tab
    pub fn project_contract_set(self: &Arc<Self>, pid: &str, role: &str, done: &str, parts: &[String]) -> Result<Value, String> {
        self.contract_set_as(pid, role, Some(done), Some(parts.to_vec()), "owner")?;
        self.project_get(pid)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_parts() {
        let parts: Vec<String> = DEFAULT_PARTS.iter().map(|s| s.to_string()).collect();
        let full = "Did it.\n**Files changed:** a.rs\n## Tests run\ncargo test\n- What I did NOT do: docs\n3. Open questions: none";
        assert!(missing_parts(full, &parts).is_empty());
        assert_eq!(missing_parts("Files changed: a.rs\nTests run - none", &parts), vec!["Tests run".to_string(), "What I did NOT do".to_string(), "Open questions".to_string()]);
        assert_eq!(missing_parts("", &[]), Vec::<String>::new());
        let long = "x".repeat(2000);
        assert!(summary_of(&long).chars().count() <= SUMMARY_MAX && summary_of("short") == "short");
        let b = contract_block("tests pass", Some(&json!({"done": "builds", "parts": ["Files changed", "Tests run"]})));
        assert!(b.contains("REQUIRED REPORT PARTS: Files changed | Tests run") && b.contains("tests pass") && b.contains("builds"));
    }

    /// a phone has one box for a task
    #[test]
    fn a_long_task_of_the_owner_keeps_every_word() {
        let base = std::env::temp_dir().join(format!("od-board-{}", rand_hex(6)));
        let b = base.clone();
        let cfg = Config::load(&move |k| match k {
            "QD_TEST" => Some("1".into()),
            "QD_CLAUDE_AUTOCHECK" => Some("0".into()),
            "QD_STATE" | "QD_SESSIONS" | "QD_CARDS" | "QD_WORKSPACE" | "QD_QWEN_FLAG" | "QD_AGENT_DIR" | "QD_CLAUDE_CONFIG" => Some(b.join(k).to_string_lossy().into()),
            _ => None,
        });
        let (be, _) = Shared::new(cfg);
        let pid = format!("p{}", rand_hex(6));
        be.lock().projects.recs.insert(pid.clone(), json!({"id": pid, "name": "Shop", "folder": base.to_string_lossy(), "roster": [], "subs": []}));
        let add = |title: &str, about: &str| {
            let id = be.board_owner_add(&pid, title, about).unwrap();
            let c = be.lock();
            let t = c.projects.recs[&pid]["board"].as_array().unwrap().iter().find(|t| t["id"] == json!(id)).unwrap().clone();
            (str_of(&t, "title").to_string(), str_of(&t, "brief").to_string())
        };
        let long = format!("Build the door. {} And paint it blue", "It opens to the left. ".repeat(12));
        let (title, brief) = add(&long, "");
        assert!(title.chars().count() <= 161 && brief == long.trim(), "{} / {}", title, brief);
        assert_eq!(add("Build the door\nand paint it blue", "").1, "Build the door\nand paint it blue");
        // what fits stands there once
        assert_eq!(add(" Build the door ", "Blue."), ("Build the door".into(), "Blue.".into()));
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_task_brings_what_stands_on_the_board_about_it() {
        let brief = "Write src/engine.mjs. It works out =A1+B1 and names a circle. Every formula has a test.";
        let r = json!({"board": [{"id": "t-1", "title": "Engine", "brief": brief}, {"id": "t-2", "title": "Page", "brief": ""}],
            "subs": [{"board": "t-1", "role": "coder", "status": "done", "task": format!("Do t-1.\n\n{}", brief)}]});
        let w = |id: &str, role: &str, t: &str| with_brief(&r, id, role, t.into());
        let got = w("t-1", "helper", "Do board task t-1 exactly as its brief says.");
        assert!(got.starts_with("Do board task t-1 exactly") && got.contains("about t-1 (Engine), word for word") && got.ends_with(brief), "{}", got);
        // it stands in the words already, nothing stands on the board, or there is no such task
        for (id, t) in [("t-1", format!("Please:\n{}\nSoon.", brief.replace(' ', "  "))), ("t-2", "Do t-2.".into()), ("t-9", "Do t-9.".into()), ("", "Do it.".into())] {
            assert_eq!(w(id, "helper", &t), t);
        }
        // a role that was asked about it before is told of that in a shortened form: it gets it whole again, and what it is for
        let got = w("t-1", "coder", "Now mend the rounding.");
        assert!(got.starts_with("Now mend the rounding.") && got.contains("You worked on it before") && got.ends_with(&format!("\n> {}", brief)), "{}", got);
        // words that only begin like it are not all of it
        let got = w("t-1", "helper", "Write src/engine.mjs. It works out =A1+B1 and names a circle. (the rest stands on the board)");
        assert!(got.ends_with(brief), "{}", got);
    }

    #[test]
    fn contracts_and_digest() {
        let coder = json!({"name": "coder", "permission": "write", "job": ""});
        let reader = json!({"name": "reader", "permission": "read", "job": "reads"});
        let c = default_contract(&coder);
        assert!(str_of(&c, "done").contains("real build") && str_of(&c, "done").contains("listed in the build") && str_of(&c, "done").contains("commented out") && str_of(&c, "done").contains("wired"));
        assert!(!str_of(&default_contract(&reader), "done").contains("real build"));
        assert_eq!(kind_guess("Summarise a.txt", &reader, "delegate"), "reading");
        assert_eq!(kind_guess("add the flag", &coder, "delegate"), "code");
        assert_eq!(kind_guess("review of sub-0123456789", &reader, "ask"), "review");
        let rec = json!({"roster": [coder, reader], "contracts": {"coder": c}, "decisions": [{"id": "dec-1", "decision": "use serde", "reason": "already a dependency"}],
            "board": [{"id": "t-1", "title": "write x", "kind": "code", "status": "blocked", "reportStatus": "incomplete", "missing": ["Tests run"], "escalations": ["e-1"],
                "history": [{"at": 10, "by": "vabrik", "what": "planned -> running"}, {"at": 30, "by": "owner", "what": "note: use the old API"}], "notes": [{"text": "use the old API"}]}]});
        let d = digest(&rec, 20, false);
        assert!(d.starts_with(DIGEST_HEAD) && d.contains("t-1 blocked: report incomplete (missing Tests run); escalation e-1") && d.contains("OWNER: note: use the old API") && !d.contains("planned -> running"));
        assert!(d.contains("dec-1: use serde") && d.contains("Roles without a contract (write one with contract_set before giving them work): reader."));
        assert!(!digest(&rec, 0, true).contains("Changed since"));
        // models may set every status except done (sign_off) and refused (Vabrik)
        assert!(MODEL_STATUSES.iter().all(|s| STATUSES.contains(s)) && !MODEL_STATUSES.contains(&"done") && !MODEL_STATUSES.contains(&"refused"));
    }
    /// of each role the newest report counts, and a try that was stopped before says nothing about how it stands now
    #[test]
    fn what_a_later_try_put_right_is_right() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("tries");
        let be = team(cfg, &repo);
        let s = |id: &str, at: u64, st: &str, c: &str| json!({"id": id, "role": "coder", "status": st, "created": at, "started": at, "ended": at + 1, "report": "x", "contract": {"status": c, "missing": if c == "incomplete" { json!(["Tests run"]) } else { json!([]) }}});
        let l = [s("sub-1", 10, "stopped", "incomplete"), s("sub-2", 20, "done", "complete")];
        be.with_proj(pid(), |r| {
            r["subs"] = json!(l);
            r["board"] = json!([{"id": "t-1", "title": "x", "status": "running", "history": [], "subs": ["sub-1", "sub-2"]}]);
            Ok(())
        }).unwrap();
        l.iter().for_each(|x| be.board_sub_end(pid(), "t-1", x));
        let t = &rec(&be)["board"][0];
        assert_eq!((&t["reportStatus"], &t["status"]), (&json!("complete"), &json!("review")), "{}", t);
        let _ = std::fs::remove_dir_all(&d);
    }
}
