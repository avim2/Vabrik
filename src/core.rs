// The backend: one state (Core) behind a mutex, worker threads per child process, and an event channel to the UI.
// Every former HTTP route is a blocking method on `Shared`; the UI calls them from worker threads (see ui::App::op).
use crate::cards::{card_view, fit_level, levels_of, load_cards};
use crate::chain::Chains;
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

pub type Backend = Arc<Shared>;
pub type Notify = Arc<dyn Fn() + Send + Sync>;

/// one start of a chat's program at a time. Two at once, the window that opens a new chat and its first message, made two programs
/// of one chat: the first got the message, and the second, which had not heard it, all that came after
pub(crate) struct Opening<'a>(&'a (Mutex<HashSet<String>>, Condvar), String);
impl<'a> Opening<'a> {
    fn wait(all: &'a (Mutex<HashSet<String>>, Condvar), id: &str) -> Opening<'a> {
        let mut l = all.0.lock().unwrap_or_else(|e| e.into_inner());
        while l.contains(id) {
            l = all.1.wait(l).unwrap_or_else(|e| e.into_inner());
        }
        l.insert(id.into());
        Opening(all, id.into())
    }
}
impl Drop for Opening<'_> {
    fn drop(&mut self) {
        self.0.0.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
        self.0.1.notify_all();
    }
}

pub struct Shared {
    pub cfg: LiveCfg,
    pub core: Mutex<Core>,
    tx: Mutex<Sender<Value>>,
    notify: Mutex<Option<Notify>>,
    sessions_sched: AtomicBool,
    /// the chats whose program is being started now (Opening)
    opening: (Mutex<HashSet<String>>, Condvar),
    /// chats whose waiting message has a thread that sees to it (chats.rs, chat_start)
    pub(crate) goers: Mutex<HashSet<String>>,
    pub(crate) chain_sched: AtomicBool,
    pub quitting: AtomicBool,
    pub sched: crate::sched::SchedBox,
    /// per project: writer slots (non-git folders: one writer at a time) and running copies per role
    pub slots: crate::projects::Slots,
    /// every process id this app started (Pi children, model servers): tests check they are all gone
    pub spawned: Mutex<Vec<u32>>,
    /// the Claude Code CLI's sign-in state (claude.rs), checked in the background
    pub claude: Mutex<Value>,
    /// the other accounts of Claude's on this PC (accounts.rs)
    pub(crate) accounts: crate::accounts::Here,
    /// the Antigravity CLI's sign-in state (gemini.rs), and its gate canary (once per app run)
    pub gemini: Mutex<Value>,
    pub gemini_canary: Mutex<Option<Result<String, String>>>,
    /// the Codex CLI's sign-in state (codex.rs)
    pub codex: Mutex<Value>,
    /// the Devin CLI's sign-in state (devin.rs)
    pub devin: Mutex<Value>,
    /// open secrets cards (egress.rs): request id -> the waiting check
    pub sec_waits: Mutex<HashMap<String, Sender<String>>>,
    /// per chat and maker, by fingerprint: what the owner let go there, and what the chat was told about (egress.rs)
    pub sec_gone: Mutex<HashMap<String, HashSet<String>>>,
    /// what the owner kept back in a chat without a project, and one lock per project for the card about its files
    pub sec_kept: Mutex<HashMap<String, HashSet<String>>>,
    /// the exam that is going on (exam.rs); null: none
    pub(crate) exam: Mutex<Value>,
    pub sec_gate: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    pub sec_told: Mutex<HashMap<String, HashSet<String>>>,
    /// per chat: how many cards the owner said yes to by hand (freedom.rs offers Auto after some)
    pub by_hand: Mutex<HashMap<String, usize>>,
    /// what the egress log last said per folder (instruction files, withheld files): logged again only when it changes
    pub egress_seen: Mutex<HashMap<String, String>>,
    /// long runs (runs.rs): power state, keep-awake, away tracking
    pub runs: crate::runs::RunsBox,
    /// the run timeline (timeline.rs): line numbers, open approval cards, scheduler waiters
    pub tl: crate::timeline::TlBox,
    /// multi-PC nodes (nodes.rs): identity, listening, pairing code, what paired PCs advertised, remote runs
    pub nodes: crate::nodes::NodesBox,
    /// the owner's phones connected now (phone.rs): every event is offered to them, filtered per phone
    pub phones: crate::phone::PhoneHub,
    /// questions asked in a terminal (ask.rs)
    pub asks: crate::ask::AskBox,
    /// what began to wait for the owner, and chats whose hooks run (hooks.rs)
    pub(crate) hook_waits: Mutex<Vec<(String, String, u64)>>,
    pub(crate) hook_busy: Mutex<Vec<String>>,
    /// films whose still is to be made (made.rs)
    pub(crate) films: crate::made::Films,
    /// connected services: connect.rs
    pub(crate) links: crate::connect::Links,
    pub(crate) screen: crate::screen::Now,
    pub(crate) web: crate::web::Now,
    pub(crate) screens: crate::termdesk::Screens,
    /// the model that plays the tutorial's team
    pub practice: crate::practice::Practice,
    /// the way out to paid services
    pub service: crate::service::Desk,
    #[cfg(feature = "voice")]
    pub phone_voice: crate::phonevoice::PhoneVoice,
    /// what goes to the owner's phone through Google, if they set that up (notices.rs)
    pub notices: crate::notices::Notices,
    /// keeping the engine, the CLIs and the models current (updates.rs)
    pub updates: crate::updates::UpdBox,
    /// Vabrik's own new versions (renew.rs)
    pub renew: crate::renew::RenewBox,
    pub research: crate::research::ResearchBox,
    /// projects whose architect is changing its team right now (autoteam.rs)
    pub(crate) team_at: Mutex<std::collections::HashSet<String>>,
    /// chats from other programs on this PC (bring.rs)
    pub(crate) bring: crate::bring::BringBox,
    /// the last number given to an event of a chat ("seq"): it starts at the clock, so it goes on growing after a restart
    pub(crate) txseq: AtomicU64,
    /// when the owner last changed the level at which a chat is summed up (context.rs)
    pub(crate) room_at: AtomicU64,
    /// one write at a time of what Settings shows (options.rs)
    pub(crate) options_gate: Mutex<()>,
    /// chats whose cap was changed, and when: a child from before that has the old size (context.rs)
    pub(crate) cap_at: Mutex<HashMap<String, u64>>,
    /// the local models' names by card id and by the name their server knows them by (chats.rs)
    pub(crate) card_names: Mutex<HashMap<String, String>>,
}
/// events that build up a chat on the screen. Each carries a number, and a transcript says up to which number it holds them
/// ("seq", chats.rs): whoever loads a chat while it goes on shows nothing twice
pub const NUMBERED: [&str; 8] = ["user", "msg_start", "delta", "msg_end", "toolcall", "tool_start", "tool_end", "working"];

