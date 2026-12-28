// UI test: messages for a chat whose model is at work (queue.rs, composer.rs `queue_rows`). A card holds the turn; what is sent meanwhile
// stands over the box, comes back into it with the pencil, goes in with "Send now", and goes away with the cross. A command in a card has
// its colours. Nothing is written: the card is denied.
use super::*;
pub(super) const QUEUE_STAGE: u32 = 993;

impl App {
    pub(super) fn ut_queue(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        const BACK: u32 = simpletest::SIMPLE_STAGE + 32;
        let texts: Vec<String> = self.conv().map(|c| c.queue["list"].as_array().into_iter().flatten().map(|m| str_of(m, "text").to_string()).collect()).unwrap_or_default();
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 30.0 {
                        self.ut_check($name, false, format!("timed out at stage {}: {:?} box {:?}", stage, texts, self.msg));
                        self.ut_shoot(&format!("fail-queue-{}.png", stage));
                        return Some(BACK);
                    }
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let sid = self.cur_session().unwrap_or_default();
        let req = {
            let c = self.be.lock();
            c.by_sid.get(&sid).and_then(|l| c.lives.get(l)).and_then(|l| l.pending.first().map(|p| p.0.clone())).unwrap_or_default()
        };
        match stage - QUEUE_STAGE {
            0 => {
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("TOOLBASH please");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            1 => {
                wait!(!req.is_empty() && ut_still(&format!("allow:{}", req)) && self.conv().is_some_and(|c| c.working), "UI: (setup) queue: a card holds the turn");
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("And then the garden page");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            2 => {
                wait!(texts.len() == 1 && ut_still("queue:now:0"), "UI: queue: what is sent while a model works stands over the box");
                self.ut_check("UI: queue: what is sent while a model works stands over the box, which is empty again", self.msg.is_empty() && texts[0] == "And then the garden page", format!("{:?} {:?}", texts, self.msg));
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("A second one, and this one is a good deal longer than the row can ever be, so that its end has to be left out of it in sight, whatever the width of the window is today");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            3 => {
                wait!(texts.len() == 2 && ut_still("queue:now:1") && frames > 30, "UI: queue: a second one stands below the first");
                let (a, b, c) = (probe_rect("queue:now:0"), probe_rect("queue:now:1"), probe_rect("composer"));
                let ok = a.zip(b).zip(c).is_some_and(|((a, b), c)| a.bottom() <= b.top() && b.bottom() <= c.bottom() && (a.right() - b.right()).abs() < 1.0);
                self.ut_check("UI: queue: a second one stands below the first, and both above the box", ok, format!("{:?} {:?} {:?}", a, b, c));
                self.ut_check("UI: queue: its rows are whole", cleantest::faults(ctx).is_empty(), format!("{:?}", cleantest::faults(ctx)));
                self.ut_shoot("queue.png");
                self.ut_click("queue:edit:0", PointerButton::Primary);
                next
            }
            4 => {
                wait!(texts.len() == 1 && self.msg == "And then the garden page", "UI: queue: the pencil takes a message back into the box");
                self.ut_check("UI: queue: the pencil takes a message back into the box", texts[0].starts_with("A second one"), format!("{:?}", texts));
                self.ut_click("queue:away:0", PointerButton::Primary);
                next
            }
            5 => {
                wait!(texts.is_empty() && probe_rect("queue:now:0").is_none(), "UI: queue: the cross takes one away");
                self.ut_check("UI: queue: the cross takes one away", self.msg == "And then the garden page", self.msg.clone());
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            6 => {
                wait!(texts.len() == 1 && ut_still("queue:now:0"), "UI: queue: changed words go back into it");
                self.ut_click("queue:now:0", PointerButton::Primary);
                next
            }
            7 => {
                let going = self.conv().is_some_and(|c| c.queue["list"][0]["now"] == json!(true));
                wait!(going && probe_rect("queue:now:0").is_none() && ut_still(&format!("deny:{}", req)), "UI: queue: \"Send now\" says that it goes in at the next step");
                self.ut_check("UI: queue: \"Send now\" says that it goes in at the next step", true, String::new());
                self.ut_shoot("queue-now.png");
                self.ut_click(&format!("deny:{}", req), PointerButton::Primary);
                next
            }
            8 => {
                use super::super::convo::Kind;
                let n = self.conv().map_or(0, |c| c.items.iter().filter(|i| matches!(&i.kind, Kind::User(t) if t.contains("garden page"))).count());
                wait!(n > 0 && texts.is_empty() && self.conv().is_some_and(|c| !c.working), "UI: queue: it arrives in the chat, once, and the queue is empty");
                self.ut_check("UI: queue: it arrives in the chat, once, and the queue is empty", n == 1, format!("{}", n));
                self.ut.as_mut().unwrap().look = 0;
                Some(BACK)
            }
            _ => Some(BACK),
        }
    }
}
