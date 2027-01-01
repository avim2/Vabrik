// Going back in a chat, and what an answer changed (points.rs). Three places in the window:
//   - a small arrow beside a message of the owner's, when the pointer is on it: back to before this message, the chat, the files or both.
//     It says first which files that touches, and there is an Undo until the next message goes out
//   - a quiet line under an answer that changed files: "3 files changed +40 -2"
//   - behind that line the changes themselves, file by file. A press on a line writes a comment on it, and all comments go to the model
//     as one message
use super::theme::*;
use super::uitest::probe;
use super::{App, Op, dialog_frame};
use crate::util::*;
use eframe::egui::{self, Align, Color32, Key, Layout, Rect, RichText, Sense, Stroke, TextEdit, Ui};
use serde_json::{Value, json};
use std::collections::HashSet;

/// how wide the changes are beside a chat, and what a chat needs beside them
const WIDTH: (f32, f32) = (420.0, 760.0);
const CHAT: f32 = 420.0;

/// a comment of the owner's on one line of a change
#[derive(Clone, PartialEq)]
struct Said {
    path: String,
    no: u32,
    code: String,
    words: String,
}
#[derive(Default)]
pub struct BackUi {
    /// the chat, and the message whose answer is looked at
    open: Option<(String, u64)>,
    view: Option<Result<Value, String>>,
    shut: HashSet<String>,
    said: Vec<Said>,
    /// the box for words on a line has just opened: it is typed into at once
    fresh: bool,
    /// the line that is being written on
    on: Option<Said>,
    /// going back is asked about: the chat, the message, and what it would do
    ask: Option<(String, u64, Option<Result<Value, String>>)>,
    /// the messages of a chat, to choose one from (/rewind)
    list: Option<(String, Option<Result<Vec<Value>, String>>)>,
    /// it went back in these chats, and can go forward again
    undo: HashSet<String>,
    /// the words that came back into the box
    words: String,
    /// the last message is being said anew: the chat, the message, how many files its answer changed, and whether they go back too
    again: Option<(String, u64, usize, bool)>,
}
pub enum BackOp {
    List { sid: String },
    Changes { sid: String, at: u64 },
    Look { sid: String, at: u64 },
    Done { sid: String },
    Undone { sid: String },
    /// Up in an empty box: the last message comes back into it
    Last { sid: String },
    /// ... and goes out again in place of the old one
    Again { sid: String, text: String, files: Vec<String> },
}

/// what the comments say, as one message
fn message(l: &[Said]) -> String {
    crate::points::comments(&l.iter().map(|s| (s.path.clone(), s.no, s.code.clone(), s.words.clone())).collect::<Vec<_>>())
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}
/// "3 files changed"
pub fn files_line(n: u64) -> String {
    if n == 1 { "1 file changed".into() } else { format!("{} files changed", n) }
}
/// the numbers behind it, in the colours of a diff
fn counts(ui: &mut Ui, plus: u64, minus: u64) {
    if plus > 0 {
        ui.label(RichText::new(format!("+{}", plus)).font(din(13.0)).color(ADD_TEXT()));
    }
    if minus > 0 {
        ui.label(RichText::new(format!("\u{2212}{}", minus)).font(din(13.0)).color(ERR_TEXT()));
    }
}
/// the line under an answer that changed files. True: it was pressed
pub fn changed_line(ui: &mut Ui, at: u64, files: u64, plus: u64, minus: u64) -> bool {
    let r = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            icon(ui, ic::FILE, 12.0, MUTED());
            ui.add(egui::Label::new(RichText::new(files_line(files)).font(sans(13.0)).color(TEXT())).selectable(false));
            counts(ui, plus, minus);
        })
        .response;
    let r = ui.interact(r.rect.expand2(egui::vec2(GAP, TIGHT)), ui.id().with(("changed", at)), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, files_line(files)));
    probe("changed", &r);
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(r.rect, SMALL, alpha(TEXT(), 0.05));
    }
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("See the changes and comment on single lines").clicked()
}

