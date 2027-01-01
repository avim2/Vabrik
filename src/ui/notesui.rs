// The Notes page: what every model knows about the owner (toolbox/mind.rs), the owner's notes on models (notes.rs), and the skills
// that are here (skills.rs). One page with three parts.
use super::{theme::*, uitest::probe, App, Op};
use crate::toolbox::mind::STYLES;
use crate::util::str_of;
use eframe::egui::{Align, Key, Label, Layout, RichText, TextEdit, Ui};
use serde_json::{json, Value};

#[derive(Default)]
pub struct NotesUi {
    pub open: bool,
    /// 0: you, 1: models, 2: skills
    pub tab: usize,
    pub page: Option<Value>,
    /// what is shown is out of date
    pub due: bool,
    /// the words about oneself as they are being written, and a style of one's own
    you: Option<String>,
    style: Option<String>,
    add: String,
    edit: Option<(String, String)>,
    fresh: bool,
    /// the line (or "all") whose Delete was pressed once
    pub(super) drop: String,
    more: bool,
    error: String,
    /// the folder of the chat or project that was open
    pub dir: Option<std::path::PathBuf>,
    pub skills: super::skillui::SkillUi,
}

/// where a line is from
fn from(e: &Value) -> String {
    let mut o = match (str_of(e, "by"), e["from"].as_str().filter(|t| !t.is_empty())) {
        ("owner", _) => "You wrote it".to_string(),
        (_, Some(t)) if e["area"].is_string() => format!("Learned in \"{}\", {}", t, super::tasteui::standing(e)),
        (_, Some(t)) => format!("Kept by {} in \"{}\"", str_of(e, "model"), t),
        _ => format!("Kept by {}", str_of(e, "model")),
    };
    if !str_of(e, "words").is_empty() && e["by"] != json!("owner") {
        o.push_str(&format!("\nYou said: {}", str_of(e, "words")));
    }
    if let Some(h) = e["history"].as_array().and_then(|h| h.last()) {
        o.push_str(&format!("\nBefore, it {}", str_of(h, "what")));
    }
    match e["folder"].as_str().filter(|f| !f.is_empty()) {
        Some(f) => o.push_str(&format!("\nOnly told in chats in {}", f)),
        None if e["by"] != json!("owner") && e["away"] != json!(true) => o.push_str("\nOnly told to models on this PC, because you said it to one of them"),
        _ => {}
    }
    o
}

/// what the switch does (nocode.rs), here and at the first start
pub(super) const NOCODE_ON: &str = "On: models ask what you want to make, decide the technical part themselves and show no code. Chats work by themselves: they do the work in their folder without asking, leave the rest of this PC alone, and ask only before something goes online, is sent, installed or deleted for good. This takes the place of Manual, Edits and Auto. A new project starts with one question, and its finished work is saved in its folder without asking you.";
const NOCODE_OFF: &str = "Off: chats, projects and permissions work as you set them. For a single chat, write /nocode in it.";

