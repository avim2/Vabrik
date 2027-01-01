// Two things side by side: two chats, or a chat and its project's board, or any page. The work area has two halves; one of them is written in
// (it has the message box, the keys and the panels), the other shows what it shows and goes on. A click into the other one changes that; both
// stay where they are. (item 17 of the queue: "could be really useful for project views too")
use super::draftui::Draft;
use super::projui::Tab;
use super::uitest::{self, probe, probe_at};
use super::{theme::*, App};
use crate::util::*;
use eframe::egui::{self, Align, Frame, Label, Layout, Rect, RichText, Sense, Stroke, Ui};
use serde_json::json;

/// narrower than this there is room for one only: the other waits until the window is wider
const ROOM: f32 = 880.0;
/// a half is never narrower
const LEAST: f32 = 420.0;
const BAR: f32 = 9.0;

/// what belongs to one half: which page is open, and what is being written there
#[derive(Default)]
struct View {
    cur: Option<String>,
    tab: Tab,
    msg: String,
    att: super::attachui::AttUi,
    /// Updates and its kin, My PCs, Research, For you
    pages: [bool; 4],
    /// a page that the chat made, read over it
    made: Option<String>,
    /// each half goes back through its own places
    way: super::wayui::WayUi,
}
pub struct Beside {
    view: View,
    /// the one that is not written in stands at the left
    left: bool,
    /// how much of the width the left half has
    share: f32,
    /// a click went into it
    go: bool,
    /// it is on the screen: the window is wide enough
    on: bool,
    /// it was just asked for: if there is no room for it, the owner hears why nothing is seen
    tell: bool,
}

impl Beside {
    pub(super) fn cur(&self) -> &Option<String> {
        &self.view.cur
    }
    pub(super) fn att(&self) -> &super::attachui::AttUi {
        &self.view.att
    }
    /// what it showed is gone
    pub(super) fn leave(&mut self) {
        self.view.cur = None;
    }
    /// what stands in its message box (draftui.rs)
    pub(super) fn take(&mut self) -> Draft {
        Draft { msg: std::mem::take(&mut self.view.msg), att: std::mem::take(&mut self.view.att) }
    }
    pub(super) fn put(&mut self, d: Draft) {
        (self.view.msg, self.view.att) = (d.msg, d.att);
    }
}

