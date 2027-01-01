// A project's home: what waits for the owner first, then what runs, what comes next and what got done; beside it the
// chats, the team and the folder. Everything here is a way in: a click opens the page that has the details.
use super::projui::Tab;
use super::theme::*;
use super::uitest::probe;
use super::App;
use crate::util::{ago, now_ms, str_of};
use eframe::egui::{self, Align, Color32, Layout, RichText, Sense};
use serde_json::{json, Value};

pub const GROUPS: [(&str, &str, &[(Tab, &str, &str)]); 6] = [
    ("home", "Home", &[(Tab::Home, "Home", "tab:home")]),
    ("work", "Work", &[(Tab::Board, "Board", "tab:board"), (Tab::Queue, "Changes", "tab:queue"), (Tab::Timeline, "Timeline", "tab:timeline"), (Tab::Records, "Records", "tab:records")]),
    ("files", "Files", &[(Tab::Files, "Files", "tab:files"), (Tab::Pages, "Weaves", "tab:pages"), (Tab::Git, "Git", "tab:git")]),
    ("team", "Team", &[(Tab::Team, "Team", "tab:team")]),
    // (a place of its own: the owner, 30 Dec 2026)
    ("permissions", "Permissions", &[(Tab::Rules, "Permissions", "tab:rules")]),
    ("settings", "Settings", &[(Tab::Settings, "Settings", "tab:settings")]),
];

/// a page that another one leads to (Records, Settings): the page above it, its name and what the UI test calls it
pub fn above(t: Tab) -> Option<(Tab, &'static str, &'static str)> {
    if t == Tab::Memory {
        return Some((Tab::Settings, "Brief, rules and memory", "tab:memory"));
    }
    super::projset::RECORDS.iter().find(|x| x.0 == t).map(|x| (Tab::Records, x.1, x.2))
}
pub fn tab_name(t: Tab) -> &'static str {
    GROUPS.iter().flat_map(|g| g.2).find(|x| x.0 == t).map(|x| x.1).or(above(t).map(|x| x.1)).unwrap_or("")
}
pub fn group_of(t: Tab) -> usize {
    let t = above(t).map_or(t, |x| x.0);
    GROUPS.iter().position(|g| g.2.iter().any(|x| x.0 == t)).unwrap_or(0)
}
/// the tab that a place in options.rs means ("Team", "Permissions", "Settings")
pub fn tab_of(name: &str) -> Tab {
    match name {
        "Team" => Tab::Team,
        "Permissions" => Tab::Rules,
        "Settings" => Tab::Settings,
        "Memory" => Tab::Memory,
        _ => Tab::Home,
    }
}
/// the group a `tab:*` probe sits in (the UI test opens it first)
pub fn group_key(tab_key: &str) -> Option<&'static str> {
    GROUPS.iter().find(|g| g.2.iter().any(|x| x.2 == tab_key)).map(|g| g.0).or_else(|| above_key(tab_key).map(|t| GROUPS[group_of(t.0)].0))
}
/// the page that leads to this one, and how its tab is called
pub fn above_key(tab_key: &str) -> Option<(Tab, &'static str)> {
    let up = if tab_key == "tab:memory" { Tab::Settings } else { super::projset::RECORDS.iter().find(|x| x.2 == tab_key).map(|_| Tab::Records)? };
    GROUPS.iter().flat_map(|g| g.2).find(|x| x.0 == up).map(|x| (up, x.2))
}

pub(super) fn took(ms: u64) -> String {
    let s = ms / 1000;
    if s < 60 { format!("{} s", s) } else if s < 3600 { format!("{} min", s / 60) } else { format!("{} h {} min", s / 3600, (s % 3600) / 60) }
}

