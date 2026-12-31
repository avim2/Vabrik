// The exams on the Updates page (exam.rs): which model did how many of the ten jobs right, and starting one.
use super::projui::POp;
use super::theme::*;
use super::uitest::probe;
use super::updatesui::{Row, UOp, list, row};
use super::{App, Op};
use crate::util::{ago, str_of};
use eframe::egui;
use serde_json::{Value, json};

/// so many stand there at once
const FEW: usize = 5;

impl App {
    pub(super) fn exams_load(&mut self) {
        self.op(Op::Proj(POp::Upd(UOp::Exam)), |be| Ok(be.exam_view()));
    }
    pub(super) fn on_exam_event(&mut self, ev: &Value) {
        if let Some(t) = ev["text"].as_str() {
            self.toast_good = t.to_string();
            self.toast = Some((t.to_string(), self.now() + 8.0));
        }
        if self.pj.upd.open {
            self.exams_load();
        }
    }
    pub(super) fn exams_part(&mut self, ui: &mut egui::Ui) {
        section(ui, "Exams", "Ten small jobs with made-up files that Vabrik can check by itself: a bug, a page, a long log, a wrong change and more. Each is done with little thinking first; what was wrong is tried once more with much. The result stays on this PC, and Vabrik goes by it when it chooses a model for you.");
        ui.add_space(TIGHT);
        let v = self.pj.upd.exam.clone();
        let run = &v["run"];
        if let Some(e) = v["error"].as_str().filter(|_| !run.is_object()) {
            let r = ui.scope(|ui| notice(ui, "error", None, e, &[])).response;
            probe("exam:error", &r);
        }
        if run.is_object() {
            let (done, of) = (run["done"].as_u64().unwrap_or(0), run["of"].as_u64().unwrap_or(0));
            let note = if run["stop"] == json!(true) {
                "Stopping...".to_string()
            } else {
                format!("{} of {} jobs done, {}", done, of, if run["step"] == json!("high") { "the wrong ones once more with much thinking" } else { "with little thinking" })
            };
            row(ui, &Row { key: "exam".into(), name: &format!("Exam of {}", str_of(run, "label")), note, why: "", status: "testing" }, |ui| {
                let b = button(ui, run["stop"] != json!(true), "Stop");
                probe("exam:stop", &b);
                if b.clicked() {
                    self.op(Op::Proj(POp::Upd(UOp::Exam)), |be| Ok(be.exam_stop()));
                }
            });
        }
        let all = list(&v["list"]);
        let few = all.iter().filter(|m| m["line"].is_string() || m["new"] == json!(true)).count().max(FEW);
        let shown = if self.pj.upd.exam_all { all.len() } else { few.min(all.len()) };
        for m in &all[..shown] {
            let (key, label) = (str_of(m, "key").to_string(), str_of(m, "label"));
            let had = m["line"].is_string();
            let mut note = if had { format!("{}. {}", str_of(m, "line"), str_of(m, "more")) } else { "No exam yet.".to_string() };
            if let Some(at) = m["at"].as_u64() {
                note.push_str(&format!(" {}.", if m["old"] == json!(true) { "From an earlier set of jobs".to_string() } else { format!("Done {}", ago(at)) }));
            }
            let sure = self.pj.upd.exam_sure.as_deref() == Some(key.as_str());
            if sure {
                note.push_str("\nThis uses your plan with its maker: most models take less than one percent of the week.");
            }
            let (ready, own) = (m["ready"] == json!(true), m["provider"] == json!("local"));
            row(ui, &Row { key: format!("exam:{}", key), name: label, note, why: if ready { "" } else { str_of(m, "note") }, status: "" }, |ui| {
                let b = button(ui, ready && !run.is_object(), if sure { "Yes, start it" } else if had { "Again" } else { "Start the exam" });
                probe(&format!("exam:go:{}", key), &b);
                if b.clicked() {
                    if own || sure {
                        self.pj.upd.exam_sure = None;
                        let m = json!({"provider": m["provider"], "id": m["id"]});
                        self.op(Op::Proj(POp::Upd(UOp::Exam)), move |be| be.exam_start(&m));
                    } else {
                        self.pj.upd.exam_sure = Some(key.clone());
                    }
                }
            });
        }
        if all.len() > few {
            let l = tlink(ui, &if self.pj.upd.exam_all { "Show fewer".to_string() } else { format!("Show {} more", all.len() - few) });
            probe("exam:all", &l);
            if l.clicked() {
                self.pj.upd.exam_all = !self.pj.upd.exam_all;
            }
        }
    }
}
