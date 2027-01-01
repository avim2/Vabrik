// Voice chat in the window: the mic button (a click or F9 starts and stops, or it is held; takeui.rs), the level meter and mode switch beside
// the message box, the "listening" and "speaking" chips in the top bar, and the Voice page of Settings (devices, which voice,
// speed, pitch, hands-free silence, keep-audio, the owner's word lists, more voices to download, making one from a description). Recognised speech becomes an ordinary message
// in the open conversation; the open conversation's agent (the architect, or a plain session's agent) is the only one
// that speaks. Cards are announced, never answered by voice.
use super::theme::*;
use super::App;
use crate::util::str_of;
use crate::voice::engine::{Cmd, Engine, Opts};
use crate::voice::route::{Router, Say};
use crate::voice::text::{command, Command};
use crate::voice::natural::{self, Now, Where};
use crate::voice::voices::{self, Mine};
use crate::voice::{keep, Event, Mode, Settings, SttDevice};
use eframe::egui::{self, Key, RichText, Sense};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[derive(Default)]
pub struct VoiceUi {
    pub settings: Settings,
    pub engine: Option<Engine>,
    pub router: Router,
    pub ready: bool,
    pub gpu: bool,
    pub error: Option<String>,
    pub level: f32,
    pub listening: bool,
    pub in_turn: bool,
    /// hands-free: where the person was when they began to speak, now and for what is still being read
    began: Option<Option<String>>,
    said_at: std::collections::VecDeque<Option<String>>,
    pub devices: Option<(Vec<String>, Vec<String>)>,
    /// spoken messages per session (texts as sent), from state\voice\marks.json and this run
    pub spoken: HashMap<String, HashSet<String>>,
    /// a spoken message sent before its session had an id (a new session); marked once the id is known
    pub pending_mark: Option<(String, u64)>,
    /// what is being said into the box, and the next time of talking when that began before the last words were there (takeui.rs)
    pub take: Option<super::takeui::Take>,
    pub then: Option<super::takeui::Take>,
    pub turn: u64,
    /// since when the microphone button is down, and whether what stands in the box was said
    pub pressed: Option<f64>,
    pub drafted: bool,
    pub parts: u32,
    ptt_key: bool,
    pub last_stt_ms: Option<u64>,
    pub last_first_audio_ms: Option<u64>,
    /// how long Whisper and the small voice took to come into memory, once they did
    pub load_ms: (Option<u64>, Option<u64>),
    /// for the tests: what was heard, announced, interrupted, kept
    pub heard: Vec<String>,
    pub announced: Vec<String>,
    pub interrupted: Vec<(String, u64, usize)>,
    pub kept: Vec<std::path::PathBuf>,
    pub refused_card_words: u32,
    /// sentences sent to the voice, per reply (to say where an interruption landed)
    said: HashMap<u64, Vec<String>>,
    status: String,
    /// the owner ended the reading themself: the chat says nothing about it
    hushed: std::cell::Cell<bool>,
    /// the voices that are here (id, name, group), and when that was looked at
    pub list: Vec<(String, String, &'static str)>,
    listed: f64,
    /// the names for sounds: the first click on Delete asks for a second one; what went wrong with the switch
    sounds_drop: bool,
    sounds_error: String,
    pub learned: super::learnedui::LearnedUi,
    /// what the updater knows about voices (voices.py)
    pub packs: Value,
    looked: bool,
    /// a voice from a description: the words, the one being made, the one that was made, its name, what went wrong
    pub about: String,
    making: Option<std::sync::mpsc::Receiver<Result<Mine, String>>>,
    pub made: Option<Mine>,
    pub name: String,
    make_error: String,
    seed: u32,
    /// what the chosen voice takes from the graphics card: (the voice and the card it was looked up for, the words)
    cost: Option<((String, u64), Option<String>)>,
}

impl VoiceUi {
    pub fn ptt_held(&self) -> bool {
        self.take.as_ref().is_some_and(|t| !t.over) || self.then.as_ref().is_some_and(|t| !t.over)
    }
    /// the chat that a first message made: what was said since on the page it was sent from is for it
    pub(super) fn said_in(&mut self, from: &Option<String>, to: &str) {
        for p in self.said_at.iter_mut().chain(self.began.as_mut()).filter(|p| *p == from) {
            *p = Some(to.into());
        }
    }
    pub fn dbg_status(&self) -> String {
        self.status.clone()
    }
    pub fn new(state_dir: &Path) -> VoiceUi {
        VoiceUi { settings: Settings::load(state_dir), ..Default::default() }
    }
}

fn in_memory(ear: bool, gpu: bool, small: bool) -> &'static str {
    match (ear, gpu, small) {
        (false, _, false) => "Uses no memory until you speak or an answer is read aloud, and is unloaded after 15 minutes without use.",
        (true, true, false) => "In memory now: speech recognition, on the graphics card.",
        (true, false, false) => "In memory now: speech recognition, on the processor.",
        (false, _, true) => "In memory now: the small voice.",
        (true, true, true) => "In memory now: speech recognition, on the graphics card, and the small voice.",
        (true, false, true) => "In memory now: speech recognition, on the processor, and the small voice.",
    }
}

impl App {
    fn state_dir(&self) -> std::path::PathBuf {
        self.be.cfg.state_dir.clone()
    }

    /// start the engine when voice is on (models load in the background)
    pub(super) fn voice_start(&mut self) {
        if self.vc.engine.is_some() {
            return;
        }
        let llm = self.be.cfg.llm_root.clone();
        let c2 = self.ctx.clone();
        let o = Opts {
            models: crate::voice::models_dir(&llm),
            dll: crate::voice::ort_dll(&llm),
            test_audio: self.be.cfg.test_mode,
            qwen_flag: self.be.cfg.qwen_flag.clone(),
            natural: Where::new(&self.be.cfg),
            card_taken: {
                let be = self.be.clone();
                Box::new(move || be.card_taken())
            },
            rest: crate::voice::engine::REST,
            notify: std::sync::Arc::new(move || c2.request_repaint()),
        };
        self.vc.ready = false;
        self.vc.error = None;
        self.vc.status = "starting".into();
        self.vc.load_ms = (None, None);
        let e = Engine::start(o, self.vc.settings.clone());
        e.set_prompt(&self.voice_prompt());
        self.vc.engine = Some(e);
    }

    pub(super) fn voice_stop(&mut self) {
        self.vc.engine = None;
        self.vc.listening = false;
        self.vc.in_turn = false;
        self.vc.ready = false;
        self.vc.status.clear();
    }

