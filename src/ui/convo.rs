// Conversation state per session (items with stable ids), event application, history load and rendering.
use super::markdown::{hl_job, md};
use super::theme::*;
use crate::search::lower_keep;
use crate::util::{js_string, str_of};
use eframe::egui::{self, collapsing_header::CollapsingState, Align, Color32, Frame, Id, RichText, Sense, Stroke, Ui};
use vabrik_phone::flow::{Flow, so_far};
use vabrik_phone::steps::{self, Did};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

pub const STEER: &str = "Your last reply was stopped before it finished";

#[derive(Clone, Default)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub args: Value,
    pub result: Option<String>,
    pub is_error: bool,
    pub done: bool,
    pub started: bool,
    pub waiting: bool,
    pub denied: bool,
    /// where it stands ("step 3 of 8"), of a tool that says so
    pub now: String,
    /// a page it made: {id, title, n, kind}
    pub page: Value,
    /// pictures it looked at (seen.rs)
    pub pics: Vec<Value>,
}

#[derive(Clone)]
pub enum Part {
    Thinking { key: String, text: String, live: bool },
    Text { key: String, text: String },
    Tool(Tool),
    /// files the answer names that are really there (made.rs)
    Made(Vec<Value>),
}

#[derive(Clone)]
pub struct Approval {
    pub req_id: String,
    pub tool_id: String,
    pub tool: String,
    pub input: Value,
    pub cwd: String,
    pub warn: Vec<String>,
    pub answer: Option<bool>,
    /// what "Always allow for this project" would make (rules.rs), or why this card can never be automatic
    pub always: Option<String>,
    /// that rule counts in the chat's folder: there is no project
    pub here: bool,
    pub never: Option<String>,
    /// the chat has Auto, and this asks all the same (freedom.rs)
    pub why: Option<String>,
    /// the owner said yes to many like this one by hand, and with Auto this chat would not ask for them (freedom.rs)
    pub freer: bool,
    /// it changes Vabrik itself (own.rs): a headline, what that means, and the words of its yes
    pub own: Option<(String, String, String)>,
    /// the paired PC the role runs on (nodes.rs); the card is answered here, on the PC that owns the project
    pub node: Option<String>,
    /// for somebody who does not write code (nocode.rs): what would happen, may the command wait behind a press, and what the model said
    pub plain: Option<(String, bool, String)>,
    /// ... and a question that says what happens, a line about it, and the words of its yes and its no (alone.rs)
    pub asks: Option<[String; 4]>,
}

#[derive(Clone)]
pub enum Kind {
    User(String),
    Asst(Vec<Part>),
    Notice { level: String, title: Option<String>, text: String },
    /// which model Vabrik chose for the message above, and why (ladder.rs)
    Chose(String),
    /// what was kept in mind of the owner's taste, or learned about it (toolbox\taste.rs)
    Taste { text: String, lines: Vec<Value>, learned: bool, project: bool },
    Approval(Approval),
    /// asked and answered on the side while the model worked (src\aside.rs)
    Aside { id: String, q: String, a: Option<String>, error: Option<String>, then: String, side: steps::Beside },
}

#[derive(Clone)]
pub struct Item {
    pub uid: u64,
    pub kind: Kind,
    /// the files that went along with a message of the owner's (attach.rs)
    pub files: Vec<Value>,
    /// the model that said it ("" where it is not known)
    pub by: String,
    /// it was said in another program, and brought over from there (bring.rs)
    pub away: bool,
    /// when it came in while the window was open (None: it was there already); it eases in
    pub born: Option<Instant>,
    /// when a message of the owner's was sent (ms): its name for going back (points.rs)
    pub at: Option<u64>,
    /// the clock sent it (timed.rs), and which time it was
    pub timed: Option<String>,
}

/// what each picture showed of a text that was being written: letters, and whether a word was cut (window test only)
pub static SHOWN: std::sync::Mutex<Vec<(usize, bool)>> = std::sync::Mutex::new(vec![]);

/// a text the model is writing: what of it is out (android/src/flow.rs)
struct Writing {
    flow: Flow,
    /// how long the text was when it was last drawn, and when that was
    had: usize,
    seen: Instant,
}

#[derive(Default)]
pub struct Conv {
    pub items: Vec<Item>,
    pub guard: Option<Value>,
    pub ctx: Option<(f64, f64)>,
    pub working: bool,
    pub cur_asst: Option<usize>,
    /// its older messages are being summed up (src\context.rs)
    pub room: bool,
    pub pre_wait: HashSet<String>,
    pub tps: Option<f64>,
    pub loaded: bool,
    /// the number of the last event that is in it (core.rs, NUMBERED): what the history had already is not added again
    pub seq: u64,
    /// a message that waits for its model (chats.rs): {text, files, why, at, failed?}
    pub waiting: Option<Value>,
    /// messages that wait until the model is done (queue.rs): {list, how}
    pub queue: Value,
    /// the points before its messages, and what the answers to them changed: {at, files?, plus, minus} (points.rs)
    pub changed: Vec<Value>,
    next_uid: u64,
    /// the texts that are being written, by (item, part)
    writing: RefCell<HashMap<(u64, usize), Writing>>,
}

pub enum Action {
    Approve { req_id: String, allow: bool },
    /// "Always allow for this project": a project rule from this card, then Allow
    Always { req_id: String },
    /// where a big round stops, changed on its card (swarm.rs)
    StopAt { pid: String, n: u64 },
    /// the answer to a question of the model (askcard.rs)
    Answer { req_id: String, a: Value },
    /// "Ask less in this chat": the chat goes to Auto, and what waits and is fine there goes ahead
    Freer,
    /// a file that went along with a message: show it in Explorer
    Show { id: String },
    /// a picture that went along with a message, large
    Look { file: Value },
    /// a file the model made: open it, or show it in Explorer
    Made { id: String, show: bool },
    /// a page the model made: open it
    Page { id: String, title: String, n: u64 },
    /// a message that did not go out: try it again, or give its words back to the box
    Again,
    Back,
    /// back to before a message of the owner's (backui.rs)
    GoBack { at: u64 },
    /// what an answer changed
    Changes { at: u64 },
    /// opens a file of the chat's folder in its own program
    Open { rel: String },
    /// take back what the model just kept: a rule of the project, or a line about the owner (ruledui.rs)
    Unkeep { tool: String, rule: bool, id: String },
    /// another model than the one that Vabrik chose
    Models,
    /// a press beside the line about the owner's taste (tasteui.rs)
    Taste(super::tasteui::Do),
    /// the Team page of the chat's project, and the last change there taken back (autoui.rs)
    Team,
    /// opens the project's brief
    Brief,
    Unteam { id: String },
    /// what the model planned is taken back; the page of all of it (timed.rs)
    Unplan { id: String },
    Plans,
    /// take back a skill that the model just saved (skillui.rs), and show them all
    Unskill { s: crate::skills::Saved, tool: String },
    Skills,
}

/// search-hit flash: outline + highlight for 4 s, scroll once
#[derive(Clone)]
pub struct Flash {
    pub sid: String,
    pub uid: u64,
    pub part: Option<usize>,
    pub words: Vec<Vec<char>>,
    pub until: f64,
    pub scroll: bool,
}

impl Conv {
    fn push(&mut self, kind: Kind) -> usize {
        self.next_uid += 1;
        self.items.push(Item { uid: self.next_uid, kind, files: vec![], by: String::new(), away: false, born: None, at: None, timed: None });
        self.items.len() - 1
    }
    /// something that happens now, not history: it eases in
    fn push_now(&mut self, kind: Kind) -> usize {
        let i = self.push(kind);
        self.items[i].born = Some(Instant::now());
        i
    }
    fn push_user(&mut self, m: &Value) {
        let i = self.push(Kind::User(str_of(m, "text").into()));
        self.items[i].files = m["files"].as_array().cloned().unwrap_or_default();
        self.items[i].at = m["at"].as_u64();
        self.items[i].timed = m["sent"].as_str().map(String::from);
    }
    /// the answer finds the line its question began
    fn push_aside(&mut self, v: &Value, now: bool) {
        let text = |k: &str| v[k].as_str().map(String::from);
        let k = Kind::Aside { id: str_of(v, "id").into(), q: str_of(v, "q").into(), a: text("a"), error: text("error"), then: str_of(v, "then").into(), side: steps::beside(v) };
        let there = self.items.iter().rposition(|i| matches!(&i.kind, Kind::Aside { id, .. } if id == str_of(v, "id")));
        match there {
            Some(i) => self.items[i].kind = k,
            None if now => {
                self.push_now(k);
            }
            None => {
                self.push(k);
            }
        }
    }
    fn push_taste(&mut self, v: &Value, now: bool) {
        let k = Kind::Taste { text: str_of(v, "text").into(), lines: v["taste"].as_array().cloned().unwrap_or_default(), learned: v["learned"] == json!(true), project: v["project"] == json!(true) };
        if now { self.push_now(k); } else { self.push(k); }
    }
    pub(super) fn notice(&mut self, level: &str, title: Option<String>, text: String) {
        self.push_now(Kind::Notice { level: level.into(), title, text });
    }
    fn cur_asst(&mut self) -> usize {
        match self.cur_asst {
            Some(i) if matches!(self.items.get(i).map(|x| &x.kind), Some(Kind::Asst(_))) => i,
            _ => {
                let i = self.push(Kind::Asst(vec![]));
                self.cur_asst = Some(i);
                i
            }
        }
    }
    pub fn find_tool(&mut self, id: &str) -> Option<&mut Tool> {
        for it in self.items.iter_mut().rev() {
            if let Kind::Asst(parts) = &mut it.kind {
                for p in parts.iter_mut() {
                    if let Part::Tool(t) = p {
                        if t.id == id {
                            return Some(t);
                        }
                    }
                }
            }
        }
        None
    }
    fn set_waiting(&mut self, tool_id: &str, on: bool, denied: bool) {
        if let Some(t) = self.find_tool(tool_id) {
            t.waiting = on;
            if denied {
                t.denied = true;
            }
        } else if on {
            self.pre_wait.insert(tool_id.into());
        }
    }

    /// one backend event for this session
    pub fn apply(&mut self, ev: &Value) {
        if let Some(n) = ev["seq"].as_u64() {
            if n <= self.seq {
                return;
            }
            self.seq = n;
        }
        match str_of(ev, "t") {
            "queue" => self.queue = ev["queue"].clone(),
            "waiting" => {
                self.waiting = Some(ev["waiting"].clone()).filter(|w| w.is_object());
                let why = self.waiting.as_ref().map(|w| str_of(w, "why").to_string()).unwrap_or_default();
                if matches!(self.items.last(), Some(Item { kind: Kind::Notice { text, .. }, .. }) if !why.is_empty() && *text == why) {
                    self.items.pop();
                }
            }
            "user" => {
                self.thought();
                self.cur_asst = None;
                self.push_user(ev);
                if let Some(it) = self.items.last_mut() {
                    it.born = Some(Instant::now());
                }
            }
            "msg_start" => {
                let i = self.push_now(Kind::Asst(vec![]));
                self.items[i].by = str_of(&ev["by"], "label").into();
                self.cur_asst = Some(i);
            }
            "delta" => {
                let i = self.cur_asst();
                let kind = str_of(ev, "kind").to_string();
                let key = format!("{}:{}", kind, js_string(&ev["idx"]));
                let delta = str_of(ev, "delta");
                let uid = self.items[i].uid;
                if let Kind::Asst(parts) = &mut self.items[i].kind {
                    let found = parts.iter_mut().find(|p| match p {
                        Part::Thinking { key: k, .. } | Part::Text { key: k, .. } => *k == key,
                        _ => false,
                    });
                    match found {
                        Some(Part::Thinking { text, .. }) | Some(Part::Text { text, .. }) => text.push_str(delta),
                        _ => {
                            self.writing.borrow_mut().insert((uid, parts.len()), Writing { flow: Flow::default(), had: 0, seen: Instant::now() });
                            parts.push(if kind == "thinking" {
                                Part::Thinking { key, text: delta.into(), live: true }
                            } else {
                                Part::Text { key, text: delta.into() }
                            })
                        }
                    }
                }
            }
            "toolcall" | "tool_start" => {
                let id = str_of(ev, "id").to_string();
                let waiting = self.pre_wait.contains(&id);
                if self.find_tool(&id).is_none() {
                    let i = self.cur_asst();
                    if let Kind::Asst(parts) = &mut self.items[i].kind {
                        parts.push(Part::Tool(Tool { id: id.clone(), name: str_of(ev, "name").into(), args: ev["args"].clone(), waiting, ..Default::default() }));
                    }
                }
                if str_of(ev, "t") == "tool_start" {
                    if let Some(t) = self.find_tool(&id) {
                        t.started = true;
                        if !ev["args"].is_null() {
                            t.args = ev["args"].clone();
                        }
                    }
                }
            }
            "tool_now" => {
                if let Some(t) = self.find_tool(str_of(ev, "id")).filter(|t| !t.done) {
                    t.now = str_of(ev, "text").into();
                }
            }
            "tool_pics" => {
                if let Some(t) = self.find_tool(str_of(ev, "id")) {
                    t.pics = ev["pics"].as_array().cloned().unwrap_or_default();
                }
            }
            "tool_end" => {
                let id = str_of(ev, "id").to_string();
                self.pre_wait.remove(&id);
                if let Some(t) = self.find_tool(&id) {
                    t.waiting = false;
                    t.result = Some(str_of(ev, "text").into());
                    t.is_error = ev["isError"] == json!(true);
                    t.page = ev["page"].clone();
                    t.now.clear();
                    t.done = true;
                }
            }
            "msg_end" => {
                self.thought();
                if ev["stopReason"] == json!("error") {
                    let t = ev["error"].as_str().filter(|s| !s.is_empty()).unwrap_or("The model request failed.").to_string();
                    self.notice("error", None, t);
                }
                if let Some(t) = ev["tps"].as_f64() {
                    self.tps = Some(t);
                }
            }
            "made" => self.add_made(ev["made"].as_array().cloned().unwrap_or_default()),
            // (the still of a film: its card changes where it stands)
            "made_more" => {
                for f in self.items.iter_mut().filter_map(|i| if let Kind::Asst(p) = &mut i.kind { Some(p) } else { None }).flatten().filter_map(|p| if let Part::Made(m) = p { Some(m) } else { None }).flatten() {
                    if let Some(n) = ev["made"].as_array().into_iter().flatten().find(|x| x["id"] == f["id"]) {
                        *f = n.clone();
                    }
                }
            }
            "approval" => {
                let a = Approval::from_event(ev);
                let tid = a.tool_id.clone();
                self.push_now(Kind::Approval(a));
                self.set_waiting(&tid, true, false);
            }
            "approval_done" => {
                let req = str_of(ev, "reqId");
                let allow = ev["allow"] == json!(true);
                let mut tid = None;
                for it in self.items.iter_mut() {
                    if let Kind::Approval(a) = &mut it.kind {
                        if a.req_id == req {
                            a.answer = Some(allow);
                            tid = Some(a.tool_id.clone());
                        }
                    }
                }
                if let Some(t) = tid {
                    self.set_waiting(&t, false, !allow);
                }
            }
            "guard" => {
                let title = format!("Loop guard, strike {}:", js_string(&ev["strike"]));
                let text = format!("{}. Action: {}.", js_string(&ev["reason"]), js_string(&ev["action"]));
                self.notice("guard", Some(title), text);
            }
            "guard_status" => self.guard = Some(ev.clone()),
            "working" => {
                self.working = ev["on"] == json!(true);
                if !self.working {
                    self.thought();
                    self.cur_asst = None;
                }
            }
            "aside" => self.push_aside(ev, true),
            "changed" => match self.changed.iter_mut().find(|c| c["at"] == ev["at"]) {
                Some(c) => *c = ev.clone(),
                None => self.changed.push(ev.clone()),
            },
            "room" => {
                self.room = ev["on"] == json!(true);
                if !self.room {
                    let (level, t) = super::roomui::words(ev);
                    self.notice(level, None, t);
                }
            }
            "ctx" => {
                if let (Some(t), Some(w)) = (ev["tokens"].as_f64(), ev["window"].as_f64()) {
                    self.ctx = Some((t, w));
                }
            }
            "notice" if ev["taste"].is_array() => self.push_taste(ev, true),
            "notice" if ev["chose"].is_object() => {
                self.push_now(Kind::Chose(str_of(ev, "text").into()));
            }
            "notice" => {
                let lv = match ev["level"].as_str() {
                    Some("warning") => "warn".to_string(),
                    Some(s) => s.to_string(),
                    None => "info".into(),
                };
                self.notice(&lv, ev["title"].as_str().map(String::from), js_string(&ev["text"]));
            }
            // (what a waiting message says under itself is not said a second time)
            "error" if self.waiting.as_ref().is_some_and(|w| w["why"] == ev["text"]) => {}
            "error" => self.notice("error", None, js_string(&ev["text"])),
            _ => {}
        }
    }

