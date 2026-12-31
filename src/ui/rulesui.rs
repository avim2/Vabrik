// The project page's Rules, Merge queue and Policies tabs, the hidden-checks section of a board task, and the owner's
// Reassign dialog for a declined task (rules.rs, holdout.rs, mqueue.rs, policies.rs).
use super::projui::{badge, POp, Tab};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, Align, Color32, Layout, RichText, Stroke, TextEdit};
use serde_json::{json, Value};


/// the owner's Reassign dialog on a declined task
pub struct Reassign {
    pub pid: String,
    pub task_id: String,
    pub refusal: Value,
    pub role: String,
    pub brief: String,
    pub busy: bool,
    pub msg: Option<String>,
}

fn card_frame(ui: &mut egui::Ui, c: Color32, f: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    // an edge only when it asks for something or went wrong; the chips say the rest
    if [WAIT(), WARN(), BAD()].contains(&c) { card_edge(c) } else { card() }
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            f(ui)
        })
        .response
}
fn state_color(st: &str) -> Color32 {
    match st {
        "ready" | "applied" | "pushed" | "passed" => OK(),
        "queued" | "merging" | "testing" | "writing" | "ordered" => ACCENT(),
        "bounced" | "failed" | "no-checker" | "failed-to-write" => BAD(),
        _ => MUTED(),
    }
}
fn when(ms: u64) -> String {
    if ms == 0 { "built in".into() } else { ago(ms) }
}

impl App {
    fn pop(&mut self, pid: &str, what: &'static str, f: impl FnOnce(&crate::core::Backend) -> Result<Value, String> + Send + 'static) {
        self.pj.busy.insert(pid.to_string());
        self.op(Op::Proj(POp::Board { pid: pid.to_string(), what }), f);
    }

