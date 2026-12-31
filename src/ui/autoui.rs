// The team that sets itself up, in the window (autoteam.rs): the choice between Quick, Good and Best, the switch on the Team page, and
// what the architect changed, in the chat and on that page, with the way back.
use super::convo::{Action, Rc};
use super::projui::{POp, Tab};
use super::uitest::probe;
use super::{App, Op, theme::*};
use crate::autoteam::{self, Aim};
use crate::util::*;
use eframe::egui::{self, Label, RichText, Ui};
use serde_json::{Value, json};

/// Quick, Good or Best, with what the chosen one means under it
pub(super) fn aim_pick(ui: &mut Ui, key: &str, aim: &mut Aim) -> bool {
    let was = *aim;
    seg(ui, |ui| {
        for a in Aim::ALL {
            let b = seg_btn(ui, *aim == a, a.title(), None);
            probe(&format!("{}:{}", key, a.word()), &b);
            if b.on_hover_text(a.say()).clicked() {
                *aim = a;
            }
        }
    });
    was != *aim
}
fn last_key(sid: &str) -> egui::Id {
    egui::Id::new(("team-last", sid.to_string()))
}
/// what the architect made of its team: under its words in the chat
pub(super) fn team(ui: &mut Ui, rc: &mut Rc, tool: &str, (id, first, why, lines): (String, bool, String, Vec<String>)) {
    let key = egui::Id::new(("team-undone", tool.to_string()));
    let last = ui.data(|d| d.get_temp::<String>(last_key(rc.sid))).is_some_and(|l| l == id);
    let gone = !last && ui.data(|d| d.get_temp::<bool>(key)).unwrap_or(false);
    let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, PAD as i8)).show(ui, |ui| {
        ui.set_width(ui.available_width().min(620.0));
        ui.spacing_mut().item_spacing.y = TIGHT;
        let col = if gone { MUTED() } else { TEXT() };
        ui.label(RichText::new(if gone { "Taken back" } else if first { "Its team" } else { "It changed its team" }).font(sans(12.5)).color(MUTED()));
        ui.add(Label::new(RichText::new(&why).font(bold(14.0)).color(col)).wrap());
        for (n, l) in lines.iter().enumerate() {
            let r = ui.add(Label::new(RichText::new(l).font(sans(13.5)).color(col)).wrap());
            probe(&format!("team:{}:{}", id, n), &r);
        }
        if !gone {
            ui.horizontal(|ui| {
                let b = button(ui, true, "Change");
                probe(&format!("team:change:{}", id), &b);
                if b.on_hover_text("Opens the Team page. What you set there stays as you set it").clicked() {
                    rc.actions.push(Action::Team);
                }
                if last {
                    let b = button(ui, true, "Undo");
                    probe(&format!("team:undo:{}", id), &b);
                    if b.on_hover_text("Brings back the team and the test command from before").clicked() {
                        ui.data_mut(|d| d.insert_temp(key, true));
                        rc.actions.push(Action::Unteam { id: id.clone() });
                    }
                }
            });
        }
    });
    probe(&format!("team:{}", id), &r.response);
    ui.add_space(TIGHT);
}
/// so many lines of a long brief stand in the chat at first
const SHOWN: usize = 9;
/// what the thing will be, as the architect wrote it down: in sight, and the person changes it where the brief stands
pub(super) fn brief(ui: &mut Ui, rc: &mut Rc, tool: &str, (first, lines, tries): crate::fillin::Kept) {
    // (a long one shows how it begins; what is left is one press away)
    let id = egui::Id::new(("brief-all", tool));
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let most = if open || lines.len() <= SHOWN + 3 { lines.len() } else { SHOWN };
    let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, PAD as i8)).show(ui, |ui| {
        ui.set_width(ui.available_width().min(620.0));
        ui.spacing_mut().item_spacing.y = TIGHT;
        ui.label(RichText::new(if first { "What it will be" } else { "What it will be now" }).font(sans(12.5)).color(MUTED()));
        for (n, (l, head)) in lines.iter().take(most).enumerate() {
            if *head && n > 0 {
                ui.add_space(TIGHT);
            }
            ui.add(Label::new(RichText::new(l).font(if *head { bold(13.5) } else { sans(13.5) }).color(TEXT())).wrap());
        }
        if lines.len() > SHOWN + 3 {
            let b = button(ui, true, if open { "Show less" } else { "Show all of it" });
            probe(&format!("brief:all:{}", tool), &b);
            if b.clicked() {
                ui.data_mut(|d| d.insert_temp(id, !open));
            }
        }
        if !tries.is_empty() {
            ui.add_space(TIGHT);
            ui.label(RichText::new("How you see that it works").font(sans(12.5)).color(MUTED()));
            for (n, l) in tries.iter().enumerate() {
                ui.add(Label::new(RichText::new(format!("{}. {}", n + 1, l)).font(sans(13.5)).color(TEXT())).wrap());
            }
        }
        let b = button(ui, true, "Change");
        probe(&format!("brief:change:{}", tool), &b);
        if b.on_hover_text("Opens the brief. Once you change it there it is yours, and models only propose changes").clicked() {
            rc.actions.push(Action::Brief);
        }
    });
    probe(&format!("brief:{}", tool), &r.response);
    ui.add_space(TIGHT);
}
impl App {
    /// which change of the team can still be taken back: the chat of the project asks for it
    pub(super) fn team_last(&self, ctx: &egui::Context, sid: &str) {
        let pid = self.sessions.iter().find(|r| str_of(r, "id") == sid).map(|r| str_of(r, "project")).unwrap_or("");
        let id = self.proj(pid).map(|p| str_of(&p["auto"]["last"], "id").to_string()).unwrap_or_default();
        ctx.data_mut(|d| d.insert_temp(last_key(sid), id));
    }
    pub(super) fn team_act(&mut self, sid: &str, undo: Option<String>) {
        let pid = self.sessions.iter().find(|r| str_of(r, "id") == sid).map(|r| str_of(r, "project").to_string()).unwrap_or_default();
        if pid.is_empty() {
            return;
        }
        match undo {
            Some(id) => self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.team_undo(&pid, &id)),
            None => {
                self.select(&pid);
                self.open_tab(&pid, Tab::Team);
            }
        }
    }
    pub(super) fn brief_act(&mut self, sid: &str) {
        let pid = self.sessions.iter().find(|r| str_of(r, "id") == sid).map(|r| str_of(r, "project").to_string()).unwrap_or_default();
        if !pid.is_empty() {
            self.select(&pid);
            self.open_tab(&pid, Tab::Memory);
        }
    }
    /// on the Team page: may the architect set up the team, and how much may it cost
    pub(super) fn auto_section(&mut self, ui: &mut Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let on = autoteam::on(p);
        setting(ui, "The architect sets up the team", "On: it picks the roles, their models and the test command, and changes them while it works.",
            "It can only use models of the companies this project may use already, never a paid service, another PC or the cloud. What you set yourself on this page stays as you set it, and a role you remove does not come back.\n\nIn Manual and Edits you see the team first and press Start. In the other modes it starts at once, and you can undo it.\n\nOff: the team is yours alone.", |ui| {
            let b = toggle(ui, on, if on { "On" } else { "Off" });
            probe("team:auto", &b);
            if b.clicked() {
                let p2 = pid.clone();
                self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.project_auto(&p2, Some(!on), None));
            }
        });
        if on {
            let mut aim = Aim::of(p);
            setting(ui, "How much it may use", "", "", |ui| {
                // (in a row, with what the chosen one means in sight)
                let (now, picked) = (aim, ui.horizontal_wrapped(|ui| aim_pick(ui, "team:aim", &mut aim)).inner);
                muted(ui, now.say(), 12.0);
                if picked {
                    let p2 = pid.clone();
                    self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.project_auto(&p2, None, Some(aim.word())));
                }
            });
            let last = p["auto"]["last"].clone();
            if last.is_object() {
                let lines: Vec<&str> = last["lines"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                setting(ui, "Its last change", "", "", |ui| {
                    muted(ui, format!("{}: {}.", ago(last["at"].as_u64().unwrap_or(0)), lines.join("; ").trim_end_matches('.')), 12.0);
                    let b = button(ui, true, "Undo");
                    probe("team:undo", &b);
                    if b.on_hover_text("Brings back the team and the test command from before").clicked() {
                        let (p2, id) = (pid.clone(), str_of(&last, "id").to_string());
                        self.op(Op::Proj(POp::Saved { pid: pid.clone(), roles: None }), move |be| be.team_undo(&p2, &id));
                    }
                });
            }
        }
        ui.add_space(GAP);
    }
}
/// under a role on that page: who set it
pub(super) fn whose(ui: &mut Ui, p: &Value, i: usize, r: &Value) {
    if !autoteam::on(p) || r["new"] == json!(true) {
        return;
    }
    let t = if autoteam::by_hand(r) { "Set by you, so the architect leaves it as it is.".to_string() } else { format!("Set by the architect{}{}", if str_of(r, "why").is_empty() { "." } else { ": " }, str_of(r, "why")) };
    let l = ui.add(Label::new(RichText::new(t).font(sans(12.0)).color(MUTED())).wrap());
    probe(&format!("role:{}:whose", i), &l);
}
