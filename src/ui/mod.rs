// The window: one App state fed by backend events (mpsc + request_repaint), operations run on worker threads.
#[cfg(test)]
mod eventest;
mod accountsui;
#[cfg(test)]
mod boxtest;
mod atworkui;
mod jobsui;
mod boardui;
mod chainui;
mod composer;
pub mod again;
mod draftui;
mod autoui;
mod backui;
mod placeui;
mod suggestui;
mod roomui;
mod slashui;
mod wheel;
pub mod extui;
pub mod nodesui;
pub mod installui;
mod moveui;
mod setupui;
mod settingsui;
mod teamui;
mod ownui;
mod devinui;
mod serviceui;
mod bringui;
mod maxui;
mod newsui;
mod tour;
pub mod toursteps;
mod askcard;
mod attachui;
mod engineui;
mod examui;
mod updatesui;
pub mod convo;
pub mod livetest;
pub mod markdown;
mod pbui;
mod kitui;
mod checkinui;
mod pauseui;
mod pickui;
mod planui;
mod picui;
pub mod tlview;
mod deskui;
mod homeui;
mod pagesui;
pub(crate) mod look;
pub(crate) mod palette;
pub mod outside;
mod cloudui;
mod pullsui;
mod projui;
mod rulesui;
mod researchui;
mod sidebar;
mod theme;
mod topbar;
pub mod uitest;
#[cfg(feature = "voice")]
pub mod learnedui;
pub mod knownui;
mod ruledui;
mod tasteui;
mod notesui;
mod permitui;
mod projset;
mod timedui;
mod hooksui;
mod besideui;
mod connectui;
mod plugui;
mod pointer;
mod screenui;
mod wayui;
mod weavesui;
mod skillui;
mod noticesui;
#[cfg(feature = "voice")]
pub mod voiceui;
#[cfg(feature = "voice")]
mod takeui;

use crate::freedom::Freedom;
use crate::chain::newer_chain;
use crate::core::{Backend, Shared};
use crate::util::{str_of, Config};
use convo::{Conv, Flash};
use eframe::egui::{self, Frame, Pos2, Rect, RichText, Stroke};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use theme::*;

pub struct ShotCfg {
    pub file: PathBuf,
    pub select_first: bool,
    /// test kit only: start this card, then send `prompt` in a new session and shoot once it waits for approval or ends
    pub card: Option<String>,
    pub prompt: Option<String>,
    /// `prompt` is a question for the Research page
    pub ask: bool,
    /// window width for the shot (height stays 800)
    pub width: Option<f32>,
}

pub enum Op {
    Hello,
    Alert,
    /// a folder was chosen in the system's own window: for a new project, or for the next chat (pickui.rs)
    Folder { project: bool },
    /// what fills a chat's context was counted; its older messages were summed up; the level was set (roomui.rs)
    Room { sid: String },
    Compacted { sid: String },
    RoomSet,
    RoomCap { sid: String },
    /// going back in a chat, and what an answer changed (backui.rs)
    Back(backui::BackOp),
    /// the folder of a chat without a project (placeui.rs)
    Place { sid: String, op: placeui::PlaceOp },
    /// the next message, as it is likely to be (suggestui.rs)
    Suggest { sid: String },
    /// the / commands of this place; one of them ran (slashui.rs)
    Slashes,
    /// the Notes page was read, or something on it changed
    Notes,
    /// the Schedules page was read, or something on it changed
    Timed,
    Hooks,
    Connect,
    Skills,
    Plug,
    Weaves,
    Screen,
    /// what fits behind an @ or a $ in the box
    Names { key: String },
    /// Stop on something that runs (jobsui.rs)
    Job,
    /// the owner's own command (shorts.rs)
    Run { sid: String, text: String },
    /// asked on the side: the answer comes as an event
    Aside,
    Slash { text: String, sid: Option<String> },
    /// (its first message, and the files that go with it)
    /// `from`: what was open when it was sent
    NewSession { prompt: Option<(String, Vec<String>)>, from: Option<String> },
    Attach { n: u64 },
    Picked,
    /// a paid service named its models; it was kept, or removed (serviceui.rs). `no`: the form this belongs to
    SvcLook { no: u64 },
    SvcKept { no: u64 },
    /// the game kit was asked for, or to go (kitui.rs)
    Kit,
    /// a model file was chosen in the window of Windows (ownui.rs)
    OwnFile,
    /// chats of other programs were looked for, or brought over (bringui.rs)
    Bring { took: bool },
    /// max mode (maxui.rs)
    Max(maxui::Did),
    Open { sid: String, hit: Option<(Value, Vec<Vec<char>>)>, no: u64 },
    Prompt { sid: String, text: String, files: Vec<String> },
    /// a message was taken out of the queue. `back`: its words go into the box
    Queue { sid: String, back: bool },
    Approval { req: String },
    Search { seq: u64 },
    ChainCard { dir: String },
    ChainGet { id: String },
    /// `req`: what was to be planned, as it stood in the box; `from`: what was open then
    ChainPlan { req: String, files: Vec<String>, from: Option<String> },
    ChainCall { id: String },
    ChainStep { key: String },
    ChainDiff { id: String },
    Proj(projui::POp),
    Pick(pickui::PickOp),
    /// model mode was pressed: what would stop is said first (mode.rs)
    Mode { on: bool },
    Nothing,
}

#[derive(Default)]
pub struct SearchState {
    pub q: String,
    pub ran_q: String,
    pub session_scope: bool,
    pub auto: bool,
    pub include_archived: bool,
    pub open: bool,
    pub due: Option<f64>,
    pub seq: u64,
    pub result: Option<Value>,
    pub hits: Vec<Value>,
    pub words: Vec<Vec<char>>,
    pub msg: Option<String>,
    pub act: usize,
    pub focus: bool,
    pub select_all: bool,
    pub scroll_act: bool,
    pub open_after: bool,
    /// the box is there; otherwise search is one quiet button
    pub boxed: bool,
}
impl SearchState {
    pub fn shown(&self) -> bool {
        self.boxed || self.focus || self.open || !self.q.is_empty()
    }
    /// another page or chat: the box and what was found go with the one that was left (an answer still on its way is not shown)
    pub fn away(&mut self) {
        self.q.clear();
        self.ran_q.clear();
        self.hits.clear();
        self.words.clear();
        self.result = None;
        self.msg = None;
        self.due = None;
        self.act = 0;
        self.seq += 1;
        (self.open, self.boxed, self.open_after) = (false, false, false);
    }
}

#[derive(Default)]
pub struct ChainUi {
    pub extra: String,
    /// ... and the one that is on its way
    pub sent: Option<String>,
    pub gate: bool,
    pub msg: Option<String>,
    pub busy: bool,
}

pub enum Confirm {
    DeleteSession { id: String, title: String },
    DeleteChain { id: String, title: String },
    /// a project goes (gone.rs). `mark`: what the question named
    DeleteProject { pid: String, text: String, mark: String },
    /// the owner's "Override: apply without review" on an always-verify model's work
    OverrideApply { sub: String, model: String, no: String },
    /// another local model takes the place of the one that is at work
    SwapModel { id: String },
    /// a maker that a chosen model belongs to is not in the project yet (byword.rs)
    LetIn { pid: String, text: String, mark: String, yes: String, again: projui::LetAgain },
    /// Open on a file that would run (policy "Open may launch runnable files", one confirmation per file)
    OpenRunnable { pid: String, path: String, text: String },
    /// something would be lost: `text` names it, `yes` says what the button does
    Sure { text: String, yes: String, what: Sure },
}
/// what is written already stays, and this comes below it
fn below(had: &str, text: &str) -> String {
    [had.trim_end(), text].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("\n\n")
}
#[cfg(test)]
#[test]
fn words_for_the_box_take_nothing_out_of_it() {
    assert_eq!((below("", "Look at it").as_str(), below("I was in the mid\n", "Look at it").as_str()), ("Look at it", "I was in the mid\n\nLook at it"));
}
/// what a yes to such a question does
#[derive(Clone)]
pub enum Sure {
    /// a worker's work goes, with its copy and its branch
    Discard(String),
    /// a saved team takes the place of the one a project has
    Team { pid: String, name: String },
    /// a task for the cloud goes there without the new files of the folder
    Cloud { pid: String, task: String, model: String },
    /// a paid service goes, with its key
    Service(String),
    Relay,
    Pc(String),
    Phone(String),
    #[cfg(feature = "voice")]
    Voice(String),
}

struct Shot {
    cfg: ShotCfg,
    stage: u32,
    frames: u32,
    started: f64,
    done: Arc<Mutex<Option<Result<(), String>>>>,
    opened: bool,
}

