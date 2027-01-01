// Fingerprints of sounds, and the one way through a file that names what is in it and takes them (voice\sounds.rs, learned.rs).
//
// The print of a piece of two seconds has two parts:
//   own    how strong each half note from 40 Hz to 7.2 kHz is against the strongest one (90 numbers). Loudness and the moment
//          within the piece make no difference; noise changes little. Always there.
//   deep   the 768 numbers the small model that names sounds has just before its last layer. They tell a rustle of paper from
//          clicks with the same frequencies, but noise changes them much. That is why a sound is learned with noise mixed in, too.
//
// Measured on 25 Dec 2026 (70 sounds of Windows, 14 made-up machines, 30 voices, each also quieter, shifted in time, and with
// noise of 20, 15 and 10 dB below it): see TELL.
//
// Nobody is recognized by a voice: a piece in which someone is heard speaking or singing gets no print.
use crate::listen::Names;
use crate::pieces::{self, SR, WIN};
use crate::spectrum::{Fft, Heard};
use crate::util::*;
use std::path::Path;
#[cfg(feature = "voice")]
use crate::voice::sounds;

/// (built without the voice part: nothing names sounds, and a print has only its own part)
#[cfg(not(feature = "voice"))]
mod sounds {
    use crate::listen::Named;
    pub struct Model;
    pub struct Said {
        pub shares: Vec<f32>,
        pub deep: Vec<f32>,
    }
    impl Model {
        pub fn told(&self) -> Vec<Option<String>> {
            vec![]
        }
        pub fn someone(&self, _: &[f32]) -> bool {
            false
        }
        pub fn run(&mut self, _: Vec<f32>, _: usize) -> Result<Vec<Said>, String> {
            Ok(vec![])
        }
    }
    pub fn open(_: &crate::util::Config) -> Result<Model, String> {
        Err("not named, because this Vabrik was built without the voice part.".into())
    }
    pub fn names(_: &[Option<String>], _: &[f32]) -> Vec<(String, f32)> {
        vec![]
    }
    pub fn join(_: &[(usize, Vec<(String, f32)>)], _: f64, _: f64, _: f64, _: bool) -> Vec<Named> {
        vec![]
    }
}

/// how many pieces go into the small model at once
const BATCH: usize = 8;
/// for one call of the tool at most so many pieces (about ten seconds of work); a file that is attached is gone through in full
const MOST: usize = 240;

/// from here on two prints are told to be alike, and from there on very much so. Measured with
/// 84 learned sounds and 698 files: a wrong likeness in 6 of 100 files (7 of 10,000 comparisons), nearly always to a sound of the
/// same family (one chime of Windows for another). What it finds: all of the quieter ones, the shifted ones and the new takes of a
/// machine, 7 to 9 of 10 with noise added, and 56 of 100 that are quieter and have both noise and a hum
pub const TELL: f32 = 0.925;
pub const VERY: f32 = 0.95;
/// the same without the small model's part, measured in the same way (82 sounds): a wrong likeness in 5 of 100 files; found are all of
/// the quieter ones and the new takes, 9 of 10 shifted ones, 7 of 10 with noise 20 dB below, but only 2 of 10 with white noise 10 dB below
const TELL_OWN: f32 = 0.96;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Print {
    pub own: Vec<i8>,
    pub deep: Vec<i8>,
    /// learned with noise mixed in: only compared together with its deep part
    pub mixed: bool,
}
/// as whole numbers from -127 to 127 (only the direction of a print counts, not its length)
fn small(v: &[f32]) -> Vec<i8> {
    let mean = v.iter().sum::<f32>() / v.len().max(1) as f32;
    let most = v.iter().map(|x| (x - mean).abs()).fold(1e-12, f32::max);
    v.iter().map(|x| ((x - mean) / most * 127.0).round() as i8).collect()
}
fn cos(a: &[i8], b: &[i8]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut ab, mut aa, mut bb) = (0i32, 0i32, 0i32);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (*x as i32, *y as i32);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab as f32 / ((aa as f32).sqrt() * (bb as f32).sqrt()).max(1.0)
}
/// how alike a piece of a file (`a`) is to a learned print, from 0 to 1, where that is enough to say so
pub fn alike(a: &Print, b: &Print) -> Option<f32> {
    let own = cos(&a.own, &b.own);
    if a.deep.is_empty() || b.deep.is_empty() {
        // (on the same scale as with both parts: just told, and very much alike)
        return (own >= TELL_OWN && !b.mixed).then(|| TELL + (own - TELL_OWN) / (1.0 - TELL_OWN) * (1.0 - TELL));
    }
    if own < 2.0 * TELL - 1.0 {
        return None;
    }
    Some((own + cos(&a.deep, &b.deep)) / 2.0).filter(|x| *x >= TELL)
}

