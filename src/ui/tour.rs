// The tutorial in the window itself: one thing is lit, everything else is a little darker, and a card beside it says in two sentences what it
// is and what to do. It goes on when the person did it. The pages, buttons and settings are the real ones; the practice project and the model
// that plays its team are in practice.rs, what is shown and said in toursteps.rs. It never presses anything for the person.
use super::theme::*;
use super::toursteps::{CHAPTERS, Go, NEWS, Step};
use super::uitest::{self, probe, probe_at};
use super::{App, pickui::Fly};
use crate::practice;
use crate::util::{read_json, str_of, write_json};
use eframe::egui::{self, Area, Id, Order, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Instant;

/// the chapter of what is new
const NEW: usize = usize::MAX;
const CARD: f32 = 304.0;

#[derive(Default)]
pub struct TourUi {
    /// "Would you like to be shown around?", and what is asked about
    ask: Option<Ask>,
    asked: bool,
    never: bool,
    /// "I don't write code", ticked in that question (nocode.rs)
    nocode: Option<bool>,
    /// the chapters with their ticks
    map: bool,
    run: Option<Run>,
    /// what was seen and where it was left (state\tour.json)
    saved: Option<Value>,
    pub(super) chat: Option<String>,
    pub(super) lead: Option<String>,
    pub(super) chain: Option<String>,
    /// where the person's next chat would have begun, and with which model: theirs again at the end
    pub(super) own: Option<(String, Option<String>, super::pickui::Next)>,
    /// the Setup page shows its choices, though everything is set up already: the steps are about choosing
    pub(super) form: bool,
    /// a card of the practice chat was on the screen
    pub(super) seen_card: bool,
    /// the last press into the light, and the last key
    pub(super) pressed: Option<String>,
    pub(super) typed: Option<Instant>,
    /// what this PC does not have, so that it was passed over
    pub(super) missed: Vec<&'static str>,
}
#[derive(Clone, Copy, PartialEq)]
enum Ask {
    All,
    News,
}
struct Run {
    ch: usize,
    st: usize,
    since: Instant,
    /// its page was opened and its things are ready
    ready: bool,
    /// this chapter alone
    one: bool,
    /// since when the lit thing is not there
    dark: Option<Instant>,
    /// where the light was
    was: Option<Rect>,
    /// 1, or -1 after Back
    way: isize,
    /// it had been done when it was come back to: with Next then
    known: bool,
}

/// `project`: the practice project is there. (What is new is shown without it too, but nothing that stands on a project's pages)
fn steps(ch: usize, seen: &str, project: bool) -> Vec<&'static Step> {
    match CHAPTERS.get(ch) {
        Some(c) => c.steps.iter().collect(),
        None => NEWS.iter().filter(|n| n.0 > seen).flat_map(|n| n.1).filter(|s| project || !matches!(s.go, Go::Proj(_))).collect(),
    }
}
fn newest() -> &'static str {
    NEWS.last().map(|n| n.0).unwrap_or("")
}
/// a box in the middle; true: closed with Esc or a press beside it
pub(super) fn dialog(ctx: &egui::Context, id: &str, w: f32, add: impl FnOnce(&mut egui::Ui)) -> bool {
    let r = egui::Modal::new(Id::new(id)).backdrop_color(dim(110)).frame(super::dialog_frame()).show(ctx, |ui| {
        ui.set_width(w.min(ctx.content_rect().width() - 60.0));
        add(ui);
    });
    r.should_close()
}
/// the first of the named things that is on the screen. "a|b": b where there is no a; "a+b": both in one light; "a:*": all that begin
/// so; "a:": the topmost of them
fn lit(at: &str) -> Option<(String, Rect)> {
    let all = |v: Vec<(String, Rect)>| v.into_iter().reduce(|a, b| (a.0, a.1.union(b.1)));
    let one = |k: &str| match (k.strip_suffix('*'), k.ends_with(':')) {
        (Some(k), _) => all(uitest::probe_keys(k)),
        (_, true) => uitest::probe_keys(k).into_iter().min_by(|a, b| a.1.top().total_cmp(&b.1.top())),
        _ => uitest::probe_rect(k).map(|r| (k.to_string(), r)),
    };
    at.split('|').filter(|k| !k.is_empty()).find_map(|k| k.split('+').map(one).collect::<Option<Vec<_>>>().and_then(all))
}
/// everything of `all` but a window with round corners in it, laid out so that no point is covered twice (it is half see-through)
fn around(all: Rect, l: Rect, round: f32, c: egui::Color32) -> egui::Mesh {
    let mut m = egui::Mesh::default();
    let r = round.min(l.width() / 2.0).min(l.height() / 2.0);
    for (a, b) in [(all.min, pos2(all.right(), l.top())), (pos2(all.left(), l.bottom()), all.max), (pos2(all.left(), l.top()), l.left_bottom()), (l.right_top(), pos2(all.right(), l.bottom()))] {
        let x = Rect::from_min_max(a, b);
        if x.is_positive() {
            m.add_colored_rect(x, c);
        }
    }
    for (q, sx, sy) in [(l.min, 1.0, 1.0), (l.right_top(), -1.0, 1.0), (l.max, -1.0, -1.0), (l.left_bottom(), 1.0, -1.0)] {
        let (o, first) = (q + vec2(sx * r, sy * r), m.vertices.len() as u32);
        m.colored_vertex(q, c);
        for i in 0..=8 {
            let w = i as f32 / 8.0 * std::f32::consts::FRAC_PI_2;
            m.colored_vertex(o - vec2(sx * r * w.cos(), sy * r * w.sin()), c);
        }
        (1..=8).for_each(|i| m.add_triangle(first, first + i, first + i + 1));
    }
    m
}
/// where the card goes: beside the light, where it fits; over it in the corner when the light is the whole page
fn beside(all: Rect, light: Rect, size: egui::Vec2) -> egui::Pos2 {
    const OFF: f32 = 14.0;
    let in_y = |y: f32| y.clamp(all.top(), (all.bottom() - size.y).max(all.top()));
    let in_x = |x: f32| x.clamp(all.left(), (all.right() - size.x).max(all.left()));
    if light.right() + OFF + size.x <= all.right() {
        pos2(light.right() + OFF, in_y(light.center().y - size.y / 2.0))
    } else if light.left() - OFF - size.x >= all.left() {
        pos2(light.left() - OFF - size.x, in_y(light.center().y - size.y / 2.0))
    } else if light.bottom() + OFF + size.y <= all.bottom() {
        pos2(in_x(light.center().x - size.x / 2.0), light.bottom() + OFF)
    } else if light.top() - OFF - size.y >= all.top() {
        pos2(in_x(light.center().x - size.x / 2.0), light.top() - OFF - size.y)
    } else {
        // (no side has room for all of it: where it covers least; in the corner when that is the same everywhere)
        let c = light.center() - size / 2.0;
        let at = [(all.right() - size.x, all.bottom() - size.y), (all.left(), in_y(c.y)), (all.right() - size.x, in_y(c.y)), (in_x(c.x), all.top()), (in_x(c.x), all.bottom() - size.y)];
        let over = |p: &egui::Pos2| {
            let r = light.intersect(Rect::from_min_size(*p, size));
            if r.is_positive() { r.area() } else { 0.0 }
        };
        at.map(|(x, y)| pos2(x, y)).into_iter().min_by(|a, b| over(a).total_cmp(&over(b))).unwrap()
    }
}

