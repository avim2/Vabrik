// How a model's words appear while it writes. They arrive in lumps (a word, a pause, half a paragraph), and shown as they
// come the text jumps. `Flow` lets them out at the pace they come in, a whole word at a time, so that a word never starts on
// one line and jumps to the next. Used by the phone app and by the window on the PC (src\ui).

/// what of one growing text is shown
#[derive(Default, Clone, Debug)]
pub struct Flow {
    /// letters let out so far, and how many a second
    shown: f64,
    speed: f64,
    /// how long the text was, when it last grew, and when it began
    len: usize,
    grew: f64,
    began: f64,
    /// the longest pause between two lumps lately, in seconds; it is forgotten within a few seconds of even arrival
    pause: f64,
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
        if self.pause == 0.0 {
            // (an answer often begins with a stop of half a second: a little is kept back for it from the start)
            self.pause = 0.38;
        }
        if n > self.len {
            if self.grew > 0.0 {
                self.pause = self.pause.max((now - self.grew).min(1.5));
            }
            if self.began == 0.0 {
                self.began = now;
            }
            (self.len, self.grew) = (n, now);
        }
        self.pause *= (-dt / 4.0).exp();
        // what is left comes out within about the longest pause seen lately: fast after a lump, slower towards the next one, and so
        // hardly ever to a stop. The pace itself changes softly
        let left = n as f64 - self.shown;
        let mut want = left / if more { (self.pause * 0.8).clamp(0.14, 1.0) } else { 0.15 };
        if more && now - self.began < 0.25 {
            want = want.min(40.0);
        }
        if left > 0.0 {
            want = want.max(25.0);
        }
        self.speed += (want - self.speed) * (1.0 - (-dt / 0.1).exp());
        self.shown = (self.shown + self.speed * dt).min(n as f64);
        if !more && n as f64 - self.shown < 0.5 {
            self.shown = n as f64;
        }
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

/// what stands on the screen while `text` is still being written and `shown` of it is out. A row that is one blank too long is broken before its
/// last word: that word would stand there first and hop to the next row with the word after it. So the blank that follows is laid out with it
/// (and a sign without width behind it, since blanks at an end are cut off)
pub fn so_far(text: &str, shown: &str) -> String {
    let mut s = settled(shown);
    let last = s.rsplit('\n').next().unwrap_or_default();
    // (code does not break, and is left as it is)
    let code = !shown.lines().filter(|l| l.trim_start().starts_with("```")).count().is_multiple_of(2);
    if text[shown.len()..].starts_with([' ', '\t']) && last.trim().len() > 1 && !code {
        s.push_str(" \u{200B}");
    }
    s
}

/// how one answer of a company's model came in on 30 Dec 2026: milliseconds since the piece before, and its letters
#[cfg(test)]
pub const REAL: [(u32, usize); 77] = [
    (0, 15), (484, 8), (0, 15), (0, 26), (0, 13), (0, 14), (0, 3), (0, 20), (0, 23), (0, 22), (32, 28), (50, 16), (44, 12), (361, 23), (0, 4), (0, 6), (0,
    2), (0, 12), (0, 10), (0, 10), (14, 8), (58, 9), (36, 23), (54, 24), (56, 16), (112, 6), (0, 22), (23, 24), (44, 11), (51, 22), (47, 12), (51, 14),
    (44, 22), (231, 14), (0, 18), (0, 15), (0, 19), (0, 21), (49, 19), (50, 17), (48, 21), (51, 20), (54, 15), (46, 22), (49, 19), (145, 10), (0, 17), (0,
    15), (25, 13), (42, 11), (54, 16), (50, 15), (53, 12), (51, 17), (55, 23), (49, 15), (51, 18), (57, 6), (31, 18), (49, 12), (48, 11), (48, 10), (48,
    11), (48, 15), (50, 14), (47, 11), (49, 5), (48, 13), (48, 8), (43, 12), (42, 12), (45, 12), (49, 16), (52, 17), (51, 20), (55, 19), (46, 1),
];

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
    fn a_real_answer_does_not_stop_after_its_first_words() {
        let all = "words of five or six letters ".repeat(80);
        let (mut f, mut t, mut have, mut seen, mut still, mut most, mut lump) = (Flow::default(), 1.0, 0, 0, 0, 0, 0);
        let (mut l, mut next) = (REAL.iter().peekable(), 1.0);
        while l.peek().is_some() {
            while let Some((g, n)) = l.peek() {
                let at = next + *g as f64 / 1000.0;
                if at > t {
                    break;
                }
                (next, have) = (at, have + n);
                l.next();
            }
            let s = f.show(&all[..have], t, l.peek().is_some()).len();
            if s == seen {
                still += 1;
            } else {
                (most, still) = (if seen > 0 { most.max(still) } else { 0 }, 0);
                lump = lump.max(s - seen);
            }
            seen = s;
            t += 1.0 / 60.0;
        }
        // (as it came: stops of 29, 22 and 14 pictures, and 144 letters at once)
        assert!(most <= 11 && lump <= 16, "a stop of {} pictures, {} letters at once", most, lump);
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
    fn the_blank_after_the_last_word_is_there_already() {
        assert_eq!(so_far("one two three", "one two"), "one two \u{200B}");
        assert_eq!(so_far("one two\nthree", "one two"), "one two");
        assert_eq!(so_far("one **two three** four", "one **two"), "one **two** \u{200B}");
        assert_eq!(so_far("one two", "one two"), "one two");
        assert_eq!(so_far("one\n- two", "one\n-"), "one\n");
        assert_eq!(so_far("```\nlet a = 1;", "```\nlet a"), "```\nlet a");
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
