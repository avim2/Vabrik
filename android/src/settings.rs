// The settings: this PC's, a project's, and the colours. The PC says what stands on a page in a few plain kinds of lines (its
// src/phoneset.rs) and does what is pressed; here they are only drawn. The colours are chosen by their pictures, which this app draws itself.
use super::home::list;
use super::work::change_lines;
use super::*;
use crate::palette::{picture, Look, PALETTES, SKIES, TEXTURES};
use crate::platform::Kind;
use crate::rich;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Button, Color32, CornerRadius, Margin, Rect, RichText, Sense, Stroke, Ui};

/// a page of the PC and the project it is of ("" for none), as one word
pub fn place(page: &str, pid: &str) -> String {
    format!("{}|{}", page, pid)
}
/// what stands at the end of a line
enum End<'a> {
    Word(&'a str),
    Next(&'a str),
    Choice(&'a str),
    Switch(bool),
}
enum Press {
    Do(String, Value),
    Open(String),
    /// the chat of a role's work
    Chat(String),
    Pick(String),
    Words(String),
    Plan(String),
    /// a line is taken away with what it is about: its key, its name
    Drop(String, String),
}
/// what stands right above and right below a line: lines that follow each other are one box in parts
type Near = [bool; 2];
/// a kind of item that is drawn as a line
fn is_line(x: Option<&Value>) -> bool {
    x.is_some_and(|x| matches!(s(x, "k"), "switch" | "pick" | "words" | "go" | "line"))
}
/// one line of a page: its name, what it means below, and what stands at its end. `flat`: it stands in a box already
fn set_row(ui: &mut Ui, t: &str, say: &str, end: End, flat: bool, more: f32, near: Near) -> egui::Response {
    ui.spacing_mut().item_spacing.y = if flat { TIGHT } else if near[1] { HAIR } else { GAP };
    let press = !matches!(end, End::Word(_));
    let edge = if flat { 0.0 } else { STEP };
    let w = ui.available_width() - edge * 2.0;
    let p = ui.painter().clone();
    let (word, tail) = match &end {
        End::Word(e) => (*e, 0.0),
        End::Next(e) | End::Choice(e) => (*e, 24.0),
        End::Switch(_) => ("", 58.0),
    };
    let e = galley(&p, word, sans(14.5), if matches!(end, End::Choice(_)) { ACCENT() } else { MUTED() }, w * 0.5);
    let left = w - tail - more - if word.is_empty() { 0.0 } else { e.size().x + STEP };
    let a = rich::block(&p, t, if press { strong(16.0) } else { sans(15.5) }, TEXT(), left);
    let b = (!say.is_empty()).then(|| rich::block(&p, say, sans(13.5), MUTED(), left));
    let words = a.size().y + b.as_ref().map_or(0.0, |b| b.size().y + HAIR);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), (words + if flat { GAP } else { 26.0 }).max(if flat { 26.0 } else { 52.0 })), if press { Sense::click() } else { Sense::hover() });
    if !flat {
        let (a, b) = (if near[0] { TIGHT } else { BOX } as u8, if near[1] { TIGHT } else { BOX } as u8);
        p.rect_filled(r, CornerRadius { nw: a, ne: a, sw: b, se: b }, if resp.is_pointer_button_down_on() { over(BG2(), TEXT(), 0.07) } else { BG2() });
    }
    let mut y = r.center().y - words / 2.0;
    a.paint(&p, pos2(r.left() + edge, y));
    y += a.size().y + HAIR;
    if let Some(b) = b {
        b.paint(&p, pos2(r.left() + edge, y));
    }
    let right = r.right() - edge;
    match end {
        End::Switch(on) => knob(ui, resp.id, pos2(right - 23.0, r.center().y), on),
        End::Next(_) | End::Choice(_) => icon(&p, Ic::Next, pos2(right - 6.0, r.center().y), 16.0, MUTED()),
        End::Word(_) => {}
    }
    p.galley(pos2(right - tail - more - e.size().x, r.center().y - e.size().y / 2.0), e, TEXT());
    let name = if word.is_empty() { t.to_string() } else { format!("{}, {}", t, word) };
    resp.widget_info(|| match end {
        End::Switch(on) => egui::WidgetInfo::selected(egui::Role::Switch, true, on, &name),
        End::Word(_) => egui::WidgetInfo::labeled(egui::Role::Label, true, &name),
        _ => egui::WidgetInfo::labeled(egui::Role::Button, true, &name),
    });
    resp
}

