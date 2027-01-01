// UI test: pictures of the four screens the owner sees most (start, a chat with tools, the model panel, a project page), at
// the usual and the smallest window size, dark and in two light looks. The chat is made of the events the backend sends.
use super::super::look::{Look, PALETTES};
use super::*;
pub(super) const SIMPLE_STAGE: u32 = 860;
/// width, height, palette, light, its word in the picture's name
const LOOKS: [(f32, f32, &str, bool, &str); 5] = [
    (1280.0, 800.0, "vabrik", false, "1280-dark"),
    (640.0, 420.0, "vabrik", false, "640-dark"),
    (640.0, 420.0, "vabrik", true, "640-light"),
    (1280.0, 800.0, "vabrik", true, "1280-light"),
    (1280.0, 800.0, "yuzu-grove", true, "1280-yuzu"),
];
const SCREENS: [&str; 4] = ["start", "chat", "panel", "project"];

/// the start page in every look that matters, bare and with a card that waits
const STARTS: [(&str, bool, &str); 3] = [("kyoto-dusk", false, "kyoto"), ("yuzu-grove", true, "yuzu"), ("vabrik", false, "first")];
const SIZES: [(f32, f32, &str); 2] = [(1180.0, 800.0, "1180"), (640.0, 420.0, "640")];

/// a picture that looks like a screen: a few areas on a light ground
fn demo_picture(p: &std::path::Path) {
    let (w, h) = (960u32, 600u32);
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let c = if x < 220 {
                [31, 45, 41]
            } else if y < 70 {
                [226, 222, 208]
            } else if (320..860).contains(&x) && (140..260).contains(&y) {
                [94, 157, 184]
            } else if (320..700).contains(&x) && y > 300 && (y / 26) % 2 == 0 && y < 520 {
                [180, 178, 166]
            } else {
                [243, 240, 230]
            };
            let i = ((y * w + x) * 4) as usize;
            rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
        }
    }
    let _ = crate::media::save_png(&crate::media::Pix { w, h, rgba }, p);
}

/// a chat as the backend tells it: a question with a picture, thinking, seven tools, an answer, a page, a card that waits
pub(super) fn demo_events(files: Value) -> Vec<Value> {
    let tool = |id: &str, name: &str, args: Value, out: &str| {
        [json!({"t": "toolcall", "id": id, "name": name, "args": args}), json!({"t": "tool_start", "id": id, "name": name, "args": args}), json!({"t": "tool_end", "id": id, "text": out, "isError": false})]
    };
    let mut v = vec![
        json!({"t": "working", "on": true}),
        json!({"t": "user", "text": "The start page has too many buttons. Can you make it quieter?", "files": files}),
        json!({"t": "msg_start"}),
        json!({"t": "delta", "kind": "thinking", "idx": 0, "delta": "The page shows eleven buttons. Most of them could wait behind one menu.\nI will read the page and its styles first."}),
        json!({"t": "delta", "kind": "text", "idx": 1, "delta": "I'll look at the page and its styles first."}),
    ];
    v.extend(tool("d1", "read", json!({"path": "src/start.html"}), "<main>…</main>"));
    v.extend(tool("d2", "read", json!({"path": "src/start.css"}), "main { … }"));
    v.extend(tool("d3", "read", json!({"path": "src/menu.js"}), "export const menu = …"));
    v.push(json!({"t": "msg_end", "stopReason": "toolUse"}));
    v.push(json!({"t": "msg_start"}));
    v.push(json!({"t": "delta", "kind": "thinking", "idx": 0, "delta": "Three groups, one menu."}));
    v.extend(tool("d4", "edit", json!({"path": "src/start.html", "oldText": "<button>Export</button>", "newText": ""}), "ok"));
    v.extend(tool("d5", "run_tests", json!({}), "42 passed, 0 failed"));
    v.extend(tool("d6", "publish_page", json!({"title": "Start page, before and after", "content": "<!doctype html><h1>Before and after</h1>"}), "Published \"Start page, before and after\", version 2. The owner reads it on the project's Pages."));
    v.push(json!({"t": "msg_end", "stopReason": "toolUse"}));
    v.push(json!({"t": "msg_start"}));
    v.push(json!({"t": "delta", "kind": "text", "idx": 0, "delta": "Done. The page now has **one main button**, and everything else sits behind a menu:\n\n- *New chat* stays where it was\n- Export, print and share moved into the menu\n- The search is one line at the top\n\nAll 42 tests pass."}));
    v.push(json!({"t": "msg_end", "stopReason": "stop", "tps": 48.0}));
    v.push(json!({"t": "user", "text": "Good. Put it online."}));
    v.push(json!({"t": "msg_start"}));
    v.push(json!({"t": "delta", "kind": "text", "idx": 0, "delta": "This sends the new page to the web server."}));
    v.push(json!({"t": "toolcall", "id": "d7", "name": "bash", "args": {"command": "npm run deploy"}}));
    v.push(json!({"t": "approval", "reqId": "demo-req", "toolId": "d7", "tool": "bash", "input": {"command": "npm run deploy"}, "cwd": "D:\\work\\site", "warn": []}));
    v.push(json!({"t": "ctx", "tokens": 41000.0, "window": 131072.0}));
    v
}

