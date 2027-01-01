// The message box, and what slides up from it: one button for who answers and how hard it thinks, one for what goes along,
// one that sends or stops. Everything else about the next message is behind these.
use super::*;
use super::files::Origin;
use crate::platform::Kind;
use crate::rich;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align, Color32, Frame, Layout, Margin, Rect, ScrollArea, Sense, Stroke, Ui, Vec2};

/// the models of the PC's list under their headings
fn groups(c: &Value) -> Vec<(String, Vec<Value>)> {
    let mut l: Vec<(String, Vec<Value>)> = vec![];
    for m in c["list"].as_array().into_iter().flatten() {
        let g = s(m, "group").to_string();
        match l.iter_mut().find(|(n, _)| *n == g) {
            Some((_, v)) => v.push(m.clone()),
            None => l.push((g, vec![m.clone()])),
        }
    }
    l
}
/// what was pressed in a list of models: a maker's arrow (or the way back, ""), a star, or a model
enum Press {
    Open(String),
    Star(Value, bool),
    Take(Value),
}
/// the favorites, then every maker behind its arrow, then the models that have no maker's list (on the PCs). `maker`: whose whole list
/// stands here instead. A Vabrik from before the favorites says nothing about them: there every model stands under its heading
fn menu(ui: &mut Ui, l: &[Value], maker: &str, mine: impl Fn(&Value) -> bool) -> Option<Press> {
    let mut out = None;
    let c = json!({"list": l});
    let has_list = |m: &Value| !m["nth"].is_null();
    if !maker.is_empty() {
        let mut of: Vec<&Value> = l.iter().filter(|m| has_list(m) && s(m, "group") == maker).collect();
        of.sort_by_key(|m| m["nth"].as_u64().unwrap_or(0));
        let (r, resp) = row(ui, 46.0, BG2());
        icon(ui.painter(), Ic::Back, pos2(r.left() + 10.0, r.center().y), 20.0, TEXT());
        rich::line(ui.painter(), maker, strong(16.5), TEXT(), r.width() - 40.0).paint(ui.painter(), pos2(r.left() + 28.0, r.center().y - 10.0));
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Back from {}", maker)));
        if resp.clicked() {
            out = Some(Press::Open(String::new()));
        }
        muted(ui, "Newest first. A star makes a model a favorite.", 14.0);
        for m in of {
            out = model_row(ui, m, mine(m), At::All).or(out);
        }
        return out;
    }
    let fav: Vec<&Value> = l.iter().filter(|m| has_list(m) && m["ready"] != json!(false) && (m["fav"] != json!(false) || mine(m))).collect();
    if !fav.is_empty() {
        ui.add_space(GAP);
        heading(ui, "Favorites");
        for m in fav {
            out = model_row(ui, m, mine(m), At::Fav).or(out);
        }
    }
    for (g, l) in groups(&c) {
        ui.add_space(GAP);
        // (signed out, or its program is missing: the row says so instead of opening a list of what cannot answer)
        if has_list(&l[0]) {
            let off = l.iter().all(|m| m["ready"] == json!(false));
            let new = l.iter().filter(|m| m["new"] == json!(true)).count();
            let note = if off { s(&l[0], "note").to_string() } else if new > 0 { format!("{} new", new) } else { String::new() };
            let (r, resp) = row(ui, 46.0, BG2());
            let p = ui.painter().clone();
            icon(&p, Ic::Next, pos2(r.right() - 10.0, r.center().y), 18.0, MUTED());
            let t = galley(&p, &note, sans(13.5), MUTED(), r.width() * 0.45);
            let x = r.right() - 28.0 - t.size().x;
            p.galley(pos2(x, r.center().y - t.size().y / 2.0), t, MUTED());
            let n = rich::line(&p, &g, strong(16.5), if off { MUTED() } else { TEXT() }, x - 10.0 - r.left());
            let y = r.center().y - n.size().y / 2.0;
            n.paint(&p, pos2(r.left(), y));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Every model of {}", g)));
            if resp.clicked() {
                out = Some(Press::Open(g));
            }
            continue;
        }
        heading(ui, &g);
        for m in &l {
            out = model_row(ui, m, mine(m), At::Head).or(out);
        }
    }
    out
}
#[derive(Clone, Copy, PartialEq)]
enum At {
    Head,
    Fav,
    All,
}
/// one model: its name, what it says about itself, and at the right the tick, a word, or (in its maker's list) the star
fn model_row(ui: &mut Ui, m: &Value, mine: bool, at: At) -> Option<Press> {
    let ready = m["ready"] != json!(false);
    let say = s(m, "say");
    let (r, resp) = row(ui, if say.is_empty() { 46.0 } else { 60.0 }, BG2());
    let p = ui.painter().clone();
    let mut right = r.right();
    let mut out = None;
    if at == At::All {
        let fav = m["fav"] != json!(false);
        let sr = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), egui::Vec2::splat(44.0));
        let b = ui.interact(sr, resp.id.with("star"), egui::Sense::click());
        star(&p, sr.center(), 9.5, if fav { ACCENT() } else { MUTED() }, fav);
        b.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, fav, format!("{}: favorite", s(m, "label"))));
        if b.clicked() {
            out = Some(Press::Star(m.clone(), !fav));
        }
        right -= 40.0;
    }
    let right = if mine {
        icon(&p, Ic::Check, pos2(right - 12.0, r.center().y), 21.0, ACCENT());
        right - 30.0
    } else {
        let note = match s(m, "note") {
            "" if at == At::Fav => s(m, "group"),
            "" if at == At::All && m["new"] == json!(true) => "new",
            n => n,
        };
        let g = galley(&p, note, sans(13.5), MUTED(), r.width() * 0.45);
        let x = right - g.size().x;
        p.galley(pos2(x, r.center().y - g.size().y / 2.0), g, MUTED());
        x - 10.0
    };
    let n = rich::line(&p, short_model(s(m, "label")), strong(16.5), if ready { TEXT() } else { MUTED() }, right - r.left());
    let y = if say.is_empty() { r.center().y - n.size().y / 2.0 } else { r.top() + 9.0 };
    n.paint(&p, pos2(r.left(), y));
    if !say.is_empty() {
        rich::line(&p, say, sans(13.5), MUTED(), right - r.left()).paint(&p, pos2(r.left(), r.top() + 32.0));
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, ready, mine, s(m, "label")));
    if resp.clicked() { Some(Press::Take(m.clone())) } else { out }
}
fn words(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

/// under this much room for the page and the box together, only the box and its buttons are there
const LOW: f32 = 230.0;
/// what stands under the words in the box: its buttons and the edges around them
const UNDER: f32 = 84.0;
const NO_FILES: &str = "A question for the web takes no files. Take them off, or send it as a message.";
/// what the box says when a model that makes pictures reads it
const PICTURE: &str = "What should be in the picture?";
const CLIP: &str = "What should happen in the clip?";
/// how much a chat may do without asking (the PC's freedom.rs): its word, its name, what it means
const PAUSE: [(&str, &str, &str); 2] = [
    ("step", "After this step", "The team finishes what it has in hand and starts nothing new."),
    ("now", "Right away", "Models stop where they are, and programs they started end. Their work is kept, and they carry on from there."),
];
const FREE: &[(&str, &str, &str)] = &[
    ("manual", "Manual", "Asks you before every change and every command."),
    ("edits", "Edits", "Edits files in its folder without asking. Asks before commands."),
    ("auto", "Auto", "Edits files, runs commands, uses git and downloads in its folder without asking. Asks before it sends or publishes something, deletes work, touches other folders or changes Windows."),
    ("auto+", "Auto+", "Never asks. It may delete, install, send and publish on its own."),
];
/// the one mode in place of the first three while the chat's owner does not write code (the PC's alone.rs)
const ITSELF: (&str, &str, &str) = ("itself", "Works by itself", "Does the work in its folder without asking, and leaves everything else on the PC alone. Asks before it puts something online, sends, signs in, installs for the whole PC or deletes for good.");

/// the permission that a word means (the PC's commands.rs, freedom_like)
pub(super) fn free_like(q: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    let w = match q {
        "ask" | "default" | "manual" => "manual",
        "edit" | "accept" | "acceptedits" | "edits" => "edits",
        "auto" | "automatic" => "auto",
        "auto+" | "auto +" | "autoplus" | "auto plus" | "auto-plus" => "auto+",
        _ => return None,
    };
    FREE.iter().find(|x| x.0 == w)
}
/// how much a team that the architect sets up may cost (autoteam.rs on the PC)
const AIMS: [(&str, &str, &str); 3] = [
    ("quick", "Quick", "A small team on lighter models, looked at once at the end. Uses the least of your plans."),
    ("good", "Good", "Up to six roles, each finished piece looked at by a judge."),
    ("best", "Best", "The strongest models, up to ten roles, and a second look at the whole at the end. Uses the most of your plans."),
];

impl PhoneApp {
    // ---------------------------------------------------------------- who answers
    /// a model of the PC's list as a choice; it thinks as hard as the last one did, if it can
    pub(super) fn as_pick(&self, m: &Value, was: Option<&Pick>) -> Pick {
        let levels = words(&m["levels"]);
        let think = was.map(|p| p.thinking.clone()).filter(|t| levels.contains(t)).or_else(|| m["def"].as_str().map(String::from).filter(|t| levels.contains(t))).or_else(|| levels.first().cloned()).unwrap_or_default();
        Pick { model: Model::of(m).unwrap_or_default(), thinking: think, levels, free: was.map(|p| p.free.clone()).unwrap_or_default() }
    }
    /// who answers what is typed on this page
    pub(super) fn pick(&self) -> Option<Pick> {
        if let Screen::Session(sid) = &self.screen {
            let t = self.tx.as_ref().filter(|t| t.sid == *sid)?;
            return Some(Pick { model: t.model.clone()?, thinking: t.thinking.clone(), levels: t.levels.clone(), free: t.free.clone() });
        }
        let place = self.place()?;
        if let Some(p) = self.picks.get(&place) {
            return Some(p.clone());
        }
        // a project's own choice
        if let Some(pid) = place.strip_prefix("pid:") {
            if let Some(a) = self.teams.get(pid).map(|t| &t["architect"]).filter(|a| a.is_object()) {
                return Some(Pick { model: Model::of(a)?, thinking: s(a, "thinking").into(), levels: words(&a["levels"]), free: String::new() });
            }
            let label = self.project(pid).map(|p| s(&p, "model").to_string()).filter(|l| !l.is_empty())?;
            return Some(Pick { model: Model { label, ..Default::default() }, ..Default::default() });
        }
        // the last one that was used, or the first that is ready
        let c = self.catalog.as_ref()?;
        let l = c["list"].as_array()?;
        let last = &c["last"];
        // ("Vabrik chooses": with the first message)
        if c["choose"].is_object() && s(last, "id") == s(&c["choose"], "id") && s(last, "provider") == s(&c["choose"], "provider") {
            return Some(self.as_pick(&c["choose"], None));
        }
        let m = l.iter().find(|m| s(m, "id") == s(last, "id") && s(m, "provider") == s(last, "provider")).or_else(|| l.iter().find(|m| m["ready"] == json!(true) && m["draws"] != json!(true)))?;
        let mut p = self.as_pick(m, None);
        if let Some(t) = last["thinking"].as_str().filter(|t| p.levels.iter().any(|x| x == t)) {
            p.thinking = t.into();
        }
        Some(p)
    }
    /// the owner chose: for the open chat it counts from the next message on
    pub(super) fn choose(&mut self, p: Pick, role: Option<&(String, String)>) {
        if let Some((pid, role)) = role {
            let mut a = json!({"pid": pid, "model": {"provider": p.model.provider, "id": p.model.id}, "thinking": p.thinking});
            if role.is_empty() { a["architect"] = json!(true) } else { a["role"] = json!(role) }
            return self.act(&format!("team@{}", pid), "team_set", a);
        }
        if let Screen::Session(sid) = self.screen.clone() {
            let Some(t) = self.tx.as_mut() else { return };
            let mut a = json!({"sid": sid, "asks": true});
            if t.model.as_ref() != Some(&p.model) {
                a["model"] = json!({"provider": p.model.provider, "id": p.model.id});
            }
            if t.thinking != p.thinking {
                a["thinking"] = json!(p.thinking);
            }
            if t.free != p.free {
                a["free"] = json!(p.free);
                a["auto"] = json!(p.free != "manual");
            }
            (t.model, t.thinking, t.levels, t.free) = (Some(p.model), p.thinking, p.levels, p.free);
            self.net.call(&format!("set:{}", sid), "chat_set", a);
        } else if let Some(place) = self.place() {
            self.picks.insert(place.clone(), p);
            self.files_ask(&place);
        }
    }
    fn picked_for(&self, role: Option<&(String, String)>) -> Option<Pick> {
        let Some((pid, role)) = role else { return self.pick() };
        let r = crew::who(self.teams.get(pid)?, role)?;
        let m = if r["model"].is_object() { &r["model"] } else { &r };
        Some(Pick { model: Model::of(m)?, thinking: s(&r, "thinking").into(), levels: words(&r["levels"]), free: String::new() })
    }

    /// the model of the box, when it can lead a new project. (Left to Vabrik, or one that makes pictures: the PC takes one)
    fn leads(&self) -> Option<Pick> {
        self.pick().filter(|p| !self.draws() && !["vabrik", "node", ""].contains(&p.model.provider.as_str()))
    }
    /// what is written goes to a model that makes pictures
    fn draws(&self) -> bool {
        self.makes().is_some()
    }
    /// ... and what the box asks then
    fn makes(&self) -> Option<&'static str> {
        let m = self.pick()?.model;
        let r = self.catalog.as_ref()?["list"].as_array()?.iter().find(|r| r["draws"] == json!(true) && s(r, "id") == m.id && s(r, "provider") == m.provider)?;
        Some(if r["films"] == json!(true) { CLIP } else { PICTURE })
    }

    // ---------------------------------------------------------------- the box
    /// is there something to write on this page: what the box says, and where the words are kept
    fn box_of(&self) -> Option<(String, String)> {
        match &self.screen {
            Screen::Home if self.mode == Mode::Web => Some(("new:chat".into(), "What do you want to know?".into())),
            Screen::Home => self.place().map(|p| (p, if self.mode == Mode::Plan { "What should it plan?".into() } else if let Some(t) = self.makes() { t.into() } else { "Ask or tell it anything".into() })),
            Screen::Project(pid) => Some((format!("pid:{}", pid), if self.mode == Mode::Plan { "What should it plan?".into() } else { "What should it do?".into() })),
            Screen::Session(sid) if self.is_worker(sid) => None,
            Screen::Session(sid) => {
                let next = self.tx.as_ref().is_some_and(|t| t.sid == *sid && t.working);
                Some((format!("sid:{}", sid), if next { "The next message".into() } else if let Some(t) = self.makes() { t.into() } else { "Message".into() }))
            }
            Screen::Board(pid) if self.can("work") => Some((format!("board:{}", pid), "Add another task".into())),
            _ => None,
        }
    }
    pub(super) fn place_now(&self) -> Option<String> {
        self.box_of().map(|b| b.0)
    }
    /// what the button that sends is known by while the PC is at it
    pub(super) fn send_key(place: &str) -> String {
        format!("{}@{}", if place.starts_with("sid:") { "send" } else if place.starts_with("board:") { "add" } else { "new" }, place)
    }
    pub(super) fn has_box(&self) -> bool {
        self.pc.is_some() && self.compare.is_none() && self.box_of().is_some()
    }
    pub(super) fn composer(&mut self, ui: &mut Ui) {
        let Some((place, hint)) = self.box_of() else { return };
        let board = place.starts_with("board:");
        // (a message that waits for its model can be stopped too: it comes back into the box)
        let working = matches!(self.screen, Screen::Session(_)) && self.tx.as_ref().is_some_and(|t| t.working || t.waiting.as_ref().is_some_and(|w| !w.failed));
        let send_key = Self::send_key(&place);
        let chats = self.can("chats");
        ui.spacing_mut().item_spacing.y = GAP;
        // a phone on its side with its keyboard open has little more than the box: what stands over it is left out or said in one line then
        let (top, low) = (ui.cursor().top(), self.room < LOW);
        // where a new chat goes, and what the message is meant to be: quiet words above the box
        if (self.screen == Screen::Home || self.mode != Mode::Say) && !low {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = TIGHT;
                if self.screen == Screen::Home && self.mode != Mode::Web {
                    let t = match &self.at {
                        Some(pid) => self.project_name(pid),
                        None if chats => "Just a chat".into(),
                        None => "Choose a project".into(),
                    };
                    let r = word(ui, if self.at.is_some() { Ic::Folder } else { Ic::Chat }, &t, Ic::Down);
                    self.spots.borrow_mut().insert("where".into(), r.rect);
                    if r.clicked() {
                        self.open_sheet(Sheet::Where);
                    }
                }
                let m = match self.mode {
                    Mode::Say => None,
                    Mode::Plan => Some((Ic::Plan, "Plan it first")),
                    Mode::Web => Some((Ic::Globe, "Look it up on the web")),
                };
                if let Some((ic, t)) = m {
                    if word(ui, ic, t, Ic::Close).clicked() {
                        self.set_mode(Mode::Say);
                    }
                }
            });
        }
        if self.is_reading() && word(ui, Ic::Sound, "Reading aloud", Ic::Close).clicked() {
            self.hush();
        }
        self.queue_rows(ui, &place);
        if !low {
            self.suggest_row(ui, &place);
        }
        let id = egui::Id::unique(format!("box {}", place));
        // (only from here down: what lies above would be covered, and never feel a press)
        let whole = ui.interact(ui.available_rect_before_wrap(), id.with("tap"), Sense::click());
        let mut focus = whole.clicked();
        if std::mem::take(&mut self.focus) {
            focus = true;
        }
        let lit = ui.ctx().animate_bool_with_time(id.with("lit"), ui.memory(|m| m.has_focus(id)), 0.15);
        // (a little of the glow comes through it)
        let glass = if look().shows_gradient() { alpha(BG2(), GLASS) } else { BG2() };
        Frame::new().fill(glass).stroke(Stroke::new(1.0, over(LINE(), MUTED(), lit * 0.35))).corner_radius(LARGE).inner_margin(Margin::same(8)).show(ui, |ui| {
            if !board && !low {
                self.files_view(ui, &place);
            } else if let n @ 1.. = self.files.of(&place).count() {
                let ready = self.files.whole(&place);
                muted(ui, if !ready { "The files are not ready yet".to_string() } else if n == 1 { "One file goes along".into() } else { format!("{} files go along", n) }, 13.0);
            }
            if self.speech_box(ui, &place) {
                return;
            }
            let mut text = self.drafts.remove(&place).unwrap_or_default();
            if let Some((t, now)) = self.commands_view(ui, &place, &text) {
                text = t;
                focus = true;
                if now {
                    let t = std::mem::take(&mut text);
                    self.command(&place, &t);
                }
            }
            if let Some(t) = self.names_view(ui, &place, &text) {
                text = t;
                focus = true;
            }
            let w = ui.available_width();
            let mics = if self.can_talk() && (!text.trim().is_empty() || working) { 48.0 } else { 0.0 };
            // as high as the words, up to six lines or so, and never so high that Send is under the keyboard; then they scroll
            let most = (self.room - (ui.cursor().top() - top) - UNDER).clamp(40.0, 150.0);
            let area = ScrollArea::vertical().id_salt(("box", &place)).min_scrolled_height(most).max_height(most);
            let r = crate::flick::list(ui, &format!("box {}", place), area, |ui| {
                    self.plat.text_field(ui, id, &mut text, Kind::Message, |ui, t| {
                        rich::edit(ui, t, sans(17.0), true, |e| e.id(id).hint_text(egui::RichText::new(&hint).line_height(Some(17.0 * rich::LEAD)).color(alpha(MUTED(), 0.85))).desired_rows(1).desired_width(w - 16.0).frame(Frame::new().inner_margin(Margin::symmetric(8, 8))))
                    })
                })
                .inner;
            if focus {
                r.request_focus();
            }
            self.spots.borrow_mut().insert("box".into(), r.rect);
            // on a PC Enter sends and Shift+Enter begins a line; on a phone Enter begins a line
            let enter = r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && i.modifiers.ctrl);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                if !board {
                    let add = round(ui, Ic::Plus, 40.0, BG3(), TEXT(), true, "Add a photo, a file, or a plan");
                    self.spots.borrow_mut().insert("attach".into(), add.rect);
                    if add.clicked() {
                        self.open_sheet(Sheet::Plus);
                    }
                    if let Some(p) = self.pick().filter(|_| chats && self.mode != Mode::Web) {
                        // (one that makes pictures does nothing that needs a yes)
                        let free = (self.can("free") && !self.draws()).then(|| self.free_now().1);
                        let side = free.map_or(0.0, |t| galley(ui.painter(), t, sans(14.5), MUTED(), 90.0).size().x + 2.0 * STEP + GAP);
                        let r = ui.scope(|ui| {
                            ui.set_max_width((ui.available_width() - 48.0 - mics - side).max(80.0));
                            // (the effort is left out before the name is cut)
                            let (name, more) = (short_model(&p.model.label), level(&p.thinking));
                            let wide = |t: &str, f| galley(ui.painter(), t, f, TEXT(), 1000.0).size().x;
                            let fits = wide(name, strong(14.5)) + wide(&more, sans(14.5)) + 2.0 * (GAP + EDGE) <= ui.available_width();
                            soft(ui, None, name, if fits { &more } else { "" }, TEXT())
                        }).inner;
                        self.spots.borrow_mut().insert("model".into(), r.rect);
                        if r.clicked() {
                            self.net.call("catalog", "catalog", json!({"all": true, "choose": true}));
                            self.open_sheet(Sheet::Model(None));
                        }
                        // how much it asks: only its name, so that the model beside it keeps its room
                        if let Some(t) = free {
                            let g = galley(ui.painter(), t, sans(14.5), MUTED(), 90.0);
                            let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 2.0 * STEP, 40.0), Sense::click());
                            if resp.is_pointer_button_down_on() {
                                ui.painter().rect_filled(r, half(r), BG3());
                            }
                            ui.painter().galley(pos2(r.left() + STEP, r.center().y - g.size().y / 2.0), g, MUTED());
                            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Permissions: {}", t)));
                            self.spots.borrow_mut().insert("free".into(), r);
                            if resp.clicked() {
                                self.open_sheet(Sheet::Free);
                            }
                        }
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let files = !board && self.files.of(&place).next().is_some();
                    let some = !text.trim().is_empty() || files;
                    let ok = some && (board || self.files.whole(&place)) && !self.busy.contains(&send_key) && matches!(self.conn, Conn::Up { .. });
                    if working && !some {
                        let on = !self.busy.contains(&format!("stop@{}", place));
                        let b = round(ui, Ic::Stop, 40.0, PAPER(), INK(), on, "Stop");
                        self.spots.borrow_mut().insert("Stop".into(), b.rect);
                        if self.can_talk() {
                            self.mic_button(ui, &place);
                        }
                        if b.clicked() && on {
                            let sid = place.trim_start_matches("sid:").to_string();
                            self.took = Some(sid.clone());
                            self.act(&format!("stop@{}", place), "stop", json!({"sid": sid}));
                        }
                        return;
                    }
                    // nothing to send yet: it can be said
                    if !some && self.can_talk() && !self.busy.contains(&send_key) {
                        self.mic_button(ui, &place);
                        return;
                    }
                    let b = round(ui, Ic::Up, 40.0, PAPER(), INK(), ok, "Send");
                    self.spots.borrow_mut().insert("Send".into(), b.rect);
                    // (more can be said behind what stands there)
                    if self.can_talk() && !self.busy.contains(&send_key) {
                        self.mic_button(ui, &place);
                    }
                    if (b.clicked() || enter) && ok {
                        let t = std::mem::take(&mut text).trim().to_string();
                        if let Err(back) = self.send(&place, &send_key, t) {
                            text = back;
                        }
                    }
                });
            });
            if !text.is_empty() {
                self.drafts.insert(place.clone(), text);
            }
        });
    }
    /// what goes when the model is done, over the box: one row each
    /// a likely next message over the empty box; a tap puts it there, and it is sent like any other
    fn suggest_row(&mut self, ui: &mut Ui, place: &str) {
        let empty = self.drafts.get(place).is_none_or(|t| t.is_empty());
        let can = self.can("suggest");
        let Some(t) = self.tx.as_mut().filter(|t| place == format!("sid:{}", t.sid)) else { return };
        if can && t.wants_one(empty) {
            self.net.call(&format!("suggest:{}", t.sid), "suggest", json!({"sid": t.sid}));
        }
        let Some(say) = t.suggest.clone().filter(|_| empty && !t.working) else { return };
        // (all of it: a tap sends nobody into the unknown)
        let l = rich::block(ui.painter(), &say, sans(15.0), MUTED(), ui.available_width() - 2.0 * STEP - 8.0);
        let (r, resp) = ui.allocate_exact_size(vec2(l.size().x + 2.0 * STEP, (l.size().y + 2.0 * GAP).max(40.0)), Sense::click());
        let at = pos2(r.left() + STEP, r.center().y - l.size().y / 2.0);
        ui.painter().rect(r, 20.0, if resp.is_pointer_button_down_on() { BG3() } else { alpha(BG2(), 0.6) }, Stroke::new(1.0, LINE()), egui::StrokeKind::Inside);
        l.paint(ui.painter(), at);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Write: {}", say)));
        self.spots.borrow_mut().insert("suggest".into(), r);
        if resp.clicked() {
            self.drafts.insert(place.into(), say);
            self.focus = true;
        }
    }
    fn queue_rows(&mut self, ui: &mut Ui, place: &str) {
        let Some(t) = self.tx.as_ref().filter(|t| place == format!("sid:{}", t.sid)) else { return };
        let (l, working, sid) = (t.queue.clone(), t.working, t.sid.clone());
        if l.is_empty() {
            return;
        }
        // (its words begin where those of the rows do)
        let low = self.room < LOW;
        let say = if working { "Sent when the model is done" } else { "Not sent: the model was stopped" };
        ui.horizontal(|ui| {
            ui.add_space(STEP);
            muted(ui, if low { format!("{} waiting. {}", l.len(), say) } else { say.into() }, 13.0);
        });
        if low {
            return;
        }
        let mut act: Option<(usize, &str)> = None;
        let most = (self.room - 52.0 - 40.0 - UNDER).clamp(52.0, 3.0 * 52.0);
        ScrollArea::vertical().id_salt("queue").max_height(most).min_scrolled_height(most).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = TIGHT;
            for (n, q) in l.iter().enumerate() {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
                ui.painter().rect_filled(r, BOX, BG2());
                let live = !self.busy.contains(&format!("queue@{}", q.id)) && !self.busy.contains(&format!("queue@{}/{}", q.id, place));
                let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("queue", n)).max_rect(r).layout(Layout::right_to_left(Align::Center)));
                let ui = &mut ui;
                ui.spacing_mut().item_spacing.x = 0.0;
                if q.now {
                    ui.add_space(STEP);
                    muted(ui, if q.stops { "sent when the model has stopped" } else { "sent at the model's next step" }, 13.0);
                } else {
                    let b = quiet(ui, Ic::Close, 18.0, "Take it away");
                    self.spots.borrow_mut().insert(format!("queue away {}", n), b.rect);
                    if b.clicked() && live {
                        act = Some((n, "away"));
                    }
                    // (its files are on the PC already: only words can come back into the box)
                    if q.files.is_empty() {
                        let b = quiet(ui, Ic::Pencil, 18.0, "Change it");
                        self.spots.borrow_mut().insert(format!("queue edit {}", n), b.rect);
                        if b.clicked() && live {
                            act = Some((n, "edit"));
                        }
                    }
                    let t = if !working { "Send" } else if q.stops { "Stop and send" } else { "Send now" };
                    let g = galley(ui.painter(), t, sans(14.0), ACCENT2(), 120.0);
                    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 44.0), Sense::click());
                    if resp.is_pointer_button_down_on() {
                        ui.painter().rect_filled(r, half(r), BG3());
                    }
                    ui.painter().galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, ACCENT2());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
                    self.spots.borrow_mut().insert(format!("queue now {}", n), r);
                    if resp.clicked() && live {
                        act = Some((n, "now"));
                    }
                }
                let words = if q.text.trim().is_empty() { q.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ") } else { q.text.split_whitespace().collect::<Vec<_>>().join(" ") };
                let g = galley(ui.painter(), &words, sans(15.0), TEXT(), (ui.available_width() - STEP - 8.0).max(20.0));
                ui.painter().galley(pos2(r.left() + STEP, r.center().y - g.size().y / 2.0), g, TEXT());
            }
        });
        if let Some((n, what)) = act {
            let q = &l[n];
            // (one that is to be changed: its words come into this box when the PC has taken it back, on_done)
            let key = if what == "edit" { format!("queue@{}/{}", q.id, place) } else { format!("queue@{}", q.id) };
            self.act(&key, "queue", json!({"sid": sid, "id": q.id, "do": if what == "now" { "now" } else { "take" }}));
        }
    }
    /// the words leave the box. Err: they stay in it, something has to be chosen first
    pub(super) fn send(&mut self, place: &str, key: &str, text: String) -> Result<(), String> {
        // what the owner gives as a command is for Vabrik first (ask.rs)
        if self.can("ask") && !place.starts_with("board:") && super::ask::is_command(&text) && self.files.of(place).next().is_none() {
            self.command(place, &text);
            return Ok(());
        }
        // the owner's own command, in the chat's folder (shorts.rs on the PC)
        if let (Some(cmd), Some(sid), true) = (text.trim().strip_prefix('!').filter(|c| !c.trim().is_empty() && !c.starts_with(['!', '?'])), place.strip_prefix("sid:"), self.can("short")) {
            self.cmd_text = text.clone();
            self.act(&format!("run@{}", place), "run", json!({"sid": sid, "cmd": cmd.trim()}));
            return Ok(());
        }
        self.send_words(place, key, text)
    }
    pub(super) fn send_words(&mut self, place: &str, key: &str, text: String) -> Result<(), String> {
        let (kind, id) = place.split_once(':').unwrap_or(("new", place));
        if kind == "board" {
            // (if it does not go, its words are for the box again, like those of a message)
            self.file_ids(key, place, &text);
            self.act(key, "board_add", json!({"pid": id, "title": text}));
            return Ok(());
        }
        if self.mode == Mode::Web && kind == "new" {
            if self.files.of(place).next().is_some() {
                self.toast(NO_FILES, false);
                return Err(text);
            }
            self.file_ids(key, place, &text);
            self.act(key, "research_ask", json!({"q": text}));
            return Ok(());
        }
        // (a Vabrik from before has chats in projects only)
        if kind == "new" && (self.mode == Mode::Plan || !self.can("chats")) {
            self.open_sheet(Sheet::Where);
            self.toast("Choose the project it belongs to", true);
            return Err(text);
        }
        let atts: Vec<Att> = self.files.of(place).map(|c| Att { id: String::new(), name: c.name.clone(), kind: files::kind_of(&c.name).into(), bytes: c.bytes.unwrap_or(0), pic: false, size: (0, 0), secs: None, when: 0 }).collect();
        let files = self.file_ids(key, place, &text);
        let mut a = json!({"text": text});
        // (a Vabrik from before files is sent nothing it does not know)
        if !files.is_empty() {
            a["files"] = json!(files);
        }
        match kind {
            "sid" => {
                a["sid"] = json!(id);
                if let Some(t) = self.tx.as_mut().filter(|t| t.sid == id) {
                    t.say(&text, atts);
                }
                self.to_end = true;
                self.took = None;
                self.act(key, "send", a);
            }
            "pid" if self.mode == Mode::Plan => {
                a["pid"] = json!(id);
                self.act(key, "plan_new", a);
            }
            _ => {
                if kind == "pid" {
                    a["pid"] = json!(id);
                }
                if !self.can("chats") {
                    self.act(key, "new_session", a);
                    return Ok(());
                }
                // (in a project only what the owner changed: the rest is the project's own choice)
                let p = if kind == "pid" { self.picks.get(place).cloned() } else { self.pick() };
                if let Some(p) = p.filter(|p| !p.model.id.is_empty()) {
                    a["model"] = json!({"provider": p.model.provider, "id": p.model.id});
                    a["asks"] = json!(true);
                    if !p.thinking.is_empty() {
                        a["thinking"] = json!(p.thinking);
                    }
                    if !p.free.is_empty() {
                        a["free"] = json!(p.free);
                        a["auto"] = json!(p.free != "manual");
                    }
                }
                self.act(key, "chat_new", a);
            }
        }
        Ok(())
    }

    // ---------------------------------------------------------------- what slides up
    pub(super) fn sheet_layer(&mut self, ctx: &egui::Context) {
        // words that the PC did not take: their sheet again, once no other one is open
        if self.sheet.is_none() && let Some((sh, words)) = self.refused.pop() {
            self.open_sheet(sh);
            self.field = words;
        }
        let Some(sh) = self.sheet.clone() else { return };
        let t = ctx.animate_bool_with_time_and_easing(egui::Id::NULL.with("sheet"), !self.sheet_off, 0.18, egui::emath::easing::cubic_out);
        if self.sheet_off && t <= 0.001 {
            self.sheet = None;
            return;
        }
        let screen = ctx.content_rect();
        let (top, bottom) = self.plat.insets();
        let k = ctx.pixels_per_point();
        let (top, bottom) = (top / k, bottom / k);
        let photo = matches!(sh, Sheet::Photo(..));
        egui::Area::new(egui::Id::NULL.with("veil")).order(egui::Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
            let r = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, if photo { Color32::from_black_alpha((t * 245.0) as u8) } else { dim((t * 150.0) as u8) });
            if r.clicked() {
                self.sheet_off = true;
            }
        });
        if let Sheet::Photo(of, id) = &sh {
            return self.photo(ctx, screen, t, of, id);
        }
        let w = if self.wide { 440.0 } else { screen.width() };
        let hid = egui::Id::NULL.with(("sheet high", std::mem::discriminant(&sh)));
        let high: f32 = ctx.data(|d| d.get_temp(hid)).unwrap_or(screen.height() * 0.5);
        let most = screen.height() - top - bottom - if self.wide { 80.0 } else { 40.0 };
        let y = screen.bottom() - bottom.max(if self.wide { 24.0 } else { 0.0 }) - high * t + if self.wide { (1.0 - t) * 10.0 - high * (1.0 - t) } else { 0.0 };
        let r = egui::Area::new(egui::Id::NULL.with("sheet body")).order(egui::Order::Foreground).fade_in(false).constrain(false).fixed_pos(pos2(screen.center().x - w / 2.0, y)).show(ctx, |ui| {
            if self.wide {
                ui.set_opacity(t);
            }
            // (an area offers no more room than it had before: a sheet whose content grew would stay cut off)
            ui.set_max_height(most + 10.0);
            let round = if self.wide { egui::CornerRadius::same(LARGE as u8) } else { egui::CornerRadius { nw: LARGE as u8, ne: LARGE as u8, sw: 0, se: 0 } };
            // (over the phone's own bar as well, so that nothing shines through below it)
            Frame::new().fill(BG2()).corner_radius(round).inner_margin(Margin { left: 16, right: 16, top: 4, bottom: 16 }).show(ui, |ui| {
                ui.set_width(w - 32.0);
                let (g, grip) = ui.allocate_exact_size(vec2(w - 32.0, 20.0), Sense::click_and_drag());
                ui.painter().rect_filled(Rect::from_center_size(g.center() - vec2(0.0, 2.0), vec2(40.0, 4.0)), HAIR, LINE());
                if grip.clicked() || (grip.dragged() && grip.interact_pointer_pos().is_some_and(|p| p.y > g.bottom() + 50.0)) {
                    self.sheet_off = true;
                }
                let out = crate::flick::list(ui, "sheet", ScrollArea::vertical().id_salt("sheet").max_height(most - 40.0), |ui| {
                    ui.set_width(w - 32.0);
                    ui.spacing_mut().item_spacing.y = TIGHT;
                    self.sheet_body(ui, &sh);
                });
                // (the grip, the margins and the gap below the grip)
                out.content_size.y + 20.0 + 20.0 + ui.spacing().item_spacing.y
            }).inner
        });
        let h = r.inner.min(most);
        if (h - high).abs() > 0.5 {
            ctx.data_mut(|d| d.insert_temp(hid, h));
            ctx.request_repaint();
        }
    }
    fn sheet_body(&mut self, ui: &mut Ui, sh: &Sheet) {
        match sh {
            Sheet::Model(role) => self.model_sheet(ui, role.as_ref()),
            Sheet::Free => self.free_sheet(ui),
            Sheet::Plus => self.plus_sheet(ui),
            Sheet::Where => self.where_sheet(ui),
            Sheet::Chat(sid, title) => self.chat_sheet(ui, sid, title),
            Sheet::Subagents(sid) => self.subagents_sheet(ui, sid),
            Sheet::Pause(pid) => self.pause_sheet(ui, pid),
            Sheet::Role(pid, role) => self.role_sheet(ui, pid, role),
            Sheet::Rename(sid) => {
                if self.ask_line(ui, "Rename this chat", "Its new name", "Save", false) {
                    let t = std::mem::take(&mut self.field);
                    let mut was = Value::Null;
                    if let Some(x) = self.tx.as_mut().filter(|x| x.sid == *sid) {
                        was = json!(std::mem::replace(&mut x.title, t.clone()));
                    }
                    let key = format!("rename@{}", sid);
                    self.typed.insert(key.clone(), (sh.clone(), t.clone(), was));
                    self.act(&key, "chat_rename", json!({"sid": sid, "title": t}));
                    self.lists();
                }
            }
            Sheet::NewProject => {
                // (what it is made with stands before the button, so that nobody presses it without having seen the choice)
                if self.ask_line_with(ui, "New project", "What is it called?", "Create", false, Self::project_choice) {
                    let t = std::mem::take(&mut self.field);
                    self.typed.insert("project".into(), (sh.clone(), t.clone(), Value::Null));
                    self.new_from = Some(self.screen.clone());
                    let mut v = json!({"name": t});
                    if let Some(p) = self.leads() {
                        (v["model"], v["thinking"]) = (json!({"provider": p.model.provider, "id": p.model.id}), json!(p.thinking));
                    }
                    if let (Some(n), true) = (self.team_aim, self.can("autoteam")) {
                        v["aim"] = json!(AIMS[n.min(2)].0);
                    }
                    self.act("project", "project_new", v);
                }
                if let Some(p) = self.leads() {
                    muted(ui, format!("{} is its architect. You can change that later.", p.model.label), 14.0);
                }
                muted(ui, format!("A new empty folder of that name is made on {}, and everything in the project stays in it.", self.pc_name()), 14.0);
            }
            Sheet::Note(pid, id, title) => {
                if self.ask_line(ui, title, "Your note", "Save the note", true) {
                    let t = std::mem::take(&mut self.field);
                    let key = format!("note@{}|{}", pid, id);
                    self.typed.insert(key.clone(), (sh.clone(), t.clone(), Value::Null));
                    self.act(&key, "board_note", json!({"pid": pid, "id": id, "text": t}));
                }
            }
            Sheet::Ask(say, op, a, key, yes) => {
                ui.add_space(GAP);
                rich::Text::new(say, sans(17.0), TEXT()).show(ui, say);
                ui.add_space(STEP);
                buttons(ui, |ui| {
                    // (nor once more while the sheet goes: a double tap is one yes)
                    if primary(ui, true, if yes.is_empty() { "Yes, do it" } else { yes }).clicked() && self.now() - self.sheet_at > settings::TWICE && !self.sheet_off {
                        // (the message that waited for this goes now: out of its box, with its files)
                        if op == "chat_new" && let (Some((_, place)), Some(text)) = (key.split_once('@'), a["text"].as_str()) {
                            self.file_ids(key, place, text);
                            if self.drafts.get(place).is_some_and(|d| d.trim() == text.trim()) {
                                self.drafts.remove(place);
                            }
                        }
                        self.act(key, op, a.clone());
                        self.sheet_off = true;
                    }
                    if fit(ui, true, egui::Button::new(egui::RichText::new("No").font(strong(15.5)))).clicked() {
                        self.sheet_off = true;
                    }
                });
            }
            Sheet::Needs => {
                let (cards, escs) = self.waiting_list();
                for c in &cards {
                    self.card_view(ui, c);
                    ui.add_space(GAP);
                }
                for e in &escs {
                    self.escalation_view(ui, e);
                    ui.add_space(GAP);
                }
                self.tries_list(ui);
                self.hidden_line(ui);
                if !self.for_owner() {
                    self.sheet_off = true;
                }
            }
            Sheet::Pick(page, pid, key) => self.pick_sheet(ui, page, pid, key),
            Sheet::Words(page, pid, key) => self.words_sheet(ui, page, pid, key),
            Sheet::Photo(..) => {}
        }
    }
    /// one line (or a few) to write, and one button; true when it was pressed with something in it
    /// who picks the roles of a new project: the architect itself, at the cost chosen here, or the person later on
    fn project_choice(&mut self, ui: &mut Ui) {
        if !self.can("autoteam") {
            return;
        }
        if switch(ui, self.team_aim.is_some(), "The architect sets up the team") {
            self.team_aim = if self.team_aim.is_some() { None } else { Some(1) };
        }
        if let Some(n) = self.team_aim {
            if let Some(k) = segments(ui, n, &AIMS.map(|a| a.1)) {
                self.team_aim = Some(k);
            }
            muted(ui, AIMS[self.team_aim.unwrap_or(1).min(2)].2, 14.0);
        }
        ui.add_space(GAP);
    }
    fn ask_line(&mut self, ui: &mut Ui, title: &str, hint: &str, go: &str, long: bool) -> bool {
        self.ask_line_with(ui, title, hint, go, long, |_, _| ())
    }
    fn ask_line_with(&mut self, ui: &mut Ui, title: &str, hint: &str, go: &str, long: bool, more: impl FnOnce(&mut Self, &mut Ui)) -> bool {
        ui.add_space(TIGHT);
        rich::Text::new(title, display(20.0), TEXT()).show(ui, title);
        ui.add_space(GAP);
        let id = egui::Id::NULL.with("sheet field");
        let r = self.plat.text_field(ui, id, &mut self.field, if long { Kind::Message } else { Kind::Line }, |ui, t| {
            rich::edit(ui, t, sans(17.0), long, |e| if long { e.desired_rows(3) } else { e }.id(id).hint_text(hint).desired_width(f32::INFINITY).margin(Margin::symmetric(16, 13)))
        });
        if !ui.memory(|m| m.focused().is_some()) && !self.sheet_off {
            r.request_focus();
        }
        let ok = !self.field.trim().is_empty();
        let enter = !long && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(GAP);
        more(self, ui);
        let hit = (primary(ui, ok, go).clicked() || enter) && ok;
        if hit {
            self.field = self.field.trim().to_string();
            self.sheet_off = true;
            ui.memory_mut(|m| m.surrender_focus(id));
        }
        hit
    }

    fn model_sheet(&mut self, ui: &mut Ui, role: Option<&(String, String)>) {
        let now = self.picked_for(role);
        let team = role.is_some() || match &self.screen {
            Screen::Session(sid) => self.tx.as_ref().is_some_and(|t| t.sid == *sid && t.project.is_some()),
            _ => self.place().is_some_and(|p| p.starts_with("pid:")),
        };
        if let Some(p) = now.as_ref().filter(|p| p.levels.len() > 1) {
            let names: Vec<String> = p.levels.iter().map(|l| level(l)).collect();
            let on = p.levels.iter().position(|l| *l == p.thinking).unwrap_or(usize::MAX);
            if let Some(i) = segments(ui, on, &names.iter().map(String::as_str).collect::<Vec<_>>()) {
                let mut q = p.clone();
                q.thinking = p.levels[i].clone();
                self.choose(q, role);
            }
            ui.add_space(TIGHT);
        }
        match self.catalog.clone() {
            None => self.loading(ui, "catalog"),
            Some(c) => {
                // (one that makes pictures answers in chats of its own, not in a project)
                let l: Vec<Value> = c["list"].as_array().into_iter().flatten().filter(|m| !team || m["draws"] != json!(true)).cloned().collect();
                let left = &c["choose"];
                let on = now.as_ref().is_some_and(|p| p.model.provider == s(left, "provider"));
                if left.is_object() && role.is_none() && one_of(ui, on, true, s(left, "label"), s(left, "say")) {
                    let q = self.as_pick(left, now.as_ref());
                    self.choose(q, None);
                    self.sheet_off = true;
                }
                let mine = |m: &Value| now.as_ref().is_some_and(|p| p.model.id == s(m, "id") && p.model.provider == s(m, "provider"));
                let press = match menu(ui, &l, &self.maker, mine) {
                    Some(Press::Open(g)) => {
                        self.maker = g;
                        None
                    }
                    Some(Press::Star(m, on)) => {
                        self.favorite(&m, on);
                        None
                    }
                    Some(Press::Take(m)) => Some(m),
                    None => None,
                };
                if let Some(m) = press {
                    if m["ready"] != json!(false) {
                        let q = self.as_pick(&m, now.as_ref());
                        self.choose(q, role);
                        // (one more look at the effort, then it goes by itself: a press beside it closes it too)
                        if self.picked_for(role).is_none_or(|p| p.levels.len() < 2) {
                            self.sheet_off = true;
                        }
                    } else {
                        self.toast(format!("{}: {}", s(&m, "label"), s(&m, "note")), false);
                    }
                }
            }
        }
        // (a Vabrik from before has these two only)
        if let (Some(p), None, false) = (now, role, self.can("free")) {
            ui.add_space(GAP);
            heading(ui, "While it works");
            let on = p.free == "edits";
            if switch(ui, on, "Edit files without asking") {
                self.choose(Pick { free: if on { "manual" } else { "edits" }.into(), ..p }, None);
            }
        }
    }
    /// the star beside a model: at once here, and on the PC for every device
    fn favorite(&mut self, m: &Value, on: bool) {
        if let Some(x) = self.catalog.as_mut().and_then(|c| c["list"].as_array_mut()).into_iter().flatten().find(|x| x["provider"] == m["provider"] && x["id"] == m["id"]) {
            x["fav"] = json!(on);
        }
        self.net.call("favorite", "favorite", json!({"provider": m["provider"], "id": m["id"], "on": on}));
    }
    /// any model that is ready may do pieces of the work for the one of this chat, or none
    fn subagents_sheet(&mut self, ui: &mut Ui, sid: &str) {
        heading(ui, "Subagents");
        ui.add(egui::Label::new(egui::RichText::new("Subagents: this chat's model can give them parts of its work. They report back to it.").font(sans(15.0)).color(MUTED())).wrap());
        ui.add_space(TIGHT);
        let now = self.row_of(sid).and_then(|x| x["subagents"].as_str().map(String::from));
        let Some(c) = self.catalog.clone() else { return self.loading(ui, "catalog") };
        let mut put = None;
        if one_of(ui, now.is_none(), true, "None", "") {
            put = Some(Value::Null);
        }
        let l: Vec<Value> = c["list"].as_array().into_iter().flatten().filter(|m| m["ready"] != json!(false) && m["draws"] != json!(true)).cloned().collect();
        match menu(ui, &l, &self.maker, |m| now.as_deref().map(short_model) == Some(short_model(s(m, "label")))) {
            Some(Press::Open(g)) => self.maker = g,
            Some(Press::Star(m, on)) => self.favorite(&m, on),
            Some(Press::Take(m)) => put = Some(json!({"provider": m["provider"], "id": m["id"]})),
            None => {}
        }
        if let Some(m) = put {
            self.act("gone@", "chat_set", json!({"sid": sid, "subagents": m}));
            self.sheet_off = true;
        }
    }
    /// how much what is typed on this page may do without asking: its own, else what holds for every chat
    fn free_now(&self) -> &'static (&'static str, &'static str, &'static str) {
        let own = self.pick().map(|p| p.free).filter(|f| !f.is_empty());
        // (a new chat in a project begins with what its owner chose for that project)
        let theirs = || {
            let p = self.place()?;
            let w = s(&self.project(p.strip_prefix("pid:")?)?, "begins").to_string();
            (!w.is_empty() && (w == "auto+" || !self.free_plain())).then_some(w)
        };
        let f = own.or_else(theirs).unwrap_or_else(|| self.catalog.as_ref().map(crate::talk::free_word).unwrap_or_default());
        FREE.iter().chain([&ITSELF]).find(|x| x.0 == f).unwrap_or(&FREE[0])
    }
    pub(super) fn free_plain(&self) -> bool {
        if let Screen::Session(_) = self.screen { self.tx.as_ref().is_some_and(|t| t.nocode) } else { self.catalog.as_ref().is_some_and(|c| c["nocode"] == json!(true)) }
    }
    fn free_sheet(&mut self, ui: &mut Ui) {
        let now = self.free_now().0;
        let (no, no_plus) = if let Screen::Session(_) = self.screen { self.tx.as_ref().map(|t| (t.no_auto.clone(), t.no_plus.clone())).unwrap_or_default() } else { (None, None) };
        heading(ui, "Permissions");
        let at = ui.input(|i| i.time);
        // (a Vabrik from before has no Auto+)
        let plain = self.free_plain();
        for (f, name, say) in plain.then_some(&ITSELF).into_iter().chain(FREE.iter().filter(|x| if x.0 == "auto+" { self.can("free+") } else { !plain })).collect::<Vec<_>>() {
            let off = match *f {
                "auto" | "itself" => no.as_deref(),
                "auto+" => no_plus.as_deref(),
                _ => None,
            };
            // (what never asks is tapped twice)
            let twice = *f == "auto+" && *f != now;
            let armed = twice && self.set_sure.as_ref().is_some_and(|(k, t)| k == "auto+" && at - t < 8.0);
            if one_of(ui, *f == now, off.is_none(), if armed { "Tap again for Auto+" } else { name }, off.unwrap_or(say)) {
                if twice && !armed {
                    self.set_sure = Some(("auto+".into(), at));
                    continue;
                }
                // (a double tap is one tap: it only asks)
                if twice && self.set_sure.as_ref().is_some_and(|(_, t)| at - t < settings::TWICE) {
                    continue;
                }
                self.set_sure = None;
                if let Some(p) = self.pick() {
                    self.choose(Pick { free: f.to_string(), ..p }, None);
                }
                self.sheet_off = true;
            }
        }
    }
    fn pause_sheet(&mut self, ui: &mut Ui, pid: &str) {
        heading(ui, "Pause this project");
        for (how, name, say) in PAUSE {
            if one_of(ui, false, true, name, say) {
                self.act("pause", "pause", json!({"pid": pid, "how": how}));
                self.sheet_off = true;
            }
        }
        muted(ui, "It carries on when you tap Resume. To give it a time, write /pause until 11:30 in a chat of the project.", 14.0);
    }
    fn plus_sheet(&mut self, ui: &mut Ui) {
        let place = self.place().unwrap_or_default();
        let chat = matches!(self.screen, Screen::Session(_));
        let (plan, web) = (!chat && self.can("plan"), self.screen == Screen::Home && self.can("research"));
        let l = [(Ic::Camera, "Camera", Origin::Camera), (Ic::Photo, "Photos", Origin::Photos), (Ic::File, "Files", Origin::Files)];
        let l = if self.plat.has_camera() { &l[..] } else { &l[1..] };
        let w = (ui.available_width() - 10.0 * (l.len() - 1) as f32) / l.len() as f32;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = STEP;
            for (ic, t, from) in l.iter().copied() {
                let (r, resp) = ui.allocate_exact_size(vec2(w, 92.0), Sense::click());
                ui.painter().rect_filled(r, BOX, if resp.is_pointer_button_down_on() { LINE() } else { BG3() });
                icon(ui.painter(), ic, r.center() - vec2(0.0, 13.0), 27.0, TEXT());
                ui.painter().text(r.center() + vec2(0.0, 21.0), egui::Align2::CENTER_CENTER, t, strong(15.0), TEXT());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
                self.spots.borrow_mut().insert(t.into(), r);
                if resp.clicked() {
                    self.sheet_off = true;
                    self.attach(&place, from);
                }
            }
        });
        ui.add_space(GAP);
        let mut line = |ic: Ic, t: &str, m: Mode| {
            if big_row(ui, ic, t).clicked() {
                self.sheet_off = true;
                // (said now, and not when the question is written)
                if m == Mode::Web && self.files.of(&place).next().is_some() {
                    return self.toast(NO_FILES, false);
                }
                self.set_mode(m);
                self.focus = true;
            }
        };
        if plan {
            line(Ic::Plan, "Plan it first", Mode::Plan);
        }
        if web {
            line(Ic::Globe, "Look it up on the web", Mode::Web);
        }
    }
    fn where_sheet(&mut self, ui: &mut Ui) {
        let all = self.projects.as_ref().and_then(|p| p["list"].as_array().cloned()).unwrap_or_default();
        let mut hit: Option<Option<String>> = None;
        if self.mode != Mode::Plan && self.can("chats") && choice(ui, Ic::Chat, "Just a chat", self.at.is_none()).clicked() {
            hit = Some(None);
        }
        for p in &all {
            if choice(ui, Ic::Folder, s(p, "name"), self.at.as_deref() == Some(s(p, "id"))).clicked() {
                hit = Some(Some(s(p, "id").to_string()));
            }
        }
        if self.can("chats") && choice(ui, Ic::Plus, "New project", false).clicked() {
            self.field.clear();
            self.open_sheet(Sheet::NewProject);
            return;
        }
        if let Some(w) = hit {
            self.set_where(w);
            self.sheet_off = true;
            self.focus = true;
        }
    }
    fn chat_sheet(&mut self, ui: &mut Ui, sid: &str, title: &str) {
        ui.add_space(HAIR);
        let name = home::capital(title);
        rich::Text::new(&name, strong(17.0), TEXT()).show(ui, &name);
        ui.add_space(GAP);
        let row_of = self.row_of(sid).unwrap_or(json!({}));
        let pid = row_of["project"].as_str().map(String::from).or_else(|| self.tx.as_ref().filter(|t| t.sid == sid).and_then(|t| t.project.clone()));
        // what its project has, one press away (on the project's own page it stands there already)
        if let Some(pid) = pid.filter(|_| !matches!(self.screen, Screen::Project(_))) {
            let info = self.project(&pid).unwrap_or(json!({}));
            let new = |k: &str| info[k].as_u64().unwrap_or(0);
            let mut l = vec![(Ic::Folder, "Project", 0, Screen::Project(pid.clone()))];
            if self.can("pages") {
                l.push((Ic::Page, "Weaves", new("newPages"), Screen::Pages(pid.clone())));
            }
            if self.can("work") {
                l.push((Ic::Changes, "Changes", new("work"), Screen::Changes(pid.clone())));
            }
            l.push((Ic::Board, "Board", 0, Screen::Board(pid.clone())));
            if self.can("team") {
                l.push((Ic::Team, "Team", 0, Screen::Team(pid)));
            }
            let w = (ui.available_width() - GAP * (l.len() - 1) as f32) / l.len() as f32;
            let to = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                l.into_iter().filter_map(|(ic, t, new, to)| tile(ui, ic, t, new, w.min(120.0)).clicked().then_some(to)).last()
            }).inner;
            if let Some(to) = to {
                return self.go(to);
            }
            ui.add_space(TIGHT);
        }
        if !self.can("chats") {
            return;
        }
        if self.can("ask") {
            let r = choice(ui, Ic::Room, "Context", false);
            if let Some(f) = self.tx.as_ref().filter(|t| t.sid == sid).and_then(Talk::full) {
                ui.painter().text(pos2(r.rect.right() - TIGHT, r.rect.center().y), egui::Align2::RIGHT_CENTER, format!("{:.0}%", f * 100.0), sans(15.0), MUTED());
            }
            if r.clicked() {
                self.sheet_off = true;
                return self.go(Screen::Set(format!("room:{}", sid), String::new()));
            }
        }
        if self.can("subagents") && row_of["research"] != json!(true) {
            let who = row_of["subagents"].as_str().map_or("Subagents".to_string(), |n| format!("Subagents: {}", short_model(n)));
            if choice(ui, Ic::Chat, &who, false).clicked() {
                return self.open_sheet(Sheet::Subagents(sid.into()));
            }
        }
        if choice(ui, Ic::Pencil, "Rename", false).clicked() {
            self.field = title.to_string();
            return self.open_sheet(Sheet::Rename(sid.into()));
        }
        let away = row_of["archived"] == json!(true);
        let pin = row_of["pinned"] == json!(true);
        if self.can("settings") && !away && choice(ui, Ic::Pin, if pin { "Unpin" } else { "Pin" }, false).clicked() {
            self.act("gone@", "chat_pin", json!({"sid": sid, "on": !pin}));
            self.sheet_off = true;
        }
        if choice(ui, Ic::Archive, if away { "Unarchive" } else { "Archive" }, false).clicked() {
            self.act(&format!("gone@{}", if away { "" } else { sid }), "chat_archive", json!({"sid": sid, "on": !away}));
            self.sheet_off = true;
        }
        if choice(ui, Ic::Trash, "Delete", false).clicked() {
            self.open_sheet(Sheet::Ask(format!("Delete \"{}\"? It cannot be brought back.", title), "chat_delete".into(), json!({"sid": sid}), format!("gone@{}", sid), String::new()));
        }
    }
    /// a picture large, with those that belong to it: a finger to the side goes from one to the next
    pub(super) fn photo_open(&mut self, of: String, id: String, row: Vec<String>) {
        self.pics.lost(&of, &id);
        self.open_sheet(Sheet::Photo(of, id));
        self.near.with = row;
    }
    /// ... those of the open chat
    pub(super) fn photo_in_chat(&mut self, of: String, id: String) {
        let row = self.tx.as_ref().filter(|t| of.split_once(':').is_some_and(|x| x.1 == t.sid)).map(|t| t.beside(&of, &id)).unwrap_or_default();
        self.photo_open(of, id, row);
    }
    /// a picture as large as the screen: two fingers make it larger and move it, two taps go to a part of it and back, and one tap goes
    /// back to the whole picture, or away from it (zoom.rs)
    fn photo(&mut self, ctx: &egui::Context, screen: Rect, t: f32, of: &str, id: &str) {
        let here = |p: Option<&pics::Pic>| if let Some(pics::Pic::Here(x)) = p { Some((x.id(), x.resolution_vec2())) } else { None };
        let small = here(self.pic(of, id, pics::SMALL));
        let (large, why) = match self.pic(of, id, pics::LARGE) {
            Some(pics::Pic::None(e)) => (None, Some(e.clone())),
            p => (here(p), None),
        };
        // what can be saved is the file itself, not the picture the PC made of it
        let (made, sid) = (of.starts_with("made:"), of.split_once(':').map_or("", |x| x.1));
        let talk = self.tx.as_ref().filter(|t| t.sid == sid && self.saves.known);
        let file = talk.and_then(|t| if made { t.made_file(id) } else { t.file(id) }).map(|f| (sid, f));
        let row = file.is_some();
        // (as many points as it has in this room)
        let room = screen.shrink2(vec2(8.0, if row { 112.0 } else { 60.0 }));
        let whole = |px: Vec2| px * (room.width() / px.x).min(room.height() / px.y);
        // the ones beside it: asked for once this one is here, so that they are there when a finger pulls them in
        let at = self.near.with.iter().position(|x| x == id);
        let near = |d: isize| at.and_then(|n| n.checked_add_signed(d)).and_then(|n| self.near.with.get(n)).cloned();
        let sides = [near(-1), near(1)];
        let mut beside = [None, None];
        for (n, s) in sides.iter().enumerate() {
            if let Some(s) = s.as_deref().filter(|_| large.is_some() || why.is_some()) {
                beside[n] = here(self.pic(of, s, pics::LARGE)).or(here(self.pic(of, s, pics::SMALL)));
            }
        }
        // looked at more closely than the large one has dots: the PC has more of them, when it had to make that one smaller
        let (mut tex, mut going) = (large.or(small), large.is_none() && why.is_none() && self.can("pics"));
        if let Some((_, px)) = large.filter(|(_, px)| px.max_elem() >= pics::LARGE as f32 && self.can("sharp")) {
            if self.near.zoom.k * whole(px).x * ctx.pixels_per_point() > px.x * 1.1 {
                let p = self.pic(of, id, pics::SHARP);
                going |= !matches!(p, Some(pics::Pic::Here(_) | pics::Pic::None(_)));
                tex = here(p).or(tex);
            }
        }
        let mut turn = None;
        egui::Area::new(egui::Id::NULL.with("photo")).order(egui::Order::Foreground).fade_in(false).fixed_pos(screen.min).show(ctx, |ui| {
            let r = ui.allocate_rect(screen, Sense::click_and_drag());
            ui.set_opacity(t);
            let step = screen.width() + 16.0;
            let aside = self.near.aside(ui, &r, step, (sides[0].is_none(), sides[1].is_none()));
            let off = vec2(self.near.row.off, 0.0);
            for n in (0..2).filter(|n| sides[*n].is_some() && if *n == 0 { off.x > 0.0 } else { off.x < 0.0 }) {
                let c = screen.center() + off + vec2(if n == 0 { -step } else { step }, 0.0);
                match beside[n] {
                    Some((tex, px)) => egui::Image::new((tex, whole(px))).corner_radius(SMALL).paint_at(ui, Rect::from_center_size(c, whole(px))),
                    None => icon(ui.painter(), Ic::Photo, c, 34.0, MUTED()),
                }
            }
            if let Some(n) = at.filter(|_| self.near.with.len() > 1 && !self.near.zoom.on()) {
                let top = self.plat.insets().0 / ctx.pixels_per_point();
                ui.painter().text(pos2(screen.center().x, screen.top() + top + 24.0), egui::Align2::CENTER_CENTER, format!("{} of {}", n + 1, self.near.with.len()), strong(14.0), MUTED());
            }
            turn = aside.and_then(|d| sides[usize::from(d > 0)].clone());
            if let Some((tex, px)) = tex {
                let whole = whole(px);
                let free = Rect::from_min_max(screen.min, screen.max - vec2(0.0, if row { 100.0 } else { 0.0 }));
                self.sheet_off |= self.near.fingers(ui, &r, whole, free, (3.0 * px.x / (whole.x * ctx.pixels_per_point())).max(5.0));
                let z = self.near.zoom;
                let b = Rect::from_center_size(screen.center() + z.mid + off, whole * z.k * (0.94 + 0.06 * t));
                let mut on = ui.new_child(egui::UiBuilder::new().max_rect(screen));
                // (the row below keeps its own ground)
                on.set_clip_rect(if z.k > 1.0 { free } else { screen });
                egui::Image::new((tex, b.size())).corner_radius(SMALL * (2.0 - z.k).clamp(0.0, 1.0)).paint_at(&on, b);
            } else if r.clicked() {
                self.sheet_off = true;
            }
            let below = pos2(screen.center().x, screen.bottom() - if row { 100.0 } else { 40.0 });
            match why {
                Some(e) => _ = ui.painter().text(below, egui::Align2::CENTER_CENTER, e, sans(14.0), MUTED()),
                // (the sharp one is on its way)
                None if going => {
                    ui.painter().circle_filled(below, 4.0, alpha(ACCENT(), chat::breath(ui)));
                }
                None => {}
            }
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close the picture"));
            if let Some((sid, f)) = &file {
                self.photo_row(ui, pos2(screen.center().x, screen.bottom() - 58.0), sid, made, f);
            }
        });
        // the next one is there: it is the open picture now, seen as a whole
        if let Some(id) = turn {
            self.sheet = Some(Sheet::Photo(of.into(), id));
            self.near = Near { with: std::mem::take(&mut self.near.with), row: self.near.row, ..Default::default() };
            ctx.request_repaint();
        }
    }
}
/// a second tap within this time belongs to the first (egui's own rule)
const TWICE: f64 = 0.3;
/// the open picture: how close it is looked at, and what the fingers did
#[derive(Default)]
pub(super) struct Near {
    pub zoom: crate::zoom::Zoom,
    /// the pictures that belong together with it, in their order (nothing: it is alone), and how far they are pulled aside
    pub with: Vec<String>,
    pub row: crate::zoom::Row,
    /// a tap that may be the first of two
    tap: Option<f64>,
    /// two fingers were on it since the last press: when the first of them leaves, that is no tap
    two: bool,
}
impl Near {
    /// one finger to the side, while the whole picture is shown. Some: the one before (-1) or the next (1) has come in.
    /// `ends`: there is none before it, none after it
    fn aside(&mut self, ui: &Ui, r: &egui::Response, step: f32, ends: (bool, bool)) -> Option<i32> {
        if self.with.len() < 2 {
            return None;
        }
        let (dt, two, speed) = ui.input(|i| (i.stable_dt, i.multi_touch().is_some(), i.pointer.velocity().x));
        if two || self.two || self.zoom.on() {
            self.row = Default::default();
            return None;
        }
        let mut out = None;
        if r.dragged() {
            out = Some(self.row.pull(r.drag_delta().x, step, ends)).filter(|n| *n != 0);
        } else if r.drag_stopped() {
            self.row.leave(speed, step, ends);
        }
        if self.row.on() {
            ui.ctx().request_repaint();
            out = out.or(self.row.tick(dt, step, STILL.load(std::sync::atomic::Ordering::Relaxed)));
        }
        out
    }
    /// true: it is to be closed. `whole`: the size of the whole picture; `free`: where it can be seen
    fn fingers(&mut self, ui: &Ui, r: &egui::Response, whole: Vec2, free: Rect, most: f32) -> bool {
        let from = r.rect.center();
        let (now, dt, two, pressed) = ui.input(|i| (i.time, i.stable_dt, i.multi_touch(), i.pointer.any_pressed()));
        if let Some(m) = two {
            self.zoom.by(m.zoom_delta, m.center_pos - from, most);
            self.zoom.moved(m.translation_delta);
            (self.two, self.tap) = (true, None);
        } else {
            self.two &= !pressed;
            if r.dragged() && (self.zoom.on() || self.with.len() < 2) {
                self.zoom.moved(r.drag_delta());
            }
        }
        if r.clicked() && !self.two {
            match self.tap.take() {
                Some(t) if now - t < TWICE => self.zoom.go(if self.zoom.on() { 1.0 } else { 2.5 }, r.interact_pointer_pos().unwrap_or(from) - from),
                _ => self.tap = Some(now),
            }
        }
        let mut shut = false;
        if let Some(t) = self.tap {
            if now - t >= TWICE {
                self.tap = None;
                if self.zoom.on() { self.zoom.go(1.0, Vec2::ZERO) } else { shut = true }
            }
            ui.ctx().request_repaint();
        }
        if self.zoom.tick(dt, most, whole, free.translate(-from.to_vec2())) {
            ui.ctx().request_repaint();
        }
        shut
    }
}

