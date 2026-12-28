// Pull requests in the window (pulls.rs): the card on a project's Git page, the buttons on finished work in the merge queue,
// and what of it needs the owner on Home and on the For you page.
use super::homeui::{Go, Need};
use super::projui::{POp, Tab};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, Color32, RichText};
use serde_json::{json, Value};

/// something was found before a push: the owner decides
pub struct Ask {
    pub pid: String,
    pub qid: String,
    pub into: Option<String>,
    pub text: String,
}
pub enum PrOp {
    Open { pid: String, qid: String, into: Option<String> },
    /// its page in the browser
    Page { pid: String },
    /// reviews and failed checks, for the message box
    Words { pid: String },
}

fn name_of(p: &Value) -> String {
    p["number"].as_u64().map(|n| format!("#{}", n)).unwrap_or("pushed".into())
}
/// how one stands, in one word or two
fn stand(p: &Value) -> (String, Color32) {
    let c = &p["checks"];
    match str_of(p, "state") {
        "merged" => ("merged".into(), OK()),
        "closed" => ("closed".into(), MUTED()),
        "pushed" if p["visited"] == json!(true) => ("branch pushed".into(), ACCENT()),
        "pushed" => ("not opened yet".into(), WAIT()),
        _ if c["fail"].as_u64().unwrap_or(0) > 0 => (format!("{} failed", plural(c["fail"].as_u64().unwrap_or(0) as usize, "check")), BAD()),
        _ if p["review"] == json!("CHANGES_REQUESTED") => ("changes wanted".into(), WAIT()),
        _ if p["mergeable"] == json!("CONFLICTING") => ("in conflict".into(), WARN()),
        _ if c["running"].as_u64().unwrap_or(0) > 0 => ("checks running".into(), ACCENT()),
        _ if p["review"] == json!("APPROVED") => ("approved".into(), OK()),
        _ if p["draft"] == json!(true) => ("draft".into(), MUTED()),
        _ => ("open".into(), ACCENT()),
    }
}
fn is_open(p: &Value) -> bool {
    matches!(str_of(p, "state"), "open" | "pushed")
}

/// what of a project's pull requests waits for the owner
pub fn pull_needs(p: &Value) -> Vec<Need> {
    let mut out: Vec<Need> = vec![];
    let git = || Go::Tab(Tab::Git);
    for x in p["pulls"].as_array().into_iter().flatten() {
        let t = str_of(x, "title").to_string();
        let n = name_of(x);
        if str_of(x, "state") == "pushed" && !str_of(x, "page").is_empty() && x["visited"] != json!(true) {
            out.push((ic::CODE, "A branch is ready for its pull request".into(), t, "Open", git()));
        } else if str_of(x, "state") == "open" && x["checks"]["fail"].as_u64().unwrap_or(0) > 0 {
            out.push((ic::WARNING, format!("A check failed on pull request {}", n), t, "Look", git()));
        } else if str_of(x, "state") == "open" && x["review"] == json!("CHANGES_REQUESTED") {
            out.push((ic::CHAT, format!("A reviewer wants changes on pull request {}", n), t, "Look", git()));
        }
    }
    out
}

