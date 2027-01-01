// Voice chat: push-to-talk or hands-free speech in (local Whisper), replies read out by the voice the owner
// chose (voices.rs): a small one (Kokoro, in this process), a natural one (Ming, natural.rs) or the robot (Kokoro and effects).
// Everything runs on this PC and no service is called. Only natural.rs starts a program and opens a connection, both on this PC.
// It only turns speech into an ordinary chat message and a reply into audio; it adds no tool, permission or path for a
// model. Only the role the owner talks to (the architect, or the single agent of a plain session) speaks; approval cards
// are announced, never answered by voice. Transcripts are kept as text; audio is not kept (and never for a private folder).
#[cfg(feature = "voice")]
pub mod analysis;
pub mod g2p;
pub mod cards;
pub mod keep;
pub mod route;
pub mod text;
pub mod wav;
#[cfg(feature = "voice")]
pub mod audio;
#[cfg(feature = "voice")]
pub mod engine;
#[cfg(feature = "voice")]
pub mod fx;
#[cfg(feature = "voice")]
pub mod natural;
#[cfg(feature = "voice")]
pub mod robot;
#[cfg(feature = "voice")]
pub mod sounds;
#[cfg(feature = "voice")]
pub mod stt;
#[cfg(feature = "voice")]
pub mod tts;
#[cfg(feature = "voice")]
pub mod tool;
#[cfg(feature = "voice")]
pub mod voices;

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// where the models and ONNX Runtime live: <LLM root>\voice (QD_VOICE_DIR overrides)
pub fn voice_dir(llm_root: &Path) -> PathBuf {
    match std::env::var("QD_VOICE_DIR") {
        Ok(s) if !s.is_empty() => PathBuf::from(s),
        _ => llm_root.join("voice"),
    }
}
pub fn models_dir(llm_root: &Path) -> PathBuf {
    voice_dir(llm_root).join("models")
}
pub fn ort_dll(llm_root: &Path) -> PathBuf {
    voice_dir(llm_root).join(crate::os::rel(r"runtime\ort\onnxruntime-win-x64-1.32.0\lib\onnxruntime.dll"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Mode {
    #[default]
    PushToTalk,
    HandsFree,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SttDevice {
    /// the GPU (Vulkan) unless Qwen mode is on; the CPU then
    #[default]
    Auto,
    Gpu,
    Cpu,
}

/// how the robot sounds
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Style {
    /// several flat notes at once, like the robot in the owner's clip
    #[default]
    Stacked,
    /// the same, deeper and rougher
    Heavy,
    /// the same, with the natural-height voice in front: easier to listen to for long
    Clear,
    /// one voice with its own melody (the first version)
    Plain,
}
impl Style {
    pub const ALL: [(Style, &'static str, &'static str); 4] = [
        (Style::Stacked, "Stacked", "Three deep, flat voices at once in a metal body, slow and word by word"),
        (Style::Heavy, "Heavy", "Deeper, slower and rougher"),
        (Style::Clear, "Clear", "The highest voice in front, at normal speed: easier to listen to for long"),
        (Style::Plain, "Plain", "One voice with a natural melody"),
    ];
    #[cfg(feature = "voice")]
    pub fn stack(self, pitch: f32, metal: f32, human: f32, edge: f32) -> Option<robot::Stack> {
        let s = match self {
            // the numbers measured on the clip
            Style::Stacked => robot::Stack { base: 80.0, contour: 0.35, layers: vec![(0.0, 1.4), (4.0, 1.0), (8.0, 0.4)], formant_st: -1.0, drive: 1.4, tail: 0.2, wander: 0.12, deep: 1.0, stop: 0.15, sharp: 1.4, metal, human, edge },
            // lower, an octave more underneath, harder driven
            Style::Heavy => robot::Stack { base: 70.0, contour: 0.2, layers: vec![(-12.0, 0.5), (0.0, 1.5), (4.0, 1.0), (8.0, 0.4)], formant_st: -2.5, drive: 2.6, tail: 0.26, wander: 0.16, deep: 1.0, stop: 0.2, sharp: 1.5, metal, human, edge },
            Style::Clear => robot::Stack { base: 86.0, contour: 0.5, layers: vec![(0.0, 0.6), (4.0, 0.6), (8.0, 1.2)], formant_st: -0.5, drive: 1.1, tail: 0.1, wander: 0.08, deep: 0.3, stop: 0.0, sharp: 1.2, metal, human, edge },
            Style::Plain => return None,
        };
        let k = human.clamp(0.0, 1.0);
        Some(robot::Stack { base: s.base * 2f32.powf(pitch / 12.0), contour: s.contour * k, wander: s.wander * (0.3 + 0.7 * k), ..s })
    }
    /// (speed against the owner's setting, each word on its own)
    pub fn delivery(self) -> (f32, bool) {
        match self {
            Style::Stacked => (0.86, true),
            Style::Heavy => (0.8, true),
            Style::Clear | Style::Plain => (1.0, false),
        }
    }
}

/// the owner's voice settings (state\voice\settings.json)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub mode: Mode,
    /// microphone and speaker by name ("" = Windows default)
    pub mic: String,
    pub speaker: String,
    /// which voice (voices.rs): "" = the best one this PC can run
    pub voice: String,
    /// how fast it speaks (0.8-1.3)
    pub speed: f32,
    /// the owner's pitch tweak in semitones (-3..+3)
    pub pitch: f32,
    /// the robot's effects
    pub effects: bool,
    pub style: Style,
    /// robot styles: how much metal body (0-1.5), and how much of the speaking person is left (0-1)
    pub metal: f32,
    pub human: f32,
    /// robot styles: how much the voice cuts through (0-1)
    pub clarity: f32,
    /// hands-free: silence that ends a turn (ms)
    pub silence_ms: u32,
    /// the recognised text lands in the message box for an edit; Enter sends
    pub review: bool,
    /// read replies aloud
    pub speak: bool,
    /// a spoken yes or no answers a card (cards.rs)
    pub cards: bool,
    /// keep each spoken turn's audio for this many days (0 = never); never for a private folder
    pub keep_audio_days: u32,
    pub stt: SttDevice,
    /// "word = respelling" lines for names the voice says wrongly
    pub respell: String,
    /// "heard = meant" lines applied to recognised text (e.g. "vabrick = Vabrik")
    pub replace: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            mode: Mode::PushToTalk,
            mic: String::new(),
            speaker: String::new(),
            voice: String::new(),
            speed: 1.0,
            pitch: 0.0,
            effects: true,
            style: Style::Stacked,
            metal: 0.7,
            human: 0.1,
            clarity: 1.0,
            silence_ms: 700,
            review: false,
            speak: true,
            cards: false,
            keep_audio_days: 0,
            stt: SttDevice::Auto,
            respell: String::new(),
            replace: "vabrick = Vabrik\nquen = Qwen\nqueen = Qwen".into(),
        }
    }
}

impl Settings {
    pub fn load(state_dir: &Path) -> Settings {
        std::fs::read_to_string(state_dir.join("voice").join("settings.json")).ok().and_then(|s| serde_json::from_str(&s).ok()).map(Settings::today).unwrap_or_default()
    }
    /// settings from the time when it was called Open Desk: the line that wrote that name writes the present one
    fn today(mut self) -> Settings {
        self.replace = self.replace.replace("open desk = Open Desk", "vabrick = Vabrik");
        self
    }
    pub fn save(&self, state_dir: &Path) -> Result<(), String> {
        let d = state_dir.join("voice");
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        // (by way of the text, or 0.7 would stand there as 0.699999988)
        let v = serde_json::to_string(self).and_then(|s| serde_json::from_str(&s)).map_err(|e| e.to_string())?;
        crate::store::write_json(&d.join("settings.json"), &v).map_err(|e| e.to_string())
    }
    /// the owner's replace list on recognised text (whole words, case-insensitive)
    pub fn apply_replace(&self, text: &str) -> String {
        let mut out = text.to_string();
        for line in self.replace.lines() {
            let Some((a, b)) = line.split_once('=') else { continue };
            let (a, b) = (a.trim(), b.trim());
            if a.is_empty() {
                continue;
            }
            out = replace_words(&out, a, b);
        }
        out
    }
}

fn replace_words(s: &str, from: &str, to: &str) -> String {
    // (letter by letter: a small letter may be longer than its capital, and then places in the one text are not places in the other)
    let low = |c: char| c.to_lowercase().collect::<String>();
    let f: Vec<String> = from.chars().map(low).collect();
    let at: Vec<(usize, char)> = s.char_indices().collect();
    let mut out = String::new();
    let (mut i, mut n) = (0, 0);
    while n + f.len() <= at.len() {
        if f.is_empty() || !at[n..n + f.len()].iter().zip(&f).all(|(c, w)| low(c.1) == *w) {
            n += 1;
            continue;
        }
        let (st, en) = (at[n].0, at.get(n + f.len()).map_or(s.len(), |x| x.0));
        let before_ok = n == 0 || !at[n - 1].1.is_alphanumeric();
        let after_ok = at.get(n + f.len()).is_none_or(|c| !c.1.is_alphanumeric());
        n += f.len();
        out.push_str(&s[i..st]);
        if before_ok && after_ok {
            out.push_str(to);
        } else {
            out.push_str(&s[st..en]);
        }
        i = en;
    }
    out.push_str(&s[i..]);
    out
}

/// what the engine tells the window
#[derive(Debug, Clone)]
pub enum Event {
    /// everything the voice needs is on this PC; nothing of it is in memory yet
    Ready,
    /// Whisper (`ear`) or the small voice was just fetched into memory, and how long that took
    Loaded { ear: bool, ms: u64 },
    Error(String),
    /// the microphone opened / closed
    Listening(bool),
    /// a level for the meter (0..1)
    Level(f32),
    /// speech started (hands-free) or the talk key went down
    TurnStart,
    /// the turn ended; recognising
    TurnEnd { audio_ms: u64 },
    /// somebody still speaks: phrase `n` of this turn reads like this so far (`whole`: it will not change any more)
    Part { turn: u64, n: u32, text: String, whole: bool },
    /// a speaker or microphone that was not there is there now
    Again,
    /// nothing was said for a minute: the microphone goes off by itself
    Quiet,
    /// recognised text, and how long from the end of speech to the text. `turn`: the number of the talk key's turn, 0 hands-free
    Heard { turn: u64, text: String, stt_ms: u64, audio: Vec<f32> },
    /// the voice started a sentence (index in the reply), the time from the text to its first audio
    Speaking { id: u64, idx: usize, first_audio_ms: Option<u64> },
    /// all queued speech played
    SpokeAll { id: u64 },
    /// playback stopped early by the owner's speech or the talk key, at sentence `idx` of reply `id`
    Interrupted { id: u64, idx: usize },
}

/// the seam for the phone (Android app over odlink): a microphone and a speaker somewhere else. Not built yet: the phone
/// would send 16 kHz PCM frames as a `voice_in` phone op and play `voice_out` frames; the PC runs Whisper and Kokoro.
pub trait RemoteAudio: Send {
    /// 16 kHz mono frames from the remote microphone since the last call
    fn take_input(&mut self) -> Vec<f32>;
    /// 48 kHz mono samples for the remote speaker
    fn play(&mut self, samples: &[f32]);
    /// stop the remote speaker now (barge-in)
    fn stop(&mut self);
}

#[cfg(test)]
mod tests {
    #[test]
    fn replace_list() {
        let s = super::Settings::default();
        assert_eq!(s.apply_replace("vabrick runs quen"), "Vabrik runs Qwen");
        let old = super::Settings { replace: "open desk = Open Desk\nmine = Yours".into(), ..Default::default() }.today();
        assert_eq!(old.replace, "vabrick = Vabrik\nmine = Yours");
        assert_eq!(s.apply_replace("vabricks"), "vabricks");
        // (its small letter is longer than itself)
        assert_eq!(s.apply_replace("\u{130}\u{130} say quen, Quen"), "\u{130}\u{130} say Qwen, Qwen");
    }
}
