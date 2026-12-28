// The Updates page's list of local models with the engine each one runs on, and trying another engine that is on this PC.
// updates\updates.py does the work (`engine`, `engine-use`, `engine-keep`): a pick only starts a test, the card changes when
// the owner presses Use it, and Undo puts it back.
use super::theme::*;
use super::uitest::probe;
use super::updatesui::list;
use super::App;
use crate::util::str_of;
use eframe::egui::{self, Align, Color32, Layout, RichText};
use serde_json::{json, Value};

/// a button under a try: its name in tests, its words, what the updater is asked
type Step = (&'static str, &'static str, &'static str);
/// how a try stands, and what the owner can do about it. `runs`: it is being tested right now
fn steps(status: &str, runs: bool) -> (&'static str, Option<Color32>, &'static [Step]) {
    const KEEP: Step = ("keep", "Keep the current one", "engine-keep");
    match status {
        "testing" if runs => ("testing", Some(ACCENT()), &[]),
        "testing" | "waits" => ("not finished", Some(WARN()), &[("go", "Go on", "engine"), KEEP]),
        "ready" => ("tested", Some(OK()), &[("use", "Use it", "engine-use"), KEEP]),
        "bad" => ("did not pass", Some(BAD()), &[("ok", "OK", "engine-keep")]),
        "used" => ("changed", Some(OK()), &[("undo", "Undo", "rollback")]),
        _ => ("", None, &[]),
    }
}
/// what is said about a try, one line each
fn told(t: &Value, runs: bool) -> Vec<String> {
    let (name, why) = (str_of(t, "name"), str_of(t, "why"));
    let names = |k: &str| list(&t[k]).iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
    let mut l: Vec<String> = match str_of(t, "status") {
        "testing" if runs => vec![format!("Being tried on {}. Nothing changes until you say so.", name)],
        "testing" | "waits" if why.is_empty() => vec![format!("The test on {} is not finished.", name)],
        "testing" | "waits" => vec![format!("The test on {} is not finished: {}.", name, why)],
        "ready" => list(&t["lines"]).iter().filter_map(Value::as_str).chain([str_of(t, "verdict")]).map(String::from).collect(),
        "used" => vec![format!("Uses {} from its next start.", name)],
        _ => vec![why.to_string()],
    };
    if matches!(str_of(t, "status"), "ready" | "used") {
        let (out, back) = (names("dropped"), names("back"));
        if !out.is_empty() {
            l.push(format!("Left out for {}, which does not know them: {}.", name, out));
        }
        if !back.is_empty() {
            l.push(format!("Put back for {}: {}.", name, back));
        }
    }
    l.retain(|x| !x.is_empty());
    l
}

impl App {
    /// `v`: the updater's "engines"
    pub(super) fn engines_section(&mut self, ui: &mut egui::Ui, v: &Value) {
        let cards = list(&v["cards"]);
        if cards.is_empty() {
            return;
        }
        section(ui, "Engine of each model", "The engine is the program that runs a model. There is one made for each maker of graphics cards, one that works on any card, and one for the processor alone. Pick another one that is on this PC and the model is tried on it: it has to start and answer right, then speed and memory are measured on both. Nothing changes until you press Use it. A newer version of the kind you picked may replace it after its own test, never another kind.");
        ui.add_space(TIGHT);
        let job = self.pj.upd.job.clone();
        let idle = !self.pj.upd.busy && !job.is_object();
        let scanned = v["scanned"] == json!(true);
        if !scanned && idle {
            // which engines fit is not known before this PC was looked at once
            self.setup_once("scan".into(), &["scan"], "Looking at this PC");
        }
        for c in cards {
            let (id, label, build, t) = (str_of(c, "id"), str_of(c, "label"), str_of(c, "build"), &c["try"]);
            let runs = job.is_object() && [str_of(&job, "text"), str_of(&job, "what")].iter().any(|x| x.starts_with(&format!("Testing {}", label)));
            let (state, col, can) = steps(str_of(t, "status"), runs);
            // what the owner asked for: the tool's words, needs the card, what the page says meanwhile
            let mut go: Option<(Vec<String>, bool, String)> = None;
            let r = card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        ui.add_enabled_ui(idle && scanned, |ui| {
                            let r = combo(("engine", id)).selected_text("Try another engine").width(140.0).show_ui(ui, |ui| {
                                for o in list(&v["options"]) {
                                    let (b, n) = (str_of(o, "build"), str_of(o, "name"));
                                    let is = b == build;
                                    let x = ui.selectable_label(is, if is { format!("{}, in use", n) } else { n.to_string() });
                                    probe(&format!("engopt:{}:{}", id, b), &x);
                                    if x.clicked() && !is {
                                        go = Some((vec!["engine".into(), id.into(), b.into()], true, format!("Testing {} on {}", label, n)));
                                    }
                                }
                                for n in list(&v["none"]).iter().filter_map(Value::as_str) {
                                    let x = muted(ui, format!("{}: not installed", n), 12.5);
                                    probe(&format!("engnone:{}:{}", id, n), &x);
                                }
                            });
                            probe(&format!("engpick:{}", id), &r.response);
                            r.response.on_hover_text("It is tried first, which takes some minutes and needs the whole graphics card");
                        });
                        if !state.is_empty() {
                            chip(ui, state, col);
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(label).font(display(15.0)).color(TEXT())).truncate());
                        });
                    });
                });
                if c["here"] == json!(true) {
                    muted(ui, format!("Runs on {}{}", str_of(c, "name"), if c["picked"] == json!(true) { ", picked by you" } else { "" }), 12.5);
                } else {
                    ui.label(RichText::new(format!("Runs on {}, which is no longer on this PC", str_of(c, "name"))).font(sans(12.5)).color(WARN()));
                }
                let l = told(t, runs);
                if l.is_empty() {
                    return;
                }
                ui.add_space(TIGHT);
                for x in l {
                    ui.add(egui::Label::new(RichText::new(x).font(sans(13.0)).color(TEXT())).wrap());
                }
                if can.is_empty() {
                    return;
                }
                ui.add_space(TIGHT);
                ui.horizontal(|ui| {
                    for (k, words, cmd) in can {
                        let b = if matches!(*k, "use" | "go") { primary(ui, idle, words) } else { button(ui, idle, words) };
                        probe(&format!("eng{}:{}", k, id), &b);
                        if b.clicked() {
                            let name = str_of(t, "name");
                            go = Some(match *cmd {
                                "engine" => (vec![cmd.to_string(), id.into(), str_of(t, "build").into()], true, format!("Testing {} on {}", label, name)),
                                "rollback" => (vec![cmd.to_string(), t["n"].to_string()], false, "Putting the engine from before back".into()),
                                _ => (vec![cmd.to_string(), id.into()], false, format!("Changing the engine of {}", label)),
                            });
                        }
                    }
                });
            });
            probe(&format!("eng:{}", id), &r.response);
            ui.add_space(TIGHT);
            if let Some((a, trial, what)) = go {
                self.updates_go(&a.iter().map(String::as_str).collect::<Vec<_>>(), trial, what);
            }
        }
        ui.add_space(GAP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &str, runs: bool) -> Vec<&'static str> {
        steps(s, runs).2.iter().map(|x| x.0).collect()
    }
    #[test]
    fn a_try_offers_only_what_applies() {
        assert_eq!(names("ready", false), ["use", "keep"]);
        assert_eq!(names("testing", true), [""; 0]);
        assert_eq!(names("testing", false), ["go", "keep"]);
        assert_eq!(names("waits", false), ["go", "keep"]);
        assert_eq!(names("used", false), ["undo"]);
        // one that did not work can never be switched to
        assert_eq!(names("bad", false), ["ok"]);
        assert_eq!(names("", false), [""; 0]);
    }
    #[test]
    fn a_try_is_told_in_plain_lines() {
        let mut t = json!({"status": "ready", "name": "Vulkan, b2", "lines": ["AMD ROCm, b1: writes", "Vulkan, b2: writes"], "verdict": "Vulkan, b2 is about as fast.", "dropped": ["--odd", "A_B"], "back": null});
        assert_eq!(told(&t, false), ["AMD ROCm, b1: writes", "Vulkan, b2: writes", "Vulkan, b2 is about as fast.", "Left out for Vulkan, b2, which does not know them: --odd, A_B."]);
        t["status"] = json!("used");
        assert_eq!(told(&t, false)[0], "Uses Vulkan, b2 from its next start.");
        assert_eq!(told(&json!({"status": "bad", "name": "x", "why": "It does not start."}), false), ["It does not start."]);
        assert_eq!(told(&json!({"status": "waits", "name": "x", "why": "a model is running"}), false), ["The test on x is not finished: a model is running."]);
        assert_eq!(told(&json!({"status": "testing", "name": "x"}), false), ["The test on x is not finished."]);
        assert!(told(&Value::Null, false).is_empty());
    }
}