/// makes the own part of a print
struct Ear {
    fft: Fft,
    win: Vec<f32>,
    edges: Vec<usize>,
}
impl Ear {
    const N: usize = 32768;
    fn new() -> Ear {
        let n = (WIN * SR as f64) as usize;
        let per = Self::N as f64 / SR as f64;
        Ear {
            fft: Fft::new(Self::N),
            win: (0..n).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64).cos()) as f32).collect(),
            edges: (0..91).map(|k| (40.0 * 2f64.powf(k as f64 / 12.0) * per).ceil() as usize).collect(),
        }
    }
    fn own(&self, x: &[f32]) -> Vec<i8> {
        let mut re: Vec<f32> = x.iter().zip(&self.win).map(|(x, w)| x * w).collect();
        re.resize(Self::N, 0.0);
        let mut im = vec![0f32; Self::N];
        self.fft.run(&mut re, &mut im);
        let l: Vec<f32> = self.edges.windows(2).map(|e| 10.0 * ((e[0]..e[1].max(e[0] + 1)).map(|k| re[k] * re[k] + im[k] * im[k]).sum::<f32>() + 1e-9).log10()).collect();
        let top = l.iter().copied().fold(f32::MIN, f32::max);
        small(&l.iter().map(|x| (x - top + 30.0).max(0.0)).collect::<Vec<_>>())
    }
}

/// a piece of a file with its print (none where someone is heard speaking)
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub from: f64,
    pub to: f64,
    pub print: Print,
}
/// what one way through a stretch of a file gave
pub struct Seen {
    pub names: Names,
    pub pieces: Vec<Piece>,
}

/// where a stretch ends: as it was measured, else where it was asked to, else at the end that the file names (many name none, or a wrong one)
fn end_of(to: Option<f64>, heard: Option<f64>, named: f64) -> f64 {
    heard.unwrap_or_else(|| to.unwrap_or(f64::MAX).min(if named > 0.0 { named } else { f64::MAX }))
}

/// go through a stretch of a file once. `h`: the same stretch, measured; then of a long one only a part is taken (see MOST).
/// `go` is told how far it is (seconds) and says whether to go on
pub fn look(cfg: &Config, p: &Path, from: f64, to: Option<f64>, h: Option<&Heard>, go: &dyn Fn(f64) -> bool) -> Result<Seen, String> {
    let secs = end_of(to, h.map(|h| h.from + h.secs), crate::media::sound_kind(p)?.map_or(0.0, |k| k.secs)) - from;
    let hop = pieces::hop_for(secs);
    // which pieces: all, or those where most happens and some spread evenly
    let all = (secs / hop).ceil() as usize;
    let pick: Option<std::collections::HashSet<usize>> = h.filter(|_| all > MOST).map(|h| {
        let ev = h.events();
        let mut l: Vec<(f64, usize)> = (0..all).map(|i| { let a = from + i as f64 * hop; (h.level(a, a + WIN), i) }).collect();
        ev.iter().for_each(|e| if let Some(x) = l.get_mut(((e.at - from) / hop) as usize) { x.0 += e.rise });
        l.sort_by(|a, b| b.0.total_cmp(&a.0));
        l.iter().take(MOST / 2).map(|x| x.1).chain((0..MOST / 2).map(|k| k * all * 2 / MOST)).collect()
    });
    let _one = one_at_a_time();
    let mut m = sounds::open(cfg);
    let told = m.as_ref().map(|m| m.told()).unwrap_or_default();
    let ear = Ear::new();
    let win = (WIN * SR as f64) as usize;
    let (mut wait, mut which): (Vec<f32>, Vec<(usize, f64)>) = (vec![], vec![]);
    let mut found: Vec<(usize, Vec<(String, f32)>)> = vec![];
    let mut out: Vec<Piece> = vec![];
    let mut run = |wait: &mut Vec<f32>, which: &mut Vec<(usize, f64)>| -> Result<(), String> {
        let x = std::mem::take(wait);
        let n = which.len();
        let own: Vec<Vec<i8>> = x.chunks(win).map(|c| ear.own(c)).collect();
        let said = match &mut m {
            Ok(m) if n > 0 => m.run(x, n)?.into_iter().map(|s| (m.someone(&s.shares), s)).map(Some).collect(),
            _ => vec![],
        };
        for ((i, long), (own, said)) in which.drain(..).zip(own.into_iter().zip(said.into_iter().chain(std::iter::repeat_with(|| None)))) {
            let from = from + i as f64 * hop;
            let mut print = Print { own, ..Print::default() };
            if let Some((someone, s)) = said {
                found.push((i, sounds::names(&told, &s.shares)));
                if someone {
                    continue;
                }
                print.deep = if s.deep.is_empty() { vec![] } else { small(&s.deep) };
            }
            out.push(Piece { from, to: from + long, print });
        }
        Ok(())
    };
    let end = pieces::walk(p, from, to, hop, &mut |i, x| {
        if loud(x) && pick.as_ref().is_none_or(|p| p.contains(&i)) {
            wait.extend_from_slice(x);
            wait.resize(wait.len() + win - x.len(), 0.0);
            which.push((i, x.len() as f64 / SR as f64));
            if which.len() == BATCH {
                if !go(i as f64 * hop) {
                    return Ok(false);
                }
                run(&mut wait, &mut which)?;
            }
        }
        Ok(true)
    })?;
    let Some(end) = end else { return Err("not named (stopped).".into()) };
    run(&mut wait, &mut which)?;
    let note = if pick.is_some() { format!("(This is long: {} pieces of {:.0} seconds were named, half of them spread evenly, half where it is loudest or something begins. For all of a part, ask for up to {:.0} minutes.)", MOST, WIN, MOST as f64 * pieces::HOP / 60.0) } else { String::new() };
    let names = m.map(|_| (sounds::join(&found, hop, from, end, pick.is_some()), note));
    Ok(Seen { names, pieces: out })
}
/// (one file at a time: the small model is loaded for it and let go)
fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn loud(x: &[f32]) -> bool {
    x.chunks(800).any(|c| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32 > 1e-6)
}