    /// the answer that is being written thinks no more
    fn thought(&mut self) {
        if let Some(Item { kind: Kind::Asst(parts), .. }) = self.cur_asst.and_then(|i| self.items.get_mut(i)) {
            for p in parts.iter_mut() {
                if let Part::Thinking { live, .. } = p {
                    *live = false;
                }
            }
        }
    }
    /// the last part of the message the model is at: it may still grow
    fn writes(&self, uid: u64, pi: usize) -> bool {
        self.working && self.cur_asst.and_then(|i| self.items.get(i)).is_some_and(|it| it.uid == uid && matches!(&it.kind, Kind::Asst(p) if p.len() == pi + 1))
    }
    /// what of a text to show at `now` (seconds), and whether more of it is still to come out. A text that is being written
    /// comes at an even pace, a whole word at a time; one that was there already is shown whole
    fn let_out<'a>(&self, uid: u64, pi: usize, text: &'a str, now: f64) -> (Cow<'a, str>, bool) {
        let mut all = self.writing.borrow_mut();
        let Some(w) = all.get_mut(&(uid, pi)) else { return (text.into(), false) };
        let more = self.writes(uid, pi);
        let n = text.chars().count();
        // the owner was in another chat meanwhile: what was written there is not played back
        if n.saturating_sub(w.had) > 600 && w.seen.elapsed().as_secs_f32() > 1.0 {
            w.flow = Flow::whole(text);
        }
        (w.had, w.seen) = (n, Instant::now());
        // (0 means "never drawn" to a Flow)
        let out = w.flow.show(text, now + 1.0, more);
        let going = w.flow.going();
        if super::uitest::probes_on() {
            let cut = text[out.len()..].starts_with(|c: char| !c.is_whitespace()) && !out.is_empty() && !out.ends_with(char::is_whitespace);
            SHOWN.lock().unwrap().push((out.chars().count(), cut));
        }
        if more || going {
            return (so_far(text, out).into(), going);
        }
        all.remove(&(uid, pi));
        (text.into(), false)
    }

    /// a reply that is half there when the chat is opened: what stands is shown whole, what follows flows on from it
    fn go_on(&mut self, i: usize) {
        let it = &self.items[i];
        if let Kind::Asst(parts) = &it.kind {
            for (pi, p) in parts.iter().enumerate() {
                if let Part::Text { text, .. } | Part::Thinking { text, .. } = p {
                    self.writing.borrow_mut().insert((it.uid, pi), Writing { flow: Flow::whole(text), had: text.chars().count(), seen: Instant::now() });
                }
            }
        }
    }

    /// history (open / transcripts) -> items
    pub fn load_history(&mut self, hist: &[Value]) {
        for h in hist {
            match str_of(h, "role") {
                "user" => {
                    self.push_user(h);
                }
                "aside" => self.push_aside(h, false),
                "notice" if h["taste"].is_array() => self.push_taste(h, false),
                "notice" if h["chose"].is_object() => {
                    self.push(Kind::Chose(str_of(h, "text").into()));
                }
                "notice" => self.notice(str_of(h, "level"), None, str_of(h, "text").to_string()),
                "assistant" => {
                    let mut parts = vec![];
                    // the reply that is being written: what comes next goes on in it (its parts have the names "delta" uses)
                    let partial = h["partial"] == json!(true);
                    for (k, b) in h["blocks"].as_array().cloned().unwrap_or_default().iter().enumerate() {
                        let key = if partial { format!("{}:{}", str_of(b, "type"), js_string(&b["idx"])) } else { format!("h{}", k) };
                        match str_of(b, "type") {
                            "thinking" => {
                                if !str_of(b, "text").is_empty() {
                                    parts.push(Part::Thinking { key, text: str_of(b, "text").into(), live: partial });
                                }
                            }
                            "text" => {
                                if !str_of(b, "text").is_empty() {
                                    parts.push(Part::Text { key, text: str_of(b, "text").into() });
                                }
                            }
                            _ => parts.push(Part::Tool(Tool { id: str_of(b, "id").into(), name: str_of(b, "name").into(), args: b["args"].clone(), ..Default::default() })),
                        }
                    }
                    if let Some(l) = h["made"].as_array().filter(|l| !l.is_empty()) {
                        parts.push(Part::Made(l.clone()));
                    }
                    let i = self.push(Kind::Asst(parts));
                    self.items[i].by = str_of(&h["by"], "label").into();
                    self.items[i].away = h["by"]["provider"] == json!(crate::bring::ELSEWHERE);
                    if partial {
                        self.cur_asst = Some(i);
                        self.go_on(i);
                    }
                    if h["stopReason"] == json!("error") {
                        let t = h["error"].as_str().filter(|s| !s.is_empty()).unwrap_or("The model request failed.").to_string();
                        self.notice("error", None, t);
                    }
                }
                "toolResult" => {
                    let text = str_of(h, "text").to_string();
                    let err = h["isError"] == json!(true);
                    if let Some(t) = self.find_tool(str_of(h, "id")) {
                        t.result = Some(text.clone());
                        t.is_error = err;
                        t.page = h["page"].clone();
                        t.pics = h["pics"].as_array().cloned().unwrap_or_default();
                        t.done = true;
                        if err && text.starts_with("The user denied") {
                            t.denied = true;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// the cards of the answer that has just ended. A file stands under the last answer to a message only, and not twice
    fn add_made(&mut self, l: Vec<Value>) {
        let from = self.items.iter().rposition(|i| matches!(i.kind, Kind::User(_))).unwrap_or(0);
        let Some(at) = self.items.iter().rposition(|i| matches!(&i.kind, Kind::Asst(p) if p.iter().any(|p| matches!(p, Part::Text { .. })))).filter(|i| *i >= from) else { return };
        for it in &mut self.items[from..] {
            if let Kind::Asst(parts) = &mut it.kind {
                for p in parts.iter_mut() {
                    if let Part::Made(m) = p {
                        m.retain(|f| !l.iter().any(|x| x["id"] == f["id"]));
                    }
                }
            }
        }
        if let Kind::Asst(parts) = &mut self.items[at].kind {
            if !l.is_empty() {
                parts.push(Part::Made(l));
            }
        }
    }

    pub fn add_approval(&mut self, a: &Value) {
        let mut ev = a.clone();
        ev["t"] = json!("approval");
        self.apply(&ev);
    }

    pub fn has_approval(&self, req: &str) -> bool {
        self.items.iter().any(|i| matches!(&i.kind, Kind::Approval(a) if a.req_id == req))
    }

    /// the place that spot.rs names: the call itself, or the words of that message
    pub fn spot(&self, v: &Value) -> Option<(u64, Option<usize>)> {
        let mut said = self.items.iter().filter(|i| matches!(i.kind, Kind::User(_) | Kind::Asst(_)));
        if let Some(id) = v["tool"].as_str() {
            return said.find_map(|it| match &it.kind {
                Kind::Asst(l) => l.iter().position(|p| matches!(p, Part::Tool(t) if t.id == id)).map(|k| (it.uid, Some(k))),
                _ => None,
            });
        }
        let it = said.nth(v["ord"].as_u64()? as usize)?;
        Some((it.uid, match &it.kind {
            Kind::Asst(l) => Some(l.iter().rposition(|p| matches!(p, Part::Text { text, .. } if !text.trim().is_empty())).or(l.len().checked_sub(1))?),
            _ => None,
        }))
    }

    /// locate a search hit among the rendered items (spec 4.2)
    pub fn locate(&self, hit: &Value, words: &[Vec<char>]) -> Option<(u64, Option<usize>)> {
        let has_all = |t: &str| {
            let low = lower_keep(t);
            words.iter().all(|w| low.windows(w.len().max(1)).any(|x| x == &w[..]))
        };
        let kind = str_of(hit, "kind");
        if kind == "tool call" || kind == "tool result" {
            let tid = str_of(hit, "toolId");
            for it in &self.items {
                if let Kind::Asst(parts) = &it.kind {
                    for (pi, p) in parts.iter().enumerate() {
                        if let Part::Tool(t) = p {
                            let txt = if kind == "tool call" { crate::search::tool_call_text(&t.name, &t.args) } else { t.result.clone().unwrap_or_default() };
                            if t.id == tid && has_all(&txt) {
                                return Some((it.uid, Some(pi)));
                            }
                        }
                    }
                }
            }
            return None;
        }
        let want_user = kind == "you";
        let part_kind = |p: &Part| match p {
            Part::Thinking { .. } => "thinking",
            Part::Text { .. } => "answer",
            _ => "tool",
        };
        let part_text = |p: &Part| match p {
            Part::Thinking { text, .. } | Part::Text { text, .. } => text.clone(),
            _ => String::new(),
        };
        let check = |it: &Item| -> Option<Option<usize>> {
            match &it.kind {
                Kind::User(t) if want_user => has_all(t).then_some(None),
                Kind::Asst(parts) if !want_user => {
                    let of: Vec<(usize, &Part)> = parts.iter().enumerate().filter(|(_, p)| part_kind(p) == kind).collect();
                    if let Some(sub) = hit["sub"].as_u64() {
                        if let Some((pi, p)) = of.get(sub as usize) {
                            if has_all(&part_text(p)) {
                                return Some(Some(*pi));
                            }
                        }
                    }
                    of.iter().find(|(_, p)| has_all(&part_text(p))).map(|(pi, _)| Some(*pi))
                }
                _ => None,
            }
        };
        let msgs: Vec<&Item> = self.items.iter().filter(|i| matches!(i.kind, Kind::User(_) | Kind::Asst(_))).collect();
        let mo = hit["msgOrd"].as_u64().map(|x| x as usize);
        if let Some(m) = mo {
            if let Some(it) = msgs.get(m) {
                if let Some(p) = check(it) {
                    return Some((it.uid, p));
                }
            }
        }
        let m = mo.unwrap_or(0) as i64;
        let mut best: Option<(i64, u64, Option<usize>)> = None;
        for (k, it) in msgs.iter().enumerate() {
            if let Some(p) = check(it) {
                let d = (k as i64 - m).abs();
                if best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, it.uid, p));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }
}

fn short_args(a: &Value) -> String {
    let s = if a.is_object() {
        // (a research chat: its searches, or the page it opens)
        let l = ["query", "url"].iter().find_map(|k| a[*k].as_array()).map(|l| json!(l.iter().filter_map(Value::as_str).map(|s| s.trim_start_matches("https://").trim_start_matches("www.")).collect::<Vec<_>>().join(", ")));
        a.get("command").or(a.get("path")).or(a.get("pattern")).or(a.get("question")).or(l.as_ref()).or(a.get("query")).filter(|v| !v.is_null()).map(js_string).unwrap_or_else(|| a.to_string())
    } else if a.is_null() {
        String::new()
    } else {
        js_string(a)
    };
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.chars().take(90).collect()
}

/// the words of a call that runs a command
fn command_of(tool: &str, args: &Value) -> Option<String> {
    matches!(tool.to_lowercase().as_str(), "bash" | "powershell").then(|| args["command"].as_str().map(String::from))?
}
fn pretty(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        _ => serde_json::to_string_pretty(v).unwrap_or_default(),
    }
}

pub struct Rc<'a> {
    pub sid: &'a str,
    /// where chats without a project work
    pub home: &'a std::path::Path,
    /// where the pictures lie that models looked at
    pub state: &'a std::path::Path,
    pub flash: Option<&'a mut Flash>,
    pub actions: Vec<Action>,
    /// the owner's messages have a way back beside them: a chat of their own that is not at work
    pub back: bool,
    /// its owner does not write code: code in answers is folded, and work that is done says "Saved" (nocode.rs)
    pub nocode: bool,
    pub busy_approvals: &'a HashSet<String>,
    pub screen_h: f32,
    pub now: f64,
    /// an orchestrator on a model the owner marked "always verify": its answers carry a banner (model label)
    pub orch_unverified: Option<String>,
    /// (tool call id, text): turns whose answer rests on a single unverified source
    pub flags: Vec<(String, String)>,
    /// texts of the owner's messages that were spoken (voice chat): they carry a small "spoken" mark
    pub spoken: Option<&'a HashSet<String>>,
}

/// after the final answer of a turn: the "unverified orchestrator" and "single unverified source" banners
fn turn_banners(ui: &mut Ui, rc: &Rc, calls: &[&str], has_text: bool) {
    if !has_text {
        return;
    }
    if let Some(m) = &rc.orch_unverified {
        let r = ui.scope(|ui| notice(ui, "warn", Some("Not checked yet."), &format!("You marked {} always verify, and it wrote this answer. Check it before relying on it.", m), &[])).response;
        super::uitest::probe("banner:orch", &r);
    }
    for (call, text) in &rc.flags {
        if calls.contains(&call.as_str()) {
            let r = ui.scope(|ui| notice(ui, "error", Some("Single unverified source."), text, &[])).response;
            super::uitest::probe("banner:single", &r);
        }
    }
}

impl Rc<'_> {
    fn words_for(&self, uid: u64, part: Option<usize>) -> Vec<Vec<char>> {
        match &self.flash {
            Some(f) if f.uid == uid && (f.part.is_none() || f.part == part) && self.now < f.until => f.words.clone(),
            _ => vec![],
        }
    }
    fn is_target(&self, uid: u64, part: Option<usize>) -> bool {
        matches!(&self.flash, Some(f) if f.uid == uid && f.part == part && self.now < f.until)
    }
}

/// outline + scroll for the flashed block
fn flash_frame(ui: &mut Ui, rc: &mut Rc, uid: u64, part: Option<usize>, add: impl FnOnce(&mut Ui, &mut Rc)) {
    let target = rc.is_target(uid, part);
    let r = ui.scope(|ui| add(ui, rc)).response;
    if target {
        ui.painter().rect_stroke(r.rect.expand(3.0), SMALL, Stroke::new(2.0, WARN()), egui::StrokeKind::Outside);
        if let Some(f) = rc.flash.as_deref_mut() {
            if f.scroll {
                f.scroll = false;
                let align = if r.rect.height() < ui.clip_rect().height() { Align::Center } else { Align::Min };
                r.scroll_to_me(Some(align));
            }
        }
    }
}

/// what the page shows, one under the other: the owner's words, the model's words, and between them its work in one line
enum Block<'a> {
    User(&'a Item, &'a str),
    Text(&'a Item, usize, &'a str),
    /// thinking, tools and answered cards between two texts
    Work(Vec<Step<'a>>),
    /// a page the model made: title and version
    Page(&'a Item, usize, &'a Tool),
    Asked(&'a Item, usize, &'a Tool),
    /// files the model made
    Made(&'a Item, usize, &'a [Value]),
    Notice(&'a Item, &'a str, Option<&'a str>, &'a str),
    /// a card that waits for the owner
    Card(&'a Item, &'a Approval),
    /// the warnings under a turn's answer: its tool calls, and whether it said something
    Banners(Vec<&'a str>, bool),
    /// the model was asked and has not begun to answer
    Begins,
    /// older messages are being summed up
    Room,
    Aside(&'a Item),
    /// which of the owner's tastes the model was told, or what was learned
    Taste(&'a Item),
    /// the files that the answer above changed
    Changed(&'a Value),
    /// another model answers from here on
    By(&'a Item, &'a str),
    /// the owner's message, which waits for its model
    Waits(&'a Value),
}
enum Step<'a> {
    Part(&'a Item, usize, &'a Part),
    Card(&'a Item, &'a Approval),
}
impl Step<'_> {
    fn at(&self) -> (u64, usize) {
        match self {
            Step::Part(it, pi, _) => (it.uid, *pi),
            Step::Card(it, _) => (it.uid, 0),
        }
    }
    fn did(&self) -> Option<Did> {
        match self {
            Step::Part(_, _, Part::Thinking { .. }) => Some(Did::default()),
            Step::Part(_, _, Part::Tool(t)) => Some(did(t)),
            _ => None,
        }
    }
}
fn did(t: &Tool) -> Did {
    let mut d = Did::of(&t.name, &t.args);
    if !t.now.is_empty() {
        d.on = steps::at(&d.on, &t.now);
    }
    // (a research chat hands over lists: its searches, or the page it opens)
    if d.on.is_empty() && !t.args.is_null() && t.args != json!({}) {
        d.on = short_args(&t.args);
    }
    Did { failed: t.is_error && !t.denied, not: t.denied || t.waiting, ..d }
}
/// a page that is there: the call went well
fn made_page(t: &Tool) -> bool {
    matches!(t.name.rsplit("__").next(), Some("publish_page" | "show_page")) && t.done && !t.is_error && !t.denied
}
/// a question of the model that the owner answered: what was asked, and what they said
fn asked(t: &Tool) -> Option<(String, String)> {
    steps::asked(&t.name, &t.args, t.result.as_deref().filter(|_| t.done && !t.is_error)?)
}

/// a rule or a memory it kept because the owner said so (toolbox/ruled.rs)
fn kept(t: &Tool) -> Option<(bool, String, String)> {
    crate::toolbox::ruled::kept(&t.name, &t.args, t.result.as_deref().filter(|_| t.done && !t.is_error)?)
}
/// what it made of its team
fn teamed(t: &Tool) -> Option<(String, bool, String, Vec<String>)> {
    crate::autoteam::kept(&t.name, &t.args, t.result.as_deref().filter(|_| t.done && !t.is_error)?)
}
/// what it wrote down that the thing will be
fn briefed(t: &Tool) -> Option<crate::fillin::Kept> {
    crate::fillin::kept(&t.name, &t.args, t.result.as_deref().filter(|_| t.done && !t.is_error)?)
}
/// a skill that it saved
fn skilled(t: &Tool) -> Option<crate::skills::Saved> {
    crate::skills::kept(&t.name, &t.args, t.result.as_deref().filter(|_| t.done && !t.is_error)?)
}
/// a task for later that it planned: (number, time, name)
fn planned(t: &Tool) -> Option<(String, String, String)> {
    crate::timed::kept(&t.name, &t.args, t.result.as_deref().filter(|_| t.done && !t.is_error)?)
}

fn blocks<'a>(conv: &'a Conv, banners: bool) -> Vec<Block<'a>> {
    let mut out: Vec<Block> = Vec::with_capacity(conv.items.len());
    fn step<'a>(out: &mut Vec<Block<'a>>, s: Step<'a>) {
        match out.last_mut() {
            Some(Block::Work(l)) => l.push(s),
            _ => out.push(Block::Work(vec![s])),
        }
    }
    let (mut calls, mut has_text) = (vec![], false);
    let mut by = "";
    // (a message sent into a running answer has no point of its own: the line stands under the whole answer)
    let (mut before, mut open): (u64, Option<&Value>) = (0, None);
    let done = |out: &mut Vec<Block<'a>>, c: Option<&'a Value>| out.extend(c.filter(|c| c["files"].as_u64().is_some_and(|n| n > 0)).map(Block::Changed));
    for it in &conv.items {
        if let (Kind::User(_), Some(at)) = (&it.kind, it.at) {
            if let Some(c) = conv.changed.iter().rev().find(|c| c["at"].as_u64().is_some_and(|t| t <= at && t >= before)) {
                done(&mut out, open.replace(c));
            }
            before = at;
        }
        if !it.by.is_empty() && it.by != by {
            // (a chat's first model is on the button; one from another program is not)
            if !by.is_empty() || it.away {
                out.push(Block::By(it, &it.by));
            }
            by = &it.by;
        }
        match &it.kind {
            Kind::User(t) => {
                // a new prompt (not a steer) closes the previous turn: its banners go under its final answer
                if banners && !t.starts_with(STEER) {
                    out.push(Block::Banners(std::mem::take(&mut calls), std::mem::take(&mut has_text)));
                }
                out.push(Block::User(it, t));
            }
            Kind::Asst(parts) => {
                for (pi, p) in parts.iter().enumerate() {
                    match p {
                        Part::Text { text, .. } => {
                            if !text.trim().is_empty() {
                                has_text = true;
                                out.push(Block::Text(it, pi, text));
                            }
                        }
                        Part::Tool(t) => {
                            calls.push(t.id.as_str());
                            // (it stands in the chat like what both of them say, not among the steps)
                            if asked(t).is_some() {
                                out.push(Block::Asked(it, pi, t));
                                continue;
                            }
                            step(&mut out, Step::Part(it, pi, p));
                            if made_page(t) || kept(t).is_some() || planned(t).is_some() || skilled(t).is_some() || teamed(t).is_some() || briefed(t).is_some() {
                                out.push(Block::Page(it, pi, t));
                            }
                        }
                        Part::Thinking { .. } => step(&mut out, Step::Part(it, pi, p)),
                        Part::Made(l) if l.is_empty() => {}
                        Part::Made(l) => out.push(Block::Made(it, pi, l)),
                    }
                }
            }
            // (a new page has its card)
            Kind::Notice { level, title: None, text } if level == "info" && text.starts_with("New weave: ") => {}
            Kind::Aside { .. } => out.push(Block::Aside(it)),
            Kind::Taste { .. } | Kind::Chose(_) => out.push(Block::Taste(it)),
            Kind::Notice { level, title, text } => out.push(Block::Notice(it, level, title.as_deref(), text)),
            Kind::Approval(a) if a.answer.is_some() && a.tool == crate::question::NAME => {}
            Kind::Approval(a) if a.answer.is_some() => step(&mut out, Step::Card(it, a)),
            Kind::Approval(a) => out.push(Block::Card(it, a)),
        }
    }
    done(&mut out, open);
    if conv.working && matches!(out.last(), Some(Block::User(..))) {
        out.push(Block::Begins);
    }
    if conv.room {
        out.push(Block::Room);
    }
    if banners && !conv.working {
        out.push(Block::Banners(calls, has_text));
    }
    if let Some(w) = &conv.waiting {
        out.push(Block::Waits(w));
    }
    out
}
impl Block<'_> {
    /// which one it is, and a number that changes when what it shows changes (lengths and states: cheap enough for every picture)
    fn key(&self) -> ((u8, u64, usize), u64) {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        let id = match self {
            Block::User(it, t) => {
                (t.len(), it.files.len()).hash(&mut h);
                (0, it.uid, 0)
            }
            Block::Text(it, pi, t) => {
                t.len().hash(&mut h);
                (1, it.uid, *pi)
            }
            Block::Work(l) => {
                for s in l {
                    match s {
                        Step::Part(_, _, Part::Thinking { text, live, .. }) => (text.len(), live).hash(&mut h),
                        Step::Part(_, _, Part::Tool(t)) => (t.done, t.is_error, t.denied, &t.now, t.pics.len(), t.result.as_ref().map(|r| r.len())).hash(&mut h),
                        _ => 1u8.hash(&mut h),
                    }
                }
                let (u, p) = l[0].at();
                (2, u, p)
            }
            Block::Page(it, pi, _) | Block::Asked(it, pi, _) => (3, it.uid, *pi),
            Block::Made(it, pi, l) => {
                l.len().hash(&mut h);
                (3, it.uid, *pi)
            }
            Block::Notice(it, _, _, t) => {
                t.len().hash(&mut h);
                (4, it.uid, 0)
            }
            Block::Card(it, _) => (5, it.uid, 0),
            Block::Banners(l, on) => {
                (l.len(), on).hash(&mut h);
                (6, 0, l.first().map_or(0, |c| c.as_ptr() as usize))
            }
            Block::Begins => (7, 0, 0),
            Block::Room => (10, 0, 0),
            Block::Aside(it) => {
                if let Kind::Aside { a, error, .. } = &it.kind {
                    (a.as_ref().map(|a| a.len()), error.is_some()).hash(&mut h);
                }
                (11, it.uid, 0)
            }
            Block::Taste(it) => (13, it.uid, 0),
            Block::Changed(c) => {
                (c["files"].as_u64(), c["plus"].as_u64(), c["minus"].as_u64()).hash(&mut h);
                (12, c["at"].as_u64().unwrap_or(0), 0)
            }
            Block::By(it, _) => (8, it.uid, 0),
            Block::Waits(w) => {
                (str_of(w, "text").len(), str_of(w, "why").len(), w["files"].as_array().map_or(0, |a| a.len())).hash(&mut h);
                (9, 0, 0)
            }
        };
        (id, h.finish())
    }
    fn born(&self) -> Option<Instant> {
        match self {
            Block::User(it, _) | Block::Page(it, ..) | Block::Asked(it, ..) | Block::Made(it, ..) | Block::Notice(it, ..) | Block::Card(it, _) => it.born,
            Block::Work(l) => match &l[0] {
                Step::Part(it, 0, _) | Step::Card(it, _) => it.born,
                _ => None,
            },
            // (a text that is being written comes word by word already)
            _ => None,
        }
    }
    fn has(&self, uid: u64) -> bool {
        match self {
            Block::User(it, _) | Block::Text(it, ..) | Block::Page(it, ..) | Block::Asked(it, ..) | Block::Made(it, ..) | Block::Notice(it, ..) | Block::Card(it, _) => it.uid == uid,
            Block::Work(l) => l.iter().any(|s| s.at().0 == uid),
            _ => false,
        }
    }
}

pub fn render(ui: &mut Ui, conv: &Conv, rc: &mut Rc) {
    super::markdown::fold_code(ui.ctx(), rc.nocode);
    let all = blocks(conv, rc.orch_unverified.is_some() || !rc.flags.is_empty());
    let last = all.len().saturating_sub(1);
    for (i, b) in all.iter().enumerate() {
        // a long chat: what is out of sight keeps the height it had when it was last drawn, and is not laid out again
        let (id, stamp) = b.key();
        let hid = ui.scope_id().with(("item-h", id));
        let key = (stamp, ui.available_width().round() as i32);
        let known: Option<((u64, i32), f32)> = ui.data(|d| d.get_temp(hid));
        let flashed = matches!(&rc.flash, Some(f) if b.has(f.uid));
        if let Some((k, h)) = known.filter(|_| !flashed && !matches!(b, Block::Card(..))) {
            let r = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), h));
            if k == key && !ui.is_rect_visible(r.expand(200.0)) {
                ui.allocate_space(r.size());
                ui.add_space(TIGHT);
                continue;
            }
        }
        // what is new comes up a little and fades in
        let t = match b.born() {
            Some(at) if pace() > 0.0 => (at.elapsed().as_secs_f32() / pace()).min(1.0),
            _ => 1.0,
        };
        let r = ui.push_id(id, |ui| {
            if t < 1.0 {
                let t = egui::emath::easing::cubic_out(t);
                ui.ctx().request_repaint();
                ui.multiply_opacity(t);
                ui.with_visual_transform(egui::emath::TSTransform::from_translation(egui::vec2(0.0, 8.0 * (1.0 - t))), |ui| render_block(ui, conv, rc, b, i == last));
            } else {
                render_block(ui, conv, rc, b, i == last);
            }
        });
        let h = r.response.rect.height();
        if known != Some((key, h)) {
            ui.data_mut(|d| d.insert_temp(hid, (key, h)));
        }
        ui.add_space(TIGHT);
    }
}
fn render_block(ui: &mut Ui, conv: &Conv, rc: &mut Rc, b: &Block, last: bool) {
    match b {
        Block::User(it, text) => flash_frame(ui, rc, it.uid, None, |ui, rc| {
            if let Some(t) = &it.timed {
                super::timedui::by_the_clock(ui, t);
            }
            render_user(ui, rc, it.uid, text, &it.files, it.at)
        }),
        Block::Text(it, pi, text) => flash_frame(ui, rc, it.uid, Some(*pi), |ui, rc| {
            let (t, going) = conv.let_out(it.uid, *pi, text, rc.now);
            if going {
                ui.ctx().request_repaint();
            }
            md(ui, &t, &rc.words_for(it.uid, Some(*pi)));
        }),
        Block::Work(l) => render_work(ui, conv, rc, l, last && conv.working),
        Block::Page(_, _, t) => match kept(t) {
            _ if skilled(t).is_some() => super::skillui::saved(ui, rc, &t.id, skilled(t).unwrap()),
            _ if planned(t).is_some() => super::timedui::planned(ui, rc, &t.id, planned(t).unwrap()),
            Some(k) => super::ruledui::kept(ui, rc, &t.id, k),
            None if teamed(t).is_some() => super::autoui::team(ui, rc, &t.id, teamed(t).unwrap()),
            None if briefed(t).is_some() => super::autoui::brief(ui, rc, &t.id, briefed(t).unwrap()),
            None => render_page(ui, rc, t),
        },
        Block::Asked(it, pi, t) => flash_frame(ui, rc, it.uid, Some(*pi), |ui, _| {
            if let Some((q, a)) = asked(t) {
                super::askcard::answered(ui, &t.id, &q, &a);
            }
        }),
        Block::Made(it, _, l) => l.iter().for_each(|f| render_made(ui, rc, it.uid, f)),
        Block::Notice(_, level, title, text) => notice(ui, level, *title, text, &[]),
        Block::Card(_, a) => render_approval(ui, rc, a),
        Block::Banners(calls, has_text) => turn_banners(ui, rc, calls, *has_text),
        Block::Begins => {
            work_line(ui, "Thinking", 0, None, true);
        }
        Block::Aside(it) => flash_frame(ui, rc, it.uid, None, |ui, rc| render_aside(ui, rc, it)),
        Block::Taste(it) => {
            if let Kind::Chose(text) = &it.kind {
                if super::pickui::chose_line(ui, text) {
                    rc.actions.push(Action::Models);
                }
            }
            if let Kind::Taste { text, lines, learned, project } = &it.kind {
                super::tasteui::line(ui, rc, it.uid, text, lines, *learned, *project);
            }
        }
        Block::Room => {
            work_line(ui, "Summing up older messages to make room", 0, None, true);
        }
        Block::Changed(c) => {
            let n = |k: &str| c[k].as_u64().unwrap_or(0);
            if rc.nocode {
                if let Some(a) = super::backui::saved_line(ui, n("at"), n("files"), c["open"].as_str(), rc.back) {
                    rc.actions.push(a);
                }
            } else if super::backui::changed_line(ui, n("at"), n("files"), n("plus"), n("minus")) {
                rc.actions.push(Action::Changes { at: n("at") });
            }
        }
        Block::By(_, name) => {
            let r = muted(ui, *name, 12.5);
            super::uitest::probe(&format!("by:{}", name), &r);
        }
        Block::Waits(w) => render_waits(ui, rc, w),
    }
}

