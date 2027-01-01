// `vabrik ask` from a terminal. The small program for the terminal (cli) speaks with the running Vabrik through a pipe of this PC that
// only this Windows account can open; where none runs it starts this one without a window (`--serve`), which ends a while after the
// last question. A question becomes an ordinary chat: it stands in the list, on the phone and in the window, and every rule that
// holds there holds here (the boundary of a folder, the cards, Auto's limits), because the same calls are made.
//
// One connection, one request: a line of JSON comes in, lines of JSON go out. The first line of a question's answer names a ticket;
// whoever answers its cards or stops it, on a connection of their own, has to know it.
//
// What it must never be is a way round Vabrik for a model that Vabrik runs: a program below one of those is not served (`outside`),
// and Auto asks before it starts `vabrik` at all (freedom.rs). No key, sign-in, pairing or setting can be reached from here.
use crate::core::{Backend, Shared};
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// so many connections at once; a request is at most so long
const MOST: usize = 48;
const LONGEST: u64 = 4 << 20;
const UNKNOWN: &str = "That is not something a terminal can ask for.";

#[derive(Default)]
pub struct AskBox {
    /// the questions being answered: ticket, chat, and where its events go
    open: Mutex<Vec<(String, String, Sender<Value>)>>,
    busy: AtomicUsize,
    /// when the last connection ended (0: none yet)
    last: AtomicU64,
    /// this Vabrik has no window; and it was asked to make room for one that has
    pub served: AtomicBool,
    leave: AtomicBool,
    /// it was started to stay: a PC without a screen (boxpc.rs)
    pub stay: AtomicBool,
    /// ... and now only to see whether this version starts (install.rs, by_box)
    pub trial: AtomicBool,
    /// a new version goes in: it ends, and is started anew
    pub again: AtomicBool,
    /// until then a new version waits for this window to close, and the terminals are let go (renew.rs)
    pub soon: AtomicU64,
}
impl AskBox {
    /// an event of a chat, for the terminal that asked in it (core.rs, emit)
    pub fn tap(&self, v: &Value) {
        let l = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(sid) = v["sid"].as_str().filter(|_| !l.is_empty()) {
            l.iter().filter(|x| x.1 == sid).for_each(|x| drop(x.2.send(v.clone())));
        }
    }
    /// the window opens, or a new version goes in: a Vabrik without a window lets go of its terminals (they find the other)
    pub(crate) fn leaving(&self) -> bool {
        self.leave.load(SeqCst) || self.again.load(SeqCst) || now_ms() < self.soon.load(SeqCst)
    }
    /// may a Vabrik without a window end now, with nobody asking? For a window at once; for a new version only while nothing is at work
    fn may_end(&self, at_it: impl FnOnce() -> bool) -> bool {
        self.leave.load(SeqCst) || self.again.load(SeqCst) && !at_it()
    }
    fn chat_of(&self, ticket: &str) -> Result<String, String> {
        let l = self.open.lock().unwrap_or_else(|e| e.into_inner());
        l.iter().find(|x| !ticket.is_empty() && x.0 == ticket).map(|x| x.1.clone()).ok_or_else(|| "That question is over.".into())
    }
}

/// is `pid` below one of `mine`? `list`: every program with the one that started it
fn below(list: &[(u32, u32)], pid: u32, mine: u32) -> bool {
    let mut p = pid;
    for _ in 0..64 {
        if p == mine {
            return true;
        }
        match list.iter().find(|x| x.0 == p) {
            Some((_, up)) if *up != 0 && *up != p => p = *up,
            _ => return false,
        }
    }
    true
}
/// the program at the other end: none that Vabrik itself runs, for a model or otherwise
fn outside(pid: u32) -> bool {
    // (the tests' own program for the terminal is a child of the test, which is this Vabrik)
    let child = cfg!(any(debug_assertions, test)) || std::env::var("QD_ASK_CHILD").is_ok();
    pid != 0 && !crate::store::in_app(pid) && (child || !below(&crate::os::tree(), pid, std::process::id()))
}
fn say(f: &mut File, v: Value) -> bool {
    f.write_all(format!("{}\n", v).as_bytes()).is_ok()
}

