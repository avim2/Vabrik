// The mouse wheel beyond plain scrolling: with Ctrl it zooms the whole window (as Ctrl and + or - do; Ctrl+0 goes back), and held
// down it scrolls what lies under it, faster the farther the mouse goes, as in a browser: up and down, in every page and menu.
use super::{App, theme::*};
use eframe::egui::{self, Event, Key, MouseWheelUnit, PointerButton, Pos2, Stroke, Vec2};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const SIZES: [u32; 13] = [60, 70, 80, 90, 100, 110, 125, 140, 160, 180, 200, 225, 250];
/// a page needs this much room; a window that is narrower shows itself smaller than asked
const NARROW: f32 = 600.0;

/// the next size up or down from here
pub fn step(now: u32, up: bool) -> u32 {
    if up { SIZES.iter().find(|s| **s > now).or(SIZES.last()) } else { SIZES.iter().rev().find(|s| **s < now).or(SIZES.first()) }.copied().unwrap_or(100)
}
/// what a window of this width (in its own points, unzoomed) can show
pub fn fits(want: u32, width: f32) -> f32 {
    let most = (width / NARROW).max(1.0);
    (want as f32 / 100.0).min(most)
}
/// how fast the page goes (points a second) when the mouse is `d` points from where the wheel was pressed
pub fn pace(d: f32) -> f32 {
    let far = (d.abs() - 10.0).max(0.0);
    -d.signum() * (far * 6.0 + far * far * 0.05).min(9000.0)
}