    /// the voice choices came from another PC's settings file (moveui.rs)
    pub(super) fn voice_reload(&mut self) {
        self.vc.settings = Settings::load(&self.state_dir());
        self.voice_apply_settings();
    }
    fn voice_apply_settings(&mut self) {
        let sd = self.state_dir();
        let _ = self.vc.settings.save(&sd);
        if self.vc.settings.enabled {
            self.voice_start();
            if let Some(e) = &self.vc.engine {
                e.cmd(Cmd::Configure(self.vc.settings.clone()));
            }
        } else {
            self.voice_stop();
        }
        if self.vc.settings.keep_audio_days == 0 {
            keep::prune(&sd, 0);
        }
    }

    /// Whisper's initial prompt: names it should spell the way Vabrik does (project, roles, models, board titles)
    fn voice_prompt(&self) -> String {
        let mut words: Vec<String> = vec!["Vabrik".into(), "Qwen".into(), "Glimmer".into(), "Mythos".into(), "Opus".into(), "Neon".into(), "Claude".into(), "Gemini".into(), "Codex".into(), "Devin".into()];
        if let Some(p) = self.voice_project() {
            words.push(str_of(&p, "name").to_string());
            for r in p["roster"].as_array().cloned().unwrap_or_default() {
                words.push(str_of(&r, "name").to_string());
            }
            for t in p["board"].as_array().cloned().unwrap_or_default().iter().take(8) {
                words.push(str_of(t, "title").chars().take(60).collect());
            }
        }
        words.retain(|w| !w.trim().is_empty());
        format!("Vabrik voice chat. Names: {}.", words.join(", "))
    }

    /// the project whose architect chat is open, if any
    fn voice_project(&self) -> Option<std::sync::Arc<Value>> {
        let sid = self.cur_session()?;
        self.pj.projects.iter().find(|p| p["sessions"].as_array().map(|a| a.iter().any(|s| s == &json!(sid))).unwrap_or(false)).cloned()
    }

    /// sub-agent sessions of the voice's project -> role names (they never speak; their cards are announced)
    fn voice_roles(&self) -> HashMap<String, String> {
        let mut m = HashMap::new();
        if let Some(p) = self.voice_project() {
            for s in p["subs"].as_array().cloned().unwrap_or_default() {
                if let Some(sid) = s["sid"].as_str() {
                    m.insert(sid.to_string(), str_of(&s, "role").to_string());
                }
            }
        }
        m
    }

    /// a backend event, before the window applies it: the voice may speak or announce
    pub(super) fn voice_on_event(&mut self, ev: &Value) {
        if self.vc.engine.is_none() || !self.vc.settings.speak {
            // still track cards, so an approval word is never sent as a message while one waits
            if self.vc.engine.is_some() {
                let roles = if str_of(ev, "t") == "approval" { self.voice_roles() } else { HashMap::new() };
                let _ = self.vc.router.on_event(ev, &roles);
            }
            return;
        }
        let roles = if str_of(ev, "t") == "approval" { self.voice_roles() } else { HashMap::new() };
        self.vc.router.cards = self.vc.settings.cards;
        let says = self.vc.router.on_event(ev, &roles);
        for s in says {
            self.voice_say(s);
        }
    }

    fn voice_say(&mut self, s: Say) {
        let Some(e) = &self.vc.engine else { return };
        match s {
            Say::Sentence { id, idx, text } => {
                self.vc.said.entry(id).or_default().push(text.clone());
                e.say(id, idx, &text);
            }
            Say::Announce(text) => {
                self.vc.announced.push(text.clone());
                e.say(0, 0, &text);
            }
            Say::Card { id, text } => {
                self.vc.announced.push(text.clone());
                e.say(id, 0, &text);
            }
            Say::Forget(id) => e.forget(id),
        }
    }
    /// what is being read is out of date: Stop was pressed, or the next message went out
    pub(super) fn voice_hush(&self) {
        if let Some(e) = &self.vc.engine {
            e.wake();
            self.vc.hushed.set(e.playing());
            e.cmd(Cmd::StopSpeaking);
        }
    }

