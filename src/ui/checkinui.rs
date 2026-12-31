// The card of a step that can be tried (checkin.rs): under "For you", on the project's first page, and the switch among its settings
use super::theme::*;
use super::uitest::probe;
use super::projui::POp;
use super::{App, Op, attachui};
use crate::checkin;
use crate::util::*;
use eframe::egui::{self, Frame, RichText, Ui};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Checkins {
    /// what the person writes, per card, and which of its words that is about. An entry = its box is open
    text: HashMap<String, (u64, String)>,
    /// the cards whose answer is on its way
    busy: HashSet<String>,
}

impl App {
    /// how many projects have something to try
    pub(super) fn checkins(&self) -> usize {
        self.pj.projects.iter().filter(|p| checkin::open(p).is_some()).count()
    }
    /// all of them, under "For you"
    pub(super) fn checkin_list(&mut self, ui: &mut Ui) {
        let l: Vec<std::sync::Arc<Value>> = self.pj.projects.iter().filter(|p| checkin::open(p).is_some()).cloned().collect();
        if l.is_empty() {
            return;
        }
        heading(ui, "Can be tried now");
        for p in &l {
            self.checkin_card(ui, p, true);
        }
        ui.add_space(GAP);
    }
    /// the one of this project
    pub(super) fn checkin_card(&mut self, ui: &mut Ui, p: &Value, named: bool) {
        let Some(e) = checkin::open(p).cloned() else { return };
        let (pid, eid) = (str_of(p, "id").to_string(), str_of(&e, "id").to_string());
        let (mut say, free): (Option<(u64, String)>, bool) = (None, !self.checkin.busy.contains(&eid));
        let rev = e["rev"].as_u64().unwrap_or(0);
        let mut show: Option<Value> = None;
        let r = Frame::new().fill(BG3()).corner_radius(BOX).inner_margin(pad(PAD, PAD)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = GAP;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                icon(ui, ic::CHECK, 14.0, OK());
                ui.label(RichText::new(if named { str_of(p, "name") } else { "Can be tried now" }).font(display(15.0)).color(TEXT()));
                muted(ui, ago(e["at"].as_u64().unwrap_or(0)), 12.5);
            });
            let r = ui.add(egui::Label::new(RichText::new(str_of(&e, "text")).font(sans(14.5)).color(TEXT())).wrap());
            probe("checkin:text", &r);
            let pics: Vec<(Value, String)> = e["pics"].as_array().into_iter().flatten().filter_map(|x| Some((x.clone(), crate::seen::path(&self.be.cfg.state_dir, str_of(&e, "sid"), str_of(x, "id"))?.to_string_lossy().into_owned()))).collect();
            if !pics.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                    for (x, f) in &pics {
                        let k = x["w"].as_f64().unwrap_or(1.0).max(1.0) as f32 / x["h"].as_f64().unwrap_or(1.0).max(1.0) as f32;
                        let r = attachui::thumb(ui, &json!({"small": f, "name": x["name"]}), egui::vec2((132.0 * k).clamp(88.0, 260.0), 132.0));
                        probe("checkin:pic", &r);
                        if r.clicked() {
                            show = Some(json!({"id": "", "kind": "picture", "name": x["name"], "path": f}));
                        }
                    }
                });
            }
            let next = str_of(&e, "next");
            let more = [str_of(&e, "tests").to_string(), if next.is_empty() { String::new() } else { format!("Next: {}", next) }].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
            if !more.is_empty() {
                ui.add(egui::Label::new(RichText::new(more).font(sans(12.5)).color(MUTED())).wrap());
            }
            if checkin::held(p) {
                ui.label(RichText::new("The team rests until you answer").font(sans(12.5)).color(WAIT()));
            }
            if let Some((_, t)) = self.checkin.text.get_mut(&eid) {
                let r = ui.add(egui::TextEdit::multiline(t).desired_rows(2).desired_width(f32::INFINITY).font(sans(13.5)).char_limit(4000).hint_text("What should be different?"));
                probe("checkin:box", &r);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                match self.checkin.text.get(&eid).cloned() {
                    None => {
                        let b = button(ui, free, "Good");
                        probe("checkin:good", &b);
                        if b.clicked() {
                            say = Some((rev, "Good".into()));
                        }
                        let b = button(ui, free, "Change this").on_hover_text("Write what should be different. The architect gets it in the middle of its work");
                        probe("checkin:change", &b);
                        if b.clicked() {
                            self.checkin.text.insert(eid.clone(), (rev, String::new()));
                        }
                    }
                    Some((rev, t)) => {
                        let b = primary(ui, free && !t.trim().is_empty(), "Send");
                        probe("checkin:send", &b);
                        if b.clicked() {
                            say = Some((rev, t.trim().to_string()));
                        }
                        let b = button(ui, true, "Cancel");
                        probe("checkin:cancel", &b);
                        if b.clicked() {
                            self.checkin.text.remove(&eid);
                        }
                    }
                }
            });
        });
        probe("checkin", &r.response);
        if let Some(f) = show {
            self.large = Some(f);
        }
        if let Some((rev, t)) = say {
            // (to begin an architect's turn can take seconds)
            self.checkin.busy.insert(eid.clone());
            self.op(Op::Proj(POp::Tried { eid: eid.clone(), good: t == "Good" }), move |be| be.esc_answer(&pid, &eid, Some(rev), &t, "owner"));
        }
    }
    /// the answer to a card has arrived, or could not
    pub(super) fn checkin_done(&mut self, eid: &str, good: bool, r: Result<Value, String>) {
        self.checkin.busy.remove(eid);
        match r {
            Ok(_) => {
                self.checkin.text.remove(eid);
                let t = if good { "Noted" } else { "The architect has it" }.to_string();
                (self.toast_good, self.toast) = (t.clone(), Some((t, self.now() + 4.0)));
            }
            Err(x) => self.toast = Some((x, self.now() + 8.0)),
        }
    }
    /// what stands in the open box
    pub(super) fn ut_checkin_text(&self) -> String {
        self.checkin.text.values().next().map(|x| x.1.clone()).unwrap_or_default()
    }
    /// among the project's settings
    pub(super) fn checkin_row(&mut self, ui: &mut Ui, p: &Value) {
        let (pid, on) = (str_of(p, "id").to_string(), checkin::waits(p));
        let mut press = false;
        setting(
            ui,
            "Something to try",
            "Shows you a card when a step is done that you can try, here and on the phone.",
            "On: the team finishes what it has in hand and waits for your answer. Off: it goes on, and hears of a change you want in the middle of its work.",
            |ui| {
                let b = toggle(ui, on, "Wait for my answer");
                probe("checkin:switch", &b);
                press = b.clicked();
            },
        );
        if press && let Err(e) = self.be.project_checkin_wait(&pid, !on) {
            self.toast = Some((e, self.now() + 8.0));
        }
    }
}
