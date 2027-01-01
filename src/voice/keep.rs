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

/// where the turns of a chat go that has no number yet
pub const NEW: &str = "new-session";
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

/// what was spoken before the chat had a number belongs to it from now on, and goes with it
pub fn first_of(state: &Path, sid: &str) {
    let to = audio_dir(state, sid);
    if !to.exists() {
        let _ = std::fs::rename(audio_dir(state, NEW), to);
    }
}
/// the chat was deleted: its recordings and what was spoken in it go too
pub fn forget(state: &Path, sid: &str) {
    if sid.is_empty() || !marks_file(state).parent().is_some_and(|d| d.is_dir()) {
        return;
    }
    for f in std::fs::read_dir(audio_dir(state, sid)).into_iter().flatten().flatten().filter(|f| turn(&f.path())) {
        let _ = std::fs::remove_file(f.path());
    }
    let _ = std::fs::remove_dir(audio_dir(state, sid));
    let mut v = load_all(state);
    if v.as_object_mut().is_some_and(|m| m.remove(sid).is_some()) {
        save_all(state, &v);
    }
}
/// at the start and now and then while Vabrik runs: what is older than the owner said goes. Only a number of days that stands in the settings says so:
/// where they are not there, or cannot be read now, nothing is deleted
pub fn tidy(state: &Path) -> usize {
    match crate::util::read_json(&state.join("voice").join("settings.json")).and_then(|v| v["keep_audio_days"].as_u64()) {
        Some(days) => prune(state, days.min(u32::MAX as u64) as u32),
        None => 0,
    }
}
/// a recording of a turn, as keep_turn names it: turn-1767000000000.wav
fn turn(p: &Path) -> bool {
    let n = p.file_name().unwrap_or_default().to_string_lossy();
    n.strip_prefix("turn-").and_then(|n| n.strip_suffix(".wav")).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// delete kept audio older than `days` (all of it when `days` is 0); returns how many files went
pub fn prune(state: &Path, days: u32) -> usize {
    let root = state.join("voice");
    let Ok(rd) = std::fs::read_dir(&root) else { return 0 };
    let limit = std::time::Duration::from_secs(days as u64 * 86400);
    let mut n = 0;
    for d in rd.flatten() {
        // (a link to another folder is none of these)
        if !d.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let had = n;
        for f in std::fs::read_dir(d.path()).into_iter().flatten().flatten() {
            let p = f.path();
            if turn(&p) {
                let old = f.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|e| e >= limit);
                if days == 0 || old {
                    if std::fs::remove_file(&p).is_ok() {
                        n += 1;
                    }
                }
            }
        }
        // a session folder left empty goes too
        if n > had {
            let _ = std::fs::remove_dir(d.path());
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    /// "for N days" holds for every N, and a deleted chat leaves neither its recordings nor its words
    #[test]
    fn recordings_go_by_age_and_with_their_chat() {
        let d = std::env::temp_dir().join(format!("od-keep-{}", crate::util::rand_hex(4)));
        let put = |sid: &str, name: &str, days: u64| {
            let f = audio_dir(&d, sid).join(name);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, "x").unwrap();
            std::fs::File::options().write(true).open(&f).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86400 + 60)).unwrap();
            f
        };
        let set = |days: &str| std::fs::write(d.join("voice").join("settings.json"), days).unwrap();
        let (old, new, own) = (put("a", "turn-1.wav", 8), put("a", "turn-2.wav", 2), put("own", "voice.wav", 90));
        set("{\"keep_audio_days\": 7}");
        assert_eq!((tidy(&d), old.exists(), new.exists()), (1, false, true));
        // settings that cannot be read delete nothing
        set("{\"keep_audio");
        assert_eq!((tidy(&d), new.exists()), (0, true));
        // what was spoken before the chat was there goes with it
        let early = put(NEW, "turn-3.wav", 0);
        first_of(&d, "b");
        let b = audio_dir(&d, "b").join("turn-3.wav");
        assert!(b.is_file() && !early.exists());
        mark_spoken(&d, "a", "the words", 1);
        mark_spoken(&d, "b", "other words", 1);
        forget(&d, "b");
        assert!(!b.exists() && !audio_dir(&d, "b").exists() && new.exists() && spoken(&d, "b").is_empty() && spoken(&d, "a").len() == 1);
        set("{\"keep_audio_days\": 0}");
        assert_eq!((tidy(&d), new.exists(), own.exists()), (1, false, true));
        let _ = std::fs::remove_dir_all(d);
    }
    /// nothing but a recording that is past its days goes, whatever else lies there, and a very long time keeps all of them
    #[test]
    fn only_recordings_past_their_days_go() {
        let d = std::env::temp_dir().join(format!("od-keep-{}", crate::util::rand_hex(4)));
        let put = |f: &str, days: i64| {
            let f = d.join("voice").join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, "x").unwrap();
            let (now, by) = (std::time::SystemTime::now(), std::time::Duration::from_secs(days.unsigned_abs() * 86400 + 60));
            std::fs::File::options().write(true).open(&f).unwrap().set_modified(if days < 0 { now + by } else { now - by }).unwrap();
        };
        let left = || {
            let v = d.join("voice");
            let mut l: Vec<String> = std::fs::read_dir(&v).unwrap().flatten().flat_map(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                if e.path().is_dir() { std::fs::read_dir(e.path()).unwrap().flatten().map(|f| format!("{}/{}", n, f.file_name().to_string_lossy())).chain([n.clone() + "/"]).collect() } else { vec![n] }
            }).filter(|n| n != "settings.json").collect();
            l.sort();
            l
        };
        let set = |days: &str| std::fs::write(d.join("voice").join("settings.json"), format!("{{\"keep_audio_days\": {}}}", days)).unwrap();
        // (a year old, and none of it a recording of a turn: a designed voice, words, a file and a folder that somebody put there)
        for f in ["marks.json", "turn-1.wav", "a/turn-1.txt", "a/turn-my own.wav", "a/turn-.wav", "a/my turn-1.wav", "a/deep/turn-1.wav", "voices/warm.wav", "voices/turn.wav"] {
            put(f, 365);
        }
        std::fs::create_dir_all(d.join("voice/empty")).unwrap();
        let others = left();
        for (f, days) in [("a/turn-10.wav", 400), ("a/turn-11.wav", 31), ("a/turn-12.wav", 29), ("b/turn-13.wav", 0), ("b/turn-14.wav", -5)] {
            put(f, days);
        }
        let all = left();
        // "for ever" by any number that means it, and words that say no number at all
        for s in ["36500", "4294967295", "4294967296", "18446744073709551615", "null", "\"30\"", "-1", "true"] {
            set(s);
            assert_eq!((tidy(&d), left()), (0, all.clone()), "{}", s);
        }
        std::fs::remove_file(d.join("voice/settings.json")).unwrap();
        assert_eq!((tidy(&d), left()), (0, all.clone()), "no settings");
        set("30");
        assert_eq!(tidy(&d), 2);
        let gone: Vec<String> = all.iter().filter(|f| !left().contains(f)).cloned().collect();
        assert_eq!(gone, ["a/turn-10.wav", "a/turn-11.wav"]);
        // "never": every recording, and still nothing else
        set("0");
        assert_eq!((tidy(&d), left()), (3, others));
        let _ = std::fs::remove_dir_all(d);
    }
}