/// the owner's message while it waits for its model: it stands where it will stand, and one line says what it waits for
fn render_waits(ui: &mut Ui, rc: &mut Rc, w: &Value) {
    let files = w["files"].as_array().cloned().unwrap_or_default();
    render_user(ui, rc, u64::MAX, str_of(w, "text"), &files, None);
    if w["failed"] != json!(true) {
        let r = work_line(ui, str_of(w, "why"), 0, None, true);
        super::uitest::probe("waits", &r);
        return;
    }
    let r = ui.scope(|ui| notice(ui, "error", None, str_of(w, "why"), &[])).response;
    super::uitest::probe("waits:failed", &r);
    ui.horizontal(|ui| {
        let b = button(ui, true, "Try again");
        super::uitest::probe("waits:again", &b);
        if b.clicked() {
            rc.actions.push(Action::Again);
        }
        let b = button(ui, true, "Edit the message");
        super::uitest::probe("waits:back", &b);
        if b.on_hover_text("Edit this message in the box").clicked() {
            rc.actions.push(Action::Back);
        }
    });
}

/// the quiet line of a stretch of work. `open`: whether it is open (None: there is nothing to open yet)
fn work_line(ui: &mut Ui, words: &str, failed: usize, open: Option<f32>, live: bool) -> egui::Response {
    let sense = if open.is_some() { egui::Sense::click() } else { egui::Sense::hover() };
    let p = ui.painter().clone();
    let bad = if failed == 0 { None } else { Some(p.layout_no_wrap(if failed == 1 { "1 step failed".to_string() } else { format!("{} steps failed", failed) }, sans(13.5), BAD())) };
    let bw = bad.as_ref().map_or(0.0, |g| g.size().x + 10.0);
    let g = one_line(&p, words, sans(13.5), MUTED(), ui.available_width() - bw - 26.0);
    let w = g.size().x + bw + if open.is_some() { 22.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 28.0), sense);
    let hot = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus());
    // (it breathes while the model is at it)
    let col = MUTED().lerp_to_gamma(if live { ACCENT() } else { TEXT() }, if live { breath(ui.ctx(), 1.6) } else { hot });
    let y = rect.center().y;
    let gw = g.size().x;
    p.galley_with_override_text_color(egui::pos2(rect.left(), y - g.size().y / 2.0), g, col);
    let mut x = rect.left() + gw + 10.0;
    if let Some(b) = bad {
        let bw = b.size().x;
        p.galley(egui::pos2(x, y - b.size().y / 2.0), b, BAD());
        x += bw + 10.0;
    }
    if let Some(o) = open {
        // the arrow turns from "right" to "down"
        let c = egui::pos2(x + 2.0, y + 0.5);
        let a = o * std::f32::consts::FRAC_PI_2;
        let pt = |dx: f32, dy: f32| c + egui::vec2(dx * a.cos() - dy * a.sin(), dx * a.sin() + dy * a.cos());
        p.add(egui::Shape::line(vec![pt(-2.0, -4.0), pt(2.0, 0.0), pt(-2.0, 4.0)], Stroke::new(1.4, col)));
    }
    if live {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(66));
    }
    resp
}

