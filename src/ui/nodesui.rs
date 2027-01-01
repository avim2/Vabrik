// The window's side of multi-PC nodes (nodes.rs): the My PCs page (this PC's name and key fingerprint, listening on one
// chosen address, the pairing code, pairing with another PC, the paired PCs with what each advertises, Remove, the log),
// the project's "where work may run" row on the Team tab, and the roles that run on another PC with their substitutes.
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::{App, Confirm, Op, Sure};
use crate::nodes::CodeFor;
use crate::util::{ago, str_of};
use eframe::egui::{self, Color32, RichText, TextEdit};
use serde_json::{json, Value};

#[derive(Default)]
pub struct NodesUi {
    pub open: bool,
    pub view: Option<Value>,
    pub bind: String,
    pub port: String,
    /// the name fields being edited, by device id ("me": this PC)
    pub names: std::collections::HashMap<String, String>,
    pub pair_addr: String,
    pub pair_code: String,
    pub relay_line: String,
    /// what is being saved: a device's id and its new name, or the relay's line under RELAY. It leaves its box when that has worked
    sent: Option<(String, String)>,
    pub msg: Option<(String, bool)>,
    pub busy: bool,
    pub loading: bool,
    /// something changed while the page was being read: read it once more
    pub again: bool,
    /// Windows' firewall stops this program; when that was looked at last
    pub stopped: (f64, bool),
}

const RELAY: &str = "relay";

pub enum NOp {
    View,
    Act,
}

fn gb(n: &Value) -> String {
    match n.as_u64() {
        Some(b) if b >= 1 << 30 => format!("{:.1} GB", b as f64 / (1u64 << 30) as f64),
        Some(b) if b >= 1 << 20 => format!("{:.0} MB", b as f64 / (1u64 << 20) as f64),
        Some(b) if b > 0 => format!("{} KB", b / 1024),
        _ => "-".into(),
    }
}

impl App {
    /// this program's own window onto another PC's desk
    pub(super) fn control_open(&mut self) {
        let r = crate::util::my_exe().map_err(|e| e.to_string()).and_then(|e| std::process::Command::new(e).arg("--control").spawn().map_err(|e| e.to_string()));
        if let Err(e) = r {
            self.nodes_act(move |_| Err(format!("The window did not open: {}", e)));
        }
    }
    pub(super) fn nodes_open(&mut self) {
        self.pj.nodes.open = true;
        (self.set.page, self.set.model, self.set.list) = (None, None, false);
        self.pj.upd.open = false;
        self.pj.res.open = false;
        self.desk.inbox = false;
        self.be.addrs_anew();
        self.nodes_load();
    }
    /// read the page's data and the model lists (what the paired PCs advertise is part of them)
    pub(super) fn nodes_load(&mut self) {
        if self.pj.nodes.loading {
            self.pj.nodes.again = true;
            return;
        }
        self.pj.nodes.loading = true;
        self.op(Op::Proj(POp::Nodes(NOp::View)), |be| {
            be.emit(json!({"t": "catalogue", "list": be.catalogue()}));
            Ok(be.nodes_view())
        });
    }
    pub(super) fn nodes_act(&mut self, f: impl FnOnce(&crate::core::Backend) -> Result<Value, String> + Send + 'static) {
        self.pj.nodes.busy = true;
        self.pj.nodes.msg = None;
        self.op(Op::Proj(POp::Nodes(NOp::Act)), f);
    }
    pub(super) fn on_nodes_op(&mut self, x: NOp, r: Result<Value, String>) {
        match x {
            NOp::View => {
                self.pj.nodes.loading = false;
                if let Ok(v) = r {
                    self.nodes_set_view(v);
                }
                if std::mem::take(&mut self.pj.nodes.again) {
                    self.nodes_load();
                }
            }
            NOp::Act => {
                self.pj.nodes.busy = false;
                let sent = self.pj.nodes.sent.take();
                match r {
                    Ok(v) => {
                        // (unless something else was written there since)
                        let n = &mut self.pj.nodes;
                        match sent {
                            Some((k, t)) if k == RELAY && n.relay_line == t => n.relay_line.clear(),
                            Some((k, t)) if n.names.get(&k) == Some(&t) => _ = n.names.remove(&k),
                            _ => {}
                        }
                        if v["me"].is_object() {
                            self.nodes_set_view(v);
                        } else if v["fp"].is_string() {
                            // a new pairing: say which key to compare
                            self.pj.nodes.msg = Some((format!("Paired with {}. Its key fingerprint is {}: it must match the one shown on that PC.", str_of(&v, "name"), str_of(&v, "fp")), true));
                            self.pj.nodes.pair_code.clear();
                        }
                        // what the action returned may already be old; the model lists change with the paired PCs too
                        self.nodes_load();
                    }
                    Err(e) => self.pj.nodes.msg = Some((e, false)),
                }
            }
        }
    }
    fn nodes_set_view(&mut self, v: Value) {
        let n = &mut self.pj.nodes;
        if n.bind.is_empty() {
            n.bind = v["listen"]["bind"].as_str().filter(|s| !s.is_empty()).map_or_else(|| first_addr(&v["addrs"]), String::from);
        }
        if n.port.is_empty() {
            n.port = v["listen"]["port"].as_u64().unwrap_or(crate::nodes::DEFAULT_PORT as u64).to_string();
        }
        // a name field nobody is editing follows a rename made elsewhere
        if let Some(old) = &n.view {
            let mut was = vec![("me", str_of(&old["me"], "name"))];
            was.extend(["peers", "phones"].iter().flat_map(|k| old[*k].as_array().into_iter().flatten()).map(|p| (str_of(p, "id"), p["nick"].as_str().filter(|n| !n.is_empty()).unwrap_or(str_of(p, "name")))));
            for (id, name) in was {
                if n.names.get(id).is_some_and(|t| t == name) {
                    n.names.remove(id);
                }
            }
        }
        n.view = Some(v);
    }
    pub(super) fn on_nodes_event(&mut self, ev: &Value) {
        if str_of(ev, "t") == "nodes" {
            self.nodes_load();
        }
    }

