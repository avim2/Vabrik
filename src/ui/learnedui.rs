// Learned sounds (a section of the Voice window): what models worked out about sounds and wrote down (learned.rs). It asks for
// nothing: it shows each entry, how it stands and where it is from, and lets the owner put a name right, delete, and switch the
// writing off.
use super::theme::*;
use super::App;
use crate::learned;
use crate::util::str_of;
use eframe::egui::{self, RichText, TextEdit};
use serde_json::Value;
use std::path::PathBuf;

#[derive(Default)]
pub struct LearnedUi {
    list: Vec<Value>,
    looked: f64,
    seen: bool,
    /// the entry whose words are being changed: its file, its number, name, description
    edit: Option<(PathBuf, String, String, String)>,
    /// the entry (or "all") whose Delete was pressed once
    drop: String,
    /// all of a long list
    more: bool,
    error: String,
}

impl App {
    pub(super) fn learned_sounds(&mut self, ui: &mut egui::Ui) {
        let cfg = self.be.cfg.clone();
        let now = ui.input(|i| i.time);
        let u = &mut self.vc.learned;
        if !u.seen || now - u.looked > 2.0 {
            u.list = learned::list(&cfg);
            (u.seen, u.looked) = (true, now);
        }
        let head = if u.list.is_empty() { "Learned sounds".to_string() } else { format!("Learned sounds ({})", u.list.len()) };
        let r = egui::CollapsingHeader::new(RichText::new(head).font(sans(12.5))).id_salt("learned-sounds").show(ui, |ui| {
            muted(ui, "When a model works out what a sound is and something backs it up, it writes that down here. From then on, sounds like it are pointed out to every model that listens. There is nothing for you to do; you can put a name right or delete what is wrong, and your words outrank the models'.", 11.0);
            let mut on = learned::on(&cfg);
            let c = tick(ui, true, &mut on, RichText::new("Let models write down sounds").font(sans(13.0)).color(TEXT()));
            super::uitest::probe("learned:on", &c);
            if c.changed() {
                u.error = learned::switch(&cfg, on).err().unwrap_or_default();
            }
            if !on && !u.list.is_empty() {
                muted(ui, "Nothing new is written down. What is here is still used.", 11.0);
            }
            if u.list.is_empty() {
                muted(ui, "Nothing was learned yet.", 12.0);
            }
            let mut act: Option<Result<(), String>> = None;
            // (the page scrolls as a whole: a long list is not a second thing to scroll in it)
            let some = if u.more { u.list.len() } else { 6 };
            ui.scope(|ui| {
                for e in u.list.iter().take(some) {
                    let (id, file) = (str_of(e, "id").to_string(), PathBuf::from(str_of(e, "where")));
                    let key = format!("{}|{}", file.display(), id);
                    ui.add_space(GAP);
                    if let Some((_, _, name, pattern)) = u.edit.as_mut().filter(|x| x.0 == file && x.1 == id) {
                        let a = ui.add(TextEdit::singleline(name).desired_width(320.0).char_limit(60).hint_text("What the sound is"));
                        super::uitest::probe("learned:name", &a);
                        ui.add(TextEdit::multiline(pattern).desired_rows(2).desired_width(420.0).char_limit(300).hint_text("What it looks like when measured"));
                        let (mut save, mut leave) = (false, false);
                        ui.horizontal(|ui| {
                            let b = button(ui, !name.trim().is_empty(), "Save");
                            super::uitest::probe("learned:save", &b);
                            save = b.clicked();
                            leave = button(ui, true, "Cancel").clicked();
                        });
                        if save {
                            act = Some(learned::owner_set(&cfg, &file, &id, name, pattern));
                        }
                        if save || leave {
                            u.edit = None;
                        }
                        continue;
                    }
                    let l = e["seen"].as_array().cloned().unwrap_or_default();
                    let first = l.first().cloned().unwrap_or_default();
                    ui.label(RichText::new(str_of(e, "name")).font(bold(13.0)).color(TEXT()));
                    muted(ui, format!("{}. {}", capital(&learned::standing(e)), str_of(e, "pattern")), 11.5);
                    let from = [str_of(&first, "project"), str_of(&first, "chat")].into_iter().find(|s| !s.is_empty()).map(|s| format!(" in \"{}\"", s.chars().take(60).collect::<String>())).unwrap_or_default();
                    muted(ui, format!("Learned {} from {}{} by {}: {}", learned::day(first["at"].as_u64().unwrap_or(0)), str_of(&first, "file"), from, str_of(&first, "model"), str_of(&first, "why")), 11.5);
                    for d in e["doubts"].as_array().into_iter().flatten() {
                        muted(ui, format!("Doubted by {}: {}", str_of(d, "model"), str_of(d, "why")), 11.5);
                    }
                    if let Some(h) = e["history"].as_array().and_then(|h| h.last()) {
                        muted(ui, format!("{}: {}", learned::day(h["at"].as_u64().unwrap_or(0)), str_of(h, "what")), 11.0);
                    }
                    if !str_of(e, "folder").is_empty() {
                        muted(ui, format!("Stays with the chats in {}", str_of(e, "folder")), 11.5);
                    }
                    ui.horizontal(|ui| {
                        let b = button(ui, true, "Edit");
                        super::uitest::probe(&format!("learned:edit:{}", id), &b);
                        if b.clicked() {
                            u.edit = Some((file.clone(), id.clone(), str_of(e, "name").into(), str_of(e, "pattern").into()));
                        }
                        let sure = u.drop == key;
                        let b = button(ui, true, if sure { "Delete it" } else { "Delete" });
                        super::uitest::probe(&format!("learned:delete:{}", id), &b);
                        if b.clicked() {
                            if sure {
                                act = Some(learned::owner_delete(&cfg, Some((&file, &id))));
                            }
                            u.drop = if sure { String::new() } else { key.clone() };
                        }
                        if sure && button(ui, true, "Keep").clicked() {
                            u.drop.clear();
                        }
                    });
                }
            });
            if !u.list.is_empty() {
                ui.add_space(GAP);
                ui.horizontal(|ui| {
                    if u.list.len() > some && button(ui, true, &format!("Show all {}", u.list.len())).clicked() {
                        u.more = true;
                    }
                    let sure = u.drop == "all";
                    let b = button(ui, true, &if sure { format!("Delete all {}", u.list.len()) } else { "Delete all".to_string() });
                    super::uitest::probe("learned:all", &b);
                    if b.clicked() {
                        if sure {
                            act = Some(learned::owner_delete(&cfg, None));
                        }
                        u.drop = if sure { String::new() } else { "all".into() };
                    }
                    if sure && button(ui, true, "Keep").clicked() {
                        u.drop.clear();
                    }
                });
            }
            if let Some(r) = act {
                u.error = r.err().unwrap_or_default();
                u.seen = false;
            }
            if !u.error.is_empty() {
                muted(ui, u.error.clone(), 11.0);
            }
        });
        super::uitest::probe("learned", &r.header_response);
    }
}
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
