// The colours, palettes, textures and the logo: one file for the PC's window and the phone app (android/src/lib.rs includes it), so
// that both wear the same look. Every colour is worked out here from a palette's few stops, in OKLab, so that lettering keeps its
// contrast on every one of them; what a colour means (green good, orange look again, red wrong, amber waits for the owner) never
// changes with the palette. No window, no file and no state here but the colours of the moment.
use eframe::egui::{self, Color32};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// how many colours a look has
pub const N: usize = 26;
// The colours everything is drawn with. They are functions because the owner can change them while the app runs (`colours` works
// them out from a palette); the values here are Vabrik's own.
macro_rules! named {
    ($($i:literal $n:ident $v:literal)*) => {
        pub const OWN: [u32; N] = [$($v),*];
        #[allow(dead_code)]
        pub const NAMES: [&str; N] = [$(stringify!($n)),*];
        static NOW: [AtomicU32; N] = [$(AtomicU32::new($v)),*];
        $(#[allow(non_snake_case)]
        pub fn $n() -> Color32 {
            let v = NOW[$i].load(Relaxed);
            Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        })*
    };
}
/// the look of the moment is a light one
pub fn light() -> bool {
    BG().g() > 128
}
/// shadows, and what dims the page behind a dialog: `a` as drawn on the dark look
pub fn dim(a: u8) -> Color32 {
    Color32::from_black_alpha(if light() { (a as f32 * 0.36) as u8 } else { a })
}
pub fn set_colours(c: &[u32; N]) {
    for (now, v) in NOW.iter().zip(c) {
        now.store(*v, Relaxed);
    }
}
named! {
    // surfaces, darkest first
    0 DESK 0x0c1211
    1 CODE_BG 0x0e1514
    2 BG 0x141b19
    3 BG2 0x1a2321
    4 BG3 0x222d2a
    5 SELECTED 0x22302c
    6 MENU_HOVER 0x2c3a36
    7 LINE 0x2b3633
    // lettering
    8 TEXT 0xe8e6dc
    9 PRE_TEXT 0xbdc7c1
    10 MUTED 0x93a09a
    11 IDLE_DOT 0x4b5a55
    // paper: the one filled button on a page
    12 PAPER 0xeae7db
    // paper in quantity: a message, not a button
    13 PAPER2 0xcfccbf
    // lettering on paper
    14 INK 0x121816
    // pencils
    15 ACCENT 0x8cc4db
    16 ACCENT2 0x5e9db8
    17 OK 0x8fc28b
    18 WARN 0xdc9355
    19 BAD 0xe87a6c
    20 ERR_TEXT 0xf2b8ae
    21 ADD_TEXT 0xc2e3bf
    // another of the owner's PCs, and the Desk voice
    22 LOGO2 0xbba2d6
    // the lamp: something waits for the owner (nothing else may use it)
    23 WAIT 0xf6c862
    // in a piece of code: what stands in quotes, and numbers (its words are ACCENT, its notes MUTED)
    24 CODE_TEXT 0xa9cd9c
    25 CODE_NUM 0xd8b3cd
}

