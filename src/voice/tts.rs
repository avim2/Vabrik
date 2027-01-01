// Kokoro-82M v1.0 (ONNX, Apache-2.0) through ONNX Runtime on the CPU (Microsoft's own onnxruntime.dll, loaded at run
// time). The Desk voice is a blend of four of Kokoro's voices, averaged row by row; it is no single speaker and is never
// cloned from anyone. 24 kHz out; the effect chain (fx.rs) runs after.
use super::g2p::{self, G2p};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const SR: u32 = 24000;
/// the original blend: weights of Kokoro's voices (sum 1.0). Never one voice alone.
pub const BLEND_V1: &[(&str, f32)] = &[("am_michael", 0.40), ("am_fenrir", 0.30), ("bm_george", 0.20), ("am_puck", 0.10)];
pub const BLEND_FILE: &str = "desk-voice-v1.bin";
const ROWS: usize = 510;
const DIM: usize = 256;
/// Kokoro's context: 510 tokens plus a pad at each end
const MAX_TOKENS: usize = 500;

static ENV: OnceLock<Result<ort::environment::Environment, String>> = OnceLock::new();

pub(crate) fn env(dll: &Path) -> Result<&'static ort::environment::Environment, String> {
    ENV.get_or_init(|| {
        let b = ort::init_from(dll).map_err(|e| format!("ONNX Runtime ({}): {}", dll.display(), e))?;
        b.with_name("vabrik-voice").with_telemetry(false).build().map_err(|e| format!("ONNX Runtime: {}", e))
    })
    .as_ref()
    .map_err(|e| e.clone())
}

pub struct Tts {
    session: ort::session::Session,
    vocab: HashMap<char, i64>,
    /// the voice, [510][256], and whose it is (None: the robot's blend)
    style: Vec<f32>,
    voice: Option<String>,
    pub g2p: G2p,
}