impl App {
    /// the place finished work goes to, as the Git page read it (asked for once per project)
    fn pull_where(&mut self, pid: &str) -> Value {
        if !self.pj.git_at.contains_key(pid) {
            self.load_git(pid);
        }
        self.pj.git.get(pid).cloned().flatten().and_then(|r| r.ok()).map(|g| g["place"].clone()).unwrap_or(Value::Null)
    }
    pub(super) fn on_pull_op(&mut self, op: PrOp, r: Result<Value, String>) {
        match op {
            PrOp::Open { pid, qid, into } => {
                self.pj.busy.remove(&pid);
                match r {
                    Ok(v) if v["ask"].is_string() => self.pj.pull_ask = Some(Ask { pid, qid, into, text: str_of(&v, "ask").into() }),
                    Ok(v) => {
                        let p = &v["pull"];
                        self.pj.pull_ask = None;
                        let t = match (p["number"].as_u64(), p["note"].as_str()) {
                            (_, Some(n)) => n.to_string(),
                            (Some(n), _) if p["commits"].as_array().map(|a| a.len()).unwrap_or(0) > 1 => format!("Added to pull request #{}.", n),
                            (Some(n), _) => format!("Pull request #{} is open.", n),
                            _ => "The branch is pushed. Open its pull request from the Git page.".into(),
                        };
                        self.pj.note.insert(pid, (t, false));
                    }
                    Err(e) => {
                        self.pj.note.insert(pid, (e, true));
                    }
                }
            }
            PrOp::Page { pid } => {
                if let Err(e) = r {
                    self.pj.note.insert(pid, (e, true));
                }
            }
            PrOp::Words { pid } => {
                self.pj.busy.remove(&pid);
                match r {
                    // into the message box of the project: the owner reads it and sends it, or not
                    Ok(v) => {
                        self.msg = str_of(&v, "text").to_string();
                        self.pj.tab = Tab::Home;
                        self.select(&pid);
                        self.focus_msg = true;
                    }
                    Err(e) => {
                        self.pj.note.insert(pid, (e, true));
                    }
                }
            }
        }
    }
    fn pull_open(&mut self, pid: &str, qid: &str, into: Option<String>, force: bool) {
        self.pj.busy.insert(pid.to_string());
        self.pj.pull_ask = None;
        let (p2, q2, i2) = (pid.to_string(), qid.to_string(), into.clone());
        self.op(Op::Proj(POp::Pull(PrOp::Open { pid: pid.into(), qid: qid.into(), into })), move |be| be.pull_open(&p2, &q2, i2.as_deref(), force, false));
    }