/// the little pictures of the palettes: worked out beside the app, one after another; until then the smooth colours stand there
type Made = (HashMap<String, egui::TextureHandle>, Vec<(String, usize, &'static str, [usize; 2], f32)>, bool);
#[derive(Default, Clone)]
pub struct Swatches(Arc<Mutex<Made>>);
impl Swatches {
    fn draw(&self, ui: &Ui, r: Rect, pal: usize, tex: &'static str) {
        let k = ui.ctx().pixels_per_point();
        let size = [(r.width() * k).round().max(1.0) as usize, (r.height() * k).round().max(1.0) as usize];
        let key = format!("{pal} {tex} {size:?}");
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        // (the simulator, one pixel to a point, has it at once: its screens are saved as pictures)
        if k <= 1.0 && !m.0.contains_key(&key) {
            m.0.insert(key.clone(), ui.ctx().load_texture(key.clone(), picture(&PALETTES[pal], tex, size, k, None), egui::TextureOptions::LINEAR));
        }
        let id = if let Some(t) = m.0.get(&key) {
            t.id()
        } else {
            let plain = format!("{pal}");
            let id = m.0.entry(plain.clone()).or_insert_with(|| ui.ctx().load_texture(plain, picture(&PALETTES[pal], "", [2, 48], 1.0, None), egui::TextureOptions::LINEAR)).id();
            if !tex.is_empty() && !m.1.iter().any(|j| j.0 == key) {
                m.1.push((key, pal, tex, size, k));
                if !std::mem::replace(&mut m.2, true) {
                    let (all, ctx) = (self.0.clone(), ui.ctx().clone());
                    std::thread::spawn(move || loop {
                        // (it stays in the list until it is there, so that it is not asked for twice)
                        let Some((key, pal, tex, size, k)) = ({
                            let mut m = all.lock().unwrap_or_else(|e| e.into_inner());
                            let j = m.1.first().cloned();
                            m.2 = j.is_some();
                            j
                        }) else {
                            return;
                        };
                        let t = ctx.load_texture(key.clone(), picture(&PALETTES[pal], tex, size, k, None), egui::TextureOptions::LINEAR);
                        let mut m = all.lock().unwrap_or_else(|e| e.into_inner());
                        m.1.retain(|j| j.0 != key);
                        m.0.insert(key, t);
                        ctx.request_repaint();
                    });
                }
            }
            id
        };
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().add(egui::epaint::RectShape::filled(r, CornerRadius::same(SMALL as u8), Color32::WHITE).with_texture(id, uv));
    }
    /// the page is left: the pictures go, and what was still to be made
    pub fn clear(&self) {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        m.0.clear();
        m.1.clear();
    }
}

/// what a button that asks twice says before the second tap
fn again(x: &Value) -> &str {
    let t = s(x, "again");
    if t.is_empty() { "Tap again" } else { t }
}

/// two taps within this time are one double tap, in seconds
pub(super) const TWICE: f64 = 0.5;

impl PhoneApp {
    pub(super) fn set_ask(&mut self, page: &str, pid: &str) {
        self.set_asked = self.now();
        self.net.call(&format!("setp:{}", place(page, pid)), "set_page", json!({"page": page, "pid": pid}));
    }
    fn set_item(&self, at: &str, key: &str) -> Option<Value> {
        let l = list(&self.sets.get(at)?["items"]);
        // (a line of a change is asked about like any other line of a page)
        if key.starts_with("say:") {
            return l.iter().find(|i| s(i, "k") == "diff").and_then(|d| crate::lines::about(d, key));
        }
        l.into_iter().find(|i| s(i, "key") == key)
    }
    fn set_do(&mut self, page: &str, pid: &str, key: &str, v: Value) {
        let at = place(page, pid);
        // it moves under the finger; the PC's answer is what counts
        if let Some(i) = self.sets.get_mut(&at).and_then(|x| x["items"].as_array_mut()).and_then(|l| l.iter_mut().find(|i| s(i, "key") == key)) {
            match s(i, "k") {
                "switch" => i["on"] = v.clone(),
                "pick" | "words" => i["value"] = v.clone(),
                _ => {}
            }
        }
        self.act(&format!("setdo@{}", at), "set_do", json!({"page": page, "pid": pid, "key": key, "value": v}));
    }
    /// the PC did it (or wants a yes first, which on_done asks for): the page as it is now
    pub(super) fn set_done(&mut self, at: &str, v: &Value) {
        if let Some(pid) = v["gone"].as_str() {
            // a whole project went, and every page of it with it
            let of = format!("|{}", pid);
            self.sets.retain(|k, _| !k.ends_with(&of));
            if let Some(l) = self.projects.as_mut().and_then(|p| p["list"].as_array_mut()) {
                l.retain(|x| s(x, "id") != pid);
            }
            self.go_root(Screen::Home);
        } else if v["page"].is_object() {
            self.sets.insert(at.into(), v["page"].clone());
        } else if self.screen == self.set_screen(at) {
            // what the page was about is gone
            self.sets.remove(at);
            self.go_back();
        }
        if let Some(t) = v["say"].as_str() {
            self.toast(t.to_string(), true);
        }
        // back to a chat, with words in its box
        if let Some(sid) = v["sid"].as_str().map(String::from) {
            if let Some(d) = v["draft"].as_str().filter(|d| !d.trim().is_empty()) {
                self.drafts.insert(format!("sid:{}", sid), d.into());
            }
            self.back.retain(|x| !matches!(x, Screen::Set(p, _) if p.starts_with("back:")) && *x != Screen::Session(sid.clone()));
            self.screen = Screen::Home;
            self.go(Screen::Session(sid));
            self.back.pop();
        }
    }
    fn set_screen(&self, at: &str) -> Screen {
        let (a, b) = at.rsplit_once('|').unwrap_or((at, ""));
        Screen::Set(a.into(), b.into())
    }
    /// one button of a page. `x`: its `key` and word `t`; `sure`: it wants a second tap, whose words can be its own (`again`); `main`: the one to press
    /// (true), or one that asks twice and is still nothing to be afraid of (false);
    /// `soft`: red only at the second tap
    fn set_button(&mut self, ui: &mut Ui, x: &Value, small: bool) -> bool {
        let (key, t, sure, main) = (s(x, "key"), s(x, "t"), x["sure"] == json!(true), x["main"].as_bool());
        let now = ui.input(|i| i.time);
        let armed = sure && self.set_sure.as_ref().is_some_and(|(k, at)| k == key && now - at < 4.0);
        let b = if armed {
            let b = again(x);
            if main.is_some() { primary_b(b) } else { danger_b(b) }
        } else if main == Some(true) {
            primary_b(t)
        } else if (sure && !small && main.is_none() && x["soft"] != json!(true)) || x["red"] == json!(true) {
            danger_b(t) // (`main` false: it asks twice, and is still nothing to be afraid of)
        } else {
            Button::new(RichText::new(t).font(strong(15.0)))
        };
        if armed {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        if !fit(ui, true, b).clicked() {
            return false;
        }
        // (the second tap of a double tap is no yes: the button asks in the same place)
        if armed && self.set_sure.as_ref().is_some_and(|(_, at)| now - at < TWICE) {
            return false;
        }
        self.set_sure = (sure && !armed).then(|| (key.to_string(), now));
        !sure || armed
    }
    fn set_items(&mut self, ui: &mut Ui, items: &[Value], flat: bool, out: &mut Option<Press>) {
        let mut i = 0;
        while i < items.len() {
            let x = &items[i];
            let (t, say, key) = (s(x, "t"), s(x, "say"), s(x, "key"));
            let near = [i > 0 && is_line(items.get(i - 1)), is_line(items.get(i + 1))];
            match s(x, "k") {
                "head" => {
                    ui.add_space(GAP);
                    heading(ui, t);
                }
                "note" => {
                    let c = match s(x, "tone") {
                        "warn" => WARN(),
                        "good" => OK(),
                        _ => MUTED(),
                    };
                    ui.add(egui::Label::new(RichText::new(t).font(sans(14.0)).color(c)).wrap());
                }
                "switch" => {
                    let on = x["on"] == json!(true);
                    let busy = s(x, "busy");
                    let r = set_row(ui, t, if busy.is_empty() { say } else { busy }, End::Switch(on), flat, 0.0, near);
                    if r.clicked() && busy.is_empty() {
                        *out = Some(Press::Do(key.into(), json!(!on)));
                    }
                }
                "pick" => {
                    let now = list(&x["options"]).into_iter().find(|o| o["v"] == x["value"]).map(|o| s(&o, "t").to_string()).unwrap_or_default();
                    if set_row(ui, t, say, End::Choice(&now), flat, 0.0, near).clicked() {
                        *out = Some(Press::Pick(key.into()));
                    }
                }
                "words" => {
                    let v = one_line(s(x, "value"), 90);
                    // (a line that is itself what can be changed says it once)
                    let under = if x["row"] == json!(true) { "" } else if v.is_empty() { say } else { v.as_str() };
                    if set_row(ui, t, under, End::Next(""), flat, 0.0, near).clicked() {
                        *out = Some(Press::Words(key.into()));
                    }
                }
                "go" => {
                    let r = set_row(ui, t, say, End::Next(s(x, "end")), flat, 0.0, near);
                    if x["drop"].is_string() && (r.long_touched() || r.secondary_clicked()) {
                        *out = Some(Press::Drop(s(x, "drop").into(), t.into()));
                    } else if r.clicked() {
                        *out = Some(if x["plan"].is_string() { Press::Plan(s(x, "plan").into()) } else if x["sid"].is_string() { Press::Chat(s(x, "sid").into()) } else { Press::Open(s(x, "page").into()) });
                    }
                }
                "line" => {
                    let a = &x["act"];
                    if a.is_object() {
                        // (as wide as its word, at the end of the line)
                        let word = s(a, "t");
                        let bw = galley(ui.painter(), if a["sure"] == json!(true) { again(a) } else { word }, strong(15.0), TEXT(), 200.0).size().x.max(galley(ui.painter(), word, strong(15.0), TEXT(), 200.0).size().x) + EDGE * 2.0;
                        let r = set_row(ui, t, say, End::Word(s(x, "end")), flat, bw + GAP, near).rect;
                        let at = Rect::from_min_max(pos2(r.right() - bw - if flat { 0.0 } else { GAP }, r.center().y - 21.0), pos2(r.right() - if flat { 0.0 } else { GAP }, r.center().y + 21.0));
                        let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(at).layout(egui::Layout::right_to_left(egui::Align::Center)));
                        if self.set_button(&mut inner, a, true) {
                            *out = Some(Press::Do(s(a, "key").into(), Value::Null));
                        }
                    } else {
                        let r = set_row(ui, t, say, End::Word(s(x, "end")), flat, 0.0, near).rect;
                        // how full it is
                        if let Some(n) = x["full"].as_f64() {
                            let edge = if flat { 0.0 } else { STEP };
                            let (at, _) = ui.allocate_exact_size(vec2(ui.available_width(), 5.0), Sense::hover());
                            let b = Rect::from_min_max(pos2(r.left() + edge, at.top()), pos2(r.right() - edge, at.top() + 4.0));
                            ui.painter().rect_filled(b, 2.0, over(BG3(), TEXT(), 0.12));
                            if n > 0.0 {
                                let w = (b.width() * n.min(1.0) as f32).max(4.0);
                                ui.painter().rect_filled(Rect::from_min_size(b.min, vec2(w, 4.0)), 2.0, if n > 0.9 { BAD() } else if n > 0.7 { WARN() } else { ACCENT() });
                            }
                            ui.add_space(TIGHT);
                        }
                    }
                }
                "card" => {
                    let l = list(&x["items"]);
                    card_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = TIGHT;
                        self.set_items(ui, &l, true, out);
                    });
                }
                "do" => {
                    // buttons that follow each other stand in one row
                    let n = items[i..].iter().take_while(|y| s(y, "k") == "do").count();
                    if flat {
                        ui.add_space(TIGHT);
                    }
                    buttons(ui, |ui| {
                        for b in &items[i..i + n] {
                            if self.set_button(ui, b, false) {
                                *out = Some(Press::Do(s(b, "key").into(), Value::Null));
                            }
                        }
                    });
                    i += n - 1;
                }
                "diff" => {
                    if let Some(k) = change_lines(ui, s(x, "diff"), 1500) {
                        *out = Some(Press::Words(k));
                    }
                }
                // (a kind that a newer PC has)
                _ => {}
            }
            i += 1;
        }
    }
    pub(super) fn set_page(&mut self, ui: &mut Ui, page: &str, pid: &str) {
        let at = place(page, pid);
        let Some(v) = self.sets.get(&at).cloned() else {
            return self.loading(ui, &format!("setp:{}", at));
        };
        ui.spacing_mut().item_spacing.y = GAP;
        // what is under way there moves on here
        if v["live"] == json!(true) {
            let wait = 2.0 - (self.now() - self.set_asked);
            if wait <= 0.0 {
                self.set_ask(page, pid);
            }
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait.clamp(0.1, 2.0)));
        }
        if page.is_empty() {
            let l = look();
            let name = format!("{}, {}", PALETTES[l.palette].name, if l.light { "light" } else { "dark" });
            if set_row(ui, "Colours", "", End::Next(&name), false, 0.0, [false; 2]).clicked() {
                return self.go(Screen::Colours);
            }
        }
        let mut out = None;
        self.set_items(ui, &list(&v["items"]), false, &mut out);
        if page.is_empty() {
            ui.add_space(GAP);
            heading(ui, &capital(&format!("this {}", self.plat.this())));
            if let Some(on) = self.columns {
                let say = "With a wide screen, such as a phone folded open, the menu stands beside the page. Off: one page fills the whole screen.";
                if set_row(ui, "Two columns", say, End::Switch(on), false, 0.0, [false, true]).clicked() {
                    self.columns(!on);
                }
            }
            if set_row(ui, "Connection and notifications", "", End::Next(""), false, 0.0, [self.columns.is_some(), false]).clicked() {
                return self.go(Screen::Pc);
            }
        }
        match out {
            Some(Press::Do(k, v)) => self.set_do(page, pid, &k, v),
            Some(Press::Plan(id)) => self.go(Screen::Plan(id)),
            Some(Press::Drop(k, t)) => {
                let a = json!({"page": page, "pid": pid, "key": k, "value": null});
                self.open_sheet(Sheet::Ask(format!("Delete \"{}\"? It cannot be brought back.", t), "set_do".into(), a, format!("setdo@{}", at), "Delete".into()));
            }
            Some(Press::Open(p)) => self.go(Screen::Set(p, pid.into())),
            Some(Press::Chat(sid)) => self.open_worker(pid, &json!({"sid": sid})),
            Some(Press::Pick(k)) => self.open_sheet(Sheet::Pick(page.into(), pid.into(), k)),
            Some(Press::Words(k)) => {
                self.field = self.set_item(&at, &k).map(|i| s(&i, "value").to_string()).unwrap_or_default();
                self.open_sheet(Sheet::Words(page.into(), pid.into(), k));
            }
            None => {}
        }
        ui.add_space(STEP);
    }
    /// a line of a page can be taken away with what it is about
    fn set_drop(&mut self, ui: &mut Ui, page: &str, pid: &str, i: &Value) {
        let k = s(i, "drop").to_string();
        if !k.is_empty() && self.set_button(ui, &json!({"key": k, "t": "Delete", "sure": true}), false) {
            self.set_do(page, pid, &k, Value::Null);
            self.sheet_off = true;
        }
    }
    pub(super) fn pick_sheet(&mut self, ui: &mut Ui, page: &str, pid: &str, key: &str) {
        let Some(i) = self.set_item(&place(page, pid), key) else {
            self.sheet_off = true;
            return;
        };
        ui.add_space(TIGHT);
        rich::Text::new(s(&i, "t"), display(19.0), TEXT()).show(ui, s(&i, "t"));
        if !s(&i, "say").is_empty() {
            muted(ui, s(&i, "say"), 14.0);
        }
        ui.add_space(GAP);
        for o in list(&i["options"]) {
            let on = o["v"] == i["value"];
            let say = s(&o, "say");
            let (r, resp) = row(ui, if say.is_empty() { 46.0 } else { 60.0 }, BG2());
            let p = ui.painter().clone();
            if on {
                icon(&p, Ic::Check, pos2(r.right() - 12.0, r.center().y), 21.0, ACCENT());
            }
            let w = r.width() - 34.0;
            // (what never asks is tapped twice)
            let at = ui.input(|i| i.time);
            let twice = o["sure"] == json!(true) && !on;
            let armed = twice && self.set_sure.as_ref().is_some_and(|(k, t)| k == "auto+" && at - t < 8.0);
            let name = if armed { format!("Tap again for {}", s(&o, "t")) } else { s(&o, "t").to_string() };
            let a = rich::line(&p, &name, strong(16.0), TEXT(), w);
            let b = (!say.is_empty()).then(|| galley(&p, say, sans(13.5), MUTED(), w));
            let y = r.center().y - (a.size().y + b.as_ref().map_or(0.0, |b| b.size().y + HAIR)) / 2.0;
            a.paint(&p, pos2(r.left(), y));
            if let Some(b) = b {
                p.galley(pos2(r.left(), y + a.size().y + HAIR), b, MUTED());
            }
            resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, s(&o, "t")));
            if resp.clicked() && twice && !armed {
                self.set_sure = Some(("auto+".into(), at));
            } else if resp.clicked() {
                if !on {
                    self.set_do(page, pid, key, o["v"].clone());
                }
                self.sheet_off = true;
            }
        }
        if i["drop"].is_string() {
            ui.add_space(GAP);
            self.set_drop(ui, page, pid, &i);
        }
    }
    pub(super) fn words_sheet(&mut self, ui: &mut Ui, page: &str, pid: &str, key: &str) {
        let Some(i) = self.set_item(&place(page, pid), key) else {
            self.sheet_off = true;
            return;
        };
        let (long, itself) = (i["lines"].as_u64().unwrap_or(1) as usize, i["row"] == json!(true));
        ui.add_space(TIGHT);
        let t = if itself { "Change it" } else { s(&i, "t") };
        rich::Text::new(t, display(19.0), TEXT()).show(ui, t);
        if !s(&i, "say").is_empty() {
            muted(ui, s(&i, "say"), 14.0);
        }
        ui.add_space(GAP);
        let id = egui::Id::NULL.with("sheet field");
        let r = self.plat.text_field(ui, id, &mut self.field, if long > 1 { Kind::Message } else { Kind::Line }, |ui, t| {
            rich::edit(ui, t, sans(16.5), long > 1, |e| if long > 1 { e.desired_rows(long) } else { e }.id(id).desired_width(f32::INFINITY).margin(Margin::symmetric(16, 13)))
        });
        if !ui.memory(|m| m.focused().is_some()) && !self.sheet_off {
            r.request_focus();
        }
        at_most(&mut self.field, i["max"].as_u64().unwrap_or(1000) as usize);
        let enter = long == 1 && ui.input(|i| i.key_pressed(egui::Key::Enter));
        // (nothing to save while nothing was changed; what cannot be empty the PC says)
        let new = self.field.trim() != s(&i, "value").trim();
        ui.add_space(GAP);
        buttons(ui, |ui| {
            if (primary(ui, new, if key.starts_with("say:") { "Send" } else { "Save" }).clicked() || enter) && new {
                let t = std::mem::take(&mut self.field).trim().to_string();
                self.set_do(page, pid, key, json!(t));
                self.sheet_off = true;
                ui.memory_mut(|m| m.surrender_focus(id));
            }
            self.set_drop(ui, page, pid, &i);
        });
    }

    // ---------------------------------------------------------------- the colours
    pub(super) fn colours_page(&mut self, ui: &mut Ui) {
        let now = look();
        let mut next = now.clone();
        ui.spacing_mut().item_spacing.y = GAP;
        if let Some(i) = segments(ui, now.light as usize, &["Dark", "Light"]) {
            next.light = i == 1;
        }
        if now.palette != 0 && set_row(ui, "Show the picture", "Shows the theme's picture behind the lists, the message box and your messages. Off: plain colours.", End::Switch(now.gradient), false, 0.0, [false; 2]).clicked() {
            next.gradient = !now.gradient;
        }
        let of = |i: usize| (i, if i == 0 { "" } else { now.tex.unwrap_or(PALETTES[i].tex) }, PALETTES[i].name.to_string());
        let cards = |me: &Self, ui: &mut Ui, l: Vec<(usize, &'static str, String)>, on: usize| -> Option<usize> {
            let n = ((ui.available_width() + GAP) / 126.0).floor().clamp(3.0, 6.0) as usize;
            let w = ((ui.available_width() - GAP * (n - 1) as f32) / n as f32).floor();
            let mut hit = None;
            for (y, row) in l.chunks(n).enumerate() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    for (x, (pal, tex, name)) in row.iter().enumerate() {
                        let i = y * n + x;
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 94.0), Sense::click());
                        if ui.is_rect_visible(r) {
                            let pic = Rect::from_min_size(r.min, vec2(w, 68.0));
                            me.swatches.draw(ui, pic.shrink(3.0), *pal, tex);
                            if i == on || resp.is_pointer_button_down_on() {
                                ui.painter().rect_stroke(pic, BOX * 0.7, Stroke::new(2.0, if i == on { TEXT() } else { MUTED() }), egui::StrokeKind::Inside);
                            }
                            let g = galley(ui.painter(), name, sans(13.0), if i == on { TEXT() } else { MUTED() }, w - 6.0);
                            ui.painter().galley(pos2(pic.left() + 3.0, pic.bottom() + TIGHT), g, TEXT());
                        }
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == on, name));
                        if resp.clicked() {
                            hit = Some(i);
                        }
                    }
                });
            }
            hit
        };
        for (t, from, to) in [("", 0, 1), ("Textured", 1, SKIES), ("Skies, from before dawn to midnight", SKIES, PALETTES.len())] {
            if !t.is_empty() {
                ui.add_space(GAP);
                heading(ui, t);
            }
            if let Some(i) = cards(self, ui, (from..to).map(of).collect(), now.palette.wrapping_sub(from)) {
                next.palette = from + i;
            }
        }
        if now.shows_gradient() {
            ui.add_space(GAP);
            heading(ui, "Texture");
            let mut l: Vec<(Option<&'static str>, &'static str, String)> = vec![(None, PALETTES[now.palette].tex, "Its own".into()), (Some(""), "", "Smooth".into())];
            l.extend(TEXTURES.iter().map(|t| (Some(*t), *t, capital(&t.replace("crt", "CRT").replace("led", "LED").replace("ascii", "ASCII")))));
            let on = l.iter().position(|x| x.0 == now.tex).unwrap_or(0);
            if let Some(i) = cards(self, ui, l.iter().map(|x| (now.palette, x.1, x.2.clone())).collect(), on) {
                next.tex = l[i].0;
            }
        }
        ui.add_space(STEP);
        if next != now {
            self.colours(next);
        }
    }
    /// this device wears them at once, and the PC with everything else that follows it
    fn colours(&mut self, l: Look) {
        self.look_was.get_or_insert_with(look);
        self.wear(&l.json());
        self.act("look", "look_set", json!({"look": l.json()}));
    }
}
