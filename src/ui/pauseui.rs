// Pausing a project (pause.rs) in the window: the button in the project's head with its two ways, and the line that says a project is
// paused, with Resume, on each of its pages and in its chats
use super::pickui::{flyout, free_row};
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::pause;
use crate::util::{group, now_ms, str_of};
use eframe::egui::{self, Align, Frame, Label, Layout, RichText, TextEdit, Ui};
use serde_json::Value;

#[derive(Default)]
pub struct PauseUi {
    /// the project whose panel is open
    pub open: Option<String>,
    /// when it is to go on by itself, as somebody wrote it
    pub until: String,
    pub wrong: Option<String>,
}
const WAYS: [(bool, &str, &str, &str); 2] = [
    (false, "pause:step", "After this step", "The team finishes what it has in hand and starts nothing new."),
    (true, "pause:now", "Right away", "Models stop where they are, and programs they started end. Their work is kept, and they carry on from there."),
];

impl App {
    pub(super) fn pause_do(&mut self, pid: &str, now: bool) {
        let t = self.pj.pause.until.trim().to_string();
        let until = if t.is_empty() { None } else {
            match pause::moment(&t, now_ms()) {
                Ok(m) => Some(m),
                Err(e) => {
                    self.pj.pause.wrong = Some(e);
                    return;
                }
            }
        };
        self.pj.pause = PauseUi::default();
        let p = pid.to_string();
        self.op(Op::Proj(POp::Paused { pid: p.clone() }), move |be| be.project_pause(&p, now, until));
    }
    pub(super) fn pause_end(&mut self, pid: &str) {
        let p = pid.to_string();
        self.op(Op::Proj(POp::Paused { pid: p.clone() }), move |be| be.project_resume(&p));
    }
    /// in the project's head
    pub(super) fn pause_button(&mut self, ui: &mut Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        if pause::is(p) {
            self.pj.pause.open = None;
            return;
        }
        let b = button(ui, true, "Pause").on_hover_text("Let the team of this project rest. Nothing is lost, and it carries on when you press Resume");
        probe("projpause", &b);
        if b.clicked() {
            let open = self.pj.pause.open.as_deref() != Some(pid.as_str());
            self.pj.pause = PauseUi { open: open.then(|| pid.clone()), ..Default::default() };
        }
        let open = self.pj.pause.open.as_deref() == Some(pid.as_str());
        let mut way = None;
        let close = flyout(ui.ctx(), egui::Id::new("pause-fly"), open, b.rect, 380.0, |ui| {
            for (now, key, name, what) in WAYS {
                let r = free_row(ui, name, what, false);
                probe(key, &r);
                if r.clicked() {
                    way = Some(now);
                }
            }
            ui.add_space(TIGHT);
            Frame::new().inner_margin(pad(PAD, TIGHT)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new("Carry on by itself at").font(sans(13.0)));
                let e = ui.add(TextEdit::singleline(&mut self.pj.pause.until).hint_text("11:30, or tomorrow at 9").char_limit(60).desired_width(f32::INFINITY).font(sans(13.5)));
                probe("pause:until", &e);
                if e.changed() {
                    self.pj.pause.wrong = None;
                }
                match &self.pj.pause.wrong {
                    Some(w) => ui.add(Label::new(RichText::new(w).font(sans(12.0)).color(ERR_TEXT())).wrap()),
                    None => muted(ui, "Leave it empty to carry on when you press Resume.", 12.0),
                };
            });
        });
        if let Some(now) = way {
            self.pause_do(&pid, now);
        } else if close {
            self.pj.pause = PauseUi::default();
        }
    }
    /// how many of its workers still finish their step
    fn pause_left(p: &Value) -> usize {
        p["subs"].as_array().into_iter().flatten().filter(|s| matches!(str_of(s, "status"), "working" | "waiting") && str_of(s, "kind") != "dispatch").count()
    }
    /// the line on a page or a chat of a project that is paused
    pub(super) fn pause_strip(&mut self, ui: &mut Ui, pid: &str) {
        let Some(p) = self.proj(pid).filter(|p| pause::is(p)).cloned() else { return };
        let left = App::pause_left(&p);
        let at_once = p["paused"]["now"] == serde_json::json!(true);
        let (mut on, mut now) = (false, false);
        let r = Frame::new().fill(BG3()).corner_radius(BOX).inner_margin(pad(PAD, GAP)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                icon(ui, ic::PAUSE, 13.0, TEXT());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = primary(ui, true, "Resume").on_hover_text("The team carries on where it stopped");
                    probe("pause:resume", &b);
                    on = b.clicked();
                    if left > 0 && !at_once {
                        let b = button(ui, true, "Stop now").on_hover_text("Do not wait for the step: models stop where they are, and carry on from there later");
                        probe("pause:stopnow", &b);
                        now = b.clicked();
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let mut t = pause::say(&p, now_ms());
                        if left > 0 {
                            t.push_str(&match (left, at_once) {
                                (n, true) => format!(" {} still to stop.", group(n as u64)),
                                (1, _) => " One model finishes its step.".into(),
                                (n, _) => format!(" {} models finish their step.", group(n as u64)),
                            });
                        }
                        ui.add(Label::new(RichText::new(t).font(sans(13.5))).truncate());
                    });
                });
            });
        });
        probe("pausestrip", &r.response);
        ui.add_space(GAP);
        if on {
            self.pause_end(pid);
        }
        if now {
            let (p, until) = (pid.to_string(), p["paused"]["until"].as_u64());
            self.op(Op::Proj(POp::Paused { pid: p.clone() }), move |be| be.project_pause(&p, true, until));
        }
    }
}
