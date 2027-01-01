// The voice engine: three worker threads behind one handle. The control thread owns the microphone and decides turns
// (push-to-talk key, or Silero VAD in hands-free mode) and barge-in; the STT thread has Whisper; the TTS thread speaks with
// Kokoro or with a natural voice (natural.rs, a thread and a program of its own), and queues sentences on the speaker. The
// window talks to it by commands and hears back through events (and a repaint).
// Whisper and Kokoro lie in memory only while they are used: they are fetched when the microphone opens or an answer is on
// its way (`wake`), and put away after `REST` without work. Hands-free keeps Whisper, for it may be spoken to at any time.
use super::audio::{FixtureFeed, Mic, Player};
use super::stt::{self, Stt, Vad, SR as IN_SR};
use super::natural::{Keeper, Now, Where};
use super::tts::{self, Paths, Tts};
use super::voices;
use super::{fx, Event, Mode, Settings, SttDevice};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Cmd {
    Configure(Settings),
    /// the talk key goes down: a turn with this number begins
    PttDown(u64),
    PttUp,
    /// ... and what was said in it is not wanted any more
    PttDrop,
    StopSpeaking,
    Shutdown,
}

pub use super::route::CARD;

/// how long a speech model stays in memory without work
pub const REST: Duration = Duration::from_secs(15 * 60);

/// work for the worker that hears: have Whisper ready, or write a turn down
enum Hear {
    Wake,
    Turn(Vec<f32>, Instant),
    /// somebody still speaks: what was said in turn `.0` from sample `.1` on, as far as it is here
    Look(u64, u64, Vec<f32>),
    /// the turn is over: all of it from sample `.1` on
    End(u64, u64, Vec<f32>, Instant),
}
/// work for the worker that speaks: have the voice ready, or say a sentence
enum Speak {
    Wake,
    Say(SayJob),
}
struct SayJob {
    id: u64,
    idx: usize,
    text: String,
    at: Instant,
    barge: u64,
}

pub struct Opts {
    pub models: PathBuf,
    pub dll: PathBuf,
    /// a fixture microphone and a null speaker instead of the devices (tests)
    pub test_audio: bool,
    /// Qwen mode's flag file: while it exists, "Auto" runs Whisper on the CPU
    pub qwen_flag: PathBuf,
    /// where the natural voices are, and whether a local model needs the graphics card now
    pub natural: Where,
    pub card_taken: Box<dyn Fn() -> bool + Send + Sync>,
    /// how long a speech model stays without work (`REST`)
    pub rest: Duration,
    pub notify: Arc<dyn Fn() + Send + Sync>,
}

/// shared between the window and the workers (read every frame without locking much)
#[derive(Default)]
pub struct Live {
    pub listening: AtomicBool,
    pub in_turn: AtomicBool,
    pub speaking: AtomicBool,
    pub recognising: AtomicBool,
    pub ready: AtomicBool,
    pub level: Mutex<f32>,
    /// a turn that is being spoken: where its open phrase begins and where a voice was last heard (samples), whether it is being
    /// read just now, and how long that took (ms)
    from: AtomicU64,
    voiced: AtomicU64,
    looking: AtomicBool,
    took: AtomicU64,
    pub gpu: AtomicBool,
    /// Whisper, and the small voice, lie in memory
    pub ear_in: AtomicBool,
    pub small_in: AtomicBool,
}

pub struct Engine {
    tx: Sender<Cmd>,
    say_tx: Sender<Speak>,
    sset: Arc<Mutex<Settings>>,
    pub ev: Receiver<Event>,
    pub live: Arc<Live>,
    barge: Arc<AtomicU64>,
    /// what is not to be read any more (cards that are answered)
    gone: Arc<Mutex<HashSet<u64>>>,
    prompt: Arc<Mutex<String>>,
    pub feed: Option<FixtureFeed>,
    player: Arc<Mutex<Option<Arc<Player>>>>,
    keeper: Arc<Keeper>,
}

/// a llama-server is running (Whisper then stays off the GPU in Auto)
pub fn llama_server_running() -> bool {
    let name = format!("llama-server{}", crate::os::EXE);
    crate::os::programs().iter().any(|p| p.1.eq_ignore_ascii_case(&name))
}

pub fn use_gpu(s: &Settings, qwen_flag: &std::path::Path) -> bool {
    match s.stt {
        SttDevice::Gpu => true,
        SttDevice::Cpu => false,
        SttDevice::Auto => !qwen_flag.exists() && !llama_server_running(),
    }
}

