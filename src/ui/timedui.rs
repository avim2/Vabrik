// The Schedules page (timed.rs): what is planned, when it comes next, how the last runs went, and a form for a new one. And the card in a
// chat for what its model planned, with Undo.
use super::convo::{Action, Rc};
use super::uitest::probe;
use super::{theme::*, App, Op};
use crate::timed::WEEK;
use crate::util::*;
use crate::when;
use eframe::egui::{self, Align, Label, Layout, RichText, TextEdit, Ui};
use serde_json::{json, Value};

/// a new task, or a change to one
#[derive(Default, Clone)]
struct Form {
    id: Option<String>,
    when: String,
    task: String,
    name: String,
    /// where it goes: the choices, and which one is taken
    to: Vec<(String, Value)>,
    pick: usize,
    role: Option<String>,
    missed: bool,
    week: bool,
    /// Save was pressed, and the answer is on its way
    saving: bool,
}
#[derive(Default)]
pub struct TimedUi {
    pub open: bool,
    page: Option<Value>,
    pub due: bool,
    form: Option<Form>,
    /// the one whose runs are shown
    show: Option<String>,
    sure: Option<String>,
    error: String,
    /// what is planned in the project in sight, for its Work page
    here: Option<Value>,
    here_at: f64,
    /// when it was read, so that "in a moment" does not stand there for hours
    at: f64,
}

/// what a model of this chat planned: (number, time, name)
pub fn planned(ui: &mut Ui, rc: &mut Rc, tool: &str, (id, time, name): (String, String, String)) {
    let key = egui::Id::new(("planned-undone", tool));
    let gone = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8)).show(ui, |ui| {
        ui.set_width((ui.available_width()).min(560.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !gone {
                quiet(ui, |ui| {
                    let b = button(ui, true, "Undo");
                    probe(&format!("planned:undo:{}", id), &b);
                    if b.clicked() {
                        ui.data_mut(|d| d.insert_temp(key, true));
                        rc.actions.push(Action::Unplan { id: id.clone() });
                    }
                    let b = button(ui, true, "Show schedules");
                    probe("planned:show", &b);
                    if b.clicked() {
                        rc.actions.push(Action::Plans);
                    }
                });
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = HAIR;
                let t = if gone { "Taken back, no longer planned".to_string() } else { time };
                ui.label(RichText::new(t).font(sans(12.5)).color(MUTED()));
                ui.add(Label::new(RichText::new(name).font(bold(14.0)).color(if gone { MUTED() } else { TEXT() })).wrap());
            });
        });
    });
    probe(&format!("planned:{}", id), &r.response);
    ui.add_space(TIGHT);
}
/// above a message that the clock sent: which time it was
pub fn by_the_clock(ui: &mut Ui, time: &str) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let r = ui.add(Label::new(RichText::new(time).font(sans(12.0)).color(MUTED())).truncate());
        probe("bytheclock", &r);
        icon(ui, ic::CLOCK, 12.0, MUTED());
    });
}
/// how a run went, in a word, with its colour
fn how(r: &Value) -> (&'static str, egui::Color32) {
    match str_of(r, "how") {
        "done" => ("Done", OK()),
        "failed" => ("Failed", BAD()),
        "stopped" => ("Stopped", MUTED()),
        _ => ("Left out", MUTED()),
    }
}

