// UI test: files a model made (made.rs). An answer that names files gets a card for each, whole and in sight; one opens, one that would
// run is only shown where it lies; the cards are there again when the chat is loaded. Nothing is opened: test mode writes down what it would.
use super::*;
use crate::made::made_said;
pub(super) const MADE_STAGE: u32 = 983;
const NAMES: [&str; 3] = ["Skeleton Dance.apk", "Setup of the photo page for the whole family, second try.exe", "Summer.pdf"];

impl App {
    pub(super) fn ut_made(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        const END: u32 = MADE_STAGE + 9;
        let said = made_said(&self.be.cfg);
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 30.0 {
                        let what = format!("timed out at stage {}: {} chats, alert {:?}, opened {:?}", stage, self.convs.len(), self.alert, std::fs::read_to_string(&said));
                        self.ut_check($name, false, what);
                        self.ut_shoot(&format!("fail-made-{}.png", stage));
                        return Some(END);
                    }
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let has = |a: &App, n: &str| cur_conv(a).is_some_and(|c| !c.working && c.items.iter().any(|i| matches!(&i.kind, convo::Kind::Asst(p) if p.iter().any(|p| matches!(p, convo::Part::Made(l) if l.iter().any(|f| f["name"] == json!(n)))))));
        let opened = std::fs::read_to_string(&said).unwrap_or_default();
        match stage - MADE_STAGE {
            0 => {
                let _ = std::fs::remove_file(&said);
                // (the parts before may have signed the stand-in for Claude out)
                let _ = std::fs::create_dir_all(&self.be.cfg.claude_config).and_then(|_| std::fs::write(self.be.cfg.claude_config.join("fake-signed-in"), "ui test"));
                let made = self.be.chat_new(None, None, Some(&json!({"provider": "claude", "id": "claude-sonnet-5-5"})), None, None).and_then(|sid| {
                    let dir = std::path::PathBuf::from(self.be.phone_sid_place(&sid).1).join("made here");
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    NAMES.iter().try_for_each(|n| std::fs::write(dir.join(n), "made")).map_err(|e| e.to_string())?;
                    let l: Vec<String> = NAMES.iter().map(|n| format!("`{}`", dir.join(n).display())).collect();
                    self.be.chat_send(&sid, &format!("Make them\n@say They are ready: {}", l.join(", ")), &[])?;
                    Ok(sid)
                });
                match made {
                    Ok(sid) => self.select(&sid),
                    Err(e) => {
                        self.ut_check("UI: made files: (setup) a chat makes them", false, e);
                        return Some(END);
                    }
                }
                next
            }
            1 => {
                let keys: Vec<String> = NAMES.iter().map(|n| format!("made:{}", n)).collect();
                wait!(NAMES.iter().all(|n| has(self, n)) && keys.iter().all(|k| probe_rect(k).is_some()) && ut_still(&keys[2]) && frames > 40, "UI: made files: each file that the answer names has a card under it");
                let r: Vec<Rect> = keys.iter().filter_map(|k| probe_rect(k)).collect();
                let apart = r.len() == 3 && r.windows(2).all(|w| w[0].bottom() <= w[1].top()) && r.iter().all(|r| ctx.content_rect().contains_rect(*r));
                self.ut_check("UI: made files: each file that the answer names has a card under it", apart, format!("{:?}", r));
                self.ut_check("UI: made files: a program has one button, the others two", probe_rect(&format!("made-show:{}", NAMES[1])).is_none() && probe_rect(&format!("made-show:{}", NAMES[2])).is_some(), String::new());
                self.ut_shoot("made.png");
                self.ut_click(&keys[2], PointerButton::Primary);
                next
            }
            2 => {
                wait!(opened.contains("open ") && opened.contains("Summer.pdf"), "UI: made files: a press opens the file");
                self.ut_check("UI: made files: a press opens the file", self.alert.is_none(), format!("{:?}", self.alert));
                self.ut_click(&format!("made:{}", NAMES[1]), PointerButton::Primary);
                next
            }
            3 => {
                wait!(opened.contains("second try.exe"), "UI: made files: a program is shown where it lies, not started");
                self.ut_check("UI: made files: a program is shown where it lies, not started", opened.lines().any(|l| l.starts_with("show ") && l.ends_with("second try.exe")) && !opened.lines().any(|l| l.starts_with("open ") && l.ends_with(".exe")), opened);
                self.ut_click(&format!("made-show:{}", NAMES[0]), PointerButton::Primary);
                next
            }
            4 => {
                wait!(opened.contains("show ") && opened.contains("Skeleton Dance.apk"), "UI: made files: \"Show in folder\" shows a file where it lies");
                self.ut_check("UI: made files: \"Show in folder\" shows a file where it lies", true, String::new());
                // loaded once more
                if let Some(id) = self.cur.clone() {
                    self.convs.remove(&id);
                    self.start_page();
                    self.select(&id);
                }
                next
            }
            5 => {
                wait!(NAMES.iter().all(|n| has(self, n)) && frames > 30, "UI: made files: the cards are there again when the chat is loaded");
                self.ut_check("UI: made files: the cards are there again when the chat is loaded", true, String::new());
                // the same chat, which has no project, shows a page
                let ask = json!({"title": "The plan", "about": "What comes next", "content": "## Next\n\nThe **oven** first."});
                let sid = self.cur.clone().unwrap_or_default();
                let r = self.be.chat_send(&sid, &format!("Show it\n@call show_page {}\n@say There it is.", ask), &[]);
                self.ut_check("UI: a chat's page: (setup) the chat shows one", r.is_ok(), format!("{:?}", r));
                next
            }
            6 => {
                wait!(cur_conv(self).is_some_and(|c| !c.working) && ut_still("pagecard:The plan") && frames > 40, "UI: a chat's page: its card stands in the chat");
                self.ut_shoot("chat-page-card.png");
                self.ut_click("pagecard:The plan", PointerButton::Primary);
                next
            }
            7 => {
                wait!(probe_rect("page:text").is_some() && probe_rect("page:title").is_some() && frames > 25, "UI: a chat's page: a press shows its words");
                let said = cleantest::words(ctx);
                self.ut_check("UI: a chat's page: a press shows its words over the chat", said.iter().any(|w| w.contains("oven")) && said.iter().any(|w| w == "Back to the chat") && self.alert.is_none(), format!("{:?} {:?}", self.alert, said.iter().take(20).collect::<Vec<_>>()));
                self.ut_check("UI: a chat's page: nothing on it is cut off", cleantest::faults(ctx).is_empty(), format!("{:?}", cleantest::faults(ctx)));
                self.ut_shoot("chat-page.png");
                self.ut_click("page:back", PointerButton::Primary);
                next
            }
            8 => {
                wait!(probe_rect("pagecard:The plan").is_some() && self.pj.pages.chat.is_none(), "UI: a chat's page: back in the chat");
                self.ut_check("UI: a chat's page: back in the chat", true, String::new());
                next
            }
            _ => {
                (self.alert, self.pick.open) = (None, None);
                let _ = std::fs::remove_file(self.be.cfg.claude_config.join("fake-signed-in"));
                self.start_page();
                // (this part alone: QD_UITEST_FROM=983)
                let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == MADE_STAGE.to_string());
                Some(if only { END_STAGE } else { pictest::PIC_STAGE })
            }
        }
    }
}