impl App {
    /// opens one of SCREENS; the panel sits over a new chat
    fn ut_screen(&mut self, what: &str) {
        match what {
            "start" | "panel" => {
                self.cur = None;
                self.focus_msg = true;
            }
            "chat" => {
                let s = self.ut.as_ref().unwrap().tls.get("demo").cloned().unwrap_or_default();
                self.select(&s);
            }
            _ => {
                let p = self.ut.as_ref().unwrap().tls.get("demo-proj").cloned().unwrap_or_default();
                self.select(&p);
            }
        }
    }
    pub(super) fn ut_simple(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        self.ut_check($name, false, format!("timed out after {} s at stage {}", $secs, stage));
                        self.ut_shoot(&format!("fail-simple-{}.png", stage));
                        return Some(SIMPLE_STAGE + 30);
                    }
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        match stage - SIMPLE_STAGE {
            // a few chats with names, one of them with a card that waits, a project with two pages
            0 => {
                for (title, text) in [("Holiday plan for the summer", "Where to go in July"), ("A letter to the landlord", "Write it"), ("Why the router restarts", "TOOLBASH look at the log")] {
                    match self.be.session_new(None, None) {
                        Ok(v) => {
                            let id = str_of(&v, "id").to_string();
                            let _ = self.be.session_prompt(&id, text);
                            self.be.session_rename(&id, title);
                        }
                        Err(e) => self.ut_check("UI: (setup) a chat for the pictures", false, e),
                    }
                }
                let demo = self.be.session_new(None, None).map(|v| str_of(&v, "id").to_string());
                self.ut_check("UI: (setup) a chat with the loaded model for the pictures", demo.is_ok(), format!("{:?}", demo));
                let demo = demo.unwrap_or_default();
                self.be.session_rename(&demo, "A quieter start page");
                let folder = self.ut.as_ref().unwrap().proj2.clone();
                let had = self.pj.projects.iter().find(|p| p["folder"] == json!(folder)).map(|p| str_of(p, "id").to_string());
                let pid = had.unwrap_or_else(|| self.be.project_create("Corner shop website", &folder, &json!({"provider": "local", "id": "fake-endpoint"}), None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default());
                let tc = crate::arch::ToolCtx::lead(&self.be, &pid, &demo);
                for t in ["Opening hours, three ideas", "Start page, before and after"] {
                    let _ = self.be.run_tool_as(&tc, &json!({"tool": "publish_page", "title": t, "about": "Made to be looked at", "content": "<!doctype html><h1>One</h1>"}));
                }
                let dir = self.be.cfg.state_dir.join("simple-test");
                let _ = std::fs::create_dir_all(&dir);
                demo_picture(&dir.join("start-page.png"));
                let ut = self.ut.as_mut().unwrap();
                ut.tls.insert("demo".into(), demo.clone());
                ut.tls.insert("demo-proj".into(), pid);
                ut.look = 0;
                self.select(&demo);
                self.attach_files(vec![dir.join("start-page.png")]);
                next
            }
            1 => {
                let demo = self.ut.as_ref().unwrap().tls["demo"].clone();
                wait!(self.convs.contains_key(&demo) && self.att.chips.iter().any(|c| c.info.is_some()), 30.0, "UI: (setup) the chat of the pictures");
                let files: Vec<Value> = self.att.chips.iter().filter_map(|c| c.info.clone()).collect();
                self.att.chips.clear();
                let c = self.convs.get_mut(&demo).unwrap();
                for e in demo_events(json!(files)) {
                    c.apply(&e);
                }
                self.ut_check("UI: (setup) the chat of the pictures", true, String::new());
                if std::env::var("QD_UITEST_CLEAN_ONLY").as_deref() == Ok("1") {
                    return Some(cleantest::CLEAN_STAGE);
                }
                next
            }
            // the pictures: every look, every screen
            2 => {
                let n = self.ut.as_ref().unwrap().look;
                let (Some((w, h, pal, light, word)), screen) = (LOOKS.get(n / SCREENS.len()).copied(), SCREENS[n % SCREENS.len()]) else {
                    self.ut.as_mut().unwrap().look = 0;
                    return Some(SIMPLE_STAGE + 31);
                };
                if frames == 1 {
                    if n % SCREENS.len() == 0 {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                        self.look_set(ctx, Look { palette: PALETTES.iter().position(|p| p.id == pal).unwrap_or(0), light, tex: None, gradient: true });
                    }
                    self.pick.open = None;
                    self.ut_screen(screen);
                }
                if frames == 20 && screen == "panel" {
                    self.ut_click("pill", PointerButton::Primary);
                }
                if frames < 70 {
                    return None;
                }
                if frames == 70 {
                    self.ut_shoot(&format!("simple-{}-{}.png", screen, word));
                    return None;
                }
                if frames < 80 {
                    return None;
                }
                self.ut.as_mut().unwrap().look = n + 1;
                Some(stage)
            }
            3 => {
                self.look_set(ctx, Look::default());
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                self.pick.open = None;
                self.ut_screen("chat");
                next
            }
            // ---- the pill: one press opens it, a second one changes the effort or the model
            4 => {
                wait!(ctx.content_rect().width() > 1200.0 && ut_still("pill"), 15.0, "UI: the pill under the message box");
                self.ut_click("pill", PointerButton::Primary);
                next
            }
            5 => {
                wait!(ut_still("guardbox") && ["think:low", "think:high", "pick:local/fake-endpoint"].iter().all(|k| probe_rect(k).is_some()), 5.0, "UI: the pill opens one panel: efforts, models, a switch");
                let all = ["think:low", "think:high", "pick:local/fake-endpoint", "guardbox"].map(|k| probe_rect(k).unwrap());
                let (top, scr) = (probe_rect("pill").unwrap().top(), ctx.content_rect());
                self.ut_check("UI: the pill opens one panel: efforts, models, a switch", all.iter().all(|r| scr.contains_rect(*r) && r.bottom() < top), format!("{:?}", all));
                self.ut_click("think:low", PointerButton::Primary);
                next
            }
            6 => {
                let sid = self.cur_session().unwrap_or_default();
                let stored = self.be.chat_view(&sid).map(|v| str_of(&v, "thinking").to_string()).unwrap_or_default();
                wait!(self.levels().1 == "low" && (sid.is_empty() || stored == "low"), 5.0, "UI: two presses change how hard it thinks");
                self.ut_check("UI: two presses change how hard it thinks", self.pick.open.is_some(), stored);
                self.set_think("high");
                self.pick.open = Some(crate::ui::pickui::Fly::Free);
                next
            }
            7 => {
                use crate::freedom::Freedom;
                let sid = self.cur_session().unwrap_or_default();
                let what = "UI: the permissions of this chat are its own: four to choose from, and one press for every chat";
                // (first Edits is pressed, then what it was before)
                let now = self.chosen().free;
                if self.ut.as_ref().unwrap().tls.get("free").is_none() {
                    wait!(ut_still("free:edits") && ["free:manual", "free:auto", "free:auto+"].iter().all(|k| probe_rect(k).is_some()), 5.0, what);
                    if self.ut.as_ref().unwrap().tls.get("freeshot").is_none() {
                        self.ut.as_mut().unwrap().tls.insert("freeshot".into(), "1".into());
                        self.ut_shoot("permissions.png");
                        return None;
                    }
                    self.ut.as_mut().unwrap().tls.insert("free".into(), now.word().into());
                    self.ut_click(if now == Freedom::Edits { "free:manual" } else { "free:edits" }, PointerButton::Primary);
                    return None;
                }
                let was = Freedom::from_word(&self.ut.as_ref().unwrap().tls["free"]).unwrap();
                let kept = self.be.chat_view(&sid).map(|v| Freedom::of(&v) == Some(now)).unwrap_or(sid.is_empty());
                if now != was && kept && self.pick.open.is_none() {
                    // (the list closes with the choice: once more, for the button below it)
                    self.pick.open = Some(crate::ui::pickui::Fly::Free);
                }
                wait!(now != was && kept && ut_still("freeall"), 5.0, what);
                self.ut_check(what, self.free_all == was, format!("{:?} {:?}", now, was));
                self.set_free(was);
                self.ut_key(Key::Escape, Modifiers::NONE);
                next
            }
            8 => {
                let on = ctx.memory(|m| m.has_focus(egui::Id::new("msg-box")));
                wait!(self.pick.open.is_none() && on, 5.0, "UI: Esc closes the panel and the cursor is in the message box");
                self.ut_check("UI: Esc closes the panel and the cursor is in the message box", true, String::new());
                self.ut_click("plus", PointerButton::Primary);
                next
            }
            // ---- the +
            9 => {
                let keys = ["att:add", "chainbtn", "add:research"];
                wait!(ut_still(keys[0]) && keys.iter().all(|k| probe_rect(k).is_some()), 5.0, "UI: + offers files, a plan and research");
                let scr = ctx.content_rect();
                self.ut_check("UI: + offers files, a plan and research", keys.iter().all(|k| scr.contains_rect(probe_rect(k).unwrap())), String::new());
                self.ut_shoot("simple-plus.png");
                next
            }
            // a press beside it closes it, and is not lost: it does what it was aimed at
            10 => {
                self.ut_screen("start");
                self.pick.open = None;
                if frames < 20 {
                    return None;
                }
                self.ut_click("where", PointerButton::Primary);
                next
            }
            // ---- where a new chat works
            11 => {
                let pid = self.ut.as_ref().unwrap().tls["demo-proj"].clone();
                let k = format!("place:{}", pid);
                wait!(ut_still(&k) && probe_rect("place:none").is_some(), 5.0, "UI: the quiet word above the box offers the projects");
                self.ut_shoot("simple-where.png");
                self.ut_click(&k, PointerButton::Primary);
                next
            }
            12 => {
                let pid = self.ut.as_ref().unwrap().tls["demo-proj"].clone();
                wait!(self.aim().as_deref() == Some(pid.as_str()) && self.pick.open.is_none(), 5.0, "UI: a new chat starts in the project that was picked");
                let kept = crate::util::read_json(&self.be.cfg.state_dir.join("window.json")).unwrap_or_default();
                let folder = self.proj(&pid).map(|p| str_of(p, "folder").to_string()).unwrap_or_default();
                self.ut_check("UI: a new chat starts in the project that was picked", kept["place"] == json!(pid) && self.chain_folder() == folder, kept.to_string());
                self.set_place(None);
                self.ut_check("UI: and 'Just a chat' takes it back", self.aim().is_none(), String::new());
                next
            }
            // ---- text that is being written: 60 letters every 0.4 s, as a model sends them
            13 => {
                self.ut_screen("chat");
                let demo = self.ut.as_ref().unwrap().tls["demo"].clone();
                // (first a card that would change Vabrik itself: what that means stands on it, and its button says it again)
                let c = self.convs.get_mut(&demo).unwrap();
                if frames <= 1 {
                    c.apply(&json!({"t": "approval", "reqId": "own-req", "toolId": "d7", "tool": "write", "input": {"path": "D:\\Vabrik\\extensions\\toolbox.ts", "content": "// mine"}, "cwd": "D:\\work\\site", "warn": [], "own": crate::own::words(crate::own::PROGRAM)}));
                    return None;
                }
                let (said, yes, no) = (probe_rect("own:own-req"), probe_rect("allow:own-req"), probe_rect("deny:own-req"));
                wait!(said.is_some() && yes.is_some() && no.is_some() && ut_still("allow:own-req"), 5.0, "UI: a card that would change Vabrik itself comes up");
                let (a, b, c0) = (said.unwrap(), yes.unwrap(), no.unwrap());
                let right = ctx.content_rect().right();
                self.ut_check("UI: a card that would change Vabrik itself says so above its buttons, whole", a.bottom() <= b.top() && a.height() > 40.0 && a.right() <= right && c0.right() <= right && b.width() > 90.0, format!("{:?} {:?} {:?}", a, b, c0));
                // (the picture is made of the next frame: the card goes after it)
                if !self.ut.as_ref().unwrap().tlx.contains_key("own-shot") {
                    self.ut_shoot("own-card.png");
                    self.ut.as_mut().unwrap().tlx.insert("own-shot".into(), frames as f64);
                    return None;
                }
                if (frames as f64) < self.ut.as_ref().unwrap().tlx["own-shot"] + 6.0 {
                    return None;
                }
                let c = self.convs.get_mut(&demo).unwrap();
                c.apply(&json!({"t": "approval_done", "reqId": "own-req", "allow": false}));
                c.apply(&json!({"t": "approval_done", "reqId": "demo-req", "allow": true}));
                c.apply(&json!({"t": "tool_end", "id": "d7", "text": "done", "isError": false}));
                c.apply(&json!({"t": "msg_start"}));
                convo::SHOWN.lock().unwrap().clear();
                self.ut.as_mut().unwrap().tlx.insert("lump".into(), 0.0);
                next
            }
            14 => {
                let demo = self.ut.as_ref().unwrap().tls["demo"].clone();
                let all = "The new page is on the web server now and answers within a moment. ".repeat(14);
                let k = self.ut.as_ref().unwrap().tlx["lump"] as usize;
                ctx.request_repaint();
                if k * 60 < all.len() {
                    if el >= k as f64 * 0.4 {
                        let part = &all[k * 60..(k * 60 + 60).min(all.len())];
                        self.convs.get_mut(&demo).unwrap().apply(&json!({"t": "delta", "kind": "text", "idx": 0, "delta": part}));
                        self.ut.as_mut().unwrap().tlx.insert("lump".into(), k as f64 + 1.0);
                    }
                    return None;
                }
                if el < all.len() as f64 / 60.0 * 0.4 + 1.6 {
                    return None;
                }
                let l = convo::SHOWN.lock().unwrap().clone();
                let steps: Vec<usize> = l.windows(2).map(|w| w[1].0.saturating_sub(w[0].0)).collect();
                let (most, grew, cut) = (steps.iter().max().copied().unwrap_or(0), steps.iter().filter(|s| **s > 0).count(), l.iter().filter(|x| x.1).count());
                let back = l.windows(2).filter(|w| w[1].0 < w[0].0).count();
                self.ut_check(&format!("UI: text comes out evenly: at most {} letters with one picture ({} pictures, {} of them with new words)", most, l.len(), grew), most <= 30 && grew > 60 && back == 0, format!("back {}", back));
                self.ut_check("UI: and no picture shows a cut word", cut == 0 && l.last().is_some_and(|x| x.0 + 1 >= all.len()), format!("{} cut, {} of {} letters", cut, l.last().map_or(0, |x| x.0), all.len()));
                next
            }
            // ---- the page follows the end only while it is at the end
            15 => {
                if frames == 1 {
                    let p = ctx.content_rect().center();
                    self.ut_wheel(p, 6.0);
                }
                if frames < 60 {
                    return None;
                }
                let demo = self.ut.as_ref().unwrap().tls["demo"].clone();
                let y = probe_rect("work").map_or(0.0, |r| r.top());
                if frames == 60 {
                    self.ut.as_mut().unwrap().tlx.insert("y".into(), y as f64);
                    self.convs.get_mut(&demo).unwrap().apply(&json!({"t": "delta", "kind": "text", "idx": 0, "delta": "More of it, and more again.\n\n".repeat(12)}));
                    return None;
                }
                if frames < 140 {
                    return None;
                }
                let was = self.ut.as_ref().unwrap().tlx["y"];
                self.ut_check("UI: text that is being written does not pull the page away from what is read", y > 0.0 && (y as f64 - was).abs() < 1.0, format!("{} then {}", was, y));
                self.convs.get_mut(&demo).unwrap().apply(&json!({"t": "working", "on": false}));
                next
            }
            // ---- everything in the pill's panel can be reached in the smallest window
            16 => {
                if frames == 1 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 420.0)));
                }
                wait!(ctx.content_rect().width() < 700.0 && el > 1.0 && ut_still("pill"), 15.0, "UI: the pill in the smallest window");
                self.ut_click("pill", PointerButton::Primary);
                next
            }
            17 => {
                wait!(ut_still("guardbox"), 8.0, "UI: the smallest window: the panel scrolls down to its last switch");
                let (r, scr) = (probe_rect("guardbox").unwrap(), ctx.content_rect());
                self.ut_check("UI: the smallest window: the panel scrolls down to its last switch", scr.contains_rect(r) && probe_rect("think:low").is_some_and(|t| scr.contains_rect(t)), format!("{:?} {:?}", r, probe_rect("think:low")));
                self.ut_shoot("simple-panel-smallest.png");
                next
            }
            18 => {
                if self.pick.open.is_some() {
                    self.pick.open = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                    self.ut_screen("chat");
                }
                wait!(ctx.content_rect().width() > 1200.0 && ut_still("newsession"), 15.0, "UI: New chat is at the head of the sidebar");
                self.ut_click("newsession", PointerButton::Primary);
                next
            }
            // ---- the start: the cursor is in the box, and what waits for the owner stands there with its buttons
            19 => {
                let on = ctx.memory(|m| m.has_focus(egui::Id::new("msg-box")));
                let card = self.desk.cards.first().map(|c| format!("allow:{}", c.a.req_id));
                wait!(self.cur.is_none() && on && card.as_ref().is_some_and(|c| ut_still(c)), 5.0, "UI: a new chat: the cursor is in the box, and what waits for the owner has its buttons right there");
                self.ut_check("UI: a new chat: the cursor is in the box, and what waits for the owner has its buttons right there", true, String::new());
                self.ut.as_mut().unwrap().tls.insert("card".into(), card.clone().unwrap());
                self.ut_shoot("simple-start-waits.png");
                next
            }
            20 => {
                let k = self.ut.as_ref().unwrap().tls["card"].clone();
                self.ut_click(&k, PointerButton::Primary);
                next
            }
            21 => {
                let k = self.ut.as_ref().unwrap().tls["card"].clone();
                wait!(self.cur.is_none() && !self.desk.cards.iter().any(|c| k.ends_with(&c.a.req_id)), 15.0, "UI: one press on the start page answers it");
                self.ut_check("UI: one press on the start page answers it", true, String::new());
                // two presses to what is needed less often
                self.ut_click("set:devices", PointerButton::Primary);
                next
            }
            22 => {
                wait!(self.pj.nodes.open, 5.0, "UI: Phone and PCs: two presses, in Settings at the foot of the sidebar");
                self.ut_check("UI: Phone and PCs: two presses, in Settings at the foot of the sidebar", self.pick.open.is_none(), String::new());
                next
            }
            // ---- a narrow window has the whole width for the page; the sidebar comes in when asked
            23 => {
                if frames == 1 {
                    self.start_page();
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 420.0)));
                }
                wait!(ctx.content_rect().width() < 700.0 && el > 0.6 && ut_still("menubtn"), 15.0, "UI: the smallest window has a button for the sidebar");
                self.ut_check("UI: the smallest window has the whole width for the page", probe_rect("newsession").is_none() && probe_rect("msgbox").is_some_and(|r| r.width() > 480.0), format!("{:?}", probe_rect("msgbox")));
                self.ut_shoot("simple-narrow-start.png");
                self.ut_click("menubtn", PointerButton::Primary);
                next
            }
            24 => {
                wait!(ut_still("newsession") && probe_rect("foot").is_some(), 5.0, "UI: the sidebar comes in over the page");
                self.ut_check("UI: the sidebar comes in over the page", self.side_open, String::new());
                self.ut_shoot("simple-narrow-side.png");
                self.ut_key(Key::Escape, Modifiers::NONE);
                next
            }
            25 => {
                wait!(!self.side_open && probe_rect("newsession").is_none(), 5.0, "UI: Esc sends the sidebar away again");
                self.ut_check("UI: Esc sends the sidebar away again", true, String::new());
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                self.set_place(None);
                self.start_page();
                next
            }
            // ---- a message whose model cannot answer stays in sight, and goes to another one with two presses
            26 => {
                wait!(ctx.content_rect().width() > 1200.0 && ut_still("msgbox"), 15.0, "UI: a new chat for a model that is not signed in");
                // (earlier stages signed the stand-in in)
                let _ = std::fs::remove_file(self.be.cfg.claude_config.join("fake-signed-in"));
                self.be.claude_check();
                self.choose("claude", "claude-opus-5-5");
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("Hello from the test");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            27 => {
                wait!(self.cur.is_some() && ut_still("waits:again"), 30.0, "UI: a message that cannot go out stays in the chat and says why");
                let why = self.conv().and_then(|c| c.waiting.clone()).unwrap_or_default();
                self.ut_check("UI: a message that cannot go out stays in the chat and says why", self.msg.is_empty() && self.chosen().provider == "claude" && !str_of(&why, "why").is_empty(), why.to_string());
                let twice = self.conv().is_some_and(|c| c.items.iter().any(|i| matches!(&i.kind, super::convo::Kind::Notice { text, .. } if *text == str_of(&why, "why"))));
                self.ut_check("UI: and says it once", !twice, String::new());
                self.ut_shoot("simple-waits.png");
                self.ut_click("claude:enter", PointerButton::Primary);
                Some(SIMPLE_STAGE + 33)
            }
            28 => {
                let sid = self.cur_session().unwrap_or_default();
                let now = self.be.chat_view(&sid).map(|v| v["model"]["provider"] == json!("local")).unwrap_or(false);
                wait!(now && self.chosen().id == "fake-endpoint" && ut_still("waits:again"), 5.0, "UI: an open chat takes another model");
                self.ut_check("UI: an open chat takes another model", true, String::new());
                self.ut_click("waits:again", PointerButton::Primary);
                next
            }
            29 => {
                use super::convo::{Kind, Part};
                let n = |f: &dyn Fn(&Kind) -> bool| self.conv().map_or(0, |c| c.items.iter().filter(|i| f(&i.kind)).count());
                let said = n(&|k| matches!(k, Kind::Asst(p) if p.iter().any(|p| matches!(p, Part::Text { text, .. } if !text.is_empty()))));
                let asked = n(&|k| matches!(k, Kind::User(t) if t.contains("Hello from the test")));
                wait!(said > 0 && self.conv().is_some_and(|c| c.waiting.is_none() && !c.working), 40.0, "UI: the message that waited is answered by the other model, and stands there once");
                self.ut_check("UI: the message that waited is answered by the other model, and stands there once", asked == 1 && said == 1, format!("asked {} answered {}", asked, said));
                Some(queuetest::QUEUE_STAGE)
            }
            // ---- "Sign in" stands beside the refusal and in the model panel, and opens that maker's program, nothing else
            w @ (33 | 34) => {
                let what = if w == 33 { "UI: Sign in stands beside the refusal and opens the maker's own program" } else { "UI: a signed-out model in the panel opens the same program" };
                wait!(!self.signed.is_empty(), 15.0, what);
                let s = std::mem::take(&mut self.signed);
                self.ut_check(what, s == self.be.cfg.llm_root.join(crate::os::says("claude-signin.cmd", "claude-signin.sh")).to_string_lossy() && self.signing.iter().any(|x| x.0 == "claude") && self.alert.is_none(), s);
                if w == 33 {
                    self.ut_click("signin:claude", PointerButton::Primary);
                    return Some(SIMPLE_STAGE + 34);
                }
                self.choose("local", "fake-endpoint");
                Some(SIMPLE_STAGE + 28)
            }
            // ---- the start page keeps the picture of the owner's palette: with a card that waits (31) and without one (32)
            w @ (31 | 32) => {
                let (n, waits) = (self.ut.as_ref().unwrap().look, w == 31);
                let (Some((w, h, wide)), (pal, light, word)) = (SIZES.get(n / STARTS.len()).copied(), STARTS[n % STARTS.len()]) else {
                    self.look_set(ctx, Look::default());
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                    return Some(if waits { SIMPLE_STAGE + 3 } else { SIMPLE_STAGE + 30 });
                };
                if frames == 1 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                    self.look_set(ctx, Look { palette: PALETTES.iter().position(|p| p.id == pal).unwrap_or(0), light, tex: None, gradient: true });
                    self.pick.open = None;
                    self.start_page();
                }
                if frames < 70 {
                    return None;
                }
                if frames == 70 {
                    let name = format!("{}{}", word, if waits { "-waits" } else { "" });
                    let (r, col) = (probe_rect("banner"), probe_rect("composer"));
                    let card = self.desk.cards.first().is_some_and(|c| probe_rect(&format!("allow:{}", c.a.req_id)).is_some());
                    // (several things wait and the window is small: one line that leads to all of them stands there in place of the card)
                    let room = probe_rect("start:room");
                    let line = waits && wide == "640" && !card && self.waiting_count() > 1 && probe_rect("welcome:more").zip(room).is_some_and(|(l, r)| r.contains_rect(l));
                    // as wide as the page's column with a palette of its own, the logo alone with the first one
                    let ok = r.is_some_and(|r| ctx.content_rect().contains_rect(r) && r.height() >= if waits && wide == "640" { 20.0 } else { 48.0 } && (pal == "vabrik" || r.width() > 400.0));
                    self.ut_check(&format!("UI: the start page shows the picture of its palette ({}, {})", name, wide), ok && (card == waits || line), format!("{:?} card {} line {} box {:?}", r, card, line, col));
                    // the picture, the card and the message box begin and end on the same two lines
                    let mut l: Vec<egui::Rect> = [r.filter(|_| pal != "vabrik"), col].into_iter().flatten().collect();
                    l.extend(self.desk.cards.first().and_then(|c| probe_rect(&format!("desk:card:{}", c.a.req_id))));
                    let even = l.iter().all(|x| (x.left() - l[0].left()).abs() < 1.0 && (x.right() - l[0].right()).abs() < 1.0);
                    self.ut_check(&format!("UI: on the start page everything stands on one left and one right line ({}, {})", name, wide), even && col.is_some(), format!("{:?}", l));
                    if waits {
                        let id = self.desk.cards.first().map(|c| c.a.req_id.clone()).unwrap_or_default();
                        let b = probe_rect(&format!("allow:{}", id));
                        self.ut_check(&format!("UI: the card's buttons are in sight above the message box ({}, {})", name, wide), line || b.zip(room).is_some_and(|(b, r)| r.contains_rect(b)), format!("{:?} {:?}", b, room));
                    }
                    self.ut_shoot(&format!("start-{}-{}.png", name, wide));
                    return None;
                }
                // the logo's show: once by itself, again when it is pressed, and then it rests
                if n == 0 && !waits {
                    if frames == 71 {
                        let ran = self.look.shown;
                        self.ut_check("UI: the logo has had its show when the start page came first", ran, String::new());
                        self.ut_click("start:logo", PointerButton::Primary);
                    }
                    if frames == 78 {
                        let t = self.look.show;
                        self.ut_check("UI: a press on the logo plays its show again", t.is_some_and(|t| t > 0.0 && t < 1.0) || crate::ui::pace() == 0.0, format!("{:?}", t));
                    }
                    if self.look.show.is_some() && frames < 1500 {
                        return None;
                    }
                    if frames >= 80 {
                        self.ut_check("UI: the logo rests after its show", self.look.show.is_none(), format!("{} pictures", frames - 71));
                    }
                }
                if frames < 80 {
                    return None;
                }
                self.ut.as_mut().unwrap().look = n + 1;
                Some(stage)
            }
            _ => {
                Some(pushtest::PUSH_STAGE)
            }
        }
    }
}
