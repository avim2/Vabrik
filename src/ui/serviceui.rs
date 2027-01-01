// "Add a service": a company's models by the owner's own key, paid for by use (service.rs). A section of the Setup page, and a page of its
// own: which one, the key, its models with what they cost, and how much it may cost in a month. The key is only ever in the box while it
// is typed: what is kept is never shown again.
use super::setupui::{list, pick, sentence};
use super::theme::*;
use super::uitest::probe;
use super::{App, Confirm, Op, Sure};
use crate::service::{self, dollars, Api};
use crate::util::str_of;
use eframe::egui::{self, Align, Layout, RichText, TextEdit};
use serde_json::{json, Value};

/// more models than this are looked for by name
const FEW: usize = 8;

#[derive(Default)]
pub struct ServiceUi {
    pub open: bool,
    /// counts what the form was about: an answer that belongs to an earlier one is not used. (A key goes to the address it was given for)
    no: u64,
    /// one that is changed; empty: a new one
    pub id: String,
    /// from the list ("deepseek"), or "own" for another address
    pub known: String,
    pub name: String,
    pub base: String,
    pub api: String,
    pub key: String,
    /// its models, as it named them itself
    pub models: Vec<Value>,
    pub on: Vec<String>,
    /// a price typed by hand, where the service names none: (in, out)
    pub price: std::collections::HashMap<String, (String, String)>,
    pub find: String,
    pub limit: String,
    /// the key was accepted: what is ticked can be added
    pub ok: bool,
    /// the address that is being asked
    asked: String,
    pub busy: Option<&'static str>,
    pub msg: Option<String>,
    /// what is there: every service with what it cost this month
    pub view: Option<Vec<Value>>,
    /// the list of services to choose from
    pub known_list: Vec<Value>,
}
fn number(t: &str) -> Option<f64> {
    t.trim().trim_start_matches('$').replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}
/// "$0.30 in, $1.20 out"
fn costs(c: &Value) -> String {
    let p = |k: &str| {
        let v = c[k].as_f64().unwrap_or(0.0);
        if v > 0.0 && v < 0.1 { format!("${:.3}", v) } else { format!("${:.2}", v) }
    };
    match (c["input"].as_f64(), c["output"].as_f64()) {
        (Some(i), Some(o)) if i == 0.0 && o == 0.0 => "free".into(),
        (Some(_), Some(_)) => format!("{} in, {} out", p("input"), p("output")),
        _ => String::new(),
    }
}
fn about(m: &Value) -> String {
    let k = m["context"].as_u64().unwrap_or(0) as f64 / 1000.0;
    let mut t = vec![if k >= 1000.0 { format!("{:.0} million tokens of memory", k / 1000.0) } else { format!("{:.0},000 tokens of memory", k) }];
    if m["pictures"] == json!(true) {
        t.push("sees pictures".into());
    }
    match m["tried"].as_str() {
        Some("tools") => t.push("answered, and can use tools".into()),
        Some("talks") => t.push("answered, but used no tool: good for talking, not for work on files".into()),
        Some(e) if !e.is_empty() => t.push(e.to_string()),
        _ => {}
    }
    t.join(", ")
}

/// the one service that stands with the accounts, by its name in the list (service.rs, KNOWN)
const DEEPSEEK: &str = "deepseek";

