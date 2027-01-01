// The window without a window: one App is drawn into nothing, with made-up chats and no model. What is tested is whose words stand in the message
// box, what Escape closes, and where an answer goes that comes late.
use super::projui::POp;
use super::{again, uitest, App, Conv, Op};
use crate::core::Shared;
use crate::util::*;
use eframe::egui::{self, pos2, vec2, Event, Key, PointerButton, Rect};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

pub(super) struct T {
    pub app: App,
    pub base: PathBuf,
    ctx: egui::Context,
    at: f64,
    // (what was drawn where is written into one list for all)
    _one: Option<MutexGuard<'static, ()>>,
}
fn window(base: PathBuf, one: Option<MutexGuard<'static, ()>>) -> T {
    let b = base.clone();
    let mut cfg = Config::load(&move |k| match k {
        "QD_TEST" => Some("1".into()),
        "QD_CLAUDE_AUTOCHECK" => Some("0".into()),
        "QD_STATE" | "QD_SESSIONS" | "QD_CARDS" | "QD_WORKSPACE" | "QD_QWEN_FLAG" | "QD_AGENT_DIR" | "QD_CLAUDE_CONFIG" => Some(b.join(k).to_string_lossy().into()),
        _ => None,
    });
    cfg.logs_dir = base.join("logs");
    for d in [&cfg.state_dir, &cfg.sessions_dir, &cfg.workspace, &cfg.cards] {
        std::fs::create_dir_all(d).unwrap();
    }
    let (be, rx) = Shared::new(cfg);
    let ctx = egui::Context::default();
    super::theme::setup(&ctx);
    uitest::enable_probes();
    let mut t = T { app: App::new(be, rx, ctx.clone(), None), base, ctx, at: 1.0, _one: one };
    t.wait("the window has begun", |a| a.hello);
    t
}
pub(super) fn start() -> T {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    window(std::env::temp_dir().join(format!("od-box-{}", rand_hex(6))), Some(one))
}
impl T {
    pub fn draw(&mut self, events: Vec<Event>) {
        self.at += 0.05;
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1400.0, 900.0))), time: Some(self.at), events, focused: true, ..Default::default() };
        let app = &mut self.app;
        let mut out = self.ctx.run_ui(raw, |ui| eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest()));
        // (there is no graphics card that would take the pictures)
        out.textures_delta.clear();
    }
    pub fn wait(&mut self, what: &str, f: impl Fn(&App) -> bool) {
        for _ in 0..400 {
            self.draw(vec![]);
            if f(&self.app) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("did not happen: {}", what);
    }
    pub fn key(&mut self, key: Key) {
        for pressed in [true, false] {
            self.draw(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: Default::default() }]);
        }
        self.draw(vec![]);
    }
    pub fn click(&mut self, name: &str) {
        // (far down in a page: it comes into sight first)
        self.draw(vec![]);
        uitest::scroll_to(name, egui::Align::Center);
        (0..12).for_each(|_| self.draw(vec![]));
        let p = uitest::probe_rect(name).unwrap_or_else(|| panic!("not in sight: {}", name)).center();
        self.draw(vec![Event::PointerMoved(p)]);
        for pressed in [true, false] {
            self.draw(vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Default::default() }]);
        }
        self.draw(vec![]);
    }
    /// chats that are read already
    pub fn chats(&mut self, l: &[&str]) {
        for id in l {
            self.app.sessions.push(json!({"id": id, "title": format!("Chat {}", id), "cwd": self.base.to_string_lossy(), "updated": 1, "status": "idle"}));
            let mut c = Conv::default();
            c.loaded = true;
            self.app.convs.insert(id.to_string(), c);
        }
    }
    fn works(&mut self, id: &str) {
        self.app.convs.get_mut(id).unwrap().working = true;
    }
    fn end(self) {
        let base = self.base.clone();
        drop(self);
        let _ = std::fs::remove_dir_all(base);
    }
}
fn no(e: &str) -> Result<Value, String> {
    Err(e.into())
}