pub struct App {
    look: look::LookUi,
    /// the window closes: an update takes over (renew.rs)
    leave: bool,
    /// frames drawn; an update that started this program hears of the tenth
    drawn: u32,
    be: Backend,
    rx: Receiver<Value>,
    op_tx: Sender<(Op, Result<Value, String>)>,
    op_rx: Receiver<(Op, Result<Value, String>)>,
    ctx: egui::Context,
    hello: bool,
    cards: Vec<Value>,
    model: Value,
    sessions: Vec<Value>,
    recent: Vec<String>,
    workspace: String,
    /// how much a chat may do that has no answer of its own (freedom.rs)
    free_all: Freedom,
    /// "I don't write code" for every chat (nocode.rs)
    nocode: bool,
    guard_on: bool,
    convs: HashMap<String, Conv>,
    cur: Option<String>,
    opening: Option<String>,
    /// counts the openings: the answer to an earlier one is not used (what happened in between belongs to the later chat)
    open_no: u64,
    /// what happened in it meanwhile
    held: Vec<Value>,
    // sidebar
    folder: String,
    made_session: bool,
    filter: String,
    show_archived: bool,
    renaming: Option<(String, String, bool)>,
    /// for how many frames the row that is to have the box for it was not in sight: then it gets a window of its own
    rename_out: u8,
    open_cards: HashSet<String>,
    model_busy: bool,
    // composer
    msg: String,
    /// what was written and not sent in the places that are not open (draftui.rs)
    drafts: HashMap<String, draftui::Draft>,
    /// another field than the message box was written in, or a menu was open, when the last picture was drawn (esc_other)
    esc_own: bool,
    /// chats that could not be read, and why
    unread: HashMap<String, String>,
    /// the size of everything, and the wheel that is held down
    wheel: wheel::Wheel,
    /// what fills the context of the open chat (the panel at the right)
    room: roomui::RoomUi,
    back: backui::BackUi,
    folderp: placeui::PlaceUi,
    suggest: suggestui::SuggestUi,
    /// the / commands over the message box
    slash: slashui::SlashUi,
    att: attachui::AttUi,
    /// the panels over the message box, and where a new chat starts
    pick: pickui::PickUi,
    accs: accountsui::AccountsUi,
    /// a narrow window: the sidebar has come in over the page
    side_open: bool,
    /// a sent picture that is shown large
    large: Option<Value>,
    /// ... and those that belong together with it, in their order (convo.rs, beside)
    large_with: Vec<Value>,
    /// the last lines of a model that broke off, over a page that has no message box
    crash_shown: bool,
    /// a window that was opened again shows what the last one showed
    back_to: Option<String>,
    /// where the window is, and whether it fills the screen
    pub(crate) place: Option<(Rect, bool)>,
    sending: bool,
    // search
    sr: SearchState,
    flash: Option<Flash>,
    toast: Option<(String, f64)>,
    /// the words of it that are good news: they stand there without the warning sign
    toast_good: String,
    max: maxui::MaxUi,
    notes: notesui::NotesUi,
    /// Settings: the frame around its pages (settingsui.rs)
    set: settingsui::SetUi,
    timed: timedui::TimedUi,
    hooks: hooksui::HooksUi,
    connect: connectui::ConnectUi,
    plug: plugui::PlugUi,
    weaves: weavesui::WeavesUi,
    /// where the person was before
    way: wayui::WayUi,
    screen: screenui::ScreenUi,
    /// a second thing beside the open one, and where the one that is written in lies
    beside: Option<besideui::Beside>,
    here: Rect,
    /// the tutorial
    news: newsui::NewsUi,
    tour: tour::TourUi,
    // chain
    chains: HashMap<String, Value>,
    chain_ui: HashMap<String, ChainUi>,
    chain_ok: Option<Value>,
    chain_due: Option<f64>,
    chain_dir_checked: Option<String>,
    chain_note: Option<String>,
    copied: Option<(String, f64)>,
    transcripts: HashMap<String, Option<Result<Value, String>>>,
    diffs: HashMap<String, Option<Result<Value, String>>>,
    // dialogs
    alert: Option<String>,
    /// model mode waits for a yes: on or off, what would stop, and the mark of that
    mode_ask: Option<(bool, Vec<String>, String)>,
    /// it was pressed, and what is running is being looked at
    mode_look: bool,
    /// the makers whose sign-in was opened: who, when, and whether the window has been out of sight since
    signing: Vec<(&'static str, f64, bool)>,
    /// the game kit for Godot (kitui.rs)
    kit: kitui::KitUi,
    /// what a team made that can be tried (checkinui.rs)
    checkin: checkinui::Checkins,
    /// a maker's program that was missing and is being put here; its sign-in opens when it has come
    getting: Option<Getting>,
    /// when the window last looked which of those programs are here
    ways_at: f64,
    /// how far the start page reaches past its room (points); nothing on it should have to be scrolled
    start_over: f32,
    /// (tests) what "Sign in" would have opened
    signed: String,
    confirm: Option<Confirm>,
    busy_approvals: HashSet<String>,
    shot: Option<Shot>,
    focus_msg: bool,
    // UI test mode: scripted input events, one batch per frame
    ut: Option<uitest::UiTest>,
    lt: Option<livetest::LiveTest>,
    /// each batch, and for a pointer batch the probe it aims at (re-aimed at delivery; see raw_input_hook)
    inject: std::collections::VecDeque<(Vec<egui::Event>, Option<String>)>,
    /// frames a pointer batch has been held back waiting for a still layout
    inject_wait: u32,
    inject_since: Option<std::time::Instant>,
    /// backend events and op results that arrived before this frame's input was decided; ui() applies them first
    ev_buf: std::collections::VecDeque<Value>,
    op_buf: std::collections::VecDeque<(Op, Result<Value, String>)>,
    scroll_probe: Option<String>,
    /// an approval arrived: ask Windows for the owner's attention (taskbar flash) if the window is not in front
    pub(crate) attention: bool,
    /// how many times the attention request was sent (the UI test reads it)
    pub(crate) attention_sent: u32,
    /// nothing is drawn now (minimized or covered), and when the last picture was
    hidden: bool,
    drawn_at: std::time::Instant,
    /// how many of the attention requests were sent while it was so (the UI test reads it)
    pub(crate) attention_hidden: u32,
    /// what the mouse pointer looked like in the last frame (pointer.rs)
    pointer: egui::CursorIcon,
    /// what to say in Windows while another window is in front: who, what, and the page it opens (outside.rs)
    pub(crate) notices: Vec<(String, String, String)>,
    /// the list of what is at work keeps its height while the pointer is over the sidebar (atworkui.rs)
    work_rows: usize,
    /// what runs besides the models (jobsui.rs)
    jobs: Vec<Value>,
    /// the For you page is to show them
    jobs_see: bool,
    win_title: String,
    // projects, roster, sub-agents
    pj: projui::ProjUi,
    cloudui: cloudui::CloudUi,
    desk: deskui::DeskUi,
    /// voice chat (voiceui.rs)
    #[cfg(feature = "voice")]
    pub(crate) vc: voiceui::VoiceUi,
}

pub fn run(shot: Option<ShotCfg>) -> i32 {
    run_cfg(Config::from_env(), shot, None)
}

pub fn run_cfg(cfg: Config, shot: Option<ShotCfg>, test: Option<uitest::UiTest>) -> i32 {
    run_inner(cfg, shot, test, None)
}

/// `--live-test`: the window driven against the real local models
pub fn run_live(cfg: Config, live: livetest::LiveTest) -> i32 {
    run_inner(cfg, None, None, Some(live))
}

use outside::show_open_window;

fn run_inner(cfg: Config, shot: Option<ShotCfg>, test: Option<uitest::UiTest>, live: Option<livetest::LiveTest>) -> i32 {
    if shot.is_none() && test.is_none() && live.is_none() && crate::os::no_screen() {
        eprintln!("There is no screen here for Vabrik's window. In this terminal:\n\nvabrik\n      starts a chat\nvabrik box on\n      runs Vabrik all the time, for your phone and your other PCs");
        return 1;
    }
    // two windows on one state folder would write over each other's records; a window that is closing gets a moment
    let mut room = false;
    let lock = crate::store::lock_state(&cfg.state_dir, 0).or_else(|| {
        room = crate::ask::make_room(&cfg.state_dir);
        crate::store::lock_state(&cfg.state_dir, 8000)
    });
    let Some(_lock) = lock else {
        eprintln!("Vabrik is already open on {}", cfg.state_dir.display());
        let person = shot.is_none() && test.is_none() && live.is_none();
        if person && show_open_window() {
            return 0;
        }
        // (one without a window lets go as soon as the question is answered that a terminal asked it: ask.rs)
        if person && room {
            outside::tell("Vabrik is still answering a question from a terminal. Its window can open when that is done: start Vabrik again then.");
        }
        return 3;
    };
    crate::store::install_crash_log(cfg.logs_dir.clone(), cfg.state_dir.clone());
    let (be, rx) = Shared::new(cfg);
    be.start_timers();
    // multi-PC nodes: listen again only if the owner left it on, and check paired PCs now and then (nodes.rs)
    be.nodes_start();
    // long runs (runs.rs): power notifications, keep-awake, and work the app was closed on starts again (owner toggle)
    be.runs_start();
    be.updates_start();
    if let Err(e) = be.ask_listen() {
        eprintln!("{}", e);
    }
    // the restart into max mode is over: what still came up is closed, and what that brought is written down (maxmode.rs)
    if test.is_none() && shot.is_none() && live.is_none() {
        let b = be.clone();
        crate::maxmode::settle_later(&be.cfg, move || b.emit(json!({"t": "max", "on": true})));
    }
    {
        let b = be.clone();
        std::thread::spawn(move || {
            b.runs_resume_on_open();
        });
    }
    let size = [shot.as_ref().and_then(|s| s.width).unwrap_or(1280.0), 800.0];
    if test.is_some() || live.is_some() {
        uitest::enable_probes();
    }
    let result_slot: Arc<Mutex<Option<Result<(), String>>>> = Arc::new(Mutex::new(None));
    let has_shot = shot.is_some();
    let (mut rx, mut shot, mut test, mut live) = (Some(rx), shot, test, live);
    let mut tries = again::Tries::default();
    // (a PC on which that does not open: every way the drawing library knows)
    let mut plain = false;
    let r = loop {
        let look = look::Look::load(&be.cfg.state_dir);
        let mut view = egui::ViewportBuilder::default().with_title("Vabrik").with_icon(look::window_icon(look.palette)).with_inner_size(size).with_min_inner_size([640.0, 420.0]);
        let kept = again::kept();
        if let Some((r, whole)) = kept.as_ref().and_then(|k| k.place) {
            view = view.with_inner_size(r.size()).with_position(r.min).with_maximized(whole);
        }
        let mut opts = eframe::NativeOptions { viewport: view, ..Default::default() };
        if !plain {
            again::lean(&mut opts);
        }
        if tries.without_card() {
            again::other_card(&mut opts);
        }
        let events = rx.take().unwrap_or_else(|| be.events_again());
        let (be2, slot2, shot, live) = (be.clone(), result_slot.clone(), shot.take(), live.take());
        let (first, test) = (!tries.again(), test.take());
        let ran = again::guard(move || {
            eframe::run_native(
                "Vabrik",
                opts,
                Box::new(move |cc| {
                    theme::setup(&cc.egui_ctx);
                    let ctx = cc.egui_ctx.clone();
                    let c2 = ctx.clone();
                    be2.set_notify(Arc::new(move || c2.request_repaint()));
                    let mut app = App::new(be2, events, ctx, shot.map(|c| Shot { cfg: c, stage: 0, frames: 0, started: 0.0, done: slot2, opened: false }));
                    app.look = look::LookUi::new(look);
                    app.look_apply(&cc.egui_ctx);
                    app.set.all = test.is_some() && std::env::var_os("QD_UITEST_FOLDED").is_none();
                    app.ut = test;
                    app.lt = live;
                    if !first {
                        app.take_over(kept.unwrap_or_default());
                    }
                    Ok(Box::new(app))
                }),
            )
        });
        match ran {
            Some(Ok(())) => break Ok(()),
            Some(Err(e)) if !tries.again() && plain => break Err(e.to_string()),
            Some(Err(e)) if !tries.again() => {
                crate::util::dlog(&format!("not through DirectX 12: {}", e));
                plain = true;
                continue;
            }
            _ => {}
        }
        match tries.next(std::time::Instant::now()) {
            Some(d) => std::thread::sleep(d),
            None => break Err("the graphics card cannot draw the window".to_string()),
        }
    };
    crate::util::dlog("run_native returned");
    be.shutdown();
    crate::util::dlog("shutdown done");
    if let Err(e) = r {
        eprintln!("window error: {}", e);
        return 1;
    }
    if has_shot {
        match result_slot.lock().unwrap().take() {
            Some(Ok(())) => return 0,
            Some(Err(e)) => {
                eprintln!("screenshot failed: {}", e);
                return 1;
            }
            None => {
                eprintln!("screenshot was not taken");
                return 1;
            }
        }
    }
    0
}

fn free_of(settings: &Value) -> Freedom {
    match str_of(settings, "approvalMode") {
        "auto+" => Freedom::Plus,
        "auto" => Freedom::Auto,
        "auto-edits" => Freedom::Edits,
        _ => Freedom::Manual,
    }
}

impl App {
    fn test_input(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(u) = self.ut.as_mut() {
            raw_input.dropped_files.append(&mut u.drops);
        }
        if self.inject.is_empty() {
            return;
        }
        // (a picture is being written: that can hold a frame for so long that press and release no longer count as a click)
        if self.ut.as_ref().and_then(|u| u.shot.as_ref()).is_some_and(|s| s.lock().unwrap().is_none()) {
            ctx.request_repaint();
            return;
        }
        // UI test input. A click is aimed at a widget's probe rect, but it lands a few frames later: anything that moves
        // the layout in between (a backend event or op result applied at the start of the frame, a scroll animation) made
        // it miss now and then (the old stage 77 flake). So a pointer batch waits until its widget has stood still for a
        // frame and nothing is waiting to be applied, then goes to where the widget is now (held at most 90 frames
        // and 2.5 seconds: with the display asleep 90 frames are over before a page has scrolled).
        while let Ok(ev) = self.rx.try_recv() {
            self.ev_buf.push_back(ev);
        }
        while let Ok(r) = self.op_rx.try_recv() {
            self.op_buf.push_back(r);
        }
        let key = self.inject.front().and_then(|(_, k)| k.clone());
        if let Some(k) = key {
            let (cur, prev) = (uitest::probe_rect(&k), uitest::prev_probe_rect(&k));
            let still = cur.is_some() && cur == prev && self.ev_buf.is_empty() && self.op_buf.is_empty();
            let since = *self.inject_since.get_or_insert_with(std::time::Instant::now);
            if !still && (self.inject_wait < 90 || since.elapsed().as_millis() < 2500) {
                self.inject_wait += 1;
                ctx.request_repaint();
                return;
            }
            if std::env::var_os("QD_UITEST_LOG").is_some() {
                println!("  aim {} at {:?} after {} frames{}, panel {:?}, focus {:?}", k, cur, self.inject_wait, if still { "" } else { " (not still)" }, self.pick.open.is_some(), ctx.memory(|m| m.focused()));
            }
            self.inject_wait = 0;
            self.inject_since = None;
            let (mut batch, _) = self.inject.pop_front().unwrap();
            if let Some(r) = cur {
                let p = r.center();
                for e in batch.iter_mut() {
                    match e {
                        egui::Event::PointerMoved(q) => *q = p,
                        egui::Event::PointerButton { pos, .. } => *pos = p,
                        _ => {}
                    }
                }
            }
            raw_input.events.extend(batch);
        } else if let Some((batch, _)) = self.inject.pop_front() {
            raw_input.events.extend(batch);
        }
    }
    /// the window before this one could not be drawn any more (again.rs)
    fn take_over(&mut self, k: again::Keep) {
        self.drafts_over(k.drafts, &k.cur);
        // (whoever read these files told the window that is gone)
        for c in self.att.unread() {
            self.att.notes.push(format!("{} was still being read. Attach it again.", c));
        }
        self.ut = k.test;
        if let Some(t) = &mut self.ut {
            t.new_clock();
        }
        self.back_to = k.cur;
        self.toast = Some(("The graphics card was full, so the window was opened again. Your chats went on meanwhile.".into(), self.now() + 12.0));
    }
    fn new(be: Backend, rx: Receiver<Value>, ctx: egui::Context, shot: Option<Shot>) -> App {
        let set = settingsui::SetUi::new(&be.cfg);
        let (op_tx, op_rx) = channel();
        #[cfg(feature = "voice")]
        let vc = voiceui::VoiceUi::new(&be.cfg.state_dir);
        let wheel = wheel::Wheel::load(&be.cfg.state_dir);
        let mut app = App {
            be,
            rx,
            op_tx,
            op_rx,
            ctx,
            hello: false,
            cards: vec![],
            look: Default::default(),
            model: json!({"phase": "stopped"}),
            sessions: vec![],
            recent: vec![],
            workspace: String::new(),
            free_all: Freedom::Manual,
            nocode: false,
            guard_on: true,
            convs: HashMap::new(),
            cur: None,
            opening: None,
            open_no: 0,
            held: vec![],
            folder: String::new(),
            made_session: false,
            filter: String::new(),
            show_archived: false,
            renaming: None,
            rename_out: 0,
            open_cards: HashSet::new(),
            model_busy: false,
            msg: String::new(),
            drafts: HashMap::new(),
            esc_own: false,
            unread: HashMap::new(),
            wheel,
            room: Default::default(),
            back: Default::default(),
            folderp: Default::default(),
            suggest: Default::default(),
            slash: Default::default(),
            att: Default::default(),
            pick: Default::default(),
            accs: Default::default(),
            side_open: false,
            large: None,
            large_with: vec![],
            crash_shown: false,
            back_to: None,
            place: None,
            sending: false,
            sr: SearchState { auto: true, ..Default::default() },
            flash: None,
            // (the restart out of max mode has just been: maxmode.rs)
            toast: std::env::args().any(|a| a == "--back").then(|| (BACK.to_string(), 12.0)),
            max: maxui::MaxUi::default(),
            notes: Default::default(),
            set,
            timed: Default::default(),
            hooks: Default::default(),
            connect: Default::default(),
            plug: Default::default(),
            weaves: Default::default(),
            way: Default::default(),
            screen: Default::default(),
            beside: None,
            here: Rect::NOTHING,
            leave: false,
            drawn: 0,
            news: newsui::NewsUi::default(),
            tour: tour::TourUi::default(),
            chains: HashMap::new(),
            chain_ui: HashMap::new(),
            chain_ok: None,
            chain_due: Some(0.0),
            chain_dir_checked: None,
            chain_note: None,
            copied: None,
            transcripts: HashMap::new(),
            diffs: HashMap::new(),
            alert: None,
            mode_ask: None,
            mode_look: false,
            signing: vec![],
            kit: Default::default(),
            checkin: Default::default(),
            getting: None,
            ways_at: -1.0,
            start_over: 0.0,
            signed: String::new(),
            confirm: None,
            busy_approvals: HashSet::new(),
            shot,
            focus_msg: true,
            toast_good: BACK.into(),
            ut: None,
            lt: None,
            inject: Default::default(),
            inject_wait: 0,
            inject_since: None,
            ev_buf: Default::default(),
            op_buf: Default::default(),
            scroll_probe: None,
            attention: false,
            attention_sent: 0,
            hidden: false,
            drawn_at: std::time::Instant::now(),
            attention_hidden: 0,
            pointer: Default::default(),
            notices: vec![],
            work_rows: 0,
            jobs: vec![],
            jobs_see: false,
            win_title: String::new(),
            pj: Default::default(),
            cloudui: Default::default(),
            desk: Default::default(),
            #[cfg(feature = "voice")]
            vc,
        };
        if app.shot.is_none() {
            app.drafts_load();
        }
        app.op(Op::Hello, |be| Ok(be.state()));
        app
    }