impl Engine {
    pub fn start(o: Opts, settings: Settings) -> Engine {
        let (tx, rx) = channel::<Cmd>();
        let (say_tx, say_rx) = channel::<Speak>();
        let (ev_tx, ev) = channel::<Event>();
        let live = Arc::new(Live::default());
        let barge = Arc::new(AtomicU64::new(1));
        let gone: Arc<Mutex<HashSet<u64>>> = Default::default();
        let prompt = Arc::new(Mutex::new(String::new()));
        let shared_settings = Arc::new(Mutex::new(settings.clone()));
        let player: Arc<Mutex<Option<Arc<Player>>>> = Arc::new(Mutex::new(None));
        let notify = o.notify.clone();
        let send = {
            let n = notify.clone();
            let t = ev_tx.clone();
            Arc::new(move |e: Event| {
                let _ = t.send(e);
                n();
            })
        };
        // fixture microphone (tests) exists from the start so the test can play into it
        let (fixture, feed) = if o.test_audio {
            let (m, f) = Mic::fixture();
            (Some(m), Some(f))
        } else {
            (None, None)
        };
        // STT worker
        let (stt_tx, stt_rx) = channel::<Hear>();
        let rest = o.rest;
        {
            let (models, live2, send2, prompt2, qwen, sset) = (o.models.clone(), live.clone(), send.clone(), prompt.clone(), o.qwen_flag.clone(), shared_settings.clone());
            std::thread::Builder::new()
                .name("voice-stt".into())
                .spawn(move || {
                    let mut stt: Option<Stt> = None;
                    let mut vad: Option<Vad> = None;
                    let mut take = Take::default();
                    loop {
                        let job = match stt_rx.recv_timeout(rest) {
                            Ok(j) => j,
                            Err(RecvTimeoutError::Disconnected) => break,
                            Err(RecvTimeoutError::Timeout) => {
                                if !hands_free(&sset.lock().unwrap()) {
                                    stt = None;
                                    live2.ear_in.store(false, Ordering::Relaxed);
                                }
                                continue;
                            }
                        };
                        // (a local model may have taken the graphics card since the last time, or left it)
                        let gpu = use_gpu(&sset.lock().unwrap(), &qwen);
                        if stt.as_ref().is_none_or(|s| s.gpu != gpu) {
                            let t0 = Instant::now();
                            stt = None;
                            live2.ear_in.store(false, Ordering::Relaxed);
                            let mut s = match Stt::load(&models, gpu, if gpu { 8 } else { 12 }) {
                                Ok(s) => s,
                                Err(e) => {
                                    live2.looking.store(false, Ordering::Relaxed);
                                    send2(Event::Error(e));
                                    continue;
                                }
                            };
                            // one warm-up pass while the owner still speaks (the first Vulkan run compiles its pipelines: about 1.5 s)
                            if matches!(job, Hear::Wake) {
                                let warm: Vec<f32> = (0..IN_SR as usize * 3 / 2).map(|i| ((i as f32 * 0.37).sin()) * 0.001).collect();
                                let _ = s.transcribe(&warm, "");
                            }
                            stt = Some(s);
                            live2.gpu.store(gpu, Ordering::Relaxed);
                            live2.ear_in.store(true, Ordering::Relaxed);
                            send2(Event::Loaded { ear: true, ms: t0.elapsed().as_millis() as u64 });
                        }
                        let Some(stt) = stt.as_mut() else { continue };
                        let (audio, ended) = match job {
                            Hear::Wake => continue,
                            Hear::Turn(a, t) => (a, t),
                            Hear::Look(turn, start, audio) => {
                                let t0 = Instant::now();
                                let p = prompt2.lock().unwrap().clone();
                                if let Err(e) = take.look(stt, ear(&mut vad, &models), &p, (turn, start), &audio, false, &live2, &*send2) {
                                    send2(Event::Error(e));
                                }
                                live2.took.store(t0.elapsed().as_millis() as u64, Ordering::Relaxed);
                                live2.looking.store(false, Ordering::Relaxed);
                                continue;
                            }
                            Hear::End(turn, start, audio, ended) => {
                                live2.recognising.store(true, Ordering::Relaxed);
                                let p = prompt2.lock().unwrap().clone();
                                let r = take.look(stt, ear(&mut vad, &models), &p, (turn, start), &audio, true, &live2, &*send2);
                                live2.recognising.store(false, Ordering::Relaxed);
                                if let Err(e) = r {
                                    send2(Event::Error(e));
                                }
                                send2(Event::Heard { turn, text: take.said.join(" "), stt_ms: ended.elapsed().as_millis() as u64, audio });
                                continue;
                            }
                        };
                        live2.recognising.store(true, Ordering::Relaxed);
                        let p = prompt2.lock().unwrap().clone();
                        let r = stt.transcribe(&audio, &p);
                        live2.recognising.store(false, Ordering::Relaxed);
                        match r {
                            Ok(text) => send2(Event::Heard { turn: 0, text, stt_ms: ended.elapsed().as_millis() as u64, audio }),
                            Err(e) => send2(Event::Error(e)),
                        }
                    }
                })
                .ok();
        }
        let keeper = Keeper::new(o.natural.clone(), o.card_taken, {
            let n = notify.clone();
            Box::new(move || n())
        });
        super::natural::take_over(&keeper);
        // TTS worker
        {
            let (keeper, place, gone) = (keeper.clone(), o.natural.clone(), gone.clone());
            let (paths, send2, barge2, sset, player2, live2) = (Paths { models: o.models.clone(), dll: o.dll.clone() }, send.clone(), barge.clone(), shared_settings.clone(), player.clone(), live.clone());
            std::thread::Builder::new()
                .name("voice-tts".into())
                .spawn(move || {
                    let models = paths.models.clone();
                    let mut small = Small::new(paths);
                    // (the reply that is being read, and who reads it: one voice from its first word to its last)
                    let mut by: (u64, String, voices::Pick) = (u64::MAX, String::new(), voices::Pick { small: None, natural: None });
                    let tell = |small: &mut Small| {
                        live2.small_in.store(small.here(), Ordering::Relaxed);
                        if let Some(ms) = small.took.take() {
                            send2(Event::Loaded { ear: false, ms });
                        }
                    };
                    loop {
                        let job = match say_rx.recv_timeout(rest) {
                            Ok(Speak::Say(j)) => j,
                            // an answer is on its way. Where a natural voice reads it, the small one is not needed
                            Ok(Speak::Wake) => {
                                let s = sset.lock().unwrap().clone();
                                if s.enabled && s.speak && voices::pick(&s.voice, &models, &place).natural.is_none() {
                                    if let Err(e) = small.get(&s, None) {
                                        send2(Event::Error(e));
                                    }
                                    tell(&mut small);
                                }
                                continue;
                            }
                            Err(RecvTimeoutError::Timeout) => {
                                small.rest();
                                tell(&mut small);
                                continue;
                            }
                            Err(RecvTimeoutError::Disconnected) => break,
                        };
                        if job.barge != barge2.load(Ordering::Relaxed) || gone.lock().unwrap().contains(&job.id) {
                            continue;
                        }
                        let s = sset.lock().unwrap().clone();
                        if by.0 != job.id || job.idx == 0 || by.1 != s.voice {
                            let mut p = voices::pick(&s.voice, &models, &place);
                            // one that is just loading is waited for a little
                            if p.natural.is_some() && !keeper.ready(Duration::from_secs(6)) {
                                p.natural = None;
                            }
                            by = (job.id, s.voice.clone(), p);
                        }
                        // a long first sentence starts sounding sooner when its first clause is made on its own
                        let parts = first_clause(&job.text, job.idx);
                        let n = parts.len();
                        for (k, part) in parts.into_iter().enumerate() {
                            let made = say(&mut small, &keeper, &mut by.2, &s, &part);
                            tell(&mut small);
                            let mut y = match made {
                                Ok(y) => y,
                                Err(e) => {
                                    send2(Event::Error(e));
                                    break;
                                }
                            };
                            // a short pause after each sentence (a shorter one after a clause)
                            y.extend(std::iter::repeat(0.0).take(fx::OUT_SR as usize / if k + 1 < n { 12 } else { 6 }));
                            if job.barge != barge2.load(Ordering::Relaxed) {
                                break;
                            }
                            let pl = player2.lock().unwrap().clone();
                            // (held until it is in the speaker's queue: `forget` finds it in one place or the other)
                            let gone = gone.lock().unwrap();
                            if gone.contains(&job.id) {
                                break;
                            }
                            if let Some(pl) = pl {
                                pl.push(&y, job.id, job.idx);
                                live2.speaking.store(true, Ordering::Relaxed);
                                if k == 0 {
                                    send2(Event::Speaking { id: job.id, idx: job.idx, first_audio_ms: Some(job.at.elapsed().as_millis() as u64) });
                                }
                            }
                        }
                    }
                })
                .ok();
        }
        // control thread
        {
            let (live2, send2, barge2, player2, sset) = (live.clone(), send.clone(), barge.clone(), player.clone(), shared_settings.clone());
            let (keeper, place) = (keeper.clone(), o.natural);
            let (models, dll) = (o.models.clone(), o.dll.clone());
            std::thread::Builder::new()
                .name("voice-control".into())
                .spawn(move || {
                    control(rx, Ctl { live: live2, send: send2, barge: barge2, player: player2, sset, stt_tx, models, dll, keeper, place, fixture, test_audio: o.test_audio, settings });
                })
                .ok();
        }
        Engine { tx, say_tx, sset: shared_settings, ev, live, barge, gone, prompt, feed, player, keeper }
    }

