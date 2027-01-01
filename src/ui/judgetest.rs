// UI test: judging every piece of code (judged.rs): the switch on the Merge queue tab, the one at the role that judges, what stands
// there in a team without a judge, and a task that was signed off although nobody had judged it
use super::*;
use crate::ui::projui::Tab;
use crate::util::now_ms;
pub(super) const JUDGE_STAGE: u32 = 2000;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

impl App {
    pub(super) fn ut_judge(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == JUDGE_STAGE.to_string());
        let end = if only { END_STAGE } else { testedtest::TESTED_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 13.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-judge-{}.png", stage));
                    }
                    if el > 15.0 {
                        let more = format!("timed out at stage {}: cur {:?} alert {:?} words {:?}", stage, self.cur, self.alert, cleantest::words(ctx).iter().take(80).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(JUDGE_STAGE + 24);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let pid = PID.lock().unwrap().clone();
        let words = || cleantest::words(ctx).join("\n");
        let model = json!({"provider": "local", "id": "fake-endpoint"});
        let coder = json!({"name": "coder", "model": model, "maxCopies": 1, "permission": "write", "job": "writes code"});
        match stage - JUDGE_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let dir = self.be.cfg.workspace.join("Judged");
                let _ = std::fs::create_dir_all(&dir);
                let p = self.be.project_create("Judged", &dir.to_string_lossy(), &model, None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                let r = self.be.project_set_roster(&p, &[coder, json!({"name": "judge", "model": model, "maxCopies": 1, "permission": "read", "job": "judges the code"})]);
                self.ut_check("UI: judging: (setup) a team with a judge", r.is_ok(), format!("{:?}", r.err()));
                *PID.lock().unwrap() = p.clone();
                self.select(&p);
                self.pj.tab = Tab::Settings;
                next
            }
            1 => {
                wait!(ut_still("queue:judging") && el > 0.4, "UI: judging: the project's Settings have the switch");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: judging: it says what it does, it is on, and the page is whole", w.contains("Judge every piece of code") && self.proj(&pid).is_some_and(crate::judged::on) && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("judge-queue.png");
                self.ut_click("queue:judging", PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.proj(&pid).is_some_and(|p| p["judging"] == json!("off")) && !self.pj.busy.contains(&pid) && ut_still("queue:judging"), "UI: judging: a press switches it off for this project");
                self.ut_click("queue:judging", PointerButton::Primary);
                next
            }
            3 => {
                wait!(self.proj(&pid).is_some_and(|p| p["judging"] == json!("each")) && !self.pj.busy.contains(&pid), "UI: judging: another press switches it on again");
                self.pj.tab = Tab::Team;
                next
            }
            4 => {
                wait!(ut_still("role:1:tries") && el > 0.4, "UI: judging: the role that judges has a switch for running tests");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: judging: only that role has it, and the page is whole", probe_rect("role:0:tries").is_none() && words().contains("Runs tests") && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("judge-role.png");
                self.ut_click("role:1:tries", PointerButton::Primary);
                next
            }
            5 => {
                wait!(ut_still("team:back"), "UI: judging: it is saved by itself, with a way back");
                next
            }
            6 => {
                wait!(self.proj(&pid).is_some_and(|p| p["roster"][1]["tries"] == json!(false)), "UI: judging: switched off, that is saved with the role");
                // a team without a judge, and a task signed off although nobody had judged it
                let r = self.be.project_set_roster(&pid, &[coder]);
                if let Some(r) = self.be.lock().projects.recs.get_mut(&pid) {
                    r["board"] = json!([{"id": "t-0a0b0c", "title": "Draw the pond", "text": "Draw the pond", "status": "done", "role": "coder", "created": now_ms(), "updated": now_ms(), "subs": [], "notes": [],
                        "unjudged": {"why": "nobody has judged its last change (sub-a0b0c0d021)", "reason": "only a colour changed", "by": "architect", "at": now_ms()}}]);
                    r["updated"] = json!(crate::util::now_ms() + 1);
                }
                self.be.emit_projects();
                self.ut_check("UI: judging: (setup) the judge leaves the team", r.is_ok(), format!("{:?}", r.err()));
                self.pj.tab = Tab::Settings;
                next
            }
            7 => {
                wait!(words().contains("Nobody judges here yet."), "UI: judging: without a judge the page says so, and how to get one");
                self.ut_check("UI: judging: and there is no switch then", probe_rect("queue:judging").is_none(), String::new());
                next
            }
            // a stronger model takes over (stepup.rs): off in a team that was put together by hand
            8 => {
                wait!(ut_still("queue:stepup") && el > 0.4, "UI: stepping up: the same tab has the switch");
                let (off, f) = (self.proj(&pid).is_some_and(|p| !crate::stepup::on(p)), cleantest::faults(ctx));
                self.ut_check("UI: stepping up: it is off here, says what it does, and the page is whole", off && words().contains("A stronger model takes over what keeps failing") && f.is_empty(), format!("{} {:?}", off, f));
                self.ut_shoot("stepup-queue.png");
                self.ut_click("queue:stepup", PointerButton::Primary);
                next
            }
            9 => {
                wait!(self.proj(&pid).is_some_and(crate::stepup::on) && !self.pj.busy.contains(&pid) && ut_still("queue:stepup"), "UI: stepping up: a press switches it on for this project");
                self.ut_click("queue:stepup", PointerButton::Primary);
                next
            }
            // another maker's model reads the plan (second.rs): with one maker the page says that nobody is asked
            10 => {
                wait!(self.proj(&pid).is_some_and(|p| !crate::stepup::on(p)) && !self.pj.busy.contains(&pid) && ut_still("queue:second"), "UI: stepping up: another press switches it off again");
                self.ut_check("UI: second opinion: it is off here, and says nothing about makers then", self.proj(&pid).is_some_and(|p| !crate::second::on(p)) && !words().contains("uses one maker only"), String::new());
                self.ut_click("queue:second", PointerButton::Primary);
                next
            }
            11 => {
                wait!(self.proj(&pid).is_some_and(crate::second::on) && !self.pj.busy.contains(&pid) && el > 0.5 && ut_still("queue:two"), "UI: second opinion: a press switches it on for this project");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: second opinion: with one maker it says that nobody is asked, and the page is whole", words().contains("This project uses one maker only, so nothing of it happens yet") && f.is_empty(), format!("{:?}", f));
                self.ut_click("queue:two", PointerButton::Primary);
                next
            }
            // ... and two makers for one piece (twomakers.rs)
            12 => {
                wait!(self.proj(&pid).is_some_and(crate::twomakers::on) && !self.pj.busy.contains(&pid) && el > 0.5 && ut_still("queue:tryout"), "UI: two makers: a press switches it on for this project");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: two makers: with one maker it says that every piece is built once, and the page is whole", words().contains("This project uses one maker only, so nothing of it happens yet.") && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("second-queue.png");
                self.ut_click("queue:tryout", PointerButton::Primary);
                next
            }
            13 => {
                // ... and the look at the result before "done" (played.rs)
                wait!(self.proj(&pid).is_some_and(crate::played::on) && !self.pj.busy.contains(&pid) && el > 0.4, "UI: tried out: a press switches it on for this project");
                let _ = self.be.project_tryout(&pid, false);
                let _ = self.be.project_two(&pid, false);
                let _ = self.be.project_second(&pid, false);
                self.pj.tab = Tab::Board;
                next
            }
            14 => {
                wait!(words().contains("signed off unjudged") && el > 0.6, "UI: judging: the board shows what was signed off without a judge");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: judging: the board is whole with it", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("judge-board.png");
                // a finished piece waits: Home has the buttons it needs
                if let Some(r) = self.be.lock().projects.recs.get_mut(&pid) {
                    r["queue"]["items"] = json!([{"id": "q-0a0b0c", "n": 1, "state": "ready", "role": "coder", "modelLabel": "Fake model", "task": "t-0a0b0c", "sub": "sub-a0b0c0d021", "queued": now_ms(), "tests": {"pass": true}}]);
                    r["updated"] = json!(crate::util::now_ms() + 1);
                }
                self.be.emit_projects();
                self.pj.tab = Tab::Home;
                next
            }
            15 => {
                wait!(ut_still("home:apply:q-0a0b0c") && ut_still("home:look:q-0a0b0c"), "UI: Home: a finished piece stands there with Look and Apply");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: Home: a finished piece stands there with its name, whether it was tested, Look and Apply", words().contains("Draw the pond") && words().contains("Its tests passed. Apply puts it into your folder.") && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("home-ready.png");
                self.ut_click("home:apply:q-0a0b0c", PointerButton::Primary);
                next
            }
            16 => {
                // (there is no such branch: what went wrong is said, and nothing was put anywhere)
                wait!(self.pj.note.get(&pid).is_some_and(|n| n.1), "UI: Home: what stands in the way of Apply is said");
                Some(JUDGE_STAGE + 24)
            }
            _ => {
                wait!(el > 0.5, "UI: judging: (setup) the end");
                let _ = self.be.project_delete(&pid);
                self.alert = None;
                self.start_page();
                Some(end)
            }
        }
    }
}
