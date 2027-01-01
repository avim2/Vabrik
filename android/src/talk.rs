// A chat as the phone keeps it: what the PC said is in it, and what came live since. No drawing here (chat.rs draws it).
// The PC numbers what it sends (`seq`), so what is already in the picture is not added to it a second time.
use crate::flow::Flow;
use crate::steps::{self, Did};
use serde_json::{json, Value};

/// how much a chat may do without asking, as this app calls it. (The PC says it in two words: a phone from before reads Auto+ as Auto)
pub fn free_word(v: &Value) -> String {
    if v["plus"] == json!(true) { "auto+".into() } else if v["itself"] == json!(true) { "itself".into() } else { v["free"].as_str().unwrap_or("").to_string() }
}

/// a file of a message
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Att {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub bytes: u64,
    /// the PC has a picture of it
    pub pic: bool,
    /// how wide and high it is, of a picture a model made
    pub size: (u32, u32),
    /// how long a film is, in seconds
    pub secs: Option<f64>,
    /// when a file that a model made was written: made again under its name it is another one (0: a PC that does not say)
    pub when: u64,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Model {
    pub provider: String,
    pub id: String,
    pub label: String,
}
impl Model {
    pub fn of(v: &Value) -> Option<Model> {
        let g = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let m = Model { provider: g("provider"), id: g("id"), label: g("label") };
        (!m.id.is_empty() || !m.label.is_empty()).then(|| Model { label: if m.label.is_empty() { m.id.clone() } else { m.label.clone() }, ..m })
    }
}
pub enum Item {
    User { text: String, files: Vec<Att> },
    /// what a model says. `done`: no more words come
    Text { text: String, flow: Flow, done: bool },
    /// what it does between two things it says. `out`: its thoughts, or what the tool answered
    Step { id: String, did: Did, out: String, done: bool },
    Page { id: String, title: String, n: u64, kind: String },
    /// files the model made, under the answer that names them
    Made(Vec<Att>),
    /// another model goes on from here
    By(String),
    Source { title: String, url: String, words: String },
    Notice { text: String, bad: bool },
    /// a question of the model, and what the owner answered
    Asked { q: String, a: String },
    /// asked and answered beside the work. `then`: what becomes of the message ("in", "stop", "later", or nothing)
    Aside { id: String, q: String, a: String, bad: bool, then: String, side: crate::steps::Beside },
    /// the owner stopped the answer here
    Stopped,
    /// how many files the answer above changed. `at`: which message it answers
    /// `saved`: its owner does not write code, so it says that the work is saved, and no numbers of lines
    Changed { at: u64, files: u64, plus: u64, minus: u64, saved: bool },
}
/// a message on its way: the model it is for is not ready yet, or could not be started
pub struct Waiting {
    pub text: String,
    pub files: Vec<Att>,
    pub why: String,
    pub failed: bool,
}
/// this is the work of a role of a team, or of a chat's own subagent: it is there to be read
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Worker {
    pub id: String,
    /// "working", "queued", "done", "failed" ...
    pub status: String,
    /// the chat that gave it the work
    pub parent: String,
}
#[derive(Default)]
pub struct Talk {
    pub sid: String,
    pub title: String,
    pub items: Vec<Item>,
    pub working: bool,
    /// lines the PC has, of which these may be the last
    pub total: u64,
    pub model: Option<Model>,
    pub thinking: String,
    pub levels: Vec<String>,
    /// how much it may do without asking (compose.rs FREE), and why it cannot have Auto or Auto+
    pub free: String,
    pub no_auto: Option<String>,
    pub no_plus: Option<String>,
    /// its owner does not write code: one mode, "Works by itself", takes the place of Manual, Edits and Auto (the PC's alone.rs)
    pub nocode: bool,
    pub project: Option<String>,
    pub project_name: String,
    pub worker: Option<Worker>,
    /// what its menu asks about, as a row of the lists has it: for one that stands in none of them here
    pub row: Value,
    /// what its context holds and can hold, in tokens; None: the PC does not say (one from before 0.1.2)
    pub ctx: Option<(u64, u64)>,
    pub waiting: Option<Waiting>,
    /// messages that go when the model is done, and whether "now" means that it is stopped for them
    pub queue: Vec<Queued>,
    /// sent from here a moment ago, and not yet heard back from the PC
    pub sent: Option<(String, Vec<Att>)>,
    /// a likely next message, for the empty box; and whether the PC is still to be asked for one (src/suggest.rs)
    pub suggest: Option<String>,
    pub wants: bool,
    /// up to which event this picture goes. 0: the PC is from before they had numbers
    seq: u64,
    by: String,
    /// the answers that began here, by the time of their message, and where they begin in `items`
    began: Vec<(u64, usize)>,
    /// how high each of `items` was when it was last drawn (chat.rs)
    pub high: Vec<High>,
    /// the piece that a dot of the timeline led to; `far`: it lies further back than what the PC sends
    pub here: Option<usize>,
    pub far: bool,
}
/// how high a piece of the talk is, as long as its `stamp` stays what it was, and which piece comes after it
type Stamp = (std::mem::Discriminant<Item>, usize, i32);
#[derive(Default, Clone, Copy)]
pub struct High {
    pub stamp: Option<Stamp>,
    pub h: f32,
    pub next: usize,
}

fn g<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}
fn atts(v: &Value) -> Vec<Att> {
    listed(&v["files"])
}
fn listed(v: &Value) -> Vec<Att> {
    let l = v.as_array().cloned().unwrap_or_default();
    l.iter()
        .map(|f| match f {
            // (a PC from before previews names them only)
            Value::String(n) => Att { id: String::new(), name: n.clone(), kind: "other".into(), bytes: 0, pic: false, size: (0, 0), secs: None, when: 0 },
            f => Att { when: f["when"].as_u64().unwrap_or(0), id: g(f, "id").into(), name: g(f, "name").into(), kind: g(f, "kind").into(), bytes: f["bytes"].as_u64().unwrap_or(0), pic: f["pic"] == json!(true), size: (f["w"].as_u64().unwrap_or(0) as u32, f["h"].as_u64().unwrap_or(0) as u32), secs: f["secs"].as_f64() },
        })
        .collect()
}
/// a message in the queue of a chat
#[derive(Clone, Debug, PartialEq)]
pub struct Queued {
    pub id: String,
    pub text: String,
    pub files: Vec<Att>,
    /// it is on its way: nothing can be done with it any more
    pub now: bool,
    /// sent now, it stops the model; else the model takes it in at its next step
    pub stops: bool,
}
fn queued(v: &Value) -> Vec<Queued> {
    let all = g(v, "how") == "stop";
    v["list"].as_array().into_iter().flatten().map(|m| Queued { id: g(m, "id").into(), text: g(m, "text").into(), files: atts(m), now: m["now"] == json!(true), stops: m["stop"].as_bool().unwrap_or(all) }).collect()
}
fn waiting(v: &Value) -> Option<Waiting> {
    v.is_object().then(|| Waiting { text: g(v, "text").into(), files: atts(v), why: g(v, "why").into(), failed: v["failed"] == json!(true) })
}

