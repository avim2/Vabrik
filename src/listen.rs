// The tool `listen`: any model may measure a sound, or the sound of a video, as often as it wants.
//   a file alone                  an overview: loudness, silence, events, frequencies, tones, pitch, beat, sounds by name
//   from/to, low/high             a closer look at a stretch of time and of frequencies
//   file2, or from2/to2           two sounds, or two stretches of one, side by side
// The tool known_sounds beside it is the memory for sounds (learned.rs), which models keep for themselves
// A model that sees also gets a picture (a spectrogram), any other the numbers alone.
//
// Everything is measured on this PC: spectrum.rs does the arithmetic, voice\sounds.rs names sounds when its small model is
// here. It reads one file and changes nothing but that memory, in fields of its own: the picture exists in the answer only and is
// written nowhere. That is why no card is shown. Which files (SECURITY.md, rule 13): those attached to this very chat, and those in the folder the chat or role
// works in, by the same checks reading has; a company's model gets nothing that must stay on this PC.
use crate::core::{LiveKind, Shared};
use crate::media;
use crate::toolbox::Part;
use crate::spectrum::{self as sp, db, hz, median, share, time, Heard, Look};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// the two tools as models are told about them (toolbox), offered where there is a sound: the measuring, and the memory. They were one
/// with 17 parts; a small model fills in a short list far better
pub const TOOL: crate::toolbox::Tool = crate::toolbox::Tool {
    name: "listen",
    label: "Listen to a sound",
    about: "Measure a sound or video file: loudness, silence, sudden events, frequencies, hum, pitch, beat, names of sounds, and a spectrogram if you see pictures. Only file gives an overview. from, to, low and high look closer at a part, as often as you need. file2, or from2 and to2, compare two sounds. It says when something is like a sound that known_sounds holds.",
    parts: &[
        Part { name: "file", kind: "string", about: "Name of an attached file, or its path in your folder", must: true, only: &[] },
        Part { name: "from", kind: "string", about: "Where to begin, in seconds or like 1:05.2", must: false, only: &[] },
        Part { name: "to", kind: "string", about: "Where to end", must: false, only: &[] },
        Part { name: "low", kind: "number", about: "Only frequencies above this, in Hz", must: false, only: &[] },
        Part { name: "high", kind: "number", about: "Only frequencies below this, in Hz", must: false, only: &[] },
        Part { name: "file2", kind: "string", about: "A second file to compare with", must: false, only: &[] },
        Part { name: "from2", kind: "string", about: "Where the second stretch begins, in file2 or in file", must: false, only: &[] },
        Part { name: "to2", kind: "string", about: "Where the second stretch ends", must: false, only: &[] },
    ],
    writes: "",
    fits: a_sound_is_there,
    run: |ask, h| {
        let mut p = ask.clone();
        p["action"] = Value::Null;
        (h.sound)(&p)
    },
};
/// what can be done with the memory for sounds
const ACTIONS: [&str; 5] = ["search", "learn", "correct", "doubt", "merge"];
pub const MEMORY: crate::toolbox::Tool = crate::toolbox::Tool {
    name: "known_sounds",
    label: "Remember sounds",
    about: "The memory for sounds, kept over all chats. search it before you work out what a sound is. When you have worked it out and something backs it up, learn it: file, part, name, pattern, evidence, why. correct, doubt or merge entries that are wrong: id, evidence, why. Not for people's voices.",
    parts: &[
        Part { name: "action", kind: "string", about: "What to do", must: true, only: &ACTIONS },
        Part { name: "name", kind: "string", about: "What the sound is, in a few words. For search: words to look for (none: the latest)", must: false, only: &[] },
        Part { name: "id", kind: "string", about: "The entry, like s12. For merge two, the one to keep first: s12 s14. For learn: new, if it only sounds alike", must: false, only: &[] },
        Part { name: "file", kind: "string", about: "For learn: the recording", must: false, only: &[] },
        Part { name: "part", kind: "string", about: "For learn: where in it the sound is, like 0:05-0:08", must: false, only: &[] },
        Part { name: "pattern", kind: "string", about: "What it looks like when measured: frequencies, rhythm, length", must: false, only: &[] },
        Part { name: "evidence", kind: "string", about: "What tells you; measured: only the numbers and the picture", must: false, only: &["transcript", "user", "file", "code", "manual", "measured"] },
        Part { name: "why", kind: "string", about: "The reason, in one sentence", must: false, only: &[] },
    ],
    writes: "Writes down what a sound is",
    fits: a_sound_is_there,
    run: |ask, h| {
        let mut p = ask.clone();
        p["action"] = json!(crate::toolbox::given(ask, "action").to_lowercase());
        if !ACTIONS.contains(&str_of(&p, "action")) {
            return Err(format!("action must be one of: {}.", ACTIONS.join(", ")));
        }
        if p["action"] == "learn" {
            let (from, to) = stretch(ask)?;
            (p["from"], p["to"]) = (json!(from), json!(to));
        }
        (h.sound)(&p)
    },
};
fn a_sound_is_there(h: &crate::toolbox::Here) -> bool {
    h.seen.iter().any(|f| crate::toolbox::said::RECORDINGS.contains(&crate::toolbox::ending(&f.path).as_str()))
}
/// the part of a recording that is to be learned: 0:05-0:08, or nothing for all of it
fn stretch(ask: &Value) -> Result<(Option<String>, Option<String>), String> {
    let t = crate::toolbox::given(ask, "part").replace(['\u{2013}', '\u{2014}'], "-").replace(" to ", "-");
    if t.is_empty() {
        // (a stretch that was given the way listen takes it must not turn into the whole recording)
        return if ["from", "to"].iter().all(|k| crate::toolbox::given(ask, k).is_empty()) { Ok((None, None)) } else { Err("Give the stretch as part, like 0:05-0:08.".into()) };
    }
    match t.split_once('-').map(|(a, b)| (a.trim(), b.trim())) {
        Some((a, b)) if time_of(a).zip(time_of(b)).is_some_and(|(a, b)| a < b) => Ok((Some(a.into()), Some(b.into()))),
        _ => Err(format!("part is not understood: \"{}\". Write where the sound begins and ends, like 0:05-0:08.", cap(&t, 40))),
    }
}

/// what a model may ask for
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub file: String,
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub low: Option<f64>,
    pub high: Option<f64>,
    pub file2: Option<String>,
    pub from2: Option<f64>,
    pub to2: Option<f64>,
}
/// a time as people and models write it: 65.2, "65.2", "1:05.2", "1:02:03", "65 s"
fn time_of(s: &str) -> Option<f64> {
    let t = s.trim().trim_end_matches(|c: char| c == 's' || c.is_whitespace());
    let mut v = 0.0;
    for (i, p) in t.split(':').enumerate() {
        let x: f64 = p.trim().parse().ok().filter(|x: &f64| x.is_finite() && *x >= 0.0)?;
        if i > 2 {
            return None;
        }
        v = v * 60.0 + x;
    }
    Some(v)
}
/// a frequency: 440, "440 Hz", "2.5 kHz"
fn hz_of(s: &str) -> Option<f64> {
    let t = s.trim().to_lowercase();
    let t = t.strip_suffix("hz").unwrap_or(&t).trim_end();
    let (t, k) = t.strip_suffix('k').map(|t| (t.trim_end(), 1000.0)).unwrap_or((t, 1.0));
    t.parse::<f64>().ok().filter(|x| x.is_finite() && *x >= 0.0).map(|x| x * k)
}
impl Ask {
    pub fn of(v: &Value) -> Result<Ask, String> {
        let text = |k: &str| match &v[k] {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => js_num(n),
            _ => String::new(),
        };
        let num = |k: &str, f: &dyn Fn(&str) -> Option<f64>, how: &str| match text(k) {
            t if t.is_empty() => Ok(None),
            t => f(&t).map(Some).ok_or(format!("{} is not understood: \"{}\". Write it {}.", k, cap(&t, 40), how)),
        };
        let at = |k: &str| num(k, &time_of, "in seconds or like 1:05.2");
        let of = |k: &str| num(k, &hz_of, "in Hz");
        let a = Ask { file: text("file"), from: at("from")?, to: at("to")?, low: of("low")?, high: of("high")?, file2: Some(text("file2")).filter(|s| !s.is_empty()), from2: at("from2")?, to2: at("to2")? };
        if a.file.is_empty() {
            return Err("Which file? Give its name or its place as file.".into());
        }
        Ok(a)
    }
    fn two(&self) -> bool {
        self.file2.is_some() || self.from2.is_some() || self.to2.is_some()
    }
}
fn cap(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// a sound by name: from, to, what, how sure (0..1)
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub from: f64,
    pub to: f64,
    pub what: String,
    pub sure: f64,
}
/// what is known about the names of the sounds in a file, with a word on how it was looked at; or why there are none
pub type Names = Result<(Vec<Named>, String), String>;
/// what stands below the numbers: the names of the sounds, and what of it was learned before (empty: nothing)
pub struct Known {
    pub names: Names,
    pub before: String,
}
/// asked for it in a stretch of a file that was just measured (None: to its end)
pub type Namer<'a> = &'a dyn Fn(&Path, f64, Option<f64>, &Heard) -> Known;

