// Settings: one place, ten pages, the same on the PC and the phone.
//
// At the left "Find a setting", the pages, and "Show all options"; at the right the page. A window without room for both shows the list
// first, as the phone does. A page has at the top what most people need, and one line "More options" at its end that names the rest.
// What a page holds is drawn where it always was (updatesui.rs, notesui.rs, nodesui.rs ...); this is the frame, and the pages that had none.
use super::pickui::{free_row, FREE, ITSELF};
use super::projui::Tab;
use super::theme::*;
use super::uitest::probe;
use super::{App, Freedom, Op};
use crate::options;
use crate::util::str_of;
use eframe::egui::{self, pos2, vec2, Align, Align2, Id, Layout, Rect, RichText, Sense, Stroke, TextEdit, Ui, UiBuilder};
use serde_json::{json, Value};

/// the pages' list, and a page at its widest
const LIST: f32 = 208.0;
const BODY: f32 = 760.0;
/// how wide the two are together
pub(super) const WIDTH: f32 = LIST + APART + BODY;
/// less than this: one of them at a time
const BOTH: f32 = 700.0;

/// the page of one model: its name stands in its place
const MODEL: &str = "Model";

fn sign(page: &str) -> char {
    match page {
        "accounts" => ic::PERSON,
        "models" => ic::CHIP,
        "chats" => ic::CHAT,
        "permissions" => ic::LOCK,
        "you" => ic::EDIT,
        "voice" => ic::SPEAKER,
        "look" => ic::LOOK,
        "devices" => ic::PHONE,
        "addons" => ic::LINK,
        _ => ic::REFRESH,
    }
}