pub struct Palette {
    pub id: &'static str,
    pub name: &'static str,
    pub stops: &'static [u32],
    /// the texture it is shown with when the owner has not chosen one
    pub tex: &'static str,
}
const fn p(id: &'static str, name: &'static str, stops: &'static [u32], tex: &'static str) -> Palette {
    Palette { id, name, stops, tex }
}
/// the first is Vabrik's own; then the twenty textured palettes and the ten skies of "Textured gradients"
pub const PALETTES: [Palette; 31] = [
    p("vabrik", "Vabrik", &[0x0c1211, 0x22302c, 0x5e9db8, 0x8cc4db, 0xeae7db], ""),
    p("indigo-hour", "Indigo hour", &[0x23284e, 0x403c6e, 0x826897, 0xdca29e, 0xf4c99e], "hatching"),
    p("cedar-smoke", "Cedar smoke", &[0x1e1a17, 0x3a312a, 0x685c50, 0xa09486, 0xcec6b9], "flow lines"),
    p("moon-haze", "Moon haze", &[0x3a404e, 0xa19e99, 0xe1d8c7, 0x747883, 0x222836], "film grain"),
    p("kyoto-dusk", "Kyoto dusk", &[0x0b1634, 0x1e3c6e, 0x8294a8, 0xebae7f, 0xe76c28], "digits"),
    p("harbor-dawn", "Harbor dawn", &[0x0f1a30, 0x253952, 0x61687b, 0xb18886, 0xd9ab9e], "ring halftone"),
    p("moss-light", "Moss light", &[0xdfe3d4, 0xa7b79c, 0x5e765e, 0x223225, 0x080d09], "engraving"),
    p("yuzu-grove", "Yuzu grove", &[0xf3efd2, 0xe8dea1, 0xcec76f, 0x99a455, 0x5c6e3c], "triangle dots"),
    p("aurora-field", "Aurora field", &[0x89aedb, 0x9ac79e, 0x487f48, 0x0f271a, 0x060807], "led matrix"),
    p("sage-horizon", "Sage horizon", &[0x0e1a32, 0x2b4872, 0x7ca0c4, 0x9dbb87, 0x6f9558], "hex dots"),
    p("kelp-forest", "Kelp forest", &[0x08130f, 0x15342f, 0x52664d, 0xa5a46e, 0xe3d7a3], "fluted glass"),
    p("low-tide", "Low tide", &[0xc9d5c7, 0x87b1ad, 0x3d767d, 0x173d4a, 0x091a24], "wave lines"),
    p("fuji-morning", "Fuji morning", &[0xf4eae1, 0xecc8b8, 0xc0b6be, 0x7a89a8, 0x3e4f7a], "contour bands"),
    p("snow-country", "Snow country", &[0xd6d9de, 0xc6cdd5, 0x9ca3ad, 0x5c626d, 0x292d36], "ascii"),
    p("lantern-dusk", "Lantern dusk", &[0x28334f, 0x656379, 0xc1ac99, 0xbea6a4, 0x8f939e], "braille"),
    p("tottori-dunes", "Tottori dunes", &[0x1a2b49, 0x486285, 0xb2b4af, 0xcda371, 0xa8733f], "mezzotint"),
    p("autumn-ridge", "Autumn ridge", &[0x24150e, 0x5d2e1c, 0xa45630, 0xd38d5c, 0xeac18d], "diamond dots"),
    p("persimmon-haze", "Persimmon haze", &[0xc3ccd3, 0xd3bfb8, 0xe0a690, 0xe28157, 0xd55530], "bayer dither"),
    p("plum-ember", "Plum ember", &[0x290e15, 0x8f302a, 0xbc866c, 0x8cbbc3, 0xd9d3dd], "pixel dither"),
    p("shrine-gate", "Shrine gate", &[0x10121e, 0x2d1827, 0x7c2d32, 0xc57b72, 0xe2d3ce], "crt scanlines"),
    p("red-horizon", "Red horizon", &[0x0b0b0b, 0x7a2721, 0xd7585f, 0xeeb0bd, 0xc2c7cd], "halftone"),
    p("astronomical-dawn", "Astronomical dawn", &[0x0b1026, 0x1b2350, 0x3a3f7a, 0x6e5a93], ""),
    p("blue-hour", "Blue hour", &[0x1e2a5a, 0x3e5a9a, 0x8fa6cf, 0xd7c3d3], ""),
    p("first-light", "First light", &[0x4b5e9c, 0xa58cb8, 0xf2a7a0, 0xffd3a5], ""),
    p("morning-haze", "Morning haze", &[0x8fb8e0, 0xbfd6ec, 0xe8eef3, 0xf7efe2], ""),
    p("high-noon", "High noon", &[0x2d7fd3, 0x5fa4e8, 0xa9cff3, 0xe9f4fd], ""),
    p("afternoon-gold", "Afternoon gold", &[0x6fa3d8, 0xb9c9d9, 0xebd7b1, 0xf6c58a], ""),
    p("golden-hour", "Golden hour", &[0xf2c14e, 0xf29a4a, 0xe8644c, 0xa63d55], ""),
    p("sunset-fire", "Sunset fire", &[0x2b1b4a, 0x8a2f5e, 0xe8554a, 0xffb45e], ""),
    p("dusk-violet", "Dusk violet", &[0x141b3d, 0x3d2c6b, 0x8c4f8e, 0xe58a86], ""),
    p("midnight", "Midnight", &[0x04060f, 0x0a1024, 0x14213f, 0x22355e], ""),
];
pub const SKIES: usize = 21;
pub const TEXTURES: [&str; 20] = [
    "hatching", "flow lines", "film grain", "digits", "ring halftone", "engraving", "triangle dots", "led matrix", "hex dots", "fluted glass", "wave lines", "contour bands", "ascii", "braille", "mezzotint",
    "diamond dots", "bayer dither", "pixel dither", "crt scanlines", "halftone",
];

/// what the owner chose (state\look.json)
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub palette: usize,
    pub light: bool,
    /// None = the one the palette is shown with, "" = smooth
    pub tex: Option<&'static str>,
    /// the gradient itself, behind the sidebar and on the start page
    pub gradient: bool,
}
impl Default for Look {
    fn default() -> Self {
        Look { palette: 0, light: false, tex: None, gradient: true }
    }
}
impl Look {
    /// anything unknown falls back to the default, so a file from another version never breaks the window
    pub fn from_json(v: &Value) -> Look {
        let tex = match v["texture"].as_str() {
            Some("none") => Some(""),
            Some(t) => TEXTURES.iter().find(|x| **x == t).copied(),
            None => None,
        };
        Look { palette: PALETTES.iter().position(|p| v["palette"] == json!(p.id)).unwrap_or(0), light: v["light"] == json!(true), tex, gradient: v["gradient"] != json!(false) }
    }
    pub fn json(&self) -> Value {
        let texture = match self.tex {
            None => "match",
            Some("") => "none",
            Some(t) => t,
        };
        json!({"palette": PALETTES[self.palette].id, "light": self.light, "texture": texture, "gradient": self.gradient})
    }
    pub fn texture(&self) -> &'static str {
        self.tex.unwrap_or(PALETTES[self.palette].tex)
    }
    /// Vabrik's own colours keep a plain desk
    pub fn shows_gradient(&self) -> bool {
        self.gradient && self.palette != 0
    }
    /// sets the colours everything is drawn with
    pub fn apply(&self) {
        set_colours(&colours(&PALETTES[self.palette], self.light, self.palette == 0));
    }
}