impl App {
    fn tour_path(&self) -> PathBuf {
        self.be.cfg.state_dir.join("tour.json")
    }
    fn tour_saved_mut(&mut self) -> &mut Value {
        let p = self.tour_path();
        self.tour.saved.get_or_insert_with(|| read_json(&p).filter(|v| v.is_object()).unwrap_or(json!({})))
    }
    fn tour_keep(&mut self, k: &str, v: Value) {
        self.tour_saved_mut()[k] = v;
        let _ = write_json(&self.tour_path(), self.tour.saved.as_ref().unwrap());
    }
    pub(super) fn tour_on(&self) -> bool {
        self.tour.run.is_some()
    }
    /// (tests) where it is, what is lit, how many chapters are ticked; the first start; and past a step that hangs
    pub(super) fn tour_at(&self) -> Option<(usize, usize)> {
        self.tour.run.as_ref().map(|r| (r.ch, r.st))
    }
    pub(super) fn tour_light(&self) -> Option<(String, Rect)> {
        let (ch, st) = self.tour_at()?;
        lit(CHAPTERS.get(ch)?.steps.get(st)?.at)
    }
    pub(super) fn tour_done(&self) -> usize {
        self.tour.saved.as_ref().and_then(|s| s["done"].as_array()).map(|d| d.len()).unwrap_or(0)
    }
    pub(super) fn tour_test_first(&mut self) {
        (self.tour.saved, self.tour.ask) = (Some(json!({})), Some(Ask::All));
    }
    /// (for the guide's picture: one step of a chapter, and away again)
    pub(super) fn tour_test_at(&mut self, id: &str, st: usize) {
        self.tour_begin(CHAPTERS.iter().position(|c| c.id == id).unwrap_or(0), true);
        self.tour_go(st as isize);
    }
    pub(super) fn tour_test_no(&mut self) {
        (self.tour.ask, self.tour.map) = (None, false);
    }
    pub(super) fn tour_test_skip(&mut self) {
        self.tour_go(1);
    }
    /// from More, and from the map
    pub(super) fn tour_map(&mut self) {
        self.pick.open = None;
        self.tour.map = true;
    }
    /// the question of the first start, and the one after an update. Not in a test, unless it is about this
    fn tour_question(&mut self) {
        if self.tour.asked || !self.hello || self.tour.run.is_some() {
            return;
        }
        self.tour.asked = true;
        // (a tutorial that Vabrik was closed in left its model behind)
        self.be.practice_off();
        if self.be.cfg.test_mode && std::env::var_os("QD_UITEST_TOUR").is_none_or(|v| v != "ask") {
            return;
        }
        let s = self.tour_saved_mut().clone();
        if s["off"] == json!(true) {
            return;
        }
        let begun = s["done"].as_array().is_some_and(|d| !d.is_empty()) || s["no"] == json!(true);
        self.tour.ask = match (begun, str_of(&s, "news") < newest()) {
            (false, _) => Some(Ask::All),
            (true, true) => Some(Ask::News),
            _ => None,
        };
    }
    fn tour_begin(&mut self, ch: usize, one: bool) {
        self.tour.ask = None;
        self.tour.map = false;
        uitest::enable_probes();
        if ch != NEW {
            if let Err(e) = self.be.practice_on() {
                self.alert = Some(e);
                return;
            }
        }
        if self.tour.own.is_none() {
            self.tour.own = Some((self.folder.clone(), self.pick.kept.clone(), self.pick.next.clone()));
            // (what stands in the message box, and its files, wait until the tutorial is over: it writes in that box and sends)
            self.drafts_tour();
        }
        let mut ch = ch;
        // (what works in the practice project needs one)
        if CHAPTERS.get(ch).is_some_and(|c| c.project) && self.be.practice_project().is_none() {
            ch = CHAPTERS.iter().position(|c| c.id == "team").unwrap_or(0);
        }
        self.tour.run = Some(Run { ch, st: 0, since: Instant::now(), ready: false, one, dark: None, was: None, way: 1, known: false });
    }
    /// the end, wherever it is; the practice project stays until the person deletes it
    pub(super) fn tour_end(&mut self) {
        self.tour.run = None;
        self.be.practice_off();
        if let Some(own) = self.tour.own.take() {
            (self.folder, self.pick.kept, self.pick.next) = own;
            self.place_back();
            self.place_keep();
            self.drafts_toured();
        }
        self.tour.form = false;
        if self.ut.is_none() {
            uitest::disable_probes();
        }
        self.pick.open = None;
    }
    fn tour_go(&mut self, n: isize) {
        let seen = str_of(self.tour_saved_mut(), "news").to_string();
        let project = self.be.practice_project().is_some();
        let Some(r) = self.tour.run.as_mut() else { return };
        let len = steps(r.ch, &seen, project).len() as isize;
        let to = r.st as isize + n;
        (r.ready, r.since, r.dark, r.way) = (false, Instant::now(), None, if to < 0 { 1 } else { n });
        self.tour.pressed = None;
        if to < 0 {
            r.st = 0;
        } else if to < len {
            r.st = to as usize;
        } else if r.ch == NEW {
            self.tour_keep("news", json!(newest()));
            self.tour_end();
        } else {
            let (ch, one) = (r.ch, r.one);
            let mut d = self.tour_saved_mut()["done"].as_array().cloned().unwrap_or_default();
            let id = json!(CHAPTERS[ch].id);
            if !d.contains(&id) {
                d.push(id);
            }
            self.tour_keep("done", Value::Array(d));
            self.tour_keep("news", json!(newest()));
            if one || ch + 1 >= CHAPTERS.len() {
                self.tour_end();
                self.start_page();
                self.tour.map = true;
            } else {
                let r = self.tour.run.as_mut().unwrap();
                (r.ch, r.st) = (ch + 1, 0);
            }
        }
    }
    fn tour_page(&mut self, go: Go) {
        if go == Go::Stay {
            return;
        }
        self.pages_away();
        (self.pj.upd.open, self.pj.setup.open, self.desk.pal, self.pick.open) = (false, false, None, None);
        if go != Go::NewProject {
            self.pj.dlg = None;
        }
        self.side_open = false;
        let to = |s: &mut Self, id: Option<String>| match id {
            Some(id) => {
                if s.cur.as_deref() != Some(&id) {
                    s.select(&id);
                }
            }
            None => s.start_page(),
        };
        match go {
            Go::Stay => {}
            Go::Start => {
                self.start_page();
                self.side_open = true;
            }
            Go::Chat => to(self, self.tour.chat.clone()),
            Go::Chain => to(self, self.tour.chain.clone()),
            Go::Lead => match self.tour.lead.clone() {
                Some(id) => to(self, Some(id)),
                None => {
                    self.start_page();
                    self.pick.place = self.be.practice_project();
                }
            },
            Go::Fly(f) => {
                self.start_page();
                if f == Fly::Add {
                    self.choose("local", practice::CARD);
                    self.folder = self.be.practice_folder().to_string_lossy().into_owned();
                }
                self.side_open = f == Fly::Foot;
                self.pick.open = Some(f);
            }
            Go::Proj(t) => {
                if let Some(pid) = self.be.practice_project() {
                    self.select(&pid);
                    self.open_tab(&pid, t);
                }
            }
            Go::ForYou => self.open_inbox(),
            Go::Research => self.research_open(),
            Go::Updates => self.updates_open(),
            Go::Own => self.own_open(),
            Go::Setup => {
                self.setup_open();
                self.tour.form = true;
            }
            Go::Service => {
                self.svc_open("");
                self.svc_choose("deepseek");
            }
            Go::Bring => self.bring_open(),
            Go::Notes => self.notes_open(0),
            Go::Timed => self.timed_open(),
            Go::Hooks => self.hooks_open(),
            Go::Connect => self.connect_open(),
            Go::Plug => self.plug_open(),
            Go::Weaves => self.weaves_open(),
            Go::Pcs => self.nodes_open(),
            Go::Set(p) => self.set_open(p),
            Go::Model => {
                self.set_open("models");
                self.set_first_model();
            }
            Go::NewProject => {
                self.start_page();
                self.open_dialog(false);
            }
            Go::Search => {
                self.start_page();
                self.palette_toggle();
            }
            Go::Max => self.max_open(),
        }
        // (what a step shows may stand behind "More options")
        self.set_unfold();
    }
    /// what was begun in the tutorial: its chat, the architect's, its chain
    fn tour_watch(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Key { .. }))) {
            self.tour.typed = Some(Instant::now());
        }
        if let Some(c) = self.cur.clone() {
            let row = self.sessions.iter().find(|r| str_of(r, "id") == c);
            let ours = self.convs.get(&c).is_some_and(|v| v.working);
            if self.chains.contains_key(&c) {
                self.tour.chain = Some(c);
            } else if ours && self.tour.run.as_ref().is_some_and(|r| r.ch == 0) && self.tour.chat.is_none() {
                // (told apart later, when the practice project is deleted)
                let mut l = self.tour_saved_mut()["chats"].as_array().cloned().unwrap_or_default();
                l.push(json!(c));
                self.tour_keep("chats", json!(l));
                self.tour.chat = Some(c);
            } else if row.is_some_and(|r| self.be.practice_project().is_some_and(|p| str_of(r, "project") == p)) {
                self.tour.lead = Some(c);
            }
        }
        if self.desk.cards.iter().any(|c| Some(&c.sid) == self.tour.chat.as_ref()) {
            self.tour.seen_card = true;
        }
        // the roles that are added play with the practice model
        if let Some(d) = self.be.practice_project().and_then(|p| self.pj.drafts.get_mut(&p)) {
            for r in d.iter_mut().filter(|r| r["model"]["id"] != json!(practice::CARD)) {
                r["model"] = json!({"provider": "local", "id": practice::CARD});
            }
        }
    }

    pub(super) fn tour_tick(&mut self, ctx: &egui::Context) {
        self.tour_question();
        if let Some(a) = self.tour.ask {
            self.tour_ask(ctx, a);
        }
        if self.tour.map {
            self.tour_chapters(ctx);
        }
        if self.tour.run.is_some() {
            self.tour_watch(ctx);
            self.tour_step(ctx);
        }
    }
    fn tour_step(&mut self, ctx: &egui::Context) {
        let seen = str_of(self.tour_saved_mut(), "news").to_string();
        let Some((ch, st, ready, since)) = self.tour.run.as_ref().map(|r| (r.ch, r.st, r.ready, r.since)) else { return };
        let all = steps(ch, &seen, self.be.practice_project().is_some());
        let Some(s) = all.get(st).copied() else { return self.tour_go(1) };
        if !ready {
            self.tour_page(s.go);
            if let Some(b) = s.begin {
                b(self);
            }
            let there = s.until.is_some_and(|f| f(self));
            let Some(r) = self.tour.run.as_mut() else { return };
            (r.ready, r.known) = (true, r.way < 0 && there);
            ctx.request_repaint();
        }
        let known = self.tour.run.as_ref().is_some_and(|r| r.known);
        // (a page fills the box of a new project only when it is open)
        if s.go == Go::NewProject && self.pj.dlg.as_ref().is_some_and(|d| d.name.is_empty() && !d.busy) {
            if let Some(b) = s.begin {
                b(self);
            }
        }
        // (it goes on at the end of this frame: one without the dim would flicker)
        let mut go = isize::from(!known && s.until.is_some_and(|f| f(self)) && since.elapsed().as_millis() > 250);
        // a panel over the message box closes with a press beside it; the card is beside it
        if let Go::Fly(f) = s.go {
            if self.pick.open.is_none() && (s.until.is_none() || self.tour.pressed.is_none()) {
                self.pick.open = Some(f);
            }
        }
        let whole = ctx.content_rect();
        // (in the first moment what is known is still the page before)
        let light = if ready { lit(s.at) } else { None };
        // what is only shown and is not on this PC (model mode, say) is passed over; a page that still looks something up gets its time
        let wait = if self.pj.upd.loading || self.pj.upd.busy { 15_000 } else { 1200 };
        if s.until.is_none() && !s.at.is_empty() && self.tour.run.as_ref().is_some_and(|r| r.dark.is_some_and(|d| d.elapsed().as_millis() > wait)) {
            self.tour.missed.push(s.at);
            go = self.tour.run.as_ref().map_or(1, |r| r.way);
        }
        let r = self.tour.run.as_mut().unwrap();
        match &light {
            Some((k, l)) => {
                r.dark = None;
                // out of sight in a long page: it comes into view
                if !whole.shrink(4.0).contains(l.center()) {
                    uitest::scroll_to(k, egui::Align::Center);
                }
            }
            None => {
                r.dark.get_or_insert_with(Instant::now);
                // (the list of commands is there while the box has the keys)
                self.focus_msg |= s.at == "slashes";
                if let Some(k) = s.at.split(['|', '+']).next().filter(|k| !k.is_empty() && !k.ends_with(':')) {
                    uitest::scroll_to(k, egui::Align::Center);
                }
            }
        }
        let gone = r.dark.is_some_and(|d| d.elapsed().as_millis() > 900);
        let hole = light.as_ref().map(|(_, l)| l.expand(5.0).intersect(whole.shrink(2.0))).or(r.was.filter(|_| !gone));
        r.was = hole;
        self.tour_dim(ctx, hole);
        if let (Some((k, l)), true) = (&light, ctx.input(|i| i.pointer.primary_released())) {
            if ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| l.contains(p)) {
                self.tour.pressed = Some(k.clone());
            }
        }
        if !self.tour_card(ctx, s, hole, st, all.len(), known) && go != 0 {
            self.tour_go(go);
            ctx.request_repaint();
        }
        // (what it waits for can happen without a press here)
        ctx.request_repaint_after(std::time::Duration::from_millis(if light.is_none() { 60 } else { 200 }));
    }
    /// everything but the light: darker, and not to be pressed
    fn tour_dim(&self, ctx: &egui::Context, hole: Option<Rect>) {
        let whole = ctx.content_rect();
        //
        let shade = dim(if ctx.global_style().visuals.dark_mode { 95 } else { 190 });
        let on = Id::new("tour-dim");
        let t = |k: &str, v: f32| ctx.animate_value_with_time(on.with(k), v, ctx.global_style().animation_time * 1.5);
        let l = hole.unwrap_or(Rect::from_center_size(whole.center(), vec2(0.0, 0.0)));
        let l = Rect::from_min_max(pos2(t("x0", l.left()), t("y0", l.top())), pos2(t("x1", l.right()), t("y1", l.bottom())));
        let l = egui::emath::GuiRounding::round_to_pixels(l, ctx.pixels_per_point());
        let four = [
            Rect::from_min_max(whole.min, pos2(whole.right(), l.top())),
            Rect::from_min_max(pos2(whole.left(), l.bottom()), whole.max),
            Rect::from_min_max(pos2(whole.left(), l.top()), pos2(l.left(), l.bottom())),
            Rect::from_min_max(pos2(l.right(), l.top()), pos2(whole.right(), l.bottom())),
        ];
        // (all four in every frame, also an empty one, and the card after them: layers that all want to be on top keep the order they came
        // in, and one that came late lay over the card and took the presses on "Next". No panel of the pages is as high as these)
        for (i, r) in four.into_iter().enumerate() {
            let a = Area::new(on.with(i)).order(Order::Tooltip).fade_in(false).constrain(false).fixed_pos(r.min).show(ctx, |ui| {
                ui.allocate_exact_size(r.size().max(vec2(0.0, 0.0)), Sense::click_and_drag());
            });
            ctx.move_to_top(a.response.layer_id);
        }
        let p = ctx.layer_painter(egui::LayerId::new(Order::Tooltip, on.with("shade")));
        ctx.move_to_top(p.layer_id());
        if hole.is_none() {
            p.rect_filled(whole, 0.0, shade);
            return;
        }
        p.add(around(whole, l, ROUND, shade));
        p.rect_stroke(l, ROUND, Stroke::new(2.0, ACCENT()), StrokeKind::Middle);
    }
    /// true: a button of it was pressed
    fn tour_card(&mut self, ctx: &egui::Context, s: &Step, hole: Option<Rect>, st: usize, of: usize, known: bool) -> bool {
        let whole = ctx.content_rect().shrink(14.0);
        let id = Id::new("tour-card");
        let size = ctx.data(|d| d.get_temp::<egui::Vec2>(id)).unwrap_or(vec2(CARD + 2.0 * WIDE, 150.0));
        let at = match hole {
            Some(h) => beside(whole, h, size),
            None => pos2(whole.center().x - size.x / 2.0, whole.bottom() - size.y),
        };
        let t = |k: &str, v: f32| ctx.animate_value_with_time(id.with(k), v, ctx.global_style().animation_time * 1.5);
        let at = pos2(t("x", at.x), t("y", at.y));
        let ch = self.tour.run.as_ref().map(|r| r.ch).unwrap_or(0);
        let name = CHAPTERS.get(ch).map(|c| c.name).unwrap_or("What is new");
        let (mut go, mut end) = (0, false);
        let a = Area::new(id).order(Order::Tooltip).fade_in(false).constrain(false).fixed_pos(at).show(ctx, |ui| {
            let f = egui::Frame::new().fill(BG2()).stroke(Stroke::new(1.0, MENU_HOVER())).corner_radius(SHEET).inner_margin(pad(WIDE, GAP));
            f.shadow(egui::epaint::Shadow { offset: [0, 12], blur: 36, spread: 0, color: dim(120) }).show(ui, |ui| {
                ui.set_width(CARD);
                ui.spacing_mut().item_spacing.y = TIGHT;
                muted(ui, format!("{}, {} of {}", name, st + 1, of), 12.5);
                ui.label(RichText::new(s.name).font(display(18.0)).color(TEXT()));
                ui.add(egui::Label::new(RichText::new(s.say).font(sans(14.0)).color(TEXT())).wrap());
                ui.add_space(TIGHT);
                ui.horizontal(|ui| {
                    if s.until.is_none() || known {
                        let last = st + 1 == of && (self.tour.run.as_ref().is_some_and(|r| r.one) || ch == NEW || ch + 1 == CHAPTERS.len());
                        let b = primary(ui, true, if last { "Done" } else { "Next" });
                        probe("tour:next", &b);
                        if b.clicked() {
                            go = 1;
                        }
                    } else {
                        let b = button(ui, true, "Skip this");
                        probe("tour:skip", &b);
                        if b.clicked() {
                            go = 1;
                        }
                    }
                    if st > 0 {
                        let b = button(ui, true, "Back");
                        probe("tour:back", &b);
                        if b.clicked() {
                            go = -1;
                        }
                    }
                    let b = button(ui, true, "End");
                    probe("tour:end", &b);
                    if b.clicked() {
                        end = true;
                    }
                });
            });
        });
        ctx.move_to_top(a.response.layer_id);
        let now = a.response.rect.size();
        if (now - size).length() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(id, now));
            ctx.request_repaint();
        }
        probe_at("tour:card", a.response.rect);
        if end {
            self.tour_end();
        } else if go != 0 {
            self.tour_go(go);
            ctx.request_repaint();
        }
        end || go != 0
    }
    fn tour_ask(&mut self, ctx: &egui::Context, a: Ask) {
        let mut said = None;
        let r = dialog(ctx, "tour-ask", 420.0, |ui| {
            ui.label(RichText::new(if a == Ask::All { "Shall I show you around?" } else { "Vabrik has something new" }).font(display(22.0)).color(TEXT()));
            ui.add_space(TIGHT);
            let t = if a == Ask::All { "You set up a practice project with a team of models and see every page. It takes about 15 minutes, and you can stop at any time." } else { "A short tour shows it. It takes less than a minute." };
            ui.add(egui::Label::new(RichText::new(t).font(sans(14.0)).color(TEXT())).wrap());
            ui.add_space(GAP);
            if a == Ask::All {
                let mut on = self.tour.nocode.unwrap_or(self.nocode);
                let b = tick(ui, true, &mut on, "I don't write code");
                probe("tour:nocode", &b);
                self.tour.nocode = Some(on);
                muted(ui, "Vabrik then asks what you want to make, decides the technical part itself and shows no code. The Notes page says what else it changes, and switches it off.", 12.5);
                ui.add_space(TIGHT);
            }
            let b = tick(ui, true, &mut self.tour.never, "Don't show this again");
            probe("tour:never", &b);
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                let b = primary(ui, true, "Yes, show me");
                probe("tour:yes", &b);
                if b.clicked() {
                    said = Some(true);
                }
                let b = button(ui, true, "Not now");
                probe("tour:no", &b);
                if b.clicked() {
                    said = Some(false);
                }
            });
            ui.add_space(TIGHT);
            muted(ui, "It is always there: Settings, Updates and help.", 12.5);
        });
        if r {
            said = said.or(Some(false));
        }
        if let Some(yes) = said {
            self.tour.ask = None;
            if let Some(on) = self.tour.nocode.take().filter(|on| *on != self.nocode) {
                self.op(super::Op::Alert, move |be| be.mind_set("nocode", &json!(on)).map(|_| Value::Null));
            }
            if self.tour.never {
                self.tour_keep("off", json!(true));
            }
            if !yes && a == Ask::News {
                self.tour_keep("news", json!(newest()));
            }
            if yes {
                self.tour_begin(if a == Ask::All { 0 } else { NEW }, false);
            }
        }
    }
    /// every chapter with its tick; each can be started by itself
    fn tour_chapters(&mut self, ctx: &egui::Context) {
        let done: Vec<String> = self.tour_saved_mut()["done"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        let (mut go, mut close, mut wipe) = (None, false, false);
        let there = self.be.practice_project().is_some();
        let r = dialog(ctx, "tour-map", 480.0, |ui| {
            ui.label(RichText::new("Tutorial").font(display(22.0)).color(TEXT()));
            ui.add_space(TIGHT);
            let room = ctx.content_rect().height() - 200.0;
            egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, c) in CHAPTERS.iter().enumerate() {
                let seen = done.iter().any(|d| d == c.id);
                let r = super::homeui::item(ui, &format!("tour:ch:{}", c.id), if seen { (ic::CHECK, OK()) } else { (ic::PLAY, MUTED()) }, c.name, c.about, ("", MUTED()), false);
                if r.clicked() {
                    go = Some((i, true));
                }
            }
            });
            ui.add_space(GAP);
            ui.horizontal_wrapped(|ui| {
                let first = CHAPTERS.iter().position(|c| !done.iter().any(|d| d == c.id)).unwrap_or(0);
                let b = primary(ui, true, if done.is_empty() { "Start" } else if done.len() < CHAPTERS.len() { "Go on" } else { "Start again" });
                probe("tour:start", &b);
                if b.clicked() {
                    go = Some((first, false));
                }
                if there {
                    let b = button(ui, true, "Delete the practice project");
                    probe("tour:wipe", &b);
                    wipe = b.on_hover_text("With its chats, its plan and its folder").clicked();
                }
                let b = button(ui, true, "Close");
                probe("tour:close", &b);
                close |= b.clicked();
            });
        });
        if r || close {
            self.tour.map = false;
        }
        if wipe {
            (self.tour.chat, self.tour.lead, self.tour.chain) = (None, None, None);
            self.start_page();
            let chats: Vec<String> = self.tour_saved_mut()["chats"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
            self.tour_keep("chats", json!([]));
            let d = self.be.practice_folder();
            if std::path::Path::new(self.folder.trim()) == d {
                self.folder.clear();
                self.place_keep();
            }
            self.recent.retain(|r| std::path::Path::new(r) != d);
            self.op(super::Op::Alert, move |be| be.practice_remove(&chats).map(|_| Value::Null));
        }
        if let Some((i, one)) = go {
            self.tour_begin(i, one);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::projui::Tab;
    use super::super::toursteps::LONGEST;
    #[test]
    fn a_card_is_two_short_sentences_at_most() {
        for s in CHAPTERS.iter().flat_map(|c| c.steps).chain(NEWS.iter().flat_map(|n| n.1)) {
            let ends = s.say.trim_end_matches(['.', '?']).matches(['.', '?', '!']).count();
            assert!(s.say.chars().count() <= LONGEST && ends <= 2 && s.say.ends_with('.'), "{}: {} letters, {} sentences: {}", s.name, s.say.chars().count(), ends + 1, s.say);
            assert!(s.name.chars().count() <= 24 && !s.say.contains('\u{2014}'), "{}", s.name);
        }
    }
    /// the tutorial writes in the message box and sends from it
    #[test]
    fn what_was_written_before_the_tutorial_is_there_after_it() {
        let mut t = super::super::boxtest::start();
        t.chats(&["c1"]);
        t.app.select("c1");
        t.app.msg = "half a letter".into();
        t.app.tour_begin(0, false);
        assert!(t.app.msg.is_empty() && t.app.tour.run.is_some());
        t.app.start_page();
        t.app.msg = practice::FIRST.into();
        t.app.tour_end();
        assert_eq!(t.app.msg, "");
        t.app.select("c1");
        assert_eq!(t.app.msg, "half a letter");
    }
    #[test]
    fn what_is_new_needs_no_practice_project() {
        let all = steps(NEW, "", true);
        let l = steps(NEW, "", false);
        assert!(all.iter().any(|s| matches!(s.go, Go::Proj(_))) && !l.is_empty() && !l.iter().any(|s| matches!(s.go, Go::Proj(_))));
        assert_eq!(steps(0, "", false).len(), steps(0, "", true).len());
    }
    #[test]
    fn every_page_is_in_a_chapter() {
        let all: Vec<Go> = CHAPTERS.iter().flat_map(|c| c.steps).map(|s| s.go).collect();
        let tabs = [Tab::Home, Tab::Board, Tab::Queue, Tab::Timeline, Tab::Files, Tab::Pages, Tab::Git, Tab::Team, Tab::Memory, Tab::Rules, Tab::Settings, Tab::Records, Tab::Escalations, Tab::Sessions, Tab::Egress, Tab::Score];
        let rest = [Go::Start, Go::Chat, Go::Fly(Fly::Model), Go::Fly(Fly::Add), Go::Fly(Fly::Free), Go::Fly(Fly::Foot), Go::ForYou, Go::Research, Go::Setup, Go::Service, Go::Bring, Go::Notes, Go::Timed, Go::Hooks, Go::Connect, Go::Pcs, Go::Set("accounts"), Go::Set("models"), Go::Set("chats"), Go::Set("permissions"), Go::Set("look"), Go::Set("addons"), Go::Set("updates"), Go::NewProject, Go::Search, Go::Max, Go::Chain];
        for g in tabs.map(Go::Proj).into_iter().chain(rest).filter(|g| *g != Go::Max || crate::maxmode::HERE) {
            assert!(all.contains(&g), "no step shows {:?}", g);
        }
    }
    #[test]
    fn the_dim_covers_everything_once_but_the_light() {
        let (all, l) = (Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0)), Rect::from_min_size(pos2(100.0, 200.0), vec2(300.0, 40.0)));
        let m = around(all, l, 14.0, egui::Color32::BLACK);
        let area: f32 = m.indices.chunks(3).map(|t| {
            let [a, b, c] = [0, 1, 2].map(|i| m.vertices[t[i] as usize].pos);
            ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0
        }).sum();
        let light = l.area() - (4.0 - std::f32::consts::PI) * 14.0 * 14.0;
        assert!((area - (all.area() - light)).abs() < 6.0, "{} {}", area, all.area() - light);
        // (at the window's edge nothing is turned inside out)
        assert!(around(all, all, 14.0, egui::Color32::BLACK).indices.len() == 4 * 8 * 3);
    }
    #[test]
    fn the_card_stands_beside_the_light() {
        let all = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
        let size = vec2(330.0, 160.0);
        for l in [Rect::from_min_size(pos2(20.0, 20.0), vec2(200.0, 30.0)), Rect::from_min_size(pos2(760.0, 640.0), vec2(200.0, 40.0)), Rect::from_min_size(pos2(200.0, 300.0), vec2(600.0, 60.0)), Rect::from_min_size(pos2(200.0, 600.0), vec2(600.0, 60.0))] {
            let c = Rect::from_min_size(beside(all, l, size), size);
            assert!(all.contains_rect(c) && !c.intersects(l), "{:?} {:?}", l, c);
        }
        // (the light is the page: the card is in its corner)
        assert_eq!(beside(all, all, size) + size, all.max);
    }
}
