// A likely next message, in grey in the empty box: Tab (or the arrow to the right) puts it there. What makes it: src\suggest.rs.
use super::{theme::*, App, Op};
use crate::util::str_of;
use eframe::egui::{self, text::LayoutJob, Key, Modifiers, TextFormat};
use serde_json::Value;

#[derive(Default)]
pub struct SuggestUi {
    sid: String,
    text: Option<String>,
    due: bool,
}

impl App {
    /// what stands in the box now, if anything does
    pub(super) fn suggested(&self) -> Option<&str> {
        let s = &self.suggest;
        let here = self.msg.is_empty() && self.cur_session().as_deref() == Some(&s.sid) && !self.pick.plan && !self.busy_here();
        s.text.as_deref().filter(|_| here)
    }
    /// asks for one when the chat in sight is at its end and the box is empty
    pub(super) fn suggest_ready(&mut self) {
        let sid = self.cur_session().unwrap_or_default();
        if self.suggest.sid != sid {
            self.suggest = SuggestUi { due: !sid.is_empty(), sid: sid.clone(), text: None };
        }
        if self.suggest.due && self.msg.is_empty() && !self.busy_here() && !self.cur_research() && self.cur_sub().is_none() {
            self.suggest.due = false;
            self.op(Op::Suggest { sid: sid.clone() }, move |be| Ok(be.suggest(&sid)));
        }
    }
    pub(super) fn on_suggest(&mut self, sid: &str, v: &Value) {
        if self.suggest.sid == sid {
            if let Some(t) = v["text"].as_str() {
                self.suggest.text = Some(t.to_string());
            }
        }
    }
    pub(super) fn suggest_event(&mut self, ev: &Value) {
        if self.suggest.sid != str_of(ev, "sid") {
            return;
        }
        match str_of(ev, "t") {
            "suggest" => self.on_suggest(str_of(ev, "sid"), ev),
            "user" | "rewound" => (self.suggest.text, self.suggest.due) = (None, false),
            "settled" => (self.suggest.text, self.suggest.due) = (None, true),
            _ => {}
        }
    }
    /// Tab, or the arrow to the right, in the empty box
    pub(super) fn suggest_keys(&mut self, ui: &mut egui::Ui, on: bool) {
        let Some(t) = self.suggested().filter(|_| on).map(String::from) else { return };
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::NONE, Key::ArrowRight)) {
            self.msg = t;
            self.box_end(None);
        }
    }
    pub(super) fn suggest_hint(&self) -> Option<egui::WidgetText> {
        let t = self.suggested()?;
        let mut j = LayoutJob::default();
        j.append(t, 0.0, TextFormat { font_id: sans(15.0), color: MUTED(), ..Default::default() });
        j.append("Tab", WIDE, TextFormat { font_id: din(12.0), color: alpha(MUTED(), 0.75), valign: egui::Align::Center, ..Default::default() });
        Some(j.into())
    }
}