    /// on finished work in the merge queue: its pull request, or the way to one
    pub(super) fn pull_line(&mut self, ui: &mut egui::Ui, p: &Value, it: &Value) {
        let (pid, qid) = (str_of(p, "id").to_string(), str_of(it, "id").to_string());
        let pulls: Vec<&Value> = p["pulls"].as_array().into_iter().flatten().collect();
        if let Some(x) = pulls.iter().find(|x| x["items"].as_array().is_some_and(|a| a.contains(&json!(qid)))) {
            let (t, c) = stand(x);
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Pull request {}", name_of(x))).font(sans(12.0)).color(TEXT()));
                chip(ui, &t, Some(c));
                let l = tlink(ui, "Show");
                probe(&format!("queue:pull:{}", qid), &l);
                if l.clicked() {
                    self.open_tab(&pid, Tab::Git);
                }
            });
            return;
        }
        if !matches!(str_of(it, "state"), "ready" | "applied") {
            return;
        }
        let place = self.pull_where(&pid);
        if place["host"].is_null() || place["locked"] == json!(true) {
            return;
        }
        let busy = self.pj.busy.contains(&pid);
        let mut go: Option<Option<String>> = None;
        ui.horizontal(|ui| {
            let b = button(ui, !busy, "Open a pull request");
            probe(&format!("queue:pr:{}", qid), &b);
            if b.on_hover_text(format!("Its own branch on {} with only this work in it, tested once more before it is pushed", str_of(&place, "name"))).clicked() {
                go = Some(None);
            }
            for x in pulls.iter().rev().filter(|x| is_open(x) && x["host"] == place["host"] && x["slug"] == place["slug"]).take(3) {
                let what = x["number"].as_u64().map(|n| format!("#{}", n)).unwrap_or(str_of(x, "title").chars().take(24).collect());
                let b = button(ui, !busy, &format!("Add to {}", what));
                if b.on_hover_text(format!("One more commit on \"{}\"", str_of(x, "title"))).clicked() {
                    go = Some(Some(str_of(x, "id").to_string()));
                }
            }
        });
        if let Some(n) = it["pullNote"].as_str() {
            muted(ui, format!("Not opened by itself: {}", n), 11.5);
        }
        if let Some(into) = go {
            self.pull_open(&pid, &qid, into, false);
        }
        // something was found: said on the work itself, with the way on
        let ask = self.pj.pull_ask.as_ref().filter(|a| a.pid == pid && a.qid == qid).map(|a| (a.text.clone(), a.into.clone()));
        if let Some((text, into)) = ask {
            let r = ui
                .scope(|ui| {
                    notice(ui, "warn", Some("Look at this first"), &text, &[]);
                    ui.horizontal(|ui| {
                        let b = button(ui, !busy, "Push it anyway");
                        probe("pull:force", &b);
                        if b.clicked() {
                            self.pull_open(&pid, &qid, into, true);
                        }
                        let b = button(ui, true, "Leave it");
                        probe("pull:leave", &b);
                        if b.clicked() {
                            self.pj.pull_ask = None;
                        }
                    });
                })
                .response;
            probe("pull:ask", &r);
        }
    }

    /// the card on the Git page
    pub(super) fn pulls_card(&mut self, ui: &mut egui::Ui, p: &Value, place: &Value) {
        let pid = str_of(p, "id").to_string();
        let busy = self.pj.busy.contains(&pid);
        let mut set: Option<(bool, bool)> = None;
        let mut page = None;
        let mut words = None;
        let r = card()
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    heading(ui, "Pull requests");
                    if !place["slug"].is_null() {
                        muted(ui, format!("{} on {}", str_of(place, "slug"), str_of(place, "host")), 12.0);
                    }
                });
                if place["host"].is_null() {
                    muted(ui, "This folder has no origin on a repository host. Add one with git, and finished work can go out as pull requests from here.", 12.5);
                    return;
                }
                if place["locked"] == json!(true) {
                    muted(ui, "This project is locked to this PC: nothing of it is pushed.", 12.5);
                    return;
                }
                let (auto, draft) = (p["pullConf"]["auto"] == json!(true), p["pullConf"]["draft"] != json!(false));
                ui.horizontal(|ui| {
                    ui.label(RichText::new("When work is finished").font(sans(12.5)).color(MUTED()));
                    seg(ui, |ui| {
                        for (on, label, key) in [(false, "I open them", "pulls:click"), (true, "Open automatically", "pulls:auto")] {
                            let b = seg_btn(ui, auto == on, label, None);
                            probe(key, &b);
                            if b.clicked() && auto != on && !busy {
                                set = Some((on, draft));
                            }
                        }
                    });
                    if auto {
                        let mut d = draft;
                        let b = tick(ui, true, &mut d, "as drafts");
                        probe("pulls:draft", &b);
                        if b.changed() {
                            set = Some((auto, d));
                        }
                    }
                });
                muted(
                    ui,
                    if auto {
                        "Work goes out by itself once the architect signed it off and the project's tests pass on it. Never when it holds something like a secret or changes what the host runs by itself. You merge."
                    } else {
                        "The button is on finished work in the merge queue. Only that work is pushed, never what lies uncommitted in your folder."
                    },
                    12.0,
                );
                if place["kind"] == json!("github") && place["gh"] != json!(true) {
                    muted(ui, "Vabrik pushes the branch and opens GitHub's page for you to finish. With GitHub's own command line (gh) installed and signed in, it opens them itself and reads checks and reviews back.", 12.0);
                }
                let list: Vec<&Value> = p["pulls"].as_array().into_iter().flatten().rev().take(20).collect();
                for x in list {
                    ui.add_space(TIGHT);
                    let id = str_of(x, "id").to_string();
                    let (t, c) = stand(x);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(x["number"].as_u64().map(|n| format!("#{}", n)).unwrap_or_default()).font(bold(13.0)).color(MUTED()));
                        chip(ui, &t, Some(c));
                        ui.add(egui::Label::new(RichText::new(str_of(x, "title")).font(sans(13.0)).color(TEXT())).truncate());
                    });
                    ui.horizontal(|ui| {
                        let fresh = str_of(x, "state") == "pushed" && x["visited"] != json!(true);
                        if !str_of(x, "url").is_empty() || !str_of(x, "page").is_empty() {
                            let b = if fresh { primary(ui, true, &format!("Finish it on {}", crate::pulls::kind_name(str_of(x, "kind")))) } else { button(ui, true, "Open the page") };
                            probe(&format!("pull:page:{}", id), &b);
                            if b.clicked() {
                                page = Some(id.clone());
                            }
                        }
                        let bad = x["checks"]["fail"].as_u64().unwrap_or(0) > 0 || x["comments"].as_u64().unwrap_or(0) > 0;
                        if str_of(x, "state") == "open" && bad {
                            let b = button(ui, !busy, "Give the reviews to the architect");
                            probe(&format!("pull:words:{}", id), &b);
                            if b.on_hover_text("Puts what the checks and the reviewers said into the message box; you read it and send it").clicked() {
                                words = Some(id.clone());
                            }
                        }
                        let looked = x["looked"].as_u64().map(|t| format!(", looked {}", ago(t))).unwrap_or_default();
                        let by = if str_of(x, "by").contains("auto") { "opened by itself" } else { "opened by you" };
                        muted(ui, format!("{} into {}, {} {}{}", str_of(x, "branch"), str_of(x, "base"), by, ago(x["at"].as_u64().unwrap_or(0)), looked), 11.5);
                    });
                    if let Some(n) = x["note"].as_str() {
                        muted(ui, n, 11.5);
                    }
                    if str_of(x, "state") == "merged" && x["pulled"] != json!(true) {
                        muted(ui, "Pull, above, gets it into your folder.", 11.5);
                    }
                }
                if p["pulls"].as_array().is_some_and(|a| a.iter().any(is_open)) {
                    ui.add_space(TIGHT);
                    let b = button(ui, !busy, "See how they stand");
                    probe("pulls:refresh", &b);
                    if b.clicked() {
                        let p2 = pid.clone();
                        self.pj.busy.insert(pid.clone());
                        self.op(Op::Proj(POp::Board { pid: pid.clone(), what: "pulls" }), move |be| be.pull_refresh(&p2));
                    }
                }
            })
            .response;
        probe("pulls", &r);
        if let Some((a, d)) = set {
            let p2 = pid.clone();
            self.pj.busy.insert(pid.clone());
            self.op(Op::Proj(POp::Board { pid: pid.clone(), what: "pulls" }), move |be| be.pull_conf_set(&p2, a, d));
        }
        if let Some(id) = page {
            let p2 = pid.clone();
            self.op(Op::Proj(POp::Pull(PrOp::Page { pid: pid.clone() })), move |be| be.pull_page(&p2, &id));
        }
        if let Some(id) = words {
            let p2 = pid.clone();
            self.pj.busy.insert(pid.clone());
            self.op(Op::Proj(POp::Pull(PrOp::Words { pid: pid.clone() })), move |be| be.pull_words(&p2, &id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_a_pull_request_wants_from_the_owner_is_said_once() {
        let p = json!({"pulls": [
            {"id": "pr-1", "state": "pushed", "page": "https://github.com/a/b/compare/x", "title": "One"},
            {"id": "pr-2", "state": "open", "number": 7, "title": "Two", "checks": {"fail": 1}, "review": "CHANGES_REQUESTED"},
            {"id": "pr-3", "state": "open", "number": 8, "title": "Three", "checks": {"fail": 0, "running": 2}},
            {"id": "pr-4", "state": "merged", "number": 9, "title": "Four"},
            {"id": "pr-5", "state": "pushed", "page": "https://github.com/a/b/compare/y", "title": "Five", "visited": true},
            {"id": "pr-6", "state": "closed", "number": 11, "title": "Six"}]});
        let t: Vec<String> = pull_needs(&p).into_iter().map(|n| n.1).collect();
        assert_eq!(t, ["A branch is ready for its pull request", "A check failed on pull request #7"]);
    }
}