/// a stretch of work: one line in plain words, which opens to everything that was done
fn render_work(ui: &mut Ui, conv: &Conv, rc: &mut Rc, l: &[Step], live: bool) {
    let dids: Vec<Did> = l.iter().filter_map(Step::did).collect();
    let failed = dids.iter().filter(|d| d.failed).count();
    let denied = l.iter().filter(|s| matches!(s, Step::Part(_, _, Part::Tool(t)) if t.denied)).count();
    let mut words = if dids.is_empty() { "Your answer to a card".to_string() } else { steps::say(&dids, live) };
    if !live && denied > 0 {
        words.push_str(if denied == 1 { ", one thing you did not allow" } else { ", some things you did not allow" });
    }
    let id = Id::new(("work", rc.sid, l[0].at()));
    let mut st = CollapsingState::load_with_default_open(ui.ctx(), id, false);
    // a search hit inside opens it
    if l.iter().any(|s| rc.is_target(s.at().0, Some(s.at().1))) && !st.is_open() {
        st.set_open(true);
    }
    let resp = work_line(ui, &words, failed, Some(st.openness(ui.ctx())), live);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, st.is_open(), &words));
    super::uitest::probe(&format!("work:{}", words), &resp);
    super::uitest::probe("work", &resp);
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if st.is_open() { "Close" } else { "Show what it did" }).clicked() {
        st.toggle(ui);
    }
    // one thing only: it opens straight to what it was
    let one = l.len() == 1;
    st.show_body_unindented(ui, |ui| {
        let r = Frame::new().inner_margin(pad4(WIDE, 0.0, HAIR, GAP)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = HAIR;
            for s in l {
                match s {
                    Step::Part(it, pi, p) => flash_frame(ui, rc, it.uid, Some(*pi), |ui, rc| render_step(ui, conv, rc, it.uid, *pi, p, one)),
                    Step::Card(_, a) => render_approval(ui, rc, a),
                }
            }
        });
        ui.painter().vline(r.response.rect.left() + 5.0, r.response.rect.y_range().shrink(4.0), Stroke::new(1.5, LINE()));
    });
    if !st.is_open() {
        looked_at(ui, rc, l);
    }
}
/// closed, the line still shows the last pictures the model looked at, small; a press shows one large
fn looked_at(ui: &mut Ui, rc: &mut Rc, l: &[Step]) {
    const MOST: usize = 4;
    let of = |s: &Step| if let Step::Part(_, _, Part::Tool(t)) = s { t.pics.iter().map(|p| (pic_name(t), p.clone())).collect() } else { vec![] };
    let pics: Vec<(String, Value)> = l.iter().flat_map(of).collect();
    if pics.is_empty() {
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
        for (name, p) in &pics[pics.len().saturating_sub(MOST)..] {
            let Some(f) = crate::seen::path(rc.state, rc.sid, str_of(p, "id")) else { continue };
            let f = f.to_string_lossy().into_owned();
            let wide = 88.0 * p["w"].as_f64().unwrap_or(1.0).max(1.0) as f32 / p["h"].as_f64().unwrap_or(1.0).max(1.0) as f32;
            let r = super::attachui::thumb(ui, &json!({"small": f, "name": name}), egui::vec2(wide.clamp(56.0, 180.0), 88.0));
            super::uitest::probe("seen:small", &r);
            if r.on_hover_text(format!("{}, as the model saw it", name)).clicked() {
                rc.actions.push(Action::Look { file: json!({"id": "", "kind": "picture", "name": name, "path": f}) });
            }
        }
        if pics.len() > MOST {
            muted(ui, format!("and {} before", pics.len() - MOST), 12.5);
        }
    });
    ui.add_space(TIGHT);
}
/// the pictures that belong together with the one that was pressed, in their order: those of the same message, or of the whole answer. The
///
pub fn beside(ctx: &egui::Context, c: &Conv, state: &std::path::Path, sid: &str, f: &Value) -> Vec<Value> {
    let is = |l: &[Value]| l.iter().any(|x| str_of(x, "path") == str_of(f, "path"));
    // (what the model made, and what it looked at)
    let (mut made, mut seen): (Vec<Value>, Vec<Value>) = (vec![], vec![]);
    for i in &c.items {
        match &i.kind {
            Kind::User(_) => {
                let own: Vec<Value> = i.files.iter().filter(|x| super::attachui::has_pic(ctx, x)).cloned().collect();
                if let Some(l) = [&made, &seen, &own].into_iter().find(|l| is(l)) {
                    return l.clone();
                }
                (made, seen) = (vec![], vec![]);
            }
            Kind::Asst(parts) => {
                for p in parts {
                    match p {
                        Part::Made(l) => made.extend(l.iter().filter(|x| x["w"].is_u64() && !x["still"].is_string()).map(|x| {
                            let mut x = x.clone();
                            x["sid"] = json!(sid);
                            x
                        })),
                        Part::Tool(t) => {
                            let l = t.pics.iter().filter_map(|p| crate::seen::path(state, sid, str_of(p, "id"))).map(|p| json!({"id": "", "kind": "picture", "name": pic_name(t), "path": p.to_string_lossy()}));
                            seen.extend(l.filter(|x| !seen.iter().any(|y| y["path"] == x["path"])).collect::<Vec<_>>());
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    [made, seen].into_iter().find(|l| is(l)).unwrap_or_default()
}
fn pic_name(t: &Tool) -> String {
    first_str(&t.args, &["path", "file_path", "AbsolutePath"]).map(crate::util::basename).unwrap_or_else(|| "picture".into())
}

/// a page the model made, as a card: its title and one button
fn render_page(ui: &mut Ui, rc: &mut Rc, t: &Tool) {
    let id = str_of(&t.page, "id").to_string();
    let title = t.page["title"].as_str().unwrap_or(str_of(&t.args, "title")).trim().to_string();
    // ("Published "...", version 2. ...")
    let n = t.page["n"].as_u64().unwrap_or_else(|| t.result.as_deref().and_then(|r| r.split("\", version ").nth(1)).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|d| d.parse::<u64>().ok()).unwrap_or(1));
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(460.0), 62.0), egui::Sense::click());
    let hot = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus());
    let p = ui.painter().clone();
    p.rect_filled(rect, BOX, BG2().lerp_to_gamma(BG3(), hot));
    let pic = egui::Rect::from_min_size(rect.min + egui::vec2(9.0, 9.0), egui::vec2(44.0, 44.0));
    p.rect_filled(pic, SMALL, alpha(ACCENT(), 0.16 + 0.08 * hot));
    p.text(pic.center(), egui::Align2::CENTER_CENTER, ic::LOOK, icons(17.0), ACCENT());
    let b = p.layout_no_wrap("Open".into(), bold(13.5), TEXT());
    let br = egui::Rect::from_min_size(egui::pos2(rect.right() - 12.0 - b.size().x - 28.0, rect.center().y - 16.0), egui::vec2(b.size().x + 28.0, 32.0));
    p.rect_filled(br, br.height() / 2.0, BG3().lerp_to_gamma(MENU_HOVER(), hot));
    p.galley(br.center() - b.size() / 2.0, b, TEXT());
    let x = pic.right() + 13.0;
    let g = one_line(&p, &title, bold(14.5), TEXT(), br.left() - x - 12.0);
    let cut = g.elided;
    p.galley(egui::pos2(x, rect.center().y - 1.0 - g.size().y), g, TEXT());
    let g = one_line(&p, &if n > 1 { format!("Weave, version {}", n) } else { "Weave".into() }, sans(12.5), MUTED(), br.left() - x - 12.0);
    p.galley(egui::pos2(x, rect.center().y + 2.0), g, MUTED());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open the weave {}", title)));
    super::uitest::probe(&format!("pagecard:{}", title), &resp);
    let resp = if cut { resp.on_hover_text(&title) } else { resp };
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        rc.actions.push(Action::Page { id, title, n });
    }
    ui.add_space(TIGHT);
}

/// a file the model made, as a card: its name, how large it is, and what opens it. One that would run is only shown where it lies
fn render_made(ui: &mut Ui, rc: &mut Rc, uid: u64, f: &Value) {
    let (id, name) = (str_of(f, "id").to_string(), str_of(f, "name").to_string());
    let run = f["run"] == json!(true);
    if f["w"].is_u64() && super::picui::show(ui, f) {
        if f["still"].is_string() {
            // (the PC's own player)
            rc.actions.push(Action::Made { id: id.clone(), show: run });
        } else {
            let mut file = f.clone();
            file["sid"] = json!(rc.sid);
            rc.actions.push(Action::Look { file });
        }
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(460.0), 62.0), egui::Sense::hover());
    let p = ui.painter().clone();
    let words = |t: &str| p.layout_no_wrap(t.into(), bold(13.5), TEXT());
    let b = words(if run { "Show in folder" } else { "Open" });
    let br = egui::Rect::from_min_size(egui::pos2(rect.right() - 12.0 - b.size().x - 28.0, rect.center().y - 16.0), egui::vec2(b.size().x + 28.0, 32.0));
    let fr = egui::Rect::from_min_size(egui::pos2(br.left() - 8.0 - 32.0, br.top()), egui::vec2(32.0, 32.0));
    let resp = ui.interact(rect, ui.id().with(("made", uid, &id)), egui::Sense::click());
    let show = (!run).then(|| ui.interact(fr, ui.id().with(("made-show", uid, &id)), egui::Sense::click()));
    let hot = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus());
    p.rect_filled(rect, BOX, BG2().lerp_to_gamma(BG3(), hot));
    let pic = egui::Rect::from_min_size(rect.min + egui::vec2(9.0, 9.0), egui::vec2(44.0, 44.0));
    p.rect_filled(pic, SMALL, alpha(ACCENT(), 0.16 + 0.08 * hot));
    p.text(pic.center(), egui::Align2::CENTER_CENTER, match str_of(f, "kind") { "picture" => ic::PICTURE, "video" => ic::PLAY, _ => ic::FILE }, icons(17.0), ACCENT());
    p.rect_filled(br, br.height() / 2.0, BG3().lerp_to_gamma(MENU_HOVER(), hot));
    p.galley(br.center() - b.size() / 2.0, b, TEXT());
    if let Some(s) = &show {
        p.rect_filled(fr, fr.height() / 2.0, if s.hovered() || s.has_focus() { MENU_HOVER() } else { BG3() });
        p.text(fr.center(), egui::Align2::CENTER_CENTER, ic::FOLDER, icons(14.0), TEXT());
    }
    let x = pic.right() + 13.0;
    let end = if run { br.left() } else { fr.left() } - 12.0;
    let g = one_line(&p, &name, bold(14.5), TEXT(), end - x);
    let cut = g.elided;
    p.galley(egui::pos2(x, rect.center().y - 1.0 - g.size().y), g, TEXT());
    let g = one_line(&p, &crate::attach::size(f["bytes"].as_u64().unwrap_or(0)), sans(12.5), MUTED(), end - x);
    p.galley(egui::pos2(x, rect.center().y + 2.0), g, MUTED());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", if run { "Show in its folder:" } else { "Open" }, name)));
    super::uitest::probe(&format!("made:{}", name), &resp);
    let resp = if cut { resp.on_hover_text(&name) } else { resp };
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        rc.actions.push(Action::Made { id: id.clone(), show: run });
    }
    if let Some(s) = show {
        s.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Show {} in its folder", name)));
        super::uitest::probe(&format!("made-show:{}", name), &s);
        if s.on_hover_text("Show in folder").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            rc.actions.push(Action::Made { id, show: true });
        }
    }
    ui.add_space(TIGHT);
}

