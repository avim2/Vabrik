// What can be measured in a sound: how loud it is over time, silence, clipping, sudden events, which frequencies are in it,
// tones that stand still (a hum), pitch, beat, and a picture of it (a spectrogram). Plain arithmetic on the samples that
// media.rs reads: no model, no program, nothing downloaded, and the file is read piece by piece, so an hour of sound needs
// no more memory than a minute. listen.rs puts it into words and decides who may ask.
//
// One rule for all of it: what is not clear is said to be not clear. A pitch, a beat or a tone is only named when the numbers
// stand well above what noise gives.
use crate::media;
use std::f64::consts::PI;
use std::path::Path;

// ------------------------------------------------------------------------------------------------ the transform

/// a fast Fourier transform for 2^k points, on separate real and imaginary parts
pub struct Fft {
    n: usize,
    rev: Vec<u32>,
    /// the turning factors of every stage, one after the other
    cos: Vec<f32>,
    sin: Vec<f32>,
}
impl Fft {
    pub fn new(n: usize) -> Fft {
        assert!(n.is_power_of_two() && n >= 2);
        let bits = n.trailing_zeros();
        let rev = (0..n as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect();
        let (mut cos, mut sin) = (Vec::with_capacity(n), Vec::with_capacity(n));
        let mut half = 1;
        while half < n {
            for k in 0..half {
                let a = -PI * k as f64 / half as f64;
                cos.push(a.cos() as f32);
                sin.push(a.sin() as f32);
            }
            half *= 2;
        }
        Fft { n, rev, cos, sin }
    }
    pub fn run(&self, re: &mut [f32], im: &mut [f32]) {
        for (i, &j) in self.rev.iter().enumerate() {
            let j = j as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let (mut half, mut at) = (1, 0);
        while half < self.n {
            let (c, s) = (&self.cos[at..at + half], &self.sin[at..at + half]);
            for (re, im) in re.chunks_exact_mut(half * 2).zip(im.chunks_exact_mut(half * 2)) {
                let (ra, rb) = re.split_at_mut(half);
                let (ia, ib) = im.split_at_mut(half);
                for k in 0..half {
                    let (x, y) = (rb[k] * c[k] - ib[k] * s[k], rb[k] * s[k] + ib[k] * c[k]);
                    rb[k] = ra[k] - x;
                    ib[k] = ia[k] - y;
                    ra[k] += x;
                    ia[k] += y;
                }
            }
            at += half;
            half *= 2;
        }
    }
}

/// a stretch of samples as power for each frequency. The window is `win` samples long, the transform may be longer (then the
/// frequencies between are filled in smoothly)
struct Lens {
    fft: Fft,
    win: Vec<f32>,
    /// a tone alone gives its loudness (mean square)
    scale: f32,
    /// the window's own echo, for the pitch
    own: Vec<f32>,
}
impl Lens {
    fn new(win: usize, n: usize) -> Lens {
        let fft = Fft::new(n.max(win).next_power_of_two());
        let w: Vec<f32> = (0..win).map(|i| (0.5 - 0.5 * (2.0 * PI * (i as f64 + 0.5) / win as f64).cos()) as f32).collect();
        let sum: f32 = w.iter().sum();
        Lens { fft, win: w, scale: 2.0 / (sum * sum), own: vec![] }
    }
    fn bins(&self) -> usize {
        self.fft.n / 2 + 1
    }
    /// two stretches at once (one transform does both)
    fn two(&self, a: &[f32], b: &[f32], w: &mut Work, pa: &mut [f32], pb: &mut [f32]) {
        let n = self.fft.n;
        w.re.clear();
        w.im.clear();
        w.re.extend(self.win.iter().enumerate().map(|(i, k)| k * a.get(i).copied().unwrap_or(0.0)));
        w.im.extend(self.win.iter().enumerate().map(|(i, k)| k * b.get(i).copied().unwrap_or(0.0)));
        w.re.resize(n, 0.0);
        w.im.resize(n, 0.0);
        self.fft.run(&mut w.re, &mut w.im);
        for k in 0..self.bins() {
            let m = (n - k) & (n - 1);
            let (zr, zi, yr, yi) = (w.re[k], w.im[k], w.re[m], w.im[m]);
            let (ar, ai, br, bi) = (zr + yr, zi - yi, zi + yi, yr - zr);
            pa[k] = (ar * ar + ai * ai) * 0.25 * self.scale;
            pb[k] = (br * br + bi * bi) * 0.25 * self.scale;
        }
    }
    /// how alike a sound is to itself a little later, from its power at each frequency. Two at once
    fn echo(&self, a: &[f32], b: &[f32], from: usize, to: usize, w: &mut Work) {
        let n = self.fft.n;
        w.re.clear();
        w.im.clear();
        w.re.resize(n, 0.0);
        w.im.resize(n, 0.0);
        for k in from.max(1)..to.min(n / 2) {
            w.re[k] = a[k];
            w.re[n - k] = a[k];
            w.im[k] = b[k];
            w.im[n - k] = b[k];
        }
        self.fft.run(&mut w.re, &mut w.im);
    }
    fn with_echo(mut self) -> Lens {
        let (mut w, n) = (Work::default(), self.fft.n);
        w.re.extend_from_slice(&self.win);
        w.re.resize(n, 0.0);
        w.im.resize(n, 0.0);
        self.fft.run(&mut w.re, &mut w.im);
        let p: Vec<f32> = w.re.iter().zip(&w.im).map(|(a, b)| a * a + b * b).collect();
        w.re.copy_from_slice(&p);
        w.im.iter_mut().for_each(|x| *x = 0.0);
        self.fft.run(&mut w.re, &mut w.im);
        self.own = w.re[..n / 2].iter().map(|x| x / w.re[0]).collect();
        self
    }
}
#[derive(Default)]
struct Work {
    re: Vec<f32>,
    im: Vec<f32>,
}

// ------------------------------------------------------------------------------------------------ small tools

/// power to decibels (0 dB: the most a file can hold)
pub fn db(p: f64) -> f64 {
    10.0 * p.max(1e-12).log10()
}
/// the top of the hill at `k` between its neighbours, as a step from k, and how high it is (on decibels)
fn top(l: f32, m: f32, r: f32) -> (f64, f64) {
    let (l, m, r) = (db(l as f64), db(m as f64), db(r as f64));
    let d = l - 2.0 * m + r;
    if d >= -1e-9 {
        return (0.0, m);
    }
    let s = (0.5 * (l - r) / d).clamp(-0.5, 0.5);
    (s, m - 0.25 * (l - r) * s)
}
pub fn median(v: &mut [f64]) -> f64 {
    share(v, 0.5)
}
/// the value below which a share of them lies
pub fn share(v: &mut [f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let k = ((v.len() - 1) as f64 * q).round() as usize;
    *v.select_nth_unstable_by(k, f64::total_cmp).1
}

/// one filter step (RBJ), for looking at a part of the frequencies only and for telling low and high apart
#[derive(Clone, Copy)]
struct Biquad([f64; 5], [f64; 2]);
impl Biquad {
    fn new(high: bool, hz: f64, q: f64, sr: f64) -> Biquad {
        let w = 2.0 * PI * (hz / sr).clamp(1e-6, 0.499);
        let (c, a) = (w.cos(), w.sin() / (2.0 * q));
        let (b0, b1) = if high { ((1.0 + c) / 2.0, -(1.0 + c)) } else { ((1.0 - c) / 2.0, 1.0 - c) };
        let k = 1.0 / (1.0 + a);
        Biquad([b0 * k, b1 * k, b0 * k, -2.0 * c * k, (1.0 - a) * k], [0.0; 2])
    }
    fn step(&mut self, x: f32) -> f32 {
        let (c, z) = (&self.0, &mut self.1);
        let x = x as f64;
        let y = c[0] * x + z[0];
        z[0] = c[1] * x - c[3] * y + z[1];
        z[1] = c[2] * x - c[4] * y;
        y as f32
    }
}

/// numbers over time for which there is only so much room: when the sound turns out longer than it said, two places become one
#[derive(Clone)]
pub struct Cols {
    /// samples in one place
    pub wide: f64,
    pub rows: usize,
    pub n: Vec<u32>,
    pub sum: Vec<f32>,
    /// the highest of each, when asked for: a knock of a fiftieth of a second must not drown in a column that is four seconds wide
    pub top: Vec<f32>,
}
impl Cols {
    fn new(cols: usize, rows: usize, total: f64) -> Cols {
        Cols { wide: (total / cols as f64).max(1.0), rows, n: vec![0; cols], sum: vec![0.0; cols * rows], top: vec![] }
    }
    fn with_top(mut self) -> Cols {
        self.top = self.sum.clone();
        self
    }
    fn at(&mut self, sample: f64) -> usize {
        while sample > self.wide * self.n.len() as f64 * 1.02 + 1.0 {
            let (c, r) = (self.n.len(), self.rows);
            for i in 0..c {
                let (a, b) = (i * 2, i * 2 + 1);
                self.n[i] = if a < c { self.n[a] } else { 0 } + if b < c { self.n[b] } else { 0 };
                for k in 0..r {
                    self.sum[i * r + k] = if a < c { self.sum[a * r + k] } else { 0.0 } + if b < c { self.sum[b * r + k] } else { 0.0 };
                    if !self.top.is_empty() {
                        self.top[i * r + k] = if a < c { self.top[a * r + k] } else { 0.0f32 }.max(if b < c { self.top[b * r + k] } else { 0.0 });
                    }
                }
            }
            self.wide *= 2.0;
        }
        ((sample / self.wide) as usize).min(self.n.len() - 1)
    }
    fn add(&mut self, sample: f64, v: impl Iterator<Item = f32>) {
        let i = self.at(sample);
        self.n[i] += 1;
        let at = i * self.rows..(i + 1) * self.rows;
        if self.top.is_empty() {
            self.sum[at].iter_mut().zip(v).for_each(|(s, x)| *s += x);
        } else {
            self.sum[at.clone()].iter_mut().zip(&mut self.top[at]).zip(v).for_each(|((s, t), x)| {
                *s += x;
                *t = t.max(x);
            });
        }
    }
    /// the mean in one place (with its highest: halfway between the two); None where nothing fell
    pub fn mean(&self, i: usize) -> Option<Vec<f32>> {
        let k = *self.n.get(i).filter(|n| **n > 0)? as f32;
        let at = i * self.rows..(i + 1) * self.rows;
        if self.top.is_empty() {
            return Some(self.sum[at].iter().map(|x| x / k).collect());
        }
        Some(self.sum[at.clone()].iter().zip(&self.top[at]).map(|(x, t)| (x / k + t) * 0.5).collect())
    }
}

// ------------------------------------------------------------------------------------------------ measuring

/// what is to be looked at
#[derive(Clone, Default)]
pub struct Look {
    pub from: f64,
    pub to: Option<f64>,
    /// only these frequencies
    pub band: Option<(f64, f64)>,
    /// a picture this many points wide and high (0: none)
    pub wide: usize,
    pub high: usize,
    /// into how many stretches the text divides it, at most (their length is a whole step of a clock)
    pub rows: usize,
}

/// one moment: where its strongest frequency lies, and how much of the sound that is
#[derive(Clone, Copy, Default)]
pub struct Moment {
    pub hz: f32,
    /// the share of the power around the strongest frequency (1: a tone alone)
    pub pure: f32,
    /// the middle of all frequencies, by power
    pub mid: f32,
}
/// a frequency that stays where it is
#[derive(Clone, Debug)]
pub struct Tone {
    pub hz: f64,
    pub db: f64,
    pub from: f64,
    pub to: f64,
    /// how much of the time between it was heard
    pub secs: f64,
}
#[derive(Clone, Debug)]
pub struct Event {
    pub at: f64,
    /// how much louder than the moment before (dB), and how loud
    pub rise: f64,
    pub db: f64,
    /// until it is 20 dB down again; None when something else begins first or it goes on
    pub secs: Option<f64>,
    pub hz: f64,
    pub pure: f64,
}
#[derive(Clone, Debug)]
pub struct Beat {
    pub from: f64,
    pub to: f64,
    /// beats a minute, and how regular (0..1)
    pub bpm: f64,
    pub clear: f64,
}

pub struct Heard {
    pub what: media::SoundKind,
    pub from: f64,
    pub secs: f64,
    pub band: Option<(f64, f64)>,
    /// for each channel, before anything is filtered: the highest point, the mean square, how often it hit the ceiling
    pub peak: Vec<f32>,
    pub power: Vec<f64>,
    pub clips: usize,
    pub clip_at: Vec<f64>,
    /// how alike the first two channels are (1: the same, -1: opposite)
    pub alike: Option<f64>,
    /// loudness in short steps of `step` seconds (dB)
    pub step: f64,
    pub loud: Vec<f32>,
    low: Vec<f32>,
    fast: Vec<f32>,
    pub moments: Vec<Moment>,
    pub every: f64,
    /// the pitch of each moment (0: none that is clear), `tune_every` seconds apart
    tune: Vec<f32>,
    pub tune_every: f64,
    /// for stretches of equal length: the mean power at each frequency (`hz` apart)
    pub parts: Cols,
    pub part_hz: f64,
    /// the same for the whole, finer; `pad`: over how many places more than usual one tone is spread there, and in `parts`
    pub whole: Vec<f64>,
    pub whole_hz: f64,
    pub pad: (usize, usize),
    /// how many windows the whole is the mean of
    pub windows: usize,
    pub tones: Vec<Tone>,
    /// the picture's points as power, a column after the other, low frequencies first
    pub grid: Option<Cols>,
}

/// the frequency of a row of the picture (0: the lowest): even steps for the ear when the range is wide, plain ones when not
pub fn row_hz(k: f64, rows: usize, lo: f64, hi: f64) -> f64 {
    let f = k / rows as f64;
    if hi / lo.max(1.0) >= 8.0 { lo.max(1.0) * (hi / lo.max(1.0)).powf(f) } else { lo + (hi - lo) * f }
}
/// what the picture shows of the frequencies
pub fn span(band: Option<(f64, f64)>, sr: u32) -> (f64, f64) {
    let most = sr as f64 / 2.0;
    match band {
        Some((a, b)) => (a, b.min(most)),
        None => (40.0f64.min(most / 16.0), most.min(20_000.0)),
    }
}

/// samples waiting until a window is full, for one or two channels
struct Belt {
    lens: Lens,
    hop: usize,
    /// where the first waiting sample is
    at: usize,
    lanes: Vec<Vec<f32>>,
    /// silence put before and after, so that the first window has the beginning in its middle
    lead: usize,
}
const CREW: usize = 6;
impl Belt {
    fn new(lens: Lens, hop: usize, lanes: usize, lead: bool) -> Belt {
        let lead = if lead { lens.win.len() / 2 } else { 0 };
        Belt { lens, hop: hop.max(1), at: 0, lanes: vec![vec![0.0; lead]; lanes], lead }
    }
    fn pad(&self) -> usize {
        self.lens.fft.n.div_ceil(self.lens.win.len())
    }
    /// `each` gets the middle of every window (in samples) and its power at each frequency (of both channels, the mean)
    fn feed(&mut self, new: &[Vec<f32>], end: bool, each: &mut dyn FnMut(f64, &[f32], Option<f32>), pitch: Option<&Pitch>) {
        self.lanes.iter_mut().zip(new).for_each(|(l, n)| l.extend_from_slice(n));
        if end {
            self.lanes.iter_mut().for_each(|l| l.resize(l.len() + self.lead, 0.0));
        }
        let (win, len) = (self.lens.win.len(), self.lanes[0].len());
        let mut count = if len >= win { (len - win) / self.hop + 1 } else { 0 };
        if end {
            // (the last samples, or a sound shorter than one window: the rest is silence)
            let covered = if count > 0 { (count - 1) * self.hop + win } else { 0 };
            if count == 0 && len > self.lead * 2 || covered < len && count > 0 && len - covered > self.hop / 2 {
                count += 1;
            }
        } else if count < 48 {
            return;
        }
        if count == 0 {
            return;
        }
        let bins = self.lens.bins();
        let mut out = vec![0f32; count * bins];
        let mut tune = vec![0f32; count];
        let per = count.div_ceil(CREW).next_multiple_of(2);
        let (lens, hop, lanes) = (&self.lens, self.hop, &self.lanes);
        std::thread::scope(|s| {
            for (g, (o, t)) in out.chunks_mut(per * bins).zip(tune.chunks_mut(per)).enumerate() {
                s.spawn(move || {
                    let mut w = Work::default();
                    let mut spare = vec![0f32; bins];
                    let win = |lane: usize, i: usize| -> &[f32] { lanes[lane].get((g * per + i) * hop..).unwrap_or(&[]) };
                    if lanes.len() == 2 {
                        for (i, p) in o.chunks_mut(bins).enumerate() {
                            lens.two(win(0, i), win(1, i), &mut w, p, &mut spare);
                            p.iter_mut().zip(&spare).for_each(|(a, b)| *a = (*a + b) * 0.5);
                        }
                    } else {
                        for (i, p) in o.chunks_mut(bins * 2).enumerate() {
                            let (a, b) = p.split_at_mut(bins);
                            lens.two(win(0, i * 2), win(0, i * 2 + 1), &mut w, a, if b.is_empty() { &mut spare[..] } else { b });
                        }
                    }
                    if let Some(q) = pitch {
                        for (p, t) in o.chunks(bins * 2).zip(t.chunks_mut(2)) {
                            let (a, b) = p.split_at(bins);
                            lens.echo(a, if b.is_empty() { a } else { b }, q.from, q.to, &mut w);
                            t[0] = q.of(&w.re, &lens.own, a);
                            if let Some(t) = t.get_mut(1) {
                                *t = q.of(&w.im, &lens.own, b);
                            }
                        }
                    }
                });
            }
        });
        for (i, p) in out.chunks(bins).enumerate() {
            each((self.at + i * hop) as f64 + win as f64 / 2.0 - self.lead as f64, p, pitch.map(|_| tune[i]));
        }
        let gone = (count * self.hop).min(len);
        self.lanes.iter_mut().for_each(|l| drop(l.drain(..gone)));
        self.at += gone;
    }
}

/// looking for a pitch: a sound that is like itself again after each turn
struct Pitch {
    sr: f64,
    /// the frequencies that count, as places in the power
    from: usize,
    to: usize,
    lags: (usize, usize),
}
/// how alike a sound must be to itself one turn later to have a clear pitch
const ALIKE: f32 = 0.8;
impl Pitch {
    fn new(lens: &Lens, sr: f64) -> Option<Pitch> {
        let n = lens.fft.n as f64;
        // (three turns must fit into the window)
        let low = (3.0 * sr / lens.win.len() as f64).max(45.0);
        // (far enough up that a high tone is not taken for one an octave below)
        let lags = ((sr / 5500.0).max(3.0) as usize, ((sr / low) as usize).min(lens.fft.n / 2 - 2));
        (lags.1 > lags.0 + 4).then_some(Pitch { sr, from: (35.0 * n / sr).ceil() as usize, to: (5000.0 * n / sr) as usize, lags })
    }
    /// `r`: how alike it is after each step; `p`: its power at each frequency
    fn of(&self, r: &[f32], own: &[f32], p: &[f32]) -> f32 {
        if r[0] <= 1e-9 {
            return 0.0;
        }
        let v = |l: usize| r[l] / r[0] / own[l].max(0.05);
        let mut best = (0f32, 0f64);
        let mut low = (1..self.lags.0).map(v).fold(1.0, f32::min);
        for l in self.lags.0..self.lags.1 {
            let m = v(l);
            low = low.min(m);
            // (half a turn earlier it must have been unlike itself: on a deep hum every short step looks alike)
            if m < ALIKE || m < v(l - 1) || m < v(l + 1) || low > m * 0.6 {
                continue;
            }
            // (two turns are as alike as one: the shorter is preferred)
            let s = m - 0.015 * (l as f32 / self.lags.0 as f32).log2();
            if s > best.0 {
                let (a, b) = (v(l - 1), v(l + 1));
                let d = a - 2.0 * m + b;
                best = (s, l as f64 + if d < 0.0 { (0.5 * (a - b) / d).clamp(-0.5, 0.5) as f64 } else { 0.0 });
            }
        }
        if best.1 <= 0.0 {
            return 0.0;
        }
        // (a chord repeats itself too, far below its notes, where nothing sounds. A pitch is there itself; or, on a telephone or in a
        // voice with a weak bottom, nearly all of its overtones are, which a chord does not have)
        let hz = self.sr / best.1;
        let at = |f: f64| { let k = (f * 2.0 * (p.len() - 1) as f64 / self.sr) as usize; p[k.saturating_sub(2).min(p.len() - 1)..(k + 4).min(p.len())].iter().copied().fold(0.0, f32::max) };
        let most = p[self.from..self.to.min(p.len())].iter().copied().fold(0.0, f32::max);
        let there = |k: usize| at(k as f64 * hz) * 1000.0 >= most;
        if there(1) || (3..=10).filter(|k| there(*k)).count() >= 7 { hz as f32 } else { 0.0 }
    }
}

/// frequencies that stand still, followed from one long window to the next
struct Follow {
    hz: f64,
    long: f64,
    on: Vec<Track>,
    done: Vec<Tone>,
    mean: Vec<f64>,
    n: usize,
    pad: usize,
}
struct Track {
    hz: f64,
    sum: f64,
    n: usize,
    first: usize,
    last: usize,
}
impl Follow {
    fn take(&mut self, p: &[f32]) {
        self.mean.iter_mut().zip(p).for_each(|(m, x)| *m += *x as f64);
        let i = self.n;
        self.n += 1;
        let mut l: Vec<(f64, f64)> = hills(p, 12.0, self.pad).into_iter().filter(|h| h.1 > -85.0).map(|h| (h.0 * self.hz, h.1)).collect();
        l.sort_by(|a, b| b.1.total_cmp(&a.1));
        l.truncate(60);
        for (hz, d) in l {
            let near = |t: &&mut Track| (t.hz - hz).abs() < (self.hz * self.pad as f64).max(hz * 0.003) && t.last != i;
            match self.on.iter_mut().filter(near).min_by(|a, b| (a.hz - hz).abs().total_cmp(&(b.hz - hz).abs())) {
                Some(t) => {
                    t.hz += (hz - t.hz) / (t.n.min(20) + 1) as f64;
                    t.sum += 10f64.powf(d / 10.0);
                    t.n += 1;
                    t.last = i;
                }
                None => self.on.push(Track { hz, sum: 10f64.powf(d / 10.0), n: 1, first: i, last: i }),
            }
        }
        self.close(i, 2);
    }
    /// a tone that was not heard for a while is over
    fn close(&mut self, now: usize, gap: usize) {
        let long = self.long;
        let done = &mut self.done;
        self.on.retain(|t| {
            if now - t.last <= gap {
                return true;
            }
            if t.n >= 3 && t.n * 10 >= (t.last - t.first + 1) * 7 {
                done.push(Tone { hz: t.hz, db: db(t.sum / t.n as f64), from: t.first as f64 * long, to: (t.last + 1) as f64 * long, secs: t.n as f64 * long });
            }
            false
        });
    }
}
/// the hills in a line of power that stand `over` dB above what is around them: (place, height in dB). One tone is a hill about
/// four places wide, `pad` times as many when the line was filled in between
pub fn hills(p: &[f32], over: f64, pad: usize) -> Vec<(f64, f64)> {
    let (near, far) = (2 * pad + 2, 2 * pad + 2 + 18 * pad);
    let mut sum = Vec::with_capacity(p.len() + 1);
    let mut s = 0f64;
    sum.push(0f64);
    for x in p {
        s += *x as f64;
        sum.push(s);
    }
    let of = |a: usize, b: usize| if b > a { (sum[b] - sum[a], b - a) } else { (0.0, 0) };
    let k10 = 10f64.powf(over / 10.0);
    (2..p.len().saturating_sub(2))
        .filter(|&k| p[k] > p[k - 1] && p[k] >= p[k + 1] && p[k] > 1e-12)
        .filter(|&k| {
            let (l, r) = (of(k.saturating_sub(far), k.saturating_sub(near)), of((k + near + 1).min(p.len()), (k + far + 1).min(p.len())));
            // (each side for itself: the foot of a big hill is no hill of its own)
            [l, r].iter().all(|(s, n)| *n == 0 || p[k] as f64 >= k10 * (s / *n as f64).max(1e-13))
        })
        .map(|k| {
            let (d, h) = top(p[k - 1], p[k], p[k + 1]);
            (k as f64 + d, h)
        })
        .collect()
}

/// read the sound of a file and measure it. None: the file has no sound. `stop` is asked on the way
pub fn hear(p: &Path, look: &Look, stop: &dyn Fn() -> bool) -> Result<Option<Heard>, String> {
    let Some(mut what) = media::sound_kind(p)? else { return Ok(None) };
    if what.secs <= look.from {
        // (a file that does not say how long it is, or says less than what is asked for: counted)
        let mut n = 0usize;
        media::sound_in(p, 0.0, &mut |x| {
            n += x.len();
            !stop()
        })?;
        what.secs = n as f64 / (what.ch * what.sr as usize) as f64;
    }
    let (sr, ch) = (what.sr as f64, what.ch);
    let told = (look.to.unwrap_or(f64::MAX).min(what.secs) - look.from).max(0.01);
    let total = told * sr;
    let lanes = ch.min(2);
    let most = |x: f64| (x.max(64.0) as usize).next_power_of_two() / 2;
    // windows: about 85 ms for frequencies, less in a short stretch; 45 ms for the pitch, which moves while one speaks; a long one
    // for tones that stand still. In a long file they stand side by side, in a short one they overlap
    let win = ((sr * 0.06) as usize).next_power_of_two().min(most(total / 2.0)).max(128);
    let much = told > 600.0;
    let hop = if much { win } else { (win / 2).min((total / 400.0) as usize).max(win / 16).max(1) };
    let long = 32768usize.min(((sr * 0.6) as usize).next_power_of_two()).min(most(total / 4.0)).max(256);
    let fine = Lens::new(win, win.max(1024));
    let short = ((sr * 0.034) as usize).next_power_of_two().min(win);
    let short_hop = if much { short } else { (short / 2).min(hop).max(1) };
    let mut tune = Belt::new(Lens::new(short, short.max(1024)).with_echo(), short_hop, lanes, true);
    let q = Pitch::new(&tune.lens, sr);
    let (fine_hz, fine_bins) = (sr / fine.fft.n as f64, fine.bins());
    let mut mid = Belt::new(fine, hop, lanes, true);
    let lobe = 2 * mid.pad() + 1;
    let far = Lens::new(long, long.max(4096));
    let far_hz = sr / far.fft.n as f64;
    let mut follow = Follow { hz: far_hz, long: long as f64 / sr, on: vec![], done: vec![], mean: vec![0.0; far.bins()], n: 0, pad: 1 };
    let mut slow = Belt::new(far, long, lanes, false);
    follow.pad = slow.pad();
    let pad = (slow.pad(), mid.pad());
    // the picture: its window fits the range that is shown, and its columns touch
    let (lo, hi) = span(look.band, what.sr);
    let mut pic = (look.wide > 0).then(|| {
        let need = if look.band.is_some() { (80.0 * sr / (hi - lo).max(1.0)) as usize } else { (sr * 0.04) as usize };
        let w = need.next_power_of_two().clamp(256, 32768).min(most(total / 6.0).max(64));
        let col = total / look.wide as f64;
        let crowd = col > 8.0 * w as f64;
        let l = Lens::new(w, (if crowd { w } else { w * 2 }).max(2048));
        let hop = if crowd { w * 3 / 4 } else { (col as usize).clamp(1, w / 2) };
        let (n, hz) = (l.bins(), sr / l.fft.n as f64);
        // which places in the power each row covers
        let rows: Vec<(f64, f64)> = (0..look.high).map(|k| (row_hz(k as f64, look.high, lo, hi) / hz, row_hz(k as f64 + 1.0, look.high, lo, hi) / hz)).map(|(a, b)| (a.min(n as f64 - 1.0), b.min(n as f64 - 1.0))).collect();
        (Belt::new(l, hop, lanes, true), rows, Cols::new(look.wide, look.high, total).with_top())
    });
    let step = (sr * if told > 120.0 { 0.005 } else { 0.002 }).round().max(1.0) as usize;
    let part = clock_step(told, look.rows.max(1));
    let n = (told / part - 0.02).ceil().max(1.0);
    let mut parts = Cols::new(n as usize, fine_bins, n * part * sr);
    let mut h = Heard {
        from: look.from, secs: 0.0, band: look.band, peak: vec![0.0; ch], power: vec![0.0; ch], clips: 0, clip_at: vec![], alike: None, step: step as f64 / sr, loud: vec![], low: vec![], fast: vec![],
        moments: vec![], every: hop as f64 / sr, tune: vec![], tune_every: short_hop as f64 / sr, parts: parts.clone(), part_hz: fine_hz, whole: vec![], whole_hz: far_hz, pad, windows: 0, tones: vec![], grid: None, what,
    };
    // only a part of the frequencies: everything else is taken away before it is measured
    let mut cut: Vec<Vec<Biquad>> = (0..ch)
        .map(|_| {
            let mut v = vec![];
            if let Some((a, b)) = look.band {
                for q in [0.541, 1.307] {
                    if a > 5.0 {
                        v.push(Biquad::new(true, a * 0.93, q, sr));
                    }
                    if b < sr * 0.45 {
                        v.push(Biquad::new(false, b * 1.07, q, sr));
                    }
                }
            }
            v
        })
        .collect();
    // a recording may lie a little beside the middle all the time. That is no sound, and would hide where it is quiet, so what tells how loud it is goes
    // without it: (the last sample, what is left)
    let mut rest: Vec<(Option<f32>, f64)> = vec![(None, 0.0); ch];
    let keep = 1.0 - 2.0 * PI * 2.0 / sr;
    let level = |r: &mut (Option<f32>, f64), v: f32| {
        r.1 = (v - r.0.unwrap_or(v)) as f64 + keep * r.1;
        r.0 = Some(v);
        r.1 as f32
    };
    let mut lows = [Biquad::new(false, 150.0, 0.707, sr); 2];
    let mut highs = [Biquad::new(true, 2500.0f64.min(sr * 0.3), 0.707, sr); 2];
    let (mut seen, mut sq, mut lsq, mut hsq, mut k) = (0usize, 0f64, 0f64, 0f64, 0usize);
    let (mut ll, mut rr, mut lr) = (0f64, 0f64, 0f64);
    let mut run = vec![0usize; ch];
    let end = look.to.map(|t| ((t - look.from) * sr).round().max(1.0) as usize).unwrap_or(usize::MAX);
    let mut halted = false;
    let mut fed: Vec<Vec<f32>> = vec![vec![]; lanes];
    let mut push = |fed: &[Vec<f32>], end: bool, h: &mut Heard| {
        if q.is_some() {
            tune.feed(fed, end, &mut |_, _, pitch| h.tune.push(pitch.unwrap_or(0.0)), q.as_ref());
        }
        mid.feed(fed, end, &mut |at, p, _| {
            parts.add(at, p.iter().copied());
            let (mut all, mut by) = (0f32, 0f32);
            p.iter().enumerate().for_each(|(i, x)| {
                all += x;
                by += x * i as f32;
            });
            let k = (1..p.len() - 1).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap_or(1);
            let near: f32 = p[k.saturating_sub(lobe)..(k + lobe + 1).min(p.len())].iter().sum();
            h.moments.push(Moment {
                hz: ((k as f64 + top(p[k - 1], p[k], p[k + 1]).0) * fine_hz) as f32,
                pure: near / all.max(1e-20),
                mid: by / all.max(1e-20) * fine_hz as f32,
            });
        }, None);
        slow.feed(fed, end, &mut |_, p, _| follow.take(p), None);
        if let Some((b, rows, cols)) = pic.as_mut() {
            b.feed(fed, end, &mut |at, p, _| {
                let v = rows.iter().map(|(a, b)| {
                    let (i, j) = (a.round() as usize, b.round() as usize);
                    if j > i + 1 {
                        // several places fall into one row: the strongest, or a thin tone would fade
                        return p[i..j].iter().copied().fold(0.0, f32::max);
                    }
                    let m = (a + b) / 2.0;
                    let (i, f) = (m as usize, (m - m.floor()) as f32);
                    p[i] * (1.0 - f) + p[(i + 1).min(p.len() - 1)] * f
                });
                cols.add(at, v);
            }, None);
        }
        if end {
            follow.close(usize::MAX, 0);
            h.parts = parts.clone();
            h.windows = follow.n;
            h.whole = follow.mean.iter().map(|x| x / follow.n.max(1) as f64).collect();
            h.tones = std::mem::take(&mut follow.done);
            h.grid = pic.as_ref().map(|p| p.2.clone());
        }
    };
    // (the filters need a moment until they are at rest, which would look like something that begins: they get the sound just
    // before the stretch, and at the start of a file its first moment backwards)
    let mut lead = (look.from.min(0.3) * sr).round() as usize;
    let mut fresh = lead == 0;
    let settle = |f: &[f32], rest: &mut [(Option<f32>, f64)], cut: &mut [Vec<Biquad>], lows: &mut [Biquad], highs: &mut [Biquad]| {
        let one = f.iter().enumerate().map(|(c, v)| cut[c].iter_mut().fold(*v, |v, b| b.step(v))).enumerate().map(|(c, v)| level(&mut rest[c], v)).sum::<f32>() / ch as f32;
        lows.iter_mut().fold(one, |v, b| b.step(v));
        highs.iter_mut().fold(one, |v, b| b.step(v));
    };
    media::sound_in(p, look.from - lead as f64 / sr, &mut |x: &[f32]| {
        if stop() {
            halted = true;
            return false;
        }
        if std::mem::take(&mut fresh) {
            x.chunks_exact(ch).take((sr * 0.3) as usize).rev().for_each(|f| settle(f, &mut rest, &mut cut, &mut lows, &mut highs));
        }
        for f in x.chunks_exact(ch) {
            if lead > 0 {
                lead -= 1;
                settle(f, &mut rest, &mut cut, &mut lows, &mut highs);
                continue;
            }
            if seen >= end {
                break;
            }
            let (mut lane, mut flat, mut n, mut m, mut two) = ([0f32; 2], [0f32; 2], [0f32; 2], 0f64, [0f64; 2]);
            for (c, v) in f.iter().enumerate() {
                let a = v.abs();
                // (three samples in a row at the ceiling: a recording that was too loud, not a single high point)
                run[c] = if a >= 0.9985 { run[c] + 1 } else { 0 };
                if run[c] == 3 {
                    h.clips += 1;
                    let at = look.from + seen as f64 / sr;
                    if h.clip_at.len() < 200 && h.clip_at.last().is_none_or(|l| at - l > 0.25) {
                        h.clip_at.push(at);
                    }
                }
                let v = cut[c].iter_mut().fold(*v, |v, b| b.step(v));
                lane[c % 2] += v;
                let v = level(&mut rest[c], v);
                h.peak[c] = h.peak[c].max(v.abs());
                h.power[c] += (v as f64) * (v as f64);
                m += (v as f64) * (v as f64);
                if c < 2 {
                    two[c] = v as f64;
                }
                flat[c % 2] += v;
                n[c % 2] += 1.0;
            }
            if ch > 1 {
                let [a, b] = two;
                ll += a * a;
                rr += b * b;
                lr += a * b;
            }
            for (l, f) in fed.iter_mut().enumerate() {
                f.push(lane[l] / n[l]);
            }
            let one = if lanes == 2 { (flat[0] / n[0] + flat[1] / n[1]) * 0.5 } else { flat[0] };
            sq += m / ch as f64;
            let l = lows.iter_mut().fold(one, |v, b| b.step(v)) as f64;
            let t = highs.iter_mut().fold(one, |v, b| b.step(v)) as f64;
            lsq += l * l;
            hsq += t * t;
            seen += 1;
            k += 1;
            if k == step {
                for (v, s) in [(&mut h.loud, &mut sq), (&mut h.low, &mut lsq), (&mut h.fast, &mut hsq)] {
                    v.push(db(*s / step as f64) as f32);
                    *s = 0.0;
                }
                k = 0;
            }
        }
        if fed[0].len() >= 1 << 17 {
            push(&fed, false, &mut h);
            fed.iter_mut().for_each(|f| f.clear());
        }
        seen < end
    })?;
    if halted {
        return Err("stopped".into());
    }
    push(&fed, true, &mut h);
    h.secs = seen as f64 / sr;
    h.power.iter_mut().for_each(|p| *p /= seen.max(1) as f64);
    h.alike = (ch > 1 && ll > 0.0 && rr > 0.0).then(|| lr / (ll * rr).sqrt());
    let long = long as f64 / sr;
    h.tones.iter_mut().for_each(|t| {
        // (what is left over at the end is not looked at when it is shorter than half a window)
        t.to = if t.to + long * 0.6 >= h.secs { h.secs } else { t.to };
        t.from += look.from;
        t.to += look.from;
    });
    Ok(Some(h))
}

/// below this a stretch counts as silent (dB)
pub const SILENT: f64 = -60.0;

impl Heard {
    /// the loudness between two moments (seconds from the start of the file), as a mean of the power
    pub fn level(&self, a: f64, b: f64) -> f64 {
        let i = |t: f64| (((t - self.from) / self.step).round().max(0.0) as usize).min(self.loud.len());
        let v = &self.loud[i(a)..i(b).max((i(a) + 1).min(self.loud.len()))];
        if v.is_empty() { -120.0 } else { db(v.iter().map(|x| 10f64.powf(*x as f64 / 10.0)).sum::<f64>() / v.len() as f64) }
    }
    pub fn mean_level(&self) -> f64 {
        self.level(self.from, self.from + self.secs)
    }
    /// loudness in steps of about 50 ms (what an ear takes for one moment): (time, dB)
    fn smooth(&self) -> Vec<(f64, f64)> {
        let k = ((0.05 / self.step).round() as usize).max(1);
        let v = |c: &[f32]| db(c.iter().map(|x| 10f64.powf(*x as f64 / 10.0)).sum::<f64>() / c.len() as f64);
        self.loud.chunks(k).enumerate().map(|(i, c)| (self.from + (i * k) as f64 * self.step, v(c))).collect()
    }
    pub fn loudest(&self) -> (f64, f64) {
        self.smooth().into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((self.from, -120.0))
    }
    /// under which level a stretch is called quiet here: silence, or far below what is loud in this sound
    pub fn quiet_under(&self) -> f64 {
        let mut v: Vec<f64> = self.smooth().into_iter().map(|x| x.1).collect();
        SILENT.max(share(&mut v, 0.95) - 45.0)
    }
    /// quiet stretches of at least `long` seconds
    pub fn quiet(&self, long: f64) -> Vec<(f64, f64)> {
        let under = self.quiet_under() as f32;
        // (a swing of a low tone goes through nothing: a step counts with its neighbours)
        let k = ((0.02 / self.step).round() as usize).max(1);
        let mut out: Vec<(f64, f64)> = vec![];
        let mut since = None;
        for i in 0..=self.loud.len() {
            let q = i < self.loud.len() && self.loud[i.saturating_sub(k / 2)..(i + k / 2 + 1).min(self.loud.len())].iter().all(|x| *x < under);
            match (q, since) {
                (true, None) => since = Some(i),
                (false, Some(s)) => {
                    let e = if i >= self.loud.len() { self.from + self.secs } else { self.from + (i + k / 2) as f64 * self.step };
                    let s = self.from + if s == 0 { 0.0 } else { s.saturating_sub(k / 2) as f64 * self.step };
                    if e - s >= long {
                        out.push((s, e));
                    }
                    since = None;
                }
                _ => {}
            }
        }
        out
    }

    /// sudden beginnings: louder than anything in the 50 ms before, all together or in the high frequencies alone (a click over
    /// a hum)
    pub fn events(&self) -> Vec<Event> {
        let back = ((0.05 / self.step).round() as usize).max(2);
        let loud = self.loudest().1;
        let floor = SILENT.max(loud - 45.0) as f32;
        let rise = |v: &[f32], i: usize, floor: f32| -> f32 {
            if v[i] < floor {
                return 0.0;
            }
            v[i] - v[i.saturating_sub(back)..i].iter().copied().fold(-90.0, f32::max)
        };
        let n = self.loud.len();
        let r: Vec<f32> = (0..n).map(|i| if i < 2 { 0.0 } else { rise(&self.loud, i, floor).max(rise(&self.fast, i, floor + 3.0)) }).collect();
        let mut out: Vec<(usize, f32)> = vec![];
        let mut i = 0;
        while i < n {
            if r[i] < 9.0 {
                i += 1;
                continue;
            }
            // the steepest place within the next 30 ms is this event's; it began where the rise did
            let e = (i + ((0.03 / self.step) as usize).max(1)).min(n);
            let most = r[i..e].iter().copied().fold(0.0, f32::max);
            if out.last().is_none_or(|l| (i - l.0) as f64 * self.step >= 0.06) {
                out.push((i, most));
            }
            i = e;
        }
        let ends = |i: usize, next: usize| -> Option<f64> {
            let hold = ((0.02 / self.step) as usize).max(1);
            let top = self.loud[i..(i + hold * 2).min(n)].iter().copied().fold(-120.0, f32::max);
            (i + hold..next.min(n)).find(|&k| self.loud[k..(k + hold).min(n)].iter().all(|x| *x < top - 20.0)).map(|k| (k - i) as f64 * self.step)
        };
        out.iter()
            .enumerate()
            .map(|(k, &(i, rise))| {
                let at = self.from + i as f64 * self.step;
                // (the moment that lies just after the beginning)
                let m = self.moments.get(((at - self.from + 0.012) / self.every).ceil() as usize).or(self.moments.last()).copied().unwrap_or_default();
                Event {
                    at,
                    rise: rise as f64,
                    db: self.loud[i..(i + back).min(n)].iter().copied().fold(-120.0, f32::max) as f64,
                    secs: ends(i, out.get(k + 1).map(|o| o.0).unwrap_or(n)),
                    hz: if m.pure > 0.5 { m.hz } else { m.mid } as f64,
                    pure: m.pure as f64,
                }
            })
            .collect()
    }

    /// clear pitches: (time, Hz), `tune_every` seconds apart, where one stays for at least three moments
    pub fn pitches(&self) -> Vec<(f64, f64)> {
        let v = &self.tune;
        let under = self.quiet_under();
        let same = |a: f32, b: f32| a > 0.0 && b > 0.0 && (a / b).log2().abs() < 0.12;
        (0..v.len())
            .filter(|&i| {
                let (l, r) = (i > 0 && same(v[i], v[i - 1]), i + 1 < v.len() && same(v[i], v[i + 1]));
                let (l2, r2) = (l && i > 1 && same(v[i - 1], v[i - 2]), r && i + 2 < v.len() && same(v[i + 1], v[i + 2]));
                (l && r) || l2 || r2
            })
            .map(|i| (self.from + i as f64 * self.tune_every, v[i] as f64))
            // (up there a hiss is alike to itself for a few turns: only a tone alone counts)
            .filter(|(t, f)| self.level(*t, t + 0.02) > under && (*f < 1500.0 || self.moments.get(((t - self.from) / self.every).round() as usize).is_some_and(|m| m.pure > 0.6)))
            .collect()
    }

    /// the beat: for the whole of a short sound, for pieces of a long one
    pub fn beats(&self) -> Vec<Beat> {
        let k = ((0.01 / self.step).round() as usize).max(1);
        let dt = k as f64 * self.step;
        // how much each hundredth of a second begins something: in all, below and above
        let mut o: Vec<f64> = vec![0.0; self.loud.len() / k];
        for v in [&self.loud, &self.low, &self.fast] {
            let l: Vec<f64> = v.chunks_exact(k).map(|c| db(c.iter().map(|x| 10f64.powf(*x as f64 / 10.0)).sum::<f64>() / k as f64).max(-65.0)).collect();
            for i in 3..l.len() {
                o[i] += (l[i] - l[i - 3..i].iter().copied().fold(-65.0, f64::max)).clamp(0.0, 25.0);
            }
        }
        let piece = ((30.0 / dt) as usize).min(o.len());
        if (o.len() as f64) * dt < 4.0 {
            return vec![];
        }
        let pieces = if o.len() < piece * 3 / 2 { 1 } else { (o.len() as f64 / piece as f64).round() as usize };
        let mut out: Vec<Beat> = vec![];
        for i in 0..pieces {
            let (a, b) = (o.len() * i / pieces, o.len() * (i + 1) / pieces);
            if let Some((bpm, clear)) = beat(&o[a..b], dt) {
                let (from, to) = (self.from + a as f64 * dt, self.from + b as f64 * dt);
                match out.last_mut().filter(|l| (l.to - from).abs() < dt * 2.0 && (l.bpm / bpm).log2().abs() < 0.03) {
                    Some(l) => {
                        let (x, y) = (l.to - l.from, to - from);
                        l.bpm = (l.bpm * x + bpm * y) / (x + y);
                        l.clear = l.clear.min(clear);
                        l.to = to;
                    }
                    None => out.push(Beat { from, to, bpm, clear }),
                }
            }
        }
        out
    }

    /// the strongest frequencies that stand out of a line of power, strongest first: (Hz, dB). `hz`: from one place to the next;
    /// `windows`: of how many it is the mean; `band`: what was asked for (a filter is no wall: some of what lies beside it gets through)
    pub fn stand_out(p: &[f32], hz: f64, windows: usize, pad: usize, most: usize, band: Option<(f64, f64)>) -> Vec<(f64, f64)> {
        // (the mean of few windows is rough: noise has hills of its own there)
        let over = if windows < 4 { 13.0 } else if windows < 16 { 10.0 } else { 7.0 };
        let (from, to) = band.map(|b| (b.0.max(20.0), b.1)).unwrap_or((20.0, f64::MAX));
        let mut l: Vec<(f64, f64)> = hills(p, over, pad).into_iter().map(|h| (h.0 * hz, h.1)).filter(|h| (from..=to).contains(&h.0)).collect();
        l.sort_by(|a, b| b.1.total_cmp(&a.1));
        // (two that would be told with the same number are one)
        let mut told: Vec<f64> = vec![];
        l.retain(|x| { let new = told.iter().all(|f| (f / x.0 - 1.0).abs() > 0.006); if new { told.push(x.0) } new });
        let best = l.first().map(|x| x.1).unwrap_or(0.0);
        l.retain(|x| x.1 > best - 40.0 && x.1 > -80.0);
        l.truncate(most);
        l
    }
    /// between which frequencies nearly all of the power lies (a twentieth on each side left out)
    pub fn spread(&self) -> Option<(f64, f64)> {
        let all: f64 = self.whole.iter().skip(1).sum();
        if all < 1e-11 {
            return None;
        }
        let mut s = 0.0;
        let mut at = [None; 2];
        for (k, x) in self.whole.iter().enumerate().skip(1) {
            s += x;
            for (a, q) in at.iter_mut().zip([0.05, 0.95]) {
                if a.is_none() && s >= all * q {
                    *a = Some(k as f64 * self.whole_hz);
                }
            }
        }
        Some((at[0]?, at[1]?))
    }
    /// how loud each part of the frequencies is, between these borders (dB)
    pub fn bands(&self, edges: &[f64]) -> Vec<f64> {
        // (a tone is spread over a hill, which adds up to one and a half times its height)
        edges.windows(2).map(|e| db(self.whole.iter().enumerate().skip(1).filter(|(k, _)| (e[0]..e[1]).contains(&(*k as f64 * self.whole_hz))).map(|x| x.1).sum::<f64>() / 1.5 / self.pad.0 as f64)).collect()
    }
    /// tones that stand still, the same frequency put together: (Hz, dB, share of the time, from, to), the longest first
    pub fn steady(&self) -> Vec<(f64, f64, f64, f64, f64)> {
        let mut l: Vec<&Tone> = self.tones.iter().filter(|t| t.secs >= (self.secs * 0.05).min(2.0).max(self.secs.min(0.4) * 0.5)).collect();
        l.sort_by(|a, b| b.secs.total_cmp(&a.secs));
        let mut out: Vec<(f64, f64, f64, f64, f64)> = vec![];
        for t in l {
            match out.iter_mut().find(|o| (o.0 - t.hz).abs() < (t.hz * 0.006).max(self.whole_hz)) {
                Some(o) => {
                    o.2 += t.secs;
                    o.1 = o.1.max(t.db);
                    o.3 = o.3.min(t.from);
                    o.4 = o.4.max(t.to);
                }
                None => out.push((t.hz, t.db, t.secs, t.from, t.to)),
            }
        }
        out.iter_mut().for_each(|o| o.2 = (o.2 / self.secs.max(1e-9)).min(1.0));
        out.sort_by(|a, b| (b.2 * 40.0 + b.1).total_cmp(&(a.2 * 40.0 + a.1)));
        out
    }
}

/// the beat in a line of beginnings, `dt` seconds apart: beats a minute, and how regular they are. None: not clear
fn beat(o: &[f64], dt: f64) -> Option<(f64, f64)> {
    // (a tone that only goes on has beginnings of a tenth of a dB, by the way it is measured, and those are very regular)
    if o.iter().copied().fold(0.0, f64::max) < 1.5 {
        return None;
    }
    let mean = o.iter().sum::<f64>() / o.len().max(1) as f64;
    // (a beginning may be a hundredth early or late)
    let x: Vec<f64> = (0..o.len()).map(|i| (o[i] - mean) + 0.5 * (o[i.saturating_sub(1)] + o[(i + 1).min(o.len() - 1)] - 2.0 * mean)).collect();
    let far = ((6.2 / dt) as usize).min(x.len() * 2 / 3);
    let r: Vec<f64> = (0..far).map(|l| x[l..].iter().zip(&x).map(|(a, b)| a * b).sum::<f64>() / (x.len() - l) as f64).collect();
    if r.len() < 8 || r[0] <= 1e-6 {
        return None;
    }
    // (the best of a place and its neighbours: a beat rarely falls on whole hundredths)
    let v = |l: f64| -> f64 {
        let k = l.round() as usize;
        r[k.saturating_sub(1).min(r.len() - 1)..(k + 2).min(r.len())].iter().copied().fold(-1.0, f64::max) / r[0]
    };
    let score = |l: f64| -> f64 {
        let n = (1..=4).filter(|m| l * *m as f64 + 1.0 < r.len() as f64).count().max(1);
        (1..=n).map(|m| v(l * m as f64)).sum::<f64>() / n as f64
    };
    let bpm = |l: f64| 60.0 / (l * dt);
    let best = ((60.0 / 220.0 / dt) as usize..=((60.0 / 38.0 / dt) as usize).min(r.len().saturating_sub(2)))
        .filter(|&l| r[l] >= r[l - 1] && r[l] >= r[l + 1])
        .map(|l| (l as f64, score(l as f64)))
        .max_by(|a, b| {
            let w = |x: &(f64, f64)| x.1 * (-0.5 * ((bpm(x.0) / 115.0).log2() / 1.1).powi(2)).exp();
            w(a).total_cmp(&w(b))
        })?;
    if best.1 < 0.3 {
        return None;
    }
    // (every beat alike: then the quicker count is the one that is heard)
    let half = (best.0 as usize / 2).saturating_sub(1).max(1)..=(best.0 as usize / 2 + 1).min(r.len() - 1);
    let half = half.map(|l| (l as f64, score(l as f64))).max_by(|a, b| a.1.total_cmp(&b.1)).filter(|h| h.1 > best.1 * 0.85 && bpm(h.0) < 225.0);
    let best = half.unwrap_or(best);
    // several beats later the same place is known more exactly
    let mut l = best.0;
    for m in 1..=8usize {
        let k = (l * m as f64).round() as usize;
        if k + 3 >= r.len() || k < 3 {
            break;
        }
        let Some(t) = (k - 2..=k + 2).max_by(|a, b| r[*a].total_cmp(&r[*b])) else { break };
        let d = r[t - 1] - 2.0 * r[t] + r[t + 1];
        l = (t as f64 + if d < 0.0 { (0.5 * (r[t - 1] - r[t + 1]) / d).clamp(-0.5, 0.5) } else { 0.0 }) / m as f64;
    }
    Some((bpm(l), best.1.clamp(0.0, 1.0)))
}

// ------------------------------------------------------------------------------------------------ the picture

/// a picture with a small set of colours, and simple letters to label it
pub struct Paper {
    pub w: usize,
    pub h: usize,
    px: Vec<u8>,
}
const STEPS: u8 = 240;
const INK: u8 = 250;
const GREY: u8 = 251;
const BACK: u8 = 252;
const BAR: u8 = 253;
/// 5 x 7 points a letter, a row after the other
const LETTERS: &[(char, [u8; 7])] = &[
    ('0', [14, 17, 19, 21, 25, 17, 14]), ('1', [4, 12, 4, 4, 4, 4, 14]), ('2', [14, 17, 1, 2, 4, 8, 31]), ('3', [31, 2, 4, 2, 1, 17, 14]), ('4', [2, 6, 10, 18, 31, 2, 2]),
    ('5', [31, 16, 30, 1, 1, 17, 14]), ('6', [6, 8, 16, 30, 17, 17, 14]), ('7', [31, 1, 2, 4, 8, 8, 8]), ('8', [14, 17, 17, 14, 17, 17, 14]), ('9', [14, 17, 17, 15, 1, 2, 12]),
    ('A', [14, 17, 17, 17, 31, 17, 17]), ('B', [30, 17, 17, 30, 17, 17, 30]), ('C', [14, 17, 16, 16, 16, 17, 14]), ('D', [28, 18, 17, 17, 17, 18, 28]), ('E', [31, 16, 16, 30, 16, 16, 31]),
    ('F', [31, 16, 16, 30, 16, 16, 16]), ('G', [14, 17, 16, 23, 17, 17, 15]), ('H', [17, 17, 17, 31, 17, 17, 17]), ('I', [14, 4, 4, 4, 4, 4, 14]), ('J', [7, 2, 2, 2, 2, 18, 12]),
    ('K', [17, 18, 20, 24, 20, 18, 17]), ('L', [16, 16, 16, 16, 16, 16, 31]), ('M', [17, 27, 21, 21, 17, 17, 17]), ('N', [17, 17, 25, 21, 19, 17, 17]), ('O', [14, 17, 17, 17, 17, 17, 14]),
    ('P', [30, 17, 17, 30, 16, 16, 16]), ('Q', [14, 17, 17, 17, 21, 18, 13]), ('R', [30, 17, 17, 30, 20, 18, 17]), ('S', [15, 16, 16, 14, 1, 1, 30]), ('T', [31, 4, 4, 4, 4, 4, 4]),
    ('U', [17, 17, 17, 17, 17, 17, 14]), ('V', [17, 17, 17, 17, 17, 10, 4]), ('W', [17, 17, 17, 21, 21, 21, 10]), ('X', [17, 17, 10, 4, 10, 17, 17]), ('Y', [17, 17, 17, 10, 4, 4, 4]),
    ('Z', [31, 1, 2, 4, 8, 16, 31]), ('.', [0, 0, 0, 0, 0, 12, 12]), (',', [0, 0, 0, 0, 12, 4, 8]), (':', [0, 12, 12, 0, 12, 12, 0]), ('-', [0, 0, 0, 31, 0, 0, 0]), ('+', [0, 4, 4, 31, 4, 4, 0]),
    ('(', [2, 4, 8, 8, 8, 4, 2]), (')', [8, 4, 2, 2, 2, 4, 8]), ('/', [0, 1, 2, 4, 8, 16, 0]), ('=', [0, 0, 31, 0, 31, 0, 0]), ('%', [24, 25, 2, 4, 8, 19, 3]),
];
impl Paper {
    pub fn new(w: usize, h: usize) -> Paper {
        Paper { w, h, px: vec![BACK; w * h] }
    }
    fn dot(&mut self, x: usize, y: usize, c: u8) {
        if x < self.w && y < self.h {
            self.px[y * self.w + x] = c;
        }
    }
    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, c: u8) {
        (y..y + h).for_each(|y| (x..x + w).for_each(|x| self.dot(x, y, c)));
    }
    /// letters twice their size, 12 points from one to the next
    pub fn text(&mut self, x: usize, y: usize, t: &str) {
        for (i, ch) in t.to_uppercase().chars().enumerate() {
            let Some((_, rows)) = LETTERS.iter().find(|l| l.0 == ch) else { continue };
            for (r, bits) in rows.iter().enumerate() {
                for b in 0..5 {
                    if bits >> (4 - b) & 1 == 1 {
                        self.fill(x + i * 12 + b * 2, y + r * 2, 2, 2, INK);
                    }
                }
            }
        }
    }
    fn right(&mut self, x: usize, y: usize, t: &str) {
        self.text(x.saturating_sub(t.chars().count() * 12), y, t);
    }
    /// as a PNG
    pub fn png(&self) -> Result<Vec<u8>, String> {
        // from black over violet and orange to light yellow: brighter is louder, also for eyes that see no colours
        const RAMP: [[f64; 3]; 7] = [[0.0, 0.0, 4.0], [40.0, 11.0, 84.0], [101.0, 21.0, 110.0], [159.0, 42.0, 99.0], [212.0, 72.0, 66.0], [245.0, 125.0, 21.0], [252.0, 240.0, 150.0]];
        let mut pal = vec![0u8; 256 * 3];
        for i in 0..STEPS as usize {
            let f = i as f64 / (STEPS as f64 - 1.0) * 6.0;
            let k = (f as usize).min(5);
            (0..3).for_each(|c| pal[i * 3 + c] = (RAMP[k][c] + (RAMP[k + 1][c] - RAMP[k][c]) * (f - k as f64)).round() as u8);
        }
        for (i, c) in [(INK, [20, 20, 20]), (GREY, [150, 150, 150]), (BACK, [255, 255, 255]), (BAR, [40, 90, 160])] {
            pal[i as usize * 3..i as usize * 3 + 3].copy_from_slice(&c);
        }
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
        e.set_color(png::ColorType::Indexed);
        e.set_depth(png::BitDepth::Eight);
        e.set_palette(pal);
        e.write_header().and_then(|mut w| w.write_image_data(&self.px)).map_err(|e| format!("the picture could not be made: {}", e))?;
        Ok(out)
    }
}

/// a whole step of a clock (0.05 s, 2 s, 15 s, 5 min) that goes into `long` seconds at most `most` times
pub fn clock_step(long: f64, most: usize) -> f64 {
    const S: [f64; 25] = [0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1200.0, 1800.0, 3600.0, 7200.0, 14400.0, 43200.0];
    S.into_iter().find(|s| long / s <= most as f64 + 0.02).unwrap_or(long / most as f64)
}
/// where the marks of an axis go, `most` steps at most
pub fn marks(a: f64, b: f64, most: usize) -> (f64, Vec<f64>) {
    let step = clock_step(b - a, most);
    let first = (a / step - 1e-6).ceil() as i64;
    (step, (first..).map(|i| i as f64 * step).take_while(|t| *t <= b + step * 1e-6).collect())
}
/// "1:05.25", with as many places behind the point as a step needs
pub fn time(t: f64, step: f64) -> String {
    let places = if step >= 0.999 { 0 } else if step >= 0.0999 { 1 } else if step >= 0.00999 { 2 } else { 3 };
    let k = 10i64.pow(places);
    let n = (t.max(0.0) * k as f64).round() as i64;
    let (s, f) = (n / k, n % k);
    let tail = if places > 0 { format!(".{:0w$}", f, w = places as usize) } else { String::new() };
    if s >= 3600 { format!("{}:{:02}:{:02}{}", s / 3600, s / 60 % 60, s % 60, tail) } else { format!("{}:{:02}{}", s / 60, s % 60, tail) }
}
/// "440 Hz", "3.2 kHz"
pub fn hz(f: f64) -> String {
    if f >= 9995.0 { format!("{:.1} kHz", f / 1000.0) } else if f >= 1000.0 { format!("{:.2} kHz", f / 1000.0) } else if f >= 99.95 { format!("{:.0} Hz", f) } else { format!("{:.1} Hz", f) }
}

const LEFT: usize = 96;
const RIGHT: usize = 84;
const HEAD: usize = 26;
const STRIP: usize = 70;
/// between the loudness and the frequencies: room for the last mark of the one and the first of the other
const GAP: usize = 18;
const FOOT: usize = 34;
/// one or two sounds as a picture, one under the other on the same scale: above the loudness, below which frequencies there are when
pub fn draw(l: &[(&Heard, String)]) -> Result<Vec<u8>, String> {
    let all: Vec<&Cols> = l.iter().filter_map(|(h, _)| h.grid.as_ref()).collect();
    let (Some(g), true) = (all.first(), all.len() == l.len()) else { return Err("there is nothing to draw".into()) };
    let (pw, ph) = (g.n.len(), g.rows);
    let one = HEAD + STRIP + GAP + ph + FOOT;
    let mut p = Paper::new(LEFT + pw + RIGHT, one * l.len());
    let most = all.iter().flat_map(|g| (0..g.n.len()).filter_map(|i| g.mean(i))).flat_map(|c| c.into_iter()).fold(1e-12f32, f32::max);
    let hi_db = db(most as f64).max(-70.0).ceil();
    let lo_db = hi_db - 72.0;
    for (i, ((h, title), g)) in l.iter().zip(&all).enumerate() {
        let y0 = one * i;
        // (a sound that ended before its file said so does not fill the picture)
        let secs = g.wide * pw as f64 / h.what.sr as f64;
        p.text(LEFT, y0 + 6, title);
        // loudness, -80 to 0 dB
        let (sy, gy) = (y0 + HEAD, y0 + HEAD + STRIP + GAP);
        for x in 0..pw {
            let t = h.from + x as f64 * secs / pw as f64;
            if t > h.from + h.secs {
                break;
            }
            let v = ((h.level(t, t + (secs / pw as f64).max(h.step)) + 80.0) / 80.0).clamp(0.0, 1.0);
            let k = (v * STRIP as f64).round() as usize;
            p.fill(LEFT + x, sy + STRIP - k, 1, k, BAR);
        }
        for (d, t) in [(0usize, "0 DB"), (STRIP / 2, "-40"), (STRIP - 1, "-80")] {
            p.fill(LEFT - 6, sy + d, 6, 1, INK);
            p.right(LEFT - 8, (sy + d).saturating_sub(if d == 0 { 0 } else { 7 }), t);
        }
        let mut last = None;
        for x in 0..pw {
            if h.from + x as f64 * secs / pw as f64 > h.from + h.secs {
                break;
            }
            // (between two windows the one before stays)
            last = g.mean(x).or(last);
            let Some(c) = &last else { continue };
            for (k, v) in c.iter().enumerate() {
                let v = ((db(*v as f64) - lo_db) / (hi_db - lo_db)).clamp(0.0, 1.0);
                p.dot(LEFT + x, gy + ph - 1 - k, (v * (STEPS as f64 - 1.0)).round() as u8);
            }
        }
        // the axis of the frequencies
        let (lo, hi) = span(h.band, h.what.sr);
        let log = hi / lo.max(1.0) >= 8.0;
        let l: Vec<f64> = if log { [20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0].into_iter().filter(|f| (lo..=hi).contains(f)).collect() } else { plain(lo, hi, 9) };
        for f in l {
            let v = if log { (f / lo.max(1.0)).ln() / (hi / lo.max(1.0)).ln() } else { (f - lo) / (hi - lo) };
            let y = gy + ph - 1 - ((v * (ph - 1) as f64).round() as usize).min(ph - 1);
            p.fill(LEFT - 6, y, 6, 1, INK);
            (0..pw).step_by(8).for_each(|x| p.dot(LEFT + x, y, GREY));
            let t = if f >= 1000.0 { format!("{}K", crate::util::js_num(&serde_json::Number::from_f64((f / 10.0).round() / 100.0).unwrap_or(0.into()))) } else { format!("{:.0}", f) };
            p.right(LEFT - 8, y.saturating_sub(7), &t);
        }
        p.text(4, gy.saturating_sub(4), "HZ");
        // the axis of time
        let (step, t) = marks(h.from, h.from + secs, 10);
        for t in t {
            let x = LEFT + (((t - h.from) / secs * pw as f64).round() as usize).min(pw - 1);
            p.fill(x, gy + ph, 1, 6, INK);
            (0..ph).step_by(8).for_each(|y| p.dot(x, gy + y, GREY));
            let s = time(t, step);
            p.text(x.saturating_sub(s.len() * 6), gy + ph + 10, &s);
        }
        // what a colour means
        let sx = LEFT + pw + 10;
        for y in 0..ph {
            p.fill(sx, gy + ph - 1 - y, 12, 1, (y * (STEPS as usize - 1) / (ph - 1)) as u8);
        }
        for k in 0..=3 {
            let y = gy + (ph - 1) * k / 3;
            p.text(sx + 16, y.saturating_sub(7).max(gy), &format!("{:.0}", hi_db - 24.0 * k as f64));
        }
        p.text(sx + 16, gy.saturating_sub(18), "DB");
    }
    p.png()
}
/// marks for a plain axis of frequencies
fn plain(a: f64, b: f64, most: usize) -> Vec<f64> {
    let raw = (b - a) / most as f64;
    let e = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * e).find(|s| *s >= raw).unwrap_or(e * 10.0);
    let first = (a / step - 1e-6).ceil() as i64;
    (first..).map(|i| i as f64 * step).take_while(|f| *f <= b + step * 1e-6).collect()
}
pub const PIC: (usize, usize) = (1000, 420);

/// the note nearest to a frequency ("A4"), where that says something
pub fn note(f: f64) -> Option<String> {
    if !(27.0..=4500.0).contains(&f) {
        return None;
    }
    let n = 69.0 + 12.0 * (f / 440.0).log2();
    let k = n.round();
    ((n - k).abs() < 0.35).then(|| format!("{}{}", ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][k as usize % 12], k as i64 / 12 - 1))
}

