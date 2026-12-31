// Projects in the window (phase 1): the sidebar's Projects list, sub-agent rows under a session,
// the project page (git header, team: orchestrator + roster + templates, created files, git, sessions and refusals),
// the sub-agent page (brief, report, transcript with its approvals, diff + Apply), and the New project / Clone dialogs.
use super::convo::{self, Conv};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::projects::project_id_ok;
use crate::util::{ago, str_of};
use eframe::egui::{self, Align, Frame, Layout, RichText, Sense, Stroke, TextEdit, UiBuilder};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Tab {
    #[default]
    Home,
    Team,
    Files,
    Pages,
    Git,
    Sessions,
    Escalations,
    Egress,
    Score,
    Board,
    Memory,
    Rules,
    Queue,
    Policies,
    Timeline,
}

#[derive(Default)]
pub struct NewProj {
    pub clone: bool,
    pub name: String,
    pub folder: String,
    pub url: String,
    pub orch: String,
    pub cloud: bool,
    pub providers: HashSet<String>,
    /// a playbook to start from (playbooks.rs); empty = none
    pub playbook: String,
    pub msg: Option<String>,
    pub busy: bool,
    /// one question in place of all this, for somebody who does not write code (nocode.rs), and its answer
    pub simple: bool,
    pub wish: String,
    /// the architect sets up its team itself, and how much that may cost (autoui.rs)
    pub auto: bool,
    pub aim: crate::autoteam::Aim,
}

/// what was chosen when a question about its maker came up (byword.rs): it is done after the yes
#[derive(Clone)]
pub enum LetAgain {
    /// the team: as it is written on the page, and as it is saved
    Roles { draft: Vec<Value>, save: Vec<Value> },
    /// the architect or the dispatcher
    Patch(Value),
    /// the model of an open chat, and of one that is not there yet
    Chat { sid: String, model: Value },
    Next { dir: String, model: Value },
}
#[derive(Default)]
pub struct ProjUi {
    /// each with its number, which comes back with the question: two choices may be on their way at once
    pub letting: Vec<(u64, String, LetAgain)>,
    let_n: u64,
    /// a dot of the timeline led to the page of this role's work: the place in its chat, until that is here
    pub spot: Option<(String, Value)>,
    /// rows of several members with one role that the owner has opened (group_key)
    pub groups: std::collections::HashSet<String>,
    /// each whole, with its board, its pieces of work and its files: that can be megabytes. So a page that needs one while it draws takes a
    /// share of it (proj_rc) and never a copy: it is drawn anew for every step of a scroll
    pub projects: Vec<Arc<Value>>,
    pub catalogue: Vec<Value>,
    pub templates: Vec<Value>,
    pub sched: Value,
    pub drafts: HashMap<String, Vec<Value>>,
    /// the team that such a draft began from (autoteam.rs merge)
    pub bases: HashMap<String, Value>,
    pub dirty: HashSet<String>,
    pub note: HashMap<String, (String, bool)>,
    /// the note on screen and since when
    pub note_at: HashMap<String, (String, f64)>,
    pub pause: super::pauseui::PauseUi,
    pub git: HashMap<String, Option<Result<Value, String>>>,
    pub commit_msg: String,
    pub pull_ask: Option<super::pullsui::Ask>,
    /// a question that stands open on the Git page: (project, "all" for the setting, or the pull request that is to be merged)
    pub pull_sure: Option<(String, String)>,
    pub tab: Tab,
    /// the page last open in each tab group (homeui.rs)
    pub group_last: HashMap<&'static str, Tab>,
    pub tpl_name: String,
    pub f_role: String,
    pub f_kind: String,
    pub dlg: Option<NewProj>,
    pub subs: HashMap<String, Option<Result<Value, String>>>,
    /// the whole record of a chat's own subagent, as it was read last (it is in no project: subagents.rs)
    sub_recs: HashMap<String, Value>,
    sub_recs_at: f64,
    pub diffs: HashMap<String, Option<Result<Value, String>>>,
    pub busy: HashSet<String>,
    pub git_at: HashMap<String, f64>,
    /// looks at a project's folder: how many were asked for, and the newest one that was answered
    pub git_n: HashMap<String, (u64, u64)>,
    /// owner's notes being edited, per model key (provider/id)
    pub mnote: HashMap<String, String>,
    /// egress log entries whose text the owner opened: (project, n) -> text
    pub egress: HashMap<(String, u64), Option<Result<Value, String>>>,
    pub claude_checking: bool,
    /// the board card whose detail is open, and the owner's note being typed for it
    pub board_sel: Option<String>,
    pub board_note: String,
    /// the project brief being edited, per project
    pub brief_draft: HashMap<String, String>,
    /// role contracts being edited: (project, role) -> (done, parts separated by |)
    pub contract_drafts: HashMap<(String, String), (String, String)>,
    /// the one of them that is being saved: the others stay
    pub contract_sent: Option<((String, String), (String, String))>,
    /// the test command and its time limit being edited, per project
    pub tests_draft: HashMap<String, (String, String)>,
    /// the hidden-checks command being edited, per project
    pub hcmd: HashMap<String, String>,
    /// the Policies tab per project ("" = the app-wide defaults)
    pub policies: HashMap<String, Option<Result<Value, String>>>,
    /// the owner's Reassign dialog on a declined task
    pub reassign: Option<super::rulesui::Reassign>,
    /// egress, scoreboard and long runs (extui.rs)
    pub ext: super::extui::ExtState,
    /// playbooks (pbui.rs)
    pub pb: super::pbui::PbState,
    /// the Timeline tab (tlview.rs)
    pub tl: super::tlview::TlState,
    /// the My PCs page (nodesui.rs)
    pub nodes: super::nodesui::NodesUi,
    /// the Updates page (updatesui.rs)
    pub upd: super::updatesui::UpdUi,
    /// the Pages tab (pagesui.rs)
    pub pages: super::pagesui::PagesUi,
    /// the Setup page (setupui.rs)
    pub setup: super::setupui::SetupUi,
    pub own: super::ownui::OwnUi,
    /// "Add a service" (serviceui.rs)
    pub svc: super::serviceui::ServiceUi,
    /// which of Devin's models stand in the menus (devinui.rs)
    pub devin: super::devinui::DevinUi,
    /// "Bring chats over" (bringui.rs)
    pub bring: super::bringui::BringUi,
    /// the Research page (researchui.rs)
    pub res: super::researchui::ResUi,
    /// the facts on the Memory page (knownui.rs)
    pub known: super::knownui::KnownUi,
    /// its rules there (ruledui.rs)
    pub ruled: super::ruledui::RuledUi,
    /// "Move to another PC" on that page (moveui.rs)
    pub mv: super::moveui::MoveUi,
}

pub enum POp {
    Created,
    /// a project out of one wish: {pid, sid}
    Wished,
    /// something of a project was saved. `roles`: the roles, when it was them
    Saved { pid: String, roles: Option<Vec<Value>> },
    Git { pid: String, n: u64 },
    /// where a dot of the timeline belongs (spot.rs)
    Spot,
    GitAct { pid: String },
    /// the cloud (cloudui.rs): on, off, run, say:<run>
    Cloud { pid: String, what: String },
    SubOpen { sub: String },
    SubDiff { sub: String },
    SubAct { sub: String },
    Note { pid: String },
    Paused { pid: String },
    /// the question before a project goes, or that it is gone (gone.rs)
    Gone { pid: String },
    /// the answer to a step that can be tried (checkinui.rs)
    Tried { eid: String, good: bool },
    ModelNote { key: String },
    ClaudeCheck,
    /// the updater was asked to fetch a maker's program
    Getting,
    Egress { pid: String, n: u64 },
    /// board, memory and contract changes by the owner
    Board { pid: String, what: &'static str },
    Policies { pid: String },
    Page { pid: String },
    PageText { pid: String, id: String, n: u64 },
    Reassign { pid: String },
    Open { pid: String, path: String },
    Ext(super::extui::XOp),
    Pb(super::pbui::PbOp),
    /// a project's timeline read from its log
    Tl { pid: String },
    /// the My PCs page (nodesui.rs)
    Nodes(super::nodesui::NOp),
    /// the Updates page (updatesui.rs)
    Upd(super::updatesui::UOp),
    /// the Research page (researchui.rs)
    Res(super::researchui::ROp),
    /// pull requests (pullsui.rs)
    Pull(super::pullsui::PrOp),
    /// the settings file (moveui.rs)
    Move(super::moveui::MOp),
}

pub fn is_sub_id(s: &str) -> bool {
    s.starts_with("sub-") && s.len() <= 20
}

fn mkey(m: &Value) -> String {
    format!("{}/{}", str_of(m, "provider"), str_of(m, "id"))
}

/// green "local" or blue "cloud" pill (hover: which provider)
pub fn badge(ui: &mut egui::Ui, provider: &str) {
    let (t, c, tip) = match provider {
        "node" => ("my PC", LOGO2(), "a local model on one of your paired PCs".to_string()),
        "local" | "" => ("local", OK(), "runs on this PC".to_string()),
        "host" => ("git", ACCENT2(), "the repository's host".to_string()),
        p => ("cloud", ACCENT(), format!("cloud model: {}", crate::projects::provider_name(p))),
    };
    tag(ui, t, din(11.5), c, alpha(c, 0.13), 17.0).on_hover_text(tip);
}

fn size_text(v: &Value) -> String {
    match v.as_u64() {
        None => "-".into(),
        Some(n) if n < 1024 => format!("{} B", n),
        Some(n) if n < 1024 * 1024 => format!("{:.1} KB", n as f64 / 1024.0),
        Some(n) => format!("{:.1} MB", n as f64 / 1048576.0),
    }
}

/// one approval a sub-agent waits on (from the session rows: core decorates them with each live child's pending cards)
#[derive(Clone)]
#[allow(dead_code)]
pub struct Waiting {
    pub sub: String,
    pub role: String,
    pub tool: String,
    pub what: String,
    /// the architect's session the sub-agent works for
    pub parent: String,
    /// its board task, if any
    pub board: Option<String>,
}

impl App {
    /// the sub-agents of a project (all architect chats) that wait for the owner, one entry per pending approval
    pub(super) fn waiting_for(&self, pid: &str) -> Vec<Waiting> {
        let mut out = vec![];
        for r in self.sessions.iter().filter(|r| r["project"] == json!(pid)) {
            out.extend(Self::row_waiting(r));
        }
        out
    }
    /// the waiting sub-agents under one session row (an architect chat)
    pub(super) fn row_waiting(r: &Value) -> Vec<Waiting> {
        let mut out = vec![];
        for s in r["subs"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            if s["status"] != json!("waiting") {
                continue;
            }
            let aps = s["approvals"].as_array().cloned().unwrap_or_default();
            let mk = |tool: &str, what: &str| Waiting {
                sub: str_of(s, "id").to_string(),
                role: str_of(s, "role").to_string(),
                tool: tool.to_string(),
                what: what.to_string(),
                parent: str_of(r, "id").to_string(),
                board: s["board"].as_str().map(String::from),
            };
            if aps.is_empty() {
                out.push(mk("act", ""));
            }
            for a in &aps {
                out.push(mk(str_of(a, "tool"), str_of(a, "what")));
            }
        }
        out
    }

    pub(super) fn proj(&self, pid: &str) -> Option<&Value> {
        self.pj.projects.iter().find(|p| p["id"] == pid).map(|p| &**p)
    }
    /// the same to keep while something else changes: a share of it, no copy
    pub(super) fn proj_rc(&self, pid: &str) -> Option<Arc<Value>> {
        self.pj.projects.iter().find(|p| p["id"] == pid).cloned()
    }
    pub(super) fn cur_proj(&self) -> Option<String> {
        self.cur.clone().filter(|c| project_id_ok(c))
    }
    pub(super) fn cur_sub(&self) -> Option<String> {
        self.cur.clone().filter(|c| is_sub_id(c))
    }
    pub(super) fn find_sub(&self, sub: &str) -> Option<(String, Value)> {
        for p in &self.pj.projects {
            if let Some(s) = p["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == sub)) {
                return Some((str_of(p, "id").to_string(), s.clone()));
            }
        }
        // a chat's own: its row knows how it stands now, the record what it said
        let row = self.own_row_of(sub);
        let mut s = self.pj.sub_recs.get(sub).or(row)?.clone();
        for k in ["status", "approvals", "sid", "started"] {
            if let Some(v) = row.map(|r| &r[k]).filter(|v| !v.is_null()) {
                s[k] = v.clone();
            }
        }
        Some((crate::chats::PLAIN.into(), s))
    }
    fn own_row_of(&self, sub: &str) -> Option<&Value> {
        self.sessions.iter().filter(|r| !r["project"].is_string()).flat_map(|r| r["subs"].as_array().into_iter().flatten()).find(|s| s["id"] == json!(sub))
    }

    // ---------------------------------------------------------------- events and results
    pub(super) fn on_proj_event(&mut self, ev: &Value) -> bool {
        match str_of(ev, "t") {
            "projects" => {
                self.weaves.due |= self.weaves.open;
                let mut list: Vec<Arc<Value>> = ev["list"].as_array().cloned().unwrap_or_default().into_iter().map(Arc::new).collect();
                // two changes made at once may arrive in either order: a project never goes back to an older state
                for p in list.iter_mut() {
                    if let Some(old) = self.pj.projects.iter().find(|o| o["id"] == p["id"] && o["updated"].as_u64() > p["updated"].as_u64()) {
                        *p = old.clone();
                    }
                }
                // the role whose page is open got its next task: they are one conversation (keeps.rs), so the page goes along
                fn carriers(l: &[Arc<Value>], cur: &str) -> Vec<String> {
                    let subs = l.iter().flat_map(|p| p["subs"].as_array().into_iter().flatten());
                    subs.filter(|s| s["earlier"].as_array().is_some_and(|e| e.iter().any(|x| x == cur))).map(|s| str_of(s, "id").to_string()).collect()
                }
                let next = self.cur_sub().filter(|cur| self.pj.projects.iter().any(|p| p["subs"].as_array().is_some_and(|a| a.iter().any(|s| s["id"] == json!(cur))))).and_then(|cur| {
                    let had = carriers(&self.pj.projects, &cur);
                    carriers(&list, &cur).pop().filter(|n| !had.contains(n))
                });
                self.pj.projects = list;
                if let Some(n) = next {
                    self.select(&n);
                }
                // the open project's git header follows what its roles change (at most every 3 s)
                if let Some(pid) = self.cur_proj() {
                    if self.now() - self.pj.git_at.get(&pid).copied().unwrap_or(0.0) > 3.0 {
                        self.load_git(&pid);
                    }
                }
                // a sub-agent page follows its record: the diff once it is done
                if let Some(sub) = self.cur_sub() {
                    if let Some((_, s)) = self.find_sub(&sub) {
                        if s["status"] == json!("done") && !s["worktree"].is_null() && s["worktree"]["discarded"] != json!(true) && !self.pj.diffs.contains_key(&sub) {
                            self.load_sub_diff(&sub);
                        }
                        if s["sid"].is_string() && !self.convs.contains_key(str_of(&s, "sid")) && !self.pj.subs.contains_key(&sub) {
                            self.load_sub(&sub);
                        }
                    }
                }
                true
            }
            "templates" => {
                self.pj.templates = ev["list"].as_array().cloned().unwrap_or_default();
                true
            }
            "playbooks" => {
                self.on_pb_event(ev);
                true
            }
            "tl" => {
                self.tl_on_event(ev);
                true
            }
            "services" => {
                self.svc_load();
                true
            }
            "exam" => {
                self.on_exam_event(ev);
                true
            }
            "plans" => {
                self.plans_read();
                true
            }
            "hooks" => {
                self.hooks.due |= self.hooks.open;
                true
            }
            "plugins" => {
                self.plug.due |= self.plug.open;
                true
            }
            "skills" => {
                self.notes.skills.due |= self.notes.open;
                true
            }
            "screen" => {
                self.screen.due |= self.screen.open;
                true
            }
            "connect" => {
                self.connect.due |= self.connect.open;
                if let Some(u) = ev["open"].as_str() {
                    self.connect.go = Some(u.into());
                }
                true
            }
            "hook_bad" => {
                self.toast = Some((str_of(ev, "text").into(), self.now() + 8.0));
                true
            }
            "timed" => {
                self.timed.due |= self.timed.open;
                true
            }
            "jobs" => {
                self.jobs_read();
                true
            }
            "catalogue" => {
                self.pj.catalogue = ev["list"].as_array().cloned().unwrap_or_default();
                self.cat_load();
                true
            }
            "updates" => {
                self.on_updates_event(ev);
                self.jobs_read();
                true
            }
            "renew" => {
                self.pj.upd.own = self.be.renew_view();
                true
            }
            "cards" => {
                self.cards = ev["list"].as_array().cloned().unwrap_or_default();
                self.cat_load();
                true
            }
            "nodes" | "nodes_log" => {
                self.on_nodes_event(ev);
                true
            }
            "sched" => {
                self.pj.sched = ev.clone();
                true
            }
            "git_changed" => {
                let pid = str_of(ev, "pid").to_string();
                self.load_git(&pid);
                true
            }
            "refusal" => {
                let r = &ev["refusal"];
                self.toast = Some((format!("Stop: the role \"{}\" ({}) declined a task, and nobody takes it over. You decide what happens next.", str_of(r, "role"), str_of(r, "modelLabel")), self.now() + 8.0));
                true
            }
            _ => self.on_ext_event(ev),
        }
    }

