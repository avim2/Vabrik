// UI test: the page "Use this PC" (screenui.rs), its cards in a chat and the command. The programs and the sign-in here are made up; the
// work itself is tested by the function part SCREEN, on a desktop of its own.
use super::*;
pub(super) const PC_STAGE: u32 = 1800;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static CHAT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

impl App {
    pub(super) fn ut_pcuse(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == PC_STAGE.to_string());
        let end = if only { END_STAGE } else { cloudtest::CLOUD_STAGE };
        const LAST: u32 = PC_STAGE + 49;
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 18.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-pcuse-{}.png", stage));
                    }
                    if el > 20.0 {
                        self.ut_check($name, false, format!("timed out at stage {}: alert {:?} words {:?}", stage, self.alert, cleantest::words(ctx)));
                        return Some(LAST);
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
        let c = CHAT.lock().unwrap().clone();
        let card = |a: &App, id: &str, input: Value| a.be.emit(json!({"t": "approval", "sid": c, "reqId": id, "toolId": id, "tool": "screen", "input": input, "cwd": ""}));
        match stage - PC_STAGE {
            0 => {
                // (programs: Windows only. Websites have their switch everywhere)
                if !cfg!(windows) {
                    self.set_open("permissions");
                    return Some(PC_STAGE + 17);
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                // (a desktop of its own that holds nothing: no title of a window that is open here gets into a test)
                #[cfg(windows)]
                {
                    *self.be.screen.test.lock().unwrap() = Some(crate::selftest::screen_t::empty());
                }
                self.start_page();
                let r = self.be.command(None, None, "/screen");
                self.ut_check("UI: use this PC: /screen leads to its page", r.as_ref().is_ok_and(|v| v["go"] == json!("screen")), format!("{:?}", r));
                self.set_open("permissions");
                next
            }
            1 => {
                wait!(ut_still("pcuse:on") && says("Programs on this PC"), "UI: use this PC: the page opens");
                self.ut_check("UI: use this PC: it is off at first", self.be.screen_view()["on"] == json!(false), String::new());
                whole(self, "UI: use this PC: the page is whole");
                self.ut_shoot("pcuse.png");
                self.ut_click("pcuse:on", PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.be.screen_view()["on"] == json!(true) && ut_still("pcuse:more"), "UI: use this PC: one press switches it on");
                self.ut_click("pcuse:more", PointerButton::Primary);
                Some(PC_STAGE + 24)
            }
            24 => {
                wait!(ut_still("pcuse:add") && says("When it asks you"), "UI: use this PC: when it asks and saved sign-ins have a page of their own");
                whole(self, "UI: use this PC: that page is whole");
                self.ut_shoot("pcuse-more.png");
                self.ut_click("pcuse:add", PointerButton::Primary);
                Some(PC_STAGE + 3)
            }
            3 => {
                wait!(says("No program is open that this can be saved for"), "UI: use this PC: a sign-in needs a program that is open");
                self.screen.programs = Some(vec![json!({"path": r"C:\Programs\Shop\1.2.0\shop.exe", "name": "Shop", "title": "Shop: orders"}), json!({"path": r"C:\Programs\Post\post.exe", "name": "Post", "title": "Post"})]);
                next
            }
            4 => {
                wait!(ut_still("pcuse:prog:0"), "UI: use this PC: the programs to choose from");
                self.ut_click("pcuse:prog:0", PointerButton::Primary);
                self.screen.name = "anna@example.com".into();
                self.screen.pass = "made-up-1".into();
                next
            }
            5 => {
                wait!(self.screen.of == Some(0) && ut_still("pcuse:save"), "UI: use this PC: one is chosen");
                self.ut_check("UI: use this PC: the password is not to be read", !says("made-up-1"), String::new());
                whole(self, "UI: use this PC: a new sign-in is whole");
                self.ut_shoot("pcuse-signin.png");
                self.ut_click("pcuse:save", PointerButton::Primary);
                next
            }
            6 => {
                wait!(says("Shop: anna@example.com") && self.screen.pass.is_empty() && ut_still("pcuse:drop:0"), "UI: use this PC: it is saved, and its name is shown");
                self.ut_click("pcuse:drop:0", PointerButton::Primary);
                next
            }
            7 => {
                wait!(says("Yes, remove it") && ut_still("pcuse:drop:0"), "UI: use this PC: removing it asks once more");
                self.ut_click("pcuse:drop:0", PointerButton::Primary);
                next
            }
            8 => {
                wait!(says("None yet.") && self.be.screen_view()["keys"].as_array().is_some_and(|l| l.is_empty()), "UI: use this PC: and then it is gone");
                match self.be.session_new(None, None) {
                    Ok(v) => {
                        *CHAT.lock().unwrap() = str_of(&v, "id").to_string();
                        self.be.push_sessions();
                        self.select(str_of(&v, "id"));
                        next
                    }
                    Err(e) => {
                        self.ut_check("UI: use this PC: (setup) a chat", false, e);
                        Some(LAST)
                    }
                }
            }
            // ---- the cards
            9 => {
                wait!(self.cur.as_deref() == Some(c.as_str()) && self.convs.contains_key(&c), "UI: use this PC: (setup) the chat is open");
                let steps = "1. Go to \"Letter\"\n2. Write \"Dear Anna\" in \"Text\"\n3. Press \"Save\"";
                card(self, "pc-steps", json!({"kind": "steps", "app": "Word", "what": "Go on in Word (\"Letter\")", "body": steps, "question": steps}));
                next
            }
            10 => {
                wait!(ut_still("allow:pc-steps"), "UI: use this PC: the card for the steps");
                self.ut_check("UI: use this PC: it shows every step", says("Let it do these steps?") && says("Dear Anna") && says("Press \"Save\""), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: use this PC: that card is whole");
                self.ut_shoot("pcuse-steps.png");
                next
            }
            11 => {
                wait!(ut_still("allow:pc-steps"), "UI: use this PC: that card is still there");
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "pc-steps", "allow": false, "decision": "block"}));
                card(self, "pc-program", json!({"kind": "program", "app": "Word", "what": "Work in Word (\"Letter\")", "body": "It reads its windows, presses and writes there, until this chat ends. What stands in its windows goes to the maker of this chat's model.", "question": "Work in Word?"}));
                next
            }
            12 => {
                wait!(ut_still("allow:pc-program"), "UI: use this PC: the card for a program");
                self.ut_check("UI: use this PC: it names the program, and where its words go", says("Let it work in Word?") && says("goes to the maker"), format!("{:?}", cleantest::words(ctx)));
                self.ut_shoot("pcuse-program.png");
                next
            }
            13 => {
                wait!(ut_still("allow:pc-program"), "UI: use this PC: that card is still there");
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "pc-program", "allow": false, "decision": "block"}));
                card(self, "pc-last", json!({"kind": "last", "app": "Outlook", "what": "Press \"Send\" in Outlook (\"Message\")", "body": "This sends something.", "question": "Press \"Send\" in Outlook?"}));
                next
            }
            14 => {
                wait!(ut_still("allow:pc-last"), "UI: use this PC: the card for something that is sent");
                self.ut_check("UI: use this PC: it names the button", says("Let it do this in Outlook?") && says("Press \"Send\""), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: use this PC: the card for sending is whole");
                self.ut_shoot("pcuse-send.png");
                next
            }
            15 => {
                wait!(ut_still("allow:pc-last"), "UI: use this PC: that card is still there");
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "pc-last", "allow": false, "decision": "block"}));
                self.set_open("permissions");
                next
            }
            16 => {
                wait!(ut_still("pcuse:on"), "UI: use this PC: the page again");
                self.ut_click("pcuse:on", PointerButton::Primary);
                next
            }
            17 => {
                wait!(self.be.screen_view()["on"] == json!(false) && ut_still("pcuse:web"), "UI: use this PC: and one press switches it off");
                self.ut_check("UI: websites: off at first, with a switch of their own", self.be.screen_view()["web"] == json!(false) && says("Websites"), String::new());
                self.ut_click("pcuse:web", PointerButton::Primary);
                next
            }
            18 => {
                if crate::os::find_browser().is_none() {
                    wait!(says("This needs Microsoft Edge or Google Chrome"), "UI: websites: without a browser the switch says what it needs");
                    self.ut_check("UI: websites: and it stays off", self.be.screen_view()["web"] == json!(false), String::new());
                    whole(self, "UI: websites: the page is whole");
                    self.ut_shoot("pcuse-web.png");
                    return Some(LAST);
                }
                wait!(self.be.screen_view()["web"] == json!(true) && ut_still("pcuse:web"), "UI: websites: one press switches them on");
                self.ut_check("UI: websites: the programs stay off", self.be.screen_view()["on"] == json!(false), String::new());
                whole(self, "UI: websites: the page is whole");
                self.ut_shoot("pcuse-web.png");
                if c.is_empty() {
                    return Some(LAST);
                }
                card(self, "pc-site", json!({"kind": "program", "app": "example.com", "what": "Use the website example.com", "body": "It opens pages there, presses and writes, until this chat ends or you stop it.\n\nhttps://example.com/", "question": "Use the website example.com?"}));
                next
            }
            19 => {
                self.ut_click("pcuse:web", PointerButton::Primary);
                next
            }
            20 => {
                wait!(self.be.screen_view()["web"] == json!(false), "UI: websites: and one press switches them off");
                self.select(&c);
                next
            }
            21 => {
                wait!(ut_still("allow:pc-site"), "UI: websites: the card for a site");
                self.ut_check("UI: websites: it names the site", says("Let it work in example.com?") && says("https://example.com/"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: websites: that card is whole");
                self.ut_shoot("pcuse-site.png");
                next
            }
            22 => {
                wait!(ut_still("allow:pc-site"), "UI: websites: that card is still there");
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "pc-site", "allow": false, "decision": "block"}));
                Some(LAST)
            }
            _ => {
                let _ = self.be.screen_set(false);
                let _ = self.be.web_set(false);
                if !c.is_empty() {
                    let _ = self.be.session_delete(&c, true);
                }
                *self.be.screen.test.lock().unwrap() = None;
                self.alert = None;
                self.start_page();
                Some(end)
            }
        }
    }
}
