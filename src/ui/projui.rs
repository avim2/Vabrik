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
    /// what is only read now and then: it leads to four pages (projset.rs)
    Records,
    Settings,
    Queue,
    Timeline,
}

#[derive(Default)]
pub struct NewProj {
    /// which form this is: an answer may come when another one is open, or none
    pub no: u64,
    /// the architect that `leads` looked at last, and the company it let in for it (was "Cloud models too" on before?)
    pub lead: String,
    pub let_in: Option<(String, bool)>,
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
impl NewProj {
    /// a company's model at the helm: that company is let in with it, in sight, for without that there could be no such project. Another
    /// architect takes it back
    fn leads(&mut self) {
        if self.lead == self.orch {
            return;
        }
        self.lead = self.orch.clone();
        if let Some((p, was)) = self.let_in.take() {
            self.providers.remove(&p);
            self.cloud = was || !self.providers.is_empty();
        }
        let p = self.orch.split('/').next().unwrap_or("").to_string();
        if crate::projects::CLOUD_PROVIDERS.contains(&p.as_str()) && !(self.cloud && self.providers.contains(&p)) {
            self.providers.insert(p.clone());
            self.let_in = Some((p, std::mem::replace(&mut self.cloud, true)));
        }
    }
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
    /// the project whose folder is being looked for
    pub moving: Option<String>,
    /// what is being written for a commit, by project
    pub commit_msg: HashMap<String, String>,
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
    dlg_no: u64,
    pub subs: HashMap<String, Option<Result<Value, String>>>,
    /// the whole record of a chat's own subagent, as it was read last (it is in no project: subagents.rs)
    sub_recs: HashMap<String, Value>,
    /// sub-agents whose conversation is being read: its session, how often it was asked for, and what happens in it meanwhile
    pub(super) sub_held: HashMap<String, (String, u32, Vec<Value>)>,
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
    /// the project that this task is of (each has a "t-1")
    pub board_of: String,
    /// (project, task) -> the note, and the one that is on its way
    pub board_note: HashMap<(String, String), String>,
    pub note_sent: Option<((String, String), String)>,
    /// the project brief being edited, per project
    /// what somebody writes there, and the brief it began with
    pub brief_draft: HashMap<String, (String, String)>,
    /// role contracts being edited: (project, role) -> (done, parts separated by |)
    pub contract_drafts: HashMap<(String, String), (String, String)>,
    /// the one of them that is being saved: the others stay
    pub contract_sent: Option<((String, String), (String, String))>,
    /// the test command and its time limit being edited, per project
    pub tests_draft: HashMap<String, (String, String)>,
    pub tests_sent: Option<(String, (String, String))>,
    /// the hidden-checks command being edited, per project
    pub hcmd: HashMap<String, String>,
    /// what models may do, per project ("" = for every project)
    pub policies: HashMap<String, Option<Result<Value, String>>>,
    /// what the Permissions page of the open project remembers
    pub permit: super::permitui::Permit,
    /// ... its Team page
    pub team: super::teamui::Team,
    /// ... and its Settings page
    pub projset: super::projset::ProjSet,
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
    pub known: HashMap<String, super::knownui::KnownUi>,
    /// its rules there (ruledui.rs)
    pub ruled: HashMap<String, super::ruledui::RuledUi>,
    /// "Move to another PC" on that page (moveui.rs)
    pub mv: super::moveui::MoveUi,
}

pub enum POp {
    /// `no`: the form it was asked in
    Created { no: u64 },
    /// a project out of one wish: {pid, sid}
    Wished { no: u64 },
    /// something of a project was saved. `roles`: the roles, when it was them
    Saved { pid: String, roles: Option<Vec<Value>> },
    /// a saved team took the place of the project's own
    TeamTaken { pid: String },
    Git { pid: String, n: u64 },
    /// where a dot of the timeline belongs (spot.rs)
    Spot,
    GitAct { pid: String, commit: bool },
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

/// is what is known of a sub-agent's conversation from before it had one? (Its page was opened while it still waited for its turn)
fn ask_anew(had: Option<&Option<Result<Value, String>>>, sid: &Value) -> bool {
    match had {
        None => true,
        Some(Some(Ok(v))) => v["id"] != *sid,
        // (it is being asked, or it cannot be read)
        Some(_) => false,
    }
}

pub fn is_sub_id(s: &str) -> bool {
    s.starts_with("sub-") && s.len() <= 20
}

pub(super) fn mkey(m: &Value) -> String {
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

/// the room for what stands around a model's name: its maker's sign and the word before the choice
const MARKS: f32 = 160.0;
const TRUST_VERIFY: &str = "Its work is unverified and its diffs stay locked until another model reviews them";
const TRUST_NORMAL: &str = "Its work is trusted as usual";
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
                    // (another page may be open in front of it: that one stays)
                    self.select_proj(&n);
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
                        if !crate::projects::at_work(&s) && !s["worktree"].is_null() && s["worktree"]["discarded"] != json!(true) && !self.pj.diffs.contains_key(&sub) {
                            self.load_sub_diff(&sub);
                        }
                        if s["sid"].is_string() && !self.convs.contains_key(str_of(&s, "sid")) && ask_anew(self.pj.subs.get(&sub), &s["sid"]) {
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
            // (changed on a phone, in Settings or by a playbook: a page that went on showing the old ones would write them back)
            "policies" => {
                let pid = str_of(ev, "pid");
                let l: Vec<String> = self.pj.policies.keys().filter(|k| pid.is_empty() || *k == pid).cloned().collect();
                l.iter().for_each(|k| self.policies_look(k));
                true
            }
            "screen" => {
                self.screen.due |= self.screen.open || self.set_at() == Some(("permissions", ""));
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
            POp::Created { no } | POp::Wished { no } if self.pj.dlg.as_ref().is_none_or(|d| d.no != no) => self.new_proj_late(r),
            POp::Created { .. } => {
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
            POp::Wished { .. } => match r {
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
                if let Some(l) = &roles {
                    self.team_kept(&pid, l, &r);
                }
                if let Some((_, was)) = self.pj.tests_sent.take_if(|s| s.0 == pid)
                    && r.is_ok()
                    && self.pj.tests_draft.get(&pid) == Some(&was)
                {
                    self.pj.tests_draft.remove(&pid);
                }
                match r {
                    Ok(v) if v["ask"].is_string() => self.let_ask(&v),
                    Ok(v) => {
                        if let Some(p) = self.pj.projects.iter_mut().find(|p| p["id"] == json!(pid)) {
                            if v["id"] == json!(pid) && v["updated"].as_u64() >= p["updated"].as_u64() {
                                *p = Arc::new(v);
                            }
                        }
                        // (the Team page says so itself, with the way back)
                        if roles.is_none() {
                            self.pj.note.insert(pid, ("Saved.".into(), false));
                        }
                    }
                    Err(e) => self.say_no(pid, e),
                }
            }
            // (what was typed into the old team goes only now: a saved one that does not fit here changes nothing)
            POp::TeamTaken { pid } => {
                if r.is_ok() {
                    self.pj.drafts.remove(&pid);
                    self.pj.dirty.remove(&pid);
                }
                self.on_proj_op(POp::Saved { pid, roles: None }, r);
            }
            // (that it is paused, or goes on, is in sight by itself)
            POp::Tried { eid, good } => self.checkin_done(&eid, good, r),
            POp::Gone { pid } => {
                self.pj.busy.remove(&pid);
                match r {
                    Ok(v) if v["ask"].is_string() => self.confirm = Some(super::Confirm::DeleteProject { pid, text: str_of(&v, "ask").into(), mark: str_of(&v, "mark").into() }),
                    Ok(v) => {
                        self.chat_gone(&pid);
                        let t = format!("\"{}\" is deleted. Its folder is still there.", str_of(&v, "name"));
                        (self.toast_good, self.toast) = (t.clone(), Some((t, self.now() + 8.0)));
                    }
                    Err(e) => self.toast = Some((e, self.now() + 8.0)),
                }
            }
            POp::Paused { pid } => {
                if let Err(e) = r {
                    self.say_no(pid, e);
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
            POp::GitAct { pid, commit } => {
                self.pj.busy.remove(&pid);
                match r {
                    // (Push has a question: the Git page shows it)
                    Ok(v) if v["ask"].is_string() => _ = self.pj.note.remove(&pid),
                    Ok(_) => {
                        if commit {
                            self.pj.commit_msg.remove(&pid);
                        }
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
                        // (events say by their number whether they are in it already)
                        c.seq = v["seq"].as_u64().unwrap_or(0);
                        for ev in self.pj.sub_held.get(&sub).into_iter().flat_map(|h| &h.2) {
                            if ev["t"] != json!("approval") || !c.has_approval(str_of(ev, "reqId")) {
                                c.apply(ev);
                            }
                        }
                        self.convs.insert(sid.to_string(), c);
                        if let Some((_, v)) = self.pj.spot.take_if(|x| x.0 == sub) {
                            self.locate_hit(&v, vec![]);
                        }
                    }
                }
                if r.is_err() {
                    self.pj.spot = None;
                }
                // (asked for once more meanwhile: that answer needs them too)
                if let Some(h) = self.pj.sub_held.get_mut(&sub) {
                    h.1 -= 1;
                    if h.1 == 0 {
                        self.pj.sub_held.remove(&sub);
                    }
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
                        self.signing.retain(|x| v["asked"] != json!(x.0));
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
        let sid = self.find_sub(sub).map(|(_, s)| str_of(&s, "sid").to_string()).unwrap_or_default();
        let h = self.pj.sub_held.entry(sub.into()).or_default();
        (h.0, h.1) = (sid, h.1 + 1);
        let s2 = sub.to_string();
        self.op(Op::Proj(POp::SubOpen { sub: sub.into() }), move |be| be.sub_open(&s2));
    }
    fn load_sub_diff(&mut self, sub: &str) {
        self.pj.diffs.insert(sub.into(), None);
        let s2 = sub.to_string();
        self.op(Op::Proj(POp::SubDiff { sub: sub.into() }), move |be| be.sub_diff(&s2));
    }

    /// why something was not done: on the project's page, or above whatever else is open now (Undo and Pause are in the chat too)
    fn say_no(&mut self, pid: String, e: String) {
        if self.cur.as_deref() != Some(pid.as_str()) {
            self.toast = Some((e.clone(), self.now() + 8.0));
        }
        self.pj.note.insert(pid, (e, true));
    }
    /// the yes to a question about something that would be lost
    pub(super) fn sure_do(&mut self, what: super::Sure) {
        match what {
            super::Sure::Discard(sub) => {
                self.pj.busy.insert(sub.clone());
                let s2 = sub.clone();
                self.op(Op::Proj(POp::SubAct { sub }), move |be| be.sub_discard(&s2));
            }
            super::Sure::Team { pid, name } => {
                let p2 = pid.clone();
                self.op(Op::Proj(POp::TeamTaken { pid }), move |be| be.template_apply(&p2, &name));
            }
            super::Sure::Cloud { pid, task, model } => self.cloud_without(&pid, task, model),
            super::Sure::Service(id) => self.svc_remove(id),
            super::Sure::Relay => self.nodes_act(|be| Ok(be.relay_forget())),
            super::Sure::Pc(id) => self.nodes_act(move |be| be.node_remove(&id)),
            super::Sure::Phone(id) => self.nodes_act(move |be| be.phone_remove(&id)),
            #[cfg(feature = "voice")]
            super::Sure::Voice(id) => self.voice_forget(&id),
        }
    }
    /// select a project or a sub-agent (returns false for anything else)
    pub(super) fn select_proj(&mut self, id: &str) -> bool {
        if project_id_ok(id) {
            self.go_to(Some(id.into()));
            self.load_git(id);
            return true;
        }
        if is_sub_id(id) {
            self.go_to(Some(id.into()));
            self.load_sub(id);
            if let Some((_, s)) = self.find_sub(id) {
                if !crate::projects::at_work(&s) && !s["worktree"].is_null() && s["worktree"]["discarded"] != json!(true) {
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
                child.label(RichText::new("rejected").font(sans(10.0)).color(BAD())).on_hover_text("A judge rejected this work: Apply stays locked, and the architect was asked about it");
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
        self.pj.dlg_no += 1;
        self.pj.dlg = Some(NewProj { no: self.pj.dlg_no, clone, folder: self.folder.trim().to_string(), orch, simple, ..Default::default() });
    }
    /// a new project whose form was closed before it was there: nobody is led away from what is open now, but it is said
    pub(super) fn new_proj_late(&mut self, r: Result<Value, String>) {
        match r {
            Ok(v) => {
                // (it stands in the list by itself: the "projects" event)
                let name = v["name"].as_str().map(|n| format!("The project \"{}\"", n)).unwrap_or("Your new project".into());
                self.toast = Some((format!("{} is there now. You find it in the list at the left.", name), self.now() + 8.0));
            }
            Err(e) => self.alert = Some(format!("The new project was not made. {}", e)),
        }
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
            self.op(Op::Proj(POp::Wished { no: d.no }), move |be| be.project_wish(&w, None, Some(aim), &more));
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
                muted(ui, "The playbook sets the architect, the team with its rules, and where the text may go. A folder that stays on this PC does so whatever the playbook says.", 12.0);
            } else {
                muted(ui, "Architect (the model at the helm; you can add a dispatcher later, on the Team page)", 12.0);
                model_combo(ui, "np:orch", &mut d.orch, &cat, true);
                d.leads();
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
                if let Some((p, _)) = d.let_in.as_ref().filter(|x| d.cloud && d.providers.contains(&x.0)) {
                    let r = muted(ui, format!("{} is ticked because the architect is its model. It sees the project's files.", crate::projects::provider_name(p)), 12.0);
                    probe("np:letin", &r);
                }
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
            muted(ui, "In a folder that stays on this PC (listed in state\\boundary.json), or holds one that does, only models on this PC can work. Claude, Gemini, Codex and Devin use your own sign-ins.", 11.5);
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
                self.op(Op::Proj(POp::Created { no: d.no }), move |be| be.project_clone(&url, &folder, Some(&name), &orch, Some(&boundary)));
            } else if !d.playbook.is_empty() {
                let pb = d.playbook.clone();
                let (pb2, f2, n2) = (pb.clone(), folder.clone(), name.clone());
                self.op(Op::Proj(POp::Pb(super::pbui::PbOp::Created { playbook: pb, folder, name, no: Some(d.no) })), move |be| be.project_from_playbook(&pb2, &f2, &n2));
            } else {
                // (one that is paid by use would pay for each role as well: the person picks those)
                let auto = (d.auto && orch["provider"] != json!(crate::service::PROVIDER)).then_some(d.aim);
                self.op(Op::Proj(POp::Created { no: d.no }), move |be| {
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
    pub(super) fn project_gone_ask(&mut self, pid: &str) {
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
    pub(super) fn roles_now(&self, pid: &str, draft: &[Value]) -> Vec<Value> {
        // (one without a name waits on the page until it has one)
        let named: Vec<Value> = draft.iter().filter(|r| !str_of(r, "name").trim().is_empty()).cloned().collect();
        match (self.pj.bases.get(pid), self.proj_rc(pid)) {
            (Some(b), Some(p)) if *b != p["roster"] => crate::autoteam::merge(&named, b, &p["roster"]),
            _ => named,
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
            self.go_gone();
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
            Tab::Rules => self.permissions_tab(ui, &p),
            Tab::Queue => self.queue_tab(ui, &p),
            Tab::Records => self.records_tab(ui, &p),
            Tab::Settings => self.projset_tab(ui, &p),
            // drawn by main_area below the header, across the whole width (tlview.rs)
            Tab::Timeline => return,
        }
        ui.add_space(WIDE);
    }

    /// the dispatcher's escalations (each: kind, text, the architect's answer), the runs and the sign-offs
    fn escalations_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        intro(ui, "Where the dispatcher had to come back to the architect.", "Vabrik makes the dispatcher come back to the architect at fixed moments: a plan change, a review that rejects work, a third failed try at one step, a task that was declined, and before anything counts as done. Only the architect can sign off.");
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
                    chip(ui, if tried { "can be tried" } else { esc_word(str_of(e, "kind")) }, Some(col));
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

    /// where a big round stops (swarm.rs)
    pub(super) fn swarm_row(&mut self, ui: &mut egui::Ui, p: &Value) {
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
                        self.op(Op::Proj(POp::ClaudeCheck), move |be| {
                            let mut v = check(be);
                            v["asked"] = json!(prov);
                            Ok(v)
                        });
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
                let mut trusts = |ui: &mut egui::Ui| {
                    seg(ui, |ui| for (tv, label, tip) in [("verify", "always verify", TRUST_VERIFY), ("normal", "normal", TRUST_NORMAL)] {
                        let on = trust == tv;
                        let b = seg_btn(ui, on, label, (tv == "verify").then_some(WARN())).on_hover_text(tip);
                        probe(&format!("trust:{}:{}", key, tv), &b);
                        if b.clicked() && !on {
                            save = Some((key.clone(), saved.clone(), tv.to_string()));
                        }
                    });
                    ui.label(RichText::new("trust").font(din(12.5)).color(MUTED()));
                };
                // (beside the name where both fit, else below it)
                let state = if !en {
                    "not available"
                } else if crate::projects::is_cloud_provider(str_of(m, "provider")) && m["signin"] != json!("signed-in") {
                    if m["signin"] == json!("missing") { "not installed" } else { "not signed in" }
                } else {
                    ""
                };
                let long = |t: &str, f: egui::FontId| ui.painter().layout_no_wrap(t.to_string(), f, TEXT()).size().x;
                let need = long(str_of(m, "label"), sans(12.5)) + long(state, sans(10.5)) + super::permitui::seg_width(ui, &["always verify", "normal"]) + MARKS;
                let beside = need <= ui.available_width();
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = TIGHT;
                    ui.scope(|ui| {
                        ui.set_opacity(if en { 1.0 } else { 0.45 });
                        badge(ui, str_of(m, "provider"));
                        ui.label(RichText::new(str_of(m, "label")).font(sans(12.5)).color(TEXT()));
                        if !state.is_empty() {
                            ui.label(RichText::new(state).font(sans(10.5)).color(MUTED()));
                        }
                    });
                    if beside {
                        ui.with_layout(Layout::right_to_left(Align::Center), &mut trusts);
                    }
                });
                if !beside {
                    ui.horizontal(trusts);
                }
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
    pub(super) fn models_list(&mut self, ui: &mut egui::Ui, p: &Value, cat: &[Value]) {
        ui.horizontal(|ui| {
        heading(ui, "Models and your notes on them");
        about(
            ui,
            "Your notes on a model reach every architect and dispatcher that has it on the team (as the architect or for a role), in its standing instructions and with every result the model returns. Sub-agents never see notes about themselves. Always verify: its work is marked unverified and its diffs stay locked until a different model has reviewed them, or you override.",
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
                        self.sign_check("gemini");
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
        // (chosen in another project)
        if !roles.contains(&self.pj.f_role) {
            self.pj.f_role.clear();
        }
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
        let g = match self.pj.git.get(&pid).cloned().flatten() {
            None => {
                muted(ui, "Looking at the folder...", 13.0);
                return;
            }
            // (a folder that was renamed or moved is not one without a repository)
            Some(_) if !std::path::Path::new(str_of(p, "folder")).is_dir() => {
                let r = ui.add(egui::Label::new(RichText::new(format!("The project's folder is not there any more: {}. Put it back, or choose its new place under Settings.", str_of(p, "folder"))).font(sans(13.0)).color(BAD())).wrap());
                probe("git:gone", &r);
                return;
            }
            Some(Err(e)) => {
                let r = ui.add(egui::Label::new(RichText::new(format!("The folder could not be looked at. {}", e)).font(sans(13.0)).color(BAD())).wrap());
                probe("git:bad", &r);
                ui.add_space(TIGHT);
                if button(ui, true, "Try again").clicked() {
                    self.load_git(&pid);
                }
                return;
            }
            Some(Ok(g)) => g,
        };
        if g["isRepo"] != json!(true) {
            muted(ui, "This folder is not a git repository. \"Clone a repository\", in the menu beside Projects, makes a project from one, or run git init in the folder yourself.", 12.5);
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
                let msg = self.pj.commit_msg.entry(pid.clone()).or_default();
                let te = ui.add(fit_field(ui, msg, "The start page has one main button and a menu", "commit message"));
                probe("commitmsg", &te);
                let can = !busy && g["changed"].as_u64().unwrap_or(0) > 0 && !msg.trim().is_empty();
                let m = msg.trim().to_string();
                let b = primary(ui, can, "Commit");
                probe("commit", &b);
                if b.clicked() {
                    let p2 = pid.clone();
                    self.pj.busy.insert(pid.clone());
                    self.op(Op::Proj(POp::GitAct { pid: pid.clone(), commit: true }), move |be| be.project_commit(&p2, &m));
                }
                let b = button(ui, !busy, "Push");
                probe("push", &b);
                if b.clicked() {
                    let p2 = pid.clone();
                    self.pj.busy.insert(pid.clone());
                    self.op(Op::Proj(POp::GitAct { pid: pid.clone(), commit: false }), move |be| be.project_push(&p2, false));
                }
                let b = button(ui, !busy && g["upstream"].is_string(), "Pull");
                probe("pull", &b);
                if b.on_hover_text("Download new commits into this folder. Works only when nothing has to be merged").clicked() {
                    let p2 = pid.clone();
                    self.pj.busy.insert(pid.clone());
                    self.op(Op::Proj(POp::GitAct { pid: pid.clone(), commit: false }), move |be| be.project_pull(&p2));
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
                    self.op(Op::Proj(POp::GitAct { pid: pid.clone(), commit: false }), move |be| be.project_push(&p2, true));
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
        // (the project goes on naming a chat that was deleted)
        let sids: Vec<String> = p["sessions"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default().into_iter().filter(|s| self.convs.contains_key(s) || self.sessions.iter().any(|r| str_of(r, "id") == s)).collect();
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
            let p = self.proj(&pid);
            let done = s["status"] == json!("done");
            let when = if !done && crate::projects::at_work(&s) { "It is still at work." } else if !done { "It was not finished, so it cannot be applied. Whoever gets the task next goes on from here." } else { match p.as_ref().map_or(Way::Click, |p| crate::mqueue::way(p)) {
                _ if !cloud && p.as_ref().is_some_and(|p| crate::mqueue::commits(p)) => "It goes into the folder by itself, with a commit, once the architect signed it off.",
                Way::Itself if !cloud => "It goes into the folder by itself once its tests and the judge are through.",
                Way::AsChat if !cloud => "In Auto, Auto+ and \"Works by itself\" it goes into the folder once its tests and the judge are through, otherwise when you press Apply.",
                _ => "Nothing reaches the folder until you press Apply.",
            } };
            muted(ui, format!("On its own branch {} (made from {}). {when}", str_of(&s["worktree"], "branch"), str_of(&s["worktree"], "base").chars().take(8).collect::<String>()), 12.0);
            match self.pj.diffs.get(sub).cloned() {
                None => {
                    if !crate::projects::at_work(&s) && ui.button("Show the diff").clicked() {
                        self.load_sub_diff(sub);
                    }
                }
                Some(None) => {
                    muted(ui, "Loading the diff...", 12.0);
                }
                Some(Some(Err(e))) => notice(ui, "error", None, &e, &[]),
                Some(Some(Ok(v))) => {
                    if v["truncated"] == json!(true) {
                        notice(ui, "warn", None, "The diff is very long and is cut here. The branch has all of it.", &[]);
                    }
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
                            &format!("{} on {} rejected this work. The architect was asked about it; override only if you disagree.", str_of(&s["rejected"], "role"), str_of(&s["rejected"], "modelLabel")),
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
                    let b = danger(ui, !busy && !crate::projects::at_work(&s), "Discard");
                    probe("sub:discard", &b);
                    if b.clicked() {
                        let l: Vec<&str> = changed.iter().map(|c| str_of(c, "path")).collect();
                        let what = if l.is_empty() { "What it wrote is".to_string() } else { format!("Its changes in {}{} are", l[..l.len().min(5)].join(", "), if l.len() > 5 { format!(" and {} more", l.len() - 5) } else { String::new() }) };
                        self.confirm = Some(super::Confirm::Sure { text: format!("Discard this work?\n\n{} not in your folder{}", what, if cloud { ". The run's own branch keeps them." } else { ", and cannot be brought back." }), yes: "Discard".into(), what: super::Sure::Discard(sub.into()) });
                    }
                    // (nobody here has looked at it yet: a role of the team can)
                    if cloud {
                        let b = button(ui, true, "Have it reviewed").on_hover_text("Writes the question to the architect into the message box. You send it");
                        probe("sub:review", &b);
                        if b.clicked() {
                            // (first the project: its box is another one)
                            let t = format!("Look at {} with inspect. It is work from the cloud, for this task: {}\n\nAsk a role that only reads, on another model, for a \"review of {}\" with its diff. Then tell me in plain words what is good, what is wrong, and whether I should apply it.", sub, one_line_ui(str_of(&s, "task"), 300), sub);
                            self.pj.tab = Tab::Home;
                            self.select(&pid);
                            self.words_add(&t);
                        }
                    }
                    if locked {
                        let b = danger(ui, !busy && s["status"] == json!("done"), "Override: apply without review");
                        probe("suboverride", &b);
                        if b.clicked() {
                            self.confirm = Some(super::Confirm::OverrideApply { sub: sub.to_string(), model: str_of(&s, "modelLabel").to_string(), no: str_of(&s["rejected"], "role").to_string() });
                        }
                    }
                }
            });
            muted(ui, "Apply refuses when a file in the folder changed since the branch was made.", 11.5);
        } else if !changed.is_empty() {
            if s["worktree"]["discarded"] == json!(true) {
                muted(ui, "This work was discarded. None of it went into the folder.", 12.0);
            }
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
                let still = matches!(str_of(&s, "status"), "queued" | "working" | "waiting");
                muted(ui, if sid.is_some() { "Loading..." } else if still { "Not started yet (waiting for a free copy or for the model)." } else { "It never began, so there is nothing to read." }, 12.0);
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

/// why the dispatcher came back (arch.rs KINDS), in words
fn esc_word(kind: &str) -> &str {
    match kind {
        "plan-change" => "plan changed",
        "third-failure" => "failed three times",
        "refusal" => "declined",
        "incomplete-report" => "report incomplete",
        "holdout-failed" => "hidden checks",
        crate::halts::STOPPED => "stopped early",
        "other" => "question",
        k => k,
    }
}
fn one_line_ui(s: &str, max: usize) -> String {
    let t: String = s.chars().take(max).collect();
    if t.len() < s.len() { format!("{}...", t) } else { t }
}

/// `want` when the model has that level, else the model's default (nothing for a model not known now)
pub(super) fn fit(cat: &[Value], key: &str, want: &str) -> String {
    let lv = levels_for(cat, key);
    if lv.is_empty() || lv.iter().any(|l| l == want) {
        return want.into();
    }
    let d = cat.iter().find(|m| mkey(m) == key).map(|m| str_of(m, "effortDefault").to_string()).unwrap_or_default();
    if lv.contains(&d) { d } else { lv[lv.len() - 1].clone() }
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
mod form_tests {
    use super::*;
    #[test]
    fn the_company_of_the_architect_is_let_in_with_it() {
        let mut d = NewProj { orch: "local/m".into(), ..Default::default() };
        d.leads();
        assert!(!d.cloud && d.providers.is_empty());
        d.orch = "claude/some-model".into();
        d.leads();
        assert!(d.cloud && d.providers.contains("claude") && d.let_in.is_some());
        // another architect: nothing is left open that nobody chose
        d.orch = "local/m".into();
        d.leads();
        assert!(!d.cloud && d.providers.is_empty());
        // what the person ticked themselves stays theirs, and what they take off is not put back
        (d.cloud, d.orch) = (true, "codex/some-model".into());
        d.providers.insert("codex".into());
        d.leads();
        d.providers.remove("codex");
        d.leads();
        assert!(d.cloud && d.providers.is_empty() && d.let_in.is_none());
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    /// its page was opened while it still waited for its turn: the conversation is fetched once there is one, and once only
    #[test]
    fn a_conversation_that_began_later_is_fetched() {
        let had = |v: Value| Some(Some(Ok(v)));
        assert!(ask_anew(None, &json!("s1")) && ask_anew(had(json!({"id": null})).as_ref(), &json!("s1")));
        assert!(!ask_anew(had(json!({"id": "s1"})).as_ref(), &json!("s1")) && !ask_anew(Some(&None), &json!("s1")) && !ask_anew(Some(&Some(Err("gone".into()))), &json!("s1")));
    }
}
