// A project's Team page: whether the architect sets the team up, then one line for each role; a press opens it. What is changed is saved at
// once and can be taken back. The dispatcher, saved teams, the test pack and the notes on models stand behind "More options"
use super::projui::{fit, levels_for, mkey, model_combo, LetAgain, POp, Tab};
use super::settingsui::{inset, lines, Lines};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::autoteam::Aim;
use crate::util::{ago, str_of};
use eframe::egui::{self, Align, RichText, TextEdit, Ui};
use serde_json::{json, Value};

const MAY: [(&str, &str, &str); 3] = [
    ("read", "Read", "Reads files and answers. Best for judges and reviewers."),
    ("write", "Write", "Changes files too, but cannot build or test them."),
    ("run", "Run commands", "Changes files, builds, tests and starts things. What asks you first is on the project's Permissions page."),
];
/// how many changes can be taken back
const BACK: usize = 20;

/// a team as it was before a change, and as the change left it
struct Back {
    pid: String,
    before: Value,
    after: Option<Value>,
}
#[derive(Default)]
pub struct Team {
    pid: String,
    /// the lines that are open: "architect", "dispatcher", a role's number
    open: Vec<String>,
    /// the role whose report is open
    report: Option<usize>,
    /// a hand was on a field at this time: what it writes is saved once it is left
    hand: f64,
    /// what was sent and not taken: not sent again before something changes
    sent: Option<Vec<Value>>,
    back: Vec<Back>,
}
fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// a name and its control: beside it where there is room, else below it
pub(super) fn wide<R>(ui: &mut Ui, l: &mut Lines, name: &str, under: &str, keep: f32, right: impl FnOnce(&mut Ui) -> R) -> R {
    if keep <= ui.available_width() * 0.62 {
        return l.line(ui, "", name, under, keep, false, right).1;
    }
    l.line(ui, "", name, under, 0.0, false, |_| ());
    let r = ui.horizontal_wrapped(right).inner;
    ui.add_space(PAD);
    r
}
/// (what the combos of a model need: a wide one, or what the page has)
fn room(ui: &Ui) -> f32 {
    300.0_f32.min(ui.available_width() * 0.6)
}
/// a model and how long it thinks, as the two lines of an open role. Changed?
fn model_lines(ui: &mut Ui, l: &mut Lines, id: &str, th_id: &str, k: &mut String, th: &mut String, cat: &[Value]) -> bool {
    let (k0, th0) = (k.clone(), th.clone());
    let w = room(ui);
    l.line(ui, "", "Model", "", w, false, |ui| model_combo(ui, id, k, cat, true));
    *th = fit(cat, k, th);
    let lv = levels_for(cat, k);
    if lv.len() > 1 {
        l.line(ui, "", "Thinking", "How long it may think before it answers.", 130.0, false, |ui| {
            let r = combo(th_id).selected_text(capital(th)).width(110.0).show_ui(ui, |ui| {
                for v in &lv {
                    ui.selectable_value(th, v.clone(), capital(v));
                }
            });
            probe(th_id, &r.response);
        });
    }
    *k != k0 || *th != th0
}

impl App {
    /// a model as a line says it: its name, how long it thinks, and whether it can work now
    fn team_model(&self, m: &Value, th: &str) -> String {
        let k = mkey(m);
        let Some(c) = self.pj.catalogue.iter().find(|c| mkey(c) == k) else { return if m.is_object() { "not there any more".into() } else { "no model yet".into() } };
        let name = crate::chats::short(str_of(c, "label")).to_string();
        if c["enabled"] != json!(true) {
            return format!("{}, not available", name);
        }
        if levels_for(&self.pj.catalogue, &k).len() > 1 && !th.is_empty() { format!("{}, {}", name, capital(th)) } else { name }
    }
    fn team_line(&mut self, ui: &mut Ui, l: &mut Lines, id: &str, name: &str, under: &str, says: &str) -> bool {
        let is = self.set_all() || self.pj.team.open.iter().any(|x| x == id);
        if l.fold(ui, &format!("team:{}", id), name, under, says, is) {
            if is {
                self.pj.team.open.retain(|x| x != id);
            } else {
                self.pj.team.open.push(id.into());
            }
        }
        is
    }

