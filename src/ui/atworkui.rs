// Which models are at work, over all projects and chats, and what came back that the owner has not read. In the sidebar
// under "For you" (always on screen), and in full on the "For you" page. The facts come with the session list (atwork.rs).
use super::homeui::{item, took};
use super::theme::*;
use super::uitest::probe;
use super::App;
use crate::util::{ago, now_ms, str_of};
use eframe::egui::{self, Align2, Color32, Sense};
use serde_json::{json, Value};

/// one model that works or waits
#[derive(Clone)]
pub struct AtWork {
    /// the page a click opens: a chat, or a sub-agent
    pub page: String,
    pub model: String,
    pub provider: String,
    /// "The builder", or the chat's title
    pub who: String,
    pub place: String,
    pub since: u64,
    /// waiting (for the owner) | working | team (waits for its team) | queued
    pub state: &'static str,
    /// it has a Stop of its own
    pub stops: bool,
}
impl AtWork {
    fn time(&self) -> String {
        match self.state {
            "waiting" => "for you".into(),
            "team" => "team".into(),
            "queued" => "queued".into(),
            "paused" => "paused".into(),
            _ if self.since > 0 => took(now_ms().saturating_sub(self.since)),
            _ => String::new(),
        }
    }
    fn col(&self) -> Color32 {
        match self.state {
            "waiting" => WAIT(),
            "working" => ACCENT(),
            _ => MUTED(),
        }
    }
    fn said(&self) -> String {
        let s = match self.state {
            "waiting" => "waits for you",
            "team" => "waits for its team",
            "queued" => "is queued",
            "paused" => "is paused",
            _ => "is at work",
        };
        format!("{} {}: {}{}", self.model, s, self.who, if self.place.is_empty() { String::new() } else { format!(", {}", self.place) })
    }
}

/// what a chat left behind that the owner has not dealt with
pub struct News {
    pub dot: &'static str,
    pub line: String,
    pub col: Color32,
    /// not opened yet (a question that was read stays noted, quietly)
    pub fresh: bool,
}
pub fn news(r: &Value) -> Option<News> {
    let u = &r["unread"];
    if !u.is_object() || !r["run"].is_null() {
        return None;
    }
    let fresh = u["seen"] != json!(true);
    let text = str_of(u, "text");
    Some(match str_of(u, "kind") {
        "question" => News { dot: if fresh { "waiting" } else { "idle" }, line: format!("Asks: {}", text), col: if fresh { WAIT() } else { MUTED() }, fresh },
        "failed" => News { dot: "error", line: if u["early"] == json!(true) { format!("Stopped early: {}", text) } else if text.is_empty() { "Failed".into() } else { format!("Failed: {}", text) }, col: BAD(), fresh },
        _ => News { dot: "new", line: "New reply".into(), col: OK(), fresh },
    })
}
fn place_of(r: &Value) -> String {
    if r["projectName"].is_string() { str_of(r, "projectName").to_string() } else { str_of(r, "folder").to_string() }
}

