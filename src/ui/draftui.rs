// What stands in the message box belongs to the place it was written in: every chat, every project and the start page keeps its own words and
// files while another one is open, and nothing that was meant for one chat goes out in another. When the window closes they are written down
// (state\drafts.json), and the next window has them again.
use super::attachui::AttUi;
use super::App;
use crate::practice;
use crate::util::*;
use eframe::egui::{self, TextEdit};
use serde_json::{json, Value};
use std::path::PathBuf;

#[derive(Default)]
pub struct Draft {
    pub msg: String,
    pub att: AttUi,
}
impl Draft {
    fn blank(&self) -> bool {
        self.msg.trim().is_empty() && self.att.blank()
    }
    /// (two halves of the window may have written in the same chat)
    fn join(&mut self, d: Draft) {
        self.msg = join(&self.msg, &d.msg);
        self.att.join(d.att);
    }
}
fn join(a: &str, b: &str) -> String {
    match (a.trim().is_empty(), b.trim().is_empty()) {
        (_, true) => a.into(),
        (true, _) => b.into(),
        _ => format!("{}\n\n{}", a.trim_end(), b.trim_start()),
    }
}
/// under which name the box of a place is kept; the start page has none
fn key(cur: &Option<String>) -> String {
    cur.clone().unwrap_or_default()
}
/// while the tutorial runs, what the person had written waits under these names
const TOUR: &str = "tour:";

/// where a message box is
enum At {
    /// the one that is written in
    Here,
    /// the other half's
    Beside,
    /// put away, under this name
    Away(String),
}

impl App {
    fn drafts_file(&self) -> PathBuf {
        self.be.cfg.state_dir.join("drafts.json")
    }
    /// another place opens: what stands in the box stays with the one that is left, and what was written here before is back
    pub(super) fn go_to(&mut self, to: Option<String>) {
        if self.cur == to {
            return;
        }
        // (what is still being said belongs to the box it began in)
        #[cfg(feature = "voice")]
        if self.vc.take.as_ref().is_some_and(|t| t.sid == self.cur_session()) {
            self.voice_drop();
        }
        self.box_away();
        self.cur = to;
        self.box_back();
    }
    /// what is open is not there any more: what was written for it is not lost, it stands on the start page
    pub(super) fn go_gone(&mut self) {
        let mine = Draft { msg: std::mem::take(&mut self.msg), att: std::mem::take(&mut self.att) };
        self.cur = None;
        self.box_back();
        let mut d = Draft { msg: std::mem::take(&mut self.msg), att: std::mem::take(&mut self.att) };
        d.join(mine);
        (self.msg, self.att) = (d.msg, d.att);
    }
    fn box_away(&mut self) {
        let d = Draft { msg: std::mem::take(&mut self.msg), att: std::mem::take(&mut self.att) };
        self.draft_put(key(&self.cur), d);
    }
    fn box_back(&mut self) {
        let d = self.drafts.remove(&key(&self.cur)).unwrap_or_default();
        (self.msg, self.att) = (d.msg, d.att);
        // (Ctrl+Z must not bring the words of the other place into this one)
        let id = egui::Id::new("msg-box");
        if let Some(mut st) = TextEdit::load_state(&self.ctx, id) {
            st.clear_undoer();
            st.store(&self.ctx, id);
        }
        self.box_end(None);
    }
    pub(super) fn draft_put(&mut self, k: String, d: Draft) {
        if d.blank() {
            return;
        }
        match self.drafts.get_mut(&k) {
            Some(o) => o.join(d),
            None => _ = self.drafts.insert(k, d),
        }
    }
    /// ... with what stands in the box of that place, if it is on the screen
    pub(super) fn draft_home(&mut self, place: &Option<String>, d: Draft) {
        if !d.blank() {
            let at = self.box_at(place);
            self.in_box(at, |s| {
                s.msg = join(&s.msg, &d.msg);
                s.att.join(d.att);
            });
        }
    }
    /// a chat, a plan or a project is deleted: nobody can answer its cards, and what was written for it goes too. Where it is open the words
    /// stay, on the start page. True: it was the open one
    pub(super) fn chat_gone(&mut self, id: &str) -> bool {
        self.desk.cards.retain(|c| c.sid != id);
        if let Some(b) = self.beside.as_mut().filter(|b| b.cur().as_deref() == Some(id)) {
            let d = b.take();
            b.leave();
            self.draft_home(&None, d);
        }
        if self.cur.as_deref() == Some(id) {
            self.go_gone();
            return true;
        }
        for i in self.drafts.remove(id).map(|d| d.att.ids()).unwrap_or_default() {
            crate::attach::drop_one(&self.be.cfg, &i);
        }
        false
    }
    fn box_at(&self, place: &Option<String>) -> At {
        if self.cur == *place {
            At::Here
        } else if self.beside.as_ref().is_some_and(|b| b.cur() == place) {
            At::Beside
        } else {
            At::Away(key(place))
        }
    }
    /// something is done with the box at that place, as if it were the open one
    fn in_box<R>(&mut self, at: At, f: impl FnOnce(&mut Self) -> R) -> R {
        let mut d = match &at {
            At::Here => return f(self),
            At::Beside => self.beside.as_mut().map(|b| b.take()).unwrap_or_default(),
            At::Away(k) => self.drafts.remove(k).unwrap_or_default(),
        };
        let focus = self.focus_msg;
        std::mem::swap(&mut self.msg, &mut d.msg);
        std::mem::swap(&mut self.att, &mut d.att);
        let r = f(self);
        std::mem::swap(&mut self.msg, &mut d.msg);
        std::mem::swap(&mut self.att, &mut d.att);
        self.focus_msg = focus;
        match (at, self.beside.as_mut()) {
            (At::Beside, Some(b)) => b.put(d),
            (At::Away(k), _) => self.draft_put(k, d),
            _ => {}
        }
        r
    }
    /// ... with the one whose files are these: a file is read, or chosen, while another chat is opened
    pub(super) fn in_box_with(&mut self, is: impl Fn(&AttUi) -> bool, f: impl FnOnce(&mut Self)) {
        let at = if is(&self.att) {
            At::Here
        } else if self.beside.as_ref().is_some_and(|b| is(b.att())) {
            At::Beside
        } else {
            self.drafts.iter().find(|(_, d)| is(&d.att)).map_or(At::Here, |(k, _)| At::Away(k.clone()))
        };
        self.in_box(at, f)
    }
    /// words that did not go out, back in the box of the place they were written in ("": the start page). Another one is open by now? Enter
    /// would send them to its model: they wait where they belong
    pub(super) fn words_home(&mut self, home: &str, text: String, files: Vec<String>) {
        let at = self.box_at(&Some(home.to_string()).filter(|h| !h.is_empty()));
        if text.trim().is_empty() && files.is_empty() {
            return;
        }
        if !matches!(at, At::Here) {
            let name = self.sessions.iter().find(|s| str_of(s, "id") == home).map(|s| str_of(s, "title").to_string()).filter(|t| !t.is_empty());
            self.toast = Some((format!("Your message did not go out. It is back in the box of {}.", name.map_or("the new chat".into(), |n| format!("\"{}\"", n))), self.now() + 8.0));
        }
        self.in_box(at, |s| s.words_back(text, files));
    }
    /// the words that were sent from there are gone from its box, unless they were changed since
    pub(super) fn words_done(&mut self, place: &Option<String>, text: &str) {
        let at = self.box_at(place);
        self.in_box(at, |s| {
            if s.msg.trim() == text {
                s.msg.clear();
            }
        });
    }

