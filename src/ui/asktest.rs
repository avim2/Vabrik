// UI test of what the owner asks of a chat and of the window beyond writing to a model: the / commands (slashui.rs), what fills the context
// (roomui.rs), an answer beside the work (aside.rs), several of one role under one row (projui.rs), bigger and smaller (wheel.rs), max mode
// (maxui.rs) and a window that comes back when the graphics card was full (again.rs). Nothing of this PC is switched: max mode has a
// place of its own in a test, and its restart is one line in a file.
use super::super::convo::Kind;
use super::*;
pub(super) const ASK_STAGE: u32 = 1600;

impl App {
    fn asides(&self) -> Vec<(String, String, String)> {
        let l = self.conv().map(|c| c.items.iter().filter_map(|i| if let Kind::Aside { q, a, then, .. } = &i.kind { Some((q.clone(), a.clone().unwrap_or_default(), then.clone())) } else { None }).collect());
        l.unwrap_or_default()
    }
    pub(super) fn ut_ask(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        const END: u32 = ASK_STAGE + 26;
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                // (the first pictures of a step still show the page before it)
                if frames < 5 || !$cond {
                    if el > 25.0 {
                        let c = self.conv().map(|c| (c.items.len(), c.working, c.loaded, c.waiting.clone(), c.queue.clone()));
                        println!("  now: cur {:?} opening {:?} sending {} inject {} conv {:?} model {}", self.cur, self.opening, self.sending, self.inject.len(), c, self.model);
                        let what = format!("timed out at stage {}: box {:?}, asides {:?}, room {:?}, max {:?} {:?}, toast {:?}, words {:?}", stage, self.msg, self.asides(), self.room.view, self.max.on, self.max.why, self.toast, cleantest::words(ctx));
                        self.ut_check($name, false, what);
                        self.ut_shoot(&format!("fail-ask-{}.png", stage));
                        return Some(END);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let whole = |a: &mut App, name: &str| {
            let f = cleantest::faults(ctx);
            a.ut_check(name, f.is_empty(), format!("{:?}", f));
        };
        let says = |x: &str| cleantest::words(ctx).iter().any(|w| w.contains(x));
        let next = Some(stage + 1);
        let sid = self.cur_session().unwrap_or_default();
        let req = {
            let c = self.be.lock();
            c.by_sid.get(&sid).and_then(|l| c.lives.get(l)).and_then(|l| l.pending.first().map(|p| p.0.clone())).unwrap_or_default()
        };
        let state = self.be.cfg.state_dir.clone();
        let write = |a: &mut App, t: &str| {
            a.ut_click("msgbox", PointerButton::Primary);
            a.ut_text(t);
        };
        match stage - ASK_STAGE {
            0 => {
                if frames == 1 {
                    self.start_page();
                    // (asked for again while it is there, Vabrik asks back)
                    if self.model["phase"] != json!("ready") {
                        self.start_model("fake-endpoint");
                    }
                }
                wait!(self.model["phase"] == json!("ready") && self.be.model_view()["phase"] == json!("ready"), "UI: (setup) commands: the model is there");
                let id = self.be.session_new(None, None).map(|v| str_of(&v, "id").to_string());
                self.ut_check("UI: (setup) commands: a chat", id.is_ok(), format!("{:?}", id));
                self.select(&id.unwrap_or_default());
                next
            }
            1 => {
                // (the page before it stays until the chat is read: its box stands in the middle)
                let below = probe_rect("msgbox").is_some_and(|r| r.top() > ctx.content_rect().height() * 0.7);
                wait!(!sid.is_empty() && self.conv().is_some() && ctx.memory(|m| m.top_modal_layer().is_none()) && below && ut_still("msgbox"), "UI: (setup) commands: the chat is open");
                write(self, "NOREASON hello");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            2 => {
                wait!(self.conv().is_some_and(|c| !c.working && c.items.iter().any(|i| matches!(i.kind, Kind::Asst(_)))) && ut_still("msgbox"), "UI: (setup) commands: the chat has an answer");
                write(self, "/co");
                next
            }
            3 => {
                wait!(ut_still("slash:compact"), "UI: commands: a / shows what there is");
                self.ut_check("UI: commands: a / shows those that fit", probe_rect("slash:context").is_some() && probe_rect("slash:rename").is_none(), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: commands: the list is whole");
                self.ut_shoot("commands.png");
                self.ut_key(Key::ArrowDown, Modifiers::NONE);
                self.ut_key(Key::ArrowUp, Modifiers::NONE);
                self.ut_key(Key::Escape, Modifiers::NONE);
                next
            }
            4 => {
                wait!(probe_rect("slash:compact").is_none() && self.msg == "/co", "UI: commands: Esc closes the list and leaves the words");
                self.msg.clear();
                write(self, "/rename A name from the box");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            5 => {
                let named = self.sessions.iter().any(|r| r["id"] == json!(sid) && r["title"] == json!("A name from the box"));
                wait!(named && self.msg.is_empty(), "UI: commands: /rename gives the chat its name");
                let n = self.conv().map_or(0, |c| c.items.iter().filter(|i| matches!(&i.kind, Kind::User(_))).count());
                self.ut_check("UI: commands: /rename gives the chat its name, and the model never hears of it", n == 1, format!("{} messages", n));
                write(self, "/context");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            6 => {
                wait!(matches!(self.room.view, Some(Ok(_))) && ut_still("room:auto") && probe_rect("room:total").is_some(), "UI: context: the panel opens and says what fills it");
                let v = self.room.view.clone().and_then(Result::ok).unwrap_or_default();
                let (all, sum) = (v["total"].as_i64().unwrap_or(0), v["parts"].as_array().into_iter().flatten().map(|p| p["tokens"].as_i64().unwrap_or(0)).sum::<i64>());
                self.ut_check("UI: context: its parts make up the whole", all > 0 && (all - sum).abs() <= 8, format!("{}", v));
                whole(self, "UI: context: the panel is whole");
                self.ut_shoot("context.png");
                self.ut_click("room:at:60", PointerButton::Primary);
                next
            }
            7 => {
                wait!(crate::context::Room::load(&state).at == 60, "UI: context: when room is made is a choice");
                self.ut_check("UI: context: when room is made is a choice", crate::context::Room::load(&state).auto, String::new());
                self.ut_click("room:auto", PointerButton::Primary);
                next
            }
            8 => {
                wait!(!crate::context::Room::load(&state).auto, "UI: context: making room by itself can be switched off");
                self.ut_check("UI: context: making room by itself can be switched off", true, String::new());
                let _ = self.be.context_set(true, 80);
                self.ut_click("room:cap:32000", PointerButton::Primary);
                next
            }
            9 => {
                let capped = |a: &App| a.room.view.as_ref().is_some_and(|v| v.as_ref().is_ok_and(|v| v["cap"] == json!(32_000) && v["window"] == json!(32_000)));
                wait!(capped(self) && ut_still("room:cap:own"), "UI: context: one press caps this chat");
                self.ut_check("UI: context: one press caps this chat", self.be.chat_view(&sid).is_ok_and(|v| v["cap"] == json!(32_000)), String::new());
                self.ut_shoot("context-cap.png");
                self.ut_click("room:cap:own", PointerButton::Primary);
                next
            }
            10 => {
                wait!(ut_still("room:cap:own"), "UI: context: more than the model holds is refused, with the reason beside it");
                self.ut_text("9m");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            11 => {
                let words = cleantest::words(ctx).join(" ");
                wait!(words.contains("can hold 131,072 tokens at most"), "UI: context: more than the model holds is refused, with the reason beside it");
                self.ut_check("UI: context: more than the model holds is refused, with the reason beside it", self.be.chat_view(&sid).is_ok_and(|v| v["cap"] == json!(32_000)), words.chars().take(300).collect());
                whole(self, "UI: context: the panel is whole with a cap in it");
                let _ = self.be.context_cap(&sid, None);
                self.ut_click("room:close", PointerButton::Primary);
                next
            }
            12 => {
                wait!(!self.room.open && ut_still("room:meter"), "UI: context: the panel closes, and the meter in the bar opens it");
                self.ut_click("room:meter", PointerButton::Primary);
                next
            }
            13 => {
                wait!(self.room.open && ut_still("room:close"), "UI: context: the panel closes, and the meter in the bar opens it");
                self.ut_check("UI: context: the panel closes, and the meter in the bar opens it", true, String::new());
                self.room_toggle(Some(false));
                let _ = self.be.aside_set(true);
                write(self, "TOOLBASH please");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            // ---- a card holds the turn; the owner asks meanwhile
            14 => {
                wait!(!req.is_empty() && ut_still(&format!("allow:{}", req)) && self.conv().is_some_and(|c| c.working), "UI: (setup) beside the work: a card holds the turn");
                write(self, "SIDEASK how far are you?");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            15 => {
                let l = self.asides();
                wait!(l.first().is_some_and(|x| !x.1.is_empty()) && self.conv().is_some_and(|c| c.queue["list"].as_array().is_none_or(Vec::is_empty)), "UI: beside the work: a question is answered while the model works");
                let ok = l.len() == 1 && l[0].1 == "Half of it is done." && l[0].2.is_empty() && self.conv().is_some_and(|c| c.working) && !req.is_empty();
                self.ut_check("UI: beside the work: a question is answered while the model works, and waits no more", ok, format!("{:?}", l));
                write(self, "SIDELATER and then the garden page");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            16 => {
                let l = self.asides();
                // (the words may come a moment after the row)
                wait!(l.len() == 2 && !l[1].1.is_empty() && says("About your message") && says("Your message is sent when the model is done."), "UI: beside the work: a message that can wait");
                let there = self.conv().is_some_and(|c| c.queue["list"].as_array().is_some_and(|l| l.len() == 1));
                self.ut_check("UI: beside the work: a message that can wait stays over the box, and it says so", l[1].2 == "later" && there && says("Your message is sent when the model is done."), format!("{:?}", l));
                // (its words stand in the queue; the answer only names it)
                let n = cleantest::words(ctx).iter().filter(|w| w.trim() == "SIDELATER and then the garden page").count();
                self.ut_check("UI: beside the work: the message itself stands there once", n == 1 && says("About your message"), format!("{} {:?}", n, cleantest::words(ctx)));
                whole(self, "UI: beside the work: the chat is whole");
                self.ut_shoot("aside.png");
                self.ut_click("queue:away:0", PointerButton::Primary);
                next
            }
            17 => {
                wait!(self.conv().is_some_and(|c| c.queue["list"].as_array().is_none_or(Vec::is_empty)) && says("You took this message back."), "UI: beside the work: the message goes away again, and its answer says so");
                write(self, "/btw SIDEASK and now?");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            18 => {
                let l = self.asides();
                wait!(l.len() == 3 && !l[2].1.is_empty() && ut_still(&format!("deny:{}", req)), "UI: beside the work: /btw asks on the side");
                self.ut_check("UI: beside the work: /btw asks on the side", l[2].0 == "SIDEASK and now?", format!("{:?}", l));
                let _ = self.be.aside_set(false);
                self.ut_click(&format!("deny:{}", req), PointerButton::Primary);
                next
            }
            19 => {
                wait!(self.conv().is_some_and(|c| !c.working) && req.is_empty(), "UI: beside the work: the work ends");
                let h = self.be.chat_history(&sid).unwrap_or_default();
                let n = h["history"].as_array().into_iter().flatten().filter(|m| m["role"] == json!("aside")).count();
                self.ut_check("UI: beside the work: what was said there stays with the chat", n == 3, format!("{}", n));
                let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
                self.ut_key(Key::Plus, ctrl);
                self.ut_key(Key::Plus, ctrl);
                next
            }
            // ---- bigger and smaller
            20 => {
                wait!(self.wheel.size == 125 && frames > 20, "UI: zoom: Ctrl and + make everything bigger");
                self.ut_check("UI: zoom: Ctrl and + make everything bigger", ctx.zoom_factor() > 1.05, format!("{}", ctx.zoom_factor()));
                self.ut_check("UI: zoom: how big it is now is said, and not as a warning", self.toast_good.starts_with("Size 1") && self.toast.as_ref().is_some_and(|t| t.0 == self.toast_good), format!("{:?} {:?}", self.toast, self.toast_good));
                whole(self, "UI: zoom: the bigger page is whole");
                self.ut_shoot("zoom.png");
                self.ut_key(Key::Num0, Modifiers { ctrl: true, command: true, ..Modifiers::NONE });
                next
            }
            21 => {
                wait!(self.wheel.size == 100 && ctx.zoom_factor() < 1.01, "UI: zoom: Ctrl and 0 go back");
                self.ut_check("UI: zoom: Ctrl and 0 go back", true, String::new());
                // ---- max mode, in the test's own place
                let _ = std::fs::create_dir_all(state.join("startup"));
                let _ = std::fs::create_dir_all(state.join("startup-all"));
                for n in ["Chat of Friends.lnk", "Music Player.lnk", "Backup for all my pictures and films, every hour of the day.lnk"] {
                    let _ = std::fs::write(state.join("startup").join(n), "x");
                }
                let _ = crate::store::write_json(&state.join("max-test.json"), &json!({"real": true, "tasks": [], "open": ["Letters"], "links": []}));
                write(self, "/max");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            22 => {
                wait!(self.max.view.is_some() && ut_still("max:go") && probe_rect("max:s:folder:Music Player.lnk").is_some(), "UI: max mode: its page says what would stay off");
                self.ut_check("UI: max mode: its page says what would stay off, and what is open", says("Letters") && probe_rect("max:flame").is_none(), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: max mode: the page is whole");
                self.ut_shoot("max.png");
                self.ut_click("max:s:folder:Music Player.lnk", PointerButton::Primary);
                self.ut_click("max:go", PointerButton::Primary);
                next
            }
            23 => {
                wait!(self.max.count.is_some() && ut_still("max:no") && probe_rect("max:flame").is_some(), "UI: max mode: it counts down, and the flame is lit");
                let r = crate::maxmode::Place::new(&self.be.cfg).record();
                let kept = r.as_ref().is_some_and(|r| r.was.iter().any(|w| format!("{:?}", w).contains("Chat of Friends")) && !r.was.iter().any(|w| format!("{:?}", w).contains("Music Player")));
                self.ut_check("UI: max mode: it counts down, the flame is lit, and what was unticked stays on", kept, format!("{:?}", r.map(|r| r.was.len())));
                whole(self, "UI: max mode: the countdown is whole");
                self.ut_shoot("max-count.png");
                self.ut_click("max:no", PointerButton::Primary);
                next
            }
            24 => {
                wait!(!self.max.on && self.max.count.is_none() && probe_rect("max:flame").is_none() && crate::maxmode::Place::new(&self.be.cfg).record().is_none(), "UI: max mode: \"Not now\" puts everything back");
                let log = std::fs::read_to_string(state.join("max-test.log")).unwrap_or_default();
                self.ut_check("UI: max mode: \"Not now\" puts everything back, and nothing restarted", !log.contains("restart"), log);
                self.start_page();
                self.select(&self.ut.as_ref().unwrap().tls.get("ask").cloned().unwrap_or(sid));
                self.msg = "words that must not be lost".into();
                next
            }
            // ---- a team with four judges: one row for them
            25 | 26 => {
                let sub = |i: usize, role: &str, status: &str, verdict: &str| json!({"id": format!("made-up-{}", i), "role": role, "status": status, "verdict": verdict, "task": "Read the change", "model": {"provider": "local", "id": "fake-endpoint"}});
                let team = json!([sub(0, "coder", "done", ""), sub(1, "judge", "done", "APPROVE"), sub(2, "judge", "working", ""), sub(3, "judge", "done", "REJECT"), sub(4, "judge", "queued", "")]);
                let me = self.sessions.iter().position(|r| r["id"] == json!(sid));
                if let Some(r) = me {
                    self.sessions[r]["subs"] = team;
                }
                let key = format!("subs:{}||judge", sid);
                let judges = (1..5).filter(|i| probe_rect(&format!("sub:made-up-{}", i)).is_some()).count();
                if stage - ASK_STAGE == 25 {
                    wait!(judges == 0 && ut_still(&key), "UI: sidebar: four judges share one row");
                    self.ut_check("UI: sidebar: four judges share one row, which says how they stand", says("2 working") && says("1 rejected") && says("1 approved"), format!("{:?}", cleantest::words(ctx)));
                    whole(self, "UI: sidebar: the closed row is whole");
                    self.ut_shoot("group.png");
                    self.ut_click(&key, PointerButton::Primary);
                } else {
                    wait!(judges == 4 && ut_still(&key), "UI: sidebar: a click shows each of them");
                    self.ut_check("UI: sidebar: a click shows each of them", true, String::new());
                    whole(self, "UI: sidebar: the open row is whole");
                    self.ut_shoot("group-open.png");
                }
                next
            }
            // ---- the graphics card is full: the drawing library ends the window, and the next one goes on
            27 => {
                // (the made-up judges go once their picture is taken)
                if let Some(r) = self.sessions.iter().position(|r| r["id"] == json!(sid)).filter(|_| frames == 5) {
                    self.sessions[r]["subs"] = json!([]);
                }
                if frames < 20 {
                    return None;
                }
                let mut m = egui::Mesh::default();
                m.colored_vertex(egui::Pos2::ZERO, egui::Color32::TRANSPARENT);
                m.indices = vec![0; 3 * (30 << 20)];
                ctx.debug_painter().add(egui::Shape::mesh(m));
                next
            }
            28 => {
                wait!(says("the window was opened again") && ut_still("msgbox"), "UI: a full graphics card: the window opens again");
                self.ut_check("UI: a full graphics card: the window opens again with the chat and the words that stood in the box", self.msg == "words that must not be lost" && !sid.is_empty(), format!("{:?} {:?}", self.msg, sid));
                self.ut_shoot("again.png");
                self.msg.clear();
                next
            }
            // ---- a short note is in sight on every page, also where no chat is open
            29 => {
                if frames == 1 {
                    self.start_page();
                    self.toast = Some(("A note on any page.".into(), self.now() + 30.0));
                }
                wait!(says("A note on any page."), "UI: a note is in sight on the start page too");
                self.ut_check("UI: a note is in sight on the start page too", true, String::new());
                self.toast = None;
                next
            }
            // ---- a window whose size changes gives back what it had on the graphics card (again.rs, lean)
            30 => {
                if frames == 5 {
                    let n = crate::util::card_memory_own().unwrap_or(0);
                    self.ut.as_mut().unwrap().tls.insert("card".into(), n.to_string());
                }
                let i = frames.saturating_sub(5) / 3;
                if frames >= 5 && frames % 3 == 2 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(if i < 24 { egui::vec2(1000.0 + (i * 37 % 280) as f32, 640.0 + (i * 23 % 160) as f32) } else { egui::vec2(1280.0, 800.0) }));
                }
                if i <= 24 {
                    ctx.request_repaint();
                    return None;
                }
                next
            }
            31 => {
                if frames < 40 {
                    ctx.request_repaint();
                    return None;
                }
                let was: u64 = self.ut.as_ref().unwrap().tls.get("card").and_then(|n| n.parse().ok()).unwrap_or(0);
                let is = crate::util::card_memory_own().unwrap_or(0);
                self.ut_check("UI: 24 new sizes of the window cost no graphics memory", was > 0 && is < was + (90 << 20), format!("{} MB before, {} after", was >> 20, is >> 20));
                next
            }
            _ => {
                self.msg.clear();
                self.start_page();
                let only = crate::ui::uitest::alone(|v| v == ASK_STAGE.to_string());
                Some(if only { END_STAGE } else { tourtest::TOUR_STAGE })
            }
        }
    }
}