/// one line of the page: a mark, what it is, the details under it, and a word at the right
/// how high a row of one line is
pub const ROW: f32 = 34.0;
pub fn item(ui: &mut egui::Ui, key: &str, mark: (char, Color32), title: &str, detail: &str, right: (&str, Color32), lit: bool) -> egui::Response {
    let w = ui.available_width();
    let h = if detail.is_empty() { ROW } else { 50.0 };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
    probe(key, &resp);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    let p = ui.painter();
    let hot = resp.hovered() || resp.has_focus();
    p.rect_filled(rect, BOX, if lit { alpha(WAIT(), if hot { 0.15 } else { 0.09 }) } else if hot { BG3() } else { BG2() });
    let y = if detail.is_empty() { rect.center().y } else { rect.top() + 17.0 };
    p.text(egui::pos2(rect.left() + 19.0, y), egui::Align2::CENTER_CENTER, mark.0, icons(13.0), mark.1);
    let mut edge = rect.right() - 12.0;
    if !right.0.is_empty() {
        let g = p.layout_no_wrap(right.0.to_string(), din(12.5), right.1);
        edge -= g.size().x;
        p.galley(egui::pos2(edge, y - g.size().y / 2.0), g, right.1);
        edge -= 10.0;
    }
    let x = rect.left() + 36.0;
    let g = one_line(p, title, if lit { bold(13.5) } else { sans(13.5) }, TEXT(), edge - x);
    p.galley(egui::pos2(x, y - g.size().y / 2.0), g, TEXT());
    if !detail.is_empty() {
        let g = one_line(p, detail, sans(12.0), MUTED(), rect.right() - 12.0 - x);
        p.galley(egui::pos2(x, rect.top() + 34.0 - g.size().y / 2.0), g, MUTED());
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// one place on the team's plan
struct Seat {
    key: String,
    role: String,
    model: String,
    place: String,
    /// 0 free, 1 queued, 2 working, 3 waits for the owner
    state: usize,
    doing: String,
    time: String,
    n: usize,
    go: Go,
}

pub enum Go {
    Open(String),
    Tab(Tab),
    Task(String),
}

/// what the owner has to look at: (mark, title, detail, action, where)
pub type Need = (char, String, String, &'static str, Go);

pub fn need_rows(ui: &mut egui::Ui, key: &str, need: Vec<Need>) -> Option<Go> {
    let mut go = None;
    for (i, (c, t, d, act, g)) in need.into_iter().enumerate().take(12) {
        if item(ui, &format!("{}:{}", key, i), (c, WAIT()), &t, &d, (act, WAIT()), true).clicked() {
            go = Some(g);
        }
    }
    go
}

impl App {
    /// the two rows of tabs: six places, and the pages of the one that is open. Returns the first line's place
    pub(super) fn project_tabs(&mut self, ui: &mut egui::Ui, pid: &str, waiting: usize) -> egui::Rect {
        let g = group_of(self.pj.tab);
        let mut to: Option<Tab> = None;
        let line = ui
            .horizontal(|ui| {
                // (in a narrow window they stand closer, so that the last one is not cut off)
                let words: f32 = GROUPS.iter().map(|g| ui.painter().layout_no_wrap(g.1.to_string(), display(14.5), TEXT()).size().x).sum();
                // uneven: what is left of the width goes between them
                ui.spacing_mut().item_spacing.x = ((ui.available_width() - words) / (GROUPS.len() - 1) as f32).clamp(GAP, APART);
                for (i, (key, name, pages)) in GROUPS.iter().enumerate() {
                    let on = i == g;
                    let gl = ui.painter().layout_no_wrap(name.to_string(), display(14.5), TEXT());
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(gl.size().x, 32.0), Sense::click());
                    probe(&format!("tabgroup:{}", key), &resp);
                    // (a place with one page has no second row)
                    if pages.len() == 1 {
                        probe(pages[0].2, &resp);
                    }
                    if i == 0 {
                        if self.scroll_probe.as_deref() == Some("projtop") {
                            self.scroll_probe = None;
                            resp.scroll_to_me(Some(Align::Min));
                        }
                    }
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, *name));
                    let col = if on { TEXT() } else if resp.hovered() || resp.has_focus() { PRE_TEXT() } else { MUTED() };
                    ui.painter().galley_with_override_text_color(egui::pos2(rect.left(), rect.center().y - gl.size().y / 2.0), gl, col);
                    if on {
                        ui.painter().rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 2.0), rect.max), HAIR, PAPER());
                    }
                    if i == 0 && waiting > 0 {
                        ui.painter().circle_filled(egui::pos2(rect.right() + 6.0, rect.top() + 9.0), 3.0, WAIT());
                    }
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                        to = Some(self.pj.group_last.get(*key).copied().unwrap_or(pages[0].0));
                    }
                }
            })
            .response
            .rect;
        ui.painter().hline(ui.max_rect().x_range(), line.bottom(), egui::Stroke::new(1.0, LINE()));
        let (key, _, pages) = GROUPS[g];
        // (a page below another is come to from there, not from the tab)
        let below = above(self.pj.tab);
        self.pj.group_last.insert(key, below.map_or(self.pj.tab, |b| b.0));
        if pages.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = TIGHT;
                ui.spacing_mut().button_padding = egui::vec2(PAD, TIGHT);
                for (t, name, key) in pages {
                    let on = self.pj.tab == *t || below.is_some_and(|b| b.0 == *t);
                    let b = quiet(ui, |ui| ui.add(egui::Button::new(RichText::new(*name).font(din(13.5)).color(if on { TEXT() } else { MUTED() })).fill(if on { SELECTED() } else { Color32::TRANSPARENT })));
                    probe(key, &b);
                    if b.clicked() {
                        to = Some(*t);
                    }
                }
                intro_mark(ui);
            });
        }
        // the way back up from a page that another one led to
        if let Some((up, name, _)) = below {
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = TIGHT;
                let b = quiet(ui, |ui| ui.add(egui::Button::new(RichText::new(tab_name(up)).font(din(13.5)).color(MUTED()))));
                probe("tab:up", &b);
                if b.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(format!("Back to {}", tab_name(up))).clicked() {
                    to = Some(up);
                }
                icon(ui, ic::RIGHT, 9.0, IDLE_DOT());
                ui.add_space(TIGHT);
                ui.label(RichText::new(name).font(din(13.5)).color(TEXT()));
                if pages.len() == 1 {
                    intro_mark(ui);
                }
            });
        }
        if let Some(t) = to {
            if ui.input(|i| i.modifiers.command) {
                self.beside_open(Some(pid), Some(t));
            } else {
                self.open_tab(pid, t);
            }
        }
        egui::Rect::from_min_max(line.min, egui::pos2(ui.max_rect().right(), line.max.y))
    }

    pub(super) fn open_tab(&mut self, pid: &str, t: Tab) {
        self.pj.tab = t;
        self.pj.note.remove(pid);
        match t {
            Tab::Git | Tab::Home | Tab::Settings => self.load_git(pid),
            Tab::Rules | Tab::Team => self.load_policies(pid),
            // read the log again when the tab opens (live lines follow as events)
            Tab::Timeline => self.tl_load(pid),
            _ => {}
        }
    }

    /// questions and results that wait; the approval cards are apart (deskui.rs, `cards_here`)
    pub(super) fn needs_you(&self, p: &Value) -> Vec<Need> {
        let mut out = vec![];
        let bp = App::open_proposals(p);
        if bp > 0 {
            out.push((ic::EDIT, format!("The architect proposes {} to the project brief", if bp == 1 { "a change".into() } else { format!("{} changes", bp) }), "Accept or reject it on the Memory page".into(), "Review", Go::Tab(Tab::Memory)));
        }
        let ready = p["queue"]["items"].as_array().map(|a| a.iter().filter(|i| crate::pulls::waits_here(p, i)).count()).unwrap_or(0);
        if ready > 0 {
            out.push((ic::CHECK, format!("{} passed and can go into the folder", plural(ready, "change")), "Merged and tested in a temporary copy; the folder changes when you press Apply".into(), "Apply...", Go::Tab(Tab::Queue)));
        }
        for t in p["board"].as_array().into_iter().flatten() {
            if t["status"] == json!("refused") {
                out.push((ic::BLOCKED, format!("A model declined \"{}\"", str_of(t, "title")), "It stays here unless you reassign it yourself".into(), "Look", Go::Task(str_of(t, "id").into())));
            }
        }
        out.extend(super::pullsui::pull_needs(p));
        for w in p["testWaivers"].as_array().into_iter().flatten().filter(|w| w["seen"] != json!(true)) {
            // (there it can be marked as seen)
            out.push((ic::WARNING, "Signed off without passing tests".into(), str_of(w, "reason").into(), "Look", Go::Tab(Tab::Settings)));
        }
        out
    }
    pub(super) fn needs_you_count(&self, p: &Value) -> usize {
        let pid = str_of(p, "id");
        self.needs_you(p).len() + self.desk.cards.iter().filter(|c| self.card_project(&c.sid).as_deref() == Some(pid)).count()
    }

    pub(super) fn home_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let mut go: Option<Go> = None;
        let wide = ui.available_width() > 760.0;
        ui.add_space(TIGHT);
        // (an architect alone is no team: its chat says what it does)
        if p["dispatcher"].is_object() || p["roster"].as_array().is_some_and(|r| !r.is_empty()) {
            self.team_plan(ui, p, &mut go);
            ui.add_space(GAP);
        }
        let r = if wide {
            let side = 292.0;
            let main = ui.available_width() - side - 28.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = APART;
                ui.allocate_ui_with_layout(egui::vec2(main, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(main);
                    ui.spacing_mut().item_spacing.x = GAP;
                    self.home_work(ui, p, &mut go);
                });
                ui.allocate_ui_with_layout(egui::vec2(side, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(side);
                    ui.spacing_mut().item_spacing.x = GAP;
                    self.home_side(ui, p, &mut go);
                });
            })
            .response
        } else {
            ui.vertical(|ui| {
                self.home_work(ui, p, &mut go);
                ui.add_space(WIDE);
                self.home_side(ui, p, &mut go);
            })
            .response
        };
        probe("home", &r);
        if let Some(g) = go {
            self.home_go(&pid, g);
        }
    }
    /// finished pieces that wait for the owner: to look at, and to put into the folder
    fn ready_rows(&mut self, ui: &mut egui::Ui, p: &Value, ready: &[&Value], go: &mut Option<Go>) {
        let pid = str_of(p, "id").to_string();
        let busy = self.pj.busy.contains(&pid);
        let mut put = None;
        super::settingsui::lines(ui, |ui, l| {
            for it in ready {
                let qid = str_of(it, "id").to_string();
                let task = p["board"].as_array().into_iter().flatten().find(|t| !it["task"].is_null() && t["id"] == it["task"]).map(|t| str_of(t, "title")).filter(|t| !t.is_empty());
                let name = task.map_or_else(|| format!("Work of the {}", str_of(it, "role")), String::from);
                let tests = if it["tests"].is_null() { "It was not tested." } else { "Its tests passed." };
                let keep = 2.0 * GAP + ["Look", "Apply"].iter().map(|t| ui.painter().layout_no_wrap(t.to_string(), sans(13.5), TEXT()).size().x + 2.0 * ui.spacing().button_padding.x + GAP).sum::<f32>();
                l.line(ui, "", &name, &format!("{} Apply puts it into your folder.", tests), keep, false, |ui| {
                    let b = primary(ui, !busy, "Apply");
                    probe(&format!("home:apply:{}", qid), &b);
                    if b.clicked() {
                        put = Some(qid.clone());
                    }
                    let b = button(ui, true, "Look");
                    probe(&format!("home:look:{}", qid), &b);
                    if b.on_hover_text("What it changed, line by line").clicked() {
                        *go = Some(Go::Open(str_of(it, "sub").into()));
                    }
                });
            }
        });
        if let Some(q) = put {
            let p2 = pid.clone();
            self.pop(&pid, "queue-apply", move |be| be.mq_apply(&p2, &q).and_then(|_| be.project_get(&p2)));
        }
    }
    pub(super) fn home_go(&mut self, pid: &str, g: Go) {
        match g {
            Go::Open(id) => self.select(&id),
            Go::Tab(t) => self.open_tab(pid, t),
            Go::Task(t) => {
                self.board_open(pid, t);
                self.open_tab(pid, Tab::Board);
            }
        }
    }

    fn home_work(&mut self, ui: &mut egui::Ui, p: &Value, go: &mut Option<Go>) {
        ui.spacing_mut().item_spacing.y = TIGHT;
        let pid = str_of(p, "id").to_string();
        let board: Vec<&Value> = p["board"].as_array().into_iter().flatten().collect();
        let chats = self.sessions.iter().any(|r| r["project"] == json!(pid));
        let mut need = self.needs_you(p);
        let asks = self.needs_you_count(p);
        // (a few finished pieces stand here themselves, with the buttons they need)
        let ready: Vec<&Value> = p["queue"]["items"].as_array().into_iter().flatten().filter(|i| crate::pulls::waits_here(p, i)).collect();
        let few = !ready.is_empty() && ready.len() <= 4;
        if few {
            need.retain(|n| !matches!(n.4, Go::Tab(Tab::Queue)));
        }
        if board.is_empty() && !chats && asks == 0 {
            self.home_start(ui, p, go);
            return;
        }
        if asks > 0 {
            ui.label(RichText::new("Needs you").font(display(16.0)).color(WAIT()));
            self.cards_here(ui, |a, c| a.card_project(&c.sid).as_deref() == Some(pid.as_str()));
            if few {
                self.ready_rows(ui, p, &ready, go);
            }
            if let Some(g) = need_rows(ui, "home:need", need) {
                *go = Some(g);
            }
            ui.add_space(GAP);
        }
        if crate::checkin::open(p).is_some() {
            self.checkin_card(ui, p, false);
            ui.add_space(GAP);
        } else {
            self.checkin_kept(ui, p);
        }
        // working now: the architect's turns and the sub-agents
        let runs = self.sessions.iter().any(|r| r["project"] == json!(pid) && matches!(r["status"].as_str(), Some("working") | Some("queued"))) || p["subs"].as_array().into_iter().flatten().any(|s| matches!(str_of(s, "status"), "working" | "queued"));
        if runs {
            heading(ui, "Running now");
        }
        let now = now_ms();
        let held = crate::pause::is(p);
        for r in self.sessions.iter().filter(|r| r["project"] == json!(pid) && matches!(r["status"].as_str(), Some("working") | Some("queued"))) {
            let run = &r["run"];
            let team = run.is_null() || run["state"] == json!("team");
            let t = match run["label"].as_str().filter(|l| !l.is_empty()) {
                Some(l) => format!("Architect on {}", l),
                None => "Architect".to_string(),
            };
            let since = if team && held { "paused".to_string() } else if team { "waits for its team".to_string() } else { run["since"].as_u64().filter(|t| *t > 0).map(|t| took(now.saturating_sub(t))).unwrap_or_default() };
            if item(ui, &format!("home:run:{}", str_of(r, "id")), (ic::CHAT, ACCENT()), &t, str_of(r, "title"), (&since, if team { MUTED() } else { ACCENT() }), false).clicked() {
                *go = Some(Go::Open(str_of(r, "id").into()));
            }
        }
        for s in p["subs"].as_array().into_iter().flatten().filter(|s| matches!(str_of(s, "status"), "working" | "queued")) {
            let since = s["started"].as_u64().map(|t| took(now.saturating_sub(t))).unwrap_or(if held { "paused" } else { "queued" }.into());
            let t = format!("{} on {}", str_of(s, "role"), str_of(s, "modelLabel"));
            let col = if since == "paused" { MUTED() } else { ACCENT() };
            if item(ui, &format!("home:run:{}", str_of(s, "id")), (ic::PEOPLE, col), &t, str_of(s, "task"), (&since, col), false).clicked() {
                *go = Some(Go::Open(str_of(s, "id").into()));
            }
        }
        let list = |ui: &mut egui::Ui, head: &str, key: &str, mark: (char, Color32), st: &[&str], when: bool, go: &mut Option<Go>| {
            let mut v: Vec<&&Value> = board.iter().filter(|t| st.contains(&str_of(t, "status"))).collect();
            if v.is_empty() {
                return;
            }
            if when {
                v.sort_by_key(|t| std::cmp::Reverse(t["updated"].as_u64().unwrap_or(0)));
            }
            ui.add_space(GAP);
            heading(ui, head);
            for t in v.iter().take(5) {
                let right = if when { ago(t["updated"].as_u64().unwrap_or(0)) } else { str_of(t, "id").to_string() };
                if item(ui, &format!("home:{}:{}", key, str_of(t, "id")), mark, str_of(t, "title"), "", (&right, MUTED()), false).clicked() {
                    *go = Some(Go::Task(str_of(t, "id").into()));
                }
            }
            if v.len() > 5 && quiet(ui, |ui| ui.button(format!("{} more on the board", v.len() - 5))).clicked() {
                *go = Some(Go::Tab(Tab::Board));
            }
        };
        list(ui, "In review", "review", (ic::SEARCH, ACCENT2()), &["review"], true, go);
        list(ui, "Stuck", "stuck", (ic::WARNING, WARN()), &["blocked", "failed"], true, go);
        list(ui, "Next", "next", (ic::CLOCK, MUTED()), &["planned"], false, go);
        list(ui, "Done", "done", (ic::CHECK, OK()), &["done"], true, go);
    }

    /// the team drawn as a plan: the architect's table, the lines to every role, and who is at work. A seat lights up while
    /// its role works or waits for the owner, and says since when.
    fn team_plan(&mut self, ui: &mut egui::Ui, p: &Value, go: &mut Option<Go>) {
        let pid = str_of(p, "id").to_string();
        let now = now_ms();
        let lab = |m: &Value| self.pj.catalogue.iter().find(|c| c["provider"] == m["provider"] && c["id"] == m["id"]).map(|c| str_of(c, "label").to_string()).unwrap_or_else(|| str_of(m, "id").to_string());
        let rank = |s: &str| match s {
            "waiting" => 3,
            "working" => 2,
            "queued" => 1,
            _ => 0,
        };
        let arch = if p["architect"].is_object() { &p["architect"] } else { &p["orchestrator"] };
        let chat = self
            .sessions
            .iter()
            .filter(|r| r["project"] == json!(pid) && r["archived"] != json!(true))
            .max_by_key(|r| (rank(str_of(r, "status")), r["updated"].as_u64().unwrap_or(0)));
        let live: Vec<&Value> = self.sessions.iter().filter(|r| r["project"] == json!(pid)).flat_map(|r| r["subs"].as_array().into_iter().flatten()).filter(|s| rank(str_of(s, "status")) > 0).collect();
        // a chat's row also says "working" and "waiting" for its sub-agents, which have their own seats
        let arch_state = chat.map_or(0, |r| {
            let id = str_of(r, "id");
            if self.desk.cards.iter().any(|c| c.sid == id) {
                3
            } else if live.is_empty() || self.convs.get(id).is_none_or(|c| c.working) {
                rank(str_of(r, "status")).min(2)
            } else {
                0
            }
        });
        let mut seats = vec![Seat {
            key: "architect".into(),
            role: "Architect".into(),
            model: lab(arch),
            place: str_of(arch, "provider").to_string(),
            state: arch_state,
            doing: chat.filter(|_| arch_state > 0).map(|r| str_of(r, "title").to_string()).unwrap_or_default(),
            time: String::new(),
            n: 1,
            go: chat.map(|r| Go::Open(str_of(r, "id").into())).unwrap_or(Go::Tab(Tab::Team)),
        }];
        // ("Opus 5.6, High": where the model has levels, how hard it thinks)
        let hard = |m: &Value, t: &Value| {
            let key = crate::notes::mkey(m);
            let has = super::projui::levels_for(&self.pj.catalogue, &key).iter().any(|l| t == &json!(l));
            if has { format!("{}, {}", lab(m), super::pickui::level_word(t.as_str().unwrap_or(""))) } else { lab(m) }
        };
        seats[0].model = hard(arch, &p["thinking"]);
        let started = |id: &str| p["subs"].as_array().into_iter().flatten().find(|s| s["id"] == json!(id)).and_then(|s| s["started"].as_u64());
        let mut add = |role: &str, name: String, m: &Value, t: &Value, dispatch: bool| {
            let mine: Vec<&&Value> = live.iter().filter(|s| if dispatch { s["kind"] == json!("dispatch") } else { str_of(s, "role") == role && s["kind"] != json!("dispatch") }).collect();
            let top = mine.iter().max_by_key(|s| rank(str_of(s, "status")));
            seats.push(Seat {
                key: role.into(),
                role: name,
                model: hard(m, t),
                place: str_of(m, "provider").to_string(),
                state: top.map(|s| rank(str_of(s, "status"))).unwrap_or(0),
                doing: top.map(|s| str_of(s, "task").to_string()).unwrap_or_default(),
                time: top.and_then(|s| started(str_of(s, "id"))).map(|t| took(now.saturating_sub(t))).unwrap_or_default(),
                n: mine.len(),
                go: top.map(|s| Go::Open(str_of(s, "id").into())).unwrap_or(Go::Tab(Tab::Team)),
            });
        };
        if p["dispatcher"].is_object() {
            add("dispatcher", "Dispatcher".into(), &p["dispatcher"], &p["dispatcher"]["thinking"], true);
        }
        for r in p["roster"].as_array().into_iter().flatten() {
            let name = str_of(r, "name");
            let words = name.replace(['-', '_'], " ");
            let mut cs = words.chars();
            let shown = cs.next().map(|c| c.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default();
            add(name, shown, &r["model"], &r["thinking"], false);
        }

        // ---- the sheet: the architect's table at the left, the others in rows, each row under its own line
        const H: f32 = 56.0;
        const LANE: f32 = 26.0;
        const GAP: f32 = 12.0;
        let w = ui.available_width();
        let n = seats.len() - 1;
        let side = w > 560.0;
        let aw = if side { 200.0 } else { w - 32.0 };
        let left = if side { 16.0 + aw + 44.0 } else { 34.0 };
        let room = w - left - 16.0;
        let cols = (((room + GAP) / (168.0 + GAP)) as usize).clamp(1, n.max(1));
        let rows = n.div_ceil(cols);
        let sw = ((room + GAP) / cols as f32 - GAP).min(236.0);
        let top = if side { 0.0 } else { H + 6.0 };
        let h = 16.0 + top + (rows as f32 * (H + LANE)).max(if side { H } else { 0.0 }) + if n == 0 { 16.0 } else { 6.0 };
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::hover());
        probe("plan", &resp);
        let p = ui.painter().clone();
        p.rect_filled(rect, BOX, CODE_BG());
        let ay = if side { rect.center().y - H / 2.0 } else { rect.top() + 14.0 };
        let arect = egui::Rect::from_min_size(egui::pos2(rect.left() + 16.0, ay), egui::vec2(aw, H));
        let seat_at = |i: usize| {
            let (r, c) = (i / cols, i % cols);
            egui::Rect::from_min_size(egui::pos2(rect.left() + left + c as f32 * (sw + GAP), rect.top() + 14.0 + top + LANE + r as f32 * (H + LANE) - 4.0), egui::vec2(sw, H))
        };
        let trunk = if side { arect.right() + 22.0 } else { rect.left() + 24.0 };
        let from = if side { egui::pos2(arect.right(), arect.center().y) } else { egui::pos2(trunk, arect.bottom()) };
        let path = |i: usize| -> Vec<egui::Pos2> {
            let s = seat_at(i);
            let lane = s.top() - 14.0;
            vec![from, egui::pos2(trunk, from.y), egui::pos2(trunk, lane), egui::pos2(s.center().x, lane), egui::pos2(s.center().x, s.top())]
        };
        let line = |i: usize, st: egui::Stroke| p.add(egui::Shape::line(path(i), st));
        for i in 0..n {
            line(i, egui::Stroke::new(1.0, IDLE_DOT()));
        }
        // the lit lines over the plain ones
        for want in 1..=3 {
            for i in (0..n).filter(|i| seats[i + 1].state == want) {
                line(i, egui::Stroke::new(1.6, if want == 3 { alpha(WAIT(), 0.8) } else { alpha(ACCENT(), if want == 1 { 0.45 } else { 0.8 }) }));
            }
        }
        for (i, s) in seats.into_iter().enumerate() {
            let r = if i == 0 { arect } else { seat_at(i - 1) };
            let resp = ui.interact(r, ui.id().with(("seat", &s.key)), Sense::click());
            probe(&format!("seat:{}", s.key), &resp);
            let state = ["free", "queued", "working", "waits for you"][s.state];
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}, {}", s.role, s.model, state)));
            let hot = resp.hovered() || resp.has_focus();
            let c = [IDLE_DOT(), ACCENT(), ACCENT(), WAIT()][s.state];
            p.rect_filled(r, BOX, if hot { BG3() } else if i == 0 { SELECTED() } else { BG2() });
            if s.state >= 2 {
                p.rect_filled(r, BOX, alpha(c, 0.08));
            }
            p.rect_stroke(r, BOX, egui::Stroke::new(if s.state > 0 { 1.5 } else { 1.0 }, if s.state > 0 || hot { c } else { LINE() }), egui::StrokeKind::Inside);
            let x = r.left() + 13.0;
            let mut edge = r.right() - 11.0;
            let mark = match (s.state, s.place.as_str()) {
                (0, "local" | "") => (ic::PC, MUTED()),
                (0, "node") => (ic::PC, LOGO2()),
                (0, _) => (ic::CLOUD, MUTED()),
                (3, _) => (ic::FLAG, WAIT()),
                _ => (' ', c),
            };
            if s.time.is_empty() || s.state == 3 {
                let g = p.text(egui::pos2(edge, r.top() + 19.0), egui::Align2::RIGHT_CENTER, mark.0, icons(12.0), mark.1);
                edge = g.left() - 6.0;
            } else {
                let g = p.text(egui::pos2(edge, r.top() + 19.0), egui::Align2::RIGHT_CENTER, &s.time, din(12.5), c);
                edge = g.left() - 6.0;
            }
            let name = if s.n > 1 { format!("{} ×{}", s.role, s.n) } else { s.role.clone() };
            let g = one_line(&p, &name, display(14.5), TEXT(), edge - x);
            p.galley(egui::pos2(x, r.top() + 19.0 - g.size().y / 2.0), g, TEXT());
            let (l2, col) = match s.state {
                0 => (s.model.clone(), MUTED()),
                1 => ("Queued for the model".to_string(), PRE_TEXT()),
                _ if s.doing.is_empty() => (state.to_string(), PRE_TEXT()),
                _ => (s.doing.clone(), PRE_TEXT()),
            };
            let g = one_line(&p, &l2, sans(12.0), col, r.right() - 11.0 - x);
            p.galley(egui::pos2(x, r.top() + 38.0 - g.size().y / 2.0), g, col);
            let tip = format!("{} on {} ({})\n{}", s.role, s.model, match s.place.as_str() { "local" | "" => "this PC", "node" => "another of your PCs", _ => "cloud" }, if s.doing.is_empty() { state.to_string() } else { format!("{}: {}", state, s.doing) });
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                *go = Some(s.go);
            }
        }
    }

    /// a project nobody has written in yet
    fn home_start(&mut self, ui: &mut egui::Ui, p: &Value, go: &mut Option<Go>) {
        let roles = p["roster"].as_array().map(|a| a.len()).unwrap_or(0);
        ui.label(RichText::new("Ready when you are").font(display(20.0)).color(TEXT()));
        ui.add(egui::Label::new(RichText::new("Tell the architect below what you want. It asks you when it needs a decision.").font(sans(14.0)).color(PRE_TEXT())).wrap());
        ui.add_space(GAP);
        let t = if roles == 0 { "Give the architect a team".to_string() } else { format!("The team has {}", plural(roles, "role")) };
        let d = if roles == 0 { "Without a team, the architect does everything itself" } else { "Change who does what, and with which model" };
        for (key, icon, t, d, tab) in [
            ("home:start:team", ic::PEOPLE, t.as_str(), d, Tab::Team),
            ("home:start:brief", ic::EDIT, "Write the project brief", "What every model in this project should know. Sent to every role with every task", Tab::Memory),
            ("home:start:rules", ic::CHECKLIST, "Set what may run without asking", "Until you change this, everything asks you first", Tab::Rules),
        ] {
            if item(ui, key, (icon, ACCENT()), t, "", ("", MUTED()), false).on_hover_text(d).clicked() {
                *go = Some(Go::Tab(tab));
            }
        }
    }

    fn home_side(&mut self, ui: &mut egui::Ui, p: &Value, go: &mut Option<Go>) {
        ui.spacing_mut().item_spacing.y = TIGHT;
        let pid = str_of(p, "id").to_string();
        let chats: Vec<&Value> = self.sessions.iter().filter(|r| r["project"] == json!(pid) && r["archived"] != json!(true)).collect();
        if !chats.is_empty() {
            heading(ui, "Chats with the architect");
            for r in chats.iter().take(5) {
                let c = match str_of(r, "status") {
                    "working" | "queued" => ACCENT(),
                    "waiting" => WAIT(),
                    "error" => BAD(),
                    _ => MUTED(),
                };
                if item(ui, &format!("home:chat:{}", str_of(r, "id")), (ic::CHAT, c), str_of(r, "title"), "", (&ago(r["updated"].as_u64().unwrap_or(0)), MUTED()), false).clicked() {
                    *go = Some(Go::Open(str_of(r, "id").into()));
                }
            }
            ui.add_space(GAP);
        }
        let mut pages: Vec<&Value> = p["pages"].as_array().into_iter().flatten().collect();
        pages.sort_by_key(|x| std::cmp::Reverse(x["updated"].as_u64().unwrap_or(0)));
        if !pages.is_empty() {
            heading(ui, "Weaves");
            for x in pages.iter().take(4) {
                let new = x["seen"] != json!(true);
                let c = if new { ACCENT() } else { MUTED() };
                let when = if new { "New".to_string() } else { ago(x["updated"].as_u64().unwrap_or(0)) };
                if item(ui, &format!("home:page:{}", str_of(x, "id")), (ic::LOOK, c), str_of(x, "title"), "", (&when, c), false).clicked() {
                    self.page_show(str_of(x, "id"));
                    *go = Some(Go::Tab(Tab::Pages));
                }
            }
            ui.add_space(GAP);
        }
        heading(ui, "Folder");
        self.git_header(ui, &pid, str_of(p, "folder"));
    }
}
