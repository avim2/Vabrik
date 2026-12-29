// Names for sounds ("glass, breaking", "dog, barking"): CED-base, a small model that knows 527 kinds of sound (AudioSet). It runs
// on the processor through the same ONNX Runtime as the voices, is loaded when a sound is to be named and let go afterwards.
// Nothing is fetched here: the 87 MB are an optional download of the Voice window (updates\voices.py), asked for by the owner.
//
// The model gives each kind a number from 0 to 1 for a few seconds of sound. Two things keep it honest: only names above a
// line that was drawn from measurements are told (weak ones are left out, not listed), and names that say nothing about what is
// heard ("Inside, small room", "Sound effect") are never told. What it calls a sound is still a guess of a small model.
use crate::listen::Named;
use crate::pieces::WIN;
use crate::util::*;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// how many of the processor's cores work on it
const THREADS: usize = 4;
/// the value inside the model that everything it knows of a piece has come down to, just before the last layer makes names of it:
/// 768 numbers, which the memory for sounds keeps as a fingerprint (learned.rs)
const DEEP: &str = "layer_norm_25";
/// from here on a name is told, and down to here it goes on once it was told. Measured on 25 Dec 2026 with Windows' own 70
/// sounds, 14 voices and 11 made-up sounds: the strongest wrong name had 0.28 (a "quack" in a very short voice), the right ones
/// were mostly above 0.35
pub const TELL: f32 = 0.33;
const HOLD: f32 = 0.2;

pub fn dir(cfg: &Config) -> PathBuf {
    super::voice_dir(&cfg.llm_root).join("sounds").join("ced-base")
}

pub struct Model {
    session: ort::session::Session,
    pub labels: Vec<String>,
}
/// what the model says of one piece: the share of each kind, and the numbers they come from (empty: this model does not give them)
pub struct Said {
    pub shares: Vec<f32>,
    pub deep: Vec<f32>,
}
/// the end of a model file that adds one more output to its graph. (The file on the disk stays as it is, its checksum is known:
/// this is put behind it in memory. A second `graph` in such a file is not another graph, it is added to the first: that is how
/// the format joins what stands in it twice.)
fn one_more_output(name: &str) -> Vec<u8> {
    let field = |k: u8, v: &[u8]| -> Vec<u8> { [&[k << 3 | 2, v.len() as u8], v].concat() };
    // (graph = 7, output = 12, name = 1, type = 2, tensor = 1, its kind of numbers = 1: float)
    let of = [field(1, name.as_bytes()), field(2, &field(1, &[8, 1]))].concat();
    field(7, &field(12, &of))
}
impl Model {
    pub fn load(d: &Path, dll: &Path) -> Result<Model, String> {
        let conf: Value = read_json(&d.join("config.json")).ok_or("config.json of the sound names could not be read")?;
        let labels: Vec<String> = (0..).map_while(|i: usize| conf["id2label"][i.to_string()].as_str().map(String::from)).collect();
        let env = super::tts::env(dll)?;
        let builder = || ort::session::Session::builder(env).map_err(|e| format!("ONNX session: {}", e))?.with_intra_threads(THREADS).map_err(|e| format!("ONNX threads: {}", e));
        let f = d.join("model.onnx");
        let mut b = std::fs::read(&f).map_err(|e| format!("the model that names sounds: {}", e))?;
        b.extend(one_more_output(DEEP));
        // (another edition of the model may call it otherwise: then it names sounds, and the memory works without its numbers)
        let session = match builder()?.commit_from_memory(&b) {
            Ok(s) => s,
            Err(_) => builder()?.commit_from_file(&f).map_err(|e| format!("the model that names sounds: {}", e))?,
        };
        Ok(Model { session, labels })
    }
    /// for each kind the name it is told by
    pub fn told(&self) -> Vec<Option<String>> {
        self.labels.iter().map(|l| told(l)).collect()
    }
    /// is someone heard speaking, singing, laughing or crying? (the first forty kinds, up to a grunt, are what people do with their
    /// voices; measured: 91 of 100 pieces with a voice have 0.15 and more, the rest are nearly silent, and none without a voice)
    pub fn someone(&self, shares: &[f32]) -> bool {
        shares.iter().take(40).any(|s| *s >= 0.15)
    }
    /// pieces of the same length, one after the other in `x`
    pub fn run(&mut self, x: Vec<f32>, pieces: usize) -> Result<Vec<Said>, String> {
        let long = x.len() / pieces;
        let t = ort::value::Tensor::from_array(([pieces, long], x)).map_err(|e| format!("sound names: {}", e))?;
        let out = self.session.run(ort::inputs!["waveform" => t]).map_err(|e| format!("sound names: {}", e))?;
        let (_, v) = out[0].try_extract_tensor::<f32>().map_err(|e| format!("sound names: {}", e))?;
        let deep = if out.len() > 1 { out[1].try_extract_tensor::<f32>().map(|t| t.1).unwrap_or_default() } else { &[] };
        let one = |v: &[f32], i: usize| v[v.len() / pieces * i..v.len() / pieces * (i + 1)].to_vec();
        Ok((0..pieces).map(|i| Said { shares: one(v, i), deep: one(deep, i) }).collect())
    }
}

