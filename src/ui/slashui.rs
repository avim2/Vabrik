// The / commands in the window: the list over the message box while a command is typed, and what each one opens.
// The list itself, the words some of them send, and what needs no window: src\commands.rs.
use super::pickui::{Fly, FREE};
use super::projui::Tab;
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::commands::{self, Go};
use crate::util::str_of;
use eframe::egui::{self, pos2, vec2, Align2, Key, Modifiers, Order, Rect, Sense};
use serde_json::{json, Value};

#[derive(Default)]
pub struct SlashUi {
    /// the commands of this place (chat or project), and which place that is
    list: Vec<Value>,
    of: Option<String>,
    at: usize,
    moved: bool,
    /// the words the list was closed for with Esc
    away: String,
    /// the words the rows belong to
    was: String,
    /// what fits behind an @ or a $: what was asked for, what was answered, and the answer (shorts.rs)
    asked: String,
    got: String,
    names: Vec<Value>,
    /// the list of all shortcuts is open
    pub(super) keys: bool,
    /// the list over the box was in the last picture
    shown: bool,
}
#[derive(Clone, PartialEq, Debug)]
struct Row {
    name: String,
    args: String,
    what: String,
    from: String,
    /// what stands in the box when it is taken
    text: String,
    /// ... and it runs at once
    runs: bool,
    /// the part of the message whose place it takes (a name after a sign); None: all of it
    at: Option<(usize, usize)>,
}
/// how well a command fits the letters after the /; None: not at all
fn fits(q: &str, c: &Value) -> Option<i32> {
    let name = str_of(c, "name");
    let also = || c["also"].as_array().into_iter().flatten().filter_map(Value::as_str);
    if q.is_empty() {
        return Some(0);
    }
    if name == q || also().any(|a| a == q) {
        return Some(1000);
    }
    if name.starts_with(q) {
        return Some(500 - name.len() as i32);
    }
    if also().any(|a| a.starts_with(q)) || name.split([':', '-', '_']).any(|w| w.starts_with(q)) {
        return Some(300);
    }
    (q.len() > 2 && str_of(c, "what").to_lowercase().split(|x: char| !x.is_alphanumeric()).any(|w| w.starts_with(q))).then_some(100)
}
fn rows_for(q: &str, list: &[Value], chat: bool, project: bool) -> Vec<Row> {
    const PROJECT: [&str; 7] = ["project", "board", "team", "memory", "rules", "diff", "timeline"];
    let mut v: Vec<(i32, usize, Row)> = list
        .iter()
        .enumerate()
        .filter(|(_, c)| (chat || c["chat"] != json!(true)) && (project || !PROJECT.contains(&str_of(c, "name"))))
        .filter_map(|(i, c)| {
            let (n, args) = (str_of(c, "name"), str_of(c, "args"));
            let needs = args.starts_with('<');
            let row = Row { name: format!("/{}", n), args: args.into(), what: str_of(c, "what").into(), from: str_of(c, "from").into(), text: format!("/{}{}", n, if needs { " " } else { "" }), runs: !needs, at: None };
            fits(q, c).map(|s| (s, i, row))
        })
        .collect();
    v.sort_by_key(|x| (-x.0, x.1));
    v.into_iter().map(|x| x.2).collect()
}

