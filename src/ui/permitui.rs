// A project's Permissions, one page: what waits for a yes, how much its chats may do alone, where its text may go, what needs no card any
// more, and what its models may use (freedom.rs, nodes.rs, egress.rs, rules.rs, policies.rs)
use super::pickui::{free_row, FREE, ITSELF, SURE};
use super::projui::{badge, POp, Tab};
use super::settingsui::{lines, Lines};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::freedom::Freedom;
use crate::projects::{provider_name, CLOUD_PROVIDERS};
use crate::util::{ago, str_of};
use eframe::egui::{self, RichText, Ui};
use serde_json::{json, Value};

/// what the page remembers while it is looked at
#[derive(Default)]
pub struct Permit {
    pid: String,
    /// Auto+ was pressed once
    sure: super::pickui::Twice,
    /// the rule whose bin was pressed once
    gone: Option<String>,
    /// what this project has of its own: settled when the page opens, so that no line jumps away under the pointer
    up: Option<Vec<&'static str>>,
    /// when it was drawn last
    at: f64,
}
/// how wide a choice of these is (theme.rs, seg)
pub(super) fn seg_width(ui: &Ui, names: &[&str]) -> f32 {
    names.iter().map(|n| ui.painter().layout_no_wrap(n.to_string(), din(12.5), TEXT()).size().x + 2.0 * PAD).sum::<f32>() + GAP
}
fn mode_name(word: &str) -> &'static str {
    let f = Freedom::from_word(word).unwrap_or_default();
    FREE.iter().chain([&ITSELF]).find(|x| x.0 == f).map_or("", |x| x.1)
}

impl App {
    pub(super) fn permissions_tab(&mut self, ui: &mut Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let now = self.now();
        if self.pj.permit.pid != pid || now - self.pj.permit.at > 1.0 {
            self.pj.permit = Permit { pid: pid.clone(), ..Default::default() };
        }
        self.pj.permit.at = now;
        if !self.pj.policies.contains_key(&pid) {
            self.load_policies(&pid);
        }
        let v = match self.pj.policies.get(&pid).cloned() {
            Some(Some(Ok(v))) => v,
            Some(Some(Err(e))) => {
                notice(ui, "error", None, &e, &[]);
                Value::Null
            }
            _ => Value::Null,
        };
        intro(ui, "What the models of this project may do without asking you.", "Only for this project. Where you choose nothing here, it follows Settings, Permissions. A change counts from a model's next turn.");
        ui.add_space(TIGHT);
        if v["locked"] == json!(true) {
            let r = ui.scope(|ui| notice(ui, "info", Some("Locked: private folder."), "This folder is private, so nothing of it leaves this PC: no company's models and no web for them. That cannot be changed here.", &[])).response;
            probe("policies:locked", &r);
            ui.add_space(GAP);
        }
        self.permit_asked(ui, &pid, p);
        self.permit_alone(ui, &pid, &v);
        self.permit_where(ui, &pid, p);
        self.permit_rules(ui, &pid, p);
        self.permit_rest(ui, &pid, p, &v);
    }

