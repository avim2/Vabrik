// UI test: "Move to another PC" in Settings. Saves a settings file, then loads one made as if on another PC: the
// other light, a team whose name is taken here, a rule, a model that is not here.
use super::*;
pub(super) const MOVE_STAGE: u32 = 700;
const BACK: u32 = 68;
const FILE: &str = "Vabrik settings from the old PC.json";
const TEAM: &str = "Moving team";

impl App {
    pub(super) fn ut_move(&mut self, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        let sd = self.be.cfg.state_dir.clone();
        let docs = sd.join("documents");
        let look = |s: &std::path::Path| super::super::look::saved(s);
        let team = |be: &crate::core::Backend, n: &str| be.templates_list().into_iter().find(|t| str_of(t, "name") == n);
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 10.0 {
                        self.ut_check($name, false, format!("timed out at stage {}: {:?}", stage, self.pj.mv.got));
                        self.pj.setup.open = false;
                        self.pj.upd.open = false;
                        return Some(BACK);
                    }
                    return None;
                }
            }};
        }
        match stage - MOVE_STAGE {
            0 => {
                // the file must land in the test's own folder, never in the owner's Documents
                if !self.be.cfg.test_mode {
                    self.ut_check("UI: (setup) the settings file goes to a test folder", false, "not in test mode".into());
                    return Some(BACK);
                }
                let r = self.be.template_save(TEAM, &[json!({"name": "coder", "model": {"provider": "local", "id": "fake-endpoint"}, "maxCopies": 1, "permission": "read", "thinking": "", "job": "the one that is here"})]);
                self.ut_check("UI: (setup) a team template to move", r.is_ok(), format!("{:?}", r));
                self.set_open("updates");
                Some(stage + 1)
            }
            1 => {
                wait!(self.ut_click("move:save", PointerButton::Primary), "UI: Updates and help ends with Move to another PC");
                Some(stage + 1)
            }
            2 => {
                wait!(probe_rect("move:show").is_some(), "UI: Save settings file shows where the file is");
                scroll_to("move:show", egui::Align::Center);
                if frames < 25 {
                    return None;
                }
                let v = std::fs::read_dir(&docs).ok().and_then(|mut d| d.next()).and_then(|e| e.ok()).and_then(|e| crate::util::read_json(&e.path())).unwrap_or_default();
                let ok = crate::move_pc::check(&v).is_ok_and(|(_, left)| left.is_empty()) && v["look"] == look(&sd) && v["templates"].as_array().is_some_and(|l| l.iter().any(|t| t["name"] == json!(TEAM)));
                self.ut_check("UI: Save settings file makes a file with the look and the teams", ok, v.to_string().chars().take(400).collect());
                let narrow = ["move:save", "move:load", "move:show"].iter().all(|k| probe_rect(k).is_some_and(|r| r.width() < 200.0));
                self.ut_check("UI: Move to another PC: buttons are as wide as their text", narrow, String::new());
                self.ut_shoot("move-saved.png");
                let mut l = look(&sd);
                l["light"] = json!(l["light"] != json!(true));
                let _ = crate::util::write_json(&docs.join(FILE), &json!({"format": crate::move_pc::FORMAT, "version": crate::move_pc::VERSION, "saved": "2026-12-22", "look": l,
                    "updates": self.be.updates_settings()["when"].as_str().map(|w| json!({"when": w})),
                    "rules": [{"kind": "command", "command": "python t.py"}],
                    "templates": [{"name": TEAM, "roster": [{"name": "coder", "model": {"provider": "local", "id": "far-model"}, "maxCopies": 2, "permission": "run", "thinking": "high", "job": "writes the code"}]}],
                    "models": [{"label": "Qwen4 35B on the old PC", "card": "far-model", "file": "Qwen4-35B-A3B-Q4_K_M.gguf", "repo": "example/Qwen4-35B-A3B-GGUF", "roles": ["executor"], "usedAs": ["coder"]}]}));
                Some(stage + 1)
            }
            3 => {
                wait!(self.ut_click("move:load", PointerButton::Primary), "UI: Load settings file");
                Some(stage + 1)
            }
            4 => {
                wait!(self.pj.mv.path.ends_with(FILE) && self.ut_click("move:read", PointerButton::Primary), "UI: Load settings file starts from the newest one in Documents");
                self.ut_check("UI: Load settings file starts from the newest one in Documents", true, String::new());
                Some(stage + 1)
            }
            5 => {
                wait!(self.pj.mv.got.is_some() && ut_still("move:use"), "UI: the file is shown before anything changes");
                let g = self.pj.mv.got.clone().unwrap_or_default();
                let same = look(&sd)["light"] != g["plan"]["look"]["light"] && team(&self.be, &format!("{} (2)", TEAM)).is_none();
                self.ut_check("UI: the file is shown before anything changes", same, g.to_string());
                let said = g["models"][0]["here"] == json!(false) && g["left"].as_array().is_some_and(|l| l.len() == 2) && g["plan"].get("rules").is_none();
                self.ut_check("UI: it says which model is not here, and that a rule and the right to run commands stay out", said, g.to_string());
                self.ut_shoot("move-shown.png");
                Some(stage + 1)
            }
            6 => {
                wait!(self.ut_click("move:use", PointerButton::Primary), "UI: Use these can be clicked");
                Some(stage + 1)
            }
            7 => {
                let two = team(&self.be, &format!("{} (2)", TEAM));
                wait!(two.is_some() && self.pj.mv.got.is_none() && probe_rect("move:msg").is_some(), "UI: Use these takes the file");
                if frames < 25 {
                    return None;
                }
                let one = team(&self.be, TEAM).unwrap_or_default();
                let ok = two.unwrap_or_default()["roster"][0]["permission"] == json!("write") && one["roster"][0]["job"] == json!("the one that is here");
                self.ut_check("UI: Use these adds the team as (2) and leaves the one that was here", ok, String::new());
                self.ut_check("UI: Use these shows the new look at once", look(&sd)["light"] == json!(super::super::theme::light()), look(&sd).to_string());
                self.ut_shoot("move-used.png");
                Some(stage + 1)
            }
            _ => {
                if frames < 10 {
                    return None;
                }
                // the look of before, and the project page again
                let mut l = look(&sd);
                l["light"] = json!(l["light"] != json!(true));
                let _ = super::super::look::put(&sd, &l);
                let ctx = self.ctx.clone();
                self.look_set(&ctx, super::super::look::Look::load(&sd));
                self.pj.setup.open = false;
                self.pj.upd.open = false;
                Some(BACK)
            }
        }
    }
}
