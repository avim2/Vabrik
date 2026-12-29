// UI test: "Run in the cloud" on a project's Git page (cloudui.rs): off at first, the warning before it is on, the marks that say so wherever
// the project shows, a task and a message for it, and back on this PC. The stand-in for Claude's program answers; "GitHub" is a folder.
use super::*;
use crate::ui::projui::Tab;
use std::path::Path;
pub(super) const CLOUD_STAGE: u32 = 1850;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static MADE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static CHAT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

impl App {
    fn cloud_setup(&mut self) -> Result<String, String> {
        let top = self.be.cfg.state_dir.join("cloud-test");
        let (bare, work) = (top.join("host.git"), top.join("garden"));
        for d in [&bare, &work, &self.be.cfg.claude_config] {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        for (f, t) in [("fake-signed-in", "ui test"), ("fake-cloud.json", "{\"mode\":\"\"}")] {
            std::fs::write(self.be.cfg.claude_config.join(f), t).map_err(|e| e.to_string())?;
        }
        std::fs::write(work.join("plants.txt"), "tomato, sun\n").map_err(|e| e.to_string())?;
        const URL: &str = "https://github.com/somebody/garden.git";
        let run = |a: &[&str], d: &Path| crate::chain::git(&self.be.cfg, a, d).map(|_| ());
        run(&["init", "-q", "--bare", "-b", "main"], &bare)?;
        let map = format!("url.{}.insteadOf", bare.to_string_lossy().replace('\\', "/"));
        for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["remote", "add", "origin", URL], &["config", &map, URL], &["add", "-A"], &["commit", "-q", "-m", "First notes"], &["push", "-q", "-u", "origin", "main"]] {
            run(a, &work)?;
        }
        let p = self.be.project_create("Garden notes", &work.to_string_lossy(), &json!({"provider": "claude", "id": "claude-sonnet-5-5"}), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})))?;
        Ok(str_of(&p, "id").to_string())
    }
    pub(super) fn ut_cloud(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == CLOUD_STAGE.to_string());
        let end = if only { END_STAGE } else { picktest::PICK_STAGE };
        let pid = MADE.lock().unwrap().clone();
        let says = |w: &str| cleantest::words(ctx).iter().any(|x| x.contains(w));
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 23.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-cloud-{}.png", stage));
                    }
                    if el > 25.0 {
                        let more = format!("timed out at stage {}: note {:?} alert {:?} words {:?}", stage, self.cloudui.note, self.alert, cleantest::words(ctx));
                        self.ut_check($name, false, more);
                        return Some(CLOUD_STAGE + 49);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let whole = |a: &mut App, name: &str| {
            let f = cleantest::faults(ctx);
            a.ut_check(name, f.is_empty(), format!("{:?}", f));
        };
        let away = |a: &App| a.proj(&pid).is_some_and(|p| p["away"].is_string());
        let run = self.proj(&pid).map(|p| str_of(&p["cloud"]["runs"][0], "id").to_string()).unwrap_or_default();
        match stage - CLOUD_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                match self.cloud_setup() {
                    Ok(id) => {
                        *MADE.lock().unwrap() = id.clone();
                        next
                    }
                    Err(e) => {
                        self.ut_check("UI: cloud: (setup) a project that is on GitHub", false, e);
                        Some(CLOUD_STAGE + 49)
                    }
                }
            }
            1 if self.cur.as_deref() != Some(pid.as_str()) => {
                wait!(self.proj(&pid).is_some(), "UI: cloud: (setup) the new project is in the list");
                self.pages_away();
                self.select(&pid);
                self.open_tab(&pid, Tab::Git);
                None
            }
            1 => {
                wait!(probe_rect("cloud:on").is_some() || probe_rect("cloudcard").is_some(), "UI: cloud: the project's Git page has the card");
                scroll_to("cloud:on", egui::Align::Center);
                next
            }
            2 => {
                wait!(ut_still("cloud:on"), "UI: cloud: it is off at first");
                self.ut_check("UI: cloud: off at first, and nothing says that the project may leave this PC", !away(self) && probe_rect("awaychip").is_none() && probe_rect("cloud:run").is_none(), String::new());
                self.ut_shoot("cloud-off.png");
                self.ut_click("cloud:on", PointerButton::Primary);
                next
            }
            3 => {
                wait!(ut_still("cloudask:no"), "UI: cloud: a press shows the warning first");
                self.ut_check("UI: cloud: the warning says what it ends, who gets what, and that it can be turned back", says("This turns off \"Stays on this PC\" for this project") && says("Anthropic") && says("cannot be called back") && says("Your other projects are not changed") && !away(self), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: cloud: the warning is whole");
                self.ut_shoot("cloud-warning.png");
                self.ut_click("cloudask:no", PointerButton::Primary);
                next
            }
            4 => {
                wait!(self.cloudui.ask.is_none() && ut_still("cloud:on"), "UI: cloud: \"Keep it on this PC\" changes nothing");
                self.ut_check("UI: cloud: \"Keep it on this PC\" changes nothing", !away(self), String::new());
                self.ut_click("cloud:on", PointerButton::Primary);
                next
            }
            5 => {
                wait!(ut_still("cloudask:yes"), "UI: cloud: the warning comes again");
                self.ut_click("cloudask:yes", PointerButton::Primary);
                next
            }
            6 => {
                wait!(away(self) && probe_rect("awaychip").is_some() && ut_still("cloud:task"), "UI: cloud: on: the top of the project and the card say who gets it");
                self.ut_check("UI: cloud: on: the top of the project and the card say who gets it", says("runs in the cloud: Anthropic") && says("does not stay on this PC"), format!("{:?}", cleantest::words(ctx)));
                scroll_to("cloud:run", egui::Align::Center);
                next
            }
            7 => {
                wait!(ut_still("cloud:task"), "UI: cloud: a place for the task");
                whole(self, "UI: cloud: the card is whole");
                self.ut_shoot("cloud-on.png");
                self.ut_click("cloud:task", PointerButton::Primary);
                next
            }
            8 => {
                self.ut_text("Add basil to the plants");
                next
            }
            9 => {
                wait!(ut_still("cloud:run"), "UI: cloud: the task is written");
                self.ut_click("cloud:run", PointerButton::Primary);
                next
            }
            10 => {
                wait!(!run.is_empty() && says("It runs in the cloud now"), "UI: cloud: a press sends it");
                // (the card is taller than the page: the list stands further down)
                scroll_to(&format!("cloudsay:{}", run), egui::Align::Center);
                next
            }
            11 => {
                wait!(ut_still(&format!("cloudsay:{}", run)), "UI: cloud: one can write to it");
                self.ut_check("UI: cloud: the run stands in the list", says("Add basil to the plants") && probe_rect(&format!("cloudopen:{}", run)).is_some(), format!("{:?}", cleantest::words(ctx)));
                self.ut_shoot("cloud-runs.png");
                self.ut_click(&format!("cloudsay:{}", run), PointerButton::Primary);
                next
            }
            12 => {
                wait!(ut_still(&format!("cloudwords:{}", run)), "UI: cloud: a box for the message");
                self.ut_click(&format!("cloudwords:{}", run), PointerButton::Primary);
                next
            }
            13 => {
                self.ut_text("And mint");
                next
            }
            14 => {
                wait!(ut_still(&format!("cloudsend:{}", run)), "UI: cloud: the message is written");
                self.ut_click(&format!("cloudsend:{}", run), PointerButton::Primary);
                next
            }
            15 => {
                wait!(says("You: And mint"), "UI: cloud: the message went to the same run");
                self.ut_check("UI: cloud: the message went to the same run", self.cloudui.note.get(&pid).is_some_and(|n| !n.1), format!("{:?}", self.cloudui.note));
                scroll_to(&format!("cloudlook:{}", run), egui::Align::Center);
                Some(CLOUD_STAGE + 20)
            }
            20 => {
                wait!(ut_still(&format!("cloudlook:{}", run)), "UI: cloud: one can look at once");
                self.ut_click(&format!("cloudlook:{}", run), PointerButton::Primary);
                next
            }
            21 => {
                wait!(probe_rect(&format!("cloudlast:{}", run)).is_some() && says("the first thing"), "UI: cloud: what Claude said there stands on the card");
                self.ut_check("UI: cloud: what Claude said there stands on the card", says("And mint") && says("at work") && !says("You: And mint"), format!("{:?}", cleantest::words(ctx)));
                scroll_to(&format!("cloudall:{}", run), egui::Align::Center);
                next
            }
            22 => {
                wait!(ut_still(&format!("cloudall:{}", run)), "UI: cloud: the whole chat can be opened");
                self.ut_shoot("cloud-answer.png");
                self.ut_click(&format!("cloudall:{}", run), PointerButton::Primary);
                next
            }
            23 => {
                wait!(says("Bash(echo work"), "UI: cloud: the whole chat: what was asked, done and said");
                self.ut_check("UI: cloud: the whole chat: what was asked, done and said", says("You") && says("Claude"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: cloud: the chat is whole");
                scroll_to(&format!("cloudall:{}", run), egui::Align::Max);
                next
            }
            24 => {
                wait!(ut_still(&format!("cloudall:{}", run)), "UI: cloud: and closed again");
                self.ut_check("UI: cloud: \"Show less\" stands under it", says("Show less"), String::new());
                self.ut_shoot("cloud-chat.png");
                self.ut_click(&format!("cloudall:{}", run), PointerButton::Primary);
                next
            }
            25 => {
                wait!(says("Show the whole chat"), "UI: cloud: the chat is closed again");
                next
            }
            // ---- a new chat: on this PC, or in the cloud
            26 => {
                self.start_page();
                self.set_place(Some(pid.clone()));
                next
            }
            27 => {
                wait!(ut_still("where"), "UI: cloud: a new chat says where it runs");
                self.ut_check("UI: cloud: a new chat starts on this PC, also in a project that may use the cloud", self.cloud_aim().is_none() && !says("in the cloud"), format!("{:?}", cleantest::words(ctx)));
                self.ut_click("where", PointerButton::Primary);
                next
            }
            28 => {
                wait!(ut_still(&format!("place:cloud:{}", pid)), "UI: cloud: the place menu offers the project in the cloud");
                whole(self, "UI: cloud: the place menu is whole");
                self.ut_shoot("cloud-place.png");
                self.ut_click(&format!("place:cloud:{}", pid), PointerButton::Primary);
                next
            }
            29 => {
                wait!(self.cloud_aim().is_some() && says("Garden notes, in the cloud") && says("Tell Claude what to do with Garden notes in the cloud"), "UI: cloud: the new chat says that it runs in the cloud");
                self.ut_check("UI: cloud: the new chat says that it runs in the cloud", true, String::new());
                self.ut_shoot("cloud-new.png");
                self.ut_text("Water the basil");
                next
            }
            30 => {
                wait!(self.msg == "Water the basil", "UI: cloud: the task stands in the box");
                self.ut_key(egui::Key::Enter, egui::Modifiers::NONE);
                next
            }
            31 => {
                let n = self.proj(&pid).map_or(0, |p| p["cloud"]["runs"].as_array().map_or(0, Vec::len));
                wait!(n == 2 && self.cur.as_deref() == Some(pid.as_str()) && says("Water the basil"), "UI: cloud: Enter sends it there, and the project's page shows it");
                self.ut_check("UI: cloud: Enter sends it there, and the project's page shows it", self.msg.is_empty() && self.cloud_aim().is_none(), format!("{:?} {:?}", self.msg, self.cloudui.note));
                self.ut_shoot("cloud-sent.png");
                scroll_to("cloud:off", egui::Align::Center);
                Some(CLOUD_STAGE + 16)
            }
            16 => {
                wait!(ut_still("cloud:off"), "UI: cloud: the way back is on the same card");
                self.ut_click("cloud:off", PointerButton::Primary);
                next
            }
            17 => {
                wait!(!away(self) && probe_rect("awaychip").is_none() && says("cannot be called back"), "UI: cloud: one press and the project stays on this PC again; the marks are gone");
                self.ut_check("UI: cloud: one press and the project stays on this PC again; the marks are gone", true, String::new());
                next
            }
            // ---- the card before a big round, and where such a round stops (swarm.rs)
            18 => {
                match self.be.chat_new(Some(&pid), None, None, None, None) {
                    Ok(c) => {
                        *CHAT.lock().unwrap() = c;
                    }
                    Err(e) => {
                        self.ut_check("UI: a big round: (setup) a chat of the project", false, e);
                        return Some(CLOUD_STAGE + 49);
                    }
                }
                next
            }
            19 => Some(CLOUD_STAGE + 32),
            32 => {
                let c = CHAT.lock().unwrap().clone();
                if self.cur.as_deref() != Some(c.as_str()) {
                    // (it stands in the list only once something was said in it)
                    self.pages_away();
                    self.select(&c);
                    return None;
                }
                let body = "12 tasks for the role \"Coder\", 6 of them side by side. Usually it is 1.\nThis uses up your plan much faster than one after the other.\n41% of this week's Claude limit is used now. Nothing new starts once it is 80%; what is at work then finishes.\nStop in this chat ends all of them at once.";
                self.be.emit(json!({"t": "approval", "sid": c, "reqId": "ut-swarm", "toolId": "ut-swarm", "tool": crate::swarm::NAME, "cwd": "",
                    "input": {"question": format!("6 at once on Sonnet 5.5:\n{}", body), "what": "6 at once on Sonnet 5.5", "body": body, "pid": pid, "stop": 80}}));
                next
            }
            33 => {
                wait!(probe_rect("approvalswarm:ut-swarm").is_some() && ut_still("swarmstop:ut-swarm"), "UI: a big round: its card shows");
                self.ut_check("UI: a big round: how many, on which model, how much of the week is used, and what ends it", says("Start a big round?") && says("6 at once on Sonnet 5.5") && says("41% of this week") && says("Stop in this chat ends all") && says("Stop at") && says("% of the week"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: a big round: the card is whole");
                self.ut_shoot("swarm-card.png");
                self.ut_click("swarmstop:ut-swarm", PointerButton::Primary);
                next
            }
            34 => {
                self.ut_text("60");
                next
            }
            35 => {
                self.ut_key(egui::Key::Enter, egui::Modifiers::NONE);
                next
            }
            36 => {
                wait!(self.proj(&pid).is_some_and(|p| p["swarmStop"] == json!(60)), "UI: a big round: a number written on the card is where it stops");
                self.ut_check("UI: a big round: a number written on the card is where it stops, and its text says so", says("once it is 60%") && !says("once it is 80%"), format!("{:?}", cleantest::words(ctx)));
                self.pages_away();
                self.select(&pid);
                self.open_tab(&pid, Tab::Team);
                next
            }
            37 => {
                wait!(probe_rect("swarmrow").is_some() || el > 1.0, "UI: a big round: the project has the number too");
                scroll_to("swarmrow", egui::Align::Center);
                next
            }
            38 => {
                wait!(ut_still("swarmrow"), "UI: a big round: the project has the number too");
                self.ut_check("UI: a big round: the project's Team page shows the same number", says("Big rounds stop at") && says("% of the week") && probe_rect("swarmrow").is_some_and(|r| cleantest::beside(ctx, "Big rounds stop at", r)), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: a big round: the Team page is whole");
                self.ut_shoot("swarm-row.png");
                Some(CLOUD_STAGE + 49)
            }
            39..=48 => Some(CLOUD_STAGE + 49),
            _ => {
                let c = std::mem::take(&mut *CHAT.lock().unwrap());
                if !c.is_empty() {
                    let _ = self.be.session_delete(&c, true);
                }
                if !pid.is_empty() {
                    let _ = self.be.project_delete(&pid);
                }
                self.cloudui = Default::default();
                self.alert = None;
                self.start_page();
                Some(end)
            }
        }
    }
}
