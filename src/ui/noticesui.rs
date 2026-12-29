// "Notices on your phone" on the My PCs page (notices.rs): what it does, what Google sees of it, the steps to set it up with a
// link for each, the two files, a test, the switch and Remove. It shows what is there, never what stands in the files. All it
// remembers between two frames lies in the window's own memory (`Ui::data`), so the page needs only the one call.
use super::theme::*;
use super::uitest::probe;
use super::App;
use crate::core::Backend;
use crate::notices::PACKAGE;
use crate::util::{ago, str_of};
use eframe::egui::{self, RichText};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::{Arc, Mutex};

const HOME: &str = "https://console.firebase.google.com/";
const APPS: &str = "https://console.firebase.google.com/project/_/settings/general";
const KEYS: &str = "https://console.firebase.google.com/project/_/settings/serviceaccounts/adminsdk";

#[derive(Default)]
struct Page {
    view: Value,
    looked: f64,
    seen: bool,
    /// the steps are open; they close by themselves when the last one is done
    steps: bool,
    done: bool,
    /// Remove was pressed once
    sure: bool,
    /// something runs: choosing a file, a test
    busy: bool,
    /// what came of the last button, and whether it went wrong
    said: Option<(String, bool)>,
}
type Mem = Arc<Mutex<Page>>;

fn mem(ui: &egui::Ui) -> Mem {
    ui.data_mut(|d| d.get_temp_mut_or_default::<Mem>(egui::Id::unique("notices-page")).clone())
}
/// a button's work, away from the window: it may take a while (a file window, Google)
fn run(ui: &egui::Ui, be: &Backend, m: &Mem, p: &mut Page, f: impl FnOnce(&Backend) -> Option<(String, bool)> + Send + 'static) {
    (p.busy, p.said) = (true, None);
    let (be, m, ctx) = (be.clone(), m.clone(), ui.ctx().clone());
    std::thread::spawn(move || {
        let said = f(&be);
        let mut p = m.lock().unwrap_or_else(|e| e.into_inner());
        (p.busy, p.seen, p.said) = (false, false, said);
        ctx.request_repaint();
    });
}
/// a file was chosen
fn take(be: &Backend, f: &Path) -> Option<(String, bool)> {
    if let Err(e) = be.notices_file(f) {
        return Some((e, true));
    }
    let v = be.notices_view();
    let left = if v["public"].is_null() { Some("google-services.json") } else if v["sender"].is_null() { Some("the key file") } else { None };
    match left {
        _ if !str_of(&v, "wrong").is_empty() => None,
        Some(l) => Some((format!("Got it. Now {}.", l), false)),
        None => Some(("Both files are here. Vabrik keeps its own copy, so you can delete them from your Downloads folder.".into(), false)),
    }
}
fn say(ui: &mut egui::Ui, t: impl Into<String>) {
    ui.add(egui::Label::new(RichText::new(t.into()).font(sans(13.0)).color(TEXT())).wrap());
}
fn link(ui: &mut egui::Ui, key: &str, t: &str, url: &str) {
    let l = tlink(ui, t);
    probe(key, &l);
    if l.on_hover_text(url).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}
/// one step: its number, green with a tick when it is done, and what is to do
fn step(ui: &mut egui::Ui, n: usize, done: bool, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(PAD);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = PAD;
        let c = if done { OK() } else { LOGO2() };
        let (r, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 12.0, alpha(c, 0.18));
        if done {
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ic::CHECK, icons(12.0), c);
        } else {
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, n.to_string(), bold(13.0), c);
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.set_width(ui.available_width());
            ui.add_space(HAIR);
            ui.label(RichText::new(title).font(bold(13.5)).color(TEXT()));
            add(ui);
        });
    });
}

