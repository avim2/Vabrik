// The Skills part of the Notes page (skills.rs): which there are, whether models find one by themselves, and writing, changing and deleting
// Vabrik's own; and the line in a chat under a skill that its model just saved, with Undo.
use super::convo::{Action, Rc};
use super::uitest::probe;
use super::{theme::*, App, Op};
use crate::util::*;
use eframe::egui::{self, Align, Label, Layout, RichText, TextEdit, Ui};
use serde_json::{json, Value};

#[derive(Clone, Default)]
pub struct Form {
    /// the name it had; None: a new one
    old: Option<String>,
    name: String,
    about: String,
    text: String,
}
#[derive(Default)]
pub struct SkillUi {
    page: Option<Value>,
    pub due: bool,
    form: Option<Form>,
    find: String,
    sure: Option<String>,
    error: String,
}
/// under the tool's step: what was saved
pub fn saved(ui: &mut Ui, rc: &mut Rc, tool: &str, s: crate::skills::Saved) {
    let (key, name) = (undone(tool), s.name.clone());
    let gone = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8)).show(ui, |ui| {
        ui.set_width((ui.available_width()).min(560.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            quiet(ui, |ui| {
                if !gone {
                    let b = button(ui, true, "Undo");
                    probe(&format!("skill:undo:{}", name), &b);
                    if b.clicked() {
                        rc.actions.push(Action::Unskill { s: s.clone(), tool: tool.into() });
                    }
                }
                let b = button(ui, true, "Show skills");
                probe("skill:show", &b);
                if b.clicked() {
                    rc.actions.push(Action::Skills);
                }
            });
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = HAIR;
                ui.label(RichText::new(if gone { "Taken back" } else { "Saved as a skill" }).font(sans(12.5)).color(MUTED()));
                ui.add(Label::new(RichText::new(format!("${}", name)).font(bold(14.0)).color(if gone { MUTED() } else { TEXT() })).wrap());
            });
        });
    });
    probe(&format!("skill:saved:{}", name), &r.response);
    ui.add_space(TIGHT);
}

/// where it is remembered that it was taken back, for as long as the window lives
fn undone(tool: &str) -> egui::Id {
    egui::Id::new(("skill-undone", tool))
}