/// the model a person means by `word`: its id, its whole name, or the one whose name has the word in it (the loaded one first)
pub(crate) fn model_named(list: &[Value], word: &str) -> Result<Value, String> {
    let w = word.trim().to_lowercase();
    let is = |r: &&Value, whole: bool| {
        let (id, l) = (str_of(r, "id").to_lowercase(), str_of(r, "label").to_lowercase());
        if whole { id == w || l == w } else { id.contains(&w) || l.contains(&w) }
    };
    let mine: Vec<&Value> = list.iter().filter(|r| r["draws"] != json!(true) && r["provider"] != json!("node")).collect();
    let mut hit: Vec<&&Value> = mine.iter().filter(|r| is(r, true)).collect();
    if hit.is_empty() && !w.is_empty() {
        hit = mine.iter().filter(|r| is(r, false)).collect();
    }
    let best = hit.iter().find(|r| r["now"] == json!(true)).or(hit.iter().find(|r| r["ready"] == json!(true))).or(hit.first());
    let Some(r) = best else {
        return Err(format!("There is no model called \"{}\". There are: {}.", word.trim(), mine.iter().map(|r| str_of(r, "label")).collect::<Vec<_>>().join("; ")));
    };
    if r["ready"] == json!(false) {
        return Err(format!("{} cannot answer now: {}.", str_of(r, "label"), str_of(r, "note")));
    }
    Ok(json!({"provider": r["provider"], "id": r["id"]}))
}
/// the maker whose model is meant by `word` and cannot answer now
fn resting(list: &[Value], word: &str) -> Option<String> {
    model_named(list, word).err()?;
    let w = word.trim().to_lowercase();
    let is = |r: &&Value| r["ready"] == json!(false) && !w.is_empty() && (str_of(r, "id").to_lowercase().contains(&w) || str_of(r, "label").to_lowercase().contains(&w));
    list.iter().find(is).map(|r| str_of(r, "provider").to_string())
}
/// what a tool is at, in a line
fn at_work(name: &str, args: &Value) -> String {
    use vabrik_phone::steps::{say, Did};
    let d = Did::of(name, args);
    let what = say(std::slice::from_ref(&d), true);
    match args["command"].as_str().filter(|c| !c.trim().is_empty()) {
        // (what it does, and the command itself)
        Some(c) if d.says.is_empty() => one_line(c, 160),
        Some(c) => one_line(&format!("{}: {}", what, c), 160),
        None => one_line(&what, 160),
    }
}

