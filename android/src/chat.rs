// A chat. What people say is in view; what the model did in between is one quiet line that opens; pictures are pictures,
// a page has a button that opens it, and words come out evenly while they are written (flow.rs).
use super::*;
use crate::flow::so_far;
use crate::rich::{self, markdown, Text};
use crate::steps::{self, Did};
use crate::theme::*;
use crate::talk::High;
use eframe::egui::{self, pos2, vec2, Align, Align2, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

/// so many of the last pieces of a talk are always drawn: they are what still changes
const LATEST: usize = 6;
/// what one piece of the talk leaves for the next
#[derive(Default)]
struct Way {
    /// words that still come out hold back what follows them, so that nothing jumps
    flowing: bool,
    busy: bool,
    /// the answer whose copy button is still to come: it stands under the cards that belong to the answer
    whole: Option<String>,
    open: Option<String>,
}

/// the place in a chat that a dot of the timeline led to
pub struct Spot {
    pub sid: String,
    pub pid: String,
    /// the event's number
    pub n: u64,
    pub kind: String,
    /// what it was, in a few words
    pub say: String,
    /// since when the chat is here. (Which piece of it: `Talk::here`)
    pub came: Option<f64>,
}
impl Spot {
    /// the page goes there at once, and stays there until everything around it has its height
    const GOES: f64 = 0.4;
    /// the page is on its way there, or waits for the chat
    pub fn leads(&self, now: f64) -> bool {
        self.came.is_none_or(|c| now - c < Spot::GOES)
    }
    /// how strongly it is lit: a while, then it goes out slowly
    fn light(&self, now: f64) -> f32 {
        const STAYS: f64 = 3.0;
        const FADES: f64 = 1.5;
        (1.0 - (now - self.came.unwrap_or(now) - STAYS) / FADES).clamp(0.0, 1.0) as f32
    }
}

/// how strongly something that lives is drawn now: it breathes
pub fn breath(ui: &Ui) -> f32 {
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    let t = ui.input(|i| i.time);
    0.62 + 0.38 * (0.5 + 0.5 * (t * 3.4).sin()) as f32
}
/// what the PC's loop guard told a model that went in circles (convo.rs, STEER)
fn by_guard(t: &str) -> bool {
    t.starts_with("Your last reply was stopped before it finished")
}
#[test]
fn the_loop_guards_words_are_not_the_owners() {
    let said = include_str!("../../src/ui/convo.rs").lines().find_map(|l| l.strip_prefix("pub const STEER: &str = \"")).unwrap().trim_end().trim_end_matches("\";");
    assert!(by_guard(&format!("{said} (it went in circles). Do not start the analysis over.")));
    assert!(!by_guard("Your last reply was good"));
}
/// a quiet line that says what goes on at this moment
pub fn alive(ui: &mut Ui, t: &str) {
    let b = breath(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter();
    let l = rich::line(p, t, sans(15.0), over(BG(), ACCENT(), b), r.width());
    l.paint(p, pos2(r.left(), r.center().y - l.size().y / 2.0));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, t));
}
/// the shape of what is being fetched, if it takes long enough to be seen
pub fn shimmer(ui: &mut Ui, since: f64, rows: usize, h: f32) {
    let t = ui.input(|i| i.time) - since;
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    let a = ((t - 0.25) / 0.3).clamp(0.0, 1.0) as f32 * breath(ui);
    for i in 0..rows {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let w = r.width() * [0.86, 0.62, 0.74][i % 3];
        ui.painter().rect_filled(Rect::from_min_size(r.min + vec2(0.0, 6.0), vec2(w, h - 12.0)), (h - 12.0) / 2.0, over(BG(), BG3(), a));
    }
}
fn host(u: &str) -> &str {
    let u = u.split_once("://").map_or(u, |(_, r)| r);
    u.split(['/', '?', '#']).next().unwrap_or(u).trim_start_matches("www.")
}

/// a question that is answered
fn asked(ui: &mut Ui, q: &str, a: &str) {
    let r = Frame::new().inner_margin(Margin { left: 16, right: 0, top: 4, bottom: 4 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = HAIR;
        muted(ui, q, 15.0);
        ui.add(egui::Label::new(RichText::new(a).font(strong(16.0)).color(TEXT())).wrap());
    }).response.rect;
    ui.painter().rect_filled(Rect::from_min_max(r.left_top(), pos2(r.left() + HAIR, r.bottom())), 0.0, over(BG(), ACCENT(), 0.6));
}
/// asked and answered beside the work: behind a line of its own, so that it is no part of it
fn aside(ui: &mut Ui, q: &str, a: &str, bad: bool, then: &str, side: &crate::steps::Beside) {
    let run = matches!(then, "run" | "hook");
    let r = Frame::new().inner_margin(Margin { left: 16, right: 0, top: 4, bottom: 4 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = TIGHT;
        // (a command of the owner's own, and what it said)
        if run {
            muted(ui, if then == "hook" { "Your hook failed" } else { "You ran" }, 13.0);
            code_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = GAP;
                ui.add(egui::Label::new(crate::rich::coloured("bash", q, 13.0)).wrap());
                if a.is_empty() {
                    alive(ui, "Running");
                } else {
                    Text::new(a, mono(12.5), MUTED()).show(ui, a);
                }
            });
            return;
        }
        if side.moved {
            let t = crate::steps::about(q);
            Text::new(&t, sans(13.0), MUTED()).show(ui, &t);
        }
        if a.is_empty() {
            alive(ui, "Answering while the work goes on");
        } else if bad {
            Text::new(a, sans(15.0), MUTED()).show(ui, a);
        } else {
            markdown(ui, a, TEXT());
        }
    }).response.rect;
    ui.painter().rect_filled(Rect::from_min_max(r.left_top(), pos2(r.left() + HAIR, r.bottom())), 0.0, over(BG(), ACCENT2(), 0.6));
}

