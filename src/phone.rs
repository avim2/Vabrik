// The owner's phone. A phone is a paired device of kind
// "phone" on the node transport (nodes.rs / odlink): a pairing code for it on the My PCs page, then a Noise XX link with
// both keys pinned (first frame "M"). It is a controller, not a compute node, and has its own permission set:
//   may:    list projects and sessions, read a transcript (and follow it live), see the board, the "needs you" list and a
//           timeline summary, answer approval cards (Deny / Allow once / Always for this project: the PC re-derives the
//           rule and refuses never-automatic cards exactly as for the window), answer escalations, send a chat message to
//           a session or architect, start a run (a new architect session with a first message) and stop one, and send
//           files of its own along with such a message ("upload", "files": phonefiles.rs has the rules for them);
//           start a chat with or without a project, choose the model, the effort and the permissions of a chat
//           (chats.rs: the same checks as in the window), read published pages (HTML only wrapped, without a network) and see
//           the pictures of a chat as new, small PNGs (phonechats.rs);
//           change the model or effort of the architect and of a role (inside the project's boundary), see and read the
//           finished work of a project and apply it, throw it away, commit, push or make a pull request of it, put a task or
//           a note on the board, ask the Research page, make, run, stop and apply a plan, search, rename, archive and delete
//           chats, and make a new project in a new folder of the workspace (phonework.rs: every one of them through the
//           function of the window's button, with its checks); hear which palette the PC wears (names of our own lists);
//           give its address at Google's push service and say which notices it has (notices.rs);
//           Pages, pictures, file names, work and plans of a folder that must stay on this PC never go out, also when its
//           project is shown on other devices;
//   may not: read files of this PC or name one (a message takes only what the same device sent, by the number it got for it),
//           change policies, boundaries, rules (other than through a card's Always) or settings, pair or remove devices,
//           run anything a node runs. Every other request is refused and logged.
// Every phone action is logged on the PC as "owner (phone <fingerprint>)" (state\nodes\phone-log.jsonl and the My PCs
// log; rules it makes and escalations it answers carry the same "by"). Projects in a private folder are hidden from the
// phone unless the owner turns on "Show on my other devices" for that project on the PC (default off there, on elsewhere); a
// hidden project's cards are only counted, never shown or answerable from the phone. A node PC cannot use these
// requests and a phone cannot use a node's.
// Another PC may control this desk the same way ("form": "pc"; Vabrik started with --control, android\src\lib.rs):
// same pairing, same permission set. Any number of phones and PCs may be connected at once. This PC holds the only copy
// of projects, sessions and cards, so there is nothing to merge: each change goes to every connected device, and of two
// answers to one card the first counts. A device that is too slow to take the changes is let go and connects again.
// What a PC can do beyond the first version stands in its first line ("can"): an app that is newer than the PC offers only that.
use crate::core::{LiveKind, Shared};
use crate::phonechats::{TEXT_CAP, cap, cap_strings, for_app, for_app_locked};
use crate::phonefiles::{Who, ids_of, names_of};
use crate::projects::one_line;
use crate::util::*;
use odlink::Link;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// what the phone may ask for (anything else is refused and logged)
pub const PHONE_OPS: [&str; 55] = [
    "hello", "ping", "projects", "sessions", "transcript", "unwatch", "needs", "answer", "escalation_answer", "send", "new_session", "stop", "board", "timeline", "upload", "files",
    // queue.rs
    "queue",
    // pause.rs
    "pause",
    // phoneask.rs
    "commands", "command",
    // shorts.rs
    "names", "run",
    // suggest.rs
    "suggest",
    // notices.rs
    "push_token", "told",
    // phonechats.rs
    "catalog", "favorite", "chat_new", "chat_set", "pages", "page", "pic",
    // made.rs
    "file",
    // phonevoice.rs
    "hear", "speak",
    // phonework.rs
    "team", "team_set", "work", "work_diff", "work_do", "board_add", "board_note", "research_ask", "plan_new", "plan", "plan_do", "search", "chat_rename", "chat_archive", "chat_pin", "chat_delete", "project_new",
    // phoneset.rs
    "set_page", "set_do", "look_set",
];
/// those that may take long (a large page or picture, git, a push, a search through every chat): each is answered from a thread of its own, so that the
/// device can go on asking meanwhile; at most this many at once
const SLOW: [&str; 18] = ["pause", "names", "command", "page", "pic", "file", "hear", "speak", "work", "work_diff", "work_do", "research_ask", "plan_new", "plan_do", "search", "project_new", "set_page", "set_do"];
const SLOW_MAX: usize = 4;
/// what a chat is told: one after the other as it was asked for, but beside the reading, so that a slow model does not leave the
/// device without an answer to its "are you there" (it would end the link and never hear that its message went)
const IN_TURN: [&str; 6] = ["send", "queue", "chat_new", "new_session", "chat_set", "stop"];
/// how many messages with a number are remembered, of all devices together
const ONCE: usize = 200;
/// what is only there for a chat of the owner's, not for the work of a role or a subagent (its page is for reading)
const CHATS_ONLY: [&str; 9] = ["send", "queue", "command", "chat_set", "chat_rename", "chat_archive", "chat_pin", "chat_delete", "suggest"];
/// what this PC can do beyond the first version ("can" in the first line)
const CAN: [&str; 23] = ["pagefile", "autoteam", "role_work", "sharp", "pause", "weaves", "suggest", "short", "ask", "subagents", "push", "save", "free", "free+", "files", "pages", "chats", "pics", "team", "work", "research", "plan", "settings"];
/// so many chats are listed at once
const LISTED: usize = 200;
/// session events a phone that follows the session gets live
const TX_EVENTS: [&str; 22] = ["suggest", "made_more", "tool_pics", "changed", "rewound", "ctx", "aside", "user", "made", "msg_start", "delta", "msg_end", "toolcall", "tool_start", "tool_now", "tool_end", "working", "notice", "error", "approval_done", "waiting", "queue"];
/// events that wait for one device. A device this far behind is let go: it connects again and loads what is true then
/// (an event is never left out silently)
const QUEUE: usize = 1024;

