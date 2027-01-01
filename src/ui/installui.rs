// The setup program's window (install.rs): where, how far, done. Same look as Vabrik itself.
use super::look::{Look, LookUi, window_icon};
use super::theme::*;
use crate::install::{self, Payload, Progress, gb};
use eframe::egui::{self, RichText};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

struct Inst {
    pay: Result<Payload, String>,
    dir: String,
    /// (the name on the button, the folder above, the room there)
    places: Vec<(String, PathBuf, u64)>,
    shortcut: bool,
    /// what is switched on of install::PARTS
    wants: Vec<String>,
    pr: Option<Arc<Mutex<Progress>>>,
    msg: Option<String>,
    look: LookUi,
    /// Windows' own window for a folder is open; what was picked there
    pick: Option<Arc<Mutex<Option<Option<PathBuf>>>>>,
    /// the last answer about the folder, and what it was asked about
    seen: (String, f64, Result<bool, String>),
    /// the version there, when this file holds an older one
    older: Option<String>,
    shots: Option<(PathBuf, u32, usize)>,
    /// started by Vabrik itself: it goes ahead, and closes when Vabrik is open again
    alone: bool,
}

pub fn run(pay: Result<Payload, String>, dir: Option<String>, shortcut: bool, wants: Vec<String>, shots: Option<PathBuf>) -> i32 {
    open(pay, dir, shortcut, wants, shots, None)
}
/// Vabrik renews itself (renew.rs). The work does not hang on this window: where none can be shown, or it breaks off, it goes on to its end
pub fn renew(pay: Result<Payload, String>, dir: String, wait: u64) -> i32 {
    let Ok(p) = pay.clone() else { return open(pay, Some(dir), false, vec![], None, None) };
    let pr = Arc::new(Mutex::new(Progress::default()));
    let work = install::start_by_itself(p, PathBuf::from(dir.trim()), wait, pr.clone());
    let shown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| open(pay, Some(dir), false, vec![], None, Some(pr)))).unwrap_or(1);
    match work.join() {
        Ok(Ok(())) => 0,
        Ok(Err(e)) => {
            if shown != 0 {
                crate::os::ask(&e, crate::os::Asks::Warn);
            }
            1
        }
        Err(_) => 1,
    }
}
fn open(pay: Result<Payload, String>, dir: Option<String>, shortcut: bool, wants: Vec<String>, shots: Option<PathBuf>, by_itself: Option<Arc<Mutex<Progress>>>) -> i32 {
    let alone = by_itself.is_some();
    let places = install::places();
    let first = places.first().map_or_else(|| PathBuf::from(crate::os::says("C:\\", "/opt")), |d| d.1.clone());
    let look = Look::default();
    let title = if pay.as_ref().is_ok_and(|p| p.update) { "Vabrik update" } else { "Vabrik setup" };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(title).with_icon(window_icon(look.palette)).with_inner_size([620.0, 450.0]).with_resizable(false),
        ..Default::default()
    };
    let r = eframe::run_native(
        title,
        opts,
        Box::new(move |cc| {
            setup(&cc.egui_ctx);
            look.apply();
            restyle(&cc.egui_ctx, look.light);
            cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark));
            let dir = dir.unwrap_or(first.join("Vabrik").to_string_lossy().into_owned());
            Ok(Box::new(Inst { pay, dir, places, shortcut, wants, pr: by_itself, msg: None, look: LookUi::new(look), pick: None, seen: (String::new(), -9.0, Ok(false)), older: None, shots: shots.map(|d| (d, 0, 0)), alone }))
        }),
    );
    match r {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("window error: {}", e);
            1
        }
    }
}

