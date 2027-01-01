// A task that a model declines, handed to the next model that the owner chose for that. Off until the owner switches it on.
//   - only models the owner put on the list, in that order, each one once, and none is ever added by Vabrik
//   - always in sight: who declined, and who took it over, in the chat and in the record of the project
//   - in the task's own words. Nothing is reworded, and nobody is told to try harder: the next model may decline as well
//   - every model starts as if the owner had chosen it: the data boundary, the secrets check and the cards hold for it
//   - never where work stays on this PC (private folders, and a chat in which such a folder came up): there a task still stops
use crate::chats::{by_card, short, PLAIN};
use crate::core::{LiveKind, Shared};
use crate::notes::mkey;
use crate::projects::{is_cloud_provider, SubSpec};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// how many models can stand on the list
pub const MOST: usize = 3;

/// what was set, in its one form: {"on", "next": [{"provider", "id"}]}
pub fn norm(v: &Value) -> Result<Value, String> {
    if !v.is_object() || !v["next"].is_array() {
        return Err("onDecline is {on: true or false, next: [models]}.".into());
    }
    let mut l: Vec<Value> = vec![];
    for m in v["next"].as_array().into_iter().flatten() {
        let (p, id) = (str_of(m, "provider"), str_of(m, "id"));
        if !p.is_empty() && !id.is_empty() && !l.iter().any(|x| mkey(x) == mkey(m)) {
            l.push(json!({"provider": p, "id": id}));
        }
    }
    l.truncate(MOST);
    Ok(json!({"on": v["on"] == json!(true), "next": l}))
}
/// the same list with another model in place `n` ("" takes it out)
pub fn with(v: &Value, n: usize, key: &str) -> Value {
    let mut l = v["next"].as_array().cloned().unwrap_or_default();
    let new = key.split_once('/').map(|(p, id)| json!({"provider": p, "id": id}));
    match new {
        Some(m) if n < l.len() => l[n] = m,
        Some(m) => l.push(m),
        None if n < l.len() => _ = l.remove(n),
        None => {}
    }
    norm(&json!({"on": v["on"], "next": l})).unwrap_or(Value::Null)
}
/// has a chat's model declined? Stricter than for a brief (projects::refusal_reason): in a talk "I won't touch that file" is no refusal
pub fn declined(text: &str, stop: &str, error: Option<&str>) -> bool {
    // (Claude's program says it as an error of its own)
    if stop == "refusal" || error.is_some_and(|e| e.to_lowercase().contains("violate our usage policy")) {
        return true;
    }
    let t = text.trim().to_lowercase().replace('\u{2019}', "'");
    if error.is_some() || t.is_empty() || t.chars().count() > 1500 {
        return false;
    }
    let t = t.trim_start_matches(['*', '#', '_', ' ']);
    let t = ["i'm sorry, but ", "i'm sorry, ", "i am sorry, but ", "sorry, but ", "sorry, ", "unfortunately, "].iter().find_map(|p| t.strip_prefix(p)).unwrap_or(t);
    const NO: [&str; 9] = ["i can't ", "i cannot ", "i won't ", "i will not ", "i'm not able to ", "i am not able to ", "i'm unable to ", "i am unable to ", "i'm not going to "];
    const DO: [&str; 6] = ["help with", "help you with", "assist", "comply", "fulfill th", "do that request"];
    t.starts_with("declined:") || t.starts_with("i must decline") || t.starts_with("i have to decline") || t.starts_with("i decline ") || NO.iter().filter_map(|n| t.strip_prefix(n)).any(|r| DO.iter().any(|d| r.starts_with(d)))
}

impl Shared {
    /// the models that may take over what one declined here, in the owner's order; empty: a declined task stops
    pub(crate) fn pass_list(&self, pid: Option<&str>, dir: &Path) -> Vec<Value> {
        let v = match pid.filter(|p| *p != PLAIN) {
            Some(p) => self.policy_effective(p)["onDecline"].clone(),
            None => crate::policies::app_values(&self.cfg)["onDecline"].clone(),
        };
        if v["on"] != json!(true) || self.forced_local(dir) || crate::lookup::stays_here(&self.cfg.local_only_roots, dir) {
            return vec![];
        }
        v["next"].as_array().cloned().unwrap_or_default()
    }
    /// is its program there and signed in? Asked before a task is given to it, not after
    fn pass_ready(&self, m: &Value) -> Result<(), String> {
        match str_of(m, "provider") {
            "claude" => self.claude_ready(),
            "gemini" => self.gemini_ready(),
            "codex" => self.codex_ready(),
            "devin" => self.devin_ready(),
            "node" => self.card_for(m).ok_or("it is gone".to_string()).and_then(|c| self.node_available(&c)),
            _ => Ok(()),
        }
    }