pub struct Answer {
    pub text: String,
    /// a picture (PNG); empty when none was wanted
    pub png: Vec<u8>,
}

/// one or two files, measured. `sees`: with a picture
pub fn answer(ask: &Ask, name: &str, p: &Path, second: Option<(&str, &Path)>, sees: bool, names: Namer, stop: &dyn Fn() -> bool) -> Result<Answer, String> {
    let band = match (ask.low, ask.high) {
        (None, None) => None,
        (a, b) => Some((a.unwrap_or(0.0), b.unwrap_or(f64::MAX))),
    };
    let hear = |name: &str, p: &Path, from: Option<f64>, to: Option<f64>, rows: usize| -> Result<Heard, String> {
        let from = from.unwrap_or(0.0);
        let kind = media::sound_kind(p).map_err(|e| format!("There is no sound in {} that this PC can read ({}).", name, e))?.ok_or_else(|| format!("There is no sound in {}.", name))?;
        if to.is_some_and(|t| t <= from) {
            return Err("to must be later than from.".into());
        }
        let band = match band {
            Some((a, b)) => {
                let b = b.min(kind.sr as f64 / 2.0);
                if b - a < 10.0 {
                    return Err(format!("high must be at least 10 Hz above low, and there is nothing above {} in {}.", hz(kind.sr as f64 / 2.0), name));
                }
                Some((a, b))
            }
            None => None,
        };
        let (wide, high) = if sees { sp::PIC } else { (0, 0) };
        let h = sp::hear(p, &Look { from, to, band, wide, high, rows }, stop)?.ok_or_else(|| format!("There is no sound in {}.", name))?;
        // (how long it is was counted then: the length that a file names can be wrong)
        if h.secs <= 0.0 && from >= h.what.secs {
            return Err(format!("{} ends at {}, before from.", name, time(h.what.secs, 0.1)));
        }
        if h.secs <= 0.0 { Err(format!("There is no sound in this part of {}.", name)) } else { Ok(h) }
    };
    let title = |mark: &str, name: &str, h: &Heard| {
        let step = if h.secs < 20.0 { 0.01 } else { 1.0 };
        let shown: String = name.chars().map(|c| if c.is_ascii() { c } else { '-' }).take(36).collect();
        format!("{}{}  {} - {}", mark, shown, time(h.from, step), time(h.from + h.secs, step))
    };
    if ask.two() {
        let a = hear(name, p, ask.from, ask.to, 1)?;
        let (n2, p2) = second.unwrap_or((name, p));
        let same_place = second.is_none();
        let b = hear(n2, p2, ask.from2.or(if same_place { None } else { ask.from }), ask.to2.or(if same_place || ask.from2.is_some() { None } else { ask.to }), 1)?;
        let mut text = compare((name, &a), (n2, &b));
        for (mark, p, h, from) in [("A", p, &a, a.from), ("B", p2, &b, b.from)] {
            let k = names(p, from, Some(from + h.secs), h);
            named(&mut text, &format!("Sounds by name in {}", mark), &k.names, 12);
            text.push_str(&k.before.replacen("Learned before", &format!("In {}, learned before", mark), 1));
        }
        let png = if sees { sp::draw(&[(&a, title("A: ", name, &a)), (&b, title("B: ", n2, &b))])? } else { vec![] };
        return Ok(Answer { text, png });
    }
    let whole = ask.from.is_none() && ask.to.is_none() && band.is_none();
    let h = hear(name, p, ask.from, ask.to, if whole { 16 } else { 24 })?;
    let mut text = told(name, &h, whole);
    if band.is_none() {
        let k = names(p, h.from, if whole { None } else { Some(h.from + h.secs) }, &h);
        named(&mut text, "Sounds by name", &k.names, if whole { 40 } else { 60 });
        text.push_str(&k.before);
    }
    if whole {
        text.push_str("To look closer: call listen again with from and to (seconds or 1:05.2), and low and high (Hz). To compare: file2, or from2 and to2. When you work out what a sound is and something backs it up, write it down with known_sounds.\n");
    }
    let png = if sees { sp::draw(&[(&h, title("", name, &h))])? } else { vec![] };
    if sees {
        text.push_str(&format!("The picture: above the loudness in dB, below it which frequencies there are when (brighter is louder), {}.\n", if sp::span(h.band, h.what.sr).1 / sp::span(h.band, h.what.sr).0.max(1.0) >= 8.0 { "on a scale where each octave is equally high" } else { "on an even scale" }));
    }
    Ok(Answer { text, png })
}

/// how sure, in words
pub fn sure(x: f64) -> &'static str {
    if x >= 0.6 { "sure" } else { "fairly sure" }
}
/// "0:42-0:44 glass, breaking (fairly sure)"
pub fn name_line(n: &Named) -> String {
    let step = if n.to - n.from < 10.0 { 0.1 } else { 1.0 };
    format!("{}-{} {} ({})", time(n.from, step), time(n.to, step), n.what, sure(n.sure))
}
fn named(out: &mut String, head: &str, l: &Names, most: usize) {
    match l {
        Err(why) => out.push_str(&format!("{}: {}\n", head, why)),
        Ok((l, note)) if l.is_empty() => out.push_str(&format!("{}: not sure; nothing is clear enough to name.{}{}\n", head, if note.is_empty() { "" } else { " " }, note)),
        Ok((l, note)) => {
            out.push_str(&format!("{} (named by a small model on this PC, which can be wrong):\n", head));
            l.iter().take(most).for_each(|n| out.push_str(&format!("  {}\n", name_line(n))));
            if l.len() > most {
                out.push_str(&format!("  and {} more; ask for a shorter stretch to see them.\n", l.len() - most));
            }
            if !note.is_empty() {
                out.push_str(&format!("  {}\n", note));
            }
        }
    }
}

