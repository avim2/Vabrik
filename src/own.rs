// A chat may change Vabrik itself, with the owner's yes (28 Dec 2026: "it should be VERY clear to the user that they would be modifying
// the software in potentially unstable ways and that their changes would need to be redone upon updating"). So such a card comes in every
// mode, Auto+ too, no rule answers it, and it says in plain words what it means. What an update puts back is copied aside first, and
// the Updates page names it.
//   program   what the setup file and an update put there: gone with the next update
//   data      settings, chats and sign-ins: an update leaves them, but a wrong change can lose them
// It sees the file a tool names and the places a command names. A program that a model wrote and starts is not seen (SECURITY.md, 5).
use crate::rules::kept;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const PROGRAM: &str = "program";
pub const DATA: &str = "data";
const FILE: &str = "own-changes.json";
/// where copies of changed files go before an update puts the program's own ones there
const ASIDE: &str = "my-changes";

/// words in one line, no longer than that
fn one_line(s: &str, most: usize) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > most { format!("{}\u{2026}", t.chars().take(most).collect::<String>()) } else { t }
}

/// folders and files of the program in Vabrik's folder, as the setup file puts them there
const PARTS: [&str; 10] = ["desk", "bin", "pi", "phone", "chain", "bench", "runtime", "llmroot.py", "app/extensions", "app/cards"];
/// ... and engines, whose folders bear their version
const ENGINES: [&str; 3] = ["llama.cpp", "rocm-", "sd.cpp"];

/// the folders that hold what Vabrik keeps for the owner
pub fn data(cfg: &Config) -> impl Iterator<Item = &PathBuf> {
    [&cfg.state_dir, &cfg.sessions_dir, &cfg.agent_dir].into_iter().filter(|d| !d.as_os_str().is_empty())
}
/// which of the two a place belongs to
pub fn of(cfg: &Config, p: &Path) -> Option<&'static str> {
    if data(cfg).any(|d| kept(p, d)) {
        return Some(DATA);
    }
    if cfg.llm_root.as_os_str().is_empty() || !kept(p, &cfg.llm_root) {
        return None;
    }
    let real = crate::rules::real_near(p);
    let engine = |f: &Path| f.strip_prefix(crate::rules::real_near(&cfg.llm_root)).ok().and_then(|r| r.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase())).is_some_and(|n| ENGINES.iter().any(|e| n.starts_with(e)));
    (PARTS.iter().any(|x| kept(&real, &cfg.llm_root.join(crate::os::native(x)))) || engine(&real)).then_some(PROGRAM)
}
/// does this folder hold one of Vabrik's own? (what deletes or moves it takes them along)
pub fn holds(cfg: &Config, dir: &Path) -> Option<&'static str> {
    if data(cfg).any(|d| kept(d, dir)) {
        return Some(DATA);
    }
    (!cfg.llm_root.as_os_str().is_empty() && kept(&cfg.llm_root.join("desk"), dir)).then_some(PROGRAM)
}
/// what the card says about it: a headline and the words below it
pub fn words(kind: &str) -> Value {
    if kind == PROGRAM {
        json!({"kind": kind, "title": "This changes Vabrik itself.", "text": "Vabrik may become unstable, or not start any more. The next update of Vabrik puts its own files back: this change is then gone and has to be made again.", "yes": "Change Vabrik anyway"})
    } else {
        json!({"kind": kind, "title": "This is where Vabrik keeps your settings, chats and sign-ins.", "text": "A wrong change here can lose them, or keep Vabrik from starting. There is no undo.", "yes": "Do it anyway"})
    }
}