impl App {
    pub(super) fn unskill(&mut self, s: &crate::skills::Saved, tool: &str) {
        match self.be.skill_undo(s) {
            Ok(()) => _ = self.ctx.data_mut(|d| d.insert_temp(undone(tool), true)),
            Err(e) => self.toast = Some((e, self.now() + 8.0)),
        }
    }
    pub(super) fn on_skills(&mut self, r: Result<Value, String>) {
        let s = &mut self.notes.skills;
        match r {
            Ok(v) if v["list"].is_array() => s.page = Some(v),
            Ok(v) if v["text"].is_string() => s.form = Some(Form { old: Some(str_of(&v, "old").into()), name: str_of(&v, "name").into(), about: str_of(&v, "about").into(), text: str_of(&v, "text").into() }),
            Ok(v) => {
                s.error.clear();
                s.due = true;
                if v["saved"] == json!(true) {
                    s.form = None;
                }
            }
            Err(e) => (s.error, s.due) = (e, true),
        }
    }
    fn skills_do(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<(), String> + Send + 'static) {
        self.op(Op::Skills, move |be| f(be).map(|_| json!({})));
    }
    pub(super) fn notes_skills(&mut self, ui: &mut Ui) {
        if std::mem::take(&mut self.notes.skills.due) {
            let dir = self.notes.dir.clone();
            self.op(Op::Skills, move |be| Ok(be.skills_view(dir.as_deref())));
        }
        if self.notes.skills.form.is_some() {
            return self.skill_form(ui);
        }
        muted(ui, "Saved instructions for one kind of work. In a message, write $ and a skill's name to use it. Models also find the right one by themselves.", 13.0);
        ui.add_space(GAP);
        self.skill_error(ui);
        let b = button(ui, true, "New skill");
        probe("skills:new", &b);
        if b.clicked() {
            self.notes.skills.form = Some(Form::default());
        }
        ui.add_space(GAP);
        let Some(v) = self.notes.skills.page.clone() else {
            muted(ui, "One moment", 13.0);
            return;
        };
        let l = v["list"].as_array().cloned().unwrap_or_default();
        if l.is_empty() {
            muted(ui, "There are none yet. Write one here, or type /skill in a chat to have its model write down how something was done.", 13.0);
            return;
        }
        if l.len() > 12 {
            let r = ui.add(TextEdit::singleline(&mut self.notes.skills.find).desired_width(220.0).font(sans(13.5)).char_limit(60).hint_text("Find a skill"));
            probe("skills:find", &r);
            ui.add_space(TIGHT);
        }
        let q = self.notes.skills.find.to_lowercase();
        let hit = |s: &&Value| q.is_empty() || str_of(s, "name").to_lowercase().contains(&q) || str_of(s, "about").to_lowercase().contains(&q);
        // (those of the folder come from whoever wrote it: one switch for all of them)
        if let Some(f) = v["folder"].as_object() {
            let (path, on) = (f["path"].as_str().unwrap_or("").to_string(), f["on"] == json!(true));
            section(ui, "Skills of this folder", "Skills that came with this folder. Other people may have written them, so models find them by themselves only if you switch that on.");
            ui.add(Label::new(RichText::new(f["name"].as_str().unwrap_or("this folder")).font(sans(13.0)).color(MUTED())).wrap());
            let s = ui.horizontal(|ui| {
                let s = switch(ui, true, on, "Let models find these by themselves");
                ui.label(RichText::new("Let models find these by themselves").font(sans(13.5)).color(TEXT()));
                s
            }).inner;
            probe("skills:folder", &s);
            if s.clicked() {
                self.skills_do(move |be| be.skills_set(&path, true, !on));
            }
            ui.add_space(TIGHT);
            for s in l.iter().filter(|s| s["from"] == json!("this folder")).filter(hit) {
                self.skill_row(ui, s, false);
            }
            ui.add_space(PAD);
            if l.iter().any(|s| s["from"] != json!("this folder")) {
                heading(ui, "For every folder");
                ui.add_space(TIGHT);
            }
        }
        for s in l.iter().filter(|s| s["from"] != json!("this folder")).filter(hit) {
            self.skill_row(ui, s, true);
        }
        ui.add_space(PAD);
    }
    fn skill_error(&mut self, ui: &mut Ui) {
        if !self.notes.skills.error.is_empty() {
            let r = ui.add(Label::new(RichText::new(self.notes.skills.error.clone()).font(sans(13.0)).color(BAD())).wrap());
            probe("skills:error", &r);
            ui.add_space(TIGHT);
        }
    }
    fn skill_row(&mut self, ui: &mut Ui, s: &Value, switched: bool) {
        let (name, dir, own) = (str_of(s, "name").to_string(), str_of(s, "dir").to_string(), s["own"] == json!(true));
        let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if switched {
                        let on = s["on"] == json!(true);
                        let b = switch(ui, true, on, &format!("Models find {} by themselves", name)).on_hover_text(if on { "Off: only you can use it, with $ and its name" } else { "On: models use it by themselves when it fits" });
                        probe(&format!("skills:on:{}", name), &b);
                        if b.clicked() {
                            let d = dir.clone();
                            self.skills_do(move |be| be.skills_set(&d, false, !on));
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let r = ui.add(Label::new(RichText::new(&name).font(bold(14.0)).color(TEXT())).truncate());
                        probe(&format!("skills:name:{}", name), &r);
                    });
                });
            });
            if !str_of(s, "about").is_empty() {
                ui.add(Label::new(RichText::new(str_of(s, "about")).font(sans(13.0)).color(MUTED())).wrap());
            }
            ui.horizontal(|ui| {
                quiet(ui, |ui| {
                    let b = button(ui, true, "Use").on_hover_text("Start a new chat with this skill");
                    probe(&format!("skills:use:{}", name), &b);
                    if b.clicked() {
                        self.start_page();
                        self.words_back(format!("${} ", name), vec![]);
                    }
                    if own {
                        let b = button(ui, true, "Edit");
                        probe(&format!("skills:edit:{}", name), &b);
                        if b.clicked() {
                            let n = name.clone();
                            self.op(Op::Skills, move |be| {
                                let mut v = be.skill_text(&n)?;
                                v["old"] = json!(n);
                                Ok(v)
                            });
                        }
                    }
                    let b = button(ui, true, "Folder").on_hover_text(&dir);
                    if b.clicked() {
                        drop(crate::os::reveal(std::path::Path::new(&dir)));
                    }
                    if own {
                        let sure = self.notes.skills.sure.as_deref() == Some(&name);
                        let b = if sure { danger(ui, true, "Delete for good") } else { button(ui, true, "Delete") };
                        probe(&format!("skills:drop:{}", name), &b);
                        if b.clicked() {
                            self.notes.skills.sure = if sure { None } else { Some(name.clone()) };
                            if sure {
                                let n = name.clone();
                                self.skills_do(move |be| be.skill_drop(&n));
                            }
                        }
                    }
                });
            });
        });
        probe(&format!("skills:{}", name), &r.response);
        ui.add_space(GAP);
    }
    fn skill_form(&mut self, ui: &mut Ui) {
        let Some(mut f) = self.notes.skills.form.clone() else { return };
        heading(ui, if f.old.is_some() { "Change a skill" } else { "New skill" });
        ui.add_space(TIGHT);
        self.skill_error(ui);
        let label = |ui: &mut Ui, t: &str| { ui.label(RichText::new(t).font(sans(13.0)).color(MUTED())); };
        label(ui, "Name (you write it behind the $)");
        let r = ui.add(TextEdit::singleline(&mut f.name).desired_width(220.0).font(sans(13.5)).char_limit(60).hint_text("release-notes"));
        probe("skills:form:name", &r);
        ui.add_space(GAP);
        label(ui, "When to use it (models choose by this)");
        let r = ui.add(TextEdit::singleline(&mut f.about).desired_width(ui.available_width().min(560.0)).font(sans(13.5)).char_limit(300).hint_text("Writing the notes for a new version"));
        probe("skills:form:about", &r);
        ui.add_space(GAP);
        label(ui, "Instructions");
        let r = ui.add(TextEdit::multiline(&mut f.text).desired_rows(12).desired_width(f32::INFINITY).font(sans(13.5)).char_limit(crate::skills::LONG).hint_text("1. Read the commits since the last version.\n2. Sort them into New, Better and Fixed.\n3. Write one short line for each."));
        probe("skills:form:text", &r);
        ui.add_space(GAP);
        let can = [&f.name, &f.about, &f.text].iter().all(|t| !t.trim().is_empty());
        let (mut keep, mut leave) = (false, false);
        ui.horizontal(|ui| {
            let b = primary(ui, can, "Save");
            probe("skills:save", &b);
            keep = b.clicked();
            let b = button(ui, true, "Cancel");
            probe("skills:cancel", &b);
            leave = b.clicked();
        });
        ui.add_space(PAD);
        if keep {
            let f = f.clone();
            self.op(Op::Skills, move |be| be.skill_save(f.old.as_deref(), &f.name, &f.about, &f.text).map(|_| json!({"saved": true})));
        }
        self.notes.skills.form = if leave { None } else { Some(f) };
        if leave {
            self.notes.skills.error.clear();
        }
    }
    /// for the look at every page (cleantest.rs)
    pub(super) fn ut_skills(&mut self, long: &str) {
        let s = |n: &str, from: &str, own: bool| json!({"name": format!("{}{}", n, long.replace(' ', "-").chars().take(50).collect::<String>()), "about": long, "from": from, "own": own, "dir": "x", "on": true, "files": 0});
        self.notes.skills.page = Some(json!({"list": [s("a", "this folder", false), s("b", "yours", false), s("c", "Vabrik", true)], "folder": {"path": "x", "name": long, "on": false}}));
        self.notes.skills.due = false;
    }
}
