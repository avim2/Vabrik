// The Updates page (updates.rs): what is running now, what is current and what is not (engine, command lines, model files),
// the new models found on Hugging Face with their tests, what may happen by itself, and what changed with Undo.
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, Align, Color32, Layout, RichText};
use serde_json::{json, Value};

#[derive(Default)]
pub struct UpdUi {
    pub open: bool,
    pub view: Option<Value>,
    pub job: Value,
    pub msg: Option<String>,
    pub busy: bool,
    pub loading: bool,
    again: bool,
    pub all: bool,
    /// Vabrik's own new version (renew.rs)
    pub own: Value,
    /// a model whose files the owner is about to delete (asked once more)
    dropping: Option<String>,
    /// the model whose settings are open, what they were when they were shown, and what stands in the boxes (sets.rs)
    pub(super) sets: Option<(String, Value, Vec<String>)>,
    /// the exams (examui.rs): what stands there, the model whose exam waits for a second press, whether all models are shown
    pub(super) exam: Value,
    pub(super) exam_sure: Option<String>,
    pub(super) exam_all: bool,
}

pub enum UOp {
    View,
    Act,
    /// about Vabrik itself; the answer comes as an event
    Own,
    /// the update waits for this program to close
    Leave,
    /// the exams, as they are now (examui.rs)
    Exam,
}

