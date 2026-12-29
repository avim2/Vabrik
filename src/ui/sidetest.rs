// UI test: two things side by side (besideui.rs), the skills on the Notes page (skillui.rs) and the Plugins page (plugui.rs), as a person uses
// them. No model answers anything here.
use super::*;
use crate::selftest::service_t::{Fake, KEY};
pub(super) const SIDE_STAGE: u32 = 1700;
static STAND_IN: std::sync::OnceLock<Fake> = std::sync::OnceLock::new();
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SERVICE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static CHATS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

impl App {
    pub(super) fn ut_side(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == SIDE_STAGE.to_string());
        let end = if only { END_STAGE } else { nocodetest::PLAIN_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 23.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-side-{}.png", stage));
                    }
                    if el > 25.0 {
                        let more = format!("timed out at stage {}: cur {:?} msg {:?} toast {:?} alert {:?}", stage, self.cur, self.msg, self.toast, self.alert);
                        self.ut_check($name, false, more);
                        self.alert = None;
                        self.beside_close();
                        self.start_page();
                        return Some(end);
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
        let dir = PathBuf::from(&self.ut.as_ref().unwrap().proj).with_file_name("side-ui");
        let chats = CHATS.lock().unwrap().clone();
        let (a, b) = (chats.first().cloned().unwrap_or_default(), chats.get(1).cloned().unwrap_or_default());
        let skill = |s: &App, n: &str| s.be.skills_view(None)["list"].as_array().into_iter().flatten().find(|x| x["name"] == json!(n)).cloned();
        match stage - SIDE_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                let fake = STAND_IN.get_or_init(Fake::start);
                let _ = (std::fs::remove_dir_all(&dir), std::fs::create_dir_all(dir.join("plugin").join("skills").join("dig")), std::fs::create_dir_all(dir.join("plugin").join("hooks")));
                let _ = std::fs::write(dir.join("plugin").join("vabrik-plugin.json"), r#"{"name": "garden-ui", "version": "1.2", "author": "Somebody", "description": "For everything that grows"}"#);
                let _ = std::fs::write(dir.join("plugin").join("skills").join("dig").join("SKILL.md"), "---\nname: dig-ui\ndescription: When a hole is needed\n---\nDig.");
                let _ = std::fs::write(dir.join("plugin").join("hooks").join("hooks.json"), r#"{"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "node \"${CLAUDE_PLUGIN_ROOT}/check.mjs\""}]}]}}"#);
                let mut v = json!({"id": "", "known": "", "name": "Stand-in", "base": format!("http://127.0.0.1:{}/v1", fake.port), "api": "openai-completions"});
                let looked = self.be.service_look(&v, KEY).unwrap_or_default();
                v["limit"] = json!(5.0);
                v["models"] = json!(looked["models"].as_array().into_iter().flatten().filter(|m| m["id"] == json!("deep-1")).collect::<Vec<_>>());
                let sv = self.be.service_keep(&v, KEY).unwrap_or_default();
                let m = json!({"provider": "service", "id": format!("{}/deep-1", sv)});
                *SERVICE.lock().unwrap() = sv;
                let mut l = vec![];
                for n in ["The left one", "The right one"] {
                    if let Ok(id) = self.be.chat_new(None, Some(&dir.to_string_lossy()), Some(&m), None, None) {
                        // (a chat stands in the list once something was said in it)
                        let _ = self.be.chat_send(&id, &format!("This is {}", n), &[]);
                        self.be.session_rename(&id, n);
                        l.push(id);
                    }
                }
                self.ut_check("UI: (setup) two chats to put side by side", l.len() == 2, format!("{:?}", l));
                if l.len() < 2 {
                    return Some(end);
                }
                *CHATS.lock().unwrap() = l.clone();
                self.be.push_sessions();
                self.select(&l[0]);
                next
            }
            1 => {
                let k = format!("row:{}", b);
                if probe_rect(&k).is_none() {
                    scroll_to(&k, egui::Align::Center);
                }
                wait!(ut_still(&k) && self.convs.contains_key(&a), "UI: side by side: both chats stand in the list");
                self.ut_click(&k, PointerButton::Secondary);
                next
            }
            2 => {
                wait!(ut_still("menu:beside"), "UI: side by side: a chat's menu has \"Open beside\"");
                self.ut_click("menu:beside", PointerButton::Primary);
                next
            }
            3 => {
                wait!(ut_still("beside:box") && self.convs.contains_key(&b) && probe_rect("composer").is_some(), "UI: side by side: the second chat stands beside the first");
                let (l, r) = (probe_rect("composer").unwrap(), probe_rect("beside").unwrap_or(Rect::NOTHING));
                self.ut_check("UI: side by side: the open chat keeps the message box and its place at the left", self.cur.as_deref() == Some(a.as_str()) && l.right() < r.left(), format!("{:?} {:?} {:?}", self.cur, l, r));
                whole(self, "UI: side by side: both halves are whole");
                self.ut_shoot("beside.png");
                next
            }
            4 => {
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("written at the left");
                next
            }
            5 => {
                wait!(self.msg == "written at the left" && ut_still("beside:box"), "UI: side by side: something is written in the first");
                self.ut_click("beside:box", PointerButton::Primary);
                next
            }
            6 => {
                wait!(self.cur.as_deref() == Some(b.as_str()) && self.msg.is_empty() && ut_still("beside:box"), "UI: side by side: a click into the other half makes it the one to write in");
                let (l, r) = (probe_rect("beside").unwrap_or(Rect::NOTHING), probe_rect("composer").unwrap_or(Rect::NOTHING));
                let new = self.sessions.iter().filter(|r| (r["id"] == json!(a) || r["id"] == json!(b)) && r["unread"].is_object()).count();
                self.ut_check("UI: side by side: what stands in either half counts as read", new == 0, new.to_string());
                self.ut_check("UI: side by side: each stays where it is", l.right() < r.left(), format!("{:?} {:?}", l, r));
                self.ut_shoot("beside-right.png");
                next
            }
            7 => {
                self.ut_key(Key::F6, Modifiers::NONE);
                next
            }
            8 => {
                wait!(self.cur.as_deref() == Some(a.as_str()) && self.msg == "written at the left", "UI: side by side: F6 goes back, and what was written is still there");
                self.msg.clear();
                // the other one is at work in the same folder
                next
            }
            9 => {
                for r in self.sessions.iter_mut().filter(|r| r["id"] == json!(b)) {
                    r["status"] = json!("working");
                }
                wait!(ut_still("also:copy") && probe_rect("also:show").is_none(), "UI: side by side: another chat at work in the same folder is named over the box");
                whole(self, "UI: side by side: that line is whole");
                self.ut_shoot("beside-also.png");
                Some(SIDE_STAGE + 40)
            }
            // (a window that has room for one only)
            40 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(860.0, 600.0)));
                next
            }
            41 => {
                wait!(ctx.content_rect().width() < 900.0 && probe_rect("beside").is_none(), "UI: side by side: in a narrow window one of them is shown");
                self.toast = None;
                self.beside_open(Some(&b), None);
                next
            }
            42 => {
                wait!(self.toast.as_ref().is_some_and(|t| t.0.contains("too narrow")), "UI: side by side: opened in a narrow window, it says why the other one is not seen");
                next
            }
            43 => {
                whole(self, "UI: side by side: that is whole in a narrow window");
                self.ut_shoot("beside-narrow.png");
                next
            }
            44 => {
                self.ut_key(Key::F6, Modifiers::NONE);
                next
            }
            45 => {
                wait!(self.cur.as_deref() == Some(b.as_str()), "UI: side by side: there F6 shows the other one");
                self.ut_key(Key::F6, Modifiers::NONE);
                next
            }
            46 => {
                wait!(self.cur.as_deref() == Some(a.as_str()), "UI: side by side: and goes back");
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                next
            }
            47 => {
                wait!(probe_rect("beside").is_some() && self.cur.as_deref() == Some(a.as_str()), "UI: side by side: with room for both, both are there again");
                Some(SIDE_STAGE + 10)
            }
            10 => {
                wait!(ut_still("beside:close"), "UI: side by side: the second half can be closed");
                self.ut_click("beside:close", PointerButton::Primary);
                next
            }
            11 => {
                wait!(self.beside.is_none() && self.cur.as_deref() == Some(a.as_str()) && probe_rect("beside").is_none(), "UI: side by side: closed, the open chat has all the room");
                self.be.push_sessions();
                self.notes_open(2);
                next
            }
            12 => {
                wait!(ut_still("skills:new"), "UI: skills: the Notes page has a part for them");
                self.ut_click("skills:new", PointerButton::Primary);
                next
            }
            13 => {
                wait!(ut_still("skills:form:name"), "UI: skills: a form for a new one");
                self.ut_click("skills:form:name", PointerButton::Primary);
                self.ut_text("Release notes");
                next
            }
            14 => {
                wait!(ut_still("skills:form:about"), "UI: skills: its name is written");
                self.ut_click("skills:form:about", PointerButton::Primary);
                self.ut_text("Writing the notes for a new version");
                next
            }
            15 => {
                wait!(ut_still("skills:form:text"), "UI: skills: and what it is for");
                self.ut_click("skills:form:text", PointerButton::Primary);
                self.ut_text("Read the commits. Write one short line for each.");
                next
            }
            16 => {
                if probe_rect("skills:save").is_none() {
                    scroll_to("skills:save", egui::Align::Max);
                }
                wait!(ut_still("skills:save"), "UI: skills: and its instructions");
                whole(self, "UI: skills: the form is whole");
                self.ut_shoot("skill-form.png");
                next
            }
            17 => {
                self.ut_click("skills:save", PointerButton::Primary);
                next
            }
            18 => {
                if probe_rect("skills:on:release-notes").is_none() {
                    scroll_to("skills:on:release-notes", egui::Align::Center);
                }
                wait!(skill(self, "release-notes").is_some_and(|s| s["on"] == json!(true)) && ut_still("skills:on:release-notes"), "UI: skills: saved, it stands in the list, and models find it by themselves");
                whole(self, "UI: skills: the list is whole");
                self.ut_shoot("skills.png");
                next
            }
            19 => {
                self.ut_click("skills:on:release-notes", PointerButton::Primary);
                next
            }
            20 => {
                wait!(skill(self, "release-notes").is_some_and(|s| s["on"] == json!(false)) && ut_still("skills:drop:release-notes"), "UI: skills: a switch keeps models from finding it by themselves");
                self.ut_click("skills:drop:release-notes", PointerButton::Primary);
                next
            }
            21 => {
                wait!(cleantest::words(ctx).iter().any(|w| w == "Delete for good") && ut_still("skills:drop:release-notes"), "UI: skills: deleting asks once more");
                self.ut_click("skills:drop:release-notes", PointerButton::Primary);
                next
            }
            22 => {
                wait!(skill(self, "release-notes").is_none() && probe_rect("skills:release-notes").is_none(), "UI: skills: then it is gone");
                // a model wants to save one
                self.select(&a);
                let input = json!({"question": "cut-roses: When roses are cut\n\nCut above a bud.\nUse sharp scissors.", "name": "cut-roses", "changes": false});
                self.be.emit(json!({"t": "approval", "sid": a, "reqId": "own-skill-ui", "toolId": "own-skill-ui", "tool": "skill", "input": input, "cwd": dir.to_string_lossy(), "warn": [], "always": null, "never": "Vabrik asks each time."}));
                next
            }
            23 => {
                wait!(probe_rect("approvalskill:own-skill-ui").is_some() && ut_still("allow:own-skill-ui"), "UI: skills: a card shows the whole skill before it is saved");
                whole(self, "UI: skills: the card is whole");
                self.ut_shoot("skill-card.png");
                next
            }
            24 => {
                self.be.emit(json!({"t": "approval_done", "sid": a, "reqId": "own-skill-ui", "allow": false, "decision": "block"}));
                self.plug_open();
                next
            }
            25 => {
                wait!(ut_still("plug:at"), "UI: plugins: the page asks where one is");
                whole(self, "UI: plugins: the empty page is whole");
                self.ut_click("plug:at", PointerButton::Primary);
                self.ut_text(&dir.join("plugin").to_string_lossy());
                next
            }
            26 => {
                wait!(ut_still("plug:add"), "UI: plugins: its folder is written");
                self.ut_click("plug:add", PointerButton::Primary);
                next
            }
            27 => {
                if probe_rect("plug:hook:garden-ui:0").is_none() {
                    scroll_to("plug:hook:garden-ui:0", egui::Align::Max);
                }
                wait!(ut_still("plug:hook:garden-ui:0"), "UI: plugins: added, each piece of it stands there");
                self.ut_check("UI: plugins: its skill can be used, its hook does not run", skill(self, "dig-ui").is_some() && self.be.hooks_view(None)["list"].as_array().is_none_or(|l| l.iter().all(|h| h["from"]["plugin"].is_null())), String::new());
                whole(self, "UI: plugins: a plugin is whole");
                self.ut_shoot("plugin.png");
                next
            }
            28 => {
                self.ut_click("plug:hook:garden-ui:0", PointerButton::Primary);
                next
            }
            29 => {
                let on = self.be.hooks_view(None)["list"].as_array().is_some_and(|l| l.iter().any(|h| h["from"]["name"] == json!("garden-ui") && h["on"] == json!(true)));
                if probe_rect("plug:drop:garden-ui").is_none() {
                    scroll_to("plug:drop:garden-ui", egui::Align::Center);
                }
                wait!(on && ut_still("plug:drop:garden-ui"), "UI: plugins: \"Use this one\" switches that hook on");
                self.ut_click("plug:drop:garden-ui", PointerButton::Primary);
                next
            }
            30 => {
                wait!(cleantest::words(ctx).iter().any(|w| w == "Remove for good") && ut_still("plug:drop:garden-ui"), "UI: plugins: removing asks once more");
                self.ut_click("plug:drop:garden-ui", PointerButton::Primary);
                next
            }
            31 => {
                let none = self.be.hooks_view(None)["list"].as_array().is_none_or(|l| l.iter().all(|h| h["from"]["plugin"].is_null()));
                wait!(self.be.plugins_view()["list"].as_array().is_some_and(Vec::is_empty) && none && skill(self, "dig-ui").is_none(), "UI: plugins: removed, its skill and its hook are gone");
                next
            }
            _ => {
                for c in &chats {
                    let _ = self.be.session_delete(c, true);
                }
                let sv = SERVICE.lock().unwrap().clone();
                let _ = self.be.service_remove(&sv);
                self.start_page();
                Some(end)
            }
        }
    }
}
