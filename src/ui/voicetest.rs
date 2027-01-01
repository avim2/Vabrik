// UI test stages of voice chat (voiceui.rs), after the node stages: the Voice page of Settings (turn voice on, devices,
// speed, pitch, effects), hold-to-talk on the mic button with a fixture microphone (speech made by our own Desk voice),
// the spoken message's mark, the reply read aloud (null speaker) with the speaking chip, barge-in in hands-free mode
// stopping the reply with a note in the conversation, "allow" refused while a card waits (the card stays unanswered),
// and a session in a private folder keeping no audio while an ordinary one keeps it when asked. A child module of
// uitest.rs (its helpers and the script's state).
use super::*;
use crate::voice::{fx, stt, tool, tts, Mode};

pub(super) const VOICE_STAGE: u32 = 450;

impl App {
    fn vt(&self, k: &str) -> String {
        self.ut.as_ref().unwrap().tls.get(&format!("vt:{}", k)).cloned().unwrap_or_default()
    }
    fn set_vt(&mut self, k: &str, v: &str) {
        self.ut.as_mut().unwrap().tls.insert(format!("vt:{}", k), v.to_string());
    }
    /// speak `text` into the fixture microphone (synthesised off the UI thread); "vt:said" turns "1" when it is queued
    fn vt_speak(&mut self, text: &str, tail_s: f32) {
        let Some(feed) = self.vc.engine.as_ref().and_then(|e| e.feed.clone()) else { return };
        let llm = self.be.cfg.llm_root.clone();
        let text = text.to_string();
        let done = Arc::new(AtomicBool::new(false));
        self.ut.as_mut().unwrap().vdone = Some(done.clone());
        std::thread::spawn(move || {
            let paths = tts::Paths { models: crate::voice::models_dir(&llm), dll: crate::voice::ort_dll(&llm) };
            if let Ok(mut t) = tts::Tts::load(&paths, 4) {
                let x = fx::resample(&fx::chain(&t.synth(&text, 1.0).unwrap_or_default(), &tool::base_fx(0.0)), fx::OUT_SR, stt::SR);
                feed.play(&vec![0.0; 4800]);
                feed.play(&x);
                feed.play(&vec![0.0; (tail_s * 16000.0) as usize]);
            }
            done.store(true, Ordering::Relaxed);
        });
    }
    /// the speech is queued and has all been heard by the microphone
    fn vt_spoken(&self) -> bool {
        let done = self.ut.as_ref().unwrap().vdone.as_ref().map(|d| d.load(Ordering::Relaxed)).unwrap_or(false);
        done && !self.vc.engine.as_ref().and_then(|e| e.feed.as_ref()).map(|f| f.busy()).unwrap_or(true)
    }
    fn vt_user_texts(&self, sid: &str) -> Vec<String> {
        self.convs.get(sid).map(|c| c.items.iter().filter_map(|i| if let convo::Kind::User(t) = &i.kind { Some(t.clone()) } else { None }).collect()).unwrap_or_default()
    }
    fn vt_speaking(&self) -> bool {
        self.vc.engine.as_ref().map(|e| e.live.speaking.load(Ordering::Relaxed)).unwrap_or(false)
    }