    // ---------------------------------------------------------------- the tutorial has boxes of its own
    pub(super) fn drafts_tour(&mut self) {
        self.box_away();
        self.drafts = std::mem::take(&mut self.drafts).into_iter().map(|(k, d)| (format!("{}{}", TOUR, k), d)).collect();
    }
    pub(super) fn drafts_toured(&mut self) {
        self.box_away();
        let (own, new): (Vec<_>, Vec<_>) = std::mem::take(&mut self.drafts).into_iter().partition(|(k, _)| k.starts_with(TOUR));
        for (k, d) in own {
            self.draft_put(k[TOUR.len()..].into(), d);
        }
        // (what it was practised with goes; what the person wrote themselves meanwhile stays)
        for (k, mut d) in new {
            if [practice::FIRST, practice::TEAM, practice::CHAIN, "/"].contains(&d.msg.as_str()) {
                d.msg.clear();
            }
            self.draft_put(k, d);
        }
        self.box_back();
    }

    // ---------------------------------------------------------------- from one window to the next
    /// every box, for the next window
    pub(super) fn drafts_all(&mut self) -> std::collections::HashMap<String, Draft> {
        if self.tour.own.is_some() {
            self.drafts_toured();
        }
        self.box_away();
        if let Some((k, d)) = self.beside.as_mut().map(|b| (key(b.cur()), b.take())) {
            self.draft_put(k, d);
        }
        std::mem::take(&mut self.drafts)
    }
    /// the window before this one could not be drawn any more, and what is open again is not told yet: `cur` is
    pub(super) fn drafts_over(&mut self, mut l: std::collections::HashMap<String, Draft>, cur: &Option<String>) {
        // (whoever read these files told the window that is gone)
        for d in l.values_mut() {
            for c in d.att.unread() {
                d.att.notes.push(format!("{} was still being read. Attach it again.", c));
            }
            d.att.picking = false;
        }
        self.drafts.extend(l);
        if *cur == self.cur {
            self.box_back();
        }
    }
    pub(super) fn drafts_save(&mut self) {
        let mut l = self.drafts_all();
        // (nothing of a chat that is off the record is written down, nor of a new one that is to be that)
        let off: Vec<String> = l.keys().filter(|k| if k.is_empty() { self.pick.next.off } else { self.be.off_record(k) }).cloned().collect();
        for i in off.iter().filter_map(|k| l.remove(k)).flat_map(|d| d.att.ids()) {
            crate::attach::drop_one(&self.be.cfg, &i);
        }
        let l: serde_json::Map<String, Value> = l.into_iter().map(|(k, d)| (k, json!({"text": d.msg, "files": d.att.ids()}))).collect();
        if l.is_empty() {
            let _ = std::fs::remove_file(self.drafts_file());
        } else if let Err(e) = crate::store::write_json(&self.drafts_file(), &Value::Object(l)) {
            eprintln!("What was written and not sent could not be kept: {}", e);
        }
    }
    /// (read once: after a crash, words that went out long ago must not stand there again)
    pub(super) fn drafts_load(&mut self) {
        let Some(l) = read_json(&self.drafts_file()) else { return };
        let _ = std::fs::remove_file(self.drafts_file());
        for (k, v) in l.as_object().into_iter().flatten() {
            let mut d = Draft { msg: str_of(v, "text").into(), att: AttUi::default() };
            d.att.known(&self.be.cfg, v["files"].as_array().into_iter().flatten().filter_map(Value::as_str));
            self.draft_put(k.clone(), d);
        }
        self.box_back();
    }
}