    pub fn cmd(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
    /// speak a sentence of reply `id`
    pub fn say(&self, id: u64, idx: usize, text: &str) {
        let _ = self.say_tx.send(Speak::Say(SayJob { id, idx, text: text.to_string(), at: Instant::now(), barge: self.barge.load(Ordering::Relaxed) }));
    }
    /// what `id` says is out of date: it is not read, or no further. Everything else is read as it was
    pub fn forget(&self, id: u64) {
        let mut gone = self.gone.lock().unwrap();
        gone.insert(id);
        if let Some(p) = self.player.lock().unwrap().as_ref() {
            p.cut(id);
        }
    }
    /// how it stands with the natural voice
    pub fn natural(&self) -> Now {
        self.keeper.now()
    }
    /// play a sound that is ready (a voice that was just made)
    pub fn play(&self, x: &[f32], sr: u32) {
        if let Some(p) = self.player.lock().unwrap().as_ref() {
            let _ = p.stop_now();
            p.push(&fx::plain(x, sr, 0.0, 1.0), 0, 0);
        }
    }
    /// an answer is on its way: the voice that will read it is fetched meanwhile
    pub fn wake(&self) {
        self.keeper.wake();
        let _ = self.say_tx.send(Speak::Wake);
    }
    pub fn set_prompt(&self, p: &str) {
        *self.prompt.lock().unwrap() = p.to_string();
    }
    /// what the stand-in speaker played (tests)
    pub fn captured(&self) -> Vec<f32> {
        self.player.lock().unwrap().as_ref().map(|p| p.captured()).unwrap_or_default()
    }
    pub fn playing(&self) -> bool {
        self.player.lock().unwrap().as_ref().map(|p| p.playing()).unwrap_or(false)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Shutdown);
        self.keeper.quit();
    }
}

