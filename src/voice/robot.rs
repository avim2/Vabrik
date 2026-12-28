// The robot voice: our own blended voice, sounded three times at once, four semitones apart, slowly and one word at a
// time. Everything here is measured on the robot's own lines of a reference clip:
// notes at 0, +4 and +8 semitones, the lowest at 75-85 Hz and the loudest; hardly any melody, sinking through the
// sentence; each note wavering a little on its own, so that they beat against each other; words standing apart; a dark
// tone (the table EQ below); dull, smeared consonants; a short ring after each word. No audio of the clip is used.
//
// How: pitch track -> a squeezed melody -> the voice's spectral envelope per 5 ms -> for every layer a train of pulses
// at that layer's note, each shaped by the envelope of its moment. Consonants are the voice's own, stacked too.
use super::fx::{frame_pitch, median, Biquad, OUT_SR};
use std::f32::consts::PI;

#[derive(Clone, Debug)]
pub struct Stack {
    /// the lowest layer's note (Hz)
    pub base: f32,
    /// how much of the voice's own melody survives, as steps between syllables (0 = one note for everything)
    pub contour: f32,
    /// (semitones above the base, loudness)
    pub layers: Vec<(f32, f32)>,
    pub formant_st: f32,
    pub drive: f32,
    pub tail: f32,
    /// how far (semitones) each layer strays on its own
    pub wander: f32,
    /// how much further down whatever is quieter than the words around it is pushed (0 = not)
    pub deep: f32,
    /// the longest stop between words (s); 0 = leave the pauses alone
    pub stop: f32,
    /// peaks and valleys of the vowels, 1 = as spoken
    pub sharp: f32,
    /// what is left of the speaking person: breath, glides, melody and swelling words. 1 = all, 0 = nothing
    pub human: f32,
    /// the metal body around the voice, 0 to 1.5
    pub metal: f32,
    /// how much the voice cuts through: crisp consonants, less boom, a bright edge that the metal does not blur (0 to 1)
    pub edge: f32,
}

/// the tone of the robot in the clip against our stacked voice, in thirds of an octave from 80 Hz (dB)
const TONE: [f32; 20] = [-6.9, -1.2, 4.3, -0.8, -0.5, -3.1, 0.8, 3.1, 1.4, 3.5, 6.5, 1.4, 3.9, 4.6, 8.3, 8.0, 10.5, 15.4, 10.5, 5.9];

const HOP: usize = 240; // 5 ms at 48 kHz
const N: usize = 4096;
const W: usize = 2048;

// ---------------------------------------------------------------- a small FFT (radix 2, one size)
struct Fft {
    tw: Vec<(f32, f32)>,
    rev: Vec<u32>,
}
impl Fft {
    fn new() -> Fft {
        let bits = N.trailing_zeros();
        Fft {
            tw: (0..N / 2).map(|k| { let a = -2.0 * std::f64::consts::PI * k as f64 / N as f64; (a.cos() as f32, a.sin() as f32) }).collect(),
            rev: (0..N as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect(),
        }
    }
    /// in place; `inv` leaves out the 1/N
    fn run(&self, re: &mut [f32], im: &mut [f32], inv: bool) {
        for i in 0..N {
            let j = self.rev[i] as usize;
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= N {
            let (h, st) = (len / 2, N / len);
            for a in (0..N).step_by(len) {
                for k in 0..h {
                    let (c, mut s) = self.tw[k * st];
                    if inv {
                        s = -s;
                    }
                    let (i, j) = (a + k, a + k + h);
                    let (xr, xi) = (re[j] * c - im[j] * s, re[j] * s + im[j] * c);
                    re[j] = re[i] - xr;
                    im[j] = im[i] - xi;
                    re[i] += xr;
                    im[i] += xi;
                }
            }
            len *= 2;
        }
    }
}

/// a small repeatable noise source (the same sentence always sounds the same)
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        // the sum of three uniform numbers: close enough to a bell curve
        let mut s = 0.0;
        for _ in 0..3 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 17;
            self.0 ^= self.0 << 5;
            s += self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0;
        }
        s
    }
}