impl App {
    pub(super) fn timed_open(&mut self) {
        // (it stands where the Updates page and its kin stand)
        self.updates_open();
        self.timed = TimedUi { open: true, due: true, ..Default::default() };
    }
    pub(super) fn on_timed(&mut self, r: Result<Value, String>) {
        match r {
            Ok(v) if v["of"].is_string() => self.timed.here = Some(v),
            Ok(v) if v["list"].is_array() => self.timed.page = Some(v),
            Ok(v) => {
                self.timed.error.clear();
                self.timed.due = true;
                // (not a form that was opened since)
                if v["shut"] == json!(true) {
                    self.timed.form.take_if(|f| f.saving);
                }
            }
            Err(e) => {
                (self.timed.error, self.timed.due) = (e, true);
                if let Some(f) = &mut self.timed.form {
                    f.saving = false;
                }
            }
        }
    }
    fn timed_do(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<(), String> + Send + 'static) {
        self.op(Op::Timed, move |be| f(be).map(|_| json!({})));
    }
    /// an empty form; `at`: the chat or project it was opened from stands first among the places
    pub(super) fn timed_form(&mut self) {
        let mut to = vec![];
        let row = self.cur_row().filter(|r| r["research"] != json!(true) && r["kind"] != json!("chain")).cloned();
        let pid = self.aim().or_else(|| row.as_ref().and_then(|r| r["project"].as_str().map(String::from)));
        match (&pid, &row) {
            (Some(p), r) => to.push(("This project".to_string(), json!({"pid": p, "role": null, "sid": r.as_ref().map(|r| r["id"].clone())}))),
            (None, Some(r)) => to.push(("This chat".to_string(), json!({"chat": r["id"]}))),
            _ => {}
        }
        to.push(("A new chat each time".to_string(), Value::Null));
        self.timed.form = Some(Form { to, missed: true, week: true, ..Default::default() });
        self.timed.error.clear();
    }
    fn timed_change(&mut self, x: &Value) {
        self.timed.form = Some(Form {
            id: Some(str_of(x, "id").into()),
            when: String::new(),
            task: str_of(x, "task").into(),
            name: str_of(x, "name").into(),
            missed: x["missed"] == json!(true),
            week: x["week"].is_number(),
            ..Default::default()
        });
        self.timed.error.clear();
    }
    /// on a project's Work page: what is planned here, and a way to plan more
    pub(super) fn timed_here(&mut self, ui: &mut Ui, pid: &str) {
        let now = ui.input(|i| i.time);
        let mine = self.timed.here.as_ref().is_some_and(|v| str_of(v, "of") == pid);
        if !mine || now - self.timed.here_at > 10.0 {
            if now - self.timed.here_at > 0.5 {
                self.timed.here_at = now;
                let p = pid.to_string();
                self.op(Op::Timed, move |be| {
                    let mut v = be.timed_view(Some(&p));
                    v["of"] = json!(p);
                    Ok(v)
                });
            }
            if !mine {
                return;
            }
        }
        let list: Vec<Value> = self.timed.here.as_ref().and_then(|v| v["list"].as_array()).into_iter().flatten().filter(|x| x["on"] == json!(true) || x["running"].is_object()).cloned().collect();
        let r = ui.horizontal(|ui| {
            icon(ui, ic::CLOCK, 14.0, MUTED());
            let t = match (list.len(), list.first().and_then(|x| x["soon"].as_str())) {
                (0, _) => "No schedules in this project".to_string(),
                (n, s) => format!("{}{}", if n == 1 { "1 schedule".into() } else { format!("{} schedules", n) }, s.map(|s| format!(", next {}", s)).unwrap_or_default()),
            };
            muted(ui, t, 13.0);
            quiet(ui, |ui| {
                if !list.is_empty() {
                    let b = button(ui, true, "Show schedules");
                    probe("timed:here", &b);
                    if b.clicked() {
                        self.timed_open();
                    }
                }
                let b = button(ui, true, "Plan a task").on_hover_text("Have the architect or a role do something later, once or regularly");
                probe("timed:plan", &b);
                if b.clicked() {
                    self.timed_open();
                    self.timed_form();
                }
            });
        });
        probe("timed:line", &r.response);
        ui.add_space(GAP);
    }
    pub(super) fn timed_page(&mut self, ui: &mut Ui) {
        let now = ui.input(|i| i.time);
        if std::mem::take(&mut self.timed.due) || now - self.timed.at > 20.0 {
            self.timed.at = now;
            self.op(Op::Timed, |be| Ok(be.timed_view(None)));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(20));
        ui.add_space(GAP);
        intro(ui, "Have work done later, once or again and again.", "At its time, Vabrik sends the task as a message, and the model does it with the permissions its chat or project has then. If something needs your yes, it waits under For you. Vabrik must be open on this PC.");
        ui.add_space(PAD);
        if !self.timed.error.is_empty() {
            let e = self.timed.error.clone();
            let r = ui.add(Label::new(RichText::new(e).font(sans(13.0)).color(BAD())).wrap());
            probe("timed:error", &r);
            ui.add_space(TIGHT);
        }
        if self.timed.form.is_some() {
            return self.timed_edit(ui);
        }
        let Some(v) = self.timed.page.clone() else {
            muted(ui, "One moment", 13.0);
            return;
        };
        let list = v["list"].as_array().cloned().unwrap_or_default();
        let paused = v["paused"] == json!(true);
        ui.horizontal(|ui| {
            let b = primary(ui, true, "New task");
            probe("timed:new", &b);
            if b.clicked() {
                self.timed_form();
            }
            if !list.is_empty() {
                let b = button(ui, true, if paused { "Start all again" } else { "Pause all" });
                probe("timed:pause", &b);
                if b.clicked() {
                    self.timed_do(move |be| { be.timed_pause(!paused); Ok(()) });
                }
            }
        });
        ui.add_space(PAD);
        if paused {
            let r = ui.scope(|ui| notice(ui, "warn", None, "Everything here is paused. Nothing starts by itself until you press Start all again.", &[])).response;
            probe("timed:paused", &r);
            ui.add_space(GAP);
        }
        if list.is_empty() {
            muted(ui, "Nothing is planned. You can also ask in a chat (\"every Monday at 9, sum up what changed here\"), or type /schedule every weekday at 9: and the task.", 13.5);
        }
        for x in &list {
            self.timed_row(ui, x);
            ui.add_space(GAP);
        }
    }
    fn timed_row(&mut self, ui: &mut Ui, x: &Value) {
        let id = str_of(x, "id").to_string();
        let (on, busy) = (x["on"] == json!(true), x["running"].is_object());
        let open = self.timed.show.as_deref() == Some(&id);
        let f = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8));
        let r = f.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let name = str_of(x, "name");
                    let s = switch(ui, true, on, &format!("{} is on", name)).on_hover_text(if on { "Off: it stays in the list and does not start" } else { "On: it starts at its times again" });
                    probe(&format!("timed:on:{}", id), &s);
                    if s.clicked() {
                        let i = id.clone();
                        self.timed_do(move |be| be.timed_set(&i, &json!({"on": !on})));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(name).font(bold(14.5)).color(TEXT())).truncate());
                    });
                });
            });
            let when = match (busy, x["soon"].as_str()) {
                (true, _) => format!("{}. At work now", str_of(x, "say")),
                (_, Some(s)) if str_of(x, "say").starts_with("Once") => { let _ = s; str_of(x, "say").to_string() }
                (_, Some(s)) => format!("{}, next {}", str_of(x, "say"), s),
                _ => str_of(x, "say").to_string(),
            };
            ui.add(Label::new(RichText::new(when).font(sans(13.0)).color(TEXT())).wrap());
            let by = if x["by"] == json!("owner") { String::new() } else { format!(". Planned by {}", str_of(x, "by")) };
            muted(ui, format!("{}{}", str_of(x, "place"), by), 12.5);
            if let Some(w) = x["why"].as_str() {
                ui.add(Label::new(RichText::new(w).font(sans(12.5)).color(WARN())).wrap());
            }
            if let Some(l) = x["runs"].as_array().and_then(|l| l.last()).filter(|_| !open) {
                let (w, c) = how(l);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = TIGHT;
                    ui.label(RichText::new(format!("Last run {}:", str_of(l, "was"))).font(sans(12.5)).color(MUTED()));
                    ui.add(Label::new(RichText::new(if str_of(l, "why").is_empty() { w.to_string() } else { format!("{}. {}", w, str_of(l, "why")) }).font(sans(12.5)).color(c)).truncate());
                });
            }
            if open {
                ui.add_space(TIGHT);
                ui.add(Label::new(RichText::new(str_of(x, "task")).font(sans(13.5)).color(PRE_TEXT())).wrap());
                ui.add_space(TIGHT);
                for (n, r) in x["runs"].as_array().into_iter().flatten().rev().enumerate() {
                    let (w, c) = how(r);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(w).font(sans(12.5)).color(c));
                        ui.label(RichText::new(str_of(r, "was")).font(sans(12.5)).color(MUTED()));
                        if let Some(s) = r["sid"].as_str().filter(|s| self.sessions.iter().any(|x| str_of(x, "id") == *s)) {
                            let b = quiet(ui, |ui| button(ui, true, "Open chat"));
                            probe(&format!("timed:open:{}:{}", id, n), &b);
                            if b.clicked() {
                                self.pj.upd.open = false;
                                self.timed.open = false;
                                self.select(s);
                            }
                        }
                        if !str_of(r, "why").is_empty() {
                            ui.add(Label::new(RichText::new(str_of(r, "why")).font(sans(12.5)).color(MUTED())).truncate());
                        }
                    });
                }
            }
            ui.horizontal(|ui| {
                quiet(ui, |ui| {
                    let b = button(ui, true, if open { "Show less" } else { "Task and runs" });
                    probe(&format!("timed:show:{}", id), &b);
                    if b.clicked() {
                        self.timed.show = (!open).then(|| id.clone());
                    }
                    let b = button(ui, !busy, "Run now");
                    probe(&format!("timed:run:{}", id), &b);
                    if b.clicked() {
                        let i = id.clone();
                        self.timed_do(move |be| be.timed_run(&i));
                    }
                    let b = button(ui, true, "Edit");
                    probe(&format!("timed:edit:{}", id), &b);
                    if b.clicked() {
                        self.timed_change(x);
                    }
                    let sure = self.timed.sure.as_deref() == Some(&id);
                    let b = if sure { danger(ui, true, "Delete for good") } else { button(ui, true, "Delete") };
                    probe(&format!("timed:drop:{}", id), &b);
                    if b.clicked() {
                        self.timed.sure = if sure { None } else { Some(id.clone()) };
                        if sure {
                            let i = id.clone();
                            self.timed_do(move |be| be.timed_drop(&i));
                        }
                    }
                });
            });
        });
        probe(&format!("timed:{}", id), &r.response);
    }
    fn timed_edit(&mut self, ui: &mut Ui) {
        let Some(mut f) = self.timed.form.clone() else { return };
        let old = f.id.as_ref().and_then(|id| self.timed.page.as_ref()?["list"].as_array()?.iter().find(|x| str_of(x, "id") == id).cloned());
        heading(ui, if f.id.is_some() { "Change this task" } else { "New task" });
        ui.add_space(TIGHT);
        let label = |ui: &mut Ui, t: &str| { ui.label(RichText::new(t).font(sans(13.0)).color(MUTED())); };
        label(ui, "What is to be done");
        let r = ui.add(TextEdit::multiline(&mut f.task).desired_rows(3).desired_width(f32::INFINITY).font(sans(13.5)).char_limit(4000).hint_text("Look through the bugs that came in since yesterday and write me the three that matter most"));
        probe("timed:task", &r);
        ui.add_space(GAP);
        label(ui, "When");
        let hint = old.as_ref().map(|x| str_of(x, "say").to_string()).unwrap_or("every weekday at 9".into());
        let r = ui.add(TextEdit::singleline(&mut f.when).desired_width(320.0).font(sans(13.5)).char_limit(80).hint_text(hint));
        probe("timed:when", &r);
        ui.horizontal_wrapped(|ui| {
            quiet(ui, |ui| {
                for (i, t) in when::EXAMPLES.into_iter().enumerate() {
                    let b = button(ui, true, &format!("{}{}", t[..1].to_uppercase(), &t[1..]));
                    probe(&format!("timed:eg:{}", i), &b);
                    if b.clicked() {
                        f.when = t.into();
                    }
                }
            });
        });
        // what was understood stands there before it counts
        let now = now_ms();
        let read = if f.when.trim().is_empty() { None } else { Some(when::read(&f.when, now)) };
        match &read {
            Some(Ok(w)) => {
                let next = w.next(now, None).filter(|_| w.again()).map(|t| format!(", first {}", when::near(t, now))).unwrap_or_default();
                let r = ui.label(RichText::new(format!("{}{}", w.say(now), next)).font(sans(13.5)).color(OK()));
                probe("timed:read", &r);
            }
            Some(Err(e)) => {
                let r = ui.add(Label::new(RichText::new(e).font(sans(13.0)).color(WARN())).wrap());
                probe("timed:unread", &r);
            }
            None if old.is_some() => { muted(ui, format!("Now: {}. Leave it empty to keep that.", hint_low(old.as_ref())), 13.0); }
            None => { muted(ui, "Write it in words, or press one of these and change it.", 13.0); }
        }
        ui.add_space(GAP);
        if f.id.is_none() {
            label(ui, "Where");
            ui.horizontal_wrapped(|ui| {
                seg(ui, |ui| {
                    for (i, (t, _)) in f.to.clone().iter().enumerate() {
                        let b = seg_btn(ui, f.pick == i, t, None);
                        probe(&format!("timed:to:{}", i), &b);
                        if b.clicked() {
                            f.pick = i;
                        }
                    }
                })
            });
            let to = f.to.get(f.pick).map(|t| t.1.clone()).unwrap_or_default();
            if let Some(p) = to["pid"].as_str() {
                let roles: Vec<String> = self.pj.projects.iter().find(|x| str_of(x, "id") == p).and_then(|x| x["roster"].as_array()).into_iter().flatten().map(|r| str_of(r, "name").to_string()).collect();
                if !roles.is_empty() {
                    ui.add_space(TIGHT);
                    label(ui, "Who does it");
                    ui.horizontal_wrapped(|ui| {
                        for (i, n) in std::iter::once(None).chain(roles.into_iter().map(Some)).enumerate() {
                            let b = toggle(ui, f.role == n, n.as_deref().unwrap_or("The architect decides"));
                            probe(&format!("timed:role:{}", i), &b);
                            if b.clicked() {
                                f.role = n;
                            }
                        }
                    });
                }
            } else if to.is_null() {
                muted(ui, "It gets the model, folder and permissions that a new chat has now.", 13.0);
            }
            ui.add_space(GAP);
        }
        tick(ui, true, &mut f.missed, "If the PC was off at that time, do it when Vabrik is open again");
        tick(ui, true, &mut f.week, &format!("Leave it out when {}% of the week's limit of a subscription is used", WEEK));
        ui.add_space(GAP);
        let ready = !f.saving && !f.task.trim().is_empty() && (matches!(read, Some(Ok(_))) || read.is_none() && f.id.is_some());
        let (mut save, mut leave) = (false, false);
        ui.horizontal(|ui| {
            let b = primary(ui, ready, "Save");
            probe("timed:save", &b);
            save = b.clicked();
            let b = button(ui, true, "Cancel");
            probe("timed:cancel", &b);
            leave = b.clicked();
        });
        if save {
            f.saving = true;
            let g = f.clone();
            self.op(Op::Timed, move |be| {
                let week = if g.week { json!(WEEK) } else { Value::Null };
                match &g.id {
                    Some(id) => {
                        let mut p = json!({"task": g.task, "name": g.name, "missed": g.missed, "week": week});
                        if !g.when.trim().is_empty() {
                            p["when"] = json!(g.when);
                        }
                        be.timed_set(id, &p)?;
                    }
                    None => {
                        let mut to = g.to.get(g.pick).map(|t| t.1.clone()).unwrap_or_default();
                        if to.is_null() {
                            to = be.timed_fresh(None)?;
                        } else if to["pid"].is_string() {
                            to["role"] = json!(g.role);
                        }
                        be.timed_add("owner", to, &when::read(&g.when, now_ms())?, &g.task, &g.name, g.missed, week.as_u64())?;
                    }
                }
                Ok(json!({"shut": true}))
            });
        }
        self.timed.form = if leave { None } else { Some(f) };
        if leave {
            self.timed.error.clear();
        }
    }
}
fn hint_low(x: Option<&Value>) -> String {
    let t = x.map(|x| str_of(x, "say")).unwrap_or("");
    t.chars().next().map(|c| c.to_lowercase().chain(t.chars().skip(1)).collect()).unwrap_or_default()
}