    pub(super) fn on_proj_op(&mut self, op: POp, r: Result<Value, String>) {
        match op {
            POp::Ext(x) => self.on_ext_op(x, r),
            POp::Pb(x) => self.on_pb_op(x, r),
            POp::Nodes(x) => self.on_nodes_op(x, r),
            POp::Upd(x) => self.on_updates_op(x, r),
            POp::Res(x) => self.on_research_op(x, r),
            POp::Move(x) => self.on_move_op(x, r),
            POp::Created => {
                let Some(d) = self.pj.dlg.as_mut() else { return };
                d.busy = false;
                match r {
                    Ok(v) => {
                        let pid = str_of(&v, "id").to_string();
                        self.pj.dlg = None;
                        if !self.pj.projects.iter().any(|p| p["id"] == v["id"]) {
                            self.pj.projects.push(Arc::new(v));
                        }
                        self.pj.tab = Tab::Home;
                        self.select(&pid);
                    }
                    Err(e) => d.msg = Some(e),
                }
            }
            POp::Wished => match r {
                Ok(v) => {
                    self.pj.dlg = None;
                    self.select(str_of(&v, "sid"));
                }
                Err(e) => {
                    if let Some(d) = self.pj.dlg.as_mut() {
                        (d.busy, d.msg) = (false, Some(e));
                    }
                }
            },
            POp::Saved { pid, roles } => {
                self.pj.busy.remove(&pid);
                match r {
                    Ok(v) if v["ask"].is_string() => self.let_ask(&v),
                    Ok(v) => {
                        // (only roles that were saved are done with: what is being written on them stays when anything else is saved, and
                        // when more was written meanwhile)
                        if roles.is_some_and(|r| self.pj.drafts.get(&pid).is_none_or(|d| *d == r)) {
                            self.pj.dirty.remove(&pid);
                            self.pj.drafts.remove(&pid);
                        }
                        if let Some(p) = self.pj.projects.iter_mut().find(|p| p["id"] == json!(pid)) {
                            if v["id"] == json!(pid) && v["updated"].as_u64() >= p["updated"].as_u64() {
                                *p = Arc::new(v);
                            }
                        }
                        self.pj.note.insert(pid, ("Saved.".into(), false));
                    }
                    Err(e) => {
                        self.pj.note.insert(pid, (e, true));
                    }
                }
            }
            // (that it is paused, or goes on, is in sight by itself)
            POp::Tried { eid, good } => self.checkin_done(&eid, good, r),
            POp::Gone { pid } => {
                self.pj.busy.remove(&pid);
                match r {
                    Ok(v) if v["ask"].is_string() => self.confirm = Some(super::Confirm::DeleteProject { pid, text: str_of(&v, "ask").into(), mark: str_of(&v, "mark").into() }),
                    Ok(v) => {
                        let t = format!("\"{}\" is deleted. Its folder is still there.", str_of(&v, "name"));
                        (self.toast_good, self.toast) = (t.clone(), Some((t, self.now() + 8.0)));
                    }
                    Err(e) => self.toast = Some((e, self.now() + 8.0)),
                }
            }
            POp::Paused { pid } => {
                if let Err(e) = r {
                    self.pj.note.insert(pid, (e, true));
                }
            }
            POp::Note { pid } => {
                self.pj.busy.remove(&pid);
                match r {
                    Ok(v) => {
                        if v["templates"].is_array() {
                            self.pj.templates = v["templates"].as_array().cloned().unwrap_or_default();
                        }
                        self.pj.note.insert(pid, ("Done.".into(), false));
                    }
                    Err(e) => {
                        self.pj.note.insert(pid, (e, true));
                    }
                }
            }
            POp::Git { pid, n } => {
                // (two looks at once may end in the other order: an older answer never replaces a newer one)
                let seen = self.pj.git_n.entry(pid.clone()).or_default();
                if n >= seen.1 {
                    seen.1 = n;
                    self.pj.git.insert(pid, Some(r));
                }
            }
            POp::Cloud { pid, what } => self.on_cloud(&pid, &what, r),
            POp::GitAct { pid } => {
                self.pj.busy.remove(&pid);
                match r {
                    // (Push has a question: the Git page shows it)
                    Ok(v) if v["ask"].is_string() => _ = self.pj.note.remove(&pid),
                    Ok(_) => {
                        self.pj.commit_msg.clear();
                        self.pj.note.insert(pid.clone(), ("Done.".into(), false));
                    }
                    Err(e) => {
                        self.pj.note.insert(pid.clone(), (e, true));
                    }
                }
                self.load_git(&pid);
            }
            POp::Spot => match r {
                // (who has gone on to another page meanwhile stays there)
                Ok(v) => if self.timeline_shown() { self.open_spot(&v) },
                Err(e) => self.toast = Some((e, self.now() + 6.0)),
            },
            POp::SubOpen { sub } => {
                if let Ok(v) = &r {
                    if v["sub"]["kind"] == json!(crate::subagents::NAME) {
                        self.pj.sub_recs.insert(sub.clone(), v["sub"].clone());
                    }
                    if let Some(sid) = v["id"].as_str() {
                        let mut c = Conv::default();
                        c.load_history(v["history"].as_array().map(|a| a.as_slice()).unwrap_or(&[]));
                        for a in v["approvals"].as_array().cloned().unwrap_or_default() {
                            c.add_approval(&a);
                        }
                        c.working = v["streaming"] == json!(true);
                        c.loaded = true;
                        self.convs.insert(sid.to_string(), c);
                        if let Some((_, v)) = self.pj.spot.take_if(|x| x.0 == sub) {
                            self.locate_hit(&v, vec![]);
                        }
                    }
                }
                if r.is_err() {
                    self.pj.spot = None;
                }
                self.pj.subs.insert(sub, Some(r));
            }
            POp::SubDiff { sub } => {
                self.pj.diffs.insert(sub, Some(r));
            }
            POp::ModelNote { key } => match r {
                Ok(v) => {
                    if v["catalogue"].is_array() {
                        self.pj.catalogue = v["catalogue"].as_array().cloned().unwrap_or_default();
                        self.cat_load();
                    }
                    // a draft that is now saved goes; one typed meanwhile (e.g. a trust click first) stays
                    let saved = self.pj.catalogue.iter().find(|m| mkey(m) == key).map(|m| str_of(m, "ownerNote").trim().to_string()).unwrap_or_default();
                    if self.pj.mnote.get(&key).map(|d| d.trim() == saved).unwrap_or(false) {
                        self.pj.mnote.remove(&key);
                    }
                }
                Err(e) => self.alert = Some(e),
            },
            POp::Getting => {
                if let Some(g) = self.getting.as_mut() {
                    match r {
                        Ok(_) => g.run = true,
                        Err(e) => g.err = Some(e),
                    }
                }
            }
            POp::ClaudeCheck => {
                self.pj.claude_checking = false;
                match r {
                    Ok(v) if v["state"] == json!("signed-in") => {
                        self.signing = None;
                        if self.pj.res.open {
                            self.research_load();
                        }
                    }
                    Ok(_) => {}
                    Err(e) => self.alert = Some(e),
                }
            }
            POp::Egress { pid, n } => {
                self.pj.egress.insert((pid, n), Some(r));
            }
            POp::Board { pid, what } => self.on_board_op(pid, what, r),
            POp::Policies { pid } => {
                if let Err(e) = &r {
                    self.alert = Some(e.clone());
                    self.load_policies(&pid);
                } else {
                    // (a project follows the app where it chose nothing itself: what was read of one is read again)
                    if pid.is_empty() && self.pj.policies.get("").is_some_and(|v| v.as_ref().is_some_and(|v| v != &r)) {
                        self.pj.policies.retain(|k, _| k.is_empty());
                    }
                    self.pj.policies.insert(pid, Some(r));
                }
            }
            POp::Pull(op) => self.on_pull_op(op, r),
            POp::Page { pid } => match r {
                Ok(v) => {
                    if let Some(t) = v["note"].as_str() {
                        self.pj.note.insert(pid, (t.to_string(), false));
                    }
                }
                // (from its card in a chat: that has no such line)
                Err(e) if pid == crate::chats::PLAIN && self.pj.pages.chat.is_none() => self.alert = Some(e),
                Err(e) => {
                    self.pj.note.insert(pid, (e, true));
                }
            },
            POp::PageText { pid, id, n } => {
                self.pj.pages.text.insert((pid, id, n), Some(r));
            }
            POp::Reassign { pid } => self.on_reassign_op(pid, r),
            POp::Tl { pid } => self.tl_on_loaded(&pid, r),
            POp::Open { pid, path } => {
                self.pj.busy.remove(&pid);
                match r {
                    Err(e) if e.starts_with(crate::policies::CONFIRM_PREFIX) => {
                        self.confirm = Some(super::Confirm::OpenRunnable { pid, path, text: e[crate::policies::CONFIRM_PREFIX.len()..].to_string() });
                    }
                    Err(e) => {
                        self.pj.note.insert(pid, (e, true));
                    }
                    Ok(_) => {
                        self.pj.note.insert(pid, ("Done.".into(), false));
                    }
                }
            }
            POp::SubAct { sub } => {
                self.pj.busy.remove(&sub);
                if let Some((pid, _)) = self.find_sub(&sub) {
                    self.load_git(&pid);
                }
                if let Err(e) = r {
                    self.alert = Some(e);
                }
                self.pj.diffs.remove(&sub);
            }
        }
    }

    pub(super) fn load_git(&mut self, pid: &str) {
        let now = self.now();
        self.pj.git_at.insert(pid.to_string(), now);
        let n = self.pj.git_n.entry(pid.to_string()).or_default();
        n.0 += 1;
        let (p2, n) = (pid.to_string(), n.0);
        self.op(Op::Proj(POp::Git { pid: pid.into(), n }), move |be| be.project_git(&p2));
    }
    fn load_sub(&mut self, sub: &str) {
        self.pj.subs.insert(sub.into(), None);
        let s2 = sub.to_string();
        self.op(Op::Proj(POp::SubOpen { sub: sub.into() }), move |be| be.sub_open(&s2));
    }
    fn load_sub_diff(&mut self, sub: &str) {
        self.pj.diffs.insert(sub.into(), None);
        let s2 = sub.to_string();
        self.op(Op::Proj(POp::SubDiff { sub: sub.into() }), move |be| be.sub_diff(&s2));
    }

    /// select a project or a sub-agent (returns false for anything else)
    pub(super) fn select_proj(&mut self, id: &str) -> bool {
        if project_id_ok(id) {
            self.cur = Some(id.into());
            self.load_git(id);
            return true;
        }
        if is_sub_id(id) {
            self.cur = Some(id.into());
            self.load_sub(id);
            if let Some((_, s)) = self.find_sub(id) {
                if s["status"] == json!("done") && !s["worktree"].is_null() {
                    self.load_sub_diff(id);
                }
            }
            return true;
        }
        false
    }