fn runs(v: &[bool], want: bool) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut i = 0;
    while i < v.len() {
        if v[i] == want {
            let a = i;
            while i < v.len() && v[i] == want {
                i += 1;
            }
            out.push((a, i));
        } else {
            i += 1;
        }
    }
    out
}

/// for every 5 ms: voicing, the pitch as spoken, the note of the lowest layer, and how far to push it down
pub fn notes(x: &[f32], p: &Stack) -> (Vec<bool>, Vec<f32>, Vec<f32>, Vec<f32>) {
    let sr = OUT_SR as f32;
    let n = x.len() / HOP + 1;
    let mut f0 = vec![0f32; n];
    let mut lev = vec![0f32; n];
    // the tracker needs no more than 12 kHz: every 4th sample after a low-pass
    let (mut l1, mut l2) = (Biquad::lowpass(sr, 3000.0, 0.54), Biquad::lowpass(sr, 3000.0, 1.3));
    let low: Vec<f32> = x.iter().map(|s| l2.run(l1.run(*s))).step_by(4).collect();
    let (hop4, half) = (HOP / 4, 240usize);
    for i in 0..n {
        let c = i * hop4;
        let mut fr = [0f32; 480];
        for (k, s) in fr.iter_mut().enumerate() {
            let j = c as i64 + k as i64 - half as i64;
            if j >= 0 && (j as usize) < low.len() {
                *s = low[j as usize];
            }
        }
        lev[i] = (fr.iter().map(|v| v * v).sum::<f32>() / fr.len() as f32).sqrt();
        f0[i] = frame_pitch(&fr, sr / 4.0, 70.0, 330.0).unwrap_or(0.0);
    }
    let top = lev.iter().cloned().fold(0f32, f32::max);
    let mut v: Vec<bool> = (0..n).map(|i| f0[i] > 0.0 && lev[i] > top * 0.03).collect();
    for (a, b) in runs(&v, false) {
        if b - a < 4 && a > 0 && b < n {
            v[a..b].fill(true);
        }
    }
    for (a, b) in runs(&v, true) {
        if b - a < 5 {
            v[a..b].fill(false);
        }
    }
    let mut all: Vec<f32> = (0..n).filter(|i| v[*i] && f0[*i] > 0.0).map(|i| f0[i]).collect();
    let med = median(&mut all).max(1.0);
    // the voice's own melody, squeezed: mostly one note per word, sinking by two semitones over the sentence
    let mut st = vec![0f32; n];
    for (a, b) in runs(&v, true) {
        let raw: Vec<f32> = f0[a..b].iter().map(|f| if *f > 0.0 { (12.0 * (f / med).log2()).clamp(-7.0, 7.0) } else { 0.0 }).collect();
        let m = median(&mut raw.clone());
        for i in 0..raw.len() {
            let (s, e) = (i.saturating_sub(12), (i + 13).min(raw.len()));
            st[a + i] = 0.75 * m + 0.25 * raw[s..e].iter().sum::<f32>() / (e - s) as f32;
        }
    }
    // through the gaps in a straight line
    let rs = runs(&v, true);
    if let (Some(first), Some(last)) = (rs.first(), rs.last()) {
        let (x0, x1) = (st[first.0], st[last.1 - 1]);
        st[..first.0].fill(x0);
        st[last.1..].fill(x1);
        for w in rs.windows(2) {
            let (a, b) = (w[0].1, w[1].0);
            let (p0, p1) = (st[a - 1], st[b]);
            for i in a..b {
                st[i] = p0 + (p1 - p0) * (i - a + 1) as f32 / (b - a + 1) as f32;
            }
        }
    }
    let note: Vec<f32> = (0..n)
        .map(|i| {
            let (a, b) = (i.saturating_sub(3), (i + 4).min(n));
            let m = st[a..b].iter().sum::<f32>() / (b - a) as f32;
            let fall = 1.0 - 2.0 * i as f32 / n.max(2) as f32;
            p.base * 2f32.powf((m * p.contour + fall) / 12.0)
        })
        .collect();
    // a machine: one locked note per word, the sentence sinks in steps
    let k = 1.0 - p.human.clamp(0.0, 1.0);
    let mut note = note;
    for (a, b) in runs(&v, true) {
        let mid = median(&mut note[a..b].to_vec()).max(1.0);
        for q in note[a..b].iter_mut() {
            *q = mid * (*q / mid).powf(1.0 - k);
        }
    }
    // words stand apart: what is more than 7 dB under the loudest moment around it is pushed down
    let db: Vec<f32> = (0..n).map(|i| { let (a, b) = (i.saturating_sub(2), (i + 3).min(n)); 20.0 * (lev[a..b].iter().sum::<f32>() / (b - a) as f32 + 1e-6).log10() }).collect();
    let push: Vec<f32> = (0..n)
        .map(|i| {
            let top = db[i.saturating_sub(60)..(i + 61).min(n)].iter().cloned().fold(f32::MIN, f32::max);
            10f32.powf(-(top - db[i] - 7.0).clamp(0.0, 30.0) * p.deep / 20.0)
        })
        .collect();
    // and one loudness per word: it switches on and off instead of swelling and fading
    let mut push = push;
    for (a, b) in runs(&v, true) {
        let mut word = db[a..b].to_vec();
        word.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
        let to = word[word.len() * 3 / 4];
        for i in a..b {
            let lift = ((to - db[i]) * 0.75 * k).clamp(-6.0, 9.0);
            push[i] = push[i].powf(1.0 - 0.6 * k) * 10f32.powf(lift / 20.0);
        }
    }
    (v, f0, note, push)
}