pub struct Wheel {
    pub size: u32,
    file: PathBuf,
    /// turns of the wheel that make no whole step yet
    left: f32,
    held: Option<Held>,
    /// what to say about the size, once
    pub say: bool,
    /// a picture is open: the wheel and the keys are for it (attachui.rs, large)
    pub away: bool,
}
struct Held {
    at: Pos2,
    now: Pos2,
    since: Instant,
    last: Instant,
    /// it was a click: it goes on until the next one
    stays: bool,
    moved: bool,
}
impl Wheel {
    pub fn load(state: &Path) -> Wheel {
        let file = state.join("zoom.json");
        let size = crate::store::read_state(&file, Value::is_object).and_then(|v| v["size"].as_u64()).filter(|s| (60..=250).contains(s)).unwrap_or(100) as u32;
        Wheel { size, file, left: 0.0, held: None, say: false, away: false }
    }
    pub fn set(&mut self, size: u32) {
        self.say = true;
        if size != self.size {
            self.size = size;
            let _ = crate::store::write_json(&self.file, &json!({"size": size}));
        }
    }
    /// is the wheel held down (or clicked) just now? Where a page does something else with the wheel, it scrolls then
    pub fn on(&self) -> bool {
        self.held.is_some()
    }
    /// what the window gets to see of the mouse and the keys (App::raw_input_hook)
    pub fn input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.away {
            self.held = None;
            return;
        }
        let mut out = Vec::with_capacity(raw.events.len());
        for e in std::mem::take(&mut raw.events) {
            match &e {
                Event::MouseWheel { unit, delta, modifiers, .. } if modifiers.command => {
                    self.left += match unit {
                        MouseWheelUnit::Point => delta.y / 50.0,
                        MouseWheelUnit::Line => delta.y,
                        MouseWheelUnit::Page => delta.y.signum(),
                    };
                    while self.left.abs() >= 1.0 {
                        let up = self.left > 0.0;
                        self.left -= self.left.signum();
                        self.set(step(self.size, up));
                    }
                }
                Event::Key { key, pressed, modifiers, .. } if modifiers.command && !modifiers.alt && matches!(key, Key::Plus | Key::Equals | Key::Minus | Key::Num0) => {
                    if *pressed {
                        self.set(match key {
                            Key::Num0 => 100,
                            Key::Minus => step(self.size, false),
                            _ => step(self.size, true),
                        });
                    }
                }
                Event::PointerButton { button: PointerButton::Middle, pressed: true, pos, modifiers } if !modifiers.command => {
                    let t = Instant::now();
                    if self.held.is_some() {
                        self.drop_it(&mut out);
                    } else {
                        self.held = Some(Held { at: *pos, now: *pos, since: t, last: t, stays: false, moved: false });
                    }
                }
                Event::PointerButton { button: PointerButton::Middle, pressed: false, .. } => {
                    if let Some(h) = &mut self.held {
                        if !h.moved && h.since.elapsed().as_millis() < 300 {
                            h.stays = true;
                        } else if !h.stays {
                            self.drop_it(&mut out);
                        }
                    }
                }
                // any other button, a turn of the wheel or a key ends it, and does nothing else
                Event::PointerButton { pressed: true, .. } if self.held.is_some() => self.drop_it(&mut out),
                Event::Key { key: Key::Escape, pressed: true, .. } if self.held.is_some() => self.drop_it(&mut out),
                Event::MouseWheel { .. } if self.held.is_some() => {
                    self.drop_it(&mut out);
                    out.push(e);
                }
                Event::PointerMoved(p) if self.held.is_some() => {
                    // (the window goes on seeing the mouse where the wheel was pressed: that is the page that scrolls)
                    if let Some(h) = &mut self.held {
                        h.now = *p;
                        h.moved |= (h.now.y - h.at.y).abs() > 10.0;
                    }
                }
                Event::PointerGone | Event::WindowFocused(false) => {
                    self.held = None;
                    out.push(e);
                }
                _ => out.push(e),
            }
        }
        if let Some(h) = &mut self.held {
            let t = h.last.elapsed().as_secs_f32().min(0.1);
            h.last = Instant::now();
            let y = pace(h.now.y - h.at.y) * t;
            if y != 0.0 {
                out.push(Event::MouseWheel { unit: MouseWheelUnit::Point, delta: Vec2::new(0.0, y), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() });
            }
            ctx.request_repaint();
        }
        raw.events = out;
    }
    fn drop_it(&mut self, out: &mut Vec<Event>) {
        if let Some(h) = self.held.take() {
            out.push(Event::PointerMoved(h.now));
        }
    }
    /// the size put on, and the mark where the wheel was pressed
    pub fn show(&mut self, ctx: &egui::Context) {
        let z = ctx.zoom_factor();
        // (the pictures of the guide are taken larger, so that they stay sharp in print)
        let want = if super::uitest::guide() { 1.8 } else { fits(self.size, ctx.content_rect().width() * z) };
        if (want - z).abs() > 0.001 {
            ctx.set_zoom_factor(want);
        }
        let Some(h) = &self.held else { return };
        ctx.set_cursor_icon(match h.now.y - h.at.y {
            d if d > 10.0 => egui::CursorIcon::ResizeSouth,
            d if d < -10.0 => egui::CursorIcon::ResizeNorth,
            _ => egui::CursorIcon::ResizeVertical,
        });
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("wheel-held")));
        p.circle(h.at, 13.0, BG2(), Stroke::new(1.0, LINE()));
        for (d, on) in [(-1.0, h.now.y < h.at.y - 10.0), (1.0, h.now.y > h.at.y + 10.0)] {
            let y = h.at.y + d * 7.5;
            let c = if on { TEXT() } else { MUTED() };
            p.add(egui::Shape::convex_polygon(vec![egui::pos2(h.at.x - 3.5, y - d * 3.0), egui::pos2(h.at.x + 3.5, y - d * 3.0), egui::pos2(h.at.x, y + d * 1.0)], c, Stroke::NONE));
        }
        p.circle_filled(h.at, 1.5, MUTED());
    }
}
impl App {
    pub(super) fn wheel_show(&mut self, ctx: &egui::Context) {
        self.wheel.show(ctx);
        if std::mem::take(&mut self.wheel.say) {
            let shown = (ctx.zoom_factor() * 100.0).round() as u32;
            let less = if shown < self.wheel.size { ", as large as this window allows" } else { "" };
            self.toast_good = format!("Size {}%{}", self.wheel.size.min(shown.max(60)), less);
            self.toast = Some((self.toast_good.clone(), self.now() + 1.5));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn raw(events: Vec<Event>) -> egui::RawInput {
        egui::RawInput { events, ..Default::default() }
    }
    fn mid(y: f32, pressed: bool) -> Event {
        Event::PointerButton { pos: Pos2::new(50.0, y), button: PointerButton::Middle, pressed, modifiers: Default::default() }
    }
    fn wheel(y: f32, ctrl: bool) -> Event {
        let m = if ctrl { egui::Modifiers::COMMAND } else { Default::default() };
        Event::MouseWheel { unit: MouseWheelUnit::Line, delta: Vec2::new(0.0, y), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: m }
    }
    #[test]
    fn sizes() {
        assert_eq!((step(100, true), step(100, false), step(250, true), step(60, false)), (110, 90, 250, 60));
        assert_eq!((fits(150, 1280.0), fits(250, 900.0), fits(150, 500.0), fits(80, 500.0)), (1.5, 1.5, 1.0, 0.8));
        assert!(pace(5.0) == 0.0 && pace(60.0) < 0.0 && pace(-60.0) > 0.0 && pace(200.0) < pace(60.0));
    }
    #[test]
    fn ctrl_zooms_and_the_held_wheel_scrolls() {
        let d = std::env::temp_dir().join(format!("qd-wheel-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (ctx, mut w) = (egui::Context::default(), Wheel::load(&d));
        let mut r = raw(vec![wheel(1.0, true), wheel(1.0, true)]);
        w.input(&ctx, &mut r);
        assert!(w.size == 125 && r.events.is_empty(), "no page scrolls on it");
        // kept for the next start
        assert_eq!(Wheel::load(&d).size, 125);
        let key = |key| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND };
        w.input(&ctx, &mut raw(vec![key(Key::Minus)]));
        assert_eq!(w.size, 110);
        w.input(&ctx, &mut raw(vec![key(Key::Num0)]));
        assert_eq!(w.size, 100);
        // a plain turn of the wheel stays what it was
        let mut r = raw(vec![wheel(-1.0, false)]);
        w.input(&ctx, &mut r);
        assert_eq!(r.events.len(), 1);
        // held and drawn down: the page scrolls, and the mouse is seen where it was pressed
        w.input(&ctx, &mut raw(vec![mid(100.0, true)]));
        std::thread::sleep(std::time::Duration::from_millis(5));
        let mut r = raw(vec![Event::PointerMoved(Pos2::new(50.0, 300.0))]);
        w.input(&ctx, &mut r);
        assert!(matches!(r.events[..], [Event::MouseWheel { delta, .. }] if delta.y < 0.0), "{:?}", r.events);
        let mut r = raw(vec![mid(300.0, false)]);
        w.input(&ctx, &mut r);
        assert!(!w.on() && matches!(r.events[..], [Event::PointerMoved(p)] if p.y == 300.0), "{:?}", r.events);
        // a click on the wheel goes on until the next click, which presses nothing
        w.input(&ctx, &mut raw(vec![mid(100.0, true), mid(100.0, false)]));
        assert!(w.on());
        let mut r = raw(vec![Event::PointerButton { pos: Pos2::new(50.0, 100.0), button: PointerButton::Primary, pressed: true, modifiers: Default::default() }]);
        w.input(&ctx, &mut r);
        assert!(!w.on() && !r.events.iter().any(|e| matches!(e, Event::PointerButton { .. })));
        let _ = std::fs::remove_dir_all(&d);
    }
}
