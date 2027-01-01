// The Research page (research.rs): a question box like a search engine's, the questions asked so far, and below them what it
// may use: the model that answers, the sources, and the offline library with what can be downloaded for it. The answer itself
// is a chat like any other; `research: true` on its row makes the composer and the top bar leave out what does not apply.
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::updatesui::list;
use super::{App, Op};
use crate::util::str_of;
use eframe::egui::{self, Align, Key, Layout, Modifiers, RichText, TextEdit};
use serde_json::{json, Value};

#[derive(Default)]
pub struct ResUi {
    pub open: bool,
    pub view: Option<Value>,
    pub q: String,
    pub msg: Option<String>,
    pub asking: bool,
    loading: bool,
    again: bool,
    focus: bool,
    /// the key being typed for a search service. It leaves this field only for its own file
    pub(super) key: String,
    /// what is ticked in the library's list; None: what is suggested, while nothing is here yet
    pub ticked: Option<Vec<String>>,
    /// Kiwix's lists were asked for once on this visit
    looked: bool,
    /// a set the owner is about to delete (asked once more)
    dropping: Option<String>,
    /// all questions, not only the last ones
    all: bool,
}

pub enum ROp {
    View,
    Set,
    New { q: String },
}

pub(super) fn size(n: &Value) -> String {
    let b = n.as_f64().unwrap_or(0.0);
    if b >= 10e9 {
        format!("{:.0} GB", b / 1e9)
    } else if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else {
        format!("{:.0} MB", (b / 1e6).max(1.0))
    }
}

impl App {
    pub(super) fn research_open(&mut self) {
        self.pj.res.open = true;
        self.pj.res.focus = true;
        self.pj.res.looked = false;
        self.pj.res.msg = None;
        self.pj.upd.open = false;
        self.pj.setup.open = false;
        self.pj.nodes.open = false;
        self.desk.inbox = false;
        self.pj.upd.job = self.be.updates_job();
        self.research_load();
    }
    pub(super) fn research_load(&mut self) {
        if self.pj.res.loading {
            self.pj.res.again = true;
            return;
        }
        self.pj.res.loading = true;
        self.op(Op::Proj(POp::Res(ROp::View)), |be| Ok(be.research_view()));
    }
    fn research_do(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<Value, String> + Send + 'static) {
        self.pj.res.msg = None;
        self.op(Op::Proj(POp::Res(ROp::Set)), f);
    }
    fn research_set(&mut self, key: String, v: Value) {
        self.research_do(move |be| be.research_set(&key, &v));
    }
    pub(super) fn on_research_op(&mut self, x: ROp, r: Result<Value, String>) {
        match (x, r) {
            (ROp::View, r) => {
                self.pj.res.loading = false;
                match r {
                    Ok(v) => self.pj.res.view = Some(v),
                    Err(e) => self.pj.res.msg = Some(e),
                }
                if std::mem::take(&mut self.pj.res.again) {
                    self.research_load();
                }
            }
            (ROp::Set, Ok(v)) => {
                if v.is_object() {
                    self.pj.res.view = Some(v);
                }
            }
            (ROp::Set, Err(e)) => self.pj.res.msg = Some(e),
            (ROp::New { q }, Ok(v)) => {
                self.pj.res.asking = false;
                let id = str_of(&v, "id").to_string();
                let mut c = super::convo::Conv::default();
                c.loaded = true;
                self.convs.insert(id.clone(), c);
                self.select(&id);
                self.focus_msg = true;
                self.send_prompt(id, q, vec![]);
            }
            (ROp::New { q }, Err(e)) => {
                self.pj.res.asking = false;
                self.pj.res.msg = Some(e);
                if self.pj.res.q.is_empty() {
                    self.pj.res.q = q;
                }
            }
        }
    }
    pub(super) fn research_ask(&mut self) {
        let q = self.pj.res.q.trim().to_string();
        if q.is_empty() || self.pj.res.asking {
            return;
        }
        self.pj.res.asking = true;
        self.pj.res.msg = None;
        self.pj.res.q.clear();
        self.op(Op::Proj(POp::Res(ROp::New { q })), |be| be.research_new());
    }
    /// is the open chat a research chat?
    pub(super) fn cur_research(&self) -> bool {
        !self.cur_is_chain() && self.cur_row().is_some_and(|r| r["research"] == json!(true))
    }

