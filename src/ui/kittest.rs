// UI test: the game kit for Godot (kitui.rs) with the stand-in updater: the one line that suggests it, "Not now", the download with Stop,
// Microsoft's part, the switch among the project's settings, the line in a chat, and the part on the Updates page with "Delete"
use super::*;
use crate::gamekit;
use crate::ui::projui::Tab;
use std::path::PathBuf;
pub(super) const KIT_STAGE: u32 = 2050;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PIDS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);

impl App {
    pub(super) fn ut_kit(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == KIT_STAGE.to_string());
        let end = if only { END_STAGE } else { checkintest::TRY_STAGE };
        // (offered on Windows alone)
        if !cfg!(windows) {
            return Some(end);
        }
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 17.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-kit-{}.png", stage));
                    }
                    if el > 20.0 {
                        let more = format!("timed out at stage {}: cur {:?} alert {:?} job {:?} words {:?}", stage, self.cur, self.alert, self.pj.upd.job, cleantest::words(ctx).iter().take(90).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(KIT_STAGE + 19);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let pid = |i: usize| PIDS.lock().unwrap().get(i).cloned().unwrap_or_default();
        let words = || cleantest::words(ctx).join("\n");
        let kit: PathBuf = gamekit::home(&self.be.cfg);
        let dir = |n: &str| self.be.cfg.workspace.join(n);
        match stage - KIT_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let tool = std::env::current_exe().ok().and_then(|e| e.ancestors().map(|d| d.join("test").join("fake-updates.py")).find(|p| p.is_file())).unwrap_or_default();
                unsafe { std::env::set_var("QD_UPDATES_PY", tool) };
                let model = json!({"provider": "local", "id": "fake-endpoint"});
                let mut l = vec![];
                for n in ["Comets", "Asteroids"] {
                    let _ = std::fs::create_dir_all(dir(n));
                    let _ = std::fs::write(dir(n).join("project.godot"), "");
                    l.push(self.be.project_create(n, &dir(n).to_string_lossy(), &model, None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default());
                }
                self.ut_check("UI: game kit: (setup) two projects with Godot, and a kit folder of the test's own", l.iter().all(|p| !p.is_empty()) && !kit.exists() && !kit.starts_with(self.be.cfg.llm_root.join("runtime")), format!("{:?}", kit));
                *PIDS.lock().unwrap() = l;
                self.nocode = false;
                self.select(&pid(0));
                self.pj.tab = Tab::Home;
                next
            }
            1 => {
                wait!(ut_still("kit:no") && el > 0.6, "UI: game kit: a project that uses Godot suggests it in one line");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: game kit: the line says what it brings, its size and what else it needs, and the page is whole", w.contains("570 MB to download, 700 MB on the drive") && w.contains("Microsoft's C++ build tools") && w.contains("Blood") && f.is_empty() && !kit.exists(), format!("{:?} {}", f, w.chars().take(600).collect::<String>()));
                self.ut_shoot("kit-line.png");
                self.ut_click("kit:no", PointerButton::Primary);
                next
            }
            2 => {
                wait!(probe_rect("kit:strip").is_none() && gamekit::said(&self.be.cfg, &dir("Comets")) == Some(false), "UI: game kit: \"Not now\" takes the line away");
                self.pj.tab = Tab::Team;
                self.scroll_probe = Some("tests:section".into());
                next
            }
            3 => {
                wait!(ut_still("kit:get") && el > 0.6, "UI: game kit: it stands among the project's settings all the same");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: game kit: the settings are whole with it", f.is_empty() && probe_rect("kit:strip").is_none(), format!("{:?}", f));
                self.ut_shoot("kit-setting.png");
                self.ut_click("kit:get", PointerButton::Primary);
                next
            }
            4 => {
                wait!(words().contains("Downloading Godot 4.8: 26 of 70 MB, 37 %") && ut_still("kit:yes"), "UI: game kit: the download shows how far it is");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: game kit: meanwhile its line has one button, Stop", f.is_empty() && probe_rect("kit:no").is_none() && words().contains("on its way"), format!("{:?}", f));
                self.ut_shoot("kit-comes.png");
                self.ut_click("kit:yes", PointerButton::Primary);
                next
            }
            5 => {
                wait!(words().contains("not all here yet") && words().contains("Go on") && ut_still("kit:yes") && !self.pj.upd.job.is_object(), "UI: game kit: stopped, it can go on");
                self.ut_click("kit:yes", PointerButton::Primary);
                next
            }
            6 => {
                wait!(gamekit::here(&self.be.cfg) && words().contains("still needs Microsoft's C++ build tools") && ut_still("kit:yes") && !self.pj.upd.job.is_object(), "UI: game kit: it is here, and what only the owner can get is named");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: game kit: that line is whole", f.is_empty() && self.kit.opened.is_empty(), format!("{:?}", f));
                self.ut_shoot("kit-tools.png");
                self.ut_click("kit:yes", PointerButton::Primary);
                next
            }
            7 => {
                wait!(!self.kit.opened.is_empty(), "UI: game kit: \"Get them\" opens Microsoft's setup");
                self.ut_check("UI: game kit: it is Vabrik's own file and nothing else that is opened", self.kit.opened == self.be.cfg.llm_root.join("cpp-tools.cmd").to_string_lossy(), self.kit.opened.clone());
                let _ = std::fs::write(kit.with_file_name(format!("{}.tools", kit.file_name().unwrap_or_default().to_string_lossy())), "");
                // (it looks again now and then: not twenty seconds in a test)
                self.kit_soon();
                next
            }
            8 => {
                wait!(probe_rect("kit:strip").is_none() && ut_still("kit:switch"), "UI: game kit: once that is there nothing is left to say");
                self.ut_check("UI: game kit: models of this project are told of it", gamekit::told(&self.be.cfg, &dir("Comets"), true).contains("bgd"), String::new());
                self.ut_click("kit:switch", PointerButton::Primary);
                next
            }
            9 => {
                wait!(gamekit::said(&self.be.cfg, &dir("Comets")) == Some(false), "UI: game kit: the switch takes it off for this project");
                self.nocode = true;
                self.select(&pid(1));
                self.pj.tab = Tab::Home;
                next
            }
            10 => {
                wait!(ut_still("kit:yes") && words().contains("Use it") && el > 0.6, "UI: game kit: another project is asked whether to use what is here");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: game kit: for somebody who does not write code the line has everyday words", w.contains("stays smooth") && !w.contains("compiled") && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("kit-plain.png");
                next
            }
            11 => {
                // (the picture is of the frame after)
                wait!(el > 0.5, "UI: game kit: (setup) the picture");
                self.nocode = false;
                // the same line in the chat of a project
                match self.be.project_session_new(&pid(1)) {
                    Ok(s) => self.select(str_of(&s, "id")),
                    Err(e) => self.ut_check("UI: game kit: (setup) a chat", false, e),
                }
                next
            }
            12 => {
                wait!(self.cur_proj().is_none() && ut_still("kit:yes") && el > 0.8, "UI: game kit: the line stands over a chat's message box too");
                let f = cleantest::faults(ctx);
                let over = probe_rect("kit:strip").zip(probe_rect("composer")).is_some_and(|(a, b)| a.bottom() <= b.top() + 1.0);
                self.ut_check("UI: game kit: over the box, not on it", f.is_empty() && over, format!("{:?} {}", f, over));
                self.ut_shoot("kit-chat.png");
                self.ut_click("kit:yes", PointerButton::Primary);
                next
            }
            13 => {
                wait!(gamekit::on(&self.be.cfg, &dir("Asteroids")) && probe_rect("kit:strip").is_none(), "UI: game kit: \"Use it\" switches it on");
                self.updates_open();
                self.scroll_probe = Some("kit:up".into());
                next
            }
            14 => {
                wait!(ut_still("kit:up:delete") && el > 0.8, "UI: game kit: the Updates page has it under \"Extras\"");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: game kit: the Updates page is whole with it", f.is_empty() && words().contains("Extras"), format!("{:?}", f));
                self.ut_shoot("kit-updates.png");
                self.ut_click("kit:up:delete", PointerButton::Primary);
                next
            }
            15 => {
                wait!(self.kit.sure && ut_still("kit:up:keep") && words().contains("Delete it"), "UI: game kit: deleting asks once more");
                self.ut_check("UI: game kit: nothing is gone before that", kit.exists(), String::new());
                self.ut_click("kit:up:delete", PointerButton::Primary);
                next
            }
            16 => {
                wait!(!kit.exists() && ut_still("kit:up:get") && !self.pj.upd.job.is_object(), "UI: game kit: deleted, it can be fetched again");
                Some(KIT_STAGE + 19)
            }
            _ => {
                wait!(el > 0.5, "UI: game kit: (setup) the end");
                for p in PIDS.lock().unwrap().drain(..) {
                    let _ = self.be.project_delete(&p);
                }
                unsafe { std::env::remove_var("QD_UPDATES_PY") };
                self.pj.upd.open = false;
                (self.alert, self.nocode) = (None, false);
                self.start_page();
                Some(end)
            }
        }
    }
}
