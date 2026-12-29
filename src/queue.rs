// Messages for a chat whose model is still at work. Until then such a message was given to the model's program at once: it was accepted, but
// nobody saw it any more until the model came to it, and Stop could lose it. Now it stands in the chat's record, in sight on the PC
// and on every phone, until it is its turn:
//   the turn ends well           the first one goes, as a turn of its own; then the next
//   Stop, or the turn failed     they stay where they are, and wait for the owner
//   "Send now"                   a model on this PC takes it in at its next step; any other one is stopped, and it goes
//   changed or taken away        until the model has it
// From the list a message goes the way of one that waits for its model (chats.rs): it is in sight until it stands in the chat.
use crate::core::{Core, LiveKind, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::sync::Arc;

const MOST: usize = 20;

/// the queue of a chat, as the window and the phones show it. "how": what "Send now" does ("in" at the next step, or "stop")
pub fn view(cfg: &Config, c: &Core, id: &str) -> Value {
    let Some(q) = c.index["chats"][id]["queue"].as_array().filter(|q| !q.is_empty()) else { return Value::Null };
    // (where nothing works, nothing is on its way)
    let busy = at_work(c, id);
    let l: Vec<Value> = q
        .iter()
        .map(|m| {
            let files: Vec<Value> = m["files"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(|i| crate::attach::shown(cfg, i)).collect();
            json!({"id": m["id"], "text": m["text"], "files": files, "at": m["at"], "now": busy && m["now"].is_string()})
        })
        .collect();
    json!({"list": l, "how": if steers(c, id) { "in" } else { "stop" }})
}
fn live<'a>(c: &'a Core, id: &str) -> Option<&'a crate::core::Live> {
    c.by_sid.get(id).and_then(|l| c.lives.get(l)).filter(|l| !l.kind.is_worker())
}
/// a turn runs, or a message is on its way to one
pub(crate) fn at_work(c: &Core, id: &str) -> bool {
    live(c, id).is_some_and(|l| l.streaming || !l.pending.is_empty()) || c.index["chats"][id]["waiting"]["going"] == json!(true)
}
/// Pi takes a message in between two steps; the programs of the providers do one turn at a time
fn steers(c: &Core, id: &str) -> bool {
    live(c, id).is_some_and(|l| l.kind != LiveKind::Research && !l.card_id.as_deref().is_some_and(crate::claude::is_cli_card))
}
fn list<'a>(c: &'a mut Core, id: &str) -> Option<&'a mut Vec<Value>> {
    c.index.get_mut("chats")?.get_mut(id)?.get_mut("queue")?.as_array_mut()
}
fn take(c: &mut Core, id: &str, qid: Option<&str>) -> Option<Value> {
    let l = list(c, id)?;
    let at = match qid {
        Some(q) => l.iter().position(|m| str_of(m, "id") == q)?,
        None => 0,
    };
    let m = (at < l.len()).then(|| l.remove(at));
    if l.is_empty() {
        c.index["chats"][id].as_object_mut().map(|o| o.remove("queue"));
    }
    m
}
/// the owner's words stand in the chat now: the one that was to go in at the next step is in (core.rs, with the message's own event)
pub fn arrived(c: &mut Core, id: &str, text: &str) -> bool {
    let Some(at) = list(c, id).and_then(|l| l.iter().position(|m| m["now"] == json!("in") && text.contains(str_of(m, "text")))) else { return false };
    let qid = list(c, id).map(|l| str_of(&l[at], "id").to_string());
    take(c, id, qid.as_deref()).is_some()
}
/// what was on its way when Vabrik was closed, or when the model's program died, is an ordinary one again
fn settle(l: &mut [Value]) {
    for m in l.iter_mut() {
        m.as_object_mut().map(|o| o.remove("now"));
    }
}
pub fn after_restart(index: &mut Value) {
    index["chats"].as_object_mut().into_iter().flatten().filter_map(|x| x.1.get_mut("queue")?.as_array_mut()).for_each(|l| settle(l));
}
/// a turn of this chat is over. True: the next message goes now. `well`: it was not stopped, and it did not fail
pub fn goes_on(c: &mut Core, id: &str, well: bool) -> bool {
    let Some(l) = list(c, id) else { return false };
    let next = l.first().is_some_and(|m| well || m["now"] == json!("stop"));
    // (what the model never took in is an ordinary one again)
    for m in l.iter_mut().filter(|m| m["now"] == json!("in")) {
        m.as_object_mut().map(|o| o.remove("now"));
    }
    next && !c.index["chats"][id]["waiting"].is_object()
}

