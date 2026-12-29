// Who speaks and what is said. Only the role the owner is talking to speaks: the session the voice is attached to (the
// architect's chat, or a plain session's single agent). Sub-agents and other roles never speak. Approval cards are
// announced in one short line ("A card is waiting: the coder wants to run cargo test.") and never answered by voice.
use super::text::Splitter;
use crate::util::str_of;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// the announcement of a card has a number of its own from here on, so that it can be taken back once the card is answered
pub const CARD: u64 = 1 << 63;

#[derive(Debug, Clone, PartialEq)]
pub enum Say {
    /// a sentence of reply `id` (index `idx` in that reply)
    Sentence { id: u64, idx: usize, text: String },
    /// a card announcement (also a sentence of its own, id 0)
    Announce(String),
    /// the same for a card that waits (`id` from CARD on)
    Card { id: u64, text: String },
    /// that card is answered, or nobody asks any more: its announcement is not to be heard
    Forget(u64),
}

#[derive(Default)]
pub struct Router {
    /// the session the owner talks to
    pub target: Option<String>,
    pub reply_id: u64,
    split: Splitter,
    in_reply: bool,
    idx: usize,
    announced: HashMap<String, u64>,
    /// the voice may answer a card, so what is said about one ends with how
    pub cards: bool,
    /// cards waiting for the owner in the voice's session or its sub-agents
    pub waiting: HashSet<String>,
}

impl Router {
    pub fn attach(&mut self, sid: Option<String>) {
        if self.target != sid {
            self.target = sid;
            self.in_reply = false;
            self.split = Splitter::default();
            self.waiting.clear();
        }
    }

    /// one backend event; `roles` maps the sub-agent sessions of the voice's project to their role names
    pub fn on_event(&mut self, ev: &Value, roles: &HashMap<String, String>) -> Vec<Say> {
        let Some(target) = self.target.clone() else { return vec![] };
        let sid = str_of(ev, "sid");
        let t = str_of(ev, "t");
        let mine = sid == target;
        let sub_role = roles.get(sid).cloned();
        let mut out = vec![];
        match t {
            "approval" if mine || sub_role.is_some() => {
                let req = str_of(ev, "reqId").to_string();
                self.waiting.insert(req.clone());
                let n = CARD + self.announced.len() as u64;
                if !self.announced.contains_key(&req) {
                    self.announced.insert(req, n);
                    let who = match &sub_role {
                        Some(r) => format!("the {}", r),
                        None => "the agent".to_string(),
                    };
                    // (a question with its choices: any words are an answer to it, question.rs)
                    if tool_is_question(ev) {
                        let l: Vec<&str> = ev["input"]["choices"].as_array().into_iter().flatten().map(|c| str_of(c, "label")).collect();
                        let (last, first) = l.split_last().unwrap_or((&"", &[]));
                        out.push(Say::Card { id: n, text: format!("A question for you: {} {} or {}?", str_of(&ev["input"], "question"), first.join(", "), last) });
                        return out;
                    }
                    out.push(Say::Card { id: n, text: format!("A card is waiting: {} wants to {}.{}", who, card_action(ev), if self.cards { super::cards::ending(ev) } else { "" }) });
                }
            }
            "approval_done" => {
                let req = str_of(ev, "reqId");
                self.waiting.remove(req);
                out.extend(self.announced.get(req).map(|n| Say::Forget(*n)));
            }
            _ if !mine => {}
            "msg_start" => self.start_reply(),
            "delta" if str_of(ev, "kind") == "text" => {
                if !self.in_reply {
                    self.start_reply();
                }
                let d = str_of(ev, "delta").to_string();
                for s in self.split.push(&d) {
                    out.push(self.sentence(s));
                }
            }
            "msg_end" | "working" => {
                if self.in_reply && (t == "msg_end" || ev["on"] == serde_json::json!(false)) {
                    for s in self.split.finish() {
                        out.push(self.sentence(s));
                    }
                    self.in_reply = false;
                }
            }
            _ => {}
        }
        out
    }

