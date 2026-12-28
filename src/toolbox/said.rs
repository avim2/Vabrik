// What is said in a recording, with the time of every word: for open_document and subtitles, and for a file attached to a
// message. Written down on this PC by voice chat's speech recognition (Whisper).
//
// An hour of speech takes minutes, on a PC without a graphics card much longer. So of() starts the work, waits a little, and
// gives what there is; the work goes on behind it, one recording at a time, as long as a chat that asked for it is there, and is
// kept as far as it came. It is kept where docs.rs keeps the words of documents.
use super::docs::{again, keep, kept, mark};
use super::Here;
use crate::attach::clock;
use crate::util::*;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const RECORDINGS: [&str; 20] = ["mp3", "m4a", "aac", "wma", "wav", "flac", "ogg", "opus", "amr", "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "3gp", "mts"];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Word {
    /// from and to, in seconds
    pub a: f64,
    pub b: f64,
    /// with a blank in front where a new word begins
    pub t: String,
}
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Said {
    /// "en"; "" as long as nobody spoke
    pub lang: String,
    pub secs: f64,
    /// how far it is written down
    pub upto: f64,
    pub whole: bool,
    pub words: Vec<Word>,
}

/// line by line, each with its time: a new one after a pause, or where a sentence ends and the line is long enough
pub fn told(s: &Said) -> String {
    let (mut out, mut line, mut from, mut last) = (String::new(), String::new(), 0.0, 0.0);
    let mut end = |line: &mut String, from: f64| {
        if !line.trim().is_empty() {
            out.push_str(&format!("[{}] {}\n", clock(from), line.trim()));
        }
        line.clear();
    };
    for w in &s.words {
        let n = line.chars().count();
        if n > 0 && (w.a - last > 2.0 || n > 160 && line.ends_with(['.', '?', '!', '\u{3002}', '\u{2026}']) || n > 600 && w.t.starts_with(' ')) {
            end(&mut line, from);
        }
        if line.is_empty() {
            from = w.a;
        }
        line.extend(w.t.chars().map(|c| if c.is_control() { ' ' } else { c }));
        last = w.b;
    }
    end(&mut line, from);
    out
}

/// the language a model names ("de", "German") as Whisper calls it
#[cfg(feature = "voice")]
pub fn language(t: &str) -> Result<Option<String>, String> {
    let t = t.trim().to_lowercase();
    if t.is_empty() || t == "auto" {
        return Ok(None);
    }
    // (de-AT, en_US)
    let short = t.split(['-', '_']).next().unwrap_or(&t);
    [t.as_str(), short].iter().filter(|x| !x.contains('\0')).find_map(|x| whisper_rs::get_lang_id(x)).and_then(whisper_rs::get_lang_str).map(|l| Some(l.to_string())).ok_or_else(|| format!("\"{}\" is no language that can be recognised. Give it like en or de, or leave it out.", t.chars().take(30).collect::<String>()))
}
#[cfg(not(feature = "voice"))]
pub fn language(_: &str) -> Result<Option<String>, String> {
    Ok(None)
}

