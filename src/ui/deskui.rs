// What belongs to the whole desk and not to one project: the "For you" page (every card and question that waits for the
// owner, answered in place) and the Ctrl+K box (go to any chat, project, page or action by typing a few letters of it).
use super::convo::{self, Approval};
use super::homeui::{Go, GROUPS};
use super::projui::Tab;
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, Align, Align2, Color32, Key, Layout, Modifiers, RichText, Sense, TextEdit};
use serde_json::{json, Value};

/// an approval card that waits, wherever it came from
#[derive(Clone)]
pub struct Card {
    pub sid: String,
    pub a: Approval,
}

#[derive(Default)]
pub struct DeskUi {
    /// the "For you" page is open
    pub inbox: bool,
    /// every open card, oldest first (from the events: the conversation it belongs to need not be loaded)
    pub cards: Vec<Card>,
    pub pal: Option<Pal>,
}

#[derive(Default)]
pub struct Pal {
    pub q: String,
    pub at: usize,
    seen: bool,
    moved: bool,
}

#[derive(Clone)]
enum Do {
    Open(String),
    Page(String, Tab),
    Inbox,
    Pcs,
    Updates,
    Research,
    Bring,
    Max,
    Tour,
    Service,
    Setup,
    Look,
    /// Settings, and one of its lines
    Settings,
    Option(&'static crate::options::Opt),
    NewSession,
    NewProject,
    Clone,
    Free(crate::freedom::Freedom),
    Guard,
    StartModel(String),
    StopModel,
    Archived,
    Search(String),
}

struct Line {
    icon: char,
    col: Color32,
    name: String,
    where_: String,
    go: Do,
}

/// how well `q` fits `name`: whole words first, then the start of words, then letters in order; None = not at all
pub fn fit(q: &str, name: &str) -> Option<i32> {
    let (q, n) = (q.trim().to_lowercase(), name.to_lowercase());
    if q.is_empty() {
        return Some(0);
    }
    if n.starts_with(&q) {
        return Some(1000 - n.len() as i32);
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    if words.iter().all(|w| n.contains(w)) {
        let starts = words.iter().filter(|w| n.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(**w))).count() as i32;
        return Some(500 + 100 * starts - n.len() as i32);
    }
    let mut it = n.chars();
    let (mut gaps, mut run) = (0, 0);
    for c in q.chars().filter(|c| !c.is_whitespace()) {
        loop {
            match it.next() {
                Some(x) if x == c => break,
                Some(_) => run += 1,
                None => return None,
            }
        }
        gaps += run.min(9);
        run = 0;
    }
    // letters spread over the whole name are a coincidence, not a match
    (q.len() > 1 && gaps <= 2 * q.len() as i32).then(|| 200 - 8 * gaps - n.len() as i32)
}

impl App {
    // ------------------------------------------------------------------ cards
    pub(super) fn desk_event(&mut self, ev: &Value) {
        match str_of(ev, "t") {
            "approval" => {
                let c = Card { sid: str_of(ev, "sid").into(), a: Approval::from_event(ev) };
                if !self.desk.cards.iter().any(|x| x.a.req_id == c.a.req_id) {
                    self.desk.cards.push(c);
                }
            }
            "approval_done" => {
                let req = str_of(ev, "reqId");
                self.desk.cards.retain(|c| c.a.req_id != req);
            }
            // a session that stopped or was closed asks nothing any more
            "sessions" => {
                let mut live: std::collections::HashSet<&str> = Default::default();
                let mut known: std::collections::HashSet<&str> = Default::default();
                for r in ev["list"].as_array().into_iter().flatten() {
                    for (id, st) in std::iter::once((str_of(r, "id"), str_of(r, "status"))).chain(r["subs"].as_array().into_iter().flatten().map(|s| (str_of(s, "sid"), str_of(s, "status")))) {
                        known.insert(id);
                        if matches!(st, "working" | "waiting" | "queued") {
                            live.insert(id);
                        }
                    }
                }
                self.desk.cards.retain(|c| !known.contains(c.sid.as_str()) || live.contains(c.sid.as_str()));
            }
            _ => {}
        }
    }
    /// who asks: (role and what it belongs to, the page to open, the project)
    pub(super) fn card_from(&self, sid: &str) -> (String, String, Option<String>) {
        for r in &self.sessions {
            let pid = r["project"].as_str().map(String::from);
            if r["id"] == json!(sid) {
                return (if pid.is_some() { "The architect".into() } else { str_of(r, "title").to_string() }, sid.to_string(), pid);
            }
            for s in r["subs"].as_array().into_iter().flatten() {
                if s["sid"] == json!(sid) {
                    return (format!("The {}", str_of(s, "role")), str_of(s, "id").to_string(), pid);
                }
            }
        }
        ("A chat".into(), sid.to_string(), None)
    }
    pub(super) fn card_project(&self, sid: &str) -> Option<String> {
        self.card_from(sid).2
    }
    /// everything that waits for the owner, over all projects
    pub(super) fn waiting_count(&self) -> usize {
        usize::from(!crate::store::incidents(&self.be.cfg.state_dir).is_empty()) + self.desk.cards.len() + self.questions().len() + self.pj.projects.iter().map(|p| self.needs_you(p).len()).sum::<usize>()
    }