fn gb(n: &Value) -> String {
    let b = n.as_f64().unwrap_or(0.0) / 1e9;
    if b >= 10.0 { format!("{:.0} GB", b) } else { format!("{:.1} GB", b) }
}
/// a status in the owner's words, with its colour
fn state_of(s: &str) -> (&'static str, Option<Color32>) {
    match s {
        "current" => ("up to date", Some(OK())),
        "available" => ("update found", Some(WAIT())),
        "waiting" => ("waits", Some(WARN())),
        "downloading" => ("downloading", Some(ACCENT())),
        "downloaded" => ("ready to test", Some(WAIT())),
        "testing" => ("testing", Some(ACCENT())),
        "passed" | "installed" => ("updated", Some(OK())),
        "tested" => ("tested", Some(OK())),
        "added" => ("in your list", Some(OK())),
        "failed" => ("did not pass", Some(BAD())),
        "held" => ("held back", Some(WARN())),
        "by-hand" => ("your call", Some(WARN())),
        "absent" => ("not installed", None),
        "found" => ("worth a try", Some(WAIT())),
        "paused" => ("stopped", Some(WARN())),
        "no-fit" => ("too big", None),
        "reported" => ("updates itself", None),
        "dropped" => ("deleted", None),
        "ignored" => ("skipped", None),
        "listed" => ("only listed", None),
        _ => ("unknown", None),
    }
}
pub(super) struct Row<'a> {
    pub key: String,
    pub name: &'a str,
    pub note: String,
    pub why: &'a str,
    pub status: &'a str,
}
/// one line: name and what it is on the left, its state and what can be done on the right
pub(super) fn row(ui: &mut egui::Ui, r: &Row, add: impl FnOnce(&mut egui::Ui)) {
    let mut add = Some(add);
    row_with(ui, r, |ui, below| {
        if let Some(f) = add.take_if(|_| !below) {
            f(ui);
        }
    });
}
/// the same with something of its own below: `add` is called for the right side first, then (true) for what stands under the row
fn row_with(ui: &mut egui::Ui, r: &Row, mut add: impl FnMut(&mut egui::Ui, bool)) {
    let resp = card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                if !r.status.is_empty() {
                    let (t, c) = state_of(r.status);
                    chip(ui, t, c);
                }
                add(ui, false);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(r.name).font(display(15.0)).color(TEXT())).truncate());
                });
            });
        });
        for t in [r.note.as_str(), r.why] {
            if !t.is_empty() {
                muted(ui, t, 12.5);
            }
        }
        add(ui, true);
    });
    probe(&format!("upd:{}", r.key), &resp.response);
    ui.add_space(TIGHT);
}
pub(super) fn list(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
fn act(ui: &mut egui::Ui, on: bool, key: &str, t: &str) -> bool {
    let b = button(ui, on, t);
    probe(&format!("updact:{}", key), &b);
    b.clicked()
}
fn any_of(v: &Value, new: bool, st: &[&str]) -> usize {
    let w = |s: &Value| st.contains(&str_of(s, "status"));
    let each = |k: &str| v[k].as_object().map(|m| m.values().filter(|x| w(x)).count()).unwrap_or(0);
    w(&v["engine"]) as usize + each("moreEngines") + each("clis") + each("mine") + if new { list(&v["finds"]).iter().filter(|x| w(x)).count() } else { 0 }
}

impl App {
    pub(super) fn updates_open(&mut self) {
        self.pj.upd.open = true;
        self.pj.setup.open = false;
        self.pj.own.open = false;
        self.pj.svc.open = false;
        self.pj.bring.open = false;
        self.max.open = false;
        self.notes.open = false;
        self.timed.open = false;
        self.hooks.open = false;
        self.connect.open = false;
        self.plug.open = false;
        self.weaves.open = false;
        self.screen.open = false;
        self.pj.res.open = false;
        self.pj.nodes.open = false;
        self.desk.inbox = false;
        self.pj.upd.own = self.be.renew_view();
        self.pj.upd.exam_sure = None;
        self.exams_load();
        self.updates_load();
    }
    fn updates_load(&mut self) {
        if self.pj.upd.loading {
            self.pj.upd.again = true;
            return;
        }
        self.pj.upd.loading = true;
        self.op(Op::Proj(POp::Upd(UOp::View)), |be| Ok(be.updates_view()));
    }
    fn updates_act(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<Value, String> + Send + 'static) {
        self.pj.upd.busy = true;
        self.pj.upd.msg = None;
        self.op(Op::Proj(POp::Upd(UOp::Act)), f);
    }
    /// stop what runs and leave it for later
    pub(super) fn updates_halt(&mut self) {
        self.updates_act(|be| {
            be.updates_stop();
            be.updates_hold()?;
            Ok(be.updates_view())
        });
    }
    pub(super) fn updates_go(&mut self, args: &[&str], trial: bool, what: String) {
        let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        self.updates_act(move |be| {
            be.updates_run(&a.iter().map(String::as_str).collect::<Vec<_>>(), false, trial, &what)?;
            Ok(Value::Null)
        });
    }
    pub(super) fn on_updates_op(&mut self, x: UOp, r: Result<Value, String>) {
        match (x, r) {
            (UOp::View, r) => {
                self.pj.upd.loading = false;
                if let Ok(v) = r {
                    self.updates_set_view(v);
                }
                if std::mem::take(&mut self.pj.upd.again) {
                    self.updates_load();
                }
            }
            (UOp::Act, Ok(v)) => {
                self.pj.upd.busy = false;
                if v.is_object() {
                    self.updates_set_view(v);
                }
            }
            (UOp::Act, Err(e)) => {
                self.pj.upd.busy = false;
                self.pj.upd.msg = Some(e);
            }
            (UOp::Own, _) => self.pj.upd.own = self.be.renew_view(),
            (UOp::Leave, Ok(_)) => self.leave = true,
            (UOp::Exam, Ok(v)) => self.pj.upd.exam = v,
            (UOp::Leave | UOp::Exam, Err(e)) => self.pj.upd.msg = Some(e),
        }
    }
    fn updates_set_view(&mut self, v: Value) {
        self.pj.upd.job = self.be.updates_job(); // not the one in `v`: that was read before the slow part
        self.pj.upd.view = Some(v);
    }
    pub(super) fn on_updates_event(&mut self, ev: &Value) {
        self.pj.upd.job = self.be.updates_job();
        self.kit_event();
        if ev["reload"] == json!(true) && self.pj.upd.open {
            self.updates_load();
        }
        if ev["reload"] == json!(true) && self.pj.res.open {
            self.research_load();
        }
    }

    pub(super) fn updates_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(GAP);
        intro(ui, "Updates the engine, the makers' programs and your models, and tests new models for you.", "Everything is downloaded with its publisher's checksum. A new engine or model file is tried on this PC against the one you use, with the same questions, and replaces it only if it is at least as good; what it replaced is kept, so Undo brings it back. New models from Hugging Face are measured and put through the test suite; they join your list only when you add them. Uncensored and attack-tuned builds are never listed or fetched.");
        self.renew_card(ui);
        ui.add_space(GAP);
        let Some(v) = self.pj.upd.view.clone() else {
            muted(ui, "Loading...", 12.0);
            return;
        };
        if v["missing"] == json!(true) {
            notice(ui, "error", None, "The updater did not answer. Its file, updates\\updates.py, belongs in the Vabrik folder.", &[]);
            // (an exam needs none of it)
            ui.add_space(GAP);
            self.exams_part(ui);
            return;
        }
        if let Some(m) = self.pj.upd.msg.clone().or_else(|| v["error"].as_str().map(String::from)) {
            let r = ui.scope(|ui| notice(ui, "error", None, &m, &[])).response;
            probe("updmsg", &r);
        }
        self.updates_now(ui, &v);
        ui.add_space(GAP);
        self.updates_mine(ui, &v);
        ui.add_space(GAP);
        self.updates_local(ui, &v);
        ui.add_space(GAP);
        self.engines_section(ui, &v["engines"]);
        self.kit_part(ui);
        self.updates_finds(ui, &v);
        ui.add_space(GAP);
        self.exams_part(ui);
        ui.add_space(GAP);
        self.updates_prefs(ui, &v["settings"]);
        self.updates_history(ui, &v);
        ui.add_space(WIDE);
    }

    /// Vabrik itself: which version this is, and a newer one
    fn renew_card(&mut self, ui: &mut egui::Ui) {
        let o = self.pj.upd.own.clone();
        if !o.is_object() {
            return;
        }
        let (new, version) = (str_of(&o["new"], "version"), str_of(&o, "version"));
        let (busy, ready, back) = (o["busy"] == json!(true), o["ready"] == json!(true) && !new.is_empty(), o["bad"].is_object() && !new.is_empty() && o["bad"]["version"] == o["new"]["version"]);
        // (a chat that works would be cut off)
        let work = self.at_work().iter().any(|a| a.state != "waiting") || self.pj.upd.job.is_object();
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if o["installed"] == json!(true) && !busy {
                        let (id, t) = if ready { ("renewnow", "Restart now") } else if back { ("renewget", "Try again") } else if !new.is_empty() { ("renewget", "Get it") } else { ("renewlook", "Look now") };
                        let b = if ready { primary(ui, !work, t) } else { button(ui, true, t) };
                        probe(id, &b);
                        let b = if ready && work { b.on_disabled_hover_text("A model is working. The update installs itself the next time Vabrik starts.") } else { b };
                        if b.clicked() {
                            match id {
                                "renewnow" => self.op(Op::Proj(POp::Upd(UOp::Leave)), |be| be.renew_now().map(|_| Value::Null)),
                                "renewget" => self.op(Op::Proj(POp::Upd(UOp::Own)), |be| be.renew_look(true)),
                                _ => self.op(Op::Proj(POp::Upd(UOp::Own)), |be| be.renew_look(false)),
                            }
                        }
                    }
                    let b = button(ui, true, "What's new");
                    probe("whatsnew", &b);
                    if b.clicked() {
                        self.news_open();
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new(format!("Vabrik {}", version)).font(display(15.0)).color(TEXT()));
                        let t = if busy {
                            match o["pct"].as_u64() {
                                Some(_) => format!("fetching {}", new),
                                None => "checking for a newer version".into(),
                            }
                        } else if ready {
                            format!("{} is ready and installs the next time Vabrik starts", new)
                        } else if back {
                            format!("{} did not start on this PC, so {} was restored", new, version)
                        } else if !new.is_empty() {
                            format!("{} is out", new)
                        } else if o["installed"] != json!(true) {
                            "your own build: it does not update itself".into()
                        } else {
                            match o["looked"].as_u64() {
                                Some(a) => format!("up to date, checked {}", ago(a)),
                                None => "looks for new versions by itself".into(),
                            }
                        };
                        ui.add(egui::Label::new(RichText::new(t).font(sans(12.5)).color(if back { WARN() } else { MUTED() })).truncate());
                    });
                });
            });
            if let Some(p) = o["pct"].as_u64().filter(|_| busy) {
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 48.0;
                    gauge(ui, w, p as f32 / 100.0, ACCENT());
                    muted(ui, format!("{}%", p), 12.0);
                });
            }
            for s in list(&o["new"]["says"]).iter().filter_map(Value::as_str).filter(|_| !new.is_empty()) {
                ui.label(RichText::new(s).font(sans(13.0)).color(TEXT()));
            }
            if let Some(w) = o["bad"]["why"].as_str().filter(|_| back) {
                muted(ui, w, 12.5);
            }
            let c = &o["changed"];
            if c.is_object() {
                ui.add_space(TIGHT);
                let r = ui.scope(|ui| {
                    ui.label(RichText::new(str_of(c, "title")).font(bold(13.0)).color(WARN()));
                    ui.add(egui::Label::new(RichText::new(str_of(c, "text")).font(sans(12.5)).color(TEXT())).wrap());
                });
                probe("renewchanged", &r.response);
                if c["gone"] == json!(true) {
                    let b = button(ui, true, "OK");
                    probe("renewread", &b);
                    if b.clicked() {
                        self.op(Op::Proj(POp::Upd(UOp::Own)), |be| {
                            crate::own::read(&be.cfg);
                            be.emit(json!({"t": "renew"}));
                            Ok(Value::Null)
                        });
                    }
                }
            }
            if let Some(e) = o["error"].as_str().filter(|_| !busy) {
                let r = ui.label(RichText::new(e).font(sans(12.5)).color(WARN()));
                probe("renewerr", &r);
            }
        });
        probe("renew", &r.response);
    }

    /// what runs now, or when it last looked
    fn updates_now(&mut self, ui: &mut egui::Ui, v: &Value) {
        let (job, busy) = (self.pj.upd.job.clone(), self.pj.upd.busy);
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if job.is_object() {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let b = button(ui, !busy, "Stop");
                        probe("updstop", &b);
                        if b.on_hover_text("What was downloaded or tested so far is kept").clicked() {
                            self.updates_halt();
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let t = str_of(&job, "text");
                            ui.add(egui::Label::new(RichText::new(if t.is_empty() { str_of(&job, "what") } else { t }).font(display(15.0)).color(TEXT())).truncate());
                        });
                    });
                });
                if let Some(p) = job["pct"].as_u64() {
                    ui.horizontal(|ui| {
                        let w = ui.available_width() - 48.0;
                        gauge(ui, w, p as f32 / 100.0, ACCENT());
                        muted(ui, format!("{}%", p), 12.0);
                    });
                }
                return;
            }
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = primary(ui, !busy, "Check now");
                    probe("updcheck", &b);
                    if b.clicked() {
                        self.updates_go(&["check"], false, "Checking for updates".into());
                    }
                    let b = button(ui, true, "Set up this PC");
                    probe("setupbtn", &b);
                    if b.on_hover_text("What this PC has, its engine, and models that fit it").clicked() {
                        self.setup_open();
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let n = any_of(v, false, &["available", "waiting", "downloaded", "testing", "by-hand"]);
                        let at = v["checked"].as_object().and_then(|c| c.values().filter_map(Value::as_u64).max());
                        let t = if at.is_none() { "Not checked yet".to_string() } else if n == 0 { "Nothing new for what you use".into() } else { plural(n, "update") };
                        ui.label(RichText::new(t).font(display(15.0)).color(TEXT()));
                        if let Some(a) = at {
                            muted(ui, format!("checked {}", ago(a)), 12.5);
                        }
                    });
                });
            });
            // a test that is ready says what it waits for
            if let Some(w) = v["testsWait"].as_str().filter(|_| any_of(v, true, &["downloaded", "testing"]) > 0 || v["engine"]["latest"]["here"] == json!(true)) {
                let r = muted(ui, w, 12.5);
                probe("updwait", &r);
            }
            let mut errs: Vec<&str> = v["errors"].as_object().map(|e| e.values().filter_map(Value::as_str).collect()).unwrap_or_default();
            errs.dedup();
            for e in errs {
                ui.label(RichText::new(e).font(sans(12.5)).color(WARN()));
            }
        });
        probe("updnow", &r.response);
    }

    /// the engine, the command lines, the model files in use
    fn updates_mine(&mut self, ui: &mut egui::Ui, v: &Value) {
        section(ui, "What you use", "The llama.cpp build that runs your local models, and the programs behind Claude, Codex, Gemini and Pi.");
        ui.add_space(TIGHT);
        let idle = !self.pj.upd.busy && !self.pj.upd.job.is_object();
        // the kind this PC uses, and any other kind the owner picked for a model (engineui.rs)
        let mut engines = vec![("engine".to_string(), "llama.cpp engine".to_string(), &v["engine"])];
        engines.extend(v["moreEngines"].as_object().into_iter().flatten().map(|(k, e)| (format!("engine:{}", k), format!("llama.cpp engine, {}", str_of(e, "name")), e)));
        for (key, name, e) in engines.iter().filter(|x| x.2.is_object()) {
            let (st, cur, new) = (str_of(e, "status"), str_of(e, "current"), str_of(&e["latest"], "tag"));
            let note = if new.is_empty() || new == cur { format!("Build {}", cur) } else { format!("Build {}, newest {}", cur, new) };
            row(ui, &Row { key: key.clone(), name, note, why: str_of(e, "why"), status: st }, |ui| {
                let here = e["latest"]["here"] == json!(true);
                if matches!(st, "available" | "failed") && !here {
                    if act(ui, idle, key, "Download") {
                        self.updates_go(&["download", key], false, format!("Downloading llama.cpp {}", new));
                    }
                } else if matches!(st, "available" | "downloaded" | "testing" | "failed") && act(ui, idle, key, "Test now") {
                    self.updates_go(&["trial", key], true, format!("Testing llama.cpp {}", new));
                }
            });
        }
        for (k, c) in v["clis"].as_object().into_iter().flatten() {
            let (st, cur, new) = (str_of(c, "status"), str_of(c, "current"), str_of(c, "latest"));
            let note = if cur.is_empty() {
                format!("Version {}", new)
            } else if new.is_empty() || new == cur { format!("Version {}", cur) } else { format!("Version {}, newest {}", cur, new) };
            row(ui, &Row { key: k.clone(), name: str_of(c, "name"), note, why: str_of(c, "why"), status: st }, |ui| {
                if matches!(st, "available" | "waiting" | "failed" | "by-hand" | "absent") && act(ui, idle, k, if cur.is_empty() { "Install" } else { "Update" }) {
                    self.updates_go(&["install", k], false, format!("{} {}", if cur.is_empty() { "Installing" } else { "Updating" }, str_of(c, "name")));
                }
            });
        }
        for m in list(&v["newModels"]) {
            let (p, id, on) = (str_of(m, "provider").to_string(), str_of(m, "id").to_string(), str_of(m, "status") == "added");
            let note = "A newer model. It stands in its maker's list in the model menu already; here you make it a favorite. No role changes by itself. An exam, further down, shows what it is good at.".to_string();
            row(ui, &Row { key: id.clone(), name: str_of(m, "label"), note, why: "", status: if on { "added" } else { "found" } }, |ui| {
                if act(ui, !self.pj.upd.busy, &id, if on { "Take off" } else { "Make a favorite" }) {
                    let (p, id) = (p.clone(), id.clone());
                    self.updates_act(move |be| be.updates_model(&p, &id, !on));
                }
            });
        }
    }

    /// how freely the models of one file pick their words: whose settings they are, and changing them (sets.rs)
    fn updates_sets(&mut self, ui: &mut egui::Ui, here: &Value) {
        use crate::sets;
        let l = list(&here["sets"]);
        let idle = !self.pj.upd.busy;
        for s in l {
            let id = str_of(s, "id").to_string();
            let open = self.pj.upd.sets.as_ref().is_some_and(|x| x.0 == id);
            ui.push_id(("sets", &id), |ui| {
                let quick = sets::speed(s);
                if !quick.is_empty() {
                    let r = muted(ui, quick, 12.5);
                    probe(&format!("setsspeed:{}", id), &r);
                }
                ui.horizontal_wrapped(|ui| {
                    let t = sets::line(s);
                    let r = muted(ui, if l.len() > 1 { format!("{}. {}", str_of(s, "label"), t) } else { t }, 12.5);
                    probe(&format!("setsline:{}", id), &r);
                    let b = button(ui, true, if open { "Close" } else { "Change" });
                    probe(&format!("setsopen:{}", id), &b);
                    if b.clicked() {
                        self.pj.upd.sets = if open { None } else { Some((id.clone(), Value::Null, vec![])) };
                    }
                    if s["speed"]["can"] == json!(true) {
                        let b = button(ui, idle && self.pj.upd.job.is_null(), if str_of(&s["speed"], "status").is_empty() { "Make it faster" } else { "Try again for faster" }).on_hover_text(sets::FASTER);
                        probe(&format!("setsfast:{}", id), &b);
                        if b.clicked() {
                            let id = id.clone();
                            self.updates_act(move |be| {
                                be.model_faster(&id)?;
                                Ok(be.updates_view())
                            });
                        }
                    }
                });
                if let Some(o) = sets::other(s) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(o).font(sans(12.5)).color(TEXT()));
                        let b = button(ui, idle, "Use them");
                        probe(&format!("setsuse:{}", id), &b);
                        if b.clicked() {
                            self.updates_sets_go(&id, "maker", vec![]);
                        }
                    });
                }
                if !open {
                    return;
                }
                // (what is written in the boxes stays until the settings themselves are others)
                if let Some(x) = self.pj.upd.sets.as_mut().filter(|x| x.1 != s["values"]) {
                    x.1 = s["values"].clone();
                    x.2 = sets::KNOWN.iter().map(|k| sets::number(sets::value(s, k.0))).collect();
                }
                ui.add_space(TIGHT);
                ui.horizontal_wrapped(|ui| {
                    seg(ui, |ui| {
                        for (w, t, say) in sets::WHOSE {
                            let on = s["by"] == json!(w);
                            let b = seg_btn(ui, on, t, None).on_hover_text(say);
                            probe(&format!("sets{}:{}", w, id), &b);
                            if b.clicked() && !on && idle {
                                let now = self.pj.upd.sets.as_ref().map(|x| x.2.clone()).unwrap_or_default();
                                self.updates_sets_go(&id, w, if w == "hand" { now } else { vec![] });
                            }
                        }
                    });
                });
                ui.add_space(TIGHT);
                let Some((_, was, vals)) = self.pj.upd.sets.as_mut() else { return };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(WIDE, TIGHT);
                    for (k, v) in sets::KNOWN.iter().zip(vals.iter_mut()) {
                        // (a name and its box stay together when the row goes on below)
                        let name = ui.painter().layout_no_wrap(k.1.into(), sans(12.5), TEXT()).size().x;
                        ui.allocate_ui_with_layout(egui::vec2(name + GAP + 48.0 + 2.0 * PAD, 26.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            muted(ui, k.1, 12.5).on_hover_text(k.2);
                            let e = ui.add(egui::TextEdit::singleline(v).id(egui::Id::new(("setsbox", k.0, &id))).desired_width(48.0).font(sans(13.0)).char_limit(8)).on_hover_text(k.2);
                            probe(&format!("setsn:{}:{}", k.0, id), &e);
                        });
                    }
                });
                let new = sets::KNOWN.iter().zip(vals.iter()).any(|(k, v)| v.trim() != sets::number(sets::value(&json!({"values": was}), k.0)));
                let bad = sets::own(&sets::KNOWN.iter().zip(vals.iter()).map(|(k, v)| (k.0, v.clone())).collect::<Vec<_>>()).err();
                let now = vals.clone();
                ui.add_space(TIGHT);
                ui.horizontal_wrapped(|ui| {
                    let b = primary(ui, idle && new && bad.is_none(), "Save as my own");
                    probe(&format!("setssave:{}", id), &b);
                    if b.clicked() {
                        self.updates_sets_go(&id, "hand", now);
                    }
                    let t = match (&bad, s["research"] == json!(true)) {
                        (Some(e), _) => e.clone(),
                        (_, true) => "An open chat takes a change with its next message. On the Research page this model keeps settings of its own.".into(),
                        _ => "An open chat takes a change with its next message.".into(),
                    };
                    muted(ui, t, 12.5);
                });
            });
        }
    }
    fn updates_sets_go(&mut self, id: &str, what: &str, vals: Vec<String>) {
        let (id, what) = (id.to_string(), what.to_string());
        self.updates_act(move |be| {
            let v = if vals.is_empty() { vec![] } else { crate::sets::own(&crate::sets::KNOWN.iter().zip(vals).map(|(k, v)| (k.0, v)).collect::<Vec<_>>())? };
            be.model_sets(&id, &what, &v)?;
            Ok(be.updates_view())
        });
    }

    /// the models that lie on this PC: what each one takes of the drive, what uses it, and Delete (away.rs)
    fn updates_local(&mut self, ui: &mut egui::Ui, v: &Value) {
        section(ui, "Models on this PC", "Every model file here and the room it takes. Delete takes the model out of your list and deletes its files, after asking once more. A part that another model needs stays.");
        ui.add_space(TIGHT);
        if let Some((t, full)) = crate::away::space(v) {
            let r = ui.horizontal(|ui| {
                let (at, _) = ui.allocate_exact_size(egui::vec2(180.0, 8.0), egui::Sense::hover());
                ui.painter().rect_filled(at, SMALL, BG3());
                let full = egui::Rect::from_min_size(at.min, egui::vec2(at.width() * full as f32, at.height()));
                ui.painter().rect_filled(full, SMALL, if v["freeGb"].as_f64().unwrap_or(0.0) < 30.0 { BAD() } else { ACCENT() });
                ui.label(RichText::new(t).font(sans(13.5)).color(TEXT()));
            });
            probe("upd:space", &r.response);
            ui.add_space(TIGHT);
        }
        let idle = !self.pj.upd.busy && !self.pj.upd.job.is_object();
        let local = list(&v["local"]);
        // (a file the updater looks after and no model in the list uses yet comes last)
        let rest: Vec<(&String, &Value)> = v["mine"].as_object().into_iter().flatten().filter(|(k, _)| !local.iter().any(|m| str_of(m, "file") == k.as_str())).collect();
        let none = Value::Null;
        let all = local.iter().map(|m| (str_of(m, "file").to_string(), m, &v["mine"][str_of(m, "file")])).chain(rest.into_iter().map(|(k, m)| (k.clone(), &none, m)));
        for (k, here, m) in all {
            let k = &k;
            let st = str_of(m, "status");
            let file = k.rsplit(['\\', '/']).next().unwrap_or(k);
            let name = if here.is_object() { str_of(here, "name").to_string() } else { file.to_string() };
            let e = &m["eyes"];
            let sight = match str_of(e, "status") {
                "have" => ". It sees pictures",
                "none" => ". It cannot see pictures: its publisher offers no picture part",
                _ => "",
            };
            let key = str_of(here, "key").to_string();
            let note = [str_of(here, "say").to_string(), if name == file { sight.trim_start_matches(". ").to_string() } else { format!("{}{}", file, sight) }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
            row_with(ui, &Row { key: k.clone(), name: &name, note, why: str_of(m, "why"), status: st }, |ui, below| {
                if below {
                    self.updates_sets(ui, here);
                    return;
                }
                if here.is_object() {
                    let sure = self.pj.upd.dropping.as_deref() == Some(key.as_str());
                    let (t, yes) = crate::away::words(here);
                    let b = if sure { danger(ui, idle, &yes) } else { button(ui, idle, t) };
                    probe(&format!("updaway:{}", key), &b);
                    if b.clicked() {
                        self.pj.upd.dropping = if sure { None } else { Some(key.clone()) };
                        if sure {
                            let key = key.clone();
                            self.updates_act(move |be| be.model_away(&key).map(|_| Value::Null));
                        }
                    }
                    if sure {
                        let b = button(ui, idle, "Keep it");
                        probe(&format!("updkeep:{}", key), &b);
                        if b.clicked() {
                            self.pj.upd.dropping = None;
                        }
                    }
                    ui.label(RichText::new(crate::away::gb(here["size"].as_u64().unwrap_or(0))).font(sans(13.5)).color(TEXT()));
                }
                if st == "available" {
                    if act(ui, idle, k, "Download") {
                        self.updates_go(&["download", k], false, format!("Downloading {}", file));
                    }
                } else if matches!(st, "downloaded" | "testing") && act(ui, idle, k, "Test now") {
                    self.updates_go(&["trial", k], true, format!("Testing {}", file));
                }
            });
            // the small file that lets this model see pictures (updates\eyes.py)
            let es = str_of(e, "status");
            if matches!(es, "available" | "downloaded" | "testing" | "failed" | "ignored") {
                let (key, en) = (format!("eyes:{}", k), format!("Picture part of {}", name));
                let note = format!("{}. With it, this model sees the pictures you attach", gb(&e["size"]));
                row(ui, &Row { key: key.clone(), name: &en, note, why: str_of(e, "why"), status: es }, |ui| {
                    let here = e["file"].is_string();
                    if !here && act(ui, idle, &key, if es == "failed" { "Try again" } else { "Download" }) {
                        self.updates_go(&["download", &key], false, format!("Downloading the picture part of {}", name));
                    } else if here && act(ui, idle, &key, if es == "failed" { "Test again" } else { "Test now" }) {
                        self.updates_go(&["trial", &key], true, format!("Testing the picture part of {}", name));
                    }
                });
            }
        }
    }

    /// new models on Hugging Face
    fn updates_finds(&mut self, ui: &mut egui::Ui, v: &Value) {
        section(ui, "New models to try", "Popular new models on Hugging Face that run on this PC, best first. Builds made to refuse nothing are left out of this search; you can add any of them yourself with its link. A try downloads the model, finds the settings that fit your card, measures its speed, checks its answers on a long prompt and gives it the same 40 coding problems your own models had. Code it writes runs in a closed container. The result is a comparison; you decide whether it joins your list.");
        ui.add_space(TIGHT);
        let all = self.pj.upd.all;
        let finds = list(&v["finds"]);
        let good = |f: &&Value| !matches!(str_of(f, "status"), "ignored" | "no-fit" | "dropped" | "listed");
        let shown: Vec<&Value> = finds.iter().filter(|f| all || good(f)).take(if all { 100 } else { 6 }).collect();
        let hidden = finds.len() - shown.len();
        if shown.is_empty() {
            muted(ui, "Nothing worth a try right now.", 12.5);
        }
        let idle = !self.pj.upd.busy && !self.pj.upd.job.is_object();
        for f in shown {
            let (id, st, name) = (str_of(f, "id").to_string(), str_of(f, "status"), str_of(f, "name"));
            let mut parts = vec![str_of(f, "maker").to_string()];
            if f["size"].as_u64().unwrap_or(0) > 0 {
                parts.push(gb(&f["size"]));
            }
            if f["params"].as_u64().unwrap_or(0) > 0 {
                parts.push(format!("{:.0}B parameters", f["params"].as_f64().unwrap_or(0.0) / 1e9));
            }
            match str_of(f, "how") {
                "split" => parts.push("card and memory together, slower".into()),
                "card" => parts.push("fits on the card".into()),
                _ => {}
            }
            let e = &f["eyes"];
            if e["size"].is_u64() && e["off"] != json!(true) {
                parts.push(if e["file"].is_string() { "sees pictures".into() } else { format!("sees pictures ({} more)", gb(&e["size"])) });
            }
            let mut note = parts.join(", ");
            if e["off"] == json!(true) {
                note += &format!("\n{}", str_of(e, "why"));
            }
            let s = &f["suite"];
            if s["n"].as_u64().unwrap_or(0) > 0 {
                note += &format!("\n{} of {} problems right", s["passed"], s["n"]);
                if let Some(x) = s["secs"].as_u64() {
                    note += &format!(", {} s each", x);
                }
                if let Some(x) = f["measured"]["python_tps"].as_f64() {
                    note += &format!(", writes code at {:.0} tokens/s", x);
                }
            }
            if !str_of(f, "note").is_empty() {
                note += &format!("\n{}", str_of(f, "note"));
            }
            let why = if str_of(f, "verdict").is_empty() { str_of(f, "why") } else { str_of(f, "verdict") };
            row(ui, &Row { key: id.clone(), name, note, why, status: st }, |ui| {
                let url = str_of(f, "url");
                if url.starts_with("https://huggingface.co/") && tlink(ui, "Page").on_hover_text(url).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                let (label, args, trial, what): (&str, [&str; 2], bool, String) = match st {
                    "found" | "listed" => ("Try it", ["download", &id], false, format!("Downloading {}", name)),
                    "downloading" | "paused" => ("Go on", ["download", &id], false, format!("Downloading {}", name)),
                    "downloaded" | "testing" => ("Test now", ["trial", &id], true, format!("Testing {}", name)),
                    "failed" if f["model"].is_string() => ("Test again", ["trial", &id], true, format!("Testing {}", name)),
                    "failed" => ("Try again", ["download", &id], false, format!("Downloading {}", name)),
                    "tested" => ("Add to my models", ["add", &id], false, format!("Adding {}", name)),
                    _ => ("", ["", ""], false, String::new()),
                };
                if !label.is_empty() && act(ui, idle, &id, label) {
                    self.updates_go(&args, trial, what);
                }
                if matches!(st, "tested" | "failed" | "downloaded" | "paused") && f["dir"].is_string() {
                    let sure = self.pj.upd.dropping.as_deref() == Some(id.as_str());
                    let b = if sure { danger(ui, idle, &format!("Yes, delete {}", gb(&f["size"]))) } else { button(ui, idle, "Delete files") };
                    probe(&format!("upddrop:{}", id), &b);
                    if b.clicked() {
                        if sure {
                            self.pj.upd.dropping = None;
                            self.updates_go(&["drop", &id], false, format!("Deleting {}", name));
                        } else {
                            self.pj.upd.dropping = Some(id.clone());
                        }
                    }
                } else if st == "found" {
                    let b = button(ui, idle, "Skip");
                    probe(&format!("updskip:{}", id), &b);
                    if b.clicked() {
                        self.updates_go(&["ignore", &id], false, format!("Skipping {}", name));
                    }
                }
            });
        }
        if hidden > 0 || all {
            let t = if all { "Show only what is worth a try".to_string() } else { format!("Show {} more, with why each was passed over", hidden) };
            let l = tlink(ui, &t);
            probe("updall", &l);
            if l.clicked() {
                self.pj.upd.all = !all;
            }
        }
        ui.add_space(GAP);
        let b = button(ui, true, "Add one I found");
        probe("updown", &b);
        if b.clicked() {
            self.own_open();
        }
    }

    fn updates_prefs(&mut self, ui: &mut egui::Ui, s: &Value) {
        section(ui, "By itself", "What Vabrik may update by itself. You can also start each of these yourself above.");
        ui.add_space(GAP);
        let on = s["check"] == json!(true);
        let mut set: Option<(&'static str, Value)> = None;
        setting(ui, "Keep things current", "Looks once a day.", "Off: nothing is checked, downloaded or tested unless you start it on this page.", |ui| {
            let r = toggle(ui, on, "Check, download and test by itself");
            probe("updset:check", &r);
            if r.clicked() {
                set = Some(("check", json!(!on)));
            }
        });
        setting(ui, "What it may update", "Never while something uses it.", crate::os::says("The engine and model files are tested against what you use before they replace it. A picture part is the small file that lets a model see pictures; it comes with a new model, and for the models you have. A command line is replaced once its version has been out for two days, never while a role is using it. When the first number of a version changes, it waits for you. On an internet connection that Windows calls metered it downloads nothing by itself, unless you switch that on.", "The engine and model files are tested against what you use before they replace it. A picture part is the small file that lets a model see pictures; it comes with a new model, and for the models you have. A command line is replaced once its version has been out for two days, never while a role is using it. When the first number of a version changes, it waits for you. On an internet connection that is set as metered it downloads nothing by itself, unless you switch that on."), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (k, t) in [("autoOwn", "Vabrik itself"), ("autoEngine", "Engine"), ("autoCli", "Claude Code and Pi"), ("autoMine", "My model files"), ("autoTune", "Faster settings"), ("autoNew", "Try new models"), ("pictures", "Picture parts"), ("anyLicence", "Also models under the maker's own licence"), ("onMetered", "Also on metered internet")] {
                    let is = s[k] == json!(true);
                    let on = on && (k != "anyLicence" || s["autoNew"] == json!(true));
                    // (a switched-off group does not break the line by itself)
                    let w = ui.painter().layout_no_wrap(t.to_string(), din(13.0), TEXT()).size().x + 26.0;
                    if ui.available_size_before_wrap().x < w {
                        ui.end_row();
                    }
                    let r = ui.add_enabled_ui(on, |ui| toggle(ui, is, t)).inner;
                    probe(&format!("updset:{}", k), &r);
                    if on && r.clicked() {
                        set = Some((k, json!(!is)));
                    }
                }
            });
        });
        setting(ui, "When to test", "A test needs the whole graphics card.", "A test stops at once when you start a model, and goes on later where it was. It also waits while anything else, such as a game, uses the card.", |ui| {
            ui.horizontal(|ui| {
                seg(ui, |ui| {
                    for (w, t) in [("away", "When I'm away"), ("always", "Whenever the card is free"), ("ask", "Only when I say so")] {
                        let r = seg_btn(ui, str_of(s, "when") == w, t, None);
                        probe(&format!("updwhen:{}", w), &r);
                        if r.clicked() {
                            set = Some(("when", json!(w)));
                        }
                    }
                });
            });
        });
        setting(ui, "Downloads", "One new model a week.", "New models are fetched by themselves only from known publishers, and only under a common open licence unless you switch the others on above. 50 GB of the disk always stays free.", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (k, label, opts) in [("monthlyGb", "At most, per month", [50u64, 100, 150, 300, 600]), ("maxFileGb", "Largest model", [15, 20, 30, 45, 60])] {
                    let cur = s[k].as_u64().unwrap_or(0);
                    muted(ui, label, 12.5);
                    combo(("upd", k)).selected_text(format!("{} GB", cur)).width(84.0).show_ui(ui, |ui| {
                        for o in opts {
                            if ui.selectable_label(cur == o, format!("{} GB", o)).clicked() {
                                set = Some((k, json!(o)));
                            }
                        }
                    });
                }
            });
        });
        if let Some((k, x)) = set {
            // shown at once; the saved answer follows
            if let Some(v) = self.pj.upd.view.as_mut() {
                v["settings"][k] = x.clone();
            }
            self.updates_act(move |be| be.updates_set(k, &x));
        }
    }

    fn updates_history(&mut self, ui: &mut egui::Ui, v: &Value) {
        section(ui, "What changed", "Everything Vabrik updated, tested or could not do. Undo puts the version from before back.");
        ui.add_space(TIGHT);
        muted(ui, format!("{:.0} GB downloaded in the last 30 days, {} GB free on the disk.", v["monthGb"].as_f64().unwrap_or(0.0), v["freeGb"]), 12.5);
        let idle = !self.pj.upd.busy && !self.pj.upd.job.is_object();
        for (i, x) in list(&v["history"]).iter().rev().take(20).enumerate() {
            ui.add_space(TIGHT);
            ui.horizontal_top(|ui| {
                let w = ui.available_width();
                ui.allocate_ui_with_layout(egui::vec2(96.0, 18.0), Layout::left_to_right(Align::Min), |ui| {
                    ui.set_width(96.0);
                    muted(ui, ago(x["at"].as_u64().unwrap_or(0)), 12.5);
                });
                ui.allocate_ui_with_layout(egui::vec2((w - 190.0).max(120.0), 18.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width((w - 190.0).max(120.0));
                    ui.add(egui::Label::new(RichText::new(str_of(x, "text")).font(sans(13.0)).color(if str_of(x, "what") == "failed" { WARN() } else { TEXT() })).wrap());
                });
                if x["undone"] == json!(true) {
                    muted(ui, "undone", 12.5);
                } else if x["kind"].is_string() {
                    let b = button(ui, idle, "Undo");
                    probe(&format!("updundo:{}", i), &b);
                    if b.clicked() {
                        self.updates_go(&["rollback", &x["n"].to_string()], false, "Putting the version from before back".into());
                    }
                }
            });
        }
    }
}