// ------------------------------------------------------------------------------------------------ a stretch to be learned

/// what is kept of a stretch that is learned
pub struct Taken {
    pub prints: Vec<Print>,
    /// how the loudness goes in up to four pieces of two seconds, 196 numbers each: a copy of this very recording is known by
    /// them, however loud it is or where it was cut (a new recording of the same thing goes another way)
    pub shapes: Vec<Vec<i8>>,
}
/// the loudness at every thousandth of a second, each over the 50 ms round it that lie in the piece. (Shorter, and the waves of a mains
/// hum show in it: then any two recordings with that hum go the same way)
fn levels(x: &[f32]) -> Vec<f32> {
    const N: usize = 50;
    let ms: Vec<f32> = x.chunks_exact(SR as usize / 1000).map(|c| c.iter().map(|v| v * v).sum()).collect();
    let w: Vec<f32> = (0..N).map(|k| (std::f32::consts::PI * (k as f32 + 0.5) / N as f32).sin().powi(2)).collect();
    ms.windows(N).map(|c| c.iter().zip(&w).map(|(x, w)| x * w).sum::<f32>().sqrt()).collect()
}
fn course(x: &[f32]) -> Vec<f32> {
    levels(x).into_iter().step_by(10).collect()
}
/// noise as it is in rooms and wires, the same every time: even in each octave, or (`white`) all the way up
fn noise(n: usize, white: bool) -> Vec<f32> {
    let mut s = 0x9E37_79B9_7F4A_7C15u64;
    let mut low = [0f32; 3];
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let w = (s >> 40) as f32 / 8_388_608.0 - 1.0;
            low[0] = 0.99765 * low[0] + 0.099046 * w;
            low[1] = 0.963 * low[1] + 0.296516 * w;
            low[2] = 0.57 * low[2] + 1.052691 * w;
            if white { w } else { low[0] + low[1] + low[2] + 0.1848 * w }
        })
        .collect()
}
/// the samples of two seconds from here on (fewer at the end of the file)
fn piece_at(p: &Path, from: f64) -> Result<Vec<f32>, String> {
    let mut out = vec![];
    pieces::walk(p, from, Some(from + WIN), WIN, &mut |_, x| {
        out = x.to_vec();
        Ok(false)
    })?;
    out.truncate((WIN * SR as f64) as usize);
    Ok(out)
}
/// the prints of a stretch, or why there are none. `secs`: how long the file is
pub fn take(cfg: &Config, p: &Path, from: f64, to: f64, secs: f64, h: &Heard) -> Result<Taken, String> {
    let long = to - from;
    let last = (secs - WIN).max(0.0);
    // a short sound: with what lies around it in the recording, and by itself. A long one: from beginning to end
    let mut at: Vec<f64> = if long < WIN { vec![from - (WIN - long) / 2.0, from, to - WIN] } else { let n = (long / WIN).ceil().min(8.0) as usize; (0..n).map(|k| from + (long - WIN) * k as f64 / (n.max(2) - 1) as f64).collect() };
    at.iter_mut().for_each(|a| *a = a.clamp(0.0, last));
    at.sort_by(f64::total_cmp);
    at.dedup_by(|a, b| (*a - *b).abs() < 0.1);
    let win = (WIN * SR as f64) as usize;
    let mut l: Vec<Vec<f32>> = vec![];
    for a in at {
        l.push(piece_at(p, a)?);
    }
    if long < WIN {
        let mut x = piece_at(p, from)?;
        x.truncate((long * SR as f64) as usize);
        l.push(x);
    }
    l.iter_mut().for_each(|x| x.resize(win, 0.0));
    l.retain(|x| loud(x));
    let power = |x: &[f32]| x.chunks(win / 4).map(|c| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).fold(0.0, f32::max);
    l.sort_by(|a, b| power(b).total_cmp(&power(a)));
    l.truncate(6);
    if l.is_empty() {
        return Err("It is silent there.".into());
    }
    let _one = one_at_a_time();
    let mut m = sounds::open(cfg).ok();
    let mut run = |l: &[Vec<f32>]| -> Result<Vec<(bool, Vec<i8>)>, String> {
        match &mut m {
            Some(m) => Ok(m.run(l.concat(), l.len())?.into_iter().map(|s| (m.someone(&s.shares), if s.deep.is_empty() { vec![] } else { small(&s.deep) })).collect()),
            None => Ok(vec![(false, vec![]); l.len()]),
        }
    };
    let said = run(&l)?;
    let named = said.iter().any(|s| !s.1.is_empty());
    let mut l: Vec<(Vec<f32>, Vec<i8>)> = l.into_iter().zip(said).filter(|(_, s)| !s.0).map(|(x, s)| (x, s.1)).collect();
    if l.is_empty() || (!named && like_a_voice(h)) {
        return Err(format!("Someone is heard speaking or singing there{}, and people are not recognized by their voices here. Choose a stretch without a voice.", if named { "" } else { ", as far as this can be told without the small model that names sounds" }));
    }
    let ear = Ear::new();
    let shapes = l.iter().take(4).map(|x| small(&course(&x.0))).collect();
    l.truncate(if named { 2 } else { 3 });
    let mut prints: Vec<Print> = l.iter().map(|(x, deep)| Print { own: ear.own(x), deep: deep.clone(), mixed: false }).collect();
    if named {
        let x = &l[0].0;
        let mixed: Vec<Vec<f32>> = [(20.0, false), (10.0, false), (12.0, true)]
            .iter()
            .map(|(under, white)| {
                let n = noise(win, *white);
                let k = (power(x) / power(&n) / 10f32.powf(under / 10.0)).sqrt();
                x.iter().zip(&n).map(|(x, n)| x + n * k).collect()
            })
            .collect();
        for (x, s) in mixed.iter().zip(run(&mixed)?) {
            prints.push(Print { own: ear.own(x), deep: s.1, mixed: true });
        }
    }
    Ok(Taken { prints, shapes })
}
/// without the small model: a pitch where people have theirs, that slides from moment to moment. Tunes and rings hold a tone and
/// then jump. (Measured: it slides in 40 to 92 of 100 moments of each of 30 voices, and in at most 30 of 100 of 82 of 84 other
/// sounds; a drill and one ringtone are taken for voices)
pub(crate) fn like_a_voice(h: &Heard) -> bool {
    let f: Vec<(f64, f64)> = h.pitches().into_iter().filter(|p| (65.0..600.0).contains(&p.1)).collect();
    let near: Vec<f64> = f.windows(2).filter(|w| w[1].0 - w[0].0 < h.tune_every * 1.5).map(|w| (w[1].1 / w[0].1).ln().abs()).collect();
    let slides = near.iter().filter(|x| (0.006..0.15).contains(*x)).count();
    slides > 1 && slides as f64 >= 0.35 * near.len() as f64
}
/// is one of these courses of loudness in this stretch of a file (with a little before and after)? Then it is the same recording
pub fn copy_of(p: &Path, from: f64, to: f64, shapes: &[Vec<i8>]) -> Result<bool, String> {
    let from = (from - WIN).max(0.0);
    let mut x: Vec<f32> = vec![];
    pieces::walk(p, from, Some((to + WIN).min(from + 60.0)), WIN, &mut |_, c| {
        x.extend_from_slice(c);
        Ok(true)
    })?;
    // (a sound at the edge of a file: silence follows it in one copy and not in the other)
    let room = (WIN * SR as f64) as usize;
    x.splice(0..0, vec![0.0; room]);
    x.resize(x.len() + room, 0.0);
    let l = levels(&x);
    let like = |s: &[i8], c: &[f32]| -> f64 {
        let n = s.len() as f64;
        let (mut a, mut aa, mut ab, mut b, mut bb) = (0f64, 0f64, 0f64, 0f64, 0f64);
        for (x, y) in s.iter().zip(c) {
            let (x, y) = (*x as f64, *y as f64);
            a += x;
            aa += x * x;
            ab += x * y;
            b += y;
            bb += y * y;
        }
        // (where the loudness stays the same, nothing can be told from it)
        let moves = bb - b * b / n;
        if moves <= 1e-6 * bb { 0.0 } else { (ab - a * b / n) / ((aa - a * a / n) * moves).max(1e-30).sqrt() }
    };
    Ok((0..10).any(|k| {
        let c: Vec<f32> = l.iter().skip(k).step_by(10).copied().collect();
        shapes.iter().filter(|s| !s.is_empty()).any(|s| c.windows(s.len()).any(|c| like(s, c) > SAME))
    }))
}
/// measured: copies (quieter, cut at any place, with a little noise) have 0.999 and more, but for a drill (0.984); new recordings of a
/// machine 0.99 and less. A thing that sounds exactly the same every time, such as a beeper or a bell, cannot be told from a copy
/// (0.9999): then a second recording backs nothing up, which is the safe side
const SAME: f64 = 0.997;

