// What runs besides the models (running.rs): programs a model's command left running, the owner's own commands, what the updater
// fetches. One line above the box of the chat they came from, a list with Stop on the For you page, and a line in the sidebar.
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, Align2, Color32, Sense};
use serde_json::{json, Value};

/// a row of the page: what it is, where it came from, since when, and Stop. Gives (the row, Stop was pressed)
pub(super) fn row(ui: &mut egui::Ui, key: &str, mark: (char, Color32), title: &str, detail: &str, right: (&str, Color32), stop: Option<&str>) -> (egui::Response, bool) {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 50.0), Sense::click());
    probe(key, &resp);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let p = ui.painter().clone();
    p.rect_filled(rect, BOX, if resp.hovered() || resp.has_focus() { BG3() } else { BG2() });
    p.text(egui::pos2(rect.left() + 19.0, rect.top() + 17.0), Align2::CENTER_CENTER, mark.0, icons(13.0), mark.1);
    let mut edge = rect.right() - 12.0;
    let mut pressed = false;
    if let Some(tip) = stop {
        let at = egui::Rect::from_center_size(egui::pos2(rect.right() - 12.0 - 26.0, rect.center().y), egui::vec2(52.0, 28.0));
        let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("stop", key)).max_rect(at).layout(egui::Layout::right_to_left(egui::Align::Center)));
        let b = button(&mut u, true, "Stop");
        edge = b.rect.left() - 10.0;
        probe(&format!("stop:{}", key), &b);
        pressed = b.on_hover_text(tip).clicked();
    }
    if !right.0.is_empty() {
        let g = p.layout_no_wrap(right.0.to_string(), din(12.5), right.1);
        edge -= g.size().x;
        p.galley(egui::pos2(edge, rect.center().y - g.size().y / 2.0), g, right.1);
        edge -= 10.0;
    }
    let x = rect.left() + 36.0;
    let g = one_line(&p, title, sans(13.5), TEXT(), edge - x);
    p.galley(egui::pos2(x, rect.top() + 17.0 - g.size().y / 2.0), g, TEXT());
    let g = one_line(&p, detail, sans(12.0), MUTED(), edge - x);
    p.galley(egui::pos2(x, rect.top() + 34.0 - g.size().y / 2.0), g, MUTED());
    (resp, pressed)
}
fn plural_programs(n: usize) -> String {
    super::plural(n, "program")
}