#[derive(Default)]
pub struct SetUi {
    /// a page that is nothing but settings (the others have a flag of their own: `set_at`)
    pub(super) page: Option<&'static str>,
    /// one model of "Models on this PC": its key and its name
    pub(super) model: Option<(String, String)>,
    /// where Settings was left
    last: Option<&'static str>,
    /// no room for both: the list is what is shown
    pub(super) list: bool,
    one: bool,
    pub(super) find: String,
    typing: bool,
    /// what stands above "More options" on the open page (`set_up`), and which page that is
    up: Vec<(&'static str, bool)>,
    was: Option<(&'static str, &'static str)>,
    /// "Show all options"
    pub(super) all: bool,
    /// the pages whose "More options" is open
    open: Vec<String>,
    /// ... and the one that Search came to
    show: Option<&'static str>,
    /// Auto+ was pressed once
    sure: super::pickui::Twice,
    /// what holds for every chat (context.rs), and when it was read
    chats: Option<(f64, Value)>,
}
impl SetUi {
    pub(super) fn new(cfg: &crate::util::Config) -> Self {
        SetUi { all: options::all(cfg), open: options::open(cfg), ..Default::default() }
    }
}

// ---------------------------------------------------------------- the lines a page is made of
/// lines in one card, with a hair line between them
#[derive(Default)]
pub(super) struct Lines(usize);
pub(super) fn lines<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui, &mut Lines) -> R) -> R {
    let r = card().inner_margin(pad(WIDE, TIGHT)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui, &mut Lines(0))
    });
    ui.add_space(GAP);
    r.inner
}
/// the lines of something that was opened, set into the card
pub(super) fn inset<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui, &mut Lines) -> R) -> R {
    let r = egui::Frame::new().fill(BG3()).corner_radius(BOX).inner_margin(pad(PAD, HAIR)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui, &mut Lines(0))
    });
    ui.add_space(PAD);
    r.inner
}
impl Lines {
    pub(super) fn between(&mut self, ui: &mut Ui) {
        if self.0 > 0 {
            let (l, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.painter().hline(l.x_range(), l.center().y, Stroke::new(1.0, alpha(LINE(), 0.7)));
        }
        self.0 += 1;
    }
    /// what it is, a word about it, and `right`, which takes `keep` of the width
    pub(super) fn line<R>(&mut self, ui: &mut Ui, key: &str, name: &str, under: &str, keep: f32, press: bool, right: impl FnOnce(&mut Ui) -> R) -> (egui::Response, R) {
        self.between(ui);
        let w = ui.available_width();
        let tw = (w - if keep > 0.0 { keep + WIDE } else { 0.0 }).max(60.0);
        let n = ui.painter().layout(name.into(), din(14.5), TEXT(), tw);
        let u = (!under.is_empty()).then(|| {
            let mut job = egui::text::LayoutJob::single_section(under.into(), egui::TextFormat { font_id: sans(13.0), color: MUTED(), line_height: Some(18.5), ..Default::default() });
            job.wrap.max_width = tw;
            ui.painter().layout_job(job)
        });
        let high = n.size().y + u.as_ref().map_or(0.0, |u| u.size().y + HAIR);
        let (r, resp) = ui.allocate_exact_size(vec2(w, (high + 2.0 * PAD).max(46.0)), if press { Sense::click() } else { Sense::hover() });
        let p = ui.painter();
        if press {
            let t = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus());
            p.rect_filled(r.expand2(vec2(GAP, 0.0)), SMALL, alpha(BG3(), t));
        }
        let top = r.center().y - high / 2.0;
        let y = top + n.size().y + HAIR;
        p.galley(pos2(r.left(), top), n, TEXT());
        if let Some(u) = u {
            p.galley(pos2(r.left(), y), u, MUTED());
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(if press { egui::Role::Button } else { egui::Role::Label }, true, format!("{}. {}", name, under)));
        let at = Rect::from_min_max(pos2(r.right() - keep, r.top()), r.right_bottom());
        let mut c = ui.new_child(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)));
        c.spacing_mut().item_spacing.x = GAP;
        let x = right(&mut c);
        found(ui, name, r);
        if !key.is_empty() {
            probe(key, &resp);
        }
        (if press { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }, x)
    }
    /// a switch: pressed?
    pub(super) fn switch(&mut self, ui: &mut Ui, key: &str, name: &str, under: &str, can: bool, on: bool) -> bool {
        self.line(ui, "", name, under, 36.0, false, |ui| {
            let c = switch(ui, can, on, name);
            probe(key, &c);
            c.clicked()
        })
        .1
    }
    /// a line that leads to a page of its own: pressed?
    pub(super) fn go(&mut self, ui: &mut Ui, key: &str, name: &str, under: &str, says: &str) -> bool {
        let g = ui.painter().layout_no_wrap(says.into(), sans(13.5), MUTED());
        let keep = (g.size().x + if says.is_empty() { 0.0 } else { GAP }).min(ui.available_width() * 0.4) + 14.0;
        self.line(ui, key, name, under, keep, true, |ui| {
            icon(ui, ic::RIGHT, 9.0, IDLE_DOT());
            ui.add(egui::Label::new(RichText::new(says).font(sans(13.5)).color(MUTED())).selectable(false).truncate());
        })
        .0
        .clicked()
    }
    /// a line that opens what stands below it: pressed?
    pub(super) fn fold(&mut self, ui: &mut Ui, key: &str, name: &str, under: &str, says: &str, open: bool) -> bool {
        let g = ui.painter().layout_no_wrap(says.into(), sans(13.5), MUTED());
        let keep = (g.size().x + if says.is_empty() { 0.0 } else { GAP }).min(ui.available_width() * 0.5) + 14.0;
        self.line(ui, key, name, under, keep, true, |ui| {
            icon(ui, if open { ic::DOWN } else { ic::RIGHT }, 9.0, IDLE_DOT());
            ui.add(egui::Label::new(RichText::new(says).font(sans(13.5)).color(MUTED())).selectable(false).truncate());
        })
        .0
        .clicked()
    }
    /// a line with a button at its right end: pressed?
    pub(super) fn act(&mut self, ui: &mut Ui, key: &str, name: &str, under: &str, can: bool, says: &str) -> bool {
        let keep = ui.painter().layout_no_wrap(says.into(), sans(13.5), TEXT()).size().x + 2.0 * ui.spacing().button_padding.x + GAP;
        self.line(ui, "", name, under, keep, false, |ui| {
            let b = button(ui, can, says);
            probe(key, &b);
            b.clicked()
        })
        .1
    }
}

