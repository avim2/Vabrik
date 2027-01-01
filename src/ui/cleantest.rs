// UI test: nothing is cut off, on no page. It walks all pages at three window sizes and with larger letters, looks at what
// was painted, and names the page and the text when a box is narrower than what is in it, a word runs out of its place, or
// two texts lie on each other. A long name that is cut on purpose ends in "…" and is not a fault.
use super::super::look::{Look, PALETTES};
use super::super::pickui::Fly;
use super::super::projui::Tab;
use super::*;
use eframe::egui::Shape;
pub(super) const CLEAN_STAGE: u32 = 895;
const LIGHT: &str = "1180x800 in a light palette";
const SIZES: [(f32, f32, f32, &str); 5] = [(1280.0, 800.0, 1.0, "1280x800"), (1000.0, 700.0, 1.0, "1000x700"), (640.0, 420.0, 1.0, "640x420"), (1280.0, 800.0, 1.25, "1280x800 with larger letters"), (1180.0, 800.0, 1.0, LIGHT)];
/// names as long as real ones get in German, for everything that has a name (the owner, 25 Dec 2026: a port number was cut off
/// in its box. "Things like that too")
const LONG: [&str; 5] = ["Haushaltsbuchführung und Steuererklärungsunterlagen 2026", "Rechtschreibprüferin", "Arbeitszimmer-Rechner im Obergeschoss", "Donaudampfschifffahrt 35B Instruct Q4_K_M", "Donaudampfschifffahrtsgesellschaftskapitän sucht Arbeitszimmerbeleuchtung"];
/// the pages of the walk, by name
pub(super) fn page_names() -> impl Iterator<Item = &'static str> {
    PAGES.iter().map(|p| p.1)
}
#[derive(Clone, Copy)]
enum Page {
    Start,
    Chat,
    Folder,
    Fly(Fly),
    Proj(Tab),
    ForYou,
    Research,
    /// a page of Settings, the list of them, and one model
    Set(&'static str),
    SetList,
    Model,
    Setup,
    Bring,
    Skills,
    Trust,
    Timed,
    Hooks,
    Connect,
    Plug,
    Weaves,
    Screen,
    Service,
    NewProject,
    Search,
}
const PAGES: [(Page, &str); 50] = [
    (Page::Start, "Start"),
    (Page::Chat, "A chat"),
    (Page::Folder, "The folder of a chat"),
    (Page::Fly(Fly::Model), "The model panel"),
    (Page::Fly(Fly::Add), "The + panel"),
    (Page::Fly(Fly::Where), "The panel of where a chat starts"),
    (Page::Fly(Fly::Foot), "More"),
    (Page::Proj(Tab::Home), "Home"),
    (Page::Proj(Tab::Board), "Board"),
    (Page::Proj(Tab::Queue), "Changes"),
    (Page::Proj(Tab::Timeline), "Timeline"),
    (Page::Proj(Tab::Files), "Files"),
    (Page::Proj(Tab::Pages), "Weaves"),
    (Page::Proj(Tab::Git), "Git"),
    (Page::Proj(Tab::Team), "Team"),
    (Page::Proj(Tab::Memory), "Brief, rules and memory"),
    (Page::Proj(Tab::Rules), "Permissions"),
    (Page::Proj(Tab::Settings), "Settings"),
    (Page::Proj(Tab::Records), "Records"),
    (Page::Proj(Tab::Escalations), "Questions and sign-offs"),
    (Page::Proj(Tab::Sessions), "Chats and declined tasks"),
    (Page::Proj(Tab::Egress), "Sent to companies"),
    (Page::Proj(Tab::Score), "Scores"),
    (Page::ForYou, "For you"),
    (Page::Research, "Research"),
    (Page::SetList, "Settings"),
    (Page::Set("accounts"), "Accounts"),
    (Page::Set("models"), "Models on this PC"),
    (Page::Set("chats"), "Chats"),
    (Page::Set("permissions"), "Permissions"),
    (Page::Set("you"), "About you"),
    (Page::Set("voice"), "Voice"),
    (Page::Set("look"), "Look"),
    (Page::Set("devices"), "Phone and PCs"),
    (Page::Set("addons"), "Add-ons"),
    (Page::Set("updates"), "Updates and help"),
    (Page::Model, "One model"),
    (Page::Service, "Paid service"),
    (Page::Trust, "Notes on models"),
    (Page::Setup, "What suits this PC?"),
    (Page::Bring, "Bring chats over"),
    (Page::Skills, "Skills"),
    (Page::Timed, "Schedules"),
    (Page::Hooks, "Hooks"),
    (Page::Connect, "Connectors"),
    (Page::Plug, "Plugins"),
    (Page::Weaves, "All weaves"),
    (Page::Screen, "Websites and programs"),
    (Page::NewProject, "New project"),
    (Page::Search, "Search"),
];

struct Seen {
    text: String,
    stacked: bool,
    ink: Rect,
    clip: Rect,
    layer: egui::LayerId,
}
/// the texts of one layer in the order they were painted, and before how many of them each full ground was painted
fn texts(s: &Shape, clip: Rect, layer: egui::LayerId, out: &mut Vec<Seen>, grounds: &mut Vec<(usize, Rect)>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| texts(s, clip, layer, out, grounds)),
        Shape::Rect(r) if r.fill.is_opaque() => grounds.push((out.len(), r.rect.intersect(clip))),
        Shape::Text(t) if !t.galley.is_empty() && t.angle == 0.0 && t.opacity_factor > 0.2 => {
            // (what the letters cover, not the line's height)
            let ink = t.galley.mesh_bounds.translate(t.pos.to_vec2());
            if ink.is_positive() {
                // (a word squeezed into a sliver: its letters stand one under the other)
                let rows = &t.galley.rows;
                let stacked = rows.len() > 2 && rows.iter().all(|r| r.glyphs.len() <= 2) && t.galley.text().split_whitespace().any(|w| w.chars().count() > 2);
                out.push(Seen { stacked, text: t.galley.text().chars().take(400).collect::<String>().replace('\n', " "), ink, clip, layer });
            }
        }
        _ => {}
    }
}
/// the texts in sight in the picture that was just painted
pub(super) fn words(ctx: &egui::Context) -> Vec<String> {
    let ids: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let (mut seen, mut grounds) = (vec![], vec![]);
    ctx.graphics(|g| ids.into_iter().filter_map(|id| Some((id, g.get(id)?))).for_each(|(id, l)| l.all_entries().for_each(|c| texts(&c.shape, c.clip_rect, id, &mut seen, &mut grounds))));
    seen.into_iter().filter(|s| s.ink.intersects(s.clip)).map(|s| s.text).collect()
}
/// does this text stand in the same row as that place, left of it?
pub(super) fn beside(ctx: &egui::Context, text: &str, r: Rect) -> bool {
    let ids: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let (mut seen, mut grounds) = (vec![], vec![]);
    ctx.graphics(|g| ids.into_iter().filter_map(|id| Some((id, g.get(id)?))).for_each(|(id, l)| l.all_entries().for_each(|c| texts(&c.shape, c.clip_rect, id, &mut seen, &mut grounds))));
    seen.iter().any(|s| s.text == text && s.ink.right() < r.left() && r.y_range().expand(4.0).contains(s.ink.center().y))
}
/// what is wrong with the picture that was just painted
pub(super) fn faults(ctx: &egui::Context) -> Vec<String> {
    let ids: Vec<egui::LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let (mut seen, mut grounds) = (vec![], vec![]);
    ctx.graphics(|g| {
        for id in ids {
            if let Some(l) = g.get(id) {
                l.all_entries().for_each(|c| texts(&c.shape, c.clip_rect, id, &mut seen, &mut grounds));
            }
        }
    });
    let scr = ctx.content_rect();
    let mut out = vec![];
    let mut n = 0;
    // (a text that a later ground covers is not in sight)
    seen.retain(|s| {
        n += 1;
        let ink = s.ink.intersect(s.clip);
        !grounds.iter().any(|(at, r)| *at >= n && r.expand(1.0).contains_rect(ink))
    });
    // in sight: at least half of its height is inside its clip (a list may be cut at its lower edge, it scrolls)
    seen.retain(|s| {
        let both = s.ink.intersect(s.clip);
        both.width() > 0.0 && both.height() > s.ink.height() * 0.5
    });
    // (a box at the edge of a page that scrolls is cut by the page, not by itself)
    let pages: Vec<egui::Rect> = seen.iter().map(|s| s.clip).filter(|c| c.height() >= 40.0).collect();
    for s in &seen {
        if s.stacked {
            out.push(format!("the letters of \"{}\" stand one under the other", s.text));
        }
        let box_ = s.clip.height() < 40.0;
        let edge = pages.iter().any(|p| (p.top() - s.clip.top()).abs() < 0.5 || (p.bottom() - s.clip.bottom()).abs() < 0.5);
        // (the whole path of a folder fits no box: it moves in it)
        if box_ && s.text.contains(['\\', '/']) && s.text.chars().count() > 40 {
            continue;
        }
        let (l, r) = (s.clip.left().max(scr.left()) - s.ink.left(), s.ink.right() - s.clip.right().min(scr.right()));
        if l > 1.5 || r > 1.5 {
            out.push(format!("\"{}\" is cut off, {:.0} points at its {} side{}", s.text, l.max(r), if l > r { "left" } else { "right" }, if box_ { " (in a box)" } else { "" }));
            if r > 1.5 && !box_ {
                let edge = s.clip.right().min(scr.right());
                out.push(format!("  wider than the page, which ends at {:.0}: {}", edge, super::probes_past(edge).join(", ")));
            }
        }
        if box_ && !edge && s.clip.contains(s.ink.center()) && (s.ink.top() < s.clip.top() - 1.5 || s.ink.bottom() > s.clip.bottom() + 1.5) {
            out.push(format!("\"{}\" is higher than its box", s.text));
        }
    }
    for (i, a) in seen.iter().enumerate() {
        for b in seen[i + 1..].iter().filter(|b| b.layer == a.layer) {
            let x = a.ink.intersect(a.clip).intersect(b.ink.intersect(b.clip));
            if x.width() > 2.0 && x.height() > 3.0 {
                out.push(format!("\"{}\" lies on \"{}\"", a.text, b.text));
            }
        }
    }
    out
}

