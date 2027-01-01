// The panel "Folder" beside a chat that belongs to no project: its folder, git, tests, files, a copy of its own, and what was allowed
// there for good. It opens from the folder's name under the message box and with /folder. What it does: src\place.rs.
use super::{backui, theme::*, uitest::probe, App, Op};
use crate::util::{basename, now_ms, str_of};
use eframe::egui::{self, vec2, Align, Frame, Layout, Rect, RichText, Sense, Stroke, Ui};
use serde_json::{json, Value};

pub const WIDTH: f32 = 340.0;
/// so much stays free for the chat beside it
const CHAT: f32 = 480.0;
const FEW: usize = 8;

#[derive(Default)]
pub struct PlaceUi {
    pub open: bool,
    sid: String,
    view: Option<Result<Value, String>>,
    due: bool,
    asked: bool,
    /// one of its buttons is at work
    busy: bool,
    /// what the last one said: good or not
    said: Option<(bool, String)>,
    msg: String,
    cmd: String,
    /// the folder is being changed
    moving: bool,
    to: String,
    /// the files: shown or not, where, and what is there
    files_on: bool,
    rel: String,
    files: Option<Result<Value, String>>,
    file: Option<Result<Value, String>>,
    /// ending the copy asks first
    ask: Option<String>,
    /// a question about the pull request: "merge", or "undo" with its text
    pull_ask: Option<(&'static str, String)>,
}
pub enum PlaceOp {
    View,
    Files,
    File,
    Done(&'static str),
    Picked,
}
fn code(ui: &mut Ui, t: &str) {
    Frame::new().fill(BG3()).corner_radius(SMALL).inner_margin(pad(GAP, TIGHT)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::both().id_salt("place-code").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(t).font(mono(12.0)).color(TEXT())).extend());
        });
    });
}
fn head(ui: &mut Ui, t: &str) {
    ui.add_space(WIDE);
    ui.label(RichText::new(t).font(bold(13.5)).color(TEXT()));
    ui.add_space(HAIR);
}
/// one line that is cut at the panel's edge, whole when it is pointed at
fn cut(ui: &mut Ui, t: RichText, whole: &str) -> egui::Response {
    ui.add(egui::Label::new(t).truncate().sense(Sense::hover())).on_hover_text(whole.to_string())
}

