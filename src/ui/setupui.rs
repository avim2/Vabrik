// The Setup page (updates\setup.py does the work): what this PC has, the engine for it, models that fit it, then one
// button that downloads, measures and lists them. It opens by itself on a PC without any model, and from the sidebar's
// Updates page later. Nothing is downloaded before the owner presses that button.
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::str_of;
use eframe::egui::{self, Align, Layout, RichText, Sense};
use serde_json::{json, Value};

#[derive(Default)]
pub struct SetupUi {
    pub open: bool,
    /// it opened by itself once; closed, it stays closed
    pub auto: bool,
    /// the engine picked here; None: the best one for this PC
    pub engine: Option<String>,
    /// the models ticked; None: the first suggestion
    pub ticked: Option<Vec<String>>,
    /// the small research model is ticked
    pub small: bool,
    /// what is ticked for talking; None: the suggestion for this PC
    pub voices: Option<Vec<String>>,
    /// what was already looked up on this visit, so that a failure is not repeated forever
    tried: Vec<String>,
    /// is the program for a terminal in Windows' list of folders? None: not looked at yet
    terminal: Option<bool>,
}

pub(super) fn list(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
/// a reason as the updater gives it, as a sentence
pub(super) fn sentence(s: &str) -> String {
    let mut c = s.trim_end_matches('.').chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str() + ".").unwrap_or_default()
}
pub(super) fn gb(n: f64) -> String {
    if n >= 10e9 { format!("{:.0} GB", n / 1e9) } else { format!("{:.1} GB", n / 1e9) }
}
/// one of a long list on a line of its own: its box, its name, a word about it and what it costs (devinui.rs)
pub(super) fn tick_line(ui: &mut egui::Ui, key: &str, on: bool, name: &str, note: &str, right: &str) -> bool {
    let r = ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        mark(ui, on, false);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            muted(ui, right, 12.5);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(RichText::new(name).font(bold(13.0)).color(TEXT())).selectable(false).truncate());
                ui.add(egui::Label::new(RichText::new(note).font(sans(12.5)).color(MUTED())).selectable(false).truncate());
            });
        });
    });
    let resp = ui.interact(r.response.rect, ui.id().with(("setup-tick", key)), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, name));
    probe(key, &resp);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
/// the mark before it: a circle where one is picked, a box where several can be
fn mark(ui: &mut egui::Ui, on: bool, round: bool) {
    let (m, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
    let (p, c) = (ui.painter(), m.center());
    let col = if on { OK() } else { MUTED() };
    if round {
        p.circle_stroke(c, 7.0, egui::Stroke::new(1.4, col));
        if on {
            p.circle_filled(c, 3.5, col);
        }
        return;
    }
    let b = egui::Rect::from_center_size(c, egui::vec2(15.0, 15.0));
    if on {
        p.rect_filled(b, TICK, col);
        p.text(c, egui::Align2::CENTER_CENTER, ic::CHECK, icons(9.5), BG());
    } else {
        p.rect_stroke(b, TICK, egui::Stroke::new(1.4, col), egui::StrokeKind::Middle);
    }
}
/// a line that can be ticked or picked: mark, name and size on one row, what it is below
pub(super) fn pick(ui: &mut egui::Ui, key: &str, on: bool, round: bool, enabled: bool, name: &str, right: &str, notes: &[String]) -> bool {
    let r = card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            mark(ui, on, round);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                muted(ui, right, 12.5);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.add(egui::Label::new(RichText::new(name).font(display(15.0)).color(TEXT())).selectable(false).truncate());
                });
            });
        });
        for n in notes.iter().filter(|n| !n.is_empty()) {
            muted(ui, n, 12.5);
        }
    });
    let resp = ui.interact(r.response.rect, ui.id().with(("setup-pick", key)), if enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| egui::WidgetInfo::selected(if round { egui::Role::RadioButton } else { egui::Role::CheckBox }, enabled, on, name));
    probe(&format!("setup:{}", key), &resp);
    ui.add_space(TIGHT);
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    resp.clicked()
}

/// what a model weighs, with the small file that lets it see pictures
fn whole(m: &Value) -> f64 {
    m["size"].as_f64().unwrap_or(0.0) + m["eyes"]["size"].as_f64().unwrap_or(0.0)
}
/// how a suggested model did in Vabrik's own coding test, where it was run (setup.py `proof`)
fn proof_line(p: &Value) -> String {
    match (p["passed"].as_u64(), p["n"].as_u64()) {
        (Some(k), Some(n)) if n > 0 => format!("Solved {} of {} problems in Vabrik's coding test, run on {}.", k, n, str_of(p, "on")),
        _ => p.as_str().unwrap_or_default().to_string(),
    }
}
#[test]
fn the_proof_of_a_suggested_model_is_shown() {
    let p = serde_json::json!({"passed": 31, "n": 40, "on": "an RX 7900 XTX"});
    assert_eq!(proof_line(&p), "Solved 31 of 40 problems in Vabrik's coding test, run on an RX 7900 XTX.");
    assert_eq!((proof_line(&Value::Null), proof_line(&serde_json::json!("61% on a public test"))), (String::new(), "61% on a public test".into()));
}