/// read a Kokoro voice file: raw little-endian float32 [510, 1, 256]
pub fn read_voice(p: &Path) -> Result<Vec<f32>, String> {
    let b = std::fs::read(p).map_err(|e| format!("{}: {}", p.display(), e))?;
    if b.len() != ROWS * DIM * 4 {
        return Err(format!("{}: {} bytes, expected {}", p.display(), b.len(), ROWS * DIM * 4));
    }
    Ok(b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
}

/// the weighted average of the blend's voices, row by row
pub fn blend(voices_dir: &Path, weights: &[(&str, f32)]) -> Result<Vec<f32>, String> {
    let total: f32 = weights.iter().map(|w| w.1).sum();
    if weights.len() < 2 || weights.iter().any(|w| w.1 >= 0.95 * total) {
        return Err("the Desk voice is a blend of several voices, never one voice alone".into());
    }
    let mut out = vec![0f32; ROWS * DIM];
    for (name, w) in weights {
        let v = read_voice(&voices_dir.join(format!("{}.bin", name)))?;
        for (o, x) in out.iter_mut().zip(v.iter()) {
            *o += x * w / total;
        }
    }
    Ok(out)
}

pub fn write_voice(p: &Path, v: &[f32]) -> Result<(), String> {
    let mut b = Vec::with_capacity(v.len() * 4);
    for x in v {
        b.extend_from_slice(&x.to_le_bytes());
    }
    std::fs::write(p, b).map_err(|e| format!("{}: {}", p.display(), e))
}

/// the robot's blend of four voices: made once and kept (desk-voice-v1.bin); made again if missing
fn robot(models: &Path) -> Result<Vec<f32>, String> {
    let bf = models.join(BLEND_FILE);
    if let Ok(v) = read_voice(&bf) {
        return Ok(v);
    }
    let v = blend(&models.join("voices"), BLEND_V1)?;
    write_voice(&bf, &v)?;
    Ok(v)
}

pub struct Paths {
    pub models: PathBuf,
    pub dll: PathBuf,
}

/// what is missing for the small voice, without loading anything
pub fn lacks(p: &Paths) -> Option<String> {
    if !p.dll.is_file() {
        return Some(format!("The voice: {} is not there", p.dll.display()));
    }
    ["model.onnx", "config.json", "us_silver.json", "us_gold.json"].iter().any(|f| !p.models.join(f).is_file()).then(|| "The voice is not on this PC yet. The voice settings on the PC download it, 0.3 GB.".into())
}

impl Tts {
    pub fn load(p: &Paths, threads: usize) -> Result<Tts, String> {
        if let Some(e) = lacks(p) {
            return Err(e);
        }
        let env = env(&p.dll)?;
        let cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p.models.join("config.json")).map_err(|e| format!("config.json: {}", e))?).map_err(|e| format!("config.json: {}", e))?;
        let mut vocab = HashMap::new();
        for (k, v) in cfg["vocab"].as_object().ok_or("config.json has no vocab")? {
            if let (Some(c), Some(i)) = (k.chars().next(), v.as_i64()) {
                if k.chars().count() == 1 {
                    vocab.insert(c, i);
                }
            }
        }
        let style = robot(&p.models)?;
        let session = ort::session::Session::builder(env)
            .map_err(|e| format!("ONNX session: {}", e))?
            .with_intra_threads(threads)
            .map_err(|e| format!("ONNX threads: {}", e))?
            .commit_from_file(p.models.join("model.onnx"))
            .map_err(|e| format!("Kokoro model: {}", e))?;
        let g2p = G2p::load(&p.models)?;
        Ok(Tts { session, vocab, style, voice: None, g2p })
    }

    pub fn phonemes(&self, text: &str) -> String {
        self.g2p.phonemize(text)
    }

    /// speak with one of Kokoro's own voices (its file name), or with the robot's blend (None)
    pub fn set_voice(&mut self, models: &Path, one: Option<&str>) -> Result<(), String> {
        if self.voice.as_deref() == one {
            return Ok(());
        }
        self.style = match one {
            Some(v) => read_voice(&models.join("voices").join(format!("{}.bin", v)))?,
            None => robot(models)?,
        };
        self.voice = one.map(String::from);
        Ok(())
    }

    /// one sentence -> 24 kHz samples. Long sentences are cut at commas / spaces to fit Kokoro's context.
    pub fn synth(&mut self, text: &str, speed: f32) -> Result<Vec<f32>, String> {
        self.synth_paced(text, speed, false)
    }

    /// the same; `apart` speaks each stressed word on its own, with a short stop after it (the robot's delivery)
    pub fn synth_paced(&mut self, text: &str, speed: f32, apart: bool) -> Result<Vec<f32>, String> {
        let mut ph = self.phonemes(text);
        if apart {
            ph = words_apart(&ph);
        }
        let mut out = vec![];
        for chunk in chunk_phonemes(&ph, MAX_TOKENS) {
            let ids = g2p::ids(&self.vocab, &chunk);
            if ids.is_empty() {
                continue;
            }
            out.extend(self.synth_ids(&ids, speed)?);
        }
        Ok(out)
    }

    fn synth_ids(&mut self, ids: &[i64], speed: f32) -> Result<Vec<f32>, String> {
        let n = ids.len().min(ROWS - 1);
        let mut toks = Vec::with_capacity(n + 2);
        toks.push(0i64);
        toks.extend_from_slice(&ids[..n]);
        toks.push(0);
        let row = &self.style[n * DIM..(n + 1) * DIM];
        let t_ids = ort::value::Tensor::from_array(([1usize, toks.len()], toks)).map_err(|e| e.to_string())?;
        let t_style = ort::value::Tensor::from_array(([1usize, DIM], row.to_vec())).map_err(|e| e.to_string())?;
        let t_speed = ort::value::Tensor::from_array(([1usize], vec![speed])).map_err(|e| e.to_string())?;
        let outs = self.session.run(ort::inputs!["input_ids" => t_ids, "style" => t_style, "speed" => t_speed]).map_err(|e| format!("Kokoro: {}", e))?;
        let (_, data) = outs[0].try_extract_tensor::<f32>().map_err(|e| format!("Kokoro output: {}", e))?;
        Ok(data.to_vec())
    }
}

/// a comma after every stressed word that has none, so that each group of words stands alone
pub fn words_apart(ph: &str) -> String {
    let words: Vec<&str> = ph.split_whitespace().collect();
    let mut out = String::new();
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(w);
        if i + 1 < words.len() && w.contains('ˈ') && w.chars().last().is_some_and(|c| c.is_alphabetic() || c == 'ː') && !",;:.!?—…".contains(words[i + 1]) {
            out.push(',');
        }
    }
    out
}

/// split a phoneme string into pieces under `max` symbols, at punctuation first, then at spaces
pub fn chunk_phonemes(ph: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = ph.chars().collect();
    if chars.len() <= max {
        return vec![ph.to_string()];
    }
    let mut out = vec![];
    let mut start = 0;
    while start < chars.len() {
        if chars.len() - start <= max {
            out.push(chars[start..].iter().collect());
            break;
        }
        let end = start + max;
        let window = &chars[start..end];
        let cut = window.iter().rposition(|c| ",;:.!?—".contains(*c)).filter(|&i| i > max / 3).map(|i| i + 1).or_else(|| window.iter().rposition(|c| *c == ' ').filter(|&i| i > 0)).unwrap_or(max);
        out.push(chars[start..start + cut].iter().collect::<String>().trim().to_string());
        start += cut;
    }
    out.into_iter().filter(|s| !s.is_empty()).collect()
}