fn plural(n: usize, one: &str) -> String {
    format!("{} {}{}", group(n as u64), one, if n == 1 { "" } else { "s" })
}
/// "0:01.2-0:03.4"
fn between(a: f64, b: f64) -> String {
    let step = if b - a < 10.0 { 0.01 } else if b - a < 100.0 { 0.1 } else { 1.0 };
    format!("{}-{}", time(a, step), time(b, step))
}
fn tone(f: f64, d: f64) -> String {
    format!("{}{} at {:.0} dB", hz(f), sp::note(f).map(|n| format!(" ({})", n)).unwrap_or_default(), d)
}
fn pitch_line(h: &Heard) -> String {
    let p = h.pitches();
    let secs = p.len() as f64 * h.tune_every;
    let part = secs / h.secs.max(1e-9);
    if p.len() < 4 || (part < 0.02 && secs < 1.0) {
        return "Pitch: none that is clear.".into();
    }
    let mut f: Vec<f64> = p.iter().map(|x| x.1).collect();
    let (lo, mid, hi) = (share(&mut f, 0.1), median(&mut f), share(&mut f, 0.9));
    let note = |f: f64| sp::note(f).map(|n| format!(" ({})", n)).unwrap_or_default();
    let how = format!("Pitch: clear in {:.0}% of the time", (part * 100.0).clamp(1.0, 100.0));
    if hi / lo < 1.03 {
        return format!("{}, steady at {}{}.", how, hz(mid), note(mid));
    }
    // does it only go one way?
    let (a, b) = (p[0].1, p[p.len() - 1].1);
    let up = p.windows(2).filter(|w| w[1].1 > w[0].1 * 1.0005).count() as f64 / (p.len() - 1) as f64;
    let down = p.windows(2).filter(|w| w[1].1 < w[0].1 * 0.9995).count() as f64 / (p.len() - 1) as f64;
    let way = if up > 0.9 && b > a * 1.1 { format!(", rising from {} to {}", hz(a), hz(b)) } else if down > 0.9 && a > b * 1.1 { format!(", falling from {} to {}", hz(a), hz(b)) } else { String::new() };
    format!("{}, mostly between {} and {}, middle {}{}.", how, hz(lo), hz(hi), hz(mid), way)
}
fn beat_line(h: &Heard) -> String {
    if h.secs < 4.0 {
        return "Beat: not looked for (under 4 seconds).".into();
    }
    let l = h.beats();
    let one = |b: &sp::Beat| format!("about {:.0} beats a minute, {}", b.bpm, if b.clear >= 0.6 { "very regular" } else { "fairly regular" });
    let covered: f64 = l.iter().map(|b| b.to - b.from).sum();
    match l.as_slice() {
        [] => "Beat: none that is clear.".into(),
        [b] if covered > h.secs * 0.9 => format!("Beat: {} (it could also be counted as {:.0} or {:.0}).", one(b), b.bpm / 2.0, b.bpm * 2.0),
        l => {
            let s: Vec<String> = l.iter().take(12).map(|b| format!("{} {}", between(b.from, b.to), one(b))).collect();
            format!("Beat: not the same all the way. {}{}. Elsewhere none that is clear.", s.join("; "), if l.len() > 12 { format!("; and {} more stretches", l.len() - 12) } else { String::new() })
        }
    }
}
fn event_line(e: &sp::Event) -> String {
    let how = if e.pure > 0.5 { format!("a tone at {}", hz(e.hz)) } else { format!("no single tone, middle {}", hz(e.hz)) };
    let long = e.secs.map(|s| if s < 0.0995 { format!("fades in {:.0} ms", s * 1000.0) } else { format!("fades in {:.1} s", s) }).unwrap_or("goes on".into());
    format!("{} {:.0} dB, {:+.0} dB at once, {}, {}", time(e.at, 0.01), e.db, e.rise, long, how)
}
/// the mains: 50 or 60 Hz and what stands at its multiples
fn mains(l: &[(f64, f64, f64, f64, f64)]) -> Option<(f64, Vec<f64>)> {
    [50.0, 60.0]
        .into_iter()
        .map(|m| {
            let hits: Vec<f64> = l.iter().filter(|t| t.2 > 0.5 && t.0 < m * 8.5).map(|t| t.0).filter(|f| { let k = (f / m).round(); k >= 1.0 && (f / m - k).abs() * m < 0.6 }).collect();
            (m, hits)
        })
        // (one tone alone at 100 Hz is no hum yet; the mains itself is)
        .filter(|(m, h)| h.iter().any(|f| (f - m).abs() < 0.6) || h.len() >= 3)
        .max_by_key(|x| x.1.len())
}

/// one sound in words
fn told(name: &str, h: &Heard, whole: bool) -> String {
    let mut o = String::new();
    let k = &h.what;
    let ch = match k.ch {
        1 => "one channel".to_string(),
        n => format!("{} channels", n),
    };
    o.push_str(&format!("{}: {} long, {}, {} samples a second{}.\n", name, time(k.secs.max(h.from + h.secs), 0.01), ch, group(k.sr as u64), if k.packed.is_empty() { String::new() } else { format!(", {}", k.packed) }));
    if !whole {
        o.push_str(&format!("This is about {}{}.\n", between(h.from, h.from + h.secs), h.band.map(|(a, b)| format!(", only the frequencies from {} to {}", hz(a), hz(b))).unwrap_or_default()));
    }
    let peak = h.peak.iter().copied().fold(0.0, f32::max) as f64;
    let (at, loud) = h.loudest();
    if peak < 1e-5 {
        o.push_str("It is silent from beginning to end.\n");
        return o;
    }
    o.push_str(&format!("Loudness (0 dB is the most a file can hold): {:.1} dB on average, loudest at {} with {:.1} dB, highest point {:.1} dB.\n", h.mean_level(), time(at, 0.1), loud, db(peak * peak)));
    if k.ch > 1 {
        let l: Vec<String> = h.power.iter().map(|p| if *p < 1e-10 { "silent".into() } else { format!("{:.1} dB", db(*p)) }).collect();
        let like = match h.alike {
            Some(a) if a > 0.999 => " Both are the same.",
            Some(a) if a < -0.9 => " One is the other turned upside down: played on one loudspeaker they cancel out.",
            _ => "",
        };
        o.push_str(&format!("Each channel: {}.{}\n", l.join(", "), if k.ch == 2 { like } else { "" }));
    }
    if h.clips > 0 {
        let l: Vec<String> = h.clip_at.iter().take(8).map(|t| time(*t, 0.1)).collect();
        o.push_str(&format!("Clipping: the sound hits the ceiling {} (too loud when it was recorded), at {}{}.\n", if h.clips == 1 { "once".into() } else { format!("{} times", group(h.clips as u64)) }, l.join(", "), if h.clip_at.len() > 8 { " and more places" } else { "" }));
    } else {
        o.push_str("Clipping: none.\n");
    }
    let long = if h.secs > 60.0 { 0.5 } else { 0.2 };
    let q = h.quiet(long);
    let under = h.quiet_under();
    if q.is_empty() {
        o.push_str(&format!("Quiet stretches: none of {} s or more.\n", long));
    } else {
        let all: f64 = q.iter().map(|x| x.1 - x.0).sum();
        // (many of them: the longest, in their order)
        let mut l = q.clone();
        l.sort_by(|a, b| (b.1 - b.0).total_cmp(&(a.1 - a.0)));
        l.truncate(12);
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        o.push_str(&format!("Quiet stretches (under {:.0} dB): {}, together {:.0}% of the time: {}{}.\n", under, q.len(), all / h.secs * 100.0, l.iter().map(|x| between(x.0, x.1)).collect::<Vec<_>>().join(", "), if q.len() > 12 { " (the longest)" } else { "" }));
    }
    let spread = h.spread().map(|(a, b)| format!(" Nearly all of the sound lies between {} and {}.", hz(a), hz(b))).unwrap_or_default();
    let whole_line: Vec<f32> = h.whole.iter().map(|x| *x as f32).collect();
    let main = Heard::stand_out(&whole_line, h.whole_hz, h.windows, h.pad.0, if whole { 8 } else { 16 }, h.band);
    if main.is_empty() {
        o.push_str(&format!("Main frequencies: none stands out.{}\n", spread));
    } else {
        o.push_str(&format!("Main frequencies: {}.{}\n", main.iter().map(|(f, d)| tone(*f, *d)).collect::<Vec<_>>().join(", "), spread));
    }
    let st = h.steady();
    if h.secs >= 0.5 {
        let l: Vec<String> = st.iter().take(if whole { 8 } else { 12 }).map(|t| format!("{}{}", tone(t.0, t.1), if t.2 > 0.95 { " all the time".into() } else { format!(", {:.0}% of the time ({})", t.2 * 100.0, between(t.3, t.4)) })).collect();
        o.push_str(&if l.is_empty() { "Steady tones: none.\n".to_string() } else { format!("Steady tones: {}.\n", l.join("; ")) });
        if let Some((m, l)) = mains(&st) {
            o.push_str(&format!("The tone{} at {} {} the hum of {:.0} Hz mains power.\n", if l.len() == 1 { "" } else { "s" }, l.iter().map(|f| hz(*f)).collect::<Vec<_>>().join(", "), if l.len() == 1 { "fits" } else { "fit" }, m));
        }
    }
    o.push_str(&format!("{}\n{}\n", pitch_line(h), beat_line(h)));
    let ev = h.events();
    let most = if whole { 24 } else { 60 };
    if ev.is_empty() {
        o.push_str("Sudden events: none.\n");
    } else {
        let mut l: Vec<&sp::Event> = ev.iter().collect();
        if l.len() > most {
            l.sort_by(|a, b| (b.rise + b.db).total_cmp(&(a.rise + a.db)));
            l.truncate(most);
            l.sort_by(|a, b| a.at.total_cmp(&b.at));
        }
        o.push_str(&format!("Sudden events: {}{}\n", ev.len(), if ev.len() > most { format!("; the {} strongest:", most) } else { ":".into() }));
        l.iter().for_each(|e| o.push_str(&format!("  {}\n", event_line(e))));
    }
    over_time(&mut o, h, &ev);
    if !whole {
        let win = (h.pad.0 as f64) * h.whole_hz;
        o.push_str(&format!("(Two tones closer together than about {:.1} Hz look like one here{}.)\n", win * 2.0, if h.secs < 1.0 { "; a longer stretch tells them apart better" } else { "" }));
    }
    o
}
fn over_time(o: &mut String, h: &Heard, ev: &[sp::Event]) {
    let secs = h.parts.wide / h.what.sr as f64;
    let n = h.parts.n.len().min((h.secs / secs - 0.02).ceil().max(1.0) as usize);
    if n < 2 {
        return;
    }
    let pitch = h.pitches();
    let under = h.quiet_under();
    o.push_str("Over time (loudness; strongest frequencies; pitch; events):\n");
    for i in 0..n {
        let (a, b) = (h.from + i as f64 * secs, (h.from + (i + 1) as f64 * secs).min(h.from + h.secs));
        let d = h.level(a, b);
        o.push_str(&format!("  {} {:.0} dB", between_even(a, if i + 1 == n && h.from + h.secs - b < 0.01 { f64::MAX } else { b }, secs), d));
        if d >= under {
            let l = h.parts.mean(i).map(|p| Heard::stand_out(&p, h.part_hz, h.parts.n[i] as usize, h.pad.1, 3, h.band)).unwrap_or_default();
            o.push_str(&if l.is_empty() { "; none stands out".into() } else { format!("; {}", l.iter().map(|x| hz(x.0)).collect::<Vec<_>>().join(", ")) });
            let mut p: Vec<f64> = pitch.iter().filter(|x| x.0 >= a && x.0 < b).map(|x| x.1).collect();
            if p.len() as f64 * h.tune_every > (b - a) * 0.2 && p.len() >= 3 {
                let (lo, hi) = (share(&mut p, 0.1), share(&mut p, 0.9));
                o.push_str(&if hi / lo < 1.03 { format!("; pitch {}", hz(median(&mut p))) } else { format!("; pitch {} to {}", hz(lo), hz(hi)) });
            }
        }
        let e = ev.iter().filter(|e| e.at >= a && e.at < b).count();
        if e > 0 {
            o.push_str(&format!("; {}", plural(e, "event")));
        }
        o.push('\n');
    }
}
/// (all rows with the same number of places)
fn between_even(a: f64, b: f64, step: f64) -> String {
    let step = if step >= 0.999 && (step - step.round()).abs() < 1e-6 { 1.0 } else { step.min(0.5) / 1.001 };
    format!("{}-{}", time(a, step), if b == f64::MAX { "end".into() } else { time(b, step) })
}

