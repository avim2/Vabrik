// `vabrik --voice-tool <cmd> ...`: the voice workbench (no window, nothing sent anywhere).
//   phonemes "<text>"                       the G2P output
//   render <out.wav> "<text>" [--raw] [--pitch st] [--formant st] [--contour x] [--speed s] [--sr 44100]
//   measure <file.wav>                      the analyze.py numbers, in Rust
//   roundtrip "<text>" [--cpu]              Desk voice -> Whisper, with times
//   devices                                 microphones and speakers
use super::*;
use std::time::Instant;

fn flag(args: &[String], k: &str) -> Option<String> {
    args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned()
}

pub fn base_fx(pitch_tweak: f32) -> fx::FxParams {
    let mut p = fx::FxParams::default();
    p.pitch_st = DESK_PITCH_ST + pitch_tweak;
    p.formant_st = DESK_FORMANT_ST;
    p.contour = DESK_CONTOUR;
    p
}

/// the Desk voice's tuning, measured against the clip's numbers with voice\tools\analyze.py (it has the
/// table): the blend's median is already about 137 Hz, so the shift is small; the contour is widened 1.4x for the
/// clip's expressiveness; formants down 1 semitone for a larger, slightly synthetic body
pub const DESK_PITCH_ST: f32 = -1.5;
pub const DESK_FORMANT_ST: f32 = -1.0;
pub const DESK_CONTOUR: f32 = 1.4;

