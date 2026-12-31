// UI test: "Vabrik chooses" (ladder.rs): the first entry of the model menu, the word on the button, the line under the message that says
// which one it was and why, and "Change" beside it
use super::*;
use crate::ui::convo::Kind;
use crate::ui::pickui::Fly;
pub(super) const CHOOSE_STAGE: u32 = 2130;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static ID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static WAS: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);

impl App {
    pub(super) fn ut_choose(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == CHOOSE_STAGE.to_string());
        let end = if only { END_STAGE } else { cleantest::CLEAN_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 18.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-choose-{}.png", stage));
                    }
                    if el > 20.0 {
                        let more = format!("timed out at stage {}: cur {:?} open {:?} chosen {:?} alert {:?} words {:?}", stage, self.cur, self.pick.open, self.chosen(), self.alert, cleantest::words(ctx).iter().take(90).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(CHOOSE_STAGE + 19);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let sid = ID.lock().unwrap().clone();
        let words = || cleantest::words(ctx).join("\n");
        let top = |k: &str| probe_rect(k).map(|r| r.top());
        match stage - CHOOSE_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let _ = std::fs::create_dir_all(&self.be.cfg.claude_config).and_then(|_| std::fs::write(self.be.cfg.claude_config.join("fake-signed-in"), "ui test"));
                self.be.claude_check();
                *WAS.lock().unwrap() = self.be.lock().index["last"].clone();
                self.pages_away();
                self.start_page();
                self.set_place(None);
                self.choose("claude", "claude-sonnet-5-6");
                self.cat_load();
                next
            }
            1 => {
                wait!(self.pick.cat["choose"].is_object() && self.pick.cat["list"].as_array().is_some_and(|l| l.iter().any(|m| m["id"] == json!("claude-opus-5-6") && m["ready"] == json!(true))) && ut_still("pill") && el > 0.8, "UI: choosing: (setup) Claude is signed in and its list is here");
                self.ut_click("pill", PointerButton::Primary);
                next
            }
            2 => {
                wait!(ut_still("pick:choose") && el > 0.6, "UI: choosing: the menu has \"Vabrik chooses\"");
                let (w, f) = (words(), cleantest::faults(ctx));
                let l = [top("pick:choose"), top("pick:claude/claude-sonnet-5-6")];
                self.ut_check("UI: choosing: it stands above the favorites, says what it does, and the menu is whole", l[0].is_some() && l[0] < l[1] && w.contains("Vabrik chooses") && w.contains("fit your first message") && f.is_empty(), format!("{:?} {:?}", l, f));
                self.ut_shoot("choose-menu.png");
                next
            }
            3 => {
                wait!(el > 0.4 && ut_still("pick:choose"), "UI: choosing: (setup) the picture");
                self.ut_click("pick:choose", PointerButton::Primary);
                next
            }
            4 => {
                wait!(self.chosen().id == crate::ladder::CHOOSE && self.pick.open.is_none() && words().contains("Vabrik chooses") && el > 0.6, "UI: choosing: a press takes it, and the button says so");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: choosing: the page is whole, with no effort to choose", f.is_empty() && self.levels().0.is_empty(), format!("{:?} {:?}", f, self.levels().0));
                self.ut_shoot("choose-start.png");
                let c = self.be.chat_new(None, None, Some(&crate::ladder::mref()), None, None).unwrap_or_default();
                *ID.lock().unwrap() = c.clone();
                self.select(&c);
                let r = self.be.chat_send(&c, "Write a letter to the garden club\n@say Dear club, the beans are ripe.", &[]);
                self.ut_check("UI: choosing: (setup) a message goes", r.is_ok(), format!("{:?}", r));
                next
            }
            5 => {
                wait!(self.conv().is_some_and(|c| !c.working && c.items.iter().any(|i| matches!(i.kind, Kind::Chose(_)))) && ut_still("chose:change") && el > 1.5, "UI: choosing: under the message stands which model it was");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: choosing: it says which one, with what effort and why, and the button shows the model", w.contains("Vabrik chose Sonnet 5.6, effort medium: something to write") && self.chosen().id == "claude-sonnet-5-6" && f.is_empty(), format!("{:?} {:?} {}", self.chosen(), f, w));
                self.ut_shoot("choose-line.png");
                next
            }
            6 => {
                wait!(el > 0.4 && ut_still("chose:change"), "UI: choosing: (setup) the picture");
                self.ut_click("chose:change", PointerButton::Primary);
                next
            }
            7 => {
                wait!(self.pick.open == Some(Fly::Model) && ut_still("pick:claude/claude-opus-5-6"), "UI: choosing: \"Change\" opens the models of this chat");
                self.ut_click("pick:claude/claude-opus-5-6", PointerButton::Primary);
                next
            }
            8 => {
                wait!(self.chosen().id == "claude-opus-5-6" && self.be.chat_view(&sid).is_ok_and(|v| v["model"]["id"] == json!("claude-opus-5-6")), "UI: choosing: another one by hand counts from now on");
                self.pick.open = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 420.0)));
                next
            }
            9 => {
                wait!(ut_still("chose:change") && el > 1.2, "UI: choosing: the line stands in a small window too");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: choosing: nothing is cut off there", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("choose-small.png");
                Some(CHOOSE_STAGE + 19)
            }
            _ => {
                wait!(el > 0.5, "UI: choosing: (setup) the end");
                if !sid.is_empty() {
                    let _ = self.be.session_delete(&sid, true);
                }
                self.pick.open = None;
                self.be.lock().index["last"] = WAS.lock().unwrap().clone();
                let _ = std::fs::remove_file(self.be.cfg.claude_config.join("fake-signed-in"));
                self.be.claude_check();
                self.start_page();
                self.choose("local", "fake-endpoint");
                self.cat_load();
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                Some(end)
            }
        }
    }
}
