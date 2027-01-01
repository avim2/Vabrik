// UI test: the Look panel. Every palette is put on by clicking its card, in dark and in light; the choice reaches the colours
// and the file; the owner's look from before is back at the end.
use super::super::look::{self, Look, PALETTES};
use super::super::theme;
use super::*;
pub(super) const LOOK_STAGE: u32 = 640;
/// the ones photographed over a conversation (the first of each pair) and on the start page
const SHOTS: [(usize, bool, Option<&str>); 9] =
    [(0, true, None), (4, false, None), (1, false, None), (9, false, None), (18, true, None), (6, true, None), (28, false, None), (25, true, None), (20, false, Some("engraving"))];

impl App {
    pub(super) fn ut_look(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        self.ut_check($name, false, format!("timed out after {} s at stage {} ({:?})", $secs, stage, self.look.look));
                        self.ut_shoot("fail-look.png");
                        return Some(self.ut_look_end(ctx));
                    }
                    return None;
                }
            }};
        }
        // the whole test in another look (QD_UITEST_LOOK): nothing to choose here
        if std::env::var("QD_UITEST_LOOK").is_ok() && stage == LOOK_STAGE {
            return Some(self.ut_look_end(ctx));
        }
        let kept = |s: &App| Look::load(&s.be.cfg.state_dir) == s.look.look;
        match stage - LOOK_STAGE {
            0 => {
                self.ut_check("UI: Look: Vabrik's own colours are there to begin with", self.look.look == Look::default() && theme::BG() == egui::Color32::from_rgb(0x14, 0x1b, 0x19), format!("{:?}", self.look.look));
                self.ut_shoot("look-before.png");
                wait!(self.ut_click("set:look", PointerButton::Primary), 5.0, "UI: Look is a page of Settings");
                Some(stage + 1)
            }
            1 => {
                wait!(self.set_at() == Some(("look", "")) && probe_rect("look:vabrik").is_some(), 5.0, "UI: the Look page opens");
                if frames < 20 {
                    return None;
                }
                self.ut_shoot("look-panel.png");
                self.ut.as_mut().unwrap().look = 0;
                Some(stage + 1)
            }
            // every card, one after the other: the first round dark, the second light
            2 => {
                let n = self.ut.as_ref().unwrap().look;
                let (i, light) = (n % PALETTES.len(), n >= PALETTES.len());
                if n == PALETTES.len() * 2 {
                    self.ut_check("UI: Look: every palette goes on with a click, dark and light, and is kept", true, String::new());
                    return Some(stage + 1);
                }
                if self.look.look.light != light {
                    if self.inject.is_empty() && frames % 6 == 5 {
                        self.ut_click(if light { "look:Light" } else { "look:Dark" }, PointerButton::Primary);
                    }
                    wait!(false, 8.0, "UI: Look: Dark and Light");
                }
                if self.look.look.palette == i && self.inject.is_empty() {
                    let bg = theme::BG();
                    let l = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
                    if (l > 128.0) != light || !kept(self) {
                        self.ut_check("UI: Look: every palette goes on with a click, dark and light, and is kept", false, format!("{} light={} BG {:?} kept {}", PALETTES[i].id, light, bg, kept(self)));
                        return Some(self.ut_look_end(ctx));
                    }
                    if n == 4 {
                        self.ut_shoot("look-panel-dark.png");
                    } else if n == PALETTES.len() + 12 {
                        self.ut_shoot("look-panel-light.png");
                    } else if n == PALETTES.len() * 2 - 1 {
                        self.ut_shoot("look-panel-skies.png");
                    }
                    self.ut.as_mut().unwrap().look = n + 1;
                    return Some(stage);
                }
                if self.inject.is_empty() && frames % 6 == 5 {
                    self.ut_click(&format!("look:{}", PALETTES[i].id), PointerButton::Primary);
                }
                wait!(false, 8.0, &format!("UI: Look: the card of {}", PALETTES[i].name));
                None
            }
            3 => {
                if self.inject.is_empty() && frames % 6 == 5 {
                    self.ut_click("look:tex:halftone", PointerButton::Primary);
                }
                wait!(self.look.look.tex == Some("halftone") && kept(self), 8.0, "UI: Look: a texture");
                self.ut_check("UI: Look: a texture goes on with a click and is kept", true, String::new());
                Some(stage + 1)
            }
            4 => {
                if frames < 20 {
                    return None;
                }
                self.ut_shoot("look-panel-textures.png");
                wait!(self.ut_click("look:gradient", PointerButton::Primary), 5.0, "UI: Look: the gradient's switch");
                Some(stage + 1)
            }
            5 => {
                wait!(!self.look.look.gradient && kept(self), 5.0, "UI: Look: the gradient off");
                self.ut_key(Key::Escape, Modifiers::NONE);
                Some(stage + 1)
            }
            6 => {
                wait!(self.set_at().is_none(), 5.0, "UI: Look: Esc closes Settings");
                self.ut_check("UI: Look: the gradient can be switched off, and Esc closes Settings", true, String::new());
                self.ut.as_mut().unwrap().look = 0;
                Some(stage + 1)
            }
            // photographs: a conversation and the start page
            7 => {
                let n = self.ut.as_ref().unwrap().look;
                let (i, light, tex) = match SHOTS.get(n / 2) {
                    Some(s) => *s,
                    None => return Some(self.ut_look_end(ctx)),
                };
                if frames == 1 {
                    if n == 0 {
                        self.ut.as_mut().unwrap().req = self.cur.clone().unwrap_or_default();
                    }
                    self.look_set(ctx, Look { palette: i, light, tex: tex.and_then(|t| look::TEXTURES.iter().find(|x| **x == t).copied()), gradient: true });
                    let s = self.ut.as_ref().unwrap().req.clone();
                    if n % 2 == 1 || s.is_empty() { self.cur = None } else { self.select(&s) }
                }
                if frames < 25 {
                    return None;
                }
                if frames == 25 {
                    if n % 2 == 0 {
                        // (Vabrik's own colours have no picture, and so neither of them)
                        let got = (probe_rect("glow").is_some(), look::has_words(ctx));
                        self.ut_check("UI: Look: a palette glows behind the message box and under the owner's messages", got == (i != 0, i != 0), format!("{}: {:?}", PALETTES[i].id, got));
                    }
                    self.ut_shoot(&format!("look-{}-{}{}.png", if n % 2 == 1 { "start" } else { "chat" }, PALETTES[i].id, if light { "-light" } else { "" }));
                    return None;
                }
                if frames < 32 {
                    return None;
                }
                self.ut.as_mut().unwrap().look = n + 1;
                Some(stage)
            }
            _ => Some(self.ut_look_end(ctx)),
        }
    }
    fn ut_look_end(&mut self, ctx: &egui::Context) -> u32 {
        self.set_close();
        self.look_set(ctx, Look::default());
        if std::env::var("QD_UITEST_LOOK_ONLY").as_deref() == Ok("1") {
            return END_STAGE;
        }
        simpletest::SIMPLE_STAGE
    }
}
