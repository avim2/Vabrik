// UI test: a chat with a model that makes pictures (picui.rs, pictures.rs) on the stand-in picture server: the progress, the picture in
// the chat, large, and again after the chat was loaded anew. What such a model cannot do is not on offer.
use super::super::pickui::Fly;
use super::*;
use crate::util::write_json;
pub(super) const PIC_STAGE: u32 = 1030;
const PROMPT: &str = "SLOW a lighthouse at dusk, wide";
const FILM: &str = "SLOW a red boat on a lake";

impl App {
    pub(super) fn ut_pic(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        const END: u32 = PIC_STAGE + 15; // (what clears up: the last arm below. 16 to 19 are steps between)
        let was = egui::Id::unique("ut-pic-was");
        let file = self.be.cfg.cards.join("painter.json");
        let key = "made-pic:slow a lighthouse at dusk.png";
        let clip = "made-pic:slow a red boat on a lake.webm";
        let filmer = self.be.cfg.cards.join("filmer.json");
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 40.0 {
                        let what = format!("timed out at stage {}: model {}, alert {:?}, words {:?}", stage, self.model, self.alert, cleantest::words(ctx));
                        self.ut_check($name, false, what);
                        self.ut_shoot(&format!("fail-pic-{}.png", stage));
                        return Some(END);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        match stage - PIC_STAGE {
            0 => {
                let card = crate::selftest::pictures_t::card(&self.be.cfg, "painter", "Painter", 8135, &[]);
                let there = write_json(&file, &card).is_ok();
                self.ut_check("UI: pictures: (setup) a card of such a model", there, file.to_string_lossy().into_owned());
                ctx.data_mut(|d| d.insert_temp(was, self.be.lock().model.card_id.clone().filter(|_| self.model_up()).unwrap_or_default()));
                // (this part alone begins with model mode off; it is left as it was found)
                ctx.data_mut(|d| d.insert_temp(was.with("mode"), self.be.cfg.qwen_flag.exists()));
                std::fs::write(&self.be.cfg.qwen_flag, "").ok();
                self.be.refresh_guard();
                self.start_page();
                self.cat_load();
                next
            }
            1 => {
                let made = self.be.chat_new(None, None, Some(&json!({"provider": "local", "id": "painter"})), None, None);
                match made {
                    Ok(sid) => self.select(&sid),
                    Err(e) => {
                        self.ut_check("UI: pictures: (setup) a chat with it", false, e);
                        return Some(END);
                    }
                }
                next
            }
            2 => {
                wait!(self.cur_session().is_some() && self.chosen().id == "painter" && ut_still("composer") && frames > 25, "UI: pictures: the chat is open");
                self.ut_check("UI: pictures: a model that was just added has its name in the chat, not its file's", self.chosen().label == "Painter", self.chosen().label);
                let said = cleantest::words(ctx);
                self.ut_check("UI: pictures: such a chat has no permission to choose, because nothing is asked there", probe_rect("free").is_none(), format!("{:?}", said));
                let sid = self.cur_session().unwrap_or_default();
                let r = self.be.chat_send(&sid, PROMPT, &[]);
                self.ut_check("UI: pictures: (setup) words go in", r.is_ok(), format!("{:?}", r));
                next
            }
            3 => {
                wait!(cleantest::words(ctx).iter().any(|w| w.contains("step ") && w.contains(" of 4")), "UI: pictures: the chat says how far it is");
                self.ut_check("UI: pictures: the chat says how far it is", true, String::new());
                self.ut_shoot("pic-making.png");
                next
            }
            4 => {
                wait!(ut_still(key) && cur_conv(self).is_some_and(|c| !c.working) && frames > 40, "UI: pictures: the picture stands in the chat");
                let r = probe_rect(key).unwrap_or(Rect::NOTHING);
                self.ut_check("UI: pictures: the picture stands in the chat, whole and in its own form", ctx.content_rect().contains_rect(r) && (r.width() / r.height() - 768.0 / 448.0).abs() < 0.03 && r.width() > 200.0, format!("{:?}", r));
                let f = cleantest::faults(ctx);
                self.ut_check("UI: pictures: nothing of it is cut off", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("pic-chat.png");
                self.ut_click(key, PointerButton::Primary);
                next
            }
            5 => {
                wait!(probe_rect("picture").is_some() && ut_still("picture:close"), "UI: pictures: a press shows it large");
                self.ut_check("UI: pictures: a press shows it large, with the way to its file", probe_rect("picture:show").is_some(), String::new());
                self.ut_shoot("pic-large.png");
                let r = probe_rect("picture").unwrap_or(Rect::NOTHING);
                ctx.data_mut(|d| d.insert_temp(was.with("rect"), r));
                // (at the place a quarter from its left and top)
                self.ut_wheel(r.min + r.size() * 0.25, 4.0);
                next
            }
            6 => {
                let r: Rect = ctx.data(|d| d.get_temp(was.with("rect"))).unwrap_or(Rect::NOTHING);
                let now = probe_rect("picture").unwrap_or(Rect::NOTHING);
                let pct = cleantest::words(ctx).iter().filter_map(|w| w.strip_suffix('%').and_then(|n| n.parse::<u32>().ok())).max().unwrap_or(0);
                wait!(frames > 40 && pct > 180, "UI: pictures: the mouse wheel makes the large picture larger");
                self.ut_check("UI: pictures: the mouse wheel makes the large picture larger, and the window stays as large as it was", now.width() > r.width() * 1.2 && self.wheel.size == 100, format!("{:?} {:?} {}% {}", r, now, pct, self.wheel.size));
                let f = cleantest::faults(ctx);
                self.ut_check("UI: pictures: nothing below it is cut off", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("pic-near.png");
                ctx.data_mut(|d| d.insert_temp(was.with("pct"), pct));
                self.ut_drag(now.center(), now.center() + egui::vec2(-60.0, -40.0));
                self.ut_key(egui::Key::Plus, egui::Modifiers::COMMAND);
                next
            }
            7 => {
                let pct = cleantest::words(ctx).iter().filter_map(|w| w.strip_suffix('%').and_then(|n| n.parse::<u32>().ok())).max().unwrap_or(0);
                let old: u32 = ctx.data(|d| d.get_temp(was.with("pct"))).unwrap_or(0);
                wait!(self.inject.is_empty() && frames > 40 && pct > old, "UI: pictures: Ctrl and + do too, and leave the window alone");
                self.ut_check("UI: pictures: Ctrl and + do too, and leave the window alone", self.wheel.size == 100 && self.large.is_some(), format!("{} {} {}", old, pct, self.wheel.size));
                self.ut_click("picture:whole", PointerButton::Primary);
                next
            }
            8 => {
                let r: Rect = ctx.data(|d| d.get_temp(was.with("rect"))).unwrap_or(Rect::NOTHING);
                let now = probe_rect("picture").unwrap_or(Rect::NOTHING);
                wait!(self.inject.is_empty() && frames > 30 && (now.width() - r.width()).abs() < 1.0, "UI: pictures: \"Whole picture\" shows all of it again");
                self.ut_check("UI: pictures: \"Whole picture\" shows all of it again, where it was", (now.center() - r.center()).length() < 1.0, format!("{:?} {:?}", r, now));
                // (a second one of the same answer: it stands beside the first in the chat, and both are looked at from there)
                let one = self.large.clone().unwrap_or_default();
                let two = std::path::Path::new(str_of(&one, "path")).with_file_name("a second one.png");
                let there = std::fs::copy(str_of(&one, "path"), &two).is_ok();
                let sid = self.cur_session().unwrap_or_default();
                let card = self.convs.get_mut(&sid).and_then(|c| c.items.iter_mut().rev().find_map(|i| if let convo::Kind::Asst(l) = &mut i.kind { l.iter_mut().find_map(|p| if let convo::Part::Made(l) = p { Some(l) } else { None }) } else { None }));
                let had = card.map(|l| {
                    let mut b = l[0].clone();
                    (b["path"], b["name"], b["id"]) = (json!(two.to_string_lossy()), json!("a second one.png"), json!("second"));
                    l.push(b);
                    l.len()
                });
                self.ut_check("UI: pictures: (setup) a second picture in the same answer", there && had == Some(2), format!("{:?} {}", had, two.display()));
                self.ut_click("picture:close", PointerButton::Primary);
                Some(PIC_STAGE + 16)
            }
            16 => {
                wait!(self.large.is_none() && ut_still(key), "UI: pictures: (setup) it is closed again");
                self.ut_click(key, PointerButton::Primary);
                next
            }
            17 => {
                wait!(ut_still("picture:next") && cleantest::words(ctx).iter().any(|w| w == "1 of 2"), "UI: pictures: with several of an answer it says which one this is");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: pictures: with several of an answer it says which one this is, and nothing is cut off", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("pic-row.png");
                self.ut_key(egui::Key::ArrowRight, egui::Modifiers::NONE);
                next
            }
            18 => {
                let at = self.large.as_ref().map(|a| str_of(a, "name").to_string()).unwrap_or_default();
                wait!(at == "a second one.png" && ut_still("picture:before") && cleantest::words(ctx).iter().any(|w| w == "2 of 2"), "UI: pictures: the right arrow key shows the next one");
                self.ut_check("UI: pictures: the right arrow key shows the next one", true, String::new());
                self.ut_click("picture:before", PointerButton::Primary);
                next
            }
            19 => {
                wait!(self.large.as_ref().is_some_and(|a| a["path"] == self.large_with[0]["path"]) && ut_still("picture:close"), "UI: pictures: and its button the one before");
                self.ut_check("UI: pictures: and its button the one before", true, String::new());
                let _ = std::fs::remove_file(str_of(&self.large_with[1], "path"));
                self.ut_click("picture:close", PointerButton::Primary);
                Some(PIC_STAGE + 9)
            }
            9 => {
                wait!(self.large.is_none(), "UI: pictures: and closes again");
                if let Some(id) = self.cur.clone() {
                    self.convs.remove(&id);
                    self.start_page();
                    self.select(&id);
                }
                next
            }
            10 => {
                wait!(ut_still(key) && frames > 30, "UI: pictures: it is there again when the chat is loaded");
                self.ut_check("UI: pictures: it is there again when the chat is loaded", true, String::new());
                self.start_page();
                // one that makes videos: the same chat, with a clip
                let card = crate::selftest::pictures_t::film_card(&self.be.cfg, "filmer", "Filmer", 8138);
                let there = write_json(&filmer, &card).is_ok();
                self.cat_load();
                let made = self.be.chat_new(None, None, Some(&json!({"provider": "local", "id": "filmer"})), None, None);
                self.ut_check("UI: videos: (setup) a chat with a model that makes them", there && made.is_ok(), format!("{:?}", made));
                self.select(&made.unwrap_or_default());
                next
            }
            11 => {
                wait!(self.cur_session().is_some() && self.chosen().id == "filmer" && self.chosen().label == "Filmer" && ut_still("composer") && frames > 25, "UI: videos: the chat is open");
                let said = cleantest::words(ctx);
                self.ut_check("UI: videos: the box asks what should happen, and nothing asks for a permission", said.iter().any(|w| w.contains("What should happen in the clip?")) && probe_rect("free").is_none(), format!("{:?}", said));
                let sid = self.cur_session().unwrap_or_default();
                let r = self.be.chat_send(&sid, FILM, &[]);
                self.ut_check("UI: videos: (setup) words go in", r.is_ok(), format!("{:?}", r));
                next
            }
            12 => {
                wait!(cleantest::words(ctx).iter().any(|w| w.contains("Making a clip, step ") && w.contains(" of 8")), "UI: videos: the chat says how far it is");
                self.ut_check("UI: videos: the chat says how far it is", true, String::new());
                self.ut_shoot("film-making.png");
                next
            }
            13 => {
                wait!(ut_still(clip) && cur_conv(self).is_some_and(|c| !c.working) && frames > 40, "UI: videos: the clip stands in the chat");
                let r = probe_rect(clip).unwrap_or(Rect::NOTHING);
                self.ut_check("UI: videos: the clip stands in the chat as a picture of it, in its own form", ctx.content_rect().contains_rect(r) && (r.width() / r.height() - 320.0 / 192.0).abs() < 0.03 && r.width() > 200.0, format!("{:?}", r));
                let said = cleantest::words(ctx);
                self.ut_check("UI: videos: with its length", said.iter().any(|w| w == "0:01"), format!("{:?}", said));
                let f = cleantest::faults(ctx);
                self.ut_check("UI: videos: nothing of it is cut off", f.is_empty(), format!("{:?}", f));
                self.ut_shoot("film-chat.png");
                let _ = std::fs::remove_file(self.be.cfg.state_dir.join("made-opened.txt"));
                self.ut_click(clip, PointerButton::Primary);
                next
            }
            14 => {
                let told = std::fs::read_to_string(self.be.cfg.state_dir.join("made-opened.txt")).unwrap_or_default();
                wait!(told.contains("open") && told.contains("red boat"), "UI: videos: a press plays it in the PC's own player");
                self.ut_check("UI: videos: a press plays it in the PC's own player", self.large.is_none(), told);
                self.start_page();
                self.pick.open = Some(Fly::Model);
                next
            }
            _ => {
                // the model that ran before runs again: the parts that follow are used to it
                (self.alert, self.pick.open, self.large) = (None, None, None);
                self.start_page();
                let _ = std::fs::remove_file(&file);
                let _ = std::fs::remove_file(&filmer);
                match ctx.data(|d| d.get_temp::<String>(was)).filter(|s| !s.is_empty()) {
                    Some(id) => self.swap_model(&id),
                    None => _ = self.be.stop_model(),
                }
                if ctx.data(|d| d.get_temp::<bool>(was.with("mode"))) == Some(false) {
                    std::fs::remove_file(&self.be.cfg.qwen_flag).ok();
                }
                self.cat_load();
                // (this part alone: QD_UITEST_FROM=1030)
                let only = crate::ui::uitest::alone(|v| v == PIC_STAGE.to_string());
                Some(if only { END_STAGE } else { bringtest::BRING_STAGE })
            }
        }
    }
}