/// 48 kHz voice in, 48 kHz robot out (level not normalised)
pub fn stack(x: &[f32], p: &Stack) -> Vec<f32> {
    let sr = OUT_SR as f32;
    if x.len() < W {
        return x.to_vec();
    }
    let short = if p.stop > 0.0 { even_stops(x, p.stop) } else { x.to_vec() };
    let x = &short[..];
    let (v, f0, note, push) = notes(x, p);
    let n = v.len();
    let metal = p.metal.clamp(0.0, 1.0);
    let edge = p.edge.clamp(0.0, 1.0);
    let machine = 1.0 - p.human.clamp(0.0, 1.0);
    let fft = Fft::new();
    let bin = sr / N as f32;
    let warp = 2f32.powf(p.formant_st / 12.0);
    let half = N / 2;
    // how noisy the voice is per frequency: breath below 3 kHz, more above
    let noisy: Vec<f32> = (0..=half).map(|k| ((k as f32 * bin - 3000.0) / 5000.0).clamp(0.0, 1.0) * 0.6 + 0.12).map(|q| q * (1.0 - 0.92 * machine)).collect();
    // the minimum-phase response of the vocal tract at each voiced moment
    let mut resp: Vec<Option<(Vec<f32>, Vec<f32>)>> = vec![None; n];
    let (mut re, mut im) = (vec![0f32; N], vec![0f32; N]);
    for i in 0..n {
        if !v[i] {
            continue;
        }
        let f = if f0[i] > 0.0 { f0[i] } else { 130.0 };
        let w = ((3.0 * sr / f) as usize).min(W) / 2 * 2;
        re.fill(0.0);
        im.fill(0.0);
        let mut e = 0f32;
        for k in 0..w {
            let h = 0.5 - 0.5 * (2.0 * PI * k as f32 / w as f32).cos();
            e += h * h;
            let j = (i * HOP + k) as i64 - (w / 2) as i64;
            if j >= 0 && (j as usize) < x.len() {
                re[k] = x[j as usize] * h;
            }
        }
        fft.run(&mut re, &mut im, false);
        let pw: Vec<f32> = (0..=half).map(|k| (re[k] * re[k] + im[k] * im[k]) / e + 1e-12).collect();
        // smooth over 4/3 of the pitch, so that no single harmonic shows
        let bw = ((f * 2.0 / 3.0 / bin) as usize).max(1);
        let at = |k: i64| pw[(if k < 0 { -k } else if k > half as i64 { 2 * half as i64 - k } else { k }) as usize];
        let mut sum: f64 = (-(bw as i64)..=bw as i64).map(|k| at(k) as f64).sum();
        let mut env = vec![0f32; half + 1];
        for k in 0..=half {
            env[k] = (sum / (2 * bw + 1) as f64).max(1e-12) as f32;
            sum += at((k + bw + 1) as i64) as f64 - at(k as i64 - bw as i64) as f64;
        }
        // peaks and valleys against a 1.4 kHz wide average, on a log scale
        if p.sharp != 1.0 {
            let bt = (700.0 / bin) as i64;
            let l: Vec<f32> = env.iter().map(|e| e.ln()).collect();
            let at = |k: i64| l[(if k < 0 { -k } else if k > half as i64 { 2 * half as i64 - k } else { k }) as usize];
            let mut sum: f64 = (-bt..=bt).map(|k| at(k) as f64).sum();
            for k in 0..=half {
                let mean = (sum / (2 * bt + 1) as f64) as f32;
                env[k] = (mean + (p.sharp * (l[k] - mean)).clamp(-7.0, 7.0)).exp();
                sum += at(k as i64 + bt + 1) as f64 - at(k as i64 - bt) as f64;
            }
        }
        // formant shift, then log -> cepstrum -> causal -> back
        for k in 0..=half {
            let q = (k as f32 / warp).min(half as f32);
            let a = q as usize;
            let s = env[a] + (env[(a + 1).min(half)] - env[a]) * (q - a as f32);
            re[k] = s.ln() / 2.0;
        }
        for k in 1..half {
            re[N - k] = re[k];
        }
        im.fill(0.0);
        fft.run(&mut re, &mut im, true);
        for k in 0..N {
            let g = if k == 0 || k == half { 1.0 } else if k < half { 2.0 } else { 0.0 };
            re[k] *= g / N as f32;
            im[k] = 0.0;
        }
        fft.run(&mut re, &mut im, false);
        let r: Vec<(f32, f32)> = (0..=half).map(|k| { let m = re[k].exp(); (m * im[k].cos(), m * im[k].sin()) }).collect();
        resp[i] = Some((r.iter().map(|c| c.0).collect(), r.iter().map(|c| c.1).collect()));
    }
    // a machine does not glide from sound to sound: each one is held, then the next is switched in
    let hold = (machine * 12.0 + 0.01) as usize;
    let shape: Vec<usize> = {
        let mut o: Vec<usize> = (0..n).collect();
        if hold > 1 {
            for (a, b) in runs(&v, true) {
                for i in a..b {
                    o[i] = (a + (i - a) / hold * hold + hold / 2).min(b - 1);
                }
            }
        }
        o
    };
    // voicing as a smooth gate
    let gate: Vec<f32> = (0..n).map(|i| { let (a, b) = (i.saturating_sub(2), (i + 3).min(n)); v[a..b].iter().filter(|q| **q).count() as f32 / (b - a) as f32 }).collect();
    let mut y = vec![0f32; x.len() + N + 2];
    let mut rng = Rng(0x2545F491);
    for (li, (st, g)) in p.layers.iter().enumerate() {
        let r = 2f32.powf(st / 12.0);
        let mut t = li as f64 * 37.0;
        // this layer's own slow drift: a new random target every 0.18 s
        let mut own = Rng(0x9E3779B9 ^ (li as u32 + 1).wrapping_mul(0x85EB_CA51));
        let to: Vec<f32> = (0..n / 36 + 3).map(|_| own.next() * p.wander).collect();
        while (t as usize) < x.len() {
            let i = ((t as usize) / HOP).min(n - 1);
            let k = i as f32 / 36.0;
            let drift = to[k as usize] + (to[k as usize + 1] - to[k as usize]) * k.fract();
            let per = sr / (note[i] * r * 2f32.powf(drift / 12.0));
            if let Some((hr, hi)) = &resp[shape[i]] {
                // the pulse: mostly one click, partly a burst of noise one period long
                re.fill(0.0);
                im.fill(0.0);
                let m = (per as usize).clamp(1, N - 1);
                for s in re[..m].iter_mut() {
                    *s = rng.next() / (m as f32).sqrt();
                }
                fft.run(&mut re, &mut im, false);
                let a = g * per.sqrt() * gate[i] * push[i];
                for k in 0..=half {
                    let q = noisy[k];
                    let c = (1.0 - q * q).max(0.0).sqrt();
                    let (er, ei) = (c + q * re[k], q * im[k]);
                    re[k] = a * (er * hr[k] - ei * hi[k]);
                    im[k] = a * (er * hi[k] + ei * hr[k]);
                }
                im[0] = 0.0;
                im[half] = 0.0;
                for k in 1..half {
                    re[N - k] = re[k];
                    im[N - k] = -im[k];
                }
                fft.run(&mut re, &mut im, true);
                let c = t as usize;
                let fr = (t - c as f64) as f32;
                for k in 0..N {
                    let s = re[k] / N as f32;
                    y[c + k] += s * (1.0 - fr);
                    y[c + k + 1] += s * fr;
                }
            }
            t += per as f64;
        }
    }
    y.truncate(x.len());
    // as loud as the voice it came from
    let rms = |a: &[f32]| { let (mut s, mut c) = (0f64, 0usize); for (k, q) in a.iter().enumerate() { if v[(k / HOP).min(n - 1)] { s += (*q as f64).powi(2); c += 1; } } (s / c.max(1) as f64).sqrt() as f32 };
    let gain = rms(x) / rms(&y).max(1e-9);
    let mut h1 = Biquad::highpass(sr, 1800.0, 0.707);
    let mut lp = 0f32;
    let c1 = 1.0 - (-2.0 * PI * (5200.0 + 6000.0 * edge) / sr).exp();
    let mut cons = vec![0f32; x.len()];
    for k in 0..y.len() {
        let q = k as f32 / HOP as f32;
        let a = (q as usize).min(n - 1);
        let g = gate[a] + (gate[(a + 1).min(n - 1)] - gate[a]) * (q - a as f32);
        lp += c1 * (x[k] - lp);
        cons[k] = lp * (1.0 - g);
        y[k] = y[k] * gain + h1.run(x[k]) * g * 0.1 * (1.0 - machine);
    }
    let mut soft = vec![0f32; y.len()];
    smear(&cons, 0.2, 1.0 - 0.8 * edge, &mut soft);
    tone(&fft, &mut soft);
    tone(&fft, &mut y);
    if metal > 0.0 {
        // the consonants strike the metal too, but half of each goes past it, so that words stay clear
        for (a, c) in y.iter_mut().zip(&soft) {
            *a += c * (1.0 - 0.4 * metal);
        }
        // the upper half of the voice also goes past the body, unblurred
        let (mut h1, mut h2) = (Biquad::highpass(sr, 1500.0, 0.54), Biquad::highpass(sr, 1500.0, 1.3));
        let sharp: Vec<f32> = y.iter().map(|s| h2.run(h1.run(*s))).collect();
        y = body(&y, p.metal.min(1.5), edge);
        for (a, c) in y.iter_mut().zip(&sharp) {
            *a += c * 0.7 * edge;
        }
        for (a, c) in y.iter_mut().zip(&soft) {
            *a += c * 0.7 * metal;
        }
    } else {
        for (a, c) in y.iter_mut().zip(&soft) {
            *a += c;
        }
    }
    if p.tail > 0.0 {
        y = ring(&y, p.tail * (1.0 - 0.7 * edge));
    }
    if edge > 0.0 {
        // less boom, more of what carries words, the crackle of the consonants on top
        let mut eq = [Biquad::low_shelf(sr, 150.0, -1.0 * edge), Biquad::peak(sr, 360.0, 0.7, -6.0 * edge), Biquad::peak(sr, 2600.0, 0.7, 7.0 * edge), Biquad::peak(sr, 4600.0, 0.8, 5.0 * edge)];
        for (s, c) in y.iter_mut().zip(&soft) {
            *s = eq.iter_mut().fold(*s + c * 0.9 * edge, |s, q| q.run(s));
        }
        super::fx::level(&mut y, sr, 0.6 * edge);
    }
    // soft clipping: the layers rub against each other
    let mut peak: Vec<f32> = y.iter().step_by(7).map(|s| s.abs()).collect();
    peak.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let top = peak[(peak.len() as f32 * 0.997) as usize % peak.len()].max(1e-6);
    let d = p.drive.max(0.1);
    for s in y.iter_mut() {
        *s = (*s / top * d).tanh() / d.tanh();
    }
    y
}