impl App {
    /// what is open changes places with what waits in the other half
    pub(super) fn beside_swap(&mut self) {
        let Some(b) = self.beside.as_mut() else { return };
        let v = &mut b.view;
        std::mem::swap(&mut v.cur, &mut self.cur);
        std::mem::swap(&mut v.tab, &mut self.pj.tab);
        std::mem::swap(&mut v.msg, &mut self.msg);
        std::mem::swap(&mut v.att, &mut self.att);
        std::mem::swap(&mut v.made, &mut self.pj.pages.chat);
        std::mem::swap(&mut v.way, &mut self.way);
        for (a, b) in v.pages.iter_mut().zip([&mut self.pj.upd.open, &mut self.pj.nodes.open, &mut self.pj.res.open, &mut self.desk.inbox]) {
            std::mem::swap(a, b);
        }
    }
    /// ... for as long as `f` takes: what is asked about both halves
    pub(super) fn beside_too(&mut self, f: impl Fn(&mut App)) {
        f(self);
        self.beside_swap();
        f(self);
        self.beside_swap();
    }
    /// is the other half on the screen?
    pub(super) fn beside_shown(&self, width: f32) -> bool {
        self.beside.is_some() && width >= ROOM
    }
    /// what is open in the other half and can be seen there: its answers count as read, and the list on the left marks it
    pub(super) fn beside_sees(&self) -> Option<&str> {
        self.beside.as_ref().filter(|b| b.on && b.view.pages == [false; 4]).and_then(|b| b.view.cur.as_deref())
    }
    /// opens a chat, a project's page or the start page (None) in the other half
    pub(super) fn beside_open(&mut self, id: Option<&str>, tab: Option<Tab>) {
        if let Some(i) = id
            && self.cur.as_deref() == Some(i)
            && tab.is_none_or(|t| t == self.pj.tab)
        {
            // what is open already goes to the side, and here is room for the next one
            return self.beside_start();
        }
        if self.beside.is_none() {
            self.beside = Some(Beside { view: View::default(), left: false, share: 0.5, go: false, on: false, tell: false });
        }
        self.beside_swap();
        match id {
            Some(i) => {
                if let Some(t) = tab {
                    self.pj.tab = t;
                } else if crate::projects::project_id_ok(i) {
                    self.pj.tab = Tab::Home;
                }
                self.select(i);
            }
            None => self.start_page(),
        }
        self.beside_swap();
        if let Some(b) = self.beside.as_mut() {
            b.tell = true;
        }
        self.focus_msg = self.composer_shown();
    }
    /// the open one moves to the left half, and the right one begins with the start page
    fn beside_start(&mut self) {
        if self.beside.is_none() {
            self.beside = Some(Beside { view: View::default(), left: true, share: 0.5, go: false, on: false, tell: true });
            self.beside_swap();
            self.start_page();
        }
    }
    /// another chat is at work in the folder of this one: both would change the same files
    pub(super) fn also_line(&mut self, ui: &mut Ui) {
        let Some(sid) = self.cur_session() else { return };
        let Some((id, title)) = crate::core::Shared::also_here(&self.sessions, &sid, &self.be.cfg.workspace.join("Chats")) else { return };
        let r = Frame::new().fill(BG2()).corner_radius(SMALL).inner_margin(pad(GAP, TIGHT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                quiet(ui, |ui| {
                    let b = button(ui, true, "Work in a copy").on_hover_text("Open the folder panel, where this chat gets its own copy of the folder");
                    probe("also:copy", &b);
                    if b.clicked() && !self.place_shown() {
                        self.place_toggle(Some(true));
                    }
                    if self.beside_sees() != Some(id.as_str()) {
                        let b = button(ui, true, "Show it").on_hover_text("Open that chat beside this one");
                        probe("also:show", &b);
                        if b.clicked() {
                            self.beside_open(Some(&id), None);
                        }
                    }
                });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(Label::new(RichText::new(format!("\"{}\" works in this folder too", title)).font(sans(13.0)).color(MUTED())).truncate());
                });
            });
        });
        probe("also", &r.response);
        ui.add_space(TIGHT);
    }
    /// F6: write in the other one
    pub(super) fn beside_other(&mut self) {
        if let Some(b) = self.beside.as_mut() {
            b.go = true;
        }
    }
    /// one view again: the half that is written in stays
    pub(super) fn beside_close(&mut self) {
        self.beside_end();
        self.focus_msg = self.composer_shown();
    }
    /// (what was written in the half that goes waits in its chat)
    fn beside_end(&mut self) {
        let Some(mut b) = self.beside.take() else { return };
        let (place, d) = (b.cur().clone(), b.take());
        self.draft_home(&place, d);
    }
    /// `/beside`: with part of a name that chat or project; without one the project of this chat, else a second start page
    pub(super) fn beside_word(&mut self, rest: &str) -> Result<(), String> {
        let q = rest.trim().trim_matches('"').to_lowercase();
        if q.is_empty() {
            if self.beside.is_some() {
                self.beside_close();
                return Ok(());
            }
            let pid = self.cur_row().and_then(|r| r["project"].as_str().map(String::from));
            match pid {
                Some(p) if self.proj(&p).is_some() => self.beside_open(Some(&p), Some(Tab::Board)),
                _ => self.beside_start(),
            }
            return Ok(());
        }
        let named = |t: &str| t.to_lowercase().contains(&q);
        let chat = self.sessions.iter().filter(|r| r["archived"] != json!(true)).find(|r| named(str_of(r, "title"))).map(|r| str_of(r, "id").to_string());
        let id = self.pj.projects.iter().find(|p| named(str_of(p, "name"))).map(|p| str_of(p, "id").to_string()).or(chat);
        let id = id.ok_or_else(|| format!("No chat and no project has \"{}\" in its name.", rest.trim()))?;
        self.beside_open(Some(&id), None);
        Ok(())
    }
    /// the name of what is open
    fn view_name(&self) -> String {
        let [upd, pcs, res, inbox] = [self.pj.upd.open, self.pj.nodes.open, self.pj.res.open, self.desk.inbox];
        if inbox {
            return "For you".into();
        }
        if upd || pcs || res {
            return if res && !upd { "Research".into() } else { self.set_title() };
        }
        let chain = self.cur.as_deref().and_then(|c| self.chains.get(c)).map(crate::chain::chain_title);
        self.cur_row().map(|r| str_of(r, "title").to_string()).or(chain).or_else(|| self.proj_title().map(|t| t.0)).filter(|t| !t.is_empty()).unwrap_or_else(|| "New chat".into())
    }
    /// the work area: one half, or two
    pub(super) fn halves(&mut self, ui: &mut Ui, sheet: Rect) {
        let all = ui.available_rect_before_wrap();
        let two = self.beside_shown(all.width());
        if let Some(b) = self.beside.as_mut() {
            b.on = two;
        }
        let tell = self.beside.as_mut().is_some_and(|b| std::mem::take(&mut b.tell));
        if !two {
            if tell {
                self.toast = Some(("The window is too narrow to show both. Make it wider, or press F6 to change between them.".into(), self.now() + 8.0));
            }
            // (F6 changes between them all the same, one at a time)
            if !self.sending && self.beside.as_mut().is_some_and(|b| std::mem::take(&mut b.go)) {
                self.beside_swap();
                self.pick.open = None;
                self.focus_msg = self.composer_shown();
            }
            return self.half(ui, sheet);
        }
        let (left, share) = self.beside.as_ref().map(|b| (b.left, b.share)).unwrap_or((false, 0.5));
        let x = all.left() + (all.width() * share).clamp(LEAST, all.width() - LEAST).round();
        let (l, r) = (Rect::from_min_max(all.min, egui::pos2(x - BAR / 2.0, all.bottom())), Rect::from_min_max(egui::pos2(x + BAR / 2.0, all.top()), all.max));
        // (each half keeps its place and its marks whichever is written in, so nothing in it jumps when that changes)
        let child = |ui: &mut Ui, r: Rect, left: bool| ui.new_child(egui::UiBuilder::new().id_salt(("half", left)).max_rect(r).layout(Layout::top_down(Align::Min)));
        let (rest, here) = if left { (l, r) } else { (r, l) };
        self.beside_swap();
        let mut u = child(ui, rest, left);
        u.set_clip_rect(rest.intersect(ui.clip_rect()));
        self.rest(&mut u);
        self.beside_swap();
        let mut u = child(ui, here, !left);
        u.set_clip_rect(here.intersect(ui.clip_rect()));
        self.half(&mut u, here);

        // the line between them, to be dragged
        let line = ui.interact(Rect::from_min_max(egui::pos2(x - BAR / 2.0, all.top()), egui::pos2(x + BAR / 2.0, all.bottom())), egui::Id::new("beside-line"), Sense::drag()).on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        ui.painter().vline(x, all.y_range().shrink(GAP), Stroke::new(1.0, if line.hovered() || line.dragged() { ACCENT() } else { LINE() }));
        probe("beside:line", &line);
        let to = line.interact_pointer_pos().map(|p| ((p.x - all.left()) / all.width()).clamp(LEAST / all.width(), 1.0 - LEAST / all.width()));
        // a click anywhere in the other half: it is the one to write in from now on. (What was clicked there has already done its work)
        let clicked = ui.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| rest.contains(p))) && ui.ctx().layer_id_at(rest.center()).is_none_or(|l| l == ui.layer_id());
        let Some(b) = self.beside.as_mut() else { return };
        if let (true, Some(t)) = (line.dragged(), to) {
            b.share = t;
        }
        // (a message on its way belongs to the chat it was written in)
        if (clicked || b.go) && !self.sending {
            b.go = false;
            b.left = !b.left;
            self.beside_swap();
            self.pick.open = None;
            self.focus_msg = self.composer_shown();
            ui.ctx().request_repaint();
        }
    }
    /// the half that is only looked at
    fn rest(&mut self, ui: &mut Ui) {
        // (a chat whose reading was pushed aside by another one's)
        if let Some(id) = self.cur_session().filter(|id| self.opening.is_none() && !self.convs.contains_key(id) && !self.unread.contains_key(id) && self.cur_row().is_some()) {
            self.select(&id);
        }
        let mut close = false;
        egui::Panel::top("rest-top").resizable(false).show_separator_line(false).frame(Frame::new().inner_margin(pad4(WIDE, WIDE, GAP, GAP))).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_min_height(34.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_button(ui, true, ic::CLOSE, false, "Close this half");
                    probe("beside:close", &b);
                    close = b.clicked();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let r = ui.add(Label::new(RichText::new(self.view_name()).font(display(17.0)).color(MUTED())).truncate());
                        probe("beside:name", &r);
                    });
                });
            });
        });
        if self.composer_shown() {
            egui::Panel::bottom("rest-box").resizable(false).show_separator_line(false).frame(Frame::new().inner_margin(pad4(WIDE, WIDE, TIGHT, PAD))).show(ui, |ui| {
                super::centered_w(ui, super::COLUMN, |ui| {
                    let draft = self.msg.trim();
                    let r = Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(pad(PAD, PAD)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(Label::new(RichText::new(if draft.is_empty() { "Click to write here" } else { draft }).font(sans(14.0)).color(MUTED())).truncate().selectable(false));
                    });
                    probe("beside:box", &r.response);
                });
            });
        }
        probe_at("beside", ui.available_rect_before_wrap());
        // (what is found by its name is always in the half that is written in)
        uitest::hush(true);
        egui::CentralPanel::default().frame(Frame::new()).show(ui, |ui| self.main_area(ui));
        uitest::hush(false);
        if close {
            // it is swapped in just now: the other half is what stays
            self.beside_swap();
            self.beside_end();
            // (halves() swaps once more, which does nothing without the other half)
        }
    }
}
