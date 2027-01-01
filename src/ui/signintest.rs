// UI test: a PC without the makers' programs (signin.rs). One button gets Claude Code through the updater and opens its sign-in
// by itself; a failure stands there with "Try again"; Google's program comes from Google. The updater, the programs and
// Windows' installer are stand-ins: nothing is fetched, installed or signed in.
use super::super::look::{Look, PALETTES};
use super::super::pickui::Fly;
use super::super::projui::Tab;
use super::super::sign_words;
use super::*;
pub(super) const SIGN_STAGE: u32 = 950;
/// width, height, palette, light, its word in the picture's name
const LOOKS: [(f32, f32, &str, bool, &str); 3] = [(1180.0, 800.0, "kyoto-dusk", false, "1180-kyoto"), (1180.0, 800.0, "yuzu-grove", true, "1180-yuzu"), (640.0, 420.0, "yuzu-grove", true, "640-yuzu")];

impl App {
    fn sign_bin(&self, name: &str) -> PathBuf {
        self.be.cfg.claude_bin.with_file_name(name)
    }
    fn sign_state(&self, prov: &str) -> String {
        self.pj.catalogue.iter().find(|m| m["provider"] == json!(prov)).map(|m| str_of(m, "signin").to_string()).unwrap_or_default()
    }
    /// how often the stand-in updater was asked to fetch Claude Code
    fn sign_gets(&self) -> usize {
        std::fs::read_to_string(self.be.cfg.state_dir.join("updates").join("fake-log.jsonl")).unwrap_or_default().lines().filter(|l| l.contains("[\"install\", \"claude\"]")).count()
    }
    pub(super) fn ut_sign(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        const END: u32 = SIGN_STAGE + 19;
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 25.0 {
                        let what = format!("timed out at stage {}: words {:?}, claude {}, gemini {}, alert {:?}, opened {:?}", stage, sign_words(ctx, "claude"), self.sign_state("claude"), self.sign_state("gemini"), self.alert, self.signed);
                        self.ut_check($name, false, what);
                        self.ut_shoot(&format!("fail-sign-{}.png", stage));
                        return Some(END);
                    }
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        match stage - SIGN_STAGE {
            0 => {
                let tool = std::env::current_exe().ok().and_then(|e| e.ancestors().map(|d| d.join("test").join("fake-updates.py")).find(|p| p.is_file())).unwrap_or_default();
                unsafe { std::env::set_var("QD_UPDATES_PY", tool) };
                let _ = std::fs::remove_file(self.be.cfg.claude_config.join("fake-signed-in"));
                let gone = ["claude.mjs", "agy.mjs"].iter().all(|f| std::fs::rename(self.sign_bin(f), self.sign_bin(&format!("{}.away", f))).is_ok());
                self.ut_check("UI: (setup) a PC without Claude's and Google's programs", gone, format!("{:?}", self.be.cfg.claude_bin));
                self.be.claude_check();
                self.be.gemini_check();
                self.signed.clear();
                self.start_page();
                self.choose("local", "fake-endpoint");
                self.ut.as_mut().unwrap().look = 0;
                next
            }
            // the model panel says it on the row of the maker
            1 => {
                if frames < 70 {
                    return None;
                }
                if frames == 70 {
                    self.pick.open = Some(Fly::Model);
                }
                wait!(frames > 110 && probe_rect("signin:claude").is_some(), "UI: the model panel has a row for Claude without its program");
                let (w, line, on) = sign_words(ctx, "claude");
                self.ut_check("UI: without the program the button reads \"Get Claude and sign in\", with where it comes from under it", w == "Get Claude and sign in" && line.contains("npm") && line.contains("Anthropic") && on, format!("{} / {}", w, line));
                self.ut_check("UI: ... and the model panel shows that line whole", probe_rect("claude:line").is_some() && cleantest::faults(ctx).is_empty(), format!("{:?}", cleantest::faults(ctx)));
                let g = sign_words(ctx, "gemini");
                self.ut_check("UI: ... and for Gemini \"Get it from Google\"", g.0 == "Get it from Google" && g.1.contains("Google") && g.2, format!("{:?}", g));
                self.ut_shoot("sign-panel.png");
                next
            }
            // the Team tab has the same button
            2 => {
                // (this part run alone: there is no project whose team could be looked at)
                if self.pj.projects.is_empty() {
                    return next;
                }
                if frames == 1 {
                    let proj = self.ut.as_ref().unwrap().tls.get("demo-proj").cloned().or_else(|| self.pj.projects.first().map(|p| str_of(p, "id").to_string())).unwrap_or_default();
                    self.pick.open = None;
                    self.select(&proj);
                    self.open_tab(&proj, Tab::Team);
                }
                if frames < 40 {
                    return None;
                }
                wait!(ut_still("claude:enter"), "UI: the Team tab has the button too");
                self.ut_check("UI: the Team tab has the button and its line too", probe_rect("claude:line").is_some(), String::new());
                self.ut_shoot("sign-team.png");
                next
            }
            // the setup page: three makers, whole and in sight in every look
            3 => {
                let n = self.ut.as_ref().unwrap().look;
                let Some((w, h, pal, light, word)) = LOOKS.get(n).copied() else { return next };
                if frames == 1 {
                    self.look_set(ctx, Look { palette: PALETTES.iter().position(|p| p.id == pal).unwrap_or(0), light, tex: None, gradient: true });
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                    self.pages_away();
                    self.set_open("accounts");
                }
                if frames < 60 {
                    return None;
                }
                wait!(ut_still("sub:gemini") && ["claude:enter", "gemini:enter", "gemini:again", "sub:codex", "sub:devin", "svc:deepseek:add"].iter().all(|k| probe_rect(k).is_some()), "UI: the setup page has \"Use an account you have\"");
                let page = ctx.content_rect();
                let shown = self.look.look.light == light && PALETTES[self.look.look.palette].id == pal && (page.width() - w).abs() < 2.0;
                let narrow = ["claude:enter", "gemini:enter"].iter().all(|k| probe_rect(k).is_some_and(|r| page.contains_rect(r) && r.width() < 220.0));
                let (cut, said) = (cleantest::faults(ctx), cleantest::words(ctx));
                self.ut_check(&format!("UI: \"Use an account you have\" names Claude, Gemini, Codex, Devin and DeepSeek ({})", word), ["Claude", "Gemini", "Codex", "Devin", "DeepSeek"].iter().all(|m| said.iter().any(|t| t == m)), format!("{:?}", said));
                self.ut_check(&format!("UI: \"Use an account you have\" is whole, its buttons as wide as their words ({})", word), shown && narrow && cut.is_empty(), format!("{:?} {:?}", page, cut));
                self.ut_shoot(&format!("sign-setup-{}.png", word));
                self.ut.as_mut().unwrap().look = n + 1;
                Some(stage)
            }
            // one press: the updater runs, and says how far it is where the button was
            4 => {
                wait!(ut_still("claude:enter"), "UI: Get Claude and sign in can be pressed");
                self.ut_check("UI: nothing is fetched before the owner's press", self.sign_gets() == 0 && self.signed.is_empty(), format!("{} {}", self.sign_gets(), self.signed));
                self.ut_click("claude:enter", PointerButton::Primary);
                next
            }
            5 => {
                let (w, line, on) = sign_words(ctx, "claude");
                wait!(line.contains("Installing Claude Code"), "UI: the button says that Claude is on its way, and what happens");
                self.ut_check("UI: while Claude is on its way the button waits", w == "Getting Claude..." && !on, format!("{} / {}", w, line));
                self.ut_shoot("sign-getting.png");
                next
            }
            6 => {
                let (w, line, on) = sign_words(ctx, "claude");
                wait!(w == "Try again", "UI: a failed install says so where the button is");
                self.ut_check("UI: a failed install: the reason stands there with \"Try again\", and no sign-in was opened", line.contains("npm could not install it") && on && self.signed.is_empty(), format!("{} / {}", line, self.signed));
                next
            }
            7 => {
                wait!(probe_rect("claude:line").is_some() && ut_still("claude:enter"), "UI: Try again can be pressed");
                self.ut_shoot("sign-failed.png");
                self.ut_click("claude:enter", PointerButton::Primary);
                next
            }
            // no second press: when the program is here, its sign-in opens
            8 => {
                wait!(!self.signed.is_empty() && self.getting.is_none(), "UI: when Claude has come, its sign-in opens by itself");
                let s = std::mem::take(&mut self.signed);
                self.ut_check("UI: when Claude has come, its sign-in opens by itself, the maker's own program and nothing else", s == self.be.cfg.llm_root.join(crate::os::says("claude-signin.cmd", "claude-signin.sh")).to_string_lossy() && self.sign_gets() == 2, format!("{} after {} installs", s, self.sign_gets()));
                next
            }
            9 => {
                wait!(self.sign_state("claude") == "not-signed-in" && sign_words(ctx, "claude").0 == "Sign in", "UI: from then on the button reads \"Sign in\"");
                wait!(ut_still("gemini:enter"), "UI: Get it from Google can be pressed");
                self.ut_click("gemini:enter", PointerButton::Primary);
                next
            }
            // Google's program: Windows' installer in a window of its own, no terms accepted by us; then it is found without a restart
            10 => {
                wait!(!self.signed.is_empty(), "UI: Get it from Google opens Windows' installer");
                let s = std::mem::take(&mut self.signed);
                self.ut_check("UI: Get it from Google opens Windows' installer with Google's program and accepts nothing for the owner", if cfg!(unix) { s == crate::signin::GOOGLE_PAGE } else { s.contains("winget.exe\" install --id Google.AntigravityCLI -e --source winget") && !s.contains("accept") }, s);
                self.ut_check("UI: (setup) Google's program has come", std::fs::rename(self.sign_bin("agy.mjs.away"), self.sign_bin("agy.mjs")).is_ok(), String::new());
                next
            }
            11 => {
                if self.sign_state("gemini") == "missing" {
                    wait!(ut_still("gemini:again"), "UI: Check again stands beside Gemini");
                    if frames % 60 == 0 {
                        self.ut_click("gemini:again", PointerButton::Primary);
                    }
                }
                wait!(matches!(self.sign_state("gemini").as_str(), "not-signed-in" | "signed-in"), "UI: Check again finds Google's program without a restart");
                self.ut_check("UI: Check again finds Google's program without a restart", self.be.updates_job().is_null(), self.sign_state("gemini"));
                // the owner has signed in (the stand-in knows it by this file)
                let _ = std::fs::write(self.be.cfg.claude_config.join("fake-signed-in"), "ui test");
                self.be.claude_check();
                next
            }
            // signed in: from here one press leads to the message box
            12 => {
                wait!(self.sign_state("claude") == "signed-in" && ut_still("claude:chat"), "UI: signed in, the setup page offers \"Start a chat\"");
                self.ut_shoot("sign-done.png");
                self.ut.as_mut().unwrap().look = 0;
                next
            }
            // (one more account of Claude's, and the page as it was: accountstest.rs)
            13 => {
                self.ut_accs_setup(ctx, el)?;
                wait!(ut_still("claude:chat"), "UI: signed in, (again) \"Start a chat\"");
                self.ut_click("claude:chat", PointerButton::Primary);
                next
            }
            14 => {
                wait!(!self.pj.setup.open && self.cur.is_none() && self.chosen().id.contains("opus"), "UI: \"Start a chat\" opens the message box with Claude chosen");
                self.ut_check("UI: \"Start a chat\" opens the message box with Claude chosen", probe_rect("msgbox").is_some(), self.chosen().label);
                let _ = std::fs::remove_file(self.be.cfg.claude_config.join("fake-signed-in"));
                next
            }
            // Devin: signed in, its row says which of its models stand in the menus, and more of them are chosen there
            15 => {
                if frames == 1 {
                    // (the looks before ended in the smallest window; the list and its search box are asked for together)
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                    let h = &self.be.cfg.devin_home;
                    let _ = std::fs::create_dir_all(h).and_then(|_| std::fs::write(h.join("fake-signed-in"), "ui test"));
                    self.be.devin_check();
                    self.set_open("accounts");
                }
                wait!(self.sign_state("devin") == "signed-in" && ut_still("devin:choose"), "UI: Devin signed in: the setup page offers its models");
                self.ut_check("UI: Devin signed in: the row says which of its models stand in the menus", cleantest::words(ctx).iter().any(|w| w.starts_with("In your menus: SWE-2.1")), format!("{:?}", cleantest::words(ctx)));
                self.ut_click("devin:choose", PointerButton::Primary);
                next
            }
            16 => {
                wait!(ut_still("devinmodel:kimi-k3") && probe_rect("devin:find").is_some(), "UI: Devin: every model of the account can be ticked there");
                let cut = cleantest::faults(ctx);
                self.ut_check("UI: Devin: the list of its models is whole, each with what it costs the plan", cut.is_empty() && cleantest::words(ctx).iter().any(|w| w.contains("High cost")), format!("{:?}", cut));
                self.ut_shoot("sign-devin.png");
                self.ut_click("devinmodel:kimi-k3", PointerButton::Primary);
                next
            }
            17 => {
                let has = |a: &Self| a.be.catalogue().iter().any(|m| m["provider"] == json!("devin") && m["id"] == json!("kimi-k3"));
                wait!(has(self), "UI: Devin: a ticked model comes into the menus");
                self.ut_check("UI: Devin: a ticked model comes into the menus", self.pj.devin.msg.is_none(), format!("{:?}", self.pj.devin.msg));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 420.0)));
                next
            }
            18 => {
                if frames < 60 {
                    return None;
                }
                let (page, cut) = (ctx.content_rect(), cleantest::faults(ctx));
                self.ut_check("UI: Devin: the same list is whole in the smallest window", (page.width() - 640.0).abs() < 2.0 && cut.is_empty(), format!("{:?} {:?}", page, cut));
                self.ut_shoot("sign-devin-640.png");
                let _ = self.be.devin_tick("kimi-k3", false);
                let _ = std::fs::remove_file(self.be.cfg.devin_home.join("fake-signed-in"));
                self.pj.devin = Default::default();
                self.be.devin_check();
                Some(END)
            }
            _ => {
                for f in ["claude.mjs", "agy.mjs"] {
                    if !self.sign_bin(f).is_file() {
                        let _ = std::fs::rename(self.sign_bin(&format!("{}.away", f)), self.sign_bin(f));
                    }
                }
                self.be.claude_check();
                self.be.gemini_check();
                (self.signing, self.getting, self.alert) = (vec![], None, None);
                self.look_set(ctx, Look::default());
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 800.0)));
                self.pj.setup.open = false;
                self.pj.upd.open = false;
                self.start_page();
                // (these two parts alone: QD_UITEST_FROM=935)
                let only = crate::ui::uitest::alone(|v| v == pushtest::PUSH_STAGE.to_string());
                Some(if only { END_STAGE } else { modetest::MODE_STAGE })
            }
        }
    }
}