impl App {
    fn slash_place(&self) -> (Option<String>, Option<String>) {
        (self.cur_session(), self.aim())
    }
    /// the name that is being written behind a sign: its place in the message, the sign, and the name so far
    fn slash_named(&self) -> Option<(usize, usize, char, String)> {
        let at = egui::TextEdit::load_state(&self.ctx, egui::Id::new("msg-box"))?.cursor.char_range()?.primary.index;
        let b = self.msg.char_indices().nth(usize::from(at)).map_or(self.msg.len(), |x| x.0);
        // (in a command of the terminal a $ is the command's own)
        let own = self.msg.trim_start().starts_with('!');
        ['@', '$'].into_iter().filter(|s| *s == '@' || !own).find_map(|s| crate::atnames::word_at(&self.msg, b, s).map(|(a, w)| (a, b, s, w.to_string())))
    }
    /// ... and what fits there: files, folders and chats, or skills
    fn name_rows(&mut self) -> Vec<Row> {
        let Some((a, b, sign, q)) = self.slash_named().filter(|_| self.msg.trim_start() != self.slash.away && self.cur_sub().is_none() && !self.cur_research()) else { return vec![] };
        let (sid, pid) = self.slash_place();
        let folder = Some(self.folder.trim().to_string()).filter(|f| !f.is_empty()).unwrap_or_else(|| self.workspace.clone());
        let key = format!("{:?} {:?} {} {}{}", sid, pid, folder, sign, q);
        if self.slash.asked != key {
            self.slash.asked = key.clone();
            self.op(Op::Names { key }, move |be| Ok(json!(be.short_names(sid.as_deref(), pid.as_deref(), Some(std::path::Path::new(&folder)), sign, &q, false))));
        }
        self.slash.names.iter().map(|r| Row { name: str_of(r, "t").into(), args: String::new(), what: str_of(r, "say").into(), from: String::new(), text: format!("{}{}", str_of(r, "put"), if r["more"] == json!(true) { "" } else { " " }), runs: false, at: Some((a, b)) }).collect()
    }
    pub(super) fn on_names(&mut self, key: String, r: Result<Value, String>) {
        if self.slash.asked == key {
            self.slash.names = r.ok().and_then(|mut v| v.as_array_mut().map(std::mem::take)).unwrap_or_default();
            self.slash.got = key;
            self.slash.at = 0;
        }
    }
    /// what the list shows for the words in the box
    fn slash_rows(&mut self) -> Vec<Row> {
        let t = self.msg.trim_start().to_string();
        if !t.starts_with('/') {
            return self.name_rows();
        }
        if t.contains('\n') || t == self.slash.away || self.cur_sub().is_some() || self.cur_research() {
            return vec![];
        }
        let (sid, pid) = self.slash_place();
        let place = format!("{:?} {:?}", sid, pid);
        if self.slash.of.as_deref() != Some(&place) {
            self.slash.of = Some(place);
            self.op(Op::Slashes, move |be| Ok(be.commands(sid.as_deref(), pid.as_deref())));
        }
        let project = self.aim().is_some() || self.cur_row().is_some_and(|r| r["project"].is_string());
        let Some((name, rest)) = t[1..].split_once(' ') else {
            return rows_for(&t[1..].to_lowercase(), &self.slash.list, self.cur_session().is_some(), project);
        };
        // the choices of those that have a few
        let q = rest.trim().to_lowercase();
        let pick = |cmd: &str, name: &str, what: &str, on: bool| Row { name: name.into(), args: String::new(), what: what.into(), from: if on { "now".into() } else { String::new() }, text: format!("/{} {}", cmd, name), runs: true, at: None };
        match commands::known(&name.to_lowercase()).map(|c| c.name) {
            Some("model") => {
                let now = self.chosen();
                let l = crate::ladder::with(&self.pick.cat);
                l.iter()
                    .filter(|r| q.split_whitespace().all(|w| format!("{} {} {}", str_of(r, "label"), str_of(r, "id"), str_of(r, "group")).to_lowercase().contains(w)))
                    .filter(|r| r["ready"] == json!(true))
                    .map(|r| pick("model", str_of(r, "label"), str_of(r, "group"), now.id == str_of(r, "id") && now.provider == str_of(r, "provider")))
                    .collect()
            }
            Some("effort") => {
                let (l, now) = self.levels();
                l.iter().filter(|x| x.starts_with(&q)).map(|x| pick("effort", x, "", *x == now)).collect()
            }
            Some("permissions") => {
                let (now, plain) = (self.chosen().free, self.free_plain());
                FREE.into_iter().filter(|x| !plain || x.0 == super::Freedom::Plus).chain(plain.then_some(super::pickui::ITSELF)).filter(|f| f.1.to_lowercase().starts_with(&q)).map(|f| pick("permissions", &f.1.to_lowercase(), f.2, f.0 == now)).collect()
            }
            _ => vec![],
        }
    }