/// is the model here?
pub fn here(cfg: &Config) -> bool {
    dir(cfg).join("model.onnx").is_file() && dir(cfg).join("config.json").is_file() && super::ort_dll(&cfg.llm_root).is_file()
}
/// the owner's switch (on as long as the model is here and nobody said no)
pub fn on(cfg: &Config) -> bool {
    read_json(&cfg.state_dir.join("listen.json")).is_none_or(|v| v["names"] != Value::Bool(false))
}
pub fn switch(cfg: &Config, on: bool) -> Result<(), String> {
    crate::listen::set(cfg, "names", on)
}

/// what a kind is called when it is told; None: it says nothing about what is heard, or is measured better (a plain tone)
fn told(label: &str) -> Option<String> {
    const NOT: [&str; 19] = ["Silence", "Sound effect", "Inside", "Outside", "Reverberation", "Echo", "Noise", "Environmental noise", "Field recording", "Sidetone", "Television", "Radio", "Sine wave", "Harmonic", "Chirp tone", "Distortion", "Effects unit", "Chorus effect", "Pulse"];
    const TALK: [&str; 8] = ["Speech", "Male speech", "Female speech", "Child speech", "Conversation", "Narration", "Speech synthesizer", "Chatter"];
    match label {
        l if NOT.contains(&l) => None,
        l if TALK.contains(&l) => Some("speech".into()),
        "Roaring cats (lions" => Some("roaring cats (lions, tigers)".into()),
        "Canidae" => Some("wolves or dogs".into()),
        l => Some(l.to_lowercase()),
    }
}

/// neighbouring pieces with the same name become one line, and names for the same moment stand together. `l`: for each piece its
/// number and the names in it. `some`: pieces lie between them that nobody listened to; the next in the list is the neighbour
pub fn join(l: &[(usize, Vec<(String, f32)>)], hop: f64, from: f64, end: f64, some: bool) -> Vec<Named> {
    struct Run {
        what: String,
        a: usize,
        b: usize,
        top: f32,
    }
    let mut old = 0;
    let (mut on, mut done): (Vec<Run>, Vec<Run>) = (vec![], vec![]);
    for (i, names) in l {
        for (what, s) in names.iter().filter(|n| n.1 >= HOLD) {
            match on.iter_mut().find(|r| r.what == *what && (r.b == *i || r.b + 1 == *i || (some && r.b == old))) {
                Some(r) => {
                    r.b = *i;
                    r.top = r.top.max(*s);
                }
                None => on.push(Run { what: what.clone(), a: *i, b: *i, top: *s }),
            }
        }
        let (stay, over): (Vec<Run>, Vec<Run>) = on.into_iter().partition(|r| r.b == *i);
        on = stay;
        old = *i;
        done.extend(over);
    }
    done.extend(on);
    done.retain(|r| r.top >= TELL);
    done.sort_by(|a, b| b.top.total_cmp(&a.top));
    let mut out: Vec<(Run, Vec<String>)> = vec![];
    for r in done {
        // (speech stays by itself: it is left out where there is a transcript)
        let mate = out.iter_mut().find(|(o, more)| {
            let both = (o.b.min(r.b) + 1).saturating_sub(o.a.max(r.a));
            let all = o.b.max(r.b) + 1 - o.a.min(r.a);
            o.what != "speech" && r.what != "speech" && more.len() < 2 && both * 2 >= all
        });
        match mate {
            Some(m) => m.1.push(r.what),
            None => out.push((r, vec![])),
        }
    }
    out.sort_by_key(|o| (o.0.a, o.0.b));
    out.into_iter()
        .map(|(r, more)| {
            // a sound that several pieces heard lies where they overlap; what one piece alone heard is somewhere in it
            let (mut a, mut b) = (from + r.a as f64 * hop, from + r.b as f64 * hop + WIN);
            if r.b > r.a && hop < WIN {
                a += if r.a > 0 { WIN - hop } else { 0.0 };
                b -= if b < end { WIN - hop } else { 0.0 };
            }
            let mut what = vec![r.what];
            what.extend(more);
            Named { from: a, to: b.min(end), what: what.join(", "), sure: r.top as f64 }
        })
        .collect()
}