struct Ctl {
    live: Arc<Live>,
    send: Arc<dyn Fn(Event) + Send + Sync>,
    barge: Arc<AtomicU64>,
    player: Arc<Mutex<Option<Arc<Player>>>>,
    sset: Arc<Mutex<Settings>>,
    stt_tx: Sender<Hear>,
    models: PathBuf,
    dll: PathBuf,
    keeper: Arc<Keeper>,
    place: Where,
    fixture: Option<Mic>,
    test_audio: bool,
    settings: Settings,
}

enum Cap {
    Idle,
    /// push-to-talk: from this sample; `up` once the key is released (a short tail is still taken)
    Ptt { turn: u64, start: u64, looked: u64, up: Option<(Instant, u64)> },
    /// hands-free: a turn in progress
    Hands { start: u64, last_speech: u64, speech: u64 },
}

const TICK: Duration = Duration::from_millis(20);
const PREROLL: u64 = IN_SR as u64 * 3 / 10;
const VAD_HOP: u64 = 1536; // 96 ms

fn control(rx: Receiver<Cmd>, mut c: Ctl) {
    let mut mic: Option<Mic> = None;
    let mut cap = Cap::Idle;
    let mut vad: Option<Vad> = None;
    let mut vad_at: u64 = 0;
    let mut speechy = 0u32;
    let mut kept = false;
    let mut last_level = Instant::now();
    let mut was_playing = false;
    let mut last_id: u64 = 0;
    let open_player = |name: &str, test: bool| -> Result<Player, String> { if test { Ok(Player::null()) } else { Player::open(name) } };
    let (mut mouth, mut ear_at) = (Tries::default(), Tries::default());
    match open_player(&c.settings.speaker, c.test_audio) {
        Ok(p) => *c.player.lock().unwrap() = Some(Arc::new(p)),
        Err(e) => if mouth.fails() {
            (c.send)(Event::Error(e));
        },
    }
    let who = |c: &Ctl| c.keeper.want(c.settings.enabled && c.settings.speak && voices::pick(&c.settings.voice, &c.models, &c.place).natural.is_some());
    who(&c);
    match stt::lacks(&c.models).or_else(|| tts::lacks(&Paths { models: c.models.clone(), dll: c.dll.clone() })) {
        Some(e) => (c.send)(Event::Error(e)),
        None => {
            c.live.ready.store(true, Ordering::Relaxed);
            (c.send)(Event::Ready);
        }
    }
    loop {
        // commands
        let mut quit = false;
        loop {
            match rx.try_recv() {
                Ok(Cmd::Shutdown) => {
                    quit = true;
                    break;
                }
                Ok(Cmd::Configure(s)) => {
                    let old = std::mem::replace(&mut c.settings, s.clone());
                    *c.sset.lock().unwrap() = s.clone();
                    if old.speaker != s.speaker && !c.test_audio {
                        match Player::open(&s.speaker) {
                            Ok(p) => *c.player.lock().unwrap() = Some(Arc::new(p)),
                            Err(e) => (c.send)(Event::Error(e)),
                        }
                    }
                    who(&c);
                    if old.mic != s.mic || old.mode != s.mode || !s.enabled {
                        ear_at = Tries::default();
                        mic = None;
                        cap = Cap::Idle;
                        c.live.in_turn.store(false, Ordering::Relaxed);
                    }
                }
                Ok(Cmd::PttDrop) => {
                    if matches!(cap, Cap::Ptt { .. }) {
                        cap = Cap::Idle;
                        c.live.in_turn.store(false, Ordering::Relaxed);
                        (c.send)(Event::TurnEnd { audio_ms: 0 });
                        if !hands_free(&c.settings) && !c.test_audio {
                            mic = None;
                        }
                    }
                }
                Ok(Cmd::PttDown(turn)) => {
                    if !c.settings.enabled {
                        continue;
                    }
                    barge_in(&c);
                    let _ = c.stt_tx.send(Hear::Wake);
                    if mic.is_none() {
                        mic = open_mic(&c);
                    }
                    if let Some(m) = &mic {
                        let t = m.total();
                        let start = t.saturating_sub(IN_SR as u64 / 10);
                        // (the turn before was let go a moment ago: its words come first)
                        if let Cap::Ptt { turn, start, up: Some((at, _)), .. } = &cap {
                            let (audio, first) = m.since(*start);
                            finish_ptt(&c, *turn, first, audio, *at);
                        }
                        c.live.from.store(start, Ordering::Relaxed);
                        c.live.voiced.store(start, Ordering::Relaxed);
                        cap = Cap::Ptt { turn, start, looked: t, up: None };
                        c.live.in_turn.store(true, Ordering::Relaxed);
                        (c.send)(Event::TurnStart);
                    }
                }
                Ok(Cmd::PttUp) => {
                    if let (Cap::Ptt { up, .. }, Some(m)) = (&mut cap, &mic) {
                        if up.is_none() {
                            *up = Some((Instant::now(), m.total()));
                        }
                    }
                }
                Ok(Cmd::StopSpeaking) => barge_in(&c),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    quit = true;
                    break;
                }
            }
        }
        if quit {
            break;
        }
        // a speaker or a microphone went away: what waited for it is let go, and another one is looked for now and then
        if c.player.lock().unwrap().as_ref().is_some_and(|p| p.lost()) {
            *c.player.lock().unwrap() = None;
        }
        if !c.test_audio && c.player.lock().unwrap().is_none() && mouth.due() {
            match Player::open(&c.settings.speaker) {
                Ok(p) => {
                    *c.player.lock().unwrap() = Some(Arc::new(p));
                    if mouth.well() {
                        (c.send)(Event::Again);
                    }
                }
                Err(e) => if mouth.fails() {
                    (c.send)(Event::Error(e));
                },
            }
        }
        if mic.as_ref().is_some_and(|m| m.lost()) {
            if let (Cap::Ptt { turn, start, .. }, Some(m)) = (&cap, &mic) {
                let (audio, first) = m.since(*start);
                finish_ptt(&c, *turn, first, audio, Instant::now());
            } else if matches!(cap, Cap::Hands { .. }) {
                c.live.in_turn.store(false, Ordering::Relaxed);
                (c.send)(Event::TurnEnd { audio_ms: 0 });
            }
            (mic, cap) = (None, Cap::Idle);
        }
        // the speaker went quiet: the reply has been spoken
        let pl = c.player.lock().unwrap().clone();
        let playing = pl.as_ref().map(|p| p.playing()).unwrap_or(false);
        if let Some((id, _)) = pl.as_ref().and_then(|p| p.current()) {
            last_id = id;
        }
        if was_playing && !playing {
            c.live.speaking.store(false, Ordering::Relaxed);
            (c.send)(Event::SpokeAll { id: last_id });
        }
        was_playing = playing;
        // hands-free keeps the microphone open while voice is on; push-to-talk opens it for a turn only
        let hands = hands_free(&c.settings);
        if hands != kept {
            kept = hands;
            if hands && c.live.ready.load(Ordering::Relaxed) {
                let _ = c.stt_tx.send(Hear::Wake);
            }
        }
        if hands && mic.is_none() && ear_at.due() {
            match mic_of(&c) {
                Ok(m) => {
                    vad_at = m.total();
                    mic = Some(m);
                    if ear_at.well() {
                        (c.send)(Event::Again);
                    }
                }
                Err(e) => if ear_at.fails() {
                    (c.send)(Event::Error(e));
                },
            }
        }
        if hands && vad.is_none() {
            match Vad::load(&c.models) {
                Ok(v) => vad = Some(v),
                Err(e) => {
                    (c.send)(Event::Error(e));
                    c.settings.mode = Mode::PushToTalk;
                }
            }
        }
        let listening = mic.is_some() && (hands || matches!(cap, Cap::Ptt { .. }));
        if c.live.listening.swap(listening, Ordering::Relaxed) != listening {
            (c.send)(Event::Listening(listening));
        }
        if let Some(m) = &mic {
            let lv = m.level();
            *c.live.level.lock().unwrap() = lv;
            if listening && last_level.elapsed() > Duration::from_millis(100) {
                last_level = Instant::now();
                (c.send)(Event::Level(lv));
            }
        }
        // push-to-talk, the key still down: what is said now and then as far as it goes, and an end when nobody says anything
        if let (Cap::Ptt { turn, looked, up, .. }, Some(m)) = (&mut cap, &mic) {
            let total = m.total();
            let took = c.live.took.load(Ordering::Relaxed);
            if up.is_none() && total >= *looked + IN_SR as u64 * took.clamp(600, 6000) / 1000 && !c.live.looking.swap(true, Ordering::Relaxed) {
                *looked = total;
                let (audio, first) = m.since(c.live.from.load(Ordering::Relaxed));
                let _ = c.stt_tx.send(Hear::Look(*turn, first, audio));
            }
            if up.is_none() && total > c.live.voiced.load(Ordering::Relaxed) + IN_SR as u64 * 60 {
                *up = Some((Instant::now(), total));
                (c.send)(Event::Quiet);
            }
        }
        // push-to-talk: the key is up and the tail is in
        if let (Cap::Ptt { turn, start, up: Some((at, up_total)), .. }, Some(m)) = (&cap, &mic) {
            let total = m.total();
            if total >= up_total + IN_SR as u64 / 5 || at.elapsed() > Duration::from_millis(400) {
                let (audio, first) = m.since(*start);
                finish_ptt(&c, *turn, first, audio, *at);
                cap = Cap::Idle;
                if !hands && !c.test_audio {
                    mic = None;
                }
            }
        }
        // hands-free: VAD every 96 ms
        if hands {
            if let (Some(m), Some(v)) = (&mic, vad.as_mut()) {
                let total = m.total();
                while total >= vad_at + VAD_HOP {
                    vad_at += VAD_HOP;
                    let (all, first) = m.since(vad_at.saturating_sub(IN_SR as u64));
                    let n = (vad_at.saturating_sub(first) as usize).min(all.len());
                    let win = &all[..n];
                    let p = v.probs(win).ok().map(|ps| {
                        let k = ps.len().saturating_sub(3);
                        let tail = &ps[k..];
                        if tail.is_empty() { 0.0 } else { tail.iter().sum::<f32>() / tail.len() as f32 }
                    }).unwrap_or(0.0);
                    let recent = &win[win.len().saturating_sub(VAD_HOP as usize)..];
                    let rms = (recent.iter().map(|x| x * x).sum::<f32>() / recent.len().max(1) as f32).sqrt();
                    let db = 20.0 * (rms + 1e-9).log10();
                    // while the voice plays: higher bars, so its own echo does not open a turn (a headset needs none)
                    let echo = pl.as_ref().map(|p| p.playing()).unwrap_or(false);
                    let (pon, dbon) = if echo { (0.8, -32.0) } else { (0.5, -52.0) };
                    let speech = p > pon && db > dbon;
                    match &mut cap {
                        Cap::Idle => {
                            speechy = if speech { speechy + 1 } else { 0 };
                            if speechy >= 2 {
                                speechy = 0;
                                barge_in(&c);
                                let start = vad_at.saturating_sub(2 * VAD_HOP + PREROLL);
                                cap = Cap::Hands { start, last_speech: vad_at, speech: 2 * VAD_HOP };
                                c.live.in_turn.store(true, Ordering::Relaxed);
                                (c.send)(Event::TurnStart);
                            }
                        }
                        Cap::Hands { start, last_speech, speech: sp } => {
                            if p > 0.35 && db > dbon - 6.0 {
                                *last_speech = vad_at;
                                *sp += VAD_HOP;
                            }
                            let silence_ms = (vad_at - *last_speech) * 1000 / IN_SR as u64;
                            let long = (vad_at - *start) > IN_SR as u64 * 60;
                            if silence_ms >= c.settings.silence_ms.max(300) as u64 || long {
                                let (audio, _) = m.since(*start);
                                let keep = ((*last_speech - *start) + IN_SR as u64 / 4) as usize;
                                let audio: Vec<f32> = audio.into_iter().take(keep).collect();
                                // the end of speech was `silence_ms` ago: the latency counts from there
                                let ended = Instant::now() - Duration::from_millis(silence_ms);
                                if *sp * 1000 / IN_SR as u64 >= 300 {
                                    finish_turn(&c, audio, ended);
                                } else {
                                    c.live.in_turn.store(false, Ordering::Relaxed);
                                    (c.send)(Event::TurnEnd { audio_ms: 0 });
                                }
                                cap = Cap::Idle;
                            }
                        }
                        Cap::Ptt { .. } => {}
                    }
                }
            }
        }
        std::thread::sleep(TICK);
    }
    c.live.listening.store(false, Ordering::Relaxed);
}

