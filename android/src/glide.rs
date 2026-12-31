// A chat that is followed to its end moves up by a whole line each time one is full: with a quick model several jumps a second, and that
// looks like trembling. Two things make it one even movement:
//   `writing`  the end does not wait for the next line, it moves on while the last one fills: when the new line comes, its room is there
//   `end`      the list follows that like something with weight: its speed never changes at once
// Used by the phone app and by the window on the PC (src\\ui). lab: 24 points at once became less than half a point of change per picture.
use eframe::egui::{self, Rect, Shape, Ui, UiBuilder, vec2};

/// how firmly the list follows (a second: 1 / this), and how far behind it may be before it hurries: a box of code that begins is 80 at once
const FIRM: f32 = 12.0;
const BEHIND: f32 = 120.0;
/// where the end goes is told to the list over this time (seconds), so that it does not start with a jerk either
const TOLD: f32 = 0.05;
/// more than a few lines in one picture is a chat that was opened, not a line that was written: that is there at once
const AT_ONCE: f32 = 120.0;
/// a line that goes again (what the model does right now) and the room of the last line do not move the list back
const HOLD: f32 = 48.0;

/// how high the text is, where its end goes, what the list knows of that, where it stands and how fast it moves (points a second)
#[derive(Clone, Copy, Default, Debug)]
struct Way {
    had: f32,
    to: f32,
    told: f32,
    shown: f32,
    speed: f32,
}
impl Way {
    /// `line`: the room that the line which is being written has filled so far
    fn step(&mut self, high: f32, line: f32, dt: f32) -> f32 {
        let to = high + line;
        if (high - self.had).abs() > AT_ONCE {
            (self.to, self.told, self.shown, self.speed) = (to, to, to, 0.0);
        } else if to > self.to || self.to - high > HOLD {
            self.to = to;
        }
        self.had = high;
        self.told += (self.to - self.told) * (1.0 - (-dt / TOLD).exp());
        let d = self.shown - self.told;
        // (a spring that is just firm enough not to swing, worked out for the whole time that passed: it is the same at 60 and at 120 pictures)
        let w = FIRM * (1.0 + (d.abs() - BEHIND).max(0.0) / BEHIND);
        let (e, b) = ((-w * dt).exp(), self.speed + w * d);
        self.shown = self.told + (d + b * dt) * e;
        self.speed = (self.speed - w * b * dt) * e;
        if (self.shown - self.to).abs() < 0.3 && self.speed.abs() < 4.0 {
            (self.shown, self.told, self.speed) = (self.to, self.to, 0.0);
        }
        self.shown
    }
    fn still(&self) -> bool {
        self.shown == self.to
    }
}
fn line_id() -> egui::Id {
    egui::Id::NULL.with("glide: the last line")
}

/// a text that is still being written was just drawn: how much of its last line is filled is taken from what stands there
pub fn writing(ui: &Ui) {
    let (all, layer) = (ui.max_rect(), ui.layer_id());
    let row = ui.ctx().graphics(|g| {
        let l = g.get(layer)?;
        let n = l.all_entries().len();
        let text = |c: &egui::epaint::ClippedShape| if let Shape::Text(t) = &c.shape { t.galley.rows.last().map(|r| (t.pos.x + r.rect().right(), r.rect().height())) } else { None };
        l.all_entries().skip(n.saturating_sub(40)).filter_map(text).last()
    });
    if let Some((right, high)) = row {
        let part = ((right - all.left()) / all.width().max(1.0)).clamp(0.0, 1.0);
        let now = ui.ctx().cumulative_frame_nr();
        ui.data_mut(|d| d.insert_temp(line_id(), (now, part * high.min(HOLD - 8.0))));
    }
}

/// what `add` draws, in a list that sticks to its end: when it grows, the list follows softly
pub fn end<R>(ui: &mut Ui, key: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = egui::Id::NULL.with(("glide", key));
    let mut child = ui.new_child(UiBuilder::new().id_salt("glide").max_rect(ui.available_rect_before_wrap()).layout(*ui.layout()));
    let r = add(&mut child);
    let used = child.min_rect();
    let mut w: Way = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let (dt, now) = (ui.input(|i| i.stable_dt).clamp(0.0, 0.1), ui.ctx().cumulative_frame_nr());
    let line = ui.data(|d| d.get_temp::<(u64, f32)>(line_id())).filter(|l| l.0 == now).map_or(0.0, |l| l.1);
    let shown = w.step(used.height(), line, dt);
    ui.data_mut(|d| d.insert_temp(id, w));
    if !w.still() {
        ui.ctx().request_repaint();
    }
    // (whole dots, so that letters and boxes move together)
    let dot = ui.ctx().pixels_per_point();
    ui.advance_cursor_after_rect(Rect::from_min_size(used.min, vec2(used.width(), (shown * dot).round() / dot)));
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    /// words of five letters at `rate` letters a second, 46 letters in a line of 24 points, `n` pictures a second: how far the end moves in
    /// a picture at most, how much that changes from one to the next at most, and how far the end is behind at most
    fn write(rate: f32, n: f32) -> (f32, f32, f32) {
        let (mut w, mut most, mut change, mut behind) = (Way::default(), 0.0f32, 0.0f32, 0.0f32);
        let (mut before, mut step) = (w.step(900.0, 0.0, 1.0 / n), 0.0);
        for k in 0..(10.0 * n) as usize {
            let words = (k as f32 / n * rate / 6.0).floor();
            let (lines, part) = ((words / 8.0).floor(), (words % 8.0) / 8.0);
            let high = 900.0 + lines * 24.0;
            let s = w.step(high, part * 24.0, 1.0 / n);
            assert!(s >= before - 0.001, "it goes back");
            if k as f32 > n {
                (most, change, behind) = (most.max(s - before), change.max((s - before - step).abs()), behind.max(high - s));
            }
            (step, before) = (s - before, s);
        }
        (most, change, behind)
    }
    #[test]
    fn the_end_moves_evenly_while_words_come() {
        for (rate, n) in [(40.0, 60.0), (150.0, 60.0), (300.0, 60.0), (150.0, 120.0), (150.0, 30.0)] {
            let (most, change, behind) = write(rate, n);
            // (as far as the text itself grows, and a little more)
            let even = rate / 48.0 * 24.0 / n;
            assert!(most < even * 1.6 + 0.8, "{} letters, {} pictures: {} points in one, {} would be even", rate, n, most, even);
            assert!(change < 0.4 * 60.0 / n + 0.1, "{} letters, {} pictures: the speed changes by {}", rate, n, change);
            assert!(behind < 45.0, "{} letters: {} behind", rate, behind);
        }
        // a very quick one is never far behind
        assert!(write(1200.0, 60.0).2 < 130.0, "{}", write(1200.0, 60.0).2);
    }
    #[test]
    fn it_opens_at_its_end_and_does_not_go_back_for_a_line() {
        let mut w = Way::default();
        assert_eq!(w.step(9000.0, 0.0, 1.0 / 60.0), 9000.0);
        // the line that says what goes on comes and goes
        for high in [9042.0, 9000.0, 9042.0, 9000.0] {
            let was = w.shown;
            for _ in 0..90 {
                assert!(w.step(high, 0.0, 1.0 / 60.0) >= was - 0.001);
            }
            assert_eq!(w.shown, 9042.0);
        }
        // something larger was closed: back to the end
        for _ in 0..120 {
            w.step(8940.0, 0.0, 1.0 / 60.0);
        }
        assert_eq!(w.shown, 8940.0);
    }
}
