// Work that was handed out can be stopped: by the architect that gave it away (the tool `stop_work`, with a reason), and by the person,
// with Stop in the role's own chat. Stopped is stopped: nobody is reminded of missing parts of a report, no red test sends the role
// back, no stronger model takes over (stepup.rs), and what was written until then stays on its branch and goes nowhere by itself.
// On the board the task is "stopped", which is no failure and counts against no model; handing it out again makes it a task like any other.
use crate::arch::ToolCtx;
use crate::board::{push_hist, set_status, task_mut};
use crate::core::Shared;
use crate::projects::one_line;
use crate::util::{now_ms, str_of};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

pub const TOOL: &str = "stop_work";
/// so long the architect waits until the role has really put its work down
const SOON: u64 = 12_000;

fn live(s: &Value) -> bool {
    matches!(str_of(s, "status"), "queued" | "working" | "waiting")
}
/// who stopped it, and why, for the record of the piece
pub fn says(s: &Value) -> String {
    match (str_of(&s["off"], "by"), str_of(&s["off"], "why")) {
        ("architect", w) => format!("Stopped by the architect: {}", w),
        _ => "Stopped by you.".into(),
    }
}
/// what the architect hears of a piece that was stopped, in place of a report
pub fn told(s: &Value) -> Option<String> {
    if s["status"] != json!("stopped") {
        return None;
    }
    match str_of(&s["off"], "by") {
        "architect" => Some(format!("was stopped, as you asked: {}", str_of(&s["off"], "why"))),
        "owner" => Some("was stopped by the owner. Do not hand this out again unless they ask for it; go on with the rest".into()),
        _ => None,
    }
}
/// the pieces that a number means: the piece itself, or all of a board task. With them the judges that look at one of them
fn meant(rec: &Value, parent: &str, id: &str) -> Result<(Vec<Value>, Vec<Value>), String> {
    let subs: Vec<&Value> = rec["subs"].as_array().into_iter().flatten().filter(|s| s["parent"] == json!(parent)).collect();
    let l: Vec<Value> = subs.iter().filter(|s| s["id"] == json!(id) || s["board"] == json!(id)).map(|s| (*s).clone()).collect();
    if let Some(of) = l.iter().find(|s| s["id"] == json!(id)).and_then(|s| s["of"].as_str()) {
        return Err(format!("{} only looks at {} for you. To stop that piece of work, and its judge with it: {}(\"{}\", why).", id, of, TOOL, of));
    }
    if l.is_empty() {
        return Err(format!("You have handed out no work with the number \"{}\". Give the board task (t-...) or the sub-agent (sub-...).", id));
    }
    let judges = subs.iter().filter(|s| live(s) && s["of"].as_str().is_some_and(|o| l.iter().any(|x| x["id"] == json!(o)))).map(|s| (*s).clone()).collect();
    Ok((l, judges))
}