fn open_mic(c: &Ctl) -> Option<Mic> {
    mic_of(c).map_err(|e| (c.send)(Event::Error(e))).ok()
}
fn mic_of(c: &Ctl) -> Result<Mic, String> {
    if c.test_audio {
        // the fixture lives for the engine's life; hand out a view of it
        return c.fixture.as_ref().map(|f| f.share()).ok_or("no microphone found".into());
    }
    Mic::open(&c.settings.mic)
}
/// when a device that is not there is looked for again: after two seconds, and after five while there is none. That there is none is said once
#[derive(Default)]
struct Tries {
    next: Option<Instant>,
    said: bool,
}
impl Tries {
    fn due(&self) -> bool {
        self.next.is_none_or(|t| Instant::now() >= t)
    }
    /// true: it was said that there is none, so that is over now
    fn well(&mut self) -> bool {
        self.next = Some(Instant::now() + Duration::from_secs(2));
        std::mem::take(&mut self.said)
    }
    /// true: this has to be said
    fn fails(&mut self) -> bool {
        self.next = Some(Instant::now() + Duration::from_secs(5));
        !std::mem::replace(&mut self.said, true)
    }
}

fn finish_turn(c: &Ctl, audio: Vec<f32>, ended: Instant) {
    c.live.in_turn.store(false, Ordering::Relaxed);
    let ms = audio.len() as u64 * 1000 / IN_SR as u64;
    (c.send)(Event::TurnEnd { audio_ms: ms });
    if ms >= 250 {
        let _ = c.stt_tx.send(Hear::Turn(audio, ended));
    }
}