impl App {
    pub(super) fn notes_open(&mut self, tab: usize) {
        let row = self.cur_row().filter(|r| r["research"] != json!(true)).cloned();
        let pid = self.aim().or_else(|| row.as_ref().and_then(|r| r["project"].as_str().map(String::from)));
        let dir = match &pid {
            Some(p) => self.pj.projects.iter().find(|x| str_of(x, "id") == p).map(|x| str_of(x, "folder").to_string()),
            None => row.as_ref().map(|r| str_of(r, "cwd").to_string()),
        };
        // (it stands where the Updates page and its kin stand)
        self.updates_open();
        self.notes = NotesUi { open: true, tab, due: true, dir: dir.filter(|d| !d.is_empty()).map(std::path::PathBuf::from), ..Default::default() };
        self.notes.skills.due = true;
    }
    pub(super) fn on_notes(&mut self, r: Result<Value, String>) {
        match r {
            Ok(v) if v["list"].is_array() => self.notes.page = Some(v),
            Ok(_) => {
                self.notes.error.clear();
                self.notes.due = true;
            }
            Err(e) => {
                self.notes.error = e;
                self.notes.due = true;
            }
        }
    }
    pub(super) fn notes_do(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<(), String> + Send + 'static) {
        self.op(Op::Notes, move |be| f(be).map(|_| json!({})));
    }
    pub(super) fn notes_page(&mut self, ui: &mut Ui) {
        if std::mem::take(&mut self.notes.due) {
            self.op(Op::Notes, |be| Ok(be.mind_page()));
        }
        ui.add_space(GAP);
        match self.notes.tab {
            1 => intro(ui, "What each architect should keep in mind about one model.", "Every architect that has the model on its team reads your note."),
            2 => intro(ui, "Instructions for one kind of work.", "Models find them by themselves, and you can use one with a $ in a message."),
            _ => intro(ui, "What every model should know about you.", "It is told to every model before it answers, companies' models too."),
        }
        if !self.notes.error.is_empty() {
            let e = self.notes.error.clone();
            let r = ui.add(Label::new(RichText::new(e).font(sans(13.0)).color(BAD())).wrap());
            probe("notes:error", &r);
            ui.add_space(TIGHT);
        }
        match self.notes.tab {
            1 => {
                muted(ui, "Every architect that has the model on its team reads your note.", 13.0);
                ui.add_space(TIGHT);
                let cat = self.pj.catalogue.clone();
                self.notes_rows(ui, &cat);
            }
            2 => self.notes_skills(ui),
            _ => {
                self.notes_you(ui);
                if self.more(ui, "you", "notes on models")
                    && super::settingsui::lines(ui, |ui, l| l.go(ui, "notes:tab:1", "Notes on models", "What every architect should keep in mind about one of them, such as what it is good at.", ""))
                {
                    self.notes_open(1);
                }
            }
        }
    }
    fn notes_you(&mut self, ui: &mut Ui) {
        let Some(v) = self.notes.page.clone() else {
            muted(ui, "One moment", 13.0);
            return;
        };
        // ------------------------------------------------ for people who do not write code (nocode.rs)
        let on = v["nocode"] == json!(true);
        let mut turn = false;
        ui.horizontal(|ui| {
            heading(ui, "I don't write code");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let c = switch(ui, true, on, "I don't write code");
                probe("notes:nocode", &c);
                turn = c.clicked();
            });
        });
        if turn {
            self.notes_do(move |be| be.mind_set("nocode", &json!(!on)));
        }
        muted(ui, NOCODE_ON, 13.0);
        muted(ui, NOCODE_OFF, 13.0);
        ui.add_space(PAD);
        // ------------------------------------------------ the owner's own words
        section(ui, "About you", "Every model reads this before it answers, companies' models too: what you do, what you use, how you like to work. Passwords and keys are not saved.");
        let saved = str_of(&v, "you").to_string();
        let mut t = self.notes.you.clone().unwrap_or_else(|| saved.clone());
        let r = ui.add(TextEdit::multiline(&mut t).desired_rows(4).desired_width(f32::INFINITY).font(sans(13.5)).char_limit(1500).hint_text("I build furniture and write my own small programs. Metric units. Ask me before you add a library."));
        probe("notes:you", &r);
        if r.changed() {
            self.notes.you = Some(t.clone());
        }
        if t.trim() != saved.trim() {
            ui.horizontal(|ui| {
                let b = primary(ui, true, "Save");
                probe("notes:you:save", &b);
                if b.clicked() {
                    // (what is saved stands in the box until the page is read again)
                    let w = json!(t.clone());
                    self.notes_do(move |be| be.mind_set("you", &w));
                }
                if button(ui, true, "Undo").clicked() {
                    self.notes.you = None;
                }
            });
        }
        ui.add_space(PAD);
        // ------------------------------------------------ how answers are
        section(ui, "Answers", "How models answer in every chat. One chat can have its own: write /style in it.");
        let now = str_of(&v, "style").to_string();
        let own = !now.is_empty() && !STYLES.iter().any(|s| s.0 == now);
        let writes = self.notes.style.is_some();
        ui.horizontal_wrapped(|ui| {
            seg(ui, |ui| {
                for s in STYLES {
                    let on = !writes && (now == s.0 || now.is_empty() && s.2.is_empty());
                    let b = seg_btn(ui, on, s.0, None).on_hover_text(s.1);
                    probe(&format!("notes:style:{}", s.0), &b);
                    if b.clicked() && (!on || writes) {
                        self.notes.style = None;
                        self.notes_do(move |be| be.mind_set("style", &json!(s.0)));
                    }
                }
                let b = seg_btn(ui, own || writes, "Your own", None).on_hover_text("In your own words");
                probe("notes:style:own", &b);
                if b.clicked() && !writes {
                    self.notes.style = Some(if own { now.clone() } else { String::new() });
                }
            });
        });
        if let Some(mut t) = self.notes.style.clone() {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, true, "Cancel").clicked() {
                        self.notes.style = None;
                        return;
                    }
                    let b = button(ui, !t.trim().is_empty(), "Save");
                    probe("notes:style:save", &b);
                    let r = ui.add(TextEdit::singleline(&mut t).desired_width(f32::INFINITY).char_limit(400).hint_text("Answer in lists, with the numbers in bold"));
                    probe("notes:style:words", &r);
                    self.notes.style = Some(t.clone());
                    if !t.trim().is_empty() && (b.clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                        self.notes.style = None;
                        self.notes_do(move |be| be.mind_set("style", &json!(t)));
                    }
                });
            });
        } else if own {
            muted(ui, now.clone(), 13.0);
        }
        ui.add_space(PAD);
        // ------------------------------------------------ what is remembered
        let learn = v["learn"] == json!(true);
        let mut turn = false;
        ui.horizontal(|ui| {
            section(ui, "Remembered", "Told in every chat, as information. In a chat, a line that begins with # and a space comes here. A model may add only what you said about yourself in that chat, and shows it as a step of its work. A chat with the tick \"Don't remember this chat\" adds nothing and is told nothing.");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let c = switch(ui, true, learn, "Models may add notes about you");
                probe("notes:learn", &c);
                turn = c.clicked();
                ui.label(RichText::new("Models may add notes about you").font(sans(13.0)).color(MUTED()));
            });
        });
        if turn {
            self.notes_do(move |be| be.mind_set("learn", &json!(!learn)));
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = !self.notes.add.trim().is_empty();
                let b = button(ui, ok, "Add");
                probe("notes:add:go", &b);
                let r = ui.add(TextEdit::singleline(&mut self.notes.add).desired_width(f32::INFINITY).char_limit(400).hint_text("Something to remember"));
                probe("notes:add", &r);
                if ok && (b.clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))) {
                    let t = std::mem::take(&mut self.notes.add);
                    r.request_focus();
                    self.notes_do(move |be| be.mind_keep(None, None, &t).map(|_| ()));
                }
            });
        });
        ui.add_space(TIGHT);
        let l: Vec<Value> = v["list"].as_array().into_iter().flatten().filter(|e| e["area"].is_null()).cloned().collect();
        let some = if self.notes.more { l.len() } else { 12 };
        for e in l.iter().take(some) {
            self.notes_line(ui, e);
        }
        if l.is_empty() {
            muted(ui, "Nothing yet.", 13.0);
            ui.add_space(PAD);
            self.notes_taste(ui, &v);
            return;
        }
        ui.add_space(TIGHT);
        ui.horizontal(|ui| {
            if l.len() > some && button(ui, true, "Show more").clicked() {
                self.notes.more = true;
            }
            let sure = self.notes.drop == "all";
            let b = button(ui, true, &if sure { format!("Delete all {}", l.len()) } else { "Delete all".to_string() });
            probe("notes:all", &b);
            if b.clicked() {
                if sure {
                    self.notes_do(|be| be.mind_forget(None));
                }
                self.notes.drop = if sure { String::new() } else { "all".into() };
            }
            if sure && button(ui, true, "Keep").clicked() {
                self.notes.drop.clear();
            }
        });
        ui.add_space(PAD);
        self.notes_taste(ui, &v);
    }
    pub(super) fn notes_line(&mut self, ui: &mut Ui, e: &Value) {
        let id = str_of(e, "id").to_string();
        if let Some((_, mut t)) = self.notes.edit.clone().filter(|x| x.0 == id) {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let leave = button(ui, true, "Cancel").clicked();
                    let b = button(ui, !t.trim().is_empty(), "Save");
                    probe("notes:save", &b);
                    let r = ui.add(TextEdit::singleline(&mut t).desired_width(f32::INFINITY).char_limit(400));
                    probe("notes:edit", &r);
                    if std::mem::take(&mut self.notes.fresh) {
                        r.request_focus();
                    }
                    self.notes.edit = Some((id.clone(), t.clone()));
                    let save = !t.trim().is_empty() && (b.clicked() || r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)));
                    if save || leave {
                        self.notes.edit = None;
                    }
                    if save {
                        self.notes_do(move |be| be.mind_keep(None, Some(&id), &t).map(|_| ()));
                    }
                });
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                quiet(ui, |ui| {
                    // (asked once more in the same place: nothing moves)
                    let sure = self.notes.drop == id;
                    let b = button(ui, true, if sure { "Delete it" } else { "Delete" });
                    probe(&format!("notes:delete:{}", id), &b);
                    if b.clicked() {
                        let i = id.clone();
                        if sure {
                            self.notes_do(move |be| be.mind_forget(Some(&i)));
                        }
                        self.notes.drop = if sure { String::new() } else { id.clone() };
                    }
                    let b = button(ui, true, if sure { "Keep" } else { "Edit" });
                    probe(&format!("notes:edit:{}", id), &b);
                    if b.clicked() {
                        if sure {
                            self.notes.drop.clear();
                        } else {
                            self.notes.edit = Some((id.clone(), str_of(e, "text").into()));
                            self.notes.fresh = true;
                        }
                    }
                });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let r = ui.add(Label::new(RichText::new(str_of(e, "text")).font(sans(13.5)).color(TEXT())).truncate());
                    probe(&format!("notes:line:{}", id), &r);
                    r.on_hover_ui(|ui| {
                        ui.set_max_width(420.0);
                        ui.label(RichText::new(format!("{}\n\n{}", str_of(e, "text"), from(e))).font(sans(12.5)).color(TEXT()));
                    });
                });
            });
        });
    }
}