/// a line that opens: an icon, what happened, the details, a word at the right; the rest shows under it when open
struct Fold<'a> {
    mark: (char, Color32),
    title: &'a str,
    detail: &'a str,
    right: (&'a str, Color32),
}
fn fold(ui: &mut Ui, id: Id, force: bool, f: Fold, body: impl FnOnce(&mut Ui)) {
    let mut st = CollapsingState::load_with_default_open(ui.ctx(), id, false);
    if force && !st.is_open() {
        st.set_open(true);
    }
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 27.0), egui::Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, st.is_open(), f.title));
    if resp.clicked() {
        st.toggle(ui);
    }
    super::uitest::probe(&format!("fold:{}", f.title), &resp);
    let hot = resp.hovered() || resp.has_focus();
    if hot || st.is_open() {
        ui.painter().rect_filled(rect, SMALL, if hot { BG3() } else { BG2() });
    }
    let p = ui.painter();
    let y = rect.center().y;
    p.text(egui::pos2(rect.left() + 15.0, y), egui::Align2::CENTER_CENTER, f.mark.0, icons(12.5), f.mark.1);
    let mut edge = rect.right() - 10.0;
    if hot || st.is_open() {
        p.text(egui::pos2(edge - 5.0, y), egui::Align2::CENTER_CENTER, if st.is_open() { ic::UP } else { ic::DOWN }, icons(9.0), MUTED());
    }
    edge -= 20.0;
    if !f.right.0.is_empty() {
        let g = p.layout_no_wrap(f.right.0.to_string(), din(12.5), f.right.1);
        edge -= g.size().x;
        p.galley(egui::pos2(edge, y - g.size().y / 2.0), g, f.right.1);
        edge -= 10.0;
    }
    let mut x = rect.left() + 30.0;
    let g = one_line(p, f.title, sans(13.0), TEXT(), if f.detail.is_empty() { edge - x } else { (edge - x) * 0.6 });
    let gw = g.size().x;
    p.galley(egui::pos2(x, y - g.size().y / 2.0), g, TEXT());
    x += gw + 8.0;
    if !f.detail.is_empty() && edge - x > 30.0 {
        let g = one_line(p, f.detail, mono(12.0), MUTED(), edge - x);
        p.galley(egui::pos2(x, y - g.size().y / 2.0), g, MUTED());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    st.show_body_unindented(ui, |ui| {
        Frame::new().inner_margin(pad4(APART, 0.0, HAIR, TIGHT)).show(ui, body);
    });
}

