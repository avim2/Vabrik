// The project's Pages: what the architect made to be looked at (pages.rs). Text pages are read here; an HTML page opens in
// a window of its own that has no network (pagewin.rs).
use super::homeui::item;
use super::markdown::md;
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, now_ms, str_of};
use eframe::egui::{self, RichText};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Default)]
pub struct PagesUi {
    /// the page open, and its version (None = the newest)
    pub sel: Option<String>,
    pub ver: Option<u64>,
    /// it was made in this chat, which has no project
    pub chat: Option<String>,
    /// a text page's words, per (project, page, version)
    pub text: HashMap<(String, String, u64), Option<Result<Value, String>>>,
    /// Remove was clicked once
    armed: bool,
}

fn newest(pg: &Value) -> Value {
    pg["versions"].as_array().and_then(|a| a.last()).cloned().unwrap_or(json!({}))
}

impl App {
    pub(super) fn pages_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let mut list = p["pages"].as_array().cloned().unwrap_or_default();
        list.sort_by_key(|x| std::cmp::Reverse(x["updated"].as_u64().unwrap_or(0)));
        if let Some(pg) = self.pj.pages.sel.clone().and_then(|id| list.iter().find(|x| x["id"] == json!(id)).cloned()) {
            return self.page_view(ui, p, &pid, &pg);
        }
        self.pj.pages.sel = None;
        intro(ui, "Weaves are reports, charts and mock-ups the architect made for you.", "Ask the architect for one (\"show me that as a weave\"). A weave of text is read here. The others open in a separate Edge or Chrome window that is started without a network connection, so they load nothing from the internet and send nothing to it. Every version is kept, up to 40 of each, and weaves stay on this PC.");
        ui.add_space(TIGHT);
        if list.is_empty() {
            muted(ui, "None yet. Ask the architect to show you something as a weave.", 12.5);
            return;
        }
        ui.spacing_mut().item_spacing.y = GAP;
        for (i, pg) in list.iter().enumerate() {
            let v = newest(pg);
            let n = v["n"].as_u64().unwrap_or(1);
            let about = if str_of(pg, "about").is_empty() { str_of(&v, "note") } else { str_of(pg, "about") };
            let new = pg["seen"] != json!(true);
            let right = format!("{}{}{}", if new { "New  " } else { "" }, if n > 1 { format!("version {}  ", n) } else { String::new() }, ago(pg["updated"].as_u64().unwrap_or(0)));
            if item(ui, &format!("page:{}", i), (if v["kind"] == json!("html") { ic::LOOK } else { ic::FILE }, if new { ACCENT() } else { MUTED() }), str_of(pg, "title"), about, (&right, if new { ACCENT() } else { MUTED() }), false).clicked() {
                self.page_show(str_of(pg, "id"));
            }
        }
    }

    pub(super) fn page_show(&mut self, id: &str) {
        self.pj.pages.sel = Some(id.to_string());
        self.pj.pages.ver = None;
        self.pj.pages.armed = false;
    }

    /// a page from its card in the chat `sid`: an HTML page in its window, words on the project's Pages
    pub(super) fn open_page(&mut self, sid: &str, id: &str, title: &str, n: u64) {
        let pid = self.sessions.iter().find(|r| str_of(r, "id") == sid).and_then(|r| r["project"].as_str()).unwrap_or("").to_string();
        let page = self.proj(&pid).and_then(|p| p["pages"].as_array()?.iter().find(|x| if id.is_empty() { str_of(x, "title").eq_ignore_ascii_case(title) } else { str_of(x, "id") == id }).cloned());
        let own = pid.is_empty().then(|| self.be.chat_page(sid, id, title)).flatten();
        let Some(pg) = page.or(own.clone()) else {
            self.alert = Some("This weave is no longer there: it was removed.".into());
            return;
        };
        let pid = if own.is_some() { crate::chats::PLAIN.to_string() } else { pid };
        let id = str_of(&pg, "id").to_string();
        // (an older version may be gone: only the last 40 are kept)
        let ver = pg["versions"].as_array().and_then(|a| a.iter().find(|v| v["n"] == json!(n))).cloned().unwrap_or(newest(&pg));
        let n = ver["n"].as_u64().unwrap_or(n);
        if matches!(str_of(&ver, "kind"), "html" | "svg") {
            self.op(Op::Proj(POp::Page { pid: pid.clone() }), move |be| be.page_open(&pid, &id, n));
        } else if own.is_some() {
            self.page_show(&id);
            self.pj.note.remove(&pid);
            self.pj.pages.chat = Some(sid.to_string());
            self.pj.pages.ver = if newest(&pg)["n"] == ver["n"] { None } else { Some(n) };
        } else {
            self.select(&pid);
            self.pj.tab = super::projui::Tab::Pages;
            self.page_show(&id);
            self.pj.pages.ver = if newest(&pg)["n"] == ver["n"] { None } else { Some(n) };
        }
    }
    /// the words of a page that a chat without a project made, over that chat. False: it is not there any more
    pub(super) fn chat_page_view(&mut self, ui: &mut egui::Ui) -> bool {
        let (Some(sid), Some(id)) = (self.pj.pages.chat.clone(), self.pj.pages.sel.clone()) else { return false };
        let Some(pg) = self.be.chat_page(&sid, &id, "") else { return false };
        self.page_view(ui, &json!({"forcedLocal": pg["locked"]}), crate::chats::PLAIN, &pg);
        true
    }
    fn page_view(&mut self, ui: &mut egui::Ui, p: &Value, pid: &str, pg: &Value) {
        let id = str_of(pg, "id").to_string();
        let versions = pg["versions"].as_array().cloned().unwrap_or_default();
        let last = newest(pg);
        let v = self.pj.pages.ver.and_then(|n| versions.iter().find(|x| x["n"] == json!(n)).cloned()).unwrap_or(last.clone());
        let n = v["n"].as_u64().unwrap_or(1);
        let html = v["kind"] == json!("html");
        let own = pg["sid"].is_string();
        // (its words begin where the title does; what shows under the pointer reaches further out)
        let b = ui.horizontal(|ui| {
            ui.add_space(-ui.spacing().button_padding.x);
            quiet(ui, |ui| ui.button(RichText::new(if own { "Back to the chat" } else { "All weaves" }).font(sans(13.0))))
        });
        let b = b.inner;
        probe("page:back", &b);
        if b.clicked() {
            self.pj.pages.sel = None;
        }
        ui.add_space(HAIR);
        let t = ui.add(egui::Label::new(RichText::new(str_of(pg, "title")).font(display(20.0)).color(TEXT())).wrap());
        probe("page:title", &t);
        if !str_of(pg, "about").is_empty() {
            ui.add(egui::Label::new(RichText::new(str_of(pg, "about")).font(sans(13.5)).color(MUTED())).wrap());
        }
        let mut line = format!("{}, {}", if own { "Made in this chat" } else { "By the architect" }, ago(v["at"].as_u64().unwrap_or_else(now_ms)));
        if !str_of(&v, "note").is_empty() {
            line.push_str(&format!(". {}", str_of(&v, "note")));
        }
        muted(ui, line, 12.5);
        ui.add_space(TIGHT);
        let mut act: Option<&'static str> = None;
        ui.horizontal_wrapped(|ui| {
            if html {
                let b = primary(ui, true, "Open weave").on_hover_text("In a window of its own, without a network connection");
                probe("page:open", &b);
                if b.clicked() {
                    act = Some("open");
                }
            }
            let b = button(ui, true, "Save a copy").on_hover_text(if own { "Puts this version into the chat's folder as a file" } else { "Puts this version into the project's folder as a file" });
            probe("page:save", &b);
            if b.clicked() {
                act = Some("save");
            }
            let armed = self.pj.pages.armed;
            let b = danger(ui, true, if armed { "Remove every version?" } else { "Remove" });
            probe("page:remove", &b);
            if b.clicked() {
                if armed { act = Some("remove") } else { self.pj.pages.armed = true }
            } else if armed && b.clicked_elsewhere() {
                self.pj.pages.armed = false;
            }
            if versions.len() > 1 {
                let r = combo("page-ver").selected_text(format!("Version {}", n)).width(110.0).show_ui(ui, |ui| {
                    for x in versions.iter().rev() {
                        let k = x["n"].as_u64().unwrap_or(0);
                        if ui.selectable_label(k == n, format!("Version {}, {}", k, ago(x["at"].as_u64().unwrap_or(0)))).clicked() {
                            self.pj.pages.ver = if x["n"] == last["n"] { None } else { Some(k) };
                        }
                    }
                });
                probe("page:ver", &r.response);
            }
        });
        if let Some((t, bad)) = own.then(|| self.pj.note.get(pid)).flatten() {
            ui.add_space(TIGHT);
            if *bad { notice(ui, "error", None, t, &[]) } else { muted(ui, t.as_str(), 12.5); }
        }
        ui.add_space(GAP);
        let (p2, i2) = (pid.to_string(), id.clone());
        match act {
            Some("open") => self.op(Op::Proj(POp::Page { pid: pid.into() }), move |be| be.page_open(&p2, &i2, n)),
            Some("save") => self.op(Op::Proj(POp::Page { pid: pid.into() }), move |be| be.page_save(&p2, &i2, n)),
            Some("remove") => {
                self.pj.pages.sel = None;
                self.op(Op::Proj(POp::Page { pid: pid.into() }), move |be| be.page_remove(&p2, &i2))
            }
            _ => {}
        }
        if html {
            muted(ui, if p["forcedLocal"] == json!(true) { "It opens in its own window, without a network connection. This folder stays on this PC, so the weave's scripts, links and forms are off too." } else { "It opens in its own window, without a network connection." }, 12.5);
            return;
        }
        let key = (pid.to_string(), id.clone(), n);
        match self.pj.pages.text.get(&key) {
            None => {
                self.pj.pages.text.insert(key, None);
                let (p2, i2) = (pid.to_string(), id.clone());
                self.op(Op::Proj(POp::PageText { pid: pid.into(), id, n }), move |be| be.page_text(&p2, &i2, n));
            }
            Some(None) => {
                muted(ui, "Loading...", 12.5);
            }
            Some(Some(Err(e))) => notice(ui, "error", None, e, &[]),
            Some(Some(Ok(t))) => {
                if t["more"] == json!(true) {
                    muted(ui, format!("This weave is long: only its first {} KB are shown. Save a copy to read all of it.", crate::pages::SHOWN >> 10), 12.5);
                    ui.add_space(TIGHT);
                }
                let r = card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    md(ui, str_of(t, "text"), &[]);
                });
                probe("page:text", &r.response);
            }
        }
    }
}
