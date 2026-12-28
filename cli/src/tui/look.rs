// The colours of the owner's palette, as the running Vabrik says them ("colours" of its look). Without them: Vabrik's own.
use serde_json::Value;

type C = [u8; 3];
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub bg: C,
    /// a little lighter: what is chosen, a box
    pub bg2: C,
    pub chosen: C,
    pub line: C,
    pub text: C,
    pub muted: C,
    pub accent: C,
    pub accent2: C,
    pub blue: C,
    pub green: C,
    pub warn: C,
    pub red: C,
    /// something waits for the owner, and nothing else
    pub wait: C,
    pub code: C,
}
const fn c(v: u32) -> C {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}
impl Default for Look {
    fn default() -> Look {
        Look { bg: c(0x141b19), bg2: c(0x1a2321), chosen: c(0x22302c), line: c(0x3a4844), text: c(0xe8e6dc), muted: c(0x93a09a), accent: c(0x8cc4db), accent2: c(0x5e9db8), blue: c(0x8cc4db), green: c(0x8fc28b), warn: c(0xdc9355), red: c(0xe87a6c), wait: c(0xf6c862), code: c(0xd8b3cd) }
    }
}
impl Look {
    pub fn of(v: &Value) -> Look {
        let d = Look::default();
        let g = |k: &str, d: C| v[k].as_u64().map_or(d, |v| c(v as u32));
        let mix = |a: C, b: C| [0, 1, 2].map(|i| ((a[i] as u16 * 6 + b[i] as u16 * 4) / 10) as u8);
        let (line, muted) = (g("LINE", c(0x2b3633)), g("MUTED", d.muted));
        Look {
            bg: g("BG", d.bg),
            bg2: g("BG2", d.bg2),
            chosen: g("SELECTED", d.chosen),
            // (a line of the window is too faint as a letter)
            line: mix(line, muted),
            text: g("TEXT", d.text),
            muted,
            accent: g("ACCENT", d.accent),
            accent2: g("ACCENT2", d.accent2),
            blue: g("ACCENT", d.blue),
            green: g("OK", d.green),
            warn: g("WARN", d.warn),
            red: g("BAD", d.red),
            wait: g("WAIT", d.wait),
            code: g("CODE_NUM", d.code),
        }
    }
}