impl Shared {
    /// from now on a terminal can ask here
    pub fn ask_listen(self: &Arc<Self>) -> Result<(), String> {
        let name = crate::askname::pipe_name(&self.cfg.state_dir);
        let mut door = crate::os::Door::new(&name).map_err(|e| format!("Vabrik cannot be asked from a terminal: {}", e))?;
        let me = self.clone();
        std::thread::spawn(move || {
            loop {
                // (it waits here until somebody comes)
                let came = door.next(&|| me.quitting.load(SeqCst));
                if me.quitting.load(SeqCst) {
                    return;
                }
                if let Some((now, pid)) = came.filter(|_| me.asks.busy.load(SeqCst) < MOST) {
                    me.asks.busy.fetch_add(1, SeqCst);
                    let b = me.clone();
                    std::thread::spawn(move || {
                        b.ask_serve(now, pid);
                        b.asks.last.store(now_ms(), SeqCst);
                        b.asks.busy.fetch_sub(1, SeqCst);
                    });
                }
            }
        });
        Ok(())
    }
    /// `pid`: the program at the other end
    fn ask_serve(self: &Arc<Self>, mut f: File, pid: u32) {
        let mut line = String::new();
        let read = f.try_clone().map(|r| BufReader::new(r.take(LONGEST)).read_line(&mut line));
        let end = |f: &mut File, e: String| drop(say(f, json!({"t": "end", "ok": false, "error": e})));
        if !outside(pid) {
            return end(&mut f, "This was started by a program that Vabrik runs itself. A model cannot ask through Vabrik past its own limits.".into());
        }
        let Some(req) = read.ok().and_then(|r| r.ok()).filter(|n| *n > 0).and_then(|_| serde_json::from_str::<Value>(&line).ok()) else {
            return end(&mut f, "That request cannot be read. Is the program for the terminal as new as Vabrik?".into());
        };
        let done = |r: Result<Value, String>| match r {
            Ok(mut v) => {
                v["t"] = json!("end");
                v["ok"] = json!(true);
                v
            }
            Err(e) => json!({"t": "end", "ok": false, "error": e}),
        };
        let r = match str_of(&req, "op") {
            "ask" => return self.ask_question(f, &req),
            "answer" => self.ask_answer(&req),
            "stop" => self.asks.chat_of(str_of(&req, "ticket")).and_then(|sid| self.session_abort(&sid)).map(|_| json!({})),
            // Vabrik on a terminal's screen (termdesk.rs)
            "desk" => return self.screen_serve(|v| say(&mut f, v.clone())),
            "do" => self.screen_do(str_of(&req, "ticket"), &req["req"]).map(|v| if v.is_object() || v.is_null() { v } else { json!({"value": v}) }),
            "models" => Ok(json!({"models": self.ask_models()})),
            "chats" => Ok(json!({"chats": self.ask_chats()})),
            // the window opens: the Vabrik without one makes room
            "leave" if self.asks.served.load(SeqCst) => {
                self.asks.leave.store(true, SeqCst);
                Ok(json!({}))
            }
            "room" if self.asks.served.load(SeqCst) => Ok(json!({})),
            "leave" | "room" => Err("This Vabrik has its window.".into()),
            "box" => self.box_do(&req, pid),
            _ => Err(UNKNOWN.into()),
        };
        say(&mut f, done(r));
    }
    fn ask_models(&self) -> Vec<Value> {
        let c = self.chat_catalogue();
        let left = c["choose"].is_object().then(|| json!({"id": c["choose"]["id"], "name": c["choose"]["label"], "group": "Vabrik", "ready": true, "note": "", "now": false, "efforts": []}));
        // (each maker's from new to old)
        let mut l: Vec<&Value> = c["list"].as_array().into_iter().flatten().filter(|r| r["provider"] != json!("node") && r["draws"] != json!(true)).collect();
        let first: Vec<String> = l.iter().map(|r| str_of(r, "group").to_string()).collect();
        l.sort_by_key(|r| (first.iter().position(|g| g == str_of(r, "group")), r["nth"].as_u64()));
        left.into_iter()
            .chain(l.into_iter().map(|r| json!({"id": r["id"], "name": r["label"], "group": r["group"], "ready": r["ready"], "note": r["note"], "now": r["now"], "efforts": r["levels"]}))).collect()
    }
    fn ask_chats(&self) -> Vec<Value> {
        self.list_sessions().iter().filter(|r| r["archived"] != json!(true)).take(20)
            .map(|r| json!({"id": r["id"], "title": r["title"], "folder": r["cwd"], "project": r["projectName"]})).collect()
    }
    /// a card of a question that was asked in a terminal, answered there
    fn ask_answer(self: &Arc<Self>, req: &Value) -> Result<Value, String> {
        let sid = self.asks.chat_of(str_of(req, "ticket"))?;
        let (id, yes) = (str_of(req, "id"), req["allow"] == json!(true));
        // what was found that looks secret is shown in the window; here one would say yes to it unseen
        if yes && id.starts_with("sec-") {
            return Err("Vabrik found something that looks secret in what would be sent. Answer that in Vabrik's window, where you see it.".into());
        }
        if req["a"].is_object() {
            return self.question_answer(&sid, id, &req["a"]);
        }
        self.session_approval_by(&sid, id, yes, Some(json!({"who": "a terminal"}))).map(|_| json!({}))
    }
    /// (a test's) yes to a card of the secrets check, from a terminal
    pub fn ask_secret_test(self: &Arc<Self>) -> Result<Value, String> {
        let (tx, _rx) = channel();
        self.asks.open.lock().unwrap().push(("t".into(), "s".into(), tx));
        let r = self.ask_answer(&json!({"ticket": "t", "id": "sec-1", "allow": true}));
        self.asks.open.lock().unwrap().retain(|x| x.0 != "t");
        r
    }
    /// the chat of a question: a new one, or one that goes on
    pub(crate) fn ask_chat(self: &Arc<Self>, req: &Value) -> Result<(String, bool), String> {
        let rows = || crate::ladder::with(&self.chat_catalogue());
        let mut list = rows();
        // (its program may be there, or signed in, since Vabrik looked: once more before it is refused)
        if let Some(maker) = req["model"].as_str().and_then(|w| resting(&list, w)) {
            self.maker_check(&maker);
            list = rows();
        }
        let model = req["model"].as_str().map(|w| model_named(&list, w)).transpose()?;
        let effort = req["effort"].as_str();
        let free = match req["mode"].as_str() {
            Some(w) => Some(Freedom::from_word(w).ok_or("The modes are manual, edits, auto and auto+.")?),
            None => None,
        };
        let folder = req["folder"].as_str().filter(|f| !f.is_empty()).map(PathBuf::from);
        if folder.as_ref().is_some_and(|f| !f.is_absolute() || !f.is_dir()) {
            return Err(format!("There is no folder {}.", folder.unwrap().display()));
        }
        let old = match (req["chat"].as_str(), req["more"] == json!(true)) {
            (Some(id), _) => Some(id.to_string()),
            (None, true) => Some(self.ask_last(folder.as_deref()).ok_or("No question was asked here yet, so there is nothing to go on with.")?),
            _ => None,
        };
        if let Some(id) = old {
            let v = self.chat_view(&id).map_err(|_| "That chat is not there any more.".to_string())?;
            // (a role of a project's team works for its architect)
            if v["model"].is_null() || self.chat_working(&id) {
                return Err("That chat is at work. Ask again when it is done.".into());
            }
            if model.is_some() || effort.is_some() || free.is_some() {
                self.chat_set(&id, model.as_ref(), effort, free)?;
            }
            if req["chat"].is_null() || self.lock().index["chats"][&id]["asked"].is_string() {
                self.chat_put(&id, |r| r["askedAt"] = json!(now_ms()));
            }
            return Ok((id, false));
        }
        let pid = match req["project"].as_str() {
            Some(w) => {
                let c = self.lock();
                let hit = c.projects.recs.iter().find(|(k, r)| *k != crate::chats::PLAIN && str_of(r, "name").eq_ignore_ascii_case(w.trim())).map(|x| x.0.clone());
                Some(hit.ok_or_else(|| format!("There is no project called \"{}\".", w.trim()))?)
            }
            None => None,
        };
        let cwd = folder.map(|f| f.to_string_lossy().into_owned());
        let id = self.chat_new(pid.as_deref(), cwd.as_deref().filter(|_| pid.is_none()), model.as_ref(), effort, Some(free.unwrap_or_default()))?;
        self.chat_put(&id, |r| r["asked"] = json!(cwd.unwrap_or_default()));
        Ok((id, true))
    }
    /// the newest chat that began in a terminal in that folder
    fn ask_last(&self, folder: Option<&Path>) -> Option<String> {
        let c = self.lock();
        let here = folder.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let l = c.index["chats"].as_object()?;
        let of = |r: &Value| r["asked"].as_str().is_some_and(|a| if a.is_empty() || here.is_empty() { a == here } else { same_path(Path::new(a), Path::new(&here)) });
        l.iter().filter(|(_, r)| of(r)).max_by_key(|(_, r)| r["askedAt"].as_u64().or(r["made"].as_u64()).unwrap_or(0)).map(|x| x.0.clone())
    }
    /// does that chat's model work, or does a message wait for it?
    fn chat_working(&self, id: &str) -> bool {
        let c = self.lock();
        // (or one that a model declined is on its way to the next one: passon.rs)
        c.index["chats"][id]["passing"]["now"] == json!(true) || c.index["chats"][id]["waiting"].is_object() && c.index["chats"][id]["waiting"]["failed"] != json!(true) || c.by_sid.get(id).and_then(|l| c.lives.get(l)).is_some_and(|l| l.streaming)
    }
    fn ask_question(self: &Arc<Self>, mut f: File, req: &Value) {
        let bad = |f: &mut File, e: String| drop(say(f, json!({"t": "end", "ok": false, "error": e})));
        let text = str_of(req, "text").trim().to_string();
        let files: Vec<String> = req["files"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        if text.is_empty() && files.is_empty() {
            return bad(&mut f, "What is the question?".into());
        }
        let (sid, new) = match self.ask_chat(req) {
            Ok(x) => x,
            Err(e) => return bad(&mut f, e),
        };
        let v = self.chat_view(&sid).unwrap_or(Value::Null);
        let (tx, rx) = channel();
        let ticket = rand_hex(16);
        self.asks.open.lock().unwrap_or_else(|e| e.into_inner()).push((ticket.clone(), sid.clone(), tx));
        // (listened to before the question goes out: the answer may be quicker than this thread)
        let begun = say(&mut f, json!({"t": "chat", "sid": sid, "ticket": ticket, "model": v["model"]["label"], "folder": v["cwd"], "mode": Freedom::of(&v).unwrap_or_default().word(),
            "held": match req["mode"].as_str() { Some("auto") => v["noAuto"].as_str(), Some("auto+") => v["noPlus"].as_str(), _ => None }}));
        let r = match begun {
            true => self.person_send(&sid, &text, &files).map(|_| ()),
            false => Err("the terminal is gone".into()),
        };
        let out = match r {
            Ok(()) => self.ask_follow(&mut f, &sid, &rx),
            Err(e) => {
                if new {
                    let _ = self.session_delete(&sid, true);
                }
                json!({"t": "end", "ok": false, "error": e})
            }
        };
        self.asks.open.lock().unwrap_or_else(|e| e.into_inner()).retain(|x| x.0 != ticket);
        say(&mut f, out);
    }
    /// what happens in the chat, told to the terminal, until its model is done
    fn ask_follow(self: &Arc<Self>, f: &mut File, sid: &str, rx: &std::sync::mpsc::Receiver<Value>) -> Value {
        let (mut now, mut last, mut wrong) = (String::new(), String::new(), String::new());
        // when it is over, unless it goes on: a reply that was cut off because it thought in circles is asked for once more (loopguard.ts)
        let mut over: Option<u64> = None;
        let (mut told, mut seen, mut there) = (now_ms(), now_ms(), self.row_of(sid).is_some());
        loop {
            let line = match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(v) => match str_of(&v, "t") {
                    "delta" if v["kind"] == json!("text") => {
                        now.push_str(str_of(&v, "delta"));
                        Some(json!({"t": "text", "text": v["delta"]}))
                    }
                    "msg_start" => {
                        now.clear();
                        None
                    }
                    "msg_end" => {
                        wrong = str_of(&v, "error").to_string();
                        if !now.trim().is_empty() {
                            last = std::mem::take(&mut now);
                        }
                        Some(json!({"t": "text_end"}))
                    }
                    "tool_start" => Some(json!({"t": "tool", "what": at_work(str_of(&v, "name"), &v["args"])})),
                    "made" => Some(json!({"t": "made", "file": v["file"]})),
                    "approval" => {
                        let warn: Vec<&str> = v["warn"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).collect();
                        Some(json!({"t": "card", "id": v["reqId"], "tool": v["tool"], "what": crate::rules::card_all(&v), "in": v["cwd"], "warn": warn, "own": v["own"], "window": str_of(&v, "reqId").starts_with("sec-"),
                            // (what a file would become)
                            "input": if matches!(str_of(&v, "tool"), "write" | "edit") { v["input"].clone() } else { Value::Null },
                            "ask": if str_of(&v, "tool") == crate::question::NAME { v["input"].clone() } else { Value::Null }}))
                    }
                    "approval_done" => Some(json!({"t": "card_done", "id": v["reqId"]})),
                    "working" if v["on"] == json!(true) => {
                        (over, wrong) = (None, String::new());
                        None
                    }
                    "working" => {
                        over = Some(now_ms() + if v["aborted"] == json!(true) { 3000 } else { 300 });
                        None
                    }
                    // (taken back on another device, or its model does not come: no answer will)
                    "waiting" if v["back"].is_object() || v["waiting"]["failed"] == json!(true) => {
                        wrong = v["waiting"]["why"].as_str().filter(|w| !w.is_empty()).unwrap_or("The question was taken back on another device.").to_string();
                        over = Some(now_ms() + 300);
                        None
                    }
                    "waiting" => v["waiting"]["why"].as_str().filter(|w| !w.is_empty()).map(|w| json!({"t": "note", "text": w})),
                    "error" => {
                        wrong = str_of(&v, "text").to_string();
                        over = Some(now_ms() + 1500);
                        None
                    }
                    "notice" => v["text"].as_str().map(|t| json!({"t": "note", "text": one_line(t, 300)})),
                    _ => None,
                },
                Err(RecvTimeoutError::Timeout) => (now_ms() - told > 2000).then(|| json!({"t": "alive"})),
                Err(RecvTimeoutError::Disconnected) => return json!({"t": "end", "ok": false, "error": "Vabrik ends."}),
            };
            if let Some(l) = line {
                told = now_ms();
                // the terminal was closed: nobody waits for this answer
                if !say(f, l) {
                    let _ = self.session_abort(sid);
                    return Value::Null;
                }
            }
            // (a chat that is deleted says nothing any more)
            if now_ms() - seen > 2000 {
                seen = now_ms();
                let here = self.row_of(sid).is_some();
                if std::mem::replace(&mut there, here) && !here {
                    return json!({"t": "end", "ok": false, "error": "The chat of this question was deleted."});
                }
            }
            if self.quitting.load(SeqCst) || self.asks.leave.load(SeqCst) {
                return json!({"t": "end", "ok": false, "error": "Vabrik's window was opened meanwhile. The chat is there; ask again."});
            }
            if over.is_some_and(|t| now_ms() >= t) {
                if self.chat_working(sid) {
                    over = Some(now_ms() + 300);
                    continue;
                }
                let ok = wrong.is_empty() && !last.trim().is_empty();
                let why = if ok { Value::Null } else if wrong.is_empty() { json!("It ended without an answer.") } else { json!(wrong) };
                return json!({"t": "end", "ok": ok, "answer": last.trim(), "error": why, "sid": sid});
            }
        }
    }
}

