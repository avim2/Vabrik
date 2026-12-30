// UI test: "I don't write code" (nocode.rs) as a person meets it: the switch on the Notes page and at the first start, a chat's card and
// "Saved", a project out of one question; and the steps for registering a service (connectui.rs). The stand-in for Claude answers.
use super::*;
use crate::ui::pickui::Fly;
use crate::ui::Freedom;
use std::path::Path;
pub(super) const PLAIN_STAGE: u32 = 1750;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// the chat, the project's chat and the project
static MADE: std::sync::Mutex<(String, String, String)> = std::sync::Mutex::new((String::new(), String::new(), String::new()));

impl App {
    pub(super) fn ut_plain(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == PLAIN_STAGE.to_string());
        let end = if only { END_STAGE } else { pcusetest::PC_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 23.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-plain-{}.png", stage));
                    }
                    if el > 25.0 {
                        let more = format!("timed out at stage {}: cur {:?} nocode {} toast {:?} alert {:?} words {:?}", stage, self.cur, self.nocode, self.toast, self.alert, cleantest::words(ctx).into_iter().take(60).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(PLAIN_STAGE + 49);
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
        let says = |w: &str| cleantest::words(ctx).iter().any(|x| x.contains(w));
        let dir = PathBuf::from(&self.ut.as_ref().unwrap().proj).with_file_name("plain-ui");
        let (c, ps, pid) = MADE.lock().unwrap().clone();
        match stage - PLAIN_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                let _ = (std::fs::remove_dir_all(&dir), std::fs::create_dir_all(&dir));
                let _ = std::fs::create_dir_all(&self.be.cfg.claude_config).and_then(|_| std::fs::write(self.be.cfg.claude_config.join("fake-signed-in"), "ui test"));
                self.start_page();
                self.notes_open(0);
                next
            }
            1 => {
                wait!(ut_still("notes:nocode") && !self.nocode, "UI: no code: the Notes page has the switch, and it is off");
                whole(self, "UI: no code: the Notes page is whole");
                self.ut_shoot("plain-switch.png");
                self.ut_click("notes:nocode", PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.nocode && self.be.nocode_all(), "UI: no code: one press switches it on");
                self.start_page();
                next
            }
            3 => {
                wait!(self.chosen().free == Freedom::Alone && self.free_all == Freedom::Manual && says("Works by itself"), "UI: no code: a new chat works by itself, and the owner's own setting is as it was");
                let made = self.be.chat_new(None, Some(&dir.to_string_lossy()), Some(&json!({"provider": "claude", "id": "claude-sonnet-5-5"})), None, None).and_then(|id| {
                    self.be.chat_send(&id, "Make me a page\n@write index.html <h1>Cakes</h1>\n@say Here it is:\n@say ```html\n@say <h1>Cakes</h1>\n@say ```\n@say Have a look.", &[])?;
                    Ok(id)
                });
                match made {
                    Ok(id) => {
                        MADE.lock().unwrap().0 = id.clone();
                        self.be.push_sessions();
                        self.select(&id);
                        next
                    }
                    Err(e) => {
                        self.ut_check("UI: no code: (setup) a chat makes a page", false, e);
                        Some(PLAIN_STAGE + 49)
                    }
                }
            }
            4 => {
                wait!(probe_rect("saved:open").is_some() && ut_still("code:show"), "UI: no code: an answer that made a page ends in \"Saved\", with \"Open it\"");
                self.ut_check("UI: no code: its code is folded, and no numbers of lines stand there", !cleantest::words(ctx).iter().any(|w| w == "<h1>Cakes</h1>") && says("Saved") && !says("file changed"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: no code: the chat is whole");
                self.ut_shoot("plain-saved.png");
                self.ut_click("code:show", PointerButton::Primary);
                next
            }
            5 => {
                wait!(says("Hide the code") && ut_still("saved:back"), "UI: no code: a press shows the code");
                self.ut_click("saved:back", PointerButton::Primary);
                next
            }
            6 => {
                wait!(self.back_asked(), "UI: no code: \"Go back\" asks first");
                whole(self, "UI: no code: that question is whole");
                self.ut_shoot("plain-back.png");
                self.ut_key(Key::Escape, Modifiers::NONE);
                next
            }
            7 => {
                wait!(!self.back_asked(), "UI: no code: Escape leaves it");
                self.be.emit(json!({"t": "approval", "sid": c, "reqId": "plain-ui", "toolId": "plain-ui", "tool": "bash", "input": {"command": "npm install left-pad"}, "cwd": dir.to_string_lossy(), "warn": [], "always": null, "never": null, "why": "this chat asks before every command", "plain": {"what": "Install the parts it needs", "hide": true, "said": ""}}));
                next
            }
            8 => {
                wait!(probe_rect("allow:plain-ui").is_some() && ut_still("plainmore:plain-ui"), "UI: no code: a card in everyday words");
                self.ut_check("UI: no code: it says what would happen and why it asks; the command waits behind a press", says("May it do this?") && says("Install the parts it needs") && says("Why it asks: this chat asks before every command.") && !says("left-pad") && probe_rect("plainbody:plain-ui").is_none(), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: no code: the card is whole");
                self.ut_shoot("plain-card.png");
                self.ut_click("plainmore:plain-ui", PointerButton::Primary);
                next
            }
            9 => {
                wait!(probe_rect("plainbody:plain-ui").is_some() && says("left-pad"), "UI: no code: \"Show the command\" shows all of it");
                self.ut_shoot("plain-card-open.png");
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "plain-ui", "allow": false, "decision": "block"}));
                // (one that deletes stands there openly)
                self.be.emit(json!({"t": "approval", "sid": c, "reqId": "plain-rm", "toolId": "plain-rm", "tool": "bash", "input": {"command": "rm -rf build"}, "cwd": dir.to_string_lossy(), "warn": ["It deletes files."], "always": null, "never": null, "why": "it deletes files", "plain": {"what": "Delete build", "hide": false, "said": "Clean up"}}));
                next
            }
            10 => {
                wait!(ut_still("deny:plain-rm") && probe_rect("plainbody:plain-rm").is_some(), "UI: no code: a command that deletes is shown at once");
                self.ut_check("UI: no code: with its warning, and the model's words as the model's", says("rm -rf build") && says("It deletes files.") && says("The model says: Clean up.") && probe_rect("plainmore:plain-rm").is_none(), format!("{:?}", cleantest::words(ctx)));
                self.ut_shoot("plain-card-delete.png");
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "plain-rm", "allow": false, "decision": "block"}));
                Some(PLAIN_STAGE + 33)
            }
            // ---- its one mode, and the question it asks (alone.rs)
            33 => {
                wait!(self.chosen().free == Freedom::Alone && says("Works by itself"), "UI: no code: the open chat works by itself");
                self.msg = "/permissions".into();
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_key(egui::Key::Enter, egui::Modifiers::NONE);
                next
            }
            34 => {
                wait!(says("Auto+") && ut_still("fly"), "UI: no code: only this mode and Auto+ are there to choose");
                self.ut_check("UI: no code: only this mode and Auto+ are there to choose", !says("Manual") && !cleantest::words(ctx).iter().any(|w| w == "Edits" || w == "Auto"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: no code: that choice is whole");
                self.ut_shoot("plain-modes.png");
                Some(PLAIN_STAGE + 36)
            }
            // (a picture is taken with the next frame: what it shows goes away only after that)
            36 => {
                self.pick.open = None;
                let q = json!({"what": "Send the finished work out (git push)", "hide": false, "said": "", "ask": "Put your work online?", "more": "It goes to github.com/anna/bakery. Other people may be able to see it there.", "yes": "Put it online", "no": "Not now"});
                self.be.emit(json!({"t": "approval", "sid": c, "reqId": "plain-ask", "toolId": "plain-ask", "tool": "bash", "input": {"command": "git push origin main"}, "cwd": dir.to_string_lossy(), "warn": [], "always": {"label": "git push"}, "never": null, "plain": q}));
                Some(PLAIN_STAGE + 35)
            }
            35 => {
                wait!(ut_still("allow:plain-ask") && probe_rect("deny:plain-ask").is_some(), "UI: no code: it asks before it goes online");
                self.ut_check("UI: no code: the question says what happens and so do its buttons, with the command in sight and no \"always\"", ["Put your work online?", "github.com/anna/bakery", "Put it online", "Not now", "git push origin main"].iter().all(|w| says(w)) && !says("Why it asks") && probe_rect("always:plain-ask").is_none() && probe_rect("plainbody:plain-ask").is_some(), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: no code: that question is whole");
                self.ut_shoot("plain-ask.png");
                Some(PLAIN_STAGE + 37)
            }
            37 => {
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "plain-ask", "allow": false, "decision": "block"}));
                self.open_dialog(false);
                Some(PLAIN_STAGE + 11)
            }
            // ---- a project out of one question
            11 => {
                wait!(probe_rect("np:wish").is_some() && ut_still("np:more"), "UI: no code: a new project begins with one question");
                self.ut_check("UI: no code: nothing about folders or models is asked", says("What do you want to make?") && !says("Folder"), format!("{:?}", cleantest::words(ctx)));
                self.ut_click("np:more", PointerButton::Primary);
                next
            }
            12 => {
                wait!(probe_rect("np:wish").is_none() && says("Folder") && ut_still("np:browse"), "UI: no code: \"More choices\" leads to all of them");
                whole(self, "UI: a new project: the dialog is whole");
                self.ut_shoot("project-browse.png");
                // (the system's own window cannot be pressed here: what it gives back is put in)
                self.folder_picked(true, Ok(json!(dir.to_string_lossy())));
                self.ut_check("UI: a new project: a folder chosen in the system's window stands in the box", self.pj.dlg.as_ref().is_some_and(|d| Path::new(&d.folder) == dir), String::new());
                self.pj.dlg = None;
                self.open_dialog(false);
                next
            }
            13 => {
                wait!(ut_still("np:wish"), "UI: no code: and the question is there again the next time");
                self.ut_click("np:wish", PointerButton::Primary);
                self.ut_text("I want to make a website for my bakery");
                next
            }
            14 => {
                wait!(self.pj.dlg.as_ref().is_some_and(|d| d.wish.contains("bakery")) && ut_still("np:start"), "UI: no code: the wish is written");
                whole(self, "UI: no code: the question is whole");
                self.ut_shoot("plain-project.png");
                next
            }
            15 => {
                self.ut_click("np:start", PointerButton::Primary);
                next
            }
            16 => {
                let row = self.cur_row().cloned().unwrap_or_default();
                wait!(self.pj.dlg.is_none() && row["project"].is_string() && self.cur.as_deref() != Some(c.as_str()), "UI: no code: Start leads into the project's chat");
                let p = str_of(&row, "project").to_string();
                *MADE.lock().unwrap() = (c.clone(), str_of(&row, "id").to_string(), p.clone());
                let v = self.be.project_get(&p).unwrap_or_default();
                self.ut_check("UI: no code: the project has its folder, its team and its name", v["name"] == json!("Website for my bakery") && crate::autoteam::on(&v) && v["auto"]["aim"] == json!("good") && v["roster"].as_array().is_some_and(|l| l.len() == if v["architect"]["provider"] == json!("local") { 2 } else { 0 }) && Path::new(str_of(&v, "folder")).join(".git").exists(), json!([v["name"], v["architect"], v["auto"], v["roster"]]).to_string());
                next
            }
            17 => {
                // (the box glides down from the start page: looked at once it stands still)
                wait!(says("website for my bakery") && self.be.chat_history(&ps).is_ok_and(|h| h["streaming"] == json!(false)) && ut_still("send"), "UI: no code: the wish is its first message");
                whole(self, "UI: no code: the project's chat is whole");
                self.ut_shoot("plain-wish.png");
                self.start_page();
                self.tour_test_first();
                next
            }
            // ---- the first start
            18 => {
                wait!(probe_rect("tour:no").is_some() && ut_still("tour:nocode"), "UI: no code: the question of the first start has the tick");
                whole(self, "UI: no code: that question is whole too");
                self.ut_shoot("plain-first.png");
                self.ut_click("tour:nocode", PointerButton::Primary);
                next
            }
            19 => {
                self.ut_click("tour:no", PointerButton::Primary);
                next
            }
            20 => {
                wait!(!self.nocode && !self.be.nocode_all(), "UI: no code: unticked there, it is off");
                self.ut_check("UI: no code: off, a new chat begins as the owner set it", self.chosen().free == self.free_all, format!("{:?}", self.free_all));
                self.select(&c);
                next
            }
            21 => {
                wait!(probe_rect("saved:open").is_none() && !says("Saved") && says("file changed"), "UI: no code: off, the chat is as it always was");
                self.connect_open();
                next
            }
            // ---- the steps for registering a service
            22 => {
                if probe_rect("connect:new:slack").is_none() {
                    scroll_to("connect:new:slack", egui::Align::Center);
                }
                wait!(ut_still("connect:new:slack"), "UI: connectors: Slack stands in the list");
                self.ut_click("connect:new:slack", PointerButton::Primary);
                next
            }
            23 => {
                wait!(says("that are registered there") && says("Create New App"), "UI: connectors: a service that must be registered first says how, step by step");
                whole(self, "UI: connectors: the steps are whole");
                self.ut_shoot("connect-steps.png");
                if probe_rect("connect:copy:2").is_none() {
                    scroll_to("connect:copy:2", egui::Align::Center);
                }
                next
            }
            24 => {
                wait!(ut_still("connect:copy:2"), "UI: connectors: what has to be pasted there can be copied");
                self.ut_click("connect:copy:2", PointerButton::Primary);
                next
            }
            25 => {
                wait!(self.toast_good == "Copied." && self.toast.as_ref().is_some_and(|t| t.0 == "Copied."), "UI: connectors: copied, it says so");
                self.start_page();
                self.folder.clear();
                self.pick.open = Some(crate::ui::pickui::Fly::Where);
                next
            }
            // ---- a folder for the next chat
            26 => {
                wait!(ut_still("folder:browse"), "UI: a chat in a folder: \"Browse\" stands beside the box");
                whole(self, "UI: a chat in a folder: that panel is whole");
                self.ut_shoot("folder-browse.png");
                self.folder_picked(false, Ok(Value::Null));
                let none = self.folder.is_empty() && self.pick.open.is_some();
                self.folder_picked(false, Ok(json!(dir.to_string_lossy())));
                self.ut_check("UI: a chat in a folder: closed without a choice nothing changes", none, String::new());
                next
            }
            27 => {
                wait!(self.pick.open.is_none() && Path::new(&self.folder) == dir && says("plain-ui"), "UI: a chat in a folder: the chosen one is where the next chat works");
                self.folder.clear();
                next
            }
            // a weave of a chat without a project is found without that chat
            28 => {
                let ask = json!({"title": "The plan of the bakery", "about": "What comes next", "content": "## Next\n\nThe **oven** first."});
                self.select(&c);
                let r = self.be.chat_send(&c, &format!("Show it\n@call show_page {}\n@say There it is.", ask), &[]);
                self.ut_check("UI: all weaves: (setup) a chat makes one", r.is_ok(), format!("{:?}", r));
                next
            }
            29 => {
                wait!(cur_conv(self).is_some_and(|c| !c.working) && ut_still("pagecard:The plan of the bakery"), "UI: all weaves: its card stands in the chat");
                self.start_page();
                self.pick.open = Some(Fly::Foot);
                next
            }
            30 => {
                wait!(ut_still("weavesbtn"), "UI: all weaves: they stand under More");
                self.ut_shoot("weaves-more.png");
                self.ut_click("weavesbtn", PointerButton::Primary);
                next
            }
            31 => {
                let i = self.weaves.list.iter().flatten().position(|x| str_of(x, "title") == "The plan of the bakery").unwrap_or(0);
                wait!(says("The plan of the bakery") && ut_still(&format!("weave:{}", i)), "UI: all weaves: the list has the one of a chat without a project");
                whole(self, "UI: all weaves: the page is whole");
                self.ut_shoot("weaves.png");
                self.ut_click(&format!("weave:{}", i), PointerButton::Primary);
                next
            }
            32 => {
                wait!(says("oven") && says("Back to the chat") && self.cur.as_deref() == Some(c.as_str()), "UI: all weaves: a press opens it where it was made");
                self.ut_check("UI: all weaves: a press opens it where it was made", self.alert.is_none(), format!("{:?}", self.alert));
                // (33 to 35 were already, after 10)
                Some(PLAIN_STAGE + 49)
            }
            38..=48 => Some(PLAIN_STAGE + 49),
            _ => {
                let _ = self.be.mind_set("nocode", &json!(false));
                self.tour_test_no();
                self.pj.dlg = None;
                for x in [&c, &ps] {
                    let _ = self.be.session_delete(x, true);
                }
                if !pid.is_empty() {
                    let _ = self.be.project_delete(&pid);
                }
                self.alert = None;
                self.start_page();
                Some(end)
            }
        }
    }
}
