// The phone app: what it knows, where it is, and what it asks the PC for. Everything that talks to the PC goes through net.rs
// (off the UI thread); the last answer to each question is kept, and the picture is drawn again only when something
// arrives, moves or is touched. The screens: home.rs (start, lists, drawer), chat.rs (a chat), compose.rs (the message box
// and the sheets that open from it), views.rs (pairing, cards, board, timeline, the PC), work.rs (pages, changes, team, plans),
// settings.rs (the PC's and a project's settings, and the colours).
use crate::net::{Cmd, Conn, Ears, Greeted, Msg, Net};
use crate::platform::{self, Platform};
use crate::store::Store;
use crate::talk::{Att, Item, Model, Talk};
use eframe::egui;
use odlink::{Keys, PcPin};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[path = "views.rs"]
mod views;
#[path = "files.rs"]
mod files;
#[path = "home.rs"]
mod home;
#[path = "chat.rs"]
mod chat;
#[path = "ask.rs"]
mod ask;
#[path = "fit.rs"]
pub mod fit;
use fit::AppFit;
#[path = "compose.rs"]
mod compose;
#[path = "crew.rs"]
mod crew;
#[path = "tries.rs"]
mod tries;
#[path = "work.rs"]
mod work;
#[path = "pics.rs"]
mod pics;
#[path = "saves.rs"]
mod saves;
#[path = "settings.rs"]
mod settings;
#[path = "speech.rs"]
mod speech;
#[path = "shots.rs"]
mod shots;
#[path = "bell.rs"]
mod bell;
pub(crate) use bell::name as notice_name;
#[cfg(not(target_os = "android"))]
#[path = "show.rs"]
mod show;
pub use shots::Shots;

#[derive(Clone, PartialEq, Debug)]
pub enum Screen {
    Pair,
    Home,
    Chats,
    Search,
    Project(String),
    Session(String),
    Needs,
    Board(String),
    Timeline(String),
    Pages(String),
    /// a page of words (one that moves opens in its own window): "<project>|<page>|<version>"
    Read(String),
    Changes(String),
    /// one change: project, number
    Change(String, String),
    Team(String),
    Plan(String),
    Pc,
    /// settings: which page of the PC's, and the project it is of ("" for none)
    Set(String, String),
    Colours,
}
impl Screen {
    /// a page that belongs to another one: it has a way back in place of the menu
    fn under(&self) -> bool {
        !matches!(self, Screen::Home | Screen::Session(_) | Screen::Project(_) | Screen::Chats | Screen::Needs)
    }
}

/// who answers, and how hard it thinks
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Pick {
    model: Model,
    thinking: String,
    levels: Vec<String>,
    /// how much it may do without asking: "manual", "edits", "auto"; "": as every chat
    free: String,
}
/// what the next message is meant to be
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Say,
    Plan,
    Web,
}
/// what slides up from below, over the page
#[derive(Clone, PartialEq, Debug)]
enum Sheet {
    /// models and effort: for the message box, or for a role of a project's team ("" = its architect)
    Model(Option<(String, String)>),
    /// how much the chat may do without asking
    Free,
    Plus,
    Where,
    /// what can be done with a chat: its number, its title
    Chat(String, String),
    Rename(String),
    /// who the model of this chat hands pieces of its work to
    Subagents(String),
    /// the two ways to let a project's team rest
    Pause(String),
    /// what a role of a project's team does and did ("": the architect)
    Role(String, String),
    NewProject,
    /// a yes is wanted first: what is asked, the request, its answer's name, and what the button for yes says ("": just yes)
    Ask(String, String, Value, String, String),
    Note(String, String, String),
    Needs,
    /// a picture as large as the screen: whose, which
    Photo(String, String),
    /// one of several, and words to change, on a page of the settings: page, project, which line
    Pick(String, String, String),
    Words(String, String, String),
}
/// a page on its way here, piece by piece
struct Coming {
    text: String,
    title: String,
    /// it moves: it is shown in a window of its own
    html: bool,
}

