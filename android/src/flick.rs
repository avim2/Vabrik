// How a list runs on after the finger let it go. egui takes the speed over a whole tenth of a second (a very short flick counts as none), forgets
// what speed is left when the next flick comes, and brakes a fast list as hard as a slow one. Here: the speed the finger had at its end, flicks in one direction add up, a fast list runs as far as Android's own
// lists do and a slow one no shorter than before, and a finger on a list that runs only stops it.
use eframe::egui::{self, scroll_area::ScrollAreaOutput, Event, Id, Rect, ScrollArea, Sense, Ui};

/// the speed is taken from the finger's last moments (seconds)
const OVER: f64 = 0.05;
/// a finger that rested this long before it left did not flick
const RESTED: f64 = 0.05;
/// flicks add up while the next finger comes and goes within this time
const AGAIN: f64 = 0.4;
/// points a second: less is no flick; Android's most for one flick; the most for several
const LEAST: f32 = 50.0;
const ONE: f32 = 8000.0;
const ALL: f32 = 20000.0;
/// faster than this, a finger that comes down only stops the list
const STOPS: f32 = 150.0;
/// a slow list: the speed falls to a third in this time (egui's own rule)
const TAIL: f32 = 0.5;
/// a fast one: Android's rule (OverScroller), where a flick of v runs 778.4 * (0.35 v / 778.4) ^ 1.7363 points. As a brake: BRAKE * v ^ (1 - E)
const E: f32 = 0.7363;
const BRAKE: f32 = 479.5;

#[derive(Clone, Default)]
struct Run {
    /// points a second, positive: further down the list
    speed: f32,
    /// the speed the list had when the finger came, and when that was
    before: f32,
    came: f64,
    /// where the finger was, and when
    marks: Vec<(f64, f32)>,
    // from the picture before
    area: Option<Id>,
    at: f32,
    most: f32,
    rect: Option<Rect>,
    seen: f64,
}

/// `speed` (0 or more) after `dt` seconds, and the way it went: of the two brakes always the softer one. Does not depend on how many pictures there are
fn slower(speed: f32, dt: f32) -> (f32, f32) {
    let (mut v, mut dt, mut way) = (speed, dt, 0.0);
    // (below this speed egui's brake is the softer one)
    let turn = (BRAKE * TAIL).powf(1.0 / E);
    if v > turn {
        let t = ((v.powf(E) - turn.powf(E)) / (BRAKE * E)).min(dt);
        let next = (v.powf(E) - BRAKE * E * t).max(0.0).powf(1.0 / E);
        way = (v.powf(1.0 + E) - next.powf(1.0 + E)) / (BRAKE * (1.0 + E));
        (v, dt) = (next, dt - t);
    }
    let next = v * (-dt / TAIL).exp();
    way += TAIL * (v - next);
    (if next * TAIL < 0.5 { 0.0 } else { next }, way)
}

/// the finger's speed at its end, in points a second
fn speed(marks: &[(f64, f32)], now: f64, dt: f64) -> f32 {
    let Some((&(end, y), rest)) = marks.split_last() else { return 0.0 };
    if now - end > RESTED + dt {
        return 0.0;
    }
    // the oldest mark within the time, or else the one before the last
    let Some(&(t0, y0)) = rest.iter().find(|m| end - m.0 <= OVER).or(rest.last()) else { return 0.0 };
    // (several marks in one picture have one time)
    let t = if end - t0 > 0.001 { end - t0 } else { dt.max(0.004) };
    ((y - y0) as f64 / t) as f32
}

/// the innermost list around what is being drawn, when it has more than it shows: a finger on a text field moves that one (typing.rs)
pub fn around(ctx: &egui::Context) -> Option<Id> {
    ctx.data(|d| d.get_temp(Id::NULL.with("list around"))).flatten()
}
fn inside(ctx: &egui::Context, to: Option<Id>) {
    ctx.data_mut(|d| d.insert_temp(Id::NULL.with("list around"), to));
}