impl App {
    pub(super) fn jobs_read(&mut self) {
        self.jobs = self.be.jobs_view(None)["list"].as_array().cloned().unwrap_or_default();
    }
    fn job_stop(&mut self, id: &str) {
        let id = id.to_string();
        self.op(Op::Job, move |be| be.job_stop(&id));
    }
    pub(super) fn on_job(&mut self, r: Result<Value, String>) {
        match r {
            Ok(v) => {
                self.toast_good = str_of(&v, "said").to_string();
                self.toast = Some((self.toast_good.clone(), self.now() + 3.0));
            }
            Err(e) => self.toast = Some((e, self.now() + 6.0)),
        }
        self.jobs_read();
    }
    /// over the box of a chat: what its commands left running
    pub(super) fn jobs_line(&mut self, ui: &mut egui::Ui) {
        let Some(sid) = self.cur_session() else { return };
        let l: Vec<Value> = self.jobs.iter().filter(|j| j["sid"] == json!(sid) && str_of(j, "id").starts_with("left:")).cloned().collect();
        let (mut stop, mut more) = (None, false);
        for (n, j) in l.iter().take(2).enumerate() {
            let last = n == 1 && l.len() > 2;
            let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::hover());
            ui.painter().rect_filled(rect, SMALL, BG2());
            let mut u = ui.new_child(egui::UiBuilder::new().id_salt(("job", n)).max_rect(rect.shrink2(egui::vec2(GAP, 0.0))).layout(egui::Layout::right_to_left(egui::Align::Center)));
            let ui = &mut u;
            let words = if last {
                if quiet(ui, |ui| button(ui, true, "Show all")).clicked() {
                    more = true;
                }
                format!("{} more still running", plural_programs(l.len() - 1))
            } else {
                let b = quiet(ui, |ui| button(ui, true, "Stop"));
                probe(&format!("job:stop:{}", n), &b);
                if b.on_hover_text("Stop this program. The model is told with your next message").clicked() {
                    stop = Some(str_of(j, "id").to_string());
                }
                format!("Still running: {}", str_of(j, "t"))
            };
            let left = ui.available_rect_before_wrap();
            let g = one_line(ui.painter(), &words, sans(13.0), MUTED(), left.width() - GAP);
            let r = ui.interact(left, ui.id().with(("job-words", n)), Sense::hover());
            probe(&format!("job:{}", n), &r);
            ui.painter().galley(egui::pos2(rect.left() + PAD, rect.center().y - g.size().y / 2.0), g, MUTED());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words.clone()));
            if !last {
                r.on_hover_text(format!("{}\n\nIt goes on although its command is over, and ends with Vabrik.", str_of(j, "say")));
            }
        }
        if !l.is_empty() {
            ui.add_space(TIGHT);
        }
        if let Some(id) = stop {
            self.job_stop(&id);
        }
        if more {
            (self.desk.inbox, self.jobs_see) = (true, true);
        }
    }
    /// one line in the sidebar, under the models at work
    pub(super) fn jobs_side(&mut self, ui: &mut egui::Ui) {
        let n = self.jobs.iter().filter(|j| str_of(j, "id").starts_with("left:")).count();
        if n == 0 {
            return;
        }
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
        probe("jobs", &resp);
        let t = format!("{} still running", plural_programs(n));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &t));
        row_bg(ui, rect, &resp, false);
        let g = one_line(ui.painter(), &t, sans(13.0), MUTED(), rect.width() - 20.0);
        ui.painter().galley(egui::pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, MUTED());
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Programs that the models' commands left running, such as a server. Click to see and stop them").clicked() {
            self.desk.inbox = true;
            self.jobs_see = true;
        }
    }
    /// on the For you page, under the models at work
    pub(super) fn jobs_page(&mut self, ui: &mut egui::Ui) {
        if self.jobs.is_empty() {
            return;
        }
        ui.add_space(GAP);
        let r = ui.scope(|ui| heading(ui, "Still running")).response;
        // (whoever came for this list sees it, also below a long list of what waits)
        if std::mem::take(&mut self.jobs_see) {
            r.scroll_to_me(Some(egui::Align::Min));
        }
        muted(ui, "Programs that go on although their command is over, your own commands, and what Vabrik fetches. They end with Vabrik.", 12.5);
        ui.add_space(TIGHT);
        let (mut go, mut stop) = (None, None);
        for j in self.jobs.clone() {
            let id = str_of(&j, "id");
            let detail = [str_of(&j, "say"), str_of(&j, "from")].into_iter().filter(|t| !t.is_empty()).map(|t| crate::projects::one_line(t, 160)).collect::<Vec<_>>().join(", ");
            let icon = if id == "updates" { ic::REFRESH } else { ic::TERMINAL };
            let (r, s) = row(ui, &format!("jobs:{}", id), (icon, ACCENT()), str_of(&j, "t"), &detail, (&ago(j["since"].as_u64().unwrap_or(0)), MUTED()), Some("Stop it now"));
            if s {
                stop = Some(id.to_string());
            } else if r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if id == "updates" { "Open Updates" } else { "Open the chat it came from" }).clicked() {
                go = Some(j["sid"].as_str().map(String::from));
            }
        }
        if let Some(id) = stop {
            self.job_stop(&id);
        }
        match go {
            Some(Some(sid)) => self.select(&sid),
            Some(None) => self.updates_open(),
            None => {}
        }
    }
}
