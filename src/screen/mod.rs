// "Use this PC": a chat's model works in the programs on this PC, as a person would (SECURITY.md, rule 38). Windows only.
//   steps.rs  the steps as a model writes them           shut.rs   what is closed to it in every mode, and what is always asked in Auto
//   see.rs    a window as names and numbers              hand.rs   pressing and writing          desk.rs  the windows there are
//   open.rs   programs, files and pages                  run.rs    the steps one after the other, each looked after
//   work.rs   its thread, the cards, the wait while the person uses the PC            bar.rs  the bar at the top of the screen
// Off at first. The person switches it on, at this PC; a phone can only switch it off or stop it.
#[cfg(windows)]
pub mod bar;
#[cfg(windows)]
pub mod desk;
#[cfg(windows)]
pub mod hand;
#[cfg(windows)]
pub mod open;
#[cfg(windows)]
pub mod run;
#[cfg(windows)]
pub mod see;
pub mod shut;
pub mod steps;
#[cfg(windows)]
mod words;
#[cfg(windows)]
pub mod work;

use crate::core::{LiveKind, Shared};
use crate::toolbox::{Answer, Here, Part, Tool};
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const NAME: &str = "screen";
/// the cards of this tool
pub const REQ: &str = "own-pc-";

pub const TOOL: Tool = Tool {
    name: NAME,
    label: "Use this PC",
    about: "Works in the programs on this PC as a person would. The answer shows the window with a number for each thing. Steps, one per line: open Word | go \"Letter\" | press \"Save\" | press 12 | write \"text\" in \"File name\" | pick \"PDF\" in 14 | tick 15 | keys Ctrl+S | scroll down | wait \"Saved\" | close | sign in. For files and commands your other tools are quicker and safer.",
    parts: &[
        Part { name: "do", kind: "string", about: "The steps, one per line. Few at a time, then look at what came of them", must: false, only: &[] },
        Part { name: "window", kind: "string", about: "To look at a window without doing anything: a word of its title", must: false, only: &[] },
        Part { name: "find", kind: "string", about: "Show only what has these words", must: false, only: &[] },
    ],
    writes: "",
    fits: |_: &Here| false,
    run: |_: &Value, _: &Here| -> Result<Answer, String> { Err("The programs on this PC cannot be used from here.".into()) },
};