impl Inst {
    fn go(&mut self, ctx: &egui::Context) {
        let Ok(p) = &self.pay else { return };
        let pr = Arc::new(Mutex::new(Progress::default()));
        self.pr = Some(pr.clone());
        self.msg = None;
        let c = ctx.clone();
        install::start(p.clone(), PathBuf::from(self.dir.trim()), self.shortcut, self.wants.clone(), pr, move || c.request_repaint());
    }
    /// the folder as text, and beside it the button that opens Windows' own window for one
    fn folder(&mut self, ui: &mut egui::Ui, small: bool) {
        if let Some(p) = self.pick.clone()
            && let Some(got) = p.lock().unwrap().take()
        {
            self.pick = None;
            if let Some(d) = got {
                self.dir = install::placed(&d, small).to_string_lossy().into_owned();
            }
        }
        let idle = self.pick.is_none();
        ui.horizontal(|ui| {
            ui.add_enabled_ui(idle, |ui| {
                // (a long path leaves the button its place)
                ui.set_max_width(ui.available_width() - 130.0);
                ui.add(fit_field(ui, &mut self.dir, "D:\\Programs\\Vabrik with its models and records", ""));
            });
            if crate::media::can_pick().is_ok() && button(ui, idle, "Choose folder").clicked() {
                let (to, c, from) = (Arc::new(Mutex::new(None)), ui.ctx().clone(), PathBuf::from(self.dir.trim()));
                self.pick = Some(to.clone());
                let owner = super::outside::front_window() as isize;
                std::thread::spawn(move || {
                    let got = crate::media::pick_folder(owner, "Where Vabrik goes", &from);
                    *to.lock().unwrap() = Some(got);
                    c.request_repaint();
                });
            }
        });
    }
    fn head(&mut self, ui: &mut egui::Ui, title: &str, sub: &str) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
            self.look.logo(ui, r.center(), 40.0);
            ui.add_space(TIGHT);
            ui.vertical(|ui| {
                ui.label(RichText::new(title).font(display(21.0)).color(TEXT()));
                muted(ui, sub, 13.0);
            });
        });
        ui.add_space(WIDE);
    }
    fn page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let (need, small) = match &self.pay {
            Ok(p) => (p.unpacked, p.update),
            Err(e) => {
                let e = e.clone();
                self.head(ui, "Vabrik", "This setup cannot run");
                notice(ui, "error", None, &e, &[]);
                return;
            }
        };
        let (part, done, what, swap) = self.pr.as_ref().map(|p| p.lock().unwrap()).map(|p| (Some(p.part), p.done.clone(), p.what, p.swap)).unwrap_or((None, None, "", false));
        match (part, done) {
            (Some(_), Some(Ok(_))) if self.alone => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            (_, Some(Err(e))) if self.alone => {
                (self.msg, self.pr) = (Some(e), None);
            }
            (None, None) if self.alone => self.head(ui, "Vabrik was not updated", "Your chats, models and settings are as they were."),
            (Some(_), Some(Ok(note))) => {
                if small {
                    self.head(ui, "Vabrik is up to date", "Chats, models and settings are as they were.");
                } else {
                    self.head(ui, "Vabrik is installed", if self.wants.is_empty() { "It opens on a page that finds an engine and models for this PC." } else { "Open it, and it fetches what you switched on. You can use it meanwhile." });
                }
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(self.dir.trim()).font(sans(14.0)).color(TEXT()));
                    if !small {
                        let gone = if cfg!(windows) {
                            "use Windows' own list of installed apps.".to_string()
                        } else if self.shortcut {
                            "right-click it in the menu of programs and choose \"Remove Vabrik\".".to_string()
                        } else {
                            format!("type this in a terminal: \"{}/desk/vabrik\" --remove", self.dir.trim())
                        };
                        muted(ui, format!("Everything is in this folder, models too. To remove Vabrik later, {}", gone), 12.5);
                    }
                    if let Some(n) = &note {
                        ui.label(RichText::new(n).font(sans(12.5)).color(WARN()));
                    }
                });
                ui.add_space(WIDE);
                ui.horizontal(|ui| {
                    if primary(ui, true, "Open it").clicked() {
                        match install::begin(std::path::Path::new(self.dir.trim())) {
                            Ok(_) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                            Err(e) => self.msg = Some(e),
                        }
                    }
                    if button(ui, true, "Close").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            }
            (Some(p), None) => {
                if self.alone {
                    self.head(ui, "Updating Vabrik", "It opens again by itself");
                } else if small {
                    self.head(ui, "Updating Vabrik", "Less than a minute");
                } else {
                    self.head(ui, "Installing Vabrik", "A minute or two");
                }
                card().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    muted(ui, format!("{}: {}", what, self.dir.trim()), 13.0);
                    ui.add_space(TIGHT);
                    ui.horizontal(|ui| {
                        gauge(ui, ui.available_width() - 48.0, p, ACCENT());
                        muted(ui, format!("{:.0}%", p * 100.0), 12.5);
                    });
                });
                ui.add_space(WIDE);
                // the exchange of the files takes a moment and is not left half done, not by closing the window either
                if !self.alone && button(ui, !swap, "Stop").clicked() {
                    self.pr.as_ref().unwrap().lock().unwrap().stop = true;
                }
                if (swap || self.alone) && ctx.input(|i| i.viewport().close_requested()) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(120));
            }
            (_, end) => {
                if let Some(Err(e)) = end {
                    self.msg = Some(e);
                    self.pr = None;
                }
                if small {
                    self.head(ui, "Update Vabrik", "The program is renewed. Chats, models and settings stay as they are.");
                    section(ui, "Folder", "Where Vabrik is on this PC. This small file only renews one that is there.");
                } else {
                    self.head(ui, "Install Vabrik", "Local models, Claude, Gemini, Codex and Devin working on your projects together.");
                    section(ui, "Folder", "Program, models and projects' records all live here. Models are large: pick the drive with the most room.");
                }
                self.folder(ui, small);
                ui.add_space(TIGHT);
                if !small {
                    ui.horizontal_wrapped(|ui| {
                        for (name, d, f) in &self.places {
                            let on = crate::util::under(Path::new(self.dir.trim()), d);
                            if seg_btn(ui, on, &format!("{}: {} free", name.trim_end_matches(':'), gb(*f)), None).clicked() && !on {
                                self.dir = d.join("Vabrik").to_string_lossy().into_owned();
                            }
                        }
                    });
                    ui.add_space(TIGHT);
                    ui.horizontal(|ui| {
                        if switch(ui, true, self.shortcut, crate::os::says("Entry in the Start menu", "Entry in the menu of programs")).clicked() {
                            self.shortcut = !self.shortcut;
                        }
                        muted(ui, crate::os::says("Entry in the Start menu", "Entry in the menu of programs"), 13.0);
                    });
                    // (somebody who has Vabrik already finds both on its Setup page)
                    if self.seen.2 != Ok(true) {
                        for (id, name, say) in install::PARTS.into_iter().filter(|p| cfg!(windows) || p.0 != "voice") {
                            ui.horizontal(|ui| {
                                let on = self.wants.iter().any(|w| w == id);
                                if switch(ui, true, on, name).clicked() {
                                    if on { self.wants.retain(|w| w != id) } else { self.wants.push(id.into()) }
                                }
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = HAIR;
                                    ui.label(RichText::new(name).font(sans(13.0)).color(TEXT()));
                                    muted(ui, say, 12.5);
                                });
                            });
                        }
                    }
                    ui.add_space(TIGHT);
                }
                // the folder is looked at again when it changes, and every two seconds
                let now = ui.input(|i| i.time);
                if self.seen.0 != self.dir || now - self.seen.1 > 2.0 {
                    self.seen = (self.dir.clone(), now, self.pay.as_ref().map_err(|e| e.clone()).and_then(|p| install::may(p, std::path::Path::new(self.dir.trim()))));
                    self.older = self.seen.2.is_ok().then(|| install::older_than(Path::new(self.dir.trim()))).flatten();
                }
                let can = self.seen.2.clone();
                let idle = self.pick.is_none();
                let older = self.older.clone();
                ui.horizontal(|ui| {
                    if primary(ui, idle && can.is_ok(), if older.is_some() { "Go back to the older version" } else if small || can == Ok(true) { "Update" } else { "Install" }).clicked() {
                        self.go(&ctx);
                    }
                    match &can {
                        Ok(_) if older.is_some() => {}
                        Ok(_) if small => _ = muted(ui, "Takes less than a minute.", 12.5),
                        Ok(true) => _ = muted(ui, format!("Vabrik is there already: only its program files are replaced. The new ones need {} beside them for a moment.", gb(need)), 12.5),
                        Ok(false) => _ = muted(ui, format!("{} for the program. Models are chosen afterwards.", gb(need)), 12.5),
                        Err(_) => {}
                    }
                });
                // (on a line of its own, where the whole of it can be read)
                let say = older.map(|v| format!("Vabrik {} is there, and this file holds the older {}.", v, crate::renew::VERSION)).or(can.err());
                if let Some(e) = say {
                    ui.add_space(TIGHT);
                    ui.add(egui::Label::new(RichText::new(e).font(sans(12.5)).color(WARN())).wrap());
                }
            }
        }
        if let Some(m) = self.msg.clone() {
            ui.add_space(GAP);
            notice(ui, "error", None, &m, &[]);
        }
    }
    /// the window's own test: a picture of each step, then it closes
    fn shots(&mut self, ctx: &egui::Context) {
        let done = self.pr.as_ref().map(|p| p.lock().unwrap().done.clone());
        let Some((dir, frames, step)) = self.shots.as_mut() else { return };
        *frames += 1;
        ctx.request_repaint_after(std::time::Duration::from_millis(30));
        let ready = match *step {
            0 => *frames > 20,
            1 => *frames > 22,
            2 => matches!(done, Some(Some(_))) && *frames > 12,
            _ => *frames > 25,
        };
        if *step == 1 && *frames == 8 {
            self.go(ctx);
            return;
        }
        if !ready {
            return;
        }
        if *step == 3 {
            println!("{:?}", done.flatten());
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            self.shots = None;
            return;
        }
        let file = dir.join(["install.png", "install-running.png", "install-done.png"][*step]);
        ctx.request_screenshot(move |img| {
            let _ = super::save_png(&file, &img);
        });
        *step += 1;
        *frames = 0;
    }
}

impl eframe::App for Inst {
    /// also while the window is minimized or covered, when nothing is drawn: started by Vabrik itself it closes when the work is done
    fn logic(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        if self.alone && self.pr.as_ref().is_some_and(|p| matches!(p.lock().unwrap().done, Some(Ok(_)))) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if self.alone && self.pr.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(ui.max_rect(), 0.0, BG());
        egui::Frame::new().inner_margin(pad(APART, APART)).show(ui, |ui| self.page(ui));
        self.shots(&ctx);
        super::pointer::hand(&ctx);
    }
}
