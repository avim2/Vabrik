// UI test: the project's Pages tab (a text page read here, an HTML page with two versions).
use super::*;
pub(super) const PAGES_STAGE: u32 = 670;
const BACK: u32 = 68;

impl App {
    pub(super) fn ut_pages(&mut self, stage: u32, el: f64) -> Option<u32> {
        let (frames, pid) = (self.ut.as_ref().unwrap().frames, self.ut.as_ref().unwrap().s2.clone());
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 10.0 {
                        self.ut_check($name, false, format!("timed out at stage {}", stage));
                        return Some(BACK);
                    }
                    return None;
                }
            }};
        }
        match stage - PAGES_STAGE {
            0 => {
                let ctx = crate::arch::ToolCtx::lead(&self.be, &pid, "");
                let calls = [
                    json!({"title": "Which engine to use", "about": "The three engines measured side by side", "content": "## What I found\n\nThe **graphics card** engine is about four times as fast as the processor.\n\n| Engine | Writing | Reading |\n|---|---|---|\n| Graphics card | 98 tok/s | 932 tok/s |\n| Vulkan | 43 tok/s | 610 tok/s |\n| Processor | 11 tok/s | 85 tok/s |\n\n- Keep the graphics card engine\n- Use Vulkan where it does not start"}),
                    json!({"title": "Start page mock-up", "about": "Two layouts to choose from", "content": "<!doctype html><h1>One</h1>"}),
                    json!({"title": "Start page mock-up", "change": "The second layout has the search at the top", "content": "<!doctype html><h1>Two</h1>"}),
                ];
                let ok = calls.into_iter().all(|mut c| {
                    c["tool"] = json!("publish_page");
                    self.be.run_tool_as(&ctx, &c)["isError"] == json!(false)
                });
                self.ut_check("UI: (setup) the architect publishes pages", ok, String::new());
                Some(stage + 1)
            }
            1 => {
                wait!(self.ut_click("tab:pages", PointerButton::Primary), "UI: Pages tab");
                Some(stage + 1)
            }
            2 => {
                wait!(probe_rect("page:0").is_some() && probe_rect("page:1").is_some(), "UI: Pages lists the pages");
                if frames < 25 {
                    return None;
                }
                self.ut_shoot("pages.png");
                self.ut_click("page:0", PointerButton::Primary);
                Some(stage + 1)
            }
            3 => {
                wait!(probe_rect("page:open").is_some() && probe_rect("page:ver").is_some(), "UI: an HTML page shows Open weave and its versions");
                if frames < 25 {
                    return None;
                }
                self.ut_shoot("pages-html.png");
                self.ut_click("page:open", PointerButton::Primary);
                Some(stage + 1)
            }
            4 => {
                let seen = self.be.project_get(&pid).map(|p| p["pages"].as_array().map(|a| a.iter().any(|x| x["title"] == json!("Start page mock-up") && x["seen"] == json!(true))).unwrap_or(false)).unwrap_or(false);
                wait!(seen, "UI: Open weave");
                self.ut_check("UI: Pages: an HTML page opens and is no longer new", true, String::new());
                self.ut_click("page:back", PointerButton::Primary);
                Some(stage + 1)
            }
            5 => {
                wait!(probe_rect("page:1").is_some() && frames > 10 && self.ut_click("page:1", PointerButton::Primary), "UI: back to all pages");
                Some(stage + 1)
            }
            6 => {
                wait!(probe_rect("page:text").is_some() && probe_rect("page:open").is_none(), "UI: a text page is read in Vabrik");
                if frames < 30 {
                    return None;
                }
                self.ut_check("UI: Pages: a text page is read in Vabrik", true, String::new());
                self.ut_shoot("pages-text.png");
                self.ut_click("page:remove", PointerButton::Primary);
                Some(stage + 1)
            }
            7 => {
                if frames < 15 {
                    return None;
                }
                let still = self.be.project_get(&pid).map(|p| p["pages"].as_array().map(|a| a.len())).ok().flatten() == Some(2);
                self.ut_check("UI: Pages: Remove asks once more first", still, String::new());
                self.ut_click("page:remove", PointerButton::Primary);
                Some(stage + 1)
            }
            _ => {
                let one = self.be.project_get(&pid).map(|p| p["pages"].as_array().map(|a| a.len())).ok().flatten() == Some(1);
                wait!(one, "UI: Pages: the second click removes the page");
                self.ut_check("UI: Pages: the second click removes the page", true, String::new());
                Some(BACK)
            }
        }
    }
}
