// Talking to a chat from the phone, and hearing its answer: a tap on the microphone, the words, a tap on the arrow. The PC
// writes down what was said and makes the voice (its phonevoice.rs); this file has what the owner sees of it.
//
// What was said goes the way of what is typed: into the message box, or out as a message. It never answers a waiting card.
// An answer is read aloud when its question was spoken, or when the owner taps the loudspeaker under it.
use super::*;
use crate::rich;
use crate::sound::{Mic, RATE, Speaker};
use crate::spoken::Splitter;
use crate::talk::Item;
use crate::theme::*;
use egui::{Rect, Sense, Ui, Vec2, pos2, vec2};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// what was said is on its way into words
pub(super) struct Said {
    n: u64,
    data: Arc<Vec<u8>>,
    /// out as a message; or only into the box
    go: bool,
    /// it did not get there: why
    why: Option<String>,
    /// how much of it the PC has already, and the words of that
    from: usize,
    words: String,
    /// the last look is still on its way: the rest goes after it
    wait: bool,
}
/// the words while it is still being said
#[derive(Default)]
pub(super) struct Live {
    n: u64,
    /// how much of it the PC has
    sent: usize,
    /// a look is on its way: since when, and how much the PC has after it
    asked: Option<(Instant, usize)>,
    next: Option<Instant>,
    pub(super) words: String,
    /// the PC did not answer: in the end all of it goes there at once
    off: bool,
    /// the finger has been on the microphone since then
    held: Option<Instant>,
}
/// a press shorter than this switches the microphone on; a longer one talks for as long as it lasts
const HOLD: Duration = Duration::from_millis(350);
fn joined(l: &[&str]) -> String {
    l.iter().map(|t| t.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ")
}
pub(super) enum Ear {
    On(Mic, Live),
    Sent(Said),
}
/// an answer that is being read
pub(super) struct Aloud {
    n: u64,
    /// the chat; None: the one that this message begins
    sid: Option<String>,
    /// the question it answers. None: what is to be read is all there already
    after: Option<String>,
    /// which of the things said since then is being cut into sentences, and how much of it was
    at: usize,
    fed: usize,
    split: Splitter,
    queue: VecDeque<String>,
    /// a sentence is being made on the PC
    asked: bool,
    first: bool,
    /// no more words come
    whole: bool,
}
#[derive(Default)]
pub(super) struct Speech {
    /// what the box is doing instead of taking letters: for which place
    pub(super) ear: Option<(String, Ear)>,
    /// what was said into other boxes and is not in words yet, by the PC and the place (`other`)
    kept: HashMap<String, Said>,
    pub(super) aloud: Option<Aloud>,
    n: u64,
    pub(super) speaker: Speaker,
}

impl Aloud {
    /// the sentences of what was said since the question, as far as they are whole
    fn hear(&mut self, t: &Talk) {
        let Some(after) = &self.after else { return };
        let Some(i) = t.items.iter().rposition(|x| matches!(x, Item::User { .. })) else { return };
        // (the PC has not taken it into the chat yet)
        if !matches!(&t.items[i], Item::User { text, .. } if text.trim() == after.trim()) {
            return;
        }
        let said: Vec<(&str, bool)> = t.items[i..].iter().filter_map(|x| if let Item::Text { text, done, .. } = x { Some((text.as_str(), *done)) } else { None }).collect();
        while let Some((text, done)) = said.get(self.at) {
            if let Some(new) = text.get(self.fed..).filter(|n| !n.is_empty()) {
                self.queue.extend(self.split.push(new));
                self.fed = text.len();
            }
            if !done {
                return;
            }
            self.queue.extend(self.split.finish());
            (self.split, self.fed) = (Splitter::default(), 0);
            self.at += 1;
        }
        self.whole = !t.working && t.waiting.is_none() && !said.is_empty() || matches!(t.items.last(), Some(Item::Notice { bad: true, .. } | Item::Stopped));
    }
}

impl PhoneApp {
    /// a microphone stands in the box where there is nothing to send yet
    pub(super) fn can_talk(&self) -> bool {
        self.plat.has_mic() && self.can("hear") && matches!(self.conn, Conn::Up { .. })
    }
    pub(super) fn can_read(&self) -> bool {
        !self.plat.pc && self.can("speak") && matches!(self.conn, Conn::Up { .. })
    }
    /// `held`: a finger is on the microphone
    pub(super) fn mic_on(&mut self, place: &str, held: bool) {
        self.hush();
        let ctx = self.ctx.clone();
        match self.plat.listen(move || ctx.request_repaint()) {
            Ok(m) => self.speech.ear = Some((place.to_string(), Ear::On(m, Live { held: held.then(Instant::now), ..Default::default() }))),
            Err(e) => self.toast(e, false),
        }
    }
    pub(super) fn hush(&mut self) {
        self.speech.aloud = None;
        self.speech.speaker.hush();
    }
    /// the box of a place of this PC
    fn other(&self, place: &str) -> String {
        format!("{}|{}", self.pc.as_ref().map(|p| odlink::node_id_of(&p.public)).unwrap_or_default(), place)
    }
    /// the box that is open now has what was said into it; what was said into another one waits there
    fn ear_here(&mut self, place: &str) {
        if self.speech.ear.as_ref().is_some_and(|e| e.0 != place) {
            self.mic_left();
            if let Some((p, Ear::Sent(x))) = self.speech.ear.take() {
                let k = self.other(&p);
                self.speech.kept.insert(k, x);
            }
        }
        if self.speech.ear.is_none() && !self.speech.kept.is_empty() {
            let k = self.other(place);
            self.speech.ear = self.speech.kept.remove(&k).map(|x| (place.to_string(), Ear::Sent(x)));
        }
    }
    /// its page was left while the microphone was on: it goes off, and what was said goes into the box it was said for
    fn mic_left(&mut self) {
        match &self.speech.ear {
            Some((_, Ear::On(m, _))) if m.tape().pcm.len() < RATE / 2 => self.speech.ear = None,
            Some((_, Ear::On(..))) => self.mic_done(false),
            _ => {}
        }
    }
    /// another PC is opened: the microphone goes off, and what the one before did not write down yet waits until that one is open again
    pub(super) fn speech_away(&mut self) {
        self.hush();
        self.mic_left();
        self.ear_here("");
        let mine = self.other("");
        for (_, x) in self.speech.kept.iter_mut().filter(|(k, _)| k.starts_with(&mine)) {
            (x.from, x.wait, x.go) = (0, false, false);
            x.why.get_or_insert_with(|| "It did not get to the PC.".into());
        }
    }
    /// the recording is over
    pub(super) fn mic_done(&mut self, go: bool) {
        let Some((place, Ear::On(m, l))) = self.speech.ear.take() else { return };
        let data = m.end();
        if data.len() < RATE / 2 {
            return self.toast("That was too short. Tap the microphone and speak, or hold it while you speak.", false);
        }
        if l.n == 0 {
            self.speech.n += 1;
        }
        let (n, wait) = (if l.n == 0 { self.speech.n } else { l.n }, l.asked.is_some());
        let from = if l.off { 0 } else { l.asked.map_or(l.sent, |a| a.1) };
        self.speech.ear = Some((place, Ear::Sent(Said { n, data: Arc::new(data), go, why: None, from, words: l.words, wait })));
        if !wait {
            self.said_send(n);
        }
    }
    /// while it is still being said: what is new goes to the PC, and its words come back
    fn look_tick(&mut self) {
        let can = self.can("live");
        let Speech { ear: Some((_, Ear::On(m, l))), n, .. } = &mut self.speech else { return };
        if !can || l.off || l.asked.is_some() || l.next.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let new = {
            let t = m.tape();
            // (less than half a second more is not worth the way)
            if !t.on || t.pcm.len() < l.sent + RATE {
                return;
            }
            t.pcm[l.sent..].to_vec()
        };
        if l.n == 0 {
            *n += 1;
            l.n = *n;
        }
        l.asked = Some((Instant::now(), l.sent + new.len()));
        self.net.send(Cmd::Hear { tag: format!("hear:look-{}", l.n), n: l.n, data: Arc::new(new), at: l.sent, look: true, sid: None });
    }
    fn on_look(&mut self, n: &str, r: Result<Value, String>) {
        let words = r.as_ref().map(|v| joined(&[s(v, "words"), s(v, "open")])).ok();
        match self.speech.ear.as_mut() {
            Some((_, Ear::On(_, l))) if l.n.to_string() == n => {
                let Some((since, have)) = l.asked.take() else { return };
                match words {
                    // (a slow PC is asked less often)
                    Some(w) => (l.sent, l.words, l.next) = (have, w, Some(Instant::now() + since.elapsed().max(Duration::from_millis(500)))),
                    None => l.off = true,
                }
            }
            _ => {
                if let Some((_, x)) = self.said_of(n).filter(|x| x.1.wait) {
                    x.wait = false;
                    match words {
                        Some(w) => x.words = w,
                        None => x.from = 0,
                    }
                    let n = x.n;
                    self.said_send(n);
                }
            }
        }
    }
    /// what was said, by its number: in the box that is open, or in another one of this PC. And where
    fn said_of(&mut self, n: &str) -> Option<(String, &mut Said)> {
        let mine = self.other("");
        let ear = match self.speech.ear.as_mut() {
            Some((p, Ear::Sent(x))) => Some((p.clone(), x)),
            _ => None,
        };
        let kept = self.speech.kept.iter_mut().filter_map(|(k, x)| Some((k.strip_prefix(&mine)?.to_string(), x)));
        ear.into_iter().chain(kept).find(|(_, x)| x.n.to_string() == n)
    }
    fn said_send(&mut self, n: u64) {
        let Some((place, _)) = self.said_of(&n.to_string()) else { return };
        // (`ear` or `kept`: found once more, so that the link can be used beside it)
        let k = self.other(&place);
        let Speech { ear, kept, .. } = &mut self.speech;
        let s = match ear {
            Some((_, Ear::Sent(x))) if x.n == n => Some(x),
            _ => kept.get_mut(&k),
        };
        if let Some(s) = s {
            s.why = None;
            // (which chat it was said into, when it goes there at once: a card that waits in it may be meant)
            let sid = place.strip_prefix("sid:").filter(|_| s.go).map(String::from);
            let data = if s.from == 0 { s.data.clone() } else { Arc::new(s.data[s.from.min(s.data.len())..].to_vec()) };
            self.net.send(Cmd::Hear { tag: format!("hear:{}", s.n), n: s.n, data, at: s.from, look: false, sid });
        }
    }
    pub(super) fn on_heard(&mut self, key: &str, r: Result<Value, String>) {
        if let Some(n) = key.strip_prefix("look-") {
            return self.on_look(n, r);
        }
        let Some((place, said)) = self.said_of(key) else { return };
        let v = match r {
            Ok(v) => v,
            // (it is kept: whoever said much does not say it again)
            Err(e) => {
                said.from = 0;
                said.why = Some(if crate::net::lost(&e) { "The PC is not connected.".into() } else { e });
                return;
            }
        };
        let go = said.go;
        let k = self.other(&place);
        if self.speech.kept.remove(&k).is_none() {
            self.speech.ear = None;
        }
        // (it answered a card, or was meant to)
        if !s(&v, "card").is_empty() {
            return self.toast(s(&v, "card").to_string(), matches!(s(&v, "card"), "Allowed." | "Denied."));
        }
        let words = s(&v, "text").trim().to_string();
        if words.is_empty() {
            return self.toast("Nothing was heard.", false);
        }
        let old = self.drafts.remove(&place).unwrap_or_default();
        let text = [old.trim(), words.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" ");
        // (a page that was left meanwhile, or files that are still on their way: the words wait in their box)
        let here = self.place_now().as_deref() == Some(place.as_str());
        if !go || !here || !self.files.whole(&place) {
            self.drafts.insert(place, text);
            return;
        }
        let talks = self.mode == Mode::Say && !place.starts_with("board:");
        let key = Self::send_key(&place);
        match self.send(&place, &key, text.clone()) {
            Err(back) => _ = self.drafts.insert(place, back),
            Ok(()) if talks && self.can("speak") => {
                self.speech.n += 1;
                let sid = place.strip_prefix("sid:").map(String::from);
                self.speech.aloud = Some(Aloud { n: self.speech.n, sid, after: Some(text), at: 0, fed: 0, split: Splitter::default(), queue: VecDeque::new(), asked: false, first: true, whole: false });
            }
            Ok(()) => {}
        }
    }
    /// the chat that a spoken message began is there
    pub(super) fn aloud_in(&mut self, sid: &str) {
        if let Some(a) = self.speech.aloud.as_mut().filter(|a| a.sid.is_none()) {
            a.sid = Some(sid.into());
        }
    }
    /// read an answer that is there, all of it
    pub(super) fn read_out(&mut self, text: &str) {
        self.hush();
        let mut p = Splitter::default();
        let mut l = p.push(text);
        l.extend(p.finish());
        let more = p.more();
        if !more.is_empty() {
            // ("The rest is on screen.")
            l.pop();
            l.extend(more);
        }
        self.speech.n += 1;
        self.speech.aloud = Some(Aloud { n: self.speech.n, sid: None, after: None, at: 0, fed: 0, split: p, queue: l.into(), asked: false, first: true, whole: true });
    }
    pub(super) fn on_spoken(&mut self, key: &str, r: Result<Value, String>) {
        let Some(a) = self.speech.aloud.as_mut().filter(|a| a.n.to_string() == key) else { return };
        a.asked = false;
        match r {
            Ok(v) => {
                if let Some(rest) = v["rest"].as_str().filter(|r| !r.is_empty()) {
                    a.queue.push_front(rest.into());
                }
                let b = pics::unbase64(s(&v, "data")).unwrap_or_default();
                if !b.is_empty() {
                    let ctx = self.ctx.clone();
                    self.plat.sound(&self.speech.speaker, b, v["rate"].as_u64().unwrap_or(24_000) as u32, move || ctx.request_repaint());
                }
            }
            Err(e) => {
                self.hush();
                self.toast(if crate::net::lost(&e) { "The PC is not connected.".into() } else { e }, false);
            }
        }
    }
    /// with every picture: what is said goes on, sentence after sentence
    pub(super) fn speech_tick(&mut self) {
        // (an answer is read where it is seen: whoever leaves its chat does not hear it any more)
        let gone = self.speech.aloud.as_ref().is_some_and(|a| a.sid.as_ref().is_some_and(|x| self.screen != Screen::Session(x.clone())));
        if gone {
            self.hush();
        }
        // (the microphone is on for the box that is in sight, and for no other)
        if self.speech.ear.as_ref().is_some_and(|e| matches!(e.1, Ear::On(..)) && self.place_now().as_deref() != Some(e.0.as_str())) {
            self.mic_left();
        }
        self.look_tick();
        let ended = match &self.speech.ear {
            Some((_, Ear::On(m, _))) => m.tape().over.clone(),
            _ => None,
        };
        match ended.as_deref() {
            // (five minutes: into the box, so that the owner sees what became of it)
            Some("") => self.mic_done(false),
            Some("away") => self.speech.ear = None,
            Some(e) => {
                self.speech.ear = None;
                self.toast(e.to_string(), false);
            }
            None => {}
        }
        let Some(a) = self.speech.aloud.as_mut() else { return };
        if let Some(t) = self.tx.as_ref().filter(|t| Some(&t.sid) == a.sid.as_ref()) {
            a.hear(t);
        }
        let left = self.speech.speaker.left();
        if !a.asked && left.unwrap_or(0) < 2 {
            if let Some(t) = a.queue.pop_front() {
                a.asked = true;
                let q = json!({"text": t, "of": a.n.to_string(), "first": std::mem::take(&mut a.first)});
                self.net.call(&format!("speak:{}", a.n), "speak", q);
            }
        }
        if a.whole && a.queue.is_empty() && !a.asked && left.is_none() {
            self.speech.aloud = None;
        }
    }
    /// quiet words above the box while an answer is read
    pub(super) fn is_reading(&self) -> bool {
        self.speech.aloud.as_ref().is_some_and(|a| !a.first)
    }

    /// the box while the owner speaks. False: it takes letters
    pub(super) fn speech_box(&mut self, ui: &mut Ui, place: &str) -> bool {
        let (mut off, mut done, mut again) = (false, None, None);
        self.ear_here(place);
        let old = self.drafts.get(place).cloned().unwrap_or_default();
        if let Some((_, Ear::On(m, l))) = self.speech.ear.as_mut().filter(|e| e.0 == place) {
            if let Some(t) = l.held.filter(|_| !ui.input(|i| i.pointer.any_down())) {
                l.held = None;
                // (Android's question about the microphone takes the finger away too: then it only stays on)
                if t.elapsed() >= HOLD && m.tape().on {
                    done = Some(old.trim().is_empty());
                }
            }
        }
        let Some((at, ear)) = &self.speech.ear else { return false };
        if at != place {
            return false;
        }
        let w = ui.available_width();
        // what stood in the box, and the words so far
        let words = match ear {
            Ear::On(_, l) => &l.words,
            Ear::Sent(s) => &s.words,
        };
        let text = joined(&[&old, words]);
        let g = (!text.is_empty()).then(|| rich::block(ui.painter(), &text, sans(17.0), TEXT(), w - 2.0 * GAP));
        // (its keys stay over the keyboard on a phone that lies on its side)
        let up = g.as_ref().map_or(0.0, |g| g.size().y.min((self.room - 130.0).clamp(24.0, 120.0)) + GAP);
        let (r, _) = ui.allocate_exact_size(vec2(w, 96.0 + up), Sense::hover());
        if let Some(g) = g {
            // (long ones: the end of them)
            let at = Rect::from_min_max(r.min, pos2(r.right(), r.top() + up - GAP));
            g.paint(&ui.painter().with_clip_rect(at.intersect(ui.clip_rect())), pos2(r.left() + GAP, at.bottom() - g.size().y));
        }
        let r = Rect::from_min_max(pos2(r.left(), r.top() + up), r.max);
        let p = ui.painter().clone();
        let row = r.bottom() - 20.0;
        let put = |ui: &mut Ui, x: f32, ic: Ic, dark: bool, on: bool, name: &str| {
            let mut c = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_center_size(pos2(x, row), Vec2::splat(40.0))));
            let (f, t) = if dark { (BG3(), TEXT()) } else { (PAPER(), INK()) };
            let b = compose::round(&mut c, ic, 40.0, f, t, on, name);
            self.spots.borrow_mut().insert(name.into(), b.rect);
            b.clicked() && on
        };
        off |= put(ui, r.left() + 20.0, Ic::Close, true, true, "Throw it away");
        match ear {
            Ear::On(m, l) => {
                let t = m.tape();
                if put(ui, r.right() - 20.0, Ic::Up, false, t.on, "Send what I said") {
                    done = Some(true);
                }
                if put(ui, r.right() - 20.0 - 40.0 - GAP, Ic::Check, true, t.on, "Put it into the box") {
                    done = Some(false);
                }
                let long = l.held.is_some_and(|t| t.elapsed() >= HOLD);
                let say = if t.on { format!("{}:{:02}{}", t.secs() as u32 / 60, t.secs() as u32 % 60, if !long { "" } else if old.trim().is_empty() { ", let go to send" } else { ", let go to stop" }) } else { "One moment".to_string() };
                let g = rich::line(&p, &say, sans(14.5), MUTED(), w - 40.0 - 2.0 * STEP - 80.0 - GAP);
                g.paint(&p, pos2(r.left() + 40.0 + STEP, row - g.size().y / 2.0));
                // the voice as it was heard, the newest at the right
                let (left, right, mid) = (r.left() + GAP, r.right() - GAP, r.top() + 24.0);
                let n = ((right - left) / 6.0) as usize;
                let have = t.loud.len();
                for k in 0..n {
                    let x = right - 1.5 - k as f32 * 6.0;
                    let v = if k < have { t.loud[have - 1 - k] } else { 0.0 };
                    let h = 3.0 + v * 33.0;
                    p.rect_filled(Rect::from_center_size(pos2(x, mid), vec2(3.0, h)), 1.5, if k < have { ACCENT() } else { LINE() });
                }
            }
            Ear::Sent(s) => {
                if s.why.is_some() && put(ui, r.right() - 20.0, Ic::Up, false, true, "Try again") {
                    again = Some(s.n);
                }
                let (say, col) = match &s.why {
                    Some(w) => (w.clone(), BAD()),
                    None => ("Writing down what you said".to_string(), MUTED()),
                };
                let g = rich::block(&p, &say, sans(16.0), col, w - 2.0 * GAP);
                g.paint(&p, pos2(r.left() + GAP, r.top() + 24.0 - g.size().y / 2.0));
                if s.why.is_some() {
                    let g = rich::line(&p, "What you said is kept", sans(14.5), MUTED(), w - 2.0 * (40.0 + STEP));
                    g.paint(&p, pos2(r.left() + 40.0 + STEP, row - g.size().y / 2.0));
                }
            }
        }
        if off {
            self.speech.ear = None;
        } else if let Some(go) = done {
            self.mic_done(go);
        } else if let Some(n) = again {
            self.said_send(n);
        }
        true
    }
    /// a tap switches it on, and it stays on; held, it listens for as long as the finger is there
    pub(super) fn mic_button(&mut self, ui: &mut Ui, place: &str) {
        let b = compose::round(ui, Ic::Mic, 40.0, BG3(), TEXT(), true, "Speak");
        self.spots.borrow_mut().insert("Speak".into(), b.rect);
        let held = b.is_pointer_button_down_on();
        if held || b.clicked() {
            self.mic_on(place, held);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str, done: bool) -> Item {
        Item::Text { text: text.into(), flow: Default::default(), done }
    }
    fn aloud(after: &str) -> Aloud {
        Aloud { n: 1, sid: Some("s-1".into()), after: Some(after.into()), at: 0, fed: 0, split: Splitter::default(), queue: VecDeque::new(), asked: false, first: true, whole: false }
    }
    /// each sentence once, while the answer still grows, and only of the answer to what was said
    #[test]
    fn an_answer_is_read_as_it_comes() {
        let mut a = aloud("How is it going?");
        let mut t = Talk::default();
        (t.sid, t.working) = ("s-1".into(), true);
        t.items.push(Item::User { text: "Before".into(), files: vec![] });
        t.items.push(said("The answer from before.", true));
        a.hear(&t);
        assert!(a.queue.is_empty() && !a.whole, "an older answer is not read");
        t.items.push(Item::User { text: "How is it going?".into(), files: vec![] });
        a.hear(&t);
        assert!(a.queue.is_empty() && !a.whole);
        t.items.push(said("It goes well. The te", false));
        a.hear(&t);
        a.hear(&t);
        assert_eq!(a.queue, ["It goes well."]);
        if let Some(Item::Text { text, .. }) = t.items.last_mut() {
            text.push_str("sts are done. ");
        }
        a.hear(&t);
        assert_eq!(a.queue, ["It goes well.", "The tests are done."]);
        if let Some(Item::Text { done, .. }) = t.items.last_mut() {
            *done = true;
        }
        t.items.push(said("One is left.", true));
        t.working = false;
        a.hear(&t);
        assert_eq!(a.queue, ["It goes well.", "The tests are done.", "One is left."]);
        assert!(a.whole);
        a.hear(&t);
        assert_eq!(a.queue.len(), 3);
    }
    #[test]
    fn code_is_not_read_out() {
        let mut a = aloud("x");
        let mut t = Talk::default();
        t.sid = "s-1".into();
        t.items.push(Item::User { text: "x".into(), files: vec![] });
        t.items.push(said("Here it is:\n\n```rust\nfn main() {}\n```\n", true));
        a.hear(&t);
        assert!(a.queue.iter().all(|s| !s.contains("fn main")), "{:?}", a.queue);
    }
}
