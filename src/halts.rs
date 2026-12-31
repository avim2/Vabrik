// A team's run that ends before its work is done: a role declined a task and nobody took it over, or the architect's own turn broke
// off. Nobody is asked anything then and nothing works any more, so the owner has to hear of it wherever they are (29 Dec 2026: a run
// stood still for an hour, and only its chat said why).
//   the chat's row   "Stopped early" with the reason, on the PC and on every device (atwork.rs turn_over)
//   Needs you        one more entry there, of the kind STOPPED, also as a notice on a phone that is not looking (notices.rs): the
//                    owner's answer goes to the architect as their message; "Carry on" is one press
//   it goes          when the chat goes on, whoever began that
// It changes nothing about what a no means: a declined task is still handed to nobody again (projects.rs).
use crate::core::{LiveKind, Shared};
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STOPPED: &str = "stopped";
/// what such an entry begins with (a notice has little room and says "stopped early" in its place: notices.rs, the phone's app.rs)
pub const LEAD: &str = "The work stopped before it was done. ";

impl Shared {
    /// what ended the work that this chat handed out; told when its turn is over
    pub(crate) fn halted(&self, sid: &str, why: String) {
        if !sid.is_empty() {
            self.lock().projects.halts.insert(sid.into(), why);
        }
    }
    /// the turn is over and the work is not: an entry under Needs you
    pub(crate) fn halt_told(self: &Arc<Self>, lid: u64, sid: &str, why: &str) {
        let Some(LiveKind::Orch { pid }) = self.lock().lives.get(&lid).map(|l| l.kind.clone()) else { return };
        self.halt_put(&pid, sid, why);
    }
    pub(crate) fn halt_put(self: &Arc<Self>, pid: &str, sid: &str, why: &str) {
        // (they know now: a report that comes with it does not end the next turn once more, abreast.rs)
        for r in self.lock().projects.jobs.get_mut(sid).into_iter().flatten().filter_map(|j| j.res.as_mut()) {
            r["stop"] = json!(false);
        }
        self.halt_over(pid, sid, "Something newer came up.");
        self.new_escalation(pid, None, sid, STOPPED, &format!("{}{}", LEAD, why), "vabrik", true, "none", None, None);
    }
    /// the chat goes on: nothing waits any more
    pub(crate) fn halt_over(self: &Arc<Self>, pid: &str, sid: &str, say: &str) {
        let is = |e: &Value| e["kind"] == json!(STOPPED) && e["sid"] == json!(sid) && e["answer"].is_null();
        if !self.lock().projects.recs.get(pid).is_some_and(|r| r["escalations"].as_array().into_iter().flatten().any(is)) {
            return;
        }
        let _ = self.with_proj(pid, |r| {
            for e in r["escalations"].as_array_mut().into_iter().flatten().filter(|e| is(e)) {
                (e["answer"], e["delivered"]) = (json!({"text": say, "at": now_ms(), "by": "vabrik"}), json!(true));
            }
            Ok(())
        });
        self.push_sessions();
    }
    /// the owner answers something that no dispatcher waits for: it goes to the architect as the owner's message
    pub(crate) fn halt_answer(self: &Arc<Self>, pid: &str, e: &Value, ans: &str, by: &str) -> Result<Value, String> {
        let (eid, sid) = (str_of(e, "id"), str_of(e, "sid"));
        let put = |a: Value| self.with_proj(pid, |r| crate::arch::esc_put(r, eid, a.clone()));
        put(json!({"text": ans, "at": now_ms(), "by": by}))?;
        let text = if e["kind"] == json!(STOPPED) { ans.to_string() } else { format!("About {} ({}): {}\n\n{}", eid, str_of(e, "kind"), one_line(str_of(e, "text"), 300), ans) };
        // (what stands before it is the model's)
        crate::byword::typed(sid, ans);
        if let Err(x) = self.chat_send(sid, &text, &[]) {
            // (it still waits)
            let _ = put(Value::Null);
            return Err(x);
        }
        self.push_sessions();
        Ok(json!({"ok": true, "escalation": eid}))
    }
}
