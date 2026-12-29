// Which of Devin's models stand in Vabrik's menus: a line under Devin on the Setup page, and the whole list of the account behind its
// button (devin.rs). Cognition's own are in from the start.
use super::setupui::tick_line;
use super::theme::*;
use super::uitest::probe;
use super::App;
use crate::util::str_of;
use eframe::egui::{self, Align, Layout, TextEdit};
use serde_json::{json, Value};

/// more than this are looked for by name
const FEW: usize = 6;

#[derive(Default)]
pub struct DevinUi {
    pub open: bool,
    pub find: String,
    pub msg: Option<String>,
}

fn about(m: &Value) -> String {
    let k = m["context"].as_u64().unwrap_or(0) / 1000;
    let room = if k >= 1000 { "1 million tokens of memory".to_string() } else { format!("{},000 tokens of memory", k) };
    let l: Vec<&str> = m["levels"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    match (l.first(), l.last()) {
        (Some(a), Some(b)) if a != b => format!("{}, effort from {} to {}", room, a, b),
        _ => room,
    }
}

impl App {
    pub(super) fn devin_lines(&mut self, ui: &mut egui::Ui) {
        let l = self.be.devin_models_view();
        let is = |m: &Value| m["on"] == json!(true);
        let on: Vec<&str> = l.iter().filter(|m| is(m)).map(|m| str_of(m, "label")).collect();
        let mut turn = false;
        let open = self.pj.devin.open;
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = button(ui, !l.is_empty(), if open { "Close" } else { "Choose models" });
                probe("devin:choose", &b);
                turn = b.on_hover_text("Choose which models of your Devin account Vabrik offers in its menus").clicked();
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let t = if on.is_empty() { "Its program has not named its models yet.".to_string() } else { format!("In your menus: {}", on.join(", ")) };
                    let r = ui.add(egui::Label::new(egui::RichText::new(t).font(sans(12.5)).color(MUTED())).truncate());
                    probe("devin:in", &r);
                });
            });
        });
        if turn {
            self.pj.devin = DevinUi { open: !open, ..Default::default() };
        }
        if !self.pj.devin.open {
            return;
        }
        ui.add_space(TIGHT);
        let w = ui.available_width();
        let e = ui.add(TextEdit::singleline(&mut self.pj.devin.find).hint_text(format!("Find one of {}", l.len())).margin(pad(PAD, TIGHT)).desired_width(w));
        probe("devin:find", &e);
        let f = self.pj.devin.find.trim().to_lowercase();
        // (what is ticked stays in sight)
        let (ticked, rest): (Vec<&Value>, Vec<&Value>) = l.iter().filter(|m| is(m) || f.is_empty() || str_of(m, "label").to_lowercase().contains(&f)).partition(|m| is(m));
        let mut go: Option<(String, bool)> = None;
        for m in ticked.iter().chain(rest.iter().take(FEW)) {
            if tick_line(ui, &format!("devinmodel:{}", str_of(m, "id")), is(m), str_of(m, "label"), &about(m), str_of(m, "cost")) {
                go = Some((str_of(m, "id").into(), !is(m)));
            }
        }
        if rest.len() > FEW {
            muted(ui, format!("{} more: type a part of the name.", rest.len() - FEW), 12.5);
        } else if rest.is_empty() && !f.is_empty() {
            muted(ui, "No other model has this in its name.", 12.5);
        }
        muted(ui, "What a model costs your plan is Devin's own word for it.", 12.5);
        if let Some(t) = &self.pj.devin.msg {
            let r = ui.scope(|ui| notice(ui, "error", None, t, &[])).response;
            probe("devin:why", &r);
        }
        if let Some((id, on)) = go {
            self.pj.devin.msg = self.be.devin_tick(&id, on).err();
        }
    }
}