impl Shared {
    /// the person pressed Stop in a role's own chat
    pub(crate) fn stop_piece_of(self: &Arc<Self>, sid: &str) -> bool {
        let Some((pid, s)) = self.sub_of_sid(sid).filter(|(_, s)| live(s) && str_of(s, "role") != "dispatcher") else { return false };
        self.pieces_off(&pid, &[str_of(&s, "id").to_string()], &json!({"by": "owner", "at": now_ms()}));
        true
    }
    fn pieces_off(self: &Arc<Self>, pid: &str, ids: &[String], off: &Value) {
        for id in ids {
            self.sub_update(pid, id, |s| s["off"] = off.clone());
        }
        let lids: Vec<u64> = {
            let mut c = self.lock();
            c.projects.cancel.extend(ids.iter().cloned());
            ids.iter().filter_map(|i| c.projects.sub_lids.get(i).copied()).collect()
        };
        lids.into_iter().for_each(|l| self.abort_live(l));
    }
    /// the architect's tool
    pub(crate) fn stop_work(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> Result<String, String> {
        let (id, why) = (str_of(p, "id").trim().to_string(), one_line(str_of(p, "why").trim(), 300));
        if id.is_empty() || why.is_empty() {
            return Err(format!("{} needs id (a board task t-... or a sub-agent sub-...) and why (one sentence).", TOOL));
        }
        let rec = || self.lock().projects.recs.get(&ctx.pid).cloned().ok_or("The project is gone.".to_string());
        let (l, judges) = meant(&rec()?, &ctx.parent, &id)?;
        // (one that is with its judge is done itself: it is called off all the same, so that it does not go in and nobody does it again)
        let mine: Vec<&Value> = l.iter().filter(|s| live(s) || judges.iter().any(|j| j["of"] == s["id"])).collect();
        if mine.is_empty() {
            let last = l.last().map_or("", |s| str_of(s, "status"));
            return Err(format!("Nothing of {} is at work any more (the last piece: {}). A task that is not wanted any more: board_update(id, status \"stopped\", note).", id, last));
        }
        let ids: Vec<String> = mine.iter().map(|s| *s).chain(&judges).map(|s| str_of(s, "id").to_string()).collect();
        self.pieces_off(&ctx.pid, &ids, &json!({"by": "architect", "why": why, "at": now_ms()}));
        let end = now_ms() + SOON;
        let busy = || rec().is_ok_and(|r| r["subs"].as_array().into_iter().flatten().any(|s| ids.iter().any(|i| s["id"] == json!(i)) && live(s)));
        while busy() && now_ms() < end && !self.quitting.load(std::sync::atomic::Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(100));
        }
        let tids: Vec<String> = mine.iter().filter_map(|s| s["board"].as_str().map(String::from)).collect();
        self.with_proj(&ctx.pid, |r| {
            for t in &tids {
                let Some(t) = task_mut(r, t).filter(|t| t["status"] != json!("done")) else { continue };
                if t["status"] == json!("stopped") { push_hist(t, "architect", &why) } else { set_status(t, "stopped", "architect", &why) }
            }
            Ok(())
        })?;
        let who = mine.iter().map(|s| format!("{} ({}{})", str_of(s, "role"), str_of(s, "id"), s["board"].as_str().map(|b| format!(", {}", b)).unwrap_or_default())).collect::<Vec<_>>().join("; ");
        Ok(format!(
            "{}: {}. What was written until then stays on its branch and goes nowhere by itself. On the board the task is \"stopped\"; should it be wanted after all, hand it out again with its board_id.",
            if busy() { "Told to stop, and about to" } else { "Stopped" },
            who
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rec() -> Value {
        let s = |id: &str, st: &str, board: Value, of: Value, parent: &str| json!({"id": id, "status": st, "board": board, "of": of, "parent": parent, "role": "coder"});
        json!({"subs": [s("sub-1", "done", json!("t-1"), Value::Null, "a"), s("sub-2", "working", json!("t-1"), Value::Null, "a"), s("sub-3", "done", json!("t-2"), Value::Null, "a"),
            s("sub-4", "working", Value::Null, json!("sub-3"), "a"), s("sub-5", "working", json!("t-3"), Value::Null, "b")]})
    }
    fn ids(l: &[Value]) -> Vec<&str> {
        l.iter().map(|s| str_of(s, "id")).collect()
    }
    #[test]
    fn a_number_means_a_piece_or_all_of_a_task_and_its_judge_ends_with_it() {
        let (l, j) = meant(&rec(), "a", "t-1").unwrap();
        assert!(ids(&l) == ["sub-1", "sub-2"] && j.is_empty());
        let (l, j) = meant(&rec(), "a", "sub-3").unwrap();
        assert!(ids(&l) == ["sub-3"] && ids(&j) == ["sub-4"]);
        // the judge alone, somebody else's work, and a number that is none
        assert!(meant(&rec(), "a", "sub-4").unwrap_err().contains("stop_work(\"sub-3\", why)"));
        assert!(meant(&rec(), "a", "t-3").is_err() && meant(&rec(), "a", "t-9").is_err());
    }
    #[test]
    fn everybody_hears_who_stopped_it() {
        let s = |by: &str| json!({"status": "stopped", "off": {"by": by, "why": "The plan has changed."}});
        assert_eq!(says(&s("architect")), "Stopped by the architect: The plan has changed.");
        assert_eq!(says(&s("owner")), "Stopped by you.");
        assert!(told(&s("architect")).unwrap().contains("as you asked: The plan has changed.") && told(&s("owner")).unwrap().contains("unless they ask for it"));
        assert!(told(&json!({"status": "failed", "off": {"by": "owner"}})).is_none() && told(&json!({"status": "stopped"})).is_none());
    }
}
