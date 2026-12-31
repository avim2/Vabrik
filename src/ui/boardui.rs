// The project's task board (columns by status, cards with role and model badges, a task's detail with the owner's note
// box), the project memory page (the owner's brief, the architect's brief-change proposals with Accept / Reject, the
// decisions log) and the role contracts under the roster (board.rs has the rules).
use super::projui::{badge, POp};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, Align, Frame, Layout, RichText, Sense, TextEdit};
use serde_json::{json, Value};

const COLUMNS: [(&str, &[&str]); 6] = [
    ("Planned", &["planned"]),
    ("In progress", &["queued", "running"]),
    ("Blocked", &["blocked"]),
    ("Review", &["review"]),
    ("Done", &["done"]),
    ("Stopped", &["failed", "refused"]),
];

pub fn status_color(st: &str) -> egui::Color32 {
    match st {
        "planned" => MUTED(),
        "queued" => ACCENT2(),
        "running" => ACCENT(),
        "blocked" => WARN(),
        "review" => ACCENT2(),
        "done" => OK(),
        _ => BAD(),
    }
}

const BOARD_ABOUT: &str = "Vabrik keeps this board for the architect: every delegated piece of work is a task, with its full report, the report check, diff, verdicts and escalations. The architect reads a digest of it every turn. Only the architect's sign-off moves a task to Done.";

fn short(s: &str, n: usize) -> String {
    let t: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= n {
        t
    } else {
        format!("{}…", t.chars().take(n - 1).collect::<String>())
    }
}

fn dur(ms: u64) -> String {
    let s = ms / 1000;
    if s < 60 {
        format!("{} s", s)
    } else if s < 3600 {
        format!("{} min {} s", s / 60, s % 60)
    } else {
        format!("{} h {} min", s / 3600, (s % 3600) / 60)
    }
}

impl App {
    /// register a probe and, when the UI test asked for it, scroll the widget into view
    fn probe_scroll(&mut self, key: &str, r: &egui::Response, align: Align) {
        probe(key, r);
        if self.scroll_probe.as_deref() == Some(key) {
            self.scroll_probe = None;
            r.scroll_to_me(Some(align));
        }
    }

    /// open brief-change proposals on a project (header chip)
    pub(super) fn open_proposals(p: &Value) -> usize {
        p["briefProposals"].as_array().map(|a| a.iter().filter(|x| x["status"] == json!("open")).count()).unwrap_or(0)
    }

    pub(super) fn on_board_op(&mut self, pid: String, what: &'static str, r: Result<Value, String>) {
        self.pj.busy.remove(&pid);
        match r {
            Ok(v) => {
                if let Some(p) = self.pj.projects.iter_mut().find(|p| p["id"] == json!(pid)) {
                    if v["id"] == json!(pid) && v["updated"].as_u64() >= p["updated"].as_u64() {
                        *p = std::sync::Arc::new(v);
                    }
                }
                match what {
                    "brief" => {
                        self.pj.brief_draft.remove(&pid);
                    }
                    "note" => self.pj.board_note.clear(),
                    "contract" => {
                        if let Some((k, was)) = self.pj.contract_sent.take() {
                            self.pj.contract_drafts.retain(|k2, d| *k2 != k || *d != was);
                        }
                    }
                    _ => {}
                }
                let msg = match what {
                    "brief" => "Project brief saved: every role gets it from its next turn.",
                    "accept" => "Brief change accepted: the brief now reads as proposed.",
                    "reject" => "Brief change rejected: the brief is unchanged.",
                    "note" => "Note added: the architect sees it in its next board digest.",
                    "contract" => "Contract saved.",
                    _ => "Done.",
                };
                self.pj.note.insert(pid, (msg.into(), false));
            }
            Err(e) => {
                self.pj.note.insert(pid, (e, true));
            }
        }
    }