/// ... of the talk key: its end is told in any case, for its words stand in a box already
fn finish_ptt(c: &Ctl, turn: u64, start: u64, audio: Vec<f32>, ended: Instant) {
    c.live.in_turn.store(false, Ordering::Relaxed);
    (c.send)(Event::TurnEnd { audio_ms: audio.len() as u64 * 1000 / IN_SR as u64 });
    let _ = c.stt_tx.send(Hear::End(turn, start, audio, ended));
}

fn ear<'a>(vad: &'a mut Option<Vad>, models: &std::path::Path) -> Option<&'a mut Vad> {
    if vad.is_none() {
        *vad = Vad::load(models).ok();
    }
    vad.as_mut()
}

/// how a piece of speech stands: (from, to) of its voices, in seconds, and how long it is
#[derive(Debug, PartialEq)]
pub(crate) enum Phrase {
    Nobody,
    Open,
    /// it is over here: a pause, or it became too long to be read in one go
    Whole(f32),
}
pub(crate) fn phrase(v: &[(f32, f32)], len: f32) -> Phrase {
    let Some(end) = v.last().map(|x| x.1) else { return Phrase::Nobody };
    if end + 0.7 <= len {
        return Phrase::Whole(end + 0.25);
    }
    if len > 20.0 {
        let gap = v.windows(2).filter(|w| w[0].1 > 5.0).max_by(|a, b| (a[1].0 - a[0].1).total_cmp(&(b[1].0 - b[0].1)));
        if let Some(w) = gap {
            return Phrase::Whole((w[0].1 + w[1].0) / 2.0);
        }
        if len > 26.0 {
            return Phrase::Whole(len);
        }
    }
    Phrase::Open
}

