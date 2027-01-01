// What the owner's phone asks of a chat beyond sending to it: the / commands (commands.rs), what fills its context (context.rs), and how max
// mode stands (maxmode.rs). The pages are lines of the phone's settings (phoneset.rs), so an app needs to know nothing about them.
//
// A command does on the phone what it does in the window. What needs this PC's own screen (chats of other programs, the restart into max
// mode) says so instead of doing half of it.
use crate::core::Shared;
use crate::phonefiles::Who;
use crate::phoneset::{head, act, card, gb_of, line, note, on, pick, sw, warn};
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::sync::Arc;

/// what the app opens itself; anything else that the window would open is done at the PC
const OPENS: [&str; 13] = ["weaves", "new", "model", "effort", "permissions", "context", "find", "plan", "delete", "search", "research", "look", "help"];
const AT_THE_PC: [&str; 3] = ["bring", "tour", "beside"];

impl Shared {
    fn folder_stays(&self, sid: Option<&str>, pid: Option<&str>) -> bool {
        sid.is_some_and(|s| self.phone_sid_locked(s)) || pid.is_some_and(|p| self.phone_open(p).is_err())
    }
    pub(crate) fn phone_commands(&self, sid: Option<&str>, pid: Option<&str>) -> Value {
        // the names of a folder that stays on this PC are its own
        let locked = self.folder_stays(sid, pid);
        let mut v = self.commands(sid, pid);
        if let Some(l) = v["list"].as_array_mut() {
            l.retain(|c| !AT_THE_PC.contains(&str_of(c, "name")) && !(locked && c["from"] == json!("project")));
        }
        v
    }
    /// {"send": words} goes to the model by the phone's next request; {"open"/"show"}: the app goes there; the rest is done, with "toast" to say so
    pub(crate) fn phone_command(self: &Arc<Self>, who: &Who, sid: Option<&str>, pid: Option<&str>, text: &str) -> Result<Value, String> {
        // (nor do the words of such a folder's command files go to the phone, when one is typed without having been offered)
        let of_folder = || crate::commands::read(text).is_some_and(|(n, _)| self.commands(sid, pid)["list"].as_array().is_some_and(|l| l.iter().any(|c| c["from"] == json!("project") && c["name"] == json!(n))));
        let r = if self.folder_stays(sid, pid) && of_folder() { Err("This command is part of a folder that stays on the PC. Use it there.".into()) } else if let (Some(id), true) = (sid, crate::commands::read(text).is_some_and(|(n, _)| matches!(n.as_str(), "usage" | "cost"))) {
            Ok(json!({"page": format!("usage:{}", id)}))
        } else {
            self.command(sid, pid, text)
        };
        self.phone_log(who.fp, "command", r.is_ok(), format!("{}{}", one_line(text, 80), r.as_ref().err().map(|e| format!(": {}", one_line(e, 120))).unwrap_or_default()));
        let v = r?;
        if v["page"].is_string() {
            return Ok(v);
        }
        if v["plain"] == json!(true) {
            return Ok(json!({"send": text}));
        }
        if v["send"].is_string() {
            return Ok(v);
        }
        if let Some(name) = v["go"].as_str() {
            let rest = str_of(&v, "rest").to_string();
            return match name {
                "btw" => self.aside(sid.unwrap_or(""), &rest, None).map(|_| json!({})),
                "compact" => {
                    let (me, id) = (self.clone(), sid.unwrap_or("").to_string());
                    if self.chat_busy(&id) {
                        return Err("It is at work. Compact this chat when the answer is there.".into());
                    }
                    // (it takes as long as an answer does: the chat says how it went)
                    std::thread::spawn(move || {
                        if let Err(e) = me.session_compact(&id, &rest) {
                            me.emit(json!({"t": "notice", "sid": id, "level": "warn", "text": format!("Older messages could not be summed up: {}", e)}));
                        }
                    });
                    Ok(json!({"toast": "Summing up older messages"}))
                }
                "context" if !rest.trim().is_empty() => match sid {
                    Some(id) => self.context_words(id, &rest).map(|v| json!({"toast": v["say"]})),
                    None => Err("Send a first message, then set how much this chat may hold.".into()),
                },
                "diff" if sid.is_some_and(|s| pid.is_none() && self.phone_sid_place(s).0.is_none()) => {
                    let sid = sid.unwrap_or("");
                    match self.point_marks(sid).as_array().and_then(|l| l.iter().rev().find(|c| c["files"].as_u64().is_some_and(|n| n > 0))) {
                        Some(c) => Ok(json!({"page": format!("changes:{}:{}", sid, c["at"])})),
                        None => Err("No answer in this chat has changed a file.".into()),
                    }
                }
                "folder" if !rest.trim().is_empty() && crate::termdesk::here() => match sid {
                    Some(id) => self.chat_move(id, &rest).map(|_| json!({"toast": "Moved to the other folder"})),
                    None => Err("Send a first message, then move this chat.".into()),
                },
                "folder" | "pr" if sid.is_some_and(|s| pid.is_none() && self.phone_sid_place(s).0.is_none()) => Ok(json!({"page": format!("folder:{}", sid.unwrap_or(""))})),
                "folder" if sid.is_none() && pid.is_none() => Err("This chat gets its folder with your first message.".into()),
                "rewind" => Ok(json!({"page": format!("back:{}", sid.unwrap_or(""))})),
                "max" => Ok(json!({"page": "max"})),
                "keys" => Ok(json!({"page": "keys"})),
                "notes" => Ok(json!({"page": "mind"})),
                "settings" => Ok(json!({"page": ""})),
                "voice" | "models" | "updates" | "news" | "jobs" | "schedule" | "hooks" | "connectors" | "screen" | "plugins" => Ok(json!({"page": name})),
                "phone" => Ok(json!({"page": "pcs"})),
                n if OPENS.contains(&n) => Ok(json!({"show": n, "rest": rest})),
                n => match (n, pid.map(String::from).or_else(|| sid.and_then(|s| self.phone_sid_place(s).0))) {
                    ("folder", Some(p)) => Ok(json!({"show": "diff", "pid": p})),
                    ("pr", Some(p)) => Ok(json!({"page": "p:git", "pid": p})),
                    ("project" | "board" | "team" | "timeline" | "diff", Some(p)) => Ok(json!({"show": n, "pid": p})),
                    ("memory" | "rules", Some(p)) => Ok(json!({"page": format!("p:{}", n), "pid": p})),
                    ("project" | "board" | "team" | "timeline" | "diff" | "pr" | "memory" | "rules", None) => Err("That belongs to a project, and this chat is in none.".into()),
                    _ => Err(format!("/{} is done at the PC.", n)),
                },
            };
        }
        let mut o = json!({"toast": v["say"]});
        if let Some(id) = v["open"].as_str().filter(|id| self.phone_sid_visible(id)) {
            o["sid"] = json!(id);
        }
        if v["copy"].is_string() {
            o["copy"] = v["copy"].clone();
        }
        // (a place on this PC is not for the phone)
        if v["file"].is_string() {
            o["toast"] = json!("Saved on the PC, in Downloads, Vabrik.");
        }
        Ok(o)
    }
    fn chat_busy(&self, id: &str) -> bool {
        let c = self.lock();
        c.by_sid.get(id).and_then(|l| c.lives.get(l)).is_some_and(|l| l.streaming)
    }
    /// what fills the context of a chat, and when room is made
    pub(crate) fn set_room(self: &Arc<Self>, sid: &str) -> Result<Value, String> {
        let v = self.context_view(sid)?;
        let (total, window) = (v["total"].as_u64().unwrap_or(0), v["window"].as_u64().unwrap_or(1).max(1));
        let part = |n: u64| format!("{}%", (n * 100 + window / 2) / window);
        let mut l = vec![line("In use", part(total), format!("{}{} of {} tokens", if v["known"] == json!(true) { "" } else { "about " }, group(total), group(window)))];
        l.extend(v["parts"].as_array().into_iter().flatten().map(|p| line(str_of(p, "name"), part(p["tokens"].as_u64().unwrap_or(0)), "")));
        l.push(line("Free", part(window.saturating_sub(total)), ""));
        let mut out = vec![card(l)];
        if v["can"] == json!(true) {
            let r = crate::context::Room::load(&self.cfg.state_dir);
            out.push(sw("auto", "Make room by itself", "Older messages are summed up before the context is full. For all chats.", r.auto));
            if r.auto {
                let o = crate::context::LEVELS.iter().map(|n| (json!(n), format!("at {}%", n), String::new())).collect();
                out.push(pick("at", "When", "", json!(r.at), o));
            }
            out.push(act("now", "Compact now"));
            if v["canCap"] == json!(true) {
                let full = v["full"].as_u64().unwrap_or(window);
                let mut o: Vec<(Value, String, String)> = vec![(json!(0), format!("All {}", crate::context::short_of(full)), String::new())];
                let mut l: Vec<u64> = v["steps"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
                l.extend(v["cap"].as_u64().filter(|n| !l.contains(n)));
                l.sort_unstable();
                o.extend(l.into_iter().rev().map(|n| (json!(n), crate::context::short_of(n), String::new())));
                out.push(pick("cap", "This chat holds at most", "For any other number write /context 150k in the chat.", json!(v["cap"].as_u64().unwrap_or(0)), o));
            }
        } else {
            out.push(note(format!("{} makes room by itself and takes no order about it.", crate::projects::provider_name(str_of(&v, "maker")))));
        }
        let row = self.chat_row(sid).unwrap_or_default();
        out.push(head("This chat"));
        out.extend(self.account_chat(sid));
        let now = str_of(&row, "style");
        let mut o: Vec<(Value, String, String)> = crate::toolbox::mind::STYLES.iter().map(|s| (json!(if s.2.is_empty() { "" } else { s.0 }), s.0.to_string(), s.1.to_string())).collect();
        if !now.is_empty() && !o.iter().any(|x| x.0 == json!(now)) {
            o.push((json!(now), if now == crate::toolbox::mind::STYLES[0].0 { "Usual here".into() } else { "Your own".into() }, now.into()));
        }
        out.push(pick("style", "Answers", "", json!(now), o));
        out.push(sw("nocode", "I don't write code", "On: this chat asks what you want, decides the technical part itself and shows no code.", row["nocode"] == json!(true)));
        out.push(sw("off", "Don't remember this chat", "Nothing from this chat is saved to memory, and the model does not see your notes.", row["offRecord"] == json!(true)));
        out.push(sw("aside", "Answer my messages at once", "On: the model answers what you write while it works, and goes on. Off: your message waits until it is done. For all chats.", v["aside"] == json!(true)));
        out.push(sw("suggest", "Suggest my next message", "A likely next message appears over the empty box. Nothing is sent by itself. Claude and Codex use a little of your plan for it. For all chats.", v["suggest"] == json!(true)));
        Ok(json!({"title": "Context", "items": out}))
    }
    /// how full the owner's subscriptions are, and what one chat used
    pub(crate) fn set_usage(self: &Arc<Self>, sid: &str) -> Value {
        let mut l = vec![];
        if !sid.is_empty() && self.phone_sid_visible(sid) {
            if let Ok(t) = self.chat_usage(sid) {
                l.push(note(t));
            }
        }
        let v = self.plans_now();
        for p in v["list"].as_array().into_iter().flatten() {
            l.push(head(str_of(p, "name")));
            let rows: Vec<Value> = p["rows"].as_array().into_iter().flatten().map(|r| {
                let n = r["used"].as_f64().unwrap_or(0.0);
                let mut x = line(str_of(r, "t"), format!("{} used", crate::plans::percent(n)), r["when"].as_str().map(|w| format!("Starts again {}", w)).unwrap_or_default());
                // (a bar below it, as on the PC)
                x["full"] = json!((n / 100.0).clamp(0.0, 1.0));
                x
            }).collect();
            if !rows.is_empty() {
                l.push(card(rows));
            }
            if let Some(w) = p["why"].as_str() {
                l.push(note(format!("The last look brought nothing: {}.", w)));
            }
        }
        let devin = self.devin_status()["state"] == json!("signed-in");
        if devin {
            l.push(head("Devin"));
            l.push(note(format!("{}.", crate::devin::NO_COUNT)));
        }
        if !devin && v["list"].as_array().is_none_or(|a| a.is_empty()) {
            l.push(note("Vabrik is not signed in to Claude, Gemini, Codex or Devin on this PC."));
        }
        json!({"title": "Usage", "items": l})
    }
    pub(crate) fn set_room_do(self: &Arc<Self>, who: &Who, sid: &str, key: &str, v: &Value) -> Result<Value, String> {
        let r = crate::context::Room::load(&self.cfg.state_dir);
        match key {
            "auto" => self.context_set(on(v)?, r.at).map(|_| Value::Null),
            "at" => self.context_set(r.auto, v.as_u64().filter(|n| crate::context::LEVELS.contains(&(*n as u32))).ok_or("That is not one of the steps.")? as u32).map(|_| Value::Null),
            "aside" => self.aside_set(on(v)?).map(|_| Value::Null),
            "suggest" => self.suggest_set(on(v)?).map(|_| Value::Null),
            "claude-account" => self.account_chat_do(sid, v),
            "style" => self.chat_style(sid, v.as_str().ok_or("That is not on this page any more.")?).map(|_| Value::Null),
            "nocode" => {
                self.nocode_chat(sid, on(v)?);
                Ok(Value::Null)
            }
            "off" => {
                self.chat_off_record(sid, on(v)?);
                Ok(Value::Null)
            }
            "cap" => self.context_cap(sid, v.as_u64().filter(|n| *n > 0)).map(|_| Value::Null),
            "now" => self.phone_command(who, Some(sid), None, "/compact").map(|v| json!({"say": v["toast"]})),
            _ => Err("That is not on this page any more.".into()),
        }
    }
    pub(crate) fn set_max(&self) -> Value {
        let p = crate::maxmode::Place::new(&self.cfg);
        let mut l = vec![];
        match p.record() {
            Some(r) => {
                let up = p.started_since(&r);
                let mut c = vec![line("Max mode", if up { "on" } else { "ready" }, if up { "Other programs stay off, so your models get the PC." } else { "Windows has not restarted yet." })];
                if let Some(a) = r.after.filter(|_| up) {
                    for (t, n, b) in [("Memory in use", a.0, r.before.0), ("Graphics card in use", a.1, r.before.1)] {
                        if n > 0 && b > 0 {
                            c.push(line(t, gb_of(n), format!("{} before", gb_of(b))));
                        }
                    }
                }
                l.push(card(c));
                l.push(act("back", "Back to normal at the next restart"));
                l.push(note("To restart now, press the flame in Vabrik at the PC. After a restart the PC waits for somebody to sign in, so a phone cannot do that part."));
            }
            None => {
                l.push(line("Max mode", "off", "Windows starts again with almost nothing beside Vabrik, so your models get the memory and the graphics card."));
                l.push(warn("It is turned on at the PC: after the restart somebody has to sign in there."));
            }
        }
        json!({"title": "Max mode", "items": l})
    }
    pub(crate) fn set_max_do(&self, key: &str) -> Result<Value, String> {
        match key {
            "back" => self.max_leave(false).map(|_| json!({"say": "Everything is switched back. It counts from the next restart."})),
            _ => Err("That is not on this page any more.".into()),
        }
    }
    /// the look as the devices get it, and whether the flame is lit
    pub(crate) fn phone_look(&self) -> Value {
        let mut v = crate::ui::look::saved(&self.cfg.state_dir);
        if v.is_object() || v.is_null() {
            v["max"] = json!(self.max_on());
        }
        v
    }
}