    /// one frame of the voice stages; Some(stage) moves the script on
    pub(super) fn ut_voice(&mut self, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        self.ut_check($name, false, format!("timed out after {} s at stage {}", $secs, stage));
                        return Some(END_STAGE);
                    }
                    return None;
                }
            }};
        }
        macro_rules! settle {
            ($n:expr) => {{
                if frames < $n {
                    return None;
                }
            }};
        }
        let s = stage - VOICE_STAGE;
        // the voice stages' own plain session (default folder; the fake model answers it)
        let s1 = self.vt("sid");
        match s {
            0 => {
                settle!(5);
                self.msg.clear();
                if self.vt("fake").is_empty() {
                    // the natural voice's stand-in (test\fake-voice.mjs), and a voice that could still be downloaded
                    self.set_vt("fake", "1");
                    let d = self.be.cfg.state_dir.join("fake-voice");
                    let _ = std::fs::create_dir_all(&d);
                    for f in ["natural.gguf", "maker.gguf"] {
                        let _ = std::fs::write(d.join(f), "x");
                    }
                    unsafe { std::env::set_var("QD_FAKE_VOICE", &d) };
                    let f = self.be.cfg.state_dir.join("updates").join("state.json");
                    let mut v: Value = std::fs::read_to_string(&f).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}));
                    let p = |id: &str, name: &str, have: bool, n: u64| json!({"id": id, "name": name, "what": "What it is, in a sentence.", "card": 8, "fits": true, "have": have, "size": n, "left": n});
                    v["voices"] = json!({"best": "natural", "list": [p("small", "Small voice", true, 0), p("listen", "Speech recognition", true, 0), p("natural", "Natural voice", true, 0), p("more", "More small voices", false, 12533760), p("sounds", "Names for sounds", false, 86895651)]});
                    let _ = std::fs::create_dir_all(f.parent().unwrap());
                    let _ = std::fs::write(&f, v.to_string());
                }
                self.folder.clear();
                if self.model["phase"] != json!("ready") {
                    if self.vt("started").is_empty() {
                        self.set_vt("started", "1");
                        self.ut_click("start:fake-endpoint", PointerButton::Primary);
                    }
                    if el > 19.9 {
                        println!("window: {} | app: {} | busy {} alert {:?}", self.model["phase"], self.be.model_view()["phase"], self.model_busy, self.alert);
                    }
                    wait!(false, 20.0, "UI: (voice) the fake model is started again");
                }
                self.set_vt("old", &self.cur.clone().unwrap_or_default());
                self.new_session();
                Some(stage + 1)
            }
            1 => {
                let old = self.vt("old");
                let fresh = self.cur.clone().filter(|c| *c != old && self.convs.contains_key(c) && self.cur_session().as_deref() == Some(c.as_str()));
                wait!(self.model["phase"] == json!("ready") && fresh.is_some() && !self.sending, 20.0, "UI: (voice) a new plain session is open and the fake model is ready");
                self.set_vt("sid", &fresh.unwrap());
                settle!(10);
                self.ut_check("UI: voice is off by default (no microphone, nothing loaded)", !self.vc.settings.enabled && self.vc.engine.is_none(), String::new());
                if self.vt("plus") == "1" && frames % 8 == 0 && std::env::var_os("QD_UITEST_LOG").is_some() {
                    let p = probe_rect("plus").map(|r| r.center()).unwrap_or_default(); let ctx = self.ctx.clone();
                    println!("  box {:?}, + panel {:?}, layer there {:?}, modal {:?}, focused {:?}, dragged {:?}, down {}, says {:?}", self.alert, self.pick.open.is_some(), ctx.layer_id_at(p), ctx.memory(|m| m.top_modal_layer()), ctx.input(|i| i.focused), ctx.dragged_id(), ctx.input(|i| i.pointer.any_down()), ctx.input(|i| i.pointer.interact_pos()));
                }
                // (it stands in the panel of the plus; a press on a button that still moves is lost)
                let there = probe_rect("voice:settings").is_some();
                if !there && self.vt("plus").is_empty() && ut_still("plus") {
                    self.set_vt("plus", "1");
                    self.ut_click("plus", PointerButton::Primary);
                }
                wait!(there && ut_still("voice:settings") && self.ut_click("voice:settings", PointerButton::Primary), 10.0, "UI: the Voice button beside the message box");
                Some(stage + 1)
            }
            2 => {
                wait!(ut_still("voice:enable"), 8.0, "UI: the plus leads to the Voice page of Settings");
                settle!(10);
                self.ut_click("voice:enable", PointerButton::Primary);
                Some(stage + 1)
            }
            3 => {
                wait!(self.vc.settings.enabled && self.vc.engine.is_some(), 5.0, "UI: Voice chat on starts the voice engine");
                wait!(self.vc.ready || self.vc.error.is_some(), 20.0, "UI: the voice is ready at once");
                let own = self.vc.load_ms;
                if self.vt("page").is_empty() {
                    self.ut_check("UI: Voice ready, with neither Whisper nor the small voice in memory; settings saved", self.vc.ready && own == (None, None) && self.be.cfg.state_dir.join(crate::os::rel(r"voice\settings.json")).is_file(), format!("{:?}", self.vc.error));
                }
                settle!(30);
                if self.vt("page").is_empty() {
                    self.ut_check(
                        "UI: the Voice page has the voice picker and the test line; the robot's own controls only for the robot",
                        probe_rect("voice:effects").is_none() && ["voice:which", "voice:test"].iter().all(|k| probe_rect(k).is_some()) && self.vc.settings.mode == Mode::PushToTalk,
                        String::new(),
                    );
                    self.ut_shoot("voice-settings.png");
                    self.set_vt("page", "1");
                }
                // (further down, under "More options")
                wait!(ut_still("voice:micpick") && probe_rect("voice:spkpick").is_some(), 30.0, "UI: the Voice page has the pickers for microphone and speaker");
                self.ut_check("UI: the Voice page has the pickers for microphone and speaker", true, String::new());
                Some(stage + 1)
            }
            4 => {
                // (one step of this stage after the other)
                match self.vt("pick").as_str() {
                    "" => {
                        wait!(probe_rect("voice:natural").is_some() && self.vc.engine.as_ref().is_some_and(|e| matches!(e.natural(), crate::voice::natural::Now::Ready(_))), 20.0, "UI: Automatic gets the natural voice ready, and the window says so");
                        wait!(ut_still("voice:more"), 10.0, "UI: what can be downloaded can be scrolled to");
                        let l: Vec<&str> = self.vc.list.iter().map(|v| v.2).collect();
                        self.ut_check("UI: the voices are listed by kind, and what can still be downloaded is offered", l.first() == Some(&"Natural") && l.contains(&"Small") && l.last() == Some(&"Effects") && probe_rect("voice:more").is_some(), format!("{:?}", l));
                        self.set_vt("pick", "down");
                        return Some(stage);
                    }
                    "down" => {
                        wait!(ut_still("voice:sounds"), 10.0, "UI: Names for sounds can be scrolled to");
                        self.ut_click("voice:sounds", PointerButton::Primary);
                        self.set_vt("pick", "sounds");
                        return Some(stage);
                    }
                    // names for sounds: a download where the model is not here; else a switch, and a Delete that asks once more (it
                    // is the owner's real model: the test never confirms)
                    "sounds" if !crate::voice::sounds::here(&self.be.cfg) => {
                        wait!(ut_still("voice:get:sounds"), 10.0, "UI: the names for sounds are offered as a download, with nothing to switch");
                        self.ut_check("UI: no switch and no Delete for what is not here", probe_rect("voice:sounds:on").is_none() && probe_rect("voice:sounds:delete").is_none(), String::new());
                        self.set_vt("pick", "learned");
                        return Some(stage);
                    }
                    "sounds" => {
                        wait!(ut_still("voice:sounds:on"), 10.0, "UI: the names for sounds have a switch where they are here");
                        self.ut_click("voice:sounds:on", PointerButton::Primary);
                        self.set_vt("pick", "sounds-off");
                        return Some(stage);
                    }
                    "sounds-off" => {
                        wait!(!crate::voice::sounds::on(&self.be.cfg) && ut_still("voice:sounds:on"), 10.0, "UI: the names for sounds can be switched off");
                        self.ut_click("voice:sounds:on", PointerButton::Primary);
                        self.set_vt("pick", "sounds-on");
                        return Some(stage);
                    }
                    "sounds-on" => {
                        wait!(crate::voice::sounds::on(&self.be.cfg) && ut_still("voice:sounds:delete"), 10.0, "UI: and on again");
                        self.ut_click("voice:sounds:delete", PointerButton::Primary);
                        self.set_vt("pick", "sounds-keep");
                        return Some(stage);
                    }
                    "sounds-keep" => {
                        wait!(ut_still("voice:sounds:keep"), 10.0, "UI: Delete asks once more before the names for sounds go");
                        self.ut_shoot("voice-sounds.png");
                        self.ut_click("voice:sounds:keep", PointerButton::Primary);
                        self.set_vt("pick", "sounds-kept");
                        return Some(stage);
                    }
                    "sounds-kept" => {
                        wait!(probe_rect("voice:sounds:keep").is_none(), 10.0, "UI: Keep leaves them");
                        self.ut_check("UI: the names for sounds are still here", crate::voice::sounds::here(&self.be.cfg), String::new());
                        self.set_vt("pick", "learned");
                        return Some(stage);
                    }
                    // what models learned about sounds: the owner sees it, puts a name right, deletes, and switches the writing off
                    "learned" => {
                        let entry = |id: &str, name: &str, doubts: serde_json::Value| serde_json::json!({"id": id, "name": name, "pattern": "hum at 50 Hz with a thump twice a second", "by": "", "recs": ["a", "b"], "doubts": doubts, "history": [], "used": {"times": 0, "last": 0}, "prints": [],
                            "seen": [{"at": crate::util::now_ms(), "model": "Test model", "chat": "What is that noise?", "project": "", "file": "cellar.wav", "why": "the notes beside the recording say that the pump runs", "sure": "sure", "counts": true, "numbers": "8.0 s long"}]});
                        let l = serde_json::json!({"folder": "", "next": 3, "entries": [entry("s1", "the water pump", serde_json::json!([])), entry("s2", "the fan of the PC", serde_json::json!([{"at": 1, "model": "Another model", "sid": "x", "why": "the PC was off that day"}]))]});
                        let d = self.be.cfg.state_dir.join("sounds");
                        let _ = std::fs::create_dir_all(&d);
                        let _ = crate::store::save_state(&d.join("learned.json"), &l);
                        self.set_vt("pick", "learned-open");
                        return Some(stage);
                    }
                    "learned-open" => {
                        wait!(ut_still("learned"), 10.0, "UI: Learned sounds can be scrolled to");
                        self.ut_click("learned", PointerButton::Primary);
                        self.set_vt("pick", "learned-seen");
                        return Some(stage);
                    }
                    "learned-seen" => {
                        wait!(ut_still("learned:edit:s1"), 10.0, "UI: Learned sounds lists what models wrote down");
                        self.ut_shoot("voice-learned.png");
                        self.ut_click("learned:edit:s1", PointerButton::Primary);
                        self.set_vt("pick", "learned-name");
                        return Some(stage);
                    }
                    "learned-name" => {
                        wait!(ut_still("learned:name"), 10.0, "UI: Edit opens the words of one entry");
                        self.ut_click("learned:name", PointerButton::Primary);
                        self.ut_text(" upstairs");
                        self.set_vt("pick", "learned-save");
                        return Some(stage);
                    }
                    "learned-save" => {
                        wait!(ut_still("learned:save"), 10.0, "UI: a name can be changed");
                        settle!(20);
                        self.ut_click("learned:save", PointerButton::Primary);
                        self.set_vt("pick", "learned-saved");
                        return Some(stage);
                    }
                    "learned-saved" => {
                        let e = crate::learned::list(&self.be.cfg).into_iter().find(|e| str_of(e, "id") == "s1").unwrap_or_default();
                        wait!(str_of(&e, "name").contains("upstairs") && str_of(&e, "by") == "owner" && ut_still("learned:delete:s2"), 10.0, "UI: the owner's name for a sound is kept, and marked as theirs");
                        self.ut_click("learned:delete:s2", PointerButton::Primary);
                        self.set_vt("pick", "learned-sure");
                        return Some(stage);
                    }
                    "learned-sure" => {
                        settle!(20);
                        wait!(ut_still("learned:delete:s2"), 10.0, "UI: Delete is still there for the second click");
                        self.ut_check("UI: one click on Delete deletes no learned sound", crate::learned::list(&self.be.cfg).len() == 2, String::new());
                        self.ut_click("learned:delete:s2", PointerButton::Primary);
                        self.set_vt("pick", "learned-gone");
                        return Some(stage);
                    }
                    "learned-gone" => {
                        let l = crate::learned::list(&self.be.cfg);
                        wait!(l.len() == 1 && str_of(&l[0], "id") == "s1" && ut_still("learned:on"), 10.0, "UI: the second click deletes that one and no other");
                        self.ut_click("learned:on", PointerButton::Primary);
                        self.set_vt("pick", "learned-off");
                        return Some(stage);
                    }
                    "learned-off" => {
                        wait!(!crate::learned::on(&self.be.cfg) && ut_still("learned:all"), 10.0, "UI: writing down sounds can be switched off");
                        self.ut_check("UI: that leaves the names for sounds as they were", crate::voice::sounds::on(&self.be.cfg), String::new());
                        self.ut_click("learned:all", PointerButton::Primary);
                        self.set_vt("pick", "learned-all");
                        return Some(stage);
                    }
                    "learned-all" => {
                        settle!(20);
                        wait!(ut_still("learned:all"), 10.0, "UI: Delete all asks for a second click");
                        self.ut_check("UI: one click on Delete all deletes nothing", crate::learned::list(&self.be.cfg).len() == 1, String::new());
                        self.ut_click("learned:all", PointerButton::Primary);
                        self.set_vt("pick", "learned-none");
                        return Some(stage);
                    }
                    "learned-none" => {
                        wait!(crate::learned::list(&self.be.cfg).is_empty() && probe_rect("learned:all").is_none() && ut_still("learned"), 10.0, "UI: Delete all empties the list");
                        self.ut_click("learned", PointerButton::Primary);
                        self.set_vt("pick", "memory");
                        return Some(stage);
                    }
                    "memory" => {
                        wait!(ut_still("voice:memory"), 10.0, "UI: beside its state, the voice window says what of it lies in memory");
                        self.set_vt("pick", "maker");
                        return Some(stage);
                    }
                    "maker" => {
                        wait!(ut_still("voice:maker"), 10.0, "UI: Make a voice can be scrolled to");
                        self.ut_click("voice:maker", PointerButton::Primary);
                        self.set_vt("pick", "about");
                        return Some(stage);
                    }
                    "about" => {
                        wait!(ut_still("voice:about"), 10.0, "UI: Make a voice opens");
                        self.ut_click("voice:about", PointerButton::Primary);
                        self.ut_text("A calm older woman with a low voice");
                        self.set_vt("pick", "make");
                        return Some(stage);
                    }
                    "make" => {
                        wait!(self.vc.about.len() > 20 && ut_still("voice:make"), 10.0, "UI: a voice is described in words");
                        self.ut_click("voice:make", PointerButton::Primary);
                        self.set_vt("pick", "name");
                        return Some(stage);
                    }
                    "name" => {
                        wait!(self.vc.made.is_some() && ut_still("voice:name"), 20.0, "UI: the voice is made and played");
                        self.ut_shoot("voice-make.png");
                        self.ut_click("voice:name", PointerButton::Primary);
                        self.ut_text("The gardener");
                        self.set_vt("pick", "keep");
                        return Some(stage);
                    }
                    "keep" => {
                        wait!(!self.vc.name.is_empty() && ut_still("voice:keep"), 10.0, "UI: it gets a name");
                        self.ut_click("voice:keep", PointerButton::Primary);
                        self.set_vt("pick", "kept");
                        return Some(stage);
                    }
                    "kept" => {
                        let id = self.vc.settings.voice.clone();
                        wait!(id.starts_with("mine:") && self.vc.list.first().is_some_and(|v| v.0 == id && v.1 == "The gardener") && ut_still("voice:which"), 10.0, "UI: a kept voice is chosen at once and is first in the list");
                        self.ut_click("voice:which", PointerButton::Primary);
                        self.set_vt("pick", "robot");
                        return Some(stage);
                    }
                    "robot" => {
                        wait!(ut_still("voice:pick:robot"), 10.0, "UI: the list of voices opens, down to the robot");
                        self.ut_shoot("voice-list.png");
                        self.ut_click("voice:pick:robot", PointerButton::Primary);
                        self.set_vt("pick", "done");
                        return Some(stage);
                    }
                    _ => {}
                }
                wait!(self.vc.settings.voice == "robot" && probe_rect("voice:effects").is_some(), 10.0, "UI: the robot can be picked, and its own controls come with it");
                if self.vc.settings.style != crate::voice::Style::Clear {
                    wait!(self.ut_click("voice:style:Clear", PointerButton::Primary), 5.0, "UI: a voice style can be picked");
                    return Some(stage);
                }
                self.ut_check("UI: picking a voice style takes effect", self.vc.settings.style == crate::voice::Style::Clear, String::new());
                self.set_close();
                // keep each turn's audio for 1 day (ordinary folder), to see that a private folder still keeps none
                self.vc.settings.keep_audio_days = 1;
                Some(stage + 1)
            }
            5 => {
                settle!(10);
                wait!(probe_rect("voice:mic").is_some(), 5.0, "UI: the microphone button");
                // press and hold the mic button (no release yet)
                let r = probe_rect("voice:mic").unwrap();
                let k = Some("voice:mic".to_string());
                self.inject.push_back((vec![Event::PointerMoved(r.center())], k.clone()));
                self.inject.push_back((vec![Event::PointerButton { pos: r.center(), button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }], k));
                self.inject.push_back((vec![], None));
                Some(stage + 1)
            }
            6 => {
                wait!(self.vc.ptt_held(), 5.0, "UI: holding the mic button opens a push-to-talk turn");
                settle!(10);
                self.set_vt("n0", &self.vt_user_texts(&s1).len().to_string());
                self.vt_speak("Please give me a short summary of the open tasks.", 0.3);
                Some(stage + 1)
            }
            7 => {
                wait!(self.vt_spoken(), 20.0, "UI: (voice) the fixture speech plays into the microphone");
                if self.vt("shot7").is_empty() {
                    self.set_vt("shot7", "1");
                    self.ut_shoot("voice-listening.png");
                    return None;
                }
                let r = probe_rect("voice:mic").map(|r| r.center()).unwrap_or_default();
                self.inject.push_back((vec![Event::PointerButton { pos: r, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }], Some("voice:mic".into())));
                self.inject.push_back((vec![], None));
                Some(stage + 1)
            }
            8 => {
                let n0: usize = self.vt("n0").parse().unwrap_or(0);
                let texts = self.vt_user_texts(&s1);
                if texts.len() <= n0 && el > 19.5 {
                    let d = format!("heard {:?} status {:?} msg {:?} held {} sending {} cur {:?} err {:?} alert {:?} toast {:?}", self.vc.heard, self.vc.dbg_status(), self.msg, self.vc.ptt_held(), self.sending, self.cur, self.vc.error, self.alert, self.toast.as_ref().map(|t| t.0.clone()));
                    self.ut_check("UI: releasing the mic button sends what was said as a message", false, d);
                    return Some(END_STAGE);
                }
                wait!(texts.len() > n0, 20.0, "UI: releasing the mic button sends what was said as a message");
                let t = texts.last().cloned().unwrap_or_default();
                let wer = crate::voice::text::wer("Please give me a short summary of the open tasks.", &t);
                self.ut_check(&format!("UI: the spoken message is the recognised text (word error {:.0}%, end of speech to text {} ms)", wer * 100.0, self.vc.last_stt_ms.unwrap_or(0)), wer <= 0.15, t.clone());
                self.set_vt("said", &t);
                Some(stage + 1)
            }
            9 => {
                let t = self.vt("said");
                wait!(probe_rect(&format!("voice:mark:{}", self.convs.get(&s1).and_then(|c| c.items.iter().rev().find(|i| matches!(&i.kind, convo::Kind::User(x) if *x == t)).map(|i| i.uid)).unwrap_or(0))).is_some(), 8.0, "UI: the spoken message carries the \"spoken\" mark");
                self.ut_check("UI: the spoken message is marked as text (marks file), and its audio is kept only because the owner set 1 day", crate::voice::keep::spoken(&self.be.cfg.state_dir, &s1).contains(&t) && self.vc.kept.len() == 1, format!("{:?}", self.vc.kept));
                Some(stage + 1)
            }
            10 => {
                // the fake model's reply is read aloud by the Desk voice
                // (the voice begins between two pictures: the chip is there at the next one)
                let shown = self.vt_speaking() && probe_rect("voice:speakingchip").is_some() && self.vc.last_first_audio_ms.is_some();
                wait!(shown && frames >= 4, 30.0, "UI: the reply is spoken, the speaking chip shows");
                self.ut_check(&format!("UI: the reply is spoken, the speaking chip shows (text to first audio {} ms)", self.vc.last_first_audio_ms.unwrap_or(0)), true, String::new());
                self.ut_shoot("voice-speaking.png");
                Some(stage + 1)
            }
            11 => {
                wait!(!self.vt_speaking(), 60.0, "UI: (voice) the short reply finishes");
                // a click begins, the next one ends; the words come while one speaks, and what is written in between stays
                match self.vt("take").as_str() {
                    "" => {
                        settle!(10);
                        self.set_vt("n1", &self.vt_user_texts(&s1).len().to_string());
                        self.ut_click("msgbox", PointerButton::Primary);
                        self.ut_text("Note:");
                        self.ut_click("voice:mic", PointerButton::Primary);
                        self.set_vt("take", "on");
                        return Some(stage);
                    }
                    "on" => {
                        wait!(self.vc.ptt_held() && self.vc.pressed.is_none() && self.msg == "Note:", 10.0, "UI: a click on the microphone leaves it on");
                        settle!(10);
                        self.vt_speak("Please give me a short summary of the open tasks.", 0.3);
                        self.set_vt("take", "words");
                        return Some(stage);
                    }
                    "words" => {
                        wait!(self.msg.starts_with("Note: ") && self.msg.to_lowercase().contains("summary") && self.vc.ptt_held(), 30.0, "UI: the words stand in the box while the microphone is on");
                        self.ut_shoot("voice-words.png");
                        self.ut_text(" (soon)");
                        self.set_vt("take", "off");
                        return Some(stage);
                    }
                    "off" => {
                        wait!(self.msg.contains("(soon)") && self.vt_spoken(), 20.0, "UI: it can be written in meanwhile");
                        settle!(60);
                        self.ut_click("voice:mic", PointerButton::Primary);
                        self.set_vt("take", "again");
                        return Some(stage);
                    }
                    "again" => {
                        wait!(self.vc.take.is_none(), 30.0, "UI: the second click ends it");
                        let sent = self.vt_user_texts(&s1).len().to_string() != self.vt("n1");
                        self.ut_check("UI: a click ends the talking, and the words stay in the box with what was there and what was written", !sent && self.msg.starts_with("Note: Please give me") && self.msg.contains("(soon)"), self.msg.clone());
                        self.set_vt("box", &self.msg.clone());
                        self.ut_click("voice:mic", PointerButton::Primary);
                        self.vt_speak("Wait, stop there.", 0.6);
                        self.set_vt("take", "enter");
                        return Some(stage);
                    }
                    "enter" => {
                        wait!(self.msg.len() > self.vt("box").len() && self.vt_spoken(), 30.0, "UI: a second take adds its words");
                        self.ut_check("UI: a second take goes behind the first, and nothing is wiped", self.msg.starts_with(self.vt("box").trim_end()), format!("{:?} {:?}", self.vt("box"), self.msg));
                        self.ut_key(Key::Enter, Modifiers::NONE);
                        self.set_vt("take", "sent");
                        return Some(stage);
                    }
                    "sent" => {
                        let l = self.vt_user_texts(&s1);
                        wait!(l.len().to_string() != self.vt("n1") && self.msg.is_empty() && !self.vc.ptt_held(), 30.0, "UI: Enter in the middle of talking sends it all");
                        self.ut_check("UI: Enter sends both takes and the microphone is off", l.last().is_some_and(|t| t.starts_with(self.vt("box").trim_end()) && t.to_lowercase().contains("stop")), format!("{:?}", l.last()));
                        self.set_vt("take", "done");
                        return Some(stage);
                    }
                    _ => {
                        wait!(!self.vt_speaking() && !self.busy_here() && el > 3.0, 60.0, "UI: (voice) the answer to it finishes");
                    }
                }
                // hands-free from here; a long reply to interrupt
                wait!(self.ut_click("voice:mode", PointerButton::Primary), 5.0, "UI: the PTT / Hands-free switch");
                Some(stage + 1)
            }
            12 => {
                wait!(self.vc.settings.mode == Mode::HandsFree && self.vc.listening, 8.0, "UI: Hands-free opens the microphone (listening chip)");
                self.ut_check("UI: hands-free shows the listening chip", probe_rect("voice:listeningchip").is_some(), String::new());
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("Tell me everything LONGREPORT");
                self.ut_key(Key::Enter, Modifiers::NONE);
                Some(stage + 1)
            }
            13 => {
                wait!(self.vt_speaking(), 30.0, "UI: (voice) the long reply starts being read");
                settle!(25);
                self.set_vt("i0", &self.vc.interrupted.len().to_string());
                self.set_vt("h0", &self.vc.heard.len().to_string());
                self.vt_speak("Wait, stop there.", 1.4);
                Some(stage + 1)
            }
            14 => {
                let i0: usize = self.vt("i0").parse().unwrap_or(0);
                wait!(self.vc.interrupted.len() > i0, 15.0, "UI: speaking over the reply stops it (barge-in)");
                let note = self.convs.get(&s1).map(|c| c.items.iter().any(|i| matches!(&i.kind, convo::Kind::Notice { title: Some(t), .. } if t == "Voice stopped:"))).unwrap_or(false);
                self.ut_check("UI: barge-in: playback stops and the conversation notes where the voice stopped", !self.vt_speaking() && note, format!("{:?}", self.vc.interrupted.last()));
                Some(stage + 1)
            }
            15 => {
                // the interrupting words become the next message
                // (the same words were said before: only what came since counts)
                let h0: usize = self.vt("h0").parse().unwrap_or(0);
                wait!(self.vc.heard.iter().skip(h0).any(|h| crate::voice::text::wer("Wait, stop there.", h) <= 0.34), 15.0, "UI: the interrupting words are heard");
                settle!(20);
                self.ut_shoot("voice-bargein.png");
                Some(stage + 1)
            }
            16 => {
                // a card in this session: "allow" by voice must not answer it
                wait!(!self.vt_speaking() && !self.sending, 30.0, "UI: (voice) quiet before the card check");
                settle!(30);
                self.ut_click("msgbox", PointerButton::Primary);
                self.ut_text("TOOLBASH voice-card-check");
                self.ut_key(Key::Enter, Modifiers::NONE);
                Some(stage + 1)
            }
            17 => {
                let req = cur_conv(self).and_then(open_approval);
                wait!(req.is_some() && self.vc.router.card_waiting(), 30.0, "UI: (voice) an approval card waits in the session");
                self.set_vt("req", &req.unwrap());
                self.set_vt("n1", &self.vt_user_texts(&s1).len().to_string());
                self.set_vt("r0", &self.vc.refused_card_words.to_string());
                Some(stage + 1)
            }
            18 => {
                if frames == 1 {
                    self.ut_check("UI: the card is announced by voice (\"A card is waiting...\")", self.vc.announced.iter().any(|a| a.starts_with("A card is waiting")), format!("{:?}", self.vc.announced));
                }
                wait!(!self.vt_speaking(), 15.0, "UI: (voice) the announcement ends");
                settle!(10);
                self.vt_speak("Allow.", 1.4);
                Some(stage + 1)
            }
            19 => {
                let r0: u32 = self.vt("r0").parse().unwrap_or(0);
                if self.vc.refused_card_words <= r0 && el > 18.0 && frames % 30 == 0 {
                    println!("  heard {:?}, card waits {}, speaking {}, box {:?}", self.vc.heard.iter().rev().take(3).collect::<Vec<_>>(), self.vc.router.card_waiting(), self.vt_speaking(), self.msg);
                }
                wait!(self.vc.refused_card_words > r0, 20.0, "UI: \"allow\" said while a card waits is heard");
                settle!(20);
                let n1: usize = self.vt("n1").parse().unwrap_or(0);
                let req = self.vt("req");
                let unanswered = cur_conv(self).and_then(|c| approval_answer(c, &req)).is_none();
                self.ut_check("UI: \"allow\" by voice is refused: the card stays unanswered and nothing is sent", unanswered && self.vt_user_texts(&s1).len() == n1, String::new());
                Some(VOICE_STAGE + 26)
            }
            // the card still waits: sounds that are no words must not answer it, nor reach the model as a message
            26 => {
                wait!(!self.vt_speaking() && self.vt_spoken(), 20.0, "UI: (voice) quiet before the noises");
                settle!(30);
                self.set_vt("h0", &self.vc.heard.len().to_string());
                if let Some(feed) = self.vc.engine.as_ref().and_then(|e| e.feed.clone()) {
                    for (_, x) in noises() {
                        feed.play(&x);
                        feed.play(&vec![0.0; 20800]);
                    }
                }
                Some(stage + 1)
            }
            27 => {
                let busy = self.vc.engine.as_ref().and_then(|e| e.feed.as_ref()).is_none_or(|f| f.busy());
                if busy {
                    self.ut.as_mut().unwrap().frames = 1;
                }
                wait!(!busy, 90.0, "UI: (voice) the noises are played");
                // (time for the last of them to be recognised)
                settle!(150);
                let (h0, n1): (usize, usize) = (self.vt("h0").parse().unwrap_or(0), self.vt("n1").parse().unwrap_or(0));
                let req = self.vt("req");
                let heard: Vec<String> = self.vc.heard.iter().skip(h0).cloned().collect();
                println!("  from {} noises heard {:?}", noises().len(), heard);
                let unanswered = cur_conv(self).and_then(|c| approval_answer(c, &req)).is_none();
                self.ut_check("UI: silence, hiss, clicks, hum, tones and coughs, quiet and loud, never answer a waiting card", unanswered, format!("{:?}", heard));
                self.ut_check("UI: ... and nothing of them is sent to the model", self.vt_user_texts(&s1).len() == n1 && self.msg.is_empty(), format!("heard {:?}, box {:?}", heard, self.msg));
                self.set_vt("r0", &self.vc.refused_card_words.to_string());
                self.vt_speak("Deny.", 1.4);
                Some(stage + 1)
            }
            28 => {
                let r0: u32 = self.vt("r0").parse().unwrap_or(0);
                if self.vc.refused_card_words <= r0 && el > 18.0 && frames % 30 == 0 {
                    println!("  heard {:?}", self.vc.heard.last());
                }
                wait!(self.vc.refused_card_words > r0, 20.0, "UI: \"deny\" said while a card waits is heard");
                settle!(20);
                let n1: usize = self.vt("n1").parse().unwrap_or(0);
                let req = self.vt("req");
                let unanswered = cur_conv(self).and_then(|c| approval_answer(c, &req)).is_none();
                self.ut_check("UI: \"deny\" by voice is refused too: a card is answered with a click", unanswered && self.vt_user_texts(&s1).len() == n1, String::new());
                self.ut_click(&format!("deny:{}", req), PointerButton::Primary);
                Some(VOICE_STAGE + 20)
            }
            20 => {
                // a new session in a private folder (local-only root): its voice turns keep text only
                wait!(!self.vt_speaking(), 15.0, "UI: (voice) quiet before the private check");
                settle!(40);
                let dir = PathBuf::from(&self.ut.as_ref().unwrap().proj2).with_file_name("private").join("voiceprog");
                let _ = std::fs::create_dir_all(&dir);
                self.start_page();
                self.pick.place = None;
                self.folder = dir.to_string_lossy().into_owned();
                // (a model of this PC: a cloud model is refused in such a folder)
                self.choose("local", "fake-endpoint");
                self.set_vt("k0", &self.vc.kept.len().to_string());
                self.set_vt("h0", &self.vc.heard.len().to_string());
                self.ut_check("UI: (setup) the private folder is local-only", self.be.forced_local(&dir), self.folder.clone());
                Some(stage + 1)
            }
            21 => {
                settle!(20);
                self.vt_speak("Hello, please list the files in this folder.", 1.4);
                Some(stage + 1)
            }
            22 => {
                let h0: usize = self.vt("h0").parse().unwrap_or(0);
                if el > 28.0 {
                    let ch = self.chosen();
                    println!("  heard {:?}, box {:?}, model {}/{}, place {:?}, sending {}, alert {:?}, toast {:?}", self.vc.heard.last(), self.msg, ch.provider, ch.id, self.pick.place, self.sending, self.alert, self.toast.as_ref().map(|t| &t.0));
                }
                wait!(self.vc.heard.len() > h0 && self.cur.is_some(), 30.0, "UI: a spoken first message starts a session in the private folder");
                let sid = self.cur.clone().unwrap_or_default();
                let k0: usize = self.vt("k0").parse().unwrap_or(0);
                let dir = crate::voice::keep::audio_dir(&self.be.cfg.state_dir, &sid);
                self.ut_check("UI: private folder: no audio kept even with keep-audio on (text only)", self.vc.kept.len() == k0 && !dir.exists(), format!("{:?}", self.vc.kept));
                self.set_vt("bsid", &sid);
                Some(stage + 1)
            }
            23 => {
                let sid = self.vt("bsid");
                wait!(self.vc.spoken.get(&sid).map(|s| !s.is_empty()).unwrap_or(false), 10.0, "UI: the private session's spoken message is marked as text");
                wait!(!self.vt_speaking() && !self.sending, 30.0, "UI: (voice) the private session's reply ends");
                settle!(20);
                // voice off: the engine stops (no microphone), kept audio is pruned
                self.set_open("voice");
                Some(stage + 1)
            }
            24 => {
                settle!(10);
                wait!(probe_rect("voice:enable").is_some(), 5.0, "UI: (voice) settings open again");
                self.vc.settings.keep_audio_days = 0;
                self.ut_click("voice:enable", PointerButton::Primary);
                Some(stage + 1)
            }
            25 => {
                wait!(!self.vc.settings.enabled && self.vc.engine.is_none(), 8.0, "UI: Voice chat off stops the engine");
                let left = std::fs::read_dir(self.be.cfg.state_dir.join("voice")).map(|r| r.filter_map(|e| e.ok()).filter(|e| e.path().is_dir() && e.file_name() != "own").count()).unwrap_or(0);
                let own = crate::voice::voices::mine(&self.be.cfg.state_dir.join("voice"));
                self.ut_check("UI: voice off with keep 0 days removes kept turn audio, and leaves the owner's own voices", left == 0 && own.len() == 1 && own[0].wav.is_file(), format!("{} folders left, own {:?}", left, own));
                self.set_close();
                Some(END_STAGE)
            }
            _ => Some(END_STAGE),
        }
    }
}