#[test]
fn what_was_written_stays_in_the_chat_it_was_written_in() {
    let mut t = start();
    t.chats(&["c1", "c2"]);
    let a = &mut t.app;
    a.msg = "a new one".into();
    a.select("c1");
    assert_eq!(a.msg, "");
    a.msg = "for one".into();
    a.select("c2");
    assert_eq!(a.msg, "");
    a.msg = "for two".into();
    a.select("c1");
    assert_eq!(a.msg, "for one");
    // a message of the other chat did not go out: it stands there again, not here
    a.on_op(Op::Prompt { sid: "c2".into(), text: "lost".into(), files: vec![] }, no("no way"));
    assert!(a.msg == "for one" && a.toast.as_ref().is_some_and(|t| t.0.contains("\"Chat c2\"")), "{:?}", a.toast);
    a.on_op(Op::Run { sid: "c2".into(), text: "!dir".into() }, no("no way"));
    assert_eq!(a.msg, "for one");
    a.select("c2");
    assert_eq!(a.msg, "lost\n\nfor two\n\n!dir", "a command goes below, or Enter would run it with the words under it");
    a.start_page();
    assert_eq!(a.msg, "a new one");
    // the window is closed and opened again; nothing is written down of a chat that is off the record
    t.chats(&["c3"]);
    let a = &mut t.app;
    a.be.lock().index["chats"]["c3"] = json!({"offRecord": true});
    a.select("c3");
    a.msg = "between us".into();
    a.select("c1");
    let T { app, base, _one, .. } = t;
    drop(app);
    let kept = std::fs::read_to_string(base.join("QD_STATE").join("drafts.json")).unwrap();
    assert!(kept.contains("for one") && !kept.contains("between us"), "{}", kept);
    let mut t = window(base, _one);
    t.chats(&["c1", "c2"]);
    assert_eq!(t.app.msg, "a new one");
    t.app.select("c1");
    assert_eq!(t.app.msg, "for one");
    // (once: after a crash nothing comes back that went out since)
    assert!(!t.base.join("QD_STATE").join("drafts.json").exists());
    t.end();
}

#[test]
fn a_new_chat_opens_only_where_it_was_asked_for() {
    let mut t = start();
    t.chats(&["c1"]);
    let a = &mut t.app;
    let made = |a: &mut App, id: &str| a.on_op(Op::NewSession { prompt: Some(("hi".into(), vec![])), from: None }, Ok(json!({"id": id})));
    a.start_page();
    a.msg = "and then".into();
    made(a, "n1");
    assert_eq!((a.cur.as_deref(), a.msg.as_str()), (Some("n1"), "and then"));
    a.select("c1");
    a.msg = "for one".into();
    made(a, "n2");
    assert_eq!((a.cur.as_deref(), a.msg.as_str()), (Some("c1"), "for one"));
    // it was not made: its words are on the start page
    a.on_op(Op::NewSession { prompt: Some(("hello".into(), vec![])), from: None }, no("no way"));
    assert_eq!(a.msg, "for one");
    a.start_page();
    assert_eq!(a.msg, "hello");
    // a plan that is ready leads nobody away
    a.select("c1");
    a.on_op(Op::ChainPlan { req: "hello".into(), files: vec![], from: None }, Ok(json!({"id": "c0123456789ab", "chain": {"id": "c0123456789ab", "state": "plan_ready", "events": []}})));
    assert_eq!((a.cur.as_deref(), a.msg.as_str()), (Some("c1"), "for one"));
    t.end();
}

#[test]
fn a_file_that_is_still_being_read_stays_in_its_chat() {
    let mut t = start();
    t.chats(&["c1", "c2"]);
    let f = t.base.join("list.txt");
    std::fs::write(&f, "one\ntwo\n").unwrap();
    t.app.select("c1");
    t.app.attach_files(vec![f]);
    assert!(t.app.att.reading());
    t.app.select("c2");
    let (tag, r) = t.app.op_rx.iter().find(|x| matches!(x.0, Op::Attach { .. })).unwrap();
    t.app.on_op(tag, r);
    assert!(t.app.att.ids().is_empty() && t.app.att.blank());
    t.app.select("c1");
    assert!(t.app.att.ids().len() == 1 && !t.app.att.reading());
    // ... and with the other half of the window in front
    t.app.beside_open(Some("c2"), None);
    let f = t.base.join("more.txt");
    std::fs::write(&f, "three\n").unwrap();
    t.app.attach_files(vec![f]);
    t.app.beside_swap();
    let (tag, r) = t.app.op_rx.iter().find(|x| matches!(x.0, Op::Attach { .. })).unwrap();
    t.app.on_op(tag, r);
    assert!(t.app.cur.as_deref() == Some("c2") && t.app.att.ids().is_empty(), "{:?}", t.app.att.ids());
    t.app.beside_swap();
    assert_eq!(t.app.att.ids().len(), 2);
    t.end();
}

