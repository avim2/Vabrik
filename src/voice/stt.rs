// Speech to text: whisper.cpp (large-v3-turbo q5_0, MIT) through whisper-rs, on the GPU (Vulkan) or the CPU.
// Silero VAD (ggml-silero-v6.2.0, MIT) through whisper.cpp's own VAD API: no second runtime.
use std::path::Path;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState, WhisperVadContext, WhisperVadContextParams, WhisperVadParams};

pub const SR: u32 = 16000;
pub const WHISPER_FILE: &str = "ggml-large-v3-turbo-q5_0.bin";
pub const VAD_FILE: &str = "ggml-silero-v6.2.0.bin";

pub struct Stt {
    _ctx: WhisperContext,
    state: WhisperState,
    pub gpu: bool,
    threads: i32,
}

pub fn quiet_logs() {
    whisper_rs::install_logging_hooks();
}

/// vulkan-1.dll comes with every graphics driver; without it the library behind Whisper cannot be entered at all (build.rs)
pub fn needs_vulkan() -> Result<(), String> {
    let vk: Vec<u16> = "vulkan-1.dll\0".encode_utf16().collect();
    if unsafe { windows_sys::Win32::System::LibraryLoader::LoadLibraryW(vk.as_ptr()) }.is_null() {
        return Err("Voice needs a graphics driver with Vulkan, and this PC has none.".into());
    }
    Ok(())
}

/// what is missing for hearing, without loading anything
pub fn lacks(models: &Path) -> Option<String> {
    if let Err(e) = needs_vulkan() {
        return Some(e);
    }
    [WHISPER_FILE, VAD_FILE].iter().map(|f| models.join(f)).find(|p| !p.is_file()).map(|p| format!("Whisper model {}: it is not there", p.display()))
}

impl Stt {
    pub fn load(models: &Path, gpu: bool, threads: i32) -> Result<Stt, String> {
        needs_vulkan()?;
        quiet_logs();
        let p = models.join(WHISPER_FILE);
        let mut cp = WhisperContextParameters::default();
        cp.use_gpu = gpu;
        cp.flash_attn = gpu;
        let ctx = WhisperContext::new_with_params(&p, cp).map_err(|e| format!("Whisper model {}: {:?}", p.display(), e))?;
        let state = ctx.create_state().map_err(|e| format!("Whisper state: {:?}", e))?;
        Ok(Stt { _ctx: ctx, state, gpu, threads })
    }

    /// 16 kHz mono -> text. `prompt` biases spellings (project and model names, file names on the board).
    pub fn transcribe(&mut self, pcm: &[f32], prompt: &str) -> Result<String, String> {
        if pcm.len() < SR as usize / 5 {
            return Ok(String::new());
        }
        // whisper wants at least 1 s; pad short turns with silence
        let mut buf;
        let audio = if pcm.len() < SR as usize + SR as usize / 10 {
            buf = pcm.to_vec();
            buf.resize(SR as usize + SR as usize / 5, 0.0);
            &buf[..]
        } else {
            pcm
        };
        let mut fp = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        fp.set_language(Some("en"));
        fp.set_n_threads(self.threads);
        fp.set_translate(false);
        fp.set_no_context(true);
        fp.set_no_timestamps(true);
        fp.set_single_segment(audio.len() < SR as usize * 20);
        fp.set_suppress_blank(true);
        fp.set_suppress_nst(true);
        fp.set_temperature(0.0);
        fp.set_print_progress(false);
        fp.set_print_realtime(false);
        fp.set_print_special(false);
        fp.set_print_timestamps(false);
        if !prompt.trim().is_empty() {
            fp.set_initial_prompt(prompt);
        }
        // on the CPU the encoder's fixed 30 s window dominates: encode only the turn's length (at least 10 s; shorter
        // windows make Whisper repeat itself), and cap the tokens at a fast speaker's rate for that length
        let secs = audio.len() as f32 / SR as f32;
        if !self.gpu && secs < 20.0 {
            fp.set_audio_ctx((((secs + 2.0).max(10.0)) * 50.0) as i32);
        }
        fp.set_max_tokens((secs * 6.0) as i32 + 12);
        self.state.full(fp, audio).map_err(|e| format!("Whisper: {:?}", e))?;
        let mut text = String::new();
        for seg in self.state.as_iter() {
            if let Ok(s) = seg.to_str_lossy() {
                text.push_str(&s);
            }
        }
        Ok(text.trim().to_string())
    }
}