pub fn run(args: &[String]) -> i32 {
    let llm = crate::util::find_llmroot();
    let i = args.iter().position(|a| a == "--voice-tool").unwrap_or(0);
    let cmd = args.get(i + 1).cloned().unwrap_or_default();
    let rest: Vec<String> = args[(i + 2).min(args.len())..].to_vec();
    let paths = tts::Paths { models: models_dir(&llm), dll: ort_dll(&llm) };
    match cmd.as_str() {
        "phonemes" => {
            let g = match g2p::G2p::load(&paths.models) {
                Ok(g) => g,
                Err(e) => {
                    println!("{}", e);
                    return 1;
                }
            };
            println!("{}", g.phonemize(rest.first().map(|s| s.as_str()).unwrap_or("")));
            0
        }
        "render" => {
            let (Some(out), Some(text)) = (rest.first(), rest.get(1)) else {
                println!("render <out.wav> \"<text>\"");
                return 2;
            };
            let t0 = Instant::now();
            let mut tts = match tts::Tts::load(&paths, 8) {
                Ok(t) => t,
                Err(e) => {
                    println!("{}", e);
                    return 1;
                }
            };
            let load_ms = t0.elapsed().as_millis();
            let style = flag(&rest, "--style").map(|v| super::Style::ALL.iter().find(|s| s.1.eq_ignore_ascii_case(&v)).map(|s| s.0).unwrap_or_default());
            let (pace, apart) = style.map(|s| s.delivery()).unwrap_or((1.0, rest.iter().any(|a| a == "--apart")));
            let speed: f32 = flag(&rest, "--speed").and_then(|s| s.parse().ok()).unwrap_or(1.0) * pace;
            println!("phonemes: {}", tts.phonemes(text));
            let t1 = Instant::now();
            let mut raw = vec![];
            for s in text::split_sentences(text) {
                match tts.synth_paced(&s, speed, apart) {
                    Ok(x) => {
                        raw.extend(x);
                        raw.extend(std::iter::repeat(0.0).take(tts::SR as usize / 8));
                    }
                    Err(e) => {
                        println!("{}", e);
                        return 1;
                    }
                }
            }
            let synth_ms = t1.elapsed().as_millis();
            let mut p = base_fx(0.0);
            if let Some(v) = flag(&rest, "--pitch").and_then(|s| s.parse().ok()) {
                p.pitch_st = v;
            }
            if let Some(v) = flag(&rest, "--formant").and_then(|s| s.parse().ok()) {
                p.formant_st = v;
            }
            if let Some(v) = flag(&rest, "--contour").and_then(|s| s.parse().ok()) {
                p.contour = v;
            }
            if let Some(v) = flag(&rest, "--exciter").and_then(|s| s.parse().ok()) {
                p.exciter_db = v;
            }
            p.on = !rest.iter().any(|a| a == "--raw");
            if let Some(st) = style {
                p.robot = st.stack(flag(&rest, "--pitch").and_then(|s| s.parse().ok()).unwrap_or(0.0), flag(&rest, "--metal").and_then(|s| s.parse().ok()).unwrap_or(0.7), flag(&rest, "--human").and_then(|s| s.parse().ok()).unwrap_or(0.1), flag(&rest, "--clarity").and_then(|s| s.parse().ok()).unwrap_or(1.0));
            }
            let t2 = Instant::now();
            let y = fx::chain(&raw, &p);
            let fx_ms = t2.elapsed().as_millis();
            let sr: u32 = flag(&rest, "--sr").and_then(|s| s.parse().ok()).unwrap_or(fx::OUT_SR);
            let y = fx::resample(&y, fx::OUT_SR, sr);
            if let Err(e) = wav::write(Path::new(out), &y, sr) {
                println!("{}", e);
                return 1;
            }
            let dur = y.len() as f64 / sr as f64;
            println!("wrote {} ({:.2} s); load {} ms, Kokoro {} ms ({:.1}x real time), effects {} ms", out, dur, load_ms, synth_ms, dur * 1000.0 / synth_ms.max(1) as f64, fx_ms);
            println!("{}", analysis::analyze(&y, sr).line());
            0
        }
        "tune" => {
            // one Kokoro render, many effect settings: prints the Rust analysis per setting (then check with analyze.py)
            let text = rest.first().cloned().unwrap_or_default();
            let mut tts = match tts::Tts::load(&paths, 8) {
                Ok(t) => t,
                Err(e) => {
                    println!("{}", e);
                    return 1;
                }
            };
            let mut raw = vec![];
            for s in text::split_sentences(&text) {
                raw.extend(tts.synth(&s, 1.0).unwrap_or_default());
                raw.extend(std::iter::repeat(0.0).take(tts::SR as usize / 8));
            }
            let out_dir = flag(&rest, "--out");
            for spec in rest.iter().skip(1).filter(|a| a.contains('=')) {
                let mut p = base_fx(0.0);
                for kv in spec.split(',') {
                    let Some((k, v)) = kv.split_once('=') else { continue };
                    let v: f32 = v.parse().unwrap_or(0.0);
                    match k {
                        "pitch" => p.pitch_st = v,
                        "formant" => p.formant_st = v,
                        "contour" => p.contour = v,
                        "eq" => p.eq_650_db = v,
                        "shelfhz" => p.shelf_hz = v,
                        "shelf" => p.shelf_db = v,
                        "exc" => p.exciter_db = v,
                        "comp" => p.comp_ratio = v,
                        "on" => p.on = v > 0.5,
                        _ => {}
                    }
                }
                let y = fx::chain(&raw, &p);
                println!("{} -> {}", spec, analysis::analyze(&y, fx::OUT_SR).line());
                if let Some(d) = &out_dir {
                    let f = Path::new(d).join(format!("{}.wav", spec.replace([',', '='], "_")));
                    let _ = wav::write(&f, &y, fx::OUT_SR);
                }
            }
            0
        }
        "measure" => {
            let Some(f) = rest.first() else { return 2 };
            match wav::read(Path::new(f)) {
                Ok((x, sr)) => {
                    println!("{}", analysis::analyze(&x, sr).line());
                    0
                }
                Err(e) => {
                    println!("{}", e);
                    1
                }
            }
        }
        "roundtrip" => {
            let text = rest.first().cloned().unwrap_or_else(|| "The quick brown fox jumps over the lazy dog.".into());
            let mut tts = match tts::Tts::load(&paths, 8) {
                Ok(t) => t,
                Err(e) => {
                    println!("{}", e);
                    return 1;
                }
            };
            let gpu = !rest.iter().any(|a| a == "--cpu") && !crate::voice::engine::llama_server_running();
            let t0 = Instant::now();
            let mut stt = match stt::Stt::load(&paths.models, gpu, if gpu { 8 } else { 12 }) {
                Ok(s) => s,
                Err(e) => {
                    println!("{}", e);
                    return 1;
                }
            };
            println!("Whisper loaded on {} in {} ms", if gpu { "GPU (Vulkan)" } else { "CPU" }, t0.elapsed().as_millis());
            let raw = match tts.synth(&text, 1.0) {
                Ok(x) => x,
                Err(e) => {
                    println!("{}", e);
                    return 1;
                }
            };
            let y = fx::chain(&raw, &base_fx(0.0));
            let x16 = fx::resample(&y, fx::OUT_SR, stt::SR);
            for k in 0..2 {
                let t = Instant::now();
                let heard = stt.transcribe(&x16, "");
                println!("run {}: {:?} in {} ms (audio {:.1} s); WER {:.2}", k + 1, heard, t.elapsed().as_millis(), x16.len() as f32 / 16000.0, heard.as_ref().map(|h| text::wer(&text, h)).unwrap_or(1.0));
            }
            0
        }
        // hear <file.wav> [--cpu] [start-end ...]: what Whisper hears in a recording, whole or by stretch (seconds)
        "hear" => {
            let Some(f) = rest.first() else { return 2 };
            let (x, sr) = match wav::read(Path::new(f)) {
                Ok(v) => v,
                Err(e) => {
                    println!("{}", e);
                    return 1;
                }
            };
            let x = fx::resample(&x, sr, stt::SR);
            let gpu = !rest.iter().any(|a| a == "--cpu") && !crate::voice::engine::llama_server_running();
            let mut stt = match stt::Stt::load(&paths.models, gpu, 8) {
                Ok(s) => s,
                Err(e) => {
                    println!("{}", e);
                    return 1;
                }
            };
            let mut cuts: Vec<(f32, f32)> = rest.iter().skip(1).filter_map(|r| r.split_once('-')).filter_map(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).collect();
            if cuts.is_empty() {
                cuts.push((0.0, x.len() as f32 / stt::SR as f32));
            }
            for (a, b) in cuts {
                let i = ((a * stt::SR as f32) as usize).min(x.len());
                let j = ((b * stt::SR as f32) as usize).clamp(i, x.len());
                println!("{:5.1}-{:5.1}  {}", a, b, stt.transcribe(&x[i..j], "").unwrap_or_else(|e| e));
            }
            0
        }
        "voices" => {
            let cfg = crate::util::Config::load(&|k| std::env::var(k).ok());
            for v in super::voices::list(&paths.models, &super::natural::Where::new(&cfg)) {
                println!("{:8} {}", v.group, v.name);
            }
            0
        }
        "devices" => {
            let (i, o) = audio::list_devices();
            println!("microphones: {:?}", i);
            println!("speakers: {:?}", o);
            0
        }
        _ => {
            println!("--voice-tool phonemes|render|measure|roundtrip|voices|devices");
            2
        }
    }
}
