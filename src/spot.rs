// From a dot of the timeline to the place in the chat where it happened: the command, the test, the card, the verdict. The window
// (ui/tlview.rs) and a phone (phonechats.rs) ask with the number of the event; both get the chat, and the piece of it that is meant.
// A tool's own number says which call it was. What has none (a test that ran, a sign-off, a send) is found by its time.
use crate::core::Shared;
use crate::util::*;
use serde_json::{Value, json};
use std::sync::Arc;

/// the place in a chat's history: which entry, and which block of an answer. `ev`: a line of the timeline
pub(crate) fn place(h: &[Value], ev: &Value) -> Option<(usize, Option<usize>)> {
    let blocks = |e: &Value| e["blocks"].as_array().cloned().unwrap_or_default();
    let tool = str_of(&ev["d"], "toolId");
    if !tool.is_empty() {
        let at = h.iter().enumerate().rev().find_map(|(i, e)| blocks(e).iter().position(|b| str_of(b, "id") == tool).map(|k| (i, Some(k))));
        if at.is_some() {
            return at;
        }
    }
    let t = ev["at"].as_u64()?;
    let said = |e: &Value| matches!(str_of(e, "role"), "user" | "assistant");
    // (the time of an answer is when it began: what it did comes after that)
    let i = h.iter().rposition(|e| said(e) && e["at"].as_u64().is_some_and(|a| a <= t)).or_else(|| h.iter().position(said))?;
    let l = blocks(&h[i]);
    let last = |kind: &str| l.iter().rposition(|b| str_of(b, "type") == kind && (kind != "text" || !str_of(b, "text").trim().is_empty()));
    let k = match str_of(ev, "k") {
        "verdict" => last("text").or(last("toolCall")),
        _ => last("toolCall").or(last("text")),
    };
    Some((i, k))
}

/// what the dot was, in a few words. `queue`: the merge queue did it, with the work of this chat
fn words(ev: &Value, queue: bool) -> &'static str {
    match (str_of(ev, "k"), queue) {
        ("pass", true) => "This work was tested: it passed",
        ("fail", true) => "This work was sent back after its tests",
        ("merge", _) => "This work went into the folder",
        ("pass", _) => "The tests passed here",
        ("fail", _) => "The tests failed here",
        ("verdict", _) if ev["d"]["verdict"] == json!("REJECT") => "It was sent back here",
        ("verdict", _) => "It was approved here",
        ("ask", _) if ev["d"]["tool"] == json!("ask_owner") => "You answered this",
        ("ask", _) => "You allowed this",
        ("auto", _) if ev["d"]["account"].is_string() => "Another account went on here",
        ("auto", _) => "This ran without asking you",
        ("deny", _) => "This was not allowed",
        ("send", _) if ev["d"]["blocked"] == json!(true) => "This was stopped and did not go out",
        ("send", _) => "This went to its maker",
        ("sign", _) => "It was signed off here",
        _ => "",
    }
}

