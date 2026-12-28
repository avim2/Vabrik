// A sound in pieces of two seconds with one channel and 16,000 samples a second, read from a file one after the other so that a
// long file never lies in memory. The small model that names sounds (voice\sounds.rs) and the memory for sounds (learned.rs)
// both go through a file this way, in one go.
use crate::media;
use std::path::Path;

pub const SR: u32 = 16_000;
/// how long a piece is, and how far it goes on each time (seconds; a long file takes the longer step). Two seconds: on
/// Windows' own sounds and the voices here the small model is as good as with ten, and the times are closer
pub const WIN: f64 = 2.0;
pub const HOP: f64 = 1.0;
const LONG: f64 = 600.0;
pub fn hop_for(secs: f64) -> f64 {
    if secs > LONG { WIN } else { HOP }
}

/// the pieces of a stretch: `each` gets the number of a piece and its samples (the last one may be shorter) until it says stop
/// (false). Gives back where the stretch ended (seconds); None: it was stopped, or there is no sound
pub fn walk(p: &Path, from: f64, to: Option<f64>, hop: f64, each: &mut dyn FnMut(usize, &[f32]) -> Result<bool, String>) -> Result<Option<f64>, String> {
    let Some(kind) = media::sound_kind(p)? else { return Ok(None) };
    let long = to.unwrap_or(f64::MAX).min(if kind.secs > 0.0 { kind.secs } else { f64::MAX }) - from;
    let (win, step) = ((WIN * SR as f64) as usize, (hop * SR as f64) as usize);
    let mut down = Down::new(kind.sr);
    // the samples not yet done with, and which piece begins at the first of them
    let (mut x, mut i): (Vec<f32>, usize) = (vec![], 0);
    let most = if long.is_finite() && long < 1e9 { (long * SR as f64).round() as usize } else { usize::MAX };
    let (mut given, mut bad, mut halted): (usize, Option<String>, bool) = (0, None, false);
    let mut feed = |x: &mut Vec<f32>, end: bool| -> Result<bool, String> {
        while x.len() >= win || (end && (x.len() > win - step || (i == 0 && !x.is_empty()))) {
            if !each(i, &x[..x.len().min(win)])? {
                return Ok(false);
            }
            x.drain(..step.min(x.len()));
            i += 1;
        }
        Ok(true)
    };
    let ch = kind.ch;
    media::sound_in(p, from, &mut |s| {
        let one: Vec<f32> = s.chunks_exact(ch).map(|f| f.iter().sum::<f32>() / ch as f32).collect();
        let old = x.len();
        down.take(&one, &mut x);
        given += x.len() - old;
        if given > most {
            x.truncate(x.len() - (given - most).min(x.len()));
        }
        match feed(&mut x, false) {
            Ok(true) => given < most,
            Ok(false) => { halted = true; false }
            Err(e) => { bad = Some(e); false }
        }
    })?;
    if bad.is_none() && !halted {
        match feed(&mut x, true) {
            Ok(go) => halted = !go,
            Err(e) => bad = Some(e),
        }
    }
    match bad {
        Some(e) => Err(e),
        None => Ok((!halted).then(|| from + given.min(most) as f64 / SR as f64)),
    }
}

/// from any rate to 16,000 a second, piece by piece (a table of one filter for each place between two samples)
struct Down {
    up: usize,
    step: usize,
    half: usize,
    table: Vec<f32>,
    left: Vec<f32>,
    /// the next sample's place, in parts of `up`
    at: usize,
}
impl Down {
    fn new(from: u32) -> Down {
        let (mut a, mut b) = (from as usize, SR as usize);
        while b > 0 {
            (a, b) = (b, a % b);
        }
        let (up, step) = (SR as usize / a, from as usize / a);
        let cut = (SR as f64 / from as f64).min(1.0) * 0.94;
        let half = ((12.0 / cut).ceil() as usize).next_multiple_of(4);
        let mut table = Vec::with_capacity(up * half * 2);
        for k in 0..up {
            let row: Vec<f64> = (0..half * 2)
                .map(|i| {
                    let x = i as f64 - (half as f64 - 1.0) - k as f64 / up as f64;
                    let y = std::f64::consts::PI * x;
                    (if x.abs() < 1e-9 { cut } else { (y * cut).sin() / y }) * (0.5 + 0.5 * (y / half as f64).cos())
                })
                .collect();
            let sum: f64 = row.iter().sum();
            table.extend(row.iter().map(|x| (x / sum) as f32));
        }
        Down { up, step, half, table, left: vec![0.0; half - 1], at: 0 }
    }
    fn take(&mut self, x: &[f32], out: &mut Vec<f32>) {
        self.left.extend_from_slice(x);
        let n = self.half * 2;
        while self.at / self.up + n <= self.left.len() {
            let (i, k) = (self.at / self.up, self.at % self.up);
            // (eight at a time: the compiler makes one step of them)
            let mut s = [0f32; 8];
            for (a, b) in self.left[i..i + n].chunks_exact(8).zip(self.table[k * n..(k + 1) * n].chunks_exact(8)) {
                (0..8).for_each(|j| s[j] += a[j] * b[j]);
            }
            out.push(s.iter().sum());
            self.at += self.step;
        }
        let gone = (self.at / self.up).min(self.left.len());
        self.left.drain(..gone);
        self.at -= gone * self.up;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// the way to 16,000 samples a second keeps a tone as it is and lets nothing above 8 kHz fold down
    #[test]
    fn the_rate_is_changed_cleanly() {
        for from in [8_000u32, 16_000, 22_050, 44_100, 48_000, 96_000] {
            let tone = |hz: f64| -> f64 {
                let x: Vec<f32> = (0..from as usize).map(|i| (2.0 * std::f64::consts::PI * hz * i as f64 / from as f64).sin() as f32).collect();
                let (mut d, mut out) = (Down::new(from), vec![]);
                x.chunks(777).for_each(|c| d.take(c, &mut out));
                assert!((out.len() as i64 - SR as i64).abs() < 60, "{} {}", from, out.len());
                (out[1000..15000].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / 14000.0 * 2.0).sqrt()
            };
            assert!((tone(1000.0) - 1.0).abs() < 0.02, "{} {}", from, tone(1000.0));
            if from > 40_000 {
                assert!(tone(9500.0) < 0.05, "{} {}", from, tone(9500.0));
            }
        }
    }
}