/// why no PC lets this device in any more (store.rs, keys)
pub(super) const STRANGER: &str = "This device's own key could not be read, so it has a new one, and your PC does not know it yet. Pair it with your PC again: Settings, Connection, Add a PC.";

impl PhoneApp {
    /// nothing is here yet: why
    pub(super) fn loading(&mut self, ui: &mut Ui, tag: &str) {
        ui.add_space(STEP);
        if !matches!(self.conn, Conn::Up { .. }) {
            self.told_off = matches!(self.conn, Conn::Down(_));
            muted(ui, if self.told_off { format!("{} is not connected. Is it on, with Vabrik open?", self.pc_name()) } else { format!("Connecting to {}", self.pc_name()) }, 15.5);
            if self.told_off && self.stranger {
                muted(ui, STRANGER, 15.5);
            }
        } else if let Some(e) = self.errors.get(tag).cloned() {
            muted(ui, e, 15.5);
            ui.add_space(GAP);
            if button(ui, true, "Try again").clicked() {
                self.errors.remove(tag);
                if tag == "catalog" { self.net.call(tag, tag, json!({"all": true, "choose": true})) } else { self.load() }
            }
        } else {
            shimmer(ui, self.turned, 5, 34.0);
        }
    }

    pub(super) fn session_page(&mut self, ui: &mut Ui, sid: &str) {
        let Some(mut t) = self.tx.take() else {
            return self.loading(ui, &format!("transcript:{}", sid));
        };
        if t.sid != sid {
            self.tx = Some(t);
            return self.loading(ui, &format!("transcript:{}", sid));
        }
        self.talk(ui, sid, &mut t);
        self.tx = Some(t);
    }

    /// where a chat has its box, the work of a role says who does it and how it stands, and has the ways to what belongs to it
    pub(super) fn worker_bar(&mut self, ui: &mut Ui) {
        let Some((t, w)) = self.tx.as_ref().filter(|t| self.screen == Screen::Session(t.sid.clone())).and_then(|t| Some((t, t.worker.clone()?))) else { return };
        let (project, who) = (t.project.clone(), t.model.as_ref().map_or("The model".to_string(), |m| short_model(&m.label).to_string()));
        // (it says itself when it is over: its record comes with the next look)
        let st = if t.working { "is at work" } else { match w.status.as_str() {
            "done" => "is done",
            "queued" => "waits for its turn",
            "waiting" => "waits for you",
            "failed" => "failed",
            "refused" => "declined this",
            "working" | "running" => "is at work",
            _ => "was stopped",
        } };
        ui.spacing_mut().item_spacing.y = GAP;
        muted(ui, format!("{} {}. To tell it something, write to {}.", who, st, if project.is_some() { "the architect" } else { "the chat it works for" }), 14.0);
        let (mut up, mut told) = (false, false);
        buttons(ui, |ui| {
            up = !w.parent.is_empty() && soft(ui, Some(Ic::Chat), if project.is_some() { "The architect's chat" } else { "The chat it works for" }, "", TEXT()).clicked();
            told = project.is_some() && self.can("settings") && soft(ui, None, "Its report", "", TEXT()).clicked();
        });
        if up {
            self.go(Screen::Session(w.parent));
        } else if let (true, Some(pid)) = (told, project) {
            self.go(Screen::Set(format!("p:sub:{}", w.id), pid));
        }
    }

