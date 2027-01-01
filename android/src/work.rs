// What a project has beside its chats: the pages models made, the changes that wait to be taken over, its team, and plans.
use super::*;
use super::home::list;
use crate::rich;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, Button, Frame, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2};

fn empty(ui: &mut Ui, ic: Ic, t: &str, more: &str) {
    ui.add_space(ui.clip_rect().height() * 0.22);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(68.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 34.0, BG2());
        icon(ui.painter(), ic, r.center(), 30.0, MUTED());
        ui.add_space(GAP);
        ui.label(RichText::new(t).font(display(20.0)).color(TEXT()));
        muted(ui, more, 15.0);
    });
}
/// "+12" in green, "-3" in red, with their right edge at `right`; returns where they begin
/// a change line by line, with numbers; the line that was tapped
pub(super) fn change_lines(ui: &mut Ui, diff: &str, most: usize) -> Option<String> {
    let l = crate::lines::rows(diff);
    let mut out = None;
    Frame::new().fill(CODE_BG()).corner_radius(BOX).inner_margin(Margin::symmetric(0, 8)).show(ui, |ui| {
        let w = ui.available_width();
        ui.set_width(w);
        ui.spacing_mut().item_spacing.y = 0.0;
        let nw = l.iter().map(|r| r.no).max().unwrap_or(0).to_string().len() as f32 * 7.6 + 10.0;
        for r in l.iter().take(most) {
            if r.kind == '~' {
                ui.add_space(GAP);
                continue;
            }
            let (c, fill) = match r.kind {
                '+' => (over(OK(), TEXT(), 0.5), Some(over(CODE_BG(), OK(), 0.13))),
                '-' => (over(BAD(), TEXT(), 0.5), Some(over(CODE_BG(), BAD(), 0.13))),
                _ => (PRE_TEXT(), None),
            };
            let g = ui.painter().layout(r.text.clone(), mono(12.5), c, w - nw - 22.0);
            let (at, resp) = ui.allocate_exact_size(vec2(w, g.size().y + 7.0), Sense::click());
            if let Some(x) = if resp.is_pointer_button_down_on() { Some(over(CODE_BG(), ACCENT(), 0.25)) } else { fill } {
                ui.painter().rect_filled(at, 0.0, x);
            }
            let n = galley(ui.painter(), &r.no.to_string(), mono(12.5), MUTED(), nw);
            ui.painter().galley(pos2(at.left() + nw - n.size().x, at.top() + 3.5), n, MUTED());
            ui.painter().galley(pos2(at.left() + nw + 12.0, at.top() + 3.5), g, c);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Line {}", r.no)));
            if resp.clicked() {
                out = Some(crate::lines::key(r));
            }
        }
    });
    if l.len() > most {
        muted(ui, "There is more. The window on your PC shows all of it.", 14.0);
    }
    out
}
fn plus_minus(p: &egui::Painter, right: f32, y: f32, plus: u64, minus: u64) -> f32 {
    let mut x = right;
    for (t, c) in [(format!("-{}", minus), BAD()), (format!("+{}", plus), OK())] {
        let g = galley(p, &t, strong(13.0), c, 80.0);
        x -= g.size().x;
        p.galley(pos2(x, y - g.size().y / 2.0), g, c);
        x -= 7.0;
    }
    x
}