pub struct PhoneApp {
    ctx: egui::Context,
    plat: Platform,
    store: Store,
    keys: Keys,
    net: Net,
    pc: Option<PcPin>,
    /// every PC this device may control (`pc` is the open one)
    pcs: Vec<PcPin>,
    name_edit: String,
    /// there is room for the lists beside the page (a PC's window, a tablet, a phone that is folded open)
    wide: bool,
    /// they stand there: the owner may want one page over the whole screen instead
    beside: bool,
    /// what the owner chose for that; None: this device never had the room
    columns: Option<bool>,
    conn: Conn,
    /// what the open PC could do when it was last connected: the pages stay as they are while the link is down
    could: Vec<String>,
    screen: Screen,
    back: Vec<Screen>,
    /// when the screen last changed (it fades in)
    turned: f64,
    drawer: bool,
    sheet: Option<Sheet>,
    /// whether the phone's own signs at the top were last asked to be dark
    signs: Option<bool>,
    /// the sheet is on its way down
    sheet_off: bool,
    /// since when it is open: a double tap on what opened it is no answer to what it asks
    sheet_at: f64,
    /// how close the open picture is looked at (compose.rs)
    /// chats that are the work of a role: known before the PC has answered, so that no box to write in comes and goes
    workers: std::collections::HashSet<String>,
    /// the board of this project shows only the tasks of one state
    board_only: Option<(String, String)>,
    near: compose::Near,
    /// in the sheet of the models: the maker whose whole list stands there ("": the favorites)
    maker: String,
    // pairing
    pair_addr: String,
    pair_code: String,
    /// pair through the owner's relay (the address is the relay's)
    pair_relay: bool,
    pair_busy: bool,
    pair_err: Option<String>,
    compare: Option<PcPin>,
    // what the PC sent last, per question
    projects: Option<Value>,
    sessions: HashMap<String, Value>,
    /// the archived chats are shown below the others
    archive: bool,
    needs: Option<Value>,
    catalog: Option<Value>,
    boards: HashMap<String, Value>,
    timelines: HashMap<String, Value>,
    /// which run the timeline shows, counted from the first; 0: the latest
    nth: u64,
    /// the part of that run it shows, when that was last changed by hand, and what the fingers on it are doing
    part: crate::part::Part,
    part_new: Option<f64>,
    part_hold: views::Hold,
    pages: HashMap<String, Value>,
    works: HashMap<String, Value>,
    diffs: HashMap<String, Value>,
    teams: HashMap<String, Value>,
    plans: HashMap<String, Value>,
    /// pages of the settings ("<page>|<project>")
    sets: HashMap<String, Value>,
    /// when the open one was last asked for: one that moves is asked for again
    set_asked: f64,
    /// a button of theirs that was tapped once, and when
    set_sure: Option<(String, f64)>,
    /// "Find a setting", and the pages whose "More options" is open
    set_find: String,
    set_open: HashSet<String>,
    /// the look before one that was chosen here, until the PC has it
    look_was: Option<crate::palette::Look>,
    swatches: settings::Swatches,
    found: Option<Value>,
    tx: Option<Talk>,
    /// events of a chat whose picture is still on its way
    early: Vec<Value>,
    errors: HashMap<String, String>,
    /// pages that were opened, whole or on their way: (whole, its words)
    read: HashMap<String, (bool, Coming)>,
    pics: pics::Pics,
    saves: saves::Saves,
    speech: speech::Speech,
    // inputs
    /// what is typed in the box, per place ("sid:..", "pid:..", "new:chat", "board:..")
    drafts: HashMap<String, String>,
    /// ... as the phone's store has it, and since when it is no longer the same (drafts_tick)
    drafts_kept: (HashMap<String, String>, Option<f64>),
    /// words of a sheet that are on their way, by the name of their request: the sheet, the words, and what stood there before
    typed: HashMap<String, (Sheet, String, Value)>,
    /// messages on their way, and those whose answer never came: what they say, and their number. Sent again they have the same one, and
    /// the PC does them once
    numbers: HashMap<String, (String, String)>,
    number: u64,
    /// ... that the PC did not take: their sheet comes up again with them (compose.rs, sheet_layer)
    refused: Vec<(Sheet, String)>,
    /// the page a new project was asked for on
    new_from: Option<Screen>,
    /// Stop was pressed here in this chat: a message that waited for its model comes back into this box
    took: Option<String>,
    /// who answers in a chat that does not exist yet, per place
    picks: HashMap<String, Pick>,
    /// the project the next new chat belongs to
    at: Option<String>,
    mode: Mode,
    esc_text: HashMap<String, String>,
    /// which words of a step that can be tried the open box is about (tries.rs)
    try_rev: HashMap<String, Value>,
    /// what is ticked on a question where several may be chosen
    ticked: HashMap<String, HashSet<u64>>,
    addr_edit: String,
    /// the field of a sheet (a new name, a note)
    field: String,
    /// a new project whose architect sets up its team: how much that may cost (compose.rs AIMS); None: the person does it
    team_aim: Option<usize>,
    query: String,
    query_at: f64,
    /// this device's key is a new one, since the old one could not be read
    stranger: bool,
    /// what the PC looks for at this moment
    looks: Option<String>,
    /// files for the next message, of every place (files.rs)
    files: files::Files,
    /// opened stretches of work in the chat
    open: HashSet<String>,
    /// the way from a dot of the timeline to its place in a chat (chat.rs)
    spot: Option<chat::Spot>,
    /// the view goes to the end of the chat, wherever it was
    to_end: bool,
    at_top: bool,
    at_end: bool,
    /// how much room the page and the box under it have together
    room: f32,
    /// how high the list of the open page is, and whether it stands at its very end
    stood: (f32, bool),
    /// the page itself says that the PC is not connected
    told_off: bool,
    /// the box gets the cursor with the next picture
    focus: bool,
    /// where the last frame drew what the screenshot run presses
    spots: std::cell::RefCell<HashMap<String, egui::Rect>>,
    // feedback
    toast: Option<(String, bool, f64)>,
    /// something new waits: what, and since when
    banner: Option<(String, f64)>,
    /// when "Forget this PC" was tapped once
    forget_at: Option<f64>,
    /// the PC is in max mode: the flame is lit
    max: bool,
    /// does this app fit the open PC's Vabrik (fit.rs)
    app_fit: AppFit,
    /// the / commands of a place, as the PC told them, and the one on its way (ask.rs)
    cmds: Option<(String, Vec<Value>)>,
    /// they did not come: not asked for again before then
    cmds_at: f64,
    cmd_text: String,
    /// what fits behind an @ or a $ in the box: what was asked for, and the answer (ask.rs)
    named: (String, Vec<Value>),
    answered: HashSet<String>,
    /// cards whose long command is shown to its end
    whole: HashSet<String>,
    /// cards in everyday words whose command is shown (plain.rs)
    opened: HashSet<String>,
    busy: HashSet<String>,
    shots: Option<Shots>,
    /// the show-room's state that is on the screen
    #[cfg(not(target_os = "android"))]
    last_scene: Option<usize>,
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}
/// an answer failed: its card is shown again, unless the PC says it is no longer open (true: someone else was first)
fn unanswer(answered: &mut HashSet<String>, req: &str, e: &str) -> bool {
    let gone = e == "no such approval" || e.ends_with("is already answered.");
    if !gone {
        answered.remove(req);
    }
    gone
}
pub(crate) fn one_line(t: &str, n: usize) -> String {
    let t: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n { format!("{}...", t.chars().take(n).collect::<String>()) } else { t }
}
fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
fn ago(ms: u64) -> String {
    let d = now_ms().saturating_sub(ms) / 1000;
    match d {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", d / 60),
        3600..=86399 => format!("{} h ago", d / 3600),
        _ => format!("{} d ago", d / 86400),
    }
}
fn js(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        x => x.to_string(),
    }
}

/// what a push from the PC says to an owner who put the phone away: that their message is answered, or that something waits
pub(crate) fn away(e: &Value) -> Option<(String, String)> {
    if s(e, "ev") != "answered" {
        return notice(e);
    }
    let about = if s(e, "about").is_empty() { "Your files".to_string() } else { s(e, "about").to_string() };
    Some((if e["failed"] == json!(true) { "No answer this time" } else { "Your answer is ready" }.into(), about))
}
/// what a push from the PC says to the owner, if it is one that waits for them: title and text
fn notice(e: &Value) -> Option<(String, String)> {
    match s(e, "ev") {
        "card" => {
            let c = &e["card"];
            let who = if s(c, "projectName").is_empty() { "A chat" } else { s(c, "projectName") };
            let what = one_line(s(c, "what"), 80);
            let does = match s(c, "tool").to_lowercase().as_str() {
                // (through Google comes no more than what it is about, and of a folder that stays on the PC not even that)
                "" if what.is_empty() => return Some((who.into(), "waits for your yes or no".into())),
                "" => "asks:".to_string(),
                "bash" | "run" | "shell" => "wants to run".to_string(),
                "write" | "edit" | "multiedit" => "wants to change".to_string(),
                "read" => "wants to read".to_string(),
                "ask_owner" => "asks:".to_string(),
                "schedule" => "wants to plan for later:".to_string(),
                "apps" => "wants to do this:".to_string(),
                "screen" => "wants to use this PC:".to_string(),
                "skill" => "wants to save a skill:".to_string(),
                "swarm" => "wants to start a big round:".to_string(),
                "team_plan" => "wants to work with this team:".to_string(),
                t => format!("asks to use {}:", t),
            };
            Some((who.into(), format!("{} {}", does, what)))
        }
        "hidden_card" => Some(("A project".into(), "that is only shown on the PC waits for you there".into())),
        "escalation" => {
            let x = &e["escalation"];
            let t = s(x, "text");
            // (a team's work that ended before it was done asks nothing: the PC's halts.rs)
            let (does, t) = if s(x, "kind") == "checkin" { ("can be tried", t) } else if s(x, "kind") == "stopped" { ("stopped early", t.strip_prefix("The work stopped before it was done. ").unwrap_or(t)) } else { ("asks", t) };
            let what = one_line(t, 90);
            // (of a folder that stays on the PC there are no words)
            let text = if what.is_empty() { if s(x, "kind") == "checkin" { "has something you can try".into() } else { "waits for your answer".into() } } else { format!("{}: {}", does, what) };
            Some((if s(x, "projectName").is_empty() { "A chat" } else { s(x, "projectName") }.into(), text))
        }
        _ => None,
    }
}

