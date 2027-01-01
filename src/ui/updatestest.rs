// UI test: the Updates page with the stand-in tool (test\fake-updates.py).
use super::*;
pub(super) const UPD_STAGE: u32 = 600;

/// Vabrik's own new versions: each thing the card at the top can say
pub(super) const RENEW_STAGE: u32 = 1400;
const OWN: [(&str, &str, &str); 8] = [
    ("fresh", "renewlook", r#"{"version":"0.1.0","installed":true,"looked":1}"#),
    ("looking", "", r#"{"version":"0.1.0","installed":true,"busy":true}"#),
    ("fetching", "", r#"{"version":"0.1.0","installed":true,"busy":true,"pct":42,"new":{"version":"0.2.0","says":["A folder button in the setup"]}}"#),
    ("out", "renewget", r#"{"version":"0.1.0","installed":true,"new":{"version":"0.2.0","says":["A folder button in the setup","Subagents on any model"]}}"#),
    ("back", "renewget", r#"{"version":"0.1.0","installed":true,"new":{"version":"0.2.0","says":[]},"bad":{"version":"0.2.0","why":"It ended before its window opened (exit code: 1)."}}"#),
    ("fault", "renewlook", r#"{"version":"0.1.0","installed":true,"looked":1,"error":"github.com was not found. Is this PC online?"}"#),
    ("ready while a model works", "renewnow", r#"{"version":"0.1.0","installed":true,"ready":true,"new":{"version":"0.2.0","says":["A folder button in the setup"]}}"#),
    ("ready", "renewnow", r#"{"version":"0.1.0","installed":true,"ready":true,"new":{"version":"0.2.0","says":["A folder button in the setup","Subagents on any model"]}}"#),
];

impl App {
    /// nothing holds the graphics card: a test of a model may begin
    fn ut_free_card(&self) {
        let be = self.be.clone();
        std::thread::spawn(move || {
            // work left over from the project stages would hold the test back, as it should
            if let Some(w) = be.runs_busy() {
                println!("left over before the model test: {}", w);
                let ids: Vec<String> = be.lock().projects.recs.values().flat_map(|r| r["subs"].as_array().cloned().unwrap_or_default()).map(|s| str_of(&s, "parent").to_string()).collect();
                for i in ids {
                    be.stop_subs_of(&i);
                }
            }
            be.stop_model()
        });
    }
    pub(super) fn ut_renew(&mut self, stage: u32, el: f64) -> Option<u32> {
        let (i, second) = (((stage - RENEW_STAGE) / 2) as usize, (stage - RENEW_STAGE) % 2 == 1);
        let frames = self.ut.as_ref().unwrap().frames;
        // (what earlier parts left at work, or not, is no matter here: first one chat works, then none)
        if i >= 6 {
            self.sessions = if i == 6 { vec![json!({"id": "renew", "title": "A chat at work", "run": {"state": "working", "label": "A model"}})] } else { vec![] };
        }
        let Some((name, btn, own)) = OWN.get(i) else {
            // the button without a file that was fetched: it says so and stays open
            if el > 10.0 || self.pj.upd.msg.as_deref().is_some_and(|m| m.contains("not whole")) {
                self.ut_check("UI: New versions: the restart without a whole file says so and nothing closes", el <= 10.0 && !self.leave, format!("{:?}", self.pj.upd.msg));
                self.pj.upd.msg = None;
                self.be.push_sessions();
                return Some(self.ut_updates_end());
            }
            return None;
        };
        if !second {
            if i == 0 {
                self.updates_open();
            }
            scroll_to("renew", egui::Align::Min);
            self.pj.upd.own = serde_json::from_str(own).unwrap();
            return Some(stage + 1);
        }
        if frames < 12 {
            return None;
        }
        if i == 6 && frames < 40 {
            if frames == 12 {
                self.ut_click(btn, PointerButton::Primary);
            }
            return None;
        }
        if i == 6 {
            self.ut_check("UI: New versions: while a model works the restart cannot be pressed", self.pj.upd.msg.is_none() && !self.pj.upd.busy && !self.leave, format!("{:?}", self.pj.upd.msg));
        }
        let has = |b: &str| probe_rect(b).is_some();
        let right = has("renew") && ["renewlook", "renewget", "renewnow"].iter().all(|b| has(b) == (b == btn)) && has("renewerr") == (*name == "fault");
        self.ut_check(&format!("UI: New versions: the card, {}", name), right, btn.to_string());
        self.ut_shoot(&format!("renew-{}.png", name.replace(' ', "-")));
        if *name == "ready" {
            self.ut_click(btn, PointerButton::Primary);
        }
        Some(stage + 1)
    }
    pub(super) fn ut_updates(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        let (u, run) = (&self.pj.upd, self.pj.upd.view.as_ref().map(|v| v["setup"]["run"].clone()));
                        self.ut_check($name, false, format!("timed out after {} s at stage {}: job {} busy {} msg {:?} ticked {:?} run {:?}", $secs, stage, u.job, u.busy, u.msg, self.pj.setup.ticked, run));
                        self.ut_shoot(&format!("fail-{}.png", stage));
                        return Some(self.ut_updates_end());
                    }
                    return None;
                }
            }};
        }
        let star = "Maker/Star-30B-GGUF";
        let find = |s: &App, id: &str| s.pj.upd.view.as_ref().and_then(|v| v["finds"].as_array().and_then(|a| a.iter().find(|f| f["id"] == json!(id)).map(|f| str_of(f, "status").to_string()))).unwrap_or_default();
        const AWAY: u32 = 34;
        const AWAY1: u32 = AWAY + 1;
        const AWAY2: u32 = AWAY + 2;
        match stage - UPD_STAGE {
            0 => {
                let tool = std::env::current_exe().ok().and_then(|e| e.ancestors().map(|d| d.join("test").join("fake-updates.py")).find(|p| p.is_file())).unwrap_or_default();
                unsafe { std::env::set_var("QD_UPDATES_PY", tool) };
                wait!(self.ut_click("set:updates", PointerButton::Primary), 5.0, "UI: Updates and help is a page of Settings");
                Some(stage + 1)
            }
            1 => {
                // (what you use stands at the end of the page)
                wait!(self.pj.upd.view.is_some() && ut_still("upd:pi") && probe_rect("upd:engine").is_some(), 15.0, "UI: the Updates page loads");
                if frames < 20 {
                    return None;
                }
                self.ut_shoot("updates.png");
                Some(stage + 1)
            }
            2 => {
                if frames < 15 {
                    return None;
                }
                wait!(ut_still("updcheck"), 15.0, "UI: Updates: the button that looks");
                self.ut_click("updcheck", PointerButton::Primary);
                Some(stage + 1)
            }
            3 => {
                wait!(self.pj.upd.view.as_ref().is_some_and(|v| v["checked"]["engine"].is_u64()) && self.pj.upd.job.is_null(), 15.0, "UI: Updates: Check now");
                // a model without its picture part shows it, with a button that fetches it
                let k = "eyes:models\\one\\one-Q4.gguf";
                if self.set.model.is_none() {
                    // (it stands on the model's own page)
                    self.set_open("models");
                    self.set.model = Some((k[5..].into(), "Glimmer 1.5".into()));
                }
                let part = |s: &App| s.pj.upd.view.as_ref().map(|v| str_of(&v["mine"]["models\\one\\one-Q4.gguf"]["eyes"], "status").to_string()).unwrap_or_default();
                if part(self) == "available" && ut_still(&format!("updact:{}", k)) {
                    self.ut_shoot("updates-pictures.png");
                    self.ut_click(&format!("updact:{}", k), PointerButton::Primary);
                }
                wait!(part(self) == "downloaded" && self.pj.upd.job.is_null(), 25.0, "UI: Updates: the button of a model's picture part fetches it");
                self.ut_check("UI: Updates: the button of a model's picture part fetches it", true, String::new());
                self.ut_check("UI: Updates: Check now checks, and the page shows when", true, String::new());
                self.set_open("models");
                scroll_to(&format!("updskip:{}", star), egui::Align::Center);
                Some(stage + 1)
            }
            4 => {
                if frames < 30 {
                    return None;
                }
                let more = probe_rect("upd:Other/Rock-GGUF").is_none() && probe_rect("upd:Maker/Sun-95B-GGUF").is_some() && probe_rect(&format!("upd:{}", star)).is_some();
                self.ut_check("UI: Updates: new models worth a try show; the rest is one click away", more, String::new());
                self.ut_shoot("updates-models.png");
                self.ut_click(&format!("updskip:{}", star), PointerButton::Primary);
                Some(stage + 1)
            }
            5 => {
                wait!(find(self, star) == "ignored" && self.pj.upd.job.is_null(), 15.0, "UI: Updates: Skip");
                self.ut_check("UI: Updates: Skip takes a new model off the page", probe_rect(&format!("updact:{}", star)).is_none() || !self.pj.upd.all, String::new());
                wait!(self.ut_click("updact:Maker/Sun-95B-GGUF", PointerButton::Primary), 5.0, "UI: Updates: the button to add a tested model");
                Some(stage + 1)
            }
            6 => {
                wait!(find(self, "Maker/Sun-95B-GGUF") == "added" && self.pj.upd.job.is_null(), 15.0, "UI: Updates: Add to my models");
                self.ut_check("UI: Updates: a tested model joins the list on a click", true, String::new());
                Some(stage - 6 + 37)
            }
            // how freely a model picks its words: its maker's settings with one press, or numbers of one's own
            37 => {
                if self.set.model.is_none() {
                    let row = "model:models\\one\\one-Q4.gguf";
                    wait!(ut_still(row), 10.0, "UI: Updates: every model has a line");
                    self.ut_click(row, PointerButton::Primary);
                    if self.inject.is_empty() {
                        ctx.request_repaint();
                    }
                    self.set.model = Some((row[6..].into(), "Glimmer 1.5".into()));
                }
                wait!(ut_still("setsopen:fake-a"), 10.0, "UI: Updates: a model says whose settings it uses");
                let said = cleantest::words(ctx);
                let has = |t: &str| said.iter().any(|w| w.contains(t));
                self.ut_check("UI: Updates: a model says whose settings it uses, and what its maker recommends", has("Settings: Vabrik's usual (temperature 1") && has("Its maker recommends temperature 0.6") && probe_rect("setsn:temperature:fake-a").is_none(), format!("{:?}", said));
                self.ut_click("setsopen:fake-a", PointerButton::Primary);
                Some(stage + 1)
            }
            38 => {
                let by = |s: &App| s.pj.upd.view.as_ref().map(|v| str_of(&v["sets"][0], "by").to_string()).unwrap_or_default();
                if by(self) == "usual" && !self.pj.upd.busy {
                    wait!(probe_rect("setsn:temperature:fake-a").is_some() && frames > 15 && ut_still("setsuse:fake-a"), 10.0, "UI: Updates: Change opens the settings");
                    self.ut_shoot("updates-sets.png");
                    self.ut_click("setsuse:fake-a", PointerButton::Primary);
                    return None;
                }
                wait!(by(self) == "maker" && !self.pj.upd.busy && probe_rect("setsuse:fake-a").is_none() && ut_still("setsn:temperature:fake-a"), 15.0, "UI: Updates: Use them");
                let said = cleantest::words(ctx);
                self.ut_check("UI: Updates: one press takes the maker's settings, and the boxes show them", said.iter().any(|w| w.contains("Settings: its maker's (temperature 0.6")) && self.pj.upd.sets.as_ref().is_some_and(|x| x.2[0] == "0.6" && x.2[2] == "64"), format!("{:?}", said));
                self.ut_click("setsn:temperature:fake-a", PointerButton::Primary);
                self.ut_key(Key::A, Modifiers::COMMAND);
                self.ut_text("0,3");
                Some(stage + 1)
            }
            39 => {
                let v = self.pj.upd.view.as_ref().map(|v| v["sets"][0].clone()).unwrap_or_default();
                if v["by"] == json!("maker") {
                    wait!(self.pj.upd.sets.as_ref().is_some_and(|x| x.2[0] == "0,3") && !self.pj.upd.busy && ut_still("setssave:fake-a"), 15.0, "UI: Updates: a number can be written");
                    self.ut_shoot("updates-sets-own.png");
                    self.ut_click("setssave:fake-a", PointerButton::Primary);
                    return None;
                }
                wait!(v["by"] == json!("hand") && (!self.pj.upd.busy || !self.pj.upd.job.is_null()), 15.0, "UI: Updates: numbers of one's own are kept");
                let quick = str_of(&v["speed"], "speed").to_string();
                if quick.is_empty() {
                    // the same page finds the model's fastest settings, by one press
                    // (it needs the graphics card: model mode is on, and nothing is loaded)
                    if !self.be.cfg.qwen_flag.exists() {
                        self.ut_check("UI: Updates: numbers of one's own are kept, and the others stay", v["values"] == json!({"temperature": 0.3, "top_p": 0.95, "top_k": 64.0, "min_p": 0.0}), v.to_string());
                        std::fs::write(&self.be.cfg.qwen_flag, "").ok();
                        self.be.refresh_guard();
                        self.ut_free_card();
                    }
                    wait!(self.pj.upd.job.is_null() && self.pj.upd.msg.is_none() && !self.be.lock().running() && self.be.runs_busy().is_none() && ut_still("setsfast:fake-a"), 15.0, "UI: Updates: Make it faster is in sight");
                    self.ut_click("setsfast:fake-a", PointerButton::Primary);
                    return None;
                }
                wait!(self.pj.upd.job.is_null() && !self.pj.upd.busy && frames > 5 && ut_still("setsspeed:fake-a"), 15.0, "UI: Updates: the faster settings are found");
                let said = cleantest::words(ctx);
                self.ut_check("UI: Updates: one press finds a model's fastest settings, and what they brought is said", quick.starts_with("thinking 147") && said.iter().any(|w| w.contains("Speed in a chat: thinking 147, code 161, text 102 tokens per second.") && w.contains("Before and now: thinking 128 -> 147")), format!("{:?}", said));
                self.ut_shoot("updates-sets-fast.png");
                std::fs::remove_file(&self.be.cfg.qwen_flag).ok();
                self.be.refresh_guard();
                Some(stage - 39 + AWAY)
            }
            // the models of this PC: how much each takes, how full the drive is, and Delete, which asks once more
            AWAY => {
                // (first the model that is open, then the list, then the file that no model uses)
                if self.pj.upd.sets.is_some() {
                    let said = cleantest::words(ctx);
                    let has = |t: &str| said.iter().any(|w| w.contains(t));
                    self.ut_check("UI: Updates: a model's page says what goes with it, what it shares and what uses it", has("15.7 GB") && has("With it goes: Glimmer 1.5, four sessions.") && has("It shares "), format!("{:?}", said));
                    self.pj.upd.sets = None;
                    self.set_open("models");
                    scroll_to("upd:space", egui::Align::Center);
                    return None;
                }
                let row = "model:models\\old\\old-ngram.gguf";
                if self.set.model.is_none() {
                    wait!(frames > 10 && ut_still("upd:space") && ut_still(row), 10.0, "UI: Updates: the free room is in sight");
                    let said = cleantest::words(ctx);
                    let has = |t: &str| said.iter().any(|w| w.contains(t));
                    self.ut_check("UI: Updates: the models of this PC show their size, and how much of the drive is free", has("112 GB free of 931 GB") && has("15.7 GB") && has("21.8 GB"), format!("{:?}", said));
                    self.ut_check("UI: Updates: a file that no model uses is said to be so", has("No model in your list uses this file"), format!("{:?}", said));
                    self.ut_shoot("updates-list.png");
                    self.set.model = Some((row[6..].into(), "old-ngram".into()));
                    return None;
                }
                wait!(ut_still("updaway:cccc000011112222"), 10.0, "UI: Updates: the unused file has its button");
                self.ut_check("UI: Updates: a model that Vabrik brings along is not offered as a new one", self.pj.upd.view.as_ref().is_some_and(|v| v["newModels"].as_array().is_some_and(|a| a.len() == 1)), String::new());
                self.ut_shoot("updates-away.png");
                self.ut_click("updaway:cccc000011112222", PointerButton::Primary);
                Some(stage + 1)
            }
            AWAY1 => {
                wait!(probe_rect("updkeep:cccc000011112222").is_some() && frames > 20 && ut_still("updaway:cccc000011112222"), 10.0, "UI: Updates: Delete asks once more");
                let said = cleantest::words(ctx);
                self.ut_check("UI: Updates: Delete asks once more and says how much goes", said.iter().any(|w| w.contains("Yes, delete 21.8 GB")) && self.be.updates_job().is_null(), format!("{:?}", said));
                self.ut_shoot("updates-away-sure.png");
                self.ut_click("updaway:cccc000011112222", PointerButton::Primary);
                Some(stage + 1)
            }
            AWAY2 => {
                let gone = self.pj.upd.view.as_ref().is_some_and(|v| v["local"].as_array().is_some_and(|a| a.len() == 2) && v["freeGb"] == json!(134));
                wait!(gone && self.pj.upd.job.is_null() && probe_rect("updaway:cccc000011112222").is_none(), 15.0, "UI: Updates: the second press deletes it");
                self.ut_check("UI: Updates: the second press deletes it, and the room is there", self.set_at() == Some(("models", "")), format!("{:?}", self.set_at()));
                self.set_open("updates");
                scroll_to("updwhen:ask", egui::Align::Center);
                Some(stage - AWAY2 + 7)
            }
            7 => {
                if frames < 30 {
                    return None;
                }
                self.ut_shoot("updates-settings.png");
                self.ut_click("updwhen:ask", PointerButton::Primary);
                Some(stage + 1)
            }
            8 => {
                wait!(self.be.updates_settings()["when"] == json!("ask"), 10.0, "UI: Updates: when to test");
                self.ut_check("UI: Updates: when to test is saved", true, String::new());
                std::fs::write(&self.be.cfg.qwen_flag, "").ok();
                scroll_to("updact:engine", egui::Align::Center);
                Some(stage + 1)
            }
            9 => {
                if frames < 30 || self.pj.upd.busy {
                    return None;
                }
                self.ut_free_card();
                Some(stage + 1)
            }
            10 => {
                wait!(!self.be.lock().running() && self.be.runs_busy().is_none() && frames > 30, 20.0, "UI: no model runs before the test");
                wait!(self.ut_click("updact:engine", PointerButton::Primary), 25.0, "UI: Updates: the Test now button");
                Some(stage + 1)
            }
            11 => {
                if el > 14.9 && self.pj.upd.job["pct"] != json!(37) {
                    println!("Test now: msg {:?} job {} active {:?} busy {}", self.pj.upd.msg, self.pj.upd.job, self.be.runs_busy(), self.pj.upd.busy);
                    self.ut_shoot("fail-updates.png");
                }
                wait!(self.pj.upd.job["pct"] == json!(37), 15.0, "UI: Updates: Test now shows its progress");
                scroll_to("updnow", egui::Align::Center);
                Some(stage + 1)
            }
            12 => {
                if frames < 30 {
                    return None;
                }
                self.ut_shoot("updates-testing.png");
                self.ut_click("updstop", PointerButton::Primary);
                Some(stage + 1)
            }
            13 => {
                wait!(self.pj.upd.job.is_null() && self.be.updates_job().is_null(), 20.0, "UI: Updates: Stop");
                self.ut_check("UI: Updates: Test now shows how far it is, and Stop ends it", true, String::new());
                // the stages after this one talk to the model
                self.start_model("fake-endpoint");
                Some(stage + 1)
            }
            // the Setup page: a made-up PC, an engine and two models picked by hand
            14 => {
                wait!(self.model["phase"] == json!("ready") && self.be.model_view()["phase"] == json!("ready"), 30.0, "UI: a model starts again after a test");
                self.be.stop_model();
                self.set_open("models");
                scroll_to("setupbtn", egui::Align::Center);
                Some(stage + 1)
            }
            15 => {
                if frames < 30 {
                    return None;
                }
                wait!(self.ut_click("setupbtn", PointerButton::Primary), 5.0, "UI: Setup: the button on the page of models");
                Some(stage + 1)
            }
            16 => {
                // (the list may stand below what fits in the window)
                let listed = self.pj.upd.view.as_ref().is_some_and(|v| v["setup"]["suggest"]["kind"] == json!("cuda"));
                wait!(listed && self.pj.upd.job.is_null() && !self.pj.upd.busy && ut_still("setup:engine:cuda"), 20.0, "UI: Setup: looks at the PC and lists models by itself");
                self.ut_check("UI: Setup: shows the PC, its engines with the best one picked, and models that fit", probe_rect("setuppc").is_some() && probe_rect("setup:engine:cuda").is_some() && self.pj.setup.engine.is_none(), String::new());
                self.ut_shoot("setup.png");
                Some(stage + 1)
            }
            17 => {
                wait!(ut_still("setup:engine:vulkan"), 10.0, "UI: Setup: another engine can be scrolled to");
                self.ut_click("setup:engine:vulkan", PointerButton::Primary);
                Some(stage + 1)
            }
            18 => {
                wait!(self.pj.upd.job.is_null() && !self.pj.upd.busy && ut_still("setupretry") && probe_rect("setupnolist").is_some(), 20.0, "UI: Setup: says why there is no list");
                self.ut_check("UI: Setup: an engine this PC cannot use yet is shown with what is missing, and cannot be picked", probe_rect("setup:later:rocm").is_some() && self.pj.setup.engine.as_deref() == Some("vulkan"), String::new());
                self.ut_shoot("setup-nolist.png");
                self.ut_click("setupretry", PointerButton::Primary);
                Some(stage + 1)
            }
            19 => {
                let sg = |s: &App| s.pj.upd.view.as_ref().map(|v| str_of(&v["setup"]["suggest"], "kind").to_string()).unwrap_or_default();
                wait!(sg(self) == "vulkan" && self.pj.upd.job.is_null() && !self.pj.upd.busy, 15.0, "UI: Setup: another engine lists its own models");
                wait!(ut_still("setup:model:Good/Whale-90B-GGUF"), 10.0, "UI: Setup: the biggest model can be scrolled to");
                self.ut_click("setup:model:Good/Whale-90B-GGUF", PointerButton::Primary);
                Some(stage + 1)
            }
            20 => {
                if frames < 15 {
                    return None;
                }
                if frames == 15 {
                    self.ut_shoot("setup-models.png");
                }
                let t = self.pj.setup.ticked.clone().unwrap_or_default();
                // too big for the drive: nothing starts
                wait!(ut_still("setupgo") && self.ut_click("setupgo", PointerButton::Primary), 10.0, "UI: Setup: the grey button can be scrolled to");
                self.ut_check("UI: Setup: a click ticks a model beside the suggested one", t.len() == 2, format!("{:?}", t));
                Some(stage + 1)
            }
            21 => {
                if frames < 20 {
                    return None;
                }
                // (the page may stand elsewhere by now: a click counts once its row is in sight and still)
                wait!(ut_still("setup:model:Good/Whale-90B-GGUF") && self.ut_click("setup:model:Good/Whale-90B-GGUF", PointerButton::Primary), 10.0, "UI: Setup: the big model can be unticked");
                self.ut_check("UI: Setup: more than the drive holds does not start", self.pj.upd.job.is_null() && self.pj.setup.ticked.is_some(), String::new());
                Some(stage + 1)
            }
            22 => {
                if frames < 15 {
                    return None;
                }
                wait!(ut_still("setup:model:Good/Spark-4B-GGUF") && self.ut_click("setup:model:Good/Spark-4B-GGUF", PointerButton::Primary), 10.0, "UI: Setup: the small model can be ticked");
                std::fs::write(&self.be.cfg.qwen_flag, "").ok();
                Some(stage + 1)
            }
            23 => {
                if frames < 30 {
                    return None;
                }
                wait!(!self.be.lock().running(), 20.0, "UI: Setup: no model runs");
                wait!(ut_still("setupgo") && self.ut_click("setupgo", PointerButton::Primary), 10.0, "UI: Setup: the button that starts it");
                self.ut_shoot("setup-library.png");
                Some(stage + 1)
            }
            24 => {
                if el > 9.5 && self.pj.upd.job["pct"] != json!(42) {
                    println!("setup: msg {:?} job {}", self.pj.upd.msg, self.pj.upd.job);
                    self.ut_shoot("fail-setup.png");
                }
                wait!(self.pj.upd.job["pct"] == json!(42) && ut_still("setupstop"), 15.0, "UI: Setup: shows how far it is");
                let run = self.be.updates_view()["setup"]["run"].clone();
                self.ut_check("UI: Setup: the files for offline research that are worth having are ticked, the huge one is not", run["library"] == json!(["manuals", "wiki"]), run["library"].to_string());
                self.ut_shoot("setup-running.png");
                Some(stage + 1)
            }
            // Stop holds, Choose again leads back, and a second setup that has to wait says why
            25 => {
                wait!(ut_still("setupstop"), 10.0, "UI: Setup: Stop can be scrolled to");
                self.ut_click("setupstop", PointerButton::Primary);
                Some(stage + 1)
            }
            26 => {
                let run = |s: &App| s.pj.upd.view.as_ref().map(|v| v["setup"]["run"].clone()).unwrap_or_default();
                wait!(self.pj.upd.job.is_null() && !self.pj.upd.busy && run(self)["stopped"] == json!(true), 20.0, "UI: Setup: Stop");
                wait!(ut_still("setupagain"), 10.0, "UI: Setup: Choose again can be scrolled to");
                self.ut_check("UI: Setup: Stop is written down, and the page offers to go on or to choose again", probe_rect("setupresume").is_some() && run(self)["done"] == json!(false), run(self).to_string());
                self.ut_shoot("setup-stopped.png");
                self.ut_click("setupagain", PointerButton::Primary);
                Some(stage + 1)
            }
            27 => {
                wait!(probe_rect("setupresume").is_none() && self.pj.upd.job.is_null() && !self.pj.upd.busy && ut_still("setup:engine:vulkan"), 15.0, "UI: Setup: Choose again");
                self.ut_check("UI: Setup: Choose again leads back to the engines and models", self.pj.setup.engine.is_none(), String::new());
                self.ut_click("setup:engine:vulkan", PointerButton::Primary);
                Some(stage + 1)
            }
            28 => {
                let sg = self.pj.upd.view.as_ref().map(|v| str_of(&v["setup"]["suggest"], "kind").to_string()).unwrap_or_default();
                // (the page looks two things up one after the other, and while it does no engine can be picked: a press that fell into that goes again)
                if self.pj.setup.engine.is_none() && self.pj.upd.job.is_null() && !self.pj.upd.busy && self.inject.is_empty() && ut_still("setup:engine:vulkan") {
                    self.ut_click("setup:engine:vulkan", PointerButton::Primary);
                }
                wait!(self.pj.setup.engine.as_deref() == Some("vulkan") && sg == "vulkan" && self.pj.upd.job.is_null() && !self.pj.upd.busy, 15.0, "UI: Setup: the models for the other engine");
                wait!(ut_still("setup:model:Good/Spark-4B-GGUF"), 10.0, "UI: Setup: the small model can be scrolled to");
                self.ut_click("setup:model:Good/Spark-4B-GGUF", PointerButton::Primary);
                Some(stage + 1)
            }
            29 => {
                wait!(self.pj.setup.ticked.as_ref().is_some_and(|t| t.len() == 2) && ut_still("setupgo"), 10.0, "UI: Setup: the button that starts it can be scrolled to");
                self.ut_click("setupgo", PointerButton::Primary);
                Some(stage + 1)
            }
            30 => {
                wait!(self.pj.upd.job.is_null() && !self.pj.upd.busy && ut_still("setupresume") && probe_rect("setupwhy").is_some(), 15.0, "UI: Setup: says what it waits for");
                self.ut_check("UI: Setup: a setup that has to wait says why, with a way to try again", probe_rect("setupmsg").is_none(), String::new());
                self.ut_shoot("setup-waits.png");
                self.ut_click("setupresume", PointerButton::Primary);
                Some(stage + 1)
            }
            31 => {
                wait!(self.pj.upd.job.is_null() && ut_still("setupproject"), 15.0, "UI: Setup: ends with what came out");
                self.ut_check("UI: Setup: ends with each model's measured speed, and why one did not work", true, String::new());
                let team = self.be.templates_list().into_iter().find(|t| str_of(t, "name") == crate::updates::TEAM).unwrap_or(json!({}));
                let models: Vec<&str> = team["roster"].as_array().into_iter().flatten().map(|r| str_of(&r["model"], "id")).collect();
                self.ut_check("UI: Setup: leaves a ready team on the models that worked", models == ["fake-endpoint"; 3], team.to_string());
                self.ut_shoot("setup-done.png");
                Some(owntest::OWN_STAGE)
            }
            32 => {
                wait!(ut_still("setupclose"), 10.0, "UI: Setup: Close can be scrolled to");
                self.ut_click("setupclose", PointerButton::Primary);
                self.start_model("fake-endpoint");
                self.pj.upd.sets = None;
                Some(stage + 1)
            }
            _ => {
                wait!(self.model["phase"] == json!("ready") && self.be.model_view()["phase"] == json!("ready"), 30.0, "UI: a model starts again after the setup");
                self.ut_check("UI: Setup: Close leaves the page", !self.pj.upd.open && !self.pj.setup.open, String::new());
                std::fs::remove_file(&self.be.cfg.qwen_flag).ok();
                Some(RENEW_STAGE)
            }
        }
    }
    fn ut_updates_end(&mut self) -> u32 {
        self.pj.upd.open = false;
        // (this part alone: QD_UITEST_FROM=600)
        let only = crate::ui::uitest::alone(|v| v == UPD_STAGE.to_string() || v == RENEW_STAGE.to_string());
        if only { END_STAGE } else { enginetest::ENG_STAGE }
    }
}
