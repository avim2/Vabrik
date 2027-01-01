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
pub(super) fn when(ms: u64) -> String {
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
/// the menu stands beside the page: on a tablet, in a window, and on a phone that is folded open. A phone on its side is as
/// wide as one of those, but too low: there the page needs all of it, unless it is very wide
fn two_columns(w: f32, h: f32) -> bool {
    w >= 860.0 || w >= 600.0 && h >= 560.0
}
/// how a chat stands: the dot's name, and what is worth saying about it
fn state(x: &Value) -> (&'static str, Option<(String, Color32)>) {
    let (run, new) = (&x["run"], &x["unread"]);
    let fresh = new.is_object() && new["seen"] != json!(true) && run.is_null();
    match (s(x, "status"), s(new, "kind")) {
        ("waiting", _) => ("waiting", Some(("Waits for you".into(), WAIT()))),
        // (its project is paused, and what it has in hand is held: an older PC does not say so)
        ("working" | "running" | "queued", _) if x["paused"].is_string() => ("paused", Some((s(x, "paused").into(), MUTED()))),
        (_, _) if run.is_object() => {
            let m = if s(run, "label").is_empty() { "A model" } else { short_model(s(run, "label")) };
            ("working", Some((if s(run, "state") == "team" { format!("{} waits for its team", m) } else { format!("{} is at work", m) }, ACCENT())))
        }
        ("working" | "running", _) => ("working", Some(("Working".into(), ACCENT()))),
        (_, "question") if fresh => ("waiting", Some((format!("Asks: {}", s(new, "text")), WAIT()))),
        (_, "failed") if fresh => ("failed", Some((format!("{}: {}", if new["early"] == json!(true) { "Stopped early" } else { "Failed" }, s(new, "text")), BAD()))),
        (_, "done") if fresh => ("new", None),
        _ if x["paused"].is_string() => ("paused", None),
        _ => ("", None),
    }
}

impl PhoneApp {
    // ---------------------------------------------------------------- the frame
    pub(super) fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.notices();
        // (is this the PC that was meant? The question stays until it is answered, also after the tap on a notice)
        if self.compare.is_some() && self.screen != Screen::Pair {
            self.go_root(Screen::Pair);
        }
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
        let room = ui.available_width();
        let wide = two_columns(room, ctx.content_rect().height());
        self.wide = wide;
        // (from the first time there was room, Settings has the choice, also while the phone is folded shut)
        if wide && self.columns.is_none() {
            self.columns(true);
        }
        let wide = wide && self.columns != Some(false);
        if wide != self.beside {
            self.beside = wide;
            self.load();
        }
        // the keyboard is taller than a margin can say: an empty panel takes its place
        ui.painter().rect_filled(ctx.content_rect(), 0.0, BG());
        egui::Panel::bottom("system").exact_size(bottom).frame(Frame::new()).show_separator_line(false).show(ui, |_| {});
        let paired = self.pc.is_some() && self.compare.is_none();
        if wide && paired {
            egui::Panel::left("side").exact_size((room * 0.38).clamp(236.0, 300.0)).resizable(false).show_separator_line(false).frame(Frame::new().fill(DESK()).inner_margin(m(16.0, 12.0, 16.0, 8.0))).show(ui, |ui| {
                let under = ui.max_rect().expand2(vec2(16.0, 12.0));
                let p = ui.painter().with_clip_rect(ui.ctx().content_rect());
                picture(&p, under, 0.0, true);
                self.menu(ui)
            });
        }
        // the palette behind the message box: brighter while a model works, and then its upper end breathes slowly
        let worker = paired && matches!(&self.screen, Screen::Session(sid) if self.is_worker(sid));
        if self.has_box() || worker {
            let works = matches!(self.screen, Screen::Session(_)) && self.tx.as_ref().is_some_and(|t| t.working);
            let lit = ctx.animate_bool_with_time(egui::Id::NULL.with("glow"), works, 0.9);
            if works && look().shows_gradient() {
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
            }
            let wave = 0.5 - 0.5 * (now * 1.37).cos() as f32;
            let page = ui.available_rect_before_wrap();
            // (it goes on under the phone's own bar, at most 48 high, and rises with the keyboard without a jump)
            let foot = ctx.content_rect().bottom() - (bottom - 48.0).max(0.0);
            glow(ui.painter(), page, foot, lit, lit * wave);
        }
        let side = ((ui.available_width() - 820.0) / 2.0).clamp(if wide { 24.0 } else { 16.0 }, 120.0);
        egui::Panel::top("top").frame(Frame::new().inner_margin(m(if wide { side } else { STEP }, top + 6.0, if wide { side } else { STEP }, 6.0))).show_separator_line(false).show(ui, |ui| self.top_bar(ui));
        self.room = ui.available_height();
        if self.has_box() {
            egui::Panel::bottom("composer").frame(Frame::new().inner_margin(m(side - GAP, 4.0, side - GAP, 8.0))).show_separator_line(false).show(ui, |ui| self.composer(ui));
        } else if worker {
            egui::Panel::bottom("worker").frame(Frame::new().inner_margin(m(side, GAP, side, STEP))).show_separator_line(false).show(ui, |ui| self.worker_bar(ui));
        }
        // a page fades in and settles, so that the eye sees where it went
        let t = ((now - self.turned) / 0.16).clamp(0.0, 1.0) as f32;
        let t = if self.turned == 0.0 { 1.0 } else { egui::emath::easing::cubic_out(t) };
        if t < 1.0 {
            ctx.request_repaint();
        }
        let mut below = false;
        egui::CentralPanel::default().frame(Frame::new().inner_margin(m(side, 0.0, side, 0.0))).show(ui, |ui| {
            // ids that do not depend on which bars are showing: a field whose id changed with the keyboard would lose it again
            let page = egui::UiBuilder::new().scope_id(egui::Id::unique(format!("{:?}", self.screen)));
            ui.scope_builder(page, |ui| {
                ui.set_opacity(t);
                let area = ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(matches!(self.screen, Screen::Session(_)));
                // (two fingers on the timeline, or one that moves it sideways: the page stands still)
                let still = matches!(self.screen, Screen::Timeline(_)) && (self.part_hold != views::Hold::None || ctx.input(|i| i.multi_touch().is_some()));
                let area = if still { area.scroll_source(egui::containers::scroll_area::ScrollSource::NONE) } else { area };
                let out = crate::flick::list(ui, "page", area, |ui| {
                    ui.add_space(GAP + (1.0 - t) * 10.0);
                    if std::mem::take(&mut self.at_top) {
                        ui.scroll_to_cursor(Some(egui::Align::TOP));
                    }
                    self.told_off = false;
                    let chat = if let Screen::Session(s) = &self.screen { Some(s.clone()) } else { None };
                    let mut add = |ui: &mut Ui| {
                        self.page(ui);
                        ui.add_space(WIDE);
                    };
                    match chat {
                        Some(s) => crate::follow::end(ui, &s, add),
                        None => add(ui),
                    }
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
                // the box grows, or the suggested next message comes above it: who read the last words still sees them
                let high = out.inner_rect.height();
                // (not while a dot of the timeline leads to a place further up)
                let led = self.spot.as_ref().is_some_and(|x| x.leads(self.now()));
                if matches!(self.screen, Screen::Session(_)) && self.stood.1 && !led && high < self.stood.0 - 0.5 && !ctx.input(|i| i.pointer.any_down()) {
                    self.to_end = true;
                    ctx.request_repaint();
                }
                self.stood = (high, left < 0.5);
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
                if key(ui, Ic::Back, "Back").clicked() {
                    self.go_back();
                }
            } else if paired && !self.beside {
                let r = key(ui, Ic::Menu, "Menu");
                if self.needs_count() > 0 && self.screen != Screen::Home {
                    ui.painter().circle_filled(r.rect.center() + vec2(15.0, -15.0), 5.0, WAIT());
                }
                self.spots.borrow_mut().insert("menu".into(), r.rect);
                if r.clicked() {
                    self.ctx.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
                    self.drawer = true;
                    self.lists();
                }
            } else {
                // no icon: the title begins where the words of the page begin
                words = Some(ui.cursor().left() + if self.beside { 0.0 } else { TIGHT });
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
            let cy = ui.max_rect().center().y;
            let p = ui.painter().clone();
            let mut right = chat.as_ref().filter(|sid| !self.is_worker(sid)).map_or(ui.max_rect().right() - TIGHT, |sid| self.chat_keys(ui, sid, &title));
            // (in a chat that word stands under its name)
            if let Some((t, c)) = state.filter(|_| chat.is_none()) {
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
            let x = words.unwrap_or(ui.cursor().left() + GAP);
            if let Some(sid) = chat {
                return self.chat_name(ui, Rect::from_min_max(pos2(x, cy - 22.0), pos2(right - GAP, cy + 22.0)), &sid, &title, state);
            }
            let l = rich::line(&p, &title, strong(17.0), TEXT(), right - x);
            l.paint(&p, pos2(x, cy - l.size().y / 2.0));
        });
    }
    /// at the right of a chat's top, two keys in one shape: how full its context is, and what can be done with it. Where they begin
    fn chat_keys(&mut self, ui: &mut Ui, sid: &str, title: &str) -> f32 {
        const W: f32 = 45.0;
        let (end, cy) = (ui.max_rect().right(), ui.max_rect().center().y);
        let p = ui.painter().clone();
        // (one key alone is round)
        let full = self.tx.as_ref().filter(|t| t.sid == sid && self.can("ask")).and_then(Talk::full);
        let key = |x: f32, name: &str, id: &str, left: bool, right: bool| {
            let r = Rect::from_min_size(pos2(x, cy - 22.0), vec2(if left && right { 44.0 } else { W }, 44.0));
            let resp = ui.interact(r, egui::Id::NULL.with(id), Sense::click());
            let c = |outer: bool| if outer { 22 } else { 6 };
            p.rect_filled(r, egui::CornerRadius { nw: c(left), sw: c(left), ne: c(right), se: c(right) }, if resp.is_pointer_button_down_on() { LINE() } else { BG3() });
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
            (r, resp)
        };
        let alone = full.is_none();
        let (r, more) = key(end - if alone { 44.0 } else { W }, "What can be done with this chat", "more", alone, true);
        icon(&p, Ic::Dots, r.center() - vec2(if alone { 0.0 } else { 1.0 }, 0.0), 22.0, over(BG3(), TEXT(), 0.85));
        self.spots.borrow_mut().insert("more".into(), r);
        let mut begins = r.left();
        if let Some(f) = full {
            let (r, ring) = key(end - 2.0 * W - 2.0, &format!("Context, {:.0}% full", f * 100.0), "ring", true, false);
            crate::theme::ring(&p, r.center() + vec2(1.0, 0.0), 10.0, f);
            self.spots.borrow_mut().insert("ring".into(), r);
            begins = r.left();
            if ring.clicked() {
                self.go(Screen::Set(format!("room:{}", sid), String::new()));
            }
        }
        if more.clicked() {
            self.open_sheet(Sheet::Chat(sid.into(), title.into()));
        }
        begins
    }
    /// a chat's name, and under it the project it belongs to: a press goes there. While the PC is not there, that is said instead
    fn chat_name(&mut self, ui: &mut Ui, r: Rect, sid: &str, title: &str, state: Option<(&str, Color32)>) {
        let p = ui.painter().clone();
        let of = self.tx.as_ref().filter(|t| t.sid == sid).and_then(|t| t.project.clone().map(|id| (id, t.project_name.clone())));
        let under = state.map(|(t, c)| (t.to_string(), c, None)).or_else(|| of.as_ref().map(|(_, n)| (n.clone(), MUTED(), Some(Ic::Folder))));
        let name = name_line(&p, title, strong(16.5), r.width());
        let resp = ui.interact(r, egui::Id::NULL.with("chat name"), Sense::click());
        let Some((t, c, ic)) = under else {
            name.paint(&p, pos2(r.left(), r.center().y - name.size().y / 2.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
            if resp.clicked() && !self.is_worker(sid) {
                self.open_sheet(Sheet::Chat(sid.into(), title.into()));
            }
            return;
        };
        let left = if ic.is_some() { 18.0 } else { 0.0 };
        let l = rich::line(&p, &t, sans(13.5), c, r.width() - left - 16.0);
        if resp.is_pointer_button_down_on() {
            let w = name.size().x.max(left + l.size().x + 16.0);
            p.rect_filled(Rect::from_min_size(r.min, vec2(w, r.height())).expand2(vec2(GAP, 0.0)), BOX, BG2());
        }
        name.paint(&p, pos2(r.left(), r.top() + 12.0 - name.size().y / 2.0));
        let y = r.top() + 33.0;
        if let Some(ic) = ic {
            icon(&p, ic, pos2(r.left() + 7.0, y), 14.0, c);
        }
        l.paint(&p, pos2(r.left() + left, y - l.size().y / 2.0));
        icon(&p, Ic::Next, pos2(r.left() + left + l.size().x + 8.0, y + 0.5), 12.0, c);
        self.spots.borrow_mut().insert("chat project".into(), r);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", title, t)));
        if resp.clicked() {
            match of.filter(|_| state.is_none()) {
                Some((pid, _)) => self.go(Screen::Project(pid)),
                None if state.is_none() => {}
                None => self.go(Screen::Pc),
            }
        }
    }

    // ---------------------------------------------------------------- what lies over the page
    /// what an action came to, for a moment
    fn toast_layer(&mut self, ctx: &egui::Context, bottom: f32, now: f64) {
        let Some((t, ok, at)) = self.toast.clone() else { return };
        // (a message is read in passing: a long one is cut, and never covers the page)
        let t = if t.chars().count() > 260 { format!("{}\u{2026}", t.chars().take(250).collect::<String>().rsplit_once(' ').map_or("", |x| x.0)) } else { t };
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
        if now - at > 8.0 || self.needs.is_some() && !self.for_owner() && now - at > 1.5 {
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
        if self.beside {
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

    /// the menu beside the page, or one page over the whole screen: kept on this device
    pub(super) fn columns(&mut self, on: bool) {
        self.columns = Some(on);
        self.store.set_columns(on);
    }
    // ---------------------------------------------------------------- the menu
    fn menu(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = HAIR;
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(28.0, 40.0), Sense::hover());
            logo(ui.painter(), r.center(), 28.0);
            ui.label(RichText::new("Vabrik").font(display(18.5)).color(TEXT()));
            // with room for both: beside the page, or the page alone
            if self.wide {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if key(ui, Ic::Side, if self.beside { "One page" } else { "Two columns" }).clicked() {
                        self.columns(!self.beside);
                    }
                });
            }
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
        if self.can("weaves") {
            let new: u64 = self.projects.as_ref().map(|p| list(&p["list"])).unwrap_or_default().iter().map(|x| x["newPages"].as_u64().unwrap_or(0)).sum();
            if line(ui, Ic::Page, "Weaves", self.screen == Screen::Pages(String::new()), (new > 0).then(|| (format!("{} new", new), OK()))) {
                go = Some(Screen::Pages(String::new()));
            }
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
                    let end = if wait > 0 { Some((String::new(), WAIT())) } else if x["paused"].is_string() { Some(("paused".into(), MUTED())) } else if x["working"] == json!(true) { Some((String::new(), ACCENT())) } else if x["newPages"].as_u64().unwrap_or(0) > 0 { Some(("new weave".into(), OK())) } else { None };
                    let sc = Screen::Project(s(x, "id").into());
                    // (a cloud in place of the folder: tasks of it may run on a company's computers)
                    if line(ui, if x["away"].is_string() { Ic::Cloud } else { Ic::Folder }, s(x, "name"), self.screen == sc, end) {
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
        (g("cards").into_iter().filter(|c| !self.answered.contains(s(c, "reqId"))).collect(), g("escalations").into_iter().filter(|e| !super::tries::is(e)).collect())
    }
    fn home_page(&mut self, ui: &mut Ui) {
        let (cards, escs) = self.waiting_list();
        let chats = self.chats();
        // the words stand lower the less there is to see
        let room = ui.clip_rect().height();
        let beside = self.beside;
        let shown = if beside { 0 } else { chats.len().min(6) };
        let waits = (cards.len() + escs.len()).min(2).max(self.tries().len().min(1)) as f32;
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
        // (what can be tried stands here while nothing waits)
        let tries = self.tries();
        if n == 0 && let Some(e) = tries.first() {
            self.try_view(ui, e);
            ui.add_space(GAP);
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
        // (the PC lists the newest only)
        let older = |ui: &mut Ui, v: Option<&Value>| if let Some(k) = v.and_then(|v| v["more"].as_u64()).filter(|k| *k > 0) {
            muted(ui, if k == 1 { "1 older chat is not listed. Search finds it.".into() } else { format!("{} older chats are not listed. Search finds them.", k) }, 14.5);
        };
        for (i, x) in chats.iter().enumerate() {
            if i == n {
                older(ui, self.sessions.get(""));
                ui.add_space(GAP);
                heading(ui, "In the archive");
            }
            if self.chat_row(ui, x, false) {
                self.go(Screen::Session(s(x, "id").into()));
            }
        }
        older(ui, self.sessions.get(if chats.len() > n { "archived" } else { "" }));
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
        let (ink, a) = chat_box(on, resp.is_pointer_button_down_on() || resp.hovered());
        p.rect_filled(at, BOX, alpha(ink, a));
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
        if !ui.is_rect_visible(r) {
            return false;
        }
        let l = name_line(&p, s(x, "title"), if on { strong(15.5) } else if small { sans(15.5) } else { strong(16.5) }, w);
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
                self.errors.retain(|k, _| !k.starts_with("search:"));
                if q.len() > 1 {
                    self.net.call(&format!("search:{}", self.query), "search", json!({"q": q}));
                    self.looks = Some(self.query.clone());
                } else {
                    self.found = None;
                }
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
        ui.add_space(GAP);
        // why nothing comes, or that it is looked for
        let tag = format!("search:{}", self.query);
        if self.errors.contains_key(&tag) || self.query.trim().len() > 1 && !matches!(self.conn, Conn::Up { .. }) {
            return self.loading(ui, &tag);
        }
        if self.looks.as_ref() == Some(&self.query) {
            muted(ui, "Searching", 15.5);
        }
        let Some(f) = self.found.clone() else { return };
        let l = list(&f["list"]);
        if l.is_empty() && self.looks.is_none() {
            muted(ui, "Nothing with these words.", 15.5);
        }
        ui.spacing_mut().item_spacing.y = GAP;
        for x in &l {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
            let p = ui.painter();
            // (chats too: the same boxes as in chat_row)
            let (ink, a) = chat_box(false, resp.is_pointer_button_down_on() || resp.hovered());
            p.rect_filled(r, BOX, alpha(ink, a));
            let r = r.shrink2(vec2(EDGE, 0.0));
            let g = galley(p, &x["updated"].as_u64().map(when).unwrap_or_default(), sans(13.0), MUTED(), 90.0);
            p.galley(pos2(r.right() - g.size().x, r.top() + 13.0), g.clone(), MUTED());
            name_line(p, s(x, "title"), strong(16.5), r.width() - g.size().x - 12.0).paint(p, pos2(r.left(), r.top() + 11.0));
            rich::line(p, s(x, "snippet"), sans(14.5), MUTED(), r.width()).paint(p, pos2(r.left(), r.top() + 36.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, s(x, "title")));
            if resp.clicked() {
                self.go(Screen::Session(s(x, "sid").into()));
            }
        }
    }

    /// the chat of one piece of work; one that has not begun, or that runs at its maker's, has a page that says what it was asked
    pub(super) fn open_worker(&mut self, pid: &str, x: &Value) {
        let sid = s(x, "sid");
        if !sid.is_empty() {
            self.workers.insert(sid.into());
            self.go(Screen::Session(sid.into()));
        } else if self.can("settings") {
            self.go(Screen::Set(format!("p:sub:{}", s(x, "id")), pid.into()));
        } else {
            self.toast("It has not begun yet.", true);
        }
    }

    // ---------------------------------------------------------------- one project
    fn project_page(&mut self, ui: &mut Ui, pid: &str) {
        let info = self.project(pid).unwrap_or(json!({}));
        let sess = self.sessions.get(pid).map(|v| list(&v["list"]));
        let n = |k: &str| info[k].as_u64().unwrap_or(0);
        if let Some(who) = info["away"].as_str() {
            chip(ui, &format!("runs in the cloud: {}", who), Some(WARN()));
            muted(ui, "Tasks of this project may leave your PC. You can change that at the PC: the project, Files, Git.", 13.0);
            ui.add_space(GAP);
        }
        let rests = info["paused"].as_str().map(String::from);
        if let Some(t) = &rests {
            let r = Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(Margin::same(14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(t).font(sans(15.5)).color(TEXT())).wrap());
                ui.add_space(GAP);
                button(ui, !self.busy.contains("pause"), "Resume")
            });
            if r.inner.clicked() {
                self.act("pause", "pause", json!({"pid": pid, "how": "go"}));
            }
            ui.add_space(GAP);
        }
        // everything the project has, as tiles of one size (None: it rests)
        let mut b: Vec<(Ic, &str, u64, Option<Screen>)> = vec![];
        if self.can("pages") {
            b.push((Ic::Page, "Weaves", n("newPages"), Some(Screen::Pages(pid.into()))));
        }
        if self.can("work") {
            b.push((Ic::Changes, "Changes", n("work"), Some(Screen::Changes(pid.into()))));
        }
        b.push((Ic::Board, "Board", 0, Some(Screen::Board(pid.into()))));
        if self.can("team") {
            b.push((Ic::Team, "Team", 0, Some(Screen::Team(pid.into()))));
        }
        b.push((Ic::Timeline, "Timeline", 0, Some(Screen::Timeline(pid.into()))));
        if self.can("settings") {
            b.push((Ic::Lock, "Permissions", 0, Some(Screen::Set("p:policies".into(), pid.into()))));
            b.push((Ic::Gear, "Settings", 0, Some(Screen::Set("p:".into(), pid.into()))));
        }
        if self.can("pause") && rests.is_none() && info["id"].is_string() {
            b.push((Ic::Pause, "Pause", 0, None));
        }
        let all = ui.available_width().min(crew::MOST);
        let cols = if all < 560.0 { 4 } else { b.len() };
        let w = (all - GAP * (cols - 1) as f32) / cols as f32;
        for l in b.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for (ic, t, new, to) in l {
                    if compose::tile(ui, *ic, t, *new, w).clicked() {
                        match to {
                            Some(to) => self.go(to.clone()),
                            None => self.open_sheet(Sheet::Pause(pid.into())),
                        }
                    }
                }
            });
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
        // the whole team, with who is at work right now
        if let Some(team) = self.teams.get(pid).cloned().filter(|_| self.can("team")) {
            ui.add_space(STEP);
            let l = crew::seats(&team, sess.as_deref().unwrap_or(&[]));
            if let Some(to) = self.team_plan(ui, &l) {
                self.team_go(pid, to);
            }
        }
        // (a PC from before says only who is at work)
        let busy: Vec<Value> = sess.iter().flatten().flat_map(|x| list(&x["subs"])).filter(|x| matches!(s(x, "status"), "working" | "running" | "waiting" | "queued")).take(5).collect();
        if !busy.is_empty() && !self.can("team") {
            ui.add_space(GAP);
            match self.crew(ui, short_model(info["architect"].as_str().unwrap_or("not set")), &busy) {
                Some(0) => {
                    // the chat that has them at work
                    let has = |x: &&Value| list(&x["subs"]).iter().any(|y| y["id"] == busy[0]["id"]);
                    if let Some(x) = sess.iter().flatten().find(has) {
                        self.go(Screen::Session(s(x, "id").into()));
                    }
                }
                Some(i) => self.open_worker(pid, &busy[i - 1]),
                None => {}
            }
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
        for e in self.tries().iter().filter(|e| s(e, "pid") == pid) {
            ui.add_space(GAP);
            self.try_view(ui, e);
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

/// a round key at the top of a page
fn key(ui: &mut Ui, ic: Ic, name: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
    ui.painter().circle_filled(r.center(), 22.0, if resp.is_pointer_button_down_on() { LINE() } else if resp.hovered() { over(BG3(), TEXT(), 0.05) } else { BG3() });
    icon(ui.painter(), ic, r.center(), 22.0, over(BG3(), TEXT(), 0.85));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    resp
}
/// a chat's name on one line, as every list and the top of the chat show it
fn name_line(p: &egui::Painter, title: &str, font: egui::FontId, w: f32) -> rich::Laid {
    let wide = |t: &str| rich::line(p, t, font.clone(), TEXT(), f32::INFINITY).size().x;
    let t = whole_words(&capital(title), |t| wide(t) <= w);
    rich::line(p, &t, font, TEXT(), w)
}
/// a name that is too long for its place ends after a whole word, and not after a small one ("Make your own version\u{2026}", not "\u{2026}version of t\u{2026}")
fn whole_words(t: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(t) {
        return t.into();
    }
    let mut l: Vec<&str> = t.split_whitespace().collect();
    while l.len() > 1 {
        l.pop();
        while l.len() > 2 && matches!(l[l.len() - 1].to_lowercase().as_str(), "a" | "an" | "the" | "of" | "to" | "for" | "and" | "or" | "in" | "on" | "at" | "by" | "with" | "from" | "my" | "your" | "is" | "that") {
            l.pop();
        }
        let s = format!("{}\u{2026}", l.join(" ").trim_end_matches([',', ';', ':', '.', '\u{2026}']));
        if fits(&s) {
            return s;
        }
    }
    // (one long word: cut where it has to be)
    t.into()
}
/// a title begins with a large letter, unless its first word is a name of its own ("iPhone", "main.rs"); the PC does the same (util.rs).
/// One that is the names of files keeps the letters they have
pub(super) fn capital(t: &str) -> String {
    let word = t.split_whitespace().next().unwrap_or("").trim_end_matches([',', ':', ';', '!', '?', '.', '\u{2026}']);
    let file = |x: &str| x.trim().rsplit_once('.').is_some_and(|(_, e)| (1..6).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()));
    if word.is_empty() || !word.chars().all(|c| c.is_lowercase() || c == '\'') || t.split(',').all(file) {
        return t.into();
    }
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// a chat's box is see-through: a breath of ink on what lies behind it, so that the palette's picture goes on under the list;
/// the open one is lit with the palette's pencil. The colour and how much of it
fn chat_box(on: bool, held: bool) -> (Color32, f32) {
    match (on, held, light()) {
        (true, ..) => (ACCENT(), if light() { 0.16 } else { 0.24 }),
        (_, true, l) => (TEXT(), if l { 0.09 } else { 0.13 }),
        (_, _, l) => (TEXT(), if l { 0.045 } else { 0.07 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chats_box_is_see_through_and_its_name_reads_on_every_picture() {
        use crate::palette::{along, contrast, hush, pack, Look, PALETTES};
        let _t = crate::theme::turn();
        let rgb = |c: Color32| (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32;
        for (palette, p) in PALETTES.iter().enumerate() {
            for l in [false, true] {
                Look { palette, light: l, ..Default::default() }.apply();
                for (on, held) in [(false, false), (false, true), (true, false)] {
                    let (c, a) = chat_box(on, held);
                    assert!((0.03..0.3).contains(&a), "{}: {a}", p.name);
                    // the menu: the hushed picture; a page: its plain ground
                    let mut grounds: Vec<Color32> = (0..=20).map(|i| pack(hush(along(p.stops, i as f32 / 20.0), l))).map(|v| Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)).collect();
                    grounds.push(BG());
                    for g in grounds {
                        let n = contrast(rgb(TEXT()), rgb(over(g, c, a)));
                        assert!(n >= 4.5, "{} light {l} on {on} held {held}: {n}", p.name);
                    }
                    if !on {
                        let n = contrast(rgb(MUTED()), rgb(over(BG(), c, a)));
                        assert!(n >= if held { 3.5 } else { 4.5 }, "{} light {l} held {held}: the second line {n}", p.name);
                    }
                }
            }
        }
        Look::default().apply();
    }
    /// a project that may use the cloud says so, with the company's name; one that stays on the PC has no such line
    #[test]
    fn a_project_in_the_cloud_says_so() {
        let _t = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("oda-cloud-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = egui::Context::default();
        crate::theme::setup(&ctx, true);
        let mut app = PhoneApp::new(ctx.clone(), crate::platform::Platform::desktop(dir.clone()), None);
        app.projects = Some(json!({"list": [{"id": "p1", "name": "Garden", "away": "Anthropic"}, {"id": "p2", "name": "Cellar"}]}));
        fn texts(s: &egui::Shape, l: &mut String) {
            match s {
                egui::Shape::Text(t) => { l.push_str(&t.galley.job.text); l.push('\n') }
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, l)),
                _ => {}
            }
        }
        let mut seen = |pid: &str| {
            let mut l = String::new();
            for _ in 0..3 {
                let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(412.0, 900.0))), ..Default::default() };
                let out = ctx.run_ui(raw, |ui| app.project_page(ui, pid));
                l.clear();
                out.shapes.iter().for_each(|s| texts(&s.shape, &mut l));
            }
            l
        };
        let (a, b) = (seen("p1"), seen("p2"));
        assert!(a.contains("runs in the cloud: Anthropic") && a.contains("may leave your PC"), "{a}");
        assert!(!b.contains("cloud") && !b.contains("leave your PC"), "{b}");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_long_name_ends_after_a_whole_word() {
        let cut = |t: &str, n: usize| whole_words(t, |x| x.chars().count() <= n);
        assert_eq!(cut("Make your own version of the chrome dino game", 27), "Make your own version\u{2026}");
        assert_eq!(cut("Make your own version of the chrome dino game", 36), "Make your own version of the chrome\u{2026}");
        assert_eq!(cut("Garden plan", 27), "Garden plan");
        assert_eq!(cut("Move the old invoices, then name them by\u{2026}", 24), "Move the old invoices\u{2026}");
        // one word that does not fit is cut by the line itself
        assert_eq!(cut("Donaudampfschifffahrtsgesellschaft", 10), "Donaudampfschifffahrtsgesellschaft");
    }
    #[test]
    fn a_title_begins_with_a_large_letter_and_a_file_keeps_its_name() {
        for (t, want) in [("make your own game", "Make your own game"), ("iPhone app", "iPhone app"), ("main.rs does not build", "main.rs does not build"), ("garden plan.pdf, beach.jpg", "garden plan.pdf, beach.jpg"), ("Garden plan", "Garden plan"), ("", "")] {
            assert_eq!(capital(t), want);
        }
    }
    #[test]
    fn a_chats_state_in_words() {
        let st = |v: Value| state(&v);
        assert_eq!(st(json!({"status": "waiting"})).0, "waiting");
        assert_eq!(st(json!({"run": {"label": "Claude Opus 5.6", "state": "work"}, "status": "working"})).1.map(|x| x.0).as_deref(), Some("Opus 5.6 is at work"));
        assert_eq!(st(json!({"run": null, "unread": {"kind": "done"}})).0, "new");
        assert_eq!(st(json!({"run": null, "unread": {"kind": "done", "seen": true}})).0, "");
        // a paused project: held, whatever its turn and its team are in the middle of. A question and news come first
        let held = |v: Value| { let mut v = v; v["paused"] = json!("Paused"); let (d, t) = state(&v); (d, t.map(|x| x.0).unwrap_or_default()) };
        assert_eq!(held(json!({"run": {"label": "Claude Opus 5.6", "state": "team"}, "status": "working"})), ("paused", "Paused".to_string()));
        assert_eq!(held(json!({"run": null, "status": "working"})), ("paused", "Paused".to_string()));
        assert_eq!(held(json!({"run": null, "status": "waiting"})).0, "waiting");
        assert_eq!(held(json!({"run": null, "status": "idle", "unread": {"kind": "done"}})).0, "new");
        assert_eq!(held(json!({"run": null, "status": "idle"})), ("paused", String::new()));
        assert_eq!(when(now_ms() - 125_000), "2 min");
        assert_eq!(when(now_ms() - 90_000_000), "yesterday");
    }
}