impl Shared {
    fn tl_event(&self, pid: &str, n: u64) -> Result<Value, String> {
        self.tl_read(pid)?["events"].as_array().and_then(|l| l.iter().rev().find(|e| e["n"].as_u64() == Some(n)).cloned()).ok_or("That is not in the timeline any more.".into())
    }
    /// the chat an event belongs to: {sid, sub (of a role's work), k (what it was), say}
    pub(crate) fn spot_chat(&self, pid: &str, n: u64) -> Result<Value, String> {
        let ev = self.tl_event(pid, n)?;
        let sub = Some(str_of(&ev, "sub")).filter(|s| s.starts_with("sub-"));
        let sid = match sub {
            Some(s) => str_of(&self.find_sub(s).map_err(|_| crate::chats::GONE)?.1, "sid").to_string(),
            None => str_of(&ev, "run").to_string(),
        };
        if sid.is_empty() || sub.is_none() && self.chat_row(&sid).is_none() && !self.lock().by_sid.contains_key(&sid) {
            return Err(crate::chats::GONE.into());
        }
        Ok(json!({"sid": sid, "sub": sub, "n": n, "k": ev["k"], "say": words(&ev, str_of(&ev, "r") == "merge queue")}))
    }
    /// ... and where in it, for the window: `ord` counts the messages of the owner and the model, `tool` is the number of a call
    pub fn spot(self: &Arc<Self>, pid: &str, n: u64) -> Result<Value, String> {
        let mut v = self.spot_chat(pid, n)?;
        let h = match v["sub"].as_str() {
            Some(s) => self.sub_open(s)?,
            None => self.chat_history(str_of(&v, "sid"))?,
        };
        let h = h["history"].as_array().cloned().unwrap_or_default();
        if let Some((i, k)) = place(&h, &self.tl_event(pid, n)?) {
            let b = k.map(|k| h[i]["blocks"][k].clone()).unwrap_or_default();
            v["ord"] = json!(h[..i].iter().filter(|e| matches!(str_of(e, "role"), "user" | "assistant")).count());
            v["tool"] = if b["type"] == json!("toolCall") { b["id"].clone() } else { Value::Null };
        }
        Ok(v)
    }
    /// ... for a phone: the entry, and the block, in the history it gets
    pub(crate) fn spot_in(&self, h: &[Value], at: &Value) -> Option<(usize, Option<usize>)> {
        place(h, &self.tl_event(str_of(at, "pid"), at["n"].as_u64()?).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_dot_finds_its_place_by_its_number_or_by_its_time() {
        let call = |id: &str| json!({"type": "toolCall", "id": id, "name": "bash", "args": {}});
        let text = |t: &str| json!({"type": "text", "text": t});
        let h = [
            json!({"role": "user", "text": "Go", "at": 1000}),
            json!({"role": "assistant", "at": 1100, "blocks": [text("First"), call("a"), call("b")]}),
            json!({"role": "toolResult", "id": "a", "text": "ok"}),
            json!({"role": "notice", "text": "x"}),
            json!({"role": "assistant", "at": 2000, "blocks": [text("Then"), call("c")]}),
            json!({"role": "assistant", "at": 3000, "blocks": [{"type": "thinking", "text": "hm"}, text("VERDICT: APPROVE"), text(" ")]}),
        ];
        let ev = |k: &str, at: u64, d: Value| json!({"k": k, "at": at, "d": d});
        for (e, want) in [
            (ev("tool", 1150, json!({"toolId": "a"})), Some((1, Some(1)))),
            (ev("auto", 1150, json!({"toolId": "b"})), Some((1, Some(2)))),
            // a test ran: the call that was at work then
            (ev("pass", 2500, json!({"exit": 0})), Some((4, Some(1)))),
            (ev("fail", 1900, Value::Null), Some((1, Some(2)))),
            (ev("verdict", 3500, json!({"verdict": "APPROVE"})), Some((5, Some(1)))),
            // a call that is not in the chat any more: by its time
            (ev("tool", 2100, json!({"toolId": "gone"})), Some((4, Some(1)))),
            (ev("send", 1010, Value::Null), Some((0, None))),
            // before everything that is there
            (ev("send", 5, Value::Null), Some((0, None))),
        ] {
            assert_eq!(place(&h, &e), want, "{}", e);
        }
        assert_eq!(place(&[], &ev("tool", 5, Value::Null)), None);
        assert_eq!(words(&ev("send", 5, json!({"blocked": true})), false), "This was stopped and did not go out");
        assert_eq!(words(&ev("ask", 5, json!({"tool": "ask_owner"})), false), "You answered this");
        assert!(["pass", "fail", "merge", "verdict", "ask", "auto", "deny", "send", "sign"].iter().all(|k| !words(&ev(k, 1, Value::Null), false).is_empty()) && words(&ev("tool", 1, Value::Null), false).is_empty());
    }
}