impl App {
    fn ut_page(&mut self, ctx: &egui::Context, p: Page) {
        self.pages_away();
        self.place_toggle(Some(false));
        self.pj.upd.open = false;
        self.pj.setup.open = false;
        self.pj.dlg = None;
        self.desk.pal = None;
        let (demo, proj) = {
            let t = &self.ut.as_ref().unwrap().tls;
            (t.get("demo").cloned().unwrap_or_default(), t.get("demo-proj").cloned().unwrap_or_default())
        };
        match p {
            Page::Start => {
                self.start_page();
                self.choose("local", "long");
            }
            Page::Chat => self.select(&demo),
            Page::Folder => {
                self.select(&demo);
                let there = self.place_chat().is_some();
                if there {
                    self.ut_place(LONG[4]);
                } else {
                    self.ut.as_mut().unwrap().notes.push("The folder of a chat: it is not there".into());
                }
            }
            Page::Fly(f) => {
                self.start_page();
                self.choose("local", "long");
                self.side_open = f == Fly::Foot;
                self.pick.open = Some(f);
            }
            Page::Proj(t) => {
                self.select(&proj);
                self.open_tab(&proj, t);
                self.pj.tpl_name = "Zwei Programmierer und eine Prüferin".into();
                self.pj.pb.name = LONG[0].into();
                self.pj.pb.desc = LONG[4].into();
                self.pj.pb.selected = LONG[0].into();
            }
            Page::ForYou => self.open_inbox(),
            Page::Research => self.research_open(),
            Page::Set("devices") => {
                self.set_open("devices");
                self.pj.nodes.port = "65535".into();
                self.pj.nodes.pair_addr = "192.168.1.200:65535".into();
                self.pj.nodes.names.insert("me".into(), LONG[2].into());
                self.pj.nodes.pair_code = "WMQD-WMQ8".into();
            }
            Page::Set(p) => self.set_open(p),
            Page::SetList => self.set_gear(),
            Page::Model => {
                self.set_open("models");
                self.set_first_model();
            }
            Page::Service => {
                self.svc_open("");
                self.svc_choose("deepseek");
            }
            Page::Trust => self.notes_open(1),
            Page::Setup => self.setup_open(),
            Page::Bring => self.bring_open(),
            Page::Skills => {
                self.notes_open(2);
                self.ut_skills(LONG[4]);
            }
            Page::Timed => self.timed_open(),
            Page::Hooks => {
                self.hooks_open();
                self.ut_hooks(LONG[4]);
            }
            Page::Plug => {
                self.plug_open();
                self.ut_plug(LONG[4]);
            }
            Page::Weaves => {
                self.weaves_open();
                self.ut_weaves(LONG[4]);
            }
            Page::Screen => {
                self.screen_open();
                self.ut_pcpage(LONG[4]);
            }
            Page::Connect => {
                self.connect_open();
                self.ut_connect(LONG[4]);
            }
            Page::NewProject => {
                self.start_page();
                self.open_dialog(true);
            }
            Page::Search => {
                self.start_page();
                self.palette_toggle();
            }
        }
        ctx.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
    }
    /// everything that has a name gets a long one, and back
    fn ut_long(&mut self, on: bool) {
        let (demo, proj) = {
            let t = &self.ut.as_ref().unwrap().tls;
            (t.get("demo").cloned().unwrap_or_default(), t.get("demo-proj").cloned().unwrap_or_default())
        };
        let f = self.be.cfg.cards.join("long.json");
        if on {
            let card = json!({"id": "long", "label": LONG[3], "description": "test", "kind": "endpoint", "endpoint": {"baseUrl": "http://127.0.0.1:65535/v1"}, "roles": [],
                "api": {"modelId": "fake", "contextWindow": 131072, "maxTokens": 4096, "reasoning": true, "thinkingLevels": ["off", "low", "medium", "high"], "effortDefault": "high"}, "guard": {"budgetChars": 40000}, "notes": "test only"});
            let _ = std::fs::write(&f, card.to_string());
            let m = json!({"provider": "local", "id": "long"});
            let roster = json!([{"name": LONG[1], "model": m, "permission": "write", "maxCopies": 16, "thinking": "medium", "job": "liest jeden Text zweimal, einmal vorwärts und einmal rückwärts"}, {"name": "Prüfer", "model": m, "permission": "read", "maxCopies": 1, "thinking": "high", "job": ""}]);
            let r = self.be.project_update(&proj, &json!({"name": LONG[0]})).and_then(|_| self.be.project_set_roster(&proj, roster.as_array().map(Vec::as_slice).unwrap_or_default()));
            let there = r.as_ref().is_ok_and(|v| v["name"] == json!(LONG[0]) && v["roster"][0]["name"] == json!(LONG[1]) && v["roster"].as_array().is_some_and(|l| l.len() == 2));
            self.ut_check("UI: clean: the long names are in place", there, format!("{:?}", r));
            self.be.session_rename(&demo, LONG[4]);
            let b = self.be.playbook_save(&proj, LONG[0], LONG[4]);
            self.ut_check("UI: clean: a playbook with a long name", b.is_ok(), format!("{:?}", b.err()));
            // (and applied, so that the page also shows what applying did)
            let a = self.be.playbook_apply(&proj, LONG[0]);
            self.ut_check("UI: clean: a playbook with a long name is applied", a.is_ok(), format!("{:?}", a.err()));
            self.pj.pb.list = self.be.playbooks_list();
        } else {
            let _ = self.be.project_update(&proj, &json!({"name": "Corner shop website"})).and_then(|_| self.be.project_set_roster(&proj, &[]));
            let _ = std::fs::remove_file(&f);
            self.cur = None;
            self.choose("local", "fake-endpoint");
            self.pj.nodes.names.clear();
            self.pj.tpl_name.clear();
            self.pj.pb.name.clear();
            self.pj.pb.desc.clear();
        }
        self.be.emit(json!({"t": "catalogue", "list": self.be.catalogue()}));
    }
    /// true: every button of this page was under the pointer
    fn ut_hands(&mut self, ctx: &egui::Context, page: &str) -> bool {
        let now = self.pointer;
        let ut = self.ut.as_mut().unwrap();
        let Some((todo, way, twice)) = &mut ut.hands else {
            let mut l = crate::ui::pointer::all(ctx);
            l.sort_by(|a, b| a.min.y.total_cmp(&b.min.y).then(a.min.x.total_cmp(&b.min.x)));
            l.dedup_by(|a, b| a.center().distance(b.center()) < 1.0);
            println!("PLACES {} {}", l.len(), page);
            ut.hands_n += l.len();
            // (an event that is sent now is in the next frame, and what the pointer looked like there is known in the one after it)
            ut.hands = Some((l.into(), [None, None].into(), vec![]));
            return false;
        };
        if let Some(Some(r)) = way.pop_front()
            && now != egui::CursorIcon::PointingHand
        {
            // (a list that moved by a row between the look and the pointer: what is wrong stays wrong, so it is looked at once more)
            if !twice.contains(&r) {
                twice.push(r);
                todo.push_back(r);
            } else {
                let p = r.center();
                let note = format!("{}: hand: {} at {:.0}, {:.0} ({:.0} by {:.0}) shows {:?}", page, super::probe_name(p), p.x, p.y, r.width(), r.height(), now);
                ut.notes.push(note);
            }
        }
        let next = todo.pop_front();
        way.push_back(next);
        if let Some(r) = next {
            self.inject.push_back((vec![egui::Event::PointerMoved(r.center())], None));
        }
        let ut = self.ut.as_mut().unwrap();
        let over = ut.hands.as_ref().is_some_and(|h| h.0.is_empty() && h.1.iter().all(Option::is_none));
        if over {
            ut.hands = None;
        }
        over
    }
    pub(super) fn ut_clean(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        match stage - CLEAN_STAGE {
            0 => {
                let ut = self.ut.as_mut().unwrap();
                ut.look = 0;
                ut.notes.clear();
                // (also when only this part runs: a chat with words in it, and a project)
                let (demo, proj, folder) = (ut.tls.get("demo").cloned().unwrap_or_default(), ut.tls.get("demo-proj").cloned().unwrap_or_default(), ut.proj2.clone());
                if !self.sessions.iter().any(|r| r["id"] == json!(demo)) {
                    let v = self.be.session_new(None, None);
                    self.ut_check("UI: (setup) clean: a chat", v.is_ok(), format!("{:?}", v));
                    let id = v.map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                    let _ = self.be.session_prompt(&id, "NOREASON hello");
                    self.ut.as_mut().unwrap().tls.insert("demo".into(), id);
                }
                if proj.is_empty() {
                    let v = self.be.project_create("Corner shop website", &folder, &json!({"provider": "local", "id": "fake-endpoint"}), None);
                    self.ut_check("UI: (setup) clean: a project", v.is_ok(), format!("{:?}", v.as_ref().err()));
                    self.ut.as_mut().unwrap().tls.insert("demo-proj".into(), v.map(|v| str_of(&v, "id").to_string()).unwrap_or_default());
                }
                self.ut_long(true);
                Some(stage + 1)
            }
            1 => {
                let n = self.ut.as_ref().unwrap().look;
                let (Some((w, h, zoom, size)), (page, name)) = (SIZES.get(n / PAGES.len()).copied(), PAGES[n % PAGES.len()]) else {
                    return Some(stage + 1);
                };
                // (a run in pieces shares the sizes too: QD_UITEST_CLEAN_SIZE="0,1" are the first two)
                if std::env::var("QD_UITEST_CLEAN_SIZE").is_ok_and(|s| !s.split(',').any(|x| x.parse() == Ok(n / PAGES.len()))) {
                    self.ut.as_mut().unwrap().look = (n / PAGES.len() + 1) * PAGES.len();
                    return Some(stage);
                }
                // (while working on some pages: QD_UITEST_CLEAN_PAGE="Models and roles|Memory". "project" and "others" are the halves
                // of a run in pieces. The first page also sets the size, so it is always in)
                let ours = |p: String| match p.as_str() {
                    "project" => matches!(page, Page::Proj(_)),
                    "others" => !matches!(page, Page::Proj(_)),
                    _ => p.split('|').any(|x| x == name),
                };
                if n % PAGES.len() != 0 && std::env::var("QD_UITEST_CLEAN_PAGE").is_ok_and(|p| !ours(p)) {
                    self.ut.as_mut().unwrap().look = n + 1;
                    return Some(stage);
                }
                if frames == 1 {
                    if n % PAGES.len() == 0 {
                        let light = size == LIGHT;
                        // (once as a person has it at first, with "More options" closed everywhere: such a page was cut off, and with all of
                        // it open it was not)
                        self.set.all = !light && std::env::var_os("QD_UITEST_FOLDED").is_none();
                        self.look_set(ctx, Look { palette: if light { PALETTES.iter().position(|p| p.id == "yuzu-grove").unwrap_or(0) } else { 0 }, light, tex: None, gradient: true });
                        ctx.set_zoom_factor(zoom);
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w / zoom, h / zoom)));
                    }
                    self.ut_page(ctx, page);
                }
                // three looks at each page: its top (a page stands where it was left, so up first), and further down
                let at = if n % PAGES.len() == 0 { 74 } else { 40 };
                if frames as usize == at - 32 {
                    self.ut_wheel(ctx.content_rect().center() + egui::vec2(60.0, 0.0), 150.0);
                }
                // the pointer goes over everything that can be pressed here, once: is it a hand there?
                if frames as usize == at - 1 && n < PAGES.len() && self.ut.as_ref().unwrap().handed <= n {
                    self.ut.as_mut().unwrap().frames -= 1;
                    if self.ut_hands(ctx, name) {
                        let ut = self.ut.as_mut().unwrap();
                        (ut.handed, ut.frames) = (n + 1, at as u32 - 14);
                        self.inject.push_back((vec![egui::Event::PointerMoved(ctx.content_rect().center() + egui::vec2(60.0, 0.0))], None));
                    }
                    return None;
                }
                let turn = (frames as usize).saturating_sub(at);
                if frames as usize >= at && turn % 24 == 0 {
                    let mut all = faults(ctx);
                    // (a box that opens by itself lies over the page, and takes the next press)
                    all.extend(self.alert.take().map(|a| format!("a message box opened over it: {}", a)));
                    if matches!(page, Page::Start) && self.start_over > 1.0 {
                        all.push(format!("has to be scrolled, {:.0} points ({} cards, {} things wait)", self.start_over, self.desk.cards.len(), self.waiting_count()));
                    }
                    for f in all {
                        let note = format!("{}: {} ({})", name, f, size);
                        let ut = self.ut.as_mut().unwrap();
                        // (the same fault at another size is one fault)
                        if !ut.notes.iter().any(|x| x.starts_with(&format!("{}: {} (", name, f))) {
                            ut.notes.push(note);
                        }
                    }
                    if turn == 0 && std::env::var("QD_UITEST_CLEAN_SHOTS").is_ok() {
                        self.ut_shoot(&format!("clean-{}-{:02}-{}.png", n / PAGES.len(), n % PAGES.len(), name.to_lowercase().replace(|c: char| !c.is_alphanumeric(), "-")));
                    }
                    if turn >= 48 {
                        self.ut.as_mut().unwrap().walked.insert(n % PAGES.len());
                        self.ut.as_mut().unwrap().look = n + 1;
                        return Some(stage);
                    }
                    let p = ctx.content_rect().center() + egui::vec2(60.0, 0.0);
                    self.ut_wheel(p, -9.0);
                }
                if el > 40.0 {
                    self.ut_check("UI: clean: the pages open", false, format!("{} at {}", name, size));
                    self.ut.as_mut().unwrap().look = n + 1;
                    return Some(stage);
                }
                None
            }
            2 => {
                self.set.all = true;
                let (arrows, notes): (Vec<String>, Vec<String>) = std::mem::take(&mut self.ut.as_mut().unwrap().notes).into_iter().partition(|n| n.contains(": hand: "));
                let n = std::mem::take(&mut self.ut.as_mut().unwrap().hands_n);
                self.ut.as_mut().unwrap().handed = 0;
                // (the pointer goes over them at the first size only, and a run in pieces may leave that one to another piece)
                let first = std::env::var("QD_UITEST_CLEAN_SIZE").map_or(true, |s| s.split(',').any(|x| x == "0"));
                self.ut_check(&format!("UI: clean: the mouse pointer is a hand over everything that can be pressed ({} places)", n), (n > 0 || !first) && arrows.is_empty(), arrows.join("\n"));
                for (_, name) in PAGES {
                    let mine: Vec<&String> = notes.iter().filter(|n| n.starts_with(&format!("{}: ", name))).collect();
                    self.ut_check(&format!("UI: clean: nothing is cut off or lies on something else: {}", name), mine.is_empty(), mine.iter().take(12).map(|s| s.as_str()).collect::<Vec<_>>().join("\n     "));
                }
                self.ut_long(false);
                self.look_set(ctx, Look::default());
                ctx.set_zoom_factor(1.0);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                self.pj.dlg = None;
                self.desk.pal = None;
                self.start_page();
                Some(stage + 1)
            }
            _ => {
                if frames < 20 {
                    return None;
                }
                let left = self.alert.take();
                self.ut_check("UI: clean: no message box is left after the walk", left.is_none(), left.unwrap_or_default());
                #[cfg(feature = "voice")]
                if std::env::var("QD_UITEST_SIMPLE_ONLY").as_deref() != Ok("1") {
                    return Some(voicetest::VOICE_STAGE);
                }
                Some(END_STAGE)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::theme::{button, seg, seg_btn, setup};

    /// a row that wraps, `before` wide, then a choice, in a page `wide` wide: what is wrong with it, the height of the choice, and where the page's texts end
    fn row(wide: f32, before: f32, options: &[&str]) -> (Vec<String>, f32, f32) {
        let ctx = egui::Context::default();
        setup(&ctx);
        let (mut out, mut h, mut right) = (vec![], 0.0, 0.0);
        for i in 0..3 {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(wide, 900.0))), time: Some(i as f64), ..Default::default() };
            let mut o = ctx.run_ui(input, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if before > 0.0 {
                        ui.allocate_exact_size(egui::vec2(before, 24.0), egui::Sense::hover());
                    }
                    let all: Vec<Rect> = seg(ui, |ui| options.iter().map(|t| seg_btn(ui, *t == options[0], t, None).rect).collect());
                    let one = all.iter().fold(Rect::NOTHING, |a, r| a.union(*r));
                    (h, right) = (one.height(), one.right());
                    button(ui, true, "after it");
                });
                // (the shapes are still there inside the pass)
                out = faults(ui.ctx());
            });
            o.textures_delta.clear();
        }
        (out, h, right)
    }

    #[test]
    fn a_choice_that_does_not_fit_goes_to_the_next_line() {
        let run = ["read", "write", "run"];
        for wide in (150..900).step_by(7) {
            for before in [0.0, 40.0, 90.0, 130.0, wide as f32 - 60.0, wide as f32 - 31.0, wide as f32 - 12.0] {
                let (bad, h, right) = row(wide as f32, before.min(wide as f32 - 8.0), &run);
                assert!(bad.is_empty() && h < 30.0 && right <= wide as f32, "page {} wide, {} before it: height {}, ends at {}, {:?}", wide, before, h, right, bad);
            }
        }
        // more than a whole line: over two lines, and no word is broken
        let long = ["As it is now", "Quieter than that", "Louder than that", "Only when I ask for it"];
        for wide in (190..700).step_by(13) {
            let (bad, h, right) = row(wide as f32, 60.0, &long);
            assert!(bad.is_empty() && h < 24.0 * 5.0 && right <= wide as f32, "page {} wide: height {}, ends at {}, {:?}", wide, h, right, bad);
        }
    }
}
