// The Plugins page (plugins.rs): add one from a folder or a .zip, see each piece of it, and start its hooks and connectors one by one.
use super::uitest::probe;
use super::{theme::*, App, Op};
use crate::util::*;
use eframe::egui::{self, Align, Label, Layout, RichText, TextEdit, Ui};
use serde_json::{json, Value};

#[derive(Default)]
pub struct PlugUi {
    pub open: bool,
    page: Option<Value>,
    pub due: bool,
    /// where a new one is: typed, or chosen
    at: String,
    busy: bool,
    sure: Option<String>,
    error: String,
    /// what was just added, in one line
    said: String,
}

impl App {
    pub(super) fn plug_open(&mut self) {
        self.updates_open();
        self.plug = PlugUi { open: true, due: true, ..Default::default() };
    }
    pub(super) fn on_plug(&mut self, r: Result<Value, String>) {
        let s = &mut self.plug;
        match r {
            Ok(v) if v["list"].is_array() => return s.page = Some(v),
            Ok(v) if v.get("picked").is_some() => {
                if let Some(p) = v["picked"].as_str() {
                    s.at = p.into();
                }
                return;
            }
            Ok(v) => {
                s.error.clear();
                s.due = true;
                if let Some(n) = v["name"].as_str() {
                    s.said = if v["again"] == json!(true) { format!("{} was replaced. Its hooks are off again.", n) } else { format!("{} was added.", n) };
                    s.at.clear();
                }
            }
            Err(e) => (s.error, s.due) = (e, true),
        }
        s.busy = false;
    }
    pub(super) fn plug_page(&mut self, ui: &mut Ui) {
        if std::mem::take(&mut self.plug.due) {
            self.op(Op::Plug, |be| Ok(be.plugins_view()));
        }
        ui.add_space(GAP);
        intro(ui, "Add skills, commands, hooks and connectors that somebody put together.", "Vabrik reads plugins made for Claude Code, and single skills. It copies them into its own folder. Skills and commands can be used at once. A hook or a connector starts only when you press its button. Other people wrote what is in a plugin, so add only those you trust.");
        ui.add_space(PAD);
        section(ui, "Add a plugin", "Choose its folder or its .zip file. On GitHub, press \"Code\" and \"Download ZIP\" to get one.");
        ui.add_space(TIGHT);
        let r = ui.add(TextEdit::singleline(&mut self.plug.at).desired_width(ui.available_width().min(560.0)).font(sans(13.5)).char_limit(400).hint_text("Where the folder or the .zip file is"));
        probe("plug:at", &r);
        ui.add_space(GAP);
        ui.horizontal_wrapped(|ui| {
            let b = primary(ui, !self.plug.busy && !self.plug.at.trim().is_empty(), if self.plug.busy { "Adding it" } else { "Add" });
            probe("plug:add", &b);
            if b.clicked() {
                let p = std::path::PathBuf::from(self.plug.at.trim().trim_matches('"'));
                (self.plug.busy, self.plug.said) = (true, String::new());
                self.op(Op::Plug, move |be| if p.is_absolute() && p.exists() { be.plugin_add(&p) } else { Err(format!("There is nothing at {}.", p.display())) });
            }
            let b = button(ui, true, "Choose a .zip file");
            probe("plug:file", &b);
            if b.clicked() && !self.no_picker() {
                self.op(Op::Plug, |_| Ok(json!({"picked": crate::media::pick_one(super::outside::open_window() as isize, "Choose a plugin")})));
            }
            let b = button(ui, true, "Choose a folder");
            probe("plug:folder", &b);
            if b.clicked() && !self.no_picker() {
                self.op(Op::Plug, |be| Ok(json!({"picked": crate::media::pick_folder(super::outside::open_window() as isize, "Choose a plugin's folder", &be.cfg.llm_root)})));
            }
        });
        for (t, c, k) in [(self.plug.error.clone(), BAD(), "plug:error"), (self.plug.said.clone(), OK(), "plug:said")] {
            if !t.is_empty() {
                ui.add_space(TIGHT);
                let r = ui.add(Label::new(RichText::new(t).font(sans(13.0)).color(c)).wrap());
                probe(k, &r);
            }
        }
        ui.add_space(APART);
        let Some(v) = self.plug.page.clone() else {
            muted(ui, "One moment", 13.0);
            return;
        };
        let l = v["list"].as_array().cloned().unwrap_or_default();
        if l.is_empty() {
            muted(ui, "There are none yet.", 13.0);
            return;
        }
        heading(ui, "Your plugins");
        ui.add_space(GAP);
        for p in &l {
            self.plug_row(ui, p);
            ui.add_space(GAP);
        }
        ui.add_space(PAD);
    }
    fn plug_row(&mut self, ui: &mut Ui, p: &Value) {
        let (id, name) = (str_of(p, "id").to_string(), str_of(p, "name").to_string());
        let r = egui::Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(egui::Margin::symmetric(PAD as i8, PAD as i8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = TIGHT;
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let sure = self.plug.sure.as_deref() == Some(&id);
                    let b = if sure { danger(ui, true, "Remove for good") } else { quiet(ui, |ui| button(ui, true, "Remove")) };
                    probe(&format!("plug:drop:{}", name), &b);
                    if b.on_hover_text("Delete Vabrik's copy and stop its hooks. Connectors you added stay.").clicked() {
                        self.plug.sure = if sure { None } else { Some(id.clone()) };
                        if sure {
                            let i = id.clone();
                            self.op(Op::Plug, move |be| be.plugin_drop(&i).map(|_| json!({})));
                        }
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let r = ui.add(Label::new(RichText::new(&name).font(bold(15.0)).color(TEXT())).truncate());
                        probe(&format!("plug:name:{}", name), &r);
                    });
                });
            });
            let by = [p["version"].as_str().map(|v| format!("Version {}", v)), p["by"].as_str().map(|b| format!("by {}", b))].into_iter().flatten().collect::<Vec<_>>().join(" ");
            for t in [by.as_str(), str_of(p, "about")] {
                if !t.is_empty() {
                    ui.add(Label::new(RichText::new(t).font(sans(13.0)).color(MUTED())).wrap());
                }
            }
            let names = |k: &str, sign: &str| p[k].as_array().into_iter().flatten().map(|x| format!("{}{}", sign, str_of(x, "name"))).collect::<Vec<_>>().join(", ");
            for (title, t) in [("Skills", names("skills", "$")), ("Commands", names("commands", "/"))] {
                if !t.is_empty() {
                    ui.add_space(TIGHT);
                    eyebrow(ui, title);
                    let r = ui.add(Label::new(RichText::new(t).font(sans(13.5)).color(TEXT())).wrap());
                    probe(&format!("plug:{}:{}", title.to_lowercase(), name), &r);
                }
            }
            let hooks = p["hooks"].as_array().cloned().unwrap_or_default();
            if !hooks.is_empty() {
                ui.add_space(TIGHT);
                eyebrow(ui, "Hooks");
            }
            for (n, h) in hooks.iter().enumerate() {
                let (when, on) = (h["when"].as_str().and_then(crate::hooks::moment).map(|m| m.1), h["there"] == json!(true));
                ui.add(Label::new(RichText::new(when.map_or(format!("{}: Vabrik has no such moment", str_of(h, "event")), String::from)).font(sans(13.5)).color(if when.is_some() { TEXT() } else { MUTED() })).wrap());
                code_block(ui, str_of(h, "cmd"), 90.0, &[]);
                if when.is_some() {
                    ui.horizontal(|ui| {
                        let b = button(ui, !on, if on { "It is on" } else { "Use this one" }).on_hover_text(if on { "Switch it off under Settings, Add-ons, Hooks" } else { "Run this command by itself at that moment, in every folder" });
                        probe(&format!("plug:hook:{}:{}", name, n), &b);
                        if b.clicked() {
                            let (i, k) = (id.clone(), str_of(h, "key").to_string());
                            self.op(Op::Plug, move |be| be.plugin_hook(&i, &k).map(|_| json!({})));
                        }
                    });
                }
            }
            let apps = p["apps"].as_array().cloned().unwrap_or_default();
            if !apps.is_empty() {
                ui.add_space(TIGHT);
                eyebrow(ui, "Connectors");
            }
            for a in &apps {
                let (n, url, on) = (str_of(a, "name").to_string(), a["url"].as_str().map(String::from), a["there"] == json!(true));
                ui.add(Label::new(RichText::new(&n).font(sans(13.5)).color(TEXT())).wrap());
                muted(ui, url.clone().unwrap_or_else(|| format!("It would start a program on this PC, which Vabrik cannot use yet: {}", str_of(a, "program"))), 12.5);
                if let Some(u) = url {
                    ui.horizontal(|ui| {
                        let b = button(ui, !on, if on { "Connected" } else { "Connect" }).on_hover_text(if on { "It stands under Settings, Add-ons, Connectors" } else { "Open Connectors with this address filled in" });
                        probe(&format!("plug:app:{}:{}", name, n), &b);
                        if b.clicked() {
                            self.connect_with(&n, &u);
                        }
                    });
                }
            }
            let other: Vec<&str> = p["other"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if !other.is_empty() {
                ui.add_space(TIGHT);
                muted(ui, format!("Vabrik does not use everything in it. Left out: {}.", other.join(", ")), 12.5);
            }
        });
        probe(&format!("plug:{}", name), &r.response);
    }
    /// for the look at every page (cleantest.rs)
    pub(super) fn ut_plug(&mut self, long: &str) {
        let s = |n: usize| (0..n).map(|i| json!({"name": format!("skill-number-{}", i)})).collect::<Vec<_>>();
        self.plug.page = Some(json!({"list": [
            {"id": "p1", "name": long, "version": "1.2.0", "by": "Somebody", "about": long, "skills": s(9), "commands": s(3), "other": ["subagents"],
             "hooks": [{"key": "a", "when": "files", "event": "PostToolUse", "cmd": long, "there": false}, {"key": "b", "event": "PreCompact", "cmd": "x"}],
             "apps": [{"name": "shop", "url": format!("https://example.com/{}", long.replace(' ', "-"))}, {"name": "own", "program": long}]},
            {"id": "p2", "name": "small", "skills": s(1), "commands": [], "hooks": [], "apps": [], "other": []}]}));
        self.plug.due = false;
        self.plug.error = long.into();
    }
}
