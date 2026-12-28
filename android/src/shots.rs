// The simulator's walk through the app, for tests and pictures: it pairs, visits each screen, presses what a finger would,
// and saves every screen as phone-<name>.png.
use super::*;

/// the simulator's screenshot run (tests): pair, then visit each screen and save it as phone-<name>.png
pub struct Shots {
    dir: PathBuf,
    addr: String,
    code: String,
    step: usize,
    frames: u32,
    since: f64,
    pending: Option<Arc<Mutex<Option<Result<(), String>>>>>,
    saved: usize,
    /// a press of the pointer to come: (where, down or up)
    press: Vec<(egui::Pos2, bool)>,
    /// lines of the talk before a message was sent
    said: usize,
    /// the show-room instead of the walk (show.rs)
    pub(super) show: bool,
    pub result: Arc<Mutex<Option<Result<usize, String>>>>,
}
impl Shots {
    pub fn new(dir: PathBuf, addr: String, code: String) -> Shots {
        Shots { dir, addr, code, step: 0, frames: 0, since: 0.0, pending: None, saved: 0, press: vec![], said: 0, show: false, result: Arc::new(Mutex::new(None)) }
    }
    pub fn show(dir: PathBuf) -> Shots {
        Shots { show: true, ..Shots::new(dir, String::new(), String::new()) }
    }
    /// a moment for the screen to settle (what moves has to arrive), then the picture
    fn take(&mut self, ctx: &egui::Context, now: f64, name: &str) {
        self.frames += 1;
        if self.frames == 1 {
            self.since = now;
        }
        if self.frames < 8 || now - self.since < 0.7 {
            return ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let file = self.dir.join(format!("{}.png", name));
        let slot = Arc::new(Mutex::new(None));
        self.pending = Some(slot.clone());
        let c2 = ctx.clone();
        ctx.request_screenshot(move |img| {
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(save_png(&file, &img));
            c2.request_repaint();
        });
    }
    pub(super) fn pairs_with(&self) -> (String, String) {
        (self.addr.clone(), self.code.clone())
    }
    /// a finger on the glass: down in one frame, up in the next
    pub(super) fn input(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if self.press.is_empty() {
            return;
        }
        let (pos, pressed) = self.press.remove(0);
        raw.events.push(egui::Event::PointerMoved(pos));
        raw.events.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        ctx.request_repaint();
    }
}

/// every picture of the walk, in its order, and what the PC has to know for it
const WALK: &[(&str, &str)] = &[
    ("phone-pair", ""),
    ("phone-paired", ""),
    ("phone-home", ""),
    ("phone-menu", ""),
    ("phone-model", "chats"),
    ("phone-plus", ""),
    ("phone-project", ""),
    ("phone-files-run", "files"),
    ("phone-session", ""),
    ("phone-steps", ""),
    ("phone-files", "files"),
    ("phone-files-sent", "files"),
    ("phone-needs", ""),
    ("phone-board", ""),
    ("phone-timeline", ""),
    ("phone-pages", "pages"),
    ("phone-changes", "work"),
    ("phone-team", "team"),
    ("phone-pc", ""),
];

impl PhoneApp {
    pub(super) fn shots_tick(&mut self, ctx: &egui::Context) {
        #[cfg(not(target_os = "android"))]
        if self.shots.as_ref().is_some_and(|x| x.show) {
            return self.show_tick(ctx);
        }
        let first_pid = self.projects.as_ref().and_then(|p| p["list"].as_array().and_then(|a| a.first()).map(|x| s(x, "id").to_string()));
        let pid = first_pid.unwrap_or_default();
        let first_sid = self.sessions.get(&pid).and_then(|v| v["list"].as_array().and_then(|a| a.first()).map(|x| s(x, "id").to_string()));
        let said = |me: &PhoneApp| me.tx.as_ref().map_or(0, |t| t.items.len());
        let ready = |me: &PhoneApp, name: &str, before: usize| match name {
            "phone-paired" => me.compare.is_some(),
            "phone-home" => me.projects.is_some() && me.needs.is_some() && me.sessions.contains_key(""),
            "phone-model" => me.catalog.is_some(),
            "phone-project" => me.sessions.contains_key(&pid),
            "phone-session" => said(me) > 0,
            // picked by a press on the +, and all of them on the PC and looked at
            "phone-files" => me.place().is_some_and(|p| me.files.of(&p).next().is_some() && me.files.whole(&p)),
            // sent by a press on Send: they are off the box, and the message is in the talk with its answer
            "phone-files-sent" => me.files.chips.is_empty() && !me.busy.iter().any(|b| b.starts_with("send@")) && said(me) >= before + 2 && !me.tx.as_ref().is_some_and(|t| t.working),
            "phone-needs" => me.needs.is_some(),
            "phone-board" => me.boards.contains_key(&pid),
            "phone-timeline" => me.timelines.contains_key(&pid),
            "phone-pages" => me.pages.contains_key(&pid),
            "phone-changes" => me.works.contains_key(&pid),
            "phone-team" => me.teams.contains_key(&pid),
            _ => true,
        };
        // (a PC from before a thing has no picture of it; once connected, what it knows does not change)
        let knows = |me: &PhoneApp, step: usize| WALK.get(step).is_none_or(|(_, need)| need.is_empty() || me.can(need));
        let at = |step: usize| WALK.get(step).map_or("", |x| x.0);
        let now = ctx.input(|i| i.time);
        let up = matches!(self.conn, Conn::Up { .. });
        let step = self.shots.as_ref().map_or(0, |sh| sh.step);
        let name = at(step);
        let step_ready = self.shots.as_ref().is_none_or(|sh| ready(self, name, sh.said) && sh.press.is_empty());
        let known = knows(self, step);
        let errs = format!("conn {:?}; errors {:?}; files {:?}", self.conn, self.errors, self.files.chips.iter().map(|c| (&c.name, &c.at)).collect::<Vec<_>>());
        let Some(sh) = self.shots.as_mut() else { return };
        if sh.since == 0.0 {
            sh.since = now;
        }
        let end = |sh: &Shots, r: Result<usize, String>| {
            *sh.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        };
        // a shot being saved: when it is, go on to the next screen (only then, so the shot shows this one)
        let mut gone_on = up && !known && sh.pending.is_none();
        if let Some(p) = sh.pending.clone() {
            let done = p.lock().unwrap_or_else(|e| e.into_inner()).take();
            match done {
                Some(Ok(())) => {
                    sh.pending = None;
                    sh.saved += 1;
                    gone_on = true;
                }
                Some(Err(e)) => return end(sh, Err(e)),
                None => return ctx.request_repaint_after(std::time::Duration::from_millis(50)),
            }
        }
        if gone_on {
            (sh.step, sh.frames, sh.since) = (step + 1, 0, now);
            self.walk_on(name, &pid, first_sid);
            return ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        if step >= WALK.len() {
            return end(sh, Ok(sh.saved));
        }
        if !step_ready {
            if now - sh.since > 40.0 {
                return end(sh, Err(format!("step {} ({}) not ready in 40 s; {}", step, name, errs)));
            }
            return ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        sh.take(ctx, now, name);
    }
    /// the show-room: one state after the other, each with a moment to settle
    #[cfg(not(target_os = "android"))]
    fn show_tick(&mut self, ctx: &egui::Context) {
        let now = self.now();
        ctx.request_repaint_after(std::time::Duration::from_millis(40));
        let Some(sh) = self.shots.as_mut() else { return };
        let done = sh.pending.as_ref().and_then(|p| p.lock().unwrap_or_else(|e| e.into_inner()).take());
        match done {
            Some(Ok(())) => (sh.pending, sh.saved, sh.step, sh.frames) = (None, sh.saved + 1, sh.step + 1, 0),
            Some(Err(e)) => {
                *sh.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err(e));
                return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None if sh.pending.is_some() => return,
            None => {}
        }
        let (step, saved) = (sh.step, sh.saved);
        let Some(name) = self.scene(step) else {
            if let Some(sh) = &self.shots {
                *sh.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(saved));
            }
            return ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        };
        if let Some(sh) = self.shots.as_mut() {
            sh.take(ctx, now, &format!("show-{}", name));
        }
    }
    /// from the picture `name` to the next one
    fn walk_on(&mut self, name: &str, pid: &str, first_sid: Option<String>) {
        // a finger on something the last frame drew
        let press = |me: &mut PhoneApp, what: &str| {
            let r = me.spots.borrow().get(what).copied();
            if let (Some(r), Some(sh)) = (r, me.shots.as_mut()) {
                sh.press = vec![(r.center(), true), (r.center(), false)];
            }
        };
        let pid = pid.to_string();
        match name {
            "phone-pair" => {
                self.pair_busy = true;
                let addr = self.pair_addr.clone();
                self.net.send(Cmd::Pair { addr, code: self.pair_code.clone(), form: "phone", name: "Pixel (simulator)".into(), relay: false });
            }
            "phone-paired" => {
                self.compare = None;
                self.go_root(Screen::Home);
            }
            "phone-home" => press(self, "menu"),
            "phone-menu" => {
                self.drawer = false;
                if self.can("chats") {
                    self.open_sheet(Sheet::Model(None));
                }
            }
            "phone-model" => self.open_sheet(Sheet::Plus),
            "phone-plus" => {
                self.sheet_off = true;
                self.go(Screen::Project(pid));
            }
            "phone-project" => self.files_show(&format!("pid:{}", pid)),
            "phone-files-run" => {
                self.files_clear();
                if let Some(sid) = first_sid {
                    self.go(Screen::Session(sid));
                }
            }
            "phone-session" => press(self, "steps"),
            "phone-steps" => {
                self.open.clear();
                let place = self.place().unwrap_or_default();
                if self.takes_files() {
                    self.attach(&place, files::Origin::Files);
                }
            }
            "phone-files" => {
                let n = self.tx.as_ref().map_or(0, |t| t.items.len());
                if let Some(sh) = self.shots.as_mut() {
                    sh.said = n;
                }
                let place = self.place().unwrap_or_default();
                self.drafts.insert(place, "What do these files say?".into());
                press(self, "Send");
            }
            "phone-files-sent" => self.go_root(Screen::Needs),
            "phone-needs" => {
                self.go_root(Screen::Project(pid.clone()));
                self.go(Screen::Board(pid));
            }
            "phone-board" => {
                self.go_back();
                self.go(Screen::Timeline(pid));
            }
            "phone-timeline" if self.can("pages") => self.go(Screen::Pages(pid)),
            "phone-pages" if self.can("work") => self.go(Screen::Changes(pid)),
            "phone-changes" if self.can("team") => self.go(Screen::Team(pid)),
            "phone-team" => self.go_root(Screen::Pc),
            _ => {}
        }
    }
}