/// a turn of the talk key as it is being written down: the phrases that are over, and where the open one begins
#[derive(Default)]
struct Take {
    turn: u64,
    from: u64,
    said: Vec<String>,
}
impl Take {
    #[allow(clippy::too_many_arguments)]
    fn look(&mut self, stt: &mut Stt, mut vad: Option<&mut Vad>, prompt: &str, (turn, start): (u64, u64), audio: &[f32], end: bool, live: &Live, send: &(dyn Fn(Event) + Send + Sync)) -> Result<(), String> {
        if self.turn != turn {
            *self = Take { turn, from: start, said: vec![] };
        }
        self.from = self.from.max(start);
        let sr = IN_SR as f32;
        loop {
            let open = &audio[((self.from - start) as usize).min(audio.len())..];
            let len = open.len() as f32 / sr;
            let v: Vec<(f32, f32)> = match vad.as_mut() {
                _ if open.len() < 512 => vec![],
                Some(x) => x.segments(open, 300)?.iter().map(|s| (s.start_s, s.end_s)).collect(),
                None => vec![(0.0, len)],
            };
            if let Some(x) = v.last() {
                live.voiced.fetch_max(self.from + (x.1 * sr) as u64, Ordering::Relaxed);
            }
            let how = phrase(&v, len);
            let n = self.said.len() as u32;
            // (a whole turn in which no voice was found is read all the same: it may have been a very quiet one)
            let quiet = how == Phrase::Nobody && !(end && n == 0 && len > 0.25);
            let upto = if let Phrase::Whole(s) = how { ((s * sr) as usize).min(open.len()) } else { open.len() };
            let last = end && upto + IN_SR as usize / 2 >= open.len() || end && quiet;
            if quiet {
                if !end && len > 1.5 {
                    self.from += open.len() as u64 - IN_SR as u64 / 2;
                }
            } else {
                // (what was said before it tells how it goes on)
                let before: String = self.said.last().map(|s| s.chars().rev().take(120).collect::<Vec<_>>().into_iter().rev().collect()).unwrap_or_default();
                let text = stt.transcribe(&open[..upto], format!("{} {}", prompt, before).trim())?;
                let whole = end || matches!(how, Phrase::Whole(_));
                if whole {
                    self.from += upto as u64;
                    self.said.push(text.clone());
                }
                send(Event::Part { turn, n, text, whole });
            }
            live.from.store(self.from, Ordering::Relaxed);
            if last || !end {
                return Ok(());
            }
        }
    }
}

fn barge_in(c: &Ctl) {
    c.barge.fetch_add(1, Ordering::Relaxed);
    let pl = c.player.lock().unwrap().clone();
    if let Some(p) = pl {
        if let Some((id, idx)) = p.stop_now() {
            c.live.speaking.store(false, Ordering::Relaxed);
            (c.send)(Event::Interrupted { id, idx });
        }
    }
}