/// the same line for somebody who does not write code: it is saved, here it is, and here is the way back
pub fn saved_line(ui: &mut Ui, at: u64, files: u64, open: Option<&str>, back: bool) -> Option<super::convo::Action> {
    use super::convo::Action;
    let mut a = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        icon(ui, ic::CHECK, 12.0, OK());
        ui.add(egui::Label::new(RichText::new("Saved").font(bold(13.5)).color(TEXT())).selectable(false));
        if let Some(rel) = open {
            let b = primary(ui, true, "Open it");
            probe("saved:open", &b);
            if b.on_hover_text(rel).clicked() {
                a = Some(Action::Open { rel: rel.into() });
            }
        }
        let b = button(ui, true, "What changed");
        probe("saved:changes", &b);
        if b.on_hover_text(files_line(files)).clicked() {
            a = Some(Action::Changes { at });
        }
        let b = button(ui, back, "Go back");
        probe("saved:back", &b);
        if b.on_hover_text("Puts the files back as they were before your message. You are asked first.").clicked() {
            a = Some(Action::GoBack { at });
        }
    });
    a
}

impl App {
    /// (tests) is going back asked about, with what it would do in sight?
    pub(super) fn back_asked(&self) -> bool {
        matches!(&self.back.ask, Some((.., Some(Ok(_)))))
    }
    pub(super) fn back_ask(&mut self, sid: &str, at: u64) {
        self.back.ask = Some((sid.into(), at, None));
        let s = sid.to_string();
        self.op(Op::Back(BackOp::Look { sid: s.clone(), at }), move |be| be.point_look(&s, at));
    }
    pub(super) fn back_choose(&mut self) {
        let Some(sid) = self.cur_session() else { return };
        self.back.list = Some((sid.clone(), None));
        self.op(Op::Back(BackOp::List { sid: sid.clone() }), move |be| be.point_list(&sid).map(|l| json!(l)));
    }
    /// the messages one can go back to
    fn back_list(&mut self, ctx: &egui::Context) {
        let Some((sid, l)) = self.back.list.clone() else { return };
        let (mut to, mut close) = (None, false);
        let r = egui::Modal::new(egui::Id::new("go-back-list")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
            ui.set_width(460.0_f32.min(ui.ctx().content_rect().width() - 80.0));
            ui.spacing_mut().item_spacing.y = GAP;
            ui.label(RichText::new("Go back to before which message?").font(display(17.0)).color(TEXT()));
            match &l {
                None => {
                    muted(ui, "Reading the chat...", 13.0);
                }
                Some(Err(e)) => {
                    muted(ui, e.as_str(), 13.0);
                }
                Some(Ok(l)) if l.is_empty() => {
                    muted(ui, "There is no message in this chat yet.", 13.0);
                }
                Some(Ok(l)) => {
                    egui::ScrollArea::vertical().id_salt("back-list").max_height(320.0).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = HAIR;
                        for (i, m) in l.iter().enumerate() {
                            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::click());
                            let text = crate::projects::one_line(str_of(m, "text"), 160);
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
                            probe(&format!("back:row:{}", i), &resp);
                            if resp.hovered() || resp.has_focus() {
                                ui.painter().rect_filled(rect, SMALL, alpha(TEXT(), 0.06));
                            }
                            let mut end = rect.right() - PAD;
                            if let Some(n) = m["files"].as_u64().filter(|n| *n > 0) {
                                let t = if n == 1 { "1 file".to_string() } else { format!("{} files", n) };
                                end = ui.painter().text(egui::pos2(end, rect.center().y), egui::Align2::RIGHT_CENTER, t, din(13.0), MUTED()).left() - PAD;
                            }
                            let g = one_line(ui.painter(), &text, sans(13.5), TEXT(), end - rect.left() - PAD);
                            ui.painter().galley(egui::pos2(rect.left() + PAD, rect.center().y - g.size().y / 2.0), g, TEXT());
                            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                to = m["at"].as_u64();
                            }
                        }
                    });
                }
            }
            let b = button(ui, true, "Close");
            probe("back:no", &b);
            close = b.clicked();
        });
        if let Some(at) = to {
            self.back.list = None;
            self.back_ask(&sid, at);
        } else if close || r.should_close() {
            self.back.list = None;
        }
    }
    /// the last message stands in the box, to be said anew
    pub(super) fn again_here(&self) -> bool {
        self.back.again.as_ref().is_some_and(|a| Some(&a.0) == self.cur_session().as_ref())
    }
    pub(super) fn back_shut(&mut self) {
        self.back.open = None;
    }
    pub(super) fn back_changes(&mut self, sid: &str, at: u64) {
        // (the same line again closes them)
        if self.back.open.as_ref() == Some(&(sid.to_string(), at)) {
            self.back.open = None;
            return;
        }
        (self.room.open, self.folderp.open) = (false, false);
        (self.back.open, self.back.view, self.back.on) = (Some((sid.into(), at)), None, None);
        self.back.said.clear();
        self.back.shut.clear();
        let s = sid.to_string();
        self.op(Op::Back(BackOp::Changes { sid: s.clone(), at }), move |be| be.point_changes(&s, Some(at)));
    }
    pub(super) fn on_back(&mut self, op: BackOp, r: Result<Value, String>) {
        match op {
            BackOp::List { sid } => {
                if let Some(l) = self.back.list.as_mut().filter(|l| l.0 == sid) {
                    l.1 = Some(r.map(|v| v.as_array().cloned().unwrap_or_default()));
                }
            }
            BackOp::Changes { sid, at } => {
                if self.back.open == Some((sid, at)) {
                    self.back.view = Some(r);
                }
            }
            BackOp::Look { sid, at } => {
                if let Some(a) = self.back.ask.as_mut().filter(|a| a.0 == sid && a.1 == at) {
                    a.2 = Some(r);
                }
            }
            BackOp::Done { sid } => match r {
                Ok(v) => {
                    let words = str_of(&v, "text").to_string();
                    if !words.is_empty() {
                        self.words_home(&sid, words, strings(&v["along"]));
                    }
                    self.back.words = str_of(&v, "text").trim().into();
                    self.back_left(&v);
                    self.back.undo.insert(sid);
                }
                Err(e) => self.alert = Some(e),
            },
            BackOp::Last { sid } => {
                if let Some(v) = r.ok().filter(|_| self.cur_session().as_deref() == Some(sid.as_str()) && self.msg.is_empty() && self.att.chips.is_empty()) {
                    let n = v["files"].as_array().map_or(0, |l| l.len());
                    self.words_back(str_of(&v, "text").to_string(), strings(&v["along"]));
                    self.back.again = Some((sid, v["at"].as_u64().unwrap_or(0), n, n > 0));
                }
            }
            BackOp::Again { sid, text, files } => match r {
                Ok(v) => self.back_left(&v),
                Err(e) => {
                    self.words_home(&sid, text, files);
                    self.alert = Some(e);
                }
            },
            BackOp::Undone { sid } => match r {
                Ok(v) => {
                    self.back_left(&v);
                    self.back.undo.remove(&sid);
                    // (the words that had come back into the box are in the chat again)
                    if self.msg.trim() == self.back.words {
                        self.msg.clear();
                    }
                }
                Err(e) => self.alert = Some(e),
            },
        }
    }
    pub(super) fn back_may(&mut self, sid: &str, yes: bool) {
        if yes {
            self.back.undo.insert(sid.into());
        } else {
            self.back.undo.remove(sid);
        }
    }
    /// files that could not be put back are told, each by its name
    fn back_left(&mut self, v: &Value) {
        let l: Vec<&str> = v["left"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !l.is_empty() {
            let more = l.len().saturating_sub(8);
            self.alert = Some(format!("These files stay as they are. A program has them open, they were changed in the meantime, or they were not kept with that message (too large, or left out by .gitignore):\n{}{}", l[..l.len() - more].join("\n"), if more > 0 { format!("\nand {} more", more) } else { String::new() }));
        }
    }
    /// the message in the box is an ordinary one, and what stands in the chat stays
    pub(super) fn back_again_off(&mut self) {
        self.back.again = None;
    }
    /// events of a chat that this page has to do with
    pub(super) fn back_event(&mut self, ev: &Value) {
        let sid = str_of(ev, "sid");
        // (somebody wrote there meanwhile: the message in the box is not the last one any more)
        if (ev["t"] == json!("user") || ev["waiting"].is_object()) && self.back.again.as_ref().is_some_and(|a| a.0 == sid) {
            self.back_again_off();
        }
        match str_of(ev, "t") {
            "rewound" => {
                if self.back.open.as_ref().is_some_and(|o| o.0 == sid) {
                    self.back.open = None;
                }
                self.back_may(sid, ev["undo"] != json!(true));
                // (the chat is shorter, or longer again: it is read anew)
                self.convs.remove(sid);
                // (also when it is being read right now: that reading began before)
                if self.opening.as_deref() == Some(sid) {
                    self.opening = None;
                }
                if self.cur_session().as_deref() == Some(sid) {
                    let sid = sid.to_string();
                    self.select(&sid);
                }
            }
            "user" => self.back_may(sid, false),
            _ => {}
        }
    }
    /// over the message box, until the next message goes out
    pub(super) fn back_undo_line(&mut self, ui: &mut Ui) {
        let Some(sid) = self.cur_session().filter(|s| self.back.undo.contains(s)) else { return };
        ui.horizontal(|ui| {
            muted(ui, "Went back.", 13.0);
            let b = button(ui, true, "Undo");
            probe("back:undo", &b);
            if b.on_hover_text("Undo going back: chat and files return to how they were. Possible until your next message").clicked() {
                let s = sid.clone();
                self.op(Op::Back(BackOp::Undone { sid }), move |be| be.point_undo(&s));
            }
        });
        ui.add_space(TIGHT);
    }

    // ---------------------------------------------------------------- the last message, said anew
    /// Up in an empty box: what waits in the queue comes back first, else the last message
    pub(super) fn last_again(&mut self) {
        let Some(sid) = self.cur_session().filter(|_| !self.cur_is_chain() && self.cur_sub().is_none() && !self.cur_research()) else { return };
        let Some(c) = self.convs.get(&sid) else { return };
        let (last, working) = (c.queue["list"].as_array().and_then(|l| l.iter().rev().find(|m| m["now"] != json!(true))).map(|m| str_of(m, "id").to_string()), c.working || c.waiting.is_some());
        let s = sid.clone();
        if let Some(q) = last {
            self.op(Op::Queue { sid, back: true }, move |be| be.queue_take(&s, &q));
        } else if !working {
            self.op(Op::Back(BackOp::Last { sid }), move |be| be.point_last(&s));
        }
    }
    /// is the message in the box the last one, said anew? Then what came after it goes first. True: it is on its way
    pub(super) fn send_again(&mut self, sid: &str) -> bool {
        let Some((s, at, _, files)) = self.back.again.take().filter(|a| a.0 == sid) else { return false };
        let text = std::mem::take(&mut self.msg).trim().to_string();
        let along = self.att_out();
        self.op(Op::Back(BackOp::Again { sid: s.clone(), text: text.clone(), files: along.clone() }), move |be| {
            // (only if it still is the last one: what came after it is somebody's work)
            let last = be.point_list(&s)?.first().is_some_and(|m| m["at"] == json!(at));
            let v = if last { be.point_back(&s, at, true, files)? } else { json!({}) };
            be.person_send(&s, &text, &along)?;
            Ok(v)
        });
        true
    }
    pub(super) fn back_again_line(&mut self, ui: &mut Ui) {
        let here = self.cur_session();
        let Some((_, _, n, mut on)) = self.back.again.clone().filter(|a| Some(&a.0) == here.as_ref()) else {
            self.back.again = None;
            return;
        };
        // (while a list or another field has Escape it is not meant for this)
        let mut off = !self.esc_other() && ui.input(|i| i.key_pressed(Key::Escape));
        ui.horizontal_wrapped(|ui| {
            muted(ui, "You are editing your last message. Sending it replaces the old one.", 13.0);
            if n > 0 {
                let r = ui.checkbox(&mut on, RichText::new(if n == 1 { "Put back 1 file too".to_string() } else { format!("Put back {} files too", n) }).font(sans(13.0)).color(TEXT()));
                probe("again:files", &r);
                r.on_hover_text("Also puts the folder's files back to how they were before that message. /rewind shows which");
            }
            let b = button(ui, true, "Leave it");
            probe("again:off", &b);
            off |= b.clicked();
        });
        ui.add_space(TIGHT);
        if off {
            self.back.again = None;
            self.msg.clear();
            self.att.chips.clear();
        } else if let Some(a) = self.back.again.as_mut() {
            a.3 = on;
        }
    }

    // ---------------------------------------------------------------- the question before it goes back
    pub(super) fn back_dialog(&mut self, ctx: &egui::Context) {
        let Some((sid, at, look)) = self.back.ask.clone() else { return self.back_list(ctx) };
        let mut go: Option<(bool, bool)> = None;
        let mut close = false;
        let r = egui::Modal::new(egui::Id::new("go-back")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
            ui.set_max_width(460.0);
            ui.spacing_mut().item_spacing.y = GAP;
            ui.label(RichText::new("Go back to before this message?").font(display(17.0)).color(TEXT()));
            let v = match &look {
                None => {
                    muted(ui, "Looking at the files...", 13.0);
                    return;
                }
                Some(Err(e)) => {
                    muted(ui, e.as_str(), 13.0);
                    let b = button(ui, true, "Close");
                    probe("back:no", &b);
                    close = b.clicked();
                    return;
                }
                Some(Ok(v)) => v,
            };
            let files = v["files"].as_array().cloned().unwrap_or_default();
            if let Some(w) = v["why"].as_str() {
                muted(ui, format!("Only the chat can go back. {}", w), 13.0);
            } else if files.is_empty() {
                muted(ui, "No file has changed since then.", 13.0);
            } else {
                muted(ui, "These files change with it:", 13.0);
                egui::ScrollArea::vertical().id_salt("back-files").max_height(190.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = HAIR;
                    for f in files.iter().take(200) {
                        ui.horizontal(|ui| {
                            let (t, c) = match str_of(f, "does") { "goes" => ("goes away", ERR_TEXT()), "returns" => ("comes back", ADD_TEXT()), _ => ("as it was", MUTED()) };
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(t).font(sans(12.5)).color(c));
                                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                    ui.add(egui::Label::new(RichText::new(str_of(f, "path")).font(mono(12.0)).color(TEXT())).truncate());
                                });
                            });
                        });
                    }
                    if files.len() > 200 {
                        muted(ui, format!("and {} more", files.len() - 200), 12.5);
                    }
                });
                // what somebody else did since is told by its number: it goes back as well
                let n = files.iter().filter(|f| f["other"] == json!(true)).count();
                if n > 0 {
                    let r = ui.add(egui::Label::new(RichText::new(format!("{} of them were changed after the last answer, not by this chat. Those changes are lost too.", if n == 1 { "1".into() } else { n.to_string() })).font(sans(13.0)).color(WARN())).wrap());
                    probe("back:other", &r);
                }
            }
            ui.horizontal_wrapped(|ui| {
                let both = !files.is_empty();
                if both {
                    let b = primary(ui, true, "Chat and files");
                    probe("back:both", &b);
                    if b.clicked() {
                        go = Some((true, true));
                    }
                }
                let b = if both { button(ui, true, "Only the chat") } else { primary(ui, true, "Take the chat back") };
                probe("back:chat", &b);
                if b.clicked() {
                    go = Some((true, false));
                }
                if both {
                    let b = button(ui, true, "Only the files");
                    probe("back:files", &b);
                    if b.clicked() {
                        go = Some((false, true));
                    }
                }
                let b = button(ui, true, "Leave it");
                probe("back:no", &b);
                close |= b.clicked();
            });
            muted(ui, "You can undo this until your next message.", 12.5);
        });
        if let Some((chat, files)) = go {
            self.back.ask = None;
            let s = sid.clone();
            self.op(Op::Back(BackOp::Done { sid }), move |be| be.point_back(&s, at, chat, files));
        } else if close || r.should_close() {
            self.back.ask = None;
        }
    }

    // ---------------------------------------------------------------- the changes
    fn back_shown(&self) -> bool {
        self.back.open.as_ref().is_some_and(|o| self.cur_session().as_deref() == Some(o.0.as_str()))
    }
    /// beside the chat where there is room for both, else over it
    pub(super) fn back_panel(&mut self, ui: &mut Ui) {
        if !self.back_shown() {
            return;
        }
        let all = ui.available_rect_before_wrap();
        if all.width() >= WIDTH.0 + CHAT {
            let w = (all.width() * 0.5).clamp(WIDTH.0, WIDTH.1).min(all.width() - CHAT);
            egui::Panel::right("changes").exact_size(w).resizable(false).show_separator_line(false).frame(egui::Frame::new()).show(ui, |ui| {
                let r = ui.max_rect();
                super::uitest::probe_at("changes:panel", r);
                ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, LINE()));
                self.back_in(ui);
            });
        }
    }
    pub(super) fn back_over(&mut self, ctx: &egui::Context, sheet: Rect) {
        if !self.back_shown() || sheet.width() >= WIDTH.0 + CHAT {
            return;
        }
        egui::Area::new(egui::Id::new("changes-over")).order(egui::Order::Middle).constrain(false).fixed_pos(sheet.min).show(ctx, |ui| {
            super::pointer::ground(ui.interact(sheet, egui::Id::new("changes-ground"), Sense::click()));
            super::uitest::probe_at("changes:panel", sheet);
            ui.painter().rect(sheet, BOX, BG(), Stroke::new(1.0, LINE()), egui::StrokeKind::Inside);
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(sheet).layout(Layout::top_down(Align::Min)));
            self.back_in(&mut u);
        });
    }
    fn back_in(&mut self, ui: &mut Ui) {
        egui::Frame::new().inner_margin(pad4(WIDE, WIDE, PAD, GAP)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let view = self.back.view.clone();
            let files = view.as_ref().and_then(|v| v.as_ref().ok()).and_then(|v| v["files"].as_array().cloned()).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.label(RichText::new(if files.is_empty() { "Changes".to_string() } else { files_line(files.len() as u64) }).font(display(17.0)).color(TEXT()));
                let sum = |k: &str| files.iter().filter_map(|f| f[k].as_u64()).sum::<u64>();
                counts(ui, sum("plus"), sum("minus"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_button(ui, true, ic::CLOSE, false, "Close");
                    probe("changes:close", &b);
                    if b.clicked() {
                        self.back.open = None;
                    }
                });
            });
            // the comments wait here until they are sent
            let n = self.back.said.len();
            if n > 0 {
                ui.horizontal(|ui| {
                    let b = primary(ui, !self.sending, &if n == 1 { "Send 1 comment".to_string() } else { format!("Send {} comments", n) });
                    probe("changes:send", &b);
                    if b.clicked() {
                        let t = message(&std::mem::take(&mut self.back.said));
                        if let Some((sid, _)) = self.back.open.take() {
                            self.send_prompt(sid, t, vec![]);
                        }
                    }
                    let b = button(ui, true, "Drop them");
                    if b.clicked() {
                        self.back.said.clear();
                    }
                });
            }
            egui::ScrollArea::vertical().id_salt("changes-scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(ui.available_width() - 6.0);
                match &view {
                    None => {
                        muted(ui, "Reading...", 13.0);
                    }
                    Some(Err(e)) => {
                        muted(ui, e.as_str(), 13.0);
                    }
                    Some(Ok(_)) if files.is_empty() => {
                        muted(ui, "This answer changed no file.", 13.0);
                    }
                    Some(Ok(_)) => files.iter().for_each(|f| self.back_file(ui, f)),
                }
                ui.add_space(WIDE);
            });
        });
    }
    fn back_file(&mut self, ui: &mut Ui, f: &Value) {
        let path = str_of(f, "path").to_string();
        let shut = self.back.shut.contains(&path);
        ui.add_space(TIGHT);
        let r = ui
            .horizontal(|ui| {
                ui.set_min_height(28.0);
                ui.spacing_mut().item_spacing.x = GAP;
                icon(ui, if shut { ic::RIGHT } else { ic::DOWN }, 9.0, MUTED());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(m) = f["minus"].as_u64().filter(|m| *m > 0) {
                        ui.label(RichText::new(format!("\u{2212}{}", m)).font(din(13.0)).color(ERR_TEXT()));
                    }
                    if let Some(p) = f["plus"].as_u64().filter(|p| *p > 0) {
                        ui.label(RichText::new(format!("+{}", p)).font(din(13.0)).color(ADD_TEXT()));
                    }
                    let how = match str_of(f, "how") { "created" => "new", "deleted" => "deleted", _ => "" };
                    if !how.is_empty() {
                        muted(ui, how, 12.5);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&path).font(bold(13.0)).color(TEXT())).selectable(false).truncate());
                    });
                });
            })
            .response;
        let r = ui.interact(r.rect, ui.id().with(("change", &path)), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &path));
        probe(&format!("change:{}", path), &r);
        if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            if shut {
                self.back.shut.remove(&path);
            } else {
                self.back.shut.insert(path.clone());
            }
        }
        if shut {
            return;
        }
        let Some(d) = f["diff"].as_str() else {
            muted(ui, if f["long"] == json!(true) { "Too long to show here." } else { "It has no text to show." }, 12.5);
            return;
        };
        let rows = diff_rows(&super::chainui::diff_lines(d));
        egui::Frame::new().fill(CODE_BG()).corner_radius(SMALL).inner_margin(pad(0.0, TIGHT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, row) in rows.iter().enumerate() {
                match row {
                    DiffRow::File { .. } => {}
                    DiffRow::Gap(_) => {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 14.0), Sense::hover());
                        for x in [0.0, 4.0, 8.0] {
                            ui.painter().circle_filled(egui::pos2(r.left() + 25.0 + x, r.center().y), 1.0, MUTED());
                        }
                    }
                    DiffRow::Line { kind, no, text } => self.back_line(ui, &path, i, *kind, *no, text),
                }
            }
        });
    }
    /// one line of a change: a press writes a comment under it
    fn back_line(&mut self, ui: &mut Ui, path: &str, i: usize, kind: char, no: Option<u32>, text: &str) {
        let (fg, bg) = match kind {
            '+' => (ADD_TEXT(), alpha(OK(), 0.13)),
            '-' => (ERR_TEXT(), alpha(BAD(), 0.14)),
            _ => (PRE_TEXT(), Color32::TRANSPARENT),
        };
        let (w, gut, font) = (ui.available_width(), 46.0, mono(12.0));
        let lh = ui.fonts_mut(|f| f.row_height(&font));
        let mut job = egui::text::LayoutJob::simple(text.to_string(), font, fg, (w - gut - PAD).max(40.0));
        job.wrap.break_anywhere = true;
        let g = ui.fonts_mut(|f| f.layout_job(job));
        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, g.size().y.max(lh)), if no.is_some() { Sense::click() } else { Sense::hover() });
        if ui.is_rect_visible(r) {
            let p = ui.painter();
            p.rect_filled(r, 0.0, bg);
            if resp.hovered() && no.is_some() {
                p.rect_filled(r, 0.0, alpha(ACCENT(), 0.10));
                p.text(egui::pos2(r.left() + PAD, r.top() + lh / 2.0), egui::Align2::CENTER_CENTER, ic::ADD, icons(9.0), ACCENT());
            }
            if let Some(n) = no {
                p.text(egui::pos2(r.left() + gut - PAD, r.top() + lh / 2.0), egui::Align2::RIGHT_CENTER, n.to_string(), din(11.5), alpha(MUTED(), 0.75));
            }
            p.galley(egui::pos2(r.left() + gut, r.top()), g, fg);
        }
        let Some(no) = no else { return };
        // (the sign in front of a line is not part of it)
        let code = text.strip_prefix([kind, ' ']).unwrap_or(text).to_string();
        let here = |s: &Said| s.path == path && s.no == no && s.code == code;
        probe(&format!("line:{}:{}", path, i), &resp);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            let old = self.back.said.iter().position(here).map(|i| self.back.said.remove(i));
            self.back.on = Some(old.unwrap_or(Said { path: path.into(), no, code: code.clone(), words: String::new() }));
            self.back.fresh = true;
        }
        for s in self.back.said.iter().filter(|s| here(s)) {
            egui::Frame::new().fill(alpha(ACCENT(), 0.12)).inner_margin(pad4(gut, PAD, TIGHT, TIGHT)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(&s.words).font(sans(13.0)).color(TEXT())).wrap());
            });
        }
        if self.back.on.as_ref().is_some_and(here) {
            let mut s = self.back.on.take().unwrap();
            let mut keep = true;
            egui::Frame::new().fill(BG2()).inner_margin(pad4(gut, PAD, TIGHT, TIGHT)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ok = !s.words.trim().is_empty();
                    let b = button(ui, ok, "Add");
                    probe("changes:add", &b);
                    let id = egui::Id::unique("change-words");
                    let e = ui.add(TextEdit::singleline(&mut s.words).id(id).hint_text("What about this line?").margin(pad(PAD, TIGHT)).desired_width(ui.available_width()));
                    probe("changes:words", &e);
                    if std::mem::take(&mut self.back.fresh) {
                        e.request_focus();
                    }
                    if b.clicked() || ok && e.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.back.said.push(s.clone());
                        keep = false;
                    } else if e.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        keep = false;
                    }
                }));
            });
            if keep {
                self.back.on = Some(s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn comments_are_one_message_that_names_each_line() {
        let s = |no, code: &str, words: &str| Said { path: "src/a.rs".into(), no, code: code.into(), words: words.into() };
        assert_eq!(message(&[s(12, "    let x = 5;", "use a constant ")]), "About what you changed:\n- src/a.rs, line 12 (`let x = 5;`): use a constant");
        let t = message(&[s(1, "a `b`", "why?"), s(2, &"y".repeat(300), "shorter")]);
        assert!(t.starts_with("About what you changed, line by line:\n- src/a.rs, line 1 (`a 'b'`): why?\n") && t.len() < 260, "{}", t);
    }
}
