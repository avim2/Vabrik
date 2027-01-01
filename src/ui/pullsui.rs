// Pull requests in the window (pulls.rs, pullfix.rs): the card on a project's Git page, the buttons on finished work in the merge queue,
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
    /// a repair was asked for, or it was merged
    Did { pid: String },
}

fn name_of(p: &Value) -> String {
    p["number"].as_u64().map(|n| format!("#{}", n)).unwrap_or("pushed".into())
}
/// how one stands, in one word or two
pub(super) fn stand(p: &Value) -> (String, Color32) {
    let t = crate::pullfix::stands(p);
    let col = match t.as_str() {
        "merged" | "approved" => OK(),
        "closed" | "draft" => MUTED(),
        "not opened yet" | "changes wanted" => WAIT(),
        "in conflict" => WARN(),
        x if x.ends_with("failed") => BAD(),
        _ => ACCENT(),
    };
    (t, col)
}
fn is_open(p: &Value) -> bool {
    matches!(str_of(p, "state"), "open" | "pushed")
}

/// what of a project's pull requests waits for the owner
pub fn pull_needs(p: &Value) -> Vec<Need> {
    let mut out: Vec<Need> = vec![];
    let git = || Go::Tab(Tab::Git);
    let level = crate::pullfix::level(p);
    for x in p["pulls"].as_array().into_iter().flatten() {
        // (the team is at it, or will be at the next look)
        if str_of(x, "state") == "open" && (crate::pullfix::mending(x) || matches!(level, "fix" | "all") && x["fixNote"].is_null() && !crate::pullfix::trouble(x).is_empty()) {
            continue;
        }
        let t = str_of(x, "title").to_string();
        let n = name_of(x);
        if str_of(x, "state") == "pushed" && !str_of(x, "page").is_empty() && x["visited"] != json!(true) {
            out.push((ic::CODE, "A branch is ready for its pull request".into(), t, "Open", git()));
        } else if str_of(x, "state") == "open" && x["checks"]["fail"].as_u64().unwrap_or(0) > 0 {
            out.push((ic::WARNING, format!("A check failed on pull request {}", n), t, "Look", git()));
        } else if str_of(x, "state") == "open" && x["review"] == json!("CHANGES_REQUESTED") {
            out.push((ic::CHAT, format!("A reviewer wants changes on pull request {}", n), t, "Look", git()));
        } else if str_of(x, "state") == "open" && x["mergeable"] == json!("CONFLICTING") {
            out.push((ic::WARNING, format!("Pull request {} no longer fits", n), t, "Look", git()));
        } else if str_of(x, "state") == "open" && x["checks"]["pass"].as_u64().unwrap_or(0) > 0 && crate::pullfix::can_merge(x, false, false, 0).is_ok() && (level != "all" || x["mergeWhy"].is_string()) {
            out.push((ic::CHECK, format!("Pull request {} can be merged", n), t, "Look", git()));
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
            PrOp::Did { pid } => {
                self.pj.busy.remove(&pid);
                let t = match r {
                    Ok(v) if v["own"] == json!(true) => ("It has the newest changes now. Nothing had to be repaired by hand.".to_string(), false),
                    Ok(v) if v["task"].is_string() => (format!("The team repairs it: task {} on the board.", str_of(&v, "task")), false),
                    Ok(v) => (format!("{}.", str_of(&v, "say")), false),
                    Err(e) => (e, true),
                };
                self.pj.note.insert(pid, t);
            }
            PrOp::Page { pid } => {
                if let Err(e) = r {
                    self.pj.note.insert(pid, (e, true));
                }
            }
            PrOp::Words { pid } => {
                self.pj.busy.remove(&pid);
                match r {
                    // (it took some seconds, and the person is somewhere else by now: the box there is for somebody else)
                    Ok(_) if self.cur_proj().as_deref() != Some(&*pid) => {
                        self.pj.note.insert(pid, ("The reviews were read, but you had left this page. Press \"Quote the reviews\" again.".into(), false));
                    }
                    // into the message box of the project: the owner reads it and sends it, or not
                    Ok(v) => {
                        self.words_add(str_of(&v, "text"));
                        self.pj.tab = Tab::Home;
                        self.select(&pid);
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
        let mends = pulls.iter().find(|x| it["pull"].is_string() && x["id"] == it["pull"]).copied();
        let place = self.pull_where(&pid);
        if place["host"].is_null() || place["locked"] == json!(true) {
            return;
        }
        let busy = self.pj.busy.contains(&pid);
        let mut go: Option<Option<String>> = None;
        if it["pull"].is_string() && it["pullNote"].is_null() {
            muted(ui, format!("Repairs pull request {}: it goes onto it once the architect signed it off.", mends.map(name_of).unwrap_or_default()), 11.5);
            return;
        }
        ui.horizontal(|ui| {
            if let Some(x) = mends.filter(|x| is_open(x)) {
                let b = button(ui, !busy, &format!("Add to {}", name_of(x)));
                probe(&format!("queue:mend:{}", qid), &b);
                if b.on_hover_text(format!("Puts this repair on \"{}\"", str_of(x, "title"))).clicked() {
                    go = Some(Some(str_of(x, "id").to_string()));
                }
            }
            if it["pull"].is_string() {
                return;
            }
            let b = button(ui, !busy, "Open a pull request");
            probe(&format!("queue:pr:{}", qid), &b);
            if b.on_hover_text(format!("Puts only this work on its own branch on {}. It is tested once more before it is pushed", str_of(&place, "name"))).clicked() {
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
            muted(ui, format!("Not {} automatically: {}", if mends.is_some() { "added" } else { "opened" }, n), 11.5);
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

    /// the setting: how far finished work goes by itself
    fn pull_level(&mut self, ui: &mut egui::Ui, p: &Value, place: &Value, set: &mut Option<(String, bool)>) {
        let pid = str_of(p, "id").to_string();
        let busy = self.pj.busy.contains(&pid);
        let (now, draft) = (crate::pullfix::level(p), p["pullConf"]["draft"] != json!(false));
        let at = str_of(place, "name").to_string();
        let gh = place["gh"] == json!(true);
        ui.label(RichText::new(format!("Pull requests on {}, when work is finished", at)).font(din(14.5)).color(TEXT()));
        let mut pick = None;
        ui.horizontal(|ui| {
            seg(ui, |ui| {
                for (key, label) in crate::pullfix::STEPS {
                    let b = seg_btn(ui, now == key, label, None);
                    probe(&format!("pulls:{}", key), &b);
                    if b.on_hover_text(crate::pullfix::step_says(key, &at)).clicked() && now != key && !busy {
                        pick = Some(key);
                    }
                }
            });
            if matches!(now, "open" | "fix") {
                let mut d = draft;
                let b = tick(ui, true, &mut d, "as drafts");
                probe("pulls:draft", &b);
                if b.changed() {
                    *set = Some((now.into(), d));
                }
            }
        });
        match pick {
            // (the last step is the only one where nobody looks any more: said before it is chosen)
            Some("all") => self.pj.pull_sure = Some((pid.clone(), "all".into())),
            Some(k) => {
                self.pj.pull_sure = None;
                *set = Some((k.into(), draft));
            }
            None => {}
        }
        if self.pj.pull_sure.as_ref().is_some_and(|x| x.0 == pid && x.1 == "all") && now != "all" {
            let r = ui
                .scope(|ui| {
                    notice(ui, "warn", Some("Do everything, merging too?"), &format!("Finished work then reaches {} without you looking at it first. Vabrik merges only what the architect signed off, what passed this project's tests here and every check there, and where nobody asked for changes. Everything else waits for you. You can change this at any time.", at), &[]);
                    ui.horizontal(|ui| {
                        let b = button(ui, !busy, "Do everything");
                        probe("pulls:all:yes", &b);
                        if b.clicked() {
                            self.pj.pull_sure = None;
                            *set = Some(("all".into(), draft));
                        }
                        let b = button(ui, true, "Cancel");
                        probe("pulls:all:no", &b);
                        if b.clicked() {
                            self.pj.pull_sure = None;
                        }
                    });
                })
                .response;
            probe("pulls:sure", &r);
        }
        muted(ui, crate::pullfix::step_says(now, &at), 12.0);
        if now != "press" {
            muted(ui, "Never by itself: work that holds something like a secret, or that changes what the host runs by itself.", 12.0);
        }
        if place["kind"] == json!("github") && !gh {
            muted(ui, "Vabrik pushes the branch and opens GitHub's page for you to finish. With GitHub's own command line (gh) installed and signed in, it opens, repairs and merges pull requests itself.", 12.0);
        }
    }
    /// among the project's settings: how far finished work goes by itself as a pull request (without a host: projset.rs)
    pub(super) fn pulls_way(&mut self, ui: &mut egui::Ui, p: &Value, place: &Value) {
        let pid = str_of(p, "id").to_string();
        let busy = self.pj.busy.contains(&pid);
        let mut set: Option<(String, bool)> = None;
        if place["locked"] != json!(true) {
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.pull_level(ui, p, place, &mut set);
            });
            probe("pulls:way", &r.response);
        }
        if let Some((l, d)) = set {
            let p2 = pid.clone();
            self.pj.busy.insert(pid.clone());
            self.op(Op::Proj(POp::Board { pid, what: "pulls" }), move |be| be.pulls_level_set(&p2, &l, d));
        }
    }
    /// the card on the Git page
    pub(super) fn pulls_card(&mut self, ui: &mut egui::Ui, p: &Value, place: &Value) {
        let pid = str_of(p, "id").to_string();
        let busy = self.pj.busy.contains(&pid);
        let mut way = false;
        let (mut page, mut words, mut fix, mut merge) = (None, None, None, None);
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
                    muted(ui, "This folder has no origin on a repository host. Add one with git, and finished work can go out as pull requests from here.", 13.0);
                    return;
                }
                if place["locked"] == json!(true) {
                    muted(ui, "This project is locked to this PC: nothing of it is pushed.", 12.5);
                    return;
                }
                let now = crate::pullfix::level(p);
                ui.horizontal_wrapped(|ui| {
                    muted(ui, format!("When work is finished: {}.", crate::pullfix::STEPS.iter().find(|x| x.0 == now).map_or("", |x| x.1).to_lowercase()), 13.0);
                    let b = tlink(ui, "Change");
                    probe("pulls:settings", &b);
                    way = b.clicked();
                });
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
                        let open = str_of(x, "state") == "open" && x["number"].is_u64() && place["gh"] == json!(true);
                        if open {
                            let can = crate::pullfix::can_merge(x, false, false, 0);
                            let b = if can.is_ok() { primary(ui, !busy, "Merge") } else { button(ui, false, "Merge") };
                            probe(&format!("pull:merge:{}", id), &b);
                            let tip = can.as_ref().err().cloned().unwrap_or(format!("Merges it into {} on {}, after you confirm", str_of(x, "base"), str_of(place, "name")));
                            if b.on_hover_text(&tip).on_disabled_hover_text(&tip).clicked() {
                                self.pj.pull_sure = Some((pid.clone(), id.clone()));
                            }
                            if !crate::pullfix::trouble(x).is_empty() && !crate::pullfix::mending(x) {
                                let b = button(ui, !busy, "Repair");
                                probe(&format!("pull:fix:{}", id), &b);
                                if b.on_hover_text("Asks the team to repair it: failed checks, changes a reviewer asked for, or lines that no longer fit").clicked() {
                                    fix = Some(id.clone());
                                }
                            }
                        }
                        if !str_of(x, "url").is_empty() || !str_of(x, "page").is_empty() {
                            let b = if fresh { primary(ui, true, &format!("Finish it on {}", crate::pulls::kind_name(str_of(x, "kind")))) } else { button(ui, true, "Open the page") };
                            probe(&format!("pull:page:{}", id), &b);
                            if b.clicked() {
                                page = Some(id.clone());
                            }
                        }
                        let bad = x["checks"]["fail"].as_u64().unwrap_or(0) > 0 || x["comments"].as_u64().unwrap_or(0) > 0;
                        if str_of(x, "state") == "open" && bad {
                            let b = button(ui, !busy, "Quote the reviews");
                            probe(&format!("pull:words:{}", id), &b);
                            if b.on_hover_text("Puts what the checks and the reviewers said into the message box; you read it and send it").clicked() {
                                words = Some(id.clone());
                            }
                        }
                    });
                    if self.pj.pull_sure.as_ref().is_some_and(|s| s.0 == pid && s.1 == id) && str_of(x, "state") == "open" {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("Merge {} into {} on {}?", name_of(x), str_of(x, "base"), str_of(place, "name"))).font(sans(13.0)).color(TEXT()));
                            let b = primary(ui, !busy, "Yes, merge");
                            probe("pull:merge:yes", &b);
                            if b.clicked() {
                                self.pj.pull_sure = None;
                                merge = Some(id.clone());
                            }
                            let b = button(ui, true, "Cancel");
                            probe("pull:merge:no", &b);
                            if b.clicked() {
                                self.pj.pull_sure = None;
                            }
                        });
                    }
                    let looked = x["looked"].as_u64().map(|t| format!(", looked {}", ago(t))).unwrap_or_default();
                    let by = if str_of(x, "by").contains("auto") { "opened by itself" } else { "opened by you" };
                    muted(ui, format!("{} into {}, {} {}{}", str_of(x, "branch"), str_of(x, "base"), by, ago(x["at"].as_u64().unwrap_or(0)), looked), 11.5);
                    for t in crate::pullfix::lines_of(x, crate::pullfix::level(p)) {
                        muted(ui, t, 11.5);
                    }
                    if str_of(x, "state") == "merged" && x["pulled"] != json!(true) {
                        muted(ui, "Pull, above, gets it into your folder.", 11.5);
                    }
                }
                if p["pulls"].as_array().is_some_and(|a| a.iter().any(is_open)) {
                    ui.add_space(TIGHT);
                    let b = button(ui, !busy, "Refresh their status");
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
        if way {
            self.open_tab(&pid, super::projui::Tab::Settings);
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
        if let Some(id) = fix {
            let p2 = pid.clone();
            self.pj.busy.insert(pid.clone());
            self.op(Op::Proj(POp::Pull(PrOp::Did { pid: pid.clone() })), move |be| be.pull_fix(&p2, &id, false));
        }
        if let Some(id) = merge {
            let p2 = pid.clone();
            self.pj.busy.insert(pid.clone());
            self.op(Op::Proj(POp::Pull(PrOp::Did { pid: pid.clone() })), move |be| be.pull_merge(&p2, &id, false, crate::util::now_ms()));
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
            {"id": "pr-6", "state": "closed", "number": 11, "title": "Six"},
            {"id": "pr-7", "state": "open", "number": 12, "title": "Seven", "checks": {"fail": 1}, "fix": {"open": true}},
            {"id": "pr-8", "state": "open", "number": 13, "title": "Eight", "checks": {"pass": 2}, "mergeable": "MERGEABLE"},
            {"id": "pr-9", "state": "open", "number": 14, "title": "Nine", "checks": {"pass": 2}, "mergeable": "CONFLICTING"}]});
        let names = |p: &Value| pull_needs(p).into_iter().map(|n| n.1).collect::<Vec<String>>();
        assert_eq!(names(&p), ["A branch is ready for its pull request", "A check failed on pull request #7", "Pull request #13 can be merged", "Pull request #14 no longer fits"]);
        // where the team repairs and Vabrik merges, only what they cannot do is said
        let mut p = p;
        p["pullConf"] = json!({"auto": true, "level": "all"});
        assert_eq!(names(&p), ["A branch is ready for its pull request"]);
        p["pulls"][1]["fixNote"] = json!("3 repairs did not help.");
        p["pulls"][7]["mergeWhy"] = json!("Somebody else pushed to it, so merging is yours.");
        assert_eq!(names(&p), ["A branch is ready for its pull request", "A check failed on pull request #7", "Pull request #13 can be merged"]);
    }
}
