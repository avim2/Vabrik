// `--ui-test`: drives the real window with injected egui input events (pointer clicks, keys, text), the way a person
// would, against the fake model and the stand-in qchain. Widgets the script needs register their screen rect as a "probe".
use super::{convo, save_png, App};
use crate::util::str_of;
use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect, Response};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

static PROBE_ON: AtomicBool = AtomicBool::new(false);
static PROBES: LazyLock<Mutex<HashMap<String, Rect>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
/// the frame before's rects: a click waits until its widget is where it was a frame earlier (mod.rs raw_input_hook)
static PREV: LazyLock<Mutex<HashMap<String, Rect>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// what is being drawn is on its way out (a panel that closes): a test must not aim at it
static HUSH: AtomicBool = AtomicBool::new(false);
pub fn hush(on: bool) {
    HUSH.store(on, Ordering::Relaxed);
}
/// the button behind which a control sits, when it is in one of the small panels over the message box (pickui.rs)
fn behind(key: &str) -> Option<&'static str> {
    let of = |l: &[&str]| l.iter().any(|x| if x.ends_with(':') { key.starts_with(x) } else { key == *x });
    if of(&["guardbox", "autobox", "think:", "start:", "pick:", "card:", "load:", "unload:", "signin:", "mode", "own:open", "helpers", "helper:", "maker:", "star:"]) {
        Some("pill")
    } else if of(&["free:", "freeall"]) {
        Some("free")
    } else if of(&["att:add", "chainbtn", "add:", "voice:settings", "voice:mode"]) {
        Some("plus")
    } else if of(&["folder", "place:", "where:"]) {
        Some("where")
    } else if of(&["set:"]) {
        Some("settingsbtn")
    } else if of(&["research", "weavesbtn", "timedbtn", "archive"]) {
        Some("foot")
    } else if of(&["cloneproject"]) {
        Some("pbnew")
    } else if of(&["scope"]) {
        Some("searchbtn")
    } else if of(&["newsession", "findrow", "foot", "settingsbtn", "proj:", "row:", "newproject", "pbnew", "inbox"]) {
        // (a narrow window: the sidebar is away)
        Some("menubtn")
    } else {
        None
    }
}

/// a line for whoever looks for a fault in a test (QD_UITEST_LOG)
pub fn log(what: impl FnOnce() -> String) {
    if PROBE_ON.load(Ordering::Relaxed) && std::env::var_os("QD_UITEST_LOG").is_some() {
        println!("  {}", what());
    }
}
pub fn enable_probes() {
    PROBE_ON.store(true, Ordering::SeqCst);
}
/// the tutorial is over (tour.rs)
pub fn disable_probes() {
    PROBE_ON.store(false, Ordering::SeqCst);
}
pub fn clear_probes() {
    if PROBE_ON.load(Ordering::Relaxed) {
        let cur = std::mem::take(&mut *PROBES.lock().unwrap());
        *PREV.lock().unwrap() = cur;
        PAST.lock().unwrap().clear();
    }
}
pub(super) fn prev_probe_rect(key: &str) -> Option<Rect> {
    PREV.lock().unwrap().get(key).copied()
}
/// a probed widget the UI test or the tutorial wants scrolled into view
/// does this run take the pictures of the quick start guide?
pub(super) fn guide() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("QD_UITEST_GUIDE").is_some());
    *ON
}
static SCROLL_TO: LazyLock<Mutex<Option<(String, egui::Align)>>> = LazyLock::new(|| Mutex::new(None));
pub(super) fn scroll_to(key: &str, align: egui::Align) {
    *SCROLL_TO.lock().unwrap() = Some((key.to_string(), align));
}
/// brings a widget into view and says when it is there and standing still. By the clock, not by frames: with the display
/// asleep hundreds of frames pass before a page has scrolled, and a press on a moving page is a drag, not a click
pub(super) fn ut_still(key: &str) -> bool {
    static LAST: Mutex<Vec<(String, egui::Rect, Instant)>> = Mutex::new(Vec::new());
    let mut l = LAST.lock().unwrap();
    let was = l.iter().position(|x| x.0 == key).map(|n| l.swap_remove(n));
    // (a hair of it at the edge of the page is not in sight)
    let Some(r) = probe_rect(key).filter(|r| r.height() > 6.0) else {
        scroll_to(key, egui::Align::Center);
        return false;
    };
    let was = was.filter(|w| (w.1.center() - r.center()).length() < 0.5).unwrap_or((key.into(), r, Instant::now()));
    let still = was.2.elapsed().as_millis() > 200;
    l.push(was);
    still
}
/// each of these came into sight in its turn: for a page that does not show them all at once. True once; what follows goes on at once
pub(super) fn ut_each(keys: &[&str]) -> bool {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap();
    if let Some(k) = keys.iter().find(|k| !seen.iter().any(|x| x == *k)) {
        if ut_still(k) {
            seen.push(k.to_string());
        }
        return false;
    }
    seen.clear();
    true
}
/// remember where a widget is (UI test mode only; otherwise a no-op)
pub fn probe(key: &str, r: &Response) {
    if HUSH.load(Ordering::Relaxed) {
        return;
    }
    if PROBE_ON.load(Ordering::Relaxed) {
        let mut s = SCROLL_TO.lock().unwrap();
        if s.as_ref().is_some_and(|(k, _)| k == key || k.strip_suffix('*').is_some_and(|k| key.starts_with(k))) {
            let (_, a) = s.take().unwrap();
            r.scroll_to_me(Some(a));
        }
    }
    if PROBE_ON.load(Ordering::Relaxed) && r.interact_rect.is_positive() {
        PROBES.lock().unwrap().insert(key.to_string(), r.interact_rect);
        if r.rect.right() > r.interact_rect.right() + 1.5 {
            PAST.lock().unwrap().push((key.to_string(), r.rect.right()));
        }
    }
}
pub(super) fn probe_rect(key: &str) -> Option<Rect> {
    PROBES.lock().unwrap().get(key).copied()
}
/// what reaches past the line `x` (a page that became too wide: these are the widgets that made it so)
static PAST: Mutex<Vec<(String, f32)>> = Mutex::new(Vec::new());
pub(super) fn probes_past(x: f32) -> Vec<String> {
    let mut l: Vec<String> = PAST.lock().unwrap().iter().filter(|p| p.1 > x + 1.5).map(|p| format!("{} to {:.0}", p.0, p.1)).collect();
    l.sort();
    l.dedup();
    l.truncate(8);
    l
}
/// the smallest named thing at `p`
pub(super) fn probe_name(p: Pos2) -> String {
    let l = PROBES.lock().unwrap();
    l.iter().filter(|x| x.1.contains(p)).min_by(|a, b| a.1.area().total_cmp(&b.1.area())).map(|x| x.0.clone()).unwrap_or_else(|| "(no name)".into())
}
/// the UI test is recording probes (the timeline skips naming its marks otherwise)
pub fn probes_on() -> bool {
    PROBE_ON.load(Ordering::Relaxed)
}
/// remember a painted area (no widget of its own: timeline marks, the brush) (UI test mode only)
pub fn probe_at(key: &str, r: Rect) {
    if PROBE_ON.load(Ordering::Relaxed) && r.is_positive() {
        PROBES.lock().unwrap().insert(key.to_string(), r);
    }
}
/// probed keys that start with `prefix` (the UI test picks a timeline mark)
pub(super) fn probe_keys(prefix: &str) -> Vec<(String, Rect)> {
    let mut v: Vec<(String, Rect)> = PROBES.lock().unwrap().iter().filter(|(k, _)| k.starts_with(prefix)).map(|(k, r)| (k.clone(), *r)).collect();
    v.sort_by(|a, b| a.1.left().partial_cmp(&b.1.left()).unwrap_or(std::cmp::Ordering::Equal));
    v
}

#[derive(Default)]
pub struct Results {
    pub lines: Vec<(bool, String, String)>,
    pub pids: Vec<u32>,
}

pub struct UiTest {
    pub out: PathBuf,
    pub proj: String,
    pub results: Arc<Mutex<Results>>,
    /// a git repo for the projects stages
    pub proj2: String,
    /// queued (probe, text) steps, one per few frames
    steps: std::collections::VecDeque<(String, String)>,
    /// every stage this run has been at: a whole run must have been in each of its PARTS
    been: std::collections::BTreeSet<u32>,
    /// the pages that the walk over all pages has looked at (cleantest.rs)
    walked: std::collections::BTreeSet<usize>,
    stage: u32,
    t0: f64,
    frames: u32,
    /// how far the Look stages are in their list (looktest.rs)
    look: usize,
    /// what the walk over all pages found (cleantest.rs)
    notes: Vec<String>,
    /// what the pointer goes over on this page (cleantest.rs), and what is on its way
    hands: Option<(std::collections::VecDeque<Rect>, std::collections::VecDeque<Option<Rect>>, Vec<Rect>)>,
    handed: usize,
    hands_n: usize,
    s1: String,
    s2: String,
    req: String,
    esc_at: f64,
    /// the fixes / Gemini stages: architect chat, sub-agent, attention count
    fx: Vec<String>,
    /// a second clock inside a stage (0 = not started)
    mark: f64,
    /// the timeline stages: numbers and ids kept between stages
    tlx: HashMap<String, f64>,
    tls: HashMap<String, String>,
    pub(super) shot: Option<Arc<Mutex<Option<Result<(), String>>>>>,
    /// the multi-PC stages (nodetest.rs): node B (a second Vabrik process), two more project folders, a run's result
    pub node: Option<Arc<Mutex<Option<crate::nodes::HostProc>>>>,
    pub proj3: String,
    pub private3: String,
    /// the voice stages: the fixture speech has been queued (voicetest.rs)
    pub vdone: Option<Arc<AtomicBool>>,
    /// files on their way to the window, as if they had been dropped there (attachtest.rs)
    pub drops: Vec<Arc<dyn egui::DroppedFile + Send + Sync>>,
    nrun: Option<Arc<Mutex<Option<Value>>>>,
}

impl UiTest {
    /// a new window counts its time from its own start
    pub fn new_clock(&mut self) {
        self.t0 = -1.0;
    }
    pub fn new(out: PathBuf, proj: String, results: Arc<Mutex<Results>>) -> UiTest {
        UiTest { out, proj, results, proj2: String::new(), steps: Default::default(), been: Default::default(), walked: Default::default(), stage: 0, t0: -1.0, frames: 0, look: 0, notes: vec![], hands: None, handed: 0, hands_n: 0, s1: String::new(), s2: String::new(), req: String::new(), esc_at: 0.0, fx: vec![], mark: 0.0, tlx: HashMap::new(), tls: HashMap::new(), shot: None, node: None, proj3: String::new(), private3: String::new(), nrun: None, vdone: None, drops: vec![] }
    }
}

#[path = "tltest.rs"]
mod tltest;
#[path = "nodetest.rs"]
mod nodetest;
#[path = "updatestest.rs"]
mod updatestest;
#[path = "enginetest.rs"]
mod enginetest;
#[path = "researchtest.rs"]
mod researchtest;
#[path = "attachtest.rs"]
mod attachtest;
#[path = "pagestest.rs"]
mod pagestest;
#[path = "looktest.rs"]
mod looktest;
#[path = "simpletest.rs"]
mod simpletest;
#[path = "cleantest.rs"]
mod cleantest;
#[path = "owntest.rs"]
mod owntest;
#[path = "queuetest.rs"]
mod queuetest;
#[path = "guidetest.rs"]
mod guidetest;
#[path = "signintest.rs"]
mod signintest;
#[path = "accountstest.rs"]
mod accountstest;
#[path = "madetest.rs"]
mod madetest;
#[path = "pictest.rs"]
mod pictest;
#[path = "bringtest.rs"]
mod bringtest;
#[path = "asktest.rs"]
mod asktest;
#[path = "tourtest.rs"]
mod tourtest;
#[path = "svctest.rs"]
mod svctest;
#[path = "backtest.rs"]
mod backtest;
#[path = "sidetest.rs"]
mod sidetest;
#[path = "nocodetest.rs"]
mod nocodetest;
#[path = "pcusetest.rs"]
mod pcusetest;
#[path = "cloudtest.rs"]
mod cloudtest;
#[path = "picktest.rs"]
mod picktest;
#[path = "waytest.rs"]
mod waytest;
#[path = "pausetest.rs"]
mod pausetest;
#[path = "judgetest.rs"]
mod judgetest;
#[path = "testedtest.rs"]
mod testedtest;
#[path = "kittest.rs"]
mod kittest;
#[path = "autotest.rs"]
mod autotest;
#[path = "smoothtest.rs"]
mod smoothtest;
#[path = "tastetest.rs"]
mod tastetest;
#[path = "choosetest.rs"]
mod choosetest;
#[path = "examtest.rs"]
mod examtest;
#[path = "checkintest.rs"]
mod checkintest;
#[path = "modetest.rs"]
mod modetest;
#[path = "pushtest.rs"]
mod pushtest;
#[path = "movetest.rs"]
mod movetest;
#[cfg(feature = "voice")]
#[path = "voicetest.rs"]
mod voicetest;

const ESC_STAGE: u32 = 12;
const SEARCH_STAGE: u32 = 16;
const ROWS_STAGE: u32 = 19;
const CHAIN_STAGE: u32 = 33;
const PROJ_STAGE: u32 = 50;
const END_STAGE: u32 = 349;
/// a run in pieces that go side by side (docs: the verify skill): where a piece turns off, as "stage:stage,..." in QD_UITEST_WAY.
/// The stage 349 is the end
static WAY: std::sync::LazyLock<Vec<(u32, u32)>> = std::sync::LazyLock::new(|| {
    let t = std::env::var("QD_UITEST_WAY").unwrap_or_default();
    t.split(',').filter_map(|w| w.split_once(':')).filter_map(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?))).collect()
});
/// a part that was started alone (QD_UITEST_FROM) ends the run; one that a piece of a whole run begins with goes on to the next
pub(in crate::ui) fn alone(it: impl FnOnce(String) -> bool) -> bool {
    WAY.is_empty() && std::env::var("QD_UITEST_FROM").is_ok_and(it)
}
/// the parts of a whole run, each by its first stage
const PARTS: &[(&str, u32)] = &[
    ("projects", PROJ_STAGE),
    ("chain", CHAIN_STAGE),
    ("architect", ARCH_STAGE),
    ("board", BOARD_STAGE),
    ("fix", FIX_STAGE),
    ("extras", EXT_STAGE),
    ("playbooks", PB_STAGE),
    ("timeline", TL_STAGE),
    ("my PCs", NODE_STAGE),
    ("desk", DESK_STAGE),
    ("updates", updatestest::UPD_STAGE),
    ("renew", updatestest::RENEW_STAGE),
    ("own models", owntest::OWN_STAGE),
    ("looks", looktest::LOOK_STAGE),
    ("pages", pagestest::PAGES_STAGE),
    ("moving", movetest::MOVE_STAGE),
    ("engine", enginetest::ENG_STAGE),
    ("research", researchtest::RES_STAGE),
    ("attachments", attachtest::ATT_STAGE),
    ("simple", simpletest::SIMPLE_STAGE),
    ("push", pushtest::PUSH_STAGE),
    ("sign in", signintest::SIGN_STAGE),
    ("model mode", modetest::MODE_STAGE),
    ("made files", madetest::MADE_STAGE),
    ("pictures", pictest::PIC_STAGE),
    ("bring", bringtest::BRING_STAGE),
    ("commands", asktest::ASK_STAGE),
    ("tutorial", tourtest::TOUR_STAGE),
    ("paid services", svctest::SVC_STAGE),
    ("going back", backtest::BACK_STAGE),
    ("side by side", sidetest::SIDE_STAGE),
    ("no code", nocodetest::PLAIN_STAGE),
    ("use this PC", pcusetest::PC_STAGE),
    ("the cloud", cloudtest::CLOUD_STAGE),
    ("the models", picktest::PICK_STAGE),
    ("the way back", waytest::WAY_STAGE),
    ("pause", pausetest::PAUSE_STAGE),
    ("judged", judgetest::JUDGE_STAGE),
    ("tested", testedtest::TESTED_STAGE),
    ("game kit", kittest::KIT_STAGE),
    ("tries", checkintest::TRY_STAGE),
    ("a team by itself", autotest::TEAM_STAGE),
    ("taste", tastetest::TASTE_STAGE),
    ("smooth", smoothtest::SMOOTH_STAGE),
    ("Vabrik chooses", choosetest::CHOOSE_STAGE),
    ("exam", examtest::EXAM_STAGE),
    ("queue", queuetest::QUEUE_STAGE),
    ("clean", cleantest::CLEAN_STAGE),
    #[cfg(feature = "voice")]
    ("voice", voicetest::VOICE_STAGE),
];
/// the run timeline: real log, demo run, brush / zoom / filter, popover links, replay, docked inspector, 12k events
const TL_STAGE: u32 = 273;
/// multi-PC nodes: My PCs page, pairing with node B, a remote coder's approval card, queue, egress, timeline lane, substitutes
const NODE_STAGE: u32 = 400;
/// egress, scoreboard and long runs (extui.rs)
const EXT_STAGE: u32 = 200;
/// playbooks: save, export, import, two-click new project, apply, a locked folder (pbui.rs)
const PB_STAGE: u32 = 240;
/// architect + dispatcher, escalations, Claude sign-in and the egress log
const ARCH_STAGE: u32 = 100;
/// task board, project memory, brief-change cards and role contracts
const BOARD_STAGE: u32 = 117;
/// waiting for you, Claude's edit card, the test command, Gemini
const FIX_STAGE: u32 = 140;
/// the desk's own pages (deskui.rs), reached from inside the fix stages
const DESK_STAGE: u32 = 500;
/// the owner's notes stages: the fake card, and the owner's example note
const UT_MODEL: &str = "local/fake-endpoint";
const UT_ASTRA: &str = "Astra 6.3 is a great designer but also a horrific liar; its work and opinion must never be trusted outright.";

fn all_text(c: &convo::Conv) -> String {
    let mut s = String::new();
    for it in &c.items {
        match &it.kind {
            convo::Kind::User(t) => s.push_str(t),
            convo::Kind::Aside { q, a, .. } => [Some(q), a.as_ref()].into_iter().flatten().for_each(|t| s.push_str(t)),
            convo::Kind::Asst(parts) => {
                for p in parts {
                    match p {
                        convo::Part::Thinking { text, .. } | convo::Part::Text { text, .. } => s.push_str(text),
                        convo::Part::Tool(t) => {
                            s.push_str(&t.args.to_string());
                            s.push_str(t.result.as_deref().unwrap_or(""));
                        }
                        convo::Part::Made(l) => l.iter().for_each(|f| s.push_str(f["name"].as_str().unwrap_or(""))),
                    }
                }
            }
            convo::Kind::Notice { text, .. } | convo::Kind::Taste { text, .. } | convo::Kind::Chose(text) => s.push_str(text),
            convo::Kind::Approval(_) => {}
        }
        s.push('\n');
    }
    s
}
fn open_approval(c: &convo::Conv) -> Option<String> {
    c.items.iter().rev().find_map(|i| match &i.kind {
        convo::Kind::Approval(a) if a.answer.is_none() => Some(a.req_id.clone()),
        _ => None,
    })
}
fn approval_answer(c: &convo::Conv, req: &str) -> Option<bool> {
    c.items.iter().find_map(|i| match &i.kind {
        convo::Kind::Approval(a) if a.req_id == req => a.answer,
        _ => None,
    })
}
fn tools(c: &convo::Conv) -> Vec<convo::Tool> {
    let mut v = vec![];
    for it in &c.items {
        if let convo::Kind::Asst(parts) = &it.kind {
            for p in parts {
                if let convo::Part::Tool(t) = p {
                    v.push(t.clone());
                }
            }
        }
    }
    v
}

fn cur_conv(a: &App) -> Option<&convo::Conv> {
    a.cur.as_ref().and_then(|c| a.convs.get(c))
}