    // ---------------------------------------------------------------- sidebar
    pub(super) fn projects_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(GAP);
            let h = eyebrow(ui, "Projects");
            probe("projheading", &h);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = HAIR;
                let b = icon_button(ui, true, ic::ADD, false, "New project: a folder with a team of models");
                probe("newproject", &b);
                if b.clicked() {
                    self.open_dialog(false);
                }
                self.pb_sidebar_menu(ui);
            });
        });
        let list = self.pj.projects.clone();
        if list.is_empty() {
            super::sidebar::hint(ui, "A folder of yours with a team of models.");
            return;
        }
        // (the chats below keep room for four of them)
        let max_h = (ui.available_height() * 0.34).min(ui.available_height() - 190.0).clamp(68.0, 280.0);
        let mut beside: Option<String> = None;
        let mut rest: Option<(String, bool)> = None;
        let mut gone: Option<String> = None;
        egui::ScrollArea::vertical().id_salt("projects").max_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for p in &list {
                let pid = str_of(p, "id").to_string();
                let selected = self.cur.as_deref() == Some(pid.as_str()) || self.cur_sub().and_then(|s| self.find_sub(&s)).map(|(x, _)| x == pid).unwrap_or(false);
                let w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 34.0), Sense::hover());
                let resp = ui.interact(rect, egui::Id::new(("prow", &pid)), Sense::click());
                probe(&format!("proj:{}", pid), &resp);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, str_of(p, "name")));
                row_bg(ui, rect, &resp, selected);
                // a sub-agent waiting for the owner is not "working" (it counts under "waiting for you")
                let nsub = self.project_working_count(&pid);
                // (a question at the end of a reply waits for the owner as well)
                let (asks, new, bad) = self.project_news(&pid);
                let nwait = self.waiting_for(&pid).len() + asks;
                let local = p["boundary"]["mode"] == json!("local-only");
                let y = rect.center().y;
                let pt = ui.painter();
                row_icon(pt, rect, if selected { ic::FOLDER_OPEN } else { ic::FOLDER }, if nwait > 0 { WAIT() } else if nsub > 0 { ACCENT() } else { MUTED() });
                let mut right = rect.right() - 6.0;
                if nwait > 0 {
                    right -= pill(pt, egui::pos2(right, y), &format!("{} for you", nwait), WAIT());
                }
                if nsub > 0 {
                    right -= pill(pt, egui::pos2(right, y), &format!("{} working", nsub), ACCENT());
                }
                if bad > 0 {
                    right -= pill(pt, egui::pos2(right, y), &format!("{} failed", bad), BAD());
                } else if new > 0 {
                    right -= pill(pt, egui::pos2(right, y), &format!("{} new", new), OK());
                }
                if self.paused(&pid) {
                    right -= pill(pt, egui::pos2(right, y), "paused", MUTED());
                }
                if local {
                    pt.text(egui::pos2(right - 7.0, y), egui::Align2::CENTER_CENTER, ic::LOCK, icons(10.5), alpha(MUTED(), 0.8));
                    right -= 18.0;
                }
                // (it may leave this PC: always in sight, with the name of who gets it)
                let resp = if let Some(who) = p["away"].as_str() {
                    pt.text(egui::pos2(right - 7.0, y), egui::Align2::CENTER_CENTER, ic::CLOUD, icons(12.0), WARN());
                    right -= 20.0;
                    resp.on_hover_text(format!("Does not stay on this PC: tasks can run in the cloud, at {}", who))
                } else {
                    resp
                };
                let g = one_line(pt, str_of(p, "name"), sans(13.5), TEXT(), right - rect.left() - WORDS - TIGHT);
                pt.galley(egui::pos2(rect.left() + WORDS, y - g.size().y / 2.0), g, TEXT());
                let resp = resp.on_hover_text(format!("{}{}", str_of(p, "folder"), if local { "\nLocal models only: no text from this project goes to a cloud model" } else { "" }));
                let held = self.paused(&pid);
                resp.context_menu(|ui| {
                    let b = ui.button("Open beside");
                    probe("menu:beside", &b);
                    if b.clicked() {
                        beside = Some(pid.clone());
                        ui.close();
                    }
                    let b = ui.button(if held { "Resume" } else { "Pause after this step" });
                    probe("menu:pause", &b);
                    if b.clicked() {
                        rest = Some((pid.clone(), held));
                        ui.close();
                    }
                    let b = ui.button("Delete");
                    probe("menu:delete", &b);
                    if b.clicked() {
                        gone = Some(pid.clone());
                        ui.close();
                    }
                });
                if resp.clicked() && ui.input(|i| i.modifiers.command) {
                    beside = Some(pid.clone());
                } else if resp.clicked() {
                    if !selected {
                        self.pj.tab = Tab::Home;
                    }
                    self.side_open = false;
                    self.select(&pid);
                }
            }
        });
        if let Some(p) = beside {
            self.beside_open(Some(&p), None);
        }
        if let Some(p) = gone {
            self.project_gone_ask(&p);
        }
        match rest {
            Some((p, true)) => self.pause_end(&p),
            Some((p, false)) => self.pause_do(&p, false),
            None => {}
        }
    }

    /// sub-agent rows under a session row: role, model badge, live status. Several of one role share a row
    pub(super) fn sub_rows(&mut self, ui: &mut egui::Ui, r: &Value) {
        let all = r["subs"].as_array().cloned().unwrap_or_default();
        // the dispatcher's sub-agents nest under its row (one level deeper)
        let mut subs: Vec<(Value, f32)> = vec![];
        for s in all.iter().filter(|s| s["via"].is_null() || !all.iter().any(|d| d["id"] == s["via"])) {
            subs.push((s.clone(), if s["via"].is_null() { 0.0 } else { 14.0 }));
            if s["kind"] == json!("dispatch") {
                for c in all.iter().filter(|c| c["via"] == s["id"]) {
                    subs.push((c.clone(), 14.0));
                }
            }
        }
        // several with the same role share a row that opens: four judges are "judge 4"
        let chat = str_of(r, "id").to_string();
        for (ind, g) in groups(subs) {
            if g.len() == 1 {
                self.sub_row(ui, &g[0], ind);
                continue;
            }
            let key = group_key(&chat, &g[0]);
            // (the one that is shown on the page is never out of sight)
            let shown = g.iter().any(|s| self.cur.as_deref() == Some(str_of(s, "id")));
            let open = shown || self.pj.groups.contains(&key);
            let (top, fresh) = (ui.cursor().min, egui::Id::new(("subs-fresh", &key)));
            if self.group_row(ui, &key, &g, ind, open) && !shown && !self.pj.groups.remove(&key) {
                self.pj.groups.insert(key);
                ui.data_mut(|d| d.insert_temp(fresh, true));
            }
            if open {
                for s in &g {
                    self.sub_row(ui, s, ind + 14.0);
                }
                // just opened: what came out of it is in sight, also at the lower end of the list
                if ui.data_mut(|d| d.remove_temp::<bool>(fresh)).is_some() {
                    ui.scroll_to_rect(egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.min_rect().bottom())), None);
                }
            }
        }
    }
    /// one row for several of the same role: how many, and how they stand. True: it was clicked
    fn group_row(&mut self, ui: &mut egui::Ui, key: &str, g: &[Value], ind: f32, open: bool) -> bool {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 22.0), Sense::click());
        let role = str_of(&g[0], "role");
        probe(&format!("subs:{}", key), &resp);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}, {}", g.len(), role, if open { "open" } else { "closed" })));
        let x0 = rect.left() + ind;
        let inner = egui::Rect::from_min_max(egui::pos2(x0 + 18.0, rect.top()), rect.right_bottom());
        if resp.hovered() {
            ui.painter().rect_filled(inner, SMALL, BG3());
        }
        ui.painter().line_segment([egui::pos2(x0 + 12.0, rect.top()), egui::pos2(x0 + 12.0, rect.center().y)], Stroke::new(1.0, LINE()));
        ui.painter().line_segment([egui::pos2(x0 + 12.0, rect.center().y), egui::pos2(x0 + 18.0, rect.center().y)], Stroke::new(1.0, LINE()));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner.shrink2(egui::vec2(6.0, 1.0))).layout(Layout::left_to_right(Align::Center)));
        child.style_mut().interaction.selectable_labels = false;
        child.spacing_mut().item_spacing.x = TIGHT;
        let (state, words) = stand(g);
        dot(&mut child, state);
        child.label(RichText::new(role).font(bold(12.0)).color(TEXT()));
        child.label(RichText::new(g.len().to_string()).font(sans(11.5)).color(MUTED()));
        child.label(RichText::new(if open { ic::DOWN } else { ic::RIGHT }).font(icons(9.0)).color(MUTED()));
        let col = match state {
            "waiting" => WAIT(),
            "working" => ACCENT(),
            "error" => BAD(),
            _ => MUTED(),
        };
        child.add(egui::Label::new(RichText::new(&words).font(sans(11.0)).color(col)).truncate());
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if open { "Click to close" } else { "Click to see each one" }).clicked()
    }
    fn sub_row(&mut self, ui: &mut egui::Ui, s: &Value, ind: f32) {
        {
            let id = str_of(s, "id").to_string();
            let selected = self.cur.as_deref() == Some(id.as_str());
            let w = ui.available_width();
            let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 22.0), Sense::hover());
            let resp = ui.interact(rect, egui::Id::new(("srow", &id)), Sense::click());
            probe(&format!("sub:{}", id), &resp);
            let x0 = rect.left() + ind;
            let inner = egui::Rect::from_min_max(egui::pos2(x0 + 18.0, rect.top()), rect.right_bottom());
            if selected {
                ui.painter().rect_filled(inner, SMALL, SELECTED());
            } else if resp.hovered() {
                ui.painter().rect_filled(inner, SMALL, BG3());
            }
            ui.painter().line_segment([egui::pos2(x0 + 12.0, rect.top()), egui::pos2(x0 + 12.0, rect.center().y)], Stroke::new(1.0, LINE()));
            ui.painter().line_segment([egui::pos2(x0 + 12.0, rect.center().y), egui::pos2(x0 + 18.0, rect.center().y)], Stroke::new(1.0, LINE()));
            let mut child = ui.new_child(UiBuilder::new().max_rect(inner.shrink2(egui::vec2(6.0, 1.0))).layout(Layout::left_to_right(Align::Center)));
            child.style_mut().interaction.selectable_labels = false;
            child.spacing_mut().item_spacing.x = TIGHT;
            // (one that has not begun waits for the paused project)
            let st = if str_of(s, "status") == "queued" && self.find_sub(&id).is_some_and(|x| self.paused(&x.0)) { "paused".to_string() } else { str_of(s, "status").to_string() };
            let dot_st = match st.as_str() {
                "working" | "queued" => "working",
                "waiting" => "waiting",
                "failed" | "refused" => "error",
                _ => "idle",
            };
            dot(&mut child, dot_st);
            child.label(RichText::new(str_of(s, "role")).font(bold(12.0)).color(TEXT()));
            badge(&mut child, str_of(&s["model"], "provider"));
            let col = match st.as_str() {
                "refused" | "failed" => BAD(),
                "waiting" => WAIT(),
                "working" | "queued" => ACCENT(),
                "done" => OK(),
                _ => MUTED(),
            };
            resp.clone().on_hover_text(format!("{} on {}: {}", str_of(s, "role"), str_of(s, "modelLabel"), str_of(s, "task")));
            if resp.clicked() && !selected {
                self.select(&id);
            }
            // while it works or waits: which model it is, and that; the marks below are about finished work
            if matches!(st.as_str(), "working" | "queued" | "paused" | "waiting") {
                child.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (t, f) = if st == "waiting" { ("for you", bold(11.0)) } else { (st.as_str(), sans(11.0)) };
                    ui.label(RichText::new(t).font(f).color(col));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(str_of(s, "modelLabel")).font(sans(11.0)).color(PRE_TEXT())).truncate());
                    });
                });
                return;
            }
            if s["notes"] == json!(true) {
                // the owner's note on this model went to the orchestrator with this result
                child.label(RichText::new("notes").font(sans(10.0)).color(WARN())).on_hover_text("Owner's notes applied: the architect got your note on this model with its result");
            }
            if let Some(v) = s["verdict"].as_str() {
                child.label(RichText::new(verdict_word(&v)).font(sans(10.0)).color(if v == "APPROVE" { OK() } else { BAD() })).on_hover_text("This review's verdict");
            }
            if s["rejected"] == json!(true) {
                child.label(RichText::new("rejected").font(sans(10.0)).color(BAD())).on_hover_text("A review ended with VERDICT: REJECT: Apply stays locked and the architect has it as an escalation");
            } else if s["unverified"] == json!(true) {
                child.label(RichText::new("unverified").font(sans(10.0)).color(BAD())).on_hover_text("This model is marked always verify: its work needs a review by a different model");
            } else if s["override"] == json!(true) {
                child.label(RichText::new("override").font(sans(10.0)).color(WARN())).on_hover_text("You applied this without a review (Override)");
            }
            let extra = if s["worktree"] == json!(true) && s["applied"] != json!(true) && st == "done" { ", diff" } else if s["applied"] == json!(true) { ", applied" } else { "" };
            child.add(egui::Label::new(RichText::new(format!("{}{}", st, extra)).font(sans(11.0)).color(col)).truncate());
        }
    }

    pub(super) fn open_dialog(&mut self, clone: bool) {
        let first_local = self.pj.catalogue.iter().find(|m| m["enabled"] == json!(true)).map(mkey).unwrap_or_default();
        let orch = self.model["cardId"].as_str().map(|c| format!("local/{}", c)).filter(|k| self.pj.catalogue.iter().any(|m| mkey(m) == *k)).unwrap_or(first_local);
        // (the tutorial shows what everybody else sees)
        let simple = !clone && self.nocode && !self.tour_on();
        self.pj.dlg = Some(NewProj { clone, folder: self.folder.trim().to_string(), orch, simple, ..Default::default() });
    }
    /// a new project for somebody who does not write code: what do they want to make? The rest is Vabrik's to choose (nocode.rs)
    fn wish_dialog(&mut self, ctx: &egui::Context, mut d: NewProj) {
        let (mut close, mut go) = (false, false);
        let m = self.cat_row(&self.pick.cat["last"]).map(|r| str_of(r, "label").to_string()).unwrap_or_default();
        // (its company works on it anyway; the others that the person is signed in to can be let in)
        let own = str_of(&self.pick.cat["last"], "provider").to_string();
        let ready = |p: &str| p != own && p != crate::service::PROVIDER && self.pj.catalogue.iter().any(|r| r["provider"] == json!(p) && r["enabled"] == json!(true) && r["signin"] == json!("signed-in"));
        let others: Vec<String> = crate::projects::CLOUD_PROVIDERS.iter().filter(|p| ready(p)).map(|p| p.to_string()).collect();
        let r = egui::Modal::new(egui::Id::new("newwish")).backdrop_color(dim(140)).frame(super::dialog_frame()).show(ctx, |ui| {
            ui.set_width(460.0_f32.min(ctx.content_rect().width() - 80.0));
            ui.spacing_mut().item_spacing.y = GAP;
            ui.label(RichText::new("What do you want to make?").font(display(19.0)).color(TEXT()));
            let r = ui.add_enabled(!d.busy, TextEdit::multiline(&mut d.wish).desired_rows(4).desired_width(f32::INFINITY).font(sans(14.0)).char_limit(4000).hint_text("A website for my bakery, with opening hours, photos and a page to order cakes"));
            probe("np:wish", &r);
            if ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            go = r.has_focus() && ui.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Enter));
            let who = if m.is_empty() { "The model you used last".to_string() } else { m };
            muted(ui, format!("{} leads the project and picks a team that builds and checks it. Vabrik makes the folder, and saves finished work there without asking you. You can change all of it later on the project's page.", who), 12.5);
            if !own.is_empty() && own != "local" && own != crate::service::PROVIDER {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("How much it may use").font(sans(13.0)).color(TEXT()));
                    super::autoui::aim_pick(ui, "np:aim", &mut d.aim);
                });
                muted(ui, d.aim.say(), 12.0);
                if !others.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("May also work on it").font(sans(13.0)).color(TEXT()));
                        for p in &others {
                            let mut on = d.providers.contains(p);
                            let b = tick(ui, !d.busy, &mut on, crate::projects::provider_name(p));
                            probe(&format!("np:also:{}", p), &b);
                            if b.on_hover_text(format!("Lets models of {} take roles in the team. They see the project's files", crate::projects::provider_name(p))).changed() {
                                if on { _ = d.providers.insert(p.clone()) } else { _ = d.providers.remove(p) }
                            }
                        }
                    });
                }
            }
            if let Some(m) = &d.msg {
                notice(ui, "error", None, m, &[]);
            }
            ui.horizontal(|ui| {
                let b = primary(ui, !d.busy && !d.wish.trim().is_empty(), if d.busy { "One moment" } else { "Start" });
                probe("np:start", &b);
                go |= b.clicked();
                let b = button(ui, !d.busy, "More choices");
                probe("np:more", &b);
                if b.on_hover_text("Choose the folder, the model and what may leave this PC yourself").clicked() {
                    d.simple = false;
                }
                let b = button(ui, true, "Cancel");
                probe("np:cancel", &b);
                close |= b.clicked();
            });
        });
        close |= r.should_close();
        if go && !d.busy && !d.wish.trim().is_empty() {
            (d.busy, d.msg) = (true, None);
            let (w, aim, more) = (d.wish.clone(), d.aim, d.providers.iter().filter(|p| others.contains(p)).cloned().collect::<Vec<_>>());
            self.op(Op::Proj(POp::Wished), move |be| be.project_wish(&w, None, Some(aim), &more));
        }
        if !close {
            self.pj.dlg = Some(d);
        }
    }

    // ---------------------------------------------------------------- New project / Clone dialog
    pub(super) fn proj_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.pj.dlg.take() else { return };
        if d.simple {
            return self.wish_dialog(ctx, d);
        }
        let cat = self.pj.catalogue.clone();
        let mut close = false;
        let mut submit = false;
        let mut browse = false;
        let r = egui::Modal::new(egui::Id::new("newproj")).backdrop_color(dim(140)).frame(super::dialog_frame()).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new(if d.clone { "Clone a repository" } else { "New project" }).font(display(19.0)).color(TEXT()));
            ui.add_space(TIGHT);
            if d.clone {
                muted(ui, "Repository address (https://, ssh://, git@host:path, or a local folder)", 12.0);
                let r = ui.add(TextEdit::singleline(&mut d.url).font(mono(12.0)).desired_width(f32::INFINITY));
                probe("np:url", &r);
                muted(ui, "Clone into this folder (a new subfolder is made)", 12.0);
            } else {
                if let Some(s) = self.pb_dialog_pick(ui, &mut d.playbook) {
                    muted(ui, s, 11.0);
                }
                ui.add_space(HAIR);
                muted(ui, if d.playbook.is_empty() { "Name" } else { "Name (empty: the folder's name)" }, 12.0);
                let r = ui.add(TextEdit::singleline(&mut d.name).desired_width(f32::INFINITY));
                probe("np:name", &r);
                muted(ui, "Folder", 12.0);
            }
            ui.horizontal(|ui| {
                let w = ui.available_width() - super::pickui::browse_room(ui);
                let r = ui.add(TextEdit::singleline(&mut d.folder).font(mono(12.0)).desired_width(w));
                probe("np:folder", &r);
                let b = button(ui, !d.busy, "Browse");
                probe("np:browse", &b);
                browse = b.on_hover_text("Choose the folder in a window").clicked();
            });
            if d.clone {
                muted(ui, "Name (optional)", 12.0);
                ui.add(TextEdit::singleline(&mut d.name).desired_width(f32::INFINITY));
            }
            let from_pb = !d.clone && !d.playbook.is_empty();
            if from_pb {
                muted(ui, "Architect, data boundary, team, contracts, rules and policies come from the playbook. A folder under a local-only root stays local-only whatever the playbook says.", 12.0);
            } else {
                muted(ui, "Architect (the model at the helm; add a dispatcher later on the Team tab)", 12.0);
                model_combo(ui, "np:orch", &mut d.orch, &cat, true);
                ui.add_space(TIGHT);
                muted(ui, "Where its text may go", 12.0);
                ui.horizontal(|ui| {
                    seg(ui, |ui| for (v, label) in [(false, "Local models only"), (true, "Cloud models too")] {
                        if seg_btn(ui, d.cloud == v, label, None).clicked() {
                            d.cloud = v;
                        }
                    });
                    for p in crate::projects::CLOUD_PROVIDERS {
                        let mut on = d.providers.contains(p);
                        if tick(ui, d.cloud, &mut on, crate::projects::provider_name(p)).changed() {
                            if on {
                                d.providers.insert(p.into());
                            } else {
                                d.providers.remove(p);
                            }
                        }
                    }
                });
            }
            if !from_pb && !d.clone && d.orch.split('/').next() != Some(crate::service::PROVIDER) {
                ui.horizontal_wrapped(|ui| {
                    let b = tick(ui, true, &mut d.auto, "The architect sets up the team");
                    probe("np:auto", &b);
                    b.on_hover_text("It picks the roles, their models and the test command, and changes them while it works. Off: you add the roles yourself on the Team page");
                    if d.auto {
                        super::autoui::aim_pick(ui, "np:aim", &mut d.aim);
                    }
                });
            }
            muted(ui, "Folders under a local-only root (state\\boundary.json) stay local-only. Claude, Gemini, Codex and Devin run through their own CLIs' sign-ins.", 11.5);
            if let Some(m) = &d.msg {
                notice(ui, "error", None, m, &[]);
            }
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                let b = primary(ui, !d.busy, if d.clone { "Clone" } else { "Create" });
                probe("np:create", &b);
                if b.clicked() {
                    submit = true;
                }
                if button(ui, true, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if r.should_close() {
            close = true;
        }
        if browse {
            self.folder_pick(true, d.folder.clone());
        }
        if submit {
            d.busy = true;
            d.msg = None;
            let (pv, id) = d.orch.split_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
            let orch = json!({"provider": pv, "id": id});
            let boundary = if d.cloud { json!({"mode": "cloud-ok", "providers": d.providers.iter().collect::<Vec<_>>()}) } else { json!({"mode": "local-only"}) };
            let (name, folder, url) = (d.name.trim().to_string(), d.folder.trim().to_string(), d.url.trim().to_string());
            if d.clone {
                self.op(Op::Proj(POp::Created), move |be| be.project_clone(&url, &folder, Some(&name), &orch));
            } else if !d.playbook.is_empty() {
                let pb = d.playbook.clone();
                let (pb2, f2, n2) = (pb.clone(), folder.clone(), name.clone());
                self.op(Op::Proj(POp::Pb(super::pbui::PbOp::Created { playbook: pb, folder, name })), move |be| be.project_from_playbook(&pb2, &f2, &n2));
            } else {
                // (one that is paid by use would pay for each role as well: the person picks those)
                let auto = (d.auto && orch["provider"] != json!(crate::service::PROVIDER)).then_some(d.aim);
                self.op(Op::Proj(POp::Created), move |be| {
                    let v = be.project_create(&name, &folder, &orch, Some(&boundary))?;
                    match auto {
                        Some(a) => be.project_auto(str_of(&v, "id"), Some(true), Some(a.word())),
                        None => Ok(v),
                    }
                });
            }
        }
        if !close {
            self.pj.dlg = Some(d);
        }
    }

    /// "Delete" was pressed: the program says what goes and what stays, and that is the question
    fn project_gone_ask(&mut self, pid: &str) {
        let p = pid.to_string();
        self.pj.busy.insert(p.clone());
        self.op(Op::Proj(POp::Gone { pid: p.clone() }), move |be| be.project_gone_ask(&p));
    }
    /// yes to it: what is open of it closes
    /// what was chosen is done, unless its maker is not in the project yet: then the question comes first (byword.rs). `yes`: its mark
    pub(super) fn let_do(&mut self, pid: &str, again: LetAgain, yes: Option<String>) {
        let p = pid.to_string();
        // (the team may have got another role while the question stood there)
        let again = match again {
            LetAgain::Roles { draft, .. } if yes.is_some() => LetAgain::Roles { save: self.roles_now(pid, &draft), draft },
            x => x,
        };
        let (models, op): (Vec<Value>, Op) = match &again {
            LetAgain::Roles { draft, save } => (save.iter().flat_map(|r| [r["model"].clone(), r["helpers"].clone()]).collect(), Op::Proj(POp::Saved { pid: p.clone(), roles: Some(draft.clone()) })),
            LetAgain::Patch(v) => (vec![v["architect"].clone(), v["dispatcher"].clone()], Op::Proj(POp::Saved { pid: p.clone(), roles: None })),
            LetAgain::Chat { sid, model } => (vec![model.clone()], Op::Pick(super::pickui::PickOp::Set { sid: sid.clone() })),
            LetAgain::Next { model, .. } => (vec![model.clone()], Op::Pick(super::pickui::PickOp::May)),
        };
        if matches!(again, LetAgain::Roles { .. } | LetAgain::Patch(_)) {
            self.pj.busy.insert(p.clone());
        }
        self.pj.let_n += 1;
        let n = self.pj.let_n;
        self.pj.letting.push((n, p.clone(), again.clone()));
        let l = self.pj.letting.len();
        self.pj.letting.drain(..l.saturating_sub(20));
        self.op(op, move |be| {
            let r = be.byword_first(&p, &models, yes.as_deref(), |be| match &again {
                LetAgain::Roles { save, .. } => be.project_set_roster(&p, save),
                LetAgain::Patch(v) => be.project_update(&p, v),
                LetAgain::Chat { sid, model } => be.chat_set(sid, Some(model), None, None),
                LetAgain::Next { dir, model } => be.may_answer(Some(&p), &crate::util::resolve(&be.cfg.workspace, dir), model).map(|_| Value::Null),
            });
            r.map(|mut v| {
                if v["ask"].is_string() {
                    v["let"] = json!(n);
                }
                v
            })
        });
    }
    /// the roles as they are written on the page, with what changed in the project meanwhile
    fn roles_now(&self, pid: &str, draft: &[Value]) -> Vec<Value> {
        match (self.pj.bases.get(pid), self.proj_rc(pid)) {
            (Some(b), Some(p)) if *b != p["roster"] => crate::autoteam::merge(draft, b, &p["roster"]),
            _ => draft.to_vec(),
        }
    }
    /// the question that came back in place of what was chosen
    pub(super) fn let_ask(&mut self, q: &Value) {
        if let Some(i) = self.pj.letting.iter().position(|x| json!(x.0) == q["let"]) {
            let (_, pid, again) = self.pj.letting.remove(i);
            self.confirm = Some(super::Confirm::LetIn { pid, text: str_of(q, "ask").into(), mark: str_of(q, "mark").into(), yes: str_of(q, "button").into(), again });
        }
    }
    pub(super) fn project_gone(&mut self, pid: &str, mark: String) {
        let of = |id: &str| id == pid || self.find_sub(id).is_some_and(|x| x.0 == pid) || self.sessions.iter().any(|r| r["id"] == json!(id) && r["project"] == json!(pid));
        if self.cur.as_deref().is_some_and(of) {
            self.start_page();
        }
        let p = pid.to_string();
        self.pj.busy.insert(p.clone());
        self.op(Op::Proj(POp::Gone { pid: p.clone() }), move |be| be.project_gone(&p, &mark));
    }

    // ---------------------------------------------------------------- project page
    /// the head of a project's pages: who leads it, what it may use, and the tabs. It stays put while the page scrolls
    pub(super) fn project_head(&mut self, ui: &mut egui::Ui, pid: &str) {
        let Some(p) = self.proj_rc(pid) else {
            muted(ui, "This project is gone.", 13.0);
            return;
        };
        let mut go_sub: Option<String> = None;
        let mut go_board = false;
        // the tabs, and at the end of their line what holds for the whole project; under them where the window is narrow
        let wide = ui.available_width() > 860.0;
        let need = self.needs_you_count(&p);
        let line = self.project_tabs(ui, pid, need);
        let mut row = ui.new_child(UiBuilder::new().max_rect(line).layout(Layout::left_to_right(Align::Center)));
        let hr = {
            let ui = if wide { &mut row } else { &mut *ui };
            let lay = |ui: &mut egui::Ui, add: &mut dyn FnMut(&mut egui::Ui)| {
                if wide { ui.with_layout(Layout::right_to_left(Align::Center), |ui| add(ui)).response } else { ui.horizontal(|ui| add(ui)).response }
            };
            lay(ui, &mut |ui| {
                ui.set_min_height(30.0);
                ui.spacing_mut().item_spacing.x = GAP;
                let b = button(ui, true, "New chat").on_hover_text("A chat with the architect. Writing below starts one too.");
                probe("projnewchat", &b);
                if b.clicked() {
                    self.start_page();
                    self.pick.place = Some(pid.into());
                }
                self.pause_button(ui, &p);
                let b = icon_button(ui, !self.pj.busy.contains(pid), ic::DELETE, false, "Delete this project. You are asked first, and its folder stays");
                probe("projdelete", &b);
                if b.clicked() {
                    self.project_gone_ask(pid);
                }
                // where its text may go, and which PCs may work on it (nodes.rs)
                if p["boundary"]["mode"] == json!("local-only") {
                    chip(ui, "local models only", None).on_hover_text(if p["forcedLocal"] == json!(true) { "Locked by where the folder is: nothing from this project goes to a cloud model" } else { "Nothing from this project goes to a cloud model" });
                } else {
                    let pv: Vec<String> = p["boundary"]["providers"].as_array().map(|a| a.iter().map(|x| crate::projects::provider_name(x.as_str().unwrap_or("")).to_string()).collect()).unwrap_or_default();
                    chip(ui, &if pv.is_empty() { "no cloud model allowed yet".into() } else { format!("may use {}", pv.join(", ")) }, Some(ACCENT())).on_hover_text("Cloud models this project's text may be sent to. What was sent: Records, Sent to the cloud");
                }
                if let Some(who) = p["away"].as_str() {
                    let r = chip(ui, &format!("runs in the cloud: {}", who), Some(WARN())).on_hover_text("Tasks started on the Git page go there. You can turn it off on the same page");
                    probe("awaychip", &r);
                }
                if p["forcedLocal"] == json!(true) {
                    let r = chip(ui, "this PC only", None).on_hover_text(str_of(&p, "reachLock"));
                    probe("reachchip", &r);
                } else if p["boundary"]["reach"] == json!("my-pcs") {
                    let r = chip(ui, "my PCs", Some(LOGO2())).on_hover_text("Roles may also run on your paired PCs");
                    probe("reachchip", &r);
                }
                // sub-agents waiting for the owner's approval: click opens the first one
                let waits = self.waiting_for(pid);
                if !waits.is_empty() {
                    let c = chip(ui, &format!("{} waiting for you", waits.len()), Some(WAIT())).on_hover_text(waits.iter().map(|w| format!("{} wants to {} {}", w.role, w.tool, w.what)).collect::<Vec<_>>().join("\n")).interact(Sense::click());
                    probe("projheader:waiting", &c);
                    if c.clicked() {
                        go_sub = Some(waits[0].sub.clone());
                    }
                }
                // sign-offs without passing tests that the owner has not marked as seen
                let unseen: Vec<Value> = p["testWaivers"].as_array().map(|a| a.iter().filter(|w| w["seen"] != json!(true)).cloned().collect()).unwrap_or_default();
                if !unseen.is_empty() {
                    let tip = unseen.iter().map(|w| format!("{}: {}", w["tasks"].as_array().map(|a| a.iter().map(|t| str_of(t, "id").to_string()).collect::<Vec<_>>().join(", ")).unwrap_or_default(), str_of(w, "reason"))).collect::<Vec<_>>().join("\n");
                    let c = chip(ui, &format!("{} signed off untested", unseen.len()), Some(BAD())).on_hover_text(format!("{}\n(click: open the Board)", tip)).interact(Sense::click());
                    probe("projheader:untested", &c);
                    if c.clicked() {
                        go_board = true;
                    }
                }
                let bp = App::open_proposals(&p);
                if bp > 0 {
                    let c = chip(ui, &plural(bp, "brief change"), Some(WAIT())).on_hover_text("The architect proposed a change to the project brief: Accept or Reject it under Team, Memory");
                    probe("projheader:proposal", &c);
                }
            })
        };
        probe("projheader", &hr);
        if let Some(s) = go_sub {
            self.select(&s);
            return;
        }
        if go_board {
            self.pj.tab = Tab::Board;
        }
        if self.scroll_probe.as_deref() == Some("projheader") {
            self.scroll_probe = None;
            hr.scroll_to_me(Some(Align::Min));
        }
    }
    /// what came of the last action, over the foot of the page: a page never moves under the pointer. Good news leaves
    /// by itself, a failure stays until it is closed
    pub(super) fn project_note(&mut self, ui: &mut egui::Ui, pid: &str) {
        let Some((t, err)) = self.pj.note.get(pid).cloned() else {
            self.pj.note_at.remove(pid);
            return;
        };
        let now = self.now();
        let since = match self.pj.note_at.get(pid) {
            Some((shown, at)) if *shown == t => *at,
            _ => {
                self.pj.note_at.insert(pid.to_string(), (t.clone(), now));
                now
            }
        };
        let age = (now - since) as f32;
        let life = 3.0 + t.chars().count() as f32 * 0.05;
        if !err && age > life {
            self.pj.note.remove(pid);
            self.pj.note_at.remove(pid);
            return;
        }
        let a = if err { 1.0 } else { ((life - age) / 0.4).clamp(0.0, 1.0) };
        let area = ui.available_rect_before_wrap();
        let mut close = false;
        egui::Area::new(ui.scope_id().with(("note", pid))).order(egui::Order::Foreground).interactable(err).pivot(egui::Align2::CENTER_BOTTOM).fixed_pos(egui::pos2(area.center().x, area.bottom() - 8.0)).show(ui.ctx(), |ui| {
            ui.set_opacity(a);
            let shadow = egui::epaint::Shadow { offset: [0, 6], blur: 20, spread: 0, color: dim(110) };
            let r = Frame::new().fill(BG3()).stroke(Stroke::new(1.0, if err { alpha(BAD(), 0.6) } else { MENU_HOVER() })).corner_radius(BOX).shadow(shadow).inner_margin(pad(WIDE, GAP)).show(ui, |ui| {
                ui.set_max_width((area.width() - 80.0).clamp(200.0, 620.0));
                ui.horizontal_top(|ui| {
                    if err {
                        let b = icon_button(ui, true, ic::CLOSE, false, "Close");
                        probe("projnote:close", &b);
                        close = b.clicked();
                    } else {
                        icon(ui, ic::CHECK, 13.0, OK());
                    }
                    ui.add(egui::Label::new(RichText::new(&t).font(sans(13.0)).color(if err { ERR_TEXT() } else { TEXT() })).wrap());
                });
            });
            probe("projnote", &r.response);
        });
        if close {
            self.pj.note.remove(pid);
        } else if !err {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(if life - age < 0.45 { 16 } else { 200 }));
        }
    }
    pub(super) fn project_page(&mut self, ui: &mut egui::Ui, pid: &str) {
        let Some(p) = self.proj_rc(pid) else { return };
        ui.add_space(TIGHT);
        match self.pj.tab {
            Tab::Home => self.home_tab(ui, &p),
            Tab::Team => self.team_tab(ui, &p),
            Tab::Files => self.files_tab(ui, &p),
            Tab::Pages => self.pages_tab(ui, &p),
            Tab::Git => self.git_tab(ui, &p),
            Tab::Sessions => self.sessions_tab(ui, &p),
            Tab::Escalations => self.escalations_tab(ui, &p),
            Tab::Egress => self.egress_tab(ui, &p),
            Tab::Score => self.score_tab(ui, &p),
            Tab::Board => self.board_tab(ui, &p),
            Tab::Memory => self.memory_tab(ui, &p),
            Tab::Rules => self.rules_tab(ui, &p),
            Tab::Queue => self.queue_tab(ui, &p),
            Tab::Policies => {
                self.policies_tab(ui, &p);
                ui.add_space(GAP);
                self.runs_section(ui);
            }
            // drawn by main_area below the header, across the whole width (tlview.rs)
            Tab::Timeline => return,
        }
        ui.add_space(WIDE);
    }

    /// the dispatcher's escalations (each: kind, text, the architect's answer), the runs and the sign-offs
    fn escalations_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        intro(ui, "Where the dispatcher had to come back to the architect.", "Vabrik makes the dispatcher come back to the architect at fixed moments: a plan change, a review that rejects work, a third failed try at one step, a refusal, and before anything counts as done. Only the architect can sign off.");
        ui.add_space(TIGHT);
        let list = p["escalations"].as_array().cloned().unwrap_or_default();
        if list.is_empty() {
            muted(ui, "None yet.", 12.0);
        }
        for (i, e) in list.iter().rev().take(100).enumerate() {
            let open = e["answer"].is_null();
            let tried = crate::checkin::is(e);
            let col = match str_of(e, "kind") {
                "done" | crate::checkin::CHECKIN => OK(),
                "refusal" | "disagreement" | "third-failure" | "incomplete-report" | crate::halts::STOPPED => BAD(),
                _ => WARN(),
            };
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    chip(ui, if tried { "can be tried" } else { str_of(e, "kind") }, Some(col));
                    ui.label(RichText::new(str_of(e, "id")).font(mono(11.5)).color(MUTED()));
                    ui.label(RichText::new(format!("from {}{}", if e["from"] == json!("dispatcher") { "the dispatcher" } else if e["run"].is_null() { "Vabrik" } else { "the dispatcher (forced by Vabrik)" }, e["step"].as_u64().map(|s| format!(", step {}", s)).unwrap_or_default())).font(sans(11.5)).color(MUTED()));
                    if let Some(rn) = e["run"].as_str() {
                        ui.label(RichText::new(rn).font(mono(11.0)).color(MUTED()));
                    }
                    ui.label(RichText::new(ago(e["at"].as_u64().unwrap_or(0))).font(sans(11.0)).color(MUTED()));
                });
                ui.add(egui::Label::new(RichText::new(one_line_ui(str_of(e, "text"), 600)).font(sans(12.5)).color(TEXT())).wrap());
                if open {
                    ui.label(RichText::new(if tried { "It stands under \"For you\"." } else if e["kind"] == json!(crate::halts::STOPPED) { "Waiting for you: write to the architect how it goes on." } else { "Waiting for the architect's answer." }).font(sans(12.0)).color(WARN()));
                } else {
                    let who = if tried || e["kind"] == json!(crate::halts::STOPPED) { "Then" } else { "Architect" };
                    ui.add(egui::Label::new(RichText::new(format!("{}: {}", who, str_of(&e["answer"], "text"))).font(sans(12.5)).color(OK())).wrap());
                }
            });
            if i == 0 {
                probe("esc:first", &r.response);
            }
            ui.add_space(HAIR);
        }
        ui.add_space(GAP);
        heading(ui, "Sign-offs");
        let so = p["signoffs"].as_array().cloned().unwrap_or_default();
        if so.is_empty() {
            muted(ui, "Nothing signed off yet: \"done\" exists only when the architect signs off.", 12.0);
        }
        for s in so.iter().rev().take(30) {
            ui.horizontal(|ui| {
                chip(ui, "signed off", Some(OK()));
                ui.label(RichText::new(format!("{} ({})", str_of(s, "role"), str_of(s, "modelLabel"))).font(sans(12.0)).color(MUTED()));
                ui.add(egui::Label::new(RichText::new(str_of(s, "summary")).font(sans(12.5)).color(TEXT())).truncate());
            });
        }
    }


    /// the folder and what git says about it
    pub(super) fn git_header(&mut self, ui: &mut egui::Ui, pid: &str, folder: &str) {
        let g = self.pj.git.get(pid).cloned();
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.horizontal(|ui| {
                icon(ui, ic::FOLDER, 12.5, MUTED());
                ui.add(egui::Label::new(RichText::new(folder).font(sans(12.5)).color(TEXT())).truncate()).on_hover_text(folder);
            });
            match g {
                None | Some(None) => {
                    muted(ui, "Reading git...", 12.0);
                }
                Some(Some(Err(e))) => {
                    ui.add(egui::Label::new(RichText::new(format!("git: {}", e)).font(sans(12.0)).color(BAD())).wrap());
                }
                Some(Some(Ok(v))) if v["isRepo"] != json!(true) => {
                    ui.add(egui::Label::new(RichText::new("Not a git folder: roles that write take turns in it, without branches or a diff to review.").font(sans(12.0)).color(MUTED())).wrap());
                }
                Some(Some(Ok(v))) => {
                    ui.horizontal(|ui| {
                        let n = v["changed"].as_u64().unwrap_or(0) as usize;
                        ui.label(RichText::new(str_of(&v, "branch")).font(din(13.0)).color(TEXT())).on_hover_text(v["upstream"].as_str().map(|u| format!("tracks {}", u)).unwrap_or("no upstream branch".into()));
                        ui.label(RichText::new(if n == 0 { "nothing uncommitted".to_string() } else { plural(n, "changed file") }).font(sans(12.0)).color(if n > 0 { WARN() } else { MUTED() }));
                    });
                    for c in v["commits"].as_array().into_iter().flatten().take(3) {
                        ui.add(egui::Label::new(RichText::new(str_of(c, "subject")).font(sans(12.0)).color(MUTED())).truncate()).on_hover_text(format!("{} {}", str_of(c, "sha"), str_of(c, "when")));
                    }
                }
            }
        });
    }

    /// the architect (at the helm) and the optional dispatcher
    fn helm_section(&mut self, ui: &mut egui::Ui, p: &Value, cat: &[Value]) {
        let pid = str_of(p, "id").to_string();
        let cat = cat.to_vec();
        // architect (at the helm) and the optional dispatcher
        let arch = if p["architect"].is_object() { p["architect"].clone() } else { p["orchestrator"].clone() };
        setting(ui, "Architect", "You talk to it. It plans, hands out the work and signs it off.", "The architect writes the plan, owns the task list, answers escalations and is the only one who can sign off. It never gets commit or push: those are your buttons.", |ui| ui.horizontal(|ui| {
            let mut k = mkey(&arch);
            let before = k.clone();
            model_combo(ui, "orch", &mut k, &cat, true);
            let lv = levels_for(&cat, &k);
            let mut th = str_of(p, "thinking").to_string();
            let th0 = th.clone();
            if k != before {
                th = fit(&cat, &k, &th);
            }
            think_combo(ui, "orch-th", &lv, &mut th);
            if k != before || th != th0 {
                let (pv, id) = k.split_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
                let patch = json!({"architect": {"provider": pv, "id": id}, "thinking": th});
                self.let_do(&pid, LetAgain::Patch(patch), None);
            }
        }));
        setting(ui, "Dispatcher", "Optional: a second model that hands out the jobs, so the architect only plans and decides.", "The architect writes the plan once and gives it to the dispatcher. The dispatcher hands each job to a role and reads the reports. It comes back to the architect when the plan has to change, a review rejects the work, a job fails three times, a role refuses, or everything is done. Worth it for long plans with many jobs, or when the architect is an expensive model: the dispatcher can be a cheaper one. Without a dispatcher, the architect hands out every job itself.", |ui| ui.horizontal(|ui| {
            let has = p["dispatcher"].is_object();
            let mut k = if has { mkey(&p["dispatcher"]) } else { String::new() };
            let before = k.clone();
            let mut none = !has;
            let b = tick(ui, true, &mut none, "none");
            probe("disp:none", &b);
            if self.scroll_probe.as_deref() == Some("disp:none") {
                self.scroll_probe = None;
                b.scroll_to_me(Some(Align::Center));
            }
            if none {
                k.clear();
            } else if k.is_empty() {
                k = mkey(&arch);
            }
            ui.add_enabled_ui(!none, |ui| model_combo(ui, "disp", &mut k, &cat, true));
            let lv = levels_for(&cat, &k);
            let mut th = fit(&cat, &k, str_of(&p["dispatcher"], "thinking"));
            let th0 = str_of(&p["dispatcher"], "thinking").to_string();
            if !none {
                think_combo(ui, "disp-th", &lv, &mut th);
            }
            if k != before || (!none && th != th0) {
                let disp = if k.is_empty() {
                    Value::Null
                } else {
                    let (pv, id) = k.split_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
                    json!({"provider": pv, "id": id, "thinking": th})
                };
                let patch = json!({"dispatcher": disp});
                self.let_do(&pid, LetAgain::Patch(patch), None);
            }
        }));
    }

    fn team_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let cat = self.pj.catalogue.clone();
        let away = p["away"].is_string();

        self.helm_section(ui, p, &cat);
        self.auto_section(ui, p);
        // roster
        ui.horizontal(|ui| {
            heading(ui, "Roles");
            about(ui, "The sub-agents the architect can hand work to. Each role has a name you choose, a model, how many may run at once, what it may do, and one line about its job.");
        });
        ui.add_space(HAIR);
        let mut roster = self.pj.drafts.get(&pid).cloned().unwrap_or_else(|| p["roster"].as_array().cloned().unwrap_or_default());
        let mut changed = false;
        let mut remove = None;
        if roster.is_empty() {
            muted(ui, if crate::autoteam::on(p) { "No roles yet: the architect picks them when you tell it what to make. You can also add your own." } else { "No roles yet: the architect works alone. Add one to give it a coder, a reviewer or a tester." }, 13.0);
            ui.add_space(TIGHT);
        }
        for (i, r) in roster.iter_mut().enumerate() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut k = if r["model"].is_object() { mkey(&r["model"]) } else { String::new() };
                ui.horizontal_wrapped(|ui| {
                    let mut name = str_of(r, "name").to_string();
                    let te = ui.add(fit_field_in(ui, &mut name, "security reviewer", "name", bold(14.0)));
                    probe(&format!("role:{}:name", i), &te);
                    if te.changed() {
                        // (until the owner chooses, its name says what a new one may do)
                        if r["new"] == json!(true) {
                            r["permission"] = json!(crate::projects::starts_as(&name));
                        }
                        r["name"] = json!(name);
                        changed = true;
                    }
                    let k0 = k.clone();
                    model_combo(ui, &format!("role:{}:model", i), &mut k, &cat, false);
                    if let Some(m) = self.suggest_menu(ui, p, i, r) {
                        k = mkey(&m);
                    }
                    if k != k0 {
                        let (pv, id) = k.split_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
                        r["model"] = json!({"provider": pv, "id": id});
                        changed = true;
                    }
                    let lv = levels_for(&cat, &k);
                    let mut th = fit(&cat, &k, str_of(r, "thinking"));
                    let th0 = str_of(r, "thinking").to_string();
                    think_combo(ui, ("role-th", i), &lv, &mut th);
                    if th != th0 {
                        r["thinking"] = json!(th);
                        changed = true;
                    }
                    seg(ui, |ui| {
                        let cur = if r["permission"].is_string() { str_of(r, "permission").to_string() } else { "read".into() };
                        for (pv, label, tip) in [
                            ("read", "read", "Read files and answer. Best for judges and reviewers"),
                            ("write", "write", "Read and change files, but not build or test them"),
                            ("run", "run", "Read and change files, and run commands (build, test, start). The project's permission mode decides what asks you"),
                        ] {
                            let on = cur == pv;
                            let b = seg_btn(ui, on, label, None).on_hover_text(tip);
                            probe(&format!("role:{}:perm:{}", i, pv), &b);
                            if b.clicked() && !on {
                                r["permission"] = json!(pv);
                                r["new"] = json!(false);
                                changed = true;
                            }
                        }
                    });
                    let mut n = r["maxCopies"].as_u64().unwrap_or(1) as u32;
                    if ui.add(egui::DragValue::new(&mut n).range(1..=16).suffix(" at once")).on_hover_text("How many of this role may run at the same time: drag, or click and type").changed() {
                        r["maxCopies"] = json!(n);
                        changed = true;
                    }
                    // (only where the project may use the cloud, and for a role that can work there)
                    if away && crate::cloudwork::can(r) {
                        let mut n = crate::cloudwork::places(r) as u32;
                        let d = ui.add(egui::DragValue::new(&mut n).range(0..=crate::cloudwork::MOST as u32).suffix(" in the cloud"));
                        probe(&format!("role:{}:cloud", i), &d);
                        if d.on_hover_text("How many more of this role may work on Anthropic's computers at the same time. The architect decides which task goes there. 0: none").changed() {
                            r["inCloud"] = json!(n);
                            changed = true;
                        }
                    }
                    let keeps = crate::keeps::remembers(r);
                    let b = toggle(ui, keeps, "remembers").on_hover_text("On: keeps one chat for all its tasks. Off: starts a fresh chat for each task, best for reviewers and judges.");
                    probe(&format!("role:{}:remembers", i), &b);
                    if b.clicked() {
                        r["remembers"] = json!(!keeps);
                        changed = true;
                    }
                    if crate::judged::can_try(r) {
                        let on = crate::judged::tries(r);
                        let b = toggle(ui, on, "runs tests").on_hover_text("On: builds and tests what it judges, in a copy that is thrown away afterwards. Off: only reads it.");
                        probe(&format!("role:{}:tries", i), &b);
                        if b.clicked() {
                            r["tries"] = json!(!on);
                            changed = true;
                        }
                    }
                    // (whom its workers may hand pieces of a task to: subagents.rs)
                    let fits = |m: &Value| crate::subagents::fits(&r["model"], m).is_ok();
                    let mut l: Vec<Value> = cat.iter().filter(|m| m["enabled"] == json!(true) && fits(m)).cloned().collect();
                    let has = crate::subagents::of_role(r).map(mkey);
                    if has.is_some() || !l.is_empty() {
                        let b = toggle(ui, has.is_some(), "subagents").on_hover_text("On: each of them can hand pieces of its task to up to 4 subagents at the same time, which uses more of your plan. Off: each does all of its task itself.");
                        probe(&format!("role:{}:helpers", i), &b);
                        if b.clicked() {
                            // (its own model first, else the first one that can)
                            let own = mkey(&r["model"]);
                            let to = l.iter().find(|m| mkey(m) == own).or(l.first()).filter(|_| has.is_none());
                            r["helpers"] = to.map_or(Value::Null, |m| json!({"provider": m["provider"], "id": m["id"]}));
                            changed = true;
                        }
                    }
                    if let Some(was) = has {
                        // (one that cannot work here any more still shows)
                        if !l.iter().any(|m| mkey(m) == was) {
                            l.extend(cat.iter().find(|m| mkey(m) == was).cloned());
                        }
                        let mut k = was.clone();
                        model_combo(ui, &format!("role{}-help", i), &mut k, &l, false);
                        if k != was {
                            if let Some((p, id)) = k.split_once('/') {
                                r["helpers"] = json!({"provider": p, "id": id});
                                changed = true;
                            }
                        }
                    }
                    if icon_button(ui, true, ic::DELETE, false, "Remove this role").clicked() {
                        remove = Some(i);
                    }
                });
                let mut job = str_of(r, "job").to_string();
                let te = ui.add(TextEdit::singleline(&mut job).desired_width(f32::INFINITY).hint_text("one line: what this role does"));
                probe(&format!("role:{}:job", i), &te);
                let te = te.on_hover_text("Write $ and a skill's name to give the role that skill, such as $release-notes");
                if te.changed() {
                    r["job"] = json!(job);
                    changed = true;
                }
                super::autoui::whose(ui, p, i, r);
                // (how its model does, once enough of its work was looked at)
                if let Some(t) = crate::track::so_far(&self.pj.ext.records, p, r) {
                    let l = ui.add(egui::Label::new(RichText::new(format!("{}.", t)).font(sans(12.0)).color(MUTED())).wrap());
                    probe(&format!("role:{}:track", i), &l);
                    l.on_hover_text("From the project's tests and its judge: how many pieces were right without a second try. Nothing is changed by it.");
                }
            });
            ui.add_space(TIGHT);
        }
        if crate::projects::only_readers(&json!(roster)) {
            let r = ui.scope(|ui| notice(ui, "info", Some("Every role here can only read."), "So the architect has to do the work itself. Choose \"run\" for each role that should do some of it.", &[])).response;
            probe("roles:readers", &r);
            ui.add_space(TIGHT);
        }
        ui.horizontal(|ui| {
            let b = button(ui, true, "Add a role");
            probe("addrole", &b);
            if b.clicked() {
                // a new role starts on the first local model (cloud ones are picked on purpose)
                let first = cat.iter().find(|m| m["enabled"] == json!(true) && m["provider"] == json!("local")).or_else(|| cat.iter().find(|m| m["enabled"] == json!(true))).cloned().unwrap_or(json!({}));
                roster.push(json!({"name": "", "model": {"provider": str_of(&first, "provider"), "id": first["id"]}, "maxCopies": 1, "permission": crate::projects::starts_as(""), "new": true, "thinking": first["effortDefault"], "job": ""}));
                changed = true;
            }
            if self.pj.dirty.contains(&pid) {
                let b = primary(ui, !self.pj.busy.contains(&pid), "Save roles");
                probe("saveroster", &b);
                if b.clicked() {
                    let r2 = self.roles_now(&pid, &roster);
                    self.let_do(&pid, LetAgain::Roles { draft: roster.clone(), save: r2 }, None);
                }
                if button(ui, true, "Undo changes").clicked() {
                    self.pj.drafts.remove(&pid);
                    self.pj.dirty.remove(&pid);
                    changed = false;
                }
            }
        });
        if let Some(i) = remove {
            roster.remove(i);
            changed = true;
        }
        if changed {
            if !self.pj.drafts.contains_key(&pid) {
                self.pj.bases.insert(pid.clone(), p["roster"].clone());
            }
            self.pj.drafts.insert(pid.clone(), roster.clone());
            self.pj.dirty.insert(pid.clone());
        }
        // roles on the owner's other PCs: where each runs, and what to use when that PC is unavailable
        self.node_roles(ui, p);
        ui.add_space(GAP);
        self.contracts_section(ui, p);
        ui.add_space(WIDE);
        // where this project's work may run (nodes.rs)
        self.reach_row(ui, p);
        self.swarm_row(ui, p);
        self.tests_section(ui, p);
        self.checkin_row(ui, p);
        self.kit_row(ui, p);
        self.testpack_row(ui, &pid, roster.len());
        // templates
        setting(ui, "Templates", "Keep these roles for another project.", "", |ui| ui.horizontal_wrapped(|ui| {
            ui.add(fit_field(ui, &mut self.pj.tpl_name, "Two coders and a judge", "template name"));
            let b = button(ui, !self.pj.tpl_name.trim().is_empty() && !roster.is_empty(), "Save as template");
            probe("savetpl", &b);
            if b.clicked() {
                let (n, r2) = (self.pj.tpl_name.trim().to_string(), roster.clone());
                self.op(Op::Proj(POp::Note { pid: pid.clone() }), move |be| be.template_save(&n, &r2));
            }
            let tpls = self.pj.templates.clone();
            ui.add_enabled_ui(!tpls.is_empty(), |ui| {
                ui.menu_button("Use a template", |ui| {
                    for t in &tpls {
                        let n = str_of(t, "name").to_string();
                        if ui.button(format!("{} ({})", n, plural(t["roster"].as_array().map(|a| a.len()).unwrap_or(0), "role"))).clicked() {
                            let p2 = pid.clone();
                            self.pj.drafts.remove(&pid);
                            self.pj.dirty.remove(&pid);
                            self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.template_apply(&p2, &n));
                            ui.close();
                        }
                    }
                });
            });
        }));
        self.playbook_section(ui, p);
        self.models_list(ui, p, &cat);
        // live scheduler line
        let q = self.pj.sched["queue"].as_array().map(|a| a.len()).unwrap_or(0);
        let held: Vec<String> = self.pj.sched["leases"].as_array().map(|a| a.iter().map(|l| format!("{} x{}", str_of(l, "card"), l["n"])).collect()).unwrap_or_default();
        let sw = self.pj.sched["swapping"].as_str().map(|s| format!(", loading {}", s)).unwrap_or_default();
        ui.add_space(GAP);
        muted(ui, format!("Scheduler: one local model at a time, in use: {}, waiting: {}{}", if held.is_empty() { "none".into() } else { held.join(", ") }, q, sw), 11.5);
    }

    /// where a big round stops (swarm.rs)
    fn swarm_row(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        setting(ui, "Big rounds stop at", "When you ask for many at once, nothing new starts past this much of the week's limit.", "The architect may run more copies of a role than the role is set to, only when you ask for it. You see a card first, except in Auto+. This limit holds in every mode.", |ui| {
            let was = crate::swarm::stop_of(p);
            let id = egui::Id::new(("swarmrow", &pid));
            let mut n = ui.data(|d| d.get_temp::<u64>(id)).unwrap_or(was);
            let r = ui.add(egui::DragValue::new(&mut n).range(5..=100).suffix("% of the week"));
            probe("swarmrow", &r);
            if r.changed() {
                ui.data_mut(|d| d.insert_temp(id, n));
            }
            // (saved once the hand is off it)
            if n != was && !r.dragged() && !r.has_focus() {
                ui.data_mut(|d| d.remove::<u64>(id));
                let p2 = pid.clone();
                self.op(Op::Proj(POp::Saved { pid, roles: None }), move |be| be.project_update(&p2, &json!({"swarmStop": n})));
            }
        });
    }
    /// whether finished work is tested by itself, a command of the owner's own in place of the one that is found, and the last runs
    fn tests_section(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let (on, found) = (crate::tested::on(p), crate::tested::found(p));
        let saved_cmd = if found { String::new() } else { p["tests"]["cmd"].as_str().unwrap_or("").to_string() };
        let saved_t = p["tests"]["timeoutS"].as_u64().filter(|_| !found).unwrap_or(crate::testrun::DEFAULT_TIMEOUT_S).to_string();
        let (mut cmd, mut tmo) = self.pj.tests_draft.get(&pid).cloned().unwrap_or((saved_cmd.clone(), saved_t.clone()));
        let mut save = false;
        setting(ui, "Tests", "Vabrik tests finished work by itself.", "On: every finished piece is tested, and what fails goes back to whoever made it before anybody else looks at it. The command is found in the project's folder, or is yours if you name one: models cannot change it. An architect that sets up its team may name one too. Off: tests run only when a model asks for them.\n\nTests are code the models wrote, and they run without asking in every permission mode, as you on this PC.", |ui| {
        let b = toggle(ui, on, "Test by itself");
        probe("tests:self", &b);
        if b.clicked() {
            let p2 = pid.clone();
            self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.project_testing(&p2, !on));
        }
        let r = ui
            .horizontal_wrapped(|ui| {
                let te = ui.add(TextEdit::singleline(&mut cmd).font(mono(12.5)).desired_width((ui.available_width() - 250.0).max(160.0)).hint_text("Your own command, in place of what is found"));
                probe("tests:cmd", &te);
                ui.label(RichText::new("seconds at most").font(sans(11.5)).color(MUTED()));
                let tt = ui.add(fit_field_in(ui, &mut tmo, "86400", "", mono(12.5)));
                probe("tests:timeout", &tt);
                let dirty = cmd.trim() != saved_cmd.trim() || tmo.trim() != saved_t;
                if dirty {
                    let b = primary(ui, !self.pj.busy.contains(&pid), "Save");
                    probe("tests:save", &b);
                    save = b.clicked();
                }
            })
            .response;
        probe("tests:section", &r);
        if self.scroll_probe.as_deref() == Some("tests:section") {
            self.scroll_probe = None;
            r.scroll_to_me(Some(Align::Min));
        }
        if cmd != saved_cmd || tmo != saved_t {
            self.pj.tests_draft.insert(pid.clone(), (cmd.clone(), tmo.clone()));
        } else {
            self.pj.tests_draft.remove(&pid);
        }
        if save {
            self.pj.busy.insert(pid.clone());
            let t: u64 = tmo.trim().parse().unwrap_or(0);
            let (p2, c2) = (pid.clone(), cmd.clone());
            self.pj.tests_draft.remove(&pid);
            self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.project_tests_set(&p2, &c2, t));
        }
        if on {
            let r = ui.label(RichText::new(crate::tested::state(p)).font(sans(12.0)).color(MUTED()));
            probe("tests:state", &r);
        } else if saved_cmd.is_empty() {
            muted(ui, "None set: work can be signed off without a test run.", 12.0);
        }
        // the last runs on this project (any task)
        let runs = p["testRuns"].as_array().cloned().unwrap_or_default();
        for (i, run) in runs.iter().rev().take(3).enumerate() {
            let pass = run["pass"] == json!(true);
            let rr = ui
                .horizontal_wrapped(|ui| {
                    chip(ui, if pass { "passed" } else if run["timedOut"] == json!(true) { "timed out" } else { "failed" }, Some(if pass { OK() } else { BAD() }));
                    ui.label(RichText::new(format!("{}, exit {}, by the {}{}, {}", run["task"].as_str().unwrap_or("no task"), run["exit"].as_i64().map(|c| c.to_string()).unwrap_or_else(|| "none".into()), str_of(run, "by"), run["sub"].as_str().map(|s| format!(" ({})", s)).unwrap_or_default(), ago(run["at"].as_u64().unwrap_or(0)))).font(sans(11.5)).color(MUTED()));
                })
                .response;
            if i == 0 {
                probe("tests:last", &rr);
            }
        }
        let unseen = p["testWaivers"].as_array().map(|a| a.iter().filter(|w| w["seen"] != json!(true)).count()).unwrap_or(0);
        if unseen > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} sign-off(s) without passing tests: see the Board (each task says why).", unseen)).font(bold(12.0)).color(BAD()));
                let b = button(ui, true, "Mark as seen");
                probe("tests:seen", &b);
                if b.clicked() {
                    let p2 = pid.clone();
                    self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.project_waivers_seen(&p2));
                }
            });
        }
        });
    }

    /// one CLI's sign-in state, the button that checks it again, and how the owner signs in
    fn signin_row(&mut self, ui: &mut egui::Ui, cat: &[Value], prov: &'static str, how: &str, check: fn(&crate::core::Backend) -> Value) {
        let Some(c) = cat.iter().find(|m| m["provider"] == json!(prov)) else { return };
        let st = str_of(c, "signin").to_string();
        let col = match st.as_str() {
            "signed-in" => OK(),
            "checking" | "missing" | "not-signed-in" => MUTED(),
            _ => BAD(),
        };
        let r = ui
            .horizontal_wrapped(|ui| {
                badge(ui, prov);
                ui.label(RichText::new(str_of(c, "signinText")).font(bold(12.5)).color(col));
                if matches!(st.as_str(), "not-signed-in" | "missing") {
                    sign_in_quiet(ui, prov);
                }
                if st != "signed-in" {
                    let b = button(ui, !self.pj.claude_checking, "Check again");
                    probe(&format!("{}:check", prov), &b);
                    if b.clicked() {
                        self.pj.claude_checking = true;
                        self.op(Op::Proj(POp::ClaudeCheck), move |be| Ok(check(be)));
                    }
                }
            })
            .response;
        let key = format!("{}:signin", prov);
        probe(&key, &r);
        if self.scroll_probe.as_deref() == Some(key.as_str()) {
            self.scroll_probe = None;
            r.scroll_to_me(Some(Align::Min));
        }
        if st == "not-signed-in" {
            muted(ui, how, 11.5);
        } else if st == "missing" {
            sign_line(ui, prov);
        }
        ui.add_space(TIGHT);
    }

    /// each model with the owner's note on it and how far its work is trusted (the Team page of a project, and the Notes page)
    pub(super) fn notes_rows(&mut self, ui: &mut egui::Ui, cat: &[Value]) {
        let mut save: Option<(String, String, String)> = None;
        let all = egui::Id::new("notes-all");
        let open = ui.data(|d| d.get_temp::<bool>(all)).unwrap_or(false);
        // (those with a note of the owner always stand here)
        let shown = |m: &Value, me: &Self| m["fav"] != json!(false) || !str_of(m, "ownerNote").is_empty() || m["trust"] == json!("verify") || me.pj.mnote.contains_key(&mkey(m));
        let rest = cat.iter().filter(|m| !shown(m, self)).count();
        let mut l: Vec<&Value> = cat.iter().filter(|m| open || shown(m, self)).collect();
        l.sort_by_key(|m| !shown(m, self));
        for m in l {
            let key = mkey(m);
            let en = m["enabled"] == json!(true);
            let saved = str_of(m, "ownerNote").to_string();
            let trust = if m["trust"] == json!("verify") { "verify" } else { "normal" };
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = TIGHT;
                    let fade = if en { 1.0 } else { 0.45 };
                    ui.scope(|ui| {
                        ui.set_opacity(fade);
                        badge(ui, str_of(m, "provider"));
                        ui.label(RichText::new(str_of(m, "label")).font(sans(12.5)).color(TEXT()));
                        if !en {
                            ui.label(RichText::new("not available").font(sans(10.5)).color(MUTED()));
                        } else if crate::projects::is_cloud_provider(str_of(m, "provider")) && m["signin"] != json!("signed-in") {
                            ui.label(RichText::new(if m["signin"] == json!("missing") { "not installed" } else { "not signed in" }).font(sans(10.5)).color(MUTED()));
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        seg(ui, |ui| for (tv, label, tip) in [("verify", "always verify", "Its work is unverified and its diffs stay locked until another model reviews them"), ("normal", "normal", "Its work is trusted as usual")] {
                            let on = trust == tv;
                            let b = seg_btn(ui, on, label, (tv == "verify").then_some(WARN())).on_hover_text(tip);
                            probe(&format!("trust:{}:{}", key, tv), &b);
                            if b.clicked() && !on {
                                save = Some((key.clone(), saved.clone(), tv.to_string()));
                            }
                        });
                        ui.label(RichText::new("trust").font(din(12.5)).color(MUTED()));
                    });
                });
                let mut text = self.pj.mnote.get(&key).cloned().unwrap_or_else(|| saved.clone());
                let te = ui.add(TextEdit::multiline(&mut text).desired_rows(1).desired_width(f32::INFINITY).font(sans(12.5)).hint_text("Owner's notes: what every architect must keep in mind about this model"));
                probe(&format!("note:{}", key), &te);
                if self.scroll_probe.as_deref() == Some(format!("note:{}", key).as_str()) {
                    self.scroll_probe = None;
                    te.scroll_to_me(Some(Align::Center));
                }
                if te.changed() {
                    self.pj.mnote.insert(key.clone(), text.clone());
                }
                let dirty = self.pj.mnote.get(&key).map(|d| d.trim() != saved.trim()).unwrap_or(false);
                if dirty {
                    ui.horizontal(|ui| {
                        let b = primary(ui, true, "Save note");
                        probe(&format!("notesave:{}", key), &b);
                        if b.clicked() {
                            save = Some((key.clone(), text.clone(), trust.to_string()));
                        }
                        if button(ui, true, "Undo").clicked() {
                            self.pj.mnote.remove(&key);
                        }
                    });
                } else if !saved.is_empty() {
                    te.on_hover_text("Saved. The architects and dispatchers that have this model on the team see it from their next turn.");
                }
            });
            probe(&format!("cat:{}", key), &r.response);
            ui.add_space(HAIR);
        }
        if rest > 0 {
            let b = button(ui, true, &if open { "Show fewer".to_string() } else { format!("Show {} more models", rest) });
            probe("notes:all", &b);
            if b.on_hover_text("The models of Claude, Gemini and Codex that are not among your favorites").clicked() {
                ui.data_mut(|d| d.insert_temp(all, !open));
            }
            ui.add_space(HAIR);
        }
        if let Some((key, note, trust)) = save {
            let (pv, id) = key.split_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
            self.op(Op::Proj(POp::ModelNote { key }), move |be| be.model_note_set(&pv, &id, &note, &trust));
        }
    }
    /// the model list: everything Vabrik knows, each with the owner's notes box and trust
    /// setting; the notes are global, the block below shows what this project's orchestrator is told
    fn models_list(&mut self, ui: &mut egui::Ui, p: &Value, cat: &[Value]) {
        ui.horizontal(|ui| {
        heading(ui, "Models and your notes on them");
        about(
            ui,
            "Your notes on a model reach every architect and dispatcher that has it on the team (at the helm or in the roster), in its standing instructions and with every result the model returns. Sub-agents never see notes about themselves. Always verify: its work is marked unverified and its diffs stay locked until a different model has reviewed them, or you override.",
        );
        });
        ui.add_space(TIGHT);
        // Claude and Codex: their CLIs' own sign-ins (Vabrik never signs in, never uses an API key; signin.rs)
        self.signin_row(ui, cat, "claude", "Opens Anthropic's sign-in in your browser. Use your subscription there.", |be| be.maker_signed("claude"));
        self.signin_row(ui, cat, "codex", "Opens OpenAI's sign-in in your browser. Choose your ChatGPT plan there.", |be| be.maker_signed("codex"));
        self.signin_row(ui, cat, "devin", "Opens Cognition's sign-in in your browser, with the plan you have there.", |be| be.devin_check());
        // Gemini: the Antigravity CLI's own sign-in, and the gate canary that must pass before any Gemini role starts
        if let Some(c) = cat.iter().find(|m| m["provider"] == json!("gemini")) {
            let st = str_of(c, "signin").to_string();
            let col = match st.as_str() {
                "signed-in" => OK(),
                "checking" | "missing" | "not-signed-in" => MUTED(),
                _ => BAD(),
            };
            let r = ui
                .horizontal_wrapped(|ui| {
                    badge(ui, "gemini");
                    ui.label(RichText::new(str_of(c, "signinText")).font(bold(12.5)).color(col));
                    if matches!(st.as_str(), "not-signed-in" | "missing") {
                        sign_in_quiet(ui, "gemini");
                    }
                    let b = button(ui, !self.pj.claude_checking, "Check again");
                    probe("gemini:check", &b);
                    if b.clicked() {
                        self.pj.claude_checking = true;
                        self.op(Op::Proj(POp::ClaudeCheck), move |be| Ok(be.maker_signed("gemini")));
                    }
                })
                .response;
            probe("gemini:signin", &r);
            if self.scroll_probe.as_deref() == Some("gemini:signin") {
                self.scroll_probe = None;
                r.scroll_to_me(Some(Align::Min));
            }
            // (what must pass before Gemini works here, once its program is here)
            if st != "missing" {
                ui.horizontal_wrapped(|ui| {
                    let cs = str_of(&c["canary"], "state");
                    let ccol = match cs {
                        "passed" => OK(),
                        "failed" => BAD(),
                        _ => MUTED(),
                    };
                    let cr = ui.label(RichText::new(str_of(&c["canary"], "text")).font(sans(11.5)).color(ccol));
                    probe("gemini:canary", &cr);
                    if self.scroll_probe.as_deref() == Some("gemini:canary") {
                        self.scroll_probe = None;
                        cr.scroll_to_me(Some(Align::Center));
                    }
                    about(ui, "Gemini can hold any role, architect and dispatcher included (Vabrik's tools reach it over a loopback server named only in a per-run workspace plugin, never in its global settings). Every tool call goes through Vabrik's gate: reads only in the role's folder, writes only in its own copy and each through a card, commands only for a run role and each through a card; anything else is refused.");
                });
            }
            if st == "not-signed-in" {
                muted(ui, "Opens Google's own sign-in in a window of its own.", 11.5);
            } else if st == "missing" {
                sign_line(ui, "gemini");
            }
            ui.add_space(TIGHT);
        }
        self.notes_rows(ui, cat);
        let block = str_of(p, "notesBlock");
        ui.add_space(TIGHT);
        heading(ui, "What this project's architect is told about its models");
        if block.is_empty() {
            muted(ui, "Nothing: no model on this team has a note or is marked always verify.", 12.0);
        } else {
            let r = ui.scope(|ui| code_block(ui, block, 220.0, &[])).response;
            probe("notesblock", &r);
            if self.scroll_probe.as_deref() == Some("notesblock") {
                self.scroll_probe = None;
                r.scroll_to_me(Some(Align::Max));
            }
        }
    }

    fn files_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let files = p["files"].as_array().map(Vec::as_slice).unwrap_or_default();
        if files.is_empty() {
            muted(ui, "No files yet. Every file a role or the architect creates or changes shows up here.", 12.5);
            return;
        }
        let mut roles: Vec<String> = files.iter().map(|f| str_of(f, "role").to_string()).collect();
        roles.sort();
        roles.dedup();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Role").font(sans(12.0)).color(MUTED()));
            combo("f-role").selected_text(if self.pj.f_role.is_empty() { "all" } else { &self.pj.f_role }).width(110.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.pj.f_role, String::new(), "all");
                for r in &roles {
                    ui.selectable_value(&mut self.pj.f_role, r.clone(), r);
                }
            });
            ui.label(RichText::new("Kind").font(sans(12.0)).color(MUTED()));
            combo("f-kind").selected_text(if self.pj.f_kind.is_empty() { "all" } else { &self.pj.f_kind }).width(90.0).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.pj.f_kind, String::new(), "all");
                for k in ["code", "doc", "image", "data", "other"] {
                    ui.selectable_value(&mut self.pj.f_kind, k.to_string(), k);
                }
            });
        });
        ui.add_space(TIGHT);
        let shown: Vec<&Value> = files
            .iter()
            .rev()
            .filter(|f| self.pj.f_role.is_empty() || str_of(f, "role") == self.pj.f_role)
            .filter(|f| self.pj.f_kind.is_empty() || str_of(f, "kind") == self.pj.f_kind)
            .collect();
        if shown.is_empty() {
            muted(ui, "No file fits this choice.", 12.5);
            return;
        }
        let mut act: Option<(bool, String)> = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            long_list(ui, "files", shown.len().min(400), |ui, i| {
                let f = shown[i];
                if i > 0 {
                    let (l, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
                    ui.painter().hline(l.x_range(), l.center().y, Stroke::new(1.0, alpha(LINE(), 0.7)));
                }
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let live = f["change"] != json!("deleted");
                        let b = icon_button(ui, live, ic::FOLDER, false, crate::os::SHOW);
                        probe(&format!("file:{}:reveal", i), &b);
                        if b.clicked() {
                            act = Some((false, str_of(f, "abs").to_string()));
                        }
                        let b = button(ui, live, "Open").on_hover_text("Open with the default app");
                        probe(&format!("file:{}:open", i), &b);
                        if b.clicked() {
                            act = Some((true, str_of(f, "abs").to_string()));
                        }
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ui.spacing_mut().item_spacing.y = HAIR;
                            let path = str_of(f, "path");
                            let col = if f["change"] == json!("deleted") { MUTED() } else { TEXT() };
                            ui.add(egui::Label::new(RichText::new(path).font(mono(12.5)).color(col)).truncate()).on_hover_text(str_of(f, "abs"));
                            let place = match (str_of(f, "where"), str_of(f, "change")) {
                                (_, "deleted") => ", deleted",
                                ("worktree", _) => ", on its own branch, not applied",
                                _ => "",
                            };
                            ui.horizontal(|ui| {
                                ui.spacing_mut().interact_size.y = 18.0;
                                badge(ui, str_of(&f["model"], "provider"));
                                if f["unverified"] == json!(true) {
                                    let u = ui.label(RichText::new("unverified").font(sans(12.0)).color(BAD())).on_hover_text("Made by a model you marked always verify; not reviewed by another model yet");
                                    probe(&format!("file:{}:unverified", i), &u);
                                }
                                let t = format!("{}, {}, {}, {}{}", str_of(f, "role"), str_of(f, "modelLabel"), size_text(&f["size"]), ago(f["at"].as_u64().unwrap_or(0)), place);
                                ui.add(egui::Label::new(RichText::new(t).font(sans(12.0)).color(MUTED())).truncate());
                            });
                        });
                    });
                });
            });
        });
        if let Some((open, path)) = act {
            let p2 = pid.clone();
            let tag = if open { POp::Open { pid: pid.clone(), path: path.clone() } } else { POp::Note { pid: pid.clone() } };
            self.op(Op::Proj(tag), move |be| if open { be.project_file_open(&p2, &path) } else { be.project_file_reveal(&p2, &path) });
        }
    }

    fn git_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let g = self.pj.git.get(&pid).cloned().flatten().and_then(|r| r.ok()).unwrap_or(json!({}));
        if g["isRepo"] != json!(true) {
            muted(ui, "This folder is not a git repository. Clone a repository with the Clone button, or run git init in the folder yourself.", 12.5);
            return;
        }
        let busy = self.pj.busy.contains(&pid);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().interact_size.y = 20.0;
            let n = g["changed"].as_u64().unwrap_or(0) as usize;
            heading(ui, &if n == 0 { "Nothing uncommitted".to_string() } else { plural(n, "changed file") });
            for f in g["changedFiles"].as_array().cloned().unwrap_or_default().iter().take(40) {
                ui.horizontal(|ui| {
                    let (what, col) = match str_of(f, "status").trim().chars().next() {
                        Some('?') | Some('A') => ("new", OK()),
                        Some('D') => ("deleted", BAD()),
                        Some('R') => ("renamed", ACCENT()),
                        Some('U') => ("conflict", BAD()),
                        _ => ("changed", WARN()),
                    };
                    let (r, _) = ui.allocate_exact_size(egui::vec2(58.0, 18.0), Sense::hover());
                    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, what, din(13.0), col);
                    ui.label(RichText::new(str_of(f, "path")).font(mono(12.0)).color(TEXT()));
                });
            }
            ui.add_space(TIGHT);
            ui.horizontal_wrapped(|ui| {
                let te = ui.add(fit_field(ui, &mut self.pj.commit_msg, "The start page has one main button and a menu", "commit message"));
                probe("commitmsg", &te);
                let can = !busy && g["changed"].as_u64().unwrap_or(0) > 0 && !self.pj.commit_msg.trim().is_empty();
                let b = primary(ui, can, "Commit");
                probe("commit", &b);
                if b.clicked() {
                    let (p2, m) = (pid.clone(), self.pj.commit_msg.trim().to_string());
                    self.pj.busy.insert(pid.clone());
                    self.op(Op::Proj(POp::GitAct { pid: pid.clone() }), move |be| be.project_commit(&p2, &m));
                }
                let b = button(ui, !busy, "Push");
                probe("push", &b);
                if b.clicked() {
                    let p2 = pid.clone();
                    self.pj.busy.insert(pid.clone());
                    self.op(Op::Proj(POp::GitAct { pid: pid.clone() }), move |be| be.project_push(&p2, false));
                }
                let b = button(ui, !busy && g["upstream"].is_string(), "Pull");
                probe("pull", &b);
                if b.on_hover_text("Download new commits into this folder. Works only when nothing has to be merged").clicked() {
                    let p2 = pid.clone();
                    self.pj.busy.insert(pid.clone());
                    self.op(Op::Proj(POp::GitAct { pid: pid.clone() }), move |be| be.project_pull(&p2));
                }
                if button(ui, true, "Refresh").clicked() {
                    self.load_git(&pid);
                }
            });
            // something in the push wants a look first (pushlook.rs): a press of its own
            if let Some(ask) = g["pushAsk"].as_str() {
                ui.add_space(GAP);
                let l = ui.add(egui::Label::new(RichText::new(ask).font(sans(13.5)).color(TEXT())).wrap());
                probe("push:ask", &l);
                ui.add_space(TIGHT);
                let b = button(ui, !busy, "Push anyway");
                probe("push:anyway", &b);
                if b.clicked() {
                    let p2 = pid.clone();
                    self.pj.busy.insert(pid.clone());
                    self.op(Op::Proj(POp::GitAct { pid: pid.clone() }), move |be| be.project_push(&p2, true));
                }
                ui.add_space(GAP);
            }
            muted(ui, "Commit, Push and Pull act at once, in your name. Models do neither here unless you allowed it: with Auto+, or under Pull requests below.", 11.5);
            ui.add_space(TIGHT);
            heading(ui, "Last commits");
            for c in g["commits"].as_array().cloned().unwrap_or_default() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(str_of(&c, "sha")).font(mono(12.0)).color(ACCENT()));
                    ui.label(RichText::new(str_of(&c, "subject")).font(sans(12.5)).color(TEXT()));
                    ui.label(RichText::new(format!("{}, {}", str_of(&c, "author"), str_of(&c, "when"))).font(sans(11.5)).color(MUTED()));
                });
            }
        });
        ui.add_space(GAP);
        self.pulls_card(ui, p, &g["place"]);
        ui.add_space(GAP);
        self.cloud_card(ui, p);
    }

    fn sessions_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        heading(ui, "Architect chats");
        let sids: Vec<String> = p["sessions"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        if sids.is_empty() {
            muted(ui, "None yet: type a message below, or press New chat.", 12.0);
        }
        let mut open = None;
        for sid in sids.iter().rev() {
            let row = self.sessions.iter().find(|r| r["id"] == json!(sid)).cloned();
            let title = row.as_ref().map(|r| str_of(r, "title").to_string()).unwrap_or_else(|| sid.chars().take(8).collect());
            let subs = row.as_ref().and_then(|r| r["subs"].as_array().map(|a| a.len())).unwrap_or(0);
            let when = row.as_ref().and_then(|r| r["updated"].as_u64()).map(ago).unwrap_or_default();
            let col = match row.as_ref().map(|r| str_of(r, "status")).unwrap_or("") {
                "working" => ACCENT(),
                "waiting" => WAIT(),
                _ => MUTED(),
            };
            let detail = if subs == 0 { "no sub-agents".to_string() } else { plural(subs, "sub-agent") };
            if super::homeui::item(ui, &format!("projsession:{}", sid), (ic::CHAT, col), &title, &detail, (&when, MUTED()), false).clicked() {
                open = Some(sid.clone());
            }
        }
        if let Some(s) = open {
            self.select(&s);
        }
        ui.add_space(GAP);
        heading(ui, "Declined tasks");
        let refused = p["refused"].as_array().cloned().unwrap_or_default();
        let mut reassign = None;
        if refused.is_empty() {
            muted(ui, "None. What a role declines shows here.", 12.0);
        }
        for r in &refused {
            let since = crate::policies::since(p, r);
            let over = r["passed"].is_object() || since.as_ref().is_some_and(|(_, how)| how == "done");
            Frame::new().fill(if over { alpha(MUTED(), 0.1) } else { alpha(BAD(), 0.13) }).corner_radius(BOX).inner_margin(pad(WIDE, GAP)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} declined", str_of(r, "role"))).font(bold(13.0)).color(if over { TEXT() } else { BAD() }));
                    badge(ui, str_of(&r["model"], "provider"));
                    ui.label(RichText::new(str_of(r, "modelLabel")).font(sans(12.0)).color(MUTED()));
                    ui.label(RichText::new(str_of(r, "taskId")).font(mono(11.5)).color(MUTED()));
                    if r["passed"].is_object() {
                        ui.label(RichText::new(format!("{} took it over", str_of(&r["passed"], "modelLabel"))).font(sans(12.0)).color(TEXT()));
                    }
                    let n = r["blockedResends"].as_u64().unwrap_or(0);
                    if n > 0 {
                        ui.label(RichText::new(format!("re-sends blocked: {}", n)).font(sans(11.5)).color(WARN()));
                    }
                });
                ui.add(egui::Label::new(RichText::new(format!("Task: {}", str_of(r, "task"))).font(sans(12.5)).color(TEXT())).wrap());
                ui.add(egui::Label::new(RichText::new(format!("Reason: {}", str_of(r, "reason"))).font(sans(12.0)).color(if over { MUTED() } else { ERR_TEXT() })).wrap());
                if let Some((who, how)) = &since {
                    ui.label(RichText::new(crate::policies::since_say(who, how)).font(bold(12.5)).color(TEXT()));
                }
                for x in r["reassigned"].as_array().cloned().unwrap_or_default() {
                    muted(ui, format!("Reassigned by you {} to {} ({}).", ago(x["at"].as_u64().unwrap_or(0)), str_of(&x, "role"), str_of(&x, "modelLabel")), 11.5);
                }
                let b = button(ui, true, "Reassign...");
                probe(&format!("reassign:{}", str_of(r, "sub")), &b);
                if b.clicked() {
                    reassign = Some(r.clone());
                }
            });
            ui.add_space(TIGHT);
        }
        if let Some(r) = reassign {
            self.open_reassign(str_of(p, "id"), &r);
        }
    }

    /// sub-agents of a project that are working (queued or running), without the ones waiting on a card for the owner
    pub(super) fn paused(&self, pid: &str) -> bool {
        self.proj(pid).is_some_and(crate::pause::is)
    }
    pub(super) fn project_working_count(&self, pid: &str) -> usize {
        // (what waits for a paused project to go on is not at work)
        let held = self.paused(pid);
        let waiting = self.waiting_for(pid);
        let wsubs: HashSet<&str> = waiting.iter().map(|w| w.sub.as_str()).collect();
        // (the architect's own turns count too)
        let arch = self.sessions.iter().filter(|r| r["project"] == json!(pid) && (str_of(&r["run"], "state") == "working" || !held && str_of(&r["run"], "state") == "team")).count();
        arch + self.proj(pid).and_then(|p| p["subs"].as_array().map(|a| a.iter().filter(|s| (str_of(s, "status") == "working" || !held && str_of(s, "status") == "queued") && !wsubs.contains(str_of(s, "id"))).count())).unwrap_or(0)
    }

    // ---------------------------------------------------------------- sub-agent page
    pub(super) fn sub_view(&mut self, ui: &mut egui::Ui, sub: &str) {
        let Some((pid, s)) = self.find_sub(sub) else {
            muted(ui, "This sub-agent is gone.", 13.0);
            return;
        };
        let pname = self.proj(&pid).map(|p| str_of(p, "name").to_string()).unwrap_or_default();
        // (the work of a run in the cloud: cloud.rs)
        let cloud = s["cloudRun"].is_string() || s["inCloud"] == json!(true);
        // (no project tells of a chat's own: it is read again when its row says something new)
        if pid == crate::chats::PLAIN && !matches!(self.pj.subs.get(sub), Some(None)) {
            // (one with a card is at work for the record)
            let stand = |v: &Value| (str_of(v, "status").replace("waiting", "working"), v["sid"].is_string());
            if self.pj.sub_recs.get(sub).map(stand) != Some(stand(&s)) && self.now() - self.pj.sub_recs_at > 1.0 {
                self.pj.sub_recs_at = self.now();
                self.load_sub(sub);
            }
        }
        ui.add_space(GAP);
        ui.horizontal(|ui| {
            ui.label(RichText::new(str_of(&s, "role")).font(display(20.0)).color(TEXT()));
            badge(ui, str_of(&s["model"], "provider"));
            ui.label(RichText::new(str_of(&s, "modelLabel")).font(sans(13.0)).color(MUTED()));
            // a sub-agent with a card for the owner is waiting, not working
            let waits = s["status"] == json!("waiting") || !s["approvals"].as_array().map(|a| a.is_empty()).unwrap_or(true) || self.waiting_for(&pid).iter().any(|w| w.sub == sub);
            let st = if waits && matches!(str_of(&s, "status"), "working" | "queued" | "waiting") { "waiting for you" } else { str_of(&s, "status") };
            if st == "waiting for you" {
                let c = chip(ui, st, Some(WAIT()));
                probe("sub:status", &c);
                if self.scroll_probe.as_deref() == Some("sub:status") {
                    self.scroll_probe = None;
                    c.scroll_to_me(Some(egui::Align::Min));
                }
            } else {
                let cls = match st {
                    "done" => "done",
                    "working" | "queued" => "running",
                    "refused" | "failed" => "failed",
                    _ => "stopped",
                };
                state_chip(ui, cls, st);
            }
            if !cloud {
                chip(ui, &format!("may: {}", str_of(&s, "permission")), None);
            }
            if s["notesApplied"] == json!(true) {
                chip(ui, "notes applied", Some(WARN()));
            }
            if let Some(v) = s["verdict"].as_str() {
                chip(ui, verdict_word(&v), Some(if v == "APPROVE" { OK() } else { BAD() }));
            }
            if crate::notes::rejected(&s) {
                chip(ui, "rejected", Some(BAD()));
            }
            if crate::notes::unverified(&s) {
                let c = chip(ui, "unverified", Some(BAD()));
                probe("sub:unverified", &c);
            } else if s["review"].is_object() {
                chip(ui, &format!("reviewed by {} on {}", str_of(&s["review"], "role"), str_of(&s["review"], "modelLabel")), Some(OK()));
            }
            if s["override"].is_object() {
                chip(ui, &format!("override: applied without review {}", ago(s["override"]["at"].as_u64().unwrap_or(0))), Some(WARN()));
            }
        });
        ui.horizontal(|ui| {
            let at = ago(s["started"].as_u64().or(s["created"].as_u64()).unwrap_or(0));
            let own = s["kind"] == json!(crate::subagents::NAME);
            muted(ui, if own { format!("One piece of a chat's work, started {}", at) } else if cloud { format!("{}, sent to the cloud {}", pname, at) } else { format!("{}, {}, started {}", pname, str_of(&s, "kind"), at) }, 12.0);
            let parent = str_of(&s, "parent").to_string();
            let l = tlink(ui, if own { "open the chat" } else if cloud { "Open the run" } else { "Open the architect's chat" });
            probe("sub:parent", &l);
            if l.clicked() && cloud {
                self.select(&pid);
                self.open_tab(&pid, Tab::Git);
                self.scroll_probe = Some("cloud:card".into());
            } else if l.clicked() {
                self.select(&parent);
            }
        });
        if s["newer"] == json!(true) {
            notice(ui, "info", None, "The run went on after this. Its newer work took the place of this one.", &[]);
        }
        ui.add_space(TIGHT);
        if !s["error"].is_null() {
            notice(ui, "error", None, str_of(&s, "error"), &[]);
        }
        if s["status"] == json!("refused") {
            let rf = self.proj(&pid).and_then(|p| p["refused"].as_array().and_then(|a| a.iter().rev().find(|x| x["sub"] == json!(sub)).cloned()));
            let since = rf.as_ref().and_then(|rf| crate::policies::since(self.proj(&pid)?, rf));
            let say = since.as_ref().map(|(who, how)| format!("{}.", crate::policies::since_say(who, how)));
            let over = s["passed"].is_object() || since.is_some_and(|(_, how)| how == "done");
            notice(ui, if over { "info" } else { "error" }, Some("Declined."), if s["passed"].is_object() { "Another model of your list took it over." } else { say.as_deref().unwrap_or("This task stops here. You decide what happens next.") }, &[]);
            if let Some(rf) = rf {
                let b = primary(ui, true, "Reassign...");
                probe("sub:reassign", &b);
                if b.clicked() {
                    self.open_reassign(&pid, &rf);
                }
            }
        }
        if !str_of(&s, "report").is_empty() {
            heading(ui, "Report");
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                if cloud {
                    ui.push_id(("cloudreport", sub), |ui| super::markdown::md(ui, str_of(&s, "report"), &[]));
                } else {
                    ui.add(egui::Label::new(RichText::new(str_of(&s, "report")).font(sans(13.0)).color(TEXT())).wrap());
                }
            });
        }
        // who took over, and which of two makers' work was taken (stepup.rs, twomakers.rs)
        for t in [crate::stepup::line(&s), crate::twomakers::line(&s), crate::twomakers::aside(&s)].into_iter().flatten() {
            ui.add_space(TIGHT);
            muted(ui, t, 12.5);
        }
        // changes: own branch with Apply, or written straight into the folder
        let changed = s["changed"].as_array().cloned().unwrap_or_default();
        if !changed.is_empty() {
            ui.add_space(TIGHT);
            heading(ui, &format!("Changes ({})", changed.len()));
        }
        if s["worktree"].is_object() && s["worktree"]["discarded"] != json!(true) {
            use crate::mqueue::Way;
            let when = match self.proj(&pid).map_or(Way::Click, |p| crate::mqueue::way(&p)) {
                Way::Itself if !cloud => "It goes into the folder by itself once its tests and the judge are through.",
                Way::AsChat if !cloud => "In Auto+ and \"Works by itself\" it goes into the folder once its tests and the judge are through, otherwise when you press Apply.",
                _ => "Nothing reaches the folder until you press Apply.",
            };
            muted(ui, format!("On its own branch {} (made from {}). {when}", str_of(&s["worktree"], "branch"), str_of(&s["worktree"], "base").chars().take(8).collect::<String>()), 12.0);
            match self.pj.diffs.get(sub).cloned() {
                None => {
                    if s["status"] == json!("done") && ui.button("Show the diff").clicked() {
                        self.load_sub_diff(sub);
                    }
                }
                Some(None) => {
                    muted(ui, "Loading the diff...", 12.0);
                }
                Some(Some(Err(e))) => notice(ui, "error", None, &e, &[]),
                Some(Some(Ok(v))) => {
                    diff_block(ui, &super::chainui::diff_lines(str_of(&v, "diff")), 360.0);
                }
            }
            // an "always verify" model's work: Apply stays locked (Vabrik refuses it too) until another model reviews it
            let rejected = crate::notes::rejected(&s) && !s["applied"].is_object();
            let locked = (crate::notes::unverified(&s) || rejected) && !s["applied"].is_object();
            if rejected {
                let r = ui
                    .scope(|ui| {
                        notice(
                            ui,
                            "error",
                            Some("Rejected by a review: Apply is locked."),
                            &format!("{} on {} ended its review with VERDICT: REJECT. The architect has it as an escalation; override only if you disagree.", str_of(&s["rejected"], "role"), str_of(&s["rejected"], "modelLabel")),
                            &[],
                        )
                    })
                    .response;
                probe("subrejected", &r);
            } else if locked {
                let r = ui
                    .scope(|ui| {
                        notice(
                            ui,
                            "error",
                            Some("Unverified: Apply is locked."),
                            &format!(
                                "You marked {} always verify. Apply unlocks when a read-only role on a different model has reviewed this work (the architect or dispatcher asks it with \"review of {}\" and the diff), or when you override.",
                                str_of(&s, "modelLabel"),
                                sub
                            ),
                            &[],
                        )
                    })
                    .response;
                probe("sublocked", &r);
            }
            for a in s["reviewAttempts"].as_array().cloned().unwrap_or_default().iter().filter(|a| a["counted"] != json!(true)) {
                muted(ui, format!("Not counted as a review: {} on {} ({}).", str_of(a, "role"), str_of(a, "modelLabel"), str_of(a, "why")), 11.5);
            }
            ui.horizontal(|ui| {
                let busy = self.pj.busy.contains(sub);
                if s["applied"].is_object() {
                    ui.label(RichText::new(format!("Applied: {}", plural(s["applied"]["files"].as_array().map(|a| a.len()).unwrap_or(0), "file"))).font(sans(12.5)).color(OK()));
                } else {
                    let b = primary(ui, !busy && !locked && s["status"] == json!("done"), "Apply to folder");
                    probe("subapply", &b);
                    if self.scroll_probe.as_deref() == Some("subapply") {
                        self.scroll_probe = None;
                        b.scroll_to_me(Some(Align::Max));
                    }
                    if b.clicked() {
                        self.pj.busy.insert(sub.into());
                        let s2 = sub.to_string();
                        self.op(Op::Proj(POp::SubAct { sub: sub.into() }), move |be| be.sub_apply(&s2));
                    }
                    let b = danger(ui, !busy, "Discard");
                    if b.clicked() {
                        self.pj.busy.insert(sub.into());
                        let s2 = sub.to_string();
                        self.op(Op::Proj(POp::SubAct { sub: sub.into() }), move |be| be.sub_discard(&s2));
                    }
                    // (nobody here has looked at it yet: a role of the team can)
                    if cloud {
                        let b = button(ui, true, "Have it reviewed").on_hover_text("Writes the question to the architect into the message box. You send it");
                        probe("sub:review", &b);
                        if b.clicked() {
                            self.msg = format!("Look at {} with inspect. It is work from the cloud, for this task: {}\n\nAsk a role that only reads, on another model, for a \"review of {}\" with its diff. Then tell me in plain words what is good, what is wrong, and whether I should apply it.", sub, one_line_ui(str_of(&s, "task"), 300), sub);
                            self.pj.tab = Tab::Home;
                            self.select(&pid);
                            self.focus_msg = true;
                        }
                    }
                    if locked {
                        let b = danger(ui, !busy && s["status"] == json!("done"), "Override: apply without review");
                        probe("suboverride", &b);
                        if b.clicked() {
                            self.confirm = Some(super::Confirm::OverrideApply { sub: sub.to_string(), model: str_of(&s, "modelLabel").to_string() });
                        }
                    }
                }
            });
            muted(ui, "Apply refuses when a file in the folder changed since the branch was made.", 11.5);
        } else if !changed.is_empty() {
            for c in &changed {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(str_of(c, "change")).font(sans(11.5)).color(WARN()));
                    ui.label(RichText::new(str_of(c, "path")).font(mono(12.0)).color(TEXT()));
                });
            }
        }
        ui.add_space(TIGHT);
        heading(ui, if cloud { "Task" } else { "Brief" });
        code_block(ui, str_of(&s, "task"), 140.0, &[]);
        // (its chat comes from there every minute or so, and can only be read here)
        if cloud {
            let run = self.proj(&pid).and_then(|p| p["cloud"]["runs"].as_array()?.iter().find(|r| r["id"] == s["cloudRun"]).cloned());
            ui.add_space(GAP);
            match run {
                Some(r) if r["chat"].as_array().is_some_and(|c| !c.is_empty()) => {
                    heading(ui, "Chat");
                    super::cloudui::chat_lines(ui, &r);
                }
                Some(_) => _ = muted(ui, "Its first answer shows here in a minute or two.", 12.5),
                None if matches!(str_of(&s, "status"), "queued" | "working") => _ = muted(ui, "Not sent yet.", 12.5),
                None => {}
            }
            ui.add_space(WIDE);
            return;
        }
        // transcript (live while it runs; its approvals are answered here)
        ui.add_space(GAP);
        heading(ui, "Transcript");
        let sid = s["sid"].as_str().map(String::from);
        let mut actions = vec![];
        match sid.as_ref().and_then(|x| self.convs.get(x)) {
            Some(conv) => {
                let screen_h = ui.ctx().content_rect().height();
                let now = self.now();
                let sid2 = sid.clone().unwrap();
                let home = self.be.cfg.workspace.clone();
                let state = self.be.cfg.state_dir.clone();
                let flash = self.flash.as_mut().filter(|f| f.sid == sid2);
                let mut rc = convo::Rc { sid: &sid2, home: &home, state: &state, flash, actions: vec![], back: false, nocode: false, busy_approvals: &self.busy_approvals, screen_h, now, orch_unverified: None, flags: vec![], spoken: None };
                convo::render(ui, conv, &mut rc);
                actions = rc.actions;
            }
            None => {
                muted(ui, if sid.is_some() { "Loading..." } else { "Not started yet (waiting for a free copy or for the model)." }, 12.0);
            }
        }
        if let Some(sid) = sid {
            for a in actions {
                self.answer_card(&sid, a);
            }
        }
        ui.add_space(WIDE);
        if self.scroll_probe.as_deref() == Some("sub:end") {
            self.scroll_probe = None;
            ui.scroll_to_cursor(Some(egui::Align::Max));
        }
    }
}