/// made-up sounds whose truth is known, for the tests here and in the self-test
pub mod made {
    use super::PI;
    use std::path::Path;
    pub const SR: u32 = 44_100;
    /// a sound of `secs` seconds from a formula of the time
    pub fn of(secs: f64, f: impl Fn(f64) -> f64) -> Vec<f32> {
        (0..(secs * SR as f64) as usize).map(|i| f(i as f64 / SR as f64) as f32).collect()
    }
    pub fn sine(hz: f64, t: f64) -> f64 {
        (2.0 * PI * hz * t).sin()
    }
    /// the same noise every time, -1 to 1
    pub fn noise(n: usize, seed: u64) -> Vec<f32> {
        let mut s = seed | 1;
        (0..n).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; (s >> 40) as f32 / 8_388_608.0 - 1.0 }).collect()
    }
    /// a short knock (noise that is gone after a few hundredths of a second) at each of these times
    pub fn knocks(secs: f64, at: &[f64], loud: f32) -> Vec<f32> {
        let mut x = vec![0f32; (secs * SR as f64) as usize];
        let k = noise((0.03 * SR as f64) as usize, 7);
        for t in at {
            let i = (t * SR as f64).round() as usize;
            x.iter_mut().skip(i).zip(&k).enumerate().for_each(|(n, (x, k))| *x += loud * k * (-(n as f32) / (0.004 * SR as f32)).exp());
        }
        x
    }
    pub fn mix(a: &[f32], b: &[f32]) -> Vec<f32> {
        a.iter().zip(b).map(|(a, b)| a + b).collect()
    }
    /// as a WAV file with 16 bits a sample; `x`: one line of samples for each channel
    pub fn save(p: &Path, x: &[&[f32]]) {
        save_at(p, x, SR);
    }
    pub fn save_at(p: &Path, x: &[&[f32]], sr: u32) {
        let (ch, n) = (x.len(), x[0].len());
        let bytes = (n * ch * 2) as u32;
        let mut b = Vec::with_capacity(44 + bytes as usize);
        b.extend(b"RIFF");
        b.extend((36 + bytes).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend((ch as u16).to_le_bytes());
        b.extend(sr.to_le_bytes());
        b.extend((sr * ch as u32 * 2).to_le_bytes());
        b.extend((ch as u16 * 2).to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend(bytes.to_le_bytes());
        for i in 0..n {
            for c in x {
                b.extend(((c[i].clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
            }
        }
        std::fs::write(p, b).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::made::*;
    use super::*;
    fn hear_of(name: &str, x: &[&[f32]], look: Look) -> Heard {
        let p = std::env::temp_dir().join(format!("od-sp-{}-{}.wav", name, crate::util::rand_hex(4)));
        save(&p, x);
        let h = hear(&p, &look, &|| false);
        let _ = std::fs::remove_file(&p);
        h.unwrap().unwrap()
    }
    fn whole() -> Look {
        Look { rows: 16, ..Look::default() }
    }
    fn mains_of(h: &Heard) -> Vec<(f64, f64)> {
        let l: Vec<f32> = h.whole.iter().map(|x| *x as f32).collect();
        Heard::stand_out(&l, h.whole_hz, h.windows, h.pad.0, 8, h.band)
    }
    #[test]
    fn the_transform_is_right() {
        let n = 256;
        let x = noise(n, 3);
        let (mut re, mut im) = (x.clone(), noise(n, 4));
        let im0 = im.clone();
        Fft::new(n).run(&mut re, &mut im);
        for k in [0, 1, 17, 128, 255] {
            let (mut a, mut b) = (0f64, 0f64);
            for i in 0..n {
                let w = -2.0 * PI * (k * i) as f64 / n as f64;
                a += x[i] as f64 * w.cos() - im0[i] as f64 * w.sin();
                b += x[i] as f64 * w.sin() + im0[i] as f64 * w.cos();
            }
            assert!((a - re[k] as f64).abs() < 1e-3 && (b - im[k] as f64).abs() < 1e-3, "{}: {} {} / {} {}", k, a, b, re[k], im[k]);
        }
    }
    #[test]
    fn a_tone_and_two() {
        let x = of(3.0, |t| 0.1 * 2f64.sqrt() * sine(440.0, t));
        let h = hear_of("tone", &[&x], whole());
        assert!((h.mean_level() + 20.0).abs() < 0.1, "{}", h.mean_level());
        let m = mains_of(&h);
        assert!(m.len() == 1 && (m[0].0 - 440.0).abs() < 0.2 && (m[0].1 + 20.0).abs() < 0.3, "{:?}", m);
        let s = h.steady();
        assert!(s.len() == 1 && (s[0].0 - 440.0).abs() < 0.2 && s[0].2 > 0.95, "{:?}", s);
        let p = h.pitches();
        assert!(p.len() as f64 * h.tune_every > 2.7 && p.iter().all(|x| (x.1 - 440.0).abs() < 2.0), "{:?}", p.iter().map(|x| x.1 as i32).collect::<Vec<_>>());
        assert!(h.events().is_empty() && h.quiet(0.2).is_empty() && h.clips == 0 && h.beats().is_empty(), "{:?} {:?}", h.events(), h.quiet(0.2));
        assert!((h.secs - 3.0).abs() < 0.01 && (h.what.ch, h.what.sr) == (1, SR));
        // two tones 6 Hz apart, one 30 dB below the other further up
        let x = of(4.0, |t| 0.2 * sine(300.0, t) + 0.2 * sine(306.0, t) + 0.0063 * sine(5000.0, t));
        let m = mains_of(&hear_of("two", &[&x], whole()));
        // (a high tone has its own pitch, not the one an octave below)
        let p = hear_of("high", &[&of(1.0, |t| 0.2 * sine(3100.0, t))], whole()).pitches();
        assert!(p.len() > 10 && p.iter().all(|x| (x.1 / 3100.0 - 1.0).abs() < 0.03), "{:?}", p);
        let near = |f: f64| m.iter().any(|x| (x.0 - f).abs() < 0.5);
        assert!(m.len() == 3 && near(300.0) && near(306.0) && near(5000.0), "{:?}", m);
    }
    #[test]
    fn knocks_are_found_when_they_are() {
        let at = [0.5, 1.25, 1.4, 2.0, 3.3];
        for hum in [0.0, 0.05] {
            let x = mix(&knocks(4.0, &at, 0.5), &of(4.0, |t| hum * sine(100.0, t)));
            let h = hear_of("knocks", &[&x], whole());
            let e: Vec<f64> = h.events().iter().map(|e| e.at).collect();
            assert!(e.len() == at.len() && e.iter().zip(&at).all(|(a, b)| (a - b).abs() < 0.006), "hum {}: {:?}", hum, e);
            assert!(h.pitches().len() as f64 * h.tune_every > 3.0 || hum == 0.0);
        }
    }
    #[test]
    fn a_sweep_rises() {
        let x = of(4.0, |t| 0.3 * (2.0 * PI * 200.0 * 4.0 / 10f64.ln() * (10f64.powf(t / 4.0) - 1.0)).sin());
        let h = hear_of("sweep", &[&x], whole());
        let p = h.pitches();
        for (t, f) in &p {
            let true_f = 200.0 * 10f64.powf(t / 4.0);
            assert!((f / true_f - 1.0).abs() < 0.05, "{} {} {}", t, f, true_f);
        }
        assert!(p.len() as f64 * h.tune_every > 3.0, "{}", p.len());
        assert!(h.steady().is_empty() && h.events().is_empty(), "{:?} {:?}", h.steady(), h.events());
    }
    #[test]
    fn noise_and_silence_have_nothing_clear() {
        for seed in [1, 22, 333, 4444] {
            let x: Vec<f32> = noise(SR as usize * 12, seed * 7919).iter().map(|x| x * 0.2).collect();
            let h = hear_of("noise", &[&x], whole());
            assert!(mains_of(&h).is_empty() && h.steady().is_empty(), "{:?} {:?}", mains_of(&h), h.steady());
            assert!(h.pitches().is_empty() && h.beats().is_empty() && h.events().is_empty(), "{:?} {:?} {:?}", h.pitches(), h.beats(), h.events());
        }
        let h = hear_of("silence", &[&vec![0.0; SR as usize * 5]], whole());
        assert!(h.events().is_empty() && h.beats().is_empty() && h.pitches().is_empty() && h.steady().is_empty() && h.quiet(0.2).len() == 1);
        assert!(h.level(0.0, 5.0) < -100.0 && h.spread().is_none());
    }
    #[test]
    fn a_voice_a_chord_and_a_rumble() {
        // a voice of 120 Hz that goes up and down a little, with everything under 300 Hz cut away (a telephone)
        let x = of(3.0, |t| (3..20).map(|k| sine(120.0 * k as f64, t + 0.0012 * (2.0 * PI * 1.5 * t).sin()) / k as f64).sum::<f64>() * 0.2);
        let h = hear_of("voice", &[&x], whole());
        let p = h.pitches();
        assert!(p.len() as f64 * h.tune_every > 2.5 && p.iter().all(|x| (117.0..123.5).contains(&x.1)), "{} {:?}", p.len(), p.iter().map(|x| x.1 as i32).collect::<Vec<_>>());
        // three notes at once repeat themselves far below: that is no pitch
        let x = of(2.0, |t| 0.1 * (sine(523.25, t) + sine(659.26, t) + sine(880.0, t)));
        let p = hear_of("chord", &[&x], whole()).pitches();
        assert!(p.is_empty(), "{:?}", p);
        // a stretch out of a steady hum, with a filter: nothing begins there, and a knock outside the range is not in it
        let x = mix(&of(4.0, |t| 0.05 * sine(50.0, t)), &knocks(4.0, &[2.5], 0.8));
        for (from, to) in [(2.0, 3.0), (0.0, 1.0), (0.1, 1.5)] {
            let h = hear_of("part", &[&x], Look { from, to: Some(to), band: Some((30.0, 100.0)), ..whole() });
            assert!(h.events().is_empty() && db(h.peak[0] as f64 * h.peak[0] as f64) < -20.0 && (h.mean_level() + 29.0).abs() < 0.5, "{} {:?} {} {}", from, h.events(), h.peak[0], h.mean_level());
        }
        // a hum far below, with a little noise on it, has no high pitch
        let x = mix(&of(3.0, |t| 0.02 * sine(50.0, t)), &noise(SR as usize * 3, 3).iter().map(|x| x * 0.004).collect::<Vec<_>>());
        let p = hear_of("hum", &[&x], whole()).pitches();
        assert!(p.iter().all(|x| x.1 < 52.0), "{} {:?}", p.len(), p.iter().map(|x| x.1 as i32).take(20).collect::<Vec<_>>());
        // noise with hardly anything above 300 Hz (wind, a rumble)
        let (mut a, mut b) = (0f32, 0f32);
        let x: Vec<f32> = noise(SR as usize * 6, 5).iter().map(|n| { a += (n - a) * 0.04; b += (a - b) * 0.04; b * 1.5 }).collect();
        let h = hear_of("rumble", &[&x], whole());
        assert!(h.pitches().len() as f64 * h.tune_every < 0.3 && h.steady().is_empty() && h.beats().is_empty(), "{:?} {:?}", h.pitches(), h.steady());
    }
    #[test]
    fn hum_and_silence_between() {
        // a 50 Hz hum with its multiples under noise; a pause from 4 to 6 s
        let n = noise(SR as usize * 10, 99);
        let mut x = of(10.0, |t| if (4.0..6.0).contains(&t) { 0.0 } else { 0.02 * sine(50.0, t) + 0.01 * sine(100.0, t) + 0.008 * sine(150.0, t) });
        x.iter_mut().zip(&n).enumerate().for_each(|(i, (x, n))| if !(4 * SR as usize..6 * SR as usize).contains(&i) { *x += n * 0.01 });
        let h = hear_of("hum", &[&x], whole());
        let s = h.steady();
        for f in [50.0, 100.0, 150.0] {
            assert!(s.iter().any(|t| (t.0 - f).abs() < 0.3 && (0.6..0.9).contains(&t.2)), "{}: {:?}", f, s);
        }
        assert!(s.len() == 3, "{:?}", s);
        let q = h.quiet(0.2);
        assert!(q.len() == 1 && (q[0].0 - 4.0).abs() < 0.03 && (q[0].1 - 6.0).abs() < 0.03, "{:?}", q);
    }
    /// a tone and a chord that only go on have no beat; and a recording that lies beside the middle is as quiet as any other
    #[test]
    fn what_only_goes_on_and_what_lies_beside_the_middle() {
        for x in [of(12.0, |t| 0.3 * sine(440.0, t)), of(12.0, |t| 0.1 * (sine(261.63, t) + sine(329.63, t) + sine(392.0, t)))] {
            let b = hear_of("tone", &[&x], whole()).beats();
            assert!(b.is_empty(), "{:?}", b);
        }
        let x: Vec<f32> = knocks(8.0, &[1.0, 3.0, 5.0], 0.5).iter().map(|v| v + 0.02).collect();
        let h = hear_of("beside", &[&x], whole());
        assert!(h.quiet(0.5).len() == 4 && h.events().len() == 3, "{:?} {:?}", h.quiet(0.5), h.events());
        let part = hear_of("beside", &[&x], Look { from: 3.5, to: Some(4.5), ..whole() });
        assert!(part.level(3.5, 4.5) < SILENT, "{}", part.level(3.5, 4.5));
    }
    #[test]
    fn a_beat_and_no_beat() {
        for bpm in [72.0, 120.0, 133.0, 174.0] {
            let at: Vec<f64> = (0..).map(|i| 0.2 + i as f64 * 60.0 / bpm).take_while(|t| *t < 19.9).collect();
            let b = hear_of("beat", &[&knocks(20.0, &at, 0.4)], whole()).beats();
            assert!(b.len() == 1 && (b[0].bpm / bpm - 1.0).abs() < 0.01 && b[0].clear > 0.5, "{}: {:?}", bpm, b);
        }
        // knocks at any time
        for seed in 1..9u64 {
            let mut t = 0.3;
            let at: Vec<f64> = noise(60, seed * 977).iter().map(|r| { t += 0.15 + 0.45 * (*r as f64 + 1.0); t }).take_while(|t| *t < 19.5).collect();
            let b = hear_of("nobeat", &[&knocks(20.0, &at, 0.4)], whole()).beats();
            assert!(b.is_empty(), "{}: {:?}", seed, b);
        }
    }
    #[test]
    fn channels_and_clipping() {
        let a = of(2.0, |t| 0.25 * sine(500.0, t));
        let b: Vec<f32> = a.iter().map(|x| -x).collect();
        let h = hear_of("upside", &[&a, &b], whole());
        assert!(h.alike.unwrap() < -0.99 && (h.mean_level() - db(0.25 * 0.25 / 2.0)).abs() < 0.1, "{:?} {}", h.alike, h.mean_level());
        assert!(mains_of(&h).len() == 1 && h.clips == 0);
        let h = hear_of("left", &[&a, &vec![0.0; a.len()]], whole());
        assert!(h.power[1] == 0.0 && h.power[0] > 0.03 && h.alike.is_none());
        let loud = of(2.0, |t| 1.6 * sine(100.0, t) * if (1.0..1.5).contains(&t) { 1.0 } else { 0.3 });
        let h = hear_of("clip", &[&loud], whole());
        assert!(h.clips == 100 && (h.clip_at[0] - 1.0).abs() < 0.01, "{} {:?}", h.clips, h.clip_at);
    }
    #[test]
    fn a_closer_look() {
        // 300 Hz all the time, 3000 Hz only from 2.0 to 2.5 s
        let x = of(5.0, |t| 0.2 * sine(300.0, t) + if (2.0..2.5).contains(&t) { 0.02 * sine(3000.0, t) } else { 0.0 });
        let h = hear_of("part", &[&x], Look { from: 1.9, to: Some(2.6), band: Some((2000.0, 4000.0)), wide: 700, high: 200, rows: 7 });
        assert!((h.secs - 0.7).abs() < 0.001 && h.from == 1.9);
        let m = mains_of(&h);
        assert!(m.len() == 1 && (m[0].0 - 3000.0).abs() < 3.0, "{:?}", m);
        assert!(h.level(1.9, 1.98) < h.level(2.1, 2.4) - 20.0, "{} {}", h.level(1.9, 1.98), h.level(2.1, 2.4));
        assert!(h.level(2.1, 2.4) > db(0.0002) - 1.0 && h.level(2.1, 2.4) < db(0.0002) + 1.0, "{}", h.level(2.1, 2.4));
        // the picture: bright where the tone is, in time and in height
        let g = h.grid.as_ref().unwrap();
        let col = |t: f64| ((t - 1.9) / 0.7 * 700.0) as usize;
        let at = |t: f64| g.mean(col(t)).unwrap();
        let k = (0..200).max_by(|a, b| at(2.25)[*a].total_cmp(&at(2.25)[*b])).unwrap();
        assert!((row_hz(k as f64 + 0.5, 200, 2000.0, 4000.0) - 3000.0).abs() < 15.0, "{}", k);
        assert!(db(at(2.25)[k] as f64) > db(at(1.93)[k] as f64) + 25.0);
        let png = draw(&[(&h, "part".into())]).unwrap();
        let r = png::Decoder::new(std::io::Cursor::new(&png)).read_info().unwrap();
        assert!(r.info().width == (700 + LEFT + RIGHT) as u32 && r.info().width <= 2000 && r.info().palette.is_some());
    }
    #[test]
    fn clocks_and_marks() {
        assert_eq!((time(65.25, 0.01), time(3725.0, 1.0), time(0.005, 0.001), time(59.996, 0.01)), ("1:05.25".into(), "1:02:05".into(), "0:00.005".into(), "1:00.00".into()));
        assert_eq!(marks(0.0, 60.0, 10), (10.0, vec![0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0]));
        assert_eq!((note(440.0), note(261.6), note(452.0), note(9.0)), (Some("A4".into()), Some("C4".into()), None, None));
    }
}
