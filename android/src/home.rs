// The frame around every page, the start page, the menu, and the lists of chats and projects. The app opens with the box
// ready to write in; what waits for the owner stands above it with its buttons, and the last chats below.
use super::*;
use crate::rich;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Frame, Margin, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2};

pub fn list(v: &Value) -> Vec<Value> {
    v.as_array().cloned().unwrap_or_default()
}
/// "2 min", "yesterday": short, for the end of a row
fn when(ms: u64) -> String {
    let d = now_ms().saturating_sub(ms) / 1000;
    match d {
        0..=59 => "now".into(),
        60..=3599 => format!("{} min", d / 60),
        3600..=86399 => format!("{} h", d / 3600),
        86400..=172799 => "yesterday".into(),
        172800..=2591999 => format!("{} days", d / 86400),
        _ => format!("{} mo", d / 2592000),
    }
}
/// how a chat stands: the dot's name, and what is worth saying about it
fn state(x: &Value) -> (&'static str, Option<(String, Color32)>) {
    let (run, new) = (&x["run"], &x["unread"]);
    let fresh = new.is_object() && new["seen"] != json!(true) && run.is_null();
    match (s(x, "status"), s(new, "kind")) {
        ("waiting", _) => ("waiting", Some(("Waits for you".into(), WAIT()))),
        (_, _) if run.is_object() => {
            let m = if s(run, "label").is_empty() { "A model" } else { short_model(s(run, "label")) };
            ("working", Some((if s(run, "state") == "team" { format!("{} waits for its team", m) } else { format!("{} is at work", m) }, ACCENT())))
        }
        ("working" | "running", _) => ("working", Some(("Working".into(), ACCENT()))),
        (_, "question") if fresh => ("waiting", Some((format!("Asks: {}", s(new, "text")), WAIT()))),
        (_, "failed") if fresh => ("failed", Some((format!("Failed: {}", s(new, "text")), BAD()))),
        (_, "done") if fresh => ("new", None),
        _ => ("", None),
    }
}