/// a round button; while it cannot be pressed it is only a shape
pub fn round(ui: &mut Ui, ic: Ic, d: f32, fill: Color32, col: Color32, on: bool, name: &str) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(d, d), if on { Sense::click() } else { Sense::hover() });
    let a = ui.ctx().animate_bool_with_time(egui::Id::NULL.with(("round", name)), on, 0.12);
    let press = if resp.is_pointer_button_down_on() { 0.94 } else { 1.0 };
    let f = over(BG3(), fill, a);
    ui.painter().circle_filled(r.center(), d / 2.0 * press, if resp.hovered() && on { over(f, MUTED(), 0.12) } else { f });
    icon(ui.painter(), ic, r.center(), 21.0, over(IDLE_DOT(), col, a));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, on, name));
    resp
}
/// a quiet word with an icon before and a small one behind it
fn word(ui: &mut Ui, ic: Ic, t: &str, end: Ic) -> egui::Response {
    let p = ui.painter().clone();
    let l = rich::line(&p, t, strong(14.0), MUTED(), ui.available_width() - 70.0);
    let (r, resp) = ui.allocate_exact_size(vec2(l.size().x + 68.0, 34.0), Sense::click());
    let on = resp.is_pointer_button_down_on() || resp.hovered();
    if on {
        p.rect_filled(r, half(r), BG2());
    }
    icon(&p, ic, pos2(r.left() + 24.0, r.center().y), 16.0, MUTED());
    l.paint(&p, pos2(r.left() + 40.0, r.center().y - l.size().y / 2.0));
    icon(&p, end, pos2(r.right() - 14.0, r.center().y + 0.5), 13.0, MUTED());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
    resp
}
/// one of a few places side by side: its icon above its name, and a dot when something new is there
pub(super) fn tile(ui: &mut Ui, ic: Ic, t: &str, new: u64, w: f32) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 64.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(r, BOX, if resp.is_pointer_button_down_on() { LINE() } else if resp.hovered() { over(BG3(), TEXT(), 0.05) } else { BG3() });
    let c = pos2(r.center().x, r.top() + 24.0);
    icon(p, ic, c, 22.0, if new > 0 { ACCENT() } else { TEXT() });
    // (how many are new)
    if new > 0 {
        let g = galley(p, &new.to_string(), strong(11.5), BG(), 40.0);
        let b = Rect::from_center_size(c + vec2(17.0, -9.0), vec2((g.size().x + 9.0).max(17.0), 17.0));
        p.rect_filled(b, half(b), ACCENT());
        p.galley(b.center() - g.size() / 2.0, g, BG());
    }
    // (a long word is written smaller on a narrow phone)
    let g = [13.0, 12.0, 11.0].map(|z| p.layout_no_wrap(t.to_string(), sans(z), TEXT())).into_iter().reduce(|a, b| if a.size().x <= w - 6.0 { a } else { b }).unwrap();
    p.galley(pos2(r.center().x, r.bottom() - 15.0) - g.size() / 2.0, g, TEXT());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if new > 0 { format!("{}, {} new", t, new) } else { t.to_string() }));
    resp
}
/// a line of a sheet: an icon, a word, and a tick if it is the one
pub fn choice(ui: &mut Ui, ic: Ic, t: &str, on: bool) -> egui::Response {
    let (r, resp) = row(ui, 50.0, BG2());
    let p = ui.painter();
    icon(p, ic, pos2(r.left() + 12.0, r.center().y), 21.0, if on { ACCENT() } else { MUTED() });
    let l = rich::line(p, t, sans(16.5), TEXT(), r.width() - 74.0);
    l.paint(p, pos2(r.left() + 36.0, r.center().y - l.size().y / 2.0));
    if on {
        icon(p, Ic::Check, pos2(r.right() - 12.0, r.center().y), 21.0, ACCENT());
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, t));
    resp
}
fn big_row(ui: &mut Ui, ic: Ic, t: &str) -> egui::Response {
    let (r, resp) = row(ui, 52.0, BG2());
    let p = ui.painter();
    icon(p, ic, pos2(r.left() + 14.0, r.center().y), 23.0, TEXT());
    p.text(pos2(r.left() + 42.0, r.center().y), egui::Align2::LEFT_CENTER, t, strong(16.0), TEXT());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, t));
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the words above the message box are buttons, and the box behind them takes no press of theirs
    #[test]
    fn the_words_above_the_box_can_be_pressed() {
        let dir = std::env::temp_dir().join(format!("od-phone-words-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let ctx = egui::Context::default();
        let _turn = crate::theme::turn();
        crate::theme::setup(&ctx, true);
        let mut app = PhoneApp::new(ctx.clone(), crate::platform::Platform::desktop(dir.clone()), None);
        (app.screen, app.mode, app.at) = (Screen::Home, Mode::Plan, Some("p1".into()));
        let frame = |app: &mut PhoneApp, events: Vec<egui::Event>| {
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(412.0, 200.0))), events, ..Default::default() };
            let _ = ctx.run_ui(raw, |ui| app.composer(ui));
        };
        let press = |app: &mut PhoneApp, at: egui::Pos2| {
            let e = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            for l in [vec![], vec![egui::Event::PointerMoved(at)], vec![e(true)], vec![e(false)], vec![]] {
                frame(app, l);
            }
        };
        press(&mut app, pos2(5.0, 199.0));
        let place = app.spots.borrow()["where"];
        press(&mut app, place.center());
        assert!(matches!(app.sheet, Some(Sheet::Where)), "where a new chat goes can be chosen");
        app.sheet = None;
        press(&mut app, pos2(place.right() + 40.0, place.center().y));
        assert!(app.mode == Mode::Say, "\"Plan it first\" goes away again");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// the favorites on top, an arrow for each maker, and behind it every model from new to old with its star
    #[test]
    fn every_model_of_a_maker_is_behind_its_arrow() {
        let ctx = egui::Context::default();
        let _turn = crate::theme::turn();
        crate::theme::setup(&ctx, true);
        let m = |id: &str, nth: u64, fav: bool| json!({"provider": "claude", "id": id, "label": id, "group": "Claude", "ready": true, "nth": nth, "fav": fav});
        let l = [m("Old one", 2, false), m("My usual", 1, true), m("Newest", 0, false), json!({"provider": "local", "id": "q", "label": "House model", "group": "On this PC", "ready": true})];
        // one picture, with what was pressed in it, and the words from the top down
        let draw = |maker: &str, at: Option<egui::Pos2>| {
            let mut got = None;
            let mut words: Vec<(f32, String)> = vec![];
            let e = |p, pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            for ev in at.map(|p| vec![vec![], vec![egui::Event::PointerMoved(p)], vec![e(p, true)], vec![e(p, false)]]).unwrap_or(vec![vec![], vec![]]) {
                let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 700.0))), events: ev, ..Default::default() };
                let out = ctx.run_ui(raw, |ui| got = menu(ui, &l, maker, |m| s(m, "id") == "Old one").or(got.take()));
                words = out.shapes.iter().filter_map(|x| if let egui::Shape::Text(t) = &x.shape { Some((t.pos.y, t.galley.job.text.clone())) } else { None }).collect();
            }
            words.sort_by(|a, b| a.0.total_cmp(&b.0));
            (got, words)
        };
        let at = |w: &[(f32, String)], n: &str| w.iter().find(|x| x.1 == n).map(|x| x.0);
        let (_, first) = draw("", None);
        let order: Vec<Option<f32>> = ["Favorites", "My usual", "Claude", "House model"].map(|n| first.iter().rev().find(|x| x.1 == n).map(|x| x.0)).to_vec();
        assert!(order.iter().all(Option::is_some) && order.windows(2).all(|w| w[0] < w[1]), "{:?}", first);
        assert!(at(&first, "Newest").is_none() && at(&first, "Old one").is_some(), "the one that is chosen stands there too: {:?}", first);
        let (open, _) = draw("", order[2].map(|y| pos2(60.0, y + 8.0)));
        assert!(matches!(open, Some(Press::Open(g)) if g == "Claude"));
        let (_, all) = draw("Claude", None);
        let y = ["Newest", "My usual", "Old one"].map(|n| at(&all, n).unwrap_or(-1.0));
        assert!(y[0] > 0.0 && y[0] < y[1] && y[1] < y[2], "{:?}", all);
        let (star, _) = draw("Claude", Some(pos2(384.0, y[0] + 8.0)));
        assert!(matches!(star, Some(Press::Star(m, true)) if s(&m, "id") == "Newest"));
        let (take, _) = draw("Claude", Some(pos2(60.0, y[0] + 8.0)));
        assert!(matches!(take, Some(Press::Take(m)) if s(&m, "id") == "Newest"));
    }
    #[test]
    fn models_stand_under_their_headings() {
        let c = json!({"list": [{"id": "a", "group": "Claude"}, {"id": "b", "group": "Claude"}, {"id": "q", "group": "On this PC"}]});
        let g = groups(&c);
        assert_eq!(g.iter().map(|(n, l)| (n.as_str(), l.len())).collect::<Vec<_>>(), [("Claude", 2), ("On this PC", 1)]);
    }
}
