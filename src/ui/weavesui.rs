// The Weaves page: every weave of every project and chat in one list (pages.rs, weaves). A press opens it where it was made.
use super::homeui::item;
use super::projui::Tab;
use super::{theme::*, App, Op};
use crate::util::*;
use eframe::egui::Ui;
use serde_json::{json, Value};

#[derive(Default)]
pub struct WeavesUi {
    pub open: bool,
    pub due: bool,
    pub list: Option<Vec<Value>>,
}

impl App {
    pub(super) fn weaves_open(&mut self) {
        self.updates_open();
        self.weaves = WeavesUi { open: true, due: true, list: None };
    }
    pub(super) fn on_weaves(&mut self, r: Result<Value, String>) {
        self.weaves.list = Some(r.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default());
    }
    pub(super) fn weaves_page(&mut self, ui: &mut Ui) {
        if std::mem::take(&mut self.weaves.due) {
            self.op(Op::Weaves, |be| Ok(json!(be.weaves(false))));
        }
        ui.add_space(GAP);
        intro(ui, "Weaves are reports, charts and small tools that models made for you.", "All of them are here, from every project and chat. To get one, write in any chat: \"show me that as a weave\". Press one to open it where it was made.");
        ui.add_space(PAD);
        let Some(l) = self.weaves.list.clone() else {
            muted(ui, "Loading...", 12.5);
            return;
        };
        if l.is_empty() {
            muted(ui, "None yet. Write in any chat: \"show me that as a weave\".", 12.5);
            return;
        }
        ui.spacing_mut().item_spacing.y = GAP;
        for (i, x) in l.iter().enumerate() {
            let new = x["seen"] != json!(true);
            let about = [str_of(x, "about"), str_of(x, "note")].into_iter().find(|t| !t.is_empty()).unwrap_or("");
            let from = if str_of(x, "place").is_empty() { "a chat" } else { str_of(x, "place") };
            let under = if about.is_empty() { format!("From {}", from) } else { format!("From {}: {}", from, about) };
            let right = format!("{}{}", if new { "New  " } else { "" }, ago(x["updated"].as_u64().unwrap_or(0)));
            let c = if new { ACCENT() } else { MUTED() };
            // (known by itself, not by its place in the list: a new one may come in above it while it is pressed)
            let id = (str_of(x, "pid"), str_of(x, "sid"), str_of(x, "id"));
            if ui.push_id(id, |ui| item(ui, &format!("weave:{}", i), (if x["kind"] == json!("html") { ic::LOOK } else { ic::FILE }, c), str_of(x, "title"), &under, (&right, c), false)).inner.clicked() {
                self.weave_open(x);
            }
        }
    }
    fn weave_open(&mut self, x: &Value) {
        if let Some(pid) = x["pid"].as_str() {
            self.select(pid);
            self.pj.tab = Tab::Pages;
        } else {
            let sid = str_of(x, "sid");
            self.select(sid);
            self.pj.note.remove(crate::chats::PLAIN);
            self.pj.pages.chat = Some(sid.into());
        }
        self.page_show(str_of(x, "id"));
    }
    pub(super) fn ut_weaves(&mut self, long: &str) {
        let one = |id: &str, title: &str, about: &str, kind: &str, seen: bool| json!({"id": id, "title": title, "about": about, "kind": kind, "seen": seen, "updated": now_ms(), "n": 3, "versions": 3, "pid": "p-none", "place": long});
        self.weaves.list = Some(vec![one("g-1", long, long, "html", false), one("g-2", "Costs", "", "markdown", true)]);
        self.weaves.due = false;
    }
}