/// the consonants three times over as well, the copies lowered by reading 20 ms grains slower
fn smear(x: &[f32], gain: f32, copies: f32, y: &mut [f32]) {
    const G: usize = 960;
    let w: Vec<f32> = (0..G).map(|k| 0.5 - 0.5 * (2.0 * PI * k as f32 / G as f32).cos()).collect();
    for (st, g) in [(0.0f32, 0.8f32), (-4.0, 0.75 * copies), (-8.0, 0.6 * copies)] {
        let r = 2f32.powf(st / 12.0);
        for c in (0..x.len()).step_by(G / 2) {
            for k in 0..G.min(x.len() - c) {
                let q = c as f32 + k as f32 * r;
                let a = q as usize;
                if a + 1 < x.len() {
                    y[c + k] += gain * g * w[k] * (x[a] + (x[a + 1] - x[a]) * (q - a as f32));
                }
            }
        }
    }
}

/// the tone table as a filter without delay, block by block
fn tone(fft: &Fft, y: &mut Vec<f32>) {
    const T: usize = 1024; // the filter reaches 21 ms either way
    let half = N / 2;
    let (mut re, mut im) = (vec![0f32; N], vec![0f32; N]);
    for k in 0..=half {
        let q = ((k as f32 * OUT_SR as f32 / N as f32).max(20.0) / 80.0).log2() * 3.0;
        let q = q.clamp(0.0, (TONE.len() - 1) as f32);
        let a = (q as usize).min(TONE.len() - 2);
        re[k] = 10f32.powf((TONE[a] + (TONE[a + 1] - TONE[a]) * (q - a as f32)) / 20.0);
        re[(N - k) % N] = re[k];
    }
    // shorten its response with a window, so that blocks join without wrapping round
    fft.run(&mut re, &mut im, true);
    for k in 0..N {
        let d = k.min(N - k);
        re[k] = if d < T { re[k] / N as f32 * (0.5 + 0.5 * (PI * d as f32 / T as f32).cos()) } else { 0.0 };
        im[k] = 0.0;
    }
    fft.run(&mut re, &mut im, false);
    let h = re.clone();
    let len = y.len();
    let mut out = vec![0f32; len];
    let block = N - 2 * T;
    for c in (0..len).step_by(block) {
        re.fill(0.0);
        im.fill(0.0);
        let m = block.min(len - c);
        re[T..T + m].copy_from_slice(&y[c..c + m]);
        fft.run(&mut re, &mut im, false);
        for k in 0..N {
            re[k] *= h[k];
            im[k] *= h[k];
        }
        fft.run(&mut re, &mut im, true);
        for k in 0..N {
            let at = (c + k) as i64 - T as i64;
            if at >= 0 && (at as usize) < len {
                out[at as usize] += re[k] / N as f32;
            }
        }
    }
    *y = out;
}

