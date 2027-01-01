// "Run in the cloud" on a project's Git page (cloud.rs): the switch with its warning, the task, and what runs there. What says that a
// project may leave this PC is always in sight: a cloud on its row, a chip at its top, and the line on this card.
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::{dialog_frame, App, Op};
use crate::util::{ago, str_of};
use eframe::egui::{self, RichText};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

/// the whole chat of a run: what was asked, what it did, what it said
pub(super) fn chat_lines(ui: &mut egui::Ui, run: &Value) {
    // (the brief of a worker is Vabrik's and the architect's, not the owner's)
    let asks = if run["role"].is_string() { "Asked" } else { "You" };
    // (it stands there first and whole; its lines come back from there in pieces)
    let plain = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let brief = run["role"].as_str().map(|_| plain(str_of(run, "task")));
    if brief.is_some() {
        ui.add_space(TIGHT);
        eyebrow(ui, asks);
        ui.add(egui::Label::new(RichText::new(str_of(run, "task")).font(sans(13.0)).color(MUTED())).wrap());
    }
    for (i, x) in run["chat"].as_array().into_iter().flatten().enumerate() {
        if brief.as_ref().is_some_and(|b| b.contains(plain(str_of(x, "text")).trim_end_matches(['.', '\u{2026}']))) {
            continue;
        }
        match str_of(x, "who") {
            "you" => {
                ui.add_space(TIGHT);
                eyebrow(ui, asks);
                ui.add(egui::Label::new(RichText::new(str_of(x, "text")).font(sans(13.5)).color(TEXT())).wrap());
            }
            "claude" => {
                ui.add_space(TIGHT);
                eyebrow(ui, "Claude");
                ui.push_id(("cloudchat", str_of(run, "id"), i), |ui| super::markdown::md(ui, str_of(x, "text"), &[]));
            }
            _ => _ = ui.add(egui::Label::new(RichText::new(str_of(x, "text")).font(mono(12.0)).color(MUTED())).truncate()).on_hover_text(str_of(x, "text")),
        }
    }
}
/// so many letters of its last answer stand on the card
const LAST: usize = 700;
/// who gets it, in words
pub const WHO: &str = "Anthropic, the maker of Claude";
#[derive(Default)]
pub struct CloudUi {
    /// the warning is open for this project
    pub ask: Option<String>,
    /// by project: the task being written
    task: HashMap<String, String>,
    /// by run: a message being written
    say: HashMap<String, String>,
    /// the runs whose whole chat is shown
    all: std::collections::HashSet<String>,
    /// by project: what came of the last press (good or bad)
    pub note: HashMap<String, (String, bool)>,
}

