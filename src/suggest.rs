// A likely next message, in grey in the empty box; Tab puts it there (and elsewhere the approach I like best).
//   Claude     its own program does it (`--prompt-suggestions`), right after the answer
//   the others the model of this PC that is loaded anyway, else for Codex its own model at low effort. Where neither can, nothing stands there:
//              no model is loaded for this, and a service that is paid by the word is never asked by itself
// It is made only when somebody has the chat open with an empty box, and only from the last words of the chat. It is never sent by itself,
// and never begins with a sign that makes a command of it (docs/SECURITY.md rule 25).
use crate::core::{LiveKind, Shared};
use crate::util::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MOST: usize = 140;
const HOW: &str = "You guess what a person types next in their chat with an assistant. Answer with that one message and nothing else: what THEY would write, in their language and their way of writing, at most 12 words, no quotes, no explanation. It follows from the last answer: they take up an offer or a question in it, ask for the next step, or have the result checked. If nothing is likely, answer: NONE";

#[derive(Default, Clone)]
struct One {
    /// Claude's own program was told to say one with this answer
    native: bool,
    /// the answer is there, so one may be asked for
    open: bool,
    busy: bool,
    over: bool,
    text: Option<String>,
}
fn all<R>(f: impl FnOnce(&mut HashMap<String, One>) -> R) -> R {
    static M: Mutex<Option<HashMap<String, One>>> = Mutex::new(None);
    f(M.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new))
}
/// the owner's switch, in state\context.json beside the one for side answers
pub fn wanted(cfg: &Config) -> bool {
    read_json(&crate::context::Room::file(&cfg.state_dir)).unwrap_or(Value::Null)["suggest"].as_bool().unwrap_or(!cfg.test_mode)
}
/// what a model gave, as a message of the owner's; None: it is none
fn tidy(t: &str, before: &str) -> Option<String> {
    let l = t.lines().map(str::trim).find(|l| !l.is_empty())?;
    let l = l.trim_start_matches("- ").trim_matches(['"', '\u{201C}', '\u{201D}', '`', '*']).trim();
    let none = l.trim_matches(['.', '(', ')', '[', ']']).eq_ignore_ascii_case("none");
    // (what begins with a sign is a command: a model writes none for the owner)
    let sign = l.starts_with(['/', '!', '#', '$', '@']);
    let bad = l.chars().any(|c| c.is_control()) || l.chars().count() > MOST || l.chars().count() < 2;
    (!none && !sign && !bad && !l.eq_ignore_ascii_case(before.trim())).then(|| l.to_string())
}
/// the last words of the chat: what the owner asked, and how the answer ends
fn last_words(msgs: &[Value]) -> (String, String) {
    let (mut said, mut asked): (String, Vec<String>) = Default::default();
    for m in msgs.iter().rev() {
        let m = if m["message"].is_object() { &m["message"] } else { m };
        let t = text_of(&m["content"]);
        match str_of(m, "role") {
            "assistant" if asked.is_empty() && said.is_empty() => said = crate::core::tail_chars(t.trim(), 2400),
            "user" if !t.trim().is_empty() => asked.push(crate::shorts::bare(&t).0.chars().take(700).collect()),
            _ => {}
        }
        if asked.len() == 2 {
            break;
        }
    }
    let now = asked.first().cloned().unwrap_or_default();
    asked.reverse();
    let who = if asked.is_empty() || said.is_empty() { String::new() } else { format!("# What the person wrote, oldest first\n\n{}\n\n# How the assistant's answer ends\n\n{}\n\n# The person's next message", asked.join("\n\n"), said) };
    (who, now)
}

