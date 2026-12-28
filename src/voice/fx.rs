// The robot's effect chain, after Kokoro: 24 -> 48 kHz, pitch and formant shift (Signalsmith Stretch, MIT), an
// optional widening of the pitch contour (more expressive), EQ (RBJ biquads), light compression, a light exciter that
// fills the 12-16 kHz band Kokoro's 24 kHz output lacks, and a peak limiter. Dry: no reverb, no echo, no ring modulation,
// no bit-crushing. Also the resampler used for the microphone (device rate -> 16 kHz) and the speakers.
use std::f32::consts::PI;

pub const OUT_SR: u32 = 48000;

#[derive(Clone, Debug)]
pub struct FxParams {
    pub on: bool,
    /// semitones: the base shift that moves the blend's median to about 135 Hz, plus the owner's pitch tweak
    pub pitch_st: f32,
    /// semitones of formant shift (pitch-compensated); negative = a larger, slightly synthetic body
    pub formant_st: f32,
    /// 1.0 = the model's own pitch contour; 1.3 = deviations from the median 30% wider
    pub contour: f32,
    pub eq_650_db: f32,
    /// low shelf (cuts the chest region so the energy sits at 400-1000 Hz)
    pub shelf_hz: f32,
    pub shelf_db: f32,
    pub exciter_db: f32,
    pub comp_ratio: f32,
    /// the stacked robot voice; None = the plain voice of the fields above
    pub robot: Option<super::robot::Stack>,
}

impl Default for FxParams {
    fn default() -> Self {
        FxParams { on: true, pitch_st: 0.0, formant_st: -1.0, contour: 1.0, eq_650_db: 5.0, shelf_hz: 350.0, shelf_db: -8.0, exciter_db: -6.0, comp_ratio: 2.0, robot: None }
    }
}

// ---------------------------------------------------------------- resampling

/// windowed-sinc resampler for any ratio, streaming (keeps its history between calls)
pub struct Resampler {
    from: f64,
    to: f64,
    half: usize,
    cutoff: f64,
    hist: Vec<f32>,
    /// position of the next output sample in input samples, relative to hist[0]
    t: f64,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Resampler {
        let half = 24;
        let cutoff = (to as f64 / from as f64).min(1.0) * 0.94;
        Resampler { from: from as f64, to: to as f64, half, cutoff, hist: vec![0.0; half], t: half as f64 }
    }
    pub fn process(&mut self, input: &[f32]) -> Vec<f32> {
        if self.from == self.to {
            return input.to_vec();
        }
        self.hist.extend_from_slice(input);
        let step = self.from / self.to;
        let mut out = Vec::with_capacity((input.len() as f64 / step) as usize + 2);
        let h = self.half as f64;
        while self.t + h + 1.0 < self.hist.len() as f64 {
            let c = self.t.floor() as isize;
            let frac = self.t - c as f64;
            let mut acc = 0f64;
            let mut wsum = 0f64;
            for k in -(self.half as isize) + 1..=(self.half as isize) {
                let idx = c + k;
                if idx < 0 || idx as usize >= self.hist.len() {
                    continue;
                }
                let x = k as f64 - frac;
                let s = if x.abs() < 1e-9 { self.cutoff } else { (PI as f64 * self.cutoff * x).sin() / (PI as f64 * x) };
                let w = 0.5 + 0.5 * (PI as f64 * x / h).cos();
                let k_ = s * w;
                acc += self.hist[idx as usize] as f64 * k_;
                wsum += k_;
            }
            out.push(if wsum.abs() > 1e-9 { (acc / wsum) as f32 } else { 0.0 });
            self.t += step;
        }
        // drop consumed input, keep `half` samples of history before t
        let keep_from = (self.t.floor() as usize).saturating_sub(self.half);
        if keep_from > 0 {
            self.hist.drain(..keep_from);
            self.t -= keep_from as f64;
        }
        out
    }
    /// the tail still inside the filter (call once at the end of a whole buffer)
    pub fn flush(&mut self) -> Vec<f32> {
        let z = vec![0f32; self.half * 2 + 2];
        self.process(&z)
    }
}

pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return x.to_vec();
    }
    let mut r = Resampler::new(from, to);
    let mut y = r.process(x);
    y.extend(r.flush());
    let want = (x.len() as f64 * to as f64 / from as f64).round() as usize;
    y.truncate(want);
    y
}

// ---------------------------------------------------------------- filters

