// UI test: another engine for a local model, on the Updates page with the stand-in tool (test\fake-updates.py). Comes after
// the Updates stages, which set that tool.
use super::*;
pub(super) const ENG_STAGE: u32 = 720;
const OLD: &str = "llama.cpp-cuda-b100";
const VULKAN: &str = "llama.cpp-vulkan-b200";

impl App {
    /// the stand-in's model "one" as the page has it
    fn ut_eng(&self) -> Value {
        self.pj.upd.view.as_ref().and_then(|v| v["engines"]["cards"].as_array()).and_then(|a| a.iter().find(|c| c["id"] == json!("one"))).cloned().unwrap_or(Value::Null)
    }
    pub(super) fn ut_engine(&mut self, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        self.ut_check($name, false, format!("timed out after {} s at stage {}: {} job {} msg {:?}", $secs, stage, self.ut_eng(), self.pj.upd.job, self.pj.upd.msg));
                        return Some(self.ut_engine_end());
                    }
                    return None;
                }
            }};
        }
        let c = self.ut_eng();
        let (build, tried) = (str_of(&c, "build").to_string(), str_of(&c["try"], "status").to_string());
        let idle = self.pj.upd.job.is_null() && !self.pj.upd.busy;
        match stage - ENG_STAGE {
            0 => {
                // a test needs model mode on and no model running
                std::fs::write(&self.be.cfg.qwen_flag, "").ok();
                let be = self.be.clone();
                std::thread::spawn(move || be.stop_model());
                Some(stage + 1)
            }
            1 => {
                wait!(!self.be.lock().running() && frames > 10, 20.0, "UI: Engines: no model runs before the test");
                wait!(self.ut_click("set:models", PointerButton::Primary), 25.0, "UI: Engines: Models on this PC");
                Some(stage + 1)
            }
            2 => {
                wait!(!build.is_empty() && idle, 15.0, "UI: Engines: the Updates page lists the local models");
                scroll_to("engpick:one", egui::Align::Center);
                Some(stage + 1)
            }
            3 => {
                if frames < 30 {
                    return None;
                }
                self.ut_check("UI: Engines: every local model shows its engine", probe_rect("eng:one").is_some() && probe_rect("eng:two").is_some(), String::new());
                self.ut_shoot("engines.png");
                wait!(self.ut_click("engpick:one", PointerButton::Primary), 5.0, "UI: Engines: the list of engines");
                Some(stage + 1)
            }
            4 => {
                wait!(probe_rect(&format!("engopt:one:{}", VULKAN)).is_some(), 5.0, "UI: Engines: the list opens");
                if frames < 15 {
                    return None;
                }
                self.ut_check("UI: Engines: engines on this PC can be picked, one that is not installed is only named", probe_rect("engopt:one:llama.cpp-cuda-b90").is_some() && probe_rect("engnone:one:Processor only").is_some(), String::new());
                self.ut_shoot("engines-list.png");
                self.ut_click(&format!("engopt:one:{}", VULKAN), PointerButton::Primary);
                Some(stage + 1)
            }
            5 => {
                wait!(self.pj.upd.job["pct"] == json!(55) && tried == "testing", 15.0, "UI: Engines: a pick starts a test");
                self.ut_check("UI: Engines: a pick starts a test and switches nothing", build == OLD && probe_rect("enguse:one").is_none(), c.to_string());
                Some(stage + 1)
            }
            6 => {
                wait!(tried == "ready" && idle && probe_rect("enguse:one").is_some() && probe_rect("engkeep:one").is_some(), 20.0, "UI: Engines: the result with its two buttons");
                if frames < 20 {
                    return None;
                }
                self.ut_shoot("engines-result.png");
                self.ut_check("UI: Engines: both results show and the model still has its engine", build == OLD && c["try"]["lines"].as_array().is_some_and(|l| l.len() == 2), c.to_string());
                self.ut_click("engkeep:one", PointerButton::Primary);
                Some(stage + 1)
            }
            7 => {
                wait!(tried.is_empty() && idle, 15.0, "UI: Engines: Keep the current one");
                self.ut_check("UI: Engines: Keep the current one changes nothing", build == OLD && c["picked"] == json!(false), c.to_string());
                wait!(self.ut_click("engpick:one", PointerButton::Primary), 5.0, "UI: Engines: the list of engines again");
                Some(stage + 1)
            }
            // an engine the model does not work on
            8 => {
                wait!(probe_rect("engopt:one:llama.cpp-cuda-b90").is_some() && frames > 10, 5.0, "UI: Engines: the list opens again");
                self.ut_click("engopt:one:llama.cpp-cuda-b90", PointerButton::Primary);
                Some(stage + 1)
            }
            9 => {
                wait!(tried == "bad" && idle && probe_rect("engok:one").is_some(), 20.0, "UI: Engines: a model that does not start on it");
                if frames < 20 {
                    return None;
                }
                self.ut_shoot("engines-bad.png");
                self.ut_check("UI: Engines: one that does not work is said so and cannot be used", build == OLD && probe_rect("enguse:one").is_none(), c.to_string());
                self.ut_click("engok:one", PointerButton::Primary);
                Some(stage + 1)
            }
            10 => {
                wait!(tried.is_empty() && idle && self.ut_click("engpick:one", PointerButton::Primary), 15.0, "UI: Engines: OK takes the message away");
                Some(stage + 1)
            }
            11 => {
                wait!(probe_rect(&format!("engopt:one:{}", VULKAN)).is_some() && frames > 10, 5.0, "UI: Engines: the list opens a third time");
                self.ut_click(&format!("engopt:one:{}", VULKAN), PointerButton::Primary);
                Some(stage + 1)
            }
            // Use it, then Undo
            12 => {
                wait!(tried == "ready" && idle && frames > 10 && self.ut_click("enguse:one", PointerButton::Primary), 20.0, "UI: Engines: Use it");
                Some(stage + 1)
            }
            13 => {
                wait!(build == VULKAN && idle && probe_rect("engundo:one").is_some(), 15.0, "UI: Engines: the model uses the other engine");
                if frames < 20 {
                    return None;
                }
                self.ut_check("UI: Engines: Use it switches the model, and the page says the owner picked it", c["picked"] == json!(true), c.to_string());
                self.ut_shoot("engines-used.png");
                self.ut_click("engundo:one", PointerButton::Primary);
                Some(stage + 1)
            }
            14 => {
                wait!(build == OLD && idle, 15.0, "UI: Engines: Undo");
                self.ut_check("UI: Engines: Undo puts the engine from before back", tried.is_empty() && c["picked"] == json!(false), c.to_string());
                Some(self.ut_engine_end())
            }
            // the stages after this one talk to the model
            _ => {
                if (self.model["phase"] != json!("ready") || self.be.model_view()["phase"] != json!("ready")) && el < 30.0 {
                    return None;
                }
                self.ut_check("UI: a model starts again after the engine tests", el < 30.0, String::new());
                std::fs::remove_file(&self.be.cfg.qwen_flag).ok();
                Some(researchtest::RES_STAGE)
            }
        }
    }
    fn ut_engine_end(&mut self) -> u32 {
        self.pj.upd.open = false;
        self.start_model("fake-endpoint");
        ENG_STAGE + 19
    }
}
