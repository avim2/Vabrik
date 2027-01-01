// UI test: a project's tests that run by themselves (tested.rs): the switch, what stands under it, an own command in place of what was found;
// and the timeline, where a turn that only waited for its team is pale
use super::*;
use crate::ui::projui::Tab;
use crate::util::now_ms;
pub(super) const TESTED_STAGE: u32 = 2030;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

impl App {
    pub(super) fn ut_tested(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == TESTED_STAGE.to_string());
        let end = if only { END_STAGE } else { kittest::KIT_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 13.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-tested-{}.png", stage));
                    }
                    if el > 15.0 {
                        let more = format!("timed out at stage {}: cur {:?} alert {:?} words {:?}", stage, self.cur, self.alert, cleantest::words(ctx).iter().take(80).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(TESTED_STAGE + 19);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let pid = PID.lock().unwrap().clone();
        let words = || cleantest::words(ctx).join("\n");
        let set = |me: &App, k: &str, v: Value| {
            if let Some(r) = me.be.lock().projects.recs.get_mut(&pid) {
                r[k] = v;
                r["updated"] = json!(crate::util::now_ms() + 1);
            }
            me.be.emit_projects();
        };
        match stage - TESTED_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let model = json!({"provider": "local", "id": "fake-endpoint"});
                let dir = self.be.cfg.workspace.join("Tested");
                let _ = std::fs::create_dir_all(&dir);
                let p = self.be.project_create("Tested", &dir.to_string_lossy(), &model, None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                self.ut_check("UI: tests by themselves: (setup) a project", !p.is_empty(), String::new());
                *PID.lock().unwrap() = p.clone();
                self.select(&p);
                self.pj.tab = Tab::Settings;
                self.scroll_probe = Some("tests:section".into());
                next
            }
            1 => {
                wait!(ut_still("tests:self") && probe_rect("tests:state").is_some() && el > 0.6, "UI: tests by themselves: the project's page has the switch");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: tests by themselves: it is on, says what it does and that nothing was found yet, and the page is whole", w.contains("Test by itself") && w.contains("No tests found yet.") && self.proj(&pid).is_some_and(crate::tested::on) && f.is_empty(), format!("{:?} {}", f, w.chars().take(600).collect::<String>()));
                self.ut_shoot("tested-none.png");
                self.ut_click("tests:self", PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.proj(&pid).is_some_and(|p| p["testing"] == json!("off")) && !self.pj.busy.contains(&pid) && ut_still("tests:self"), "UI: tests by themselves: a press switches it off for this project");
                self.ut_check("UI: tests by themselves: switched off, nothing is said about what was found", probe_rect("tests:state").is_none(), String::new());
                self.ut_click("tests:self", PointerButton::Primary);
                next
            }
            3 => {
                wait!(self.proj(&pid).is_some_and(crate::tested::on) && !self.pj.busy.contains(&pid), "UI: tests by themselves: another press switches it on again");
                set(self, "tests", json!({"cmd": "cargo test", "timeoutS": 900, "setAt": now_ms(), "by": "found", "from": "Cargo.toml", "mark": "m", "setup": []}));
                set(self, "testRuns", json!([{"id": "r-1", "at": now_ms(), "cmd": "cargo test", "pass": true, "exit": 0, "ms": 4200, "by": "vabrik", "output": "ok"}]));
                next
            }
            4 => {
                // (first the line under the checks, then the box further down: not in sight together in a small window)
                static READ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if !READ.load(std::sync::atomic::Ordering::SeqCst) {
                    wait!(ut_still("tests:state") && words().contains("Found in the folder: cargo test. Last run: passed, 4.2 s."), "UI: tests by themselves: what was found stands there, with its last run");
                    READ.store(true, std::sync::atomic::Ordering::SeqCst);
                }
                wait!(ut_still("tests:cmd"), "UI: tests by themselves: the box for an own command");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: tests by themselves: the box for an own command is empty meanwhile", f.is_empty() && !words().contains("Your own command is used"), format!("{:?}", f));
                self.ut_shoot("tested-found.png");
                self.ut_click("tests:cmd", PointerButton::Primary);
                next
            }
            5 => {
                wait!(el > 0.4, "UI: tests by themselves: (setup) the box has the cursor");
                self.ut_text("npm test");
                next
            }
            6 => {
                wait!(ut_still("tests:save"), "UI: tests by themselves: an own command can be saved");
                self.ut_click("tests:save", PointerButton::Primary);
                next
            }
            7 => {
                wait!(self.proj(&pid).is_some_and(|p| p["tests"]["cmd"] == json!("npm test") && !crate::tested::found(p)) && ut_still("tests:state") && words().contains("Your own command is used."), "UI: tests by themselves: an own command takes the place of what was found");
                let run = "run-pale";
                let _ = self.be.tl_bulk(&pid, crate::timeline::demo_events(60, 900.0, now_ms() - 960_000, run));
                self.pj.tab = Tab::Timeline;
                next
            }
            8 => {
                wait!(probe_rect("tl:pale").is_some() && el > 1.2, "UI: timeline: a turn that waits for its team is drawn pale");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: timeline: the page is whole with it", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("tested-timeline.png");
                Some(TESTED_STAGE + 19)
            }
            _ => {
                wait!(el > 0.5, "UI: tests by themselves: (setup) the end");
                let _ = self.be.project_delete(&pid);
                self.alert = None;
                self.start_page();
                Some(end)
            }
        }
    }
}
