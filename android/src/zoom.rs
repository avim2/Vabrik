// A picture that is looked at closely: how large it is shown and which part of it, for the phone app (compose.rs, photo) and for the
// window (../../src/ui/attachui.rs, large).
// Everything is measured from the place the whole picture is centred on, in points.
use eframe::egui::{vec2, Rect, Vec2};

/// how fast it goes to a size that was chosen with a double tap or a button (a third of the way is left after a fourteenth of a second)
const PACE: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zoom {
    /// 1: the whole picture
    pub k: f32,
    /// where the picture's middle is
    pub mid: Vec2,
    /// on its way to this size, around this place
    to: Option<(f32, Vec2)>,
}
impl Default for Zoom {
    fn default() -> Zoom {
        Zoom { k: 1.0, mid: Vec2::ZERO, to: None }
    }
}
impl Zoom {
    /// is it larger than the whole picture?
    pub fn on(&self) -> bool {
        self.to.map_or(self.k, |t| t.0) > 1.01
    }
    /// so many times as large as now; what lies at `at` stays there
    pub fn by(&mut self, f: f32, at: Vec2, most: f32) {
        self.to = None;
        self.step(f, at, most);
    }
    fn step(&mut self, f: f32, at: Vec2, most: f32) {
        if !f.is_finite() || f <= 0.0 {
            return;
        }
        let k = (self.k * f).clamp(1.0, most.max(1.0));
        self.mid = at + (self.mid - at) * (k / self.k);
        self.k = k;
    }
    pub fn moved(&mut self, d: Vec2) {
        self.to = None;
        self.mid += d;
    }
    /// goes there softly
    pub fn go(&mut self, k: f32, at: Vec2) {
        self.to = Some((k.max(1.0), at));
    }
    /// between two pictures of the screen: the next step of the way (true: there is more to go), and nothing beside the picture where
    /// there could be picture. `whole`: its size as a whole; `win`: the part of the screen that is free for it
    pub fn tick(&mut self, dt: f32, most: f32, whole: Vec2, win: Rect) -> bool {
        if let Some((k, at)) = self.to {
            let k = k.min(most.max(1.0));
            let f = k / self.k;
            if (f - 1.0).abs() < 0.004 {
                self.step(f, at, most);
                // (to the dot: a product of two roundings is not)
                (self.k, self.to) = (k, None);
            } else {
                self.step(f.powf(1.0 - (-dt.clamp(0.0, 0.1) * PACE).exp()), at, most);
            }
        }
        let s = whole * self.k;
        self.mid = vec2(held(self.mid.x, s.x, win.left(), win.right()), held(self.mid.y, s.y, win.top(), win.bottom()));
        self.to.is_some()
    }
}
/// the middle of something `s` long between `a` and `b`: longer than that it leaves no gap, shorter it stands as near to 0 as it fits
fn held(mid: f32, s: f32, a: f32, b: f32) -> f32 {
    // (min and max instead of clamp, which wants its two ends in order: at the size that just fits they can change places by a rounding)
    if s > b - a { mid.max(b - s / 2.0).min(a + s / 2.0) } else { 0.0f32.max(a + s / 2.0).min(b - s / 2.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;
    /// a screen of 400 x 800 whose last 100 points belong to a row of buttons
    fn win() -> Rect {
        Rect::from_min_max(pos2(-200.0, -400.0), pos2(200.0, 300.0))
    }
    const WHOLE: Vec2 = vec2(400.0, 300.0);

    #[test]
    fn what_is_under_the_finger_stays_there() {
        let mut z = Zoom::default();
        assert!(!z.on());
        let at = vec2(100.0, -50.0);
        // (which part of the picture lies there: from its middle, in parts of its size)
        let part = |z: &Zoom| (at - z.mid) / (WHOLE * z.k);
        let was = part(&z);
        z.by(4.0, at, 8.0);
        z.tick(0.016, 8.0, WHOLE, win());
        let now = part(&z);
        assert!(z.on() && z.k == 4.0 && (now - was).length() < 0.001, "{:?} {:?}", was, now);
        // no larger than it may be, and never smaller than whole
        z.by(100.0, at, 8.0);
        assert_eq!(z.k, 8.0);
        z.by(0.001, at, 8.0);
        assert_eq!(z.k, 1.0);
        z.by(f32::NAN, at, 8.0);
        assert_eq!(z.k, 1.0);
    }
    #[test]
    fn no_gap_beside_it_and_the_whole_one_stands_in_the_middle() {
        let mut z = Zoom::default();
        z.moved(vec2(70.0, 900.0));
        z.tick(0.016, 8.0, WHOLE, win());
        assert_eq!(z.mid, Vec2::ZERO);
        // three times as large (1200 x 900): it can be moved until its edges are at the screen's, and to above the buttons
        z.by(3.0, Vec2::ZERO, 8.0);
        for (d, mid) in [(vec2(5000.0, 5000.0), vec2(400.0, 50.0)), (vec2(-5000.0, -5000.0), vec2(-400.0, -150.0))] {
            z.moved(d);
            z.tick(0.016, 8.0, WHOLE, win());
            assert_eq!(z.mid, mid);
        }
    }
    #[test]
    fn a_double_tap_goes_there_and_back() {
        let mut z = Zoom::default();
        let at = vec2(-150.0, 100.0);
        for (k, on) in [(2.5, true), (1.0, false)] {
            z.go(k, at);
            assert_eq!(z.on(), on);
            let n = (0..200).take_while(|_| z.tick(0.016, 8.0, WHOLE, win())).count();
            assert!((5..60).contains(&n), "{}", n);
            assert_eq!((z.k, z.on()), (k, on));
        }
        assert_eq!(z.mid, Vec2::ZERO);
        // a finger that moves it ends the way
        z.go(2.5, at);
        z.moved(vec2(1.0, 0.0));
        assert!(!z.tick(0.016, 8.0, WHOLE, win()) && z.k == 1.0);
    }
}