impl PhoneApp {
    // ---------------------------------------------------------------- pages
    pub(super) fn pages_page(&mut self, ui: &mut Ui, pid: &str) {
        let Some(l) = self.pages.get(pid).map(|v| list(&v["list"])) else {
            return self.loading(ui, &format!("pages:{}", pid));
        };
        if l.is_empty() {
            return empty(ui, Ic::Page, "No weaves yet", "Ask for one: \"make me a weave that shows ...\"");
        }
        for x in &l {
            let (id, title) = (s(x, "id").to_string(), s(x, "title").to_string());
            let about = s(x, "about");
            // (in the list of all: of a project, or of a chat without one)
            let whose = if let Some(p) = x["pid"].as_str() { format!("pid:{}", p) } else if let Some(c) = x["sid"].as_str() { format!("sid:{}", c) } else { format!("pid:{}", pid) };
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 70.0), Sense::click());
            let p = ui.painter().clone();
            p.rect_filled(r, BOX, if resp.is_pointer_button_down_on() { BG3() } else { BG2() });
            let b = Rect::from_center_size(pos2(r.left() + 35.0, r.center().y), Vec2::splat(46.0));
            p.rect_filled(b, SMALL, over(BG2(), ACCENT(), 0.16));
            icon(&p, if matches!(s(x, "kind"), "html" | "svg") { Ic::Page } else { Ic::File }, b.center(), 23.0, ACCENT());
            let mut right = r.right() - 16.0;
            let coming = self.read.get(&format!("{}|{}|0", whose, id)).is_some_and(|(w, _)| !w);
            if coming {
                let g = galley(&p, "Opening", sans(14.0), MUTED(), 90.0);
                right -= g.size().x;
                p.galley(pos2(right, r.center().y - g.size().y / 2.0), g, MUTED());
                right -= 8.0;
            } else if x["seen"] == json!(false) {
                right -= pill(&p, pos2(right, r.center().y), "new", OK()) + 8.0;
            }
            let w = right - b.right() - STEP;
            rich::line(&p, &title, strong(16.5), TEXT(), w).paint(&p, pos2(b.right() + STEP, r.top() + 12.0));
            // (what it shows; without that, how old it is)
            let line = if !s(x, "place").is_empty() { format!("From {}", s(x, "place")) } else if about.is_empty() { x["updated"].as_u64().map(ago).unwrap_or_default() } else { about.to_string() };
            rich::line(&p, &line, sans(14.0), MUTED(), w).paint(&p, pos2(b.right() + STEP, r.top() + 37.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Open the weave {}", title)));
            if resp.clicked() && !coming {
                self.open_page(&whose, &id, 0, &title);
            }
        }
        if self.can("settings") && !pid.is_empty() {
            ui.add_space(GAP);
            if soft(ui, Some(Ic::Trash), "Remove some", "", TEXT()).clicked() {
                self.go(Screen::Set("p:pages".into(), pid.into()));
            }
        }
    }