/// every model at work: what waits for the owner first, then the ones that have worked the longest
pub fn collect(sessions: &[Value], local: &str, paused: impl Fn(&str) -> bool) -> Vec<AtWork> {
    let mut out = vec![];
    for r in sessions {
        let place = place_of(r);
        let own = r["project"].is_string();
        let held = r["project"].as_str().is_some_and(&paused);
        let run = &r["run"];
        if run.is_object() {
            let state = match str_of(run, "state") {
                "waiting" => "waiting",
                "team" if held => "paused",
                "team" => "team",
                _ => "working",
            };
            let m = str_of(run, "label");
            out.push(AtWork {
                page: str_of(r, "id").into(),
                model: if m.is_empty() { "A model".into() } else { m.into() },
                provider: str_of(run, "provider").into(),
                who: if own { "Architect".into() } else { str_of(r, "title").into() },
                place: place.clone(),
                since: run["since"].as_u64().unwrap_or(0),
                state,
                stops: true,
            });
        } else if r["kind"] == json!("chain") && matches!(str_of(r, "status"), "working" | "queued") {
            out.push(AtWork {
                page: str_of(r, "id").into(),
                model: if local.is_empty() { "The local model".into() } else { local.into() },
                provider: "local".into(),
                who: str_of(r, "title").into(),
                place: place.clone(),
                since: 0,
                state: "working",
                stops: true,
            });
        }
        for s in r["subs"].as_array().into_iter().flatten() {
            let state = match str_of(s, "status") {
                "waiting" => "waiting",
                "working" => "working",
                "queued" if held => "paused",
                "queued" => "queued",
                _ => continue,
            };
            out.push(AtWork {
                page: str_of(s, "id").into(),
                model: str_of(s, "modelLabel").into(),
                provider: str_of(&s["model"], "provider").into(),
                who: str_of(s, "role").into(),
                place: place.clone(),
                since: s["started"].as_u64().unwrap_or(0),
                state,
                stops: false,
            });
        }
    }
    let rank = |s: &str| match s {
        "waiting" => 0,
        "working" => 1,
        "team" => 2,
        _ => 3,
    };
    out.sort_by_key(|a| (rank(a.state), if a.since == 0 { u64::MAX } else { a.since }));
    out
}

const SHOWN: usize = 5;

impl App {
    pub(super) fn at_work(&self) -> Vec<AtWork> {
        let local = self.cards.iter().find(|c| self.model["cardId"] == c["id"]).map(|c| str_of(c, "label").to_string()).unwrap_or_default();
        collect(&self.sessions, &local, |p| self.paused(p))
    }
    /// chats whose last reply ends with a question the owner has not seen
    pub(super) fn questions(&self) -> Vec<&Value> {
        self.sessions.iter().filter(|r| r["archived"] != json!(true) && r["unread"]["kind"] == json!("question") && news(r).is_some_and(|n| n.fresh)).collect()
    }
    /// chats with something the owner has not read: questions first
    pub(super) fn unread_rows(&self) -> Vec<Value> {
        let mut v: Vec<Value> = self.sessions.iter().filter(|r| r["archived"] != json!(true) && news(r).is_some_and(|n| n.fresh)).cloned().collect();
        v.sort_by_key(|r| match str_of(&r["unread"], "kind") {
            "question" => 0,
            "failed" => 1,
            _ => 2,
        });
        v
    }
    /// replies (and failures) the owner has not read; a question counts as waiting
    pub(super) fn new_replies(&self) -> usize {
        self.unread_rows().iter().filter(|r| r["unread"]["kind"] != json!("question")).count() + self.checkins()
    }
    /// of one project's chats: (questions, finished replies, failures) the owner has not seen
    pub(super) fn project_news(&self, pid: &str) -> (usize, usize, usize) {
        let mut n = (0, 0, 0);
        for r in self.sessions.iter().filter(|r| r["project"] == json!(pid) && r["archived"] != json!(true) && news(r).is_some_and(|n| n.fresh)) {
            match str_of(&r["unread"], "kind") {
                "question" => n.0 += 1,
                "failed" => n.2 += 1,
                _ => n.1 += 1,
            }
        }
        n
    }