/// what a model's program is to hear goes over a thread of its own. Whoever speaks to it holds the core's lock, and a program that does not
/// read just then (its own answer fills the way out, or it hangs) would hold up all of Vabrik with it. The lines go in the order in which
/// they were said; when nobody has anything to say any more, the program hears the end (close_live)
struct Mail(Sender<Vec<u8>>);
impl Mail {
    fn to(mut w: impl Write + Send + 'static) -> Box<dyn Write + Send> {
        let (tx, rx) = channel::<Vec<u8>>();
        std::thread::spawn(move || {
            for b in rx {
                if w.write_all(&b).and_then(|_| w.flush()).is_err() {
                    return;
                }
            }
        });
        Box::new(Mail(tx))
    }
}
impl Write for Mail {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.send(b.to_vec()).map(|_| b.len()).map_err(|_| std::io::ErrorKind::BrokenPipe.into())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// what a Pi child is for: a plain session, a project's architect (the owner's chat; "orchestrator" when it has no
/// dispatcher), the architect's dispatcher, or a sub-agent run by either
#[derive(Clone, Debug, PartialEq)]
pub enum LiveKind {
    Plain,
    /// a question of the Research page (research.rs): a chat with its own child, no project and no tools but the web
    Research,
    Orch { pid: String },
    /// parent = the architect's session id, sub = the dispatcher's own sub-agent record
    Disp { pid: String, parent: String, sub: String },
    Sub { pid: String, sub: String, parent: String },
}
impl LiveKind {
    /// children an owner does not chat with (sub-agents and the dispatcher): not session rows, not closed when idle
    pub fn is_worker(&self) -> bool {
        matches!(self, LiveKind::Sub { .. } | LiveKind::Disp { .. })
    }
    /// the record with its limits, its policies and the log of what it sent to a cloud: its project's, or the one that all
    /// chats without a project share (chats.rs). A research chat has rules of its own
    pub fn record(&self) -> Option<&str> {
        match self {
            LiveKind::Orch { pid } | LiveKind::Disp { pid, .. } | LiveKind::Sub { pid, .. } => Some(pid),
            LiveKind::Plain => Some(crate::chats::PLAIN),
            LiveKind::Research => None,
        }
    }
    /// the project it belongs to; None: a chat without one, and the subagents of such a chat (their record is no project)
    pub fn project(&self) -> Option<&str> {
        self.record().filter(|p| *p != crate::chats::PLAIN)
    }
}

impl Live {
    /// one line to its program
    pub(crate) fn say(&mut self, v: &Value) {
        if let Some(w) = self.stdin.as_mut() {
            write_line(w, v);
        }
    }
}

/// how to start a Pi child; `Default` = a plain session on the running card (the old behaviour)
#[derive(Clone)]
pub struct SpawnOpts {
    pub card: Option<Value>,
    pub agent_dir: Option<PathBuf>,
    pub session_dir: Option<PathBuf>,
    /// extensions loaded before approve.ts (so their blocks win)
    pub pre_ext: Vec<PathBuf>,
    /// extensions loaded after loopguard.ts
    pub post_ext: Vec<PathBuf>,
    pub extra: Vec<String>,
    pub env: Vec<(String, String)>,
    pub kind: LiveKind,
    /// a Claude card's role settings (claude::role_conf): permission, Vabrik tools, rules, roster/notes files
    pub claude: Option<Value>,
}
impl Default for SpawnOpts {
    fn default() -> Self {
        SpawnOpts { card: None, agent_dir: None, session_dir: None, pre_ext: vec![], post_ext: vec![], extra: vec![], env: vec![], kind: LiveKind::Plain, claude: None }
    }
}

#[derive(Default)]
pub struct Model {
    pub phase: String,
    pub card_id: Option<String>,
    pub card: Option<Value>,
    pub kind: Option<String>,
    pub endpoint: Option<String>,
    pub pid: Option<u32>,
    pub owned: bool,
    pub gnum: u64,
    pub started_at: u64,
    pub load_seconds: Option<f64>,
    pub exit_code: Option<i64>,
    pub log_tail: Vec<String>,
    pub log_file: Option<PathBuf>,
    pub vram: Option<u64>,
    pub ram: Option<u64>,
    pub tps: Option<f64>,
    pub stopping: bool,
    pub mode_on: bool,
    /// model mode is being switched on or off now, and why it did not work the last time (mode.rs)
    pub switching: Option<bool>,
    pub switch_error: String,
    pub foreign: bool,
    pub can_start: bool,
    pub blocked: String,
    pub port: Option<u64>,
    metrics_busy: bool,
    last_view: String,
}

pub struct Live {
    pub lid: u64,
    pub id: Option<String>,
    pub cwd: String,
    /// when the message was written that is being answered (made.rs)
    asked_at: u64,
    pub file: Option<String>,
    pub streaming: bool,
    /// a message is on its way to it, and its turn has not begun yet (prompt_with); and the owner stopped it meanwhile
    pub sending: bool,
    pub halted: bool,
    pub got_delta: bool,
    /// its older messages are being summed up (context.rs)
    pub summing: bool,
    pub error: Option<String>,
    pub last_active: u64,
    /// when its program last said anything by itself (a worker that is silent for too long stands still: projects.rs)
    pub heard: u64,
    pub born: u64,
    pub pending: Vec<(String, Value)>,
    reqs: HashMap<String, Sender<Result<Value, String>>>,
    seq: u64,
    pub thinking_level: String,
    /// the levels its model has (cards::levels_of)
    pub levels: Vec<String>,
    pub ctx_window: u64,
    first_delta_at: u64,
    pub stderr: String,
    /// the child's stdin; for a role on another PC (nodes.rs) a writer that sends each line over the encrypted link
    stdin: Option<Box<dyn Write + Send>>,
    /// 0 for a role on another PC (no local process)
    pub pid: u32,
    /// the paired PC a role runs on (nodes.rs), None for a child on this PC
    pub remote: Option<String>,
    exited: Arc<AtomicBool>,
    pub kind: LiveKind,
    pub card_id: Option<String>,
    /// whose account of Claude's it works with (accounts.rs)
    pub(crate) account: crate::accounts::Mine,
    /// its model as the owner knows it, when its turn began, and the end of the last text it wrote (atwork.rs)
    pub label: String,
    pub turn_at: u64,
    pub last_text: String,
    /// why its last answer ended ("stop", "refusal", ...), and the owner's words and files of this turn (passon.rs)
    pub stop: String,
    pub ask: Option<(String, Vec<String>)>,
    /// told once when a turn settles (sub-agent runner)
    pub settled: Vec<Sender<bool>>,
    /// the orchestrator's hold on its model card during a turn
    pub lease: Option<crate::sched::Lease>,
    /// command lines that run in it just now: how far their downloads are is looked at (far.rs)
    pub far: HashSet<String>,
    /// calls that read a picture, and its file (seen.rs)
    looks: HashMap<String, PathBuf>,
    /// how far the tool is that said so last: (its call, the words) (far.rs, pictures.rs; read by aside.rs)
    pub tool_now: Option<(String, String)>,
    /// Vabrik tool requests (delegate / fan_out / ask) this child is waiting on
    pub odtool: Vec<String>,
    /// the ones of them it handed to its team: its model card is free until the last of these is answered (projects.rs)
    pub team: Vec<String>,
    /// it waits for a question it asked the web (lookup.rs), not for its team
    pub looking: bool,
    /// the files the owner sent along in this chat (attach.rs): it may open those without a card
    pub attached: Vec<String>,
    /// a research chat a model asked for, not the owner: its end is no news for the owner
    pub asked: bool,
    /// folder snapshot taken when an orchestrator turn starts (created-files list)
    pub snap: Option<crate::projects::Snap>,
    pub turns: u64,
    /// a cloud CLI's own count of what this child used (sum of its turns' result events: tokens, cost, per model)
    pub usage: Value,
    /// the reply it is writing now, as far as it came (blocks as in the history), None between replies
    pub partial: Option<Vec<Value>>,
    /// the numbers of events whose message the child has not taken into its own list yet: a question that just began, and
    /// (Pi) results of tools that are still to follow
    open_user: Option<u64>,
    open_tools: Vec<(String, u64)>,
}

/// a model card's name
fn card_name(card: &Value) -> String {
    let l = str_of(card, "label");
    if l.is_empty() { str_of(card, "id").to_string() } else { l.to_string() }
}

/// add one turn's usage (an adapter's od_usage event) to a running total
pub fn add_usage(total: &mut Value, ev: &Value) {
    if !total.is_object() {
        *total = json!({"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "total": 0, "costUsd": 0.0, "turns": 0, "models": {}, "provider": ev["provider"]});
    }
    for k in ["input", "output", "cacheRead", "cacheWrite", "total"] {
        let v = total[k].as_u64().unwrap_or(0) + ev["usage"][k].as_u64().unwrap_or(0);
        total[k] = json!(v);
    }
    if let Some(c) = ev["costUsd"].as_f64() {
        total["costUsd"] = json!(total["costUsd"].as_f64().unwrap_or(0.0) + c);
    } else {
        total["costUnknown"] = json!(true);
    }
    total["turns"] = json!(total["turns"].as_u64().unwrap_or(0) + 1);
    if let Some(ms) = ev["models"].as_object() {
        for (name, u) in ms {
            let t = &mut total["models"][name.as_str()];
            if !t.is_object() {
                *t = json!({"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "costUsd": 0.0});
            }
            for k in ["input", "output", "cacheRead", "cacheWrite"] {
                t[k] = json!(t[k].as_u64().unwrap_or(0) + u[k].as_u64().unwrap_or(0));
            }
            t["costUsd"] = json!(t["costUsd"].as_f64().unwrap_or(0.0) + u["costUsd"].as_f64().unwrap_or(0.0));
        }
    }
}

#[derive(Clone)]
struct Header {
    mtime: u64,
    size: u64,
    id: Option<String>,
    cwd: Option<String>,
    first: String,
    /// nothing was ever said in it
    empty: bool,
    research: bool,
    /// a research chat: the sites its last answer came from
    about: String,
    /// a research chat that a model asked for (lookup.rs): that model's name, and the chat it asked in
    asked: String,
    asker: String,
    /// the beginning of the last thing said in it, and which model said something last ("provider/model")
    last: String,
    by: String,
}

pub struct Core {
    pub model: Model,
    pub lives: HashMap<u64, Live>,
    pub by_sid: HashMap<String, u64>,
    next_lid: u64,
    pub dead_errors: HashMap<String, String>,
    pub index: Value,
    header_cache: HashMap<PathBuf, Header>,
    pub chains: Chains,
    pub projects: crate::projects::Projects,
}

const RUNNING: [&str; 3] = ["starting", "loading", "ready"];
/// a second answer while the first is still being carried out (approval_hold)
pub(crate) const HELD: &str = "This card is being answered on another device now.";

impl Core {
    pub fn running(&self) -> bool {
        RUNNING.contains(&self.model.phase.as_str())
    }
    pub fn live_by_sid(&mut self, sid: &str) -> Option<&mut Live> {
        let lid = *self.by_sid.get(sid)?;
        self.lives.get_mut(&lid)
    }
}

/// AMD's own libraries (rocm-<version>\bin beside the engines) go on PATH for an AMD engine only; the newest one if there are several
pub fn rocm_bin(root: &std::path::Path, build: &str) -> Option<String> {
    if !build.contains("rocm") {
        return None;
    }
    let num = |n: &str| n.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    let mut v: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_prefix("rocm-")).map(|n| (num(n), e.path().join("bin"))))
        .filter(|(_, p)| p.is_dir())
        .collect();
    v.sort();
    v.pop().map(|(_, p)| p.to_string_lossy().into_owned())
}

impl Shared {
    pub fn new(cfg: Config) -> (Backend, Receiver<Value>) {
        for d in [&cfg.sessions_dir, &cfg.state_dir, &cfg.workspace, &cfg.logs_dir] {
            let _ = std::fs::create_dir_all(d);
        }
        // chats, settings, this PC's own key for pairing, and the makers' sign-ins: nobody else's on a PC that several people use
        [&cfg.sessions_dir, &cfg.state_dir, &cfg.logs_dir, &cfg.llm_root.join("state")].into_iter().for_each(|d| crate::os::only_mine(d));
        let _ = std::fs::create_dir_all(cfg.sessions_dir.join("chains"));
        let ap = cfg.state_dir.join("approval.json");
        let had = read_json(&ap);
        // (Vabrik itself lets an edit go without a card now, on_pi: what the children read always says "ask")
        if had.as_ref().is_none_or(|v| v["mode"] == json!("auto-edits")) {
            let _ = write_json(&ap, &json!({"mode": "ask", "edits": if had.is_some() { "auto-edits" } else { "ask" }}));
        }
        let gp = cfg.state_dir.join("guard.json");
        if !gp.exists() {
            let _ = write_json(&gp, &json!({"enabled": true}));
        }
        let mut index = crate::store::read_state(&cfg.sessions_dir.join("index.json"), Value::is_object).unwrap_or(json!({}));
        for k in ["titles", "pinned", "archived", "unread", "chats", "loads", "brought", "turns"] {
            if !index[k].is_object() {
                index[k] = json!({});
            }
        }
        crate::chats::after_restart(&mut index);
        if !index["recent"].is_array() {
            index["recent"] = json!([]);
        }
        crate::attach::sweep(&cfg, &index);
        crate::research::forget_old_keys(&cfg);
        crate::toolbox::sweep(&cfg);
        let chains = Chains::load(&cfg);
        let projects = crate::projects::Projects::load(&cfg);
        let (tx, rx) = channel();
        let core = Core {
            model: Model { phase: "stopped".into(), ..Default::default() },
            lives: HashMap::new(),
            by_sid: HashMap::new(),
            next_lid: 1,
            dead_errors: HashMap::new(),
            index,
            header_cache: HashMap::new(),
            chains,
            projects,
        };
        let sh = Arc::new(Shared {
            cfg: LiveCfg::new(cfg),
            core: Mutex::new(core),
            tx: Mutex::new(tx),
            notify: Mutex::new(None),
            sessions_sched: AtomicBool::new(false),
            opening: Default::default(),
            goers: Default::default(),
            chain_sched: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            sched: Default::default(),
            slots: Default::default(),
            spawned: Mutex::new(vec![]),
            claude: Mutex::new(json!({"state": "checking", "text": "Claude: checking the sign-in..."})),
            accounts: Default::default(),
            gemini: Mutex::new(json!({"state": "checking", "text": "Gemini: checking the sign-in..."})),
            gemini_canary: Mutex::new(None),
            codex: Mutex::new(json!({"state": "checking", "text": "Codex: checking the sign-in..."})),
            devin: Mutex::new(json!({"state": "checking", "text": "Devin: checking the sign-in..."})),
            sec_waits: Mutex::new(HashMap::new()),
            sec_gone: Mutex::new(HashMap::new()),
            sec_kept: Mutex::new(HashMap::new()),
            exam: Mutex::new(Value::Null),
            sec_gate: Mutex::new(HashMap::new()),
            sec_told: Mutex::new(HashMap::new()),
            by_hand: Mutex::new(HashMap::new()),
            egress_seen: Mutex::new(HashMap::new()),
            runs: Default::default(),
            tl: Default::default(),
            nodes: Default::default(),
            phones: Default::default(),
            asks: Default::default(),
            hook_waits: Default::default(),
            hook_busy: Default::default(),
            films: Default::default(),
            links: Default::default(),
            screen: Default::default(),
            web: Default::default(),
            screens: Default::default(),
            practice: Default::default(),
            service: Default::default(),
            #[cfg(feature = "voice")]
            phone_voice: Default::default(),
            notices: Default::default(),
            updates: Default::default(),
            renew: Default::default(),
            research: Default::default(),
            bring: Default::default(),
            txseq: AtomicU64::new(now_ms()),
            team_at: Default::default(),
            room_at: AtomicU64::new(0),
            options_gate: Default::default(),
            cap_at: Mutex::new(HashMap::new()),
            card_names: Default::default(),
        });
        // the sign-in checks run once in the background (they send no prompt); the model list shows the results
        if sh.cfg.claude_autocheck {
            let me = sh.clone();
            std::thread::spawn(move || {
                // (Vabrik may close while they run: nothing new is started after that)
                for check in [Shared::claude_check, Shared::gemini_check, Shared::codex_check, Shared::devin_check] {
                    if me.quitting.load(Ordering::SeqCst) {
                        return;
                    }
                    check(&me);
                }
            });
        } else {
            *sh.claude.lock().unwrap() = json!({"state": "unchecked", "text": "Claude: sign-in not checked yet (press Check again)"});
            *sh.gemini.lock().unwrap() = json!({"state": "unchecked", "text": "Gemini: sign-in not checked yet (press Check again)"});
            *sh.codex.lock().unwrap() = json!({"state": "unchecked", "text": "Codex: sign-in not checked yet (press Check again)"});
            *sh.devin.lock().unwrap() = json!({"state": "unchecked", "text": "Devin: sign-in not checked yet (press Check again)"});
        }
        (sh, rx)
    }

    pub fn set_notify(&self, f: Notify) {
        *self.notify.lock().unwrap() = Some(f);
    }

    pub fn note_spawned(&self, pid: u32) {
        // it ends with the app, even if the app crashes (store.rs)
        crate::store::tie_to_app(pid);
        let mut v = self.spawned.lock().unwrap_or_else(|e| e.into_inner());
        if v.len() < 10_000 {
            v.push(pid);
        }
    }
    pub fn spawned_pids(&self) -> Vec<u32> {
        self.spawned.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn lock(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// one event to the UI (the old app's broadcast)
    /// a new window listens: what happens from now on, and the cards that wait
    pub fn events_again(&self) -> Receiver<Value> {
        let (tx, rx) = channel();
        *self.tx.lock().unwrap() = tx;
        let cards: Vec<Value> = self.lock().lives.values().flat_map(|l| l.pending.iter().map(|(r, p)| card_event(&json!(l.id), r, p))).collect();
        for c in cards {
            let _ = self.tx.lock().unwrap().send(c);
        }
        rx
    }
    pub fn emit(&self, v: Value) {
        self.phones.tap(&v, &self.notices);
        self.asks.tap(&v);
        self.hooks_tap(&v);
        let _ = self.tx.lock().unwrap().send(v);
        if let Some(n) = self.notify.lock().unwrap().clone() {
            n();
        }
    }

    // ---------------------------------------------------------------- settings
    /// how much every chat may do that has no answer of its own (freedom.rs): ask, auto-edits, auto, auto+. Anything unreadable = ask
    pub fn approval_mode(&self) -> String {
        let m = read_json(&self.cfg.state_dir.join("approval.json")).unwrap_or(Value::Null);
        match (m["edits"] == json!("auto-edits"), m["commands"] == json!(true)) {
            (true, true) if m["all"] == json!(true) => "auto+".into(),
            (true, true) => "auto".into(),
            (true, _) => "auto-edits".into(),
            _ => "ask".into(),
        }
    }
    pub fn guard_enabled(&self) -> bool {
        let g = read_json(&self.cfg.state_dir.join("guard.json")).unwrap_or(json!({"enabled": true}));
        g["enabled"] != json!(false)
    }
    pub fn settings_view(&self) -> Value {
        json!({"approvalMode": self.approval_mode(), "guardEnabled": self.guard_enabled(), "nocode": self.nocode_all()})
    }
    /// a word nobody knows is ask. Auto+, which never asks, is a field of its own: a Vabrik from before reads it as Auto
    pub fn set_settings(&self, approval_mode: Option<&str>, guard_enabled: Option<bool>) -> Value {
        if let Some(m) = approval_mode.filter(|s| !s.is_empty()) {
            let mode = if matches!(m, "auto-edits" | "auto" | "auto+") { "auto-edits" } else { "ask" };
            // "mode" is what the children read, and stays "ask": every write comes here, and Vabrik answers it (on_pi)
            let _ = write_json(&self.cfg.state_dir.join("approval.json"), &json!({"mode": "ask", "edits": mode, "commands": matches!(m, "auto" | "auto+"), "all": m == "auto+"}));
        }
        if let Some(g) = guard_enabled {
            let p = self.cfg.state_dir.join("guard.json");
            let mut cur = read_json(&p).filter(Value::is_object).unwrap_or(json!({}));
            cur["enabled"] = json!(g);
            let _ = write_json(&p, &cur);
        }
        let mut v = self.settings_view();
        v["t"] = json!("settings");
        self.emit(v);
        self.settings_view()
    }

    // ---------------------------------------------------------------- index.json
    pub(crate) fn save_index(&self, c: &Core) {
        let _ = crate::store::save_state(&self.cfg.sessions_dir.join("index.json"), &c.index);
    }
    /// a chat's file was written anew: its first line is read again
    pub(crate) fn header_anew(&self, f: &Path) {
        self.lock().header_cache.remove(f);
    }
    pub fn add_recent(&self, c: &mut Core, dir: &str) {
        let mut list: Vec<Value> = vec![json!(dir)];
        for d in c.index["recent"].as_array().cloned().unwrap_or_default() {
            if d.as_str().map(|s| s.to_lowercase() != dir.to_lowercase()).unwrap_or(false) {
                list.push(d);
            }
        }
        list.truncate(12);
        c.index["recent"] = Value::Array(list);
        self.save_index(c);
    }

    // ---------------------------------------------------------------- session list
    fn read_header(c: &mut Core, file: &Path, mtime: u64, size: u64) -> Header {
        if let Some(h) = c.header_cache.get(file) {
            if h.mtime == mtime && h.size == size {
                return h.clone();
            }
        }
        let mut id = None;
        let mut cwd = None;
        let mut first = String::new();
        // (the first message may be longer than what is read here, or hold a picture and no words)
        let mut said = size > 128 * 1024;
        let (mut research, mut about, mut asked, mut asker) = (false, String::new(), String::new(), String::new());
        if let Ok(mut f) = std::fs::File::open(file) {
            let mut buf = vec![0u8; (size as usize).min(128 * 1024)];
            let n = f.read(&mut buf).unwrap_or(0);
            let mut got = n;
            while got < buf.len() {
                match f.read(&mut buf[got..]) {
                    Ok(0) | Err(_) => break,
                    Ok(k) => got += k,
                }
            }
            buf.truncate(got);
            let text = String::from_utf8_lossy(&buf);
            for line in text.split('\n') {
                let Ok(o) = serde_json::from_str::<Value>(line) else {
                    said |= !line.trim().is_empty();
                    continue;
                };
                said |= o["type"] == json!("message");
                if o["type"] == json!("session") {
                    id = o["id"].as_str().map(String::from);
                    cwd = o["cwd"].as_str().map(String::from);
                    research = o["provider"] == json!("research");
                    asked = str_of(&o["askedBy"], "model").to_string();
                    asker = str_of(&o["askedBy"], "sid").to_string();
                } else if o["type"] == json!("message") && o["message"]["role"] == json!("user") && first.is_empty() {
                    first = text_of(&o["message"]["content"]);
                }
                if id.is_some() && !first.is_empty() {
                    break;
                }
            }
        }
        if research {
            about = crate::research::sites(file, size);
        }
        let (last, by) = crate::chats::last_said(file, size);
        let h = Header { mtime, size, id, cwd, first, empty: !said, research, about, asked, asker, last, by };
        c.header_cache.insert(file.to_path_buf(), h.clone());
        h
    }

    pub fn list_sessions_locked(&self, c: &mut Core) -> Vec<Value> {
        struct Row {
            id: String,
            file: Option<String>,
            cwd: String,
            updated: u64,
            first: String,
            empty: bool,
            research: bool,
            about: String,
            asked: String,
            asker: String,
            last: String,
            by: String,
        }
        let mut rows: Vec<Row> = vec![];
        let mut pos: HashMap<String, usize> = HashMap::new();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&self.cfg.sessions_dir)
            .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map(|x| x == "jsonl").unwrap_or(false)).collect())
            .unwrap_or_default();
        files.sort();
        for f in files {
            let Ok(md) = std::fs::metadata(&f) else { continue };
            let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
            let h = Self::read_header(c, &f, mtime, md.len());
            let Some(id) = h.id else { continue };
            let row = Row { id: id.clone(), file: Some(f.to_string_lossy().into_owned()), cwd: h.cwd.unwrap_or_default(), updated: mtime, first: h.first, empty: h.empty, research: h.research, about: h.about, asked: h.asked, asker: h.asker, last: h.last, by: h.by };
            if let Some(&i) = pos.get(&id) {
                rows[i] = row;
            } else {
                pos.insert(id, rows.len());
                rows.push(row);
            }
        }
        for l in c.lives.values() {
            let Some(id) = &l.id else { continue };
            if l.kind.is_worker() {
                continue; // sub-agents and dispatchers are shown under their architect's row, not as sessions
            }
            if let Some(&i) = pos.get(id) {
                rows[i].updated = rows[i].updated.max(l.last_active);
            } else {
                pos.insert(id.clone(), rows.len());
                rows.push(Row { id: id.clone(), file: l.file.clone(), cwd: l.cwd.clone(), updated: l.last_active, first: String::new(), empty: true, research: l.kind == LiveKind::Research, about: String::new(), asked: String::new(), asker: if l.asked { "?".into() } else { String::new() }, last: String::new(), by: String::new() });
            }
        }
        // (only a model on this PC is shared by those that ask it: a maker's answers all of them side by side)
        let behind = |l: &Live| !l.got_delta && crate::chats::by_card(l.card_id.as_deref(), "")["provider"] == json!("local") && c.lives.values().any(|o| o.lid != l.lid && o.streaming && o.card_id == l.card_id);
        let (all, plain) = (self.freedom_all(), self.nocode_all());
        // (a chat without a mode of its own has that of its project, where it has one)
        let theirs: HashMap<String, crate::freedom::Freedom> = c.projects.recs.iter().filter_map(|(p, r)| Some((crate::freedom::begins(&c.projects, p)?, r))).flat_map(|(f, r)| r["sessions"].as_array().into_iter().flatten().map(move |s| (js_string(s), f))).collect();
        let mut out = vec![];
        for r in rows {
            let l = c.by_sid.get(&r.id).and_then(|lid| c.lives.get(lid));
            let status = match l {
                Some(l) => {
                    if !l.pending.is_empty() {
                        "waiting"
                    } else if l.streaming {
                        if behind(l) { "queued" } else { "working" }
                    } else if l.error.is_some() {
                        "error"
                    } else {
                        "idle"
                    }
                }
                None => {
                    if c.dead_errors.contains_key(&r.id) { "error" } else { "idle" }
                }
            };
            // a message that waits for its model (chats.rs)
            let w = &c.index["chats"][&r.id]["waiting"];
            let status = match (status, w.is_object()) {
                (s, true) if w["failed"] == json!(true) => if s == "idle" { "error" } else { s },
                ("idle" | "error", true) => "working",
                (s, _) => s,
            };
            // (a chat that works in a copy is still one of the folder the copy was made of: place.rs)
            let home = c.index["chats"][&r.id]["copy"]["folder"].as_str().unwrap_or(&r.cwd).to_string();
            let folder = if !r.asked.is_empty() { format!("{}{}", r.asked, if r.about.is_empty() { String::new() } else { format!(": {}", r.about) }) } else if r.research { r.about.clone() } else { let b = basename(&home); if b.is_empty() { home.clone() } else { b } };
            let title = c.index["titles"][&r.id].as_str().filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| crate::attach::title(&self.cfg, &r.first));
            out.push(json!({
                "id": r.id, "file": r.file, "cwd": r.cwd, "home": home, "folder": folder, "updated": r.updated, "title": title, "research": r.research, "asked": r.asked, "asker": r.asker,
                "pinned": c.index["pinned"][&r.id] == json!(true), "archived": c.index["archived"][&r.id] == json!(true), "offRecord": c.index["chats"][&r.id]["offRecord"] == json!(true), "nocode": c.index["chats"][&r.id]["nocode"].as_bool().unwrap_or(plain), "style": c.index["chats"][&r.id]["style"],
                "status": status, "live": l.is_some(), "run": l.and_then(crate::atwork::run_of), "unread": c.index["unread"][&r.id], "levels": l.map(|l| l.levels.clone()), "thinking": l.map(|l| l.thinking_level.clone()),
                "last": r.last, "model": self.account_row(c, &r.id, l, self.row_model(c, &r.id, &r.by, l)), 
            }));
            let free = crate::freedom::Freedom::of(&c.index["chats"][&r.id]).or(theirs.get(&r.id).copied()).unwrap_or(all);
            let itself = free < crate::freedom::Freedom::Plus && !r.research && c.index["chats"][&r.id]["nocode"].as_bool().unwrap_or(plain);
            if itself { crate::freedom::Freedom::Alone } else { free }.put(out.last_mut().unwrap());
            // a chat that was made and never got a message: list_sessions leaves it out
            if r.empty && l.is_none() && crate::chats::unused(c, &r.id) {
                out.last_mut().unwrap()["unused"] = json!(true);
            }
        }
        for r in c.chains.recs.values() {
            let id = str_of(r, "id").to_string();
            let cwd = str_of(r, "cwd").to_string();
            let folder = { let b = basename(&cwd); if b.is_empty() { cwd.clone() } else { b } };
            let title = c.index["titles"][&id].as_str().filter(|s| !s.is_empty()).map(String::from).unwrap_or_else(|| {
                let t: String = crate::chain::chain_title(r).chars().take(43).collect();
                format!("Chain: {}", t)
            });
            out.push(json!({
                "id": id, "kind": "chain", "chainState": r["state"], "file": null, "cwd": cwd, "folder": folder, "updated": r["updated"],
                "title": title, "pinned": c.index["pinned"][&id] == json!(true), "archived": c.index["archived"][&id] == json!(true), "offRecord": c.index["chats"][&id]["offRecord"] == json!(true), "style": c.index["chats"][&id]["style"],
                "status": crate::chain::chain_status(str_of(r, "state")), "live": false, "unread": c.index["unread"][&id],
            }));
        }
        crate::projects::decorate_rows(c, &mut out);
        for r in out.iter_mut().filter(|r| r["model"].is_object() && r["model"]["label"].is_null()) {
            r["model"]["label"] = json!(self.chat_label(str_of(&r["model"], "provider"), str_of(&r["model"], "id")));
        }
        out.sort_by(|a, b| b["updated"].as_f64().unwrap_or(0.0).partial_cmp(&a["updated"].as_f64().unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal));
        out
    }

    pub fn list_sessions(&self) -> Vec<Value> {
        let mut c = self.lock();
        let mut l = self.list_sessions_locked(&mut c);
        l.retain(|r| r["unused"] != json!(true));
        l
    }
    /// one chat's row, also of a chat that has no message yet
    pub(crate) fn row_of(&self, id: &str) -> Option<Value> {
        let mut c = self.lock();
        self.list_sessions_locked(&mut c).into_iter().find(|r| r["id"] == json!(id))
    }

    /// coalesce bursts of status changes: one list 60 ms after the first change
    pub fn push_sessions(self: &Arc<Self>) {
        if self.sessions_sched.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            me.sessions_sched.store(false, Ordering::SeqCst);
            me.emit_sessions_now();
        });
    }
    pub fn emit_sessions_now(&self) {
        let list = self.list_sessions();
        self.emit(json!({"t": "sessions", "list": list}));
    }

    // ---------------------------------------------------------------- model cards and the model server
    pub fn cards_view(&self) -> Vec<Value> {
        load_cards(&self.cfg.cards, self.cfg.test_mode).iter().map(card_view).collect()
    }

    pub fn model_view_locked(c: &Core) -> Value {
        let m = &c.model;
        json!({
            "t": "model", "phase": m.phase, "cardId": m.card_id, "kind": m.kind, "pid": m.pid, "loadSeconds": m.load_seconds,
            "exitCode": m.exit_code, "logTail": if m.phase == "crashed" { m.log_tail.clone() } else { vec![] },
            "vramMiB": m.vram, "ramMiB": m.ram, "tps": m.tps, "modeOn": m.mode_on, "switching": m.switching, "switchError": m.switch_error, "foreign": m.foreign,
            "canStart": m.can_start, "blocked": m.blocked, "since": m.started_at,
        })
    }
    pub fn model_view(&self) -> Value {
        Self::model_view_locked(&self.lock())
    }
    pub(crate) fn emit_model(&self) {
        let v = self.model_view();
        self.lock().model.last_view = v.to_string();
        self.emit(v);
    }
    fn emit_model_if_changed(&self) {
        let v = self.model_view();
        let s = v.to_string();
        {
            let mut c = self.lock();
            if c.model.last_view == s {
                return;
            }
            c.model.last_view = s;
        }
        self.emit(v);
    }

    pub(crate) fn foreign_servers(&self, own: Option<u32>) -> usize {
        servers_in(&programs(), &self.cfg.guard_image).into_iter().filter(|&p| Some(p) != own).filter(|p| !self.sched_cpu_pids().contains(p)).count()
    }

    /// qwen-mode flag, foreign servers and the blocking message (tasklist runs without the lock)
    pub fn refresh_guard(&self) {
        let own = self.lock().model.pid;
        let mode_on = self.cfg.mode_on();
        // the updater's own test is not another job: it makes room when a model starts (updates_yield)
        let foreign = !self.updates_testing() && self.foreign_servers(own) > 0;
        let mut c = self.lock();
        let running = c.running();
        let m = &mut c.model;
        m.mode_on = mode_on;
        m.foreign = foreign;
        m.blocked = if !mode_on {
            "Model mode is off: the graphics card is kept for other work on this PC. Switch model mode on to start a model.".into()
        } else if foreign {
            "The card is in use by another job.".into()
        } else if running {
            "A model server is already running; stop it first.".into()
        } else {
            String::new()
        };
        m.can_start = m.blocked.is_empty();
    }

    /// Pi's models.json from the card, plus guard.json's budget; never copies credential-like files
    pub fn write_agent_config(&self, card: &Value) {
        let dir = self.cfg.gen_agent_dir.clone();
        self.write_agent_config_to(card, &dir);
    }

    /// the same files in another agent folder (one per card, for project sessions and sub-agents)
    pub fn write_agent_config_to(&self, card: &Value, dir: &Path) {
        let _ = std::fs::create_dir_all(dir);
        if let Ok(rd) = std::fs::read_dir(&self.cfg.agent_dir) {
            for e in rd.filter_map(|e| e.ok()) {
                let f = e.file_name().to_string_lossy().into_owned();
                if !copy_allowed(&f) {
                    continue;
                }
                let src = e.path();
                let dst = dir.join(&f);
                if std::fs::metadata(&src).map(|m| m.is_file()).unwrap_or(false) && !dst.exists() {
                    let _ = std::fs::copy(&src, &dst);
                }
            }
        }
        // the shell of Pi's commands: Vabrik's own bash where the PC has none (gitbash.rs), unless the owner chose one
        if !read_json(&self.cfg.agent_dir.join("settings.json")).is_some_and(|s| s["shellPath"].is_string()) {
            let p = dir.join("settings.json");
            let was = read_json(&p).filter(Value::is_object).unwrap_or(json!({}));
            let mut s = was.clone();
            match crate::gitbash::lent(&self.cfg, &crate::util::vars()) {
                Some(b) => s["shellPath"] = json!(b.to_string_lossy()),
                None => drop(s.as_object_mut().and_then(|s| s.remove("shellPath"))),
            }
            if s != was {
                let _ = write_json(&p, &s);
            }
        }
        crate::context::pi_settings(&self.cfg, card, dir);
        // (the way to a paid service is written when its agent starts: spawn_pi)
        if str_of(card, "provider") == crate::service::PROVIDER {
            return;
        }
        let a = &card["api"];
        let reasoning = a["reasoning"] == json!(true);
        let mut compat = json!({"supportsStore": false, "supportsDeveloperRole": false, "supportsReasoningEffort": false,
            "maxTokensField": "max_tokens", "thinkingFormat": "chat-template"});
        if reasoning {
            compat["chatTemplateKwargs"] = json!({"reasoning_effort": {"$var": "thinking.effort"}, "preserve_thinking": true});
            // (the switch beside the level: cards.rs, off_in_two_words)
            if crate::cards::off_in_two_words(card) {
                compat["chatTemplateKwargs"]["enable_thinking"] = json!({"$var": "thinking.enabled"});
            }
        }
        let mut m = Map::new();
        m.insert("id".into(), a["modelId"].clone());
        m.insert("name".into(), card["label"].clone());
        m.insert("reasoning".into(), json!(reasoning));
        if crate::attach::sees(card) {
            m.insert("input".into(), json!(["text", "image"]));
        }
        m.insert("contextWindow".into(), a["contextWindow"].clone());
        m.insert("maxTokens".into(), a["maxTokens"].clone());
        if reasoning {
            let map = a.get("thinkingLevelMap").filter(|v| !v.is_null()).cloned().unwrap_or(
                crate::cards::default_level_map(),
            );
            m.insert("thinkingLevelMap".into(), map);
        }
        let samp = a.get("samplingParams").filter(|v| !v.is_null()).cloned().unwrap_or(json!({"temperature": 1.0, "top_p": 0.95, "top_k": 20, "min_p": 0.0}));
        m.insert("samplingParams".into(), samp);
        let base_url = if card["kind"] == json!("endpoint") {
            str_of(&card["endpoint"], "baseUrl").trim_end_matches('/').to_string()
        } else {
            format!("http://127.0.0.1:{}/v1", js_string(&card["server"]["port"]))
        };
        let models = json!({"providers": {"local": {"baseUrl": base_url, "api": "openai-completions", "apiKey": "local-dummy", "compat": compat, "models": [Value::Object(m)]}}});
        let _ = write_json(&dir.join("models.json"), &models);
        let gp = self.cfg.state_dir.join("guard.json");
        let g = read_json(&gp).filter(Value::is_object).unwrap_or(json!({}));
        let mut out = g.as_object().cloned().unwrap_or_default();
        out.insert("enabled".into(), json!(g["enabled"] != json!(false)));
        let mut limits = g["limits"].as_object().cloned().unwrap_or_default();
        limits.insert("budgetChars".into(), card["guard"]["budgetChars"].clone());
        out.insert("limits".into(), Value::Object(limits));
        let _ = write_json(&gp, &Value::Object(out));
    }

    /// the command line, environment and port of a llama-server card (or a test card's own command)
    pub(crate) fn server_parts(&self, p: &Value) -> Result<(String, Vec<String>, Vec<(String, String)>, u64), String> {
        let sv = &p["server"];
        let port = sv["port"].as_f64().unwrap_or(0.0) as u64;
        let mut env = clean_env(&self.cfg);
        if let Some(e) = sv["env"].as_object() {
            for (k, v) in e {
                env.retain(|(x, _)| !x.eq_ignore_ascii_case(k));
                env.push((k.clone(), v.as_str().unwrap_or("").to_string()));
            }
        }
        // Microsoft's C++ runtime, for a PC that has none (the installer brings it)
        let vc = self.cfg.llm_root.join("runtime").join("vc");
        let extra = [rocm_bin(&self.cfg.llm_root, str_of(sv, "build")), vc.is_dir().then(|| vc.to_string_lossy().into_owned())];
        for dir in extra.into_iter().flatten() {
            match env.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("PATH")) {
                Some((_, v)) => *v = format!("{}{}{}", dir, crate::os::PATH_SEP, v),
                None => env.push(("PATH".into(), dir)),
            }
        }
        let (cmd, args): (String, Vec<String>) = if crate::pictures::draws(p) {
            crate::pictures::server(&self.cfg, p, port, &|f| abs_in(&self.cfg.llm_root, f))?
        } else if let Some(cmdline) = sv.get("command").and_then(Value::as_str) {
            (cmdline.to_string(), sv["args"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default())
        } else {
            let exe = self.cfg.llm_root.join(str_of(sv, "build")).join(format!("llama-server{}", crate::os::EXE));
            let mut args: Vec<String> = vec![
                "-m".into(),
                abs_in(&self.cfg.llm_root, str_of(sv, "model")),
                "--host".into(),
                "127.0.0.1".into(),
                "--port".into(),
                port.to_string(),
                "--jinja".into(),
                "--no-webui".into(),
            ];
            // the part of the model that sees pictures (attach.rs)
            if let Some(p) = sv["mmproj"].as_str().filter(|p| !p.is_empty()) {
                args.extend(["--mmproj".into(), abs_in(&self.cfg.llm_root, p)]);
            }
            for a in sv["args"].as_array().cloned().unwrap_or_default() {
                args.push(abs_in(&self.cfg.llm_root, &js_string(&a)));
            }
            if !args.iter().any(|a| a == "-np") {
                args.push("-np".into());
                args.push("1".into());
            }
            if !exe.is_file() {
                return Err(format!("missing {}", exe.display()));
            }
            (exe.to_string_lossy().into_owned(), args)
        };
        Ok((cmd, args, env, port))
    }

    pub fn start_model(self: &Arc<Self>, id: &str) -> Result<Value, String> {
        self.updates_yield();
        let cards = load_cards(&self.cfg.cards, self.cfg.test_mode);
        let p = cards.into_iter().find(|x| x["id"] == json!(id)).ok_or("unknown card")?;
        if p["valid"] != json!(true) {
            return Err(format!("card \"{}\" is invalid: {}", str_of(&p, "id"), str_of(&p, "error")));
        }
        // the tutorial's own is there already, and takes nobody's place (practice.rs)
        if id == crate::practice::CARD {
            return Ok(self.model_view());
        }
        // one for the processor has a server of its own (sched.rs): what is on the graphics card stays there
        if self.card_is_cpu(id) {
            return self.cpu_acquire(id, "loaded by hand").map(|_| self.model_view());
        }
        // one start at a time: chosen by hand and wanted by a chat in the same moment, both would find the card free. The second one looks once more
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        // (the same one is coming already: that is what was asked for)
        let coming = { let c = self.lock(); c.model.card_id.as_deref() == Some(id) && matches!(c.model.phase.as_str(), "starting" | "loading") };
        if coming {
            return Ok(self.model_view());
        }
        self.refresh_guard();
        if p["kind"] == json!("endpoint") {
            if self.lock().running() {
                return Err("A model server is already running; stop it first.".into());
            }
            self.write_agent_config(&p);
            {
                let mut c = self.lock();
                let m = &mut c.model;
                m.owned = false;
                m.pid = None;
                m.gnum += 1;
                m.card_id = Some(id.to_string());
                m.kind = Some("endpoint".into());
                m.endpoint = Some(str_of(&p["endpoint"], "baseUrl").trim_end_matches('/').to_string());
                m.card = Some(p);
                m.phase = "starting".into();
                m.started_at = now_ms();
                m.load_seconds = None;
                m.exit_code = None;
                m.log_tail.clear();
                m.log_file = None;
                m.stopping = false;
                m.vram = None;
                m.ram = None;
                m.port = None;
            }
            self.emit_model();
            let me = self.clone();
            std::thread::spawn(move || me.health_tick());
            return Ok(self.model_view());
        }
        {
            let c = self.lock();
            if !c.model.blocked.is_empty() {
                return Err(c.model.blocked.clone());
            }
        }
        let (cmd, args, env, port) = self.server_parts(&p)?;
        // the model gets the whole graphics card: a natural voice leaves it first
        #[cfg(feature = "voice")]
        crate::voice::natural::free_card();
        // (Pi never talks to a picture server)
        if !crate::pictures::draws(&p) {
            self.write_agent_config(&p);
        }
        let log = self.cfg.logs_dir.join(format!("{}-{}.log", id, iso_for_file(now_ms())));
        let file = std::fs::File::create(&log).map_err(|e| e.to_string())?;
        let file2 = file.try_clone().map_err(|e| e.to_string())?;
        let mut command = Command::new(&cmd);
        command.args(&args).current_dir(&self.cfg.llm_root).env_clear().envs(env).stdin(Stdio::null()).stdout(Stdio::from(file)).stderr(Stdio::from(file2));
        hidden(&mut command);
        let spawned = command.spawn();
        if let Ok(ch) = &spawned {
            self.note_spawned(ch.id());
        }
        let gnum;
        {
            let mut c = self.lock();
            let m = &mut c.model;
            m.gnum += 1;
            gnum = m.gnum;
            m.card_id = Some(id.to_string());
            m.card = Some(p.clone());
            m.kind = Some("llama-server".into());
            m.endpoint = None;
            m.phase = "starting".into();
            m.started_at = now_ms();
            m.load_seconds = None;
            m.exit_code = None;
            m.log_tail.clear();
            m.log_file = Some(log.clone());
            m.stopping = false;
            m.vram = None;
            m.ram = None;
            m.port = Some(port);
            match &spawned {
                Ok(ch) => {
                    m.pid = Some(ch.id());
                    m.owned = true;
                }
                Err(e) => {
                    m.phase = "crashed".into();
                    m.log_tail = vec![e.to_string()];
                    m.pid = None;
                    m.owned = false;
                }
            }
        }
        if let Ok(mut child) = spawned {
            let me = self.clone();
            std::thread::spawn(move || {
                let code = child.wait().ok().and_then(|s| s.code()).map(|c| c as i64);
                {
                    let mut c = me.lock();
                    if c.model.gnum != gnum || !c.model.owned {
                        return;
                    }
                    let m = &mut c.model;
                    m.exit_code = code;
                    m.pid = None;
                    m.owned = false;
                    if m.stopping {
                        m.phase = "stopped".into();
                    } else {
                        m.phase = "crashed".into();
                        m.log_tail = m.log_file.as_ref().map(|f| tail_log(f)).unwrap_or_default();
                    }
                }
                me.refresh_guard();
                me.emit_model();
            });
        }
        self.refresh_guard();
        self.emit_model();
        Ok(self.model_view())
    }

    /// a local model is starting or being measured: a natural voice stays off the graphics card meanwhile, and so does the scout
    pub fn card_taken(&self) -> bool {
        let starting = matches!(self.lock().model.phase.as_str(), "starting" | "loading");
        starting || self.updates_testing()
    }
    pub fn stop_model(&self) -> Value {
        let pid = {
            let mut c = self.lock();
            if c.model.kind.as_deref() == Some("endpoint") && c.running() {
                c.model.phase = "stopped".into();
                c.model.endpoint = None;
                c.model.load_seconds = None;
                None
            } else if c.model.owned {
                c.model.stopping = true;
                c.model.pid
            } else {
                return Self::model_view_locked(&c);
            }
        };
        match pid {
            None => {
                self.refresh_guard();
                self.emit_model();
            }
            Some(pid) => kill_tree(pid),
        }
        self.model_view()
    }

    pub fn health_tick(&self) {
        let (url, gnum) = {
            let c = self.lock();
            let m = &c.model;
            let url = if m.kind.as_deref() == Some("endpoint") && c.running() {
                m.endpoint.clone().map(|e| format!("{}/models", e))
            } else if m.owned {
                m.port.map(|p| crate::pictures::health(m.card.as_ref().unwrap_or(&Value::Null), p))
            } else {
                None
            };
            (url, m.gnum)
        };
        let Some(url) = url else { return };
        let res = http_status(&url, 2000);
        let mut changed = false;
        {
            let mut c = self.lock();
            // stopped (or another model started) while the answer was on its way: it says nothing about the model of now
            if c.model.gnum != gnum || !c.running() {
                return;
            }
            match res {
                Some(code) => {
                    let next = if code == 200 { "ready" } else { "loading" };
                    if next != c.model.phase {
                        if next == "ready" && c.model.load_seconds.is_none() {
                            let secs = (now_ms() - c.model.started_at) as f64 / 1000.0;
                            c.model.load_seconds = Some(secs);
                            // how long it takes, for the list of models (chats.rs)
                            if let Some(id) = c.model.card_id.clone().filter(|_| c.model.owned) {
                                c.index["loads"][id] = json!(secs.round());
                                self.save_index(&c);
                            }
                        }
                        c.model.phase = next.into();
                        changed = true;
                    }
                }
                None => {
                    if c.model.phase == "ready" {
                        c.model.phase = "loading".into();
                        changed = true;
                    }
                }
            }
        }
        if changed {
            if res.is_some() {
                self.refresh_guard();
            }
            self.emit_model();
        }
    }

    fn metrics_tick(&self) {
        let pid = {
            let mut c = self.lock();
            if !c.model.owned || c.model.metrics_busy {
                return;
            }
            c.model.metrics_busy = true;
            c.model.pid
        };
        let Some(pid) = pid else { return };
        let out = crate::os::weighs(pid);
        {
            let mut c = self.lock();
            c.model.metrics_busy = false;
            let parts: Vec<&str> = out.trim().split(' ').collect();
            if parts.len() == 2 {
                if let (Ok(v), Ok(r)) = (parts[0].parse(), parts[1].parse()) {
                    c.model.vram = Some(v);
                    c.model.ram = Some(r);
                }
            }
        }
        self.refresh_guard();
        self.emit_model_if_changed();
    }

    /// health every 1 s, guard every 5 s while no server of ours runs, metrics every 10 s, idle closer
    /// the owner's list of folders that stay on this PC is read again when its file has changed: before anything is sent, and each second
    pub(crate) fn boundary_look(self: &Arc<Self>) {
        if self.cfg.look() {
            self.boundary_tell();
            self.emit_projects();
            self.push_sessions();
        }
    }
    /// a folder on that list that is nowhere guards nothing, and nobody would notice
    fn boundary_tell(&self) {
        if let Some(t) = boundary_lost(&self.cfg) {
            self.emit(json!({"t": "tell", "text": t}));
        }
    }
    pub fn start_timers(self: &Arc<Self>) {
        self.notices_start();
        self.boundary_tell();
        let me = self.clone();
        std::thread::spawn(move || crate::points::tidy(&me.cfg));
        let me = self.clone();
        std::thread::spawn(move || {
            let idle_every = (me.cfg.idle_ms / 3).clamp(200, 30000);
            let tick = idle_every.min(1000);
            let (mut t_health, mut t_guard, mut t_metrics, mut t_idle, mut t_pulls, mut t_timed, mut t_cloud, mut t_keep) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
            loop {
                std::thread::sleep(Duration::from_millis(tick));
                if me.quitting.load(Ordering::SeqCst) {
                    return;
                }
                let now = now_ms();
                if now - t_health >= 1000 {
                    t_health = now;
                    me.boundary_look();
                    let m2 = me.clone();
                    std::thread::spawn(move || m2.health_tick());
                    me.films_tick();
                }
                if now - t_guard >= 5000 {
                    t_guard = now;
                    if !me.lock().model.owned {
                        let m2 = me.clone();
                        std::thread::spawn(move || {
                            m2.refresh_guard();
                            m2.emit_model_if_changed();
                        });
                    }
                }
                if now - t_cloud >= 20_000 {
                    t_cloud = now;
                    let m2 = me.clone();
                    std::thread::spawn(move || m2.cloud_tick());
                }
                // (recordings that are older than the owner said: at the start, and four times a day)
                if now - t_keep >= 6 * 3_600_000 {
                    t_keep = now;
                    let m2 = me.clone();
                    std::thread::spawn(move || crate::voice::keep::tidy(&m2.cfg.state_dir));
                }
                if now - t_pulls >= 300_000 {
                    t_pulls = now;
                    let m2 = me.clone();
                    std::thread::spawn(move || m2.pulls_tick());
                }
                // (a test looks by itself, with a clock of its own)
                if now - t_timed >= 3000 && !me.cfg.test_mode {
                    t_timed = now;
                    let m2 = me.clone();
                    std::thread::spawn(move || {
                        m2.pause_tick();
                        m2.timed_tick();
                        m2.hooks_tick(now_ms());
                        m2.taste_tick();
                        m2.scout_tick();
                    });
                }
                if now - t_metrics >= 10000 {
                    t_metrics = now;
                    let m2 = me.clone();
                    std::thread::spawn(move || m2.metrics_tick());
                }
                if now - t_idle >= idle_every {
                    t_idle = now;
                    me.close_idle();
                }
            }
        });
    }

    pub(crate) fn close_idle(self: &Arc<Self>) {
        let mut closed = false;
        {
            let mut c = self.lock();
            let now = now_ms();
            let room_at = self.room_at.load(Ordering::SeqCst);
            let caps = self.cap_at.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let old = |l: &Live| l.born <= room_at || l.id.as_ref().and_then(|i| caps.get(i)).is_some_and(|t| l.born <= *t) || l.card_id.as_ref().and_then(|i| caps.get(&format!("card:{}", i))).is_some_and(|t| l.born <= *t);
            let idle: Vec<u64> = c
                .lives
                .values()
                .filter(|l| l.id.is_some() && !l.streaming && !l.sending && l.pending.is_empty() && l.odtool.is_empty() && !l.kind.is_worker())
                // (a message waits for its model there: its program takes it)
                .filter(|l| !l.id.as_ref().is_some_and(|i| crate::chats::waits(&c.index, i)))
                // (one that started before the owner changed the level of its context, or the settings of its model, has the old one: context.rs, sets.rs)
                .filter(|l| now.saturating_sub(l.last_active) > self.cfg.idle_ms || (old(l) && now.saturating_sub(l.last_active) > 1500))
                // (a chat without a word in it is nowhere but in its child: closed, it could not be opened again)
                .filter(|l| l.file.as_ref().is_none_or(|f| Path::new(f).exists()))
                .map(|l| l.lid)
                .collect();
            for lid in idle {
                close_live(&mut c, lid);
                closed = true;
            }
        }
        if closed {
            self.push_sessions();
        }
    }

    // ---------------------------------------------------------------- Pi children
    pub(crate) fn spawn_pi(self: &Arc<Self>, c: &mut Core, cwd: &str, file: Option<&str>, thinking: Option<&str>, opts: &SpawnOpts) -> Result<u64, String> {
        let card = opts.card.clone().or_else(|| c.model.card.clone());
        // a Claude card: the Claude Code CLI adapter (claude.rs, extensions\claude-rpc.mjs) speaks the same RPC as Pi
        // a Gemini child's gate hook (installed by gemini_command in a worktree or an overlay) goes when that child has ended
        let mut gate: Option<std::path::PathBuf> = None;
        // a paid service's agent: its throw-away pass (service.rs)
        let mut pass = String::new();
        // the owner's per-project provider switch (Egress tab): a provider that is off gets no child at all
        if let Some(prov) = card.as_ref().map(|k| str_of(k, "provider")).filter(|p| crate::projects::is_cloud_provider(p)) {
            if let Some(pid) = opts.kind.record() {
                if c.projects.recs.get(pid).map(|r| r["egressOff"][prov] == json!(true)).unwrap_or(false) {
                    return Err(format!("{} is stopped for this project (its Permissions page): nothing is sent to {}.", crate::projects::provider_name(prov), crate::projects::provider_company(prov)));
                }
            }
        }
        let acc = self.account_start(c, opts);
        let mut cmd = if let Some(k) = card.as_ref().filter(|k| str_of(k, "provider") == "claude") {
            self.claude_command(k, cwd, file, thinking, opts, &acc)?
        } else if let Some(k) = card.as_ref().filter(|k| str_of(k, "provider") == "gemini") {
            // Gemini: the Antigravity CLI adapter (gemini.rs, extensions\gemini-rpc.mjs) behind Vabrik's gate hook
            let (c, g) = self.gemini_command(k, cwd, file, thinking, opts)?;
            gate = Some(g);
            c
        } else if let Some(k) = card.as_ref().filter(|k| str_of(k, "provider") == "codex") {
            // Codex: the Codex CLI adapter (codex.rs, extensions\codex-rpc.mjs)
            self.codex_command(k, cwd, file, thinking, opts)?
        } else if let Some(k) = card.as_ref().filter(|k| str_of(k, "provider") == "devin") {
            // Devin: the Devin CLI adapter (devin.rs, extensions\devin-rpc.mjs)
            self.devin_command(k, cwd, file, thinking, opts)?
        } else if let Some(k) = card.as_ref().filter(|k| crate::pictures::draws(k)) {
            // a model that makes pictures (pictures.rs, extensions\pictures-rpc.mjs)
            if opts.kind != LiveKind::Plain {
                return Err(crate::pictures::only_chats(k));
            }
            self.picture_command(k, cwd, file)?
        } else if opts.kind == LiveKind::Research {
            // a research chat: extensions\research-rpc.mjs, which has a search and a page reader and nothing else
            self.research_command(file, &card.as_ref().map(|k| k["askedBy"].clone()).unwrap_or(Value::Null))?
        } else {
            // a local model: what it may look up while it works (lookup.rs, extensions\lookup.ts)
            let mut o = opts.clone();
            let ext = crate::projects::ext_dir(&self.cfg).join("lookup.ts");
            if ext.is_file() {
                o.pre_ext.push(ext);
                o.env.push(("OD_LOOK".into(), self.look_env(&opts.kind, cwd).to_string()));
            }
            // (and Vabrik's own tools: toolbox/way.rs)
            let ext = crate::projects::ext_dir(&self.cfg).join("toolbox.ts");
            if ext.is_file() {
                o.pre_ext.push(ext);
                o.env.push(("OD_TOOLBOX".into(), crate::toolbox::way::offer_in(&self.cfg, cwd, 900).to_string()));
            }
            // (grep and find that work without programs which are not here; a chat without a list of tools gets them where there are files)
            let ext = crate::projects::ext_dir(&self.cfg).join("search.ts");
            if ext.is_file() {
                o.pre_ext.push(ext);
                o.env.push(("OD_SHUT".into(), crate::toolbox::Shut::new(&self.cfg, Path::new(cwd), Path::new(cwd), false, &[]).told().to_string()));
                if !o.extra.iter().any(|a| a == "--tools") {
                    o.env.push(("OD_SEARCH".into(), "chat".into()));
                }
            }
            if let Some(k) = card.as_ref().filter(|k| str_of(k, "provider") == crate::service::PROVIDER) {
                let dir = o.agent_dir.clone().unwrap_or_else(|| self.agent_dir_for(k));
                write_json(&dir.join("models.json"), &self.service_agent(k)?).map_err(|e| format!("The settings for {} could not be written: {}", str_of(k, "label"), e))?;
                o.agent_dir = Some(dir);
                pass = self.service_pass(k);
                o.env.push(("VABRIK_PASS".into(), pass.clone()));
            }
            self.pi_command(cwd, file, thinking, &o, card.as_ref())
        };
        let mut child = match cmd.spawn() {
            Ok(ch) => ch,
            Err(e) => {
                if let Some(g) = &gate {
                    crate::gemini::remove_gate(g);
                }
                return Err(format!("Pi did not start: {}", e));
            }
        };
        let (lid, exited, read) = match self.attach_child(c, &mut child, cwd, file, thinking, opts, card) {
            Ok(x) => x,
            Err(e) => {
                kill_tree(child.id());
                let _ = child.wait();
                if let Some(g) = &gate {
                    crate::gemini::remove_gate(g);
                }
                return Err(e);
            }
        };
        if let Some(l) = c.lives.get_mut(&lid) {
            l.account.id = acc;
        }
        self.service_bind(&pass, lid);
        let me = self.clone();
        std::thread::spawn(move || {
            let code = child.wait().ok().and_then(|s| s.code());
            exited.store(true, Ordering::SeqCst);
            // (its last words may still be on their way here: both readers let go of this when they are through. Not longer than this: something
            // it left running can hold its output open)
            let _ = read.recv_timeout(std::time::Duration::from_secs(2));
            if let Some(g) = &gate {
                crate::gemini::remove_gate(g);
            }
            me.service_ended(lid);
            me.child_exited(lid, code);
        });
        Ok(lid)
    }

    pub(crate) fn pi_command(&self, cwd: &str, file: Option<&str>, thinking: Option<&str>, opts: &SpawnOpts, card: Option<&Value>) -> Command {
        let cfg = &self.cfg;
        let card = card.cloned();
        let agent_dir = opts.agent_dir.clone().unwrap_or_else(|| if card.is_some() { cfg.gen_agent_dir.clone() } else { cfg.agent_dir.clone() });
        // policy "network for local agents" (policies.rs; the file is written before a project child starts): off = today's
        // --offline and PI_OFFLINE=1; a forced local-only project always has it off
        let net = crate::policies::local_network(cfg, &opts.kind);
        let mut args: Vec<String> = vec![
            cfg.pi_cli.to_string_lossy().into_owned(),
            "--offline".into(),
            "--agent-dir".into(),
            agent_dir.to_string_lossy().into_owned(),
            "--session-dir".into(),
            opts.session_dir.clone().unwrap_or_else(|| cfg.sessions_dir.clone()).to_string_lossy().into_owned(),
            "--model".into(),
            match &card {
                Some(k) => format!("{}/{}", if str_of(k, "provider") == crate::service::PROVIDER { crate::service::PROVIDER } else { "local" }, str_of(&k["api"], "modelId")),
                None => cfg.model.clone(),
            },
            "--mode".into(),
            "rpc".into(),
        ];
        for e in &opts.pre_ext {
            args.push("-e".into());
            args.push(e.to_string_lossy().into_owned());
        }
        args.extend([
            "-e".into(),
            cfg.root.join("extensions").join("approve.ts").to_string_lossy().into_owned(),
            "-e".into(),
            cfg.root.join("extensions").join("loopguard.ts").to_string_lossy().into_owned(),
        ]);
        for e in &opts.post_ext {
            args.push("-e".into());
            args.push(e.to_string_lossy().into_owned());
        }
        args.extend(opts.extra.iter().cloned());
        if let Some(t) = thinking.filter(|t| !t.is_empty()) {
            args.push("--thinking".into());
            args.push(t.into());
        }
        if let Some(f) = file {
            args.push("--session".into());
            args.push(f.into());
        }
        if net {
            args.retain(|a| a != "--offline");
        }
        let mut cmd = Command::new(&cfg.node);
        cmd.args(&args).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, cfg);
        if net {
            cmd.env_remove("PI_OFFLINE");
        }
        // how much this model may think for one answer: two of them can be at work side by side, and guard.json has room for one number
        if let Some(n) = card.as_ref().and_then(|k| k["guard"]["budgetChars"].as_f64()) {
            cmd.env("QD_BUDGET_CHARS", format!("{}", n as u64));
        }
        for (k, v) in &opts.env {
            cmd.env(k, v);
        }
        hidden(&mut cmd);
        cmd
    }

    /// a started child (Pi or the Claude adapter): its Live record and the stdout / stderr readers
    #[allow(clippy::too_many_arguments)]
    fn attach_child(self: &Arc<Self>, c: &mut Core, child: &mut std::process::Child, cwd: &str, file: Option<&str>, thinking: Option<&str>, opts: &SpawnOpts, card: Option<Value>) -> Result<(u64, Arc<AtomicBool>, std::sync::mpsc::Receiver<()>), String> {
        self.note_spawned(child.id());
        let lid = c.next_lid;
        c.next_lid += 1;
        let exited = Arc::new(AtomicBool::new(false));
        let stdout = child.stdout.take().ok_or("no stdout")?;
        let stderr = child.stderr.take().ok_or("no stderr")?;
        let live = Live {
            lid,
            id: None,
            cwd: cwd.to_string(),
            file: file.map(String::from),
            streaming: false,
            sending: false,
            halted: false,
            got_delta: false,
            summing: false,
            error: None,
            last_active: now_ms(),
            heard: now_ms(),
            born: now_ms(),
            pending: vec![],
            reqs: HashMap::new(),
            seq: 0,
            thinking_level: thinking.filter(|t| !t.is_empty()).unwrap_or("high").to_string(),
            levels: levels_of(card.as_ref()),
            ctx_window: card.as_ref().and_then(|k| k["api"]["contextWindow"].as_u64()).unwrap_or(131072),
            first_delta_at: 0,
            stderr: String::new(),
            stdin: child.stdin.take().map(Mail::to),
            pid: child.id(),
            remote: None,
            exited: exited.clone(),
            kind: opts.kind.clone(),
            card_id: card.as_ref().map(|k| str_of(k, "id").to_string()),
            label: card.as_ref().map(card_name).unwrap_or_default(),
            turn_at: 0,
            account: Default::default(),
            last_text: String::new(),
            stop: String::new(),
            ask: None,
            settled: vec![],
            lease: None,
            odtool: vec![],
            team: vec![],
            looking: false,
            attached: vec![],
            asked: card.as_ref().is_some_and(|k| k["askedBy"].is_object()),
            snap: None,
            turns: 0,
            usage: Value::Null,
            partial: None,
            open_user: None,
            asked_at: 0,
            open_tools: vec![],
            far: Default::default(),
            looks: Default::default(),
            tool_now: None,
        };
        c.lives.insert(lid, live);
        let (through, read) = channel::<()>();
        // stdout: strict LF framing
        let (me, t2) = (self.clone(), through.clone());
        std::thread::spawn(move || {
            let _t = t2;
            let mut out = stdout;
            let mut fr = LineFramer::default();
            let mut buf = vec![0u8; 65536];
            loop {
                let n = match out.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                for line in fr.push(&buf[..n]) {
                    if let Ok(v) = serde_json::from_str::<Value>(&line) {
                        me.on_pi(lid, v);
                    }
                }
            }
        });
        let me = self.clone();
        std::thread::spawn(move || {
            let _t = through;
            let mut err = stderr;
            let mut buf = vec![0u8; 8192];
            loop {
                let n = match err.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let s = String::from_utf8_lossy(&buf[..n]).into_owned();
                let mut c = me.lock();
                if let Some(l) = c.lives.get_mut(&lid) {
                    l.stderr.push_str(&s);
                    keep_tail(&mut l.stderr, 4000);
                }
            }
        });
        Ok((lid, exited, read))
    }

    /// a role's Pi on another PC (nodes.rs): a Live with no local process; its lines arrive through `on_pi` from the link
    /// reader and `w` sends this PC's lines over the link
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn attach_remote(&self, c: &mut Core, cwd: &str, thinking: &str, kind: LiveKind, card: &Value, node: &str, w: Box<dyn Write + Send>) -> (u64, Arc<AtomicBool>) {
        let lid = c.next_lid;
        c.next_lid += 1;
        let exited = Arc::new(AtomicBool::new(false));
        let live = Live {
            lid,
            id: None,
            cwd: cwd.to_string(),
            file: None,
            streaming: false,
            sending: false,
            halted: false,
            got_delta: false,
            summing: false,
            error: None,
            last_active: now_ms(),
            heard: now_ms(),
            born: now_ms(),
            pending: vec![],
            reqs: HashMap::new(),
            seq: 0,
            thinking_level: if thinking.is_empty() { "high".to_string() } else { thinking.to_string() },
            levels: levels_of(Some(card)),
            ctx_window: card["api"]["contextWindow"].as_u64().unwrap_or(131072),
            first_delta_at: 0,
            stderr: String::new(),
            stdin: Some(w),
            pid: 0,
            remote: Some(node.to_string()),
            exited: exited.clone(),
            kind,
            card_id: Some(format!("node:{}", str_of(card, "id"))),
            label: card_name(card),
            turn_at: 0,
            account: Default::default(),
            last_text: String::new(),
            stop: String::new(),
            ask: None,
            settled: vec![],
            lease: None,
            odtool: vec![],
            team: vec![],
            looking: false,
            attached: vec![],
            asked: false,
            snap: None,
            turns: 0,
            usage: Value::Null,
            partial: None,
            open_user: None,
            asked_at: 0,
            open_tools: vec![],
            far: Default::default(),
            looks: Default::default(),
            tool_now: None,
        };
        c.lives.insert(lid, live);
        (lid, exited)
    }

    pub(crate) fn child_exited(self: &Arc<Self>, lid: u64, code: Option<i32>) {
        let mut dead = None;
        let mut asked = vec![];
        let (mut disp, mut over) = (None, None);
        {
            let mut c = self.lock();
            // (nobody finds it any more: the next message starts another one)
            let sid = c.lives.get(&lid).and_then(|l| l.id.clone());
            if let Some(id) = sid.as_ref().filter(|id| c.by_sid.get(*id) == Some(&lid)) {
                c.by_sid.remove(id);
            }
            if let Some(l) = c.lives.get_mut(&lid) {
                if let LiveKind::Disp { pid, sub, .. } = &l.kind {
                    disp = Some((pid.clone(), sub.clone()));
                }
                asked.extend(std::mem::take(&mut l.pending).into_iter().map(|(r, _)| json!({"t": "approval_done", "sid": l.id, "reqId": r, "allow": false})));
                let who = if l.label.is_empty() { "The model".to_string() } else { l.label.clone() };
                let tail = tail_chars(l.stderr.trim(), 300);
                let msg = format!("{}'s program ended by itself{}.{}{}", who, code.map(|c| format!(" (code {})", c)).unwrap_or_default(), if l.streaming { " Send your message again." } else { "" }, if tail.is_empty() { tail } else { format!(" Its last words: {}", tail) });
                if l.streaming && !l.kind.is_worker() {
                    l.streaming = false;
                    l.error = Some(msg.clone());
                    over = sid.clone();
                }
                if let Some(id) = &sid {
                    c.dead_errors.insert(id.clone(), msg.clone());
                    dead = Some((id.clone(), msg));
                }
            }
        }
        // (nobody is there any more to hear the answer to its cards)
        for e in asked {
            self.emit(e);
        }
        // it died in the middle of an answer: that turn is over, as one that failed
        if let Some(sid) = over {
            self.point_over(lid, false);
            let e = self.turn_ended(lid, false);
            let n = self.txseq.fetch_add(1, Ordering::SeqCst) + 1;
            self.emit(json!({"t": "working", "sid": sid, "on": false, "aborted": false, "seq": n}));
            e.into_iter().for_each(|e| self.emit(e));
        }
        let gone = self.lock().lives.remove(&lid);
        drop(gone);
        if let Some((sid, text)) = dead {
            self.emit(json!({"t": "error", "sid": sid, "text": text}));
        }
        if let Some((pid, sub)) = disp.filter(|_| !self.quitting.load(std::sync::atomic::Ordering::SeqCst)) {
            self.disp_died(&pid, &sub);
        }
        self.push_sessions();
    }

    pub(crate) fn send(&self, c: &mut Core, lid: u64, v: &Value) {
        if let Some(l) = c.lives.get_mut(&lid) {
            if let Some(w) = l.stdin.as_mut() {
                write_line(w, v);
            }
        }
    }

    /// one request with an id; waits for Pi's response
    pub fn request(&self, lid: u64, typ: &str, extra: Value, timeout_ms: u64) -> Result<Value, String> {
        let (tx, rx) = channel();
        let id;
        {
            let mut c = self.lock();
            let Some(l) = c.lives.get_mut(&lid) else { return Err("pi exited".into()) };
            l.seq += 1;
            id = format!("r{}", l.seq);
            l.reqs.insert(id.clone(), tx);
            let mut o = Map::new();
            o.insert("id".into(), json!(id));
            o.insert("type".into(), json!(typ));
            if let Some(e) = extra.as_object() {
                for (k, v) in e {
                    o.insert(k.clone(), v.clone());
                }
            }
            if let Some(w) = l.stdin.as_mut() {
                write_line(w, &Value::Object(o));
            }
        }
        match rx.recv_timeout(Duration::from_millis(timeout_ms)) {
            Ok(r) => r,
            Err(RecvTimeoutError::Disconnected) => Err("pi exited".into()),
            Err(RecvTimeoutError::Timeout) => {
                let mut c = self.lock();
                if let Some(l) = c.lives.get_mut(&lid) {
                    l.reqs.remove(&id);
                }
                Err(format!("timeout: {}", typ))
            }
        }
    }

    /// Pi event -> UI event
    pub(crate) fn on_pi(self: &Arc<Self>, lid: u64, ev: Value) {
        let typ = str_of(&ev, "type").to_string();
        let mut out: Vec<Value> = vec![];
        let mut push = false;
        let mut stats = false;
        let mut far = None;
        let mut left = None;
        let mut seen = None;
        let mut sessions_now = false;
        let mut turn_end = false;
        let mut odtool: Option<(String, Value)> = None;
        // an answer that is whole: whose, its words, the folder, the project, when it was asked for
        let mut made: Option<(String, String, String, Option<String>, u64)> = None;
        let mut look: Option<(String, Value)> = None;
        let mut egress: Option<(LiveKind, Option<String>, Option<String>)> = None;
        let mut sendcheck: Option<(String, Value)> = None;
        let mut disp_end: Option<bool> = None;
        let mut usage_rec: Option<(LiveKind, Value, Option<String>)> = None;
        let mut plan: Option<(Value, Option<String>, String)> = None;
        let mut suggest: Option<(String, String)> = None;
        let mut _lease = None;
        let mut auto_yes: Option<(crate::rules::ApprovalCtx, Value, Value, Option<String>)> = None;
        // the run timeline (timeline.rs): who this child is, and what to append once the lock is released
        let mut tl_ag: Option<(String, Value)> = None;
        let mut tl_out: Vec<Value> = vec![];
        let mut tl_card: Option<(String, Value)> = None;
        let mut deleting: Option<(String, Value, Vec<PathBuf>, crate::freedom::Known)> = None;
        // what the owner has not seen yet (atwork.rs): a turn that began takes the mark away, one that ended sets it
        let (mut unmark, mut over): (Option<String>, Option<bool>) = (None, None);
        // cards that nobody waits for any more
        let mut void: Vec<String> = vec![];
        {
            let mut guard = self.lock();
            // one &mut Core, so a live child and the project records can be used together (approval rules)
            let c: &mut Core = &mut guard;
            let mut tps_set = None;
            let mut held_back = None;
            if matches!(typ.as_str(), "agent_start" | "agent_settled" | "tool_execution_start" | "extension_ui_request") {
                tl_ag = c.lives.get(&lid).and_then(|l| crate::timeline::agent_of(c, &l.kind, l.card_id.as_deref(), l.id.as_deref()));
            }
            // how much this chat may do without asking (freedom.rs)
            let free = if typ == "extension_ui_request" { c.lives.get(&lid).map(|l| self.freedom_of(c, Some(&l.kind), l.id.as_deref().unwrap_or(""))).unwrap_or_default() } else { Default::default() };
            let Some(l) = c.lives.get_mut(&lid) else { return };
            let sid = json!(l.id);
            if typ != "response" {
                l.heard = now_ms();
            }
            // the architect and its dispatcher both call Vabrik's tools
            let is_orch = matches!(l.kind, LiveKind::Orch { .. } | LiveKind::Disp { .. });
            let is_arch = matches!(l.kind, LiveKind::Orch { .. });
            // a sub-agent calls one Vabrik tool: run_tests (the owner's test command, in its own folder)
            let is_sub = matches!(l.kind, LiveKind::Sub { .. });
            // Pi takes a tool's result into its list a moment after it says the tool is done; the adapters do it before
            let is_pi = l.kind != LiveKind::Research && !l.card_id.as_deref().is_some_and(crate::claude::is_cli_card);
            match typ.as_str() {
                // the Claude adapter: one send to Anthropic (egress log)
                "od_egress" => egress = Some((l.kind.clone(), l.card_id.clone(), l.id.clone())),
                // a cloud CLI's own count of one turn (tokens, cost, per model): the numbers its provider bills
                "od_usage" => {
                    // (what a paid service took is counted where it is sent: service.rs)
                    if !l.card_id.as_deref().is_some_and(|c| c.starts_with("service:")) {
                        add_usage(&mut l.usage, &ev);
                        out.push(json!({"t": "usage", "sid": sid, "turn": ev, "total": l.usage}));
                        usage_rec = Some((l.kind.clone(), l.usage.clone(), l.id.clone()));
                    }
                }
                // how full the owner's subscription is, as Claude's program said with an answer (plans.rs)
                // the next message, as Claude's own program expects it (suggest.rs)
                "od_suggest" => suggest = l.id.clone().map(|id| (id, str_of(&ev, "text").to_string())),
                "od_steer" => held_back = Some(str_of(&ev, "qid").to_string()),
                "od_plan" => {
                    crate::accounts::heard(&mut l.account, &ev["info"]);
                    plan = Some((ev["info"].clone(), l.id.clone().filter(|_| matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. })), crate::accounts::key(&l.account.id)));
                }
                "response" => {
                    if let Some(tx) = l.reqs.remove(str_of(&ev, "id")) {
                        let mut ev = ev.clone();
                        if ev["command"] == json!("get_messages") {
                            // the child's list as of now, in the order of its own events: every event up to "seq" is in it
                            let now = self.txseq.load(Ordering::SeqCst);
                            let seq = l.open_user.iter().chain(l.open_tools.iter().map(|x| &x.1)).map(|n| n - 1).min().unwrap_or(now).min(now);
                            ev["od"] = json!({"seq": seq, "streaming": l.streaming, "partial": l.partial});
                        }
                        let r = if ev["success"] == json!(false) {
                            Err(ev["error"].as_str().filter(|s| !s.is_empty()).unwrap_or("command failed").to_string())
                        } else {
                            Ok(ev.clone())
                        };
                        let _ = tx.send(r);
                    }
                }
                "agent_start" => {
                    l.streaming = true;
                    l.sending = false;
                    l.got_delta = false;
                    l.error = None;
                    l.turn_at = now_ms();
                    l.last_text.clear();
                    l.stop.clear();
                    unmark = l.id.clone();
                    l.last_active = now_ms();
                    push = true;
                    out.push(json!({"t": "working", "sid": sid, "on": true}));
                    if let Some((_, st)) = &tl_ag {
                        tl_out.push(crate::timeline::bar(st, "work", "b", &format!("{}:work", str_of(st, "a")), ""));
                    }
                }
                "agent_settled" => {
                    l.streaming = false;
                    l.partial = None;
                    l.open_user = None;
                    l.open_tools.clear();
                    l.far.clear();
                    l.last_active = now_ms();
                    l.turns += 1;
                    // a card belongs to the turn that asked: an answer to it now would let something run that nobody waits for
                    for (r, _) in std::mem::take(&mut l.pending) {
                        l.say(&json!({"type": "extension_ui_response", "id": r, "cancelled": true}));
                        out.push(json!({"t": "approval_done", "sid": sid, "reqId": r, "allow": false}));
                        void.push(r);
                    }
                    for tx in l.settled.drain(..) {
                        let _ = tx.send(truthy(&ev["aborted"]));
                    }
                    _lease = l.lease.take();
                    l.team.clear();
                    turn_end = is_arch;
                    over = Some(truthy(&ev["aborted"]));
                    if matches!(l.kind, LiveKind::Disp { .. }) {
                        disp_end = Some(truthy(&ev["aborted"]));
                    }
                    push = true;
                    out.push(json!({"t": "working", "sid": sid, "on": false, "aborted": truthy(&ev["aborted"])}));
                    stats = true;
                    if let Some((_, st)) = &tl_ag {
                        let mut e = crate::timeline::bar(st, "work", "e", &format!("{}:work", str_of(st, "a")), "");
                        if truthy(&ev["aborted"]) {
                            e["d"] = json!({"aborted": true});
                        }
                        tl_out.push(e);
                    }
                }
                // whoever asked waits no longer (gemini-rpc.mjs)
                "card_gone" => {
                    let id = str_of(&ev, "id");
                    if let Some(k) = l.pending.iter().position(|p| p.0 == id) {
                        l.pending.remove(k);
                        out.push(json!({"t": "approval_done", "sid": sid, "reqId": id, "allow": false}));
                        void.push(id.to_string());
                        push = true;
                    }
                }
                "message_start" => {
                    let m = &ev["message"];
                    match m["role"].as_str() {
                        Some("user") => {
                            let mut e = json!({"t": "user", "sid": sid, "text": crate::keeps::shown(&text_of(&m["content"])), "at": m["timestamp"]});
                            crate::timed::dress(&text_of(&m["content"]), &mut e);
                            crate::attach::dress(&self.cfg, &mut e);
                            out.push(e);
                        }
                        Some("assistant") => {
                            l.first_delta_at = 0;
                            l.partial = Some(vec![]);
                            out.push(json!({"t": "msg_start", "sid": sid, "at": m["timestamp"], "by": crate::chats::by_card(l.card_id.as_deref(), &l.label)}));
                        }
                        _ => {}
                    }
                }
                "message_update" => {
                    let a = &ev["assistantMessageEvent"];
                    l.last_active = now_ms();
                    let at = str_of(a, "type");
                    if at == "thinking_delta" || at == "text_delta" {
                        if l.first_delta_at == 0 {
                            l.first_delta_at = now_ms();
                        }
                        if !l.got_delta {
                            l.got_delta = true;
                            push = true;
                        }
                        let kind = if at == "thinking_delta" { "thinking" } else { "text" };
                        crate::chats::grow(l.partial.get_or_insert_with(Vec::new), kind, &a["contentIndex"], str_of(a, "delta"));
                        out.push(json!({"t": "delta", "sid": sid, "kind": kind, "idx": a["contentIndex"], "delta": a["delta"]}));
                    } else if at == "toolcall_end" {
                        let tc = &a["toolCall"];
                        l.partial.get_or_insert_with(Vec::new).push(json!({"type": "toolCall", "id": tc["id"], "name": tc["name"], "args": tc["arguments"]}));
                        out.push(json!({"t": "toolcall", "sid": sid, "id": tc["id"], "name": tc["name"], "args": tc["arguments"]}));
                    }
                }
                "message_end" => {
                    let m = &ev["message"];
                    if m["role"] == json!("user") {
                        l.open_user = None;
                        l.asked_at = m["timestamp"].as_u64().unwrap_or_else(now_ms);
                    }
                    if m["role"] == json!("toolResult") {
                        l.open_tools.retain(|x| m["toolCallId"] != json!(x.0));
                    }
                    if m["role"] == json!("assistant") {
                        // (a model that this account may not use is said in plain words: barred.rs)
                        let why = self.barred_heard(m, &l.account.id).or_else(|| crate::cards::said_no(str_of(m, "errorMessage"))).map(|t| json!(t)).unwrap_or_else(|| m["errorMessage"].clone());
                        l.partial = None;
                        let o = m["usage"]["output"].as_f64().unwrap_or(0.0);
                        let dt = if l.first_delta_at > 0 { (now_ms() - l.first_delta_at) as f64 / 1000.0 } else { 0.0 };
                        let tps = if o > 0.0 && dt > 0.05 { Some(o / dt) } else { None };
                        tps_set = tps;
                        let t = text_of(&m["content"]);
                        if !t.trim().is_empty() {
                            l.last_text = tail_chars(&t, 2000);
                            if let Some(s) = sid.as_str() {
                                made = Some((s.to_string(), t, l.cwd.clone(), l.kind.record().map(String::from), l.asked_at));
                            }
                        }
                        l.stop = str_of(m, "stopReason").to_string();
                        if m["stopReason"] == json!("error") {
                            l.error = Some(why.as_str().filter(|s| !s.is_empty()).unwrap_or("error").to_string());
                            push = true;
                        }
                        out.push(json!({"t": "msg_end", "sid": sid, "stopReason": m["stopReason"], "error": why, "tps": tps, "usage": m["usage"]}));
                        if truthy(&m["usage"]["totalTokens"]) {
                            out.push(json!({"t": "ctx", "sid": sid, "tokens": m["usage"]["totalTokens"], "window": l.ctx_window}));
                        }
                    }
                }
                // older messages are being summed up, or were (context.rs)
                "compaction_start" => {
                    l.last_active = now_ms();
                    l.summing = true;
                    out.push(json!({"t": "room", "sid": sid, "on": true, "why": ev["reason"]}));
                }
                "compaction_end" => {
                    l.summing = false;
                    let r = &ev["result"];
                    let failed = r.is_null().then(|| ev["errorMessage"].as_str().unwrap_or(if ev["aborted"] == json!(true) { "stopped" } else { "it did not work" }).to_string());
                    out.push(json!({"t": "room", "sid": sid, "on": false, "why": ev["reason"], "before": r["tokensBefore"], "after": r["estimatedTokensAfter"], "error": failed}));
                    if let Some(n) = r["estimatedTokensAfter"].as_u64() {
                        out.push(json!({"t": "ctx", "sid": sid, "tokens": n, "window": l.ctx_window}));
                    }
                }
                "tool_execution_start" => {
                    out.push(json!({"t": "tool_start", "sid": sid, "id": ev["toolCallId"], "name": ev["toolName"], "args": ev["args"]}));
                    if let Some(p) = crate::seen::file_of(str_of(&ev, "toolName"), &ev["args"], &l.cwd).filter(|_| l.remote.is_none()) {
                        l.looks.insert(str_of(&ev, "toolCallId").into(), p);
                    }
                    if crate::far::runs(str_of(&ev, "toolName")) && l.pid != 0 {
                        l.far.insert(str_of(&ev, "toolCallId").into());
                        far = Some((str_of(&ev, "toolCallId").to_string(), l.cwd.clone()));
                        // (what it leaves running belongs to the chat of the owner: a sub-agent's to its architect's)
                        left = Some((l.pid, str_of(&ev, "toolCallId").to_string(), match &l.kind { LiveKind::Sub { parent, .. } | LiveKind::Disp { parent, .. } => parent.clone(), _ => l.id.clone().unwrap_or_default() }, ev["args"].clone()));
                    }
                    if let Some((_, st)) = &tl_ag {
                        let name = str_of(&ev, "toolName");
                        tl_out.push(crate::timeline::mark(st, "tool", &crate::timeline::tool_label(name, &ev["args"]), json!({"name": name, "toolId": ev["toolCallId"], "args": crate::timeline::cap_value(&ev["args"], 300), "sid": sid})));
                    }
                }
                // where a tool stands that takes a while: the pictures helper says it (extensions\pictures-rpc.mjs)
                "tool_execution_update" if self.local_card(l.card_id.as_deref().unwrap_or("")).is_some_and(|k| crate::pictures::draws(&k)) => {
                    let t: String = text_of(&ev["partialResult"]["content"]).chars().take(80).collect();
                    l.tool_now = Some((str_of(&ev, "toolCallId").to_string(), t.clone()));
                    out.push(json!({"t": "tool_now", "sid": sid, "id": ev["toolCallId"], "text": t}));
                }
                "tool_execution_end" => {
                    l.far.remove(str_of(&ev, "toolCallId"));
                    let (file, pics) = (l.looks.remove(str_of(&ev, "toolCallId")), crate::seen::data_of(&ev["result"]["content"]));
                    if let Some(id) = l.id.clone().filter(|_| !truthy(&ev["isError"])) {
                        let w = if pics.is_empty() { file.map(crate::seen::Look::File) } else { Some(crate::seen::Look::Data(pics)) };
                        seen = w.map(|w| (id, str_of(&ev, "toolCallId").to_string(), w));
                    }
                    let mut e = json!({"t": "tool_end", "sid": sid, "id": ev["toolCallId"], "name": ev["toolName"],
                        "text": text_of(&ev["result"]["content"]), "isError": truthy(&ev["isError"])});
                    if let Some(rec) = l.kind.record().and_then(|p| c.projects.recs.get(p)) {
                        crate::pages::name_page(rec, &mut e);
                    }
                    out.push(e);
                }
                "extension_error" => out.push(json!({"t": "notice", "sid": sid, "level": "error",
                    "text": format!("Extension error ({}): {}", js_or_undef(&ev["event"]), js_or_undef(&ev["error"]))})),
                "auto_retry_start" => out.push(json!({"t": "notice", "sid": sid, "level": "warn",
                    "text": format!("Retrying ({}/{}): {}", js_or_undef(&ev["attempt"]), js_or_undef(&ev["maxAttempts"]), js_or_undef(&ev["errorMessage"]))})),
                "extension_ui_request" => {
                    let method = str_of(&ev, "method");
                    let title = ev["title"].as_str();
                    if method == "select" && title.map(|t| t.starts_with("H1APPROVE:")).unwrap_or(false) {
                        let p = serde_json::from_str::<Value>(&title.unwrap()[10..]).ok().filter(|v| !v.is_null()).unwrap_or(json!({"tool": "?", "input": {}}));
                        let req = str_of(&ev, "id").to_string();
                        // (what this card would change of Vabrik itself: such a one is always the owner's, and says so)
                        let own = if l.remote.is_none() { crate::freedom::own_change(&self.cfg, &c.projects, &l.kind, &l.cwd, &p) } else { None };
                        // Vabrik's own orchestration tools touch nothing themselves (each sub-agent asks for its own
                        // writes and commands), so the orchestrator's call to them is answered here without a card
                        // (nor does a look-up on this PC, or a question to the web when the owner said no card is needed:
                        // it was checked before this, lookup.ts look_check, and is again when it is asked)
                        let look = matches!(str_of(&p, "tool"), "library" | "research") && l.remote.is_none() && {
                            let r = crate::lookup::rules_for(&self.cfg, &l.kind, &l.cwd);
                            if str_of(&p, "tool") == "library" { r.library } else { r.web == "on" }
                        };
                        // (nor does a tool of the toolbox: it only reads, way.rs decides which file, and asks before one is written)
                        let look = look || (l.remote.is_none() && crate::toolbox::way::ours(str_of(&p, "tool")));
                        // (nor does opening a file the owner sent along in this very chat)
                        let look = look || (l.remote.is_none() && crate::attach::mine(&self.cfg, &l.attached, str_of(&p, "tool"), &p["input"], &l.cwd));
                        if p["git"] == json!(true) {
                            // (no card: may git change something here, before the command itself asks? freedom.rs)
                            let yes = l.remote.is_none() && crate::freedom::git_too(&self.cfg, &c.projects, &l.kind, free);
                            if let Some(w) = l.stdin.as_mut() {
                                write_line(w, &json!({"type": "extension_ui_response", "id": req, "value": if yes { "Allow" } else { "Deny" }}));
                            }
                        } else if look || (is_orch && crate::projects::OD_TOOLS.contains(&str_of(&p, "tool"))) || (is_sub && str_of(&p, "tool") == "run_tests") {
                            let r = json!({"type": "extension_ui_response", "id": req, "value": "Allow"});
                            if let Some(w) = l.stdin.as_mut() {
                                write_line(w, &r);
                            }
                        } else {
                            // the project's approval rules (rules.rs): a match is answered here and logged; otherwise the
                            // card carries what "Always allow for this project" would make, or why it is never automatic
                            let mut p = p;
                            // (the chat of somebody who does not write code: what goes beyond its folder is no question, alone.rs)
                            let itself = (free == crate::freedom::Freedom::Alone && l.remote.is_none()).then(|| crate::alone::judge(&self.cfg, &c.projects, &l.kind, &l.cwd, &p));
                            let refused = match &itself {
                                Some(crate::alone::Step::No(w)) => Some(w.clone()),
                                _ => None,
                            };
                            let ruled = if let Some(k) = own {
                                p["own"] = crate::own::words(k);
                                p["never"] = json!("It changes Vabrik itself.");
                                None
                            } else {
                                crate::rules::on_card(&c.projects, &l.kind, l.remote.is_none().then_some(l.cwd.as_str()), &mut p)
                            };
                            if let Some((mut ctx, rule)) = ruled {
                                if is_arch {
                                    // (the chat may have another model than the project's architect)
                                    ctx.model = crate::chats::by_card(l.card_id.as_deref(), &l.label);
                                    ctx.label = l.label.clone();
                                }
                                let r = json!({"type": "extension_ui_response", "id": req, "value": "Allow"});
                                if let Some(w) = l.stdin.as_mut() {
                                    write_line(w, &r);
                                }
                                auto_yes = Some((ctx, rule, p, l.id.clone()));
                            } else if let Some(w) = refused {
                                l.say(&json!({"type": "extension_ui_response", "id": req, "value": format!("Deny:{}", w)}));
                                if let Some((_, st)) = &tl_ag {
                                    let what = crate::rules::card_what(&p);
                                    let x = format!("{} {}", str_of(&p, "tool"), what.rsplit(['/', '\\']).next().unwrap_or(&what));
                                    tl_out.push(crate::timeline::mark(st, "deny", &x, json!({"tool": p["tool"], "what": what, "toolId": p["id"], "by": "Vabrik", "sid": sid})));
                                }
                            } else if let Some(crate::alone::Step::Look(to, known)) = itself {
                                l.odtool.push(req.clone());
                                deleting = Some((req.clone(), p, to, known));
                            } else {
                                let go = if let Some(crate::alone::Step::Go(by)) = itself { Ok(by) } else if itself.is_some() { Err(None) } else if l.remote.is_none() { crate::freedom::goes(&self.cfg, &c.projects, &l.kind, &l.cwd, &p, free) } else { Err(None) };
                                if let Ok(by) = go {
                                    let r = json!({"type": "extension_ui_response", "id": req, "value": "Allow"});
                                    if let Some(w) = l.stdin.as_mut() {
                                        write_line(w, &r);
                                    }
                                    if let Some((_, st)) = &tl_ag {
                                        let what = crate::rules::card_what(&p);
                                        let x = format!("{} {}", str_of(&p, "tool"), what.rsplit(['/', '\\']).next().unwrap_or(&what));
                                        tl_out.push(crate::timeline::mark(st, "auto", &x, json!({"tool": p["tool"], "what": what, "toolId": p["id"], "by": by, "sid": sid})));
                                    }
                                } else {
                                    // (the chat has Auto, and it asks all the same: the card says why)
                                    if let Some(w) = go.err().flatten().or_else(|| crate::freedom::kept_word(&self.cfg, &c.projects, &l.kind, &l.cwd, &p)) {
                                        p["why"] = json!(w);
                                    }
                                    if l.remote.is_none() && itself.is_none() && self.many_by_hand(&l.kind, l.id.as_deref()) && crate::freedom::goes(&self.cfg, &c.projects, &l.kind, &l.cwd, &p, crate::freedom::Freedom::Auto).is_ok() {
                                        p["freer"] = json!(true);
                                    }
                                    if let Some((pid, st)) = &tl_ag {
                                        let mut st = st.clone();
                                        st["sid"] = sid.clone();
                                        tl_card = Some((pid.clone(), json!({"req": req, "stub": st, "p": p})));
                                    }
                                    // (its owner does not write code: the same card in everyday words, android/src/plain.rs)
                                    if p["own"].is_null() && self.nocode_in(&c.index, &l.kind, l.id.as_deref()) {
                                        crate::alone::plain(&mut p);
                                    }
                                    if let Some(crate::alone::Step::Ask(w)) = &itself {
                                        crate::alone::put(&mut p, w);
                                    }
                                    p["at"] = json!(now_ms());
                                    l.pending.push((req.clone(), p.clone()));
                                    sessions_now = true;
                                    out.push(card_event(&sid, &req, &p));
                                }
                            }
                        }
                    } else if method == "input" && (is_orch || is_sub || (l.kind == LiveKind::Plain && !is_pi)) && title.map(|t| t.starts_with("H1SEND:")).unwrap_or(false) {
                        // the egress check before a cloud send (egress.rs): answered on its own thread
                        let p = serde_json::from_str::<Value>(&title.unwrap()[7..]).ok().filter(Value::is_object).unwrap_or(json!({}));
                        let req = str_of(&ev, "id").to_string();
                        l.odtool.push(req.clone());
                        sendcheck = Some((req, p));
                    } else if let Some(p) = title.filter(|_| method == "input" && matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. } | LiveKind::Sub { .. })).and_then(|t| t.strip_prefix("ODTOOL:")).and_then(|t| serde_json::from_str::<Value>(t).ok()).filter(|p| p["tool"] == json!(crate::subagents::NAME)) {
                        // the chat's own subagents (subagents.rs): its model waits for them as an architect does for its team
                        let req = str_of(&ev, "id").to_string();
                        l.odtool.push(req.clone());
                        odtool = Some((req, p));
                        sessions_now = true;
                    } else if let Some(p) = title.filter(|_| method == "input" && l.kind != LiveKind::Research).and_then(|t| t.strip_prefix("ODTOOL:")).and_then(|t| serde_json::from_str::<Value>(t).ok()).filter(|p| crate::toolbox::way::ours(str_of(p, "tool")) || (l.remote.is_none() && crate::lookup::REQUESTS.contains(&str_of(p, "tool")))) {
                        // a local model looks something up (lookup.rs), or any model uses a tool of the toolbox (toolbox/way.rs)
                        let req = str_of(&ev, "id").to_string();
                        l.odtool.push(req.clone());
                        l.looking = str_of(&p, "tool") == "research";
                        look = Some((req, p));
                    } else if method == "input" && (is_orch || is_sub) && title.map(|t| t.starts_with("ODTOOL:")).unwrap_or(false) {
                        let p = serde_json::from_str::<Value>(&title.unwrap()[7..]).ok().filter(Value::is_object).unwrap_or(json!({}));
                        let req = str_of(&ev, "id").to_string();
                        l.odtool.push(req.clone());
                        odtool = Some((req, p));
                        sessions_now = true;
                    } else if method == "notify" && js_or_undef(&ev["message"]).starts_with("H1GUARD:") {
                        let p = serde_json::from_str::<Value>(&str_of(&ev, "message")[8..]).ok().filter(Value::is_object).unwrap_or(json!({}));
                        let mut o = json!({"t": "guard", "sid": sid});
                        merge(&mut o, &p);
                        out.push(o);
                    } else if method == "setStatus" && ev["statusKey"] == json!("loopguard") {
                        let st = ev["statusText"].as_str().filter(|s| !s.is_empty()).unwrap_or("{}");
                        let p = serde_json::from_str::<Value>(st).ok().filter(Value::is_object).unwrap_or(json!({}));
                        let mut o = json!({"t": "guard_status", "sid": sid});
                        merge(&mut o, &p);
                        out.push(o);
                    } else if method == "notify" {
                        out.push(json!({"t": "notice", "sid": sid, "level": ev.get("notifyType").cloned().unwrap_or(json!("info")), "text": ev["message"]}));
                    } else if ["select", "confirm", "input", "editor"].contains(&method) {
                        let r = json!({"type": "extension_ui_response", "id": ev["id"], "cancelled": true});
                        if let Some(w) = l.stdin.as_mut() {
                            write_line(w, &r);
                        }
                    }
                }
                _ => {}
            }
            // numbered under the lock, in the order of the child's own lines (NUMBERED)
            for e in out.iter_mut().filter(|e| NUMBERED.contains(&str_of(e, "t"))) {
                let n = self.txseq.fetch_add(1, Ordering::SeqCst) + 1;
                e["seq"] = json!(n);
                match str_of(e, "t") {
                    "user" => l.open_user = Some(n),
                    "tool_end" if is_pi => l.open_tools.push((str_of(e, "id").to_string(), n)),
                    _ => {}
                }
            }
            if let Some(t) = tps_set {
                c.model.tps = Some(t);
            }
            // one of the queue that was to go in at the next step is in (queue.rs)
            let user = out.iter().find(|e| e["t"] == json!("user")).map(|e| str_of(e, "text").to_string());
            if let (Some(t), Some(s)) = (user, sid.as_str()) {
                if let Some((q, from)) = crate::queue::arrived(c, s, &t, ev["message"]["qid"].as_str()) {
                    out.insert(0, json!({"t": "queue", "sid": s, "queue": crate::queue::view(&self.cfg, c, s)}));
                    let mut said = crate::aside::told(c, s, from);
                    if from > 0 && c.index["chats"][s]["ran"].is_array() {
                        c.index["chats"][s]["ran"] = Value::Null;
                    }
                    if let Some(a) = crate::aside::became(c, s, &q, "got") {
                        said.retain(|x| x["id"] != a["id"]);
                        said.push(a);
                    }
                    out.extend(said.into_iter().map(|mut a| {
                        a["t"] = json!("aside");
                        a["sid"] = json!(s);
                        a
                    }));
                    self.save_index(c);
                }
            }
            if let Some(s) = sid.as_str().filter(|s| held_back.is_some_and(|q| crate::queue::held(c, s, &q))) {
                out.push(json!({"t": "queue", "sid": s, "queue": crate::queue::view(&self.cfg, c, s)}));
                self.save_index(c);
            }
            // (... or it is one that another model declined: the chat has it already, so a line says who took it over)
            if let (Some(s), Some(e)) = (sid.as_str(), out.iter_mut().find(|e| e["t"] == json!("user"))) {
                crate::passon::arrived(c, s, e);
            }
            if let (Some(s), Some(at)) = (sid.as_str(), out.iter().find(|e| e["t"] == json!("user")).map(|e| e["at"].clone())) {
                // (which model Vabrik chose for it, and what was kept in mind from their taste)
                let l = [crate::ladder::arrived(c, s, &at), crate::toolbox::taste::arrived(&self.cfg, c, s, &at)];
                if l.iter().any(Option::is_some) {
                    out.extend(l.into_iter().flatten());
                    self.save_index(c);
                }
            }
            // a message that waited for its model stands in the chat now
            if let Some(w) = sid.as_str().filter(|_| typ == "message_start" && ev["message"]["role"] == json!("user")).map(String::from).and_then(|s| crate::chats::waiting_arrived(c, &s)) {
                out.insert(0, w);
                self.save_index(c);
            }
        }
        drop(_lease);
        for r in void {
            self.tl_answer(&r, "cancel");
        }
        if let Some((ctx, rule, p, sid)) = auto_yes {
            if let Some((_, st)) = &tl_ag {
                let what = crate::rules::card_what(&p);
                let x = format!("{} {}", str_of(&p, "tool"), what.rsplit(['/', '\\']).next().unwrap_or(&what));
                tl_out.push(crate::timeline::mark(st, "auto", &x, json!({"tool": p["tool"], "what": what, "toolId": p["id"], "rule": rule["id"], "ruleLabel": rule["label"], "by": "a project rule", "sid": sid})));
            }
            self.rule_log(&ctx, &rule, &p, sid.as_deref());
        }
        if let Some((pid, _)) = &tl_ag {
            if !tl_out.is_empty() {
                self.tl_many(pid, std::mem::take(&mut tl_out));
            }
        }
        if let Some((pid, c)) = tl_card {
            self.tl_card_open(&pid, &c["stub"], str_of(&c, "req"), &c["p"]);
        }
        if let Some((kind, card, sid)) = egress {
            self.record_egress(&kind, card.as_deref(), sid.as_deref(), &ev);
        }
        if let Some((id, t)) = suggest {
            let me = self.clone();
            std::thread::spawn(move || me.suggest_got(&id, Some(t.as_str()).filter(|t| !t.is_empty()), true));
        }
        if let Some((rows, id, whose)) = plan.map(|(v, id, whose)| (crate::plans::claude_event(&v), id, whose)).filter(|r| !r.0.is_empty()) {
            self.plans_put(&whose, rows, false);
            // (it may come after the count of this answer)
            if let Some(id) = id {
                self.plans_warn(&whose, &id);
            }
        }
        if let Some((kind, total, id)) = usage_rec {
            self.record_usage(&kind, &ev, &total);
            // (said in the owner's own chats, not in a role's work)
            let (me, maker, id) = (self.clone(), self.plan_key(lid, str_of(&ev, "provider")), id.filter(|_| matches!(kind, LiveKind::Plain | LiveKind::Orch { .. })));
            std::thread::spawn(move || me.plans_after(&maker, id));
        }
        if let Some((req, p, to, known)) = deleting {
            let me = self.clone();
            std::thread::spawn(move || me.alone_look(lid, &req, p, &to, known));
        }
        if let Some((req, p)) = sendcheck {
            let me = self.clone();
            std::thread::spawn(move || me.egress_request(lid, &req, p));
        }
        if let Some((req, p)) = look {
            let me = self.clone();
            std::thread::spawn(move || if crate::toolbox::way::ours(str_of(&p, "tool")) { me.toolbox_request(lid, &req, &p) } else { me.look_request(lid, &req, &p) });
        }
        if let Some((req, p)) = odtool {
            let me = self.clone();
            std::thread::spawn(move || me.odtool_request(lid, &req, p));
        }
        if turn_end {
            let me = self.clone();
            std::thread::spawn(move || me.orch_turn_end(lid));
        }
        if let Some(aborted) = disp_end {
            // the dispatcher finished a turn: Vabrik escalates to the architect (it cannot declare "done" itself)
            let me = self.clone();
            std::thread::spawn(move || me.disp_turn_end(lid, aborted));
        }
        if sessions_now {
            self.emit_sessions_now();
        }
        if let Some(id) = unmark {
            let mut c = self.lock();
            let had = c.index["unread"].as_object_mut().and_then(|m| m.remove(&id)).is_some();
            // (a turn that Vabrik does not live to see the end of is told after the next start: chats.rs, after_restart)
            let chat = c.lives.get(&lid).is_some_and(|l| !l.kind.is_worker());
            if chat {
                c.index["turns"][&id] = json!(now_ms());
            }
            if had || chat {
                self.save_index(&c);
            }
        }
        // (declined, and somebody else takes it over, or its plan is used up and another account goes on: that turn has no end yet.
        // passon.rs, accounts.rs)
        if let Some(aborted) = over.filter(|aborted| *aborted || !(self.account_on(lid) || self.pass_on(lid))) {
            self.point_over(lid, aborted);
            out.extend(self.turn_ended(lid, aborted));
        }
        for o in out {
            self.emit(o);
        }
        if let Some((sid, text, cwd, pid, since)) = made {
            self.made_tell(sid, text, cwd, pid, since);
        }
        if push {
            self.push_sessions();
        }
        if let Some((id, call, w)) = seen {
            self.seen_keep(id, call, w);
        }
        if let Some((pid, tool, sid, args)) = left {
            let me = self.clone();
            crate::running::began(self, pid, &sid, &args, move || !me.lock().lives.get(&lid).is_some_and(|l| l.far.contains(&tool)));
        }
        if let Some((tool, cwd)) = far {
            // (from a folder that stays on this PC nothing is asked of anybody)
            self.far_watch(lid, tool, !self.forced_local(Path::new(&cwd)));
        }
        if stats {
            let me = self.clone();
            std::thread::spawn(move || {
                if let Ok(r) = me.request(lid, "get_session_stats", json!({}), 15000) {
                    let cu = &r["data"]["contextUsage"];
                    if cu.is_object() && !cu["tokens"].is_null() {
                        let (sid, win) = {
                            let mut c = me.lock();
                            match c.lives.get_mut(&lid) {
                                Some(l) => {
                                    l.ctx_window = cu["contextWindow"].as_u64().filter(|w| *w > 0).unwrap_or(l.ctx_window);
                                    (json!(l.id), l.ctx_window)
                                }
                                None => return,
                            }
                        };
                        let w = if truthy(&cu["contextWindow"]) { cu["contextWindow"].clone() } else { json!(win) };
                        me.emit(json!({"t": "ctx", "sid": sid, "tokens": cu["tokens"], "window": w}));
                    }
                }
            });
        }
    }

    /// open (or re-open) a session's Pi child; file=None -> brand-new session in cwd
    pub fn open_live(self: &Arc<Self>, id: Option<&str>, cwd: &str, file: Option<&str>, thinking: Option<&str>) -> Result<u64, String> {
        // a chat opens with its own model, a project's with the project's tools as well (chats.rs)
        let opts = match id {
            Some(_) if file.is_some_and(|f| crate::research::is_research(Path::new(f))) => self.research_opts(),
            Some(sid) => self.chat_opts(sid, cwd, file)?,
            None => SpawnOpts::default(),
        };
        self.open_live_opts(id, cwd, file, thinking, &opts)
    }

    pub fn open_live_opts(self: &Arc<Self>, id: Option<&str>, cwd: &str, file: Option<&str>, thinking: Option<&str>, opts: &SpawnOpts) -> Result<u64, String> {
        // (a chat is known by its number only when its program has answered: whoever wants the same chat meanwhile waits for that one)
        let _turn = id.map(|id| Opening::wait(&self.opening, id));
        let lid = {
            let mut c = self.lock();
            if let Some(id) = id {
                if let Some(&lid) = c.by_sid.get(id) {
                    return Ok(lid);
                }
            }
            // (each maker's program would say this in words of its own)
            if matches!(opts.kind, LiveKind::Plain | LiveKind::Orch { .. }) && !Path::new(cwd).is_dir() {
                return Err(match opts.kind {
                    LiveKind::Plain => format!("The folder of this chat is not there any more: {}. Put it back, or choose another folder for the chat.", cwd),
                    _ => format!("The folder of this project is not there any more: {}. Put it back.", cwd),
                });
            }
            let is_sub = opts.kind.is_worker();
            let sessions = c.lives.values().filter(|x| !x.kind.is_worker()).count();
            if !is_sub && sessions >= self.cfg.max_live {
                match self.may_close(&c) {
                    Some(l) => close_live(&mut c, l),
                    None => return Err(ALL_BUSY.into()),
                }
            }
            // (the program writes behind the last line, also behind one that was cut off)
            if let Some(f) = file {
                whole_end(Path::new(f));
            }
            self.spawn_pi(&mut c, cwd, file, thinking, opts)?
        };
        match self.request(lid, "get_state", json!({}), 30000) {
            Err(e) => {
                let mut c = self.lock();
                let tail = c.lives.get(&lid).map(|l| tail_chars(&l.stderr, 300)).unwrap_or_default();
                close_live(&mut c, lid);
                Err(format!("Pi did not start: {} {}", e, tail))
            }
            Ok(r) => {
                let d = &r["data"];
                {
                    let mut c = self.lock();
                    let Some(l) = c.lives.get_mut(&lid) else { return Err("Pi did not start: pi exited".into()) };
                    let sid = d["sessionId"].as_str().unwrap_or("").to_string();
                    l.id = Some(sid.clone());
                    l.file = d["sessionFile"].as_str().filter(|s| !s.is_empty()).map(String::from).or(file.map(String::from));
                    if let Some(t) = d["thinkingLevel"].as_str().filter(|s| !s.is_empty()) {
                        l.thinking_level = t.into();
                    }
                    if let Some(w) = d["model"]["contextWindow"].as_u64().filter(|w| *w > 0) {
                        l.ctx_window = w;
                    }
                    c.dead_errors.remove(&sid);
                    c.by_sid.insert(sid, lid);
                }
                self.push_sessions();
                Ok(lid)
            }
        }
    }

    /// the chat's program that has rested the longest and may make room for another chat's. (One whose message waits for its model, or
    /// is on its way to it just now, does not rest)
    fn may_close(&self, c: &Core) -> Option<u64> {
        c.lives
            .values()
            .filter(|x| !x.kind.is_worker() && !x.streaming && !x.sending && x.pending.is_empty() && x.odtool.is_empty())
            .filter(|x| !x.id.as_ref().is_some_and(|i| crate::chats::waits(&c.index, i)))
            .min_by_key(|x| x.last_active)
            .map(|x| x.lid)
    }
    /// would another chat's program find a place now?
    pub(crate) fn has_room(&self) -> bool {
        let c = self.lock();
        c.lives.values().filter(|x| !x.kind.is_worker()).count() < self.cfg.max_live || self.may_close(&c).is_some()
    }
    /// For whoever changes a chat's file under it: its program ends, one that is just starting too, and as long as this is held no other one
    /// starts. (One that had read the older file would answer from it, and write its next words behind it.)
    pub(crate) fn chat_rests(&self, id: &str) -> Opening<'_> {
        let turn = Opening::wait(&self.opening, id);
        let mut c = self.lock();
        if let Some(lid) = c.by_sid.get(id).copied() {
            close_live(&mut c, lid);
        }
        turn
    }
    pub(crate) fn need_live(&self, id: &str) -> Result<u64, String> {
        self.lock().by_sid.get(id).copied().ok_or_else(|| "session is not open".to_string())
    }

    pub(crate) fn ensure_live(self: &Arc<Self>, id: &str) -> Result<u64, String> {
        if let Some(&lid) = self.lock().by_sid.get(id) {
            return Ok(lid);
        }
        let row = self.row_of(id);
        match row {
            Some(r) if r["file"].as_str().map(|f| Path::new(f).exists()).unwrap_or(false) => {
                let lid = self.open_live(Some(id), str_of(&r, "cwd"), r["file"].as_str(), self.chat_level(id).as_deref())?;
                // what the owner sent along in it before
                let had = crate::attach::ids_in(&crate::chats::file_msgs(Path::new(str_of(&r, "file"))));
                if let Some(l) = self.lock().lives.get_mut(&lid).filter(|l| !l.kind.is_worker()) {
                    l.attached = had;
                }
                Ok(lid)
            }
            Some(r) => Err(format!("session is not open (file {})", js_or_undef(&r["file"]))),
            None => Err("session is not open (no row)".into()),
        }
    }

    // ---------------------------------------------------------------- session operations (former routes)
    pub fn state(&self) -> Value {
        self.refresh_guard();
        let c_recent = self.lock().index["recent"].clone();
        json!({"t": "hello", "settings": self.settings_view(), "model": self.model_view(), "sessions": self.list_sessions(),
            "recent": c_recent, "workspace": self.cfg.workspace.to_string_lossy(), "cards": self.cards_view(),
            "projects": self.projects_list(), "catalogue": self.catalogue(), "templates": self.templates_list(), "playbooks": self.playbooks_list(), "playbooksDir": crate::playbooks::dir(&self.cfg).to_string_lossy(), "sched": self.sched_view(), "scoreboard": self.score_records(), "runs": self.runs_view()})
    }

    pub fn session_new(self: &Arc<Self>, cwd: Option<&str>, thinking: Option<&str>) -> Result<Value, String> {
        let given = cwd.filter(|s| !s.trim().is_empty());
        let dir = resolve(&std::env::current_dir().unwrap_or_default(), given.unwrap_or(&self.cfg.workspace.to_string_lossy()));
        if !dir.is_dir() {
            if given.is_some() {
                return Err(format!("folder does not exist: {}", dir.display()));
            }
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        }
        let card = self.lock().model.card.clone();
        let th = fit_level(card.as_ref(), thinking.unwrap_or(""));
        let dir_s = dir.to_string_lossy().into_owned();
        let lid = self.open_live(None, &dir_s, None, Some(&th))?;
        let (id, tl) = {
            let mut c = self.lock();
            self.add_recent(&mut c, &dir_s);
            let l = c.lives.get(&lid).ok_or("pi exited")?;
            (l.id.clone().unwrap_or_default(), l.thinking_level.clone())
        };
        Ok(json!({"id": id, "cwd": dir_s, "history": [], "thinking": tl}))
    }

    pub fn session_open(self: &Arc<Self>, id: &str, thinking: Option<&str>) -> Result<Value, String> {
        let existing = self.lock().by_sid.get(id).copied();
        let lid = match existing {
            Some(l) => l,
            None => {
                let row = self.row_of(id);
                let Some(row) = row.filter(|r| r["file"].as_str().map(|f| Path::new(f).exists()).unwrap_or(false)) else {
                    return Err("This chat is not there any more.".into());
                };
                let own = self.chat_level(id);
                match self.open_live(Some(id), str_of(&row, "cwd"), row["file"].as_str(), own.as_deref().or(thinking)) {
                    Ok(l) => l,
                    // its model cannot start now (signed out, not installed): what was said is there all the same, and the
                    // next message says what is missing
                    Err(e) if self.lock().index["chats"][id].is_object() => {
                        let mut v = self.chat_history(id)?;
                        v["id"] = json!(id);
                        v["cwd"] = row["cwd"].clone();
                        v["approvals"] = json!([]);
                        v["notReady"] = json!(e);
                        return Ok(v);
                    }
                    Err(e) => return Err(e),
                }
            }
        };
        if let Some(l) = self.lock().lives.get_mut(&lid) {
            l.last_active = now_ms();
        }
        crate::util::dlog(&format!("open_live ok lid={}", lid));
        let m = match self.request(lid, "get_messages", json!({}), 15000) {
            Ok(m) => m,
            // (it is at work on something else, or the chat is very long: what was said stands in the chat's file as well)
            Err(e) => {
                let (cwd, streaming) = self.lock().lives.get(&lid).map(|l| (json!(l.cwd), l.streaming)).ok_or(e.clone())?;
                let mut v = self.file_history(id).map_err(|_| e)?;
                (v["id"], v["cwd"], v["streaming"]) = (json!(id), cwd, json!(streaming));
                let mut c = self.lock();
                v["approvals"] = json!(c.live_by_sid(id).map(|l| l.pending.iter().map(|(r, p)| card_event(&Value::Null, r, p)).collect::<Vec<_>>()).unwrap_or_default());
                return Ok(v);
            }
        };
        crate::util::dlog("get_messages ok");
        let msgs = m["data"]["messages"].as_array().map(|v| v.as_slice()).unwrap_or(&[]);
        let mut c = self.lock();
        let l = c.lives.get_mut(&lid).ok_or("pi exited")?;
        if !l.kind.is_worker() {
            l.attached = crate::attach::ids_in(msgs);
        }
        let approvals: Vec<Value> = l
            .pending
            .iter()
            .map(|(r, p)| card_event(&Value::Null, r, p))
            .collect();
        let (rid, cwd, streaming, level) = (l.id.clone(), l.cwd.clone(), l.streaming, l.thinking_level.clone());
        drop(c);
        let h = self.live_history(lid, &m);
        Ok(json!({"id": rid, "cwd": cwd, "streaming": streaming, "thinking": level, "history": h["history"], "seq": h["seq"], "approvals": approvals}))
    }

    pub fn session_prompt(self: &Arc<Self>, id: &str, text: &str) -> Result<Value, String> {
        self.session_prompt_with(id, text, &[])
    }
    /// ... with files (attach.rs): what the model can take of each goes along, in the way its program takes it
    pub fn session_prompt_with(self: &Arc<Self>, id: &str, text: &str, files: &[String]) -> Result<Value, String> {
        if text.trim().is_empty() && files.is_empty() {
            return Err("empty".into());
        }
        loop {
            match self.prompt_with(id, None, &mut || Some((text.to_string(), files.to_vec()))) {
                // (two in the same moment, from two devices: the second one waits for its turn, as with any chat at work)
                Err(e) if e == ON_ITS_WAY => {
                    if let Some(r) = self.queue_add(id, text, files) {
                        return r;
                    }
                }
                r => return r,
            }
        }
    }
    /// the same for a message that may have waited for its model (chats.rs): `take` gives it when the model is there, or
    /// None when the owner took it back meanwhile. `qid`: its number in the queue, when it goes to a model at work (the maker's program
    /// says it again once the model has it; by its number, as the same words may be on their way twice)
    pub(crate) fn prompt_with(self: &Arc<Self>, id: &str, qid: Option<&str>, take: &mut dyn FnMut() -> Option<(String, Vec<String>)>) -> Result<Value, String> {
        let mut round = 0;
        loop {
            round += 1;
            let lid = self.chat_ready(id)?;
            // from now on the chat is at work, though its model has not heard anything yet (queue.rs, at_work): what is written meanwhile
            // waits for its turn, and a Stop counts
            let (kind, streams) = loop {
                let mut c = self.lock();
                let l = c.lives.get_mut(&lid).ok_or("pi exited")?;
                match l.kind {
                    LiveKind::Sub { .. } => return Err("A role works only on what its architect gave it. Write to the architect instead.".into()),
                    LiveKind::Disp { .. } => return Err("The dispatcher works only from the architect's plan; talk to the architect session instead.".into()),
                    _ => {}
                }
                if !l.sending {
                    (l.sending, l.halted) = (!l.streaming, false);
                    break (l.kind.clone(), l.streaming);
                }
                if qid.is_none() {
                    return Err(ON_ITS_WAY.into());
                }
                drop(c);
                std::thread::sleep(Duration::from_millis(20));
            };
            let r = self.prompt_turn(id, lid, qid, (&kind, streams), round > 3, take);
            let went = matches!(&r, Ok(Some(v)) if v["disposition"] != json!("taken back"));
            if went && !streams {
                // (its turn begins with the program's next line; a message that begins none leaves the chat at rest)
                let end = now_ms() + 3000;
                while now_ms() < end && self.lock().lives.get(&lid).is_some_and(|l| l.sending) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            let (mut lease, mut next) = (None, None);
            {
                let mut c = self.lock();
                let mut none = false;
                if let Some(l) = c.lives.get_mut(&lid) {
                    if !streams {
                        none = !l.streaming && (l.sending || !went);
                        (l.sending, l.halted) = (false, false);
                    }
                    // a prompt that never started a turn must not keep the model card held
                    if !went && !l.streaming {
                        l.snap = None;
                        lease = l.lease.take();
                    }
                }
                // (what was written meanwhile waits in the queue, and no turn is there whose end would send it)
                if none && !matches!(r, Ok(None)) && c.index["chats"][id]["queue"].is_array() {
                    next = Some(crate::queue::goes_on(&mut c, id, went));
                }
            }
            drop(lease);
            if let Some(go) = next {
                let (me, id) = (self.clone(), id.to_string());
                std::thread::spawn(move || me.queue_after(&id, go));
            }
            if let Some(v) = r? {
                return Ok(v);
            }
        }
    }
    /// ... from its model's readiness to the send. None: the chat has another model by now, which gets the message (unless `last`)
    fn prompt_turn(self: &Arc<Self>, id: &str, lid: u64, qid: Option<&str>, (kind, streams): (&LiveKind, bool), last: bool, take: &mut dyn FnMut() -> Option<(String, Vec<String>)>) -> Result<Option<Value>, String> {
        let begun = match (kind, streams) {
            (LiveKind::Orch { .. }, false) => self.orch_turn_start(lid),
            (LiveKind::Plain, false) => self.plain_turn_start(id, lid),
            _ => Ok(()),
        };
        match begun {
            // (its message was taken back while it waited for the model)
            Err(e) if e == STOPPED && self.lock().lives.get(&lid).is_some_and(|l| !l.halted) => return Ok(Some(json!({"ok": true, "disposition": "taken back"}))),
            r => r?,
        }
        if !streams {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("pi exited")?;
            let m = &c.index["chats"][id]["model"];
            if !last && matches!(kind, LiveKind::Plain | LiveKind::Orch { .. }) && m.is_object() && l.card_id.as_deref() != Some(&crate::chats::card_id(m)) {
                return Ok(None);
            }
            if l.halted {
                return Err(STOPPED.into());
            }
        }
        match take() {
            Some((text, files)) => self.prompt_now(id, lid, text.trim(), &files, qid).map(Some),
            None => Ok(Some(json!({"ok": true, "disposition": "taken back"}))),
        }
    }
    /// a chat's turn is at its end: the next message of its queue goes, or the owner has something to see
    pub(crate) fn turn_ended(self: &Arc<Self>, lid: u64, aborted: bool) -> Option<Value> {
        let mut c = self.lock();
        let who = c.lives.get(&lid).filter(|l| !l.kind.is_worker()).and_then(|l| Some((l.id.clone()?, l.error.is_none())));
        // (with a next message in the queue the chat is not at its end: nothing to tell the owner yet)
        let queued = who.as_ref().is_some_and(|(id, _)| c.index["chats"][id]["queue"].is_array());
        let go = who.as_ref().is_some_and(|(id, well)| crate::queue::goes_on(&mut c, id, *well && !aborted));
        // (nor while its team works on: what they bring wakes it, abreast.rs)
        // (a declined task is for the owner: then the chat waits for them)
        let team = who.as_ref().is_some_and(|(id, well)| *well && !aborted && crate::abreast::owes(&c, id) && !c.projects.halts.contains_key(id));
        // (what the architect asks the owner is heard also while its team works)
        let on = go || team && !c.lives.get(&lid).is_some_and(|l| crate::atwork::question(&l.last_text).is_some());
        if let Some((id, well)) = who.as_ref().filter(|_| c.lives.get(&lid).is_some_and(|l| matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. }))) {
            if *well && !aborted && !on { self.suggest_open(id) } else { self.suggest_drop(id) }
        }
        // (a team's work that ended before it was done: halts.rs)
        let halt = who.as_ref().and_then(|(id, _)| c.projects.halts.remove(id)).or_else(|| {
            c.lives.get(&lid).filter(|l| matches!(l.kind, LiveKind::Orch { .. })).and_then(|l| l.error.as_deref()).map(|e| format!("The architect's model broke off: {}", crate::projects::one_line(e, 300)))
        });
        let halt = halt.filter(|_| !on && !aborted);
        let e = if on { None } else { crate::atwork::turn_over(&mut c, lid, aborted, halt.as_deref()) };
        let ran = who.as_ref().is_some_and(|(id, _)| c.index["turns"].as_object_mut().is_some_and(|m| m.remove(id).is_some()));
        if e.is_some() || ran {
            self.save_index(&c);
        }
        if aborted {
            if let Some(l) = c.lives.get_mut(&lid) {
                l.ask = None;
            }
            if let Some((id, _)) = &who {
                self.pass_done(&mut c, id);
            }
        }
        let kind = c.lives.get(&lid).map(|l| l.kind.clone());
        drop(c);
        if let Some((id, well)) = &who {
            self.chat_pull_turned(id, *well && !aborted && !team);
            if let Some(LiveKind::Orch { pid }) = kind.filter(|_| team && !go) {
                self.team_wakes(&pid, id);
            }
            if let Some(why) = halt.as_deref().filter(|_| e.is_some()) {
                self.halt_told(lid, id, why);
            }
        }
        if let Some((id, _)) = who.filter(|_| queued) {
            let me = self.clone();
            std::thread::spawn(move || me.queue_after(&id, go));
        }
        e
    }
    fn prompt_now(self: &Arc<Self>, id: &str, lid: u64, text: &str, files: &[String], qid: Option<&str>) -> Result<Value, String> {
        let (kind, streaming0, cwd, far) = {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("pi exited")?;
            (l.kind.clone(), l.streaming, l.cwd.clone(), l.remote.is_some())
        };
        let atts = self.attach_take(files, &cwd)?;
        crate::pictures::no_files(self.chat_pick(id).card.as_ref(), &atts)?;
        let mut can = self.attach_can(Some(id));
        can.opens &= !far;
        let (whole, own) = crate::attach::compose(text, &atts, &can)?;
        let mut extra = json!({"message": whole});
        crate::attach::along(&mut extra, &atts, own, &can)?;
        // what other models said in this chat, for one that did not hear it
        let over = if streaming0 { None } else { self.hand_over(id, lid)? };
        if let Some(t) = over.as_ref().filter(|t| !t.is_empty()) {
            extra["before"] = json!(t);
        }
        // (a question asked while it still answers is answered right after, with the model it holds)
        let research = if kind == LiveKind::Research && !streaming0 { Some(self.research_turn(lid)?) } else { None };
        let streaming = {
            let mut c = self.lock();
            let sid = c.lives.get(&lid).and_then(|l| l.id.clone()).unwrap_or_default();
            let has_title = c.index["titles"][&sid].as_str().map(|s| !s.is_empty()).unwrap_or(false);
            // the old app compared with a row field that never exists, so in effect: no stored title -> first prompt names it
            if !has_title {
                c.index["titles"][&sid] = json!(crate::attach::title(&self.cfg, &whole));
                self.save_index(&c);
            }
            let l = c.lives.get_mut(&lid).ok_or("pi exited")?;
            l.last_active = now_ms();
            l.attached.extend(files.iter().cloned());
            // (what is said while it works belongs to the same question)
            let ask = l.ask.take().filter(|_| l.streaming).map(|(t, f)| (format!("{}\n\n{}", t, text), [f, files.to_vec()].concat()));
            l.ask = Some(ask.unwrap_or_else(|| (text.to_string(), files.to_vec())));
            l.streaming
        };
        let mut steer = None;
        if streaming {
            extra["streamingBehavior"] = json!("steer");
            // (the makers' programs: extensions/steer.mjs)
            let c = self.lock();
            steer = qid.map(String::from);
            if steer.is_some() && c.lives.get(&lid).and_then(|l| l.card_id.as_deref()).is_some_and(crate::claude::is_cli_card) {
                extra["steer"] = json!(steer);
            }
        }
        if let Some(r) = research {
            extra["research"] = r;
        }
        // what the owner ran here since the last message (shorts.rs)
        let from = now_ms();
        let (mut head, own) = self.short_head(id, text)?;
        if let Some(q) = steer.as_deref() {
            if !head.is_empty() && !crate::queue::carries(&mut self.lock(), id, q, from) {
                head.clear();
            }
        }
        head.extend(own);
        // (the model itself answers what comes in the middle of its work, unless that was done beside it: aside.rs)
        if crate::queue::by_owner(text) && steer.as_deref().is_some_and(|q| !crate::aside::answered(&self.lock().index["chats"][id]["asides"], q)) {
            head.push(crate::aside::MEANWHILE.into());
        }
        // (and of the owner's commands that run when a chat begins: hooks.rs)
        if let Some(h) = if streaming0 { None } else { self.hooks_first(id) } {
            extra["message"] = json!(format!("{}{}", crate::shorts::front(&h), str_of(&extra, "message")));
        }
        if !head.is_empty() {
            extra["message"] = json!(format!("{}{}", crate::shorts::front(&head.join("\n")), str_of(&extra, "message")));
        }
        // the files as they are now, to go back to; and what went back before is told to the model (points.rs)
        if !streaming0 {
            self.point_settled(id);
            self.point_before(id);
            if let Some(n) = self.lock().index["chats"][id]["note"].as_str() {
                extra["message"] = json!(format!("{}\n\n{}", n, str_of(&extra, "message")));
            }
        }
        // (what was suggested is over with it: suggest.rs)
        if !streaming0 {
            let card = self.lock().lives.get(&lid).and_then(|l| l.card_id.clone());
            if self.suggest_sent(id, &crate::chats::provider(card.as_deref()), &kind) {
                extra["suggest"] = json!(true);
            }
        }
        // (the chat's program reads it before it answers: mind.rs, taste.rs)
        self.taste_pick(id, text);
        self.mind_now(id);
        // (the last moment for a Stop: from here on it goes behind the message, to its program)
        if self.lock().lives.get(&lid).is_some_and(|l| l.halted) {
            return Err(STOPPED.into());
        }
        let r = self.request(lid, "prompt", extra, 15000)?;
        self.taste_heard(id, text);
        if !head.is_empty() && steer.is_none() {
            self.short_told(id, from);
        }
        if !streaming0 && self.lock().index["chats"][id]["note"].is_string() {
            self.chat_put(id, |r| r["note"] = Value::Null);
        }
        if over.is_some() {
            let who = self.lock().lives.get(&lid).map(|l| l.label.clone()).unwrap_or_default();
            self.emit(json!({"t": "notice", "sid": id, "level": "info", "text": format!("{} goes on from here and has the chat so far as text.", who)}));
        }
        crate::attach::mark_sent(&self.cfg, files);
        self.push_sessions();
        Ok(json!({"ok": true, "disposition": r["data"]["disposition"]}))
    }

    /// pending approvals count as denied, then abort
    pub fn session_abort(self: &Arc<Self>, id: &str) -> Result<Value, String> {
        // (a role's own chat: its piece of work ends, and nobody takes it up again by himself: stopwork.rs)
        let piece = self.stop_piece_of(id);
        self.turn_abort(id).or_else(|e| if piece { Ok(json!({"ok": true})) } else { Err(e) })
    }
    /// only the turn that runs in this chat (also when a message of the owner's is to go in its place: queue.rs)
    pub(crate) fn turn_abort(self: &Arc<Self>, id: &str) -> Result<Value, String> {
        // a command of the owner's that runs here ends with it (shorts.rs), and a message that waits for its model is taken back first
        let taken = self.waiting_back(id);
        let back = taken | crate::shorts::stop_runs(id);
        let lid = match self.need_live(id) {
            Ok(l) => l,
            // (nothing of the chat itself runs, but its helpers may: those that began again after a restart)
            Err(e) => return if self.stop_subs_of(id) || back || self.row_of(id).is_some() { Ok(json!({"ok": true})) } else { Err(e) },
        };
        {
            let mut c = self.lock();
            let reqs: Vec<String> = c.lives.get(&lid).map(|l| l.pending.iter().map(|(r, _)| r.clone()).collect()).unwrap_or_default();
            for r in &reqs {
                self.send(&mut c, lid, &json!({"type": "extension_ui_response", "id": r, "cancelled": true}));
            }
            if let Some(l) = c.lives.get_mut(&lid) {
                l.pending.clear();
                // (a message on its way to it, unless that is the one just taken back)
                l.halted |= l.sending && !taken;
            }
            self.queue_stop(&mut c, lid, id);
            self.send(&mut c, lid, &json!({"type": "abort"}));
            drop(c);
            for r in &reqs {
                self.tl_answer(r, "cancel");
                self.emit(json!({"t": "approval_done", "sid": id, "reqId": r, "allow": false}));
            }
        }
        self.stop_subs_of(id);
        self.push_sessions();
        Ok(json!({"ok": true}))
    }

    /// stop a running sub-agent the way Stop stops a session: open approvals count as denied, then abort
    pub fn abort_live(&self, lid: u64) {
        let mut c = self.lock();
        let reqs: Vec<String> = c.lives.get(&lid).map(|l| l.pending.iter().map(|(r, _)| r.clone()).collect()).unwrap_or_default();
        for r in &reqs {
            self.send(&mut c, lid, &json!({"type": "extension_ui_response", "id": r, "cancelled": true}));
        }
        let sid = c.lives.get_mut(&lid).and_then(|l| {
            l.pending.clear();
            l.id.clone()
        });
        self.send(&mut c, lid, &json!({"type": "abort"}));
        drop(c);
        for r in &reqs {
            self.tl_answer(r, "cancel");
            self.emit(json!({"t": "approval_done", "sid": sid, "reqId": r, "allow": false}));
        }
    }

    /// a local model that is loaded and answers
    pub(crate) fn model_ready(&self, card: &str) -> bool {
        if card == crate::practice::CARD {
            return true;
        }
        let c = self.lock();
        c.model.phase == "ready" && c.model.card_id.as_deref() == Some(card)
    }
    /// answer a Vabrik tool request (ODTOOL input dialog) of an orchestrator child
    pub fn odtool_answer(&self, lid: u64, req: &str, value: &Value) {
        let mut c = self.lock();
        let Some(l) = c.lives.get_mut(&lid) else { return };
        l.odtool.retain(|r| r != req);
        l.looking = false;
        let v = json!({"type": "extension_ui_response", "id": req, "value": value.to_string()});
        if let Some(w) = l.stdin.as_mut() {
            write_line(w, &v);
        }
    }

    pub fn session_thinking(self: &Arc<Self>, id: &str, level: &str) -> Result<Value, String> {
        let lid = self.ensure_live(id)?;
        if !self.lock().lives.get(&lid).is_some_and(|l| l.levels.iter().any(|x| x == level)) {
            return Err(format!("This model has no thinking level \"{}\".", level));
        }
        self.request(lid, "set_thinking_level", json!({"level": level}), 15000)?;
        {
            let mut c = self.lock();
            let chat = c.lives.get_mut(&lid).map(|l| {
                l.thinking_level = level.into();
                matches!(l.kind, LiveKind::Orch { .. } | LiveKind::Plain)
            });
            // it stays with the chat, also when its child is started again
            if chat == Some(true) {
                c.index["chats"][id]["thinking"] = json!(level);
                self.save_index(&c);
            }
        }
        self.push_sessions();
        Ok(json!({"ok": true}))
    }

    pub fn session_approval(self: &Arc<Self>, id: &str, req_id: &str, allow: bool) -> Result<Value, String> {
        self.session_approval_by(id, req_id, allow, None)
    }
    /// the same, with how the answer came about for the timeline (tl_hint): kept only if this answer is the one that counts
    pub(crate) fn session_approval_by(self: &Arc<Self>, id: &str, req_id: &str, allow: bool, hint: Option<Value>) -> Result<Value, String> {
        if crate::egress::waits_here(req_id) {
            return self.sec_answer(id, req_id, if allow { "allow" } else { "block" }, hint);
        }
        let hand = allow && hint.is_none();
        let done = self.approval_finish(id, req_id, allow, hint, false)?;
        if hand {
            self.said_yes(id);
        }
        Ok(done)
    }
    /// hold a card for an answer that takes a moment (Always first makes its rule): every other answer is refused until
    /// approval_finish or approval_release. The card stays on the list meanwhile, so a stop still reaches it.
    pub(crate) fn approval_hold(&self, sid: &str, req_id: &str) -> Result<(LiveKind, Value), String> {
        let mut c = self.lock();
        let l = c.live_by_sid(sid).ok_or("session is not open")?;
        let (_, p) = l.pending.iter_mut().find(|(r, _)| r == req_id).ok_or("no such approval")?;
        if p["held"] == json!(true) {
            return Err(HELD.into());
        }
        let was = p.clone();
        p["held"] = json!(true);
        Ok((l.kind.clone(), was))
    }
    pub(crate) fn approval_release(&self, sid: &str, req_id: &str) {
        let mut c = self.lock();
        if let Some((_, p)) = c.live_by_sid(sid).and_then(|l| l.pending.iter_mut().find(|(r, _)| r == req_id)) {
            p.as_object_mut().map(|o| o.remove("held"));
        }
    }
    /// the first answer takes the card off the list, tells the child and is recorded; `held` = the caller holds it
    pub(crate) fn approval_finish(self: &Arc<Self>, id: &str, req_id: &str, allow: bool, hint: Option<Value>, held: bool) -> Result<Value, String> {
        let lid = self.need_live(id)?;
        let sid;
        {
            let mut c = self.lock();
            let l = c.lives.get_mut(&lid).ok_or("session is not open")?;
            let Some(i) = l.pending.iter().position(|(r, _)| r == req_id) else { return Err("no such approval".into()) };
            if !held && l.pending[i].1["held"] == json!(true) {
                return Err(HELD.into());
            }
            let (_, p) = l.pending.remove(i);
            if allow {
                crate::own::note(&self.cfg, &p);
            }
            sid = l.id.clone();
            self.send(&mut c, lid, &json!({"type": "extension_ui_response", "id": req_id, "value": if allow { "Allow" } else { "Deny" }}));
        }
        self.push_sessions();
        if let Some(h) = hint {
            self.tl_hint(req_id, h);
        }
        self.tl_answer(req_id, if allow { "allow" } else { "deny" });
        self.emit(json!({"t": "approval_done", "sid": sid, "reqId": req_id, "allow": allow}));
        Ok(json!({"ok": true}))
    }

    pub fn session_rename(self: &Arc<Self>, id: &str, title: &str) {
        let t: String = title.chars().take(120).collect();
        let mut c = self.lock();
        if t.is_empty() {
            c.index["titles"].as_object_mut().map(|m| m.remove(id));
        } else {
            c.index["titles"][id] = json!(t);
        }
        self.save_index(&c);
        drop(c);
        self.push_sessions();
    }
    pub fn session_flag(self: &Arc<Self>, which: &str, id: &str, on: bool) {
        let mut c = self.lock();
        if on {
            c.index[which][id] = json!(true);
        } else {
            c.index[which].as_object_mut().map(|m| m.remove(id));
        }
        self.save_index(&c);
        drop(c);
        self.push_sessions();
    }
    pub fn session_delete(self: &Arc<Self>, id: &str, confirm: bool) -> Result<Value, String> {
        if !confirm {
            return Err("confirm required".into());
        }
        // (whatever it handed out: nobody would see it any more, or could stop it)
        self.stop_subs_of(id);
        let pids: Vec<String> = self.lock().projects.recs.iter().filter(|(_, r)| r["sessions"].as_array().is_some_and(|l| l.iter().any(|s| s == id))).map(|(p, _)| p.clone()).collect();
        for p in pids {
            self.halt_over(&p, id, "Its chat was deleted.");
            let _ = self.with_proj(&p, |r| Ok(r["sessions"].as_array_mut().map(|l| l.retain(|s| s != id))));
        }
        self.rounds_end(id, "its chat was deleted");
        crate::byword::forget(id);
        let mut c = self.lock();
        if let Some(&lid) = c.by_sid.get(id) {
            close_live(&mut c, lid);
        }
        let rows = self.list_sessions_locked(&mut c);
        let mut text = String::new();
        if let Some(f) = rows.iter().find(|r| r["id"] == json!(id)).and_then(|r| r["file"].as_str()) {
            text = String::from_utf8_lossy(&std::fs::read(f).unwrap_or_default()).into_owned();
            let _ = std::fs::remove_file(f);
            c.header_cache.remove(Path::new(f));
            // (what was written down for its model to read before each answer: mind.rs)
            if id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
                let _ = std::fs::remove_file(self.cfg.state_dir.join("mind").join("now").join(format!("{}.md", id)));
            }
        }
        let below = c.projects.recs.get(crate::chats::PLAIN).cloned().unwrap_or_default();
        let copy = c.index["chats"][id]["copy"].clone();
        for k in ["titles", "pinned", "archived", "unread", "chats", "turns"] {
            c.index[k].as_object_mut().map(|m| m.remove(id));
        }
        self.save_index(&c);
        drop(c);
        crate::voice::keep::forget(&self.cfg.state_dir, id);
        crate::attach::forget(&self.cfg, &text);
        crate::listen::forget(&self.cfg, &crate::listen::numbers_below(&self.cfg, &below, id));
        // (and what its subagents wrote themselves)
        crate::listen::below(&self.cfg, &below, id).iter().for_each(|f| drop(std::fs::remove_file(f)));
        if below["subs"].as_array().is_some_and(|l| l.iter().any(|s| s["parent"] == json!(id))) {
            let _ = self.with_proj(crate::chats::PLAIN, |r| Ok(r["subs"].as_array_mut().map(|l| l.retain(|s| s["parent"] != json!(id)))));
        }
        self.chat_pages_forget(id);
        self.points_drop(id);
        self.seen_drop(id);
        let kept = self.copy_drop(&copy);
        self.checkin_gone(id);
        self.asks_gone(id);
        self.push_sessions();
        Ok(json!({"ok": true, "kept": kept}))
    }

    pub fn live_count(&self) -> usize {
        self.lock().lives.len()
    }

    /// stop only what this app started
    pub fn shutdown(&self) {
        self.quitting.store(true, Ordering::SeqCst);
        let (model_pid, pis, chain_pid) = {
            let mut c = self.lock();
            let mp = if c.model.owned { c.model.pid } else { None };
            if mp.is_some() {
                c.model.stopping = true;
            }
            let pis: Vec<u32> = c.lives.values().map(|l| l.pid).collect();
            for l in c.lives.values_mut() {
                l.stdin = None;
            }
            c.lives.clear();
            c.by_sid.clear();
            let cp = c.chains.run.as_mut().map(|r| {
                r.stopping = true;
                r.pid
            });
            (mp, pis, cp)
        };
        if let Some(p) = model_pid {
            kill_tree(p);
        }
        for p in pis {
            kill_tree(p);
        }
        if let Some(p) = chain_pid {
            kill_tree(p);
        }
        // the CPU-only model servers (sched.rs) stop with the app
        for p in self.sched_cpu_stop_all() {
            kill_tree(p);
        }
        // the browser that models work in: closed in good order, so that it keeps what somebody signed in to there
        self.web_end();
        // this PC as a node: stop listening, and the Pi children it ran for paired PCs go
        self.nodes_shutdown();
        self.updates_shutdown();
        self.flush_chains();
    }
}

