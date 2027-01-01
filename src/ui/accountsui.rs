// Several accounts of Claude's in the window (accounts.rs): the list on the Setup page and in Settings, the line above Claude's models in
// the menu, and the choice in the settings of a project and of a role. With one account there is only "Add an account".
use super::pickui::{row, PickOp, Row};
use super::projui::POp;
use super::settingsui::{inset, lines, Lines};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::accounts::{self, List};
use crate::util::str_of;
use eframe::egui::{self, Align, Layout, RichText, TextEdit, Ui};
use serde_json::{json, Value};

#[derive(Default)]
pub struct AccountsUi {
    /// the name of a new one as it is being written, and whether it was sent
    add: Option<(String, bool)>,
    /// (whose, its new name, sent)
    edit: Option<(String, String, bool)>,
    /// "Remove" was pressed once for this one
    sure: Option<String>,
    /// the choice above Claude's models is open
    pub open: bool,
}
impl AccountsUi {
    /// what is written for a new one just now
    pub(super) fn name_now(&self) -> Option<&str> {
        self.add.as_ref().map(|a| a.0.as_str())
    }
}
/// what the button "Sign in" is told for one of several (mod.rs, sign_in_tick)
fn sign_key(acc: &str) -> &'static str {
    crate::models::keep(&format!("claude:{}", acc))
}
/// a line to write a name in, with its button. Some(true): take it, Some(false): leave it
fn name_line(ui: &mut Ui, key: &str, t: &mut String, word: &str) -> Option<bool> {
    let mut r = None;
    ui.horizontal(|ui| {
        let e = ui.add(TextEdit::singleline(t).font(sans(14.0)).char_limit(24).hint_text("A name, such as Work").desired_width(200.0).margin(pad(PAD, GAP)));
        probe(&format!("{}:name", key), &e);
        let ok = !t.trim().is_empty();
        let b = primary(ui, ok, word);
        probe(&format!("{}:ok", key), &b);
        if b.clicked() || ok && e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            r = Some(true);
        }
        let b = button(ui, true, "Cancel");
        probe(&format!("{}:no", key), &b);
        if b.clicked() {
            r = Some(false);
        }
    });
    ui.add_space(GAP);
    r
}
/// a drop-down with every account. `all`: what stands for "none of its own". Some: another choice was made
fn account_combo(ui: &mut Ui, id: &str, now: &Value, all: &str, l: &List) -> Option<Value> {
    let mut k = accounts::word(now);
    let was = k.clone();
    let text = now.as_str().map_or(all.to_string(), |a| l.name(a).to_string());
    let r = combo(id).selected_text(text).width(200.0_f32.min(ui.available_width())).show_ui(ui, |ui| {
        ui.selectable_value(&mut k, "all".into(), all);
        for a in &l.all {
            ui.selectable_value(&mut k, accounts::word(&json!(a.0)), &a.1);
        }
    });
    probe(id, &r.response);
    (k != was).then(|| json!(accounts::from_word(&k)))
}

