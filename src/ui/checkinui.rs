// The card of a step that can be tried (checkin.rs): under "For you", on the project's first page, and the switch among its settings.
// What can be opened has "Open it" and the steps to try, and keeps a line on that page once the card is answered
use super::theme::*;
use super::uitest::probe;
use super::projui::POp;
use super::{App, Op, attachui};
use crate::checkin;
use crate::util::*;
use eframe::egui::{self, Frame, RichText, Ui};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// so many steps stand on a card without a press
const STEPS: usize = 4;

#[derive(Default)]
pub struct Checkins {
    /// what the person writes, per card, and which of its words that is about. An entry = its box is open
    text: HashMap<String, (u64, String)>,
    /// the cards whose answer is on its way
    busy: HashSet<String>,
    /// the cards whose steps all stand there
    steps: HashSet<String>,
}

/// one of its pictures, to be shown large (attachui.rs)
fn look(x: &Value, f: &str) -> Value {
    json!({"id": "", "kind": "picture", "name": x["name"], "path": f})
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
        let mut open = false;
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
            let pics = self.checkin_pics(&e);
            if !pics.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                    for (x, f) in &pics {
                        let k = x["w"].as_f64().unwrap_or(1.0).max(1.0) as f32 / x["h"].as_f64().unwrap_or(1.0).max(1.0) as f32;
                        let r = attachui::thumb(ui, &json!({"small": f, "name": x["name"]}), egui::vec2((132.0 * k).clamp(88.0, 260.0), 132.0));
                        probe("checkin:pic", &r);
                        if r.clicked() {
                            show = Some(look(x, f));
                        }
                    }
                });
            }
            let tries: Vec<&str> = e["try"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).collect();
            if !tries.is_empty() {
                // (a few are read at a glance; more of them only when somebody wants them)
                let all = tries.len() <= STEPS || self.checkin.steps.contains(&eid);
                ui.label(RichText::new("How you see that it works").font(sans(12.5)).color(MUTED()));
                ui.scope(|ui| {
                    ui.spacing_mut().item_spacing.y = TIGHT;
                    for (n, t) in tries.iter().enumerate().take(if all { tries.len() } else { STEPS - 1 }) {
                        ui.add(egui::Label::new(RichText::new(format!("{}. {}", n + 1, t)).font(sans(13.5)).color(TEXT())).wrap());
                    }
                });
                if !all {
                    let b = button(ui, true, &format!("{} more", tries.len() - STEPS + 1));
                    probe("checkin:steps", &b);
                    if b.clicked() {
                        self.checkin.steps.insert(eid.clone());
                    }
                }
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
                        if e["file"].is_string() {
                            let b = primary(ui, true, "Open it").on_hover_text("Opens it in your browser");
                            probe("checkin:open", &b);
                            open = b.clicked();
                        }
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
            self.large_with = self.checkin_pics(&e).iter().map(|(x, f)| look(x, f)).collect();
            self.large = Some(f);
        }
        if open {
            let pid = pid.clone();
            self.op(Op::Alert, move |be| be.checkin_open(&pid));
        }
        if let Some((rev, t)) = say {
            // (to begin an architect's turn can take seconds)
            self.checkin.busy.insert(eid.clone());
            self.op(Op::Proj(POp::Tried { eid: eid.clone(), good: t == "Good" }), move |be| be.esc_answer(&pid, &eid, Some(rev), &t, "owner"));
        }
    }
    /// its pictures: (what is known of one, where it lies)
    fn checkin_pics(&self, e: &Value) -> Vec<(Value, String)> {
        let at = |x: &Value| Some(crate::seen::path(&self.be.cfg.state_dir, str_of(e, "sid"), str_of(x, "id"))?.to_string_lossy().into_owned());
        e["pics"].as_array().into_iter().flatten().filter_map(|x| Some((x.clone(), at(x)?))).collect()
    }
    /// the last thing that could be opened, once its card is answered: a line on the project's page
    pub(super) fn checkin_kept(&mut self, ui: &mut Ui, p: &Value) {
        let Some(e) = checkin::last(p).filter(|e| !e["answer"].is_null()).cloned() else { return };
        let pid = str_of(p, "id").to_string();
        let pic = self.checkin_pics(&e).into_iter().next();
        let r = Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(pad(PAD, GAP)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = PAD;
                if let Some((x, f)) = &pic {
                    let r = attachui::thumb(ui, &json!({"small": f, "name": x["name"]}), egui::vec2(72.0, 48.0));
                    if r.clicked() {
                        self.large_with = self.checkin_pics(&e).iter().map(|(x, f)| look(x, f)).collect();
                        self.large = Some(look(x, f));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = button(ui, true, "Open it").on_hover_text("Opens it in your browser");
                    probe("checkin:again", &b);
                    if b.clicked() {
                        let pid = pid.clone();
                        self.op(Op::Alert, move |be| be.checkin_open(&pid));
                    }
                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = TIGHT;
                        ui.add(egui::Label::new(RichText::new(str_of(&e, "text")).font(sans(14.0)).color(TEXT())).truncate());
                        muted(ui, format!("Made {}", ago(e["at"].as_u64().unwrap_or(0))), 12.5);
                    });
                });
            });
        });
        probe("checkin:kept", &r.response);
        ui.add_space(GAP);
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
