// UI test: a paid service (serviceui.rs) from Accounts to an answer in a chat, with a stand-in for the service on this PC: a wrong
// key, the right one, a model without a price, the limit, the chat, and away again. No real key, and nothing leaves this PC.
use super::*;
use super::super::pickui::Fly;
use crate::selftest::service_t::{Fake, KEY};
pub(super) const SVC_STAGE: u32 = 1300;
static SUB: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static STAND_IN: std::sync::OnceLock<Fake> = std::sync::OnceLock::new();

impl App {
    pub(super) fn ut_service(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == SVC_STAGE.to_string());
        let end = if only { END_STAGE } else { backtest::BACK_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 20.0 {
                        let s = &self.pj.svc;
                        self.ut_check($name, false, format!("timed out at stage {}: {:?} busy {:?} msg {:?} on {:?} view {:?}", stage, (&s.known, &s.name, &s.base, s.ok), s.busy, s.msg, s.on, s.view));
                        self.ut_shoot(&format!("fail-service-{}.png", stage));
                        (self.pj.setup.open, self.pj.svc.open) = (false, false);
                        return Some(end);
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
        let write = |a: &mut App, key: &str, t: &str| {
            a.ut_click(key, PointerButton::Primary);
            a.ut_key(Key::A, Modifiers::COMMAND);
            a.ut_text(t);
        };
        let next = Some(stage + 1);
        let fake = STAND_IN.get_or_init(Fake::start);
        let idle = self.pj.svc.busy.is_none();
        match stage - SVC_STAGE {
            0 => {
                self.start_page();
                self.set_open("accounts");
                next
            }
            1 => {
                scroll_to("svcadd", egui::Align::Center);
                wait!(ut_still("svcadd"), "UI: paid services: Accounts offers one");
                self.ut_click("svcadd", PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.pj.svc.open && ut_still("svcpick:own") && !self.pj.svc.models.is_empty(), "UI: paid services: the page opens");
                let (s, seen) = (&self.pj.svc, probe_rect("setup:svcmodel:deepseek-chat").is_some() || self.pj.svc.models.iter().any(|m| probe_rect(&format!("setup:svcmodel:{}", str_of(m, "id"))).is_some()));
                let ok = s.known == "deepseek" && s.key.is_empty() && !s.ok && s.on.is_empty() && s.models.iter().all(|m| m["cost"].is_object()) && seen;
                self.ut_check("UI: paid services: DeepSeek comes first, and its models and prices are there before a key is", ok, format!("{} {:?} {}", self.pj.svc.known, self.pj.svc.on, seen));
                whole(self, "UI: paid services: the page is whole");
                self.ut_shoot("service-deepseek.png");
                self.ut_click("svcpick:own", PointerButton::Primary);
                next
            }
            3 => {
                wait!(ut_still("svcname"), "UI: paid services: another address can be given");
                write(self, "svcname", "Stand-in");
                next
            }
            4 => {
                wait!(self.pj.svc.name == "Stand-in" && ut_still("svcbase"), "UI: paid services: its name is written");
                write(self, "svcbase", &format!("http://127.0.0.1:{}/v1", fake.port));
                next
            }
            5 => {
                wait!(self.pj.svc.base.ends_with("/v1") && ut_still("svckey"), "UI: paid services: its address is written");
                write(self, "svckey", "sk-wrong");
                next
            }
            6 => {
                wait!(self.pj.svc.key == "sk-wrong" && ut_still("svcconnect"), "UI: paid services: a key is written");
                self.ut_click("svcconnect", PointerButton::Primary);
                next
            }
            7 => {
                wait!(idle && self.pj.svc.msg.is_some() && ut_still("svcwhy"), "UI: paid services: a wrong key is answered");
                let m = self.pj.svc.msg.clone().unwrap_or_default();
                self.ut_check("UI: paid services: a wrong key is said in plain words, and nothing can be added", m.contains("did not accept the key") && !self.pj.svc.ok, m);
                whole(self, "UI: paid services: ... on a page that is whole");
                self.ut_shoot("service-wrong-key.png");
                write(self, "svckey", KEY);
                next
            }
            8 => {
                wait!(self.pj.svc.key == KEY && ut_still("svcconnect"), "UI: paid services: the right key is written");
                self.ut_click("svcconnect", PointerButton::Primary);
                next
            }
            9 => {
                wait!(idle && self.pj.svc.ok && ut_still("setup:svcmodel:no-price"), "UI: paid services: the right key brings its models");
                self.ut_check("UI: paid services: those with a price are ticked, the one without is not", self.pj.svc.on.len() == 2 && !self.pj.svc.on.iter().any(|o| o == "no-price"), format!("{:?}", self.pj.svc.on));
                self.ut_click("setup:svcmodel:no-price", PointerButton::Primary);
                next
            }
            10 => {
                wait!(ut_still("svcin:no-price"), "UI: paid services: a model without a price asks for it");
                whole(self, "UI: paid services: the models are shown whole");
                self.ut_shoot("service-models.png");
                next
            }
            11 => {
                scroll_to("svcsave", egui::Align::Center);
                wait!(ut_still("svcsave"), "UI: paid services: Add is there");
                self.ut_click("svcsave", PointerButton::Primary);
                next
            }
            12 => {
                wait!(self.pj.svc.msg.is_some() && ut_still("setup:svcmodel:no-price"), "UI: paid services: ... and is not added without it");
                let m = self.pj.svc.msg.clone().unwrap_or_default();
                self.ut_check("UI: paid services: ... and is not added without it", m.contains("What does no-price cost") && self.pj.svc.open, m);
                self.ut_click("setup:svcmodel:no-price", PointerButton::Primary);
                next
            }
            13 => {
                scroll_to("svcsave", egui::Align::Center);
                wait!(self.pj.svc.on.len() == 2 && ut_still("svcsave"), "UI: paid services: it can be left out");
                self.ut_click("svcsave", PointerButton::Primary);
                next
            }
            14 => {
                wait!(!self.pj.svc.open && self.pj.svc.view.as_ref().is_some_and(|v| v.len() == 1) && ut_still("svc:stand-in:chat"), "UI: paid services: it is added");
                let v = self.pj.svc.view.clone().unwrap_or_default();
                let tried = v[0]["models"].as_array().is_some_and(|l| l.iter().all(|m| m["tried"] == json!("tools")));
                self.ut_check("UI: paid services: it stands under Accounts with what it cost and its limit, each model was tried once, and the key is in no field any more", tried && v[0]["usd"].as_f64().is_some_and(|u| u > 0.0) && self.pj.svc.key.is_empty() && !json!(v).to_string().contains(KEY), format!("{:?}", v));
                whole(self, "UI: paid services: the Accounts page is whole with it");
                self.ut_shoot("service-added.png");
                self.ut_click("svc:stand-in:chat", PointerButton::Primary);
                next
            }
            15 => {
                wait!(!self.pj.setup.open && ut_still("msgbox"), "UI: paid services: a chat with it can be started there");
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("hello");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            16 => {
                let said = self.cur_session().and_then(|s| self.be.chat_history(&s).ok()).map(|h| h["history"].to_string()).unwrap_or_default();
                wait!(said.contains("Paid words."), "UI: paid services: it answers in the chat");
                let asked = fake.posts().last().map(|r| (r.path.clone(), r.body["model"].clone()));
                self.ut_check("UI: paid services: it answers in the chat", asked == Some(("/v1/chat/completions".into(), json!("a/b:free"))), format!("{:?}", asked));
                next
            }
            17 => {
                if el < 0.8 {
                    ctx.request_repaint();
                    return None;
                }
                whole(self, "UI: paid services: the chat is whole");
                self.ut_shoot("service-chat.png");
                next
            }
            // the chat's subagents (subagents.rs), with the same stand-in
            18 => {
                self.pick.open = Some(Fly::Model);
                wait!(ut_still("helpers"), "UI: subagents: they stand in the model menu");
                self.ut_click("helpers", PointerButton::Primary);
                next
            }
            19 => {
                scroll_to("helper:service/stand-in/deep-1", egui::Align::Center);
                wait!(ut_still("helper:service/stand-in/deep-1"), "UI: subagents: every model that can answer is offered");
                let none = probe_rect("helper:none").is_some() || self.helper().is_none();
                self.ut_check("UI: subagents: a chat has none until one is chosen", none, String::new());
                whole(self, "UI: subagents: the list is whole");
                self.ut_shoot("subagents-list.png");
                self.ut_click("helper:service/stand-in/deep-1", PointerButton::Primary);
                next
            }
            20 => {
                wait!(self.helper().is_some_and(|h| h.2 == "Deep One") && !self.pick.helpers && ut_still("helpers"), "UI: subagents: the chosen one stands in the menu");
                whole(self, "UI: subagents: the menu is whole with it");
                self.ut_shoot("subagents-menu.png");
                self.pick.open = None;
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("@hand {\"tasks\": [\"@say the first half\", \"@say the second half\"]}");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            21 => {
                let row = self.cur.clone().and_then(|c| self.sessions.iter().find(|r| r["id"] == json!(c)).cloned()).unwrap_or_default();
                let subs = row["subs"].as_array().cloned().unwrap_or_default();
                let said = self.cur_session().and_then(|s| self.be.chat_history(&s).ok()).map(|h| h["history"].to_string()).unwrap_or_default();
                wait!(subs.len() == 2 && said.contains("REPORT the second half"), "UI: subagents: both report to the chat");
                // (two of a kind share one row, which a press opens)
                if SUB.lock().unwrap().is_empty() {
                    let both = format!("subs:{}||{}", str_of(&row, "id"), crate::subagents::ROLE);
                    wait!(ut_still(&both), "UI: subagents: they share one row under the chat");
                    self.ut_click(&both, PointerButton::Primary);
                    *SUB.lock().unwrap() = str_of(&subs[0], "id").to_string();
                    return None;
                }
                let key = format!("sub:{}", SUB.lock().unwrap());
                wait!(ut_still(&key), "UI: subagents: they stand under the chat in the list");
                whole(self, "UI: subagents: the chat is whole with them");
                self.ut_shoot("subagents-chat.png");
                self.ut_click(&key, PointerButton::Primary);
                next
            }
            22 => {
                wait!(ut_still("sub:parent"), "UI: subagents: one opens as a page of its own");
                whole(self, "UI: subagents: its page is whole");
                self.ut_shoot("subagents-one.png");
                self.ut_click("sub:parent", PointerButton::Primary);
                next
            }
            23 => {
                wait!(self.cur_session().is_some() && ut_still("msgbox"), "UI: subagents: and leads back to its chat");
                next
            }
            24 => {
                if self.set_at() != Some(("accounts", "")) {
                    if el < 0.6 {
                        ctx.request_repaint();
                        return None;
                    }
                    self.set_open("accounts");
                    self.svc_load();
                }
                scroll_to("svc:stand-in:change", egui::Align::Center);
                wait!(ut_still("svc:stand-in:change"), "UI: paid services: it can be changed");
                self.ut_click("svc:stand-in:change", PointerButton::Primary);
                next
            }
            25 => {
                scroll_to("svcremove", egui::Align::Center);
                wait!(self.pj.svc.open && ut_still("svcremove"), "UI: paid services: ... and taken away");
                whole(self, "UI: paid services: the page for a change is whole");
                self.ut_shoot("service-change.png");
                self.ut_click("svcremove", PointerButton::Primary);
                next
            }
            26 => {
                wait!(self.confirm.is_some() && ut_still("confirm:sure"), "UI: paid services: ... after a question that names it");
                self.ut_click("confirm:sure", PointerButton::Primary);
                next
            }
            _ => {
                wait!(!self.pj.svc.open && self.pj.svc.view.as_ref().is_some_and(|v| v.is_empty()), "UI: paid services: a removed one is gone");
                let left = self.be.catalogue().iter().any(|m| m["provider"] == json!("service"));
                self.ut_check("UI: paid services: a removed one is gone, from the list of models too", !left, String::new());
                self.pj.setup.open = false;
                self.start_page();
                Some(end)
            }
        }
    }
}
