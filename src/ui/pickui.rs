// The small panels over the message box, one open at a time: the pill's (which model answers, how hard it thinks, the two
// switches for while it works), the + (files, plan it first, research, voice) and the quiet word above the box of a new chat
// (just a chat, a project, a folder). A chat has a model, an effort and permissions (freedom.rs) of its own:
// chats.rs keeps them, the phone sets them with the same functions, and `choose`, `set_think` and `set_auto` are the one place
// where the window does.
use super::theme::*;
use super::uitest::probe;
use super::{App, Confirm, Op};
use crate::freedom::Freedom;
use crate::util::{basename, group, str_of};
use eframe::egui::{self, Align, Align2, Color32, Frame, Id, Order, Rect, RichText, Sense, Ui, pos2, vec2};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Fly {
    Model,
    Add,
    Where,
    /// how much the chat may do without asking
    Free,
    /// the line at the foot of the sidebar (sidebar.rs)
    Foot,
}

#[derive(Default)]
pub struct PickUi {
    pub open: Option<Fly>,
    /// Auto+ was pressed once in the open panel
    sure: Twice,
    /// Shift+Tab came to Auto+ in this chat, with this in the box: Enter turns it on
    pub(super) plus: Option<(Option<String>, String)>,
    /// a new chat starts in this project; None: just a chat (in the folder of the folder box, if there is one)
    pub place: Option<String>,
    /// the same as the owner left it: a project's own New chat changes `place` for one chat only
    pub(super) kept: Option<String>,
    /// the next chat runs in the cloud, on that project's repository (cloud.rs); never kept over a restart
    pub(super) away: bool,
    /// the next message is planned first (chain mode) instead of answered
    pub plan: bool,
    /// a line at the head of a panel: why it opened by itself
    why: String,
    loaded: bool,
    /// chats.rs, chat_catalogue: every model a chat can have, in the order of the menu, and the last choice
    pub cat: Value,
    /// how full each subscription is (planui.rs), and when it was last asked for
    pub plans: Value,
    pub(super) plans_at: Option<f64>,
    cat_busy: bool,
    cat_due: bool,
    /// what the owner chose for the chat that is not there yet
    pub next: Next,
    /// the panel of the models is there for the chat's subagents (subagents.rs)
    pub helpers: bool,
    /// a maker's whole list stands open in the panel (models.rs, group)
    pub maker: Option<String>,
    /// the ways to answer are listed in the + panel
    pub styles: bool,
    /// chats.rs, chat_view: what each open chat is set to
    pub views: HashMap<String, Value>,
    /// the owner took a waiting message back: its words go into the box
    pub took: Option<String>,
}
/// only Claude's maker can be asked for this today (cloud.rs)
const CLOUD_WHO: &str = "Claude does the work in the cloud. Choose one of its models, or let the chat run on this PC.";
/// the model and the rest for a chat that has no message yet; None = what it would have anyway
#[derive(Clone, Default)]
pub struct Next {
    /// the project it was chosen for
    at: Option<String>,
    pub model: Option<Value>,
    pub thinking: Option<String>,
    pub free: Option<Freedom>,
    pub helper: Option<Value>,
    /// whose account of Claude's it works with (accountsui.rs)
    pub account: Option<String>,
    /// the tick "Don't remember this chat", and how it answers
    pub off: bool,
    pub style: String,
}
pub enum PickOp {
    Plans,
    Cat,
    View { sid: String },
    Set { sid: String },
    May,
}

/// what answers the next message
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Chosen {
    pub provider: String,
    pub id: String,
    pub label: String,
    pub levels: Vec<String>,
    pub effort: String,
    /// how much it may do without asking, and why it cannot have Auto or Auto+ ("": it can)
    pub free: Freedom,
    pub no_auto: String,
    pub no_plus: String,
}

/// a level's name as the owner reads it (the programs call them xhigh and so on)
pub fn level_word(l: &str) -> String {
    match l {
        "xhigh" => "Extra".into(),
        _ => l.chars().take(1).flat_map(char::to_uppercase).chain(l.chars().skip(1)).collect(),
    }
}
fn texts(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}
fn same(a: &Value, b: &Value) -> bool {
    a["provider"] == b["provider"] && a["id"] == b["id"]
}
/// the level `t` where the model `row` has it, else the one it starts with
fn fit(row: Option<&Value>, t: &str) -> String {
    match row {
        Some(r) if !texts(&r["levels"]).iter().any(|l| l == t) => str_of(r, "def").to_string(),
        _ => t.to_string(),
    }
}
/// the headings in the order they are shown, each with its models
pub fn groups(list: &[Value]) -> Vec<(String, Vec<Value>)> {
    let mut out: Vec<(String, Vec<Value>)> = vec![];
    for m in list {
        match out.iter_mut().find(|x| x.0 == str_of(m, "group")) {
            Some(x) => x.1.push(m.clone()),
            None => out.push((str_of(m, "group").into(), vec![m.clone()])),
        }
    }
    out
}

/// a small panel that rises from its button. True: it should close (a press beside it)
pub fn flyout(ctx: &egui::Context, id: Id, open: bool, anchor: Rect, w: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let t = ease(ctx, id.with("t"), open);
    if t <= 0.0 {
        return false;
    }
    let screen = ctx.content_rect().shrink(10.0);
    let w = w.min(screen.width());
    // on the side that has more room
    let up = anchor.top() - screen.top() > screen.bottom() - anchor.bottom();
    let room = if up { anchor.top() - screen.top() } else { screen.bottom() - anchor.bottom() } - 8.0;
    let x = anchor.left().min(screen.right() - w).max(screen.left());
    let off = 8.0 * (1.0 - t);
    let (pivot, y) = if up { (Align2::LEFT_BOTTOM, anchor.top() - 8.0 + off) } else { (Align2::LEFT_TOP, anchor.bottom() + 8.0 - off) };
    let r = egui::Area::new(id).order(Order::Foreground).fade_in(false).interactable(open).pivot(pivot).fixed_pos(pos2(x, y)).show(ctx, |ui| {
        ui.multiply_opacity(t);
        Frame::new()
            .fill(BG2())
            .stroke(egui::Stroke::new(1.0, MENU_HOVER()))
            .corner_radius(SHEET)
            .inner_margin(pad(GAP, GAP))
            .shadow(egui::epaint::Shadow { offset: [0, 12], blur: 36, spread: 0, color: dim(120) })
            .show(ui, |ui| {
                ui.set_width(w - 22.0);
                ui.set_max_height(room - 22.0);
                ui.spacing_mut().item_spacing.y = HAIR;
                super::uitest::hush(!open);
                add(ui);
                super::uitest::hush(false);
            });
    });
    if open {
        super::uitest::probe_at("fly", r.response.rect);
    }
    let beside = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten()).is_some_and(|p| !r.response.rect.contains(p) && !anchor.contains(p));
    open && beside
}
fn label(ui: &mut Ui, t: &str) {
    ui.add_space(TIGHT);
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        ui.label(RichText::new(t).font(din(12.5)).color(MUTED()));
    });
}
/// one line of a panel: an icon (or none), its name, a quiet line under it, and at the right a note, a check or a switch
pub struct Row<'a> {
    pub icon: Option<char>,
    pub name: &'a str,
    pub under: &'a str,
    pub note: &'a str,
    pub note_col: Color32,
    pub on: bool,
    pub enabled: bool,
}
impl Default for Row<'_> {
    fn default() -> Self {
        Row { icon: None, name: "", under: "", note: "", note_col: MUTED(), on: false, enabled: true }
    }
}
/// where a model's line stands: under its own heading, among the favorites, or in its maker's whole list
#[derive(Clone, Copy, PartialEq)]
enum At {
    Head,
    Fav,
    All,
}
/// its maker has a list of its own behind an arrow; what stands in this PC's or another PC's list does not
fn company(m: &Value) -> bool {
    crate::projects::is_cloud_provider(str_of(m, "provider"))
}
/// the group of a line of the menu: here it goes by its heading ("Claude", or a paid service's own name)
fn maker_of(m: &Value) -> String {
    format!("{}:{}", str_of(m, "provider"), str_of(m, "group"))
}
/// a maker's row that leads to its whole list
fn maker_row(ui: &mut Ui, name: &str, note: &str, col: Color32) -> egui::Response {
    let r = row(ui, Row { name, note, note_col: col, ..Default::default() }, 22.0);
    ui.painter().text(pos2(r.rect.right() - 18.0, r.rect.center().y), Align2::CENTER_CENTER, ic::RIGHT, icons(11.0), MUTED());
    r
}
/// which model Vabrik chose, and why: one quiet line under the message. True: the owner wants another one
pub(super) fn chose_line(ui: &mut Ui, text: &str) -> bool {
    let mut other = false;
    ui.add_space(HAIR);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            quiet(ui, |ui| {
                let b = button(ui, true, "Change");
                probe("chose:change", &b);
                other = b.on_hover_text("Choose the model for this chat yourself").clicked();
            });
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let r = ui.add(egui::Label::new(RichText::new(text).font(sans(12.5)).color(MUTED())).truncate());
                probe("chose:line", &r);
            });
        });
    });
    other
}
/// `keep`: room at the right end that the row leaves free for a button of its own
pub fn row(ui: &mut Ui, r: Row, keep: f32) -> egui::Response {
    let h = if r.under.is_empty() { 36.0 } else { 48.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let t = ui.ctx().animate_bool(resp.id.with("hot"), r.enabled && (resp.hovered() || resp.has_focus()));
    let p = ui.painter();
    p.rect_filled(rect, BOX, alpha(BG3(), t));
    let mut x = rect.left() + 12.0;
    if let Some(c) = r.icon {
        p.text(pos2(x + 8.0, rect.center().y), Align2::CENTER_CENTER, c, icons(15.0), PRE_TEXT());
        x += 30.0;
    }
    let mut edge = rect.right() - 12.0 - keep;
    if r.on {
        p.text(pos2(edge - 6.0, rect.center().y), Align2::CENTER_CENTER, ic::CHECK, icons(12.0), TEXT());
        edge -= 22.0;
    }
    if !r.note.is_empty() {
        let g = one_line(p, r.note, sans(12.5), r.note_col, (rect.width() * 0.45).max(60.0));
        edge -= g.size().x;
        p.galley(pos2(edge, rect.center().y - g.size().y / 2.0), g, r.note_col);
        edge -= 10.0;
    }
    let col = if r.enabled { TEXT() } else { MUTED() };
    let g = one_line(p, r.name, sans(14.0), col, edge - x);
    let y = if r.under.is_empty() { rect.center().y } else { rect.center().y - 9.0 };
    p.galley(pos2(x, y - g.size().y / 2.0), g, col);
    if !r.under.is_empty() {
        let g = one_line(p, r.under, sans(12.0), MUTED(), edge - x);
        p.galley(pos2(x, rect.center().y + 9.0 - g.size().y / 2.0), g, MUTED());
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, r.enabled, r.on, if r.note.is_empty() { r.name.to_string() } else { format!("{}, {}", r.name, r.note) }));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// the four, with their names and what they mean (freedom.rs)
pub(super) const FREE: [(Freedom, &str, &str); 4] = [
    (Freedom::Manual, "Manual", "Asks you before every change and every command."),
    (Freedom::Edits, "Edits", "Edits files in its folder without asking. Asks before commands."),
    (Freedom::Auto, "Auto", crate::os::says("Edits files, runs commands, uses git and downloads in its folder without asking. Asks before it sends or publishes something, deletes work, touches other folders or changes Windows.", "Edits files, runs commands, uses git and downloads in its folder without asking. Asks before it sends or publishes something, deletes work, touches other folders or changes this PC.")),
    (Freedom::Plus, "Auto+", "Never asks. It may delete, install, send and publish on its own."),
];
pub(super) const ITSELF: (Freedom, &str, &str) = (Freedom::Alone, crate::freedom::ITSELF.0, crate::freedom::ITSELF.1);
/// ... where it is not there: a folder that stays on this PC, or one that holds more than one piece of work
const ASKS: &str = "Asks first";
/// a mode with its name and what it means
pub(super) fn free_words(f: Freedom) -> (Freedom, &'static str, &'static str) {
    FREE.iter().find(|x| x.0 == f).copied().unwrap_or(ITSELF)
}
/// Auto+ is pressed twice: after the first press its line says this
/// what is pressed twice before it counts. The second press counts from a moment after the first, so that a double click is one press, and
/// for a few seconds (the phone: settings.rs, TWICE)
#[derive(Default)]
pub struct Twice(Option<(&'static str, f64)>);
impl Twice {
    pub(super) fn armed(&self, ui: &egui::Ui, key: &str) -> bool {
        let now = ui.input(|i| i.time);
        let on = self.0.is_some_and(|(k, t)| k == key && now - t < 8.0);
        if on {
            // (its words go back by themselves)
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
        }
        on
    }
    /// a press on it: does it count?
    pub(super) fn press(&mut self, ui: &egui::Ui, key: &'static str) -> bool {
        let now = ui.input(|i| i.time);
        match self.0 {
            Some((k, t)) if k == key && now - t < 8.0 => now - t > 0.4 && self.0.take().is_some(),
            _ => {
                self.0 = Some((key, now));
                false
            }
        }
    }
    pub(super) fn off(&mut self) {
        self.0 = None;
    }
}
pub(super) const SURE: (&str, &str) = ("Press again for Auto+", "Never asks. It may delete, install, send and publish on its own. The secrets check then only tells you afterwards.");
/// one of a few choices, with a line or two below its name
pub(super) fn free_row(ui: &mut Ui, name: &str, under: &str, on: bool) -> egui::Response {
    let w = ui.available_width();
    let g = ui.painter().layout(under.to_string(), sans(12.5), MUTED(), w - 60.0);
    let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y + 40.0), Sense::click());
    let h = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus());
    let live = ui.is_enabled();
    let p = ui.painter();
    p.rect_filled(r, SMALL, alpha(MENU_HOVER(), if live { h } else { 0.0 }));
    p.text(pos2(r.left() + PAD, r.top() + 19.0), Align2::LEFT_CENTER, name, if on { bold(13.5) } else { sans(13.5) }, if live { TEXT() } else { MUTED() });
    p.galley(pos2(r.left() + PAD, r.top() + 31.0), g, MUTED());
    if on {
        p.text(pos2(r.right() - 18.0, r.center().y), Align2::CENTER_CENTER, ic::CHECK, icons(12.0), ACCENT());
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, live, on, format!("{}: {}", name, under)));
    if live { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}