impl App {
    /// what there is and what it cost, read again when something changed
    pub(super) fn svc_load(&mut self) {
        self.pj.svc.view = Some(self.be.services_view());
        self.pj.svc.known_list = service::known(&self.be.cfg);
    }
    pub(super) fn svc_open(&mut self, id: &str) {
        self.updates_open();
        self.svc_load();
        let s = &mut self.pj.svc;
        let had = s.view.as_ref().and_then(|l| l.iter().find(|x| !id.is_empty() && x["id"] == json!(id))).cloned();
        let view = s.view.take();
        *s = ServiceUi { open: true, no: s.no + 1, view, known_list: service::known(&self.be.cfg), limit: format!("{}", service::LIMIT), api: Api::Chat.word().into(), ..Default::default() };
        if let Some(h) = had {
            (s.id, s.ok) = (id.into(), true);
            s.known = Some(str_of(&h, "known")).filter(|k| !k.is_empty()).unwrap_or("own").into();
            (s.name, s.base, s.api) = (str_of(&h, "name").into(), str_of(&h, "base").into(), str_of(&h, "api").into());
            s.models = list(&h["models"]).to_vec();
            s.on = s.models.iter().map(|m| str_of(m, "id").to_string()).collect();
            s.limit = format!("{}", h["limit"].as_f64().unwrap_or(service::LIMIT));
        } else if let Some(k) = s.known_list.first().map(|k| str_of(k, "id").to_string()) {
            // (the first of the list, so that the page shows at once what it is about)
            self.svc_choose(&k);
        }
    }
    /// one of the list, or "own" for another address. Its models and prices are shown before there is a key
    pub(super) fn svc_choose(&mut self, id: &str) {
        let cfg = self.be.cfg.clone();
        let s = &mut self.pj.svc;
        let k = s.known_list.iter().find(|k| k["id"] == json!(id)).cloned().unwrap_or_default();
        (s.known, s.name, s.base) = (id.into(), str_of(&k, "name").into(), str_of(&k, "base").into());
        s.api = Some(str_of(&k, "api")).filter(|a| !a.is_empty()).unwrap_or(Api::Chat.word()).into();
        (s.key, s.on, s.msg, s.find, s.ok) = (String::new(), vec![], None, String::new(), false);
        (s.no, s.busy) = (s.no + 1, None);
        s.models = service::from_data(&cfg, id);
    }
    fn svc_asked(&self) -> Value {
        let s = &self.pj.svc;
        json!({"id": s.id, "known": if s.known == "own" { "" } else { &s.known }, "name": s.name.trim(), "base": s.base.trim(), "api": s.api})
    }
    fn svc_connect(&mut self) {
        let (v, key) = (self.svc_asked(), self.pj.svc.key.clone());
        (self.pj.svc.busy, self.pj.svc.msg, self.pj.svc.asked) = (Some("Asking for its models"), None, v["base"].as_str().unwrap_or("").into());
        self.op(Op::SvcLook { no: self.pj.svc.no }, move |be| be.service_look(&v, &key));
    }
    pub(super) fn svc_looked(&mut self, no: u64, r: Result<Value, String>) {
        let s = &mut self.pj.svc;
        if no != s.no {
            return;
        }
        s.busy = None;
        match r {
            // (it is about the address that stood there when it was asked)
            Ok(_) if s.base.trim() != s.asked => (s.ok, s.msg) = (false, Some("You changed the address meanwhile. Press \"Connect\" again.".into())),
            // (it is this page where another one is put in)
            Err(e) => s.msg = Some(e.replace(" You can put in another one under Settings, Accounts.", "")),
            Ok(v) => {
                (s.base, s.api, s.ok) = (str_of(&v, "base").into(), str_of(&v, "api").into(), true);
                if s.name.trim().is_empty() {
                    s.name = str_of(&v, "name").into();
                }
                let had = std::mem::take(&mut s.models);
                s.models = list(&v["models"]).to_vec();
                // (one whose id was typed by hand stays, and so does what was found out about each)
                for h in had.into_iter().filter(|h| s.on.iter().any(|o| h["id"] == json!(o))) {
                    match s.models.iter_mut().find(|m| m["id"] == h["id"]) {
                        Some(m) => m["tried"] = h["tried"].clone(),
                        None => s.models.push(h),
                    }
                }
                // (few models: all are ticked. Of a long list the owner picks)
                if s.on.is_empty() && s.models.len() <= 4 {
                    s.on = s.models.iter().filter(|m| m["cost"].is_object()).map(|m| str_of(m, "id").to_string()).collect();
                }
                if s.models.is_empty() {
                    s.msg = Some(format!("{} named no model that talks.", s.name));
                }
            }
        }
    }
    fn svc_keep(&mut self) {
        let s = &mut self.pj.svc;
        let mut models = vec![];
        for id in &s.on {
            let Some(mut m) = s.models.iter().find(|m| m["id"] == json!(id)).cloned() else { continue };
            if !m["cost"].is_object() {
                let p = s.price.get(id).and_then(|p| Some((number(&p.0)?, number(&p.1)?)));
                let Some((i, o)) = p else {
                    s.msg = Some(format!("What does {} cost? Its page on the service's site says it. Without a price the limit cannot be kept.", str_of(&m, "label")));
                    return;
                };
                m["cost"] = json!({"input": i, "output": o});
            }
            models.push(m);
        }
        let Some(limit) = number(&s.limit).filter(|l| *l > 0.0) else {
            s.msg = Some("How many dollars a month at most?".into());
            return;
        };
        let mut v = self.svc_asked();
        (v["limit"], v["models"]) = (json!(limit), json!(models));
        let key = self.pj.svc.key.clone();
        (self.pj.svc.busy, self.pj.svc.msg) = (Some("Trying each model with one small question"), None);
        self.op(Op::SvcKept { no: self.pj.svc.no }, move |be| {
            let id = be.service_keep(&v, &key)?;
            // (a new one is tried at once: whether it answers, and whether it can use tools, shows only then. One that failed, perhaps because
            // there was no money on the account, is tried again)
            for m in list(&v["models"]).iter().filter(|m| untried(m)).take(6) {
                let r = be.service_try(&id, str_of(m, "id"));
                be.service_note(&id, str_of(m, "id"), &match r {
                    Ok(t) if t["tools"] == json!(true) => "tools".to_string(),
                    Ok(_) => "talks".into(),
                    Err(e) => e,
                });
            }
            Ok(json!(id))
        });
    }
    pub(super) fn svc_kept(&mut self, no: u64, r: Result<Value, String>) {
        // (the trial can take minutes: who has gone on meanwhile stays where they are)
        if no != self.pj.svc.no || !self.pj.svc.open || !self.pj.upd.open || self.desk.inbox {
            if let Err(e) = r {
                self.toast = Some((e, self.now() + 8.0));
            }
            if no == self.pj.svc.no {
                self.pj.svc.busy = None;
            }
            self.svc_load();
            return self.cat_load();
        }
        self.pj.svc.busy = None;
        match r {
            Err(e) => self.pj.svc.msg = Some(e),
            Ok(v) => {
                let id = v.as_str().unwrap_or("").to_string();
                self.pj.svc.open = false;
                self.pj.svc.key.clear();
                self.set_open("accounts");
                self.svc_load();
                self.cat_load();
                uitest_scroll(&format!("svc:{}", id));
            }
        }
    }

