// Vabrik in a terminal: chat is home, and the team, the board, finished work, what waits for the owner, the times and the settings are
// one Tab away. It draws; what is true and what may be done is decided in the running Vabrik (src\ask.rs, src\phone.rs): the terminal
// asks for the same things a paired phone does, for this PC's own person.
mod chat;
mod desk;
mod edit;
mod grid;
mod look;
mod md;
mod play;
mod pop;
mod single;
pub(crate) mod sys;
#[cfg(test)]
mod tests;
mod views;

pub use play::play;
pub(crate) use single::changed;
pub use single::single;

use crate::atnames;
use crate::talk::{Item, Talk};
use desk::{Desk, Msg};
use edit::Edit;
use grid::{Grid, Line, Span, Style, cut, span, width};
#[allow(unused_imports)] // (the views take them from here)
use grid::{line_width, wrap};
use look::Look;
use pop::Pop;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};
use sys::{Event, Key, Mods};

pub(crate) fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}
pub(crate) fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}
/// one line, without what a terminal would take for a command
pub(crate) fn one(t: &str) -> String {
    t.split_whitespace().map(crate::safe).collect::<Vec<_>>().join(" ")
}
fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
/// "4 min", "2 h"
pub(crate) fn long(ms: u64) -> String {
    match ms / 1000 {
        x if x < 60 => format!("{} s", x),
        x if x < 3600 => format!("{} min", x / 60),
        x if x < 172_800 => format!("{} h", x / 3600),
        x => format!("{} days", x / 86_400),
    }
}
pub(crate) fn ago(at: u64) -> String {
    if at == 0 {
        return String::new();
    }
    match now_ms().saturating_sub(at) {
        x if x < 60_000 => "just now".into(),
        x => format!("{} ago", long(x)),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tab {
    Chat,
    Team,
    Board,
    Changes,
    You,
    Time,
    Settings,
}
const TABS: [(Tab, &str); 7] = [(Tab::Chat, "Chat"), (Tab::Team, "Team"), (Tab::Board, "Board"), (Tab::Changes, "Changes"), (Tab::You, "For you"), (Tab::Time, "Time"), (Tab::Settings, "Settings")];
/// how much a chat may do without asking, in the order Shift+Tab goes. (Auto+ wants a yes first, and Shift+Tab goes on from that question)
const MODES: [(&str, &str, &str); 4] = [
    ("manual", "Manual", "asks before each change and each command"),
    ("edits", "Edits", "changes files in its folder without asking"),
    ("auto", "Auto", "does the everyday work alone, asks before it sends, deletes or leaves its folder"),
    ("auto+", "Auto+", "never asks. It may delete, install, send and publish"),
];
/// the one mode in place of the first three while its owner does not write code
const ITSELF: (&str, &str, &str) = ("itself", "Works by itself", "works alone in its folder, asks before it goes online, sends, installs or deletes for good");
pub(crate) fn mode_name(m: &str) -> &'static str {
    MODES.iter().chain([&ITSELF]).find(|x| x.0 == m).map_or("Manual", |x| x.1)
}

/// as long as a question has to be in sight before one letter answers it, and as long as nothing was typed before that letter
const MOMENT: Duration = Duration::from_millis(700);
/// what Auto+ means, above the word that switches it on
const PLUS: &str = "Auto+ never asks. It may delete, install, send and publish anywhere on this PC. Only what would change Vabrik itself still asks.";

/// what a press on the screen does
#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    Tab(Tab),
    /// open or close what a model did
    Step(String),
    Key(char),
    Row(usize),
    Write,
    End,
}
struct Hit {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    act: Act,
}
/// where the box to write in was drawn
#[derive(Clone, Copy, Default)]
struct Place {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}
#[derive(Clone, Copy, PartialEq)]
struct Drag {
    from: (usize, usize),
    to: (usize, usize),
}

/// a chat that has not begun
#[derive(Default, Clone)]
struct Fresh {
    model: Option<Value>,
    thinking: String,
    free: String,
}

pub struct App {
    desk: Option<Desk>,
    look: Look,
    /// what a command that asked for a chat or a project began with
    begin: Begin,
    up: bool,
    why_down: String,
    tab: Tab,
    sid: Option<String>,
    talk: Option<Talk>,
    early: Vec<Value>,
    /// what tools were called with, for what they changed (the transcript's own picture keeps a few words of it)
    args: HashMap<String, Value>,
    /// the project one looks at: the chat's own, or one that was chosen
    pid: Option<String>,
    folder: Option<PathBuf>,
    fresh: Fresh,
    edit: Edit,
    /// the drafts of other chats
    drafts: HashMap<String, Edit>,
    /// lines from the end of the chat; 0: it follows what is written
    back: usize,
    tall: usize,
    open: HashSet<String>,
    all_open: bool,
    laid: HashMap<usize, (u64, Vec<Line>)>,
    needs: Value,
    rows: Vec<Value>,
    /// the list of chats has come, be it empty
    listed: bool,
    projects: Value,
    catalog: Value,
    pages: HashMap<Tab, Value>,
    failed: HashMap<Tab, String>,
    /// the settings page that is open, and those one came from: page, project
    sets: Vec<(String, String)>,
    set: Value,
    sel: HashMap<Tab, usize>,
    from: HashMap<Tab, usize>,
    /// the helper whose work is shown under the team
    peek: Option<Talk>,
    peeked: Option<Instant>,
    run: u64,
    pop: Vec<Pop>,
    /// commands for the list under "/", skills for the one under "$", and files for the one under "@"
    commands: Vec<Value>,
    skills: Vec<(String, String)>,
    files: Option<Vec<String>>,
    offer: Option<Offer>,
    toast: Option<(String, bool, Instant)>,
    answered: HashSet<String>,
    /// what is ticked on the question in front, where several may be chosen
    ticked: Vec<u64>,
    /// the card in front, and since when: a key that was on its way when it came does not answer it
    card: Option<String>,
    /// the question that one letter would answer (`question`), and since when it is in sight
    asked: Option<(String, Instant)>,
    /// when a letter was typed last, and whether this one follows it closely: then it is a piece of a word, no answer
    typed: Option<Instant>,
    quick: bool,
    /// when the line under the bar of a page went away, and another one came under it
    moved: Option<Instant>,
    /// the owner writes although a card waits
    writes: bool,
    /// the card in the chat whose beginning had no room in the last picture, and those that were read to their end
    cut: Option<String>,
    read: HashSet<String>,
    /// what was sent and has not arrived yet, by its number, with the chat it was written in: words that could not go out come back into its box
    sent: HashMap<String, (String, String)>,
    /// the chat in which Esc was pressed last: a message that had not begun yet comes back into its box
    took: Option<String>,
    /// the first message of a new chat is on its way, under this number, and what was sent after it goes into the same chat
    begun: Option<String>,
    later: HashMap<String, Vec<String>>,
    /// the open chat could not be read: when that was
    reread: Option<Instant>,
    nth: u64,
    usage: Vec<(String, u64)>,
    began: Instant,
    working_since: Option<Instant>,
    leaving: Option<Instant>,
    /// when it was told to end
    ends: Option<Instant>,
    done: bool,
    hits: Vec<Hit>,
    boxed: Place,
    drag: Option<Drag>,
    copy: Option<String>,
    size: (usize, usize),
    last: Option<Grid>,
}
/// the list under the box: commands or files
struct Offer {
    sign: char,
    at: usize,
    rows: Vec<(String, String)>,
    sel: usize,
}
#[derive(Default, Clone)]
pub struct Begin {
    pub chat: Option<String>,
    /// the last chat of this folder
    pub more: bool,
    pub project: Option<String>,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub effort: Option<String>,
    pub text: Option<String>,
    pub folder: Option<PathBuf>,
    pub tab: Option<Tab>,
}