/// a question on the side and its answer: beside a line of its own, so that it is no part of the work
fn render_aside(ui: &mut Ui, rc: &mut Rc, it: &Item) {
    let Kind::Aside { id, q, a, error, then, side } = &it.kind else { return };
    if matches!(then.as_str(), "run" | "hook") {
        return render_run(ui, rc, it.uid, id, q, a.as_deref(), if then == "run" { "You ran" } else { "Your hook failed" });
    }
    // (the person's words stand out like every message of theirs; one that waits, or that the model has, stands there already)
    if !side.moved {
        render_user(ui, rc, it.uid, &side.said(q), &[], None);
    }
    let words = rc.words_for(it.uid, None);
    ui.add_space(TIGHT);
    let r = Frame::new()
        .inner_margin(pad4(PAD, 0.0, HAIR, HAIR))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            if side.moved {
                muted(ui, steps::about(q), 12.5);
            }
            match (a, error) {
                (Some(a), _) => md(ui, a, &words),
                (_, Some(e)) => {
                    muted(ui, e.as_str(), 13.0);
                }
                _ => {
                    work_line(ui, "Answering while the work goes on", 0, None, true);
                }
            }
        })
        .response;
    let line = egui::Rect::from_min_max(r.rect.left_top(), egui::pos2(r.rect.left() + 2.5, r.rect.bottom()));
    ui.painter().rect_filled(line, line.width() / 2.0, alpha(ACCENT(), 0.6));
    super::uitest::probe(&format!("aside:{}", id), &r);
    ui.add_space(TIGHT);
}
/// a command of the owner's own, and what it said
fn render_run(ui: &mut Ui, rc: &mut Rc, uid: u64, id: &str, cmd: &str, out: Option<&str>, who: &str) {
    let words = rc.words_for(uid, None);
    ui.add_space(TIGHT);
    let r = Frame::new().inner_margin(pad4(PAD, 0.0, HAIR, HAIR)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = TIGHT;
        ui.label(RichText::new(who).font(din(12.5)).color(ACCENT()));
        code_block_in(ui, "bash", cmd, 160.0, &words);
        match out {
            Some(o) => code_block(ui, o, 260.0, &words),
            None => drop(work_line(ui, "Running", 0, None, true)),
        }
    }).response;
    let line = egui::Rect::from_min_max(r.rect.left_top(), egui::pos2(r.rect.left() + 2.5, r.rect.bottom()));
    ui.painter().rect_filled(line, line.width() / 2.0, alpha(ACCENT(), 0.6));
    super::uitest::probe(&format!("run:{}", id), &r);
    ui.add_space(TIGHT);
}
fn render_user(ui: &mut Ui, rc: &mut Rc, uid: u64, text: &str, files: &[Value], at: Option<u64>) {
    let words = rc.words_for(uid, None);
    if text.starts_with(STEER) {
        let f = Fold { mark: (ic::REFRESH, WARN()), title: "The model repeated itself. The loop guard stopped it and told it to answer", detail: "", right: ("", MUTED()) };
        fold(ui, Id::new(("steer", rc.sid, uid)), !words.is_empty(), f, |ui| code_block(ui, text, 320.0, &words));
        return;
    }
    ui.add_space(GAP);
    let spoken = rc.spoken.map(|s| s.contains(text.trim())).unwrap_or(false);
    let avail = ui.available_width();
    let max = (avail * 0.86 - 32.0).max(80.0);
    let pics: Vec<&Value> = files.iter().filter(|f| super::attachui::has_pic(ui.ctx(), f)).collect();
    let rest: Vec<&Value> = files.iter().filter(|f| !super::attachui::has_pic(ui.ctx(), f)).collect();
    // the owner's words are ink on the palette's paper, or stand on its colours: found at a glance when scrolling
    let colour = super::look::has_words(ui.ctx());
    let right = ui.max_rect().right();
    let mut job = hl_job(text, sans(14.5), if colour { TEXT() } else { INK() }, &words);
    job.wrap.max_width = max;
    // as wide as its words (or the pictures and files above them)
    let mut w = if text.trim().is_empty() { 0.0 } else { ui.painter().layout_job(job.clone()).size().x.ceil() + 1.0 };
    let (pw, ph) = if pics.len() == 1 { (232.0f32, 174.0) } else { (132.0, 99.0) };
    let (pw, ph) = if pw > max { (max, max * ph / pw) } else { (pw, ph) };
    let across = |n: usize, one: f32| n as f32 * one + (n.max(1) - 1) as f32 * GAP;
    let per = |one: f32| (((max + GAP) / (one + GAP)).floor() as usize).max(1);
    let fw = super::attachui::CHIP_W.min(max);
    if !pics.is_empty() {
        w = w.max(across(pics.len().min(per(pw)), pw));
    }
    if !rest.is_empty() {
        w = w.max(across(rest.len().min(per(fw)), fw));
    }
    if spoken {
        w = w.max(90.0);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space((avail - w - 2.0 * WIDE).max(0.0));
        let under = ui.painter().add(egui::Shape::Noop);
        let f = Frame::new().fill(if colour { Color32::TRANSPARENT } else { PAPER2() }).corner_radius(bubble()).inner_margin(pad(WIDE, GAP));
        let r = f.show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                for row in pics.chunks(per(pw)) {
                    ui.horizontal(|ui| {
                        for f in row {
                            let r = super::attachui::thumb(ui, f, egui::vec2(pw, ph));
                            super::uitest::probe(&format!("sent:{}", str_of(f, "name")), &r);
                            if r.on_hover_text(str_of(f, "name")).clicked() {
                                rc.actions.push(Action::Look { file: (*f).clone() });
                            }
                        }
                    });
                }
                for row in rest.chunks(per(fw)) {
                    ui.horizontal(|ui| {
                        for f in row {
                            let (r, _) = super::attachui::chip(ui, str_of(f, "name"), f, &crate::attach::what(f), false);
                            super::uitest::probe(&format!("sent:{}", str_of(f, "name")), &r);
                            if r.on_hover_text(format!("{}\n{}", str_of(f, "name"), crate::os::SHOW)).clicked() {
                                rc.actions.push(Action::Show { id: str_of(f, "id").into() });
                            }
                        }
                    });
                }
                if !text.trim().is_empty() {
                    ui.add(egui::Label::new(job).wrap());
                }
                if spoken {
                    let r = ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TIGHT;
                        let quiet = if colour { alpha(TEXT(), 0.8) } else { IDLE_DOT() };
                        icon(ui, ic::MIC, 10.5, quiet);
                        ui.label(RichText::new("spoken").font(din(12.0)).color(quiet)).on_hover_text("Said out loud. Only the text is kept, never the audio.");
                    });
                    super::uitest::probe(&format!("voice:mark:{}", uid), &r.response);
                }
            });
        });
        if let Some(s) = super::look::on_words(ui.ctx(), r.response.rect, right, bubble()) {
            ui.painter().set(under, s);
        }
        super::uitest::probe(&format!("bubble:{}", uid), &r.response);
        // the way back stands beside it while the pointer is on its row
        if let Some(at) = at.filter(|_| rc.back) {
            let b = r.response.rect;
            let to = egui::Rect::from_center_size(egui::pos2(b.left() - 22.0, b.top() + 19.0), egui::vec2(26.0, 26.0));
            let row = egui::Rect::from_min_max(egui::pos2(ui.max_rect().left(), b.top()), b.max);
            let id = Id::new(("go-back", rc.sid, uid));
            let resp = ui.interact(to, id, Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Go back to before this message"));
            let on = resp.hovered() || resp.has_focus();
            let t = ui.ctx().animate_bool(id.with("on"), on || ui.rect_contains_pointer(row));
            if t > 0.0 {
                let p = ui.painter();
                if on {
                    p.rect_filled(to, SMALL, alpha(TEXT(), 0.08));
                }
                p.text(to.center(), egui::Align2::CENTER_CENTER, ic::BACK, icons(12.0), alpha(if on { TEXT() } else { MUTED() }, t));
            }
            super::uitest::probe(&format!("goback:{}", uid), &resp);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Go back to before this message").clicked() {
                rc.actions.push(Action::GoBack { at });
            }
        }
    });
    ui.add_space(GAP);
}

fn tool_icon(name: &str) -> char {
    match name {
        "bash" | "powershell" | "shell" => ic::TERMINAL,
        "read" | "visit" => ic::FILE,
        "paint" => ic::PICTURE,
        "film" => ic::PLAY,
        "write" | "edit" => ic::EDIT,
        "grep" | "find" | "glob" | "search" | "research" => ic::SEARCH,
        "ls" => ic::FOLDER,
        "delegate" | "fan_out" | "team_plan" | "team_wait" | "stop_work" | "dispatch" => ic::PEOPLE,
        "ask" | "answer" | crate::question::NAME => ic::CHAT,
        "run_tests" => ic::CHECKLIST,
        "library" => ic::PLAYBOOK,
        "publish_page" | "show_page" => ic::LOOK,
        _ => ic::TOOL,
    }
}

/// what a model thought: written like an answer, its code in colours, but quieter and in a box that scrolls
fn thoughts(ui: &mut Ui, t: &str, words: &[Vec<char>]) {
    ui.scope(|ui| {
        ui.multiply_opacity(0.8);
        egui::ScrollArea::vertical().id_salt(ui.next_auto_id()).max_height(360.0).min_scrolled_height(360.0).auto_shrink([false, true]).show(ui, |ui| md(ui, t, words));
    });
}

/// one thing of an opened stretch of work: a line that opens to all of it. `bare`: it is the only one, so it is open already
fn render_step(ui: &mut Ui, conv: &Conv, rc: &mut Rc, uid: u64, pi: usize, p: &Part, bare: bool) {
    let words = rc.words_for(uid, Some(pi));
    match p {
        Part::Text { .. } | Part::Made(_) => {}
        Part::Thinking { text, live, .. } => {
            let n = format!("{} letters", crate::util::group(text.chars().count() as u64));
            let now = rc.now;
            let body = |ui: &mut Ui| {
                let (t, going) = conv.let_out(uid, pi, text, now);
                if going {
                    ui.ctx().request_repaint();
                }
                thoughts(ui, &t, &words);
            };
            if bare {
                return body(ui);
            }
            let f = Fold { mark: (ic::IDEA, if *live { ACCENT() } else { MUTED() }), title: if *live { "Thinking" } else { "Thought about it" }, detail: "", right: (&n, MUTED()) };
            fold(ui, Id::new(("think", rc.sid, uid, pi)), !words.is_empty(), f, body);
        }
        Part::Tool(t) => {
            let (right, col) = if t.waiting {
                ("waits for you", WAIT())
            } else if t.denied {
                ("not allowed", BAD())
            } else if !t.done && conv.working {
                ("running", ACCENT())
            } else if !t.done {
                // (its program ended in the middle of it)
                ("not finished", MUTED())
            } else if t.is_error {
                ("failed", BAD())
            } else {
                ("", MUTED())
            };
            let mut body = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.y = TIGHT;
                // a question to the web: the whole question, and the answer as the model got it (lookup.rs)
                if t.name == "research" && t.args["question"].is_string() {
                    ui.add(egui::Label::new(RichText::new(str_of(&t.args, "question")).font(sans(14.0)).color(TEXT())).wrap());
                    match &t.result {
                        Some(r) if !t.is_error => {
                            muted(ui, "The message as the model got it", 12.0);
                            md(ui, r, &words);
                        }
                        Some(r) => {
                            muted(ui, r, 12.5);
                        }
                        None => {
                            muted(ui, "The Research page shows its searches while it looks.", 12.5);
                        }
                    }
                    return;
                }
                muted(ui, format!("{} was called with", t.name), 12.0);
                // (a command is shown as a command, and what else came with it below)
                let mut rest = t.args.clone();
                let cmd = command_of(&t.name, &t.args);
                if let Some(c) = &cmd {
                    code_block_in(ui, &t.name.to_lowercase(), c, 300.0, &words);
                    rest.as_object_mut().map(|o| o.remove("command"));
                }
                if cmd.is_none() || rest.as_object().is_some_and(|o| !o.is_empty()) {
                    code_block_in(ui, "json", &pretty(&rest), 300.0, &words);
                }
                for p in &t.pics {
                    if let Some(f) = crate::seen::path(rc.state, rc.sid, str_of(p, "id")) {
                        muted(ui, "The picture as the model saw it", 12.0);
                        let name = pic_name(t);
                        if super::attachui::wide(ui, &f.to_string_lossy(), &name, p).clicked() {
                            rc.actions.push(Action::Look { file: json!({"id": "", "kind": "picture", "name": name, "path": f.to_string_lossy()}) });
                        }
                    }
                }
                // (where the picture stands, the word for it does not)
                if let Some(r) = t.result.as_ref().filter(|r| t.pics.is_empty() || !r.trim().is_empty() && r.trim() != "[image]") {
                    muted(ui, if t.is_error { "The error" } else { "The result" }, 12.0);
                    let file = if t.name != "read" { "" } else { vabrik_phone::ink::of_file(first_str(&t.args, &["path", "file_path"]).unwrap_or("")) };
                    let file = if t.is_error { "" } else if file.is_empty() { vabrik_phone::ink::of_result(r) } else { file };
                    code_block_in(ui, file, r, 300.0, &words);
                }
            };
            if bare {
                return body(ui);
            }
            let d = did(t);
            let title = if t.done || t.waiting || t.denied { steps::one(&d) } else { steps::say(&[d], true) };
            let f = Fold { mark: (tool_icon(&t.name), if col == MUTED() { MUTED() } else { col }), title: &title, detail: "", right: (right, col) };
            fold(ui, Id::new(("tool", rc.sid, uid, pi)), !words.is_empty(), f, body);
        }
    }
}

/// the first string field of `v` among `keys` (each provider names the same thing differently)
fn first_str<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| v.get(*k).and_then(Value::as_str))
}
/// old / new text of one edit: Pi (oldText/newText), Claude Code (old_string/new_string; NotebookEdit new_source),
/// the Antigravity CLI (TargetContent/ReplacementContent)
const OLD_KEYS: [&str; 4] = ["oldText", "old_string", "TargetContent", "targetContent"];
const NEW_KEYS: [&str; 5] = ["newText", "new_string", "ReplacementContent", "replacementContent", "new_source"];
/// the whole content of a write: Pi / Claude (content), the Antigravity CLI (CodeContent / Content)
pub const CONTENT_KEYS: [&str; 5] = ["content", "CodeContent", "Content", "codeContent", "file_text"];

/// what an edit or write card shows: the diff lines, and a warning when the change cannot be shown (the owner must not
/// approve blind: the card then says so loudly and shows the raw call)
pub fn approval_view(tool: &str, input: &Value) -> (Vec<(char, String)>, Option<String>) {
    let mut out = vec![];
    if tool == "write" {
        let Some(content) = first_str(input, &CONTENT_KEYS) else {
            return (out, Some("Vabrik cannot show what this write puts in the file (no content field it knows). Deny unless you know what it writes.".into()));
        };
        // (a file's final newline is not an extra empty line)
        let lines: Vec<&str> = content.strip_suffix('\n').unwrap_or(content).split('\n').collect();
        out.push(('h', "@@ new file content".into()));
        for l in lines.iter().take(3000) {
            out.push(('+', format!("+ {}", l)));
        }
        if lines.len() > 3000 {
            out.push(('h', format!("@@ {} more lines NOT shown; deny if you have not seen them", lines.len() - 3000)));
        }
        return (out, None);
    }
    // several edits in one call: Pi / Claude MultiEdit (edits), the Antigravity CLI (ReplacementChunks)
    let edits: Vec<Value> = ["edits", "ReplacementChunks", "replacementChunks", "chunks"].iter().find_map(|k| input[*k].as_array().cloned()).unwrap_or_else(|| vec![input.clone()]);
    let mut shown = 0;
    for e in &edits {
        let (o, n) = (first_str(e, &OLD_KEYS), first_str(e, &NEW_KEYS));
        if o.is_none() && n.is_none() {
            continue;
        }
        shown += 1;
        out.push(('h', "@@ edit".into()));
        if let Some(o) = o {
            for l in o.split('\n') {
                out.push(('-', format!("- {}", l)));
            }
        }
        if let Some(n) = n {
            for l in n.split('\n') {
                out.push(('+', format!("+ {}", l)));
            }
        }
    }
    let empty = out.iter().filter(|(c, l)| *c != 'h' && l.trim().len() > 1).count() == 0;
    if shown == 0 || shown < edits.len() || empty {
        let why = if shown == 0 {
            "Vabrik cannot show this change: the call has no old/new text it knows."
        } else if shown < edits.len() {
            "Vabrik can show only part of this change: some edits have no old/new text it knows."
        } else {
            "This edit shows no text change (old and new are empty)."
        };
        return (out, Some(format!("{} Deny unless you know what it does; the raw call is below.", why)));
    }
    (out, None)
}

/// a question to the owner: lit while it waits, one quiet line once answered
pub(super) fn ask_card(answered: bool, c: Color32) -> Frame {
    if answered {
        return Frame::new().inner_margin(pad(GAP, HAIR));
    }
    Frame::new().fill(alpha(c, 0.13)).corner_radius(BOX).inner_margin(pad(WIDE, PAD))
}
fn answered_line(ui: &mut Ui, allow: bool, t: &str) {
    ui.horizontal(|ui| {
        icon(ui, if allow { ic::CHECK } else { ic::BLOCKED }, 12.0, if allow { OK() } else { BAD() });
        ui.add(egui::Label::new(RichText::new(t).font(sans(12.5)).color(MUTED())).truncate());
    });
}

