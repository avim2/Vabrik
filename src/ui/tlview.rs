// The project's Timeline tab. An overview strip of
// the whole run with a draggable, resizable window (the brush); below it that window zoomed, one lane per role and copy,
// with labelled marks; a left rail with role filters, counts and the legend; a popover anchored to a clicked mark (or, on
// a wide window and the owner's toggle, a docked inspector, from variant 1); smooth zoom and pan; a playhead with play /
// pause and 1x-8x replay of the recorded run (a visual playback of the log, nothing is run again); live-following while
// the run goes on. The events come from timeline.rs (the project's log file, then "tl" events). Built for long runs:
// lanes, bars and marks are culled by time, and dense stretches are drawn as one glyph per pixel column (level of detail).
// Compare (variant 3, two runs on one axis) is not built: `TlMode` and `model_for` are where it would plug in.
use super::projui::{badge, Tab};
use super::theme::*;
use super::uitest::{probe, probe_at};
use super::{App, Op};
use crate::timeline::{self as tl, Bar, BuildOpts, Mk, Model};
use crate::util::{local_datetime_string, now_ms, str_of};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, UiBuilder, Vec2};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};

const RAIL_W: f32 = 172.0;
const OV_H: f32 = 96.0;
const LABEL_W: f32 = 158.0;
const INSPECTOR_W: f32 = 320.0;
/// the docked inspector is offered from this width of the timeline area
pub const DOCK_MIN_W: f32 = 1180.0;
pub const SPEEDS: [f32; 4] = [1.0, 2.0, 4.0, 8.0];