/// two sounds side by side in words
fn compare(a: (&str, &Heard), b: (&str, &Heard)) -> String {
    let mut o = String::new();
    for (m, (n, h)) in [("A", &a), ("B", &b)] {
        o.push_str(&format!("{} is {}, {}{}.\n", m, n, between(h.from, h.from + h.secs), h.band.map(|(a, b)| format!(", only the frequencies from {} to {}", hz(a), hz(b))).unwrap_or_default()));
    }
    let (x, y) = (a.1, b.1);
    let (la, lb) = (x.mean_level(), y.mean_level());
    if la < -100.0 || lb < -100.0 {
        o.push_str(match (la < -100.0, lb < -100.0) {
            (true, true) => "Both are silent.\n",
            (true, _) => "A is silent, B is not.\n",
            _ => "B is silent, A is not.\n",
        });
        return o;
    }
    let more = |d: f64| if d.abs() < 0.5 { "the same".to_string() } else { format!("B is {:.1} dB {}", d.abs(), if d > 0.0 { "louder" } else { "quieter" }) };
    o.push_str(&format!("Loudness: A {:.1} dB on average, B {:.1} dB: {}. Loudest moment: A {:.1} dB, B {:.1} dB.\n", la, lb, more(lb - la), x.loudest().1, y.loudest().1));
    // in octaves, up to where both reach
    let (lo, hi) = x.band.unwrap_or((22.0, f64::MAX));
    let hi = hi.min(x.what.sr as f64 / 2.0).min(y.what.sr as f64 / 2.0);
    let narrow = hi / lo.max(1.0) < 8.0;
    let edges: Vec<f64> = if narrow { (0..=6).map(|i| lo + (hi - lo) * i as f64 / 6.0).collect() } else {
        let mut v = vec![lo.max(22.0)];
        v.extend([44.0, 88.0, 177.0, 355.0, 710.0, 1420.0, 2840.0, 5680.0, 11360.0].into_iter().filter(|e| *e > v[0] * 1.2 && *e < hi / 1.2).collect::<Vec<_>>());
        v.push(hi);
        v
    };
    let (ba, bb) = (x.bands(&edges), y.bands(&edges));
    o.push_str("Frequencies (A, B, and the difference beyond the loudness as a whole):\n");
    let floor = ba.iter().chain(&bb).copied().fold(-200.0, f64::max) - 60.0;
    let mut differ: Vec<(f64, String)> = vec![];
    for (i, e) in edges.windows(2).enumerate() {
        let (p, q) = (ba[i], bb[i]);
        let name = format!("{} to {}", hz(e[0]), hz(e[1]));
        if p < floor && q < floor {
            o.push_str(&format!("  {}: hardly anything in either\n", name));
            continue;
        }
        let d = (q.max(floor) - lb) - (p.max(floor) - la);
        let v = |x: f64| if x < floor { "hardly anything".to_string() } else { format!("{:.0} dB", x) };
        o.push_str(&format!("  {}: {}, {}, {:+.0} dB\n", name, v(p), v(q), d));
        differ.push((d, name));
    }
    differ.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    let big: Vec<String> = differ.iter().filter(|d| d.0.abs() >= 6.0).take(3).map(|(d, n)| format!("{} is {} in B", n, if *d > 0.0 { "stronger" } else { "weaker" })).collect();
    let (sa, sb) = (x.steady(), y.steady());
    let near = |f: f64, l: &[(f64, f64, f64, f64, f64)]| l.iter().any(|t| (t.0 - f).abs() < (f * 0.01).max(2.0 * x.whole_hz.max(y.whole_hz)));
    let only = |l: &[(f64, f64, f64, f64, f64)], other: &[(f64, f64, f64, f64, f64)]| l.iter().filter(|t| !near(t.0, other)).take(8).map(|t| tone(t.0, t.1)).collect::<Vec<_>>();
    let (oa, ob) = (only(&sa, &sb), only(&sb, &sa));
    let both: Vec<String> = sa.iter().filter(|t| near(t.0, &sb)).take(8).map(|t| hz(t.0)).collect();
    let none = |l: &[String]| if l.is_empty() { "none".to_string() } else { l.join(", ") };
    o.push_str(&format!("Steady tones: only in A: {}; only in B: {}; in both: {}.\n", none(&oa), none(&ob), none(&both)));
    let (ea, eb) = (x.events(), y.events());
    let rate = |n: usize, s: f64| if s >= 20.0 { format!("{} ({:.0} a minute)", n, n as f64 * 60.0 / s) } else { n.to_string() };
    o.push_str(&format!("Sudden events: A {}, B {}.\n", rate(ea.len(), x.secs), rate(eb.len(), y.secs)));
    for (m, h, e) in [("A", x, &ea), ("B", y, &eb)] {
        if !e.is_empty() {
            o.push_str(&format!("  {}: {}{}\n", m, e.iter().take(16).map(|e| format!("{} ({:.0} dB)", time(e.at, 0.01), e.db)).collect::<Vec<_>>().join(", "), if e.len() > 16 { " and more" } else { "" }));
        }
        o.push_str(&format!("  {}: {} {}\n", m, pitch_line(h), beat_line(h)));
    }
    let clips = |h: &Heard| if h.clips == 0 { "none".to_string() } else { format!("{} times", h.clips) };
    if x.clips + y.clips > 0 {
        o.push_str(&format!("Clipping: A {}, B {}.\n", clips(x), clips(y)));
    }
    let tones = !oa.is_empty() || !ob.is_empty();
    o.push_str(&if big.is_empty() && !tones && (la - lb).abs() < 1.0 && ea.len() == eb.len() {
        "In short: by these numbers the two hardly differ.\n".to_string()
    } else {
        let mut l = vec![];
        if (lb - la).abs() >= 1.0 {
            l.push(more(lb - la));
        }
        l.extend(big);
        if tones {
            l.push("they do not have the same steady tones".into());
        }
        if ea.len() != eb.len() {
            l.push("they do not have the same number of sudden events".into());
        }
        format!("In short: {}.\n", l.join("; "))
    });
    o
}