    /// every PC and phone with the name it is shown under
    fn nodes_names(&mut self, ui: &mut egui::Ui, v: &Value, busy: bool) {
        section(ui, "Names", crate::os::says("With more than one PC, every local model is shown with the PC it runs on: \"Tower \u{b7} Glimmer\" plans, \"Laptop \u{b7} Qwen\" writes code. A PC starts with its Windows name. A name you give another device here is yours: it shows on this desk and on every device that controls it. Leave it empty to go back to the device's own name. Runs that already finished keep the name they had.", "With more than one PC, every local model is shown with the PC it runs on: \"Tower \u{b7} Glimmer\" plans, \"Laptop \u{b7} Qwen\" writes code. A PC starts with its own name. A name you give another device here is yours: it shows on this desk and on every device that controls it. Leave it empty to go back to the device's own name. Runs that already finished keep the name they had."));
        let mut rows = vec![("me".to_string(), "This PC", str_of(&v["me"], "name").to_string(), String::new())];
        for (key, word) in [("peers", "Paired PC"), ("phones", "Phone")] {
            for p in v[key].as_array().into_iter().flatten() {
                let word = if p["form"] == json!("pc") { "Controls this desk" } else { word };
                rows.push((str_of(p, "id").to_string(), word, p["nick"].as_str().filter(|n| !n.is_empty()).unwrap_or(str_of(p, "name")).to_string(), str_of(p, "own").to_string()));
            }
        }
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (id, word, name, own) in rows {
                ui.horizontal_wrapped(|ui| {
                    field(ui, word);
                    let t = self.pj.nodes.names.entry(id.clone()).or_insert_with(|| name.clone());
                    let te = ui.add(fit_field(ui, t, "The computer upstairs", &own).char_limit(40));
                    probe(&format!("pcname:{}", id), &te);
                    let changed = t.trim() != name;
                    let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if changed {
                        let b = button(ui, !busy, "Save");
                        probe(&format!("pcnamesave:{}", id), &b);
                        if !busy && (b.clicked() || enter) {
                            let n = self.pj.nodes.names.get(&id).cloned().unwrap_or_default();
                            self.pj.nodes.sent = Some((id.clone(), n.clone()));
                            let id2 = id.clone();
                            self.nodes_act(move |be| if id2 == "me" { be.node_set_name(&n) } else { be.peer_rename(&id2, &n) });
                        }
                    } else if !own.is_empty() && own != name {
                        muted(ui, format!("calls itself {}", own), 11.5);
                    }
                });
            }
        });
        ui.add_space(GAP);
    }

    // ---------------------------------------------------------------- Settings, Phone and PCs
    pub(super) fn nodes_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(GAP);
        intro(ui, "Pair your other PCs so their models can take roles here, and your phone to follow along.", "Your other PCs running Vabrik can take roles for your projects: their local models can be chosen for every role, with that PC's name before them. Pairing is yours only: a code shown on one PC is typed on the other, and from then on they talk only to each other, encrypted, each checking the other's key. Private folders never leave this PC.");
        let Some(v) = self.pj.nodes.view.clone() else {
            muted(ui, "Loading...", 12.0);
            return;
        };
        if let Some((m, ok)) = self.pj.nodes.msg.clone() {
            let r = ui.scope(|ui| notice(ui, if ok { "info" } else { "error" }, None, &m, &[])).response;
            probe("nodesmsg", &r);
            ui.add_space(GAP);
        }
        let busy = self.pj.nodes.busy;
        self.nodes_listen(ui, &v, busy);
        ui.add_space(GAP);
        self.nodes_pair(ui, &v, busy);
        ui.add_space(WIDE);
        self.nodes_phones(ui, &v, busy);
        ui.add_space(GAP);
        self.nodes_peers(ui, &v, busy);
        // (a relay of one's own and work that is refused are choices: they stand in sight)
        let relay = self.set_up("nodes:relay", v["relay"]["set"] == json!(true));
        let accept = self.set_up("nodes:accept", v["accept"] != json!(true));
        if relay {
            ui.add_space(GAP);
            self.nodes_relay(ui, &v, busy);
        }
        self.notices_section(ui);
        ui.add_space(GAP);
        self.runs_section(ui);
        if accept {
            self.nodes_accept(ui, &v);
        }
        if self.more(ui, "devices", if relay { "names, address, taking work, log" } else { "names, address, your relay, taking work, log" }) {
            self.nodes_names(ui, &v, busy);
            self.nodes_address(ui, &v);
            ui.add_space(GAP);
            if !relay {
                self.nodes_relay(ui, &v, busy);
                ui.add_space(GAP);
            }
            if !accept {
                self.nodes_accept(ui, &v);
            }
            self.nodes_log(ui, &v);
        }
    }
    /// listening: off unless the owner turns it on, on one address of this PC
    fn nodes_listen(&mut self, ui: &mut egui::Ui, v: &Value, busy: bool) {
        // (left on, but it cannot now: the switch stays what the owner made it, and the line below says why nothing gets in)
        let (listens, on) = (v["listen"]["on"] == json!(true), v["listen"]["on"] == json!(true) || v["listen"]["want"] == json!(true));
        let under = if listens {
            format!("On: Vabrik listens on {}. Only what you paired gets in; everything else is refused.", str_of(&v["listen"], "addr"))
        } else {
            "On: your phone and your other PCs reach this PC in your own network. Only what you paired gets in.\nOff: nothing gets in from your network.".to_string()
        };
        let at = ui.cursor().min;
        let press = super::settingsui::lines(ui, |ui, l| l.switch(ui, if on { "nodesunlisten" } else { "nodeslisten" }, "Let my devices connect", &under, !busy, on));
        if press && on {
            // (switched on again it takes the address this PC has now)
            let a = first_addr(&v["addrs"]);
            if a != HERE && !v["addrs"].as_array().into_iter().flatten().any(|a| a == &v["listen"]["bind"]) {
                self.pj.nodes.bind = a;
            }
            self.nodes_act(|be| Ok(be.node_unlisten()));
        } else if press {
            let (bind, port) = (self.pj.nodes.bind.clone(), self.pj.nodes.port.trim().parse::<u16>().unwrap_or(0));
            self.nodes_act(move |be| be.node_listen(&bind, port));
        }
        if on && !listens {
            ui.horizontal(|ui| {
                icon(ui, ic::WARNING, 12.5, WARN());
                let t = format!("Vabrik should listen on {} and cannot. It tries again by itself. {}", str_of(&v["listen"], "bind"), str_of(&v["listen"], "why"));
                let r = ui.add(egui::Label::new(RichText::new(t).font(sans(12.5)).color(TEXT())).wrap());
                probe("nodeswait", &r);
            });
        }
        if listens {
            super::uitest::probe_at("nodesaddr", egui::Rect::from_min_max(at, egui::pos2(ui.max_rect().right(), ui.cursor().top())));
            // (Windows asks anew about a program with a new name; until then nothing gets through, and nothing says why)
            if self.now() - self.pj.nodes.stopped.0 > 4.0 || self.pj.nodes.stopped.0 == 0.0 {
                self.pj.nodes.stopped = (self.now(), crate::letin::stopped());
            }
            if self.pj.nodes.stopped.1 {
                ui.horizontal(|ui| {
                    icon(ui, ic::WARNING, 12.5, WARN());
                    let r = ui.label(RichText::new("Windows' firewall stops phones and other PCs from reaching Vabrik.").font(sans(12.5)).color(TEXT()));
                    probe("nodesfire", &r);
                    about(ui, "Windows asks about each program that listens, and blocks it until you press Allow. In its list, tick Vabrik for the kind of network this PC is in (Private or Public). Vabrik itself changes nothing there.");
                });
                let b = button(ui, true, "Open Windows' list");
                probe("nodesfirelist", &b);
                if b.clicked() {
                    if let Err(e) = crate::letin::open_list() {
                        self.pj.nodes.msg = Some((e, false));
                    }
                }
            }
        }
    }
    /// where it listens, and this PC's own mark
    fn nodes_address(&mut self, ui: &mut egui::Ui, v: &Value) {
        let on = v["listen"]["on"] == json!(true) || v["listen"]["want"] == json!(true);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            heading(ui, "Address of this PC");
            about(ui, crate::os::says("Not listening (the default). Listen only to pair, or when your other PCs should reach this one. Never all interfaces: pick your LAN address. Windows asks for a firewall rule the first time; allow it for private networks only.", "Not listening (the default). Listen only to pair, or when your other PCs should reach this one. Never all interfaces: pick your LAN address. If this PC has a firewall, it has to let this port through."));
        });
        ui.add_space(TIGHT);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                field(ui, "Listen on");
                let addrs: Vec<String> = v["addrs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                ui.add_enabled_ui(!on, |ui| {
                    combo("nodesbind").selected_text(self.pj.nodes.bind.clone()).width(140.0).show_ui(ui, |ui| {
                        for a in &addrs {
                            ui.selectable_value(&mut self.pj.nodes.bind, a.clone(), a);
                        }
                    });
                    ui.label(RichText::new("port").font(sans(12.5)).color(MUTED()));
                    let te = ui.add(fit_field(ui, &mut self.pj.nodes.port, "65535", ""));
                    probe("nodesport", &te);
                });
            });
            if on {
                muted(ui, "To change it, switch off \"Let my devices connect\" first.", 12.5);
            }
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                field(ui, "Fingerprint");
                let r = ui.label(RichText::new(str_of(&v["me"], "fp")).font(mono(12.5)).color(TEXT()));
                probe("nodesmyfp", &r);
            });
        });
    }
    fn nodes_accept(&mut self, ui: &mut egui::Ui, v: &Value) {
        let on = v["accept"] == json!(true);
        let hosted = v["hosted"].as_array().map(|a| a.len()).unwrap_or(0);
        let under = format!("On: your other PCs may let this PC's models do a part of their work.\nOff: only this PC gives its models work.{}", if hosted > 0 { format!("\nNow running {} for other PCs.", plural(hosted, "role")) } else { String::new() });
        if super::settingsui::lines(ui, |ui, l| l.switch(ui, "nodesaccept", "Take work from my other PCs", &under, true, on)) {
            self.nodes_act(move |be| Ok(be.node_accept_set(!on)));
        }
        ui.add_space(GAP);
    }
    fn nodes_relay(&mut self, ui: &mut egui::Ui, v: &Value, busy: bool) {
        // the owner's relay: how the phone and the other PCs reach this one from outside
        heading(ui, "Your relay");
        let rl = v["relay"].clone();
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if rl["set"] == json!(true) {
                let on = rl["on"] == json!(true);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(str_of(&rl, "addr")).font(display(15.5)).color(TEXT()));
                    let (t, c) = match str_of(&rl, "state") {
                        "up" => ("connected", OK()),
                        "connecting" => ("connecting", WARN()),
                        "down" => ("not reachable", BAD()),
                        _ => ("off", MUTED()),
                    };
                    let r = chip(ui, t, Some(c));
                    probe("relaystate", &r);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = danger(ui, !busy, "Remove");
                        probe("relayremove", &b);
                        if b.clicked() {
                            self.confirm = Some(Confirm::Sure { text: "Remove your relay?\n\nYour phone and your other PCs then reach this PC only in your own network. To use the relay again you need its setup line.".into(), yes: "Remove".into(), what: Sure::Relay });
                        }
                    });
                });
                ui.label(RichText::new(format!("key {}", str_of(&rl, "fp"))).font(mono(11.5)).color(MUTED()));
                if let Some(e) = rl["error"].as_str() {
                    muted(ui, e, 11.5);
                }
                let t = toggle(ui, on, "Reach this PC through the relay");
                probe("relayon", &t);
                if t.clicked() {
                    self.nodes_act(move |be| be.relay_on(!on));
                }
                muted(ui, "Your phone learns the relay by itself the next time it connects.", 12.0);
            } else {
                ui.horizontal(|ui| {
                    field(ui, "Setup line");
                    let te = ui.add(TextEdit::singleline(&mut self.pj.nodes.relay_line).password(true).desired_width(260.0).hint_text("odrelay1/..."));
                    probe("relayline", &te);
                    let b = primary(ui, !busy && !self.pj.nodes.relay_line.trim().is_empty(), "Connect");
                    probe("relayset", &b);
                    if b.clicked() {
                        let l = self.pj.nodes.relay_line.clone();
                        self.pj.nodes.sent = Some((RELAY.into(), l.clone()));
                        self.nodes_act(move |be| be.relay_set(&l));
                    }
                });
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    muted(ui, "Lets your phone and other PCs reach this one from anywhere.", 12.0);
                    about(ui, crate::os::says("A relay is a small server of your own. This PC and your phone both connect out to it, so nothing has to be opened on your router or in Windows. It passes on encrypted data it cannot read: it sees that your devices are connected, when, from which addresses and how much they send, but no message, name or file. At home the phone still goes straight to this PC. The installer on the server prints the setup line; it holds the relay's secret, so treat it like a password.", "A relay is a small server of your own. This PC and your phone both connect out to it, so nothing has to be opened on your router or in a firewall. It passes on encrypted data it cannot read: it sees that your devices are connected, when, from which addresses and how much they send, but no message, name or file. At home the phone still goes straight to this PC. The installer on the server prints the setup line; it holds the relay's secret, so treat it like a password."));
                });
            }
        });
        probe("relaycard", &r.response);
    }
    fn nodes_pair(&mut self, ui: &mut egui::Ui, v: &Value, busy: bool) {
        let rl = &v["relay"];
        // pairing
        section(ui, "Pair a phone or a PC", "A code works once. After pairing, compare the fingerprint shown here with the one on the other device.");
        ui.add_space(TIGHT);
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut first = false;
            ui.horizontal_wrapped(|ui| {
                if let Some(c) = v["code"].as_object() {
                    field(ui, "Code");
                    let r = ui.label(RichText::new(c.get("code").and_then(|x| x.as_str()).unwrap_or("")).font(din(24.0)).color(TEXT()));
                    probe("nodescode", &r);
                    let left = c.get("until").and_then(|x| x.as_u64()).unwrap_or(0).saturating_sub(crate::util::now_ms()) / 1000;
                    muted(ui, format!("for {} (one use, 3 tries; {}:{:02} left)", c.get("forText").and_then(|x| x.as_str()).unwrap_or(""), left / 60, left % 60), 11.5);
                    if button(ui, !busy, "Cancel").clicked() {
                        self.nodes_act(|be| Ok(be.node_code_cancel()));
                    }
                } else {
                    let on = v["listen"]["on"] == json!(true) || rl["state"] == json!("up");
                    // the owner says what the other device may be: it cannot pick that itself
                    field(ui, "Show a code for");
                    for (kind, t, p) in [(CodeFor::Control, "A phone or controlling PC", "nodesshowcode:control"), (CodeFor::Node, "A PC that shares models", "nodesshowcode:node")] {
                        let b = button(ui, !busy && on, t);
                        probe(p, &b);
                        if b.clicked() {
                            self.nodes_act(move |be| Ok(be.node_code_new(kind)));
                        }
                    }
                    first = !on;
                }
            });
            if first {
                muted(ui, if v["listen"]["want"] == json!(true) { "This works as soon as Vabrik listens again." } else { "Switch on \"Let my devices connect\" first." }, 12.5);
            }
            ui.add_space(TIGHT);
            ui.horizontal_wrapped(|ui| {
                field(ui, "Pair with");
                let te = ui.add(fit_field(ui, &mut self.pj.nodes.pair_addr, "192.168.1.200:65535", if rl["on"] == json!(true) { "empty = relay" } else { "address:port" }));
                probe("nodespairaddr", &te);
                let te = ui.add(fit_field(ui, &mut self.pj.nodes.pair_code, "WWWW-WWWW", "ABCD-EF23"));
                probe("nodespaircode", &te);
                let ok = (rl["on"] == json!(true) || !self.pj.nodes.pair_addr.trim().is_empty()) && !self.pj.nodes.pair_code.trim().is_empty();
                let b = primary(ui, !busy && ok, "Pair");
                probe("nodespair", &b);
                if b.clicked() {
                    let (a, c) = (self.pj.nodes.pair_addr.clone(), self.pj.nodes.pair_code.clone());
                    self.nodes_act(move |be| be.node_pair(&a, &c));
                }
            });
            muted(ui, "\"Pair with\" is for a PC that shows you a code: type its address and the code.", 12.5);
        });
    }
    fn nodes_peers(&mut self, ui: &mut egui::Ui, v: &Value, busy: bool) {
        // paired PCs
        ui.horizontal(|ui| {
            heading(ui, "Paired PCs");
            let b = button(ui, !busy, "Check now");
            probe("nodesrefresh", &b);
            if b.clicked() {
                self.nodes_act(|be| {
                    be.addrs_anew();
                    Ok(be.nodes_refresh())
                });
            }
        });
        let peers = v["peers"].as_array().cloned().unwrap_or_default();
        if peers.is_empty() {
            muted(ui, "None yet.", 12.0);
        }
        for (i, p) in peers.iter().enumerate() {
            let id = str_of(p, "id").to_string();
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(str_of(p, "name")).font(display(15.5)).color(TEXT()));
                    let online = p["online"] == json!(true);
                    chip(ui, if online { "online" } else { "offline" }, Some(if online { OK() } else { MUTED() }));
                    let info = &p["info"];
                    if online {
                        let l = &info["load"];
                        let t = if l["busy"] == json!(true) { format!("busy ({} running)", l["runs"].as_u64().unwrap_or(0)) } else { "idle".into() };
                        chip(ui, &t, Some(if l["busy"] == json!(true) { WARN() } else { OK() }));
                        if info["boundary"]["acceptsWork"] == json!(false) {
                            chip(ui, "takes no work now", Some(WARN()));
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = danger(ui, !busy, "Remove");
                        probe(&format!("nodesremove:{}", i), &b);
                        if b.clicked() {
                            self.confirm = Some(Confirm::Sure { text: format!("Remove {}?\n\nIts models can then take no roles here. To use it again, pair it with a new code.", str_of(p, "name")), yes: "Remove".into(), what: Sure::Pc(id.clone()) });
                        }
                    });
                });
                ui.label(RichText::new(format!("{}, key {}", str_of(p, "addr"), str_of(p, "fp"))).font(mono(11.5)).color(MUTED()));
                if let Some(e) = p["error"].as_str().filter(|_| p["online"] != json!(true)) {
                    muted(ui, e, 11.5);
                }
                let info = &p["info"];
                if info.is_object() {
                    for k in info["cards"].as_array().cloned().unwrap_or_default() {
                        ui.horizontal(|ui| {
                            badge_pc(ui);
                            ui.label(RichText::new(str_of(&k, "label")).font(sans(12.5)).color(TEXT()));
                            let tps = k["tps"].as_f64().map(|t| format!("{:.0} tok/s", t)).unwrap_or_else(|| "tok/s not measured".into());
                            muted(ui, format!("{}, ctx {}, {}", gb(&k["sizeBytes"]), k["ctx"].as_u64().map(|c| c.to_string()).unwrap_or("-".into()), tps), 11.5);
                            if info["load"]["loaded"] == k["id"] {
                                chip(ui, "loaded", Some(OK()));
                            }
                        });
                    }
                    let cloud: Vec<String> = info["cloud"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
                    muted(ui, format!("Cloud CLIs signed in there: {}, {}", if cloud.is_empty() { "none".into() } else { cloud.join(", ") }, str_of(&info["boundary"], "runsOn")), 11.5);
                }
            });
            probe(&format!("nodespeer:{}", i), &r.response);
            ui.add_space(TIGHT);
        }
    }
    fn nodes_phones(&mut self, ui: &mut egui::Ui, v: &Value, busy: bool) {
        // phones (phone.rs): controllers, not nodes
        ui.add_space(TIGHT);
        section(ui, "Phones and PCs that control this one", "Any number of phones and PCs can control this desk at once: they all see the same projects, chats and cards, live, because this PC holds the only copy. A phone uses the Vabrik phone app; another PC opens \"Control another PC\" in its own Vabrik. Pair each with a code: under Pair, show one for \"A phone or controlling PC\", and type it there with this PC's address, or with your relay's. Such a device can read your projects and transcripts, see the board, timeline and what needs you, answer cards and questions, chat, send files of its own along, start or stop work, and change settings and permissions. It cannot read this PC's files, keys or sign-ins, change where a project's text may go, or pair devices. Everything it does is logged here with its key. Private-folder projects stay hidden from it unless you turn on \"Show on my other devices\" for them.");
        let b = button(ui, true, "Control another PC from this one");
        probe("control:open", &b);
        if b.clicked() {
            self.control_open();
        }
        muted(ui, "Opens in its own window. The other PC has to be on; this one needs no models for it.", 12.0);
        ui.add_space(TIGHT);
        let phones = v["phones"].as_array().cloned().unwrap_or_default();
        if phones.is_empty() {
            muted(ui, "None yet.", 12.0);
        }
        for (i, p) in phones.iter().enumerate() {
            let id = str_of(p, "id").to_string();
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(str_of(p, "name")).font(display(15.5)).color(TEXT()));
                    chip(ui, if p["form"] == json!("pc") { "PC" } else { "phone" }, Some(LOGO2()));
                    let on = p["connected"].as_u64().unwrap_or(0) > 0;
                    chip(ui, if on { "connected" } else { "not connected" }, Some(if on { OK() } else { MUTED() }));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = danger(ui, !busy, "Remove");
                        probe(&format!("phoneremove:{}", i), &b);
                        if b.clicked() {
                            self.confirm = Some(Confirm::Sure { text: format!("Remove {}?\n\nIt can then no longer reach this PC. To use it again, pair it with a new code.", str_of(p, "name")), yes: "Remove".into(), what: Sure::Phone(id.clone()) });
                        }
                    });
                });
                let seen = p["seen"].as_u64().map(|t| format!(", last seen {}", ago(t))).unwrap_or_default();
                ui.label(RichText::new(format!("key {}{}", str_of(p, "fp"), seen)).font(mono(11.5)).color(MUTED()));
                if let Some((t, c)) = app_words(p) {
                    ui.label(RichText::new(t).font(sans(12.0)).color(c));
                }
            });
            probe(&format!("phone:{}", i), &r.response);
            ui.add_space(TIGHT);
        }
    }
    fn nodes_log(&mut self, ui: &mut egui::Ui, v: &Value) {
        // log
        ui.add_space(TIGHT);
        heading(ui, "Log");
        let log = v["log"].as_array().cloned().unwrap_or_default();
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            if log.is_empty() {
                muted(ui, "Nothing yet.", 11.5);
            }
            for e in log.iter().take(14) {
                let col = if e["kind"] == json!("refused") { BAD() } else { MUTED() };
                ui.label(RichText::new(format!("{}  {}", ago(e["at"].as_u64().unwrap_or(0)), str_of(e, "text"))).font(sans(11.5)).color(col));
            }
        });
        probe("nodeslog", &r.response);
    }

    /// a role that runs on another PC: whether that PC answers, and what to use when it does not. `at`: its place among the roles
    pub(super) fn role_away(&mut self, ui: &mut egui::Ui, l: &mut super::settingsui::Lines, p: &Value, at: usize, r: &Value) {
        if r["model"]["provider"] != json!("node") {
            return;
        }
        // (its number among those that run elsewhere)
        let i = p["roster"].as_array().into_iter().flatten().take(at).filter(|r| r["model"]["provider"] == json!("node")).count();
        let pid = str_of(p, "id").to_string();
        let name = str_of(r, "name").to_string();
        let cat = self.pj.catalogue.clone();
        let mk = |m: &Value| format!("{}/{}", str_of(m, "provider"), str_of(m, "id"));
        let online = cat.iter().any(|c| mk(c) == mk(&r["model"]) && c["enabled"] == json!(true));
        // the owner's standing choice for when that PC is unavailable (suggestions only otherwise)
        let rule = p["substitutes"].as_array().and_then(|a| a.iter().find(|x| str_of(x, "role").eq_ignore_ascii_case(&name)).cloned());
        let cur = rule.as_ref().map(|x| mk(&x["use"])).unwrap_or_default();
        const ASK: &str = "Suggest only, I decide";
        let shown = if cur.is_empty() { ASK.to_string() } else { cat.iter().find(|c| mk(c) == cur).map(|c| str_of(c, "label").to_string()).unwrap_or(cur.clone()) };
        let mut pick: Option<Option<Value>> = None;
        let keep = 240.0_f32.min(ui.available_width() * 0.55);
        let under = if online { "Its other PC answers. Which model takes over when it does not?" } else { "Its other PC does not answer. Which model takes over meanwhile?" };
        let cr = l
            .line(ui, "", "When that PC is away", under, keep, false, |ui| {
                let w = ui.available_width();
                combo(("subst", &pid, i)).selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
                    if ui.selectable_label(cur.is_empty(), ASK).clicked() {
                        pick = Some(None);
                    }
                    for c in &crate::models::in_order(cat.iter().filter(|c| c["enabled"] == json!(true) && c["provider"] != json!("node")).cloned().collect()) {
                        if ui.selectable_label(cur == mk(c), str_of(c, "label")).clicked() {
                            pick = Some(Some(json!({"provider": c["provider"], "id": c["id"]})));
                        }
                    }
                })
            })
            .1;
        probe(&format!("subst:{}", i), &cr.response);
        // the latest run that could not reach that PC: its ranked suggestions, one click to use one
        let last = p["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!(name) && s["substitutes"].as_array().is_some_and(|x| !x.is_empty())).cloned());
        if let Some(s) = last {
            let rr = ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = TIGHT;
                muted(ui, format!("Suggested when it was away, {}. Vabrik never changes to one by itself, and never for a task that a model declined.", ago(s["ended"].as_u64().or(s["created"].as_u64()).unwrap_or(0))), 13.0);
                for (j, x) in s["substitutes"].as_array().into_iter().flatten().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        let basis = if x["basis"] == json!("measured") { format!("{} of {} were right", x["pass"], x["n"]) } else { match str_of(x, "basis") { "prior" => "not measured yet".into(), "owner-note" => "from your note".into(), b => b.replace('-', " ") } };
                        ui.label(RichText::new(format!("{}. {}", j + 1, str_of(x, "label"))).font(sans(13.0)).color(TEXT()));
                        muted(ui, basis, 12.5);
                        let b = button(ui, true, "Use it then");
                        probe(&format!("substuse:{}:{}", i, j), &b);
                        if b.clicked() {
                            let (pv, id) = str_of(x, "key").split_once('/').unwrap_or_default();
                            pick = Some(Some(json!({"provider": pv, "id": id})));
                        }
                    });
                }
                ui.add_space(PAD);
            });
            probe(&format!("substlist:{}", i), &rr.response);
        }
        if let Some(sel) = pick {
            let p2 = pid.clone();
            self.pj.busy.insert(pid.clone());
            self.op(Op::Proj(POp::Saved { pid, roles: None }), move |be| be.project_substitute_set(&p2, &name, sel.as_ref(), "owner"));
        }
    }
}

