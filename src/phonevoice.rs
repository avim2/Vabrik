// The owner speaks into their phone and hears the answer there. The sound comes over the phone's own encrypted link, as 16 kHz
// samples in pieces ("hear"), and this PC writes down what was said (voice/stt.rs); the phone puts the words into its message box
// or sends them, as if they had been typed. A sentence of an answer goes the other way as sound ("speak"), in the voice chosen on
// this PC. No service is called. What was recorded is held in memory until its words are known, and never written anywhere.
//
// Speech does here what typing does, and no more: it is a message. A waiting card is answered by it only where the owner switched that on (voice/cards.rs).
//
// The models are loaded when a phone needs them, each on a thread of its own, and go again after five minutes without work.
use crate::core::Shared;
use crate::phonefiles::Who;
use crate::util::*;
use crate::voice::engine::{Phrase, phrase};
use crate::voice::engine::{Small, say, use_gpu};
use crate::voice::natural::{self, Keeper, Where};
use crate::voice::stt::{SR, Stt, VAD_FILE, Vad, WHISPER_FILE};
use crate::voice::tts::Paths;
use crate::voice::{Settings, fx, models_dir, ort_dll, voices};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// the longest that one recording may be, in seconds
pub const LONGEST: usize = 300;
/// the most letters that one "speak" turns into sound (about 15 seconds of it); the rest is handed back
const BREATH: usize = 200;
/// what a phone plays
pub const OUT: u32 = 24_000;
const IDLE: Duration = Duration::from_secs(300);
/// a recording whose next piece does not come is thrown away
const LOST: Duration = Duration::from_secs(60);

struct Coming {
    n: u64,
    pcm: Vec<u8>,
    used: Instant,
    /// the words of what is over, and how many bytes that is
    said: String,
    from: usize,
}
impl Coming {
    fn new(n: u64) -> Self {
        Coming { n, pcm: vec![], used: Instant::now(), said: String::new(), from: 0 }
    }
}
type Job<A, B> = (A, Sender<Result<B, String>>);
type Desk<A, B> = Mutex<Option<Sender<Job<A, B>>>>;
struct Ear {
    /// what is not written down yet
    pcm: Vec<f32>,
    /// the phone still records: the words so far, and where a phrase is over
    open: bool,
    /// the words just before it: they tell how it goes on
    before: String,
    settings: Settings,
    qwen: PathBuf,
    names: String,
}
struct Mouth {
    text: String,
    settings: Settings,
    /// which answer it belongs to: one voice from its first word to its last
    of: String,
}
#[derive(Default)]
pub struct PhoneVoice {
    coming: Mutex<HashMap<String, Coming>>,
    ear: Desk<Ear, (String, Option<usize>)>,
    mouth: Desk<Mouth, Vec<f32>>,
}
fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
/// give a worker something to do; one that went home is called back
fn ask<A, B>(desk: &Desk<A, B>, job: A, start: impl Fn(Receiver<Job<A, B>>)) -> Result<B, String> {
    let (tx, rx) = channel();
    {
        let mut d = held(desk);
        let mut job = (job, tx);
        if let Some(s) = d.as_ref() {
            match s.send(job) {
                Ok(()) => return wait(d, rx),
                Err(e) => job = e.0,
            }
        }
        let (s, r) = channel();
        start(r);
        let _ = s.send(job);
        *d = Some(s);
        wait(d, rx)
    }
}
fn wait<A, B>(d: MutexGuard<'_, Option<Sender<Job<A, B>>>>, rx: Receiver<Result<B, String>>) -> Result<B, String> {
    drop(d);
    rx.recv_timeout(Duration::from_secs(120)).map_err(|_| "The PC took too long over it.".to_string())?
}
/// the next piece of work; None after a time without any. (Under the lock: what was sent in the last moment is still taken)
fn next<A, B>(desk: &Desk<A, B>, rx: &Receiver<Job<A, B>>) -> Option<Job<A, B>> {
    match rx.recv_timeout(IDLE) {
        Ok(j) => Some(j),
        Err(RecvTimeoutError::Disconnected) => None,
        Err(RecvTimeoutError::Timeout) => {
            let mut d = held(desk);
            let j = rx.try_recv().ok();
            if j.is_none() {
                *d = None;
            }
            j
        }
    }
}