fn one_line_ui(s: &str, max: usize) -> String {
    let t: String = s.chars().take(max).collect();
    if t.len() < s.len() { format!("{}...", t) } else { t }
}

/// `want` when the model has that level, else the model's default (nothing for a model not known now)
fn fit(cat: &[Value], key: &str, want: &str) -> String {
    let lv = levels_for(cat, key);
    if lv.is_empty() || lv.iter().any(|l| l == want) {
        return want.into();
    }
    let d = cat.iter().find(|m| mkey(m) == key).map(|m| str_of(m, "effortDefault").to_string()).unwrap_or_default();
    if lv.contains(&d) { d } else { lv[lv.len() - 1].clone() }
}
/// a model's own thinking levels; nothing for a model that has only one
fn think_combo(ui: &mut egui::Ui, id: impl std::hash::Hash + std::fmt::Debug, lv: &[String], th: &mut String) {
    if lv.len() < 2 {
        return;
    }
    ui.label(RichText::new("thinking").font(sans(12.0)).color(MUTED()));
    combo(id).selected_text(th.as_str()).width(80.0).show_ui(ui, |ui| {
        for l in lv {
            ui.selectable_value(th, l.clone(), l);
        }
    }).response.on_hover_text("How long this model may think before it answers");
}
pub(super) fn levels_for(cat: &[Value], key: &str) -> Vec<String> {
    cat.iter().find(|m| mkey(m) == key).and_then(|m| m["levels"].as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// every model Vabrik knows, with its badge; models that are not usable yet are shown greyed out
pub(super) fn model_combo(ui: &mut egui::Ui, id: &str, key: &mut String, cat: &[Value], wide: bool) {
    let label = cat.iter().find(|m| mkey(m) == *key).map(|m| str_of(m, "label").to_string()).unwrap_or_else(|| "pick a model".into());
    // (a maker's list opens in place, so a press in the menu closes it only when it chose something)
    let at = egui::Id::new(("model-menu", id));
    let r = combo(id).selected_text(label).width(if wide { 220.0 } else { 140.0 }).height(380.0).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show_ui(ui, |ui| {
        let was = key.clone();
        let mut line = |ui: &mut egui::Ui, m: &Value| {
            let k = mkey(m);
            let en = m["enabled"] == json!(true);
            ui.add_enabled_ui(en, |ui| {
                ui.horizontal(|ui| {
                    badge(ui, str_of(m, "provider"));
                    let text = if en { str_of(m, "label").to_string() } else { format!("{}  ({})", str_of(m, "label"), m["note"].as_str().unwrap_or("phase 2")) };
                    let r = ui.selectable_label(*key == k, text);
                    probe(&format!("{}={}", id, k), &r);
                    if r.clicked() {
                        *key = k.clone();
                        ui.close();
                    }
                });
            });
        };
        // the favorites, this PC's and the chosen one; then every maker that has more, behind its arrow
        cat.iter().filter(|m| m["fav"] != json!(false) || mkey(m) == was).for_each(|m| line(ui, m));
        let mut makers: Vec<(String, &str)> = vec![];
        for m in cat.iter().filter(|m| m["fav"] == json!(false)) {
            let g = crate::models::group(m);
            if !makers.iter().any(|x| x.0 == g) {
                makers.push((g, str_of(m, "providerName")));
            }
        }
        let open = ui.data(|d| d.get_temp::<String>(at)).unwrap_or_default();
        for (g, name) in makers {
            let on = open == g;
            let r = ui.horizontal(|ui| {
                ui.label(RichText::new(if on { ic::DOWN } else { ic::RIGHT }).font(icons(10.0)).color(MUTED()));
                ui.selectable_label(false, format!("All {} models", name))
            });
            let r = r.inner;
            probe(&format!("{}>{}", id, g), &r);
            let r = r.on_hover_text("Every model it offers you, newest first");
            // (just opened: what came below the edge is brought into sight)
            if on && ui.data_mut(|d| d.remove_temp::<bool>(at)).is_some() {
                r.scroll_to_me(Some(egui::Align::Min));
            }
            if r.clicked() {
                ui.data_mut(|d| d.insert_temp(at, if on { String::new() } else { g.clone() }));
                ui.data_mut(|d| d.insert_temp(at, true));
                ui.ctx().request_repaint();
            }
            if on {
                let mut l: Vec<&Value> = cat.iter().filter(|m| crate::models::group(m) == g).collect();
                l.sort_by_key(|m| m["nth"].as_u64().unwrap_or(0));
                l.into_iter().for_each(|m| line(ui, m));
            }
        }
    });
    if r.inner.is_none() {
        ui.data_mut(|d| d.remove::<String>(at));
    }
    probe(id, &r.response);
}

fn group_key(chat: &str, s: &Value) -> String {
    format!("{}|{}|{}", chat, str_of(s, "via"), str_of(s, "role"))
}
/// the rows in their order; those with the same role and the same place stand together, where the first of them stood
fn groups(subs: Vec<(Value, f32)>) -> Vec<(f32, Vec<Value>)> {
    let mut out: Vec<(f32, Vec<Value>)> = vec![];
    for (s, ind) in subs {
        // (a dispatcher heads the rows of its own team, so it keeps its own)
        let one = s["kind"] == json!("dispatch");
        match out.iter_mut().find(|(_, g)| !one && g[0]["kind"] != json!("dispatch") && g[0]["role"] == s["role"] && g[0]["via"] == s["via"]) {
            Some((_, g)) => g.push(s),
            None => out.push((ind, vec![s])),
        }
    }
    out
}
/// how several stand together: the dot, and the words. What needs the owner comes first, then what works, then what went wrong
fn stand(g: &[Value]) -> (&'static str, String) {
    let n = |l: &[&str]| g.iter().filter(|s| l.contains(&str_of(s, "status"))).count();
    let (wait, work, bad, done) = (n(&["waiting"]), n(&["working", "queued"]), n(&["failed", "refused"]), n(&["done"]));
    let mut w = vec![];
    if wait > 0 {
        w.push(format!("{} for you", wait));
    }
    if work > 0 {
        w.push(format!("{} working", work));
    }
    if bad > 0 {
        w.push(format!("{} failed", bad));
    }
    let v = |x: &str| g.iter().filter(|s| s["verdict"] == json!(x)).count();
    let (yes, no) = (v("APPROVE"), v("REJECT"));
    if no > 0 {
        w.push(format!("{} rejected", no));
    }
    if yes > 0 {
        w.push(format!("{} approved", yes));
    }
    if done > yes + no {
        w.push(format!("{} done", done - yes - no));
    }
    (if wait > 0 { "waiting" } else if work > 0 { "working" } else if bad > 0 { "error" } else { "idle" }, w.join(", "))
}

#[cfg(test)]
mod group_tests {
    use super::*;
    fn s(id: &str, role: &str, st: &str, v: &str) -> Value {
        json!({"id": id, "role": role, "status": st, "via": null, "verdict": if v.is_empty() { Value::Null } else { json!(v) }})
    }
    #[test]
    fn members_with_one_role_share_a_row() {
        let l = vec![s("a", "coder", "done", ""), s("b", "judge", "failed", ""), s("c", "judge", "done", "APPROVE"), s("d", "tester", "done", ""), s("e", "judge", "done", "APPROVE")];
        let g = groups(l.into_iter().map(|s| (s, 0.0)).collect());
        let ids: Vec<Vec<&str>> = g.iter().map(|(_, g)| g.iter().map(|s| str_of(s, "id")).collect()).collect();
        assert_eq!(ids, vec![vec!["a"], vec!["b", "c", "e"], vec!["d"]]);
        assert_eq!(stand(&g[1].1), ("error", "1 failed, 2 approved".into()));
        // what waits for the owner is what the row says first
        let mut j = g[1].1.clone();
        j.push(s("f", "judge", "waiting", ""));
        j.push(s("g", "judge", "queued", ""));
        assert_eq!(stand(&j), ("waiting", "1 for you, 1 working, 1 failed, 2 approved".into()));
        // a dispatcher and its own team stay what they were
        let mut d = vec![s("x", "coder", "done", ""), s("y", "coder", "done", ""), s("z", "coder", "done", "")];
        (d[1]["kind"], d[2]["via"]) = (json!("dispatch"), json!("y"));
        assert_eq!(groups(d.into_iter().map(|s| (s, 0.0)).collect()).len(), 3);
    }
}