    pub(super) fn team_tab(&mut self, ui: &mut Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        if self.pj.team.pid != pid {
            (self.pj.team.pid, self.pj.team.open, self.pj.team.report) = (pid.clone(), vec![], None);
        }
        let cat = self.pj.catalogue.clone();
        let mut roster = self.pj.drafts.get(&pid).cloned().unwrap_or_else(|| p["roster"].as_array().cloned().unwrap_or_default());
        let (mut changed, mut remove) = (false, None);
        self.auto_section(ui, p);
        section(ui, "Roles", "Whom the architect can hand work to. Each has a name you choose, a model, what it may do, and one line about its work. A change counts from the next task on.");
        ui.add_space(TIGHT);
        lines(ui, |ui, l| {
            self.architect_line(ui, l, p, &cat);
            if p["dispatcher"].is_object() {
                self.dispatcher_line(ui, l, p, &cat);
            }
            for (i, r) in roster.iter_mut().enumerate() {
                let name = match str_of(r, "name").trim() {
                    "" => "New role".to_string(),
                    n => capital(n),
                };
                let job = match str_of(r, "job").trim() {
                    "" if str_of(r, "name").trim().is_empty() => "Give it a name, then it belongs to the team.",
                    "" => "Nothing is said about its work yet.",
                    j => j,
                }
                .to_string();
                let says = self.team_model(&r["model"], str_of(r, "thinking"));
                if self.team_line(ui, l, &i.to_string(), &name, &job, &says) {
                    match inset(ui, |ui, l| self.role_lines(ui, l, p, i, r, &cat)) {
                        Did::Nothing => {}
                        Did::Changed => changed = true,
                        Did::Gone => remove = Some(i),
                    }
                }
            }
        });
        if roster.is_empty() {
            let t = if crate::autoteam::on(p) { "No roles yet: the architect picks them when you tell it what to make. You can also add your own." } else { "No roles yet: the architect works alone. Add a role and it can hand out work." };
            ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(MUTED())).wrap());
            ui.add_space(TIGHT);
        } else if crate::projects::only_readers(&json!(roster)) {
            let r = ui.scope(|ui| notice(ui, "info", Some("Every role here can only read."), "So the architect has to do the work itself. Choose \"Run commands\" for each role that should do some of it.", &[])).response;
            probe("roles:readers", &r);
            ui.add_space(TIGHT);
        }
        ui.horizontal_wrapped(|ui| {
            let b = button(ui, true, "Add a role");
            probe("addrole", &b);
            if b.clicked() {
                // a new role starts on the first local model (cloud ones are picked on purpose)
                let on = |m: &&Value| m["enabled"] == json!(true);
                let first = cat.iter().filter(on).find(|m| m["provider"] == json!("local")).or_else(|| cat.iter().find(on)).cloned().unwrap_or(json!({}));
                self.pj.team.open = vec![roster.len().to_string()];
                roster.push(json!({"name": "", "model": {"provider": str_of(&first, "provider"), "id": first["id"]}, "maxCopies": 1, "permission": crate::projects::starts_as(""), "new": true, "thinking": first["effortDefault"], "job": ""}));
                changed = true;
            }
            self.team_back(ui, &pid, p);
        });
        if let Some(i) = remove {
            roster.remove(i);
            (self.pj.team.open, self.pj.team.report) = (vec![], None);
            changed = true;
        }
        if changed {
            if !self.pj.drafts.contains_key(&pid) {
                self.pj.bases.insert(pid.clone(), p["roster"].clone());
            }
            self.pj.drafts.insert(pid.clone(), roster.clone());
            self.pj.dirty.insert(pid.clone());
        }
        ui.add_space(GAP);
        if self.more(ui, "team", "dispatcher, saved teams, test pack, notes on models") {
            if !p["dispatcher"].is_object() {
                lines(ui, |ui, l| {
                    if l.act(ui, "disp:none", "Dispatcher", "A second model that hands out the jobs, so that the architect only plans and decides. It starts with the architect's model.", !self.pj.busy.contains(&pid), "Add a dispatcher") {
                        let a = if p["architect"].is_object() { &p["architect"] } else { &p["orchestrator"] };
                        self.team_put(&pid, json!({"dispatcher": {"provider": a["provider"], "id": a["id"], "thinking": p["thinking"]}}));
                        self.pj.team.open.push("dispatcher".into());
                    }
                });
            }
            self.saved_teams(ui, &pid, &roster);
            self.testpack_row(ui, &pid, roster.len());
            self.models_list(ui, p, &cat);
            // which local model is at work
            let q = self.pj.sched["queue"].as_array().map_or(0, |a| a.len());
            let held: Vec<String> = self.pj.sched["leases"].as_array().into_iter().flatten().map(|l| format!("{} ({})", str_of(l, "card"), l["n"])).collect();
            let sw = self.pj.sched["swapping"].as_str().map(|s| format!(" Loading {}.", s)).unwrap_or_default();
            ui.add_space(GAP);
            muted(ui, format!("One local model works at a time. In use: {}. Waiting: {}.{}", if held.is_empty() { "none".into() } else { held.join(", ") }, q, sw), 12.5);
        }
    }

    fn team_put(&mut self, pid: &str, patch: Value) {
        let p2 = pid.to_string();
        self.pj.busy.insert(p2.clone());
        self.let_do(pid, LetAgain::Patch(patch), None);
    }
    fn architect_line(&mut self, ui: &mut Ui, l: &mut Lines, p: &Value, cat: &[Value]) {
        let pid = str_of(p, "id").to_string();
        let a = if p["architect"].is_object() { p["architect"].clone() } else { p["orchestrator"].clone() };
        let says = self.team_model(&a, str_of(p, "thinking"));
        if !self.team_line(ui, l, "architect", "Architect", "You talk to it. It plans, hands out the work and signs it off.", &says) {
            return;
        }
        inset(ui, |ui, l| {
            let (mut k, mut th) = (mkey(&a), str_of(p, "thinking").to_string());
            if model_lines(ui, l, "orch", "orch-th", &mut k, &mut th, cat)
                && let Some((pv, id)) = k.split_once('/')
            {
                self.team_put(&pid, json!({"architect": {"provider": pv, "id": id}, "thinking": th}));
            }
            // (a policy of the project: policies.rs)
            if let Some(Ok(v)) = self.pj.policies.get(&pid).cloned().flatten() {
                l.between(ui);
                ui.add_space(PAD);
                self.policy_rows(ui, &pid, &v, &["handOver"]);
                ui.add_space(PAD);
            }
        });
    }
    fn dispatcher_line(&mut self, ui: &mut Ui, l: &mut Lines, p: &Value, cat: &[Value]) {
        let pid = str_of(p, "id").to_string();
        let d = p["dispatcher"].clone();
        let says = self.team_model(&d, str_of(&d, "thinking"));
        if !self.team_line(ui, l, "dispatcher", "Dispatcher", "It hands out the jobs, so that the architect only plans and decides.", &says) {
            return;
        }
        inset(ui, |ui, l| {
            let (mut k, mut th) = (mkey(&d), str_of(&d, "thinking").to_string());
            if model_lines(ui, l, "disp", "disp-th", &mut k, &mut th, cat)
                && let Some((pv, id)) = k.split_once('/')
            {
                self.team_put(&pid, json!({"dispatcher": {"provider": pv, "id": id, "thinking": th}}));
            }
            if l.act(ui, "disp:none", "Work without the dispatcher", "The architect then hands out the jobs itself.", !self.pj.busy.contains(&pid), "Remove") {
                self.team_put(&pid, json!({"dispatcher": null}));
            }
        });
    }

    /// everything about one role
    fn role_lines(&mut self, ui: &mut Ui, l: &mut Lines, p: &Value, i: usize, r: &mut Value, cat: &[Value]) -> Did {
        let mut did = Did::Nothing;
        let mut hand = false;
        let half = room(ui);
        let mut name = str_of(r, "name").to_string();
        let te = l.line(ui, "", "Name", "", half, false, |ui| ui.add(TextEdit::singleline(&mut name).font(sans(14.0)).char_limit(40).desired_width(ui.available_width()).margin(pad(PAD, GAP)).hint_text("security reviewer"))).1;
        probe(&format!("role:{}:name", i), &te);
        hand |= te.has_focus();
        if te.changed() {
            // (until the owner chooses, its name says what a new one may do)
            if r["new"] == json!(true) {
                r["permission"] = json!(crate::projects::starts_as(&name));
            }
            r["name"] = json!(name);
            did = Did::Changed;
        }
        l.line(ui, "", "What it does", "One line. Write $ and a skill's name to give it that skill.", 0.0, false, |_| ());
        let mut job = str_of(r, "job").to_string();
        let te = ui.add(TextEdit::singleline(&mut job).font(sans(14.0)).char_limit(300).desired_width(f32::INFINITY).margin(pad(PAD, GAP)).hint_text("writes the pages"));
        probe(&format!("role:{}:job", i), &te);
        hand |= te.has_focus();
        if te.changed() {
            r["job"] = json!(job);
            did = Did::Changed;
        }
        ui.add_space(PAD);
        let mut k = if r["model"].is_object() { mkey(&r["model"]) } else { String::new() };
        let mut th = str_of(r, "thinking").to_string();
        if model_lines(ui, l, &format!("role:{}:model", i), &format!("role:{}:think", i), &mut k, &mut th, cat) {
            if let Some((pv, id)) = k.split_once('/') {
                r["model"] = json!({"provider": pv, "id": id});
            }
            r["thinking"] = json!(th);
            did = Did::Changed;
        }
        let may = MAY.iter().find(|m| m.0 == str_of(r, "permission")).unwrap_or(&MAY[0]);
        let keep = super::permitui::seg_width(ui, &MAY.map(|m| m.1));
        wide(ui, l, "It may", may.2, keep, |ui| {
            seg(ui, |ui| {
                ui.horizontal(|ui| {
                    for (pv, label, tip) in MAY {
                        let b = seg_btn(ui, may.0 == pv, label, None).on_hover_text(tip);
                        probe(&format!("role:{}:perm:{}", i, pv), &b);
                        if b.clicked() && may.0 != pv {
                            (r["permission"], r["new"]) = (json!(pv), json!(false));
                            did = Did::Changed;
                        }
                    }
                });
            });
        });
        let mut number = |ui: &mut Ui, l: &mut Lines, key: &str, name: &str, under: &str, n: &mut u32, range: std::ops::RangeInclusive<u32>| {
            let d = l.line(ui, "", name, under, 56.0, false, |ui| ui.add(egui::DragValue::new(n).range(range))).1;
            probe(&format!("role:{}:{}", i, key), &d);
            hand |= d.has_focus() || d.dragged();
            d.on_hover_text("Drag it, or click and type").changed()
        };
        let mut n = r["maxCopies"].as_u64().unwrap_or(1) as u32;
        if number(ui, l, "copies", "How many at once", "How many of this role may work at the same time.", &mut n, 1..=16) {
            r["maxCopies"] = json!(n);
            did = Did::Changed;
        }
        // (only where the project may use the cloud, and for a role that can work there)
        if p["away"].is_string() && crate::cloudwork::can(r) {
            let mut n = crate::cloudwork::places(r) as u32;
            if number(ui, l, "cloud", "How many more in the cloud", "On Anthropic's computers, at the same time. The architect decides which task goes there. 0: none.", &mut n, 0..=crate::cloudwork::MOST as u32) {
                r["inCloud"] = json!(n);
                did = Did::Changed;
            }
        }
        if hand {
            self.pj.team.hand = self.now();
        }
        super::autoui::whose(ui, p, i, r);
        // (how its model does, once enough of its work was looked at)
        if let Some(t) = crate::track::so_far(&self.pj.ext.records, p, r) {
            let t = ui.add(egui::Label::new(RichText::new(format!("{}.", t)).font(sans(13.0)).color(MUTED())).wrap());
            probe(&format!("role:{}:track", i), &t);
            t.on_hover_text("From the project's tests and its judge: how many pieces were right without a second try. Nothing is changed by it.");
        }
        if self.more(ui, "role", "memory, subagents, its report, remove") {
            let mut l = Lines::default();
            match self.role_rare(ui, &mut l, p, i, r, cat) {
                Did::Nothing => {}
                x => did = x,
            }
        }
        ui.add_space(TIGHT);
        did
    }
    fn role_rare(&mut self, ui: &mut Ui, l: &mut Lines, p: &Value, i: usize, r: &mut Value, cat: &[Value]) -> Did {
        let mut did = Did::Nothing;
        let keeps = crate::keeps::remembers(r);
        if l.switch(ui, &format!("role:{}:remembers", i), "Remembers its tasks", "On: keeps one chat for all its tasks.\nOff: starts a fresh chat for each task, best for reviewers and judges.", true, keeps) {
            r["remembers"] = json!(!keeps);
            did = Did::Changed;
        }
        if crate::judged::can_try(r) {
            let on = crate::judged::tries(r);
            if l.switch(ui, &format!("role:{}:tries", i), "Runs tests", "On: builds and tests what it judges, in a copy that is thrown away afterwards.\nOff: only reads it.", true, on) {
                r["tries"] = json!(!on);
                did = Did::Changed;
            }
        }
        if self.role_account_line(ui, l, i, r) {
            did = Did::Changed;
        }
        // (whom its workers may hand pieces of a task to: subagents.rs)
        let fits = |m: &Value| crate::subagents::fits(&r["model"], m).is_ok();
        let mut all: Vec<Value> = cat.iter().filter(|m| m["enabled"] == json!(true) && fits(m)).cloned().collect();
        let has = crate::subagents::of_role(r).map(mkey);
        if (has.is_some() || !all.is_empty()) && l.switch(ui, &format!("role:{}:helpers", i), "Subagents", "On: each of them can hand pieces of its task to up to 4 subagents at the same time, which uses more of your plan.\nOff: each does all of its task itself.", true, has.is_some()) {
            // (its own model first, else the first one that can)
            let own = mkey(&r["model"]);
            let to = all.iter().find(|m| mkey(m) == own).or(all.first()).filter(|_| has.is_none());
            r["helpers"] = to.map_or(Value::Null, |m| json!({"provider": m["provider"], "id": m["id"]}));
            did = Did::Changed;
        }
        if let Some(was) = has {
            // (one that cannot work here any more still shows)
            if !all.iter().any(|m| mkey(m) == was) {
                all.extend(cat.iter().find(|m| mkey(m) == was).cloned());
            }
            let mut k = was.clone();
            let w = room(ui);
            l.line(ui, "", "The subagents' model", "", w, false, |ui| model_combo(ui, &format!("role{}-help", i), &mut k, &all, true));
            if k != was
                && let Some((p, id)) = k.split_once('/')
            {
                r["helpers"] = json!({"provider": p, "id": id});
                did = Did::Changed;
            }
        }
        let m = l.line(ui, "", "Which model suits it", "How each did in this kind of work, from your own projects.", 80.0, false, |ui| self.suggest_menu(ui, p, i, r)).1;
        if let Some(m) = m {
            let k = mkey(&m);
            r["thinking"] = json!(fit(cat, &k, str_of(r, "thinking")));
            r["model"] = m;
            did = Did::Changed;
        }
        self.role_away(ui, l, p, i, r);
        self.role_report(ui, l, p, i, r);
        if l.act(ui, &format!("role:{}:remove", i), "Remove this role", "Its finished work stays. \"Undo\" brings it back.", true, "Remove") {
            did = Did::Gone;
        }
        did
    }

    /// what was changed is saved once the hand is off it, whatever page is open by then
    pub(super) fn team_keep(&mut self, ctx: &egui::Context) {
        if self.pj.dirty.is_empty() {
            return;
        }
        if self.now() - self.pj.team.hand < 0.2 {
            return ctx.request_repaint_after(std::time::Duration::from_millis(120));
        }
        let due: Vec<String> = self.pj.dirty.iter().filter(|p| !self.pj.busy.contains(*p)).cloned().collect();
        for pid in due {
            let (Some(p), Some(mut draft)) = (self.proj(&pid).cloned(), self.pj.drafts.get(&pid).cloned()) else {
                self.pj.dirty.remove(&pid);
                continue;
            };
            // (an emptied name is no way to take a role out of the team: it has its old one again)
            for i in 0..draft.len() {
                let was = &p["roster"][i];
                let same = str_of(&draft[i], "name").trim().is_empty() && was.is_object() && ["job", "model"].iter().all(|k| was[*k] == draft[i][*k]);
                if same && !draft.iter().any(|d| d["name"] == was["name"]) {
                    draft[i]["name"] = was["name"].clone();
                    self.pj.drafts.insert(pid.clone(), draft.clone());
                }
            }
            if self.pj.team.sent.as_ref() == Some(&draft) {
                continue;
            }
            // (one without a name waits on the page until it has one)
            let to = self.roles_now(&pid, &draft);
            if json!(to) == p["roster"] {
                self.pj.dirty.remove(&pid);
                if to.len() == draft.len() {
                    self.pj.drafts.remove(&pid);
                }
                continue;
            }
            self.pj.team.back.push(Back { pid: pid.clone(), before: json!({"roster": p["roster"], "auto": p["auto"]}), after: None });
            if self.pj.team.back.len() > BACK {
                self.pj.team.back.remove(0);
            }
            self.pj.team.sent = Some(draft.clone());
            // (a model of a maker that is not in the project yet: its question comes first)
            self.let_do(&pid, LetAgain::Roles { draft, save: to }, None);
        }
    }
    /// that question was answered with no: the roles go on with the models they had, and what else was written stays
    pub(super) fn team_not(&mut self, pid: &str) {
        self.pj.team.back.retain(|b| b.pid != pid || b.after.is_some());
        self.pj.team.sent = None;
        let (Some(p), Some(draft)) = (self.proj(pid).cloned(), self.pj.drafts.get_mut(pid)) else { return };
        let had = p["roster"].as_array().cloned().unwrap_or_default();
        for r in draft.iter_mut() {
            match had.iter().find(|h| h["name"] == r["name"]) {
                Some(h) => ["model", "thinking", "helpers"].iter().for_each(|k| r[*k] = h[*k].clone()),
                None => {
                    r["model"] = if p["architect"].is_object() { p["architect"].clone() } else { p["orchestrator"].clone() };
                    (r["thinking"], r["helpers"]) = (p["thinking"].clone(), Value::Null);
                }
            }
        }
    }
    /// the answer to it
    pub(super) fn team_kept(&mut self, pid: &str, sent: &[Value], r: &Result<Value, String>) {
        let Some(at) = self.pj.team.back.iter().rposition(|b| b.pid == pid && b.after.is_none()) else { return };
        let Ok(v) = r else {
            // (what was said about it stays in sight; the next change tries again)
            self.pj.team.back.remove(at);
            return;
        };
        // (a question came back in its place: nothing is saved yet)
        if v["ask"].is_string() {
            return;
        }
        self.pj.team.back[at].after = Some(v["roster"].clone());
        self.pj.team.sent = None;
        // (more was written meanwhile: that stays, and is saved next)
        if self.pj.drafts.get(pid).is_some_and(|d| *d != sent) {
            self.pj.bases.insert(pid.into(), v["roster"].clone());
            return;
        }
        self.pj.dirty.remove(pid);
        if sent.iter().any(|r| str_of(r, "name").trim().is_empty()) {
            self.pj.bases.insert(pid.into(), v["roster"].clone());
        } else {
            self.pj.drafts.remove(pid);
        }
    }
    /// "Saved", with the way back
    fn team_back(&mut self, ui: &mut Ui, pid: &str, p: &Value) {
        let last = self.pj.team.back.iter().rposition(|b| b.pid == pid);
        let Some((at, b)) = last.map(|at| (at, &self.pj.team.back[at])) else { return };
        if self.pj.dirty.contains(pid) || b.after.is_none() {
            return;
        }
        // (somebody changed the team since: that is not taken back with it)
        if b.after.as_ref() != Some(&p["roster"]) {
            self.pj.team.back.retain(|b| b.pid != pid);
            return;
        }
        ui.add_space(GAP);
        icon(ui, ic::CHECK, 11.0, OK());
        muted(ui, "Saved", 13.0);
        let u = tlink(ui, "Undo");
        probe("team:back", &u);
        if u.on_hover_text("Brings back the team from before your last change").clicked() && !self.pj.busy.contains(pid) {
            let b = self.pj.team.back.remove(at);
            self.pj.busy.insert(pid.into());
            self.pj.drafts.remove(pid);
            self.pj.team.open.clear();
            let p2 = pid.to_string();
            self.op(Op::Proj(POp::Saved { pid: pid.into(), roles: None }), move |be| be.team_back(&p2, &b.before, &b.after.unwrap_or_default()));
        }
    }

    /// a saved team takes the place of the one that is here: asked first, unless there is nothing to lose
    pub(super) fn team_take(&mut self, pid: &str, roster: &[Value], n: String) {
        let what = super::Sure::Team { pid: pid.into(), name: n.clone() };
        if roster.is_empty() {
            return self.sure_do(what);
        }
        let names: Vec<&str> = roster.iter().map(|r| str_of(r, "name")).filter(|x| !x.trim().is_empty()).collect();
        self.confirm = Some(super::Confirm::Sure { text: format!("Use the team \"{}\"?\n\nIt takes the place of the roles that are here now: {}. To keep them, save this team under a name first.", n, names.join(", ")), yes: "Replace the team".into(), what });
    }
    fn saved_teams(&mut self, ui: &mut Ui, pid: &str, roster: &[Value]) {
        setting(ui, "Saved teams", "Keep these roles under a name, and use them in another project.", "", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(fit_field(ui, &mut self.pj.tpl_name, "Two coders and a judge", "a name for this team"));
                let b = button(ui, !self.pj.tpl_name.trim().is_empty() && !roster.is_empty(), "Save this team");
                probe("savetpl", &b);
                if b.clicked() {
                    let (n, r2) = (self.pj.tpl_name.trim().to_string(), roster.to_vec());
                    self.op(Op::Proj(POp::Note { pid: pid.into() }), move |be| be.template_save(&n, &r2));
                }
                let tpls = self.pj.templates.clone();
                ui.add_enabled_ui(!tpls.is_empty(), |ui| {
                    ui.menu_button("Use a saved team", |ui| {
                        for t in &tpls {
                            let n = str_of(t, "name").to_string();
                            if ui.button(format!("{} ({})", n, plural(t["roster"].as_array().map_or(0, |a| a.len()), "role"))).clicked() {
                                self.team_take(pid, roster, n);
                                ui.close();
                            }
                        }
                    });
                });
            });
        });
    }

    /// may the architect set up the team, and how much may it cost
    fn auto_section(&mut self, ui: &mut Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let on = crate::autoteam::on(p);
        ui.add_space(TIGHT);
        let mut put: (Option<bool>, Option<&'static str>) = (None, None);
        let mut back = None;
        lines(ui, |ui, l| {
            let say = "On: it picks the roles, their models and the test command, and changes them while it works. What you set yourself stays.\nOff: the team is yours alone.";
            if l.switch(ui, "team:auto", "The architect sets up the team", say, true, on) {
                put.0 = Some(!on);
            }
            if !on {
                return;
            }
            let mut aim = Aim::of(p);
            let keep = super::permitui::seg_width(ui, &Aim::ALL.map(|a| a.title()));
            if wide(ui, l, "How much it may use", aim.say(), keep, |ui| super::autoui::aim_pick(ui, "team:aim", &mut aim)) {
                put.1 = Some(aim.word());
            }
            let last = &p["auto"]["last"];
            if last.is_object() {
                let t: Vec<&str> = last["lines"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let t = format!("{}: {}.", ago(last["at"].as_u64().unwrap_or(0)), t.join("; ").trim_end_matches('.'));
                if l.act(ui, "team:undo", "Its last change", &t, true, "Undo") {
                    back = Some(str_of(last, "id").to_string());
                }
            }
        });
        if on {
            muted(ui, "It uses only models of the companies this project may use already, never a paid service, another PC or the cloud.", 12.5);
        }
        if put != (None, None) {
            let p2 = pid.clone();
            self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.project_auto(&p2, put.0, put.1));
        } else if let Some(id) = back {
            let p2 = pid.clone();
            self.op(Op::Proj(POp::Saved { pid, roles: None }), move |be| be.team_undo(&p2, &id));
        }
        ui.add_space(GAP);
    }

    /// what "done" means for a role, and what its report must contain
    fn role_report(&mut self, ui: &mut Ui, l: &mut Lines, p: &Value, i: usize, r: &Value) {
        let pid = str_of(p, "id").to_string();
        let name = str_of(r, "name").trim().to_string();
        // (it belongs to a role that is saved)
        if name.is_empty() || !p["roster"].as_array().is_some_and(|a| a.iter().any(|x| str_of(x, "name").eq_ignore_ascii_case(&name))) {
            return;
        }
        let key = (pid.clone(), name.to_lowercase());
        let c = p["contracts"].get(name.to_lowercase()).cloned().filter(|c| c.is_object());
        let says = match c.as_ref().map(|c| str_of(c, "by")) {
            None => "as it came",
            Some("owner") => "written by you",
            Some(_) => "written by the architect",
        };
        let open = self.pj.team.report == Some(i);
        if l.fold(ui, &format!("contract:{}:toggle", i), "Its report", "When its work counts as done, and what its report has to say.", says, open) {
            self.pj.team.report = (!open).then_some(i);
        }
        if !open {
            return;
        }
        let def = crate::board::default_contract(r);
        let parts_of = |v: &Value| v["parts"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" | ");
        let (mut done, mut parts) = self.pj.contract_drafts.get(&key).cloned().unwrap_or_else(|| {
            let src = c.as_ref().unwrap_or(&def);
            (str_of(src, "done").to_string(), parts_of(src))
        });
        muted(ui, "It is done when", 13.0);
        let a = ui.add(TextEdit::multiline(&mut done).desired_rows(3).desired_width(f32::INFINITY));
        probe(&format!("contract:{}:done", i), &a);
        ui.add_space(TIGHT);
        muted(ui, "Its report has these parts, with | between them", 13.0);
        let b = ui.add(TextEdit::singleline(&mut parts).desired_width(f32::INFINITY));
        probe(&format!("contract:{}:parts", i), &b);
        if a.changed() || b.changed() {
            self.pj.contract_drafts.insert(key.clone(), (done.clone(), parts.clone()));
        }
        ui.add_space(TIGHT);
        ui.horizontal(|ui| {
            let dirty = self.pj.contract_drafts.contains_key(&key) || c.is_none();
            let s = primary(ui, dirty && !self.pj.busy.contains(&pid), "Save");
            self.probe_scroll(&format!("contract:{}:save", i), &s, Align::Center);
            if s.clicked() {
                let (p2, n2, d2) = (pid.clone(), name.clone(), done.clone());
                let pv: Vec<String> = parts.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                self.pj.busy.insert(pid.clone());
                self.pj.contract_sent = Some((key.clone(), (done.clone(), parts.clone())));
                self.op(Op::Proj(POp::Board { pid: pid.clone(), what: "contract" }), move |be| be.project_contract_set(&p2, &n2, &d2, &pv));
            }
            if button(ui, true, "Fill in the usual").on_hover_text("What is usual for this kind of role. One that writes code: it was really built, nothing is commented out, everything is connected").clicked() {
                self.pj.contract_drafts.insert(key.clone(), (str_of(&def, "done").to_string(), parts_of(&def)));
            }
            if self.pj.contract_drafts.contains_key(&key) && button(ui, true, "Undo").clicked() {
                self.pj.contract_drafts.remove(&key);
            }
        });
        ui.add_space(PAD);
    }
}
/// what came of an open role
enum Did {
    Nothing,
    Changed,
    Gone,
}