// ------------------------------------------------------------------------------------------------ which files

/// a file a chat may have measured, and what it is attached as (None: it lies in the folder)
#[derive(Debug)]
pub struct Found {
    pub path: PathBuf,
    pub name: String,
    pub attached: Option<Value>,
    _held: Option<Arc<std::fs::File>>,
}
/// may this chat have the file measured? By the rule of all tools (toolbox/way.rs), with what is known of it when it is attached
pub fn allowed(cfg: &Config, ids: &[String], raw: &str, shut: &crate::toolbox::Shut) -> Result<Found, String> {
    let f = crate::toolbox::way::allowed(cfg, ids, raw, shut)?;
    let attached = crate::toolbox::way::attached(cfg, ids).into_iter().rev().find(|a| realpath(Path::new(str_of(a, "path"))).is_ok_and(|p| same_path(&p, &f.path)));
    let name = match &attached {
        Some(a) => str_of(a, "name").to_string(),
        None => f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    };
    Ok(Found { path: f.path, name, attached, _held: f.held })
}

/// may the model that asks be shown pictures? From its card, by the same rule as attachments. Antigravity (Gemini) hands on only
/// the text of a tool's answer
pub fn shown(card: Option<&Value>) -> bool {
    crate::attach::can(card, true).edge.is_some()
}

impl Shared {
    /// where this chat stands for the memory: a folder that stays on this PC, or a project that keeps to local models, keeps what is
    /// learned in it to itself
    fn sound_place(&self, lid: u64, away: bool) -> crate::learned::Place {
        let roots = &self.cfg.local_only_roots;
        let c = self.lock();
        let Some(l) = c.lives.get(&lid) else { return crate::learned::Place { shut: Some("The chat is closed.".into()), away, ..Default::default() } };
        let of = l.kind.project().and_then(|p| c.projects.recs.get(p));
        let own = |r: &Value| r["boundary"]["mode"] != json!("cloud-ok");
        let base = of.map(|r| str_of(r, "folder").to_string()).filter(|f| !f.is_empty()).unwrap_or_else(|| l.cwd.clone());
        // (a chat inside the folder of such a project is in that folder, too; of several, the closest one)
        let holds = |r: &Value| !str_of(r, "folder").is_empty() && { let f = Path::new(str_of(r, "folder")); same_path(Path::new(&base), f) || inside(Path::new(&base), f) };
        let around = of.filter(|r| own(r)).or_else(|| c.projects.recs.values().filter(|r| own(r) && holds(r)).max_by_key(|r| str_of(r, "folder").len()));
        let locked = crate::lookup::rules_for(&self.cfg, &l.kind, &l.cwd).lock.is_some() || crate::lookup::stays_here(roots, Path::new(&base));
        let folder = if locked { Some(PathBuf::from(&base)) } else { around.map(|r| PathBuf::from(str_of(r, "folder"))) };
        let shut = if away && folder.is_some() {
            Some("This folder stays on this PC.".into())
        } else if folder.is_none() {
            l.file.as_deref().and_then(|f| crate::lookup::came_up(roots, Path::new(f))).map(|r| format!("Nothing is written down from this chat: {} came up in it, and what is there stays there.", r.display()))
        } else {
            None
        };
        crate::learned::Place { folder, away, shut }
    }
    /// the memory for sounds, for the model of this chat (learned.rs)
    fn listen_memory(self: &Arc<Self>, lid: u64, p: &Value, act: &str, ids: &[String], shut: &crate::toolbox::Shut, model: String, stop: &dyn Fn() -> bool) -> Result<String, String> {
        use crate::learned as m;
        let place = self.sound_place(lid, shut.away);
        let (sid, chat, project, said) = {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("The chat is closed.")?;
            let sid = l.id.clone().unwrap_or_default();
            let project = l.kind.project().and_then(|p| c.projects.recs.get(p)).map(|r| str_of(r, "name").to_string()).unwrap_or_default();
            // (what a role is told comes from another model, not from the user)
            let file = l.file.clone().filter(|_| matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. }));
            (sid.clone(), str_of(&c.index["titles"], &sid).to_string(), project, file)
        };
        let who = m::Who { model, sid, chat, project, place, said: said.map(|f| users_words(Path::new(&f))).unwrap_or_default() };
        match act {
            "search" => m::search(&self.cfg, &who, p),
            "correct" => m::correct(&self.cfg, &who, p),
            "doubt" => m::doubt(&self.cfg, &who, p),
            "merge" => m::merge(&self.cfg, &who, p),
            _ => {
                let ask = Ask::of(p)?;
                let f = allowed(&self.cfg, ids, &ask.file, shut)?;
                let stays = f.attached.as_ref().is_some_and(|a| a["stays"] == json!(true)) || crate::attach::stays(&self.cfg, &f.path);
                let spoken = f.attached.as_ref().is_some_and(|a| a["chars"].as_u64().unwrap_or(0) > 0);
                m::learn(&self.cfg, &who, p, &m::Stretch { path: &f.path, name: &f.name, from: ask.from, to: ask.to, spoken, stays }, stop)
            }
        }
    }
    /// one call of the tool, from the toolbox (toolbox/way.rs: is it offered, may it leave, the answer)
    pub(crate) fn listen_run(self: &Arc<Self>, lid: u64, p: &Value, stop: &dyn Fn() -> bool) -> Result<crate::toolbox::Answer, String> {
        let (ids, cwd, card_id, far) = {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("The chat is closed.")?;
            let running = c.model.card_id.clone();
            (l.attached.clone(), l.cwd.clone(), l.card_id.clone().or(running), l.remote.is_some())
        };
        if far {
            return Err("This role works on another PC, and listen measures files on this one.".into());
        }
        let away = card_id.as_deref().is_some_and(|k| k.split(':').next().is_some_and(|v| crate::projects::is_cloud_provider(v) && k.contains(':')));
        let card = card_id.and_then(|id| match id.split_once(':').filter(|_| away) {
            Some((prov, model)) => self.card_for(&json!({"provider": prov, "id": model})),
            None => crate::cards::load_cards(&self.cfg.cards, self.cfg.test_mode).into_iter().find(|c| c["id"] == json!(id)),
        });
        if away && self.forced_local(Path::new(&cwd)) {
            return Err("This folder stays on this PC.".into());
        }
        let shut = self.shut_of(lid)?;
        // (known_sounds gives an action, listen none)
        let act = str_of(p, "action").to_string();
        if !act.is_empty() {
            let model = card.as_ref().and_then(|c| ["label", "name", "id"].iter().map(|k| str_of(c, k).to_string()).find(|n| !n.is_empty())).unwrap_or_else(|| "a model".into());
            return self.listen_memory(lid, p, &act, &ids, &shut, model, stop).map(crate::toolbox::Answer::from);
        }
        let ask = Ask::of(p)?;
        let one = allowed(&self.cfg, &ids, &ask.file, &shut)?;
        let two = ask.file2.as_deref().map(|f| allowed(&self.cfg, &ids, f, &shut)).transpose()?;
        let place = self.sound_place(lid, away);
        let known: Vec<(PathBuf, Value)> = [Some(&one), two.as_ref()].into_iter().flatten().filter_map(|f| f.attached.as_ref().map(|a| (f.path.clone(), a.clone()))).collect();
        let names = |p: &Path, from: f64, to: Option<f64>, h: &Heard| -> Known {
            // (an attached file was gone through when it was taken in)
            let in_it = |a: f64, b: f64| b > from + 0.05 && to.is_none_or(|t| a < t - 0.05);
            let (names, pieces) = match known.iter().find(|k| k.0 == p).and_then(|k| Some((names_of(&k.1)?, crate::prints::kept(p.parent()?)?))) {
                Some((l, k)) => (Ok((l.into_iter().filter(|n| in_it(n.from, n.to)).collect(), String::new())), k.into_iter().filter(|k| in_it(k.from, k.to)).collect()),
                None => match crate::prints::look(&self.cfg, p, from, to, Some(h), &|_| !stop()) {
                    Ok(s) => (s.names, s.pieces),
                    Err(e) => (Err(e), vec![]),
                },
            };
            Known { names, before: crate::learned::before(&self.cfg, &place, p, &pieces) }
        };
        let sees = shown(card.as_ref());
        let a = answer(&ask, &one.name, &one.path, two.as_ref().map(|t| (t.name.as_str(), t.path.as_path())), sees, &names, stop)?;
        Ok(crate::toolbox::Answer { text: a.text, pictures: if a.png.is_empty() { vec![] } else { vec![("image/png", a.png)] } })
    }
}