    /// every frame: keys, engine events, the router's target
    pub(super) fn voice_tick(&mut self, ctx: &egui::Context) {
        if self.vc.settings.enabled && self.vc.engine.is_none() && self.vc.error.is_none() {
            self.voice_start();
        }
        // the voice follows the open conversation; switching away stops what it was saying
        let target = self.cur_session();
        if self.vc.router.target != target {
            if let Some(e) = &self.vc.engine {
                if self.vc.router.target.is_some() {
                    e.cmd(Cmd::StopSpeaking);
                }
                e.set_prompt(&self.voice_prompt());
            }
            self.vc.router.attach(target.clone());
        }
        if let (Some((text, ms)), Some(sid)) = (self.vc.pending_mark.clone(), target.clone()) {
            keep::first_of(&self.state_dir(), &sid);
            keep::mark_spoken(&self.state_dir(), &sid, &text, ms);
            self.vc.spoken.entry(sid).or_default().insert(text);
            self.vc.pending_mark = None;
        }
        if self.vc.engine.is_none() {
            return;
        }
        // F9: the same as the mic button
        if self.vc.settings.mode == Mode::PushToTalk {
            let (down, up) = ctx.input(|i| (i.key_pressed(Key::F9), i.key_released(Key::F9)));
            if down && !self.vc.ptt_key {
                self.vc.ptt_key = true;
                self.voice_down();
            }
            if up && self.vc.ptt_key {
                self.vc.ptt_key = false;
                self.voice_let_go();
            }
        }
        self.take_tick();
        let evs: Vec<Event> = match &self.vc.engine {
            Some(e) => e.ev.try_iter().collect(),
            None => vec![],
        };
        for ev in evs {
            self.voice_event(ev);
        }
        if let Some(e) = &self.vc.engine {
            self.vc.level = *e.live.level.lock().unwrap();
            if e.live.listening.load(std::sync::atomic::Ordering::Relaxed) || e.live.speaking.load(std::sync::atomic::Ordering::Relaxed) || e.live.recognising.load(std::sync::atomic::Ordering::Relaxed) {
                ctx.request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
    }

    fn voice_event(&mut self, ev: Event) {
        match ev {
            Event::Loaded { ear: true, ms } => {
                self.vc.load_ms.0 = Some(ms);
                self.vc.gpu = self.vc.engine.as_ref().is_some_and(|e| e.live.gpu.load(std::sync::atomic::Ordering::Relaxed));
            }
            Event::Loaded { ms, .. } => self.vc.load_ms.1 = Some(ms),
            Event::Ready => {
                self.vc.ready = true;
                self.vc.status = "ready".into();
            }
            Event::Again => {
                self.vc.error = None;
                self.vc.status = "ready".into();
            }
            Event::Error(e) => {
                self.vc.said_at.pop_front();
                (self.vc.take, self.vc.then, self.vc.pressed) = (None, None, None);
                self.vc.error = Some(e.clone());
                self.vc.status = format!("voice error: {}", e);
            }
            Event::Listening(b) => self.vc.listening = b,
            Event::Level(l) => self.vc.level = l,
            Event::TurnStart => {
                self.vc.in_turn = true;
                self.vc.began = Some(self.cur.clone());
                self.vc.status = "listening...".into();
            }
            Event::TurnEnd { audio_ms } => {
                self.vc.in_turn = false;
                // (what is shorter is not read; and the talk key writes into the box while one speaks)
                if let Some(p) = self.vc.began.take().filter(|_| audio_ms >= 250 && self.vc.settings.mode != Mode::PushToTalk) {
                    self.vc.said_at.push_back(p);
                }
                self.vc.status = if audio_ms > 0 { "recognising...".into() } else { "too short, ignored".into() };
            }
            Event::Part { turn, n, text, whole } => self.voice_part(turn, n, &text, whole),
            Event::Quiet => {
                self.voice_quiet();
                self.toast = Some(("Nothing was said for a minute, so the microphone is off.".into(), self.now() + 6.0));
            }
            Event::Heard { turn, text, stt_ms, audio } => self.voice_heard(turn, text, stt_ms, audio),
            Event::Speaking { idx, first_audio_ms, .. } => {
                if idx == 0 {
                    self.vc.last_first_audio_ms = first_audio_ms;
                }
                self.vc.status = "speaking".into();
            }
            Event::SpokeAll { .. } => self.vc.status = "ready".into(),
            Event::Interrupted { id, idx } => {
                let Some(sid) = self.vc.router.target.clone() else { return };
                if self.vc.hushed.replace(false) || id == 0 || id >= crate::voice::engine::CARD {
                    return;
                }
                let said = self.vc.said.get(&id).and_then(|v| v.get(idx)).cloned().unwrap_or_default();
                keep::mark_interrupted(&self.state_dir(), &sid, id, idx, &said);
                self.vc.interrupted.push((sid.clone(), id, idx));
                if let Some(c) = self.convs.get_mut(&sid) {
                    c.apply(&json!({"t": "notice", "level": "info", "title": "Voice stopped:", "text": format!("you spoke, so the reply was not read past sentence {} (\"{}\"). The full reply is above.", idx + 1, said.chars().take(80).collect::<String>())}));
                }
            }
        }
    }

    /// what is said here stays text only: the folder of the open chat is a private one
    fn voice_private(&self) -> bool {
        let folder = self.cur_row().map(|r| str_of(r, "cwd").to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| self.folder.trim().to_string());
        !folder.is_empty() && self.be.forced_local(Path::new(&folder))
    }
    fn voice_heard(&mut self, turn: u64, text: String, stt_ms: u64, audio: Vec<f32>) {
        // (what the talk key heard stands in the box already)
        let take = if turn > 0 { self.take_ended(turn) } else { None };
        if turn > 0 && take.is_none() {
            return;
        }
        let text = self.vc.settings.apply_replace(&text);
        self.vc.last_stt_ms = Some(stt_ms);
        self.vc.heard.push(text.clone());
        // (another chat was opened while it was read: it is not sent there, and "stop" or "yes" was not meant for that one)
        if let Some(p) = (turn == 0).then(|| self.vc.said_at.pop_front()).flatten().filter(|p| *p != self.cur) {
            if let Command::Message(t) = command(&text, false) {
                self.draft_home(&p, super::draftui::Draft { msg: t, ..Default::default() });
                self.toast = Some(("Not sent: you said it while another chat was open. It stands in the message box there.".into(), self.now() + 8.0));
            }
            self.vc.status = "another chat is open now".into();
            return;
        }
        // keep the turn's audio only if the owner asked for it, and never for a private (local-only) folder
        let sid = self.cur_session().unwrap_or_else(|| keep::NEW.into());
        if let Some(f) = keep::keep_turn(&self.state_dir(), &sid, self.vc.settings.keep_audio_days, self.voice_private(), &audio) {
            self.vc.kept.push(f);
        }
        let began = crate::voice::cards::began(audio.len() as f32 / crate::voice::stt::SR as f32, stt_ms);
        drop(audio);
        // (with that setting on, a spoken yes or no answers a card that waits)
        if let Some(done) = self.vc.router.target.clone().and_then(|s| self.be.voice_card(&s, &text, began, None)) {
            let say = done.map(String::from).unwrap_or_else(|e| e);
            self.vc.status = say.trim_end_matches('.').to_lowercase();
            self.toast = Some((say.clone(), self.now() + 6.0));
            self.voice_say(Say::Announce(say));
            if take.is_some_and(|t| t.alone) {
                self.msg.clear();
            }
            return;
        }
        let mut what = command(&text, self.vc.router.card_waiting());
        match &take {
            // (words for Vabrik itself do not stay in the box; beside other words they are words)
            Some(t) if t.alone => {
                if !matches!(what, Command::Message(_)) {
                    self.msg.clear();
                }
            }
            Some(_) if !text.trim().is_empty() => what = Command::Message(text.clone()),
            _ => {}
        }
        match what {
            Command::Empty => self.vc.status = "heard nothing".into(),
            Command::Stop => {
                self.voice_hush();
                self.stop();
                self.vc.status = "stopped".into();
            }
            Command::More => {
                let v = self.vc.router.more();
                if v.is_empty() {
                    self.voice_say(Say::Announce("That was all of it.".into()));
                }
                for s in v {
                    self.voice_say(s);
                }
            }
            Command::CardWord => {
                // a misheard "allow" must never grant anything: cards are answered with a click
                self.vc.refused_card_words += 1;
                self.toast = Some(("Cards are answered with a click (Allow / Deny). The Voice settings can let a spoken yes or no answer them.".into(), self.now() + 6.0));
                self.voice_say(Say::Announce("Cards are answered with a click, not by voice.".into()));
            }
            Command::Message(_) if take.is_some() => {
                self.vc.drafted = true;
                self.vc.status = "press Enter to send".into();
                if take.is_some_and(|t| t.go) {
                    self.send();
                }
            }
            Command::Message(t) => {
                if self.vc.settings.review {
                    self.msg = [self.msg.trim_end(), t.as_str()].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" ");
                    self.focus_msg = true;
                    self.vc.status = "check the text, then press Enter".into();
                    return;
                }
                if !self.msg.trim().is_empty() {
                    // the owner was typing: put the words after the typed text instead of sending over it
                    self.msg = format!("{} {}", self.msg.trim_end(), t);
                    self.focus_msg = true;
                    return;
                }
                self.msg = t.clone();
                match self.cur_session() {
                    Some(sid) => {
                        keep::mark_spoken(&self.state_dir(), &sid, &t, stt_ms);
                        self.vc.spoken.entry(sid).or_default().insert(t);
                    }
                    None => self.vc.pending_mark = Some((t, stt_ms)),
                }
                self.send();
            }
        }
    }

    /// spoken-message texts of a session (marks file + this run)
    pub(super) fn voice_spoken(&mut self, sid: &str) -> HashSet<String> {
        if !self.vc.spoken.contains_key(sid) {
            let v: HashSet<String> = keep::spoken(&self.state_dir(), sid).into_iter().collect();
            self.vc.spoken.insert(sid.to_string(), v);
        }
        self.vc.spoken.get(sid).cloned().unwrap_or_default()
    }

    // ---------------------------------------------------------------- composer row

    /// the microphone beside the round button: a click begins and ends talking, or it is held (takeui.rs); hands-free, it shows that it
    /// listens. Voice chat that is off
    /// opens its window
    pub(super) fn voice_mic(&mut self, ui: &mut egui::Ui) {
        let on = self.vc.settings.enabled;
        let ptt = self.vc.settings.mode == Mode::PushToTalk;
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), if on && ptt { Sense::click_and_drag() } else { Sense::click() });
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        super::uitest::probe("voice:mic", &resp);
        if on && ptt && !self.vc.ptt_key {
            let down = resp.is_pointer_button_down_on();
            let id = resp.id.with("down");
            let was = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            ui.data_mut(|d| d.insert_temp(id, down));
            if down && !was {
                self.voice_down();
            } else if was && !down {
                self.voice_let_go();
            } else if resp.clicked() && !was {
                // (with the keyboard)
                self.voice_down();
                self.voice_let_go();
            }
        }
        let live = on && (self.vc.in_turn || self.vc.ptt_held());
        let lv = if on && self.vc.listening { (self.vc.level * 3.0).clamp(0.0, 1.0) } else { 0.0 };
        let hot = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus());
        let k = ease(ui.ctx(), resp.id.with("live"), live);
        let p = ui.painter();
        // how loud you are, as a ring that grows
        if lv > 0.02 {
            p.circle_filled(rect.center(), 18.0 + 5.0 * lv, alpha(if lv > 0.85 { WARN() } else { OK() }, 0.25));
        }
        p.circle_filled(rect.center(), 18.0, alpha(MENU_HOVER(), hot).lerp_to_gamma(alpha(BAD(), 0.30), k));
        let col = if live { BAD() } else if on && self.vc.listening { OK() } else { MUTED().lerp_to_gamma(TEXT(), hot) };
        p.text(rect.center(), egui::Align2::CENTER_CENTER, ic::MIC, icons(15.0), col);
        let name = if !on {
            "Talk instead of typing"
        } else if !self.vc.ready {
            "The voice is starting"
        } else if live && ptt {
            "Stop talking"
        } else if live {
            "Hearing you"
        } else if ptt {
            "Talk"
        } else {
            "Listening: just speak"
        };
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, live, name));
        let tip = if !on { "Talk instead of typing, and hear the answers" } else if !self.vc.ready { name } else if ptt { { if live { "Click to stop. The words stay in the box, and Enter sends them" } else { "Click to talk, click again to stop (or F9). Hold it to send when you let go" } } } else { "Hands-free: speech opens a turn, a pause ends it. Speaking stops the voice." };
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip);
        if !on && resp.clicked() {
            self.set_open("voice");
        }
    }
    /// in the + panel: the voice settings, and how you talk
    pub(super) fn voice_rows(&mut self, ui: &mut egui::Ui, done: &mut bool) {
        use super::pickui::{Row, row};
        let on = self.vc.settings.enabled;
        let r = row(ui, Row { icon: Some(ic::SPEAKER), name: "Voice", under: if on { "Voice settings: voice, speed, microphone" } else { "Talk, and hear the answers" }, note: if on { "on" } else { "" }, note_col: OK(), ..Default::default() }, 0.0);
        super::uitest::probe("voice:settings", &r);
        if r.clicked() {
            *done = true;
            self.set_open("voice");
        }
        if on {
            let ptt = self.vc.settings.mode == Mode::PushToTalk;
            let r = row(ui, Row { icon: Some(ic::MIC), name: if ptt { "Listen all the time" } else { "Talk with the microphone button or F9" }, under: if ptt { "Hands-free: just speak" } else { "Click to start and stop, or hold it" }, ..Default::default() }, 0.0);
            super::uitest::probe("voice:mode", &r);
            if r.clicked() {
                *done = true;
                self.vc.settings.mode = if ptt { Mode::HandsFree } else { Mode::PushToTalk };
                self.voice_apply_settings();
            }
        }
    }

    // ---------------------------------------------------------------- top bar chips

    pub(super) fn voice_chips(&mut self, ui: &mut egui::Ui) {
        if self.vc.engine.is_none() {
            return;
        }
        let speaking = self.vc.engine.as_ref().map(|e| e.live.speaking.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(false);
        if speaking {
            let r = chip(ui, "speaking", Some(LOGO2())).on_hover_text("Read out by a synthetic voice, made on this PC. It is not a person.");
            super::uitest::probe("voice:speakingchip", &r);
        }
        if self.vc.listening {
            let r = chip(ui, if self.vc.in_turn { "mic: hearing you" } else { "mic: listening" }, Some(BAD())).on_hover_ui(|ui| {
                // (asked only while the pointer is there)
                let days = self.vc.settings.keep_audio_days;
                ui.label(match days {
                    d if !keep::may_keep_audio(d, self.voice_private()) => "The microphone is open. Audio stays on this PC and is not kept.".to_string(),
                    1 => "The microphone is open. Audio stays on this PC and is deleted after 1 day.".into(),
                    d => format!("The microphone is open. Audio stays on this PC and is deleted after {} days.", d),
                });
            });
            super::uitest::probe("voice:listeningchip", &r);
        }
    }

    // ---------------------------------------------------------------- which voices there are
    /// look at what is on this PC, now and then while the window is open: a download that ended counts at once
    fn voice_list(&mut self) {
        let now = self.now();
        if now - self.vc.listed < 2.0 && self.vc.listed > 0.0 {
            return;
        }
        self.vc.listed = now;
        self.vc.packs = self.be.updates_voices();
        let l: Vec<_> = voices::list(&crate::voice::models_dir(&self.be.cfg.llm_root), &Where::new(&self.be.cfg)).into_iter().map(|v| (v.id, v.name, v.group)).collect();
        if l != self.vc.list {
            let first = self.vc.list.is_empty();
            self.vc.list = l;
            if !first && self.vc.settings.enabled {
                // (what could not start for a missing file may start now)
                if self.vc.error.take().is_some() {
                    self.voice_stop();
                }
                self.voice_apply_settings();
            }
        }
    }

    /// more voices: what is not here yet, with its size; nothing is downloaded but what the owner clicks
    fn voice_more(&mut self, ui: &mut egui::Ui) {
        let v = self.vc.packs.clone();
        let job = self.pj.upd.job.clone();
        let idle = !job.is_object();
        if v["list"].is_null() && idle && !self.vc.looked {
            self.vc.looked = true;
            self.updates_go(&["voices"], false, "Looking at the voices on this PC".into());
        }
        let list = v["list"].as_array().cloned().unwrap_or_default();
        let mut away: Vec<&Value> = list.iter().filter(|p| p["have"] != json!(true) && str_of(p, "id") != "sounds").collect();
        // what voice chat cannot do without comes first, then what suits this PC
        let need = |p: &Value| matches!(str_of(p, "id"), "small" | "listen");
        away.sort_by_key(|p| (!need(p), p["fits"] != json!(true)));
        let short = away.iter().any(|p| need(p));
        let suggest = away.iter().any(|p| p["id"] == v["best"]);
        if away.is_empty() {
            return;
        }
        let title = if short { "Voice chat needs a download" } else if suggest { "A better voice for this PC" } else { "More voices" };
        let mut order: Option<Vec<String>> = None;
        let must: Vec<&Value> = away.iter().copied().filter(|p| need(p)).collect();
        let r = egui::CollapsingHeader::new(RichText::new(title).font(sans(12.5))).id_salt("voice-more").default_open(short || suggest).show(ui, |ui| {
            if job.is_object() {
                ui.horizontal(|ui| {
                    if button(ui, true, "Stop").on_hover_text("What was downloaded so far is kept").clicked() {
                        self.updates_halt();
                    }
                    let t = Some(str_of(&job, "text")).filter(|t| !t.is_empty()).unwrap_or(str_of(&job, "what"));
                    ui.add(egui::Label::new(RichText::new(t).font(sans(12.5)).color(TEXT())).truncate());
                });
            }
            // (both halves of it with one press)
            if must.len() > 1 {
                ui.horizontal(|ui| {
                    let size: f64 = must.iter().filter_map(|p| p["left"].as_f64()).sum();
                    let b = primary(ui, idle, "Download both");
                    super::uitest::probe("voice:get:both", &b);
                    if b.clicked() {
                        order = Some(must.iter().map(|p| str_of(p, "id").to_string()).collect());
                    }
                    muted(ui, format!("{}, so that Vabrik listens and speaks", super::researchui::size(&json!(size as u64))), 12.0);
                });
                ui.add_space(TIGHT);
            }
            for p in &away {
                let id = str_of(p, "id");
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = button(ui, idle, "Download");
                        super::uitest::probe(&format!("voice:get:{}", id), &b);
                        if b.clicked() {
                            order = Some(vec![id.to_string()]);
                        }
                        muted(ui, super::researchui::size(&p["left"]), 12.0);
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(str_of(p, "name")).font(sans(13.0)).color(TEXT())).truncate());
                        });
                    });
                });
                let why = str_of(&v["why"], id);
                let note = if !why.is_empty() {
                    format!("{} It did not work last time: {}.", str_of(p, "what"), why.trim_end_matches('.'))
                } else if p["fits"] != json!(true) {
                    format!("{} It needs a graphics card with {} GB, which this PC does not have, so it would be slower than speech here.", str_of(p, "what"), p["card"])
                } else {
                    str_of(p, "what").to_string()
                };
                muted(ui, note, 11.0);
                ui.add_space(TIGHT);
            }
        });
        super::uitest::probe("voice:more", &r.header_response);
        if let Some(ids) = order {
            self.updates_go(&["voices-get", &json!(ids).to_string()], false, "Downloading a voice".into());
        }
    }

    /// names for the sounds in a file (voice\sounds.rs): an optional download with a switch and a way to delete it
    fn voice_sounds(&mut self, ui: &mut egui::Ui) {
        use crate::voice::sounds;
        let v = self.vc.packs.clone();
        let Some(p) = v["list"].as_array().and_then(|l| l.iter().find(|p| p["id"] == json!("sounds"))).cloned() else { return };
        let idle = !self.pj.upd.job.is_object();
        // (what lies on the disk counts, not what the updater saw last)
        let here = sounds::here(&self.be.cfg);
        let mut act = None;
        let r = egui::CollapsingHeader::new(RichText::new("Names for sounds").font(sans(12.5))).id_salt("voice-sounds").show(ui, |ui| {
            muted(ui, str_of(&p, "what"), 11.0);
            let why = str_of(&v["why"], "sounds");
            if !here && !why.is_empty() {
                muted(ui, format!("It did not work last time: {}.", why.trim_end_matches('.')), 11.0);
            }
            if here {
                let mut on = sounds::on(&self.be.cfg);
                let c = tick(ui, true, &mut on, RichText::new("Name the sounds in files I attach").font(sans(13.0)).color(TEXT()));
                super::uitest::probe("voice:sounds:on", &c);
                if c.changed() {
                    if let Err(e) = sounds::switch(&self.be.cfg, on) {
                        self.vc.sounds_error = e;
                    }
                }
            }
            ui.horizontal(|ui| {
                if here {
                    let sure = self.vc.sounds_drop;
                    let b = button(ui, idle, if sure { "Delete it" } else { "Delete" });
                    super::uitest::probe("voice:sounds:delete", &b);
                    if b.clicked() {
                        if sure {
                            act = Some("voices-drop");
                        }
                        self.vc.sounds_drop = !sure;
                    }
                    if sure {
                        let k = button(ui, true, "Keep");
                        super::uitest::probe("voice:sounds:keep", &k);
                        if k.clicked() {
                            self.vc.sounds_drop = false;
                        }
                        muted(ui, "Models still measure sounds without it.", 12.0);
                    }
                } else {
                    let b = button(ui, idle, "Download");
                    super::uitest::probe("voice:get:sounds", &b);
                    if b.clicked() {
                        act = Some("voices-get");
                    }
                    muted(ui, super::researchui::size(&p["left"]), 12.0);
                }
            });
            if !self.vc.sounds_error.is_empty() {
                muted(ui, self.vc.sounds_error.clone(), 11.0);
            }
        });
        super::uitest::probe("voice:sounds", &r.header_response);
        if let Some(a) = act {
            self.updates_go(&[a, "[\"sounds\"]"], false, if a == "voices-get" { "Downloading the names for sounds" } else { "Deleting the names for sounds" }.into());
        }
    }

    /// a new voice from a description
    fn voice_maker(&mut self, ui: &mut egui::Ui) {
        let place = Where::new(&self.be.cfg);
        if !place.speaks() {
            return;
        }
        if let Some(r) = self.vc.making.as_ref().and_then(|m| m.try_recv().ok()) {
            self.vc.making = None;
            match r {
                Ok(m) => {
                    if let (Some(e), Ok((x, sr))) = (&self.vc.engine, crate::voice::wav::read(&m.wav)) {
                        e.play(&x, sr);
                    }
                    self.vc.made = Some(m);
                }
                Err(e) => self.vc.make_error = e,
            }
        }
        let busy = self.vc.making.is_some();
        let mut go = false;
        let r = egui::CollapsingHeader::new(RichText::new("Make a voice").font(sans(12.5))).id_salt("voice-make").show(ui, |ui| {
            muted(ui, "Describe a voice that does not exist yet: age, pitch, pace, mood, where it speaks. Please do not name real people.", 11.0);
            let t = ui.add(egui::TextEdit::multiline(&mut self.vc.about).desired_rows(3).desired_width(440.0).hint_text("A calm older woman with a low, warm voice who takes her time"));
            super::uitest::probe("voice:about", &t);
            ui.horizontal(|ui| {
                let b = button(ui, !busy && self.vc.ready && self.vc.about.trim().chars().count() >= 8, if self.vc.made.is_some() { "Make another" } else { "Make it" });
                super::uitest::probe("voice:make", &b);
                go = b.clicked();
                if busy {
                    ui.add(egui::Spinner::new().size(14.0));
                    muted(ui, "This takes up to a minute.", 12.0);
                } else if !self.vc.ready {
                    muted(ui, "Switch voice chat on first, so that you can hear it.", 12.0);
                }
            });
            if !self.vc.make_error.is_empty() {
                ui.label(RichText::new(&self.vc.make_error).font(sans(12.0)).color(BAD()));
            }
            if let Some(m) = self.vc.made.clone().filter(|_| !busy) {
                ui.horizontal_wrapped(|ui| {
                    if button(ui, self.vc.engine.is_some(), "Hear it again").clicked() {
                        if let (Some(e), Ok((x, sr))) = (&self.vc.engine, crate::voice::wav::read(&m.wav)) {
                            e.play(&x, sr);
                        }
                    }
                    let n = ui.add(fit_field(ui, &mut self.vc.name, "The calm gardener", "Its name"));
                    super::uitest::probe("voice:name", &n);
                    let b = button(ui, !self.vc.name.trim().is_empty(), "Keep it");
                    super::uitest::probe("voice:keep", &b);
                    if b.clicked() {
                        match voices::keep(&place.state, &m, &self.vc.name) {
                            Ok(id) => {
                                (self.vc.made, self.vc.settings.voice, self.vc.listed) = (None, id, 0.0);
                                self.vc.name.clear();
                                self.vc.about.clear();
                            }
                            Err(e) => self.vc.make_error = e,
                        }
                    }
                });
            }
            let own: Vec<_> = self.vc.list.iter().filter(|v| v.2 == "Yours").cloned().collect();
            for (id, name, _) in own {
                ui.horizontal(|ui| {
                    let said = name.clone();
                    ui.label(RichText::new(name).font(sans(12.5)).color(TEXT()));
                    let b = button(ui, true, "Delete");
                    super::uitest::probe(&format!("voice:delete:{}", id), &b);
                    if b.clicked() {
                        self.confirm = Some(super::Confirm::Sure { text: format!("Delete the voice \"{}\"?\n\nIt cannot be brought back.", said), yes: "Delete".into(), what: super::Sure::Voice(id.clone()) });
                    }
                });
            }
        });
        super::uitest::probe("voice:maker", &r.header_response);
        if go {
            self.vc.make_error.clear();
            self.vc.seed = self.vc.seed.wrapping_mul(31).wrapping_add(crate::util::now_ms() as u32 % 9973) % 1_000_000;
            let (tx, rx) = std::sync::mpsc::channel();
            let (about, seed, ctx) = (self.vc.about.clone(), self.vc.seed, self.ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(natural::make(&place, &about, seed, &std::sync::atomic::AtomicBool::new(false)));
                ctx.request_repaint();
            });
            self.vc.making = Some(rx);
        }
    }

    pub(super) fn voice_forget(&mut self, id: &str) {
        if let Err(e) = voices::forget(&Where::new(&self.be.cfg).state, id) {
            self.vc.make_error = e;
        }
        if self.vc.settings.voice == id {
            self.vc.settings.voice.clear();
            self.voice_apply_settings();
        }
        self.vc.listed = 0.0;
    }

    // ---------------------------------------------------------------- Settings, Voice

    pub(super) fn voice_devices(&mut self) {
        if self.vc.devices.is_none() {
            self.vc.devices = Some(crate::voice::audio::list_devices());
        }
    }
    pub(super) fn voice_page(&mut self, ui: &mut egui::Ui) {
        use super::settingsui::lines;
        ui.add_space(GAP);
        intro(ui, "Talk instead of typing, and hear the answers.", "Speech is recognised on this PC (Whisper), and replies are read out on this PC. No audio or text goes to any speech service. Every voice here is synthetic, not a person. Only the agent you talk to speaks.");
        self.voice_devices();
        self.voice_list();
        let before = self.vc.settings.clone();
        let mut s = before.clone();
        if let Some(e) = self.vc.error.clone() {
            notice(ui, "error", None, &e, &[]);
            ui.add_space(GAP);
        }
        heading(ui, "Talking");
        ui.add_space(TIGHT);
        lines(ui, |ui, l| {
            if l.switch(ui, "voice:enable", "Voice chat", "On: a microphone button stands in the message box, and answers can be read to you. All of it happens on this PC.\nOff: no microphone, and it takes no memory.", true, s.enabled) {
                s.enabled = !s.enabled;
            }
            let ptt = s.mode == Mode::PushToTalk;
            let names = ["Press to talk", "Hands-free"];
            let keep = names.iter().map(|t| ui.painter().layout_no_wrap(t.to_string(), din(12.5), TEXT()).size().x + 20.0).sum::<f32>() + GAP;
            l.line(ui, "", "How you talk", if ptt { "Press the microphone button or F9 to start and to stop, or hold it while you speak." } else { "What you say starts a message, and a pause ends it. With speakers the voice can hear itself: a headset works best." }, keep, false, |ui| {
                seg(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (t, m) in names.into_iter().zip([Mode::PushToTalk, Mode::HandsFree]) {
                            let b = seg_btn(ui, s.mode == m, t, None);
                            super::uitest::probe(&format!("voice:how:{}", t), &b);
                            if b.clicked() {
                                s.mode = m;
                            }
                        }
                    })
                });
            });
            if !ptt {
                l.line(ui, "", "The pause that ends a message", "", 210.0, false, |ui| super::pointer::slide(ui.add(egui::Slider::new(&mut s.silence_ms, 400..=1600).suffix(" ms"))));
            }
            if l.switch(ui, "voice:review", "Let me check the words before sending", "On: what you say stays in the message box until you press Enter.\nOff: it is sent as soon as you stop.", true, s.review) {
                s.review = !s.review;
            }
        });
        ui.add_space(GAP);
        heading(ui, "The voice");
        ui.add_space(TIGHT);
        // what the chosen voice takes from the models on the graphics card
        let k = (s.voice.clone(), natural::card_total());
        if self.vc.cost.as_ref().is_none_or(|c| c.0 != k) {
            let t = voices::cost(&s.voice, &crate::voice::models_dir(&self.be.cfg.llm_root), &Where::new(&self.be.cfg));
            self.vc.cost = Some((k, t));
        }
        let (mut say, names) = (false, self.vc.list.clone());
        lines(ui, |ui, l| {
            let w = ui.available_width();
            l.line(ui, "", "Which voice speaks", "", 300.0_f32.min(w * 0.55), false, |ui| {
                // (without a choice it is the best one that is here: the first that is not the owner's own)
                let auto = format!("Automatic ({})", names.iter().find(|v| v.2 != "Yours").map(|v| v.1.as_str()).unwrap_or("none here yet"));
                let cur = names.iter().find(|v| v.0 == s.voice).map(|v| v.1.clone()).unwrap_or(auto.clone());
                let w = ui.available_width();
                let cb = combo("voice-which").selected_text(cur).width(w).truncate().height(360.0).show_ui(ui, |ui| {
                    let r = ui.selectable_value(&mut s.voice, String::new(), auto).on_hover_text("The best voice this PC can run");
                    super::uitest::probe("voice:pick:", &r);
                    let mut g = "";
                    for (id, name, group) in &names {
                        if *group != g {
                            g = group;
                            ui.add_space(TIGHT);
                            muted(ui, g, 11.0);
                        }
                        let r = ui.selectable_value(&mut s.voice, id.clone(), name);
                        super::uitest::probe(&format!("voice:pick:{}", id), &r);
                    }
                });
                super::uitest::probe("voice:which", &cb.response);
            });
            if l.switch(ui, "voice:speak", "Read replies aloud", "On: answers are read to you while voice chat is on.\nOff: you talk, and read the answers yourself.", true, s.speak) {
                s.speak = !s.speak;
            }
            if l.act(ui, "voice:test", "Hear it", "It says one line, so you know how it sounds.", self.vc.ready, "Say a line") {
                say = true;
            }
        });
        if say {
            if let Some(e) = &self.vc.engine {
                e.say(0, 0, "This is how I sound. Talk to me whenever you like.");
            }
        }
        if let Some(t) = self.vc.cost.as_ref().and_then(|c| c.1.clone()) {
            ui.horizontal_top(|ui| {
                icon(ui, ic::WARNING, 12.5, WARN());
                let r = ui.add(egui::Label::new(RichText::new(t).font(sans(12.5)).color(TEXT())).wrap());
                super::uitest::probe("voice:cost", &r);
            });
            ui.add_space(TIGHT);
        }
        // how it stands with the natural voice, where one is chosen
        let line = self.vc.engine.as_ref().map(|e| e.natural()).filter(|n| *n != Now::Off).map(|n| n.line()).unwrap_or_default();
        if !line.is_empty() {
            let r = muted(ui, line, 12.5);
            super::uitest::probe("voice:natural", &r);
        }
        self.voice_more(ui);
        // the rest: a line of it that somebody changed stands in sight
        let came = Settings::default();
        let robot = s.voice == voices::ROBOT;
        let mut rows = vec![
            ("mic", s.mic != came.mic),
            ("speaker", s.speaker != came.speaker),
            ("speed", s.speed != came.speed),
            ("pitch", s.pitch != came.pitch),
            ("cards", s.cards != came.cards),
            ("stt", s.stt != came.stt),
            ("keep", s.keep_audio_days != came.keep_audio_days),
        ];
        if robot {
            rows.insert(4, ("robot", true));
        }
        let (top, rest): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| self.set_up(r.0, r.1));
        let devices = self.vc.devices.clone().unwrap_or_default();
        if !top.is_empty() {
            ui.add_space(GAP);
            lines(ui, |ui, l| top.iter().for_each(|r| voice_line(ui, l, r.0, &mut s, &devices)));
        }
        if s != before {
            self.vc.settings = s.clone();
        }
        if self.more(ui, "voice", "microphone, speed and pitch, words, sounds, make a voice") {
            lines(ui, |ui, l| rest.iter().for_each(|r| voice_line(ui, l, r.0, &mut s, &devices)));
            if button(ui, true, "Look for devices again").clicked() {
                self.vc.devices = Some(crate::voice::audio::list_devices());
            }
            ui.add_space(GAP);
            section(ui, "Words it says or hears wrong", "One line for each word.");
            muted(ui, "How the voice says a word (word = as it sounds):", 12.5);
            let w = ui.available_width();
            ui.add(egui::TextEdit::multiline(&mut s.respell).desired_rows(2).desired_width(w).hint_text("Mythos = mith oss"));
            ui.add_space(TIGHT);
            muted(ui, "What your microphone gets wrong (heard = meant):", 12.5);
            ui.add(egui::TextEdit::multiline(&mut s.replace).desired_rows(2).desired_width(w));
            ui.add_space(GAP);
            if s != before {
                self.vc.settings = s;
            }
            self.voice_sounds(ui);
            self.learned_sounds(ui);
            self.voice_maker(ui);
            ui.add_space(GAP);
            let st = if !self.vc.status.is_empty() { self.vc.status.clone() } else if self.vc.settings.enabled { "starting".into() } else { "off".into() };
            muted(ui, format!("Status: {}", st), 12.5);
            // what of it takes memory right now
            if let Some(e) = self.vc.engine.as_ref().filter(|_| self.vc.ready) {
                let on = |b: &std::sync::atomic::AtomicBool| b.load(std::sync::atomic::Ordering::Relaxed);
                let r = muted(ui, in_memory(on(&e.live.ear_in), on(&e.live.gpu), on(&e.live.small_in)), 12.5);
                super::uitest::probe("voice:memory", &r);
            }
            if let (Some(a), Some(b)) = (self.vc.last_stt_ms, self.vc.last_first_audio_ms) {
                muted(ui, format!("Last turn: end of speech to text {} ms; text to first audio {} ms.", a, b), 12.5);
            }
        }
        if self.vc.settings != before {
            if self.vc.settings.enabled != before.enabled {
                self.vc.error = None;
            }
            self.voice_apply_settings();
        }
    }
}
/// one of the rarer lines of the page
fn voice_line(ui: &mut egui::Ui, l: &mut super::settingsui::Lines, which: &str, s: &mut Settings, devices: &(Vec<String>, Vec<String>)) {
    let wide = 300.0_f32.min(ui.available_width() * 0.55);
    let device = |ui: &mut egui::Ui, id: &str, key: &str, now: &mut String, all: &[String]| {
        let none = crate::os::says("Windows default", "The default one");
        let w = ui.available_width();
        let cb = combo(id).selected_text(if now.is_empty() { none.to_string() } else { now.clone() }).width(w).truncate().show_ui(ui, |ui| {
            ui.selectable_value(now, String::new(), none);
            for d in all {
                ui.selectable_value(now, d.clone(), d);
            }
        });
        super::uitest::probe(key, &cb.response);
    };
    match which {
        "mic" => _ = l.line(ui, "", "Microphone", "What you say is understood as English.", wide, false, |ui| device(ui, "voice-mic", "voice:micpick", &mut s.mic, &devices.0)),
        "speaker" => _ = l.line(ui, "", "Speaker", "", wide, false, |ui| device(ui, "voice-spk", "voice:spkpick", &mut s.speaker, &devices.1)),
        "speed" => _ = l.line(ui, "", "Speed", "", 210.0, false, |ui| super::pointer::slide(ui.add(egui::Slider::new(&mut s.speed, 0.8..=1.3).step_by(0.05).fixed_decimals(2)))),
        "pitch" => _ = l.line(ui, "", "Pitch", "", 210.0, false, |ui| super::pointer::slide(ui.add(egui::Slider::new(&mut s.pitch, -3.0..=3.0).step_by(0.5).fixed_decimals(1).suffix(" st")))),
        "cards" => {
            if l.switch(ui, "voice:cards", "Answer cards by voice", "On: say yes or no to allow or deny a waiting card. A word that is misheard can allow something you did not mean.\nOff: cards are announced, and you answer with a click.", true, s.cards) {
                s.cards = !s.cards;
            }
        }
        "keep" => _ = l.line(ui, "", "Keep each turn's audio for", "0 days: audio is never kept. In a private folder only the text is kept.", 80.0, false, |ui| ui.add(egui::DragValue::new(&mut s.keep_audio_days).range(0..=30).suffix(" days"))),
        "stt" => {
            l.line(ui, "", "What hears you", "Auto: the graphics card, unless a model needs it. GPU: fastest, about a third of a second. CPU: leaves the graphics card to the models, about three seconds.", 170.0, false, |ui| {
                seg(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (v, label) in [(SttDevice::Auto, "Auto"), (SttDevice::Gpu, "GPU"), (SttDevice::Cpu, "CPU")] {
                            if seg_btn(ui, s.stt == v, label, None).clicked() {
                                s.stt = v;
                            }
                        }
                    })
                });
            });
        }
        _ => {
            l.line(ui, "", "Robot", "How the robot voice sounds.", 0.0, false, |_| ());
            ui.horizontal_wrapped(|ui| {
                seg(ui, |ui| for (v, label, tip) in crate::voice::Style::ALL {
                    let b = seg_btn(ui, s.style == v, label, None).on_hover_text(tip);
                    super::uitest::probe(&format!("voice:style:{}", label), &b);
                    if b.clicked() {
                        s.style = v;
                    }
                });
                let fx = tick(ui, true, &mut s.effects, "Effects");
                super::uitest::probe("voice:effects", &fx);
            });
            if s.effects && s.style != crate::voice::Style::Plain {
                for (name, v, top, tip) in [
                    ("Metal", &mut s.metal, 1.5, "How much the voice rings like metal"),
                    ("Human", &mut s.human, 1.0, "How much of a speaking person is left: breath, melody, gliding sounds"),
                    ("Clarity", &mut s.clarity, 1.0, "How much the voice cuts through: crisp consonants, less boom"),
                ] {
                    l.line(ui, "", name, tip, 210.0, false, |ui| super::pointer::slide(ui.add(egui::Slider::new(v, 0.0..=top).step_by(0.05).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)).custom_parser(|t| t.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0)))));
                }
            }
            ui.add_space(PAD);
        }
    }
}

#[cfg(test)]
mod tests {
    /// speech can reach another company's model
    #[test]
    fn what_was_said_in_one_chat_is_not_sent_in_the_next() {
        let mut t = super::super::boxtest::start();
        t.chats(&["c1", "c2"]);
        t.app.select("c1");
        t.app.vc.said_at.push_back(Some("c1".into()));
        t.app.select("c2");
        t.app.voice_heard(0, "please paint the door blue".into(), 10, vec![]);
        assert!(t.app.msg.is_empty() && t.app.toast.as_ref().is_some_and(|x| x.0.starts_with("Not sent")));
        t.app.select("c1");
        assert!(t.app.msg.to_lowercase().contains("paint the door blue"), "{}", t.app.msg);
        // (a new chat that was just made is where they were)
        t.app.vc.said_at.push_back(None);
        t.app.vc.said_in(&None, "c2");
        assert_eq!(t.app.vc.said_at.pop_front(), Some(Some("c2".into())));
    }
}