#[derive(Clone, Copy)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn norm(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Biquad {
        Biquad { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0, z1: 0.0, z2: 0.0 }
    }
    pub fn highpass(sr: f32, f: f32, q: f32) -> Biquad {
        let w = 2.0 * PI * f / sr;
        let (c, a) = (w.cos(), w.sin() / (2.0 * q));
        Biquad::norm((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a)
    }
    pub fn lowpass(sr: f32, f: f32, q: f32) -> Biquad {
        let w = 2.0 * PI * f / sr;
        let (c, a) = (w.cos(), w.sin() / (2.0 * q));
        Biquad::norm((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + a, -2.0 * c, 1.0 - a)
    }
    pub fn peak(sr: f32, f: f32, q: f32, db: f32) -> Biquad {
        let a_ = 10f32.powf(db / 40.0);
        let w = 2.0 * PI * f / sr;
        let (c, al) = (w.cos(), w.sin() / (2.0 * q));
        Biquad::norm(1.0 + al * a_, -2.0 * c, 1.0 - al * a_, 1.0 + al / a_, -2.0 * c, 1.0 - al / a_)
    }
    pub fn low_shelf(sr: f32, f: f32, db: f32) -> Biquad {
        let a_ = 10f32.powf(db / 40.0);
        let w = 2.0 * PI * f / sr;
        let (c, s) = (w.cos(), w.sin());
        let al = s / 2.0 * (2.0f32).sqrt();
        let sq = 2.0 * a_.sqrt() * al;
        Biquad::norm(
            a_ * ((a_ + 1.0) - (a_ - 1.0) * c + sq),
            2.0 * a_ * ((a_ - 1.0) - (a_ + 1.0) * c),
            a_ * ((a_ + 1.0) - (a_ - 1.0) * c - sq),
            (a_ + 1.0) + (a_ - 1.0) * c + sq,
            -2.0 * ((a_ - 1.0) + (a_ + 1.0) * c),
            (a_ + 1.0) + (a_ - 1.0) * c - sq,
        )
    }
    #[inline]
    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
    pub fn apply(&mut self, x: &mut [f32]) {
        for s in x.iter_mut() {
            *s = self.run(*s);
        }
    }
}

fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

// ---------------------------------------------------------------- pitch

/// autocorrelation pitch of one frame (Hz), or None when unvoiced (the same method as voice\tools\analyze.py)
pub fn frame_pitch(fr: &[f32], sr: f32, lo_hz: f32, hi_hz: f32) -> Option<f32> {
    let n = fr.len();
    let mean = fr.iter().sum::<f32>() / n as f32;
    let w: Vec<f32> = fr.iter().enumerate().map(|(i, x)| (x - mean) * (0.5 - 0.5 * (2.0 * PI * i as f32 / (n - 1) as f32).cos())).collect();
    let lo = (sr / hi_hz) as usize;
    let hi = ((sr / lo_hz) as usize).min(n - 1);
    let e0: f32 = w.iter().map(|x| x * x).sum();
    if e0 <= 1e-9 {
        return None;
    }
    let mut best = (0usize, -1f32);
    for lag in lo..hi {
        let mut s = 0f32;
        for i in 0..n - lag {
            s += w[i] * w[i + lag];
        }
        let r = s / e0;
        if r > best.1 {
            best = (lag, r);
        }
    }
    if best.1 > 0.45 { Some(sr / best.0 as f32) } else { None }
}

/// pitch track (Hz per hop, 0 = unvoiced) on 16 kHz-ish analysis copy for speed
pub fn pitch_track(x: &[f32], sr: u32, hop: usize, frame: usize) -> Vec<f32> {
    let rms_all = (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt();
    let mut v = vec![];
    let mut i = 0;
    while i + frame <= x.len() {
        let fr = &x[i..i + frame];
        let rms = (fr.iter().map(|v| v * v).sum::<f32>() / frame as f32).sqrt();
        v.push(if rms > rms_all * 0.3 { frame_pitch(fr, sr as f32, 60.0, 400.0).unwrap_or(0.0) } else { 0.0 });
        i += hop;
    }
    v
}

pub fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v[v.len() / 2]
}

fn shift_pitch(x: &[f32], sr: u32, p: &FxParams) -> Vec<f32> {
    if p.pitch_st.abs() < 0.01 && p.formant_st.abs() < 0.01 && (p.contour - 1.0).abs() < 0.01 {
        return x.to_vec();
    }
    let mut st = signalsmith_stretch::Stretch::preset_default(1, sr);
    st.set_formant_factor_semitones(p.formant_st, true);
    if (p.contour - 1.0).abs() < 0.01 {
        st.set_transpose_factor_semitones(p.pitch_st, None);
        let mut out = vec![0f32; x.len()];
        st.exact(x, &mut out);
        return out;
    }
    // a wider contour: per 10 ms block the shift is pitch_st + (contour-1) * (semitones of the frame from the median)
    let hop = (sr / 100) as usize;
    let track = pitch_track(x, sr, hop, (sr / 25) as usize);
    let mut voiced: Vec<f32> = track.iter().copied().filter(|f| *f > 0.0).collect();
    let med = median(&mut voiced);
    let lat = st.input_latency() + st.output_latency();
    let mut padded = x.to_vec();
    padded.extend(std::iter::repeat(0.0).take(lat));
    let mut out = Vec::with_capacity(padded.len());
    let mut smooth = 0f32;
    for (bi, blk) in padded.chunks(hop).enumerate() {
        // the block's input is heard `input_latency` later; look ahead accordingly
        let k = (bi + st.input_latency() / hop).min(track.len().saturating_sub(1));
        let f = track.get(k).copied().unwrap_or(0.0);
        let dev = if f > 0.0 && med > 0.0 { (12.0 * (f / med).log2()).clamp(-7.0, 7.0) } else { smooth * 0.9 };
        smooth = 0.7 * smooth + 0.3 * dev;
        st.set_transpose_factor_semitones(p.pitch_st + (p.contour - 1.0) * smooth, None);
        let mut o = vec![0f32; blk.len()];
        st.process(blk, &mut o);
        out.extend(o);
    }
    out.drain(..lat.min(out.len()));
    out.truncate(x.len());
    out
}

// ---------------------------------------------------------------- the chain

/// a voice as it is, at the speaker's rate and at the loudness of the others. `st`: the owner's pitch tweak; `speed`: for a model that has
/// none of its own (the pitch stays)
pub fn plain(x: &[f32], sr: u32, st: f32, speed: f32) -> Vec<f32> {
    let mut x = resample(x, sr, OUT_SR);
    if (st.abs() > 0.01 || (speed - 1.0).abs() > 0.01) && x.len() > OUT_SR as usize / 10 {
        let mut s = signalsmith_stretch::Stretch::preset_default(1, OUT_SR);
        s.set_transpose_factor_semitones(st, None);
        let mut out = vec![0f32; (x.len() as f64 / speed.clamp(0.5, 2.0) as f64).round() as usize];
        // (a sound too short for it stays as it is)
        if s.exact(&x, &mut out) {
            x = out;
        }
    }
    normalize_rms(&mut x, -20.0);
    limit(&mut x, -1.0);
    x
}

/// 24 kHz Kokoro output -> the robot at 48 kHz
pub fn chain(x24: &[f32], p: &FxParams) -> Vec<f32> {
    let mut x = resample(x24, super::tts::SR, OUT_SR);
    let sr = OUT_SR as f32;
    // level: active speech to about -20 dBFS RMS, so every sentence sounds the same loudness
    normalize_rms(&mut x, -20.0);
    if !p.on {
        limit(&mut x, -1.0);
        return x;
    }
    if let Some(r) = &p.robot {
        let mut x = super::robot::stack(&x, r);
        normalize_rms(&mut x, -18.0);
        limit(&mut x, -1.0);
        return x;
    }
    x = shift_pitch(&x, OUT_SR, p);
    // EQ: high-pass 80 Hz, low shelf (-2 dB at 200 Hz in the plan; tuned), +3 dB at 650 Hz (Q 0.8), +1 dB at 3 kHz
    let mut hp = Biquad::highpass(sr, 80.0, 0.707);
    let mut ls = Biquad::low_shelf(sr, p.shelf_hz, p.shelf_db);
    let mut pk = Biquad::peak(sr, 650.0, 0.8, p.eq_650_db);
    let mut pr = Biquad::peak(sr, 3000.0, 1.0, 1.0);
    for s in x.iter_mut() {
        *s = pr.run(pk.run(ls.run(hp.run(*s))));
    }
    compress(&mut x, sr, -18.0, p.comp_ratio, 5.0, 80.0);
    exciter(&mut x, sr, p.exciter_db);
    normalize_rms(&mut x, -20.0);
    limit(&mut x, -1.0);
    x
}

/// evens out loudness over about 60 ms: quiet sounds come up (0 = not at all, 1 = everything equally loud)
pub fn level(x: &mut [f32], sr: f32, k: f32) {
    let top = (x.chunks(960).map(|c| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).fold(0f32, f32::max)).sqrt().max(1e-6);
    let (up, down) = (1.0 - (-1.0 / (0.004 * sr)).exp(), 1.0 - (-1.0 / (0.06 * sr)).exp());
    let mut e = 0f32;
    for s in x.iter_mut() {
        let p = *s * *s;
        e += (if p > e { up } else { down }) * (p - e);
        // nothing below -36 dB is raised further: silence stays silent
        let now = e.sqrt().max(top * 0.016);
        *s *= (top / now).powf(k).min(4.0) * if e.sqrt() < top * 0.016 { (e.sqrt() / (top * 0.016)).max(0.05) } else { 1.0 };
    }
}

fn normalize_rms(x: &mut [f32], target_db: f32) {
    // RMS over the louder half of 20 ms frames (speech, not pauses)
    let fl = 960;
    let mut e: Vec<f32> = x.chunks(fl).map(|c| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).collect();
    if e.is_empty() {
        return;
    }
    e.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let top = &e[..(e.len() / 2).max(1)];
    let rms = (top.iter().sum::<f32>() / top.len() as f32).sqrt();
    if rms < 1e-6 {
        return;
    }
    let g = db_to_lin(target_db) / rms;
    for s in x.iter_mut() {
        *s *= g;
    }
}

/// feed-forward compressor on the signal's envelope (attack/release in ms), makeup to keep the level
fn compress(x: &mut [f32], sr: f32, thr_db: f32, ratio: f32, att_ms: f32, rel_ms: f32) {
    if ratio <= 1.0 {
        return;
    }
    let (aa, ar) = ((-1.0 / (sr * att_ms / 1000.0)).exp(), (-1.0 / (sr * rel_ms / 1000.0)).exp());
    let mut env = 0f32;
    for s in x.iter_mut() {
        let a = s.abs();
        env = if a > env { aa * env + (1.0 - aa) * a } else { ar * env + (1.0 - ar) * a };
        let edb = 20.0 * env.max(1e-6).log10();
        let over = edb - thr_db;
        if over > 0.0 {
            let gdb = -over * (1.0 - 1.0 / ratio);
            *s *= db_to_lin(gdb);
        }
    }
}

/// band-pass 6-11 kHz, rectify (even harmonics: 12-22 kHz), band-pass 11.5-16.5 kHz, mixed in quietly: the air between
/// 12 and 16 kHz that Kokoro's 24 kHz output lacks. `mix_db` is the added band's level relative to the 6-11 kHz band.
fn exciter(x: &mut [f32], sr: f32, mix_db: f32) {
    let mut h1 = Biquad::highpass(sr, 6000.0, 0.707);
    let mut h1b = Biquad::highpass(sr, 6000.0, 0.707);
    let mut l1 = Biquad::lowpass(sr, 11000.0, 0.707);
    let mut h2 = Biquad::highpass(sr, 11500.0, 0.707);
    let mut h3 = Biquad::highpass(sr, 11500.0, 0.707);
    let mut l2 = Biquad::lowpass(sr, 16500.0, 0.707);
    let mut l3 = Biquad::lowpass(sr, 16500.0, 0.707);
    let g = db_to_lin(mix_db);
    for s in x.iter_mut() {
        let band = l1.run(h1b.run(h1.run(*s)));
        let hi = l3.run(l2.run(h3.run(h2.run(band.abs()))));
        *s += hi * g;
    }
}

/// look-ahead peak limiter (offline: the whole sentence is known)
fn limit(x: &mut [f32], ceil_db: f32) {
    let c = db_to_lin(ceil_db);
    let look = 48; // 1 ms
    let n = x.len();
    let mut gains = vec![1f32; n];
    for i in 0..n {
        let a = x[i].abs();
        if a > c {
            let g = c / a;
            for k in i.saturating_sub(look)..(i + look).min(n) {
                gains[k] = gains[k].min(g);
            }
        }
    }
    // smooth the gain (release about 30 ms)
    let r = (-1.0 / (48000.0 * 0.03f32)).exp();
    let mut cur = 1f32;
    for i in 0..n {
        cur = if gains[i] < cur { gains[i] } else { r * cur + (1.0 - r) * gains[i] };
        x[i] *= cur;
    }
}

/// a 30 ms fade to silence (barge-in)
pub fn fade_len(sr: u32) -> usize {
    (sr as usize * 30) / 1000
}