    /// Settings, Accounts
    pub(super) fn svc_section(&mut self, ui: &mut egui::Ui) {
        if self.pj.svc.view.is_none() {
            self.svc_load();
        }
        section(ui, "Paid by use", "Optional: with a key of your own for OpenRouter or any other one. You pay them for what you use, and nothing more is sent once your limit for the month is reached.");
        ui.add_space(TIGHT);
        // (DeepSeek stands with the accounts above)
        let l: Vec<Value> = self.pj.svc.view.iter().flatten().filter(|s| s["known"] != json!(DEEPSEEK)).cloned().collect();
        if !l.is_empty() {
            card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                for s in &l {
                    self.svc_row(ui, s);
                }
            });
            ui.add_space(TIGHT);
        }
        let b = button(ui, true, if l.is_empty() { "Add a service" } else { "Add another service" });
        probe("svcadd", &b);
        if b.clicked() {
            self.svc_open("");
        }
        ui.add_space(WIDE);
    }
    /// a service that was added: what it cost this month, and its models
    fn svc_row(&mut self, ui: &mut egui::Ui, s: &Value) {
        let mut chat = None;
        let id = str_of(s, "id");
        let (usd, limit) = (s["usd"].as_f64().unwrap_or(0.0), s["limit"].as_f64().unwrap_or(0.0));
        let r = ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = button(ui, true, "Change");
                probe(&format!("svc:{}:change", id), &b);
                if b.clicked() {
                    self.svc_open(id);
                }
                let b = button(ui, s["key"] == json!(true) && usd < limit, "Start a chat");
                probe(&format!("svc:{}:chat", id), &b);
                if b.clicked() {
                    chat = list(&s["models"]).first().map(|m| format!("{}/{}", id, str_of(m, "id")));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.label(RichText::new(str_of(s, "name")).font(bold(13.0)).color(TEXT()));
                    let (t, col) = if s["key"] != json!(true) {
                        ("its key is gone".to_string(), BAD())
                    } else if usd >= limit {
                        (format!("limit reached: {} this month", dollars(limit)), BAD())
                    } else {
                        (format!("{} of {} this month", dollars(usd), dollars(limit)), if usd >= limit * 0.8 { BAD() } else { MUTED() })
                    };
                    ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(col)).truncate());
                });
            });
        });
        probe(&format!("svc:{}", id), &r.response);
        for m in list(&s["models"]) {
            muted(ui, format!("{}: {}", str_of(m, "label"), about(m)), 12.5);
        }
        if let Some(m) = chat {
            self.pj.setup.open = false;
            self.start_page();
            self.choose(service::PROVIDER, &m);
        }
    }
    /// is DeepSeek among the services here, or could it be?
    pub(super) fn deepseek_due(&mut self) -> bool {
        if self.pj.svc.view.is_none() {
            self.svc_load();
        }
        self.pj.svc.known_list.iter().any(|k| k["id"] == json!(DEEPSEEK)) && !self.pj.svc.view.iter().flatten().any(|s| s["known"] == json!(DEEPSEEK))
    }
    pub(super) fn deepseek_add(&mut self) {
        self.svc_open("");
        self.svc_choose(DEEPSEEK);
    }
    /// DeepSeek stands with the accounts, though it takes a key and no plan (the owner, 28 Dec 2026)
    pub(super) fn deepseek_row(&mut self, ui: &mut egui::Ui) {
        let due = self.deepseek_due();
        for s in self.pj.svc.view.clone().unwrap_or_default().iter().filter(|s| s["known"] == json!(DEEPSEEK)) {
            self.svc_row(ui, s);
        }
        if !due {
            return;
        }
        let r = ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = button(ui, true, "Add your key");
                probe("svc:deepseek:add", &b);
                if b.clicked() {
                    self.deepseek_add();
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.label(RichText::new("DeepSeek").font(bold(13.0)).color(TEXT()));
                    ui.add(egui::Label::new(RichText::new("needs a key, you pay for what you use").font(sans(13.0)).color(MUTED())).truncate());
                });
            });
        });
        probe("svc:deepseek", &r.response);
    }

    pub(super) fn svc_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(GAP);
        let new = self.pj.svc.id.is_empty();
        intro(ui, "Use a company's models with your own key. You make the account there and pay for what you use.", "Vabrik adds nothing to the price and earns nothing from it. Chats with such a model leave this PC; projects and folders that stay on this PC never go there.");
        let idle = self.pj.svc.busy.is_none();
        let (mut connect, mut keep, mut gone) = (false, false, false);

        if new {
            section(ui, "Which one", "");
            ui.add_space(TIGHT);
            let l = self.pj.svc.known_list.clone();
            ui.horizontal_wrapped(|ui| {
                for (id, name) in l.iter().map(|k| (str_of(k, "id"), str_of(k, "name"))).chain([("own", "Another one")]) {
                    let on = self.pj.svc.known == id;
                    let b = if on { primary(ui, idle, name) } else { button(ui, idle, name) };
                    probe(&format!("svcpick:{}", id), &b);
                    if b.clicked() && !on {
                        self.svc_choose(id);
                    }
                }
            });
            ui.add_space(WIDE);
        }
        let s = &mut self.pj.svc;
        if s.known.is_empty() {
            return;
        }
        if s.known == "own" && new {
            section(ui, "Its address", "The service's documentation calls it base URL. Most services take requests in OpenAI's form.");
            ui.add_space(TIGHT);
            let w = ui.available_width();
            let e = ui.add(TextEdit::singleline(&mut s.name).hint_text("Its name").margin(pad(PAD, TIGHT)).desired_width(w * 0.4));
            probe("svcname", &e);
            let e = ui.add(TextEdit::singleline(&mut s.base).hint_text("https://api.example.com/v1").margin(pad(PAD, TIGHT)).desired_width(w));
            probe("svcbase", &e);
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                seg(ui, |ui| {
                    for (a, t) in [(Api::Chat, "OpenAI's form"), (Api::Responses, "OpenAI's newer form"), (Api::Messages, "Anthropic's form")] {
                        let b = seg_btn(ui, s.api == a.word(), t, None);
                        probe(&format!("svcform:{}", a.word()), &b);
                        if b.clicked() {
                            s.api = a.word().into();
                        }
                    }
                });
            });
            ui.add_space(WIDE);
        }
        let host = s.base.trim().trim_start_matches("https://").split('/').next().unwrap_or("").to_string();
        section(ui, "Your key", crate::os::says("The key is locked for your Windows account on this PC. It is never shown again, never written into a log, and never sent to your phone.", "The key is locked for your account on this PC. It is never shown again, never written into a log, and never sent to your phone."));
        ui.add_space(TIGHT);
        let id = egui::Id::new("svc-key");
        let enter = ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let can = idle && (!s.key.trim().is_empty() || !new) && !s.base.trim().is_empty();
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let t = if new { "Connect" } else { "Look again" };
                let b = if s.ok { button(ui, can, t) } else { primary(ui, can, t) };
                probe("svcconnect", &b);
                connect = b.clicked() || (enter && can);
                let w = ui.available_width();
                let e = ui.add(TextEdit::singleline(&mut s.key).id(id).password(true).hint_text(if new { "Paste the key here" } else { "A new key, if it changed" }).margin(pad(PAD, TIGHT)).vertical_align(Align::Center).desired_width(w));
                probe("svckey", &e);
            });
        });
        let page = s.known_list.iter().find(|k| k["id"] == json!(s.known)).map(|k| str_of(k, "keys").to_string()).unwrap_or_default();
        if !page.is_empty() {
            let b = button(ui, true, "Get a key");
            probe("svcget", &b);
            if b.on_hover_text("Opens your browser").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&page));
            }
        }
        if !host.is_empty() {
            muted(ui, format!("It goes to {} and nowhere else.", host), 12.5);
        }
        ui.add_space(WIDE);

        if let Some(t) = s.busy {
            ui.horizontal(|ui| {
                dot(ui, "working");
                muted(ui, t, 13.0);
            });
        }
        if let Some(m) = &s.msg {
            let r = ui.scope(|ui| notice(ui, "error", None, &sentence(m), &[])).response;
            probe("svcwhy", &r);
            ui.add_space(GAP);
        }
        if !s.models.is_empty() {
            section(ui, "Its models", "The prices are in dollars for a million tokens, about 750,000 words: what the model reads, and what it writes. The service's own bill is what counts.");
            ui.add_space(TIGHT);
            if s.models.len() > FEW {
                let w = ui.available_width();
                let e = ui.add(TextEdit::singleline(&mut s.find).hint_text(format!("Find one of {}", s.models.len())).margin(pad(PAD, TIGHT)).desired_width(w));
                probe("svcfind", &e);
            }
            let f = s.find.trim().to_lowercase();
            let hit = |m: &Value| f.is_empty() || str_of(m, "id").to_lowercase().contains(&f) || str_of(m, "label").to_lowercase().contains(&f);
            // (what is ticked stays in sight)
            let (on, off): (Vec<Value>, Vec<Value>) = s.models.iter().filter(|m| s.on.iter().any(|o| m["id"] == json!(o)) || hit(m)).cloned().partition(|m| s.on.iter().any(|o| m["id"] == json!(o)));
            let more = off.len().saturating_sub(FEW);
            for m in on.iter().chain(off.iter().take(FEW)) {
                let id = str_of(m, "id").to_string();
                let is = s.on.contains(&id);
                if pick(ui, &format!("svcmodel:{}", id), is, false, idle, str_of(m, "label"), &costs(&m["cost"]), &[about(m)]) {
                    if is { s.on.retain(|o| *o != id) } else { s.on.push(id.clone()) }
                }
                if is && !m["cost"].is_object() {
                    let p = s.price.entry(id.clone()).or_default();
                    ui.horizontal(|ui| {
                        muted(ui, "It names no price. For a million tokens, in dollars: read", 12.5);
                        let e = ui.add(fit_field(ui, &mut p.0, "0000.00", "0.50"));
                        probe(&format!("svcin:{}", id), &e);
                        muted(ui, "written", 12.5);
                        let e = ui.add(fit_field(ui, &mut p.1, "0000.00", "2.00"));
                        probe(&format!("svcout:{}", id), &e);
                    });
                }
            }
            if more > 0 {
                muted(ui, format!("{} more: type a part of the name.", more), 12.5);
            } else if on.is_empty() && off.is_empty() {
                let b = button(ui, true, &format!("Use \"{}\" as it is written", s.find.trim()));
                probe("svctyped", &b);
                if b.clicked() {
                    let id = std::mem::take(&mut s.find).trim().to_string();
                    s.models.push(service::typed(&id));
                    s.on.push(id);
                }
            }
            ui.add_space(WIDE);
            section(ui, "Your limit", "Counted from each answer, with the prices above. At the limit nothing more is sent until the next month or until you raise it.");
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                muted(ui, "At most", 13.0);
                let e = ui.add(fit_field(ui, &mut s.limit, "10000.00", "5"));
                probe("svclimit", &e);
                muted(ui, "dollars a month", 13.0);
            });
            ui.add_space(WIDE);
            muted(ui, format!("What you write to these models, and the files they read for you, go to {}. How long they keep it, and whether they learn from it, is in their terms.", if s.name.trim().is_empty() { "the service" } else { s.name.trim() }), 12.5);
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                let b = primary(ui, idle && s.ok && !s.on.is_empty(), if new { "Add" } else { "Save" });
                probe("svcsave", &b);
                keep = b.on_disabled_hover_text(if s.ok { "Tick a model first" } else { "Connect with your key first" }).clicked();
                if !new {
                    let b = danger(ui, idle, "Remove");
                    probe("svcremove", &b);
                    gone = b.on_hover_text("The key is deleted from this PC. Chats you had stay.").clicked();
                }
            });
        }
        ui.add_space(WIDE);
        if connect {
            self.svc_connect();
        }
        if keep {
            self.svc_keep();
        }
        if gone {
            let s = &self.pj.svc;
            self.confirm = Some(Confirm::Sure { text: format!("Remove {}?\n\nIts key is deleted from this PC. The chats you had with it stay.", if s.name.trim().is_empty() { "this service" } else { s.name.trim() }), yes: "Remove".into(), what: Sure::Service(s.id.clone()) });
        }
    }
    pub(super) fn svc_remove(&mut self, id: String) {
        self.pj.svc.busy = Some("Removing it");
        self.op(Op::SvcKept { no: self.pj.svc.no }, move |be| be.service_remove(&id).map(|_| Value::Null));
    }
}
/// has this model not answered yet?
fn untried(m: &Value) -> bool {
    !matches!(m["tried"].as_str(), Some("tools" | "talks"))
}
fn uitest_scroll(key: &str) {
    super::uitest::scroll_to(key, Align::Center);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prices_are_read_and_written_as_people_do() {
        assert_eq!((number("$0,5"), number(" 12 "), number("-1"), number("x"), number("")), (Some(0.5), Some(12.0), None, None, None));
        assert_eq!(costs(&json!({"input": 0.3, "output": 1.2})), "$0.30 in, $1.20 out");
        assert_eq!(costs(&json!({"input": 0.044, "output": 0.2})), "$0.044 in, $0.20 out");
        assert_eq!((costs(&json!({"input": 0.0, "output": 0.0})).as_str(), costs(&Value::Null).as_str()), ("free", ""));
        assert_eq!(about(&json!({"context": 1_000_000, "pictures": true})), "1 million tokens of memory, sees pictures");
        assert_eq!(about(&json!({"context": 131_072, "tried": "tools"})), "131,000 tokens of memory, answered, and can use tools");
    }
    /// the key of one service must never go to the address of another
    #[test]
    fn a_late_answer_is_not_put_into_another_services_form() {
        let mut t = super::super::boxtest::start();
        let a = &mut t.app;
        a.svc_open("");
        a.svc_choose("own");
        let answer = || Ok(json!({"base": "https://a.example/v1", "api": "chat", "name": "A", "models": [{"id": "m"}]}));
        let first = a.pj.svc.no;
        (a.pj.svc.base, a.pj.svc.asked) = ("https://a.example".into(), "https://a.example".into());
        // another one was chosen meanwhile
        a.svc_choose("own");
        (a.pj.svc.base, a.pj.svc.key) = ("https://b.example".into(), "made-up".into());
        a.svc_looked(first, answer());
        assert!(!a.pj.svc.ok && a.pj.svc.base == "https://b.example" && a.pj.svc.models.is_empty());
        // or the address was changed in the same form
        let now = a.pj.svc.no;
        a.pj.svc.asked = "https://a.example".into();
        a.svc_looked(now, answer());
        assert!(!a.pj.svc.ok && a.pj.svc.base == "https://b.example" && a.pj.svc.msg.is_some());
        a.pj.svc.asked = "https://b.example".into();
        a.svc_looked(now, Ok(json!({"base": "https://b.example/v1", "api": "chat", "name": "B", "models": [{"id": "m"}]})));
        assert!(a.pj.svc.ok && a.pj.svc.base == "https://b.example/v1");
    }
    #[test]
    fn a_model_that_failed_its_first_question_is_asked_again() {
        assert!(untried(&json!({})) && untried(&json!({"tried": "There is no money left on your account"})));
        assert!(!untried(&json!({"tried": "tools"})) && !untried(&json!({"tried": "talks"})));
    }
}