/// a window is about to open, or the program to be replaced: a Vabrik without a window lets go of this folder. Is there one that does?
pub fn make_room(state: &Path) -> bool {
    told(state, "leave").is_some_and(|v| v["ok"] == json!(true))
}
/// would it? This only asks, and ends nothing. (One from before this question does not know it: the setup sees later whether it lets go)
pub fn makes_room(state: &Path) -> bool {
    told(state, "room").is_some_and(|v| v["ok"] == json!(true) || v["error"] == json!(UNKNOWN))
}
/// what the Vabrik that runs on this folder says to a word; None: none does
fn told(state: &Path, word: &str) -> Option<Value> {
    let mut f = crate::os::to_door(&crate::askname::pipe_name(state)).ok()?;
    let mut l = String::new();
    if say(&mut f, json!({"op": word})) {
        let _ = BufReader::new(f).read_line(&mut l);
    }
    serde_json::from_str(&l).ok()
}
/// `--serve`: Vabrik without a window, for terminals. It ends when nobody asked for a while, or when the window is opened.
/// `stay` (`--stay`): on a PC without a screen it goes on until it is told to end, and does by itself what the window's Vabrik does
pub fn serve_main(stay: bool, as_is: bool) -> i32 {
    let cfg = Config::from_env();
    // (a version that lies ready goes in first; then the service starts this again)
    if stay && !as_is && crate::renew::at_start(&cfg, true) {
        return 0;
    }
    let Some(_lock) = crate::store::lock_state(&cfg.state_dir, 1500) else { return 3 };
    crate::store::install_crash_log(cfg.logs_dir.clone(), cfg.state_dir.clone());
    let over = crate::os::told_to_end(stay);
    crate::updates::HOLD.store(!stay, SeqCst);
    let idle = std::env::var("QD_SERVE_IDLE_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(5 * 60_000u64);
    let (be, rx): (Backend, _) = Shared::new(cfg);
    be.asks.served.store(true, SeqCst);
    be.asks.stay.store(stay, SeqCst);
    be.asks.trial.store(as_is, SeqCst);
    be.start_timers();
    std::thread::spawn(move || rx.iter().for_each(drop));
    if let Err(e) = be.ask_listen() {
        eprintln!("{}", e);
        return 4;
    }
    if stay && as_is {
        crate::renew::is_up(&be.cfg);
    } else if stay {
        crate::renew::is_up(&be.cfg);
        be.nodes_start();
        be.runs_start();
        be.updates_start();
        let b = be.clone();
        std::thread::spawn(move || b.runs_resume_on_open());
    }
    let began = now_ms();
    let mut rests = (now_ms(), 0);
    loop {
        std::thread::sleep(Duration::from_millis(100));
        if stay && !as_is && be.box_renews(&mut rests) {
            be.asks.again.store(true, SeqCst);
        }
        let quiet = be.asks.busy.load(SeqCst) == 0;
        if over.load(SeqCst) || quiet && (be.asks.may_end(|| be.at_it()) || !stay && now_ms() - be.asks.last.load(SeqCst).max(began) > idle) {
            break;
        }
    }
    let _ = be.stop_model();
    be.shutdown();
    if be.asks.again.load(SeqCst) && !over.load(SeqCst) { crate::boxunit::AGAIN } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// the setup's window looks every two seconds: that ends nothing. Only the word to leave does
    #[test]
    fn asking_whether_it_would_make_room_ends_nothing() {
        let d = std::env::temp_dir().join(format!("od-room-{}", rand_hex(4)));
        let at = d.to_string_lossy().into_owned();
        let (be, _rx) = Shared::new(Config::load(&|k| match k {
            "QD_TEST" => Some("1".into()),
            "QD_STATE" | "QD_SESSIONS" | "QD_WORKSPACE" | "QD_CARDS" | "QD_AGENT_DIR" => Some(format!("{at}/{k}")),
            _ => None,
        }));
        let state = be.cfg.state_dir.clone();
        assert!(!makes_room(&state), "nobody is there");
        be.ask_listen().unwrap();
        assert!(!makes_room(&state) && !make_room(&state), "one with a window stays");
        be.asks.served.store(true, SeqCst);
        assert!(makes_room(&state) && makes_room(&state) && !be.asks.leaving());
        assert!(make_room(&state) && be.asks.leaving());
        be.quitting.store(true, SeqCst);
        let _ = std::fs::remove_dir_all(d);
    }
    /// a new version waits for what is at work, also when the last terminal has just closed
    #[test]
    fn a_new_version_waits_for_what_is_at_work() {
        let a = AskBox::default();
        assert!(!a.may_end(|| false) && !a.leaving());
        a.again.store(true, SeqCst);
        assert!(!a.may_end(|| true) && a.may_end(|| false) && a.leaving());
        a.leave.store(true, SeqCst);
        assert!(a.may_end(|| true));
    }
    #[test]
    fn a_program_below_vabrik_is_known() {
        let l = [(10, 4), (20, 10), (30, 20), (40, 4), (50, 50), (60, 70), (70, 60)];
        assert!(below(&l, 30, 10) && below(&l, 10, 10));
        assert!(!below(&l, 40, 10) && !below(&l, 50, 10) && !below(&l, 99, 10));
        // (a circle of old numbers: better no answer than one to a model)
        assert!(below(&l, 60, 10));
    }
    #[test]
    fn a_model_is_found_by_what_a_person_calls_it() {
        let l = [
            json!({"provider": "claude", "id": "opus", "label": "Claude Opus", "ready": false, "note": "signed out"}),
            json!({"provider": "local", "id": "ista-4x", "label": "ISTA, four sessions, 32K", "ready": true}),
            json!({"provider": "local", "id": "ista-131k", "label": "ISTA, one session, 128K", "ready": true, "now": true}),
            json!({"provider": "local", "id": "zimage", "label": "ISTA pictures", "ready": true, "draws": true}),
        ];
        let id = |w: &str| model_named(&l, w).map(|m| str_of(&m, "id").to_string());
        assert_eq!(id("ista").unwrap(), "ista-131k", "the loaded one first");
        assert_eq!(id("ISTA-4x").unwrap(), "ista-4x");
        assert!(id("opus").unwrap_err().contains("signed out"));
        let e = id("gpt").unwrap_err();
        assert!(e.contains("ISTA, one session") && !e.contains("pictures"), "{}", e);
        assert!(id(" ").is_err());
    }
    #[test]
    fn both_programs_work_out_the_same_name() {
        let of = |p: &str| crate::askname::pipe_name(Path::new(p));
        if cfg!(windows) {
            let n = of("D:\\Vabrik\\app\\state");
            assert_eq!(n, of("d:/vabrik/app/state/"));
            assert_ne!(n, of("D:\\Vabrik2\\app\\state"));
        } else {
            let n = of("/home/a/Vabrik/app/state");
            assert_eq!(n, of("/home/a/Vabrik/app/state/"));
            assert!(n != of("/home/a/Vabrik2/app/state") && n != of("/home/a/vabrik/app/state"));
        }
    }
}
