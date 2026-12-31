// UI test: the team that sets itself up (autoui.rs): the switch and the choice on the Team page, the card before it starts, what the chat
// shows of it with its Undo, who set which role, and the short form for a new project
use super::*;
use crate::arch::ToolCtx;
use crate::autoteam::{self, Aim};
use crate::ui::projui::{NewProj, Tab};
pub(super) const TEAM_STAGE: u32 = 2090;
static SHOT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static IDS: std::sync::Mutex<(String, String)> = std::sync::Mutex::new((String::new(), String::new()));
static SAID: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

impl App {
    fn ut_plan() -> Value {
        json!({"tool": "team_plan", "why": "A small game about paper boats needs somebody who writes it and somebody who plays it", "test_command": "node test.mjs", "roles": [
            {"name": "coder", "job": "Writes the game", "why": "Writes the boats, the water and the wind"},
            {"name": "judge", "job": "Looks at every piece", "why": "Plays each piece before it goes in"}]})
    }
    pub(super) fn ut_team(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let only = crate::ui::uitest::alone(|v| v == TEAM_STAGE.to_string());
        let end = if only { END_STAGE } else { tastetest::TASTE_STAGE };
        macro_rules! wait {
            ($cond:expr, $name:expr) => {{
                if !$cond {
                    if el > 17.0 && SHOT.swap(stage, std::sync::atomic::Ordering::SeqCst) != stage {
                        self.ut_shoot(&format!("fail-team-{}.png", stage));
                    }
                    if el > 20.0 {
                        let more = format!("timed out at stage {}: cur {:?} alert {:?} words {:?}", stage, self.cur, self.alert, cleantest::words(ctx).iter().take(90).collect::<Vec<_>>());
                        self.ut_check($name, false, more);
                        return Some(TEAM_STAGE + 19);
                    }
                    ctx.request_repaint();
                    return None;
                }
            }};
        }
        let next = Some(stage + 1);
        let (pid, sid) = IDS.lock().unwrap().clone();
        let words = || cleantest::words(ctx).join("\n");
        let rec = self.be.lock().projects.recs.get(&pid).cloned().unwrap_or_default();
        let team = rec["roster"].as_array().map_or(0, |l| l.len());
        // (the short form: a company's model was used last, and another one is signed in)
        let form = |a: &mut App| {
            let m = |p: &str, id: &str, l: &str| json!({"provider": p, "id": id, "label": l, "enabled": true, "ready": true, "signin": "signed-in", "levels": []});
            let l = vec![m("claude", "claude-opus-5-6", "Claude Opus 5.6"), m("codex", "gpt-6.3-astra", "GPT-6.3 Astra")];
            a.pick.cat["last"] = json!({"provider": "claude", "id": "claude-opus-5-6"});
            a.pick.cat["list"] = json!(l);
            a.pj.catalogue = l;
        };
        match stage - TEAM_STAGE {
            0 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                let dir = self.be.cfg.workspace.join("Paper boats");
                let _ = std::fs::create_dir_all(&dir);
                let p = self.be.project_create("Paper boats", &dir.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                let s = self.be.project_session_new(&p).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                *IDS.lock().unwrap() = (p.clone(), s.clone());
                self.ut_check("UI: team: (setup) a project with a chat", !s.is_empty(), String::new());
                self.pages_away();
                self.select(&p);
                self.open_tab(&p, Tab::Team);
                next
            }
            1 => {
                wait!(ut_still("team:auto") && el > 1.0, "UI: team: the Team page has the switch");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: team: off in a project that exists, and nothing else of it is there", !autoteam::on(&rec) && probe_rect("team:aim:good").is_none() && words().contains("the architect works alone") && f.is_empty(), format!("{:?}", f));
                self.ut_click("team:auto", PointerButton::Primary);
                next
            }
            2 => {
                wait!(autoteam::on(&rec) && ut_still("team:aim:best") && el > 0.6, "UI: team: a press switches it on, and the choice appears");
                let f = cleantest::faults(ctx);
                self.ut_check("UI: team: Good at first, with what it means", Aim::of(&rec) == Aim::Good && words().contains("Up to six roles") && words().contains("the architect picks them") && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("team-switch.png");
                next
            }
            3 => {
                wait!(el > 0.4, "UI: team: (setup) the picture");
                self.ut_click("team:aim:best", PointerButton::Primary);
                next
            }
            4 => {
                wait!(Aim::of(&rec) == Aim::Best && words().contains("The strongest models"), "UI: team: another choice is kept, and says what it means");
                self.select(&sid);
                let (be, ctx2) = (self.be.clone(), ToolCtx::lead(&self.be, &pid, &sid));
                std::thread::spawn(move || {
                    let v = be.run_tool_as(&ctx2, &App::ut_plan());
                    *SAID.lock().unwrap() = str_of(&v, "text").to_string();
                });
                next
            }
            5 => {
                wait!(probe_keys("allow:own-").len() == 1 && ut_still(&probe_keys("allow:own-")[0].0) && el > 0.8, "UI: team: in Manual its card stands in the chat first");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: team: the card says who joins, why, and the test command, and nothing has changed yet",
                    ["Work with this team?", "paper boats needs somebody", "coder, ", "Writes the boats", "judge, ", "Tests run with: node test.mjs"].iter().all(|x| w.contains(x)) && team == 0 && f.is_empty(), format!("{:?} {}", f, w.chars().take(900).collect::<String>()));
                self.ut_shoot("team-card.png");
                next
            }
            6 => {
                wait!(el > 0.4, "UI: team: (setup) the picture");
                self.ut_click(&probe_keys("allow:own-")[0].0.clone(), PointerButton::Primary);
                next
            }
            7 => {
                let said = SAID.lock().unwrap().clone();
                wait!(team == 2 && !said.is_empty(), "UI: team: a yes makes the team");
                self.ut_check("UI: team: both on the model of this PC, the test command named by the architect", said.starts_with("Done (t-") && rec["roster"][0]["by"] == json!("auto") && rec["tests"]["by"] == json!("architect"), said.clone());
                // (the stand-in model did not call it, so its step is put into the chat by hand)
                let args = App::ut_plan();
                for mut v in [json!({"t": "toolcall", "args": args}), json!({"t": "tool_start", "args": args}), json!({"t": "tool_end", "text": said, "isError": false})] {
                    (v["sid"], v["id"], v["name"]) = (json!(sid), json!("ui-team"), json!("team_plan"));
                    self.be.emit(v);
                }
                next
            }
            8 => {
                wait!(probe_keys("team:undo:").len() == 1 && ut_still(&probe_keys("team:undo:")[0].0) && el > 0.8, "UI: team: the chat shows what was set up, with Undo");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: team: with one line for each role and the test command", w.contains("Its team") && w.contains("Plays each piece") && w.contains("Tests run with") && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("team-chat.png");
                next
            }
            9 => {
                wait!(el > 0.4, "UI: team: (setup) the picture");
                self.ut_click(&probe_keys("team:change:")[0].0.clone(), PointerButton::Primary);
                next
            }
            10 => {
                wait!(self.pj.tab == Tab::Team && ut_still("team:undo") && el > 1.0, "UI: team: \"Change\" leads to the Team page, where the last change stands too");
                let r = self.be.project_set_roster(&pid, &[{
                    let mut c = rec["roster"][0].clone();
                    c["job"] = json!("Writes the game and its sounds");
                    c
                }, rec["roster"][1].clone()]);
                self.ut_check("UI: team: (setup) one role changed by hand", r.is_ok(), format!("{:?}", r.err()));
                next
            }
            11 => {
                // (with other chats waiting and a shorter window the roles lie below what is in sight: each is looked for)
                wait!(probe_rect("team:undo").is_none() && ut_still("role:0:whose") && el > 0.8, "UI: team: after a change by hand there is nothing to take back");
                let w = words();
                self.ut_check("UI: team: a role changed by hand says so", w.contains("Set by you, so the architect leaves it as it is."), String::new());
                next
            }
            12 => {
                wait!(ut_still("role:1:whose"), "UI: team: (setup) the next role");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: team: the other one says that the architect set it", w.contains("Set by the architect: Plays each piece") && f.is_empty(), format!("{:?}", f));
                self.ut_shoot("team-roles.png");
                next
            }
            // ---- a new project from one question
            13 => {
                wait!(el > 0.4, "UI: team: (setup) the picture");
                // ---- first: a maker that is not in the project yet (byword.rs), on a card and by hand
                static STEP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                let step = STEP.load(std::sync::atomic::Ordering::SeqCst);
                let to = |n: u8| STEP.store(n, std::sync::atomic::Ordering::SeqCst);
                let let_in = rec["boundary"]["providers"].to_string().contains("codex");
                let be0 = self.be.clone();
                let astra = || be0.catalogue().into_iter().find(|r| r["provider"] == json!("codex") && r["signin"] == json!("signed-in")).unwrap_or_default();
                if step == 0 {
                    // (Codex's sign-in of the test, away again when it is done)
                    let _ = std::fs::create_dir_all(&self.be.cfg.codex_home).and_then(|_| std::fs::write(self.be.cfg.codex_home.join("fake-signed-in"), "ui test"));
                    let _ = self.be.codex_check();
                    let m = astra();
                    self.ut_check("UI: let in: (setup) another maker is signed in", m.is_object(), String::new());
                    self.select(&sid);
                    let (be, ctx2, id) = (self.be.clone(), ToolCtx::lead(&self.be, &pid, &sid), str_of(&m, "id").to_string());
                    std::thread::spawn(move || be.run_tool_as(&ctx2, &json!({"tool": "team_plan", "why": "The boats need an eye for how it feels", "roles": [{"name": "creative-director", "job": "Says how it should feel", "model": id}]})));
                    to(1);
                }
                if step == 1 {
                    wait!(probe_keys("deny:own-").len() == 1 && ut_still(&probe_keys("deny:own-")[0].0), "UI: let in: a card stands in the chat");
                    let (w, f) = (words(), cleantest::faults(ctx));
                    self.ut_check("UI: let in: the card asks for just that, says what a yes means, and has \"Let it in\" and \"No\"",
                        ["Let ChatGPT into this project?", "is a model of OpenAI", "the files it reads in this project", "creative-director, ", "Let it in", "No"].iter().all(|x| w.contains(x)) && !w.contains("Work with this team?") && f.is_empty() && !let_in, format!("{:?} {}", f, w.chars().take(1500).collect::<String>()));
                    self.ut_shoot("let-card.png");
                    to(2);
                }
                if step == 2 {
                    wait!(el > 2.0, "UI: let in: (setup) the picture");
                    self.ut_click(&probe_keys("deny:own-")[0].0.clone(), PointerButton::Primary);
                    to(3);
                }
                if step == 3 {
                    wait!(probe_keys("deny:own-").is_empty(), "UI: let in: a no takes the card away");
                    self.ut_check("UI: let in: after a no nobody is let in and nobody joins", !let_in && team == 2, rec["boundary"].to_string());
                    self.select(&pid);
                    self.open_tab(&pid, Tab::Team);
                    let mut l = rec["roster"].as_array().cloned().unwrap_or_default();
                    l[1]["model"] = json!({"provider": "codex", "id": astra()["id"]});
                    self.let_do(&pid, crate::ui::projui::LetAgain::Roles { draft: l.clone(), save: l }, None);
                    to(4);
                }
                if step == 4 {
                    wait!(ut_still("confirm:let"), "UI: let in: a model of it chosen by hand brings the question");
                    let (w, f) = (words(), cleantest::faults(ctx));
                    self.ut_check("UI: let in: with the project's name and what it means, and nothing is changed before the answer", w.contains("Let ChatGPT into \"Paper boats\"?") && w.contains("is a model of OpenAI") && !let_in && f.is_empty(), format!("{:?}", f));
                    self.ut_shoot("let-hand.png");
                    to(5);
                }
                if step == 5 {
                    wait!(el > 5.0, "UI: let in: (setup) the picture");
                    self.ut_click("confirm:let", PointerButton::Primary);
                    to(6);
                }
                if step < 6 {
                    ctx.request_repaint();
                    return None;
                }
                wait!(let_in && rec["roster"][1]["model"]["provider"] == json!("codex") && self.confirm.is_none(), "UI: let in: one press lets it in and makes the change");
                let _ = std::fs::remove_file(self.be.cfg.codex_home.join("fake-signed-in"));
                let _ = self.be.codex_check();
                form(self);
                self.pj.dlg = Some(NewProj { simple: true, wish: "A game about paper boats".into(), ..Default::default() });
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 420.0)));
                next
            }
            14 => {
                form(self);
                wait!(ut_still("np:also:codex") && el > 1.0, "UI: team: the short form asks how much it may use, and who else may work on it");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: team: whole in a small window; nobody else is ticked", w.contains("Up to six roles") && !w.contains("DeepSeek") && f.is_empty() && self.pj.dlg.as_ref().is_some_and(|d| d.providers.is_empty() && d.aim == Aim::Good), format!("{:?}", f));
                self.ut_shoot("team-form.png");
                next
            }
            15 => {
                form(self);
                wait!(el > 0.4 && ut_still("np:also:codex"), "UI: team: (setup) the picture");
                self.ut_click("np:also:codex", PointerButton::Primary);
                next
            }
            16 => {
                form(self);
                wait!(self.pj.dlg.as_ref().is_some_and(|d| d.providers.contains("codex")) && ut_still("np:aim:quick"), "UI: team: a tick lets the other company in");
                self.ut_click("np:aim:quick", PointerButton::Primary);
                next
            }
            17 => {
                form(self);
                wait!(self.pj.dlg.as_ref().is_some_and(|d| d.aim == Aim::Quick) && ut_still("np:cancel"), "UI: team: Quick is one press");
                self.ut_click("np:cancel", PointerButton::Primary);
                next
            }
            // ---- the brief that the architect wrote from a few words (fillin.rs)
            18 => {
                // (one stage with four steps: the numbers up to 2109 are all used)
                static STEP: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
                let step = STEP.load(std::sync::atomic::Ordering::SeqCst);
                let to = |n: u8| STEP.store(n, std::sync::atomic::Ordering::SeqCst);
                wait!(self.pj.dlg.is_none() && el > 0.4, "UI: brief: (setup) the form is closed");
                if step == 0 {
                    to(1);
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                    self.select(&sid);
                    let args = json!({"text": format!("**What it is**\nA game about paper boats, for children. (my choice)\n\n**What the first version can do**\n{}", (1..=14).map(|n| format!("- Boat number {n} sets off")).collect::<Vec<_>>().join("\n")), "try": ["Open index.html", "Press Start: a boat sets off"]});
                    let said = format!("{}the first brief of this project.", crate::fillin::TAKEN);
                    for mut v in [json!({"t": "toolcall", "args": args}), json!({"t": "tool_start", "args": args}), json!({"t": "tool_end", "text": said, "isError": false})] {
                        (v["sid"], v["id"], v["name"]) = (json!(sid), json!("ui-brief"), json!(crate::fillin::NAME));
                        self.be.emit(v);
                    }
                }
                if step == 2 {
                    wait!(words().contains("Boat number 14") && ut_still("brief:change:ui-brief"), "UI: brief: a press shows all of a long one");
                    to(3);
                    self.ut_click("brief:change:ui-brief", PointerButton::Primary);
                }
                if step >= 2 {
                    wait!(self.pj.tab == Tab::Memory, "UI: brief: \"Change\" opens the brief");
                    return next;
                }
                wait!(ut_still("brief:all:ui-brief") && el > 1.4, "UI: brief: the chat shows what it will be, with Change");
                let (w, f) = (words(), cleantest::faults(ctx));
                self.ut_check("UI: brief: what it is, what was decided for the person, and how one sees that it works", ["What it will be", "A game about paper boats, for children. (my choice)", "How you see that it works", "2. Press Start: a boat sets off", "Show all of it"].iter().all(|x| w.contains(x)) && !w.contains("Boat number 14") && f.is_empty(), format!("{:?} {}", f, w.chars().take(900).collect::<String>()));
                self.ut_shoot("brief-chat.png");
                to(2);
                self.ut_click("brief:all:ui-brief", PointerButton::Primary);
                ctx.request_repaint();
                None
            }
            _ => {
                wait!(el > 0.5, "UI: team: (setup) the end");
                self.pj.dlg = None;
                let _ = self.be.project_delete(&pid);
                self.alert = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1280.0, 860.0)));
                self.start_page();
                Some(end)
            }
        }
    }
}