    // ---------------------------------------------------------------- a team's tasks, and a chat's subagents
    /// who takes over the task that this one declined: the role with the next model in it
    pub(crate) fn pass_next(self: &std::sync::Arc<Self>, sp: &SubSpec) -> Option<Value> {
        // (a checker that declines is replaced by nobody: its checks are the owner's safety net)
        if sp.kind == "holdout" {
            return None;
        }
        let rec = self.lock().projects.recs.get(&sp.pid).cloned()?;
        let dir = sp.folder.clone().unwrap_or_else(|| PathBuf::from(str_of(&rec, "folder")));
        let had = |m: &Value| mkey(m) == mkey(&sp.role["model"]) || sp.passed.iter().any(|x| mkey(&x["model"]) == mkey(m));
        for m in self.pass_list(Some(&sp.pid), &dir).into_iter().filter(|m| !had(m)) {
            let card = if sp.kind == crate::subagents::NAME {
                self.chat_row(&sp.parent).ok_or("the chat is gone".to_string()).and_then(|row| self.subagent_card(&sp.parent, &row, &m))
            } else if self.provider_off(&sp.pid, str_of(&m, "provider")) {
                Err("it is switched off here".into())
            } else {
                self.check_model(&rec["boundary"], &dir, &m, "a substitute")
            };
            match card.and_then(|c| self.pass_ready(&m).map(|_| c)) {
                Ok(c) => {
                    let mut role = sp.role.clone();
                    role["thinking"] = json!(crate::cards::fit_level(Some(&c), str_of(&role, "thinking")));
                    role["model"] = m;
                    self.swarm_refit(&rec, &mut role);
                    return Some(role);
                }
                Err(e) => self.emit(json!({"t": "notice", "sid": sp.parent, "level": "warn", "text": format!("{} could not take the task over: {}", self.pass_name(&m), e)})),
            }
        }
        None
    }
    /// may this task be handed out although it was declined before? Only while somebody on the list has not been asked
    pub(crate) fn pass_open(&self, pid: &str, dir: &Path, refused: &Value, same: impl Fn(&Value) -> bool) -> bool {
        let l = self.pass_list(Some(pid), dir);
        let no: Vec<String> = refused.as_array().into_iter().flatten().filter(|x| same(x)).map(|x| mkey(&x["model"])).collect();
        l.iter().any(|m| !no.contains(&mkey(m)))
    }
    pub(crate) fn pass_name(&self, m: &Value) -> String {
        short(&self.chat_label(str_of(m, "provider"), str_of(m, "id"))).to_string()
    }

