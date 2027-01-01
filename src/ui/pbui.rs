// Playbooks in the window (playbooks.rs): the sidebar's "Playbook ▾" (a new project from a playbook in two clicks), the
// Playbook list in the New project dialog, and the Team tab's Playbooks box (save, apply, export, import, what the last
// apply did and what it left out).
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, js_string, str_of};
use eframe::egui::{self, Frame, RichText, TextEdit};
use serde_json::{json, Value};

#[derive(Default)]
pub struct PbState {
    pub list: Vec<Value>,
    pub dir: String,
    pub name: String,
    pub desc: String,
    pub export_path: String,
    pub import_path: String,
    /// the playbook the Export row writes
    pub selected: String,
    /// the last save / export / import result: (text, is error)
    pub msg: Option<(String, bool)>,
    pub busy: bool,
    /// the playbook somebody wants to use here, before they said yes to what it replaces: the project and its name
    pub sure: Option<(String, String)>,
}

pub enum PbOp {
    Saved,
    Applied { pid: String },
    /// a new project from a playbook (sidebar or dialog); on failure the dialog opens with the error
    /// `no`: the form it was asked in; None: the menu beside Projects
    Created { playbook: String, folder: String, name: String, no: Option<u64> },
    Exported,
    Imported,
}

impl App {
    pub(super) fn pb_valid(&self) -> Vec<Value> {
        self.pj.pb.list.iter().filter(|p| p["error"].is_null()).cloned().collect()
    }

    pub(super) fn on_pb_event(&mut self, ev: &Value) {
        self.pj.pb.list = ev["list"].as_array().cloned().unwrap_or_default();
        if ev["dir"].is_string() {
            self.pj.pb.dir = str_of(ev, "dir").to_string();
        }
    }

