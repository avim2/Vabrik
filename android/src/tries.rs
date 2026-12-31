// What a team made that can be tried (the PC's checkin.rs): a card with its pictures, "Good" and "Change this". The work goes on
// meanwhile, so it never counts among what waits for the owner, unless the project rests for it ("Wait for my answer").
use super::home::list;
use super::*;
use crate::platform::Kind;
use crate::rich;
use crate::talk::Att;
use crate::theme::*;
use eframe::egui::{self, RichText, Ui};

pub(super) fn is(e: &Value) -> bool {
    s(e, "kind") == "checkin"
}

impl PhoneApp {
    /// what can be tried, the newest first
    pub(super) fn tries(&self) -> Vec<Value> {
        let mut l: Vec<Value> = self.needs.as_ref().map(|n| list(&n["escalations"])).unwrap_or_default().into_iter().filter(|e| is(e) && !self.answered.contains(s(e, "id"))).collect();
        l.sort_by_key(|e| std::cmp::Reverse(e["at"].as_u64().unwrap_or(0)));
        l
    }
    pub(super) fn try_view(&mut self, ui: &mut Ui, e: &Value) {
        let (eid, sid) = (s(e, "id").to_string(), s(e, "sid").to_string());
        let mut say: Option<String> = None;
        let f = if e["held"] == json!(true) { card_wait(WAIT()) } else { card_frame() };
        f.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = GAP;
            ui.horizontal_wrapped(|ui| {
                chip(ui, "Can be tried", Some(OK()));
                muted(ui, s(e, "projectName"), 14.0);
            });
            ui.add(egui::Label::new(RichText::new(one_line(s(e, "text"), 600)).font(sans(16.0)).color(TEXT())).wrap());
            let row: Vec<String> = list(&e["pics"]).iter().map(|p| s(p, "id").to_string()).collect();
            for p in list(&e["pics"]).iter().take(3) {
                let n = |k: &str| p[k].as_u64().unwrap_or(1) as u32;
                let a = Att { id: s(p, "id").into(), name: s(p, "name").into(), kind: "picture".into(), pic: true, size: (n("w"), n("h")), ..Default::default() };
                self.wide_pic(ui, format!("seen:{}", sid), &a);
                // (large, a finger goes through all that the card has)
                if matches!(&self.sheet, Some(Sheet::Photo(of, id)) if of.starts_with("seen:") && *id == a.id) && self.near.with != row {
                    self.near.with = row.clone();
                }
            }
            let steps: Vec<String> = e["try"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).map(String::from).collect();
            if !steps.is_empty() {
                ui.label(RichText::new("How you see that it works").font(sans(14.0)).color(MUTED()));
                for (n, t) in steps.iter().enumerate() {
                    ui.add(egui::Label::new(RichText::new(format!("{}. {}", n + 1, t)).font(sans(15.0)).color(TEXT())).wrap());
                }
            }
            let next = s(e, "next");
            let more = [s(e, "tests").to_string(), if next.is_empty() { String::new() } else { format!("Next: {}", next) }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
            if !more.is_empty() {
                ui.add(egui::Label::new(RichText::new(more).font(sans(14.0)).color(MUTED())).wrap());
            }
            if e["held"] == json!(true) {
                ui.label(RichText::new("The team rests until you answer").font(sans(14.0)).color(WAIT()));
            }
            let free = !self.busy.contains(&eid);
            if let Some(t) = self.esc_text.get_mut(&eid) {
                let id = egui::Id::unique(("try", &eid));
                self.plat.text_field(ui, id, t, Kind::Message, |ui, t| {
                    rich::edit(ui, t, sans(16.0), true, |e| e.id(id).hint_text("What should be different?").desired_rows(2).desired_width(f32::INFINITY))
                });
                let some = !t.trim().is_empty();
                let (send, no) = buttons(ui, |ui| (primary(ui, some && free, "Send").clicked(), button(ui, true, "Cancel").clicked()));
                if send && some && free {
                    say = self.esc_text.get(&eid).map(|t| t.trim().to_string());
                } else if no {
                    self.esc_text.remove(&eid);
                }
            } else {
                if e["play"] == json!(true) {
                    let whose = format!("pid:{}", s(e, "pid"));
                    let coming = self.read.get(&format!("{}|play|0", whose)).is_some_and(|(whole, _)| !whole);
                    if buttons(ui, |ui| primary(ui, !coming, if coming { "Opening" } else { "Open it" }).clicked()) {
                        self.open_page(&whose, "play", 0, s(e, "projectName"));
                    }
                }
                let (good, change, open) = buttons(ui, |ui| (button(ui, free, "Good").clicked(), button(ui, free, "Change this").clicked(), !sid.is_empty() && button(ui, true, "Open the chat").clicked()));
                if good {
                    say = Some("Good".into());
                }
                if change {
                    self.esc_text.insert(eid.clone(), String::new());
                    self.try_rev.insert(eid.clone(), e["rev"].clone());
                }
                if open {
                    self.sheet = None;
                    self.go(Screen::Session(sid.clone()));
                }
            }
        });
        if let Some(t) = say {
            // (the words stay until the PC has them: on_reply)
            self.busy.insert(eid.clone());
            // (a newer step may have come under the same card while they wrote)
            let rev = self.try_rev.get(&eid).filter(|_| self.esc_text.contains_key(&eid)).unwrap_or(&e["rev"]).clone();
            self.net.call(&format!("act:{}", eid), "escalation_answer", json!({"pid": e["pid"], "eid": eid, "rev": rev, "text": t}));
        }
    }
    /// all of them, on the page of what is for the owner
    pub(super) fn tries_list(&mut self, ui: &mut Ui) {
        let l = self.tries();
        if l.is_empty() {
            return;
        }
        for e in &l {
            self.try_view(ui, e);
            ui.add_space(GAP);
        }
    }
}