/// runs until the owner leaves. Gives what is printed after it
pub fn run(p: crate::Place, begin: Begin) -> Result<String, String> {
    let hook = std::panic::take_hook();
    let raw = sys::Raw::on().ok_or("This terminal cannot show Vabrik. \"vabrik open\" opens the window, \"vabrik ask\" asks a question.")?;
    // (whatever happens, the terminal is given back before anything is said)
    std::panic::set_hook(Box::new(move |i| {
        sys::write("\x1b[?1049l\x1b[?25h\x1b[?1002l\x1b[?1006l\x1b[?2004l");
        sys::give_back();
        hook(i)
    }));
    let (tx, rx) = channel();
    let keys = tx.clone();
    sys::listen(move |e| keys.send(Msg::In(e)).is_ok());
    let mut a = App::new(begin);
    a.desk = Some(Desk::start(p, tx));
    let mut due = Instant::now();
    loop {
        // everything that came since the last picture goes into the next one
        let wait = due.saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait) {
            Ok(m) => {
                a.hear(m);
                while let Ok(m) = rx.try_recv() {
                    a.hear(m);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if a.over() {
            break;
        }
        if let Some(t) = a.copy.take() {
            let ok = sys::copy(&t);
            a.say(ok.unwrap_or("The clipboard did not take it"), ok.is_none());
        }
        a.tick();
        let size = sys::size();
        let g = a.draw(size);
        let d = g.diff(a.last.as_ref());
        sys::write(&d);
        a.last = Some(g);
        due = Instant::now() + a.pace();
        // (at most sixty pictures a second, however quick a model writes)
        std::thread::sleep(Duration::from_millis(14));
    }
    drop(raw);
    Ok(a.farewell())
}

impl App {
    pub fn new(begin: Begin) -> App {
        App {
            desk: None,
            look: Look::default(),
            up: false,
            why_down: String::new(),
            tab: begin.tab.unwrap_or(Tab::Chat),
            sid: None,
            talk: None,
            early: vec![],
            args: HashMap::new(),
            pid: None,
            folder: begin.folder.clone(),
            fresh: Fresh { free: begin.mode.clone().unwrap_or_default(), thinking: begin.effort.clone().unwrap_or_default(), ..Default::default() },
            edit: Edit::default(),
            drafts: HashMap::new(),
            back: 0,
            tall: 0,
            open: HashSet::new(),
            all_open: false,
            laid: HashMap::new(),
            needs: Value::Null,
            rows: vec![],
            listed: false,
            projects: Value::Null,
            catalog: Value::Null,
            pages: HashMap::new(),
            failed: HashMap::new(),
            sets: vec![(String::new(), String::new())],
            set: Value::Null,
            sel: HashMap::new(),
            from: HashMap::new(),
            peek: None,
            peeked: None,
            run: 0,
            pop: vec![],
            commands: vec![],
            files: None,
            skills: vec![],
            offer: None,
            toast: None,
            answered: HashSet::new(),
            card: None,
            ticked: vec![],
            asked: None,
            typed: None,
            quick: false,
            moved: None,
            writes: false,
            cut: None,
            read: HashSet::new(),
            sent: HashMap::new(),
            took: None,
            begun: None,
            later: HashMap::new(),
            reread: None,
            nth: 0,
            usage: vec![],
            began: Instant::now(),
            working_since: None,
            leaving: None,
            ends: None,
            done: false,
            hits: vec![],
            boxed: Place::default(),
            drag: None,
            copy: None,
            size: (80, 24),
            last: None,
            begin,
        }
    }
    /// how long the next picture may wait when nothing happens
    fn pace(&self) -> Duration {
        let flows = self.talk.as_ref().is_some_and(|t| t.items.iter().rev().take(3).any(|i| matches!(i, Item::Text { flow, done, .. } if flow.going() || !done)));
        Duration::from_millis(match () {
            _ if flows || self.greets() => 16,
            _ if self.busy() || self.rows.iter().any(|r| at_work(r)) => 100,
            _ if self.toast.is_some() || self.leaving.is_some() || self.tab == Tab::Team => 250,
            _ => 1000,
        })
    }
    fn busy(&self) -> bool {
        self.talk.as_ref().is_some_and(|t| t.working)
    }
    /// the threads of the mark come down when it starts
    fn greets(&self) -> bool {
        self.sid.is_none() && self.tab == Tab::Chat && self.began.elapsed() < Duration::from_millis(1600)
    }
    /// it ends now. (What was sent a moment before arrives first: without it there is no chat yet to come back to)
    fn over(&mut self) -> bool {
        self.done && (self.sent.is_empty() || self.ends.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(3))
    }
    fn farewell(&self) -> String {
        match &self.sid {
            Some(id) if self.talk.as_ref().is_none_or(|t| !t.items.is_empty()) => {
                let on = if self.busy() { "It goes on working in Vabrik.\n" } else { "" };
                format!("{}To come back to this chat:  vabrik --chat {}", on, id)
            }
            _ => String::new(),
        }
    }
    fn say(&mut self, t: &str, bad: bool) {
        self.toast = Some((one(t), bad, Instant::now()));
    }
    fn ask(&self, tag: &str, op: &str, req: Value) {
        if let Some(d) = &self.desk {
            d.ask(tag, op, req);
        }
    }

    // ---------------------------------------------------------------- what comes in
    fn hear(&mut self, m: Msg) {
        match m {
            Msg::In(e) => self.input(e),
            Msg::Up(v) => {
                self.up = true;
                self.wear(&v["look"]);
                self.lists();
                self.ask("catalog", "catalog", json!({"all": true, "choose": true}));
                self.ask("usage", "usage", json!({}));
                match self.sid.clone() {
                    Some(id) => self.load_chat(&id),
                    None => self.commands_for(),
                }
                self.load_tab();
            }
            Msg::Down(why) => {
                self.up = false;
                self.why_down = why;
            }
            Msg::Ev(e) => self.event(&e),
            Msg::Ans(tag, r) => self.answer(&tag, r),
        }
    }
    fn wear(&mut self, v: &Value) {
        if v["colours"].is_object() {
            let l = Look::of(&v["colours"]);
            if l != self.look {
                self.look = l;
                self.laid.clear();
                self.last = None;
            }
        }
    }
    fn lists(&self) {
        self.ask("sessions", "sessions", json!({}));
        self.ask("needs", "needs", json!({}));
        self.ask("projects", "projects", json!({}));
    }
    fn commands_for(&self) {
        self.ask("commands", "commands", self.place());
        let mut q = self.place();
        (q["sign"], q["q"]) = (json!("$"), json!(""));
        self.ask("skills", "names", q);
    }
    /// this chat or this project, as a request names it
    fn place(&self) -> Value {
        json!({"sid": self.sid.clone().unwrap_or_default(), "pid": if self.sid.is_some() { String::new() } else { self.pid.clone().unwrap_or_default() }})
    }
    fn load_chat(&mut self, sid: &str) {
        self.early.clear();
        self.ask(&format!("transcript:{}", sid), "transcript", json!({"sid": sid}));
        self.commands_for();
    }
    /// open a chat; what was being written stays with the one that was open
    fn open_chat(&mut self, sid: &str) {
        if self.sid.as_deref() != Some(sid) {
            let was = std::mem::take(&mut self.edit);
            self.drafts.insert(self.sid.clone().unwrap_or_default(), was);
            self.edit = self.drafts.remove(sid).unwrap_or_default();
            (self.talk, self.begun) = (None, None);
            self.sid = Some(sid.into());
            // (one that the list does not know yet was made just now, in the project that is open)
            if let Some(r) = self.row(sid) {
                self.pid = r["project"].as_str().map(String::from);
            }
            (self.back, self.all_open, self.writes, self.files) = (0, false, false, None);
            self.laid.clear();
            self.open.clear();
        }
        self.tab = Tab::Chat;
        self.pop.clear();
        self.load_chat(sid);
    }
    fn new_chat(&mut self) {
        // (what is written in a chat stays with it, and what was begun here before is still here)
        if let Some(sid) = self.sid.take() {
            let was = std::mem::replace(&mut self.edit, self.drafts.remove("").unwrap_or_default());
            self.drafts.insert(sid, was);
        }
        (self.talk, self.back, self.writes, self.files) = (None, 0, false, None);
        // (one that is still on its way becomes a chat of its own)
        self.begun = None;
        self.laid.clear();
        self.tab = Tab::Chat;
        self.pop.clear();
        self.ask("", "unwatch", json!({}));
        self.commands_for();
    }
    /// the open chat is gone: what was being written in it is not
    fn chat_gone(&mut self) {
        let was = self.sid.clone();
        self.new_chat();
        if let Some(d) = was.and_then(|w| self.drafts.remove(&w)).filter(|d| !d.is_empty()) {
            self.words_home("", &d.text);
        }
    }
    /// words that did not go out, in the box of the chat they were written in ("" is the new one), above what stands there by now
    fn words_home(&mut self, chat: &str, t: &str) {
        let here = self.sid.as_deref().unwrap_or("") == chat;
        let e = if here { &mut self.edit } else { self.drafts.entry(chat.to_string()).or_default() };
        let now = e.take();
        e.set(&if now.trim().is_empty() { t.to_string() } else { format!("{}\n{}", t.trim_end(), now) });
    }
    /// the folder of the open chat, or the one a new chat begins in
    fn base(&self) -> Option<PathBuf> {
        self.sid.as_ref().and_then(|id| self.row(id)).map(|r| s(r, "cwd")).filter(|d| !d.is_empty()).map(PathBuf::from).or_else(|| self.folder.clone())
    }
    fn row(&self, sid: &str) -> Option<&Value> {
        self.rows.iter().find(|r| s(r, "id") == sid)
    }

    fn event(&mut self, e: &Value) {
        match s(e, "ev") {
            "look" => self.wear(&e["look"]),
            "card" | "hidden_card" | "card_done" | "escalation" => self.ask("needs", "needs", json!({})),
            "sessions" => {
                self.lists();
                self.load_tab();
            }
            "tx" => {
                let x = &e["e"];
                self.note_args(x);
                if let Some(t) = self.talk.as_mut() {
                    t.on(x);
                }
                // (Esc before the model began: the message is no longer on its way)
                if self.took.as_deref() == Some(s(x, "sid")) && (x["back"].is_object() || s(x, "t") == "working" && x["on"] != json!(true)) {
                    self.took = None;
                    if s(x, "t") == "waiting" {
                        self.words_home(s(x, "sid"), s(&x["back"], "text"));
                    }
                }
                // the chat went back (here, in the window or on another device): it is read anew
                if s(x, "t") == "rewound" && self.sid.as_deref() == Some(s(x, "sid")) {
                    self.load_chat(s(x, "sid"));
                }
                if x["seq"].is_u64() && self.early.len() < 4000 {
                    self.early.push(x.clone());
                }
            }
            _ => {}
        }
    }
    fn note_args(&mut self, x: &Value) {
        if s(x, "t") == "toolcall" && !s(x, "id").is_empty() {
            self.args.insert(s(x, "id").into(), x["args"].clone());
        }
        for b in list(x, "history").iter().flat_map(|h| list(h, "blocks")) {
            if s(b, "type") == "toolCall" && !s(b, "id").is_empty() {
                self.args.insert(s(b, "id").into(), b["args"].clone());
            }
        }
    }

    fn answer(&mut self, tag: &str, r: Result<Value, String>) {
        let (what, of) = tag.split_once(':').unwrap_or((tag, ""));
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                match what {
                    "tab" => {
                        if let Some((t, _)) = TABS.iter().find(|t| t.1 == of) {
                            self.failed.insert(*t, e);
                        }
                    }
                    // (the words come back into the box)
                    "new" | "send" | "command" | "run" => {
                        if let Some((chat, t)) = self.sent.remove(of) {
                            // (what was sent after it had no chat to go to either)
                            let mut t = t;
                            if self.begun.as_deref() == Some(of) {
                                self.begun = None;
                            }
                            for x in self.later.remove(of).unwrap_or_default() {
                                t = format!("{}\n{}", t.trim_end(), x);
                            }
                            self.words_home(&chat, &t);
                            if let Some(t) = self.talk.as_mut().filter(|t| t.sid == chat) {
                                t.sent = None;
                            }
                        }
                        self.say(&e, true);
                    }
                    // (of a chat that was left meanwhile: nothing to do here)
                    "transcript" if self.sid.as_deref() != Some(of) => {}
                    "transcript" => {
                        self.say(&e, true);
                        // (deleted, or only not to be read for a moment? A message must not go to a new chat because of that)
                        if self.listed && self.row(of).is_none() && self.talk.is_none() {
                            self.chat_gone();
                        } else {
                            self.reread = Some(Instant::now());
                        }
                    }
                    // (a card whose answer did not get there waits again)
                    "do" => {
                        self.answered.clear();
                        self.say(&e, true);
                    }
                    "" | "needs" | "sessions" | "projects" | "usage" | "commands" | "skills" | "peek" | "catalog" => {}
                    _ => self.say(&e, true),
                }
                return;
            }
        };
        match what {
            "sessions" => {
                self.keep_bar(Tab::You, |a| a.rows = list(&v, "list").to_vec());
                self.listed = true;
                if let Some(r) = self.sid.as_ref().and_then(|id| self.row(id)) {
                    self.pid = r["project"].as_str().map(String::from);
                }
                self.start();
            }
            "needs" => {
                self.keep_bar(Tab::You, |a| a.needs = v);
                self.look_at_card();
            }
            "projects" => {
                self.projects = v;
                self.start();
            }
            "catalog" => {
                self.catalog = v;
                self.start();
            }
            "usage" => self.usage = list(&v, "list").iter().map(|x| (s(x, "t").to_string(), x["used"].as_u64().unwrap_or(0))).collect(),
            "commands" => self.commands = list(&v, "list").to_vec(),
            "skills" => self.skills = list(&v, "list").iter().map(|x| (s(x, "t").to_string(), s(x, "say").to_string())).collect(),
            "suggest" => {
                if let Some(t) = self.talk.as_mut().filter(|t| t.sid == of) {
                    t.suggested(&v);
                }
            }
            "transcript" => {
                if self.sid.as_deref() != Some(of) {
                    return;
                }
                self.note_args(&v);
                let was = self.talk.take();
                let first = was.is_none();
                let mut t = Talk::of(&v).after(was);
                for e in std::mem::take(&mut self.early) {
                    t.on(&e);
                }
                if first {
                    let said: Vec<String> = t.items.iter().filter_map(|i| if let Item::User { text, .. } = i { Some(text.clone()) } else { None }).collect();
                    self.edit.remember(said);
                }
                if t.project.is_some() {
                    self.pid = t.project.clone();
                }
                self.laid.clear();
                self.talk = Some(t);
            }
            "peek" => {
                if self.tab == Tab::Team {
                    self.peek = Some(Talk::of(&v));
                }
            }
            "new" => {
                self.sent.remove(of);
                let rest = self.later.remove(of).unwrap_or_default();
                match v["sid"].as_str() {
                    // (what was written meanwhile is meant for this chat)
                    Some(id) if self.sid.is_none() && self.begun.as_deref() == Some(of) => {
                        self.begun = None;
                        let more = std::mem::take(&mut self.edit);
                        self.open_chat(id);
                        self.edit = more;
                        for t in rest {
                            self.send_words(&t);
                        }
                    }
                    // (another chat was opened meanwhile: that one stays)
                    x => {
                        for t in rest {
                            let (words, files) = self.with_files(&t);
                            let tag = self.sending("send", t);
                            if let (Some(id), Some(s)) = (x, self.sent.get_mut(&self.nth.to_string())) {
                                s.0 = id.into();
                            }
                            self.ask(&tag, "send", json!({"sid": x, "text": words, "paths": files}));
                        }
                        self.lists()
                    }
                }
            }
            "send" | "run" => {
                self.sent.remove(of);
                self.back = 0;
            }
            "command" => {
                let was = self.sent.remove(of).unwrap_or_default().1;
                self.commanded(&v, was);
            }
            "set" => self.keep_bar(Tab::Settings, |a| a.set = v),
            "model" => {
                if let Some(t) = self.talk.as_mut() {
                    t.set(&v);
                }
            }
            // (what the chat was started with holds now: its first words go out)
            "begin" => {
                if let Some(t) = self.talk.as_mut() {
                    t.set(&v);
                }
                if of == "send" && !self.edit.is_empty() {
                    self.send();
                }
            }
            // (a model of a maker that is not in the project yet: the question, over the page as it was)
            "tab" if v["ask"].is_string() => {
                let mut again = v["again"].clone();
                if again.is_object() {
                    again["yes"] = json!(true);
                    self.pop.push(Pop::ask(s(&v, "ask"), if s(&v, "button").is_empty() { "Yes" } else { s(&v, "button") }, tag, s(&v, "op"), again));
                }
            }
            "tab" => {
                if let Some((t, _)) = TABS.iter().find(|t| t.1 == of) {
                    self.failed.remove(t);
                    self.keep_bar(*t, |a| drop(a.pages.insert(*t, v)));
                }
            }
            "do" | "setdo" => {
                if v["page"].is_object() {
                    self.keep_bar(Tab::Settings, |a| a.set = v["page"].clone());
                }
                if let Some(q) = v["ask"].as_str() {
                    let mut again = v["again"].clone();
                    if again.is_object() {
                        again["yes"] = json!(true);
                        let op = if s(&v, "op").is_empty() { "work_do" } else { s(&v, "op") };
                        self.pop.push(Pop::ask(q, if s(&v, "button").is_empty() { "Yes" } else { s(&v, "button") }, tag, op, again));
                    }
                    return;
                }
                for k in ["toast", "say"] {
                    if !s(&v, k).is_empty() {
                        self.say(s(&v, k), false);
                    }
                }
                // back to a chat, with words in its box
                if let (true, Some(sid)) = (what == "setdo", v["sid"].as_str()) {
                    self.open_chat(&sid.to_string());
                    if !s(&v, "draft").trim().is_empty() {
                        self.edit.set(s(&v, "draft"));
                    }
                }
                self.lists();
                self.load_tab();
            }
            "deleted" => {
                self.say("Deleted", false);
                if self.sid.as_deref() == Some(of) {
                    self.chat_gone();
                }
                self.lists();
            }
            "diff" => {
                let l = views::diff(&v, &self.look);
                self.pop.push(Pop::text(of, l));
            }
            "page" => {
                let t = if s(&v, "kind") == "html" { "This weave is one for a browser. Open Vabrik's window to see it.".to_string() } else { s(&v, "text").to_string() };
                self.pop.push(Pop::written(s(&v, "title"), &t));
            }
            "search" => {
                let rows: Vec<pop::Row> = list(&v, "list").iter().map(|x| pop::Row::new(s(x, "title"), ago(x["updated"].as_u64().unwrap_or(0)), one(s(x, "snippet")), json!(s(x, "sid")))).collect();
                if rows.is_empty() {
                    self.say("Nothing was found", false);
                } else {
                    self.pop.push(Pop::list(&format!("Found: {}", of), pop::Kind::Chat, rows));
                }
            }
            "project" => {
                if let Some(p) = v["pid"].as_str() {
                    self.new_chat();
                    self.pid = Some(p.into());
                    self.say("The project is there. Write its first message.", false);
                }
                self.lists();
            }
            _ => {}
        }
    }
    /// what the terminal was started for, as soon as what it needs is known
    fn start(&mut self) {
        if !self.listed || self.catalog.is_null() || self.projects.is_null() {
            return;
        }
        let b = std::mem::take(&mut self.begin);
        // (a slip in what it was started with: the words stay in the box, or they would go to another model, or outside the project)
        let mut wrong = false;
        if let Some(w) = &b.model {
            match self.model_named(w) {
                Ok(m) => self.fresh.model = Some(m),
                Err(e) => {
                    wrong = true;
                    self.say(&e, true)
                }
            }
        }
        if let Some(w) = &b.project {
            let l = list(&self.projects, "list");
            let low = w.to_lowercase();
            let hit = l.iter().find(|p| s(p, "name").to_lowercase() == low || s(p, "id") == w).or_else(|| l.iter().find(|p| s(p, "name").to_lowercase().contains(&low)));
            match hit.map(|p| s(p, "id").to_string()) {
                Some(p) => self.pid = Some(p),
                None => {
                    wrong = true;
                    self.say(&format!("There is no project called \"{}\"", w), true)
                }
            }
        }
        let same = |r: &&Value| b.folder.as_ref().is_some_and(|f| s(r, "cwd").trim_end_matches(['\\', '/']).eq_ignore_ascii_case(f.to_string_lossy().trim_end_matches(['\\', '/'])));
        let id = b.chat.clone().or_else(|| if b.more { self.rows.iter().filter(same).max_by_key(|r| r["updated"].as_u64()).map(|r| s(r, "id").to_string()) } else { None });
        if b.more && id.is_none() {
            self.say("There is no chat in this folder yet", false);
        }
        if let Some(id) = id {
            let tab = self.tab;
            self.open_chat(&id);
            self.tab = tab;
        }
        let says = b.text.as_ref().is_some_and(|t| !t.trim().is_empty());
        if let Some(t) = b.text.as_ref().filter(|_| says) {
            self.edit.set(t);
        }
        // a chat that is there already takes over what was asked for before anything goes to it
        let mut set = json!({"sid": self.sid});
        if let Some(m) = self.fresh.model.as_ref().filter(|_| b.model.is_some()) {
            set["model"] = json!({"provider": m["provider"], "id": m["id"]});
        }
        if let Some(t) = &b.effort {
            set["thinking"] = json!(t);
        }
        if let Some(m) = &b.mode {
            set = free_of(set, m);
        }
        if wrong {
        } else if self.sid.is_some() && set.as_object().is_some_and(|o| o.len() > 1) {
            self.ask(if says { "begin:send" } else { "begin" }, "chat_set", set);
        } else if says {
            self.send();
        }
        self.load_tab();
    }
    fn model_named(&self, w: &str) -> Result<Value, String> {
        let l = list(&self.catalog, "list");
        let low = w.trim().to_lowercase();
        if self.catalog["choose"].is_object() && ["choose", "vabrik", "vabrik chooses"].contains(&low.as_str()) {
            return Ok(self.catalog["choose"].clone());
        }
        let hit = l.iter().find(|m| s(m, "id").to_lowercase() == low || s(m, "label").to_lowercase() == low).or_else(|| l.iter().filter(|m| m["ready"] != json!(false)).chain(l).find(|m| s(m, "label").to_lowercase().contains(&low) || s(m, "id").to_lowercase().contains(&low)));
        hit.cloned().ok_or_else(|| format!("There is no model called \"{}\"", w))
    }
    /// the model the next message goes to
    fn model(&self) -> Value {
        if let Some(m) = self.talk.as_ref().and_then(|t| t.model.as_ref()) {
            return json!({"provider": m.provider, "id": m.id, "label": m.label});
        }
        if let Some(m) = &self.fresh.model {
            return m.clone();
        }
        // (a project's chats are answered by its architect, any other by the model used last)
        if let Some(p) = self.pid.as_ref().and_then(|p| list(&self.projects, "list").iter().find(|x| s(x, "id") == p)) {
            return json!({"label": p["architect"]});
        }
        let last = &self.catalog["last"];
        if self.catalog["choose"].is_object() && s(last, "provider") == s(&self.catalog["choose"], "provider") {
            return self.catalog["choose"].clone();
        }
        list(&self.catalog, "list").iter().find(|m| m["provider"] == last["provider"] && m["id"] == last["id"]).cloned().unwrap_or_else(|| last.clone())
    }
    fn effort(&self) -> String {
        match &self.talk {
            Some(t) => t.thinking.clone(),
            None if !self.fresh.thinking.is_empty() => self.fresh.thinking.clone(),
            None if self.fresh.model.is_none() => s(&self.catalog["last"], "thinking").into(),
            None => self.fresh.model.as_ref().map(|m| s(m, "def").to_string()).unwrap_or_default(),
        }
    }
    fn levels(&self) -> Vec<String> {
        match &self.talk {
            Some(t) => t.levels.clone(),
            None => list(&self.model(), "levels").iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        }
    }
    /// does the owner of this chat not write code? Then there is one mode, and Auto+
    fn nocode(&self) -> bool {
        self.talk.as_ref().map_or(self.catalog["nocode"] == json!(true), |t| t.nocode)
    }
    fn free(&self) -> String {
        let f = self.talk.as_ref().map_or(&self.fresh.free, |t| &t.free);
        // (a new chat of a project begins with what its owner chose for that project)
        if f.is_empty() && self.talk.is_none() {
            let w = self.pid.as_ref().and_then(|p| list(&self.projects, "list").iter().find(|x| s(x, "id") == p)).map_or("", |p| s(p, "begins"));
            if w == "auto+" || !w.is_empty() && !self.nocode() {
                return w.into();
            }
        }
        if f.is_empty() { crate::talk::free_word(if self.catalog["free"].is_string() { &self.catalog } else { &self.catalog["last"] }) } else { f.clone() }
    }

    /// what the open page shows is asked for anew
    fn load_tab(&mut self) {
        if !self.up {
            return;
        }
        let tag = format!("tab:{}", TABS.iter().find(|t| t.0 == self.tab).unwrap().1);
        let pid = self.pid.clone().unwrap_or_default();
        match self.tab {
            Tab::Chat | Tab::You => {}
            Tab::Settings => {
                let (page, pid) = self.sets.last().cloned().unwrap_or_default();
                self.ask("set", "set_page", json!({"page": page, "pid": pid}));
            }
            _ if pid.is_empty() => {}
            Tab::Team => self.ask(&tag, "team", json!({"pid": pid})),
            Tab::Board => self.ask(&tag, "board", json!({"pid": pid})),
            Tab::Changes => self.ask(&tag, "work", json!({"pid": pid})),
            Tab::Time => self.ask(&tag, "timeline", json!({"pid": pid, "nth": self.run})),
        }
    }
    fn go(&mut self, t: Tab) {
        if self.tab != t {
            self.tab = t;
            self.peek = None;
        }
        self.pop.clear();
        self.load_tab();
    }

    // ---------------------------------------------------------------- cards
    /// the cards that wait: those of this chat first
    fn cards(&self) -> Vec<&Value> {
        let mut l: Vec<&Value> = list(&self.needs, "cards").iter().filter(|c| !self.answered.contains(s(c, "reqId"))).collect();
        l.sort_by_key(|c| self.sid.as_deref() != Some(s(c, "sid")));
        l
    }
    fn waits(&self) -> usize {
        self.cards().len() + list(&self.needs, "escalations").iter().filter(|e| s(e, "kind") != "checkin").count()
    }
    /// the card that belongs into this chat: its own, or one of its team
    fn card_here(&self) -> Option<Value> {
        let sid = self.sid.as_deref()?;
        let subs: Vec<&str> = self.row(sid).map(|r| list(r, "subs").iter().map(|x| s(x, "sid")).collect()).unwrap_or_default();
        self.cards().into_iter().find(|c| s(c, "sid") == sid || subs.contains(&s(c, "sid"))).cloned()
    }
    /// a list came anew: the bar stays on what it was on. Where that is gone, a key that was meant for it does nothing to another one
    fn keep_bar(&mut self, tab: Tab, f: impl FnOnce(&mut Self)) {
        let i = self.sel.get(&tab).copied().unwrap_or(0);
        let was = self.names(tab).get(i).cloned();
        f(self);
        if let Some(was) = was {
            match self.names(tab).iter().position(|x| *x == was) {
                Some(n) => drop(self.sel.insert(tab, n)),
                None => self.moved = Some(Instant::now()),
            }
        }
    }
    /// what one letter would answer now, as it stands on the screen: a question, or a card
    fn question(&self) -> Option<String> {
        if let Some(p) = self.pop.last() {
            return p.asks().map(String::from);
        }
        match self.tab {
            Tab::Chat if !self.writes => self.card_here(),
            Tab::You => self.yours().into_iter().nth(self.sel.get(&Tab::You).copied().unwrap_or(0)).filter(|x| x.0 == 'c').map(|x| x.1),
            _ => None,
        }
        .map(|c| s(&c, "reqId").to_string())
    }
    /// is this letter an answer to it? It has been in sight for a moment, and the letter does not come out of the middle of a word
    fn meant(&self) -> bool {
        !self.quick && self.asked.as_ref().is_some_and(|a| a.1.elapsed() > MOMENT && self.question().as_ref() == Some(&a.0))
    }
    fn look_at_card(&mut self) {
        let q = self.question();
        if q != self.asked.as_ref().map(|a| a.0.clone()) {
            self.asked = q.map(|q| (q, Instant::now()));
        }
        let id = self.card_here().map(|c| s(&c, "reqId").to_string());
        if id != self.card {
            // (somebody who is writing goes on writing)
            self.writes = !self.edit.is_empty();
            self.card = id;
            self.ticked.clear();
            self.asked = self.question().map(|q| (q, Instant::now()));
        }
    }
    /// nobody answers what does not stand on the screen: such a card is shown in full first, and answered once its end was there. True: it is shown now
    fn read_first(&mut self, c: &Value) -> bool {
        let id = s(c, "reqId");
        let short = match self.tab {
            // (in the list a card has one line, and two of its warnings)
            Tab::You => {
                let w = (self.size.0.saturating_sub(4)).min(120);
                let (what, warn) = (one(s(c, "what")), list(c, "warn"));
                s(c, "tool") != "ask_owner" && (width(&what) > w.saturating_sub(5) || warn.len() > 2 || warn.iter().filter_map(Value::as_str).any(|x| width(&one(x)) > w.saturating_sub(20)))
            }
            _ => self.cut.as_deref() == Some(id),
        };
        if !short || self.read.contains(id) {
            return false;
        }
        self.card_open(c);
        self.say("There is more to it than fits. Read it to its end, then answer", false);
        true
    }
    /// all of a card, over the page
    fn card_open(&mut self, c: &Value) {
        let l = chat::card_whole(c, &self.look, self.size.0.min(100).saturating_sub(6));
        let mut p = Pop::text("What it wants to do", l);
        p.card = s(c, "reqId").into();
        self.pop.push(p);
    }
    /// a number, d, or Enter (\n) on a question. False: that is no answer
    fn question_key(&mut self, c: &Value, k: char) -> bool {
        let n = list(&c["input"], "choices").len() as u64;
        let several = c["input"]["several"] == json!(true);
        let pick = k.to_digit(10).map(u64::from).filter(|x| (1..=n).contains(x)).map(|x| x - 1);
        if (k == '\n' && !self.ticked.is_empty() || pick.is_some()) && self.read_first(c) {
            return true;
        }
        let picks = match (k, pick) {
            ('d', _) => vec![],
            ('\n', _) if several && !self.ticked.is_empty() => std::mem::take(&mut self.ticked),
            (_, Some(p)) if several => {
                match self.ticked.iter().position(|x| *x == p) {
                    Some(i) => drop(self.ticked.remove(i)),
                    None => self.ticked.push(p),
                }
                return true;
            }
            (_, Some(p)) => vec![p],
            _ => return false,
        };
        let id = s(c, "reqId").to_string();
        self.answered.insert(id.clone());
        self.ask("do", "answer", json!({"sid": s(c, "sid"), "reqId": id, "choice": "said", "a": {"picks": picks, "words": ""}}));
        self.look_at_card();
        true
    }
    /// y, n, a or e on a card. False: that is no answer
    fn card_key(&mut self, c: &Value, k: char) -> bool {
        if s(c, "tool") == "ask_owner" {
            return self.question_key(c, k);
        }
        let never = s(c, "never");
        let secret = c["secrets"] == json!(true);
        if matches!(k, 'y' | 'a') && self.read_first(c) {
            return true;
        }
        let choice = match k {
            'y' => "once",
            'n' => "deny",
            'a' if never.is_empty() && !secret && !c["own"].is_object() => "always",
            'a' => {
                self.say(if never.is_empty() { "This can only be allowed each time" } else { never }, false);
                return true;
            }
            'e' => {
                self.card_open(c);
                return true;
            }
            _ => return false,
        };
        let id = s(c, "reqId").to_string();
        // (it would change Vabrik itself: a whole word for that, under what it means)
        if choice == "once" && c["own"].is_object() {
            let mut p = Pop::ask(&format!("{} {}", one(s(&c["own"], "title")), one(s(&c["own"], "text"))), "Allow this change", "own", "answer", json!({"sid": s(c, "sid"), "reqId": id, "choice": choice}));
            p.careful();
            self.pop.push(p);
            return true;
        }
        // (a rule for later is told in full first)
        if choice == "always" {
            let rule = c["always"]["label"].as_str().or(c["always"].as_str()).unwrap_or("what is on this card");
            let ask = Pop::ask(&format!("From now on without a question: {}", rule), "Always allow it", "do", "answer", json!({"sid": s(c, "sid"), "reqId": id, "choice": choice}));
            self.pop.push(ask);
            return true;
        }
        self.answered.insert(id.clone());
        self.ask("do", "answer", json!({"sid": s(c, "sid"), "reqId": id, "choice": choice}));
        self.look_at_card();
        true
    }

    // ---------------------------------------------------------------- sending
    fn send(&mut self) {
        if self.edit.is_empty() {
            return;
        }
        if !self.up {
            return self.say("Vabrik is not there at the moment. Your text stays here.", true);
        }
        let text = self.edit.take();
        (self.back, self.offer) = (0, None);
        if let Some(cmd) = text.trim_end().strip_prefix('/').filter(|c| !c.contains('\n') || self.commands.iter().any(|x| c.split_whitespace().next() == Some(s(x, "name")))) {
            let (name, rest) = cmd.trim_start().split_once(char::is_whitespace).unwrap_or((cmd.trim(), ""));
            if self.own_command(&name.to_lowercase(), rest.trim()) {
                return;
            }
            let mut a = self.place();
            a["text"] = json!(text.trim());
            let tag = self.sending("command", text);
            return self.ask(&tag, "command", a);
        }
        // "# ...": something to remember, and no message
        if atnames::to_keep(&text).is_some() {
            let mut a = self.place();
            a["text"] = json!(text.trim());
            let tag = self.sending("command", text);
            return self.ask(&tag, "command", a);
        }
        self.send_words(&text);
    }
    /// keeps the words until they have arrived; gives the tag under which the answer comes
    fn sending(&mut self, what: &str, text: String) -> String {
        self.nth += 1;
        self.sent.insert(self.nth.to_string(), (self.sid.clone().unwrap_or_default(), text));
        format!("{}:{}", what, self.nth)
    }
    fn send_words(&mut self, text: &str) {
        // the owner's own command, in the chat's folder
        if let Some(cmd) = text.trim().strip_prefix('!').filter(|c| !c.trim().is_empty() && !c.starts_with(['!', '?'])) {
            let Some(sid) = self.sid.clone() else {
                self.edit.set(text);
                return self.say("Send a first message in this chat, then run a command in it", true);
            };
            let tag = self.sending("run", text.to_string());
            return self.ask(&tag, "run", json!({"sid": sid, "cmd": cmd.trim()}));
        }
        let (words, files) = self.with_files(text);
        match self.sid.clone() {
            Some(sid) => {
                if let Some(t) = self.talk.as_mut() {
                    t.say(text, vec![]);
                }
                let tag = self.sending("send", text.to_string());
                self.ask(&tag, "send", json!({"sid": sid, "text": words, "paths": files}));
            }
            None if self.begun.is_some() => {
                self.later.entry(self.begun.clone().unwrap_or_default()).or_default().push(text.to_string());
                self.say("The chat is being started. This goes into it as soon as it is there", false);
            }
            None => {
                let mut r = json!({"text": words, "paths": files, "thinking": self.fresh.thinking, "free": self.fresh.free});
                if let Some(m) = &self.fresh.model {
                    r["model"] = json!({"provider": m["provider"], "id": m["id"]});
                }
                match &self.pid {
                    Some(p) => r["pid"] = json!(p),
                    None => r["folder"] = json!(self.folder.as_ref().map(|f| f.to_string_lossy().into_owned())),
                }
                let tag = self.sending("new", text.to_string());
                self.begun = Some(self.nth.to_string());
                self.ask(&tag, "chat_new", r);
            }
        }
    }
    /// pictures and documents named with @ go along as files; other files stay a name the model can read
    fn with_files(&self, text: &str) -> (String, Vec<String>) {
        let base = self.base().unwrap_or_default();
        let is = |w: &str| {
            let p = base.join(w.trim_matches('"'));
            let e = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            (matches!(e.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "pdf" | "docx" | "xlsx" | "pptx" | "mp4" | "mov" | "mkv" | "webm" | "mp3" | "wav" | "m4a" | "flac" | "ogg") && p.is_file()).then(|| p.to_string_lossy().into_owned())
        };
        let files = atnames::names(text, '@').into_iter().filter_map(|w| is(&w)).collect();
        (text.to_string(), files)
    }
    /// what this terminal does itself. False: Vabrik knows it
    fn own_command(&mut self, name: &str, rest: &str) -> bool {
        match name {
            "exit" | "quit" => self.done = true,
            "clear" | "new" => self.new_chat(),
            "chats" | "resume" => self.pick_chat(),
            "projects" | "project" if rest.is_empty() || name == "projects" => self.pick_project(),
            "model" if rest.is_empty() => self.pick_model(None),
            "model" => match self.model_named(rest) {
                Ok(m) => self.set_model(&m),
                Err(e) => self.say(&e, true),
            },
            "effort" if rest.is_empty() => self.pick_effort(None),
            "effort" => self.set_effort(rest),
            "permissions" | "mode" if rest.is_empty() => self.pick_mode(),
            "permissions" | "mode" => match MODES.iter().find(|m| m.0 == rest.to_lowercase() || m.1.eq_ignore_ascii_case(rest)) {
                Some(m) => self.set_mode(m.0),
                None => self.say("The modes are manual, edits, auto and auto+", true),
            },
            "settings" => {
                self.sets = vec![(String::new(), String::new())];
                self.go(Tab::Settings);
            }
            "team" => self.go(Tab::Team),
            "board" => self.go(Tab::Board),
            "timeline" => self.go(Tab::Time),
            "diff" if self.sid.is_some() && self.pid.is_none() => self.say("This chat is in no project. Vabrik's window shows what changed in its folder: /open", false),
            "diff" => self.go(Tab::Changes),
            "help" | "keys" | "shortcuts" => self.pop.push(Pop::written("Keys", HELP)),
            "find" | "search" if !rest.is_empty() => self.ask(&format!("search:{}", rest), "search", json!({"q": rest})),
            "stop" => self.stop(),
            "open" => {
                self.done = crate::open_window();
                if !self.done {
                    self.say("There is no screen here for Vabrik's window", true);
                }
            }
            _ => return false,
        }
        true
    }
    /// what a command of Vabrik's brought
    fn commanded(&mut self, v: &Value, was: String) {
        if let Some(t) = v["send"].as_str() {
            return self.send_words(&t.to_string());
        }
        if !s(v, "toast").is_empty() {
            self.say(s(v, "toast"), false);
        }
        if let Some(t) = v["copy"].as_str() {
            self.copy = Some(t.into());
        }
        if let Some(id) = v["sid"].as_str() {
            self.open_chat(&id.to_string());
        }
        if let Some(p) = v["page"].as_str() {
            let pid = v["pid"].as_str().map(String::from).unwrap_or_else(|| if p.starts_with("p:") { self.pid.clone().unwrap_or_default() } else { String::new() });
            self.sets = vec![(String::new(), String::new()), (p.to_string(), pid)];
            self.set = Value::Null;
            self.go(Tab::Settings);
        }
        match s(v, "show") {
            "" => {}
            "new" => self.new_chat(),
            "model" => self.pick_model(None),
            "effort" => self.pick_effort(None),
            "permissions" => self.pick_mode(),
            "project" | "team" => self.go(Tab::Team),
            "board" => self.go(Tab::Board),
            "timeline" => self.go(Tab::Time),
            "diff" | "pr" => self.go(Tab::Changes),
            "find" | "search" => self.pop.push(Pop::words("Search in every chat", "", "", "search", "search", json!({}), "q")),
            "delete" => {
                if let Some(id) = self.sid.clone() {
                    self.pop.push(Pop::ask("Delete this chat? It cannot be brought back.", "Delete it", &format!("deleted:{}", id), "chat_delete", json!({"sid": id})));
                }
            }
            "look" => self.say("Colours are chosen in Vabrik's window or on the phone. This terminal wears them too.", false),
            "help" | "keys" | "shortcuts" => self.pop.push(Pop::written("Keys", HELP)),
            x => {
                let t = format!("/{} is done in Vabrik's window. \"/open\" opens it.", x);
                self.say(&t, false);
                self.edit.set(&was);
            }
        }
    }
    fn stop(&mut self) {
        if let Some(id) = self.sid.clone() {
            self.took = Some(id.clone());
            self.ask("do", "stop", json!({"sid": id}));
        }
    }

    // ---------------------------------------------------------------- model, effort, mode
    fn set_model(&mut self, m: &Value) {
        if m["ready"] == json!(false) {
            return self.say(&format!("{} cannot answer now: {}", s(m, "label"), s(m, "note")), true);
        }
        match self.sid.clone() {
            Some(id) => self.ask("model", "chat_set", json!({"sid": id, "model": {"provider": m["provider"], "id": m["id"]}})),
            None => (self.fresh.model, self.fresh.thinking) = (Some(m.clone()), String::new()),
        }
    }
    fn set_effort(&mut self, t: &str) {
        let t = t.trim().to_lowercase();
        let l = self.levels();
        if !l.contains(&t) {
            let m = if l.is_empty() { "This model has no levels of effort".to_string() } else { format!("Its levels are {}", l.join(", ")) };
            return self.say(&m, true);
        }
        match self.sid.clone() {
            Some(id) => self.ask("model", "chat_set", json!({"sid": id, "thinking": t})),
            None => self.fresh.thinking = t,
        }
    }
    fn set_mode(&mut self, m: &str) {
        let no = self.talk.as_ref().and_then(|t| if m == "auto+" { t.no_plus.clone() } else if m == "auto" { t.no_auto.clone() } else { None });
        if let Some(no) = no {
            return self.say(&no, true);
        }
        if m == "auto+" && self.free() != "auto+" {
            let mut p = Pop::ask(PLUS, "Turn Auto+ on", "mode", "", json!({"free": m}));
            p.careful();
            return self.pop.push(p);
        }
        self.put_mode(m);
    }
    fn put_mode(&mut self, m: &str) {
        match self.sid.clone() {
            Some(id) => self.ask("model", "chat_set", free_of(json!({"sid": id}), m)),
            None => self.fresh.free = m.into(),
        }
    }
    fn next_mode(&mut self) {
        let now = self.free();
        if self.nocode() {
            return if now == "auto+" { self.put_mode("itself") } else { self.set_mode("auto+") };
        }
        let i = MODES.iter().position(|m| m.0 == now).unwrap_or(0);
        let no_auto = self.talk.as_ref().is_some_and(|t| t.no_auto.is_some());
        let next = match i {
            0 => "edits",
            1 if !no_auto => "auto",
            2 if self.talk.as_ref().is_none_or(|t| t.no_plus.is_none()) => return self.set_mode("auto+"),
            _ => "manual",
        };
        self.put_mode(next);
    }

    // ---------------------------------------------------------------- keys and the mouse
    fn input(&mut self, e: Event) {
        if !matches!(e, Event::Drag(..) | Event::Press(..) | Event::Release(..)) {
            self.drag = None;
        }
        match e {
            Event::Size => self.last = None,
            Event::Gone => self.done = true,
            Event::Key(k, m) => self.key(k, m),
            Event::Paste(t) => self.paste(&t),
            Event::Wheel(n, _, y) => self.wheel(n, y),
            Event::Press(x, y) => {
                self.drag = Some(Drag { from: (x, y), to: (x, y) });
            }
            Event::Drag(x, y) => {
                if let Some(d) = self.drag.as_mut() {
                    d.to = (x, y);
                }
            }
            Event::Release(x, y) => match self.drag {
                Some(d) if d.from != (x, y) => {
                    self.copy = self.marked().filter(|t| !t.trim().is_empty());
                    self.drag = None;
                }
                _ => {
                    self.drag = None;
                    self.press(x, y);
                }
            },
        }
    }
    /// the letters of the screen that are marked with the mouse
    fn marked(&self) -> Option<String> {
        let (d, g) = (self.drag?, self.last.as_ref()?);
        let (a, b) = if (d.from.1, d.from.0) <= (d.to.1, d.to.0) { (d.from, d.to) } else { (d.to, d.from) };
        let l: Vec<String> = (a.1..=b.1).map(|y| g.text(y, if y == a.1 { a.0 } else { 0 }, if y == b.1 { b.0 + 1 } else { g.w }).trim_end().to_string()).collect();
        // (the margin of the page is not part of what is said)
        let lead = l.iter().skip(1).filter(|x| !x.trim().is_empty()).map(|x| x.len() - x.trim_start().len()).min().unwrap_or(0);
        Some(l.iter().enumerate().map(|(i, x)| if i == 0 { x.trim_start() } else { x.get(lead..).unwrap_or("") }).collect::<Vec<_>>().join("\n"))
    }
    fn press(&mut self, x: usize, y: usize) {
        let act = self.hits.iter().rev().find(|h| x >= h.x && x < h.x + h.w && y >= h.y && y < h.y + h.h).map(|h| h.act.clone());
        match act {
            Some(Act::Tab(t)) => self.go(t),
            Some(Act::Step(k)) => {
                if !self.open.remove(&k) {
                    self.open.insert(k);
                }
                self.laid.clear();
            }
            Some(Act::Key(c)) => self.key(Key::Char(c), Mods::default()),
            Some(Act::Row(i)) => {
                let same = match self.pop.last_mut() {
                    Some(p) => p.choose(i),
                    None => {
                        let was = self.sel.insert(self.tab, i);
                        was == Some(i) || self.tab == Tab::Settings
                    }
                };
                if same {
                    self.key(Key::Enter, Mods::default());
                }
            }
            Some(Act::Write) => {
                self.writes = true;
                let b = self.boxed;
                self.edit.press(b.w, b.h, x.saturating_sub(b.x), y.saturating_sub(b.y));
            }
            Some(Act::End) => self.back = 0,
            None => {}
        }
    }
    fn wheel(&mut self, n: i32, _y: usize) {
        if let Some(p) = self.pop.last_mut() {
            return p.scroll(n);
        }
        if self.tab == Tab::Chat {
            self.scroll(-n as isize);
        } else {
            self.move_sel(if n > 0 { 1 } else { -1 });
        }
    }
    /// up the chat: more than nothing
    fn scroll(&mut self, n: isize) {
        self.back = (self.back as isize + n).clamp(0, self.tall as isize) as usize;
    }
    fn move_sel(&mut self, n: isize) {
        let e = self.sel.entry(self.tab).or_insert(0);
        *e = (*e as isize + n).max(0) as usize;
        self.peek = None;
        self.peeked = None;
    }
    fn paste(&mut self, t: &str) {
        if let Some(p) = self.pop.last_mut() {
            return p.paste(t);
        }
        if self.tab != Tab::Chat {
            self.tab = Tab::Chat;
        }
        self.writes = true;
        // a file that was dragged into the terminal comes as its place
        // (some terminals put it into quotes, or a \ before a blank)
        let one = t.trim().trim_matches(['"', '\'']);
        let one = &if cfg!(unix) { one.replace("\\ ", " ") } else { one.to_string() };
        if !one.contains('\n') && one.len() > 3 && std::path::Path::new(one).is_absolute() && std::path::Path::new(one).exists() {
            self.edit.put(&format!("@{} ", if one.contains(' ') { format!("\"{}\"", one) } else { one.to_string() }));
        } else {
            self.edit.put(t.strip_suffix('\n').unwrap_or(t));
        }
        self.offers();
    }
    fn key(&mut self, k: Key, m: Mods) {
        if matches!(k, Key::Char(_) | Key::Enter) {
            self.quick = self.typed.replace(Instant::now()).is_some_and(|t| t.elapsed() < MOMENT);
        }
        if k == Key::Char('c') && m.ctrl {
            return self.ctrl_c();
        }
        self.leaving = None;
        if m.alt && let Key::Char(c @ '1'..='7') = k {
            return self.go(TABS[c as usize - '1' as usize].0);
        }
        if !self.pop.is_empty() {
            return self.pop_key(k, m);
        }
        if self.tab != Tab::Chat {
            return self.view_key(k, m);
        }
        // a card has the keys, unless the owner is writing
        if let (Some(c), false) = (self.card_here(), self.writes) {
            if k == Key::Tab && !m.shift {
                self.writes = true;
                return;
            }
            if k == Key::Enter && s(&c, "tool") == "ask_owner" && self.meant() {
                self.question_key(&c, '\n');
                return;
            }
            if let Key::Char(x) = k
                && !m.ctrl
                && !m.alt
            {
                // (one that was on its way to the box when the card came is no answer)
                // (numbers that only tick something may follow each other as fast as they like)
                self.quick &= !(c["input"]["several"] == json!(true) && s(&c, "tool") == "ask_owner" && x.is_ascii_digit());
                if self.meant() {
                    self.card_key(&c, x.to_ascii_lowercase());
                } else {
                    self.say("A card has the keys now. Tab takes you back to your text", false);
                }
                return;
            }
        }
        self.write_key(k, m);
    }
    fn ctrl_c(&mut self) {
        if self.pop.pop().is_some() {
            return;
        }
        if self.tab == Tab::Chat && !self.edit.is_empty() {
            self.edit.take();
            self.offer = None;
        } else if self.leaving.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
            self.done = true;
        } else {
            if self.busy() && self.tab == Tab::Chat {
                self.stop();
            }
            self.leaving = Some(Instant::now());
        }
    }
    fn write_key(&mut self, k: Key, m: Mods) {
        let w = self.boxed.w.max(10);
        let word = m.ctrl || m.alt;
        if let Some(o) = self.offer.as_mut() {
            match k {
                Key::Up => return o.sel = o.sel.checked_sub(1).unwrap_or(o.rows.len() - 1),
                Key::Down => return o.sel = (o.sel + 1) % o.rows.len(),
                Key::Esc => {
                    // (a sign that was only typed to look goes with its list)
                    if self.edit.text.trim() == o.sign.to_string() {
                        self.edit.set("");
                    }
                    return self.offer = None;
                }
                Key::Tab | Key::Enter if !m.shift => {
                    let (a, sign, t) = (o.at, o.sign, o.rows[o.sel].0.clone());
                    let whole = sign == '/' && self.edit.text.trim_end() == format!("/{}", t);
                    self.offer = None;
                    if !(whole && k == Key::Enter) {
                        let t = if sign != '/' && t.contains(' ') { format!("\"{}\"", t) } else { t };
                        let stay = sign == '@' && t.ends_with('/');
                        self.edit.swap(a, &format!("{}{}{}", sign, t, if stay { "" } else { " " }));
                        if stay {
                            self.offers();
                        }
                        // (a command that wants no more words goes at once)
                        if sign == '/' && k == Key::Enter && self.commands.iter().any(|c| s(c, "name") == t && s(c, "args").is_empty()) {
                            self.send();
                        }
                        return;
                    }
                }
                _ => {}
            }
        }
        match k {
            Key::Enter if m.shift || m.alt || m.ctrl => self.edit.put("\n"),
            Key::Enter if self.edit.text[..self.edit.at].ends_with('\\') => {
                self.edit.back(false);
                self.edit.put("\n");
            }
            Key::Enter => {
                self.send();
                self.writes = false;
            }
            Key::Tab if m.shift => self.next_mode(),
            Key::Tab | Key::Right if self.suggested().is_some() => {
                let t = self.suggested().unwrap_or("").to_string();
                self.edit.set(&t);
            }
            Key::Tab => self.go(Tab::Team),
            Key::Esc => {
                if self.back > 0 {
                    self.back = 0;
                } else if self.writes && self.card_here().is_some() {
                    // (back to the card: the line under it says so)
                    self.writes = false;
                } else if self.busy() || self.talk.as_ref().is_some_and(|t| t.waiting.is_some()) {
                    self.stop();
                }
            }
            Key::Up if m.ctrl => self.scroll(1),
            Key::Down if m.ctrl => self.scroll(-1),
            Key::Up => {
                if !self.edit.updown(w, false) && !self.edit.older() && self.edit.is_empty() {
                    self.scroll(3);
                }
            }
            Key::Down => {
                if !self.edit.updown(w, true) && !self.edit.newer() {
                    self.scroll(-3);
                }
            }
            Key::PageUp => self.scroll(self.size.1 as isize * 2 / 3),
            Key::PageDown => self.scroll(-(self.size.1 as isize * 2 / 3)),
            Key::Home if m.ctrl => self.back = self.tall,
            Key::End if m.ctrl => self.back = 0,
            Key::Home => self.edit.home(false),
            Key::End => self.edit.end(false),
            Key::Left => self.edit.left(word),
            Key::Right => self.edit.right(word),
            Key::Back => self.edit.back(word),
            Key::Del => self.edit.del(word),
            Key::Char(c) if m.ctrl => match c {
                'a' => self.edit.home(false),
                'e' => self.edit.end(false),
                'j' => self.edit.put("\n"),
                'w' => self.edit.back(true),
                'u' => self.edit.kill(true),
                'k' => self.edit.kill(false),
                'z' => self.edit.undo(),
                'o' | 'r' => {
                    self.all_open = !self.all_open;
                    self.laid.clear();
                }
                'l' => self.last = None,
                'n' => self.new_chat(),
                'p' | 'g' => self.pick_chat(),
                'd' if self.edit.is_empty() => self.done = true,
                't' => self.pick_effort(None),
                _ => {}
            },
            Key::Char('?') if self.edit.text.is_empty() => self.pop.push(Pop::written("Keys", HELP)),
            Key::Char(c) if !m.alt => {
                self.edit.put(c.encode_utf8(&mut [0; 4]));
                self.writes = true;
            }
            Key::Char('m') => self.pick_model(None),
            _ => {}
        }
        self.offers();
    }
    /// is a command or a file being named?
    fn offers(&mut self) {
        let was = self.offer.take();
        let base = self.base();
        let new = if let Some((at, w)) = self.edit.word('/') {
            let w = w.to_lowercase();
            let mut l: Vec<(String, String)> = self.commands.iter().filter(|c| s(c, "name").starts_with(&w) || list(c, "also").iter().any(|a| a.as_str().is_some_and(|a| a.starts_with(&w)))).map(|c| (s(c, "name").to_string(), s(c, "what").to_string())).collect();
            for (n, t) in OWN {
                if n.starts_with(&w) && !l.iter().any(|x| x.0 == *n) {
                    l.push((n.to_string(), t.to_string()));
                }
            }
            (at, '/', l)
        } else if let Some((at, w)) = self.edit.named('@') {
            let l = atnames::best(self.files.get_or_insert_with(|| atnames::files_of(base.as_deref())), &w, 40);
            // (a few other chats, by their titles)
            let q = w.to_lowercase();
            let q = q.strip_prefix("chat: ").unwrap_or(&q).trim().to_string();
            let me = self.sid.clone().unwrap_or_default();
            let chats = self.rows.iter().filter(|r| s(r, "id") != me && !s(r, "title").trim().is_empty() && s(r, "title").to_lowercase().contains(&q)).take(6);
            let chats: Vec<(String, String)> = chats.map(|r| (format!("{}{}", atnames::CHAT, cut_title(s(r, "title"))), "what was said there".into())).collect();
            let near = l.len().min(if w.is_empty() { 4 } else { 40 });
            let mut l: Vec<(String, String)> = l.into_iter().map(|x| (x, String::new())).collect();
            l.splice(near..near, chats);
            (at, '@', l)
        } else if let Some((at, w)) = self.edit.named('$').filter(|_| !self.edit.text.trim_start().starts_with('!')) {
            // (those that begin with it first)
            let w = w.to_lowercase();
            let mut l: Vec<(String, String)> = self.skills.iter().filter(|x| x.0.to_lowercase().contains(&w)).cloned().collect();
            l.sort_by_key(|x| !x.0.to_lowercase().starts_with(&w));
            (at, '$', l)
        } else {
            return;
        };
        if new.2.is_empty() {
            return;
        }
        let sel = was.filter(|o| o.sign == new.1).and_then(|o| new.2.iter().position(|r| r.0 == o.rows[o.sel].0)).filter(|_| new.1 == '/').unwrap_or(0);
        self.offer = Some(Offer { sign: new.1, at: new.0, rows: new.2, sel });
    }

    // ---------------------------------------------------------------- what goes on by itself
    fn tick(&mut self) {
        self.look_at_card();
        if self.up && self.reread.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
            self.reread = None;
            if let Some(id) = self.sid.clone() {
                self.load_chat(&id);
            }
        }
        if self.toast.as_ref().is_some_and(|t| t.2.elapsed() > Duration::from_secs(if t.1 { 9 } else { 4 })) {
            self.toast = None;
        }
        if self.leaving.is_some_and(|t| t.elapsed() > Duration::from_secs(2)) {
            self.leaving = None;
        }
        let empty = self.edit.text.is_empty();
        if let Some(id) = self.talk.as_mut().and_then(|t| t.wants_one(empty).then(|| t.sid.clone())) {
            self.ask(&format!("suggest:{}", id), "suggest", json!({"sid": id}));
        }
        match (self.busy(), self.working_since) {
            (true, None) => self.working_since = Some(Instant::now()),
            (false, Some(_)) => {
                self.working_since = None;
                self.ask("usage", "usage", json!({}));
            }
            _ => {}
        }
        if self.tab == Tab::Team && self.up {
            // the work of the chosen helper, as it stands now
            if let Some(sid) = self.helper().map(|h| h.0).filter(|x| !x.is_empty())
                && self.peeked.is_none_or(|t| t.elapsed() > Duration::from_millis(1500))
            {
                self.peeked = Some(Instant::now());
                self.ask("peek", "transcript", json!({"sid": sid, "watch": false}));
            }
        }
        let title = match (&self.talk, self.waits()) {
            (_, n) if n > 0 => format!("({}) Vabrik", n),
            (Some(t), _) if !t.title.is_empty() => format!("{}{}, Vabrik", if t.working { "… " } else { "" }, t.title),
            _ => "Vabrik".into(),
        };
        if self.desk.is_some() && self.last.is_some() {
            sys::title(&title);
        }
    }

    // ---------------------------------------------------------------- the whole picture
    pub fn draw(&mut self, size: (usize, usize)) -> Grid {
        self.size = size;
        self.hits.clear();
        let (w, h) = size;
        let mut g = Grid::new(w, h);
        if w < 30 || h < 10 {
            g.put(0, 0, &cut("A little larger, please", w), Style::default());
            return g;
        }
        let l = self.look.clone();
        g.fill(0, 0, w, h, Style::fg(l.text).on(l.bg));
        self.head(&mut g);
        match self.tab {
            Tab::Chat => self.draw_chat(&mut g),
            _ => self.draw_view(&mut g),
        }
        self.foot(&mut g);
        self.draw_pop(&mut g);
        if let Some(d) = self.drag.filter(|d| d.from != d.to) {
            let (a, b) = if (d.from.1, d.from.0) <= (d.to.1, d.to.0) { (d.from, d.to) } else { (d.to, d.from) };
            for y in a.1..=b.1 {
                let (x0, x1) = (if y == a.1 { a.0 } else { 0 }, if y == b.1 { b.0 + 1 } else { w });
                g.restyle(x0, y, x1.saturating_sub(x0), |s| Style { turned: true, ..s });
            }
        }
        g
    }
    fn head(&mut self, g: &mut Grid) {
        let l = self.look.clone();
        let mut x = 2;
        let waits = self.waits();
        for (t, name) in TABS {
            let on = t == self.tab;
            let n = if t == Tab::You && waits > 0 { format!(" {}", waits) } else { String::new() };
            let wide = width(name) + n.len();
            if x + wide + 2 > g.w {
                break;
            }
            let st = if on { Style::fg(l.accent).bold() } else { Style::fg(l.muted) };
            self.hits.push(Hit { x: x - 1, y: 0, w: wide + 2, h: 1, act: Act::Tab(t) });
            let e = g.put(x, 0, name, st);
            g.put(e, 0, &n, Style::fg(l.wait).bold());
            x += wide + 3;
        }
        // whose it is: the project, or the chat's name
        let name = self.pid.as_ref().and_then(|p| list(&self.projects, "list").iter().find(|x| s(x, "id") == p)).map(|p| s(p, "name").to_string()).or_else(|| self.talk.as_ref().map(|t| t.title.clone())).unwrap_or_default();
        let room = g.w.saturating_sub(x + 3);
        if room > 8 && !name.is_empty() {
            let t = cut(&one(&name), room.min(40));
            g.put(g.w - 2 - width(&t), 0, &t, Style::fg(l.muted));
        }
        g.put(1, 1, &"─".repeat(g.w - 2), Style::fg(l.line));
    }
    /// the last line: what one can do here, or what was just said
    fn foot(&mut self, g: &mut Grid) {
        let l = self.look.clone();
        let y = g.h - 1;
        if self.leaving.is_some() {
            g.put(2, y, "Press Ctrl+C again to leave", Style::fg(l.text));
            return;
        }
        if let Some((t, bad, _)) = &self.toast {
            g.put_to(2, y, g.w - 2, &cut(t, g.w - 4), Style::fg(if *bad { l.red } else { l.green }));
            return;
        }
        if !self.up {
            let t = if self.why_down.is_empty() { "Starting Vabrik".to_string() } else { self.why_down.clone() };
            g.put_to(2, y, g.w - 2, &cut(&t, g.w - 4), Style::fg(l.warn));
            return;
        }
        if self.tab != Tab::Chat {
            let keys = self.keys();
            let mut x = 2;
            for (k, t) in keys {
                let wide = width(k) + 1 + width(t);
                if x + wide > g.w - 1 {
                    break;
                }
                if k.chars().count() == 1 && k.is_ascii() {
                    self.hits.push(Hit { x, y, w: wide, h: 1, act: Act::Key(k.chars().next().unwrap()) });
                }
                let e = g.put(x, y, k, Style::fg(l.accent));
                g.put(e + 1, y, t, Style::fg(l.muted));
                x += wide + 2;
            }
            return;
        }
        // Opus 5.6  high  Auto  context 31%  week 42%  2 at work  1 for you
        let mut parts: Vec<Span> = vec![];
        let model = self.model();
        let name = s(&model, "label").trim_start_matches("Claude ").to_string();
        parts.push(span(if name.is_empty() { "No model yet".into() } else { cut(&name, 28) }, Style::fg(l.text)));
        let effort = self.effort();
        if !effort.is_empty() && effort != "off" {
            parts.push(span(effort, Style::fg(l.muted)));
        }
        let free = self.free();
        parts.push(span(mode_name(&free), Style::fg(if free == "auto+" { l.warn } else { l.muted })));
        if let Some(f) = self.talk.as_ref().and_then(Talk::full) {
            parts.push(span(format!("context {:.0}%", f * 100.0), Style::fg(if f > 0.85 { l.warn } else { l.muted })));
        }
        let maker = s(&model, "label").split(' ').next().unwrap_or("").to_string();
        // (one of several accounts: "Claude Opus 5.6, Work" and "Claude, Work")
        let whose = s(&model, "label").split_once(", ").map(|x| format!("{}, {}", maker, x.1));
        if let Some((_, n)) = self.usage.iter().find(|u| whose.as_ref() == Some(&u.0)).or_else(|| self.usage.iter().find(|u| !maker.is_empty() && u.0.starts_with(&maker))) {
            parts.push(span(format!("week {}%", n), Style::fg(if *n > 85 { l.warn } else { l.muted })));
        }
        let at_work = self.rows.iter().filter(|r| at_work(r)).count();
        if at_work > 0 {
            parts.push(span(format!("{} at work", at_work), Style::fg(l.blue)));
        }
        if self.waits() > 0 {
            parts.push(span(format!("{} for you", self.waits()), Style::fg(l.wait)));
        }
        let right = if self.edit.is_empty() { "? for keys" } else { "Shift+Enter for a new line" };
        let mut x = 2;
        for p in parts {
            if x + width(&p.t) > g.w - 2 {
                break;
            }
            x = g.put(x, y, &p.t, p.s) + 2;
        }
        if x + width(right) + 2 < g.w {
            g.put(g.w - 2 - width(right), y, right, Style::fg(l.line));
        }
    }
}
/// is a chat, or somebody of its team, at work?
fn at_work(r: &Value) -> bool {
    matches!(s(r, "status"), "working" | "running" | "queued")
}
/// the mode as a request says it: Auto+ is Auto and a word more
fn free_of(mut v: Value, m: &str) -> Value {
    v["free"] = json!(if m == "auto+" { "auto" } else { m });
    v["plus"] = json!(m == "auto+");
    v
}
/// a chat's title as Vabrik writes it behind an @
fn cut_title(t: &str) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ").replace('"', "'");
    if t.chars().count() <= 60 { t } else { format!("{}\u{2026}", t.chars().take(59).collect::<String>()) }
}
/// commands of this terminal that Vabrik does not list
const OWN: &[(&str, &str)] = &[
    ("chats", "Switch to another chat"),
    ("projects", "Choose the project to work in, or none"),
    ("mode", "Choose the permission mode (manual/edit/auto/auto+)"),
    ("open", "Open Vabrik's window"),
    ("exit", "Leave the terminal version. Chats go on working in Vabrik"),
];
const HELP: &str = "\
## Writing
- **Enter** Send. While the model works, your message is queued until it can take it
- **Shift+Enter** Start a new line (also **Ctrl+J**, or a \\ at the end)
- **Tab** Use the suggested next message (when the box is empty)
- **Up**, **Down** Bring back what you wrote before
- **/** Run a command, like /compact, /rewind or /review
- **@** Mention a file, a folder or another chat. Dropping a file here does the same
- **!** Run a terminal command yourself, like !git status. The model sees the result
- **$** Use a skill (saved instructions for one kind of work)
- **#** Save a note to memory, like: # I use metric units

## While the model works
- **Esc** Stop the model
- **Ctrl+O** Show or hide the details of every step. Click a step to open only that one
- **Wheel**, **Page Up**, **Page Down** Scroll the chat. **Esc** goes back to its end

## When a model asks for permission
- **y** Allow, **n** Deny, **a** Always allow in this folder or project, **e** Show the whole request
- **Tab** Write a message first

## Getting around
- **Tab** Go to the next page, **Alt+1** to **Alt+7** go straight to one
- **Ctrl+P** Switch to another chat, **Ctrl+N** Start a new chat
- **Shift+Tab** Cycle through permission modes (manual/edit/auto/auto+)
- **Alt+M** Choose the model, **Ctrl+T** Choose the effort
- Select text with the mouse to copy it
- **Ctrl+C** twice Leave the terminal version. Chats go on working in Vabrik
";
