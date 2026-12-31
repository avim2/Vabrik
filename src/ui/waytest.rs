// UI test: back and forward (wayui.rs), first of all the way the owner named: a project, its Timeline, the chat of one of its models, and
// back to the Timeline with one press
use super::*;
use crate::ui::projui::Tab;
use crate::util::now_ms;
pub(super) const WAY_STAGE: u32 = 1930;
const SUB: &str = "sub-a0b0c0d001";
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

impl App {
    pub(super) fn ut_way(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == WAY_STAGE.to_string());
        let end = if only { END_STAGE } else { pausetest::PAUSE_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 13.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-way-{}.png", stage));
                    }
                    if el > 15.0 {
                        let more = format!("timed out at stage {}: cur {:?} tab {:?} alert {:?} words {:?}", stage, self.cur, self.pj.tab, self.alert, cleantest::words(ctx).iter().take(60).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(WAY_STAGE + 19);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let pid = PID.lock().unwrap().clone();
        let at = |a: &App, t: Tab| a.cur.as_deref() == Some(pid.as_str()) && a.pj.tab == t;
        match stage - WAY_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let dir = self.be.cfg.workspace.join("Way back");
                let _ = std::fs::create_dir_all(&dir);
                let p = self.be.project_create("Way back", &dir.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                let one = json!({"id": SUB, "role": "coder", "task": "Draw the garden plan", "status": "done", "model": {"provider": "local", "id": "fake-endpoint"}, "modelLabel": "Fake model", "started": now_ms(), "ended": now_ms(), "report": "Drawn."});
                if let Some(r) = self.be.lock().projects.recs.get_mut(&p) {
                    r["subs"] = json!([one]);
                    r["updated"] = json!(crate::util::now_ms() + 1);
                }
                self.be.emit_projects();
                *PID.lock().unwrap() = p;
                self.start_page();
                next
            }
            1 => {
                wait!(self.find_sub(SUB).is_some(), "UI: back: (setup) a project with a worker");
                self.way = Default::default();
                next
            }
            2 => {
                wait!(ut_still("way:back") && probe_rect("way:ahead").is_none(), "UI: back: the arrow stands in the bar, and forward is not there before one went back");
                self.ut_click("way:back", PointerButton::Primary);
                next
            }
            3 => {
                wait!(self.inject.is_empty() && el > 0.4, "UI: back: (setup) the click is through");
                self.ut_check("UI: back: with nothing to go back to, a press does nothing", self.cur.is_none(), format!("{:?}", self.cur));
                self.select(&pid);
                self.pj.tab = Tab::Home;
                // (a group opens the page it showed last. The tests before this one were at the Timeline: the way here goes over the Board)
                self.pj.group_last.clear();
                next
            }
            4 => {
                // (over the group's first page, the Board, to the Timeline, like by hand)
                if self.inject.is_empty() && el > 0.3 && !at(self, Tab::Timeline) {
                    self.ut_click("tab:timeline", PointerButton::Primary);
                }
                wait!(at(self, Tab::Timeline), "UI: back: (setup) the project's Timeline");
                next
            }
            5 => {
                wait!(el > 0.2, "UI: back: (setup) the Timeline is drawn");
                self.select(SUB);
                next
            }
            6 => {
                wait!(self.cur.as_deref() == Some(SUB) && ut_still("way:back"), "UI: back: (setup) the worker's chat");
                let t = self.way_tip(true);
                self.ut_check("UI: back: the arrow says where it leads", t.as_deref() == Some("Back to Timeline of Way back (Alt+Left)"), format!("{:?}", t));
                self.ut_click("way:back", PointerButton::Primary);
                next
            }
            7 => {
                wait!(at(self, Tab::Timeline), "UI: back: from a worker's chat one press leads back to the project's Timeline");
                next
            }
            8 => {
                wait!(ut_still("way:ahead"), "UI: back: after it there is a way forward");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: back: the bar is whole with both arrows", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("way-back.png");
                self.ut_click("way:ahead", PointerButton::Primary);
                next
            }
            9 => {
                wait!(self.cur.as_deref() == Some(SUB) && probe_rect("way:ahead").is_none(), "UI: back: forward leads to the chat again, and ends there");
                self.ut_key(Key::ArrowLeft, Modifiers::ALT);
                next
            }
            10 => {
                wait!(at(self, Tab::Timeline), "UI: back: Alt+Left does the same");
                let p = ctx.content_rect().center();
                self.ut_press("page", p, PointerButton::Extra1);
                next
            }
            11 => {
                wait!(at(self, Tab::Board), "UI: back: and so does the button at the side of a mouse, one place further");
                self.notes_open(0);
                next
            }
            12 => {
                wait!(self.pj.upd.open && self.notes.open && ut_still("way:back"), "UI: back: (setup) a page of its own");
                self.ut_click("way:back", PointerButton::Primary);
                next
            }
            13 => {
                wait!(at(self, Tab::Board) && !self.pj.upd.open, "UI: back: from a page like Notes it leads to what was open under it");
                self.ut_click("way:ahead", PointerButton::Primary);
                next
            }
            14 => {
                wait!(self.pj.upd.open && self.notes.open, "UI: back: and forward opens that page again");
                // the worker is gone: back passes it by
                self.select(SUB);
                next
            }
            15 => {
                wait!(self.cur.as_deref() == Some(SUB) && el > 0.2, "UI: back: (setup) the worker's chat again");
                self.start_page();
                if let Some(r) = self.be.lock().projects.recs.get_mut(&pid) {
                    r["subs"] = json!([]);
                    r["updated"] = json!(crate::util::now_ms() + 1);
                }
                self.be.emit_projects();
                next
            }
            16 => {
                wait!(self.find_sub(SUB).is_none() && self.cur.is_none() && el > 0.3 && ut_still("way:back"), "UI: back: (setup) the worker is gone");
                self.ut_click("way:back", PointerButton::Primary);
                next
            }
            17 => {
                wait!(self.pj.upd.open && self.notes.open, "UI: back: a place that is gone meanwhile is passed by");
                Some(WAY_STAGE + 19)
            }
            18 => Some(WAY_STAGE + 19),
            _ => {
                let _ = self.be.project_delete(&pid);
                self.alert = None;
                self.start_page();
                Some(end)
            }
        }
    }
}
