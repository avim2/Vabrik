// A project's Settings: its name, where finished work goes, how it is checked and what every role is told. What is rarely needed stands
// behind "More options" and what this project has set differently in sight; deleting it is the last line
use super::projui::{POp, Tab};
use super::settingsui::{lines, Lines};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, Align, RichText, TextEdit, Ui};
use serde_json::{json, Value};

/// what the page remembers while it is looked at
#[derive(Default)]
pub struct ProjSet {
    pid: String,
    /// the name as it is being written
    name: Option<String>,
    /// what is set differently here: settled when the page opens
    up: Option<Vec<&'static str>>,
    at: f64,
}
/// the pages that Records leads to: the page, its name, what the window test calls it, what is there
pub const RECORDS: [(Tab, &str, &str, &str); 4] = [
    (Tab::Escalations, "Questions and sign-offs", "tab:escalations", "What a role could not decide alone, and what was signed off."),
    (Tab::Sessions, "Chats and declined tasks", "tab:sessions", "Every talk with the architect, and what a model did not want to do."),
    (Tab::Egress, "Sent to companies", "tab:egress", "Every text that went to a company's model, and what was held back."),
    (Tab::Score, "Scores", "tab:score", "How each model did in each role."),
];
/// how wide a box for words is at the end of a line
const BOXED: f32 = 320.0;
/// "On: this. Off: that." on two lines
fn on_off(t: &str) -> String {
    t.replace(" Off: ", "\nOff: ")
}

impl App {
    pub(super) fn projset_tab(&mut self, ui: &mut Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let now = self.now();
        if self.pj.projset.pid != pid || now - self.pj.projset.at > 1.0 {
            self.pj.projset = ProjSet { pid: pid.clone(), ..Default::default() };
            self.load_git(&pid);
        }
        self.pj.projset.at = now;
        let came = self.pj.projset.up.get_or_insert_with(|| {
            let is = |k: &'static str, on: bool| on.then_some(k);
            let hidden = p["holdoutCmd"].as_str().is_some_and(|c| c != crate::holdout::DEFAULT_CMD);
            [
                is("second", crate::second::on(p)),
                is("two", crate::twomakers::on(p)),
                is("tryout", crate::played::on(p)),
                is("stepup", crate::stepup::on(p)),
                is("wait", crate::checkin::waits(p)),
                is("cmd", !crate::tested::found(p) && p["tests"]["cmd"].is_string()),
                is("hidden", hidden),
                is("playbook", p["playbook"].is_object()),
            ]
            .into_iter()
            .flatten()
            .collect()
        });
        let up = came.clone();
        let (seen, rest) = (|k: &str| up.contains(&k), |k: &str| !up.contains(&k));
        self.projset_name(ui, p, &pid);
        // (only when it is not where it was: a project does not change its folder)
        let folder = str_of(p, "folder").to_string();
        if matches!(self.pj.git.get(&pid), Some(Some(Err(_)))) && !std::path::Path::new(&folder).is_dir() {
            lines(ui, |ui, l| {
                if l.act(ui, "projset:folder", "The folder is not there any more", &format!("{}\nIf you moved or renamed it, say where it is now. Nothing of the project is lost.", folder), !self.pj.busy.contains(&pid), "Choose the folder") {
                    self.pj.moving = Some(pid.clone());
                    self.folder_pick(true, String::new());
                }
            });
            ui.add_space(GAP);
        }
        self.projset_account(ui, p, &pid);
        self.projset_work(ui, p, &pid);
        self.projset_checks(ui, p, &pid, &seen);
        section(ui, "What every role is told", "The brief, your rules and what the team found out go into the standing instructions of every role.");
        ui.add_space(TIGHT);
        lines(ui, |ui, l| {
            let n = p["briefProposals"].as_array().map_or(0, |a| a.iter().filter(|x| x["status"] == json!("open")).count());
            let says = if n > 0 { format!("{} to decide", n) } else { String::new() };
            if l.go(ui, "tab:memory", "Brief, rules and memory", "What it is about, what is always or never done, and what the team remembers.", &says) {
                self.open_tab(&pid, Tab::Memory);
            }
        });
        if seen("playbook") {
            self.playbook_section(ui, p);
        }
        if self.more(ui, "projset", "more checks, your own test command, big rounds, playbooks") {
            self.projset_rare(ui, p, &pid, &rest);
            self.swarm_row(ui, p);
            self.kit_row(ui, p);
            if rest("playbook") {
                self.playbook_section(ui, p);
            }
        }
        ui.add_space(APART);
        lines(ui, |ui, l| {
            if l.act(ui, "projset:delete", "Delete this project", "You are asked first, and told what goes. Its folder stays, with all your files.", !self.pj.busy.contains(&pid), "Delete") {
                self.project_gone_ask(&pid);
            }
        });
    }