    // ---------------------------------------------------------------- Rules
    /// what else decides what a model may do, and where that is set: on both pages of "Permissions"
    fn permits_else(&mut self, ui: &mut egui::Ui, pid: &str) {
        muted(ui, "Every role works in its own copy of the project. Manual, Edits, Auto and Auto+ are chosen in each chat.", 12.0);
        let b = button(ui, true, "What each role may do").on_hover_text("Read, write or run commands: set for each role under Team");
        probe("permits:roles", &b);
        if b.clicked() {
            self.open_tab(pid, Tab::Team);
        }
        ui.add_space(GAP);
    }
    pub(super) fn rules_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        self.permits_else(ui, &pid);
        let busy = self.pj.busy.contains(&pid);
        intro(ui, "What may happen without asking you.", "A card a rule covers is allowed without asking you, and logged below. Rules come from \"Always allow for this project\" on a card, from the defaults, or from the architect's proposals you accept. Never automatic, whatever the rules: git (push and every other git command), anything outside the project folder or the role's worktree, network tools, deletes outside the worktree, and anything a guard blocks.");
        ui.add_space(TIGHT);
        let props: Vec<Value> = p["ruleProposals"].as_array().map(|a| a.iter().filter(|x| x["status"] == json!("open")).cloned().collect()).unwrap_or_default();
        for x in &props {
            let id = str_of(x, "id").to_string();
            let r = card_frame(ui, WAIT(), |ui| {
                ui.horizontal(|ui| {
                    chip(ui, "proposed rule", Some(WAIT()));
                    ui.label(RichText::new(format!("by the {}", str_of(x, "by"))).font(sans(12.0)).color(MUTED()));
                    ui.label(RichText::new(ago(x["at"].as_u64().unwrap_or(0))).font(sans(11.5)).color(MUTED()));
                });
                ui.add(egui::Label::new(RichText::new(str_of(x, "label")).font(bold(13.0)).color(TEXT())).wrap());
                ui.add(egui::Label::new(RichText::new(format!("Why: {}", str_of(x, "reason"))).font(sans(12.0)).color(MUTED())).wrap());
                ui.horizontal(|ui| {
                    let a = primary(ui, !busy, "Accept");
                    probe(&format!("ruleprop:accept:{}", id), &a);
                    if a.clicked() {
                        let (p2, i2) = (pid.clone(), id.clone());
                        self.pop(&pid, "rule-accept", move |be| be.rule_proposal_decide(&p2, &i2, true));
                    }
                    let d = danger(ui, !busy, "Reject");
                    probe(&format!("ruleprop:reject:{}", id), &d);
                    if d.clicked() {
                        let (p2, i2) = (pid.clone(), id.clone());
                        self.pop(&pid, "rule-reject", move |be| be.rule_proposal_decide(&p2, &i2, false));
                    }
                });
            });
            probe(&format!("ruleprop:{}", id), &r);
            ui.add_space(TIGHT);
        }
        let rules = p["rules"].as_array().cloned().unwrap_or_default();
        if rules.is_empty() {
            muted(ui, "No rules: every card asks you.", 12.0);
        }
        let roles: Vec<String> = std::iter::once("*".to_string()).chain(["architect", "dispatcher"].iter().map(|s| s.to_string())).chain(p["roster"].as_array().map(|a| a.iter().map(|r| str_of(r, "name").to_string()).collect::<Vec<_>>()).unwrap_or_default()).collect();
        let list = ui
            .scope(|ui| {
                for r in &rules {
                    let id = str_of(r, "id").to_string();
                    card_frame(ui, if r["default"] == json!(true) { LINE() } else { OK() }, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&id).font(mono(11.5)).color(MUTED()));
                            chip(ui, str_of(r, "kind"), Some(ACCENT()));
                            let mut role = str_of(r, "role").to_string();
                            let before = role.clone();
                            combo(("rulerole", &id)).width(110.0).selected_text(if role == "*" { "any role".to_string() } else { role.clone() }).show_ui(ui, |ui| {
                                for x in &roles {
                                    ui.selectable_value(&mut role, x.clone(), if x == "*" { "any role" } else { x.as_str() });
                                }
                            });
                            if role != before {
                                let (p2, i2, r2) = (pid.clone(), id.clone(), role.clone());
                                self.pop(&pid, "rule-role", move |be| be.project_rule_role(&p2, &i2, &r2));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let b = icon_button(ui, !busy, ic::DELETE, false, "Remove this rule");
                                probe(&format!("rule:remove:{}", id), &b);
                                if b.clicked() {
                                    let (p2, i2) = (pid.clone(), id.clone());
                                    self.pop(&pid, "rule-remove", move |be| be.project_rule_remove(&p2, &i2));
                                }
                            });
                        });
                        ui.add(egui::Label::new(RichText::new(str_of(r, "label")).font(sans(13.0)).color(TEXT())).wrap());
                        let extra = r["command"].as_str().map(|c| format!(", command: {}", c)).or_else(|| r["path"].as_str().map(|p| format!(", file: {}", p))).unwrap_or_default();
                        muted(ui, format!("added by {}, {}{}", str_of(r, "by"), when(r["at"].as_u64().unwrap_or(0)), extra), 11.0);
                    });
                    ui.add_space(HAIR);
                }
            })
            .response;
        probe("rules:list", &list);
        ui.horizontal(|ui| {
            let b = button(ui, !busy, "Restore the default rules");
            if b.clicked() {
                let p2 = pid.clone();
                self.pop(&pid, "rule-restore", move |be| be.project_rules_restore(&p2));
            }
        });
        ui.add_space(GAP);
        heading(ui, "Automatic yeses");
        let log: Vec<&Value> = p["ruleLog"].as_array().into_iter().flatten().rev().take(60).collect();
        if log.is_empty() {
            muted(ui, "None yet. Each one is listed here with its rule, role, model, action and time.", 12.0);
        }
        let lr = ui
            .scope(|ui| {
                long_list(ui, "rulelog", log.len(), |ui, i| {
                    let e = log[i];
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.label(RichText::new(ago(e["at"].as_u64().unwrap_or(0))).font(sans(11.5)).color(MUTED()));
                        ui.label(RichText::new(str_of(e, "rule")).font(mono(11.5)).color(OK()));
                        ui.label(RichText::new(str_of(e, "role")).font(bold(12.0)).color(TEXT()));
                        badge(ui, str_of(&e["model"], "provider"));
                        ui.label(RichText::new(str_of(e, "modelLabel")).font(sans(11.5)).color(MUTED()));
                        ui.label(RichText::new(str_of(e, "tool")).font(mono(11.5)).color(ACCENT()));
                        ui.add(egui::Label::new(RichText::new(str_of(e, "what")).font(mono(11.5)).color(TEXT())).truncate());
                    });
                });
            })
            .response;
        probe("rules:log", &lr);
    }

    // ---------------------------------------------------------------- Merge queue
    pub(super) fn queue_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let busy = self.pj.busy.contains(&pid);
        intro(ui, "Finished branches are merged and tested here one at a time; only a green one can be applied.", "Finished branches wait here and are processed one at a time: merged onto the folder's current state in a temporary copy, tested there (the project's test command and any hidden checks), and only a green item can be applied. A conflict or a failure goes back to its task (to the architect after two bounces).");
        ui.add_space(TIGHT);
        let mode = crate::mqueue::way(p).word();
        let hr = ui
            .horizontal(|ui| {
                ui.label(RichText::new("When an item is green").font(sans(12.5)).color(MUTED()));
                seg(ui, |ui| for (m, label) in [("chat", "As the chat's mode says"), ("auto", "Apply it automatically"), ("click", "I click Apply")] {
                    let on = mode == m;
                    let b = seg_btn(ui, on, label, None);
                    probe(&format!("queue:mode:{}", m), &b);
                    if b.clicked() && !on && !busy {
                        let p2 = pid.clone();
                        self.pop(&pid, "queue-mode", move |be| be.project_queue_mode(&p2, m));
                    }
                });
            })
            .response;
        probe("queue:modes", &hr);
        if mode == "chat" {
            muted(ui, crate::mqueue::AS_CHAT, 12.5);
        }
        // (judged.rs: only where the team has a role that judges)
        if let Some(j) = crate::judged::judge_of(p, &Value::Null).map(|j| str_of(j, "name").to_string()) {
            let on = crate::judged::on(p);
            ui.horizontal(|ui| {
                let b = toggle(ui, on, "Judge every piece of code").on_hover_text(format!("On: the {} looks at every finished piece before it goes into the folder, which uses more of your plan. Off: only when the architect asks.", j));
                probe("queue:judging", &b);
                if b.clicked() && !busy {
                    let p2 = pid.clone();
                    self.pop(&pid, "judging", move |be| be.project_judging(&p2, !on));
                }
            });
        } else {
            muted(ui, "Nobody judges the code here. For that, add a role on the Team tab with \"judge\" or \"reviewer\" in its name.", 12.0);
        }
        // (second.rs)
        let on = crate::second::on(p);
        ui.horizontal(|ui| {
            let b = toggle(ui, on, "Another maker's model reads the plan first").on_hover_text(crate::second::SAY);
            probe("queue:second", &b);
            if b.clicked() && !busy {
                let p2 = pid.clone();
                self.pop(&pid, "second", move |be| be.project_second(&p2, !on));
            }
        });
        if on && crate::second::alone(p) {
            muted(ui, "This project uses one maker only, so nobody is asked. A second one is switched on under Team.", 12.0);
        }
        // (twomakers.rs)
        let on = crate::twomakers::on(p);
        ui.horizontal(|ui| {
            let b = toggle(ui, on, "Two makers build the piece that matters most").on_hover_text(crate::twomakers::SAY);
            probe("queue:two", &b);
            if b.clicked() && !busy {
                let p2 = pid.clone();
                self.pop(&pid, "two", move |be| be.project_two(&p2, !on));
            }
        });
        if on && crate::second::alone(p) {
            muted(ui, "This project uses one maker only, so every piece is built once.", 12.0);
        }
        // (played.rs)
        let on = crate::played::on(p);
        ui.horizontal(|ui| {
            let b = toggle(ui, on, "Try it out before it is done").on_hover_text(crate::played::SAY);
            probe("queue:tryout", &b);
            if b.clicked() && !busy {
                let p2 = pid.clone();
                self.pop(&pid, "tryout", move |be| be.project_tryout(&p2, !on));
            }
        });
        // (stepup.rs)
        let on = crate::stepup::on(p);
        ui.horizontal(|ui| {
            let b = toggle(ui, on, "A stronger model takes over what keeps failing").on_hover_text(crate::stepup::SAY);
            probe("queue:stepup", &b);
            if b.clicked() && !busy {
                let p2 = pid.clone();
                self.pop(&pid, "stepup", move |be| be.project_stepup(&p2, !on));
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Hidden checks run with").font(sans(12.5)).color(MUTED()));
            let cur = p["holdoutCmd"].as_str().unwrap_or(crate::holdout::DEFAULT_CMD).to_string();
            let d = self.pj.hcmd.entry(pid.clone()).or_insert(cur.clone());
            ui.add(fit_field_in(ui, d, "python -m pytest -q tests/hidden", "", mono(12.5)));
            let changed = *d != cur;
            if changed && primary(ui, !busy, "Save").clicked() {
                let (p2, c2) = (pid.clone(), d.clone());
                self.pop(&pid, "holdout-cmd", move |be| be.project_holdout_cmd_set(&p2, &c2));
            }
            about(ui, "{checks_file} in it stands for the file with the checks");
        });
        ui.add_space(TIGHT);
        let items = p["queue"]["items"].as_array().cloned().unwrap_or_default();
        if items.is_empty() {
            muted(ui, "Nothing queued yet. A writer's finished branch joins the queue on its own.", 12.0);
        }
        let lr = ui
            .scope(|ui| {
                for it in items.iter().rev().take(80) {
                    let qid = str_of(it, "id").to_string();
                    let st = str_of(it, "state").to_string();
                    let r = card_frame(ui, state_color(&st), |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("#{}", it["n"].as_u64().unwrap_or(0))).font(bold(13.0)).color(MUTED()));
                            chip(ui, &st, Some(state_color(&st)));
                            ui.label(RichText::new(str_of(it, "role")).font(bold(12.5)).color(TEXT()));
                            ui.label(RichText::new(str_of(it, "modelLabel")).font(sans(11.5)).color(MUTED()));
                            if let Some(t) = it["task"].as_str() {
                                ui.label(RichText::new(t).font(mono(11.5)).color(ACCENT()));
                            }
                            ui.label(RichText::new(str_of(it, "sub")).font(mono(11.0)).color(MUTED()));
                            if !it["tests"].is_null() {
                                let pass = it["tests"]["pass"] == json!(true);
                                chip(ui, if pass { "tests passed" } else { "tests failed" }, Some(if pass { OK() } else { BAD() }));
                            }
                            if it["holdout"]["accepted"] == json!(true) {
                                chip(ui, "checks accepted by architect", Some(WARN()));
                            } else if it["holdout"].is_object() {
                                let ok = it["holdout"]["ok"] == json!(true);
                                chip(ui, &format!("checks {}/{}", it["holdout"]["passed"], it["holdout"]["total"]), Some(if ok { OK() } else { BAD() }));
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if st == "ready" && it["pull"].is_null() {
                                    let b = primary(ui, !busy, "Apply");
                                    probe(&format!("queue:apply:{}", qid), &b);
                                    if b.clicked() {
                                        let (p2, q2) = (pid.clone(), qid.clone());
                                        self.pop(&pid, "queue-apply", move |be| be.mq_apply(&p2, &q2).and_then(|_| be.project_get(&p2)));
                                    }
                                }
                                if st == "bounced" {
                                    let b = button(ui, !busy, "Re-queue");
                                    if b.clicked() {
                                        let (p2, q2) = (pid.clone(), qid.clone());
                                        self.pop(&pid, "queue-requeue", move |be| be.mq_requeue(&p2, &q2));
                                    }
                                }
                            });
                        });
                        let t0 = it["queued"].as_u64().unwrap_or(0);
                        let took = match (it["started"].as_u64(), it["ended"].as_u64()) {
                            (Some(a), Some(b)) => format!(", took {:.1} s", b.saturating_sub(a) as f64 / 1000.0),
                            _ => String::new(),
                        };
                        let applied = it["appliedAt"].as_u64().map(|a| format!(", applied {} by {}", ago(a), str_of(it, "appliedBy"))).unwrap_or_default();
                        muted(ui, format!("queued {}{}{}, branch {}", ago(t0), took, applied, str_of(it, "branch")), 11.0);
                        if let Some(r) = it["reason"].as_str() {
                            ui.add(egui::Label::new(RichText::new(format!("Bounced: {}", r)).font(sans(12.0)).color(ERR_TEXT())).wrap());
                        }
                        if let Some(n) = it["note"].as_str() {
                            muted(ui, n, 11.0);
                        }
                        self.pull_line(ui, p, it);
                    });
                    probe(&format!("queue:item:{}", qid), &r);
                    ui.add_space(HAIR);
                }
            })
            .response;
        probe("queue:list", &lr);
    }

    // ---------------------------------------------------------------- Policies
    pub(super) fn load_policies(&mut self, pid: &str) {
        self.pj.policies.insert(pid.to_string(), None);
        let p2 = pid.to_string();
        self.op(Op::Proj(POp::Policies { pid: pid.to_string() }), move |be| Ok(be.policies_view(if p2.is_empty() { None } else { Some(&p2) })));
    }
    /// (only: these keys, for the Research page; empty: all)
    pub(super) fn policy_rows(&mut self, ui: &mut egui::Ui, pid: &str, view: &Value, only: &[&str]) {
        let app = pid.is_empty();
        let rows: Vec<Value> = view["list"].as_array().cloned().unwrap_or_default().into_iter().filter(|it| only.is_empty() || only.contains(&str_of(it, "key"))).collect();
        let last = rows.len().saturating_sub(1);
        let came = crate::policies::defaults();
        for (n, it) in rows.into_iter().enumerate() {
            let key = str_of(&it, "key").to_string();
            let locked = it["locked"] == json!(true);
            let place = if app { "app" } else { "proj" };
            let v = it["value"].clone();
            // what a policy does stands on the page once the owner changed it; as it came, the "i" says it
            let usual = v == came[&key];
            let mut set: Option<Value> = None;
            let r = ui
                .horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let ctl = match key.as_str() {
                        "webCloud" => crate::policies::LEVELS.iter().map(|l| ui.painter().layout_no_wrap(l.to_string(), din(13.0), TEXT()).size().x + 26.0).sum::<f32>() + 2.0 * TIGHT,
                        // (its switches stand below its words)
                        "tools" | "handOver" => 0.0,
                        "onDecline" => 36.0,
                        // (as wide as its words, so that it ends at the row's right edge: theme.rs, seg)
                        "localWeb" => crate::policies::WEB.iter().map(|w| ui.painter().layout_no_wrap(w.1.to_string(), din(12.5), TEXT()).size().x + 20.0).sum::<f32>() + 4.0,
                        _ => 36.0,
                    };
                    let gap = if ctl > 0.0 { WIDE } else { 0.0 };
                    let w = ui.available_width() - ctl - gap;
                    ui.allocate_ui_with_layout(egui::vec2(w, 0.0), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(w);
                        ui.spacing_mut().item_spacing = egui::vec2(GAP, HAIR);
                        ui.spacing_mut().interact_size.y = 20.0;
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(str_of(&it, "title")).font(din(14.5)).color(if locked { MUTED() } else { TEXT() }));
                            if usual {
                                about(ui, str_of(&it, "effect"));
                            }
                            if locked {
                                icon(ui, ic::LOCK, 10.5, MUTED()).on_hover_text(str_of(&it, "lockReason"));
                            } else if !app && it["projectSet"] == json!(true) {
                                chip(ui, "set for this project", Some(ACCENT()));
                                if tlink(ui, "use the default").clicked() {
                                    set = Some(Value::Null);
                                }
                            }
                        });
                        if !usual {
                            ui.add(egui::Label::new(RichText::new(str_of(&it, "effect")).font(sans(12.5)).color(MUTED())).wrap());
                        }
                        if locked {
                            ui.add(egui::Label::new(RichText::new(str_of(&it, "lockReason")).font(sans(12.0)).color(MUTED())).wrap());
                        }
                        // (who takes over, in this order: as many menus as there are models, and one more)
                        if key == "onDecline" && v["on"] == json!(true) && !locked {
                            ui.add_space(TIGHT);
                            let mut cat = vec![json!({"provider": "", "id": "", "label": "Nobody", "enabled": true})];
                            cat.extend(self.pj.catalogue.iter().filter(|m| m["enabled"] == json!(true)).cloned());
                            let next = v["next"].as_array().cloned().unwrap_or_default();
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(GAP, TIGHT);
                                for n in 0..(next.len() + 1).min(crate::passon::MOST) {
                                    let had = next.get(n).map(crate::notes::mkey).unwrap_or("/".into());
                                    let mut k = had.clone();
                                    muted(ui, ["First", "Then", "After that"][n], 12.5);
                                    super::projui::model_combo(ui, &format!("policy:{}:{}:{}", place, key, n), &mut k, &cat, true);
                                    if k != had {
                                        set = Some(crate::passon::with(&v, n, if k == "/" { "" } else { &k }));
                                    }
                                }
                            });
                        }
                        if key == "handOver" {
                            ui.add_space(TIGHT);
                            seg(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for (id, name) in crate::handover::MUCH {
                                        let c = seg_btn(ui, v["much"] == json!(id), name, None);
                                        probe(&format!("policy:{}:{}:{}", place, key, id), &c);
                                        if c.clicked() && v["much"] != json!(id) {
                                            set = Some(json!({"much": id, "own": v["own"]}));
                                        }
                                    }
                                });
                            });
                            ui.add_space(TIGHT);
                            // (kept while it is written; it counts once the box is left)
                            let id = egui::Id::new(("hand-own", pid));
                            let mut t = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_else(|| str_of(&v, "own").to_string());
                            let w = ui.available_width().min(560.0);
                            let r = ui.add(egui::TextEdit::singleline(&mut t).desired_width(w).char_limit(crate::handover::LONGEST).font(sans(13.5)).hint_text("Your own rule, such as: signatures, tests and renames always go to Sonnet"));
                            probe(&format!("policy:{}:{}:own", place, key), &r);
                            if r.lost_focus() && t.trim() != str_of(&v, "own") {
                                set = Some(json!({"much": v["much"], "own": t.trim()}));
                            }
                            if r.has_focus() || set.is_some() {
                                ui.data_mut(|d| d.insert_temp(id, t));
                            } else {
                                ui.data_mut(|d| d.remove_temp::<String>(id));
                            }
                        }
                        if key == "tools" {
                            ui.add_space(TIGHT);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(TIGHT, HAIR);
                                for t in crate::toolbox::all() {
                                    let on = v[t.name] == json!(true);
                                    let mut c = toggle(ui, on, t.label);
                                    let say = crate::toolbox::way::say(t.name);
                                    if !say.is_empty() {
                                        c = c.on_hover_text(say);
                                    }
                                    probe(&format!("policy:{}:{}:{}", place, key, t.name), &c);
                                    if c.clicked() {
                                        set = Some(json!({t.name: !on}));
                                    }
                                }
                            });
                        }
                    });
                    ui.add_space(gap);
                    ui.spacing_mut().item_spacing.x = TIGHT;
                    if key == "webCloud" {
                        ui.add_enabled_ui(!locked, |ui| {
                            for lv in crate::policies::LEVELS {
                                let on = v[lv] == json!(true);
                                let c = toggle(ui, on, lv).on_hover_text(format!("Roles that may {}", lv));
                                probe(&format!("policy:{}:{}:{}", place, key, lv), &c);
                                if c.clicked() {
                                    let mut nv = v.clone();
                                    nv[lv] = json!(!on);
                                    set = Some(nv);
                                }
                            }
                        });
                    } else if key == "tools" || key == "handOver" {
                    } else if key == "onDecline" {
                        let on = v["on"] == json!(true);
                        let c = switch(ui, !locked, on, str_of(&it, "title"));
                        probe(&format!("policy:{}:{}", place, key), &c);
                        if c.clicked() {
                            set = Some(json!({"on": !on, "next": v["next"]}));
                        }
                    } else if key == "localWeb" {
                        // (one of three: the same control as for how deep Research looks)
                        ui.add_enabled_ui(!locked, |ui| {
                            seg(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for (id, name) in crate::policies::WEB {
                                        let c = seg_btn(ui, v == json!(id), name, None);
                                        probe(&format!("policy:{}:{}:{}", place, key, id), &c);
                                        if c.clicked() && v != json!(id) {
                                            set = Some(json!(id));
                                        }
                                    }
                                });
                            });
                        });
                    } else {
                        let on = v == json!(true);
                        let c = switch(ui, !locked, on, str_of(&it, "title"));
                        probe(&format!("policy:{}:{}", place, key), &c);
                        if c.clicked() {
                            set = Some(json!(!on));
                        }
                    }
                })
                .response;
            if let Some(nv) = set.filter(|_| !locked) {
                let (p2, k2) = (pid.to_string(), key.clone());
                self.op(Op::Proj(POp::Policies { pid: pid.to_string() }), move |be| if p2.is_empty() { be.app_policy_set(&k2, &nv) } else { be.project_policy_set(&p2, &k2, &nv) });
            }
            probe(&format!("policy:{}:{}:card", if app { "app" } else { "proj" }, key), &r);
            // (in a card of its own the last row needs no line below it)
            if n == last && !only.is_empty() {
                break;
            }
            ui.add_space(GAP);
            let (l, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter().hline(l.x_range(), l.center().y, Stroke::new(1.0, alpha(LINE(), 0.7)));
            ui.add_space(GAP);
        }
    }
    pub(super) fn policies_tab(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        self.permits_else(ui, &pid);
        if !self.pj.policies.contains_key(&pid) {
            self.load_policies(&pid);
        }
        if !self.pj.policies.contains_key("") {
            self.load_policies("");
        }
        intro(ui, "What this project may do by itself. Changes apply from the model's next turn.", "Each policy starts from today's behaviour (the app defaults below) and you can change it here. Every change is logged; the new value holds from the next turn, no restart. Push stays your button everywhere and is never a policy; the never-automatic approval list does not change.");
        match self.pj.policies.get(&pid).cloned() {
            None | Some(None) => {
                muted(ui, "Loading...", 12.0);
            }
            Some(Some(Err(e))) => notice(ui, "error", None, &e, &[]),
            Some(Some(Ok(v))) => {
                if v["locked"] == json!(true) {
                    let r = ui.scope(|ui| notice(ui, "info", Some("Locked: private folder."), &format!("This folder is under a private folder, so it is forced local-only: no cloud roles, no web access, no connections of Pi's own ({}).", str_of(&v, "lockReason")), &[])).response;
                    probe("policies:locked", &r);
                    ui.add_space(GAP);
                }
                let r = ui.scope(|ui| self.policy_rows(ui, &pid, &v, &[])).response;
                probe("policies:list", &r);
                ui.add_space(TIGHT);
                heading(ui, "Changes");
                let log = v["log"].as_array().cloned().unwrap_or_default();
                if log.is_empty() {
                    muted(ui, "No changes yet.", 12.0);
                }
                for e in log.iter().rev().take(30) {
                    muted(ui, format!("{}, {}, {}: {} -> {}", ago(e["at"].as_u64().unwrap_or(0)), str_of(e, "by"), str_of(e, "key"), e["from"], e["to"]), 11.5);
                }
            }
        }
        ui.add_space(GAP);
        section(ui, "Defaults for every project", "What every project starts from (a project's own setting above wins; locked projects stay locked).");
        match self.pj.policies.get("").cloned() {
            Some(Some(Ok(v))) => {
                let r = ui.scope(|ui| self.policy_rows(ui, "", &v, &[])).response;
                probe("policies:app", &r);
            }
            Some(Some(Err(e))) => notice(ui, "error", None, &e, &[]),
            _ => {
                muted(ui, "Loading...", 12.0);
            }
        }
    }

    // ---------------------------------------------------------------- a board task: hidden checks, refusal, Reassign
    pub(super) fn board_extras(&mut self, ui: &mut egui::Ui, pid: &str, t: &Value) {
        let h = &t["holdout"];
        if h["required"] == json!(true) {
            ui.add_space(TIGHT);
            ui.label(RichText::new("Hidden checks").font(din(14.0)).color(TEXT()));
            let r = ui
                .scope(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        chip(ui, str_of(h, "status"), Some(state_color(str_of(h, "status"))));
                        muted(ui, format!("why: {}", str_of(h, "why")), 11.5);
                        if let Some(c) = h["checker"].as_str() {
                            muted(ui, format!("Checked by {} ({})", c, str_of(h, "checkerLabel")), 11.5);
                        }
                    });
                    for r in h["runs"].as_array().cloned().unwrap_or_default().iter().rev().take(5) {
                        muted(ui, format!("{}, {}, {} of {} passed", ago(r["at"].as_u64().unwrap_or(0)), str_of(r, "what"), r["passed"], r["total"]), 11.5);
                    }
                    if h["accept"].is_object() {
                        notice(ui, "warn", Some("Accepted by the architect despite failing checks."), &format!("Reason: {}", str_of(&h["accept"], "reason")), &[]);
                    }
                    for x in h["hints"].as_array().cloned().unwrap_or_default() {
                        muted(ui, format!("Hint released to the coder: {}", str_of(&x, "text")), 11.5);
                    }
                    muted(ui, "The coder hears only how many checks failed; the checks and their names stay with Vabrik.", 11.0);
                })
                .response;
            probe(&format!("holdout:{}", str_of(t, "id")), &r);
        }
        if t["status"] == json!("refused") {
            let refusal = self.proj(pid).and_then(|p| p["refused"].as_array().and_then(|a| a.iter().rev().find(|x| t["subs"].as_array().map(|s| s.iter().any(|y| y == &x["sub"])).unwrap_or(false)).cloned()));
            if let Some(rf) = refusal {
                let b = primary(ui, true, "Reassign...");
                probe(&format!("reassign:{}", str_of(t, "id")), &b);
                if b.clicked() {
                    self.open_reassign(pid, &rf);
                }
            }
        }
        for x in t["reassigned"].as_array().cloned().unwrap_or_default() {
            muted(ui, format!("Reassigned by you {} to {} ({}); declined before by {} ({}): {}", ago(x["at"].as_u64().unwrap_or(0)), str_of(&x, "role"), str_of(&x, "modelLabel"), str_of(&x, "refusedBy"), str_of(&x, "refusedModel"), str_of(&x, "refusal")), 11.5);
        }
    }

    pub(super) fn open_reassign(&mut self, pid: &str, refusal: &Value) {
        let role = self.proj(pid).and_then(|p| p["roster"].as_array().and_then(|a| a.iter().map(|r| str_of(r, "name").to_string()).find(|n| n != str_of(refusal, "role")))).unwrap_or_default();
        self.pj.reassign = Some(Reassign { pid: pid.to_string(), task_id: if str_of(refusal, "taskId").is_empty() { str_of(refusal, "sub").to_string() } else { str_of(refusal, "taskId").to_string() }, refusal: refusal.clone(), role, brief: str_of(refusal, "task").to_string(), busy: false, msg: None });
    }

    /// the Reassign dialog: the refusal first, then the role and the (editable) brief
    pub(super) fn reassign_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = self.pj.reassign.as_mut() else { return };
        let roster: Vec<(String, String)> = self.pj.projects.iter().find(|p| p["id"] == json!(d.pid)).and_then(|p| p["roster"].as_array().map(|a| a.iter().map(|r| (str_of(r, "name").to_string(), format!("{} ({}/{})", str_of(r, "name"), str_of(&r["model"], "provider"), str_of(&r["model"], "id")))).collect())).unwrap_or_default();
        let mut go = false;
        let mut close = false;
        let r = egui::Modal::new(egui::Id::new("reassign")).backdrop_color(dim(140)).frame(super::dialog_frame()).show(ctx, |ui| {
            ui.set_max_width(560.0);
            ui.label(RichText::new("Reassign a declined task").font(display(19.0)).color(TEXT()));
            ui.add_space(TIGHT);
            let rf = &d.refusal;
            let n = ui
                .scope(|ui| {
                    notice(ui, "error", Some(&format!("{} ({}) declined it", str_of(rf, "role"), str_of(rf, "modelLabel"))), &format!("Reason: {}", str_of(rf, "reason")), &[]);
                })
                .response;
            probe("reassign:refusal", &n);
            muted(ui, "Only you can do this. The refusal stays on the task and in the decisions log as \"reassigned by owner\"; the architect and dispatcher still cannot re-send it themselves.", 11.5);
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Give it to").font(sans(12.5)).color(TEXT()));
                let cur = roster.iter().find(|(n, _)| *n == d.role).map(|(_, l)| l.clone()).unwrap_or_else(|| "pick a role".into());
                combo("reassign-role").width(280.0).selected_text(cur).show_ui(ui, |ui| {
                    for (n, l) in &roster {
                        ui.selectable_value(&mut d.role, n.clone(), l);
                    }
                });
            });
            ui.label(RichText::new("Brief (edit if you like)").font(sans(12.5)).color(TEXT()));
            ui.add(TextEdit::multiline(&mut d.brief).font(mono(12.0)).desired_rows(6).desired_width(f32::INFINITY));
            if let Some(m) = &d.msg {
                notice(ui, "error", None, m, &[]);
            }
            ui.horizontal(|ui| {
                let b = primary(ui, !d.busy && !d.role.is_empty(), "Reassign");
                probe("reassign:go", &b);
                if b.clicked() {
                    go = true;
                }
                if button(ui, true, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if r.should_close() {
            close = true;
        }
        if close {
            self.pj.reassign = None;
            return;
        }
        if go {
            d.busy = true;
            let (p2, t2, r2, b2) = (d.pid.clone(), d.task_id.clone(), d.role.clone(), d.brief.clone());
            self.op(Op::Proj(POp::Reassign { pid: p2.clone() }), move |be| be.project_reassign(&p2, &t2, &r2, Some(&b2)));
        }
    }
    pub(super) fn on_reassign_op(&mut self, pid: String, r: Result<Value, String>) {
        match r {
            Ok(v) => {
                if let Some(p) = self.pj.projects.iter_mut().find(|p| p["id"] == json!(pid)) {
                    if v["id"] == json!(pid) && v["updated"].as_u64() >= p["updated"].as_u64() {
                        *p = std::sync::Arc::new(v);
                    }
                }
                self.pj.reassign = None;
                self.pj.note.insert(pid, ("Reassigned: the role is working on it.".into(), false));
            }
            Err(e) => {
                if let Some(d) = self.pj.reassign.as_mut() {
                    d.busy = false;
                    d.msg = Some(e);
                }
            }
        }
    }
}
