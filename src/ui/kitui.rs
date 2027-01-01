// The game kit for Godot (gamekit.rs) in the window: the one line that suggests it where a project uses Godot, its switch among the
// project's settings, and the part of the Updates page where it is fetched and deleted. Nothing is fetched but what the owner presses
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::gamekit::{self, Line};
use crate::util::str_of;
use eframe::egui::{self, Frame, RichText, Ui};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

#[derive(Default)]
pub struct KitUi {
    /// what was last looked at, and when: (folder and words) -> line. Files are read for it, so not in every frame
    seen: HashMap<String, (f64, Line)>,
    st: Value,
    st_at: f64,
    /// "Delete" was pressed once
    pub sure: bool,
    /// Microsoft's setup was opened from here: until it is done, the updater looks again now and then
    pub tools_at: Option<f64>,
    /// when the updater was asked to look last
    asked_at: Option<f64>,
    /// what a test sees of what would be opened
    pub opened: String,
    /// it was asked for: until the updater has begun, a second press asks for nothing
    going: bool,
}
/// how long a look holds, in seconds
const HOLDS: f64 = 2.0;
const AGAIN: f64 = 20.0;

impl App {
    pub(super) fn kit_event(&mut self) {
        self.kit.seen.clear();
        self.kit.st_at = f64::MIN;
    }
    /// (a test does not wait until it looks again)
    pub(super) fn kit_soon(&mut self) {
        self.kit.asked_at = None;
        self.kit_event();
    }
    fn kit_st(&mut self) -> Value {
        let now = self.now();
        if self.kit.st_at == f64::MIN || now - self.kit.st_at > HOLDS || self.kit.st.is_null() {
            (self.kit.st, self.kit.st_at) = (self.be.kit_state(), now);
        }
        self.kit.st.clone()
    }
    fn kit_at(&mut self, dir: &str, words: &str) -> Line {
        let (now, k) = (self.now(), format!("{}\n{}", dir, words));
        if let Some((_, l)) = self.kit.seen.get(&k).filter(|x| now - x.0 < HOLDS) {
            return l.clone();
        }
        let l = self.be.kit_line(Path::new(dir), words);
        // (nobody has looked yet, or Microsoft's setup may be done by now)
        let waits = matches!(l, Line::Tools(_)) && self.kit.tools_at.is_some();
        if (l == Line::Look || waits) && self.kit.asked_at.is_none_or(|t| now - t > AGAIN) && !self.pj.upd.job.is_object() {
            self.kit.asked_at = Some(now);
            let _ = self.be.kit_look();
        }
        self.kit.seen.insert(k, (now, l.clone()));
        l
    }
    /// the folder of the open chat or of its project, and the words that may name Godot
    fn kit_here(&self) -> Option<(String, String)> {
        if let Some(pid) = self.cur_proj() {
            return self.proj(&pid).map(|p| (str_of(p, "folder").to_string(), format!("{} {}", str_of(p, "name"), str_of(p, "brief"))));
        }
        let r = self.cur_row()?;
        match r["project"].as_str().and_then(|p| self.proj(p)) {
            Some(p) => Some((str_of(p, "folder").to_string(), format!("{} {} {}", str_of(p, "name"), str_of(p, "brief"), str_of(r, "title")))),
            None => Some((Some(str_of(r, "home")).filter(|h| !h.is_empty()).unwrap_or(str_of(r, "cwd")).to_string(), str_of(r, "title").to_string())),
        }
    }
    /// the line: over the message box of a chat, and under the head of a project
    pub(super) fn kit_strip(&mut self, ui: &mut Ui, head: bool) {
        // (a project's first page has the message box of its architect: there it stands over that, and once is enough)
        if head && self.pj.tab == super::projui::Tab::Home {
            return;
        }
        let Some((dir, words)) = self.kit_here().filter(|x| !x.0.is_empty()) else { return };
        let l = self.kit_at(&dir, &words);
        if matches!(l, Line::None | Line::Look) {
            return;
        }
        let st = self.kit_st();
        let (title, text, yes) = gamekit::words(&l, &st, self.nocode);
        let job = self.pj.upd.job.clone();
        let (mut go, mut no) = (false, false);
        let r = Frame::new().fill(BG3()).corner_radius(BOX).inner_margin(pad(PAD, GAP)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            let t = ui.label(RichText::new(title).font(bold(13.0)).color(TEXT()));
            probe("kit:title", &t);
            let text = if l == Line::Comes { said_of(&job) } else { text };
            if !text.is_empty() {
                let t = muted(ui, text, 12.0);
                probe("kit:text", &t);
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                let b = if l == Line::Comes { button(ui, true, yes) } else { primary(ui, !self.kit.going, yes) };
                probe("kit:yes", &b);
                go = b.clicked();
                if l != Line::Comes {
                    let b = button(ui, true, "Not now").on_hover_text("This project is not asked again. The switch among its settings stays");
                    probe("kit:no", &b);
                    no = b.clicked();
                }
            });
        });
        probe("kit:strip", &r.response);
        ui.add_space(GAP);
        if no {
            self.kit_put(&dir, false);
        } else if go {
            self.kit_go(&dir, &l);
        }
    }
    fn kit_put(&mut self, dir: &str, on: bool) {
        if let Err(e) = self.be.kit_put(Path::new(dir), on) {
            self.toast = Some((e, self.now() + 8.0));
        }
        self.kit_event();
    }
    /// what the line's button does
    fn kit_go(&mut self, dir: &str, l: &Line) {
        match l {
            Line::Comes => {
                self.updates_halt();
                self.kit_event();
            }
            Line::Tools(_) => self.kit_tools(),
            Line::Use => {
                self.kit_put(dir, true);
                self.kit_ready();
            }
            _ => {
                self.kit_put(dir, true);
                self.kit_fetch();
            }
        }
    }
    fn kit_ready(&mut self) {
        let t = "Models here know the game kit from their next message on.".to_string();
        (self.toast_good, self.toast) = (t.clone(), Some((t, self.now() + 6.0)));
    }
    fn kit_fetch(&mut self) {
        self.kit_op(|be| be.kit_get());
    }
    /// (beside the window: what runs by itself is stopped first, and that can take a while)
    fn kit_op(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<(), String> + Send + 'static) {
        if !std::mem::replace(&mut self.kit.going, true) {
            self.op(Op::Kit, move |be| f(be).map(|_| Value::Null));
        }
    }
    pub(super) fn on_kit(&mut self, r: Result<Value, String>) {
        self.kit.going = false;
        if let Err(e) = r {
            self.toast = Some((e, self.now() + 8.0));
        }
        self.pj.upd.job = self.be.updates_job();
        self.kit_event();
    }
    fn kit_tools(&mut self) {
        match gamekit::tools(&self.be.cfg) {
            Ok(s) => (self.kit.opened, self.kit.tools_at, self.kit.asked_at) = (s, Some(self.now()), Some(self.now())),
            Err(e) => self.toast = Some((e, self.now() + 8.0)),
        }
    }

    // ---------------------------------------------------------------- among a project's settings
    pub(super) fn kit_row(&mut self, ui: &mut Ui, p: &Value) {
        let dir = str_of(p, "folder").to_string();
        let st = self.kit_st();
        let said = gamekit::said(&self.be.cfg, Path::new(&dir));
        // (a project without Godot has no line about it)
        if st["offered"] != serde_json::json!(true) && said.is_none() || (said.is_none() && self.kit_at(&dir, &format!("{} {}", str_of(p, "name"), str_of(p, "brief"))) == Line::None) {
            return;
        }
        let here = gamekit::here(&self.be.cfg);
        let on = said == Some(true) && here;
        let busy = self.be.kit_busy();
        let mut press = false;
        setting(ui, "Game kit for Godot", "Gives this project's models Godot 4.8 and Blood, a compiled language for the busy parts of a game.", "On: models are told how to use it, and tests written in Blood are run. Off: they are told nothing of it.", |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                if busy {
                    muted(ui, said_of(&self.pj.upd.job), 12.0);
                } else if here {
                    let b = toggle(ui, on, "Use it here");
                    probe("kit:switch", &b);
                    press = b.clicked();
                } else {
                    let b = button(ui, !self.pj.upd.job.is_object() && !self.kit.going, "Get it");
                    probe("kit:get", &b);
                    press = b.clicked();
                    muted(ui, gamekit::mb(&st["left"]), 12.0);
                }
            });
        });
        ui.add_space(GAP);
        if press {
            self.kit_put(&dir, !on);
            if !here {
                self.kit_fetch();
            } else if !on {
                self.kit_ready();
            }
        }
    }

    // ---------------------------------------------------------------- on the Updates page
    pub(super) fn kit_part(&mut self, ui: &mut Ui) {
        if !cfg!(windows) {
            return;
        }
        let st = self.kit_st();
        let (busy, here, idle) = (self.be.kit_busy(), gamekit::here(&self.be.cfg), !self.pj.upd.busy && !self.pj.upd.job.is_object() && !self.kit.going);
        if st.is_null() && idle && self.kit.asked_at.is_none_or(|t| self.now() - t > AGAIN) {
            self.kit.asked_at = Some(self.now());
            let _ = self.be.kit_look();
        }
        section(ui, "Extras", "Parts that not everybody needs. They are fetched only when you press \"Get it\", and can be deleted again.");
        ui.add_space(TIGHT);
        let mut act = "";
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Game kit for Godot").font(bold(13.0)).color(TEXT()));
            let needs = str_of(&st, "needs");
            let why = str_of(&st, "why");
            let mut t = String::from("Godot 4.8 and Blood, a compiled language for the busy parts of a game. A project that uses Godot asks you once whether to use it.");
            if here && !needs.is_empty() {
                t.push_str(&format!(" Blood still needs {}.", gamekit::TOOLS_WORD));
            } else if !here && !needs.is_empty() {
                t.push_str(&format!(" It also needs {}, about 3 GB more.", gamekit::TOOLS_WORD));
            }
            if !why.is_empty() && !busy {
                t.push_str(&format!(" It did not work last time: {}.", why.trim_end_matches('.')));
            }
            muted(ui, t, 12.0);
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                if busy {
                    let b = button(ui, true, "Stop").on_hover_text("What was downloaded so far is kept");
                    probe("kit:up:stop", &b);
                    if b.clicked() {
                        act = "stop";
                    }
                    muted(ui, said_of(&self.pj.upd.job), 12.0);
                    return;
                }
                if !here {
                    let b = button(ui, idle && !st.is_null(), "Get it");
                    probe("kit:up:get", &b);
                    if b.clicked() {
                        act = "get";
                    }
                    muted(ui, gamekit::mb(&st["left"]), 12.0);
                    return;
                }
                if !needs.is_empty() {
                    let b = button(ui, true, "Get Microsoft's tools").on_hover_text("Opens Microsoft's own setup in a window of its own");
                    probe("kit:up:tools", &b);
                    if b.clicked() {
                        act = "tools";
                    }
                } else if !why.is_empty() || st["left"].as_u64().unwrap_or(0) > 0 {
                    let b = button(ui, idle, if why.is_empty() { "Update it" } else { "Try again" });
                    probe("kit:up:again", &b);
                    if b.clicked() {
                        act = "get";
                    }
                }
                let sure = self.kit.sure;
                let b = button(ui, idle, if sure { "Delete it" } else { "Delete" });
                probe("kit:up:delete", &b);
                if b.clicked() {
                    self.kit.sure = !sure;
                    if sure {
                        act = "drop";
                    }
                }
                if sure {
                    let k = button(ui, true, "Keep");
                    probe("kit:up:keep", &k);
                    if k.clicked() {
                        self.kit.sure = false;
                    }
                }
            });
        });
        probe("kit:up", &r.response);
        ui.add_space(GAP);
        match act {
            "get" => self.kit_fetch(),
            "stop" => self.updates_halt(),
            "tools" => self.kit_tools(),
            "drop" => self.kit_op(|be| be.kit_drop()),
            _ => return,
        }
        self.kit_event();
    }
}
/// how far the download is, in one line
fn said_of(job: &Value) -> String {
    let t = Some(str_of(job, "text")).filter(|t| !t.is_empty()).unwrap_or(str_of(job, "what"));
    match job["pct"].as_u64() {
        Some(n) => format!("{}, {} %", t, n),
        None => t.to_string(),
    }
}

#[cfg(test)]
mod tests {
    /// what runs by itself is stopped before the kit is fetched, and that can take a minute
    #[test]
    fn the_window_does_not_wait_for_the_kit() {
        let mut t = super::super::boxtest::start();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        t.app.kit_op(move |_| wait.recv().map_err(|e| e.to_string()).and(Err("the disk is full".into())));
        // (here while it is still at it; a second press asks for nothing)
        assert!(t.app.kit.going);
        t.app.kit_op(|_| panic!("asked for twice"));
        go.send(()).unwrap();
        t.wait("it says why", |a| !a.kit.going);
        assert!(t.app.toast.as_ref().is_some_and(|x| x.0 == "the disk is full"));
    }
}
