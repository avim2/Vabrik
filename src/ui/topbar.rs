// Top bar (title, folder, search with scope + find nav, chips) and the floating search results panel.
use super::markdown::push_hl;
use super::theme::*;
use super::{App, Op};
use crate::util::{ago, group, str_of};
use eframe::egui::{self, text::LayoutJob, Align, Color32, Frame, Key, Layout, Modifiers, RichText, Sense, Stroke, TextEdit, TextFormat};
use serde_json::{json, Value};

impl App {
    pub(super) fn topbar(&mut self, ui: &mut egui::Ui) {
        let win_w = ui.ctx().content_rect().width();
        // (one of two halves has as little room as a narrow window)
        let narrow = win_w < 1000.0 || self.beside_shown(self.here.width() * 2.0);
        let mut go: Option<String> = None;
        self.way_tick();
        ui.horizontal(|ui| {
            ui.set_min_height(34.0);
            let whole = ui.max_rect();
            // the sidebar of a narrow window
            if win_w < super::NARROW {
                let b = icon_button(ui, true, ic::MENU, self.side_open, "Chats and projects");
                super::uitest::probe("menubtn", &b);
                if b.clicked() {
                    self.side_open = !self.side_open;
                }
            }
            self.way_buttons(ui);
            // a page of its own stands in a column in the middle (centered), and its name on that column's left edge
            let page = self.desk.inbox || self.pj.upd.open || self.pj.res.open || self.pj.nodes.open;
            if page && win_w >= super::NARROW {
                ui.add_space((whole.left() + (whole.width() - super::PAGE) / 2.0 - ui.cursor().left()).max(0.0));
            }
            // what is open, and under which project
            let row = self.cur_row().cloned();
            let research = self.cur_research() && !self.desk.inbox && !self.pj.nodes.open && !self.pj.upd.open && !self.pj.res.open;
            let parent = row.as_ref().filter(|r| !self.desk.inbox && !self.pj.nodes.open && !self.pj.upd.open && r["projectName"].is_string()).map(|r| (str_of(r, "project").to_string(), str_of(r, "projectName").to_string()));
            let (title, folder) = if self.desk.inbox {
                ("For you".to_string(), String::new())
            } else if self.pj.upd.open {
                (if self.screen.open { "Use this PC" } else if self.weaves.open { "Weaves" } else if self.plug.open { "Plugins" } else if self.connect.open { "Connectors" } else if self.hooks.open { "Hooks" } else if self.timed.open { "Schedules" } else if self.notes.open { "Notes" } else if self.max.open { "Max mode" } else if self.pj.bring.open { "Bring chats over" } else if self.pj.own.open { "Add a model" } else if self.pj.svc.open { "Add a service" } else if self.pj.setup.open { "Set up this PC" } else { "Updates" }.to_string(), String::new())
            } else if self.pj.res.open {
                ("Research".to_string(), String::new())
            } else if self.pj.nodes.open {
                ("My PCs and phones".to_string(), String::new())
            } else {
                match &row {
                    Some(r) => (str_of(r, "title").to_string(), if research { String::new() } else { str_of(r, "cwd").to_string() }),
                    None => match self.cur.as_deref().and_then(|c| self.chains.get(c)) {
                        Some(c) => (crate::chain::chain_title(c), str_of(c, "cwd").to_string()),
                        None => self.proj_title().unwrap_or_default(),
                    },
                }
            };
            let right = if self.sr.shown() { 330.0 } else if self.in_chat() { 220.0 } else { 150.0 } + if narrow { 0.0 } else { 60.0 };
            let left_w = (ui.available_width() - right).max(110.0);
            ui.allocate_ui_with_layout(egui::vec2(left_w, 30.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_max_width(left_w);
                ui.spacing_mut().item_spacing.x = GAP;
                if research {
                    let b = quiet(ui, |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(TIGHT, TIGHT);
                        ui.add(egui::Button::new(RichText::new("Research").font(display(15.0))))
                    });
                    super::uitest::probe("resback", &b);
                    if b.on_hover_text("Back to the Research page").clicked() {
                        self.research_open();
                    }
                    icon(ui, ic::RIGHT, 8.0, IDLE_DOT());
                }
                if let Some((pid, name)) = parent.filter(|_| !narrow) {
                    let b = quiet(ui, |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(TIGHT, TIGHT);
                        ui.add(egui::Button::new(RichText::new(name.chars().take(28).collect::<String>()).font(display(15.0))))
                    });
                    if b.on_hover_text("Open the project").clicked() {
                        go = Some(pid);
                    }
                    icon(ui, ic::RIGHT, 8.0, IDLE_DOT());
                }
                let l = ui.add(egui::Label::new(RichText::new(title).font(display(17.0)).color(TEXT())).truncate());
                if !folder.is_empty() {
                    l.on_hover_text(folder);
                }
                if page {
                    intro_mark(ui);
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                // what can be done with the open chat
                if let Some(r) = self.cur_row().filter(|_| self.composer_shown()).cloned() {
                    let m = quiet(ui, |ui| {
                        ui.spacing_mut().button_padding = egui::vec2(TIGHT, TIGHT);
                        ui.menu_button(RichText::new(ic::MORE).font(icons(13.5)), |ui| super::sidebar::chat_menu(ui, &r))
                    });
                    super::uitest::probe("chatmenu", &m.response);
                    m.response.on_hover_text("Open something beside this chat, rename, pin, archive or delete it");
                    if let Some(a) = m.inner.flatten() {
                        self.chat_act(&r, a);
                    }
                }
                self.max_flame(ui);
                self.search_group(ui, narrow);
                if (self.pj.setup.open || self.pj.own.open || self.pj.svc.open || self.pj.bring.open || self.max.open || self.notes.open || self.timed.open || self.hooks.open || self.connect.open || self.plug.open || self.weaves.open || self.screen.open) && self.pj.upd.open && !self.desk.inbox {
                    let b = button(ui, true, "Close");
                    super::uitest::probe("setupclose", &b);
                    if b.clicked() {
                        self.pj.setup.open = false;
                        self.pj.own.open = false;
                        self.pj.svc.open = false;
                        self.pj.bring.open = false;
                        self.max.open = false;
                        self.notes.open = false;
                        self.timed.open = false;
                        self.hooks.open = false;
                        self.connect.open = false;
                        self.plug.open = false;
                        self.weaves.open = false;
                        self.screen.open = false;
                        self.pj.upd.open = false;
                    }
                }
                // voice chat: listening / speaking (voiceui.rs)
                #[cfg(feature = "voice")]
                self.voice_chips(ui);
                // readings of the open session: only what there is to read
                let mut show_model = false;
                let conv = self.conv();
                let strikes = conv.and_then(|c| c.guard.as_ref()).and_then(|g| g["strikes"].as_f64()).unwrap_or(0.0);
                if strikes > 0.0 {
                    chip(ui, &format!("repeats itself, warning {} of 3", strikes), Some(WARN()));
                }
                if self.model["phase"] == json!("crashed") {
                    let r = chip(ui, "the model stopped working", Some(BAD())).interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    super::uitest::probe("crashed", &r);
                    if r.on_hover_text("Show its last lines").clicked() {
                        show_model = true;
                    }
                }
                if let Some((tok, win)) = conv.and_then(|c| c.ctx).filter(|_| self.composer_shown()) {
                    let v = if win > 0.0 { tok / win } else { 0.0 };
                    let col = if v > 0.9 { BAD() } else if v > 0.7 { WARN() } else { MUTED() };
                    let tip = format!("Context: {} of {} tokens used. Click for details", group(tok as u64), group(win as u64));
                    let a = ui.add(egui::Label::new(RichText::new(format!("{:.0}%", v * 100.0)).font(din(12.5)).color(col)).selectable(false));
                    // (a narrow window has room for the number only)
                    let whole = if narrow { a.rect } else { a.rect.union(gauge(ui, 44.0, v as f32, col).rect) };
                    let r = ui.interact(whole.expand(4.0), egui::Id::new("room-meter"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "What fills the context"));
                    super::uitest::probe("room:meter", &r);
                    if r.on_hover_text(&tip).clicked() {
                        self.room_toggle(None);
                    }
                }
                if show_model {
                    // (the panel hangs on the message box: a page without one shows the lines in a window of their own)
                    if self.composer_shown() && !self.cur_research() {
                        self.pick.open = Some(super::pickui::Fly::Model);
                    } else {
                        self.crash_shown = true;
                    }
                }
            });
        });
        if let Some(p) = go {
            self.select(&p);
        }
    }

    /// a chat is what is seen, not a page or an empty start
    fn in_chat(&self) -> bool {
        !self.new_chat() && self.cur_proj().is_none() && !self.desk.inbox && !self.pj.nodes.open && !self.pj.upd.open && !self.pj.res.open
    }
    /// search: the box, where it looks, and the way through its hits
    fn search_group(&mut self, ui: &mut egui::Ui, narrow: bool) {
        // find nav (session scope with hits)
        if self.sr.session_scope && !self.sr.hits.is_empty() {
            let n = self.sr.hits.len();
            let plus = if self.sr.result.as_ref().map(|r| r["truncated"] == json!(true)).unwrap_or(false) { "+" } else { "" };
            ui.spacing_mut().item_spacing.x = HAIR;
            if icon_button(ui, true, ic::DOWN, false, "Next match").clicked() {
                self.step_find(1);
            }
            if icon_button(ui, true, ic::UP, false, "Previous match").clicked() {
                self.step_find(-1);
            }
            ui.label(RichText::new(format!("{} of {}{}", self.sr.act + 1, n, plus)).font(din(12.5)).color(MUTED()));
        }
        let id = egui::Id::new("search-box");
        let on = ui.memory(|m| m.has_focus(id));
        // on a page Ctrl+F opens it, and it is gone when it is left: "Search" at the left is always there
        if !self.in_chat() && !on && !self.sr.focus && !self.sr.open {
            if self.sr.shown() {
                self.sr.away();
            }
            return;
        }
        // one quiet button until it is needed
        if !self.sr.shown() {
            let b = icon_button(ui, true, ic::SEARCH, false, "Search what was said and done in every chat (Ctrl+F)");
            super::uitest::probe("searchbtn", &b);
            if b.clicked() {
                self.sr.focus = true;
                self.sr.boxed = true;
            }
            return;
        }
        if on || self.sr.focus {
            self.sr.boxed = true;
        } else if self.sr.q.is_empty() && !self.sr.open && ui.input(|i| i.pointer.any_released()) {
            // left empty: it goes back to being a button
            self.sr.boxed = false;
        }
        let r = Frame::new().fill(BG2()).stroke(Stroke::new(1.0, if on { alpha(ACCENT(), 0.6) } else { Color32::TRANSPARENT })).corner_radius(SMALL).inner_margin(pad4(GAP, HAIR, HAIR, HAIR)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = TIGHT;
            // (right to left)
            let scope = if self.sr.session_scope { "This chat" } else { "All chats" };
            let sb = quiet(ui, |ui| {
                ui.spacing_mut().button_padding = egui::vec2(TIGHT, HAIR);
                ui.add(egui::Button::new(RichText::new(scope).font(din(12.5))))
            })
            .on_hover_text("Search this chat or all chats: click to switch");
            super::uitest::probe("scope", &sb);
            if sb.clicked() {
                self.sr.session_scope = !self.sr.session_scope;
                self.sr.auto = false;
                if !self.sr.q.trim().is_empty() {
                    self.sr.due = Some(0.0);
                }
            }
            self.search_box(ui, if narrow { 112.0 } else { 160.0 });
            icon(ui, ic::SEARCH, 12.0, MUTED());
        });
        r.response.on_hover_text("Search what was said and done in every conversation (Ctrl+F)");
    }

    fn search_box(&mut self, ui: &mut egui::Ui, w: f32) {
        let id = egui::Id::new("search-box");
        let focused = ui.memory(|m| m.has_focus(id));
        let mut enter = false;
        if focused {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) && !self.sr.hits.is_empty() {
                self.sr.act = (self.sr.act + 1).min(self.sr.hits.len() - 1);
                self.sr.open = true;
                self.sr.scroll_act = true;
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) && !self.sr.hits.is_empty() {
                self.sr.act = self.sr.act.saturating_sub(1);
                self.sr.open = true;
                self.sr.scroll_act = true;
            }
            enter = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                if self.sr.open {
                    self.sr.open = false;
                } else {
                    ui.memory_mut(|m| m.surrender_focus(id));
                }
            }
        }
        let mut out = TextEdit::singleline(&mut self.sr.q).id(id).hint_text("Search").desired_width(w).show(ui);
        if self.sr.focus {
            self.sr.focus = false;
            out.response.request_focus();
            if self.sr.select_all {
                self.sr.select_all = false;
                let n = self.sr.q.chars().count();
                out.state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                out.state.store(ui.ctx(), id);
            }
        }
        if out.response.clicked() && !self.sr.q.trim().is_empty() {
            self.sr.open = true;
        }
        if out.response.changed() {
            if self.sr.q.trim().is_empty() {
                self.sr.open = false;
                self.sr.hits.clear();
                self.sr.result = None;
                self.sr.msg = None;
                self.sr.due = None;
                self.sr.ran_q.clear();
            } else {
                self.sr.due = Some(ui.input(|i| i.time) + 0.25);
            }
        }
        if enter {
            if self.sr.due.is_some() || self.sr.q != self.sr.ran_q {
                self.sr.due = None;
                self.sr.open_after = true;
                self.run_search();
            } else if !self.sr.hits.is_empty() {
                let a = self.sr.act;
                self.open_hit(a, true);
            }
        }
    }

    pub(super) fn run_search(&mut self) {
        let q = self.sr.q.trim().to_string();
        self.sr.ran_q = self.sr.q.clone();
        self.sr.seq += 1;
        if q.is_empty() {
            self.sr.open = false;
            self.sr.open_after = false;
            return;
        }
        if q.encode_utf16().count() < 2 {
            self.sr.hits.clear();
            self.sr.result = None;
            self.sr.msg = Some("Type at least 2 characters.".into());
            self.sr.open = true;
            self.sr.open_after = false;
            return;
        }
        let sid = self.cur_session();
        if self.sr.session_scope && sid.is_none() {
            self.sr.hits.clear();
            self.sr.result = None;
            self.sr.msg = Some("Open a chat first, or search \"All chats\".".into());
            self.sr.open = true;
            self.sr.open_after = false;
            return;
        }
        let scope = if self.sr.session_scope { "session" } else { "all" };
        let arch = self.sr.include_archived;
        let seq = self.sr.seq;
        self.op(Op::Search { seq }, move |be| be.search(&q, scope, sid.as_deref(), arch));
    }

    fn step_find(&mut self, d: i64) {
        let n = self.sr.hits.len() as i64;
        if n == 0 {
            return;
        }
        let a = ((self.sr.act as i64 + d + n) % n) as usize;
        self.open_hit(a, false);
    }

    pub(super) fn results_panel(&mut self, ctx: &egui::Context) {
        if !self.sr.open {
            return;
        }
        let screen = ctx.content_rect();
        let w = (screen.width() - 32.0).min(620.0);
        let pos = egui::pos2(screen.right() - 16.0 - w, screen.top() + 56.0);
        let mut close = false;
        let mut open_i = None;
        let sessions = self.sessions.clone();
        egui::Area::new(egui::Id::new("results")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
            Frame::new()
                .fill(BG2())
                .stroke(Stroke::new(1.0, MENU_HOVER()))
                .corner_radius(BOX)
                .inner_margin(pad(GAP, GAP))
                .shadow(egui::epaint::Shadow { offset: [0, 10], blur: 30, spread: 0, color: dim(140) })
                .show(ui, |ui| {
                    ui.set_width(w - 20.0);
                    ui.horizontal(|ui| {
                        let header = match (&self.sr.msg, &self.sr.result) {
                            (Some(m), _) => m.clone(),
                            (None, Some(r)) => {
                                let n = self.sr.hits.len();
                                if n == 0 {
                                    "No matches".to_string()
                                } else {
                                    let trunc = r["truncated"] == json!(true);
                                    let mut sids: Vec<&str> = vec![];
                                    for h in &self.sr.hits {
                                        let s = str_of(h, "sid");
                                        if !sids.contains(&s) {
                                            sids.push(s);
                                        }
                                    }
                                    format!(
                                        "{}{} match{} in {} chat{}{}",
                                        n,
                                        if trunc { "+" } else { "" },
                                        if n == 1 { "" } else { "es" },
                                        sids.len(),
                                        if sids.len() == 1 { "" } else { "s" },
                                        if trunc { " (first 200 shown)" } else { "" }
                                    )
                                }
                            }
                            (None, None) => "Searching...".into(),
                        };
                        ui.label(RichText::new(header).font(sans(12.5)).color(MUTED()));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new(ic::CLOSE).font(icons(11.0))).frame(false)).on_hover_text("Close (Esc)").clicked() {
                                close = true;
                            }
                            if !self.sr.session_scope && tick(ui, true, &mut self.sr.include_archived, RichText::new("Archived too").font(sans(12.0))).changed() {
                                self.sr.due = Some(0.0);
                            }
                        });
                    });
                    if self.sr.hits.is_empty() {
                        return;
                    }
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(screen.height() * 0.68).auto_shrink([false, true]).show(ui, |ui| {
                        let mut last_sid = String::new();
                        for (i, h) in self.sr.hits.iter().enumerate() {
                            let sid = str_of(h, "sid");
                            if sid != last_sid {
                                last_sid = sid.to_string();
                                ui.add_space(TIGHT);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(str_of(h, "title")).font(bold(13.0)).color(TEXT()));
                                    if let Some(row) = sessions.iter().find(|s| s["id"] == json!(sid)) {
                                        muted(ui, ago(row["updated"].as_f64().unwrap_or(0.0) as u64), 12.0);
                                    }
                                });
                            }
                            let active = i == self.sr.act;
                            let r = hit_row(ui, h, active);
                            if active && self.sr.scroll_act {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() {
                                open_i = Some(i);
                            }
                        }
                    });
                    self.sr.scroll_act = false;
                });
        });
        if close {
            self.sr.open = false;
        }
        if let Some(i) = open_i {
            self.open_hit(i, true);
        }
    }
}

