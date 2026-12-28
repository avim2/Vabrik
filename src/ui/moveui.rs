// "Move to another PC", at the end of the Setup page (move_pc.rs does the work): save one settings file here, load it on
// the new PC. A loaded file is shown first, in plain words; nothing changes before "Use these".
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{js_string, str_of};
use eframe::egui::{self, RichText, TextEdit};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MOp {
    Save,
    Find,
    Read,
    Use,
    Show,
}

#[derive(Default)]
pub struct MoveUi {
    /// the row for a file to load is open
    load: bool,
    pub path: String,
    busy: bool,
    msg: Option<(String, bool)>,
    /// what was saved: {path, left}
    saved: Option<Value>,
    /// what is in the file that was read (settings_file_read)
    pub got: Option<Value>,
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
fn joined(v: &Value) -> String {
    list(v).iter().map(js_string).collect::<Vec<_>>().join(", ")
}
fn text(ui: &mut egui::Ui, t: impl Into<String>, col: egui::Color32) {
    ui.add(egui::Label::new(RichText::new(t.into()).font(sans(13.0)).color(col)).wrap());
}
fn title(ui: &mut egui::Ui, t: &str) {
    ui.add_space(TIGHT);
    ui.label(RichText::new(t).font(bold(13.0)).color(TEXT()));
}
fn left_out(ui: &mut egui::Ui, l: &Value, what: &str) {
    if list(l).is_empty() {
        return;
    }
    title(ui, what);
    for x in list(l) {
        muted(ui, js_string(x), 12.5);
    }
}
/// a name with a small tag after it
fn named(ui: &mut egui::Ui, name: &str, tag: Option<(&str, bool)>) {
    ui.horizontal_wrapped(|ui| {
        text(ui, name, TEXT());
        if let Some((t, good)) = tag {
            chip(ui, t, good.then(OK));
        }
    });
}
/// the texts of a team or the word lists, folded: they are what a model reads, or what the voice says
fn read_all(ui: &mut egui::Ui, id: (&str, usize), head: &str, t: &str) {
    if !t.is_empty() {
        egui::CollapsingHeader::new(RichText::new(head).font(sans(12.5)).color(MUTED())).id_salt(("move", id)).show(ui, |ui| text(ui, t, TEXT()));
    }
}

/// what is in the file
fn shown(ui: &mut egui::Ui, v: &Value) {
    let day = str_of(v, "saved");
    ui.label(RichText::new(if day.is_empty() { "In this file".to_string() } else { format!("In this file, saved {}", day) }).font(bold(14.0)).color(TEXT()));
    let same = Some(("already here", true));
    for (i, s) in list(&v["settings"]).iter().enumerate() {
        title(ui, str_of(s, "what"));
        named(ui, str_of(s, "line"), if s["same"] == json!(true) { same } else { None });
        read_all(ui, ("words", i), "Its word lists", str_of(s, "told"));
    }
    for (i, t) in list(&v["teams"]).iter().enumerate() {
        title(ui, &format!("{}: {}", str_of(t, "kind"), str_of(t, "name")));
        match t["as"].as_str() {
            None => named(ui, str_of(t, "line"), same),
            Some(n) => {
                if n != str_of(t, "name") {
                    text(ui, format!("There is one with that name here, which stays. This one comes in as \"{}\".", n), TEXT());
                }
                text(ui, str_of(t, "line"), TEXT());
            }
        }
        if !str_of(t, "goes").is_empty() {
            muted(ui, str_of(t, "goes"), 12.5);
        }
        if !list(&t["needs"]).is_empty() {
            text(ui, format!("Not on this PC: {}. Set it up above first, then load this file again, or pick another model for the role.", joined(&t["needs"])), WARN());
        }
        read_all(ui, ("team", i), "What it tells the models", str_of(t, "told"));
    }
    if !list(&v["models"]).is_empty() {
        title(ui, "Models the other PC had");
        muted(ui, "Nothing is downloaded. Pick models for this PC above, as usual.", 12.5);
        for m in list(&v["models"]) {
            let here = m["here"] == json!(true);
            named(ui, str_of(m, "label"), Some((if here { "on this PC" } else { "not on this PC" }, here)));
            let used = if list(&m["usedAs"]).is_empty() { String::new() } else { format!(". Used as {}", joined(&m["usedAs"])) };
            let from = if str_of(m, "repo").is_empty() { String::new() } else { format!(" from {} on Hugging Face", str_of(m, "repo")) };
            muted(ui, format!("{}{}{}", str_of(m, "file"), from, used), 12.5);
        }
    }
    left_out(ui, &v["left"], "Left out, because a settings file does not bring it");
}

/// the section; what was clicked
fn draw(ui: &mut egui::Ui, m: &mut MoveUi) -> Option<MOp> {
    let mut act = None;
    let idle = !m.busy;
    section(ui, "Move to another PC", "The file holds the look, your choices on the Updates page, how the voice sounds, your team templates and playbooks, and the names of the models you use. It is plain text you can read. A playbook comes without its rules, policies and test command, and no role comes with the right to run commands: you give those again on the new PC.");
    muted(ui, "Save your settings to one file here, then load that file on the new PC.", 13.0);
    muted(ui, "Sign-ins, keys, rules and policies are not in the file. Set them up again on the new PC.", 13.0);
    ui.add_space(TIGHT);
    ui.horizontal(|ui| {
        for (op, key, t) in [(MOp::Save, "move:save", "Save settings file"), (MOp::Find, "move:load", "Load settings file")] {
            let b = button(ui, idle, t);
            probe(key, &b);
            if b.clicked() {
                act = Some(op);
            }
        }
    });
    if let Some((t, bad)) = &m.msg {
        ui.add_space(TIGHT);
        let r = ui.scope(|ui| notice(ui, if *bad { "error" } else { "info" }, None, t, &[])).response;
        probe("move:msg", &r);
    }
    if let Some(s) = &m.saved {
        ui.add_space(TIGHT);
        text(ui, format!("Saved as {}", str_of(s, "path")), TEXT());
        let b = button(ui, idle, "Show in Explorer");
        probe("move:show", &b);
        if b.clicked() {
            act = Some(MOp::Show);
        }
        left_out(ui, &s["left"], "Left out of the file, because it belongs to this PC");
    }
    if !m.load {
        return act;
    }
    ui.add_space(GAP);
    ui.horizontal(|ui| {
        let r = ui.add(TextEdit::singleline(&mut m.path).font(mono(12.0)).desired_width((ui.available_width() - 170.0).max(120.0)).hint_text("the settings file: D:\\Vabrik settings.json"));
        probe("move:path", &r);
        let b = button(ui, idle && !m.path.trim().is_empty(), "Show what is in it");
        probe("move:read", &b);
        if b.clicked() {
            act = Some(MOp::Read);
        }
    });
    if let Some(v) = &m.got {
        ui.add_space(GAP);
        let mut close = false;
        card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            shown(ui, v);
            ui.add_space(GAP);
            let new = v["new"] == json!(true);
            if !new {
                muted(ui, "There is nothing in this file that is not here already.", 12.5);
            }
            ui.horizontal(|ui| {
                let b = primary(ui, idle && new, "Use these");
                probe("move:use", &b);
                if b.clicked() {
                    act = Some(MOp::Use);
                }
                let b = button(ui, idle, "Cancel");
                probe("move:cancel", &b);
                close = b.clicked();
            });
        });
        if close {
            m.got = None;
            m.load = false;
        }
    }
    act
}