/// the session a device follows, and the last event of it that the transcript it loaded holds already ("seq", chats.rs)
#[derive(Default)]
pub(crate) struct Follow {
    m: Mutex<Option<(String, u64)>>,
    /// held while a transcript is read and sent, and while an event is: no event overtakes the transcript that lacks it, and
    /// none comes after one that has it
    order: Mutex<()>,
}
impl Follow {
    fn now(&self) -> Option<(String, u64)> {
        self.m.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn set(&self, v: Option<(String, u64)>) -> Option<(String, u64)> {
        std::mem::replace(&mut *self.m.lock().unwrap_or_else(|e| e.into_inner()), v)
    }
    pub(crate) fn order(&self) -> std::sync::MutexGuard<'_, ()> {
        self.order.lock().unwrap_or_else(|e| e.into_inner())
    }
}
pub(crate) type Watch = Arc<Follow>;
/// cuts a connection
type Cut = Arc<dyn Fn() + Send + Sync>;
struct ConnRec {
    cid: u64,
    peer: String,
    tx: SyncSender<Value>,
    link: Cut,
    watch: Watch,
}
#[derive(Default)]
struct HubInner {
    conns: Vec<ConnRec>,
    next: u64,
}
/// the phones connected now; every event the window gets is offered to them (and filtered per phone)
#[derive(Default)]
pub struct PhoneHub {
    m: Mutex<HubInner>,
    /// chat -> the device whose message is being answered there, and how that message begins
    asked: Mutex<HashMap<String, (String, String)>>,
    /// the messages that came with a number: (the device's key, the number) and what was answered, once it was (`once`)
    said: Mutex<Vec<((String, String), Option<Value>)>>,
    /// the files that devices sent here and have not used yet
    pub(crate) up: crate::phonefiles::Uploads,
    /// the files on their way to a device
    pub(crate) out: crate::made::Goings,
}
impl PhoneHub {
    fn g(&self) -> std::sync::MutexGuard<'_, HubInner> {
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn a(&self) -> std::sync::MutexGuard<'_, HashMap<String, (String, String)>> {
        self.asked.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// a message with a number ("once") is done once. A device that did not hear the answer (its link broke) asks with the same number
    /// again, and gets the first answer. One that failed was not done: it may be tried again
    fn once(&self, key: &str, n: &str, f: impl FnOnce() -> Result<Value, String>) -> Result<Value, String> {
        if n.is_empty() || n.len() > 64 {
            return f();
        }
        let said = || self.said.lock().unwrap_or_else(|e| e.into_inner());
        let (k, end) = ((key.to_string(), n.to_string()), now_ms() + 25_000);
        loop {
            {
                let mut l = said();
                match l.iter().find(|x| x.0 == k) {
                    Some((_, Some(v))) => {
                        let mut v = v.clone();
                        v["again"] = json!(true);
                        return Ok(v);
                    }
                    // (still at it, for the link before)
                    Some(_) => {}
                    None => {
                        l.push((k.clone(), None));
                        break;
                    }
                }
            }
            if now_ms() > end {
                return Err("The PC is still at it. Try again in a moment.".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let r = f();
        let mut l = said();
        match &r {
            Ok(v) if v.is_object() => l.iter_mut().filter(|x| x.0 == k).for_each(|x| x.1 = Some(v.clone())),
            _ => l.retain(|x| x.0 != k),
        }
        let over = l.len().saturating_sub(ONCE);
        l.drain(..over);
        r
    }
    /// this device wants to hear when its message in this chat is answered, also when it looks at something else by then
    pub(crate) fn tell(&self, who: &Who, sid: &str, text: &str) {
        self.a().insert(sid.into(), (odlink::node_id_of(&odlink::unhex(who.key).unwrap_or_default()), one_line(text, 80)));
    }
    /// called by Shared::emit for every event: never waits for a device
    pub fn tap(&self, v: &Value, notices: &crate::notices::Notices) {
        let mut late = vec![];
        let over = str_of(v, "t") == "working" && v["on"] == json!(false);
        let asker = over.then(|| self.a().get(str_of(v, "sid")).cloned()).flatten();
        let id = notices.tap(v, asker.as_ref());
        self.g().conns.retain(|c| {
            let answered = asker.as_ref().filter(|a| a.0 == c.peer).map(|_| json!({"t": "answered", "sid": v["sid"], "aborted": v["aborted"], "id": id}));
            for e in for_device(v, c.watch.now().as_ref()).into_iter().chain(answered) {
                if let Err(TrySendError::Full(_)) = c.tx.try_send(e) {
                    late.push(c.link.clone());
                    return false;
                }
            }
            true
        });
        // links are closed without the hub's lock: every event in the app passes through it
        for cut in late {
            cut();
        }
    }
    /// the device was told of the answer to this message, or will be through Google: nothing more about it
    pub(crate) fn asked_done(&self, sid: &str, peer: &str, about: &str) {
        let mut a = self.a();
        if a.get(sid).is_some_and(|x| x.0 == peer && x.1 == about) {
            a.remove(sid);
        }
    }
    pub fn connected(&self, peer: &str) -> usize {
        self.g().conns.iter().filter(|c| c.peer == peer).count()
    }
    pub(crate) fn add(&self, peer: &str, tx: SyncSender<Value>, link: Cut, watch: &Watch) -> u64 {
        let mut g = self.g();
        g.next += 1;
        let cid = g.next;
        g.conns.push(ConnRec { cid, peer: peer.into(), tx, link, watch: watch.clone() });
        cid
    }
    pub(crate) fn drop_conn(&self, cid: u64) {
        self.g().conns.retain(|c| c.cid != cid);
    }
    /// a removed phone's open links are cut at once
    pub(crate) fn cut(&self, peer: &str) -> usize {
        let mut gone = vec![];
        self.g().conns.retain(|c| {
            if c.peer == peer {
                gone.push(c.link.clone());
            }
            c.peer != peer
        });
        for cut in &gone {
            cut();
        }
        gone.len()
    }
    /// a device that follows a chat it may no longer see gets nothing more of it, and hears that this is why (phone_pushes)
    fn hide(&self, seen: impl Fn(&str) -> bool) {
        let l: Vec<(Watch, SyncSender<Value>)> = self.g().conns.iter().map(|c| (c.watch.clone(), c.tx.clone())).collect();
        for (w, tx) in l {
            if let Some((sid, _)) = w.now().filter(|f| !seen(&f.0)) {
                unwatch(&w, &sid);
                let _ = tx.try_send(json!({"t": "unseen", "sid": sid}));
            }
        }
    }
    /// what the connected devices follow now
    #[cfg(test)]
    fn watches(&self) -> Vec<Watch> {
        self.g().conns.iter().map(|c| c.watch.clone()).collect()
    }
}

/// what of an event a device needs, if anything: cards, the session it follows, and that a list changed
fn for_device(v: &Value, follows: Option<&(String, u64)>) -> Option<Value> {
    let t = str_of(v, "t");
    if matches!(t, "approval" | "approval_done" | "look" | "push") {
        return Some(v.clone());
    }
    let sid = str_of(v, "sid");
    if let Some((_, from)) = follows.filter(|f| f.0 == sid && !sid.is_empty() && TX_EVENTS.contains(&t)) {
        return v["seq"].as_u64().is_none_or(|n| n > *from).then(|| for_app(v));
    }
    matches!(t, "sessions" | "projects" | "notice").then(|| json!({"t": t}))
}
/// the last a device hears of a chat that it may no longer see: without it the chat would be at work there for ever
fn unseen(sid: &str) -> [Value; 2] {
    [json!({"t": "working", "sid": sid, "on": false}), json!({"t": "error", "sid": sid, "text": "This chat is not shown on this device any more. The PC decides that."})].map(|e| json!({"ev": "tx", "e": e}))
}
/// stop following `sid` (unless the device follows another session by now)
fn unwatch(w: &Watch, sid: &str) {
    let mut g = w.m.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_some_and(|f| f.0 == sid) {
        *g = None;
    }
}

fn asked_by_a_model(r: &Value) -> bool {
    !str_of(r, "asked").is_empty() || !str_of(r, "asker").is_empty()
}
/// files for a chat that does not exist yet
fn for_new(req: &Value) -> bool {
    req["new"] == json!("chat") && str_of(req, "sid").is_empty() && str_of(req, "pid").is_empty()
}

fn answer_to(rid: Value, r: Result<Value, String>) -> Value {
    let mut out = match r {
        Ok(v) => {
            let mut o = if v.is_object() { v } else { json!({"value": v}) };
            o["ok"] = json!(true);
            o
        }
        Err(e) => json!({"ok": false, "error": e}),
    };
    out["rid"] = rid;
    out
}

impl Shared {
    // ---------------------------------------------------------------- visibility
    /// "Show on my other devices": the owner's setting, else off for a private folder and on elsewhere
    pub fn phone_show_of(&self, rec: &Value) -> bool {
        match rec["phoneShow"].as_bool() {
            Some(b) => b,
            None => !self.forced_local(Path::new(str_of(rec, "folder"))),
        }
    }
    /// may the one who asks see it? This PC's own terminal is no other device
    pub(crate) fn phone_sees(&self, rec: &Value) -> bool {
        !crate::exam::is(&self.cfg, rec) && (crate::termdesk::here() || self.phone_show_of(rec))
    }
    fn phone_can(&self) -> Vec<&'static str> {
        #[allow(unused_mut)]
        let mut l = CAN.to_vec();
        #[cfg(feature = "voice")]
        l.extend(self.phone_voice_can());
        l
    }
    /// the phone app that belongs to this Vabrik ("app" in the first line): its version, and how large its file is when it lies here to be taken.
    /// A phone with another version says so, and offers what helps
    fn phone_app_says(&self) -> Value {
        let (v, a) = (vabrik_phone::VERSION, phone_app(&self.cfg));
        if str_of(&a, "version") == v { json!({"version": v, "bytes": a["bytes"]}) } else { json!({"version": v}) }
    }
    /// a phone said which version of the app it has (every app from 0.11.0 on does): My PCs shows it
    fn phone_app_told(&self, who: &Who, v: &str) {
        let v: String = v.chars().filter(|c| c.is_ascii_digit() || *c == '.').take(16).collect();
        self.phone_app_keep(&odlink::node_id_of(&odlink::unhex(who.key).unwrap_or_default()), &v);
    }
    pub(crate) fn phone_pid_visible(&self, pid: &str) -> bool {
        // (the record that chats without a project share is no project: nothing can be asked of it by its id)
        let rec = self.lock().projects.recs.get(pid).filter(|_| pid != crate::chats::PLAIN).cloned();
        rec.map(|r| self.phone_sees(&r)).unwrap_or(false)
    }
    /// which project a session belongs to (a live child's kind, else the project's session list), and its folder
    pub(crate) fn phone_sid_place(&self, sid: &str) -> (Option<String>, String) {
        let c = self.lock();
        if let Some(l) = c.by_sid.get(sid).and_then(|lid| c.lives.get(lid)) {
            let pid = l.kind.project().map(String::from);
            if pid.is_some() {
                return (pid, l.cwd.clone());
            }
        }
        for r in c.projects.recs.values() {
            if r["sessions"].as_array().map(|a| a.iter().any(|s| s == &json!(sid))).unwrap_or(false) {
                return (Some(str_of(r, "id").to_string()), str_of(r, "folder").to_string());
            }
        }
        let cwd = c.by_sid.get(sid).and_then(|lid| c.lives.get(lid)).map(|l| l.cwd.clone());
        drop(c);
        // the work of a role, also when it is over: its project's. That of a chat's own subagent: where its chat is
        if let Some((pid, s)) = self.sub_of_sid(sid) {
            if pid != crate::chats::PLAIN {
                let folder = self.lock().projects.recs.get(&pid).map(|r| str_of(r, "folder").to_string()).unwrap_or_default();
                return (Some(pid), folder);
            }
            let chat = str_of(&s, "parent");
            if !chat.is_empty() && chat != sid {
                return self.phone_sid_place(chat);
            }
        }
        let cwd = cwd.unwrap_or_else(|| self.row_of(sid).map(|s| str_of(&s, "cwd").to_string()).unwrap_or_default());
        (None, cwd)
    }
    pub(crate) fn phone_sid_visible(&self, sid: &str) -> bool {
        match self.phone_sid_place(sid) {
            (Some(pid), _) => self.phone_pid_visible(&pid),
            (None, cwd) => !cwd.is_empty() && (crate::termdesk::here() || !self.forced_local(Path::new(&cwd)) && self.phone_asker_visible(sid)),
        }
    }
    /// a question to the web that a model asked (lookup.rs) says what its chat is about: it is seen where that chat is
    fn phone_asker_visible(&self, sid: &str) -> bool {
        let Some(r) = self.row_of(sid).filter(asked_by_a_model) else { return true };
        let by = str_of(&r, "asker");
        !by.is_empty() && by != sid && self.phone_sid_visible(by)
    }

    /// why a device gets nothing of this chat, or of this project
    fn phone_hidden(&self, sid: &str, pid: &str) -> String {
        let (of, cwd) = if sid.is_empty() { (Some(pid.to_string()).filter(|p| self.lock().projects.recs.contains_key(p)), String::new()) } else { self.phone_sid_place(sid) };
        if of.is_none() && cwd.is_empty() {
            return format!("That {} is not there any more.", if sid.is_empty() { "project" } else { "chat" });
        }
        if of.is_none() && self.forced_local(Path::new(&cwd)) {
            return "This chat's folder stays on the PC, so the chat can only be seen there.".into();
        }
        "That project is hidden on your other devices (turn on \"Show on my other devices\" for it on the PC).".into()
    }

    /// the owner turns "Show on my other devices" on or off for a project (PC only; the phone cannot change it)
    pub fn project_phone_set(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        let v = self.with_proj(pid, |r| {
            r["phoneShow"] = json!(on);
            Ok(r.clone())
        })?;
        self.phones.hide(|sid| self.phone_sid_visible(sid));
        self.node_log("phone", format!("\"{}\" is now {} on the phone", str_of(&v, "name"), if on { "shown" } else { "hidden" }));
        self.emit_projects();
        self.project_get(pid)
    }

    // ---------------------------------------------------------------- log
    pub(crate) fn phone_who(&self, fp: &str) -> String {
        if crate::termdesk::here() {
            return "owner (this PC's terminal)".into();
        }
        let pc = self.phone_peers().iter().any(|p| p["fp"] == json!(fp) && p["form"] == json!("pc"));
        format!("owner ({} {})", if pc { "PC" } else { "phone" }, fp)
    }
    pub(crate) fn phone_log(&self, fp: &str, op: &str, ok: bool, text: String) {
        // (that record is of what other devices did, and they can read it: what is done at this PC, perhaps in a project they do not see,
        // is none of it)
        if crate::termdesk::here() {
            return;
        }
        let who = self.phone_who(fp);
        let e = json!({"at": now_ms(), "by": who, "op": op, "ok": ok, "text": text});
        let f = self.cfg.state_dir.join("nodes").join("phone-log.jsonl");
        let _ = std::fs::create_dir_all(self.cfg.state_dir.join("nodes"));
        if let Ok(mut h) = std::fs::OpenOptions::new().create(true).append(true).open(&f) {
            use std::io::Write;
            let _ = writeln!(h, "{}", e);
        }
        self.node_log(if ok { "phone" } else { "refused" }, format!("{}: {}", who, text));
    }
    /// the phone log (newest first), for the My PCs page and the tests
    pub fn phone_log_read(&self, n: usize) -> Vec<Value> {
        let t = std::fs::read_to_string(self.cfg.state_dir.join("nodes").join("phone-log.jsonl")).unwrap_or_default();
        t.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()).take(n).collect()
    }
    /// remove a paired phone: its key is refused from now on and any open link is cut
    pub fn phone_remove(&self, id: &str) -> Result<Value, String> {
        let p = self.phone_peers().into_iter().find(|p| p["id"] == json!(id)).ok_or("That phone is not paired.")?;
        self.phone_peers_drop(id);
        let cut = self.phones.cut(id);
        self.up_forget(str_of(&p, "public"));
        self.notices_forget(id);
        self.node_log("removed", format!("removed the phone {} ({}): its key is refused from now on{}", str_of(&p, "name"), str_of(&p, "fp"), if cut > 0 { "; its open link was cut" } else { "" }));
        Ok(self.nodes_view())
    }

    /// a device's message is answered: what it is told, with the beginning of its own message and nothing of the answer. Nothing
    /// when the owner stopped it, when the chat is not shown on devices any more, or while that message still waits for its model
    fn phone_answered(&self, sid: &str, aborted: bool) -> Option<Value> {
        let about = self.phones.a().get(sid).map(|a| a.1.clone())?;
        let e = self.phone_answer(sid, aborted, &about);
        if e.is_some() {
            self.phones.a().remove(sid);
        }
        e.filter(|e| e.is_object())
    }
    /// what is told of it: nothing yet while the message waits for its model, null = there is nothing to tell
    pub(crate) fn phone_answer(&self, sid: &str, aborted: bool, about: &str) -> Option<Value> {
        let shown = self.phone_sid_visible(sid);
        let failed = {
            let c = self.lock();
            if c.index["chats"][sid]["waiting"].is_object() && !aborted {
                return None;
            }
            let failed = c.by_sid.get(sid).and_then(|l| c.lives.get(l)).is_some_and(|l| l.error.is_some());
            // (what was over is the turn before it: this message waits in the queue, queue.rs)
            if !failed && !aborted && c.index["chats"][sid]["queue"].is_array() {
                return None;
            }
            failed
        };
        Some(if shown && !aborted { json!({"ev": "answered", "sid": sid, "about": about, "failed": failed}) } else { Value::Null })
    }

    // ---------------------------------------------------------------- one phone's link
    /// after the Noise handshake (nodes.rs host_conn, first frame "M"): only a pinned phone key is served
    pub(crate) fn phone_serve(self: &Arc<Self>, link: Link, remote: &[u8], from: String, place: crate::nodes::EarlyPlace) {
        let me = self.node_ident();
        let pk = odlink::hex(remote);
        let pid_ = odlink::node_id_of(remote);
        let (tx, rx) = sync_channel::<Value>(QUEUE);
        let watch: Watch = Default::default();
        // on the list of open links first, then looked up: a Remove in between finds the link, or this finds it removed
        let l = link.clone();
        let cid = self.phones.add(&pid_, tx, Arc::new(move || l.close()), &watch);
        let Some(peer) = self.peer_by_key(&pk, true) else {
            self.phones.drop_conn(cid);
            let _ = link.send(&json!({"ok": false, "error": "this phone is not paired with this PC (or it was removed): pair again with a code"}), &[]);
            link.close();
            self.node_log("refused", format!("refused an unpaired phone from {} (key {})", from, odlink::fingerprint(remote)));
            return;
        };
        drop(place);
        let fp = str_of(&peer, "fp").to_string();
        let (relay, addr) = self.whereabouts();
        if link.send(&self.notices_greet(json!({"ok": true, "id": me.id, "name": me.name, "fp": odlink::fingerprint(&me.public), "relay": relay, "addr": addr, "can": self.phone_can(), "app": self.phone_app_says(), "look": self.phone_look()})), &[]).is_err() {
            self.phones.drop_conn(cid);
            return;
        }
        self.peers_touch(&pid_);
        self.node_log("phone", format!("{} connected from {}", self.phone_who(&fp), from));
        // pushes: cards, the session it follows, list changes (coalesced), new escalations
        let (me2, l2, w2, peer2) = (self.clone(), link.clone(), watch.clone(), pid_.clone());
        let pushes = std::thread::Builder::new().spawn(move || me2.phone_pushes(rx, &w2, &peer2, |v| v.is_none_or(|v| l2.send(v, &[]).is_ok())));
        if pushes.is_err() {
            link.close();
        }
        link.timeout(Some(120000));
        let who = Who { fp: &fp, key: &pk, cid };
        let slow = Arc::new(());
        // (it ends with the last message that was read, also when the link is gone by then)
        let (turn, todo) = sync_channel::<(Value, Vec<u8>)>(16);
        {
            let (me, l2, w2, fp, pk) = (self.clone(), link.clone(), watch.clone(), fp.clone(), pk.clone());
            std::thread::spawn(move || {
                for (req, bytes) in todo {
                    if me.peer_by_key(&pk, true).is_none() {
                        break;
                    }
                    let r = me.phones.once(&pk, str_of(&req, "once"), || me.phone_handle(&Who { fp: &fp, key: &pk, cid }, str_of(&req, "op"), &req, &bytes, &w2));
                    let _ = l2.send(&answer_to(req["rid"].clone(), r), &[]);
                }
            });
        }
        while let Ok((req, bytes)) = link.recv() {
            // asked again for every request: the pairing may be gone since the last one
            if self.peer_by_key(&pk, true).is_none() {
                break;
            }
            let rid = req["rid"].clone();
            let op = str_of(&req, "op").to_string();
            if IN_TURN.contains(&op.as_str()) {
                if turn.send((req, bytes)).is_err() {
                    break;
                }
                continue;
            }
            if SLOW.contains(&op.as_str()) && Arc::strong_count(&slow) <= SLOW_MAX {
                let (me, l2, w2, fp, pk, mine) = (self.clone(), link.clone(), watch.clone(), fp.clone(), pk.clone(), slow.clone());
                std::thread::spawn(move || {
                    let r = me.phones.once(&pk, str_of(&req, "once"), || me.phone_handle(&Who { fp: &fp, key: &pk, cid }, &op, &req, &bytes, &w2));
                    let _ = l2.send(&answer_to(rid, r), &[]);
                    drop(mine);
                });
                continue;
            }
            let _order = (op == "transcript").then(|| watch.order());
            let r = self.phones.once(&pk, str_of(&req, "once"), || self.phone_handle(&who, &op, &req, &bytes, &watch));
            if link.send(&answer_to(rid, r), &[]).is_err() {
                break;
            }
        }
        self.phones.drop_conn(cid);
        link.close();
        self.up_link_ended(&who);
        self.node_log("phone", format!("{} disconnected", self.phone_who(&fp)));
    }

    /// what one device or terminal is told as it happens, until it is gone (`send` says so). None: a moment in which nothing happened
    pub(crate) fn phone_pushes(self: &Arc<Self>, rx: std::sync::mpsc::Receiver<Value>, w2: &Watch, peer2: &str, mut send: impl FnMut(Option<&Value>) -> bool) {
        let me2 = self;
        {
            let mut dirty = false;
            let mut last = 0u64;
            // may the followed session still be shown? asked again every second and whenever a project changed
            let mut may: Option<(String, u64, bool, bool)> = None;
            let mut known: HashSet<String> = me2.phone_open_escalations().into_iter().map(|e| str_of(&e, "id").to_string()).collect();
            loop {
                let v = match rx.recv_timeout(Duration::from_millis(250)) {
                    Ok(v) => Some(v),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                    Err(_) => break,
                };
                if v.is_none() && !send(None) {
                    return;
                }
                let mut out: Vec<Value> = vec![];
                let _order = w2.order();
                if let Some(v) = v {
                    let t = str_of(&v, "t");
                    let sid = str_of(&v, "sid").to_string();
                    if matches!(t, "sessions" | "projects" | "notice" | "approval_done") {
                        dirty = true;
                    }
                    if t == "look" {
                        out.push(json!({"ev": "look", "look": v["look"]}));
                    }
                    if t == "answered" {
                        out.extend(me2.phone_answered(&sid, v["aborted"] == json!(true)).map(|mut e| {
                            e["id"] = v["id"].clone();
                            e
                        }));
                    }
                    if t == "approval_done" {
                        // (with a number when the phone was told of the card through Google: it says "told" to it, or it goes that way too)
                        let mut e = json!({"ev": "card_done", "reqId": v["reqId"]});
                        if let Some(id) = me2.notices.done_id(peer2, &format!("card:{}", str_of(&v, "reqId"))) {
                            e["id"] = json!(id);
                        }
                        out.push(e);
                    }
                    if t == "push" {
                        out.push(json!({"ev": "push", "push": v["push"]}));
                    }
                    if t == "unseen" {
                        out.extend(unseen(&sid));
                    }
                    if t == "approval" {
                        let id = me2.notices.id_of(&format!("card:{}", str_of(&v, "reqId")));
                        if me2.phone_sid_visible(&sid) {
                            out.push(json!({"ev": "card", "id": id, "card": me2.phone_card(&sid, &v)}));
                        } else {
                            out.push(json!({"ev": "hidden_card", "id": id}));
                        }
                    }
                    if t == "projects" {
                        may = None;
                    }
                    // (what the transcript it loaded meanwhile holds already is left out)
                    let w = w2.now().filter(|f| f.0 == sid && !sid.is_empty() && v["seq"].as_u64().is_none_or(|n| n > f.1));
                    if w.is_some() && (TX_EVENTS.contains(&t) || t == "approval") {
                        if may.as_ref().is_none_or(|m| m.0 != sid || now_ms() >= m.1 + 1000) {
                            let ok = me2.phone_sid_visible(&sid);
                            may = Some((sid.clone(), now_ms(), ok, ok && me2.phone_sid_locked(&sid)));
                        }
                        if may.as_ref().is_some_and(|m| m.2) {
                            let card = t == "approval";
                            let mut e = if card { cap_strings(&v, TEXT_CAP) } else { v };
                            if may.as_ref().is_some_and(|m| m.3) {
                                for_app_locked(&mut e);
                            }
                            // (where a folder lies is for this PC's own terminal)
                            if card && !crate::termdesk::here() {
                                e["cwd"] = json!(basename(str_of(&e, "cwd")));
                            }
                            out.push(json!({"ev": "tx", "e": e}));
                        } else {
                            unwatch(w2, &sid);
                            out.extend(unseen(&sid));
                        }
                    }
                }
                if dirty && now_ms().saturating_sub(last) >= 600 {
                    dirty = false;
                    last = now_ms();
                    out.push(json!({"ev": "sessions"}));
                    for e in me2.phone_open_escalations() {
                        let id = str_of(&e, "id").to_string();
                        // (an app from before there were steps to try would show it as a question that waits)
                        if known.insert(id.clone()) && !(crate::checkin::is(&e) && me2.phone_app_before(peer2, crate::checkin::APP)) {
                            out.push(json!({"ev": "escalation", "id": me2.notices.id_of(&format!("esc:{}", id)), "escalation": e}));
                        }
                    }
                }
                for o in out {
                    if !send(Some(&o)) {
                        return;
                    }
                }
            }
        }
    }

    /// one request from the phone, checked against the phone's permission set
    pub(crate) fn phone_handle(self: &Arc<Self>, who: &Who, op: &str, req: &Value, bytes: &[u8], watch: &Watch) -> Result<Value, String> {
        let fp = who.fp;
        self.boundary_look();
        if !PHONE_OPS.contains(&op) {
            let e = format!("\"{}\" is not allowed from the phone (it can read your projects, answer cards and escalations, chat, send files of its own along, start or stop runs, and change settings; the PC's files, keys, sign-ins, boundaries and pairing stay on the PC)", one_line(op, 40));
            self.phone_log(fp, op, false, format!("refused \"{}\"", one_line(op, 40)));
            return Err(e);
        }
        let sid = str_of(req, "sid").to_string();
        let pid = str_of(req, "pid").to_string();
        let hidden = || self.phone_hidden(&sid, &pid);
        if CHATS_ONLY.contains(&op) && self.phone_sid_visible(&sid) && self.sub_of_sid(&sid).is_some() {
            return Err("This is the work of one of your chat's helpers. Write to the chat that gave it the work.".into());
        }
        match op {
            "hello" | "ping" => {
                if let Some(v) = req["app"].as_str() {
                    self.phone_app_told(who, v);
                }
                let me = self.node_ident();
                Ok(self.notices_greet(json!({"name": me.name, "fp": odlink::fingerprint(&me.public), "now": now_ms(), "look": self.phone_look()})))
            }
            "push_token" => self.notices_address(&odlink::node_id_of(&odlink::unhex(who.key).unwrap_or_default()), req),
            "told" => {
                self.notices.told(&odlink::node_id_of(&odlink::unhex(who.key).unwrap_or_default()), req["id"].as_u64().unwrap_or(0));
                Ok(json!({}))
            }
            "projects" => Ok(self.phone_projects()),
            "sessions" => {
                if !pid.is_empty() && !self.phone_pid_visible(&pid) {
                    return Err(hidden());
                }
                let mut l = self.phone_sessions(if pid.is_empty() { None } else { Some(&pid) }, req["archived"] == json!(true));
                // (the older ones are found with the search)
                let more = l.len().saturating_sub(LISTED);
                l.truncate(LISTED);
                Ok(json!({"list": l, "more": more}))
            }
            "transcript" => {
                if !self.phone_sid_visible(&sid) {
                    return Err(hidden());
                }
                // (the place a dot of the timeline leads to: only of a project that this device may see)
                let spot = if self.phone_pid_visible(str_of(&req["spot"], "pid")) { req["spot"].clone() } else { Value::Null };
                if req["watch"] == json!(false) {
                    return self.phone_transcript(&sid, &spot);
                }
                // followed from before the transcript is read, so that nothing falls between the two
                let was = watch.set(Some((sid.clone(), 0)));
                match self.phone_transcript(&sid, &spot) {
                    Ok(v) => {
                        watch.set(Some((sid.clone(), v["seq"].as_u64().unwrap_or(0))));
                        // the owner has it in front of them
                        self.session_seen(&sid);
                        Ok(v)
                    }
                    Err(e) => {
                        watch.set(was);
                        Err(e)
                    }
                }
            }
            "unwatch" => {
                // what came in while the page was open was seen as well
                if let Some((s, _)) = watch.set(None).filter(|f| self.phone_sid_visible(&f.0)) {
                    self.session_seen(&s);
                }
                Ok(json!({}))
            }
            "needs" => {
                let mut v = self.phone_needs();
                if self.phone_app_before(&odlink::node_id_of(&odlink::unhex(who.key).unwrap_or_default()), crate::checkin::APP) {
                    v["escalations"].as_array_mut().map(|l| l.retain(|e| !crate::checkin::is(e)));
                }
                Ok(v)
            }
            "answer" => {
                let reqid = str_of(req, "reqId").to_string();
                let choice = str_of(req, "choice").to_string();
                if !self.phone_sid_visible(&sid) {
                    self.phone_log(fp, op, false, format!("refused an answer to a card in a project hidden on other devices ({})", reqid));
                    return Err(hidden());
                }
                let who = self.phone_who(fp);
                let what = self.phone_card_what(&sid, &reqid);
                let r = match choice.as_str() {
                    "deny" | "once" => self.session_approval_by(&sid, &reqid, choice == "once", Some(json!({"who": who}))),
                    // a false positive would let that value out for good: a decision for the PC, where the hits are shown
                    "always" if reqid.starts_with("sec-") => Err("A secrets card can only be allowed once or denied from here. To let it pass every time, answer it on the PC.".into()),
                    "always" => self.session_approval_always_by(&sid, &reqid, &who),
                    // (a question with answers to tap: question.rs)
                    "said" => self.question_answer(&sid, &reqid, &req["a"]),
                    _ => Err("choice is deny, once, always or said".into()),
                };
                match &r {
                    Ok(v) => self.phone_log(
                        fp,
                        op,
                        true,
                        format!(
                            "{} {}{}",
                            match choice.as_str() {
                                "deny" => "denied",
                                "once" => "allowed once",
                                "said" => "answered",
                                _ => "allowed always for this project",
                            },
                            what,
                            v["rule"]["label"].as_str().map(|l| format!(" (rule: {})", l)).unwrap_or_default()
                        ),
                    ),
                    Err(e) => self.phone_log(fp, op, false, format!("could not {} {}: {}", choice, what, e)),
                }
                r
            }
            "escalation_answer" => {
                if !self.phone_pid_visible(&pid) {
                    return Err(hidden());
                }
                let eid = str_of(req, "eid").to_string();
                let r = self.esc_answer(&pid, &eid, req["rev"].as_u64(), str_of(req, "text"), &self.phone_who(fp));
                match &r {
                    Ok(_) => self.phone_log(fp, op, true, format!("answered escalation {}: {}", eid, one_line(str_of(req, "text"), 200))),
                    Err(e) => self.phone_log(fp, op, false, format!("could not answer escalation {}: {}", eid, e)),
                }
                r
            }
            "send" => {
                if !self.phone_sid_visible(&sid) {
                    return Err(hidden());
                }
                let text = str_of(req, "text").trim().to_string();
                // ("Send again" names the files of the message that did not go: they wait there with it, chats.rs)
                let w = self.lock().index["chats"][&sid]["waiting"].clone();
                let mut files = req["files"].clone();
                if let (Some(l), Some(kept)) = (files.as_array_mut(), w["files"].as_array().filter(|_| w["failed"] == json!(true))) {
                    l.retain(|f| !kept.contains(f));
                }
                let r = self.up_claim(who, &files).and_then(|l| {
                    let names = names_of(&l);
                    // (before it goes out: the answer may be quicker than this thread)
                    self.phones.tell(who, &sid, &text);
                    match self.person_send(&sid, &text, &ids_of(&l)) {
                        Ok(v) => Ok((v, names)),
                        Err(e) => {
                            self.phones.a().remove(&sid);
                            self.up_back(l);
                            Err(e)
                        }
                    }
                });
                match &r {
                    Ok((_, names)) => self.phone_log(fp, op, true, format!("sent to {}: {}{}", sid, one_line(&text, 200), names)),
                    Err(e) => self.phone_log(fp, op, false, format!("could not send to {}: {}", sid, e)),
                }
                r.map(|(v, _)| v)
            }
            // a message that waits in the queue of a chat: send it now, or take it out (its words come back)
            "queue" => {
                if !self.phone_sid_visible(&sid) {
                    return Err(hidden());
                }
                let (qid, take) = (str_of(req, "id").to_string(), str_of(req, "do") == "take");
                let r = if take { self.queue_take(&sid, &qid) } else { self.queue_now(&sid, &qid) };
                self.phone_log(fp, op, r.is_ok(), format!("{} a message in the queue of {}", if take { "took back" } else { "sent" }, sid));
                r.map(|v| json!({"text": v["text"]}))
            }
            "upload" => {
                let start = str_of(req, "step") == "start" && !for_new(req);
                if start && !(if sid.is_empty() { self.phone_pid_visible(&pid) } else { self.phone_sid_visible(&sid) }) {
                    self.phone_log(fp, op, false, "refused a file for a project hidden on other devices".into());
                    return Err(hidden());
                }
                self.up_request(who, req, bytes)
            }
            "files" => {
                // what the model that will answer gets of them: a new chat's, the one just picked, or the chat's own
                let picked = &req["model"];
                if for_new(req) {
                    let can = if picked.is_object() { self.attach_can_model(picked) } else { self.attach_can_model(&self.chat_catalogue()["last"]) };
                    return Ok(self.up_list(who, &can, &req["ids"]));
                }
                if !(if sid.is_empty() { self.phone_pid_visible(&pid) } else { self.phone_sid_visible(&sid) }) {
                    return Err(hidden());
                }
                let can = if picked.is_object() { self.attach_can_model(picked) } else { self.attach_can(Some(if sid.is_empty() { &pid } else { &sid })) };
                Ok(self.up_list(who, &can, &req["ids"]))
            }
            "catalog" => {
                let mut v = self.chat_catalogue();
                // (an app that does not know "Vabrik chooses" gets the model that would begin)
                if req["choose"] != json!(true) {
                    v.as_object_mut().map(|o| o.remove("choose"));
                    if crate::ladder::is(&v["last"]) {
                        v["last"] = self.chat_first(&self.chats_folder()).map(|(m, t)| json!({"provider": m["provider"], "id": m["id"], "thinking": t})).unwrap_or_default();
                    }
                }
                // (an app from before the full lists has no arrow to put them behind: it gets the favorites, and the last one used)
                if req["all"] != json!(true) {
                    let last = v["last"].clone();
                    if let Some(l) = v["list"].as_array_mut() {
                        l.retain(|m| m["fav"] != json!(false) || (m["provider"] == last["provider"] && m["id"] == last["id"]));
                    }
                }
                Ok(v)
            }
            "favorite" => {
                let r = self.favorite(str_of(req, "provider"), str_of(req, "id"), req["on"] == json!(true));
                self.phone_log(fp, op, r.is_ok(), format!("{}/{}: {}", str_of(req, "provider"), str_of(req, "id"), if req["on"] == json!(true) { "a favorite" } else { "no favorite" }));
                r
            }
            "chat_new" => {
                if !pid.is_empty() && !self.phone_pid_visible(&pid) {
                    self.phone_log(fp, op, false, "refused a chat in a project hidden on other devices".into());
                    return Err(hidden());
                }
                self.phone_chat_new(who, req)
            }
            "chat_set" => {
                if !self.phone_sid_visible(&sid) {
                    self.phone_log(fp, op, false, "refused a change to a chat of a project hidden on other devices".into());
                    return Err(hidden());
                }
                self.phone_chat_set(who, &sid, req)
            }
            // (all there are, for the list in the menu)
            "pages" if pid.is_empty() && sid.is_empty() => Ok(json!({"list": self.weaves(true)})),
            // (a web page that stands as a card under an answer: made.rs)
            "page" if str_of(req, "id").starts_with("made-") => {
                if !self.phone_sid_visible(&sid) {
                    return Err(hidden());
                }
                self.phone_made(&sid, req)
            }
            "pages" | "page" => {
                let place = if pid.is_empty() { self.phone_sid_place(&sid) } else { (Some(pid.clone()), String::new()) };
                // a page that a chat without a project made: of that chat, if this device may see it
                if place.0.is_none() && op == "page" && self.phone_sid_visible(&sid) {
                    return self.phone_page(crate::chats::PLAIN, req);
                }
                let pid = place.0.unwrap_or_default();
                if !self.phone_pid_visible(&pid) {
                    return Err(hidden());
                }
                if op == "pages" { self.phone_pages(&pid) } else { self.phone_page(&pid, req) }
            }
            "pic" => {
                if req["up"].is_null() && !self.phone_sid_visible(&sid) {
                    return Err(hidden());
                }
                self.phone_pic(who, &sid, req)
            }
            // (of no chat: the phone app itself, made.rs)
            "file" if sid.is_empty() && str_of(req, "file").starts_with(vabrik_phone::APP_FILE) => self.phone_file(who, "", req),
            "file" if !self.phone_sid_visible(&sid) => Err(hidden()),
            "file" => self.phone_file(who, &sid, req),
            #[cfg(feature = "voice")]
            "hear" => self.phone_hear(who, req, bytes),
            #[cfg(feature = "voice")]
            "speak" => self.phone_speak(who, req),
            // ---- phonework.rs
            "team" | "team_set" | "work" | "work_diff" | "work_do" | "board_add" | "board_note" | "plan_new" if !self.phone_pid_visible(&pid) => {
                if !matches!(op, "team" | "work" | "work_diff") {
                    self.phone_log(fp, op, false, "refused a change to a project hidden on other devices".into());
                }
                Err(hidden())
            }
            "team" => self.phone_team(&pid),
            "team_set" => self.phone_team_set(who, &pid, req),
            "work" => self.phone_work(&pid),
            "work_diff" => self.phone_work_diff(&pid, str_of(req, "id")),
            "work_do" => self.phone_work_do(who, &pid, req),
            "board_add" | "board_note" => self.phone_board_change(who, &pid, op, req),
            "research_ask" => self.phone_research(who, str_of(req, "q")),
            "set_page" | "set_do" if !pid.is_empty() && !self.phone_pid_visible(&pid) => {
                if op == "set_do" {
                    self.phone_log(fp, op, false, "refused a change to a project hidden on other devices".into());
                }
                Err(hidden())
            }
            "commands" | "command" => {
                let (s, p) = (Some(sid.as_str()).filter(|x| !x.is_empty()), Some(pid.as_str()).filter(|x| !x.is_empty()));
                if s.is_some_and(|s| !self.phone_sid_visible(s)) || p.is_some_and(|p| !self.phone_pid_visible(p)) {
                    return Err(hidden());
                }
                if op == "commands" { Ok(self.phone_commands(s, p)) } else { self.phone_command(who, s, p, str_of(req, "text").trim()) }
            }
            // what fits behind an @ or a $ (shorts.rs): nothing of a folder that stays on this PC, and no name that says it holds secrets
            "names" => {
                let (s, p) = (Some(sid.as_str()).filter(|x| !x.is_empty()), Some(pid.as_str()).filter(|x| !x.is_empty()));
                if s.is_some_and(|s| !self.phone_sid_visible(s)) || p.is_some_and(|p| !self.phone_pid_visible(p)) {
                    return Err(hidden());
                }
                let sign = str_of(req, "sign").chars().next().unwrap_or('@');
                Ok(json!({"sign": sign.to_string(), "q": req["q"], "list": self.short_names(s, p, None, sign, str_of(req, "q"), !crate::termdesk::here())}))
            }
            // a likely next message for the empty box (suggest.rs)
            "suggest" => {
                if !self.phone_sid_visible(&sid) {
                    return Err(hidden());
                }
                Ok(self.suggest(&sid))
            }
            // the owner's own command in a chat's folder
            "run" => {
                if !self.phone_sid_visible(&sid) {
                    return Err(hidden());
                }
                let cmd = str_of(req, "cmd").trim();
                let r = if self.phone_sid_locked(&sid) { Err("This folder stays on the PC. Run your command there.".into()) } else if self.short_stays(&sid, cmd) { Err("That command names a folder that stays on the PC. Run it there.".into()) } else { self.short_run(&sid, cmd) };
                self.phone_log(fp, op, r.is_ok(), format!("in {}: {}{}", sid, one_line(cmd, 200), r.as_ref().err().map(|e| format!(": {}", one_line(e, 120))).unwrap_or_default()));
                r
            }
            // what fills the context of a chat: only of one the device may see
            "set_page" | "set_do" if str_of(req, "page").strip_prefix("room:").is_some_and(|s| !self.phone_sid_visible(s)) => Err(self.phone_hidden(str_of(req, "page").trim_start_matches("room:"), "")),
            "set_page" => self.set_page(str_of(req, "page"), &pid),
            "set_do" => self.set_do(who, str_of(req, "page"), &pid, str_of(req, "key"), &req["value"], req["seen"].as_str()),
            "look_set" => {
                crate::ui::look::put(&self.cfg.state_dir, &req["look"])?;
                self.phone_log(fp, op, true, format!("colours: {}", crate::ui::look::words(&req["look"])));
                // (the window puts them on, and every other device hears of it)
                self.emit(json!({"t": "look_put"}));
                self.look_changed();
                Ok(json!({"ok": true}))
            }
            "plan_new" => self.phone_plan_new(who, &pid, req),
            "plan" => {
                let id = str_of(req, "id");
                if id.is_empty() && !self.phone_pid_visible(&pid) {
                    return Err(hidden());
                }
                self.phone_plan(&pid, id, &|p| self.phone_pid_visible(p))
            }
            "plan_do" => self.phone_plan_do(who, req, &|p| self.phone_pid_visible(p)),
            "search" => {
                let mut rows = self.phone_sessions(None, false);
                rows.extend(self.phone_sessions(None, true));
                self.phone_search(str_of(req, "q"), rows)
            }
            "chat_rename" | "chat_archive" | "chat_pin" | "chat_delete" => {
                if !self.phone_sid_visible(&sid) {
                    self.phone_log(fp, op, false, "refused a change to a chat of a project hidden on other devices".into());
                    return Err(hidden());
                }
                self.phone_chat_keep(who, &sid, op, req)
            }
            "project_new" => self.phone_project_new(who, req),
            // step (after what is in hand) | now | go (it carries on)
            "pause" => {
                if !self.phone_pid_visible(&pid) {
                    self.phone_log(fp, op, false, "refused a pause of a project hidden on other devices".into());
                    return Err(hidden());
                }
                let r = match str_of(req, "how") {
                    "go" => self.project_resume(&pid),
                    h @ ("step" | "now") => match str_of(req, "until").trim() {
                        "" => Ok(None),
                        t => crate::pause::moment(t, now_ms()).map(Some),
                    }
                    .and_then(|t| self.project_pause(&pid, h == "now", t)),
                    _ => Err("That is no way to pause a project.".into()),
                };
                self.phone_log(fp, op, r.is_ok(), format!("{} {}", if str_of(req, "how") == "go" { "resumed" } else { "paused" }, pid));
                r.map(|p| json!({"pid": pid, "paused": crate::pause::is(&p).then(|| crate::pause::say(&p, now_ms()))}))
            }
            "new_session" => {
                if !self.phone_pid_visible(&pid) {
                    return Err(hidden());
                }
                let text = str_of(req, "text").trim().to_string();
                let l = match self.up_claim(who, &req["files"]) {
                    Ok(l) if text.is_empty() && l.is_empty() => return Err("Write the first message for the architect.".into()),
                    Ok(l) => l,
                    Err(e) => {
                        self.phone_log(fp, op, false, format!("could not start a run in project {}: {}", pid, e));
                        return Err(e);
                    }
                };
                let nsid = match self.project_session_new(&pid) {
                    Ok(s) => str_of(&s, "id").to_string(),
                    Err(e) => {
                        self.up_back(l);
                        return Err(e);
                    }
                };
                let r = self.session_prompt_with(&nsid, &text, &ids_of(&l));
                self.phone_log(fp, op, r.is_ok(), format!("started a run in project {} (session {}): {}{}", pid, nsid, one_line(&text, 200), names_of(&l)));
                if let Err(e) = r {
                    self.up_back(l);
                    return Err(e);
                }
                Ok(json!({"sid": nsid}))
            }
            "stop" => {
                if !self.phone_sid_visible(&sid) {
                    return Err(hidden());
                }
                let r = self.session_abort(&sid);
                self.phone_log(fp, op, r.is_ok(), format!("stopped {}", sid));
                r
            }
            "board" => {
                if !self.phone_pid_visible(&pid) {
                    return Err(hidden());
                }
                self.phone_board(&pid)
            }
            "timeline" => {
                if !self.phone_pid_visible(&pid) {
                    return Err(hidden());
                }
                // (a dot was pressed: which chat it belongs to)
                if let Some(n) = req["at"].as_u64() {
                    return self.spot_chat(&pid, n);
                }
                let part = req["part"].as_array().map(|p| (p.first().and_then(Value::as_f64).unwrap_or(0.0), p.get(1).and_then(Value::as_f64).unwrap_or(0.0)));
                self.phone_timeline(&pid, req["nth"].as_u64(), part)
            }
            _ => Err("unknown request".into()),
        }
    }

    // ---------------------------------------------------------------- what the phone sees
    /// the owner chose other colours: their devices wear them too. Only what look.rs `saved` gives, the names of a palette and
    /// a texture out of its own lists, and two switches
    pub(crate) fn look_changed(&self) {
        self.phones.tap(&json!({"t": "look", "look": self.phone_look()}), &self.notices);
    }
    fn phone_projects(&self) -> Value {
        let sessions = self.list_sessions();
        let needs = self.phone_needs();
        let mut list = vec![];
        let mut hidden = 0;
        for p in self.projects_list() {
            if !self.phone_sees(&p) {
                hidden += 1;
                continue;
            }
            let id = str_of(&p, "id").to_string();
            let mine: Vec<&Value> = sessions.iter().filter(|s| s["project"] == json!(id)).collect();
            let cards = needs["cards"].as_array().map(|a| a.iter().filter(|c| c["project"] == json!(id)).count()).unwrap_or(0);
            let escs = needs["escalations"].as_array().map(|a| a.iter().filter(|e| e["pid"] == json!(id) && !crate::checkin::is(e)).count()).unwrap_or(0);
            let board = p["board"].as_array().cloned().unwrap_or_default();
            let open = board.iter().filter(|t| !matches!(str_of(t, "status"), "done" | "failed" | "refused" | "stopped")).count();
            list.push(json!({"id": id, "name": p["name"], "folder": basename(str_of(&p, "folder")), "sessions": mine.len(), "away": p["away"], "paused": crate::pause::is(&p).then(|| crate::pause::say(&p, now_ms())),
                "working": mine.iter().any(|s| matches!(str_of(s, "status"), "working" | "queued" | "waiting")), "cards": cards, "escalations": escs,
                "pages": p["pages"].as_array().map(|a| a.len()).unwrap_or(0), "newPages": p["pages"].as_array().map(|a| a.iter().filter(|x| x["seen"] != json!(true)).count()).unwrap_or(0),
                "work": if p["forcedLocal"] == json!(true) { 0 } else { crate::phonework::waiting_work(&p) }, "model": self.name_of(&p["architect"], &p["architect"]["label"]),
                "begins": p["begins"], "openTasks": open, "tasks": board.len(), "architect": self.name_of(&p["architect"], &p["architect"]["label"]), "updated": mine.iter().filter_map(|s| s["updated"].as_u64()).max()}));
        }
        let plain = self.phone_sessions(None, false).into_iter().filter(|s| s["project"].is_null()).count();
        json!({"list": list, "hidden": hidden, "plainSessions": plain})
    }
    fn phone_sessions(&self, pid: Option<&str>, archived: bool) -> Vec<Value> {
        let vis: HashMap<String, bool> = self.projects_list().iter().map(|p| (str_of(p, "id").to_string(), self.phone_sees(p))).collect();
        // (those the owner keeps at the top come first, as in the window)
        let mut l = self.list_sessions();
        l.sort_by_key(|s| s["pinned"] != json!(true));
        let chats = self.lock().index["chats"].clone();
        let here = crate::termdesk::here();
        // (what a model asked the web is seen where the chat is that it asked in, as in phone_sid_visible)
        let open = |s: &Value| match s["project"].as_str() {
            Some(p) => vis.get(p).copied().unwrap_or(false),
            None => here || !self.forced_local(Path::new(str_of(s, "cwd"))),
        };
        let shut: HashSet<String> = if here { Default::default() } else {
            let of: HashMap<&str, &Value> = l.iter().map(|s| (str_of(s, "id"), s)).collect();
            l.iter().filter(|s| asked_by_a_model(s) && !of.get(str_of(s, "asker")).is_some_and(|a| open(a))).map(|s| str_of(s, "id").to_string()).collect()
        };
        l.into_iter()
            .filter(|s| (s["archived"] == json!(true)) == archived && s["kind"] != json!("chain"))
            .filter(|s| (pid.is_none() || s["project"].as_str() == pid) && !shut.contains(str_of(s, "id")) && open(s))
            .map(|s| {
                let helpers = crate::subagents::chosen(&chats[str_of(&s, "id")]).map(|c| { let (p, id) = crate::projects::mref_of(&c["model"]); self.chat_label(&p, &id) });
                let subs: Vec<Value> = s["subs"].as_array().map(|a| a.iter().map(|x| json!({"id": x["id"], "role": x["role"], "status": x["status"], "model": self.name_of(&x["model"], &x["modelLabel"]), "sid": x["sid"], "since": x["started"], "task": x["task"]})).collect()).unwrap_or_default();
                // (where a chat works is a place on this PC: only its own terminal hears it)
                let cwd = if crate::termdesk::here() { s["cwd"].clone() } else { Value::Null };
                json!({"id": s["id"], "title": s["title"], "status": s["status"], "updated": s["updated"], "project": s["project"], "projectName": s["projectName"], "cwd": cwd,
                    "model": s["model"]["label"], "last": unmarked(str_of(&s, "last")), "paused": s["paused"], "research": s["research"], "archived": s["archived"] == json!(true), "pinned": s["pinned"] == json!(true), "folder": s["folder"], "live": s["live"], "run": s["run"], "unread": s["unread"], "subs": subs, "subagents": helpers})
            })
            .collect()
    }
    fn phone_card_what(&self, sid: &str, req: &str) -> String {
        let c = self.lock();
        c.by_sid
            .get(sid)
            .and_then(|lid| c.lives.get(lid))
            .and_then(|l| l.pending.iter().find(|(r, _)| r == req).map(|(_, p)| format!("{} {}", str_of(p, "tool"), crate::rules::card_what(p))))
            .unwrap_or_else(|| format!("card {}", req))
    }
    /// a card as the phone shows it: what, where, which role, and what Always would do (or why it never can)
    pub(crate) fn phone_card(&self, sid: &str, v: &Value) -> Value {
        let (pid, _) = self.phone_sid_place(sid);
        let (pname, role) = {
            let c = self.lock();
            let pname = pid.as_ref().and_then(|p| c.projects.recs.get(p)).map(|r| str_of(r, "name").to_string());
            let role = c.by_sid.get(sid).and_then(|lid| c.lives.get(lid)).map(|l| match &l.kind {
                LiveKind::Orch { .. } => "architect".to_string(),
                LiveKind::Disp { .. } => "dispatcher".to_string(),
                LiveKind::Sub { pid, sub, .. } => c.projects.recs.get(pid).and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).map(|s| str_of(s, "role").to_string()))).unwrap_or_else(|| "sub-agent".into()),
                LiveKind::Plain => "session".to_string(),
                LiveKind::Research => "research".to_string(),
            });
            (pname, role)
        };
        let p = json!({"tool": v["tool"], "input": v["input"]});
        // (this PC's own terminal can show all of it, and hears where the folder lies)
        let (most, cwd) = if crate::termdesk::here() { (200_000, v["cwd"].clone()) } else { (2000, json!(basename(str_of(v, "cwd")))) };
        json!({"sid": sid, "reqId": v["reqId"], "tool": v["tool"], "what": crate::rules::card_all(&p), "input": cap_strings(&v["input"], most), "cwd": cwd,
            "warn": v["warn"], "always": v["always"], "never": v["never"], "why": v["why"], "own": v["own"], "plain": v["plain"], "node": v["node"], "project": pid, "projectName": pname, "role": role, "secrets": str_of(v, "reqId").starts_with("sec-"), "at": now_ms()})
    }
    /// the "needs you" list: open cards and open escalations of the projects shown on the phone, and how many are hidden
    fn phone_needs(&self) -> Value {
        let pend: Vec<(String, String, Value)> = {
            let c = self.lock();
            c.lives.values().filter_map(|l| l.id.clone().map(|sid| (sid, l))).flat_map(|(sid, l)| l.pending.iter().map(move |(r, p)| (sid.clone(), r.clone(), p.clone()))).collect()
        };
        let mut cards = vec![];
        let mut hidden = 0;
        let mut vis_cache: HashMap<String, bool> = HashMap::new();
        let mut visible = |s: &Shared, sid: &str| *vis_cache.entry(sid.to_string()).or_insert_with(|| s.phone_sid_visible(sid));
        for (sid, req, p) in pend {
            if !visible(self, &sid) {
                hidden += 1;
                continue;
            }
            let mut ev = json!({"reqId": req, "tool": p["tool"], "input": p["input"], "cwd": p["cwd"], "warn": if p["warn"].is_array() { p["warn"].clone() } else { json!([]) }, "always": p["always"], "never": p["never"], "why": p["why"], "own": p["own"], "plain": p["plain"], "node": p["node"]});
            ev["sid"] = json!(sid);
            cards.push(self.phone_card(&sid, &ev));
        }
        let mut escalations = self.phone_open_escalations();
        let hidden_esc = {
            let c = self.lock();
            c.projects.recs.values().filter(|r| !self.phone_sees(r)).map(|r| r["escalations"].as_array().map(|a| a.iter().filter(|e| e["answer"].is_null() && !crate::checkin::is(e) && !crate::arch::esc_dead(r, e)).count()).unwrap_or(0)).sum::<usize>()
        };
        escalations.truncate(100);
        json!({"cards": cards, "escalations": escalations, "hidden": hidden + hidden_esc})
    }
    /// how many questions of a project the phone's list calls waiting
    pub(crate) fn phone_waits(&self, pid: &str) -> u64 {
        self.phone_projects()["list"].as_array().into_iter().flatten().find(|p| p["id"] == json!(pid)).map_or(0, |p| p["escalations"].as_u64().unwrap_or(0) + p["cards"].as_u64().unwrap_or(0))
    }
    pub(crate) fn phone_open_escalations(&self) -> Vec<Value> {
        let recs: Vec<Value> = self.lock().projects.recs.values().cloned().collect();
        let mut out = vec![];
        for r in recs {
            if !self.phone_sees(&r) {
                continue;
            }
            for e in r["escalations"].as_array().cloned().unwrap_or_default() {
                if e["answer"].is_null() && crate::checkin::is(&e) {
                    // (of a folder that stays on the PC no more than that there is something)
                    let open = self.phone_open(str_of(&r, "id")).is_ok();
                    let text = if open { cap(str_of(&e, "text"), TEXT_CAP) } else { "Look at it in Vabrik on the PC.".into() };
                    out.push(json!({"pid": r["id"], "projectName": r["name"], "id": e["id"], "sid": e["sid"], "kind": e["kind"], "text": text, "from": e["from"], "at": e["at"], "ownerMay": true, "held": crate::checkin::held(&r),
                        "next": if open { e["next"].clone() } else { Value::Null }, "tests": if open { e["tests"].clone() } else { Value::Null }, "rev": e["rev"], "pics": if open { e["pics"].clone() } else { json!([]) },
                        "try": if open { e["try"].clone() } else { Value::Null }, "play": open && e["file"].is_string()}));
                } else if e["answer"].is_null() && !crate::arch::esc_dead(&r, &e) {
                    out.push(json!({"pid": r["id"], "projectName": r["name"], "id": e["id"], "sid": e["sid"], "kind": e["kind"], "text": cap(str_of(&e, "text"), TEXT_CAP), "from": e["from"],
                        "run": e["run"], "step": e["step"], "at": e["at"], "ownerMay": e["kind"] != json!("done")}));
                }
            }
        }
        out.sort_by_key(|e| e["at"].as_u64().unwrap_or(0));
        out
    }
    fn phone_board(&self, pid: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let tasks: Vec<Value> = rec["board"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .rev()
            .take(200)
            .map(|t| {
                json!({"id": t["id"], "title": t["title"], "status": t["status"], "kind": t["kind"], "owner": t["owner"], "updated": t["updated"],
                    "report": cap(str_of(t, "report"), 600), "reportStatus": t["reportStatus"], "escalations": t["escalations"],
                    "note": t["notes"].as_array().and_then(|a| a.last()).map(|n| n["text"].clone())})
            })
            .collect();
        let mut counts = json!({});
        for s in crate::board::STATUSES {
            counts[s] = json!(rec["board"].as_array().map(|a| a.iter().filter(|t| t["status"] == json!(s)).count()).unwrap_or(0));
        }
        Ok(json!({"pid": pid, "name": rec["name"], "tasks": tasks, "counts": counts}))
    }
    /// a run's lanes, bars and marks (times in seconds from its start), small enough for a phone: the `nth` of them, or the latest
    /// `part`: from .. to in seconds, what the phone looks at closely (0, 0: the whole run). A phone app from before 0.28.0 names none,
    /// and draws every dot it gets as a large one: it gets the last ones only
    fn phone_timeline(&self, pid: &str, nth: Option<u64>, part: Option<(f64, f64)>) -> Result<Value, String> {
        let tl = self.tl_read(pid)?;
        let evs = tl["events"].as_array().cloned().unwrap_or_default();
        let runs = crate::timeline::runs_of(&evs);
        let nth = nth.filter(|n| *n > 0).map(|n| n.min(runs.len() as u64) as usize).unwrap_or(runs.len());
        let run = nth.checked_sub(1).and_then(|i| runs.get(i)).map(|r| r.id.clone());
        let m = crate::timeline::build(&evs, &crate::timeline::BuildOpts { run: run.clone(), now_ms: now_ms(), born_ms: self.tl.born });
        let labels = self.labels();
        // (a part of a long run: the bars that reach into it, and as much again on either side for the finger that moves on)
        let (from, to) = part.filter(|p| p.1 > p.0).map_or((f64::MIN, f64::MAX), |(a, b)| (a - (b - a), b + (b - a)));
        let lanes: Vec<Value> = m
            .lanes
            .iter()
            .take(if part.is_some() { 32 } else { 16 })
            .map(|l| {
                let spans: Vec<Value> = l.spans.iter().rev().filter_map(|&i| m.spans.get(i)).filter(|s| s.t1 >= from && s.t0 <= to).take(if part.is_some() { 200 } else { 60 }).map(|s| json!([s.t0, s.t1, format!("{:?}", s.k).to_lowercase(), s.open, cap(&s.label, 60)])).collect();
                let num = |k: &crate::timeline::Mark| evs.get(k.ev).map(|e| e["n"].clone()).unwrap_or_default();
                let marks: Vec<Value> = match part {
                    Some((a, b)) => m.few_marks(l, a, b).into_iter().map(|k| json!([(k.t * 100.0).round() / 100.0, k.k.legend(), num(k)])).collect(),
                    None => l.marks.iter().rev().take(80).filter_map(|&i| m.marks.get(i)).map(|k| json!([k.t, k.k.legend(), num(k)])).collect(),
                };
                json!({"role": crate::timeline::called(&l.role), "model": labels.get(&l.model).unwrap_or(&l.model), "cloud": l.cloud, "sys": l.sys, "spans": spans, "marks": marks, "waits": l.waits})
            })
            .collect();
        let counts: Vec<Value> = m.kind_counts.iter().map(|(k, n)| json!([k.legend(), n])).collect();
        Ok(json!({"pid": pid, "run": run, "runs": runs.len(), "nth": nth, "origin": m.origin, "tEnd": m.t_end, "live": m.live, "lanes": lanes, "counts": counts}))
    }
}

