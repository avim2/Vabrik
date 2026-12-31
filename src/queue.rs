// Messages for a chat whose model is still at work. Until then such a message was given to the model's program at once: it was accepted, but
// nobody saw it any more until the model came to it, and Stop could lose it. Now it stands in the chat's record, in sight on the PC
// and on every phone, until it is its turn:
//   the turn ends well           the first one goes, as a turn of its own; then the next
//   Stop, or the turn failed     they stay where they are, and wait for the owner
//   "Answer my messages at once" (aside.rs; on at first) does the same with every message by itself: the model answers and goes on
//   "Send now"                   the model takes it in at its next step and goes on with its work (Pi by itself, the makers' programs
//                                through extensions/steer.mjs). Only what a program cannot take in so (files, for Gemini and Devin)
//                                stops it, and then goes
//   changed or taken away        until the model has it
// From the list a message goes the way of one that waits for its model (chats.rs): it is in sight until it stands in the chat.
use crate::core::{Core, LiveKind, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::sync::Arc;

const MOST: usize = 20;

/// the queue of a chat, as the window and the phones show it. "how", and "stop" of each: what "Send now" does (in at the next
/// step, or the model is stopped for it)
pub fn view(cfg: &Config, c: &Core, id: &str) -> Value {
    let Some(q) = c.index["chats"][id]["queue"].as_array().filter(|q| !q.is_empty()) else { return Value::Null };
    // (where nothing works, nothing is on its way)
    let busy = at_work(c, id);
    let l: Vec<Value> = q
        .iter()
        .map(|m| {
            let files: Vec<Value> = m["files"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(|i| crate::attach::shown(cfg, i)).collect();
            json!({"id": m["id"], "text": m["text"], "files": files, "at": m["at"], "now": busy && m["now"].is_string(), "stop": !goes_in(c, id, m)})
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
/// what the owner wrote is on its way in, at the model's next step
pub(crate) fn comes_in(c: &Core, id: &str) -> bool {
    c.index["chats"][id]["queue"].as_array().is_some_and(|l| l.iter().any(|m| m["now"] == json!("in")))
}
/// the model takes a message in between two of its steps (one that runs on another PC by its maker's program does not)
fn steers(c: &Core, id: &str) -> bool {
    live(c, id).is_some_and(|l| l.kind != LiveKind::Research && !(l.remote.is_some() && l.card_id.as_deref().is_some_and(crate::claude::is_cli_card)))
}
/// ... and this one: Gemini's and Devin's programs take words only in the middle of a turn
pub(crate) fn goes_in(c: &Core, id: &str, m: &Value) -> bool {
    let maker = live(c, id).map(|l| crate::chats::provider(l.card_id.as_deref())).unwrap_or_default();
    steers(c, id) && !(matches!(maker, "gemini" | "devin") && m["files"].as_array().is_some_and(|f| !f.is_empty()))
}
/// a person wrote this. What Vabrik sends by itself (a repair, a hook's result, a team's report, a task of the clock) waits for its turn
pub(crate) fn by_owner(text: &str) -> bool {
    crate::timed::sent(text).is_none() && !crate::abreast::marked(text) && crate::pullfix::marked(text).is_none() && crate::hooks::marked(text).is_none()
}
/// it did not go in after all (Vabrik's check held it back): it waits as before
pub(crate) fn held(c: &mut Core, id: &str, qid: &str) -> bool {
    let Some(m) = list(c, id).and_then(|l| l.iter_mut().find(|m| str_of(m, "id") == qid)) else { return false };
    plain(m)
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
/// Its number, when it was one of these, and since when what stood in front of it was put together (`carries`; 0: nothing did)
pub fn arrived(c: &mut Core, id: &str, text: &str, qid: Option<&str>) -> Option<(String, u64)> {
    let mine = |m: &Value| m["now"] == json!("in") && qid.filter(|q| !q.is_empty()).map_or_else(|| text.contains(str_of(m, "text")), |q| str_of(m, "id") == q);
    let qid = list(c, id)?.iter().find(|m| mine(m)).map(|m| str_of(m, "id").to_string())?;
    let m = take(c, id, Some(&qid))?;
    Some((qid, m["from"].as_u64().unwrap_or(0)))
}
/// a message on its way in takes along what the model has not heard of yet (shorts.rs), and that is told only when the message is
/// there: one that never goes in takes it along again. False: another one on its way has it already
pub(crate) fn carries(c: &mut Core, id: &str, qid: &str, from: u64) -> bool {
    let Some(l) = list(c, id) else { return true };
    if l.iter().any(|m| m["now"] == json!("in") && m["from"].is_u64() && str_of(m, "id") != qid) {
        return false;
    }
    l.iter_mut().filter(|m| str_of(m, "id") == qid).for_each(|m| m["from"] = json!(from));
    true
}
fn plain(m: &mut Value) -> bool {
    m.as_object_mut().is_some_and(|o| {
        o.remove("from");
        o.remove("now").is_some()
    })
}
/// what was on its way when Vabrik was closed, or when the model's program died, is an ordinary one again
fn settle(l: &mut [Value]) {
    l.iter_mut().for_each(|m| {
        plain(m);
    });
}
pub fn after_restart(index: &mut Value) {
    index["chats"].as_object_mut().into_iter().flatten().filter_map(|x| x.1.get_mut("queue")?.as_array_mut()).for_each(|l| settle(l));
}
/// a turn of this chat is over. True: the next message goes now. `well`: it was not stopped, and it did not fail
pub fn goes_on(c: &mut Core, id: &str, well: bool) -> bool {
    let Some(l) = list(c, id) else { return false };
    // (what was to go in and never did was sent before the others)
    if !l.iter().any(|m| m["now"] == json!("stop")) {
        l.sort_by_key(|m| m["now"] != json!("in"));
    }
    let next = l.first().is_some_and(|m| well || m["now"] == json!("stop"));
    // (what the model never took in is an ordinary one again)
    l.iter_mut().filter(|m| m["now"] == json!("in")).for_each(|m| {
        plain(m);
    });
    next && !c.index["chats"][id]["waiting"].is_object()
}

impl Shared {
    fn queue_said(&self, id: &str) {
        let v = view(&self.cfg, &self.lock(), id);
        self.emit(json!({"t": "queue", "sid": id, "queue": v}));
    }
    /// a message for a chat that is at work: into its queue. None: nothing works there, so it can go
    pub(crate) fn queue_add(self: &Arc<Self>, id: &str, text: &str, files: &[String]) -> Option<Result<Value, String>> {
        let qid = match self.queue_put(id, text, files)? {
            Ok(q) => q,
            Err(e) => return Some(Err(e)),
        };
        // answered at once, by the model that works: it hears the message at its next step, which comes soon (abreast.rs, steer.mjs), and
        // goes on. Where it cannot take one in, the answer comes from beside the work (aside.rs)
        if by_owner(text) && crate::aside::wanted(&self.cfg) {
            let m = json!({"files": files});
            // (what Gemini says in the middle of a turn is seen only when the turn is over: its program gives one text at the end)
            let heard = |c: &Core| goes_in(c, id, &m) && live(c, id).is_some_and(|l| crate::chats::provider(l.card_id.as_deref()) != "gemini");
            let now = heard(&self.lock());
            if now {
                if self.queue_now(id, &qid).is_ok() && files.is_empty() {
                    self.aside_late(id, text, &qid);
                }
            } else if files.is_empty() {
                let _ = self.aside(id, text, Some(&qid));
            }
        }
        Some(Ok(json!({"ok": true, "disposition": "queued"})))
    }
    /// ... and only that: its number in the queue. None: nothing is at work there
    pub(crate) fn queue_put(self: &Arc<Self>, id: &str, text: &str, files: &[String]) -> Option<Result<String, String>> {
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
        Some(Ok(qid))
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
            let said = crate::aside::became(&mut c, id, str_of(&m, "id"), "got");
            self.save_index(&c);
            drop(c);
            said.iter().for_each(|a| self.aside_say(id, a));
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
            if !at_work(&c, id) {
                drop(c);
                return if self.queue_go(id, Some(qid)) { ok() } else { Err(GONE.into()) };
            }
            let l = list(&mut c, id).ok_or(GONE)?;
            let at = l.iter().position(|m| str_of(m, "id") == qid && !m["now"].is_string()).ok_or(GONE)?;
            let m = l[at].clone();
            let steer = goes_in(&c, id, &m);
            let l = list(&mut c, id).ok_or(GONE)?;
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
        let r = self.prompt_with(id, Some(qid), &mut || Some((text.clone(), files.clone())));
        if let Err(e) = r {
            let mut c = self.lock();
            held(&mut c, id, qid);
            self.save_index(&c);
            drop(c);
            self.queue_said(id);
            return Err(e);
        }
        ok()
    }
    /// one on its way in is taken back before the model has it, and waits as before. False: too late. `look`: only whether it could be
    pub(crate) fn queue_off(self: &Arc<Self>, id: &str, qid: &str, look: bool) -> bool {
        let (lid, maker, text) = {
            let c = self.lock();
            let Some(m) = c.index["chats"][id]["queue"].as_array().and_then(|l| l.iter().find(|m| str_of(m, "id") == qid && m["now"] == json!("in"))) else { return false };
            let Some((lid, l)) = c.by_sid.get(id).and_then(|l| c.lives.get(l).map(|x| (*l, x))) else { return false };
            (lid, l.card_id.as_deref().is_some_and(crate::claude::is_cli_card), str_of(m, "text").to_string())
        };
        if maker {
            let r = self.request(lid, "steer_off", json!({"qid": qid, "look": look}), 6000);
            if !r.is_ok_and(|r| r["data"]["ok"] == json!(true)) {
                return false;
            }
        } else if !look {
            // (Pi gives back all it has not taken in; the others go to it again)
            let Ok(r) = self.request(lid, "clear_queue", json!({}), 6000) else { return false };
            let l: Vec<String> = r["data"]["steering"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect();
            let others: Vec<String> = {
                let mut c = self.lock();
                let l: Vec<String> = list(&mut c, id).into_iter().flatten().filter(|m| m["now"] == json!("in") && str_of(m, "id") != qid && l.iter().any(|t| t.contains(str_of(m, "text")))).map(|m| str_of(m, "id").to_string()).collect();
                l.iter().for_each(|q| drop(held(&mut c, id, q)));
                l
            };
            others.iter().for_each(|q| drop(self.queue_now(id, q)));
            if !l.iter().any(|t| t.contains(&text)) {
                return false;
            }
        }
        if look {
            return true;
        }
        let mut c = self.lock();
        let ok = held(&mut c, id, qid);
        self.save_index(&c);
        drop(c);
        self.queue_said(id);
        ok
    }
    /// taken out of the queue: its words and files are given back, for the box or for nothing
    pub fn queue_take(self: &Arc<Self>, id: &str, qid: &str) -> Result<Value, String> {
        let m = {
            let mut c = self.lock();
            let busy = at_work(&c, id);
            let free = list(&mut c, id).is_some_and(|l| l.iter().any(|m| str_of(m, "id") == qid && !(busy && m["now"].is_string())));
            let m = if free { take(&mut c, id, Some(qid)) } else { None };
            let said = m.as_ref().and_then(|_| crate::aside::became(&mut c, id, qid, "off"));
            self.save_index(&c);
            drop(c);
            said.iter().for_each(|a| self.aside_say(id, a));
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