/// as many chats as can be at once are at work (chats.rs waits then)
pub(crate) const ALL_BUSY: &str = "As many chats as can work at once are at work. Wait until one of them is done.";
/// the owner pressed Stop while their message was still on its way
pub(crate) const STOPPED: &str = "You stopped this before it went out.";
/// another message is on its way to the chat's model in this very moment (session_prompt_with)
pub(crate) const ON_ITS_WAY: &str = "Another message is on its way to this chat's model.";

/// a chat's file ends with a whole line. (The power went, or the disk was full, while one was written: the next message would stand on the
/// same line, and neither could be read)
fn whole_end(f: &Path) {
    use std::io::{Seek, SeekFrom};
    let _ = std::fs::OpenOptions::new().read(true).append(true).open(f).and_then(|mut h| {
        let mut b = [b'\n'];
        if h.seek(SeekFrom::End(0))? > 0 {
            h.seek(SeekFrom::End(-1))?;
            h.read_exact(&mut b)?;
        }
        if b[0] != b'\n' { h.write_all(b"\n") } else { Ok(()) }
    });
}

/// closing a child: stdin EOF (Pi exits), killed 4 s later if still there
pub fn close_live(c: &mut Core, lid: u64) {
    if let Some(mut l) = c.lives.remove(&lid) {
        if let Some(id) = &l.id {
            if c.by_sid.get(id) == Some(&lid) {
                c.by_sid.remove(id);
            }
        }
        l.stdin = None;
        let pid = l.pid;
        let exited = l.exited.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(4000));
            if !exited.load(Ordering::SeqCst) {
                kill_tree(pid);
            }
        });
    }
}