#[test]
fn escape_closes_what_is_in_front_and_never_stops_the_chat_behind_it() {
    let mut t = start();
    t.chats(&["c1"]);
    t.app.select("c1");
    t.works("c1");
    type Case = (&'static str, fn(&mut App), fn(&App) -> bool);
    let l: [Case; 6] = [
        ("Settings", |a| a.set_open("models"), |a| a.pj.upd.open),
        ("New project", |a| a.open_dialog(false), |a| a.pj.dlg.is_some()),
        ("For you", |a| a.open_inbox(), |a| a.desk.inbox),
        ("Research", |a| a.research_open(), |a| a.pj.res.open),
        ("the list of commands", |a| (a.msg, a.focus_msg) = ("/co".into(), true), |a| a.slash_own()),
        ("the question", |a| a.confirm = Some(super::Confirm::Sure { text: "Remove it?\n\nIt goes.".into(), yes: "Remove".into(), what: super::Sure::Relay }), |a| a.confirm.is_some()),
    ];
    for (what, open, there) in l {
        open(&mut t.app);
        t.wait(what, there);
        (0..3).for_each(|_| t.draw(vec![]));
        t.key(Key::Escape);
        // (the first one only takes the cursor out of a page's own box)
        if there(&t.app) {
            assert_eq!(what, "Research");
            t.key(Key::Escape);
        }
        assert!(!there(&t.app), "{} is still there", what);
        assert!(t.app.pick.took.is_none(), "the model was stopped by the Escape for: {}", what);
        t.app.msg.clear();
    }
    // nothing is in front any more
    (0..3).for_each(|_| t.draw(vec![]));
    t.key(Key::Escape);
    assert_eq!(t.app.pick.took.as_deref(), Some("c1"));
    t.end();
}

#[test]
fn what_is_typed_in_a_project_stays_there_until_it_is_saved() {
    let mut t = start();
    let (one, two) = (format!("p{}", rand_hex(6)), format!("p{}", rand_hex(6)));
    let a = &mut t.app;
    for p in [&one, &two] {
        a.pj.projects.push(std::sync::Arc::new(json!({"id": p, "name": "Shop", "roster": [{"name": "coder"}], "board": [{"id": "t-1", "title": "Door"}]})));
    }
    // the message of a commit: only a commit that worked uses it up
    a.pj.commit_msg.insert(one.clone(), "The door opens".into());
    let act = |pid: &str, commit: bool| Op::Proj(POp::GitAct { pid: pid.into(), commit });
    a.on_op(act(&one, false), Ok(json!({})));
    a.on_op(act(&two, true), Ok(json!({})));
    a.on_op(act(&one, true), no("nothing to commit"));
    assert_eq!(a.pj.commit_msg.get(&one).map(String::as_str), Some("The door opens"));
    a.on_op(act(&one, true), Ok(json!({})));
    assert!(!a.pj.commit_msg.contains_key(&one));
    // both boards have a t-1: a note belongs to one of them, and stays until it is saved
    let k = (one.clone(), "t-1".to_string());
    a.board_open(&one, "t-1".into());
    assert!(a.board_picked(&one) == Some("t-1") && a.board_picked(&two).is_none());
    a.pj.board_note.insert(k.clone(), "Blue, please".into());
    a.pj.note_sent = Some((k.clone(), "Blue, please".into()));
    a.on_op(Op::Proj(POp::Board { pid: one.clone(), what: "note" }), no("the disk is full"));
    assert!(a.pj.board_note.contains_key(&k));
    a.pj.note_sent = Some((k.clone(), "Blue, please".into()));
    a.on_op(Op::Proj(POp::Board { pid: one.clone(), what: "note" }), Ok(json!({})));
    assert!(!a.pj.board_note.contains_key(&k));
    // the test command
    let was = ("cargo test".to_string(), "600".to_string());
    a.pj.tests_draft.insert(one.clone(), was.clone());
    a.pj.tests_sent = Some((one.clone(), was.clone()));
    a.on_op(Op::Proj(POp::Saved { pid: one.clone(), roles: None }), no("the disk is full"));
    assert!(a.pj.tests_draft.contains_key(&one));
    a.pj.tests_sent = Some((one.clone(), was));
    a.on_op(Op::Proj(POp::Saved { pid: one.clone(), roles: None }), Ok(json!({"id": one})));
    assert!(!a.pj.tests_draft.contains_key(&one));
    t.end();
}

#[test]
fn a_service_is_removed_only_after_a_yes() {
    let mut t = start();
    t.app.svc_open("");
    let s = &mut t.app.pj.svc;
    (s.id, s.known, s.name, s.ok) = ("made-up".into(), "own".into(), "Made-up".into(), true);
    t.click("svcremove");
    assert!(matches!(&t.app.confirm, Some(super::Confirm::Sure { text, .. }) if text.contains("Remove Made-up?")) && t.app.pj.svc.busy.is_none());
    t.key(Key::Escape);
    assert!(t.app.confirm.is_none() && t.app.pj.svc.busy.is_none() && t.app.pj.upd.open);
    t.click("svcremove");
    t.click("confirm:sure");
    assert!(t.app.confirm.is_none());
    t.wait("the answer came", |a| a.pj.svc.busy.is_none());
    t.end();
}

#[test]
fn a_chat_that_was_deleted_leaves_nothing_behind() {
    let mut t = start();
    t.chats(&["c1", "c2"]);
    let a = &mut t.app;
    a.select("c1");
    a.msg = "still mine".into();
    a.on_event(json!({"t": "approval", "sid": "c1", "reqId": "r1", "tool": "bash", "input": {"command": "dir"}}));
    assert_eq!(a.desk.cards.len(), 1);
    // on the phone: the list comes without it
    let old = std::mem::take(&mut a.sessions);
    a.sessions = old.iter().filter(|r| str_of(r, "id") != "c1").cloned().collect();
    a.view_check(&old);
    assert_eq!((a.cur.as_deref(), a.msg.as_str()), (None, "still mine"));
    assert!(a.toast.as_ref().is_some_and(|t| t.0.starts_with("This chat was deleted.")) && a.desk.cards.is_empty());
    t.end();
}

#[test]
fn a_chat_that_cannot_be_read_says_so_and_is_read_again_on_a_press() {
    let mut t = start();
    t.app.sessions.push(json!({"id": "c9", "title": "Broken", "updated": 1, "status": "idle"}));
    t.app.select("c9");
    t.wait("it says why", |a| a.unread.contains_key("c9"));
    assert!(t.app.alert.is_none());
    // (it is not tried again with every picture)
    let n = t.app.open_no;
    (0..5).for_each(|_| t.draw(vec![]));
    assert_eq!(t.app.open_no, n);
    t.click("chat:again");
    assert_eq!(t.app.open_no, n + 1);
    t.end();
}

#[test]
fn two_sign_ins_wait_side_by_side() {
    let mut t = start();
    let a = &mut t.app;
    a.sign_wait("claude");
    a.sign_wait("codex");
    let is = |who: &str, st: &str| Ok(json!({"asked": who, "state": st}));
    a.on_op(Op::Proj(POp::ClaudeCheck), is("codex", "signed-out"));
    assert_eq!(a.signing.len(), 2);
    a.on_op(Op::Proj(POp::ClaudeCheck), is("codex", "signed-in"));
    assert_eq!(a.signing.iter().map(|x| x.0).collect::<Vec<_>>(), ["claude"]);
    t.end();
}

#[test]
fn a_project_whose_form_was_closed_leads_nobody_away() {
    let mut t = start();
    t.chats(&["c1"]);
    let a = &mut t.app;
    a.select("c1");
    a.open_dialog(false);
    let first = a.pj.dlg.as_ref().unwrap().no;
    a.pj.dlg = None;
    a.open_dialog(false);
    a.pj.dlg.as_mut().unwrap().name = "The next one".into();
    let pid = format!("p{}", rand_hex(6));
    a.on_op(Op::Proj(POp::Created { no: first }), Ok(json!({"id": pid, "name": "Shop"})));
    assert!(a.cur.as_deref() == Some("c1") && a.pj.dlg.as_ref().is_some_and(|d| d.name == "The next one" && d.msg.is_none()));
    a.on_op(Op::Proj(POp::Created { no: first }), no("git clone failed"));
    assert!(a.pj.dlg.as_ref().is_some_and(|d| d.msg.is_none()) && a.alert.as_ref().is_some_and(|e| e.contains("git clone failed")));
    // the one that is open hears its own
    let now = a.pj.dlg.as_ref().unwrap().no;
    a.on_op(Op::Proj(POp::Created { no: now }), no("no such folder"));
    assert_eq!(a.pj.dlg.as_ref().unwrap().msg.as_deref(), Some("no such folder"));
    t.end();
}

#[test]
fn what_a_worker_says_while_its_page_opens_is_not_lost() {
    let mut t = start();
    let pid = format!("p{}", rand_hex(6));
    let a = &mut t.app;
    a.pj.projects.push(std::sync::Arc::new(json!({"id": pid, "name": "Shop", "subs": [{"id": "sub-1", "sid": "w1", "status": "working", "task": "Paint it"}]})));
    a.select("sub-1");
    let say = |n: u64, t: &str| json!({"t": "notice", "sid": "w1", "seq": n, "level": "info", "text": t});
    a.on_event(say(5, "had"));
    a.on_event(say(6, "new"));
    a.on_op(Op::Proj(POp::SubOpen { sub: "sub-1".into() }), Ok(json!({"id": "w1", "sub": {"id": "sub-1"}, "streaming": true, "approvals": [], "history": [], "seq": 5})));
    assert_eq!(a.convs["w1"].items.len(), 1);
    assert!(a.pj.sub_held.is_empty());
    t.end();
}

#[test]
fn a_chat_whose_row_is_not_in_sight_can_be_renamed() {
    let mut t = start();
    t.chats(&["c1"]);
    t.app.select("c1");
    t.app.filter = "nothing has this name".into();
    let row = t.app.sessions[0].clone();
    t.app.chat_act(&row, "rename");
    (0..5).for_each(|_| t.draw(vec![]));
    assert!(uitest::probe_rect("rename:name").is_some());
    t.key(Key::Escape);
    assert!(t.app.renaming.is_none());
    // and Escape is not dead after it
    t.works("c1");
    t.key(Key::Escape);
    assert_eq!(t.app.pick.took.as_deref(), Some("c1"));
    t.end();
}

#[test]
fn what_was_found_comes_in_front_of_every_page() {
    let mut t = start();
    t.chats(&["c1", "c2"]);
    t.app.select("c1");
    for open in [|a: &mut App| a.set_open("models"), |a: &mut App| a.open_inbox(), |a: &mut App| a.research_open(), |a: &mut App| a.nodes_open()] {
        open(&mut t.app);
        t.app.sr.hits = vec![json!({"sid": "c2", "title": "Chat c2"})];
        t.app.open_hit(0, true);
        assert!(t.app.cur.as_deref() == Some("c2") && t.app.composer_shown());
    }
    t.end();
}

#[test]
fn save_is_pressed_once() {
    let mut t = start();
    t.app.hooks_open();
    assert!(!t.app.hooks_filled());
    t.draw(vec![]);
    t.click("hooks:save");
    assert!(matches!(t.app.hooks_saving(), None | Some(true)));
    t.wait("it is saved", |a| a.hooks_saving().is_none());
    // the answer to the last one does not close the form of the next
    t.app.hooks_filled();
    t.app.on_op(Op::Hooks, Ok(json!({"shut": true})));
    assert_eq!(t.app.hooks_saving(), Some(false));
    t.end();
}

#[test]
fn what_a_phone_changed_is_seen_here() {
    let mut t = start();
    t.app.load_policies("");
    t.wait("they are read", |a| a.pj.policies.get("").is_some_and(|v| v.is_some()));
    let on = |a: &App, k: &str| a.pj.policies.get("").and_then(|v| v.as_ref()?.as_ref().ok()?["list"].as_array()?.iter().find(|p| p["key"] == json!(k)).map(|p| p["value"].clone()));
    let was = on(&t.app, "localLibrary").unwrap();
    let new = json!(was != json!(true));
    t.app.be.app_policy_set("localLibrary", &new).unwrap();
    t.wait("the change is here", |a| on(a, "localLibrary") == Some(new.clone()));
    t.end();
}

#[test]
fn the_window_that_broke_hands_over_every_box() {
    let mut t = start();
    t.chats(&["c1", "c2"]);
    let a = &mut t.app;
    a.select("c1");
    a.msg = "for one".into();
    a.select("c2");
    a.msg = "for two".into();
    let k = again::Keep { cur: a.cur.clone(), drafts: a.drafts_all(), place: None, test: None };
    a.start_page();
    a.take_over(k);
    a.select("c1");
    assert_eq!(a.msg, "for one");
    a.select("c2");
    assert_eq!(a.msg, "for two");
    t.end();
}