/// writes down what is said from `s.upto` on. `each` is told after every half minute how far it is
#[cfg(feature = "voice")]
pub fn write_down(cfg: &Config, p: &Path, lang: Option<&str>, gpu: bool, mut s: Said, stop: &dyn Fn() -> bool, each: &mut dyn FnMut(&Said)) -> Result<Said, String> {
    use crate::media;
    use crate::voice::{fx, stt};
    const SR: usize = stt::SR as usize;
    let m = crate::voice::models_dir(&cfg.llm_root);
    if !m.join(stt::WHISPER_FILE).is_file() {
        return Err("Speech recognition is not on this PC yet, so what is said in it is not known. The Voice window can download it".into());
    }
    let Some(k) = media::sound_kind(p)? else {
        return Ok(Said { whole: true, ..s });
    };
    s.secs = k.secs;
    let sr = k.sr as usize;
    // (one recording at a time: each loads the whole recognizer)
    static ONE: Mutex<()> = Mutex::new(());
    let _one = loop {
        match ONE.try_lock() {
            Ok(g) => break g,
            Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(_) if stop() => return Ok(s),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    };
    each(&s);
    // nothing but silence is not worth waking the model for (and it hears words in silence)
    let loud = |s: &[f32]| s.chunks(1600).any(|c| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32 > 1e-5);
    let mut vad = if m.join(stt::VAD_FILE).is_file() { stt::Vad::load(&m).ok() } else { None };
    // (loaded when somebody is heard for the first time: most films have a sound, not all of them words)
    let mut ear: Option<stt::Stt> = None;
    let mut one = |s: &mut Said, x: &[f32]| -> Result<(), String> {
        let long = x.len() as f64 / sr as f64;
        let x = fx::resample(x, sr as u32, stt::SR);
        let talk = match vad.as_mut().filter(|_| loud(&x)).map(|v| v.segments(&x, 500)) {
            Some(Ok(l)) => l.first().zip(l.last()).map(|(a, b)| (a.start_s, b.end_s)),
            Some(Err(_)) => Some((0.0, long as f32)),
            None => loud(&x).then_some((0.0, long as f32)),
        };
        if let Some((a, b)) = talk {
            // (from the first word to the last: silence around them moves the times)
            let from = ((a - 0.3).max(0.0) * SR as f32) as usize;
            let to = (((b + 0.4) * SR as f32) as usize).min(x.len());
            if ear.is_none() {
                ear = Some(stt::Stt::load(&m, gpu, if cfg!(test) { 4 } else { 8 })?);
            }
            let known = lang.or(Some(s.lang.as_str()).filter(|l| !l.is_empty())).map(String::from);
            if let Some(e) = ear.as_mut().filter(|_| from < to) {
                let (l, heard) = e.timed(&x[from..to], known.as_deref())?;
                if s.lang.is_empty() && !l.is_empty() {
                    s.lang = heard;
                }
                let t = s.upto + from as f64 / SR as f64;
                s.words.extend(l.into_iter().map(|(a, b, w)| Word { a: t + a as f64, b: t + b as f64, t: w }));
            }
        }
        s.upto += long;
        Ok(())
    };
    let mut x: Vec<f32> = vec![];
    let mut bad = None;
    let mut done = true;
    let from = s.upto;
    media::sound_in(p, from, &mut |b| {
        x.extend(b.chunks(k.ch).map(|f| f.iter().sum::<f32>() / f.len() as f32));
        while x.len() > 30 * sr && done && bad.is_none() {
            // about half a minute at a time, cut where it is quietest
            let step = sr / 10;
            let l = |k: usize| x[k..(k + 2 * step).min(x.len())].iter().map(|v| v * v).sum::<f32>();
            let e = (24 * sr..30 * sr - step).step_by(step).min_by(|a, b| l(*a).total_cmp(&l(*b))).map(|q| q + step).unwrap_or(30 * sr);
            bad = one(&mut s, &x[..e]).err();
            x.drain(..e);
            each(&s);
            done = !stop();
        }
        done && bad.is_none()
    })?;
    if let Some(e) = bad {
        return Err(e);
    }
    if done {
        if !x.is_empty() {
            one(&mut s, &x)?;
        }
        s.whole = true;
        s.secs = s.upto;
        each(&s);
    }
    Ok(s)
}
#[cfg(not(feature = "voice"))]
pub fn write_down(_: &Config, _: &Path, _: Option<&str>, _: bool, _: Said, _: &dyn Fn() -> bool, _: &mut dyn FnMut(&Said)) -> Result<Said, String> {
    Err("This Vabrik was built without speech recognition".into())
}

// ------------------------------------------------------------------------------------------------ the work behind an answer

type Open = Arc<dyn Fn() -> bool + Send + Sync>;
/// how it stands, and at the end how it went
type Now = Arc<Mutex<(Said, Option<Result<(), String>>)>>;
struct Job {
    key: String,
    now: Now,
    stop: Arc<AtomicBool>,
    /// the chats that asked for it
    opens: Arc<Mutex<Vec<Open>>>,
}
static JOB: Mutex<Option<Job>> = Mutex::new(None);
/// how long an answer waits for the work
const WAIT: Duration = Duration::from_secs(if cfg!(test) { 100 } else { 45 });

/// what is said in a recording, as far as it is known by now (whole says whether that is all)
pub fn of(h: &Here, p: &Path, lang: Option<&str>) -> Result<Said, String> {
    // (kept in another language than the one asked for: once more)
    let fits = |s: &Said| lang.is_none_or(|l| s.lang == l || s.lang.is_empty());
    let place = kept(h.cfg, p, "said");
    let old: Option<Said> = again(place.as_deref()).filter(fits);
    if let Some(s) = old.as_ref().filter(|s| s.whole) {
        return Ok(s.clone());
    }
    let key = format!("{} {}", mark(p).ok_or("it cannot be read")?, lang.unwrap_or(""));
    let (now, stop) = {
        let mut j = JOB.lock().unwrap_or_else(|e| e.into_inner());
        let over = |j: &Job| j.now.lock().unwrap_or_else(|e| e.into_inner()).1.is_some();
        match j.as_ref() {
            // (one that ended before its end, since its chat was gone, is started again)
            Some(o) if o.key == key && (!over(o) || o.now.lock().unwrap_or_else(|e| e.into_inner()).0.whole) => {
                o.opens.lock().unwrap_or_else(|e| e.into_inner()).push(h.open.clone());
                (o.now.clone(), o.stop.clone())
            }
            Some(o) if !over(o) => return Err("another recording is being written down on this PC just now. Ask again in a few minutes".into()),
            _ => {
                let now: Now = Arc::new(Mutex::new((old.clone().unwrap_or_default(), None)));
                let (stop, opens) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(vec![h.open.clone()])));
                let n = Job { key, now: now.clone(), stop: stop.clone(), opens: opens.clone() };
                let (cfg, p, lang, gpu) = (h.cfg.clone(), p.to_path_buf(), lang.map(String::from), h.card);
                let (now2, stop2) = (now.clone(), stop.clone());
                // (it goes on after the answer, and its programs open the file by its place)
                let held = super::opened::held(&p);
                std::thread::Builder::new().name("said".into()).spawn(move || {
                    let _held = held;
                    let off = || stop2.load(Ordering::SeqCst) || !opens.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|o| o());
                    let mut saved = Instant::now();
                    let set = |s: &Said, end| *now2.lock().unwrap_or_else(|e| e.into_inner()) = (s.clone(), end);
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        write_down(&cfg, &p, lang.as_deref(), gpu, old.unwrap_or_default(), &off, &mut |s| {
                            if saved.elapsed().as_secs() > 60 {
                                keep(place.as_deref(), s);
                                saved = Instant::now();
                            }
                            set(s, None);
                        })
                    })).unwrap_or_else(|_| Err("the speech recognition broke off".into()));
                    match r {
                        Ok(s) => {
                            if s.upto > 0.0 || s.whole {
                                keep(place.as_deref(), &s);
                            }
                            set(&s, Some(Ok(())));
                        }
                        Err(e) => now2.lock().unwrap_or_else(|e| e.into_inner()).1 = Some(Err(e)),
                    }
                }).map_err(|e| e.to_string())?;
                *j = Some(n);
                (now, stop)
            }
        }
    };
    let t0 = Instant::now();
    loop {
        let n = now.lock().unwrap_or_else(|e| e.into_inner()).clone();
        match n.1 {
            Some(Err(e)) => return Err(e),
            Some(Ok(())) => return Ok(n.0),
            None if (h.stop)() => {
                stop.store(true, Ordering::SeqCst);
                return Err("it was stopped".into());
            }
            None if t0.elapsed() > WAIT => return Ok(n.0),
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub fn words(l: &[(f64, f64, &str)]) -> Vec<Word> {
        l.iter().map(|w| Word { a: w.0, b: w.1, t: w.2.into() }).collect()
    }
    #[test]
    fn a_line_for_each_part_with_its_time() {
        let long = " word".repeat(40) + ".";
        let s = Said { words: words(&[(1.0, 1.2, " Hello"), (1.3, 1.5, " there."), (65.0, 65.5, " Next"), (65.5, 66.0, " o\nne."), (70.0, 80.0, &long), (80.2, 81.0, " After")]), ..Said::default() };
        assert_eq!(told(&s), format!("[0:01] Hello there.\n[1:05] Next o ne.\n[1:10] {}\n[1:20] After\n", long.trim()));
        assert_eq!(told(&Said::default()), "");
    }
}