pub fn copy_allowed(f: &str) -> bool {
    let low = f.to_lowercase();
    let models_like = f.starts_with("models") && f.ends_with(".json") && {
        let rest = &f["models".len()..];
        rest.starts_with('.') || rest.starts_with("-store.")
    };
    if models_like && f != "models-store.json" {
        return false;
    }
    !["auth", "key", "secret", "token", "cred", "pass"].iter().any(|w| low.contains(w))
}

fn tail_log(f: &Path) -> Vec<String> {
    let s = std::fs::read(f).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let lines: Vec<String> = s.split('\n').map(|l| l.trim_end_matches('\r').to_string()).filter(|l| !l.is_empty()).collect();
    lines[lines.len().saturating_sub(20)..].to_vec()
}

pub fn keep_tail(s: &mut String, n: usize) {
    let count = s.chars().count();
    if count > n {
        *s = s.chars().skip(count - n).collect();
    }
}
pub fn tail_chars(s: &str, n: usize) -> String {
    let count = s.chars().count();
    s.chars().skip(count.saturating_sub(n)).collect()
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn js_or_undef(v: &Value) -> String {
    if v.is_null() { "undefined".into() } else { js_string(v) }
}

fn merge(o: &mut Value, p: &Value) {
    if let (Some(a), Some(b)) = (o.as_object_mut(), p.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
}

/// which thoughts of a saved answer were meant for the reader (extensions/claude-rpc.mjs writes them as text since 0.3.5; these are the
/// chats from before): the second of two in a row, or the only one there is right after a message in the middle of the work
fn told(msgs: &[Value], i: usize) -> Vec<usize> {
    let m = &msgs[i];
    let Some(a) = m["content"].as_array().filter(|_| m["provider"] == json!("claude")) else { return vec![] };
    let is = |k: usize, t: &str| a.get(k).is_some_and(|b| b["type"] == json!(t));
    let mut l: Vec<usize> = (1..a.len()).filter(|k| is(*k, "thinking") && is(*k - 1, "thinking")).collect();
    let middle = i > 1 && msgs[i - 1]["role"] == json!("user") && msgs[i - 2]["role"] == json!("toolResult");
    if middle && l.is_empty() && is(0, "thinking") && is(1, "toolCall") && !a.iter().any(|b| b["type"] == json!("text")) {
        l.push(0);
    }
    l
}

/// history for the UI from Pi messages
pub fn to_history(cfg: &Config, msgs: &[Value]) -> Vec<Value> {
    let mut out = vec![];
    for (i, m) in msgs.iter().enumerate() {
        match m["role"].as_str() {
            Some("user") => {
                let mut e = json!({"role": "user", "text": crate::keeps::shown(&text_of(&m["content"])), "at": m["timestamp"]});
                crate::timed::dress(&text_of(&m["content"]), &mut e);
                crate::attach::dress(cfg, &mut e);
                out.push(e);
            }
            Some("assistant") => {
                let told = told(msgs, i);
                let blocks: Vec<Value> = match m["content"].as_array() {
                    Some(a) => a
                        .iter()
                        .enumerate()
                        .map(|(k, b)| match b["type"].as_str() {
                            Some("thinking") if told.contains(&k) => json!({"type": "text", "text": str_of(b, "thinking").trim()}),
                            Some("thinking") => json!({"type": "thinking", "text": str_of(b, "thinking")}),
                            Some("toolCall") => json!({"type": "toolCall", "id": b["id"], "name": b["name"], "args": b["arguments"]}),
                            _ => json!({"type": "text", "text": str_of(b, "text")}),
                        })
                        .collect(),
                    None => vec![json!({"type": "text", "text": if m["content"].is_null() { String::new() } else { js_string(&m["content"]) }})],
                };
                let why = crate::barred::plain(str_of(m, "provider"), str_of(m, "model"), str_of(m, "errorMessage")).or_else(|| crate::cards::said_no(str_of(m, "errorMessage"))).map(|t| json!(t)).unwrap_or_else(|| m["errorMessage"].clone());
                let mut e = json!({"role": "assistant", "blocks": blocks, "stopReason": m["stopReason"], "error": why, "at": m["timestamp"]});
                if m["provider"].is_string() {
                    e["by"] = json!({"provider": m["provider"], "id": m["model"]});
                }
                // (a research chat's answer: the pages it stands on)
                if let Some(s) = m["research"]["sources"].as_array() {
                    e["sources"] = s.iter().map(|s| json!({"title": s["title"], "url": s["url"], "words": s["quotes"][0]["text"]})).collect();
                }
                out.push(e);
            }
            Some("toolResult") => out.push(json!({"role": "toolResult", "id": m["toolCallId"], "name": m["toolName"],
                "text": text_of(&m["content"]), "isError": truthy(&m["isError"])})),
            _ => {}
        }
    }
    out
}

/// a card that waits, as the window hears of it
pub(crate) fn card_event(sid: &Value, req: &str, p: &Value) -> Value {
    json!({"t": "approval", "sid": sid, "reqId": req, "toolId": p["id"], "tool": p["tool"], "input": p["input"],
        "cwd": p["cwd"], "warn": if p["warn"].is_array() { p["warn"].clone() } else { json!([]) }, "always": p["always"], "never": p["never"], "why": p["why"], "freer": p["freer"], "own": p["own"], "node": p["node"], "plain": p["plain"]})
}

/// GET a loopback URL; Some(status) or None on error/timeout (http only)
pub fn http_status(u: &str, timeout_ms: u64) -> Option<u16> {
    use std::net::{TcpStream, ToSocketAddrs};
    let url = url::Url::parse(u).ok()?;
    if url.scheme() != "http" {
        return None;
    }
    let host = url.host_str()?.trim_start_matches('[').trim_end_matches(']').to_string();
    let port = url.port_or_known_default()?;
    let to = Duration::from_millis(timeout_ms);
    let addr = (host.as_str(), port).to_socket_addrs().ok()?.next()?;
    let mut s = TcpStream::connect_timeout(&addr, to).ok()?;
    s.set_read_timeout(Some(to)).ok()?;
    s.set_write_timeout(Some(to)).ok()?;
    let path = match url.query() {
        Some(q) => format!("{}?{}", url.path(), q),
        None => url.path().to_string(),
    };
    let hh = url.host_str()?;
    let req = format!("GET {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nAccept: */*\r\n\r\n", path, hh, port);
    s.write_all(req.as_bytes()).ok()?;
    let mut buf = [0u8; 64];
    let mut got = 0;
    while got < 12 {
        let n = s.read(&mut buf[got..]).ok()?;
        if n == 0 {
            break;
        }
        got += n;
    }
    let head = String::from_utf8_lossy(&buf[..got]).into_owned();
    head.split(' ').nth(1)?.parse().ok()
}

/// the model servers among the programs that run: `image`, and beside llama.cpp's the one that makes pictures
fn servers_in(list: &[(u32, String)], image: &str) -> Vec<u32> {
    let bare = |n: &str| n.to_ascii_lowercase().trim_end_matches(".exe").to_string();
    let same = |n: &str| bare(n) == bare(image) || bare(image) == "llama-server" && bare(n) == "sd-server";
    list.iter().filter(|(p, n)| *p != 0 && same(n)).map(|x| x.0).collect()
}
#[cfg(test)]
mod server_tests {
    use super::*;
    /// a program that does not read what it is given holds up nobody but itself
    #[test]
    fn a_program_that_does_not_read_holds_nobody_up() {
        struct Stuck;
        impl Write for Stuck {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                std::thread::sleep(std::time::Duration::from_secs(60));
                Ok(0)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut w = Mail::to(Stuck);
        let t0 = std::time::Instant::now();
        for _ in 0..50 {
            write_line(&mut w, &json!({"text": "x".repeat(200_000)}));
        }
        assert!(t0.elapsed().as_secs() < 5, "{:?}", t0.elapsed());
        // ... and what is written comes, whole and in its order
        let (tx, rx) = channel::<u8>();
        struct To(Sender<u8>);
        impl Write for To {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                b.iter().for_each(|b| drop(self.0.send(*b)));
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut w = Mail::to(To(tx));
        write_line(&mut w, &json!({"n": 1}));
        write_line(&mut w, &json!({"n": 2}));
        drop(w);
        assert_eq!(String::from_utf8(rx.iter().collect()).unwrap(), "{\"n\":1}\n{\"n\":2}\n");
    }
    #[test]
    fn a_line_that_was_cut_off_does_not_take_the_next_one_along() {
        let f = std::env::temp_dir().join(format!("od-end-{}.jsonl", rand_hex(4)));
        for (was, is) in [("{\"a\":1}\n{\"b\"", "{\"a\":1}\n{\"b\"\n"), ("{\"a\":1}\n", "{\"a\":1}\n"), ("", "")] {
            std::fs::write(&f, was).unwrap();
            whole_end(&f);
            assert_eq!(std::fs::read_to_string(&f).unwrap(), is);
        }
        let _ = std::fs::remove_file(f);
    }
    #[test]
    fn a_picture_server_is_a_running_model_too() {
        let l: Vec<(u32, String)> = [(0, "llama-server.exe"), (41, "llama-server.exe"), (42, "SD-server.exe"), (43, "notepad.exe")].map(|(p, n)| (p, n.to_string())).into();
        assert_eq!(super::servers_in(&l, "llama-server.exe"), [41, 42]);
        // (a test names a program of its own: then the owner's real servers do not count)
        assert_eq!(super::servers_in(&l, "notepad.exe"), [43]);
        assert!(super::servers_in(&l, "no-such.exe").is_empty() && super::servers_in(&[], "llama-server.exe").is_empty());
        // this test itself is among the programs that run, under its own name
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert!(super::servers_in(&crate::util::programs(), &me).contains(&std::process::id()));
    }
}

/// a Vabrik for a unit test, in an empty folder of its own: (that folder, it). `kept`: folders in there that stay on this PC, as the owner's file names them
#[cfg(test)]
pub(crate) fn of_test(kept: &[&str]) -> (PathBuf, Backend) {
    let base = std::env::temp_dir().join(format!("od-test-{}", rand_hex(6)));
    kept.iter().chain(&["state", "work"]).for_each(|d| std::fs::create_dir_all(base.join(d)).unwrap());
    let l: Vec<String> = kept.iter().map(|k| base.join(k).to_string_lossy().into_owned()).collect();
    std::fs::write(base.join("state").join("boundary.json"), json!({"localOnlyRoots": l}).to_string()).unwrap();
    let b = base.clone();
    let mut cfg = Config::load(&move |k| match k {
        "QD_TEST" => Some("1".into()),
        "QD_CLAUDE_AUTOCHECK" => Some("0".into()),
        "QD_STATE" => Some(b.join("state").to_string_lossy().into()),
        "QD_SESSIONS" | "QD_CARDS" | "QD_WORKSPACE" | "QD_QWEN_FLAG" | "QD_AGENT_DIR" | "QD_CLAUDE_CONFIG" => Some(b.join(k).to_string_lossy().into()),
        _ => None,
    });
    cfg.logs_dir = base.join("logs");
    (base, Shared::new(cfg).0)
}
/// a chat in it that works in `cwd`, with these messages of the person: its number
#[cfg(test)]
pub(crate) fn chat_of_test(be: &Shared, cwd: &Path, said: &[&str]) -> String {
    let id = format!("s{}", rand_hex(6));
    let mut l = vec![json!({"type": "session", "version": 3, "id": id, "timestamp": crate::chats::iso(now_ms()), "cwd": cwd.to_string_lossy()})];
    l.extend(said.iter().map(|t| json!({"type": "message", "id": rand_hex(4), "message": {"role": "user", "timestamp": now_ms(), "content": [{"type": "text", "text": t}]}})));
    std::fs::write(be.cfg.sessions_dir.join(format!("{}.jsonl", id)), l.iter().map(|x| format!("{}\n", x)).collect::<String>()).unwrap();
    id
}

#[cfg(test)]
mod told_tests {
    use super::*;
    #[test]
    fn what_was_meant_for_the_reader_is_text_in_chats_from_before() {
        let (base, be) = of_test(&[]);
        let th = |t: &str| json!({"type": "thinking", "thinking": t});
        let call = json!({"type": "toolCall", "id": "t1", "name": "read", "arguments": {}});
        let by = |who: &str, content: Value| json!({"role": "assistant", "provider": who, "model": "m", "content": content});
        let user = json!({"role": "user", "content": [{"type": "text", "text": "How long is the bed?"}]});
        let result = json!({"role": "toolResult", "toolCallId": "t1", "toolName": "read", "content": [{"type": "text", "text": "basil"}]});
        let kinds = |msgs: &[Value]| -> Vec<String> {
            to_history(&be.cfg, msgs).iter().filter(|h| h["role"] == json!("assistant")).map(|h| h["blocks"].as_array().unwrap().iter().map(|b| str_of(b, "type").to_string()).collect::<Vec<_>>().join(",")).collect()
        };
        // two in a row: the second is for the reader. One alone is its thinking, but not right after a message in the middle of the work
        let first = by("claude", json!([th("a"), th("Now I read."), call]));
        let alone = by("claude", json!([th("It is ten metres long."), call]));
        assert_eq!(kinds(&[user.clone(), first.clone(), result.clone(), alone.clone(), result.clone(), user.clone(), alone.clone()]), ["thinking,text,toolCall", "thinking,toolCall", "text,toolCall"]);
        // the start of a turn is no middle, words of its own are enough, and other makers' thoughts stay thoughts
        assert_eq!(kinds(&[user.clone(), alone]), ["thinking,toolCall"]);
        assert_eq!(kinds(&[result.clone(), user.clone(), by("claude", json!([th("a"), {"type": "text", "text": "Ten."}, call]))]), ["thinking,text,toolCall"]);
        assert_eq!(kinds(&[result, user, by("local", json!([th("a"), th("b"), call]))]), ["thinking,thinking,toolCall"]);
        let _ = std::fs::remove_dir_all(base);
    }
}