/// where only this PC itself gets in
const HERE: &str = "127.0.0.1";
/// the address to begin with: one of the network at home or at work, so that another device finds this PC. Never by itself one that the
/// whole internet reaches
fn first_addr(all: &Value) -> String {
    let l: Vec<&str> = all.as_array().into_iter().flatten().filter_map(Value::as_str).filter(|a| crate::boxpc::at_home(a) && !a.starts_with("169.254.")).collect();
    l.iter().find(|a| a.split('.').take(2).eq(["192", "168"])).or(l.first()).map_or(HERE, |a| a).to_string()
}
#[cfg(test)]
#[test]
fn the_first_address_is_one_that_others_reach() {
    let f = |l: &[&str]| first_addr(&json!(l));
    assert_eq!(f(&["127.0.0.1", "172.20.0.1", "192.168.1.20"]), "192.168.1.20");
    assert_eq!(f(&["127.0.0.1", "169.254.3.4", "10.0.0.5"]), "10.0.0.5");
    assert_eq!((f(&[HERE, "203.0.113.9"]), f(&[])), (HERE.into(), HERE.into()));
}

/// a label of a fixed width, so the fields of a card line up
fn field(ui: &mut egui::Ui, t: &str) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(104.0, 20.0), egui::Sense::hover());
    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, t, sans(12.5), MUTED());
}
fn badge_pc(ui: &mut egui::Ui) {
    super::projui::badge(ui, "node");
}

/// does a phone's app fit this Vabrik? What stands under the phone's name, and in which colour (a PC that controls this one has its own)
fn app_words(p: &Value) -> Option<(String, Color32)> {
    use vabrik_phone::{Fit, VERSION, fit};
    if p["form"] == json!("pc") {
        return None;
    }
    let has = str_of(p, "app");
    match fit(has, VERSION) {
        // (every app from 0.11.0 on says its version when it connects)
        _ if has.is_empty() => (p["connected"].as_u64().unwrap_or(0) > 0).then(|| (format!("Its app is an older one. The one for this Vabrik is {}", VERSION), WARN())),
        Fit::Same => Some((format!("App {}", has), MUTED())),
        Fit::Old => Some((format!("App {}. The one for this Vabrik is {}: the phone offers it on its first page", has, VERSION), WARN())),
        Fit::New => Some((format!("App {}, newer than this Vabrik. Update Vabrik here", has), WARN())),
    }
}
