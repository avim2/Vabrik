// The owner's taste in the window (toolbox/taste.rs): the line in a chat that says what was kept in mind or learned, and its part of
// the Notes page.
use super::convo::{Action, Rc};
use super::uitest::probe;
use super::{theme::*, App};
use crate::toolbox::taste::{area_name, AREAS};
use crate::util::str_of;
use eframe::egui::{self, Align, Label, Layout, RichText, Ui};
use serde_json::{json, Value};

/// what a press beside it does
#[derive(Clone)]
pub enum Do {
    /// left out of this chat, or used in it again
    Leave { id: String, out: bool },
    /// what was learned is forgotten
    Forget { id: String },
    /// not in this chat's project any more
    Project,
    /// the Notes page
    All,
    /// none of it any more, anywhere
    Off,
}
fn capital(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|a| a.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// one quiet line under the message; a press on it shows each taste with what can be done about it
pub(super) fn line(ui: &mut Ui, rc: &mut Rc, uid: u64, text: &str, l: &[Value], learned: bool, project: bool) {
    let key = egui::Id::new(("taste-open", uid));
    let open = ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    ui.add_space(HAIR);
    let r = ui
        .horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                quiet(ui, |ui| {
                    let b = button(ui, true, if open { "Close" } else { "Change" });
                    probe("taste:open", &b);
                    if b.clicked() {
                        ui.data_mut(|d| d.insert_temp(key, !open));
                    }
                });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let r = ui.add(Label::new(RichText::new(text).font(sans(12.5)).color(MUTED())).truncate());
                    probe("taste:line", &r);
                });
            });
        })
        .response;
    if open {
        for e in l {
            let id = str_of(e, "id").to_string();
            let gone = ui.data(|d| d.get_temp::<bool>(key.with(&id))).unwrap_or(e["out"] == json!(true));
            ui.push_id(&id, |ui| {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        quiet(ui, |ui| {
                            let t = match (learned, gone) {
                                (true, true) => return,
                                (true, false) => "Forget it",
                                (false, true) => "Use it again",
                                (false, false) => "Leave out",
                            };
                            let b = button(ui, true, t);
                            probe(&format!("taste:out:{}", id), &b);
                            if b.clicked() {
                                ui.data_mut(|d| d.insert_temp(key.with(&id), !gone));
                                rc.actions.push(Action::Taste(if learned { Do::Forget { id: id.clone() } } else { Do::Leave { id: id.clone(), out: !gone } }));
                            }
                        });
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let t = capital(str_of(e, "text"));
                            let t = if gone { format!("{} ({})", t, if learned { "forgotten" } else { "left out here" }) } else { t };
                            let r = ui.add(Label::new(RichText::new(t).font(sans(13.5)).color(if gone { MUTED() } else { TEXT() })).truncate());
                            let said = str_of(e, "words");
                            if !said.is_empty() {
                                r.on_hover_text(format!("You said: {}", said));
                            }
                        });
                    });
                });
            });
        }
        ui.horizontal(|ui| {
            let b = button(ui, true, "All of it");
            probe("taste:all", &b);
            if b.on_hover_text("Everything Vabrik learned about your taste, under Settings, About you").clicked() {
                rc.actions.push(Action::Taste(Do::All));
            }
            if project && !learned {
                let b = button(ui, true, "Not in this project");
                probe("taste:project", &b);
                if b.on_hover_text("Models of this project are not told your taste. Settings, About you, switches it on again.").clicked() {
                    rc.actions.push(Action::Taste(Do::Project));
                }
            }
            let b = button(ui, true, "Turn it off");
            probe("taste:off", &b);
            if b.on_hover_text("Nothing is learned any more and no model is told your taste, in any chat. Settings, About you, switches it on again.").clicked() {
                rc.actions.push(Action::Taste(Do::Off));
            }
        });
    }
    probe("taste", &r);
    ui.add_space(HAIR);
}
/// how sure a line is, in words
pub(super) fn standing(e: &Value) -> String {
    let n = e["signs"].as_array().map_or(0, |l| l.len());
    match (e["by"] == json!("owner"), n) {
        (true, _) => "you wrote it".into(),
        (_, 0 | 1) => "seen once".into(),
        (_, n) => format!("seen {} times", n),
    }
}
impl App {
    pub(super) fn taste_do(&mut self, sid: &str, d: Do) {
        let r = match d {
            Do::Leave { id, out } => self.be.taste_leave(sid, &id, out),
            Do::Forget { id } => self.be.mind_forget(Some(&id)),
            Do::Project => match self.cur_row().and_then(|r| r["project"].as_str()).map(String::from) {
                Some(p) => self.be.taste_project(&p, false).map(|_| {
                    self.toast = Some(("Your taste is not told in this project any more.".into(), self.now() + 5.0));
                    self.toast_good = "Your taste is not told in this project any more.".into();
                }),
                None => Ok(()),
            },
            Do::All => return self.notes_open(0),
            Do::Off => self.be.mind_set("taste", &json!(false)).map(|_| {
                let t = "Off. Settings, About you, switches your taste on again, or deletes it.";
                self.toast = Some((t.into(), self.now() + 8.0));
                self.toast_good = t.into();
            }),
        };
        if let Err(e) = r {
            self.toast = Some((e, self.now() + 6.0));
        }
    }
    /// its part of the Notes page
    pub(super) fn notes_taste(&mut self, ui: &mut Ui, v: &Value) {
        let on = v["taste"] == json!(true);
        let mut turn = false;
        ui.horizontal(|ui| {
            section(ui, "Your taste", "What you liked and did not like in what models made for you. Vabrik learns it from your own words in your chats, and tells a model the few lines that fit what you ask for. Under your message stands which ones; your message itself is not changed. All of it stays on this PC, except the lines a company's model is told in a chat with it.");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let c = switch(ui, true, on, "Learn and use my taste");
                probe("notes:taste", &c);
                turn = c.clicked();
                ui.label(RichText::new("Learn and use my taste").font(sans(13.0)).color(MUTED()));
            });
        });
        if turn {
            self.notes_do(move |be| be.mind_set("taste", &json!(!on)));
        }
        let l: Vec<Value> = v["list"].as_array().into_iter().flatten().filter(|e| e["area"].is_string()).cloned().collect();
        let say = match (on, l.is_empty()) {
            (true, true) => "Nothing yet. Say what you like or don't like about something a model made for you.",
            (false, true) => "Off. Nothing is learned and no model is told anything.",
            (false, false) => "Off. Nothing is learned and no model is told these lines. They wait here until you switch it on again or delete them.",
            _ => "",
        };
        if !say.is_empty() {
            muted(ui, say, 13.0);
        }
        for a in AREAS {
            let part: Vec<&Value> = l.iter().filter(|e| str_of(e, "area") == a.0).collect();
            if part.is_empty() {
                continue;
            }
            ui.add_space(TIGHT);
            muted(ui, area_name(a.0), 12.5);
            for e in part {
                self.notes_line(ui, e);
            }
        }
        if !l.is_empty() {
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                let sure = self.notes.drop == "taste";
                let b = button(ui, true, &if sure { format!("Delete all {} of your taste", l.len()) } else { "Delete all of it".to_string() });
                probe("notes:taste:all", &b);
                if b.clicked() {
                    if sure {
                        self.notes_do(|be| be.mind_forget(Some("taste")));
                    }
                    self.notes.drop = if sure { String::new() } else { "taste".into() };
                }
                if sure && button(ui, true, "Keep").clicked() {
                    self.notes.drop.clear();
                }
            });
        }
        for p in v["tasteOff"].as_array().into_iter().flatten() {
            let (id, name) = (str_of(p, "id").to_string(), str_of(p, "name"));
            ui.push_id(("taste-off", id.clone()), |ui| {
                ui.horizontal(|ui| {
                    muted(ui, format!("Not told in the project {}.", name), 13.0);
                    let b = button(ui, true, "Tell it again");
                    probe(&format!("notes:taste:project:{}", id), &b);
                    if b.clicked() {
                        self.notes_do(move |be| be.taste_project(&id, true));
                    }
                });
            });
        }
        ui.add_space(PAD);
    }
}