/// a line of a panel that is a switch: the whole line can be pressed
fn switch_row(ui: &mut Ui, on: bool, name: &str, under: &str) -> egui::Response {
    let resp = row(ui, Row { name, under, ..Default::default() }, 44.0);
    let t = ease(ui.ctx(), resp.id.with("sw"), on);
    let r = Rect::from_center_size(pos2(resp.rect.right() - 30.0, resp.rect.center().y), vec2(36.0, 20.0));
    let p = ui.painter();
    p.rect_filled(r, BOX, MENU_HOVER().lerp_to_gamma(OK(), t));
    p.circle_filled(pos2(egui::lerp(r.left() + 10.0..=r.right() - 10.0, t), r.center().y), 7.0, PRE_TEXT().lerp_to_gamma(INK(), t));
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
    resp
}

/// the model to begin with when the owner has only said whose: Claude's newest Opus (the first in its list is the largest, which
/// uses up a subscription fastest), else the first that can answer
pub(super) fn everyday<'a>(list: &'a [Value], prov: &str) -> Option<&'a Value> {
    // (one that makes pictures is chosen by hand)
    let of = || list.iter().filter(|r| str_of(r, "provider") == prov && r["ready"] == json!(true) && r["draws"] != json!(true));
    of().filter(|r| prov == "claude" && str_of(r, "id").contains("-opus-")).max_by_key(|r| str_of(r, "id")).or(of().next())
}

impl App {
    // ------------------------------------------------------------------ what a choice means today
    /// the project the next message goes to: the open one, or the one a new chat starts in
    pub(super) fn aim(&self) -> Option<String> {
        self.cur_proj().or_else(|| self.pick.place.clone().filter(|p| self.new_chat() && self.proj(p).is_some()))
    }
    /// the project whose repository the next chat works on in the cloud
    pub(super) fn cloud_aim(&self) -> Option<String> {
        self.pick.place.clone().filter(|p| self.pick.away && self.cur.is_none() && self.proj(p).is_some_and(|p| p["away"].is_string()))
    }
    /// nothing is open that a message would go to: it starts a chat
    pub(super) fn new_chat(&self) -> bool {
        self.cur.is_none() || self.cur_is_chain()
    }
    // ------------------------------------------------------------------ what the backend knows (chats.rs)
    /// the list of models as it is now
    pub(super) fn cat_load(&mut self) {
        self.pick.cat_due = self.pick.cat_busy;
        if !std::mem::replace(&mut self.pick.cat_busy, true) {
            self.op(Op::Pick(PickOp::Cat), |be| Ok(be.chat_catalogue()));
        }
    }
    /// what a chat is set to, read again
    pub(super) fn view_load(&mut self, sid: &str) {
        let s = sid.to_string();
        self.op(Op::Pick(PickOp::View { sid: sid.into() }), move |be| be.chat_view(&s));
    }
    pub(super) fn on_pick(&mut self, op: PickOp, r: Result<Value, String>) {
        match (op, r) {
            (PickOp::Cat, r) => {
                self.pick.cat_busy = false;
                if let Ok(v) = r {
                    self.pick.cat = v;
                }
                if self.pick.cat_due {
                    self.cat_load();
                }
            }
            (PickOp::Set { .. } | PickOp::May, Ok(v)) if v["ask"].is_string() => self.let_ask(&v),
            (PickOp::View { sid } | PickOp::Set { sid }, Ok(v)) => {
                self.pick.views.insert(sid, v);
            }
            (PickOp::Plans, Ok(v)) => self.pick.plans = v,
            (PickOp::May, Ok(_)) => {}
            (PickOp::View { .. } | PickOp::Plans, Err(_)) => {}
            // it may not answer there: the panel says why and what is possible
            (PickOp::Set { sid }, Err(e)) => {
                self.view_load(&sid);
                // (the list is about the chat that is open)
                if self.cur_session().as_deref() == Some(sid.as_str()) {
                    self.pick_again(e);
                } else {
                    self.toast = Some((e, self.now() + 8.0));
                }
            }
            (PickOp::May, Err(e)) => {
                self.pick.next.model = None;
                self.pick.next.thinking = None;
                self.pick_again(e);
            }
        }
    }
    /// "Change" beside the model that Vabrik chose
    pub(super) fn models_open(&mut self) {
        self.pick.why.clear();
        self.cat_load();
        self.pick.open = Some(Fly::Model);
    }
    fn pick_again(&mut self, why: String) {
        self.pick.why = why;
        self.pick.open = Some(Fly::Model);
    }
    /// the list of chats changed: was the open one set to something else, by the phone or in its project?
    pub(super) fn view_check(&mut self, old: &[Value]) {
        // (deleted, on the phone or in the other half of the window: its page has nothing more to show, and nobody can answer its cards)
        // (one without a message is in no list once its model has gone to rest, and is still there)
        let is: std::collections::HashSet<&str> = self.sessions.iter().map(|r| str_of(r, "id")).collect();
        let gone: Vec<&Value> = old.iter().filter(|r| !is.contains(str_of(r, "id")) && self.be.row_of(str_of(r, "id")).is_none()).collect();
        for r in gone {
            for s in r["subs"].as_array().into_iter().flatten() {
                self.desk.cards.retain(|c| c.sid != str_of(s, "sid"));
            }
            let wrote = !self.msg.trim().is_empty() || !self.att.chips.is_empty();
            if self.chat_gone(str_of(r, "id")) {
                self.toast = Some((format!("This chat was deleted.{}", if wrote { " What you had written is still in the box." } else { "" }), self.now() + 6.0));
            }
        }
        let Some(sid) = self.cur_session() else { return };
        let of = |l: &[Value]| l.iter().find(|r| r["id"] == json!(sid)).map(|r| (r["model"].clone(), r["thinking"].clone(), r["auto"].clone()));
        if of(old) != of(&self.sessions) {
            self.view_load(&sid);
        }
    }

