// UI test: the menu of the models (pickui.rs): the favorites on top, a row with an arrow for each maker, its whole list from new to old, the
// star, a model that only the list has, and the same in the menu that every other page has.
use super::*;
use crate::ui::pickui::Fly;
pub(super) const PICK_STAGE: u32 = 1900;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl App {
    pub(super) fn ut_pick(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == PICK_STAGE.to_string());
        let end = if only { END_STAGE } else { waytest::WAY_STAGE };
        let says = |w: &str| cleantest::words(ctx).iter().any(|x| x.contains(w));
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 13.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-pick-{}.png", stage));
                    }
                    if el > 15.0 {
                        let more = format!("timed out at stage {}: open {:?} maker {:?} chosen {:?} alert {:?} words {:?}", stage, self.pick.open, self.pick.maker, self.chosen(), self.alert, cleantest::words(ctx));
                        self.ut_check($name, false, more);
                        return Some(PICK_STAGE + 29);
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
        let top = |k: &str| probe_rect(k).map(|r| r.top());
        let fav = |a: &App, id: &str| a.pick.cat["list"].as_array().into_iter().flatten().any(|m| m["id"] == json!(id) && m["fav"] == json!(true));
        match stage - PICK_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let _ = std::fs::create_dir_all(&self.be.cfg.claude_config).and_then(|_| std::fs::write(self.be.cfg.claude_config.join("fake-signed-in"), "ui test"));
                self.be.claude_check();
                let m = |id: &str, label: &str| crate::models::Model { id: id.into(), label: label.into(), levels: crate::claude::LEVELS.map(String::from).to_vec() };
                self.be.models_put("claude", &[m("claude-opus-5-6", "Claude Opus 5.6"), m("claude-fable-5-2", "Claude Fable 5.2"), m("claude-sonnet-5-6", "Claude Sonnet 5.6"), m("claude-fable-5-1", "Claude Fable 5.1"), m("claude-opus-4-8", "Claude Opus 4.8")]);
                self.start_page();
                self.set_place(None);
                self.choose("claude", "claude-sonnet-5-6");
                self.cat_load();
                next
            }
            1 => {
                wait!(self.pick.cat["list"].as_array().is_some_and(|l| l.iter().any(|m| m["id"] == json!("claude-opus-4-8") && m["ready"] == json!(true))) && ut_still("pill"), "UI: models: (setup) Claude is signed in and its list is here");
                self.ut_click("pill", PointerButton::Primary);
                next
            }
            2 => {
                wait!(ut_still("maker:claude:Claude"), "UI: models: Claude has a row with an arrow");
                let l = ["pick:claude/claude-opus-5-6", "maker:claude:Claude", "pick:local/fake-endpoint"].map(top);
                self.ut_check("UI: models: the favorites stand first, then the makers, then this PC's", says("Favorites") && l[0].is_some() && l[0] < l[1] && l[2].is_none_or(|y| Some(y) > l[1]), format!("{:?}", l));
                self.ut_check("UI: models: what is no favorite waits behind the arrow", probe_rect("pick:claude/claude-fable-5-1").is_none() && !says("Fable 5.1"), String::new());
                whole(self, "UI: models: the menu is whole");
                self.ut_shoot("models-menu.png");
                next
            }
            3 => {
                self.ut_click("maker:claude:Claude", PointerButton::Primary);
                next
            }
            4 => {
                wait!(ut_still("maker:back") && probe_rect("star:claude/claude-fable-5-1").is_some(), "UI: models: the arrow opens every model Claude serves");
                let l = ["claude-opus-5-6", "claude-sonnet-5-6", "claude-fable-5-2", "claude-opus-5-5", "claude-fable-5-1", "claude-opus-4-8"].map(|m| top(&format!("pick:claude/{}", m)));
                self.ut_check("UI: models: they stand from the newest to the oldest", l.iter().all(Option::is_some) && l.windows(2).all(|w| w[0] < w[1]), format!("{:?}", l));
                // (the list of this account does not name it: it can be chosen by hand, and Vabrik does not take it by itself)
                self.ut_check("UI: models: one that this account's list does not name says so", probe_rect("pick:claude/claude-mythos-5-2").is_some() && says("not on your account's list"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: models: a maker's list is whole");
                self.ut_shoot("models-maker.png");
                next
            }
            5 => {
                self.ut_click("star:claude/claude-fable-5-1", PointerButton::Primary);
                next
            }
            6 => {
                wait!(fav(self, "claude-fable-5-1") && self.be.catalogue().iter().any(|m| m["id"] == json!("claude-fable-5-1") && m["fav"] == json!(true)), "UI: models: the star makes one a favorite");
                self.ut_check("UI: models: the star chooses nothing and leaves the list open", self.pick.open == Some(Fly::Model) && self.pick.maker.is_some() && self.chosen().id == "claude-sonnet-5-6", format!("{:?}", self.chosen()));
                self.ut_click("maker:back", PointerButton::Primary);
                next
            }
            7 => {
                wait!(self.pick.maker.is_none() && ut_still("pick:claude/claude-fable-5-1"), "UI: models: it stands at the top now");
                self.ut_check("UI: models: a favorite says whose it is", says("Fable 5.1") && probe_rect("star:claude/claude-fable-5-1").is_none(), String::new());
                self.ut_click("maker:claude:Claude", PointerButton::Primary);
                next
            }
            8 => {
                wait!(ut_still("pick:claude/claude-opus-4-8"), "UI: models: (again) the whole list");
                self.ut_click("pick:claude/claude-opus-4-8", PointerButton::Primary);
                next
            }
            9 => {
                wait!(self.chosen().id == "claude-opus-4-8" && self.pick.open.is_none(), "UI: models: a press on one chooses it");
                wait!(ut_still("pill"), "UI: models: (again) the menu");
                self.ut_click("pill", PointerButton::Primary);
                next
            }
            10 => {
                wait!(ut_still("pick:claude/claude-opus-4-8"), "UI: models: the one that is chosen stands at the top, also when it is no favorite");
                self.ut_check("UI: models: ... and it is not made one", !fav(self, "claude-opus-4-8"), String::new());
                scroll_to("helpers", egui::Align::Center);
                next
            }
            11 => {
                wait!(ut_still("helpers"), "UI: models: the subagents have the same list");
                self.ut_click("helpers", PointerButton::Primary);
                next
            }
            12 => {
                wait!(ut_still("maker:claude:Claude") && probe_rect("helper:claude/claude-fable-5-1").is_some(), "UI: models: the subagents have the favorites and the arrows too");
                self.ut_click("maker:claude:Claude", PointerButton::Primary);
                next
            }
            13 => {
                wait!(ut_still("pick:claude/claude-fable-5-2"), "UI: models: every model can be a subagent");
                self.ut_click("pick:claude/claude-fable-5-2", PointerButton::Primary);
                next
            }
            14 => {
                wait!(self.helper().is_some_and(|h| h.1 == "claude-fable-5-2") && !self.pick.helpers, "UI: models: a press there sets the subagents, not the chat's model");
                self.ut_check("UI: models: ... and the chat's model stays", self.chosen().id == "claude-opus-4-8", format!("{:?}", self.chosen()));
                self.set_helper(None);
                self.pick.open = None;
                self.pj.dlg = Some(crate::ui::projui::NewProj { orch: "claude/claude-opus-5-6".into(), ..Default::default() });
                next
            }
            15 => {
                wait!(ut_still("np:orch"), "UI: models: the other pages' menu");
                self.ut_click("np:orch", PointerButton::Primary);
                next
            }
            16 => {
                wait!(ut_still("np:orch>claude:Claude"), "UI: models: the other pages' menu has the arrow too");
                self.ut_check("UI: models: ... with the favorites above it", top("np:orch=claude/claude-fable-5-1") < top("np:orch>claude:Claude") && probe_rect("np:orch=claude/claude-opus-4-8").is_none(), String::new());
                self.ut_click("np:orch>claude:Claude", PointerButton::Primary);
                next
            }
            17 => {
                wait!(probe_rect("np:orch=claude/claude-opus-4-8").is_some(), "UI: models: it opens in place");
                self.ut_shoot("models-combo.png");
                scroll_to("np:orch=claude/claude-opus-4-8", egui::Align::Center);
                next
            }
            18 => {
                wait!(ut_still("np:orch=claude/claude-opus-4-8"), "UI: models: it opens in place, and every model is there");
                self.ut_click("np:orch=claude/claude-opus-4-8", PointerButton::Primary);
                next
            }
            19 => {
                wait!(self.pj.dlg.as_ref().is_some_and(|d| d.orch == "claude/claude-opus-4-8"), "UI: models: a press there chooses it, and the menu closes");
                self.ut_check("UI: models: the menu closed", probe_rect("np:orch>claude:Claude").is_none() || el < 0.1, String::new());
                self.ut.as_mut().unwrap().look = 0;
                next
            }
            // (whose account of Claude's: accountstest.rs)
            20 => {
                self.ut_accs_menu(ctx, el)?;
                Some(PICK_STAGE + 29)
            }
            21..=28 => Some(PICK_STAGE + 29),
            _ => {
                self.pj.dlg = None;
                self.pick.open = None;
                self.pick.next = Default::default();
                for f in ["models.json", "favorites.json"] {
                    let _ = std::fs::remove_file(self.be.cfg.state_dir.join(f));
                }
                crate::models::load(&self.be.cfg);
                self.be.emit(json!({"t": "catalogue", "list": self.be.catalogue()}));
                self.alert = None;
                self.start_page();
                Some(end)
            }
        }
    }
}
