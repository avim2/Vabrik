// The numbers voice\tools\analyze.py measures, in Rust, for the selftest (fixed text in -> numbers in range) and the
// --voice-check command: pitch median and spread, spectral centroid, band energies, the -40 / -60 dB edges, steady lines.
use super::fx::frame_pitch;

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub dur_s: f32,
    pub pitch_median: f32,
    pub pitch_sd_st: f32,
    pub centroid: f32,
    pub edge40: f32,
    pub edge60: f32,
    /// band energies (dB relative to the total): 0-150, 150-400, 400-1000, 1000-2500, 2500-5000, 5000-10000, 10000+
    pub bands: [f32; 7],
    /// strongest band's index
    pub top_band: usize,
    /// peaks standing 8 dB above the local median of the average spectrum (buzz / carrier lines)
    pub lines: usize,
}

pub const BAND_EDGES: [(f32, f32); 7] = [(0.0, 150.0), (150.0, 400.0), (400.0, 1000.0), (1000.0, 2500.0), (2500.0, 5000.0), (5000.0, 10000.0), (10000.0, 24000.0)];

fn fft_mag(x: &[f32]) -> Vec<f32> {
    // radix-2 FFT, real input of power-of-two length
    let n = x.len();
    let mut re: Vec<f64> = x.iter().map(|v| *v as f64).collect();
    let mut im = vec![0f64; n];
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -2.0 * std::f64::consts::PI / len as f64;
        for i in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (c, s) = ((ang * k as f64).cos(), (ang * k as f64).sin());
                let (ur, ui) = (re[i + k], im[i + k]);
                let (vr, vi) = (re[i + k + len / 2] * c - im[i + k + len / 2] * s, re[i + k + len / 2] * s + im[i + k + len / 2] * c);
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + len / 2] = ur - vr;
                im[i + k + len / 2] = ui - vi;
            }
        }
        len <<= 1;
    }
    (0..=n / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt() as f32).collect()
}

pub fn analyze(x: &[f32], sr: u32) -> Report {
    let mut r = Report { dur_s: x.len() as f32 / sr as f32, ..Default::default() };
    let peak = x.iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-9);
    let x: Vec<f32> = x.iter().map(|v| v / peak).collect();
    let (fl, hop) = (2048usize, 512usize);
    if x.len() < fl * 2 {
        return r;
    }
    let frames: Vec<&[f32]> = (0..=(x.len() - fl) / hop).map(|i| &x[i * hop..i * hop + fl]).collect();
    let db: Vec<f32> = frames.iter().map(|f| 20.0 * ((f.iter().map(|v| v * v).sum::<f32>() / fl as f32).sqrt() + 1e-9).log10()).collect();
    let mut sorted = db.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let thr = sorted[(sorted.len() * 30 / 100).min(sorted.len() - 1)] + 12.0;
    let act: Vec<bool> = db.iter().map(|d| *d > thr).collect();
    // pitch (60-500 Hz, autocorrelation > 0.45)
    let mut f0: Vec<f32> = frames.iter().zip(&act).filter(|(_, a)| **a).filter_map(|(f, _)| frame_pitch(f, sr as f32, 60.0, 500.0)).collect();
    if !f0.is_empty() {
        f0.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = f0[f0.len() / 2];
        let st: Vec<f32> = f0.iter().map(|f| 12.0 * (f / med).log2()).collect();
        let mean = st.iter().sum::<f32>() / st.len() as f32;
        r.pitch_median = med;
        r.pitch_sd_st = (st.iter().map(|s| (s - mean) * (s - mean)).sum::<f32>() / st.len() as f32).sqrt();
    }
    // average spectrum of active frames
    let win: Vec<f32> = (0..fl).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (fl - 1) as f32).cos()).collect();
    let mut avg = vec![0f32; fl / 2 + 1];
    let mut n = 0;
    for (f, a) in frames.iter().zip(&act) {
        if !*a {
            continue;
        }
        let w: Vec<f32> = f.iter().zip(&win).map(|(a, b)| a * b).collect();
        for (o, m) in avg.iter_mut().zip(fft_mag(&w)) {
            *o += m;
        }
        n += 1;
    }
    if n == 0 {
        return r;
    }
    let freq = |k: usize| k as f32 * sr as f32 / fl as f32;
    let maxv = avg.iter().fold(0f32, |m, v| m.max(*v)).max(1e-12);
    let fdb: Vec<f32> = avg.iter().map(|v| 20.0 * (v / maxv + 1e-12).log10()).collect();
    r.centroid = avg.iter().enumerate().map(|(k, v)| v * freq(k)).sum::<f32>() / avg.iter().sum::<f32>();
    let edge = |lv: f32| fdb.iter().rposition(|d| *d > lv).map(freq).unwrap_or(0.0);
    r.edge40 = edge(-40.0);
    r.edge60 = edge(-60.0);
    let tot: f32 = avg.iter().map(|v| v * v).sum();
    for (bi, (a, b)) in BAND_EDGES.iter().enumerate() {
        let e: f32 = avg.iter().enumerate().filter(|(k, _)| freq(*k) >= *a && freq(*k) < *b).map(|(_, v)| v * v).sum();
        r.bands[bi] = 10.0 * (e / tot + 1e-12).log10();
    }
    r.top_band = (0..7).max_by(|a, b| r.bands[*a].partial_cmp(&r.bands[*b]).unwrap()).unwrap_or(0);
    // steady lines: +8 dB over the local median (31 bins)
    let mut lines = 0;
    for k in 16..fdb.len().saturating_sub(16) {
        let mut win: Vec<f32> = fdb[k - 15..=k + 15].to_vec();
        win.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let res = fdb[k] - win[15];
        if res > 8.0 && fdb[k] >= fdb[k - 1] && fdb[k] >= fdb[k + 1] {
            lines += 1;
        }
    }
    r.lines = lines;
    r
}

impl Report {
    pub fn line(&self) -> String {
        format!(
            "{:.1} s; pitch median {:.0} Hz, sd {:.1} st; centroid {:.0} Hz; edge -40 dB {:.0} Hz, -60 dB {:.0} Hz; bands {}; strongest {}; steady lines {}",
            self.dur_s,
            self.pitch_median,
            self.pitch_sd_st,
            self.centroid,
            self.edge40,
            self.edge60,
            self.bands.iter().map(|b| format!("{:.0}", b)).collect::<Vec<_>>().join("/"),
            band_name(self.top_band),
            self.lines
        )
    }
}

pub fn band_name(i: usize) -> String {
    let (a, b) = BAND_EDGES[i];
    format!("{}-{} Hz", a as u32, b as u32)
}