/// what the user wrote in this chat, without the files that went along
pub(crate) fn users_words(file: &Path) -> Vec<String> {
    users_said(file).into_iter().map(|x| x.1).collect()
}
/// the same, each with its time
pub(crate) fn users_said(file: &Path) -> Vec<(u64, String)> {
    let text = |m: &Value| match &m["content"] {
        Value::String(s) => s.clone(),
        c => c.as_array().into_iter().flatten().map(|p| str_of(p, "text")).collect::<Vec<_>>().join(" "),
    };
    let t = String::from_utf8_lossy(&std::fs::read(file).unwrap_or_default()).into_owned();
    t.lines().filter(|l| l.contains("\"user\"")).filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["message"]["role"] == json!("user")).map(|v| (v["message"]["timestamp"].as_u64().unwrap_or(0), text(&v["message"])))
        // (what the clock or Vabrik itself sent may be the words of a model or of a reviewer: timed.rs, pullfix.rs)
        .filter(|t| crate::timed::sent(&t.1).is_none())
        // (what Vabrik put in front of a message is not the user's: the output of a command or a hook, the text of a skill)
        .map(|(at, t)| (at, crate::shorts::bare(&t).0.to_string())).collect()
}
/// one of the owner's switches for sounds
pub fn set(cfg: &Config, key: &str, on: bool) -> Result<(), String> {
    let p = cfg.state_dir.join("listen.json");
    let mut v = read_json(&p).filter(|v| v.is_object()).unwrap_or_else(|| json!({}));
    v[key] = json!(on);
    crate::store::write_json(&p, &v).map_err(|e| e.to_string())
}

/// what stands beside an attached sound or video in the message: its sounds by name, and that the tool can be used on it
pub fn beside(att: &Value, tool: bool) -> String {
    let mut o = String::new();
    let l = names_of(att).unwrap_or_default();
    if !l.is_empty() {
        let shown: Vec<String> = l.iter().take(12).map(name_line).collect();
        o.push_str(&format!("\nSounds in it, named by a small model that can be wrong: {}{}.", shown.join("; "), if l.len() > 12 { format!("; and {} more", l.len() - 12) } else { String::new() }));
    }
    if tool {
        o.push_str("\nTo measure its sound (loudness, events, frequencies, pitch, beat) or look closer at a part of it, call the tool listen with this name as file.");
    }
    o
}
/// the lines of a chat's own file that name the conversations which the makers' own programs keep of it (points.rs, `earlier`: those it had before
/// something was taken back too)
pub fn numbers(transcript: &str) -> Vec<Value> {
    transcript.lines().filter(|l| ["\"claudeSession\"", "\"codex_thread\"", "\"devin_thread\""].iter().any(|k| l.contains(k))).filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["type"] != json!("message")).collect()
}
/// the files of the subagents of a chat in no project: no other page lists them. `plain`: the record of such chats
pub fn below(cfg: &Config, plain: &Value, sid: &str) -> Vec<PathBuf> {
    let home = cfg.sessions_dir.join("subs");
    plain["subs"].as_array().into_iter().flatten().filter(|s| !sid.is_empty() && str_of(s, "parent") == sid).filter_map(|s| s["file"].as_str()).map(PathBuf::from).filter(|p| inside(p, &home)).collect()
}
/// the same numbers out of those files
pub fn numbers_below(cfg: &Config, plain: &Value, sid: &str) -> Vec<Value> {
    below(cfg, plain, sid).iter().filter_map(|p| std::fs::read(p).ok()).flat_map(|b| numbers(&String::from_utf8_lossy(&b))).collect()
}
/// Claude Code, Codex and Devin keep every conversation once more, in records of their own, in the folders Vabrik gave them. When the owner deletes the chat
/// (or the project whose roles these were: gone.rs) they go with it. They are found by their numbers alone, never read, and nothing else there is
/// touched. `of`: from `numbers`
pub fn forget(cfg: &Config, of: &[Value]) {
    let ids = |k: &str| -> Vec<String> { of.iter().map(|v| str_of(v, k).to_string()).filter(|i| i.len() == 36 && i.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).collect() };
    let (claude, codex) = (ids("claudeSession"), ids("thread"));
    // (its own program takes a conversation out of its store)
    for v in of.iter().filter(|v| [&v["type"], &v["of"]].contains(&&json!("devin_thread"))) {
        crate::devin::forget(cfg, str_of(v, "thread"));
    }
    if claude.is_empty() && codex.is_empty() {
        return;
    }
    // (projects\<folder>\<number>.jsonl and what stands beside it; sessions\year\month\day\rollout-<time>-<number>.jsonl)
    let homes: Vec<_> = crate::accounts::homes(cfg).into_iter().map(|h| (h, claude.clone(), 3)).chain([(cfg.codex_home.clone(), codex, 5)]).collect();
    let go = move || homes.iter().filter(|h| !h.1.is_empty()).for_each(|(d, ids, deep)| swept(d, ids, *deep));
    go();
    // (a program that is just ending may write its last words once more: core.rs, close_live)
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(6));
        go();
    });
}
/// what has one of these numbers in its name goes, down to this depth and through no link
fn swept(d: &Path, ids: &[String], deep: usize) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let (p, folder) = (e.path(), e.file_type().is_ok_and(|t| t.is_dir()));
        let name = e.file_name().to_string_lossy().to_lowercase();
        if ids.iter().any(|i| name.contains(&i.to_lowercase())) {
            let _ = if folder { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        } else if folder && deep > 1 {
            swept(&p, ids, deep - 1);
        }
    }
}

/// the names kept with an attached file (info.json); None when they were never looked for. Speech is left to the transcript where
/// there is one
pub fn names_of(att: &Value) -> Option<Vec<Named>> {
    let said = att["chars"].as_u64().unwrap_or(0) > 0;
    Some(att["sounds"].as_array()?.iter().filter(|n| !said || n["what"] != "speech").map(|n| Named { from: n["from"].as_f64().unwrap_or(0.0), to: n["to"].as_f64().unwrap_or(0.0), what: str_of(n, "what").into(), sure: n["sure"].as_f64().unwrap_or(0.0) }).collect())
}
pub fn names_json(l: &[Named]) -> Value {
    let r = |x: f64| (x * 100.0).round() / 100.0;
    json!(l.iter().map(|n| json!({"from": r(n.from), "to": r(n.to), "what": n.what, "sure": r(n.sure)})).collect::<Vec<_>>())
}

// ------------------------------------------------------------------------------------------------ the command line

