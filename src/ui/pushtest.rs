// UI test: Push looks for secrets first (pushlook.rs). A commit with a made-up key: the Git page asks, names the file and the
// kind of thing and never the value, and nothing is sent; the second press sends, and the question is gone.
use super::super::look::{Look, PALETTES};
use super::super::projui::Tab;
use super::*;
use std::path::Path;
pub(super) const PUSH_STAGE: u32 = 935;
const FILE: &str = "delivery notes.txt";
/// width, height, palette, light, its word in the picture's name
const LOOKS: [(f32, f32, &str, bool, &str); 3] = [(1180.0, 800.0, "kyoto-dusk", false, "1180-kyoto"), (1180.0, 800.0, "yuzu-grove", true, "1180-yuzu"), (640.0, 420.0, "yuzu-grove", true, "640-yuzu")];
/// made here from two halves, so that no text of this program looks like a key itself (written into the braces they would be one text in the built program)
fn key() -> String {
    let halves = ["ghp", "zY9xW8vU7tS6rQ5pN4mL3kJ2hG1fE0dC9bA8"];
    halves.join("_")
}

impl App {
    fn push_git(&self, a: &[&str], dir: &Path) -> String {
        crate::chain::git(&self.be.cfg, a, dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_else(|e| format!("error: {}", e))
    }
    fn push_setup(&mut self) -> Result<String, String> {
        let top = self.be.cfg.state_dir.join("push-test");
        let (bare, work) = (top.join("host.git"), top.join("work"));
        for d in [&bare, &work] {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let run = |a: &[&str], d: &Path| crate::chain::git(&self.be.cfg, a, d).map(|_| ());
        run(&["init", "-q", "--bare", "-b", "main"], &bare)?;
        for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["remote", "add", "origin", &bare.to_string_lossy()]] {
            run(a, &work)?;
        }
        std::fs::write(work.join("start.txt"), "one\n").map_err(|e| e.to_string())?;
        let p = self.be.project_create("Corner shop orders", &work.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), None)?;
        let pid = str_of(&p, "id").to_string();
        self.be.project_commit(&pid, "The first page")?;
        self.be.project_push(&pid, false)?;
        std::fs::write(work.join(FILE), format!("the shop's token {}\n", key())).map_err(|e| e.to_string())?;
        self.be.project_commit(&pid, "Notes for the delivery")?;
        Ok(pid)
    }
    pub(super) fn ut_push(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        let pid = self.ut.as_ref().unwrap().tls.get("push-proj").cloned().unwrap_or_default();
        let bare = self.be.cfg.state_dir.join("push-test").join("host.git");
        let ask = |a: &App| a.pj.git.get(&pid).cloned().flatten().and_then(|r| r.ok()).and_then(|g| g["pushAsk"].as_str().map(String::from));
        const END: u32 = PUSH_STAGE + 6;
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 20.0 {
                        self.ut_check($name, false, format!("timed out at stage {}: asks {:?}, alert {:?}, toast {:?}", stage, ask(self).is_some(), self.alert, self.toast.as_ref().map(|t| &t.0)));
                        self.ut_shoot(&format!("fail-push-{}.png", stage));
                        return Some(END);
                    }
                    return None;
                }
            }};
        }
        match stage - PUSH_STAGE {
            0 => {
                let r = self.push_setup();
                self.ut_check("UI: (setup) a project whose newest commit holds a made-up key", r.is_ok(), format!("{:?}", r));
                let Ok(pid) = r else { return Some(END) };
                self.ut.as_mut().unwrap().tls.insert("push-proj".into(), pid);
                self.ut.as_mut().unwrap().look = 0;
                Some(stage + 1)
            }
            1 => {
                wait!(self.proj(&pid).is_some(), "UI: (setup) the new project is in the list");
                self.pages_away();
                self.select(&pid);
                self.open_tab(&pid, Tab::Git);
                Some(stage + 1)
            }
            2 => {
                wait!(ut_still("push") && !self.pj.busy.contains(&pid), "UI: the Git page has Push");
                self.ut_click("push", PointerButton::Primary);
                Some(stage + 1)
            }
            3 => {
                wait!(ask(self).is_some() && probe_rect("push:ask").is_some(), "UI: Push of a commit with a key asks first");
                let t = ask(self).unwrap_or_default();
                // (no part of the value either: eight letters of it in a row would be one)
                let k: Vec<char> = key().chars().skip(4).collect();
                let part = k.windows(8).any(|w| t.contains(&w.iter().collect::<String>()));
                self.ut_check("UI: Push of a commit with a key asks: the question names the file and the kind, never the value", t.contains(FILE) && t.contains("GitHub token") && !part, if part { "a part of the value is in the question".into() } else { t });
                let there = self.push_git(&["log", "-1", "--format=%s", "main"], &bare);
                self.ut_check("UI: while Push asks, nothing was sent", there == "The first page", there);
                Some(stage + 1)
            }
            // the question and its button in every look, whole and in sight
            4 => {
                let n = self.ut.as_ref().unwrap().look;
                let Some((w, h, pal, light, word)) = LOOKS.get(n).copied() else { return Some(stage + 1) };
                if frames == 1 {
                    self.look_set(ctx, Look { palette: PALETTES.iter().position(|p| p.id == pal).unwrap_or(0), light, tex: None, gradient: true });
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                }
                if frames < 40 {
                    return None;
                }
                wait!(ut_still("push:anyway"), "UI: \"Push anyway\" comes into sight");
                let (q, b, page) = (probe_rect("push:ask"), probe_rect("push:anyway"), ctx.content_rect());
                // (the picture is of the look and the size that it is named after)
                let shown = self.look.look.light == light && PALETTES[self.look.look.palette].id == pal && (page.width() - w).abs() < 2.0 && (page.height() - h).abs() < 2.0;
                let ok = shown && q.zip(b).is_some_and(|(q, b)| page.contains_rect(q) && page.contains_rect(b) && b.top() >= q.bottom() && b.width() < 200.0);
                let cut = cleantest::faults(ctx);
                self.ut_check(&format!("UI: the question of Push and its button are whole and in sight ({})", word), ok && cut.is_empty(), format!("{:?} {:?} {:?} {:?} {}", q, b, cut, page, PALETTES[self.look.look.palette].id));
                self.ut_shoot(&format!("push-asks-{}.png", word));
                self.ut.as_mut().unwrap().look = n + 1;
                Some(stage)
            }
            5 => {
                if frames == 1 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                }
                if frames == 40 {
                    scroll_to("push:anyway", egui::Align::Center);
                }
                if frames < 60 {
                    return None;
                }
                if frames == 60 {
                    self.ut_click("push:anyway", PointerButton::Primary);
                }
                wait!(ask(self).is_none() && probe_rect("push:ask").is_none() && !self.pj.busy.contains(&pid), "UI: \"Push anyway\" sends, and the question is gone");
                let there = self.push_git(&["log", "-1", "--format=%s", "main"], &bare);
                self.ut_check("UI: \"Push anyway\" sends, and the question is gone", there == "Notes for the delivery", there);
                Some(END)
            }
            _ => {
                self.look_set(ctx, Look::default());
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                self.start_page();
                Some(signintest::SIGN_STAGE)
            }
        }
    }
}
