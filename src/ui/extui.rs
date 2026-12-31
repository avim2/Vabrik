// The window's side of egress (egress.rs), the scoreboard (score.rs) and long runs (runs.rs): the project's Egress and
// Score tabs, the roster's model suggestions and the test-pack button, the Long runs settings, the morning summary and the
// owner's presence (away / back).
use super::projui::{badge, POp, Tab};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, RichText};
use serde_json::{json, Value};
use std::collections::HashMap;

#[derive(Default)]
pub struct ExtState {
    pub records: Vec<Value>,
    pub score_all: bool,
    pub runs: Value,
    pub morning: Option<Value>,
    pub morning_seen: bool,
    pub info: HashMap<String, Option<Result<Value, String>>>,
    pub files: HashMap<String, Option<Result<Value, String>>>,
    pub pack_path: HashMap<String, String>,
    pub pack_status: HashMap<String, Vec<String>>,
    pub pack_result: HashMap<String, Value>,
    pub last_active: f64,
    pub absent: bool,
    pub back_sent: bool,
}

pub enum XOp {
    Info { pid: String },
    File { sha: String },
    Act { pid: String },
    Runs,
    Pack { pid: String },
}

fn size_text(n: u64) -> String {
    if n < 1024 {
        format!("{} B", n)
    } else if n < 1024 * 1024 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / 1048576.0)
    }
}
fn ms_text(v: &Value) -> String {
    match v.as_f64() {
        None => "-".into(),
        Some(ms) if ms < 60_000.0 => format!("{:.0} s", ms / 1000.0),
        Some(ms) => format!("{:.1} min", ms / 60_000.0),
    }
}
fn cost_text(v: &Value) -> String {
    v.as_f64().map(|c| format!("${:.3}", c)).unwrap_or_else(|| "-".into())
}

impl App {
    pub(super) fn on_ext_event(&mut self, ev: &Value) -> bool {
        match str_of(ev, "t") {
            "scoreboard" => {
                self.pj.ext.records = ev["records"].as_array().cloned().unwrap_or_default();
                true
            }
            "runs" => {
                if !self.runs_newer(ev) {
                    return true;
                }
                self.pj.ext.runs = ev.clone();
                if ev["away"].is_null() {
                    self.pj.ext.back_sent = false;
                }
                true
            }
            "morning" => {
                self.pj.ext.morning = Some(ev["summary"].clone());
                self.pj.ext.morning_seen = false;
                // the day starts on the For you page (Esc or its row in the sidebar goes back to what was open)
                if self.msg.trim().is_empty() {
                    self.open_inbox();
                }
                true
            }
            "testpack" => {
                let pid = str_of(ev, "pid").to_string();
                let st = self.pj.ext.pack_status.entry(pid.clone()).or_default();
                if let Some(t) = ev["text"].as_str() {
                    st.push(t.to_string());
                }
                if ev["done"] == json!(true) {
                    let r = &ev["result"];
                    st.push(if r["error"].is_string() { format!("Stopped: {}", str_of(r, "error")) } else { format!("Done: {} of {} passed. Results in {}", r["passed"], r["total"], str_of(r, "folder")) });
                    self.pj.ext.pack_result.insert(pid, r.clone());
                }
                true
            }
            _ => false,
        }
    }

    /// a reply can be overtaken by a later event: the older view must not replace the newer one
    fn runs_newer(&self, v: &Value) -> bool {
        v["seq"].as_u64().unwrap_or(u64::MAX) >= self.pj.ext.runs["seq"].as_u64().unwrap_or(0)
    }

    pub(super) fn on_ext_op(&mut self, op: XOp, r: Result<Value, String>) {
        match op {
            XOp::Info { pid } => {
                self.pj.ext.info.insert(pid, Some(r));
            }
            XOp::File { sha } => {
                self.pj.ext.files.insert(sha, Some(r));
            }
            XOp::Act { pid } => {
                self.pj.busy.remove(&pid);
                if let Err(e) = r {
                    self.pj.note.insert(pid, (e, true));
                }
            }
            XOp::Runs => match r {
                Ok(v) if self.runs_newer(&v) => self.pj.ext.runs = v,
                Ok(_) => {}
                Err(e) => self.alert = Some(e),
            },
            XOp::Pack { pid } => {
                self.pj.busy.remove(&pid);
                match r {
                    Ok(v) => {
                        self.pj.ext.pack_status.insert(pid, vec![format!("Started run {} ({}).", str_of(&v, "run"), plural(v["tasks"].as_u64().unwrap_or(0) as usize, "task"))]);
                    }
                    Err(e) => {
                        self.pj.ext.pack_status.insert(pid, vec![format!("Not started: {}", e)]);
                    }
                }
            }
        }
    }