    fn start_reply(&mut self) {
        // a model turn after a tool call continues the same spoken reply only if nothing was said yet
        self.reply_id += 1;
        self.split = Splitter::default();
        self.in_reply = true;
        self.idx = 0;
    }

    fn sentence(&mut self, text: String) -> Say {
        let s = Say::Sentence { id: self.reply_id, idx: self.idx, text };
        self.idx += 1;
        s
    }

    /// "more": the rest of the last reply
    pub fn more(&mut self) -> Vec<Say> {
        let v = self.split.more();
        v.into_iter().map(|t| self.sentence(t)).collect()
    }

    pub fn card_waiting(&self) -> bool {
        !self.waiting.is_empty()
    }
}

/// "run cargo test", "write notes.txt", "edit src/main.rs"
fn tool_is_question(ev: &Value) -> bool {
    str_of(ev, "tool") == crate::question::NAME
}
pub fn card_action(ev: &Value) -> String {
    let tool = str_of(ev, "tool").to_lowercase();
    let input = &ev["input"];
    let file = |k: &str| -> String {
        let p = str_of(input, k);
        p.rsplit(['\\', '/']).next().unwrap_or(p).to_string()
    };
    match tool.as_str() {
        "bash" | "powershell" | "shell" => {
            let c = str_of(input, "command");
            let words: Vec<&str> = c.split_whitespace().take(6).collect();
            let more = if c.split_whitespace().nth(6).is_some() { ", and more" } else { "" };
            if words.is_empty() { "run a command".into() } else { format!("run {}{}", words.join(" "), more) }
        }
        "write" => format!("write {}", file("path")),
        "edit" => format!("edit {}", file("path")),
        "read" => format!("read {}", file("path")),
        "" => "do something that needs your click".into(),
        t => format!("use {}", t.replace('_', " ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_the_target_speaks_and_cards_are_announced() {
        let mut r = Router::default();
        r.attach(Some("s1".into()));
        let mut roles = HashMap::new();
        roles.insert("sub1".to_string(), "coder".to_string());
        assert!(r.on_event(&json!({"t":"delta","sid":"sub1","kind":"text","delta":"I am the coder. Hello there."}), &roles).is_empty());
        let v = r.on_event(&json!({"t":"delta","sid":"s1","kind":"text","delta":"Hello owner, all good. More"}), &roles);
        assert_eq!(v, vec![Say::Sentence { id: 1, idx: 0, text: "Hello owner, all good.".into() }]);
        let v = r.on_event(&json!({"t":"msg_end","sid":"s1"}), &roles);
        assert_eq!(v, vec![Say::Sentence { id: 1, idx: 1, text: "More".into() }]);
        let v = r.on_event(&json!({"t":"approval","sid":"sub1","reqId":"r1","tool":"bash","input":{"command":"cargo test --release"}}), &roles);
        let n = CARD;
        assert_eq!(v, vec![Say::Card { id: n, text: "A card is waiting: the coder wants to run cargo test --release.".into() }]);
        assert!(r.card_waiting());
        // the answer takes back the line of that card, and of no other one
        let two = r.on_event(&json!({"t":"approval","sid":"s1","reqId":"r2","tool":"write","input":{"path":"a.txt"}}), &roles);
        assert_eq!(two, vec![Say::Card { id: n + 1, text: "A card is waiting: the agent wants to write a.txt.".into() }]);
        assert_eq!(r.on_event(&json!({"t":"approval_done","sid":"sub1","reqId":"r1","allow":true}), &roles), vec![Say::Forget(n)]);
        assert!(r.card_waiting());
        assert_eq!(r.on_event(&json!({"t":"approval_done","sid":"s1","reqId":"r2","allow":false}), &roles), vec![Say::Forget(n + 1)]);
        assert!(!r.card_waiting());
        assert!(r.on_event(&json!({"t":"approval_done","sid":"s1","reqId":"never seen","allow":true}), &roles).is_empty());
    }
}