/// a word as it was said: from and to in seconds, and its letters (with a blank in front where a new word begins)
pub type Timed = (f32, f32, String);
impl Stt {
    /// up to half a minute at 16 kHz -> its words with their times, and the language ("en"; None: recognised)
    pub fn timed(&mut self, pcm: &[f32], lang: Option<&str>) -> Result<(Vec<Timed>, String), String> {
        let mut x = pcm.to_vec();
        x.resize(x.len().max(SR as usize * 6 / 5), 0.0);
        let long = x.len() as f32 / SR as f32;
        let mut fp = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        fp.set_language(lang);
        fp.set_n_threads(self.threads);
        fp.set_translate(false);
        fp.set_no_context(true);
        fp.set_token_timestamps(true);
        fp.set_suppress_blank(true);
        fp.set_suppress_nst(true);
        fp.set_temperature(0.0);
        fp.set_print_progress(false);
        fp.set_print_realtime(false);
        fp.set_print_special(false);
        fp.set_print_timestamps(false);
        fp.set_max_tokens((long * 10.0) as i32 + 30);
        self.state.full(fp, &x).map_err(|e| format!("Whisper: {:?}", e))?;
        let lang = whisper_rs::get_lang_str(self.state.full_lang_id_from_state()).unwrap_or("en").to_string();
        // (a letter can be spread over two pieces: they are put together as bytes)
        let mut l: Vec<(f32, f32, Vec<u8>)> = vec![];
        for seg in self.state.as_iter() {
            for t in (0..seg.n_tokens()).filter_map(|i| seg.get_token(i)) {
                let (d, b) = (t.token_data(), t.to_bytes().unwrap_or_default());
                // (what stands for a time or for the end is no word)
                if b.is_empty() || b.starts_with(b"[_") || b.starts_with(b"<|") {
                    continue;
                }
                let (a, z) = ((d.t0 as f32 / 100.0).clamp(0.0, long), (d.t1 as f32 / 100.0).clamp(0.0, long));
                match l.last_mut().filter(|w| b[0] != b' ' && (b[0].is_ascii() || std::str::from_utf8(&w.2).is_err())) {
                    Some(w) => {
                        w.1 = w.1.max(z);
                        w.2.extend(b);
                    }
                    None => l.push((a, z.max(a), b.to_vec())),
                }
            }
        }
        Ok((l.into_iter().map(|(a, z, b)| (a, z, String::from_utf8_lossy(&b).into_owned())).filter(|w| !w.2.trim().is_empty()).collect(), lang))
    }
}

/// Silero through whisper.cpp: speech probability per 32 ms frame, and finished segments
pub struct Vad {
    ctx: WhisperVadContext,
}

#[derive(Debug, Clone, Copy)]
pub struct Seg {
    pub start_s: f32,
    pub end_s: f32,
}

impl Vad {
    pub fn load(models: &Path) -> Result<Vad, String> {
        needs_vulkan()?;
        quiet_logs();
        let p = models.join(VAD_FILE);
        let mut cp = WhisperVadContextParams::default();
        cp.set_use_gpu(false);
        cp.set_n_threads(2);
        let ctx = WhisperVadContext::new(&p.to_string_lossy(), cp).map_err(|e| format!("VAD model {}: {:?}", p.display(), e))?;
        Ok(Vad { ctx })
    }
    /// per-frame speech probabilities (512 samples = 32 ms per frame at 16 kHz)
    pub fn probs(&mut self, pcm: &[f32]) -> Result<Vec<f32>, String> {
        if pcm.len() < 512 {
            return Ok(vec![]);
        }
        self.ctx.detect_speech(pcm).map_err(|e| format!("VAD: {:?}", e))?;
        Ok(self.ctx.probabilities().to_vec())
    }
    /// speech segments in a whole buffer (seconds)
    pub fn segments(&mut self, pcm: &[f32], min_silence_ms: i32) -> Result<Vec<Seg>, String> {
        let mut vp = WhisperVadParams::new();
        vp.set_threshold(0.5);
        vp.set_min_speech_duration(250);
        vp.set_min_silence_duration(min_silence_ms);
        vp.set_speech_pad(30);
        let segs = self.ctx.segments_from_samples(vp, pcm).map_err(|e| format!("VAD: {:?}", e))?;
        // whisper.cpp reports VAD timestamps in centiseconds
        Ok(segs.map(|s| Seg { start_s: s.start / 100.0, end_s: s.end / 100.0 }).collect())
    }
}
