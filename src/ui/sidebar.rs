// Left sidebar, on the desk itself: start something, find something, the projects, the chats. What is needed less often (My
// PCs and phone, Research, Updates, Look, the archive) sits behind the line at its foot. In a narrow window the sidebar is
// away and comes in from the left (mod.rs).
use super::pickui::{flyout, row, Fly, Row};
use super::theme::*;
use super::uitest::probe;
use super::{App, Confirm, Op};
use crate::util::{ago, group, js_string, local_day, now_ms, str_of};
use eframe::egui::{self, Align, Align2, Frame, Id, Layout, RichText, Sense, TextEdit, UiBuilder};
use serde_json::{json, Value};

impl App {
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        let side_w = ui.available_width().min(260.0);
        ui.set_max_width(side_w);
        // the foot stays; everything above it scrolls
        egui::Panel::bottom("sidefoot").resizable(false).show_separator_line(false).frame(Frame::new().inner_margin(pad4(0.0, 0.0, TIGHT, 0.0))).show(ui, |ui| self.foot_rows(ui));
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), Sense::hover());
            self.look.logo(ui, rect.center(), 24.0);
            ui.add(egui::Label::new(RichText::new("Vabrik").font(display(17.0)).color(TEXT())).selectable(false));
        });
        ui.add_space(GAP);
        if head_row(ui, "newsession", ic::ADD, "New chat", "Ctrl+N").clicked() {
            self.start_page();
        }
        if head_row(ui, "findrow", ic::SEARCH, "Search", "Ctrl+K").on_hover_text("Search chats, projects and weaves (Ctrl+K)").clicked() {
            self.side_open = false;
            self.palette_toggle();
        }
        // where the lists have no room of their own (a very low window, large letters) all of them scroll as one
        if ui.available_height() < 380.0 {
            egui::ScrollArea::vertical().id_salt("side-low").auto_shrink([false, false]).show(ui, |ui| self.side_lists(ui, true));
        } else {
            self.side_lists(ui, false);
        }
    }
    fn side_lists(&mut self, ui: &mut egui::Ui, low: bool) {
        if self.desk.inbox || self.waiting_count() > 0 || self.new_replies() > 0 {
            self.inbox_row(ui);
        }
        self.work_panel(ui);
        ui.add_space(GAP);
        self.projects_panel(ui);
        ui.add_space(GAP);
        self.sessions_panel(ui, low);
    }

    /// the page of a new chat: the cursor is in the message box, and nothing is made before something is sent
    pub(super) fn start_page(&mut self) {
        self.flash = None;
        self.pages_away();
        self.go_to(None);
        self.place_back();
        self.focus_msg = true;
        self.sync_search_scope();
        self.schedule_chain_check();
    }
    /// every page that lies over the chats is closed, and the sidebar of a narrow window with it
    pub(super) fn pages_away(&mut self) {
        self.pj.nodes.open = false;
        self.pj.upd.open = false;
        self.pj.res.open = false;
        self.pj.pages.chat = None;
        self.desk.inbox = false;
        self.pick.open = None;
        self.side_open = false;
        self.sr.away();
    }

    /// the foot: what is opened to work with and not needed every day, and under it Settings. That one says something only when the
    /// local model loads or broke off
    fn foot_rows(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.y = HAIR;
        let line = |ui: &mut egui::Ui, key: &str, icon: char, name: &str, on: bool| {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
            probe(key, &resp);
            row_bg(ui, rect, &resp, on);
            let p = ui.painter();
            row_icon(p, rect, icon, MUTED());
            p.text(egui::pos2(rect.left() + WORDS, rect.center().y), Align2::LEFT_CENTER, name, sans(13.5), PRE_TEXT());
            (rect, resp.on_hover_cursor(egui::CursorIcon::PointingHand))
        };
        let open = self.pick.open == Some(Fly::Foot);
        let (at, resp) = line(ui, "foot", ic::MORE, "More", open);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, "More"));
        let resp = if open { resp } else { resp.on_hover_text("More: research, weaves, schedules, archived chats") };
        if resp.clicked() {
            self.pick.open = if open { None } else { Some(Fly::Foot) };
        }
        let (state, word) = match str_of(&self.model, "phase") {
            "starting" | "loading" => ("working", "model loading"),
            "crashed" => ("error", "model stopped"),
            _ => ("idle", ""),
        };
        let on = self.set_at().is_some();
        let (rect, resp) = line(ui, "settingsbtn", ic::SETTINGS, "Settings", on);
        if !word.is_empty() {
            let (p, y) = (ui.painter(), rect.center().y);
            let r = p.text(egui::pos2(rect.right() - 10.0, y), Align2::RIGHT_CENTER, word, sans(12.0), if state == "error" { BAD() } else { MUTED() });
            dot_at(p, egui::pos2(r.left() - 10.0, y), state);
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, if word.is_empty() { "Settings".to_string() } else { format!("Settings, {}", word) }));
        if resp.clicked() {
            self.pick.open = None;
            if word.is_empty() { self.set_gear() } else { self.set_open("models") }
            self.side_open = false;
        }
        self.foot_panel(ui.ctx(), at);
    }
    fn foot_panel(&mut self, ctx: &egui::Context, anchor: egui::Rect) {
        let open = self.pick.open == Some(Fly::Foot);
        let mut go: Option<&str> = None;
        let busy = self.sessions.iter().any(|r| r["research"] == json!(true) && !r["run"].is_null());
        let shut = flyout(ctx, Id::new("fly-foot"), open, anchor, 300.0, |ui| {
            let room = ui.max_rect().height();
            egui::ScrollArea::vertical().id_salt("foot").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                for (key, icon, name, under, on) in [
                    ("research", ic::SEARCH, "Research", if busy { "Looking it up" } else { "" }, self.pj.res.open),
                    ("weavesbtn", ic::PICTURE, "Weaves", "", self.pj.upd.open && self.weaves.open),
                    ("timedbtn", ic::CLOCK, "Schedules", "", self.pj.upd.open && self.timed.open),
                    ("archive", ic::ARCHIVE, "Archived chats", "", self.show_archived),
                ] {
                    let r = row(ui, Row { icon: Some(icon), name, under, on, ..Default::default() }, 0.0);
                    probe(key, &r);
                    if r.clicked() {
                        go = Some(key);
                    }
                }
            });
        });
        if shut || go.is_some() {
            self.pick.open = None;
        }
        match go {
            Some("research") => self.research_open(),
            Some("timedbtn") => self.timed_open(),
            Some("weavesbtn") => self.weaves_open(),
            Some("archive") => {
                self.show_archived = !self.show_archived;
                return;
            }
            _ => return,
        }
        self.side_open = false;
    }

    /// a local model that broke off: the last it said (in the panel of the pill, pickui.rs)
    pub(super) fn crash_box(&self, ui: &mut egui::Ui) {
        ui.add(egui::Label::new(RichText::new(format!("The model server crashed (exit code {}). Its last lines:", js_string(&self.model["exitCode"]))).font(sans(12.0)).color(BAD())).wrap());
        let lines: Vec<String> = self.model["logTail"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
        Frame::new().fill(CODE_BG()).corner_radius(SMALL).inner_margin(pad(TIGHT, TIGHT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical().id_salt("crashlog").max_height(110.0).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(lines.join("\n")).font(mono(11.0)).color(ERR_TEXT())).wrap());
            });
        });
    }

    // ---------------------------------------------------------------- sessions
    fn sessions_panel(&mut self, ui: &mut egui::Ui, low: bool) {
        let find = egui::Id::new("sessions-find");
        let mut finding = ui.data(|d| d.get_temp::<bool>(find)).unwrap_or(false) || !self.filter.is_empty();
        ui.horizontal(|ui| {
            ui.add_space(GAP);
            let h = eyebrow(ui, if self.show_archived { "Archived chats" } else { "Chats" });
            probe("chatsheading", &h);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = HAIR;
                if self.show_archived {
                    let b = quiet(ui, |ui| ui.button(RichText::new("Back").font(sans(12.5))));
                    probe("chats:back", &b);
                    if b.clicked() {
                        self.show_archived = false;
                    }
                }
                let b = icon_button(ui, true, ic::FILTER, finding, "Filter by title");
                probe("chats:filter", &b);
                if b.clicked() {
                    finding = !finding;
                    if !finding {
                        self.filter.clear();
                    }
                    ui.data_mut(|d| d.insert_temp(find, finding));
                }
            });
        });
        if finding {
            ui.add(TextEdit::singleline(&mut self.filter).hint_text("Filter by title").desired_width(f32::INFINITY));
        }

        let f = self.filter.to_lowercase();
        let rows: Vec<Value> = self
            .sessions
            .iter()
            .filter(|s| (s["archived"] == json!(true)) == self.show_archived)
            // (research chats are listed on the Research page; the archived ones here, with the rest of the archive)
            .filter(|s| s["research"] != json!(true) || self.show_archived)
            .filter(|s| f.is_empty() || str_of(s, "title").to_lowercase().contains(&f))
            .cloned()
            .collect();
        egui::ScrollArea::vertical().id_salt("sessions").min_scrolled_height(0.0).auto_shrink([false, low]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if rows.is_empty() {
                hint(ui, if !f.is_empty() { "No chat has that in its title." } else if self.show_archived { "Nothing archived." } else { "Your chats will be listed here." });
                return;
            }
            let today = local_day(now_ms());
            let yesterday = local_day(now_ms() - 86_400_000);
            let mut groups: Vec<(&str, Vec<&Value>)> = vec![("Waits for you", vec![]), ("Pinned", vec![]), ("Today", vec![]), ("Yesterday", vec![]), ("Earlier", vec![])];
            for r in &rows {
                let day = local_day(r["updated"].as_f64().unwrap_or(0.0) as u64);
                let g = if r["status"] == json!("waiting") {
                    0
                } else if r["pinned"] == json!(true) {
                    1
                } else if day == today {
                    2
                } else if day == yesterday {
                    3
                } else {
                    4
                };
                groups[g].1.push(r);
            }
            // a single "Today" needs no label
            let lone = groups.iter().filter(|g| !g.1.is_empty()).count() == 1 && !groups[2].1.is_empty();
            for (gi, (name, list)) in groups.iter().enumerate() {
                if list.is_empty() {
                    continue;
                }
                if !lone {
                    ui.add_space(if gi == 0 { 0.0 } else { GAP });
                    ui.horizontal(|ui| {
                        ui.add_space(GAP);
                        ui.label(RichText::new(*name).font(din(12.0)).color(if gi == 0 { WAIT() } else { alpha(MUTED(), 0.8) }));
                    });
                }
                for r in list {
                    self.session_row(ui, r);
                    if r["subs"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
                        self.sub_rows(ui, r);
                    }
                }
            }
        });
    }

    pub(super) fn session_row(&mut self, ui: &mut egui::Ui, r: &Value) {
        let id = str_of(r, "id").to_string();
        let is_chain = r["kind"] == json!("chain");
        let title = str_of(r, "title").to_string();
        let selected = self.cur.as_deref() == Some(id.as_str());
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 34.0), Sense::hover());
        let resp = ui.interact(rect, egui::Id::new(("row", &id)), Sense::click());
        probe(&format!("row:{}", id), &resp);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title));
        // (its own menu lies over the row: the pointer on the menu's button is still on the row)
        // (and the button stays while its menu is open: the menu goes with it, before the pointer reaches it)
        let more = egui::Id::new(("rowmenu", &id));
        let own_menu = ui.data(|d| d.get_temp::<egui::Id>(more)).is_some_and(|m| egui::Popup::is_id_open(ui.ctx(), m));
        let hovered = resp.contains_pointer() || resp.context_menu_opened() || own_menu;
        let status = str_of(r, "status").to_string();
        let waiting = status == "waiting";
        if self.beside_sees() == Some(id.as_str()) {
            ui.painter().rect_filled(rect, SMALL, alpha(SELECTED(), 0.5));
        }
        row_bg(ui, rect, &resp, selected);
        let mut act: Option<&str> = None;
        let renaming = self.renaming.as_ref().map(|x| x.0 == id).unwrap_or(false) && ui.is_rect_visible(rect);
        if renaming {
            self.rename_out = 0;
        }
        let y1 = rect.center().y;
        let x = rect.left() + WORDS;
        let mut du = ui.new_child(UiBuilder::new().max_rect(egui::Rect::from_center_size(egui::pos2(rect.left() + GAP + 8.0, y1), egui::vec2(9.0, 9.0))).layout(Layout::left_to_right(Align::Center)));
        // what the owner has not seen of it (atwork.rs): a question, a finished reply, a failure
        let news = super::atworkui::news(r);
        // (its project is paused: what it has in hand is held)
        let rests = r["paused"].as_str().filter(|_| !waiting);
        let held = rests.filter(|_| matches!(status.as_str(), "working" | "queued"));
        let d = dot(&mut du, match news.as_ref().filter(|_| matches!(status.as_str(), "idle" | "error")) {
            Some(n) => n.dot,
            None if rests.is_some() => "paused",
            None => &status,
        });
        if is_chain && waiting {
            d.on_hover_text("plan ready: waiting for you to run it");
        }
        // the place at the right: the time, or the chat's menu while the pointer is on the row. The title never moves
        let p = ui.painter();
        // a word when there is something to say, else the time
        let (t, c) = match &news {
            _ if waiting => ("for you".to_string(), WAIT()),
            Some(n) if n.fresh && n.dot == "waiting" => ("asks you".to_string(), WAIT()),
            Some(n) if n.dot == "error" => (if n.line.starts_with("Stopped early") { "stopped early" } else { "failed" }.to_string(), BAD()),
            _ if held.is_some() => ("paused".to_string(), MUTED()),
            _ if status == "working" => ("at work".to_string(), ACCENT()),
            _ if status == "queued" => ("in line".to_string(), MUTED()),
            _ => (ago(r["updated"].as_f64().unwrap_or(0.0) as u64), alpha(MUTED(), 0.85)),
        };
        let g = p.layout_no_wrap(t, din(11.5), c);
        let right = rect.right() - 8.0 - g.size().x.max(26.0) - 8.0;
        if hovered && !renaming {
            let br = egui::Rect::from_min_max(egui::pos2(rect.right() - 34.0, rect.top()), egui::pos2(rect.right() - 4.0, rect.bottom()));
            let mut bu = ui.new_child(UiBuilder::new().max_rect(br).layout(Layout::right_to_left(Align::Center)));
            let m = quiet(&mut bu, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(TIGHT, TIGHT);
                ui.menu_button(RichText::new(ic::MORE).font(icons(12.5)), |ui| chat_menu(ui, r))
            });
            ui.data_mut(|d| d.insert_temp(more, egui::Popup::default_response_id(&m.response)));
            probe(&format!("rowmore:{}", id), &m.response);
            m.response.on_hover_text("Rename, pin, archive, delete");
            if let Some(a) = m.inner.flatten() {
                act = Some(a);
            }
        } else if !renaming {
            p.galley(egui::pos2(rect.right() - 8.0 - g.size().x, y1 - g.size().y / 2.0), g, c);
        }
        if renaming {
            let tr = egui::Rect::from_min_max(egui::pos2(x - 6.0, rect.top() + 3.0), egui::pos2(rect.right() - 6.0, rect.bottom() - 3.0));
            let (_, text, focus) = self.renaming.as_mut().unwrap();
            let te = ui.put(tr, TextEdit::singleline(text).font(sans(13.0)));
            if *focus {
                te.request_focus();
                *focus = false;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                act = Some("cancel");
            } else if te.lost_focus() {
                act = Some("save");
            }
        } else {
            let g = one_line(ui.painter(), &title, if news.as_ref().is_some_and(|n| n.fresh) { bold(13.5) } else { sans(13.5) }, TEXT(), right - x);
            ui.painter().galley(egui::pos2(x, y1 - g.size().y / 2.0), g, TEXT());
        }
        // under the pointer: the whole title, what it waits for, or where it works
        let where_ = if is_chain {
            format!("Chain, {}  {}", crate::chain::state_name(str_of(r, "chainState")), str_of(r, "folder"))
        } else if let Some(w) = App::row_waiting(r).first() {
            format!("{} wants to {} {}", w.role, w.tool, w.what)
        } else if waiting {
            "Waits for your answer".to_string()
        } else {
            let place = if r["projectName"].is_string() { str_of(r, "projectName") } else { str_of(r, "folder") };
            match (&news, r["run"]["label"].as_str()) {
                (Some(n), _) => format!("{}  {}", n.line, if n.fresh && n.dot != "new" { "" } else { place }),
                (None, _) if rests.is_some() => format!("{}  {}", rests.unwrap_or_default(), place),
                (None, Some(m)) if !m.is_empty() => format!("{}{}  {}", m, if r["run"]["state"] == json!("team") { " waits for its team" } else { " at work" }, place),
                _ => place.to_string(),
            }
        };
        let resp = if renaming { resp } else { resp.on_hover_text(format!("{}\n{}", title, where_.trim())) };
        if resp.clicked() && act.is_none() {
            act = Some(if ui.input(|i| i.modifiers.command) { "beside" } else { "open" });
        }
        if resp.double_clicked() {
            act = Some("rename");
        }
        resp.context_menu(|ui| {
            if let Some(a) = chat_menu(ui, r) {
                act = Some(a);
            }
        });
        if let Some(a) = act {
            self.chat_act(r, a);
        }
    }

    /// a new name for a chat whose row is not in sight (a narrow window, a filter, the archive, further down): asked for in a window of its own
    pub(super) fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.renaming.as_ref().map(|r| r.0.clone()) else { return };
        // (the row gets a moment to show it)
        if self.rename_out < 2 {
            self.rename_out += 1;
            return ctx.request_repaint();
        }
        let Some(row) = self.sessions.iter().find(|r| str_of(r, "id") == id).cloned() else {
            self.renaming = None;
            return;
        };
        let Some((_, text, focus)) = self.renaming.as_mut() else { return };
        let mut act = None;
        let r = egui::Modal::new(Id::new("rename")).backdrop_color(dim(150)).frame(super::dialog_frame()).show(ctx, |ui| {
            ui.set_width(380.0_f32.min(ui.ctx().content_rect().width() - 80.0));
            ui.spacing_mut().item_spacing.y = GAP;
            ui.label(RichText::new("New name").font(display(17.0)).color(TEXT()));
            let te = ui.add(TextEdit::singleline(text).font(sans(14.0)).desired_width(f32::INFINITY));
            probe("rename:name", &te);
            if std::mem::take(focus) {
                te.request_focus();
            }
            ui.horizontal(|ui| {
                let b = primary(ui, !text.trim().is_empty(), "Rename");
                probe("rename:yes", &b);
                if b.clicked() || !text.trim().is_empty() && te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    act = Some("save");
                }
                if button(ui, true, "Cancel").clicked() {
                    act = Some("cancel");
                }
            });
        });
        if let Some(a) = act.or(r.should_close().then_some("cancel")) {
            self.chat_act(&row, a);
            self.focus_msg = self.composer_shown();
        }
    }

    /// what a chat's row, its menu and the ... at the top of an open chat do
    pub(super) fn chat_act(&mut self, r: &Value, act: &str) {
        let (id, title) = (str_of(r, "id").to_string(), str_of(r, "title").to_string());
        match act {
            "open" => {
                self.side_open = false;
                // (the open chat may lie under a page, and one that could not be read is tried again)
                if self.cur.as_deref() != Some(id.as_str()) || !self.composer_shown() || self.pj.res.open || self.unread.contains_key(&id) {
                    self.select(&id);
                }
                self.focus_msg = true;
            }
            "rename" => (self.renaming, self.rename_out) = (Some((id, title, true)), 0),
            "cancel" => self.renaming = None,
            "save" => {
                if let Some((rid, text, _)) = self.renaming.take() {
                    let t = text.trim().to_string();
                    if !t.is_empty() && t != title {
                        self.op(Op::Nothing, move |be| {
                            be.session_rename(&rid, &t);
                            Ok(json!({}))
                        });
                    }
                }
            }
            "pin" => {
                let on = r["pinned"] != json!(true);
                self.op(Op::Nothing, move |be| {
                    be.session_flag("pinned", &id, on);
                    Ok(json!({}))
                });
            }
            "beside" => self.beside_open(Some(&id), None),
            "archive" => {
                let on = r["archived"] != json!(true);
                self.op(Op::Nothing, move |be| {
                    be.session_flag("archived", &id, on);
                    Ok(json!({}))
                });
            }
            "delete" => {
                self.confirm = Some(if r["kind"] == json!("chain") { Confirm::DeleteChain { id, title } } else { Confirm::DeleteSession { id, title } });
            }
            _ => {}
        }
    }
}