/// the secrets scan stopped a send to a cloud provider (egress.rs): what it found (masked), where, and the owner's three
/// answers; it never becomes an approval rule
fn render_secrets(ui: &mut Ui, rc: &mut Rc, a: &Approval) {
    ask_card(a.answer.is_some(), BAD())
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let inp = &a.input;
            if let Some(allow) = a.answer {
                answered_line(ui, allow, match (inp["kind"] == json!(crate::egress::FOLDER), allow) {
                    (true, true) => "You let the model read files that may hold a secret",
                    (true, false) => "You kept back files that may hold a secret",
                    (_, true) => "You allowed a send the secrets check had stopped",
                    _ => "You kept a send with a possible secret blocked",
                });
                return;
            }
            // (files in the folder that the model could read: the work goes on with either answer)
            let folder = inp["kind"] == json!(crate::egress::FOLDER);
            let one = inp["files"].as_array().is_some_and(|f| f.len() == 1);
            let alone = inp["project"] == json!(crate::chats::PLAIN);
            let title = if folder { crate::egress::folder_words(inp["hits"].as_array().map_or(&[], |h| h), str_of(inp, "provider")) } else { format!("There may be a secret in what goes to {} ({})", str_of(inp, "provider"), str_of(inp, "model")) };
            let r = ui.add(egui::Label::new(RichText::new(title).font(display(15.5)).color(BAD())).wrap());
            super::uitest::probe(&format!("secrets:{}", a.req_id), &r);
            let under = if folder { format!("For {}. Nothing has left this PC. If you keep a file back, the work goes on without it.", str_of(inp, "role")) } else { format!("{}, {}, {} bytes. Nothing has left this PC.", str_of(inp, "role"), str_of(inp, "kind"), inp["bytes"].as_u64().unwrap_or(0)) };
            ui.add(egui::Label::new(RichText::new(under).font(sans(12.0)).color(MUTED())).wrap());
            for h in inp["hits"].as_array().cloned().unwrap_or_default().iter().take(12) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(str_of(h, "label")).font(sans(12.5)).color(WARN()));
                    ui.label(RichText::new(str_of(h, "masked")).font(mono(12.0)).color(TEXT()));
                    let line = h["line"].as_u64().unwrap_or(0);
                    ui.label(RichText::new(format!("in {}{}", str_of(h, "where"), if line > 0 { format!(", line {}", line) } else { String::new() })).font(sans(11.5)).color(MUTED()));
                });
            }
            let files = inp["files"].as_array().cloned().unwrap_or_default();
            if !files.is_empty() && !folder {
                ui.label(RichText::new(format!("Files in this send: {}", files.iter().map(|f| crate::util::basename(str_of(f, "path"))).collect::<Vec<_>>().join(", "))).font(sans(11.5)).color(MUTED()));
            }
            let busy = rc.busy_approvals.contains(&a.req_id);
            ui.horizontal(|ui| {
                let db = danger(ui, !busy, if folder { "Keep back" } else { "Keep blocked" });
                super::uitest::probe(&format!("deny:{}", a.req_id), &db);
                if db.clicked() {
                    rc.actions.push(Action::Approve { req_id: a.req_id.clone(), allow: false });
                }
                let ab = if folder {
                    primary(ui, !busy, if one { "Let it read this" } else { "Let it read them" }).on_hover_text("Lets the model read what is named here in this chat, until Vabrik is closed")
                } else if inp["holds"] == json!(true) { primary(ui, !busy, "Allow in this chat").on_hover_text("Sends it now. The same words are not asked about again in this chat until Vabrik is closed.") } else { primary(ui, !busy, "Allow once") };
                super::uitest::probe(&format!("allow:{}", a.req_id), &ab);
                if ab.clicked() {
                    rc.actions.push(Action::Approve { req_id: a.req_id.clone(), allow: true });
                }
                let fb = button(ui, !busy, if alone { "Not a secret" } else { "Not a secret, in this project" });
                let fb = fb.on_hover_text(if alone { "Goes on now, and is not asked about again in chats without a project" } else if folder { "Lets every model of this project read them from now on. Undo it under Records, Sent to the cloud." } else { "Sends it now and remembers these matches as harmless for this project (by a fingerprint, never the text). Undo it under Records, Sent to the cloud." });
                super::uitest::probe(&format!("always:{}", a.req_id), &fb);
                if fb.clicked() {
                    rc.actions.push(Action::Always { req_id: a.req_id.clone() });
                }
            });
            ui.label(RichText::new("This check asks you in every mode except Auto+.").font(sans(11.5)).color(MUTED()));
        });
}

impl Approval {
    pub fn from_event(ev: &Value) -> Approval {
        Approval {
            req_id: str_of(ev, "reqId").into(),
            tool_id: str_of(ev, "toolId").into(),
            tool: js_string(&ev["tool"]),
            input: ev["input"].clone(),
            cwd: str_of(ev, "cwd").into(),
            warn: ev["warn"].as_array().map(|w| w.iter().map(js_string).collect()).unwrap_or_default(),
            answer: None,
            always: ev["always"]["label"].as_str().map(String::from),
            here: ev["always"]["folder"].is_string(),
            never: ev["never"].as_str().map(String::from),
            why: ev["why"].as_str().map(String::from),
            freer: ev["freer"] == json!(true),
            own: ev["own"].is_object().then(|| (str_of(&ev["own"], "title").into(), str_of(&ev["own"], "text").into(), str_of(&ev["own"], "yes").into())),
            node: ev["node"].as_str().filter(|s| !s.is_empty()).map(String::from),
            asks: ev["plain"]["ask"].is_string().then(|| ["ask", "more", "yes", "no"].map(|k| str_of(&ev["plain"], k).to_string())),
            plain: ev["plain"].is_object().then(|| (str_of(&ev["plain"], "what").into(), ev["plain"]["hide"] == json!(true), str_of(&ev["plain"], "said").into())),
        }
    }
}

/// where a card's action would happen, in words: the folder's name, the whole path on hover
pub fn place(home: &std::path::Path, cwd: &str) -> String {
    let p = std::path::Path::new(cwd);
    if p == home || p == home.join("Chats") {
        return "in the folder for chats".into();
    }
    format!("in {}", crate::util::basename(cwd))
}

/// what a card is about, whole: the command, the change, or the words that go out
fn card_body(ui: &mut Ui, a: &Approval, path: &str, max_h: f32) {
    match a.tool.as_str() {
        "bash" | "powershell" => {
            let cmd = match &a.input["command"] {
                Value::String(s) => s.clone(),
                v => pretty(v),
            };
            code_block_in(ui, &a.tool, &cmd, max_h, &[]);
        }
        "edit" | "write" => {
            ui.label(RichText::new(path).font(mono(12.0)).color(TEXT()));
            let (d, warn) = approval_view(&a.tool, &a.input);
            if !d.is_empty() {
                let r = ui.scope(|ui| diff_block(ui, &d, max_h)).response;
                super::uitest::probe(&format!("approvaldiff:{}", a.req_id), &r);
            }
            if let Some(w) = warn {
                // never a blind approval: say so loudly and show the raw call
                let r = ui.scope(|ui| notice(ui, "error", Some("No displayable change."), &w, &[])).response;
                super::uitest::probe(&format!("approvalblind:{}", a.req_id), &r);
                code_block(ui, &pretty(&a.input), max_h * 0.5, &[]);
            }
        }
        crate::timed::NAME => {
            let t = str_of(&a.input, "question");
            let (when, task) = t.split_once(":\n").unwrap_or(("", t));
            let r = ui.add(egui::Label::new(RichText::new(when).font(bold(14.5)).color(TEXT())).wrap());
            super::uitest::probe(&format!("approvalplan:{}", a.req_id), &r);
            ui.add(egui::Label::new(RichText::new(task).font(sans(14.0)).color(TEXT())).wrap());
        }
        crate::swarm::NAME | crate::autoteam::NAME => {
            let what = if str_of(&a.input, "letIn").is_empty() { str_of(&a.input, "what") } else { "" };
            let r = ui.add(egui::Label::new(RichText::new(what).font(bold(14.5)).color(TEXT())).wrap());
            super::uitest::probe(&format!("approvalswarm:{}", a.req_id), &r);
            ui.add(egui::Label::new(RichText::new(str_of(&a.input, "body")).font(sans(14.0)).color(TEXT())).wrap());
        }
        crate::skills::NAME => {
            let (name, body) = str_of(&a.input, "question").split_once("\n\n").unwrap_or((str_of(&a.input, "question"), ""));
            let r = ui.add(egui::Label::new(RichText::new(name).font(bold(14.5)).color(TEXT())).wrap());
            super::uitest::probe(&format!("approvalskill:{}", a.req_id), &r);
            code_block(ui, body, max_h, &[]);
        }
        crate::connect::NAME => {
            // (what it does there, and all that goes out)
            let t = str_of(&a.input, "question");
            let (_, body) = t.split_once("\n\n").unwrap_or((t, ""));
            let r = ui.add(egui::Label::new(RichText::new(str_of(&a.input, "what")).font(bold(14.5)).color(TEXT())).wrap());
            super::uitest::probe(&format!("approvalapp:{}", a.req_id), &r);
            if !body.is_empty() {
                code_block(ui, body, max_h, &[]);
            }
        }
        crate::screen::NAME => {
            let r = ui.add(egui::Label::new(RichText::new(str_of(&a.input, "what")).font(bold(14.5)).color(TEXT())).wrap());
            super::uitest::probe(&format!("approvalpc:{}", a.req_id), &r);
            egui::ScrollArea::vertical().id_salt(("pcsteps", &a.req_id)).max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(str_of(&a.input, "body")).font(sans(14.0)).color(TEXT())).wrap());
            });
        }
        "research" if a.input["question"].is_string() => {
            let r = ui.add(egui::Label::new(RichText::new(crate::util::str_of(&a.input, "question")).font(sans(15.0)).color(TEXT())).wrap());
            super::uitest::probe(&format!("approvalquestion:{}", a.req_id), &r);
            muted(ui, "It goes to the sources on the Research page. The model gets the checked answer with its quotes, not the pages.", 12.5);
        }
        _ => code_block_in(ui, "json", &pretty(&a.input), max_h, &[]),
    }
}
/// the card for somebody who does not write code: what would happen in everyday words, and why it is asked. The command itself lies behind
/// a press, but only where Vabrik read it whole and it neither deletes nor sends anything (android/src/plain.rs)
fn render_plain(ui: &mut Ui, rc: &mut Rc, a: &Approval, path: &str, what: &str, hide: bool, said: &str) {
    ask_card(a.answer.is_some(), WAIT()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if let Some(allow) = a.answer {
            let what = if what.is_empty() { a.asks.as_ref().map_or("", |x| x[0].trim_end_matches('?')) } else { what };
            answered_line(ui, allow, &format!("You said {}: {}", if allow { "yes" } else { "no" }, what));
            return;
        }
        ui.spacing_mut().item_spacing.y = GAP;
        ui.horizontal(|ui| {
            ui.label(RichText::new(a.asks.as_ref().map_or("May it do this?", |x| &x[0])).font(display(15.5)).color(WAIT()));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(place(rc.home, &a.cwd)).font(sans(12.0)).color(MUTED())).truncate()).on_hover_text(&a.cwd);
            });
        });
        // (a question that says what happens needs no second line of it)
        let r = ui.add(egui::Label::new(RichText::new(a.asks.as_ref().map_or(what, |x| &x[1])).font(bold(15.0)).color(TEXT())).wrap());
        super::uitest::probe(&format!("plain:{}", a.req_id), &r);
        if !said.is_empty() {
            muted(ui, format!("The model says: {}.", said), 13.0);
        }
        for w in &a.warn {
            ui.horizontal_top(|ui| {
                icon(ui, ic::WARNING, 12.5, WARN());
                ui.add(egui::Label::new(RichText::new(w).font(sans(13.0)).color(WARN())).wrap());
            });
        }
        if let Some(n) = &a.node {
            chip(ui, &format!("runs on {} (paired PC)", n), Some(LOGO2()));
        }
        if a.asks.is_none() {
            let why = a.why.as_deref().map_or("this chat asks before every change".to_string(), |w| w.trim_end_matches('.').to_string());
            muted(ui, format!("Why it asks: {}.", why), 13.0);
        }
        // (a change that cannot be shown is never behind a press)
        let edit = matches!(a.tool.as_str(), "edit" | "write");
        let hide = hide && !(edit && approval_view(&a.tool, &a.input).1.is_some());
        let max_h = (rc.screen_h * 0.46).max(160.0);
        let id = Id::new(("plain-more", &a.req_id));
        let mut open = !hide || ui.data(|d| d.get_temp(id)).unwrap_or(false);
        if hide {
            let b = button(ui, true, match (open, edit) { (true, _) => "Hide it", (_, true) => "Show the change", _ => "Show the command" });
            super::uitest::probe(&format!("plainmore:{}", a.req_id), &b);
            if b.clicked() {
                open = !open;
                ui.data_mut(|d| d.insert_temp(id, open));
            }
        }
        if open {
            let r = ui.scope(|ui| card_body(ui, a, path, max_h)).response;
            super::uitest::probe(&format!("plainbody:{}", a.req_id), &r);
        }
        let busy = rc.busy_approvals.contains(&a.req_id);
        ui.horizontal_wrapped(|ui| {
            let b = primary(ui, !busy, a.asks.as_ref().map_or("Yes, this once", |x| &x[2]));
            super::uitest::probe(&format!("allow:{}", a.req_id), &b);
            if b.clicked() {
                rc.actions.push(Action::Approve { req_id: a.req_id.clone(), allow: true });
            }
            if let Some(label) = a.always.as_ref().filter(|_| a.asks.is_none()) {
                let b = button(ui, !busy, if a.here { "Yes, always in this folder" } else { "Yes, always in this project" }).on_hover_text(label);
                super::uitest::probe(&format!("always:{}", a.req_id), &b);
                if b.clicked() {
                    rc.actions.push(Action::Always { req_id: a.req_id.clone() });
                }
            }
            let b = button(ui, !busy, a.asks.as_ref().map_or("No", |x| &x[3]));
            super::uitest::probe(&format!("deny:{}", a.req_id), &b);
            if b.clicked() {
                rc.actions.push(Action::Approve { req_id: a.req_id.clone(), allow: false });
            }
            if a.freer {
                let b = button(ui, !busy, "Ask less in this chat").on_hover_text("Sets this chat to Auto: it works on its own in its folder, and asks before it sends something, deletes work or touches other folders. You can change it beside the message box.");
                super::uitest::probe(&format!("freer:{}", a.req_id), &b);
                if b.clicked() {
                    rc.actions.push(Action::Freer);
                }
            }
        });
        muted(ui, format!("Not sure? Press {}. It then looks for another way, or asks you.", a.asks.as_ref().map_or("No".into(), |x| format!("\"{}\"", x[3]))), 12.5);
    });
}