impl App {
    pub(super) fn notices_section(&mut self, ui: &mut egui::Ui) {
        let m = mem(ui);
        let mut p = m.lock().unwrap_or_else(|e| e.into_inner());
        let now = ui.input(|i| i.time);
        if !p.busy && (!p.seen || now - p.looked > 2.0) {
            p.view = self.be.notices_view();
            (p.seen, p.looked) = (true, now);
        }
        let v = p.view.clone();
        let (has_app, has_key, wrong) = (v["public"].is_string(), v["sender"].is_string(), str_of(&v, "wrong").to_string());
        let on = v["on"] != json!(false);
        let (some, both) = (has_app || has_key, has_app && has_key && (v["ready"] == json!(true) || !on));
        let done = both && v["phones"].as_array().into_iter().flatten().any(|x| x["ok"] == json!(true));
        if done && !p.done {
            p.steps = false;
        }
        p.done = done;
        ui.add_space(GAP);
        section(ui, "Notifications on your phone", "Android puts an app to sleep soon after you leave it, and then nothing reaches it any more. Google's push service, called Firebase, can wake it up. It costs nothing. You make a small project of your own at Google for it; Vabrik has none, so nobody else is in between.");
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            if both {
                ui.horizontal(|ui| {
                    let s = switch(ui, !p.busy, on, "Notifications through Google");
                    probe("notices:on", &s);
                    ui.label(RichText::new("Notifications through Google").font(bold(13.5)).color(TEXT()));
                    if s.clicked() {
                        p.said = self.be.notices_on(!on).err().map(|e| (e, true));
                        p.seen = false;
                    }
                });
                ui.add_space(TIGHT);
                let phones = v["phones"].as_array().cloned().unwrap_or_default();
                if phones.is_empty() {
                    muted(ui, "No phone is connected with this PC yet.", 12.5);
                }
                for (i, x) in phones.iter().filter(|_| on).enumerate() {
                    let r = ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(str_of(x, "name")).font(sans(13.0)).color(TEXT()));
                        if x["ok"] == json!(true) {
                            muted(ui, "gets notifications", 12.5);
                        } else {
                            chip(ui, "not yet", Some(WARN()));
                            let why = Some(str_of(x, "why")).filter(|w| !w.is_empty()).unwrap_or("Open Vabrik on it once.");
                            muted(ui, why, 12.5);
                        }
                    });
                    probe(&format!("notices:phone:{}", i), &r.response);
                }
            } else {
                say(ui, "Get an answer, or a question that waits for you, on your phone even when Vabrik is closed there.");
            }
            muted(ui, "Google sees that a notification was sent, when, to which phone, the internet addresses of your PC and your phone, and that it is for Vabrik and your Google account. It cannot read what the notification says.", 12.5);
            if !wrong.is_empty() {
                ui.add_space(TIGHT);
                notice(ui, "warn", None, &wrong, &[]);
            }

            let open = p.steps || (some && !both);
            if open {
                // (two files that do not belong together are not done)
                let fits = wrong.is_empty();
                self.notices_steps(ui, &m, &mut p, (has_app, has_key), (has_app && fits, has_key && fits));
            }
            if let Some((t, bad)) = p.said.clone() {
                ui.add_space(GAP);
                let r = ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(if bad { ERR_TEXT() } else { OK() })).wrap());
                probe("notices:said", &r);
            } else if both && on && v["last"]["at"].is_u64() {
                let l = &v["last"];
                let at = ago(l["at"].as_u64().unwrap_or(0));
                ui.add_space(GAP);
                if l["ok"] == json!(true) {
                    muted(ui, format!("The last one went to {} {}.", str_of(l, "phone"), at), 12.5);
                } else {
                    let r = ui.add(egui::Label::new(RichText::new(format!("The last one did not go out ({}): {}", at, str_of(l, "text"))).font(sans(12.5)).color(ERR_TEXT())).wrap());
                    probe("notices:last", &r);
                }
            }
            ui.add_space(GAP);
            ui.horizontal(|ui| {
                if both && on {
                    let b = primary(ui, done && !p.busy, "Send a test notification");
                    probe("notices:test", &b);
                    if b.clicked() {
                        run(ui, &self.be, &m, &mut p, |be| {
                            Some(match be.notices_test() {
                                Ok(1) => ("Sent. Look at your phone.".into(), false),
                                Ok(n) => (format!("Sent to {} phones. Look at them.", n), false),
                                Err(e) => (e, true),
                            })
                        });
                    }
                }
                if !some && !p.steps {
                    let b = primary(ui, true, "Set it up");
                    probe("notices:setup", &b);
                    if b.clicked() {
                        p.steps = true;
                    }
                } else if !some || both {
                    let b = button(ui, true, if p.steps { "Hide the steps" } else { "Show the steps" });
                    probe("notices:steps", &b);
                    if b.clicked() {
                        p.steps = !p.steps;
                    }
                }
                if some {
                    let b = danger(ui, !p.busy, if p.sure { "Remove it from this PC" } else { "Remove" });
                    probe("notices:remove", &b);
                    if b.clicked() {
                        if p.sure {
                            p.said = Some(self.be.notices_remove().map(|_| ("Both files and your phone's address are deleted here. The project at Google is still there; you can delete it in its settings.".to_string(), false)).unwrap_or_else(|e| (e, true)));
                            (p.seen, p.steps) = (false, false);
                        }
                        p.sure = !p.sure;
                    }
                    if p.sure && button(ui, true, "Keep").clicked() {
                        p.sure = false;
                    }
                }
                if p.busy {
                    ui.spinner();
                }
            });
        });
        probe("notices", &r.response);
        ui.add_space(TIGHT);
    }

    fn notices_steps(&mut self, ui: &mut egui::Ui, m: &Mem, p: &mut Page, (has_app, has_key): (bool, bool), (app_done, key_done): (bool, bool)) {
        let all = p.done;
        let be = self.be.clone();
        let mut choose = |ui: &mut egui::Ui, key: &str, title: &'static str, done: bool| {
            let b = button(ui, !p.busy, if done { "Choose another file" } else { "Choose file" });
            probe(key, &b);
            if b.clicked() {
                run(ui, &be, m, p, move |be| match crate::media::can_pick() {
                    Ok(()) => crate::media::pick_one(super::outside::open_window() as isize, title).and_then(|f| take(be, &f)),
                    Err(e) => Some((e, true)),
                });
            }
        };
        step(ui, 1, has_app || has_key, "Make a project at Google", |ui| {
            say(ui, "Sign in with your Google account and make a new project. Any name will do, and it needs no Analytics. Use it for nothing else.");
            link(ui, "notices:link:1", "Open Firebase", HOME);
        });
        step(ui, 2, app_done, "Add the app and get its file", |ui| {
            say(ui, "Press the Android sign under \"Your apps\" and enter this package name:");
            ui.horizontal(|ui| {
                ui.set_min_height(ui.spacing().interact_size.y.max(28.0));
                ui.label(RichText::new(PACKAGE).font(mono(13.0)).color(TEXT()));
                let b = button(ui, true, "Copy");
                probe("notices:copy", &b);
                if b.clicked() {
                    ui.ctx().copy_text(PACKAGE.into());
                }
            });
            say(ui, "Press \"Register app\", then \"Download google-services.json\". You can skip the rest there. Then choose that file here.");
            ui.horizontal(|ui| {
                choose(ui, "notices:file:app", "Choose google-services.json", has_app);
                link(ui, "notices:link:2", "Open the project's settings", APPS);
            });
        });
        step(ui, 3, key_done, "Get the key for sending", |ui| {
            say(ui, "Press \"Generate new private key\", then \"Generate key\", and choose the file that comes down. Whoever has this file can use your project: do not give it to anyone.");
            ui.horizontal(|ui| {
                choose(ui, "notices:file:key", "Choose the key file", has_key);
                link(ui, "notices:link:3", "Open the project's keys", KEYS);
            });
        });
        step(ui, 4, all, "Open Vabrik on your phone once", |ui| {
            say(ui, "It gets its address from Google by itself. Then send a test notification from here.");
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_links_go_to_google_and_nowhere_else() {
        for u in [super::HOME, super::APPS, super::KEYS] {
            assert!(u.starts_with("https://console.firebase.google.com/"));
        }
    }
}