impl App {
    /// whose account answers the next message: the open chat's, or what is chosen for the new one
    pub(super) fn account_now(&self) -> String {
        if let Some(sid) = self.cur_session() {
            if let Some(a) = self.pick.views.get(&sid).and_then(|v| v["account"]["id"].as_str()) {
                return a.into();
            }
        }
        // (a run in the cloud has its project's)
        let own = self.next().and_then(|n| n.account.clone()).filter(|_| self.cur_session().is_none() && self.cloud_aim().is_none());
        own.unwrap_or_else(|| {
            let p = self.aim().and_then(|p| self.proj(&p));
            accounts::choice(&Value::Null, &Value::Null, p.unwrap_or(&Value::Null), &self.be.accounts().first)
        })
    }
    /// ", Work": beside a model of Claude's that a new chat begins with. The first one goes without saying
    pub(super) fn account_beside(&self) -> String {
        let (l, a) = (self.be.accounts(), self.account_now());
        if l.several() && !a.is_empty() { format!(", {}", l.name(&a)) } else { String::new() }
    }
    fn account_set(&mut self, acc: String) {
        match self.cur_session() {
            Some(sid) => self.op(Op::Pick(PickOp::Set { sid: sid.clone() }), move |be| be.chat_account(&sid, Some(&acc))),
            None => self.next_mut().account = Some(acc),
        }
    }
    /// in the menu, above Claude's own models
    pub(super) fn account_line(&mut self, ui: &mut Ui) {
        let l = self.be.accounts();
        if !l.several() || self.cloud_aim().is_some() {
            return;
        }
        let now = self.account_now();
        let open = self.accs.open;
        ui.add_space(TIGHT);
        let r = row(ui, Row { name: &format!("Account: {}", l.name(&now)), note: if open { "Close" } else { "Change" }, ..Default::default() }, 0.0);
        probe("pick:account:now", &r);
        if r.on_hover_text("Whose Claude account this chat works with").clicked() {
            self.accs.open = !open;
        }
        if !open {
            return;
        }
        for (id, name) in &l.all {
            let state = self.be.account_status(id);
            let plan = self.plan_note(sign_key(id));
            let note = if state["state"] == json!("signed-in") { plan.as_ref().map(|p| p.0.clone()).unwrap_or_default() } else { "signed out".into() };
            let col = if plan.is_some_and(|p| p.1) { BAD() } else { MUTED() };
            let r = row(ui, Row { name, note: &note, note_col: col, on: *id == now, ..Default::default() }, 0.0);
            probe(&format!("pick:account:{}", accounts::word(&json!(id))), &r);
            if r.clicked() {
                self.accs.open = false;
                if *id != now {
                    self.account_set(id.clone());
                }
            }
        }
    }
    /// the sign-in that the menu leads to is the one of the chat's account
    pub(super) fn account_sign(&self, prov: &'static str) -> &'static str {
        if prov == "claude" && self.be.accounts().several() { sign_key(&self.account_now()) } else { prov }
    }

    // ---------------------------------------------------------------- the Setup page, and Settings, Accounts
    /// every account with its state, its plan and its buttons, and below them the switch. Some: "Start a chat" with this one
    pub(super) fn accounts_rows(&mut self, ui: &mut Ui) -> Option<String> {
        let (l, v) = (self.be.accounts(), self.be.accounts_view());
        let mut go = None;
        for a in v["list"].as_array().into_iter().flatten() {
            let (id, name, st) = (str_of(a, "id"), str_of(a, "name"), str_of(a, "state"));
            let w = accounts::word(&json!(id));
            let r = ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    match st {
                        "not-signed-in" | "missing" => sign_in_quiet(ui, sign_key(id)),
                        "signed-in" => {
                            let b = button(ui, true, "Start a chat");
                            probe(&format!("account:{}:chat", w), &b);
                            if b.clicked() {
                                go = Some(id.to_string());
                            }
                        }
                        "error" => {
                            let b = button(ui, !self.pj.claude_checking, "Check again");
                            probe(&format!("account:{}:again", w), &b);
                            if b.clicked() {
                                self.sign_check(crate::models::keep(&accounts::key(id)));
                            }
                        }
                        _ => {}
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new(format!("Claude, {}", name)).font(bold(13.0)).color(TEXT()));
                        let (t, col) = match st {
                            "signed-in" => ("signed in", OK()),
                            "not-signed-in" => ("signed out", MUTED()),
                            "missing" => ("not on this PC yet", MUTED()),
                            "error" => ("sign-in unclear", BAD()),
                            _ => ("looking...", MUTED()),
                        };
                        let t = if a["first"] == json!(true) { format!("{}, used for new chats", t) } else { t.to_string() };
                        ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(col)).truncate());
                    });
                });
            });
            probe(&format!("account:row:{}", w), &r.response);
            if st == "signed-in" {
                self.plan_lines(ui, sign_key(id));
            }
            self.account_buttons(ui, id, name, &w, a["first"] == json!(true));
            ui.add_space(GAP);
        }
        self.account_more(ui);
        inset(ui, |ui, x| {
            if x.switch(ui, "accounts:auto", accounts::SWITCH, &format!("{}\n{}", accounts::SWITCH_SAY, accounts::RISK), true, l.auto) {
                let on = !l.auto;
                self.op(Op::Alert, move |be| be.accounts_auto(on));
            }
            if l.auto {
                for (id, name) in &l.all {
                    let on = l.spare.contains(id);
                    let id2 = id.clone();
                    if x.switch(ui, &format!("accounts:spare:{}", accounts::word(&json!(id))), name, "It may step in where a chat belongs to no project.", true, on) {
                        self.op(Op::Alert, move |be| be.account_spare(None, &id2, !on));
                    }
                }
            }
        });
        if l.auto {
            muted(ui, "A project has its own list, in its Settings.", 12.5);
        }
        ui.add_space(TIGHT);
        go
    }
    fn account_buttons(&mut self, ui: &mut Ui, id: &str, name: &str, w: &str, first: bool) {
        let whose = id.to_string();
        if let Some((_, mut t, sent)) = self.accs.edit.take_if(|e| e.0 == id && !(e.2 && e.1.trim() == name)) {
            match name_line(ui, &format!("account:{}", w), &mut t, "Save") {
                Some(true) => {
                    let (n, id2) = (t.clone(), whose.clone());
                    self.op(Op::Alert, move |be| be.account_rename(&id2, &n));
                    self.accs.edit = Some((whose, t, true));
                }
                Some(false) => {}
                None => self.accs.edit = Some((whose, t, sent)),
            }
            return;
        }
        if self.accs.sure.as_deref() == Some(id) {
            let t = format!("Remove \"{}\"? Its sign-in and what Claude's program kept for it on this PC are deleted. Your chats stay in Vabrik. What used this account asks you to choose another one.", name);
            ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(TEXT())).wrap());
            ui.horizontal(|ui| {
                let b = primary(ui, true, "Remove it");
                probe(&format!("account:{}:gone", w), &b);
                let n = button(ui, true, "Keep it");
                probe(&format!("account:{}:keep", w), &n);
                if b.clicked() {
                    self.op(Op::Alert, move |be| be.account_remove(&whose));
                }
                if b.clicked() || n.clicked() {
                    self.accs.sure = None;
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            quiet(ui, |ui| {
                if !first {
                    let b = button(ui, true, "Use for new chats");
                    probe(&format!("account:{}:first", w), &b);
                    if b.on_hover_text("Chats and projects that have no account of their own use it").clicked() {
                        let id2 = whose.clone();
                        self.op(Op::Alert, move |be| be.account_first(&id2));
                    }
                }
                let b = button(ui, true, "Rename");
                probe(&format!("account:{}:rename", w), &b);
                if b.clicked() {
                    self.accs.edit = Some((whose.clone(), name.to_string(), false));
                }
                let b = button(ui, true, "Remove");
                probe(&format!("account:{}:remove", w), &b);
                if b.clicked() {
                    self.accs.sure = Some(whose.clone());
                }
            });
        });
    }
    /// one more account: its name first, then its own "Sign in"
    pub(super) fn account_more(&mut self, ui: &mut Ui) {
        let l = self.be.accounts();
        if l.broken {
            ui.add(egui::Label::new(RichText::new(accounts::DAMAGED).font(sans(13.0)).color(BAD())).wrap());
            return;
        }
        let same = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some((mut t, sent)) = self.accs.add.take_if(|a| !(a.1 && l.all.iter().any(|x| x.1 == same(&a.0)))) {
            match name_line(ui, "account:add", &mut t, "Add") {
                Some(true) => {
                    let n = t.clone();
                    self.op(Op::Alert, move |be| be.account_add(&n));
                    self.accs.add = Some((t, true));
                }
                Some(false) => {}
                None => self.accs.add = Some((t, sent)),
            }
            return;
        }
        self.accs.add = None;
        ui.horizontal(|ui| {
            quiet(ui, |ui| {
                let b = button(ui, true, "Add an account");
                probe("account:add", &b);
                if b.on_hover_text("Another Claude account of yours, beside this one. Each has its own sign-in").clicked() {
                    self.accs.add = Some(Default::default());
                }
            });
        });
        ui.add_space(GAP);
    }

    // ---------------------------------------------------------------- the settings of a project and of a role
    pub(super) fn projset_account(&mut self, ui: &mut Ui, p: &Value, pid: &str) {
        let l = self.be.accounts();
        if !l.several() || p["boundary"]["mode"] != json!("cloud-ok") {
            return;
        }
        let ticked = |a: &str| p["spare"].as_array().is_some_and(|s| s.iter().any(|x| x == a));
        let busy = self.pj.busy.contains(pid);
        let saved = || Op::Proj(POp::Saved { pid: pid.into(), roles: None });
        lines(ui, |ui, x| {
            let all = format!("Same as everywhere ({})", l.name(&l.first));
            let to = super::teamui::wide(ui, x, "Claude account", "Its chats and its team work with this one, unless they have their own.", 220.0, |ui| account_combo(ui, "projset:account", &p["account"], &all, &l));
            if let Some(v) = to {
                let p2 = pid.to_string();
                self.op(saved(), move |be| be.project_account(&p2, v.as_str()));
            }
            if l.auto {
                for (id, name) in &l.all {
                    let on = ticked(id);
                    let (p2, id2) = (pid.to_string(), id.clone());
                    if x.switch(ui, &format!("projset:spare:{}", accounts::word(&json!(id))), name, "It may go on with this project's work when a plan is used up.", !busy, on) {
                        self.op(saved(), move |be| be.account_spare(Some(&p2), &id2, !on));
                    }
                }
            }
        });
        ui.add_space(GAP);
    }
    /// ... of a role on one of Claude's models. Changed?
    pub(super) fn role_account_line(&self, ui: &mut Ui, x: &mut Lines, i: usize, r: &mut Value) -> bool {
        let l = self.be.accounts();
        if !l.several() || r["model"]["provider"] != json!("claude") {
            return false;
        }
        let to = super::teamui::wide(ui, x, "Claude account", "Whose account this role works with.", 220.0, |ui| account_combo(ui, &format!("role:{}:account", i), &r["account"], "Same as its chat", &l));
        to.map(|v| r["account"] = v).is_some()
    }
}