    fn talk(&mut self, ui: &mut Ui, sid: &str, t: &mut Talk) {
        ui.spacing_mut().item_spacing.y = STEP;
        let now = self.now();
        if t.total as usize > t.items.len() && t.total > 120 {
            ui.vertical_centered(|ui| muted(ui, "Older messages are on the PC", 13.5));
        }
        let n = t.items.len();
        let mut i = 0;
        let mut w = Way::default();
        t.high.resize(n, High::default());
        // a long chat: what is out of sight keeps the height it had when it was last drawn, and is not laid out again
        let (width, seen) = (ui.available_width(), ui.clip_rect().expand(240.0).y_range());
        // (a finger on the page: from then on it is moved by nobody else)
        if ui.input(|i| i.pointer.any_pressed()) && let Some(c) = self.spot.as_mut().and_then(|x| x.came.as_mut()) {
            *c = c.min(now - Spot::GOES);
        }
        let here = t.here.filter(|_| self.spot.as_ref().is_some_and(|x| x.sid == sid));
        while i < n && !w.flowing {
            let stamp = if w.whole.is_none() { t.stamp(i, width) } else { None };
            let (had, top) = (t.high[i], ui.cursor().top());
            if stamp.is_some() && had.stamp == stamp && i + LATEST < n && !here.is_some_and(|x| (i..had.next).contains(&x)) && (top + had.h < seen.min || top > seen.max) {
                ui.advance_cursor_after_rect(egui::Rect::from_min_size(ui.cursor().min, vec2(width, had.h)));
                i = had.next;
                continue;
            }
            // (each has a name of its own, so that a finger on one does not lose it when another one comes or goes)
            let mut c = ui.new_child(egui::UiBuilder::new().id_salt(("item", i)).max_rect(ui.available_rect_before_wrap()));
            let from = c.cursor().top();
            // (a step is lit by itself, inside its line: `steps`)
            let own = here == Some(i) && !matches!(t.items[i], Item::Step { .. });
            let ground = own.then(|| c.painter().add(egui::Shape::Noop));
            let next = self.item(&mut c, sid, t, i, now, &mut w);
            if let Some(g) = ground {
                self.lit(&mut c, g, from, now);
            }
            let h = c.cursor().top() - from - STEP;
            if h > 0.0 {
                ui.advance_cursor_after_rect(egui::Rect::from_min_size(ui.cursor().min, vec2(width, h)));
            }
            t.high[i] = High { stamp: stamp.filter(|_| h > 0.0 && w.whole.is_none() && !w.flowing), h, next };
            i = next;
        }
        let (flowing, mut busy_line, open) = (w.flowing, w.busy, w.open);
        if flowing {
            ui.ctx().request_repaint();
        }
        if let Some(p) = open {
            self.go(Screen::Set(p, String::new()));
        }
        // on their way to the PC, or to a model that is not ready yet
        if let Some((text, files)) = &t.sent {
            self.bubble(ui, sid, text, files, 0.7);
        }
        if let Some(w) = &t.waiting {
            self.bubble(ui, sid, &w.text, &w.files, 0.8);
            if w.failed {
                Text::new(&w.why, sans(15.0), BAD()).show(ui, &w.why);
                if primary(ui, !self.busy.contains(&format!("send@sid:{}", sid)), "Send again").clicked() {
                    let ids: Vec<&str> = w.files.iter().map(|f| f.id.as_str()).filter(|x| !x.is_empty()).collect();
                    let mut a = json!({"sid": sid, "text": w.text});
                    if !ids.is_empty() {
                        a["files"] = json!(ids);
                    }
                    self.act(&format!("send@sid:{}", sid), "send", a);
                }
            } else {
                alive(ui, &w.why);
            }
            busy_line = true;
        }
        // what this chat (or one of its helpers) waits for is answered here too
        let subs: Vec<String> = self.sessions.values().flat_map(|v| v["list"].as_array().cloned().unwrap_or_default()).filter(|x| s(x, "id") == sid).flat_map(|x| x["subs"].as_array().cloned().unwrap_or_default()).map(|x| s(&x, "sid").to_string()).collect();
        let cards: Vec<Value> = self.needs.iter().flat_map(|n| n["cards"].as_array().cloned().unwrap_or_default()).filter(|c| (s(c, "sid") == sid || subs.iter().any(|x| x == s(c, "sid"))) && !self.answered.contains(s(c, "reqId"))).collect();
        for c in &cards {
            self.card_view(ui, c);
        }
        if t.working && !flowing && !busy_line && cards.is_empty() && !matches!(t.items.last(), Some(Item::Text { done: false, .. })) {
            alive(ui, "Working");
        }
    }

