// The Connectors page (connect.rs): the services the owner connected, where each is used, what it can do and what needs their yes, and how to
// add one. A key is typed here and never shown again; signing in happens on the service's own page in the browser.
use super::uitest::probe;
use super::{theme::*, App, Op};
use crate::util::*;
use eframe::egui::{self, Align, Label, Layout, RichText, TextEdit, Ui};
use serde_json::{json, Value};

#[derive(Clone, Default)]
struct Form {
    /// the key of a known one; "" = any other
    key: String,
    name: String,
    url: String,
    /// key, own or sign
    how: String,
    make: String,
    /// what to do there: (a step, a text to copy)
    steps: Vec<(String, String)>,
    pass: String,
    client: String,
    secret: String,
}
#[derive(Default)]
pub struct ConnectUi {
    pub open: bool,
    page: Option<Value>,
    pub due: bool,
    form: Option<Form>,
    /// the one whose tools are shown, and the words they are narrowed by
    show: Option<String>,
    find: String,
    sure: Option<String>,
    error: String,
    /// a sign-in page to open in the browser
    pub go: Option<String>,
}
/// what may be chosen for one thing a service can do
const SAY: [(&str, &str); 3] = [("", "Ask as usual"), ("go", "Always allow"), ("never", "Never")];

impl App {
    pub(super) fn connect_open(&mut self) {
        self.updates_open();
        self.connect = ConnectUi { open: true, due: true, ..Default::default() };
    }
    /// the page with the form for one service, filled in (a plugin names it)
    pub(super) fn connect_with(&mut self, name: &str, url: &str) {
        self.connect_open();
        self.connect.form = Some(Form { name: name.into(), url: url.into(), how: "sign".into(), ..Default::default() });
    }
    pub(super) fn on_connect(&mut self, r: Result<Value, String>) {
        match r {
            Ok(v) if v["list"].is_array() => self.connect.page = Some(v),
            Ok(v) => {
                self.connect.error.clear();
                self.connect.due = true;
                if v["id"].is_string() {
                    self.connect.form = None;
                }
            }
            Err(e) => (self.connect.error, self.connect.due) = (e, true),
        }
    }
    /// a page to sign in on goes to the browser, whatever page of Vabrik is open
    pub(super) fn connect_browser(&mut self, ctx: &egui::Context) {
        if let Some(u) = self.connect.go.take() {
            // (a test has no browser)
            if self.ut.is_none() {
                ctx.open_url(egui::OpenUrl::new_tab(u));
            }
        }
    }
    fn connect_do(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<Value, String> + Send + 'static) {
        self.op(Op::Connect, move |be| f(be).map(|_| json!({})));
    }
    pub(super) fn connect_page(&mut self, ui: &mut Ui) {
        if std::mem::take(&mut self.connect.due) {
            self.op(Op::Connect, |be| Ok(be.connect_view()));
        }
        ui.add_space(GAP);
        intro(ui, "Let every model use your services, such as GitHub, Notion or Jira.", "A model can look things up there and, after your yes, change them. You sign in on the service's own page. The sign-in is locked up on this PC: no model sees it, and it goes to that service alone. What a model sends there leaves this PC, so in folders and projects that stay on this PC no service is used.");
        ui.add_space(PAD);
        if !self.connect.error.is_empty() {
            let r = ui.add(Label::new(RichText::new(self.connect.error.clone()).font(sans(13.0)).color(BAD())).wrap());
            probe("connect:error", &r);
            ui.add_space(TIGHT);
        }
        if self.connect.form.is_some() {
            return self.connect_form(ui);
        }
        let Some(v) = self.connect.page.clone() else {
            muted(ui, "One moment", 13.0);
            return;
        };
        let list = v["list"].as_array().cloned().unwrap_or_default();
        for a in &list {
            self.connect_row(ui, a);
            ui.add_space(GAP);
        }
        if !list.is_empty() {
            ui.add_space(GAP);
        }
        heading(ui, if list.is_empty() { "Connect a service" } else { "Connect another one" });
        ui.add_space(TIGHT);
        let row = |ui: &mut Ui, key: &str, name: &str, about: &str| {
            let mut hit = false;
            let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = button(ui, true, "Connect");
                    probe(&format!("connect:new:{}", key), &b);
                    hit = b.clicked();
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new(name).font(bold(14.0)).color(TEXT()));
                        ui.add(Label::new(RichText::new(about).font(sans(13.0)).color(MUTED())).truncate());
                    });
                });
            });
            probe(&format!("connect:known:{}", key), &r.response);
            ui.add_space(TIGHT);
            hit
        };
        let mut pick = None;
        for k in v["known"].as_array().into_iter().flatten().filter(|k| k["there"] != json!(true)) {
            if row(ui, str_of(k, "key"), str_of(k, "name"), str_of(k, "about")) {
                pick = Some(Form { key: str_of(k, "key").into(), name: str_of(k, "name").into(), url: str_of(k, "url").into(), how: str_of(k, "how").into(), make: str_of(k, "make").into(), steps: serde_json::from_value(k["steps"].clone()).unwrap_or_default(), ..Default::default() });
            }
        }
        if row(ui, "other", "Another service", "Any that gives you an address for connectors (MCP)") {
            pick = Some(Form::default());
        }
        if let Some(f) = pick {
            self.connect.error.clear();
            // (nothing to fill in: the browser opens at once)
            if f.how == "sign" {
                self.op(Op::Connect, move |be| be.connect_add(&json!({"key": f.key})));
            } else {
                self.connect.form = Some(f);
            }
        }
    }
    fn connect_row(&mut self, ui: &mut Ui, a: &Value) {
        let id = str_of(a, "id").to_string();
        let (on, busy, open) = (a["on"] == json!(true), a["busy"] == json!(true), self.connect.show.as_deref() == Some(&id));
        let tools = a["tools"].as_array().cloned().unwrap_or_default();
        let line = |ui: &mut Ui, t: &str, c: egui::Color32| ui.add(Label::new(RichText::new(t).font(sans(13.0)).color(c)).wrap());
        let f = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, GAP as i8));
        let r = f.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let s = switch(ui, true, on, &format!("{} is on", str_of(a, "name"))).on_hover_text(if on { "Off: it stays connected, and no model can use it" } else { "On: models can use it again" });
                    probe(&format!("connect:on:{}", id), &s);
                    if s.clicked() {
                        let i = id.clone();
                        self.connect_do(move |be| be.connect_set(&i, &json!({"on": !on})));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(Label::new(RichText::new(str_of(a, "name")).font(bold(14.5)).color(TEXT())).truncate());
                    });
                });
            });
            let host = url::Url::parse(str_of(a, "url")).ok().and_then(|u| u.host_str().map(String::from)).unwrap_or_default();
            ui.add(Label::new(RichText::new(match a["about"].as_str() { Some(t) => format!("{} at {}", t, host), None => host }).font(sans(12.5)).color(MUTED())).truncate());
            if busy {
                let page = a["open"].as_str().map(String::from);
                let r = line(ui, if page.is_some() { "Sign in on the page that has opened in your browser. Vabrik waits for it." } else { "Vabrik is asking it what it can do." }, TEXT());
                probe(&format!("connect:waits:{}", id), &r);
                ui.horizontal(|ui| {
                    quiet(ui, |ui| {
                        if let Some(p) = page {
                            let b = button(ui, true, "Open the page again");
                            probe(&format!("connect:again:{}", id), &b);
                            if b.clicked() {
                                self.connect.go = Some(p.clone());
                            }
                            let b = button(ui, true, "Copy its address");
                            probe(&format!("connect:copy:{}", id), &b);
                            if b.clicked() {
                                ui.ctx().copy_text(p);
                            }
                        }
                        let b = button(ui, true, "Stop");
                        probe(&format!("connect:stop:{}", id), &b);
                        if b.clicked() {
                            let i = id.clone();
                            self.connect_do(move |be| {
                                be.connect_stop(&i);
                                Ok(json!({}))
                            });
                        }
                    });
                });
            } else if let Some(w) = a["why"].as_str() {
                let r = line(ui, w, WARN());
                probe(&format!("connect:why:{}", id), &r);
            }
            // (where it is used: the owner's chats, and each project that may send something out)
            if on && !busy && !tools.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(TIGHT, HAIR);
                    ui.label(RichText::new("Used in").font(sans(12.5)).color(MUTED()));
                    let c = a["chats"] == json!(true);
                    let b = toggle(ui, c, "Chats").on_hover_text("Every chat without a project");
                    probe(&format!("connect:chats:{}", id), &b);
                    if b.clicked() {
                        let i = id.clone();
                        self.connect_do(move |be| be.connect_set(&i, &json!({"chats": !c})));
                    }
                    let l: Vec<(String, String)> = self.pj.projects.iter().filter(|p| p["boundary"]["mode"] != json!("local-only")).map(|p| (str_of(p, "id").to_string(), str_of(p, "name").to_string())).collect();
                    for (p, n) in l {
                        let is = a["projects"].as_array().is_some_and(|l| l.iter().any(|x| *x == json!(p)));
                        let b = toggle(ui, is, &n).on_hover_text(format!("The architect and the roles of {}", n));
                        probe(&format!("connect:proj:{}:{}", id, p), &b);
                        if b.clicked() {
                            let i = id.clone();
                            self.connect_do(move |be| be.connect_set(&i, &json!({"project": [p, !is]})));
                        }
                    }
                });
            }
            ui.horizontal(|ui| {
                quiet(ui, |ui| {
                    if !tools.is_empty() {
                        let b = button(ui, true, &if open { "Hide what it can do".to_string() } else { format!("What it can do ({})", tools.len()) });
                        probe(&format!("connect:tools:{}", id), &b);
                        if b.clicked() {
                            self.connect.show = (!open).then(|| id.clone());
                            self.connect.find.clear();
                        }
                    }
                    if !busy {
                        let anew = a["why"].is_string() || a["signed"] != json!(true);
                        if a["how"] != json!("key") && anew {
                            let b = button(ui, true, "Sign in");
                            probe(&format!("connect:sign:{}", id), &b);
                            if b.clicked() {
                                let i = id.clone();
                                self.connect_do(move |be| {
                                    be.connect_go(&i, true);
                                    Ok(json!({}))
                                });
                            }
                        }
                        let b = button(ui, true, if anew { "Try again" } else { "Refresh" }).on_hover_text("Asks the service again what it can do");
                        probe(&format!("connect:look:{}", id), &b);
                        if b.clicked() {
                            let i = id.clone();
                            self.connect_do(move |be| {
                                be.connect_go(&i, false);
                                Ok(json!({}))
                            });
                        }
                    }
                    // (while it waits there is Stop, right above)
                    if busy {
                        return;
                    }
                    let sure = self.connect.sure.as_deref() == Some(&id);
                    let b = if sure { danger(ui, true, "Remove for good") } else { button(ui, true, "Remove") };
                    let b = b.on_hover_text("Forgets the service and its sign-in on this PC. At the service itself, take Vabrik off the list of connected programs as well");
                    probe(&format!("connect:drop:{}", id), &b);
                    if b.clicked() {
                        self.connect.sure = if sure { None } else { Some(id.clone()) };
                        if sure {
                            let i = id.clone();
                            self.connect_do(move |be| be.connect_drop(&i));
                        }
                    }
                });
            });
            if open {
                self.connect_tools(ui, &id, &tools);
            }
        });
        probe(&format!("connect:{}", id), &r.response);
    }
    fn connect_tools(&mut self, ui: &mut Ui, id: &str, tools: &[Value]) {
        ui.add_space(TIGHT);
        muted(ui, "\"Ask as usual\" goes by the chat's permission mode: Manual asks for everything, Edits and Auto ask before something is changed, Auto+ never asks.", 12.5);
        if tools.len() > 12 {
            let r = ui.add(TextEdit::singleline(&mut self.connect.find).desired_width(220.0).font(sans(13.5)).char_limit(60).hint_text("Find by words"));
            probe("connect:find", &r);
        }
        let find = self.connect.find.to_lowercase();
        let l = tools.iter().filter(|t| find.split_whitespace().all(|w| format!("{} {}", str_of(t, "title"), str_of(t, "about")).to_lowercase().contains(w)));
        for t in l {
            let name = str_of(t, "name").to_string();
            ui.add_space(TIGHT);
            ui.add(Label::new(RichText::new(str_of(t, "title")).font(bold(13.5)).color(TEXT())).truncate());
            let does = match (t["read"] == json!(true), t["grave"] == json!(true)) { (true, _) => "", (_, true) => "Changes something, cannot be undone. ", _ => "Changes something. " };
            let about = format!("{}{}", does, str_of(t, "about"));
            if !about.is_empty() {
                ui.add(Label::new(RichText::new(about.trim()).font(sans(12.5)).color(MUTED())).truncate());
            }
            seg(ui, |ui| {
                ui.horizontal(|ui| {
                    for (k, n) in SAY {
                        let is = t["kept"] == json!(k);
                        let b = seg_btn(ui, is, n, None);
                        probe(&format!("connect:say:{}:{}", name, k), &b);
                        if b.clicked() && !is {
                            let (i, n) = (id.to_string(), name.clone());
                            self.connect_do(move |be| be.connect_set(&i, &json!({"tool": [n, k]})));
                        }
                    }
                });
            });
        }
    }
    fn connect_form(&mut self, ui: &mut Ui) {
        let Some(mut f) = self.connect.form.clone() else { return };
        let other = f.key.is_empty();
        heading(ui, &if other { "Connect another service".to_string() } else { format!("Connect {}", f.name) });
        ui.add_space(TIGHT);
        let label = |ui: &mut Ui, t: &str| { ui.label(RichText::new(t).font(sans(13.0)).color(MUTED())); };
        let field = |ui: &mut Ui, s: &mut String, key: &str, hint: &str, hidden: bool| {
            let r = ui.add(TextEdit::singleline(s).desired_width(ui.available_width().min(460.0)).font(sans(13.5)).char_limit(8000).password(hidden).hint_text(hint));
            probe(key, &r);
            ui.add_space(GAP);
        };
        if other {
            label(ui, "Address");
            field(ui, &mut f.url, "connect:url", "https://mcp.example.com/mcp", false);
            label(ui, "Name (models and you call it by this)");
            field(ui, &mut f.name, "connect:name", "Tracker", false);
            label(ui, "Key (leave this empty to sign in on its page)");
            field(ui, &mut f.pass, "connect:pass", "Paste the key here", true);
            muted(ui, "Only connect a service you trust: what a model sends there leaves this PC, and models read what it answers.", 13.0);
        } else {
            let t = if f.how == "key" {
                format!("Make a key on {}'s page and paste it here. Give it only the rights that models should have, such as reading your repositories.", f.name)
            } else {
                format!("{} lets in only programs that are registered there. You register yours once; after that you sign in on {}'s page.", f.name, f.name)
            };
            ui.add(Label::new(RichText::new(t).font(sans(13.5)).color(TEXT())).wrap());
            ui.add_space(TIGHT);
            let b = button(ui, true, "Open its page");
            probe("connect:make", &b);
            if b.clicked() {
                self.connect.go = Some(f.make.clone());
            }
            ui.add_space(GAP);
            for (i, (t, copy)) in f.steps.iter().enumerate() {
                ui.horizontal_top(|ui| {
                    ui.add_sized([18.0, 18.0], Label::new(RichText::new(format!("{}", i + 1)).font(bold(13.5)).color(ACCENT())));
                    ui.vertical(|ui| {
                        ui.add(Label::new(RichText::new(t.as_str()).font(sans(13.5)).color(TEXT())).wrap());
                        if !copy.is_empty() {
                            ui.horizontal(|ui| {
                                let b = button(ui, true, "Copy");
                                probe(&format!("connect:copy:{}", i), &b);
                                if b.clicked() {
                                    ui.ctx().copy_text(copy.clone());
                                    self.toast_good = "Copied.".into();
                                    self.toast = Some((self.toast_good.clone(), self.now() + 2.0));
                                }
                                ui.add(Label::new(RichText::new(copy.as_str()).font(mono(12.0)).color(MUTED())).truncate());
                            });
                        }
                    });
                });
                ui.add_space(TIGHT);
            }
            if !f.steps.is_empty() {
                ui.add_space(TIGHT);
            }
            if f.how == "key" {
                label(ui, "Key");
                field(ui, &mut f.pass, "connect:pass", "Paste the key here", true);
            } else {
                label(ui, "Client ID");
                field(ui, &mut f.client, "connect:client", "Paste the client ID here", false);
                label(ui, "Client secret (leave this empty if it gave you none)");
                field(ui, &mut f.secret, "connect:secret", "Paste the secret here", true);
            }
        }
        ui.add_space(GAP);
        let can = if other { !f.url.trim().is_empty() } else if f.how == "key" { !f.pass.trim().is_empty() } else { !f.client.trim().is_empty() };
        let (mut add, mut leave) = (false, false);
        ui.horizontal(|ui| {
            let b = primary(ui, can, "Connect");
            probe("connect:add", &b);
            add = b.clicked();
            let b = button(ui, true, "Cancel");
            probe("connect:cancel", &b);
            leave = b.clicked();
        });
        if add {
            let v = json!({"key": f.key, "name": f.name, "url": f.url, "pass": f.pass, "client": f.client, "secret": f.secret});
            self.op(Op::Connect, move |be| be.connect_add(&v));
        }
        self.connect.form = if leave { None } else { Some(f) };
        if leave {
            self.connect.error.clear();
        }
    }
    /// for the look at every page (cleantest.rs): long names, one that waits and one that is over, with its tools open
    pub(super) fn ut_connect(&mut self, long: &str) {
        let t = |n: &str, read: bool, kept: &str| json!({"name": n, "title": long, "about": long, "read": read, "grave": !read, "kept": kept});
        let a = |id: &str, more: Value| {
            let mut a = json!({"id": id, "key": "", "name": long, "url": format!("https://{}.example.com/mcp", id), "how": "sign", "on": true, "chats": true, "projects": [], "signed": true, "why": null, "tools": [t("a", true, ""), t("b", false, "go"), t("c", false, "never")], "busy": false, "open": null});
            a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            a
        };
        let known: Vec<Value> = crate::connect::KNOWN.iter().map(|k| json!({"key": k.key, "name": k.name, "about": k.about, "how": "key"})).collect();
        (self.connect.show, self.connect.due) = (Some("a1".into()), false);
        self.connect.page = Some(json!({"list": [a("a1", json!({"why": "It wants you to sign in again."})), a("a2", json!({"busy": true, "open": "https://example.com", "tools": []}))], "known": known}));
    }
}
