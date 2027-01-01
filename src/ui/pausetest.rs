// UI test: pausing a project (pauseui.rs): the button with its two ways and a time, the line that says so on the project's pages and in
// its chats, the marks in the lists, and Resume; and at the end the project is deleted (gone.rs), with the question before it
use super::*;
use crate::pause;
use crate::ui::projui::Tab;
use crate::util::now_ms;
pub(super) const PAUSE_STAGE: u32 = 1950;
const HAND: &str = "sub-a0b0c0d011";
const WAITS: &str = "sub-a0b0c0d012";
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

impl App {
    fn ut_pause_state(&self, pid: &str, which: &str) -> String {
        super::super::atworkui::collect(&self.sessions, "", |p| self.paused(p)).iter().find(|a| a.page == which).map(|a| format!("{} {}", a.state, self.project_working_count(pid))).unwrap_or_default()
    }
    pub(super) fn ut_pause(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == PAUSE_STAGE.to_string());
        let end = if only { END_STAGE } else { judgetest::JUDGE_STAGE };
        let pid = PID.lock().unwrap().clone();
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 13.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-pause-{}.png", stage));
                    }
                    if el > 15.0 {
                        let more = format!("timed out at stage {}: cur {:?} alert {:?} words {:?}", stage, self.cur, self.alert, cleantest::words(ctx).iter().take(80).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        if stage >= PAUSE_STAGE + 20 {
                            let _ = self.be.project_delete(&pid);
                            self.confirm = None;
                            self.start_page();
                            return Some(end);
                        }
                        return Some(PAUSE_STAGE + 20);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let words = || cleantest::words(ctx).join("\n");
        match stage - PAUSE_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let dir = self.be.cfg.workspace.join("Rests");
                let _ = std::fs::create_dir_all(&dir);
                let p = self.be.project_create("Rests", &dir.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                let sid = self.be.project_session_new(&p).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                let one = |id: &str, role: &str, task: &str, st: &str, t: Value| json!({"id": id, "sid": null, "parent": sid, "role": role, "task": task, "status": st, "started": t, "model": {"provider": "local", "id": "fake-endpoint"}, "modelLabel": "Fake model"});
                if let Some(r) = self.be.lock().projects.recs.get_mut(&p) {
                    r["subs"] = json!([one(HAND, "coder", "Draw the garden plan", "working", json!(now_ms())), one(WAITS, "judge", "Look over the garden plan", "queued", Value::Null)]);
                    r["updated"] = json!(crate::util::now_ms() + 1);
                }
                self.be.push_sessions();
                self.be.emit_projects();
                *PID.lock().unwrap() = p.clone();
                self.select(&p);
                self.pj.tab = Tab::Home;
                next
            }
            1 => {
                wait!(self.find_sub(WAITS).is_some() && ut_still("projpause"), "UI: pause: the project's head has a Pause button");
                let n = self.project_working_count(&pid);
                self.ut_check("UI: pause: (setup) two are at work", n == 2 && !self.paused(&pid), format!("{n}"));
                self.ut_click("projpause", PointerButton::Primary);
                next
            }
            2 => {
                wait!(probe_rect("pause:step").is_some() && probe_rect("pause:now").is_some() && ut_still("pause:until"), "UI: pause: it offers both ways and a time");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: pause: the panel is whole", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("pause-panel.png");
                self.ut_click("pause:until", PointerButton::Primary);
                next
            }
            3 => {
                wait!(self.inject.is_empty() && el > 0.3, "UI: pause: (setup) the field has the focus");
                self.ut_text("every day at 9");
                next
            }
            4 => {
                wait!(self.pj.pause.until == "every day at 9", "UI: pause: a time can be written");
                self.ut_click("pause:step", PointerButton::Primary);
                next
            }
            5 => {
                wait!(self.pj.pause.wrong.is_some(), "UI: pause: a time that comes again and again is not taken");
                let said = self.pj.pause.wrong.clone().unwrap_or_default();
                self.ut_check("UI: pause: and it says what to write instead, in the panel", !self.paused(&pid) && said.contains("Write one time") && self.pj.pause.open.is_some(), said);
                self.pj.pause.until = "tomorrow at 9".into();
                next
            }
            6 => {
                wait!(ut_still("pause:step") && el > 0.3, "UI: pause: (setup) the panel again");
                self.ut_click("pause:step", PointerButton::Primary);
                next
            }
            7 => {
                wait!(self.paused(&pid) && probe_rect("pausestrip").is_some() && ut_still("pause:resume"), "UI: pause: a press pauses it, and a line on the page says so");
                let w = words();
                self.ut_check("UI: pause: who has not begun is shown as paused", w.lines().filter(|x| *x == "paused").count() >= 4 && !w.lines().any(|x| x == "queued"), w.chars().take(900).collect());
                self.ut_check("UI: pause: the line says since when, until when, and that one still finishes", w.contains("Paused since") && w.contains("It goes on tomorrow at") && w.contains("One model finishes its step."), w.chars().take(900).collect());
                self.ut_check("UI: pause: the button and its panel are gone", probe_rect("projpause").is_none() && self.pj.pause.open.is_none(), String::new());
                let at_once = self.proj(&pid).map(|p| p["paused"]["now"].clone());
                self.ut_check("UI: pause: nobody was stopped", at_once == Some(json!(false)), format!("{:?}", at_once));
                let (a, b) = (self.ut_pause_state(&pid, HAND), self.ut_pause_state(&pid, WAITS));
                self.ut_check("UI: pause: the list of what is at work knows who waits for the project", a == "working 1" && b == "paused 1", format!("{a}, {b}"));
                let f = cleantest::faults(ctx);
                self.ut_check("UI: pause: the page is whole with the line", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("pause-page.png");
                next
            }
            8 => {
                wait!(el > 0.4, "UI: pause: (setup) the picture");
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 560.0)));
                next
            }
            9 => {
                wait!(el > 0.6 && ctx.content_rect().width() < 700.0 && probe_rect("pause:resume").is_some() && ut_still("pause:stopnow"), "UI: pause: in a small window both buttons are there");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: pause: and it is whole there", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("pause-small.png");
                next
            }
            10 => {
                wait!(el > 0.4, "UI: pause: (setup) the second picture");
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                self.select(WAITS);
                next
            }
            11 => {
                wait!(self.cur.as_deref() == Some(WAITS) && ut_still("pausestrip"), "UI: pause: the chat of a worker says it too");
                let sid = self.sessions.iter().find(|r| r["project"] == json!(pid)).map(|r| str_of(r, "id").to_string()).unwrap_or_default();
                self.select(&sid);
                next
            }
            12 => {
                wait!(self.cur.is_some() && self.cur_sub().is_none() && probe_rect("pausestrip").is_some() && ut_still("pause:stopnow"), "UI: pause: and so does the architect's");
                self.ut_shoot("pause-chat.png");
                next
            }
            13 => {
                wait!(el > 0.4, "UI: pause: (setup) the third picture");
                self.ut_click("pause:stopnow", PointerButton::Primary);
                next
            }
            14 => {
                wait!(self.proj(&pid).is_some_and(|p| p["paused"]["now"] == json!(true) && p["paused"]["until"].is_u64()), "UI: pause: \"Stop now\" does not wait for the step, and keeps the time");
                // (the one at work rests too)
                if let Some(s) = self.be.lock().projects.recs.get_mut(&pid).and_then(|r| r["subs"].as_array_mut()).and_then(|l| l.iter_mut().find(|s| s["id"] == json!(HAND))) {
                    (s["status"], s["started"]) = (json!("queued"), Value::Null);
                }
                self.be.push_sessions();
                self.be.emit_projects();
                next
            }
            15 => {
                wait!(probe_rect("pause:stopnow").is_none() && ut_still("pause:resume"), "UI: pause: after it only Resume is left");
                let row = || self.sessions.iter().find(|r| r["project"] == json!(pid)).cloned().unwrap_or_default();
                wait!(str_of(&row(), "paused").starts_with("Paused, goes on tomorrow") && el > 0.5, "UI: pause: the chat's own line knows that all of it rests");
                let w = words();
                self.ut_check("UI: pause: in the list of chats it says paused, and nobody is at work", w.lines().any(|x| x == "paused") && !w.lines().any(|x| x == "at work" || x == "1 working" || x == "1 model at work") && !w.contains("still to stop"), w.chars().take(900).collect());
                self.ut_shoot("pause-held.png");
                self.ut_click("pause:resume", PointerButton::Primary);
                next
            }
            16 => {
                wait!(!self.paused(&pid) && probe_rect("pausestrip").is_none(), "UI: pause: Resume lets it go on, and the line is gone");
                let b = self.ut_pause_state(&pid, WAITS);
                self.ut_check("UI: pause: who waited is in the queue again", b == "queued 2", b);
                self.select(&pid);
                self.pj.tab = Tab::Home;
                next
            }
            17 => {
                wait!(ut_still("projpause"), "UI: pause: the button is back");
                self.ut_click("projpause", PointerButton::Primary);
                next
            }
            18 => {
                wait!(ut_still("pause:now") && el > 0.3, "UI: pause: (setup) the panel once more");
                self.ut_check("UI: pause: the time from before is not in it", self.pj.pause.until.is_empty(), self.pj.pause.until.clone());
                self.ut_click("pause:now", PointerButton::Primary);
                next
            }
            19 => {
                wait!(self.proj(&pid).is_some_and(|p| pause::is(p) && p["paused"]["now"] == json!(true) && p["paused"]["until"].is_null()), "UI: pause: \"Right away\" stops them where they are");
                self.pause_end(&pid);
                next
            }
            20 => {
                wait!(el > 0.5, "UI: pause: (setup) the end");
                if let Some(r) = self.be.lock().projects.recs.get_mut(&pid) {
                    r["subs"] = json!([]);
                    r["updated"] = json!(crate::util::now_ms() + 1);
                }
                self.alert = None;
                self.select(&pid);
                self.pj.tab = Tab::Home;
                next
            }
            21 => {
                wait!(el > 0.3 && ut_still("projdelete"), "UI: delete a project: the button is at the head of its page");
                self.ut_click("projdelete", PointerButton::Primary);
                next
            }
            22 => {
                wait!(ut_still("confirm:yes") && words().contains("What stays: the folder"), "UI: delete a project: it asks first, and says what stays");
                let w = words();
                let f = cleantest::faults(ctx);
                self.ut_check("UI: delete a project: the question names it, and is drawn cleanly", w.contains("Delete the project \"") && w.contains("It cannot be brought back.") && f.is_empty(), format!("{:?} {}", f, w));
                self.ut_shoot("project-delete.png");
                next
            }
            23 => {
                wait!(el > 0.3, "UI: delete a project: (setup) the picture");
                self.ut_key(egui::Key::Escape, egui::Modifiers::NONE);
                next
            }
            24 => {
                wait!(self.confirm.is_none() && el > 0.3, "UI: delete a project: Escape closes the question");
                self.ut_check("UI: delete a project: and nothing went", self.be.lock().projects.recs.contains_key(&pid) && self.cur.as_deref() == Some(pid.as_str()), format!("{:?}", self.cur));
                self.ut_click(&format!("proj:{}", pid), PointerButton::Secondary);
                next
            }
            25 => {
                wait!(el > 0.3 && ut_still("menu:delete"), "UI: delete a project: it is in the menu of its row, too");
                self.ut_click("menu:delete", PointerButton::Primary);
                next
            }
            26 => {
                wait!(ut_still("confirm:yes"), "UI: delete a project: from there it asks as well");
                self.ut_click("confirm:yes", PointerButton::Primary);
                next
            }
            _ => {
                wait!(self.proj(&pid).is_none() && self.toast_good.contains("is deleted") && self.cur.is_none(), "UI: delete a project: it is gone, the start page is there, and a line says so");
                self.ut_check("UI: delete a project: its row went too", probe_rect(&format!("proj:{}", pid)).is_none() && !self.be.lock().projects.recs.contains_key(&pid), "still there".into());
                Some(end)
            }
        }
    }
}
