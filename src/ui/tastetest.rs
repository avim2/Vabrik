// UI test: the owner's taste (tasteui.rs): the line under a message that says what was kept in mind, leaving one out, what was learned
// with "Forget it", and its part of the Notes page with the switch
use super::*;
use crate::ui::convo::Kind;
use crate::util::*;
pub(super) const TASTE_STAGE: u32 = 2110;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static OPENED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static ID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

impl App {
    pub(super) fn ut_taste(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == TASTE_STAGE.to_string());
        let end = if only { END_STAGE } else { smoothtest::SMOOTH_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 22.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-taste-{}.png", stage));
                    }
                    if el > 25.0 {
                        let more = format!("timed out at stage {}: cur {:?} alert {:?} words {:?}", stage, self.cur, self.alert, cleantest::words(ctx).iter().take(90).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(TASTE_STAGE + 19);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let sid = ID.lock().unwrap().clone();
        let words = || cleantest::words(ctx).join("\n");
        let kept = |a: &App| a.conv().map_or(0, |c| c.items.iter().filter(|i| matches!(&i.kind, Kind::Taste { learned: false, .. })).count());
        match stage - TASTE_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let now = now_ms();
                let e = |id: &str, area: &str, text: &str, said: &str, n: usize| json!({"id": id, "area": area, "text": text, "by": "user", "words": said, "model": "Reader", "chat": "", "away": false, "at": now, "used": now,
                    "signs": (0..n).map(|i| json!({"words": said, "chat": format!("c{}", i), "at": now, "good": true})).collect::<Vec<_>>()});
                let f = self.be.cfg.state_dir.join("mind").join("mind.json");
                let _ = std::fs::create_dir_all(f.parent().unwrap());
                let mut v = read_json(&f).unwrap_or(json!({"next": 1, "entries": []}));
                if let Some(l) = v["entries"].as_array_mut() {
                    l.extend([
                        e("m901", "looks", "The user likes warm, muted colours", "make it warmer, I never want neon", 3),
                        e("m902", "looks", "The user wants pages with a lot of room", "I like it when a page has room to breathe", 1),
                        e("m903", "writing", "The user prefers short, friendly letters", "always keep my letters short", 1),
                    ]);
                }
                let ok = write_json(&f, &v).is_ok();
                let c = self.be.chat_new(None, None, Some(&json!({"provider": "local", "id": "fake-endpoint"})), None, None).unwrap_or_default();
                *ID.lock().unwrap() = c.clone();
                self.ut_check("UI: taste: (setup) a chat, and three lines", ok && !c.is_empty(), String::new());
                self.pages_away();
                self.select(&c);
                let r = self.be.chat_send(&c, "Design a page for the garden club", &[]);
                self.ut_check("UI: taste: (setup) a message goes", r.is_ok(), format!("{:?}", r));
                next
            }
            1 => {
                wait!(kept(self) == 1 && self.conv().is_some_and(|c| !c.working) && ut_still("taste:open") && el > 1.5, "UI: taste: under the message stands what was kept in mind");
                let w = words();
                let f = cleantest::faults(ctx);
                self.ut_check("UI: taste: it says both that fit in one quiet line, and not the one about letters", w.contains("Kept in mind from your taste: you like warm, muted colours; you want pages with a lot of room") && !w.contains("friendly letters") && f.is_empty(), format!("{} | {:?}", w, f));
                self.ut_shoot("taste-line.png");
                next
            }
            2 => {
                wait!(el > 0.4 && ut_still("taste:open"), "UI: taste: (setup) the picture");
                self.ut_click("taste:open", PointerButton::Primary);
                next
            }
            3 => {
                wait!(ut_still("taste:out:m902") && el > 0.6, "UI: taste: a press shows each of them");
                let f = cleantest::faults(ctx);
                let side = probe_rect("taste:out:m901").zip(probe_rect("taste:out:m902")).is_some_and(|(a, b)| (a.right() - b.right()).abs() < 1.0 && a.bottom() <= b.top() + 0.5);
                self.ut_check("UI: taste: one under the other, whole, and no word of a project where there is none", side && f.is_empty() && words().contains("You like warm, muted colours") && probe_rect("taste:project").is_none(), format!("{} {:?}", side, f));
                self.ut_shoot("taste-open.png");
                next
            }
            4 => {
                wait!(el > 0.4 && ut_still("taste:out:m902"), "UI: taste: (setup) the picture");
                self.ut_click("taste:out:m902", PointerButton::Primary);
                next
            }
            5 => {
                let out = self.be.lock().index["chats"][&sid]["taste"]["off"].clone();
                wait!(out == json!(["m902"]) && words().contains("(left out here)") && words().contains("Use it again"), "UI: taste: Leave out leaves it out of this chat, and says so");
                self.ut_click("taste:out:m902", PointerButton::Primary);
                next
            }
            6 => {
                let t = self.be.lock().index["chats"][&sid]["taste"].clone();
                wait!(t["off"] == json!([]) && t["ids"].as_array().is_some_and(|l| l.contains(&json!("m902"))), "UI: taste: and one more press uses it again");
                self.ut_click("taste:all", PointerButton::Primary);
                next
            }
            7 => {
                wait!(self.notes.open && self.notes.page.is_some() && ut_still("notes:line:m901") && el > 1.0, "UI: taste: \"All of it\" opens the Notes page");
                next
            }
            8 => {
                wait!(ut_still("notes:taste") && el > 0.6, "UI: taste: the page has the switch");
                next
            }
            9 => {
                wait!(ut_still("notes:line:m903") && el > 0.6, "UI: taste: every line is there");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: taste: the lines stand under what they are about", w.contains("How things look") && w.contains("Texts") && w.contains("Learn and use my taste") && f.is_empty(), format!("{} | {:?}", w, f));
                self.ut_shoot("taste-notes.png");
                next
            }
            10 => {
                wait!(el > 0.4 && ut_still("notes:delete:m903"), "UI: taste: (setup) the picture");
                self.ut_click("notes:delete:m903", PointerButton::Primary);
                next
            }
            11 => {
                wait!(words().contains("Delete it") && ut_still("notes:delete:m903"), "UI: taste: Delete asks once more in the same place");
                self.ut_click("notes:delete:m903", PointerButton::Primary);
                next
            }
            12 => {
                wait!(!self.be.mind_page()["list"].to_string().contains("friendly letters") && !words().contains("friendly letters") && ut_still("notes:taste"), "UI: taste: a line is deleted with a second press");
                self.ut_click("notes:taste", PointerButton::Primary);
                next
            }
            13 => {
                wait!(self.be.mind_page()["taste"] == json!(false) && self.notes.page.as_ref().is_some_and(|p| p["taste"] == json!(false)) && ut_still("notes:taste"), "UI: taste: one press switches it off");
                self.ut_click("notes:taste", PointerButton::Primary);
                next
            }
            14 => {
                wait!(self.be.mind_page()["taste"] == json!(true) && el > 0.6, "UI: taste: and on again");
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 420.0)));
                self.pages_away();
                self.select(&sid);
                next
            }
            15 => {
                wait!(ut_still("taste:open") && el > 1.0, "UI: taste: the line is there when the chat is opened again, in a small window");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: taste: nothing is cut off there", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("taste-small.png");
                next
            }
            16 => {
                wait!(el > 0.4 && ut_still("taste:open"), "UI: taste: (setup) the picture");
                // (a chat opened again may still show what was open there)
                if probe_rect("taste:all").is_none() {
                    self.ut_click("taste:open", PointerButton::Primary);
                }
                next
            }
            17 => {
                wait!(ut_still("taste:off") && el > 0.6, "UI: taste: under the message it can be turned off as a whole");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: taste: that fits a small window too", f.is_empty(), format!("{:?}", f));
                self.ut_click("taste:off", PointerButton::Primary);
                next
            }
            18 => {
                // (off: the Notes page says what that means, and keeps the lines until somebody deletes them)
                if !OPENED.load(std::sync::atomic::Ordering::Relaxed) {
                    wait!(self.be.mind_page()["taste"] == json!(false) && words().contains("The Notes page switches your taste on again"), "UI: taste: one press turns all of it off, and says where it is switched on again");
                    OPENED.store(true, std::sync::atomic::Ordering::Relaxed);
                    self.notes_open(0);
                    return None;
                }
                let sure = self.notes.drop == "taste";
                wait!(self.notes.page.is_some() && ut_still("notes:taste:all") && el > 0.8, "UI: taste: the Notes page can delete all of it");
                if !sure {
                    if self.inject.is_empty() && el > 1.2 {
                        self.ut_check("UI: taste: and says what off means", words().contains("Off. Nothing is learned and no model is told these lines"), words());
                        self.ut_shoot("taste-off.png");
                        self.ut_click("notes:taste:all", PointerButton::Primary);
                    }
                    ctx.request_repaint();
                    return None;
                }
                self.ut_check("UI: taste: a second press is asked for, with how many there are", words().contains("Delete all 2 of your taste"), words());
                self.ut_click("notes:taste:all", PointerButton::Primary);
                next
            }
            _ => {
                wait!(el > 0.8, "UI: taste: (setup) the end");
                let left = self.be.mind_page()["list"].as_array().into_iter().flatten().filter(|e| e["area"].is_string()).count();
                self.ut_check("UI: taste: then nothing of it is left", left == 0, format!("{} lines", left));
                let _ = self.be.mind_set("taste", &json!(true));
                let _ = self.be.mind_forget(Some("taste"));
                let _ = self.be.session_delete(&sid, true);
                self.alert = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                self.start_page();
                Some(end)
            }
        }
    }
}