    /// the cards `which` picks, each under a line that says who asks; answered here or on their own page
    pub(super) fn cards_here(&mut self, ui: &mut egui::Ui, which: impl Fn(&App, &Card) -> bool) -> usize {
        let cards: Vec<Card> = self.desk.cards.iter().filter(|c| which(self, c)).cloned().collect();
        let n = cards.len();
        let screen_h = ui.ctx().content_rect().height();
        let now = self.now();
        let mut open: Option<String> = None;
        let mut act: Vec<(String, convo::Action)> = vec![];
        for c in cards.into_iter().take(20) {
            let (who, page, _) = self.card_from(&c.sid);
            let r = ui
                .scope(|ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TIGHT;
                        let b = quiet(ui, |ui| {
                            ui.spacing_mut().button_padding = egui::vec2(0.0, HAIR);
                            ui.add(egui::Button::new((RichText::new(&who).font(bold(13.0)).color(TEXT()), RichText::new(ic::RIGHT).font(icons(8.0)).color(MUTED()))))
                        });
                        if b.on_hover_text("Open its page").clicked() {
                            open = Some(page.clone());
                        }
                    });
                    let home = self.be.cfg.workspace.clone();
                    let state = self.be.cfg.state_dir.clone();
                    let mut rc = convo::Rc { sid: &c.sid, home: &home, state: &state, flash: None, actions: vec![], back: false, nocode: false, busy_approvals: &self.busy_approvals, screen_h, now, orch_unverified: None, flags: vec![], spoken: None };
                    ui.push_id(("card", &c.a.req_id), |ui| convo::render_approval(ui, &mut rc, &c.a));
                    act.extend(rc.actions.into_iter().map(|a| (c.sid.clone(), a)));
                })
                .response;
            probe(&format!("desk:card:{}", c.a.req_id), &r);
            ui.add_space(GAP);
        }
        for (sid, a) in act {
            self.answer_card(&sid, a);
        }
        if let Some(p) = open {
            self.select(&p);
        }
        n
    }
    pub(super) fn answer_card(&mut self, sid: &str, a: convo::Action) {
        match a {
            convo::Action::Approve { req_id, allow } => {
                self.busy_approvals.insert(req_id.clone());
                let (s2, r2) = (sid.to_string(), req_id.clone());
                self.op(Op::Approval { req: req_id }, move |be| be.session_approval(&s2, &r2, allow));
            }
            convo::Action::Answer { req_id, a } => {
                self.busy_approvals.insert(req_id.clone());
                let (s2, r2) = (sid.to_string(), req_id.clone());
                self.op(Op::Approval { req: req_id }, move |be| be.question_answer(&s2, &r2, &a));
            }
            // (written before the answer goes out: the round reads it)
            convo::Action::StopAt { pid, n } => {
                if let Err(e) = self.be.swarm_stop_set(&pid, n) {
                    self.toast = Some((format!("The number was not kept: {}", e), self.now() + 6.0));
                }
            }
            convo::Action::Freer => {
                let s2 = sid.to_string();
                self.op(Op::Alert, move |be| be.freedom_from_card(&s2));
            }
            convo::Action::Show { id } => self.op(Op::Alert, move |be| be.attach_reveal(&id)),
            convo::Action::Look { file } => {
                self.large_with = self.convs.get(sid).map(|c| convo::beside(&self.ctx, c, &self.be.cfg.state_dir, sid, &file)).unwrap_or_default();
                self.large = Some(file);
            }
            convo::Action::Made { id, show } => {
                let s2 = sid.to_string();
                self.op(Op::Alert, move |be| be.made_open(&s2, &id, show));
            }
            convo::Action::Page { id, title, n } => self.open_page(sid, &id, &title, n),
            convo::Action::Unkeep { rule, id, .. } => match self.be.kept_undo(sid, rule, &id) {
                Ok(()) => {}
                Err(e) => self.toast = Some((e, self.now() + 6.0)),
            },
            convo::Action::Taste(d) => self.taste_do(sid, d),
            convo::Action::Models => self.models_open(),
            convo::Action::Team => self.team_act(sid, None),
            convo::Action::Brief => self.brief_act(sid),
            convo::Action::Unteam { id } => self.team_act(sid, Some(id)),
            convo::Action::Unplan { id } => {
                if let Err(e) = self.be.timed_drop(&id) {
                    self.toast = Some((e, self.now() + 6.0));
                }
            }
            convo::Action::Plans => self.timed_open(),
            convo::Action::Unskill { s, tool } => self.unskill(&s, &tool),
            convo::Action::Skills => self.notes_open(2),
            convo::Action::GoBack { at } => self.back_ask(sid, at),
            convo::Action::Changes { at } => self.back_changes(sid, at),
            convo::Action::Open { rel } => {
                let s = sid.to_string();
                self.op(Op::Alert, move |be| be.chat_file_open(&s, &rel, false));
            }
            convo::Action::Again => self.send_prompt(sid.into(), String::new(), vec![]),
            convo::Action::Back => self.take_back(sid.into()),
            convo::Action::Always { req_id } => {
                self.busy_approvals.insert(req_id.clone());
                let (s2, r2) = (sid.to_string(), req_id.clone());
                self.op(Op::Approval { req: req_id }, move |be| be.session_approval_always(&s2, &r2));
            }
        }
    }

    // ------------------------------------------------------------------ For you
    pub(super) fn open_inbox(&mut self) {
        self.desk.inbox = true;
    }
    /// its row at the head of the sidebar: lit while something waits
    pub(super) fn inbox_row(&mut self, ui: &mut egui::Ui) {
        let (n, new) = (self.waiting_count(), self.new_replies());
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
        probe("inbox", &resp);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, self.desk.inbox, format!("For you, {} waiting, {}", n, plural(new, "new reply"))));
        row_bg(ui, rect, &resp, self.desk.inbox);
        let p = ui.painter();
        if n > 0 && !self.desk.inbox {
            p.rect_filled(rect, SMALL, alpha(WAIT(), 0.10));
        }
        let c = egui::pos2(rect.left() + 16.0, rect.center().y);
        row_icon(p, rect, ic::FLAG, if n > 0 { WAIT() } else { TEXT() });
        p.text(egui::pos2(rect.left() + WORDS, c.y), Align2::LEFT_CENTER, "For you", if n > 0 { bold(13.5) } else { sans(13.5) }, if n > 0 { TEXT() } else { PRE_TEXT() });
        if n > 0 {
            pill(p, egui::pos2(rect.right() - 8.0, c.y), &n.to_string(), WAIT());
        } else if new > 0 {
            pill(p, egui::pos2(rect.right() - 8.0, c.y), &format!("{} new", new), OK());
        }
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Approvals and questions waiting for you, unread answers and working models, from all projects").clicked() {
            if self.desk.inbox {
                self.desk.inbox = false;
            } else {
                self.open_inbox();
            }
        }
    }
    /// a file of records that could not be written or read: never silent
    fn incident_card(&mut self, ui: &mut egui::Ui) {
        let root = self.be.cfg.state_dir.clone();
        let bad = crate::store::incidents(&root);
        if bad.is_empty() {
            return;
        }
        let r = ui
            .scope(|ui| {
                let shown: Vec<String> = bad.iter().rev().take(6).map(|i| format!("{} ({}): {}", crate::util::basename(&i.file.to_string_lossy()), ago(i.at), i.text)).collect();
                notice(ui, "error", Some("Vabrik had trouble with its own records"), &shown.join("\n"), &[]);
                let b = button(ui, true, "I have seen this");
                probe("incidents:seen", &b);
                if b.clicked() {
                    crate::store::incidents_seen(&root);
                }
            })
            .response;
        probe("incidents", &r);
        ui.add_space(WIDE);
    }
    pub(super) fn inbox_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(TIGHT);
        ui.spacing_mut().item_spacing.y = GAP;
        self.incident_card(ui);
        self.morning_card(ui);
        let n = self.waiting_count();
        let unread = self.unread_rows();
        if n == 0 && self.checkins() == 0 && self.pj.ext.morning.is_none() && unread.is_empty() && self.at_work().is_empty() {
            ui.add_space((ui.ctx().content_rect().height() * 0.28).max(WIDE));
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(52.0, 52.0), Sense::hover());
                self.look.logo(ui, r.center(), 48.0);
                ui.add_space(GAP);
                ui.label(RichText::new("Nothing waits for you").font(display(22.0)).color(TEXT()));
                muted(ui, "And no model is working.", 14.0);
                ui.add_space(WIDE);
                self.notices_box(ui);
            });
            return;
        }
        if n == 0 {
            heading(ui, "Nothing waits for you");
        }
        let mut go: Option<(String, Go)> = None;
        let projects = self.pj.projects.clone();
        for p in &projects {
            let pid = str_of(p, "id").to_string();
            let need = self.needs_you(p);
            let has = self.desk.cards.iter().any(|c| self.card_project(&c.sid).as_deref() == Some(pid.as_str()));
            if need.is_empty() && !has {
                continue;
            }
            ui.horizontal(|ui| {
                icon(ui, ic::FOLDER, 13.0, MUTED());
                ui.label(RichText::new(str_of(p, "name")).font(display(16.0)).color(TEXT()));
            });
            self.cards_here(ui, |a, c| a.card_project(&c.sid).as_deref() == Some(pid.as_str()));
            if let Some(g) = super::homeui::need_rows(ui, &format!("inbox:{}", pid), need) {
                go = Some((pid.clone(), g));
            }
            ui.add_space(WIDE);
        }
        if self.desk.cards.iter().any(|c| self.card_project(&c.sid).is_none()) {
            ui.horizontal(|ui| {
                icon(ui, ic::CHAT, 13.0, MUTED());
                ui.label(RichText::new("Chats").font(display(16.0)).color(TEXT()));
            });
            self.cards_here(ui, |a, c| a.card_project(&c.sid).is_none());
        }
        self.checkin_list(ui);
        self.news_page(ui, &unread);
        if let Some((pid, g)) = go {
            self.select(&pid);
            self.home_go(&pid, g);
        }
    }

    // ------------------------------------------------------------------ Ctrl+K
    fn pal_lines(&self, q: &str) -> Vec<Line> {
        let mut v: Vec<(i32, Line)> = vec![];
        let mut add = |bonus: i32, key: &str, l: Line| {
            if let Some(s) = fit(q, key) {
                v.push((s + bonus, l));
            }
        };
        let act = |icon: char, name: &str, go: Do| Line { icon, col: MUTED(), name: name.into(), where_: String::new(), go };
        let n = self.waiting_count();
        add(
            if n > 0 { 400 } else { 40 },
            "For you: what waits",
            Line { icon: ic::FLAG, col: if n > 0 { WAIT() } else { MUTED() }, name: "For you".into(), where_: if n > 0 { format!("{} waiting", n) } else { "nothing waits".into() }, go: Do::Inbox },
        );
        let here = self.cur_proj().or_else(|| self.cur_row().and_then(|r| r["project"].as_str().map(String::from)));
        for (i, r) in self.sessions.iter().enumerate().filter(|(_, r)| r["archived"] != json!(true)) {
            let st = str_of(r, "status");
            let col = match st {
                "working" | "queued" => ACCENT(),
                "waiting" => WAIT(),
                _ => MUTED(),
            };
            let place = r["projectName"].as_str().map(|p| format!("{}, ", p)).unwrap_or_default();
            // the newest chats first while nothing is typed
            add(if q.is_empty() { 300 - i as i32 } else { 30 }, &format!("{} {}", str_of(r, "title"), str_of(r, "projectName")), Line { icon: ic::CHAT, col, name: str_of(r, "title").into(), where_: format!("{}{}", place, ago(r["updated"].as_u64().unwrap_or(0))), go: Do::Open(str_of(r, "id").into()) });
        }
        for p in &self.pj.projects {
            let (pid, name) = (str_of(p, "id"), str_of(p, "name"));
            let own = here.as_deref() == Some(pid);
            add(if own { 250 } else { 200 }, name, Line { icon: ic::FOLDER, col: MUTED(), name: name.into(), where_: "Project".into(), go: Do::Open(pid.into()) });
            for (_, group, pages) in GROUPS {
                for (t, page, _) in pages {
                    if q.is_empty() && !own {
                        continue;
                    }
                    add(if own { 120 } else { -60 }, &format!("{} {} {}", page, name, group), Line { icon: ic::RIGHT, col: MUTED(), name: page.to_string(), where_: name.into(), go: Do::Page(pid.into(), *t) });
                }
            }
        }
        for c in &self.cards {
            let (id, label) = (str_of(c, "id"), str_of(c, "label"));
            let label = if label.is_empty() { id } else { label };
            if self.model["cardId"] == c["id"] && self.model["phase"] == json!("ready") {
                add(60, &format!("Stop {}", label), act(ic::STOP, &format!("Stop {}", label), Do::StopModel));
            } else if !self.model_busy {
                add(20, &format!("Start {}", label), act(ic::PLAY, &format!("Start {}", label), Do::StartModel(id.into())));
            }
        }
        add(80, "New chat", act(ic::ADD, "New chat", Do::NewSession));
        add(70, "New project", act(ic::ADD, "New project", Do::NewProject));
        add(50, "Clone a repository", act(ic::CLONE, "Clone a repository", Do::Clone));
        add(60, "Settings", act(ic::SETTINGS, "Settings", Do::Settings));
        add(50, "Phone and PCs", act(ic::PHONE, "Phone and PCs", Do::Pcs));
        add(60, "Research", act(ic::SEARCH, "Research: ask a question", Do::Research));
        add(44, "Bring", act(ic::CHAT, "Bring chats over from Claude Code, Codex, OpenCode or Pi", Do::Bring));
        if crate::maxmode::HERE {
            add(44, "Max mode", act(ic::PC, "Max mode: restart the PC with only Vabrik and what it needs", Do::Max));
        }
        add(44, "Service", act(ic::CLOUD, "Add a paid service: DeepSeek, OpenRouter and others", Do::Service));
        add(44, "Tutorial", act(ic::PLAY, "Tutorial: a guided tour of Vabrik", Do::Tour));
        add(50, "Updates and new versions", act(ic::REFRESH, "Updates and help", Do::Updates));
        add(50, "What suits this PC? Set up this PC", act(ic::CHIP, "What suits this PC?", Do::Setup));
        add(50, "Colours: look, light or dark", act(ic::LOOK, "Look: colours, light or dark", Do::Look));
        let plain = self.free_plain();
        for (f, t, _) in super::pickui::FREE.into_iter().filter(|x| !plain || x.0 == super::Freedom::Plus).chain(plain.then_some(super::pickui::ITSELF)) {
            add(45, "Permission mode: how much this chat asks first", act(ic::CHECK, &format!("Permissions: {}", t), Do::Free(f)));
        }
        add(45, "Loop guard", act(ic::REFRESH, if self.guard_on { "Turn the loop guard off" } else { "Turn the loop guard on" }, Do::Guard));
        add(40, "Archived chats", act(ic::ARCHIVE, if self.show_archived { "Hide archived chats" } else { "Show archived chats" }, Do::Archived));
        // (a setting by its name or by another word for it, after what fits by its own name)
        for (i, x) in crate::options::find(q).into_iter().take(8).enumerate() {
            v.push((400 - i as i32, Line { icon: ic::SETTINGS, col: MUTED(), name: x.name.into(), where_: crate::options::place(x), go: Do::Option(x) }));
        }
        v.sort_by_key(|x| -x.0);
        let mut out: Vec<Line> = v.into_iter().map(|x| x.1).take(if q.is_empty() { 9 } else { 40 }).collect();
        if !q.trim().is_empty() {
            out.push(Line { icon: ic::SEARCH, col: ACCENT(), name: format!("Search every conversation for \"{}\"", q.trim()), where_: "Ctrl+F".into(), go: Do::Search(q.trim().into()) });
        }
        out
    }
    pub(super) fn palette_toggle(&mut self) {
        self.desk.pal = if self.desk.pal.is_some() { None } else { Some(Pal::default()) };
    }
    pub(super) fn palette(&mut self, ctx: &egui::Context) {
        let Some(mut pal) = self.desk.pal.take() else { return };
        let mut run: Option<Do> = None;
        let mut close = false;
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                pal.at += 1;
                pal.moved = true;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                pal.at = pal.at.saturating_sub(1);
                pal.moved = true;
            }
            close = i.consume_key(Modifiers::NONE, Key::Escape);
        });
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let lines = self.pal_lines(&pal.q);
        pal.at = pal.at.min(lines.len().saturating_sub(1));
        let screen = ctx.content_rect();
        let w = 620.0f32.min(screen.width() - 40.0);
        let frame = super::dialog_frame().inner_margin(pad(GAP, GAP));
        let area = egui::Modal::default_area(egui::Id::new("palette")).anchor(Align2::CENTER_TOP, egui::vec2(0.0, (screen.height() * 0.14).round()));
        let m = egui::Modal::new(egui::Id::new("palette")).area(area).backdrop_color(dim(120)).frame(frame).show(ctx, |ui| {
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = HAIR;
            let r = ui.add(TextEdit::singleline(&mut pal.q).id(egui::Id::new("palette-q")).font(sans(17.0)).frame(egui::Frame::new().inner_margin(pad(GAP, GAP))).hint_text("Go to a chat, a project or a page, or run a command").desired_width(f32::INFINITY));
            probe("palette", &r);
            if !pal.seen {
                pal.seen = true;
                r.request_focus();
            }
            if r.changed() {
                pal.at = 0;
            }
            let (l, _) = ui.allocate_exact_size(egui::vec2(w, 7.0), Sense::hover());
            ui.painter().hline(l.x_range(), l.center().y, egui::Stroke::new(1.0, LINE()));
            egui::ScrollArea::vertical().max_height((screen.height() * 0.56).max(160.0)).auto_shrink([false, true]).show(ui, |ui| {
                for (i, l) in lines.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), Sense::click());
                    probe(&format!("pal:{}", i), &resp);
                    let on = i == pal.at;
                    if on || resp.hovered() {
                        ui.painter().rect_filled(rect, SMALL, if on { SELECTED() } else { BG3() });
                    }
                    if on && std::mem::take(&mut pal.moved) {
                        resp.scroll_to_me(None);
                    }
                    let p = ui.painter();
                    let y = rect.center().y;
                    p.text(egui::pos2(rect.left() + 18.0, y), Align2::CENTER_CENTER, l.icon, icons(12.5), l.col);
                    let g = one_line(p, &l.where_, din(12.5), MUTED(), rect.width() * 0.4);
                    let edge = rect.right() - 12.0 - g.size().x;
                    p.galley(egui::pos2(edge, y - g.size().y / 2.0), g, MUTED());
                    let g = one_line(p, &l.name, sans(14.0), TEXT(), edge - rect.left() - 46.0);
                    p.galley(egui::pos2(rect.left() + 36.0, y - g.size().y / 2.0), g, TEXT());
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        run = Some(l.go.clone());
                    }
                }
            });
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.set_height(24.0);
                ui.add_space(GAP);
                ui.label(RichText::new("Enter opens     Up and Down move     Esc closes").font(din(12.0)).color(MUTED()));
            });
        });
        if enter {
            run = lines.get(pal.at).map(|l| l.go.clone());
        }
        if m.should_close() || close {
            return;
        }
        match run {
            Some(d) => self.pal_run(ctx, d),
            None => self.desk.pal = Some(pal),
        }
    }
    fn pal_run(&mut self, ctx: &egui::Context, d: Do) {
        match d {
            Do::Open(id) => {
                if self.pj.projects.iter().any(|p| p["id"] == json!(id)) {
                    self.pj.tab = Tab::Home;
                }
                self.select(&id)
            }
            Do::Page(pid, t) => {
                self.select(&pid);
                self.open_tab(&pid, t);
            }
            Do::Inbox => self.open_inbox(),
            Do::Pcs => self.nodes_open(),
            Do::Updates => self.updates_open(),
            Do::Research => self.research_open(),
            Do::Bring => self.bring_open(),
            Do::Max => self.max_open(),
            Do::Tour => self.tour_map(),
            Do::Service => self.svc_open(""),
            Do::Setup => self.setup_open(),
            Do::Look => self.set_open("look"),
            Do::Settings => self.set_gear(),
            Do::Option(x) => self.set_find(ctx, x),
            Do::NewSession => self.start_page(),
            Do::NewProject => self.open_dialog(false),
            Do::Clone => self.open_dialog(true),
            Do::Free(f) => self.set_free(f),
            Do::Guard => self.set_guard(!self.guard_on),
            Do::StartModel(id) => self.start_model(&id),
            Do::StopModel => self.stop_model(),
            Do::Archived => self.show_archived = !self.show_archived,
            Do::Search(q) => {
                self.sr.q = q;
                self.sr.session_scope = false;
                self.sr.focus = true;
                self.sr.open = true;
                self.run_search();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn the_better_fit_wins_and_coincidences_do_not_match() {
        assert!(fit("board", "Board UI project Work") > fit("board", "UI project keyboard"));
        assert!(fit("ui tim", "Timeline UI project Work").is_some());
        assert!(fit("tmln", "Timeline").is_some());
        assert!(fit("xyz", "Timeline").is_none());
        assert!(fit("aet", "an unrelated long name with those letters somewhere").is_none());
        assert_eq!(fit("", "anything"), Some(0));
    }
}
