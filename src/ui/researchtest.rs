// UI test: the Research page, with a stand-in model, stand-in search services and web pages (test\fake-web.mjs) and the
// stand-in updater for the offline library (test\fake-updates.py). Comes after the engine stages.
use super::super::{look::Look, updatesui::list};
use super::*;
pub(super) const RES_STAGE: u32 = 760;
const ASK: &str = "How tall is the Example Tower?";
static WEB: Mutex<Option<std::process::Child>> = Mutex::new(None);

fn stand_in(name: &str) -> PathBuf {
    std::env::current_exe().ok().and_then(|e| e.ancestors().map(|d| d.join("test").join(name)).find(|p| p.is_file())).unwrap_or_default()
}

impl App {
    fn ut_lib(&self, id: &str) -> Value {
        self.pj.res.view.as_ref().and_then(|v| v["library"]["list"].as_array()).and_then(|a| a.iter().find(|s| s["id"] == json!(id))).cloned().unwrap_or(Value::Null)
    }
    pub(super) fn ut_research(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        self.ut_check($name, false, format!("timed out after {} s at stage {}: job {} msg {:?}", $secs, stage, self.pj.upd.job, self.pj.res.msg));
                        self.ut_shoot("fail-research.png");
                        return Some(self.ut_research_end());
                    }
                    return None;
                }
            }};
        }
        let set = self.be.research_settings();
        let idle = self.pj.upd.job.is_null();
        match stage - RES_STAGE {
            0 => {
                let port = std::net::TcpListener::bind(("127.0.0.1", 0)).ok().and_then(|l| l.local_addr().ok()).map(|a| a.port()).unwrap_or(0);
                let me = format!("http://127.0.0.1:{}", port);
                let quiet = std::process::Stdio::null;
                if let Ok(c) = std::process::Command::new(&self.be.cfg.node).arg(stand_in("fake-web.mjs")).arg(port.to_string()).stdin(quiet()).stdout(quiet()).stderr(quiet()).spawn() {
                    self.ut.as_ref().unwrap().results.lock().unwrap().pids.push(c.id());
                    *WEB.lock().unwrap() = Some(c);
                }
                let bases: serde_json::Map<String, Value> = crate::research::SOURCES.iter().map(|s| (s.0.to_string(), json!(me))).collect();
                unsafe {
                    std::env::set_var("QD_RESEARCH_TEST", json!({"testHost": format!("127.0.0.1:{}", port), "bases": bases}).to_string());
                    std::env::set_var("QD_UPDATES_PY", stand_in("fake-updates.py"));
                }
                let card = json!({"id": "small", "label": "Small research model", "description": "test", "kind": "endpoint", "endpoint": {"baseUrl": format!("{}/v1", me)}, "roles": ["research"],
                    "api": {"modelId": "fake", "contextWindow": 32768, "maxTokens": 4096, "reasoning": true, "thinkingLevels": ["off"], "effortDefault": "off"}, "guard": {"budgetChars": 40000}, "notes": "test only"});
                std::fs::write(self.be.cfg.cards.join("small.json"), card.to_string()).ok();
                // (the setup stages took the ticks with them: this is a first look at the page)
                self.pj.res.ticked = None;
                wait!(self.ut_click("research", PointerButton::Primary), 5.0, "UI: the Research row in the sidebar");
                Some(stage + 1)
            }
            1 => {
                wait!(self.pj.res.view.is_some() && self.ut_lib("manuals").is_object() && idle && probe_rect("resq").is_some(), 20.0, "UI: the Research page loads, with Kiwix's list");
                if frames < 25 {
                    return None;
                }
                let v = self.pj.res.view.clone().unwrap_or_default();
                self.ut_check("UI: Research: the page says which model answers", v["answers"] == json!("Small research model"), v["answers"].to_string());
                let card = probe_rect("resmodelcard");
                let ask = probe_rect("resask");
                let wide = ctx.content_rect().right();
                self.ut_check("UI: Research: the page is not wider than the window", card.is_some_and(|r| r.right() < wide - 8.0) && ask.is_some_and(|r| r.right() < wide - 8.0), format!("card {:?} ask {:?} window {}", card, ask, wide));
                self.ut_shoot("research.png");
                self.ut_click("resq", PointerButton::Primary);
                self.ut_text(ASK);
                Some(stage + 1)
            }
            2 => {
                wait!(self.pj.res.q == ASK, 5.0, "UI: Research: the question can be typed");
                self.ut_key(Key::Enter, Modifiers::NONE);
                Some(stage + 1)
            }
            // the question opens as a chat of its own, and the answer names its page and shows the words
            3 => {
                let text = cur_conv(self).filter(|c| !c.working).map(all_text).unwrap_or_default();
                wait!(self.cur_research() && text.contains("321 metres tall. [1](") && text.contains("**Sources**"), 45.0, "UI: Research: Enter asks, and the answer comes in a chat of its own");
                if frames < 20 {
                    return None;
                }
                self.ut_check("UI: Research: Enter asks, and the answer comes in a chat of its own", !self.pj.res.open && self.pj.res.q.is_empty(), String::new());
                self.ut_check("UI: Research: a sentence that is not on the page is not in the answer", !text.contains("It was painted blue"), text.chars().rev().take(700).collect::<String>().chars().rev().collect());
                self.ut.as_mut().unwrap().req = self.cur.clone().unwrap_or_default();
                self.ut_shoot("research-answer.png");
                Some(stage + 1)
            }
            4 => {
                let id = self.ut.as_ref().unwrap().req.clone();
                wait!(self.row(&id).is_some_and(|r| r["research"] == json!(true) && str_of(&r, "folder").contains("127.0.0.1")), 15.0, "UI: Research: the chat's row in the sidebar names the sites of its answer");
                self.ut_check("UI: Research: the chat's row in the sidebar names the sites of its answer", true, String::new());
                self.cur = None;
                Some(stage + 1)
            }
            // the start page offers work to go on with, not questions
            5 => {
                if frames < 20 {
                    return None;
                }
                let id = self.ut.as_ref().unwrap().req.clone();
                self.ut_check("UI: Research: a question is not among the work to pick up on the start page", probe_rect(&format!("welcome:{}", id)).is_none(), String::new());
                self.ut_click("research", PointerButton::Primary);
                Some(stage + 1)
            }
            6 => {
                wait!(self.pj.res.open && ut_still("resdepth:deep"), 10.0, "UI: Research: the page opens again");
                self.ut_click("resdepth:deep", PointerButton::Primary);
                Some(stage + 1)
            }
            7 => {
                wait!(set["depth"] == json!("deep") && ut_still("ressrc:hackernews"), 10.0, "UI: Research: how deep it looks can be chosen");
                self.ut_shoot("research-asked.png");
                self.ut_click("ressrc:hackernews", PointerButton::Primary);
                Some(stage + 1)
            }
            8 => {
                wait!(set["sources"]["hackernews"] == json!(false) && ut_still("reskey"), 10.0, "UI: Research: a source can be switched off");
                self.ut_check("UI: Research: how deep it looks and what it uses are kept", true, String::new());
                self.ut_shoot("research-sources.png");
                self.ut_click("reskey", PointerButton::Primary);
                self.ut_text("made-up-search-key-0123456789");
                Some(stage + 1)
            }
            9 => {
                if frames < 10 {
                    return None;
                }
                wait!(ut_still("reskeysave") && self.ut_click("reskeysave", PointerButton::Primary), 20.0, "UI: Research: a key can be saved");
                Some(stage + 1)
            }
            10 => {
                let brave = self.pj.res.view.as_ref().and_then(|v| list(&v["sources"]).iter().find(|s| s["id"] == json!("brave")).cloned()).unwrap_or_default();
                wait!(brave["key"] == json!(true) && ut_still("resvia:codex"), 10.0, "UI: Research: a key switches its search service on");
                let shown = self.pj.res.view.as_ref().is_some_and(|v| v.to_string().contains("made-up-search-key"));
                self.ut_check("UI: Research: a key switches its search service on, and the page never has it again", brave["ready"] == json!(true) && !shown && self.pj.res.key.is_empty(), brave.to_string());
                let plan = self.pj.res.view.as_ref().and_then(|v| list(&v["sources"]).iter().find(|s| s["id"] == json!("plan")).cloned()).unwrap_or_default();
                self.ut_check("UI: Research: the owner's AI subscription is one of the sources, off until the owner switches it on, with Claude, Gemini and Codex to pick from", plan["on"] == json!(false) && probe_rect("resrow:plan").is_some() && ["claude", "gemini", "codex"].iter().all(|v| probe_rect(&format!("resvia:{}", v)).is_some()), plan.to_string());
                let out = plan["ready"] != json!(true) && plan["on"] == json!(false);
                self.ut_check("UI: Research: where the subscription is signed out, Sign in stands in its row", !out || probe_rect("claude:enter").is_some(), plan.to_string());
                self.ut_shoot("research-plan.png");
                Some(stage + 1)
            }
            // ---- the offline library
            11 => {
                let has = self.pj.res.view.as_ref().is_some_and(|v| list(&v["sources"]).iter().any(|s| s["id"] == json!("brave") && s["key"] == json!(true)));
                if has && self.inject.is_empty() && ut_still("reskeydrop") {
                    self.ut_click("reskeydrop", PointerButton::Primary);
                }
                wait!(!has && ut_still("setup:lib:everything"), 10.0, "UI: Research: the key can be taken away");
                self.ut_check("UI: Research: what is worth having is ticked to begin with", self.pj.res.ticked.is_none(), format!("{:?}", self.pj.res.ticked));
                self.ut_click("setup:lib:everything", PointerButton::Primary);
                Some(stage + 1)
            }
            12 => {
                wait!(self.pj.res.ticked.as_ref().is_some_and(|t| t.len() == 3) && ut_still("libget"), 10.0, "UI: Research: a set of the library can be ticked");
                self.ut_click("libget", PointerButton::Primary);
                Some(stage + 1)
            }
            13 => {
                if frames < 25 {
                    return None;
                }
                self.ut_check("UI: Research: more than the drive holds is not downloaded", idle && self.pj.res.ticked.as_ref().is_some_and(|t| t.len() == 3), format!("{:?}", self.pj.res.ticked));
                self.ut_shoot("research-library.png");
                wait!(ut_still("setup:lib:everything"), 10.0, "UI: Research: the big set can be scrolled to");
                self.ut_click("setup:lib:everything", PointerButton::Primary);
                Some(stage + 1)
            }
            14 => {
                wait!(self.pj.res.ticked.as_ref().is_some_and(|t| t.len() == 2) && ut_still("libget"), 10.0, "UI: Research: a tick can be taken away");
                self.ut_click("libget", PointerButton::Primary);
                Some(stage + 1)
            }
            15 => {
                wait!(self.pj.upd.job["pct"] == json!(40) && ut_still("libstop"), 15.0, "UI: Research: a download shows how far it is");
                self.ut_check("UI: Research: a download shows how far it is, with a way to stop it", true, String::new());
                self.ut_shoot("research-download.png");
                Some(stage + 1)
            }
            // one set arrived, the other did not: said, with a way to go on
            16 => {
                wait!(idle && self.ut_lib("manuals")["have"] == json!(true) && ut_still("libresume"), 20.0, "UI: Research: what is not here yet is said");
                self.ut_check("UI: Research: a set that did not arrive is named, with a way to go on", probe_rect("libwhy").is_some() && self.ut_lib("wiki")["have"] == json!(false), String::new());
                self.ut_shoot("research-library-part.png");
                self.ut_click("libresume", PointerButton::Primary);
                Some(stage + 1)
            }
            17 => {
                wait!(idle && self.ut_lib("wiki")["have"] == json!(true) && ut_still("libdrop:manuals"), 20.0, "UI: Research: Go on fetches the rest");
                self.ut_check("UI: Research: Go on fetches the rest", probe_rect("libwhy").is_none(), String::new());
                self.ut_click("libdrop:manuals", PointerButton::Primary);
                Some(stage + 1)
            }
            18 => {
                wait!(ut_still("libdropno:manuals"), 10.0, "UI: Research: deleting asks first");
                let file = self.be.cfg.state_dir.join("library").join("devdocs_en_tower_2026-12.zim");
                self.ut_check("UI: Research: deleting a set asks first", file.is_file(), file.display().to_string());
                self.ut_shoot("research-delete.png");
                self.ut_click("libdropyes:manuals", PointerButton::Primary);
                Some(stage + 1)
            }
            19 => {
                let file = self.be.cfg.state_dir.join("library").join("devdocs_en_tower_2026-12.zim");
                wait!(!file.exists() && idle && self.ut_lib("manuals")["some"] == json!(false), 20.0, "UI: Research: Delete it takes the set off this PC");
                self.ut_check("UI: Research: Delete it takes the set off this PC", self.ut_lib("wiki")["have"] == json!(true), String::new());
                scroll_to("resq", egui::Align::Min);
                self.look_set(ctx, Look { palette: 4, light: true, tex: None, gradient: true });
                Some(stage + 1)
            }
            20 => {
                wait!(ut_still("resq"), 10.0, "UI: Research: the top of the page");
                if frames < 25 {
                    return None;
                }
                self.ut_shoot("research-light.png");
                Some(stage + 1)
            }
            21 => {
                if frames < 6 {
                    return None;
                }
                let id = self.ut.as_ref().unwrap().req.clone();
                self.select(&id);
                Some(stage + 1)
            }
            22 => {
                if frames < 30 {
                    return None;
                }
                self.ut_shoot("research-answer-light.png");
                self.look_set(ctx, Look::default());
                Some(RES_STAGE + 40)
            }
            // ---- a local model that asks the web while it works (lookup.rs): off, then with a card for each question
            40 => {
                wait!(self.ut_click("research", PointerButton::Primary), 5.0, "UI: Research: the page once more");
                Some(stage + 1)
            }
            41 => {
                wait!(self.pj.res.open && ut_still("policy:app:localWeb:ask") && probe_rect("resmodels").is_some(), 15.0, "UI: Research: what the other models may look up is on the page");
                let v = self.be.policies_view(None);
                let at = |k: &str| list(&v["list"]).iter().find(|x| x["key"] == json!(k)).map(|x| x["value"].clone()).unwrap_or_default();
                self.ut_check("UI: Research: for the other models the web starts off and the offline library on", at("localWeb") == json!("off") && at("localLibrary") == json!(true), v.to_string());
                let fits = probe_rect("policy:app:localWeb:on").is_some_and(|r| r.right() < ctx.content_rect().right() - 8.0);
                self.ut_check("UI: Research: its three choices are in one row inside the window, and no other policy is on this page", fits && probe_rect("policy:app:gitCommit").is_none(), format!("{:?}", probe_rect("policy:app:localWeb:on")));
                self.ut_shoot("research-models.png");
                self.ut_click("policy:app:localWeb:ask", PointerButton::Primary);
                Some(stage + 1)
            }
            42 => {
                wait!(self.be.policy_effective("")["localWeb"] == json!("ask") && !self.sending, 10.0, "UI: Research: \"Ask me first\" can be chosen");
                let _ = self.be.research_set("source:hackernews", &json!(true));
                let dir = self.be.cfg.state_dir.join("look-ups");
                let _ = std::fs::create_dir_all(&dir);
                self.pj.res.open = false;
                self.cur = None;
                // (a card that is only for the Research page answers no chat: here it may)
                let f = self.be.cfg.cards.join("small.json");
                let mut card = crate::util::read_json(&f).unwrap_or_default();
                card["roles"] = json!([]);
                std::fs::write(&f, card.to_string()).ok();
                self.choose("local", "small");
                let was = std::mem::replace(&mut self.folder, dir.to_string_lossy().into_owned());
                self.msg = format!("CHAT research {}", ASK);
                self.send();
                self.folder = was;
                Some(stage + 1)
            }
            43 => {
                let req = cur_conv(self).and_then(|c| c.items.iter().rev().find_map(|i| if let convo::Kind::Approval(a) = &i.kind { Some(a.req_id.clone()) } else { None })).unwrap_or_default();
                wait!(!req.is_empty() && probe_rect(&format!("approvalquestion:{}", req)).is_some() && ut_still(&format!("allow:{}", req)), 40.0, "UI: Look-ups: the owner sees the question on a card before it goes out");
                self.ut_check("UI: Look-ups: the owner sees the question on a card before it goes out", true, String::new());
                self.ut_shoot("lookup-card.png");
                self.ut_click(&format!("allow:{}", req), PointerButton::Primary);
                Some(stage + 1)
            }
            44 => {
                let text = cur_conv(self).filter(|c| !c.working).map(all_text).unwrap_or_default();
                wait!(text.contains("I was told:") && ut_still("work"), 60.0, "UI: Look-ups: the model goes on with the checked answer");
                self.ut_check("UI: Look-ups: the model goes on with the checked answer", text.contains("Vabrik searched the web") && cur_conv(self).is_some_and(|c| c.items.iter().any(|i| matches!(&i.kind, convo::Kind::Asst(p) if p.iter().any(|p| matches!(p, convo::Part::Tool(t) if t.result.as_deref().is_some_and(|r| r.contains("321 metres tall. [1]"))))))), text.clone());
                self.ut_click("work", PointerButton::Primary);
                Some(stage + 1)
            }
            45 => {
                if frames < 25 {
                    return None;
                }
                self.ut_shoot("lookup-answer.png");
                self.ut_click("research", PointerButton::Primary);
                Some(stage + 1)
            }
            46 => {
                wait!(self.pj.res.open && ut_still("reslist:Asked by your models"), 15.0, "UI: Research: questions the models asked are a list of their own");
                let asked: Vec<&Value> = self.sessions.iter().filter(|r| !str_of(r, "asked").is_empty()).collect();
                self.ut_check("UI: Research: questions the models asked are a list of their own", asked.len() == 1 && probe_rect("reslist:Your questions").is_some() && probe_rect(&format!("row:{}", str_of(asked[0], "id"))).is_some(), format!("{:?}", asked));
                self.ut_shoot("research-asked-by-models.png");
                let r = self.be.app_policy_set("localWeb", &json!("off"));
                self.ut_check("UI: (tidy) the web is off again for the tests that follow", r.is_ok(), String::new());
                self.pj.policies.remove("");
                Some(RES_STAGE + 23)
            }
            23 => {
                if frames < 6 {
                    return None;
                }
                Some(self.ut_research_end())
            }
            // (some frames later than the end, so that a picture of what went wrong still shows the page)
            27 => {
                if frames < 8 {
                    return None;
                }
                self.pj.res.open = false;
                self.look_set(ctx, Look::default());
                self.stop_model();
                Some(stage + 1)
            }
            28 => {
                if self.model["phase"] != json!("stopped") && el < 20.0 {
                    return None;
                }
                std::fs::remove_file(self.be.cfg.cards.join("small.json")).ok();
                self.start_model("fake-endpoint");
                Some(stage + 1)
            }
            // the stages after this one talk to the model
            _ => {
                if frames < 5 {
                    return None;
                }
                if (self.model["phase"] != json!("ready") || self.model["cardId"] != json!("fake-endpoint")) && el < 30.0 {
                    return None;
                }
                self.ut_check("UI: a model starts again after the research tests", el < 30.0, self.model.to_string());
                let first = self.ut.as_ref().unwrap().s1.clone();
                self.select(&first);
                Some(if std::env::var("QD_UITEST_RES_ONLY").as_deref() == Ok("1") { END_STAGE } else { attachtest::ATT_STAGE })
            }
        }
    }
    fn ut_research_end(&mut self) -> u32 {
        unsafe { std::env::remove_var("QD_RESEARCH_TEST") };
        if let Some(mut c) = WEB.lock().unwrap().take() {
            let _ = c.kill();
        }
        RES_STAGE + 27
    }
}
