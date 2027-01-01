// Max mode's page, and the flame in the top bar that says on every page that it is on (maxmode.rs). One press shows what goes off, a second
// one restarts, with ten seconds to think again.
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::maxmode::Start;
use crate::core::truthy;
use crate::util::ago;
use eframe::egui::{self, RichText, Sense, vec2};
use vabrik_phone::flame::{FLAME, flame};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// seconds between the press and the restart
const THINK: u64 = 10;

#[derive(Default)]
pub struct MaxUi {
    pub open: bool,
    pub on: bool,
    pub view: Option<Value>,
    pub looking: bool,
    /// switching, or giving back
    pub busy: bool,
    /// when Windows was asked to restart: a program may hold that up, or the person may call it off, and then the page is there again
    asked: Option<Instant>,
    /// what the owner leaves on, by id
    pub keep: HashSet<String>,
    extras: bool,
    one: bool,
    pub(super) why: Option<String>,
    /// the restart comes when this runs out; `true`: into max mode, `false`: out of it
    pub count: Option<(Instant, bool)>,
}
/// what a press on the page came back with
#[derive(Clone, Copy, PartialEq)]
pub enum Did {
    Look,
    Enter,
    /// everything is back; `true`: and Windows restarts
    Leave(bool),
    Restart,
}

fn gb(v: &Value) -> String {
    format!("{:.1} GB", v.as_f64().unwrap_or(0.0) / 1e9)
}

