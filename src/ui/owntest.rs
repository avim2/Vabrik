// UI test: "Add a model" (ownui.rs) on the stand-in updater: from the model list, a model of another kind, a page with several files, the
// models folder with its steps, a model that makes pictures with its trial picture, and a file that is set up. It comes in the middle of the setup's part, while no model runs.
use super::super::pickui::Fly;
use super::*;
pub(super) const OWN_STAGE: u32 = 1010;

impl App {
    pub(super) fn ut_own(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        const BACK: u32 = updatestest::UPD_STAGE + 32;
        let view = self.pj.upd.view.clone().unwrap_or_default();
        let (own, idle) = (view["own"].clone(), self.pj.upd.job.is_null() && !self.pj.upd.busy);
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 15.0 {
                        self.ut_check($name, false, format!("timed out at stage {}: box {:?} own {} msg {:?} error {} job {} busy {}", stage, self.pj.own.text, own, self.pj.upd.msg, view["error"], self.pj.upd.job, self.pj.upd.busy));
                        self.ut_shoot(&format!("fail-own-{}.png", stage));
                        return Some(BACK);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let seen = |k: &str| probe_rect(k).is_some();
        let whole = |a: &mut App, name: &str| {
            let f = cleantest::faults(ctx);
            a.ut_check(name, f.is_empty(), format!("{:?}", f));
        };
        let next = Some(stage + 1);
        match stage - OWN_STAGE {
            0 => {
                self.start_page();
                self.pick.open = Some(Fly::Model);
                next
            }
            1 => {
                wait!(ut_still("own:open"), "UI: Add a model: it stands in the model list");
                self.ut_click("own:open", PointerButton::Primary);
                next
            }
            2 => {
                wait!(self.pj.own.open && self.pj.upd.view.is_some() && idle && ut_still("own:text"), "UI: Add a model: its page opens");
                self.ut_check("UI: Add a model: the model list leads to its page", self.pick.open.is_none() && !seen("own:go"), String::new());
                whole(self, "UI: Add a model: the page is whole");
                self.ut_click("own:text", PointerButton::Primary);
                self.ut_text("https://huggingface.co/Painter/Canvas-GGUF");
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            3 => {
                wait!(idle && str_of(&own["look"], "kind") == "picture" && ut_still("own:not"), "UI: Add a model: a model that makes pictures is recognised");
                self.ut_check("UI: Add a model: a model of a kind that cannot run here says so, and there is nothing to download", !seen("own:go"), own.to_string());
                self.ut_shoot("own-picture.png");
                self.ut_click("own:text", PointerButton::Primary);
                self.ut_key(Key::A, Modifiers::COMMAND);
                self.ut_text("Painter/Z-Image-Turbo-GGUF");
                self.ut_key(Key::Enter, Modifiers::NONE);
                Some(OWN_STAGE + 13)
            }
            4 => {
                wait!(self.pj.own.text == "Good/Comet-14B-GGUF" && ut_still("own:look"), "UI: Add a model: a short name can be typed");
                self.ut_click("own:look", PointerButton::Primary);
                next
            }
            5 => {
                wait!(idle && own["look"]["builds"].as_array().is_some_and(|b| b.len() == 6) && ut_still("setup:build:Comet-14B-Q4_K_M.gguf"), "UI: Add a model: its files are listed");
                let shown = own["look"]["builds"].as_array().into_iter().flatten().filter(|b| seen(&format!("setup:build:{}", str_of(b, "file")))).count();
                self.ut_check("UI: Add a model: the files around the best one, and a button for all of them", shown == 4 && seen("own:all"), format!("{}", shown));
                self.ut_shoot("own-look.png");
                next
            }
            6 => {
                wait!(ut_still("own:all"), "UI: Add a model: \"Show all\" can be scrolled to");
                self.ut_click("own:all", PointerButton::Primary);
                next
            }
            7 => {
                wait!(self.pj.own.all && ut_still("setup:build:Comet-14B-Q2_K.gguf"), "UI: Add a model: every file, down to the smallest");
                whole(self, "UI: Add a model: a model's files are whole");
                self.ut_click("setup:build:Comet-14B-Q2_K.gguf", PointerButton::Primary);
                next
            }
            8 => {
                wait!(self.pj.own.file.as_deref() == Some("Comet-14B-Q2_K.gguf") && ut_still("own:go"), "UI: Add a model: another file can be picked");
                self.ut_check("UI: Add a model: another file can be picked than the best one", true, String::new());
                next
            }
            9 => {
                wait!(ut_still("own:folder"), "UI: Add a model: the folder's button can be scrolled to");
                self.ut_click("own:folder", PointerButton::Primary);
                next
            }
            10 => {
                wait!(idle && ut_still("setup:loose:My-7B-Q4_K_M"), "UI: Add a model: what lies in the models folder is listed");
                self.ut_check("UI: Add a model: the folder comes with its steps", self.pj.own.folder && seen("own:again"), String::new());
                whole(self, "UI: Add a model: the folder's part is whole");
                self.ut_shoot("own-folder.png");
                self.ut_click("setup:loose:My-7B-Q4_K_M", PointerButton::Primary);
                next
            }
            11 => {
                wait!(idle && str_of(&own["look"], "name") == "My-7B-Q4_K_M" && ut_still("own:go"), "UI: Add a model: the file is looked at");
                self.ut_click("own:go", PointerButton::Primary);
                next
            }
            13 => {
                wait!(idle && str_of(&own["look"], "name") == "Z-Image-Turbo" && ut_still("own:go"), "UI: Add a model: one that makes pictures can be set up");
                let said = cleantest::words(ctx);
                self.ut_check("UI: Add a model: one that makes pictures says so, and what comes with it", said.iter().any(|w| w.contains("makes pictures (Z-Image Turbo)")) && said.iter().any(|w| w.contains("come with it (2.8 GB)")) && said.iter().any(|w| w.contains("trial picture")), format!("{:?}", said));
                whole(self, "UI: Add a model: a picture model's files are whole");
                self.ut_shoot("own-picture-files.png");
                self.ut_click("own:go", PointerButton::Primary);
                next
            }
            14 => {
                let run = view["setup"]["run"].clone();
                wait!(idle && run["models"] == json!(["Painter/Z-Image-Turbo-GGUF"]) && run["done"] == json!(true) && ut_still("made-pic:the trial picture"), "UI: Add a model: its trial picture is shown");
                let said = cleantest::words(ctx);
                self.ut_check("UI: Add a model: the setup shows the trial picture and how long one takes", said.iter().any(|w| w.contains("makes a picture in 15 seconds")) && said.iter().any(|w| w.contains("Its trial picture")), format!("{:?}", said));
                whole(self, "UI: Add a model: a picture model's setup is whole");
                self.ut_click("made-pic:the trial picture", PointerButton::Primary);
                next
            }
            15 => {
                wait!(ut_still("picture:close"), "UI: Add a model: the trial picture opens large");
                self.ut_check("UI: Add a model: the trial picture opens large", seen("picture") && !seen("picture:show"), String::new());
                self.ut_click("picture:close", PointerButton::Primary);
                next
            }
            16 => {
                wait!(self.large.is_none() && ut_still("setupchat"), "UI: Add a model: and closes again, with a way to a chat with it below");
                self.ut_shoot("own-picture-done.png");
                self.own_open();
                next
            }
            17 => {
                wait!(self.pj.own.open && idle && ut_still("own:text"), "UI: Add a model: back on its page");
                self.ut_click("own:text", PointerButton::Primary);
                self.ut_key(Key::A, Modifiers::COMMAND);
                // (first one that makes videos, then the page goes on)
                let first = str_of(&own["look"], "name") != "LTX-2.5";
                self.ut_text(if first { "huggingface.co/unsloth/LTX-2.5-GGUF" } else { "Good/Comet-14B-GGUF" });
                if first {
                    self.ut_key(Key::Enter, Modifiers::NONE);
                }
                Some(OWN_STAGE + if first { 18 } else { 4 })
            }
            18 => {
                wait!(idle && str_of(&own["look"], "name") == "LTX-2.5" && ut_still("own:go"), "UI: Add a model: one that makes videos can be set up");
                let said = cleantest::words(ctx);
                let has = |t: &str| said.iter().any(|w| w.contains(t));
                self.ut_check("UI: Add a model: one that makes videos says so, and that its files are here already", has("makes videos with sound (LTX-2.5)") && has("are here already") && has("Set up, already here") && has("17.8 GB, on this PC") | has("18 GB, on this PC") && !has("Download ") && has("trial clip of 5 seconds"), format!("{:?}", said));
                whole(self, "UI: Add a model: a video model's files are whole");
                self.ut_shoot("own-video-files.png");
                self.ut_click("own:go", PointerButton::Primary);
                next
            }
            19 => {
                let run = view["setup"]["run"].clone();
                wait!(idle && run["models"] == json!(["unsloth/LTX-2.5-GGUF"]) && run["done"] == json!(true) && ut_still("made-pic:the trial clip"), "UI: Add a model: its trial clip is shown");
                let said = cleantest::words(ctx);
                let has = |t: &str| said.iter().any(|w| w.contains(t));
                self.ut_check("UI: Add a model: the setup shows the trial clip and how long one takes", has("makes a clip of 5 seconds in 2 minutes") && has("Its trial clip") && has("0:05") && has("New chat with it"), format!("{:?}", said));
                whole(self, "UI: Add a model: a video model's setup is whole");
                self.ut_shoot("own-video-done.png");
                self.own_open();
                Some(OWN_STAGE + 17)
            }
            _ => {
                let run = view["setup"]["run"].clone();
                wait!(idle && run["models"] == json!(["file:my-7b-q4-k-m"]) && run["done"] == json!(true) && ut_still("setupclose"), "UI: Add a model: it is set up like every other");
                self.ut_check("UI: Add a model: a file of one's own is set up like every other model", !self.pj.own.open && self.pj.setup.open && run["results"]["file:my-7b-q4-k-m"]["ok"] == json!(true), run.to_string());
                Some(BACK)
            }
        }
    }
}
