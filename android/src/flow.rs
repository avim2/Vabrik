// How a model's words appear while it writes. They arrive in lumps (a word, a pause, half a paragraph), and shown as they
// come the text jumps. `Flow` lets them out at the pace they come in, a whole word at a time, so that a word never starts on
// one line and jumps to the next. Used by the phone app and by the window on the PC (src\ui).

/// what of one growing text is shown
#[derive(Default, Clone, Debug)]
pub struct Flow {
    /// letters let out so far, and how many a second
    shown: f64,
    speed: f64,
    /// how long the text was, and when it last grew
    len: usize,
    grew: f64,
    /// the usual time between two lumps
    gap: f64,
    last: f64,
    going: bool,
}

impl Flow {
    /// a text that is there already (a chat that was just opened) is shown whole; only what comes from now on flows
    pub fn whole(text: &str) -> Flow {
        let n = text.chars().count();
        Flow { shown: n as f64, len: n, ..Default::default() }
    }
    /// the part of `text` to show at `now` (seconds). `more`: the model is still writing it
    pub fn show<'a>(&mut self, text: &'a str, now: f64, more: bool) -> &'a str {
        let n = text.chars().count();
        if n < self.len {
            // another text than before
            *self = Flow::default();
        }
        // (the first picture, or the first after the app was away: no time has passed that could count)
        let dt = if self.last == 0.0 { 0.0 } else { (now - self.last).clamp(0.0, 0.1) };
        self.last = now;
        if n > self.len {
            if self.grew > 0.0 {
                let g = (now - self.grew).clamp(0.02, 1.5);
                self.gap = if self.gap == 0.0 { g } else { self.gap * 0.7 + g * 0.3 };
            }
            (self.len, self.grew) = (n, now);
            // even until the next lump is due, then the next one is there
            let new = (n as f64 - self.shown) / (self.gap * 1.2).clamp(0.12, 1.2);
            self.speed = if self.speed == 0.0 { new } else { self.speed * 0.4 + new * 0.6 };
        }
        let left = n as f64 - self.shown;
        let speed = if more { self.speed.max(left / 1.5) } else { self.speed.max(left / 0.3) }.max(30.0);
        self.shown = (self.shown + speed * dt).min(n as f64);
        self.going = self.shown < n as f64;
        if !self.going {
            return if more { words(text, n) } else { text };
        }
        words(text, self.shown as usize)
    }
    /// something is still to come out: draw the next picture at once
    pub fn going(&self) -> bool {
        self.going
    }
}

/// the first `n` letters without a word that is cut in the middle. A text that has no gaps (Chinese, a long address) flows by letters
fn words(text: &str, n: usize) -> &str {
    let end = text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
    let cut = &text[..end];
    if text[end..].starts_with(char::is_whitespace) || cut.ends_with(char::is_whitespace) {
        return cut.trim_end();
    }
    match cut.rfind(char::is_whitespace) {
        Some(i) if cut.len() - i < 30 => cut[..i].trim_end(),
        None if cut.len() < 30 => "",
        _ => cut,
    }
}

/// a text that is still being written, so that its last line looks as it will when it is finished: bold or code that was
/// opened and not closed yet is closed here, and marks that nothing follows yet are left out
pub fn settled(text: &str) -> String {
    let mut fence = false;
    for l in text.lines() {
        if l.trim_start().starts_with("```") {
            fence = !fence;
        }
    }
    let at = text.rfind('\n').map_or(0, |i| i + 1);
    let (head, last) = text.split_at(at);
    if fence {
        return text.to_string();
    }
    let mut l = last.trim_end().to_string();
    // a lone mark at the end: nobody knows yet what it is
    for m in ["**", "`", "*", "#", "-"] {
        if l.trim_start() == m || (m != "-" && m != "#" && l.ends_with(&format!(" {}", m))) {
            l.truncate(l.len() - m.len());
            break;
        }
    }
    if !l.matches('`').count().is_multiple_of(2) {
        l.push('`');
    } else if !l.matches("**").count().is_multiple_of(2) {
        l.push_str("**");
    }
    format!("{}{}", head, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lumps of 60 letters every 0.4 s, drawn 60 times a second: how many letters come with each picture
    fn run(lump: usize, every: f64) -> (Vec<usize>, f64) {
        let all = "words of five or six letters ".repeat(60);
        let (mut f, mut t, mut have, mut seen, mut steps, mut lag) = (Flow::default(), 1.0, 0, 0, vec![], 0.0f64);
        let mut next = 1.0;
        while have < all.len() {
            if t >= next {
                have = (have + lump).min(all.len());
                next += every;
            }
            let s = f.show(&all[..have], t, true).len();
            assert!(s >= seen, "text never goes back");
            steps.push(s - seen);
            seen = s;
            lag = lag.max((have - s) as f64 / (lump as f64 / every));
            t += 1.0 / 60.0;
        }
        (steps, lag)
    }
    #[test]
    fn lumps_come_out_evenly() {
        let (steps, lag) = run(60, 0.4);
        // after the start: never more than two words at once, and never a long stop
        let late = &steps[60..];
        assert!(*late.iter().max().unwrap() <= 14, "{:?}", late);
        let stop = late.split(|s| *s > 0).map(|z| z.len()).max().unwrap();
        assert!(stop <= 12, "a stop of {} pictures", stop);
        assert!(lag < 1.2, "{} s behind", lag);
    }
    #[test]
    fn a_fast_model_is_not_held_back() {
        let (_, lag) = run(200, 0.1);
        assert!(lag < 0.8, "{} s behind", lag);
    }
    #[test]
    fn the_end_comes_quickly_and_whole() {
        let mut f = Flow::default();
        let t = "one two three four five six seven eight nine ten.";
        f.show(t, 1.0, true);
        let mut n = 0;
        while f.show(t, 1.0 + n as f64 / 60.0, false) != t {
            n += 1;
            assert!(n < 40, "still not whole");
        }
        assert!(!f.going());
        assert_eq!(Flow::whole(t).show(t, 5.0, false), t);
    }
    #[test]
    fn no_word_is_cut_and_a_text_without_gaps_flows_too() {
        assert_eq!(words("the quick brown fox", 6), "the");
        assert_eq!(words("the quick brown fox", 9), "the quick");
        let zh = "\u{4f60}\u{597d}".repeat(40);
        assert_eq!(words(&zh, 50).chars().count(), 50);
    }
    #[test]
    fn an_unfinished_line_looks_finished() {
        assert_eq!(settled("a **bold"), "a **bold**");
        assert_eq!(settled("a **bold** word"), "a **bold** word");
        assert_eq!(settled("run `cargo"), "run `cargo`");
        assert_eq!(settled("first\nsecond **"), "first\nsecond ");
        assert_eq!(settled("list:\n-"), "list:\n");
        assert_eq!(settled("```\nlet a = 1 **"), "```\nlet a = 1 **");
    }
}
