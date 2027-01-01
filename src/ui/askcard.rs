// The card of a question with answers to tap (question.rs): in the chat, and among what waits for the owner. One answer is one press;
// where several may be chosen they are ticked first. Below stand the owner's own words and "You decide".
use super::convo::{Action, Approval, Rc};
use super::theme::*;
use super::uitest::probe;
use crate::util::*;
use eframe::egui::{self, Align, Key, Layout, RichText, TextEdit, Ui};
use serde_json::json;

/// what was ticked and written on a card that is not answered yet
#[derive(Clone, Default)]
struct Draft {
    picks: Vec<u64>,
    words: String,
}

/// a question that is answered: it stays in the chat
pub fn answered(ui: &mut Ui, id: &str, q: &str, a: &str) {
    let r = egui::Frame::new().inner_margin(pad4(PAD, 0.0, TIGHT, TIGHT)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = HAIR;
        ui.add(egui::Label::new(RichText::new(q).font(sans(13.5)).color(MUTED())).wrap());
        ui.add(egui::Label::new(RichText::new(a).font(bold(14.0)).color(TEXT())).wrap());
    }).response;
    ui.painter().rect_filled(egui::Rect::from_min_max(r.rect.left_top(), egui::pos2(r.rect.left() + HAIR, r.rect.bottom())), 0.0, alpha(ACCENT(), 0.6));
    probe(&format!("asked:{}", id), &r);
}

pub fn render(ui: &mut Ui, rc: &mut Rc, a: &Approval) {
    let busy = rc.busy_approvals.contains(&a.req_id);
    let id = egui::Id::unique(("ask-card", &a.req_id));
    let mut d: Draft = ui.data(|m| m.get_temp(id)).unwrap_or_default();
    let several = a.input["several"] == json!(true);
    let l = a.input["choices"].as_array().cloned().unwrap_or_default();
    let (mut go, mut you) = (false, false);
    super::convo::ask_card(false, WAIT()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = GAP;
        let r = ui.add(egui::Label::new(RichText::new(str_of(&a.input, "question")).font(display(15.5)).color(TEXT())).wrap());
        probe(&format!("ask:{}", a.req_id), &r);
        let bare = l.iter().all(|c| str_of(c, "note").is_empty());
        let one = |ui: &mut Ui, i: usize, d: &mut Draft, go: &mut bool| {
            let t = str_of(&l[i], "label");
            let r = if several {
                let mut on = d.picks.contains(&(i as u64));
                let r = ui.add_enabled(!busy, egui::Checkbox::new(&mut on, RichText::new(t).font(bold(13.5)).color(TEXT())));
                if r.changed() {
                    d.picks.retain(|p| *p != i as u64);
                    if on {
                        d.picks.push(i as u64);
                    }
                }
                r
            } else {
                // (the first one is the model's own pick)
                let r = if i == 0 { primary(ui, !busy, t) } else { button(ui, !busy, t) };
                if r.clicked() {
                    d.picks = vec![i as u64];
                    *go = true;
                }
                r
            };
            probe(&format!("ask:{}:{}", a.req_id, i), &r);
        };
        if bare {
            ui.horizontal_wrapped(|ui| (0..l.len()).for_each(|i| one(ui, i, &mut d, &mut go)));
        } else {
            for i in 0..l.len() {
                ui.horizontal(|ui| {
                    one(ui, i, &mut d, &mut go);
                    ui.add(egui::Label::new(RichText::new(str_of(&l[i], "note")).font(sans(13.0)).color(MUTED())).wrap());
                });
            }
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let w = (ui.available_width() - 190.0).clamp(120.0, 420.0);
            let e = ui.add_enabled(!busy, TextEdit::singleline(&mut d.words).id(id.with("words")).hint_text(if several { "Add something" } else { "Something else" }).margin(pad(PAD, TIGHT)).desired_width(w));
            probe(&format!("askwords:{}", a.req_id), &e);
            let ready = !d.words.trim().is_empty() || !d.picks.is_empty();
            let s = button(ui, !busy && ready, "Send");
            probe(&format!("asksend:{}", a.req_id), &s);
            go |= s.clicked() || ready && e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let y = button(ui, !busy, "You decide");
            probe(&format!("askyou:{}", a.req_id), &y);
            if y.on_hover_text("The model chooses, and says what it chose").clicked() {
                (go, you) = (true, true);
            }
        });
    });
    if go && !busy {
        rc.actions.push(Action::Answer { req_id: a.req_id.clone(), a: if you { json!({"picks": [], "words": ""}) } else { json!({"picks": d.picks, "words": d.words.trim()}) } });
        if !several {
            d.picks.clear();
        }
    }
    // (kept until the card goes: an answer can be refused, and then what was written is still there)
    ui.data_mut(|m| m.insert_temp(id, d));
}