impl App {
    pub(super) fn place_toggle(&mut self, open: Option<bool>) {
        self.folderp.open = open.unwrap_or(!self.folderp.open);
        self.folderp.due = self.folderp.open;
        if self.folderp.open {
            self.room.open = false;
            self.back_shut();
        }
    }
    /// a chat without a project is open: that is the one with a folder of its own
    pub(super) fn place_chat(&self) -> Option<String> {
        let r = self.cur_row()?;
        (self.composer_shown() && !self.new_chat() && !self.cur_research() && !r["project"].is_string() && r["file"].is_string()).then(|| str_of(r, "id").to_string())
    }
    pub(super) fn place_shown(&self) -> bool {
        self.folderp.open && self.place_chat().is_some()
    }
    pub(super) fn place_event(&mut self, sid: &str) {
        self.folderp.due |= self.folderp.sid == sid;
    }
    pub(super) fn on_place(&mut self, sid: &str, op: PlaceOp, r: Result<Value, String>) {
        if self.folderp.sid != sid {
            // (another chat is open by now: what did not work there is said all the same)
            if let (PlaceOp::Done(_), Err(e)) = (&op, &r) {
                let name = self.sessions.iter().find(|r| str_of(r, "id") == sid).map(|r| str_of(r, "title").to_string()).unwrap_or_default();
                self.alert = Some(format!("In \"{}\": {}", name, e));
            }
            return;
        }
        let p = &mut self.folderp;
        match op {
            PlaceOp::View => {
                p.asked = false;
                if let Ok(v) = &r {
                    if p.cmd.is_empty() {
                        p.cmd = v["tests"]["cmd"].as_str().or(v["tests"]["guess"].as_str()).unwrap_or("").to_string();
                    }
                }
                p.view = Some(r);
            }
            PlaceOp::Files => p.files = Some(r),
            PlaceOp::File => p.file = Some(r),
            PlaceOp::Picked => {
                if let Ok(Value::String(d)) = r {
                    self.place_move(d);
                }
            }
            PlaceOp::Done(what) => {
                (p.busy, p.due) = (false, true);
                p.said = match (r, what) {
                    (Err(e), _) => Some((false, e)),
                    (Ok(v), _) if v["ask"].is_string() && what == "end" => {
                        p.ask = v["ask"].as_str().map(String::from);
                        None
                    }
                    (Ok(v), "pull-undo") if v["ask"].is_string() => {
                        p.pull_ask = v["ask"].as_str().map(|t| ("undo", t.to_string()));
                        None
                    }
                    (Ok(v), "pull-open") if v["ask"].is_string() => None,
                    (Ok(v), "pull-open") => Some((true, if v["pull"]["number"].is_u64() { "The pull request is open.".into() } else { "The branch is pushed. Finish the pull request on the page that opens.".into() })),
                    (Ok(v), "pull-merge") => Some((true, str_of(&v, "say").to_string())),
                    (Ok(v), "bring") => Some((true, match v["files"].as_array().map(|l| l.len()).unwrap_or(0) { 1 => "1 file was copied into your folder.".into(), n => format!("{} files were copied into your folder.", n) })),
                    (Ok(_), "commit") => {
                        p.msg.clear();
                        Some((true, "Committed.".into()))
                    }
                    (Ok(v), "push") if v["ask"].is_null() => Some((true, "Pushed.".into())),
                    (Ok(_), "pull") => Some((true, "The folder is up to date.".into())),
                    (Ok(_), "move" | "copy" | "end") => {
                        (p.moving, p.ask, p.files, p.file, p.view) = (false, None, None, None, None);
                        (p.rel, p.to, p.cmd) = Default::default();
                        None
                    }
                    (Ok(v), "project") => {
                        p.open = false;
                        let pid = str_of(&v, "pid").to_string();
                        self.select(&pid);
                        return;
                    }
                    _ => None,
                };
            }
        }
    }
    fn place_do(&mut self, what: &'static str, f: impl FnOnce(&std::sync::Arc<crate::core::Shared>, &str) -> Result<Value, String> + Send + 'static) {
        let sid = self.folderp.sid.clone();
        (self.folderp.busy, self.folderp.said) = (true, None);
        self.op(Op::Place { sid: sid.clone(), op: PlaceOp::Done(what) }, move |be| f(be, &sid));
    }
    pub(super) fn place_go(&mut self, to: String) {
        self.place_ready();
        self.place_move(to);
    }
    fn place_move(&mut self, to: String) {
        self.place_do("move", move |be, s| be.chat_move(s, &to));
    }
    fn place_files(&mut self, rel: String) {
        (self.folderp.rel, self.folderp.file) = (rel.clone(), None);
        let sid = self.folderp.sid.clone();
        self.op(Op::Place { sid: sid.clone(), op: PlaceOp::Files }, move |be| be.chat_files(&sid, &rel));
    }
    fn place_ready(&mut self) {
        let sid = self.place_chat().unwrap_or_default();
        if self.folderp.sid != sid {
            self.folderp = PlaceUi { open: true, due: true, sid: sid.clone(), ..Default::default() };
        }
        if self.folderp.due && !self.folderp.asked {
            (self.folderp.due, self.folderp.asked) = (false, true);
            self.op(Op::Place { sid: sid.clone(), op: PlaceOp::View }, move |be| be.chat_place(&sid));
        }
    }
    /// the test of cut-off words: the panel with everything in it and long names
    pub(super) fn ut_place(&mut self, long: &str) {
        let sid = self.place_chat().unwrap_or_default();
        let files: Vec<Value> = ["??", "M", "D", "UU"].iter().map(|s| json!({"path": format!("a-folder/with/{}.txt", long), "status": s})).collect();
        let v = json!({"name": long, "cwd": format!("D:\\{}", long), "home": format!("D:\\{}", long), "rules": [], "project": {"id": "p", "name": long},
            "git": {"isRepo": true, "branch": long, "changed": 12, "changedFiles": files, "remote": true, "host": "git.example.org", "upstream": "x", "commits": [{"h": "1"}], "pushAsk": long},
            "pull": {"host": "GitHub", "why": null, "merge": true, "repair": true, "undo": true, "lines": [long], "p": {"number": 1234, "title": long, "state": "open", "url": "https://x", "branch": long, "base": long, "auto": {"fix": true}}},
            "tests": {"cmd": long, "last": {"pass": false, "at": 1, "text": long, "cmd": long}}});
        self.folderp = PlaceUi { open: true, sid, asked: true, moving: true, view: Some(Ok(v)), said: Some((false, long.into())), msg: long.into(), cmd: long.into(), ..Default::default() };
    }
    pub(super) fn place_panel(&mut self, ui: &mut Ui) {
        if !self.place_shown() {
            return;
        }
        self.place_ready();
        if ui.available_rect_before_wrap().width() > WIDTH + CHAT {
            egui::Panel::right("place").exact_size(WIDTH).resizable(false).show_separator_line(false).frame(Frame::new()).show(ui, |ui| {
                let r = ui.max_rect();
                super::uitest::probe_at("place:panel", r);
                ui.painter().line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, LINE()));
                self.place_in(ui);
            });
        }
    }
    pub(super) fn place_over(&mut self, ctx: &egui::Context, sheet: Rect) {
        if !self.place_shown() || sheet.width() > WIDTH + CHAT {
            return;
        }
        let w = WIDTH.min(sheet.width() - APART);
        let at = Rect::from_min_max(egui::pos2(sheet.right() - w, sheet.top()), sheet.max);
        egui::Area::new(egui::Id::new("place-over")).order(egui::Order::Middle).constrain(false).fixed_pos(at.min).show(ctx, |ui| {
            super::pointer::ground(ui.interact(at, egui::Id::new("place-ground"), Sense::click()));
            super::uitest::probe_at("place:panel", at);
            ui.painter().rect(at, BOX, BG(), Stroke::new(1.0, LINE()), egui::StrokeKind::Inside);
            let mut u = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(Layout::top_down(Align::Min)));
            self.place_in(&mut u);
        });
    }
    fn place_in(&mut self, ui: &mut Ui) {
        Frame::new().inner_margin(pad4(WIDE, WIDE, PAD, GAP)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let v = self.folderp.view.clone();
            let ok = v.as_ref().and_then(|v| v.as_ref().ok()).cloned();
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_button(ui, true, ic::CLOSE, false, "Close");
                    probe("place:close", &b);
                    if b.clicked() {
                        self.folderp.open = false;
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let n = ok.as_ref().map(|v| str_of(v, "name").to_string()).unwrap_or("Folder".into());
                        cut(ui, RichText::new(&n).font(display(17.0)).color(TEXT()), &n);
                    });
                });
            });
            match v {
                None => _ = muted(ui, "Reading the folder...", 13.0),
                Some(Err(e)) => _ = ui.add(egui::Label::new(RichText::new(e).font(sans(13.0)).color(MUTED())).wrap()),
                Some(Ok(v)) => {
                    egui::ScrollArea::vertical().id_salt("place-scroll").auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_width(ui.available_width() - TIGHT);
                        self.place_where(ui, &v);
                        if let Some((good, t)) = self.folderp.said.clone() {
                            ui.add_space(GAP);
                            let l = ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(if good { OK() } else { BAD() })).wrap());
                            probe("place:said", &l);
                        }
                        if let Some(t) = v["lost"].as_str() {
                            self.place_lost(ui, t, v["copy"].is_object());
                            return;
                        }
                        if v["shared"] != json!(true) {
                            self.place_copy(ui, &v);
                            self.place_git(ui, &v["git"], v["copy"].is_object());
                            self.place_pull(ui, &v["pull"]);
                            self.place_tests(ui, &v["tests"]);
                        }
                        self.place_tree(ui);
                        self.place_rules(ui, &v["rules"]);
                        ui.add_space(WIDE);
                    });
                }
            }
        });
    }
    fn place_where(&mut self, ui: &mut Ui, v: &Value) {
        let (cwd, idle, copy) = (str_of(v, "cwd").to_string(), !self.folderp.busy, v["copy"].is_object());
        cut(ui, RichText::new(str_of(v, "home")).font(mono(12.0)).color(MUTED()), &cwd);
        if v["shared"] == json!(true) {
            ui.add_space(TIGHT);
            ui.add(egui::Label::new(RichText::new("All chats without a folder share this one. Choose a folder of your own to use git, tests and a separate copy.").font(sans(13.0)).color(MUTED())).wrap());
        }
        ui.add_space(GAP);
        ui.horizontal_wrapped(|ui| {
            let b = button(ui, true, "Open folder");
            probe("place:open", &b);
            if b.on_hover_text(if cfg!(windows) { "Open it in Explorer" } else { "Open it in the file manager" }).clicked() {
                let s = self.folderp.sid.clone();
                self.op(Op::Alert, move |be| be.chat_file_open(&s, "", false).map(|_| Value::Null));
            }
            if !copy {
                let b = button(ui, idle, "Change folder");
                probe("place:change", &b);
                if b.on_hover_text("Move this chat to another folder. The model still knows what was said").clicked() {
                    self.folderp.moving = !self.folderp.moving;
                }
                if v["shared"] != json!(true) && v["lost"].is_null() {
                    let p = v["project"]["name"].as_str();
                    let b = button(ui, idle, &p.map_or("Make this a project".into(), |_| "Move into the project".to_string()));
                    probe("place:project", &b);
                    let tip = p.map_or("Turn this folder into a project with an architect and a team. This chat becomes the architect's".into(), |p| format!("The project \"{}\" uses this folder. This chat becomes one of its architect's", p));
                    if b.on_hover_text(tip).clicked() {
                        self.place_do("project", |be, s| be.chat_project(s, ""));
                    }
                }
            }
        });
        if !self.folderp.moving || copy {
            return;
        }
        ui.add_space(GAP);
        let r = ui.add(egui::TextEdit::singleline(&mut self.folderp.to).hint_text(if cfg!(windows) { "D:\\folder" } else { "/home/you/folder" }).font(sans(13.0)).margin(pad(GAP, TIGHT)).desired_width(ui.available_width() - WIDE));
        probe("place:to", &r);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            let b = primary(ui, idle && !self.folderp.to.trim().is_empty(), "Move this chat");
            probe("place:move", &b);
            if b.clicked() || enter && idle && !self.folderp.to.trim().is_empty() {
                self.place_move(self.folderp.to.trim().to_string());
            }
            {
                let b = button(ui, idle, "Browse");
                probe("place:browse", &b);
                if b.clicked() && !self.no_picker() {
                    let sid = self.folderp.sid.clone();
                    self.op(Op::Place { sid, op: PlaceOp::Picked }, move |_| Ok(json!(crate::media::pick_folder(super::outside::open_window() as isize, "The folder this chat works in", std::path::Path::new(&cwd)))));
                }
            }
        });
        for f in self.recent.clone().iter().filter(|f| **f != str_of(v, "cwd")).take(5) {
            let r = super::pickui::row(ui, super::pickui::Row { icon: Some(ic::CLOCK), name: &basename(f), enabled: idle, ..Default::default() }, 0.0);
            if r.on_hover_text(f).clicked() && idle {
                self.place_move(f.clone());
            }
        }
    }
    /// the folder is gone: what can still be done (another folder is chosen above)
    fn place_lost(&mut self, ui: &mut Ui, t: &str, copy: bool) {
        ui.add_space(GAP);
        let l = ui.add(egui::Label::new(RichText::new(t).font(sans(13.5)).color(TEXT())).wrap());
        probe("place:lost", &l);
        if copy {
            ui.add_space(TIGHT);
            let b = button(ui, !self.folderp.busy, "Keep the copy");
            probe("place:keep", &b);
            if b.on_hover_text("The copy becomes a folder of its own, and this chat goes on in it").clicked() {
                self.place_do("copy", |be, s| be.chat_copy_keep(s));
            }
        }
    }
    fn place_copy(&mut self, ui: &mut Ui, v: &Value) {
        let idle = !self.folderp.busy;
        let c = &v["copy"];
        if !c.is_object() {
            // (only where one can be made: a folder with git and a commit that is not kept on this PC)
            if v["locked"] != json!(true) && v["git"]["commits"].as_array().is_some_and(|l| !l.is_empty()) {
                head(ui, "Separate copy");
                ui.add(egui::Label::new(RichText::new("This chat can work in its own copy of the folder. Yours stays unchanged until you bring the changes over.").font(sans(13.0)).color(MUTED())).wrap());
                ui.add_space(TIGHT);
                let b = button(ui, idle, "Work in a copy");
                probe("place:copy", &b);
                if b.clicked() {
                    self.place_do("copy", |be, s| be.chat_copy(s));
                }
            }
            return;
        }
        head(ui, "Works in a separate copy");
        ui.add(egui::Label::new(RichText::new(format!("Changes stay on the branch {} until you bring them over.", str_of(c, "branch"))).font(sans(13.0)).color(MUTED())).wrap());
        ui.add_space(TIGHT);
        if let Some(q) = self.folderp.ask.clone() {
            let l = ui.add(egui::Label::new(RichText::new(q).font(sans(13.5)).color(TEXT())).wrap());
            probe("place:ask", &l);
            ui.horizontal(|ui| {
                let b = danger(ui, idle, "End it and lose them");
                probe("place:end!", &b);
                if b.clicked() {
                    self.place_do("end", |be, s| be.chat_copy_end(s, true));
                }
                if button(ui, true, "Keep the copy").clicked() {
                    self.folderp.ask = None;
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let b = primary(ui, idle, "Bring changes over");
            probe("place:bring", &b);
            if b.on_hover_text("Copy its changed files into your folder. Stops if you changed the same files yourself meanwhile").clicked() {
                self.place_do("bring", |be, s| be.chat_copy_bring(s));
            }
            let b = button(ui, idle, "End the copy");
            probe("place:end", &b);
            if b.on_hover_text("Delete the copy. The chat works in your folder again").clicked() {
                self.place_do("end", |be, s| be.chat_copy_end(s, false));
            }
        });
    }
    fn place_git(&mut self, ui: &mut Ui, g: &Value, copy: bool) {
        let idle = !self.folderp.busy;
        if g["isRepo"] != json!(true) {
            head(ui, "Git");
            muted(ui, crate::place::no_git(g), 13.0);
            return;
        }
        head(ui, &format!("Git, branch {}", g["branch"].as_str().unwrap_or("?")));
        let files = g["changedFiles"].as_array().cloned().unwrap_or_default();
        let n = g["changed"].as_u64().unwrap_or(0) as usize;
        muted(ui, if n == 0 { "Everything is committed.".into() } else { backui::files_line(n as u64) }, 13.0);
        for f in files.iter().take(FEW) {
            let (c, col) = match str_of(f, "status").trim().chars().next() {
                Some('?' | 'A') => ("new", OK()),
                Some('D') => ("deleted", BAD()),
                Some('U') => ("conflict", BAD()),
                _ => ("changed", WARN()),
            };
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(52.0, 18.0), Sense::hover());
                ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, c, din(12.5), col);
                cut(ui, RichText::new(str_of(f, "path")).font(mono(12.0)).color(TEXT()), str_of(f, "path"));
            });
        }
        if n > FEW {
            muted(ui, format!("and {} more", n - FEW), 12.5);
        }
        // (a copy commits by itself, and its work goes over with the button above)
        if copy {
            return;
        }
        ui.add_space(TIGHT);
        if n > 0 {
            let r = ui.add(egui::TextEdit::multiline(&mut self.folderp.msg).desired_rows(1).hint_text("Commit message: what changed").font(sans(13.0)).margin(pad(GAP, TIGHT)).desired_width(ui.available_width() - WIDE));
            probe("place:msg", &r);
        }
        ui.horizontal_wrapped(|ui| {
            if n > 0 {
                let b = primary(ui, idle && !self.folderp.msg.trim().is_empty(), "Commit");
                probe("place:commit", &b);
                if b.on_hover_text("Save all changed files as a commit on this branch").clicked() {
                    let m = self.folderp.msg.trim().to_string();
                    self.place_do("commit", move |be, s| be.chat_commit(s, &m));
                }
            }
            if g["remote"] == json!(true) {
                let host = g["host"].as_str().unwrap_or("its server");
                let b = button(ui, idle, "Push");
                probe("place:push", &b);
                if b.on_hover_text(format!("Upload your commits to {}", host)).clicked() {
                    self.place_do("push", |be, s| be.chat_push(s, false));
                }
                let b = button(ui, idle && g["upstream"].is_string(), "Pull");
                probe("place:pull", &b);
                if b.on_hover_text(format!("Download new commits from {}. Works only when nothing has to be merged", host)).clicked() {
                    self.place_do("pull", |be, s| be.chat_pull(s));
                }
            }
        });
        if let Some(q) = g["pushAsk"].as_str() {
            ui.add_space(GAP);
            let l = ui.add(egui::Label::new(RichText::new(q).font(sans(13.5)).color(TEXT())).wrap());
            probe("place:push:ask", &l);
            let b = button(ui, idle, "Push anyway");
            probe("place:push!", &b);
            if b.clicked() {
                self.place_do("push", |be, s| be.chat_push(s, true));
            }
        }
    }
    /// this chat's pull request (src/chatpull.rs)
    fn place_pull(&mut self, ui: &mut Ui, v: &Value) {
        if !v.is_object() {
            return;
        }
        let idle = !self.folderp.busy;
        let (p, host) = (&v["p"], str_of(v, "host"));
        let open = crate::pulls::is_open(p);
        head(ui, "Pull request");
        if !open {
            if p.is_object() {
                muted(ui, format!("{}{}", p["number"].as_u64().map(|n| format!("The last one, #{}, is ", n)).unwrap_or("The last one is ".into()), str_of(p, "state")), 13.0);
            }
            let why = v["why"].as_str();
            muted(ui, why.unwrap_or("Your commits that are not on the main branch there yet go up on a branch of their own."), 13.0);
            ui.add_space(TIGHT);
            let b = button(ui, idle && why.is_none(), "Open a pull request");
            probe("place:pr:open", &b);
            if b.on_hover_text(format!("Push this work and ask on {} to merge it", host)).clicked() {
                self.place_do("pull-open", |be, s| {
                    let r = be.chat_pull_open(s, false)?;
                    if r["pull"].is_object() && r["pull"]["url"].is_null() {
                        let _ = be.chat_pull_page(s);
                    }
                    Ok(r)
                });
            }
            return;
        }
        let name = p["number"].as_u64().map(|n| format!("#{} ", n)).unwrap_or_default();
        cut(ui, RichText::new(format!("{}{}", name, str_of(p, "title"))).font(sans(13.5)).color(TEXT()), str_of(p, "title"));
        let (t, col) = super::pullsui::stand(p);
        ui.label(RichText::new(t).font(din(12.5)).color(col));
        for l in v["lines"].as_array().into_iter().flatten().filter_map(|l| l.as_str()) {
            let r = ui.add(egui::Label::new(RichText::new(l).font(sans(13.0)).color(MUTED())).wrap());
            probe("place:pr:line", &r);
        }
        ui.add_space(TIGHT);
        if let Some((what, q)) = self.folderp.pull_ask.clone() {
            let l = ui.add(egui::Label::new(RichText::new(q).font(sans(13.5)).color(TEXT())).wrap());
            probe("place:pr:ask", &l);
            ui.horizontal(|ui| {
                let b = if what == "undo" { danger(ui, idle, "Take it back") } else { primary(ui, idle, "Merge") };
                probe("place:pr:yes", &b);
                if b.clicked() {
                    self.folderp.pull_ask = None;
                    if what == "undo" {
                        self.place_do("pull-undo", |be, s| be.chat_pull_undo(s, true));
                    } else {
                        self.place_do("pull-merge", |be, s| be.chat_pull_merge(s, false, now_ms()));
                    }
                }
                let b = button(ui, true, "Cancel");
                probe("place:pr:no", &b);
                if b.clicked() {
                    self.folderp.pull_ask = None;
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if v["merge"] == json!(true) {
                let b = primary(ui, idle, "Merge");
                probe("place:pr:merge", &b);
                if b.on_hover_text(format!("Merge it into {} on {}", str_of(p, "base"), host)).clicked() {
                    self.folderp.pull_ask = Some(("merge", format!("Merge {}into {} on {}? Your folder then goes back to {} and gets the newest of it.", name, str_of(p, "base"), host, str_of(p, "base"))));
                }
            }
            if v["repair"] == json!(true) {
                let b = button(ui, idle, "Repair");
                probe("place:pr:fix", &b);
                if b.on_hover_text("Tell the model what is wrong. When it is done and the tests pass, everything changed in this folder is committed and added to the pull request").clicked() {
                    self.place_do("pull-fix", |be, s| be.chat_pull_fix(s, false));
                }
            }
            if v["undo"] == json!(true) {
                let b = button(ui, idle, "Take the repair back");
                probe("place:pr:undo", &b);
                if b.on_hover_text("Go back to the last commit. What the unfinished repair changed in the folder is removed").clicked() {
                    self.place_do("pull-undo", |be, s| be.chat_pull_undo(s, false));
                }
            }
            let b = button(ui, idle, "Refresh");
            probe("place:pr:look", &b);
            if b.on_hover_text(format!("Ask {} how it stands now", host)).clicked() {
                self.place_do("pull-look", |be, s| be.chat_pull_look(s));
            }
            let b = button(ui, true, "Open the page");
            probe("place:pr:page", &b);
            if b.on_hover_text(format!("Show it on {} in your browser", host)).clicked() {
                self.place_do("pull-page", |be, s| be.chat_pull_page(s));
            }
        });
        if p["number"].is_u64() {
            ui.add_space(TIGHT);
            for (k, t, say) in [
                ("fix", "Repair it by itself", "On: the model is told when a check fails, a reviewer asks for changes, or it no longer fits, and its repair is added. Off: you press Repair"),
                ("merge", "Merge it by itself", "On: it is merged once its checks pass, it fits and nobody wrote anything on it. Off: you press Merge"),
            ] {
                let on = p["auto"][k] == json!(true);
                ui.horizontal(|ui| {
                    let b = switch(ui, idle, on, t);
                    probe(&format!("place:pr:auto:{}", k), &b);
                    if b.clicked() {
                        self.place_do("pull-set", move |be, s| be.chat_pull_set(s, k, !on));
                    }
                    ui.label(RichText::new(t).font(sans(13.0)).color(TEXT())).on_hover_text(say);
                });
            }
        }
    }
    fn place_tests(&mut self, ui: &mut Ui, t: &Value) {
        head(ui, "Tests");
        let (last, running) = (&t["last"], t["last"]["running"] == json!(true));
        let r = ui.add(egui::TextEdit::multiline(&mut self.folderp.cmd).desired_rows(1).hint_text("Test command, like npm test").font(mono(12.5)).margin(pad(GAP, TIGHT)).desired_width(ui.available_width() - WIDE));
        probe("place:cmd", &r);
        // (a long command goes on in the next line of the box, and stays one command)
        if self.folderp.cmd.contains('\n') {
            self.folderp.cmd = self.folderp.cmd.replace('\n', " ");
        }
        ui.horizontal(|ui| {
            let b = button(ui, !running && !self.folderp.cmd.trim().is_empty(), "Run the tests");
            probe("place:test", &b);
            if b.clicked() {
                let (c, sid) = (self.folderp.cmd.trim().to_string(), self.folderp.sid.clone());
                // (it may take minutes, and the other buttons stay usable meanwhile)
                self.op(Op::Place { sid: sid.clone(), op: PlaceOp::Done("test") }, move |be| be.chat_test(&sid, &c));
            }
            if running {
                ui.spinner();
                muted(ui, "Running", 13.0);
            }
        });
        if running || !last.is_object() {
            return;
        }
        let pass = last["pass"] == json!(true);
        let how = if last["timedOut"] == json!(true) { "Stopped after 10 minutes".into() } else if pass { "Passed".to_string() } else { "Failed".into() };
        let l = ui.label(RichText::new(format!("{}, {:.1} s", how, last["ms"].as_f64().unwrap_or(0.0) / 1000.0)).font(bold(13.0)).color(if pass { OK() } else { BAD() }));
        probe("place:tested", &l);
        if pass {
            return;
        }
        let out = str_of(last, "output");
        let tail: Vec<&str> = out.trim_end().lines().rev().take(40).collect();
        let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
        code(ui, &tail);
        ui.add_space(TIGHT);
        let b = button(ui, true, "Ask the model to fix it");
        probe("place:fix", &b);
        if b.on_hover_text("Put the command and its output into the message box").clicked() {
            let t = format!("I ran the tests with `{}` and they failed. Find the cause and fix it, without weakening a test.\n\n```\n{}\n```", str_of(last, "cmd"), tail);
            self.words_back(t, vec![]);
        }
    }
    fn place_tree(&mut self, ui: &mut Ui) {
        head(ui, "Files");
        if !self.folderp.files_on {
            let b = button(ui, true, "Show files");
            probe("place:files", &b);
            if b.clicked() {
                self.folderp.files_on = true;
                self.place_files(String::new());
            }
            return;
        }
        let rel = self.folderp.rel.clone();
        if let Some(f) = self.folderp.file.clone() {
            return self.place_text(ui, f);
        }
        if !rel.is_empty() {
            let up = rel.rsplit_once('/').map(|x| x.0.to_string()).unwrap_or_default();
            let r = super::pickui::row(ui, super::pickui::Row { icon: Some(ic::UP), name: &rel, ..Default::default() }, 0.0);
            probe("place:up", &r);
            if r.on_hover_text("Go to the folder above").clicked() {
                self.place_files(up);
                return;
            }
        }
        match self.folderp.files.clone() {
            None => _ = muted(ui, "Reading...", 13.0),
            Some(Err(e)) => _ = ui.add(egui::Label::new(RichText::new(e).font(sans(13.0)).color(MUTED())).wrap()),
            Some(Ok(v)) => {
                let l = v["list"].as_array().cloned().unwrap_or_default();
                if l.is_empty() {
                    muted(ui, "This folder is empty.", 13.0);
                }
                for e in &l {
                    let (n, dir) = (str_of(e, "name"), e["dir"] == json!(true));
                    let r = super::pickui::row(ui, super::pickui::Row { icon: Some(if dir { ic::FOLDER } else { ic::FILE }), name: n, ..Default::default() }, 0.0);
                    probe(&format!("place:f:{}", n), &r);
                    if r.clicked() {
                        let to = if rel.is_empty() { n.to_string() } else { format!("{}/{}", rel, n) };
                        if dir {
                            self.place_files(to);
                        } else {
                            let sid = self.folderp.sid.clone();
                            self.op(Op::Place { sid: sid.clone(), op: PlaceOp::File }, move |be| be.chat_file(&sid, &to));
                        }
                    }
                }
                if v["more"].as_u64().unwrap_or(0) > 0 {
                    muted(ui, format!("and {} more. Open the folder to see all of them", v["more"]), 12.5);
                }
            }
        }
    }
    fn place_text(&mut self, ui: &mut Ui, f: Result<Value, String>) {
        let v = match f {
            Ok(v) => v,
            Err(e) => json!({"rel": "", "why": e}),
        };
        let rel = str_of(&v, "rel").to_string();
        let r = super::pickui::row(ui, super::pickui::Row { icon: Some(ic::UP), name: if rel.is_empty() { "Back" } else { &rel }, ..Default::default() }, 0.0);
        probe("place:up", &r);
        if r.on_hover_text("Back to the files").clicked() {
            self.folderp.file = None;
            return;
        }
        if !rel.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let b = button(ui, true, "Mention it");
                probe("place:name", &b);
                if b.on_hover_text("Put @ and its name into the message box, so the model reads it").clicked() {
                    let at = if rel.contains(' ') { format!("@\"{}\" ", rel) } else { format!("@{} ", rel) };
                    let t = if self.msg.is_empty() || self.msg.ends_with(char::is_whitespace) { at } else { format!(" {}", at) };
                    self.msg.push_str(&t);
                }
                if v["runs"] != json!(true) {
                    let b = button(ui, true, "Open");
                    probe("place:view", &b);
                    if b.on_hover_text("Open it in its usual program").clicked() {
                        let (s, r) = (self.folderp.sid.clone(), rel.clone());
                        self.op(Op::Alert, move |be| be.chat_file_open(&s, &r, false).map(|_| Value::Null));
                    }
                }
                if button(ui, true, "Show in folder").clicked() {
                    let (s, r) = (self.folderp.sid.clone(), rel.clone());
                    self.op(Op::Alert, move |be| be.chat_file_open(&s, &r, true).map(|_| Value::Null));
                }
            });
            ui.add_space(TIGHT);
        }
        match v["text"].as_str() {
            Some(t) if !t.is_empty() => code(ui, &t.lines().take(2000).collect::<Vec<_>>().join("\n")),
            Some(_) => _ = muted(ui, "This file is empty.", 13.0),
            None => _ = muted(ui, str_of(&v, "why"), 13.0),
        }
    }
    fn place_rules(&mut self, ui: &mut Ui, l: &Value) {
        let l = l.as_array().cloned().unwrap_or_default();
        if l.is_empty() {
            return;
        }
        head(ui, "Always allowed in this folder");
        for r in l {
            let id = str_of(&r, "id").to_string();
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_button(ui, true, ic::CLOSE, false, "Remove: ask me again");
                    probe(&format!("place:rule:{}", id), &b);
                    if b.clicked() {
                        let i = id.clone();
                        self.place_do("rule", move |be, _| be.chat_rule_remove(&i).map(|_| Value::Null));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| cut(ui, RichText::new(str_of(&r, "label")).font(sans(13.0)).color(TEXT()), str_of(&r, "label")));
                });
            });
        }
    }
}