fn hands_free(s: &Settings) -> bool {
    s.enabled && s.mode == Mode::HandsFree
}

/// the small voice, in memory only once somebody needs it
pub(crate) struct Small {
    paths: Paths,
    tts: Option<Tts>,
    respell: String,
    /// it was just fetched, and that took so many milliseconds
    took: Option<u64>,
}
impl Small {
    pub(crate) fn new(paths: Paths) -> Small {
        Small { paths, tts: None, respell: String::new(), took: None }
    }
    pub(crate) fn rest(&mut self) {
        self.tts = None;
    }
    pub(crate) fn here(&self) -> bool {
        self.tts.is_some()
    }
    /// ready to speak with this voice of its own (None: the robot)
    fn get(&mut self, s: &Settings, one: Option<&str>) -> Result<&mut Tts, String> {
        if self.tts.is_none() {
            let t0 = Instant::now();
            self.tts = Some(Tts::load(&self.paths, 6)?);
            self.respell.clear();
            self.took = Some(t0.elapsed().as_millis() as u64);
        }
        let t = self.tts.as_mut().ok_or("no voice")?;
        if self.respell != s.respell {
            self.respell = s.respell.clone();
            t.g2p.set_respellings(&self.respell);
        }
        t.set_voice(&self.paths.models, one)?;
        Ok(t)
    }
}

/// one piece of a reply as sound. When the natural voice fails (a local model took the card), the small one reads on to the end of the reply
pub(crate) fn say(small: &mut Small, keeper: &Keeper, by: &mut voices::Pick, s: &Settings, text: &str) -> Result<Vec<f32>, String> {
    let (speed, pitch) = (s.speed.clamp(0.7, 1.4), s.pitch.clamp(-4.0, 4.0));
    if let Some(who) = by.natural.clone() {
        match keeper.say(&who, &voices::spoken(text, &s.respell)) {
            Ok((x, sr)) => return Ok(fx::plain(&x, sr, pitch, speed)),
            Err(_) => by.natural = None,
        }
    }
    let tts = small.get(s, by.small.as_deref())?;
    if by.small.is_some() {
        return Ok(fx::plain(&tts.synth(text, speed)?, tts::SR, pitch, 1.0));
    }
    let (pace, apart) = if s.effects { s.style.delivery() } else { (1.0, false) };
    let raw = tts.synth_paced(text, speed * pace, apart)?;
    let mut p = super::tool::base_fx(pitch);
    p.on = s.effects;
    p.robot = s.style.stack(pitch, s.metal, s.human, s.clarity);
    Ok(fx::chain(&raw, &p))
}

/// the first sentence of a reply, when long, as [first clause, rest] (cut at a comma after at least 4 words)
fn first_clause(text: &str, idx: usize) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if idx == 0 && words.len() >= 10 {
        if let Some(i) = words.iter().enumerate().position(|(i, w)| i >= 3 && i + 4 < words.len() && w.ends_with(',')) {
            return vec![words[..=i].join(" "), words[i + 1..].join(" ")];
        }
    }
    vec![text.to_string()]
}

#[cfg(test)]
mod tests {
    /// without a microphone it is looked for every few seconds, and said once; when it is there again, that is said too
    #[test]
    fn a_device_that_is_not_there_is_named_once() {
        let mut t = super::Tries::default();
        assert!(t.due() && t.fails() && !t.due());
        assert!(!t.fails() && !t.fails());
        t.next = Some(std::time::Instant::now());
        assert!(t.due() && t.well() && !t.due(), "it is back: said, and one that goes at once again is not opened over and over");
        assert!(!t.well() && t.fails());
    }
    #[test]
    fn a_pause_ends_a_phrase() {
        use super::{phrase, Phrase::*};
        assert_eq!(phrase(&[], 3.0), Nobody);
        assert_eq!(phrase(&[(0.2, 2.5)], 2.9), Open);
        assert_eq!(phrase(&[(0.2, 1.0), (1.4, 2.0)], 2.8), Whole(2.25));
        assert_eq!(phrase(&[(0.0, 8.0), (8.4, 12.0), (12.9, 20.9)], 21.0), Whole(12.45));
        assert_eq!(phrase(&[(0.0, 21.0)], 21.0), Open);
        assert_eq!(phrase(&[(0.0, 27.0)], 27.0), Whole(27.0));
    }
    #[test]
    fn first_clause_split() {
        let v = super::first_clause("Here is the first sentence of a long reply, read out loud for the barge in check.", 0);
        assert_eq!(v, vec!["Here is the first sentence of a long reply,".to_string(), "read out loud for the barge in check.".into()]);
        assert_eq!(super::first_clause("Short one, really.", 0).len(), 1);
        assert_eq!(super::first_clause("Here is the first sentence of a long reply, read out loud for the barge in check.", 1).len(), 1);
    }
}