impl App {
    pub(super) fn setup_open(&mut self) {
        // the Updates page's view is this page's too
        self.updates_open();
        self.pj.setup.open = true;
        self.pj.setup.tried.clear();
    }
    /// a PC without a model starts here (once per start)
    pub(super) fn setup_auto(&mut self) {
        if self.hello && !self.pj.setup.auto {
            self.pj.setup.auto = true;
            if self.cards.iter().all(crate::cards::packed) && self.ut.is_none() {
                self.setup_open();
            }
        }
    }
    fn setup_kind(&self, pc: &Value) -> String {
        self.pj.setup.engine.clone().unwrap_or_else(|| str_of(pc, "kind").to_string())
    }
    /// look something up once per visit
    pub(super) fn setup_once(&mut self, key: String, args: &[&str], what: &str) {
        // (one look at a time: a second one in the same moment would be dropped, so it waits for its turn)
        if !self.pj.setup.tried.contains(&key) && !self.pj.upd.busy && crate::updates::free(&self.be.updates_job()) {
            self.pj.setup.tried.push(key);
            self.updates_go(args, false, what.to_string());
        }
    }

    pub(super) fn setup_page(&mut self, ui: &mut egui::Ui) {
        self.setup_body(ui);
        // (nothing here yet that could answer: an account is the other way to begin)
        if self.cards.iter().all(crate::cards::packed) {
            self.subs_section(ui);
        }
    }
    /// Claude, Gemini, Codex and Devin on the owner's own subscriptions, and DeepSeek with a key: each with its state and its one button (signin.rs)
    pub(super) fn subs_section(&mut self, ui: &mut egui::Ui) {
        section(ui, "Your accounts", "Optional: models on this PC need none of it. Claude, Gemini, Codex and Devin answer through their makers' own programs, on your own sign-in with the maker, and Vabrik never sees a password. DeepSeek takes a key of yours.");
        ui.add_space(TIGHT);
        let cat = self.pj.catalogue.clone();
        self.plans_due();
        let mut go: Option<&str> = None;
        let mut whose: Option<String> = None;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for prov in ["claude", "gemini", "codex", "devin"] {
                let Some(c) = cat.iter().find(|m| m["provider"] == json!(prov)) else { continue };
                // (several accounts of Claude's: accountsui.rs)
                if prov == "claude" && self.be.accounts().several() {
                    whose = self.accounts_rows(ui);
                    go = whose.is_some().then_some(prov).or(go);
                    continue;
                }
                let st = str_of(c, "signin");
                let (out, bad) = (matches!(st, "not-signed-in" | "missing"), st == "error");
                let r = ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if out {
                            sign_in_quiet(ui, prov);
                        } else if st == "signed-in" {
                            // (nothing else is needed: on to the message box, with this maker's model chosen)
                            let b = button(ui, true, "Start a chat");
                            probe(&format!("{}:chat", prov), &b);
                            if b.clicked() {
                                go = Some(prov);
                            }
                        }
                        // (Google's and Cognition's programs come without Vabrik, so there is a press to look for them)
                        if bad || (st == "missing" && matches!(prov, "gemini" | "devin")) {
                            let b = button(ui, !self.pj.claude_checking, "Check again");
                            probe(&format!("{}:again", prov), &b);
                            if b.clicked() {
                                self.sign_check(prov);
                            }
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.label(RichText::new(crate::projects::provider_name(prov)).font(bold(13.0)).color(TEXT()));
                            let (t, col) = match st {
                                "signed-in" => ("signed in", OK()),
                                "not-signed-in" => ("signed out", MUTED()),
                                "missing" => ("not on this PC yet", MUTED()),
                                "error" => (str_of(c, "signinText"), BAD()),
                                _ => ("looking...", MUTED()),
                            };
                            ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(col)).truncate());
                        });
                    });
                });
                probe(&format!("sub:{}", prov), &r.response);
                if out {
                    sign_line(ui, prov);
                } else if st == "signed-in" {
                    if prov == "devin" {
                        self.devin_lines(ui);
                    } else {
                        self.plan_lines(ui, prov);
                    }
                    ui.add_space(TIGHT);
                    if prov == "claude" {
                        self.account_more(ui);
                    }
                }
            }
            self.deepseek_row(ui);
        });
        ui.add_space(WIDE);
        if let Some(p) = go {
            self.pj.setup.open = false;
            self.start_page();
            let mut list = self.pick.cat["list"].as_array().cloned().unwrap_or_default();
            if let Some(a) = &whose {
                crate::accounts::show_as(&mut list, a);
            }
            if let Some(m) = super::pickui::everyday(&list, p) {
                self.choose(p, str_of(m, "id"));
            }
            if whose.is_some() {
                self.next_mut().account = whose;
            }
        }
    }
    /// a voice to talk with: the one that suits this PC is ticked, like the models. Returns the ticked ids and their size
    fn setup_voices(&mut self, ui: &mut egui::Ui, v: &Value, idle: bool) -> (Vec<String>, f64) {
        if v["list"].is_null() && idle {
            self.setup_once("voices".into(), &["voices"], "Looking at the voices on this PC");
        }
        let away: Vec<&Value> = list(&v["list"]).iter().filter(|p| p["have"] != json!(true) && str_of(p, "id") != "more").collect();
        // (names for sounds are for the models, not for talking: offered with the rest, but no reason for this part of the page)
        if away.iter().all(|p| str_of(p, "id") == "sounds") {
            return (vec![], 0.0);
        }
        section(ui, "For talking", "Vabrik can listen and read replies aloud, all on this PC. What is ticked here is what suits this PC; without it the small voice speaks.");
        ui.add_space(TIGHT);
        let best = str_of(v, "best");
        let first = |p: &Value| matches!(str_of(p, "id"), "small" | "listen") || str_of(p, "id") == best;
        let mut t = self.pj.setup.voices.clone().unwrap_or_else(|| away.iter().filter(|p| first(p)).map(|p| str_of(p, "id").to_string()).collect());
        for p in &away {
            let id = str_of(p, "id");
            let on = t.iter().any(|x| x == id);
            let note = if p["fits"] == json!(true) { String::new() } else { format!("It needs a graphics card with {} GB, which this PC does not have.", p["card"]) };
            if pick(ui, &format!("voice:{}", id), on, false, idle, str_of(p, "name"), &gb(p["left"].as_f64().unwrap_or(0.0)), &[str_of(p, "what").to_string(), note]) {
                if on {
                    t.retain(|x| x != id);
                } else {
                    t.push(id.to_string());
                }
                self.pj.setup.voices = Some(t.clone());
            }
        }
        t.retain(|x| away.iter().any(|p| str_of(p, "id") == x));
        let n = away.iter().filter(|p| t.iter().any(|x| x == str_of(p, "id"))).filter_map(|p| p["left"].as_f64()).sum();
        (t, n)
    }
    /// the small model for any PC: one button, no test on the graphics card
    pub(super) fn small_line(&mut self, ui: &mut egui::Ui, v: &Value, idle: bool) {
        let s = &v["small"];
        if s["have"] != json!(false) || s["can"] == json!(false) {
            return;
        }
        section(ui, "A small model to start with", "Runs on the processor of any PC, without an account and without internet. Good for short questions; for real work pick a bigger one below.");
        ui.add_space(TIGHT);
        ui.horizontal(|ui| {
            let b = button(ui, idle && !self.pj.upd.job.is_object(), &format!("Download it, {}", gb(s["left"].as_f64().unwrap_or(0.0))));
            probe("small:get", &b);
            if b.clicked() {
                self.updates_go(&["small-get"], false, "Downloading the small model".into());
            }
            muted(ui, "LFM3 1.7B by LiquidAI. Free, except for companies with a yearly revenue of 10 million dollars or more.", 12.5);
        });
        let why = str_of(s, "why");
        if !why.is_empty() {
            ui.label(RichText::new(format!("It did not come: {}.", why.trim_end_matches('.'))).font(sans(12.5)).color(WARN()));
        }
        ui.add_space(WIDE);
    }
    fn setup_body(&mut self, ui: &mut egui::Ui) {
        ui.add_space(GAP);
        intro(ui, "Finds the engine and the models that suit this PC, then downloads, tunes and measures them here.", "Everything comes from its publisher, with its checksum: the engine from llama.cpp's own releases on GitHub, the models from Hugging Face. Speeds are measured on this PC, never guessed. A smaller PC gets the best that runs on it, which is not the same as what a bigger one runs. Uncensored and attack-tuned builds are never suggested.");
        let Some(v) = self.pj.upd.view.clone() else {
            muted(ui, "Loading...", 12.0);
            return;
        };
        if v["missing"] == json!(true) {
            notice(ui, "error", None, &crate::updates::no_view(&v), &[]);
            return;
        }
        let run = v["setup"]["run"].clone();
        let job = self.pj.upd.job.clone();
        let idle = !self.pj.upd.busy && crate::updates::free(&job);
        let running = run.is_object() && run["done"] != json!(true);
        // what the page says in its own place below is not said twice
        let below = [&run["why"], &v["setup"]["noList"]["why"]];
        if let Some(m) = self.pj.upd.msg.clone().or_else(|| v["error"].as_str().map(String::from)).filter(|m| !below.iter().any(|b| *b == &json!(m))) {
            let r = ui.scope(|ui| notice(ui, "error", None, &m, &[])).response;
            probe("setupmsg", &r);
            if !running && button(ui, idle, "Try again").clicked() {
                self.pj.setup.tried.clear();
                self.pj.upd.msg = None;
            }
            ui.add_space(GAP);
        }
        if running || (run["done"] == json!(true) && run["ended"] != json!(true) && !self.tour.form && self.pj.setup.ticked.is_none() && self.pj.setup.engine.is_none()) {
            self.setup_progress(ui, &v, &run, idle);
            ui.add_space(WIDE);
            return;
        }

        // the PC
        let pc = v["pc"].clone();
        if !pc.is_object() {
            if idle {
                self.setup_once("scan".into(), &["scan"], "Looking at this PC");
            }
            muted(ui, "Looking at this PC...", 13.0);
            return;
        }
        section(ui, "This PC", "");
        ui.add_space(TIGHT);
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let cards: Vec<String> = list(&pc["cards"]).iter().map(|c| format!("{}, {} GB", str_of(c, "name"), c["gb"])).collect();
            for (k, t) in [
                ("Graphics card", if cards.is_empty() { "none".to_string() } else { cards.join("\n") }),
                ("Memory", format!("{:.0} GB", pc["ramGb"].as_f64().unwrap_or(0.0))),
                ("Processor", format!("{}, {} cores", str_of(&pc, "cpu"), pc["cores"])),
                ("Free on drive", format!("{} {} GB", str_of(&pc, "drive"), v["freeGb"])),
            ] {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(110.0, 18.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(110.0);
                        muted(ui, k, 12.5);
                    });
                    ui.add(egui::Label::new(RichText::new(t).font(sans(13.5)).color(TEXT())).wrap());
                });
            }
            if list(&pc["cards"]).len() > 1 {
                muted(ui, "Models use the biggest card only.", 12.5);
            }
            if !str_of(&pc, "note").is_empty() {
                ui.label(RichText::new(str_of(&pc, "note")).font(sans(12.5)).color(WARN()));
            }
        });
        probe("setuppc", &r.response);
        ui.add_space(TIGHT);
        ui.horizontal(|ui| {
            let b = button(ui, idle, "Look again");
            probe("setupscan", &b);
            if b.on_hover_text("After a new graphics card or driver").clicked() {
                self.pj.setup.tried.clear();
                self.updates_go(&["scan"], false, "Looking at this PC".into());
            }
            let b = button(ui, true, "Only control another PC from here");
            probe("setupcontrol", &b);
            if b.on_hover_text("Opens a window onto another PC's Vabrik. This PC then needs no engine and no models").clicked() {
                self.control_open();
            }
        });
        ui.add_space(WIDE);
        let kind = self.setup_kind(&pc);
        if kind.is_empty() {
            return;
        }

        // the engine
        section(ui, "Engine", "llama.cpp runs the models. Each kind of graphics card has its own build. Models are measured on the engine they were set up with. Another one can be tried for each model later: Settings, Models on this PC.");
        ui.add_space(TIGHT);
        for e in list(&pc["engines"]) {
            let k = str_of(e, "kind");
            if pick(ui, &format!("engine:{}", k), k == kind, true, idle, str_of(e, "name"), "", &[str_of(e, "why").to_string()]) && k != kind {
                self.pj.setup.engine = Some(k.to_string());
                self.pj.setup.ticked = None;
            }
        }
        // ones this card could use if something were added: shown with what is missing, not to be picked
        for e in list(&pc["later"]) {
            pick(ui, &format!("later:{}", str_of(e, "kind")), false, true, false, str_of(e, "name"), "not on this PC yet", &[str_of(e, "why").to_string()]);
        }
        ui.add_space(GAP);

        // the small one that came with the setup file: nobody has to wait for a download
        if let Some(name) = self.cards.iter().find(|c| crate::cards::packed(c) && c["valid"] == json!(true)).map(|c| str_of(c, "label").to_string()) {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} is here already. It is small and runs on the processor.", name)).font(sans(13.0)).color(TEXT()));
                let b = button(ui, true, "Chat with it now");
                probe("setupsmall", &b);
                if b.on_hover_text("The bigger ones below can be downloaded meanwhile").clicked() {
                    self.start_page();
                }
            });
            ui.add_space(WIDE);
        }

        // the models
        self.small_line(ui, &v, idle);
        section(ui, "Models", "Popular open models from Hugging Face that run on this PC, best first: how big and how new they are, how much they are used, and how many problems they solved where Vabrik's own coding test was run on them. You can add others later: Settings, Models on this PC.");
        ui.add_space(TIGHT);
        let sg = &v["setup"]["suggest"];
        if str_of(sg, "kind") != kind {
            let key = format!("suggest:{}", kind);
            if idle && !self.pj.upd.loading && self.pj.setup.tried.contains(&key) {
                let no = &v["setup"]["noList"];
                let why = if str_of(no, "kind") == kind { sentence(str_of(no, "why")) } else { String::new() };
                let r = ui.label(RichText::new(format!("There is no list yet. {}", why)).font(sans(13.0)).color(WARN()));
                probe("setupnolist", &r);
                ui.add_space(TIGHT);
                let b = button(ui, true, "Try again");
                probe("setupretry", &b);
                if b.clicked() {
                    self.pj.setup.tried.clear();
                    self.pj.upd.msg = None;
                }
                return;
            }
            if idle {
                self.setup_once(key, &["suggest", &kind], "Looking for models that fit this PC");
            }
            muted(ui, "Looking for models that fit this PC...", 13.0);
            return;
        }
        let all = list(&sg["list"]);
        if all.is_empty() {
            muted(ui, "No model of a known publisher fits this PC. It can still control another PC.", 13.0);
            return;
        }
        let mut ticked = self.pj.setup.ticked.clone().unwrap_or_else(|| all.iter().take(1).map(|m| str_of(m, "id").to_string()).collect());
        for m in all {
            let id = str_of(m, "id");
            let on = ticked.iter().any(|t| t == id);
            let mut l = vec![format!("From {}", str_of(m, "maker"))];
            if let Some(p) = m["params"].as_f64().filter(|p| *p > 0.0) {
                l.push(format!("{:.0}B parameters", p / 1e9));
            }
            if !str_of(m, "licence").is_empty() {
                l.push(format!("licence {}", str_of(m, "licence")));
            }
            if m["eyes"]["size"].is_u64() {
                l.push("sees pictures".into());
            }
            if pick(ui, &format!("model:{}", id), on, false, idle, str_of(m, "name"), &gb(whole(m)), &[l.join(", "), str_of(m, "note").to_string(), proof_line(&m["proof"])]) {
                if on {
                    ticked.retain(|t| t != id);
                } else {
                    ticked.push(id.to_string());
                }
                self.pj.setup.ticked = Some(ticked.clone());
            }
        }
        ui.add_space(TIGHT);
        let b = button(ui, true, "Add one I found");
        probe("setupown", &b);
        if b.on_hover_text("By its link on Hugging Face, or a file you have").clicked() {
            self.own_open();
        }
        ui.add_space(GAP);

        // the offline library for the Research page: only what is ticked is downloaded
        section(ui, "For offline research", "The Research page answers questions with a small model that searches and reads. These files let it do that without internet: whole websites, each packed into one file by Kiwix, a non-profit. All of it is optional, and the Research page can add or delete any of it later.");
        ui.add_space(TIGHT);
        let lib = v["library"].clone();
        let sized = list(&lib["list"]).iter().any(|s| s["size"].is_number());
        if !sized && idle {
            self.setup_once("library".into(), &["library"], "Looking at Kiwix's lists");
        }
        let (extra, esize) = if sized {
            let mut on = self.pj.setup.small;
            let m = &lib["model"];
            if m["have"] != json!(true) && pick(ui, "lib:model", on, false, idle, str_of(m, "name"), &gb(m["size"].as_f64().unwrap_or(0.0)), &["A small model made for looking things up: it answers faster than the ones above. Without it, one of those answers.".into()]) {
                on = !on;
                self.pj.setup.small = on;
            }
            let (mut t, mut n) = self.library_ticks(ui, &lib, idle);
            if on && m["have"] != json!(true) {
                t.push("model".into());
                n += m["size"].as_f64().unwrap_or(0.0);
            }
            (t, n)
        } else {
            muted(ui, if idle && self.pj.setup.tried.iter().any(|t| t == "library") { "Kiwix's lists could not be read. The Research page can look again later." } else { "Looking at what there is..." }, 13.0);
            (vec![], 0.0)
        };
        ui.add_space(GAP);
        let (talk, tsize) = self.setup_voices(ui, &v["voices"], idle);
        let esize = esize + tsize;
        ui.add_space(GAP);
        let size: f64 = all.iter().filter(|m| ticked.iter().any(|t| t == str_of(m, "id"))).map(whole).sum();
        let free = v["freeGb"].as_f64().unwrap_or(0.0) * 1e9;
        let fits = size + esize + 15e9 < free;
        ui.horizontal(|ui| {
            let b = primary(ui, idle && fits && !ticked.is_empty(), "Download and set up");
            probe("setupgo", &b);
            if b.clicked() {
                let order = json!({"engine": kind, "models": ticked, "library": extra, "voices": talk}).to_string();
                (self.pj.setup.ticked, self.pj.setup.engine) = (None, None);
                (self.pj.res.ticked, self.pj.setup.small, self.pj.setup.voices) = (Some(vec![]), false, Some(vec![]));
                self.updates_go(&["setup", &order], true, "Setting up this PC".into());
            }
            let t = if ticked.is_empty() {
                "Tick at least one model first.".to_string()
            } else if !fits {
                format!("{} to download, and 15 GB of the drive must stay free: there is not enough room.", gb(size + esize))
            } else {
                format!("{} of models{}, plus the engine", gb(size), if esize > 0.0 { format!(" and {} for {}", gb(esize), match (esize > tsize, tsize > 0.0) { (true, true) => "research and talking", (true, false) => "research", _ => "talking" }) } else { String::new() })
            };
            muted(ui, t, 12.5);
        });
        // (a line of its own: beside the button it ran past the edge of the page)
        muted(ui, "After the download, about 20 to 30 minutes per model to measure it; longer on a slow PC.", 12.5);
        ui.add_space(WIDE);
        section(ui, "Chats you have elsewhere", "Chats from Claude Code, Codex, OpenCode or Pi on this PC can go on here, with any model. They are copied.");
        ui.add_space(TIGHT);
        let b = button(ui, true, "Bring chats over");
        probe("setupbring", &b);
        if b.clicked() {
            self.bring_open();
        }
        ui.add_space(WIDE);
    }

    /// the program for a terminal (cli, onpath.rs): off until the owner switches it on
    pub(super) fn setup_terminal(&mut self, ui: &mut egui::Ui) {
        let cfg = self.be.cfg.clone();
        if !crate::onpath::can(&cfg) {
            return;
        }
        ui.add_space(WIDE);
        section(ui, "In a terminal", "vabrik opens your chats, team and board in the terminal. vabrik ask \"...\" asks one question.");
        ui.add_space(TIGHT);
        // (Windows' list is looked at when the page opens and after a press, not with every picture)
        let on = *self.pj.setup.terminal.get_or_insert_with(|| crate::onpath::on(&cfg));
        let b = toggle(ui, on, "Use vabrik in terminals");
        probe("setupterminal", &b);
        if b.clicked() {
            match crate::onpath::set(&cfg, !on) {
                Ok(()) => self.pj.setup.terminal = Some(!on),
                Err(e) => self.alert = Some(e),
            }
        }
        if on {
            muted(ui, "Terminals you open from now on know it. vabrik help shows everything it can do.", 12.5);
        }
    }

    /// what the setup is doing, and what came out of it
    fn setup_progress(&mut self, ui: &mut egui::Ui, v: &Value, run: &Value, idle: bool) {
        let done = run["done"] == json!(true);
        let job = self.pj.upd.job.clone();
        let step = str_of(run, "step");
        let (stopped, why) = (run["stopped"] == json!(true), if done || job.is_object() { "" } else { str_of(run, "why") });
        // (tests by themselves can be off: then it does not try again either)
        let alone = !stopped && v["settings"]["check"] == json!(true) && str_of(&v["settings"], "when") != "ask";
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let t = if done {
                "This PC is set up".to_string()
            } else if job.is_object() {
                Some(str_of(&job, "text")).filter(|t| !t.is_empty()).unwrap_or("Setting up").to_string()
            } else if why.is_empty() {
                if stopped { "The setup is stopped" } else { "The setup is not finished" }.into()
            } else {
                if stopped { "The setup could not go on" } else { "The setup has to wait" }.into()
            };
            ui.add(egui::Label::new(RichText::new(t).font(display(15.0)).color(TEXT())).truncate());
            if let Some(p) = job["pct"].as_u64().filter(|_| !done) {
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 48.0;
                    gauge(ui, w, p as f32 / 100.0, ACCENT());
                    muted(ui, format!("{}%", p), 12.0);
                });
            }
            if !why.is_empty() {
                let r = ui.label(RichText::new(sentence(why)).font(sans(13.0)).color(WARN()));
                probe("setupwhy", &r);
            }
        });
        probe("setupnow", &r.response);
        ui.add_space(TIGHT);
        let mut line = |name: &str, state: (&str, Option<egui::Color32>), note: String| {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        chip(ui, state.0, state.1);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(name).font(sans(14.0)).color(TEXT())).truncate());
                        });
                    });
                });
                if !note.is_empty() {
                    muted(ui, note, 12.5);
                }
            });
            ui.add_space(TIGHT);
        };
        let kind = str_of(run, "engine");
        let ename = list(&v["pc"]["engines"]).iter().find(|e| str_of(e, "kind") == kind).map(|e| str_of(e, "name").to_string()).unwrap_or_else(|| kind.to_string());
        let entry = |id: &str| list(&v["finds"]).iter().chain(list(&v["setup"]["suggest"]["list"])).find(|f| str_of(f, "id") == id);
        let paints = |id: &str| entry(id).is_some_and(|f| f["makes"].is_string());
        let films = |id: &str| entry(id).is_some_and(|f| f["makes"] == json!("videos"));
        let ids: Vec<&str> = list(&run["models"]).iter().filter_map(Value::as_str).collect();
        // (a model that makes pictures or videos has an engine of its own, and it comes with the first of them)
        let only = !ids.is_empty() && ids.iter().all(|i| paints(i));
        let ename = if only { "stable-diffusion.cpp, for pictures and videos".to_string() } else { ename };
        line(&format!("Engine: {}", ename), if only { if done || step == "measure" { ("ready", Some(OK())) } else if job.is_object() { ("downloading", Some(ACCENT())) } else { ("waits", None) } } else if step == "engine" && !done { if job.is_object() { ("working", Some(ACCENT())) } else { ("waits", None) } } else { ("ready", Some(OK())) }, str_of(run, "build").to_string());
        let mut current = step != "engine";
        let mut trials = vec![];
        for id in ids {
            let res = &run["results"][id];
            let name = entry(id).map(|f| str_of(f, "name")).unwrap_or(id);
            if res["done"] == json!(true) {
                if res["ok"] == json!(true) {
                    let mut l = vec![];
                    for (k, t) in [("python_tps", "writes code at"), ("prose_tps", "text at"), ("prompt_reading_tps", "reads at")] {
                        if let Some(x) = res["measured"][k].as_f64() {
                            l.push(format!("{} {:.0} tokens/s", t, x));
                        }
                    }
                    if let Some(s) = res["measured"]["picture_s"].as_f64() {
                        l.push(format!("makes a picture in {}", if s < 90.0 { format!("{:.0} seconds", s.max(1.0)) } else { format!("{:.0} minutes", s / 60.0) }));
                        trials.push(res.clone());
                    }
                    if let (Some(s), Some(n)) = (res["measured"]["film_s"].as_f64(), res["measured"]["seconds"].as_u64()) {
                        l.push(format!("makes a clip of {} seconds in {}", n, if s < 90.0 { format!("{:.0} seconds", s.max(1.0)) } else { format!("{:.0} minutes", (s / 60.0).max(2.0)) }));
                        trials.push(res.clone());
                    }
                    if let Some(c) = res["ctx"].as_u64() {
                        l.push(format!("remembers {} thousand tokens", c / 1000));
                    }
                    line(name, ("ready", Some(OK())), l.join(", "));
                } else {
                    line(name, ("did not work here", Some(BAD())), str_of(res, "why").to_string());
                }
            } else if current && job.is_object() {
                current = false;
                line(name, (if step == "measure" && films(id) { "trial clip" } else if step == "measure" && paints(id) { "trial picture" } else if step == "measure" { "tuning" } else { "downloading" }, Some(ACCENT())), String::new());
            } else {
                line(name, ("waits", None), String::new());
            }
        }
        if !list(&run["library"]).is_empty() {
            let why = str_of(run, "libraryWhy");
            let s = if !why.is_empty() {
                ("not all of it worked", Some(WARN()))
            } else if done {
                ("ready", Some(OK()))
            } else if step == "library" && job.is_object() {
                ("downloading", Some(ACCENT()))
            } else {
                ("waits", None)
            };
            line("For offline research", s, if why.is_empty() { String::new() } else { format!("{} The Research page can try again.", sentence(why)) });
        }
        if !list(&run["voices"]).is_empty() {
            let why = str_of(run, "voicesWhy");
            let s = if !why.is_empty() {
                ("not all of it worked", Some(WARN()))
            } else if done {
                ("ready", Some(OK()))
            } else if step == "voices" && job.is_object() {
                ("downloading", Some(ACCENT()))
            } else {
                ("waits", None)
            };
            line("For talking", s, if why.is_empty() { String::new() } else { format!("{} Settings, Voice, can try again.", sentence(why)) });
        }
        // the first picture it made here
        for r in trials.iter().filter(|r| r["sample"].is_string()) {
            let (sample, size, film) = (str_of(r, "sample"), &r["measured"]["size"], r["makes"] == json!("videos"));
            muted(ui, if film { "Its trial clip:" } else { "Its trial picture:" }, 12.5);
            ui.add_space(TIGHT);
            if film {
                let f = json!({"path": sample, "still": r["still"], "secs": r["measured"]["seconds"], "name": "the trial clip", "bytes": r["bytes"], "w": size[0], "h": size[1]});
                if super::picui::show(ui, &f) {
                    let p = std::path::PathBuf::from(sample);
                    self.op(Op::Alert, move |be| {
                        // (the PC's own player; a test opens nothing)
                        let (verb, file) = crate::projects::open_call(&p);
                        if !be.cfg.test_mode {
                            crate::projects::shell_open(&verb, &file)?;
                        }
                        Ok(json!({"ok": true}))
                    });
                }
                ui.add_space(TIGHT);
                continue;
            }
            if super::picui::show(ui, &json!({"path": sample, "name": "the trial picture", "bytes": r["bytes"], "w": size[0], "h": size[1]})) {
                self.large = Some(json!({"path": sample, "name": "The trial picture"}));
            }
            ui.add_space(TIGHT);
        }
        ui.add_space(TIGHT);
        if done {
            // the programs behind the hosted models: optional, and the owner signs in, never this app
            muted(ui, "Claude, Gemini, Codex and Devin can work beside these models on their own subscriptions: you sign in under Settings, Accounts. They are optional.", 12.5);
            // (a team from an earlier setup, or one the owner changed, is not about these models)
            let mine: Vec<&str> = run["results"].as_object().into_iter().flatten().filter(|(_, r)| r["ok"] == json!(true)).map(|(_, r)| str_of(r, "card")).collect();
            if self.pj.templates.iter().any(|t| str_of(t, "name") == crate::updates::TEAM && list(&t["roster"]).iter().all(|r| mine.contains(&str_of(&r["model"], "id")))) {
                muted(ui, format!("A coder, a reviewer and a reader on these models are saved as the team \"{}\": choose it on a project's Team page, under More options.", crate::updates::TEAM), 12.5);
            }
            ui.add_space(TIGHT);
            // (a model that makes pictures answers in chats, not in projects)
            let artist = Some(&run["results"]).and_then(Value::as_object).into_iter().flatten().filter(|_| only).find(|(_, r)| r["ok"] == json!(true)).map(|(_, r)| str_of(r, "card").to_string());
            ui.horizontal(|ui| {
                if let Some(id) = artist {
                    let b = primary(ui, !self.sending, "New chat with it");
                    probe("setupchat", &b);
                    if b.clicked() {
                        (self.pj.setup.open, self.pj.upd.open, self.sending) = (false, false, true);
                        self.op(Op::NewSession { prompt: None, from: self.cur.clone() }, move |be| {
                            let id = be.chat_new(None, None, Some(&json!({"provider": "local", "id": id})), None, None)?;
                            let view = be.chat_view(&id).unwrap_or_default();
                            Ok(json!({"id": id, "view": view}))
                        });
                    }
                }
                let b = if only { button(ui, true, "New project") } else { primary(ui, true, "New project") };
                probe("setupproject", &b);
                if b.clicked() {
                    self.pj.setup.open = false;
                    self.pj.upd.open = false;
                    self.open_dialog(false);
                }
                let b = button(ui, idle, "Choose other models");
                probe("setupmore", &b);
                if b.clicked() {
                    self.pj.setup.ticked = Some(vec![]);
                    self.pj.setup.tried.clear();
                }
            });
        } else {
            ui.horizontal(|ui| {
                if job.is_object() {
                    let b = button(ui, !self.pj.upd.busy, "Stop");
                    probe("setupstop", &b);
                    if b.on_hover_text("What was downloaded so far is kept").clicked() {
                        self.updates_halt();
                    }
                    muted(ui, "You can close this page: it goes on by itself.", 12.5);
                } else {
                    let b = primary(ui, idle, if why.is_empty() { "Go on" } else { "Try again" });
                    probe("setupresume", &b);
                    if b.on_hover_text("It goes on where it stopped").clicked() {
                        self.updates_go(&["setup"], true, "Setting up this PC".into());
                    }
                    let b = button(ui, idle, "Choose again");
                    probe("setupagain", &b);
                    if b.on_hover_text("Ends this setup. Models that are finished stay in your list, and what was downloaded is kept").clicked() {
                        (self.pj.setup.ticked, self.pj.setup.engine) = (None, None);
                        self.pj.setup.tried.clear();
                        self.updates_go(&["setup-end"], false, "Ending this setup".into());
                    }
                    muted(ui, if crate::updates::card_taken(run) { "It goes on by itself as soon as the graphics card is free." } else if alone { "It also goes on by itself when it can." } else { "Nothing goes on by itself until you choose." }, 12.5);
                }
            });
        }
    }
}