    // ------------------------------------------------------------------ what is chosen
    pub(super) fn next(&self) -> Option<&Next> {
        Some(&self.pick.next).filter(|n| n.at == self.aim())
    }
    pub(super) fn next_mut(&mut self) -> &mut Next {
        let at = self.aim();
        if self.pick.next.at != at {
            self.pick.next = Next { at, ..Default::default() };
        }
        &mut self.pick.next
    }
    pub(super) fn cat_row(&self, m: &Value) -> Option<&Value> {
        // ("Vabrik chooses" stands apart: it is no model, so no other list has it)
        Some(&self.pick.cat["choose"]).filter(|r| r.is_object() && same(r, m)).or_else(|| self.pick.cat["list"].as_array()?.iter().find(|r| same(r, m)))
    }
    /// what a new chat may do by itself (nocode.rs, freedom_new). The tutorial shows what everybody else sees
    pub(super) fn free_new(&self) -> Freedom {
        if self.nocode && !self.tour_on() { self.free_all.max(Freedom::Alone) } else { self.free_all }
    }
    /// does the owner of this chat not write code? Then one mode takes the place of the first three
    pub(super) fn free_plain(&self) -> bool {
        // (the tutorial shows all of them)
        if self.tour_on() {
            return false;
        }
        match self.cur_session() {
            Some(_) => self.cur_row().map_or(self.nocode, |r| r["nocode"].as_bool().unwrap_or(self.nocode)),
            None => self.nocode,
        }
    }
    /// the model that answers the next message, with its effort: the open chat's, else the one chosen for the new chat, a
    /// project's architect, or the last choice
    pub(super) fn chosen(&self) -> Chosen {
        let (model, levels, effort, free, no_auto, no_plus);
        if let Some(sid) = self.cur_session() {
            let row = self.cur_row().unwrap_or(&Value::Null);
            let v = self.pick.views.get(&sid).unwrap_or(row);
            model = v["model"].clone();
            levels = texts(&v["levels"]);
            effort = str_of(v, "thinking").to_string();
            no_auto = str_of(v, "noAuto").to_string();
            free = Freedom::of(v).map(|f| if f == Freedom::Alone && !no_auto.is_empty() { Freedom::Manual } else { f });
            no_plus = str_of(v, "noPlus").to_string();
        } else {
            let next = self.next();
            let p = self.aim().and_then(|p| self.proj(&p));
            let list = self.pick.cat["list"].as_array().map(|a| a.as_slice()).unwrap_or(&[]);
            let ready = |r: &&Value| r["ready"] == json!(true);
            let last = || {
                let last = self.cat_row(&self.pick.cat["last"]).filter(ready).map(|r| (r.clone(), str_of(&self.pick.cat["last"], "thinking").to_string()));
                last.or_else(|| list.iter().find(|r| r["now"] == json!(true) && r["draws"] != json!(true)).or(list.iter().find(ready).and_then(|r| everyday(list, str_of(r, "provider")))).map(|r| (r.clone(), str_of(r, "def").to_string())))
            };
            let (m, t) = match (next.and_then(|n| n.model.clone()), p) {
                (Some(m), _) => (m, String::new()),
                (None, Some(p)) => (if p["architect"].is_object() { &p["architect"] } else { &p["orchestrator"] }.clone(), str_of(p, "thinking").to_string()),
                _ => last().unwrap_or_default(),
            };
            let row = self.cat_row(&m);
            levels = row.map(|r| texts(&r["levels"])).unwrap_or_default();
            effort = fit(row, next.and_then(|n| n.thinking.as_deref()).unwrap_or(&t));
            // (what its project begins with, where that has a mode of its own)
            free = next.and_then(|n| n.free).or_else(|| p.and_then(|p| Freedom::from_word(str_of(p, "begins")))).map(|f| if self.nocode && !self.tour_on() { f.max(Freedom::Alone) } else { f });
            no_auto = String::new();
            no_plus = String::new();
            model = m;
        }
        let (provider, id) = (str_of(&model, "provider").to_string(), str_of(&model, "id").to_string());
        let label = model["label"].as_str().or_else(|| self.cat_row(&model).and_then(|r| r["label"].as_str())).unwrap_or(&id).to_string();
        let label = if provider == "claude" && self.cur_session().is_none() { label + &self.account_beside() } else { label };
        Chosen { provider, id, label, levels, effort, free: free.unwrap_or(if self.cur_session().is_some() { self.free_all } else { self.free_new() }), no_auto, no_plus }
    }
    /// the next message goes to a model that makes pictures (pictures.rs)
    pub(super) fn draws(&self) -> bool {
        let c = self.chosen();
        c.provider == "local" && self.cat_row(&json!({"provider": c.provider, "id": c.id})).is_some_and(|r| r["draws"] == json!(true))
    }
    /// ... or videos
    pub(super) fn films(&self) -> bool {
        let c = self.chosen();
        self.draws() && self.cat_row(&json!({"provider": c.provider, "id": c.id})).is_some_and(|r| r["films"] == json!(true))
    }
    /// the efforts of the model the next message goes to, and the one in use
    pub(super) fn levels(&self) -> (Vec<String>, String) {
        let c = self.chosen();
        (c.levels, c.effort)
    }
    /// a new chat starts where the owner left the word above the box
    pub(super) fn place_back(&mut self) {
        // (the cloud is chosen for one chat at a time)
        self.pick.away = false;
        self.pick.place = self.pick.kept.clone().filter(|p| self.proj(p).is_some());
    }
    /// a local model is loaded, or on its way
    pub(super) fn model_up(&self) -> bool {
        matches!(str_of(&self.model, "phase"), "starting" | "loading" | "ready")
    }
    /// shown at once; what the backend answers comes after it
    fn view_put(&mut self, sid: &str, f: impl FnOnce(&mut Value)) {
        let row = self.cur_row().map(|r| json!({"model": r["model"], "levels": r["levels"], "thinking": r["thinking"], "auto": r["auto"]}));
        f(self.pick.views.entry(sid.into()).or_insert_with(|| row.unwrap_or(json!({}))));
    }
    /// the owner picks the model that answers from the next message on
    pub(super) fn choose(&mut self, provider: &str, id: &str) {
        let m = json!({"provider": provider, "id": id});
        let row = self.cat_row(&m).cloned();
        let effort = fit(row.as_ref(), &self.chosen().effort);
        match self.cur_session() {
            Some(sid) => {
                self.view_put(&sid, |v| {
                    v["model"] = row.as_ref().map(|r| json!({"provider": provider, "id": id, "label": r["label"]})).unwrap_or(m.clone());
                    v["levels"] = row.as_ref().map(|r| r["levels"].clone()).unwrap_or_default();
                    v["thinking"] = json!(effort);
                });
                // (in a project its maker may have to be let in first)
                match self.sessions.iter().find(|r| r["id"] == json!(sid)).and_then(|r| r["project"].as_str()).filter(|p| *p != crate::chats::PLAIN).map(String::from) {
                    Some(pid) => self.let_do(&pid, super::projui::LetAgain::Chat { sid, model: m }, None),
                    None => self.op(Op::Pick(PickOp::Set { sid: sid.clone() }), move |be| be.chat_set(&sid, Some(&m), None, None)),
                }
            }
            None => {
                let (pid, dir) = (self.aim(), self.folder.trim().to_string());
                let n = self.next_mut();
                n.model = Some(m.clone());
                n.thinking = Some(effort);
                if let Some(p) = pid.clone().filter(|_| !crate::ladder::is(&m)) {
                    let dir = if dir.is_empty() { "Chats".to_string() } else { dir };
                    self.let_do(&p, super::projui::LetAgain::Next { dir, model: m }, None);
                } else {
                self.op(Op::Pick(PickOp::May), move |be| {
                    let dir = crate::util::resolve(&be.cfg.workspace, if dir.is_empty() { "Chats" } else { &dir });
                    // ("Vabrik chooses" may, as long as one of the others may: ladder.rs)
                    if crate::ladder::is(&m) {
                        return be.chosen_for(pid.as_deref(), &dir, crate::ladder::Work::Words).map(|_| Value::Null);
                    }
                    be.may_answer(pid.as_deref(), &dir, &m).map(|_| Value::Null)
                });
                }
            }
        }
        // nothing is loaded on this PC, or it is one for the processor, which pushes nothing away: it begins now, so that the message has less to wait for
        let own = row.as_ref().is_some_and(|r| r["beside"].is_string());
        if provider == "local" && (own || !self.model_up()) && !self.model_busy && row.is_some_and(|r| r["ready"] == json!(true)) {
            self.start_model(id);
        }
    }
    /// the model of the open chat's subagents, or what is chosen for the chat that is not there yet: (provider, id, name)
    pub(super) fn helper(&self) -> Option<(String, String, String)> {
        let m = match self.cur_session() {
            Some(sid) => self.pick.views.get(&sid).map(|v| v["subagents"].clone()),
            None => self.next().and_then(|n| n.helper.clone()),
        }?;
        let name = m["label"].as_str().or_else(|| self.cat_row(&m).and_then(|r| r["label"].as_str())).unwrap_or(str_of(&m, "id")).to_string();
        m["id"].is_string().then(|| (str_of(&m, "provider").to_string(), str_of(&m, "id").to_string(), name))
    }
    /// the owner gives the chat's model subagents, or takes them away
    pub(super) fn set_helper(&mut self, m: Option<Value>) {
        match self.cur_session() {
            Some(sid) => {
                let label = m.as_ref().and_then(|m| self.cat_row(m)).map(|r| r["label"].clone());
                self.view_put(&sid, |v| {
                    v["subagents"] = m.clone().unwrap_or(Value::Null);
                    if let Some(l) = label {
                        v["subagents"]["label"] = l;
                    }
                });
                self.op(Op::Pick(PickOp::Set { sid: sid.clone() }), move |be| be.subagents_set(&sid, m.as_ref(), None));
            }
            None => self.next_mut().helper = m,
        }
    }
    /// the owner picks how hard it thinks
    pub(super) fn set_think(&mut self, l: &str) {
        let lv = l.to_string();
        match self.cur_session() {
            Some(sid) => {
                self.view_put(&sid, |v| v["thinking"] = json!(lv));
                self.op(Op::Pick(PickOp::Set { sid: sid.clone() }), move |be| be.chat_set(&sid, None, Some(&lv), None));
            }
            None => self.next_mut().thinking = Some(lv),
        }
    }
    /// how much this chat may do without asking
    pub(super) fn set_free(&mut self, f: Freedom) {
        match self.cur_session() {
            Some(sid) => {
                self.view_put(&sid, |v| f.put(v));
                self.op(Op::Pick(PickOp::Set { sid: sid.clone() }), move |be| be.chat_set(&sid, None, None, Some(f)));
            }
            None => self.next_mut().free = Some(f),
        }
    }
    /// Shift+Tab: the next one. At Auto+ it stops and asks for Enter, so nobody passes through it on the way to Manual
    /// (it would say yes to the cards that wait)
    pub(super) fn next_free(&mut self) {
        let ch = self.chosen();
        // (there is one mode, and no other to go to)
        if self.free_plain() {
            self.toast_good = "This chat works by itself".into();
            self.toast = Some((self.toast_good.clone(), self.now() + 3.0));
            return;
        }
        let to = match ch.free {
            Freedom::Manual => Freedom::Edits,
            Freedom::Edits if ch.no_auto.is_empty() => Freedom::Auto,
            Freedom::Auto if ch.no_plus.is_empty() && !self.plus_asks() => {
                self.toast = None;
                self.pick.plus = Some((self.cur_session(), self.msg.clone()));
                return;
            }
            _ => Freedom::Manual,
        };
        self.pick.plus = None;
        self.put_free(to);
    }
    /// does the line over the box ask whether Auto+ is meant? Anything else than Enter or Shift+Tab ends that
    pub(super) fn plus_asks(&mut self) -> bool {
        let sid = self.cur_session();
        self.pick.plus = self.pick.plus.take().filter(|p| p.0 == sid && p.1 == self.msg);
        self.pick.plus.is_some()
    }
    pub(super) fn plus_yes(&mut self) {
        if self.plus_asks() && self.chosen().no_plus.is_empty() {
            self.put_free(Freedom::Plus);
        }
        self.pick.plus = None;
    }
    fn put_free(&mut self, to: Freedom) {
        self.set_free(to);
        let say = format!("{}: {}", free_words(to).1, free_words(to).2);
        // (the one that never asks keeps the warning sign)
        if to != Freedom::Plus {
            self.toast_good = say.clone();
        }
        self.toast = Some((say, self.now() + 3.0));
    }
    /// a message with no chat open: the chat is made with what is chosen, and the message goes into it. False: there is no
    /// model to answer; the panel says so, and the message stays in the box
    pub(super) fn send_new(&mut self) -> bool {
        let ch = self.chosen();
        if ch.id.is_empty() {
            self.pick_again("Choose a model first. Your message stays in the box.".into());
            return false;
        }
        if let Some(pid) = self.cloud_aim() {
            return self.send_cloud(&pid, &ch);
        }
        let pid = self.aim();
        let n = self.next().cloned().unwrap_or_default();
        // (a project's chat that was given no model of its own follows its architect)
        let model = n.model.or_else(|| pid.is_none().then(|| json!({"provider": ch.provider, "id": ch.id})));
        let cwd = Some(self.folder.trim().to_string()).filter(|s| !s.is_empty() && pid.is_none());
        self.sending = true;
        let text = std::mem::take(&mut self.msg).trim().to_string();
        let files = self.att_out();
        let plain = self.nocode;
        self.op(Op::NewSession { prompt: Some((text, files)), from: self.cur.clone() }, move |be| {
            let id = be.chat_new(pid.as_deref(), cwd.as_deref(), model.as_ref(), Some(ch.effort.as_str()).filter(|e| !e.is_empty()), n.free.or(Some(ch.free).filter(|_| plain && pid.is_none())))?;
            // (one that may not work there: the chat begins all the same, and says so)
            let said = n.helper.as_ref().and_then(|h| be.subagents_set(&id, Some(h), None).err()).map(|e| format!("No subagents: {}", e));
            // (never with another one than the one chosen: then the message stays in the box)
            if let Some(a) = &n.account {
                be.chat_account(&id, Some(a))?;
            }
            if n.off {
                be.chat_off_record(&id, true);
            }
            if !n.style.is_empty() {
                be.chat_style(&id, &n.style)?;
            }
            let view = be.chat_view(&id).unwrap_or_default();
            Ok(json!({"id": id, "view": view, "said": said}))
        });
        true
    }
    /// the message as a task for the cloud: it stands on the project's page, where its answers come in
    fn send_cloud(&mut self, pid: &str, ch: &Chosen) -> bool {
        if ch.provider != "claude" {
            self.pick_again(CLOUD_WHO.into());
            return false;
        }
        // (what holds for a chat here and not there is said, not dropped in silence)
        let n = self.next().cloned().unwrap_or_default();
        let not = if !self.att.chips.is_empty() {
            Some("Files cannot go along to the cloud yet. Take them off, or let the chat run on this PC.")
        } else if n.off {
            Some("A chat that is not remembered cannot run in the cloud: claude.ai keeps it. Take that off, or let the chat run on this PC.")
        } else if n.helper.is_some() {
            Some("Subagents of your choice do not work in the cloud. Take them off, or let the chat run on this PC.")
        } else if !n.style.is_empty() {
            Some("A writing style does not go along to the cloud yet. Take it off, or let the chat run on this PC.")
        } else {
            None
        };
        if let Some(t) = not {
            self.toast = Some((t.into(), self.now() + 6.0));
            return false;
        }
        let (task, model) = (std::mem::take(&mut self.msg).trim().to_string(), ch.id.clone());
        self.cloud_send(pid, task, model);
        self.cloud_show(pid);
        true
    }
    /// the local model `id` instead of the one that runs
    pub(super) fn swap_model(&mut self, id: &str) {
        self.model_busy = true;
        let id = id.to_string();
        let up = self.model_up();
        self.op(Op::Alert, move |be| {
            if up {
                be.stop_model();
                // its memory is free once its program is gone
                let t0 = std::time::Instant::now();
                while matches!(be.model_view()["phase"].as_str(), Some("starting" | "loading" | "ready" | "stopping")) && t0.elapsed().as_secs() < 20 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            be.start_model(&id)
        });
    }

    // ------------------------------------------------------------------ where a new chat starts, kept over a restart
    fn place_file(&self) -> PathBuf {
        self.be.cfg.state_dir.join("window.json")
    }
    pub(super) fn place_load(&mut self) {
        if std::mem::replace(&mut self.pick.loaded, true) {
            return;
        }
        if let Some(v) = crate::util::read_json(&self.place_file()) {
            self.pick.place = v["place"].as_str().filter(|p| self.proj(p).is_some()).map(String::from);
            self.pick.kept = self.pick.place.clone();
            if let Some(f) = v["folder"].as_str().filter(|f| self.folder.is_empty() && std::path::Path::new(f).is_dir()) {
                self.folder = f.into();
            }
        }
    }
    pub(super) fn place_keep(&self) {
        let _ = crate::util::write_json(&self.place_file(), &json!({"place": self.pick.kept, "folder": self.folder.trim()}));
    }
    pub(super) fn set_place(&mut self, pid: Option<String>) {
        self.pick.place = pid.clone();
        self.pick.kept = pid;
        self.pick.next = Next::default();
        self.pick.away = false;
        self.pick.open = None;
        self.focus_msg = true;
        self.place_keep();
        self.schedule_chain_check();
    }
    /// the quiet word above the box: its icon and what it says
    fn place_word(&self) -> (char, String) {
        if let Some(p) = self.cloud_aim().and_then(|p| self.proj_rc(&p)) {
            return (ic::CLOUD, format!("{}, in the cloud", str_of(&p, "name")));
        }
        if let Some(p) = self.pick.place.as_deref().and_then(|p| self.proj(p)) {
            return (ic::FOLDER, str_of(p, "name").to_string());
        }
        let f = self.folder.trim();
        if f.is_empty() { (ic::CHAT, "Just a chat".into()) } else { (ic::FOLDER, basename(f)) }
    }

    // ------------------------------------------------------------------ the buttons
    /// opens its panel, or closes it
    pub(super) fn fly_toggle(&mut self, f: Fly) {
        self.pick.why.clear();
        if f == Fly::Model {
            self.cat_load();
        }
        self.pick.open = if self.pick.open == Some(f) { None } else { Some(f) };
    }
    pub(super) fn where_word(&mut self, ui: &mut Ui) {
        // an open chat: its folder, and the panel with all that can be done there (placeui.rs)
        let here = if self.new_chat() { None } else { self.place_chat() };
        if !self.new_chat() && here.is_none() {
            return;
        }
        let (c, t) = match self.cur_row().filter(|_| here.is_some()) {
            Some(r) => (ic::FOLDER, basename(str_of(r, "home").trim_end_matches(['/', '\\']))),
            None => self.place_word(),
        };
        let g = one_line(ui.painter(), &t, sans(13.0), MUTED(), if here.is_some() { 150.0 } else { 260.0 });
        let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 46.0, 28.0), Sense::click());
        let open = if here.is_some() { self.folderp.open } else { self.pick.open == Some(Fly::Where) };
        let h = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus() || open);
        let col = MUTED().lerp_to_gamma(TEXT(), h);
        let p = ui.painter();
        p.rect_filled(rect, BOX, alpha(BG3(), h));
        p.text(pos2(rect.left() + 15.0, rect.center().y), Align2::CENTER_CENTER, c, icons(12.5), col);
        p.galley_with_override_text_color(pos2(rect.left() + 27.0, rect.center().y - g.size().y / 2.0), g, col);
        p.text(pos2(rect.right() - 11.0, rect.center().y), Align2::CENTER_CENTER, ic::DOWN, icons(7.5), col);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, format!("This chat's folder: {}", t)));
        probe("where", &resp);
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if here.is_some() { "This chat's folder: git, tests, files, and moving the chat elsewhere" } else { "This chat's folder. Choosing one is optional" });
        if here.is_some() {
            if resp.clicked() {
                self.place_toggle(None);
            }
            return;
        }
        if resp.clicked() {
            self.fly_toggle(Fly::Where);
        }
        self.where_panel(ui.ctx(), rect);
    }
    pub(super) fn add_button(&mut self, ui: &mut Ui) {
        let open = self.pick.open == Some(Fly::Add);
        let b = round_button(ui, true, ic::ADD, None, "Add to this message");
        probe("plus", &b);
        let rect = b.rect;
        let b = if open { b } else { b.on_hover_text("Add files, plan first, research, voice") };
        if b.clicked() {
            self.fly_toggle(Fly::Add);
            super::uitest::log(|| format!("+ was pressed, its panel: {}", self.pick.open.is_some()));
        }
        self.add_panel(ui.ctx(), rect);
    }
    /// the model and how hard it thinks, as one button; `w` = the room there is
    pub(super) fn model_pill(&mut self, ui: &mut Ui, w: f32) {
        let ch = self.chosen();
        let phase = str_of(&self.model, "phase").to_string();
        let loading = ch.provider == "local" && !ch.id.is_empty() && phase != "ready" && self.model["cardId"] == json!(ch.id);
        let name = if ch.id.is_empty() { "Choose a model".to_string() } else { ch.label.clone() };
        let eff = if ch.id.is_empty() {
            String::new()
        } else if loading {
            "loading".into()
        } else if ch.levels.len() > 1 {
            level_word(&ch.effort)
        } else {
            String::new()
        };
        let e = ui.painter().layout_no_wrap(eff.clone(), sans(13.5), MUTED());
        let gap = if eff.is_empty() { 0.0 } else { 7.0 };
        let n = one_line(ui.painter(), &name, bold(13.5), TEXT(), w - e.size().x - gap - 28.0);
        let want = n.size().x + gap + e.size().x + 28.0;
        // a longer name lets the pill grow, it does not jump
        let wide = ui.ctx().animate_value_with_time(ui.id().with("pill-w"), want, pace()).min(w);
        let (rect, resp) = ui.allocate_exact_size(vec2(wide, 36.0), Sense::click());
        let open = self.pick.open == Some(Fly::Model);
        let h = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus() || open);
        let p = ui.painter().with_clip_rect(rect);
        p.rect_filled(rect, rect.height() / 2.0, BG3().lerp_to_gamma(MENU_HOVER(), h));
        p.galley(pos2(rect.left() + 14.0, rect.center().y - n.size().y / 2.0), n.clone(), TEXT());
        p.galley(pos2(rect.left() + 14.0 + n.size().x + gap, rect.center().y - e.size().y / 2.0), e, MUTED());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, format!("Model: {} {}", name, eff)));
        probe("pill", &resp);
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let resp = if open { resp } else { resp.on_hover_text(format!("{}\nChoose the model and how hard it thinks", name)) };
        if resp.clicked() {
            self.fly_toggle(Fly::Model);
        }
        self.model_panel(ui.ctx(), rect, &ch);
    }

    /// how much this chat may do without asking, beside its model
    pub(super) fn free_pill(&mut self, ui: &mut Ui) {
        // (a model that makes pictures does nothing that needs a yes)
        if self.draws() {
            return;
        }
        let ch = self.chosen();
        // (one mode in place of the four: said, and nothing to press)
        if self.free_plain() && ch.free < Freedom::Plus {
            let itself = ch.free == Freedom::Alone;
            let g = ui.painter().layout_no_wrap(if itself { ITSELF.1 } else { ASKS }.into(), sans(13.5), MUTED());
            let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 36.0), Sense::hover());
            ui.painter().galley(pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, MUTED());
            probe("free", &resp);
            resp.on_hover_text(if itself { format!("{}\nYou can change this for every chat in Settings, About you", ITSELF.2) } else { ch.no_auto.clone() });
            // (/permissions still shows what there is to choose)
            self.free_panel(ui.ctx(), rect, &ch);
            return;
        }
        let name = free_words(ch.free).1;
        let g = ui.painter().layout_no_wrap(name.into(), sans(13.5), MUTED());
        let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 42.0, 36.0), Sense::click());
        let open = self.pick.open == Some(Fly::Free);
        let h = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus() || open);
        let col = MUTED().lerp_to_gamma(TEXT(), h);
        let p = ui.painter();
        p.rect_filled(rect, rect.height() / 2.0, alpha(BG3(), h));
        p.galley_with_override_text_color(pos2(rect.left() + 14.0, rect.center().y - g.size().y / 2.0), g, col);
        p.text(pos2(rect.right() - 16.0, rect.center().y), Align2::CENTER_CENTER, ic::DOWN, icons(7.5), col);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, open, format!("Permissions: {}", name)));
        probe("free", &resp);
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let resp = if open { resp } else { resp.on_hover_text(format!("{}\nPermission mode: how much this chat asks before it does something", free_words(ch.free).2)) };
        if resp.clicked() {
            self.fly_toggle(Fly::Free);
        }
        self.free_panel(ui.ctx(), rect, &ch);
    }
    fn free_panel(&mut self, ctx: &egui::Context, anchor: Rect, ch: &Chosen) {
        let open = self.pick.open == Some(Fly::Free);
        let (mut set, mut every) = (None, false);
        let mut sure = std::mem::take(&mut self.pick.sure);
        if !open {
            sure.off();
        }
        let shut = flyout(ctx, Id::new("fly-free"), open, anchor, 392.0, |ui| {
            // (Auto+ with "I don't write code": back to its one mode)
            let plain = self.free_plain();
            for (f, name, under) in FREE.into_iter().filter(|x| !plain || x.0 == Freedom::Plus).chain(plain.then_some(ITSELF)) {
                let no = match f {
                    Freedom::Auto | Freedom::Alone => ch.no_auto.as_str(),
                    Freedom::Plus => ch.no_plus.as_str(),
                    _ => "",
                };
                let first = f == Freedom::Plus && ch.free != f;
                let (name, under) = if !no.is_empty() { (name, no) } else if first && sure.armed(ui, "auto+") { SURE } else { (name, under) };
                let r = ui.add_enabled_ui(no.is_empty(), |ui| free_row(ui, name, under, ch.free == f)).inner;
                probe(&format!("free:{}", f.word()), &r);
                if r.clicked() && no.is_empty() {
                    if !first || sure.press(ui, "auto+") {
                        set = Some(f);
                    }
                }
            }
            // the same answer for every chat (freedom.rs, freedom_everywhere)
            if ch.free != self.free_all {
                ui.add_space(TIGHT);
                ui.horizontal(|ui| {
                    ui.add_space(GAP);
                    let plus = ch.free == Freedom::Plus;
                    let t = format!("{} in every chat", free_words(ch.free).1);
                    let b = button(ui, true, &if plus && sure.armed(ui, "every") { format!("Press again for {}", t) } else { t });
                    probe("freeall", &b);
                    every = b.on_hover_text("A chat with a stricter mode of its own keeps it").clicked() && (!plus || sure.press(ui, "every"));
                });
                ui.add_space(TIGHT);
            }
        });
        if set.is_some() || every {
            sure.off();
        }
        self.pick.sure = sure;
        if every {
            self.set_free_all(ch.free);
        }
        if let Some(f) = set {
            if f != ch.free {
                self.set_free(f);
            }
            self.focus_msg = true;
        }
        if shut || set.is_some() {
            self.pick.open = None;
        }
    }

    // ------------------------------------------------------------------ the pill's panel
    fn model_panel(&mut self, ctx: &egui::Context, anchor: Rect, ch: &Chosen) {
        let open = self.pick.open == Some(Fly::Model);
        let id = Id::new("fly-model");
        let first = open && ctx.data(|d| d.get_temp::<bool>(id.with("was"))) != Some(true);
        ctx.data_mut(|d| d.insert_temp(id.with("was"), open));
        let shut = flyout(ctx, id, open, anchor, 392.0, |ui| {
            let top = ui.min_rect().top();
            let room = ui.max_rect().height();
            if let Some(m) = self.pick.maker.clone() {
                egui::ScrollArea::vertical().id_salt(("maker", &m)).max_height(room).auto_shrink([false, true]).show(ui, |ui| self.maker_rows(ui, ch, &m, first));
                return;
            }
            if self.pick.helpers {
                egui::ScrollArea::vertical().id_salt("helpers").max_height(room).auto_shrink([false, true]).show(ui, |ui| self.helper_rows(ui));
                return;
            }
            self.why_line(ui);
            if ch.levels.len() > 1 {
                self.effort_seg(ui, ch);
            }
            let left = room - (ui.cursor().top() - top);
            // the switch stands still under the list, unless the window is too low for both
            let foot = if left > 370.0 { 128.0 } else { 0.0 };
            egui::ScrollArea::vertical().id_salt("models").max_height((left - foot).max(100.0)).auto_shrink([false, true]).show(ui, |ui| {
                self.model_rows(ui, ch, first);
                if foot == 0.0 {
                    self.while_it_works(ui);
                }
            });
            if foot > 0.0 {
                self.while_it_works(ui);
            }
        });
        if shut {
            self.pick.open = None;
        }
        if !open {
            self.pick.helpers = false;
            self.pick.maker = None;
        }
    }
    /// who the chat's model hands pieces of work to: nobody, or any model that can answer here
    fn helper_rows(&mut self, ui: &mut Ui) {
        let r = row(ui, Row { icon: Some(ic::LEFT), name: "Subagents", ..Default::default() }, 0.0);
        probe("helper:back", &r);
        if r.on_hover_text("Back to the models").clicked() {
            self.pick.helpers = false;
        }
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            let t = "Subagents: this chat's model can give them parts of its work. Each one works on its part alone and reports back.";
            ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(MUTED())).wrap());
        });
        ui.add_space(TIGHT);
        let now = self.helper();
        let mut put = None;
        let r = row(ui, Row { name: "None", on: now.is_none(), ..Default::default() }, 0.0);
        probe("helper:none", &r);
        if r.clicked() {
            put = Some(None);
        }
        let all: Vec<Value> = self.pick.cat["list"].as_array().into_iter().flatten().filter(|m| m["ready"] == json!(true) && m["draws"] != json!(true) && m["provider"] != json!("node")).cloned().collect();
        let has = |m: &Value| now.as_ref().is_some_and(|n| n.0 == str_of(m, "provider") && n.1 == str_of(m, "id"));
        let mut line = |ui: &mut Ui, m: &Value, note: &str| {
            let (p, id) = (str_of(m, "provider"), str_of(m, "id"));
            let r = row(ui, Row { name: str_of(m, "label"), note, on: has(m), ..Default::default() }, 0.0);
            probe(&format!("helper:{}/{}", p, id), &r);
            if r.clicked() {
                put = Some(Some(json!({"provider": p, "id": id})));
            }
        };
        let fav: Vec<&Value> = all.iter().filter(|m| company(m) && (m["fav"] != json!(false) || has(m))).collect();
        if !fav.is_empty() {
            label(ui, "Favorites");
            fav.iter().for_each(|m| line(ui, m, str_of(m, "group")));
        }
        for (name, models) in &groups(&all) {
            if company(&models[0]) {
                ui.add_space(TIGHT);
                let r = maker_row(ui, name, "", MUTED());
                let k = maker_of(&models[0]);
                probe(&format!("maker:{}", k), &r);
                if r.on_hover_text(format!("Every {} model, newest first", name)).clicked() {
                    self.pick.maker = Some(k);
                }
                continue;
            }
            label(ui, name);
            models.iter().for_each(|m| line(ui, m, ""));
        }
        if let Some(m) = put {
            self.set_helper(m);
            self.pick.helpers = false;
        }
    }
    /// every model of one maker, newest first; the star beside each makes it a favorite. It stands in the panel of the models and in
    /// that of the subagents
    fn maker_rows(&mut self, ui: &mut Ui, ch: &Chosen, key: &str, first: bool) {
        let team = self.aim().is_some() || self.cur_row().is_some_and(|r| r["projectName"].is_string());
        let mut l: Vec<Value> = self.pick.cat["list"].as_array().into_iter().flatten().filter(|m| maker_of(m) == key && (!team || m["draws"] != json!(true))).cloned().collect();
        let Some(name) = l.first().map(|m| str_of(m, "group").to_string()) else {
            self.pick.maker = None;
            return;
        };
        crate::accounts::show_as(&mut l, &self.account_now());
        l.sort_by_key(|m| m["nth"].as_u64().unwrap_or(0));
        let r = row(ui, Row { icon: Some(ic::LEFT), name: &name, ..Default::default() }, 0.0);
        probe("maker:back", &r);
        if r.on_hover_text("Back").clicked() {
            self.pick.maker = None;
        }
        ui.horizontal(|ui| {
            ui.add_space(PAD);
            let t = if crate::plans::MAKERS.contains(&str_of(&l[0], "provider")) {
                format!("Every model {} offers you, newest first. The star makes one a favorite: it stands at the top of the menu.", name)
            } else {
                "The star makes a model a favorite: it stands at the top of the menu.".to_string()
            };
            ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(MUTED())).wrap());
        });
        ui.add_space(TIGHT);
        for m in &l {
            self.model_line(ui, m, ch, first, At::All);
        }
    }
    fn why_line(&self, ui: &mut Ui) {
        if !self.pick.why.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(GAP);
                ui.add(egui::Label::new(RichText::new(&self.pick.why).font(sans(13.0)).color(TEXT())).wrap());
            });
            ui.add_space(TIGHT);
        }
    }
    /// the efforts of the chosen model, side by side in one groove
    fn effort_seg(&mut self, ui: &mut Ui, ch: &Chosen) {
        let n = ch.levels.len() as f32;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        ui.painter().rect_filled(rect, BOX, CODE_BG());
        let inner = rect.shrink(3.0);
        let w = inner.width() / n;
        let at = ch.levels.iter().position(|l| *l == ch.effort);
        if let Some(i) = at {
            let x = ui.ctx().animate_value_with_time(ui.id().with("seg-x"), i as f32, pace());
            ui.painter().rect_filled(Rect::from_min_size(pos2(inner.left() + x * w, inner.top()), vec2(w, inner.height())), SMALL, MENU_HOVER());
        }
        for (i, l) in ch.levels.iter().enumerate() {
            let r = Rect::from_min_size(pos2(inner.left() + i as f32 * w, inner.top()), vec2(w, inner.height()));
            let resp = ui.interact(r, ui.id().with(("lv", l)), Sense::click());
            let on = at == Some(i);
            let t = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus() || on);
            let g = one_line(ui.painter(), &level_word(l), if on { bold(13.0) } else { sans(13.0) }, TEXT(), w - 4.0);
            ui.painter().galley_with_override_text_color(r.center() - g.size() / 2.0, g, MUTED().lerp_to_gamma(TEXT(), t));
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, format!("Thinks: {}", level_word(l))));
            probe(&format!("think:{}", l), &resp);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("More thinking is better for hard tasks, but slower").clicked() && !on {
                self.set_think(l);
            }
        }
    }
    fn model_rows(&mut self, ui: &mut Ui, ch: &Chosen, first: bool) {
        self.plans_due();
        if str_of(&self.model, "phase") == "crashed" {
            self.crash_box(ui);
        }
        // a card that cannot be used is not in the catalogue: it is shown with its mistake
        let bad: Vec<Value> = self.cards.iter().filter(|c| c["valid"] != json!(true)).cloned().collect();
        // (in a project none that makes pictures: it answers in chats of its own)
        let team = self.aim().is_some() || self.cur_row().is_some_and(|r| r["projectName"].is_string());
        let mut all: Vec<Value> = self.pick.cat["list"].as_array().into_iter().flatten().filter(|m| !team || m["draws"] != json!(true)).cloned().collect();
        crate::accounts::show_as(&mut all, &self.account_now());
        let list = groups(&all);
        if list.is_empty() {
            muted(ui, if self.pick.cat.is_object() { "No models yet. Sign in to Claude, ChatGPT or Gemini, or get one for this PC." } else { "Loading..." }, 12.5);
            if self.pick.cat.is_object() {
                let job = self.be.updates_job();
                ui.horizontal(|ui| {
                    let b = button(ui, true, "Set up this PC");
                    probe("pick:setup", &b);
                    if b.clicked() {
                        self.pick.open = None;
                        self.setup_open();
                    }
                    if self.be.updates_small()["have"] == json!(false) {
                        let b = button(ui, !job.is_object(), "Get the small model, 1 GB");
                        probe("pick:small", &b);
                        if b.on_hover_text("It runs on the processor of any PC, without an account. Good for short questions").clicked() {
                            self.updates_go(&["small-get"], false, "Downloading the small model".into());
                        }
                    }
                });
                if job.is_object() {
                    let t = Some(str_of(&job, "text")).filter(|t| !t.is_empty()).unwrap_or(str_of(&job, "what"));
                    muted(ui, match job["pct"].as_u64() { Some(p) if !t.contains('%') => format!("{}, {}%", t, p), _ => t.to_string() }, 12.5);
                }
            }
        }
        // whichever fits what is asked (ladder.rs)
        let left = self.pick.cat["choose"].clone();
        if left.is_object() && !self.pick.helpers {
            let r = row(ui, Row { icon: Some(ic::IDEA), name: str_of(&left, "label"), under: str_of(&left, "say"), on: crate::ladder::is(&json!({"provider": ch.provider, "id": ch.id})), ..Default::default() }, 0.0);
            probe("pick:choose", &r);
            if r.on_hover_text("It picks from your favorites: as strong as the work needs, and where your plan has room. The chat says which one and why, and you can change it.").clicked() {
                self.choose(crate::ladder::PROVIDER, crate::ladder::CHOOSE);
                self.pick.open = None;
            }
            ui.add_space(TIGHT);
        }
        // the ones the person uses, of every maker that can answer now, and the one that is chosen
        let fav: Vec<&Value> = all.iter().filter(|m| company(m) && m["ready"] == json!(true) && (m["fav"] != json!(false) || (ch.provider == str_of(m, "provider") && ch.id == str_of(m, "id")))).collect();
        if !fav.is_empty() {
            label(ui, "Favorites");
            for m in fav {
                self.model_line(ui, m, ch, first, At::Fav);
            }
        }
        for (name, models) in &list {
            let prov = str_of(&models[0], "provider");
            if prov == "claude" {
                self.account_line(ui);
            }
            // none of them can answer: one line that says why and leads to where it is put right
            if prov != "local" && models.iter().all(|m| m["ready"] != json!(true)) {
                ui.add_space(TIGHT);
                let node = prov == "node";
                // (signed out, or its program is not here: the press leads to the maker's own sign-in, signin.rs)
                let out = ["claude", "codex", "gemini", "devin"].into_iter().find(|p| *p == prov && matches!(str_of(&models[0], "note"), "signed out" | "not installed"));
                let (word, under, on) = out.map(|p| sign_words(ui.ctx(), p)).unwrap_or((str_of(&models[0], "note").to_string(), String::new(), true));
                let r = row(ui, Row { name, note: &word, note_col: if node || !on { MUTED() } else { ACCENT() }, enabled: on, ..Default::default() }, 0.0);
                probe(&format!("signin:{}", prov), &r);
                let tip = if node { "Models on another PC can only work in a project's team" } else if out.is_some() { sign_tip(&word) } else { "Set it up, and its models can answer here" };
                if r.on_hover_text(tip).clicked() && on {
                    // (what has to be fetched first shows here how far it is)
                    if out.is_none() || word == "Sign in" {
                        self.pick.open = None;
                    }
                    match out {
                        Some(p) => ask_sign_in(ui.ctx(), self.account_sign(p)),
                        None if node => self.nodes_open(),
                        None if prov == "local" => self.setup_open(),
                        None => self.set_open("accounts"),
                    }
                }
                // (whole, in the panel's width: where the program comes from, how far it is, or why it did not come)
                if !under.is_empty() {
                    if let Some(p) = out {
                        Frame::new().inner_margin(pad(PAD, 0.0)).show(ui, |ui| sign_line(ui, p));
                    }
                }
                continue;
            }
            ui.add_space(TIGHT);
            // everything else of a maker is behind its arrow
            if company(&models[0]) {
                let plan = self.plan_note(prov);
                let new = models.iter().filter(|m| m["new"] == json!(true)).count();
                let note = [(new > 0).then(|| format!("{} new", new)), plan.as_ref().map(|p| p.0.clone())].into_iter().flatten().collect::<Vec<_>>().join(", ");
                let r = maker_row(ui, name, &note, if plan.as_ref().is_some_and(|p| p.1) { BAD() } else { MUTED() });
                let k = maker_of(&models[0]);
                probe(&format!("maker:{}", k), &r);
                if plan.is_some() {
                    probe(&format!("plan:{}", prov), &r);
                }
                let tip = [format!("Every {} model, newest first", name)].into_iter().chain(plan.map(|p| p.2)).collect::<Vec<_>>().join("\n");
                if r.on_hover_text(tip).clicked() {
                    self.pick.maker = Some(k);
                }
                continue;
            }
            label(ui, name);
            // a PC whose graphics card is shared with other work: room for these models, or none (mode.rs)
            if prov == "local" && self.be.mode_has() {
                let going = self.model["switching"].as_bool();
                let on = going.unwrap_or(self.model["modeOn"] == json!(true));
                let bad = str_of(&self.model, "switchError").to_string();
                let under = match going {
                    Some(true) => "Making room",
                    Some(false) => "Giving the room back",
                    None if self.mode_look => "Checking what is running",
                    None if !bad.is_empty() => bad.as_str(),
                    None => "Free the graphics card for these models",
                };
                let r = switch_row(ui, on, "Model mode", under);
                probe("mode", &r);
                if r.on_hover_text("On: stops Linux and its containers, so the models get the whole graphics card. Off: starts them again.").clicked() && going.is_none() && !self.mode_look {
                    self.mode_press(!on, None);
                }
            }
            if prov == "local" && crate::maxmode::HERE {
                let r = row(ui, Row { name: "Max mode", under: if self.max.on { "On. Other programs stay off" } else { "Restart the PC with only Vabrik and what it needs" }, ..Default::default() }, 0.0);
                probe("maxrow", &r);
                if r.clicked() {
                    self.pick.open = None;
                    self.max_open();
                    return;
                }
            }
            for m in models {
                self.model_line(ui, m, ch, first, At::Head);
            }
            if models.first().is_some_and(|m| m["provider"] == json!("local")) {
                for c in &bad {
                    let l = str_of(c, "label");
                    row(ui, Row { name: if l.is_empty() { str_of(c, "id") } else { l }, note: "cannot be used", note_col: BAD(), enabled: false, ..Default::default() }, 0.0).on_hover_text(format!("{}.json: {}", str_of(c, "id"), str_of(c, "error")));
                }
                let blocked = str_of(&self.model, "blocked");
                if !blocked.is_empty() && !self.model_up() && models.iter().any(|m| m["ready"] != json!(true)) {
                    ui.horizontal(|ui| {
                        ui.add_space(GAP);
                        ui.add(egui::Label::new(RichText::new(blocked).font(sans(12.5)).color(WARN())).wrap());
                    });
                }
                self.own_row(ui);
            }
        }
        if !list.iter().any(|(_, m)| m[0]["provider"] == json!("local")) {
            self.own_row(ui);
        }
        // (with the makers that are not signed in, where models outside this PC may be chosen at all)
        if list.iter().any(|(_, m)| matches!(str_of(&m[0], "provider"), "claude" | "gemini" | "codex" | "devin")) && self.deepseek_due() {
            ui.add_space(TIGHT);
            let r = row(ui, Row { name: "DeepSeek", note: "Add your key", note_col: ACCENT(), ..Default::default() }, 0.0);
            probe("signin:deepseek", &r);
            if r.on_hover_text("You make the account there and pay them for what you use").clicked() {
                self.pick.open = None;
                self.deepseek_add();
            }
        }
    }
    /// one the owner found (ownui.rs)
    fn own_row(&mut self, ui: &mut Ui) {
        let r = row(ui, Row { icon: Some(ic::ADD), name: "Add a model", ..Default::default() }, 0.0);
        probe("own:open", &r);
        if r.on_hover_text("One you found on Hugging Face, or a file you have").clicked() {
            self.pick.open = None;
            self.own_open();
        }
    }
    /// one model: a press chooses it. A model on this PC can also be stopped here, and shows its readings while it runs
    fn model_line(&mut self, ui: &mut Ui, m: &Value, ch: &Chosen, first: bool, at: At) {
        let (provider, id) = (str_of(m, "provider").to_string(), str_of(m, "id").to_string());
        // (in the subagents' panel it is theirs that is chosen)
        let theirs = self.pick.helpers;
        let on = if theirs { self.helper().is_some_and(|h| h.0 == provider && h.1 == id) } else { ch.provider == provider && ch.id == id };
        let local = provider == "local";
        let runs = local && self.model_up() && self.model["cardId"] == json!(id);
        let phase = str_of(&self.model, "phase").to_string();
        let ready = m["ready"] == json!(true);
        let (note, col) = match str_of(m, "note") {
            // (whose it is, where several makers' stand together)
            "" if at == At::Fav => (str_of(m, "group"), MUTED()),
            "" if at == At::All && m["new"] == json!(true) => ("new", ACCENT()),
            n => (n, if ready { MUTED() } else { ACCENT() }),
        };
        // its speed and memory, for who points at it
        let mut under = str_of(m, "say").to_string();
        if runs && phase == "ready" {
            let gib = |v: &Value| v.as_f64().map(|m| format!("{:.1} GB", m / 1024.0));
            let tps = self.conv().and_then(|c| c.tps).or(self.model["tps"].as_f64()).map(|t| format!("{:.0} tok/s", t));
            let parts: Vec<String> = [tps, gib(&self.model["vramMiB"]).map(|g| format!("{} video", g)), gib(&self.model["ramMiB"]).map(|g| format!("{} memory", g))].into_iter().flatten().collect();
            under = [under, parts.join(", ")].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("\n");
        }
        let name = str_of(m, "label").to_string();
        let keep = if runs { 84.0 } else if local || at == At::All { 26.0 } else { 0.0 };
        let r = row(ui, Row { name: &name, note, note_col: col, on, ..Default::default() }, keep);
        let r = if under.is_empty() { r } else { r.on_hover_text(under) };
        probe(&format!("pick:{}/{}", provider, id), &r);
        if at == At::All {
            let fav = m["fav"] != json!(false);
            let sr = Rect::from_center_size(pos2(r.rect.right() - 18.0, r.rect.center().y), vec2(26.0, 26.0));
            let s = ui.interact(sr, r.id.with("star"), Sense::click());
            star(ui.painter(), sr.center(), 7.5, if fav || s.hovered() || s.has_focus() { ACCENT() } else { IDLE_DOT() }, fav);
            s.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, fav, format!("{}: favorite", name)));
            probe(&format!("star:{}/{}", provider, id), &s);
            if s.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(if fav { "A favorite. Click to take it away" } else { "Make it a favorite" }).clicked() {
                // (at once; the list comes back with it)
                if let Some(x) = self.pick.cat["list"].as_array_mut().into_iter().flatten().find(|x| x["provider"] == m["provider"] && x["id"] == m["id"]) {
                    x["fav"] = json!(!fav);
                }
                let (p, i) = (provider.clone(), id.clone());
                self.op(Op::Alert, move |be| be.favorite(&p, &i, !fav).map(|_| Value::Null));
                return;
            }
        }
        if on && first {
            r.scroll_to_me(Some(Align::Center));
        }
        let card = self.cards.iter().find(|c| local && c["id"] == json!(id)).cloned();
        if runs {
            let b = Rect::from_center_size(pos2(r.rect.right() - 34.0, r.rect.center().y), vec2(52.0, 26.0));
            let b = ui.put(b, egui::Button::new(RichText::new("Stop").font(din(13.0)).color(PRE_TEXT())).fill(Color32::TRANSPARENT).corner_radius(BOX)).on_hover_text("Unload this model to free the graphics card and memory");
            probe(&format!("start:{}", id), &b);
            if b.clicked() && !self.model_busy {
                self.stop_model();
            }
        } else if local {
            probe(&format!("start:{}", id), &r);
        }
        let mut detail = false; // (without a card there is none)
        if let Some(c) = &card {
            let key = str_of(c, "id").to_string();
            detail = self.open_cards.contains(&key);
            let turn;
            {
                let ir = Rect::from_center_size(pos2(r.rect.right() - if runs { 74.0 } else { 18.0 }, r.rect.center().y), vec2(24.0, 24.0));
                let i = ui.interact(ir, r.id.with("info"), Sense::click());
                ui.painter().text(ir.center(), Align2::CENTER_CENTER, ic::INFO, icons(12.5), if i.hovered() || detail { TEXT() } else { IDLE_DOT() });
                i.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, detail, format!("About {}", name)));
                probe(&format!("card:{}", key), &i);
                let tip = [str_of(c, "description"), "Click for its details"].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join("\n");
                turn = i.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked();
            }
            if turn && !self.open_cards.remove(&key) {
                self.open_cards.insert(key);
            }
            if detail {
                Frame::new().inner_margin(pad4(WIDE, GAP, HAIR, GAP)).show(ui, |ui| {
                    super::sidebar::card_details(ui, c);
                    if m["beside"] == json!("up") {
                        let b = button(ui, true, "Stop it");
                        probe(&format!("unload:{}", id), &b);
                        if b.on_hover_text("Unload it to free its memory. The next message loads it again").clicked() {
                            let i = id.clone();
                            self.op(Op::Alert, move |be| be.cpu_stop(&i).map(|_| Value::Null));
                            self.pick.open = None;
                        }
                    } else if m["beside"].is_string() {
                        let b = button(ui, !self.model_busy, "Load it now");
                        probe(&format!("load:{}", id), &b);
                        if b.on_hover_text("Load it now. Otherwise it loads with your first message. Other loaded models stay loaded").clicked() {
                            self.pick.open = None;
                            self.start_model(&id);
                        }
                    }
                    // it is loaded when a message needs it; here it can be made ready before
                    if !runs && ready && m["beside"].is_null() {
                        let b = button(ui, !self.model_busy, "Load it now");
                        probe(&format!("load:{}", id), &b);
                        if b.on_hover_text("Load it now. Otherwise it loads with your first message. The model that is loaded now is unloaded").clicked() {
                            self.pick.open = None;
                            // not in the middle of its work without a question
                            if self.model_up() && self.sessions.iter().any(|r| r["run"]["provider"] == json!("local")) {
                                self.confirm = Some(Confirm::SwapModel { id: id.clone() });
                            } else {
                                self.swap_model(&id);
                            }
                        }
                    }
                });
            }
        }
        if r.clicked() && theirs && ready {
            self.set_helper(Some(json!({"provider": provider, "id": id})));
            (self.pick.helpers, self.pick.maker) = (false, None);
            return;
        }
        if r.clicked() {
            self.pick.open = None;
            self.focus_msg = true;
            if !ready && !local {
                self.set_open("accounts");
            } else if !on || (local && !runs) {
                self.choose(&provider, &id);
            }
        }
    }
    fn while_it_works(&mut self, ui: &mut Ui) {
        label(ui, "While it works");
        // the loop guard, with its readings of the open chat
        let g = self.conv().and_then(|c| c.guard.clone()).filter(|g| g["off"] != json!(true));
        let n = |k: &str| g.as_ref().and_then(|g| g[k].as_f64()).unwrap_or(0.0);
        let budget = if n("budget") > 0.0 { n("budget") } else { 40000.0 };
        let mut tip = "Loop guard: stops a model that repeats itself, and tells it to answer".to_string();
        if n("chars") > 0.0 {
            tip.push_str(&format!("\nIt has thought {} of {} letters", group(n("chars") as u64), group(budget as u64)));
        }
        if g.is_some() {
            tip.push_str(&format!("\nRestarts: {:.1} per 1000 words\nRepeated line x{}, repeated block x{}\nStrikes: {} of 3", n("restartRate"), n("lineReps"), n("verbatimReps"), n("strikes")));
        }
        let r = switch_row(ui, self.guard_on, "Stop the model when it repeats itself", "");
        probe("guardbox", &r);
        if r.on_hover_text(tip).clicked() {
            self.set_guard(!self.guard_on);
        }
        if self.cur_research() {
            return;
        }
        let who = self.helper().map_or("None".to_string(), |h| h.2);
        let r = row(ui, Row { name: "Subagents", note: &who, note_col: MUTED(), ..Default::default() }, 0.0);
        probe("helpers", &r);
        if r.on_hover_text("Subagents: other models that take over parts of the work").clicked() {
            self.pick.helpers = true;
        }
    }

    // ------------------------------------------------------------------ the + panel
    fn add_panel(&mut self, ctx: &egui::Context, anchor: Rect) {
        let open = self.pick.open == Some(Fly::Add);
        let research = self.cur_research();
        let mut done = false;
        let shut = flyout(ctx, Id::new("fly-add"), open, anchor, 330.0, |ui| {
            let room = ui.max_rect().height();
            egui::ScrollArea::vertical().id_salt("add").max_height(room).auto_shrink([false, true]).show(ui, |ui| {
                let r = row(ui, Row { icon: Some(ic::PICTURE), name: "Photos and files", ..Default::default() }, 0.0).on_hover_text("Or drop them on the window, or paste them");
                probe("att:add", &r);
                if r.clicked() {
                    done = true;
                    self.att_pick();
                }
                if !research {
                    let ok = self.chain_ok.as_ref().map(|c| c["ok"] == json!(true)).unwrap_or(false);
                    let r = row(ui, Row { icon: Some(ic::CHECKLIST), name: "Plan it first", under: if ok { "" } else { "This folder is not set up for this yet. Show how" }, on: self.pick.plan, ..Default::default() }, 0.0);
                    probe("chainbtn", &r);
                    let r = if ok { r.on_hover_text(format!("Splits your message into small steps, runs them in a copy of the folder and checks each one. You approve the plan first.{}", self.att_chain())) } else { r };
                    if r.clicked() {
                        done = true;
                        self.plan_first(ok);
                    }
                }
                let r = row(ui, Row { icon: Some(ic::SEARCH), name: "Research", under: "A model searches the web and quotes its sources", ..Default::default() }, 0.0);
                probe("add:research", &r);
                if r.clicked() {
                    done = true;
                    let q = std::mem::take(&mut self.msg);
                    if !q.trim().is_empty() {
                        self.pj.res.q = q;
                    }
                    self.research_open();
                }
                #[cfg(feature = "voice")]
                self.voice_rows(ui, &mut done);
                if !research {
                    self.mind_rows(ui);
                }
            });
        });
        if shut || done {
            self.pick.open = None;
        }
    }

    /// how this chat answers, and whether it is remembered (toolbox/mind.rs)
    fn mind_rows(&mut self, ui: &mut Ui) {
        use crate::toolbox::mind::{style_name, STYLES};
        let sid = self.cur_session();
        let (off, style) = match self.cur_row().filter(|_| sid.is_some()) {
            Some(r) => (r["offRecord"] == json!(true), str_of(r, "style").to_string()),
            None => self.next().map(|n| (n.off, n.style.clone())).unwrap_or_default(),
        };
        let r = row(ui, Row { icon: Some(ic::EDIT), name: "How it answers", under: style_name(&style), ..Default::default() }, 0.0);
        probe("add:style", &r);
        if r.clicked() {
            self.pick.styles = !self.pick.styles;
        }
        if self.pick.styles {
            for s in STYLES {
                let r = row(ui, Row { name: s.0, under: s.1, on: style_name(&style) == s.0, ..Default::default() }, 0.0);
                probe(&format!("add:style:{}", s.0), &r);
                if r.clicked() {
                    self.pick.styles = false;
                    let w = if s.2.is_empty() { String::new() } else { s.0.to_string() };
                    match sid.clone() {
                        Some(id) => self.op(Op::Alert, move |be| be.chat_style(&id, if w.is_empty() { STYLES[0].0 } else { &w }).map(|_| Value::Null)),
                        None => self.next_mut().style = w,
                    }
                }
            }
        }
        // (a chat that is open; a new one follows the Notes page: nocode.rs)
        if let Some(id) = sid.clone() {
            let on = self.cur_row().is_some_and(|r| r["nocode"] == json!(true));
            let r = switch_row(ui, on, "I don't write code", "This chat asks what you want, decides the technical part itself and shows no code");
            probe("add:nocode", &r);
            if r.clicked() {
                self.op(Op::Alert, move |be| {
                    be.nocode_chat(&id, !on);
                    Ok(Value::Null)
                });
            }
        }
        let r = switch_row(ui, off, "Don't remember this chat", "Nothing from this chat is saved to memory, and nothing from memory is used here").on_hover_text("The model does not see your page About you, except for how to answer, and other chats cannot find this one.");
        probe("add:off", &r);
        if r.clicked() {
            match sid {
                Some(id) => self.op(Op::Alert, move |be| {
                    be.chat_off_record(&id, !off);
                    Ok(Value::Null)
                }),
                None => self.next_mut().off = !off,
            }
        }
    }

    // ------------------------------------------------------------------ the panel of the quiet word
    fn where_panel(&mut self, ctx: &egui::Context, anchor: Rect) {
        let open = self.pick.open == Some(Fly::Where);
        let mut set: Option<Option<String>> = None;
        let mut dialog: Option<bool> = None;
        let mut cloud: Option<(String, bool)> = None;
        let shut = flyout(ctx, Id::new("fly-where"), open, anchor, 340.0, |ui| {
            let (top, room) = (ui.min_rect().top(), ui.max_rect().height());
            self.why_line(ui);
            let left = room - (ui.cursor().top() - top);
            egui::ScrollArea::vertical().id_salt("where").max_height(left.max(100.0)).auto_shrink([false, true]).show(ui, |ui| {
                let own = self.folder.trim().to_string();
                let plain = self.pick.place.is_none();
                let r = row(ui, Row { icon: Some(ic::CHAT), name: "Just a chat", on: plain && own.is_empty(), ..Default::default() }, 0.0);
                probe("place:none", &r);
                if r.clicked() {
                    self.folder.clear();
                    set = Some(None);
                }
                for p in self.pj.projects.clone() {
                    let pid = str_of(&p, "id").to_string();
                    let (here, away) = (self.pick.place.as_deref() == Some(&pid), self.cloud_aim().is_some());
                    let r = row(ui, Row { icon: Some(ic::FOLDER), name: str_of(&p, "name"), on: here && !away, ..Default::default() }, 0.0);
                    probe(&format!("place:{}", pid), &r);
                    if r.on_hover_text(str_of(&p, "folder")).clicked() {
                        set = Some(Some(pid.clone()));
                    }
                    if let Some(who) = p["away"].as_str() {
                        let r = row(ui, Row { icon: Some(ic::CLOUD), name: &format!("{}, in the cloud", str_of(&p, "name")), on: here && away, ..Default::default() }, 0.0);
                        probe(&format!("place:cloud:{}", pid), &r);
                        if r.on_hover_text(format!("Claude works on the repository on GitHub, at {}. It has no files or programs of this PC, and goes on while the PC is off", who)).clicked() {
                            cloud = Some((pid, true));
                        }
                    } else if here && p["forcedLocal"] != json!(true) {
                        // (off: this leads to the switch, with its warning)
                        let r = row(ui, Row { icon: Some(ic::CLOUD), name: "Run it in the cloud (off)", ..Default::default() }, 0.0);
                        probe("place:cloudoff", &r);
                        if r.on_hover_text("Opens this project's page, where you can turn it on").clicked() {
                            cloud = Some((pid, false));
                        }
                    }
                }
                let r = row(ui, Row { icon: Some(ic::ADD), name: "New project", ..Default::default() }, 0.0);
                probe("where:new", &r);
                if r.on_hover_text("A folder with an architect and a team of models").clicked() {
                    dialog = Some(false);
                }
                let r = row(ui, Row { icon: Some(ic::CLONE), name: "Clone a repository", ..Default::default() }, 0.0);
                probe("where:clone", &r);
                if r.clicked() {
                    dialog = Some(true);
                }
                label(ui, "A chat in a folder of yours");
                ui.horizontal(|ui| {
                    ui.add_space(GAP);
                    let w = ui.available_width() - 28.0 - browse_room(ui);
                    let r = ui.add(egui::TextEdit::singleline(&mut self.folder).hint_text(if cfg!(windows) { "D:\\folder" } else { "/home/you/folder" }).font(sans(13.0)).margin(pad(GAP, TIGHT)).desired_width(w)).on_hover_text(if own.is_empty() { "Type or paste a folder" } else { &own });
                    probe("folder", &r);
                    if r.changed() {
                        (self.pick.place, self.pick.kept) = (None, None);
                        self.schedule_chain_check();
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        set = Some(None);
                    }
                    let b = button(ui, true, "Browse");
                    probe("folder:browse", &b);
                    if b.on_hover_text("Choose the folder in a window").clicked() {
                        self.folder_pick(false, own.clone());
                    }
                });
                let (older, all) = (Id::new("older-folders"), self.recent.len());
                let few = all > 5 && !ui.data(|d| d.get_temp::<bool>(older)).unwrap_or(false);
                for f in self.recent.clone().iter().take(if few { 5 } else { all }) {
                    let r = row(ui, Row { icon: Some(ic::CLOCK), name: &basename(f), on: plain && own == *f, ..Default::default() }, 0.0);
                    probe(&format!("place:folder:{}", f), &r);
                    if r.on_hover_text(f).clicked() {
                        self.folder = f.clone();
                        set = Some(None);
                    }
                }
                if few {
                    let r = row(ui, Row { icon: Some(ic::MORE), name: &format!("{} older", all - 5), ..Default::default() }, 0.0);
                    probe("place:older", &r);
                    if r.clicked() {
                        ui.data_mut(|d| d.insert_temp(older, true));
                    }
                }
            });
        });
        if let Some(clone) = dialog {
            self.pick.open = None;
            self.open_dialog(clone);
        } else if let Some((pid, on)) = cloud {
            if on {
                self.set_place(Some(pid));
                self.pick.away = true;
                if self.chosen().provider != "claude" {
                    self.pick_again(CLOUD_WHO.into());
                }
            } else {
                self.pick.open = None;
                self.cloud_show(&pid);
            }
        } else if let Some(p) = set {
            self.set_place(p);
        } else if shut {
            self.pick.open = None;
            self.place_keep();
        }
    }
    /// the system's own window for choosing a folder: for the next chat, or for the project that is being made
    pub(super) fn folder_pick(&mut self, project: bool, from: String) {
        if self.no_picker() {
            return;
        }
        let home = self.be.cfg.workspace.clone();
        self.op(Op::Folder { project }, move |_| {
            let from = if from.trim().is_empty() { home } else { from.trim().into() };
            let title = if project { "The project's folder" } else { "The folder of the new chat" };
            Ok(json!(crate::media::pick_folder(super::outside::open_window() as isize, title, &from)))
        });
    }
    /// ... and what was chosen there; nothing when it was closed
    pub(super) fn folder_picked(&mut self, project: bool, r: Result<Value, String>) {
        let moving = self.pj.moving.take().filter(|_| project && self.pj.dlg.is_none());
        let Ok(Value::String(d)) = r else { return };
        if !project {
            self.folder = d;
            self.set_place(None);
        } else if let Some(p) = self.pj.dlg.as_mut() {
            p.folder = d;
        } else if let Some(pid) = moving {
            self.pj.busy.insert(pid.clone());
            self.pj.git.remove(&pid);
            self.op(Op::Proj(super::projui::POp::Saved { pid: pid.clone(), roles: None }), move |be| be.project_update(&pid, &json!({"folder": d})));
        }
    }
    /// above the text of the box: the next message is planned, not answered
    pub(super) fn plan_chip(&mut self, ui: &mut Ui) {
        if !self.pick.plan {
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = HAIR;
            let r = tag(ui, "Plan it first", din(12.5), ACCENT(), alpha(ACCENT(), 0.13), 22.0);
            probe("planchip", &r);
            if icon_button(ui, true, ic::CLOSE, false, "Answer it now, without a plan").clicked() {
                self.pick.plan = false;
            }
        });
    }
}

