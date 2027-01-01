// UI test: "Run in the cloud" on a project's Git page (cloudui.rs): off at first, the warning before it is on, the marks that say so wherever
// the project shows, a task and a message for it, and back on this PC. The stand-in for Claude's program answers; "GitHub" is a folder.
use super::*;
use crate::ui::projui::Tab;
use std::path::Path;
pub(super) const CLOUD_STAGE: u32 = 1850;
/// the team in the cloud: its steps have numbers of their own, up to 1999
pub(super) const CLOUD_TEAM: u32 = 1980;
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
        let only = crate::ui::uitest::alone(|v| v == CLOUD_STAGE.to_string());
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
        // (the number and the words after it are two texts)
        let there = |a: &App, n: u64| {
            let role = a.pj.drafts.get(&pid).and_then(|r| r.first().cloned()).or_else(|| a.proj(&pid).map(|p| p["roster"][0].clone())).unwrap_or_default();
            role["inCloud"].as_u64().unwrap_or(0) == n && cleantest::words(ctx).iter().any(|w| w.trim() == n.to_string()) && says("How many more in the cloud")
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
                // (what it did there: the stand-in puts it on the run's branch at the next look)
                let w = json!({"branch": "claude/add-basil-x1y2z3", "files": {"plants.txt": "tomato, sun\nbasil, sun\nmint, half shade\n", "beds/one.txt": "basil\nmint\n"}});
                let _ = std::fs::write(self.be.cfg.claude_config.join("fake-work.json"), w.to_string());
                scroll_to(&format!("cloudlook:{}", run), egui::Align::Center);
                Some(CLOUD_STAGE + 40)
            }
            // ---- its work: on the card, and on a page like a worker's
            40 => {
                wait!(ut_still(&format!("cloudlook:{}", run)), "UI: cloud: a look again");
                self.ut_click(&format!("cloudlook:{}", run), PointerButton::Primary);
                next
            }
            41 => {
                wait!(says("Your folder stays as it is until you apply them"), "UI: cloud: the card says what the run changed");
                self.ut_check("UI: cloud: the card says what the run changed, and that the folder has none of it yet", says("It changed 2 files") && says("has answered"), format!("{:?}", cleantest::words(ctx)));
                scroll_to(&format!("cloudwork:open:{}", run), egui::Align::Center);
                next
            }
            42 => {
                wait!(ut_still(&format!("cloudwork:open:{}", run)), "UI: cloud: a button leads to the changes");
                whole(self, "UI: cloud: the card with the changes is whole");
                self.ut_shoot("cloud-work.png");
                self.ut_click(&format!("cloudwork:open:{}", run), PointerButton::Primary);
                next
            }
            43 => {
                wait!(says("mint, half shade") && probe_rect("subapply").is_some() && probe_rect("sub:review").is_some(), "UI: cloud: the page shows the changes, with Apply, Discard and a review");
                self.ut_check("UI: cloud: the page shows the changes, with Apply, Discard and a review", says("Cloud run") && says("Open the run") && says("Discard") && !says("Transcript"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: cloud: the page with the changes is whole");
                self.ut_shoot("cloud-changes.png");
                scroll_to("sub:review", egui::Align::Center);
                next
            }
            44 => {
                wait!(ut_still("sub:review"), "UI: cloud: a review can be asked for");
                self.ut_shoot("cloud-changes2.png");
                self.ut_click("sub:review", PointerButton::Primary);
                next
            }
            45 => {
                wait!(self.cur.as_deref() == Some(pid.as_str()) && self.msg.contains("review of sub-"), "UI: cloud: the question to the architect stands in the message box");
                self.ut_check("UI: cloud: the question to the architect stands in the message box, not sent", self.msg.contains("Add basil to the plants"), self.msg.clone());
                self.msg.clear();
                let sub = self.proj(&pid).map(|p| str_of(&p["cloud"]["runs"][0]["piece"], "sub").to_string()).unwrap_or_default();
                self.select(&sub);
                scroll_to("subapply", egui::Align::Center);
                next
            }
            46 => {
                wait!(ut_still("subapply"), "UI: cloud: Apply");
                self.ut_click("subapply", PointerButton::Primary);
                next
            }
            47 => {
                let there = std::fs::read_to_string(self.be.cfg.state_dir.join("cloud-test").join("garden").join("plants.txt")).unwrap_or_default();
                wait!(says("Applied: 2 files") && ut_still("sub:parent"), "UI: cloud: Apply puts it into the folder");
                self.ut_check("UI: cloud: Apply puts it into the folder", there.contains("mint, half shade"), there);
                self.ut_click("sub:parent", PointerButton::Primary);
                next
            }
            48 => {
                wait!(says("Its work is in your folder (2 files)"), "UI: cloud: back at the run, the card says that it is in the folder");
                self.ut_check("UI: cloud: back at the run, the card says that it is in the folder", self.cur.as_deref() == Some(pid.as_str()), String::new());
                // (a new run starts only from a folder that is as GitHub has it)
                for a in [&["add", "-A"][..], &["commit", "-q", "-m", "basil"], &["push", "-q"]] {
                    let _ = crate::chain::git(&self.be.cfg, a, &self.be.cfg.state_dir.join("cloud-test").join("garden"));
                }
                Some(CLOUD_TEAM)
            }
            // ---- a role that works here and there (cloudwork.rs)
            130 => {
                let r = self.be.project_set_roster(&pid, &[json!({"name": "coder", "model": {"provider": "claude", "id": "claude-sonnet-5-5"}, "maxCopies": 2, "permission": "write", "job": "writes the garden's lists"}),
                    json!({"name": "judge", "model": {"provider": "claude", "id": "claude-sonnet-5-5"}, "maxCopies": 1, "permission": "read", "job": "judges"})]);
                self.ut_check("UI: cloud, the team: (setup) two roles", r.is_ok(), format!("{:?}", r.err()));
                self.pages_away();
                self.select(&pid);
                self.open_tab(&pid, Tab::Team);
                next
            }
            131 => {
                wait!(probe_rect("role:0:name").is_some() || el > 2.0, "UI: cloud, the team: a role that writes has a number for the cloud");
                scroll_to("role:0:cloud", egui::Align::Center);
                next
            }
            132 => {
                wait!(ut_still("role:0:cloud"), "UI: cloud, the team: a role that writes has a number for the cloud");
                self.ut_check("UI: cloud, the team: a role that writes has a number for the cloud, one that reads has none", there(self, 0) && probe_rect("role:1:cloud").is_none(), format!("{:?}", cleantest::words(ctx)));
                self.ut_click("role:0:cloud", PointerButton::Primary);
                next
            }
            133 => {
                self.ut_text("1");
                next
            }
            134 => {
                self.ut_key(egui::Key::Enter, egui::Modifiers::NONE);
                next
            }
            135 => {
                wait!(there(self, 1), "UI: cloud, the team: 1 in the cloud");
                whole(self, "UI: cloud, the team: the Team page is whole");
                self.ut_shoot("cloud-team.png");
                Some(CLOUD_TEAM + 12)
            }
            // (142) a role's workers may have subagents of their own: subagents.rs
            142 => {
                wait!(ut_still("role:0:helpers"), "UI: the team: a role can have subagents");
                self.ut_click("role:0:helpers", PointerButton::Primary);
                next
            }
            143 => {
                wait!(self.proj(&pid).is_some_and(|p| p["roster"][0]["helpers"]["provider"] == json!("claude")), "UI: the team: one press gives them, on the role's own model");
                whole(self, "UI: the team: with that model beside it the page is whole");
                self.ut_shoot("team-subagents.png");
                scroll_to("team:back", egui::Align::Center);
                Some(CLOUD_TEAM + 6)
            }
            136 => {
                wait!(ut_still("team:back"), "UI: cloud, the team: what was changed is saved by itself, with a way back");
                next
            }
            137 => {
                wait!(self.proj(&pid).is_some_and(|p| p["roster"][0]["inCloud"] == json!(1)), "UI: cloud, the team: the number is saved");
                self.ut_check("UI: cloud, the team: the number is saved, and whom its workers may ask", self.proj(&pid).is_some_and(|p| p["roster"][1]["inCloud"].is_null() && p["roster"][0]["helpers"]["provider"] == json!("claude")), String::new());
                let conf = self.be.cfg.claude_config.clone();
                let _ = std::fs::write(conf.join("fake-busy"), "");
                let _ = std::fs::write(conf.join("fake-work.json"), json!({"branch": "claude/chives-a1b2c3", "files": {"beds/two.txt": "chives\n"}}).to_string());
                let sent = self.be.chat_new(Some(&pid), None, None, None, Some(crate::freedom::Freedom::Plus)).and_then(|c| {
                    let a = json!({"role": "coder", "task": "Plant chives in the second bed", "done": "beds/two.txt says so", "cloud": true});
                    self.be.chat_send(&c, &format!("Go.\n@call delegate {}\n@say noted", a), &[])?;
                    *CHAT.lock().unwrap() = c;
                    Ok(())
                });
                self.ut_check("UI: cloud, the team: (setup) the architect gives a task to the cloud", sent.is_ok(), format!("{:?}", sent.err()));
                next
            }
            138 => {
                let sub = self.proj(&pid).and_then(|p| p["subs"].as_array()?.last().cloned()).unwrap_or_default();
                wait!(sub["inCloud"] == json!(true) && sub["cloudRun"] == json!(run) && self.proj(&pid).is_some_and(|p| p["cloud"]["runs"][0]["chat"].as_array().is_some_and(|c| c.len() > 1)), "UI: cloud, the team: a worker is at it there");
                self.select(str_of(&sub, "id"));
                next
            }
            139 => {
                wait!(says("You work in the cloud") && says("Open the run"), "UI: cloud, the team: the worker's page shows what is said there");
                self.ut_check("UI: cloud, the team: the worker's page shows what is said there, and where it works", says("coder") && says("in the cloud") && says("Chat") && says("working") && !says("Not started yet"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: cloud, the team: the worker's page is whole");
                self.ut_shoot("cloud-worker.png");
                let _ = std::fs::remove_file(self.be.cfg.claude_config.join("fake-busy"));
                next
            }
            140 => {
                wait!(says("Changes (1)") && probe_rect("subapply").is_some() && says("chives") && says("done"), "UI: cloud, the team: its changes stand on its page when it is done");
                self.ut_check("UI: cloud, the team: its changes stand on its page when it is done", says("done"), format!("{:?}", cleantest::words(ctx)));
                self.ut_shoot("cloud-worker2.png");
                next
            }
            141 => {
                let c = CHAT.lock().unwrap().clone();
                wait!(!crate::queue::at_work(&self.be.lock(), &c), "UI: cloud, the team: the architect has its report");
                CHAT.lock().unwrap().clear();
                let _ = self.be.session_delete(&c, true);
                Some(CLOUD_STAGE + 26)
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
                wait!(n == 3 && self.cur.as_deref() == Some(pid.as_str()) && says("Water the basil"), "UI: cloud: Enter sends it there, and the project's page shows it");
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
                self.open_tab(&pid, Tab::Settings);
                next
            }
            37 => {
                wait!(probe_rect("swarmrow").is_some() || el > 1.0, "UI: a big round: the project has the number too");
                scroll_to("swarmrow", egui::Align::Center);
                next
            }
            38 => {
                wait!(ut_still("swarmrow"), "UI: a big round: the project has the number too");
                self.ut_check("UI: a big round: the project's Settings page shows the same number", says("Big rounds stop at") && says("% of the week") && probe_rect("swarmrow").is_some_and(|r| cleantest::beside(ctx, "Big rounds stop at", r)), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: a big round: the Settings page is whole");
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