/// the name of a level of effort
fn level(l: &str) -> String {
    match l {
        "off" | "none" => "Off".into(),
        "minimal" => "Least".into(),
        "low" => "Low".into(),
        "medium" => "Medium".into(),
        "high" => "High".into(),
        "xhigh" => "Extra".into(),
        "max" => "Max".into(),
        "" => String::new(),
        x => capital(x),
    }
}
/// a role's name as a heading
fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// a model's name where its maker is clear anyway
fn short_model(l: &str) -> &str {
    l.strip_prefix("Claude ").unwrap_or(l)
}

impl PhoneApp {
    pub fn new(ctx: egui::Context, plat: Platform, shots: Option<Shots>) -> PhoneApp {
        plat.look_for_motion();
        let store = Store::new(plat.data.clone());
        let columns = store.columns();
        let keys = store.keys();
        let pc = store.pc();
        crate::theme::wear(&ctx, store.look());
        let c2 = ctx.clone();
        let p2 = plat.clone();
        let heard = move |pc: &str, e: &Value| bell::heard(&p2, pc, e);
        let p3 = plat.clone();
        let greeted: Greeted = Arc::new(move |pc, hello, call| {
            if let Some(g) = &p3.google {
                crate::push::greeted(&p3.book(), &**g, pc, hello, now_ms(), call);
            }
        });
        let p4 = plat.clone();
        let net = Net::start(keys.clone(), pc.clone(), Ears { heard: Arc::new(heard), greeted }, Box::new(move || p4.in_back()), Arc::new(move || c2.request_repaint()));
        let screen = if pc.is_some() && shots.is_none() { Screen::Home } else { Screen::Pair };
        let (pair_addr, pair_code) = shots.as_ref().map(Shots::pairs_with).unwrap_or_default();
        let addr_edit = pc.as_ref().map(|p| p.addr.clone()).unwrap_or_default();
        let (pcs, name_edit, stranger) = (store.pcs(), store.name(), store.stranger());
        let (could, drafts) = (store.could(), pc.as_ref().filter(|_| shots.is_none()).map(|p| store.drafts(&p.public)).unwrap_or_default());
        let saves = saves::Saves::new(&plat.data);
        let mut app = PhoneApp {
            ctx,
            plat,
            store,
            keys,
            net,
            pc,
            pcs,
            name_edit,
            wide: false,
            beside: false,
            columns,
            conn: Conn::Connecting,
            could,
            screen,
            back: vec![],
            turned: 0.0,
            drawer: false,
            sheet: None,
            signs: None,
            sheet_off: false,
            sheet_at: 0.0,
            workers: Default::default(),
            board_only: None,
            near: Default::default(),
            maker: String::new(),
            pair_addr,
            pair_code,
            pair_relay: false,
            pair_busy: false,
            pair_err: None,
            compare: None,
            projects: None,
            sessions: HashMap::new(),
            needs: None,
            catalog: None,
            boards: HashMap::new(),
            timelines: HashMap::new(),
            nth: 0,
            part: Default::default(),
            part_new: None,
            part_hold: Default::default(),
            pages: HashMap::new(),
            works: HashMap::new(),
            diffs: HashMap::new(),
            teams: HashMap::new(),
            plans: HashMap::new(),
            sets: HashMap::new(),
            archive: false,
            set_asked: 0.0,
            set_sure: None,
            set_find: String::new(),
            set_open: HashSet::new(),
            look_was: None,
            swatches: Default::default(),
            found: None,
            tx: None,
            early: vec![],
            errors: HashMap::new(),
            read: HashMap::new(),
            pics: Default::default(),
            saves,
            speech: Default::default(),
            drafts_kept: (drafts.clone(), None),
            drafts,
            typed: HashMap::new(),
            numbers: HashMap::new(),
            number: 0,
            refused: vec![],
            new_from: None,
            took: None,
            picks: HashMap::new(),
            at: None,
            mode: Mode::Say,
            esc_text: HashMap::new(),
            try_rev: HashMap::new(),
            ticked: HashMap::new(),
            addr_edit,
            field: String::new(),
            team_aim: None,
            query: String::new(),
            query_at: 0.0,
            stranger,
            looks: None,
            files: Default::default(),
            open: HashSet::new(),
            spot: None,
            to_end: false,
            at_top: false,
            at_end: true,
            room: f32::INFINITY,
            stood: (0.0, false),
            told_off: false,
            focus: false,
            spots: Default::default(),
            toast: None,
            banner: None,
            forget_at: None,
            max: false,
            app_fit: AppFit::default(),
            cmds: None,
            cmds_at: 0.0,
            cmd_text: String::new(),
            named: Default::default(),
            answered: HashSet::new(),
            whole: HashSet::new(),
            opened: HashSet::new(),
            busy: HashSet::new(),
            shots,
            #[cfg(not(target_os = "android"))]
            last_scene: None,
        };
        #[cfg(not(target_os = "android"))]
        if app.shots.as_ref().is_some_and(|x| x.show) {
            app.net.send(Cmd::Use(None));
            app.show_open();
            return app;
        }
        if app.shots.is_some() {
            // the screenshot run always pairs afresh
            app.net.send(Cmd::Use(None));
            app.pc = None;
            app.pcs.clear();
        }
        app
    }
    fn now(&self) -> f64 {
        self.ctx.input(|i| i.time)
    }
    /// does the open PC's Vabrik know this? (one from before it does not). Without a link: what it knew the last time
    fn can(&self, what: &str) -> bool {
        let l = if let Conn::Up { can, .. } = &self.conn { can } else { &self.could };
        l.iter().any(|x| x == what)
    }
    /// what is written in the boxes, on this phone too: Android may end the app at any time, and another PC may be opened.
    /// Within a second, or at once when the app is no longer the one that is looked at
    fn drafts_tick(&mut self, now: f64, looked_at: bool) {
        if self.shots.is_some() || self.drafts == self.drafts_kept.0 {
            self.drafts_kept.1 = None;
            return;
        }
        let since = *self.drafts_kept.1.get_or_insert(now);
        if looked_at && now - since < 1.0 {
            return self.ctx.request_repaint_after(std::time::Duration::from_millis(1100));
        }
        self.drafts_keep();
    }
    fn drafts_keep(&mut self) {
        if let Some(p) = self.pc.as_ref().filter(|_| self.shots.is_none() && self.drafts != self.drafts_kept.0) {
            self.store.set_drafts(&p.public, &self.drafts);
            self.drafts_kept = (self.drafts.clone(), None);
        }
    }
    /// what the store knows of the open PC: what is still written in its boxes, and what it could do
    fn drafts_open(&mut self) {
        self.could = self.store.could();
        self.drafts = self.pc.as_ref().filter(|_| self.shots.is_none()).map(|p| self.store.drafts(&p.public)).unwrap_or_default();
        self.drafts_kept = (self.drafts.clone(), None);
    }
    /// words for a box in which something may stand already: they come under it
    fn draft_add(&mut self, place: &str, t: &str) {
        let d = self.drafts.entry(place.into()).or_default();
        *d = [d.trim(), t.trim()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("\n\n");
    }
    /// ... and words that were in it before: over what was written since
    fn draft_back(&mut self, place: &str, t: &str) {
        let d = self.drafts.entry(place.into()).or_default();
        *d = [t.trim(), d.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("\n");
    }
    /// what the next message is meant to be. A question for the web has a box of its own: what is written goes along
    fn set_mode(&mut self, m: Mode) {
        let old = self.place();
        self.mode = m;
        if let (Some(a), Some(b)) = (old, self.place()) {
            if a != b && let Some(t) = self.drafts.remove(&a) {
                self.draft_add(&b, &t);
            }
        }
    }

    // ---------------------------------------------------------------- navigation and loading
    fn turn(&mut self, s: Screen) {
        if self.screen != s {
            if self.screen == Screen::Colours {
                self.swatches.clear();
            }

            self.turned = self.now();
            self.set_mode(Mode::Say);
            self.at_end = true;
            // the keyboard goes with the page it was for
            self.ctx.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
        }
        self.screen = s;
        self.drawer = false;
        self.sheet_off = true;
        if !matches!((&self.spot, &self.screen), (Some(x), Screen::Session(sid)) if x.sid == *sid) {
            self.spot = None;
        }
    }
    fn go(&mut self, s: Screen) {
        if self.screen != s {
            let old = self.screen.clone();
            if matches!(s, Screen::Timeline(_)) {
                (self.nth, self.part, self.part_new) = (0, Default::default(), None);
            }
            self.turn(s);
            if old != Screen::Pair {
                self.back.push(old);
            }
            if self.back.len() > 20 {
                self.back.remove(0);
            }
        }
        self.drawer = false;
        self.load();
    }
    /// from the menu: back leads home from there
    fn go_root(&mut self, s: Screen) {
        self.back.clear();
        if !matches!(s, Screen::Home | Screen::Pair) && self.pc.is_some() {
            self.back.push(Screen::Home);
        }
        self.turn(s);
        self.load();
    }
    fn go_back(&mut self) {
        // (is this the PC that was meant? Nothing goes on before that is answered)
        if self.compare.is_some() {
            return;
        }
        if let Some(s) = self.back.pop() {
            self.turn(s);
            self.load();
        }
    }
    /// a new chat: the start page, with nothing chosen and the cursor in the box
    fn new_chat(&mut self) {
        self.at = None;
        self.go_root(Screen::Home);
        self.focus = true;
    }
    /// ask the PC for what the current screen shows
    fn load(&mut self) {
        // (without a link too: what one chat is called, and may be stopped or deleted as, never stands over another)
        if let Screen::Session(sid) = &self.screen && self.tx.as_ref().is_some_and(|t| t.sid != *sid) {
            self.tx = None;
        }
        if !matches!(self.conn, Conn::Up { .. }) {
            return;
        }
        let ask = |tag: String, op: &str, a: Value| self.net.call(&tag, op, a);
        match self.screen.clone() {
            Screen::Home | Screen::Chats => {
                ask("projects".into(), "projects", json!({}));
                ask("sessions:".into(), "sessions", json!({}));
                ask("needs".into(), "needs", json!({}));
            }
            Screen::Project(pid) => {
                ask(format!("sessions:{}", pid), "sessions", json!({"pid": pid}));
                ask("projects".into(), "projects", json!({}));
                if self.can("team") {
                    ask(format!("team:{}", pid), "team", json!({"pid": pid}));
                }
            }
            Screen::Session(sid) => {
                self.early.clear();
                let mut a = json!({"sid": sid, "watch": true});
                if let Some(x) = self.spot.as_ref().filter(|x| x.sid == sid) {
                    a["spot"] = json!({"pid": x.pid, "n": x.n});
                }
                ask(format!("transcript:{}", sid), "transcript", a);
                // (a notice led right here: which cards are those of its helpers stands in the lists)
                if !self.sessions.contains_key("") {
                    ask("sessions:".into(), "sessions", json!({}));
                }
            }
            Screen::Needs => ask("needs".into(), "needs", json!({})),
            Screen::Board(pid) => ask(format!("board:{}", pid), "board", json!({"pid": pid})),
            Screen::Timeline(pid) => {
                ask(format!("timeline:{}", pid), "timeline", self.timeline_ask(&pid));
                // (a press on a lane shows what that one did)
                if self.can("team") && !self.teams.contains_key(&pid) {
                    ask(format!("team:{}", pid), "team", json!({"pid": pid}));
                    ask(format!("sessions:{}", pid), "sessions", json!({"pid": pid}));
                }
            }
            Screen::Pages(pid) => ask(format!("pages:{}", pid), "pages", json!({"pid": pid})),
            Screen::Changes(pid) => ask(format!("work:{}", pid), "work", json!({"pid": pid})),
            Screen::Change(pid, id) => {
                ask(format!("diff:{}|{}", pid, id), "work_diff", json!({"pid": pid, "id": id}));
                // (its buttons are those of the list)
                ask(format!("work:{}", pid), "work", json!({"pid": pid}));
            }
            Screen::Team(pid) => {
                ask(format!("team:{}", pid), "team", json!({"pid": pid}));
                ask(format!("sessions:{}", pid), "sessions", json!({"pid": pid}));
            }
            Screen::Plan(id) => ask(format!("plan:{}", id), "plan", json!({"id": id})),
            Screen::Set(page, pid) => {
                self.set_asked = self.now();
                self.net.call(&format!("setp:{}", settings::place(&page, &pid)), "set_page", json!({"page": page, "pid": pid}));
            }
            // (words that came with a command, or were looked for without a link)
            Screen::Search if !self.query.trim().is_empty() && (self.found.is_none() || self.errors.contains_key(&format!("search:{}", self.query))) => self.query_at = self.now().max(0.001),
            // (one that was put away for others since)
            Screen::Read(k) if !self.read.contains_key(&k) => {
                let mut l = k.splitn(3, '|');
                let (whose, id, n) = (l.next().unwrap_or(""), l.next().unwrap_or(""), l.next().and_then(|n| n.parse().ok()).unwrap_or(0));
                self.open_page(whose, id, n, "");
            }
            Screen::Pc | Screen::Pair | Screen::Search | Screen::Read(_) | Screen::Colours => {}
        }
        if let Some(p) = self.place() {
            self.files_ask(&p);
        }
        // the lists beside the page
        if self.beside && !matches!(self.screen, Screen::Home | Screen::Chats) {
            self.lists();
        }
        if !matches!(self.screen, Screen::Session(_)) {
            self.net.call("-", "unwatch", json!({}));
        }
    }
    fn lists(&self) {
        if self.archive {
            self.net.call("sessions:archived", "sessions", json!({"archived": true}));
        }
        self.net.call("projects", "projects", json!({}));
        self.net.call("sessions:", "sessions", json!({}));
    }
    fn toast(&mut self, t: impl Into<String>, ok: bool) {
        self.toast = Some((t.into(), ok, self.now()));
    }
    fn open_sheet(&mut self, s: Sheet) {
        self.ctx.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
        self.sheet = Some(s);
        self.sheet_off = false;
        self.sheet_at = self.now();
        self.near = Default::default();
        self.maker.clear();
    }
    /// ask for something to be done; its answer comes back under `key`
    fn act(&mut self, key: &str, op: &str, mut a: Value) {
        self.busy.insert(key.to_string());
        if matches!(op, "send" | "chat_new" | "new_session" | "plan_new" | "research_ask" | "board_add") {
            // (its files get new numbers of their own when they are sent anew)
            let says = format!("{} {}{}{} {}", op, s(&a, "text"), s(&a, "title"), s(&a, "q"), a["files"].as_array().map_or(0, |l| l.len()));
            if self.numbers.get(key).is_none_or(|x| x.0 != says) {
                self.number += 1;
                self.numbers.insert(key.into(), (says, format!("{}-{}", now_ms(), self.number)));
            }
            a["once"] = json!(self.numbers[key].1);
        }
        self.net.call(&format!("act:{}", key), op, a);
    }
    /// the PC did not take what was written in a sheet: what stood there before stands there again, and the sheet comes back with the words
    fn words_refused(&mut self, sh: Sheet, text: String, was: Value) {
        match &sh {
            Sheet::Rename(sid) => {
                if let Some(t) = self.tx.as_mut().filter(|t| t.sid == *sid) {
                    t.title = js(&was);
                }
            }
            Sheet::Words(page, pid, key) => {
                if let Some(i) = self.set_line(&settings::place(page, pid), key) {
                    i["value"] = was;
                }
            }
            _ => {}
        }
        self.refused.push((sh, text));
    }
    /// what a page showed does not stay when the PC says that it is not there (any more): nothing on it could be done
    fn drop_old(&mut self, kind: &str, key: &str) {
        let m = match kind {
            "transcript" => {
                if self.tx.as_ref().is_some_and(|t| t.sid == key) {
                    self.tx = None;
                }
                return;
            }
            "sessions" if !key.is_empty() => &mut self.sessions,
            "board" => &mut self.boards,
            "timeline" => &mut self.timelines,
            "pages" => &mut self.pages,
            "work" => &mut self.works,
            "diff" => &mut self.diffs,
            "team" => &mut self.teams,
            "plan" => &mut self.plans,
            "setp" => &mut self.sets,
            _ => return,
        };
        m.remove(key);
    }

    // ---------------------------------------------------------------- messages from the link
    fn on_msg(&mut self, m: Msg) {
        match m {
            Msg::Paired(r) => {
                self.pair_busy = false;
                match r {
                    Ok(p) => {
                        self.store.save_pc(&p);
                        self.store.known();
                        self.stranger = false;
                        self.clear();
                        self.net.send(Cmd::Use(Some(p.clone())));
                        self.addr_edit = p.addr.clone();
                        self.compare = Some(p.clone());
                        self.pc = Some(p);
                        self.pcs = self.store.pcs();
                        self.pair_code.clear();
                        self.pair_err = None;
                        self.drafts_open();
                        // (the question about its key is on that page, wherever the owner is by now)
                        self.go_root(Screen::Pair);
                    }
                    Err(e) => self.pair_err = Some(e),
                }
            }
            // from a PC that is not the open one any more
            Msg::Learned(p) if self.pc.as_ref().is_none_or(|x| x.public != p.public) => {}
            Msg::Reply { of, .. } | Msg::Ev(_, of) | Msg::File { of, .. } if of != self.net.turn() => {}
            Msg::Learned(p) => {
                self.store.save_pc(&p);
                self.addr_edit = p.addr.clone();
                self.pc = Some(p);
                self.pcs = self.store.pcs();
            }
            Msg::State(c) => {
                let up = matches!(c, Conn::Up { .. }) && !matches!(self.conn, Conn::Up { .. });
                if let (Conn::Up { can, .. }, Some(p)) = (&c, &self.pc) {
                    if self.could != *can {
                        self.could = can.clone();
                        self.store.set_could(&p.public, can);
                    }
                }
                self.conn = c;
                if up {
                    (self.cmds, self.named) = Default::default();
                    self.errors.retain(|_, e| !crate::net::lost(e));
                    self.pics.again();
                    self.saves_back();
                    self.load();
                    self.files_back();
                    self.net.call("needs", "needs", json!({}));
                    if self.can("chats") {
                        self.net.call("catalog", "catalog", json!({"all": true, "choose": true}));
                    }
                }
            }
            Msg::Reply { tag, r, .. } => self.on_reply(tag, r),
            Msg::File { n, r, .. } => self.on_step(n, r),
            Msg::Ev(e, _) => self.on_event(e),
            Msg::Look(v) => self.wear(&v),
            Msg::App(v) => self.on_app(&v),
        }
    }
    fn on_reply(&mut self, tag: String, r: Result<Value, String>) {
        let (kind, key) = tag.split_once(':').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((tag.clone(), String::new()));
        match kind.as_str() {
            "hello" => return,
            "files" => return self.on_files(&key, r),
            "pic" => return self.on_pic(&key, r),
            "save" => return self.on_save(&key, r),
            "page" => return self.on_page(&key, r),
            "hear" => return self.on_heard(&key, r),
            "speak" => return self.on_spoken(&key, r),
            _ => {}
        }
        if kind == "act" {
            let ok = r.as_ref().is_ok_and(|v| !v["ask"].is_string());
            // (without an answer it keeps its number: the PC may have done it)
            if r.is_ok() {
                self.numbers.remove(&key);
            }
            if let Some(text) = self.files_sent(&key, ok) {
                // it did not go: the words are back in the box, before what was typed since
                let place = key.split_once('@').map(|(_, p)| p.to_string()).unwrap_or_default();
                self.draft_back(&place, &text);
                if let Some(t) = self.tx.as_mut().filter(|t| place.strip_prefix("sid:") == Some(t.sid.as_str())) {
                    t.sent = None;
                }
            }
            let words = self.typed.remove(&key);
            if let (Some((sh, text, was)), true) = (words, r.is_err()) {
                self.words_refused(sh, text, was);
            }
        }
        let v = match r {
            Ok(v) => {
                self.errors.remove(&tag);
                v
            }
            Err(e) => {
                if kind == "act" || kind == "set" {
                    self.busy.remove(&key);
                    if let Some(p) = key.strip_prefix("command@").or(key.strip_prefix("run@")) {
                        self.command_back(p);
                    }
                    let gone = unanswer(&mut self.answered, &key, &e);
                    self.toast(if gone { "That was already answered.".into() } else if e.starts_with("send failed") { "The PC is not connected.".into() } else { e }, false);
                    self.net.call("needs", "needs", json!({}));
                    // what was changed here before the PC agreed is as it was
                    if kind == "set" || key.starts_with("team@") || key.starts_with("setdo@") {
                        self.load();
                    }
                    if let Some(l) = self.look_was.take().filter(|_| key == "look") {
                        self.wear(&l.json());
                    }
                } else if kind != "-" {
                    match kind.as_str() {
                        "commands" => (self.cmds, self.cmds_at) = (None, self.now() + 3.0),
                        "search" if self.looks.as_ref() == Some(&key) => self.looks = None,
                        _ => {}
                    }
                    if !crate::net::lost(&e) {
                        self.drop_old(&kind, &key);
                    }
                    self.errors.insert(tag, e);
                }
                return;
            }
        };
        match kind.as_str() {
            "projects" => {
                // the one that is open may have been deleted, at the PC or by another phone
                let open = if let Screen::Project(p) = &self.screen { self.project(p).map(|_| p.clone()) } else { None };
                self.projects = Some(v);
                if open.is_some_and(|p| self.project(&p).is_none()) {
                    self.go_root(Screen::Home);
                    self.toast("That project is not there any more.", true);
                }
            }
            "needs" => {
                self.notices_left(&v);
                self.needs = Some(v);
                if !self.for_owner() && self.sheet == Some(Sheet::Needs) {
                    self.sheet_off = true;
                }
            }
            "catalog" => self.catalog = Some(v),
            "search" => {
                if key == self.query {
                    (self.found, self.looks) = (Some(v), None);
                }
            }
            // (of a chat that was left meanwhile: it is asked for again when it is opened)
            "transcript" => {
                if self.screen == Screen::Session(key) {
                    self.set_talk(&v);
                }
            }
            // (its maker is not in the project yet: until the yes the chat has the model from before)
            "set" if v["ask"].is_string() => {
                self.on_done(&format!("chatset@{}", key), &v);
                self.load();
            }
            "set" => {
                if let Some(t) = self.tx.as_mut().filter(|t| t.sid == key) {
                    t.set(&v);
                }
            }
            "sessions" => {
                self.notices_read(&v);
                self.sessions.insert(key, v);
            }
            "board" => _ = self.boards.insert(key, v),
            "timeline" => _ = self.timelines.insert(key, v),
            "pages" => _ = self.pages.insert(key, v),
            "work" => _ = self.works.insert(key, v),
            "diff" => _ = self.diffs.insert(key, v),
            "team" => _ = self.teams.insert(key, v),
            "plan" => _ = self.plans.insert(key, v),
            "setp" => _ = self.sets.insert(key, v),
            "commands" => {
                if let Some(c) = self.cmds.as_mut().filter(|c| c.0 == key) {
                    c.1 = v["list"].as_array().cloned().unwrap_or_default();
                }
            }
            "suggest" => {
                if let Some(t) = self.tx.as_mut().filter(|t| t.sid == key) {
                    t.suggested(&v);
                }
            }
            "names" if self.named.0 == key => self.named.1 = v["list"].as_array().cloned().unwrap_or_default(),
            "act" => self.on_done(&key, &v),
            _ => {}
        }
    }
    /// the PC did what it was asked to
    fn on_done(&mut self, key: &str, v: &Value) {
        self.busy.remove(key);
        self.esc_text.remove(key);
        self.try_rev.remove(key);
        self.ticked.remove(key);
        // the page as it is now, also while a yes is waited for
        if let Some(at) = key.strip_prefix("setdo@") {
            self.set_done(at, v);
        }
        // it wants a yes first
        if let Some(say) = v["ask"].as_str().filter(|_| v["yes"] != json!(true)) {
            let mut a = v["again"].clone();
            if a.is_object() {
                a["yes"] = json!(true);
                let op = if s(v, "op").is_empty() { "work_do" } else { s(v, "op") };
                self.open_sheet(Sheet::Ask(say.into(), op.into(), a, key.into(), s(v, "button").into()));
            }
            return;
        }
        if let Some(t) = v["toast"].as_str().filter(|t| !t.is_empty()) {
            self.toast(t.to_string(), true);
        }
        let what = key.split_once('@').map(|(a, _)| a).unwrap_or(key);
        // (after the first message, when the owner can see what a notice would be for)
        if matches!(what, "new" | "send") && self.store.first("notices") {
            self.plat.ask_notices();
        }
        match what {
            // (whoever has gone on meanwhile, or writes the next message already, stays there)
            "new" if self.place_now().as_deref() != key.split_once('@').map(|x| x.1) || self.place_now().and_then(|p| self.drafts.get(&p)).is_some_and(|d| !d.trim().is_empty()) => {
                if let Some(sid) = v["sid"].as_str() {
                    self.aloud_in(sid);
                }
                if v["sid"].is_string() || v["id"].is_string() {
                    self.toast(if v["sid"].is_string() { "Your new chat has begun. It is under Chats." } else { "Your plan is being made." }, true);
                }
            }
            "new" => {
                self.set_mode(Mode::Say);
                if let Some(sid) = v["sid"].as_str() {
                    let sid = sid.to_string();
                    self.aloud_in(&sid);
                    // (home stays behind it, whichever page the box was on)
                    self.go(Screen::Session(sid));
                } else if let Some(id) = v["id"].as_str() {
                    let id = id.to_string();
                    self.go(Screen::Plan(id));
                }
            }
            "setdo" => {}
            "chatset" => {
                let at = key.split_once('@').map_or("", |x| x.1);
                if let Some(t) = self.tx.as_mut().filter(|t| t.sid == at) {
                    t.set(v);
                }
            }
            "look" => self.look_was = None,
            // a dot of the timeline: to where that happened
            // (whoever has gone on to another page meanwhile stays there)
            "dot" if !matches!(&self.screen, Screen::Timeline(p) if key.split_once('@').and_then(|x| x.1.split_once('/')).is_some_and(|x| x.0 == p)) => {}
            "dot" => {
                let pid = key.split_once('@').and_then(|x| x.1.split_once('/')).map_or("", |x| x.0);
                self.spot = Some(chat::Spot { sid: s(v, "sid").into(), pid: pid.into(), n: v["n"].as_u64().unwrap_or(0), kind: s(v, "k").into(), say: s(v, "say").into(), came: None });
                self.go(Screen::Session(s(v, "sid").into()));
                self.to_end = false;
            }
            // (it had come before, and stands there already)
            "send" if v["again"] == json!(true) => {
                if let Some(t) = self.tx.as_mut().filter(|t| key.strip_prefix("send@sid:") == Some(t.sid.as_str())) {
                    t.sent = None;
                    self.load();
                }
            }
            // the chat hears of it by itself; loading it again would show the message twice on a PC without numbers
            "send" | "stop" => {}
            // (taken back to be changed: into the box only now, since it may have gone out a moment before)
            "queue" => {
                if let Some(place) = key.strip_prefix("queue@").and_then(|k| k.split_once('/')).map(|x| x.1.to_string()) {
                    self.draft_back(&place, s(v, "text"));
                    self.focus = self.place_now() == Some(place);
                }
            }
            "pause" => self.net.call("projects", "projects", json!({})),
            "command" => {
                let place = key.strip_prefix("command@").unwrap_or("").to_string();
                self.command_done(&place, v);
            }
            "project" => {
                if let Some(pid) = v["pid"].as_str() {
                    let pid = pid.to_string();
                    self.net.call("projects", "projects", json!({}));
                    let from = self.new_from.take();
                    if self.screen == Screen::Home {
                        self.set_where(Some(pid));
                    } else if from.is_none_or(|x| x == self.screen) {
                        self.go(Screen::Project(pid));
                    } else {
                        self.toast("Your new project is there. It is in the menu.", true);
                    }
                }
            }
            "gone" => {
                self.lists();
                if matches!(&self.screen, Screen::Session(x) if key.ends_with(x.as_str())) {
                    self.go_root(Screen::Home);
                }
            }
            "team" => {
                if let Some((_, pid)) = key.split_once('@') {
                    self.teams.insert(pid.into(), v.clone());
                }
            }
            _ => {
                self.net.call("needs", "needs", json!({}));
                if matches!(self.screen, Screen::Session(_)) {
                    self.lists();
                } else {
                    self.load();
                }
            }
        }
    }
    /// the PC's look, on the phone as well; one that says nothing new changes nothing
    fn wear(&mut self, v: &Value) {
        if v["max"].is_boolean() {
            self.max = v["max"] == json!(true);
        }
        let l = crate::palette::Look::from_json(v);
        if v.is_object() && l != crate::theme::look() {
            self.store.set_look(&l);
            crate::theme::wear(&self.ctx, l);
        }
    }
    fn on_event(&mut self, e: Value) {
        if let (Some((title, text)), false) = (notice(&e), e["told"] == json!(true)) {
            // not where the card itself is already in view
            let seen = match &self.screen {
                Screen::Needs | Screen::Home => true,
                // (it stands at the end of the chat: not for one who reads further up)
                Screen::Session(sid) => s(&e["card"], "sid") == sid && self.at_end,
                _ => self.sheet == Some(Sheet::Needs) && !self.sheet_off,
            };
            if !seen {
                self.banner = Some((format!("{} {}", title, text), self.now()));
            }
        }
        match s(&e, "ev") {
            "look" => self.wear(&e["look"]),
            "card" | "hidden_card" | "card_done" | "escalation" => self.net.call("needs", "needs", json!({})),
            "sessions" => {
                // lists changed on the PC: refresh what is on screen (not the chat: it streams)
                if !matches!(self.screen, Screen::Session(_)) {
                    self.load();
                } else {
                    self.net.call("needs", "needs", json!({}));
                    self.lists();
                }
            }
            "pages" | "work" | "team" | "plan" | "settings" | "model" if !matches!(self.screen, Screen::Session(_)) => self.load(),
            "tx" => {
                let x = &e["e"];
                // a message that waited for its model was stopped here: its words are in the box again
                if x["back"].is_object() && self.took.as_deref() == Some(s(x, "sid")) {
                    let sid = self.took.take().unwrap_or_default();
                    self.draft_back(&format!("sid:{}", sid), s(&x["back"], "text"));
                    if x["back"]["files"].as_array().is_some_and(|l| !l.is_empty()) {
                        self.toast("Your message is back in the box. Attach its files again before you send it.", true);
                    }
                }
                if let Some(t) = self.tx.as_mut() {
                    t.on(x);
                    // the chat went back (here, at the PC or on another device): it is read anew
                    if s(x, "t") == "rewound" && self.screen == Screen::Session(t.sid.clone()) {
                        self.load();
                    }
                }
                // (numbered events that overtook the picture they belong to)
                if x["seq"].is_u64() && self.early.len() < 4000 {
                    self.early.push(x.clone());
                }
            }
            _ => {}
        }
    }
    fn set_talk(&mut self, v: &Value) {
        let mut t = Talk::of(v).after(self.tx.take());
        for e in std::mem::take(&mut self.early) {
            t.on(&e);
        }
        let now = self.now();
        // (read again after a while without the PC: the place is where it is now, and nobody is taken there a second time)
        if let Some(x) = self.spot.as_mut().filter(|x| x.sid == t.sid) {
            let first = x.came.is_none();
            x.came = x.came.or(Some(now));
            if t.here.is_none() {
                self.spot = None;
            }
            if first && t.here.is_none() {
                self.toast(if t.far { "That is further back than this page goes. The PC's window shows it." } else { "That place is not in this chat any more." }, false);
            }
        }
        self.tx = Some(t);
    }

    // ---------------------------------------------------------------- what is known
    fn needs_count(&self) -> usize {
        let n = |k: &str| self.needs.as_ref().and_then(|n| n[k].as_array()).cloned().unwrap_or_default();
        n("cards").iter().filter(|c| !self.answered.contains(s(c, "reqId"))).count() + n("escalations").iter().filter(|e| !tries::is(e)).count()
    }
    /// is there anything to look at: what waits, what can be tried, or something of a project that is only shown on the PC
    fn for_owner(&self) -> bool {
        self.needs_count() > 0 || !self.tries().is_empty() || self.needs.as_ref().is_some_and(|n| n["hidden"].as_u64().unwrap_or(0) > 0)
    }
    /// what the lists say of a chat
    fn row_of(&self, sid: &str) -> Option<Value> {
        let l = self.sessions.values().flat_map(|v| v["list"].as_array().into_iter().flatten()).find(|x| s(x, "id") == sid);
        // (an archived one, or one that a notice opened, stands in none of them: what came with the chat says it then)
        l.or_else(|| self.tx.as_ref().filter(|t| t.sid == sid && t.row.is_object()).map(|t| &t.row)).cloned()
    }
    fn title(&self) -> String {
        match &self.screen {
            Screen::Pair if self.plat.pc => "Control another PC".into(),
            Screen::Pair => "Pair with your PC".into(),
            Screen::Home => String::new(),
            Screen::Chats => "Chats".into(),
            Screen::Search => "Search".into(),
            Screen::Project(pid) => self.project_name(pid),
            Screen::Session(sid) => self.tx.as_ref().filter(|t| t.sid == *sid).map(|t| t.title.clone()).or_else(|| self.row_of(sid).map(|x| s(&x, "title").to_string())).unwrap_or_default(),
            Screen::Needs => "Needs you".into(),
            Screen::Board(_) => "Board".into(),
            Screen::Timeline(_) => "Timeline".into(),
            Screen::Pages(_) => "Weaves".into(),
            Screen::Read(k) => self.read.get(k).map(|(_, c)| c.title.clone()).unwrap_or_default(),
            Screen::Changes(_) => "Changes".into(),
            Screen::Change(pid, id) => self.works.get(pid).and_then(|w| w["list"].as_array()?.iter().find(|x| s(x, "id") == id).map(|x| s(x, "title").to_string())).unwrap_or_else(|| "Change".into()),
            Screen::Team(_) => "Team".into(),
            Screen::Plan(_) => "Plan".into(),
            Screen::Pc => self.pc.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| "PC".into()),
            Screen::Set(page, pid) => self.sets.get(&settings::place(page, pid)).map(|v| s(v, "title").to_string()).unwrap_or_else(|| "Settings".into()),
            Screen::Colours => "Colours".into(),
        }
    }
    /// this chat is the work of a role or a subagent (talk.rs Worker): nothing is written there
    fn is_worker(&self, sid: &str) -> bool {
        self.workers.contains(sid) || self.tx.as_ref().is_some_and(|t| t.sid == sid && t.worker.is_some())
    }
    fn project(&self, pid: &str) -> Option<Value> {
        self.projects.as_ref()?["list"].as_array()?.iter().find(|x| s(x, "id") == pid).cloned()
    }
    fn project_name(&self, pid: &str) -> String {
        self.project(pid).map(|x| s(&x, "name").to_string()).unwrap_or_else(|| "Project".into())
    }
    fn pc_name(&self) -> String {
        self.pc.as_ref().map(|p| p.name.clone()).unwrap_or_else(|| "your PC".into())
    }
    fn pair(&mut self) {
        self.pair_busy = true;
        self.pair_err = None;
        if !self.name_edit.trim().is_empty() && self.shots.is_none() {
            self.store.set_name(&self.name_edit);
        }
        let mut addr = self.pair_addr.trim().to_string();
        if !self.pair_relay && !addr.contains(':') {
            addr = format!("{}:{}", addr, odlink::DEFAULT_PORT);
        }
        self.net.send(Cmd::Pair { addr, code: self.pair_code.clone(), name: self.store.name(), form: if self.plat.pc { "pc" } else { "phone" }, relay: self.pair_relay });
    }
    fn forget(&mut self) {
        self.unanswered();
        if let Some(p) = &self.pc {
            self.store.set_drafts(&p.public, &HashMap::new());
            (self.drafts, self.drafts_kept) = Default::default();
        }
        let (pc, last) = (self.pc_id(), self.pcs.len() < 2);
        self.saves.forget(&pc, last);
        self.notices_forget();
        self.store.forget_pc();
        self.pcs = self.store.pcs();
        let next = self.store.pc();
        self.open_pc(next);
    }
    /// open another paired PC's desk
    fn open_pc(&mut self, p: Option<PcPin>) {
        if let Some(p) = &p {
            self.store.save_pc(p);
            self.addr_edit = p.addr.clone();
        }
        self.clear();
        self.pc = p.clone();
        self.drafts_open();
        self.conn = if p.is_some() { Conn::Connecting } else { Conn::NoPc };
        self.net.send(Cmd::Use(p));
        self.go_root(if self.pc.is_some() { Screen::Home } else { Screen::Pair });
    }
    /// the link is made anew: what was on its way is answered no more. What was written is where it was written
    fn unanswered(&mut self) {
        for (key, text) in self.files_unsent() {
            self.draft_back(key.split_once('@').map_or("", |x| x.1), &text);
        }
        for (_, (sh, text, was)) in std::mem::take(&mut self.typed) {
            self.words_refused(sh, text, was);
        }
        if let Some(t) = self.tx.as_mut() {
            t.sent = None;
        }
        self.busy.clear();
        self.answered.clear();
    }
    /// nothing one PC sent may show under another
    fn clear(&mut self) {
        self.unanswered();
        self.drafts_keep();
        self.speech_away();
        self.refused.clear();
        self.new_from = None;
        self.took = None;
        self.archive = false;
        self.projects = None;
        self.needs = None;
        self.catalog = None;
        self.found = None;
        for m in [&mut self.sessions, &mut self.boards, &mut self.timelines, &mut self.pages, &mut self.works, &mut self.diffs, &mut self.teams, &mut self.plans, &mut self.sets] {
            m.clear();
        }
        self.tx = None;
        self.max = false;
        self.app_fit = AppFit::default();
        self.cmds = None;
        self.cmd_text.clear();
        self.named = Default::default();
        self.early.clear();
        self.read.clear();
        self.pics.clear();
        self.saves.clear();
        self.errors.clear();
        self.banner = None;
        self.sheet = None;
        self.drawer = false;
        self.esc_text.clear();
        self.try_rev.clear();
        self.ticked.clear();
        self.drafts.clear();
        self.picks.clear();
        self.at = None;
        self.mode = Mode::Say;
        self.query.clear();
        self.looks = None;
        self.files_clear();
    }
    /// what the pieces of the picture asked for: words for the clipboard, an address to open
    fn wishes(&mut self, ctx: &egui::Context) {
        let copied = egui::Id::NULL.with("copied");
        if ctx.data(|d| d.get_temp::<bool>(copied)).unwrap_or(false) {
            ctx.data_mut(|d| d.remove::<bool>(copied));
            self.toast("Copied", true);
        }
        #[cfg(target_os = "android")]
        {
            let l = ctx.output_mut(|o| std::mem::take(&mut o.commands));
            for c in l {
                let r = match c {
                    egui::OutputCommand::CopyText(t) => self.plat.copy(&t),
                    egui::OutputCommand::OpenUrl(u) => self.plat.open_url(&u.url),
                    _ => Ok(()),
                };
                if let Err(e) = r {
                    self.toast(e, false);
                }
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
fn save_png(file: &PathBuf, img: &egui::ColorImage) -> Result<(), String> {
    let [w, h] = img.resolution();
    let mut data = Vec::with_capacity(w * h * 4);
    for p in img.pixels().iter() {
        data.extend_from_slice(&p.to_srgba_unmultiplied());
    }
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let f = std::fs::File::create(file).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&data).map_err(|e| e.to_string())
}
#[cfg(target_os = "android")]
fn save_png(_file: &PathBuf, _img: &egui::ColorImage) -> Result<(), String> {
    Err("no screenshots on the phone".into())
}

impl eframe::App for PhoneApp {
    /// the screenshot run presses what it shows, as a finger would
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(sh) = self.shots.as_mut() {
            sh.input(ctx, raw);
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let show = self.shots.as_ref().is_some_and(|x| x.show);
        while let Ok(m) = self.net.rx.try_recv() {
            // (the show-room has no PC: what it shows comes from show.rs)
            if !show {
                self.on_msg(m);
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::BrowserBack) || (i.key_pressed(egui::Key::Escape) && (self.sheet.is_some() || self.drawer))) {
            // what lies on top goes first
            if self.sheet.is_some() && !self.sheet_off {
                self.sheet_off = true;
            } else if self.drawer {
                self.drawer = false;
            } else if self.back.is_empty() {
                self.plat.leave();
            } else {
                self.go_back();
            }
        }
        if self.pc.is_none() && self.screen != Screen::Pair {
            self.screen = Screen::Pair;
        }
        // a picture is opened on black, in every look
        let dark = crate::palette::light() && !matches!(self.sheet, Some(Sheet::Photo(..)));
        if self.signs.replace(dark) != Some(dark) {
            self.plat.light_look(dark);
        }
        self.files_tick(&ctx);
        self.saves_tick();
        self.speech_tick();
        self.frame(ui);
        let (now, looked_at) = ctx.input(|i| (i.time, i.focused));
        self.drafts_tick(now, looked_at);
        self.wishes(&ctx);
        if self.shots.is_some() {
            self.shots_tick(&ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a card vanishes when it is answered; if the answer did not get through it comes back, unless it is gone on the PC
    #[test]
    fn what_a_phone_that_was_put_away_says() {
        let a = |v: Value| away(&v);
        assert_eq!(a(json!({"ev": "answered", "sid": "s", "about": "Make a page", "failed": false})), Some(("Your answer is ready".into(), "Make a page".into())));
        assert_eq!(a(json!({"ev": "answered", "sid": "s", "about": "", "failed": true})), Some(("No answer this time".into(), "Your files".into())));
        // (in the app itself no banner: the chat's row shows it)
        assert_eq!(notice(&json!({"ev": "answered", "sid": "s", "about": "x"})), None);
        assert!(a(json!({"ev": "hidden_card"})).is_some() && a(json!({"ev": "sessions"})).is_none());
    }
    #[test]
    fn a_failed_answer_shows_the_card_again() {
        let mut a: HashSet<String> = ["r1".to_string(), "r2".to_string()].into();
        assert!(!unanswer(&mut a, "r1", "no answer from the PC in time"));
        assert!(!a.contains("r1") && a.contains("r2"));
        assert!(unanswer(&mut a, "r2", "no such approval"));
        assert!(a.contains("r2"));
        assert!(!unanswer(&mut a, "r2", "This card is being answered on another device now."));
        assert!(a.is_empty());
    }
}