/// long pauses inside a sentence shortened to about the same length, so that the words come at an even pace
fn even_stops(x: &[f32], stop: f32) -> Vec<f32> {
    let sr = OUT_SR as f32;
    let lev: Vec<f32> = (0..x.len() / HOP).map(|i| { let f = &x[i * HOP..((i + 2) * HOP).min(x.len())]; (f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32).sqrt() }).collect();
    let top = lev.iter().cloned().fold(0f32, f32::max);
    let quiet: Vec<bool> = lev.iter().map(|l| *l < top * 0.012).collect();
    let mut out = Vec::with_capacity(x.len());
    let mut from = 0;
    for (a, b) in runs(&quiet, true) {
        let d = (b - a) as f32 * HOP as f32 / sr;
        let keep = d.min(stop + 0.35 * (d - 0.35).max(0.0));
        if a == 0 || b + 1 >= quiet.len() || keep >= d {
            continue;
        }
        let (mid, cut) = ((a + b) * HOP / 2, ((d - keep) * sr / 2.0) as usize);
        out.extend_from_slice(&x[from..mid - cut]);
        from = mid + cut;
    }
    out.extend_from_slice(&x[from..]);
    out
}

/// a metal body around the voice: the clicks smeared into chirps as a spring does, a tin pipe (two short echoes feeding
/// back), a plate with unrelated narrow resonances that ring on, and a slight flutter that adds clashing side tones
fn body(x: &[f32], m: f32, edge: f32) -> Vec<f32> {
    let sr = OUT_SR as f32;
    let rms = |a: &[f32]| (a.iter().map(|s| (*s as f64).powi(2)).sum::<f64>() / a.len().max(1) as f64).sqrt() as f32;
    let dry = rms(x).max(1e-9);
    // spring: a chain of all-passes delays each frequency by a different few ms
    let mut y = x.to_vec();
    let a = 0.62f32;
    for _ in 0..(48.0 * m * (1.0 - 0.75 * edge)) as usize {
        let (mut x1, mut y1) = (0f32, 0f32);
        for s in y.iter_mut() {
            let o = -a * *s + x1 + a * y1;
            x1 = *s;
            y1 = if o.abs() < 1e-20 { 0.0 } else { o };
            *s = y1;
        }
    }
    // pipe
    let mut pipe = vec![0f32; y.len()];
    for (ms, fb) in [(1.36f32, 0.78f32), (2.23, -0.7)] {
        let d = (ms * sr / 1000.0) as usize;
        let mut buf = vec![0f32; d];
        let mut lp = 0f32;
        for (k, s) in y.iter().enumerate() {
            let e = buf[k % d];
            lp += 0.62 * (e - lp);
            buf[k % d] = *s + fb * lp;
            pipe[k] += e;
        }
    }
    // plate: (Hz, seconds to -60 dB, share)
    let mut plate = vec![0f32; y.len()];
    for (f, t60, g) in [(311.0f32, 0.30f32, 0.5f32), (487.0, 0.34, 0.7), (743.0, 0.36, 0.9), (1062.0, 0.34, 1.0), (1391.0, 0.32, 1.0), (1787.0, 0.30, 1.0), (2239.0, 0.27, 0.95), (2713.0, 0.24, 0.9), (3301.0, 0.21, 0.8), (3907.0, 0.18, 0.7), (4663.0, 0.15, 0.55), (5519.0, 0.12, 0.4)] {
        let r = 10f32.powf(-3.0 / (t60 * sr));
        let (c, k) = (2.0 * r * (2.0 * PI * f / sr).cos(), (1.0 - r * r) / 2.0);
        let (mut x1, mut x2, mut y1, mut y2) = (0f32, 0f32, 0f32, 0f32);
        for (s, o) in y.iter().zip(plate.iter_mut()) {
            let q = k * (*s - x2) + c * y1 - r * r * y2;
            x2 = x1;
            x1 = *s;
            y2 = y1;
            y1 = if q.abs() < 1e-20 { 0.0 } else { q };
            // the voice has less up there than a struck plate would
            *o += y1 * g * (f / 700.0).powf(0.5);
        }
    }
    let (p, q) = (1.0 * m * dry / rms(&pipe).max(1e-9), 1.15 * m * dry / rms(&plate).max(1e-9));
    let (w, depth) = (2.0 * PI * 57.0 / sr, 0.38 * m * (1.0 - 0.3 * edge));
    (0..y.len())
        .map(|k| {
            let s = y[k] * (1.0 - 0.6 * m) + pipe[k] * p + plate[k] * q;
            s * (1.0 - depth + depth * (w * k as f32).sin())
        })
        .collect()
}

