// Which part of a run the timeline shows (views.rs, timeline_page): two fingers bring it closer, one finger moves it sideways.
// Everything here is seconds from the run's beginning.

/// closer than this many seconds across the screen there is nothing more to see
const LEAST: f64 = 5.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    a: f64,
    /// not after `a`: the whole run
    b: f64,
    /// how long the run was when this was chosen
    end: f64,
}
impl Part {
    pub fn on(&self) -> bool {
        self.b > self.a
    }
    /// from .. to, of a run that is `end` long
    pub fn of(&self, end: f64) -> (f64, f64) {
        if self.on() { (self.a, self.b) } else { (0.0, end) }
    }
    fn set(&mut self, a: f64, wide: f64, end: f64) {
        *self = if wide >= end * 0.995 { Part::default() } else { let a = a.clamp(0.0, end - wide); Part { a, b: a + wide, end } };
    }
    /// so many times as close as now; what lies at `at` (0: the left edge, 1: the right one) stays there
    pub fn by(&mut self, f: f64, at: f64, end: f64) {
        if !f.is_finite() || f <= 0.0 {
            return;
        }
        let ((a, b), at) = (self.of(end), at.clamp(0.0, 1.0));
        let wide = ((b - a) / f).clamp(LEAST.min(end), end);
        self.set(a + at * (b - a - wide), wide, end);
    }
    /// later (or earlier) by so many times what is shown
    pub fn moved(&mut self, by: f64, end: f64) {
        if self.on() && by.is_finite() {
            let wide = self.b - self.a;
            self.set(self.a + by * wide, wide, end);
        }
    }
    /// the run is `end` long now: a view that reached to its end still does
    pub fn keep(&mut self, end: f64) {
        if self.on() && end != self.end {
            let wide = self.b - self.a;
            let a = if self.end - self.b < 0.5 { end - wide } else { self.a };
            self.set(a, wide, end);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(p: Part, end: f64, a: f64, b: f64) -> bool {
        let x = p.of(end);
        (x.0 - a).abs() < 1e-6 && (x.1 - b).abs() < 1e-6
    }
    #[test]
    fn what_lies_between_the_fingers_stays_there() {
        let mut p = Part::default();
        assert!(!p.on() && near(p, 1000.0, 0.0, 1000.0));
        p.by(4.0, 0.5, 1000.0);
        assert!(p.on() && near(p, 1000.0, 375.0, 625.0));
        // the second at 0.2 of the width is the same after it
        let t = 375.0 + 0.2 * 250.0;
        p.by(2.0, 0.2, 1000.0);
        let (a, b) = p.of(1000.0);
        assert!((a + 0.2 * (b - a) - t).abs() < 1e-6 && (b - a - 125.0).abs() < 1e-6);
        // as far out again: the whole run, and nothing beside it
        p.by(0.01, 0.9, 1000.0);
        assert!(!p.on());
        // a finger gone wrong changes nothing, and there is an end to coming closer
        p.by(f64::NAN, 0.5, 1000.0);
        p.by(0.0, 0.5, 1000.0);
        assert!(!p.on());
        p.by(1e9, 1.0, 1000.0);
        assert!(near(p, 1000.0, 995.0, 1000.0));
        // a run shorter than that has nothing to come closer to
        let mut s = Part::default();
        s.by(3.0, 0.5, 4.0);
        assert!(!s.on());
    }
    #[test]
    fn it_moves_no_farther_than_the_run() {
        let mut p = Part::default();
        p.moved(0.5, 1000.0);
        assert!(!p.on());
        p.by(10.0, 0.0, 1000.0);
        p.moved(0.5, 1000.0);
        assert!(near(p, 1000.0, 50.0, 150.0));
        p.moved(-3.0, 1000.0);
        assert!(near(p, 1000.0, 0.0, 100.0));
        p.moved(99.0, 1000.0);
        assert!(near(p, 1000.0, 900.0, 1000.0));
    }
    #[test]
    fn a_run_that_goes_on_is_followed_only_from_its_end() {
        let mut p = Part::default();
        p.by(10.0, 1.0, 1000.0);
        p.keep(1060.0);
        assert!(near(p, 1060.0, 960.0, 1060.0));
        p.moved(-2.0, 1060.0);
        p.keep(1200.0);
        assert!(near(p, 1200.0, 760.0, 860.0));
        // another, shorter run
        p.keep(300.0);
        assert!(near(p, 300.0, 200.0, 300.0));
        p.keep(80.0);
        assert!(!p.on());
    }
}