impl App {
    // ---------------------------------------------------------------- which page is open
    /// the page of Settings that is open, and the page below it ("": none)
    pub(super) fn set_at(&self) -> Option<(&'static str, &'static str)> {
        if self.desk.inbox || self.pj.res.open && !self.pj.upd.open {
            return None;
        }
        if !self.pj.upd.open {
            return self.pj.nodes.open.then_some(("devices", ""));
        }
        // (in the order in which main_area looks)
        Some(if self.screen.open {
            ("permissions", "Websites and programs")
        } else if self.weaves.open {
            return None;
        } else if self.plug.open {
            ("addons", "Plugins")
        } else if self.connect.open {
            ("addons", "Connectors")
        } else if self.hooks.open {
            ("addons", "Hooks")
        } else if self.timed.open {
            return None;
        } else if self.notes.open {
            [("you", ""), ("you", "Notes on models"), ("addons", "Skills")][self.notes.tab.min(2)]
        } else if self.max.open {
            ("models", "Max mode")
        } else if self.pj.bring.open {
            ("updates", "Bring chats over")
        } else if self.pj.own.open {
            ("models", "Add a model")
        } else if self.pj.svc.open {
            ("accounts", "Paid service")
        } else if self.pj.setup.open {
            ("models", "What suits this PC?")
        } else if self.set.model.is_some() {
            ("models", MODEL)
        } else {
            (self.set.page.unwrap_or("updates"), "")
        })
    }
    pub(super) fn set_all(&self) -> bool {
        self.set.all
    }
    /// the list alone, in a window that has no room for both
    pub(super) fn set_listed(&self) -> bool {
        self.set.one && self.set.list && self.set_at().is_some()
    }
    pub(super) fn set_open(&mut self, page: &str) {
        match page {
            "updates" => self.updates_open(),
            "you" => self.notes_open(0),
            "devices" => self.nodes_open(),
            p => {
                self.updates_open();
                self.set.page = options::PAGES.iter().map(|x| x.0).find(|x| *x == p);
                if p == "permissions" {
                    self.screen.error.clear();
                    self.screen.due = true;
                }
            }
        }
        (self.set.show, self.set.chats) = (None, None);
        self.set.sure.off();
        self.side_open = false;
    }
    /// the open page with its "More options" open, for as long as it is looked at
    pub(super) fn set_unfold(&mut self) {
        self.set.show = self.set_at().map(|a| a.0).or_else(|| {
            self.cur_proj()?;
            match self.pj.tab {
                Tab::Rules => Some("project"),
                Tab::Settings => Some("projset"),
                Tab::Team => Some("team"),
                _ => None,
            }
        });
    }
    /// (the tutorial) the page of the first model there is
    pub(super) fn set_first_model(&mut self) {
        let v = self.pj.upd.view.clone().unwrap_or_default();
        self.set.model = super::updatesui::local_rows(&v).into_iter().next().map(|x| (x.0, x.3));
    }
    /// the gear: where it was left
    pub(super) fn set_gear(&mut self) {
        let was = self.set.last.unwrap_or("accounts");
        self.set_open(was);
        self.set.list = true;
    }
    pub(super) fn set_to_list(&mut self) {
        let at = self.set_at().map_or("accounts", |a| a.0);
        self.set_open(at);
        self.set.list = true;
    }
    /// Escape: out of a box first, then up from a page below a page, then back to the chats
    pub(super) fn set_escape(&mut self, _ctx: &egui::Context) {
        if self.set.typing {
            return;
        }
        match self.set_at() {
            Some((p, sub)) if !sub.is_empty() => self.set_open(p),
            _ => self.set_close(),
        }
    }
    /// is a box written in, or a list open? (Escape is theirs then; it has let go of them when the keys are looked at)
    pub(super) fn set_typing(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.set.typing = ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx);
        }
    }
    /// in the top bar, before the page's name: the way up
    pub(super) fn set_crumbs(&mut self, ui: &mut Ui, page: &'static str, sub: &'static str) {
        let up = |ui: &mut Ui, key: &str, t: &str| {
            let b = quiet(ui, |ui| {
                ui.spacing_mut().button_padding = vec2(TIGHT, TIGHT);
                ui.add(egui::Button::new(RichText::new(t).font(display(15.0))))
            });
            icon(ui, ic::RIGHT, 8.0, IDLE_DOT());
            probe(key, &b);
            b.clicked()
        };
        if self.set.one {
            if up(ui, "set:list", "Settings") {
                self.set_to_list();
                return;
            }
        } else {
            ui.label(RichText::new("Settings").font(display(15.0)).color(MUTED()));
            icon(ui, ic::RIGHT, 8.0, IDLE_DOT());
        }
        if !sub.is_empty() && up(ui, "set:up", options::page_name(page)) {
            self.set_open(page);
        }
    }
    /// the name of the page, for the top bar
    pub(super) fn set_title(&self) -> String {
        match self.set_at() {
            _ if self.set_listed() => "Settings".into(),
            Some((_, MODEL)) => self.set.model.as_ref().map(|m| m.1.clone()).unwrap_or_default(),
            Some((p, "")) => options::page_name(p).into(),
            Some((_, sub)) => sub.into(),
            None => String::new(),
        }
    }
    /// everything that lies over the chats is closed
    pub(super) fn set_close(&mut self) {
        self.updates_open();
        self.pj.upd.open = false;
    }

    // ---------------------------------------------------------------- the frame
    pub(super) fn settings_frame(&mut self, ui: &mut Ui, at: (&'static str, &'static str)) {
        let avail = ui.available_width();
        self.set.last = Some(at.0);
        if self.set.was != Some(at) {
            (self.set.was, self.set.up) = (Some(at), vec![]);
        }
        self.set.one = avail < BOTH;
        let salt = Id::new(("settings", at));
        if self.set.one {
            let list = self.set.list;
            egui::ScrollArea::vertical().id_salt(if list { Id::new("settings-list") } else { salt }).auto_shrink([false, false]).show(ui, |ui| {
                super::centered(ui, |ui| if list { self.set_list(ui, None) } else { self.set_body(ui, at) });
            });
            return;
        }
        let whole = (avail - 2.0 * WIDE).min(WIDTH);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space((avail - whole) / 2.0);
            ui.allocate_ui_with_layout(vec2(LIST, ui.available_height()), Layout::top_down(Align::Min), |ui| {
                ui.set_width(LIST);
                ui.spacing_mut().item_spacing.x = GAP;
                egui::ScrollArea::vertical().id_salt("settings-list").auto_shrink([false, false]).show(ui, |ui| self.set_list(ui, Some(at.0)));
            });
            ui.add_space(APART);
            // (its scroll bar stands at the window's edge)
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                egui::ScrollArea::vertical().id_salt(salt).auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(whole - LIST - APART);
                    self.set_body(ui, at);
                });
            });
        });
    }
    fn set_list(&mut self, ui: &mut Ui, at: Option<&'static str>) {
        ui.add_space(GAP);
        let w = ui.available_width().min(360.0);
        let r = ui.add(TextEdit::singleline(&mut self.set.find).id(Id::new("settings-find")).hint_text("Find a setting").margin(pad(PAD, GAP)).desired_width(w));
        probe("set:find", &r);
        ui.add_space(GAP);
        ui.spacing_mut().item_spacing.y = HAIR;
        let q = self.set.find.clone();
        if q.trim().is_empty() {
            let mut go = None;
            for (id, name) in options::PAGES.iter().filter(|p| p.0 != "voice" || cfg!(feature = "voice")) {
                let on = at == Some(*id);
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
                row_bg(ui, rect, &resp, on);
                row_icon(ui.painter(), rect, sign(id), if on { TEXT() } else { PRE_TEXT() });
                let g = one_line(ui.painter(), name, sans(14.0), if on { TEXT() } else { PRE_TEXT() }, rect.width() - WORDS - GAP);
                ui.painter().galley(pos2(rect.left() + WORDS, rect.center().y - g.size().y / 2.0), g, TEXT());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, *name));
                probe(&format!("set:{}", id), &resp);
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    go = Some(*id);
                }
            }
            if let Some(p) = go {
                self.set_open(p);
            }
        } else {
            let l = options::find(&q);
            if l.is_empty() {
                ui.add(egui::Label::new(RichText::new("No setting has that in its name.").font(sans(13.0)).color(MUTED())).wrap());
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let mut go = None;
            for (i, x) in l.into_iter().take(12).enumerate() {
                let (rect, resp) = ui.allocate_exact_size(vec2(w, 48.0), Sense::click());
                row_bg(ui, rect, &resp, false);
                for (t, y, f, c) in [(x.name.to_string(), -9.5, sans(14.0), TEXT()), (options::place(x), 9.5, sans(12.5), MUTED())] {
                    let g = one_line(ui.painter(), &t, f, c, rect.width() - 2.0 * PAD);
                    ui.painter().galley(pos2(rect.left() + PAD, rect.center().y + y - g.size().y / 2.0), g, c);
                }
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", x.name, options::place(x))));
                probe(&format!("set:hit:{}", i), &resp);
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("{}\n{}", x.name, options::place(x)));
                if resp.clicked() || i == 0 && enter {
                    go = Some(x);
                }
            }
            if let Some(x) = go {
                self.set_find(ui.ctx(), x);
            }
        }
        // ---------------- the one switch
        ui.add_space(PAD);
        let (l, _) = ui.allocate_exact_size(vec2(w, 1.0), Sense::hover());
        ui.painter().hline(l.x_range(), l.center().y, Stroke::new(1.0, alpha(LINE(), 0.7)));
        ui.add_space(PAD);
        let all = self.set.all;
        ui.allocate_ui_with_layout(vec2(w, 24.0), Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(TIGHT);
            let c = switch(ui, true, all, "Show all options");
            probe("set:all", &c);
            if c.clicked() {
                self.set.all = !all;
                if let Err(e) = self.be.options_all_set(!all) {
                    self.alert = Some(e);
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(GAP);
                ui.add(egui::Label::new(RichText::new("Show all options").font(sans(14.0)).color(TEXT())).selectable(false).truncate());
            });
        });
        ui.horizontal(|ui| {
            ui.add_space(GAP);
            let t = if all { "On: every page shows all it has." } else { "Off: what is rarely needed stands behind \"More options\"." };
            // (from above to below, so that it wraps: in a row it made the list as wide as itself, and the page beside it too narrow)
            ui.allocate_ui_with_layout(vec2(w - 2.0 * GAP, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.set_max_width(w - 2.0 * GAP);
                muted(ui, t, 12.5)
            });
        });
        ui.add_space(WIDE);
    }
    /// from "Find a setting", or from Search: its page, with that line in sight
    pub(super) fn set_find(&mut self, ctx: &egui::Context, x: &'static options::Opt) {
        self.set.find.clear();
        match (x.page, x.at) {
            ("project", tab) => {
                let Some(pid) = self.cur_proj().or_else(|| self.pj.projects.first().map(|p| str_of(p, "id").to_string())) else {
                    self.toast = Some(("Each project has this. There is no project yet.".into(), self.now() + 6.0));
                    return;
                };
                let tab = super::homeui::tab_of(tab);
                self.select(&pid);
                self.open_tab(&pid, tab);
                self.set_unfold();
            }
            ("chat", at) => {
                self.toast = Some((format!("Each chat has this: press {}.", at), self.now() + 6.0));
                return;
            }
            (_, "own") => self.own_open(),
            (_, "setup") => self.setup_open(),
            (_, "max") => self.max_open(),
            (_, "service") => self.svc_open(""),
            (_, "screen") => self.screen_open(),
            (_, "notes") => self.notes_open(1),
            (_, "skills") => self.notes_open(2),
            (_, "connect") => self.connect_open(),
            (_, "plugins") => self.plug_open(),
            (_, "hooks") => self.hooks_open(),
            (_, "bring") => self.bring_open(),
            (p, _) => {
                self.set_open(p);
                self.set.show = Some(x.page);
            }
        }
        look_for(ctx, x.name);
    }
    /// the end of a page: what is rarely needed. `what` names it; the page draws it when this says so
    pub(super) fn more(&mut self, ui: &mut Ui, key: &'static str, what: &str) -> bool {
        ui.add_space(GAP);
        let kept = self.set.open.iter().any(|x| x == key);
        // (what a role has more of opens with the page it is on)
        let open = self.set.all || kept || self.set.show == Some(key) || key == "role" && self.set.show == Some("team");
        if self.set.all {
            let r = eyebrow(ui, "More options");
            probe(&format!("more:{}:all", key), &r);
            ui.add_space(TIGHT);
            return true;
        }
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
        row_bg(ui, rect, &resp, false);
        let p = ui.painter();
        p.text(pos2(rect.left() + PAD, rect.center().y), Align2::CENTER_CENTER, if open { ic::DOWN } else { ic::RIGHT }, icons(9.0), MUTED());
        let g = one_line(p, "More options", din(14.5), TEXT(), rect.width() - WORDS);
        let x = rect.left() + APART + g.size().x + PAD;
        p.galley(pos2(rect.left() + APART, rect.center().y - g.size().y / 2.0), g, TEXT());
        if !open {
            let g = one_line(p, what, sans(13.0), MUTED(), rect.right() - GAP - x);
            p.galley(pos2(x, rect.center().y - g.size().y / 2.0), g, MUTED());
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, format!("More options: {}", what)));
        probe(&format!("more:{}", key), &resp);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.set.show = None;
            self.set.open.retain(|x| x != key);
            if !open {
                self.set.open.push(key.into());
            }
            if let Err(e) = self.be.options_open_set(key, !open) {
                self.alert = Some(e);
            }
        }
        ui.add_space(GAP);
        open
    }

    /// does this one stand in sight, above "More options"? It does when somebody changed it. That is settled when the page opens: a line
    /// does not jump away under the pointer that has just pressed it
    pub(super) fn set_up(&mut self, key: &'static str, changed: bool) -> bool {
        if let Some(x) = self.set.up.iter().find(|x| x.0 == key) {
            return x.1;
        }
        self.set.up.push((key, changed));
        changed
    }
    fn set_body(&mut self, ui: &mut Ui, at: (&'static str, &'static str)) {
        if at.1 == MODEL {
            self.models_page(ui);
        } else if !at.1.is_empty() || matches!(at.0, "you" | "devices") {
            self.over_page(ui);
        } else {
            match at.0 {
                "accounts" => self.set_accounts(ui),
                "models" => self.models_page(ui),
                "chats" => self.set_chats(ui),
                "permissions" => self.set_permissions(ui),
                #[cfg(feature = "voice")]
                "voice" => self.voice_page(ui),
                "look" => self.look_page(ui),
                "addons" => self.set_addons(ui),
                _ => self.updates_page(ui),
            }
        }
        ui.add_space(APART);
    }

    // ---------------------------------------------------------------- the pages that are nothing but settings
    fn set_accounts(&mut self, ui: &mut Ui) {
        ui.add_space(GAP);
        intro(ui, "The companies whose models you use.", "None of them is needed for a model on this PC. Claude, Codex, Gemini and Devin work with the plan you have with them; a paid service works with a key of yours, and you pay it for what you use.");
        self.subs_section(ui);
        self.svc_section(ui);
        self.new_from_makers(ui);
    }
    fn set_chats(&mut self, ui: &mut Ui) {
        ui.add_space(GAP);
        intro(ui, "What holds for every chat.", "A single chat can have its own limit and its own subagents: in its context panel and behind its model button.");
        let now = self.now();
        if self.set.chats.as_ref().is_none_or(|c| now - c.0 > 1.0 || now < c.0) {
            self.set.chats = Some((now, self.be.chats_prefs()));
        }
        let v = self.set.chats.as_ref().map(|c| c.1.clone()).unwrap_or_default();
        let on = |k: &str| v[k] == json!(true);
        let mut put: Vec<(&'static str, Value)> = vec![];
        heading(ui, "While a model works");
        ui.add_space(TIGHT);
        lines(ui, |ui, l| {
            if l.switch(ui, "chats:aside", "Answer my messages at once", "On: the model answers what you write while it works, and goes on with its work.\nOff: your message waits until the model is done.", true, on("aside")) {
                put.push(("aside", json!(!on("aside"))));
            }
            if l.switch(ui, "chats:suggest", "Suggest my next message", "On: a likely next message stands in grey in the empty box. Tab takes it over. Nothing is ever sent by itself.\nOff: the box stays empty.", true, on("suggest")) {
                put.push(("suggest", json!(!on("suggest"))));
            }
        });
        ui.add_space(GAP);
        heading(ui, "When a chat gets full");
        ui.add_space(TIGHT);
        let (auto, at) = (on("auto"), v["at"].as_u64().unwrap_or(80));
        lines(ui, |ui, l| {
            if l.switch(ui, "chats:auto", "Make room by itself", "On: older messages are summed up, and the model goes on from the summary. You still see all of them.\nOff: a full chat goes on only after you press \"Compact now\" in it.", true, auto) {
                put.push(("auto", json!(!auto)));
            }
            if auto {
                let under = if on("chosen") { format!("As soon as a chat is {}% full.", at) } else { "Shortly before a chat is full, as each model's maker set it. Choose a number to do it earlier.".to_string() };
                l.line(ui, "", "When", &under, 0.0, false, |_| ());
                ui.horizontal_wrapped(|ui| {
                    seg(ui, |ui| {
                        for n in crate::context::LEVELS {
                            let b = seg_btn(ui, on("chosen") && at == n as u64, &format!("{}%", n), None);
                            probe(&format!("chats:at:{}", n), &b);
                            if b.clicked() {
                                put.push(("at", json!(n)));
                            }
                        }
                    });
                });
                ui.add_space(PAD);
            }
        });
        // (not as it came: in sight, like every option that somebody changed)
        let guard = |s: &mut Self, ui: &mut Ui| {
            let was = s.guard_on;
            if lines(ui, |ui, l| l.switch(ui, "chats:guard", "Stop the model when it repeats itself", "On: a model that does the same thing again and again is stopped, and you are told.\nOff: it goes on until you stop it.", true, was)) {
                s.set_guard(!was);
            }
        };
        let up = self.set_up("guard", !self.guard_on);
        if up || self.more(ui, "chats", "stop a model that repeats itself") {
            guard(self, ui);
        }
        for (k, x) in put {
            if let Some(c) = self.set.chats.as_mut() {
                c.1[if k == "at" { "at" } else { k }] = x.clone();
            }
            let yes = x == json!(true);
            match k {
                "aside" => self.op(Op::RoomSet, move |be| be.aside_set(yes)),
                "suggest" => self.op(Op::RoomSet, move |be| be.suggest_set(yes)),
                "auto" => self.op(Op::RoomSet, move |be| be.context_set(yes, at as u32)),
                _ => {
                    let n = x.as_u64().unwrap_or(80) as u32;
                    self.op(Op::RoomSet, move |be| be.context_set(true, n));
                }
            }
        }
    }

    fn set_permissions(&mut self, ui: &mut Ui) {
        ui.add_space(GAP);
        intro(ui, "What models may do without asking you.", "This is what holds for all of Vabrik. A project and a single chat can be stricter or freer: on the project's Permissions page, and with the button in the message box.");
        // ---------------- how much a chat may do alone
        section(ui, "How much may a new chat do alone?", "Holds for every chat that has no mode of its own. A chat that is freer than what you choose here takes this one; a stricter one keeps its own.");
        ui.add_space(TIGHT);
        let plain = self.nocode;
        let now = if plain && self.free_all != Freedom::Plus { Freedom::Alone } else { self.free_all };
        let mut set = None;
        card().inner_margin(pad(TIGHT, TIGHT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = HAIR;
            for (f, name, under) in FREE.into_iter().filter(|x| !plain || x.0 == Freedom::Plus).chain(plain.then_some(ITSELF)) {
                let first = f == Freedom::Plus && now != f;
                let (name, under) = if first && self.set.sure.armed(ui, "auto+") { super::pickui::SURE } else { (name, under) };
                let r = free_row(ui, name, under, now == f);
                probe(&format!("setfree:{}", f.word()), &r);
                if r.clicked() {
                    if !first || self.set.sure.press(ui, "auto+") {
                        set = Some(f);
                    }
                }
            }
        });
        if let Some(f) = set {
            self.set.sure.off();
            if f != now {
                self.set_free_all(f);
            }
        }
        ui.add_space(WIDE);
        // ---------------- what they may reach
        if std::mem::take(&mut self.screen.due) {
            self.op(Op::Screen, |be| Ok(be.screen_view()));
        }
        let p = self.screen.page.clone().unwrap_or_default();
        if !self.screen.error.is_empty() {
            let e = self.screen.error.clone();
            notice(ui, "error", None, &e, &[]);
            ui.add_space(GAP);
        }
        let (web, on, can) = (p["web"] == json!(true), p["on"] == json!(true), p["can"] == json!(true));
        section(ui, "What may models use?", "In a chat you can ask for it, such as \"make a PDF of this letter in Word\". It asks you first, as the mode of the chat says.");
        ui.add_space(TIGHT);
        lines(ui, |ui, l| {
            if l.switch(ui, "pcuse:web", "Websites", "On: models can open websites, read them, press and write there, in a browser window of their own.\nOff: no model can.", p.is_object(), web) {
                self.op(Op::Screen, move |be| be.web_set(!web).map(|_| json!({})));
            }
            if can && l.switch(ui, "pcuse:on", "Programs on this PC", "On: models can open programs, read their windows, press and write in them. What stands in those windows goes to the maker of the chat's model.\nOff: no model can.", true, on) {
                self.op(Op::Screen, move |be| be.screen_set(!on).map(|_| json!({})));
            }
            if l.go(ui, "pcuse:more", "When it asks, and how to stop it", if can { "Also saved sign-ins for programs, and what stays closed to it." } else { "Also what stays closed to it." }, "") {
                self.screen_open();
            }
        });
        // ---------------- the rest
        let v = match self.pj.policies.get("").cloned() {
            Some(Some(Ok(v))) => v,
            Some(Some(Err(e))) => {
                notice(ui, "error", None, &e, &[]);
                return;
            }
            Some(None) => return,
            None => {
                self.load_policies("");
                return;
            }
        };
        // (one that the owner changed stands in sight)
        let came = crate::policies::defaults();
        let (mut top, mut rest) = (vec!["localWeb"], vec![]);
        for it in v["list"].as_array().into_iter().flatten() {
            let k = str_of(it, "key");
            let Some(k) = crate::policies::KEYS.iter().find(|x| **x == k && **x != "localWeb") else { continue };
            if self.set_up(k, it["value"] != came[k]) { top.push(*k) } else { rest.push(*k) }
        }
        ui.add_space(GAP);
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.policy_rows(ui, "", &v, &top)
        })
        .response;
        probe("policies:app", &r);
        if !rest.is_empty() && self.more(ui, "permissions", "tools, web for companies' models, offline library, declined tasks") {
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.policy_rows(ui, "", &v, &rest)
            })
            .response;
            probe("policies:app:more", &r);
        }
    }

    fn set_addons(&mut self, ui: &mut Ui) {
        ui.add_space(GAP);
        intro(ui, "What you can add to Vabrik.", "None of it is needed. Each is off, or not there, until you add it.");
        let mut go = "";
        let mut line = |l: &mut Lines, ui: &mut Ui, key: &'static str, name: &str, under: &str| {
            if l.go(ui, key, name, under, "") {
                go = key;
            }
        };
        lines(ui, |ui, l| {
            line(l, ui, "connectbtn", "Connectors", "Services such as GitHub, Notion or Jira. Every model can use them then, and asks before it changes something.");
            line(l, ui, "skillsbtn", "Skills", "Instructions you saved once, such as how you write a letter. Models find them by themselves.");
        });
        if self.more(ui, "addons", if cfg!(windows) { "plugins, hooks, game kit" } else { "plugins, hooks" }) {
            lines(ui, |ui, l| {
                line(l, ui, "plugbtn", "Plugins", "Skills, commands and hooks that somebody put together, also those made for Claude Code.");
                line(l, ui, "hooksbtn", "Hooks", "Your own commands that run by themselves, such as your tests after each answer.");
            });
            self.kit_part(ui);
        }
        match go {
            "connectbtn" => self.connect_open(),
            "skillsbtn" => self.notes_open(2),
            "plugbtn" => self.plug_open(),
            "hooksbtn" => self.hooks_open(),
            _ => {}
        }
    }
}
