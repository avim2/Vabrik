// The panel at the right that the meter in the top bar opens: what fills the model's memory of this chat (its context), the biggest
// pieces in it, when older messages are summed up by themselves, and "Compact now". The counting: src\context.rs.
use super::{theme::*, uitest::probe, App, Op};
use crate::util::{group, str_of};
use eframe::egui::{self, vec2, Align, Color32, Frame, Layout, Rect, RichText, Sense, Stroke};
use serde_json::{json, Value};

pub const WIDTH: f32 = 316.0;

#[derive(Default)]
pub struct RoomUi {
    pub open: bool,
    /// the chat the numbers belong to
    pub sid: String,
    pub view: Option<Result<Value, String>>,
    /// they are out of date
    pub due: bool,
    asked: bool,
    /// what the owner wants to stay in it
    words: String,
    /// a cap of their own, as they write it
    cap: String,
    /// why the last one was not taken
    cap_why: String,
}

impl App {
    /// the panel opens or closes
    pub(super) fn room_toggle(&mut self, open: Option<bool>) {
        self.room.open = open.unwrap_or(!self.room.open);
        self.room.due = self.room.open;
        if self.room.open {
            self.folderp.open = false;
        }
    }
    fn room_shown(&self) -> bool {
        self.room.open && self.cur_session().is_some() && !self.cur_research()
    }
    pub(super) fn on_room(&mut self, sid: &str, r: Result<Value, String>) {
        self.room.asked = false;
        if self.room.sid == sid {
            self.room.view = Some(r);
        }
    }
    /// sum up the older messages of the open chat; `keep`: what must stay in it
    pub(super) fn room_compact(&mut self, keep: &str) {
        let Some(sid) = self.cur_session() else { return };
        let keep = keep.to_string();
        if let Some(c) = self.convs.get_mut(&sid) {
            c.room = true;
        }
        self.op(Op::Compacted { sid: sid.clone() }, move |be| be.session_compact(&sid, &keep));
    }
    /// inside the sheet where there is room beside the chat, else over it
    pub(super) fn room_panel(&mut self, ui: &mut egui::Ui) {
        if !self.room_shown() {
            return;
        }
        let sid = self.cur_session().unwrap_or_default();
        if self.room.sid != sid {
            self.room.sid = sid.clone();
            self.room.view = None;
            self.room.due = true;
            self.room.cap_why.clear();
            // (what was typed was meant for the chat before)
            self.room.cap.clear();
            self.room.words.clear();
        }
        if self.room.due && !self.room.asked {
            (self.room.due, self.room.asked) = (false, true);
            let id = sid.clone();
            self.op(Op::Room { sid }, move |be| be.context_view(&id));
        }
        let all = ui.available_rect_before_wrap();
        if all.width() > WIDTH + 480.0 {
            egui::Panel::right("room").exact_size(WIDTH).resizable(false).show_separator_line(false).frame(Frame::new()).show(ui, |ui| {
                let r = ui.max_rect();
                super::uitest::probe_at("room:panel", r);
                ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, LINE()));
                self.room_in(ui);
            });
        }
    }
    pub(super) fn room_over(&mut self, ctx: &egui::Context, sheet: Rect) {
        if !self.room_shown() || sheet.width() > WIDTH + 480.0 {
            return;
        }
        let w = WIDTH.min(sheet.width() - 24.0);
        let at = Rect::from_min_max(egui::pos2(sheet.right() - w, sheet.top()), sheet.max);
        egui::Area::new(egui::Id::new("room-over")).order(egui::Order::Middle).constrain(false).fixed_pos(at.min).show(ctx, |ui| {
            super::pointer::ground(ui.interact(at, egui::Id::new("room-ground"), Sense::click()));
            super::uitest::probe_at("room:panel", at);
            ui.painter().rect(at, BOX, BG(), Stroke::new(1.0, LINE()), egui::StrokeKind::Inside);
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::top_down(Align::Min)));
            self.room_in(&mut u);
        });
    }
    fn room_in(&mut self, ui: &mut egui::Ui) {
        Frame::new().inner_margin(pad4(WIDE, WIDE, PAD, GAP)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Context").font(display(17.0)).color(TEXT()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_button(ui, true, ic::CLOSE, false, "Close");
                    probe("room:close", &b);
                    if b.clicked() {
                        self.room.open = false;
                    }
                });
            });
            egui::ScrollArea::vertical().id_salt("room-scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 6.0);
                ui.spacing_mut().item_spacing.y = TIGHT;
                let v = match self.room.view.clone() {
                    None => {
                        muted(ui, "Counting...", 12.5);
                        return;
                    }
                    Some(Err(e)) => {
                        muted(ui, e, 12.5);
                        return;
                    }
                    Some(Ok(v)) => v,
                };
                self.room_parts(ui, &v);
                self.room_level(ui, &v);
                ui.add_space(GAP);
            });
        });
    }
    fn room_parts(&mut self, ui: &mut egui::Ui, v: &Value) {
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        let (total, window) = (n("total"), n("window").max(1));
        let share = total as f32 / window as f32;
        muted(ui, "Everything the model reads with each message in this chat.", 12.0);
        ui.add_space(TIGHT);
        let r = ui.label(RichText::new(format!("{} of {} tokens", group(total), group(window))).font(din(15.0)).color(TEXT()));
        probe("room:total", &r);
        // full so far, and the mark where it will be summed up
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        let line = Rect::from_center_size(bar.center(), vec2(bar.width(), 6.0));
        let p = ui.painter();
        p.rect_filled(line, line.height() / 2.0, MENU_HOVER());
        p.rect_filled(Rect::from_min_size(line.min, vec2((line.width() * share.clamp(0.0, 1.0)).max(4.0), 6.0)), line.height() / 2.0, full_colour(share));
        let level = n("at") as f32 / 100.0;
        if v["can"] == json!(true) && v["auto"] == json!(true) && v["chosen"] == json!(true) {
            let x = line.left() + line.width() * level;
            p.line_segment([egui::pos2(x, bar.top()), egui::pos2(x, bar.bottom())], Stroke::new(1.5, TEXT()));
        }
        muted(ui, format!("{:.0}% full, {} free", share * 100.0, group(window.saturating_sub(total))), 12.0);
        ui.add_space(GAP);
        let parts = v["parts"].as_array().cloned().unwrap_or_default();
        if parts.is_empty() {
            muted(ui, "Nothing has been said yet.", 12.5);
        }
        let most = parts.iter().filter_map(|p| p["tokens"].as_u64()).max().unwrap_or(1).max(1);
        for p in &parts {
            let t = p["tokens"].as_u64().unwrap_or(0);
            let r = self.room_row(ui, str_of(p, "name"), t, Some(t as f32 / most as f32));
            probe(&format!("room:{}", str_of(p, "key")), &r);
            if p["key"] == json!("setup") {
                r.on_hover_text("Instructions and tool descriptions that the model gets before your first message, from its maker's program or from Vabrik");
            }
        }
        let big = v["big"].as_array().cloned().unwrap_or_default();
        if !big.is_empty() {
            ui.add_space(GAP);
            eyebrow(ui, "Biggest pieces");
            for b in &big {
                self.room_row(ui, str_of(b, "t"), b["tokens"].as_u64().unwrap_or(0), None).on_hover_text(str_of(b, "t"));
            }
        }
        if n("times") > 0 {
            ui.add_space(TIGHT);
            muted(ui, if n("times") == 1 { "Older messages were summed up once.".to_string() } else { format!("Older messages were summed up {} times.", n("times")) }, 12.0);
        }
        ui.add_space(TIGHT);
        muted(ui, if v["known"] == json!(true) { "The total comes from the model. The parts are estimates." } else { "Estimates, until the model has answered." }, 11.5);
    }
    fn room_row(&mut self, ui: &mut egui::Ui, name: &str, tokens: u64, bar: Option<f32>) -> egui::Response {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if bar.is_some() { 25.0 } else { 20.0 }), Sense::hover());
        let p = ui.painter();
        let num = p.layout_no_wrap(group(tokens), din(12.5), MUTED());
        let g = one_line(p, name, sans(13.0), TEXT(), r.width() - num.size().x - 12.0);
        let y = r.top() + 10.0;
        p.galley(egui::pos2(r.right() - num.size().x, y - num.size().y / 2.0), num, MUTED());
        p.galley(egui::pos2(r.left(), y - g.size().y / 2.0), g, TEXT());
        if let Some(b) = bar {
            let line = Rect::from_min_size(egui::pos2(r.left(), r.bottom() - 4.0), vec2(r.width(), 3.0));
            p.rect_filled(line, line.height() / 2.0, MENU_HOVER());
            p.rect_filled(Rect::from_min_size(line.min, vec2((line.width() * b).max(3.0), 3.0)), line.height() / 2.0, ACCENT());
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{}: {} tokens", name, group(tokens))));
        resp
    }
    fn room_level(&mut self, ui: &mut egui::Ui, v: &Value) {
        ui.add_space(PAD);
        eyebrow(ui, "When it gets full");
        if v["can"] != json!(true) {
            muted(ui, format!("{}'s program sums up older messages by itself. This cannot be changed here.", crate::projects::provider_name(str_of(v, "maker"))), 12.5);
            return;
        }
        let (auto, at) = (v["auto"] == json!(true), v["at"].as_u64().unwrap_or(80) as u32);
        let mut set = None;
        let r = toggle(ui, auto, "Sum up older messages by itself").on_hover_text("For all chats. You still see every message; the model goes on from the summary");
        probe("room:auto", &r);
        if r.clicked() {
            set = Some((!auto, at));
        }
        if auto {
            ui.horizontal(|ui| {
                (ui.spacing_mut().item_spacing.x, ui.spacing_mut().button_padding.x) = (TIGHT, HAIR);
                let n = crate::context::LEVELS.len() as f32;
                let w = ((ui.available_width() - (n - 1.0) * TIGHT) / n).floor().min(44.0);
                for l in crate::context::LEVELS {
                    let on = l == at && v["chosen"] == json!(true);
                    let b = egui::Button::new(RichText::new(format!("{}%", l)).font(din(12.5)).color(if on { INK() } else { TEXT() })).min_size(vec2(w, 26.0));
                    let r = ui.add(if on { b.fill(PAPER()).stroke(Stroke::NONE) } else { b });
                    probe(&format!("room:at:{}", l), &r);
                    if r.clicked() {
                        set = Some((true, l));
                    }
                }
            });
            let t = if v["chosen"] == json!(true) {
                format!("As soon as a chat is {}% full. For all chats.", at)
            } else {
                "Now shortly before it is full, as each model's maker set it. Choose a level to do it earlier. For all chats.".to_string()
            };
            muted(ui, t, 12.0);
        } else {
            muted(ui, "Off: a full chat can only go on after \"Compact now\".", 12.0);
        }
        ui.add_space(GAP);
        self.room_now(ui);
        self.room_cap(ui, v);
        ui.add_space(PAD);
        eyebrow(ui, "While it works");
        let on = v["aside"] == json!(true);
        let r = toggle(ui, on, "Answer my messages at once").on_hover_text("For all chats. The model answers you and goes on with its work");
        probe("room:aside", &r);
        if r.clicked() {
            self.op(Op::RoomSet, move |be| be.aside_set(!on));
        }
        muted(ui, if on { "The model answers what you write while it works, from the whole chat, and goes on. A command that runs goes on in the background. If the model cannot hear you for 20 seconds, a short answer comes from the same model beside its work." } else { "A message you send while the model works waits until it is done. /btw still gets an answer at once." }, 12.0);
        ui.add_space(PAD);
        eyebrow(ui, "When it is done");
        let on = v["suggest"] == json!(true);
        let r = toggle(ui, on, "Suggest my next message").on_hover_text("For all chats. Nothing is ever sent by itself");
        probe("room:suggest", &r);
        if r.clicked() {
            self.op(Op::RoomSet, move |be| be.suggest_set(!on));
        }
        muted(ui, if on { "A likely next message appears in grey in the empty box. Press Tab to use it. Claude and Codex use a little of your plan for it, a model on this PC costs nothing." } else { "The empty box stays empty." }, 12.0);
        if let Some((auto, at)) = set {
            self.op(Op::RoomSet, move |be| be.context_set(auto, at));
        }
    }
    /// the most this chat may hold
    fn room_cap(&mut self, ui: &mut egui::Ui, v: &Value) {
        if v["canCap"] != json!(true) {
            return;
        }
        let (full, cap) = (v["full"].as_u64().unwrap_or(0), v["cap"].as_u64());
        ui.add_space(PAD);
        eyebrow(ui, "This chat holds at most");
        let mut l: Vec<u64> = v["steps"].as_array().into_iter().flatten().filter_map(Value::as_u64).collect();
        l.push(full);
        let mut set: Option<Option<u64>> = None;
        ui.horizontal_wrapped(|ui| {
            (ui.spacing_mut().item_spacing.x, ui.spacing_mut().button_padding.x) = (TIGHT, GAP);
            for n in l {
                let on = cap.unwrap_or(full) == n;
                let t = if n == full { format!("All {}", crate::context::short_of(n)) } else { crate::context::short_of(n) };
                let b = egui::Button::new(RichText::new(t).font(din(12.5)).color(if on { INK() } else { TEXT() })).min_size(vec2(0.0, 26.0));
                let r = ui.add(if on { b.fill(PAPER()).stroke(Stroke::NONE) } else { b });
                probe(&format!("room:cap:{}", if n == full { 0 } else { n }), &r);
                if r.clicked() {
                    set = Some((n != full).then_some(n));
                }
            }
        });
        let e = ui.add(egui::TextEdit::singleline(&mut self.room.cap).hint_text("Another number, like 150k").desired_width(200.0).font(sans(13.0)));
        probe("room:cap:own", &e);
        if e.changed() {
            self.room.cap_why.clear();
        }
        if e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !self.room.cap.trim().is_empty() {
            match crate::context::tokens_of(&self.room.cap) {
                Some(n) => {
                    set = Some(Some(n));
                    self.room.cap.clear();
                }
                None => self.room.cap_why = "Write a number of tokens, like 150k.".into(),
            }
        }
        if !self.room.cap_why.is_empty() {
            ui.label(RichText::new(&self.room.cap_why).font(sans(12.0)).color(WARN()));
        }
        let own = cap.filter(|n| !v["steps"].as_array().is_some_and(|a| a.contains(&json!(n))));
        muted(ui, match (own, str_of(v, "maker")) {
            (Some(n), _) => format!("Now {} tokens. Older messages are summed up before that.", group(n)),
            (None, "local") => "This is the most this model's setup on this PC allows. A lower limit is faster. Only for this chat.".to_string(),
            _ => "A lower limit uses less of your plan, because the whole context is read with every message. Only for this chat.".to_string(),
        }, 12.0);
        if let (Some(n), Some(sid)) = (set, self.cur_session()) {
            self.room.cap_why.clear();
            self.op(Op::RoomCap { sid: sid.clone() }, move |be| be.context_cap(&sid, n));
        }
    }
    /// a cap was set, or was more than the model holds: the panel says so where it was written
    pub(super) fn on_room_cap(&mut self, sid: &str, r: Result<Value, String>) {
        self.room.due = true;
        if let Err(e) = r {
            if self.room.sid == sid {
                self.room.cap_why = e;
            }
        }
    }
    /// "Compact now", with what must stay in it
    fn room_now(&mut self, ui: &mut egui::Ui) {
        let going = self.conv().is_some_and(|c| c.room);
        let busy = self.busy_here();
        let e = ui.add_enabled(!going, egui::TextEdit::singleline(&mut self.room.words).hint_text("What should the summary keep? (optional)").desired_width(ui.available_width()).font(sans(13.0)));
        probe("room:words", &e);
        let go = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            let b = button(ui, !going && !busy, if going { "Summing up..." } else { "Compact now" });
            probe("room:now", &b);
            if (b.clicked() || go) && !going && !busy {
                let w = std::mem::take(&mut self.room.words);
                self.room_compact(&w);
            }
            if busy {
                muted(ui, "when the answer is done", 12.0);
            }
        });
    }
}
pub(super) fn full_colour(share: f32) -> Color32 {
    if share > 0.9 {
        BAD()
    } else if share > 0.7 {
        WARN()
    } else {
        ACCENT()
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn what_was_typed_beside_one_chat_is_not_there_beside_the_next() {
        let mut t = super::super::boxtest::start();
        t.chats(&["c1", "c2"]);
        t.app.select("c1");
        t.app.room_toggle(Some(true));
        t.draw(vec![]);
        (t.app.room.cap, t.app.room.words) = ("300k".into(), "the plan".into());
        t.draw(vec![]);
        assert_eq!(t.app.room.cap, "300k");
        t.app.select("c2");
        t.draw(vec![]);
        assert!(t.app.room.cap.is_empty() && t.app.room.words.is_empty());
    }
}
/// what a chat says when older messages were summed up (event "room")
pub fn words(ev: &Value) -> (&'static str, String) {
    let n = |k: &str| ev[k].as_u64().map(group);
    match (ev["error"].as_str(), n("before"), n("after")) {
        (Some("stopped"), ..) => ("info", "Summing up was stopped. Nothing changed.".into()),
        (Some(e), ..) => ("warn", format!("Older messages could not be summed up: {}", e)),
        (_, Some(b), Some(a)) => ("info", format!("Older messages were summed up to make room: about {} tokens became {}. You still see them all.", b, a)),
        (_, Some(b), _) => ("info", format!("Older messages were summed up to make room (it was {} tokens). You still see them all.", b)),
        _ => ("info", "Older messages were summed up to make room. You still see them all.".into()),
    }
}
