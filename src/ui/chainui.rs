// Chain mode view: request, planning progress, plan/step board with lazily loaded transcripts, buttons, review, result
// with the git diff and Apply.
use super::convo::{self, Conv};
use super::theme::*;
use super::{App, ChainUi, Confirm, Op};
use crate::util::{basename, js_string, str_of};
use eframe::egui::{self, collapsing_header::CollapsingState, Id, RichText, TextEdit};
use serde_json::{json, Value};
use std::collections::HashSet;

/// what the planner is asked for, in the owner's words (the keys are qchain.py's)
fn planner_did(key: &str, now: bool) -> String {
    let (doing, did) = match key {
        "behaviour" => ("Saying in plain words what the change should do", "Said in plain words what the change should do"),
        "files" => ("Looking for the files it needs", "Looked for the files it needs"),
        "tests" => ("Working out the tests", "Worked out the tests"),
        "plan" => ("Writing the plan", "Wrote the plan"),
        _ => return format!("{} {}", if now { "Asking the planner:" } else { "Asked the planner:" }, key),
    };
    if now { doing } else { did }.to_string()
}
struct Try {
    n: Value,
    seconds: f64,
    changed: Value,
    result: String,
    name: String,
}
struct Step {
    i: u64,
    goal: String,
    files: Vec<String>,
    check: String,
    tries: Vec<Try>,
    started: bool,
    live: Option<(Value, String)>,
    test_fix: Option<Value>,
    state: String,
    seconds: f64,
}
struct Round {
    round: Value,
    answered: Value,
    findings: u64,
    acting: Value,
    list: Vec<Value>,
    repairs: Vec<Value>,
}
#[derive(Default)]
struct Fold {
    questions: Vec<String>,
    lint: Vec<Value>,
    steps: Vec<Step>,
    rounds: Vec<Round>,
    review_failed: Vec<Value>,
    gate: Option<Value>,
    chain_done: Option<Value>,
    done: Option<Value>,
    logs: Vec<String>,
    run_seen: bool,
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default()
}

fn fresh_steps(rec: &Value) -> Vec<Step> {
    rec["plan"]["steps"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(k, s)| Step {
            i: k as u64 + 1,
            goal: str_of(s, "goal").into(),
            files: strs(&s["files"]),
            check: if s["check"].is_null() { String::new() } else { js_string(&s["check"]) },
            tries: vec![],
            started: false,
            live: None,
            test_fix: None,
            state: String::new(),
            seconds: 0.0,
        })
        .collect()
}

fn step_at<'a>(f: &'a mut Fold, i: u64, e: Option<&Value>) -> &'a mut Step {
    let i = i.max(1);
    while (f.steps.len() as u64) < i {
        let k = f.steps.len() as u64 + 1;
        f.steps.push(Step {
            i: k,
            goal: e.map(|e| str_of(e, "goal").to_string()).unwrap_or_default(),
            files: e.map(|e| strs(&e["files"])).unwrap_or_default(),
            check: String::new(),
            tries: vec![],
            started: false,
            live: None,
            test_fix: None,
            state: String::new(),
            seconds: 0.0,
        });
    }
    &mut f.steps[i as usize - 1]
}