/// what the tab shows: one run (built), or two runs on one axis (variant 3, not built: the seam for it)
#[derive(Clone, Copy, PartialEq, Default)]
pub enum TlMode {
    #[default]
    Single,
    #[allow(dead_code)]
    Compare,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sel {
    /// a mark, by its line number in the log
    Mark(u64),
    /// a bar, by the line number of its event
    Span(u64),
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Drag {
    #[default]
    None,
    /// moving the brush: the time under the pointer when it was grabbed, relative to the window's start
    BrushMove(f64),
    BrushL,
    BrushR,
    /// a new brush from the time where the drag started
    BrushNew(f64),
    /// panning the zoomed lanes: the window when the drag started and the pointer's x then
    Pan(f64, f64, f32),
}

/// one project's log in the window
#[derive(Default)]
pub struct TlLog {
    pub events: Vec<Value>,
    pub max_n: u64,
    pub loaded: bool,
    pub loading: bool,
    /// it could not be read
    pub unread: bool,
    /// live lines that came while the file was being read
    pub pending: Vec<Value>,
    pub born: u64,
    pub model: Option<Model>,
    pub dirty: bool,
    pub built_at: f64,
    pub built_run: Option<Option<String>>,
    pub build_ms: f64,
    pub load_ms: f64,
}

/// the view of one project's timeline
#[derive(Clone)]
pub struct TlView {
    /// None: the latest run (until the owner picks); Some(None): every run; Some(Some(id)): that run
    pub run: Option<Option<String>>,
    pub t0: f64,
    pub t1: f64,
    /// where the window eases to
    pub g0: f64,
    pub g1: f64,
    pub hidden: HashSet<String>,
    pub sel: Option<Sel>,
    pub playing: bool,
    pub speed: f32,
    pub play_t: f64,
    pub follow: bool,
    pub drag: Drag,
    pub init: bool,
    pub vscroll: f32,
    /// single run now; compare (variant 3) would set this and build a second model on the same axis
    #[allow(dead_code)]
    pub mode: TlMode,
}
impl Default for TlView {
    fn default() -> Self {
        TlView { run: None, t0: 0.0, t1: 1.0, g0: 0.0, g1: 1.0, hidden: HashSet::new(), sel: None, playing: false, speed: 1.0, play_t: f64::MAX, follow: true, drag: Drag::None, init: false, vscroll: 0.0, mode: TlMode::Single }
    }
}

#[derive(Default)]
pub struct Perf {
    /// ms the timeline took to lay out and paint, per frame (the last 600)
    pub frames: VecDeque<f32>,
    /// primitives (bars, glyphs, bins, labels) drawn in the last frame
    pub prims: u32,
    pub max_prims: u32,
}
impl Perf {
    pub fn push(&mut self, ms: f32) {
        self.frames.push_back(ms);
        if self.frames.len() > 600 {
            self.frames.pop_front();
        }
    }
    /// (mean, p95, max) of the frames recorded
    pub fn stats(&self) -> (f32, f32, f32) {
        if self.frames.is_empty() {
            return (0.0, 0.0, 0.0);
        }
        let mut v: Vec<f32> = self.frames.iter().copied().collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        let p95 = v[((v.len() as f32 * 0.95) as usize).min(v.len() - 1)];
        (mean, p95, *v.last().unwrap())
    }
}

#[derive(Default)]
pub struct TlState {
    pub logs: HashMap<String, TlLog>,
    pub views: HashMap<String, TlView>,
    /// the owner's toggle: on a wide window the detail is docked on the right instead of a popover
    pub dock: bool,
    pub dock_loaded: bool,
    pub perf: Perf,
    /// the wall clock of the last drawn frame (replay and easing advance by real time, not by an estimate)
    pub last_time: f64,
}

/// what a click in the timeline asks the window to do
pub enum TlAct {
    /// the event with this number: to its place in the chat
    Spot(u64),
    Sub(String),
    Chat(String),
    Board(String),
    Tab(Tab),
}

#[derive(Clone, Copy)]
struct Ax {
    x0: f32,
    x1: f32,
    t0: f64,
    t1: f64,
}
impl Ax {
    fn x(&self, t: f64) -> f32 {
        self.x0 + (((t - self.t0) / (self.t1 - self.t0).max(1e-9)) as f32) * (self.x1 - self.x0)
    }
    fn t(&self, x: f32) -> f64 {
        self.t0 + (((x - self.x0) / (self.x1 - self.x0).max(1.0)) as f64) * (self.t1 - self.t0)
    }
}

// ---------------------------------------------------------------- drawing helpers (the mock's look)
fn pill(p: &Painter, r: Rect, fill: Color32, stroke: Color32) {
    let cr = r.height() / 2.0;
    p.rect_filled(r, cr, fill);
    p.rect_stroke(r, cr, Stroke::new(1.0, stroke), StrokeKind::Inside);
}
fn hatch(p: &Painter, r: Rect, c: Color32, step: f32) {
    if r.width() < 1.0 {
        return;
    }
    let cp = p.with_clip_rect(r.intersect(p.clip_rect()));
    let mut x = r.left() - r.height();
    let mut n = 0;
    while x < r.right() && n < 600 {
        cp.line_segment([Pos2::new(x, r.bottom()), Pos2::new(x + r.height(), r.top())], Stroke::new(1.0, c));
        x += step;
        n += 1;
    }
}
fn diamond(p: &Painter, c: Pos2, s: f32, fill: Color32, stroke: Stroke) {
    p.add(Shape::convex_polygon(vec![Pos2::new(c.x, c.y - s), Pos2::new(c.x + s, c.y), Pos2::new(c.x, c.y + s), Pos2::new(c.x - s, c.y)], fill, stroke));
}
fn tri(p: &Painter, c: Pos2, s: f32, fill: Color32) {
    p.add(Shape::convex_polygon(vec![Pos2::new(c.x, c.y - s), Pos2::new(c.x + s * 0.9, c.y + s * 0.7), Pos2::new(c.x - s * 0.9, c.y + s * 0.7)], fill, Stroke::NONE));
}
fn hexagon(p: &Painter, c: Pos2, s: f32, fill: Color32, stroke: Stroke) {
    let pts: Vec<Pos2> = (0..6)
        .map(|i| {
            let a = std::f32::consts::PI / 3.0 * i as f32 + std::f32::consts::PI / 6.0;
            Pos2::new(c.x + s * a.cos(), c.y + s * a.sin())
        })
        .collect();
    p.add(Shape::convex_polygon(pts, fill, stroke));
}
pub fn mark_color(k: Mk) -> Color32 {
    match k {
        Mk::Tool => PRE_TEXT(),
        Mk::Ask | Mk::Auto => WAIT(),
        Mk::Deny | Mk::Fail | Mk::Reject => BAD(),
        Mk::Send => ACCENT(),
        Mk::Pass | Mk::Verdict | Mk::Merge => OK(),
        Mk::Sign => WARN(),
    }
}
/// a mark's glyph centred at c, size s (the legend uses the same); `a` fades it (marks after the playhead)
pub fn glyph(p: &Painter, k: Mk, c: Pos2, s: f32, a: f32) {
    let col = alpha(mark_color(k), a);
    let bg = alpha(BG(), a);
    match k {
        Mk::Tool => {
            p.circle_filled(c, s * 0.42, col);
        }
        Mk::Ask => diamond(p, c, s * 0.75, col, Stroke::new(1.5, bg)),
        Mk::Auto => diamond(p, c, s * 0.7, bg, Stroke::new(1.5, col)),
        Mk::Deny => {
            diamond(p, c, s * 0.75, col, Stroke::new(1.5, bg));
            let d = s * 0.28;
            p.line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], Stroke::new(1.6, bg));
            p.line_segment([Pos2::new(c.x - d, c.y + d), Pos2::new(c.x + d, c.y - d)], Stroke::new(1.6, bg));
        }
        Mk::Send => tri(p, c, s * 0.72, col),
        Mk::Pass | Mk::Fail => {
            p.circle_filled(c, s * 0.62, col);
            if k == Mk::Pass {
                p.add(Shape::line(vec![Pos2::new(c.x - s * 0.3, c.y), Pos2::new(c.x - s * 0.08, c.y + s * 0.25), Pos2::new(c.x + s * 0.32, c.y - s * 0.25)], Stroke::new(1.6, bg)));
            } else {
                p.line_segment([Pos2::new(c.x - s * 0.25, c.y), Pos2::new(c.x + s * 0.25, c.y)], Stroke::new(1.8, bg));
            }
        }
        Mk::Verdict | Mk::Reject => {
            p.circle_stroke(c, s * 0.62, Stroke::new(2.0, col));
            p.circle_filled(c, s * 0.25, col);
        }
        Mk::Merge => hexagon(p, c, s * 0.75, col, Stroke::new(1.5, bg)),
        Mk::Sign => {
            p.line_segment([Pos2::new(c.x - s * 0.35, c.y + s * 0.7), Pos2::new(c.x - s * 0.35, c.y - s * 0.7)], Stroke::new(1.6, col));
            p.add(Shape::convex_polygon(vec![Pos2::new(c.x - s * 0.35, c.y - s * 0.7), Pos2::new(c.x + s * 0.55, c.y - s * 0.4), Pos2::new(c.x - s * 0.35, c.y - s * 0.05)], col, Stroke::NONE));
        }
    }
}
fn panel(p: &Painter, r: Rect) {
    p.rect_filled(r, SMALL, BG2());
    p.rect_stroke(r, SMALL, Stroke::new(1.0, LINE()), StrokeKind::Inside);
}
fn lane_color(l: &tl::Lane) -> Color32 {
    if l.sys {
        MUTED()
    } else if l.cloud {
        ACCENT()
    } else {
        OK()
    }
}
fn bar_name(b: Bar, cloud: bool) -> &'static str {
    match b {
        Bar::Work if cloud => "thinking (cloud)",
        Bar::Work => "working",
        Bar::Queue => "queued for a model",
        Bar::Wait => "waiting for you",
        Bar::Swap => "model swap",
        Bar::Loaded => "model loaded",
        Bar::MqQueue => "queued to merge",
        Bar::MqRun => "merging + tests",
    }
}
/// one bar between x0 and x1 at y..y+h in the mock's styles
fn draw_bar(p: &Painter, r: Rect, b: Bar, col: Color32, sys: bool, cloud: bool, fade: f32) {
    let cr = SMALL.min(r.height() / 2.0);
    let a = |x: f32| x * fade;
    match b {
        Bar::Work | Bar::MqRun | Bar::Loaded => {
            if cloud && b == Bar::Work {
                p.rect_filled(r, cr, alpha(col, a(0.22)));
                p.rect_stroke(r, cr, Stroke::new(1.0, alpha(col, a(0.6))), StrokeKind::Inside);
                if r.height() > 10.0 {
                    let dots = ((r.width() - 8.0) / 7.0).clamp(0.0, 400.0) as i32;
                    for i in 0..dots {
                        p.circle_filled(Pos2::new(r.left() + 6.0 + i as f32 * 7.0, r.center().y), 1.0, alpha(col, a(0.55)));
                    }
                }
                return;
            }
            let c = if b == Bar::MqRun { OK() } else if sys { IDLE_DOT() } else { col };
            p.rect_filled(r, cr, alpha(c, a(if sys && b == Bar::Loaded { 0.9 } else { 0.30 })));
            if r.height() > 10.0 && r.width() > 4.0 {
                p.rect_filled(Rect::from_min_size(Pos2::new(r.left() + cr, r.top()), Vec2::new((r.width() - 2.0 * cr).max(0.0), 2.0)), 0.0, alpha(c, a(0.85)));
            }
            p.rect_stroke(r, cr, Stroke::new(1.0, alpha(c, a(0.55))), StrokeKind::Inside);
        }
        Bar::Queue | Bar::MqQueue => {
            p.rect_filled(r, cr, alpha(MUTED(), a(0.06)));
            hatch(p, r.shrink(1.0), alpha(MUTED(), a(0.28)), 6.0);
            p.rect_stroke(r, cr, Stroke::new(1.0, alpha(MUTED(), a(0.35))), StrokeKind::Inside);
        }
        Bar::Wait => {
            p.rect_filled(r, cr, alpha(WAIT(), a(0.28)));
            p.rect_stroke(r, cr, Stroke::new(1.0, alpha(WAIT(), a(0.8))), StrokeKind::Inside);
        }
        Bar::Swap => {
            p.rect_filled(r, cr, alpha(WARN(), a(0.10)));
            hatch(p, r.shrink(1.0), alpha(WARN(), a(0.45)), 5.0);
            p.rect_stroke(r, cr, Stroke::new(1.0, alpha(WARN(), a(0.6))), StrokeKind::Inside);
        }
    }
}
/// how strong the parts of a bar are drawn in which its one only waited for its team (Lane::parts)
const PALE: f32 = 0.35;
fn bar_legend(p: &Painter, r: Rect, kind: u8) {
    match kind {
        0 => draw_bar(p, r, Bar::Work, OK(), false, false, 1.0),
        1 => draw_bar(p, r, Bar::Work, ACCENT(), false, true, 1.0),
        2 => draw_bar(p, r, Bar::Queue, MUTED(), false, false, 1.0),
        3 => draw_bar(p, r, Bar::Wait, WAIT(), false, false, 1.0),
        5 => draw_bar(p, r, Bar::Work, ACCENT(), false, true, PALE),
        _ => draw_bar(p, r, Bar::Swap, WARN(), true, false, 1.0),
    }
}
/// nice tick steps for a time ruler
fn steps_for(px_per_s: f64) -> (f64, f64) {
    const S: [f64; 24] = [0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0, 7200.0, 10800.0, 21600.0, 43200.0, 86400.0, 172800.0, 604800.0, 2592000.0];
    let label = S.iter().copied().find(|s| s * px_per_s >= 78.0).unwrap_or(2592000.0);
    let minor = S.iter().copied().filter(|s| *s < label && (label / s).fract().abs() < 1e-6).rev().find(|s| s * px_per_s >= 9.0).unwrap_or(label);
    (minor, label)
}
/// `at`: where the playhead stands, whose own label has the place there
fn ruler(p: &Painter, ax: &Ax, y: f32, total: f64, at: Option<f32>) {
    p.line_segment([Pos2::new(ax.x0, y + 18.0), Pos2::new(ax.x1, y + 18.0)], Stroke::new(1.0, LINE()));
    let pps = (ax.x1 - ax.x0) as f64 / (ax.t1 - ax.t0).max(1e-9);
    let (minor, label) = steps_for(pps);
    let mut t = (ax.t0 / minor).ceil() * minor;
    let mut n = 0;
    while t <= ax.t1 + 1e-9 && n < 2000 {
        let x = ax.x(t);
        let r = t / label;
        let major = (r - r.round()).abs() < 1e-6;
        p.line_segment([Pos2::new(x, y + if major { 10.0 } else { 14.0 }), Pos2::new(x, y + 18.0)], Stroke::new(1.0, if major { MUTED() } else { LINE() }));
        if major {
            let s = if total >= 3600.0 || label >= 60.0 { short_clock(t, total) } else { tl::clock(t) };
            let g = p.layout_no_wrap(s, mono(10.5), MUTED());
            // (the last one only where it fits whole)
            let covered = at.is_some_and(|a| x < a + 40.0 && x + g.size().x > a - 40.0);
            if x + 3.0 + g.size().x < ax.x1 + 12.0 && !covered {
                p.galley(Pos2::new(x + 3.0, y + 1.0), g, MUTED());
            }
        }
        t += minor;
        n += 1;
    }
}
fn short_clock(t: f64, total: f64) -> String {
    let t = t.max(0.0);
    if total >= 3600.0 {
        format!("{}:{:02}:{:02}", (t / 3600.0) as u64, ((t % 3600.0) / 60.0) as u64, (t % 60.0) as u64)
    } else {
        format!("{:02}:{:02}", (t / 60.0) as u64, (t % 60.0) as u64)
    }
}
fn playhead(p: &Painter, ax: &Ax, t: f64, y0: f32, y1: f32, label: bool) -> Option<Rect> {
    let x = ax.x(t);
    if x < ax.x0 - 1.0 || x > ax.x1 + 1.0 {
        return None;
    }
    p.line_segment([Pos2::new(x, y0), Pos2::new(x, y1)], Stroke::new(1.2, ACCENT()));
    if !label {
        return None;
    }
    let g = p.layout_no_wrap(tl::clock(t), din(12.5), INK());
    // (near an end it stays whole, and only its point goes on)
    let (all, half) = (p.clip_rect(), g.size().x / 2.0 + 7.0);
    let mid = x.min(all.right() - half).max(all.left() + half);
    let r = Rect::from_center_size(Pos2::new(mid, y0 - 2.0), Vec2::new(half * 2.0, 18.0));
    p.rect_filled(r, SMALL, PAPER());
    p.add(Shape::convex_polygon(vec![Pos2::new(x - 5.0, r.bottom()), Pos2::new(x + 5.0, r.bottom()), Pos2::new(x, r.bottom() + 5.0)], PAPER(), Stroke::NONE));
    p.galley(Pos2::new(r.left() + 7.0, r.center().y - g.size().y / 2.0), g, INK());
    Some(r)
}
/// a small pill button painted by hand; returns its response
fn chip_btn(ui: &mut egui::Ui, r: Rect, id: &str, text: &str, on: bool, font: FontId) -> egui::Response {
    let resp = ui.interact(r, ui.scope_id().with(("tlchip", id)), Sense::click());
    let p = ui.painter();
    let hover = resp.hovered();
    pill(p, r, if on { alpha(ACCENT(), 0.16) } else if hover { MENU_HOVER() } else { BG3() }, if on { alpha(ACCENT(), 0.6) } else { LINE() });
    p.text(r.center(), Align2::CENTER_CENTER, text, font, if on { TEXT() } else if hover { TEXT() } else { MUTED() });
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// the text of a model reference: the catalogue's label, else the record's, else the id
fn model_label(labels: &HashMap<String, String>, key: &str, ml: &str) -> String {
    if !ml.is_empty() {
        return ml.to_string();
    }
    labels.get(key).cloned().unwrap_or_else(|| key.split_once('/').map(|x| x.1.to_string()).unwrap_or_else(|| key.to_string()))
}

// ---------------------------------------------------------------- the detail of a mark or bar (popover and inspector)
struct Detail {
    glyph: Option<Mk>,
    bar: Option<(Bar, bool)>,
    title: String,
    when: String,
    who: String,
    code: Option<String>,
    diff: Vec<(char, String)>,
    lines: Vec<(String, Color32)>,
    out: Option<String>,
    links: Vec<(String, &'static str, TlActKey)>,
    border: Color32,
}
#[derive(Clone)]
enum TlActKey {
    Spot(u64),
    Sub(String),
    Chat(String),
    Board(String),
    Tab(Tab),
}

fn secs(ms: u64) -> String {
    if ms >= 60_000 {
        format!("{}", tl::clock(ms as f64 / 1000.0))
    } else {
        format!("{:.1} s", ms as f64 / 1000.0)
    }
}

fn detail_of(e: &Value, sel: Sel, m: &Model, labels: &HashMap<String, String>, now_rel: f64) -> Detail {
    let d = &e["d"];
    let at = e["at"].as_u64().unwrap_or(0);
    let t = (at as f64 - m.origin as f64) / 1000.0;
    let role = str_of(e, "r").to_string();
    let ml = model_label(labels, str_of(e, "m"), str_of(e, "ml"));
    let who = if ml.is_empty() || ["model server", "merge queue", "owner"].contains(&role.as_str()) { crate::timeline::called(&role).to_string() } else { format!("{}, {}", role, ml) };
    let mut det = Detail { glyph: None, bar: None, title: String::new(), when: tl::clock(t), who, code: None, diff: vec![], lines: vec![], out: None, links: vec![], border: LINE() };
    let sub = e["sub"].as_str().filter(|s| s.starts_with("sub-")).map(String::from);
    let task = e["task"].as_str().filter(|s| !s.is_empty()).map(String::from);
    let run = e["run"].as_str().filter(|s| !s.is_empty()).map(String::from);
    let add_common = |det: &mut Detail| {
        if let Some(s) = &sub {
            if role != "merge queue" {
                det.links.push(("Open sub-agent page".into(), "sub", TlActKey::Sub(s.clone())));
            } else {
                det.links.push(("Open the diff".into(), "diff", TlActKey::Sub(s.clone())));
            }
        } else if let Some(r) = &run {
            det.links.push(("Open the architect chat".into(), "chat", TlActKey::Chat(r.clone())));
        }
        if let Some(tk) = &task {
            det.links.push((format!("Board task {}", tk), "board", TlActKey::Board(tk.clone())));
        }
    };
    match sel {
        Sel::Span(_) => {
            let si = m.span_by_n.get(&e["n"].as_u64().unwrap_or(0)).copied();
            let (b, t0, t1, open, label) = match si.map(|i| &m.spans[i]) {
                Some(s) => (s.k, s.t0, if s.open { now_rel } else { s.t1 }, s.open, s.label.clone()),
                None => (Bar::Work, t, t, false, String::new()),
            };
            // (what of a turn was only waiting for the team)
            let team: f64 = si.map(|i| &m.spans[i]).map_or(0.0, |s| m.lanes[s.lane].parts(s, t1).iter().filter(|p| !p.2).map(|p| p.1 - p.0).sum());
            let cloud = crate::projects::is_cloud_provider(str_of(e, "p"));
            det.bar = Some((b, cloud));
            let dur = ((t1 - t0) * 1000.0).max(0.0) as u64;
            det.when = format!("{} – {}", tl::clock(t0), tl::clock(t1));
            det.title = match b {
                Bar::Swap => format!("Model swap{}", if d["from"].is_string() { "" } else { " (first load)" }),
                Bar::Loaded => "Model loaded".into(),
                _ => {
                    let mut n = bar_name(b, cloud).to_string();
                    if let Some(c) = n.get_mut(0..1) {
                        c.make_ascii_uppercase();
                    }
                    n
                }
            };
            det.lines.push((format!("{}{}", secs(dur), if open { " so far (still going on)" } else { "" }), TEXT()));
            match b {
                Bar::Swap => {
                    let lab = |k: &str| model_label(labels, &format!("local/{}", k), "");
                    if let Some(f) = d["from"].as_str() {
                        det.code = Some(format!("{}  →  {}", lab(f), lab(str_of(d, "to"))));
                    } else {
                        det.code = Some(format!("load {}", lab(str_of(d, "to"))));
                    }
                    if let Some(err) = d["error"].as_str() {
                        det.lines.push((err.to_string(), ERR_TEXT()));
                    }
                    det.lines.push(("One local model at a time: roles on another model waited for this swap.".into(), MUTED()));
                }
                Bar::Loaded => {
                    det.code = Some(model_label(labels, &format!("local/{}", label), ""));
                }
                Bar::Queue => {
                    if let Some(tk) = d["task"].as_str() {
                        det.code = Some(tk.chars().take(160).collect());
                    }
                    det.lines.push(("Waiting for a copy slot of its role and for its model on the card.".into(), MUTED()));
                }
                Bar::Wait => det.lines.push(("An approval card was open: the agent waited for your answer.".into(), MUTED())),
                Bar::MqQueue | Bar::MqRun => {
                    if !label.is_empty() {
                        det.code = Some(label.clone());
                    }
                }
                Bar::Work => {
                    if team > 0.0 {
                        det.lines.push((format!("{} of it only waiting for its team.", secs((team * 1000.0) as u64)), TEXT()));
                    }
                    if e["d"]["aborted"] == json!(true) {
                        det.lines.push(("The turn was stopped.".into(), WARN()));
                    }
                }
            }
            add_common(&mut det);
            det.border = match b {
                Bar::Swap => alpha(WARN(), 0.6),
                Bar::Wait => alpha(WAIT(), 0.6),
                _ => LINE(),
            };
            return det;
        }
        Sel::Mark(_) => {}
    }
    let k = match str_of(e, "k") {
        "verdict" if d["verdict"] == json!("REJECT") => Mk::Reject,
        "verdict" => Mk::Verdict,
        "tool" => Mk::Tool,
        "ask" => Mk::Ask,
        "auto" => Mk::Auto,
        "deny" => Mk::Deny,
        "send" => Mk::Send,
        "pass" => Mk::Pass,
        "fail" => Mk::Fail,
        "merge" => Mk::Merge,
        _ => Mk::Sign,
    };
    det.glyph = Some(k);
    if let Some(n) = e["n"].as_u64().filter(|_| sub.is_some() || run.is_some()) {
        det.links.push(("Show in the chat".into(), "spot", TlActKey::Spot(n)));
    }
    det.border = alpha(mark_color(k), 0.6);
    let tool = str_of(d, "tool").to_string();
    let waited = d["waitedMs"].as_u64();
    // (a plan was used up and another account went on: accounts.rs)
    if d["account"].is_string() {
        (det.title, det.code) = ("Another account goes on".into(), Some(str_of(e, "x").to_string()));
        return det;
    }
    match k {
        Mk::Tool => {
            det.title = format!("Tool call, {}", str_of(d, "name"));
            let args = &d["args"];
            let c = ["command", "cmd", "path", "file_path", "filePath", "pattern", "role", "task", "question", "summary"].iter().find_map(|k| args[*k].as_str().map(String::from));
            det.code = Some(c.unwrap_or_else(|| if args.is_null() { str_of(e, "x").to_string() } else { args.to_string().chars().take(240).collect() }));
            if d["name"].as_str().map(|n| ["delegate", "fan_out", "ask", "dispatch"].contains(&n)).unwrap_or(false) {
                det.lines.push(("Vabrik's orchestration tool: each sub-agent it starts has its own lane.".into(), MUTED()));
            }
        }
        Mk::Ask | Mk::Auto | Mk::Deny => {
            det.title = match k {
                Mk::Ask => format!("Approval (you), {}", tool),
                Mk::Auto => format!("Approved by a rule, {}", tool),
                _ => format!("Denied, {}", tool),
            };
            det.code = Some(str_of(d, "what").to_string()).filter(|s| !s.is_empty());
            if let Some(n) = d["never"].as_str().filter(|s| !s.is_empty()) {
                det.lines.push((format!("Never automatic: {}", n), ERR_TEXT()));
            }
            match k {
                Mk::Ask => {
                    det.lines.push((format!("Allowed by {}{}", str_of(d, "by"), waited.map(|w| format!(" after {}", secs(w))).unwrap_or_default()), OK()));
                    if let Some(r) = d["alwaysAdded"].as_str() {
                        det.lines.push((format!("Always: added the rule \"{}\"", r), MUTED()));
                    }
                }
                Mk::Auto => {
                    det.lines.push((format!("Rule {}: {}", str_of(d, "rule"), str_of(d, "ruleLabel")), TEXT()));
                    det.links.push(("Permissions".into(), "rules", TlActKey::Tab(Tab::Rules)));
                }
                _ => {
                    let by = str_of(d, "by");
                    det.lines.push((if by.starts_with("stopped") { "Stopped while the card was open (counts as denied).".to_string() } else { format!("You denied it{}; the agent went on without it.", waited.map(|w| format!(" after {}", secs(w))).unwrap_or_default()) }, TEXT()));
                }
            }
            if !d["input"].is_null() && matches!(tool.as_str(), "edit" | "write" | "Edit" | "Write" | "MultiEdit") {
                let (lines, _) = super::convo::approval_view(&tool.to_lowercase(), &d["input"]);
                det.diff = lines.into_iter().take(60).collect();
            }
        }
        Mk::Send => {
            let prov = crate::projects::provider_name(str_of(d, "provider"));
            det.title = format!("Sent to {}, {}", prov, str_of(d, "kind"));
            let bytes = d["bytes"].as_u64().unwrap_or(0);
            det.code = Some(str_of(e, "x").to_string());
            let dec = str_of(d, "decision");
            det.lines.push((format!("{}, {} bytes{}", dec, bytes, d["files"].as_u64().filter(|n| *n > 0).map(|n| format!(", {}", plural(n as usize, "file"))).unwrap_or_default()), if d["blocked"] == json!(true) { ERR_TEXT() } else { TEXT() }));
            if d["hits"].as_u64().unwrap_or(0) > 0 {
                det.lines.push((format!("The secrets scan found something ({}): see Records, Sent to the cloud.", d["hits"]), ERR_TEXT()));
            }
            det.links.push((format!("What was sent, #{}", d["egress"]), "egress", TlActKey::Tab(Tab::Egress)));
        }
        Mk::Pass | Mk::Fail => {
            det.title = str_of(e, "x").to_string();
            if let Some(c) = d["cmd"].as_str() {
                det.code = Some(c.to_string());
            }
            if let Some(w) = d["what"].as_str() {
                det.lines.push((w.to_string(), TEXT()));
            }
            if let Some(r) = d["reason"].as_str() {
                det.lines.push((r.chars().take(300).collect(), ERR_TEXT()));
            }
            if let Some(ms) = d["ms"].as_u64() {
                det.lines.push((format!("exit {} after {}", d["exit"], secs(ms)), MUTED()));
            }
            if let Some(o) = d["output"].as_str().filter(|s| !s.trim().is_empty()) {
                let tail: Vec<&str> = o.lines().rev().take(6).collect();
                det.out = Some(tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
            }
            if let Some(s) = d["tested"].as_str().filter(|s| Some(s.to_string()) != sub) {
                det.links.push((format!("Tested copy {}", s), "tested", TlActKey::Sub(s.to_string())));
            }
        }
        Mk::Verdict | Mk::Reject => {
            det.title = format!("Review verdict, {}", str_of(d, "verdict"));
            let of: Vec<String> = d["of"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if !of.is_empty() {
                det.lines.push((format!("Review of {}", of.join(", ")), TEXT()));
            }
            if k == Mk::Reject {
                det.lines.push(("REJECT keeps the reviewed work's Apply locked and goes to the architect.".into(), ERR_TEXT()));
            }
            if let Some(r) = d["report"].as_str() {
                det.out = Some(r.lines().rev().take(5).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
            }
            if let Some(o) = of.first() {
                det.links.push(("Reviewed work".into(), "of", TlActKey::Sub(o.clone())));
            }
        }
        Mk::Merge => {
            det.title = format!("Merged, {}", str_of(e, "x"));
            if let Some(w) = d["what"].as_str() {
                det.lines.push((w.to_string(), TEXT()));
            }
            if let Some(b) = d["by"].as_str() {
                det.lines.push((format!("by {}", b), MUTED()));
            }
        }
        Mk::Sign => {
            det.title = "Signed off".into();
            det.code = d["summary"].as_str().map(|s| s.chars().take(300).collect());
            if let Some(ts) = d["tasks"].as_array().filter(|a| !a.is_empty()) {
                det.lines.push((format!("Board tasks done: {}", ts.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")), OK()));
            }
            if let Some(u) = d["untested"].as_array().filter(|a| !a.is_empty()) {
                det.lines.push((format!("Signed off WITHOUT passing tests: {}", u.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")), ERR_TEXT()));
            }
            if task.is_none() {
                if let Some(t1) = d["tasks"].as_array().and_then(|a| a.first()).and_then(|x| x.as_str()) {
                    det.links.push((format!("Board task {}", t1), "board", TlActKey::Board(t1.to_string())));
                }
            }
        }
    }
    add_common(&mut det);
    det.lines.push((local_datetime_string(at), MUTED()));
    det
}

/// the detail's body (popover and inspector share it); returns a link the owner clicked
fn detail_ui(ui: &mut egui::Ui, det: &Detail, wide: bool) -> Option<TlActKey> {
    let mut act = None;
    ui.spacing_mut().item_spacing = Vec2::new(GAP, TIGHT);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::hover());
        if let Some(k) = det.glyph {
            glyph(ui.painter(), k, r.center(), 9.0, 1.0);
        } else if let Some((b, cloud)) = det.bar {
            let c = if cloud { ACCENT() } else if b == Bar::Swap { WARN() } else { OK() };
            draw_bar(ui.painter(), Rect::from_center_size(r.center(), Vec2::new(16.0, 10.0)), b, c, b == Bar::Swap || b == Bar::Loaded, cloud, 1.0);
        }
        ui.label(egui::RichText::new(&det.title).font(bold(13.5)).color(TEXT()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new(format!("{}, {}", det.when, det.who.split(", ").next().unwrap_or(""))).font(mono(11.0)).color(MUTED()));
        });
    });
    if det.who.contains(", ") {
        ui.label(egui::RichText::new(&det.who).font(sans(11.5)).color(MUTED()));
    }
    if let Some(c) = &det.code {
        egui::Frame::new().fill(CODE_BG()).corner_radius(SMALL).inner_margin(pad(GAP, TIGHT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(egui::RichText::new(c).font(mono(11.5)).color(PRE_TEXT())).wrap());
        });
    }
    if !det.diff.is_empty() {
        let n = if wide { 40 } else { 10 };
        let lines: Vec<(char, String)> = det.diff.iter().take(n).cloned().collect();
        diff_block(ui, &lines, if wide { 260.0 } else { 140.0 });
    }
    for (l, c) in &det.lines {
        ui.add(egui::Label::new(egui::RichText::new(l).font(sans(11.5)).color(*c)).wrap());
    }
    if let Some(o) = &det.out {
        egui::Frame::new().fill(CODE_BG()).corner_radius(SMALL).inner_margin(pad(GAP, TIGHT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(egui::RichText::new(o).font(mono(10.5)).color(PRE_TEXT())).wrap());
        });
    }
    if !det.links.is_empty() {
        ui.add_space(HAIR);
        ui.horizontal_wrapped(|ui| {
            for (i, (label, key, a)) in det.links.iter().enumerate() {
                let b = if i == 0 {
                    ui.add(primary_button(label))
                } else {
                    ui.add(egui::Button::new(egui::RichText::new(label).font(sans(12.0)).color(ACCENT())).frame(false))
                };
                probe(&format!("tl:pop:{}", key), &b);
                if b.clicked() {
                    act = Some(a.clone());
                }
            }
        });
    }
    act
}

// ---------------------------------------------------------------- the tab
impl App {
    /// the window's live copy of a project's timeline: a "tl" event from the backend
    pub(super) fn tl_on_event(&mut self, ev: &Value) {
        let pid = str_of(ev, "pid").to_string();
        let Some(log) = self.pj.tl.logs.get_mut(&pid) else { return };
        let e = ev["ev"].clone();
        if log.loaded {
            if e["n"].as_u64().unwrap_or(0) > log.max_n {
                log.max_n = e["n"].as_u64().unwrap_or(0);
                log.events.push(e);
                log.dirty = true;
            }
        } else if log.loading {
            log.pending.push(e);
        }
    }
    pub(super) fn tl_on_loaded(&mut self, pid: &str, r: Result<Value, String>) {
        let log = self.pj.tl.logs.entry(pid.to_string()).or_default();
        log.loading = false;
        // (why is said in a line at the top of the page)
        log.unread = r.is_err();
        match r {
            Ok(v) => {
                let mut evs: Vec<Value> = v["events"].as_array().cloned().unwrap_or_default();
                let mut max_n = evs.iter().filter_map(|e| e["n"].as_u64()).max().unwrap_or(0);
                for e in std::mem::take(&mut log.pending) {
                    let n = e["n"].as_u64().unwrap_or(0);
                    if n > max_n {
                        max_n = n;
                        evs.push(e);
                    }
                }
                log.events = evs;
                log.max_n = max_n;
                log.born = v["born"].as_u64().unwrap_or(0);
                log.load_ms = v["ms"].as_f64().unwrap_or(0.0);
                log.loaded = true;
                log.dirty = true;
            }
            Err(e) => {
                log.loaded = true;
                log.dirty = true;
                self.pj.note.insert(pid.to_string(), (format!("The timeline could not be read: {}", e), true));
            }
        }
    }
    /// read the log again from the file (the owner's "Reload", and the UI test's restart check)
    pub(super) fn tl_load(&mut self, pid: &str) {
        let log = self.pj.tl.logs.entry(pid.to_string()).or_default();
        if log.loading {
            return;
        }
        log.loading = true;
        log.loaded = false;
        log.pending.clear();
        let p2 = pid.to_string();
        self.op(Op::Proj(super::projui::POp::Tl { pid: pid.to_string() }), move |be| be.tl_read(&p2));
    }

    /// (re)build the view model of the shown run when the log or the run changed
    fn tl_model_for(&mut self, pid: &str) {
        let now = self.now();
        let Some(log) = self.pj.tl.logs.get_mut(pid) else { return };
        let view = self.pj.tl.views.entry(pid.to_string()).or_default();
        if !log.loaded {
            return;
        }
        // the run to show: the owner's pick, else the latest run
        let want: Option<String> = match &view.run {
            Some(r) => r.clone(),
            None => tl::runs_of(&log.events).last().map(|r| r.id.clone()),
        };
        let stale = log.built_run.as_ref() != Some(&want);
        if !(log.dirty || stale || log.model.is_none()) {
            return;
        }
        // live lines come in bursts: rebuild at most ~6 times a second (a run switch rebuilds at once)
        if !stale && log.model.is_some() && now - log.built_at < 0.16 {
            return;
        }
        let t = std::time::Instant::now();
        let m = tl::build(&log.events, &BuildOpts { run: want.clone(), now_ms: now_ms(), born_ms: log.born });
        log.build_ms = t.elapsed().as_secs_f64() * 1000.0;
        let first = log.model.is_none() || stale;
        log.model = Some(m);
        log.dirty = false;
        log.built_at = now;
        log.built_run = Some(want);
        let m = log.model.as_ref().unwrap();
        if first || !view.init {
            view.init = true;
            let pad = m.t_end * 0.02;
            view.g0 = -pad;
            view.g1 = m.t_end + pad;
            view.t0 = view.g0;
            view.t1 = view.g1;
            view.play_t = m.t_end;
            view.follow = m.live;
            view.sel = None;
        }
    }

    /// the Timeline tab in `rect` (the area under the project's header)
    pub(super) fn timeline_view(&mut self, ui: &mut egui::Ui, pid: &str, rect: Rect) {
        let t_frame = std::time::Instant::now();
        if !self.pj.tl.dock_loaded {
            self.pj.tl.dock_loaded = true;
            self.pj.tl.dock = crate::util::read_json(&self.be.cfg.state_dir.join("timeline-ui.json")).map(|v| v["dock"] == json!(true)).unwrap_or(false);
        }
        let need_load = self.pj.tl.logs.get(pid).map(|l| !l.loaded && !l.loading).unwrap_or(true);
        if need_load {
            self.tl_load(pid);
        }
        self.tl_model_for(pid);
        let labels: HashMap<String, String> = self.pj.catalogue.iter().map(|m| (format!("{}/{}", str_of(m, "provider"), str_of(m, "id")), str_of(m, "label").to_string())).collect();
        let titles: HashMap<String, String> = self.sessions.iter().map(|s| (str_of(s, "id").to_string(), str_of(s, "title").to_string())).collect();
        let ctx = ui.ctx().clone();
        let t_in = ctx.input(|i| i.time);
        let dt = if self.pj.tl.last_time > 0.0 { (t_in - self.pj.tl.last_time).clamp(0.0, 0.25) } else { 0.016 };
        self.pj.tl.last_time = t_in;
        let now_wall = now_ms();
        let mut acts: Vec<TlAct> = vec![];
        let mut prims: u32 = 0;
        let mut animating = false;
        let dock_pref = self.pj.tl.dock;
        let mut dock_toggle = false;
        let mut reload = false;
        {
            let st = &mut self.pj.tl;
            let log = st.logs.entry(pid.to_string()).or_default();
            let view = st.views.entry(pid.to_string()).or_default();
            let p = ui.painter().with_clip_rect(rect);
            // nothing has run here yet: one line, not a rail of marks and an empty track
            if log.model.as_ref().is_some_and(|m| m.runs.is_empty() && m.lanes.is_empty()) {
                let say = if log.unread { "The timeline could not be read, so nothing is shown here." } else { "Nothing has run here yet. Once the team works, this shows who did what, and when." };
                p.text(rect.left_top() + Vec2::new(0.0, WIDE), Align2::LEFT_TOP, say, sans(13.0), MUTED());
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
                return;
            }
            // ---- left rail
            let rail = Rect::from_min_max(rect.min, Pos2::new(rect.left() + RAIL_W, rect.bottom()));
            panel(&p, rail);
            let main = Rect::from_min_max(Pos2::new(rail.right() + 12.0, rect.top()), rect.max);
            let Some(m) = log.model.as_ref() else {
                panel(&p, main);
                p.text(main.center(), Align2::CENTER_CENTER, if log.loading || !log.loaded { "Reading the timeline..." } else { "No events yet." }, sans(13.0), MUTED());
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            };
            let now_rel = (now_wall as f64 - m.origin as f64) / 1000.0;
            let t_end = if m.live { m.t_end.max(now_rel) } else { m.t_end };
            // run picker
            let mut y = rail.top() + 12.0;
            {
                let r = Rect::from_min_size(Pos2::new(rail.left() + 10.0, y), Vec2::new(RAIL_W - 20.0, 24.0));
                let runs = &m.runs;
                let short = |t: String| if t.chars().count() > 18 { format!("{}...", t.chars().take(16).collect::<String>().trim_end()) } else { t };
                let cur_label = match &view.run {
                    Some(None) => "All runs".to_string(),
                    _ => {
                        let id = match &view.run {
                            Some(Some(r)) => Some(r.clone()),
                            _ => runs.last().map(|r| r.id.clone()),
                        };
                        id.map(|i| titles.get(&i).filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| format!("run {}", i.chars().take(8).collect::<String>()))).unwrap_or_else(|| "No runs yet".into())
                    }
                };
                let mut pick: Option<Option<Option<String>>> = None;
                ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
                    let cb = combo(("tlrun", pid)).selected_text(egui::RichText::new(short(cur_label)).font(sans(11.5))).truncate().width(RAIL_W - 20.0).show_ui(ui, |ui| {
                        if ui.selectable_label(matches!(view.run, Some(None)), "All runs").clicked() {
                            pick = Some(Some(None));
                        }
                        for r in runs.iter().rev() {
                            let t = titles.get(&r.id).filter(|t| !t.is_empty()).cloned().unwrap_or_else(|| format!("run {}", r.id.chars().take(8).collect::<String>()));
                            let b = ui.selectable_label(false, format!("{}, {}", t, crate::util::ago(r.t0_ms)));
                            if b.clicked() {
                                pick = Some(Some(Some(r.id.clone())));
                            }
                        }
                    });
                    probe("tl:run", &cb.response);
                });
                if let Some(pk) = pick {
                    view.run = pk;
                    view.init = false;
                    log.dirty = true;
                }
                y += 34.0;
            }
            p.text(Pos2::new(rail.left() + 14.0, y), Align2::LEFT_CENTER, "Roles", sans(10.0), MUTED());
            y += 20.0;
            let mut role_rows: Vec<(String, usize)> = vec![];
            for l in &m.lanes {
                if let Some(x) = role_rows.iter_mut().find(|x| x.0 == l.role) {
                    x.1 = x.1.max(l.rows);
                } else {
                    role_rows.push((l.role.clone(), l.rows));
                }
            }
            for (role, rows) in &role_rows {
                if y > rail.bottom() - 40.0 {
                    break;
                }
                let on = !view.hidden.contains(role);
                let lane = m.lanes.iter().find(|l| &l.role == role);
                let c = lane.map(lane_color).unwrap_or(MUTED());
                let n = m.role_counts.iter().find(|x| &x.0 == role).map(|x| x.1).unwrap_or(0);
                let rr = Rect::from_min_size(Pos2::new(rail.left() + 6.0, y - 11.0), Vec2::new(RAIL_W - 12.0, 22.0));
                let resp = ui.interact(rr, ui.scope_id().with(("tlrole", pid, role)), Sense::click());
                probe(&format!("tl:role:{}", role), &resp);
                if resp.hovered() {
                    p.rect_filled(rr, SMALL, alpha(MENU_HOVER(), 0.6));
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() {
                    if on {
                        view.hidden.insert(role.clone());
                    } else {
                        view.hidden.remove(role);
                    }
                }
                let bx = Rect::from_min_size(Pos2::new(rail.left() + 14.0, y - 7.0), Vec2::new(14.0, 14.0));
                p.rect_filled(bx, TICK, if on { ACCENT2() } else { BG() });
                p.rect_stroke(bx, TICK, Stroke::new(1.0, if on { ACCENT2() } else { LINE() }), StrokeKind::Inside);
                if on {
                    p.add(Shape::line(vec![Pos2::new(bx.left() + 3.0, bx.center().y), Pos2::new(bx.left() + 6.0, bx.bottom() - 3.5), Pos2::new(bx.right() - 3.0, bx.top() + 3.5)], Stroke::new(1.5, INK())));
                }
                p.rect_filled(Rect::from_min_size(Pos2::new(rail.left() + 36.0, y - 6.0), Vec2::new(3.0, 12.0)), SMALL, c);
                let shown = crate::timeline::called(role);
                let name = if *rows > 1 { format!("{} ×{}", shown, rows) } else { shown.to_string() };
                p.text(Pos2::new(rail.left() + 46.0, y), Align2::LEFT_CENTER, name, sans(12.0), if on { TEXT() } else { MUTED() });
                p.text(Pos2::new(rail.right() - 12.0, y), Align2::RIGHT_CENTER, n.to_string(), mono(10.5), MUTED());
                y += 24.0;
            }
            // legend (compact when the rail is short)
            let room = rail.bottom() - y - 40.0;
            let step = if room > 11.0 * 22.0 + 5.0 * 20.0 + 60.0 { 22.0 } else { (room / 16.0 - 2.0).clamp(15.0, 22.0) };
            if room > 120.0 {
                y += 8.0;
                p.text(Pos2::new(rail.left() + 14.0, y), Align2::LEFT_CENTER, "Marks", sans(10.0), MUTED());
                y += step - 2.0;
                for k in tl::ALL_MARKS {
                    if y > rail.bottom() - 36.0 {
                        break;
                    }
                    glyph(&p, k, Pos2::new(rail.left() + 21.0, y), 8.0, 1.0);
                    p.text(Pos2::new(rail.left() + 36.0, y), Align2::LEFT_CENTER, k.legend(), sans(11.5), TEXT());
                    if let Some(n) = m.kind_counts.get(&k) {
                        p.text(Pos2::new(rail.right() - 12.0, y), Align2::RIGHT_CENTER, n.to_string(), mono(10.0), alpha(MUTED(), 0.8));
                    }
                    y += step;
                }
                y += 6.0;
                if y < rail.bottom() - 36.0 - 6.0 * step {
                    p.text(Pos2::new(rail.left() + 14.0, y), Align2::LEFT_CENTER, "Bars", sans(10.0), MUTED());
                    y += step - 4.0;
                    for (t, kind) in [("working", 0u8), ("thinking (cloud)", 1), ("waiting for its team", 5), ("queued for a model", 2), ("waiting for you", 3), ("model swap", 4)] {
                        bar_legend(&p, Rect::from_min_size(Pos2::new(rail.left() + 14.0, y - 5.0), Vec2::new(18.0, 10.0)), kind);
                        p.text(Pos2::new(rail.left() + 40.0, y), Align2::LEFT_CENTER, t, sans(11.5), TEXT());
                        y += step - 2.0;
                    }
                }
            }
            // docked inspector toggle (variant 1's inspector, offered on wide windows)
            let wide = rect.width() >= DOCK_MIN_W;
            {
                let r = Rect::from_min_size(Pos2::new(rail.left() + 10.0, rail.bottom() - 30.0), Vec2::new(RAIL_W - 20.0, 22.0));
                let resp = ui.interact(r, ui.scope_id().with(("tldock", pid)), Sense::click());
                probe("tl:dock", &resp);
                let on = dock_pref;
                let bx = Rect::from_min_size(Pos2::new(r.left() + 4.0, r.center().y - 7.0), Vec2::new(14.0, 14.0));
                p.rect_filled(bx, TICK, if on { ACCENT2() } else { BG() });
                p.rect_stroke(bx, TICK, Stroke::new(1.0, if on { ACCENT2() } else { LINE() }), StrokeKind::Inside);
                if on {
                    p.add(Shape::line(vec![Pos2::new(bx.left() + 3.0, bx.center().y), Pos2::new(bx.left() + 6.0, bx.bottom() - 3.5), Pos2::new(bx.right() - 3.0, bx.top() + 3.5)], Stroke::new(1.5, INK())));
                }
                p.text(Pos2::new(bx.right() + 8.0, r.center().y), Align2::LEFT_CENTER, "Dock details", sans(11.5), if wide { TEXT() } else { MUTED() });
                let resp = resp.on_hover_text(if wide { "Show the clicked mark in a panel on the right instead of a popover" } else { "Needs a wider window. At this width, details open as a popover" });
                if resp.clicked() {
                    dock_toggle = true;
                }
            }
            let docked = dock_pref && wide;
            let content = if docked { Rect::from_min_max(main.min, Pos2::new(main.right() - INSPECTOR_W - 12.0, main.bottom())) } else { main };
            // ---- the window eases toward its target; replay and live-following move the playhead
            if view.playing {
                view.play_t += dt * view.speed as f64;
                if view.play_t >= t_end {
                    view.play_t = t_end;
                    view.playing = false;
                    view.follow = m.live;
                }
                let w = view.g1 - view.g0;
                if view.play_t > view.g1 - w * 0.12 || view.play_t < view.g0 {
                    view.g0 = view.play_t - w * 0.25;
                    view.g1 = view.g0 + w;
                }
                animating = true;
            } else if m.live && view.follow {
                let w = (view.g1 - view.g0).max(1.0);
                view.play_t = t_end;
                if t_end > view.g1 - w * 0.04 {
                    view.g1 = t_end + w * 0.04;
                    view.g0 = view.g1 - w;
                }
            }
            if view.play_t > t_end {
                view.play_t = t_end;
            }
            let k = 1.0 - (-dt * 16.0).exp();
            let (d0, d1) = (view.g0 - view.t0, view.g1 - view.t1);
            let wcur = (view.t1 - view.t0).max(1e-6);
            if (d0.abs() + d1.abs()) / wcur > 0.0005 {
                view.t0 += d0 * k.max(0.18);
                view.t1 += d1 * k.max(0.18);
                animating = true;
            } else {
                view.t0 = view.g0;
                view.t1 = view.g1;
            }
            let clamp_goal = |v: &mut TlView| {
                let total = t_end.max(0.2);
                let minw = 0.2f64.min(total);
                let maxw = total * 1.2 + 1.0;
                let mut w = (v.g1 - v.g0).clamp(minw, maxw);
                if w <= 0.0 {
                    w = minw;
                }
                let lo = -total * 0.1;
                let hi = total * 1.1 + 0.5;
                let mut a = v.g0.max(lo);
                if a + w > hi {
                    a = (hi - w).max(lo);
                }
                v.g0 = a;
                v.g1 = a + w;
            };
            clamp_goal(view);
            // ---- overview
            let ov = Rect::from_min_max(content.min, Pos2::new(content.right(), content.top() + OV_H));
            panel(&p, ov);
            let oax = Ax { x0: ov.left() + 12.0, x1: ov.right() - 12.0, t0: 0.0, t1: t_end.max(0.001) };
            ruler(&p, &oax, ov.top() + 2.0, t_end, None);
            let shown: Vec<usize> = (0..m.lanes.len()).filter(|&i| !view.hidden.contains(&m.lanes[i].role)).collect();
            let ov_body = Rect::from_min_max(Pos2::new(ov.left() + 1.0, ov.top() + 22.0), Pos2::new(ov.right() - 1.0, ov.bottom() - 4.0));
            let row_h = ((ov_body.height() - 6.0) / shown.len().max(1) as f32).clamp(2.0, 9.0);
            let ovp = p.with_clip_rect(ov_body);
            let cols = ((oax.x1 - oax.x0) / 2.0).max(1.0) as usize;
            for (ri, &li) in shown.iter().enumerate() {
                let l = &m.lanes[li];
                let yy = ov_body.top() + 3.0 + ri as f32 * row_h;
                let bh = (row_h - 3.0).max(1.5);
                // bars, merged per pixel run (level of detail)
                let mut cur: Option<(f32, f32, Color32)> = None;
                for si in m.lane_spans(li, 0.0, t_end) {
                    let s = &m.spans[si];
                    let t1 = if s.open { now_rel } else { s.t1 };
                    let c = match s.k {
                        Bar::Queue | Bar::MqQueue => alpha(MUTED(), 0.25),
                        Bar::Swap => alpha(WARN(), 0.55),
                        Bar::Wait => WAIT(),
                        _ => alpha(lane_color(l), if l.sys { 0.55 } else { 0.7 }),
                    };
                    for (t0, t1, own) in l.parts(s, t1) {
                        let c = if own { c } else { alpha(lane_color(l), 0.7 * PALE) };
                        let (x0, x1) = (oax.x(t0), oax.x(t1).max(oax.x(t0) + 1.0));
                        match &mut cur {
                            Some((a, b, cc)) if *cc == c && x0 <= *b + 1.0 => *b = b.max(x1),
                            _ => {
                                if let Some((a, b, cc)) = cur.take() {
                                    ovp.rect_filled(Rect::from_min_max(Pos2::new(a, yy), Pos2::new(b, yy + bh)), SMALL, cc);
                                    prims += 1;
                                }
                                cur = Some((x0, x1, c));
                            }
                        }
                    }
                    let _ = &cur;
                }
                if let Some((a, b, cc)) = cur.take() {
                    ovp.rect_filled(Rect::from_min_max(Pos2::new(a, yy), Pos2::new(b, yy + bh)), SMALL, cc);
                    prims += 1;
                }
                for (ci, (n, k)) in m.bins(li, 0.0, t_end, cols).iter().enumerate() {
                    if *n == 0 {
                        continue;
                    }
                    let k = k.unwrap();
                    let x = oax.x0 + (ci as f32 + 0.5) * (oax.x1 - oax.x0) / cols as f32;
                    if k != Mk::Tool {
                        ovp.circle_filled(Pos2::new(x, yy + bh / 2.0), (bh * 0.45).clamp(1.2, 2.6), mark_color(k));
                        prims += 1;
                    }
                }
            }
            // the brush
            let bx0 = oax.x(view.g0.max(0.0)).max(oax.x0);
            let bx1 = oax.x(view.g1.min(t_end)).min(oax.x1).max(bx0 + 6.0);
            let brush = Rect::from_min_max(Pos2::new(bx0, ov_body.top()), Pos2::new(bx1, ov_body.bottom()));
            p.rect_filled(Rect::from_min_max(Pos2::new(ov.left() + 1.0, brush.top()), Pos2::new(brush.left(), brush.bottom())), CornerRadius::ZERO, alpha(BG(), 0.55));
            p.rect_filled(Rect::from_min_max(Pos2::new(brush.right(), brush.top()), Pos2::new(ov.right() - 1.0, brush.bottom())), CornerRadius::ZERO, alpha(BG(), 0.55));
            p.rect_stroke(brush, SMALL, Stroke::new(1.5, ACCENT()), StrokeKind::Outside);
            let hl = Rect::from_center_size(Pos2::new(brush.left(), brush.center().y), Vec2::new(6.0, 22.0_f32.min(brush.height())));
            let hr = Rect::from_center_size(Pos2::new(brush.right(), brush.center().y), Vec2::new(6.0, 22.0_f32.min(brush.height())));
            p.rect_filled(hl, SMALL, ACCENT());
            p.rect_filled(hr, SMALL, ACCENT());
            playhead(&p, &oax, view.play_t, ov.top() + 20.0, ov.bottom() - 4.0, false);
            probe_at("tl:ov", ov_body);
            probe_at("tl:brush", brush);
            probe_at("tl:brushL", hl.expand(3.0));
            probe_at("tl:brushR", hr.expand(3.0));
            let ovr = ui.interact(ov_body, ui.scope_id().with(("tlov", pid)), Sense::click_and_drag());
            if ovr.hovered() {
                let hp = ovr.hover_pos().unwrap_or_default();
                if hl.expand(4.0).contains(hp) || hr.expand(4.0).contains(hp) {
                    ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                } else if brush.contains(hp) {
                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
            if ovr.drag_started() {
                let pp = ctx.input(|i| i.pointer.press_origin()).unwrap_or_default();
                let tp = oax.t(pp.x);
                view.drag = if hl.expand(4.0).contains(pp) {
                    Drag::BrushL
                } else if hr.expand(4.0).contains(pp) {
                    Drag::BrushR
                } else if brush.contains(pp) {
                    Drag::BrushMove(tp - view.g0)
                } else {
                    Drag::BrushNew(tp)
                };
                view.follow = false;
            }
            if ovr.dragged() {
                if let Some(pp) = ovr.interact_pointer_pos() {
                    let tp = oax.t(pp.x).clamp(0.0, t_end);
                    let minw = 0.2f64.min(t_end.max(0.01));
                    match view.drag {
                        Drag::BrushMove(off) => {
                            let w = view.g1 - view.g0;
                            view.g0 = tp - off;
                            view.g1 = view.g0 + w;
                        }
                        Drag::BrushL => view.g0 = tp.min(view.g1 - minw),
                        Drag::BrushR => view.g1 = tp.max(view.g0 + minw),
                        Drag::BrushNew(t0) => {
                            view.g0 = t0.min(tp);
                            view.g1 = t0.max(tp).max(view.g0 + minw);
                        }
                        _ => {}
                    }
                    // dragging is direct (no easing)
                    view.t0 = view.g0;
                    view.t1 = view.g1;
                }
            }
            if ovr.drag_stopped() {
                view.drag = Drag::None;
            }
            if ovr.clicked() && view.drag == Drag::None {
                if let Some(pp) = ovr.interact_pointer_pos() {
                    if !brush.contains(pp) {
                        let w = view.g1 - view.g0;
                        let c = oax.t(pp.x);
                        view.g0 = c - w / 2.0;
                        view.g1 = c + w / 2.0;
                        view.follow = false;
                    }
                }
            }
            clamp_goal(view);
            // ---- focus: the window, zoomed
            let fr = Rect::from_min_max(Pos2::new(content.left(), ov.bottom() + 10.0), content.max);
            panel(&p, fr);
            let ax = Ax { x0: fr.left() + LABEL_W, x1: fr.right() - 14.0, t0: view.t0, t1: view.t1 };
            let fp = p.with_clip_rect(fr);
            // header row: range, transport, zoom
            let hy = fr.top() + 16.0;
            let range = format!("{} – {}", tl::clock(view.t0.max(0.0)), tl::clock(view.t1.min(t_end).max(0.0)));
            let rg = fp.layout_no_wrap(range, mono(12.0), TEXT());
            // a narrow timeline has one button for the speed, which goes on to the next
            let tight = fr.width() < 680.0;
            // right side, right to left: zoom control, Live, transport
            let mut xr = fr.right() - 12.0;
            {
                // zoom: − pct + | Fit
                let zr = Rect::from_min_max(Pos2::new(xr - 150.0, hy - 11.0), Pos2::new(xr, hy + 11.0));
                pill(&fp, zr, BG3(), LINE());
                let pct = (t_end.max(0.001) / (view.t1 - view.t0).max(1e-6) * 100.0).round();
                fp.text(Pos2::new(zr.left() + 52.0, zr.center().y), Align2::CENTER_CENTER, format!("{}%", pct), mono(11.0), TEXT());
                fp.line_segment([Pos2::new(zr.left() + 104.0, zr.top() + 4.0), Pos2::new(zr.left() + 104.0, zr.bottom() - 4.0)], Stroke::new(1.0, LINE()));
                let zo = ui.interact(Rect::from_min_size(zr.min, Vec2::new(28.0, 22.0)), ui.scope_id().with(("tlzo", pid)), Sense::click());
                let zi = ui.interact(Rect::from_min_size(Pos2::new(zr.left() + 74.0, zr.top()), Vec2::new(28.0, 22.0)), ui.scope_id().with(("tlzi", pid)), Sense::click());
                let fit = ui.interact(Rect::from_min_max(Pos2::new(zr.left() + 105.0, zr.top()), zr.max), ui.scope_id().with(("tlfit", pid)), Sense::click());
                fp.text(Pos2::new(zr.left() + 14.0, zr.center().y), Align2::CENTER_CENTER, "−", sans(14.0), if zo.hovered() { ACCENT() } else { TEXT() });
                fp.text(Pos2::new(zr.left() + 88.0, zr.center().y), Align2::CENTER_CENTER, "+", sans(14.0), if zi.hovered() { ACCENT() } else { TEXT() });
                fp.text(Pos2::new(zr.left() + 127.0, zr.center().y), Align2::CENTER_CENTER, "Fit", sans(11.5), ACCENT());
                probe("tl:zout", &zo);
                probe("tl:zin", &zi);
                probe("tl:fit", &fit);
                let c = (view.g0 + view.g1) / 2.0;
                let w = view.g1 - view.g0;
                if zo.clicked() {
                    view.g0 = c - w * 0.75;
                    view.g1 = c + w * 0.75;
                    view.follow = false;
                }
                if zi.clicked() {
                    view.g0 = c - w / 3.0;
                    view.g1 = c + w / 3.0;
                    view.follow = false;
                }
                if fit.clicked() {
                    let pad = t_end * 0.02;
                    view.g0 = -pad;
                    view.g1 = t_end + pad;
                }
                xr = zr.left() - 8.0;
            }
            if m.live {
                let r = Rect::from_min_max(Pos2::new(xr - 52.0, hy - 10.0), Pos2::new(xr, hy + 10.0));
                let b = chip_btn(ui, r, "live", "Live", view.follow, sans(11.0));
                probe("tl:live", &b);
                if b.clicked() {
                    view.follow = true;
                    view.playing = false;
                }
                xr = r.left() - 8.0;
            }
            // transport: play / pause, to start, to end, speeds, clock
            {
                let clock_s = format!("{} / {}", tl::clock(view.play_t.clamp(0.0, t_end)), tl::clock(t_end));
                let g = fp.layout_no_wrap(clock_s, mono(11.5), TEXT());
                let cx = xr - g.size().x;
                fp.galley(Pos2::new(cx, hy - g.size().y / 2.0), g, TEXT());
                xr = cx - 10.0;
                for s in SPEEDS.iter().rev().filter(|s| !tight || (view.speed - **s).abs() < 0.01).copied().collect::<Vec<_>>() {
                    let r = Rect::from_min_max(Pos2::new(xr - 30.0, hy - 10.0), Pos2::new(xr, hy + 10.0));
                    let b = chip_btn(ui, r, &format!("sp{}", s), &format!("{}×", s), !tight && (view.speed - s).abs() < 0.01, mono(11.0));
                    probe(&format!("tl:speed:{}", s as u32), &b);
                    if b.clicked() {
                        let i = SPEEDS.iter().position(|x| (x - s).abs() < 0.01).unwrap_or(0);
                        view.speed = if tight { SPEEDS[(i + 1) % SPEEDS.len()] } else { s };
                    }
                    xr = r.left() - 3.0;
                }
                xr -= 6.0;
                let r_end = Rect::from_center_size(Pos2::new(xr - 10.0, hy), Vec2::new(20.0, 20.0));
                let r_start = Rect::from_center_size(Pos2::new(xr - 32.0, hy), Vec2::new(20.0, 20.0));
                let r_play = Rect::from_center_size(Pos2::new(xr - 60.0, hy), Vec2::new(24.0, 24.0));
                let be = ui.interact(r_end, ui.scope_id().with(("tlend", pid)), Sense::click());
                let bs = ui.interact(r_start, ui.scope_id().with(("tlstart", pid)), Sense::click());
                let bp = ui.interact(r_play, ui.scope_id().with(("tlplay", pid)), Sense::click());
                probe("tl:play", &bp);
                probe("tl:start", &bs);
                probe("tl:end", &be);
                fp.circle_filled(r_play.center(), 12.0, if bp.hovered() { PAPER().lerp_to_gamma(TEXT(), 0.5) } else { PAPER() });
                let c = r_play.center();
                if view.playing {
                    fp.rect_filled(Rect::from_min_size(Pos2::new(c.x - 5.0, c.y - 5.5), Vec2::new(3.5, 11.0)), SMALL, INK());
                    fp.rect_filled(Rect::from_min_size(Pos2::new(c.x + 1.5, c.y - 5.5), Vec2::new(3.5, 11.0)), SMALL, INK());
                } else {
                    fp.add(Shape::convex_polygon(vec![Pos2::new(c.x - 3.5, c.y - 6.0), Pos2::new(c.x + 6.5, c.y), Pos2::new(c.x - 3.5, c.y + 6.0)], INK(), Stroke::NONE));
                }
                fp.text(r_start.center(), Align2::CENTER_CENTER, ic::FIRST, icons(12.0), if bs.hovered() { TEXT() } else { MUTED() });
                fp.text(r_end.center(), Align2::CENTER_CENTER, ic::LAST, icons(12.0), if be.hovered() { TEXT() } else { MUTED() });
                if bp.clicked() {
                    if view.playing {
                        view.playing = false;
                    } else {
                        if view.play_t >= t_end - 1e-6 {
                            view.play_t = 0.0;
                            let w = view.g1 - view.g0;
                            view.g0 = -w * 0.02;
                            view.g1 = view.g0 + w;
                        }
                        view.playing = true;
                        view.follow = false;
                    }
                }
                if bs.clicked() {
                    view.play_t = 0.0;
                    let w = view.g1 - view.g0;
                    view.g0 = -w * 0.02;
                    view.g1 = view.g0 + w;
                    view.follow = false;
                }
                if be.clicked() {
                    view.play_t = t_end;
                    view.playing = false;
                    view.follow = m.live;
                    let w = view.g1 - view.g0;
                    view.g1 = t_end + w * 0.04;
                    view.g0 = view.g1 - w;
                }
                xr = r_play.left() - 10.0;
            }
            // what part of the run is in sight, where there is room to say it
            let mut rx = fr.left() + 14.0;
            if rx + rg.size().x < xr {
                let w = rg.size().x;
                fp.galley(Pos2::new(rx, hy - rg.size().y / 2.0), rg, TEXT());
                rx += w;
            }
            let hint = |t: &str| fp.layout_no_wrap(t.to_string(), sans(11.0), MUTED());
            let (long, brief) = (hint("drag the window above, scroll to zoom, drag to pan, double-click a bar to fit it"), hint("scroll to zoom, drag to pan"));
            if let Some(g) = [long, brief].into_iter().find(|g| rx + 24.0 + g.size().x < xr) {
                fp.galley(Pos2::new(rx + 12.0, hy - g.size().y / 2.0), g, MUTED());
            }
            ruler(&fp, &ax, fr.top() + 32.0, t_end, Some(ax.x(view.play_t)));
            let ruler_r = Rect::from_min_max(Pos2::new(ax.x0, fr.top() + 30.0), Pos2::new(ax.x1, fr.top() + 54.0));
            // lanes
            let lanes_top = fr.top() + 60.0;
            let avail = fr.bottom() - 8.0 - lanes_top;
            let nl = shown.len().max(1);
            let sys_n = shown.iter().filter(|&&i| m.lanes[i].sys).count();
            let want_h = |h: f32| (nl - sys_n) as f32 * h + sys_n as f32 * (h * 0.72).max(26.0) + if sys_n > 0 { 6.0 } else { 0.0 };
            let mut h = 62.0f32;
            while h > 24.0 && want_h(h) > avail {
                h -= 2.0;
            }
            let total_h = want_h(h);
            let max_scroll = (total_h - avail).max(0.0);
            view.vscroll = view.vscroll.clamp(0.0, max_scroll);
            let big = h >= 44.0;
            let lanes_rect = Rect::from_min_max(Pos2::new(fr.left() + 1.0, lanes_top - 4.0), Pos2::new(fr.right() - 1.0, fr.bottom() - 4.0));
            let lp = p.with_clip_rect(lanes_rect);
            let mut y = lanes_top - view.vscroll;
            let mut lane_y: Vec<(usize, f32, f32)> = vec![];
            let mut prev_sys = false;
            let width_px = (ax.x1 - ax.x0).max(1.0);
            let ghost = view.play_t < t_end - 1e-6;
            let mut hit_marks: Vec<(Pos2, usize)> = vec![];
            let mut hit_spans: Vec<(Rect, usize)> = vec![];
            let sel_mark = match view.sel {
                Some(Sel::Mark(n)) => m.by_n.get(&n).copied(),
                _ => None,
            };
            let sel_span = match view.sel {
                Some(Sel::Span(n)) => m.span_by_n.get(&n).copied(),
                _ => None,
            };
            let mut probed = 0;
            for (i, &li) in shown.iter().enumerate() {
                let l = &m.lanes[li];
                let lh = if l.sys { (h * 0.72).max(26.0) } else { h };
                if l.sys && !prev_sys && i > 0 {
                    lp.line_segment([Pos2::new(fr.left() + 8.0, y + 2.0), Pos2::new(fr.right() - 8.0, y + 2.0)], Stroke::new(1.0, LINE()));
                    y += 6.0;
                }
                prev_sys = l.sys;
                if y + lh < lanes_top - 4.0 || y > fr.bottom() {
                    y += lh;
                    continue;
                }
                lane_y.push((li, y, lh));
                if super::uitest::probes_on() {
                    probe_at(&format!("tl:lane:{}#{}", l.role, l.row), Rect::from_min_max(Pos2::new(ax.x0, y.max(lanes_top)), Pos2::new(ax.x1, (y + lh).min(fr.bottom()))));
                }
                if i % 2 == 1 && !l.sys {
                    lp.rect_filled(Rect::from_min_max(Pos2::new(fr.left() + 1.0, y), Pos2::new(fr.right() - 1.0, y + lh)), CornerRadius::ZERO, alpha(BG3(), 0.35));
                }
                // label column
                let col = lane_color(l);
                let cy = y + lh / 2.0;
                let compact = lh < 40.0;
                if l.sys && l.row > 0 {
                    // further rows of the merge queue (items waiting at once): the label is on the first row
                } else if l.sys {
                    lp.text(Pos2::new(fr.left() + 16.0, cy - if compact { 0.0 } else { 7.0 }), Align2::LEFT_CENTER, crate::timeline::called(&l.role).to_uppercase(), sans(10.0), MUTED());
                    if !compact {
                        let sub = match l.role.as_str() { "model server" => "one local model at a time", "owner" => "what you pushed yourself", _ => "finished branches, one at a time" };
                        lp.text(Pos2::new(fr.left() + 16.0, cy + 8.0), Align2::LEFT_CENTER, sub, sans(10.5), alpha(MUTED(), 0.8));
                    }
                } else {
                    lp.rect_filled(Rect::from_min_size(Pos2::new(fr.left() + 6.0, y + 6.0), Vec2::new(3.0, lh - 12.0)), SMALL, alpha(col, 0.85));
                    let r = lp.text(Pos2::new(fr.left() + 18.0, cy - if compact { 0.0 } else { 7.0 }), Align2::LEFT_CENTER, &l.role, bold(12.5), TEXT());
                    if l.rows > 1 {
                        lp.text(Pos2::new(r.right() + 5.0, r.center().y), Align2::LEFT_CENTER, format!("#{}", l.row + 1), mono(10.5), MUTED());
                    }
                    if !compact {
                        let t = if l.cloud { "cloud" } else { "local" };
                        let g = lp.layout_no_wrap(t.into(), sans(9.5), col);
                        let br = Rect::from_min_size(Pos2::new(fr.left() + 18.0, cy + 2.0), Vec2::new(g.size().x + 10.0, 14.0));
                        pill(&lp, br, alpha(col, 0.14), alpha(col, 0.6));
                        lp.galley(Pos2::new(br.left() + 5.0, br.center().y - g.size().y / 2.0), g, col);
                        let ml = model_label(&labels, &l.model, "");
                        let g2 = lp.layout_no_wrap(ml, sans(11.0), MUTED());
                        if br.right() + 6.0 + g2.size().x < fr.left() + LABEL_W - 6.0 {
                            lp.galley(Pos2::new(br.right() + 6.0, br.center().y - g2.size().y / 2.0), g2, MUTED());
                        }
                    }
                }
                // body
                let bp = lp.with_clip_rect(Rect::from_min_max(Pos2::new(ax.x0 - 2.0, (y - 14.0).max(lanes_top - 4.0)), Pos2::new(ax.x1 + 2.0, (y + lh + 12.0).min(fr.bottom() - 4.0))));
                let bar_h = if big { lh * 0.56 } else { lh * 0.55 };
                let by = y + (lh - bar_h) / 2.0;
                let vis: Vec<usize> = m.lane_spans(li, ax.t0, ax.t1).collect();
                let lod_spans = vis.len() as f32 > width_px / 3.0;
                let mut merged: Option<(f32, f32, Bar)> = None;
                for &si in &vis {
                    let s = &m.spans[si];
                    let t1 = if s.open { now_rel } else { s.t1 };
                    let (x0, x1) = (ax.x(s.t0), ax.x(t1).max(ax.x(s.t0) + 2.0));
                    if lod_spans {
                        match &mut merged {
                            Some((a, b, k)) if *k == s.k && x0 <= *b + 1.5 => {
                                *b = b.max(x1);
                                let _ = a;
                            }
                            _ => {
                                if let Some((a, b, k)) = merged.take() {
                                    draw_bar(&bp, Rect::from_min_max(Pos2::new(a, by), Pos2::new(b, by + bar_h)), k, col, l.sys, l.cloud, 1.0);
                                    prims += 1;
                                }
                                merged = Some((x0, x1, s.k));
                            }
                        }
                        continue;
                    }
                    let r = Rect::from_min_max(Pos2::new(x0, by), Pos2::new(x1, by + bar_h));
                    let fade = if ghost && s.t0 > view.play_t { 0.35 } else { 1.0 };
                    let parts = l.parts(s, t1);
                    if parts.iter().all(|p| p.2) {
                        draw_bar(&bp, r, s.k, col, l.sys, l.cloud, fade);
                    } else {
                        // the whole turn pale, and what it did itself on it
                        draw_bar(&bp, r, s.k, col, l.sys, l.cloud, fade * PALE);
                        probe_at("tl:pale", r);
                        for (a, b, _) in parts.iter().filter(|p| p.2 && p.1 > ax.t0 && p.0 < ax.t1) {
                            let q = Rect::from_min_max(Pos2::new(ax.x(*a), by), Pos2::new(ax.x(*b).max(ax.x(*a) + 1.5), by + bar_h));
                            draw_bar(&bp, q, s.k, col, l.sys, l.cloud, fade);
                            prims += 1;
                        }
                    }
                    prims += 1;
                    if ghost && s.t0 < view.play_t && t1 > view.play_t {
                        // the part after the playhead has not happened yet in the replay
                        let cut = Rect::from_min_max(Pos2::new(ax.x(view.play_t), by), r.max);
                        bp.rect_filled(cut, CornerRadius::ZERO, alpha(BG2(), 0.6));
                    }
                    if Some(si) == sel_span {
                        bp.rect_stroke(r.expand(2.0), SMALL, Stroke::new(1.5, ACCENT()), StrokeKind::Outside);
                    }
                    hit_spans.push((r, si));
                    // the bar's label when it fits and no mark sits on it
                    let label = match s.k {
                        Bar::Swap => s.label.clone(),
                        Bar::Loaded => model_label(&labels, &format!("local/{}", s.label), ""),
                        _ => s.label.clone(),
                    };
                    if !label.is_empty() && r.width() > 46.0 && bar_h > 12.0 {
                        let c = match s.k {
                            Bar::Swap => WARN(),
                            Bar::Queue | Bar::MqQueue => MUTED(),
                            Bar::Wait => WAIT(),
                            _ => TEXT(),
                        };
                        let g = bp.layout_no_wrap(label, sans(if big { 11.5 } else { 10.5 }), alpha(c, fade));
                        let mr = m.lane_marks(li, ax.t(r.left()), ax.t(r.left() + g.size().x + 14.0));
                        let lx = r.left().max(ax.x0) + 7.0;
                        if g.size().x < r.right().min(ax.x1) - lx - 4.0 && mr.is_empty() {
                            bp.galley(Pos2::new(lx, r.center().y - g.size().y / 2.0), g, alpha(c, fade));
                            prims += 1;
                        }
                    }
                }
                if let Some((a, b, k)) = merged.take() {
                    draw_bar(&bp, Rect::from_min_max(Pos2::new(a, by), Pos2::new(b, by + bar_h)), k, col, l.sys, l.cloud, 1.0);
                    prims += 1;
                }
                // marks: one glyph each, or one per pixel column when dense (level of detail)
                let mr = m.lane_marks(li, ax.t0 - (ax.t1 - ax.t0) * 0.01, ax.t1 + (ax.t1 - ax.t0) * 0.01);
                let s = if big { 9.0 } else { 7.0 };
                let cy = y + lh / 2.0;
                if mr.len() as f32 > width_px / 11.0 {
                    // dense: one column per 7 px; tool calls become a density tick, the strongest other mark of the
                    // column keeps its glyph (and stays clickable)
                    let cols = (width_px / 7.0).max(1.0) as usize;
                    let cw = width_px / cols as f32;
                    let mut bins: Vec<(u32, Option<usize>)> = vec![(0, None); cols];
                    for kk in mr.clone() {
                        let mi = l.marks[kk];
                        let mk = &m.marks[mi];
                        let c = (((ax.x(mk.t) - ax.x0) / cw).max(0.0) as usize).min(cols - 1);
                        let b = &mut bins[c];
                        b.0 += 1;
                        if mk.k != Mk::Tool && b.1.map(|o| m.marks[o].k.weight() < mk.k.weight()).unwrap_or(true) {
                            b.1 = Some(mi);
                        }
                    }
                    for (ci, (n, best)) in bins.iter().enumerate() {
                        if *n == 0 {
                            continue;
                        }
                        let x = ax.x0 + (ci as f32 + 0.5) * cw;
                        let a = if ghost && ax.t(x) > view.play_t { 0.3 } else { 1.0 };
                        let hgt = (3.0 + *n as f32 * 1.6).min(bar_h.max(10.0) * 0.8);
                        bp.rect_filled(Rect::from_center_size(Pos2::new(x, cy), Vec2::new(2.5, hgt)), SMALL, alpha(PRE_TEXT(), 0.5 * a));
                        prims += 1;
                        if let Some(mi) = best {
                            let mk = &m.marks[*mi];
                            let c = Pos2::new(x, cy);
                            if Some(*mi) == sel_mark {
                                bp.circle_stroke(c, s + 4.0, Stroke::new(1.5, mark_color(mk.k)));
                            }
                            bp.circle_filled(c, s * 0.55 + 1.5, alpha(BG(), a));
                            glyph(&bp, mk.k, c, s * 0.9, a);
                            prims += 1;
                            hit_marks.push((c, *mi));
                            if probed < 2000 && super::uitest::probes_on() {
                                if let Some(nn) = log.events[mk.ev]["n"].as_u64() {
                                    probe_at(&format!("tl:mark:{}", nn), Rect::from_center_size(c, Vec2::splat(s * 1.6)));
                                    probed += 1;
                                }
                            }
                        }
                    }
                } else {
                    let few = mr.len() <= 14;
                    let mut last_right = f32::MIN;
                    for kk in mr {
                        let mi = l.marks[kk];
                        let mk = &m.marks[mi];
                        let c = Pos2::new(ax.x(mk.t), cy);
                        let a = if ghost && mk.t > view.play_t { 0.28 } else { 1.0 };
                        if Some(mi) == sel_mark {
                            for (j, al) in [0.10f32, 0.18, 0.35].iter().enumerate() {
                                bp.circle_filled(c, s + 9.0 - j as f32 * 3.0, alpha(mark_color(mk.k), *al));
                            }
                            bp.circle_stroke(c, s + 4.0, Stroke::new(1.5, mark_color(mk.k)));
                        }
                        bp.circle_filled(c, s * 0.55 + 1.5, alpha(BG(), a));
                        glyph(&bp, mk.k, c, s, a);
                        prims += 1;
                        hit_marks.push((c, mi));
                        if probed < 2000 && super::uitest::probes_on() {
                            if let Some(n) = log.events[mk.ev]["n"].as_u64() {
                                probe_at(&format!("tl:mark:{}", n), Rect::from_center_size(c, Vec2::splat(s * 1.6)));
                                probed += 1;
                            }
                        }
                        if big && (mk.k != Mk::Tool || few) {
                            let text = str_of(&log.events[mk.ev], "x");
                            if text.is_empty() {
                                continue;
                            }
                            let tc = if mk.k == Mk::Tool { MUTED() } else { mark_color(mk.k) };
                            let g = bp.layout_no_wrap(text.chars().take(36).collect(), sans(10.5), alpha(tc, 0.95 * a));
                            let left = c.x - g.size().x / 2.0;
                            if left > last_right + 6.0 && left > ax.x0 && c.x + g.size().x / 2.0 < ax.x1 {
                                last_right = c.x + g.size().x / 2.0;
                                bp.galley(Pos2::new(left, c.y - s - 4.0 - g.size().y), g, alpha(tc, 0.95 * a));
                                prims += 1;
                            }
                        }
                    }
                }
                y += lh;
            }
            if max_scroll > 0.0 {
                // a thin bar tells that more lanes are below (scroll over the labels)
                let frac = avail / total_h;
                let sh = (avail * frac).max(20.0);
                let sy = lanes_top + (avail - sh) * (view.vscroll / max_scroll);
                p.rect_filled(Rect::from_min_size(Pos2::new(fr.right() - 6.0, sy), Vec2::new(3.0, sh)), SMALL, alpha(MUTED(), 0.5));
            }
            let lanes_bottom = y.min(fr.bottom() - 6.0);
            if shown.is_empty() {
                fp.text(Pos2::new(fr.left() + 14.0, lanes_top + 30.0), Align2::LEFT_CENTER, if m.lanes.is_empty() { "Nothing recorded for this run yet." } else { "Every role is filtered out (tick one on the left)." }, sans(12.5), MUTED());
            }
            if let Some(r) = playhead(&fp, &ax, view.play_t, fr.top() + 40.0, lanes_bottom, true) {
                probe_at("tl:playhead", r);
            }
            probe_at("tl:lanes", Rect::from_min_max(Pos2::new(ax.x0, lanes_top), Pos2::new(ax.x1, lanes_bottom.max(lanes_top + 10.0))));
            // ---- input on the lanes: hover, click (select), drag (pan), wheel (zoom), double-click (fit a bar)
            let body = Rect::from_min_max(Pos2::new(fr.left() + 1.0, lanes_top - 4.0), Pos2::new(fr.right() - 1.0, fr.bottom() - 2.0));
            let fresp = ui.interact(body, ui.scope_id().with(("tlfocus", pid)), Sense::click_and_drag());
            let rresp = ui.interact(ruler_r, ui.scope_id().with(("tlruler", pid)), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let near = |pp: Pos2| -> Option<usize> {
                hit_marks.iter().filter(|(c, _)| (c.x - pp.x).abs() <= 9.0 && (c.y - pp.y).abs() <= 11.0).min_by(|a, b| (a.0.x - pp.x).abs().partial_cmp(&(b.0.x - pp.x).abs()).unwrap_or(std::cmp::Ordering::Equal)).map(|x| x.1)
            };
            let span_at = |pp: Pos2| -> Option<usize> { hit_spans.iter().rev().find(|(r, _)| r.contains(pp)).map(|x| x.1) };
            if let Some(hp) = fresp.hover_pos() {
                if let Some(mi) = near(hp) {
                    ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                    let mk = &m.marks[mi];
                    let c = Pos2::new(ax.x(mk.t), hp.y);
                    let _ = c;
                    let tip = format!("{}, {}, {}", tl::clock(mk.t), crate::timeline::called(str_of(&log.events[mk.ev], "r")), str_of(&log.events[mk.ev], "x"));
                    let g = p.layout_no_wrap(tip, sans(11.0), TEXT());
                    let r = Rect::from_min_size(Pos2::new(hp.x + 12.0, hp.y + 14.0), g.size() + Vec2::new(12.0, 6.0));
                    let r = r.translate(Vec2::new((fr.right() - 6.0 - r.right()).min(0.0), 0.0));
                    let tp = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, ui.scope_id().with("tltip")));
                    tp.rect_filled(r, SMALL, BG3());
                    tp.rect_stroke(r, SMALL, Stroke::new(1.0, LINE()), StrokeKind::Inside);
                    tp.galley(Pos2::new(r.left() + 6.0, r.top() + 3.0), g, TEXT());
                } else if fresp.dragged() {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                }
                // wheel over the lanes zooms around the pointer; over the labels (or with Shift) it scrolls / pans
                let (mut dy, mut dx) = (0.0f32, 0.0f32);
                ctx.input(|i| {
                    for e in &i.events {
                        if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e {
                            let mul = match unit {
                                egui::MouseWheelUnit::Point => 1.0,
                                egui::MouseWheelUnit::Line => 40.0,
                                egui::MouseWheelUnit::Page => 400.0,
                            };
                            if modifiers.shift {
                                dx += (delta.y + delta.x) * mul;
                            } else {
                                dy += delta.y * mul;
                                dx += delta.x * mul;
                            }
                        }
                    }
                });
                // (the wheel held down scrolls here too, and does not zoom)
                if hp.x < ax.x0 - 4.0 || self.wheel.on() {
                    if dy != 0.0 {
                        view.vscroll = (view.vscroll - dy).clamp(0.0, max_scroll);
                    }
                } else {
                    if dy != 0.0 {
                        let f = 1.25f64.powf((dy / 40.0) as f64);
                        let tc = ax.t(hp.x.clamp(ax.x0, ax.x1));
                        let (a, b) = (view.g0, view.g1);
                        view.g0 = tc - (tc - a) / f;
                        view.g1 = tc + (b - tc) / f;
                        view.follow = false;
                    }
                    if dx != 0.0 {
                        let w = view.g1 - view.g0;
                        let sh = -(dx as f64) / width_px as f64 * w;
                        view.g0 += sh;
                        view.g1 += sh;
                        view.follow = false;
                    }
                }
            }
            if fresp.drag_started() {
                let pp = ctx.input(|i| i.pointer.press_origin()).unwrap_or_default();
                view.drag = Drag::Pan(view.g0, view.g1, pp.x);
                view.follow = false;
            }
            if fresp.dragged() {
                if let (Drag::Pan(a, b, x0), Some(pp)) = (view.drag, fresp.interact_pointer_pos()) {
                    let sh = -((pp.x - x0) as f64) / width_px as f64 * (b - a);
                    view.g0 = a + sh;
                    view.g1 = b + sh;
                    view.t0 = view.g0;
                    view.t1 = view.g1;
                }
            }
            if fresp.drag_stopped() {
                view.drag = Drag::None;
            }
            if fresp.double_clicked() {
                // (a mark: to where it happened)
                if let Some(mi) = fresp.interact_pointer_pos().and_then(near) {
                    if let Some(n) = log.events[m.marks[mi].ev]["n"].as_u64() {
                        acts.push(TlAct::Spot(n));
                    }
                } else if let Some(si) = fresp.interact_pointer_pos().and_then(span_at) {
                    let s = &m.spans[si];
                    let t1 = if s.open { now_rel } else { s.t1 };
                    let pad = ((t1 - s.t0) * 0.08).max(0.05);
                    view.g0 = s.t0 - pad;
                    view.g1 = t1 + pad;
                    view.follow = false;
                }
            } else if fresp.clicked() {
                if let Some(pp) = fresp.interact_pointer_pos() {
                    if let Some(mi) = near(pp) {
                        view.sel = log.events[m.marks[mi].ev]["n"].as_u64().map(Sel::Mark);
                    } else if let Some(si) = span_at(pp) {
                        view.sel = log.events[m.spans[si].ev]["n"].as_u64().map(Sel::Span);
                    } else {
                        view.sel = None;
                    }
                }
            }
            // the ruler of the zoomed lanes sets the playhead
            if rresp.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if (rresp.clicked() || rresp.dragged()) && rresp.interact_pointer_pos().is_some() {
                let pp = rresp.interact_pointer_pos().unwrap();
                view.play_t = ax.t(pp.x).clamp(0.0, t_end);
                view.follow = false;
            }
            // keys: Space plays / pauses, arrows step through the selected lane's marks, Esc closes the detail
            let typing = ctx.memory(|mm| mm.focused().is_some());
            if !typing && (fresp.hovered() || ovr.hovered() || view.sel.is_some()) {
                if ctx.input(|i| i.key_pressed(egui::Key::Space)) {
                    view.playing = !view.playing;
                    if view.playing {
                        if view.play_t >= t_end - 1e-6 {
                            view.play_t = 0.0;
                        }
                        view.follow = false;
                    }
                }
                if let Some(Sel::Mark(n)) = view.sel {
                    if let Some(&mi) = m.by_n.get(&n) {
                        let lane = &m.lanes[m.marks[mi].lane];
                        let pos = lane.marks.iter().position(|&x| x == mi).unwrap_or(0);
                        let step = if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) { 1i64 } else if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) { -1 } else { 0 };
                        if step != 0 {
                            let np = (pos as i64 + step).clamp(0, lane.marks.len() as i64 - 1) as usize;
                            let nm = &m.marks[lane.marks[np]];
                            view.sel = log.events[nm.ev]["n"].as_u64().map(Sel::Mark);
                            let w = view.g1 - view.g0;
                            if nm.t < view.g0 || nm.t > view.g1 {
                                view.g0 = nm.t - w / 2.0;
                                view.g1 = nm.t + w / 2.0;
                            }
                        }
                    }
                }
                if view.sel.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    view.sel = None;
                }
            }
            clamp_goal(view);
            // ---- the detail: a popover anchored to the mark, or the docked inspector
            let sel_ev: Option<(usize, Sel, Pos2)> = match view.sel {
                Some(Sel::Mark(n)) => m.by_n.get(&n).map(|&mi| {
                    let mk = &m.marks[mi];
                    let yy = lane_y.iter().find(|x| x.0 == mk.lane).map(|x| x.1 + x.2 / 2.0).unwrap_or(-1000.0);
                    (mk.ev, Sel::Mark(n), Pos2::new(ax.x(mk.t), yy))
                }),
                Some(Sel::Span(n)) => m.span_by_n.get(&n).map(|&si| {
                    let s = &m.spans[si];
                    let yy = lane_y.iter().find(|x| x.0 == s.lane).map(|x| x.1 + x.2 / 2.0).unwrap_or(-1000.0);
                    let t1 = if s.open { now_rel } else { s.t1 };
                    let x = ((ax.x(s.t0).max(ax.x0) + ax.x(t1).min(ax.x1)) / 2.0).clamp(ax.x0, ax.x1);
                    (s.ev, Sel::Span(n), Pos2::new(x, yy))
                }),
                None => None,
            };
            if docked {
                let ir = Rect::from_min_max(Pos2::new(content.right() + 12.0, main.top()), main.max);
                panel(&p, ir);
                probe_at("tl:inspector", ir);
                ui.scope_builder(UiBuilder::new().max_rect(ir.shrink2(Vec2::new(14.0, 12.0))), |ui| {
                    match &sel_ev {
                        None => {
                            ui.add_space(TIGHT);
                            ui.label(egui::RichText::new("Click a mark or a bar to see it here.").font(sans(12.0)).color(MUTED()));
                        }
                        Some((ev, sel, _)) => {
                            let det = detail_of(&log.events[*ev], *sel, m, &labels, now_rel);
                            egui::ScrollArea::vertical().id_salt(("tlinsp", pid)).auto_shrink([false, false]).max_height(ir.height() - 70.0).show(ui, |ui| {
                                if let Some(a) = detail_ui(ui, &det, true) {
                                    acts.push(key_act(a));
                                }
                                // the marks around it on its lane
                                if let Sel::Mark(n) = sel {
                                    if let Some(&mi) = m.by_n.get(n) {
                                        let lane = &m.lanes[m.marks[mi].lane];
                                        let pos = lane.marks.iter().position(|&x| x == mi).unwrap_or(0);
                                        ui.add_space(TIGHT);
                                        ui.label(egui::RichText::new("Around it").font(sans(10.0)).color(MUTED()));
                                        let lo = pos.saturating_sub(3);
                                        let hi = (pos + 4).min(lane.marks.len());
                                        for q in lo..hi {
                                            let mk = &m.marks[lane.marks[q]];
                                            let e = &log.events[mk.ev];
                                            let r = ui.horizontal(|ui| {
                                                let (gr, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
                                                glyph(ui.painter(), mk.k, gr.center(), 7.0, 1.0);
                                                ui.label(egui::RichText::new(tl::clock(mk.t)).font(mono(11.0)).color(MUTED()));
                                                ui.label(egui::RichText::new(format!("{}{}", str_of(e, "x"), if q == pos { ", this mark" } else { "" })).font(sans(11.5)).color(if q == pos { TEXT() } else { PRE_TEXT() }));
                                            });
                                            let resp = ui.interact(r.response.rect, ui.scope_id().with(("tlaround", q)), Sense::click());
                                            if resp.clicked() {
                                                view.sel = e["n"].as_u64().map(Sel::Mark);
                                            }
                                        }
                                    }
                                }
                            });
                        }
                    }
                });
            } else if let Some((ev, sel, anchor)) = sel_ev {
                if anchor.y > lanes_top - 10.0 && anchor.y < fr.bottom() && anchor.x >= ax.x0 - 2.0 && anchor.x <= ax.x1 + 2.0 {
                    let det = detail_of(&log.events[ev], sel, m, &labels, now_rel);
                    let w = 340.0f32.min(fr.width() - 20.0);
                    let id = egui::Id::new(("tlpop", pid));
                    let prev_h = ctx.memory(|mm| mm.area_rect(id)).map(|r| r.height()).unwrap_or(160.0);
                    let below = anchor.y + 22.0 + prev_h < fr.bottom() - 6.0 || anchor.y - 22.0 - prev_h < fr.top() + 40.0;
                    let mut x = anchor.x - w * 0.7;
                    x = x.clamp(fr.left() + 8.0, fr.right() - w - 8.0);
                    let top = if below { anchor.y + 20.0 } else { anchor.y - 20.0 - prev_h };
                    let pos = Pos2::new(x, top.max(fr.top() + 4.0));
                    let border = det.border;
                    let area = egui::Area::new(id).order(egui::Order::Foreground).fade_in(false).fixed_pos(pos).show(&ctx, |ui| {
                        let r = egui::Frame::new().fill(BG3()).stroke(Stroke::new(1.0, border)).corner_radius(BOX).inner_margin(pad(WIDE, GAP)).shadow(egui::epaint::Shadow { offset: [0, 4], blur: 18, spread: 0, color: dim(110) }).show(ui, |ui| {
                            ui.set_width(w - 28.0);
                            detail_ui(ui, &det, false)
                        });
                        r.inner
                    });
                    let ar = area.response.rect;
                    probe_at("tl:pop", ar);
                    // the arrow to the mark
                    let ap = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, id));
                    let ax_ = anchor.x.clamp(ar.left() + 14.0, ar.right() - 14.0);
                    if below {
                        ap.add(Shape::convex_polygon(vec![Pos2::new(ax_ - 7.0, ar.top() + 0.5), Pos2::new(ax_ + 7.0, ar.top() + 0.5), Pos2::new(ax_, ar.top() - 7.0)], BG3(), Stroke::NONE));
                    } else {
                        ap.add(Shape::convex_polygon(vec![Pos2::new(ax_ - 7.0, ar.bottom() - 0.5), Pos2::new(ax_ + 7.0, ar.bottom() - 0.5), Pos2::new(ax_, ar.bottom() + 7.0)], BG3(), Stroke::NONE));
                    }
                    if let Some(a) = area.inner {
                        acts.push(key_act(a));
                    }
                }
            }
            if animating || view.playing || (m.live && view.follow) || view.drag != Drag::None {
                ctx.request_repaint_after(std::time::Duration::from_millis(if view.playing || animating { 16 } else { 120 }));
            } else if m.live {
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            }
            let _ = &mut reload;
        }
        if dock_toggle {
            self.pj.tl.dock = !self.pj.tl.dock;
            let _ = crate::util::write_json(&self.be.cfg.state_dir.join("timeline-ui.json"), &json!({"dock": self.pj.tl.dock}));
        }
        if reload {
            self.tl_load(pid);
        }
        for a in acts {
            match a {
                TlAct::Spot(n) => {
                    let p = pid.to_string();
                    self.op(Op::Proj(super::projui::POp::Spot), move |be| be.spot(&p, n));
                }
                TlAct::Sub(s) => self.select(&s),
                TlAct::Chat(s) => self.select(&s),
                TlAct::Board(t) => {
                    self.pj.tab = Tab::Board;
                    self.board_open(pid, t);
                }
                TlAct::Tab(t) => {
                    self.pj.tab = t;
                    if t == Tab::Rules {
                        self.load_policies(pid);
                    }
                }
            }
        }
        let ms = t_frame.elapsed().as_secs_f64() as f32 * 1000.0;
        let perf = &mut self.pj.tl.perf;
        perf.push(ms);
        perf.prims = prims;
        perf.max_prims = perf.max_prims.max(prims);
    }
}

fn key_act(a: TlActKey) -> TlAct {
    match a {
        TlActKey::Spot(n) => TlAct::Spot(n),
        TlActKey::Sub(s) => TlAct::Sub(s),
        TlActKey::Chat(s) => TlAct::Chat(s),
        TlActKey::Board(t) => TlAct::Board(t),
        TlActKey::Tab(t) => TlAct::Tab(t),
    }
}

/// the legend's badge for a lane's model (kept for the inspector's header)
#[allow(dead_code)]
fn lane_badge(ui: &mut egui::Ui, provider: &str) {
    badge(ui, provider);
}