/// the model, when it is here and switched on; else why not, in words for a model
pub fn open(cfg: &Config) -> Result<Model, String> {
    if !here(cfg) {
        return Err("not named, because the small model for it is not on this PC (the Voice window can download it, 87 MB).".into());
    }
    if !on(cfg) {
        return Err("not named, because this is switched off in the Voice window.".into());
    }
    Model::load(&dir(cfg), &super::ort_dll(&cfg.llm_root))
}
/// what the model says for one piece, as names that may be told
pub fn names(told: &[Option<String>], shares: &[f32]) -> Vec<(String, f32)> {
    let mut l: Vec<(String, f32)> = vec![];
    for (n, s) in told.iter().zip(shares).filter(|(_, s)| **s >= HOLD) {
        let Some(n) = n else { continue };
        match l.iter_mut().find(|x| x.0 == *n) {
            Some(x) => x.1 = x.1.max(*s),
            None => l.push((n.clone(), *s)),
        }
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;
    /// neighbours with the same name are one line, names of the same moment stand together, weak ones are left out
    #[test]
    fn names_are_joined() {
        let n = |l: &[(&str, f32)]| l.iter().map(|x| (x.0.to_string(), x.1)).collect::<Vec<_>>();
        let l = vec![(0, n(&[("dog", 0.3)])), (1, n(&[("dog", 0.8), ("bark", 0.5)])), (2, n(&[("dog", 0.25), ("bark", 0.4)])), (3, n(&[("glass", 0.3)])), (5, n(&[("speech", 0.9), ("music", 0.6)])), (9, n(&[("bell", 0.4)]))];
        let r: Vec<String> = join(&l, 1.0, 0.0, 10.4, false).iter().map(crate::listen::name_line).collect();
        assert_eq!(r, ["0:00.0-0:03.0 dog, bark (sure)", "0:05.0-0:07.0 speech (sure)", "0:05.0-0:07.0 music (sure)", "0:09.0-0:10.4 bell (fairly sure)"]);
        let l = vec![(0, n(&[("rain", 0.5)])), (30, n(&[("rain", 0.7)])), (60, n(&[("rain", 0.6), ("thunder", 0.4)])), (90, n(&[]))];
        let r: Vec<String> = join(&l, 1.0, 0.0, 99.0, true).iter().map(crate::listen::name_line).collect();
        assert_eq!(r, ["0:00-1:01 rain (sure)", "1:00.0-1:02.0 thunder (fairly sure)"]);
        assert!(told("Sound effect").is_none() && told("Male speech").as_deref() == Some("speech") && told("Glass").as_deref() == Some("glass"));
    }
    /// the real model on sounds whose truth is known (nothing is checked where it is not on the PC)
    #[test]
    fn real_sounds_by_name() {
        let d = std::env::temp_dir().join(format!("od-names-{}", rand_hex(4)));
        std::fs::create_dir_all(&d).unwrap();
        let state = d.to_string_lossy().into_owned();
        let cfg = Config::load(&|k| (k == "QD_STATE").then(|| state.clone()));
        if !here(&cfg) {
            println!("(the model that names sounds is not on this PC)");
            return;
        }
        let name = |p: &Path| crate::prints::look(&cfg, p, 0.0, None, None, &|_| true).unwrap().names;
        let of = |p: &Path| name(p).unwrap().0;
        let said = |l: &[Named]| l.iter().map(crate::listen::name_line).collect::<Vec<_>>();
        // people who speak: speech, and nothing else (a laugh or a quack would be wrong)
        let voices = dir(&cfg).join(crate::os::rel(r"..\..\samples\card"));
        for f in ["UK_George-long.wav", "US_Emma-long.wav", "US_James-long.wav"].iter().map(|f| voices.join(f)).filter(|f| f.is_file()) {
            let l = of(&f);
            assert!(l.iter().all(|n| n.what.starts_with("speech")) && l.iter().any(|n| n.to - n.from > 5.0), "{:?} {:?}", f, said(&l));
        }
        // Windows' own sound of an old telephone
        let bell = Path::new(r"C:\Windows\Media\Windows Ringin.wav");
        if bell.is_file() {
            let l = of(bell);
            assert!(l.iter().any(|n| n.what.contains("telephone") || n.what.contains("ring")), "{:?}", said(&l));
        }
        use crate::spectrum::made as m;
        let p = d.join("x.wav");
        let mut deep = 0f32;
        m::save(&p, &[&m::noise(m::SR as usize * 4, 3).iter().map(|x| { deep = deep * 0.998 + x * 0.013; deep * 2.0 }).collect::<Vec<_>>()]);
        assert!(of(&p).iter().any(|n| n.what.contains("noise")), "{:?}", said(&of(&p)));
        m::save(&p, &[&vec![0.0; m::SR as usize * 4]]);
        assert!(of(&p).iter().all(|n| n.what == "silence"), "{:?}", said(&of(&p)));
        // its numbers are shares already, for a loud and for a quiet piece
        use crate::pieces::SR;
        let mut k = Model::load(&dir(&cfg), &super::super::ort_dll(&cfg.llm_root)).unwrap();
        let r = k.run(m::noise(SR as usize * 4, 3), 2).unwrap();
        assert!(r.len() == 2 && r.iter().all(|r| r.shares.len() == k.labels.len() && r.shares.len() == 527 && r.shares.iter().all(|x| (0.0..=1.0).contains(x)) && r.deep.len() == 768));
        // switched off by the owner: nothing is named, and it says why
        switch(&cfg, false).unwrap();
        let e = name(&p).unwrap_err();
        assert!(e.contains("switched off"), "{}", e);
        let _ = std::fs::remove_dir_all(d);
    }
    /// for measuring the fingerprints: OD_PRINTS=<folder with WAV files>, OD_OUT=<file>, OD_HOP=<seconds>. For each piece: file, place, 527
    /// shares, 768 numbers
    #[test]
    #[ignore]
    fn dump_the_prints() {
        let root = PathBuf::from(r"D:\Vabrik");
        let mut m = Model::load(&root.join(crate::os::rel(r"voice\sounds\ced-base")), &crate::voice::ort_dll(&root)).unwrap();
        let mut out = std::io::BufWriter::new(std::fs::File::create(std::env::var("OD_OUT").unwrap()).unwrap());
        let hop: f64 = std::env::var("OD_HOP").unwrap_or("1".into()).parse().unwrap();
        let mut l: Vec<PathBuf> = std::fs::read_dir(std::env::var("OD_PRINTS").unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
        l.sort();
        let t = std::time::Instant::now();
        for (f, p) in l.iter().enumerate() {
            use std::io::Write;
            crate::pieces::walk(p, 0.0, None, hop, &mut |i, x| {
                let mut x = x.to_vec();
                x.resize(32000, 0.0);
                let r = m.run(x.clone(), 1)?.remove(0);
                for v in [f as f32, (i as f64 * hop) as f32].iter().chain(&r.shares).chain(&r.deep).chain(&x) {
                    out.write_all(&v.to_le_bytes()).map_err(|e| e.to_string())?;
                }
                Ok(true)
            })
            .unwrap();
        }
        println!("{} files in {:?}", l.len(), t.elapsed());
    }
    /// for looking at what the model says: OD_SOUNDS=<files, ;> OD_WIN=<seconds>
    #[test]
    #[ignore]
    fn try_the_names() {
        let root = PathBuf::from(r"D:\Vabrik");
        let d = root.join(crate::os::rel(r"voice\sounds\ced-base"));
        let t = std::time::Instant::now();
        let mut m = Model::load(&d, &crate::voice::ort_dll(&root)).unwrap();
        println!("load {:?}; {} names", t.elapsed(), m.labels.len());
        for i in m.session.inputs() {
            println!("in {} {:?}", i.name(), i.dtype());
        }
        for i in m.session.outputs() {
            println!("out {} {:?}", i.name(), i.dtype());
        }
        use crate::{media, pieces::SR};
        // several lengths at once, a short rest as it is or filled with silence
        let wins: Vec<f64> = std::env::var("OD_WIN").unwrap_or("2".into()).split(',').filter_map(|s| s.parse().ok()).collect();
        let pad = std::env::var("OD_PAD").is_ok();
        for f in std::env::var("OD_SOUNDS").unwrap_or_default().split(';').filter(|s| !s.is_empty()) {
            let Ok(Some((x, sr))) = media::sound(Path::new(f)) else { continue };
            let x = crate::voice::fx::resample(&x, sr, SR);
            println!("# {} {:.1} s", Path::new(f).file_name().unwrap().to_string_lossy(), x.len() as f64 / SR as f64);
            for win in &wins {
                let n = (win * SR as f64) as usize;
                for (i, c) in x.chunks(n).enumerate().take(12) {
                    let mut c = c.to_vec();
                    if c.len() < n / 4 && i > 0 {
                        continue;
                    }
                    if pad {
                        c.resize(n, 0.0);
                    }
                    let r = &m.run(c, 1).unwrap()[0].shares;
                    let mut k: Vec<usize> = (0..r.len()).collect();
                    k.sort_by(|a, b| r[*b].total_cmp(&r[*a]));
                    println!("{} @{:.1} min {:.6}: {}", win, i as f64 * win, r[k[526]], k[..5].iter().filter(|i| r[**i] > 0.05).map(|i| format!("{} {:.2}", m.labels[*i], r[*i])).collect::<Vec<_>>().join(", "));
                }
            }
        }
    }
}