impl PhoneApp {
    // ---------------------------------------------------------------- the frame
    pub(super) fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.notices();
        let now = self.now();
        // what the phone's own bars and its keyboard cover (it moves with the keyboard, and asks for a new picture itself)
        let ppp = ctx.pixels_per_point();
        let (top, bottom) = self.plat.insets();
        let (top, bottom) = (top / ppp, bottom / ppp);
        // (a phone on its side: the camera's hole in the screen)
        let (left, right) = self.plat.sides();
        if left > 0.0 {
            egui::Panel::left("cut left").exact_size(left / ppp).resizable(false).frame(Frame::new().fill(BG())).show_separator_line(false).show(ui, |_| {});
        }
        if right > 0.0 {
            egui::Panel::right("cut right").exact_size(right / ppp).resizable(false).frame(Frame::new().fill(BG())).show_separator_line(false).show(ui, |_| {});
        }
        let m = |l: f32, t: f32, r: f32, b: f32| Margin { left: l as i8, top: t.min(120.0) as i8, right: r as i8, bottom: b.min(120.0) as i8 };
        let wide = ui.available_width() >= 860.0;
        if wide != self.wide {
            self.wide = wide;
            self.load();
        }
        // the keyboard is taller than a margin can say: an empty panel takes its place
        egui::Panel::bottom("system").exact_size(bottom).frame(Frame::new().fill(BG())).show_separator_line(false).show(ui, |_| {});
        let paired = self.pc.is_some() && self.compare.is_none();
        if wide && paired {
            egui::Panel::left("side").exact_size(300.0).resizable(false).show_separator_line(false).frame(Frame::new().fill(DESK()).inner_margin(m(16.0, 12.0, 16.0, 8.0))).show(ui, |ui| {
                let under = ui.max_rect().expand2(vec2(16.0, 12.0));
                let p = ui.painter().with_clip_rect(ui.ctx().content_rect());
                picture(&p, under, 0.0, true);
                self.menu(ui)
            });
        }
        let side = ((ui.available_width() - 820.0) / 2.0).clamp(if wide { 24.0 } else { 16.0 }, 120.0);
        egui::Panel::top("top").frame(Frame::new().fill(BG()).inner_margin(m(if wide { side } else { 4.0 }, top + 4.0, if wide { side } else { 4.0 }, 4.0))).show_separator_line(false).show(ui, |ui| self.top_bar(ui));
        if self.has_box() {
            egui::Panel::bottom("composer").frame(Frame::new().fill(BG()).inner_margin(m(side - GAP, 4.0, side - GAP, 8.0))).show_separator_line(false).show(ui, |ui| self.composer(ui));
        }
        // a page fades in and settles, so that the eye sees where it went
        let t = ((now - self.turned) / 0.16).clamp(0.0, 1.0) as f32;
        let t = if self.turned == 0.0 { 1.0 } else { egui::emath::easing::cubic_out(t) };
        if t < 1.0 {
            ctx.request_repaint();
        }
        let mut below = false;
        egui::CentralPanel::default().frame(Frame::new().fill(BG()).inner_margin(m(side, 0.0, side, 0.0))).show(ui, |ui| {
            // ids that do not depend on which bars are showing: a field whose id changed with the keyboard would lose it again
            let page = egui::UiBuilder::new().scope_id(egui::Id::unique(format!("{:?}", self.screen)));
            ui.scope_builder(page, |ui| {
                ui.set_opacity(t);
                let area = ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(matches!(self.screen, Screen::Session(_)));
                let out = crate::flick::list(ui, "page", area, |ui| {
                    ui.add_space(GAP + (1.0 - t) * 10.0);
                    if std::mem::take(&mut self.at_top) {
                        ui.scroll_to_cursor(Some(egui::Align::TOP));
                    }
                    self.told_off = false;
                    self.page(ui);
                    ui.add_space(WIDE);
                    // (the room under the last words is part of it: only a list that stands at its very end goes on with what comes)
                    if self.to_end && matches!((&self.screen, &self.tx), (Screen::Session(sid), Some(t)) if t.sid == *sid) {
                        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    }
                });
                let left = out.content_size.y - out.state.clamped_offset().y - out.inner_rect.height();
                // the way to the end takes a moment, and an answer that comes meanwhile moves the end: until it is there, or a finger comes
                if self.to_end && matches!(self.screen, Screen::Session(_)) && (left < 0.5 && self.tx.is_some() || ctx.input(|i| i.pointer.any_pressed())) {
                    self.to_end = false;
                }
                self.at_end = left < 60.0;
                below = left > 240.0 && matches!(self.screen, Screen::Session(_));
                // back to the newest words with one press
                let a = ctx.animate_bool_with_time(egui::Id::NULL.with("down"), below, 0.15);
                if a > 0.0 {
                    let c = pos2(out.inner_rect.center().x, out.inner_rect.bottom() - 30.0);
                    let r = Rect::from_center_size(c, Vec2::splat(42.0));
                    let resp = ui.interact(r, egui::Id::NULL.with("to the end"), Sense::click());
                    let p = ui.painter();
                    p.circle(c, 19.0 * (0.8 + 0.2 * a), alpha(BG3(), a), Stroke::new(1.0, alpha(LINE(), a)));
                    icon(p, Ic::Down, c, 20.0, alpha(TEXT(), a));
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "To the newest words"));
                    if resp.clicked() {
                        self.to_end = true;
                    }
                }
            });
        });
        self.banner_layer(&ctx, top, now);
        self.drawer_layer(&ctx, top, bottom);
        self.sheet_layer(&ctx);
        self.toast_layer(&ctx, bottom, now);
    }
    fn page(&mut self, ui: &mut Ui) {
        match self.screen.clone() {
            Screen::Pair => self.pair_page(ui),
            Screen::Home => self.home_page(ui),
            Screen::Chats => self.chats_page(ui),
            Screen::Search => self.search_page(ui),
            Screen::Project(pid) => self.project_page(ui, &pid),
            Screen::Session(sid) => self.session_page(ui, &sid),
            Screen::Needs => self.needs_page(ui),
            Screen::Board(pid) => self.board_page(ui, &pid),
            Screen::Timeline(pid) => self.timeline_page(ui, &pid),
            Screen::Pages(pid) => self.pages_page(ui, &pid),
            Screen::Read(k) => self.read_page(ui, &k),
            Screen::Changes(pid) => self.changes_page(ui, &pid),
            Screen::Change(pid, id) => self.change_page(ui, &pid, &id),
            Screen::Team(pid) => self.team_page(ui, &pid),
            Screen::Plan(id) => self.plan_page(ui, &id),
            Screen::Pc => self.pc_page(ui),
            Screen::Set(page, pid) => self.set_page(ui, &page, &pid),
            Screen::Colours => self.colours_page(ui),
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = TIGHT;
            let paired = self.pc.is_some() && self.compare.is_none();
            let mut words = None;
            if self.screen.under() && !self.back.is_empty() {
                if quiet(ui, Ic::Back, 23.0, "Back").clicked() {
                    self.go_back();
                }
            } else if paired && !self.wide {
                let r = quiet(ui, Ic::Menu, 24.0, "Menu");
                if self.needs_count() > 0 && self.screen != Screen::Home {
                    ui.painter().circle_filled(r.rect.center() + vec2(9.0, -8.0), 4.5, WAIT());
                }
                self.spots.borrow_mut().insert("menu".into(), r.rect);
                if r.clicked() {
                    self.ctx.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
                    self.drawer = true;
                    self.lists();
                }
            } else {
                // no icon: the title begins where the words of the page begin
                words = Some(ui.cursor().left() + if self.wide { 0.0 } else { STEP });
                ui.allocate_exact_size(vec2(0.0, 44.0), Sense::hover());
            }
            let title = self.title();
            let chat = if let Screen::Session(sid) = &self.screen { Some(sid.clone()) } else { None };
            // how the PC is reached is only worth a word while it is not
            let state = match &self.conn {
                Conn::Connecting if paired => Some(("Connecting", MUTED())),
                Conn::Down(_) if paired && !self.told_off => Some(("Not connected", BAD())),
                _ => None,
            };
            let mut right = ui.max_rect().right() - if chat.is_some() { 48.0 } else { 6.0 };
            let cy = ui.max_rect().center().y;
            let p = ui.painter().clone();
            if let Some((t, c)) = state {
                let g = galley(&p, t, strong(13.0), c, 140.0);
                let r = Rect::from_min_size(pos2(right - g.size().x - 24.0, cy - 15.0), vec2(g.size().x + 24.0, 30.0));
                p.rect_filled(r, half(r), over(BG(), c, 0.13));
                p.galley(r.center() - g.size() / 2.0, g, c);
                let resp = ui.interact(r.expand(7.0), egui::Id::NULL.with("link"), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
                if resp.clicked() && self.screen != Screen::Pc {
                    self.go(Screen::Pc);
                }
                right = r.left() - 8.0;
            }
            // the PC is in max mode: on every page
            if self.max && paired {
                let r = Rect::from_center_size(pos2(right - 16.0, cy), Vec2::splat(40.0));
                let resp = ui.interact(r, egui::Id::NULL.with("flame"), Sense::click());
                if resp.is_pointer_button_down_on() {
                    p.circle_filled(r.center(), 18.0, BG3());
                }
                crate::flame::flame(&p, r.center(), 20.0, crate::flame::FLAME);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Max mode is on"));
                self.spots.borrow_mut().insert("flame".into(), r);
                if resp.clicked() {
                    self.go(Screen::Set("max".into(), String::new()));
                }
                right = r.left() - 4.0;
            }
            let x = words.unwrap_or(ui.cursor().left() + HAIR);
            let l = rich::line(&p, &title, display(18.5), TEXT(), right - x);
            l.paint(&p, pos2(x, cy - l.size().y / 2.0));
            if let Some(sid) = chat {
                let at = pos2(ui.max_rect().right() - 22.0, cy);
                let r = Rect::from_center_size(at, Vec2::splat(44.0));
                let resp = ui.interact(r, egui::Id::NULL.with("more"), Sense::click());
                if resp.is_pointer_button_down_on() {
                    p.circle_filled(at, 20.0, BG3());
                }
                icon(&p, Ic::Dots, at, 23.0, over(BG(), TEXT(), 0.78));
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "What can be done with this chat"));
                if resp.clicked() {
                    self.open_sheet(Sheet::Chat(sid, title));
                }
            }
        });
    }

    // ---------------------------------------------------------------- what lies over the page
    /// what an action came to, for a moment
    fn toast_layer(&mut self, ctx: &egui::Context, bottom: f32, now: f64) {
        let Some((t, ok, at)) = self.toast.clone() else { return };
        let long = 2.2 + t.chars().count() as f64 * 0.03;
        if now - at > long {
            self.toast = None;
            return;
        }
        let a = ((now - at) / 0.15).min((long - (now - at)) / 0.25).clamp(0.0, 1.0) as f32;
        if a < 1.0 { ctx.request_repaint() } else { ctx.request_repaint_after(std::time::Duration::from_millis(150)) }
        let screen = ctx.content_rect();
        let up = if self.has_box() { 150.0 } else { 40.0 };
        egui::Area::new(egui::Id::NULL.with("toast")).order(egui::Order::Tooltip).interactable(false).fade_in(false).pivot(Align2::CENTER_BOTTOM).fixed_pos(pos2(screen.center().x, screen.bottom() - bottom - up + (1.0 - a) * 8.0)).show(ctx, |ui| {
            ui.set_opacity(a);
            let l = rich::block(ui.painter(), &t, sans(15.0), if ok { TEXT() } else { over(BAD(), TEXT(), 0.4) }, (screen.width() - 80.0).min(460.0));
            let (r, _) = ui.allocate_exact_size(l.size() + vec2(32.0, 24.0), Sense::hover());
            ui.painter().rect_filled(r, ONE_LINE, over(BG3(), TEXT(), 0.05));
            l.paint(ui.painter(), r.min + vec2(EDGE, STEP));
        });
    }
    /// something new waits for the owner while another page is open: a press brings its buttons
    fn banner_layer(&mut self, ctx: &egui::Context, top: f32, now: f64) {
        let Some((t, at)) = self.banner.clone() else { return };
        if now - at > 8.0 || self.needs.is_some() && self.needs_count() == 0 && now - at > 1.5 {
            self.banner = None;
            return;
        }
        let a = ((now - at) / 0.18).min((8.0 - (now - at)) / 0.2).clamp(0.0, 1.0) as f32;
        let a = egui::emath::easing::cubic_out(a);
        if a < 1.0 { ctx.request_repaint() } else { ctx.request_repaint_after(std::time::Duration::from_millis(200)) }
        let screen = ctx.content_rect();
        let w = (screen.width() - 24.0).min(520.0);
        egui::Area::new(egui::Id::NULL.with("banner")).order(egui::Order::Middle).fade_in(false).fixed_pos(pos2(screen.center().x - w / 2.0, top + 8.0 - (1.0 - a) * 70.0)).show(ctx, |ui| {
            ui.set_opacity(a);
            let l = rich::block(ui.painter(), &one_line(&t, 150), sans(15.0), TEXT(), w - 62.0);
            let (r, resp) = ui.allocate_exact_size(vec2(w, l.size().y + 28.0), Sense::click());
            ui.painter().rect_filled(r, BOX, over(BG2(), WAIT(), 0.10));
            ui.painter().rect_stroke(r, BOX, Stroke::new(1.0, over(BG2(), WAIT(), 0.4)), egui::StrokeKind::Inside);
            dot(ui.painter(), pos2(r.left() + 24.0, r.center().y), "waiting");
            l.paint(ui.painter(), pos2(r.left() + 44.0, r.center().y - l.size().y / 2.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &t));
            if resp.clicked() {
                self.banner = None;
                self.net.call("needs", "needs", json!({}));
                self.open_sheet(Sheet::Needs);
            }
        });
    }
    fn drawer_layer(&mut self, ctx: &egui::Context, top: f32, bottom: f32) {
        if self.wide {
            self.drawer = false;
        }
        let t = ctx.animate_bool_with_time_and_easing(egui::Id::NULL.with("drawer"), self.drawer, 0.18, egui::emath::easing::cubic_out);
        if t <= 0.001 {
            return;
        }
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::NULL.with("drawer veil")).order(egui::Order::Middle).fixed_pos(screen.min).fade_in(false).show(ctx, |ui| {
            let r = ui.allocate_rect(screen, Sense::click_and_drag());
            ui.painter().rect_filled(screen, 0.0, dim((150.0 * t) as u8));
            if r.clicked() || r.drag_delta().x < -12.0 {
                self.drawer = false;
            }
        });
        let w = (screen.width() * 0.84).min(350.0);
        egui::Area::new(egui::Id::NULL.with("drawer body")).order(egui::Order::Foreground).constrain(false).fade_in(false).fixed_pos(pos2(screen.left() - w * (1.0 - t), screen.top())).show(ctx, |ui| {
            let under = Rect::from_min_size(ui.max_rect().min, vec2(w, screen.height()));
            ui.painter().rect_filled(under, 0.0, DESK());
            picture(ui.painter(), under, 0.0, true);
            Frame::new().inner_margin(Margin { left: 16, right: 16, top: (top + 12.0) as i8, bottom: (bottom.min(100.0) + 8.0) as i8 }).show(ui, |ui| {
                ui.set_width(w - 32.0);
                ui.set_height(screen.height() - top - bottom.min(100.0) - 20.0);
                self.menu(ui);
            });
        });
    }

    // ---------------------------------------------------------------- the menu
    fn menu(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = HAIR;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(28.0, 40.0), Sense::hover());
            logo(ui.painter(), r.center(), 28.0);
            ui.label(RichText::new("Vabrik").font(display(18.5)).color(TEXT()));
        });
        ui.add_space(GAP);
        // the one thing to do here
        let w = ui.available_width();
        let (r, new) = {
            let g = galley(ui.painter(), "New chat", strong(16.0), INK(), w);
            ui.allocate_exact_size(vec2(g.size().x + 64.0, 44.0), Sense::click())
        };
        let p = ui.painter().clone();
        p.rect_filled(r, half(r), if new.is_pointer_button_down_on() { over(PAPER(), INK(), 0.12) } else { PAPER() });
        icon(&p, Ic::Plus, pos2(r.left() + 25.0, r.center().y), 20.0, INK());
        p.text(pos2(r.left() + 44.0, r.center().y), Align2::LEFT_CENTER, "New chat", strong(16.0), INK());
        new.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New chat"));
        self.spots.borrow_mut().insert("New chat".into(), r);
        ui.add_space(GAP);
        let n = self.needs_count();
        let foot = 58.0;
        let mut go: Option<Screen> = None;
        let line = |ui: &mut Ui, ic: Ic, t: &str, on: bool, end: Option<(String, Color32)>| -> bool {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
            let p = ui.painter();
            if on || resp.is_pointer_button_down_on() || resp.hovered() {
                p.rect_filled(r.expand2(vec2(GAP, 0.0)), BOX, if on { BG3() } else { BG2() });
            }
            icon(p, ic, pos2(r.left() + 10.0, r.center().y), 21.0, if on { TEXT() } else { over(DESK(), TEXT(), 0.72) });
            let mut right = r.right();
            if let Some((e, c)) = end {
                if e.is_empty() {
                    p.circle_filled(pos2(right - 5.0, r.center().y), 4.5, c);
                    right -= 18.0;
                } else {
                    let g = galley(p, &e, sans(13.5), c, 120.0);
                    right -= g.size().x;
                    p.galley(pos2(right, r.center().y - g.size().y / 2.0), g, c);
                    right -= 8.0;
                }
            }
            let l = rich::line(p, t, strong(16.0), TEXT(), right - r.left() - 32.0);
            l.paint(p, pos2(r.left() + 32.0, r.center().y - l.size().y / 2.0));
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, t));
            resp.clicked()
        };
        if n > 0 && line(ui, Ic::Flag, "Needs you", self.screen == Screen::Needs, Some((n.to_string(), WAIT()))) {
            go = Some(Screen::Needs);
        }
        if self.can("chats") && line(ui, Ic::Search, "Search", self.screen == Screen::Search, None) {
            go = Some(Screen::Search);
        }
        let h = (ui.available_height() - foot - 4.0).max(80.0);
        crate::flick::list(ui, "menu", ScrollArea::vertical().id_salt("menu").max_height(h).auto_shrink([false, false]), |ui| {
            ui.spacing_mut().item_spacing.y = HAIR;
            let projects = self.projects.as_ref().map(|p| list(&p["list"])).unwrap_or_default();
            if !projects.is_empty() {
                ui.add_space(STEP);
                heading(ui, "Projects");
                for x in &projects {
                    let wait = x["cards"].as_u64().unwrap_or(0) + x["escalations"].as_u64().unwrap_or(0);
                    let end = if wait > 0 { Some((String::new(), WAIT())) } else if x["working"] == json!(true) { Some((String::new(), ACCENT())) } else if x["newPages"].as_u64().unwrap_or(0) > 0 { Some(("new page".into(), OK())) } else { None };
                    let sc = Screen::Project(s(x, "id").into());
                    if line(ui, Ic::Folder, s(x, "name"), self.screen == sc, end) {
                        go = Some(sc);
                    }
                }
            }
            let chats = self.chats();
            if !chats.is_empty() {
                ui.add_space(STEP);
                heading(ui, "Chats");
                ui.spacing_mut().item_spacing.y = TIGHT;
                for x in chats.iter().take(12) {
                    if self.chat_row(ui, x, true) {
                        go = Some(Screen::Session(s(x, "id").into()));
                    }
                }
                if chats.len() > 12 || self.can("chats") {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                    ui.painter().text(pos2(r.left(), r.center().y), Align2::LEFT_CENTER, "All chats", strong(14.5), ACCENT());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "All chats"));
                    if resp.clicked() {
                        go = Some(Screen::Chats);
                    }
                }
            }
        });
        // the PC, always in the same place
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), foot), Sense::click());
        let whole = r;
        // what can be set there: its colours, its models, everything the window has
        let mut r = r;
        if self.can("settings") {
            let g = galley(ui.painter(), "Settings", strong(15.0), TEXT(), 120.0);
            let b = Rect::from_min_max(pos2(r.right() - g.size().x - 48.0, r.center().y - 21.0), pos2(r.right(), r.center().y + 21.0));
            let press = ui.interact(b, ui.scope_id().with("menu settings"), Sense::click());
            let on = matches!(self.screen, Screen::Set(..) | Screen::Colours) || press.is_pointer_button_down_on();
            let p = ui.painter();
            p.rect_filled(b, half(b), if on { BG3() } else { BG2() });
            icon(p, Ic::Gear, pos2(b.left() + 22.0, b.center().y), 19.0, TEXT());
            p.galley(pos2(b.left() + 36.0, b.center().y - g.size().y / 2.0), g, TEXT());
            press.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Settings"));
            self.spots.borrow_mut().insert("Settings".into(), b);
            if press.clicked() {
                go = Some(Screen::Set(String::new(), String::new()));
            }
            r.max.x = b.left() - GAP;
        }
        let p = ui.painter();
        p.line_segment([whole.left_top(), whole.right_top()], Stroke::new(1.0, LINE()));
        if resp.is_pointer_button_down_on() || self.screen == Screen::Pc {
            p.rect_filled(r.expand2(vec2(GAP, -TIGHT)), BOX, BG3());
        }
        icon(p, Ic::Pc, pos2(r.left() + 10.0, r.center().y), 21.0, over(DESK(), TEXT(), 0.72));
        let (t, c) = match &self.conn {
            Conn::Up { .. } => ("", MUTED()),
            Conn::Connecting => ("Connecting", MUTED()),
            Conn::Down(_) => ("Not connected, trying again", BAD()),
            Conn::NoPc => ("Not paired", MUTED()),
        };
        let l = rich::line(p, &self.pc_name(), strong(16.0), TEXT(), r.width() - 32.0);
        l.paint(p, pos2(r.left() + 32.0, if t.is_empty() { r.center().y - l.size().y / 2.0 } else { r.center().y - 1.0 - l.size().y }));
        let g = galley(p, t, sans(13.0), c, r.width() - 32.0);
        p.galley(pos2(r.left() + 32.0, r.center().y + 1.0), g, c);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}: {}", self.pc_name(), if t.is_empty() { "Connected" } else { t })));
        if resp.clicked() {
            go = Some(Screen::Pc);
        }
        if new.clicked() {
            self.new_chat();
        } else if let Some(sc) = go {
            self.go_root(sc);
        }
    }

    // ---------------------------------------------------------------- the start
    /// every chat this device may see, the newest first
    fn chats(&self) -> Vec<Value> {
        self.sessions.get("").map(|v| list(&v["list"])).unwrap_or_default().into_iter().filter(|x| x["archived"] != json!(true)).collect()
    }
    pub(super) fn waiting_list(&self) -> (Vec<Value>, Vec<Value>) {
        let g = |k: &str| self.needs.as_ref().map(|n| list(&n[k])).unwrap_or_default();
        (g("cards").into_iter().filter(|c| !self.answered.contains(s(c, "reqId"))).collect(), g("escalations"))
    }
    fn home_page(&mut self, ui: &mut Ui) {
        let (cards, escs) = self.waiting_list();
        let chats = self.chats();
        // the words stand lower the less there is to see
        let room = ui.clip_rect().height();
        let beside = self.wide;
        let shown = if beside { 0 } else { chats.len().min(6) };
        let waits = (cards.len() + escs.len()).min(2) as f32;
        // its colours first: flatter where there is little room (the keyboard, a card), never gone
        let high = if room < 520.0 || waits > 0.0 { 88.0 } else { 148.0 };
        let used = 60.0 + high + EDGE + shown as f32 * (64.0 + GAP) + waits * 220.0;
        ui.add_space(((room - used) * 0.4).clamp(10.0, 190.0));
        face(ui, high);
        ui.add_space(EDGE);
        ui.vertical_centered(|ui| rich::Text::new("What are we working on?", display(27.0), TEXT()).show(ui, ""));
        ui.add_space(EDGE);
        if self.projects.is_none() && chats.is_empty() && self.needs.is_none() {
            ui.vertical_centered(|ui| self.loading(ui, "projects"));
            return;
        }
        let mut n = 0;
        for c in cards.iter().take(2) {
            self.card_view(ui, c);
            ui.add_space(GAP);
            n += 1;
        }
        for e in escs.iter().take(2 - n) {
            self.escalation_view(ui, e);
            ui.add_space(GAP);
            n += 1;
        }
        self.fit_row(ui);
        let more = cards.len() + escs.len() - n;
        if more > 0 {
            if soft(ui, Some(Ic::Flag), &format!("{} more {} for you", more, if more == 1 { "waits" } else { "wait" }), "", WAIT()).clicked() {
                self.go(Screen::Needs);
            }
            ui.add_space(GAP);
        }
        ui.spacing_mut().item_spacing.y = GAP;
        for x in chats.iter().take(shown) {
            if self.chat_row(ui, x, false) {
                self.go(Screen::Session(s(x, "id").into()));
            }
        }
    }
    fn chats_page(&mut self, ui: &mut Ui) {
        let mut chats = self.chats();
        if chats.is_empty() {
            if self.sessions.contains_key("") { muted(ui, "No chats yet.", 15.5) } else { return self.loading(ui, "sessions:") };
        }
        ui.spacing_mut().item_spacing.y = GAP;
        let old = if self.archive { self.sessions.get("archived").map(|v| list(&v["list"])) } else { None };
        let n = chats.len();
        chats.extend(old.iter().flatten().cloned());
        for (i, x) in chats.iter().enumerate() {
            if i == n {
                ui.add_space(GAP);
                heading(ui, "In the archive");
            }
            if self.chat_row(ui, x, false) {
                self.go(Screen::Session(s(x, "id").into()));
            }
        }
        if old.is_some_and(|l| l.is_empty()) {
            muted(ui, "Nothing is in the archive.", 14.5);
        }
        ui.add_space(TIGHT);
        if soft(ui, Some(Ic::Archive), if self.archive { "Hide the archive" } else { "Show the archive" }, "", TEXT()).clicked() {
            self.archive = !self.archive;
            self.lists();
        }
    }
    /// a chat in a list: its name and the last thing said; true when it was pressed (a long press: what can be done with it).
    /// Each stands in a box of its own, so that it is seen that it can be pressed (the owner, 26 Dec 2026); the open one's is lighter
    fn chat_row(&mut self, ui: &mut Ui, x: &Value, small: bool) -> bool {
        let sid = s(x, "id");
        let (st, say) = state(x);
        let on = small && self.screen == Screen::Session(sid.into());
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if small { 46.0 } else { 64.0 }), Sense::click());
        let p = ui.painter().clone();
        // (in the menu the names stand under its other lines, and the box reaches past them; on a page the box ends where the page's other things do)
        let (at, inside) = if small { (r.expand2(vec2(GAP, 0.0)), 0.0) } else { (r, EDGE) };
        p.rect_filled(at, BOX, chat_box(small, on, &resp));
        let (left, right) = (r.left() + inside, r.right() - inside);
        // (its place is kept, so that a name does not change its length when a model starts)
        dot(&p, pos2(right - 5.0, r.center().y - if small { 0.0 } else { 10.0 }), st);
        // (one that the owner keeps at the top)
        let pin = x["pinned"] == json!(true);
        if pin {
            let beside = if matches!(st, "" | "idle" | "done") { 0.0 } else { 17.0 };
            icon(&p, Ic::Pin, pos2(right - 6.0 - beside, r.center().y - if small { 0.0 } else { 10.0 }), 15.0, MUTED());
        }
        let w = right - left - if pin { 40.0 } else { 22.0 };
        let l = rich::line(&p, s(x, "title"), if on { strong(15.5) } else if small { sans(15.5) } else { strong(16.5) }, TEXT(), w);
        if small {
            l.paint(&p, pos2(left, r.center().y - l.size().y / 2.0));
        } else {
            l.paint(&p, pos2(left, r.center().y - 10.0 - l.size().y / 2.0));
            let project = s(x, "projectName");
            let (t, c) = say.unwrap_or_else(|| {
                let last = s(x, "last");
                (if last.is_empty() { project.to_string() } else if project.is_empty() { last.to_string() } else { format!("{}: {}", project, last) }, MUTED())
            });
            let l = rich::line(&p, &t, sans(14.5), c, right - left);
            l.paint(&p, pos2(left, r.center().y + 13.0 - l.size().y / 2.0));
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", s(x, "title"), st)));
        if resp.long_touched() || resp.secondary_clicked() {
            self.open_sheet(Sheet::Chat(sid.into(), s(x, "title").into()));
            return false;
        }
        resp.clicked()
    }

    // ---------------------------------------------------------------- finding things again
    fn search_page(&mut self, ui: &mut Ui) {
        let id = egui::Id::unique("search field");
        let r = self.plat.text_field(ui, id, &mut self.query, crate::platform::Kind::Search, |ui, t| {
            ui.add(TextEdit::singleline(t).id(id).hint_text("Words you remember").desired_width(f32::INFINITY).font(sans(17.0)).margin(Margin::symmetric(16, 14)))
        });
        let now = self.now();
        // the page opens with the cursor in it
        if self.query.is_empty() && !r.has_focus() && now - self.turned < 0.3 {
            r.request_focus();
        }
        if r.changed() {
            self.query_at = now + 0.25;
        }
        if self.query_at > 0.0 {
            if now >= self.query_at {
                self.query_at = 0.0;
                let q = self.query.trim().to_string();
                if q.len() > 1 {
                    self.net.call(&format!("search:{}", self.query), "search", json!({"q": q}));
                } else {
                    self.found = None;
                }
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
        ui.add_space(GAP);
        let Some(f) = self.found.clone() else { return };
        let l = list(&f["list"]);
        if l.is_empty() {
            muted(ui, "Nothing with these words.", 15.5);
        }
        ui.spacing_mut().item_spacing.y = GAP;
        for x in &l {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
            let p = ui.painter();
            // (chats too: the same boxes as in chat_row)
            p.rect_filled(r, BOX, chat_box(false, false, &resp));
            let r = r.shrink2(vec2(EDGE, 0.0));
            let g = galley(p, &x["updated"].as_u64().map(when).unwrap_or_default(), sans(13.0), MUTED(), 90.0);
            p.galley(pos2(r.right() - g.size().x, r.top() + 13.0), g.clone(), MUTED());
            rich::line(p, s(x, "title"), strong(16.5), TEXT(), r.width() - g.size().x - 12.0).paint(p, pos2(r.left(), r.top() + 11.0));
            rich::line(p, s(x, "snippet"), sans(14.5), MUTED(), r.width()).paint(p, pos2(r.left(), r.top() + 36.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, s(x, "title")));
            if resp.clicked() {
                self.go(Screen::Session(s(x, "sid").into()));
            }
        }
    }

    // ---------------------------------------------------------------- one project
    fn project_page(&mut self, ui: &mut Ui, pid: &str) {
        let info = self.project(pid).unwrap_or(json!({}));
        let sess = self.sessions.get(pid).map(|v| list(&v["list"]));
        let n = |k: &str| info[k].as_u64().unwrap_or(0);
        let some = |x: u64| if x > 0 { x.to_string() } else { String::new() };
        // everything the project has, each as wide as its word
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            let mut b = vec![(Ic::Board, "Board", String::new(), TEXT(), Screen::Board(pid.into()))];
            if self.can("work") {
                b.insert(0, (Ic::Changes, "Changes", some(n("work")), if n("work") > 0 { ACCENT() } else { TEXT() }, Screen::Changes(pid.into())));
            }
            if self.can("pages") {
                b.insert(0, (Ic::Page, "Pages", if n("newPages") > 0 { format!("{} new", n("newPages")) } else { String::new() }, if n("newPages") > 0 { ACCENT() } else { TEXT() }, Screen::Pages(pid.into())));
            }
            if self.can("team") {
                b.push((Ic::Team, "Team", String::new(), TEXT(), Screen::Team(pid.into())));
            }
            b.push((Ic::Timeline, "Timeline", String::new(), TEXT(), Screen::Timeline(pid.into())));
            if self.can("settings") {
                b.push((Ic::Gear, "Settings", String::new(), TEXT(), Screen::Set("p:".into(), pid.into())));
            }
            for (ic, t, more, c, sc) in b {
                if soft(ui, Some(ic), t, &more, c).clicked() {
                    self.go(sc);
                }
            }
        });
        // who is at work right now
        let busy: Vec<Value> = sess.iter().flatten().flat_map(|x| list(&x["subs"])).filter(|x| matches!(s(x, "status"), "working" | "running" | "waiting" | "queued")).take(5).collect();
        if !busy.is_empty() {
            ui.add_space(GAP);
            self.crew(ui, info["architect"].as_str().unwrap_or("not set"), &busy);
        }
        // what waits in this project is answered here
        let (cards, escs) = self.waiting_list();
        for c in cards.iter().filter(|c| s(c, "pid") == pid || s(c, "project") == pid) {
            ui.add_space(GAP);
            self.card_view(ui, c);
        }
        for e in escs.iter().filter(|e| s(e, "pid") == pid) {
            ui.add_space(GAP);
            self.escalation_view(ui, e);
        }
        ui.add_space(EDGE);
        match sess {
            None => self.loading(ui, &format!("sessions:{}", pid)),
            Some(l) if l.is_empty() => {}
            Some(l) => {
                ui.spacing_mut().item_spacing.y = GAP;
                for x in &l {
                    if self.chat_row(ui, x, false) {
                        self.go(Screen::Session(s(x, "id").into()));
                    }
                }
            }
        }
    }
}

/// the ground of a chat's box: on a page as strong as a button's, in the menu (which is darker) one step quieter, and the open one's lit
fn chat_box(small: bool, on: bool, resp: &egui::Response) -> Color32 {
    let still = if small { BG2() } else { BG3() };
    if on {
        over(BG3(), ACCENT(), 0.22)
    } else if resp.is_pointer_button_down_on() || resp.hovered() {
        over(still, TEXT(), 0.08)
    } else {
        still
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chats_state_in_words() {
        let st = |v: Value| state(&v);
        assert_eq!(st(json!({"status": "waiting"})).0, "waiting");
        assert_eq!(st(json!({"run": {"label": "Claude Opus 5.6", "state": "work"}, "status": "working"})).1.map(|x| x.0).as_deref(), Some("Opus 5.6 is at work"));
        assert_eq!(st(json!({"run": null, "unread": {"kind": "done"}})).0, "new");
        assert_eq!(st(json!({"run": null, "unread": {"kind": "done", "seen": true}})).0, "");
        assert_eq!(when(now_ms() - 125_000), "2 min");
        assert_eq!(when(now_ms() - 90_000_000), "yesterday");
    }
}
