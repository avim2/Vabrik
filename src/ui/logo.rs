// The logo: cloth on a loom. Seven threads hang side by side, faint, and in each a piece is dark; together the pieces make a V.
// By day the tile has the two colours and the V is ink; by night the tile is dark and the threads have the colours. Below 40 points
// it has five thick threads and no cloth, so that it reads in a list and in the taskbar.
// Only arithmetic here: the window, the phone app, the phone app's packer and build.rs (the program's own icon) all include this file.
// Lengths are parts of the tile's side, from its middle; times are seconds.

pub struct Loom {
    /// threads on each side of the middle one
    n: i32,
    /// from one thread to the next: as drawn (whole points, so that all threads look alike), and as meant
    pitch: f32,
    gap: f32,
    /// half a thread's width
    r: f32,
    /// the middle of the lowest piece, and half a piece without its round ends
    low: f32,
    half: f32,
    cloth: bool,
    side: f32,
}
/// how much of the ink the cloth has
pub const FAINT: f32 = 0.20;
const END: f32 = 0.256;
const SLOPE: f32 = 1.15;
// the start page's show: a dot at a time, then each drops like a curtain and bounces a little
const FIRST: f32 = 0.12;
const EACH: f32 = 0.085;
const DROP: f32 = FIRST + 7.0 * EACH + 0.16;
const NEXT: f32 = 0.05;
/// after this the logo stands still
#[allow(dead_code)]
pub const SHOW: f32 = DROP + 6.0 * NEXT + 0.95;
/// a tile less wide than this (in points) has the thick threads
pub const SMALL: f32 = 40.0;
/// as it looks when nothing moves
pub const STILL: f32 = f32::INFINITY;

/// cloth let go: it falls freely until it hangs at its full length, then gives a little and settles. The speed runs on without a
/// jump. `fall`: how long it falls; `w`, `z`: how fast and how briefly it swings
fn hang(t: f32, fall: f32, w: f32, z: f32) -> f32 {
    if t <= 0.0 {
        0.0
    } else if t < fall {
        (t / fall) * (t / fall)
    } else if t > 0.9 {
        1.0
    } else {
        let (s, wd) = (t - fall, w * (1.0 - z * z).sqrt());
        1.0 + (-z * w * s).exp() * (2.0 / fall) / wd * (wd * s).sin()
    }
}
fn pop(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let u = t.min(1.0) - 1.0;
    1.0 + 2.4 * u * u * u + 1.4 * u * u
}
impl Loom {
    /// for a tile `side` points wide
    #[allow(dead_code)]
    pub fn new(side: f32) -> Loom {
        Loom::of(side, side <= SMALL)
    }
    /// `bold`: the five thick threads
    pub fn of(side: f32, bold: bool) -> Loom {
        let (n, gap, mut r, low, half) = if bold { (2, 0.125, 0.043, 0.150, 0.087) } else { (3, 0.085, 0.029, 0.125, 0.076) };
        let mut pitch: f32 = gap;
        if side >= 20.0 && side.fract() == 0.0 {
            pitch = (gap * side).round().max(2.0) / side;
            // small: the edges on whole points too, where that is near enough
            let odd = side as i32 % 2;
            let (d, whole) = (2.0 * r * side, |d: f32| 2.0 * ((d - odd as f32) / 2.0).round() + odd as f32);
            if bold && (whole(d) - d).abs() <= 0.6 && whole(d) > 0.5 && whole(d) < pitch * side - 0.5 {
                r = whole(d) / 2.0 / side;
            }
        }
        Loom { n, pitch, gap, r, low, half, cloth: !bold, side }
    }
    /// how much of a point is covered: by the tile, by the faint cloth, by the V
    pub fn at(&self, u: f32, v: f32, t: f32) -> [f32; 3] {
        let cover = |d: f32| (0.5 - d * self.side).clamp(0.0, 1.0);
        let tile = cover((u.abs() - 0.24).max(0.0).hypot((v.abs() - 0.24).max(0.0)) - 0.25);
        let k = ((u / self.pitch).round() as i32).clamp(-self.n, self.n);
        let (x, i) = (u - k as f32 * self.pitch, (k + self.n) as f32);
        let line = |a: f32, b: f32, r: f32| x.hypot(v - v.clamp(a, b.max(a))) - r;
        let fell = t - DROP - i * NEXT;
        let mut cloth = 0.0;
        if self.cloth {
            let l = hang(fell, 0.33, 42.0, 0.42);
            let down = -END + 2.0 * END * l;
            if l > 0.0 {
                cloth = cover(line(-END, down, self.r));
            }
            // where nothing hangs yet: marks, as on a loom's card
            let rows = self.gap * SLOPE;
            let top = self.low - self.half;
            let row = ((v - top) / rows).round().clamp(-3.0, 2.0) * rows + top;
            if l <= 0.0 || row > down + self.r * 0.6 {
                cloth = cover(x.hypot(v - row) - 0.0075).max(cloth);
            }
        }
        let o = pop((t - FIRST - i * EACH) / 0.22);
        let mut thread = 0.0;
        if o > 0.0 {
            let l = hang(fell, 0.23, 26.0, 0.34);
            let top = self.low - k.abs() as f32 * self.gap * SLOPE - self.half;
            thread = cover(line(top, top + 2.0 * self.half * l, self.r * o * (1.0 - 0.16 * (l - 1.0).max(0.0))));
        }
        [tile, cloth * FAINT, thread]
    }
}
/// the logo `n` points square, red, green, blue and how solid. `a`, `b`: its two colours; `night`: the tile's colour by night;
/// `t`: the moment of the show, or STILL
#[allow(dead_code)]
pub fn rgba(loom: &Loom, n: usize, a: [f32; 3], b: [f32; 3], night: Option<[f32; 3]>, t: f32) -> Vec<u8> {
    let ink = [0x10, 0x13, 0x1a].map(|v| v as f32 / 255.0);
    let mix = |x: [f32; 3], y: [f32; 3], t: f32| [0, 1, 2].map(|k| x[k] + (y[k] - x[k]) * t);
    let mut out = Vec::with_capacity(n * n * 4);
    for j in 0..n {
        for i in 0..n {
            let (x, y) = ((i as f32 + 0.5) / n as f32, (j as f32 + 0.5) / n as f32);
            let [tile, cloth, thread] = loom.at(x - 0.5, y - 0.5, t);
            let (ground, on) = match night {
                None => (mix(a, b, (x + y) / 2.0), ink),
                Some(d) => (d, mix(a, b, ((x - 0.2) / 0.6).clamp(0.0, 1.0))),
            };
            let c = mix(mix(ground, on, cloth), on, thread);
            out.extend(c.map(|v| (v * 255.0 + 0.5) as u8));
            out.push((tile * 255.0 + 0.5) as u8);
        }
    }
    out
}