fn fold(rec: &Value) -> Fold {
    let mut f = Fold { steps: fresh_steps(rec), ..Default::default() };
    let state = str_of(rec, "state");
    for e in rec["events"].as_array().cloned().unwrap_or_default() {
        let ph = str_of(&e, "ph");
        match str_of(&e, "ev") {
            "plan_start" => {
                f = Fold { steps: fresh_steps(rec), ..Default::default() };
            }
            "plan_question" if ph == "plan" => f.questions.push(js_string(&e["key"])),
            "plan_lint" if ph == "plan" => f.lint.push(e["problems"].clone()),
            "run_start" => {
                let q = std::mem::take(&mut f.questions);
                let l = std::mem::take(&mut f.lint);
                f = Fold { steps: fresh_steps(rec), run_seen: true, questions: q, lint: l, ..Default::default() };
            }
            "step_start" if ph == "run" => step_at(&mut f, e["i"].as_u64().unwrap_or(1), Some(&e)).started = true,
            "step_attempt" if ph == "run" => {
                let s = step_at(&mut f, e["i"].as_u64().unwrap_or(1), None);
                s.started = true;
                s.live = Some((e["n"].clone(), basename(str_of(&e, "sessions"))));
            }
            "step_try" if ph == "run" => {
                let s = step_at(&mut f, e["i"].as_u64().unwrap_or(1), None);
                s.started = true;
                s.live = None;
                s.tries.push(Try {
                    n: e["n"].clone(),
                    seconds: e["seconds"].as_f64().unwrap_or(0.0),
                    changed: e["changed"].clone(),
                    result: if e["result"].is_null() { String::new() } else { js_string(&e["result"]) },
                    name: basename(str_of(&e, "sessions")),
                });
            }
            "test_fix_start" | "test_fix" if ph == "run" => step_at(&mut f, e["i"].as_u64().unwrap_or(1), None).test_fix = Some(e.clone()),
            "chain_done" => f.chain_done = Some(e.clone()),
            "review" => f.rounds.push(Round {
                round: e["round"].clone(),
                answered: e["answered"].clone(),
                findings: e["findings"].as_u64().unwrap_or(0),
                acting: e["acting"].clone(),
                list: e["list"].as_array().cloned().unwrap_or_default(),
                repairs: vec![],
            }),
            "review_failed" => f.review_failed.push(e.clone()),
            "repair" => {
                let pos = f.rounds.iter().position(|r| r.round == e["round"]);
                let k = match pos {
                    Some(k) => k,
                    None => {
                        f.rounds.push(Round { round: e["round"].clone(), answered: Value::Null, findings: 0, acting: Value::Null, list: vec![], repairs: vec![] });
                        f.rounds.len() - 1
                    }
                };
                f.rounds[k].repairs.push(e.clone());
            }
            "gate_done" => f.gate = Some(e.clone()),
            "done" if ph == "run" => f.done = Some(e.clone()),
            "log" => f.logs.push(js_string(&e["text"])),
            _ => {}
        }
    }
    let max_started = f.steps.iter().filter(|s| s.started).map(|s| s.i).max().unwrap_or(0);
    for s in f.steps.iter_mut() {
        let passed = s.tries.iter().any(|t| t.result.starts_with("PASS"));
        s.state = if passed {
            "passed"
        } else if !s.started {
            "pending"
        } else if state == "running" && s.i == max_started {
            "running"
        } else if state == "stopped" {
            "stopped"
        } else if state == "interrupted" {
            "interrupted"
        } else {
            "failed"
        }
        .into();
        s.seconds = s.tries.iter().map(|t| t.seconds).sum::<f64>() + 0.0; // never "-0 s"
    }
    f
}

fn yn(v: &Value) -> &'static str {
    match v {
        Value::Bool(true) => "pass",
        Value::Bool(false) => "FAIL",
        _ => "not run",
    }
}

impl App {
    pub(super) fn chain_wants_diff(&mut self) {
        let Some(id) = self.cur.clone() else { return };
        let Some(rec) = self.chains.get(&id) else { return };
        if str_of(rec, "state") != "done" || self.diffs.contains_key(&id) {
            return;
        }
        self.diffs.insert(id.clone(), None);
        let i2 = id.clone();
        self.op(Op::ChainDiff { id }, move |be| be.chain_diff(&i2));
    }

    /// a collapsible whose body is a transcript fetched on first open
    fn transcript(&mut self, ui: &mut egui::Ui, cid: &str, name: &str, key: &str, header: impl FnOnce(&mut egui::Ui)) {
        let id = Id::new(("cx", cid, key));
        let st = CollapsingState::load_with_default_open(ui.ctx(), id, false);
        // (an attempt that is over is read anew: of what was looked at before, the end is missing)
        let live = key.ends_with(".live");
        let tkey = format!("{}/{}{}", cid, name, if live { ".live" } else { "" });
        let open = st.is_open();
        st.show_header(ui, header).body(|ui| match self.transcripts.get(&tkey) {
            None | Some(None) => muted(ui, "Loading the transcript...", 12.0),
            Some(Some(Err(e))) => {
                notice(ui, "error", None, e, &[]);
                ui.label("")
            }
            Some(Some(Ok(h))) => {
                let mut c = Conv::default();
                c.load_history(h["history"].as_array().map(|a| a.as_slice()).unwrap_or(&[]));
                if c.items.is_empty() {
                    return muted(ui, "No transcript was saved for this chat.", 12.0);
                }
                let none = HashSet::new();
                let home = self.be.cfg.workspace.clone();
                let state = self.be.cfg.state_dir.clone();
                let mut rc = convo::Rc { sid: &tkey, home: &home, state: &state, flash: None, actions: vec![], back: false, nocode: false, busy_approvals: &none, screen_h: 800.0, now: 0.0, orch_unverified: None, flags: vec![], spoken: None };
                convo::render(ui, &c, &mut rc);
                ui.label("")
            }
        });
        // (there is more of it when it is opened again)
        if live && !open {
            self.transcripts.remove(&tkey);
        }
        if open && !self.transcripts.contains_key(&tkey) {
            self.transcripts.insert(tkey.clone(), None);
            let (c2, n2) = (cid.to_string(), name.to_string());
            self.op(Op::ChainStep { key: tkey }, move |be| be.chain_step(&c2, &n2));
        }
    }