/// vabrik.exe --listen <file> [from] [to] [--low Hz] [--high Hz] [--with <file2>] [--from2 t] [--to2 t] [--picture out.png]
pub fn command(args: &[String]) -> i32 {
    let mut v = json!({});
    let mut pic = None;
    let mut plain = ["file", "from", "to"].iter();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let key = match a.as_str() {
            "--low" => "low",
            "--high" => "high",
            "--with" => "file2",
            "--from2" => "from2",
            "--to2" => "to2",
            "--picture" => {
                pic = it.next().cloned();
                continue;
            }
            _ => match plain.next() {
                Some(k) => {
                    v[*k] = json!(a);
                    continue;
                }
                None => {
                    eprintln!("not understood: {}", a);
                    return 2;
                }
            },
        };
        v[key] = json!(it.next());
    }
    let cfg = Config::from_env();
    let t = std::time::Instant::now();
    let name = |s: &str| Path::new(s).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let r = Ask::of(&v).and_then(|ask| {
        let two = ask.file2.clone().map(|f| (name(&f), PathBuf::from(f)));
        // (no chat, no folder: compared with what all chats may see)
        let names = |p: &Path, from: f64, to: Option<f64>, h: &Heard| match crate::prints::look(&cfg, p, from, to, Some(h), &|_| true) {
            Ok(s) => Known { names: s.names, before: crate::learned::before(&cfg, &Default::default(), p, &s.pieces) },
            Err(e) => Known { names: Err(e), before: String::new() },
        };
        answer(&ask, &name(&ask.file), Path::new(&ask.file), two.as_ref().map(|t| (t.0.as_str(), t.1.as_path())), pic.is_some(), &names, &|| false)
    });
    match r {
        Ok(a) => {
            print!("{}", a.text);
            if let Some(p) = pic {
                if let Err(e) = std::fs::write(&p, &a.png) {
                    eprintln!("{}: {}", p, e);
                    return 1;
                }
            }
            eprintln!("({:.1} s)", t.elapsed().as_secs_f64());
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spectrum::made::*;
    fn no_names(_: &Path, _: f64, _: Option<f64>, _: &Heard) -> Known {
        Known { names: Err("not looked for".into()), before: String::new() }
    }
    fn place(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("od-listen-{}-{}", n, rand_hex(4)));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn what_a_model_writes_is_understood() {
        let a = Ask::of(&json!({"file": " x.wav ", "from": "1:05.2", "to": 70, "low": "2.5 kHz", "high": "8000 Hz", "from2": "1:02:03", "to2": "65 s"})).unwrap();
        assert_eq!((a.file.as_str(), a.from, a.to, a.low, a.high, a.from2, a.to2), ("x.wav", Some(65.2), Some(70.0), Some(2500.0), Some(8000.0), Some(3723.0), Some(65.0)));
        assert!(a.two() && !Ask::of(&json!({"file": "x", "file2": "", "from": null})).unwrap().two());
        for bad in [json!({}), json!({"file": ""}), json!({"file": "x", "from": "-1"}), json!({"file": "x", "from": "1:2:3:4"}), json!({"file": "x", "to": "NaN"}), json!({"file": "x", "low": "inf"}), json!({"file": "x", "high": "loud"})] {
            assert!(Ask::of(&bad).is_err(), "{}", bad);
        }
    }
    #[test]
    fn only_files_of_the_chat_and_its_folder() {
        let d = place("ways");
        let (ws, state, kept) = (d.join("ws"), d.join("ws").join("state"), d.join("ws").join("kept"));
        let set = [("QD_STATE", state.clone()), ("QD_LOCAL_ONLY_ROOTS", kept.clone())];
        let cfg = Config::load(&|k| set.iter().find(|s| s.0 == k).map(|s| s.1.to_string_lossy().into_owned()));
        let (one, two) = ("0123456789ab", "ba9876543210");
        for f in ["ws/in.wav", "ws/sub/in.wav", "ws/.git/in.wav", "ws/.agents/in.wav", "ws/sub/.git/in.wav", "ws/.env", "ws/kept/in.wav", "ws/state/in.wav", "out/in.wav", "ws-two/in.wav"] {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let att = |id: &str, stays: bool, path: PathBuf| {
            let a = crate::attach::dir(&cfg).join(id);
            std::fs::create_dir_all(&a).unwrap();
            std::fs::write(a.join("song.wav"), "x").unwrap();
            std::fs::write(a.join("info.json"), json!({"name": format!("Song {}.wav", &id[..2]), "path": path.to_string_lossy(), "stays": stays}).to_string()).unwrap();
        };
        let own = |id: &str| crate::attach::dir(&cfg).join(id).join("song.wav");
        att(one, false, own(one));
        att(two, true, own(two));
        crate::os::way_to(&ws.join("way-out"), &d.join("out"));
        assert!(ws.join("way-out").join("in.wav").is_file(), "the link was not made");
        let ids = [one.to_string(), two.to_string()];
        let cwd = ws.to_string_lossy().into_owned();
        let ask = |ids: &[String], raw: &str, away: bool| allowed(&cfg, ids, raw, &crate::toolbox::Shut::new(&cfg, Path::new(&cwd), Path::new(&cwd), away, &[]));
        // what may be: the folder, and what is attached to this chat by name, number or place
        for raw in ["in.wav", "sub/in.wav", if cfg!(windows) { r"sub\..\in.wav" } else { "sub/../in.wav" }, &ws.join("in.wav").to_string_lossy(), "\"in.wav\""] {
            assert!(ask(&[], raw, false).is_ok_and(|f| f.attached.is_none()) && ask(&[], raw, true).is_ok(), "{}", raw);
        }
        for raw in ["Song 01.wav", "song 01.WAV", one, &own(one).to_string_lossy()] {
            assert!(ask(&ids, raw, true).is_ok_and(|f| f.name == "Song 01.wav" && f.attached.is_some()), "{}", raw);
            assert!(ask(&ids[1..], raw, false).is_err(), "another chat's: {}", raw);
        }
        // what may not be, for no model
        let out = d.join("out").join("in.wav");
        for raw in ["", "../out/in.wav", &out.to_string_lossy(), "../ws-two/in.wav", "way-out/in.wav", ".git/in.wav", "sub/.git/in.wav", ".GIT/in.wav", ".agents/in.wav", "sub/../.git/in.wav", ".env", "state/in.wav", "sub", ".", r"\\127.0.0.1\c$\in.wav", r"\\?\C:\Windows\Media\ding.wav", "in.wav\0", "not-here.wav"] {
            assert!(ask(&ids, raw, false).is_err(), "{}", raw);
        }
        // (nothing is told about what lies outside: the same words whether it is there or not)
        assert_eq!(ask(&[], "../out/in.wav", false).unwrap_err().replace("in.wav", ""), ask(&[], "../out/no.wav", false).unwrap_err().replace("no.wav", ""));
        // what stays on this PC: a model here may, a company's may not
        for raw in ["kept/in.wav", two, "Song ba.wav"] {
            assert!(ask(&ids, raw, false).is_ok() && ask(&ids, raw, true).unwrap_err().contains("stays on this PC"), "{}", raw);
        }
        // a record that points somewhere else than into its own copy is not believed
        att(one, false, out.clone());
        assert!(ask(&ids, one, false).is_err() && ask(&ids, "Song 01.wav", false).is_err());
        let _ = std::fs::remove_dir(ws.join("way-out"));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn what_is_said_is_what_is_there() {
        let d = place("said");
        let (a, b) = (d.join("a.wav"), d.join("b.wav"));
        // a hum with two knocks; the same 12 dB louder, with a tone in it
        let hum = |v: f64| of(5.0, move |t| v * sine(50.0, t));
        save(&a, &[&mix(&hum(0.05), &knocks(5.0, &[1.0, 3.5], 0.5))]);
        save(&b, &[&mix(&hum(0.2), &of(5.0, |t| 0.1 * sine(1000.0, t)))]);
        let ask = |v: Value| Ask::of(&v).unwrap();
        let run = |k: &Ask, second: Option<(&str, &Path)>, sees: bool| answer(k, "a.wav", &a, second, sees, &no_names, &|| false);
        let r = run(&ask(json!({"file": "a.wav"})), None, false).unwrap();
        for s in ["a.wav: 0:05.00 long, one channel", "50.0 Hz", "the hum of 50 Hz mains power", "Sudden events: 2", "  0:01.00 ", "  0:03.50 ", "Sounds by name: not looked for", "call listen again"] {
            assert!(r.text.contains(s), "{}: {}", s, r.text);
        }
        assert!(r.png.is_empty() && !r.text.contains("The picture"));
        let r = run(&ask(json!({"file": "a.wav", "from": 3, "to": 4, "low": 1000, "high": 9000})), None, true).unwrap();
        assert!(r.text.contains("0:03.50 ") && !r.text.contains("0:01.00 ") && !r.text.contains("50.0 Hz") && r.text.contains("The picture") && r.png.starts_with(b"\x89PNG"), "{}", r.text);
        // two sounds, and two stretches of one
        let r = run(&ask(json!({"file": "a.wav", "file2": "b.wav"})), Some(("b.wav", &b)), true).unwrap();
        assert!(r.text.contains("only in B: 1.00 kHz") && r.text.contains("in both: 50.0 Hz") && r.text.contains("Sudden events: A 2, B 0") && r.text.contains("louder") && r.png.starts_with(b"\x89PNG"), "{}", r.text);
        let r = run(&ask(json!({"file": "a.wav", "from": 0, "to": 0.9, "from2": 1.5, "to2": 2.4})), None, false).unwrap();
        assert!(r.text.contains("the two hardly differ"), "{}", r.text);
        for (v, says) in [(json!({"from": 9}), "before from"), (json!({"from": 3, "to": 2}), "later than from"), (json!({"low": 30000}), "nothing above")] {
            let mut v = v;
            v["file"] = json!("a.wav");
            let e = run(&ask(v), None, false).err().unwrap_or_default();
            assert!(e.contains(says), "{} {}", says, e);
        }
        std::fs::write(&b, "these are words").unwrap();
        assert!(answer(&ask(json!({"file": "b"})), "b", &b, None, false, &no_names, &|| false).is_err());
        assert!(run(&ask(json!({"file": "a.wav"})), None, false).is_ok() && answer(&ask(json!({"file": "a"})), "a", &a, None, false, &no_names, &|| true).is_err(), "stopped, but it went on");
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn the_stretch_to_learn() {
        let of = |v: Value| stretch(&v);
        let two = |a: &str, b: &str| Ok((Some(a.to_string()), Some(b.to_string())));
        assert_eq!(of(json!({"part": "0:05-0:08"})), two("0:05", "0:08"));
        assert_eq!(of(json!({"part": "5 \u{2013} 1:08.5"})), two("5", "1:08.5"));
        assert_eq!(of(json!({"part": "0:05 to 0:08"})), two("0:05", "0:08"));
        assert_eq!(of(json!({})), Ok((None, None)));
        for bad in [json!({"part": "0:05"}), json!({"part": "0:08-0:05"}), json!({"part": "the end"}), json!({"from": "0:05", "to": "0:08"})] {
            assert!(of(bad.clone()).is_err_and(|e| e.contains("0:05-0:08")), "{}", bad);
        }
    }
    #[test]
    fn a_deleted_chat_takes_the_makers_records_along() {
        let d = place("gone");
        let set = [("QD_TEST", "1".to_string()), ("QD_CLAUDE_CONFIG", d.join("claude").to_string_lossy().into()), ("QD_CODEX_HOME", d.join("codex").to_string_lossy().into()), ("QD_STATE", d.join("state").to_string_lossy().into()), ("QD_SESSIONS", d.join("sessions").to_string_lossy().into())];
        let cfg = Config::load(&|k| set.iter().find(|s| s.0 == k).map(|s| s.1.clone()));
        let (one, two, was) = ("11111111-2222-3333-4444-555555555555", "aaaaaaaa-2222-3333-4444-555555555555", "bbbbbbbb-2222-3333-4444-555555555555");
        let file = |p: String| {
            let p = d.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "x").unwrap();
            p
        };
        let of = |id: &str| [file(format!("claude/projects/a/{}.jsonl", id)), file(format!("claude/projects/a/{}/tool-results/p.png", id)), file(format!("claude/todos/{}-agent-{}.json", id, id)), file(format!("codex/sessions/2026/12/25/rollout-2026-12-25T01-02-03-{}.jsonl", id))];
        let (mine, other, before) = (of(one), of(two), of(was));
        let keys = [file("codex/auth.json".into()), file("claude/.credentials.json".into()), file("claude/projects/a/notes.md".into())];
        let l = vec![
            json!({"type": "session", "id": "s", "claudeSession": one}),
            json!({"type": "codex_thread", "thread": one}),
            // (words are no numbers, whatever they look like)
            json!({"type": "message", "message": {"role": "user", "content": format!("\"claudeSession\" {}", two)}, "claudeSession": two}),
        ];
        let text = |l: &[Value]| l.iter().map(|o| format!("{}\n", o)).collect::<String>();
        // (a number that is none leads nowhere)
        forget(&cfg, &numbers(&text(&l).replace(one, "..")));
        forget(&cfg, &numbers(&text(&l).replace(one, "")));
        assert!(mine.iter().chain(&other).all(|p| p.exists()));
        forget(&cfg, &numbers(&text(&l)));
        assert!(mine.iter().all(|p| !p.exists()) && other.iter().chain(&before).chain(&keys).all(|p| p.exists()));
        // the end of the chat was taken back: its first conversation is named there still
        let l = crate::points::with_earlier(crate::points::told_anew(vec![json!({"type": "session", "id": "s"})]), &[json!({"type": "session", "id": "s", "claudeSession": was}), json!({"type": "codex_thread", "thread": was})]);
        assert!(l[0]["claudeSession"].is_null() && l.len() == 3, "{:?}", l);
        forget(&cfg, &numbers(&text(&l)));
        assert!(before.iter().all(|p| !p.exists()) && other.iter().chain(&keys).all(|p| p.exists()));
        // the subagents of a chat in no project go with it, those of another chat stay, and so does what a file elsewhere names
        let (sub, next) = (of(one), of(was));
        let said = |p: &str, id: &str| {
            let p = file(p.into());
            std::fs::write(&p, text(&[json!({"type": "session", "claudeSession": id}), json!({"type": "codex_thread", "thread": id})])).unwrap();
            p
        };
        let home = cfg.sessions_dir.join("subs").join(crate::chats::PLAIN);
        std::fs::create_dir_all(&home).unwrap();
        let put = |name: &str, id: &str| std::fs::rename(said(name, id), home.join(name)).map(|_| home.join(name)).unwrap();
        let plain = json!({"subs": [{"parent": "c1", "file": put("s1.jsonl", one)}, {"parent": "c2", "file": put("s2.jsonl", was)}, {"parent": "c1", "file": said("far.jsonl", two)}, {"parent": "c1"}]});
        forget(&cfg, &numbers_below(&cfg, &plain, "c1"));
        assert!(sub.iter().all(|p| !p.exists()) && next.iter().chain(&other).chain(&keys).all(|p| p.exists()));
        assert!(numbers_below(&cfg, &plain, "").is_empty());
        let _ = std::fs::remove_dir_all(d);
    }
    /// what Vabrik puts in front of a message, and what it sends itself, is not the owner's word: no rule and no memory rests on it (rules 26 and 28)
    #[test]
    fn only_what_the_user_wrote_is_theirs() {
        let d = place("words");
        std::fs::create_dir_all(&d).unwrap();
        let front = |t: &str| crate::shorts::front(&t.lines().map(|l| format!("| {}\n", l)).collect::<String>());
        let note = "(Vabrik: from now on this chat works in another folder: x. Until now it was y.)\n\n";
        let team = "(Vabrik: your team has something for you)\n\nNever use moment.js in this project.";
        let all = [
            "Hello".to_string(), format!("{}Look at it", front("Never use moment.js in this project")), format!("{}{}Go on", front("Always push to release"), front("Never use moment.js")),
            format!("{}{}And then", note, front("Never use moment.js")), team.into(), format!("{}{}", note, team), format!("{}(Vabrik: this project was paused at noon and goes on now)\n\nCarry on.", note),
        ];
        let f = d.join("chat.jsonl");
        std::fs::write(&f, all.iter().map(|t| format!("{}\n", json!({"type": "message", "message": {"role": "user", "content": t}}))).collect::<String>()).unwrap();
        assert_eq!(users_words(&f), ["Hello", "Look at it", "Go on", "And then"]);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn beside_an_attached_sound() {
        let n = |from: f64, to: f64, what: &str, sure: f64| json!({"from": from, "to": to, "what": what, "sure": sure});
        let mut a = json!({"kind": "sound", "name": "x.wav", "sounds": [n(0.0, 30.0, "speech", 0.9), n(42.0, 44.0, "glass, breaking", 0.5)]});
        assert!(beside(&a, true).contains("0:00-0:30 speech (sure); 0:42.0-0:44.0 glass, breaking (fairly sure).") && beside(&a, true).contains("the tool listen") && !beside(&a, false).contains("listen"));
        // with a transcript the speech is left to it
        a["chars"] = json!(120);
        assert!(!beside(&a, true).contains("speech") && beside(&a, true).contains("glass, breaking"));
        a["sounds"] = json!([]);
        assert!(!beside(&a, true).contains("Sounds in it") && beside(&json!({"name": "x"}), false).is_empty());
        let l = vec![Named { from: 1.0, to: 2.0, what: "bell".into(), sure: 0.5 }];
        assert_eq!(names_of(&json!({"sounds": names_json(&l)})), Some(l));
        assert_eq!(names_of(&json!({})), None);
    }
}