    /// the sidebar's list: one line for each model at work, whatever page is open. It keeps its height while the pointer is
    /// over the sidebar, so that nothing below it moves away from a click.
    pub(super) fn work_panel(&mut self, ui: &mut egui::Ui) {
        // (what waits for the owner stands under "For you" already)
        let list: Vec<AtWork> = self.at_work().into_iter().filter(|a| a.state != "waiting").collect();
        let busy = list.iter().filter(|a| !matches!(a.state, "queued" | "paused")).count();
        if list.is_empty() {
            self.work_rows = 0;
            self.jobs_side(ui);
            return;
        }
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), Sense::click());
        probe("atwork", &resp);
        // (nobody is at work where all of them wait or rest)
        let head = match busy {
            0 if list.iter().all(|a| a.state == "paused") => "Paused".to_string(),
            0 => "Waiting in line".to_string(),
            n => format!("{} at work", plural(n, "model")),
        };
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &head));
        row_bg(ui, rect, &resp, false);
        ui.painter().text(egui::pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, &head, bold(13.0), if busy > 0 { ACCENT() } else { MUTED() });
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Every model at work, from all projects").clicked() {
            self.desk.inbox = !self.desk.inbox;
        }
        let side = egui::Rect::from_min_max(egui::pos2(0.0, rect.bottom()), egui::pos2(rect.right() + 12.0, f32::INFINITY));
        let over = ui.ctx().pointer_latest_pos().is_some_and(|p| side.contains(p));
        // very low windows keep room for the projects and the chats
        let most = if ui.ctx().content_rect().height() < 560.0 { 2 } else { SHOWN };
        let want = list.len().min(most + 1);
        if !over || want > self.work_rows && self.work_rows == 0 {
            self.work_rows = want;
        }
        let rows = self.work_rows;
        let mut go = None;
        for i in 0..rows {
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 23.0), Sense::click());
            // the last place says how many more there are
            if i + 1 == rows && list.len() > rows {
                probe("atwork:more", &resp);
                let t = format!("and {} more", list.len() - i);
                ui.painter().text(egui::pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, &t, sans(12.0), if resp.hovered() { TEXT() } else { MUTED() });
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.desk.inbox = true;
                }
                continue;
            }
            let Some(a) = list.get(i) else { continue };
            probe(&format!("atwork:{}", a.page), &resp);
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, a.said()));
            row_bg(ui, rect, &resp, !self.desk.inbox && self.cur.as_deref() == Some(a.page.as_str()));
            let p = ui.painter();
            let y = rect.center().y;
            let g = p.layout_no_wrap(a.time(), din(11.5), a.col());
            let right = rect.right() - 8.0 - g.size().x;
            p.galley(egui::pos2(right, y - g.size().y / 2.0), g, a.col());
            let x = rect.left() + 10.0;
            let g = one_line(p, &a.model, bold(12.5), TEXT(), (right - x) * 0.62);
            let w = g.size().x;
            p.galley(egui::pos2(x, y - g.size().y / 2.0), g, TEXT());
            let g = one_line(p, &a.who, sans(12.0), MUTED(), right - x - w - 14.0);
            p.galley(egui::pos2(x + w + 7.0, y - g.size().y / 2.0), g, MUTED());
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(a.said()).clicked() {
                go = Some(a.page.clone());
            }
        }
        self.jobs_side(ui);
        if let Some(g) = go {
            self.select(&g);
        }
    }

    /// on the For you page: the replies the owner has not read, then every model at work
    pub(super) fn news_page(&mut self, ui: &mut egui::Ui, unread: &[Value]) {
        let (mut go, mut stop) = (None, None);
        if !unread.is_empty() {
            ui.add_space(GAP);
            heading(ui, "Not read yet");
            // (the folder every plain chat works in tells nothing)
            let home = crate::util::basename(&self.be.cfg.workspace.to_string_lossy());
            let place_of = |r: &Value| Some(place_of(r)).filter(|p| r["projectName"].is_string() || *p != home && p != "Chats").unwrap_or_default();
            for r in unread.iter().take(20) {
                let Some(n) = news(r) else { continue };
                let q = r["unread"]["kind"] == json!("question");
                let icon = match str_of(&r["unread"], "kind") {
                    "question" => ic::CHAT,
                    "failed" => ic::WARNING,
                    _ => ic::CHECK,
                };
                let detail = if n.dot == "new" { place_of(r) } else { format!("{}  {}", n.line, place_of(r)).trim_end().to_string() };
                let when = ago(r["unread"]["at"].as_u64().unwrap_or(0));
                if item(ui, &format!("unread:{}", str_of(r, "id")), (icon, n.col), str_of(r, "title"), &detail, (&when, MUTED()), q).clicked() {
                    go = Some(str_of(r, "id").to_string());
                }
            }
        }
        let list = self.at_work();
        ui.add_space(GAP);
        heading(ui, if list.is_empty() { "No model is working" } else { "At work" });
        for a in &list {
            let icon = if a.provider == "local" { ic::PC } else if a.provider == "node" { ic::PEOPLE } else { ic::CLOUD };
            let what = match a.state {
                "waiting" => "waits for you".to_string(),
                "team" => "waits for its team".to_string(),
                _ => a.time(),
            };
            let detail = if a.place.is_empty() || a.place == a.who { a.who.clone() } else { format!("{}, {}", a.who, a.place) };
            // (a chat, an architect with its team and a chain are stopped here; one sub-agent alone is its architect's to end)
            if a.stops && a.state != "waiting" {
                let (r, s) = super::jobsui::row(ui, &format!("working:{}", a.page), (icon, a.col()), &a.model, &detail, (&what, a.col()), Some("Stop this model"));
                if s {
                    stop = Some(a.page.clone());
                } else if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    go = Some(a.page.clone());
                }
            } else if item(ui, &format!("working:{}", a.page), (icon, a.col()), &a.model, &detail, (&what, a.col()), a.state == "waiting").clicked() {
                go = Some(a.page.clone());
            }
        }
        self.jobs_page(ui);
        ui.add_space(WIDE);
        self.notices_box(ui);
        if let Some(id) = stop {
            let chain = self.sessions.iter().any(|r| r["id"] == json!(id) && r["kind"] == json!("chain"));
            self.op(super::Op::Nothing, move |be| if chain { be.chain_stop(&id) } else { be.session_abort(&id) });
        }
        if let Some(g) = go {
            self.select(&g);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_model_at_work_is_listed_the_owners_first() {
        let rows = vec![
            json!({"id": "a", "title": "Fix it", "project": "p", "projectName": "Shop", "run": {"label": "Opus 5.6", "provider": "claude", "since": 50, "state": "team"},
                "subs": [{"id": "s1", "role": "Builder", "modelLabel": "GPT astra", "model": {"provider": "codex"}, "status": "waiting", "started": 90},
                         {"id": "s2", "role": "Tester", "modelLabel": "Qwen4", "model": {"provider": "local"}, "status": "done", "started": 10},
                         {"id": "s3", "role": "Reviewer", "modelLabel": "Qwen4", "model": {"provider": "local"}, "status": "queued", "started": null}]}),
            json!({"id": "b", "title": "A chat", "folder": "notes", "run": {"label": "Qwen4", "provider": "local", "since": 70, "state": "working"}}),
            json!({"id": "c", "title": "Idle", "folder": "notes", "run": null}),
            json!({"id": "ch-1", "kind": "chain", "title": "Chain: x", "folder": "notes", "status": "working"}),
        ];
        let l = collect(&rows, "Mistral", |_| false);
        let got: Vec<(&str, &str, &str)> = l.iter().map(|a| (a.page.as_str(), a.model.as_str(), a.state)).collect();
        assert_eq!(got, vec![("s1", "GPT astra", "waiting"), ("b", "Qwen4", "working"), ("ch-1", "Mistral", "working"), ("a", "Opus 5.6", "team"), ("s3", "Qwen4", "queued")]);
        assert_eq!((l[0].place.as_str(), l[3].who.as_str(), l[1].who.as_str()), ("Shop", "Architect", "A chat"));
    }
    #[test]
    fn a_chat_shows_what_it_left_until_it_is_read() {
        let n = news(&json!({"unread": {"kind": "question", "text": "Shall I?"}, "run": null})).unwrap();
        assert_eq!((n.dot, n.line.as_str(), n.fresh), ("waiting", "Asks: Shall I?", true));
        let n = news(&json!({"unread": {"kind": "question", "text": "Shall I?", "seen": true}, "run": null})).unwrap();
        assert_eq!((n.dot, n.fresh), ("idle", false));
        assert_eq!(news(&json!({"unread": {"kind": "done"}})).unwrap().dot, "new");
        assert!(news(&json!({"unread": {"kind": "done"}, "run": {"state": "working"}})).is_none() && news(&json!({"unread": null})).is_none());
    }
}
