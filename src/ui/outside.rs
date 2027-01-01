// What the owner sees of Vabrik while another window is in front: how much waits, in the window's title (the taskbar shows
// it); a flashing taskbar button; and a Windows notice that says who asks or what is finished, and opens it when clicked.
use super::uitest::probe;
use super::App;
use crate::store::write_json;
use crate::util::{read_json, str_of};
use eframe::egui;
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};

#[cfg(windows)]
#[path = "outside_win.rs"]
mod sys;
#[cfg(unix)]
#[path = "../linux/outside.rs"]
mod sys;
pub use sys::{covered_by, front_window, open_window, show_open_window, tell};

const NAME: &str = "Vabrik";
/// the window's title: what waits comes first, because a taskbar cuts titles off at the end
pub fn title(waiting: usize, new: usize, working: usize) -> String {
    let mut v = vec![];
    if waiting > 0 {
        v.push(format!("{} for you", waiting));
    }
    if new > 0 {
        v.push(format!("{} new", new));
    }
    if working > 0 {
        v.push(format!("{} at work", working));
    }
    if v.is_empty() { NAME.into() } else { format!("{} - {}", v.join(", "), NAME) }
}
fn is_ours(title: &str) -> bool {
    title == NAME || title.strip_suffix(NAME).is_some_and(|t| t.ends_with(" - ") && t.starts_with(|c: char| c.is_ascii_digit()))
}
// ---------------------------------------------------------------- Windows notices
struct Notice {
    title: String,
    text: String,
    page: String,
}
/// the page of a notice that was clicked, for the window's next frame
static CLICKED: Mutex<Option<String>> = Mutex::new(None);
/// one thread shows the notices one after another; what piles up meanwhile becomes one notice
fn sender(ctx: &egui::Context) -> &'static Sender<Notice> {
    static TX: OnceLock<Sender<Notice>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = channel::<Notice>();
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new().name("notices".into()).spawn(move || {
            while let Ok(first) = rx.recv() {
                let mut n = first;
                let more: Vec<Notice> = rx.try_iter().collect();
                if !more.is_empty() {
                    let k = more.len();
                    n = Notice { title: format!("{} things in Vabrik", k + 1), text: std::iter::once(&n).chain(&more).map(|x| format!("{}: {}", x.title, x.text)).collect::<Vec<_>>().join("\n"), page: String::new() };
                }
                if sys::show(&n.title, &n.text) {
                    *CLICKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(n.page);
                    ctx.request_repaint();
                }
            }
        });
        tx
    })
}
fn file(app: &App) -> std::path::PathBuf {
    app.be.cfg.state_dir.join("notices.json")
}

impl App {
    pub(super) fn notices_on(&self) -> bool {
        read_json(&file(self)).map(|v| v["windows"] != json!(false)).unwrap_or(true)
    }
    /// the owner's switch for the Windows notices, at the foot of the For you page
    pub(super) fn notices_box(&mut self, ui: &mut egui::Ui) {
        let mut on = self.notices_on();
        let r = super::theme::tick(ui, true, &mut on, crate::os::says("Show Windows notifications while another window is in front", "Show desktop notifications while another window is in front"));
        probe("notices", &r);
        if r.on_hover_text("When something needs your answer, an answer is finished, or a model stopped with an error").changed() {
            self.notices_put(on);
        }
    }
    pub(super) fn notices_put(&mut self, on: bool) {
        let _ = write_json(&file(self), &json!({"windows": on}));
    }
    /// a chat's turn is over
    pub(super) fn turn_over(&mut self, ev: &Value) {
        let sid = str_of(ev, "sid").to_string();
        self.attention = true;
        let row = self.sessions.iter().find(|r| r["id"] == json!(sid));
        let title = row.map(|r| str_of(r, "title").to_string()).filter(|t| !t.is_empty()).unwrap_or("A chat".into());
        let who = match row.and_then(|r| r["projectName"].as_str()) {
            Some(p) => format!("{} in {}", title, p),
            None => title,
        };
        let text = match str_of(ev, "kind") {
            "question" => "asks you something",
            "failed" if ev["early"] == json!(true) => "stopped before it was done",
            "failed" => "failed",
            _ => "is finished",
        };
        self.notices.push((who, text.into(), sid));
    }
    /// each frame: marks go when their chat is read, the title counts, a notice goes out, a click on one opens its page
    pub(super) fn outside_tick(&mut self, ctx: &egui::Context) {
        let test = self.ut.is_some() || self.lt.is_some() || self.shot.is_some();
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true) || self.ut.is_some();
        // read = its page is open, the window is in front, and the owner is at the PC (the pointer or a key since it came)
        let open = !self.desk.inbox && !self.pj.nodes.open && !self.pj.upd.open && !self.pj.res.open;
        if focused && open && (test || ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving())) {
            for id in [self.cur.clone(), self.beside_sees().map(String::from)].into_iter().flatten() {
                if !self.sessions.iter().any(|r| r["id"] == json!(id) && r["unread"].is_object() && r["unread"]["seen"] != json!(true)) {
                    continue;
                }
                // (told once; the list that comes back has the mark gone)
                if let Some(r) = self.sessions.iter_mut().find(|r| r["id"] == json!(id)) {
                    if r["unread"]["kind"] == json!("question") { r["unread"]["seen"] = json!(true) } else { r["unread"] = Value::Null }
                }
                self.op(super::Op::Nothing, move |be| {
                    be.session_seen(&id);
                    Ok(json!({}))
                });
            }
        }
        let new = self.unread_rows().iter().filter(|r| r["unread"]["kind"] != json!("question")).count();
        let t = title(self.waiting_count(), new, self.at_work().iter().filter(|a| a.state == "working").count());
        if t != self.win_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(t.clone()));
            self.win_title = t;
        }
        let out = std::mem::take(&mut self.notices);
        if !out.is_empty() && !focused && !test && self.notices_on() {
            for (title, text, page) in out {
                let _ = sender(ctx).send(Notice { title, text, page });
            }
        }
        let hit = CLICKED.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(page) = hit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            if page.is_empty() {
                self.desk.inbox = true;
            } else {
                self.select(&page);
            }
        }
    }
}

/// `--notice-test`: one real notice, so that it can be looked at
pub fn notice_test() {
    println!("clicked: {}", sys::show("The builder in Example", "asks: edit src\\main.rs"));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_title_says_what_waits_and_the_window_is_still_found() {
        assert_eq!((title(0, 0, 0).as_str(), title(2, 1, 3).as_str(), title(0, 0, 1).as_str()), ("Vabrik", "2 for you, 1 new, 3 at work - Vabrik", "1 at work - Vabrik"));
        assert!(is_ours(&title(0, 0, 0)) && is_ours(&title(2, 0, 1)) && is_ours(&title(0, 4, 0)));
        assert!(!is_ours("Notes about Vabrik") && !is_ours("readme - Vabrik") && !is_ours("Vabrik 2"));
    }
}
