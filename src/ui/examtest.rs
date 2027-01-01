// UI test: the exams on the Updates page (examui.rs): starting one asks once more where it uses a plan, how far it is, and what came out
use super::*;
pub(super) const EXAM_STAGE: u32 = 2150;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
const KEY: &str = "claude/claude-sonnet-5-6";

impl App {
    pub(super) fn ut_exam(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == EXAM_STAGE.to_string());
        let end = if only { END_STAGE } else { cleantest::CLEAN_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 28.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-exam-{}.png", stage));
                    }
                    if el > 30.0 {
                        let more = format!("timed out at stage {}: exam {} msg {:?} alert {:?}", stage, self.pj.upd.exam.to_string().chars().take(900).collect::<String>(), self.pj.upd.msg, self.alert);
                        self.ut_check($name, false, more);
                        return Some(EXAM_STAGE + 19);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let words = || cleantest::words(ctx).join("\n");
        let go = format!("exam:go:{}", KEY);
        let jobs = self.be.cfg.state_dir.join("exam-jobs");
        match stage - EXAM_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let _ = std::fs::create_dir_all(&self.be.cfg.claude_config).and_then(|_| std::fs::write(self.be.cfg.claude_config.join("fake-signed-in"), "ui test"));
                self.be.claude_check();
                for (n, title, check) in [("1", "a pond", ""), ("2", "a long log", "console.log('no'); process.exit(1);")] {
                    let d = jobs.join(n);
                    let _ = std::fs::create_dir_all(d.join("start"));
                    let _ = std::fs::write(d.join("start").join("note.txt"), "reeds\n");
                    let _ = std::fs::write(d.join("TASK.md"), format!("kind: code\ntitle: {}\n\nWrite it.\n@sleep 1500\n@write pond.txt frogs\n", title));
                    let _ = std::fs::write(d.join("check.mjs"), check);
                }
                self.pages_away();
                self.pj.upd.exam_all = true;
                self.set_open("models");
                next
            }
            1 => {
                wait!(ut_still(&go) && el > 0.6, "UI: exam: every model that can have one stands on the Updates page");
                self.ut_check("UI: exam: it says that there was none yet", words().contains("No exam yet."), words());
                self.ut_click(&go, PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.pj.upd.exam_sure.is_some() && ut_still(&go) && el > 0.5, "UI: exam: one press asks once more");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: exam: before it starts it says that the plan is used, and nothing is cut off", w.contains("This uses your plan with its maker") && w.contains("Yes, start it") && f.is_empty() && self.be.exam_view()["run"].is_null(), format!("{:?} {}", f, w));
                self.ut_shoot("exam-sure.png");
                self.ut_click(&go, PointerButton::Primary);
                next
            }
            3 => {
                wait!(self.pj.upd.exam["run"].is_object() && ut_still("exam:stop"), "UI: exam: while it runs, how far it is stands there with Stop");
                self.ut_check("UI: exam: the words for it", words().contains("jobs done, with little thinking") || words().contains("once more with much thinking"), words());
                self.ut_shoot("exam-runs.png");
                next
            }
            4 => {
                wait!(self.pj.upd.exam["run"].is_null() && self.pj.upd.exam["list"][0]["line"].is_string() && ut_still(&go), "UI: exam: it comes to its end by itself");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: exam: what came out stands with the model, first in the list", str_of(&self.pj.upd.exam["list"][0], "key") == KEY && w.contains("1 of 2 right with little thinking (low), no more of them with much (high). Not right: a long log.") && f.is_empty(), format!("{:?} {}", f, w));
                self.ut_shoot("exam-done.png");
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 420.0)));
                next
            }
            5 => {
                wait!(ut_still(&go) && el > 1.2, "UI: exam: it stands in a small window too");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: exam: nothing is cut off there", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("exam-small.png");
                Some(EXAM_STAGE + 19)
            }
            _ => {
                wait!(el > 0.5, "UI: exam: (setup) the end");
                let _ = std::fs::remove_dir_all(&jobs);
                let _ = std::fs::remove_file(self.be.cfg.state_dir.join("exam.json"));
                let _ = std::fs::remove_file(self.be.cfg.claude_config.join("fake-signed-in"));
                self.be.claude_check();
                (self.pj.upd.exam_all, self.pj.upd.open, self.pj.upd.exam) = (false, false, Value::Null);
                self.start_page();
                self.cat_load();
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                Some(end)
            }
        }
    }
}