    pub(super) fn on_slashes(&mut self, r: Result<Value, String>) {
        self.slash.list = r.ok().and_then(|mut v| v["list"].take().as_array().cloned()).unwrap_or_default();
    }
    /// all shortcuts, in one list
    pub(super) fn keys_card(&mut self, ctx: &egui::Context) {
        if !self.slash.keys {
            return;
        }
        let r = egui::Modal::new(egui::Id::new("keys-card")).backdrop_color(dim(150)).frame(super::dialog_frame()).show(ctx, |ui| {
            let room = ui.ctx().content_rect();
            ui.set_width(560.0_f32.min(room.width() - 80.0));
            ui.spacing_mut().item_spacing.y = GAP;
            // (the first column is as wide as its longest key: none is cut)
            let w = crate::shorts::KEYS.iter().filter(|k| k.2.contains('w')).map(|k| ui.painter().layout_no_wrap(k.0.into(), bold(13.0), TEXT()).size().x).fold(0.0, f32::max).ceil() + HAIR;
            ui.label(egui::RichText::new("Shortcuts").font(display(17.0)).color(TEXT()));
            egui::ScrollArea::vertical().id_salt("keys-scroll").max_height((room.height() - 160.0).max(80.0)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = TIGHT;
                for (k, t, _) in crate::shorts::KEYS.iter().filter(|k| k.2.contains('w')) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = PAD;
                        let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
                        let g = one_line(ui.painter(), k, bold(13.0), TEXT(), w);
                        ui.painter().galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g, TEXT());
                        ui.add(egui::Label::new(egui::RichText::new(*t).font(sans(13.5)).color(MUTED())).wrap());
                    });
                }
            });
            let b = button(ui, true, "Close");
            probe("keys:close", &b);
            b.clicked()
        });
        super::uitest::probe_at("keys", r.response.rect);
        if r.inner || r.should_close() {
            self.slash.keys = false;
            self.focus_msg = true;
        }
    }
    /// keys of the box that are no letters: ? in an empty one, Up in an empty one, and Shift+Tab
    pub(super) fn short_keys(&mut self, ui: &mut egui::Ui, on: bool) {
        if !on {
            return;
        }
        let empty = self.msg.is_empty() && self.att.chips.is_empty();
        if empty && self.slash.was.is_empty() && ui.input_mut(|i| {
            let n = i.events.len();
            i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t == "?"));
            i.events.len() < n
        }) {
            self.slash.keys = true;
        }
        if empty && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            self.last_again();
        }
        if self.cur_sub().is_none() && !self.cur_research() && ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
            self.next_free();
        }
        if self.plus_asks() {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
                self.plus_yes();
            } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.pick.plus = None;
            }
        }
    }
    /// the list over the box. Its keys are taken before the box sees them; true: what stands in the box now is to be sent
    pub(super) fn slash_keys(&mut self, ui: &mut egui::Ui, on: bool) -> bool {
        if self.slash.was != self.msg {
            self.slash.was = self.msg.clone();
            self.slash.at = 0;
            if !self.msg.trim_start().starts_with('/') {
                // (asked anew at the next / : a project's own may have changed)
                (self.slash.away, self.slash.of) = (String::new(), None);
            }
        }
        if !on {
            return false;
        }
        let rows = self.slash_rows();
        if rows.is_empty() {
            return false;
        }
        self.slash.at = self.slash.at.min(rows.len() - 1);
        let key = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if key(Key::ArrowDown) {
            (self.slash.at, self.slash.moved) = ((self.slash.at + 1) % rows.len(), true);
        }
        if key(Key::ArrowUp) {
            (self.slash.at, self.slash.moved) = ((self.slash.at + rows.len() - 1) % rows.len(), true);
        }
        if key(Key::Escape) {
            self.slash.away = self.msg.trim_start().to_string();
            return false;
        }
        let (tab, enter) = (key(Key::Tab), key(Key::Enter));
        if tab || enter {
            let r = rows[self.slash.at].clone();
            // (typed faster than the list could follow: it is of the letters before)
            if r.at.is_some() && self.slash.got != self.slash.asked {
                return false;
            }
            return self.slash_take(&r, enter);
        }
        false
    }
    /// a row goes into the box; true: and out at once
    fn slash_take(&mut self, r: &Row, run: bool) -> bool {
        let go = run && r.runs;
        let mut end = None;
        self.msg = match r.at.filter(|(a, b)| self.msg.is_char_boundary(*a) && self.msg.is_char_boundary(*b) && a <= b) {
            Some((a, b)) => {
                let head = format!("{}{}", &self.msg[..a], r.text);
                end = Some(head.chars().count());
                format!("{}{}", head, self.msg[b..].trim_start_matches(' '))
            }
            None if go || r.text.ends_with(' ') => r.text.clone(),
            None => format!("{} ", r.text),
        };
        self.slash.was = self.msg.clone();
        self.focus_msg = true;
        self.box_end(end);
        go
    }
    /// the mark in the box stands behind its last letter, or behind this many
    pub(super) fn box_end(&self, at: Option<usize>) {
        let id = egui::Id::new("msg-box");
        if let Some(mut st) = egui::TextEdit::load_state(&self.ctx, id) {
            let end = egui::text::CCursor::new(at.unwrap_or_else(|| self.msg.chars().count()));
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            st.store(&self.ctx, id);
        }
    }
    /// a list, the card of shortcuts or the question about Auto+ is there: Escape closes that
    pub(super) fn slash_own(&self) -> bool {
        self.slash.shown && self.composer_shown() || self.slash.keys || self.pick.plus.is_some()
    }
    /// drawn over the box; a press takes a row. True: send
    pub(super) fn slash_list(&mut self, ctx: &egui::Context, over: Rect, on: bool) -> bool {
        self.slash.shown = false;
        // (a press on the list takes the box's focus away: it stays in sight for that press)
        let id = egui::Id::new("slash-list");
        let inside = ctx.memory(|m| m.area_rect(id)).zip(ctx.pointer_latest_pos()).is_some_and(|(r, p)| r.contains(p));
        if !on && !inside {
            return false;
        }
        let rows = self.slash_rows();
        if rows.is_empty() {
            return false;
        }
        self.slash.shown = true;
        const H: f32 = 32.0;
        let w = over.width().min(620.0);
        let room = (over.top() - ctx.content_rect().top() - 60.0).max(H * 2.0);
        let h = (rows.len() as f32 * H).min(H * 8.5).min(room);
        let mut hit = None;
        let r = egui::Area::new(id).order(Order::Foreground).fade_in(false).pivot(Align2::LEFT_BOTTOM).fixed_pos(pos2(over.left(), over.top() - 6.0)).show(ctx, |ui| {
            super::dialog_frame().inner_margin(pad(TIGHT, TIGHT)).show(ui, |ui| {
                ui.set_width(w - 2.0 * TIGHT);
                ui.spacing_mut().item_spacing.y = 0.0;
                egui::ScrollArea::vertical().id_salt("slash-scroll").max_height(h).min_scrolled_height(h).show(ui, |ui| {
                    for (i, r) in rows.iter().enumerate() {
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::click());
                        probe(&format!("slash:{}", if r.at.is_some() { r.name.as_str() } else { r.text.trim().trim_start_matches('/') }), &resp);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, i == self.slash.at, format!("{} {}", r.name, r.what)));
                        let p = ui.painter();
                        if i == self.slash.at || resp.hovered() {
                            p.rect_filled(rect, SMALL, if i == self.slash.at { SELECTED() } else { BG3() });
                        }
                        if i == self.slash.at && std::mem::take(&mut self.slash.moved) {
                            resp.scroll_to_me(None);
                        }
                        let y = rect.center().y;
                        let name = one_line(p, &r.name, bold(13.5), TEXT(), rect.width() * if r.at.is_some() { 0.75 } else { 0.45 });
                        let mut x = rect.left() + GAP;
                        p.galley(pos2(x, y - name.size().y / 2.0), name.clone(), TEXT());
                        x += name.size().x + 8.0;
                        if !r.args.is_empty() {
                            let g = one_line(p, &r.args.replace(['<', '>', '[', ']'], ""), sans(12.5), MUTED(), (rect.right() - x) * 0.4);
                            p.galley(pos2(x, y - g.size().y / 2.0), g.clone(), MUTED());
                            x += g.size().x + 8.0;
                        }
                        let from = match r.from.as_str() {
                            "yours" => "yours",
                            "project" => "from this project",
                            "now" => "in use",
                            _ => "",
                        };
                        let mut right = rect.right() - GAP;
                        if !from.is_empty() {
                            let g = one_line(p, from, din(12.0), ACCENT(), 140.0);
                            right -= g.size().x;
                            p.galley(pos2(right, y - g.size().y / 2.0), g, ACCENT());
                            right -= 10.0;
                        }
                        let x = x.max(rect.left() + 190.0);
                        let g = one_line(p, &r.what, sans(13.0), MUTED(), right - x);
                        p.galley(pos2(x, y - g.size().y / 2.0), g, MUTED());
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            hit = Some(r.clone());
                        }
                    }
                });
            });
        });
        super::uitest::probe_at("slashes", r.response.rect);
        ctx.input(|i| i.pointer.any_down()).then(|| ctx.request_repaint());
        hit.is_some_and(|r| self.slash_take(&r, true))
    }

    /// what is in the box is no message to the model: said while it is written
    pub(super) fn sign_line(&mut self, ui: &mut egui::Ui) {
        if self.plus_asks() {
            let r = ui.add(egui::Label::new(egui::RichText::new("Auto+ never asks. It may delete, install, send and publish on its own. Enter turns it on, Shift+Tab goes on to Manual.").font(sans(13.0)).color(WARN())).wrap());
            probe("box:plus", &r);
            ui.add_space(HAIR);
            return;
        }
        let t = self.msg.trim_start();
        let run = t.starts_with('!') && t.trim().len() > 1 && !self.cur_research() && self.cur_sub().is_none();
        let say = if run && self.cur_session().is_some() {
            "Runs as a terminal command in this chat's folder. The model sees the result with your next message."
        } else if crate::shorts::to_keep(t).is_some() && self.cur_sub().is_none() {
            "Saved under Settings, About you, for every chat. Not sent as a message."
        } else {
            return;
        };
        let r = muted(ui, say, 13.0);
        probe("box:sign", &r);
        ui.add_space(HAIR);
    }
    /// what is sent begins with a /: true if it is a command, and it runs
    pub(super) fn slash(&mut self) -> bool {
        let text = self.msg.trim().to_string();
        // "# ...": something to remember, and no message
        if crate::shorts::to_keep(&text).is_some() && self.cur_sub().is_none() {
            self.msg.clear();
            let ((sid, pid), t) = (self.slash_place(), text.clone());
            self.op(Op::Slash { text, sid: sid.clone() }, move |be| be.command(sid.as_deref(), pid.as_deref(), &t));
            return true;
        }
        let Some((name, rest)) = commands::read(&text).filter(|_| self.cur_sub().is_none() && !self.cur_research()) else { return false };
        let k = commands::known(&name);
        if k.is_some_and(|k| k.chat && self.cur_session().is_none()) {
            self.slash_say(format!("{} works in a chat. Open one first.", text.split_whitespace().next().unwrap_or("")));
            return true;
        }
        self.msg.clear();
        self.slash.away.clear();
        match k.filter(|k| k.go == Go::There) {
            Some(k) => self.slash_go(k.name, &rest),
            None => {
                let (sid, pid) = self.slash_place();
                let t = text.clone();
                self.op(Op::Slash { text, sid: sid.clone() }, move |be| be.command(sid.as_deref(), pid.as_deref(), &t));
            }
        }
        true
    }
    /// /btw: a question on the side to the model that works in the open chat
    fn side_ask(&mut self, words: &str) {
        let Some(sid) = self.cur_session() else { return };
        let w = words.to_string();
        self.op(Op::Aside, move |be| be.aside(&sid, &w, None));
    }
    pub(super) fn slash_say(&mut self, t: String) {
        let long = 3.0 + t.chars().count() as f64 / 14.0;
        self.toast_good = t.clone();
        self.toast = Some((t, self.now() + long));
    }
    pub(super) fn on_slash(&mut self, text: String, sid: Option<String>, r: Result<Value, String>) {
        // (the owner went on to another chat meanwhile: what goes to a model goes where it was written)
        let here = self.cur_session() == sid;
        match r {
            Err(e) => {
                self.toast = Some((e, self.now() + 8.0));
                self.slash_home(sid, text);
            }
            Ok(v) => {
                let words = v["send"].as_str().map(String::from).or_else(|| (v["plain"] == json!(true)).then(|| text.clone()));
                if let Some(w) = words {
                    match sid {
                        Some(s) => {
                            let files = if here { self.att_out() } else { vec![] };
                            self.send_prompt(s, w, files);
                        }
                        None if here && !self.sending => {
                            let next = std::mem::replace(&mut self.msg, w);
                            if self.send_new() {
                                self.msg = next;
                            } else if !next.trim().is_empty() {
                                self.msg = format!("{}\n\n{}", self.msg.trim_end(), next);
                            }
                        }
                        None => self.slash_home(None, text),
                    }
                    return;
                }
                if let Some(t) = v["copy"].as_str() {
                    self.ctx.copy_text(t.to_string());
                }
                if let Some(id) = v["open"].as_str().filter(|_| v["beside"] == json!(true)) {
                    self.beside_open(Some(id), None);
                } else if let Some(id) = v["open"].as_str() {
                    self.select(id);
                    self.focus_msg = true;
                }
                if let Some(f) = v["file"].as_str().filter(|_| !self.be.cfg.test_mode).map(String::from) {
                    self.op(Op::Nothing, move |_| crate::projects::reveal(std::path::Path::new(&f)).map(|_| Value::Null));
                }
                if let Some(t) = v["say"].as_str() {
                    match self.cur_session().filter(|_| commands::read(&text).is_some_and(|x| commands::known(&x.0).is_some_and(|k| k.name == "usage"))) {
                        Some(s) => {
                            if let Some(c) = self.convs.get_mut(&s) {
                                c.notice("info", None, t.into());
                            }
                        }
                        None => self.slash_say(t.into()),
                    }
                }
                // (a command of the owner's own came or went)
                self.slash.of = None;
            }
        }
    }
    /// a command that did nothing stands in its box again, over what was written there since
    fn slash_home(&mut self, sid: Option<String>, text: String) {
        // (without a chat it came from the start page, a project or a plan: the open one if it is such a place)
        let at = if sid.is_none() && self.cur_session().is_none() { self.cur.clone() } else { sid };
        self.words_home(&at.unwrap_or_default(), text, vec![]);
    }
    fn slash_go(&mut self, name: &str, rest: &str) {
        let pid = self.aim().or_else(|| self.cur_row().and_then(|r| r["project"].as_str().map(String::from)));
        // (a chat in no project has all this beside it)
        if matches!(name, "folder" | "diff" | "pr") && self.place_chat().is_some() {
            // (with a path behind it the chat moves there)
            if name == "folder" && !rest.trim().is_empty() {
                self.place_toggle(Some(true));
                self.place_go(rest.trim().to_string());
                return;
            }
            return self.place_toggle(Some(true));
        }
        let tab = match name {
            "project" => Some(Tab::Home),
            "board" => Some(Tab::Board),
            "team" => Some(Tab::Team),
            "memory" => Some(Tab::Memory),
            "rules" => Some(Tab::Rules),
            "folder" | "diff" | "pr" => Some(Tab::Git),
            "timeline" => Some(Tab::Timeline),
            _ => None,
        };
        if name == "folder" && pid.is_none() && self.new_chat() {
            return self.fly_toggle(super::pickui::Fly::Where);
        }
        if let Some(t) = tab {
            match pid {
                Some(p) => {
                    self.select(&p);
                    self.open_tab(&p, t);
                }
                None => self.slash_say("That belongs to a project, and this chat is in none.".into()),
            }
            return;
        }
        match name {
            "btw" => self.side_ask(rest),
            "compact" if self.busy_here() => self.slash_say("It is at work. Compact this chat when the answer is there.".into()),
            "compact" => self.room_compact(rest),
            "context" if !rest.is_empty() => match self.cur_session() {
                Some(sid) => {
                    let w = rest.to_string();
                    self.room.due = true;
                    self.op(Op::Slash { text: format!("/context {}", rest), sid: Some(sid.clone()) }, move |be| be.context_words(&sid, &w));
                }
                None => self.slash_say("Send a first message, then set how much this chat may hold.".into()),
            },
            "context" => self.room_toggle(Some(true)),
            "rewind" => self.back_choose(),
            "new" => self.start_page(),
            "model" if rest.is_empty() => self.pick.open = Some(Fly::Model),
            "model" => {
                let m = commands::model_like(&crate::ladder::with(&self.pick.cat), rest).cloned();
                match m {
                    Some(m) if m["ready"] == json!(true) => {
                        self.choose(str_of(&m, "provider"), str_of(&m, "id"));
                        self.slash_say(format!("{} answers from now on.", str_of(&m, "label")));
                    }
                    Some(m) => self.slash_say(format!("{} is not ready: {}.", str_of(&m, "label"), str_of(&m, "note"))),
                    None => self.slash_say(format!("No model here is called \"{}\".", rest)),
                }
            }
            "effort" if rest.is_empty() => self.pick.open = Some(Fly::Model),
            "effort" => {
                let l = self.levels().0;
                match l.iter().find(|x| x.starts_with(&rest.to_lowercase())).cloned() {
                    Some(x) => {
                        self.set_think(&x);
                        self.slash_say(format!("Effort: {}.", x));
                    }
                    None if l.is_empty() => self.slash_say("This model has no levels to choose from.".into()),
                    None => self.slash_say(format!("This model knows: {}.", l.join(", "))),
                }
            }
            // (while its owner does not write code there is one mode in place of the first three)
            "permissions" => match commands::freedom_like(rest).map(|f| if self.free_plain() && f < super::Freedom::Plus { super::Freedom::Alone } else { f }) {
                Some(f) => {
                    self.set_free(f);
                    let (_, n, what) = super::pickui::free_words(f);
                    self.slash_say(format!("{}: {}", n, what));
                }
                None => self.pick.open = Some(Fly::Free),
            },
            "plan" => {
                self.msg = rest.to_string();
                let ok = self.chain_ok.as_ref().is_some_and(|c| c["ok"] == json!(true));
                self.plan_first(ok);
            }
            "find" | "search" => {
                self.sr.q = rest.to_string();
                self.sr.session_scope = name == "find";
                (self.sr.focus, self.sr.open, self.sr.auto) = (true, true, false);
                if !rest.is_empty() {
                    self.run_search();
                }
            }
            "delete" => {
                if let Some(r) = self.cur_row().cloned() {
                    self.chat_act(&r, "delete");
                }
            }
            "research" => {
                self.research_open();
                if !rest.is_empty() {
                    self.pj.res.q = rest.to_string();
                    self.research_ask();
                }
            }
            "beside" => {
                if let Err(e) = self.beside_word(rest) {
                    self.toast = Some((e, self.now() + 6.0));
                }
            }
            "models" => self.set_open("models"),
            #[cfg(feature = "voice")]
            "voice" => self.set_open("voice"),
            "look" => self.set_open("look"),
            "phone" => self.nodes_open(),
            "updates" => self.updates_open(),
            "news" => self.news_open(),
            "jobs" => (self.desk.inbox, self.jobs_see) = (true, true),
            "schedule" => self.timed_open(),
            "hooks" => self.hooks_open(),
            "connectors" => self.connect_open(),
            "plugins" => self.plug_open(),
            "weaves" => self.weaves_open(),
            "screen" => self.set_open("permissions"),
            "bring" => self.bring_open(),
            "max" => self.max_open(),
            "tour" => self.tour_map(),
            "login" => self.set_open("accounts"),
            "setup" => self.setup_open(),
            "settings" => {
                self.set_gear();
                self.set.find = rest.to_string();
            }
            "keys" => self.slash.keys = true,
            "notes" => self.notes_open(0),
            "help" => {
                self.msg = "/".into();
                self.focus_msg = true;
            }
            _ => self.slash_say("That is not part of this Vabrik.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_list_puts_the_nearest_name_first() {
        let l: Vec<Value> = commands::ALL.iter().map(|c| json!({"name": c.name, "also": c.also, "args": c.args, "what": c.what, "chat": c.chat})).collect();
        let first = |q: &str| rows_for(q, &l, true, true).first().map(|r| r.name.clone()).unwrap_or_default();
        assert_eq!((first("com"), first("comm"), first("clear"), first("mod"), first("models")), ("/commit".into(), "/commit".into(), "/new".into(), "/model".into(), "/models".into()));
        assert!(rows_for("", &l, true, true).len() == l.len() && rows_for("zzz", &l, true, true).is_empty());
        // without a chat there is nothing to compact, without a project no board
        let none = rows_for("", &l, false, false);
        assert!(none.iter().all(|r| r.name != "/compact" && r.name != "/board") && none.iter().any(|r| r.name == "/new"));
        // one that needs words waits for them
        let r = rows_for("rename", &l, true, true)[0].clone();
        assert!(!r.runs && r.text == "/rename ");
    }
}