fn hit_row(ui: &mut egui::Ui, h: &Value, active: bool) -> egui::Response {
    let kind = str_of(h, "kind");
    let tag_col = match kind.split(' ').next().unwrap_or("") {
        "you" => ACCENT(),
        "answer" => OK(),
        "thinking" => LOGO2(),
        _ => WARN(),
    };
    let fr = Frame::new().fill(if active { SELECTED() } else { Color32::TRANSPARENT }).corner_radius(SMALL).inner_margin(pad(TIGHT, TIGHT)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            chip(ui, kind, Some(tag_col));
            let snippet = str_of(h, "snippet");
            let chars: Vec<char> = snippet.chars().collect();
            let base = TextFormat { font_id: sans(12.5), color: TEXT(), ..Default::default() };
            let mut hl = base.clone();
            hl.background = hit_bg();
            hl.color = Color32::BLACK;
            let mut job = LayoutJob::default();
            let mut pos = 0usize;
            for m in h["marks"].as_array().cloned().unwrap_or_default() {
                let (a, z) = (m[0].as_u64().unwrap_or(0) as usize, m[1].as_u64().unwrap_or(0) as usize);
                if a < pos || z > chars.len() || a > z {
                    continue;
                }
                job.append(&chars[pos..a].iter().collect::<String>(), 0.0, base.clone());
                job.append(&chars[a..z].iter().collect::<String>(), 0.0, hl.clone());
                pos = z;
            }
            push_hl(&mut job, &chars[pos..].iter().collect::<String>(), base, &[]);
            let cnt = h["matchCount"].as_u64().unwrap_or(1);
            let tw = ui.available_width() - if cnt > 1 { 34.0 } else { 0.0 };
            job.wrap.max_width = tw;
            ui.add(egui::Label::new(job).wrap().selectable(false));
            if cnt > 1 {
                ui.label(RichText::new(format!("×{}", cnt)).font(mono(11.5)).color(MUTED()));
            }
        });
    });
    ui.interact(fr.response.rect, egui::Id::new(("hit", str_of(h, "sid"), h["ordinal"].as_u64(), h["kind"].as_str(), h["sub"].as_u64(), active)), Sense::click())
}