    /// one piece of the talk (steps and sources that follow each other are one): says which one comes next
    fn item(&mut self, ui: &mut Ui, sid: &str, t: &mut Talk, i: usize, now: f64, w: &mut Way) -> usize {
        let n = t.items.len();
        if matches!(t.items[i], Item::Step { .. }) {
            let mut j = i;
            while j < n && matches!(t.items[j], Item::Step { .. }) {
                j += 1;
            }
            let live = t.working && j == n && t.items[i..j].iter().any(|x| matches!(x, Item::Step { done: false, .. }));
            let at = t.here.filter(|x| (i..j).contains(x) && self.spot.as_ref().is_some_and(|x| x.sid == sid)).map(|x| x - i);
            let l: Vec<(Did, String)> = t.items[i..j].iter().filter_map(|x| if let Item::Step { did, out, .. } = x { Some((did.clone(), out.clone())) } else { None }).collect();
            // (known by its first tool call, not by its place: that moves when the chat is read again. One that began with thoughts gets
            // that name with the first call, and stays as it was opened)
            let mut key = format!("{}/{}", sid, i);
            if let Some(id) = t.items[i..j].iter().find_map(|x| if let Item::Step { id, .. } = x { Some(id.as_str()).filter(|x| !x.is_empty()) } else { None }) {
                let by_place = std::mem::replace(&mut key, format!("{}/{}", sid, id.replace('/', "_")));
                if self.open.remove(&by_place) {
                    self.open.insert(key.clone());
                }
            }
            self.steps(ui, &key, &l, live, at);
            w.busy = live;
            return j;
        }
        // is this the last thing the model said before it was done?
        let last = !t.working && t.items[i + 1..].iter().all(|x| matches!(x, Item::Notice { .. } | Item::Stopped | Item::Source { .. } | Item::Page { .. } | Item::Made(_) | Item::Changed { .. }));
        let card_next = matches!(t.items.get(i + 1), Some(Item::Made(_) | Item::Page { .. }));
        match &mut t.items[i] {
            Item::User { text, files } => {
                if i > 0 {
                    ui.add_space(GAP);
                }
                if by_guard(text) {
                    // (not the owner's words, though they went to the model as such)
                    muted(ui, "The model repeated itself. The loop guard stopped it and told it to answer.", 14.0);
                } else {
                    self.bubble(ui, sid, text, files, 1.0);
                }
                ui.add_space(TIGHT);
            }
            Item::Text { text, flow, done } => {
                let shown = flow.show(text, now, !*done);
                w.flowing = flow.going();
                if w.flowing || !*done {
                    markdown(ui, &so_far(text, shown), TEXT());
                } else {
                    markdown(ui, text.trim(), TEXT());
                    if last {
                        w.whole = Some(text.clone());
                    }
                }
            }
            Item::Page { id, title, n, kind } => {
                let (id, title, n, kind) = (id.clone(), title.clone(), *n, kind.clone());
                self.page_card(ui, &format!("sid:{}", sid), &id, &title, n, &kind);
            }
            Item::Made(l) => {
                let (l, w) = (l.clone(), ui.available_width().min(560.0));
                for f in &l {
                    if f.pic {
                        self.made_pic(ui, sid, f);
                    }
                    self.file_card(ui, sid, true, f, w);
                }
            }
            Item::By(m) => {
                let m = m.clone();
                ui.vertical_centered(|ui| muted(ui, format!("{} goes on from here", short_model(&m)), 13.5));
            }
            Item::Notice { text, bad: true } => {
                Frame::new().fill(over(BG(), BAD(), 0.09)).corner_radius(BOX).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    Text::new(text, sans(15.0), over(BAD(), TEXT(), 0.55)).show(ui, text);
                });
            }
            Item::Notice { text, .. } => {
                Text::new(text, sans(13.5), MUTED()).show(ui, text);
            }
            Item::Asked { q, a } => asked(ui, q, a),
            Item::Aside { q, a, bad, then, side, .. } => {
                let (q, a, bad, then, side) = (q.clone(), a.clone(), *bad, then.clone(), *side);
                // (the person's words stand out like every message of theirs)
                if !side.moved && !matches!(then.as_str(), "run" | "hook") {
                    if i > 0 {
                        ui.add_space(GAP);
                    }
                    self.bubble(ui, sid, &side.said(&q), &[], 1.0);
                    ui.add_space(TIGHT);
                }
                aside(ui, &q, &a, bad, &then, &side);
            }
            Item::Changed { at, files, plus, minus, saved } => {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                let p = ui.painter().clone();
                icon(&p, Ic::Next, pos2(r.right() - 8.0, r.center().y), 16.0, MUTED());
                let t = if *files == 1 { "1 file changed".to_string() } else { format!("{} files changed", files) };
                let t = if *saved { format!("Saved, {}", t) } else { t };
                let g = galley(&p, &t, sans(15.0), TEXT(), r.width());
                p.galley(pos2(r.left(), r.center().y - g.size().y / 2.0), g.clone(), TEXT());
                let mut x = r.left() + g.size().x + GAP;
                for (t, c) in [(format!("+{}", plus), OK()), (format!("\u{2212}{}", minus), BAD())].into_iter().filter(|_| !*saved) {
                    let g = galley(&p, &t, strong(13.5), over(c, TEXT(), 0.6), 90.0);
                    p.galley(pos2(x, r.center().y - g.size().y / 2.0), g.clone(), c);
                    x += g.size().x + TIGHT;
                }
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t.clone()));
                if resp.clicked() {
                    w.open = Some(format!("changes:{}:{}", sid, at));
                }
            }
            Item::Stopped => {
                Text::new("You stopped this", sans(13.5), MUTED()).show(ui, "You stopped this");
            }
            Item::Source { .. } => {
                let l: Vec<(String, String, String)> = t.items[i..].iter().map_while(|x| if let Item::Source { title, url, words } = x { Some((title.clone(), url.clone(), words.clone())) } else { None }).collect();
                sources(ui, &l);
                return i + l.len();
            }
            Item::Step { .. } => {}
        }
        if let Some(text) = w.whole.take_if(|_| !card_next) {
            self.under(ui, &text);
        }
        i + 1
    }

    /// what the owner said: as wide as its words, its pictures above them
    fn bubble(&mut self, ui: &mut Ui, sid: &str, text: &str, files: &[Att], strength: f32) {
        ui.with_layout(Layout::top_down(Align::Max), |ui| {
            ui.set_opacity(strength);
            ui.spacing_mut().item_spacing.y = GAP;
            let most = ui.available_width() * 0.84;
            if !files.is_empty() {
                self.tiles(ui, sid, files, most);
            }
            if text.trim().is_empty() {
                return;
            }
            let l = rich::block(ui.painter(), text.trim_end(), sans(16.0), TEXT(), most - 32.0);
            let (r, resp) = ui.allocate_exact_size(l.size() + vec2(32.0, 22.0), Sense::click());
            // the owner's own words stand on their palette
            if !words_ground(ui.painter(), r, ONE_LINE) {
                ui.painter().rect_filled(r, ONE_LINE, BG3());
            }
            l.paint(ui.painter(), r.min + vec2(16.0, 11.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
            if resp.long_touched() || resp.secondary_clicked() {
                rich::copy(ui.ctx(), text);
            }
        });
    }
    /// the files of a message: one picture large, several side by side, anything else by name
    fn tiles(&mut self, ui: &mut Ui, sid: &str, files: &[Att], most: f32) {
        let of = format!("sid:{}", sid);
        let (pics, rest): (Vec<&Att>, Vec<&Att>) = files.iter().partition(|f| f.pic && (self.can("pics") || self.pics.here(&of, &f.id, pics::SMALL)));
        let one = pics.len() == 1;
        let side = if one { most.min(260.0) } else { ((most - 8.0) / 2.0).min(150.0) };
        for row in pics.chunks(2) {
            ui.allocate_ui_with_layout(vec2(ui.available_width(), side), Layout::right_to_left(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for f in row.iter().rev() {
                    let (tex, why) = match self.pic(&of, &f.id, pics::SMALL) {
                        Some(pics::Pic::Here(t)) => (Some((t.id(), t.resolution_vec2())), None),
                        Some(pics::Pic::None(e)) => (None, Some(e.clone())),
                        _ => (None, None),
                    };
                    // (one picture keeps its own shape; as long as it is not here a square stands for it)
                    let size = match tex.filter(|_| one) {
                        Some((_, z)) => z * (side / z.x.max(1.0)).min(side / z.y.max(1.0)),
                        None => Vec2::splat(side),
                    };
                    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Picture {}", f.name)));
                    match tex {
                        Some(t) => {
                            files::cover(ui, r, t, 18.0);
                            if f.kind != "picture" {
                                // the first page of a PDF, a still of a video: say which
                                let l = rich::line(ui.painter(), &f.name, strong(12.5), TEXT(), r.width() - 24.0);
                                let b = Rect::from_min_size(pos2(r.left() + 6.0, r.bottom() - 30.0), vec2(l.size().x + 14.0, 24.0));
                                ui.painter().rect_filled(b, half(b), egui::Color32::from_black_alpha(170));
                                l.paint(ui.painter(), pos2(b.left() + 7.0, b.center().y - l.size().y / 2.0));
                            }
                        }
                        None => {
                            let a = if why.is_none() { breath(ui) } else { 1.0 };
                            ui.painter().rect_filled(r, BOX, over(BG(), BG3(), a));
                            icon(ui.painter(), Ic::Photo, r.center(), 28.0, MUTED());
                        }
                    }
                    self.spots.borrow_mut().insert("picture".into(), r);
                    if resp.clicked() && !self.pics.lost(&of, &f.id) {
                        match why {
                            Some(e) => self.toast(format!("{}: {}", f.name, e), false),
                            None => self.photo_in_chat(of.clone(), f.id.clone()),
                        }
                    }
                }
            });
        }
        for f in rest {
            if self.saves.known && !f.id.is_empty() {
                self.file_card(ui, sid, false, f, most);
                continue;
            }
            let p = ui.painter().clone();
            let l = rich::line(&p, &f.name, strong(14.0), TEXT(), most - 64.0);
            let more = if f.bytes > 0 { files::size(f.bytes) } else { String::new() };
            let h = if more.is_empty() { 42.0 } else { 54.0 };
            let (r, _) = ui.allocate_exact_size(vec2(l.size().x.max(90.0) + 60.0, h), Sense::hover());
            p.rect_filled(r, BOX, BG3());
            icon(&p, if files::kind_of(&f.name) == "picture" { Ic::Photo } else { Ic::File }, pos2(r.left() + 25.0, r.center().y), 21.0, MUTED());
            let y = if more.is_empty() { r.center().y - l.size().y / 2.0 } else { r.top() + 9.0 };
            l.paint(&p, pos2(r.left() + 46.0, y));
            if !more.is_empty() {
                p.text(pos2(r.left() + 46.0, r.bottom() - 10.0), Align2::LEFT_BOTTOM, more, sans(12.5), MUTED());
            }
        }
    }

    /// what a dot of the timeline led to has been drawn from `top` down to here: its light, what it was, and the page goes there
    fn lit(&mut self, ui: &mut Ui, ground: egui::layers::ShapeIdx, top: f32, now: f64) {
        let Some(x) = &self.spot else { return };
        if !x.say.is_empty() {
            Text::new(&x.say, sans(13.5), ACCENT()).show(ui, &x.say);
        }
        let r = Rect::from_min_max(pos2(ui.max_rect().left(), top), pos2(ui.max_rect().right(), ui.min_rect().bottom()));
        let a = x.light(now);
        if a > 0.0 {
            ui.painter().set(ground, egui::Shape::rect_filled(r.expand2(vec2(GAP, TIGHT)), SMALL, alpha(ACCENT(), 0.16 * a)));
            ui.ctx().request_repaint();
        }
        if x.leads(now) {
            // (what is higher than the page shows its beginning)
            let all = r.height() < ui.clip_rect().height() * 0.8;
            ui.scroll_to_rect_animation(if all { r } else { r.with_max_y(r.top() + 1.0) }, Some(if all { Align::Center } else { Align::Min }), egui::style::ScrollAnimation::none());
        }
    }
    /// a stretch of work as one line; pressed, all of it. `at`: the step that a dot of the timeline led to
    fn steps(&mut self, ui: &mut Ui, key: &str, l: &[(Did, String)], live: bool, at: Option<usize>) {
        let now = self.now();
        // (it opens once, and can be closed; a test or a card with what came back)
        if let Some((i, x)) = at.zip(self.spot.as_ref()).filter(|(_, x)| x.leads(now)) {
            self.open.insert(key.to_string());
            if matches!(x.kind.as_str(), "pass" | "fail" | "deny") {
                self.open.insert(format!("{}/{}", key, i));
            }
        }
        let dids: Vec<Did> = l.iter().map(|(d, _)| d.clone()).collect();
        let on = self.open.contains(key);
        let turn = ui.ctx().animate_bool_with_time(egui::Id::NULL.with(key), on, 0.14);
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
        let p = ui.painter().clone();
        let a = if live { breath(ui) } else { 1.0 };
        let col = over(BG(), if resp.is_pointer_button_down_on() || resp.hovered() { TEXT() } else if live { ACCENT() } else { MUTED() }, a);
        let c = pos2(r.left() + 7.0, r.center().y);
        let d = |x: f32, y: f32| c + rot(vec2(x, y), turn * std::f32::consts::FRAC_PI_2);
        p.line(vec![d(-2.5, -5.0), d(2.5, 0.0), d(-2.5, 5.0)], Stroke::new(1.6, col));
        // (as much as has room, in whole words)
        let t = (1..=3).rev().map(|n| steps::say_up_to(&dids, live, n)).find(|t| galley(&p, t, sans(15.0), col, f32::INFINITY).size().x <= r.width() - 26.0).unwrap_or_else(|| steps::say_up_to(&dids, live, 1));
        let line = rich::line(&p, &t, sans(15.0), col, r.width() - 26.0);
        line.paint(&p, pos2(r.left() + 22.0, r.center().y - line.size().y / 2.0));
        let bad = dids.iter().filter(|d| d.failed).count();
        if bad > 0 && !live {
            let g = galley(&p, &format!("{} did not work", if bad == 1 { "one".to_string() } else { bad.to_string() }), sans(14.0), over(BG(), WARN(), 0.85), 140.0);
            let x = r.left() + 34.0 + line.size().x;
            if x + g.size().x < r.right() {
                p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, WARN());
            }
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &t));
        self.spots.borrow_mut().insert("steps".into(), r);
        if resp.clicked() {
            if on { self.open.remove(key) } else { self.open.insert(key.to_string()) };
        }
        if turn == 0.0 {
            self.looked_at(ui, key, l);
            return;
        }
        ui.scope(|ui| {
            ui.set_opacity(turn);
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.horizontal_top(|ui| {
                ui.add_space(WIDE);
                ui.vertical(|ui| {
                    let top = ui.cursor().top();
                    for (i, (d, out)) in l.iter().enumerate() {
                        let ground = (at == Some(i)).then(|| (ui.painter().add(egui::Shape::Noop), ui.cursor().top()));
                        self.step(ui, &format!("{}/{}", key, i), d, out);
                        if let Some((g, from)) = ground {
                            self.lit(ui, g, from, now);
                        }
                    }
                    let x = ui.min_rect().left() - 15.0;
                    ui.painter().line_segment([pos2(x, top), pos2(x, ui.min_rect().bottom())], Stroke::new(1.5, LINE()));
                });
            });
        });
    }
    /// closed, the line still shows the last pictures the model looked at, small; a tap shows one large
    fn looked_at(&mut self, ui: &mut Ui, key: &str, l: &[(Did, String)]) {
        let of = format!("seen:{}", key.split('/').next().unwrap_or(""));
        let pics: Vec<(String, String)> = l.iter().flat_map(|(d, _)| d.pics.iter().map(|p| (steps::pic_name(d), p.0.clone()))).collect();
        if pics.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.add_space(22.0 - GAP);
            for (name, id) in &pics[pics.len().saturating_sub(3)..] {
                let tex = if let Some(pics::Pic::Here(t)) = self.pic(&of, id, pics::SMALL) { Some((t.id(), t.resolution_vec2())) } else { None };
                let (r, resp) = ui.allocate_exact_size(Vec2::splat(76.0), Sense::click());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Picture {}", name)));
                match tex {
                    Some(t) => files::cover(ui, r, t, SMALL),
                    None => {
                        ui.painter().rect_filled(r, SMALL, BG3());
                        icon(ui.painter(), Ic::Photo, r.center(), 22.0, MUTED());
                    }
                }
                if resp.clicked() && !self.pics.lost(&of, id) {
                    self.photo_in_chat(of.clone(), id.clone());
                }
            }
        });
        ui.add_space(TIGHT);
    }
    fn step(&mut self, ui: &mut Ui, key: &str, d: &Did, out: &str) {
        if d.tool.is_empty() {
            rich::thought(ui, out);
            ui.add_space(TIGHT);
            return;
        }
        let w = ui.available_width();
        let g = rich::block(ui.painter(), &steps::one(d), sans(14.5), if d.failed { WARN() } else { PRE_TEXT() }, w);
        let (r, resp) = ui.allocate_exact_size(vec2(w, g.size().y + 10.0), Sense::click());
        g.paint(ui.painter(), r.min + vec2(0.0, 5.0));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, steps::one(d)));
        if resp.clicked() && (!out.trim().is_empty() || !d.pics.is_empty()) {
            if self.open.contains(key) { self.open.remove(key) } else { self.open.insert(key.to_string()) };
        }
        if self.open.contains(key) {
            for (id, w, h) in &d.pics {
                let sid = key.split('/').next().unwrap_or("").to_string();
                let name = steps::pic_name(d);
                self.wide_pic(ui, format!("seen:{}", sid), &Att { id: id.clone(), name, kind: "picture".into(), pic: true, size: (*w, *h), ..Default::default() });
                ui.add_space(TIGHT);
            }
            // (where the picture stands, the word for it does not)
            let l: Vec<&str> = out.lines().filter(|x| d.pics.is_empty() || x.trim() != "[image]").take(80).collect();
            let l = l.join("\n");
            if l.trim().is_empty() {
                return;
            }
            let file = if d.failed || d.tool != "read" { "" } else { crate::ink::of_file(&d.on) };
            let of = if d.failed { "" } else if file.is_empty() { crate::ink::of_result(&l) } else { file };
            rich::code_as(ui, "What came back", of, &l);
        }
    }
    /// under the last answer
    fn under(&mut self, ui: &mut Ui, text: &str) {
        // (its icon stands where the text begins)
        let (r, resp) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
        let on = resp.is_pointer_button_down_on() || resp.hovered();
        icon(ui.painter(), Ic::Copy, pos2(r.left() + 9.0, r.center().y), 18.0, if on { TEXT() } else { MUTED() });
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Copy this answer"));
        if resp.clicked() {
            rich::copy(ui.ctx(), text);
        }
        if self.can_read() {
            let r = r.translate(vec2(38.0, 0.0));
            let b = ui.interact(r, ui.scope_id().with(("read", text.len())), Sense::click());
            let on = b.is_pointer_button_down_on() || b.hovered();
            icon(ui.painter(), Ic::Sound, r.center(), 19.0, if on { TEXT() } else { MUTED() });
            b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Read this answer aloud"));
            self.spots.borrow_mut().insert("read".into(), b.rect);
            if b.clicked() {
                self.read_out(text);
            }
        }
    }
    /// a page a model made, with the button that opens it
    pub(super) fn page_card(&mut self, ui: &mut Ui, whose: &str, id: &str, title: &str, n: u64, kind: &str) {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::click());
        let p = ui.painter().clone();
        p.rect_filled(r, BOX, if resp.is_pointer_button_down_on() { BG3() } else { BG2() });
        let b = Rect::from_min_size(r.min + vec2(12.0, 12.0), Vec2::splat(50.0));
        p.rect_filled(b, SMALL, over(BG2(), ACCENT(), 0.16));
        icon(&p, if kind == "html" || kind == "svg" { Ic::Page } else { Ic::File }, b.center(), 25.0, ACCENT());
        let key = format!("{}|{}|{}", whose, id, n);
        let coming = self.read.get(&key).is_some_and(|(whole, _)| !whole);
        let t = galley(&p, if coming { "Opening" } else { "Open" }, strong(15.0), TEXT(), 90.0);
        let o = Rect::from_min_size(pos2(r.right() - STEP - t.size().x - 36.0, r.center().y - 20.0), vec2(t.size().x + 36.0, 40.0));
        p.rect_filled(o, half(o), if resp.is_pointer_button_down_on() { LINE() } else { BG3() });
        p.galley(o.center() - t.size() / 2.0, t, if coming { MUTED() } else { TEXT() });
        let w = o.left() - b.right() - 24.0;
        let l = rich::line(&p, title, strong(16.0), TEXT(), w);
        l.paint(&p, pos2(b.right() + 12.0, r.center().y - 2.0 - l.size().y));
        let l = rich::line(&p, "Weave", sans(13.5), MUTED(), w);
        l.paint(&p, pos2(b.right() + 12.0, r.center().y + 2.0));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open the weave {}", title)));
        self.spots.borrow_mut().insert("open page".into(), o);
        if resp.clicked() && !coming {
            self.open_page(whose, id, n, title);
        }
    }

    // ---------------------------------------------------------------- opening a page
    /// `whose`: "sid:<chat>" or "pid:<project>"; `n`: which version, 0 = the newest
    pub(super) fn open_page(&mut self, whose: &str, id: &str, n: u64, title: &str) {
        let key = format!("{}|{}|{}", whose, id, n);
        if n > 0 && self.read.get(&key).is_some_and(|(whole, _)| *whole) {
            return self.show_page(&key);
        }
        if self.read.len() >= 6 {
            let here = if let Screen::Read(k) = &self.screen { k.clone() } else { String::new() };
            self.read.retain(|k, _| *k == here);
        }
        self.read.insert(key.clone(), (false, Coming { text: String::new(), title: title.into(), html: false }));
        self.page_ask(&key, 0);
    }
    fn page_ask(&self, key: &str, at: usize) {
        let l: Vec<&str> = key.splitn(3, '|').collect();
        let [whose, id, n] = l[..] else { return };
        let mut a = files::target(whose);
        a["id"] = json!(id);
        a["n"] = json!(n.parse::<u64>().unwrap_or(0));
        a["at"] = json!(at);
        self.net.call(&format!("page:{}", key), "page", a);
    }
    pub(super) fn on_page(&mut self, key: &str, r: Result<Value, String>) {
        let Some((whole, c)) = self.read.get_mut(key) else { return };
        if *whole {
            return;
        }
        let fail = |me: &mut PhoneApp, e: String| {
            me.read.remove(key);
            // (its own page says it, with a way to try again)
            if me.screen == Screen::Read(key.into()) {
                me.errors.insert(format!("page:{}", key), e);
            } else {
                me.toast(e, false);
            }
        };
        let v = match r {
            Ok(v) => v,
            Err(e) => return fail(self, e),
        };
        if !s(&v, "title").is_empty() {
            c.title = s(&v, "title").into();
        }
        c.html = s(&v, "kind") == "html";
        if !c.html {
            c.text = s(&v, "text").into();
            if v["more"] == json!(true) {
                c.text.push_str("\n\n(The rest of this weave is on the PC.)");
            }
            *whole = true;
            return self.show_page(key);
        }
        let (at, of) = (v["at"].as_u64().unwrap_or(0) as usize, v["of"].as_u64().unwrap_or(0) as usize);
        let piece = s(&v, "text");
        if at != c.text.len() || piece.is_empty() || c.text.len() + piece.len() > of || of > 64_000_000 {
            return fail(self, "The weave did not arrive completely. Open it again.".into());
        }
        c.text.push_str(piece);
        if c.text.len() < of {
            let n = c.text.len();
            return self.page_ask(key, n);
        }
        if sum(&c.text) != s(&v, "sum") {
            return fail(self, "The weave did not arrive completely. Open it again.".into());
        }
        *whole = true;
        self.show_page(key);
    }
    fn show_page(&mut self, key: &str) {
        let Some((_, c)) = self.read.get(key) else { return };
        if !c.html {
            return self.go(Screen::Read(key.into()));
        }
        // its own window, shut off from the internet (platform.rs)
        if let Err(e) = self.plat.open_page(&c.title, &c.text) {
            self.toast(e, false);
        }
        // (the newest version may be another one the next time)
        if key.ends_with("|0") {
            self.read.remove(key);
        }
        // a page that was opened is not new any more
        self.net.call("projects", "projects", json!({}));
        if matches!(self.screen, Screen::Pages(_)) {
            self.load();
        }
    }
    pub(super) fn read_page(&mut self, ui: &mut Ui, key: &str) {
        match self.read.get(key) {
            Some((true, c)) => markdown(ui, &c.text, TEXT()),
            _ => self.loading(ui, &format!("page:{}", key)),
        }
    }
}