/// the room that "Browse" needs at the end of a line
pub(super) fn browse_room(ui: &Ui) -> f32 {
    let w = ui.painter().layout_no_wrap("Browse".into(), egui::TextStyle::Button.resolve(ui.style()), TEXT()).size().x;
    w + 2.0 * ui.spacing().button_padding.x + ui.spacing().item_spacing.x + 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn models_stand_under_their_headings_in_the_order_of_the_catalogue() {
        let cat = vec![json!({"id": "o", "group": "Claude"}), json!({"id": "s", "group": "Claude"}), json!({"id": "a", "group": "On this PC"}), json!({"id": "x", "group": "On Den"})];
        let g: Vec<(String, usize)> = groups(&cat).into_iter().map(|x| (x.0, x.1.len())).collect();
        assert_eq!(g, [("Claude".to_string(), 2), ("On this PC".into(), 1), ("On Den".into(), 1)]);
        assert_eq!((level_word("xhigh"), level_word("low")), ("Extra".into(), "Low".into()));
    }
    #[test]
    fn another_model_keeps_the_effort_only_if_it_has_it() {
        let m = json!({"levels": ["low", "high"], "def": "high"});
        assert_eq!(fit(Some(&m), "low"), "low");
        assert_eq!(fit(Some(&m), "max"), "high");
        assert_eq!(fit(None, "max"), "max");
    }
}

#[cfg(test)]
mod everyday_tests {
    use super::*;

    #[test]
    fn a_new_subscription_begins_with_its_everyday_model() {
        let m = |p: &str, id: &str, ready: bool| json!({"provider": p, "id": id, "ready": ready});
        let l = [m("claude", "claude-mythos-5-2", true), m("claude", "claude-opus-5-5", true), m("claude", "claude-opus-5-6", true), m("codex", "gpt-a", false), m("codex", "gpt-b", true)];
        let id = |p: &str| everyday(&l, p).map(|r| str_of(r, "id").to_string());
        assert_eq!(id("claude").as_deref(), Some("claude-opus-5-6"));
        assert_eq!(id("codex").as_deref(), Some("gpt-b"));
        assert_eq!(id("gemini"), None);
        assert_eq!(everyday(&l[..1], "claude").map(|r| str_of(r, "id")), Some("claude-mythos-5-2"));
    }
}