    fn load_egress_info(&mut self, pid: &str) {
        self.pj.ext.info.insert(pid.to_string(), None);
        let p2 = pid.to_string();
        self.op(Op::Proj(POp::Ext(XOp::Info { pid: pid.to_string() })), move |be| be.project_egress_info(&p2));
    }

    // ---------------------------------------------------------------- Egress tab
    /// every send to a cloud model, with the files it carried, the secrets scan, the per-provider switch
    pub(super) fn egress_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        intro(ui, "Every send to a cloud model, checked for secrets before it leaves.", "Every send to Claude (Claude Code CLI), Gemini (Antigravity CLI), Codex (Codex CLI), Devin (Devin CLI) or a paid service is checked before it leaves: a provider you switched off gets nothing, and a possible secret (API key, token, private key, .env-style secret, high-entropy string, a file named like a secret) stops the send until you decide. Each entry shows the files it carried with their SHA-256; the text stays on this PC.");
        ui.add_space(TIGHT);
        // the per-provider switch
        let busy = self.pj.busy.contains(&pid);
        let r = ui.horizontal_wrapped(|ui| {
            for (prov, name, short) in [("claude", "Claude (Anthropic)", "Claude"), ("gemini", "Gemini (Google)", "Gemini"), ("codex", "Codex (OpenAI)", "Codex"), ("devin", "Devin (Cognition)", "Devin"), ("service", "Paid services", "paid services")] {
                let off = p["egressOff"][prov] == json!(true);
                chip(ui, &format!("{}: {}", name, if off { "OFF" } else { "on" }), Some(if off { BAD() } else { OK() }));
                let b = if off { primary(ui, !busy, &format!("Switch {} on", short)) } else { danger(ui, !busy, &format!("Cut {} now", short)) };
                let b = b.on_hover_text(if off { "New turns may start again." } else { "Stops this project's running turns on this provider at once and refuses every send until you switch it back on." });
                probe(&format!("egress:switch:{}", prov), &b);
                if b.clicked() {
                    self.pj.busy.insert(pid.clone());
                    let (p2, pr) = (pid.clone(), prov.to_string());
                    self.op(Op::Proj(POp::Ext(XOp::Act { pid: pid.clone() })), move |be| be.project_provider_switch(&p2, &pr, !off));
                }
                ui.add_space(GAP);
            }
        });
        probe("egress:switches", &r.response);
        ui.add_space(TIGHT);
        // instruction files the CLIs may load by themselves
        if !self.pj.ext.info.contains_key(&pid) {
            self.load_egress_info(&pid);
        }
        let info = self.pj.ext.info.get(&pid).cloned().flatten();
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Project instruction files the CLIs may load on their own").font(bold(12.5)).color(TEXT()));
                if ui.small_button("refresh").clicked() {
                    self.load_egress_info(&pid);
                }
            });
            match &info {
                None => {
                    muted(ui, "Looking...", 12.0);
                }
                Some(Err(e)) => notice(ui, "error", None, e, &[]),
                Some(Ok(v)) => {
                    let files = v["files"].as_array().cloned().unwrap_or_default();
                    if files.is_empty() {
                        muted(ui, "None in this folder (CLAUDE.md, AGENTS.md, GEMINI.md, .agents rules or skills, .claude settings).", 12.0);
                    }
                    for f in &files {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(str_of(f, "path")).font(mono(11.5)).color(TEXT()));
                            ui.label(RichText::new(format!("{}, sha256 {}", size_text(f["bytes"].as_u64().unwrap_or(0)), &str_of(f, "sha").chars().take(12).collect::<String>())).font(mono(11.0)).color(MUTED()));
                        });
                    }
                    ui.label(RichText::new(format!("Claude: {}", str_of(v, "claude"))).font(sans(12.0)).color(if v["allowed"] == json!(true) { WARN() } else { OK() }));
                    ui.label(RichText::new(format!("Gemini: {}", str_of(v, "gemini"))).font(sans(12.0)).color(WARN()));
                    ui.label(RichText::new(format!("Codex: {}", str_of(v, "codex"))).font(sans(12.0)).color(if v["allowed"] == json!(true) { WARN() } else { OK() }));
                    ui.label(RichText::new(format!("Devin: {}", str_of(v, "devin"))).font(sans(12.0)).color(if v["allowed"] == json!(true) { WARN() } else { OK() }));
                    muted(ui, "Policy: \"Cloud CLIs may load project instruction files\" (Policies tab), off by default.", 11.0);
                }
            }
        });
        probe("egress:instr", &r.response);
        // withheld files and false positives
        let wh = p["egressWithheld"]["files"].as_array().cloned().unwrap_or_default();
        if !wh.is_empty() {
            ui.add_space(TIGHT);
            let r = card_edge(BAD()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("{} kept from {}, because {} may hold a secret", if wh.len() == 1 { "1 file is".into() } else { format!("{} files are", wh.len()) }, crate::projects::provider_name(str_of(&p["egressWithheld"], "provider")), if wh.len() == 1 { "it" } else { "they" })).font(bold(12.5)).color(BAD()));
                for (i, w) in wh.iter().enumerate().take(40) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(str_of(w, "rel")).font(mono(11.5)).color(TEXT()));
                        for h in w["hits"].as_array().cloned().unwrap_or_default().iter().take(3) {
                            ui.label(RichText::new(format!("{} {}", str_of(h, "label"), str_of(h, "masked"))).font(sans(11.5)).color(WARN()));
                        }
                        let b = ui.small_button("Let it be read once");
                        probe(&format!("egress:allowonce:{}", i), &b);
                        if b.on_hover_text("Lets the model read this file in its next answer, once").clicked() {
                            let (p2, path, sha) = (pid.clone(), str_of(w, "path").to_string(), str_of(w, "sha").to_string());
                            self.op(Op::Proj(POp::Ext(XOp::Act { pid: pid.clone() })), move |be| be.project_egress_allow_file(&p2, &path, &sha));
                        }
                        let b = ui.small_button("Not a secret");
                        probe(&format!("egress:fp:{}", i), &b);
                        if b.on_hover_text("Lets every model of this project read this file from now on. Undo it in the list below.").clicked() {
                            let (p2, hits) = (pid.clone(), w["hits"].as_array().cloned().unwrap_or_default());
                            self.op(Op::Proj(POp::Ext(XOp::Act { pid: pid.clone() })), move |be| be.project_egress_fp(&p2, &hits));
                        }
                    });
                }
            });
            probe("egress:withheld", &r.response);
        }
        let fps = p["egressFp"].as_array().cloned().unwrap_or_default();
        if !fps.is_empty() {
            ui.add_space(TIGHT);
            ui.collapsing(format!("Marked as not a secret ({})", fps.len()), |ui| {
                for f in &fps {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} {} in {}", str_of(f, "rule"), str_of(f, "masked"), str_of(f, "where"))).font(sans(11.5)).color(MUTED()));
                        if ui.small_button("remove").clicked() {
                            let (p2, fp) = (pid.clone(), str_of(f, "fp").to_string());
                            self.op(Op::Proj(POp::Ext(XOp::Act { pid: pid.clone() })), move |be| be.project_egress_fp_remove(&p2, &fp));
                        }
                    });
                }
            });
        }
        ui.add_space(GAP);
        // the log
        let list = p["egress"].as_array().map(Vec::as_slice).unwrap_or_default();
        // (a row that is out of sight keeps its place, and each column its width: 200 of them take long to lay out)
        let mid = ui.scope_id().with(("egress-rows", &pid));
        let (had, high, mut wide): (usize, f32, [f32; 7]) = ui.data(|d| d.get_temp(mid)).unwrap_or_default();
        let (known, seen) = (had == list.len() && high > 0.0, ui.clip_rect().expand(200.0).y_range());
        if !known {
            wide = [0.0; 7];
        }
        let mut row_h = high;
        if list.is_empty() {
            muted(ui, if p["cloudRoles"] == json!(true) { "Nothing sent yet." } else { "This project has no cloud roles: nothing leaves this PC." }, 12.0);
        }
        let mut load = None;
        let mut fopen: Option<String> = None;
        let r = ui.scope(|ui| {
            if list.is_empty() {
                return;
            }
            egui::Grid::new(("egress", &pid)).num_columns(7).spacing([10.0, 4.0]).striped(true).show(ui, |ui| {
                for h in ["when", "role", "model", "kind", "size", "check", ""] {
                    ui.label(RichText::new(h).font(sans(11.0)).color(MUTED()));
                }
                ui.end_row();
                for (i, e) in list.iter().rev().take(200).enumerate() {
                    let top = ui.cursor().top();
                    if known && i > 0 && (top + high < seen.min || top > seen.max) {
                        wide.iter().for_each(|w| _ = ui.allocate_space(egui::vec2(*w, high)));
                        ui.end_row();
                        continue;
                    }
                    let n = e["n"].as_u64().unwrap_or(0);
                    let mut cells = [0.0f32; 7];
                    cells[0] = ui.label(RichText::new(ago(e["at"].as_u64().unwrap_or(0))).font(sans(12.0)).color(MUTED())).rect.width();
                    cells[1] = ui.label(RichText::new(str_of(e, "role")).font(sans(12.0)).color(TEXT())).rect.width();
                    let c = ui.horizontal(|ui| {
                        badge(ui, str_of(&e["model"], "provider"));
                        ui.label(RichText::new(str_of(e, "modelLabel")).font(sans(12.0)).color(TEXT()));
                    });
                    cells[2] = c.response.rect.width();
                    row_h = c.response.rect.height().max(ui.spacing().interact_size.y);
                    cells[3] = ui.label(RichText::new(str_of(e, "kind")).font(sans(12.0)).color(ACCENT())).rect.width();
                    cells[4] = ui.label(RichText::new(size_text(e["bytes"].as_u64().unwrap_or(0))).font(mono(11.5)).color(TEXT())).rect.width();
                    let d = str_of(e, "decision");
                    let col = match d {
                        "blocked" | "provider-off" | "seen-after-send" => BAD(),
                        "allowed-once" | "auto+" | "false-positive" | "withheld" | "may-send" => WARN(),
                        _ => OK(),
                    };
                    let nf = e["files"].as_array().map(|a| a.len()).unwrap_or(0);
                    let nh = e["hits"].as_array().map(|a| a.len()).unwrap_or(0);
                    let c = chip(ui, &format!("{}{}{}", if d.is_empty() { "sent" } else { d }, if nf > 0 { format!(", {}", plural(nf as usize, "file")) } else { String::new() }, if nh > 0 { format!(", {}", plural(nh as usize, "possible secret")) } else { String::new() }), Some(col));
                    cells[5] = c.rect.width();
                    if i == 0 {
                        probe("egress:check:0", &c);
                    }
                    let open = self.pj.egress.contains_key(&(pid.clone(), n));
                    let l = tlink(ui, if open { "hide" } else { "show text" });
                    cells[6] = l.rect.width();
                    wide.iter_mut().zip(cells).for_each(|(w, c)| *w = w.max(c));
                    if i == 0 {
                        probe("egress:show:0", &l);
                    }
                    if l.clicked() {
                        load = Some((n, open));
                    }
                    ui.end_row();
                }
            });
        });
        ui.data_mut(|d| d.insert_temp(mid, (list.len(), row_h, wide)));
        probe("egresslist", &r.response);
        if let Some((n, open)) = load {
            if open {
                self.pj.egress.remove(&(pid.clone(), n));
            } else {
                self.pj.egress.insert((pid.clone(), n), None);
                let p2 = pid.clone();
                self.op(Op::Proj(POp::Egress { pid: pid.clone(), n }), move |be| be.project_egress_text(&p2, n));
            }
        }
        let mut shown: Vec<(u64, Option<Result<Value, String>>)> = self.pj.egress.iter().filter(|((p2, _), _)| *p2 == pid).map(|((_, n), v)| (*n, v.clone())).collect();
        shown.sort_by_key(|x| std::cmp::Reverse(x.0));
        for (n, v) in shown {
            ui.add_space(TIGHT);
            let e = list.iter().find(|e| e["n"].as_u64() == Some(n)).cloned().unwrap_or(json!({}));
            muted(ui, format!("Send #{}, {}, {}", n, str_of(&e, "kind"), str_of(&e, "decision")), 12.0);
            for h in e["hits"].as_array().cloned().unwrap_or_default() {
                ui.label(RichText::new(format!("{}: {} in {}", str_of(&h, "label"), str_of(&h, "masked"), str_of(&h, "where"))).font(sans(12.0)).color(WARN()));
            }
            for (j, f) in e["files"].as_array().cloned().unwrap_or_default().iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(str_of(f, "path")).font(mono(11.5)).color(TEXT()));
                    if !str_of(f, "sha").is_empty() {
                        ui.label(RichText::new(format!("sha256 {}", str_of(f, "sha"))).font(mono(10.5)).color(MUTED()));
                    }
                    let sha = str_of(f, "sha").to_string();
                    if sha.len() == 64 {
                        let l = tlink(ui, if self.pj.ext.files.contains_key(&sha) { "hide file" } else { "view file" });
                        probe(&format!("egress:file:{}", j), &l);
                        if l.clicked() {
                            fopen = Some(sha);
                        }
                    }
                });
                if let Some(Some(r)) = self.pj.ext.files.get(str_of(f, "sha")).cloned() {
                    match r {
                        Ok(v) => {
                            let r = ui.scope(|ui| code_block(ui, str_of(&v, "text"), 180.0, &[])).response;
                            probe("egress:filetext", &r);
                        }
                        Err(e) => notice(ui, "error", None, &e, &[]),
                    }
                }
            }
            match v {
                None => {
                    muted(ui, "Loading...", 12.0);
                }
                Some(Err(e)) => notice(ui, "error", None, &e, &[]),
                Some(Ok(v)) => {
                    let r = ui.scope(|ui| code_block(ui, str_of(&v, "text"), 200.0, &[])).response;
                    probe("egresstext", &r);
                }
            }
        }
        if let Some(sha) = fopen {
            if self.pj.ext.files.contains_key(&sha) {
                self.pj.ext.files.remove(&sha);
            } else {
                self.pj.ext.files.insert(sha.clone(), None);
                let (p2, s2) = (pid.clone(), sha.clone());
                self.op(Op::Proj(POp::Ext(XOp::File { sha })), move |be| be.project_egress_file(&p2, &s2));
            }
        }
    }

    // ---------------------------------------------------------------- Score tab
    pub(super) fn score_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        intro(ui, "How each model really did, one record per finished task.", "One record per finished task: the model and role, the task's kind, the tests, the hidden checks, the review verdict, whether the architect accepted it, time, tokens and cost. A pass is accepted work that no check said was wrong. Suggestions in the roster come from here; you always pick.");
        ui.add_space(TIGHT);
        ui.horizontal(|ui| {
            seg(ui, |ui| for (all, label, key) in [(false, "This project", "score:mine"), (true, "All projects", "score:all")] {
                let b = seg_btn(ui, self.pj.ext.score_all == all, label, None);
                probe(key, &b);
                if b.clicked() {
                    self.pj.ext.score_all = all;
                }
            });
        });
        let scope = if self.pj.ext.score_all { None } else { Some(pid.as_str()) };
        let table = crate::score::table(&self.pj.ext.records, scope);
        ui.add_space(TIGHT);
        if table.is_empty() {
            muted(ui, "No finished tasks yet. A test pack (Team tab) fills this quickly.", 12.0);
        }
        let r = ui.scope(|ui| {
            if table.is_empty() {
                return;
            }
            // (a narrow page leaves out what matters least; the pointer on the model says it)
            let w = ui.available_width();
            let heads: Vec<&str> = [("kind", 0.0), ("model", 0.0), ("pass", 0.0), ("of", 0.0), ("typical time", 580.0), ("confidence", 660.0), ("typical cost", 740.0), ("tokens", 800.0)].into_iter().filter(|h| w >= h.1).map(|h| h.0).collect();
            egui::Grid::new(("score", &pid, self.pj.ext.score_all)).num_columns(heads.len()).spacing([PAD, TIGHT]).striped(true).show(ui, |ui| {
                for h in &heads {
                    ui.label(RichText::new(*h).font(sans(11.0)).color(MUTED()));
                }
                ui.end_row();
                for row in &table {
                    let rest = [("confidence", str_of(row, "confidence").to_string()), ("typical time", ms_text(&row["medianMs"])), ("typical cost", cost_text(&row["medianCost"])), ("tokens", row["tokens"].to_string())];
                    ui.label(RichText::new(str_of(row, "kind")).font(sans(12.0)).color(ACCENT()));
                    ui.horizontal(|ui| {
                        badge(ui, str_of(row, "provider"));
                        ui.label(RichText::new(str_of(row, "label")).font(sans(12.0)).color(TEXT()));
                    })
                    .response
                    .on_hover_text(rest.iter().map(|r| format!("{}: {}", r.0, r.1)).collect::<Vec<_>>().join("\n"));
                    ui.horizontal(|ui| {
                        let v = row["rate"].as_f64().unwrap_or(0.0) as f32;
                        gauge(ui, 70.0, v, if v >= 0.8 { OK() } else if v >= 0.5 { WARN() } else { BAD() });
                        ui.label(RichText::new(format!("{:.0}%", v * 100.0)).font(din(13.5)).color(TEXT()));
                    });
                    ui.label(RichText::new(format!("{}{}", row["n"], if row["packs"].as_u64().unwrap_or(0) > 0 { format!(" ({} pack)", row["packs"]) } else { String::new() })).font(mono(12.0)).color(TEXT()));
                    for h in &heads[4..] {
                        let t = rest.iter().find(|r| r.0 == *h).map(|r| r.1.as_str()).unwrap_or("");
                        ui.label(if *h == "confidence" { RichText::new(t).font(sans(12.0)).color(MUTED()) } else { RichText::new(t).font(mono(12.0)).color(TEXT()) });
                    }
                    ui.end_row();
                }
            });
        });
        probe("score:table", &r.response);
        ui.add_space(GAP);
        ui.collapsing("Recent records", |ui| {
            for r in self.pj.ext.records.iter().rev().filter(|r| scope.map(|p| r["pid"] == json!(p)).unwrap_or(true)).take(60) {
                ui.horizontal_wrapped(|ui| {
                    chip(ui, if r["pass"] == json!(true) { "pass" } else { "fail" }, Some(if r["pass"] == json!(true) { OK() } else { BAD() }));
                    ui.label(RichText::new(format!("{}, {}, {} ({})", str_of(r, "title"), str_of(r, "kind"), str_of(r, "role"), str_of(r, "modelLabel"))).font(sans(12.0)).color(TEXT()));
                    ui.label(RichText::new(format!("tests {}, hidden {}, verdict {}, {}", str_of(r, "tests"), str_of(r, "holdout"), str_of(r, "verdict"), if r["source"] == json!("test-pack") { "test pack" } else { str_of(r, "project") })).font(sans(11.0)).color(MUTED()));
                });
            }
        });
    }

    /// the roster row's "Suggest" menu: models ranked for the role's kind (never applied without the owner's click)
    pub(super) fn suggest_menu(&self, ui: &mut egui::Ui, rec: &Value, i: usize, role: &Value) -> Option<Value> {
        let mut pick = None;
        let kind = crate::score::role_kind(role, crate::board::contract_for(rec, str_of(role, "name")));
        let list = crate::score::rank(&self.pj.ext.records, kind, None, &self.pj.catalogue);
        let r = ui.menu_button(RichText::new("Suggest").font(din(12.5)).color(ACCENT()), |ui| {
            ui.set_min_width(380.0);
            ui.label(RichText::new(format!("Models for {} work (from the scoreboard; you pick)", kind)).font(bold(12.0)).color(TEXT()));
            muted(ui, &format!("Its model now. {}.", crate::track::of_role(&self.pj.ext.records, rec, role)), 12.0);
            for (j, m) in list.iter().take(10).enumerate() {
                let measured = m["basis"] == json!("measured");
                let text = if measured {
                    format!("{}  {:.0}% of {}, {} confidence, {}, {}", str_of(m, "label"), m["rate"].as_f64().unwrap_or(0.0) * 100.0, m["n"], str_of(m, "confidence"), ms_text(&m["medianMs"]), cost_text(&m["medianCost"]))
                } else if m["basis"] == json!("owner-note") {
                    format!("{}  your note: {}", str_of(m, "label"), str_of(m, "note"))
                } else {
                    format!("{}  ~{:.0}% (prior, not measured)", str_of(m, "label"), m["prior"].as_f64().unwrap_or(0.0) * 100.0)
                };
                let b = ui.add(egui::Button::new(RichText::new(text).font(sans(12.0)).color(if measured { TEXT() } else { MUTED() })).frame(false));
                probe(&format!("suggest:{}:{}", i, j), &b);
                if b.clicked() {
                    pick = Some(json!({"provider": str_of(m, "provider"), "id": str_of(m, "key").split_once('/').map(|x| x.1).unwrap_or("")}));
                    ui.close();
                }
            }
        });
        probe(&format!("suggest:{}", i), &r.response);
        pick
    }

    /// "Try the team on it" (Team tab)
    pub(super) fn testpack_row(&mut self, ui: &mut egui::Ui, pid: &str, roster_len: usize) {
        let default = crate::util::find_llmroot().join("desk").join("testpacks").join("example").to_string_lossy().into_owned();
        let mut path = self.pj.ext.pack_path.get(pid).cloned().unwrap_or(default);
        setting(ui, "Test pack", "Try these roles on small tasks with known answers.", crate::os::says("A folder of task folders, each with a TASK.md and a check.cmd. The results also feed the scoreboard and the model suggestions.", "A folder of task folders, each with a TASK.md and a check.sh. The results also feed the scoreboard and the model suggestions."), |ui| {
        ui.horizontal_wrapped(|ui| {
            let te = ui.add(fit_field(ui, &mut path, "", crate::os::says("folder of task folders (TASK.md + check.cmd)", "folder of task folders (TASK.md + check.sh)")));
            probe("testpack:path", &te);
            let busy = self.pj.busy.contains(pid);
            let b = button(ui, !busy && roster_len > 0 && !path.trim().is_empty(), "Try the team on it");
            probe("testpack:run", &b);
            if b.clicked() {
                self.pj.busy.insert(pid.to_string());
                let (p2, pk) = (pid.to_string(), path.trim().to_string());
                self.pj.ext.pack_status.insert(pid.to_string(), vec!["Starting...".into()]);
                self.op(Op::Proj(POp::Ext(XOp::Pack { pid: pid.to_string() })), move |be| be.testpack_start(&p2, &pk));
            }
        });
        self.pj.ext.pack_path.insert(pid.to_string(), path);
        if let Some(st) = self.pj.ext.pack_status.get(pid).cloned() {
            let r = ui.scope(|ui| {
                for l in st.iter().rev().take(6).rev() {
                    muted(ui, l, 11.5);
                }
            });
            probe("testpack:status", &r.response);
        }
        if let Some(res) = self.pj.ext.pack_result.get(pid).cloned() {
            for r in res["results"].as_array().cloned().unwrap_or_default() {
                ui.horizontal(|ui| {
                    chip(ui, if r["pass"] == json!(true) { "pass" } else { "fail" }, Some(if r["pass"] == json!(true) { OK() } else { BAD() }));
                    ui.label(RichText::new(format!("{}, {} ({}), {}", str_of(&r, "title"), str_of(&r, "role"), str_of(&r, "modelLabel"), ms_text(&r["ms"]))).font(sans(12.0)).color(TEXT()));
                });
            }
        }
        });
    }

    // ---------------------------------------------------------------- long runs
    pub(super) fn runs_section(&mut self, ui: &mut egui::Ui) {
        if self.pj.ext.runs.is_null() {
            self.pj.ext.runs = json!({"loading": true});
            self.op(Op::Proj(POp::Ext(XOp::Runs)), |be| Ok(be.runs_view()));
        }
        let s = self.pj.ext.runs["settings"].clone();
        heading(ui, "Long runs, in every project");
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row = |ui: &mut egui::Ui, key: &str, label: &str, tip: &str| {
                let on = s[key] == json!(true);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    let c = switch(ui, true, on, label);
                    probe(&format!("runs:{}", key), &c);
                    if c.clicked() {
                        let k = key.to_string();
                        self.op(Op::Proj(POp::Ext(XOp::Runs)), move |be| be.runs_set(&k, &json!(!on)));
                    }
                    ui.label(RichText::new(label).font(sans(13.0)).color(TEXT()));
                    about(ui, tip);
                });
            };
            row(ui, "resumeOnOpen", "Resume on open", "Work the app was closed on starts again from its branch's last commit; half-written files are kept as a patch, never applied.");
            row(ui, "pauseOnSleep", crate::os::says("Pause when Windows sleeps, continue on wake", "Pause when the PC sleeps, continue on wake"), "No new model swap or sub-agent start while the PC sleeps; on wake the run continues and work cut by the sleep starts again.");
            row(ui, "keepAwake", "Keep the PC awake while a run is active", crate::os::says("Asks Windows not to sleep (SetThreadExecutionState) only while work is queued or running; the display may still turn off.", "Asks the system not to sleep only while work is queued or running; the display may still turn off."));
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("Away after {} min without input (morning summary)", s["awayMinutes"].as_u64().unwrap_or(20))).font(sans(12.0)).color(MUTED()));
            });
            let rv = &self.pj.ext.runs;
            if rv["paused"] == json!(true) {
                ui.label(RichText::new(format!("Paused: {}", str_of(rv, "reason"))).font(sans(12.0)).color(WARN()));
            }
            if rv["keepAwakeOn"] == json!(true) {
                ui.label(RichText::new("Keeping the PC awake (a run is active).").font(sans(12.0)).color(OK()));
            }
        });
        probe("runs:section", &r.response);
    }

    /// away / back from the window's focus and input (the backend snapshots and summarises)
    pub(super) fn presence_tick(&mut self, ctx: &egui::Context) {
        if self.ut.is_some() || self.lt.is_some() || self.shot.is_some() {
            return;
        }
        let now = self.now();
        let focused = ctx.input(|i| i.viewport().focused).unwrap_or(true);
        let input = ctx.input(|i| !i.events.is_empty() || i.pointer.is_moving());
        if focused && input {
            self.pj.ext.last_active = now;
        }
        if self.pj.ext.last_active == 0.0 {
            self.pj.ext.last_active = now;
        }
        let absent = now - self.pj.ext.last_active > 120.0;
        if absent && !self.pj.ext.absent {
            self.pj.ext.absent = true;
            self.op(Op::Nothing, |be| {
                be.runs_presence(false);
                Ok(json!({}))
            });
        }
        // back: also after a sleep the window did not notice (the backend says it is away)
        let away_backend = !self.pj.ext.runs["away"].is_null() && !self.pj.ext.runs.is_null();
        if !absent && (self.pj.ext.absent || (away_backend && !self.pj.ext.back_sent && focused && input)) {
            self.pj.ext.absent = false;
            self.pj.ext.back_sent = true;
            self.op(Op::Nothing, |be| {
                be.runs_presence(true);
                Ok(json!({}))
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(20));
    }

    /// the morning summary: done / waiting for you / failed / restarted, each with a link
    /// what happened while the owner was away: only the groups that have something in them
    pub(super) fn morning_card(&mut self, ui: &mut egui::Ui) {
        let Some(s) = self.pj.ext.morning.clone() else { return };
        let mut go: Option<(String, Option<String>)> = None;
        let mut dismiss = false;
        let r = ui
            .scope(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(str_of(&s, "title")).font(display(18.0)).color(TEXT()));
                    muted(ui, format!("since {}", ago(s["from"].as_u64().unwrap_or(0))), 12.5);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = quiet(ui, |ui| ui.button("Dismiss"));
                        probe("morning:dismiss", &b);
                        dismiss = b.clicked();
                    });
                });
                for (key, label, icon, col) in [("waiting", "waiting", ic::FLAG, WAIT()), ("failed", "failed", ic::WARNING, BAD()), ("done", "done", ic::CHECK, OK()), ("resumed", "restarted", ic::REFRESH, ACCENT())] {
                    let items = s[key].as_array().cloned().unwrap_or_default();
                    for (j, it) in items.iter().take(30).enumerate() {
                        let (title, detail) = if key == "resumed" { (format!("{} restarted", str_of(it, "sub")), str_of(it, "why")) } else { (str_of(it, "title").to_string(), str_of(it, "project")) };
                        if super::homeui::item(ui, &format!("morning:{}:{}", key, j), (icon, col), &title, detail, (label, col), false).clicked() {
                            if let Some(sid) = it["sid"].as_str() {
                                go = Some((sid.to_string(), None));
                            } else if let Some(pid) = it["pid"].as_str() {
                                go = Some((pid.to_string(), it["task"].as_str().map(String::from)));
                            }
                        }
                    }
                }
            })
            .response;
        probe("morning", &r);
        ui.add_space(WIDE);
        if let Some((id, task)) = go {
            self.select(&id);
            if let Some(t) = task {
                self.pj.tab = Tab::Board;
                self.pj.board_sel = Some(t);
            }
        }
        if dismiss {
            self.pj.ext.morning = None;
            self.op(Op::Nothing, |be| be.runs_dismiss_summary());
        }
    }
}