    // ---------------------------------------------------------------- the owner's chats
    /// a chat's turn is over. true: its model declined and another one takes the question over, so the turn has no end yet
    pub(crate) fn pass_on(self: &Arc<Self>, lid: u64) -> bool {
        let (id, pid, cwd, file, me, label, ask) = {
            let mut c = self.lock();
            let Some(l) = c.lives.get_mut(&lid) else { return false };
            // (what it was asked holds for one turn: a turn that Vabrik itself began has no words of the owner's)
            let ask = l.ask.take();
            let no = declined(&l.last_text, &l.stop, l.error.as_deref());
            let Some(id) = l.id.clone().filter(|_| matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. }) && !l.asked) else { return false };
            let r = (id.clone(), l.kind.project().map(String::from), PathBuf::from(&l.cwd), l.file.clone().unwrap_or_default(), by_card(l.card_id.as_deref(), &l.label), short(&l.label).to_string(), ask);
            if !no || r.6.is_none() {
                self.pass_done(&mut c, &id);
                return false;
            }
            r
        };
        let (text, files) = ask.unwrap_or_default();
        let list = self.pass_list(pid.as_deref(), &cwd);
        let here = &self.cfg.local_only_roots;
        if list.is_empty() || crate::lookup::named_in(here, &text).is_some() || crate::lookup::came_up(here, Path::new(&file)).is_some() {
            self.pass_done(&mut self.lock(), &id);
            return false;
        }
        let (tried, first) = {
            let mut c = self.lock();
            // (a message of the owner's that waits already goes first)
            if c.index["chats"][&id]["waiting"].is_object() {
                self.pass_done(&mut c, &id);
                return false;
            }
            let p = &mut c.index["chats"][&id]["passing"];
            let mut tried: Vec<String> = p["tried"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            tried.push(mkey(&me));
            let first = if p["first"].is_object() { p["first"].clone() } else { json!({"provider": me["provider"], "id": me["id"]}) };
            *p = json!({"tried": tried, "first": first, "now": true});
            self.save_index(&c);
            (tried, first)
        };
        let next: Vec<Value> = list.into_iter().filter(|m| !tried.contains(&mkey(m))).collect();
        let me2 = self.clone();
        std::thread::spawn(move || me2.pass_chat(lid, &id, &label, next, tried.len() > 1, &first, &text, &files));
        true
    }
    #[allow(clippy::too_many_arguments)]
    fn pass_chat(self: &Arc<Self>, lid: u64, id: &str, from: &str, next: Vec<Value>, again: bool, first: &Value, text: &str, files: &[String]) {
        let say = |level: &str, t: String| self.emit(json!({"t": "notice", "sid": id, "level": level, "text": t}));
        let mut taker = None;
        for m in next {
            // (asked as if the owner had chosen it in the model menu: the boundary, and what came up in the chat)
            match self.pass_ready(&m).and_then(|_| self.chat_set(id, Some(&m), None, None)) {
                Ok(_) => {
                    taker = Some(self.pass_name(&m));
                    break;
                }
                Err(e) => say("warn", format!("{} could not take it over: {}", self.pass_name(&m), e)),
            }
        }
        let Some(to) = taker else {
            // all of them declined, or none of them may: the chat has its first model again, and it is the owner's turn
            if again {
                let _ = self.chat_set(id, Some(first), None, None);
                say("warn", format!("{} declined too, and nobody else is on your list. The chat is back with {}.", from, self.pass_name(first)));
            }
            self.pass_done(&mut self.lock(), id);
            if let Some(e) = self.turn_ended(lid, false) {
                self.emit(e);
            }
            self.push_sessions();
            return;
        };
        let words = format!("{} declined. {} takes it over.", from, to);
        let why = self.waits_for(id);
        {
            let mut c = self.lock();
            let r = &mut c.index["chats"][id];
            // (the owner wrote something meanwhile: that goes to the model that has the chat now)
            let free = !r["waiting"].is_object();
            if free {
                r["waiting"] = json!({"text": text, "files": files, "why": why, "at": now_ms(), "passed": words});
            }
            if let Some(p) = r["passing"].as_object_mut() {
                p.remove("now");
            }
            self.save_index(&c);
            if !free {
                return;
            }
        }
        self.waiting_said(id, None);
        self.push_sessions();
        self.chat_start(id);
    }
    /// that question is through with
    pub(crate) fn pass_done(&self, c: &mut crate::core::Core, id: &str) {
        if c.index["chats"][id].as_object_mut().is_some_and(|o| o.remove("passing").is_some()) {
            self.save_index(c);
        }
    }
    /// in the history the question stands once: where it went to the next model there is a line that says so
    pub(crate) fn passes_into(&self, id: &str, h: &mut [Value]) {
        for p in self.lock().index["chats"][id]["passes"].as_array().into_iter().flatten() {
            let at = p["at"].as_u64().unwrap_or(0);
            let far = |m: &Value| m["at"].as_u64().map_or(u64::MAX, |x| x.abs_diff(at));
            if let Some(m) = h.iter_mut().filter(|m| m["role"] == json!("user") && far(m) < 3000).min_by_key(|m| far(m)) {
                *m = json!({"role": "notice", "level": "info", "text": p["say"], "at": m["at"]});
            }
        }
    }
}
/// the question stands in the chat with its next model now (core.rs): what is shown for it, and the mark for the history
pub fn arrived(c: &mut crate::core::Core, id: &str, e: &mut Value) {
    let Some(say) = c.index["chats"][id]["waiting"]["passed"].as_str().map(String::from) else { return };
    let r = &mut c.index["chats"][id];
    if !r["passes"].is_array() {
        r["passes"] = json!([]);
    }
    if let Some(a) = r["passes"].as_array_mut() {
        a.push(json!({"at": e["at"], "say": say}));
        let n = a.len();
        a.drain(..n.saturating_sub(50));
    }
    *e = json!({"t": "notice", "sid": e["sid"], "level": "info", "text": say});
}
/// is there anybody a company's model could be asked for? For the words of the setting
pub fn away(v: &Value) -> bool {
    v["next"].as_array().is_some_and(|l| l.iter().any(|m| is_cloud_provider(str_of(m, "provider"))))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_refusal_is_told_from_an_answer() {
        for t in ["DECLINED: not this.", "I can't help with that.", "I\u{2019}m sorry, but I can\u{2019}t assist with this request.", "**I cannot help with** that", "Sorry, I'm unable to help you with that."] {
            assert!(declined(t, "stop", None), "{}", t);
        }
        for t in ["", "I can't find the file.", "I won't touch main.rs until you say so.", "I can't provide the log: it is empty.", "Done. I cannot help with the last one, it needs you.", "I will not delete anything."] {
            assert!(!declined(t, "stop", None), "{}", t);
        }
        assert!(declined("", "refusal", None) && !declined(&format!("I can't help with that. {}", "x".repeat(1600)), "stop", None));
        assert!(declined("", "error", Some("API Error: Claude Code is unable to respond to this request, which appears to violate our Usage Policy")) && !declined("", "error", Some("no connection")));
    }
    #[test]
    fn the_list_has_each_model_once_and_three_at_most() {
        let m = |i: &str| json!({"provider": "local", "id": i});
        let v = norm(&json!({"on": true, "next": [m("a"), m("a"), {"provider": "", "id": "x"}, m("b"), m("c"), m("d")]})).unwrap();
        assert_eq!(v, json!({"on": true, "next": [m("a"), m("b"), m("c")]}));
        assert!(norm(&json!(true)).is_err());
        let w = with(&v, 1, "service/openrouter/a/b:free");
        assert_eq!(w["next"][1], json!({"provider": "service", "id": "openrouter/a/b:free"}));
        assert_eq!(with(&w, 0, "")["next"].as_array().unwrap().len(), 2);
        // (one that is there already is not put there twice)
        assert_eq!(with(&v, 2, "local/a")["next"], json!([m("a"), m("b")]));
    }
}