    // ---------------------------------------------------------------- Board tab
    pub(super) fn board_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let tasks = p["board"].as_array().cloned().unwrap_or_default();
        self.timed_here(ui, &pid);
        if tasks.is_empty() {
            intro(ui, "Everything the architect planned or handed out.", BOARD_ABOUT);
            muted(ui, "No tasks yet. They appear as soon as the architect plans work or hands it out.", 13.0);
            return;
        }
        intro(ui, "Everything the architect planned or handed out. Click a card to open it.", BOARD_ABOUT);
        // a column with nothing in it gives its room to the others
        let cols: Vec<(&str, &str, Vec<&Value>)> = COLUMNS.iter().map(|(n, sts)| (*n, sts[0], tasks.iter().filter(|t| sts.contains(&str_of(t, "status"))).collect())).collect();
        let gap = WIDE;
        let slim = 78.0;
        let full = cols.iter().filter(|c| !c.2.is_empty()).count();
        let w = (ui.available_width() - gap * 5.0 - slim * (6 - full) as f32) / full as f32;
        // no room for them side by side: one below the other, and the empty ones stay away
        if w < 120.0 {
            let r = ui
                .scope(|ui| {
                    for (name, st, col) in cols.iter().filter(|c| !c.2.is_empty()) {
                        self.board_group(ui, &pid, name, st, col);
                        ui.add_space(PAD);
                    }
                })
                .response;
            probe("board:columns", &r);
            return;
        }
        let w = w.min(340.0);
        let r = ui
            .horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (name, st, col) in &cols {
                    let w = if col.is_empty() { slim } else { w };
                    ui.allocate_ui_with_layout(egui::vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(w);
                        self.board_group(ui, &pid, name, st, col);
                    });
                }
            })
            .response;
        probe("board:columns", &r);
    }
    /// one status: its name over a rule in its own colour, then its cards, newest first
    fn board_group(&mut self, ui: &mut egui::Ui, pid: &str, name: &str, st: &str, col: &[&Value]) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.spacing_mut().interact_size.y = 20.0;
            ui.label(RichText::new(name).font(din(14.0)).color(if col.is_empty() { MUTED() } else { TEXT() }));
            if !col.is_empty() {
                ui.label(RichText::new(col.len().to_string()).font(din(14.0)).color(MUTED()));
            }
        });
        let (l, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 2.0), Sense::hover());
        ui.painter().rect_filled(l, SMALL, if col.is_empty() { LINE() } else { alpha(status_color(st), 0.7) });
        ui.add_space(TIGHT);
        for t in col.iter().rev().take(30) {
            self.board_card(ui, pid, t);
            ui.add_space(TIGHT);
        }
        if col.len() > 30 {
            muted(ui, format!("+{} older", col.len() - 30), 11.5);
        }
    }
    /// a card is open: the board becomes a list on the left, the task has the rest of the page (in a narrow window all of it)
    pub(super) fn board_split(&mut self, ui: &mut egui::Ui, pid: &str) -> bool {
        let Some(p) = self.proj_rc(pid) else { return false };
        let tasks = p["board"].as_array().cloned().unwrap_or_default();
        let Some(t) = self.pj.board_sel.clone().and_then(|id| tasks.iter().find(|t| t["id"] == json!(id)).cloned()) else { return false };
        let area = ui.available_rect_before_wrap().shrink2(egui::vec2(16.0, 0.0));
        let task = |me: &mut Self, ui: &mut egui::Ui, right: egui::Rect| {
            ui.painter().rect_filled(right, BOX, BG2());
            ui.scope_builder(egui::UiBuilder::new().max_rect(right.shrink2(egui::vec2(16.0, 12.0))), |ui| {
                egui::ScrollArea::vertical().id_salt(("board-task", pid, str_of(&t, "id"))).auto_shrink([false, false]).show(ui, |ui| {
                    ui.set_width(ui.available_width() - 10.0);
                    me.board_detail(ui, pid, &t);
                });
            });
        };
        if area.width() < 720.0 {
            task(self, ui, egui::Rect::from_min_max(egui::pos2(area.left(), area.top() + 4.0), egui::pos2(area.right(), area.bottom() - 6.0)));
            return true;
        }
        let lw = (area.width() * 0.3).clamp(230.0, 320.0);
        let left = egui::Rect::from_min_max(area.min, egui::pos2(area.left() + lw, area.bottom()));
        let right = egui::Rect::from_min_max(egui::pos2(left.right() + 14.0, area.top() + 4.0), egui::pos2(area.right(), area.bottom() - 6.0));
        let r = ui.scope_builder(egui::UiBuilder::new().max_rect(left), |ui| {
            egui::ScrollArea::vertical().id_salt(("board-list", pid)).auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(lw - 12.0);
                ui.add_space(TIGHT);
                for (name, sts) in COLUMNS.iter() {
                    let col: Vec<&Value> = tasks.iter().filter(|t| sts.contains(&str_of(t, "status"))).collect();
                    if !col.is_empty() {
                        self.board_group(ui, pid, name, sts[0], &col);
                        ui.add_space(GAP);
                    }
                }
            });
        });
        probe("board:columns", &r.response);
        task(self, ui, right);
        true
    }

    fn board_card(&mut self, ui: &mut egui::Ui, pid: &str, t: &Value) {
        let id = str_of(t, "id").to_string();
        let on = self.pj.board_sel.as_deref() == Some(id.as_str());
        let st = str_of(t, "status");
        // a sub-agent of this task waits for the owner's approval
        let subs: Vec<String> = t["subs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let waiting = self.waiting_for(pid).iter().filter(|w| subs.contains(&w.sub) || w.board.as_deref() == Some(id.as_str())).count();
        let r = Frame::new()
            .fill(if on { SELECTED() } else if waiting > 0 { alpha(WAIT(), 0.10) } else { BG2() })
            .corner_radius(BOX)
            .inner_margin(pad(PAD, GAP))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = TIGHT;
                ui.spacing_mut().interact_size.y = 18.0;
                ui.add(egui::Label::new(RichText::new(short(str_of(t, "title"), 70)).font(sans(13.5)).color(TEXT())).wrap().selectable(false));
                let mut line = format!("{}, {}", id, str_of(t, "kind"));
                if matches!(st, "queued" | "failed" | "refused") {
                    line = format!("{}, {}", line, st);
                }
                ui.add(egui::Label::new(RichText::new(line).font(din(12.5)).color(if matches!(st, "failed" | "refused") { BAD() } else { MUTED() })).truncate().selectable(false));
                if t["owner"].is_object() {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = TIGHT;
                        ui.label(RichText::new(str_of(&t["owner"], "role")).font(din(12.5)).color(TEXT()));
                        badge(ui, str_of(&t["owner"]["model"], "provider"));
                        ui.add(egui::Label::new(RichText::new(str_of(&t["owner"], "modelLabel")).font(sans(11.5)).color(MUTED())).truncate().selectable(false));
                    });
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = TIGHT;
                    if waiting > 0 {
                        let c = chip(ui, "waiting for you", Some(WAIT()));
                        probe(&format!("card:{}:waiting", id), &c);
                    }
                    if let Some(r) = t["tests"].as_array().and_then(|a| a.last()) {
                        let pass = r["pass"] == json!(true);
                        chip(ui, if pass { "tests passed" } else if r["timedOut"] == json!(true) { "tests timed out" } else { "tests failed" }, Some(if pass { OK() } else { BAD() }));
                    }
                    if t["untested"].is_object() {
                        chip(ui, "signed off untested", Some(BAD()));
                    }
                    if t["unjudged"].is_object() {
                        chip(ui, "signed off unjudged", Some(BAD()));
                    }
                    match t["reportStatus"].as_str() {
                        Some("incomplete") => {
                            chip(ui, "report incomplete", Some(BAD()));
                        }
                        Some("complete") => {
                            chip(ui, "report complete", Some(OK()));
                        }
                        _ => {}
                    }
                    if let Some(v) = t["verdicts"].as_array().and_then(|a| a.last()) {
                        let vv = str_of(v, "verdict");
                        chip(ui, verdict_word(vv), Some(if vv == "APPROVE" { OK() } else { BAD() }));
                    }
                    // hidden checks (holdout.rs): n of m on the latest run, or why they are not there yet
                    if t["holdout"]["required"] == json!(true) {
                        let h = &t["holdout"];
                        let c = match (h["accept"].is_object(), h["runs"].as_array().and_then(|a| a.last())) {
                            (true, _) => chip(ui, "checks accepted by architect", Some(WARN())),
                            (_, Some(r)) => chip(ui, &format!("checks {}/{}", r["passed"].as_u64().unwrap_or(0), r["total"].as_u64().unwrap_or(0)), Some(if r["ok"] == json!(true) { OK() } else { BAD() })),
                            _ => chip(ui, &format!("checks: {}", str_of(h, "status")), None),
                        };
                        probe(&format!("card:{}:holdout", id), &c);
                    }
                    if let Some(n) = t["queueBounces"].as_u64().filter(|n| *n > 0) {
                        chip(ui, &format!("bounced {}x", n), Some(BAD()));
                    }
                    if t["reassigned"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
                        chip(ui, "reassigned by owner", Some(ACCENT()));
                    }
                    let ne = t["escalations"].as_array().map(|a| a.len()).unwrap_or(0);
                    if ne > 0 {
                        chip(ui, &plural(ne, "escalation"), Some(WARN()));
                    }
                    let nn = t["notes"].as_array().map(|a| a.len()).unwrap_or(0);
                    if nn > 0 {
                        chip(ui, &plural(nn, "owner note"), Some(ACCENT()));
                    }
                });
            });
        let resp = ui.interact(r.response.rect, egui::Id::new(("boardcard", pid, &id)), Sense::click());
        probe(&format!("card:{}", id), &resp);
        if self.scroll_probe.as_deref() == Some(format!("card:{}", id).as_str()) {
            self.scroll_probe = None;
            resp.scroll_to_me(Some(Align::Center));
        }
        if resp.hovered() && !on {
            ui.painter().rect_filled(r.response.rect, BOX, hit_hover());
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if resp.clicked() {
            self.pj.board_sel = if on { None } else { Some(id.clone()) };
            self.pj.board_note.clear();
        }
    }

    fn board_detail(&mut self, ui: &mut egui::Ui, pid: &str, t: &Value) {
        let id = str_of(t, "id").to_string();
        let st = str_of(t, "status");
        let r = ui.scope(|ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                chip(ui, st, Some(status_color(st)));
                ui.label(RichText::new(format!("{}, {}", id, str_of(t, "kind"))).font(din(13.5)).color(MUTED()));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_button(ui, true, ic::CLOSE, false, "Close (Esc)");
                    probe("board:close", &b);
                    if b.clicked() {
                        self.pj.board_sel = None;
                    }
                });
            });
            ui.add(egui::Label::new(RichText::new(str_of(t, "title")).font(display(19.0)).color(TEXT())).wrap());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = TIGHT;
                // (each piece goes to the next line as a whole: one that broke in its middle would lie on the line above, which the badge makes higher)
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                if t["owner"].is_object() {
                    ui.label(RichText::new("Owner").font(sans(11.5)).color(MUTED()));
                    ui.label(RichText::new(str_of(&t["owner"], "role")).font(bold(12.0)).color(TEXT()));
                    badge(ui, str_of(&t["owner"]["model"], "provider"));
                    ui.label(RichText::new(str_of(&t["owner"], "modelLabel")).font(sans(12.0)).color(TEXT()));
                    ui.add_space(TIGHT);
                }
                ui.label(RichText::new(format!("added by the {} {}", str_of(t, "by"), ago(t["created"].as_u64().unwrap_or(0)))).font(sans(11.5)).color(MUTED()));
                let ms = t["cost"]["ms"].as_u64().unwrap_or(0);
                let tok = t["cost"]["tokens"].as_u64().unwrap_or(0);
                if ms > 0 || tok > 0 {
                    ui.label(RichText::new(format!("took {}, {} tokens", dur(ms), crate::util::group(tok))).font(sans(11.5)).color(MUTED()));
                }
            });
            ui.add_space(TIGHT);
            let sec = |ui: &mut egui::Ui, h: &str| {
                ui.add_space(GAP);
                ui.label(RichText::new(h).font(din(14.0)).color(TEXT()));
            };
            if t["holdout"]["required"] == json!(true) || t["status"] == json!("refused") || t["reassigned"].is_array() {
                self.board_extras(ui, pid, t);
            }
            sec(ui, "Definition of done");
            if str_of(t, "done").trim().is_empty() {
                muted(ui, "None written for this task (the role's contract still applies).", 12.0);
            } else {
                ui.add(egui::Label::new(RichText::new(str_of(t, "done")).font(sans(12.5)).color(TEXT())).wrap());
            }
            sec(ui, "Brief");
            if str_of(t, "brief").trim().is_empty() {
                muted(ui, "No brief yet.", 12.0);
            } else {
                code_block(ui, str_of(t, "brief"), 140.0, &[]);
            }
            sec(ui, "Report");
            match t["reportStatus"].as_str() {
                Some("incomplete") => {
                    let miss = t["missing"].as_array().map(|a| a.iter().map(|x| x.as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join(", ")).unwrap_or_default();
                    notice(ui, "error", Some("Incomplete report"), &format!("Still missing after one reminder: {}. The architect was told (escalation).", miss), &[]);
                }
                Some("complete") => {
                    let asked = t["checks"].as_array().map(|a| a.iter().any(|c| c["asked"] == json!(true))).unwrap_or(false);
                    muted(ui, if asked { "All required parts present (after one reminder)." } else { "All required parts present." }, 11.5);
                }
                Some(o) => {
                    muted(ui, o, 11.5);
                }
                None => {}
            }
            if str_of(t, "report").trim().is_empty() {
                muted(ui, "No report yet.", 12.0);
            } else {
                code_block(ui, str_of(t, "report"), 320.0, &[]);
            }
            if t["diff"].is_object() {
                sec(ui, "Diff");
                ui.horizontal_wrapped(|ui| {
                    if let Some(b) = t["diff"]["branch"].as_str() {
                        ui.label(RichText::new(format!("branch {}", b)).font(mono(11.5)).color(TEXT()));
                    }
                    let files: Vec<String> = t["diff"]["files"].as_array().map(|a| a.iter().map(|f| if f.is_string() { f.as_str().unwrap_or("").to_string() } else { str_of(f, "path").to_string() }).collect()).unwrap_or_default();
                    ui.label(RichText::new(if files.is_empty() { "no files".to_string() } else { files.join(", ") }).font(mono(11.5)).color(MUTED()));
                    if let Some(sub) = t["diff"]["sub"].as_str().map(String::from) {
                        let b = button(ui, true, "Open diff");
                        probe("board:opendiff", &b);
                        if b.clicked() {
                            self.select(&sub);
                        }
                    }
                });
            }
            // the owner's test command, run by Vabrik (run_tests): every run on this task, the latest output
            let runs = t["tests"].as_array().cloned().unwrap_or_default();
            let has_cmd = self.proj(pid).map(|p| p["tests"]["cmd"].as_str().map(|c| !c.trim().is_empty()).unwrap_or(false)).unwrap_or(false);
            sec(ui, "Tests");
            if t["untested"].is_object() {
                let u = &t["untested"];
                let r = ui.scope(|ui| notice(ui, "error", Some("Signed off WITHOUT passing tests."), &format!("Why: {}. The {}'s reason: {}", str_of(u, "why"), str_of(u, "by"), str_of(u, "reason")), &[])).response;
                self.probe_scroll("board:untested", &r, Align::Center);
            }
            if t["unjudged"].is_object() {
                let u = &t["unjudged"];
                ui.scope(|ui| notice(ui, "error", Some("Signed off without a judge's yes."), &format!("Why: {}. The {}'s reason: {}", str_of(u, "why"), str_of(u, "by"), str_of(u, "reason")), &[]));
            }
            if runs.is_empty() {
                muted(ui, if has_cmd { "Not run on this task yet." } else { "This project has no test command (set it on the Team tab)." }, 12.0);
            }
            for (i, r) in runs.iter().rev().take(6).enumerate() {
                let pass = r["pass"] == json!(true);
                let row = ui
                    .horizontal(|ui| {
                        chip(ui, if pass { "passed" } else if r["timedOut"] == json!(true) { "timed out" } else { "failed" }, Some(if pass { OK() } else { BAD() }));
                        ui.label(RichText::new(format!("exit {}, {:.1} s, by the {}{}, {}", r["exit"].as_i64().map(|c| c.to_string()).unwrap_or_else(|| "none".into()), r["ms"].as_u64().unwrap_or(0) as f64 / 1000.0, str_of(r, "by"), r["sub"].as_str().map(|s| format!(" ({})", s)).unwrap_or_default(), ago(r["at"].as_u64().unwrap_or(0)))).font(sans(11.5)).color(MUTED()));
                    })
                    .response;
                if i == 0 {
                    ui.label(RichText::new(format!("{}   in {}", str_of(r, "cmd"), str_of(r, "cwd"))).font(mono(11.0)).color(MUTED()));
                    let o = ui.scope(|ui| code_block(ui, str_of(r, "output"), 160.0, &[])).response;
                    self.probe_scroll("board:tests", &row.union(o), Align::Center);
                }
            }
            let subs: Vec<String> = t["subs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if !subs.is_empty() {
                sec(ui, "Sub-agents");
                ui.horizontal_wrapped(|ui| {
                    for s in subs.iter().rev().take(12) {
                        if ui.add(egui::Button::new(RichText::new(s).font(mono(11.5)).color(ACCENT())).frame(false)).on_hover_text("Open this sub-agent").clicked() {
                            self.select(s);
                        }
                    }
                });
            }
            let verdicts = t["verdicts"].as_array().cloned().unwrap_or_default();
            if !verdicts.is_empty() {
                sec(ui, "Verdicts");
                for v in &verdicts {
                    ui.horizontal(|ui| {
                        let vv = str_of(v, "verdict");
                        chip(ui, verdict_word(vv), Some(if vv == "APPROVE" { OK() } else { BAD() }));
                        ui.label(RichText::new(format!("{} on {} ({})", str_of(v, "role"), str_of(v, "modelLabel"), str_of(v, "by"))).font(sans(12.0)).color(MUTED()));
                    });
                }
            }
            let escs: Vec<String> = t["escalations"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            if !escs.is_empty() {
                sec(ui, "Escalations");
                let all = self.proj(pid).and_then(|p| p["escalations"].as_array().cloned()).unwrap_or_default();
                for e in &escs {
                    let x = all.iter().find(|x| x["id"] == json!(e)).cloned().unwrap_or(json!({}));
                    ui.horizontal(|ui| {
                        chip(ui, str_of(&x, "kind"), Some(WARN()));
                        ui.label(RichText::new(e).font(mono(11.5)).color(MUTED()));
                        ui.add(egui::Label::new(RichText::new(short(str_of(&x, "text"), 220)).font(sans(12.0)).color(TEXT())).truncate());
                    });
                    if !x["answer"].is_null() {
                        ui.add(egui::Label::new(RichText::new(format!("  Architect: {}", short(str_of(&x["answer"], "text"), 300))).font(sans(12.0)).color(OK())).wrap());
                    }
                }
            }
            let hist = t["history"].as_array().cloned().unwrap_or_default();
            if !hist.is_empty() {
                sec(ui, "History");
                for h in hist.iter().rev().take(12) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(ago(h["at"].as_u64().unwrap_or(0))).font(sans(11.0)).color(MUTED()));
                        ui.label(RichText::new(str_of(h, "by")).font(bold(11.5)).color(if h["by"] == json!("owner") { ACCENT() } else { MUTED() }));
                        ui.add(egui::Label::new(RichText::new(str_of(h, "what")).font(sans(11.5)).color(TEXT())).truncate());
                    });
                }
            }
            sec(ui, "Your notes for the architect");
            for n in t["notes"].as_array().cloned().unwrap_or_default() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ago(n["at"].as_u64().unwrap_or(0))).font(sans(11.0)).color(MUTED()));
                    ui.add(egui::Label::new(RichText::new(str_of(&n, "text")).font(sans(12.5)).color(TEXT())).wrap());
                });
            }
            let te = ui.add(TextEdit::multiline(&mut self.pj.board_note).desired_rows(2).desired_width(f32::INFINITY).hint_text("A note on this task: the architect reads it in its next turn's board digest"));
            probe("board:notebox", &te);
            if self.scroll_probe.as_deref() == Some("board:notebox") {
                self.scroll_probe = None;
                te.scroll_to_me(Some(Align::Center));
            }
            let busy = self.pj.busy.contains(pid);
            let b = primary(ui, !busy && !self.pj.board_note.trim().is_empty(), "Add note");
            probe("board:addnote", &b);
            if b.clicked() {
                let (p2, t2, n2) = (pid.to_string(), id.clone(), self.pj.board_note.clone());
                self.pj.busy.insert(pid.to_string());
                self.op(Op::Proj(POp::Board { pid: pid.to_string(), what: "note" }), move |be| be.board_owner_note(&p2, &t2, &n2));
            }
        });
        probe("board:detail", &r.response);
        if self.scroll_probe.as_deref() == Some("board:detail") {
            self.scroll_probe = None;
            r.response.scroll_to_me(Some(Align::Min));
        }
    }

    // ---------------------------------------------------------------- Memory tab
    pub(super) fn memory_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        section(ui, "Project brief", "Goals, conventions and don'ts for this project. It goes into the standing instructions of every role: the architect, the dispatcher and every sub-agent, and comes back after a conversation is summarised. Only you change it; the architect can propose changes below.");
        ui.add_space(TIGHT);
        let saved = str_of(p, "brief").to_string();
        let mut draft = self.pj.brief_draft.get(&pid).cloned().unwrap_or_else(|| saved.clone());
        let te = ui.add(TextEdit::multiline(&mut draft).desired_rows(8).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace).hint_text("Goals:\n- ...\nConventions:\n- ...\nDon'ts:\n- ..."));
        probe("mem:brief", &te);
        if te.changed() {
            self.pj.brief_draft.insert(pid.clone(), draft.clone());
        }
        let dirty = draft.trim() != saved.trim();
        ui.horizontal(|ui| {
            let b = primary(ui, dirty && !self.pj.busy.contains(&pid), "Save brief");
            probe("mem:save", &b);
            if b.clicked() {
                let (p2, d2) = (pid.clone(), draft.clone());
                self.pj.busy.insert(pid.clone());
                self.op(Op::Proj(POp::Board { pid: pid.clone(), what: "brief" }), move |be| be.project_brief_set(&p2, &d2));
            }
            if dirty && button(ui, true, "Undo changes").clicked() {
                self.pj.brief_draft.remove(&pid);
            }
            if let Some(u) = p["briefUpdated"].as_u64() {
                muted(ui, format!("saved {}", ago(u)), 11.0);
            }
        });
        ui.add_space(GAP);
        self.project_rules(ui, &pid);
        self.known_facts(ui, &pid);
        // the architect's proposals: open ones first, each a card with Accept / Reject
        let props = p["briefProposals"].as_array().cloned().unwrap_or_default();
        heading(ui, "Brief changes proposed by the architect");
        if props.is_empty() {
            muted(ui, "None. The architect proposes changes with propose_brief; nothing changes until you accept one.", 12.0);
        }
        let mut order: Vec<&Value> = props.iter().filter(|x| x["status"] == json!("open")).collect();
        order.extend(props.iter().rev().filter(|x| x["status"] != json!("open")).take(10));
        for (i, x) in order.iter().enumerate() {
            let open = x["status"] == json!("open");
            let xid = str_of(x, "id").to_string();
            let r = if open { card_edge(WAIT()) } else { card() }.show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    chip(ui, if open { "waiting for you" } else { str_of(x, "status") }, Some(match str_of(x, "status") {
                        "open" => WAIT(),
                        "accepted" => OK(),
                        _ => MUTED(),
                    }));
                    ui.label(RichText::new(&xid).font(mono(11.5)).color(MUTED()));
                    ui.label(RichText::new(format!("from the {} {}", str_of(x, "by"), ago(x["at"].as_u64().unwrap_or(0)))).font(sans(11.5)).color(MUTED()));
                });
                if !str_of(x, "reason").is_empty() {
                    ui.add(egui::Label::new(RichText::new(format!("Why: {}", str_of(x, "reason"))).font(sans(12.5)).color(TEXT())).wrap());
                }
                ui.label(RichText::new("Proposed brief").font(bold(12.0)).color(TEXT()));
                code_block(ui, str_of(x, "text"), 100.0, &[]);
                if open {
                    // what changes: lines removed and added against the current brief
                    let cur: Vec<&str> = saved.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                    let new: Vec<&str> = str_of(x, "text").lines().map(str::trim).filter(|l| !l.is_empty()).collect();
                    let mut lines: Vec<(char, String)> = cur.iter().filter(|l| !new.contains(l)).map(|l| ('-', l.to_string())).collect();
                    lines.extend(new.iter().filter(|l| !cur.contains(l)).map(|l| ('+', l.to_string())));
                    if !lines.is_empty() {
                        ui.label(RichText::new("Changes against the current brief").font(bold(12.0)).color(TEXT()));
                        diff_block(ui, &lines, 120.0);
                    }
                    ui.horizontal(|ui| {
                        let busy = self.pj.busy.contains(&pid);
                        let a = primary(ui, !busy, "Accept");
                        self.probe_scroll(&format!("prop:{}:accept", i), &a, Align::Max);
                        let rj = danger(ui, !busy, "Reject");
                        probe(&format!("prop:{}:reject", i), &rj);
                        for (resp, acc) in [(a, true), (rj, false)] {
                            if resp.clicked() {
                                let (p2, x2) = (pid.clone(), xid.clone());
                                self.pj.busy.insert(pid.clone());
                                self.op(Op::Proj(POp::Board { pid: pid.clone(), what: if acc { "accept" } else { "reject" } }), move |be| be.brief_proposal_decide(&p2, &x2, acc));
                            }
                        }
                    });
                }
            });
            if i == 0 {
                self.probe_scroll("prop:first", &r.response, Align::Min);
            }
            ui.add_space(TIGHT);
        }
        ui.add_space(GAP);
        section(ui, "Decisions log", "What the architect decided and why (decision_log). Every role sees the latest decisions with the brief.");
        let ds = p["decisions"].as_array().cloned().unwrap_or_default();
        if ds.is_empty() {
            muted(ui, "No decisions logged yet.", 12.0);
        }
        let r = ui
            .vertical(|ui| {
                for d in ds.iter().rev().take(60) {
                    card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(str_of(d, "id")).font(mono(11.0)).color(MUTED()));
                            if let Some(t) = d["task"].as_str() {
                                chip(ui, t, Some(ACCENT()));
                            }
                            ui.label(RichText::new(format!("{} ({}) {}", str_of(d, "by"), str_of(d, "modelLabel"), ago(d["at"].as_u64().unwrap_or(0)))).font(sans(11.0)).color(MUTED()));
                        });
                        ui.add(egui::Label::new(RichText::new(str_of(d, "decision")).font(bold(12.5)).color(TEXT())).wrap());
                        ui.add(egui::Label::new(RichText::new(format!("because {}", str_of(d, "reason"))).font(sans(12.0)).color(MUTED())).wrap());
                    });
                    ui.add_space(HAIR);
                }
            })
            .response;
        self.probe_scroll("mem:decisions", &r, Align::Min);
    }

    // ---------------------------------------------------------------- contracts (Team tab, under the roster)
    pub(super) fn contracts_section(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let roster = p["roster"].as_array().cloned().unwrap_or_default();
        if roster.is_empty() {
            return;
        }
        let written = roster.iter().filter(|r| p["contracts"].get(str_of(r, "name").to_lowercase()).map(|c| c.is_object()).unwrap_or(false)).count();
        let open_key = egui::Id::new(("contracts-open", &pid));
        let mut open = ui.ctx().data(|d| d.get_temp::<bool>(open_key)).unwrap_or(false);
        let hb = ui
            .horizontal(|ui| {
                let b = quiet(ui, |ui| ui.add(egui::Button::new((RichText::new(if open { ic::DOWN } else { ic::RIGHT }.to_string()).font(icons(11.0)).color(MUTED()), RichText::new(format!("Role contracts ({} of {} written)", written, roster.len())).font(din(14.0)).color(TEXT())))));
                about(ui, "What \"done\" means for each role, and what its report must contain. The architect writes them, you can edit them.");
                b
            })
            .inner;
        self.probe_scroll("contracts:toggle", &hb, Align::Min);
        if hb.clicked() {
            open = !open;
            ui.ctx().data_mut(|d| d.insert_temp(open_key, open));
        }
        if !open {
            return;
        }
        for (i, r) in roster.iter().enumerate() {
            let name = str_of(r, "name").to_string();
            let key = (pid.clone(), name.to_lowercase());
            let c = p["contracts"].get(name.to_lowercase()).cloned().filter(|c| c.is_object());
            let def = crate::board::default_contract(r);
            let (mut done, mut parts) = self.pj.contract_drafts.get(&key).cloned().unwrap_or_else(|| {
                let src = c.clone().unwrap_or_else(|| def.clone());
                (str_of(&src, "done").to_string(), src["parts"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" | ")).unwrap_or_default())
            });
            let fr = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&name).font(bold(12.5)).color(TEXT()));
                    match &c {
                        Some(c) => chip(ui, &format!("by {}", str_of(c, "by")), Some(OK())),
                        None => chip(ui, "not written yet (defaults shown)", Some(WARN())),
                    };
                    if crate::board::is_code_role(r) {
                        chip(ui, "code role", Some(ACCENT()));
                    }
                });
                ui.label(RichText::new("Done means").font(sans(11.5)).color(MUTED()));
                let a = ui.add(TextEdit::multiline(&mut done).desired_rows(3).desired_width(f32::INFINITY));
                probe(&format!("contract:{}:done", i), &a);
                ui.label(RichText::new("Required report parts (separated by |)").font(sans(11.5)).color(MUTED()));
                let b = ui.add(TextEdit::singleline(&mut parts).desired_width(f32::INFINITY));
                probe(&format!("contract:{}:parts", i), &b);
                if a.changed() || b.changed() {
                    self.pj.contract_drafts.insert(key.clone(), (done.clone(), parts.clone()));
                }
                ui.horizontal(|ui| {
                    let dirty = self.pj.contract_drafts.contains_key(&key) || c.is_none();
                    let s = primary(ui, dirty && !self.pj.busy.contains(&pid), if c.is_none() { "Save as contract" } else { "Save contract" });
                    self.probe_scroll(&format!("contract:{}:save", i), &s, Align::Center);
                    if s.clicked() {
                        let (p2, n2, d2) = (pid.clone(), name.clone(), done.clone());
                        let pv: Vec<String> = parts.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
                        self.pj.busy.insert(pid.clone());
                        self.pj.contract_sent = Some((key.clone(), (done.clone(), parts.clone())));
                        self.op(Op::Proj(POp::Board { pid: pid.clone(), what: "contract" }), move |be| be.project_contract_set(&p2, &n2, &d2, &pv));
                    }
                    if button(ui, true, "Fill defaults").on_hover_text("The defaults for this kind of role (code roles: real build, listed in the build, nothing commented out, everything wired)").clicked() {
                        let dp = def["parts"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" | ")).unwrap_or_default();
                        self.pj.contract_drafts.insert(key.clone(), (str_of(&def, "done").to_string(), dp));
                    }
                    if self.pj.contract_drafts.contains_key(&key) && button(ui, true, "Undo").clicked() {
                        self.pj.contract_drafts.remove(&key);
                    }
                });
            });
            if i == 0 {
                probe("contract:first", &fr.response);
            }
            ui.add_space(HAIR);
        }
    }
}