/// the samples a phone sends: 16 bits each, the low byte first
fn samples(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
}
fn sound(x: &[f32]) -> Vec<u8> {
    x.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect()
}
/// what is said in one breath, and the rest: cut after a comma or a word, never inside one
fn breath(t: &str) -> (&str, &str) {
    if t.chars().count() <= BREATH {
        return (t, "");
    }
    let end = t.char_indices().nth(BREATH).map_or(t.len(), |c| c.0);
    let cut = t[..end].rfind([',', ';', ':']).filter(|i| *i > end / 2).map(|i| i + 1).or_else(|| t[..end].rfind(' ').filter(|i| *i > 0)).unwrap_or(end);
    (t[..cut].trim_end(), t[cut..].trim_start())
}
/// what this PC can do for a phone: ("hear", "speak")
pub fn able(llm: &Path) -> (bool, bool) {
    let m = models_dir(llm);
    let hear = m.join(WHISPER_FILE).is_file() && m.join(VAD_FILE).is_file() && crate::voice::stt::needs_vulkan().is_ok();
    (hear, m.join("model.onnx").is_file() && ort_dll(llm).is_file())
}

/// the words, and (while the phone still records) how many samples of it are over
fn listen(models: &Path, stt: &mut Option<Stt>, vad: &mut Option<Vad>, e: &Ear) -> Result<(String, Option<usize>), String> {
    if vad.is_none() {
        *vad = Some(Vad::load(models)?);
    }
    // (out of silence Whisper makes words of its own, so only what holds speech goes to it)
    let l = vad.as_mut().ok_or("no voice finder")?.segments(&e.pcm, if e.open { 300 } else { 500 })?;
    let (Some(a), Some(z)) = (l.first(), l.last()) else { return Ok((String::new(), None)) };
    let over = match phrase(&l.iter().map(|s| (s.start_s, s.end_s)).collect::<Vec<_>>(), e.pcm.len() as f32 / SR as f32) {
        Phrase::Whole(s) if e.open => Some(s),
        _ => None,
    };
    let at = |s: f32| ((s.max(0.0) * SR as f32) as usize).min(e.pcm.len());
    let said = &e.pcm[at(a.start_s - 0.3)..at((z.end_s + 0.3).min(over.unwrap_or(f32::MAX)))];
    // (a local model may have taken the graphics card since the last time, or left it)
    let gpu = use_gpu(&e.settings, &e.qwen);
    if stt.as_ref().is_none_or(|s| s.gpu != gpu) {
        *stt = None;
        *stt = Some(Stt::load(models, gpu, if gpu { 8 } else { 12 })?);
    }
    let t = stt.as_mut().ok_or("no recognizer")?.transcribe(said, format!("{} {}", e.names, e.before).trim())?;
    Ok((e.settings.apply_replace(&t).trim().to_string(), over.map(at)))
}