    /// run a blocking backend call on a worker thread; the result comes back as (Op, Result)
    pub fn op(&self, tag: Op, f: impl FnOnce(&Backend) -> Result<Value, String> + Send + 'static) {
        let be = self.be.clone();
        let tx = self.op_tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let r = f(&be);
            let _ = tx.send((tag, r));
            ctx.request_repaint();
        });
    }

    fn now(&self) -> f64 {
        // (the clock of the window stands while nothing is drawn)
        self.ctx.input(|i| i.time) + if self.hidden { self.drawn_at.elapsed().as_secs_f64() } else { 0.0 }
    }

    pub fn cur_is_chain(&self) -> bool {
        self.cur.as_deref().map(crate::chain::chain_id_ok).unwrap_or(false)
    }
    /// the open conversation's session id (not a chain, project or sub-agent page)
    pub fn cur_session(&self) -> Option<String> {
        self.cur.clone().filter(|c| !crate::chain::chain_id_ok(c) && !crate::projects::project_id_ok(c) && !projui::is_sub_id(c))
    }
    pub fn proj_title(&self) -> Option<(String, String)> {
        if let Some(p) = self.cur_proj().and_then(|p| self.proj_rc(&p)) {
            return Some((str_of(&p, "name").to_string(), str_of(&p, "folder").to_string()));
        }
        let sub = self.cur_sub()?;
        let (_, s) = self.find_sub(&sub)?;
        Some((format!("{} on {}", { let r = str_of(&s, "role"); let mut c = r.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }, str_of(&s, "modelLabel")), String::new()))
    }
    pub fn cur_row(&self) -> Option<&Value> {
        let c = self.cur.as_deref()?;
        self.sessions.iter().find(|s| s["id"] == json!(c))
    }
    pub fn active_card(&self) -> Option<&Value> {
        let id = self.model["cardId"].as_str()?;
        self.cards.iter().find(|c| c["valid"] == json!(true) && c["id"] == json!(id))
    }
    pub fn conv(&self) -> Option<&Conv> {
        self.convs.get(self.cur.as_deref()?)
    }
    // ---------------------------------------------------------------- events from the backend
    fn on_event(&mut self, ev: Value) {
        if let Some(lt) = self.lt.as_mut() {
            lt.record(&ev);
        }
        // a role waits for the owner (any session or sub-agent): flash the taskbar when the window is not in front (update() sends it)
        if str_of(&ev, "t") == "approval" {
            self.attention = true;
            let (who, page, _) = self.card_from(str_of(&ev, "sid"));
            let what = crate::rules::card_what(&ev);
            self.notices.push((who, format!("asks: {} {}", str_of(&ev, "tool"), what), page));
        }
        // a chat's turn is over: a question, a finished reply or a failure the owner has not seen (atwork.rs)
        if str_of(&ev, "t") == "turn_over" {
            self.turn_over(&ev);
        }
        // a pull request was opened by itself, merged, or got an answer (pulls.rs)
        if str_of(&ev, "t") == "pull_news" {
            let pid = str_of(&ev, "pid").to_string();
            let name = self.pj.projects.iter().find(|p| p["id"] == json!(pid)).map(|p| str_of(p, "name").to_string()).unwrap_or_default();
            self.attention = true;
            self.toast = Some((format!("{}: {}", name, str_of(&ev, "text")), self.now() + 8.0));
            self.notices.push((name, str_of(&ev, "text").into(), pid));
        }
        // a step of a team's work can be tried (checkin.rs)
        if str_of(&ev, "t") == "checkin" {
            self.attention = true;
            self.notices.push((str_of(&ev, "name").into(), format!("can be tried: {}", str_of(&ev, "text")), str_of(&ev, "pid").into()));
        }
        // (a folder that is to stay on this PC is not there: core.rs, boundary_tell)
        if str_of(&ev, "t") == "tell" {
            self.toast = Some((str_of(&ev, "text").to_string(), self.now() + 20.0));
        }
        // the same of a chat's own (chatpull.rs)
        if str_of(&ev, "t") == "chat_note" {
            let sid = str_of(&ev, "sid").to_string();
            let name = self.sessions.iter().find(|s| s["id"] == json!(sid)).map(|s| str_of(s, "title").to_string()).unwrap_or_default();
            self.attention = true;
            self.toast = Some((str_of(&ev, "text").to_string(), self.now() + 8.0));
            self.notices.push((name, str_of(&ev, "text").into(), sid));
        }
        // voice chat: the open conversation's agent may speak; cards are announced
        #[cfg(feature = "voice")]
        self.voice_on_event(&ev);
        self.desk_event(&ev);
        if self.on_proj_event(&ev) {
            return;
        }
        match str_of(&ev, "t") {
            "gamekit" => self.kit_event(),
            "hello" => {
                self.hello = true;
                self.pj.projects = ev["projects"].as_array().cloned().unwrap_or_default().into_iter().map(Arc::new).collect();
                self.pj.catalogue = ev["catalogue"].as_array().cloned().unwrap_or_default();
                self.pj.templates = ev["templates"].as_array().cloned().unwrap_or_default();
                self.pj.pb.list = ev["playbooks"].as_array().cloned().unwrap_or_default();
                self.pj.pb.dir = str_of(&ev, "playbooksDir").to_string();
                self.pj.sched = ev["sched"].clone();
                self.pj.ext.records = ev["scoreboard"].as_array().cloned().unwrap_or_default();
                if ev["runs"].is_object() {
                    self.pj.ext.runs = ev["runs"].clone();
                }
                self.cards = ev["cards"].as_array().cloned().unwrap_or_default();
                self.model = self.be.model_view();
                self.max.on = self.be.max_on();
                self.sessions = ev["sessions"].as_array().cloned().unwrap_or_default();
                self.recent = ev["recent"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                self.workspace = str_of(&ev, "workspace").into();
                self.free_all = free_of(&ev["settings"]);
                self.nocode = ev["settings"]["nocode"] == json!(true);
                self.guard_on = ev["settings"]["guardEnabled"] != json!(false);
                self.place_load();
                self.cat_load();
                self.schedule_chain_check();
            }
            "options" => self.set.all = ev["all"] == json!(true),
            "max" => self.max_is(ev["on"] == json!(true)),
            "model" => {
                // the state as it is now: two threads may send their notices in the wrong order, and the last one must not win
                self.model = self.be.model_view();
                self.cat_load();
            }
            "sessions" => {
                let old = std::mem::replace(&mut self.sessions, ev["list"].as_array().cloned().unwrap_or_default());
                self.view_check(&old);
            }
            "mind" => self.notes.due = true,
            "settings" => {
                self.free_all = free_of(&ev);
                self.nocode = ev["nocode"] == json!(true);
                self.guard_on = ev["guardEnabled"] != json!(false);
                if let Some(sid) = self.cur_session() {
                    self.view_load(&sid);
                }
            }
            // chosen on a phone (phoneset.rs): it is in the files already
            "look_put" => {
                self.look.look = look::Look::load(&self.be.cfg.state_dir);
                self.look.put = true;
            }
            #[cfg(feature = "voice")]
            "voice_put" => self.voice_reload(),
            "chain" => {
                let c = &ev["chain"];
                let id = str_of(c, "id").to_string();
                if let Some(r) = self.chains.get_mut(&id) {
                    let events = r["events"].take();
                    *r = c.clone();
                    r["events"] = events;
                    if str_of(c, "state") != "done" {
                        self.diffs.remove(&id);
                    }
                }
            }
            "chain_ev" => {
                let id = str_of(&ev, "cid").to_string();
                if let Some(r) = self.chains.get_mut(&id) {
                    let q = ev["ev"]["_q"].as_u64().unwrap_or(0);
                    let last = r["events"].as_array().and_then(|a| a.last()).and_then(|e| e["_q"].as_u64()).unwrap_or(0);
                    if q > last {
                        if let Some(a) = r["events"].as_array_mut() {
                            a.push(ev["ev"].clone());
                        }
                    }
                }
            }
            "chain_gone" => {
                let id = str_of(&ev, "cid").to_string();
                self.chains.remove(&id);
                if self.cur.as_deref() == Some(id.as_str()) {
                    self.go_gone();
                }
            }
            _ => {
                if let Some(sid) = ev["sid"].as_str() {
                    // the owner took a waiting message back: its words are in the box again
                    if ev["back"].is_object() && self.pick.took.as_deref() == Some(sid) {
                        self.pick.took = None;
                        self.words_home(sid, str_of(&ev["back"], "text").into(), ev["back"]["files"].as_array().into_iter().flatten().map(|f| str_of(f, "id").to_string()).collect());
                    }
                    // (Stop ended an answer: what is taken back in this chat later, somebody else takes back)
                    if ev["t"] == json!("working") && ev["on"] != json!(true) && self.pick.took.as_deref() == Some(sid) {
                        self.pick.took = None;
                    }
                    self.back_event(&ev);
                    self.suggest_event(&ev);
                    if matches!(ev["t"].as_str(), Some("place" | "moved" | "changed" | "settled")) {
                        self.place_event(sid);
                    }
                    // (what fills the open chat's context changed: roomui.rs)
                    if self.room.sid == sid && matches!(ev["t"].as_str(), Some("ctx" | "room" | "settled" | "msg_end" | "user")) {
                        self.room.due = true;
                    }
                    for (_, _, l) in self.pj.sub_held.values_mut().filter(|h| h.0 == sid && h.2.len() < 20_000) {
                        l.push(ev.clone());
                    }
                    if let Some(c) = self.convs.get_mut(sid) {
                        c.apply(&ev);
                    } else if self.opening.as_deref() == Some(sid) && self.held.len() < 20_000 {
                        // (what happens while the chat is being opened: Op::Open)
                        self.held.push(ev);
                    }
                }
            }
        }
    }

    fn on_op(&mut self, tag: Op, r: Result<Value, String>) {
        match tag {
            Op::Hello => {
                if let Ok(v) = r {
                    self.on_event(v);
                }
                if let Some(id) = self.back_to.take() {
                    self.select(&id);
                }
            }
            Op::Alert => {
                self.model_busy = false;
                match r {
                    Err(e) => self.alert = Some(e),
                    // (a deleted chat's own copy of its folder)
                    Ok(v) => {
                        if let Some(p) = v["kept"].as_str() {
                            self.alert = Some(format!("The chat is deleted. Its copy of the folder holds files that are nowhere else, so it stays: {}", p));
                        }
                    }
                }
            }
            Op::Nothing => {}
            Op::Room { sid } => self.on_room(&sid, r),
            Op::Back(b) => self.on_back(b, r),
            Op::Place { sid, op } => self.on_place(&sid, op, r),
            Op::Suggest { sid } => {
                if let Ok(v) = r {
                    self.on_suggest(&sid, &v);
                }
            }
            Op::Slashes => self.on_slashes(r),
            Op::Notes => self.on_notes(r),
            Op::Timed => self.on_timed(r),
            Op::Hooks => self.on_hooks(r),
            Op::Connect => self.on_connect(r),
            Op::Skills => self.on_skills(r),
            Op::Plug => self.on_plug(r),
            Op::Weaves => self.on_weaves(r),
            Op::Screen => self.on_screen(r),
            Op::Folder { project } => self.folder_picked(project, r),
            Op::Names { key } => self.on_names(key, r),
            Op::Run { sid, text } => {
                if let Err(e) = r {
                    self.words_home(&sid, text, vec![]);
                    self.toast = Some((e, self.now() + 6.0));
                }
            }
            Op::Aside => {
                if let Err(e) = r {
                    self.toast = Some((e, self.now() + 8.0));
                }
            }
            Op::Slash { text, sid } => self.on_slash(text, sid, r),
            Op::RoomCap { sid } => self.on_room_cap(&sid, r),
            Op::RoomSet => {
                self.room.due = true;
                if let Err(e) = r {
                    self.alert = Some(e);
                }
            }
            Op::Compacted { sid } => {
                self.room.due = true;
                if let Some(c) = self.convs.get_mut(&sid) {
                    // (how it went is told by the chat's own event; an order that never reached the model has none)
                    let told = !std::mem::take(&mut c.room);
                    if let (Err(e), false) = (r, told) {
                        c.notice("warn", None, format!("Older messages could not be summed up: {}", e));
                    }
                }
            }
            Op::Mode { on } => {
                self.mode_look = false;
                match r {
                    Ok(v) if v["ask"].is_array() => {
                        let l = v["ask"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
                        self.mode_ask = Some((on, l, str_of(&v, "seen").into()));
                    }
                    Ok(_) => {}
                    Err(e) => self.alert = Some(e),
                }
            }
            Op::Approval { req } => {
                self.busy_approvals.remove(&req);
                match r {
                    Err(e) if e == "no such approval" || e == crate::core::HELD => self.toast = Some(("This was answered already, on another device or by Stop.".into(), self.now() + 6.0)),
                    Err(e) => self.alert = Some(e),
                    Ok(_) => {}
                }
            }
            Op::NewSession { prompt, from } => {
                self.sending = false;
                match r {
                    Ok(v) => {
                        let id = str_of(&v, "id").to_string();
                        let mut c = Conv::default();
                        c.loaded = true;
                        if let Some(t) = v["said"].as_str() {
                            c.notice("warn", None, t.into());
                        }
                        self.convs.insert(id.clone(), c);
                        // (they went on to something else meanwhile: that stays open)
                        if self.cur == from {
                            if self.cur_session().is_some() {
                                self.go_to(Some(id.clone()));
                            } else {
                                // (what was written since goes along: it was meant for this chat)
                                #[cfg(feature = "voice")]
                                self.vc.said_in(&self.cur, &id);
                                self.cur = Some(id.clone());
                            }
                        }
                        self.made_session = true;
                        if v["view"].is_object() {
                            self.pick.views.insert(id.clone(), v["view"].clone());
                            self.pick.next = Default::default();
                            self.cat_load();
                        }
                        self.sync_search_scope();
                        if let Some((t, f)) = prompt {
                            self.send_prompt(id, t, f);
                        }
                    }
                    Err(e) => {
                        if let Some((t, f)) = prompt {
                            self.words_home(&from.unwrap_or_default(), t, f);
                        }
                        self.alert = Some(e);
                    }
                }
            }
            Op::Open { sid, hit, no } => {
                if no != self.open_no {
                    return;
                }
                crate::util::dlog(&format!("open result {} ok={}", sid, r.is_ok()));
                let held = if self.opening.as_deref() == Some(sid.as_str()) {
                    self.opening = None;
                    std::mem::take(&mut self.held)
                } else {
                    vec![]
                };
                match r {
                    Ok(v) => {
                        let mut c = Conv::default();
                        c.load_history(v["history"].as_array().map(|a| a.as_slice()).unwrap_or(&[]));
                        for a in v["approvals"].as_array().cloned().unwrap_or_default() {
                            c.add_approval(&a);
                        }
                        c.working = v["streaming"] == json!(true);
                        c.loaded = true;
                        // what the history does not have yet: events say by their number whether they are in it
                        c.seq = v["seq"].as_u64().unwrap_or(0);
                        c.waiting = Some(v["view"]["waiting"].clone()).filter(|w| w.is_object());
                        c.queue = v["view"]["queue"].clone();
                        c.room = v["view"]["summing"] == json!(true);
                        c.changed = v["view"]["changed"].as_array().cloned().unwrap_or_default();
                        self.back_may(&sid, v["view"]["undo"] == json!(true));
                        for ev in &held {
                            if ev["t"] != json!("approval") || !c.has_approval(str_of(ev, "reqId")) {
                                c.apply(ev);
                            }
                        }
                        self.convs.insert(sid.clone(), c);
                        if v["view"].is_object() {
                            self.pick.views.insert(sid.clone(), v["view"].clone());
                        }
                        if let Some((h, w)) = hit {
                            self.locate_hit(&h, w);
                        }
                    }
                    Err(e) => {
                        if self.shot.is_some() {
                            eprintln!("open failed: {}", e);
                        }
                        // (its page says it, with a button to try again)
                        self.unread.insert(sid, e);
                    }
                }
            }
            Op::Attach { n } => self.on_attach(n, r),
            Op::Picked => self.on_picked(r),
            Op::Job => self.on_job(r),
            Op::SvcLook { no } => self.svc_looked(no, r),
            Op::SvcKept { no } => self.svc_kept(no, r),
            Op::Kit => self.on_kit(r),
            Op::OwnFile => self.own_picked(r.ok().and_then(|v| v.as_str().map(String::from))),
            Op::Bring { took } => self.on_bring(took, r),
            Op::Max(did) => self.on_max(did, r),
            Op::Queue { sid, back } => match r {
                Ok(v) if back => {
                    let ids = v["files"].as_array().into_iter().flatten().map(|f| str_of(f, "id").to_string()).collect();
                    self.words_home(&sid, str_of(&v, "text").into(), ids);
                }
                Ok(_) => {}
                Err(e) => self.toast = Some((e, self.now() + 6.0)),
            },
            Op::Prompt { sid, text, files } => {
                if let Err(e) = r {
                    self.words_home(&sid, text, files);
                    if let Some(c) = self.convs.get_mut(&sid) {
                        c.apply(&json!({"t": "notice", "level": "error", "text": e}));
                    }
                }
            }
            Op::Search { seq } => {
                if seq != self.sr.seq {
                    return;
                }
                match r {
                    Ok(v) => {
                        self.sr.hits = v["hits"].as_array().cloned().unwrap_or_default();
                        self.sr.words = v["words"].as_array().map(|a| a.iter().map(|w| crate::search::lower_keep(w.as_str().unwrap_or(""))).collect()).unwrap_or_default();
                        self.sr.result = Some(v);
                        self.sr.msg = None;
                        self.sr.act = 0;
                    }
                    Err(e) => {
                        self.sr.result = None;
                        self.sr.hits.clear();
                        self.sr.msg = Some(format!("Search failed: {}", e));
                    }
                }
                self.sr.open = true;
                if std::mem::take(&mut self.sr.open_after) && !self.sr.hits.is_empty() {
                    self.open_hit(0, true);
                }
            }
            Op::ChainCard { dir } => {
                if self.chain_dir_checked.as_deref() == Some(dir.as_str()) {
                    self.chain_ok = r.ok();
                }
            }
            Op::ChainGet { id } => match r {
                Ok(v) => {
                    let v = newer_chain(self.chains.get(&id), v);
                    self.chains.insert(id, v);
                }
                Err(e) => self.alert = Some(e),
            },
            Op::ChainPlan { req, files, from } => {
                self.sending = false;
                match r {
                    Ok(v) => {
                        let id = str_of(&v, "id").to_string();
                        self.chains.insert(id.clone(), newer_chain(None, v["chain"].clone()));
                        self.words_done(&from, &req);
                        // (who has gone on to something else meanwhile stays there)
                        if self.cur == from {
                            self.go_to(Some(id.clone()));
                        } else {
                            let t = format!("The plan is ready: {}", crate::chain::chain_title(&v["chain"]));
                            (self.toast_good, self.toast) = (t.clone(), Some((t, self.now() + 8.0)));
                        }
                        self.chain_note = None;
                        let id2 = id.clone();
                        self.op(Op::ChainGet { id }, move |be| be.chain_full(&id2));
                    }
                    Err(e) => {
                        // (its words stand there still)
                        let here = self.cur == from;
                        self.words_home(&from.unwrap_or_default(), String::new(), files);
                        if here {
                            self.chain_note = Some(e);
                        } else {
                            self.toast = Some((format!("There is no plan: {}", e), self.now() + 8.0));
                        }
                    }
                }
            }
            Op::ChainCall { id } => {
                let u = self.chain_ui.entry(id.clone()).or_insert_with(|| ChainUi { gate: true, ..Default::default() });
                u.busy = false;
                let sent = u.sent.take();
                match r {
                    Ok(v) => {
                        if sent.as_ref() == Some(&u.extra) {
                            u.extra.clear();
                        }
                        u.msg = None;
                        if v["chain"].is_object() {
                            if let Some(rec) = self.chains.get_mut(&id) {
                                *rec = newer_chain(Some(rec), v["chain"].clone());
                            }
                        }
                        if v["applied"].is_object() {
                            if let Some(rec) = self.chains.get_mut(&id) {
                                rec["applied"] = v["applied"].clone();
                            }
                        }
                    }
                    Err(e) => u.msg = Some(e),
                }
            }
            Op::ChainStep { key } => {
                self.transcripts.insert(key, Some(r));
            }
            Op::ChainDiff { id } => {
                self.diffs.insert(id, Some(r));
            }
            Op::Proj(p) => self.on_proj_op(p, r),
            Op::Pick(p) => self.on_pick(p, r),
        }
    }

    // ---------------------------------------------------------------- actions
    pub fn select(&mut self, id: &str) {
        (self.flash, self.pj.spot) = (None, None);
        self.pages_away();
        if self.select_proj(id) {
            self.sync_search_scope();
            return;
        }
        self.go_to(Some(id.to_string()));
        self.sync_search_scope();
        if crate::chain::chain_id_ok(id) {
            if !self.chains.contains_key(id) {
                let i2 = id.to_string();
                self.op(Op::ChainGet { id: id.into() }, move |be| be.chain_full(&i2));
            }
            return;
        }
        if self.convs.contains_key(id) {
            // (the phone may have set it to something else since)
            self.view_load(id);
        } else if self.opening.as_deref() != Some(id) {
            self.open_now(id, None);
        }
        self.schedule_chain_check();
    }

    /// reads a chat; what happens in it meanwhile is held until it is here
    fn open_now(&mut self, id: &str, hit: Option<(Value, Vec<Vec<char>>)>) {
        self.unread.remove(id);
        self.opening = Some(id.into());
        self.unread.remove(id);
        self.held.clear();
        self.open_no += 1;
        let i2 = id.to_string();
        self.op(Op::Open { sid: id.into(), hit, no: self.open_no }, move |be| open_chat(be, &i2));
    }

    pub fn send_prompt(&mut self, sid: String, text: String, files: Vec<String>) {
        let (s2, t2, f2) = (sid.clone(), text.clone(), files.clone());
        self.op(Op::Prompt { sid, text, files }, move |be| be.person_send(&s2, &t2, &f2));
    }
    /// words that did not go out, in the box again (above what stands there; a command below it, or Enter would run it with those words)
    fn words_back(&mut self, text: String, files: Vec<String>) {
        let mut l = [text.as_str(), self.msg.trim()];
        if text.starts_with(['!', '/', '#']) {
            l.reverse();
        }
        self.msg = l.iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join("\n\n");
        self.att_back(files);
        self.focus_msg = true;
    }
    /// words for the message box: below what stands there, for somebody may be in the middle of a sentence. (First the place, then its words:
    /// `select` puts away what stands in the box)
    pub(super) fn words_add(&mut self, text: &str) {
        self.msg = below(&self.msg, text);
        self.focus_msg = true;
    }

    /// Send (or Steer): with no session open (or a chain open), a new session in the folder box first
    pub fn send(&mut self) {
        let text = self.msg.trim().to_string();
        // (a new chat that is being made holds back only what would go there too)
        if (text.is_empty() && self.att.chips.is_empty()) || self.sending && self.cur_session().is_none() || self.att_wait().is_some() {
            return;
        }
        if self.cur_sub().is_some() {
            self.toast = Some(("A sub-agent or dispatcher works only from its brief: send your message in the architect chat.".into(), self.now() + 6.0));
            return;
        }
        if self.slash() {
            // (another word than the last message: that is not being said anew any more. backui.rs)
            self.back_again_off();
            return;
        }
        #[cfg(feature = "voice")]
        self.voice_mark(&text);
        match self.cur_session() {
            Some(sid) => {
                // the owner's own command (shorts.rs)
                if let Some(cmd) = text.strip_prefix('!').filter(|c| !c.trim().is_empty() && !c.starts_with(['!', '?']) && self.att.chips.is_empty()) {
                    let (cmd, s) = (cmd.trim().to_string(), sid.clone());
                    self.back_again_off();
                    self.msg.clear();
                    self.op(Op::Run { sid, text }, move |be| be.short_run(&s, &cmd));
                    return;
                }
                // (the next message goes out now: the last answer is not read on)
                #[cfg(feature = "voice")]
                if !self.busy_here() {
                    self.voice_hush();
                }
                if self.send_again(&sid) {
                    return;
                }
                self.msg.clear();
                let files = self.att_out();
                self.send_prompt(sid, text, files);
            }
            None => {
                self.send_new();
            }
        }
    }

    /// an empty chat, made before anything is sent (tests; the owner's New chat makes one with the first message)
    pub fn new_session(&mut self) {
        if self.sending {
            return;
        }
        self.sending = true;
        let cwd = Some(self.folder.trim().to_string()).filter(|s| !s.is_empty());
        self.op(Op::NewSession { prompt: None, from: self.cur.clone() }, move |be| be.session_new(cwd.as_deref(), None));
    }

    pub fn stop(&mut self) {
        let Some(cur) = self.cur.clone() else { return };
        if self.cur_is_chain() {
            let c2 = cur.clone();
            self.op(Op::ChainCall { id: cur }, move |be| be.chain_stop(&c2));
            return;
        }
        if self.busy_here() {
            #[cfg(feature = "voice")]
            self.voice_hush();
            self.take_back(cur);
        }
    }

    /// a model works in the open chat, or its message waits for one
    pub(super) fn busy_here(&self) -> bool {
        self.conv().is_some_and(|c| c.working || c.waiting.as_ref().is_some_and(|w| w["failed"] != json!(true)))
    }
    /// Stop; a message that waits for its model comes back into the box
    pub(super) fn take_back(&mut self, sid: String) {
        self.pick.took = Some(sid.clone());
        self.op(Op::Nothing, move |be| be.session_abort(&sid));
    }

    pub(super) fn sync_search_scope(&mut self) {
        if self.sr.auto && self.sr.q.is_empty() {
            self.sr.session_scope = self.cur_session().is_some();
        }
    }

    /// folder for chain mode: the folder box, else the open session's folder, else the default workspace
    pub fn chain_folder(&self) -> String {
        if let Some(p) = self.aim().and_then(|p| self.proj(&p)) {
            return str_of(p, "folder").to_string();
        }
        // (the folder chosen for a new chat is out of sight while another chat is open)
        if !self.cur_is_chain() {
            if let Some(c) = self.cur_row().and_then(|r| r["cwd"].as_str()).filter(|s| !s.is_empty()) {
                return c.to_string();
            }
        }
        let f = self.folder.trim();
        if !f.is_empty() {
            return f.to_string();
        }
        self.workspace.clone()
    }
    pub fn schedule_chain_check(&mut self) {
        self.chain_due = Some(self.now() + 0.3);
    }

    pub(super) fn locate_hit(&mut self, hit: &Value, words: Vec<Vec<char>>) {
        let sid = str_of(hit, "sid").to_string();
        // (from a dot of the timeline: spot.rs)
        let spot = hit["n"].is_u64();
        let found = self.convs.get(&sid).and_then(|c| if spot { c.spot(hit) } else { c.locate(hit, &words) });
        match found {
            Some((uid, part)) => {
                self.flash = Some(Flash { sid, uid, part, words, until: self.now() + 4.0, scroll: true });
                self.ctx.request_repaint_after(std::time::Duration::from_millis(4100));
            }
            None if spot => self.toast = Some(("That place is not in this chat any more.".into(), self.now() + 6.0)),
            None => {
                self.toast = Some(("Opened the chat, but that text is not in the page (the conversation changed since it was saved).".into(), self.now() + 6.0));
                self.ctx.request_repaint_after(std::time::Duration::from_millis(6100));
            }
        }
    }

    /// a dot of the timeline: its chat, or its role's page, at the place where it happened
    pub(super) fn open_spot(&mut self, v: &Value) {
        let sid = str_of(v, "sid").to_string();
        if let Some(sub) = v["sub"].as_str() {
            // (its page reads the chat anew: the place is looked up when that is here)
            self.select(sub);
            self.pj.spot = Some((sub.to_string(), v.clone()));
            return;
        }
        if self.convs.contains_key(&sid) {
            self.select(&sid);
            self.locate_hit(v, vec![]);
        } else {
            self.flash = None;
            self.pages_away();
            self.go_to(Some(sid.clone()));
            self.sync_search_scope();
            self.open_now(&sid, Some((v.clone(), vec![])));
        }
        self.schedule_chain_check();
    }

    pub fn open_hit(&mut self, i: usize, close: bool) {
        let Some(hit) = self.sr.hits.get(i).cloned() else { return };
        self.sr.act = i;
        if close {
            self.sr.open = false;
            // (a page that lies over the chats goes; what was found stays)
            let sr = std::mem::take(&mut self.sr);
            self.pages_away();
            self.sr = sr;
        }
        let sid = str_of(&hit, "sid").to_string();
        let words = self.sr.words.clone();
        // (what lies over the chats would hide it; what was found stays)
        (self.pj.nodes.open, self.pj.upd.open, self.pj.res.open, self.pj.pages.chat) = (false, false, false, None);
        (self.desk.inbox, self.side_open) = (false, false);
        if self.cur.as_deref() != Some(sid.as_str()) {
            self.go_to(Some(sid.clone()));
            self.flash = None;
        }
        if self.convs.contains_key(&sid) {
            self.view_load(&sid);
            self.locate_hit(&hit, words);
        } else {
            self.open_now(&sid, Some((hit, words)));
        }
    }

    // ---------------------------------------------------------------- screenshot mode
    fn shot_tick(&mut self, ctx: &egui::Context) {
        let now = self.now();
        let first_id = self.sessions.iter().find(|s| s["kind"] != json!("chain") && s["archived"] != json!(true)).map(|s| str_of(s, "id").to_string());
        let mut open_first = false;
        {
            let Some(sh) = self.shot.as_mut() else { return };
            if sh.started == 0.0 {
                sh.started = now;
            }
            if now - sh.started > if sh.cfg.ask { 420.0 } else { 90.0 } {
                *sh.done.lock().unwrap() = Some(Err("timed out waiting for the UI".into()));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
            if sh.stage == 0 && self.hello {
                if sh.cfg.select_first && !sh.opened {
                    sh.opened = true;
                    open_first = first_id.is_some();
                }
                sh.stage = 1;
            }
        }
        if open_first {
            let id = first_id.clone().unwrap();
            self.select(&id);
        }
        if !self.shot_prompt_flow(ctx) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        let opening = self.opening.is_some();
        let Some(sh) = self.shot.as_mut() else { return };
        if sh.stage == 1 && !(sh.cfg.select_first && opening) {
            sh.stage = 2;
            sh.frames = 0;
        }
        if sh.stage == 2 {
            sh.frames += 1;
            if sh.frames > 4 {
                sh.stage = 3;
                let file = sh.cfg.file.clone();
                let done = sh.done.clone();
                let c2 = ctx.clone();
                crate::util::dlog("request_screenshot");
                ctx.request_screenshot(move |img| {
                    crate::util::dlog("screenshot callback");
                    *done.lock().unwrap() = Some(save_png(&file, &img));
                    c2.request_repaint();
                });
            }
        }
        if sh.stage == 3 && sh.done.lock().unwrap().is_some() {
            sh.stage = 4;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

impl App {
    /// returns true once the optional card/prompt steps of screenshot mode are finished
    fn shot_prompt_flow(&mut self, _ctx: &egui::Context) -> bool {
        let Some(sh) = self.shot.as_mut() else { return true };
        if sh.stage < 1 {
            return false;
        }
        let card = sh.cfg.card.clone();
        let prompt = sh.cfg.prompt.clone();
        let ask = sh.cfg.ask;
        // sub-steps kept in `frames` while stage == 1: 0 start card, 1 wait ready, 2 send, 3 wait result
        if sh.stage != 1 || (card.is_none() && prompt.is_none()) {
            return true;
        }
        match sh.frames {
            0 => {
                sh.frames = 1;
                if let Some(c) = card {
                    self.op(Op::Alert, move |be| be.start_model(&c));
                }
                false
            }
            1 => {
                if self.model["phase"] == json!("ready") || sh.cfg.card.is_none() {
                    sh.frames = 2;
                }
                false
            }
            2 => {
                sh.frames = 3;
                match prompt {
                    Some(t) if ask => {
                        self.pj.res.q = t;
                        self.research_ask();
                    }
                    Some(t) => {
                        self.msg = t;
                        self.send();
                    }
                    None => {}
                }
                false
            }
            _ => {
                let done = self.conv().map(|c| {
                    let approval = c.items.iter().any(|i| matches!(&i.kind, convo::Kind::Approval(a) if a.answer.is_none()));
                    let answered = !c.working && c.items.iter().any(|i| matches!(&i.kind, convo::Kind::Asst(p) if !p.is_empty()));
                    approval || answered
                });
                if done.unwrap_or(false) {
                    if let Some(sh) = self.shot.as_mut() {
                        sh.frames = 0;
                    }
                    true
                } else {
                    false
                }
            }
        }
    }
}

fn save_png(file: &PathBuf, img: &egui::ColorImage) -> Result<(), String> {
    let [w, h] = img.size();
    let mut data = Vec::with_capacity(w * h * 4);
    for p in img.pixels() {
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
    wr.write_image_data(&data).map_err(|e| e.to_string())?;
    Ok(())
}

/// how long the last picture took to work out, in microseconds (smoothtest.rs)
static LAST_US: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
struct Took(std::time::Instant);
impl Drop for Took {
    fn drop(&mut self) {
        LAST_US.store(self.0.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    }
}
impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.test_input(ctx, raw_input);
        self.wheel.away = self.large.is_some();
        self.wheel.input(ctx, raw_input);
    }

    /// while the window is minimized or covered nothing is drawn, and `ui` is not called. What came in is taken in here then: the title goes on counting, the
    /// taskbar button flashes, a notice goes out, and a click on one brings the window back
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.hidden = ctx.input(|i| i.viewport().visible()) == Some(false);
        if self.hidden {
            self.take_events();
            self.presence_tick(ctx);
            self.attention_hidden += self.attention as u32;
            self.flash(ctx);
            self.outside_tick(ctx);
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        (self.hidden, self.drawn_at) = (false, std::time::Instant::now());
        let _took = Took(std::time::Instant::now());
        self.connect_browser(&ui.ctx().clone());
        let ctx = ui.ctx().clone();
        uitest::clear_probes();
        ctx.input(|i| {
            let v = i.viewport();
            if v.minimized != Some(true) {
                let whole = v.maximized == Some(true);
                // (what it goes back to when it no longer fills the screen)
                let r = if whole { self.place.map(|p| p.0) } else { v.outer_rect.zip(v.inner_rect).map(|(o, i)| Rect::from_min_size(o.min, i.size())) };
                self.place = r.or(v.inner_rect).map(|r| (r, whole));
            }
        });
        self.take_events();
        self.wheel_show(&ctx);
        if std::mem::take(&mut self.look.put) {
            self.look_apply(&ctx);
        }
        while let Some((tag, r)) = self.op_buf.pop_front() {
            self.on_op(tag, r);
        }
        while let Ok((tag, r)) = self.op_rx.try_recv() {
            self.on_op(tag, r);
        }
        self.setup_auto();
        self.max_tick(&ctx);
        self.drawn = self.drawn.saturating_add(1);
        if self.drawn == 10 && !self.be.cfg.test_mode {
            crate::renew::is_up(&self.be.cfg);
        }
        if self.drawn < 10 {
            ctx.request_repaint();
        }
        if std::mem::take(&mut self.leave) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let now = self.now();
        // debounced jobs
        if let Some(d) = self.sr.due {
            if now >= d {
                self.sr.due = None;
                self.run_search();
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(d - now));
            }
        }
        if let Some(d) = self.chain_due {
            if now >= d {
                self.chain_due = None;
                let dir = self.chain_folder();
                self.chain_dir_checked = Some(dir.clone());
                let d2 = dir.clone();
                self.op(Op::ChainCard { dir }, move |be| Ok(be.chain_card(Some(d2.as_str()).filter(|s| !s.is_empty()))));
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(d - now));
            }
        }
        if self.cur_is_chain() {
            self.chain_wants_diff();
        }
        self.keys(&ctx);
        #[cfg(feature = "voice")]
        self.voice_tick(&ctx);

        // the desk (window and sidebar), and the work lying on it as one sheet
        let full = ui.max_rect();
        let narrow = full.width() < NARROW;
        self.look.desk(ui, full, if narrow { 8.0 } else { SIDE });
        if !narrow {
            self.side_open = false;
            egui::Panel::left("side")
                .exact_size(SIDE)
                .resizable(false)
                .show_separator_line(false)
                .frame(Frame::new().inner_margin(pad4(PAD, PAD, PAD, GAP)))
                .show(ui, |ui| self.sidebar(ui));
        }
        let sheet = ui.available_rect_before_wrap();
        let sheet = Rect::from_min_max(sheet.min + egui::vec2(if narrow { 8.0 } else { 0.0 }, 8.0), full.max - egui::vec2(8.0, 8.0));
        ui.painter().rect(sheet, BOX, BG(), Stroke::new(1.0, LINE()), egui::StrokeKind::Inside);
        let mut sheet_ui = ui.new_child(egui::UiBuilder::new().max_rect(sheet.shrink(1.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        {
            let ui = &mut sheet_ui;
            self.halves(ui, sheet);
        }

        if narrow {
            self.side_over(&ctx);
        }
        let here = self.here;
        self.room_over(&ctx, here);
        self.back_over(&ctx, here);
        self.place_over(&ctx, here);
        self.results_panel(&ctx);
        self.dialogs(&ctx);
        self.palette(&ctx);
        self.presence_tick(&ctx);
        self.team_keep(&ctx);
        // (what is new comes first; the tutorial asks after it)
        if !self.news_tick(&ctx) {
            self.tour_tick(&ctx);
        }
        if self.ut.is_some() {
            self.ut_tick(&ctx);
        }
        if self.lt.is_some() {
            self.lt_tick(&ctx);
        }
        if self.shot.is_some() {
            self.shot_tick(&ctx);
        }
        self.sign_in_tick(&ctx);
        self.flash(&ctx);
        // the owner may have told Windows to stop animations meanwhile
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true)))) {
            look_for_motion();
            ctx.all_styles_mut(|s| s.animation_time = pace());
        }
        self.outside_tick(&ctx);
        // "at work since" counts seconds; otherwise only "5 min ago" needs a refresh
        let busy = self.sessions.iter().any(|s| matches!(s["status"].as_str(), Some("working") | Some("queued")) || !s["run"].is_null());
        if busy {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(30));
        }
        // (no message box took them)
        if ctx.input_mut(|i| !std::mem::take(&mut i.raw.dropped_files).is_empty()) {
            self.toast = Some(("Open a chat first, then drop the files on it.".into(), self.now() + 6.0));
        }
        self.pointer = pointer::hand(&ctx);
        self.esc_own = egui::Popup::is_any_open(&ctx) || ctx.memory(|m| m.focused()).is_some_and(|f| f != egui::Id::new("msg-box"));
    }
}

impl App {
    fn take_events(&mut self) {
        while let Some(ev) = self.ev_buf.pop_front() {
            self.on_event(ev);
        }
        while let Ok(ev) = self.rx.try_recv() {
            self.on_event(ev);
        }
    }
    /// a role is waiting for the owner: flash the taskbar button (Windows) when Vabrik is not the window in front
    fn flash(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.attention) {
            let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
            if !focused {
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Critical));
            }
            // counted either way (the UI test checks the request is made; it runs with the window in front)
            self.attention_sent += 1;
        }
    }
    /// the half of the work area that is written in; the only one unless two things stand side by side (besideui.rs)
    pub(super) fn half(&mut self, ui: &mut egui::Ui, sheet: Rect) {
        self.here = sheet;
        egui::Panel::top("top").show_separator_line(false).frame(Frame::new().inner_margin(pad4(WIDE, WIDE, GAP, GAP))).show(ui, |ui| self.topbar(ui));
        // a short note, on whatever page: above what scrolls, since a long chat stands at its end
        // (it takes room, so what is below moves up when it goes: not while somebody aims at something there or presses it)
        let (now, aims) = (self.now(), ui.input(|i| i.pointer.any_down() || i.pointer.has_pointer() && i.pointer.time_since_last_movement() < 0.8));
        if let Some(t) = self.toast.as_mut().filter(|t| pointer::may_go(now, t.1, aims)) {
            t.1 = f64::MIN;
        }
        if let Some((t, till)) = self.toast.clone().filter(|t| t.1 != f64::MIN) {
            egui::Panel::top("toast").resizable(false).show_separator_line(false).frame(Frame::new().inner_margin(pad4(0.0, 0.0, HAIR, TIGHT))).show(ui, |ui| {
                centered_w(ui, COLUMN, |ui| notice(ui, if t == self.toast_good { "info" } else { "warn" }, None, &t, &[]));
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((till - now).clamp(0.05, 60.0)));
        }
        self.look.words(ui, COLUMN);
        if self.composer_shown() {
            let works = self.busy_here();
            self.look.glow(ui, if self.beside.is_some() { sheet.shrink(GAP) } else { sheet.shrink(1.0) }, works);
        }
        self.room_panel(ui);
        self.back_panel(ui);
        self.place_panel(ui);
        // no message box where a message can go nowhere: the Timeline (its own transport), My PCs, a sub-agent's page
        if self.composer_shown() {
            egui::Panel::bottom("composer").resizable(false).show_separator_line(false).frame(Frame::new().inner_margin(pad4(0.0, 0.0, TIGHT, PAD))).show(ui, |ui| self.composer(ui));
        }
        uitest::probe_at("page", ui.available_rect_before_wrap());
        egui::CentralPanel::default().frame(Frame::new()).show(ui, |ui| self.main_area(ui));
    }

    /// a narrow window: the sidebar slides in from the left over the page, which darkens; a press beside it sends it away
    fn side_over(&mut self, ctx: &egui::Context) {
        let t = ease(ctx, egui::Id::new("side-over"), self.side_open);
        if t <= 0.0 {
            return;
        }
        let scr = ctx.content_rect();
        egui::Area::new(egui::Id::new("side-area")).order(egui::Order::Middle).fade_in(false).interactable(self.side_open).constrain(false).fixed_pos(scr.min).show(ctx, |ui| {
            let r = pointer::ground(ui.allocate_rect(scr, egui::Sense::click()));
            ui.painter().rect_filled(scr, 0.0, dim((130.0 * t) as u8));
            let side = Rect::from_min_size(scr.min - egui::vec2((1.0 - t) * SIDE, 0.0), egui::vec2(SIDE, scr.height()));
            ui.painter().rect_filled(side, 0.0, DESK());
            // (a press on the sidebar itself is not one beside it)
            pointer::ground(ui.interact(side, egui::Id::new("side-ground"), egui::Sense::click()));
            uitest::hush(!self.side_open);
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(side.min + egui::vec2(12.0, 12.0), side.max - egui::vec2(12.0, 8.0))).layout(egui::Layout::top_down(egui::Align::Min)));
            self.sidebar(&mut u);
            uitest::hush(false);
            if r.clicked() {
                self.side_open = false;
            }
        });
    }

    /// Escape is meant for something else than the model at work: a field, a menu, a list over the box, a question. (They let go of it before
    /// anybody can ask them, so what counts is how it was in the last picture)
    pub(super) fn esc_other(&self) -> bool {
        self.esc_own || self.slash_own()
    }
    fn keys(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::N)) && self.alert.is_none() && self.confirm.is_none() {
            self.start_page();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::K)) && self.alert.is_none() && self.confirm.is_none() {
            self.palette_toggle();
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            self.sr.focus = true;
            self.sr.select_all = true;
            if !self.sr.q.is_empty() {
                self.sr.open = true;
            }
        }
        if self.alert.is_some() || self.confirm.is_some() || self.desk.pal.is_some() || self.large.is_some() || self.crash_shown {
            return;
        }
        self.way_keys(ctx);
        if self.beside.is_some() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F6)) {
            self.beside_other();
        }
        let search_focused = ctx.memory(|m| m.focused()) == Some(egui::Id::new("search-box"));
        // (a dialog, a question or a menu lies on top: it closes itself, and nothing behind it hears of this Esc)
        let on_top = ctx.memory(|m| m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx);
        if !search_focused && !on_top && self.renaming.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.sr.open {
                self.sr.open = false;
            } else if self.pick.open.is_some() {
                self.pick.open = None;
                self.focus_msg = true;
            } else if self.esc_other() || self.again_here() {
                // (it closes itself, or the box is only left)
            } else if self.side_open {
                self.side_open = false;
            } else if self.desk.inbox {
                self.desk.inbox = false;
            } else if self.set_at().is_some() || self.pj.upd.open {
                self.set_escape(ctx);
            } else if self.pj.res.open {
                self.pj.res.open = false;
            } else if self.panel_shut(ctx) {
            } else if self.pj.pages.chat.is_some() {
                self.pj.pages.chat = None;
            } else if self.pj.tab == projui::Tab::Board && self.cur_proj().is_some_and(|p| self.board_picked(&p).is_some()) {
                self.pj.board_sel = None;
            } else if self.composer_shown() && self.busy_here() && !self.cur_is_chain() {
                self.stop();
            }
        }
    }

    /// a panel that lies over the chat, in a window with no room beside it
    fn panel_shut(&mut self, ctx: &egui::Context) -> bool {
        let over = |n: &str| ctx.memory(|m| m.areas().visible_last_frame(&egui::LayerId::new(egui::Order::Middle, egui::Id::new(n))));
        if over("changes-over") {
            self.back_shut();
        } else if over("place-over") {
            self.folderp.open = false;
        } else if over("room-over") {
            self.room.open = false;
        } else {
            return false;
        }
        true
    }

    /// the same for every chat: a chat of its own mind keeps it only if it asks for more
    pub(super) fn set_free_all(&mut self, f: Freedom) {
        self.free_all = f;
        self.pick.next.free = self.pick.next.free.filter(|own| *own <= f);
        for v in self.pick.views.values_mut().filter(|v| Freedom::of(v).is_some_and(|own| own > f)) {
            f.put(v);
        }
        self.op(Op::Alert, move |be| Ok(be.freedom_everywhere(f)));
    }
    pub(super) fn set_guard(&mut self, on: bool) {
        self.guard_on = on;
        self.op(Op::Alert, move |be| Ok(be.set_settings(None, Some(on))));
    }
    pub(super) fn start_model(&mut self, id: &str) {
        self.model_busy = true;
        let id = id.to_string();
        self.op(Op::Alert, move |be| be.start_model(&id));
    }
    /// `seen`: the mark of what the owner was shown and said yes to
    pub(super) fn mode_press(&mut self, on: bool, seen: Option<String>) {
        self.mode_look = true;
        self.op(Op::Mode { on }, move |be| be.mode_set(on, seen.as_deref(), true));
    }
    pub(super) fn stop_model(&mut self) {
        self.model_busy = true;
        self.op(Op::Alert, |be| Ok(be.stop_model()));
    }

    /// the page that lies over the chats, of those that have a flag of their own
    pub(super) fn over_page(&mut self, ui: &mut egui::Ui) {
        if !self.pj.upd.open {
            self.nodes_page(ui)
        } else if self.screen.open {
            self.screen_page(ui)
        } else if self.weaves.open {
            self.weaves_page(ui)
        } else if self.plug.open {
            self.plug_page(ui)
        } else if self.connect.open {
            self.connect_page(ui)
        } else if self.hooks.open {
            self.hooks_page(ui)
        } else if self.timed.open {
            self.timed_page(ui)
        } else if self.notes.open {
            self.notes_page(ui)
        } else if self.max.open {
            self.max_page(ui)
        } else if self.pj.bring.open {
            self.bring_page(ui)
        } else if self.pj.own.open {
            self.own_page(ui)
        } else if self.pj.svc.open {
            self.svc_page(ui)
        } else if self.pj.setup.open {
            self.setup_page(ui)
        }
    }
    fn main_area(&mut self, ui: &mut egui::Ui) {
        self.set_typing(ui.ctx());
        if self.desk.inbox {
            egui::ScrollArea::vertical().id_salt("inbox-scroll").auto_shrink([false, false]).show(ui, |ui| {
                centered(ui, |ui| self.inbox_page(ui));
            });
            return;
        }
        // Settings, and the pages below it (settingsui.rs)
        if let Some(at) = self.set_at() {
            self.settings_frame(ui, at);
            return;
        }
        // Weaves and Schedules
        if self.pj.upd.open {
            egui::ScrollArea::vertical().id_salt("updates-scroll").auto_shrink([false, false]).show(ui, |ui| centered(ui, |ui| self.over_page(ui)));
            return;
        }
        // the Research page (researchui.rs)
        if self.pj.res.open {
            egui::ScrollArea::vertical().id_salt("research-scroll").auto_shrink([false, false]).show(ui, |ui| {
                centered(ui, |ui| self.research_page(ui));
            });
            return;
        }
        // a page that a chat without a project made, read over that chat (pagesui.rs)
        if self.pj.pages.chat.is_some() {
            let mut there = false;
            egui::ScrollArea::vertical().id_salt("chat-page-scroll").auto_shrink([false, false]).show(ui, |ui| {
                centered_w(ui, COLUMN, |ui| there = self.chat_page_view(ui));
            });
            if there {
                return;
            }
            self.pj.pages.chat = None;
        }
        if self.cur_is_chain() {
            let id = self.cur.clone().unwrap();
            egui::ScrollArea::vertical().id_salt(("chain-scroll", &id)).auto_shrink([false, false]).show(ui, |ui| {
                centered(ui, |ui| self.chain_view(ui, &id));
            });
            return;
        }
        if let Some(pid) = self.cur_proj() {
            // the board has six columns to show
            let w = if matches!(self.pj.tab, projui::Tab::Board | projui::Tab::Home) { 1360.0 } else if self.timeline_shown() { f32::INFINITY } else { 960.0 };
            self.project_note(ui, &pid);
            centered_w(ui, w, |ui| {
                self.project_head(ui, &pid);
                self.pause_strip(ui, &pid);
                self.kit_strip(ui, true);
            });
            if self.pj.tab == projui::Tab::Board && self.board_split(ui, &pid) {
                return;
            }
            if self.timeline_shown() {
                // the timeline has the whole area below the tabs
                let r = ui.available_rect_before_wrap();
                let r = Rect::from_min_max(Pos2::new(r.left() + 16.0, r.top() + 2.0), Pos2::new(r.right() - 16.0, r.bottom() - 12.0));
                if r.width() > 200.0 && r.height() > 160.0 {
                    self.timeline_view(ui, &pid, r);
                }
            } else {
                // every page keeps its own place
                egui::ScrollArea::vertical().id_salt(("proj-scroll", &pid, self.pj.tab as u8)).auto_shrink([false, false]).show(ui, |ui| {
                    centered_w(ui, w, |ui| self.project_page(ui, &pid));
                });
            }
            return;
        }
        if let Some(sub) = self.cur_sub() {
            // while it runs the page follows the transcript (its approval cards come at the end)
            let live = self.find_sub(&sub).is_some_and(|(_, s)| matches!(s["status"].as_str(), Some("working") | Some("waiting") | Some("queued")));
            if let Some(pid) = self.find_sub(&sub).map(|x| x.0).filter(|p| self.paused(p)) {
                centered_w(ui, COLUMN, |ui| self.pause_strip(ui, &pid));
            }
            egui::ScrollArea::vertical().id_salt(("sub-scroll", &sub, live)).stick_to_bottom(live).auto_shrink([false, false]).show(ui, |ui| {
                centered_w(ui, COLUMN, |ui| vabrik_phone::follow::end(ui, &sub, |ui| self.sub_view(ui, &sub)));
            });
            return;
        }
        let Some(sid) = self.cur.clone() else {
            self.welcome(ui);
            return;
        };
        let screen_h = ui.ctx().content_rect().height();
        let now = self.now();
        if self.flash.as_ref().map(|f| now > f.until).unwrap_or(false) {
            self.flash = None;
        }
        let (mut actions, mut again) = (vec![], false);
        let opening = self.opening.is_some();
        // owner's trust settings (notes.rs): an always-verify orchestrator, and replies resting on one unverified source
        let row = self.sessions.iter().find(|r| r["id"] == json!(sid)).cloned().unwrap_or(json!({}));
        let orch_unverified = row["orchVerify"].as_str().map(|k| self.pj.catalogue.iter().find(|m| format!("{}/{}", str_of(m, "provider"), str_of(m, "id")) == k).map(|m| str_of(m, "label").to_string()).unwrap_or(k.to_string()));
        let flags: Vec<(String, String)> = row["flags"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|f| (str_of(f, "call").to_string(), format!("The only answer to \"{}\" came from {} ({}), which you marked always verify. No other model checked it.", str_of(f, "question"), str_of(f, "modelLabel"), str_of(f, "role"))))
                    .collect()
            })
            .unwrap_or_default();
        // the architect's sub-agents that wait for the owner's approval (their cards are on their own pages)
        if let Some(pid) = row["project"].as_str().filter(|p| self.paused(p)) {
            centered_w(ui, COLUMN, |ui| self.pause_strip(ui, pid));
        }
        let waits = App::row_waiting(&row);
        let mut go_sub: Option<String> = None;
        if !waits.is_empty() {
            let r = Frame::new().inner_margin(pad4(0.0, 0.0, HAIR, TIGHT)).show(ui, |ui| centered_w(ui, COLUMN, |ui| {
                Frame::new().fill(alpha(WAIT(), 0.10)).corner_radius(BOX).inner_margin(pad(PAD, GAP)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.label(RichText::new(if waits.len() == 1 { "Waiting for you".to_string() } else { format!("{} waiting for you", waits.len()) }).font(din(13.5)).color(WAIT()));
                        for (i, w) in waits.iter().enumerate() {
                            let what = if w.what.is_empty() { String::new() } else { format!(" {}", w.what.chars().take(60).collect::<String>()) };
                            let b = button(ui, true, &format!("{} wants to {}{}", w.role, w.tool, what));
                            uitest::probe(&format!("archwait:{}", i), &b);
                            if b.clicked() {
                                go_sub = Some(w.sub.clone());
                            }
                        }
                    });
                });
            }));
            uitest::probe("archwait", &r.response);
        }
        if let Some(s) = go_sub {
            self.select(&s);
            return;
        }
        self.team_last(ui.ctx(), &sid);
        // spoken messages (voice chat) carry a small mark
        #[cfg(feature = "voice")]
        let spoken: Option<HashSet<String>> = Some(self.voice_spoken(&sid));
        #[cfg(not(feature = "voice"))]
        let spoken: Option<HashSet<String>> = None;
        egui::ScrollArea::vertical().id_salt(("convo", &sid)).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
            centered_w(ui, COLUMN, |ui| vabrik_phone::follow::end(ui, &sid, |ui| {
                ui.add_space(WIDE);
                match self.convs.get(&sid) {
                    None => {
                        if let Some(e) = self.unread.get(&sid) {
                            notice(ui, "error", None, e, &[]);
                            ui.add_space(TIGHT);
                            let b = button(ui, true, "Try again");
                            uitest::probe("chat:again", &b);
                            again = b.clicked();
                        } else if opening {
                            muted(ui, "Opening the chat...", 13.0);
                        }
                    }
                    Some(conv) => {
                        let flash = self.flash.as_mut().filter(|f| f.sid == sid);
                        let home = self.be.cfg.workspace.clone();
                        let state = self.be.cfg.state_dir.clone();
                        let mut rc = convo::Rc { sid: &sid, home: &home, state: &state, flash, actions: vec![], back: !conv.working && conv.waiting.is_none(), nocode: self.sessions.iter().any(|r| str_of(r, "id") == sid && r["nocode"] == json!(true)), busy_approvals: &self.busy_approvals, screen_h, now, orch_unverified: orch_unverified.clone(), flags: flags.clone(), spoken: spoken.as_ref() };
                        convo::render(ui, conv, &mut rc);
                        actions = rc.actions;
                    }
                }
                ui.add_space(WIDE);
            }));
        });
        for a in actions {
            self.answer_card(&sid, a);
        }
        // (or its reading was pushed aside by that of the chat beside it)
        if again || self.opening.is_none() && !self.convs.contains_key(&sid) && !self.unread.contains_key(&sid) && self.cur_row().is_some() {
            self.open_now(&sid, None);
        }
    }

    /// ... is looked for when the owner comes back to this window, and so are the others that were opened before it
    fn sign_wait(&mut self, p: &'static str) {
        self.signing.retain(|x| x.0 != p);
        self.signing.push((p, self.now(), false));
    }
    /// "Sign in" was pressed: open the maker's program. When the owner comes back to this window, ask it again
    /// the maker's own sign-in program, in a window of its own
    fn sign_open(&mut self, p: &'static str) {
        match crate::signin::open(&self.be.cfg, p) {
            Ok(s) => {
                self.sign_wait(p);
                (self.signed, self.alert) = (s, None);
            }
            Err(e) => self.alert = Some(e),
        }
    }
    /// the owner pressed the button of a maker: sign in, or get the program first
    fn sign_pressed(&mut self, ctx: &egui::Context, p: &'static str) {
        use crate::signin::Get;
        if crate::signin::here(&self.be.cfg, p) {
            self.getting = None;
            return self.sign_open(p);
        }
        if p == "gemini" {
            match crate::signin::get_google(&self.be.cfg) {
                Ok(g) => {
                    self.signed = match g {
                        Get::Run(f, a) => format!("{} {}", f.display(), a),
                        Get::Page(u) => {
                            ctx.open_url(egui::OpenUrl::new_tab(u));
                            u.into()
                        }
                    };
                    // (looked for again when the owner comes back to this window)
                    self.sign_wait(p);
                    self.alert = None;
                }
                Err(e) => self.alert = Some(e),
            }
            return;
        }
        if p == "devin" {
            ctx.open_url(egui::OpenUrl::new_tab(crate::devin::PAGE));
            self.sign_wait(p);
            (self.signed, self.alert) = (crate::devin::PAGE.into(), None);
            return;
        }
        if self.getting.as_ref().is_some_and(|g| g.err.is_none()) {
            return;
        }
        // (every account works with the same program)
        let p = crate::accounts::of_key(p).map_or(p, |_| "claude");
        self.getting = Some(Getting { prov: p, run: false, err: None });
        let what = format!("Getting {}", crate::projects::provider_name(p));
        self.op(Op::Proj(projui::POp::Getting), move |be| be.updates_run(&["install", p], false, false, &what).map(|_| Value::Null));
    }
    fn sign_in_tick(&mut self, ctx: &egui::Context) {
        let now = self.now();
        let asked = sign_in_asked(ctx);
        if let Some(p) = asked {
            self.sign_pressed(ctx, crate::accounts::asked_key(p, &self.be.accounts().first));
        }
        // the program that was missing has come: on to its sign-in, without another press
        let mut step = (String::new(), None);
        if let Some(p) = self.getting.as_ref().filter(|g| g.run && g.err.is_none()).map(|g| g.prov) {
            let job = self.be.updates_job();
            if !job.is_null() {
                step = (str_of(&job, "text").to_string(), job["pct"].as_u64());
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            } else if crate::signin::here(&self.be.cfg, p) {
                self.getting = None;
                self.sign_open(p);
                self.sign_check(p);
            } else if let Some(g) = self.getting.as_mut() {
                g.err = Some(self.be.updates_error().unwrap_or_else(|| "It could not be put on this PC.".into()));
            }
        }
        if asked.is_some() || self.getting.is_some() || now - self.ways_at > 1.0 || self.ways_at < 0.0 {
            self.ways_at = now;
            let g = self.getting.as_ref();
            ways_set(ctx, Ways {
                missing: crate::projects::CLOUD_PROVIDERS.iter().copied().filter(|p| !crate::signin::here(&self.be.cfg, p)).collect(),
                getting: g.filter(|g| g.err.is_none()).map(|g| (g.prov, step.0, step.1)),
                failed: g.and_then(|g| g.err.clone().map(|e| (g.prov, e))),
            });
        }
        self.signing.retain(|x| now - x.1 <= 1800.0);
        if !ctx.input(|i| i.viewport().focused).unwrap_or(true) {
            self.signing.iter_mut().for_each(|x| x.2 = true);
        } else if !self.pj.claude_checking && let Some(x) = self.signing.iter_mut().find(|x| x.2) {
            // (one after the other: the next one with the answer of this one)
            x.2 = false;
            let p = x.0;
            self.sign_check(p);
        }
    }
    pub(super) fn sign_check(&mut self, p: &'static str) {
        self.pj.claude_checking = true;
        self.op(Op::Proj(projui::POp::ClaudeCheck), move |be| {
            let mut v = be.maker_signed(p);
            v["asked"] = json!(p);
            Ok(v)
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        if self.alert.is_none() {
            self.proj_dialog(ctx);
            self.reassign_dialog(ctx);
            self.back_dialog(ctx);
            self.cloud_dialog(ctx);
            self.keys_card(ctx);
            self.rename_dialog(ctx);
        }
        if let Some(text) = self.alert.clone() {
            let r = egui::Modal::new(egui::Id::new("alert")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.add(egui::Label::new(RichText::new(&text).color(TEXT())).wrap());
                ui.add_space(GAP);
                let way = crate::signin::of(&text);
                let no = ui
                    .horizontal(|ui| {
                        if let Some(p) = way {
                            sign_in(ui, p);
                        }
                        if way.is_some() { button(ui, true, "Not now") } else { primary(ui, true, "OK") }.clicked()
                    })
                    .inner;
                if let Some(p) = way {
                    sign_line(ui, p);
                }
                no
            });
            if r.inner || r.should_close() {
                self.alert = None;
            }
        }
        if let Some(a) = self.large.clone() {
            let at = self.large_with.iter().position(|f| str_of(f, "path") == str_of(&a, "path"));
            let (shut, show, go) = attachui::large(ctx, &a, at.map(|n| (n, self.large_with.len())));
            if let Some(f) = at.and_then(|n| n.checked_add_signed(go)).filter(|_| go != 0 && !shut).and_then(|n| self.large_with.get(n)) {
                self.large = Some(f.clone());
            }
            if show {
                let (id, sid) = (str_of(&a, "id").to_string(), str_of(&a, "sid").to_string());
                // (one that a model made is a card of its chat, not a file that was attached)
                self.op(Op::Alert, move |be| if sid.is_empty() { be.attach_reveal(&id) } else { be.made_open(&sid, &id, true) });
            }
            if shut {
                (self.large, self.large_with) = (None, vec![]);
            }
        }
        if self.crash_shown {
            let r = egui::Modal::new(egui::Id::new("crash")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_width(520.0f32.min(ui.ctx().content_rect().width() - 80.0));
                self.crash_box(ui);
                ui.add_space(PAD);
                let b = button(ui, true, "Close");
                uitest::probe("crash:close", &b);
                b.clicked()
            });
            if r.inner || r.should_close() || self.model["phase"] != json!("crashed") {
                self.crash_shown = false;
            }
        }
        if let Some((on, l, seen)) = self.mode_ask.clone() {
            let mut choice = None;
            let r = egui::Modal::new(egui::Id::unique("confirm-mode")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_max_width(420.0);
                let t = if l.is_empty() { "Something is running on this PC that this stops." } else { "This stops what is running on this PC now:" };
                ui.add(egui::Label::new(RichText::new(t).color(TEXT())).wrap());
                for x in &l {
                    ui.add(egui::Label::new(RichText::new(x).font(bold(14.0)).color(TEXT())).wrap());
                }
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    let yb = danger(ui, true, if on { "Stop it and turn on" } else { "Stop it and turn off" });
                    uitest::probe("mode:yes", &yb);
                    if yb.clicked() {
                        choice = Some(true);
                    }
                    let nb = button(ui, true, "Leave it");
                    uitest::probe("mode:no", &nb);
                    if nb.clicked() {
                        choice = Some(false);
                    }
                });
            });
            if r.should_close() && choice.is_none() {
                choice = Some(false);
            }
            if let Some(yes) = choice {
                self.mode_ask = None;
                if yes {
                    self.mode_press(on, Some(seen));
                }
            }
            return;
        }
        if let Some(Confirm::SwapModel { id }) = &self.confirm {
            let id = id.clone();
            let from = self.active_card().map(|c| str_of(c, "label").to_string()).unwrap_or("A model".into());
            let mut choice = None;
            let r = egui::Modal::new(egui::Id::new("confirm-swap")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_max_width(420.0);
                ui.add(egui::Label::new(RichText::new(format!("{} is writing at the moment. Two models on this PC do not fit, so changing now stops it.", from)).color(TEXT())).wrap());
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    let yb = danger(ui, true, "Stop it and change");
                    uitest::probe("confirm:yes", &yb);
                    if yb.clicked() {
                        choice = Some(true);
                    }
                    if button(ui, true, "Let it finish").clicked() {
                        choice = Some(false);
                    }
                });
            });
            if r.should_close() && choice.is_none() {
                choice = Some(false);
            }
            if let Some(yes) = choice {
                self.confirm = None;
                if yes {
                    self.swap_model(&id);
                }
            }
            return;
        }
        let Some(c) = &self.confirm else { return };
        if let Confirm::LetIn { pid, text, mark, yes, again } = c {
            let (pid, text, mark, again) = (pid.clone(), text.clone(), mark.clone(), again.clone());
            let (head, more) = text.split_once("\n\n").unwrap_or((&text, ""));
            let mut choice = None;
            let r = egui::Modal::new(egui::Id::new("confirm-let")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.add(egui::Label::new(RichText::new(head).font(bold(16.0)).color(TEXT())).wrap());
                ui.add_space(TIGHT);
                ui.add(egui::Label::new(RichText::new(more).color(TEXT())).wrap());
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    let yb = primary(ui, true, if yes.is_empty() { "Let it in" } else { yes });
                    uitest::probe("confirm:let", &yb);
                    if yb.clicked() {
                        choice = Some(true);
                    }
                    let nb = button(ui, true, "Cancel");
                    uitest::probe("confirm:letnot", &nb);
                    if nb.clicked() {
                        choice = Some(false);
                    }
                });
            });
            if r.should_close() && choice.is_none() {
                choice = Some(false);
            }
            if let Some(yes) = choice {
                self.confirm = None;
                match again {
                    again if yes => self.let_do(&pid, again, Some(mark)),
                    projui::LetAgain::Chat { sid, .. } => self.view_load(&sid),
                    projui::LetAgain::Roles { .. } => self.team_not(&pid),
                    projui::LetAgain::Next { .. } => (self.pick.next.model, self.pick.next.thinking) = (None, None),
                    _ => {}
                }
            }
            return;
        }
        if let Confirm::Sure { text, yes, what } = c {
            let (text, yes, what) = (text.clone(), yes.clone(), what.clone());
            let (head, more) = text.split_once("\n\n").unwrap_or((&text, ""));
            let mut choice = None;
            let r = egui::Modal::new(egui::Id::new("confirm-sure")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.add(egui::Label::new(RichText::new(head).font(bold(16.0)).color(TEXT())).wrap());
                ui.add_space(TIGHT);
                ui.add(egui::Label::new(RichText::new(more).color(TEXT())).wrap());
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    let yb = danger(ui, true, &yes);
                    uitest::probe("confirm:sure", &yb);
                    if yb.clicked() {
                        choice = Some(true);
                    }
                    if button(ui, true, "Cancel").clicked() {
                        choice = Some(false);
                    }
                });
            });
            if r.should_close() && choice.is_none() {
                choice = Some(false);
            }
            if let Some(yes) = choice {
                self.confirm = None;
                if yes {
                    self.sure_do(what);
                }
            }
            return;
        }
        if let Confirm::OpenRunnable { pid, path, text } = c {
            let (pid, path, text) = (pid.clone(), path.clone(), text.clone());
            let mut choice = None;
            let r = egui::Modal::new(egui::Id::new("confirm-run")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_max_width(460.0);
                ui.add(egui::Label::new(RichText::new(&text).color(TEXT())).wrap());
                muted(ui, "Your policy allows Open for files that run, one confirmation at a time (Permissions, More options).", 11.5);
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    let yb = danger(ui, true, "Run it");
                    uitest::probe("confirm:run", &yb);
                    if yb.clicked() {
                        choice = Some(true);
                    }
                    if button(ui, true, "Cancel").clicked() {
                        choice = Some(false);
                    }
                });
            });
            if r.should_close() && choice.is_none() {
                choice = Some(false);
            }
            if let Some(yes) = choice {
                self.confirm = None;
                if yes {
                    self.op(Op::Proj(projui::POp::Note { pid: pid.clone() }), move |be| be.project_file_open_as(&pid, &path, true));
                }
            }
            return;
        }
        let mut goes = None;
        let (text, id, chain, over) = match c {
            Confirm::DeleteProject { pid, text, mark } => {
                goes = Some(mark.clone());
                (text.clone(), pid.clone(), false, false)
            }
            Confirm::DeleteSession { id, title } => (format!("Delete \"{}\"? This cannot be undone.", title), id.clone(), false, false),
            Confirm::DeleteChain { id, title } => (
                format!("Discard the chain \"{}\"? Its record and plan are removed (a running chain is stopped). The work copy on disk and your folder are not touched.", title),
                id.clone(),
                true,
                false,
            ),
            Confirm::OverrideApply { sub, model, no } => (
                if no.is_empty() {
                    format!("Apply without a review? You marked {} always verify and no other model has reviewed this work. The override is recorded on the sub-agent, and the change is copied into your folder.", model)
                } else {
                    format!("Apply it all the same? The {} looked at this work of {} and rejected it. The override is recorded on the sub-agent, and the change is copied into your folder.", no, model)
                },
                sub.clone(),
                false,
                true,
            ),
            Confirm::OpenRunnable { .. } | Confirm::SwapModel { .. } | Confirm::LetIn { .. } | Confirm::Sure { .. } => return,
        };
        if over {
            let mut choice = None;
            let r = egui::Modal::new(egui::Id::new("confirm-override")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
                ui.set_max_width(440.0);
                ui.add(egui::Label::new(RichText::new(&text).color(TEXT())).wrap());
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    let yb = danger(ui, true, "Override and apply");
                    uitest::probe("confirm:yes", &yb);
                    if yb.clicked() {
                        choice = Some(true);
                    }
                    if button(ui, true, "Cancel").clicked() {
                        choice = Some(false);
                    }
                });
            });
            if r.should_close() && choice.is_none() {
                choice = Some(false);
            }
            if let Some(yes) = choice {
                self.confirm = None;
                if yes {
                    self.pj.busy.insert(id.clone());
                    let s2 = id.clone();
                    self.op(Op::Proj(projui::POp::SubAct { sub: id }), move |be| be.sub_override_apply(&s2));
                }
            }
            return;
        }
        let mut choice = None;
        let r = egui::Modal::new(egui::Id::new("confirm")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
            ui.set_max_width(if goes.is_some() { 460.0 } else { 420.0 });
            ui.add(egui::Label::new(RichText::new(&text).color(TEXT())).wrap());
            ui.add_space(GAP);
            ui.horizontal(|ui| {
                let yb = danger(ui, true, if chain { "Discard" } else { "Delete" });
                uitest::probe("confirm:yes", &yb);
                if yb.clicked() {
                    choice = Some(true);
                }
                if button(ui, true, "Cancel").clicked() {
                    choice = Some(false);
                }
            });
        });
        if r.should_close() && choice.is_none() {
            choice = Some(false);
        }
        if let Some(yes) = choice {
            self.confirm = None;
            if let Some(mark) = goes {
                if yes {
                    self.project_gone(&id, mark);
                }
                return;
            }
            if yes {
                self.chat_gone(&id);
                self.convs.remove(&id);
                if chain {
                    self.chains.remove(&id);
                    self.op(Op::Alert, move |be| be.chain_delete(&id));
                } else {
                    self.op(Op::Alert, move |be| be.session_delete(&id, true));
                }
            }
        }
    }
}