    pub(super) fn on_pb_op(&mut self, op: PbOp, r: Result<Value, String>) {
        self.pj.pb.busy = false;
        match op {
            PbOp::Saved => match r {
                Ok(v) => {
                    let w: Vec<String> = v["withheld"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
                    let mut t = format!("Saved playbook \"{}\" ({}).", str_of(&v, "name"), str_of(&v, "file"));
                    if !w.is_empty() {
                        t.push_str(&format!(" Left out because it looks like a secret: {}.", w.join(", ")));
                    }
                    let n: Vec<String> = v["notes"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
                    if !n.is_empty() {
                        t.push_str(&format!(" Not in it: {}.", n.join("; ")));
                    }
                    self.pj.pb.selected = str_of(&v, "name").to_string();
                    self.pj.pb.msg = Some((t, false));
                }
                Err(e) => self.pj.pb.msg = Some((e, true)),
            },
            PbOp::Applied { pid } => match r {
                Ok(v) => {
                    self.pj.drafts.remove(&pid);
                    self.pj.dirty.remove(&pid);
                    if let Some(p) = self.pj.projects.iter_mut().find(|p| p["id"] == json!(pid) && v["updated"].as_u64() >= p["updated"].as_u64()) {
                        *p = std::sync::Arc::new(v);
                    }
                    self.pj.pb.msg = None;
                }
                Err(e) => self.pj.pb.msg = Some((e, true)),
            },
            // (the form was closed meanwhile)
            PbOp::Created { no: Some(no), .. } if self.pj.dlg.as_ref().is_none_or(|d| d.no != no) => self.new_proj_late(r),
            PbOp::Created { playbook, folder, name, .. } => match r {
                Ok(v) => {
                    let pid = str_of(&v, "id").to_string();
                    self.pj.dlg = None;
                    match self.pj.projects.iter_mut().find(|p| p["id"] == v["id"]) {
                        Some(p) => *p = std::sync::Arc::new(v),
                        None => self.pj.projects.push(std::sync::Arc::new(v)),
                    }
                    self.pj.tab = super::projui::Tab::Settings;
                    self.select(&pid);
                }
                Err(e) => match self.pj.dlg.as_mut() {
                    Some(d) => {
                        d.busy = false;
                        d.msg = Some(e);
                    }
                    None => {
                        self.open_dialog(false);
                        if let Some(d) = self.pj.dlg.as_mut() {
                            d.playbook = playbook;
                            d.folder = folder;
                            d.name = name;
                            d.msg = Some(e);
                        }
                    }
                },
            },
            PbOp::Exported => match r {
                Ok(v) => self.pj.pb.msg = Some((format!("Exported \"{}\" to {}.", str_of(&v, "name"), str_of(&v, "path")), false)),
                Err(e) => self.pj.pb.msg = Some((e, true)),
            },
            PbOp::Imported => match r {
                Ok(v) => {
                    let n: Vec<String> = v["notes"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
                    let mut t = format!("Imported \"{}\" ({}).", str_of(&v, "name"), str_of(&v, "file"));
                    if !n.is_empty() {
                        t.push_str(&format!(" Not taken in: {}.", n.join("; ")));
                    }
                    self.pj.pb.msg = Some((t, false));
                }
                Err(e) => self.pj.pb.msg = Some((e, true)),
            },
        }
    }

    /// a new project from a playbook in the folder shown in the sidebar, named after that folder
    pub(super) fn pb_new_from(&mut self, playbook: &str, folder: &str, name: &str) {
        self.pj.pb.busy = true;
        let (pb, f, n) = (playbook.to_string(), folder.trim().to_string(), name.trim().to_string());
        let (pb2, f2, n2) = (pb.clone(), f.clone(), n.clone());
        self.op(Op::Proj(POp::Pb(PbOp::Created { playbook: pb, folder: f, name: n, no: None })), move |be| be.project_from_playbook(&pb2, &f2, &n2));
    }

    /// the sidebar's "Playbook ▾": one click opens it, one click on a playbook makes the project
    pub(super) fn pb_sidebar_menu(&mut self, ui: &mut egui::Ui) {
        let list = self.pb_valid();
        let folder = self.folder.trim().to_string();
        let r = quiet(ui, |ui| {
            ui.spacing_mut().button_padding = egui::vec2(TIGHT, TIGHT);
            ui.menu_button(RichText::new(ic::MORE).font(icons(13.5)), |ui| {
                ui.set_min_width(330.0);
                let b = ui.button("Clone a repository");
                probe("cloneproject", &b);
                if b.on_hover_text("Clones a git repository into a folder and makes it a project").clicked() {
                    self.open_dialog(true);
                    ui.close();
                }
                if list.is_empty() || self.pj.pb.busy {
                    return;
                }
                ui.separator();
                ui.label(RichText::new(if folder.is_empty() { "New project from a playbook: choose a folder first".to_string() } else { format!("New project from a playbook, in {}", folder) }).font(sans(12.0)).color(MUTED()));
                for (i, p) in list.iter().enumerate() {
                    let b = ui.add(egui::Button::new(RichText::new(str_of(p, "name")).font(bold(12.5)).color(TEXT())).frame(false)).on_hover_text(format!("{}\n{}", str_of(p, "description"), str_of(p, "summary")));
                    probe(&format!("pbnew:{}", i), &b);
                    ui.label(RichText::new(str_of(p, "summary")).font(sans(12.0)).color(MUTED()));
                    if b.clicked() {
                        let n = str_of(p, "name").to_string();
                        self.pb_new_from(&n, &folder, "");
                        ui.close();
                    }
                }
            })
        });
        let resp = r.response.on_hover_text("Clone a repository, or start from a playbook (a saved team, rules and flow)");
        probe("pbnew", &resp);
    }

    /// the New project dialog's Playbook list (empty = none); returns the chosen playbook's summary line
    pub(super) fn pb_dialog_pick(&self, ui: &mut egui::Ui, pick: &mut String) -> Option<String> {
        let list = self.pb_valid();
        muted(ui, "Playbook (optional: a saved team, rules and flow)", 12.0);
        let shown = if pick.is_empty() { "none: set the team up yourself".to_string() } else { pick.clone() };
        let r = combo("np:playbook").selected_text(shown).width(ui.available_width()).show_ui(ui, |ui| {
            ui.selectable_value(pick, String::new(), "none: set the team up yourself");
            for p in &list {
                ui.selectable_value(pick, str_of(p, "name").to_string(), str_of(p, "name"));
            }
        });
        probe("np:playbook", &r.response);
        list.iter().find(|p| str_of(p, "name") == pick.as_str()).map(|p| str_of(p, "summary").to_string())
    }

    /// the Team tab's Playbooks box
    pub(super) fn playbook_section(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let list = self.pb_valid();
        let bad: Vec<Value> = self.pj.pb.list.iter().filter(|x| !x["error"].is_null()).cloned().collect();
        if self.pj.pb.selected.is_empty() || !list.iter().any(|x| str_of(x, "name") == self.pj.pb.selected) {
            self.pj.pb.selected = list.first().map(|x| str_of(x, "name").to_string()).unwrap_or_default();
        }
        let more = format!("A playbook is this project's setup in one file: the architect and the dispatcher, where its text may go, the roles and their reports, rules, policies, the test commands, whether finished work waits for you, which notes on models it relies on, and the plan. The files are in {} (you can edit them by hand; README.md there explains how). A playbook never carries secrets, and none opens up a folder that must stay on this PC.", if self.pj.pb.dir.is_empty() { "state\\playbooks" } else { &self.pj.pb.dir });
        let fr = setting(ui, "Playbooks", "This whole setup in one file: reuse it, share it.", &more, |ui| ui.scope(|ui| {
            // the playbook this project came from, and what applying it did
            if p["playbook"].is_object() {
                let pb = &p["playbook"];
                let r = Frame::new().fill(BG3()).corner_radius(SMALL).inner_margin(pad(GAP, GAP)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // (two lines: in one, a long name that wraps came to lie on what stands beside it)
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Set up from").font(sans(12.0)).color(MUTED()));
                        ui.add(egui::Label::new(RichText::new(str_of(pb, "name")).font(bold(13.0)).color(TEXT())).truncate());
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(ago(pb["appliedAt"].as_u64().unwrap_or(0))).font(sans(11.0)).color(MUTED()));
                        if pb["flow"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
                            chip(ui, &format!("flow: {} steps for the architect", pb["flow"].as_array().map(|a| a.len()).unwrap_or(0)), Some(ACCENT()));
                        }
                    });
                    let rep = &pb["report"];
                    ui.spacing_mut().interact_size.y = 18.0;
                    ui.spacing_mut().item_spacing.y = TIGHT;
                    for (part, mark, col) in [("applied", ic::CHECK, OK()), ("substituted", ic::REFRESH, WARN()), ("skipped", ic::BLOCKED, BAD())] {
                        for x in rep[part].as_array().cloned().unwrap_or_default() {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = GAP;
                                icon(ui, mark, 12.0, col);
                                ui.label(RichText::new(js_string(&x)).font(sans(12.0)).color(if part == "applied" { PRE_TEXT() } else { TEXT() }));
                            });
                        }
                    }
                });
                probe("pb:report", &r.response);
                ui.add_space(TIGHT);
            }
            // save
            ui.horizontal_wrapped(|ui| {
                let r = ui.add(fit_field(ui, &mut self.pj.pb.name, "Claude architect, Gemini designer and local coders", "playbook name"));
                probe("pb:name", &r);
                let r = ui.add(fit_field(ui, &mut self.pj.pb.desc, "Two coders and a judge for a small website", "one line: what this setup is for"));
                probe("pb:desc", &r);
                let b = primary(ui, !self.pj.pb.name.trim().is_empty() && !self.pj.pb.busy, "Save as playbook");
                probe("pb:save", &b);
                if b.on_hover_text("Saves this project's setup to a playbook file (a playbook of the same name is replaced)").clicked() {
                    self.pj.pb.busy = true;
                    let (p2, n, d) = (pid.clone(), self.pj.pb.name.trim().to_string(), self.pj.pb.desc.trim().to_string());
                    self.op(Op::Proj(POp::Pb(PbOp::Saved)), move |be| be.playbook_save(&p2, &n, &d));
                }
            });
            // apply
            ui.horizontal(|ui| {
                let r = ui.add_enabled_ui(!list.is_empty() && !self.pj.pb.busy, |ui| {
                    ui.menu_button("Apply a playbook", |ui| {
                        ui.set_min_width(330.0);
                        ui.label(RichText::new("Replaces this project's team, contracts and settings").font(sans(11.0)).color(MUTED()));
                        ui.separator();
                        for (i, x) in list.iter().enumerate() {
                            let b = ui.add(egui::Button::new(RichText::new(str_of(x, "name")).font(bold(12.5)).color(TEXT())).frame(false)).on_hover_text(str_of(x, "description"));
                            probe(&format!("pb:apply:{}", i), &b);
                            ui.label(RichText::new(str_of(x, "summary")).font(sans(10.5)).color(MUTED()));
                            if b.clicked() {
                                self.pj.pb.sure = Some((pid.clone(), str_of(x, "name").to_string()));
                                ui.close();
                            }
                        }
                    })
                });
                probe("pb:apply", &r.inner.response);
            });
            if let Some((_, n)) = self.pj.pb.sure.clone().filter(|s| s.0 == pid) {
                ui.add_space(TIGHT);
                notice(ui, "warn", Some(&format!("Use \"{}\" here?", n)), "It replaces this project's team, its contracts, permissions and settings. The project's files, chats and memory stay.", &[]);
                ui.horizontal(|ui| {
                    let b = primary(ui, !self.pj.pb.busy, "Use it");
                    probe("pb:sure:yes", &b);
                    if b.clicked() {
                        self.pj.pb.busy = true;
                        self.pj.pb.sure = None;
                        let p2 = pid.clone();
                        self.op(Op::Proj(POp::Pb(PbOp::Applied { pid: pid.clone() })), move |be| be.playbook_apply(&p2, &n));
                    }
                    let b = button(ui, true, "Cancel");
                    probe("pb:sure:no", &b);
                    if b.clicked() {
                        self.pj.pb.sure = None;
                    }
                });
            }
            ui.add_space(TIGHT);
            // export / import: the box takes what the button at its right leaves
            let on = !self.pj.pb.busy;
            let mut go = (false, false);
            let two = ui.available_width() < 700.0;
            let which = |ui: &mut egui::Ui, sel: &mut String| {
                ui.label(RichText::new("Export").font(sans(12.0)).color(MUTED()));
                let shown = if sel.is_empty() { "-".into() } else { sel.clone() };
                combo(("pb:exportpick", &pid)).selected_text(shown).width(220.0).truncate().show_ui(ui, |ui| {
                    for x in &list {
                        ui.selectable_value(sel, str_of(x, "name").to_string(), str_of(x, "name"));
                    }
                });
            };
            if two {
                ui.horizontal(|ui| which(ui, &mut self.pj.pb.selected));
            }
            let ready = on && !self.pj.pb.selected.is_empty();
            file_row(ui, "Export", &mut self.pj.pb.export_path, "to a file: D:\\share\\team.json", ready, &mut go.0, |ui| {
                if !two {
                    which(ui, &mut self.pj.pb.selected)
                }
            });
            file_row(ui, "Import", &mut self.pj.pb.import_path, "a playbook file: D:\\share\\team.json", on, &mut go.1, |ui| {
                ui.label(RichText::new("Import").font(sans(12.0)).color(MUTED()));
            });
            if go.0 {
                self.pj.pb.busy = true;
                let (n, path) = (self.pj.pb.selected.clone(), self.pj.pb.export_path.trim().to_string());
                self.op(Op::Proj(POp::Pb(PbOp::Exported)), move |be| be.playbook_export(&n, &path));
            }
            if go.1 {
                self.pj.pb.busy = true;
                let path = self.pj.pb.import_path.trim().to_string();
                self.op(Op::Proj(POp::Pb(PbOp::Imported)), move |be| be.playbook_import(&path));
            }
            if let Some((m, err)) = self.pj.pb.msg.clone() {
                ui.add_space(TIGHT);
                let r = ui.scope(|ui| notice(ui, if err { "error" } else { "info" }, None, &m, &[]));
                probe("pb:msg", &r.response);
            }
            // the folder's playbooks, and the files Vabrik cannot use
            ui.add_space(TIGHT);
            for (i, x) in list.iter().enumerate() {
                let r = ui.horizontal(|ui| {
                    icon(ui, ic::PLAYBOOK, 13.0, ACCENT());
                    // (a long name leaves room for the line about it)
                    let w = ui.available_width() * 0.5;
                    ui.scope(|ui| {
                        ui.set_max_width(w);
                        ui.add(egui::Label::new(RichText::new(str_of(x, "name")).font(bold(12.5)).color(TEXT())).truncate());
                    });
                    ui.add(egui::Label::new(RichText::new(str_of(x, "summary")).font(sans(11.0)).color(MUTED())).truncate());
                });
                probe(&format!("pb:row:{}", i), &r.response);
            }
            for (i, x) in bad.iter().enumerate() {
                let r = ui.horizontal(|ui| {
                    icon(ui, ic::WARNING, 13.0, BAD());
                    let w = ui.available_width() * 0.5;
                    ui.scope(|ui| {
                        ui.set_max_width(w);
                        ui.add(egui::Label::new(RichText::new(str_of(x, "file")).font(mono(12.0)).color(TEXT())).truncate());
                    });
                    ui.add(egui::Label::new(RichText::new(str_of(x, "error")).font(sans(11.0)).color(ERR_TEXT())).truncate());
                });
                probe(&format!("pb:bad:{}", i), &r.response);
            }
        }));
        probe("pb:section", &fr.response);
    }
}

/// one line: what stands at the left, a box for a file's path, and its button at the right edge
fn file_row(ui: &mut egui::Ui, word: &str, path: &mut String, hint: &str, on: bool, go: &mut bool, left: impl FnOnce(&mut egui::Ui)) {
    let key = word.to_lowercase();
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let b = button(ui, on && !path.trim().is_empty(), word);
            probe(&format!("pb:{}", key), &b);
            *go = b.clicked();
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                left(ui);
                let r = ui.add(TextEdit::singleline(path).font(mono(12.0)).desired_width(f32::INFINITY).hint_text(hint));
                probe(&format!("pb:{}path", key), &r);
            });
        });
    });
}
