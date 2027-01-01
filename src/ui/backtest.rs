// UI test: a question with answers to tap (askcard.rs), and going back in a chat (backui.rs), as a person does it: the card is answered with a
// press, the line under an answer opens its changes, a word is written on a line and sent, /rewind lists the messages, the file and the chat
// go back, and Undo brings them again. The model is the stand-in for a paid service, on this PC.
use super::*;
use crate::selftest::service_t::{Fake, KEY};
use crate::util::now_ms;
pub(super) const BACK_STAGE: u32 = 1500;
static STAND_IN: std::sync::OnceLock<Fake> = std::sync::OnceLock::new();
/// the stage whose failure was photographed
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// the permission mode from which Shift+Tab was pressed last
static MODE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// a service to connect
static APP: std::sync::Mutex<Option<crate::selftest::connect_t::Fake>> = std::sync::Mutex::new(None);
static SERVICE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// a next message as long as one may be
const LONG: &str = "Yes, plant those four beds first, then draw me a plan of the paths and tell me which seeds I still have to buy before spring comes round";

impl App {
    pub(super) fn ut_back(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == BACK_STAGE.to_string());
        let end = if only { END_STAGE } else { sidetest::SIDE_STAGE };
        let c = self.cur_session().unwrap_or_default();
        let says = |a: &App| a.be.chat_history(&c).map(|h| crate::selftest::chats_t::flat(&h).into_iter().filter(|l| (l.starts_with("U ") || l.starts_with("A ")) && l.len() > 2).collect::<Vec<_>>()).unwrap_or_default();
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 23.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-back-{}.png", stage));
                    }
                    if el > 25.0 {
                        let more = format!("timed out at stage {}: {:?} box {:?} alert {:?}", stage, says(self), self.msg, self.alert);
                        self.ut_check($name, false, more);
                        self.alert = None;
                        let sv = SERVICE.lock().unwrap().clone();
                        let _ = self.be.service_remove(&sv);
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
        let say = |a: &mut App, t: &str| {
            a.ut_click("msgbox", PointerButton::Primary);
            a.ut_text(t);
            a.ut_key(Key::Enter, Modifiers::NONE);
        };
        let rests = |a: &App| a.conv().is_some_and(|c| !c.working);
        let dir = PathBuf::from(&self.ut.as_ref().unwrap().proj).with_file_name("back-ui");
        let file = dir.join("made.txt");
        let req = self.be.question_open(&c).unwrap_or_default();
        match stage - BACK_STAGE {
            0 => {
                let fake = STAND_IN.get_or_init(Fake::start);
                let _ = (std::fs::remove_dir_all(&dir), std::fs::create_dir_all(&dir));
                let _ = std::fs::write(dir.join("a.txt"), "one\n");
                let mut v = json!({"id": "", "known": "", "name": "Stand-in", "base": format!("http://127.0.0.1:{}/v1", fake.port), "api": "openai-completions"});
                let looked = self.be.service_look(&v, KEY).unwrap_or_default();
                v["limit"] = json!(5.0);
                v["models"] = json!(looked["models"].as_array().into_iter().flatten().filter(|m| m["id"] == json!("deep-1")).collect::<Vec<_>>());
                let sv = self.be.service_keep(&v, KEY).unwrap_or_default();
                let made = self.be.chat_new(None, Some(&dir.to_string_lossy()), Some(&json!({"provider": "service", "id": format!("{}/deep-1", sv)})), None, None);
                *SERVICE.lock().unwrap() = sv;
                let Ok(new) = made else {
                    self.ut_check("UI: (setup) a chat to go back in", false, format!("{:?}", made));
                    return Some(end);
                };
                let _ = self.be.chat_set(&new, None, None, Some(crate::freedom::Freedom::Plus));
                self.select(&new);
                next
            }
            1 => {
                wait!(!c.is_empty() && ut_still("msgbox") && self.conv().is_some(), "UI: (setup) a chat to go back in");
                say(self, "@call ask_owner {\"question\": \"Where shall it keep its data?\", \"choices\": [\"SQLite: one file, nothing to install\", \"Postgres: for many people at once\"]}");
                next
            }
            2 => {
                wait!(!req.is_empty() && probe_rect(&format!("ask:{}:1", req)).is_some() && ut_still(&format!("askyou:{}", req)), "UI: question: the card stands in the chat, in Auto+ too");
                whole(self, "UI: question: the card is whole");
                self.ut_shoot("question.png");
                self.ut_click(&format!("ask:{}:1", req), PointerButton::Primary);
                next
            }
            3 => {
                wait!(req.is_empty() && rests(self) && says(self).len() == 2, "UI: question: one press answers it");
                wait!(!probe_keys("asked:").is_empty(), "UI: question: question and answer stay in the chat");
                self.ut_check("UI: question: one press answers it, and the model goes on with that", says(self)[1].contains("The owner chose \"Postgres\""), format!("{:?}", says(self)));
                self.ut_shoot("question-done.png");
                say(self, "@write made.txt");
                next
            }
            4 => {
                wait!(rests(self) && file.is_file() && says(self).len() == 4 && ut_still("changed"), "UI: changes: a line under the answer says what it changed");
                self.ut_click("changed", PointerButton::Primary);
                next
            }
            5 => {
                let lines = probe_keys("line:made.txt:");
                wait!(!lines.is_empty() && ut_still(&lines[0].0), "UI: changes: a press shows them line by line");
                whole(self, "UI: changes: they are whole");
                self.ut_shoot("changes.png");
                self.ut_click(&lines[0].0, PointerButton::Primary);
                next
            }
            6 => {
                wait!(ut_still("changes:words"), "UI: changes: a word can be written on a line");
                self.ut_text("Say who made it");
                next
            }
            7 => {
                wait!(ut_still("changes:add") && self.ut.as_ref().unwrap().frames > 20, "UI: changes: ... and is kept there");
                self.ut_click("changes:add", PointerButton::Primary);
                next
            }
            8 => {
                wait!(ut_still("changes:send") && probe_rect("changes:words").is_none(), "UI: changes: all of them go with one button");
                whole(self, "UI: changes: with a word on a line they are whole");
                self.ut_shoot("changes-said.png");
                self.ut_click("changes:send", PointerButton::Primary);
                next
            }
            9 => {
                wait!(says(self).len() == 6 && rests(self), "UI: changes: ... to the model, as a message");
                let t = says(self)[4].clone();
                self.ut_check("UI: changes: the model gets the line, its place and the words", t.contains("made.txt") && t.contains("made by a subagent") && t.contains("Say who made it"), t);
                if probe_rect("changes:close").is_some() {
                    self.ut_click("changes:close", PointerButton::Primary);
                }
                next
            }
            10 => {
                wait!(ut_still("msgbox") && probe_rect("changes:close").is_none(), "UI: changes: they close");
                say(self, "/rewind");
                next
            }
            11 => {
                wait!(probe_rect("back:row:2").is_some() && ut_still("back:row:1"), "UI: going back: /rewind lists the messages");
                whole(self, "UI: going back: the list is whole");
                self.ut_shoot("back-list.png");
                // (the newest first: the word on the line, the file, the question)
                self.ut_click("back:row:1", PointerButton::Primary);
                next
            }
            12 => {
                wait!(probe_rect("back:both").is_some() && ut_still("back:files"), "UI: going back: chat and files, or one of them");
                whole(self, "UI: going back: the question is whole");
                self.ut_shoot("back.png");
                self.ut_click("back:both", PointerButton::Primary);
                next
            }
            13 => {
                wait!(!file.exists() && says(self).len() == 2 && ut_still("back:undo"), "UI: going back: the file is gone, and the chat ends before that message");
                self.ut_check("UI: going back: the words of that message stand in the box again", self.msg.trim() == "@write made.txt", format!("{:?}", self.msg));
                whole(self, "UI: going back: the line with Undo is whole");
                self.ut_shoot("back-done.png");
                self.ut_click("back:undo", PointerButton::Primary);
                next
            }
            14 => {
                // (the box moves when the line above it goes)
                wait!(file.is_file() && says(self).len() == 6 && probe_rect("back:undo").is_none() && ut_still("msgbox"), "UI: going back: Undo brings both again");
                self.ut_check("UI: going back: Undo brings the file and the chat again, and the box is empty", self.msg.is_empty(), format!("{:?}", self.msg));
                // ---- the signs and keys of the box
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("?");
                next
            }
            15 => {
                // (on a busy PC the line above the box can still move it under the first click: then it is clicked once more, as a person would)
                static AGAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if el > 3.0 && probe_rect("keys").is_none() && self.msg.is_empty() && ut_still("msgbox") && !AGAIN.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    self.ut_click("msgbox", PointerButton::Primary);
                    self.ut_text("?");
                }
                wait!(probe_rect("keys").is_some() && ut_still("keys:close"), "UI: signs: a ? in an empty box lists the shortcuts");
                whole(self, "UI: signs: the list of shortcuts is whole");
                self.ut_check("UI: signs: ... and the ? is no message", self.msg.is_empty(), self.msg.clone());
                self.ut_shoot("keys.png");
                self.ut_click("keys:close", PointerButton::Primary);
                next
            }
            16 => {
                wait!(probe_rect("keys").is_none() && ut_still("msgbox"), "UI: signs: the list closes");
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("Look at @mad");
                next
            }
            17 => {
                wait!(ut_still("slash:made.txt"), "UI: signs: @ and some letters list the files of the folder");
                whole(self, "UI: signs: that list is whole");
                self.ut_shoot("names.png");
                self.ut_key(Key::Tab, Modifiers::NONE);
                next
            }
            18 => {
                wait!(self.msg.trim() == "Look at @made.txt", "UI: signs: Tab takes the name");
                self.msg.clear();
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("!echo HAZEL3");
                next
            }
            19 => {
                wait!(ut_still("box:sign"), "UI: signs: with a ! a line over the box says what will happen");
                whole(self, "UI: signs: that line is whole");
                self.ut_shoot("run-word.png");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            20 => {
                wait!(probe_keys("run:").iter().any(|k| ut_still(&k.0)) && self.msg.is_empty(), "UI: signs: a command of one's own stands in the chat");
                wait!(self.be.chat_history(&c).is_ok_and(|h| h.to_string().contains("HAZEL3\\n") || h.to_string().matches("HAZEL3").count() > 1), "UI: signs: ... with what it said");
                whole(self, "UI: signs: a command of one's own is whole in the chat");
                self.ut_check("UI: signs: ... and no message went to the model", says(self).len() == 6, format!("{:?}", says(self)));
                self.ut_shoot("run.png");
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_key(Key::ArrowUp, Modifiers::NONE);
                next
            }
            21 => {
                wait!(ut_still("again:off") && !self.msg.is_empty(), "UI: signs: Up in an empty box brings the last message back");
                whole(self, "UI: signs: the line about it is whole");
                self.ut_shoot("again.png");
                self.ut_click("again:off", PointerButton::Primary);
                next
            }
            22 => {
                wait!(probe_rect("again:off").is_none() && self.msg.is_empty() && says(self).len() == 6, "UI: signs: ... and Leave it changes nothing");
                let _ = self.be.chat_set(&c, None, None, Some(crate::freedom::Freedom::Manual));
                self.view_load(&c);
                next
            }
            23 => {
                wait!(self.chosen().free == crate::freedom::Freedom::Manual && ut_still("msgbox"), "UI: signs: (setup) Manual");
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_key(Key::Tab, Modifiers::SHIFT);
                MODE.store(1, std::sync::atomic::Ordering::SeqCst);
                self.ut_shoot("mode.png");
                next
            }
            24 => {
                use crate::freedom::Freedom;
                // (Edits, Auto, and then the question)
                let now = self.chosen().free;
                // (the chat was read in again behind the click, and the box was left: once more, as a person would, at whatever mode it stands)
                static AGAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if el > 5.0 && !self.plus_asks() && ut_still("msgbox") && !AGAIN.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    self.ut_click("msgbox", PointerButton::Primary);
                    MODE.store(0, std::sync::atomic::Ordering::SeqCst);
                }
                if !self.plus_asks() && MODE.swap(now as u32 + 1, std::sync::atomic::Ordering::SeqCst) != now as u32 + 1 {
                    self.ut_key(Key::Tab, Modifiers::SHIFT);
                }
                wait!(ut_still("box:plus") && self.chosen().free == Freedom::Auto, "UI: signs: Shift+Tab goes through the permission modes, and asks before Auto+");
                self.ut_shoot("mode-plus.png");
                self.ut_key(Key::Tab, Modifiers::SHIFT);
                MODE.store(0, std::sync::atomic::Ordering::SeqCst);
                // ---- something to remember
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("# The shop is called WILLOW2");
                next
            }
            25 => {
                let on = self.chosen().free;
                wait!(ut_still("box:sign") && self.msg.starts_with("# ") && on == crate::freedom::Freedom::Manual && probe_rect("box:plus").is_none(), "UI: notes: past that question lies Manual, and with a # a line over the box says where it goes");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            26 => {
                wait!(self.msg.is_empty() && self.be.mind_page()["list"].to_string().contains("WILLOW2"), "UI: notes: a # line is kept");
                self.ut_check("UI: notes: ... and is no message", says(self).len() == 6, format!("{:?}", says(self)));
                self.ut_click("plus", PointerButton::Primary);
                next
            }
            27 => {
                wait!(probe_rect("add:off").is_some() && ut_still("add:style"), "UI: notes: behind the + are how a chat answers and the tick");
                whole(self, "UI: notes: the + panel is whole");
                self.ut_shoot("plus-notes.png");
                self.ut_click("add:off", PointerButton::Primary);
                next
            }
            28 => {
                wait!(self.be.list_sessions().iter().any(|r| r["id"] == json!(c) && r["offRecord"] == json!(true)), "UI: notes: a press on the tick keeps the chat out of the memory");
                self.pick.open = None;
                say(self, "/notes");
                next
            }
            29 => {
                wait!(self.notes.open && ut_still("notes:you") && !probe_keys("notes:line:").is_empty(), "UI: notes: /notes opens the page");
                whole(self, "UI: notes: the page is whole");
                self.ut_shoot("notes.png");
                self.ut_click("notes:you", PointerButton::Primary);
                self.ut_text("I build furniture");
                next
            }
            30 => {
                wait!(ut_still("notes:you:save"), "UI: notes: words about oneself can be saved");
                self.ut_click("notes:you:save", PointerButton::Primary);
                next
            }
            31 => {
                wait!(probe_rect("notes:you:save").is_none() && self.be.mind_page()["you"] == json!("I build furniture"), "UI: notes: ... and are kept");
                self.ut_click("notes:style:Short", PointerButton::Primary);
                next
            }
            32 => {
                wait!(self.be.mind_page()["style"] == json!("Short"), "UI: notes: a press chooses how answers are");
                let l = probe_keys("notes:delete:");
                wait!(l.len() == 1 && ut_still(&l[0].0), "UI: notes: each line can be deleted");
                self.ut_click(&l[0].0, PointerButton::Primary);
                next
            }
            33 => {
                let l = probe_keys("notes:delete:");
                wait!(self.ut.as_ref().unwrap().frames > 20 && l.len() == 1 && ut_still(&l[0].0), "UI: notes: ... after a second press");
                self.ut_check("UI: notes: one press alone deletes nothing", self.be.mind_page()["list"].to_string().contains("WILLOW2"), String::new());
                self.ut_click(&l[0].0, PointerButton::Primary);
                next
            }
            34 => {
                // (the notes on models stand behind "More options")
                self.set.all = true;
                wait!(probe_keys("notes:delete:").is_empty() && ut_still("notes:tab:1"), "UI: notes: the second press deletes it");
                self.ut_click("notes:tab:1", PointerButton::Primary);
                next
            }
            35 => {
                if self.set_at().is_none_or(|a| a.0 != "addons") && self.inject.is_empty() && !probe_keys("note:").is_empty() {
                    // (a narrow window has no list of the pages beside the page)
                    if probe_rect("set:addons").is_none() {
                        self.ut_shoot("notes-models.png");
                        self.set_open("addons");
                    } else if ut_still("set:addons") {
                        self.ut_shoot("notes-models.png");
                        self.ut_click("set:addons", PointerButton::Primary);
                    }
                }
                wait!(self.set_at().is_some_and(|a| a.0 == "addons") && ut_still("skillsbtn"), "UI: notes: the models with a note for each");
                self.ut_click("skillsbtn", PointerButton::Primary);
                next
            }
            36 => {
                wait!(self.set_at() == Some(("addons", "Skills")) && ut_still("set:up") && el > 0.6, "UI: notes: the skills");
                whole(self, "UI: notes: the page of skills is whole");
                self.ut_shoot("notes-skills.png");
                let _ = (self.be.mind_set("you", &json!("")), self.be.mind_set("style", &json!("")));
                for a in [&["init", "-q"][..], &["config", "user.name", "Test"], &["config", "user.email", "test@example.invalid"], &["add", "a.txt"], &["commit", "-q", "-m", "Start"]] {
                    let _ = crate::chain::git(&self.be.cfg, a, &dir);
                }
                self.select(&c);
                next
            }
            // ---- the next message, as it is likely to be (what makes it: part BACK of --selftest)
            37 => {
                wait!(!self.pj.upd.open && ut_still("msgbox") && self.msg.is_empty() && rests(self), "UI: next message: (setup) the chat again");
                self.be.emit(json!({"t": "suggest", "sid": c, "text": LONG}));
                next
            }
            38 => {
                // (a long one stands there on as many lines as it takes; only then comes the one that is taken)
                if self.suggested() == Some(LONG) && probe_rect("msgbox").is_some_and(|r| r.height() > 46.0) {
                    self.ut_shoot("suggest-long.png");
                    self.be.emit(json!({"t": "suggest", "sid": c, "text": "Now run the tests"}));
                }
                wait!(self.suggested() == Some("Now run the tests"), "UI: next message: it stands in the empty box");
                whole(self, "UI: next message: the box is whole with it");
                self.ut_shoot("suggest.png");
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_key(Key::Tab, Modifiers::NONE);
                next
            }
            39 => {
                wait!(self.msg == "Now run the tests", "UI: next message: Tab takes it");
                self.ut_check("UI: next message: ... and sends nothing", says(self).len() == 6, format!("{:?}", says(self)));
                self.msg.clear();
                self.ut_click("where", PointerButton::Primary);
                next
            }
            // ---- the chat's folder
            40 => {
                wait!(probe_rect("place:panel").is_some() && ut_still("place:msg"), "UI: folder: a press on its name opens the panel");
                whole(self, "UI: folder: the panel is whole");
                self.ut_shoot("place.png");
                self.ut_click("place:msg", PointerButton::Primary);
                self.ut_text("What the model made");
                next
            }
            41 => {
                wait!(ut_still("place:commit"), "UI: folder: with a message it can be committed");
                self.ut_click("place:commit", PointerButton::Primary);
                next
            }
            42 => {
                let done = crate::chain::git(&self.be.cfg, &["log", "--oneline"], &dir).is_ok_and(|l| String::from_utf8_lossy(&l).contains("What the model made"));
                // (the page says so too: what stands below moves up then)
                wait!(done && probe_rect("place:commit").is_none() && ut_still("place:files"), "UI: folder: ... and is");
                self.ut_click("place:files", PointerButton::Primary);
                next
            }
            43 => {
                wait!(ut_still("place:f:made.txt"), "UI: folder: its files are listed");
                whole(self, "UI: folder: the list of files is whole");
                self.ut_shoot("place-files.png");
                self.ut_click("place:f:made.txt", PointerButton::Primary);
                next
            }
            44 => {
                wait!(probe_rect("place:name").is_some() && ut_still("place:close"), "UI: folder: a file is read there");
                whole(self, "UI: folder: the file is whole");
                self.ut_shoot("place-file.png");
                self.ut_click("place:close", PointerButton::Primary);
                next
            }
            45 => {
                wait!(probe_rect("place:panel").is_none(), "UI: folder: the panel closes");
                // a line it kept about the owner, and a picture it looked at
                let _ = self.be.mind_keep(None, None, "The user likes round numbers");
                let id = str_of(&self.be.mind_page()["list"][0], "id").to_string();
                let png = crate::media::png(&crate::media::Pix { w: 320, h: 200, rgba: [60u8, 120, 170, 255].repeat(320 * 200) }).unwrap_or_default();
                let step = |id: &str, name: &str, args: Value, out: String| {
                    for mut v in [json!({"t": "toolcall", "args": args}), json!({"t": "tool_start", "args": args}), json!({"t": "tool_end", "text": out, "isError": false})] {
                        (v["sid"], v["id"], v["name"]) = (json!(c), json!(id), json!(name));
                        self.be.emit(v);
                    }
                };
                step("ui-kept", "note_user", json!({"note": "The user likes round numbers", "words": "I like round numbers"}), format!("Kept as {}. Later chats know it.", id));
                step("ui-pic", "Read", json!({"file_path": dir.join("blue.png").to_string_lossy()}), "[image]".into());
                self.be.seen_keep(c.clone(), "ui-pic".into(), crate::seen::Look::Data(vec![("png".into(), crate::attach::base64(&png))]));
                next
            }
            46 => {
                wait!(self.conv().is_some_and(|v| v.items.iter().any(|i| if let convo::Kind::Asst(p) = &i.kind { p.iter().any(|p| if let convo::Part::Tool(t) = p { !t.pics.is_empty() } else { false }) } else { false })), "UI: pictures: what the model looked at reaches the chat");
                wait!(probe_keys("kept:undo:").len() == 1 && ut_still(&probe_keys("kept:undo:")[0].0), "UI: kept: what it kept stands in the chat, with a button");
                whole(self, "UI: kept: the row is whole");
                self.ut_shoot("kept.png");
                self.ut_click(&probe_keys("kept:undo:")[0].0.clone(), PointerButton::Primary);
                next
            }
            47 => {
                wait!(probe_keys("kept:undo:").is_empty() && self.be.mind_page()["list"].as_array().is_some_and(|l| l.is_empty()), "UI: kept: one press forgets it again");
                wait!(probe_rect("seen:small").is_some_and(|r| r.width() > 100.0) && ut_still("work"), "UI: pictures: it is shown small under the step");
                self.ut_shoot("seen-small.png");
                self.ut_click("work", PointerButton::Primary);
                next
            }
            48 => {
                wait!(probe_rect("seen").is_some_and(|r| r.width() > 60.0) && ut_still("seen"), "UI: pictures: the open step shows it large");
                self.ut_shoot("seen.png");
                // a file of the folder that may hold a secret: the question about it
                let hit = json!({"rule": "high-entropy", "label": "random-looking text", "masked": "k8Vt…rB4", "where": "runtime/shim.c", "line": 212, "fp": "ui"});
                let input = json!({"provider": "Claude", "model": "Claude Opus 5.6", "role": "coder", "kind": crate::egress::FOLDER, "hits": [hit], "files": [{"path": dir.join("runtime").join("shim.c").to_string_lossy()}], "bytes": 48213, "holds": true});
                self.be.emit(json!({"t": "approval", "sid": c, "reqId": "sec-ui", "toolId": "sec-ui", "tool": "secrets", "input": input, "cwd": dir.to_string_lossy(), "warn": [], "always": null, "never": "", "secrets": true}));
                next
            }
            49 => {
                wait!(ut_still("secrets:sec-ui") && ["deny", "allow", "always"].iter().all(|b| probe_rect(&format!("{b}:sec-ui")).is_some()), "UI: a file that may hold a secret: the question names it, with its three answers");
                whole(self, "UI: a file that may hold a secret: the question is whole");
                self.ut_shoot("secret-file.png");
                next
            }
            50 => {
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "sec-ui", "allow": false, "decision": "block"}));
                next
            }
            51 => {
                wait!(probe_rect("allow:sec-ui").is_none(), "UI: a file that may hold a secret: after the answer one line is left");
                self.ut_shoot("secret-file-after.png");
                // a program that goes on after the command that started it
                let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let (o, node) = (over.clone(), crate::os::node_in(&self.be.cfg.llm_root));
                crate::running::follow(&self.be, std::process::id(), &c, "Start the garden server", "node server.mjs --port 4711 &", move || o.load(std::sync::atomic::Ordering::SeqCst));
                std::thread::spawn(move || {
                    let p = crate::util::hidden(std::process::Command::new(node).args(["-e", "setTimeout(() => {}, 120000)"])).spawn();
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    over.store(true, std::sync::atomic::Ordering::SeqCst);
                    let _ = p.map(|mut p| p.wait());
                });
                next
            }
            52 => {
                wait!(probe_rect("job:stop:0").is_some() && ut_still("jobs"), "UI: still running: a program that goes on stands over the box and in the sidebar");
                whole(self, "UI: still running: the line is whole");
                self.ut_shoot("jobs-line.png");
                self.ut_click("jobs", PointerButton::Primary);
                next
            }
            53 => {
                let l = probe_keys("stop:jobs:left:");
                wait!(self.desk.inbox && l.len() == 1 && ut_still(&l[0].0), "UI: still running: the For you page lists it with a Stop");
                whole(self, "UI: still running: the list is whole");
                self.ut_shoot("jobs-page.png");
                self.ut_click(&l[0].0.clone(), PointerButton::Primary);
                next
            }
            54 => {
                wait!(probe_keys("jobs:left:").is_empty() && self.jobs.is_empty() && self.toast_good == "Stopped", "UI: still running: Stop ends it, and it goes from the list");
                // a task for later: the question about it, and one that is planned already, sent by the clock
                self.select(&c);
                let id = str_of(&self.be.timed_add("Claude Opus 5.6", json!({"chat": c}), &crate::when::read("every weekday at 9", now_ms()).unwrap(), "Look through the bugs that came in since yesterday and name the three that matter most", "Bugs of the day", true, Some(80)).unwrap_or_default(), "id").to_string();
                let args = json!({"when": "every weekday at 9", "task": "Look through the bugs", "name": "Bugs of the day"});
                self.be.emit(json!({"t": "user", "sid": c, "text": "Look through the bugs that came in since yesterday", "at": now_ms(), "sent": "Sent by a schedule: Every weekday at 9:00"}));
                for mut v in [json!({"t": "toolcall", "args": args}), json!({"t": "tool_start", "args": args}), json!({"t": "tool_end", "text": format!("Planned as {}, \"Bugs of the day\": Every weekday at 9:00, next tomorrow at 9:00. The user sees it here.", id), "isError": false})] {
                    (v["sid"], v["id"], v["name"]) = (json!(c), json!("ui-plan"), json!("schedule"));
                    self.be.emit(v);
                }
                let input = json!({"question": "Every Monday at 8:00, for coder:\nUpdate the packages, run the tests, and write down what changed"});
                self.be.emit(json!({"t": "approval", "sid": c, "reqId": "own-plan", "toolId": "own-plan", "tool": "schedule", "input": input, "cwd": dir.to_string_lossy(), "warn": [], "always": null, "never": "A task for later is asked about each time, unless this chat is set to Auto."}));
                next
            }
            55 => {
                wait!(probe_keys("planned:undo:").len() == 1 && probe_rect("bytheclock").is_some() && probe_rect("approvalplan:own-plan").is_some() && ut_still("allow:own-plan"), "UI: schedules: the question, what was planned with Undo, and what the clock sent");
                whole(self, "UI: schedules: the chat is whole");
                self.ut_shoot("timed-chat.png");
                next
            }
            56 => {
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "own-plan", "allow": false, "decision": "block"}));
                next
            }
            57 => {
                wait!(probe_rect("allow:own-plan").is_none() && ut_still("planned:show"), "UI: schedules: the question is answered");
                self.ut_click("planned:show", PointerButton::Primary);
                next
            }
            58 => {
                wait!(self.timed.open && probe_keys("timed:run:").len() == 1 && ut_still("timed:new"), "UI: schedules: the page lists it");
                whole(self, "UI: schedules: the page is whole");
                self.ut_shoot("timed-page.png");
                self.ut_click("timed:new", PointerButton::Primary);
                next
            }
            59 => {
                wait!(ut_still("timed:eg:0") && probe_rect("timed:save").is_some(), "UI: schedules: the form for a new one");
                self.ut_click("timed:eg:0", PointerButton::Primary);
                next
            }
            60 => {
                wait!(probe_rect("timed:read").is_some() && ut_still("timed:task"), "UI: schedules: a time in words is understood while it is written");
                whole(self, "UI: schedules: the form is whole");
                self.ut_shoot("timed-form.png");
                self.ut_click("timed:task", PointerButton::Primary);
                self.ut_text("Say hello");
                next
            }
            61 => {
                wait!(ut_still("timed:save") && cleantest::words(ctx).iter().any(|w| w == "Say hello"), "UI: schedules: the task is written");
                self.ut_click("timed:save", PointerButton::Primary);
                next
            }
            62 => {
                let l = self.be.timed_view(None)["list"].as_array().cloned().unwrap_or_default();
                wait!(l.len() == 2 && probe_keys("timed:run:").len() == 2 && l.iter().any(|x| x["task"] == json!("Say hello") && x["by"] == json!("owner")), "UI: schedules: Save plans it, and the page shows both");
                self.ut_shoot("timed-two.png");
                for x in &l {
                    let _ = self.be.timed_drop(str_of(x, "id"));
                }
                // commands of the owner's own: those that lie in the folder for Claude Code, and a new one
                let _ = std::fs::create_dir_all(dir.join(".claude"));
                let _ = std::fs::write(dir.join(".claude").join("settings.json"), r#"{"hooks":{"PostToolUse":[{"matcher":"Edit|Write","hooks":[{"type":"command","command":"npx prettier --write \"$CLAUDE_FILE\""}]}],"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"node guard.mjs"}]}]}}"#);
                self.select(&c);
                self.hooks_open();
                next
            }
            63 => {
                wait!(probe_rect("hooks:found:1").is_some() && ut_still("hooks:take:0"), "UI: hooks: the page lists what lies in the folder for Claude Code");
                whole(self, "UI: hooks: the page is whole");
                self.ut_check("UI: hooks: one of a moment that Vabrik does not have cannot be taken", probe_rect("hooks:take:1").is_none(), String::new());
                self.ut_click("hooks:take:0", PointerButton::Primary);
                next
            }
            64 => {
                wait!(probe_keys("hooks:run:").len() == 1 && probe_rect("hooks:take:0").is_none() && ut_still("hooks:new"), "UI: hooks: a press takes it over");
                self.ut_shoot("hooks-found.png");
                self.ut_click("hooks:new", PointerButton::Primary);
                next
            }
            65 => {
                // (a click that went nowhere on a busy PC: once more, as a person would)
                static AGAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
                if el > 5.0 && ut_still("hooks:new") && !AGAIN.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    self.ut_click("hooks:new", PointerButton::Primary);
                }
                wait!(ut_still("hooks:when:answer"), "UI: hooks: the form for a new one");
                self.ut_click("hooks:when:answer", PointerButton::Primary);
                next
            }
            66 => {
                wait!(ut_still("hooks:cmd"), "UI: hooks: a moment is chosen");
                self.ut_click("hooks:cmd", PointerButton::Primary);
                self.ut_text("echo all is well");
                next
            }
            67 => {
                wait!(ut_still("hooks:save"), "UI: hooks: the command is written");
                whole(self, "UI: hooks: the form is whole");
                self.ut_shoot("hooks-form.png");
                next
            }
            68 => {
                self.ut_click("hooks:save", PointerButton::Primary);
                next
            }
            69 => {
                let l = self.be.hooks_view(None)["list"].as_array().cloned().unwrap_or_default();
                let id = l.iter().find(|h| h["when"] == json!("answer") && h["where"]["dir"].is_string() && h["cmd"] == json!("echo all is well")).map(|h| str_of(h, "id").to_string()).unwrap_or_default();
                wait!(!id.is_empty() && ut_still(&format!("hooks:run:{}", id)), "UI: hooks: Save keeps it for this folder");
                self.ut_click(&format!("hooks:run:{}", id), PointerButton::Primary);
                next
            }
            70 => {
                let l = self.be.hooks_view(None)["list"].as_array().cloned().unwrap_or_default();
                wait!(l.iter().any(|h| str_of(&h["last"], "out") == "all is well") && cleantest::words(ctx).iter().any(|w| w.contains("all is well") && !w.contains("echo")), "UI: hooks: Run now shows what it prints");
                whole(self, "UI: hooks: the list is whole");
                self.ut_shoot("hooks-page.png");
                next
            }
            71 => {
                for h in self.be.hooks_view(None)["list"].as_array().into_iter().flatten() {
                    let _ = self.be.hook_drop(str_of(h, "id"));
                }
                // a pull request of this chat: a bare repository in a folder is the host, a stand-in is gh
                let host = dir.with_file_name("chat-host.git").to_string_lossy().replace('\\', "/");
                const URL: &str = "https://github.example.invalid/acme/chat.git";
                let git = |a: &[&str]| crate::chain::git(&self.be.cfg, a, &dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_else(|e| format!("? {}", e));
                let first = git(&["rev-list", "--max-parents=0", "HEAD"]);
                let (map, up) = (format!("url.{}.insteadOf", host), format!("{}:refs/heads/{}", first, git(&["branch", "--show-current"])));
                let said: Vec<String> = [&["init", "-q", "--bare", "-b", &git(&["branch", "--show-current"]), &host][..], &["remote", "add", "origin", URL], &["config", &map, URL], &["add", "-A"], &["commit", "-q", "-m", "What was left"], &["push", "-q", "origin", &up], &["fetch", "-q"]].iter().map(|a| git(a)).filter(|a| a.starts_with('?')).collect();
                self.ut_check("UI: (setup) a repository host for the chat's folder", said.is_empty(), format!("{:?}", said));
                if let Some(d) = self.be.cfg.gh.last().map(std::path::PathBuf::from) {
                    let _ = std::fs::create_dir_all(&d);
                    let _ = std::fs::write(d.join("host.txt"), &host);
                    let _ = std::fs::write(d.join("signed-in"), "");
                }
                self.select(&c);
                next
            }
            72 => {
                wait!(ut_still("where"), "UI: pull request of a chat: the chat is back");
                self.ut_click("where", PointerButton::Primary);
                next
            }
            73 => {
                if probe_rect("place:pr:open").is_none() {
                    scroll_to("place:pr:open", egui::Align::Center);
                }
                wait!(ut_still("place:pr:open"), "UI: pull request of a chat: the folder's panel offers to open one");
                self.ut_shoot("chat-pull-none.png");
                self.ut_click("place:pr:open", PointerButton::Primary);
                next
            }
            74 => {
                if probe_rect("place:pr:auto:fix").is_none() {
                    scroll_to("place:pr:auto:fix", egui::Align::Max);
                }
                wait!(ut_still("place:pr:auto:fix"), "UI: pull request of a chat: a press opens it, and it stands there with its two switches");
                whole(self, "UI: pull request of a chat: the panel is whole");
                let v = self.be.chat_place(&c).unwrap_or_default()["pull"]["p"].clone();
                self.ut_check("UI: pull request of a chat: both switches begin off", v["state"] == json!("open") && v["auto"]["fix"] != json!(true) && v["auto"]["merge"] != json!(true), v.to_string());
                self.ut_shoot("chat-pull.png");
                next
            }
            75 => {
                self.ut_click("place:pr:auto:fix", PointerButton::Primary);
                next
            }
            76 => {
                let v = self.be.chat_place(&c).unwrap_or_default()["pull"]["p"]["auto"].clone();
                wait!(v["fix"] == json!(true) && ut_still("place:close"), "UI: pull request of a chat: a switch is set with a press");
                self.ut_shoot("chat-pull-on.png");
                self.ut_click("place:close", PointerButton::Primary);
                // a connected service: the stand-in, added by its address
                *APP.lock().unwrap() = Some(crate::selftest::connect_t::Fake::start(&self.be.cfg.llm_root, dir.with_file_name("app-ui"), &[]));
                next
            }
            77 => {
                self.connect_open();
                next
            }
            78 => {
                if probe_rect("connect:new:other").is_none() {
                    scroll_to("connect:new:other", egui::Align::Max);
                }
                wait!(ut_still("connect:new:other"), "UI: connectors: the page lists what can be connected, and any other");
                whole(self, "UI: connectors: the page is whole");
                self.ut_shoot("connect-none.png");
                next
            }
            79 => {
                self.ut_click("connect:new:other", PointerButton::Primary);
                next
            }
            80 => {
                wait!(ut_still("connect:url"), "UI: connectors: the form for another one");
                self.ut_click("connect:url", PointerButton::Primary);
                self.ut_text(&APP.lock().unwrap().as_ref().map(|a| a.url.clone()).unwrap_or_default());
                next
            }
            81 => {
                wait!(ut_still("connect:name"), "UI: connectors: the address is written");
                self.ut_click("connect:name", PointerButton::Primary);
                self.ut_text("Tracker");
                next
            }
            82 => {
                wait!(ut_still("connect:add") && cleantest::words(ctx).iter().any(|w| w.contains("Tracker")), "UI: connectors: and a name");
                whole(self, "UI: connectors: the form is whole");
                self.ut_shoot("connect-form.png");
                next
            }
            83 => {
                self.ut_click("connect:add", PointerButton::Primary);
                next
            }
            84 => {
                let a = self.be.connect_view()["list"][0].clone();
                wait!(a["open"].is_string() && ut_still(&format!("connect:stop:{}", str_of(&a, "id"))), "UI: connectors: it waits for the sign-in on the service's page, with Stop");
                whole(self, "UI: connectors: what it says while it waits is whole");
                self.ut_shoot("connect-waits.png");
                let u = str_of(&a, "open").to_string();
                std::thread::spawn(move || crate::selftest::connect_t::browser(&u));
                next
            }
            85 => {
                let a = self.be.connect_view()["list"][0].clone();
                let k = format!("connect:tools:{}", str_of(&a, "id"));
                wait!(a["signed"] == json!(true) && a["busy"] == json!(false) && ut_still(&k), "UI: connectors: signed in, it stands there with what it can do");
                self.ut_shoot("connect-there.png");
                self.ut_click(&k, PointerButton::Primary);
                next
            }
            86 => {
                if probe_rect("connect:say:create_issue:go").is_none() {
                    scroll_to("connect:say:create_issue:go", egui::Align::Center);
                }
                wait!(ut_still("connect:say:create_issue:go"), "UI: connectors: each thing it can do has its own answer");
                whole(self, "UI: connectors: the list of what it can do is whole");
                self.ut_shoot("connect-tools.png");
                next
            }
            87 => {
                self.ut_click("connect:say:create_issue:go", PointerButton::Primary);
                next
            }
            88 => {
                let a = self.be.connect_view()["list"][0].clone();
                wait!(a["tools"].as_array().is_some_and(|l| l.iter().any(|t| t["name"] == json!("create_issue") && t["kept"] == json!("go"))), "UI: connectors: \"Always allow\" is kept");
                let _ = self.be.connect_drop(str_of(&a, "id"));
                *APP.lock().unwrap() = None;
                self.select(&c);
                let input = json!({"question": "Tracker: Create an issue\n\nbody:\nIt takes ten seconds\nto show the first picture.\ntitle: The start page is slow", "app": "Tracker", "what": "Create an issue", "do": "create_issue", "read": false});
                self.be.emit(json!({"t": "approval", "sid": c, "reqId": "own-app-ui", "toolId": "own-app-ui", "tool": "apps", "input": input, "cwd": dir.to_string_lossy(), "warn": [], "always": {"label": "Tracker may do \"Create an issue\" without asking, in every chat and project that uses it"}}));
                next
            }
            89 => {
                wait!(probe_rect("approvalapp:own-app-ui").is_some() && probe_rect("always:own-app-ui").is_some() && ut_still("allow:own-app-ui"), "UI: connectors: a card shows what goes there, with \"Always allow this\"");
                whole(self, "UI: connectors: the card is whole");
                self.ut_shoot("connect-card.png");
                next
            }
            90 => {
                self.be.emit(json!({"t": "approval_done", "sid": c, "reqId": "own-app-ui", "allow": false, "decision": "block"}));
                next
            }
            91 => {
                wait!(probe_rect("allow:own-app-ui").is_none(), "UI: connectors: the card is answered");
                next
            }
            _ => {
                let _ = self.be.session_delete(&c, true);
                let sv = SERVICE.lock().unwrap().clone();
                let _ = self.be.service_remove(&sv);
                self.start_page();
                Some(end)
            }
        }
    }
}