    // ---------------------------------------------------------------- changes
    pub(super) fn changes_page(&mut self, ui: &mut Ui, pid: &str) {
        let Some(w) = self.works.get(pid).cloned() else {
            return self.loading(ui, &format!("work:{}", pid));
        };
        let l = list(&w["list"]);
        let git = &w["git"];
        let (changed, ahead) = (git["changed"].as_u64().unwrap_or(0), git["ahead"].as_u64().unwrap_or(0));
        if l.is_empty() && changed == 0 && ahead == 0 && list(&w["pulls"]).is_empty() {
            return empty(ui, Ic::Changes, "Nothing waits", "Work that is ready to be taken over shows here.");
        }
        for x in &l {
            let id = s(x, "id").to_string();
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = GAP;
                let g = rich::block(ui.painter(), s(x, "title"), strong(16.5), TEXT(), ui.available_width());
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 26.0), Sense::click());
                let p = ui.painter().clone();
                g.paint(&p, r.min);
                let y = r.bottom() - 9.0;
                let (test, c) = match s(x, "test") {
                    "passed" => ("tests passed", OK()),
                    "failed" => ("tests failed", BAD()),
                    _ => ("not tested", MUTED()),
                };
                let files = x["files"].as_u64().unwrap_or(0);
                let t = format!("{}{} file{}, ", if s(x, "role").is_empty() { String::new() } else { format!("{}, ", s(x, "role")) }, files, if files == 1 { "" } else { "s" });
                let end = plus_minus(&p, r.right(), y, x["plus"].as_u64().unwrap_or(0), x["minus"].as_u64().unwrap_or(0));
                let a = galley(&p, &t, sans(14.0), MUTED(), end - r.left() - 90.0);
                p.galley(pos2(r.left(), y - a.size().y / 2.0), a.clone(), MUTED());
                p.text(pos2(r.left() + a.size().x, y), Align2::LEFT_CENTER, test, sans(14.0), c);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, s(x, "title")));
                if resp.clicked() {
                    self.go(Screen::Change(pid.into(), id.clone()));
                }
                self.change_buttons(ui, pid, x, true);
            });
        }
        for x in list(&w["pulls"]) {
            // (one whose page the PC does not know leads nowhere, and does not look as if it did)
            let there = !s(&x, "url").is_empty();
            let (r, resp) = if there { row(ui, 62.0, BG2()) } else { ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover()) };
            let p = ui.painter();
            if !there {
                p.rect_filled(r, BOX, BG2());
            }
            rich::line(p, s(&x, "title"), strong(15.5), TEXT(), r.width() - 32.0).paint(p, r.min + vec2(16.0, 10.0));
            rich::line(p, &format!("Pull request, {}", s(&x, "state")), sans(13.5), MUTED(), r.width() - 32.0).paint(p, r.min + vec2(16.0, 34.0));
            if there && resp.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(s(&x, "url")));
            }
        }
        if changed > 0 || ahead > 0 {
            ui.add_space(STEP);
            heading(ui, &format!("The project's own folder{}", if s(git, "branch").is_empty() { String::new() } else { format!(", branch {}", s(git, "branch")) }));
            let mut t = vec![];
            if changed > 0 {
                t.push(format!("{} changed file{}", changed, if changed == 1 { "" } else { "s" }));
            }
            if ahead > 0 {
                t.push(format!("{} commit{} not sent yet", ahead, if ahead == 1 { "" } else { "s" }));
            }
            ui.label(RichText::new(t.join(", ")).font(sans(15.5)).color(TEXT()));
            buttons(ui, |ui| {
                for (go, t, on) in [("commit", "Commit", changed > 0), ("push", "Push", ahead > 0)] {
                    let key = format!("{}@{}", go, pid);
                    if on && soft(ui, None, t, "", if self.busy.contains(&key) { MUTED() } else { TEXT() }).clicked() && !self.busy.contains(&key) {
                        self.act(&key, "work_do", json!({"pid": pid, "id": "", "do": go}));
                    }
                }
            });
        }
    }
    fn change_buttons(&mut self, ui: &mut Ui, pid: &str, x: &Value, look: bool) {
        let id = s(x, "id").to_string();
        let key = format!("work@{}|{}", pid, id);
        let busy = self.busy.contains(&key);
        let can = x["canApply"] != json!(false);
        buttons(ui, |ui| {
            if can && primary(ui, !busy, if busy { "Working" } else { "Apply" }).clicked() {
                self.act(&key, "work_do", json!({"pid": pid, "id": id, "do": "apply"}));
            }
            if look && fit(ui, true, Button::new(RichText::new("Look").font(strong(15.0)))).clicked() {
                self.go(Screen::Change(pid.into(), id.clone()));
            }
            if x["canPull"] == json!(true) && fit(ui, !busy, Button::new(RichText::new("Pull request").font(strong(15.0)))).clicked() {
                self.act(&key, "work_do", json!({"pid": pid, "id": id, "do": "pull_request"}));
            }
            if fit(ui, !busy, danger_b("Reject")).clicked() {
                // (asked here, so the PC does not ask again)
                let a = json!({"pid": pid, "id": id, "do": "reject", "yes": true});
                self.open_sheet(Sheet::Ask(format!("Reject \"{}\"? Its changes are thrown away.", s(x, "title")), "work_do".into(), a, key.clone(), String::new()));
            }
        });
        if !can && !s(x, "why").is_empty() {
            muted(ui, s(x, "why"), 14.0);
        }
    }
    pub(super) fn change_page(&mut self, ui: &mut Ui, pid: &str, id: &str) {
        let tag = format!("{}|{}", pid, id);
        if let Some(x) = self.works.get(pid).and_then(|w| list(&w["list"]).into_iter().find(|x| s(x, "id") == id)) {
            self.change_buttons(ui, pid, &x, false);
            ui.add_space(GAP);
        } else if self.works.contains_key(pid) {
            muted(ui, "This one is done with.", 15.0);
        }
        let Some(d) = self.diffs.get(&tag).cloned() else {
            return self.loading(ui, &format!("diff:{}", tag));
        };
        for f in list(&d["files"]) {
            let path = s(&f, "path");
            let key = format!("diff/{}/{}", tag, path);
            let shut = self.open.contains(&key);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
            let p = ui.painter().clone();
            let end = plus_minus(&p, r.right(), r.center().y, f["plus"].as_u64().unwrap_or(0), f["minus"].as_u64().unwrap_or(0));
            icon(&p, if shut { Ic::Next } else { Ic::Down }, pos2(r.left() + 8.0, r.center().y), 16.0, MUTED());
            // (the end of a path says more than its beginning)
            let name: String = if path.chars().count() > 42 { format!("\u{2026}{}", path.chars().skip(path.chars().count() - 40).collect::<String>()) } else { path.into() };
            let l = rich::line(&p, &name, strong(14.5), TEXT(), end - r.left() - 34.0);
            l.paint(&p, pos2(r.left() + 24.0, r.center().y - l.size().y / 2.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, path));
            if resp.clicked() {
                if shut { self.open.remove(&key) } else { self.open.insert(key.clone()) };
            }
            if shut {
                continue;
            }
            Frame::new().fill(CODE_BG()).corner_radius(BOX).inner_margin(Margin::symmetric(0, 8)).show(ui, |ui| {
                let w = ui.available_width();
                ui.set_width(w);
                ui.spacing_mut().item_spacing.y = 0.0;
                for l in s(&f, "text").lines().filter(|l| !l.starts_with("+++") && !l.starts_with("---") && !l.starts_with("diff ") && !l.starts_with("index ")).take(600) {
                    let (c, fill) = match l.as_bytes().first() {
                        Some(b'+') => (over(OK(), TEXT(), 0.5), Some(over(CODE_BG(), OK(), 0.13))),
                        Some(b'-') => (over(BAD(), TEXT(), 0.5), Some(over(CODE_BG(), BAD(), 0.13))),
                        Some(b'@') => (MUTED(), None),
                        _ => (PRE_TEXT(), None),
                    };
                    let g = ui.painter().layout(l.into(), mono(12.5), c, w - 24.0);
                    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y + 3.0), Sense::hover());
                    if let Some(x) = fill {
                        ui.painter().rect_filled(r, 0.0, x);
                    }
                    ui.painter().galley(r.min + vec2(12.0, 1.5), g, c);
                }
            });
        }
    }

    // ---------------------------------------------------------------- the team
    pub(super) fn team_page(&mut self, ui: &mut Ui, pid: &str) {
        let Some(t) = self.teams.get(pid).cloned() else {
            return self.loading(ui, &format!("team:{}", pid));
        };
        // who works with whom, and who is at work; below it who each of them is, to change it
        if !list(&t["roles"]).is_empty() {
            let chats = self.sessions.get(pid).map(|v| list(&v["list"])).unwrap_or_default();
            if let Some(to) = self.team_plan(ui, &crew::seats(&t, &chats)) {
                self.team_go(pid, to);
            }
            ui.add_space(EDGE);
            heading(ui, "Their models");
        }
        let mut l = vec![("".to_string(), "Architect".to_string(), t["architect"].clone())];
        if t["dispatcher"].is_object() {
            l.push(("dispatcher".into(), "Dispatcher".into(), t["dispatcher"].clone()));
        }
        for r in list(&t["roles"]) {
            l.push((s(&r, "role").into(), capital(s(&r, "role")), r));
        }
        for (role, name, x) in l {
            let m = Model::of(if x["model"].is_object() { &x["model"] } else { &x });
            let (r, resp) = row(ui, 56.0, BG2());
            let p = ui.painter().clone();
            icon(&p, Ic::Next, pos2(r.right() - 18.0, r.center().y), 16.0, MUTED());
            let g = galley(&p, &m.as_ref().map(|m| format!("{}  {}", short_model(&m.label), level(s(&x, "thinking")))).unwrap_or_else(|| "nobody yet".into()), sans(15.0), if m.is_some() { TEXT() } else { WAIT() }, r.width() * 0.5);
            p.galley(pos2(r.right() - 36.0 - g.size().x, r.center().y - g.size().y / 2.0), g.clone(), TEXT());
            let w = r.width() - g.size().x - 66.0;
            let l = rich::line(&p, &name, strong(16.0), TEXT(), w);
            l.paint(&p, pos2(r.left() + 16.0, r.center().y - l.size().y / 2.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", name, m.as_ref().map(|m| m.label.as_str()).unwrap_or_default())));
            if resp.clicked() {
                self.net.call("catalog", "catalog", json!({"all": true, "choose": true}));
                self.open_sheet(Sheet::Model(Some((pid.into(), role))));
            }
        }
        if self.can("settings") {
            ui.add_space(GAP);
            buttons(ui, |ui| {
                for (t, page) in [("What each helper did", "p:subs"), ("Add or change roles", "p:roles")] {
                    if soft(ui, None, t, "", TEXT()).clicked() {
                        self.go(Screen::Set(page.into(), pid.into()));
                    }
                }
            });
        }
    }

    // ---------------------------------------------------------------- a plan
    pub(super) fn plan_page(&mut self, ui: &mut Ui, id: &str) {
        let Some(v) = self.plans.get(id).cloned() else {
            return self.loading(ui, &format!("plan:{}", id));
        };
        // (what can be done with it now says the PC)
        let can: Vec<String> = list(&v["can"]).iter().filter_map(|x| x.as_str().map(String::from)).collect();
        let has = |w: &str| can.iter().any(|x| x == w);
        let live = has("stop");
        let up = matches!(self.conn, Conn::Up { .. });
        if live && up && self.now() - self.set_asked >= 2.0 {
            self.set_asked = self.now();
            self.net.call(&format!("plan:{}", id), "plan", json!({"id": id}));
        }
        if !s(&v, "text").is_empty() {
            rich::Text::new(s(&v, "text"), sans(16.0), PRE_TEXT()).show(ui, s(&v, "text"));
            ui.add_space(GAP);
        }
        let steps = list(&v["steps"]);
        for (i, x) in steps.iter().enumerate() {
            let w = ui.available_width();
            let a = rich::block(ui.painter(), s(x, "name"), strong(16.0), TEXT(), w - 40.0);
            let b = (!s(x, "about").is_empty()).then(|| rich::block(ui.painter(), &one_line(s(x, "about"), 240), sans(14.5), MUTED(), w - 40.0));
            let h = a.size().y + b.as_ref().map_or(0.0, |b| b.size().y + 3.0) + 18.0;
            let (r, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            let p = ui.painter().clone();
            let c = pos2(r.left() + 13.0, r.top() + 11.0);
            if i + 1 < steps.len() {
                p.line_segment([c + vec2(0.0, 15.0), pos2(c.x, r.bottom() + 6.0)], Stroke::new(1.5, LINE()));
            }
            match s(x, "state") {
                "done" | "passed" | "applied" => {
                    p.circle_filled(c, 11.0, over(BG(), OK(), 0.2));
                    icon(&p, Ic::Check, c, 15.0, OK());
                }
                "running" | "working" => _ = p.circle_filled(c, 6.0, alpha(ACCENT(), chat::breath(ui))),
                "failed" | "refused" => {
                    p.circle_filled(c, 11.0, over(BG(), BAD(), 0.2));
                    icon(&p, Ic::Close, c, 15.0, BAD());
                }
                _ => {
                    p.circle_stroke(c, 10.0, Stroke::new(1.5, LINE()));
                    p.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), strong(12.0), MUTED());
                }
            }
            a.paint(&p, pos2(r.left() + 36.0, r.top()));
            if let Some(b) = b {
                b.paint(&p, pos2(r.left() + 36.0, r.top() + a.size().y + 3.0));
            }
        }
        if live {
            chat::alive(ui, if steps.is_empty() { "Making the plan" } else { "At work" });
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        } else if !s(&v, "say").is_empty() {
            muted(ui, capital(s(&v, "say")), 14.5);
        }
        if !s(&v, "result").is_empty() {
            ui.add_space(GAP);
            rich::markdown(ui, s(&v, "result"), TEXT());
        }
        ui.add_space(GAP);
        let key = format!("plan@{}", id);
        let busy = self.busy.contains(&key);
        let begun = !matches!(s(&v, "state"), "plan_ready" | "planning");
        let l = [("run", if begun { "Go on" } else { "Do it" }, true), ("apply", "Apply", true), ("again", "Plan it again", false), ("stop", "Stop", false)];
        buttons(ui, |ui| {
            for (go, t, main) in l.iter().filter(|x| has(x.0)) {
                let hit = if *main { primary(ui, !busy, t).clicked() } else { fit(ui, !busy, Button::new(RichText::new(*t).font(strong(15.0)))).clicked() };
                if hit && !busy {
                    self.act(&key, "plan_do", json!({"id": id, "do": go}));
                }
            }
        });
    }
}