// ---------------------------------------------------------------- colour
/// OKLab: lightness, and two axes of colour
#[derive(Clone, Copy, Debug)]
pub struct Lab(pub f32, pub f32, pub f32);
pub fn lin(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}
pub fn unlin(c: f32) -> f32 {
    if c <= 0.0031308 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}
pub fn unpack(v: u32) -> [f32; 3] {
    [(v >> 16 & 255) as f32 / 255.0, (v >> 8 & 255) as f32 / 255.0, (v & 255) as f32 / 255.0]
}
pub fn pack(c: [f32; 3]) -> u32 {
    c.iter().fold(0, |a, x| a << 8 | (x.clamp(0.0, 1.0) * 255.0).round() as u32)
}
pub fn lab(v: u32) -> Lab {
    let [r, g, b] = unpack(v).map(lin);
    let l = (0.41222146 * r + 0.53633255 * g + 0.051445995 * b).cbrt();
    let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171885 * g + 0.6299787 * b).cbrt();
    Lab(0.21045426 * l + 0.7936178 * m - 0.004072047 * s, 1.9779985 * l - 2.4285922 * m + 0.4505937 * s, 0.025904037 * l + 0.78277177 * m - 0.80867577 * s)
}
pub fn raw(c: Lab) -> [f32; 3] {
    let l = (c.0 + 0.39633778 * c.1 + 0.21580376 * c.2).powi(3);
    let m = (c.0 - 0.105561346 * c.1 - 0.06385417 * c.2).powi(3);
    let s = (c.0 - 0.08948418 * c.1 - 1.2914855 * c.2).powi(3);
    [4.0767417 * l - 3.3077116 * m + 0.23096994 * s, -1.268438 * l + 2.6097574 * m - 0.34131938 * s, -0.0041960863 * l - 0.7034186 * m + 1.7076147 * s]
}
/// back to a screen colour; one the screen cannot show loses colour, not lightness
pub fn hex(c: Lab) -> u32 {
    let mut k = 1.0f32;
    let mut v = raw(c);
    while k > 0.0 && v.iter().any(|x| *x < -0.0005 || *x > 1.0005) {
        k = (k - 0.04).max(0.0);
        v = raw(Lab(c.0, c.1 * k, c.2 * k));
    }
    pack(v.map(|x| unlin(x.clamp(0.0, 1.0))))
}
impl Lab {
    pub fn chroma(self) -> f32 {
        self.1.hypot(self.2)
    }
    /// the same hue at another lightness and strength of colour
    pub fn at(self, l: f32, c: f32) -> Lab {
        let k = if self.chroma() < 1e-4 { 0.0 } else { c / self.chroma() };
        Lab(l, self.1 * k, self.2 * k)
    }
    pub fn far(self, o: Lab) -> f32 {
        ((self.0 - o.0).powi(2) + (self.1 - o.1).powi(2) + (self.2 - o.2).powi(2)).sqrt()
    }
}
pub fn lch(l: f32, c: f32, h: f32) -> Lab {
    Lab(l, c * h.to_radians().cos(), c * h.to_radians().sin())
}
/// WCAG contrast of two colours
pub fn contrast(a: u32, b: u32) -> f32 {
    let y = |v: u32| {
        let [r, g, b] = unpack(v).map(lin);
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let (a, b) = (y(a), y(b));
    a.max(b) / a.min(b)
}
/// moved away from the surfaces until it reads on all of them
pub fn readable(mut c: Lab, on: &[u32], want: f32, light: bool) -> u32 {
    for _ in 0..60 {
        let v = hex(c);
        if on.iter().all(|s| contrast(v, *s) >= want) {
            return v;
        }
        c.0 += if light { -0.01 } else { 0.01 };
    }
    hex(c)
}
/// a palette's colour at `t` (0 first stop, 1 last), mixed as the screen mixes them
pub fn along(stops: &[u32], t: f32) -> [f32; 3] {
    let x = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let i = (x as usize).min(stops.len() - 2);
    let (a, b) = (unpack(stops[i]), unpack(stops[i + 1]));
    std::array::from_fn(|k| a[k] + (b[k] - a[k]) * (x - i as f32))
}

/// the app's colours in one palette, in the order of theme.rs
pub fn colours(p: &Palette, light: bool, own: bool) -> [u32; N] {
    if own && !light {
        return OWN;
    }
    let mut stops: Vec<Lab> = p.stops.iter().map(|s| lab(*s)).collect();
    stops.sort_by(|a, b| a.0.total_cmp(&b.0));
    // the hue of the surfaces: the darkest stop that has one (for a light look, the lightest)
    let tinted = |s: &&Lab| s.chroma() > 0.012;
    let vivid = stops.iter().copied().max_by(|a, b| a.chroma().total_cmp(&b.chroma())).unwrap();
    let deep = stops.iter().find(tinted).copied().unwrap_or(vivid);
    let pale = stops.iter().rev().find(tinted).copied().unwrap_or(vivid);
    let ground = if light { pale } else { deep };
    let c = (ground.chroma() * 0.5).clamp(0.005, if light { 0.014 } else { 0.032 });
    let s = |l: f32, k: f32| hex(ground.at(l, c * k));
    // DESK CODE_BG BG BG2 BG3 SELECTED MENU_HOVER LINE
    let ls: [f32; 8] = if light { [0.930, 0.955, 0.988, 0.968, 0.945, 0.925, 0.905, 0.870] } else { [0.175, 0.188, 0.215, 0.248, 0.285, 0.305, 0.335, 0.325] };
    let sf: [u32; 8] = std::array::from_fn(|i| s(ls[i], if light && i == 2 { 0.4 } else { 1.0 }));
    let on = &sf[1..7];
    let ink = if light { deep } else { pale };
    let ic = ink.chroma().min(0.016);
    let text = hex(ink.at(if light { 0.25 } else { 0.925 }, ic));
    let pre = hex(ink.at(if light { 0.37 } else { 0.815 }, ic));
    let muted = readable(ink.at(if light { 0.50 } else { 0.70 }, ic), &sf[..7], 4.6, light);
    let idle = s(if light { 0.70 } else { 0.46 }, 1.2);
    // paper: the one filled button on a page, and a message of the owner's
    let pc = ink.chroma().min(if light { 0.05 } else { 0.035 });
    let (paper, paper2) = if light { (ink.at(0.29, pc), ink.at(0.38, pc)) } else { (pale.at(0.925, pc), pale.at(0.84, pc)) };
    let on_paper = if light { hex(pale.at(0.97, 0.008)) } else { s(0.20, 1.0) };
    // the pencils that mean something keep their hue in every palette: OK WARN BAD ERR_TEXT ADD_TEXT LOGO2 WAIT
    let mean: [u32; 7] = if light {
        [(0.50, 0.12, 145.0), (0.54, 0.14, 48.0), (0.51, 0.18, 27.0), (0.42, 0.14, 27.0), (0.40, 0.10, 145.0), (0.50, 0.14, 305.0), (0.55, 0.115, 88.0)].map(|(l, c, h)| readable(lch(l, c, h), on, 4.6, true))
    } else {
        std::array::from_fn(|i| readable(lab(OWN[17 + i]), on, 4.6, false))
    };
    // the palette's own pencil (links, what runs now): its strongest colour that cannot be taken for one of those
    let l = if light { 0.50 } else { 0.80 };
    let apart = |x: u32| [0, 1, 2, 6].iter().map(|i| lab(x).far(lab(mean[*i]))).fold(9.0f32, f32::min);
    stops.sort_by(|a, b| b.chroma().total_cmp(&a.chroma()));
    let tries = stops.iter().filter(|s| s.chroma() > 0.025).map(|s| s.at(l, s.chroma().clamp(0.07, 0.12)));
    let quiet = stops.iter().map(|s| s.at(if light { 0.40 } else { 0.87 }, s.chroma().min(0.045)));
    let found = tries.chain(quiet).map(|c| (c, readable(c, on, 4.6, light))).find(|(_, v)| apart(*v) >= 0.085);
    let (ac, accent) = found.unwrap_or_else(|| {
        let c = lab(OWN[15]).at(l, 0.08);
        (c, readable(c, on, 4.6, light))
    });
    let accent2 = hex(ac.at(if light { 0.60 } else { 0.66 }, ac.chroma()));
    let mut out = [0; N];
    out[..8].copy_from_slice(&sf);
    out[8..17].copy_from_slice(&[text, pre, muted, idle, hex(paper), hex(paper2), on_paper, accent, accent2]);
    out[17..24].copy_from_slice(&mean);
    // code: two more hues of the palette itself, soft, and well apart from the pencil and from each other
    let apart = |a: f32, b: f32| ((a - b).rem_euclid(360.0) - 180.0).abs();
    let hue = |c: &Lab| c.2.atan2(c.1).to_degrees();
    let mut not = vec![hue(&ac)];
    for (i, home) in [[140.0, 330.0, 40.0, 250.0], [330.0, 140.0, 40.0, 250.0]].iter().enumerate() {
        let own = stops.iter().filter(|s| s.chroma() > 0.04).map(hue);
        // (half a circle less than their distance: 180 is the same hue)
        let h = own.chain(home.iter().copied()).find(|h| not.iter().all(|n| apart(*h, *n) <= 135.0)).unwrap_or(not[0] + 180.0);
        not.push(h);
        out[24 + i] = readable(lch(if light { 0.48 } else { 0.81 }, 0.075, h), on, 4.6, light);
    }
    out
}

/// a stop as the desk shows it: the palette's colours, held where lettering still reads on them
pub fn hush(v: [f32; 3], light: bool) -> [f32; 3] {
    let c = lab(pack(v));
    unpack(hex(if light { c.at(0.90 + 0.07 * c.0, c.chroma().min(0.12) * 0.34) } else { c.at(0.145 + 0.11 * c.0, c.chroma().min(0.14) * 0.42) }))
}

// ---------------------------------------------------------------- textures
pub fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    h = (h ^ h >> 15).wrapping_mul(0xc2b2_ae3d);
    h = (h ^ h >> 13).wrapping_mul(0x27d4_eb2f);
    ((h ^ h >> 16) & 0xffff) as f32 / 65535.0
}
/// 0 at the edges of a period, 1 in its middle
pub fn tri(u: f32) -> f32 {
    1.0 - (2.0 * u.rem_euclid(1.0) - 1.0).abs()
}
/// a soft dot in the middle of each cell
pub fn dot(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let d = (x.rem_euclid(w) - w / 2.0).hypot(y.rem_euclid(h) - h / 2.0);
    (1.0 - d / r).max(0.0)
}
/// the ordered 8x8 dither, 0 to 63
pub fn bayer(x: usize, y: usize) -> f32 {
    (0..3).fold(0, |v, b| {
        let (x, y) = (x >> b & 1, y >> b & 1);
        v | (((x ^ y) << 1 | y) << (2 * (2 - b)))
    }) as f32
}
/// 3x5 letters: one octal digit a row, top first
const DIGITS: [u16; 10] = [0o75557, 0o26227, 0o71747, 0o71717, 0o55711, 0o74717, 0o74757, 0o71111, 0o75757, 0o75717];
/// . : - = + * # % @
const ASCII: [u16; 9] = [0o00002, 0o02020, 0o00700, 0o07070, 0o02720, 0o52725, 0o57575, 0o51245, 0o75747];
pub fn glyph(bits: u16, u: f32, v: f32) -> f32 {
    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
        return 0.0;
    }
    (bits >> ((4 - (v * 5.0) as u16) * 3 + 2 - (u * 3.0) as u16) & 1) as f32
}
/// how much ink a texture lays at a point (in points), `t` along the gradient: sparse at its start, dense at its end
pub fn cover(tex: &str, x: f32, y: f32, t: f32) -> f32 {
    let (tile, sharp) = match tex {
        "hatching" => (tri((x + y) * 0.70711 / 11.0), 14.0),
        "flow lines" => (tri((y + 2.4 * (x / 31.0 + y / 45.0).sin() + 1.3 * (x / 13.0 - y / 70.0).sin()) / 12.0), 14.0),
        "ring halftone" => {
            let d = (x.rem_euclid(13.0) - 6.5).hypot(y.rem_euclid(13.0) - 6.5) / 6.5;
            (if d < 0.52 { (d - 0.08) / 0.44 } else { (0.96 - d) / 0.44 }.max(0.0), 14.0)
        }
        "engraving" => {
            let l = |deg: f32, k: f32| {
                let (s, c) = deg.to_radians().sin_cos();
                tri((x * s - y * c) / 9.0) * k
            };
            (l(118.0, 1.0).max(l(140.0, 0.69)).max(l(62.0, 0.48)), 14.0)
        }
        "triangle dots" => {
            let (row, h) = ((y / 15.6).floor(), 15.6);
            let u = (x + if row.rem_euclid(2.0) == 1.0 { 9.0 } else { 0.0 }).rem_euclid(18.0) - 9.0;
            let v = y.rem_euclid(h) - h * 0.6;
            // round while small, a triangle as it grows
            let side = (v / 7.0).max((u.abs() * 0.866 - v * 0.5) / 7.0);
            (1.0 - (u.hypot(v) / 10.0).max(side * 0.9).min(1.0), 14.0)
        }
        "led matrix" => (tri(x / 13.0).min(tri(y / 13.0)), 14.0),
        "hex dots" => (dot(x, y, 13.0, 22.5, 6.5).max(dot(x + 6.5, y + 11.25, 13.0, 22.5, 6.5)), 14.0),
        "wave lines" => (tri((y + 2.6 * (x / 13.4).sin()) / 14.0), 14.0),
        "diamond dots" => (tri((x + y) * 0.70711 / 9.2).min(tri((x - y) * 0.70711 / 9.2)), 14.0),
        "halftone" => (dot(x, y, 19.8, 19.8, 9.9).max(dot(x + 9.9, y + 9.9, 19.8, 19.8, 9.9)), 14.0),
        "mezzotint" => (hash((x / 1.4) as i32, (y / 1.4) as i32), 9.0),
        "bayer dither" => ((bayer((x / 5.0) as usize, (y / 5.0) as usize) + 0.5) / 64.0, 60.0),
        "pixel dither" => (hash((x / 10.0) as i32, (y / 10.0) as i32), 60.0),
        "digits" => {
            let (cx, cy) = ((x / 16.0).floor(), (y / 16.0).floor());
            let n = hash(cx as i32, cy as i32);
            let g = glyph(DIGITS[(n * 997.0) as usize % 10], (x - cx * 16.0 - 5.0) / 6.0, (y - cy * 16.0 - 3.0) / 10.0);
            return if n < 0.12 + 0.8 * t { g } else { 0.0 };
        }
        "ascii" => {
            let (cx, cy) = ((x / 10.0).floor(), (y / 10.0).floor());
            let k = (t * 9.0 + (hash(cx as i32, cy as i32) - 0.5) * 3.0).clamp(0.0, 8.0) as usize;
            return glyph(ASCII[k], (x - cx * 10.0 - 2.0) / 6.0, (y - cy * 10.0 - 1.0) / 8.0);
        }
        "braille" => {
            let (cx, cy) = ((x / 7.0).floor(), (y / 7.0).floor());
            let d = (x - cx * 7.0 - 3.5).hypot(y - cy * 7.0 - 3.5);
            return if hash(cx as i32, cy as i32) < 0.1 + 0.8 * t { (2.2 - d).clamp(0.0, 1.0) } else { 0.0 };
        }
        _ => return 0.0,
    };
    let tile = if t < 0.5 { tile * (1.0 - 0.38 * (1.0 - 2.0 * t)) } else { tile + (1.0 - tile) * 0.38 * (2.0 * t - 1.0) };
    ((tile - 0.5) * sharp + 0.5).clamp(0.0, 1.0)
}
/// one point of a palette with a texture on it. `ink`: how strong (0.42 as the set shows it), negative = dark ink
pub fn shade(tex: &str, c: [f32; 3], x: f32, y: f32, t: f32, ink: f32) -> [f32; 3] {
    let k = ink.abs() / 0.42;
    // glass, grain, a tube and contour bands bend the colours instead of printing on them
    let bend = |g: [f32; 3]| std::array::from_fn(|i| (c[i] + (g[i] - 0.5) * k * (2.0 * c[i] * (1.0 - c[i]) + 0.06)).clamp(0.0, 1.0));
    match tex {
        "" => c,
        "film grain" => bend([0.5 + (hash(x as i32, y as i32) - 0.5) * 0.55; 3]),
        "fluted glass" => {
            let u = (x / 14.0).rem_euclid(1.0);
            let g = if u < 0.38 {
                0.36 + u / 0.38 * 0.37
            } else if u < 0.5 {
                0.73 + (u - 0.38) / 0.12 * 0.22
            } else if u < 0.62 {
                0.95 - (u - 0.5) / 0.12 * 0.46
            } else {
                0.49 - (u - 0.62) / 0.38 * 0.2
            };
            bend([g; 3])
        }
        "crt scanlines" => {
            let lit = (x / 6.0).rem_euclid(3.0) as usize;
            let dim = if y.rem_euclid(6.0) < 2.0 { 0.45 } else { 1.0 };
            bend(std::array::from_fn(|i| if i == lit { 0.85 } else { 0.45 } * dim))
        }
        "contour bands" => {
            let v = t * 7.0 + 0.16 * (x / 46.0 + (t * 7.0).floor() * 1.3).sin();
            let step = 0.10 * k * (1.0 - v.rem_euclid(1.0));
            std::array::from_fn(|i| if ink > 0.0 { c[i] + (1.0 - c[i]) * step } else { c[i] * (1.0 - step) })
        }
        _ => {
            let a = cover(tex, x, y, t) * ink.abs();
            std::array::from_fn(|i| if ink > 0.0 { c[i] + (1.0 - c[i]) * a } else { c[i] * (1.0 - a) })
        }
    }
}
/// dark ink on the palettes that are mostly pale
pub fn dark_ink(p: &Palette) -> bool {
    p.stops.iter().map(|s| lab(*s).0).sum::<f32>() / p.stops.len() as f32 > 0.76 || p.id == "moss-light"
}
/// a picture made row by row: on several cores where it is large, so that the window does not stand still for it
fn paint(size: [usize; 2], row: impl Fn(usize) -> Vec<Color32> + Sync) -> egui::ColorImage {
    let [w, h] = size;
    let n = if w * h > 60_000 { std::thread::available_parallelism().map_or(1, |n| n.get()).min(8) } else { 1 };
    let part = h.div_ceil(n);
    let row = &row;
    let px: Vec<Color32> = std::thread::scope(|s| {
        let l: Vec<_> = (1..n).map(|k| s.spawn(move || (k * part..((k + 1) * part).min(h)).flat_map(row).collect::<Vec<_>>())).collect();
        let mut px: Vec<Color32> = (0..part.min(h)).flat_map(row).collect();
        px.extend(l.into_iter().flat_map(|t| t.join().unwrap_or_default()));
        px
    });
    egui::ColorImage::new(size, px)
}
/// a picture of the palette, top to bottom; `desk` = hushed (for a light look or a dark one), for lettering to stand on
pub fn picture(p: &Palette, tex: &str, size: [usize; 2], ppp: f32, desk: Option<bool>) -> egui::ColorImage {
    let dark = dark_ink(p);
    paint(size, |j| {
        let t = (j as f32 + 0.5) / size[1] as f32;
        let c = along(p.stops, t);
        let (c, ink) = match desk {
            Some(light) => (hush(c, light), if light { -0.035 } else { 0.035 }),
            None => (c, if dark { -0.42 } else { 0.42 }),
        };
        printed(tex, c, size[0], j, ppp, t, ink)
    })
}
/// one row of it: a colour with the texture on it
fn printed(tex: &str, c: [f32; 3], w: usize, j: usize, ppp: f32, t: f32, ink: f32) -> Vec<Color32> {
    (0..w)
        .map(|i| {
            let v = pack(shade(tex, c, (i as f32 + 0.5) / ppp, (j as f32 + 0.5) / ppp, t, ink));
            Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
        })
        .collect()
}