    pub(super) fn chain_view(&mut self, ui: &mut egui::Ui, id: &str) {
        let Some(rec) = self.chains.get(id).cloned() else {
            muted(ui, "Loading the chain...", 13.0);
            return;
        };
        let f = fold(&rec);
        let state = str_of(&rec, "state").to_string();
        self.chain_ui.entry(id.to_string()).or_insert_with(|| ChainUi { gate: true, ..Default::default() });
        ui.add_space(WIDE);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Chain").font(display(20.0)).color(TEXT()));
            state_chip(ui, &state, crate::chain::state_name(&state));
            ui.add(egui::Label::new(RichText::new(str_of(&rec, "cwd")).font(sans(12.5)).color(MUTED())).truncate());
        });
        ui.add_space(TIGHT);
        if !str_of(&rec, "request").is_empty() {
            code_block(ui, str_of(&rec, "request"), 240.0, &[]);
        }
        let files = rec["files"].as_array().cloned().unwrap_or_default();
        if !files.is_empty() {
            ui.add_space(TIGHT);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
                for f in &files {
                    let (r, _) = super::attachui::chip(ui, str_of(f, "name"), f, &crate::attach::what(f), false);
                    super::uitest::probe(&format!("chain:file:{}", str_of(f, "name")), &r);
                    if r.on_hover_text(format!("{}\n{}\n{}", str_of(f, "name"), str_of(f, "say"), crate::os::SHOW)).clicked() {
                        let i = str_of(f, "id").to_string();
                        self.op(Op::Alert, move |be| be.attach_reveal(&i));
                    }
                }
            });
            for f in files.iter().filter(|f| f["good"] == json!(false)) {
                let r = ui.add(egui::Label::new(RichText::new(format!("{}: {}", str_of(f, "name"), str_of(f, "say"))).font(sans(12.0)).color(MUTED())).wrap());
                super::uitest::probe(&format!("chain:why:{}", str_of(f, "name")), &r);
            }
        }
        for x in strs(&rec["extras"]) {
            muted(ui, format!("Additional instruction: {}", x), 12.0);
        }
        if let Some(e) = rec["error"].as_str().filter(|s| !s.is_empty()) {
            notice(ui, if state == "stopped" || state == "interrupted" { "warn" } else { "error" }, None, e, &[]);
        }

        // planning progress
        if !f.questions.is_empty() || !f.lint.is_empty() || state == "planning" {
            ui.add_space(GAP);
            heading(ui, "Planning");
            let nq = f.questions.len();
            for (i, k) in f.questions.iter().enumerate() {
                let asking = state == "planning" && i == nq - 1;
                ui.horizontal(|ui| {
                    ui.spacing_mut().interact_size.y = 20.0;
                    if asking {
                        dot(ui, "working");
                    } else {
                        icon(ui, ic::CHECK, 11.0, OK());
                    }
                    ui.label(RichText::new(planner_did(k, asking)).font(sans(13.0)).color(if asking { TEXT() } else { MUTED() }));
                });
            }
            for p in &f.lint {
                if let Some(a) = p.as_array() {
                    ui.label(RichText::new(format!("Problems in the plan: {}", a.iter().map(js_string).collect::<Vec<_>>().join("; "))).font(sans(13.0)).color(WARN()));
                } else {
                    ui.label(RichText::new(if p == "clean" { "The plan was checked, and nothing is wrong with it.".to_string() } else { format!("The check of the plan says: {}", js_string(p)) }).font(sans(13.0)).color(OK()));
                }
            }
            if nq == 0 && f.lint.is_empty() {
                muted(ui, "starting (the work copy and the baseline tests come first, this can take a minute)...", 13.0);
            }
        }

        // plan board
        let has_steps = rec["plan"]["steps"].as_array().map(|a| !a.is_empty()).unwrap_or(false);
        if has_steps {
            let h = if f.run_seen || state == "running" || state == "done" { "Steps" } else { "Plan" };
            ui.add_space(GAP);
            heading(ui, h);
            let acc = &rec["plan"]["acceptance"];
            if acc.is_object() {
                let check = if acc["check"].is_null() || acc["check"] == json!("") { String::new() } else { format!("[{}]", js_string(&acc["check"])) };
                muted(ui, format!("Done when: {}  {}", if acc["behaviour"].is_null() { String::new() } else { js_string(&acc["behaviour"]) }, check), 12.0);
            }
            if rec["plan"]["clean"] != json!(true) && !rec["plan"]["lint"].is_null() {
                let l = &rec["plan"]["lint"];
                let t = if let Some(a) = l.as_array() { a.iter().map(js_string).collect::<Vec<_>>().join("; ") } else { js_string(l) };
                notice(ui, "warn", None, &format!("The plan still has problems, so it cannot be run: {}", t), &[]);
            }
            for s in &f.steps {
                self.step_block(ui, id, s);
            }
        }

        // buttons
        ui.add_space(TIGHT);
        self.chain_buttons(ui, id, &rec);
        let msg = self.chain_ui.get(id).and_then(|u| u.msg.clone());
        if let Some(m) = &msg {
            if state != "done" {
                notice(ui, "error", None, m, &[]);
            }
        }

        // review
        if !f.rounds.is_empty() || !f.review_failed.is_empty() || f.gate.is_some() {
            ui.add_space(GAP);
            heading(ui, "Review");
            for e in &f.review_failed {
                notice(ui, "warn", None, &format!("Review round {} failed: {}", js_string(&e["round"]), js_string(&e["reason"])), &[]);
            }
            for r in &f.rounds {
                self.round_block(ui, id, r);
            }
            if let Some(g) = &f.gate {
                muted(ui, format!("Gate: {}", js_string(&g["verdict"])), 12.0);
            }
        }

        // result
        if f.done.is_some() || f.chain_done.is_some() {
            self.result_block(ui, id, &rec, &f, msg.as_deref());
        }

        if !f.logs.is_empty() || !str_of(&rec, "stderr").is_empty() {
            let mut t = f.logs[f.logs.len().saturating_sub(200)..].join("\n");
            let se = str_of(&rec, "stderr");
            if !se.is_empty() && state != "done" {
                let tail: String = se.chars().rev().take(1500).collect::<Vec<_>>().into_iter().rev().collect();
                t.push_str("\n[stderr] ");
                t.push_str(&tail);
            }
            CollapsingState::load_with_default_open(ui.ctx(), Id::new(("qlog", id)), false)
                .show_header(ui, |ui| {
                    ui.label(RichText::new(format!("qchain log ({} lines)", f.logs.len())).font(sans(13.0)).color(MUTED()));
                })
                .body(|ui| code_block(ui, &t, 320.0, &[]));
        }
        ui.add_space(WIDE);
    }

    fn step_block(&mut self, ui: &mut egui::Ui, cid: &str, s: &Step) {
        let n = s.tries.len();
        let st = CollapsingState::load_with_default_open(ui.ctx(), Id::new(("cstep", cid, s.i)), false);
        st.show_header(ui, |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Step {}", s.i)).font(sans(13.0)));
                    state_chip(ui, &s.state, &s.state);
                    if n > 0 {
                        let so_far = if s.state == "running" { " so far" } else { "" };
                        ui.label(RichText::new(format!("{} s, {}{}", s.seconds.round(), plural(n, "attempt"), so_far)).font(sans(12.5)).color(MUTED()));
                    }
                });
                ui.add(egui::Label::new(RichText::new(&s.goal).font(sans(12.5)).color(MUTED())).truncate());
            });
        })
        .body(|ui| {
            if !s.files.is_empty() {
                muted(ui, "files the step may change", 11.0);
                ui.label(RichText::new(s.files.join(", ")).font(mono(12.0)));
            }
            if !s.check.is_empty() {
                muted(ui, "check", 11.0);
                code_block(ui, &s.check, 160.0, &[]);
            }
            if s.state == "running" {
                if let Some((ln, name)) = &s.live {
                    let key = format!("t{}.{}.live", s.i, js_string(ln));
                    let lnum = js_string(ln);
                    self.transcript(ui, cid, name, &key, |ui| {
                        ui.label(RichText::new(format!("Attempt {}", lnum)).font(sans(12.5)));
                        state_chip(ui, "running", "running");
                        ui.label(RichText::new("what it did so far (close and open it again for more)").font(sans(12.5)));
                    });
                } else {
                    muted(ui, "The transcript of an attempt appears when the attempt ends.", 12.0);
                }
            }
            if let Some(x) = &s.test_fix {
                let running = x["ev"] == json!("test_fix_start");
                let res = if x["result"].is_null() { String::new() } else { js_string(&x["result"]) };
                let cls = if running { "running" } else if res.starts_with("test corrected") { "passed" } else { "pending" };
                let label = if running { "running".to_string() } else { res.clone() };
                let extra = if !x["said"].is_null() && x["said"] != json!("") {
                    format!(", {}", js_string(&x["said"]))
                } else if !x["objection"].is_null() && x["objection"] != json!("") {
                    format!(", objection: {}", js_string(&x["objection"]))
                } else {
                    String::new()
                };
                let key = format!("tf{}.{}", s.i, str_of(x, "ev"));
                let name = basename(str_of(x, "sessions"));
                self.transcript(ui, cid, &name, &key, |ui| {
                    ui.label(RichText::new("test repair, ").font(sans(12.5)));
                    state_chip(ui, cls, &label);
                    ui.label(RichText::new(extra).font(sans(12.5)));
                });
            }
            for t in &s.tries {
                let ok = t.result.starts_with("PASS");
                let changed = match t.changed.as_array() {
                    Some(a) => a.iter().map(js_string).collect::<Vec<_>>().join(", "),
                    None => js_string(&t.changed),
                };
                let key = format!("t{}.{}", s.i, js_string(&t.n));
                let (nn, res, secs) = (js_string(&t.n), t.result.clone(), t.seconds.round());
                self.transcript(ui, cid, &t.name, &key, |ui| {
                    ui.label(RichText::new(format!("Attempt {}", nn)).font(sans(12.5)));
                    state_chip(ui, if ok { "passed" } else { "failed" }, &res);
                    ui.label(RichText::new(format!("{} s, changed {}", secs, changed)).font(sans(12.5)));
                });
            }
        });
    }

    fn round_block(&mut self, ui: &mut egui::Ui, cid: &str, r: &Round) {
        let head = if r.answered.is_null() {
            format!("Round {}", js_string(&r.round))
        } else {
            format!(
                "Round {}: {} of 3 reviews answered, {}, {} breaking with 2+ reviewers",
                js_string(&r.round),
                js_string(&r.answered),
                plural(r.findings as usize, "finding"),
                js_string(&r.acting)
            )
        };
        CollapsingState::load_with_default_open(ui.ctx(), Id::new(("cround", cid, js_string(&r.round))), false)
            .show_header(ui, |ui| {
                ui.label(RichText::new(head).font(sans(13.0)));
            })
            .body(|ui| {
                for x in &r.list {
                    let sev = js_string(&x["severity"]).to_uppercase();
                    let sev = if x["severity"].is_null() || sev.is_empty() { "unrated".to_string() } else { sev };
                    ui.horizontal_wrapped(|ui| {
                        state_chip(ui, if sev.starts_with("BREAK") { "failed" } else { "pending" }, &sev);
                        ui.label(RichText::new(js_string(&x["title"])).font(bold(12.5)));
                        let nrev = x["reviewers"].as_array().map(|a| a.len()).unwrap_or(0);
                        ui.label(RichText::new(format!("{}, {}", plural(nrev, "reviewer"), if x["acting"] == json!(true) { "repair attempted" } else { "not acted on" })).font(sans(12.5)));
                    });
                    if !x["symptom"].is_null() && x["symptom"] != json!("") {
                        muted(ui, js_string(&x["symptom"]), 12.0);
                    }
                }
                if r.repairs.is_empty() {
                    let acting = r.acting.as_f64().map(|a| a > 0.0).unwrap_or(r.acting == json!(true));
                    muted(ui, if acting { "Repairs are running..." } else { "Nothing to repair." }, 12.0);
                }
                for e in &r.repairs {
                    let res = js_string(&e["result"]);
                    let out = if res == "not real" {
                        let said = js_string(&e["said"]);
                        let said = said.strip_prefix("NOTREAL:").map(|s| s.trim_start().to_string()).unwrap_or(said);
                        format!("not real: {}", said)
                    } else {
                        res.clone()
                    };
                    let cls = if res == "fixed" { "passed" } else if res == "not real" { "pending" } else { "failed" };
                    let key = format!("p{}.{}", js_string(&e["round"]), js_string(&e["k"]));
                    let name = basename(str_of(e, "sessions"));
                    let (title, secs) = (js_string(&e["title"]), e["seconds"].as_f64().unwrap_or(0.0).round());
                    self.transcript(ui, cid, &name, &key, |ui| {
                        ui.label(RichText::new("repair, ").font(sans(12.5)));
                        ui.label(RichText::new(title).font(bold(12.5)));
                        state_chip(ui, cls, &out);
                        ui.label(RichText::new(format!("{} s", secs)).font(sans(12.5)));
                    });
                }
            });
    }

    fn chain_buttons(&mut self, ui: &mut egui::Ui, id: &str, rec: &Value) {
        let state = str_of(rec, "state").to_string();
        let active = state == "planning" || state == "running";
        let can_run = rec["plan"]["clean"] == json!(true) && ["plan_ready", "failed", "stopped", "interrupted"].contains(&state.as_str());
        let busy = self.chain_ui.get(id).map(|u| u.busy).unwrap_or(false);
        ui.horizontal_wrapped(|ui| {
            if active {
                if danger(ui, true, "Stop").clicked() {
                    let i2 = id.to_string();
                    self.op(Op::ChainCall { id: id.into() }, move |be| be.chain_stop(&i2));
                }
                return;
            }
            if can_run {
                let label = if state == "plan_ready" { "Run plan" } else { "Run plan again" };
                let rb = primary(ui, !busy, label);
                super::uitest::probe("runplan", &rb);
                if rb.clicked() {
                    let u = self.chain_ui.get_mut(id).unwrap();
                    u.busy = true;
                    u.msg = None;
                    let gate = u.gate;
                    let i2 = id.to_string();
                    self.op(Op::ChainCall { id: id.into() }, move |be| be.chain_run(&i2, gate));
                }
                let u = self.chain_ui.get_mut(id).unwrap();
                tick(ui, true, &mut u.gate, RichText::new("Review the result after the steps pass").font(sans(12.5)));
            }
        });
        if !active {
            if state != "done" {
                ui.horizontal(|ui| {
                    let u = self.chain_ui.get_mut(id).unwrap();
                    ui.add(TextEdit::multiline(&mut u.extra).hint_text("Extra instruction for the planner (optional)").desired_rows(2).desired_width(ui.available_width() - 110.0));
                    if button(ui, !busy, "Plan again").clicked() {
                        let u = self.chain_ui.get_mut(id).unwrap();
                        u.busy = true;
                        u.msg = None;
                        // (it leaves the box when the new plan has begun)
                        let extra = u.extra.clone();
                        u.sent = Some(extra.clone());
                        let i2 = id.to_string();
                        self.op(Op::ChainCall { id: id.into() }, move |be| be.chain_replan(&i2, &extra));
                    }
                });
            }
            ui.add_space(TIGHT);
            if danger(ui, true, "Discard").clicked() {
                let title: String = crate::chain::chain_title(rec).chars().take(40).collect();
                self.confirm = Some(Confirm::DeleteChain { id: id.into(), title: format!("Chain: {}", title) });
            }
        }
    }

    fn result_block(&mut self, ui: &mut egui::Ui, id: &str, rec: &Value, f: &Fold, msg: Option<&str>) {
        let d = f.done.clone().unwrap_or(json!({}));
        let cd = f.chain_done.clone().unwrap_or(json!({}));
        let open: Vec<Value> = f.gate.as_ref().and_then(|g| g["open_findings"].as_array().cloned()).unwrap_or_default();
        let rl = ui.label(RichText::new("Result").font(display(15.5)).color(TEXT()));
        if self.scroll_probe.as_deref() == Some("result") {
            self.scroll_probe = None;
            rl.scroll_to_me(Some(egui::Align::Min));
        }
        let ok = d["ok"] == json!(true);
        let pick = |k: &str| if !d[k].is_null() { d[k].clone() } else { cd[k].clone() };
        let q = |v: Value| if v.is_null() { "?".to_string() } else { js_string(&v) };
        let gate = if !d["gate"].is_null() {
            js_string(&d["gate"])
        } else {
            f.gate.as_ref().map(|g| js_string(&g["verdict"])).unwrap_or("not run".into())
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            chip(ui, if ok { "passed" } else { "not passed" }, Some(if ok { OK() } else { BAD() }));
            let (sp, of) = (pick("steps_passed"), pick("of"));
            chip(ui, &format!("{} of {} steps", q(sp.clone()), q(of.clone())), Some(if sp == of { OK() } else { BAD() }));
            for k in ["acceptance", "suite"] {
                let v = pick(k);
                let col = match v {
                    Value::Bool(true) => OK(),
                    Value::Bool(false) => BAD(),
                    _ => MUTED(),
                };
                chip(ui, &format!("{}: {}", k, yn(&v)), Some(col));
            }
            chip(ui, &plural(open.len(), "open finding"), Some(if open.is_empty() { MUTED() } else { WARN() }));
        });
        muted(ui, format!("Gate: {}", gate), 12.5);
        for o in &open {
            ui.label(RichText::new(format!("{} [{}] {}", js_string(&o["title"]), if o["severity"].is_null() { "?".into() } else { js_string(&o["severity"]) }, js_string(&o["symptom"]))).font(sans(12.5)));
        }
        if let Some(w) = d["work"].as_str() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Work copy").font(sans(12.5)).color(MUTED()));
                ui.add(egui::Label::new(RichText::new(w).font(sans(12.5)).color(TEXT())).truncate());
            });
        }
        if str_of(rec, "state") != "done" {
            return;
        }
        ui.add_space(TIGHT);
        match self.diffs.get(id) {
            None | Some(None) => {
                muted(ui, "Loading the diff...", 12.0);
            }
            Some(Some(Err(e))) => notice(ui, "error", None, e, &[]),
            Some(Some(Ok(v))) => {
                if v["truncated"] == json!(true) {
                    notice(ui, "warn", None, "The diff is very long and is cut here. The work copy has all of it.", &[]);
                }
                diff_block(ui, &diff_lines(str_of(v, "diff")), 420.0);
            }
        }
        if rec["applied"].is_object() {
            let files = rec["applied"]["files"].as_array().cloned().unwrap_or_default();
            let list: Vec<String> = files.iter().map(|x| format!("{} {}", js_string(&x["status"]), js_string(&x["path"]))).collect();
            notice(ui, "info", None, &format!("Applied {} to {}: {}", plural(files.len(), "file"), str_of(rec, "cwd"), list.join(", ")), &[]);
        } else {
            let busy = self.chain_ui.get(id).map(|u| u.busy).unwrap_or(false);
            let tip = format!("Copies the changed files into {}. Refused if you changed those files since the chain started.", str_of(rec, "cwd"));
            let ab = primary(ui, !busy, "Apply to folder").on_hover_text(tip);
            super::uitest::probe("apply", &ab);
            if self.scroll_probe.as_deref() == Some("apply") {
                self.scroll_probe = None;
                ab.scroll_to_me(Some(egui::Align::Max));
            }
            if ab.clicked() {
                if let Some(u) = self.chain_ui.get_mut(id) {
                    u.busy = true;
                    u.msg = None;
                }
                let i2 = id.to_string();
                self.op(Op::ChainCall { id: id.into() }, move |be| be.chain_apply(&i2));
            }
            if let Some(m) = msg {
                notice(ui, "error", None, m, &[]);
            }
        }
    }
}

/// unified diff text as (kind, line) for diff_block: 'h' header, '+', '-', ' '
pub fn diff_lines(text: &str) -> Vec<(char, String)> {
    let mut lines: Vec<(char, String)> = text
        .split('\n')
        .map(|l| {
            let k = if ["diff ", "index ", "--- ", "+++ ", "@@", "new file", "deleted file"].iter().any(|p| l.starts_with(p)) {
                'h'
            } else if l.starts_with('+') {
                '+'
            } else if l.starts_with('-') {
                '-'
            } else {
                ' '
            };
            (k, l.to_string())
        })
        .collect();
    if text.trim().is_empty() {
        lines.push(('h', "(no changes)".into()));
    }
    lines
}