impl Talk {
    pub fn suggested(&mut self, v: &Value) {
        if let Some(t) = v["text"].as_str().filter(|t| !self.working && !t.is_empty()) {
            self.suggest = Some(t.into());
        }
    }
    /// ask the PC for one now? Once for each answer
    pub fn wants_one(&mut self, empty: bool) -> bool {
        empty && !self.working && std::mem::take(&mut self.wants)
    }
    /// the PC's picture of a chat
    pub fn of(v: &Value) -> Talk {
        let mut t = Talk {
            sid: g(v, "sid").into(),
            title: v["title"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or("Chat").into(),
            total: v["total"].as_u64().unwrap_or(0),
            far: v["far"] == json!(true),
            seq: v["seq"].as_u64().unwrap_or(0),
            waiting: waiting(&v["waiting"]),
            queue: queued(&v["queue"]),
            wants: v["streaming"] != json!(true) && !v["worker"].is_object(),
            row: if v["archived"].is_boolean() { json!({"id": v["sid"], "title": v["title"], "project": v["project"], "archived": v["archived"], "pinned": v["pinned"], "subagents": v["helpers"]}) } else { Value::Null },
            worker: v["worker"].is_object().then(|| Worker { id: g(&v["worker"], "id").into(), status: g(&v["worker"], "status").into(), parent: g(&v["worker"], "parent").into() }),
            ..Default::default()
        };
        t.set(v);
        // (a message can come a moment after the point before it)
        let marks: Vec<&Value> = v["changed"].as_array().into_iter().flatten().collect();
        let (mut before, mut open) = (0, None);
        for h in v["history"].as_array().into_iter().flatten() {
            let from = t.items.len();
            match g(h, "role") {
                "user" => {
                    if let Some(at) = h["at"].as_u64() {
                        if let Some(m) = marks.iter().rev().find(|m| m["at"].as_u64().is_some_and(|x| x <= at && x >= before)) {
                            t.items.extend(open.replace(m).and_then(|m| changed(m)));
                            t.began.push((m["at"].as_u64().unwrap_or(0), t.items.len()));
                        }
                        before = at;
                    }
                    t.items.extend(clock(h));
                    t.items.push(said(h));
                }
                "assistant" => {
                    t.told_by(&h["by"]);
                    let partial = h["partial"] == json!(true);
                    for b in h["blocks"].as_array().into_iter().flatten() {
                        match g(b, "type") {
                            "thinking" => t.think(g(b, "text")),
                            "toolCall" => t.step(g(b, "id"), g(b, "name"), &b["args"]),
                            _ => {
                                let x = g(b, "text");
                                if !x.trim().is_empty() {
                                    t.items.push(Item::Text { text: x.into(), flow: Flow::whole(x), done: true });
                                }
                            }
                        }
                        if b["here"] == json!(true) {
                            t.here = t.items.len().checked_sub(1);
                        }
                    }
                    if partial {
                        match t.items.last_mut() {
                            Some(Item::Text { done, .. }) => *done = false,
                            Some(Item::Step { done, did, .. }) if did.tool.is_empty() => *done = false,
                            _ => {}
                        }
                    } else {
                        t.end_thought();
                    }
                    t.made(h);
                    t.ended(h);
                }
                "toolResult" => t.result(h),
                "aside" => t.aside(h),
                "notice" => t.items.push(Item::Notice { text: g(h, "text").into(), bad: g(h, "level") == "error" }),
                _ => {}
            }
            // (a message of the owner's: the words themselves, not what stands before them)
            if h["here"] == json!(true) && t.items.len() > from {
                t.here = Some(t.items.len() - 1);
            }
        }
        t.items.extend(open.and_then(|m| changed(m)));
        for x in v["sources"].as_array().into_iter().flatten() {
            t.items.push(Item::Source { title: g(x, "title").into(), url: g(x, "url").into(), words: g(x, "words").into() });
        }
        t.working = v["streaming"] == json!(true);
        if !t.working {
            t.rest();
        }
        t
    }
    /// what the next message goes to (a transcript, or the answer to chat_set)
    pub fn set(&mut self, v: &Value) {
        if let Some(m) = Model::of(&v["model"]) {
            self.model = Some(m);
        }
        if let Some(x) = v["thinking"].as_str() {
            self.thinking = x.into();
        }
        if let Some(l) = v["levels"].as_array() {
            self.levels = l.iter().filter_map(|x| x.as_str().map(String::from)).collect();
        }
        if v["free"].is_string() {
            self.free = free_word(v);
            self.no_auto = v["noAuto"].as_str().map(String::from);
            self.no_plus = v["noPlus"].as_str().map(String::from);
            self.nocode = v["nocode"] == json!(true);
        } else if let Some(x) = v["auto"].as_bool() {
            // (a Vabrik from before)
            self.free = if x { "edits" } else { "manual" }.into();
        }
        if let Some(x) = v["project"].as_str() {
            self.project = Some(x.into());
            self.project_name = g(v, "projectName").into();
        }
        self.count(&v["ctx"]);
    }
    fn count(&mut self, v: &Value) {
        if let (Some(n), Some(w)) = (v["tokens"].as_u64(), v["window"].as_u64().filter(|w| *w > 0)) {
            self.ctx = Some((n, w));
        }
    }
    /// how full its context is, from 0 to 1
    pub fn full(&self) -> Option<f32> {
        self.ctx.map(|(n, w)| (n as f32 / w as f32).min(1.0))
    }
    /// a file of one of its messages
    pub fn file(&self, id: &str) -> Option<Att> {
        self.items.iter().rev().find_map(|i| if let Item::User { files, .. } = i { files.iter().find(|f| !id.is_empty() && f.id == id).cloned() } else { None })
    }
    /// a file that a model made in this chat
    pub fn made_file(&self, id: &str) -> Option<Att> {
        self.items.iter().rev().find_map(|i| if let Item::Made(l) = i { l.iter().find(|f| !id.is_empty() && f.id == id).cloned() } else { None })
    }
    /// the pictures that belong together with this one, in their order: those of the same message, or of the whole answer (compose.rs, photo)
    pub fn beside(&self, of: &str, id: &str) -> Vec<String> {
        let kind = of.split(':').next().unwrap_or("");
        let mut l: Vec<String> = vec![];
        for i in &self.items {
            match i {
                Item::User { files, .. } => {
                    // (what was gathered is the answer before this message)
                    if l.iter().any(|x| x == id) {
                        return l;
                    }
                    l.clear();
                    let own: Vec<String> = files.iter().filter(|f| f.pic && !f.id.is_empty()).map(|f| f.id.clone()).collect();
                    if kind == "sid" && own.iter().any(|x| x == id) {
                        return own;
                    }
                }
                Item::Made(files) if kind == "made" => l.extend(files.iter().filter(|f| f.pic && f.kind == "picture").map(|f| f.id.clone())),
                Item::Step { did, .. } if kind == "seen" => {
                    for p in &did.pics {
                        if !l.contains(&p.0) {
                            l.push(p.0.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        if l.iter().any(|x| x == id) { l } else { vec![] }
    }
    /// a message left this device: it shows at once, and stays until the PC says it is in the chat
    pub fn say(&mut self, text: &str, files: Vec<Att>) {
        self.sent = Some((text.into(), files));
    }
    /// this picture takes the place of `old` (the link was gone, or the app was away)
    pub fn after(mut self, old: Option<Talk>) -> Talk {
        let mut old = old.filter(|o| o.sid == self.sid);
        self.high = old.as_mut().map(|o| std::mem::take(&mut o.high)).unwrap_or_default();
        // (not every model's program writes down that it was stopped)
        let last = |t: &Talk| t.items.iter().rev().find_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None });
        if !self.working && old.as_ref().is_some_and(|o| o.is_stopped() && last(o) == last(&self)) {
            self.stopped();
        }
        if let Some((text, files)) = old.and_then(|o| o.sent) {
            let there = self.items.iter().rev().take(12).any(|i| matches!(i, Item::User { text: x, .. } if x.trim() == text.trim()))
                || self.waiting.as_ref().is_some_and(|w| w.text.trim() == text.trim())
                || self.queue.iter().any(|q| q.text.trim() == text.trim());
            if !there {
                self.sent = Some((text, files));
            }
        }
        self
    }
    /// how a model's words ended. "aborted" is the owner's own Stop, here or on the PC: no error, whatever the model's program
    /// calls it. (The PC itself stops only helpers, whose chats do not open here)
    fn ended(&mut self, v: &Value) {
        if g(v, "stopReason") == "aborted" {
            self.stopped();
        } else if let Some(x) = v["error"].as_str().filter(|x| !x.is_empty()) {
            self.items.push(Item::Notice { text: x.into(), bad: true });
        }
    }
    /// said once for each message of the owner
    fn stopped(&mut self) {
        if !self.is_stopped() {
            self.items.push(Item::Stopped);
        }
    }
    /// what the height of a piece depends on: how much is in it, and how wide it is. None: it still changes
    pub fn stamp(&self, i: usize, width: f32) -> Option<Stamp> {
        let size = match &self.items[i] {
            Item::Text { text, flow, done } => (*done && !flow.going()).then_some(text.len())?,
            Item::User { text, files } => text.len() + files.len(),
            Item::Step { .. } => {
                let l = self.items[i..].iter().map_while(|x| if let Item::Step { out, done, .. } = x { Some((out.len(), *done)) } else { None });
                l.map(|(n, done)| done.then_some(n + 1)).sum::<Option<usize>>()?
            }
            Item::Source { .. } => self.items[i..].iter().take_while(|x| matches!(x, Item::Source { .. })).count(),
            Item::Notice { text, .. } => text.len(),
            Item::Asked { q, a } | Item::Aside { q, a, .. } => q.len() + a.len(),
            Item::Made(l) => l.len(),
            Item::Page { .. } | Item::By(_) | Item::Stopped | Item::Changed { .. } => 0,
        };
        Some((std::mem::discriminant(&self.items[i]), size, (width * 8.0) as i32))
    }
    fn is_stopped(&self) -> bool {
        self.items.iter().rev().take_while(|i| !matches!(i, Item::User { .. })).any(|i| matches!(i, Item::Stopped))
    }

    fn told_by(&mut self, v: &Value) {
        let Some(m) = Model::of(v) else { return };
        if !self.by.is_empty() && self.by != m.label {
            self.items.push(Item::By(m.label.clone()));
        }
        self.by = m.label;
    }
    fn think(&mut self, x: &str) {
        if x.trim().is_empty() {
            return;
        }
        self.items.push(Item::Step { id: String::new(), did: Did::default(), out: x.into(), done: false });
    }
    fn step(&mut self, id: &str, name: &str, args: &Value) {
        self.end_thought();
        self.items.push(Item::Step { id: id.into(), did: Did::of(name, args), out: String::new(), done: false });
    }
    /// the answer finds the line that its question began
    fn aside(&mut self, v: &Value) {
        let bad = v["error"].is_string();
        let new = Item::Aside { id: g(v, "id").into(), q: g(v, "q").into(), a: g(v, if bad { "error" } else { "a" }).into(), bad, then: g(v, "then").into(), side: crate::steps::beside(v) };
        match self.items.iter().rposition(|i| matches!(i, Item::Aside { id, .. } if id == g(v, "id"))) {
            Some(n) => self.items[n] = new,
            // (words that still come belong to the work: they go on under it as a piece of their own)
            None => {
                self.rest();
                self.items.push(new);
            }
        }
    }
    fn end_thought(&mut self) {
        for i in self.items.iter_mut().rev().take(3) {
            match i {
                Item::Step { did, done, .. } if did.tool.is_empty() => *done = true,
                Item::Text { done, .. } => *done = true,
                _ => {}
            }
        }
    }
    /// a tool answered
    /// the pictures that a step looked at
    fn looked(&mut self, v: &Value) {
        let l: Vec<(String, u32, u32)> = v["pics"].as_array().into_iter().flatten().map(|p| (g(p, "id").into(), p["w"].as_u64().unwrap_or(1) as u32, p["h"].as_u64().unwrap_or(1) as u32)).collect();
        if let Some(Item::Step { did, .. }) = self.items.iter_mut().rev().find(|i| matches!(i, Item::Step { id, .. } if !id.is_empty() && id == g(v, "id"))) {
            did.pics = l;
        }
    }
    fn result(&mut self, v: &Value) {
        let (id, name) = (g(v, "id"), g(v, "name"));
        let bad = v["isError"] == json!(true);
        let mine = |i: &Item| matches!(i, Item::Step { id: x, did, done: false, .. } if !did.tool.is_empty() && if id.is_empty() { did.tool == name } else { x == id });
        match self.items.iter().position(mine) {
            Some(i) => {
                if let Item::Step { did, out, done, .. } = &mut self.items[i] {
                    (*out, *done, did.failed) = (g(v, "text").into(), true, bad);
                    // (the owner said no: it never ran)
                    did.not = bad && g(v, "text").starts_with("The user denied");
                }
            }
            None => self.items.push(Item::Step { id: id.into(), did: Did { failed: bad, ..Did::of(name, &Value::Null) }, out: g(v, "text").into(), done: true }),
        }
        // (what was asked stands in the chat like what both of them say, in place of the step)
        if let Some(i) = self.items.iter().rposition(|i| matches!(i, Item::Step { id: x, did, .. } if x == id && crate::steps::asks(&did.tool))).filter(|_| !bad) {
            let q = if let Item::Step { did, .. } = &self.items[i] { did.on.clone() } else { String::new() };
            if let Some((q, a)) = crate::steps::asked("ask_owner", &json!({"question": q}), g(v, "text")) {
                self.items[i] = Item::Asked { q, a };
            }
        }
        if v["pics"].is_array() {
            self.looked(v);
        }
        let p = &v["page"];
        if p.is_object() && !bad {
            self.items.push(Item::Page { id: g(p, "id").into(), title: g(p, "title").into(), n: p["n"].as_u64().unwrap_or(1), kind: g(p, "kind").into() });
        }
    }
    /// the files an answer names: under the last words of it. A file that an earlier answer to the same message has named moves here
    fn made(&mut self, v: &Value) {
        let l: Vec<Att> = listed(&v["made"]).into_iter().filter(|f| !f.id.is_empty()).collect();
        if l.is_empty() {
            return;
        }
        let from = self.items.iter().rposition(|i| matches!(i, Item::User { .. })).map_or(0, |i| i + 1);
        for i in &mut self.items[from..] {
            if let Item::Made(m) = i {
                m.retain(|f| !l.iter().any(|x| x.id == f.id));
            }
        }
        let at = self.items[from..].iter().rposition(|i| matches!(i, Item::Text { .. })).map_or(self.items.len(), |i| from + i + 1);
        self.put(at, Item::Made(l));
        self.less(|i| matches!(i, Item::Made(m) if m.is_empty()));
    }
    /// one more piece at this place. What stands from there on moves down, also the place a dot of the timeline led to
    fn put(&mut self, at: usize, i: Item) {
        self.items.insert(at, i);
        for n in self.began.iter_mut().map(|b| &mut b.1).chain(self.here.as_mut()).filter(|n| **n >= at) {
            *n += 1;
        }
    }
    /// pieces go, and what stands under them moves up
    fn less(&mut self, gone: impl Fn(&Item) -> bool) {
        let items = &self.items;
        let up = |n: usize| n - items[..n.min(items.len())].iter().filter(|i| gone(i)).count();
        self.here = self.here.map(up);
        for b in self.began.iter_mut() {
            b.1 = up(b.1);
        }
        self.items.retain(|i| !gone(i));
    }
    /// a chat that goes on for ever: the oldest pieces are not kept. (Longer where a dot of the timeline led far back)
    fn short(&mut self) {
        const GO: usize = 150;
        if self.items.len() > if self.here.is_some() { 1500 } else { 600 } {
            self.items.drain(..GO);
            self.here = self.here.and_then(|h| h.checked_sub(GO));
            self.began.retain_mut(|b| b.1.checked_sub(GO).map(|n| b.1 = n).is_some());
        }
    }
    /// nothing is under way any more
    fn rest(&mut self) {
        for i in self.items.iter_mut() {
            if let Item::Step { done, .. } | Item::Text { done, .. } = i {
                *done = true;
            }
        }
    }

    /// a live event of this chat
    pub fn on(&mut self, e: &Value) {
        if g(e, "sid") != self.sid {
            return;
        }
        if let Some(n) = e["seq"].as_u64() {
            if n <= self.seq {
                return;
            }
            self.seq = n;
        }
        match g(e, "t") {
            "ctx" => self.count(e),
            "changed" => {
                let at = e["at"].as_u64().unwrap_or(0);
                match (changed(e), self.began.iter().position(|b| b.0 == at)) {
                    (_, None) => self.began.push((at, self.items.len())),
                    (Some(i), Some(n)) => {
                        // under its answer, also when the next message is there already
                        let from = (self.began[n].1 + 1).min(self.items.len());
                        let to = self.items[from..].iter().position(|x| matches!(x, Item::User { .. })).map_or(self.items.len(), |p| from + p);
                        self.put(to, i);
                    }
                    _ => {}
                }
            }
            "user" => {
                let text = g(e, "text");
                self.sent = None;
                (self.suggest, self.wants) = (None, false);
                self.waiting = None;
                // (a PC without numbers: the picture it sent a moment ago may have it already)
                let twice = e["seq"].is_null() && matches!(self.items.last(), Some(Item::User { text: x, .. }) if x == text);
                if !twice {
                    self.rest();
                    self.items.extend(clock(e));
                    self.items.push(said(e));
                    self.total += 1;
                }
            }
            "suggest" => self.suggested(e),
            "queue" => {
                self.queue = queued(&e["queue"]);
                let there = |t: &str| self.queue.iter().any(|q| q.text.trim() == t.trim());
                if self.sent.as_ref().is_some_and(|x| there(&x.0)) {
                    self.sent = None;
                }
            }
            "waiting" => {
                self.waiting = waiting(&e["waiting"]);
                if self.waiting.is_some() {
                    self.sent = None;
                }
            }
            "msg_start" => {
                self.end_thought();
                self.told_by(&e["by"]);
            }
            "delta" => {
                let x = g(e, "delta");
                let thought = e["kind"] == json!("thinking");
                match self.items.last_mut() {
                    Some(Item::Text { text, done: false, .. }) if !thought => text.push_str(x),
                    Some(Item::Step { did, out, done: false, .. }) if thought && did.tool.is_empty() => out.push_str(x),
                    _ if x.trim().is_empty() => {}
                    _ => {
                        self.end_thought();
                        if thought {
                            self.think(x);
                        } else {
                            self.items.push(Item::Text { text: x.trim_start().into(), flow: Flow::default(), done: false });
                        }
                    }
                }
            }
            "toolcall" => self.step(g(e, "id"), g(e, "name"), &e["args"]),
            "msg_end" => {
                self.end_thought();
                self.ended(e);
            }
            "tool_now" => {
                let id = g(e, "id");
                if let Some(Item::Step { did, .. }) = self.items.iter_mut().rev().find(|i| matches!(i, Item::Step { id: x, done: false, .. } if x == id && !id.is_empty())) {
                    did.on = steps::at(&did.on, g(e, "text"));
                }
            }
            "tool_end" => self.result(e),
            "tool_pics" => self.looked(e),
            "aside" => self.aside(e),
            "made" => self.made(e),
            // (the picture of a film: its card changes where it stands)
            "made_more" => {
                let l = listed(&e["made"]);
                for f in self.items.iter_mut().filter_map(|i| if let Item::Made(m) = i { Some(m) } else { None }).flatten() {
                    if let Some(n) = l.iter().find(|x| x.id == f.id) {
                        *f = n.clone();
                    }
                }
            }
            "working" => {
                self.working = e["on"] == json!(true);
                (self.suggest, self.wants) = (None, !self.working && e["aborted"] != json!(true));
                if !self.working {
                    self.rest();
                    // (a model whose program is ended says nothing about it itself)
                    if e["aborted"] == json!(true) {
                        self.stopped();
                    }
                }
            }
            "notice" | "error" => self.items.push(Item::Notice { text: g(e, "text").into(), bad: g(e, "t") == "error" || e["level"] == json!("error") }),
            _ => {}
        }
        self.short();
    }
}

/// what the owner said. For a device that shows no files the PC names them in the words too: here they are in view already
fn changed(m: &Value) -> Option<Item> {
    let n = |k: &str| m[k].as_u64().unwrap_or(0);
    (n("files") > 0).then(|| Item::Changed { at: n("at"), files: n("files"), plus: n("plus"), minus: n("minus"), saved: m["plain"] == json!(true) })
}
/// above a message that a schedule sent, not the owner: which one
fn clock(e: &Value) -> Option<Item> {
    e["sent"].as_str().map(|t| Item::Notice { text: t.into(), bad: false })
}
fn said(e: &Value) -> Item {
    let (mut text, files) = (g(e, "text"), atts(e));
    if !files.is_empty() {
        if let Some(i) = text.rfind("Attached: ").filter(|i| *i == 0 || text[..*i].ends_with("\n\n")) {
            if text[i + 10..] == files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ") {
                text = text[..i].trim_end();
            }
        }
    }
    Item::User { text: text.into(), files }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(seq: u64, t: &str, more: Value) -> Value {
        let mut e = json!({"t": t, "sid": "s-1"});
        if seq > 0 {
            e["seq"] = json!(seq);
        }
        for (k, v) in more.as_object().into_iter().flatten() {
            e[k] = v.clone();
        }
        e
    }
    fn users(t: &Talk) -> usize {
        t.items.iter().filter(|i| matches!(i, Item::User { .. })).count()
    }

    /// the card of a file stands once for each message, under the last words that name it, live as in the history
    #[test]
    fn a_made_file_has_one_card() {
        let f = json!([{"id": "m1", "name": "a.apk", "kind": "other", "bytes": 5}]);
        let names = |t: &Talk| -> Vec<String> {
            t.items.iter().map(|i| match i { Item::User { .. } => "user".into(), Item::Text { text, .. } => text.clone(), Item::Step { .. } => "step".into(), Item::Made(l) => l.iter().map(|f| f.id.clone()).collect::<Vec<_>>().join(","), _ => "?".into() }).collect()
        };
        let mut t = Talk::of(&json!({"sid": "s-1", "seq": 1, "history": [{"role": "user", "text": "make it"},
            {"role": "assistant", "blocks": [{"type": "text", "text": "first"}, {"type": "toolCall", "id": "t1", "name": "bash", "args": {}}], "made": f}]}));
        assert_eq!(names(&t), ["user", "first", "m1", "step"]);
        t.on(&ev(2, "delta", json!({"kind": "text", "delta": "second"})));
        t.on(&ev(3, "msg_end", json!({})));
        t.on(&ev(4, "made", json!({"made": f})));
        assert_eq!(names(&t), ["user", "first", "step", "second", "m1"]);
        // the next message's answer has its own
        t.on(&ev(5, "user", json!({"text": "again"})));
        t.on(&ev(6, "delta", json!({"kind": "text", "delta": "third"})));
        t.on(&ev(7, "made", json!({"made": f})));
        assert_eq!(names(&t), ["user", "first", "step", "second", "m1", "user", "third", "m1"]);
        // the still of a film comes later: the card changes where it stands, and no other does
        let still = |t: &Talk| -> Vec<bool> { t.items.iter().filter_map(|i| if let Item::Made(l) = i { Some(l[0].size.0 > 0) } else { None }).collect() };
        t.on(&ev(70, "made_more", json!({"made": [{"id": "m9", "name": "b.webm", "kind": "video", "bytes": 5, "w": 1280, "h": 704, "secs": 5}]})));
        assert_eq!(still(&t), [false, false]);
        t.on(&ev(71, "made_more", json!({"made": [{"id": "m1", "name": "a.apk", "kind": "video", "bytes": 5, "w": 1280, "h": 704, "secs": 5}]})));
        assert_eq!((still(&t), names(&t).len()), (vec![true, true], 8));
        // what a schedule sent says so above it, from the history and as it comes
        let clock = |t: &Talk| t.items.windows(2).filter(|w| matches!(&w[0], Item::Notice { text, bad: false } if text == "Sent by a schedule: Every day at 9:00") && matches!(&w[1], Item::User { .. })).count();
        assert_eq!(clock(&t), 0);
        t.on(&ev(80, "user", json!({"text": "Look", "sent": "Sent by a schedule: Every day at 9:00"})));
        assert_eq!(clock(&t), 1);
        assert_eq!(clock(&Talk::of(&json!({"sid": "s", "history": [{"role": "user", "text": "Look", "sent": "Sent by a schedule: Every day at 9:00"}]}))), 1);
    }
    /// what an answer changed stands under that answer, read from the PC as well as while it is watched
    #[test]
    fn what_an_answer_changed_stands_under_it() {
        let names = |t: &Talk| -> Vec<String> {
            t.items.iter().map(|i| match i { Item::User { text, .. } | Item::Text { text, .. } => text.clone(), Item::Changed { at, files, .. } => format!("{}:{}", at, files), _ => "?".into() }).collect()
        };
        let a = |x: &str| json!({"role": "assistant", "blocks": [{"type": "text", "text": x}]});
        let u = |x: &str, at: u64| json!({"role": "user", "text": x, "at": at});
        let pic = json!({"sid": "s-1", "seq": 1, "history": [u("one", 101), a("first"), u("two", 203), a("second"), u("three", 300), a("third")],
            "changed": [{"at": 100, "files": 2, "plus": 5, "minus": 1}, {"at": 200, "files": 0}, {"at": 300, "files": 1, "plus": 1, "minus": 0}]});
        let mut t = Talk::of(&pic);
        assert_eq!(names(&t), ["one", "first", "100:2", "two", "second", "three", "third", "300:1"]);
        t.on(&ev(2, "changed", json!({"at": 400})));
        t.on(&ev(3, "user", json!({"text": "four"})));
        t.on(&ev(4, "delta", json!({"kind": "text", "delta": "fourth"})));
        t.on(&ev(5, "changed", json!({"at": 500})));
        t.on(&ev(6, "user", json!({"text": "five"})));
        // (the numbers come a moment later than the next message)
        t.on(&ev(7, "changed", json!({"at": 400, "files": 3, "plus": 9, "minus": 9})));
        t.on(&ev(8, "delta", json!({"kind": "text", "delta": "fifth"})));
        t.on(&ev(9, "changed", json!({"at": 500, "files": 1, "plus": 1, "minus": 1})));
        assert_eq!(names(&t)[8..], ["four", "fourth", "400:3", "five", "fifth", "500:1"]);
        t.on(&ev(10, "changed", json!({"at": 600})));
        t.on(&ev(11, "changed", json!({"at": 600, "files": 0})));
        assert_eq!(t.items.len(), 14);
    }
    /// the picture of the chat has the message already when its event comes: it must not show twice
    #[test]
    fn a_side_answer_takes_the_place_of_its_question() {
        let mut t = Talk::of(&json!({"sid": "s-1", "streaming": true, "history": [{"role": "aside", "id": "a0", "q": "How far?", "a": "Half.", "then": ""}]}));
        t.on(&ev(1, "aside", json!({"id": "a1", "q": "And now?"})));
        t.on(&ev(2, "delta", json!({"kind": "text", "delta": "the work goes on"})));
        t.on(&ev(3, "aside", json!({"id": "a1", "q": "And now?", "a": "Nearly done.", "then": "later"})));
        let l: Vec<(&str, &str)> = t.items.iter().filter_map(|i| if let Item::Aside { q, a, .. } = i { Some((q.as_str(), a.as_str())) } else { None }).collect();
        assert_eq!(l, [("How far?", "Half."), ("And now?", "Nearly done.")]);
        assert!(matches!(t.items.last(), Some(Item::Text { .. })));
        t.on(&ev(4, "aside", json!({"id": "a2", "q": "x", "error": "It gave no answer."})));
        assert!(matches!(t.items.last(), Some(Item::Aside { bad: true, .. })));
    }
    #[test]
    fn a_message_shows_once() {
        let pic = json!({"sid": "s-1", "seq": 7, "streaming": true, "history": [{"role": "user", "text": "hello"}]});
        let mut t = Talk::of(&pic);
        t.on(&ev(6, "working", json!({"on": true})));
        t.on(&ev(7, "user", json!({"text": "hello"})));
        assert_eq!(users(&t), 1);
        // the same words said again are another message
        t.on(&ev(8, "user", json!({"text": "hello"})));
        assert_eq!(users(&t), 2);
        // a PC without numbers
        let mut t = Talk::of(&json!({"sid": "s-1", "history": [{"role": "user", "text": "hello"}]}));
        t.on(&ev(0, "user", json!({"text": "hello"})));
        assert_eq!(users(&t), 1);
        // another chat's event
        t.on(&json!({"t": "user", "sid": "s-2", "text": "not here"}));
        assert_eq!(users(&t), 1);
    }
    /// what was sent stays in view until the PC has it, and not a moment longer
    #[test]
    fn a_sent_message_waits_in_view() {
        let mut t = Talk::of(&json!({"sid": "s-1", "seq": 1, "history": []}));
        t.say("make a page", vec![]);
        t.on(&ev(0, "waiting", json!({"waiting": {"text": "make a page", "files": [], "why": "Loading Qwen4 35B, about 20 seconds"}})));
        assert!(t.sent.is_none() && t.waiting.as_ref().is_some_and(|w| w.why.starts_with("Loading") && !w.failed));
        t.on(&ev(2, "user", json!({"text": "make a page"})));
        assert!(t.waiting.is_none() && users(&t) == 1);
        // while the model works the next one stands in the queue, and the pale bubble goes
        t.sent = Some(("and the garden".into(), vec![]));
        t.on(&ev(0, "queue", json!({"queue": {"list": [{"id": "q1", "text": "and the garden", "files": [], "at": 5}], "how": "stop"}})));
        // (an older Vabrik says it for the whole list, a newer one for each)
        assert!(t.sent.is_none() && t.queue[0].stops && t.queue.len() == 1 && !t.queue[0].now && t.queue[0].id == "q1");
        t.on(&ev(0, "queue", json!({"queue": null})));
        assert!(t.queue.is_empty() && users(&t) == 1);
        t.say("and a second", vec![]);
        // the link was gone: the PC's new picture has it, or does not
        let new = Talk::of(&json!({"sid": "s-1", "seq": 9, "history": [{"role": "user", "text": "make a page"}]})).after(Some(t));
        assert!(new.sent.is_some());
        let new = Talk::of(&json!({"sid": "s-1", "seq": 9, "history": [{"role": "user", "text": "and a second"}]})).after(Some(new));
        assert!(new.sent.is_none());
    }
    #[test]
    fn an_answer_is_put_together_from_its_pieces() {
        let mut t = Talk::of(&json!({"sid": "s-1", "seq": 1, "history": [], "model": {"provider": "claude", "id": "claude-opus-5-6", "label": "Opus 5.6"}, "thinking": "high", "levels": ["low", "high"]}));
        assert_eq!((t.model.as_ref().map(|m| m.label.as_str()), t.thinking.as_str(), t.levels.len()), (Some("Opus 5.6"), "high", 2));
        for (i, (k, v)) in [
            ("working", json!({"on": true})),
            ("msg_start", json!({"by": {"provider": "claude", "id": "x", "label": "Opus 5.6"}})),
            ("delta", json!({"kind": "thinking", "delta": "I should "})),
            ("delta", json!({"kind": "thinking", "delta": "read it."})),
            ("delta", json!({"kind": "text", "delta": "\n\nLet me "})),
            ("delta", json!({"kind": "text", "delta": "look."})),
            ("toolcall", json!({"id": "c1", "name": "read", "args": {"path": "a.rs"}})),
            ("toolcall", json!({"id": "c2", "name": "read", "args": {"path": "b.rs"}})),
            ("msg_end", json!({})),
            ("tool_end", json!({"id": "c2", "name": "read", "text": "two", "isError": false})),
            ("tool_end", json!({"id": "c1", "name": "read", "text": "one", "isError": true})),
            ("msg_start", json!({"by": {"provider": "local", "id": "q", "label": "Qwen4 35B"}})),
            ("toolcall", json!({"id": "c3", "name": "publish_page", "args": {"title": "Plan"}})),
            ("tool_end", json!({"id": "c3", "name": "publish_page", "text": "ok", "page": {"id": "p1", "title": "Plan", "n": 2, "kind": "html"}})),
        ]
        .into_iter()
        .enumerate()
        {
            t.on(&ev(i as u64 + 2, k, v));
        }
        let what: Vec<String> = t
            .items
            .iter()
            .map(|i| match i {
                Item::User { text, .. } => format!("user {}", text),
                Item::Text { text, done, .. } => format!("text {} {}", text, done),
                Item::Step { did, out, done, .. } => format!("step {} {} {} {} {}", did.tool, did.on, out, done, did.failed),
                Item::Page { title, n, .. } => format!("page {} {}", title, n),
                Item::By(m) => format!("by {}", m),
                Item::Notice { text, .. } => text.clone(),
                Item::Made(l) => format!("made {}", l.len()),
                Item::Stopped => "stopped".into(),
                Item::Asked { q, a } => format!("asked {} {}", q, a),
                Item::Changed { at, files, plus, minus, .. } => format!("changed {} {} +{} -{}", at, files, plus, minus),
                Item::Aside { a, .. } => format!("aside {}", a),
                Item::Source { url, .. } => url.clone(),
            })
            .collect();
        assert_eq!(
            what,
            [
                "step   I should read it. true false",
                "text Let me look. true",
                "step read a.rs one true true",
                "step read b.rs two true false",
                "by Qwen4 35B",
                "step publish_page Plan ok true false",
                "page Plan 2",
            ]
        );
        assert!(t.working);
        t.on(&ev(40, "working", json!({"on": false})));
        assert!(!t.working);
    }
    /// the place of a dot stays the piece it was, whatever comes in above it or goes
    #[test]
    fn the_place_of_a_dot_moves_with_its_piece() {
        let call = |id: &str, here: bool| json!({"type": "toolCall", "id": id, "name": "bash", "args": {"command": "node --test"}, "here": here});
        let f = |id: &str| json!({"id": id, "name": format!("{}.html", id), "kind": "other", "bytes": 5});
        let v = json!({"sid": "s", "history": [
            {"role": "user", "text": "Go", "at": 5},
            {"role": "assistant", "blocks": [{"type": "text", "text": "I wrote it, now I test it"}, call("a", false), call("b", true)], "made": [f("one")]},
        ]});
        let mut t = Talk::of(&v);
        let is = |t: &Talk| matches!(t.here.map(|h| &t.items[h]), Some(Item::Step { id, .. }) if id == "b");
        assert!(is(&t), "{:?}", t.here);
        // the same file again, further down: the card above goes
        t.on(&json!({"t": "made", "sid": "s", "made": [f("one")]}));
        assert!(is(&t), "{:?}", t.here);
        for n in 0..1700 {
            t.on(&json!({"t": "notice", "sid": "s", "text": format!("{}", n)}));
        }
        assert!(t.here.is_none() && t.items.len() <= 1500, "it is not kept for ever");
    }
    /// an answer that is being written when the chat is opened goes on where the picture ends
    #[test]
    fn a_half_answer_goes_on() {
        let mut t = Talk::of(&json!({"sid": "s-1", "seq": 5, "streaming": true, "history": [{"role": "assistant", "partial": true, "blocks": [{"type": "text", "text": "Once upon"}]}]}));
        t.on(&ev(6, "delta", json!({"kind": "text", "delta": " a time"})));
        assert!(matches!(&t.items[..], [Item::Text { text, done: false, .. }] if text == "Once upon a time"));
        t.on(&ev(7, "msg_end", json!({"error": "the link broke"})));
        assert!(matches!(&t.items[..], [Item::Text { done: true, .. }, Item::Notice { bad: true, .. }]));
    }
    /// the owner's Stop is said once and is no error, whichever words the model's program has for it, or none; other ends keep theirs
    #[test]
    fn a_stop_is_no_error() {
        let hi = json!({"role": "user", "text": "Hi"});
        let half = |stop: &str, error: &str| json!({"role": "assistant", "blocks": [{"type": "text", "text": "Once"}], "stopReason": stop, "error": error});
        let open = |l: Vec<Value>| Talk::of(&json!({"sid": "s-1", "seq": 1, "streaming": false, "history": l}));
        let bad = |t: &Talk| t.items.iter().filter(|i| matches!(i, Item::Notice { .. })).count();
        let said = |t: &Talk| t.items.iter().filter(|i| matches!(i, Item::Stopped)).count();
        // a chat that is opened
        let t = open(vec![hi.clone(), half("aborted", "Request was aborted")]);
        assert_eq!((said(&t), bad(&t)), (1, 0));
        assert!(matches!(t.items.last(), Some(Item::Stopped)));
        let t = open(vec![hi.clone(), half("error", "Request was aborted")]);
        assert_eq!((said(&t), bad(&t)), (0, 1));
        // one that is open: the model's own words for it and the end of its work are one stop
        let mut t = open(vec![hi.clone()]);
        t.on(&ev(2, "msg_end", json!({"stopReason": "aborted", "error": "Request was aborted"})));
        t.on(&ev(3, "working", json!({"on": false, "aborted": true})));
        assert_eq!((said(&t), bad(&t)), (1, 0));
        // a model that says nothing itself
        let quiet = || {
            let mut t = open(vec![hi.clone()]);
            t.on(&ev(2, "working", json!({"on": true, "aborted": false})));
            t.on(&ev(3, "working", json!({"on": false, "aborted": true})));
            t
        };
        assert_eq!(said(&quiet()), 1);
        // the next message can be stopped as well
        let mut t = quiet();
        t.on(&ev(4, "user", json!({"text": "Again"})));
        t.on(&ev(5, "working", json!({"on": false, "aborted": true})));
        assert_eq!(said(&t), 2);
        // read again from a PC that did not write it down: still there; not after the next message, and not while it works
        assert_eq!(said(&open(vec![hi.clone()]).after(Some(quiet()))), 1);
        assert_eq!(said(&open(vec![hi.clone(), json!({"role": "user", "text": "And now?"})]).after(Some(quiet()))), 0);
        let works = Talk::of(&json!({"sid": "s-1", "seq": 9, "streaming": true, "history": [hi]}));
        assert_eq!(said(&works.after(Some(quiet()))), 0);
        // an answer that ends by itself
        let mut t = open(vec![]);
        t.on(&ev(2, "working", json!({"on": false, "aborted": false})));
        assert!(t.items.is_empty());
    }
    #[test]
    fn files_are_named_once() {
        let f = json!([{"id": "a", "name": "x.png"}, {"id": "b", "name": "y.pdf"}]);
        let text = |t: &str| if let Item::User { text, .. } = said(&json!({"text": t, "files": f})) { text } else { String::new() };
        assert_eq!(text("look\n\nAttached: x.png, y.pdf"), "look");
        assert_eq!(text("Attached: x.png, y.pdf"), "");
        assert_eq!(text("look\n\nAttached: something else"), "look\n\nAttached: something else");
    }
}