/// how high the palette comes up behind the message box, in points
pub const GLOW: f32 = 330.0;
/// how far its upper end rises while a model works, as a part of what stands above the message box. The light at its foot stays as it is
const RISE: f32 = 0.45;
/// where the picture goes, `foot` up from its lower edge: the place and the piece of the picture for the part behind the message box
/// (`low` points, it never moves) and for the part above it, which `rise` (0 to 1) draws out upwards
pub fn glow_parts(left: f32, right: f32, foot: f32, low: f32, rise: f32, wide: f32) -> [(egui::Rect, egui::Rect); 2] {
    let (seam, cut) = (foot - low, 1.0 - low / GLOW);
    let part = |a: f32, b: f32, u: f32, v: f32| (egui::Rect::from_min_max(egui::pos2(left, a), egui::pos2(right, b)), egui::Rect::from_min_max(egui::pos2(0.0, u), egui::pos2(wide, v)));
    [part(seam - (GLOW - low) * (1.0 + RISE * rise.clamp(0.0, 1.0)), seam, 0.0, cut), part(seam, foot, cut, 1.0)]
}
/// the palette behind the message box: at its top it is the page's own ground, from there it rises like light from below.
/// Above the box it stays where every quiet word reads on it; only in the lowest `low` points, where the box stands, does it come out
pub fn glow(p: &Palette, tex: &str, size: [usize; 2], ppp: f32, light: bool, low: f32) -> egui::ColorImage {
    let ground = lab(colours(p, light, p.id == PALETTES[0].id)[2]);
    let at = |t: f32| lab(pack(along(p.stops, t)));
    // a palette that ends in the ground's own depth would have nothing to show: it is hung the other way round
    let far = |t: f32| (at(t).0 - ground.0).abs();
    let turned = far(1.0) < 0.15 && far(0.0) > far(1.0);
    paint(size, |j| {
        let t = (j as f32 + 0.5) / size[1] as f32;
        // 0 above the box, 1 behind it
        let b = ((low - (1.0 - t) * GLOW) / (low * 0.7)).clamp(0.0, 1.0);
        let b = b * b * (3.0 - 2.0 * b);
        let c = at(if turned { 1.0 - t } else { t });
        let l = if light { c.0.clamp(0.885 - 0.145 * b, 0.985) } else { c.0.clamp(ground.0, 0.365 + 0.275 * b) };
        let c = c.at(l, c.chroma().min(if light { 0.06 + 0.04 * b } else { 0.10 + 0.03 * b }));
        let s = t.powf(0.8);
        let mix = |a: f32, z: f32| a + (z - a) * s;
        let c = unpack(hex(Lab(mix(ground.0, c.0), mix(ground.1, c.1), mix(ground.2, c.2))));
        printed(tex, c, size[0], j, ppp, t, (0.02 + 0.14 * b) * s * if light { -1.0 } else { 1.0 })
    })
}
/// what does not read on the glow (the message box is its lowest `low` points, `glass` of it its own colour) or on the ground of the owner's
/// words, on every palette, light and dark, with its texture and every sixth with all of them; also a glow with nothing to see
#[cfg(test)]
pub fn unread(low: f32, glass: f32) -> Vec<String> {
    let rgb = |c: Color32| (c.r() as u32) << 16 | (c.g() as u32) << 8 | c.b() as u32;
    let mut bad: Vec<String> = vec![];
    for (n, p) in PALETTES.iter().enumerate().skip(1) {
        let texs: Vec<&str> = if n % 6 == 0 { TEXTURES.to_vec() } else { vec![p.tex] };
        for light in [false, true] {
            let c = colours(p, light, false);
            let (bg, bg2, text, muted, accent) = (c[2], c[3], c[8], c[10], c[15]);
            for tex in &texs {
                let (w, h) = (48, GLOW as usize);
                let g = glow(p, tex, [w, h], 1.0, light, low);
                let mut least = [99.0f32; 4];
                for (i, px) in g.pixels().iter().enumerate() {
                    if GLOW - (i / w) as f32 > low + 4.0 {
                        for (k, ink) in [text, muted, accent].into_iter().enumerate() {
                            least[k] = least[k].min(contrast(ink, rgb(*px)));
                        }
                    } else {
                        // (the message box over it)
                        let (a, b) = (unpack_srgb(rgb(*px)), unpack_srgb(bg2));
                        let v: [u32; 3] = std::array::from_fn(|i| (a[i] + (b[i] - a[i]) * glass).round() as u32);
                        least[3] = least[3].min(contrast(muted, v[0] << 16 | v[1] << 8 | v[2]));
                    }
                }
                if least[0] < 7.0 || least[1] < 4.5 || least[2] < 4.5 || least[3] < 4.5 {
                    bad.push(format!("{} light {light} {tex}: {least:.2?}", p.name));
                }
                let (top, foot) = (lab(rgb(g.pixels()[w / 2])), lab(rgb(g.pixels()[w * (h - 4) + w / 2])));
                if top.far(lab(bg)) >= 0.02 {
                    bad.push(format!("{} light {light} {tex}: it does not begin as the page's ground", p.name));
                }
                if foot.far(lab(bg)) < 0.09 {
                    bad.push(format!("{} light {light} {tex}: nothing to see, {:.3}", p.name, foot.far(lab(bg))));
                }
                let least = words(p, tex, [w, 300], 1.0, light).pixels().iter().map(|x| contrast(text, rgb(*x))).fold(99.0, f32::min);
                if least < 4.5 {
                    bad.push(format!("{} light {light} {tex}: own words {least:.2}", p.name));
                }
            }
        }
    }
    bad
}
#[cfg(test)]
fn unpack_srgb(v: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (v >> s & 255) as f32)
}
/// the palette as the owner's own words stand on it: its colours, all at a depth on which they read
pub fn words(p: &Palette, tex: &str, size: [usize; 2], ppp: f32, light: bool) -> egui::ColorImage {
    paint(size, |j| {
        let t = (j as f32 + 0.5) / size[1] as f32;
        let c = lab(pack(along(p.stops, t)));
        let (l, ch) = if light { (0.80 + 0.10 * c.0, 0.10) } else { (0.36 + 0.12 * c.0, 0.125) };
        let c = unpack(hex(c.at(l, c.chroma().min(ch))));
        printed(tex, c, size[0], j, ppp, t, if light { -0.05 } else { 0.06 })
    })
}