impl Shared {
    /// what goes into "can" of the first line
    pub(crate) fn phone_voice_can(&self) -> Vec<&'static str> {
        let (hear, speak) = able(&self.cfg.llm_root);
        [("hear", hear), ("live", hear), ("speak", speak)].into_iter().filter(|x| x.1).map(|x| x.0).collect()
    }
    /// {"n": which recording, "at": how many bytes the PC has of it, "last": it is whole now} and the next piece of the sound.
    /// The answer to the last one is what was said: {"text"}. With "look" it is the words so far, while the phone still records:
    /// {"words": of the phrases that are over, "open": of the one that is not}
    pub(crate) fn phone_hear(self: &Arc<Self>, who: &Who, req: &Value, bytes: &[u8]) -> Result<Value, String> {
        let (n, at) = (req["n"].as_u64().unwrap_or(0), req["at"].as_u64().unwrap_or(0) as usize);
        let look = req["look"] == json!(true) && req["last"] != json!(true);
        let (pcm, said, from) = {
            let mut m = held(&self.phone_voice.coming);
            m.retain(|_, c| c.used.elapsed() < LOST);
            let c = m.entry(who.key.to_string()).or_insert_with(|| Coming::new(n));
            if c.n != n || at == 0 {
                *c = Coming::new(n);
            }
            if c.pcm.len() != at {
                m.remove(who.key);
                return Err("A part of what you said got lost on the way. Say it once more.".into());
            }
            if at + bytes.len() > LONGEST * SR as usize * 2 {
                m.remove(who.key);
                return Err(format!("That was longer than {} minutes. Say it in parts.", LONGEST / 60));
            }
            c.pcm.extend_from_slice(bytes);
            c.used = Instant::now();
            if look {
                (c.pcm[c.from.min(c.pcm.len())..].to_vec(), c.said.clone(), c.from)
            } else if req["last"] != json!(true) {
                return Ok(json!({"got": c.pcm.len()}));
            } else {
                let c = m.remove(who.key).unwrap_or_else(|| Coming::new(n));
                (c.pcm[c.from.min(c.pcm.len())..].to_vec(), c.said, c.from)
            }
        };
        let (secs, took) = ((from + pcm.len()) / 2 / SR as usize, Instant::now());
        let before = said.chars().rev().take(120).collect::<Vec<_>>().into_iter().rev().collect();
        let job = Ear { pcm: samples(&pcm), open: look, before, settings: Settings::load(&self.cfg.state_dir), qwen: self.cfg.qwen_flag.clone(), names: self.phone_names() };
        let r = ask(&self.phone_voice.ear, job, |rx| {
            let me = self.clone();
            std::thread::Builder::new()
                .name("phone-ear".into())
                .spawn(move || {
                    let models = models_dir(&me.cfg.llm_root);
                    let (mut stt, mut vad) = (None, None);
                    while let Some((e, back)) = next(&me.phone_voice.ear, &rx) {
                        let _ = back.send(listen(&models, &mut stt, &mut vad, &e));
                    }
                })
                .ok();
        });
        let join = |t: &str| [said.as_str(), t].iter().filter(|x| !x.is_empty()).copied().collect::<Vec<_>>().join(" ");
        if look {
            let (t, over) = r?;
            let (mut words, mut open) = (said.clone(), t.clone());
            if let Some(k) = over {
                (words, open) = (join(&t), String::new());
                // (a phone that began anew meanwhile, or is done, has no use for it)
                if let Some(c) = held(&self.phone_voice.coming).get_mut(who.key).filter(|c| c.n == n && c.from == from) {
                    (c.said, c.from) = (words.clone(), from + 2 * k);
                }
            }
            return Ok(json!({"words": words, "open": open}));
        }
        let r = r.map(|x| join(&x.0));
        match &r {
            Ok(_) => self.phone_log(who.fp, "hear", true, format!("wrote down {} seconds of speech", secs)),
            Err(e) => self.phone_log(who.fp, "hear", false, format!("could not write down {} seconds of speech: {}", secs, e)),
        }
        // (said into a chat where a card waits: with that setting on, a yes or no answers it. voice/cards.rs)
        let sid = str_of(req, "sid");
        let began = crate::util::now_ms().saturating_sub(secs as u64 * 1000 + took.elapsed().as_millis() as u64);
        r.map(|t| match if sid.is_empty() || !self.phone_sid_visible(sid) { None } else { self.voice_card(sid, &t, began, Some(json!({"who": self.phone_who(who.fp)}))) } {
            Some(done) => {
                let say = done.map(String::from);
                self.phone_log(who.fp, "answer", say.is_ok(), format!("by voice: {}", say.as_ref().unwrap_or_else(|e| e)));
                json!({"text": "", "card": say.unwrap_or_else(|e| e)})
            }
            None => json!({"text": t}),
        })
    }
    /// names the phone may know, for the way they are written
    fn phone_names(&self) -> String {
        let l: Vec<(String, String)> = self.lock().projects.recs.iter().map(|(id, r)| (id.clone(), str_of(r, "name").to_string())).collect();
        let mut s = String::from("Vabrik");
        for (id, name) in l {
            if !name.is_empty() && s.len() + name.len() < 200 && self.phone_pid_visible(&id) {
                s += ", ";
                s += &name;
            }
        }
        s
    }
    /// {"text", "of": which answer it belongs to} -> {"rate", "data": the sound, "rest": what did not fit into one breath}
    pub(crate) fn phone_speak(self: &Arc<Self>, who: &Who, req: &Value) -> Result<Value, String> {
        let (text, rest) = breath(str_of(req, "text").trim());
        if !text.chars().any(|c| c.is_alphanumeric()) {
            return Ok(json!({"rate": OUT, "data": "", "rest": rest}));
        }
        if req["first"] == json!(true) {
            self.phone_log(who.fp, "speak", true, "had an answer read out".into());
        }
        let job = Mouth { text: text.into(), settings: Settings::load(&self.cfg.state_dir), of: format!("{}|{}", who.key, str_of(req, "of")) };
        let x = ask(&self.phone_voice.mouth, job, |rx| {
            let me = self.clone();
            std::thread::Builder::new().name("phone-mouth".into()).spawn(move || me.mouth(rx)).ok();
        })?;
        Ok(json!({"rate": OUT, "data": crate::attach::base64(&sound(&x)), "rest": rest}))
    }
    fn mouth(self: Arc<Self>, rx: Receiver<Job<Mouth, Vec<f32>>>) {
        let paths = Paths { models: models_dir(&self.cfg.llm_root), dll: ort_dll(&self.cfg.llm_root) };
        let place = Where::new(&self.cfg);
        let models = paths.models.clone();
        let mut small = Small::new(paths);
        let mut by: Option<(String, String, voices::Pick)> = None;
        while let Some((m, back)) = next(&self.phone_voice.mouth, &rx) {
            let mut go = || -> Result<Vec<f32>, String> {
                let keeper = self.phone_keeper(&place);
                if by.as_ref().is_none_or(|b| b.0 != m.of || b.1 != m.settings.voice) {
                    let mut p = voices::pick(&m.settings.voice, &models, &place);
                    if p.natural.is_some() {
                        keeper.want(true);
                        // (one that is just loading is waited for a little)
                        if !keeper.ready(Duration::from_secs(6)) {
                            p.natural = None;
                        }
                    }
                    by = Some((m.of.clone(), m.settings.voice.clone(), p));
                }
                let pick = &mut by.as_mut().ok_or("no voice")?.2;
                let mut y = fx::resample(&say(&mut small, &keeper, pick, &m.settings, &m.text)?, fx::OUT_SR, OUT);
                // a short pause after each sentence
                y.extend(std::iter::repeat_n(0.0, OUT as usize / 6));
                Ok(y)
            };
            let r = go();
            let _ = back.send(r);
        }
    }
    /// who looks after the natural voice: the window's own voice where it is on, or one for the phones
    fn phone_keeper(self: &Arc<Self>, place: &Where) -> Arc<Keeper> {
        natural::keeper_or(|| {
            let me = Arc::downgrade(self);
            Keeper::new(place.clone(), Box::new(move || me.upgrade().is_none_or(|b| b.card_taken())), Box::new(|| {}))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_breath_ends_between_words() {
        assert_eq!(breath("Short."), ("Short.", ""));
        let t = format!("{}, {}", "word ".repeat(30).trim(), "more ".repeat(30).trim());
        let (a, b) = breath(&t);
        assert!(a.ends_with("word,") && b.starts_with("more"), "{} | {}", a, b);
        // (nothing gets lost, whatever it is)
        for t in ["x".repeat(500), "ä ".repeat(300), format!("{} {}", "é".repeat(150), "ü".repeat(150))] {
            let (mut out, mut rest) = (String::new(), t.trim());
            while !rest.is_empty() {
                let (a, b) = breath(rest);
                assert!(!a.is_empty() && a.chars().count() <= BREATH);
                out += a;
                rest = b;
            }
            assert_eq!(out.replace(' ', ""), t.replace(' ', ""));
        }
    }
    #[test]
    fn sound_goes_there_and_back() {
        let x = [0.0, 0.5, -0.5, 1.0, -1.0, 2.0];
        let y = samples(&sound(&x));
        assert!(x.iter().zip(&y).all(|(a, b)| (a.clamp(-1.0, 1.0) - b).abs() < 0.001), "{:?}", y);
        assert_eq!(samples(&[1]), Vec::<f32>::new());
    }
    /// a worker that went home is called back, and nothing that was asked meanwhile is lost
    #[test]
    fn a_worker_comes_back() {
        let desk: Desk<u32, u32> = Mutex::new(None);
        let starts = std::sync::atomic::AtomicU32::new(0);
        let start = |rx: Receiver<Job<u32, u32>>| {
            starts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            // (this one goes home after a single piece of work)
            std::thread::spawn(move || {
                if let Ok((n, back)) = rx.recv() {
                    let _ = back.send(if n == 3 { Err("three".into()) } else { Ok(n * 2) });
                }
            });
        };
        assert_eq!(ask(&desk, 1, start), Ok(2));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(ask(&desk, 2, start), Ok(4));
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(ask(&desk, 3, start), Err("three".into()));
        assert_eq!(starts.load(std::sync::atomic::Ordering::SeqCst), 3);
    }
}
