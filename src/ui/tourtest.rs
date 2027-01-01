// UI test of the tutorial (tour.rs): the question of the first start, then all of it, step by step, as a person does it: what is lit gets the
// press, the two roles of one's own get names, the rest is Next. Every step has to light something, its card has to stand whole and beside the
// light, and a press beside the light must do nothing. The practice project's team and its chain really work, played by the practice model.
use super::super::toursteps::{CHAPTERS, Go};
use super::*;
pub(super) const TOUR_STAGE: u32 = 1200;
/// the size of a small window: the second look at each page's card
const SMALL: egui::Vec2 = egui::vec2(900.0, 600.0);

impl App {
    fn tour_ut(&self, k: &str) -> String {
        self.ut.as_ref().unwrap().tls.get(k).cloned().unwrap_or_default()
    }
    fn tour_ut_set(&mut self, k: &str, v: impl Into<String>) {
        self.ut.as_mut().unwrap().tls.insert(k.into(), v.into());
    }
    pub(super) fn ut_tour(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        const END: u32 = TOUR_STAGE + 5;
        let frames = self.ut.as_ref().unwrap().frames;
        let next = Some(stage + 1);
        ctx.request_repaint();
        match stage - TOUR_STAGE {
            // the question
            0 => {
                if frames == 1 {
                    self.start_page();
                    // (QD_UITEST_TOUR=small: all of it in a small window with a light look)
                    let small = std::env::var("QD_UITEST_TOUR").is_ok_and(|v| v == "small");
                    if small {
                        self.look_set(ctx, super::super::look::Look { light: true, ..Default::default() });
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(if small { SMALL } else { egui::vec2(1180.0, 760.0) }));
                    self.tour_test_first();
                    // (an update brings both: what is new stands there first, and the question waits for it)
                    self.news_test(2);
                    // (a model of the person's own is loaded: the tutorial has to leave it so)
                    if !self.model_up() {
                        let _ = self.be.start_model("fake-endpoint");
                    }
                    // (the pages about models ask the stand-in, as in the test of the Updates page)
                    let tool = std::env::current_exe().ok().and_then(|e| e.ancestors().map(|d| d.join("test").join("fake-updates.py")).find(|p| p.is_file())).unwrap_or_default();
                    unsafe { std::env::set_var("QD_UPDATES_PY", tool) };
                }
                let nth = self.tour_ut("news");
                if nth != "done" {
                    if frames < 20 || el > 20.0 {
                        if el > 20.0 {
                            self.ut_check("UI: what is new: it comes, tells and closes", false, format!("stands at {:?}", nth));
                            self.news.open = None;
                            self.tour_ut_set("news", "done");
                        }
                        return None;
                    }
                    let since = el - self.tour_ut("news-at").parse::<f64>().unwrap_or(0.0);
                    if !nth.is_empty() && since < 0.6 {
                        return None;
                    }
                    let mut to = |a: &mut App, s: &str| {
                        a.tour_ut_set("news", s);
                        a.tour_ut_set("news-at", el.to_string());
                    };
                    let whole = ["news:show", "news:close"].iter().all(|k| probe_rect(k).is_some_and(|r| ctx.content_rect().contains_rect(r)));
                    let f = cleantest::faults(ctx);
                    match nth.as_str() {
                        "" => {
                            self.ut_check("UI: what is new: after an update it stands there by itself, whole, and the tutorial waits", whole && f.is_empty() && probe_rect("news:older").is_some() && probe_rect("tour:yes").is_none(), format!("{} {:?}", whole, f));
                            self.ut_shoot("news.png");
                            to(self, "seen");
                        }
                        "seen" => {
                            self.ut_click("news:older", PointerButton::Primary);
                            to(self, "all");
                        }
                        "all" => {
                            let n = self.news.open;
                            self.ut_check("UI: what is new: the older versions stand below it", n == Some(crate::whatsnew::all().len()) && whole && f.is_empty() && probe_rect("news:older").is_none(), format!("{:?} {} {:?}", n, whole, f));
                            self.ut_shoot("news-all.png");
                            self.ut_click("news:show", PointerButton::Primary);
                            to(self, "ticked");
                        }
                        "ticked" => {
                            self.ut_click("news:close", PointerButton::Primary);
                            to(self, "closed");
                        }
                        _ => {
                            let (open, off) = (self.news.open.is_some(), self.be.news_is_off());
                            self.ut_check("UI: what is new: it closes, and without its tick it does not come again", !open && off, format!("open {} off {}", open, off));
                            self.be.news_off(false);
                            self.tour_ut_set("news", "done");
                        }
                    }
                    return None;
                }
                if frames < 20 || probe_rect("tour:yes").is_none() {
                    if el > 40.0 {
                        self.ut_check("UI: tutorial: the first start asks whether to show it", false, "no question".into());
                        return Some(END);
                    }
                    return None;
                }
                let both = probe_rect("tour:no").is_some() && probe_rect("tour:never").is_some();
                let f = cleantest::faults(ctx);
                self.ut_check("UI: tutorial: the first start asks, with a way to say no for good", both && f.is_empty(), format!("{} {:?}", both, f));
                self.ut_shoot("tour-ask.png");
                next
            }
            1 => {
                let m = self.be.model_view();
                if frames < 12 || (m["phase"] != json!("ready") && el < 10.0) {
                    return None;
                }
                self.tour_ut_set("tour-model", format!("{} {}", m["cardId"], m["phase"]));
                self.ut_click("tour:yes", PointerButton::Primary);
                next
            }
            // step by step
            2 => {
                let Some((ch, st)) = self.tour_at() else {
                    if self.tour_ut("tour-at").is_empty() && el < 15.0 {
                        return None;
                    }
                    let want = CHAPTERS.last().map(|c| format!("{} {}", c.id, c.steps.len() - 1)).unwrap_or_default();
                    let last = self.tour_ut("tour-at");
                    self.ut_check("UI: tutorial: it goes from its first step to its last", last == want, format!("ended after {:?}, not {:?}", last, want));
                    let mut bad = self.tour_ut("tour-bad");
                    // (model mode is there only on a PC that shares its graphics card, and never in a test)
                    self.tour.missed.iter().filter(|m| **m != "mode").for_each(|m| bad += &format!("passed over: {}; ", m));
                    self.ut_check("UI: tutorial: every step lights something and its card is whole", bad.is_empty(), bad);
                    return next;
                };
                let s = &CHAPTERS[ch].steps[st];
                let at = format!("{} {}", CHAPTERS[ch].id, st);
                let now = self.now();
                if self.tour_ut("tour-at") != at {
                    println!("  tour: {} at {:.1}", at, now);
                    // (a press beside the light, and on nothing else, was made before "go": that must not move it on)
                    if self.tour_ut("tour-did") == "beside" {
                        let l = self.tour_ut("tour-bad");
                        self.tour_ut_set("tour-bad", format!("{}{}: a press beside the light moved it on; ", l, self.tour_ut("tour-at")));
                    }
                    self.tour_ut_set("tour-at", at.clone());
                    self.tour_ut_set("tour-since", now.to_string());
                    self.tour_ut_set("tour-did", "");
                }
                let since = now - self.tour_ut("tour-since").parse::<f64>().unwrap_or(now);
                let did = self.tour_ut("tour-did");
                let light = self.tour_light();
                let mut bad = |a: &mut App, w: String| {
                    let l = a.tour_ut("tour-bad");
                    a.tour_ut_set("tour-bad", format!("{}{}: {}; ", l, at, w));
                };
                if since > 75.0 {
                    let w = format!("it waited too long (did {:?}, light {:?}, cur {:?})", did, light, self.cur);
                    bad(self, w);
                    self.ut_shoot(&format!("fail-tour-{}.png", at.replace(' ', "-")));
                    // (the rest is still worth seeing)
                    self.tour_test_skip();
                    return None;
                }
                if did.is_empty() {
                    // a moment for the page, longer where a model has to begin
                    let slow = matches!(s.go, Go::Chain | Go::Chat) && s.until.is_some();
                    if since < 0.7 || (light.is_none() && since < if slow { 40.0 } else { 3.0 }) {
                        return None;
                    }
                    // (the card goes to its place beside a light that a page under way moves)
                    if !ut_still("tour:card") && since < 6.0 {
                        return None;
                    }
                    if light.is_none() {
                        bad(self, format!("nothing is lit ({})", s.at));
                    }
                    let (card, all) = (probe_rect("tour:card"), ctx.content_rect());
                    match (card, light.as_ref()) {
                        (Some(c), l) => {
                            if !all.contains_rect(c) {
                                bad(self, format!("the card leaves the window: {:?}", c));
                            }
                            if let Some((k, l)) = l.filter(|(k, l)| k != "page" && l.area() < all.area() * 0.35 && l.intersects(c)) {
                                bad(self, format!("the card lies over {} {:?} {:?}", k, l, c));
                            }
                        }
                        _ => bad(self, "no card".into()),
                    }
                    self.ut_shoot(&format!("tour-{}.png", at.replace(' ', "-")));
                    self.tour_ut_set("tour-did", "seen");
                    return None;
                }
                if did == "seen" {
                    if since < 1.0 || !self.inject.is_empty() {
                        return None;
                    }
                    // a press beside the light does nothing: the step stays
                    if let Some((_, l)) = light.as_ref().filter(|_| st == 0) {
                        let p = [all_corner(ctx, true), all_corner(ctx, false)].into_iter().find(|p| !l.expand(8.0).contains(*p) && !probe_rect("tour:card").is_some_and(|c| c.contains(*p)));
                        if let Some(p) = p {
                            self.inject.push_back((vec![Event::PointerMoved(p)], None));
                            for pressed in [true, false] {
                                self.inject.push_back((vec![Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }], None));
                            }
                        }
                    }
                    self.tour_ut_set("tour-did", if s.until.is_none() { "beside" } else { "go" });
                    return None;
                }
                if did == "beside" && self.inject.is_empty() && since > 1.3 {
                    self.tour_ut_set("tour-did", "go");
                    return None;
                }
                if did == "go" && self.inject.is_empty() {
                    let key = light.as_ref().map(|l| l.0.clone()).unwrap_or_default();
                    match (s.until.is_some(), s.at) {
                        (false, _) => drop(self.ut_click("tour:next", PointerButton::Primary)),
                        // these come by themselves
                        (_, "board:columns" | "page") => {}
                        (_, n) if n.starts_with("role:") => {
                            let n = if s.at.starts_with("role:1") { ("dreamer", "says what the page should feel like", 1) } else { ("critic", "finds what others overlook", 2) };
                            self.ut_click(&key, PointerButton::Primary);
                            self.ut_text(n.0);
                            self.ut_click(&format!("role:{}:job", n.2), PointerButton::Primary);
                            self.ut_text(n.1);
                        }
                        _ if key.is_empty() => {
                            // (what was lit is gone while the step waits)
                            return None;
                        }
                        _ => drop(self.ut_click(&key, PointerButton::Primary)),
                    }
                    self.tour_ut_set("tour-did", "done");
                    self.tour_ut_set("tour-again", now.to_string());
                    return None;
                }
                // (a press that met a page still moving is made again)
                if did == "done" && now - self.tour_ut("tour-again").parse::<f64>().unwrap_or(now) > 12.0 && s.at != "board:columns" && s.at != "page" && !s.at.starts_with("role:") {
                    self.tour_ut_set("tour-did", "go");
                }
                None
            }
            // the map at the end: everything is ticked; a small window
            3 => {
                if frames == 1 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(SMALL));
                }
                if frames < 30 || probe_rect("tour:wipe").is_none() {
                    if el > 15.0 {
                        self.ut_check("UI: tutorial: the end shows every chapter with its tick", false, "no map".into());
                        return Some(END);
                    }
                    return None;
                }
                let f = cleantest::faults(ctx);
                let done = self.tour_done();
                self.ut_check("UI: tutorial: the end shows every chapter with its tick", done == CHAPTERS.len() && f.is_empty(), format!("{} ticks, {:?}", done, f));
                self.ut_shoot("tour-map.png");
                self.ut_click("tour:wipe", PointerButton::Primary);
                next
            }
            4 => {
                let gone = self.be.practice_project().is_none() && !self.be.practice_folder().exists();
                if !gone && el < 15.0 {
                    return None;
                }
                self.ut_check("UI: tutorial: the practice project is deleted with one press, and its model is gone", gone && !self.be.cfg.cards.join("practice.json").exists(), format!("{}", gone));
                self.ut_click("tour:close", PointerButton::Primary);
                next
            }
            _ => {
                if frames < 20 {
                    return None;
                }
                let calm = probe_rect("tour:card").is_none() && self.tour_at().is_none();
                // (what the tutorial lights was pressed, "Show all options" too: the rest of the test wants all of them in sight)
                self.set.all = true;
                self.ut_check("UI: tutorial: afterwards the window is as before", calm && probes_on(), format!("{}", calm));
                let up = |m: &Value| format!("{} {}", m["cardId"], m["phase"]);
                let (was, is) = (self.tour_ut("tour-model"), up(&self.be.model_view()));
                self.ut_check("UI: tutorial: ... and the model that was loaded before it is still loaded", was.contains("ready") && was == is, format!("{} -> {}", was, is));
                let left = self.be.practice_folder();
                let (now, kept) = (self.chosen(), crate::util::read_json(&self.be.cfg.state_dir.join("window.json")).unwrap_or_default());
                let last = self.be.lock().index["last"].clone();
                let away = |f: &str| std::path::Path::new(f) != left;
                self.ut_check("UI: tutorial: ... and the next chat begins where it would have, not in the practice folder and not with its model",
                    away(&self.folder) && away(str_of(&kept, "folder")) && self.recent.iter().all(|r| away(r)) && now.id != crate::practice::CARD && last["id"] != json!(crate::practice::CARD), format!("{:?} {} {} {:?} {}", self.folder, kept, now.id, self.recent, last));
                let only = crate::ui::uitest::alone(|v| v == TOUR_STAGE.to_string());
                Some(if only { END_STAGE } else { svctest::SVC_STAGE })
            }
        }
    }
}
fn all_corner(ctx: &egui::Context, left: bool) -> Pos2 {
    let r = ctx.content_rect().shrink(30.0);
    if left { r.left_bottom() } else { r.right_top() }
}