impl App {
    pub(super) fn max_open(&mut self) {
        // (it stands where the Updates page and its kin stand)
        self.updates_open();
        self.max.open = true;
        self.max_look();
    }
    fn max_look(&mut self) {
        if !self.max.looking {
            self.max.looking = true;
            self.op(Op::Max(Did::Look), |be| Ok(be.max_view()));
        }
    }
    /// it was switched, here or by the way back outside the window
    pub(super) fn max_is(&mut self, on: bool) {
        self.max.on = on;
        if self.max.open {
            self.max.looking = false;
            self.max_look();
        }
    }
    pub(super) fn on_max(&mut self, did: Did, r: Result<Value, String>) {
        let m = &mut self.max;
        m.busy = false;
        match (did, r) {
            (Did::Look, Ok(v)) => {
                (m.looking, m.on) = (false, truthy(&v["on"]));
                if !m.on && m.view.as_ref().is_none_or(|o| truthy(&o["on"])) {
                    // what they left on the last time stays on; the first time, what the PC needs
                    let known = v["keeps"]["keep"].is_array();
                    m.keep = v["keeps"]["keep"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                    if !known {
                        m.keep = starts(&v).into_iter().filter(|s| !s.stays.is_empty()).map(|s| s.id).collect();
                    }
                    (m.extras, m.one) = (v["keeps"]["extras"] != json!(false), v["keeps"]["oneScreen"] == json!(true));
                }
                m.view = Some(v);
            }
            (Did::Enter, Ok(_)) => (m.count, m.why) = (Some((Instant::now(), true)), None),
            (Did::Leave(again), Ok(_)) => {
                (m.count, m.why) = (again.then(|| (Instant::now(), false)), None);
                if !again {
                    self.slash_say("Everything is as it was. What starts with Windows comes back at the next restart.".into());
                }
            }
            (Did::Restart, Ok(_)) => (m.busy, m.asked) = (true, Some(Instant::now())),
            (_, Err(e)) => (m.why, m.looking, m.count) = (Some(e), false, None),
        }
    }
    /// the flame: on every page, in every width, for as long as it is on
    pub(super) fn max_flame(&mut self, ui: &mut egui::Ui) {
        if !self.max.on {
            return;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(24.0, 26.0), Sense::click());
        if resp.hovered() {
            ui.painter().rect_filled(r, SMALL, alpha(FLAME, 0.16));
        }
        flame(ui.painter(), r.center(), 17.0, FLAME);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Max mode is on"));
        probe("max:flame", &resp);
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Max mode is on: other programs stay off, so your models get the PC. Click for the way back to normal").clicked() {
            self.max_open();
        }
    }
    /// the restart when its seconds are over, on whatever page the owner is
    pub(super) fn max_tick(&mut self, ctx: &egui::Context) {
        if let Some(t) = self.max.asked {
            ctx.request_repaint_after(Duration::from_secs(5));
            if t.elapsed() >= Duration::from_secs(60) {
                (self.max.asked, self.max.busy) = (None, false);
            }
        }
        let Some((t, _)) = self.max.count else { return };
        ctx.request_repaint_after(Duration::from_millis(250));
        if t.elapsed() >= Duration::from_secs(THINK) && !self.max.busy {
            (self.max.count, self.max.busy) = (None, true);
            self.op(Op::Max(Did::Restart), |be| be.max_restart());
        }
    }
    pub(super) fn max_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(GAP);
        intro(ui, "Windows starts again with as little as possible beside Vabrik, so your models get the memory and the graphics card. One press brings everything back.",
            "What starts with Windows is switched off the way Task Manager does it. Nothing is deleted or uninstalled, and how it all stood is written down first. Protection against viruses always stays on. After the restart you sign in as usual and Vabrik opens by itself.");
        ui.add_space(GAP);
        if let Some((t, into)) = self.max.count {
            return self.max_count(ui, THINK.saturating_sub(t.elapsed().as_secs()).max(1), into);
        }
        if let Some(w) = self.max.why.clone() {
            notice(ui, "error", None, &w, &[]);
            ui.add_space(GAP);
        }
        let Some(v) = self.max.view.clone() else {
            ui.horizontal(|ui| {
                dot(ui, "working");
                muted(ui, "Checking what starts with this PC", 13.5);
            });
            return;
        };
        if truthy(&v["on"]) { self.max_in(ui, &v) } else { self.max_out(ui, &v) }
        ui.add_space(WIDE);
    }
    fn max_count(&mut self, ui: &mut egui::Ui, left: u64, into: bool) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 30.0), Sense::hover());
            flame(ui.painter(), r.center(), 26.0, if into { FLAME } else { MUTED() });
            ui.label(RichText::new(format!("Windows restarts in {}", if left == 1 { "1 second".into() } else { format!("{} seconds", left) })).font(display(20.0)).color(TEXT()));
        });
        muted(ui, if into { "Vabrik opens again when you have signed in." } else { "Everything is switched back. Vabrik opens again when you have signed in." }, 13.5);
        ui.add_space(GAP);
        ui.horizontal(|ui| {
            let b = primary(ui, true, "Restart now");
            probe("max:now", &b);
            if b.clicked() {
                (self.max.count, self.max.busy) = (None, true);
                self.op(Op::Max(Did::Restart), |be| be.max_restart());
            }
            let b = button(ui, true, "Not now");
            probe("max:no", &b);
            if b.on_hover_text(if into { "Switches everything back on" } else { "Everything is switched back already. What starts with Windows comes back at the next restart" }).clicked() {
                self.max.count = None;
                if into {
                    self.max.busy = true;
                    self.op(Op::Max(Did::Leave(false)), |be| be.max_leave(false));
                } else {
                    self.max_look();
                }
            }
        });
    }
    /// it is on: what that brought, and the way back
    fn max_in(&mut self, ui: &mut egui::Ui, v: &Value) {
        let up = truthy(&v["started"]);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(26.0, 30.0), Sense::hover());
            flame(ui.painter(), r.center(), 26.0, FLAME);
            let t = if up { "Max mode is on" } else { "Ready, but Windows has not restarted yet" };
            let r = ui.label(RichText::new(t).font(display(20.0)).color(TEXT()));
            probe("max:is", &r);
        });
        let n = v["off"].as_u64().unwrap_or(0);
        muted(ui, format!("{} {} off since {}.", n, if n == 1 { "program stays" } else { "programs stay" }, ago(v["at"].as_u64().unwrap_or(0))), 13.5);
        ui.add_space(GAP);
        if let Some(a) = v["after"].as_array().filter(|_| up) {
            for (i, name) in ["Memory", "Graphics card"].iter().enumerate() {
                if v["before"][i].as_f64().unwrap_or(0.0) > 0.0 && a.get(i).is_some_and(|x| x.as_f64().unwrap_or(0.0) > 0.0) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(*name).color(MUTED()));
                        ui.label(RichText::new(format!("{} in use after the start, {} before", gb(&a[i]), gb(&v["before"][i]))).color(TEXT()));
                    });
                }
            }
            ui.add_space(GAP);
        } else if up {
            muted(ui, "Windows is still starting up. The result is shown here in a minute.", 13.0);
            ui.ctx().request_repaint_after(Duration::from_secs(5));
            ui.add_space(GAP);
        }
        let free = !self.max.busy;
        ui.horizontal(|ui| {
            if !up {
                let b = primary(ui, free, "Restart into max mode");
                probe("max:go", &b);
                if b.clicked() {
                    self.max.count = Some((Instant::now(), true));
                }
            } else {
                let b = primary(ui, free, "Restart back to normal");
                probe("max:back", &b);
                if b.clicked() {
                    self.max.busy = true;
                    self.op(Op::Max(Did::Leave(true)), |be| be.max_leave(true));
                }
            }
            let b = button(ui, free, if up { "Back to normal at the next restart" } else { "Switch everything back" });
            probe("max:later", &b);
            if b.clicked() {
                self.max.busy = true;
                self.op(Op::Max(Did::Leave(false)), |be| be.max_leave(false));
            }
        });
        ui.add_space(GAP);
        muted(ui, format!("If Vabrik should ever not start: \"{}\" in its folder does the same.", crate::maxmode::BACK), 12.5);
    }
    /// it is off: what would go off
    fn max_out(&mut self, ui: &mut egui::Ui, v: &Value) {
        if v["real"] == json!(false) {
            notice(ui, "warn", None, "Vabrik was started from inside another app, and what it changes in Windows' settings would stay in that app. Close Vabrik, start it from the Start menu, and open this page again.", &[]);
            return;
        }
        let all = starts(v);
        let (free, held): (Vec<&Start>, Vec<&Start>) = all.iter().partition(|s| !s.locked);
        let off: Vec<String> = free.iter().filter(|s| !self.max.keep.contains(&s.id)).map(|s| s.id.clone()).collect();
        let open: Vec<&str> = v["open"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let busy = v["busy"].as_u64().unwrap_or(0);
        if busy > 0 {
            notice(ui, "warn", None, &format!("{} working. The restart stops {}.", if busy == 1 { "A chat is".into() } else { format!("{} chats are", busy) }, if busy == 1 { "it" } else { "them" }), &[]);
            ui.add_space(TIGHT);
        }
        let stops: Vec<&str> = v["stops"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        if !open.is_empty() || !stops.is_empty() {
            let l: Vec<&str> = open.iter().chain(&stops).copied().collect();
            let r = ui.scope(|ui| notice(ui, "info", None, &format!("The restart closes what is open: {}. Save your work there first.", l.join(", ")), &[])).response;
            probe("max:open", &r);
            ui.add_space(TIGHT);
        }
        ui.horizontal(|ui| {
            let b = primary(ui, !self.max.busy && !self.max.looking, "Restart into max mode");
            probe("max:go", &b);
            if b.clicked() {
                self.max.busy = true;
                let keep: Vec<String> = self.max.keep.iter().cloned().collect();
                let (extras, one, off) = (self.max.extras, self.max.one, off.clone());
                self.op(Op::Max(Did::Enter), move |be| be.max_enter(&off, &keep, extras, one));
            }
            if self.max.busy || self.max.looking {
                dot(ui, "working");
                muted(ui, if self.max.busy { "Switching" } else { "Looking" }, 13.0);
            }
        });
        ui.add_space(WIDE);
        heading(ui, "Stays off in max mode");
        muted(ui, "Untick what should start as usual.", 13.0);
        ui.add_space(TIGHT);
        if free.is_empty() {
            muted(ui, "Nothing of yours starts with Windows.", 13.5);
        }
        for s in &free {
            ui.horizontal(|ui| {
                let mut on = !self.max.keep.contains(&s.id);
                let r = tick(ui, !self.max.busy, &mut on, RichText::new(&s.name).font(sans(14.0)));
                probe(&format!("max:s:{}", s.id), &r);
                let r = if s.exe.is_empty() { r } else { r.on_hover_text(&s.exe) };
                if r.changed() {
                    if on { self.max.keep.remove(&s.id) } else { self.max.keep.insert(s.id.clone()) };
                }
                let note = if !s.stays.is_empty() { s.stays.as_str() } else if s.kind == crate::maxmode::Kind::All { "Starts for everybody, so it is closed after you sign in" } else { "" };
                if !note.is_empty() {
                    muted(ui, note, 12.5);
                }
            });
        }
        let r = tick(ui, !self.max.busy, &mut self.max.extras, RichText::new("Windows' own extras").font(sans(14.0)));
        probe("max:extras", &r);
        r.on_hover_text("Widgets, Phone Link, Edge in the background, Game Bar, Copilot, Teams and OneDrive: closed after you sign in, unless one of their windows is open");
        let n = v["screens"].as_u64().unwrap_or(1);
        let r = tick(ui, !self.max.busy, &mut self.max.one, RichText::new(if n > 1 { "Use only the main screen, at 1920 x 1080" } else { "Show the screen at 1920 x 1080" }).font(sans(14.0)));
        probe("max:one", &r);
        r.on_hover_text("Leaves more of the graphics card to your models. Your screens come back as they are now");
        if !held.is_empty() {
            ui.add_space(GAP);
            heading(ui, "Always stays on");
            muted(ui, held.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "), 13.5);
        }
    }
}
fn starts(v: &Value) -> Vec<Start> {
    serde_json::from_value(v["starts"].clone()).unwrap_or_default()
}