// ---------------------------------------------------------------- what was changed
fn list(state: &Path) -> Value {
    read_json(&state.join(FILE)).filter(Value::is_object).unwrap_or(json!({}))
}
/// the owner said yes to a card that changes the program: written down for the next update
pub fn note(cfg: &Config, p: &Value) {
    if p["own"]["kind"] != json!(PROGRAM) {
        return;
    }
    let mut v = list(&cfg.state_dir);
    let f = crate::rules::card_path(p).map(|f| f.to_string_lossy().into_owned());
    let what = one_line(&f.clone().unwrap_or_else(|| crate::rules::card_what(p)), 300);
    let mut l: Vec<Value> = v["list"].as_array().cloned().unwrap_or_default();
    l.retain(|x| x["what"] != json!(what));
    l.push(json!({"what": what, "file": f, "at": now_ms()}));
    let n = l.len().saturating_sub(200);
    v["list"] = json!(l[n..]);
    if let Err(e) = crate::store::write_json(&cfg.state_dir.join(FILE), &v) {
        eprintln!("own: {}", e);
    }
}
/// before an update puts its files in place: copies of the changed ones go aside. Never a reason for an update not to go in
pub fn aside(dir: &Path) {
    let state = dir.join("app").join("state");
    let v = list(&state);
    let Some(l) = v["list"].as_array().filter(|l| !l.is_empty()) else { return };
    let to = state.join(ASIDE).join(now_ms().to_string());
    let mut kept = 0;
    for x in l {
        let Some(f) = x["file"].as_str().map(PathBuf::from) else { continue };
        let Ok(rel) = f.strip_prefix(dir) else { continue };
        let there = to.join(rel);
        if f.is_file() && there.parent().is_some_and(|p| std::fs::create_dir_all(p).is_ok()) && std::fs::copy(&f, &there).is_ok() {
            kept += 1;
        }
    }
    let was: Vec<&Value> = l.iter().map(|x| &x["what"]).collect();
    let _ = crate::store::write_json(&state.join(FILE), &json!({"list": [], "gone": {"what": was, "kept": kept, "dir": to, "at": now_ms()}}));
}
/// for the Updates page: a headline and its words. Empty: nobody changed Vabrik
pub fn told(cfg: &Config) -> Option<(&'static str, String, bool)> {
    let v = list(&cfg.state_dir);
    let names = |l: &[&str]| {
        let mut n: Vec<String> = l.iter().rev().take(4).map(|w| if w.contains(' ') { format!("\"{}\"", one_line(w, 60)) } else { basename(w) }).collect();
        n.dedup();
        if l.len() > n.len() { format!("{} and {} more", n.join(", "), l.len() - n.len()) } else { n.join(", ") }
    };
    let l: Vec<&str> = v["list"].as_array().into_iter().flatten().filter_map(|x| x["what"].as_str()).collect();
    if !l.is_empty() {
        return Some(("You changed Vabrik itself.", format!("{}. The next update puts Vabrik's own files back; copies of the changed files are kept.", names(&l)), false));
    }
    let g = &v["gone"];
    let l: Vec<&str> = g["what"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let dir = if g["kept"].as_u64().unwrap_or(0) > 0 { format!(" Copies of your files are in {}.", str_of(g, "dir")) } else { String::new() };
    (!l.is_empty()).then(|| ("The update put Vabrik's own files back.", format!("Your changes have to be made again: {}.{}", names(&l), dir), true))
}
/// the owner has read that
pub fn read(cfg: &Config) {
    let mut v = list(&cfg.state_dir);
    if v.as_object_mut().is_some_and(|o| o.remove("gone").is_some()) {
        let _ = crate::store::write_json(&cfg.state_dir.join(FILE), &v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_file_is_kept_when_an_update_comes() {
        let d = std::env::temp_dir().join(format!("vabrik-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let cfg = Config { llm_root: d.clone(), root: d.join("app"), state_dir: d.join("app").join("state"), sessions_dir: d.join("app").join("sessions"), agent_dir: d.join("pi").join("agent"), ..Config::default() };
        for f in ["desk/extensions/a.ts", "llama.cpp-cpu-b5/x.dll", "models/m.gguf", "app/state/s.json", "pi/agent/auth.json", "my own/desk/a.ts"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), "mine").unwrap();
        }
        // which is which
        for (f, k) in [("desk/extensions/a.ts", Some(PROGRAM)), ("desk/new.txt", Some(PROGRAM)), ("app/extensions/x.ts", Some(PROGRAM)), ("llama.cpp-cpu-b5/x.dll", Some(PROGRAM)), ("app/state/s.json", Some(DATA)), ("pi/agent/auth.json", Some(DATA)), ("models/m.gguf", None), ("my own/desk/a.ts", None), ("desk-other/a", None)] {
            assert_eq!(of(&cfg, &d.join(f)), k, "{}", f);
        }
        assert_eq!((of(&cfg, Path::new(&crate::os::placed("C:\\elsewhere\\desk\\a"))), holds(&cfg, &d), holds(&cfg, &d.join("models"))), (None, Some(DATA), None));
        assert!(told(&cfg).is_none());
        // a yes to a card that changes it is written down once for each file; another card is not
        let card = |k: Value, f: &str| json!({"tool": "edit", "cwd": d.to_string_lossy(), "input": {"path": f}, "own": k});
        for _ in 0..2 {
            note(&cfg, &card(words(PROGRAM), "desk/extensions/a.ts"));
        }
        note(&cfg, &card(words(DATA), "app/state/s.json"));
        note(&cfg, &card(Value::Null, "models/m.gguf"));
        note(&cfg, &json!({"tool": "bash", "cwd": d.to_string_lossy(), "input": {"command": "sed -i s/a/b/ desk/x"}, "own": words(PROGRAM)}));
        assert_eq!(list(&cfg.state_dir)["list"].as_array().unwrap().len(), 2);
        let t = told(&cfg).unwrap();
        assert!(t.0 == "You changed Vabrik itself." && t.1.contains("a.ts") && t.1.contains("sed -i"), "{:?}", t);
        // an update: the file is kept, and the page says what has to be made again until the owner has read it
        aside(&d);
        std::fs::write(d.join("desk/extensions/a.ts"), "theirs").unwrap();
        let g = list(&cfg.state_dir)["gone"].clone();
        assert_eq!(std::fs::read_to_string(Path::new(str_of(&g, "dir")).join("desk").join("extensions").join("a.ts")).unwrap(), "mine");
        let t = told(&cfg).unwrap();
        assert!(t.0.starts_with("The update put") && t.1.contains("have to be made again") && t.1.contains("a.ts") && t.1.contains(ASIDE), "{:?}", t);
        read(&cfg);
        assert!(told(&cfg).is_none());
        // (the next update has nothing to keep, and says nothing)
        aside(&d);
        assert!(told(&cfg).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
