// What earlier work found out about a project (the tool remember, known.rs): on the project's Memory page, the switch for it (the same
// value as under Policies), then a line for each fact, the proof on hover. The owner puts one right, deletes one or all of them.
use super::theme::*;
use super::projui::POp;
use super::uitest::probe;
use super::{App, Op};
use crate::toolbox::known;
use crate::util::str_of;
use eframe::egui::{self, Align, Color32, Label, Layout, RichText, TextEdit};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver};

#[derive(Default)]
pub struct KnownUi {
    list: Vec<Value>,
    /// the list being read: it looks whether each proof still stands in its file, so not while the page is drawn
    coming: Option<Receiver<Vec<Value>>>,
    looked: f64,
    /// the fact being changed: its number and the words
    edit: Option<(String, String)>,
    /// it was opened just now: the cursor goes there
    fresh: bool,
    /// the fact (or "all") whose Delete was pressed once
    drop: String,
    more: bool,
    error: String,
}

/// how a fact stands, where that is worth a word: what is not told to the project's models unasked
fn doubt(e: &Value) -> Option<(&'static str, Color32)> {
    match () {
        _ if e["doubts"].as_array().is_some_and(|l| !l.is_empty()) => Some(("doubted", WARN())),
        _ if e["told"] == Value::Bool(true) => None,
        _ if matches!(str_of(e, "by"), "file" | "run" | "user" | "owner") => Some(("out of date", WARN())),
        _ if matches!(str_of(e, "by"), "text" | "seen") => Some(("not proven", MUTED())),
        _ => Some(("a guess", MUTED())),
    }
}
/// where a fact is from and what became of it
fn proof(e: &Value) -> String {
    let mut o = str_of(e, "standing").to_string();
    for (k, before) in [("words", "Proof: "), ("run", "From: ")] {
        if !str_of(e, k).is_empty() {
            o.push_str(&format!("\n{}{}", before, str_of(e, k)));
        }
    }
    if !str_of(e, "model").is_empty() {
        o.push_str(&format!("\nWritten down by {}", str_of(e, "model")));
    }
    for d in e["doubts"].as_array().into_iter().flatten() {
        o.push_str(&format!("\nDoubted by {}: {}", str_of(d, "model"), str_of(d, "why")));
    }
    if let Some(h) = e["history"].as_array().and_then(|h| h.last()) {
        o.push_str(&format!("\nBefore: {}", str_of(h, "what")));
    }
    if e["stays"] == Value::Bool(true) {
        o.push_str("\nOnly for models on this PC");
    }
    let mut c = o.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

impl App {
    /// the memory of a project: is it on, and what is in it
    pub(super) fn known_facts(&mut self, ui: &mut egui::Ui, pid: &str) {
        const FEW: usize = 8;
        if !self.pj.policies.contains_key(pid) || !self.pj.known.contains_key(pid) {
            self.load_policies(pid);
        }
        let on = self.pj.policies.get(pid).and_then(|v| v.as_ref()?.as_ref().ok()).and_then(|v| v["list"].as_array()?.iter().find(|p| p["key"] == json!("tools"))?["value"][known::TOOL.name].as_bool());
        let mut turn = false;
        ui.horizontal_top(|ui| {
            let w = ui.available_width() - 36.0 - APART;
            ui.allocate_ui_with_layout(egui::vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = HAIR;
                section(ui, known::TOOL.label, "What models found out while they worked, each with its proof. The best ones are told to every role when it starts; a guess is only found when a model searches.");
                ui.add(Label::new(RichText::new("Models write down what they find out about this project and read it next time. Uses more tokens.").font(sans(12.5)).color(MUTED())).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let c = switch(ui, on.is_some(), on == Some(true), known::TOOL.label);
                probe("known:on", &c);
                turn = on.is_some() && c.clicked();
            });
        });
        if turn {
            let (p, set) = (pid.to_string(), json!({known::TOOL.name: on != Some(true)}));
            self.op(Op::Proj(POp::Policies { pid: pid.to_string() }), move |be| be.project_policy_set(&p, "tools", &set));
        }
        ui.add_space(GAP);
        let cfg = self.be.cfg.clone();
        let now = ui.input(|i| i.time);
        // (one for each project: two of them can stand side by side)
        let u = self.pj.known.entry(pid.into()).or_insert_with(|| KnownUi { looked: f64::NEG_INFINITY, ..Default::default() });
        if let Some(l) = u.coming.as_ref().and_then(|r| r.try_recv().ok()) {
            (u.list, u.coming, u.looked) = (l, None, now);
        }
        if u.coming.is_none() && now - u.looked > 5.0 {
            let (tx, rx) = channel();
            let (c, p, ctx) = (cfg.clone(), pid.to_string(), ui.ctx().clone());
            std::thread::spawn(move || {
                let _ = tx.send(known::list(&c, &p));
                ctx.request_repaint();
            });
            u.coming = Some(rx);
        }
        if u.list.is_empty() {
            return;
        }
        if on == Some(false) {
            muted(ui, "It is off: these are kept, and told to nobody.", 12.0);
        }
        ui.add_space(TIGHT);
        let mut act: Option<Result<(), String>> = None;
        let some = if u.more { u.list.len() } else { FEW };
        for e in u.list.iter().take(some) {
            let id = str_of(e, "id").to_string();
            if let Some((_, fact)) = u.edit.as_mut().filter(|x| x.0 == id) {
                let (mut save, mut leave) = (false, false);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        leave = button(ui, true, "Cancel").clicked();
                        let b = button(ui, !fact.trim().is_empty(), "Save");
                        probe("known:save", &b);
                        let t = ui.add(TextEdit::singleline(fact).desired_width(f32::INFINITY).char_limit(240));
                        probe("known:fact", &t);
                        // (Edit was pressed to write: the cursor is there at once, behind the last word)
                        if std::mem::take(&mut u.fresh) {
                            t.request_focus();
                        }
                        save = b.clicked() || t.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    });
                });
                if save {
                    act = Some(known::owner_set(&cfg, pid, Some(&id), fact).map(|_| ()));
                }
                if save || leave {
                    u.edit = None;
                }
                continue;
            }
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    quiet(ui, |ui| {
                        // (asked once more in the same place: nothing moves)
                        let sure = u.drop == id;
                        let b = button(ui, true, if sure { "Delete it" } else { "Delete" });
                        probe(&format!("known:delete:{}", id), &b);
                        if b.clicked() {
                            if sure {
                                act = Some(known::owner_delete(&cfg, pid, Some(&id)));
                            }
                            u.drop = if sure { String::new() } else { id.clone() };
                        }
                        let b = button(ui, true, if sure { "Keep" } else { "Edit" });
                        probe(&format!("known:edit:{}", id), &b);
                        if b.clicked() {
                            if sure {
                                u.drop.clear();
                            } else {
                                u.edit = Some((id.clone(), str_of(e, "fact").into()));
                                u.fresh = true;
                            }
                        }
                    });
                    if let Some((word, col)) = doubt(e) {
                        ui.label(RichText::new(word).font(sans(12.0)).color(col));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let r = ui.add(Label::new(RichText::new(str_of(e, "fact")).font(sans(13.0)).color(TEXT())).truncate());
                        probe(&format!("known:{}", id), &r);
                        r.on_hover_ui(|ui| {
                            ui.set_max_width(420.0);
                            ui.label(RichText::new(proof(e)).font(sans(12.5)).color(TEXT()));
                        });
                    });
                });
            });
        }
        ui.add_space(TIGHT);
        ui.horizontal(|ui| {
            if u.list.len() > some && button(ui, true, "Show more").clicked() {
                u.more = true;
            }
            let sure = u.drop == "all";
            let b = button(ui, true, &if sure { format!("Delete all {}", u.list.len()) } else { "Delete all".to_string() });
            probe("known:all", &b);
            if b.clicked() {
                if sure {
                    act = Some(known::owner_delete(&cfg, pid, None));
                }
                u.drop = if sure { String::new() } else { "all".into() };
            }
            if sure && button(ui, true, "Keep").clicked() {
                u.drop.clear();
            }
        });
        if let Some(r) = act {
            u.error = r.err().unwrap_or_default();
            // (a list that is being read now is one from before)
            (u.coming, u.looked) = (None, f64::NEG_INFINITY);
        }
        if !u.error.is_empty() {
            ui.label(RichText::new(u.error.clone()).font(sans(12.0)).color(BAD()));
        }
        ui.add_space(PAD);
    }
}