    pub(super) fn research_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(GAP);
        intro(ui, "Ask a question. A model on this PC searches, reads the pages and answers with quotes you can check.", "Vabrik looks up every quote on its page before it shows it, and leaves out what it cannot find there. This model can search and open public web pages and nothing else: no files, no commands. Your questions and the answers stay on this PC, unless you switch your AI subscription on as a source. A search service sees the search words, and a website sees a visit from a program called Vabrik-Research.");
        let v = self.pj.res.view.clone();
        self.research_box(ui, v.as_ref());
        if let Some(m) = self.pj.res.msg.clone() {
            ui.add_space(GAP);
            let r = ui.scope(|ui| notice(ui, "error", None, &m, &[])).response;
            probe("resmsg", &r);
        }
        self.research_past(ui);
        let Some(v) = v else {
            muted(ui, "Loading...", 12.0);
            return;
        };
        ui.add_space(WIDE);
        self.research_sources(ui, &v);
        ui.add_space(WIDE);
        self.library_section(ui, &v);
        ui.add_space(WIDE);
        self.research_models(ui);
        ui.add_space(WIDE);
    }

    fn research_box(&mut self, ui: &mut egui::Ui, v: Option<&Value>) {
        let id = egui::Id::new("research-box");
        let has = ui.memory(|m| m.has_focus(id));
        let mut go = has && ui.input_mut(|i| !i.modifiers.shift && !i.modifiers.alt && i.consume_key(Modifiers::NONE, Key::Enter));
        ui.add_space(TIGHT);
        egui::Frame::new().fill(BG2()).stroke(egui::Stroke::new(1.0, if has { alpha(ACCENT(), 0.55) } else { MENU_HOVER() })).corner_radius(BOX).inner_margin(pad4(WIDE, GAP, PAD, GAP)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let w = ui.available_width() - 6.0;
            let te = ui.add(TextEdit::multiline(&mut self.pj.res.q).id(id).hint_text("What do you want to know?").font(sans(15.5)).desired_rows(1).desired_width(w).frame(egui::Frame::new().inner_margin(pad(0.0, HAIR))));
            probe("resq", &te);
            if std::mem::take(&mut self.pj.res.focus) {
                te.request_focus();
            }
            ui.add_space(HAIR);
            ui.horizontal(|ui| {
                // (the depth stands on the left: inside a right-to-left row it grew to the right and pushed the whole page wider)
                if let Some(v) = v {
                    let now = str_of(&v["settings"], "depth").to_string();
                    let mut to = None;
                    seg(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (k, name, n) in crate::research::DEPTHS {
                                let b = seg_btn(ui, now == k, name, None);
                                probe(&format!("resdepth:{}", k), &b);
                                if b.on_hover_text(format!("Searches and reads up to {} times before it answers", n)).clicked() && now != k {
                                    to = Some(k);
                                }
                            }
                        });
                    });
                    if let Some(k) = to {
                        self.research_set("depth".into(), json!(k));
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let can = !self.pj.res.asking && !self.pj.res.q.trim().is_empty();
                    let b = primary(ui, can, if self.pj.res.asking { "Starting" } else { "Ask" });
                    probe("resask", &b);
                    go |= b.on_hover_text("Enter").clicked();
                });
            });
        });
        if go {
            self.research_ask();
        }
    }

    /// the questions so far, newest first
    fn research_past(&mut self, ui: &mut egui::Ui) {
        let all: Vec<Value> = self.sessions.iter().filter(|r| r["research"] == json!(true) && r["archived"] != json!(true)).cloned().collect();
        let (asked, own): (Vec<Value>, Vec<Value>) = all.into_iter().partition(|r| !str_of(r, "asked").is_empty());
        self.research_rows(ui, own, "Your questions", "Each one is a chat: open it to read the answer again or to ask on. Rename, archive or delete it from its right-click menu, as in the sidebar.");
        // (every question a model sent out, and what came of it)
        self.research_rows(ui, asked, "Asked by your models", "Questions your local models asked the web while they worked. Open one to see each search and page.");
    }
    fn research_rows(&mut self, ui: &mut egui::Ui, mut rows: Vec<Value>, title: &str, more: &str) {
        if rows.is_empty() {
            return;
        }
        rows.sort_by_key(|r| (r["pinned"] != json!(true), std::cmp::Reverse(r["updated"].as_f64().unwrap_or(0.0) as u64)));
        let n = rows.len();
        ui.add_space(WIDE);
        let r = ui.scope(|ui| section(ui, title, more)).response;
        probe(&format!("reslist:{}", title), &r);
        ui.add_space(HAIR);
        ui.spacing_mut().item_spacing.y = 0.0;
        for r in rows.iter().take(if self.pj.res.all { n } else { 5 }) {
            self.session_row(ui, r);
        }
        ui.spacing_mut().item_spacing.y = GAP;
        if n > 5 {
            let b = quiet(ui, |ui| ui.add(egui::Button::new(RichText::new(if self.pj.res.all { "Show fewer".to_string() } else { format!("Show all {}", n) }).font(din(13.0)))));
            probe("resall", &b);
            if b.clicked() {
                self.pj.res.all = !self.pj.res.all;
            }
        }
    }

    /// what the other local models may look up while they work (lookup.rs): the app-wide switches, as under Policies
    fn research_models(&mut self, ui: &mut egui::Ui) {
        section(ui, "For your other models", "A local model that works in a chat or a project can look things up too. These are the defaults: a project can have its own under Permissions. A private folder never gets the web, whatever is set here.");
        ui.add_space(TIGHT);
        match self.pj.policies.get("").cloned() {
            Some(Some(Ok(v))) => {
                let r = card().show(ui, |ui| self.policy_rows(ui, "", &v, &["localWeb", "localLibrary"])).response;
                probe("resmodels", &r);
            }
            Some(Some(Err(e))) => notice(ui, "error", None, &e, &[]),
            Some(None) => {
                muted(ui, "Loading...", 12.0);
            }
            None => self.load_policies(""),
        }
    }

    fn research_sources(&mut self, ui: &mut egui::Ui, v: &Value) {
        section(ui, "What it uses", "A change counts from the next question on.");
        ui.add_space(TIGHT);
        // the model
        let mut pick = None;
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let now = str_of(&v["settings"], "model").to_string();
                    let cards = list(&v["cards"]);
                    let name = match now.as_str() {
                        "auto" => "Choose for me".to_string(),
                        "loaded" => "The running model".to_string(),
                        id => cards.iter().find(|c| str_of(c, "id") == id).map(|c| str_of(c, "label").to_string()).unwrap_or_else(|| id.to_string()),
                    };
                    let b = ui
                        .menu_button((RichText::new(name).font(din(13.0)), RichText::new(ic::DOWN).font(icons(8.0))), |ui| {
                            ui.set_max_width(320.0);
                            let all = [("auto", "Choose for me"), ("loaded", "The running model")].into_iter().chain(cards.iter().map(|c| (str_of(c, "id"), str_of(c, "label"))));
                            for (id, label) in all {
                                let b = ui.selectable_label(now == id, label);
                                probe(&format!("resmodel:{}", id), &b);
                                if b.clicked() {
                                    pick = Some(id.to_string());
                                    ui.close();
                                }
                            }
                        })
                        .response
                        .on_hover_text("Choose for me: the small research model if it is here, else the running one");
                    probe("resmodel", &b);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new("Answers come from").font(sans(14.0)).color(TEXT())).truncate());
                    });
                });
            });
            match v["answers"].as_str() {
                Some(a) => muted(ui, format!("Now: {}. It is loaded when you ask, and other work on this PC's models waits its turn. Bigger models answer more fully, but fill the graphics card.", a), 12.5),
                None => ui.label(RichText::new(str_of(v, "noModel")).font(sans(12.5)).color(WARN())),
            };
        });
        probe("resmodelcard", &r.response);
        if let Some(id) = pick {
            self.research_set("model".into(), json!(id));
        }
        ui.add_space(TIGHT);
        // the small model, while it is not here
        let m = v["library"]["model"].clone();
        if m.is_object() && m["have"] != json!(true) || m.is_null() && !list(&v["cards"]).iter().any(|c| c["own"] == json!(true)) {
            self.library_model(ui, &m);
        }
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (n, s) in list(&v["sources"]).iter().enumerate() {
                if n > 0 {
                    ui.add_space(TIGHT);
                    let (l, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
                    ui.painter().hline(l.x_range(), l.center().y, egui::Stroke::new(1.0, alpha(LINE(), 0.7)));
                    ui.add_space(TIGHT);
                }
                self.research_source(ui, s);
            }
        });
        ui.add_space(TIGHT);
        muted(ui, "Without Brave or your AI subscription this looks in an encyclopedia, papers, questions and answers, and links people shared: good for facts, thin on shopping, local and brand-new things.", 12.5);
    }

    fn library_model(&mut self, ui: &mut egui::Ui, m: &Value) {
        let idle = !self.pj.upd.job.is_object();
        let mut go = false;
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = button(ui, idle, "Download");
                    probe("resmodelget", &b);
                    go = b.clicked();
                    muted(ui, m["size"].as_f64().map(|_| size(&m["size"])).unwrap_or("3.6 GB".into()), 12.5);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new("LiteResearcher 4B").font(sans(14.0)).color(TEXT())).truncate());
                    });
                });
            });
            muted(ui, "A small model trained to look things up. It answers fast and needs about 7 GB of a graphics card. Licence Apache 2.0, from Hugging Face.", 12.5);
        });
        probe("resmodeloffer", &r.response);
        ui.add_space(TIGHT);
        if go {
            self.library_go(&["model".to_string()]);
        }
    }

    fn research_source(&mut self, ui: &mut egui::Ui, s: &Value) {
        let (id, on) = (str_of(s, "id").to_string(), s["on"] == json!(true));
        let (key, needs, ready) = (s["key"] == json!(true), s["needsKey"] == json!(true), s["ready"] == json!(true));
        // (the owner's own subscription: which one, and why it cannot search now)
        let (via, plans) = self.pj.res.view.as_ref().filter(|_| id == "plan").map(|v| (str_of(&v["settings"], "via").to_string(), list(&v["plans"]))).unwrap_or_default();
        let off = if plans.iter().any(|p| str_of(p, "id") == via && p["missing"] == json!(true)) { "not installed" } else { "not signed in" };
        let (mut flip, mut save, mut to) = (false, None, None);
        // (what costs money or needs an account of the owner's says so on the page, the rest behind the "i")
        let say = needs || id == "plan";
        let r = ui.scope(|ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if needs && !key {
                        muted(ui, "no key yet", 12.5);
                    } else if !ready {
                        if let Some(p) = ["claude", "gemini", "codex"].into_iter().find(|p| *p == via) {
                            sign_in_quiet(ui, p);
                        }
                        muted(ui, if id == "plan" { off } else { "nothing downloaded yet" }, 12.5);
                    } else {
                        let b = switch(ui, true, on, str_of(s, "name"));
                        probe(&format!("ressrc:{}", id), &b);
                        flip = b.clicked();
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(str_of(s, "name")).font(sans(14.0)).color(TEXT())).truncate());
                        if !say {
                            about(ui, str_of(s, "what"));
                        }
                    });
                });
            });
            if say {
                muted(ui, str_of(s, "what"), 12.5);
            }
            if !plans.is_empty() {
                ui.add_space(HAIR);
                ui.horizontal(|ui| {
                    seg(ui, |ui| {
                        ui.horizontal(|ui| {
                            for p in plans {
                                let b = seg_btn(ui, str_of(p, "id") == via, str_of(p, "name"), None);
                                probe(&format!("resvia:{}", str_of(p, "id")), &b);
                                if b.clicked() && str_of(p, "id") != via {
                                    to = Some(str_of(p, "id").to_string());
                                }
                            }
                        });
                    });
                });
            }
            if needs {
                ui.horizontal(|ui| {
                    if key {
                        let b = button(ui, true, "Remove the key");
                        probe("reskeydrop", &b);
                        if b.clicked() {
                            save = Some(String::new());
                        }
                    } else {
                        let w = (ui.available_width() - 190.0).clamp(120.0, 320.0);
                        let te = ui.add(TextEdit::singleline(&mut self.pj.res.key).password(true).hint_text("Paste the key here").desired_width(w));
                        probe("reskey", &te);
                        let b = button(ui, !self.pj.res.key.trim().is_empty(), "Save");
                        probe("reskeysave", &b);
                        if b.clicked() {
                            save = Some(std::mem::take(&mut self.pj.res.key));
                        }
                        ui.hyperlink_to(RichText::new("Get a key").font(sans(12.5)), "https://api-dashboard.search.brave.com/");
                    }
                });
                muted(ui, "You make the account and pay Brave yourself: $5 for 1,000 searches, with $5 free every month (December 2026). The key stays on this PC and goes to Brave only.", 12.0);
            }
        });
        probe(&format!("resrow:{}", id), &r.response);
        if flip {
            self.research_set(format!("source:{}", id), json!(!on));
        }
        if let Some(k) = to {
            self.research_set("via".into(), json!(k));
        }
        if let Some(k) = save {
            self.research_do(move |be| be.research_key(&id, &k));
        }
    }

    // ---------------------------------------------------------------- the offline library
    /// download these sets (and "model": the small model); it goes on when the page is closed
    pub(super) fn library_go(&mut self, ids: &[String]) {
        let order = json!(ids).to_string();
        self.pj.res.ticked = Some(vec![]);
        self.research_do(move |be| {
            be.updates_run(&["library-get", &order], false, false, "Downloading for the Research page")?;
            Ok(Value::Null)
        });
    }
    /// the list of what there is to download, with tick boxes: here and on the setup page. Returns the ticked ids and their size
    pub(super) fn library_ticks(&mut self, ui: &mut egui::Ui, lib: &Value, idle: bool) -> (Vec<String>, f64) {
        let sets = list(&lib["list"]);
        let none = !sets.iter().any(|s| s["some"] == json!(true));
        let mut t = self.pj.res.ticked.clone().unwrap_or_else(|| sets.iter().filter(|s| none && s["first"] == json!(true)).map(|s| str_of(s, "id").to_string()).collect());
        for s in sets.iter().filter(|s| s["have"] != json!(true) || s["newer"] == json!(true)) {
            let id = str_of(s, "id");
            let on = t.iter().any(|x| x == id);
            let right = if s["size"].is_number() { size(&s["size"]) } else { String::new() };
            let mut notes = vec![str_of(s, "what").to_string()];
            if s["newer"] == json!(true) {
                notes.push("You have an older edition. The new one replaces it.".into());
            }
            if super::setupui::pick(ui, &format!("lib:{}", id), on, false, idle && s["size"].is_number(), str_of(s, "name"), &right, &notes) {
                if on {
                    t.retain(|x| x != id);
                } else {
                    t.push(id.to_string());
                }
                self.pj.res.ticked = Some(t.clone());
            }
        }
        // (a set that is here by now is not asked for again)
        t.retain(|x| sets.iter().any(|s| str_of(s, "id") == x && (s["have"] != json!(true) || s["newer"] == json!(true)) && s["size"].is_number()));
        let n = sets.iter().filter(|s| t.iter().any(|x| x == str_of(s, "id"))).filter_map(|s| s["size"].as_f64()).sum();
        (t, n)
    }

    fn library_section(&mut self, ui: &mut egui::Ui, v: &Value) {
        section(ui, "Offline library", "Whole websites, each packed into one file with its own search by Kiwix, a non-profit. They work without internet, and nobody sees what you look up in them. They are as old as their date: look for a new edition now and then. Local models look things up in them too.");
        ui.add_space(TIGHT);
        let lib = v["library"].clone();
        let job = self.pj.upd.job.clone();
        let idle = !job.is_object();
        if job.is_object() {
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let b = button(ui, true, "Stop");
                        probe("libstop", &b);
                        if b.on_hover_text("What was downloaded so far is kept").clicked() {
                            self.updates_halt();
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let t = Some(str_of(&job, "text")).filter(|t| !t.is_empty()).unwrap_or(str_of(&job, "what"));
                            ui.add(egui::Label::new(RichText::new(t).font(sans(14.0)).color(TEXT())).truncate());
                        });
                    });
                });
                if let Some(p) = job["pct"].as_u64() {
                    let w = ui.available_width() - 4.0;
                    gauge(ui, w, p as f32 / 100.0, ACCENT());
                }
                muted(ui, "You can leave this page: it goes on by itself.", 12.5);
            });
            probe("libjob", &r.response);
            ui.add_space(TIGHT);
        } else if !self.pj.res.looked && (lib["at"].as_f64().unwrap_or(0.0) as u64) + 86_400_000 < crate::util::now_ms() {
            // what there is, and how big: Kiwix's lists, once a day at most
            self.pj.res.looked = true;
            self.research_do(|be| {
                be.updates_run(&["library"], false, false, "Looking at Kiwix's lists")?;
                Ok(Value::Null)
            });
        }
        // what did not work last time, and what still waits
        let why: Vec<String> = lib["why"].as_object().into_iter().flatten().filter_map(|(k, w)| Some(format!("{}: {}.", list(&lib["list"]).iter().find(|s| str_of(s, "id") == k).map(|s| str_of(s, "name")).unwrap_or("The small model"), w.as_str()?.trim_end_matches('.')))).collect();
        let left: Vec<String> = list(&lib["want"]).iter().filter_map(|x| x.as_str().map(String::from)).collect();
        if idle && !left.is_empty() {
            let r = ui.scope(|ui| notice(ui, "warn", Some("Not everything you asked for is here yet"), &if why.is_empty() { "The download was stopped.".to_string() } else { why.join("\n") }, &[])).response;
            probe("libwhy", &r);
            ui.horizontal(|ui| {
                let b = button(ui, true, "Go on");
                probe("libresume", &b);
                if b.on_hover_text("It goes on where it stopped").clicked() {
                    self.library_go(&[]);
                }
                let b = button(ui, true, "Leave it");
                probe("libleave", &b);
                if b.clicked() {
                    self.research_do(|be| {
                        be.updates_run(&["library-stop"], false, false, "Clearing the list")?;
                        Ok(Value::Null)
                    });
                }
            });
            ui.add_space(GAP);
        }
        // what is here
        let sets = list(&lib["list"]).to_vec();
        for s in sets.iter().filter(|s| s["some"] == json!(true)) {
            self.library_here(ui, s, v);
        }
        // files the owner put there: they count as well
        let named: Vec<&str> = sets.iter().flat_map(|s| list(&s["files"])).filter_map(Value::as_str).collect();
        for f in list(&v["files"]).iter().filter(|f| !named.contains(&str_of(f, "file"))) {
            let one = json!({"id": f["file"], "name": f["file"], "files": [f["file"]], "what": "Put there by you."});
            self.library_here(ui, &one, v);
        }
        if sets.is_empty() {
            if idle && self.pj.res.looked {
                muted(ui, "Kiwix's lists could not be read. Open this page again to try once more.", 13.0);
            } else {
                muted(ui, "Looking at what there is...", 13.0);
            }
            return;
        }
        ui.add_space(TIGHT);
        let (t, n) = self.library_ticks(ui, &lib, idle);
        let free = v["free"].as_f64().unwrap_or(0.0);
        let fits = n + 15e9 < free;
        ui.horizontal(|ui| {
            // (the page's filled button is Ask)
            let b = button(ui, idle && !t.is_empty() && fits, "Download what is ticked");
            probe("libget", &b);
            if b.clicked() {
                self.library_go(&t);
            }
            let s = if t.is_empty() {
                format!("{} free on this drive.", size(&json!(free)))
            } else if fits {
                format!("{}, {} free on this drive.", size(&json!(n)), size(&json!(free)))
            } else {
                format!("{} to download, and 15 GB of the drive must stay free: there is not enough room.", size(&json!(n)))
            };
            muted(ui, s, 12.5);
        });
    }

    /// one set that is on this PC
    fn library_here(&mut self, ui: &mut egui::Ui, s: &Value, v: &Value) {
        let id = str_of(s, "id").to_string();
        let files: Vec<String> = list(&s["files"]).iter().filter_map(|f| f.as_str().map(String::from)).collect();
        let bytes: f64 = list(&v["files"]).iter().filter(|f| files.iter().any(|n| n == str_of(f, "file"))).filter_map(|f| f["size"].as_f64()).sum();
        let date = files.iter().filter_map(|f| f.strip_suffix(".zim")?.rsplit('_').next().filter(|d| d.len() >= 7 && d.as_bytes()[4] == b'-')).max().unwrap_or("").to_string();
        let asked = self.pj.res.dropping.as_deref() == Some(id.as_str());
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    if asked {
                        let b = ui.add(egui::Button::new(RichText::new("Delete it").color(BAD())));
                        probe(&format!("libdropyes:{}", id), &b);
                        if b.clicked() {
                            self.pj.res.dropping = None;
                            let files = files.clone();
                            self.research_do(move |be| {
                                let mut v = Value::Null;
                                for f in &files {
                                    v = be.research_drop(f)?;
                                }
                                be.updates_run(&["library-show"], false, false, "Reading the library")?;
                                Ok(v)
                            });
                        }
                        let b = button(ui, true, "Keep it");
                        probe(&format!("libdropno:{}", id), &b);
                        if b.clicked() {
                            self.pj.res.dropping = None;
                        }
                    } else {
                        let b = icon_button(ui, !self.pj.upd.job.is_object(), ic::DELETE, false, "Delete it from this PC");
                        probe(&format!("libdrop:{}", id), &b);
                        if b.clicked() {
                            self.pj.res.dropping = Some(id.clone());
                        }
                        chip(ui, "on this PC", Some(OK()));
                    }
                    muted(ui, size(&json!(bytes)), 12.5);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(str_of(s, "name")).font(sans(14.0)).color(TEXT())).truncate());
                    });
                });
            });
            muted(ui, if date.is_empty() { str_of(s, "what").to_string() } else { format!("{} Edition of {}.", str_of(s, "what"), date) }, 12.5);
        });
        probe(&format!("libhere:{}", id), &r.response);
        ui.add_space(TIGHT);
    }
}