/// the phone app's file that came with Vabrik, for the window to show or hand out: {path, version, bytes}. Null when it is not here
/// (installer\make.py puts it into `phone` with its version beside it), or not the file that was put there. On a PC with the source folder
/// it is the one built last, with what the build wrote beside it (android\build-apk.ps1); without that it says no version
pub fn phone_app(cfg: &Config) -> Value {
    let known = |f: &Path| match (read_json(&f.with_extension("json")), std::fs::metadata(f)) {
        (Some(v), Ok(m)) => Some(if v["bytes"] == json!(m.len()) { json!({"path": f.to_string_lossy(), "version": v["version"], "bytes": m.len()}) } else { Value::Null }),
        _ => None,
    };
    if let Some(v) = known(&cfg.llm_root.join("phone").join("vabrik-phone.apk")) {
        return v;
    }
    let f = desk_dir(&cfg.llm_root).join(crate::os::rel(r"android\out\vabrik-phone.apk"));
    if let Some(v) = known(&f).filter(|v| !v.is_null()) {
        return v;
    }
    std::fs::metadata(&f).map(|m| json!({"path": f.to_string_lossy(), "version": "", "bytes": m.len()})).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nodes::tests::{until, Desk};

    /// a removed phone is in no copy of the list: a damaged list is replaced by that copy, and would let it in again
    #[test]
    fn a_removed_phone_does_not_come_back_with_a_damaged_list() {
        let d = Desk::new("R");
        d.phone("P", &d.code(CodeFor::Control)).unwrap();
        let id = str_of(&d.be.phone_peers()[0], "id").to_string();
        // (as after a day of use: the second copy knows the phone)
        let f = d.be.cfg.state_dir.join("nodes").join("peers.json");
        std::fs::copy(&f, crate::store::backup_of(&f)).unwrap();
        d.be.phone_remove(&id).unwrap();
        let t = std::fs::read_to_string(&f).unwrap();
        std::fs::write(&f, &t[..t.len() / 2]).unwrap();
        assert!(d.be.phone_peers().is_empty() && !std::fs::read_to_string(crate::store::backup_of(&f)).is_ok_and(|t| t.contains(&id)));
    }
    /// a chat that is gone is said to be gone; the older ones are counted and found; and a question to the web that a model asked in a hidden
    /// chat is as hidden as that chat
    #[test]
    fn what_a_phone_is_told_of_chats() {
        let (base, be) = crate::core::of_test(&["kept"]);
        let who = Who { fp: "", key: "", cid: 0 };
        let ask = |op: &str, q: Value| be.phone_handle(&who, op, &q, &[], &Default::default());
        let work = base.join("work");
        let shut = crate::core::chat_of_test(&be, &base.join("kept"), &["Hello"]);
        let asked = |by: &str| {
            let id = crate::core::chat_of_test(&be, &work, &["What does the zebra plan cost?"]);
            let f = be.cfg.sessions_dir.join(format!("{}.jsonl", id));
            let t = std::fs::read_to_string(&f).unwrap();
            let (head, rest) = t.split_once('\n').unwrap();
            let mut head: Value = serde_json::from_str(head).unwrap();
            (head["provider"], head["askedBy"]) = (json!("research"), json!({"model": "A model", "sid": by}));
            std::fs::write(&f, format!("{}\n{}", head, rest)).unwrap();
            id
        };
        let open = crate::core::chat_of_test(&be, &work, &["Hello"]);
        let (theirs, ours) = (asked(&shut), asked(&open));
        assert!(ask("transcript", json!({"sid": "no-such"})).is_err_and(|e| e.contains("not there any more")));
        assert!(ask("transcript", json!({"sid": shut})).is_err_and(|e| e.contains("stays on the PC")));
        assert!(ask("transcript", json!({"sid": theirs})).is_err() && ask("transcript", json!({"sid": ours, "watch": false})).is_ok());
        for i in 0..LISTED {
            crate::core::chat_of_test(&be, &work, &[&format!("Number {}", i)]);
        }
        let l = ask("sessions", json!({})).unwrap();
        assert_eq!((l["list"].as_array().map(Vec::len), l["more"].as_u64()), (Some(LISTED), Some(2)));
        assert!(!l.to_string().contains(&theirs) && !l.to_string().contains(&shut));
        assert!(ask("log", json!({"sid": open})).is_err_and(|e| e.contains("not allowed from the phone")));
        let _ = std::fs::remove_dir_all(base);
    }
    #[test]
    fn the_phone_app_that_came_along_is_found_with_its_version() {
        let mut c = Config::load(&|_| None);
        c.llm_root = std::env::temp_dir().join(format!("od-apk-{}", rand_hex(4)));
        let d = c.llm_root.join("phone");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("vabrik-phone.apk"), "12345").unwrap();
        // (as installer\make.py writes it)
        std::fs::write(d.join("vabrik-phone.json"), r#"{"version": "0.5.0", "bytes": 5, "sha256": "x"}"#).unwrap();
        let v = phone_app(&c);
        assert_eq!((str_of(&v, "version"), &v["bytes"], Path::new(str_of(&v, "path"))), ("0.5.0", &json!(5), d.join("vabrik-phone.apk").as_path()));
        std::fs::write(d.join("vabrik-phone.apk"), "123456").unwrap();
        assert_eq!(phone_app(&c), Value::Null);
        let _ = std::fs::remove_dir_all(&c.llm_root);
    }
    use crate::nodes::CodeFor;

    #[test]
    fn a_device_gets_what_it_needs_of_an_event() {
        let d = json!({"t": "delta", "sid": "s-1", "delta": "x".repeat(9000)});
        let of = |s: &str, n: u64| (s.to_string(), n);
        assert!(for_device(&d, None).is_none() && for_device(&d, Some(&of("s-2", 0))).is_none());
        assert_eq!(for_device(&d, Some(&of("s-1", 0))).unwrap()["delta"].as_str().unwrap().len(), TEXT_CAP + 3);
        // what the loaded transcript holds does not come again
        let u = json!({"t": "user", "sid": "s-1", "text": "hi", "seq": 7});
        assert!(for_device(&u, Some(&of("s-1", 7))).is_none() && for_device(&u, Some(&of("s-1", 6))).is_some());
        assert_eq!(for_device(&json!({"t": "sessions", "list": [1, 2]}), None), Some(json!({"t": "sessions"})));
        assert!(for_device(&json!({"t": "approval", "sid": "s-2", "reqId": "r"}), None).unwrap()["reqId"].is_string());
        assert!(for_device(&json!({"t": "nodes_log"}), Some(&of("s-1", 0))).is_none());
    }

    /// a device that is connected, follows a session and reads nothing: no event in the app waits for it, it is let go when
    /// it is too far behind and may come back; Remove does not wait for it either
    #[test]
    fn a_device_that_reads_nothing_holds_up_nobody() {
        let d = Desk::new("A");
        let (keys, pin) = d.phone("P", &d.code(CodeFor::Control)).unwrap();
        let id = str_of(&d.be.phone_peers()[0], "id").to_string();
        let folder = d.dir.join("proj").to_string_lossy().into_owned();
        d.be.lock().projects.recs.insert("p-1".into(), json!({"id": "p-1", "name": "P", "folder": folder, "sessions": ["s-1"]}));
        assert!(d.be.phone_sid_visible("s-1"));
        let connect = || {
            let mut s = odlink::Dialer::dial(&odlink::Direct { addr: d.addr.clone() }).unwrap();
            odlink::write_frame(&mut s, odlink::MODE_PHONE).unwrap();
            let (t, _) = odlink::noise_handshake(&mut s, true, &keys.private, None).unwrap();
            let l = Link::new(s, t).unwrap();
            assert_eq!(l.recv().unwrap().0["ok"], json!(true));
            assert!(until(2000, || d.be.phones.connected(&id) == 1));
            d.be.phones.watches()[0].set(Some(("s-1".into(), 0)));
            l
        };
        let e = json!({"t": "delta", "sid": "s-1", "delta": "x".repeat(4000)});
        let mut slowest = Duration::ZERO;
        let mut tap = || {
            let t0 = std::time::Instant::now();
            d.be.phones.tap(&e, &d.be.notices);
            slowest = slowest.max(t0.elapsed());
        };
        let l = connect();
        let mut n = 0;
        while d.be.phones.connected(&id) == 1 && n < 200_000 {
            tap();
            n += 1;
        }
        assert!(n > QUEUE && n < 200_000, "let go after {} events", n);
        // what it still reads ends: it knows it has to connect again, and can
        assert!((0..n + 10).any(|_| l.recv().is_err()));
        let s = odlink::PhoneSession::connect(&odlink::Direct { addr: d.addr.clone() }, &keys, &pin, Arc::new(|| {})).unwrap();
        assert!(s.call("ping", json!({}), 5000).is_ok());
        s.close();
        assert!(until(3000, || d.be.phones.connected(&id) == 0));
        // stuck again, and removed
        let _l = connect();
        for _ in 0..QUEUE - 24 {
            tap();
        }
        let t0 = std::time::Instant::now();
        d.be.phone_remove(&id).unwrap();
        assert!(t0.elapsed() < Duration::from_secs(2), "Remove took {:?}", t0.elapsed());
        tap();
        assert!(slowest < Duration::from_secs(1), "an event waited {:?}", slowest);
        assert_eq!(d.be.phones.connected(&id), 0);
    }

    /// the app offers what it asks `can` for only when the PC says so: a word that no PC says would be a button nobody ever sees (the
    /// Pause button of 0.2.1 was one, until this test). The app's own tests may not suppose a word either that is not said
    #[test]
    fn every_word_the_app_asks_for_is_said() {
        // (what phone_voice_can adds where the speech parts are there)
        let said = |w: &str| CAN.contains(&w) || ["hear", "live", "speak"].contains(&w);
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("android").join("src");
        let (mut asked, mut unsaid) = (0, vec![]);
        for f in std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "rs")) {
            let t = std::fs::read_to_string(&f).unwrap();
            let words = t.split("can(\"").skip(1).filter_map(|x| x.split_once("\")").map(|x| x.0));
            let list = t.split_once("let can = [").and_then(|x| x.1.split_once(']')).map_or("", |x| x.0).split(',').map(|w| w.trim().trim_matches('"')).filter(|w| !w.is_empty());
            for w in words.chain(list) {
                asked += 1;
                if !said(w) {
                    unsaid.push(format!("{}: {}", f.file_name().unwrap().to_string_lossy(), w));
                }
            }
        }
        assert!(asked > 60, "{}", asked);
        assert_eq!(unsaid, Vec::<String>::new());
    }
    /// what the team of a run that is over still asked: every answer would be refused, so it does not wait on the phone
    #[test]
    fn a_question_nobody_would_hear_does_not_wait() {
        let d = Desk::new("A");
        let folder = d.dir.join("proj").to_string_lossy().into_owned();
        let e = |id: &str, run: Value| json!({"id": id, "sid": "s-1", "kind": "other", "text": "Which colour?", "run": run, "answer": null, "at": 1});
        d.be.lock().projects.recs.insert("p-1".into(), json!({"id": "p-1", "name": "P", "folder": folder, "sessions": ["s-1"],
            "dispatches": [{"id": "run-1", "sid": "s-1", "status": "interrupted"}, {"id": "run-2", "sid": "s-1", "status": "escalated"}],
            "escalations": [e("e-1", json!("run-1")), e("e-2", json!("run-2")), e("e-3", Value::Null)]}));
        let open = || d.be.phone_open_escalations().iter().map(|e| str_of(e, "id").to_string()).collect::<Vec<_>>();
        assert_eq!(open(), ["e-2", "e-3"]);
        assert_eq!(d.be.phone_waits("p-1"), 2);
        // its chat is deleted: neither the run nor a question without one has anybody left
        d.be.asks_gone("s-1");
        assert_eq!(open(), Vec::<String>::new());
    }
    /// a message whose answer was lost is asked for with the same number: it is done once, and both hear the same. One that failed is
    /// tried again, and a number of another device is another number
    #[test]
    fn a_message_with_a_number_is_done_once() {
        let h = PhoneHub::default();
        let n = std::sync::atomic::AtomicU64::new(0);
        let go = |key: &str, no: &str| h.once(key, no, || Ok(json!({"sid": format!("s-{}", n.fetch_add(1, std::sync::atomic::Ordering::SeqCst))})));
        assert_eq!(go("p", "1").unwrap(), json!({"sid": "s-0"}));
        assert_eq!(go("p", "1").unwrap(), json!({"sid": "s-0", "again": true}));
        assert_eq!((go("q", "1").unwrap(), go("p", "2").unwrap()), (json!({"sid": "s-1"}), json!({"sid": "s-2"})));
        assert_eq!((go("p", "").unwrap(), go("p", "").unwrap()), (json!({"sid": "s-3"}), json!({"sid": "s-4"})));
        assert!(h.once("p", "3", || Err("no".into())).is_err());
        assert_eq!(go("p", "3").unwrap(), json!({"sid": "s-5"}));
        // the first is still at it when the second comes, over a new link
        std::thread::scope(|s| {
            let a = s.spawn(|| h.once("p", "4", || { std::thread::sleep(Duration::from_millis(300)); Ok(json!({"sid": "slow"})) }));
            std::thread::sleep(Duration::from_millis(100));
            assert_eq!(go("p", "4").unwrap(), json!({"sid": "slow", "again": true}));
            assert_eq!(a.join().unwrap().unwrap(), json!({"sid": "slow"}));
        });
        for i in 0..ONCE + 20 {
            let _ = go("r", &i.to_string());
        }
        assert_eq!(h.said.lock().unwrap().len(), ONCE);
    }
    /// the project is hidden while a phone follows its session
    #[test]
    fn hiding_a_project_ends_its_live_transcript() {
        let d = Desk::new("A");
        let (keys, pin) = d.phone("P", &d.code(CodeFor::Control)).unwrap();
        let folder = d.dir.join("proj").to_string_lossy().into_owned();
        d.be.lock().projects.recs.insert("p-1".into(), json!({"id": "p-1", "name": "P", "folder": folder, "sessions": ["s-1"]}));
        let s = odlink::PhoneSession::connect(&odlink::Direct { addr: d.addr.clone() }, &keys, &pin, Arc::new(|| {})).unwrap();
        assert!(until(2000, || d.be.phones.watches().len() == 1));
        let w = d.be.phones.watches()[0].clone();
        let seen = |text: &str, ms: u64| {
            d.be.emit(json!({"t": "delta", "sid": "s-1", "delta": text}));
            let end = now_ms() + ms;
            while now_ms() < end {
                if s.next_event(100).is_some_and(|v| v["e"]["delta"] == json!(text)) {
                    return true;
                }
            }
            false
        };
        // (the device is told that nothing works there any more, and why nothing more comes)
        let told = || {
            let l: Vec<Value> = std::iter::from_fn(|| s.next_event(800)).filter(|v| v["ev"] == json!("tx")).map(|v| v["e"].clone()).collect();
            l.len() == 2 && l[0]["t"] == json!("working") && l[0]["on"] == json!(false) && l[1]["t"] == json!("error") && l.iter().all(|e| e["sid"] == json!("s-1"))
        };
        w.set(Some(("s-1".into(), 0)));
        assert!(seen("one", 3000));
        d.be.project_phone_set("p-1", false).unwrap();
        assert!(w.now().is_none() && told());
        // hidden some other way (its folder became a private folder): the push looks for itself
        w.set(Some(("s-1".into(), 0)));
        d.be.emit(json!({"t": "delta", "sid": "s-1", "delta": "two"}));
        assert!(told() && w.now().is_none());
    }
}