// ------------------------------------------------------------------------------------------------ on the disk

pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut n, mut bits) = (0u32, 0);
    for c in s.bytes().take_while(|c| *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        n = n << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    Some(out)
}
pub fn text_of(v: &[i8]) -> String {
    crate::attach::base64(&v.iter().map(|x| *x as u8).collect::<Vec<_>>())
}
pub fn of_text(s: &str) -> Vec<i8> {
    unbase64(s).unwrap_or_default().into_iter().map(|x| x as i8).collect()
}
/// the prints of an attached file lie beside its copy and go with it
pub fn keep(d: &Path, l: &[Piece]) {
    let mut b: Vec<u8> = vec![];
    for p in l {
        b.extend((p.from as f32).to_le_bytes());
        b.extend((p.to as f32).to_le_bytes());
        for v in [&p.print.own, &p.print.deep] {
            b.extend((v.len() as u16).to_le_bytes());
            b.extend(v.iter().map(|x| *x as u8));
        }
    }
    let _ = std::fs::write(d.join("prints.bin"), b);
}
pub fn kept(d: &Path) -> Option<Vec<Piece>> {
    let b = std::fs::read(d.join("prints.bin")).ok()?;
    let mut b = b.as_slice();
    let mut out = vec![];
    while !b.is_empty() {
        let mut get = |n: usize| -> Option<Vec<u8>> {
            let v = b.get(..n)?.to_vec();
            b = &b[n..];
            Some(v)
        };
        let num = |v: Vec<u8>| f32::from_le_bytes([v[0], v[1], v[2], v[3]]) as f64;
        let (from, to) = (num(get(4)?), num(get(4)?));
        let mut part = || -> Option<Vec<i8>> {
            let n = get(2)?;
            Some(get(u16::from_le_bytes([n[0], n[1]]) as usize)?.into_iter().map(|x| x as i8).collect())
        };
        let (own, deep) = (part()?, part()?);
        out.push(Piece { from, to, print: Print { own, deep, mixed: false } });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a recording that was written to a pipe names no length, and some name a wrong one
    #[test]
    fn where_a_stretch_ends() {
        assert_eq!((end_of(None, Some(9.0), 0.0), end_of(Some(600.0), Some(599.5), 250.0)), (9.0, 599.5));
        assert_eq!((end_of(Some(5.0), None, 0.0), end_of(None, None, 7.0), end_of(Some(5.0), None, 3.0)), (5.0, 7.0, 3.0));
    }
}
