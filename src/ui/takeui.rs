// Talking into the message box. (The owner's friend, 28 Dec 2026: "make voice record not click to hold down. Just make it a toggle ...
// it's editable as you're talking ... it erases what was there"; .)
//
// A quick click on the microphone (or F9) begins a take, the next one ends it and the words stay in the box; Enter sends them, also in
// the middle of a take. Held down, it is a take for as long as it is held, and goes out when it is let go. While somebody speaks, the
// phrase they are in is read again and again (engine.rs) and stands in the box as far as it is known; what the owner changes meanwhile
// stays as they wrote it, and the next words follow behind it. Nothing that stood in the box is ever taken away.
use super::*;
use crate::voice::engine::Cmd;

/// one time of talking, and where its words stand in the box (counted in bytes)
pub struct Take {
    pub turn: u64,
    pub sid: Option<String>,
    at: usize,
    len: usize,
    /// the phrase that is being spoken, its words as last heard, and how many of them are settled because the owner wrote there
    n: u32,
    last: Vec<String>,
    kept: usize,
    seen: String,
    /// the microphone is off again: the last words are still to come
    pub over: bool,
    /// ... and then it is sent
    pub go: bool,
    /// the box was empty, and all that is in it now was said
    pub alone: bool,
}
fn plain(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
impl Take {
    pub fn new(turn: u64, sid: Option<String>, msg: &str, at: usize) -> Take {
        Take { turn, sid, at, len: 0, n: 0, last: vec![], kept: 0, seen: msg.into(), over: false, go: false, alone: msg.trim().is_empty() }
    }
    /// where the words of this take end
    pub fn end(&self) -> usize {
        self.at + self.len
    }
    /// the owner wrote in the box
    pub fn edited(&mut self, now: &str) {
        if now == self.seen {
            return;
        }
        let old = &self.seen;
        let a: usize = old.chars().zip(now.chars()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
        let z: usize = old[a..].chars().rev().zip(now[a..].chars().rev()).take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum();
        // (what stood from a to b now ends at c)
        let (b, c) = (old.len() - z, now.len() - z);
        self.alone = false;
        let end = self.end();
        if a > end {
            // behind it: nothing moves
        } else if b <= self.at && a < self.at {
            self.at = self.at + c - b;
        } else {
            // in the words that were just said, or right behind them: they are the owner's now
            self.kept = self.last.len();
            (self.at, self.len) = (if b >= end { c } else { end + c - b }, 0);
        }
        self.seen = now.into();
    }
    /// phrase `n` reads like this so far. What changed in the box: (from which letter, how many before, how many now)
    pub fn part(&mut self, msg: &mut String, n: u32, text: &str, whole: bool) -> (usize, usize, usize) {
        self.edited(msg);
        if n != self.n {
            (self.n, self.kept, self.at, self.len) = (n, 0, self.end(), 0);
            self.last.clear();
        }
        let w: Vec<String> = text.split_whitespace().map(String::from).collect();
        // (the settled ones are found again by the last of them: it may be heard as one word more or less now)
        let from = match self.kept {
            0 => 0,
            k => {
                let me = self.last.get(k - 1).map(|x| plain(x)).unwrap_or_default();
                let mut near: Vec<usize> = (k.saturating_sub(4)..(k + 3).min(w.len())).filter(|i| !me.is_empty() && plain(&w[*i]) == me).collect();
                near.sort_by_key(|i| i.abs_diff(k - 1));
                near.first().map_or(k.min(w.len()), |i| i + 1)
            }
        };
        let mut t = w[from..].join(" ");
        if !t.is_empty() {
            if msg[..self.at].chars().last().is_some_and(|c| !c.is_whitespace()) {
                t.insert(0, ' ');
            }
            if msg[self.end()..].chars().next().is_some_and(char::is_alphanumeric) {
                t.push(' ');
            }
        }
        let r = self.at..self.end();
        let told = (msg[..r.start].chars().count(), msg[r.clone()].chars().count(), t.chars().count());
        msg.replace_range(r, &t);
        self.len = t.len();
        if self.kept == 0 || w.len() >= self.kept {
            // (settled words keep their number, however the phrase is heard from now on)
            self.kept = if self.kept > 0 { from } else { 0 };
            self.last = w;
        }
        if whole {
            (self.at, self.len, self.kept, self.n) = (self.end(), 0, 0, n + 1);
            self.last.clear();
        }
        self.seen = msg.clone();
        told
    }
}
/// where the mark stands once `was` letters from letter `at` on have become `now`
fn moved(mark: usize, (at, was, now): (usize, usize, usize)) -> usize {
    if mark >= at + was {
        mark + now - was
    } else {
        mark.min(at + now)
    }
}

/// shorter than this is a click
const CLICK: f64 = 0.35;

impl App {
    fn box_mark(&self) -> usize {
        let c = egui::TextEdit::load_state(&self.ctx, egui::Id::new("msg-box")).and_then(|s| s.cursor.char_range()).map(|r| r.primary.index.max(r.secondary.index));
        // (letters into bytes)
        c.and_then(|n| self.msg.char_indices().nth(n.0).map(|x| x.0)).unwrap_or(self.msg.len())
    }
    fn box_moved(&self, by: (usize, usize, usize)) {
        let id = egui::Id::new("msg-box");
        if let Some(mut st) = egui::TextEdit::load_state(&self.ctx, id) {
            if let Some(mut r) = st.cursor.char_range() {
                r.primary.index.0 = moved(r.primary.index.0, by);
                r.secondary.index.0 = moved(r.secondary.index.0, by);
                st.cursor.set_char_range(Some(r));
                st.store(&self.ctx, id);
            }
        }
    }
    /// the microphone, or F9, goes down
    pub(super) fn voice_down(&mut self) {
        if self.vc.ptt_held() {
            self.vc.pressed = None;
            return self.voice_up(false);
        }
        let Some(e) = &self.vc.engine else { return };
        self.vc.turn += 1;
        e.wake();
        e.cmd(Cmd::PttDown(self.vc.turn));
        let t = Take::new(self.vc.turn, self.cur_session(), &self.msg, self.box_mark());
        // (the last words of the take before are still on their way: this one goes on behind them)
        if self.vc.take.is_some() { self.vc.then = Some(t) } else { self.vc.take = Some(t) }
        self.vc.pressed = Some(self.now());
    }
    /// ... and comes up again: a click leaves it on
    pub(super) fn voice_let_go(&mut self) {
        let Some(at) = self.vc.pressed.take() else { return };
        if self.now() - at < CLICK {
            self.focus_msg = true;
        } else {
            self.voice_up(!self.vc.settings.review);
        }
    }
    /// the take ends. `go`: what was said goes out, if there was nothing else in the box
    fn voice_up(&mut self, go: bool) {
        if let Some(e) = &self.vc.engine {
            e.cmd(Cmd::PttUp);
        }
        if let Some(t) = self.vc.then.as_mut().or(self.vc.take.as_mut()) {
            (t.over, t.go) = (true, go && t.alone);
        }
        self.focus_msg = true;
    }
    /// nobody has said anything for a minute: the engine has closed the microphone
    pub(super) fn voice_quiet(&mut self) {
        if let Some(t) = self.vc.then.as_mut().or(self.vc.take.as_mut()) {
            (t.over, t.go) = (true, false);
        }
        self.vc.pressed = None;
    }
    /// Enter in the middle of a take, or while its last words are still being read: it is sent once they are there
    pub(super) fn voice_enter(&mut self) -> bool {
        if self.vc.take.is_none() {
            return false;
        }
        if self.vc.ptt_held() {
            self.voice_up(false);
        }
        if let Some(t) = self.vc.then.as_mut().or(self.vc.take.as_mut()) {
            t.go = true;
        }
        true
    }
    /// another chat is open: what is still being said belongs to none
    pub(super) fn voice_drop(&mut self) {
        if self.vc.take.take().is_some() | self.vc.then.take().is_some() {
            if let Some(e) = &self.vc.engine {
                e.cmd(Cmd::PttDrop);
            }
        }
        self.vc.pressed = None;
    }
    pub(super) fn take_tick(&mut self) {
        let here = self.cur_session();
        if self.vc.take.as_ref().is_some_and(|t| t.sid.is_some() && t.sid != here) {
            self.voice_drop();
        }
        if let Some(t) = &mut self.vc.take {
            t.sid = here;
            t.edited(&self.msg);
        } else if self.msg.trim().is_empty() {
            self.vc.drafted = false;
        }
    }
    pub(super) fn voice_part(&mut self, turn: u64, n: u32, text: &str, whole: bool) {
        let text = self.vc.settings.apply_replace(text);
        let Some(t) = self.vc.take.as_mut().filter(|t| t.turn == turn) else { return };
        let by = t.part(&mut self.msg, n, &text, whole);
        self.vc.parts += 1;
        self.box_moved(by);
    }
    /// a take is over and all of it stands in the box
    pub(super) fn take_ended(&mut self, turn: u64) -> Option<Take> {
        let t = self.vc.take.take_if(|t| t.turn == turn)?;
        self.vc.take = self.vc.then.take().map(|n| Take { over: n.over, go: n.go, ..Take::new(n.turn, n.sid, &self.msg, t.end()) });
        Some(t)
    }
    /// a message that was spoken carries a small mark
    pub(super) fn voice_mark(&mut self, text: &str) {
        if !std::mem::take(&mut self.vc.drafted) {
            return;
        }
        let ms = self.vc.last_stt_ms.unwrap_or(0);
        match self.cur_session() {
            Some(sid) => {
                crate::voice::keep::mark_spoken(&self.be.cfg.state_dir, &sid, text, ms);
                self.vc.spoken.entry(sid).or_default().insert(text.into());
            }
            None => self.vc.pending_mark = Some((text.into(), ms)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_take_goes_behind_the_first() {
        let mut m = String::from("Fix the door.");
        let mut t = Take::new(1, None, &m, m.len());
        t.part(&mut m, 0, "And", false);
        t.part(&mut m, 0, "And then the", false);
        assert_eq!(m, "Fix the door. And then the");
        t.part(&mut m, 0, "And then the window.", true);
        t.part(&mut m, 1, "Paint", false);
        assert_eq!(m, "Fix the door. And then the window. Paint");
        t.part(&mut m, 1, "Paint it.", true);
        let mut t = Take::new(2, None, &m, m.len());
        t.part(&mut m, 0, "Thanks.", true);
        assert_eq!(m, "Fix the door. And then the window. Paint it. Thanks.");
    }
    #[test]
    fn words_go_in_where_the_mark_stands() {
        let mut m = String::from("Fix the door and lock it");
        let mut t = Take::new(1, None, &m, "Fix the door".len());
        assert_eq!(t.part(&mut m, 0, "tomorrow", false), (12, 0, 9));
        assert_eq!(t.part(&mut m, 0, "tomorrow morning", true), (12, 9, 17));
        assert_eq!(m, "Fix the door tomorrow morning and lock it");
        assert_eq!((moved(3, (12, 9, 17)), moved(21, (12, 9, 17)), moved(15, (12, 9, 17))), (3, 29, 15));
    }
    #[test]
    fn what_the_owner_changes_meanwhile_stays() {
        // a word of a phrase that is over
        let mut m = String::new();
        let mut t = Take::new(1, None, &m, 0);
        t.part(&mut m, 0, "The whether is nice.", true);
        t.part(&mut m, 1, "We go", false);
        m = m.replace("whether", "weather");
        t.edited(&m);
        t.part(&mut m, 1, "We go out today", false);
        assert_eq!(m, "The weather is nice. We go out today");
        assert!(!t.alone);
        // a word of the one that is still being spoken: it is not written over, and the rest follows
        m = m.replace("out", "outside");
        t.edited(&m);
        t.part(&mut m, 1, "We go out today with the dog", false);
        assert_eq!(m, "The weather is nice. We go outside today with the dog");
        // heard as one word more than before
        t.part(&mut m, 1, "We go right out today with the dog and", true);
        assert_eq!(m, "The weather is nice. We go outside today with the dog and");
        // typed behind it, and cleared
        m.push_str(" cat");
        t.part(&mut m, 2, "Then home.", false);
        assert_eq!(m, "The weather is nice. We go outside today with the dog and cat Then home.");
        m.clear();
        t.part(&mut m, 2, "Then home. Soon", true);
        assert_eq!(m, "Soon");
    }
    #[test]
    fn letters_that_take_two_bytes() {
        let mut m = String::from("Grüße ");
        let mut t = Take::new(1, None, &m, m.len());
        t.part(&mut m, 0, "über", false);
        m = format!("ö{}", m);
        t.part(&mut m, 0, "über alles", true);
        assert_eq!(m, "öGrüße über alles");
    }
}
