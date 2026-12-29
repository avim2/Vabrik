// The page "Use this PC" (src/screen, src/web): the two switches (programs, websites), how it asks and how to stop it, and the sign-ins it may
// type in itself.
use super::uitest::probe;
use super::{theme::*, App, Op};
use crate::util::*;
use eframe::egui::{Align, Label, Layout, RichText, TextEdit, Ui};
use serde_json::{json, Value};

#[derive(Default)]
pub struct ScreenUi {
    pub open: bool,
    pub due: bool,
    page: Option<Value>,
    error: String,
    /// a new sign-in: the programs that are open, the chosen one, and what is typed
    pub(super) programs: Option<Vec<Value>>,
    new: bool,
    pub(super) of: Option<usize>,
    pub(super) name: String,
    pub(super) pass: String,
    sure: Option<String>,
}

impl App {
    pub(super) fn screen_open(&mut self) {
        self.updates_open();
        self.screen = ScreenUi { open: true, due: true, ..Default::default() };
    }
    pub(super) fn on_screen(&mut self, r: Result<Value, String>) {
        let s = &mut self.screen;
        match r {
            Ok(v) if v.get("can").is_some() => s.page = Some(v),
            Ok(v) if v["programs"].is_array() => s.programs = v["programs"].as_array().cloned(),
            Ok(v) => {
                s.error.clear();
                s.due = true;
                if v["saved"] == json!(true) {
                    (s.new, s.of, s.programs) = (false, None, None);
                    s.name.clear();
                    s.pass.clear();
                }
            }
            Err(e) => (s.error, s.due) = (e, true),
        }
    }
    pub(super) fn screen_page(&mut self, ui: &mut Ui) {
        if std::mem::take(&mut self.screen.due) {
            self.op(Op::Screen, |be| Ok(be.screen_view()));
        }
        ui.add_space(GAP);
        intro(ui, "Models can work in the programs on this PC and on websites, as you do with mouse and keyboard.", "Ask for it in a chat, such as \"make a PDF of this letter in Word\". It reads a window's buttons and boxes by their names and presses them without moving your mouse, wherever the program allows that.");
        ui.add_space(PAD);
        let Some(p) = self.screen.page.clone() else {
            muted(ui, "Loading...", 12.5);
            return;
        };
        if !self.screen.error.is_empty() {
            let e = self.screen.error.clone();
            notice(ui, "error", None, &e, &[]);
            ui.add_space(GAP);
        }
        let (on, can) = (p["on"] == json!(true), p["can"] == json!(true));
        ui.horizontal(|ui| {
            heading(ui, "Let models work in your programs");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = switch(ui, can, on, "Let models work in your programs");
                probe("pcuse:on", &r);
                if r.clicked() {
                    self.op(Op::Screen, move |be| be.screen_set(!on).map(|_| json!({})));
                }
            });
        });
        let line = |ui: &mut Ui, t: &str| {
            ui.add(Label::new(RichText::new(t).font(sans(12.5)).color(MUTED())).wrap());
            ui.add_space(TIGHT);
        };
        ui.add_space(TIGHT);
        line(ui, "On: a chat's model can open programs, read their windows, press and write in them. What stands in those windows goes to the maker of the chat's model.");
        line(ui, if can { "Off: no model can." } else { "This works on Windows only." });
        ui.add_space(PAD);
        let web = p["web"] == json!(true);
        ui.horizontal(|ui| {
            heading(ui, "Let models use websites");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = switch(ui, true, web, "Let models use websites");
                probe("pcuse:web", &r);
                if r.clicked() {
                    self.op(Op::Screen, move |be| be.web_set(!web).map(|_| json!({})));
                }
            });
        });
        ui.add_space(TIGHT);
        line(ui, "On: a chat's model can open websites, read them, press and write there. It does so in a browser window that Vabrik opens for it (Edge or Chrome), which knows nothing of your own browser: none of your sign-ins, history or bookmarks. What stands on the pages goes to the maker of the chat's model.");
        line(ui, "Off: no model can.");
        line(ui, "When a website wants you to sign in, do it yourself in that window. It stays signed in there for the next time.");
        if p["webKept"] == json!(true) {
            let sure = self.screen.sure.as_deref() == Some("web:");
            let r = if sure { danger(ui, true, "Yes, forget them all") } else { button(ui, true, "Forget the sign-ins of that window") };
            probe("pcuse:forget", &r);
            if r.clicked() {
                if sure {
                    self.screen.sure = None;
                    self.op(Op::Screen, move |be| be.web_forget().map(|_| json!({})));
                } else {
                    self.screen.sure = Some("web:".into());
                }
            }
        }
        if let Some(b) = p["busy"].as_object() {
            ui.add_space(GAP);
            ui.horizontal(|ui| {
                let t = b["program"].as_str().filter(|t| !t.is_empty()).map(|t| format!("It works in {} now", t)).unwrap_or_else(|| "It is at work now".into());
                ui.label(RichText::new(t).font(bold(13.5)).color(TEXT()));
                let r = button(ui, true, "Stop");
                probe("pcuse:stop", &r);
                if r.clicked() {
                    self.be.screen_stop();
                }
            });
        }
        ui.add_space(PAD);
        section(ui, "When it asks you", "This goes by the permission mode of the chat. A yes to a program or a website counts for that chat until Vabrik ends.");
        ui.add_space(TIGHT);
        line(ui, "Manual and Edits: before each round of steps. You see all of them first.");
        line(ui, "Auto: once for each program and each website, and each time before it sends, buys or deletes something.");
        line(ui, "Auto+: never.");
        ui.add_space(PAD);
        section(ui, "Stopping it", if can { "A bar at the top of the screen shows where it works, and the step." } else { "It ends at once. What it did before stays done." });
        ui.add_space(TIGHT);
        if !can {
            line(ui, "Press Stop in the chat, or on this page while it works.");
        } else {
            line(ui, "Press Esc twice, or press the bar at the top of the screen. While you use the mouse or keyboard, it waits. Only on websites it goes on: it does not need your mouse there.");
        }
        ui.add_space(PAD);
        section(ui, "Closed to it", "This holds in every mode, also in Auto+.");
        ui.add_space(TIGHT);
        line(ui, "Vabrik itself, password managers, terminals, programs that run as an administrator, and Windows' own sign-in and permission windows. On websites: every box for a password, a code or a card number, sites that keep passwords, and downloads.");
        if !can {
            return;
        }
        ui.add_space(PAD);
        section(ui, "Saved sign-ins", "For programs that ask for a password. Vabrik types it in by itself, and only into the program you saved it for. It is locked for your Windows account. No model, phone or log ever gets it. Web pages are not for here: your browser keeps those passwords.");
        ui.add_space(TIGHT);
        let l = p["keys"].as_array().cloned().unwrap_or_default();
        if l.is_empty() && !self.screen.new {
            line(ui, "None yet. A program that asks for a password then waits for you.");
        }
        for (i, k) in l.iter().enumerate() {
            let key = str_of(k, "key").to_string();
            let sure = self.screen.sure.as_deref() == Some(key.as_str());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let r = if sure { danger(ui, true, "Yes, remove it") } else { button(ui, true, "Remove") };
                    probe(&format!("pcuse:drop:{}", i), &r);
                    if r.clicked() {
                        if sure {
                            self.screen.sure = None;
                            let key = key.clone();
                            self.op(Op::Screen, move |be| be.screen_key_drop(&key).map(|_| json!({})));
                        } else {
                            self.screen.sure = Some(key.clone());
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let t = if str_of(k, "name").is_empty() { str_of(k, "title").to_string() } else { format!("{}: {}", str_of(k, "title"), str_of(k, "name")) };
                        ui.add(Label::new(RichText::new(t).font(sans(13.5)).color(TEXT())).truncate());
                    });
                });
            });
            ui.add_space(TIGHT);
        }
        ui.add_space(TIGHT);
        if !self.screen.new {
            let r = button(ui, true, "Add a sign-in");
            probe("pcuse:add", &r);
            if r.clicked() {
                self.screen.new = true;
                self.screen.programs = None;
                self.op(Op::Screen, |be| Ok(json!({"programs": be.screen_programs()})));
            }
            return;
        }
        muted(ui, "Which program? It has to be open.", 12.5);
        ui.add_space(TIGHT);
        match self.screen.programs.clone() {
            None => {
                muted(ui, "Looking...", 12.5);
            }
            Some(l) if l.is_empty() => {
                muted(ui, "No program is open that this can be saved for. Open it, then press \"Look again\".", 12.5);
            }
            Some(l) => {
                ui.horizontal_wrapped(|ui| {
                    for (i, x) in l.iter().enumerate() {
                        let r = seg_btn(ui, self.screen.of == Some(i), str_of(x, "name"), None).on_hover_text(str_of(x, "title"));
                        probe(&format!("pcuse:prog:{}", i), &r);
                        if r.clicked() {
                            self.screen.of = Some(i);
                        }
                    }
                });
            }
        }
        ui.add_space(GAP);
        let w = ui.available_width().min(320.0);
        let r = ui.add(TextEdit::singleline(&mut self.screen.name).desired_width(w).font(sans(13.5)).char_limit(200).hint_text("Name or e-mail address"));
        probe("pcuse:name", &r);
        ui.add_space(TIGHT);
        let r = ui.add(TextEdit::singleline(&mut self.screen.pass).desired_width(w).font(sans(13.5)).char_limit(500).password(true).hint_text("Password"));
        probe("pcuse:pass", &r);
        ui.add_space(GAP);
        ui.horizontal(|ui| {
            let chosen = self.screen.of.and_then(|i| self.screen.programs.as_ref()?.get(i).cloned());
            let r = primary(ui, chosen.is_some() && !self.screen.pass.is_empty(), "Save");
            probe("pcuse:save", &r);
            if r.clicked() {
                if let Some(x) = chosen {
                    let (name, pass) = (self.screen.name.clone(), std::mem::take(&mut self.screen.pass));
                    self.op(Op::Screen, move |be| be.screen_key(str_of(&x, "path"), str_of(&x, "name"), &name, &pass).map(|_| json!({"saved": true})));
                }
            }
            if button(ui, true, "Look again").clicked() {
                self.screen.of = None;
                self.op(Op::Screen, |be| Ok(json!({"programs": be.screen_programs()})));
            }
            let r = button(ui, true, "Cancel");
            probe("pcuse:cancel", &r);
            if r.clicked() {
                (self.screen.new, self.screen.of) = (false, None);
                self.screen.pass.clear();
            }
        });
    }
    /// tests: a page with everything on it, and the longest names
    pub(super) fn ut_pcpage(&mut self, long: &str) {
        self.screen.due = false;
        self.screen.page = Some(json!({"on": true, "can": true, "keys": [{"key": "a", "title": long, "name": long, "exe": "a.exe"}, {"key": "b", "title": "Shop", "name": "", "exe": "b.exe"}], "busy": {"program": "Word", "step": "press \"Save\"", "waits": false}}));
        self.screen.new = true;
        self.screen.of = Some(0);
        self.screen.programs = Some(vec![json!({"path": "C:\\a\\a.exe", "name": "Shop", "title": long}), json!({"path": "C:\\b\\b.exe", "name": long, "title": "b"})]);
    }
}