    /// rules that the architect would like: they wait for the owner, so they come first
    fn permit_asked(&mut self, ui: &mut Ui, pid: &str, p: &Value) {
        let busy = self.pj.busy.contains(pid);
        let props: Vec<Value> = p["ruleProposals"].as_array().into_iter().flatten().filter(|x| x["status"] == json!("open")).cloned().collect();
        for x in &props {
            let id = str_of(x, "id").to_string();
            let r = card_edge(WAIT()).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Never ask about this again?").font(bold(14.5)).color(TEXT()));
                    muted(ui, format!("the {} asks for it, {}", str_of(x, "by"), ago(x["at"].as_u64().unwrap_or(0))), 12.5);
                });
                ui.add(egui::Label::new(RichText::new(str_of(x, "label")).font(sans(14.0)).color(TEXT())).wrap());
                ui.add(egui::Label::new(RichText::new(format!("Why: {}", str_of(x, "reason"))).font(sans(13.0)).color(MUTED())).wrap());
                ui.add_space(TIGHT);
                ui.horizontal(|ui| {
                    for (yes, key, what) in [(true, "accept", "rule-accept"), (false, "reject", "rule-reject")] {
                        let b = if yes { primary(ui, !busy, "Accept") } else { danger(ui, !busy, "Reject") };
                        probe(&format!("ruleprop:{}:{}", key, id), &b);
                        if b.clicked() {
                            let (p2, i2) = (pid.to_string(), id.clone());
                            self.pop(pid, what, move |be| be.rule_proposal_decide(&p2, &i2, yes));
                        }
                    }
                });
            });
            probe(&format!("ruleprop:{}", id), &r.response);
            ui.add_space(GAP);
        }
    }

    /// the mode that this project's chats begin with (freedom.rs, project_begins)
    fn permit_alone(&mut self, ui: &mut Ui, pid: &str, v: &Value) {
        section(ui, "How much may the team do alone?", "Holds for every chat of this project that has no mode of its own, and for the roles those chats send out. A chat that is freer than what you choose here takes this one; a stricter one keeps its own.");
        ui.add_space(TIGHT);
        let b = &v["begins"];
        let own = b["own"].as_str().and_then(Freedom::from_word);
        let all = Freedom::from_word(str_of(b, "all")).unwrap_or_default();
        let plain = b["plain"] == json!(true);
        let mut set = None;
        card().inner_margin(pad(TIGHT, TIGHT)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = HAIR;
            let word = if plain && all != Freedom::Plus { Freedom::Alone } else { all }.word();
            let under = format!("Now {}. You change that under Settings, Permissions.", mode_name(word));
            // (where every chat has Auto+ and this project has less, this is a way to Auto+ too: pressed twice as well)
            let up = all == Freedom::Plus && own.is_some_and(|o| o != Freedom::Plus);
            let (name, under) = if up && self.pj.permit.sure.armed(ui, "all") { SURE } else { ("The same as every chat", under.as_str()) };
            let r = free_row(ui, name, under, b.is_object() && own.is_none());
            probe("begins:all", &r);
            if r.clicked() && own.is_some() && (!up || self.pj.permit.sure.press(ui, "all")) {
                set = Some(None);
            }
            // (with "I don't write code" one mode takes the place of the first three: then only Auto+ is another choice)
            for (f, name, under) in FREE.into_iter().filter(|x| !plain || x.0 == Freedom::Plus) {
                let no = match f {
                    Freedom::Auto => str_of(b, "noAuto"),
                    Freedom::Plus => str_of(b, "noPlus"),
                    _ => "",
                };
                let first = f == Freedom::Plus && own != Some(f);
                let (name, under) = if !no.is_empty() { (name, no) } else if first && self.pj.permit.sure.armed(ui, "auto+") { SURE } else { (name, under) };
                let r = ui.add_enabled_ui(no.is_empty() && b.is_object(), |ui| free_row(ui, name, under, own == Some(f))).inner;
                probe(&format!("begins:{}", f.word()), &r);
                if r.clicked() && no.is_empty() && own != Some(f) && (!first || self.pj.permit.sure.press(ui, "auto+")) {
                    set = Some(Some(f));
                }
            }
        });
        if let Some(f) = set {
            self.pj.permit.sure.off();
            let p2 = pid.to_string();
            self.op(Op::Proj(POp::Policies { pid: pid.to_string() }), move |be| be.project_begins(&p2, f).map(|_| be.policies_view(Some(&p2))));
            // (what the box of its chats shows is read again with the next look at them)
            let mine: Vec<String> = self.sessions.iter().filter(|r| r["project"] == json!(pid)).map(|r| str_of(r, "id").to_string()).collect();
            self.pick.views.retain(|k, _| !mine.contains(k));
        }
        ui.add_space(TIGHT);
        ui.horizontal(|ui| {
            let b = button(ui, true, "What each role may do").on_hover_text("Read, write or run commands: set for each role under Team");
            probe("permits:roles", &b);
            if b.clicked() {
                self.open_tab(pid, Tab::Team);
            }
        });
        ui.add_space(WIDE);
    }

    /// which PCs and companies may see the project, and the button that stops a company at once
    fn permit_where(&mut self, ui: &mut Ui, pid: &str, p: &Value) {
        let b = &p["boundary"];
        let forced = p["forcedLocal"] == json!(true);
        let busy = self.pj.busy.contains(pid);
        let cloud = b["mode"] == json!("cloud-ok");
        let cur = match (b["reach"] == json!("my-pcs"), cloud) {
            (false, false) => "this",
            (true, false) => "pcs",
            (true, true) => "pcs+cloud",
            (false, true) => "this+cloud",
        };
        section(ui, "Where may its text go?", "A model on this PC keeps everything here. A model on another PC of yours, or of a company, gets the text its task needs. All that went to a company is listed under Records, Sent to the cloud.");
        ui.add_space(TIGHT);
        if forced {
            let r = ui.scope(|ui| notice(ui, "warn", Some("This PC only (locked)"), str_of(p, "reachLock"), &[])).response;
            probe("reachlock", &r);
            ui.add_space(GAP);
        }
        let mut next: Option<Value> = None;
        let mut stop: Option<(&'static str, bool)> = None;
        let mut show = None;
        const REACH: [(&str, &str, &str); 4] = [
            ("this", "This PC", "No other PC and no company gets anything."),
            ("pcs", "My PCs", "Also the PCs you paired, with their own models. No company gets anything."),
            ("this+cloud", "Companies", "This PC, and the companies that are switched on below. None of your other PCs."),
            ("pcs+cloud", "My PCs and companies", "This PC, the PCs you paired, and the companies that are switched on below."),
        ];
        lines(ui, |ui, l: &mut Lines| {
            let under = REACH.iter().find(|x| x.0 == cur).map_or("", |x| x.2);
            let keep = seg_width(ui, &REACH.map(|x| x.1));
            l.line(ui, "", "Models may run on", under, keep, false, |ui| {
                ui.add_enabled_ui(!forced && !busy, |ui| {
                    seg(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (k, name, tip) in REACH {
                                let r = seg_btn(ui, cur == k, name, None).on_hover_text(tip);
                                probe(&format!("reach:{}", k), &r);
                                if r.clicked() && cur != k {
                                    let provs = if cloud { b["providers"].clone() } else { json!(CLOUD_PROVIDERS) };
                                    next = Some(match k {
                                        "this" => json!({"mode": "local-only", "providers": []}),
                                        "pcs" => json!({"mode": "local-only", "providers": [], "reach": "my-pcs"}),
                                        "this+cloud" => json!({"mode": "cloud-ok", "providers": provs}),
                                        _ => json!({"mode": "cloud-ok", "providers": provs, "reach": "my-pcs"}),
                                    });
                                }
                            }
                        });
                    });
                });
            });
            // which companies' models: a project from before a company was added gets it here, by the owner
            if cloud && !forced {
                let have: Vec<String> = b["providers"].as_array().map(|a| a.iter().map(crate::util::js_string).collect()).unwrap_or_default();
                for prov in CLOUD_PROVIDERS {
                    let on = have.iter().any(|h| h == prov);
                    let cut = p["egressOff"][prov] == json!(true);
                    let name = if prov == crate::service::PROVIDER { "Paid services" } else { provider_name(prov) };
                    let under = match (on, cut) {
                        (true, true) => "Stopped: nothing goes there until you press \"Send again\".",
                        (true, false) => "Its models can work here, and get what their task needs.",
                        _ => "Gets nothing of this project.",
                    };
                    let word = if cut { "Send again" } else { "Stop sending" };
                    let wide = if on { ui.painter().layout_no_wrap(word.into(), sans(13.5), TEXT()).size().x + 2.0 * ui.spacing().button_padding.x + WIDE } else { 0.0 };
                    l.line(ui, "", name, under, 36.0 + wide, false, |ui| {
                        let r = switch(ui, !(busy || on && have.len() == 1), on, name).on_disabled_hover_text("The last one: choose This PC or My PCs to send nothing to any company");
                        probe(&format!("reachprov:{}", prov), &r);
                        if r.clicked() {
                            let provs: Vec<&str> = CLOUD_PROVIDERS.iter().copied().filter(|x| if *x == prov { !on } else { have.iter().any(|h| h == x) }).collect();
                            let mut nb = b.clone();
                            nb["providers"] = json!(provs);
                            next = Some(nb);
                        }
                        if on {
                            let r = if cut { primary(ui, !busy, word) } else { button(ui, !busy, word) };
                            let r = r.on_hover_text(if cut { "New turns may start again" } else { "Stops this project's running turns there at once, and sends nothing more" });
                            probe(&format!("egress:switch:{}", prov), &r);
                            if r.clicked() {
                                stop = Some((prov, !cut));
                            }
                        }
                    });
                }
            }
            // the owner's phone (phone.rs): a private folder is hidden from it unless this is on
            let on = p["phoneShow"] == json!(true);
            let under = format!("On: your paired phones and PCs show this project, its cards and chats.\nOff: they do not know of it.{}", if forced { " A private folder begins with Off." } else { "" });
            if l.switch(ui, "phoneshow", "Show on my phone and other PCs", &under, !busy, on) {
                show = Some(!on);
            }
        });
        let saved = || Op::Proj(POp::Saved { pid: pid.to_string(), roles: None });
        let p2 = pid.to_string();
        if let Some(nb) = next {
            self.pj.busy.insert(pid.to_string());
            self.op(saved(), move |be| be.project_update(&p2, &json!({"boundary": nb})));
        } else if let Some((prov, off)) = stop {
            self.pj.busy.insert(pid.to_string());
            self.op(Op::Proj(POp::Ext(super::extui::XOp::Act { pid: pid.to_string() })), move |be| be.project_provider_switch(&p2, prov, off));
        } else if let Some(on) = show {
            self.pj.busy.insert(pid.to_string());
            self.op(saved(), move |be| be.project_phone_set(&p2, on));
        }
        ui.add_space(GAP);
    }

    /// the rules: a card that one of them covers is answered by it
    fn permit_rules(&mut self, ui: &mut Ui, pid: &str, p: &Value) {
        let busy = self.pj.busy.contains(pid);
        section(ui, "What needs no card any more", "A card that one of these covers is allowed without asking you, in the modes that would ask. They come from \"Always allow\" on a card, or from the architect when you accept. Git, the internet, deleting and other folders are never covered. A role's rights still hold: one that may not write gets no card for writing.");
        ui.add_space(TIGHT);
        let rules = p["rules"].as_array().cloned().unwrap_or_default();
        if rules.is_empty() {
            muted(ui, "Nothing: every card asks you.", 13.0);
        }
        let roles: Vec<String> = ["*", "architect", "dispatcher"].iter().map(|s| s.to_string()).chain(p["roster"].as_array().into_iter().flatten().map(|r| str_of(r, "name").to_string())).collect();
        let (mut role_to, mut off) = (None, None);
        if !rules.is_empty() {
            let r = ui.scope(|ui| {
                lines(ui, |ui, l| {
                    for r in &rules {
                        let id = str_of(r, "id").to_string();
                        // (the two that come with Vabrik, in everyday words)
                        let (name, under) = match id.as_str() {
                            "r-default-worktree" => ("Change files in a role's own copy".to_string(), "Nothing reaches your folder before Apply. Came with Vabrik.".to_string()),
                            "r-default-tests" => ("Run the project's test command".to_string(), "In a role's own copy. Came with Vabrik.".to_string()),
                            _ => {
                                let of = r["command"].as_str().map(|c| format!("Command: {}. ", c)).or_else(|| r["path"].as_str().map(|p| format!("File: {}. ", p))).unwrap_or_default();
                                (str_of(r, "label").to_string(), format!("{}Added by {}{}.", of, str_of(r, "by"), match r["at"].as_u64().unwrap_or(0) { 0 => String::new(), t => format!(", {}", ago(t)) }))
                            }
                        };
                        let sure = self.pj.permit.gone.as_deref() == Some(id.as_str());
                        let word = "Yes, remove it";
                        let wide = if sure { ui.painter().layout_no_wrap(word.into(), sans(13.5), TEXT()).size().x + 2.0 * ui.spacing().button_padding.x } else { WORDS };
                        l.line(ui, "", &name, &under, 120.0 + GAP + wide, false, |ui| {
                            if sure {
                                let b = danger(ui, !busy, word);
                                probe(&format!("rule:remove:{}:yes", id), &b);
                                if b.clicked() {
                                    off = Some((id.clone(), true));
                                }
                            } else {
                                let b = icon_button(ui, !busy, ic::DELETE, false, "Remove this rule");
                                probe(&format!("rule:remove:{}", id), &b);
                                if b.clicked() {
                                    off = Some((id.clone(), false));
                                }
                            }
                            let mut role = str_of(r, "role").to_string();
                            let was = role.clone();
                            combo(("rulerole", &id)).width(120.0).selected_text(if role == "*" { "any role".to_string() } else { role.clone() }).show_ui(ui, |ui| {
                                for x in &roles {
                                    ui.selectable_value(&mut role, x.clone(), if x == "*" { "any role" } else { x.as_str() });
                                }
                            });
                            if role != was {
                                role_to = Some((id.clone(), role));
                            }
                        });
                    }
                });
            });
            probe("rules:list", &r.response);
        }
        if crate::rules::default_rules().iter().any(|d| !rules.iter().any(|r| r["id"] == d["id"])) {
            ui.horizontal(|ui| {
                let b = button(ui, !busy, "Bring back those that came with Vabrik");
                probe("rules:restore", &b);
                if b.clicked() {
                    let p2 = pid.to_string();
                    self.pop(pid, "rule-restore", move |be| be.project_rules_restore(&p2));
                }
            });
            ui.add_space(GAP);
        }
        let p2 = pid.to_string();
        if let Some((id, role)) = role_to {
            self.pop(pid, "rule-role", move |be| be.project_rule_role(&p2, &id, &role));
        } else if let Some((id, yes)) = off {
            self.pj.permit.gone = (!yes).then(|| id.clone());
            if yes {
                self.pop(pid, "rule-remove", move |be| be.project_rule_remove(&p2, &id));
            }
        }
        ui.add_space(GAP);
    }

    /// the policies: what this project changed stands in sight, the rest behind the fold, with what was allowed and changed
    fn permit_rest(&mut self, ui: &mut Ui, pid: &str, p: &Value, v: &Value) {
        let list: Vec<&Value> = v["list"].as_array().into_iter().flatten().collect();
        if list.is_empty() {
            return;
        }
        let own = |k: &str| list.iter().any(|it| str_of(it, "key") == k && it["projectSet"] == json!(true));
        let up = self.pj.permit.up.get_or_insert_with(|| crate::policies::KEYS.iter().copied().filter(|k| own(k) && *k != "handOver").collect()).clone();
        // (how much the architect hands over is a matter of its team: teamui.rs)
        let rest: Vec<&str> = crate::policies::KEYS.iter().copied().filter(|k| !up.contains(k) && *k != "handOver").collect();
        let part = |app: &mut App, ui: &mut Ui, key: &str, l: &[&str]| {
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                app.policy_rows(ui, pid, v, l)
            });
            probe(key, &r.response);
        };
        if !up.is_empty() {
            section(ui, "Changed for this project", "Everything else follows Settings, Permissions.");
            ui.add_space(TIGHT);
            part(self, ui, "policies:own", &up);
            ui.add_space(GAP);
        }
        if !self.more(ui, "project", "the web, tools, git, declined tasks, what was allowed by itself") {
            return;
        }
        part(self, ui, "policies:list", &rest);
        ui.add_space(WIDE);
        section(ui, "Allowed by itself", "Every card that a rule answered, with its role, model, tool and time.");
        let log: Vec<&Value> = p["ruleLog"].as_array().into_iter().flatten().rev().take(60).collect();
        if log.is_empty() {
            muted(ui, "Nothing yet.", 13.0);
        }
        let r = ui.scope(|ui| {
            long_list(ui, "rulelog", log.len(), |ui, i| {
                let e = log[i];
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = GAP;
                    muted(ui, ago(e["at"].as_u64().unwrap_or(0)), 12.5);
                    ui.label(RichText::new(str_of(e, "role")).font(bold(13.0)).color(TEXT()));
                    badge(ui, str_of(&e["model"], "provider"));
                    muted(ui, str_of(e, "modelLabel"), 12.5);
                    ui.label(RichText::new(str_of(e, "tool")).font(mono(12.0)).color(ACCENT()));
                    ui.add(egui::Label::new(RichText::new(str_of(e, "what")).font(mono(12.0)).color(TEXT())).truncate()).on_hover_text(str_of(e, "rule"));
                });
            });
        });
        probe("rules:log", &r.response);
        ui.add_space(WIDE);
        section(ui, "Changes on this page", "Who changed what, and when.");
        let log = v["log"].as_array().cloned().unwrap_or_default();
        if log.is_empty() {
            muted(ui, "None yet.", 13.0);
        }
        for e in log.iter().rev().take(30) {
            let key = str_of(e, "key");
            let name = if key == "begins" { "How much the team may do alone".to_string() } else { list.iter().find(|it| str_of(it, "key") == key).map_or(key.to_string(), |it| str_of(it, "title").to_string()) };
            muted(ui, format!("{}, {}: {}, {} to {}", ago(e["at"].as_u64().unwrap_or(0)), str_of(e, "by"), name, said(&e["from"]), said(&e["to"])), 12.5);
        }
    }
}
/// a value of the log in words
fn said(v: &Value) -> String {
    match v {
        Value::Bool(b) => if *b { "on" } else { "off" }.into(),
        Value::String(s) if s == "app default" => "as everywhere".into(),
        Value::String(s) => Freedom::from_word(s).map(|f| mode_name(f.word()).to_string()).unwrap_or_else(|| s.clone()),
        v => v.to_string(),
    }
}