fn rot(v: Vec2, a: f32) -> Vec2 {
    vec2(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos())
}
/// the first 16 letters of a text's sha256, as the PC writes it
fn sum(t: &str) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(t.as_bytes()).iter().take(8).map(|b| format!("{:02x}", b)).collect()
}
/// where an answer from the web has its facts
fn sources(ui: &mut Ui, l: &[(String, String, String)]) {
    ui.add_space(TIGHT);
    heading(ui, "Sources");
    for (i, (title, url, words)) in l.iter().enumerate() {
        let w = ui.available_width();
        let p = ui.painter().clone();
        let q = (!words.is_empty()).then(|| rich::block(&p, &one_line(words, 180), sans(14.0), MUTED(), w - 32.0));
        let h = 54.0 + q.as_ref().map_or(0.0, |q| q.size().y + 4.0);
        let (r, resp) = row(ui, h, BG2());
        let g = rich::line(&p, &format!("{}. {}", i + 1, if title.is_empty() { host(url) } else { title }), strong(15.0), ACCENT(), w - 32.0);
        g.paint(&p, r.min + vec2(16.0, 9.0));
        rich::line(&p, host(url), sans(13.0), MUTED(), w - 32.0).paint(&p, r.min + vec2(16.0, 29.0));
        if let Some(q) = q {
            q.paint(&p, r.min + vec2(16.0, 49.0));
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, title));
        if resp.clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_and_hosts() {
        // (sha256 of "abc", as every book on it has it)
        assert_eq!(sum("abc"), "ba7816bf8f01cfea");
        assert_eq!(host("https://www.example.com/a/b?c"), "example.com");
        assert_eq!((level("xhigh").as_str(), level("low").as_str(), short_model("Claude Opus 5.6")), ("Extra", "Low", "Opus 5.6"));
    }
}