    fn projset_name(&mut self, ui: &mut Ui, p: &Value, pid: &str) {
        ui.add_space(TIGHT);
        let was = str_of(p, "name").to_string();
        let mut t = self.pj.projset.name.clone().unwrap_or_else(|| was.clone());
        let mut save = false;
        let busy = self.pj.busy.contains(pid);
        lines(ui, |ui, l| {
            let dirty = !t.trim().is_empty() && t.trim() != was;
            let keep = (ui.painter().layout_no_wrap(t.clone(), sans(14.0), TEXT()).size().x + 4.0 * PAD).max(BOXED) + if dirty { 80.0 } else { 0.0 };
            super::teamui::wide(ui, l, "Name", "How it is called here. The folder keeps its own name.", keep, |ui| {
                let mut ok = |ui: &mut Ui| {
                    if dirty {
                        let b = primary(ui, !busy, "Save");
                        probe("projset:rename", &b);
                        save |= b.clicked();
                    }
                };
                // (from right to left at the end of a line, from left to right below it)
                let end = ui.layout().prefer_right_to_left();
                if end {
                    ok(ui);
                }
                let w = if end { ui.available_width() } else { (keep - if dirty { 80.0 } else { 0.0 }).min(ui.available_width()) };
                let r = ui.add(TextEdit::singleline(&mut t).font(sans(14.0)).char_limit(80).desired_width(w).margin(pad(PAD, GAP)));
                probe("projset:name", &r);
                if !end {
                    ok(ui);
                }
                save |= dirty && r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
        });
        if save {
            let (p2, n) = (pid.to_string(), t.trim().to_string());
            // (it stays in the box: when it is saved it is the project's name)
            self.pj.projset.name = Some(t);
            self.pj.busy.insert(p2.clone());
            self.op(Op::Proj(POp::Saved { pid: pid.into(), roles: None }), move |be| be.project_update(&p2, &json!({"name": n})));
        } else {
            self.pj.projset.name = (t != was).then_some(t);
        }
        ui.add_space(GAP);
    }

    /// where finished work goes: into the folder, and as a pull request
    fn projset_work(&mut self, ui: &mut Ui, p: &Value, pid: &str) {
        let busy = self.pj.busy.contains(pid);
        section(ui, "Finished work", "A piece that is done was made in a copy of the project. It is merged onto your folder's current state and tested there first; only what passes can go in.");
        ui.add_space(TIGHT);
        let g = self.pj.git.get(pid).cloned();
        let looking = matches!(g, None | Some(None));
        let g = g.flatten().and_then(|r| r.ok()).unwrap_or_default();
        // (without a repository host it can be committed as well; with one it goes out as a pull request, below)
        let alone = g["isRepo"] == json!(true) && g["place"]["host"].is_null();
        const WAYS: [(&str, &str, &str); 4] = [
            ("chat", "As the chat's mode says", crate::mqueue::AS_CHAT),
            ("click", "When I press Apply", "Every piece waits on Home, and under Work, Changes, until you press Apply. In Auto+ too."),
            ("auto", "By itself", "Every piece goes into your folder once it has passed, in every mode. Committing it is yours."),
            ("commit", "By itself, with a commit", crate::mqueue::COMMITS),
        ];
        let here = alone && crate::pullfix::here(p);
        let ways = &WAYS[..if alone { 4 } else { 3 }];
        let now = WAYS.iter().find(|w| if here { w.0 == "commit" } else { w.0 == crate::mqueue::way(p).word() }).unwrap_or(&WAYS[0]);
        let mut to = None;
        lines(ui, |ui, l: &mut Lines| {
            let keep = super::permitui::seg_width(ui, &ways.iter().map(|w| w.1).collect::<Vec<_>>());
            super::teamui::wide(ui, l, "Put it into the folder", now.2, keep, |ui| {
                let r = ui.scope(|ui| {
                    seg(ui, |ui| {
                        ui.horizontal(|ui| {
                            for w in ways {
                                let b = seg_btn(ui, now.0 == w.0, w.1, None);
                                probe(&format!("queue:mode:{}", w.0), &b);
                                if b.clicked() && now.0 != w.0 && !busy {
                                    to = Some(w.0);
                                }
                            }
                        });
                    });
                });
                probe("queue:modes", &r.response);
            });
        });
        if let Some(m) = to {
            let p2 = pid.to_string();
            self.pop(pid, "queue-mode", move |be| be.project_way(&p2, m));
        }
        self.projset_rounds(ui, p, pid, now.0);
        if looking {
            muted(ui, "Looking at the folder's repository...", 13.0);
        } else if !g["place"]["host"].is_null() {
            self.pulls_way(ui, p, &g["place"]);
        }
        ui.add_space(GAP);
    }

    /// how often the team goes on when the first version stands (rounds.rs), and the button that ends it while it does
    fn projset_rounds(&mut self, ui: &mut Ui, p: &Value, pid: &str, way: &str) {
        let busy = self.pj.busy.contains(pid);
        let now = crate::rounds::much(p);
        let m = crate::rounds::MUCH.iter().find(|m| m.0 == now).unwrap_or(&crate::rounds::MUCH[0]);
        let mut say = format!("When the first version stands, the team goes on: it uses the result as you would, puts right what is wrong and adds what is missed most.\n{}: {}", m.1, m.2);
        if now != "off" {
            say.push_str(if way == "click" { "\nNothing of it happens while finished work waits until you press Apply." } else { "\nIt works where finished work goes into the folder by itself." });
        }
        let (mut to, mut enough) = (None, false);
        lines(ui, |ui, l: &mut Lines| {
            let keep = super::permitui::seg_width(ui, &crate::rounds::MUCH.map(|m| m.1));
            super::teamui::wide(ui, l, "Rounds of improvement", &say, keep, |ui| {
                seg(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (w, name, tip) in crate::rounds::MUCH {
                            let b = seg_btn(ui, now == w, name, None).on_hover_text(tip);
                            probe(&format!("queue:rounds:{}", w), &b);
                            if b.clicked() && now != w && !busy {
                                to = Some(w);
                            }
                        }
                    });
                });
            });
            if let Some(t) = crate::rounds::state(p) {
                let last = p["rounds"]["stop"] == json!(true);
                if last {
                    l.line(ui, "", &t, "", 0.0, false, |_| ());
                } else {
                    enough = l.act(ui, "queue:enough", &t, "What is at work comes to its end, and no other round begins.", !busy, "Enough after this round");
                }
            }
        });
        let p2 = pid.to_string();
        if let Some(w) = to {
            self.pop(pid, "rounds", move |be| be.project_improve(&p2, w));
        } else if enough {
            self.pop(pid, "rounds", move |be| be.project_enough(&p2));
        }
    }

    /// the two checks that most teams want, what came of them, and those of the rare ones that are on
    fn projset_checks(&mut self, ui: &mut Ui, p: &Value, pid: &str, seen: &dyn Fn(&str) -> bool) {
        let busy = self.pj.busy.contains(pid);
        section(ui, "Checks", "What happens to a piece of work before it counts as done. Each check costs a little time, and those by a model use some of your plan.");
        ui.add_space(TIGHT);
        let (on, judging) = (crate::tested::on(p), crate::judged::on(p));
        let judge = crate::judged::judge_of(p, &Value::Null).map(|j| str_of(j, "name").to_string());
        let (mut test, mut jud) = (false, false);
        let r = ui.scope(|ui| {
            lines(ui, |ui, l| {
                test = l.switch(ui, "tests:self", "Test by itself", "On: every finished piece is tested, and what fails goes back to whoever made it. The test is found in the project.\nOff: work can be signed off without a test.", !busy, on);
                match &judge {
                    Some(j) => {
                        let say = format!("On: the {} looks at every finished piece before it goes into the folder.\nOff: only when the architect asks.", j);
                        jud = l.switch(ui, "queue:judging", "Judge every piece of code", &say, !busy, judging);
                    }
                    None => {
                        if l.go(ui, "projset:judge", "Judge every piece of code", "Nobody judges here yet. For that, add a role with \"judge\" or \"reviewer\" in its name.", "Team") {
                            self.open_tab(pid, Tab::Team);
                        }
                    }
                }
                self.rare_checks(ui, l, p, pid, seen);
            });
        });
        probe("tests:section", &r.response);
        if self.scroll_probe.as_deref() == Some("tests:section") {
            self.scroll_probe = None;
            r.response.scroll_to_me(Some(Align::Min));
        }
        let p2 = pid.to_string();
        if test {
            self.op(Op::Proj(POp::Saved { pid: pid.into(), roles: None }), move |be| be.project_testing(&p2, !on));
        } else if jud {
            self.pop(pid, "judging", move |be| be.project_judging(&p2, !judging));
        }
        if seen("cmd") {
            self.own_tests(ui, p, pid);
        }
        if on {
            let r = ui.add(egui::Label::new(RichText::new(crate::tested::state(p)).font(sans(13.0)).color(MUTED())).wrap());
            probe("tests:state", &r);
        }
        // the last runs on this project (any task)
        for (i, run) in p["testRuns"].as_array().into_iter().flatten().rev().take(3).enumerate() {
            let pass = run["pass"] == json!(true);
            let r = ui.horizontal_wrapped(|ui| {
                chip(ui, if pass { "passed" } else if run["timedOut"] == json!(true) { "timed out" } else { "failed" }, Some(if pass { OK() } else { BAD() }));
                let what = run["task"].as_str().map_or("no task".to_string(), |t| t.to_string());
                let of = run["sub"].as_str().map(|s| format!(" on {}", s)).unwrap_or_default();
                muted(ui, format!("{}, exit {}, by the {}{}, {}", what, run["exit"].as_i64().map_or("none".into(), |c| c.to_string()), str_of(run, "by"), of, ago(run["at"].as_u64().unwrap_or(0))), 12.5);
            });
            if i == 0 {
                probe("tests:last", &r.response);
            }
        }
        let unseen = p["testWaivers"].as_array().map(|a| a.iter().filter(|w| w["seen"] != json!(true)).count()).unwrap_or(0);
        if unseen > 0 {
            ui.horizontal_wrapped(|ui| {
                let t = if unseen == 1 { "One piece was signed off without a passing test. The board says why.".to_string() } else { format!("{} pieces were signed off without a passing test. The board says why.", unseen) };
                ui.label(RichText::new(t).font(bold(13.0)).color(BAD()));
                let b = button(ui, true, "Mark as seen");
                probe("tests:seen", &b);
                if b.clicked() {
                    let p2 = pid.to_string();
                    self.op(Op::Proj(POp::Saved { pid: pid.into(), roles: None }), move |be| be.project_waivers_seen(&p2));
                }
            });
        }
        ui.add_space(WIDE);
    }

    /// the checks that few teams need: those that `which` names
    fn rare_checks(&mut self, ui: &mut Ui, l: &mut Lines, p: &Value, pid: &str, which: &dyn Fn(&str) -> bool) {
        let busy = self.pj.busy.contains(pid);
        let alone = crate::second::alone(p);
        let one = |on: bool, t: &str| if on && alone { format!("{}\nThis project uses one maker only, so nothing of it happens yet.", on_off(t)) } else { on_off(t) };
        let (a, b, c, d) = (crate::second::on(p), crate::twomakers::on(p), crate::played::on(p), crate::stepup::on(p));
        let p2 = pid.to_string();
        if which("second") && l.switch(ui, "queue:second", "Another maker's model reads the plan first", &one(a, crate::second::SAY), !busy, a) {
            let p2 = p2.clone();
            self.pop(pid, "second", move |be| be.project_second(&p2, !a));
        }
        if which("two") && l.switch(ui, "queue:two", "Two makers build the piece that matters most", &one(b, crate::twomakers::SAY), !busy, b) {
            let p2 = p2.clone();
            self.pop(pid, "two", move |be| be.project_two(&p2, !b));
        }
        if which("tryout") && l.switch(ui, "queue:tryout", "Try it out before it is done", &on_off(crate::played::SAY), !busy, c) {
            let p2 = p2.clone();
            self.pop(pid, "tryout", move |be| be.project_tryout(&p2, !c));
        }
        if which("stepup") && l.switch(ui, "queue:stepup", "A stronger model takes over what keeps failing", &on_off(crate::stepup::SAY), !busy, d) {
            let p2 = p2.clone();
            self.pop(pid, "stepup", move |be| be.project_stepup(&p2, !d));
        }
        if which("wait") {
            let on = crate::checkin::waits(p);
            let say = "A card shows what the team made that you can try, here and on the phone.\nOn: the team then waits for your answer.\nOff: it goes on, and hears of a change you want in the middle of its work.";
            if l.switch(ui, "checkin:switch", "Wait for my answer when there is something to try", say, !busy, on)
                && let Err(e) = self.be.project_checkin_wait(pid, !on)
            {
                self.toast = Some((e, self.now() + 8.0));
            }
        }
    }
    fn projset_rare(&mut self, ui: &mut Ui, p: &Value, pid: &str, rest: &dyn Fn(&str) -> bool) {
        if ["second", "two", "tryout", "stepup", "wait"].iter().any(|k| rest(k)) {
            lines(ui, |ui, l| self.rare_checks(ui, l, p, pid, rest));
        }
        if rest("cmd") {
            self.own_tests(ui, p, pid);
        }
        // hidden checks (holdout.rs)
        setting(ui, "Hidden checks run with", "A command for the checks that the team does not see before it is done.", "The architect can give a task checks of its own that its role never sees. They run with this command once the work is finished. {checks_file} in it stands for the file with the checks.", |ui| {
            ui.horizontal_wrapped(|ui| {
                let cur = p["holdoutCmd"].as_str().unwrap_or(crate::holdout::DEFAULT_CMD).to_string();
                let d = self.pj.hcmd.entry(pid.to_string()).or_insert(cur.clone());
                let r = ui.add(fit_field_in(ui, d, "python -m pytest -q tests/hidden", "", mono(13.0)));
                probe("queue:hidden", &r);
                let new = d.clone();
                if new != cur {
                    let b = primary(ui, !self.pj.busy.contains(pid), "Save");
                    probe("queue:hidden:save", &b);
                    if b.clicked() {
                        let p2 = pid.to_string();
                        self.pop(pid, "holdout-cmd", move |be| be.project_holdout_cmd_set(&p2, &new));
                    }
                }
            });
        });
    }
    /// a test command of the owner's own, in place of the one that is found
    fn own_tests(&mut self, ui: &mut Ui, p: &Value, pid: &str) {
        let found = crate::tested::found(p);
        let saved_cmd = if found { String::new() } else { p["tests"]["cmd"].as_str().unwrap_or("").to_string() };
        let saved_t = p["tests"]["timeoutS"].as_u64().unwrap_or(crate::testrun::DEFAULT_TIMEOUT_S).to_string();
        let (mut cmd, mut tmo) = self.pj.tests_draft.get(pid).cloned().unwrap_or((saved_cmd.clone(), saved_t.clone()));
        let mut save = false;
        setting(ui, "Your own test command", "Runs in place of what Vabrik finds in the project. Leave it empty to have it found again.", "", |ui| {
            ui.horizontal_wrapped(|ui| {
                let te = ui.add(TextEdit::singleline(&mut cmd).font(mono(13.0)).desired_width((ui.available_width() - BOXED).max(160.0)).hint_text("Such as: python -m pytest -q"));
                probe("tests:cmd", &te);
                muted(ui, "seconds at most", 12.5);
                let tt = ui.add(fit_field_in(ui, &mut tmo, "86400", "", mono(13.0)));
                probe("tests:timeout", &tt);
                if cmd.trim() != saved_cmd.trim() || tmo.trim() != saved_t {
                    let b = primary(ui, !self.pj.busy.contains(pid), "Save");
                    probe("tests:save", &b);
                    save = b.clicked();
                }
            });
        });
        if cmd != saved_cmd || tmo != saved_t {
            self.pj.tests_draft.insert(pid.into(), (cmd.clone(), tmo.clone()));
        } else {
            self.pj.tests_draft.remove(pid);
        }
        if save && tmo.trim().parse::<u64>().is_err() {
            self.toast = Some(("Write the time as a number of seconds, such as 600.".into(), self.now() + 8.0));
        } else if save {
            self.pj.busy.insert(pid.into());
            let (p2, t) = (pid.to_string(), tmo.trim().parse().unwrap_or(0));
            // (what was written leaves the box when it is saved: projui.rs, Saved)
            self.pj.tests_sent = Some((pid.into(), (cmd.clone(), tmo)));
            self.op(Op::Proj(POp::Saved { pid: pid.into(), roles: None }), move |be| be.project_tests_set(&p2, &cmd, t));
        }
    }

    // ---------------------------------------------------------------- Records
    /// what is only read, now and then: one line for each page
    pub(super) fn records_tab(&mut self, ui: &mut Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        intro(ui, "What was asked, said, sent and measured in this project.", "None of it has to be looked at. It is kept so that you can see later what happened and why.");
        ui.add_space(TIGHT);
        let n = |k: &str| p[k].as_array().map_or(0, |a| a.len());
        let mut to = None;
        lines(ui, |ui, l| {
            for (t, name, key, under) in RECORDS {
                let says = match t {
                    Tab::Escalations => n("escalations"),
                    Tab::Sessions => n("sessions"),
                    Tab::Egress => n("egress"),
                    _ => 0,
                };
                if l.go(ui, key, name, under, &if says > 0 { says.to_string() } else { String::new() }) {
                    to = Some(t);
                }
            }
        });
        if let Some(t) = to {
            self.open_tab(&pid, t);
        }
    }
}