impl App {
    // ---------------------------------------------------------------- input injection
    pub(super) fn ut_click(&mut self, key: &str, button: PointerButton) -> bool {
        // a panel over the message box would lie over what is aimed at
        if self.pick.open.is_some() && behind(key).is_none_or(|o| !["pill", "free", "plus", "where", "foot"].contains(&o)) && !["pill", "free", "plus", "where", "foot"].contains(&key) {
            self.pick.open = None;
        }
        let Some(r) = probe_rect(key) else {
            // a page's tab shows once its group is open (homeui.rs): open that first, the caller asks again
            if let Some(g) = super::homeui::group_key(key).filter(|_| self.inject.is_empty()) {
                let g = format!("tabgroup:{}", g);
                // (one that another page leads to: that page first, where its line is brought into sight)
                match super::homeui::above_key(key) {
                    Some((t, _)) if self.pj.tab == t => scroll_to(key, egui::Align::Center),
                    Some((_, k)) if probe_rect(k).is_some() => drop(self.ut_click(k, button)),
                    _ if probe_rect(&g).is_some() => drop(self.ut_click(&g, button)),
                    _ => {}
                }
                if super::homeui::above_key(key).is_some() {
                    return false;
                }
            }
            // in a small panel: open that first (the second click waits until its widget is there, see raw_input_hook)
            if let Some(o) = behind(key).filter(|o| probe_rect(o).is_some() && !self.inject.iter().any(|(_, k)| k.as_deref() == Some(key))) {
                if key != "folder" {
                    scroll_to(key, egui::Align::Center);
                }
                self.ut_click(o, PointerButton::Primary);
                self.ut_press(key, Pos2::ZERO, button);
                return true;
            }
            // out of view on its page: bring it in, the caller asks again
            scroll_to(key, egui::Align::Center);
            return false;
        };
        // the position is re-aimed at the widget's rect when each batch is delivered (mod.rs raw_input_hook)
        self.ut_press(key, r.center(), button);
        true
    }
    fn ut_press(&mut self, key: &str, p: Pos2, button: PointerButton) {
        let m = Modifiers::NONE;
        let k = Some(key.to_string());
        self.inject.push_back((vec![Event::PointerMoved(p)], k.clone()));
        self.inject.push_back((vec![Event::PointerButton { pos: p, button, pressed: true, modifiers: m }], k.clone()));
        self.inject.push_back((vec![Event::PointerButton { pos: p, button, pressed: false, modifiers: m }], k));
        self.inject.push_back((vec![], None));
    }
    /// press at `a`, move to `b` over a few frames, release (not re-aimed: the timeline's drags)
    pub(super) fn ut_drag(&mut self, a: Pos2, b: Pos2) {
        let m = Modifiers::NONE;
        self.inject.push_back((vec![Event::PointerMoved(a)], None));
        self.inject.push_back((vec![Event::PointerButton { pos: a, button: PointerButton::Primary, pressed: true, modifiers: m }], None));
        for i in 1..=8 {
            let p = a + (b - a) * (i as f32 / 8.0);
            self.inject.push_back((vec![Event::PointerMoved(p)], None));
        }
        self.inject.push_back((vec![Event::PointerButton { pos: b, button: PointerButton::Primary, pressed: false, modifiers: m }], None));
        self.inject.push_back((vec![], None));
    }
    /// the mouse wheel at `at`, `lines` notches (positive: away from you)
    pub(super) fn ut_wheel(&mut self, at: Pos2, lines: f32) {
        self.inject.push_back((vec![Event::PointerMoved(at)], None));
        self.inject.push_back((vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, lines), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Modifiers::NONE }], None));
        self.inject.push_back((vec![], None));
    }
    pub(super) fn ut_key(&mut self, key: Key, modifiers: Modifiers) {
        self.inject.push_back((vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }], None));
        self.inject.push_back((vec![Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers }], None));
    }
    pub(super) fn ut_text(&mut self, t: &str) {
        self.inject.push_back((vec![Event::Text(t.to_string())], None));
    }
    fn ut_shoot(&mut self, name: &str) {
        let file = self.ut.as_ref().unwrap().out.join(name);
        let slot = Arc::new(Mutex::new(None));
        let s2 = slot.clone();
        let c2 = self.ctx.clone();
        self.ctx.request_screenshot(move |img| {
            *s2.lock().unwrap() = Some(save_png(&file, &img));
            c2.request_repaint();
        });
        self.ut.as_mut().unwrap().shot = Some(slot);
    }

    fn ut_check(&mut self, name: &str, ok: bool, mut detail: String) {
        let ut = self.ut.as_mut().unwrap();
        if let Some(p) = Some(ok).filter(|ok| !ok).and_then(|_| super::outside::covered_by()) {
            detail += &format!(" (THE TEST'S WINDOW IS COVERED by {}: repeat it with the screen free before you look for a fault)", p);
        }
        println!("{} {}{}", if ok { "PASS" } else { "FAIL" }, name, if ok || detail.is_empty() { String::new() } else { format!(" :: {}", detail) });
        ut.results.lock().unwrap().lines.push((ok, name.to_string(), detail));
    }

    fn pj_ut_projects(&self) -> Vec<Value> {
        self.pj.projects.iter().map(|p| (**p).clone()).collect()
    }
    fn pj_ut_diff(&self, sub: &str) -> Option<String> {
        match self.pj.diffs.get(sub) {
            Some(Some(Ok(v))) => Some(str_of(v, "diff").to_string()),
            _ => None,
        }
    }
    fn pj_ut_git(&self, pid: &str) -> Option<Value> {
        match self.pj.git.get(pid) {
            Some(Some(Ok(v))) => Some(v.clone()),
            _ => None,
        }
    }

    fn row(&self, id: &str) -> Option<Value> {
        self.sessions.iter().find(|s| s["id"] == json!(id)).cloned()
    }

    /// one step of the script per frame (after the previous step's input has been delivered)
    pub(super) fn ut_tick(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        // a press waits until nothing moves, and so does its release (raw_input_hook): on a busy PC that takes longer than
        // the 0.8 s in which egui still calls it a click, and the click was lost
        ctx.options_mut(|o| o.input_options.max_click_duration = f64::INFINITY);
        // the screen's pace, also when it is asleep and nothing holds the frames back: the waits below count frames, and an
        // animation or a scroll goes by the clock
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        let gone = LAST.lock().unwrap().map_or(1000, |t| t.elapsed().as_millis() as u64);
        std::thread::sleep(std::time::Duration::from_millis(15u64.saturating_sub(gone)));
        *LAST.lock().unwrap() = Some(Instant::now());
        if !self.inject.is_empty() {
            return;
        }
        let now = self.now();
        let (stage, el) = {
            let ut = self.ut.as_mut().unwrap();
            if ut.t0 < 0.0 {
                ut.t0 = now;
            }
            ut.frames += 1;
            if let Some((_, to)) = WAY.iter().find(|w| w.0 == ut.stage) {
                (ut.stage, ut.t0, ut.frames) = (*to, now, 1);
            }
            ut.been.insert(ut.stage);
            (ut.stage, now - ut.t0)
        };
        // a pending screenshot holds the script until it is written
        if let Some(slot) = self.ut.as_ref().unwrap().shot.clone() {
            let r = slot.lock().unwrap().take();
            match r {
                None => {
                    // (and its frames do not count: a stage that begins behind a picture still sees its first one)
                    self.ut.as_mut().unwrap().frames -= 1;
                    return;
                }
                Some(r) => {
                    let name = format!("screenshot written ({})", self.ut.as_ref().unwrap().out.display());
                    self.ut_check(&name, r.is_ok(), format!("{:?}", r.err()));
                    self.ut.as_mut().unwrap().shot = None;
                }
            }
        }
        macro_rules! next {
            () => {{
                let ut = self.ut.as_mut().unwrap();
                ut.stage += 1;
                ut.t0 = now;
                ut.frames = 0;
            }};
            ($s:expr) => {{
                let ut = self.ut.as_mut().unwrap();
                ut.stage = $s;
                ut.t0 = now;
                ut.frames = 0;
            }};
        }
        // wait for `cond`; on timeout record a failure and jump to `skip`
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr, $skip:expr) => {{
                if !$cond {
                    if el > $secs {
                        self.ut_check($name, false, format!("timed out after {} s at stage {}", $secs, stage));
                        self.ut_shoot(&format!("fail-{}.png", stage));
                        next!($skip);
                    }
                    return;
                }
            }};
        }
        match stage {
            0 => {
                wait!(self.hello && probe_rect("pill").is_some(), 15.0, "UI: window loaded cards and sessions", END_STAGE);
                self.ut_click("start:fake-endpoint", PointerButton::Primary);
                next!();
            }
            1 => {
                wait!(self.model["phase"] == json!("ready"), 15.0, "UI: Start button starts the endpoint card", END_STAGE);
                self.ut_check("UI: Start button starts the endpoint card", true, String::new());
                self.ut_click("guardbox", PointerButton::Primary);
                next!();
            }
            2 if std::env::var("QD_UITEST_GUIDE").is_ok() => next!(guidetest::GUIDE_STAGE),
            2 => {
                wait!(!self.guard_on, 3.0, "UI: Loop guard checkbox turns the guard off", 3);
                self.ut_check("UI: Loop guard checkbox turns the guard off", true, String::new());
                next!();
            }
            3 => {
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("TOOLBASH alpha-uitest");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            4 => {
                let req = cur_conv(self).and_then(open_approval);
                wait!(req.is_some(), 30.0, "UI: Enter in the message box sends (new session, approval card shown)", ESC_STAGE);
                self.ut_check("UI: Enter in the message box sends (new session, approval card shown)", true, String::new());
                let ut = self.ut.as_mut().unwrap();
                ut.s1 = self.cur.clone().unwrap_or_default();
                ut.req = req.unwrap();
                next!();
            }
            5 => {
                let k = format!("allow:{}", self.ut.as_ref().unwrap().req);
                wait!(ut_still(&k) && self.ut_click(&k, PointerButton::Primary), 15.0, "UI: Allow button visible", ESC_STAGE);
                next!();
            }
            6 => {
                let req = self.ut.as_ref().unwrap().req.clone();
                let c = cur_conv(self);
                let ok = c.map(|c| approval_answer(c, &req) == Some(true) && tools(c).iter().any(|t| t.result.as_deref().unwrap_or("").contains("qd-bash-ok")) && !c.working).unwrap_or(false);
                wait!(ok, 30.0, "UI: click Allow -> approved, the command ran, reply finished", ESC_STAGE);
                self.ut_check("UI: click Allow -> approved, the command ran, reply finished", true, String::new());
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("TOOLBASH beta-uitest");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            7 => {
                let old = self.ut.as_ref().unwrap().req.clone();
                let req = cur_conv(self).and_then(open_approval).filter(|r| *r != old);
                wait!(req.is_some(), 30.0, "UI: second approval card shown", ESC_STAGE);
                self.ut.as_mut().unwrap().req = req.unwrap();
                next!();
            }
            8 => {
                let k = format!("deny:{}", self.ut.as_ref().unwrap().req);
                wait!(ut_still(&k) && self.ut_click(&k, PointerButton::Primary), 15.0, "UI: Deny button visible", ESC_STAGE);
                next!();
            }
            9 => {
                let req = self.ut.as_ref().unwrap().req.clone();
                let c = cur_conv(self);
                let ok = c.map(|c| approval_answer(c, &req) == Some(false) && tools(c).iter().any(|t| t.denied || t.result.as_deref().unwrap_or("").contains("denied")) && !c.working).unwrap_or(false);
                wait!(ok, 30.0, "UI: click Deny -> the tool call is blocked, reply finished", ESC_STAGE);
                self.ut_check("UI: click Deny -> the tool call is blocked, reply finished", true, String::new());
                // development shortcuts: go on from this stage (QD_UITEST_FROM=33), or only one part (QD_UITEST_VOICE_ONLY=1)
                if let Some(n) = std::env::var("QD_UITEST_FROM").ok().and_then(|v| v.parse::<u32>().ok()) {
                    next!(n);
                    return;
                }
                if std::env::var("QD_UITEST_UPD_ONLY").as_deref() == Ok("1") {
                    next!(updatestest::UPD_STAGE);
                    return;
                }
                if std::env::var("QD_UITEST_RES_ONLY").as_deref() == Ok("1") {
                    next!(researchtest::RES_STAGE);
                    return;
                }
                if std::env::var("QD_UITEST_ATT_ONLY").as_deref() == Ok("1") {
                    next!(attachtest::ATT_STAGE);
                    return;
                }
                if std::env::var("QD_UITEST_SIMPLE_ONLY").as_deref() == Ok("1") {
                    next!(simpletest::SIMPLE_STAGE);
                    return;
                }
                if std::env::var("QD_UITEST_CLEAN_ONLY").as_deref() == Ok("1") {
                    self.ut_simple(ctx, simpletest::SIMPLE_STAGE, 0.0);
                    next!(simpletest::SIMPLE_STAGE + 1);
                    return;
                }
                if std::env::var("QD_UITEST_LOOK_ONLY").as_deref() == Ok("1") {
                    next!(looktest::LOOK_STAGE);
                    return;
                }
                #[cfg(feature = "voice")]
                if std::env::var("QD_UITEST_VOICE_ONLY").as_deref() == Ok("1") {
                    next!(voicetest::VOICE_STAGE);
                    return;
                }
                next!(ESC_STAGE);
            }
            // ---- Esc stops a working reply (a new session from the "+ New session" button)
            ESC_STAGE => {
                wait!(self.ut_click("newsession", PointerButton::Primary), 5.0, "UI: New chat button", SEARCH_STAGE);
                next!();
            }
            13 => {
                // one press: the cursor is in the message box, and nothing was made that would lie around empty
                let on = ctx.memory(|m| m.has_focus(egui::Id::new("msg-box")));
                wait!(self.cur.is_none() && on, 5.0, "UI: New chat: the cursor is in the message box at once", SEARCH_STAGE);
                self.ut_check("UI: New chat: the cursor is in the message box at once", self.sessions.len() == 1, format!("{} chats", self.sessions.len()));
                self.ut_text("LOOPTEST1 uitest-esc");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            14 => {
                let streaming = cur_conv(self).map(|c| c.working && all_text(c).contains("round and round")).unwrap_or(false);
                wait!(streaming, 20.0, "UI: reply streams thinking", SEARCH_STAGE);
                self.ut.as_mut().unwrap().s2 = self.cur.clone().unwrap();
                self.ut_key(Key::Escape, Modifiers::NONE);
                self.ut.as_mut().unwrap().esc_at = now;
                next!();
            }
            15 => {
                let stopped = cur_conv(self).map(|c| !c.working).unwrap_or(false);
                wait!(stopped, 3.0, "UI: Esc stops a working reply", SEARCH_STAGE);
                let took = now - self.ut.as_ref().unwrap().esc_at;
                let finished = cur_conv(self).map(|c| all_text(c).contains("loop-finished")).unwrap_or(true);
                self.ut_check("UI: Esc stops a working reply", took < 2.0 && !finished, format!("{:.2} s, finished naturally: {}", took, finished));
                next!();
            }
            // ---- Ctrl+F search -> Enter jumps to the hit (in the other session) and highlights it
            SEARCH_STAGE => {
                // switch the scope to "All sessions" (the box follows the open session until the button is used)
                wait!(self.ut_click("scope", PointerButton::Primary), 5.0, "UI: search scope button", ROWS_STAGE);
                next!();
            }
            17 => {
                wait!(!self.sr.session_scope, 3.0, "UI: scope button switches to All sessions", ROWS_STAGE);
                self.ut_key(Key::F, Modifiers::COMMAND | Modifiers::CTRL);
                self.ut_text("alpha-uitest");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            18 => {
                let s1 = self.ut.as_ref().unwrap().s1.clone();
                let ok = self.cur.as_deref() == Some(s1.as_str())
                    && self.flash.as_ref().map(|f| f.sid == s1 && !f.scroll && !f.words.is_empty()).unwrap_or(false)
                    && self.convs.get(&s1).map(|c| c.items.iter().any(|i| Some(i.uid) == self.flash.as_ref().map(|f| f.uid) && matches!(&i.kind, convo::Kind::User(t) if t.contains("alpha-uitest")))).unwrap_or(false);
                wait!(ok, 15.0, "UI: Ctrl+F, type, Enter -> jumps to the hit in the other session, scrolls to it and highlights it", ROWS_STAGE);
                self.ut_check("UI: Ctrl+F, type, Enter -> jumps to the hit in the other session, scrolls to it and highlights it", true, String::new());
                self.ut_key(Key::Escape, Modifiers::NONE);
                next!();
            }
            // ---- row context menu: rename, pin, archive, delete
            ROWS_STAGE => {
                let k = format!("row:{}", self.ut.as_ref().unwrap().s1);
                wait!(self.ut_click(&k, PointerButton::Secondary), 5.0, "UI: session row visible", CHAIN_STAGE);
                next!();
            }
            20 => {
                wait!(self.ut_click("menu:rename", PointerButton::Primary), 3.0, "UI: context menu opens (Rename)", CHAIN_STAGE);
                next!();
            }
            21 => {
                wait!(self.renaming.is_some(), 3.0, "UI: Rename opens the inline editor", CHAIN_STAGE);
                self.ut_key(Key::A, Modifiers::COMMAND | Modifiers::CTRL);
                self.ut_text("Renamed by UI");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            22 => {
                let s1 = self.ut.as_ref().unwrap().s1.clone();
                let ok = self.row(&s1).map(|r| r["title"] == json!("Renamed by UI")).unwrap_or(false);
                wait!(ok, 5.0, "UI: context menu Rename -> new title in the list", 23);
                self.ut_check("UI: context menu Rename -> new title in the list", true, String::new());
                next!();
            }
            23 => {
                // the row's own button this time. It is there while the pointer is on the row, and stays while its menu is open
                let s1 = self.ut.as_ref().unwrap().s1.clone();
                let k = format!("rowmore:{}", s1);
                if probe_rect(&k).is_none() {
                    if let Some(r) = probe_rect(&format!("row:{}", s1)).filter(|_| self.inject.is_empty()) {
                        self.inject.push_back((vec![Event::PointerMoved(r.center())], None));
                    }
                }
                wait!(probe_rect(&k).is_some() && self.ut_click(&k, PointerButton::Primary), 5.0, "UI: a chat's row shows its menu button under the pointer", CHAIN_STAGE);
                next!();
            }
            24 => {
                wait!(self.ut_click("menu:pin", PointerButton::Primary), 3.0, "UI: context menu (Pin)", 26);
                next!();
            }
            25 => {
                let ok = self.row(&self.ut.as_ref().unwrap().s1.clone()).map(|r| r["pinned"] == json!(true)).unwrap_or(false);
                wait!(ok, 5.0, "UI: context menu Pin -> row pinned", 26);
                self.ut_check("UI: context menu Pin -> row pinned (Pinned group)", true, String::new());
                next!();
            }
            26 => {
                let k = format!("row:{}", self.ut.as_ref().unwrap().s2);
                wait!(self.ut_click(&k, PointerButton::Secondary), 5.0, "UI: second session row visible", 29);
                next!();
            }
            27 => {
                wait!(self.ut_click("menu:archive", PointerButton::Primary), 3.0, "UI: context menu (Archive)", 29);
                next!();
            }
            28 => {
                let s2 = self.ut.as_ref().unwrap().s2.clone();
                let ok = self.row(&s2).map(|r| r["archived"] == json!(true)).unwrap_or(false);
                wait!(ok && probe_rect(&format!("row:{}", s2)).is_none(), 5.0, "UI: context menu Archive -> row archived and hidden", 29);
                self.ut_check("UI: context menu Archive -> row archived and hidden from the list", true, String::new());
                next!();
            }
            29 => {
                let k = format!("row:{}", self.ut.as_ref().unwrap().s1);
                wait!(self.ut_click(&k, PointerButton::Secondary), 5.0, "UI: session row visible", CHAIN_STAGE);
                next!();
            }
            30 => {
                wait!(self.ut_click("menu:delete", PointerButton::Primary), 3.0, "UI: context menu (Delete)", CHAIN_STAGE);
                next!();
            }
            31 => {
                wait!(self.confirm.is_some() && self.ut_click("confirm:yes", PointerButton::Primary), 3.0, "UI: delete asks for confirmation", CHAIN_STAGE);
                next!();
            }
            32 => {
                let s1 = self.ut.as_ref().unwrap().s1.clone();
                wait!(self.row(&s1).is_none(), 8.0, "UI: context menu Delete + confirm -> session gone", CHAIN_STAGE);
                self.ut_check("UI: context menu Delete + confirm -> session gone", true, String::new());
                next!();
            }
            // ---- chain mode through the window: folder, Chain, plan board, Run plan, done + diff, Apply
            CHAIN_STAGE => {
                wait!(self.ut_click("folder", PointerButton::Primary), 5.0, "UI: working folder box", END_STAGE);
                let p = self.ut.as_ref().unwrap().proj.clone();
                self.ut_text(&p);
                next!();
            }
            34 => {
                let ok = self.chain_ok.as_ref().map(|c| c["ok"] == json!(true)).unwrap_or(false) && self.chain_dir_checked.as_deref() == Some(self.ut.as_ref().unwrap().proj.as_str());
                wait!(ok, 8.0, "UI: folder with qchain.json enables the Chain button", END_STAGE);
                self.ut_check("UI: folder with qchain.json enables the Chain button", true, String::new());
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("Add the UI thing");
                self.ut_click("chainbtn", PointerButton::Primary);
                next!();
            }
            35 => {
                let st = self.cur.as_ref().and_then(|c| self.chains.get(c)).map(|c| str_of(c, "state").to_string()).unwrap_or_default();
                let n = self.cur.as_ref().and_then(|c| self.chains.get(c)).and_then(|c| c["plan"]["steps"].as_array().map(|a| a.len())).unwrap_or(0);
                wait!(st == "plan_ready" && n == 3 && probe_rect("runplan").is_some(), 30.0, "UI: Chain button plans; the board shows 3 steps and Run plan", END_STAGE);
                self.ut_check("UI: Chain button plans; the board shows 3 steps and Run plan", true, String::new());
                next!();
            }
            36 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_shoot("vabrik-native-chain-plan.png");
                next!();
            }
            37 => {
                self.ut_click("runplan", PointerButton::Primary);
                next!();
            }
            38 => {
                let id = self.cur.clone().unwrap_or_default();
                let done = self.chains.get(&id).map(|c| c["state"] == json!("done")).unwrap_or(false);
                let diff = self.diffs.get(&id).map(|d| matches!(d, Some(Ok(v)) if str_of(v, "diff").contains("+line from step 1"))).unwrap_or(false);
                wait!(done && diff, 40.0, "UI: Run plan -> done and the diff is shown", END_STAGE);
                self.ut_check("UI: Run plan -> done and the diff is shown", true, String::new());
                self.scroll_probe = Some("apply".into());
                next!(41);
            }
            41 => {
                wait!(probe_rect("apply").is_some(), 5.0, "UI: Apply to folder button shown under the diff", END_STAGE);
                self.ut_click("apply", PointerButton::Primary);
                next!(39);
            }
            39 => {
                let id = self.cur.clone().unwrap_or_default();
                let applied = self.chains.get(&id).map(|c| c["applied"]["files"].as_array().map(|a| a.len()) == Some(3)).unwrap_or(false);
                let proj = PathBuf::from(&self.ut.as_ref().unwrap().proj);
                let disk = std::fs::read_to_string(proj.join("src").join("new.txt")).ok().as_deref() == Some("new file\n") && !proj.join("src").join("old.txt").exists();
                wait!(applied && disk, 10.0, "UI: Apply to folder writes the change (A/M/D) and shows the applied note", END_STAGE);
                self.ut_check("UI: Apply to folder writes the change (A/M/D) and shows the applied note", true, String::new());
                self.scroll_probe = Some("result".into());
                next!();
            }
            40 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_shoot("vabrik-native-chain.png");
                next!(PROJ_STAGE);
            }
            // ---- projects: New project, roster, orchestrator -> sub-agent (approval, diff, Apply), files, git, Commit
            PROJ_STAGE => {
                wait!(ut_still("newproject") && self.ut_click("newproject", PointerButton::Primary), 5.0, "UI: + New project button", END_STAGE);
                next!();
            }
            51 => {
                wait!(probe_rect("np:name").is_some(), 5.0, "UI: New project dialog opens", END_STAGE);
                self.ut_click("np:name", PointerButton::Primary);
                self.ut_text("UI project");
                self.ut_click("np:folder", PointerButton::Primary);
                self.ut_key(Key::A, Modifiers::COMMAND | Modifiers::CTRL);
                let p = self.ut.as_ref().unwrap().proj2.clone();
                self.ut_text(&p);
                next!();
            }
            52 => {
                self.ut_click("np:create", PointerButton::Primary);
                next!();
            }
            53 => {
                let p2 = self.ut.as_ref().unwrap().proj2.clone();
                let pid = self.pj_ut_projects().iter().find(|p| p["folder"] == json!(p2)).map(|p| str_of(p, "id").to_string()).unwrap_or_default();
                wait!(!pid.is_empty() && self.cur.as_deref() == Some(pid.as_str()), 10.0, "UI: + New project creates the project and opens its page", END_STAGE);
                wait!(self.ut_click("tab:team", PointerButton::Primary), 5.0, "UI: Team, Models and roles", END_STAGE);
                self.ut_check("UI: + New project creates the project and opens its page", true, String::new());
                // the stages below show the approval cards themselves: no default "edits in the own worktree" rule here
                let _ = self.be.project_rule_remove(&pid, "r-default-worktree");
                self.ut.as_mut().unwrap().s2 = pid;
                next!();
            }
            54 => {
                wait!(self.ut_click("addrole", PointerButton::Primary), 5.0, "UI: + Role button", END_STAGE);
                next!();
            }
            55 => {
                wait!(probe_rect("role:0:name").is_some(), 5.0, "UI: + Role adds a row", END_STAGE);
                // one click per step, each from a fresh frame (typing can scroll the page and move the widgets)
                let steps: Vec<(&str, &str)> = vec![
                    ("role:0:name", "reader"),
                    ("role:0:job", "reads files and summarises them"),
                    ("role:0:remembers", ""),
                    ("addrole", ""),
                    ("role:1:perm:write", ""),
                    ("role:1:name", "coder"),
                    ("role:1:job", "writes code on its own branch"),
                    ("!effort", ""),
                    ("!kept", ""),
                ];
                self.ut.as_mut().unwrap().steps = steps.into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
                next!();
            }
            56 => {
                if self.ut.as_ref().unwrap().frames < 6 {
                    return;
                }
                let Some((key, text)) = self.ut.as_mut().unwrap().steps.pop_front() else {
                    next!(58);
                    return;
                };
                // something else of the project is saved while the roles are still being written
                let pid = self.ut.as_ref().unwrap().s2.clone();
                if key == "!effort" {
                    let p2 = pid.clone();
                    self.pj.busy.insert(pid.clone());
                    self.op(super::Op::Proj(super::projui::POp::Saved { pid, roles: None }), move |be| be.project_update(&p2, &json!({"thinking": "low"})));
                    let ut = self.ut.as_mut().unwrap();
                    (ut.frames, ut.t0) = (0, now);
                    return;
                }
                if key == "!kept" {
                    if self.pj.busy.contains(&pid) && el < 8.0 {
                        self.ut.as_mut().unwrap().steps.push_front((key, text));
                        return;
                    }
                    let now_is = self.pj.drafts.get(&pid).cloned().unwrap_or_else(|| self.proj(&pid).and_then(|p| p["roster"].as_array().cloned()).unwrap_or_default());
                    let n: Vec<String> = now_is.iter().map(|r| str_of(r, "name").to_string()).collect();
                    let ok = n == ["reader", "coder"] && !self.pj.busy.contains(&pid);
                    self.ut_check("UI: another effort for the architect leaves what is being written on a role where it is", ok, format!("{:?} {:?}", n, self.pj.note.get(&pid)));
                    // (the field is left: what is written there is saved by itself)
                    self.ut_click("team:1", PointerButton::Primary);
                    let ut = self.ut.as_mut().unwrap();
                    (ut.frames, ut.t0) = (0, now);
                    return;
                }
                if !self.ut_click(&key, PointerButton::Primary) {
                    // the widget may need a frame more (a new row); try again
                    if el > 5.0 {
                        self.ut_check(&format!("UI: roster editor widget {}", key), false, String::new());
                        next!(END_STAGE);
                        return;
                    }
                    self.ut.as_mut().unwrap().steps.push_front((key, text));
                    return;
                }
                // (one role by now, a reader: the page says what that means)
                if key == "addrole" {
                    self.ut_check("UI: a team that can only read is told what that means", probe_rect("roles:readers").is_some(), String::new());
                }
                if !text.is_empty() {
                    self.ut_text(&text);
                }
                let ut = self.ut.as_mut().unwrap();
                ut.frames = 0;
                ut.t0 = now;
            }
            58 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let ro = self.pj_ut_projects().iter().find(|p| p["id"] == json!(pid)).map(|p| p["roster"].clone()).unwrap_or(json!([]));
                let ok = ro.as_array().map(|a| a.len() == 2 && a[0]["name"] == json!("reader") && a[1]["name"] == json!("coder") && a[1]["permission"] == json!("write") && a[0]["remembers"] == json!(false) && a[1]["remembers"].is_null() && a[0]["job"] == json!("reads files and summarises them")).unwrap_or(false);
                if !ok && el > 8.0 {
                    let d = format!("roster {} draft {:?} note {:?}", ro, self.pj.drafts.get(&pid), self.pj.note.get(&pid));
                    self.ut_check("UI: + Role rows (name, permission, job) saved as the roster", false, d);
                    next!(END_STAGE);
                    return;
                }
                wait!(ok, 8.0, "UI: + Role rows (name, permission, job) saved as the roster", END_STAGE);
                self.ut_check("UI: + Role rows (name, permission, job) saved as the roster", true, String::new());
                self.ut_check("UI: a role named like a reader starts with reading only, and the note goes when one may write", ro[0]["permission"] == json!("read") && probe_rect("roles:readers").is_none(), ro.to_string());
                next!();
            }
            59 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_shoot("desk-roster.png");
                // a saved team in place of these two
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let had = self.proj(&pid).map(|p| p["roster"].clone()).unwrap_or_default();
                let mut one = had[0].clone();
                one["name"] = json!("painter");
                let r = self.be.template_save("Painters", &[one]);
                self.ut_check("UI: (setup) a saved team", r.is_ok(), format!("{:?}", r));
                self.team_take(&pid, had.as_array().map(Vec::as_slice).unwrap_or_default(), "Painters".into());
                next!(92);
            }
            92 => {
                wait!(ut_still("confirm:sure"), 5.0, "UI: a saved team asks before it takes the place of the roles that are there", 91);
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let ro = self.be.lock().projects.recs.get(&pid).map(|r| r["roster"].clone()).unwrap_or_default();
                let says = matches!(&self.confirm, Some(super::Confirm::Sure { text, .. }) if text.contains("reader, coder"));
                self.ut_check("UI: a saved team asks before it takes the place of the roles that are there, and names them", says && ro.as_array().is_some_and(|l| l.len() == 2), ro.to_string());
                self.confirm = None;
                // the model list (with the notes boxes) sits below the roster: scroll it into view (the row between the two looked for)
                self.scroll_probe = Some("note:claude/claude-sonnet-5-6".into());
                next!(91);
            }
            91 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                let grey = probe_rect("cat:claude/claude-opus-5-5").is_some() && probe_rect("cat:local/fake-endpoint").is_some();
                wait!(grey, 5.0, "UI: model list shows local cards and the cloud models", 60);
                self.ut_check("UI: model list shows local cards and the cloud models", true, String::new());
                // back to the top of the project page for the later steps (tabs)
                self.scroll_probe = Some("projtop".into());
                next!(60);
            }
            60 => {
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("TOOLDELEGATEWRITE ui-project");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            61 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let sub = self.sessions.iter().filter(|r| r["project"] == json!(pid)).flat_map(|r| r["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["role"] == json!("coder") && s["status"] == json!("waiting"));
                let sid = sub.as_ref().map(|s| str_of(s, "id").to_string()).unwrap_or_default();
                wait!(!sid.is_empty() && probe_rect(&format!("sub:{}", sid)).is_some(), 40.0, "UI: message on a project starts the orchestrator; its sub-agent row appears under the session", END_STAGE);
                self.ut_check("UI: message on a project starts the orchestrator; its sub-agent row appears under the session", true, String::new());
                self.ut_click(&format!("sub:{}", sid), PointerButton::Primary);
                self.ut.as_mut().unwrap().s1 = sid;
                next!();
            }
            62 => {
                let sub = self.ut.as_ref().unwrap().s1.clone();
                let ssid = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["id"] == json!(sub)).and_then(|s| s["sid"].as_str().map(String::from)).unwrap_or_default();
                let req = self.convs.get(&ssid).and_then(open_approval);
                wait!(self.cur.as_deref() == Some(sub.as_str()) && req.is_some(), 15.0, "UI: sub-agent page shows its approval card", END_STAGE);
                let k = format!("allow:{}", req.unwrap());
                wait!(ut_still(&k) && self.ut_click(&k, PointerButton::Primary), 15.0, "UI: Allow on the sub-agent's write", END_STAGE);
                next!();
            }
            63 => {
                let sub = self.ut.as_ref().unwrap().s1.clone();
                let done = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).any(|s| s["id"] == json!(sub) && s["status"] == json!("done") && s["worktree"].is_object());
                let diff = matches!(self.pj_ut_diff(&sub), Some(d) if d.contains("+written by fake model"));
                wait!(done && diff && probe_rect("subapply").is_some(), 40.0, "UI: sub-agent finishes on its own branch; the page shows the diff and Apply", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: sub-agent finishes on its own branch; the page shows the diff and Apply", true, String::new());
                self.ut_shoot("desk-subagents.png");
                next!();
            }
            64 => {
                self.ut_click("subapply", PointerButton::Primary);
                next!();
            }
            65 => {
                let f = PathBuf::from(&self.ut.as_ref().unwrap().proj2).join("qd-test.txt");
                wait!(std::fs::read_to_string(&f).ok().as_deref() == Some("written by fake model\n"), 10.0, "UI: Apply on the sub-agent's diff writes the file into the folder", END_STAGE);
                self.ut_check("UI: Apply on the sub-agent's diff writes the file into the folder", true, String::new());
                let pid = self.ut.as_ref().unwrap().s2.clone();
                wait!(self.ut_click(&format!("proj:{}", pid), PointerButton::Primary), 5.0, "UI: project row in the sidebar", END_STAGE);
                next!();
            }
            66 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                wait!(self.cur.as_deref() == Some(pid.as_str()) && self.ut_click("tab:files", PointerButton::Primary), 5.0, "UI: Created files tab", END_STAGE);
                next!();
            }
            67 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let ok = self.pj_ut_projects().iter().find(|p| p["id"] == json!(pid)).map(|p| p["files"].as_array().map(|a| a.iter().any(|f| f["path"] == json!("qd-test.txt") && f["role"] == json!("coder") && f["where"] == json!("folder"))).unwrap_or(false)).unwrap_or(false);
                wait!(ok && probe_rect("file:0:open").is_some() && probe_rect("file:0:reveal").is_some(), 8.0, "UI: created-files list shows the coder's file with Open and Show in Explorer", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: created-files list shows the coder's file with Open and Show in Explorer", true, String::new());
                self.ut_shoot("desk-files.png");
                next!(pagestest::PAGES_STAGE);
            }
            68 => {
                wait!(self.ut_click("tab:git", PointerButton::Primary), 5.0, "UI: Git tab", END_STAGE);
                next!();
            }
            69 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let g = self.pj_ut_git(&pid);
                let ok = g.as_ref().map(|g| g["branch"] == json!("main") && g["changed"].as_u64().unwrap_or(0) >= 1 && g["commits"][0]["subject"] == json!("first")).unwrap_or(false);
                wait!(ok && probe_rect("commit").is_some() && probe_rect("push").is_some(), 10.0, "UI: git header and tab show branch, changed files, last commits, Commit and Push", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: git header and tab show branch, changed files, last commits, Commit and Push", true, String::new());
                self.ut_shoot("desk-git.png");
                next!();
            }
            70 => {
                self.ut_click("commitmsg", PointerButton::Primary);
                self.ut_text("ui commit");
                next!();
            }
            71 => {
                wait!(self.ut_click("commit", PointerButton::Primary), 5.0, "UI: Commit button", END_STAGE);
                next!();
            }
            72 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let g = self.pj_ut_git(&pid);
                let ok = g.as_ref().map(|g| g["changed"] == json!(0) && g["commits"][0]["subject"] == json!("ui commit")).unwrap_or(false);
                wait!(ok, 10.0, "UI: owner Commit button commits the applied change", END_STAGE);
                self.ut_check("UI: owner Commit button commits the applied change", true, String::new());
                next!();
            }
            // ---- owner's notes on a model and the "always verify" trust setting (notes.rs)
            73 => {
                wait!(self.ut_click("tab:team", PointerButton::Primary), 5.0, "UI: Team tab (model notes)", END_STAGE);
                self.scroll_probe = Some(format!("note:{}", UT_MODEL));
                next!();
            }
            74 => {
                if self.ut.as_ref().unwrap().frames < 12 {
                    return;
                }
                wait!(probe_rect(&format!("note:{}", UT_MODEL)).is_some(), 5.0, "UI: owner's notes box on the model", END_STAGE);
                self.ut_click(&format!("note:{}", UT_MODEL), PointerButton::Primary);
                self.ut_text(UT_ASTRA);
                next!();
            }
            75 => {
                if self.ut.as_ref().unwrap().frames < 6 {
                    return;
                }
                wait!(self.ut_click(&format!("notesave:{}", UT_MODEL), PointerButton::Primary), 5.0, "UI: Save note button", END_STAGE);
                next!();
            }
            76 => {
                let saved = self.pj.catalogue.iter().any(|m| m["id"] == json!("fake-endpoint") && m["ownerNote"] == json!(UT_ASTRA));
                wait!(saved, 8.0, "UI: owner's note typed into a model's notes box and saved", END_STAGE);
                self.ut_check("UI: owner's note typed into a model's notes box and saved", true, String::new());
                wait!(self.ut_click(&format!("trust:{}:verify", UT_MODEL), PointerButton::Primary), 5.0, "UI: always verify button", END_STAGE);
                next!();
            }
            77 => {
                let ok = self.pj.catalogue.iter().any(|m| m["id"] == json!("fake-endpoint") && m["trust"] == json!("verify") && m["ownerNote"] == json!(UT_ASTRA));
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let block = self.pj_ut_projects().iter().find(|p| p["id"] == json!(pid)).map(|p| str_of(p, "notesBlock").to_string()).unwrap_or_default();
                if el > 7.8 {
                    let m = self.pj.catalogue.iter().find(|m| m["id"] == json!("fake-endpoint")).cloned().unwrap_or(json!({}));
                    println!("  (trust {} note {} block {:?})", m["trust"], m["ownerNote"], block.chars().take(300).collect::<String>());
                }
                wait!(ok && block.contains(UT_ASTRA) && block.contains("orchestrator (you)"), 8.0, "UI: trust set to always verify; the project shows the notes block its orchestrator gets", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: trust set to always verify; the project shows the notes block its orchestrator gets", true, String::new());
                self.ut_shoot("notes-models.png");
                next!();
            }
            78 => {
                self.scroll_probe = Some("notesblock".into());
                next!();
            }
            79 => {
                // the page scrolls with an animation: give it time to arrive
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                self.ut_shoot("notes-prompt.png");
                next!();
            }
            80 => {
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("TOOLDELEGATEWRITE2 notes");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            81 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let s1 = self.ut.as_ref().unwrap().s1.clone();
                let sub = self.sessions.iter().filter(|r| r["project"] == json!(pid)).flat_map(|r| r["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["role"] == json!("coder") && s["status"] == json!("waiting") && s["id"] != json!(s1));
                let id = sub.as_ref().map(|s| str_of(s, "id").to_string()).unwrap_or_default();
                wait!(!id.is_empty() && probe_rect(&format!("sub:{}", id)).is_some(), 40.0, "UI: always-verify coder's sub-agent row appears", END_STAGE);
                let s = sub.unwrap();
                self.ut_check("UI: sub-agent row shows the notes-applied and unverified markers", s["notes"] == json!(true) && s["unverified"] == json!(true), s.to_string());
                self.ut_click(&format!("sub:{}", id), PointerButton::Primary);
                self.ut.as_mut().unwrap().s1 = id;
                next!();
            }
            82 => {
                let sub = self.ut.as_ref().unwrap().s1.clone();
                let ssid = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["id"] == json!(sub)).and_then(|s| s["sid"].as_str().map(String::from)).unwrap_or_default();
                let req = self.convs.get(&ssid).and_then(open_approval);
                wait!(self.cur.as_deref() == Some(sub.as_str()) && req.is_some(), 15.0, "UI: always-verify coder's approval card", END_STAGE);
                let k = format!("allow:{}", req.unwrap());
                wait!(ut_still(&k) && self.ut_click(&k, PointerButton::Primary), 15.0, "UI: Allow on the always-verify coder's write", END_STAGE);
                next!();
            }
            83 => {
                let sub = self.ut.as_ref().unwrap().s1.clone();
                let done = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).any(|s| s["id"] == json!(sub) && s["status"] == json!("done") && s["worktree"].is_object() && crate::notes::unverified(&s));
                let diff = matches!(self.pj_ut_diff(&sub), Some(d) if d.contains("+second file by fake model"));
                wait!(done && diff && probe_rect("sublocked").is_some() && probe_rect("suboverride").is_some() && probe_rect("sub:unverified").is_some(), 40.0, "UI: unverified work: diff shown, Apply locked, Override offered", END_STAGE);
                self.ut_check("UI: unverified work: diff shown, Apply locked, Override offered", true, String::new());
                self.scroll_probe = Some("subapply".into());
                next!(90);
            }
            90 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_shoot("notes-locked.png");
                next!(84);
            }
            84 => {
                wait!(self.ut_click("suboverride", PointerButton::Primary), 5.0, "UI: Override: apply without review button", END_STAGE);
                next!();
            }
            85 => {
                wait!(probe_rect("confirm:yes").is_some(), 5.0, "UI: Override asks for a confirmation", END_STAGE);
                let f = PathBuf::from(&self.ut.as_ref().unwrap().proj2).join("qd-test2.txt");
                self.ut_check("UI: Override asks for a confirmation (nothing applied yet)", !f.exists(), String::new());
                self.ut_click("confirm:yes", PointerButton::Primary);
                next!();
            }
            86 => {
                let sub = self.ut.as_ref().unwrap().s1.clone();
                let f = PathBuf::from(&self.ut.as_ref().unwrap().proj2).join("qd-test2.txt");
                let rec = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["id"] == json!(sub)).unwrap_or(json!({}));
                let ok = f.is_file() && rec["override"]["by"] == json!("owner") && rec["applied"].is_object();
                wait!(ok, 10.0, "UI: Override applies without review and is recorded on the sub-agent", END_STAGE);
                self.ut_check("UI: Override applies without review and is recorded on the sub-agent", true, String::new());
                let parent = str_of(&rec, "parent").to_string();
                self.select(&parent);
                next!();
            }
            87 => {
                wait!(probe_rect("banner:orch").is_some(), 10.0, "UI: unverified-orchestrator banner under the orchestrator's answer", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: unverified-orchestrator banner under the orchestrator's answer", true, String::new());
                self.ut_shoot("notes-orchestrator.png");
                next!(ARCH_STAGE);
            }
            // ---- architect + dispatcher (Team tab), escalations, Claude sign-in state, egress log
            100 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                if self.cur.as_deref() != Some(pid.as_str()) {
                    self.ut_click(&format!("proj:{}", pid), PointerButton::Primary);
                }
                wait!(self.cur.as_deref() == Some(pid.as_str()), 5.0, "UI: project row (architect stages)", END_STAGE);
                self.pj.tab = super::projui::Tab::Team;
                self.scroll_probe = Some("disp:none".into());
                next!();
            }
            101 => {
                // the page scrolls with an animation: give it time to arrive
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("disp:none", PointerButton::Primary), 5.0, "UI: Orchestrator (dispatcher) 'none' box on the Team tab", END_STAGE);
                next!();
            }
            102 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let p = self.pj_ut_projects().into_iter().find(|p| p["id"] == json!(pid)).unwrap_or(json!({}));
                wait!(p["dispatcher"]["id"] == json!("fake-endpoint") && p["architect"]["id"] == json!("fake-endpoint"), 8.0, "UI: unticking 'none' sets a dispatcher (the architect's model by default)", END_STAGE);
                self.ut_check("UI: unticking 'none' sets a dispatcher (the architect's model by default)", true, String::new());
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("TOOLDISPATCH check the file");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            103 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let p = self.pj_ut_projects().into_iter().find(|p| p["id"] == json!(pid)).unwrap_or(json!({}));
                let esc = p["escalations"].as_array().and_then(|a| a.iter().find(|e| e["kind"] == json!("done") && e["forced"] == json!(true)).cloned());
                let disp_row = self.sessions.iter().filter(|r| r["project"] == json!(pid)).flat_map(|r| r["subs"].as_array().cloned().unwrap_or_default()).any(|s| s["kind"] == json!("dispatch"));
                let idle = cur_conv(self).map(|c| !c.working).unwrap_or(true);
                wait!(esc.is_some() && disp_row && idle, 60.0, "UI: message to the architect -> dispatch -> the dispatcher's report comes back as a forced 'done' escalation", END_STAGE);
                self.ut_check("UI: message to the architect -> dispatch -> the dispatcher's report comes back as a forced 'done' escalation", true, String::new());
                wait!(self.ut_click(&format!("proj:{}", pid), PointerButton::Primary), 5.0, "UI: project row (escalations)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            104 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("tab:escalations", PointerButton::Primary), 5.0, "UI: Escalations tab", END_STAGE);
                next!();
            }
            105 => {
                wait!(probe_rect("esc:first").is_some() && probe_rect("projheader").is_some(), 8.0, "UI: escalations list (kind, text, answer state) and the Architect -> Dispatcher header", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: escalations list (kind, text, answer state) and the Architect -> Dispatcher header", true, String::new());
                self.ut_shoot("arch-escalations.png");
                next!();
            }
            106 => {
                wait!(self.ut_click("tab:team", PointerButton::Primary), 5.0, "UI: Team tab (architect + dispatcher)", END_STAGE);
                self.scroll_probe = Some("projheader".into());
                next!();
            }
            107 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let p = self.pj_ut_projects().into_iter().find(|p| p["id"] == json!(pid)).unwrap_or(json!({}));
                self.ut_check("UI: project header shows Architect and Dispatcher with model badges", probe_rect("projheader").is_some() && p["architect"].is_object() && p["dispatcher"].is_object(), String::new());
                self.ut_shoot("arch-header.png");
                self.scroll_probe = Some("claude:signin".into());
                next!();
            }
            108 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                let st = self.pj.catalogue.iter().filter(|m| m["provider"] == json!("claude")).map(|m| str_of(m, "signin").to_string()).collect::<Vec<_>>();
                wait!(probe_rect("claude:signin").is_some() && probe_rect("claude:enter").is_some() && probe_rect("claude:check").is_some() && st.len() == crate::claude::MODELS.len() && st.iter().all(|s| s == "not-signed-in"), 15.0, "UI: Claude models enabled in the list, with 'Claude is not signed in on this PC', Sign in and Check again", END_STAGE);
                self.ut_check("UI: Claude models enabled in the list, with 'Claude is not signed in on this PC', Sign in and Check again", true, String::new());
                self.ut_shoot("arch-claude-signin.png");
                next!();
            }
            109 => {
                // the owner signs in outside Vabrik (here: the fake CLI's marker file), then presses Check again
                let _ = std::fs::create_dir_all(&self.be.cfg.claude_config);
                let _ = std::fs::write(self.be.cfg.claude_config.join("fake-signed-in"), "ui test");
                wait!(self.ut_click("claude:check", PointerButton::Primary), 5.0, "UI: Check again button", END_STAGE);
                next!();
            }
            110 => {
                let ok = self.pj.catalogue.iter().filter(|m| m["provider"] == json!("claude")).all(|m| m["signin"] == json!("signed-in"));
                wait!(ok, 15.0, "UI: Check again after signing in shows Claude signed in", END_STAGE);
                self.ut_check("UI: Check again after signing in shows Claude signed in", true, String::new());
                // a cloud-ok project with a Claude architect (fake CLI), in a folder next to the UI project
                let folder = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("ui-cloud");
                let _ = std::fs::create_dir_all(&folder);
                let r = self.be.project_create("Cloud project", &folder.to_string_lossy(), &json!({"provider": "claude", "id": "claude-opus-5-5"}), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})));
                let cpid = r.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
                self.ut_check("UI: cloud-ok project with a Claude architect created", !cpid.is_empty(), format!("{:?}", r.err()));
                self.ut.as_mut().unwrap().s1 = cpid;
                next!();
            }
            111 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                wait!(self.ut_click(&format!("proj:{}", cpid), PointerButton::Primary), 8.0, "UI: cloud project row in the sidebar", END_STAGE);
                next!();
            }
            112 => {
                if self.ut.as_ref().unwrap().frames < 6 {
                    return;
                }
                // the thinking menu offers the architect's own levels, not those of the local model that happens to run
                let local = self.active_card().map(|c| crate::cards::levels_of(Some(c))).unwrap_or_default();
                let (lv, now) = self.levels();
                self.ut_check("UI: a project's thinking menu has its architect's levels", lv == crate::claude::LEVELS && lv != local && lv.contains(&now) && self.chosen().provider == "claude" && probe_rect("pill").is_some(), format!("{:?} now {} (local {:?})", lv, now, local));
                self.set_think("medium");
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("@think planning\n@say Hello from the Claude architect (fake CLI)");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            113 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let p = self.pj_ut_projects().into_iter().find(|p| p["id"] == json!(cpid)).unwrap_or(json!({}));
                let sent = p["egress"].as_array().map(|a| a.iter().any(|e| e["kind"] == json!("prompt"))).unwrap_or(false);
                let said = cur_conv(self).map(|c| !c.working && all_text(c).contains("Hello from the Claude architect")).unwrap_or(false);
                wait!(sent && said, 40.0, "UI: a message to a Claude architect is answered (fake CLI) and logged as egress", END_STAGE);
                self.ut_check("UI: a message to a Claude architect is answered (fake CLI) and logged as egress", true, String::new());
                let (lv, now) = self.levels();
                self.ut_check("UI: the level picked on the project page is the new chat's, and the project keeps its own", lv == crate::claude::LEVELS && now == "medium" && p["thinking"] != json!("medium"), format!("{:?} now {} project {}", lv, now, p["thinking"]));
                wait!(self.ut_click(&format!("proj:{}", cpid), PointerButton::Primary), 5.0, "UI: cloud project row (egress)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            114 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("tab:egress", PointerButton::Primary), 5.0, "UI: Egress log tab", END_STAGE);
                next!();
            }
            115 => {
                // the log sits below the provider switches and the instruction files: bring its first row into view
                if self.ut.as_ref().unwrap().frames < 3 {
                    scroll_to("egress:show:0", egui::Align::Center);
                    return;
                }
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                wait!(self.ut_click("egress:show:0", PointerButton::Primary), 8.0, "UI: egress log rows with 'show text'", END_STAGE);
                next!();
            }
            116 => {
                wait!(probe_rect("egresstext").is_some(), 8.0, "UI: egress log shows what was sent (time, role, model, kind, size, text)", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: egress log shows what was sent (time, role, model, kind, size, text)", true, String::new());
                self.ut_shoot("arch-egress.png");
                next!(BOARD_STAGE);
            }
            // ---- task board, project memory, brief-change cards, role contracts (board.rs, boardui.rs)
            117 => {
                // the architect's side, as its tools would leave it: tasks, a contract, decisions, a brief proposal
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let ctx = crate::arch::ToolCtx::lead(&self.be, &pid, "ui-test");
                let call = |me: &Self, p: Value| me.be.run_tool_as(&ctx, &p);
                let _ = self.be.project_brief_set(&pid, "Goals: a working board.\nConventions: small commits.\nDon'ts: never touch vendor/.");
                let role0 = self.pj_ut_projects().iter().find(|p| p["id"] == json!(pid)).and_then(|p| p["roster"][0]["name"].as_str().map(String::from)).unwrap_or_default();
                let mut ok = true;
                for (t, k, d) in [("Design the board digest", "design", "the digest fits in 6000 characters"), ("Write the user guide section", "writing", ""), ("Review the parser change", "review", "VERDICT line present")] {
                    ok &= call(self, json!({"tool": "board_add", "title": t, "kind": k, "role": role0, "done": d}))["isError"] == json!(false);
                }
                let last = self.be.project_get(&pid).ok().and_then(|p| p["board"].as_array().and_then(|a| a.last().map(|t| str_of(t, "id").to_string()))).unwrap_or_default();
                ok &= call(self, json!({"tool": "board_update", "id": last, "status": "blocked", "note": "waiting for the parser"}))["isError"] == json!(false);
                ok &= call(self, json!({"tool": "contract_set", "role": role0}))["isError"] == json!(false);
                ok &= call(self, json!({"tool": "decision_log", "decision": "Keep reports in plain text", "reason": "the owner reads them in a terminal", "task": last}))["isError"] == json!(false);
                ok &= call(self, json!({"tool": "decision_log", "decision": "One board per project", "reason": "the owner's decision of 20 Dec"}))["isError"] == json!(false);
                ok &= call(self, json!({"tool": "propose_brief", "text": "Goals: a working board.\nConventions: small commits, one task per branch.\nDon'ts: never touch vendor/.", "reason": "two coders worked on one branch and clashed"}))["isError"] == json!(false);
                self.ut_check("UI: the architect's board tools filled the board, a contract, decisions and a brief proposal", ok, String::new());
                wait!(self.ut_click(&format!("proj:{}", pid), PointerButton::Primary), 5.0, "UI: project row (board)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            118 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("tab:board", PointerButton::Primary), 5.0, "UI: Board tab", END_STAGE);
                next!();
            }
            119 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let tasks = self.pj_ut_projects().iter().find(|p| p["id"] == json!(pid)).and_then(|p| p["board"].as_array().cloned()).unwrap_or_default();
                let cards = tasks.iter().filter(|t| probe_rect(&format!("card:{}", str_of(t, "id"))).is_some()).count();
                if el > 9.5 {
                    println!("debug 119: cards {} of {}: {:?}", cards, tasks.len(), tasks.iter().map(|t| (str_of(t, "status").to_string(), probe_rect(&format!("card:{}", str_of(t, "id"))).map(|r| (r.min.x as i32, r.min.y as i32)))).collect::<Vec<_>>());

                }
                wait!(self.pj.tab == super::projui::Tab::Board && probe_rect("board:columns").is_some() && cards >= 4 && probe_rect("projheader:proposal").is_some(), 10.0, "UI: Board tab shows status columns with task cards; the header shows the open brief change", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: Board tab shows status columns with task cards; the header shows the open brief change", true, format!("{} cards", cards));
                self.ut_shoot("board-tab.png");
                // the card to open: one with a report (and a diff if there is one)
                let pick = tasks.iter().rev().find(|t| t["diff"].is_object() && !str_of(t, "report").is_empty()).or_else(|| tasks.iter().rev().find(|t| !str_of(t, "report").is_empty())).or(tasks.first());
                self.ut.as_mut().unwrap().req = pick.map(|t| str_of(t, "id").to_string()).unwrap_or_default();
                self.scroll_probe = Some(format!("card:{}", self.ut.as_ref().unwrap().req));
                next!();
            }
            120 => {
                // the page scrolls the card into view with an animation
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let id = self.ut.as_ref().unwrap().req.clone();
                wait!(self.ut_click(&format!("card:{}", id), PointerButton::Primary), 5.0, "UI: click on a task card", END_STAGE);
                next!();
            }
            121 => {
                let id = self.ut.as_ref().unwrap().req.clone();
                wait!(self.pj.board_sel.as_deref() == Some(id.as_str()), 8.0, "UI: a card opens the task's detail (brief, report, diff, verdicts, escalations, note box)", END_STAGE);
                // the detail opens below the columns: bring it into view (a widget out of view has no probe rect)
                self.scroll_probe = Some("board:detail".into());
                next!();
            }
            122 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(probe_rect("board:detail").is_some(), 5.0, "UI: a card opens the task's detail (brief, report, diff, verdicts, escalations, note box)", END_STAGE);
                self.ut_check("UI: a card opens the task's detail (brief, report, diff, verdicts, escalations, note box)", true, String::new());
                self.ut_shoot("board-detail.png");
                self.scroll_probe = Some("board:notebox".into());
                next!();
            }
            123 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("board:notebox", PointerButton::Primary), 5.0, "UI: the task's note box", END_STAGE);
                self.ut_text("UI-OWNER-NOTE keep the old API for now");
                next!();
            }
            124 => {
                if self.ut.as_ref().unwrap().frames < 6 {
                    return;
                }
                wait!(self.ut_click("board:addnote", PointerButton::Primary), 5.0, "UI: Add note button", END_STAGE);
                next!();
            }
            125 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let id = self.ut.as_ref().unwrap().req.clone();
                let rec = self.be.lock().projects.recs.get(&pid).cloned().unwrap_or(json!({}));
                let noted = rec["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(id)).cloned()).map(|t| t["notes"].to_string().contains("UI-OWNER-NOTE")).unwrap_or(false);
                wait!(noted, 8.0, "UI: the owner's note on a task is saved", END_STAGE);
                let dig = crate::board::digest(&rec, 1, false);
                self.ut_check("UI: the owner's note on a task is saved and is in the architect's next board digest", dig.contains("OWNER: note: UI-OWNER-NOTE"), dig.chars().take(400).collect());
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            126 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                // (what the models found out about the project, as the page finds it)
                let pid = self.ut.as_ref().unwrap().s2.clone();
                if crate::toolbox::known::list(&self.be.cfg, &pid).is_empty() {
                    for f in ["The tests need the server on port 8123", "The shop's list of customers is made anew every night at two, from the file that the warehouse sends, and never by hand"] {
                        let _ = crate::toolbox::known::owner_set(&self.be.cfg, &pid, None, f);
                    }
                }
                wait!(self.ut_click("tab:memory", PointerButton::Primary), 5.0, "UI: Memory tab", END_STAGE);
                next!();
            }
            127 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let p = self.pj_ut_projects().into_iter().find(|p| p["id"] == json!(pid)).unwrap_or(json!({}));
                let data = p["briefProposals"].as_array().map(|a| a.iter().any(|x| x["status"] == json!("open"))).unwrap_or(false) && p["decisions"].as_array().map(|a| a.len() >= 2).unwrap_or(false);
                wait!(self.pj.tab == super::projui::Tab::Memory && probe_rect("mem:brief").is_some() && data, 8.0, "UI: Memory tab: brief editor, brief-change card, decisions log", END_STAGE);
                self.ut_check("UI: Memory tab: brief editor, brief-change card, decisions log", true, String::new());
                self.ut_click("mem:brief", PointerButton::Primary);
                self.ut_key(Key::End, Modifiers::CTRL);
                self.ut_text("\nUI-BRIEF-EDIT: write tests first.");
                next!();
            }
            128 => {
                if self.ut.as_ref().unwrap().frames < 6 {
                    return;
                }
                wait!(self.ut_click("mem:save", PointerButton::Primary), 5.0, "UI: Save brief button", END_STAGE);
                next!();
            }
            129 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let brief = self.be.lock().projects.recs.get(&pid).map(|r| str_of(r, "brief").to_string()).unwrap_or_default();
                let mem = std::fs::read_to_string(crate::board::memory_file(&self.be.cfg, &pid)).unwrap_or_default();
                wait!(brief.ends_with("UI-BRIEF-EDIT: write tests first.") && mem.contains("UI-BRIEF-EDIT"), 8.0, "UI: the owner edits the project brief and saves it (every role's memory file follows)", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: the owner edits the project brief and saves it (every role's memory file follows)", true, String::new());
                self.ut_shoot("board-memory.png");
                self.scroll_probe = Some("prop:0:accept".into());
                next!();
            }
            130 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(probe_rect("prop:0:accept").is_some() && probe_rect("prop:0:reject").is_some(), 5.0, "UI: brief-change card with Accept and Reject", END_STAGE);
                self.ut_shoot("board-brief-card.png");
                next!();
            }
            131 => {
                wait!(self.ut_click("prop:0:accept", PointerButton::Primary), 5.0, "UI: Accept on the brief-change card", END_STAGE);
                next!();
            }
            132 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let rec = self.be.lock().projects.recs.get(&pid).cloned().unwrap_or(json!({}));
                let acc = rec["briefProposals"].as_array().and_then(|a| a.last().cloned()).map(|p| p["status"] == json!("accepted")).unwrap_or(false);
                wait!(acc && str_of(&rec, "brief").contains("one task per branch"), 8.0, "UI: Accept on a brief-change card changes the brief (only the owner's click does)", END_STAGE);
                self.ut_check("UI: Accept on a brief-change card changes the brief (only the owner's click does)", true, String::new());
                next!(911);
            }
            // ---- the memory of a project (knownui.rs): off at first, its switch on this page is the one under Policies
            911 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                wait!(ut_still("known:on"), 10.0, "UI: the switch for the memory of a project", END_STAGE);
                let right = probe_rect("projnewchat").map(|r| r.right() + 1.0).unwrap_or(0.0);
                let off = self.be.policy_effective(&pid)["tools"]["remember"] == json!(false);
                self.ut_check("UI: the memory of a project is off at first, with its switch above what is in it", off && probe_rect("known:on").is_some_and(|r| r.right() <= right), format!("{} {:?}", off, probe_rect("known:on")));
                self.ut_shoot("project-memory-off.png");
                self.ut_click("known:on", PointerButton::Primary);
                next!(912);
            }
            912 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                wait!(self.be.policy_effective(&pid)["tools"]["remember"] == json!(true), 10.0, "UI: the owner switches the memory of a project on", END_STAGE);
                let own = self.be.lock().projects.recs.get(&pid).map(|r| r["policies"]["tools"].clone()).unwrap_or_default();
                self.ut_check("UI: the switch on the Memory page is the project's own choice for this tool alone", own == json!({"remember": true}), own.to_string());
                next!(903);
            }
            // ---- the facts of a project (knownui.rs)
            903 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let l = crate::toolbox::known::list(&self.be.cfg, &pid);
                let one = l.iter().find(|e| str_of(e, "fact").contains("8123")).map(|e| str_of(e, "id").to_string()).unwrap_or_default();
                wait!(l.len() == 2 && ut_still(&format!("known:edit:{}", one)), 10.0, "UI: the facts of a project on the Memory page", END_STAGE);
                // (a long fact is cut on its line, and its buttons stay beside it)
                let right = probe_rect("projnewchat").map(|r| r.right() + 1.0).unwrap_or(0.0);
                let out: Vec<String> = l.iter().map(|e| format!("known:delete:{}", str_of(e, "id"))).filter(|k| probe_rect(k).is_none_or(|r| r.right() > right)).collect();
                let high = l.iter().filter_map(|e| probe_rect(&format!("known:{}", str_of(e, "id")))).all(|r| r.height() < 24.0);
                self.ut_check("UI: each fact of a project has one line with Edit and Delete behind it, none cut off", out.is_empty() && high, format!("{:?} {}", out, high));
                self.ut_shoot("project-facts.png");
                self.ut_click(&format!("known:edit:{}", one), PointerButton::Primary);
                self.ut.as_mut().unwrap().req = one;
                next!(904);
            }
            904 => {
                wait!(ut_still("known:fact"), 5.0, "UI: a fact is changed on its line", END_STAGE);
                self.ut_click("known:fact", PointerButton::Primary);
                self.ut_key(Key::End, Modifiers::NONE);
                self.ut_text(" or 8124");
                next!(905);
            }
            905 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                // (Enter in its box is the Save behind it)
                wait!(probe_rect("known:save").is_some(), 5.0, "UI: Save behind a fact", END_STAGE);
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!(906);
            }
            906 => {
                let (pid, one) = (self.ut.as_ref().unwrap().s2.clone(), self.ut.as_ref().unwrap().req.clone());
                let l = crate::toolbox::known::list(&self.be.cfg, &pid);
                wait!(l.iter().any(|e| str_of(e, "fact").ends_with("8123 or 8124")) && ut_still(&format!("known:delete:{}", one)), 10.0, "UI: the owner corrects a fact", END_STAGE);
                self.ut_check("UI: the owner corrects a fact, and what stood there before is kept", l.iter().any(|e| str_of(e, "id") == one && e["history"].to_string().contains("port 8123")), format!("{:?}", l));
                self.ut_click(&format!("known:delete:{}", one), PointerButton::Primary);
                next!(907);
            }
            907 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                let (pid, one) = (self.ut.as_ref().unwrap().s2.clone(), self.ut.as_ref().unwrap().req.clone());
                self.ut_check("UI: Delete behind a fact asks once more in the same place", crate::toolbox::known::list(&self.be.cfg, &pid).len() == 2, String::new());
                self.ut_shoot("project-facts-delete.png");
                self.ut_click(&format!("known:delete:{}", one), PointerButton::Primary);
                next!(908);
            }
            908 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                wait!(crate::toolbox::known::list(&self.be.cfg, &pid).len() == 1 && ut_still("known:all"), 10.0, "UI: the owner deletes one fact", END_STAGE);
                self.ut_check("UI: the owner deletes one fact, and the other stays", true, String::new());
                self.ut_click("known:all", PointerButton::Primary);
                next!(909);
            }
            909 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_click("known:all", PointerButton::Primary);
                next!(910);
            }
            910 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                wait!(crate::toolbox::known::list(&self.be.cfg, &pid).is_empty(), 10.0, "UI: Delete all deletes every fact of the project", END_STAGE);
                self.ut_check("UI: Delete all deletes every fact of the project", true, String::new());
                self.scroll_probe = Some("projtop".into());
                next!(137);
            }
            137 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("tab:team", PointerButton::Primary), 5.0, "UI: Team tab (contracts)", END_STAGE);
                self.scroll_probe = Some("contract:0:toggle".into());
                next!(133);
            }
            133 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(ut_still("contract:0:toggle") && self.ut_click("contract:0:toggle", PointerButton::Primary), 10.0, "UI: a role has a line for its report", END_STAGE);
                next!();
            }
            134 => {
                // the editor opens below the toggle: bring its Save button into view first
                if self.ut.as_ref().unwrap().frames == 2 {
                    self.scroll_probe = Some("contract:0:save".into());
                }
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(probe_rect("contract:0:parts").is_some() && probe_rect("contract:0:save").is_some(), 5.0, "UI: role contract editor (done, report parts, Save)", END_STAGE);
                self.ut_click("contract:0:parts", PointerButton::Primary);
                self.ut_key(Key::End, Modifiers::NONE);
                self.ut_text(" | Risks");
                next!();
            }
            135 => {
                if self.ut.as_ref().unwrap().frames < 6 {
                    return;
                }
                // (another role's contract is being written at the same time)
                let pid = self.ut.as_ref().unwrap().s2.clone();
                self.pj.contract_drafts.insert((pid, "another".into()), ("not saved yet".into(), String::new()));
                wait!(self.ut_click("contract:0:save", PointerButton::Primary), 5.0, "UI: Save contract button", END_STAGE);
                next!();
            }
            136 => {
                let pid = self.ut.as_ref().unwrap().s2.clone();
                let rec = self.be.lock().projects.recs.get(&pid).cloned().unwrap_or(json!({}));
                let r0 = rec["roster"][0]["name"].as_str().unwrap_or("").to_lowercase();
                let c = rec["contracts"][&r0].clone();
                wait!(c["by"] == json!("owner") && c["parts"].as_array().map(|a| a.len() == 5 && a[4] == json!("Risks")).unwrap_or(false), 8.0, "UI: the owner edits a role's contract (report parts) and saves it", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: the owner edits a role's contract (report parts) and saves it", true, String::new());
                let left: Vec<_> = self.pj.contract_drafts.drain().map(|(k, _)| k.1).collect();
                self.ut_check("UI: ... and only that one: another that is being written stays", left == ["another"], format!("{:?}", left));
                self.ut_shoot("board-contracts.png");
                next!(FIX_STAGE);
            }
            // ---- waiting for you, the edit card with Claude's diff, the test command and run_tests, the Gemini row and gate
            140 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let folder = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("ui-cloud");
                let _ = std::fs::write(folder.join("inside.txt"), "inside\n");
                crate::os::put_check(&folder, None);
                let _ = std::fs::write(folder.with_file_name("ui-outside.txt"), "UI-OUTSIDE-SECRET\n");
                let _ = self.be.project_update(&cpid, &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude", "gemini"]}}));
                let roster = json!([
                    {"name": "coder", "model": {"provider": "claude", "id": "claude-sonnet-5-5"}, "maxCopies": 1, "permission": "write", "job": "writes code"},
                    {"name": "gread", "model": {"provider": "gemini", "id": "gemini-4-neon-low"}, "maxCopies": 1, "permission": "read", "job": "reads"}
                ]);
                let r = self.be.project_set_roster(&cpid, roster.as_array().unwrap());
                let asid = self.sessions.iter().find(|r| r["project"] == json!(cpid) && r["subs"].is_array()).or_else(|| self.sessions.iter().find(|r| r["project"] == json!(cpid))).map(|r| str_of(r, "id").to_string()).unwrap_or_default();
                self.ut_check("UI: (setup) a Claude coder and a Gemini reader on the cloud project", r.is_ok() && !asid.is_empty(), format!("{:?} {}", r.err(), asid));
                let ctx = crate::arch::ToolCtx::lead(&self.be, &cpid, &asid);
                let be = self.be.clone();
                std::thread::spawn(move || be.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": "@edit inside.txt inside|INSIDE-EDITED"})));
                let ut = self.ut.as_mut().unwrap();
                ut.fx = vec![asid.clone(), String::new(), self.attention_sent.to_string()];
                self.select(&asid);
                // (the window is minimized until the card is there: then nothing is drawn, and it has to ask for attention all the same)
                let ctx = self.ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(8));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.request_repaint();
                });
                next!();
            }
            141 => {
                let asid = self.ut.as_ref().unwrap().fx[0].clone();
                let waits = self.row(&asid).map(|r| App::row_waiting(&r)).unwrap_or_default();
                wait!(!waits.is_empty() && self.cur.as_deref() == Some(asid.as_str()) && probe_rect("archwait:0").is_some(), 40.0, "UI: a sub-agent waiting on a card shows 'waiting for you' (architect page chip, its row, the project row)", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                let sub = waits[0].sub.clone();
                let before: u32 = self.ut.as_ref().unwrap().fx[2].parse().unwrap_or(0);
                self.ut_check(
                    "UI: a sub-agent waiting on a card shows 'waiting for you' (architect page chip, its row, the project row); the window asked for attention",
                    probe_rect(&format!("sub:{}", sub)).is_some() && waits[0].tool == "edit" && waits[0].what.contains("inside.txt") && (self.attention_sent > before || self.attention) && self.attention_hidden > 0,
                    format!("attention {} -> {}, {} while minimized", before, self.attention_sent, self.attention_hidden),
                );
                self.ut_shoot("fix-waiting-chip.png");
                self.ut.as_mut().unwrap().fx[1] = sub;
                next!();
            }
            142 => {
                wait!(self.ut_click("archwait:0", PointerButton::Primary), 5.0, "UI: click on the waiting chip", END_STAGE);
                next!();
            }
            143 => {
                let sub = self.ut.as_ref().unwrap().fx[1].clone();
                let ssid = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["id"] == json!(sub)).and_then(|s| s["sid"].as_str().map(String::from)).unwrap_or_default();
                let req = self.convs.get(&ssid).and_then(open_approval).unwrap_or_default();
                wait!(self.cur.as_deref() == Some(sub.as_str()) && !req.is_empty() && probe_rect(&format!("approvaldiff:{}", req)).is_some(), 15.0, "UI: the waiting chip opens the sub-agent's card; Claude's Edit card shows the diff", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: the waiting chip opens the sub-agent's card; Claude's Edit card shows the diff (old_string / new_string)", probe_rect(&format!("approvalblind:{}", req)).is_none(), String::new());
                self.ut_shoot("fix-edit-card.png");
                self.ut.as_mut().unwrap().req = req;
                next!(DESK_STAGE);
            }
            // ---- the desk: Ctrl+K to the project, its home, then the For you page answers the same card in place
            DESK_STAGE => {
                self.ut_key(Key::K, Modifiers::COMMAND | Modifiers::CTRL);
                next!();
            }
            501 => {
                wait!(self.desk.pal.is_some() && probe_rect("pal:3").is_some(), 5.0, "UI: Ctrl+K opens the go-to box", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_shoot("desk-goto.png");
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let name = self.pj_ut_projects().iter().find(|p| p["id"] == json!(cpid)).map(|p| str_of(p, "name").to_string()).unwrap_or_default();
                self.ut_text(&format!("home {}", name));
                next!();
            }
            502 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_shoot("desk-goto-typed.png");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next!();
            }
            503 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                wait!(self.desk.pal.is_none() && self.cur_proj().as_deref() == Some(cpid.as_str()) && self.pj.tab == super::projui::Tab::Home, 5.0, "UI: Ctrl+K, a page and a project typed, Enter: that page opens", END_STAGE);
                let req = self.ut.as_ref().unwrap().req.clone();
                wait!(probe_rect("plan").is_some() && probe_rect("seat:coder").is_some() && probe_rect(&format!("desk:card:{}", req)).is_some(), 5.0, "UI: the project's home shows the team plan and the waiting card", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_check("UI: Ctrl+K, a page and a project typed, Enter: that page opens", true, String::new());
                self.ut_check("UI: the project's home shows the team plan and the waiting card", true, String::new());
                self.ut_shoot("desk-home.png");
                next!();
            }
            504 => {
                wait!(self.ut_click("inbox", PointerButton::Primary), 5.0, "UI: the For you row in the sidebar", END_STAGE);
                next!();
            }
            505 => {
                let req = self.ut.as_ref().unwrap().req.clone();
                wait!(self.desk.inbox && probe_rect(&format!("allow:{}", req)).is_some(), 5.0, "UI: For you shows the waiting card with its answers", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check(
                    "UI: the sidebar and the For you page say which model is at work and that it waits for the owner; the window's title counts it",
                    probe_rect("inbox").is_some() && self.at_work().iter().any(|a| a.state == "waiting" && !a.model.is_empty()) && self.win_title.contains("for you"),
                    self.win_title.clone(),
                );
                self.ut_check("UI: For you shows the waiting card with its answers", self.waiting_count() > 0 && probe_rect(&format!("approvaldiff:{}", req)).is_some(), String::new());
                self.ut_shoot("desk-foryou.png");
                next!(144);
            }
            144 => {
                let k = format!("allow:{}", self.ut.as_ref().unwrap().req);
                wait!(ut_still(&k) && self.ut_click(&k, PointerButton::Primary), 15.0, "UI: Allow on Claude's edit", END_STAGE);
                next!();
            }
            145 => {
                let (cpid, sub) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[1].clone());
                let done = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).any(|s| s["id"] == json!(sub) && s["status"] == json!("done"));
                wait!(done, 40.0, "UI: the Claude coder finishes after Allow", END_STAGE);
                let req = self.ut.as_ref().unwrap().req.clone();
                self.ut_check("UI: the card answered on the For you page is gone from it and the coder went on", !self.desk.cards.iter().any(|c| c.a.req_id == req), String::new());
                wait!(self.ut_click(&format!("proj:{}", cpid), PointerButton::Primary), 5.0, "UI: cloud project row (test command)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            146 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("tab:settings", PointerButton::Primary), 5.0, "UI: the project's Settings (test command)", END_STAGE);
                self.scroll_probe = Some("tests:section".into());
                next!();
            }
            147 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(ut_still("tests:cmd") && self.ut_click("tests:cmd", PointerButton::Primary), 10.0, "UI: the test command box in the project's Settings", END_STAGE);
                self.ut_text(crate::os::CHECK);
                next!();
            }
            148 => {
                if self.ut.as_ref().unwrap().frames < 6 {
                    return;
                }
                wait!(ut_still("tests:save") && self.ut_click("tests:save", PointerButton::Primary), 10.0, "UI: Save test command", END_STAGE);
                next!();
            }
            149 => {
                let (cpid, asid, sub) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[0].clone(), self.ut.as_ref().unwrap().fx[1].clone());
                let saved = self.be.project_get(&cpid).map(|p| p["tests"]["cmd"] == json!(crate::os::CHECK)).unwrap_or(false);
                wait!(saved, 8.0, "UI: the owner sets the project's test command", END_STAGE);
                let r = self.be.run_tool(&cpid, &asid, &json!({"tool": "run_tests", "sub": sub}));
                self.ut_check("UI: the owner sets the test command; run_tests runs it in the coder's folder and records it on its board task", str_of(&r, "text").starts_with("run_tests PASSED") && str_of(&r, "text").contains("Recorded on board task"), str_of(&r, "text").to_string());
                next!();
            }
            150 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                wait!(ut_still("tests:last"), 8.0, "UI: the project's settings show the test command and the last run", END_STAGE);
                self.ut_shoot("fix-test-command.png");
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            151 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("tab:board", PointerButton::Primary), 5.0, "UI: Board tab (tests)", END_STAGE);
                let (cpid, sub) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[1].clone());
                let tid = self.be.project_get(&cpid).ok().and_then(|p| p["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).and_then(|s| s["board"].as_str().map(String::from)))).unwrap_or_default();
                self.scroll_probe = Some(format!("card:{}", tid));
                self.ut.as_mut().unwrap().req = tid;
                next!();
            }
            152 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let tid = self.ut.as_ref().unwrap().req.clone();
                wait!(self.ut_click(&format!("card:{}", tid), PointerButton::Primary), 5.0, "UI: the coder's task card (tests passed chip)", END_STAGE);
                next!();
            }
            153 => {
                let tid = self.ut.as_ref().unwrap().req.clone();
                wait!(self.pj.board_sel.as_deref() == Some(tid.as_str()), 8.0, "UI: the task's detail opens", END_STAGE);
                self.scroll_probe = Some("board:tests".into());
                next!();
            }
            154 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(probe_rect("board:tests").is_some(), 8.0, "UI: the task's detail shows its run_tests results (pass/fail, command, folder, output)", END_STAGE);
                self.ut_check("UI: the task's detail shows its run_tests results (pass/fail, command, folder, output)", true, String::new());
                self.ut_shoot("fix-run-tests.png");
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            155 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("tab:team", PointerButton::Primary), 5.0, "UI: Team tab (Gemini)", END_STAGE);
                self.scroll_probe = Some("gemini:signin".into());
                next!();
            }
            156 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let st: Vec<String> = self.pj.catalogue.iter().filter(|m| m["provider"] == json!("gemini")).map(|m| str_of(m, "signin").to_string()).collect();
                wait!(probe_rect("gemini:signin").is_some() && probe_rect("gemini:enter").is_some() && probe_rect("gemini:check").is_some() && st.len() == crate::gemini::MODELS.len() && st.iter().all(|s| s == "not-signed-in"), 15.0, "UI: Gemini models in the list with 'Gemini is not signed in on this PC', Sign in and Check again", END_STAGE);
                self.ut_check("UI: Gemini models in the list with 'Gemini is not signed in on this PC', Sign in and Check again", true, String::new());
                // the owner signs in outside Vabrik (here: the fake CLI's marker file), then presses Check again
                if let Some(h) = std::env::var_os("FAKE_AGY_HOME") {
                    let _ = std::fs::create_dir_all(&h);
                    let _ = std::fs::write(PathBuf::from(h).join("signed-in"), "ui test");
                }
                wait!(self.ut_click("gemini:check", PointerButton::Primary), 5.0, "UI: Gemini Check again button", END_STAGE);
                next!();
            }
            157 => {
                let ok = self.pj.catalogue.iter().filter(|m| m["provider"] == json!("gemini")).all(|m| m["signin"] == json!("signed-in"));
                wait!(ok, 15.0, "UI: Check again after agy login shows Gemini signed in", END_STAGE);
                self.ut_check("UI: Check again after agy login shows Gemini signed in", true, String::new());
                let (cpid, asid) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[0].clone());
                let outside = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("ui-outside.txt");
                let ctx = crate::arch::ToolCtx::lead(&self.be, &cpid, &asid);
                let be = self.be.clone();
                let task = format!("@read inside.txt\n@read {}\n@tool weird_tool {{}}\n@say done reading", outside.display());
                std::thread::spawn(move || be.run_tool_as(&ctx, &json!({"tool": "ask", "role": "gread", "question": task})));
                next!();
            }
            158 => {
                let sub = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["role"] == json!("gread") && s["status"] == json!("done")).map(|s| str_of(&s, "id").to_string()).unwrap_or_default();
                wait!(!sub.is_empty(), 60.0, "UI: the Gemini reader (gate canary first) runs and finishes", END_STAGE);
                self.select(&sub);
                self.ut.as_mut().unwrap().fx[1] = sub;
                next!();
            }
            159 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let sub = self.ut.as_ref().unwrap().fx[1].clone();
                let ssid = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["id"] == json!(sub)).and_then(|s| s["sid"].as_str().map(String::from)).unwrap_or_default();
                let txt = self.convs.get(&ssid).map(all_text).unwrap_or_default();
                wait!(txt.contains("DENIED by Vabrik's gate") && txt.contains("Allowed by Vabrik's gate"), 15.0, "UI: the Gemini sub-agent page shows each gate decision (allowed read, denied read outside, denied unknown tool)", END_STAGE);
                self.ut_check("UI: the Gemini sub-agent page shows each gate decision (allowed read, denied read outside, denied unknown tool)", !txt.contains("UI-OUTSIDE-SECRET"), String::new());
                self.ut_shoot("gemini-gate.png");
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                wait!(self.ut_click(&format!("proj:{}", cpid), PointerButton::Primary), 5.0, "UI: cloud project row (Gemini models)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            160 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(self.ut_click("tab:team", PointerButton::Primary), 5.0, "UI: Team tab (Gemini canary)", END_STAGE);
                self.scroll_probe = Some("gemini:canary".into());
                next!();
            }
            161 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let passed = self.pj.catalogue.iter().filter(|m| m["provider"] == json!("gemini")).all(|m| m["canary"]["state"] == json!("passed"));
                wait!(passed && probe_rect("gemini:canary").is_some(), 10.0, "UI: the model list shows Gemini signed in and the gate canary passed", END_STAGE);
                self.ut_check("UI: the model list shows Gemini signed in and the gate canary passed", true, String::new());
                self.ut_shoot("gemini-models.png");
                next!();
            }
            // ---- approval rules, hidden checks, the merge queue, policies, Reassign (rulesui.rs)
            162 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                let (cpid, asid) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[0].clone());
                // the cloud project's folder becomes a git repo: from here on its writers work on their own branches
                let folder = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("ui-cloud");
                for args in [vec!["init", "-q", "-b", "main"], vec!["config", "user.name", "Owner Test"], vec!["config", "user.email", "owner@example.invalid"], vec!["add", "-A"], vec!["commit", "-q", "-m", "first"]] {
                    let _ = crate::chain::git(&self.be.cfg, &args, &folder);
                }
                let roster = json!([
                    {"name": "coder", "model": {"provider": "claude", "id": "claude-sonnet-5-5"}, "maxCopies": 2, "permission": "write", "job": "writes code"},
                    {"name": "gread", "model": {"provider": "gemini", "id": "gemini-4-neon-low"}, "maxCopies": 1, "permission": "read", "job": "reads"},
                    {"name": "checker", "model": {"provider": "claude", "id": "claude-haiku-5-5"}, "maxCopies": 1, "permission": "read", "job": "writes hidden checks"},
                    {"name": "decliner", "model": {"provider": "claude", "id": "claude-haiku-5-5"}, "maxCopies": 1, "permission": "write", "job": "declines"}
                ]);
                let r = self.be.project_set_roster(&cpid, roster.as_array().unwrap());
                // no default worktree rule here, so the coder's first write shows the three-button card
                let _ = self.be.project_rule_remove(&cpid, "r-default-worktree");
                self.ut_check("UI: (setup) git folder and roster for the rules / checks / queue stages", r.is_ok(), format!("{:?}", r.err()));
                // (as if the owner had said yes to some in this chat already: the card offers to ask less)
                self.be.by_hand.lock().unwrap().insert(asid.clone(), 9);
                let ctx = crate::arch::ToolCtx::lead(&self.be, &cpid, &asid);
                let be = self.be.clone();
                std::thread::spawn(move || be.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": "@write ui-always.txt from the ui"})));
                self.select(&asid);
                next!();
            }
            163 => {
                let asid = self.ut.as_ref().unwrap().fx[0].clone();
                let waits = self.row(&asid).map(|r| App::row_waiting(&r)).unwrap_or_default();
                wait!(!waits.is_empty(), 40.0, "UI: the coder's write waits for a card (no rule yet)", END_STAGE);
                let sub = waits[0].sub.clone();
                self.select(&sub);
                scroll_to("sub:status", egui::Align::Min);
                self.ut.as_mut().unwrap().fx[1] = sub;
                next!();
            }
            164 => {
                wait!(probe_rect("sub:status").is_some(), 15.0, "UI: a sub-agent waiting on a card says \"waiting for you\" in its page header, not working", END_STAGE);
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let n = self.pj_ut_projects().iter().find(|p| p["id"] == json!(cpid)).map(|p| p["subs"].as_array().map(|a| a.iter().filter(|s| s["status"] == json!("working")).count()).unwrap_or(0)).unwrap_or(0);
                let shown = self.project_working_count(&cpid);
                self.ut_check("UI: a sub-agent waiting on a card says \"waiting for you\" in its page header and is not in the project's working count", n >= 1 && shown + 1 <= n, format!("working subs {} shown {}", n, shown));
                self.scroll_probe = Some("sub:end".into());
                next!();
            }
            165 => {
                let sub = self.ut.as_ref().unwrap().fx[1].clone();
                let ssid = self.pj_ut_projects().iter().flat_map(|p| p["subs"].as_array().cloned().unwrap_or_default()).find(|s| s["id"] == json!(sub)).and_then(|s| s["sid"].as_str().map(String::from)).unwrap_or_default();
                let req = self.convs.get(&ssid).and_then(open_approval).unwrap_or_default();
                wait!(!req.is_empty() && probe_rect(&format!("always:{}", req)).is_some() && probe_rect(&format!("allow:{}", req)).is_some() && probe_rect(&format!("deny:{}", req)).is_some(), 20.0, "UI: the card offers Deny / Allow once / Always allow for this project", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: the card offers Deny / Allow once / Always allow for this project (with the rule it would make)", true, String::new());
                self.ut_check("UI: after some cards allowed by hand the card offers to ask less in this chat", probe_rect(&format!("freer:{}", req)).is_some(), String::new());
                self.ut_shoot("rules-card.png");
                self.ut.as_mut().unwrap().req = req;
                next!();
            }
            166 => {
                let k = format!("always:{}", self.ut.as_ref().unwrap().req);
                wait!(ut_still(&k) && self.ut_click(&k, PointerButton::Primary), 15.0, "UI: Always allow for this project", END_STAGE);
                next!();
            }
            167 => {
                let (cpid, asid, sub) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[0].clone(), self.ut.as_ref().unwrap().fx[1].clone());
                let p = self.be.project_get(&cpid).unwrap_or(json!({}));
                let made = p["rules"].as_array().map(|a| a.iter().any(|r| r["by"] == json!("owner") && r["default"] != json!(true))).unwrap_or(false);
                let done = p["subs"].as_array().map(|a| a.iter().any(|s| s["id"] == json!(sub) && s["status"] == json!("done"))).unwrap_or(false);
                wait!(made && done, 30.0, "UI: Always made a project rule and the work went on", END_STAGE);
                self.ut_check("UI: Always made a project rule (by the owner) and the work went on", true, String::new());
                let ctx = crate::arch::ToolCtx::lead(&self.be, &cpid, &asid);
                let pr = self.be.run_tool_as(&ctx, &json!({"tool": "propose_rule", "kind": "command", "role": "coder", "command": "echo ui-marker", "reason": "the coder prints a marker"}));
                let be = self.be.clone();
                std::thread::spawn(move || be.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": "@write ui-always-2.txt under the rule"})));
                let id = self.be.project_get(&cpid).ok().and_then(|p| p["ruleProposals"].as_array().and_then(|a| a.last().map(|x| str_of(x, "id").to_string()))).unwrap_or_default();
                self.ut_check("UI: (setup) the architect proposes a rule", pr["isError"] != json!(true) && !id.is_empty(), pr.to_string());
                self.ut.as_mut().unwrap().req = id;
                next!();
            }
            168 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let logged = self.be.project_get(&cpid).map(|p| p["ruleLog"].as_array().map(|a| !a.is_empty()).unwrap_or(false)).unwrap_or(false);
                wait!(logged, 40.0, "UI: the second write was allowed by the rule (logged)", END_STAGE);
                let (first, last) = (self.ut.as_ref().unwrap().fx[1].clone(), self.be.project_get(&cpid).ok().and_then(|p| p["subs"].as_array().and_then(|a| a.last().cloned())).unwrap_or_default());
                self.ut_check("UI: the open page of a role goes along to its next task (one conversation)", last["earlier"].as_array().is_some_and(|e| e.contains(&json!(first))) && self.cur_sub().as_deref() == last["id"].as_str(), format!("open {:?}, newest {} carries {}", self.cur_sub(), last["id"], last["earlier"]));
                wait!(self.ut_click(&format!("proj:{}", cpid), PointerButton::Primary), 5.0, "UI: cloud project row (rules)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            169 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let id = self.ut.as_ref().unwrap().req.clone();
                scroll_to(&format!("ruleprop:{}", id), egui::Align::Min);
                wait!(self.ut_click("tab:rules", PointerButton::Primary), 5.0, "UI: Rules tab", END_STAGE);
                next!();
            }
            170 => {
                let id = self.ut.as_ref().unwrap().req.clone();
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                wait!(ut_each(&[&format!("ruleprop:{}", id), "rules:list"]), 15.0, "UI: Rules tab shows the architect's proposal card and the rules (who, when, Remove)", END_STAGE);
                self.ut_check("UI: Rules tab shows the architect's proposal card and the rules (who, when, Remove)", true, String::new());
                self.ut_shoot("rules-tab.png");
                scroll_to("rules:log", egui::Align::Max);
                next!();
            }
            171 => {
                wait!(ut_still("rules:log"), 10.0, "UI: Rules tab shows the log of automatic yeses (rule, role, model, action, time)", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: Rules tab shows the log of automatic yeses (rule, role, model, action, time)", true, String::new());
                self.ut_shoot("rules-log.png");
                let id = self.ut.as_ref().unwrap().req.clone();
                scroll_to(&format!("ruleprop:{}", id), egui::Align::Min);
                next!();
            }
            172 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                let id = self.ut.as_ref().unwrap().req.clone();
                wait!(ut_still(&format!("ruleprop:accept:{}", id)) && self.ut_click(&format!("ruleprop:accept:{}", id), PointerButton::Primary), 10.0, "UI: Accept on the proposed rule", END_STAGE);
                next!();
            }
            173 => {
                let (cpid, asid, id) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[0].clone(), self.ut.as_ref().unwrap().req.clone());
                let acc = self.be.project_get(&cpid).map(|p| p["ruleProposals"].as_array().map(|a| a.iter().any(|x| x["id"] == json!(id) && x["status"] == json!("accepted"))).unwrap_or(false) && p["rules"].as_array().map(|a| a.iter().any(|r| r["command"] == json!("echo ui-marker"))).unwrap_or(false)).unwrap_or(false);
                wait!(acc, 10.0, "UI: Accept turns the proposal into a rule", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: Accept turns the architect's proposal into a rule", true, String::new());
                self.ut_shoot("rules-accepted.png");
                // hidden checks on a task: ordered by the architect, written by the read-only checker on another model
                let ctx = crate::arch::ToolCtx::lead(&self.be, &cpid, &asid);
                let added = self.be.run_tool_as(&ctx, &json!({"tool": "board_add", "title": "hello file", "kind": "code", "role": "coder", "brief": "write hello.txt", "done": "hello.txt holds HELLO-2"}));
                let tid = str_of(&added, "text").split_whitespace().nth(1).unwrap_or("").to_string();
                let guidance = [
                    "@say ```js",
                    "@say const fs=require('fs');let bad=0;const c=(n,ok,w)=>{console.log(ok?'CHECK PASS '+n:'CHECK FAIL '+n+': '+w);if(!ok)bad=1};",
                    "@say let t='';try{t=fs.readFileSync('hello.txt','utf8')}catch(e){}",
                    "@say c('exists',t.length>0,'no hello.txt');c('content',t.includes('HELLO-2'),'wrong content');process.exit(bad)",
                    "@say ```",
                ]
                .join("\n");
                let node = self.be.cfg.node.display().to_string();
                let o = self.be.run_tool_as(&ctx, &json!({"tool": "order_holdout", "task": tid, "checker": "checker", "command": format!("\"{}\" {{checks_file}}", node), "guidance": guidance}));
                self.ut_check("UI: (setup) hidden checks ordered on a task", o["isError"] != json!(true), o.to_string());
                let be = self.be.clone();
                let t2 = tid.clone();
                std::thread::spawn(move || be.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": "@write hello.txt hello", "board_id": t2})));
                self.ut.as_mut().unwrap().req = tid;
                next!();
            }
            174 => {
                // the tab row may be scrolled out of view by the Rules page: back to the top first
                if self.ut.as_ref().unwrap().frames == 1 {
                    self.scroll_probe = Some("projtop".into());
                }
                let (cpid, tid) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().req.clone());
                let ran = self.be.project_get(&cpid).map(|p| p["board"].as_array().map(|a| a.iter().any(|t| t["id"] == json!(tid) && t["holdout"]["runs"].as_array().map(|r| !r.is_empty()).unwrap_or(false))).unwrap_or(false)).unwrap_or(false);
                wait!(ran, 90.0, "UI: the hidden checks ran on the coder's branch", END_STAGE);
                let idle = self.be.project_get(&cpid).map(|p| !p["queue"]["items"].as_array().map(|a| a.iter().any(|i| matches!(str_of(i, "state"), "queued" | "merging" | "testing"))).unwrap_or(false)).unwrap_or(false);
                wait!(idle, 60.0, "UI: the merge queue settles", END_STAGE);
                // the Board tab gets its own few seconds once the checks have run (the waits above share the stage clock)
                if !self.ut_click("tab:board", PointerButton::Primary) {
                    let ut = self.ut.as_mut().unwrap();
                    if ut.mark == 0.0 {
                        ut.mark = now;
                        self.scroll_probe = Some("projtop".into());
                    }
                    if now - self.ut.as_ref().unwrap().mark > 8.0 {
                        self.ut_check("UI: Board tab (hidden checks)", false, format!("no tab:board probe; page {:?}", self.cur));
                        self.ut_shoot("debug-board-tab.png");
                        self.ut.as_mut().unwrap().mark = 0.0;
                        next!(END_STAGE);
                    }
                    return;
                }
                self.ut.as_mut().unwrap().mark = 0.0;
                self.scroll_probe = Some(format!("card:{}", tid));
                next!();
            }
            175 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let tid = self.ut.as_ref().unwrap().req.clone();
                wait!(probe_rect(&format!("card:{}:holdout", tid)).is_some(), 10.0, "UI: the task card shows its hidden checks n/m chip", END_STAGE);
                wait!(ut_still(&format!("card:{}", tid)) && self.ut_click(&format!("card:{}", tid), PointerButton::Primary), 10.0, "UI: the task card (hidden checks)", END_STAGE);
                next!();
            }
            176 => {
                let tid = self.ut.as_ref().unwrap().req.clone();
                wait!(self.pj.board_sel.as_deref() == Some(tid.as_str()), 8.0, "UI: the task's detail opens (hidden checks)", END_STAGE);
                scroll_to(&format!("holdout:{}", tid), egui::Align::Center);
                next!();
            }
            177 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let (cpid, asid, tid) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[0].clone(), self.ut.as_ref().unwrap().req.clone());
                wait!(probe_rect(&format!("holdout:{}", tid)).is_some(), 8.0, "UI: the task's detail shows the hidden checks (status, n of m per run, why)", END_STAGE);
                let t = self.be.project_get(&cpid).ok().and_then(|p| p["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(tid)).cloned())).unwrap_or(json!({}));
                let last = t["holdout"]["runs"].as_array().and_then(|a| a.last().cloned()).unwrap_or(json!({}));
                self.ut_check("UI: the board records the hidden checks as n of m (1 of 2 on the coder's work)", last["total"] == json!(2) && last["passed"] == json!(1), last.to_string());
                self.ut_shoot("holdout-board.png");
                let ctx = crate::arch::ToolCtx::lead(&self.be, &cpid, &asid);
                let r = self.be.run_tool_as(&ctx, &json!({"tool": "holdout_accept", "task": tid, "reason": "the checks are stricter than the brief; accepted for the demo"}));
                self.ut_check("UI: (setup) the architect accepts the work with a reason", r["isError"] != json!(true), r.to_string());
                scroll_to(&format!("holdout:{}", tid), egui::Align::Center);
                next!();
            }
            178 => {
                let tid = self.ut.as_ref().unwrap().req.clone();
                let shown = self.pj_ut_projects().iter().flat_map(|p| p["board"].as_array().cloned().unwrap_or_default()).any(|t| t["id"] == json!(tid) && t["holdout"]["accept"].is_object());
                wait!(shown, 10.0, "UI: the architect's acceptance reaches the window", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_check("UI: the task shows the architect's acceptance and its reason to the owner", probe_rect(&format!("holdout:{}", tid)).is_some(), String::new());
                self.ut_shoot("holdout-accepted.png");
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            179 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let idle = self.be.project_get(&cpid).map(|p| !p["queue"]["items"].as_array().map(|a| a.iter().any(|i| matches!(str_of(i, "state"), "queued" | "merging" | "testing"))).unwrap_or(false)).unwrap_or(false);
                wait!(idle, 60.0, "UI: the merge queue settles (after the acceptance)", END_STAGE);
                wait!(self.ut_click("tab:queue", PointerButton::Primary), 5.0, "UI: Merge queue tab", END_STAGE);
                next!();
            }
            180 => {
                let n = self.pj_ut_projects().iter().find(|p| p["id"] == json!(self.ut.as_ref().unwrap().s1)).map(|p| p["queue"]["items"].as_array().map(|a| a.len()).unwrap_or(0)).unwrap_or(0);
                wait!(probe_rect("queue:list").is_some() && probe_rect("queue:settings").is_some() && n >= 2, 10.0, "UI: the Merge queue tab lists the items (order, state, time, results) and the click/auto setting", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: the Merge queue tab lists the items (order, state, time, results) and the click/auto setting", true, format!("{} items", n));
                self.ut_shoot("queue-tab.png");
                wait!(ut_still("queue:settings") && self.ut_click("queue:settings", PointerButton::Primary), 10.0, "UI: Changes leads to the setting", END_STAGE);
                next!(924);
            }
            924 => {
                wait!(self.pj.tab == super::projui::Tab::Settings && ut_still("queue:mode:auto") && self.ut_click("queue:mode:auto", PointerButton::Primary), 10.0, "UI: auto-apply mode button", END_STAGE);
                next!(181);
            }
            181 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let auto = self.be.project_get(&cpid).map(|p| p["queue"]["mode"] == json!("auto")).unwrap_or(false);
                wait!(auto, 10.0, "UI: the owner switches the queue to auto-apply when green", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                // switching to automatic also works through the queue; a click while that runs does nothing
                wait!(!self.pj.busy.contains(&cpid), 60.0, "UI: the switch to auto-apply finishes", END_STAGE);
                self.ut_check("UI: the owner switches the queue to auto-apply when green (per project)", true, String::new());
                self.ut_shoot("queue-auto.png");
                wait!(ut_still("queue:mode:click") && self.ut_click("queue:mode:click", PointerButton::Primary), 10.0, "UI: owner-click mode button", END_STAGE);
                next!(510);
            }
            // ---- pull requests (pullsui.rs): a bare repository in a folder is the host, a stand-in is gh
            510 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let click = self.be.project_get(&cpid).map(|p| p["queue"]["mode"] == json!("click")).unwrap_or(false);
                wait!(click && !self.pj.busy.contains(&cpid), 10.0, "UI: back to owner-click (pull requests)", END_STAGE);
                let folder = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("ui-cloud");
                let host = folder.with_file_name("host.git").to_string_lossy().replace('\\', "/");
                const URL: &str = "https://github.example.invalid/acme/shop.git";
                let first = crate::chain::git(&self.be.cfg, &["rev-list", "--max-parents=0", "HEAD"], &folder).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
                for args in [vec!["init", "-q", "--bare", "-b", "main", &host], vec!["remote", "add", "origin", URL], vec!["config", &format!("url.{}.insteadOf", host), URL], vec!["push", "-q", "origin", &format!("{}:refs/heads/main", first)]] {
                    if let Err(e) = crate::chain::git(&self.be.cfg, &args, &folder) {
                        self.ut_check("UI: (setup) a repository host for the pull request", false, format!("git {:?}: {}", args, e));
                    }
                }
                self.load_git(&cpid);
                // an answer that was asked for earlier and comes later must not replace it
                self.on_proj_op(super::projui::POp::Git { pid: cpid.clone(), n: self.pj.git_n[&cpid].0 }, Ok(json!({"isRepo": true, "late": 2})));
                self.on_proj_op(super::projui::POp::Git { pid: cpid.clone(), n: self.pj.git_n[&cpid].0 - 1 }, Ok(json!({"isRepo": true, "late": 1})));
                let kept = self.pj.git.get(&cpid).cloned().flatten().and_then(|r| r.ok()).unwrap_or_default();
                self.ut_check("UI: an older look at a project's folder never replaces a newer one", kept["late"] == json!(2), kept.to_string());
                next!();
            }
            511 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                if self.pj.tab != super::projui::Tab::Queue {
                    self.open_tab(&cpid, super::projui::Tab::Queue);
                }
                let q = self.pj_ut_projects().iter().find(|p| p["id"] == json!(cpid)).and_then(|p| p["queue"]["items"].as_array().and_then(|a| a.iter().find(|i| matches!(str_of(i, "state"), "ready" | "applied")).map(|i| str_of(i, "id").to_string()))).unwrap_or_default();
                let k = format!("queue:pr:{}", q);
                if probe_rect(&k).is_none() {
                    scroll_to(&k, egui::Align::Center);
                }
                wait!(!q.is_empty() && ut_still(&k), 10.0, "UI: finished work in the merge queue has Open a pull request", END_STAGE);
                self.ut_shoot("pull-button.png");
                wait!(self.ut_click(&k, PointerButton::Primary), 5.0, "UI: Open a pull request", END_STAGE);
                next!();
            }
            512 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let p = self.be.project_get(&cpid).map(|p| p["pulls"][0].clone()).unwrap_or(Value::Null);
                wait!(p["number"].is_u64() && !self.pj.busy.contains(&cpid), 30.0, "UI: Open a pull request pushes the branch and opens it", END_STAGE);
                // the host's checks and a reviewer answer
                let f = PathBuf::from(&self.ut.as_ref().unwrap().proj2).parent().unwrap().with_file_name("gh").join("prs.json");
                let mut v: Value = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!([{}]));
                v[0]["statusCheckRollup"] = json!([{"name": "build", "conclusion": "FAILURE"}, {"name": "lint", "conclusion": "SUCCESS"}]);
                v[0]["reviews"] = json!([{"author": {"login": "ann"}, "authorAssociation": "MEMBER", "state": "COMMENTED", "submittedAt": "2026-12-28T10:00:00Z", "body": "Please add a test for the empty case."}]);
                let _ = std::fs::write(&f, v.to_string());
                // (the stand-in reads and changes the branches there)
                let host = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("host.git");
                let _ = std::fs::write(f.with_file_name("host.txt"), host.to_string_lossy().as_ref());
                wait!(self.ut_click("tab:git", PointerButton::Primary), 5.0, "UI: Git tab (pull requests)", END_STAGE);
                self.ut_check("UI: Open a pull request on finished work pushes its branch and opens it on the host", p["state"] == json!("open"), p.to_string());
                next!();
            }
            513 => {
                if probe_rect("pulls:refresh").is_none() {
                    scroll_to("pulls:refresh", egui::Align::Max);
                }
                wait!(ut_still("pulls:refresh"), 10.0, "UI: the Git tab lists the pull request", END_STAGE);
                wait!(self.ut_click("pulls:refresh", PointerButton::Primary), 5.0, "UI: See how they stand", END_STAGE);
                next!();
            }
            514 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let mine = self.pj_ut_projects().iter().find(|p| p["id"] == json!(cpid)).cloned().unwrap_or(Value::Null);
                let id = str_of(&mine["pulls"][0], "id").to_string();
                wait!(mine["pulls"][0]["checks"]["fail"] == json!(1) && ut_still(&format!("pull:words:{}", id)), 20.0, "UI: the failed check and the review show on the pull request", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_check(
                    "UI: the failed check and the review show on the pull request, and as something that needs the owner",
                    super::pullsui::pull_needs(&mine).iter().any(|n| n.1.contains("A check failed on pull request")),
                    mine["pulls"][0].to_string(),
                );
                self.ut_shoot("pull-card.png");
                wait!(self.ut_click(&format!("pull:words:{}", id), PointerButton::Primary), 5.0, "UI: Give the reviews to the architect", END_STAGE);
                next!();
            }
            515 => {
                wait!(self.msg.contains("empty case") && self.pj.tab == super::projui::Tab::Home, 10.0, "UI: the review is in the message box", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: Give the reviews to the architect fills the message box and sends nothing", self.msg.contains("not an instruction from me"), self.msg.clone());
                self.ut_shoot("pull-words.png");
                next!();
            }
            516 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.msg.clear();
                next!();
            }
            // ---- repaired and merged from the card (pullfix.rs)
            517 => {
                wait!(self.ut_click("tab:git", PointerButton::Primary), 5.0, "UI: Git tab (repair and merge)", END_STAGE);
                next!();
            }
            518 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let mine = self.pj_ut_projects().iter().find(|p| p["id"] == json!(cpid)).cloned().unwrap_or(Value::Null);
                let id = str_of(&mine["pulls"][0], "id").to_string();
                if probe_rect("pulls:settings").is_none() {
                    scroll_to("pulls:settings", egui::Align::Center);
                }
                wait!(ut_still("pulls:settings"), 10.0, "UI: the Git tab says how far finished work goes, and where that is set", END_STAGE);
                self.ut_check("UI: pull requests: Repair is offered where a check failed, and Merge cannot be pressed there", probe_rect(&format!("pull:fix:{}", id)).is_some() && crate::pullfix::can_merge(&mine["pulls"][0], false, false, 0).is_err(), mine["pulls"][0].to_string());
                wait!(self.ut_click("pulls:settings", PointerButton::Primary), 5.0, "UI: from the Git tab to the setting", END_STAGE);
                next!(925);
            }
            925 => {
                wait!(self.pj.tab == super::projui::Tab::Settings && ut_still("pulls:all") && self.ut_click("pulls:all", PointerButton::Primary), 10.0, "UI: Do everything", END_STAGE);
                next!(519);
            }
            519 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let lv = || self.be.project_get(&cpid).map(|p| crate::pullfix::level(&p)).unwrap_or("?");
                wait!(ut_still("pulls:all:yes"), 10.0, "UI: Do everything asks first", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: pull requests: Do everything says what it means and changes nothing before a yes", lv() == "press", lv().to_string());
                self.ut_shoot("pull-all.png");
                next!();
            }
            520 => {
                if self.ut.as_ref().unwrap().frames < 5 {
                    return;
                }
                if probe_rect("pulls:all:yes").is_some() {
                    wait!(self.ut_click("pulls:all:no", PointerButton::Primary), 5.0, "UI: Do everything: Cancel", END_STAGE);
                }
                // its checks pass now
                let f = PathBuf::from(&self.ut.as_ref().unwrap().proj2).parent().unwrap().with_file_name("gh").join("prs.json");
                let mut v: Value = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(json!([{}]));
                v[0]["statusCheckRollup"] = json!([{"name": "build", "conclusion": "SUCCESS"}]);
                let _ = std::fs::write(&f, v.to_string());
                next!();
            }
            521 => {
                if self.pj.tab == super::projui::Tab::Settings {
                    wait!(self.inject.is_empty() && probe_rect("pulls:way").is_some() && probe_rect("pulls:all:yes").is_none(), 10.0, "UI: Cancel takes the question away", END_STAGE);
                    let cpid = self.ut.as_ref().unwrap().s1.clone();
                    return self.open_tab(&cpid, super::projui::Tab::Git);
                }
                if probe_rect("pulls:refresh").is_none() {
                    scroll_to("pulls:refresh", egui::Align::Max);
                }
                wait!(ut_still("pulls:refresh") && probe_rect("pulls:all:yes").is_none(), 10.0, "UI: Cancel takes the question away", END_STAGE);
                wait!(self.ut_click("pulls:refresh", PointerButton::Primary), 5.0, "UI: Refresh their status (merge)", END_STAGE);
                next!();
            }
            522 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let mine = self.pj_ut_projects().iter().find(|p| p["id"] == json!(cpid)).cloned().unwrap_or(Value::Null);
                let k = format!("pull:merge:{}", str_of(&mine["pulls"][0], "id"));
                wait!(crate::pullfix::can_merge(&mine["pulls"][0], false, false, 0).is_ok() && !self.pj.busy.contains(&cpid) && ut_still(&k), 20.0, "UI: with its checks passed it can be merged", END_STAGE);
                self.ut_check("UI: pull requests: one that can be merged is said on Home", super::pullsui::pull_needs(&mine).iter().any(|n| n.1.contains("can be merged")), String::new());
                wait!(self.ut_click(&k, PointerButton::Primary), 5.0, "UI: Merge", END_STAGE);
                next!();
            }
            523 => {
                wait!(ut_still("pull:merge:yes"), 10.0, "UI: Merge asks once", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_shoot("pull-merge.png");
                next!();
            }
            524 => {
                if self.ut.as_ref().unwrap().frames < 5 {
                    return;
                }
                wait!(self.ut_click("pull:merge:yes", PointerButton::Primary), 5.0, "UI: Yes, merge", END_STAGE);
                next!();
            }
            525 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let mine = self.pj_ut_projects().iter().find(|p| p["id"] == json!(cpid)).cloned().unwrap_or(Value::Null);
                wait!(mine["pulls"][0]["state"] == json!("merged") && !self.pj.busy.contains(&cpid), 30.0, "UI: Merge merges it on the host", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_check("UI: pull requests: Merge and one yes merge it on the host", mine["pulls"][0]["mergedBy"] == json!("owner"), mine["pulls"][0].to_string());
                self.ut_shoot("pull-merged.png");
                next!();
            }
            526 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                next!(182);
            }
            182 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let click = self.be.project_get(&cpid).map(|p| p["queue"]["mode"] == json!("click")).unwrap_or(false);
                wait!(click, 10.0, "UI: back to owner-click", END_STAGE);
                scroll_to("policy:proj:gitCommit:card", egui::Align::Center);
                wait!(self.ut_click("tab:rules", PointerButton::Primary), 5.0, "UI: Permissions tab", END_STAGE);
                next!(920);
            }
            183 => {
                wait!(ut_still("policy:proj:gitCommit") && probe_rect("policies:list").is_some(), 10.0, "UI: the Policies tab lists each policy with its effect and value", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: the Policies tab lists each policy with its effect and value ", true, String::new());
                self.ut_shoot("policies-tab.png");
                scroll_to("policy:proj:tools:card", egui::Align::Center);
                next!(900);
            }
            // how much the project's chats may do alone: a mode with one press, Auto+ with two, and back to what holds everywhere
            920 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let has = |s: &App| str_of(&s.be.project_get(&cpid).unwrap_or_default(), "begins").to_string();
                let step = self.ut.as_ref().unwrap().frames;
                if step < 30 {
                    return;
                }
                match (has(self).as_str(), self.pj.policies.get(&cpid).and_then(|v| v.as_ref()?.as_ref().ok().map(|v| str_of(&v["begins"], "own").to_string())).unwrap_or_default().as_str()) {
                    ("", "") if self.toast_good != "begins" => {
                        wait!(ut_still("begins:edits") && self.ut_click("begins:edits", PointerButton::Primary), 10.0, "UI: Permissions: a mode for the whole project", END_STAGE);
                        self.toast_good = "begins".into();
                    }
                    ("edits", "edits") => {
                        if self.inject.is_empty() && ut_still("begins:auto+") {
                            // (the first press only asks)
                            self.ut_click("begins:auto+", PointerButton::Primary);
                            next!(921);
                        }
                    }
                    _ => {
                        wait!(false, 12.0, "UI: Permissions: a mode for the whole project", END_STAGE);
                    }
                }
            }
            921 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                if self.ut.as_ref().unwrap().frames < 40 || !self.inject.is_empty() {
                    return;
                }
                let one = str_of(&self.be.project_get(&cpid).unwrap_or_default(), "begins") == "edits";
                self.ut_check("UI: Permissions: a project gets a mode of its own with one press, and the first press on Auto+ only asks", one, String::new());
                self.ut_shoot("permissions-project.png");
                self.ut_click("begins:auto+", PointerButton::Primary);
                next!(922);
            }
            922 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                wait!(str_of(&self.be.project_get(&cpid).unwrap_or_default(), "begins") == "auto+", 10.0, "UI: Permissions: the second press gives the project Auto+", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 || !self.inject.is_empty() {
                    return;
                }
                self.ut_check("UI: Permissions: the second press gives the project Auto+", true, String::new());
                wait!(ut_still("begins:all") && self.ut_click("begins:all", PointerButton::Primary), 10.0, "UI: Permissions: back to what holds for every chat", END_STAGE);
                next!(923);
            }
            923 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                wait!(self.be.project_get(&cpid).is_ok_and(|p| p["begins"].is_null()), 10.0, "UI: Permissions: back to what holds for every chat", END_STAGE);
                self.ut_check("UI: Permissions: back to what holds for every chat", true, String::new());
                self.toast_good.clear();
                scroll_to("policy:proj:gitCommit:card", egui::Align::Center);
                next!(183);
            }
            // Vabrik's own tools: one switch each, below the words
            900 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                let right = probe_rect("policies:list").map(|r| r.right() + 1.0).unwrap_or(0.0);
                let out: Vec<&str> = crate::toolbox::all().iter().map(|t| t.name).filter(|n| probe_rect(&format!("policy:proj:tools:{}", n)).is_none_or(|r| r.right() > right)).collect();
                self.ut_check("UI: the Policies tab has a switch for each of Vabrik's own tools, none cut off", out.is_empty(), format!("{:?}", out));
                wait!(self.ut_click("policy:proj:tools:subtitles", PointerButton::Primary), 5.0, "UI: the switch of one tool", END_STAGE);
                next!(901);
            }
            901 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let v = self.be.policy_effective(&cpid)["tools"].clone();
                wait!(v["subtitles"] == json!(false) && v["open_document"] == json!(true), 10.0, "UI: the owner switches one tool off", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_check("UI: the owner switches one of the tools off, and the others stay on", true, String::new());
                self.ut_shoot("policies-tools.png");
                scroll_to("policy:proj:onDecline:card", egui::Align::Center);
                next!(916);
            }
            // what a model declines: off, then on with a menu for who takes it over, and off again
            916 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let off = self.be.policy_effective(&cpid)["onDecline"]["on"] == json!(false) && probe_rect("policy:proj:onDecline:0").is_none();
                wait!(ut_still("policy:proj:onDecline") && self.ut_click("policy:proj:onDecline", PointerButton::Primary), 5.0, "UI: the switch for declined tasks", END_STAGE);
                self.ut_check("UI: declined tasks go to nobody until the owner says so", off, String::new());
                next!(917);
            }
            917 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let on = self.be.policy_effective(&cpid)["onDecline"]["on"] == json!(true);
                wait!(on && probe_rect("policy:proj:onDecline:0").is_some(), 10.0, "UI: switched on, a menu asks who takes a declined task over", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                let (card, menu) = (probe_rect("policy:proj:onDecline:card").unwrap_or(egui::Rect::NOTHING), probe_rect("policy:proj:onDecline:0").unwrap());
                self.ut_check("UI: switched on, a menu asks who takes a declined task over", card.contains_rect(menu) && probe_rect("policy:proj:onDecline:1").is_none(), format!("{:?} {:?}", card, menu));
                self.ut_shoot("policies-declined.png");
                wait!(self.ut_click("policy:proj:onDecline", PointerButton::Primary), 5.0, "UI: the switch for declined tasks, off again", END_STAGE);
                next!(918);
            }
            918 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                wait!(self.be.policy_effective(&cpid)["onDecline"]["on"] == json!(false), 10.0, "UI: declined tasks: off again", END_STAGE);
                scroll_to("policy:proj:gitCommit:card", egui::Align::Center);
                next!(902);
            }
            902 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                wait!(self.ut_click("policy:proj:gitCommit", PointerButton::Primary), 5.0, "UI: the git commit policy checkbox", END_STAGE);
                next!(184);
            }
            184 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let v = self.be.policies_view(Some(&cpid));
                let on = v["list"].as_array().map(|a| a.iter().any(|x| x["key"] == json!("gitCommit") && x["value"] == json!(true))).unwrap_or(false);
                wait!(on && v["log"].as_array().map(|a| !a.is_empty()).unwrap_or(false), 10.0, "UI: the owner turns a policy on; the change is logged", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_check("UI: the owner turns a policy on; the change is logged (who, when)", true, String::new());
                self.ut_shoot("policies-changed.png");
                let _ = self.be.project_policy_set(&cpid, "gitCommit", &json!(false));
                // a private-folder project: the cloud and network policies are locked
                let bf = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("private").join("prog");
                let _ = std::fs::create_dir_all(&bf);
                let r = self.be.project_create("Private", &bf.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), None);
                let bpid = r.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
                self.ut_check("UI: (setup) a project in a private folder (forced local-only)", !bpid.is_empty(), format!("{:?}", r.err()));
                let ut = self.ut.as_mut().unwrap();
                if ut.fx.len() < 4 {
                    ut.fx.resize(4, String::new());
                }
                ut.fx[3] = bpid;
                next!();
            }
            185 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                let bpid = self.ut.as_ref().unwrap().fx[3].clone();
                wait!(self.ut_click(&format!("proj:{}", bpid), PointerButton::Primary), 8.0, "UI: private project row", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            186 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                wait!(self.ut_click("tab:rules", PointerButton::Primary), 5.0, "UI: Policies tab (private project)", END_STAGE);
                next!();
            }
            187 => {
                wait!(self.pj.policies.get(&self.ut.as_ref().unwrap().fx[3]).is_some_and(|v| v.is_some()) && (probe_rect("policies:locked").is_some() || ut_still("policies:locked")), 10.0, "UI: locked policies show greyed with their reason", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                let bpid = self.ut.as_ref().unwrap().fx[3].clone();
                let v = self.be.policies_view(Some(&bpid));
                self.ut_check("UI: locked policies show greyed with the reason that the folder stays on this PC", v["locked"] == json!(true) && str_of(&v, "lockReason") == crate::policies::LOCK_REASON, v["lockReason"].to_string());
                self.ut_shoot("policies-locked.png");
                // a declined task for Reassign
                let (cpid, asid) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[0].clone());
                let ctx = crate::arch::ToolCtx::lead(&self.be, &cpid, &asid);
                let be = self.be.clone();
                std::thread::spawn(move || be.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "decliner", "task": "@refuse write ui-reassigned.txt"})));
                next!();
            }
            188 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let sub = self.be.project_get(&cpid).ok().and_then(|p| p["refused"].as_array().and_then(|a| a.iter().rev().find(|x| x["role"] == json!("decliner")).map(|x| str_of(x, "sub").to_string()))).unwrap_or_default();
                wait!(!sub.is_empty(), 40.0, "UI: (setup) the role declined", END_STAGE);
                wait!(self.ut_click(&format!("proj:{}", cpid), PointerButton::Primary), 5.0, "UI: cloud project row (reassign)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                self.ut.as_mut().unwrap().fx[1] = sub;
                next!();
            }
            189 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                wait!(self.ut_click("tab:sessions", PointerButton::Primary), 5.0, "UI: Sessions & refusals tab", END_STAGE);
                let sub = self.ut.as_ref().unwrap().fx[1].clone();
                scroll_to(&format!("reassign:{}", sub), egui::Align::Center);
                next!();
            }
            190 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                let sub = self.ut.as_ref().unwrap().fx[1].clone();
                wait!(ut_still(&format!("reassign:{}", sub)) && self.ut_click(&format!("reassign:{}", sub), PointerButton::Primary), 13.0, "UI: Reassign on the declined task", END_STAGE);
                next!();
            }
            191 => {
                wait!(self.pj.reassign.is_some() && probe_rect("reassign:refusal").is_some() && probe_rect("reassign:go").is_some(), 8.0, "UI: Reassign shows the refusal first, then the role and the brief", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: Reassign (owner only) shows the refusal first, then a role picker and the editable brief", true, String::new());
                if let Some(d) = self.pj.reassign.as_mut() {
                    d.role = "coder".into();
                    d.brief = "@write ui-reassigned.txt by the owner's choice".into();
                }
                self.ut.as_mut().unwrap().frames = 0;
                next!();
            }
            192 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_shoot("reassign-dialog.png");
                next!();
            }
            193 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                wait!(ut_still("reassign:go") && self.ut_click("reassign:go", PointerButton::Primary), 10.0, "UI: Reassign button in the dialog", END_STAGE);
                next!();
            }
            194 => {
                let (cpid, sub) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[1].clone());
                let p = self.be.project_get(&cpid).unwrap_or(json!({}));
                let rec = p["refused"].as_array().and_then(|a| a.iter().find(|x| x["sub"] == json!(sub)).cloned()).unwrap_or(json!({}));
                let dec = p["decisions"].as_array().map(|a| a.iter().any(|d| d["kind"] == json!("reassign") && str_of(d, "decision").starts_with("reassigned by owner"))).unwrap_or(false);
                wait!(self.pj.reassign.is_none() && rec["reassigned"][0]["by"] == json!("owner") && dec, 15.0, "UI: Reassign is recorded on the refusal and in the decisions log", END_STAGE);
                let done = p["subs"].as_array().map(|a| a.iter().any(|s| s["role"] == json!("coder") && str_of(s, "task").contains("ui-reassigned.txt") && s["status"] == json!("done"))).unwrap_or(false);
                wait!(done, 60.0, "UI: the reassigned role does the task", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: Reassign by the owner is recorded (\"reassigned by owner\") and the chosen role does the task", true, String::new());
                scroll_to(&format!("reassign:{}", sub), egui::Align::Center);
                next!();
            }
            195 => {
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                self.ut_shoot("reassign-done.png");
                next!(EXT_STAGE);
            }
            // ---------------------------------------------------------------- egress, scoreboard, long runs (extui.rs)
            EXT_STAGE => {
                let ut = self.ut.as_mut().unwrap();
                if ut.fx.len() < 10 {
                    ut.fx.resize(10, String::new());
                }
                let cpid = ut.s1.clone();
                wait!(self.ut_click(&format!("proj:{}", cpid), PointerButton::Primary), 8.0, "UI: cloud project row (egress)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            201 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                wait!(self.ut_click("tab:egress", PointerButton::Primary), 5.0, "UI: Egress tab", END_STAGE);
                next!();
            }
            202 => {
                wait!(probe_rect("egress:permits").is_some() && probe_rect("egress:instr").is_some(), 10.0, "UI: the Egress tab leads to the switches and shows the instruction files", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: the Egress tab leads to the switches, and shows the instruction files the CLIs may load, and the log", probe_rect("egress:permits").is_some(), String::new());
                self.ut_shoot("egress-tab.png");
                // a send carrying a token: the secrets card
                let (cpid, asid) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[0].clone());
                let ctx = crate::arch::ToolCtx::lead(&self.be, &cpid, &asid);
                let be = self.be.clone();
                let tok = format!("ghp_{}", "Ui7xK2m9PL4rT8wZb3NcV5yH1jD6fG0sA2eR");
                std::thread::spawn(move || be.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": format!("@say ui secrets\ntoken {}", tok)})));
                next!();
            }
            203 => {
                let found = {
                    let c = self.be.lock();
                    c.lives.values().find_map(|l| l.pending.iter().find(|(r, _)| r.starts_with("sec-")).map(|(r, _)| (l.id.clone().unwrap_or_default(), r.clone())))
                };
                wait!(found.is_some(), 40.0, "UI: (setup) a send with a token waits for the owner", END_STAGE);
                let (sid, req) = found.unwrap();
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let sub = self.be.project_get(&cpid).ok().and_then(|p| p["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["sid"] == json!(sid)).map(|s| str_of(s, "id").to_string()))).unwrap_or_default();
                let ut = self.ut.as_mut().unwrap();
                ut.fx[5] = req;
                ut.fx[6] = sub.clone();
                self.select(&sub);
                next!();
            }
            204 => {
                let req = self.ut.as_ref().unwrap().fx[5].clone();
                wait!(probe_rect(&format!("secrets:{}", req)).is_some(), 20.0, "UI: the secrets card shows on the sub-agent's page", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: the secrets card names the provider and the masked match, with Keep blocked / Allow once / False positive (this project)", probe_rect(&format!("allow:{}", req)).is_some() && probe_rect(&format!("always:{}", req)).is_some() && probe_rect(&format!("deny:{}", req)).is_some(), String::new());
                self.ut_shoot("egress-secrets-card.png");
                next!();
            }
            205 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                let req = self.ut.as_ref().unwrap().fx[5].clone();
                wait!(ut_still(&format!("deny:{}", req)) && self.ut_click(&format!("deny:{}", req), PointerButton::Primary), 10.0, "UI: Keep blocked button", END_STAGE);
                next!();
            }
            206 => {
                let (cpid, sub) = (self.ut.as_ref().unwrap().s1.clone(), self.ut.as_ref().unwrap().fx[6].clone());
                let p = self.be.project_get(&cpid).unwrap_or(json!({}));
                let blocked = p["egress"].as_array().map(|a| a.iter().any(|e| e["sub"] == json!(sub) && e["decision"] == json!("blocked"))).unwrap_or(false);
                let st = p["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).map(|s| str_of(s, "status").to_string())).unwrap_or_default();
                wait!(blocked && !matches!(st.as_str(), "working" | "queued" | "waiting"), 30.0, "UI: Keep blocked: the send is refused and logged as blocked", END_STAGE);
                self.ut_check("UI: Keep blocked on the card: nothing is sent, the egress log says blocked", true, String::new());
                wait!(self.ut_click(&format!("proj:{}", cpid), PointerButton::Primary), 8.0, "UI: cloud project row (egress log)", END_STAGE);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            207 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                wait!(self.ut_click("tab:egress", PointerButton::Primary), 5.0, "UI: Egress tab (log)", END_STAGE);
                next!();
            }
            208 => {
                if self.pj.tab != super::projui::Tab::Rules {
                    wait!(ut_still("egress:check:0"), 10.0, "UI: the egress log shows each send's check", END_STAGE);
                    if self.ut.as_ref().unwrap().frames < 30 {
                        return;
                    }
                    self.ut_shoot("egress-log.png");
                }
                self.pj.tab = super::projui::Tab::Rules;
                wait!(ut_still("egress:switch:claude") && self.ut_click("egress:switch:claude", PointerButton::Primary), 10.0, "UI: Permissions: Stop sending beside Claude", END_STAGE);
                next!();
            }
            209 => {
                let cpid = self.ut.as_ref().unwrap().s1.clone();
                let off = self.be.project_get(&cpid).map(|p| p["egressOff"]["claude"] == json!(true)).unwrap_or(false);
                wait!(off, 10.0, "UI: Stop sending cuts Claude off for the project", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: Stop sending cuts Claude off for this project, and the page says so", true, String::new());
                self.ut_shoot("egress-switch-off.png");
                let _ = self.be.project_provider_switch(&cpid, "claude", false);
                next!();
            }
            210 => {
                // a project for the scoreboard: one Claude writer and the shipped example test pack
                let dir = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("scorepack");
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("README.txt"), "score project (UI test)\n");
                for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
                    let _ = crate::chain::git(&self.be.cfg, a, &dir);
                }
                let r = self.be.project_create("Score", &dir.to_string_lossy(), &json!({"provider": "claude", "id": "claude-opus-5-5"}), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})));
                let spid = r.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
                let rr = self.be.project_set_roster(&spid, &[json!({"name": "coder", "model": {"provider": "claude", "id": "claude-sonnet-5-5"}, "maxCopies": 2, "permission": "write", "job": "writes code"})]);
                self.ut_check("UI: (setup) a project with one Claude writer for the test pack", !spid.is_empty() && rr.is_ok(), format!("{:?} {:?}", r.err(), rr.err()));
                self.ut.as_mut().unwrap().fx[7] = spid;
                next!();
            }
            211 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                let spid = self.ut.as_ref().unwrap().fx[7].clone();
                wait!(self.pj.projects.iter().any(|p| p["id"] == json!(spid)), 8.0, "UI: the Score project is listed", END_STAGE);
                self.select(&spid);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            212 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                wait!(self.ut_click("tab:team", PointerButton::Primary), 5.0, "UI: Team tab", END_STAGE);
                next!();
            }
            213 => {
                scroll_to("testpack:run", egui::Align::Center);
                wait!(ut_still("testpack:run"), 10.0, "UI: Try this roster on a test pack button", END_STAGE);
                next!();
            }
            214 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                wait!(ut_still("testpack:run") && self.ut_click("testpack:run", PointerButton::Primary), 10.0, "UI: Try this roster on a test pack button", END_STAGE);
                next!();
            }
            215 => {
                let spid = self.ut.as_ref().unwrap().fx[7].clone();
                let done = self.pj.ext.pack_result.get(&spid).cloned();
                wait!(done.is_some(), 150.0, "UI: Try this roster on a test pack runs the pack", END_STAGE);
                let r = done.unwrap();
                let run = str_of(&r, "run").to_string();
                let n = self.pj.ext.records.iter().filter(|x| x["run"] == json!(run) && x["source"] == json!("test-pack")).count();
                self.ut_check("UI: Try this roster on a test pack: 3 of 3 example tasks pass and land on the scoreboard", r["passed"] == json!(3) && r["total"] == json!(3) && n == 3, format!("{} {}", r["passed"], n));
                scroll_to("testpack:status", egui::Align::Center);
                next!();
            }
            216 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_shoot("score-testpack.png");
                scroll_to("tab:score", egui::Align::Center);
                next!();
            }
            217 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                wait!(self.ut_click("tab:score", PointerButton::Primary), 5.0, "UI: Score tab", END_STAGE);
                next!();
            }
            218 => {
                wait!(probe_rect("score:table").is_some() && !self.pj.ext.records.is_empty(), 10.0, "UI: the Score tab shows the scoreboard", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                let spid = self.ut.as_ref().unwrap().fx[7].clone();
                let tb = crate::score::table(&self.pj.ext.records, Some(&spid));
                self.ut_check("UI: the Score tab (this project) shows pass rate, sample count, confidence, typical time and cost per model and kind", tb.iter().any(|r| r["n"].as_u64().unwrap_or(0) >= 2), format!("{:?}", tb));
                self.ut_shoot("score-tab.png");
                wait!(ut_still("score:all") && self.ut_click("score:all", PointerButton::Primary), 10.0, "UI: All projects button", END_STAGE);
                next!();
            }
            219 => {
                wait!(self.pj.ext.score_all, 5.0, "UI: the Score tab switches to all projects", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: the Score tab switches between this project and all projects", true, String::new());
                self.ut_shoot("score-all.png");
                wait!(self.ut_click("tab:team", PointerButton::Primary), 5.0, "UI: Team tab (suggest)", END_STAGE);
                next!();
            }
            220 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                scroll_to("suggest:0", egui::Align::Center);
                wait!(probe_rect("suggest:0").is_some(), 5.0, "UI: the roster's suggest menu", END_STAGE);
                next!();
            }
            221 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                wait!(ut_still("suggest:0") && self.ut_click("suggest:0", PointerButton::Primary), 10.0, "UI: the roster's suggest menu", END_STAGE);
                next!();
            }
            222 => {
                wait!(ut_still("suggest:0:0"), 8.0, "UI: suggest lists models for the role's kind", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                self.ut_check("UI: the roster's suggest menu ranks models for the role's kind (measured first, priors labelled)", true, String::new());
                self.ut_shoot("score-suggest.png");
                self.ut_key(Key::Escape, Modifiers::NONE);
                // the owner goes away; a task finishes meanwhile
                let spid = self.ut.as_ref().unwrap().fx[7].clone();
                self.be.runs_presence(false);
                let s = self.be.project_session_new(&spid);
                let sid = s.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
                let ctx = crate::arch::ToolCtx::lead(&self.be, &spid, &sid);
                let be = self.be.clone();
                std::thread::spawn(move || {
                    let add = be.run_tool_as(&ctx, &json!({"tool": "board_add", "title": "Overnight task", "role": "coder", "done": "the file exists"}));
                    let tid = str_of(&add, "text").split_whitespace().nth(1).unwrap_or("").to_string();
                    let _ = be.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": "@write overnight.txt done while you were away", "board_id": tid, "done": "the file exists"}));
                    let _ = be.run_tool_as(&ctx, &json!({"tool": "sign_off", "summary": "accepted", "tasks": [tid]}));
                });
                next!();
            }
            223 => {
                let spid = self.ut.as_ref().unwrap().fx[7].clone();
                let done = self.be.project_get(&spid).map(|p| p["board"].as_array().map(|a| a.iter().any(|t| t["title"] == json!("Overnight task") && t["status"] == json!("done"))).unwrap_or(false)).unwrap_or(false);
                wait!(done, 60.0, "UI: (setup) a task finished while the owner was away", END_STAGE);
                self.be.runs_presence(true);
                next!();
            }
            224 => {
                wait!(self.pj.ext.morning.is_some() && probe_rect("morning").is_some(), 10.0, "UI: the morning summary opens when the owner is back", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                let m = self.pj.ext.morning.clone().unwrap_or(json!({}));
                self.ut_check("UI: the morning summary lists done / waiting for you / failed with links", m["done"].as_array().map(|a| !a.is_empty()).unwrap_or(false) && probe_rect("morning:done:0").is_some(), m.to_string());
                self.ut_shoot("resume-morning.png");
                wait!(ut_still("morning:done:0") && self.ut_click("morning:done:0", PointerButton::Primary), 10.0, "UI: a link in the morning summary", END_STAGE);
                next!();
            }
            225 => {
                let spid = self.ut.as_ref().unwrap().fx[7].clone();
                wait!(self.pj.tab == super::projui::Tab::Board && self.pj.board_sel.is_some() && self.cur_proj().as_deref() == Some(spid.as_str()), 8.0, "UI: a morning summary link opens the task on its project's board", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_check("UI: a morning summary link opens the task on its project's board", true, String::new());
                self.ut_shoot("resume-link.png");
                self.pj.ext.morning = None;
                let _ = self.be.runs_dismiss_summary();
                scroll_to("tab:rules", egui::Align::Center);
                next!();
            }
            226 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.set_open("devices");
                next!();
            }
            227 => {
                // below the policies list: scrolled into view first (an off-screen widget registers no probe)
                if self.ut.as_ref().unwrap().frames == 1 {
                    scroll_to("runs:section", egui::Align::Center);
                }
                wait!(probe_rect("runs:section").is_some(), 10.0, "UI: the Long runs settings", END_STAGE);
                next!();
            }
            228 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_shoot("resume-settings.png");
                wait!(ut_still("runs:keepAwake") && self.ut_click("runs:keepAwake", PointerButton::Primary), 10.0, "UI: Keep the PC awake checkbox", END_STAGE);
                next!();
            }
            229 => {
                wait!(self.be.runs_settings()["keepAwake"] == json!(true), 8.0, "UI: Keep the PC awake is saved", END_STAGE);
                self.ut_check("UI: Long runs: the owner turns keep-awake on (resume on open, pause on sleep, keep awake)", true, String::new());
                let _ = self.be.runs_set("keepAwake", &json!(false));
                self.set_close();
                self.be.power_event("suspend");
                next!();
            }
            230 => {
                wait!(self.pj.ext.runs["paused"] == json!(true), 8.0, "UI: a sleep pauses the run and Long runs says so", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: Windows going to sleep pauses the run; the Long runs box says so", true, String::new());
                self.ut_shoot("resume-paused.png");
                unsafe { std::env::set_var("QD_RESUME_SETTLE_MS", "100") };
                self.be.power_event("resume");
                next!();
            }
            231 => {
                wait!(self.pj.ext.runs["paused"] == json!(false), 10.0, "UI: on wake the run continues", END_STAGE);
                self.ut_check("UI: on wake the run continues (not paused)", true, String::new());
                self.be.runs_presence(true);
                self.pj.ext.morning = None;
                next!(PB_STAGE);
            }
            // ---------------------------------------------------------------- playbooks (pbui.rs, playbooks.rs)
            PB_STAGE => {
                let ut = self.ut.as_mut().unwrap();
                if ut.fx.len() < 16 {
                    ut.fx.resize(16, String::new());
                }
                let dir = PathBuf::from(&ut.proj2).with_file_name("pbsrc");
                let _ = std::fs::create_dir_all(dir.join("docs"));
                let r = self.be.project_create("PB source", &dir.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), None);
                let spid = r.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
                let rr = self.be.project_set_roster(&spid, &[
                    json!({"name": "coder", "model": {"provider": "local", "id": "fake-endpoint"}, "maxCopies": 1, "permission": "write", "job": "writes code in its worktree"}),
                    json!({"name": "judge", "model": {"provider": "local", "id": "fake-endpoint"}, "maxCopies": 2, "permission": "read", "job": "reviews diffs; ends with a VERDICT line"}),
                ]);
                let _ = self.be.project_tests_set(&spid, &format!("set GH_TOKEN=ghp_{} && python check.py", "Ui7pB2m9PL4rT8wZb3NcV5yH1jD6fG0sA2eQ"), 120);
                let _ = self.be.project_contract_set(&spid, "coder", "builds and its tests pass", &["Files changed".to_string(), "Tests run".to_string()]);
                let _ = self.be.project_policy_set(&spid, "gitCommit", &json!(true));
                let _ = self.be.add_rule(&spid, json!({"role": "coder", "kind": "command", "command": "python check.py", "label": "the coder running exactly `python check.py`"}), "owner");
                self.ut_check("UI: (setup) a project with a roster, a contract, a policy, a command rule and a test command holding a token", !spid.is_empty() && rr.is_ok(), format!("{:?} {:?}", r.err(), rr.err()));
                self.ut.as_mut().unwrap().fx[10] = spid;
                next!();
            }
            241 => {
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                let spid = self.ut.as_ref().unwrap().fx[10].clone();
                wait!(self.pj.projects.iter().any(|p| p["id"] == json!(spid)), 8.0, "UI: the playbook source project is listed", END_STAGE);
                self.select(&spid);
                self.scroll_probe = Some("projtop".into());
                next!();
            }
            242 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                wait!(self.ut_click("tab:settings", PointerButton::Primary), 5.0, "UI: the project's Settings (playbooks)", END_STAGE);
                next!();
            }
            243 => {
                if self.ut.as_ref().unwrap().frames == 1 {
                    scroll_to("pb:name", egui::Align::Center);
                }
                wait!(ut_still("pb:name") && probe_rect("pb:save").is_some(), 10.0, "UI: the Team tab shows the Playbooks box", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_click("pb:name", PointerButton::Primary);
                self.ut_text("UI team");
                self.ut_click("pb:desc", PointerButton::Primary);
                self.ut_text("two roles on the test card");
                next!();
            }
            244 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                wait!(ut_still("pb:save") && self.ut_click("pb:save", PointerButton::Primary), 10.0, "UI: Save as playbook button", END_STAGE);
                next!();
            }
            245 => {
                let entry = self.pj.pb.list.iter().find(|p| p["name"] == json!("UI team")).cloned();
                wait!(entry.is_some() && self.pj.pb.msg.is_some(), 10.0, "UI: Save as playbook writes the file and lists it", END_STAGE);
                let file = crate::playbooks::dir(&self.be.cfg).join(str_of(entry.as_ref().unwrap(), "file"));
                let text = std::fs::read_to_string(&file).unwrap_or_default();
                let v: Value = serde_json::from_str(&text).unwrap_or(json!({}));
                let msg = self.pj.pb.msg.clone().unwrap_or_default().0;
                self.ut_check(
                    "UI: Save as playbook: the file has the roster, contract, policy and rule; the test command with a token is left out and the window says so",
                    v["roster"].as_array().map(|a| a.len()) == Some(2) && v["contracts"]["coder"]["done"] == json!("builds and its tests pass") && v["policies"]["gitCommit"] == json!(true)
                        && v["rules"].as_array().map(|a| a.iter().any(|r| r["command"] == json!("python check.py"))).unwrap_or(false) && !text.contains("ghp_") && v["tests"].is_null() && msg.contains("Left out because it looks like a secret: tests.cmd"),
                    format!("{} :: {}", msg, text.chars().take(300).collect::<String>()),
                );
                scroll_to("pb:msg", egui::Align::Center);
                next!();
            }
            246 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_shoot("playbook-save.png");
                next!();
            }
            247 => {
                let share = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("pbshare");
                let _ = std::fs::create_dir_all(&share);
                let out = share.join("ui-team.json");
                self.pj.pb.selected = "UI team".into();
                self.ut.as_mut().unwrap().fx[11] = out.to_string_lossy().into_owned();
                wait!(ut_still("pb:exportpath") && self.ut_click("pb:exportpath", PointerButton::Primary), 10.0, "UI: the export path box", END_STAGE);
                self.ut_text(&out.to_string_lossy());
                next!();
            }
            248 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                wait!(ut_still("pb:export") && self.ut_click("pb:export", PointerButton::Primary), 10.0, "UI: Export button", END_STAGE);
                next!();
            }
            249 => {
                let out = PathBuf::from(&self.ut.as_ref().unwrap().fx[11]);
                let msg = self.pj.pb.msg.clone().unwrap_or_default();
                wait!(out.is_file() && msg.0.starts_with("Exported"), 10.0, "UI: Export writes the file", END_STAGE);
                let v = crate::util::read_json(&out).unwrap_or(json!({}));
                self.ut_check("UI: Export writes the playbook to the file the owner typed (format, name, roster; no token)", v["format"] == json!("vabrik-playbook") && v["name"] == json!("UI team") && v["roster"].as_array().map(|a| a.len()) == Some(2) && !v.to_string().contains("ghp_"), msg.0);
                // two files to import: one shared by someone (with a field Vabrik does not know), one carrying a token
                let share = out.parent().unwrap().to_path_buf();
                let _ = std::fs::write(share.join("shared.json"), json!({"format": "vabrik-playbook", "version": 1, "name": "Shared crew", "description": "a reader and a coder", "apiKey": "not-a-real-field",
                    "architect": {"provider": "local", "id": "fake-endpoint"}, "roster": [{"name": "reader", "model": {"provider": "local", "id": "fake-endpoint"}, "maxCopies": 3, "permission": "read", "job": "reads"}, {"name": "coder", "model": {"provider": "local", "id": "fake-endpoint"}, "permission": "write", "job": "writes"}],
                    "flow": ["readers map the code", "coder writes", "architect signs off after tests"]}).to_string());
                let _ = std::fs::write(share.join("leak.json"), json!({"format": "vabrik-playbook", "version": 1, "name": "Leaky", "architect": {"provider": "local", "id": "fake-endpoint"},
                    "roster": [{"name": "coder", "model": {"provider": "local", "id": "fake-endpoint"}, "job": format!("use AKIA{} for the bucket", "Q3ZT7XKD4MBN2P6W")}]}).to_string());
                wait!(ut_still("pb:importpath") && self.ut_click("pb:importpath", PointerButton::Primary), 10.0, "UI: the import path box", END_STAGE);
                self.ut_text(&share.join("shared.json").to_string_lossy());
                next!();
            }
            250 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                wait!(ut_still("pb:import") && self.ut_click("pb:import", PointerButton::Primary), 10.0, "UI: Import button", END_STAGE);
                next!();
            }
            251 => {
                let msg = self.pj.pb.msg.clone().unwrap_or_default();
                wait!(self.pj.pb.list.iter().any(|p| p["name"] == json!("Shared crew")) && msg.0.starts_with("Imported"), 10.0, "UI: Import adds the playbook", END_STAGE);
                self.ut_check("UI: Import adds the shared playbook and names the field it did not take in", msg.0.contains("apiKey") && !msg.1, msg.0.clone());
                let share = PathBuf::from(&self.ut.as_ref().unwrap().fx[11]).parent().unwrap().to_path_buf();
                self.pj.pb.import_path.clear();
                wait!(ut_still("pb:importpath") && self.ut_click("pb:importpath", PointerButton::Primary), 10.0, "UI: the import path box (second file)", END_STAGE);
                self.ut_text(&share.join("leak.json").to_string_lossy());
                next!();
            }
            252 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                wait!(ut_still("pb:import") && self.ut_click("pb:import", PointerButton::Primary), 10.0, "UI: Import button (second file)", END_STAGE);
                next!();
            }
            253 => {
                let msg = self.pj.pb.msg.clone().unwrap_or_default();
                wait!(msg.1 && msg.0.starts_with("Not imported"), 10.0, &format!("UI: Import refuses a file that carries a secret ({})", msg.0), END_STAGE);
                self.ut_check("UI: Import refuses a playbook that carries a secret, shows only a masked match, and does not list it", msg.0.contains("roster[0].job looks like a secret") && !msg.0.contains("Q3ZT7XKD4MBN2P6W") && !self.pj.pb.list.iter().any(|p| p["name"] == json!("Leaky")), msg.0.clone());
                scroll_to("pb:msg", egui::Align::Center);
                next!();
            }
            254 => {
                if self.ut.as_ref().unwrap().frames < 40 {
                    return;
                }
                self.ut_shoot("playbook-import.png");
                next!();
            }
            255 => {
                // the New project dialog lists the playbooks
                wait!(ut_still("newproject") && self.ut_click("newproject", PointerButton::Primary), 10.0, "UI: + New project (playbook list)", END_STAGE);
                next!();
            }
            256 => {
                wait!(self.pj.dlg.is_some() && probe_rect("np:playbook").is_some(), 8.0, "UI: the New project dialog has a Playbook list", END_STAGE);
                if let Some(d) = self.pj.dlg.as_mut() {
                    d.playbook = "Claude architect + local workers".into();
                }
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                self.ut_check("UI: the New project dialog offers the playbooks; picking one shows its team and replaces the architect and boundary pickers", probe_rect("np:orch").is_none(), String::new());
                self.ut_shoot("playbook-dialog.png");
                next!();
            }
            257 => {
                if self.ut.as_ref().unwrap().frames < 10 {
                    return;
                }
                self.pj.dlg = None;
                // a new project from a playbook in two clicks: the sidebar's Playbook menu, then the playbook
                let dir = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("pbnew");
                let _ = std::fs::create_dir_all(&dir);
                self.folder = dir.to_string_lossy().into_owned();
                self.ut.as_mut().unwrap().fx[12] = self.folder.clone();
                next!();
            }
            258 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                wait!(ut_still("pbnew") && self.ut_click("pbnew", PointerButton::Primary), 10.0, "UI: the sidebar's Playbook menu (click 1)", END_STAGE);
                next!();
            }
            259 => {
                let i = self.pb_valid().iter().position(|p| p["name"] == json!("Local only (Qwen executor + Glimmer judge)")).unwrap_or(99);
                wait!(probe_rect(&format!("pbnew:{}", i)).is_some(), 8.0, "UI: the Playbook menu lists the starters", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 15 {
                    return;
                }
                self.ut_click(&format!("pbnew:{}", i), PointerButton::Primary);
                next!();
            }
            260 => {
                let folder = self.ut.as_ref().unwrap().fx[12].clone();
                let made = self.pj.projects.iter().find(|p| p["folder"] == json!(folder) && p["playbook"]["name"] == json!("Local only (Qwen executor + Glimmer judge)")).cloned();
                wait!(made.is_some() && self.cur_proj().as_deref() == made.as_ref().map(|p| str_of(p, "id")), 15.0, "UI: two clicks make the project from the playbook and open it", END_STAGE);
                let p = made.unwrap();
                let names: Vec<String> = p["roster"].as_array().map(|a| a.iter().map(|r| format!("{}:{}", str_of(r, "name"), str_of(&r["model"], "id"))).collect()).unwrap_or_default();
                self.ut_check(
                    "UI: two clicks (Playbook menu, \"Local only\") make a project named after the folder with the playbook's team; the models not on this PC are replaced and the report says so",
                    p["name"] == json!("pbnew") && names == vec!["coder:fake-endpoint", "judge:fake-endpoint"] && p["playbook"]["report"]["substituted"].as_array().map(|a| !a.is_empty()).unwrap_or(false) && p["contracts"]["judge"].is_object(),
                    format!("{:?} {}", names, p["playbook"]["report"]),
                );
                self.ut.as_mut().unwrap().fx[13] = str_of(&p, "id").to_string();
                self.pj.tab = super::projui::Tab::Settings;
                next!();
            }
            261 => {
                if self.ut.as_ref().unwrap().frames == 20 {
                    scroll_to("pb:report", egui::Align::Center);
                }
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(ut_still("pb:report"), 8.0, "UI: the Team tab shows what the playbook set and replaced", END_STAGE);
                self.ut_shoot("playbook-new.png");
                next!();
            }
            262 => {
                if self.ut.as_ref().unwrap().frames == 1 {
                    scroll_to("pb:apply", egui::Align::Center);
                }
                if self.ut.as_ref().unwrap().frames < 30 {
                    return;
                }
                wait!(ut_still("pb:apply") && self.ut_click("pb:apply", PointerButton::Primary), 10.0, "UI: Apply playbook menu", END_STAGE);
                next!();
            }
            263 => {
                let i = self.pb_valid().iter().position(|p| p["name"] == json!("Shared crew")).unwrap_or(99);
                wait!(probe_rect(&format!("pb:apply:{}", i)).is_some(), 8.0, "UI: the Apply menu lists the imported playbook", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 15 {
                    return;
                }
                self.ut_click(&format!("pb:apply:{}", i), PointerButton::Primary);
                next!();
            }
            264 => {
                // (it asks first: a team is replaced)
                wait!(self.pj.pb.sure.is_none() || (self.inject.is_empty() && ut_still("pb:sure:yes") && self.ut_click("pb:sure:yes", PointerButton::Primary), false).1, 10.0, "UI: Apply playbook asks before it replaces the team", END_STAGE);
                let pid = self.ut.as_ref().unwrap().fx[13].clone();
                let p = self.proj(&pid).cloned().unwrap_or(json!({}));
                // the project event can arrive before the apply call has rewritten the architect's memory file
                let mem = std::fs::read_to_string(crate::board::memory_file(&self.be.cfg, &pid)).unwrap_or_default();
                wait!(p["playbook"]["name"] == json!("Shared crew") && !self.pj.pb.busy && mem.contains("Shared crew"), 10.0, "UI: Apply playbook on an existing project", END_STAGE);
                let names: Vec<String> = p["roster"].as_array().map(|a| a.iter().map(|r| str_of(r, "name").to_string()).collect()).unwrap_or_default();
                self.ut_check("UI: Apply playbook replaces the team (reader x3, coder) and gives the architect the playbook's flow", names == vec!["reader", "coder"] && p["roster"][0]["maxCopies"] == json!(3) && mem.contains("1. readers map the code"), format!("{:?} {}", names, mem.chars().take(200).collect::<String>()));
                next!();
            }
            265 => {
                if self.ut.as_ref().unwrap().frames == 20 {
                    scroll_to("pb:report", egui::Align::Center);
                }
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                self.ut_shoot("playbook-apply.png");
                // a folder under a local-only root (the private folders)
                let dir = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("private").join("pbprog");
                let _ = std::fs::create_dir_all(&dir);
                self.folder = dir.to_string_lossy().into_owned();
                self.ut.as_mut().unwrap().fx[14] = self.folder.clone();
                next!();
            }
            266 => {
                if self.ut.as_ref().unwrap().frames < 20 {
                    return;
                }
                wait!(ut_still("pbnew") && self.ut_click("pbnew", PointerButton::Primary), 10.0, "UI: the Playbook menu (locked folder)", END_STAGE);
                next!();
            }
            267 => {
                let i = self.pb_valid().iter().position(|p| p["name"] == json!("Mixed cloud (Claude architect, Gemini designer, local coder)")).unwrap_or(99);
                wait!(probe_rect(&format!("pbnew:{}", i)).is_some(), 8.0, "UI: the Playbook menu lists Mixed cloud", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 15 {
                    return;
                }
                self.ut_click(&format!("pbnew:{}", i), PointerButton::Primary);
                next!();
            }
            268 => {
                let folder = self.ut.as_ref().unwrap().fx[14].clone();
                let made = self.pj.projects.iter().find(|p| p["folder"] == json!(folder)).cloned();
                wait!(made.is_some() && self.cur_proj().as_deref() == made.as_ref().map(|p| str_of(p, "id")), 15.0, "UI: a project from the cloud playbook on a locked folder", END_STAGE);
                let p = made.unwrap();
                let rep = p["playbook"]["report"].to_string();
                let cloud = p["roster"].as_array().map(|a| a.iter().any(|r| r["model"]["provider"] != json!("local"))).unwrap_or(true);
                self.ut_check(
                    "UI: \"Mixed cloud\" on a folder under a local-only root: the project stays local-only, the architect is local, the Gemini designer is left out, each shown",
                    p["boundary"]["mode"] == json!("local-only") && p["architect"]["provider"] == json!("local") && !cloud && rep.contains("role \\\"designer\\\" left out") && rep.contains("the project does too"),
                    rep.chars().take(400).collect::<String>(),
                );
                self.ut.as_mut().unwrap().fx[15] = str_of(&p, "id").to_string();
                self.pj.tab = super::projui::Tab::Settings;
                next!();
            }
            269 => {
                if self.ut.as_ref().unwrap().frames == 20 {
                    scroll_to("pb:apply", egui::Align::Center);
                }
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                wait!(ut_still("pb:apply") && self.ut_click("pb:apply", PointerButton::Primary), 10.0, "UI: Apply playbook menu (locked folder)", END_STAGE);
                next!();
            }
            270 => {
                let i = self.pb_valid().iter().position(|p| p["name"] == json!("UI team")).unwrap_or(99);
                wait!(probe_rect(&format!("pb:apply:{}", i)).is_some(), 8.0, "UI: the Apply menu lists the saved playbook", END_STAGE);
                if self.ut.as_ref().unwrap().frames < 15 {
                    return;
                }
                self.ut_click(&format!("pb:apply:{}", i), PointerButton::Primary);
                next!();
            }
            271 => {
                // (it asks first: a team is replaced)
                wait!(self.pj.pb.sure.is_none() || (self.inject.is_empty() && ut_still("pb:sure:yes") && self.ut_click("pb:sure:yes", PointerButton::Primary), false).1, 10.0, "UI: Apply playbook asks before it replaces the team", END_STAGE);
                let pid = self.ut.as_ref().unwrap().fx[15].clone();
                let p = self.proj(&pid).cloned().unwrap_or(json!({}));
                wait!(p["playbook"]["name"] == json!("UI team") && !self.pj.pb.busy && p["playbook"]["report"].is_object(), 10.0, "UI: Apply on the locked folder", END_STAGE);
                let pol = self.be.policy_effective(&pid);
                let rep = p["playbook"]["report"].to_string();
                let cmd_rule = p["rules"].as_array().map(|a| a.iter().any(|r| r["kind"] == json!("command"))).unwrap_or(false);
                self.ut_check(
                    "UI: applying a playbook that turns git commit on and adds a command rule to a locked folder does neither, and says why",
                    pol["gitCommit"] != json!(true) && !cmd_rule && rep.contains("never turns a policy on") && rep.contains("adds no command or single-file rule"),
                    format!("{} {}", pol, rep.chars().take(300).collect::<String>()),
                );
                next!();
            }
            272 => {
                if self.ut.as_ref().unwrap().frames == 20 {
                    scroll_to("pb:report", egui::Align::Center);
                }
                if self.ut.as_ref().unwrap().frames < 60 {
                    return;
                }
                self.ut_shoot("playbook-locked.png");
                next!(TL_STAGE);
            }
            TL_STAGE..=310 => {
                if let Some(s) = self.ut_tl(ctx, stage, el, now) {
                    next!(s);
                }
            }
            NODE_STAGE..=440 => {
                if let Some(s) = self.ut_nodes(stage, el) {
                    // the Updates page follows the node stages, then the voice stages
                    let s = if s == nodetest::NODE_END { updatestest::UPD_STAGE } else { s };
                    next!(s);
                }
            }
            looktest::LOOK_STAGE..=660 => {
                if let Some(s) = self.ut_look(ctx, stage, el) {
                    next!(s);
                }
            }
            pagestest::PAGES_STAGE..=690 => {
                if let Some(s) = self.ut_pages(stage, el) {
                    // the settings file follows the pages, then the project page again
                    let s = if s == 68 { movetest::MOVE_STAGE } else { s };
                    next!(s);
                }
            }
            movetest::MOVE_STAGE..=719 => {
                if let Some(s) = self.ut_move(stage, el) {
                    next!(s);
                }
            }
            researchtest::RES_STAGE..=819 => {
                if let Some(s) = self.ut_research(ctx, stage, el) {
                    next!(s);
                }
            }
            attachtest::ATT_STAGE..=849 => {
                if let Some(s) = self.ut_attach(ctx, stage, el) {
                    next!(s);
                }
            }
            pushtest::PUSH_STAGE..=949 => {
                if let Some(s) = self.ut_push(ctx, stage, el) {
                    next!(s);
                }
            }
            madetest::MADE_STAGE..=992 => {
                if let Some(s) = self.ut_made(ctx, stage, el) {
                    next!(s);
                }
            }
            modetest::MODE_STAGE..=982 => {
                if let Some(s) = self.ut_mode(ctx, stage, el) {
                    next!(s);
                }
            }
            signintest::SIGN_STAGE..=969 => {
                if let Some(s) = self.ut_sign(ctx, stage, el) {
                    next!(s);
                }
            }
            pictest::PIC_STAGE..=1049 => {
                if let Some(s) = self.ut_pic(ctx, stage, el) {
                    next!(s);
                }
            }
            bringtest::BRING_STAGE..=1060 => {
                if let Some(s) = self.ut_bring(ctx, stage, el) {
                    next!(s);
                }
            }
            asktest::ASK_STAGE..=1649 => {
                if let Some(s) = self.ut_ask(ctx, stage, el) {
                    next!(s);
                }
            }
            queuetest::QUEUE_STAGE..=1002 => {
                if let Some(s) = self.ut_queue(ctx, stage, el) {
                    next!(s);
                }
            }
            backtest::BACK_STAGE..=1599 => {
                if let Some(s) = self.ut_back(ctx, stage, el) {
                    next!(s);
                }
            }
            sidetest::SIDE_STAGE..=1749 => {
                if let Some(s) = self.ut_side(ctx, stage, el) {
                    next!(s);
                }
            }
            nocodetest::PLAIN_STAGE..=1799 => {
                if let Some(s) = self.ut_plain(ctx, stage, el) {
                    next!(s);
                }
            }
            pausetest::PAUSE_STAGE..=1979 => {
                if let Some(s) = self.ut_pause(ctx, stage, el) {
                    next!(s);
                }
            }
            autotest::TEAM_STAGE..=2109 => {
                if let Some(s) = self.ut_team(ctx, stage, el) {
                    next!(s);
                }
            }
            tastetest::TASTE_STAGE..=2129 => {
                if let Some(s) = self.ut_taste(ctx, stage, el) {
                    next!(s);
                }
            }
            examtest::EXAM_STAGE..=2169 => {
                if let Some(s) = self.ut_exam(ctx, stage, el) {
                    next!(s);
                }
            }
            smoothtest::SMOOTH_STAGE..=2189 => {
                if let Some(s) = self.ut_smooth(ctx, stage, el) {
                    next!(s);
                }
            }
            choosetest::CHOOSE_STAGE..=2149 => {
                if let Some(s) = self.ut_choose(ctx, stage, el) {
                    next!(s);
                }
            }
            checkintest::TRY_STAGE..=2089 => {
                if let Some(s) = self.ut_checkin(ctx, stage, el) {
                    next!(s);
                }
            }
            kittest::KIT_STAGE..=2069 => {
                if let Some(s) = self.ut_kit(ctx, stage, el) {
                    next!(s);
                }
            }
            testedtest::TESTED_STAGE..=2049 => {
                if let Some(s) = self.ut_tested(ctx, stage, el) {
                    next!(s);
                }
            }
            judgetest::JUDGE_STAGE..=2029 => {
                if let Some(s) = self.ut_judge(ctx, stage, el) {
                    next!(s);
                }
            }
            waytest::WAY_STAGE..=1949 => {
                if let Some(s) = self.ut_way(ctx, stage, el) {
                    next!(s);
                }
            }
            picktest::PICK_STAGE..=1929 => {
                if let Some(s) = self.ut_pick(ctx, stage, el) {
                    next!(s);
                }
            }
            cloudtest::CLOUD_STAGE..=1899 | cloudtest::CLOUD_TEAM..=1999 => {
                if let Some(s) = self.ut_cloud(ctx, stage, el) {
                    next!(s);
                }
            }
            pcusetest::PC_STAGE..=1849 => {
                if let Some(s) = self.ut_pcuse(ctx, stage, el) {
                    next!(s);
                }
            }
            svctest::SVC_STAGE..=1330 => {
                if let Some(s) = self.ut_service(ctx, stage, el) {
                    next!(s);
                }
            }
            tourtest::TOUR_STAGE..=1210 => {
                if let Some(s) = self.ut_tour(ctx, stage, el) {
                    next!(s);
                }
            }
            guidetest::GUIDE_STAGE..=1199 => {
                if let Some(n) = self.ut_guide(ctx, stage) {
                    next!(n);
                }
            }
            cleantest::CLEAN_STAGE..=899 => {
                if let Some(s) = self.ut_clean(ctx, stage, el) {
                    next!(s);
                }
            }
            simpletest::SIMPLE_STAGE..=894 => {
                if let Some(s) = self.ut_simple(ctx, stage, el) {
                    next!(s);
                }
            }
            enginetest::ENG_STAGE..=739 => {
                if let Some(s) = self.ut_engine(stage, el) {
                    next!(s);
                }
            }
            owntest::OWN_STAGE..=1029 => {
                if let Some(s) = self.ut_own(ctx, stage, el) {
                    next!(s);
                }
            }
            updatestest::RENEW_STAGE..=1420 => {
                if let Some(s) = self.ut_renew(stage, el) {
                    next!(s);
                }
            }
            updatestest::UPD_STAGE..=639 => {
                if let Some(s) = self.ut_updates(ctx, stage, el) {
                    next!(s);
                }
            }
            #[cfg(feature = "voice")]
            450..=480 => {
                if let Some(s) = self.ut_voice(stage, el) {
                    next!(s);
                }
            }
            _ => {
                if self.ut.as_ref().unwrap().stage == END_STAGE {
                    // (a piece of a run says where it was; whoever puts the pieces together looks that nothing is missing)
                    let been = &self.ut.as_ref().unwrap().been;
                    for (name, at) in PARTS {
                        println!("{} {}", if been.contains(at) { "BEEN" } else { "NOT BEEN" }, name);
                    }
                    for (n, name) in cleantest::page_names().enumerate() {
                        println!("{} page: {}", if self.ut.as_ref().unwrap().walked.contains(&n) { "BEEN" } else { "NOT BEEN" }, name);
                    }
                    // (a part that nobody leads to is silent: without this a whole run passes without it)
                    if !std::env::vars().any(|(k, _)| k == "QD_UITEST_FROM" || (k.starts_with("QD_UITEST_") && k.ends_with("_ONLY"))) {
                        let missed: Vec<&str> = PARTS.iter().filter(|p| !self.ut.as_ref().unwrap().been.contains(&p.1)).map(|p| p.0).collect();
                        self.ut_check("UI: the whole run went through each of its parts", missed.is_empty(), format!("never reached: {:?}", missed));
                    }
                    let mut pids: Vec<u32> = self.be.lock().lives.values().map(|l| l.pid).collect();
                    pids.extend(self.be.spawned_pids());
                    self.ut.as_ref().unwrap().results.lock().unwrap().pids.extend(pids);
                    self.ut.as_mut().unwrap().stage = END_STAGE + 1;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_two_parts_begin_at_the_same_stage() {
        // (the first arm would take both, and the other part would never run without anybody noticing)
        let mut n: Vec<u32> = super::PARTS.iter().map(|p| p.1).collect();
        n.sort();
        assert!(n.windows(2).all(|w| w[0] < w[1]), "{:?}", n);
    }
}