pub fn render_approval(ui: &mut Ui, rc: &mut Rc, a: &Approval) {
    if a.tool == "secrets" {
        render_secrets(ui, rc, a);
        return;
    }
    if a.tool == crate::question::NAME {
        if a.answer.is_none() {
            super::askcard::render(ui, rc, a);
        }
        return;
    }
    let path = a.input.get("path").or(a.input.get("file_path")).map(js_string).unwrap_or_default();
    if let Some((what, hide, said)) = &a.plain {
        render_plain(ui, rc, a, &path, what, *hide, said);
        return;
    }
    ask_card(a.answer.is_some(), WAIT())
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(allow) = a.answer {
                answered_line(ui, allow, &format!("You {} {} {}", if allow { "allowed" } else { "denied" }, if a.tool == "research" { "the question to the web:" } else { &a.tool }, short_args(&a.input)));
                return;
            }
            let q = match a.tool.as_str() {
                "bash" | "powershell" => "Run this command?".to_string(),
                "edit" => format!("Change {}?", crate::util::basename(&path)),
                "write" => format!("Write {}?", crate::util::basename(&path)),
                "research" => "Ask the web this question?".to_string(),
                crate::timed::NAME => "Plan this for later?".to_string(),
                crate::swarm::NAME => "Start a big round?".to_string(),
                // (another maker comes in with it: that is the question)
                crate::autoteam::NAME if !str_of(&a.input, "letIn").is_empty() => str_of(&a.input, "what").to_string(),
                crate::autoteam::NAME => "Work with this team?".to_string(),
                crate::connect::NAME => format!("Let it do this in {}?", str_of(&a.input, "app")),
                crate::screen::NAME => match str_of(&a.input, "kind") {
                    "steps" => "Let it do these steps?".to_string(),
                    "program" => format!("Let it work in {}?", str_of(&a.input, "app")),
                    _ => format!("Let it do this in {}?", str_of(&a.input, "app")),
                },
                crate::skills::NAME if a.input["changes"] == json!(true) => "Change this skill?".to_string(),
                crate::skills::NAME => "Save this as a skill?".to_string(),
                t => format!("Allow {}?", t),
            };
            ui.spacing_mut().item_spacing.y = GAP;
            ui.horizontal(|ui| {
                ui.label(RichText::new(q).font(display(15.5)).color(WAIT()));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let r = ui.add(egui::Label::new(RichText::new(place(rc.home, &a.cwd)).font(sans(12.0)).color(MUTED())).truncate()).on_hover_text(&a.cwd);
                    super::uitest::probe("approvalplace", &r);
                });
            });
            let max_h = (rc.screen_h * 0.46).max(160.0);
            // (the number can be changed right below: the text goes along with it)
            let at = if a.tool == crate::swarm::NAME { ui.data(|d| d.get_temp::<u64>(egui::Id::new(("swarmstop", &a.req_id)))).zip(a.input["stop"].as_u64()).filter(|(n, was)| n != was) } else { None };
            match at {
                Some((n, was)) => {
                    let mut a = a.clone();
                    a.input["body"] = json!(str_of(&a.input, "body").replace(&crate::swarm::ends_at(was), &crate::swarm::ends_at(n)));
                    card_body(ui, &a, &path, max_h);
                }
                None => card_body(ui, a, &path, max_h),
            }
            if let (crate::swarm::NAME, Some(n)) = (a.tool.as_str(), a.input["stop"].as_u64()) {
                let id = egui::Id::new(("swarmstop", &a.req_id));
                let mut n = ui.data(|d| d.get_temp::<u64>(id)).unwrap_or(n);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Stop at").font(sans(14.0)).color(TEXT()));
                    let r = ui.add(egui::DragValue::new(&mut n).range(5..=100).suffix("% of the week")).on_hover_text("Nothing new starts once so much of this week's limit is used: drag, or click and type");
                    super::uitest::probe(&format!("swarmstop:{}", a.req_id), &r);
                    if r.changed() {
                        ui.data_mut(|d| d.insert_temp(id, n));
                        rc.actions.push(Action::StopAt { pid: str_of(&a.input, "pid").to_string(), n });
                    }
                });
            }
            if let Some((title, text, _)) = &a.own {
                let r = ui.scope(|ui| notice(ui, "error", Some(title), text, &[])).response;
                super::uitest::probe(&format!("own:{}", a.req_id), &r);
            }
            for w in &a.warn {
                ui.horizontal_top(|ui| {
                    icon(ui, ic::WARNING, 12.5, WARN());
                    ui.add(egui::Label::new(RichText::new(w).font(sans(13.0)).color(WARN())).wrap());
                });
            }
            if let Some(n) = &a.node {
                let r = chip(ui, &format!("runs on {} (paired PC)", n), Some(LOGO2()));
                super::uitest::probe(&format!("approvalnode:{}", a.req_id), &r);
            }
            let busy = rc.busy_approvals.contains(&a.req_id);
            // Allow once / Always allow in this project (never offered for what is never automatic) / Deny
            ui.horizontal(|ui| {
                let ab = match &a.own {
                    Some((_, _, yes)) => danger(ui, !busy, yes),
                    None => primary(ui, !busy, if a.tool != crate::autoteam::NAME { "Allow once" } else if str_of(&a.input, "letIn").is_empty() { "Start" } else { "Let it in" }),
                };
                super::uitest::probe(&format!("allow:{}", a.req_id), &ab);
                if ab.clicked() {
                    rc.actions.push(Action::Approve { req_id: a.req_id.clone(), allow: true });
                }
                if let Some(label) = &a.always {
                    let al = button(ui, !busy, if a.tool == crate::connect::NAME { "Always allow this" } else if a.here { "Always allow in this folder" } else { "Always allow in this project" });
                    let al = al.on_hover_text(if a.tool == crate::connect::NAME { "You can take it back under Settings, Add-ons, Connectors".to_string() } else if a.here { "For every chat in this folder. /folder lists what you allowed, and takes it back".to_string() } else { format!("Adds a project rule: {}. You can remove it under Permissions.", label) });
                    super::uitest::probe(&format!("always:{}", a.req_id), &al);
                    if al.clicked() {
                        rc.actions.push(Action::Always { req_id: a.req_id.clone() });
                    }
                }
                let db = if a.tool == crate::autoteam::NAME { button(ui, !busy, if str_of(&a.input, "letIn").is_empty() { "Not like this" } else { "No" }) } else if a.own.is_some() { button(ui, !busy, "Deny") } else { danger(ui, !busy, "Deny") };
                super::uitest::probe(&format!("deny:{}", a.req_id), &db);
                if db.clicked() {
                    rc.actions.push(Action::Approve { req_id: a.req_id.clone(), allow: false });
                }
            });
            if a.freer {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Many of these?").font(sans(12.5)).color(MUTED()));
                    let b = button(ui, !busy, "Ask less in this chat").on_hover_text("Sets this chat to Auto: it works on its own in its folder, with git and downloads. It asks before it sends something, deletes work or touches other folders. You can change it beside the message box.");
                    super::uitest::probe(&format!("freer:{}", a.req_id), &b);
                    if b.clicked() {
                        rc.actions.push(Action::Freer);
                    }
                });
            }
            if let Some(w) = a.why.as_ref().filter(|_| a.own.is_none()) {
                let r = ui.add(egui::Label::new(RichText::new(format!("Auto asks here: {}.", w.trim_end_matches('.'))).font(sans(11.5)).color(MUTED())).wrap());
                super::uitest::probe(&format!("why:{}", a.req_id), &r);
            }
            if let Some(label) = &a.always {
                ui.label(RichText::new(if a.here || a.tool == crate::connect::NAME { format!("\"Always\" means: {}", label) } else { format!("\"Always\" would add the rule: {}", label) }).font(sans(11.5)).color(MUTED()));
            } else if let (Some(n), None, None) = (&a.never, &a.why, &a.own) {
                let r = ui.label(RichText::new(format!("No \"always\" for this one. {}", n)).font(sans(11.5)).color(MUTED()));
                super::uitest::probe(&format!("never:{}", a.req_id), &r);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(d: &[(char, String)]) -> String {
        d.iter().map(|(_, l)| l.as_str()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn approval_cards_show_every_providers_change() {
        // Pi
        let (d, w) = approval_view("edit", &json!({"path": "a.py", "oldText": "x = 1", "newText": "x = 2"}));
        assert!(w.is_none() && text(&d).contains("- x = 1") && text(&d).contains("+ x = 2"));
        // Claude Code Edit (old_string / new_string) and MultiEdit
        let (d, w) = approval_view("edit", &json!({"file_path": "a.py", "old_string": "def f():", "new_string": "def g():"}));
        assert!(w.is_none() && text(&d).contains("- def f():") && text(&d).contains("+ def g():"), "{:?}", d);
        let (d, w) = approval_view("edit", &json!({"file_path": "a.py", "edits": [{"old_string": "a", "new_string": "b"}, {"old_string": "c", "new_string": "d"}]}));
        assert!(w.is_none() && text(&d).contains("- c") && text(&d).contains("+ d"));
        // Antigravity CLI
        let (d, w) = approval_view("edit", &json!({"TargetFile": "a.py", "ReplacementChunks": [{"TargetContent": "old line", "ReplacementContent": "new line"}]}));
        assert!(w.is_none() && text(&d).contains("- old line") && text(&d).contains("+ new line"));
        // writes: content / CodeContent
        let (d, w) = approval_view("write", &json!({"file_path": "n.txt", "content": "hello\nworld"}));
        assert!(w.is_none() && text(&d).contains("+ world"));
        let (d, w) = approval_view("write", &json!({"TargetFile": "n.txt", "CodeContent": "gem"}));
        assert!(w.is_none() && text(&d).contains("+ gem"));
        // nothing displayable: a loud warning, never a silent empty diff
        assert!(approval_view("edit", &json!({"file_path": "a.py", "mystery": 1})).1.is_some());
        assert!(approval_view("edit", &json!({"file_path": "a.py", "old_string": "", "new_string": ""})).1.is_some());
        assert!(approval_view("write", &json!({"file_path": "a.py"})).1.is_some());
        assert!(approval_view("edit", &json!({"edits": [{"old_string": "a", "new_string": "b"}, {"weird": 1}]})).1.is_some());
    }

    /// a chat of 1500 turns: the page keeps its height while most of it is not laid out, and a frame stays cheap
    #[test]
    fn long_chats_draw_only_what_is_seen() {
        let hist: Vec<Value> = (0..1500)
            .flat_map(|i| {
                [
                    json!({"role": "user", "text": format!("Question {} about the parser and its tables", i)}),
                    json!({"role": "assistant", "blocks": [
                        {"type": "thinking", "text": "considering the options"},
                        {"type": "toolCall", "id": format!("t{}", i), "name": "read", "args": {"path": "src/a.rs"}},
                        {"type": "text", "text": "## Answer\n\nThe **parser** reads `tokens` one by one.\n\n- first\n- second\n\n```rust\nfn main() {}\n```\n\n".repeat(1 + i % 3)}]}),
                ]
            })
            .collect();
        let mut conv = Conv::default();
        conv.load_history(&hist);
        let ctx = egui::Context::default();
        super::super::theme::setup(&ctx);
        let busy = HashSet::new();
        let frame = |t: f64| -> (f32, std::time::Duration) {
            let mut full = 0.0;
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 800.0))), time: Some(t), ..Default::default() };
            let t0 = std::time::Instant::now();
            let mut out = ctx.run_ui(input, |ui| {
                let o = egui::ScrollArea::vertical().id_salt("c").stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    let mut rc = Rc { sid: "s", home: std::path::Path::new("C:/ws"), state: std::path::Path::new("C:/none"), flash: None, actions: vec![], back: false, nocode: false, busy_approvals: &busy, screen_h: 800.0, now: t, orch_unverified: None, flags: vec![], spoken: None };
                    render(ui, &conv, &mut rc);
                });
                full = o.content_size.y;
            });
            let took = t0.elapsed();
            out.textures_delta.clear();
            (full, took)
        };
        let (h1, first) = frame(0.0);
        let _ = frame(0.1);
        let (h2, next) = (2..12).map(|i| frame(i as f64 / 10.0)).min_by_key(|x| x.1).unwrap();
        println!("long chat: {} px, first frame {:?}, later frames {:?}", h1, first, next);
        assert!((h1 - h2).abs() < 2.0, "the page changed its height: {} then {}", h1, h2);
        assert!(next * 5 < first, "later frames are not cheaper: {:?} vs {:?}", next, first);
    }
}