pub fn dialog_frame() -> Frame {
    Frame::new()
        .fill(BG2())
        .stroke(Stroke::new(1.0, MENU_HOVER()))
        .corner_radius(SHEET)
        .inner_margin(pad(APART, APART))
        .shadow(egui::epaint::Shadow { offset: [0, 16], blur: 48, spread: 0, color: dim(150) })
}

/// a maker's program on its way to this PC
struct Getting {
    prov: &'static str,
    /// the updater has begun
    run: bool,
    err: Option<String>,
}

/// the sidebar's width, and the window width under which it is away until it is asked for
pub const SIDE: f32 = 284.0;
pub const NARROW: f32 = 760.0;
/// how wide a conversation and the message box are at most
pub const COLUMN: f32 = 780.0;
/// a chat's history and what it is set to
fn open_chat(be: &std::sync::Arc<crate::core::Shared>, id: &str) -> Result<Value, String> {
    let mut v = be.session_open(id, None)?;
    v["view"] = be.chat_view(id).unwrap_or_default();
    Ok(v)
}
/// said once by the window that opens after max mode was left
const BACK: &str = "Everything is as it was before max mode.";
/// how wide a page of its own is (For you, Research, Updates, My PCs)
pub const PAGE: f32 = 880.0;
impl App {
    pub(super) fn composer_shown(&self) -> bool {
        !self.desk.inbox && !self.pj.nodes.open && !self.pj.upd.open && !self.pj.res.open && !self.timeline_shown() && self.cur_sub().is_none()
    }