/// a line at the head of the sidebar; its keys show while the pointer is on it
/// words where a list would be, on the line of its heading
pub(super) fn hint(ui: &mut egui::Ui, t: &str) {
    Frame::new().inner_margin(pad(GAP, 0.0)).show(ui, |ui| ui.add(egui::Label::new(RichText::new(t).font(sans(12.5)).color(MUTED())).wrap()));
}
fn head_row(ui: &mut egui::Ui, key: &str, icon: char, name: &str, keys: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
    probe(key, &resp);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    row_bg(ui, rect, &resp, false);
    let y = rect.center().y;
    let p = ui.painter();
    // the main one wears the palette's paper
    if icon == ic::ADD {
        p.circle_filled(egui::pos2(rect.left() + GAP + 8.0, y), 11.0, PAPER());
    }
    row_icon(p, rect, icon, if icon == ic::ADD { INK() } else { TEXT() });
    p.text(egui::pos2(rect.left() + WORDS, y), Align2::LEFT_CENTER, name, if icon == ic::ADD { bold(14.0) } else { sans(14.0) }, TEXT());
    if resp.hovered() {
        p.text(egui::pos2(rect.right() - 10.0, y), Align2::RIGHT_CENTER, keys, din(12.0), MUTED());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// the menu of one chat; what was picked
pub(super) fn chat_menu(ui: &mut egui::Ui, r: &Value) -> Option<&'static str> {
    ui.set_min_width(150.0);
    let mut act = None;
    let (pinned, archived) = (r["pinned"] == json!(true), r["archived"] == json!(true));
    for (key, name) in [("beside", "Open beside"), ("rename", "Rename"), ("pin", if pinned { "Unpin" } else { "Pin" }), ("archive", if archived { "Unarchive" } else { "Archive" }), ("delete", "Delete...")] {
        let b = ui.button(if key == "delete" { RichText::new(name).color(BAD()) } else { RichText::new(name) });
        probe(&format!("menu:{}", key), &b);
        if b.clicked() {
            act = Some(key);
            ui.close();
        }
    }
    act
}

/// what stands in a model's card
pub(super) fn card_details(ui: &mut egui::Ui, p: &Value) {
    let num = |v: &Value| v.as_f64().map(|n| group(n as u64)).unwrap_or_default();
    let a = &p["api"];
    egui::Grid::new(("cgrid", str_of(p, "id"))).num_columns(2).spacing([10.0, 2.0]).show(ui, |ui| {
        let row = |ui: &mut egui::Ui, k: &str, v: String| {
            ui.label(RichText::new(k).font(sans(11.5)).color(MUTED()));
            ui.add(egui::Label::new(RichText::new(v).font(sans(11.5)).color(TEXT())).wrap());
            ui.end_row();
        };
        row(
            ui,
            "kind",
            if p["kind"] == json!("endpoint") { format!("endpoint ({})", js_string(&p["baseUrl"])) } else { format!("{} (port {})", str_of(p, "kind"), js_string(&p["port"])) },
        );
        row(ui, "context window", format!("{} tokens", num(&a["contextWindow"])));
        row(ui, "max reply", format!("{} tokens", num(&a["maxTokens"])));
        let th = if a["reasoning"] == json!(true) {
            let l: Vec<String> = a["thinkingLevels"].as_array().map(|x| x.iter().map(js_string).collect()).unwrap_or_default();
            format!("{} (default {})", l.join(", "), str_of(a, "effortDefault"))
        } else {
            "not used".into()
        };
        row(ui, "thinking", th);
        row(ui, "guard budget", format!("{} characters", num(&p["guard"]["budgetChars"])));
        let roles: Vec<String> = p["roles"].as_array().map(|x| x.iter().map(js_string).collect()).unwrap_or_default();
        row(ui, "roles", if roles.is_empty() { "-".into() } else { roles.join(", ") });
        if let Some(m) = p["measured"].as_object() {
            for (k, v) in m {
                row(ui, &format!("Measured: {}", k), if v.is_string() { js_string(v) } else { v.to_string() });
            }
        }
        if !str_of(p, "notes").is_empty() {
            row(ui, "notes", str_of(p, "notes").into());
        }
    });
}