impl Shared {
    fn queue_said(&self, id: &str) {
        let v = view(&self.cfg, &self.lock(), id);
        self.emit(json!({"t": "queue", "sid": id, "queue": v}));
    }
    /// a message for a chat that is at work: into its queue. None: nothing works there, so it can go
    pub(crate) fn queue_add(self: &Arc<Self>, id: &str, text: &str, files: &[String]) -> Option<Result<Value, String>> {
        let qid = {
            let mut c = self.lock();
            if !at_work(&c, id) {
                list(&mut c, id).into_iter().for_each(|l| settle(l));
                return None;
            }
            let q = &mut c.index["chats"][id]["queue"];
            if !q.is_array() {
                *q = json!([]);
            }
            let l = q.as_array_mut()?;
            if l.len() >= MOST {
                return Some(Err(format!("{} messages wait here already. Let some of them go first.", MOST)));
            }
            let qid = format!("q{}", rand_hex(6));
            l.push(json!({"id": qid, "text": text, "files": files, "at": now_ms()}));
            self.save_index(&c);
            qid
        };
        self.queue_said(id);
        self.push_sessions();
        // answered at once, on the side (aside.rs). What comes with files is for the one that works
        if files.is_empty() && crate::aside::wanted(&self.cfg) {
            let _ = self.aside(id, text, Some(&qid));
        }
        Some(Ok(json!({"ok": true, "disposition": "queued"})))
    }
    /// one message of the queue (None: the first) starts a turn of its own
    pub(crate) fn queue_go(self: &Arc<Self>, id: &str, qid: Option<&str>) -> bool {
        let why = self.waits_for(id);
        {
            let mut c = self.lock();
            // (in a paused project the messages wait too, except one that is sent by hand: pause.rs)
            let held = qid.is_none() && c.projects.recs.values().any(|r| crate::pause::is(r) && r["sessions"].as_array().is_some_and(|l| l.iter().any(|s| s.as_str() == Some(id))));
            if held || at_work(&c, id) || c.index["chats"][id]["waiting"].is_object() {
                return false;
            }
            let Some(m) = take(&mut c, id, qid) else { return false };
            c.index["chats"][id]["waiting"] = json!({"text": m["text"], "files": m["files"], "why": why, "at": m["at"]});
            self.save_index(&c);
        }
        self.queue_said(id);
        self.waiting_said(id, None);
        self.push_sessions();
        let (me, id) = (self.clone(), id.to_string());
        std::thread::spawn(move || me.chat_go(&id));
        true
    }
    /// "Send now"
    pub fn queue_now(self: &Arc<Self>, id: &str, qid: &str) -> Result<Value, String> {
        const GONE: &str = "This message is on its way already.";
        let ok = || Ok(json!({"ok": true}));
        let (text, files) = {
            let mut c = self.lock();
            let steer = steers(&c, id);
            if !at_work(&c, id) {
                drop(c);
                return if self.queue_go(id, Some(qid)) { ok() } else { Err(GONE.into()) };
            }
            let l = list(&mut c, id).ok_or(GONE)?;
            let at = l.iter().position(|m| str_of(m, "id") == qid && !m["now"].is_string()).ok_or(GONE)?;
            l[at]["now"] = json!(if steer { "in" } else { "stop" });
            if !steer {
                // it goes when the turn has stopped, before the others
                let m = l.remove(at);
                l.insert(0, m);
                self.save_index(&c);
                drop(c);
                self.queue_said(id);
                return self.session_abort(id);
            }
            let m = l[at].clone();
            self.save_index(&c);
            (str_of(&m, "text").to_string(), m["files"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>())
        };
        self.queue_said(id);
        let r = self.session_prompt_with(id, &text, &files);
        if let Err(e) = r {
            let mut c = self.lock();
            if let Some(m) = list(&mut c, id).and_then(|l| l.iter_mut().find(|m| str_of(m, "id") == qid)) {
                m.as_object_mut().map(|o| o.remove("now"));
            }
            self.save_index(&c);
            drop(c);
            self.queue_said(id);
            return Err(e);
        }
        ok()
    }
    /// taken out of the queue: its words and files are given back, for the box or for nothing
    pub fn queue_take(self: &Arc<Self>, id: &str, qid: &str) -> Result<Value, String> {
        let m = {
            let mut c = self.lock();
            let busy = at_work(&c, id);
            let free = list(&mut c, id).is_some_and(|l| l.iter().any(|m| str_of(m, "id") == qid && !(busy && m["now"].is_string())));
            let m = if free { take(&mut c, id, Some(qid)) } else { None };
            self.save_index(&c);
            m.ok_or("This message is on its way already.")?
        };
        self.queue_said(id);
        self.push_sessions();
        let files: Vec<Value> = m["files"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(|i| crate::attach::shown(&self.cfg, i)).collect();
        Ok(json!({"text": m["text"], "files": files}))
    }
    /// before Stop: what Pi has and has not taken in yet is not to turn up in the next turn
    pub(crate) fn queue_stop(&self, c: &mut Core, lid: u64, id: &str) {
        if list(c, id).is_some_and(|l| l.iter().any(|m| m["now"] == json!("in"))) {
            self.send(c, lid, &json!({"type": "clear_queue"}));
        }
    }
    pub(crate) fn queue_after(self: &Arc<Self>, id: &str, go: bool) {
        if !(go && self.queue_go(id, None)) {
            self.queue_said(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a file of a message that waits is there when it goes, days later as well; any other left-over goes; and nothing is "on its way" after a restart
    #[test]
    fn what_waits_outlives_a_restart() {
        let at = std::env::temp_dir().join(format!("od-queue-{}", rand_hex(4)));
        let state = at.join("state").to_string_lossy().into_owned();
        let cfg = Config::load(&|k| (k == "QD_STATE").then(|| state.clone()));
        let d = crate::attach::dir(&cfg);
        let ids = ["0123456789aa", "0123456789bb", "0123456789cc"];
        for i in ids {
            std::fs::create_dir_all(d.join(i)).unwrap();
            // (a folder's own time, two days back)
            let f = crate::os::open_folder(&d.join(i)).unwrap();
            f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(172_800)).unwrap();
        }
        let mut index = json!({"chats": {
            "a": {"queue": [{"id": "q1", "text": "x", "files": [ids[0]], "now": "stop"}, {"id": "q2", "text": "y", "files": [], "now": "in"}]},
            "b": {"waiting": {"text": "z", "files": [ids[1]]}}, "c": {}}});
        crate::attach::sweep(&cfg, &index);
        assert_eq!(ids.map(|i| d.join(i).exists()), [true, true, false]);
        after_restart(&mut index);
        assert_eq!(index["chats"]["a"]["queue"], json!([{"id": "q1", "text": "x", "files": [ids[0]]}, {"id": "q2", "text": "y", "files": []}]));
        assert!(index["chats"]["c"]["queue"].is_null());
        let _ = std::fs::remove_dir_all(at);
    }
}