    /// a new chat: the palette's picture, the question, what waits for the owner with its buttons, and the last chats. The message box under it has
    /// the cursor already
    fn welcome(&mut self, ui: &mut egui::Ui) {
        let (h, tall) = (ui.available_height(), ui.ctx().content_rect().height());
        // (a small window has room for one whole card; the others are behind the line under it)
        let two = if tall < 620.0 { 1 } else { 2 };
        let mut first: Vec<String> = self.desk.cards.iter().take(two).map(|c| c.a.req_id.clone()).collect();
        // (a card that was too tall for this window when it was drawn whole: the line that leads to all of them stands there instead)
        let least = |first: &[String]| ui.data(|d| d.get_temp::<f32>(egui::Id::new(("start-around", false, first, self.waiting_count() > first.len())))).unwrap_or(0.0) + self.look.banner_h(20.0) + TIGHT;
        if tall < 620.0 && !first.is_empty() && least(&first) > h {
            first.clear();
        }
        let asking: Vec<String> = self.desk.cards.iter().filter(|c| first.contains(&c.a.req_id)).map(|c| c.sid.clone()).collect();
        let more = self.waiting_count().saturating_sub(first.len());
        let asked = |r: &&Value| r["archived"] != json!(true) && r["research"] != json!(true) && !asking.iter().any(|a| a == str_of(r, "id"));
        let most = self.sessions.iter().filter(asked).count().min(if tall < 620.0 || !first.is_empty() { 3 } else { 4 });
        // nothing is cut and nothing has to be scrolled: fewer chats first, then a smaller picture, and where a card needs the
        // room too, the question goes. The picture stays. (What stands around them is measured as it was drawn last)
        let row = homeui::ROW + TIGHT;
        let around = |ask: bool| egui::Id::new(("start-around", ask, &first, more > 0));
        let guess = |ask: bool| if ask { 84.0 } else { 24.0 } + 190.0 * first.len() as f32 + if more > 0 { homeui::ROW + WIDE } else { 0.0 };
        let mut plan = (48.0, false, 0);
        for (pic, ask) in [(148.0, true), (88.0, true), (48.0, true), (48.0, false)] {
            if pic > 88.0 && (tall < 620.0 || !first.is_empty()) {
                continue;
            }
            let free = h - GAP - self.look.banner_h(pic) - ui.data(|d| d.get_temp::<f32>(around(ask))).unwrap_or(guess(ask));
            let n = ((free / row).floor().max(0.0) as usize).min(most);
            // (the last way out in a small window: the card is whole, and the picture takes what is left)
            plan = (if ask { pic } else { (pic + free.min(0.0)).floor().max(20.0) }, ask, n);
            if free >= 0.0 && (n >= most.min(1) || pic == 48.0) {
                break;
            }
        }
        let (pic, ask, n) = plan;
        let mut start = 0.0;
        let out = egui::ScrollArea::vertical().id_salt("start-scroll").auto_shrink([false, false]).show(ui, |ui| {
            centered_w(ui, COLUMN, |ui| {
                // uneven: a share of the height that is free
                let free = h - self.look.banner_h(pic) - n as f32 * row - ui.data(|d| d.get_temp::<f32>(around(ask))).unwrap_or(guess(ask));
                let share = if first.is_empty() { free * 0.4 } else { free * 0.2 };
                ui.add_space(share.max(TIGHT));
                start = ui.cursor().top();
                ui.vertical_centered(|ui| {
                    self.look.banner(ui, pic);
                    if ask {
                        ui.add_space(WIDE);
                        ui.label(RichText::new("What are we working on?").font(display(28.0)).color(TEXT()));
                    }
                });
                ui.add_space(if ask { WIDE } else { TIGHT });
                if !first.is_empty() {
                    self.cards_here(ui, |_, c| first.contains(&c.a.req_id));
                }
                if more > 0 {
                    let t = if first.is_empty() { plural(more, "thing") } else { format!("{} more {}", more, if more == 1 { "thing" } else { "things" }) };
                    let r = homeui::item(ui, "welcome:more", (ic::FLAG, WAIT()), &format!("{} for you to look at", t), "", ("", MUTED()), false);
                    if r.clicked() {
                        self.open_inbox();
                    }
                    ui.add_space(GAP);
                }
                // pick up where you left off (a chat whose card stands here is not named again)
                let last: Vec<(String, String, String)> = self.sessions.iter().filter(asked).take(n).map(|r| (str_of(r, "id").to_string(), str_of(r, "title").to_string(), crate::util::ago(r["updated"].as_u64().unwrap_or(0)))).collect();
                let mut go = None;
                ui.spacing_mut().item_spacing.y = TIGHT;
                for (id, title, when) in &last {
                    if homeui::item(ui, &format!("welcome:{}", id), (ic::CHAT, MUTED()), title, "", (when, MUTED()), false).clicked() {
                        go = Some(id.clone());
                    }
                }
                if self.pj.projects.is_empty() && self.hello {
                    ui.add_space(GAP);
                    ui.vertical_centered(|ui| {
                        muted(ui, "Just write below. For bigger work, give a folder a team of models:", 13.5);
                        ui.add_space(TIGHT);
                        let b = button(ui, true, "New project");
                        uitest::probe("welcome:project", &b);
                        if b.clicked() {
                            self.open_dialog(false);
                        }
                        // (somebody new here often has chats in another program)
                        if self.sessions.is_empty() {
                            ui.add_space(GAP);
                            muted(ui, "Chats you had in Claude Code, Codex, OpenCode or Pi can go on here:", 13.5);
                            ui.add_space(TIGHT);
                            let b = button(ui, true, "Bring chats over");
                            uitest::probe("welcome:bring", &b);
                            if b.clicked() {
                                self.bring_open();
                            }
                        }
                    });
                }
                let used = ui.min_rect().bottom() - start;
                ui.data_mut(|d| d.insert_temp(around(ask), used - self.look.banner_h(pic) - last.len() as f32 * row));
                if let Some(id) = go {
                    self.select(&id);
                    self.focus_msg = true;
                }
            });
        });
        self.start_over = out.content_size.y - out.inner_rect.height();
        uitest::probe("start:room", &ui.interact(out.inner_rect, ui.id().with("start-room"), egui::Sense::hover()));
    }

    /// a project's Timeline tab is open
    pub(super) fn timeline_shown(&self) -> bool {
        self.pj.tab == projui::Tab::Timeline && self.cur_proj().is_some() && !self.desk.inbox && !self.pj.nodes.open && !self.pj.upd.open && !self.pj.res.open
    }
}

pub fn centered(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    centered_w(ui, PAGE, add)
}
pub fn centered_w(ui: &mut egui::Ui, max: f32, add: impl FnOnce(&mut egui::Ui)) {
    let avail = ui.available_width();
    let w = (avail - 2.0 * WIDE).clamp(100.0, max);
    let pad = ((avail - w) / 2.0).max(WIDE);
    ui.horizontal(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width((avail - 2.0 * pad).max(100.0));
            add(ui);
        });
    });
}
