// UI test: what a team made that can be tried (checkinui.rs): its card on the project's first page and under "For you", the box behind
// "Change this", the picture, and the switch among the project's settings
use super::*;
use crate::arch::ToolCtx;
use crate::checkin;
use crate::selftest::checkin_t::picture;
use crate::ui::projui::Tab;
pub(super) const TRY_STAGE: u32 = 2070;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static IDS: std::sync::Mutex<(String, String)> = std::sync::Mutex::new((String::new(), String::new()));

impl App {
    fn ut_step(&self, say: &str, next: &str) -> String {
        let (pid, sid) = IDS.lock().unwrap().clone();
        self.be.checkin_put(&ToolCtx::lead(&self.be, &pid, &sid), &json!({"milestone": say, "next": next, "pictures": ["art/meadow.png", "art/moth.png"]}))
    }
    pub(super) fn ut_checkin(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == TRY_STAGE.to_string());
        let end = if only { END_STAGE } else { autotest::TEAM_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 17.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-try-{}.png", stage));
                    }
                    if el > 20.0 {
                        let more = format!("timed out at stage {}: cur {:?} alert {:?} words {:?}", stage, self.cur, self.alert, cleantest::words(ctx).iter().take(90).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(TRY_STAGE + 19);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let pid = IDS.lock().unwrap().0.clone();
        let words = || cleantest::words(ctx).join("\n");
        let rec = self.be.lock().projects.recs.get(&pid).cloned().unwrap_or_default();
        match stage - TRY_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let dir = self.be.cfg.workspace.join("Lantern meadow");
                let ok = picture(&dir.join("art").join("meadow.png"), 640, 360) && picture(&dir.join("art").join("moth.png"), 240, 360);
                let p = self.be.project_create("Lantern meadow", &dir.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                let s = self.be.project_session_new(&p).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                *IDS.lock().unwrap() = (p.clone(), s.clone());
                // (a page that can be opened, and more steps than a card shows at once)
                let ok = ok && std::fs::write(dir.join("index.html"), "<h1>Lantern meadow</h1>").is_ok();
                let steps = ["Open index.html", "Walk to the pond", "Catch a firefly", "Look at the score", "Wait for the night", "Go back to the gate"];
                let _ = self.be.with_proj(&p, |r| {
                    r["try"] = json!(steps);
                    Ok(())
                });
                let said = self.ut_step("You can walk through the meadow with the arrow keys and catch fireflies.", "The moths that come at night.");
                self.ut_check("UI: check-in: (setup) a team has something that can be tried", ok && !s.is_empty() && said.contains("wait for no answer"), said);
                self.select(&p);
                self.pj.tab = Tab::Home;
                next
            }
            1 => {
                wait!(ut_still("checkin:good") && el > 1.0, "UI: check-in: the project's first page has a card of what can be tried");
                let (w, f) = (words(), cleantest::faults(ctx));
                let fine = ["Can be tried now", "catch fireflies", "Next: The moths that come at night."].iter().all(|x| w.contains(x)) && !w.contains("Needs you") && !w.contains("rests until");
                self.ut_check("UI: check-in: it says what can be tried and what comes next, with its pictures, and asks for nothing", fine && f.is_empty() && probe_rect("checkin:pic").is_some_and(|r| r.height() > 100.0), format!("{:?} {}", f, w.chars().take(900).collect::<String>()));
                self.ut_shoot("try-home.png");
                self.ut_click("checkin:pic", PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.large.is_some() && el > 0.6, "UI: check-in: a press on a picture shows it large");
                self.large = None;
                next
            }
            3 => {
                wait!(self.large.is_none() && ut_still("checkin:change") && el > 0.4, "UI: check-in: and back");
                self.ut_click("checkin:change", PointerButton::Primary);
                next
            }
            4 => {
                wait!(ut_still("checkin:cancel") && el > 0.4, "UI: check-in: \"Change this\" opens a box");
                self.ut_click("checkin:send", PointerButton::Primary);
                next
            }
            5 => {
                wait!(el > 0.6 && ut_still("checkin:box"), "UI: check-in: (setup) an empty press");
                self.ut_check("UI: check-in: nothing is sent before something is written", checkin::open(&rec).is_some(), String::new());
                self.ut_click("checkin:box", PointerButton::Primary);
                next
            }
            6 => {
                wait!(el > 0.4, "UI: check-in: (setup) the box");
                self.ut_text("Make the fireflies brighter.");
                next
            }
            7 => {
                wait!(self.ut_checkin_text() == "Make the fireflies brighter." && ut_still("checkin:cancel"), "UI: check-in: the words stand in the box");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: check-in: the card is whole with its box", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("try-change.png");
                self.ut_click("checkin:cancel", PointerButton::Primary);
                next
            }
            8 => {
                wait!(ut_still("checkin:good") && probe_rect("checkin:box").is_none(), "UI: check-in: \"Cancel\" closes the box");
                self.ut_check("UI: check-in: of many steps the first ones stand there", words().contains("How you see that it works") && words().contains("3 more") && !words().contains("6. Go back"), String::new());
                self.ut_click("checkin:steps", PointerButton::Primary);
                next
            }
            9 => {
                wait!(words().contains("6. Go back to the gate") && ut_still("checkin:open"), "UI: check-in: a press shows all of the steps");
                self.ut_click("checkin:open", PointerButton::Primary);
                next
            }
            10 => {
                let said = std::fs::read_to_string(crate::made::made_said(&self.be.cfg)).unwrap_or_default();
                wait!(said.trim_end().ends_with(&format!("{}index.html", std::path::MAIN_SEPARATOR)) && el > 0.4, "UI: check-in: \"Open it\" opens the page");
                self.open_inbox();
                next
            }
            11 => {
                wait!(self.desk.inbox && ut_still("checkin:good") && el > 0.8, "UI: check-in: it stands under \"For you\" too");
                let (w, f) = (words(), cleantest::faults(ctx));
                // (in the whole run other chats wait for the owner: then the page is longer than the window, and its top is out of sight)
                let (waits, others) = (self.proj(&pid).map(|p| self.needs_you_count(p)), self.waiting_count());
                self.ut_check("UI: check-in: there with its project's name, and not as something that waits", w.contains("Lantern meadow") && waits == Some(0) && (others > 0 || w.contains("Nothing waits for you") && w.contains("Can be tried now")) && self.checkins() == 1 && f.is_empty(), format!("{:?} {:?} {} {}", f, waits, others, w.chars().take(700).collect::<String>()));
                self.ut_shoot("try-foryou.png");
                self.ut_click("checkin:good", PointerButton::Primary);
                next
            }
            12 => {
                wait!(checkin::open(&rec).is_none() && probe_rect("checkin").is_none(), "UI: check-in: \"Good\" takes the card away");
                self.desk.inbox = false;
                self.select(&pid);
                self.pj.tab = Tab::Home;
                next
            }
            13 => {
                wait!(ut_still("checkin:again") && el > 0.8, "UI: check-in: after \"Good\" the project's page keeps a line that opens it");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: check-in: that line says what it is, and the page is whole with it", w.contains("catch fireflies") && !w.contains("Can be tried now") && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("try-kept.png");
                self.pj.tab = Tab::Settings;
                self.scroll_probe = Some("tests:section".into());
                next
            }
            14 => {
                wait!(ut_still("checkin:switch") && el > 0.8, "UI: check-in: the switch stands among the project's settings");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: check-in: off at first, and the settings are whole with it", !checkin::waits(&rec) && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("try-switch.png");
                self.ut_click("checkin:switch", PointerButton::Primary);
                next
            }
            15 => {
                wait!(checkin::waits(&rec), "UI: check-in: a press switches it on");
                let said = self.ut_step("The moths come out at night.", "The score.");
                self.ut_check("UI: check-in: with it the team rests at the next step", said.contains("this answer waited for them"), said);
                self.pj.tab = Tab::Home;
                next
            }
            16 => {
                wait!(ut_still("checkin:good") && words().contains("The team rests until you answer") && el > 0.8, "UI: check-in: its card says that the team rests");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: check-in: the page is whole then", f.is_empty() && checkin::held(&rec), format!("{:?}", f));
                self.ut_shoot("try-rests.png");
                next
            }
            17 => {
                // (the picture is of the frame after; the switch lets the team go, so that no model is asked in this test)
                wait!(el > 0.5, "UI: check-in: (setup) the picture");
                let off = self.be.project_checkin_wait(&pid, false);
                self.ut_check("UI: check-in: switched off, the team goes on", off.is_ok() && !self.be.project_paused(&pid), String::new());
                // ... and how a role's model does (track.rs), with made-up records
                let m = json!({"provider": "local", "id": "fake-endpoint"});
                let set = self.be.project_set_roster(&pid, &[json!({"name": "coder", "model": m, "permission": "run", "maxCopies": 1, "job": "writes the code"}), json!({"name": "judge", "model": m, "permission": "read", "maxCopies": 1, "job": "judges what the others made"})]);
                self.pj.ext.records = (0..22).map(|i| json!({"kind": "code", "pieces": [{"model": "local/fake-endpoint", "role": "coder", "first": true, "right": i > 3, "ms": 360_000}]})).collect();
                self.ut_check("UI: (setup) a team with a coder and a judge", set.is_ok(), format!("{:?}", set.err()));
                self.pj.tab = Tab::Team;
                next
            }
            18 => {
                wait!(ut_still("role:0:track") && el > 1.0, "UI: a role's card says how its model does");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: ... in one line, only where enough is known", w.contains("So far in code work: 18 of 22 right at the first try, about 6 minutes each.") && probe_rect("role:1:track").is_none() && f.is_empty(), format!("{:?} {}", f, w));
                self.ut_shoot("track-role.png");
                Some(TRY_STAGE + 19)
            }
            _ => {
                wait!(el > 0.5, "UI: check-in: (setup) the end");
                let _ = self.be.project_delete(&pid);
                self.alert = None;
                self.start_page();
                Some(end)
            }
        }
    }
}