/// who works in the programs now
#[derive(Clone, Default)]
pub struct Busy {
    pub lid: u64,
    pub sid: String,
    pub program: String,
    pub step: String,
    /// it waits, because the person uses mouse or keyboard
    pub waits: bool,
}
/// what is only known while Vabrik runs
#[derive(Default)]
pub struct Now {
    pub at: Mutex<Option<Busy>>,
    pub stop: AtomicBool,
    /// in which programs a chat may work: a yes holds for the chat, until Vabrik ends
    pub yes: Mutex<HashMap<String, HashSet<String>>>,
    #[cfg(windows)]
    pub hands: Mutex<Option<std::sync::mpsc::Sender<work::Job>>>,
    /// tests: a desktop of their own, where nobody's mouse is asked about
    pub test: Mutex<Option<isize>>,
}
impl Now {
    pub fn busy(&self) -> Option<Busy> {
        self.at.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    pub fn may(&self, sid: &str, exe: &str) -> bool {
        self.yes.lock().unwrap_or_else(|e| e.into_inner()).get(sid).is_some_and(|l| l.contains(exe))
    }
    pub fn let_in(&self, sid: &str, exe: &str) {
        self.yes.lock().unwrap_or_else(|e| e.into_inner()).entry(sid.into()).or_default().insert(exe.into());
    }
}

fn dir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("screen")
}
pub fn is_on(cfg: &Config) -> bool {
    cfg!(windows) && read_json(&dir(cfg).join("settings.json")).is_some_and(|v| v["on"] == json!(true))
}
static KEPT: Mutex<()> = Mutex::new(());
/// the saved sign-ins: by program {name, pass, exe, at}. Locked for this account of Windows
fn keys(cfg: &Config) -> Map<String, Value> {
    std::fs::read(dir(cfg).join("keys.dat")).ok().and_then(|b| crate::google::unlock(&b)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}
fn keys_put(cfg: &Config, m: &Map<String, Value>) -> Result<(), String> {
    let f = dir(cfg).join("keys.dat");
    if m.is_empty() {
        return if f.exists() { std::fs::remove_file(&f).map_err(|e| e.to_string()) } else { Ok(()) };
    }
    let b = crate::google::lock_up(json!(m).to_string().as_bytes()).ok_or("The sign-in could not be locked up, so it was not kept.")?;
    std::fs::create_dir_all(dir(cfg)).map_err(|e| e.to_string())?;
    let t = f.with_extension("new");
    std::fs::write(&t, b).and_then(|_| std::fs::rename(&t, &f)).map_err(|e| e.to_string())
}
/// a program by its place. One that puts every new version into a folder of its own stays the same program
pub fn place_key(path: &str) -> String {
    path.to_lowercase().split('\\').map(|p| {
        let d = p.trim_start_matches("app-");
        if d.contains('.') && !d.is_empty() && d.chars().all(|c| c.is_ascii_digit() || c == '.') { "*" } else { p }
    }).collect::<Vec<_>>().join("\\")
}
/// in these, a saved sign-in would go to whatever page is open: they keep passwords by the page themselves
pub fn browser(exe: &str) -> bool {
    let e = exe.to_lowercase();
    ["chrome", "msedge", "firefox", "brave", "opera", "opera_gx", "vivaldi", "arc", "iexplore", "chromium", "librewolf", "waterfox", "zen", "thorium", "tor", "browser", "duckduckgo", "maxthon"].contains(&e.trim_end_matches(".exe"))
}
/// what a yes on a card stands for
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Asks {
    /// all steps of a call, before the first one
    Steps,
    /// a program that this chat works in for the first time
    Program,
    /// a step that sends, buys or deletes something
    Last,
}
/// is the person asked? Manual: every call. Auto: a new program, and what sends, buys or deletes. Auto+: nothing
pub fn asks(free: crate::freedom::Freedom, what: Asks, seen: bool) -> bool {
    use crate::freedom::Freedom::*;
    match (free, what) {
        (Plus, _) => false,
        // (`seen`: it stood on the card of this call word for word, or the program has its yes)
        (_, Asks::Program | Asks::Last) => !seen,
        (Manual | Edits, Asks::Steps) => true,
        (Auto | Alone, Asks::Steps) => false,
    }
}

impl Shared {
    /// for the page: never a password
    pub fn screen_view(&self) -> Value {
        let k: Vec<Value> = keys(&self.cfg).iter().map(|(k, v)| json!({"key": k, "exe": v["exe"], "name": v["name"], "title": v["title"]})).collect();
        let busy = self.screen.busy().map(|b| json!({"sid": b.sid, "program": b.program, "step": b.step, "waits": b.waits}));
        json!({"on": is_on(&self.cfg), "can": cfg!(windows), "keys": k, "busy": busy, "web": crate::web::is_on(&self.cfg), "webKept": crate::web::profile(&self.cfg).exists()})
    }
    pub fn screen_set(&self, on: bool) -> Result<(), String> {
        if on && !cfg!(windows) {
            return Err("This works on Windows only.".into());
        }
        std::fs::create_dir_all(dir(&self.cfg)).map_err(|e| e.to_string())?;
        crate::store::write_json(&dir(&self.cfg).join("settings.json"), &json!({"on": on})).map_err(|e| format!("This could not be kept: {}", e))?;
        if !on {
            self.screen_stop();
            // (what was said about websites has a switch of its own: src/web)
            self.screen.yes.lock().unwrap_or_else(|e| e.into_inner()).values_mut().for_each(|l| l.retain(|x| x.starts_with("web:")));
        }
        self.emit(json!({"t": "screen"}));
        Ok(())
    }
    /// the person ends it: Esc twice, a press on the bar, the page, a phone
    pub fn screen_stop(&self) -> bool {
        let is = self.screen.busy().is_some();
        if is {
            self.screen.stop.store(true, Ordering::SeqCst);
        }
        is
    }
    /// the person saves a sign-in for a program that is open now. `path`: its program file
    pub fn screen_key(&self, path: &str, title: &str, name: &str, pass: &str) -> Result<(), String> {
        let exe = path.rsplit('\\').next().unwrap_or("").to_string();
        if exe.is_empty() || !path.contains('\\') {
            return Err("Choose the program first. It has to be open.".into());
        }
        if browser(&exe) {
            return Err("A browser keeps the passwords of web pages itself, each for its own page. Save it there.".into());
        }
        if pass.is_empty() {
            return Err("Type the password.".into());
        }
        let _g = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = keys(&self.cfg);
        m.insert(place_key(path), json!({"exe": exe, "title": title, "name": name.trim(), "pass": pass, "at": now_ms()}));
        keys_put(&self.cfg, &m)?;
        self.emit(json!({"t": "screen"}));
        Ok(())
    }
    pub fn screen_key_drop(&self, key: &str) -> Result<(), String> {
        let _g = KEPT.lock().unwrap_or_else(|e| e.into_inner());
        let mut m = keys(&self.cfg);
        m.remove(key);
        keys_put(&self.cfg, &m)?;
        self.emit(json!({"t": "screen"}));
        Ok(())
    }
    #[cfg(not(windows))]
    pub fn screen_programs(self: &Arc<Self>) -> Vec<Value> {
        vec![]
    }
    /// for a phone or a terminal: what is on, and how to end it
    pub(crate) fn set_screen(&self) -> Value {
        use crate::phoneset::{act, card, line, note};
        let on = is_on(&self.cfg);
        let mut items = vec![note("Models can work in the programs on this PC, as a person does with mouse and keyboard.")];
        let mut l = vec![line("Use this PC", if on { "on" } else { "off" }, if on { "Ask for it in a chat." } else { "Switch it on at the PC: More, Use this PC." })];
        let web = crate::web::is_on(&self.cfg);
        l.push(line("Use websites", if web { "on" } else { "off" }, if web { "In a browser window of its own on the PC." } else { "Switch it on at the PC: More, Use this PC." }));
        if let Some(b) = self.screen.busy() {
            l.push(line("At work now", "", if b.program.is_empty() { "On this PC".into() } else { format!("In {}", b.program) }));
            l.push(act("stop", "Stop it"));
        }
        if on {
            l.push(act("off", "Switch \"Use this PC\" off"));
        }
        if web {
            l.push(act("weboff", "Switch \"Use websites\" off"));
        }
        items.push(card(l));
        json!({"title": "Use this PC", "items": items})
    }
    pub(crate) fn set_screen_do(&self, key: &str) -> Result<Value, String> {
        match key {
            "stop" => drop(self.screen_stop()),
            "off" => self.screen_set(false)?,
            "weboff" => self.web_set(false)?,
            _ => return Err("This is done at the PC: More, Use this PC.".into()),
        }
        Ok(json!({}))
    }
    #[cfg(windows)]
    pub(crate) fn screen_key_of(&self, path: &str) -> Option<(String, String)> {
        keys(&self.cfg).get(&place_key(path)).map(|v| (str_of(v, "name").to_string(), str_of(v, "pass").to_string()))
    }
    /// may the model of this chat use it? The person switched it on, it is a chat somebody talks with, and nothing of its folder must stay here
    pub(crate) fn screen_here(&self, lid: u64) -> bool {
        if !is_on(&self.cfg) {
            return false;
        }
        let Some((kind, cwd, far)) = self.lock().lives.get(&lid).map(|l| (l.kind.clone(), l.cwd.clone(), l.remote.is_some())) else { return false };
        !far && matches!(kind, LiveKind::Plain | LiveKind::Orch { .. }) && !self.stays(std::path::Path::new(&cwd), kind.project())
    }
    pub(crate) fn screen_call(self: &Arc<Self>, lid: u64, p: &Value) -> Value {
        if !self.screen_here(lid) {
            return json!({"text": "The programs on this PC cannot be used from this chat. The person switches it on under More, Use this PC.", "isError": true});
        }
        #[cfg(windows)]
        let r = self.screen_work(lid, p);
        #[cfg(not(windows))]
        let r: Result<(String, bool), String> = { let _ = p; Err("This works on Windows only.".into()) };
        match r {
            Ok((t, true)) => json!({"text": t}),
            Ok((t, false)) => json!({"text": t, "isError": true}),
            Err(e) => json!({"text": e, "isError": true}),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::freedom::Freedom::*;
    #[test]
    fn who_is_asked_about_what() {
        for (free, steps, program, last) in [(Manual, true, true, true), (Edits, true, true, true), (Auto, false, true, true), (Plus, false, false, false)] {
            assert_eq!((asks(free, Asks::Steps, false), asks(free, Asks::Program, false), asks(free, Asks::Last, false)), (steps, program, last), "{:?}", free);
            assert!(!asks(free, Asks::Program, true) && !asks(free, Asks::Last, true));
        }
    }
    #[test]
    fn a_saved_sign_in_belongs_to_one_program() {
        assert_eq!(place_key(r"C:\Users\a\AppData\Local\slack\app-4.39.95\slack.exe"), r"c:\users\a\appdata\local\slack\*\slack.exe");
        assert_eq!(place_key(r"C:\Program Files\App\1.2.3\a.exe"), place_key(r"C:\Program Files\App\1.10.0\a.exe"));
        assert_ne!(place_key(r"C:\Program Files\App\a.exe"), place_key(r"D:\Downloads\a.exe"));
        assert!(browser("Chrome.exe") && browser("msedge.exe") && !browser("outlook.exe"));
    }
}
