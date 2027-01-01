// The Hooks page (hooks.rs): the owner's commands that run by themselves, how each went last, a form for a new one, and those that lie in
// the folder in sight for Claude Code.
use super::uitest::probe;
use super::{theme::*, App, Op};
use crate::hooks::{example, moment, tells, MOMENTS, SECS};
use crate::util::*;
use eframe::egui::{self, Align, Label, Layout, RichText, TextEdit, Ui};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Clone)]
struct Form {
    id: Option<String>,
    when: &'static str,
    cmd: String,
    secs: String,
    tell: bool,
    /// where it runs: the choices, and which one is taken
    to: Vec<(String, Value)>,
    pick: usize,
    /// Save was pressed, and the answer is on its way
    saving: bool,
}
#[derive(Default)]
pub struct HooksUi {
    pub open: bool,
    page: Option<Value>,
    pub due: bool,
    form: Option<Form>,
    /// the one whose output is shown
    show: Option<String>,
    sure: Option<String>,
    /// the one that is tried now
    busy: Option<String>,
    error: String,
    /// the folder of the chat or project it was opened from
    dir: Option<PathBuf>,
    pid: Option<String>,
}

impl App {
    pub(super) fn hooks_open(&mut self) {
        let row = self.cur_row().filter(|r| r["research"] != json!(true)).cloned();
        let pid = self.aim().or_else(|| row.as_ref().and_then(|r| r["project"].as_str().map(String::from)));
        let dir = match &pid {
            Some(p) => self.pj.projects.iter().find(|x| str_of(x, "id") == p).map(|x| str_of(x, "folder").to_string()),
            None => row.as_ref().map(|r| str_of(r, "cwd").to_string()),
        };
        // (it stands where the Updates page and its kin stand)
        self.updates_open();
        self.hooks = HooksUi { open: true, due: true, dir: dir.filter(|d| !d.is_empty()).map(PathBuf::from), pid, ..Default::default() };
    }
    pub(super) fn on_hooks(&mut self, r: Result<Value, String>) {
        match r {
            Ok(v) if v["list"].is_array() => self.hooks.page = Some(v),
            Ok(v) => {
                self.hooks.error.clear();
                self.hooks.due = true;
                if let Some(id) = v["tried"].as_str() {
                    (self.hooks.busy, self.hooks.show) = (None, Some(id.into()));
                }
                // (not a form that was opened since)
                if v["shut"] == json!(true) {
                    self.hooks.form.take_if(|f| f.saving);
                }
            }
            Err(e) => {
                (self.hooks.error, self.hooks.due, self.hooks.busy) = (e, true, None);
                if let Some(f) = &mut self.hooks.form {
                    f.saving = false;
                }
            }
        }
    }
    fn hooks_do(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<(), String> + Send + 'static) {
        self.op(Op::Hooks, move |be| f(be).map(|_| json!({})));
    }
    fn hooks_places(&self) -> Vec<(String, Value)> {
        let mut to = vec![("Everywhere".to_string(), Value::Null)];
        match (&self.hooks.pid, &self.hooks.dir) {
            (Some(p), _) => to.push(("This project".into(), json!({"pid": p}))),
            (_, Some(d)) => to.push((format!("The folder {}", d.file_name().map_or(d.to_string_lossy(), |n| n.to_string_lossy())), json!({"dir": d.to_string_lossy()}))),
            _ => {}
        }
        to
    }
    pub(super) fn hooks_form(&mut self) {
        let to = self.hooks_places();
        self.hooks.form = Some(Form { id: None, when: "files", cmd: String::new(), secs: SECS.to_string(), tell: false, pick: to.len() - 1, to, saving: false });
        self.hooks.error.clear();
    }
    pub(super) fn hooks_page(&mut self, ui: &mut Ui) {
        if std::mem::take(&mut self.hooks.due) {
            let d = self.hooks.dir.clone();
            self.op(Op::Hooks, move |be| Ok(be.hooks_view(d.as_deref())));
        }
        ui.add_space(GAP);
        intro(ui, "Have your own commands run by themselves.", "Such as a formatter after an answer that changed files, your tests after each answer, or a check before a commit. A hook runs as you, without asking, like a command you type after an exclamation mark. It also runs what a model wrote in that folder, for example its tests. Only you can add one, here or in a terminal on this PC.");
        ui.add_space(PAD);
        if !self.hooks.error.is_empty() {
            let e = self.hooks.error.clone();
            let r = ui.add(Label::new(RichText::new(e).font(sans(13.0)).color(BAD())).wrap());
            probe("hooks:error", &r);
            ui.add_space(TIGHT);
        }
        if self.hooks.form.is_some() {
            return self.hooks_edit(ui);
        }
        let Some(v) = self.hooks.page.clone() else {
            muted(ui, "One moment", 13.0);
            return;
        };
        let b = primary(ui, true, "New hook");
        probe("hooks:new", &b);
        if b.clicked() {
            self.hooks_form();
        }
        ui.add_space(PAD);
        let list = v["list"].as_array().cloned().unwrap_or_default();
        if list.is_empty() {
            muted(ui, "There is none yet.", 13.5);
        }
        for h in &list {
            self.hooks_row(ui, h);
            ui.add_space(GAP);
        }
        let found = v["found"].as_array().cloned().unwrap_or_default();
        if !found.is_empty() {
            ui.add_space(GAP);
            heading(ui, "Hooks for Claude Code in this folder");
            muted(ui, format!("They are written in {}. None of them runs here before you press \"Use this one\". When its text changes, it is switched off again.", str_of(&v, "dir")), 13.0);
            ui.add_space(TIGHT);
            for (n, c) in found.iter().enumerate() {
                self.hooks_found(ui, n, c);
                ui.add_space(GAP);
            }
        }
    }
    fn hooks_row(&mut self, ui: &mut Ui, h: &Value) {
        let id = str_of(h, "id").to_string();
        let (on, open, busy) = (h["on"] == json!(true), self.hooks.show.as_deref() == Some(&id), self.hooks.busy.as_deref() == Some(&id));
        let f = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8));
        let r = f.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let s = switch(ui, true, on, &format!("{} is on", str_of(h, "cmd"))).on_hover_text(if on { "Off: it stays in the list and does not run" } else { "On: it runs by itself again" });
                    probe(&format!("hooks:on:{}", id), &s);
                    if s.clicked() {
                        let i = id.clone();
                        self.hooks_do(move |be| be.hook_set(&i, &json!({"on": !on})));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(str_of(h, "name")).font(bold(14.5)).color(TEXT())).truncate());
                    });
                });
            });
            ui.add(Label::new(RichText::new(str_of(h, "cmd")).font(mono(12.5)).color(PRE_TEXT())).wrap());
            let more = if h["tell"] == json!(true) { ". The model fixes what it finds" } else { "" };
            ui.add(Label::new(RichText::new(format!("{}{}", str_of(h, "place"), more)).font(sans(12.5)).color(MUTED())).truncate());
            if let Some(w) = h["why"].as_str() {
                ui.add(Label::new(RichText::new(w).font(sans(12.5)).color(WARN())).wrap());
            }
            if let Some(was) = h["last"]["was"].as_str() {
                let ok = h["last"]["ok"] == json!(true);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = TIGHT;
                    ui.label(RichText::new(format!("Last run {}:", was)).font(sans(12.5)).color(MUTED()));
                    ui.label(RichText::new(if ok { "Worked" } else { "Failed" }).font(sans(12.5)).color(if ok { OK() } else { BAD() }));
                    ui.label(RichText::new(format!("{:.1} s", h["last"]["ms"].as_u64().unwrap_or(0) as f64 / 1000.0)).font(sans(12.5)).color(MUTED()));
                });
                if open {
                    let t = str_of(&h["last"], "out");
                    let r = code_block(ui, if t.is_empty() { "It printed nothing." } else { t }, 260.0, &[]);
                    let _ = r;
                }
            }
            ui.horizontal(|ui| {
                quiet(ui, |ui| {
                    let b = button(ui, !busy, if busy { "Running" } else { "Run now" });
                    probe(&format!("hooks:run:{}", id), &b);
                    if b.clicked() {
                        self.hooks.busy = Some(id.clone());
                        let (i, d) = (id.clone(), self.hooks.dir.clone());
                        self.op(Op::Hooks, move |be| be.hook_try(&i, d.as_deref()).map(|_| json!({"tried": i})));
                    }
                    if h["last"]["at"].is_number() {
                        let b = button(ui, true, if open { "Hide output" } else { "Show output" });
                        probe(&format!("hooks:show:{}", id), &b);
                        if b.clicked() {
                            self.hooks.show = (!open).then(|| id.clone());
                        }
                    }
                    let b = button(ui, true, "Edit");
                    probe(&format!("hooks:edit:{}", id), &b);
                    if b.clicked() {
                        self.hooks.form = Some(Form { id: Some(id.clone()), when: moment(str_of(h, "when")).map_or("files", |m| m.0), cmd: str_of(h, "cmd").into(), secs: h["secs"].as_u64().unwrap_or(SECS).to_string(), tell: h["tell"] == json!(true), to: vec![(str_of(h, "place").into(), Value::Null)], pick: 0, saving: false });
                        self.hooks.error.clear();
                    }
                    let sure = self.hooks.sure.as_deref() == Some(&id);
                    let b = if sure { danger(ui, true, "Delete for good") } else { button(ui, true, "Delete") };
                    probe(&format!("hooks:drop:{}", id), &b);
                    if b.clicked() {
                        self.hooks.sure = if sure { None } else { Some(id.clone()) };
                        if sure {
                            let i = id.clone();
                            self.hooks_do(move |be| be.hook_drop(&i));
                        }
                    }
                });
            });
        });
        probe(&format!("hooks:{}", id), &r.response);
    }
    /// one of Claude Code's in the folder
    fn hooks_found(&mut self, ui: &mut Ui, n: usize, c: &Value) {
        let when = c["when"].as_str().and_then(moment);
        let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if c["used"] == json!(true) {
                    muted(ui, "In use", 13.0);
                } else if when.is_some() {
                    let b = button(ui, true, "Use this one");
                    probe(&format!("hooks:take:{}", n), &b);
                    if let (true, Some(d)) = (b.clicked(), self.hooks.dir.clone()) {
                        let k = str_of(c, "key").to_string();
                        self.hooks_do(move |be| be.hook_take(&d, &k).map(|_| ()));
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.add(Label::new(RichText::new(str_of(c, "cmd")).font(mono(12.5)).color(PRE_TEXT())).wrap());
                    let m = str_of(c, "matcher");
                    let t = match when {
                        Some(w) => format!("{}{}. Here: {}", str_of(c, "event"), if m.is_empty() { String::new() } else { format!(" ({})", m) }, w.1),
                        None => format!("{}{}. Vabrik has no such moment", str_of(c, "event"), if m.is_empty() { String::new() } else { format!(" ({})", m) }),
                    };
                    ui.add(Label::new(RichText::new(t).font(sans(12.5)).color(MUTED())).wrap());
                });
            });
        });
        probe(&format!("hooks:found:{}", n), &r.response);
    }
    fn hooks_edit(&mut self, ui: &mut Ui) {
        let Some(mut f) = self.hooks.form.clone() else { return };
        heading(ui, if f.id.is_some() { "Edit this hook" } else { "New hook" });
        ui.add_space(TIGHT);
        let label = |ui: &mut Ui, t: &str| { ui.label(RichText::new(t).font(sans(13.0)).color(MUTED())); };
        label(ui, "When it runs");
        ui.horizontal_wrapped(|ui| {
            for m in MOMENTS.iter() {
                let b = toggle(ui, f.when == m.0, m.1);
                probe(&format!("hooks:when:{}", m.0), &b);
                if b.clicked() {
                    f.when = m.0;
                }
            }
        });
        muted(ui, moment(f.when).map_or("", |m| m.2), 13.0);
        ui.add_space(GAP);
        label(ui, "Command");
        let r = ui.add(TextEdit::multiline(&mut f.cmd).desired_rows(2).desired_width(f32::INFINITY).font(mono(13.0)).char_limit(2000).hint_text(example(f.when)));
        probe("hooks:cmd", &r);
        ui.add_space(GAP);
        if f.id.is_none() {
            label(ui, "Where it runs");
            ui.horizontal_wrapped(|ui| {
                seg(ui, |ui| {
                    for (i, (t, _)) in f.to.clone().iter().enumerate() {
                        let b = seg_btn(ui, f.pick == i, t, None);
                        probe(&format!("hooks:to:{}", i), &b);
                        if b.clicked() {
                            f.pick = i;
                        }
                    }
                })
            });
            if f.to.get(f.pick).is_some_and(|t| t.1.is_null()) {
                muted(ui, "In every chat and project, except in folders that stay on this PC. Those need a hook of their own.", 13.0);
            }
            ui.add_space(GAP);
        }
        ui.horizontal(|ui| {
            label(ui, "Stop it after");
            let r = ui.add(TextEdit::singleline(&mut f.secs).desired_width(48.0).font(sans(13.5)).char_limit(3));
            probe("hooks:secs", &r);
            label(ui, "seconds");
        });
        if tells(f.when) {
            tick(ui, true, &mut f.tell, "If it fails, send what it printed to the model, so that it fixes it (at most 3 times in a row)");
        }
        ui.add_space(GAP);
        let secs = f.secs.trim().parse::<u64>().ok().filter(|n| (1..=600).contains(n));
        if secs.is_none() {
            muted(ui, "Write a number of seconds from 1 to 600.", 13.0);
        }
        let (mut save, mut leave) = (false, false);
        ui.horizontal(|ui| {
            let b = primary(ui, secs.is_some() && !f.cmd.trim().is_empty() && !f.saving, "Save");
            probe("hooks:save", &b);
            save = b.clicked();
            let b = button(ui, true, "Cancel");
            probe("hooks:cancel", &b);
            leave = b.clicked();
        });
        if let (true, Some(secs)) = (save, secs) {
            f.saving = true;
            let g = f.clone();
            self.op(Op::Hooks, move |be| {
                match &g.id {
                    Some(id) => be.hook_set(id, &json!({"cmd": g.cmd, "when": g.when, "secs": secs, "tell": g.tell}))?,
                    None => drop(be.hook_add(g.when, &g.cmd, g.to.get(g.pick).map(|t| t.1.clone()).unwrap_or_default(), secs, g.tell)?),
                }
                Ok(json!({"shut": true}))
            });
        }
        self.hooks.form = if leave { None } else { Some(f) };
        if leave {
            self.hooks.error.clear();
        }
    }
    #[cfg(test)]
    pub(super) fn hooks_filled(&mut self) -> bool {
        self.hooks_form();
        let f = self.hooks.form.as_mut().unwrap();
        f.cmd = "made-up".into();
        std::mem::take(&mut f.saving)
    }
    #[cfg(test)]
    pub(super) fn hooks_saving(&self) -> Option<bool> {
        self.hooks.form.as_ref().map(|f| f.saving)
    }
    /// for the look at every page (cleantest.rs): the form, or a list with long names
    pub(super) fn ut_hooks(&mut self, long: &str) {
        let h = |id: &str, on: bool| json!({"id": id, "when": "files", "name": "Files changed", "cmd": long, "place": format!("In D:\\{}", long), "on": on, "tell": true, "why": if on { Value::Null } else { json!(long) }, "last": {"at": 1, "was": "yesterday at 9:00", "ms": 61_000, "ok": on, "out": long}});
        (self.hooks.show, self.hooks.due) = (Some("h1".into()), false);
        self.hooks.page = Some(json!({"list": [h("h1", true), h("h2", false)], "dir": format!("D:\\{}", long), "found": [
            {"key": "a", "cmd": long, "event": "PostToolUse", "matcher": long, "when": "files", "used": false}, {"key": "b", "cmd": "guard", "event": "PreToolUse", "matcher": "", "when": null, "used": false}]}));
    }
}