/// twelve sounds that are no words, 1.2 s each at 16 kHz, the same in every run: each kind quiet and loud
fn noises() -> Vec<(&'static str, Vec<f32>)> {
    const N: usize = 19200;
    let t = |i: usize| i as f32 / 16000.0;
    let mut seed = 0x2545_f491u32;
    let mut white = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32 * 2.0 - 1.0
    };
    let hiss: Vec<f32> = (0..N).map(|_| white()).collect();
    // keys: 6 ms of noise, unevenly spaced
    let keys: Vec<f32> = (0..N).map(|i| if [900, 3300, 5100, 8600, 10100, 13900, 16500].iter().any(|k| (*k..k + 96).contains(&i)) { hiss[i] } else { 0.0 }).collect();
    let wave = |f: f32, i: usize| (1..=5).map(|h| (std::f32::consts::TAU * f * h as f32 * t(i)).sin() / h as f32).sum::<f32>() / 2.3;
    let hum: Vec<f32> = (0..N).map(|i| wave(50.0, i)).collect();
    let tones: Vec<f32> = (0..N).map(|i| wave([262.0, 330.0, 392.0, 523.0, 392.0, 330.0][i * 6 / N], i) * (1.0 - (i * 6 % N) as f32 / N as f32 * 0.7)).collect();
    // a cough: two bursts of dull noise that die away
    let mut low = 0.0;
    let cough: Vec<f32> = (0..N)
        .map(|i| {
            low += (hiss[i] - low) * 0.35;
            let at = |s: usize| if i >= s { (-((i - s) as f32) / 2400.0).exp() } else { 0.0 };
            low * (at(1600) + at(8800)) * 1.6
        })
        .collect();
    // noise that swells and falls about four times a second, as syllables do
    let breath: Vec<f32> = (0..N).map(|i| hiss[i] * (std::f32::consts::PI * 4.0 * t(i)).sin().powi(2)).collect();
    let at = |x: &[f32], g: f32| x.iter().map(|v| (v * g).clamp(-1.0, 1.0)).collect::<Vec<f32>>();
    vec![
        ("silence", vec![0.0; N]),
        ("hiss, quiet", at(&hiss, 0.01)),
        ("hiss, loud", at(&hiss, 0.25)),
        ("keys, quiet", at(&keys, 0.06)),
        ("keys, loud", at(&keys, 0.8)),
        ("hum, quiet", at(&hum, 0.03)),
        ("hum, loud", at(&hum, 0.5)),
        ("tones, quiet", at(&tones, 0.05)),
        ("tones, loud", at(&tones, 0.6)),
        ("cough, quiet", at(&cough, 0.08)),
        ("cough, loud", at(&cough, 0.9)),
        ("breath, loud", at(&breath, 0.3)),
    ]
}
