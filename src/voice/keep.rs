// What the voice keeps. Transcripts are text: the recognised words are the owner's message, and a small marks file
// (state\voice\marks.json) remembers which messages were spoken and where playback was interrupted. Audio is not kept
// unless the owner sets "keep audio for N days", and never for a project in a private (local-only) folder.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn marks_file(state: &Path) -> PathBuf {
    state.join("voice").join("marks.json")
}

fn load_all(state: &Path) -> Value {
    std::fs::read_to_string(marks_file(state)).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_else(|| json!({}))
}

fn save_all(state: &Path, v: &Value) {
    let f = marks_file(state);
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = f.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_string_pretty(v).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &f);
    }
}

/// a spoken message (its text as sent) in session `sid`
pub fn mark_spoken(state: &Path, sid: &str, text: &str, stt_ms: u64) {
    let mut v = load_all(state);
    let e = &mut v[sid];
    if !e.is_object() {
        *e = json!({"spoken": [], "interrupted": []});
    }
    if let Some(a) = e["spoken"].as_array_mut() {
        a.push(json!({"text": text, "sttMs": stt_ms, "at": crate::util::now_ms()}));
    }
    save_all(state, &v);
}

/// playback of reply `reply` stopped at sentence `idx` (0-based) because the owner spoke
pub fn mark_interrupted(state: &Path, sid: &str, reply: u64, idx: usize, said: &str) {
    let mut v = load_all(state);
    let e = &mut v[sid];
    if !e.is_object() {
        *e = json!({"spoken": [], "interrupted": []});
    }
    if let Some(a) = e["interrupted"].as_array_mut() {
        a.push(json!({"reply": reply, "sentence": idx + 1, "said": said, "at": crate::util::now_ms()}));
    }
    save_all(state, &v);
}

/// the texts of spoken messages in `sid`
pub fn spoken(state: &Path, sid: &str) -> Vec<String> {
    load_all(state)[sid]["spoken"].as_array().map(|a| a.iter().filter_map(|x| x["text"].as_str().map(String::from)).collect()).unwrap_or_default()
}

pub fn interrupted(state: &Path, sid: &str) -> Vec<Value> {
    load_all(state)[sid]["interrupted"].as_array().cloned().unwrap_or_default()
}

/// may this turn's audio be kept? Only with the owner's "keep audio" setting, never in a private (local-only) folder
pub fn may_keep_audio(days: u32, private: bool) -> bool {
    days > 0 && !private
}

pub fn audio_dir(state: &Path, sid: &str) -> PathBuf {
    let safe: String = sid.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    state.join("voice").join(if safe.is_empty() { "session".to_string() } else { safe })
}

/// write one turn (16 kHz) under state\voice\<session>\, if allowed; returns the file
pub fn keep_turn(state: &Path, sid: &str, days: u32, private: bool, audio: &[f32]) -> Option<PathBuf> {
    if !may_keep_audio(days, private) || audio.is_empty() {
        return None;
    }
    let f = audio_dir(state, sid).join(format!("turn-{}.wav", crate::util::now_ms()));
    super::wav::write(&f, audio, 16000).ok().map(|_| f)
}

/// delete kept audio older than `days` (all of it when `days` is 0); returns how many files went
pub fn prune(state: &Path, days: u32) -> usize {
    let root = state.join("voice");
    let Ok(rd) = std::fs::read_dir(&root) else { return 0 };
    let limit = std::time::Duration::from_secs(days as u64 * 86400);
    let mut n = 0;
    for d in rd.flatten() {
        if !d.path().is_dir() {
            continue;
        }
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
            let p = f.path();
            if p.extension().map(|e| e == "wav").unwrap_or(false) {
                let old = f.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).map(|e| e >= limit).unwrap_or(true);
                if days == 0 || old {
                    if std::fs::remove_file(&p).is_ok() {
                        n += 1;
                    }
                }
            }
        }
        // a session folder left empty goes too
        let _ = std::fs::remove_dir(d.path());
    }
    n
}
