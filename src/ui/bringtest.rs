// UI test: "Bring chats over" (bringui.rs) on made-up chats of Claude Code's: from the menu to the page, one left out, the rest brought,
// the newest one opened, and the page again when all is here.
use super::super::pickui::Fly;
use super::*;
use crate::selftest::bring_t::{elsewhere, made_up};
pub(super) const BRING_STAGE: u32 = 1050;

impl App {
    pub(super) fn ut_bring(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        const END: u32 = BRING_STAGE + 8;
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 20.0 {
                        let what = format!("timed out at stage {}: open {} looking {} why {:?} done {:?}, words {:?}", stage, self.pj.bring.open, self.pj.bring.looking, self.pj.bring.why, self.pj.bring.done, cleantest::words(ctx));
                        self.ut_check($name, false, what);
                        self.ut_shoot(&format!("fail-bring-{}.png", stage));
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
        let shop = self.be.cfg.workspace.join("brought").join("shop");
        let folder = format!("claude|{}", shop.to_string_lossy().to_lowercase());
        let no = |n: u32| format!("claude:{:08}-0000-4000-8000-000000000000", n);
        match stage - BRING_STAGE {
            0 => {
                let game = self.be.cfg.workspace.join("brought").join("a game with a very long name, so long that it does not fit into one line of a window that is as narrow as this one can be");
                for d in [&shop, &game] {
                    let _ = std::fs::create_dir_all(d);
                }
                made_up(&self.be.cfg, 1, &shop, "The till counts wrong", &[("The till counts wrong. Why?", "It adds the tax twice. I took one of them out.")], 0);
                made_up(&self.be.cfg, 2, &shop, "Colours of the shop", &[("Make the shop blue", "It is blue now.")], 3);
                made_up(&self.be.cfg, 3, &game, "Jump higher", &[("Let the hare jump higher", "It jumps twice as high.")], 50);
                self.start_page();
                self.pick.open = Some(Fly::Foot);
                next
            }
            1 => {
                if self.set_at() != Some(("updates", "")) {
                    self.set_open("updates");
                    scroll_to("bringbtn", egui::Align::Center);
                }
                wait!(ut_still("bringbtn"), "UI: Bring chats over: it stands in Settings, Updates and help");
                self.ut_click("bringbtn", PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.pj.bring.open && !self.pj.bring.looking && ut_still("bring:go") && probe_rect("bring:old").is_some(), "UI: Bring chats over: the page finds them");
                self.ut_check("UI: Bring chats over: it says what there is, and all of it is ticked", says("3 chats found in Claude Code") && self.pj.bring.on.len() == 3 && says("Bring 3 chats over"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: Bring chats over: the page is whole");
                self.ut_shoot("bring.png");
                self.ut_click(&format!("bring:show:{}", folder), PointerButton::Primary);
                next
            }
            3 => {
                let key = format!("bring:chat:{}", no(2));
                wait!(ut_still(&key), "UI: Bring chats over: a folder shows its chats");
                self.ut_click(&key, PointerButton::Primary);
                next
            }
            4 => {
                wait!(self.pj.bring.on.len() == 2 && says("Bring 2 chats over"), "UI: Bring chats over: one can be left out");
                self.ut_check("UI: Bring chats over: showing a folder's chats does not change its tick", self.pj.bring.on.contains(&no(1)) && self.pj.bring.on.contains(&no(3)), format!("{:?}", self.pj.bring.on));
                whole(self, "UI: Bring chats over: the page is whole with a folder open");
                self.ut_shoot("bring-open.png");
                self.ut_click("bring:go", PointerButton::Primary);
                next
            }
            5 => {
                wait!(self.pj.bring.done.is_some() && !self.pj.bring.looking && ut_still("bring:first"), "UI: Bring chats over: they are brought");
                let has = |t: &str, away: bool| self.sessions.iter().any(|r| r["title"] == json!(t) && r["archived"] == json!(away));
                wait!(has("The till counts wrong", false), "UI: Bring chats over: they stand in the list");
                let l = has("Jump higher", true) && !self.sessions.iter().any(|r| r["title"] == json!("Colours of the shop"));
                self.ut_check("UI: Bring chats over: it says so; the old one is in the archive, and the one left out is not here and not ticked", l && says("2 chats are here now") && self.pj.bring.on.is_empty(), format!("{:?} {:?}", self.pj.bring.on, cleantest::words(ctx)));
                self.ut_shoot("bring-done.png");
                self.ut_click("bring:first", PointerButton::Primary);
                next
            }
            6 => {
                wait!(!self.pj.upd.open && says("It adds the tax twice") && self.composer_shown() && ut_still("pill"), "UI: Bring chats over: the newest one opens, with what was said");
                self.ut_check("UI: Bring chats over: the answer says which model it came from", says("Claude Opus 5.6"), format!("{:?}", cleantest::words(ctx)));
                whole(self, "UI: Bring chats over: such a chat is whole");
                self.ut_shoot("bring-chat.png");
                next
            }
            7 => {
                wait!(el > 0.6, "UI: Bring chats over: a moment");
                next
            }
            _ => {
                self.start_page();
                let ids: Vec<String> = self.be.lock().index["brought"].as_object().into_iter().flatten().map(|(_, b)| str_of(b, "id").to_string()).collect();
                for id in ids {
                    let _ = self.be.session_delete(&id, true);
                }
                self.be.lock().index["brought"] = json!({});
                let _ = std::fs::remove_dir_all(elsewhere(&self.be.cfg));
                // (this part alone: QD_UITEST_FROM=1050)
                let only = crate::ui::uitest::alone(|v| v == BRING_STAGE.to_string());
                Some(if only { END_STAGE } else { asktest::ASK_STAGE })
            }
        }
    }
}