impl App {
    pub(super) fn on_cloud(&mut self, pid: &str, what: &str, r: Result<Value, String>) {
        self.pj.busy.remove(pid);
        match r {
            Ok(v) if v["ask"].is_string() => {
                let what = super::Sure::Cloud { pid: pid.into(), task: str_of(&v, "task").into(), model: str_of(&v, "model").into() };
                self.confirm = Some(super::Confirm::Sure { text: str_of(&v, "ask").into(), yes: "Run without them".into(), what });
            }
            Ok(_) => {
                self.cloudui.task.retain(|k, _| what != "run" || k != pid);
                if what == "look" {
                    return;
                }
                if let Some(id) = what.strip_prefix("say:") {
                    self.cloudui.say.remove(id);
                }
                let t = match what {
                    "on" => "Tasks of this project can run in the cloud now.",
                    "off" => "Off. Nothing new of this project goes to the cloud. What was sent before cannot be called back, and what runs there goes on: you can end it on claude.ai/code.",
                    "run" => "It runs in the cloud now. You can turn this PC off.",
                    _ => "Sent.",
                };
                self.cloudui.note.insert(pid.into(), (t.into(), false));
            }
            Err(e) => _ = self.cloudui.note.insert(pid.into(), (e, true)),
        }
    }
    fn cloud_do(&mut self, pid: &str, what: String, f: impl FnOnce(Arc<crate::core::Shared>) -> Result<Value, String> + Send + 'static) {
        self.pj.busy.insert(pid.into());
        self.cloudui.note.remove(pid);
        self.op(Op::Proj(POp::Cloud { pid: pid.into(), what }), move |be| f(be.clone()));
    }
    /// yes: it runs there without the files that are only here
    pub(super) fn cloud_without(&mut self, pid: &str, task: String, model: String) {
        let p2 = pid.to_string();
        self.cloud_do(pid, "run".into(), move |be| be.cloud_run_without(&p2, &task, &model));
    }
    /// a task from the box of a new chat
    pub(super) fn cloud_send(&mut self, pid: &str, task: String, model: String) {
        self.cloudui.task.insert(pid.into(), task.clone());
        let p2 = pid.to_string();
        self.cloud_do(pid, "run".into(), move |be| be.cloud_run(&p2, &task, &model));
    }
    /// the card on the project's page
    pub(super) fn cloud_show(&mut self, pid: &str) {
        self.select(pid);
        self.open_tab(pid, super::projui::Tab::Git);
        self.scroll_probe = Some("cloud:card".into());
    }
    pub(super) fn cloud_card(&mut self, ui: &mut egui::Ui, p: &Value) {
        let pid = str_of(p, "id").to_string();
        let (busy, on) = (self.pj.busy.contains(&pid), p["away"].is_string());
        let local = p["boundary"]["mode"] != json!("cloud-ok") || !p["boundary"]["providers"].as_array().is_some_and(|a| a.contains(&json!("claude")));
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                heading(ui, "Run in the cloud");
                if on {
                    chip(ui, "may leave this PC", Some(WARN()));
                }
            });
            if p["forcedLocal"] == json!(true) {
                muted(ui, "This project is locked to this PC, so nothing of it runs in the cloud.", 12.5);
                return;
            }
            muted(ui, "Claude works on a task on its maker's computers, also while this PC is off. The work comes back as a branch on GitHub, and waits here until you apply it.", 12.5);
            if local {
                muted(ui, "This project does not allow Claude's models. You can change that under Permissions, \"Where may its text go?\".", 12.5);
                return;
            }
            if !on {
                ui.add_space(TIGHT);
                let b = button(ui, !busy, "Turn on for this project");
                probe("cloud:on", &b);
                if b.clicked() {
                    self.cloudui.ask = Some(pid.clone());
                }
            } else {
                ui.add_space(TIGHT);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(ic::CLOUD).font(icons(13.0)).color(WARN()));
                    let l = ui.add(egui::Label::new(RichText::new(format!("This project does not stay on this PC: tasks you start here go to {}.", WHO)).font(sans(13.0)).color(TEXT())).wrap());
                    probe("cloud:mark", &l);
                });
                ui.add_space(TIGHT);
                let t = self.cloudui.task.entry(pid.clone()).or_default();
                let te = ui.add(egui::TextEdit::multiline(t).desired_rows(3).desired_width(f32::INFINITY).font(sans(13.5)).char_limit(8000).hint_text("What Claude should do there"));
                probe("cloud:task", &te);
                let ready = !t.trim().is_empty();
                let task = t.trim().to_string();
                ui.horizontal(|ui| {
                    let b = primary(ui, ready && !busy, if busy { "Starting" } else { "Run in the cloud" });
                    probe("cloud:run", &b);
                    if b.clicked() {
                        let p2 = pid.clone();
                        self.cloud_do(&pid, "run".into(), move |be| be.cloud_run(&p2, &task, ""));
                    }
                    // (also while one is starting: it ends that)
                    let b = button(ui, true, "Keep on this PC again");
                    probe("cloud:off", &b);
                    if b.on_hover_text("No new tasks go to the cloud. What was sent before cannot be called back, and what runs there goes on").clicked() {
                        let p2 = pid.clone();
                        self.cloud_do(&pid, "off".into(), move |be| be.cloud_set(&p2, false));
                    }
                });
            }
            if let Some((t, bad)) = self.cloudui.note.get(&pid) {
                let l = ui.add(egui::Label::new(RichText::new(t).font(sans(12.5)).color(if *bad { BAD() } else { OK() })).wrap());
                probe("cloud:note", &l);
            }
            for run in p["cloud"]["runs"].as_array().cloned().unwrap_or_default().iter().take(12) {
                ui.add_space(GAP);
                self.cloud_run_row(ui, &pid, run, on && !busy);
            }
        });
        probe("cloudcard", &r.response);
        if self.scroll_probe.as_deref() == Some("cloud:card") {
            self.scroll_probe = None;
            r.response.scroll_to_me(Some(egui::Align::Min));
        }
    }
    fn cloud_run_row(&mut self, ui: &mut egui::Ui, pid: &str, run: &Value, may: bool) {
        let id = str_of(run, "id").to_string();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(ic::CLOUD).font(icons(12.0)).color(ACCENT()));
            let l = ui.add(egui::Label::new(RichText::new(str_of(run, "title")).font(sans(13.5)).color(TEXT())).truncate());
            probe(&format!("cloudrun:{}", id), &l.on_hover_text(str_of(run, "task")));
            muted(ui, format!("sent {}, from the branch {}", ago(run["at"].as_u64().unwrap_or(0)), str_of(run, "branch")), 12.0);
        });
        let chat = run["chat"].as_array().cloned().unwrap_or_default();
        let whole = self.cloudui.all.contains(&id);
        if let Some(role) = run["role"].as_str() {
            muted(ui, format!("A task of the role \"{}\", sent by the architect.", role), 12.0);
        }
        // how it stands, in one line
        ui.horizontal_wrapped(|ui| {
            let rests = run["state"] == json!("rests");
            chip(ui, if rests { "has answered" } else { "at work" }, Some(if rests { OK() } else { ACCENT() }));
            let t = match run["looked"].as_u64() {
                Some(t) => format!("last look {}", ago(t)),
                None => "Its first answer shows here in a minute or two.".into(),
            };
            let l = ui.label(RichText::new(t).font(sans(12.0)).color(MUTED()));
            probe(&format!("cloudstate:{}", id), &l);
        });
        if let Some(why) = run["why"].as_str() {
            ui.add(egui::Label::new(RichText::new(format!("The last look did not work: {}", why)).font(sans(12.0)).color(WARN())).wrap());
        }
        if whole {
            chat_lines(ui, run);
        } else if let Some(x) = chat.iter().rev().find(|x| x["who"] == json!("claude")) {
            // (the last thing it said, as far as it goes on a card)
            let t = str_of(x, "text");
            let part: String = t.chars().take(LAST).collect();
            let more = part.len() < t.len();
            let r = ui.push_id(("cloudlast", &id), |ui| super::markdown::md(ui, &if more { format!("{}\u{2026}", part.trim_end()) } else { part }, &[]));
            probe(&format!("cloudlast:{}", id), &r.response);
        }
        self.cloud_work(ui, pid, run);
        // (what was sent and has not come back in the chat yet)
        for s in run["said"].as_array().into_iter().flatten().filter(|s| !chat.iter().any(|x| x["who"] == json!("you") && str_of(x, "text") == str_of(s, "text").trim())) {
            muted(ui, format!("You: {}", crate::projects::one_line(str_of(s, "text"), 160)), 12.0);
        }
        ui.horizontal_wrapped(|ui| {
            if !chat.is_empty() {
                let b = button(ui, true, if whole { "Show less" } else { "Show the whole chat" });
                probe(&format!("cloudall:{}", id), &b);
                if b.clicked() && !self.cloudui.all.remove(&id) {
                    self.cloudui.all.insert(id.clone());
                }
            }
            let b = button(ui, may, "Look now").on_hover_text("Fetches what it said and did since the last look. Vabrik also looks by itself: every minute while it works");
            probe(&format!("cloudlook:{}", id), &b);
            if b.clicked() {
                let (p2, i2) = (pid.to_string(), id.clone());
                self.cloud_do(pid, "look".into(), move |be| be.cloud_look(&p2, &i2));
            }
            let b = button(ui, true, "Open on claude.ai").on_hover_text("What it did and said, in your browser");
            probe(&format!("cloudopen:{}", id), &b);
            if b.clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(str_of(run, "url")));
            }
            let open = self.cloudui.say.contains_key(&id);
            let b = button(ui, may, if open { "Never mind" } else { "Write to it" });
            probe(&format!("cloudsay:{}", id), &b);
            if b.clicked() {
                if open {
                    self.cloudui.say.remove(&id);
                } else {
                    self.cloudui.say.insert(id.clone(), String::new());
                }
            }
        });
        if let Some(t) = self.cloudui.say.get_mut(&id) {
            let te = ui.add(egui::TextEdit::multiline(t).desired_rows(2).desired_width(f32::INFINITY).font(sans(13.0)).char_limit(8000).hint_text("Its answer shows here after a minute or two"));
            probe(&format!("cloudwords:{}", id), &te);
            let words = t.trim().to_string();
            let b = primary(ui, may && !words.is_empty(), "Send");
            probe(&format!("cloudsend:{}", id), &b);
            if b.clicked() {
                let (p2, i2) = (pid.to_string(), id.clone());
                self.cloud_do(pid, format!("say:{}", id), move |be| be.cloud_say(&p2, &i2, &words));
            }
        }
    }
    /// what the run changed: how it stands, and the page with the changes, where it is applied or thrown away
    fn cloud_work(&mut self, ui: &mut egui::Ui, pid: &str, run: &Value) {
        let Some((how, why)) = self.proj(pid).and_then(|p| crate::cloud::work_stands(p, run)).map(|(h, w)| (h, w.to_string())) else { return };
        let files = plural(run["piece"]["files"].as_u64().unwrap_or(0) as usize, "file");
        let (t, col) = match how {
            "applied" => (format!("Its work is in your folder ({}).", files), OK()),
            "discarded" => ("You threw its work away. The branch on GitHub is still there.".to_string(), MUTED()),
            "sent" => (format!("Its work is in a pull request ({}).", files), OK()),
            "testing" => (format!("It changed {}. Vabrik puts them together with your folder and tests them now.", files), TEXT()),
            "failed" => (format!("It changed {}, but they do not go into your folder as it is now: {}", files, why), WARN()),
            _ => (format!("It changed {}. Your folder stays as it is until you apply them.", files), TEXT()),
        };
        let id = str_of(run, "id");
        ui.add_space(TIGHT);
        let l = ui.add(egui::Label::new(RichText::new(t).font(sans(13.0)).color(col)).wrap());
        probe(&format!("cloudwork:{}", id), &l);
        if how != "discarded" {
            let b = if how == "ready" { primary(ui, true, "Show the changes") } else { button(ui, true, "Show the changes") };
            probe(&format!("cloudwork:open:{}", id), &b);
            if b.clicked() {
                self.select(str_of(&run["piece"], "sub"));
            }
        }
        ui.add_space(TIGHT);
    }
    /// the warning before the first time: what it ends, who gets what, how it is turned back
    pub(super) fn cloud_dialog(&mut self, ctx: &egui::Context) {
        let Some(pid) = self.cloudui.ask.clone() else { return };
        let name = self.proj(&pid).map(|p| str_of(p, "name").to_string()).unwrap_or_default();
        let mut choice = None;
        let r = egui::Modal::new(egui::Id::new("cloud-on")).backdrop_color(dim(150)).frame(dialog_frame()).show(ctx, |ui| {
            ui.set_max_width(460.0);
            notice(ui, "warn", Some(&format!("{}.", crate::cloud::WARNS)), &format!("{} gets the files of \"{}\" from GitHub and the words of every task you send, and works with them on its computers.", WHO, name), &[]);
            ui.add_space(GAP);
            let when = match self.nocode {
                true => "Nothing is sent now. A task goes when you press \"Run in the cloud\", and the team may send one of its tasks there by itself.",
                false => "Nothing is sent now. A task goes when you press \"Run in the cloud\", or when you give a role of the team places there (on the Team page).",
            };
            for t in [when, "What was sent cannot be called back, but you can turn this off again on the same page.", "Runs count toward the limits of your Claude plan.", "Your other projects are not changed."] {
                ui.add(egui::Label::new(RichText::new(t).font(sans(13.5)).color(TEXT())).wrap());
            }
            ui.add_space(PAD);
            ui.horizontal(|ui| {
                let y = danger(ui, true, "Turn on for this project");
                probe("cloudask:yes", &y);
                if y.clicked() {
                    choice = Some(true);
                }
                let n = button(ui, true, "Keep it on this PC");
                probe("cloudask:no", &n);
                if n.clicked() {
                    choice = Some(false);
                }
            });
        });
        if r.should_close() && choice.is_none() {
            choice = Some(false);
        }
        if let Some(yes) = choice {
            self.cloudui.ask = None;
            if yes {
                let p2 = pid.clone();
                self.cloud_do(&pid, "on".into(), move |be| be.cloud_set(&p2, true));
            }
        }
    }
}