/// a short, dark ringing tail (about 0.15 s): eight delay lines of unrelated lengths feeding each other
fn ring(x: &[f32], amount: f32) -> Vec<f32> {
    let sr = OUT_SR as f32;
    let len = [887usize, 1039, 1187, 1361, 1523, 1709, 1931, 2143];
    let mut buf: Vec<Vec<f32>> = len.iter().map(|l| vec![0.0; *l]).collect();
    let mut pos = [0usize; 8];
    // -60 dB after 0.31 s
    let fb: Vec<f32> = len.iter().map(|l| 10f32.powf(-3.0 * *l as f32 / (0.31 * sr))).collect();
    let (mut lp, mut hp) = (Biquad::lowpass(sr, 2600.0, 0.707), Biquad::highpass(sr, 90.0, 0.707));
    x.iter()
        .map(|s| {
            let mut o = [0f32; 8];
            for k in 0..8 {
                o[k] = buf[k][pos[k]] * fb[k];
            }
            let m = o.iter().sum::<f32>() / 4.0;
            for k in 0..8 {
                buf[k][pos[k]] = s + o[k] - m;
                pos[k] = (pos[k] + 1) % len[k];
            }
            let w: f32 = o.iter().enumerate().map(|(k, q)| if k % 2 == 0 { *q } else { -*q }).sum();
            s + amount * hp.run(lp.run(w))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a vowel-like buzz whose pitch slides from 110 to 160 Hz
    fn vowel() -> Vec<f32> {
        let sr = OUT_SR as f32;
        let mut ph = 0f32;
        (0..48000).map(|i| { ph += (110.0 + 50.0 * i as f32 / 48000.0) / sr; (1..12).map(|h| (2.0 * PI * ph * h as f32).sin() / h as f32).sum::<f32>() * 0.2 }).collect()
    }
    fn tone(y: &[f32], f: f32) -> f32 {
        let (mut a, mut b) = (0f64, 0f64);
        for (i, s) in y.iter().enumerate() {
            let w = 2.0 * std::f64::consts::PI * f as f64 * i as f64 / OUT_SR as f64;
            // a bell window: neighbouring notes do not leak in
            let s = *s as f64 * (1.0 - (2.0 * std::f64::consts::PI * i as f64 / y.len() as f64).cos());
            a += s * w.cos();
            b += s * w.sin();
        }
        ((a * a + b * b).sqrt() / y.len() as f64) as f32
    }

    #[test]
    fn a_sliding_voice_becomes_stacked_flat_notes() {
        let p = Stack { base: 84.0, contour: 0.0, layers: vec![(0.0, 1.0), (4.0, 1.0)], formant_st: 0.0, drive: 0.5, tail: 0.0, wander: 0.0, deep: 0.0, stop: 0.0, sharp: 1.0, metal: 0.0, human: 1.0, edge: 0.0 };
        let y = stack(&vowel(), &p);
        let mid = &y[19200..28800]; // the note sinks through the sentence: the middle is on it
        // both layers' notes and their multiples stand out against the frequencies between them
        for f in [168.0, 252.0, 2.0 * 105.83, 3.0 * 105.83] {
            let between = tone(mid, f + 12.0).max(tone(mid, f - 12.0));
            assert!(tone(mid, f) > 4.0 * between, "{} Hz: {} against {}", f, tone(mid, f), between);
        }
        assert!(y.iter().all(|s| s.is_finite() && s.abs() <= 1.0 / 0.5f32.tanh() + 0.01));
    }

    #[test]
    fn silence_and_short_clips_are_safe() {
        let p = Stack { base: 84.0, contour: 0.3, layers: vec![(0.0, 1.0)], formant_st: -1.0, drive: 1.5, tail: 0.2, wander: 0.1, deep: 1.0, stop: 0.15, sharp: 1.4, metal: 0.7, human: 0.1, edge: 0.7 };
        assert!(stack(&vec![0.0; 24000], &p).iter().all(|s| s.is_finite()));
        assert_eq!(stack(&[0.1; 100], &p).len(), 100);
        assert!(stack(&[], &p).is_empty());
    }

    #[test]
    fn metal_rings_on_and_stays_finite() {
        let at = |m: f32| { let mut x = vowel(); x.extend(vec![0.0; 24000]); stack(&x, &Stack { base: 80.0, contour: 0.0, layers: vec![(0.0, 1.0)], formant_st: 0.0, drive: 0.5, tail: 0.0, wander: 0.0, deep: 0.0, stop: 0.0, sharp: 1.0, metal: m, human: 0.0, edge: 0.0 }) };
        let (none, full, most) = (at(0.0), at(1.0), at(1.5));
        let after = |y: &[f32]| (y[51000..56000].iter().map(|s| s * s).sum::<f32>() / 5000.0).sqrt();
        assert!(after(&full) > 3.0 * after(&none) + 1e-4, "{} against {}", after(&full), after(&none));
        assert!(most.iter().all(|s| s.is_finite() && s.abs() < 3.0));
    }
}