// ---------------------------------------------------------------- the logo
/// the two colours the logo blends: its first ones for Vabrik's own palette, else two of the palette's, light enough for the
/// dark letter on them
pub fn logo_colours(p: &Palette) -> (u32, u32) {
    if p.id == PALETTES[0].id {
        return (0x7aa2ff, 0xb58cf5);
    }
    let mut v: Vec<Lab> = p.stops.iter().map(|s| lab(*s)).collect();
    v.sort_by(|a, b| b.chroma().total_cmp(&a.chroma()));
    let lift = |c: Lab| c.at(c.0.clamp(0.68, 0.86), (c.chroma() * 1.15).min(0.17));
    let a = lift(v[0]);
    let b = v[1..].iter().map(|c| lift(*c)).max_by(|x, y| x.far(a).total_cmp(&y.far(a))).unwrap_or(a);
    // two stops much alike: the second a step lighter
    let b = if b.far(a) < 0.08 { Lab((a.0 + 0.12).min(0.92), b.1, b.2) } else { b };
    (hex(a), hex(b))
}
/// the logo's tile by night: a dark one with a touch of the palette
pub fn logo_night(p: &Palette) -> u32 {
    if p.id == PALETTES[0].id { 0x1a202c } else { hex(lab(logo_colours(p).0).at(0.245, 0.024)) }
}
#[path = "logo.rs"]
pub mod logo;
/// the logo, `n` pixels square, in a palette's colours. `bold`: for a small place; `night`: for a dark look; `t`: the moment of
/// its show (logo.rs)
pub fn logo_rgba(palette: usize, n: usize, bold: bool, night: bool, t: f32) -> Vec<u8> {
    let p = &PALETTES[palette];
    let (a, b) = logo_colours(p);
    logo::rgba(&logo::Loom::of(n as f32, bold), n, unpack(a), unpack(b), night.then(|| unpack(logo_night(p))), t)
}
/// the picture for the taskbar and the window's corner: by day, since the taskbar does not follow the look. Windows makes it
/// smaller itself: 96 points give whole ones at 24, 32 and 48
#[allow(dead_code)]
pub fn logo_icon(palette: usize) -> (Vec<u8>, usize) {
    let (a, b) = logo_colours(&PALETTES[palette]);
    (logo::rgba(&logo::Loom::of(96.0, true), 96, unpack(a), unpack(b), None, logo::STILL), 96)
}