impl Shared {
    pub fn suggest_set(&self, on: bool) -> Result<Value, String> {
        self.context_put(|v| v["suggest"] = json!(on))?;
        if !on {
            all(|m| m.clear());
        }
        Ok(json!({"suggest": on}))
    }
    /// does the Claude program on this PC know the option? Asked once per version of it: an unknown option would end every answer
    fn suggest_claude(&self) -> bool {
        let exe = self.cfg.claude_now();
        let Ok(m) = std::fs::metadata(&exe) else { return false };
        let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
        let key = format!("{} {} {}", exe.display(), m.len(), at);
        let f = self.cfg.state_dir.join("suggest.json");
        if let Some(v) = read_json(&f).filter(|v| v["of"] == json!(key)) {
            return v["can"] == json!(true);
        }
        // (it takes a second: this answer goes without, the next one has it)
        let cfg = self.cfg.clone();
        std::thread::spawn(move || {
            if let Some(can) = crate::claude::knows(&cfg, "--prompt-suggestions") {
                let _ = write_json(&f, &json!({"of": key, "can": can}));
            }
        });
        false
    }
    /// a message goes: what was suggested is over. True: Claude's program is to say one with its answer
    pub(crate) fn suggest_sent(&self, sid: &str, provider: &str, kind: &LiveKind) -> bool {
        let native = provider == "claude" && matches!(kind, LiveKind::Plain | LiveKind::Orch { .. }) && wanted(&self.cfg) && self.suggest_claude();
        all(|m| if native { _ = m.insert(sid.into(), One { native, ..Default::default() }) } else { _ = m.remove(sid) });
        native
    }
    /// the answer is there, whole
    pub(crate) fn suggest_open(&self, sid: &str) {
        if wanted(&self.cfg) {
            all(|m| m.entry(sid.into()).or_default().open = true);
        }
    }
    pub(crate) fn suggest_drop(&self, sid: &str) {
        all(|m| m.remove(sid));
    }
    /// one came (or, None, there is none)
    pub(crate) fn suggest_got(&self, sid: &str, t: Option<&str>, native: bool) {
        let before = all(|m| m.contains_key(sid)).then(|| self.suggest_words(sid).1).unwrap_or_default();
        let t = t.and_then(|t| tidy(t, &before));
        let said = all(|m| {
            let one = m.get_mut(sid)?;
            if one.text.is_some() || native && !one.native {
                return None;
            }
            // (Claude had none: another may still have one)
            if native {
                one.native = false;
            }
            one.over |= !native || t.is_some();
            one.text = t.clone();
            t
        });
        if let Some(t) = said {
            self.emit(json!({"t": "suggest", "sid": sid, "text": t}));
        }
    }
    fn suggest_words(&self, sid: &str) -> (String, String) {
        let row = self.chat_row(sid).unwrap_or(Value::Null);
        last_words(&crate::chats::file_msgs(std::path::Path::new(str_of(&row, "file"))))
    }
    /// somebody has this chat open with an empty box. Gives the message, or nothing yet: then an event "suggest" brings it, if one comes
    pub fn suggest(self: &Arc<Self>, sid: &str) -> Value {
        if !wanted(&self.cfg) {
            return Value::Null;
        }
        let (text, go) = all(|m| match m.get_mut(sid) {
            Some(o) if o.text.is_some() => (o.text.clone(), false),
            Some(o) if o.open && !o.busy && !o.over => {
                o.busy = true;
                (None, true)
            }
            _ => (None, false),
        });
        if go {
            let (me, id) = (self.clone(), sid.to_string());
            std::thread::spawn(move || {
                for _ in 0..60 {
                    if !all(|m| m.get(&id).is_some_and(|o| o.native && o.text.is_none())) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                if all(|m| m.get(&id).is_some_and(|o| o.text.is_none() && !o.over)) {
                    let t = me.suggest_make(&id);
                    me.suggest_got(&id, t.as_deref(), false);
                }
            });
        }
        json!({"text": text})
    }
    fn suggest_make(self: &Arc<Self>, sid: &str) -> Option<String> {
        let (lid, card, far) = {
            let c = self.lock();
            let lid = *c.by_sid.get(sid)?;
            let l = c.lives.get(&lid)?;
            (lid, l.card_id.clone().unwrap_or_default(), l.remote.is_some())
        };
        let (text, _) = self.suggest_words(sid);
        if text.is_empty() || far {
            return None;
        }
        // a model of this PC that is loaded and has nothing else to do. It costs nothing, and nothing leaves the PC
        let own = self.local_card(&card).filter(|k| !crate::pictures::draws(k));
        let here = {
            let c = self.lock();
            let idle = !c.lives.values().any(|l| l.streaming && crate::chats::provider(l.card_id.as_deref()) == "local");
            (idle && c.running() && c.model.phase == "ready").then(|| c.model.card_id.clone()).flatten()
        };
        let k = own.filter(|k| k["kind"] == json!("endpoint") || here.as_deref() == Some(str_of(k, "id"))).or_else(|| here.and_then(|id| self.local_card(&id)).filter(|k| !crate::pictures::draws(k)));
        if let Some(k) = k {
            let (base, model) = crate::aside::server_of(&k);
            return crate::aside::ask_server(&base, &model, HOW, &text, 40, Duration::from_secs(45)).ok();
        }
        if crate::chats::provider(Some(&card)) != "codex" {
            return None;
        }
        let r = self.request(lid, "aside", json!({"system": HOW, "text": text}), 60_000).ok()?;
        r["data"]["text"].as_str().map(String::from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_suggestion_is_one_short_message_and_never_a_command() {
        let ok = |t: &str| tidy(t, "Fix the bug");
        assert_eq!(ok("\"Run the tests again\"\nBecause they..."), Some("Run the tests again".into()));
        assert_eq!(ok("\n- Yes, do that\n"), Some("Yes, do that".into()));
        for t in ["", "NONE", "none.", "(NONE)", "fix the bug", "!rm -rf .", "/delete", "# note", "$skill", "@file", "x", &"long ".repeat(40)] {
            assert_eq!(ok(t), None, "{}", t);
        }
    }
    #[test]
    fn it_is_made_from_the_end_of_the_chat() {
        let m = |r: &str, t: &str| json!({"type": "message", "message": {"role": r, "content": [{"type": "text", "text": t}]}});
        let (t, now) = last_words(&[m("user", "FIRST"), m("assistant", "a1"), m("user", "SECOND"), m("assistant", "a2"), m("user", "THIRD"), m("assistant", "Done. Shall I also write the test?")]);
        assert!(t.contains("SECOND\n\nTHIRD") && t.contains("Shall I also") && !t.contains("FIRST") && !t.contains("a2"), "{}", t);
        assert_eq!(now, "THIRD");
        assert_eq!(last_words(&[m("user", "only asked")]).0, "");
    }
}
