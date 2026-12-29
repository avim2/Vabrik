// What a model just kept because the owner said it, a rule of the project or a line about them, stands in the chat with a button that
// takes it back (toolbox/ruled.rs, mind.rs); and the project's rules on its Memory page.
use super::convo::{Action, Rc};
use super::uitest::probe;
use super::{theme::*, App};
use crate::toolbox::ruled;
use crate::util::*;
use eframe::egui::{self, Align, Label, Layout, RichText, TextEdit, Ui};
use serde_json::Value;

pub fn kept(ui: &mut Ui, rc: &mut Rc, tool: &str, (rule, text, id): (bool, String, String)) {
    let key = egui::Id::new(("kept-undone", tool));
    let gone = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8)).show(ui, |ui| {
        ui.set_width((ui.available_width()).min(560.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !gone {
                quiet(ui, |ui| {
                    let b = button(ui, true, if rule { "Undo" } else { "Forget it" });
                    probe(&format!("kept:undo:{}", id), &b);
                    if b.clicked() {
                        ui.data_mut(|d| d.insert_temp(key, true));
                        rc.actions.push(Action::Unkeep { tool: tool.into(), rule, id: id.clone() });
                    }
                });
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = HAIR;
                let t = match (rule, gone) {
                    (true, false) => "Added to the project's rules",
                    (false, false) => "Kept for later chats",
                    (true, true) => "Taken back, no longer a rule",
                    (false, true) => "Forgotten",
                };
                ui.label(RichText::new(t).font(sans(12.5)).color(MUTED()));
                ui.add(Label::new(RichText::new(text).font(bold(14.0)).color(if gone { MUTED() } else { TEXT() })).wrap());
            });
        });
    });
    probe(&format!("kept:{}", id), &r.response);
    ui.add_space(TIGHT);
}

#[derive(Default)]
pub struct RuledUi {
    pid: String,
    list: Vec<Value>,
    looked: Option<f64>,
    edit: Option<(String, String)>,
    new: String,
    error: String,
}
impl App {
    /// the rules every role of the project follows: said in a chat, or written here
    pub(super) fn project_rules(&mut self, ui: &mut Ui, pid: &str) {
        section(ui, "Project rules", "Every role follows these. Say \"never use X in this project\" in the project's chat and the model adds the rule for you, or write one here.");
        ui.add_space(TIGHT);
        let now = ui.input(|i| i.time);
        let u = &mut self.pj.ruled;
        if u.pid != pid {
            *u = RuledUi { pid: pid.into(), ..Default::default() };
        }
        if u.looked.is_none_or(|t| now - t > 3.0) {
            // (a small file)
            (u.list, u.looked) = (ruled::list(&self.be.cfg, pid), Some(now));
        }
        let mut act: Option<(Option<String>, Option<String>)> = None;
        for e in &u.list {
            let id = str_of(e, "id").to_string();
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some((_, t)) = u.edit.as_mut().filter(|x| x.0 == id) {
                        let leave = button(ui, true, "Cancel").clicked();
                        let save = button(ui, !t.trim().is_empty(), "Save");
                        probe("ruled:save", &save);
                        let r = ui.add(TextEdit::singleline(t).desired_width(f32::INFINITY).char_limit(240));
                        probe("ruled:text", &r);
                        if save.clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            act = Some((Some(id.clone()), Some(t.clone())));
                        } else if leave {
                            act = Some((None, None));
                        }
                        return;
                    }
                    quiet(ui, |ui| {
                        let b = button(ui, true, "Delete");
                        probe(&format!("ruled:delete:{}", id), &b);
                        if b.clicked() {
                            act = Some((Some(id.clone()), None));
                        }
                        let b = button(ui, true, "Edit");
                        probe(&format!("ruled:edit:{}", id), &b);
                        if b.clicked() {
                            u.edit = Some((id.clone(), str_of(e, "text").into()));
                        }
                    });
                    if e["here"] == serde_json::json!(true) {
                        ui.label(RichText::new("only for models on this PC").font(sans(12.0)).color(MUTED())).on_hover_text("You said it to a model on this PC, so no company's model is told. Press Edit and Save to give it to every role.");
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let r = ui.add(Label::new(RichText::new(str_of(e, "text")).font(sans(13.5)).color(TEXT())).truncate());
                        probe(&format!("ruled:{}", id), &r);
                        let words = str_of(e, "words");
                        if !words.is_empty() {
                            r.on_hover_text(format!("You said: {}\nAdded {} by {}", words, ago(e["at"].as_u64().unwrap_or(0)), str_of(e, "model")));
                        }
                    });
                });
            });
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = button(ui, !u.new.trim().is_empty(), "Add rule");
                probe("ruled:add", &b);
                let r = ui.add(TextEdit::singleline(&mut u.new).desired_width(f32::INFINITY).char_limit(240).hint_text("Such as: Never use moment.js"));
                probe("ruled:new", &r);
                if b.clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !u.new.trim().is_empty() {
                    act = Some((None, Some(u.new.clone())));
                }
            });
        });
        if let Some((id, text)) = act {
            let r = self.be.project_rule_set(pid, id.as_deref(), text.as_deref());
            let u = &mut self.pj.ruled;
            u.looked = None;
            u.error = r.as_ref().err().cloned().unwrap_or_default();
            if r.is_ok() {
                u.edit = None;
                if id.is_none() && text.is_some() {
                    u.new.clear();
                }
            }
        }
        if !self.pj.ruled.error.is_empty() {
            ui.label(RichText::new(self.pj.ruled.error.clone()).font(sans(12.0)).color(BAD()));
        }
        ui.add_space(PAD);
    }
}
