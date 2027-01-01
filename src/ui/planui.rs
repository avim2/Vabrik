// How full the owner's subscriptions are (plans.rs): at the right of each maker's row in the model menu, and with a line for every
// limit under its row on the setup page. Looking at either asks again when the last look is a minute old.
use super::pickui::PickOp;
use super::{theme::*, uitest::probe, App, Op};
use crate::plans::percent;
use crate::util::{ago, str_of};
use eframe::egui::{self, vec2, Align, Layout, Rect, RichText, Sense};
use serde_json::{json, Value};

fn rows(p: &Value) -> &[Value] {
    p["rows"].as_array().map_or(&[], |a| a.as_slice())
}
fn used(r: &Value) -> f64 {
    r["used"].as_f64().unwrap_or(0.0)
}
/// "This week: 99% used, starts again Wednesday at 18:00"
fn tip(p: &Value) -> String {
    let l: Vec<String> = rows(p).iter().map(|r| format!("{}: {} used{}", str_of(r, "t"), percent(used(r)), r["when"].as_str().map(|w| format!(", starts again {}", w)).unwrap_or_default())).collect();
    l.join("\n")
}

impl App {
    /// somebody looks: ask the makers again if the last look is old (at most one question a minute from here)
    pub(super) fn plans_due(&mut self) {
        let now = self.now();
        // (the window's tests look when they want to: plans_now makes that folder)
        if self.pick.plans_at.is_some_and(|t| now - t < 60.0) || (self.be.cfg.test_mode && !self.be.cfg.state_dir.join("plans").is_dir()) {
            return;
        }
        self.pick.plans_at = Some(now);
        self.plans_read();
        self.op(Op::Pick(PickOp::Plans), |be| Ok(be.plans_now()));
    }
    /// what is known, without asking anybody
    pub(super) fn plans_read(&mut self) {
        self.op(Op::Pick(PickOp::Plans), |be| Ok(be.plans_view()));
    }
    /// "claude" with several accounts: the one of the chat that is open; "claude:<id>": this one (accountsui.rs)
    fn plan_of(&self, maker: &str) -> Option<&Value> {
        let l = self.pick.plans["list"].as_array()?;
        if maker.starts_with("claude") && l.iter().any(|p| p["account"].is_string()) {
            let acc = maker.strip_prefix("claude:").map_or_else(|| self.account_now(), String::from);
            return l.iter().find(|p| p["account"] == json!(acc));
        }
        l.iter().find(|p| p["maker"] == json!(maker))
    }
    /// at the right end of a maker's row: its fullest limit, whether that is close, and every limit in words
    pub(super) fn plan_note(&self, maker: &str) -> Option<(String, bool, String)> {
        let p = self.plan_of(maker)?;
        let m = rows(p).iter().map(used).max_by(f64::total_cmp)?;
        Some((format!("{} used", percent(m)), m >= 90.0, tip(p)))
    }
    /// beside the chosen model, under the message box: how much of its plan is used. (The owner's friend, 28 Dec 2026, about the
    /// percentage in the menu: "i cant find it".) It stands there all the time, so the makers are asked every ten minutes at most,
    /// and only while the window is in front; an answer brings the newest number along by itself
    pub(super) fn plan_beside(&mut self, ui: &mut egui::Ui, room: f32) {
        let maker = self.chosen().provider;
        if !crate::plans::MAKERS.contains(&maker.as_str()) {
            return;
        }
        let now = self.now();
        if self.pick.plans_at.is_none_or(|t| now - t > 600.0) && ui.input(|i| i.focused) {
            self.plans_due();
        }
        let Some(p) = self.plan_of(&maker) else { return };
        let Some(m) = rows(p).iter().max_by(|a, b| used(a).total_cmp(&used(b))) else { return };
        let (n, tip) = (used(m), format!("{}\nClick to see every limit", tip(p)));
        let col = if n >= 90.0 { BAD() } else { MUTED() };
        let g = ui.painter().layout_no_wrap(format!("{} used", percent(n)), sans(12.5), col);
        if g.size().x + PAD > room {
            return;
        }
        let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + PAD, 36.0), Sense::click());
        let hot = resp.hovered() || resp.has_focus();
        ui.painter().galley_with_override_text_color(egui::pos2(rect.left() + TIGHT, rect.center().y - g.size().y / 2.0), g.clone(), if hot { TEXT() } else { col });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} used", percent(n))));
        probe("plan:beside", &resp);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
            self.fly_toggle(super::pickui::Fly::Model);
        }
    }
    /// every limit of one maker, a line each
    pub(super) fn plan_lines(&self, ui: &mut egui::Ui, maker: &str) {
        let Some(p) = self.plan_of(maker) else { return };
        for r in rows(p) {
            let (at, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            let (pt, n) = (ui.painter(), used(r));
            let y = at.top() + 11.0;
            let right = match r["when"].as_str() {
                Some(w) => format!("{} used, resets {}", percent(n), w),
                None => format!("{} used", percent(n)),
            };
            let g = one_line(pt, &right, sans(12.5), MUTED(), at.width() * 0.7);
            pt.galley(egui::pos2(at.right() - g.size().x, y - g.size().y / 2.0), g.clone(), MUTED());
            let l = one_line(pt, str_of(r, "t"), sans(12.5), TEXT(), at.width() - g.size().x - PAD);
            pt.galley(egui::pos2(at.left(), y - l.size().y / 2.0), l, TEXT());
            let line = Rect::from_min_size(egui::pos2(at.left(), at.bottom() - 6.0), vec2(at.width(), 3.0));
            pt.rect_filled(line, line.height() / 2.0, MENU_HOVER());
            if n > 0.0 {
                let w = (line.width() * (n as f32 / 100.0).min(1.0)).max(3.0);
                pt.rect_filled(Rect::from_min_size(line.min, vec2(w, 3.0)), line.height() / 2.0, super::roomui::full_colour(n as f32 / 100.0));
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{}: {}", str_of(r, "t"), right)));
            probe(&format!("plan:{}:{}", maker, str_of(r, "t")), &resp);
        }
        let t = match (p["why"].as_str(), p["at"].as_u64()) {
            (Some(w), None) => format!("Usage is not known: {}.", w),
            (Some(w), Some(t)) => format!("Last known: {}. The newest check failed: {}.", ago(t), w),
            (None, Some(_)) if !rows(p).is_empty() => return,
            _ => "Checking how much is used...".into(),
        };
        muted(ui, t, 12.0);
    }
}