impl App {
    pub(super) fn move_section(&mut self, ui: &mut egui::Ui) {
        ui.add_space(WIDE);
        let Some(op) = draw(ui, &mut self.pj.mv) else { return };
        let m = &mut self.pj.mv;
        m.busy = true;
        m.msg = None;
        if op != MOp::Show {
            m.saved = None;
        }
        // a new look at a file, or none: what an earlier one held is gone
        let plan = if op == MOp::Use { m.got.as_ref().map(|g| g["plan"].clone()).unwrap_or_default() } else { Value::Null };
        if op != MOp::Use {
            m.got = None;
        }
        let path = m.path.clone();
        let at = m.saved.as_ref().map(|s| str_of(s, "path").to_string()).unwrap_or_default();
        self.op(Op::Proj(POp::Move(op)), move |be| match op {
            MOp::Save => be.settings_file_save(),
            MOp::Find => be.settings_file_find(),
            MOp::Read => be.settings_file_read(&path),
            MOp::Use => be.settings_file_use(&plan),
            MOp::Show => be.settings_file_show(&at),
        });
    }

    pub(super) fn on_move_op(&mut self, op: MOp, r: Result<Value, String>) {
        let m = &mut self.pj.mv;
        m.busy = false;
        match (op, r) {
            (MOp::Save, Ok(v)) => {
                m.load = false;
                m.saved = Some(v);
            }
            (MOp::Find, r) => {
                m.load = true;
                // the newest settings file in Documents, unless the owner already gave one
                if let (true, Some(p)) = (m.path.trim().is_empty(), r.ok().and_then(|v| v["path"].as_str().map(String::from))) {
                    m.path = p;
                }
            }
            (MOp::Read, Ok(v)) => m.got = Some(v),
            (MOp::Use, r) => {
                // some of it may be in even when something failed
                match r {
                    Ok(v) => {
                        let bad: Vec<String> = list(&v["bad"]).iter().map(js_string).collect();
                        let mut t = if list(&v["did"]).is_empty() { "Everything in the file was already here.".to_string() } else { format!("Now on this PC: {}.", joined(&v["did"])) };
                        if !bad.is_empty() {
                            t += &format!("\nNot taken: {}", bad.join("\n"));
                        }
                        m.msg = Some((t, !bad.is_empty()));
                        m.got = None;
                        m.load = false;
                    }
                    Err(e) => m.msg = Some((e, true)),
                }
                let l = super::look::Look::load(&self.be.cfg.state_dir);
                let ctx = self.ctx.clone();
                self.look_set(&ctx, l);
                #[cfg(feature = "voice")]
                self.voice_reload();
            }
            (MOp::Show, Ok(_)) => {}
            (_, Err(e)) => m.msg = Some((e, true)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// draws the section as it is after a click, and gives the width of every button
    fn widths(m: &mut MoveUi) -> Vec<(String, f32)> {
        let ctx = egui::Context::default();
        setup(&ctx);
        ctx.enable_accesskit();
        let mut out = vec![];
        for i in 0..3 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 2000.0))), time: Some(i as f64), ..Default::default() };
            let o = ctx.run_ui(input, |ui| {
                assert!(draw(ui, m).is_none(), "something ran without a click");
            });
            let tree = o.platform_output.accesskit_update.expect("the section says what is on it");
            out = tree.nodes.iter().filter(|(_, n)| n.role() == egui::accesskit::Role::Button).filter_map(|(_, n)| Some((n.label().unwrap_or("").to_string(), n.bounds().map(|b| b.width() as f32)?))).collect();
        }
        out
    }

    #[test]
    fn the_section_draws_with_buttons_sized_to_their_text() {
        let mut m = MoveUi::default();
        let b = widths(&mut m);
        assert_eq!(b.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["Save settings file", "Load settings file"]);
        // everything at once: saved, a message, a file with one of each
        m = MoveUi {
            load: true,
            path: "D:\\x.json".into(),
            msg: Some(("Not loaded.".into(), true)),
            saved: Some(json!({"path": "D:\\Documents\\Vabrik settings.json", "left": ["A thing."]})),
            got: Some(json!({"saved": "2026-12-23", "new": true, "settings": [{"what": "Voice", "line": "The Clear voice", "same": true, "told": "a = b"}],
                "teams": [{"kind": "Playbook", "name": "Mine", "as": "Mine (2)", "line": "Coder: Qwen, reads only", "goes": "A project set up from it stays on this PC.", "needs": ["Qwen"], "told": "Step 1: x"}, {"kind": "Team template", "name": "T", "as": null, "line": "x", "needs": []}],
                "models": [{"label": "Qwen", "file": "q.gguf", "repo": "a/b", "usedAs": ["coder"], "here": false}, {"label": "Two", "file": "t.gguf", "usedAs": [], "here": true}], "left": ["\"keys\" is nothing a settings file brings."]})),
            ..Default::default()
        };
        let b = widths(&mut m);
        for t in ["Save settings file", "Load settings file", "Show in Explorer", "Show what is in it", "Use these", "Cancel"] {
            assert!(b.iter().any(|x| x.0 == t && x.1 > 20.0 && x.1 < 170.0), "{}: {:?}", t, b);
        }
    }
}