/// a list that goes up and down
pub fn list<R>(ui: &mut Ui, key: &str, area: ScrollArea, add: impl FnOnce(&mut Ui) -> R) -> ScrollAreaOutput<R> {
    let id = ui.scope_id().with(("flick", key));
    let mut r: Run = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let (now, dt, pressed, moved) = ui.input(|i| {
        // (a finger's last way and its end can come in one picture: then there is no place any more, only what happened)
        let moved = i.events.iter().rev().find_map(|e| if let Event::PointerMoved(p) = e { Some(p.y) } else { None });
        (i.time, i.stable_dt.min(0.1), i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten(), moved)
    });
    // (a page that was left while it ran stands still when it comes back)
    if now - r.seen > 0.3 {
        (r.speed, r.before) = (0.0, 0.0);
        r.marks.clear();
    }
    let ctx = ui.ctx().clone();
    let mut area = area;
    if let Some(p) = pressed.filter(|p| r.rect.is_some_and(|x| x.contains(*p))) {
        r.before = std::mem::take(&mut r.speed);
        r.came = now;
        r.marks = vec![(now, p.y)];
    } else if r.area.is_some_and(|a| ctx.is_being_dragged(a)) {
        if let Some(y) = moved {
            r.marks.push((now, y));
            r.marks.retain(|m| now - m.0 < 0.2);
        }
    } else if r.area.is_some() && ctx.drag_stopped_id() == r.area {
        if let Some((y, last)) = moved.zip(r.marks.last().copied()) {
            if y != last.1 {
                r.marks.push((now, y));
                // (egui does not go this last bit with the finger)
                r.at -= y - last.1;
            }
        }
        // (the list goes against the finger)
        let mut v = -speed(&r.marks, now, dt as f64).clamp(-ONE, ONE);
        let since = now - r.came;
        if v.abs() < LEAST {
            v = 0.0;
        } else if since < AGAIN && r.before * v > 0.0 {
            v += slower(r.before.abs(), since as f32).0 * v.signum();
        }
        // (pulled over its end: egui lets it spring back)
        r.speed = if (0.0..=r.most).contains(&r.at) { v.clamp(-ALL, ALL) } else { 0.0 };
        r.marks.clear();
    }
    if r.speed != 0.0 {
        let (v, way) = slower(r.speed.abs(), dt);
        let to = r.at + way * r.speed.signum();
        r.speed = if to <= 0.0 || to >= r.most { 0.0 } else { v * r.speed.signum() };
        area = area.vertical_scroll_offset(to.clamp(0.0, r.most.max(0.0)));
        ctx.request_repaint();
    }
    // egui's own running on is off for this list, and on again for what stands in it
    let own = ui.spacing().scroll.kinetic;
    ui.spacing_mut().scroll.kinetic.decay_time = 0.0;
    let outer = around(&ctx);
    if r.most > 0.5 && r.area.is_some() {
        inside(&ctx, r.area);
    }
    let out = area.show(ui, |ui| {
        ui.spacing_mut().scroll.kinetic = own;
        add(ui)
    });
    inside(&ctx, outer);
    ui.spacing_mut().scroll.kinetic = own;
    // while it runs, a finger's press goes to this and not to what happens to be under it
    if r.speed.abs() > STOPS {
        ui.interact(out.inner_rect, id.with("stops"), Sense::click());
    }
    r.area = Some(out.id.with("area"));
    r.at = out.state.unclamped_offset().y;
    r.most = (out.content_size.y - out.inner_rect.height()).max(0.0);
    r.rect = Some(out.inner_rect);
    r.seen = now;
    ui.data_mut(|d| d.insert_temp(id, r));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2, PointerButton, TouchPhase};

    /// a list of 2,000 lines on a phone's screen, and a finger on it
    struct Bench {
        ctx: egui::Context,
        time: f64,
        dt: f64,
        own: bool,
        at: f32,
        most: f32,
        pressed: usize,
        away: bool,
    }
    impl Bench {
        fn new(rate: f64, own: bool) -> Bench {
            let mut b = Bench { ctx: egui::Context::default(), time: 1.0, dt: 1.0 / rate, own, at: 0.0, most: 0.0, pressed: 0, away: false };
            // (egui believes in a touch screen only after a first touch; the app tells it so at its start, typing.rs)
            b.frame(vec![Self::touch(TouchPhase::Cancel, 0.0)]);
            b.frame(vec![]);
            b.frame(vec![]);
            b
        }
        fn frame(&mut self, events: Vec<Event>) {
            self.time += self.dt;
            let input = egui::RawInput { time: Some(self.time), events, predicted_dt: self.dt as f32, screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 800.0))), ..Default::default() };
            let (own, away) = (self.own, self.away);
            let (mut at, mut most, mut pressed) = (self.at, self.most, 0);
            let mut o = self.ctx.clone().run_ui(input, |ui| {
                if away {
                    return;
                }
                let area = ScrollArea::vertical().id_salt("list").auto_shrink(false);
                let body = |ui: &mut Ui| (0..2000).filter(|n| ui.add_sized([380.0, 40.0], egui::Button::new(format!("line {}", n))).clicked()).count();
                let out = if own { list(ui, "list", area, body) } else { area.show(ui, body) };
                (at, most) = (out.state.unclamped_offset().y, out.content_size.y - out.inner_rect.height());
                pressed += out.inner;
            });
            o.textures_delta.clear();
            (self.at, self.most) = (at, most);
            self.pressed += pressed;
        }
        // as winit tells of a finger: the touch itself, and the pointer that goes with it
        fn touch(phase: TouchPhase, y: f32) -> Event {
            Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos: pos2(200.0, y), force: None }
        }
        fn button(y: f32, pressed: bool) -> Event {
            Event::PointerButton { pos: pos2(200.0, y), button: PointerButton::Primary, pressed, modifiers: Default::default() }
        }
        fn down(&mut self, y: f32) {
            self.frame(vec![Self::touch(TouchPhase::Start, y), Event::PointerMoved(pos2(200.0, y)), Self::button(y, true)]);
        }
        fn to(&mut self, y: f32) {
            self.frame(vec![Self::touch(TouchPhase::Move, y), Event::PointerMoved(pos2(200.0, y))]);
        }
        fn up(&mut self, y: f32) {
            self.frame(vec![Self::touch(TouchPhase::End, y), Self::button(y, false), Event::PointerGone]);
        }
        /// a finger goes `way` points in `secs`, faster and faster, as a finger does
        fn flick(&mut self, way: f32, secs: f64) {
            let from = if way < 0.0 { 600.0 } else { 200.0 };
            self.down(from);
            let n = (secs / self.dt).round().max(1.0) as usize;
            for i in 1..=n {
                self.to(from + way * (i as f32 / n as f32).powf(1.5));
            }
            self.up(from + way);
        }
        fn wait(&mut self, secs: f64) {
            for _ in 0..(secs / self.dt).round() as usize {
                self.frame(vec![]);
            }
        }
        /// how far it goes in all when it is left alone
        fn rest(&mut self) -> f32 {
            self.wait(6.0);
            let at = self.at;
            self.wait(0.2);
            assert_eq!(at, self.at, "it still runs after six seconds");
            at
        }
    }

    #[test]
    fn a_fast_list_runs_as_far_as_androids_and_a_slow_one_no_shorter_than_before() {
        let whole = |v: f32| {
            let (mut v, mut way) = (v, 0.0);
            while v > 0.0 {
                let (n, w) = slower(v, 1.0 / 60.0);
                (v, way) = (n, way + w);
            }
            way
        };
        for v in [100.0, 500.0, 1000.0, 1700.0, 1720.0, 3000.0, 5000.0, 8000.0, 20000.0f32] {
            let (w, android, egui) = (whole(v), 778.4 * (0.35 * v / 778.4).powf(1.7363), v * TAIL);
            println!("{} points a second: {:.0} points, Android {:.0}, egui {:.0}", v, w, android, egui);
            assert!(w > android * 0.99 && w > egui * 0.99 - 1.0, "{}: {} is shorter than {} or {}", v, w, android, egui);
            assert!(w < android.max(egui) + 600.0, "{}: {} is much further than {} and {}", v, w, android, egui);
        }
        // one step or many: the same
        let (a, wa) = slower(9000.0, 0.8);
        let (mut b, mut wb) = (9000.0, 0.0);
        (0..96).for_each(|_| {
            let (n, w) = slower(b, 0.8 / 96.0);
            (b, wb) = (n, wb + w);
        });
        assert!((a - b).abs() < a * 0.01 && (wa - wb).abs() < wa * 0.01, "{} {} and {} {}", a, wa, b, wb);
    }

    #[test]
    fn a_flick_is_as_fast_as_the_finger_was_and_flicks_add_up() {
        for rate in [30.0, 60.0, 120.0] {
            let go = |own: bool, flicks: usize| {
                let mut b = Bench::new(rate, own);
                let mut ways = vec![];
                for _ in 0..flicks {
                    let from = b.at;
                    b.flick(-300.0, 0.1);
                    b.wait(0.15);
                    ways.push(b.at - from);
                }
                (b.rest(), ways)
            };
            let ((egui1, _), (own1, _), (egui4, _), (own4, ways)) = (go(false, 1), go(true, 1), go(false, 4), go(true, 4));
            println!("{} pictures a second: one flick {:.0} (egui {:.0}), four {:.0} (egui {:.0}), {:?}", rate, own1, egui1, own4, egui4, ways);
            assert!(own1 > egui1 * 1.2, "{}: one flick goes {} and went {}", rate, own1, egui1);
            assert!(own4 > egui4 * 2.0, "{}: four flicks go {} and went {}", rate, own4, egui4);
            assert!(ways.windows(2).all(|w| w[1] > w[0] * 1.1), "{}: they do not add up: {:?}", rate, ways);
        }
    }

    #[test]
    fn a_very_short_flick_counts() {
        let mut b = Bench::new(60.0, true);
        b.down(600.0);
        b.to(560.0);
        b.up(560.0);
        assert!(b.rest() > 400.0, "it went {}", b.at);
    }

    #[test]
    fn it_is_the_same_however_many_pictures_there_are() {
        let way = |rate| {
            let mut b = Bench::new(rate, true);
            // (an even finger: what is measured does not depend on where the pictures fall)
            b.down(600.0);
            let n = (0.1 / b.dt).round() as usize;
            (1..=n).for_each(|i| b.to(600.0 - 250.0 * i as f32 / n as f32));
            b.up(350.0);
            b.rest()
        };
        let (a, b, c) = (way(30.0), way(60.0), way(120.0));
        assert!((a - b).abs() < b * 0.1 && (c - b).abs() < b * 0.1, "{} {} {}", a, b, c);
    }

    #[test]
    fn a_finger_that_rests_does_not_flick_and_the_other_way_does_not_add() {
        let mut b = Bench::new(60.0, true);
        b.down(600.0);
        (1..=6).for_each(|i| b.to(600.0 - 40.0 * i as f32));
        b.wait(0.15);
        b.up(360.0);
        let at = b.at;
        assert!(at > 200.0 && (b.rest() - at).abs() < 1.0, "it ran on from {} to {}", at, b.at);
        // down fast, then one gentle flick back: it goes back, no more than that flick alone
        (0..3).for_each(|_| {
            b.flick(-300.0, 0.1);
            b.wait(0.1);
        });
        let from = b.at;
        b.flick(120.0, 0.1);
        let back = from - b.rest();
        assert!(back > 150.0 && back < 1500.0, "it went back {}", back);
    }

    #[test]
    fn a_finger_on_a_running_list_stops_it_and_presses_nothing() {
        let mut b = Bench::new(60.0, true);
        b.flick(-300.0, 0.1);
        b.wait(0.3);
        let at = b.at;
        b.wait(0.05);
        assert!(b.at > at + 20.0, "it does not run");
        b.down(400.0);
        let at = b.at;
        b.wait(0.05);
        b.up(400.0);
        assert_eq!((b.rest(), b.pressed), (at, 0), "it went on, or pressed what was under the finger");
        // a list that stands is pressed as ever
        b.down(400.0);
        b.wait(0.05);
        b.up(400.0);
        b.wait(0.1);
        assert_eq!(b.pressed, 1);
    }

    #[test]
    fn it_ends_at_its_ends_and_does_not_run_on_after_a_page_was_left() {
        let mut b = Bench::new(60.0, true);
        for _ in 0..60 {
            b.flick(-300.0, 0.1);
            b.wait(0.1);
        }
        assert!((b.rest() - b.most).abs() < 1.0, "{} of {}", b.at, b.most);
        for _ in 0..60 {
            b.flick(300.0, 0.1);
            b.wait(0.1);
        }
        assert!(b.rest().abs() < 1.0, "{}", b.at);
        b.flick(-300.0, 0.1);
        b.wait(0.1);
        let at = b.at;
        b.away = true;
        b.wait(1.0);
        b.away = false;
        assert!((b.rest() - at).abs() < 1.0, "it ran on from {} to {}", at, b.at);
    }
}
