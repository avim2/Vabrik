// UI test: model mode's switch in the panel of models (mode.rs). What it would stop is said first and "Leave it" stops nothing; the
// yes switches it; a running test session is never ended. The script is a stand-in in the test's own folder: nothing real is switched.
use super::super::pickui::Fly;
use super::*;
pub(super) const MODE_STAGE: u32 = 970;
const SAYS: &str = "Memory commit: 41 of 96 GB.  Model server running: False.  Qwen mode flag: False\r\nLive harness sessions: LIVE\r\nEmulators running:     none\r\nWSL running:           True  (load 0.4)\r\n  container  photo-db  [postgres:16]  Up 3 hours\r\nRESULT: said.\r\n";

impl App {
    fn mode_said(&self) -> String {
        std::fs::read_to_string(self.be.cfg.qwen_flag.with_file_name("mode-said.txt")).unwrap_or_default().replace("\r\n", "|")
    }
    pub(super) fn ut_mode(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        const END: u32 = MODE_STAGE + 11;
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 25.0 {
                        let what = format!("timed out at stage {}: asks {:?}, alert {:?}, script said {}, model {}", stage, self.mode_ask, self.alert, self.mode_said(), self.model);
                        self.ut_check($name, false, what);
                        self.ut_shoot(&format!("fail-mode-{}.png", stage));
                        return Some(END);
                    }
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let dir = self.be.cfg.qwen_flag.parent().unwrap().to_path_buf();
        let flag = self.be.cfg.qwen_flag.exists();
        match stage - MODE_STAGE {
            0 => {
                let none = !self.be.mode_has();
                let _ = std::fs::remove_file(&self.be.cfg.qwen_flag);
                let _ = std::fs::write(dir.join("mode-report.txt"), SAYS.replace("LIVE", "none"));
                let _ = std::fs::write(dir.join("mode-code.txt"), "2");
                let _ = std::fs::write(dir.join("mode.ps1"), crate::selftest::MODE_SWITCH);
                self.ut_check("UI: (setup) model mode: this PC had no switch, and has one now", none && self.be.mode_has(), format!("{:?}", self.be.cfg.mode_script()));
                self.be.stop_model();
                self.be.refresh_guard();
                self.be.emit_model();
                self.start_page();
                next
            }
            1 => {
                if frames < 40 {
                    return None;
                }
                if frames == 40 {
                    self.pick.open = Some(Fly::Model);
                }
                wait!(frames > 80 && ut_still("mode") && self.model["modeOn"] == json!(false), "UI: model mode: its switch stands above the models of this PC, off");
                self.ut_check("UI: model mode: its line in the panel is whole", cleantest::faults(ctx).is_empty(), format!("{:?}", cleantest::faults(ctx)));
                self.ut_shoot("mode-off.png");
                self.ut_click("mode", PointerButton::Primary);
                next
            }
            2 => {
                wait!(probe_rect("mode:yes").is_some() && probe_rect("mode:no").is_some() && frames > 60, "UI: model mode: what it would stop is said first");
                let said = cleantest::words(ctx);
                self.ut_check("UI: model mode: what it would stop is said first, by name, and nothing is stopped yet", said.iter().any(|w| w.contains("photo-db")) && !flag && !self.mode_said().contains("on NoServer"), format!("{:?} {}", said, self.mode_said()));
                self.ut_check("UI: model mode: the question is whole", cleantest::faults(ctx).is_empty(), format!("{:?}", cleantest::faults(ctx)));
                self.ut_shoot("mode-ask.png");
                self.ut_click("mode:no", PointerButton::Primary);
                next
            }
            3 => {
                wait!(self.mode_ask.is_none() && frames > 20, "UI: model mode: \"Leave it\" closes the question");
                self.ut_check("UI: model mode: \"Leave it\" stops nothing", !flag && !self.mode_said().contains("on NoServer"), self.mode_said());
                self.pick.open = Some(Fly::Model);
                next
            }
            4 => {
                wait!(frames > 30 && ut_still("mode"), "UI: model mode: the switch can be pressed again");
                self.ut_click("mode", PointerButton::Primary);
                next
            }
            5 => {
                wait!(ut_still("mode:yes"), "UI: model mode: it asks again");
                self.ut_click("mode:yes", PointerButton::Primary);
                next
            }
            6 => {
                wait!(flag && self.model["modeOn"] == json!(true) && self.model["switching"].is_null(), "UI: model mode: the yes switches it on");
                self.ut_check("UI: model mode: the yes switches it on, without starting a model by itself", self.mode_said().contains("on NoServer=True Confirmed=True") && self.alert.is_none(), self.mode_said());
                self.pick.open = Some(Fly::Model);
                next
            }
            7 => {
                wait!(frames > 30 && ut_still("mode"), "UI: model mode: the switch is there after it");
                self.ut_shoot("mode-on.png");
                self.ut_click("mode", PointerButton::Primary);
                next
            }
            // (a model that is loaded would be stopped, so that may be asked)
            8 => {
                if self.mode_ask.is_some() && self.inject.is_empty() && ut_still("mode:yes") {
                    self.ut_click("mode:yes", PointerButton::Primary);
                }
                // (the list of models above it may change between a press and its end; then it was none)
                let idle = flag && self.mode_ask.is_none() && !self.mode_look && self.model["switching"].is_null() && self.alert.is_none();
                if idle && frames % 120 == 119 && self.inject.is_empty() && ut_still("mode") {
                    self.ut_click("mode", PointerButton::Primary);
                }
                wait!(!flag && self.model["modeOn"] == json!(false) && self.model["switching"].is_null(), "UI: model mode: off again");
                self.ut_check("UI: model mode: off again, and what was stopped starts again", self.mode_said().contains("off NoServer=False Confirmed=False Restore=True"), self.mode_said());
                let _ = std::fs::write(dir.join("mode-report.txt"), SAYS.replace("LIVE", "photo-lab"));
                let _ = std::fs::write(dir.join("mode-code.txt"), "3");
                self.pick.open = Some(Fly::Model);
                next
            }
            9 => {
                if frames < 30 {
                    return None;
                }
                if self.alert.is_none() && self.mode_ask.is_none() && !self.mode_look && self.inject.is_empty() && ut_still("mode") {
                    self.ut_click("mode", PointerButton::Primary);
                }
                wait!(self.alert.is_some(), "UI: model mode: a running test session stops the switch");
                self.ut_check("UI: model mode: a running test session is named and never ended", self.alert.as_deref().is_some_and(|a| a.contains("photo-lab") && a.contains("ended there first")) && !flag && self.mode_ask.is_none() && self.mode_said().matches("on NoServer").count() == 1, format!("{:?} {}", self.alert, self.mode_said()));
                next
            }
            // the parts after this one talk to the model: it runs again, as it did before
            10 => {
                if frames == 1 {
                    (self.alert, self.pick.open) = (None, None);
                    let _ = std::fs::write(&self.be.cfg.qwen_flag, "");
                    self.be.refresh_guard();
                    self.start_model("fake-endpoint");
                }
                wait!(self.model["phase"] == json!("ready") && self.be.model_view()["phase"] == json!("ready"), "UI: model mode: the model starts again after it");
                next
            }
            // (the switch stays there, for the pages that are looked at after this)
            _ => {
                let _ = std::fs::remove_file(&self.be.cfg.qwen_flag);
                self.be.refresh_guard();
                let _ = std::fs::write(dir.join("mode-report.txt"), SAYS.replace("LIVE", "none"));
                let _ = std::fs::write(dir.join("mode-code.txt"), "2");
                (self.alert, self.mode_ask, self.mode_look, self.pick.open) = (None, None, false, None);
                self.start_page();
                // (this part alone: QD_UITEST_FROM=970)
                let only = std::env::var("QD_UITEST_FROM").is_ok_and(|v| v == MODE_STAGE.to_string());
                Some(if only { END_STAGE } else { madetest::MADE_STAGE })
            }
        }
    }
}
