// Shared helpers: configuration (paths + QD_* overrides), JSON files, child processes, paths and time.
use serde_json::{Map, Value};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};


pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------- configuration
#[derive(Clone, Debug)]
// (an empty one is for tests only: a program without its places would work in the wrong ones)
#[cfg_attr(test, derive(Default))]
pub struct Config {
    pub llm_root: PathBuf,
    /// the game kit for Godot, where a test has it (gamekit.rs)
    pub gamekit: PathBuf,
    pub root: PathBuf, // LLMROOT\app
    pub agent_dir: PathBuf,
    pub sessions_dir: PathBuf,
    pub state_dir: PathBuf,
    pub cards: PathBuf,
    pub qwen_flag: PathBuf,
    /// the flag file was named by the environment: it counts even without the switch script
    pub mode_switch: bool,
    /// a test's stand-in for qwen-mode.ps1; a test never runs the real one
    pub mode_script: Option<PathBuf>,
    pub guard_image: String,
    pub idle_ms: u64,
    pub workspace: PathBuf,
    pub model: String,
    pub test_mode: bool,
    pub chain_cmd: Option<PathBuf>, // QD_CHAIN_CMD, honoured only in test mode
    pub pi_cli: PathBuf,
    pub node: PathBuf,
    pub logs_dir: PathBuf,
    pub gen_agent_dir: PathBuf,
    pub max_live: usize,
    /// git executable: the bundled runtime\git when present, else "git" from PATH
    pub git: PathBuf,
    /// project folders under any of these are local-only (QD_LOCAL_ONLY_ROOTS, ';'-separated; else state\boundary.json
    /// "localOnlyRoots"; else none)
    pub local_only_roots: Vec<PathBuf>,
    /// that file and how it was when it was read (None: something else named the folders). It is looked at again while Vabrik runs (`LiveCfg`)
    pub boundary: Option<(PathBuf, Stamp)>,
    /// how long a delegate waits for the scheduler to give it the model card (QD_SCHED_TIMEOUT_MS)
    pub sched_timeout_ms: u64,
    /// how long one sub-agent may stand still before it is stopped (QD_SUB_TIMEOUT_MS); at work it may stay LONGEST times that (projects.rs)
    pub sub_timeout_ms: u64,
    /// the Claude Code CLI (runtime\claude); a test may point QD_CLAUDE_BIN at a fake (test mode only)
    pub claude_bin: PathBuf,
    /// CLAUDE_CONFIG_DIR for every Claude launch: <Vabrik root>\state\claude (QD_CLAUDE_CONFIG, test mode only)
    pub claude_config: PathBuf,
    /// check the Claude sign-in once at startup (QD_CLAUDE_AUTOCHECK=0 turns it off; the selftest's non-test-mode part
    /// does, so no test ever runs the real CLI)
    pub claude_autocheck: bool,
    /// the Antigravity CLI (agy, Gemini; from PATH); a test may point QD_AGY_BIN at a fake (test mode only; default
    /// desk\test\fake-agy.mjs, so no test ever sends a prompt to Gemini)
    pub gemini_bin: PathBuf,
    /// the Codex CLI (runtime\codex, put there by the Updates page) and CODEX_HOME for every launch of it; a test may point
    /// QD_CODEX_BIN at a fake (test mode only; default desk\test\fake-codex.mjs)
    pub codex_bin: PathBuf,
    pub codex_home: PathBuf,
    /// the Devin CLI (devin.rs, find) and Vabrik's own folder for it; a test may point QD_DEVIN_BIN at a fake (test mode only;
    /// default desk\test\fake-devin.mjs)
    pub devin_bin: PathBuf,
    pub devin_home: PathBuf,
    /// GitHub's command line, if the owner has it (pulls.rs); empty = not here. A test sets a stand-in with QD_GH ("exe|arg")
    pub gh: Vec<String>,
}

/// the Codex CLI's own executable (npm's launcher only runs it)
pub fn codex_exe(llm: &Path) -> PathBuf {
    let (kind, made) = if cfg!(unix) { ("codex-linux-x64", "x86_64-unknown-linux-musl") } else { ("codex-win32-x64", "x86_64-pc-windows-msvc") };
    llm.join("runtime/codex/node_modules/@openai").join(kind).join("vendor").join(made).join("bin").join(format!("codex{}", crate::os::EXE))
}

/// Claude Code's program in the package npm brings for this system
pub const CLAUDE_FILE: &str = crate::os::says("claude-code-win32-x64/claude.exe", "claude-code-linux-x64/claude");
/// the Claude Code CLI's own executable (the .cmd wrapper only runs it)
pub fn claude_exe(llm: &Path) -> PathBuf {
    let home = llm.join(crate::os::rel(r"runtime\claude\node_modules\@anthropic-ai"));
    let bin = home.join(crate::os::rel(r"claude-code\bin\claude.exe"));
    // (a Claude window the owner left open updates itself, and that moved bin\claude.exe away twice without a new one in its
    // place. The same program also lies in the package for Windows, which that update leaves alone)
    let part = CLAUDE_FILE;
    let whole = [home.join("claude-code/node_modules/@anthropic-ai").join(part), home.join(part)];
    whole.into_iter().find(|p| p.is_file()).unwrap_or(bin)
}

/// an executable on PATH (the Antigravity CLI installs itself there through winget)
pub fn on_path(exe: &str) -> Option<PathBuf> {
    vars().iter().find(|(k, _)| k.eq_ignore_ascii_case("PATH")).and_then(|(_, p)| std::env::split_paths(p).map(|d| d.join(exe)).find(|f| f.is_file()))
}

/// the Antigravity CLI: on PATH, else where Google's own script or winget puts it (its Links folder, or the package folder itself)
fn find_gh() -> Vec<String> {
    let exe = format!("gh{}", crate::os::EXE);
    let std = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("GitHub CLI").join(&exe)).filter(|p| p.is_file());
    on_path(&exe).or(std).map(|p| vec![p.to_string_lossy().into_owned()]).unwrap_or_default()
}
pub fn find_agy() -> PathBuf {
    if let Some(p) = on_path(&format!("agy{}", crate::os::EXE)) {
        return p;
    }
    if cfg!(unix) {
        return crate::os::home().map(|h| h.join(".local/bin/agy")).filter(|p| p.is_file()).unwrap_or("agy".into());
    }
    if let Some(la) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        // (Google's own script puts it here)
        let own = la.join("agy").join("bin").join("agy.exe");
        if own.is_file() {
            return own;
        }
        let wg = la.join("Microsoft").join("WinGet");
        let link = wg.join("Links").join("agy.exe");
        if link.is_file() {
            return link;
        }
        if let Ok(d) = std::fs::read_dir(wg.join("Packages")) {
            for e in d.flatten() {
                if e.file_name().to_string_lossy().starts_with("Google.AntigravityCLI_") && e.path().join("agy.exe").is_file() {
                    return e.path().join("agy.exe");
                }
            }
        }
    }
    PathBuf::from("agy.exe")
}

/// the owner's own confidential folders, from a file on their PC: which ones they are is not this program's to know. Without the file there are none.
/// A file that is there but cannot be read must not unlock them: then every folder is local-only until it is put right
fn local_only_roots(get: &dyn Fn(&str) -> Option<String>, state_dir: &Path) -> Vec<PathBuf> {
    if let Some(s) = get("QD_LOCAL_ONLY_ROOTS").filter(|s| !s.trim().is_empty()) {
        return and_real(s.split(';').map(str::trim).filter(|x| !x.is_empty()).map(PathBuf::from).collect());
    }
    let p = state_dir.join("boundary.json");
    boundary_of(&p).unwrap_or_else(|| {
        eprintln!("{} cannot be read, so every project is kept on local models. It holds {{\"localOnlyRoots\": [\"C:\\\\folder\\\\\"]}}", p.display());
        vec![PathBuf::new()] // above every folder (inside())
    })
}
/// what stands in that file. None: it is there and cannot be read
fn boundary_of(p: &Path) -> Option<Vec<PathBuf>> {
    let text = match std::fs::read_to_string(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(vec![]),
        t => t.unwrap_or_default(),
    };
    // (Windows' own editors may put a mark in front of the text)
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    v["localOnlyRoots"].as_array().and_then(|a| a.iter().map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from)).collect()).map(and_real)
}
/// beside each folder the place where it really is: it may be written by way of a link, and a project be opened at the other end of it
fn and_real(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for r in roots {
        let real = realpath(&r).ok().filter(|p| comps_lower(p) != comps_lower(&r));
        out.push(r);
        out.extend(real);
    }
    out
}

/// when a file was written last, and how long it is. None: it is not there
pub type Stamp = Option<(std::time::SystemTime, u64)>;
fn stamp(p: &Path) -> Stamp {
    std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
}
/// the settings of a Vabrik that runs. They stay what they were at its start, but for the folders that stay on this PC: one that the owner
/// writes into their file while it runs is closed from then on (`look`), not from the next start
pub struct LiveCfg {
    now: std::sync::RwLock<&'static Config>,
    seen: std::sync::Mutex<Stamp>,
}
impl std::ops::Deref for LiveCfg {
    type Target = Config;
    fn deref(&self) -> &Config {
        *self.now.read().unwrap_or_else(|e| e.into_inner())
    }
}
impl LiveCfg {
    pub fn new(cfg: Config) -> LiveCfg {
        let seen = std::sync::Mutex::new(cfg.boundary.as_ref().and_then(|b| b.1));
        // (each of them stays in memory: there is one more only when the owner has changed that file)
        LiveCfg { now: std::sync::RwLock::new(Box::leak(Box::new(cfg))), seen }
    }
    /// reads the file again if it has changed. true: other folders stay on this PC now than before
    pub fn look(&self) -> bool {
        let Some(f) = self.boundary.as_ref().map(|b| b.0.clone()) else { return false };
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        for n in 0..3 {
            let now = stamp(&f);
            // (a file that is gone while Vabrik runs unlocks nothing: an editor may be putting a new one in its place)
            if now == *seen || now.is_none() {
                return false;
            }
            let roots = boundary_of(&f);
            // (perhaps it is being written this very moment)
            if stamp(&f) != now || roots.is_none() && n < 2 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
            *seen = now;
            let roots = roots.unwrap_or_else(|| vec![PathBuf::new()]);
            if roots == self.local_only_roots {
                return false;
            }
            let new = Config { local_only_roots: roots, ..Config::clone(self) };
            *self.now.write().unwrap_or_else(|e| e.into_inner()) = Box::leak(Box::new(new));
            return true;
        }
        false
    }
}
/// a folder that is to stay on this PC and is nowhere (moved, renamed, mistyped): what is at its new place is not kept, so the owner is told
pub fn boundary_lost(cfg: &Config) -> Option<String> {
    let l: Vec<String> = cfg.local_only_roots.iter().filter(|r| !r.as_os_str().is_empty() && std::fs::metadata(r).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)).map(|r| r.display().to_string()).collect();
    (!l.is_empty()).then(|| format!("Not there, although it is to stay on this PC: {}. If you moved or renamed it, write its new place into {}.", l.join(", "), cfg.state_dir.join("boundary.json").display()))
}

/// The main folder: the one holding llmroot.py, searched upward from `start`.
pub fn find_llmroot_from(start: &Path) -> Option<PathBuf> {
    let mut p = Some(start);
    while let Some(d) = p {
        if d.join("llmroot.py").is_file() {
            return Some(d.to_path_buf());
        }
        p = d.parent();
    }
    None
}

/// this program, to be started again beside itself. (Linux says "<file> (deleted)" when a new one was put in its place meanwhile)
pub fn my_exe() -> std::io::Result<PathBuf> {
    let e = std::env::current_exe()?;
    let now = e.to_str().and_then(|s| s.strip_suffix(" (deleted)")).map(PathBuf::from).filter(|p| p.is_file());
    Ok(now.unwrap_or(e))
}

pub fn find_llmroot() -> PathBuf {
    let exe = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf()));
    if let Some(r) = exe.as_deref().and_then(find_llmroot_from) {
        return r;
    }
    if let Some(r) = std::env::current_dir().ok().as_deref().and_then(find_llmroot_from) {
        return r;
    }
    // no main folder yet (a program copied by itself): the program's own folder, never a fixed path
    exe.unwrap_or_else(|| PathBuf::from("."))
}

impl Config {
    /// may models run now? A PC whose graphics card is shared with other work has a switch (qwen-mode.ps1 in the main folder, or a
    /// flag file named by a test) that says so; any other PC has none, and there models may always run
    pub fn mode_on(&self) -> bool {
        self.qwen_flag.exists() || (!self.mode_switch && !self.llm_root.join("qwen-mode.ps1").is_file())
    }
    /// the script that switches it, on a PC that has one (mode.rs)
    pub fn mode_script(&self) -> Option<PathBuf> {
        let own = (!self.test_mode && !self.mode_switch).then(|| self.llm_root.join("qwen-mode.ps1"));
        self.mode_script.clone().or(own).filter(|p| p.is_file())
    }
    /// `get` reads a QD_* variable (the process environment, or a test's own table).
    pub fn load(get: &dyn Fn(&str) -> Option<String>) -> Config {
        let llm = find_llmroot();
        let root = llm.join("app");
        let pick = |k: &str, d: PathBuf| get(k).filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or(d);
        let state_dir = pick("QD_STATE", root.join("state"));
        let test_mode = get("QD_TEST").as_deref() == Some("1");
        let node_own = crate::os::node_in(&llm);
        let git_own = crate::os::git_in(&llm);
        let ms = |k: &str, d: u64| get(k).and_then(|s| s.parse().ok()).unwrap_or(d);
        Config {
            git: if git_own.is_file() { git_own } else { PathBuf::from("git") },
            boundary: get("QD_LOCAL_ONLY_ROOTS").is_none_or(|s| s.trim().is_empty()).then(|| state_dir.join("boundary.json")).map(|p| (p.clone(), stamp(&p))),
            local_only_roots: local_only_roots(get, &state_dir),
            sched_timeout_ms: ms("QD_SCHED_TIMEOUT_MS", 20 * 60 * 1000),
            sub_timeout_ms: ms("QD_SUB_TIMEOUT_MS", 60 * 60 * 1000),
            // tests never run the real CLI: the fake (desk\test\fake-claude.mjs) unless QD_CLAUDE_BIN names another
            claude_bin: if test_mode { get("QD_CLAUDE_BIN").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| desk_dir(&llm).join(crate::os::rel(r"test\fake-claude.mjs"))) } else { claude_exe(&llm) },
            claude_config: if test_mode { pick("QD_CLAUDE_CONFIG", state_dir.join("claude")) } else { llm.join("state").join("claude") },
            claude_autocheck: get("QD_CLAUDE_AUTOCHECK").as_deref() != Some("0"),
            gemini_bin: if test_mode { get("QD_AGY_BIN").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| desk_dir(&llm).join(crate::os::rel(r"test\fake-agy.mjs"))) } else { find_agy() },
            codex_bin: if test_mode { get("QD_CODEX_BIN").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| desk_dir(&llm).join(crate::os::rel(r"test\fake-codex.mjs"))) } else { codex_exe(&llm) },
            devin_bin: if test_mode { get("QD_DEVIN_BIN").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| desk_dir(&llm).join(crate::os::rel(r"test\fake-devin.mjs"))) } else { crate::devin::find(&llm) },
            devin_home: if test_mode { pick("QD_DEVIN_HOME", state_dir.join("devin")) } else { llm.join("state").join("devin") },
            gh: if test_mode { get("QD_GH").map(|s| s.split('|').filter(|x| !x.is_empty()).map(String::from).collect()).unwrap_or_default() } else { find_gh() },
            codex_home: if test_mode { pick("QD_CODEX_HOME", state_dir.join("codex")) } else { llm.join("state").join("codex") },
            agent_dir: pick("QD_AGENT_DIR", llm.join("pi").join("agent")),
            sessions_dir: pick("QD_SESSIONS", root.join("sessions")),
            gen_agent_dir: state_dir.join("agent"),
            state_dir,
            cards: pick("QD_CARDS", root.join("cards")),
            mode_switch: get("QD_QWEN_FLAG").is_some_and(|s| !s.is_empty()),
            mode_script: get("QD_MODE_SCRIPT").filter(|s| !s.is_empty()).map(PathBuf::from),
            qwen_flag: pick("QD_QWEN_FLAG", llm.join("state").join("qwen-mode.on")),
            guard_image: get("QD_GUARD_IMAGE").filter(|s| !s.is_empty()).unwrap_or_else(|| format!("llama-server{}", crate::os::EXE)),
            idle_ms: get("QD_IDLE_MS").and_then(|s| s.parse().ok()).unwrap_or(15 * 60 * 1000),
            workspace: pick("QD_WORKSPACE", root.join("workspace")),
            model: get("QD_MODEL").filter(|s| !s.is_empty()).unwrap_or_else(|| "local/qwen4".into()),
            chain_cmd: if test_mode { get("QD_CHAIN_CMD").filter(|s| !s.is_empty()).map(PathBuf::from) } else { None },
            test_mode,
            pi_cli: llm.join(crate::os::rel(r"pi\node_modules\@earendil-works\pi-coding-agent\dist\bundle\cli.js")),
            node: if node_own.is_file() { node_own } else { PathBuf::from("node") },
            logs_dir: root.join("logs"),
            max_live: 3,
            root,
            gamekit: if test_mode { get("QD_GAMEKIT").map(PathBuf::from).unwrap_or_default() } else { PathBuf::new() },
            llm_root: llm,
        }
    }
    /// where the Claude Code CLI is right now. An update can put it into another folder while this window is open, so it is
    /// looked up for every launch and never remembered from the start (a test's stand-in stays what it is)
    pub fn claude_now(&self) -> PathBuf {
        if self.test_mode { self.claude_bin.clone() } else { claude_exe(&self.llm_root) }
    }
    /// where Google's program for Gemini is right now: the owner may put it here while this window is open
    pub fn gemini_now(&self) -> PathBuf {
        if self.test_mode || self.gemini_bin.is_file() { self.gemini_bin.clone() } else { find_agy() }
    }
    /// the same for Devin's
    pub fn devin_now(&self) -> PathBuf {
        if self.test_mode || self.devin_bin.is_file() { self.devin_bin.clone() } else { crate::devin::find(&self.llm_root) }
    }
    pub fn from_env() -> Config {
        Config::load(&|k| std::env::var(k).ok())
    }
}

/// the source folder this program was built in (<folder>\\target\\release\\vabrik.exe), so that a test, or a try with a real
/// model, covers the extensions that belong to it and not the installed copy's; for the installed program its own folder
pub fn desk_dir(llm: &Path) -> PathBuf {
    let own = std::env::current_exe().ok().and_then(|e| e.ancestors().nth(3).map(|p| p.to_path_buf()));
    own.filter(|d| d.join("extensions").join("orchestrate.ts").is_file() && d.join("Cargo.toml").is_file()).unwrap_or_else(|| llm.join("desk"))
}

// ---------------------------------------------------------------- JSON files
pub fn read_json(p: &Path) -> Option<Value> {
    let s = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&s).ok()
}

pub use crate::store::write_json;

pub fn obj(v: &Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

/// JavaScript String(number)
pub fn js_num(n: &serde_json::Number) -> String {
    if n.is_i64() || n.is_u64() {
        return n.to_string();
    }
    let f = n.as_f64().unwrap_or(0.0);
    if f.fract() == 0.0 && f.abs() < 1e21 {
        format!("{}", f as i128)
    } else {
        format!("{}", f)
    }
}

/// JavaScript String(v) for strings and numbers
/// the same words without the signs of Markdown, for a place that shows one plain line of them
pub fn unmarked(s: &str) -> String {
    let words = s.split(' ').filter(|w| w.is_empty() || !w.chars().all(|c| c == '#') && *w != "*" && *w != "**");
    words
        .map(|w| {
            let w = w.replace("**", "").replace('`', "");
            // (a single star stands before or behind a word, or behind it and its full stop; one between two figures is a sum)
            let w = w.strip_prefix('*').unwrap_or(&w);
            let end = w.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
            match end.strip_suffix('*') {
                Some(e) => format!("{}{}", e, &w[end.len()..]),
                None => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => js_num(n),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        _ => v.to_string(),
    }
}

pub fn text_of(c: &Value) -> String {
    match c {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .filter(|p| p.get("type").and_then(Value::as_str) == Some("text"))
            .map(|p| p.get("text").map(js_string_or_empty).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}
fn js_string_or_empty(v: &Value) -> String {
    match v {
        Value::Null => String::new(), // Array.join prints null/undefined as ""
        _ => js_string(v),
    }
}

/// a session's title from its first message: the first sentence without the asking around it, cut between words
pub fn auto_title(t: &str) -> String {
    capital(&short_title(t))
}
/// the same for names of files, which keep the letters they have
pub fn short_title(t: &str) -> String {
    let mut s: String = t.split_whitespace().collect::<Vec<_>>().join(" ");
    s = s.trim_start_matches(['#', '>', '*', '`', '-', ' ']).to_string();
    let before = s.len();
    'again: loop {
        for p in ["please ", "hey, ", "hey ", "hi, ", "hi ", "hello, ", "ok, ", "ok ", "so, ", "can you ", "could you ", "would you ", "i want you to ", "i need you to ", "i'd like you to "] {
            if s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)) && s.len() > p.len() + 3 {
                s = s[p.len()..].to_string();
                continue 'again;
            }
        }
        break;
    }
    if let Some(e) = [". ", "? ", "! "].iter().filter_map(|m| s.find(m)).min().filter(|e| *e >= 12) {
        s.truncate(e);
    }
    if s.len() < before {
        s = s.trim_end_matches('?').to_string();
    }
    if s.chars().count() > 60 {
        let cut: String = s.chars().take(59).collect();
        let e = cut.rfind(' ').filter(|e| *e > 30).unwrap_or(cut.len());
        s = format!("{}…", cut[..e].trim_end_matches([',', ';', ':', ' ']));
    }
    if s.is_empty() { "New session".into() } else { s }
}
/// a title begins with a large letter, unless its first word is a name of its own ("iPhone", "main.rs", "x86")
pub fn capital(t: &str) -> String {
    let word = t.split_whitespace().next().unwrap_or("").trim_end_matches([',', ':', ';', '!', '?', '.', '\u{2026}']);
    if word.is_empty() || !word.chars().all(|c| c.is_lowercase() || c == '\'') {
        return t.into();
    }
    let mut c = t.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// at most `n` bytes from the start of a text, never cut inside a letter
pub fn clip(s: &str, n: usize) -> &str {
    &s[..s.floor_char_boundary(n)]
}

pub fn str_of<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

// ---------------------------------------------------------------- processes
pub fn hidden(cmd: &mut Command) -> &mut Command {
    crate::os::quiet(cmd, false)
}
/// ... for work that nobody waits for: whatever else runs on this PC goes first
pub fn hidden_low(cmd: &mut Command) -> &mut Command {
    crate::os::quiet(cmd, true)
}

/// this program's environment (a test on its own thread puts another PC's in its place)
pub fn vars() -> Vec<(String, String)> {
    #[cfg(test)]
    if let Some(v) = tests::VARS.with(|v| v.borrow().clone()) {
        return v;
    }
    let mut e: Vec<(String, String)> = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
    longer_path(&mut e, &crate::os::path_lists());
    e
}
/// What was installed since Vabrik started stands in Windows' own list of places, not in the one this program was started with:
/// a model that had just installed Rust wrote the place of cargo into every command (the owner, 26 Dec 2026). Added at the end,
/// so nothing that was found before is found somewhere else
fn longer_path(e: &mut Vec<(String, String)>, lists: &[String]) {
    let have = e.iter().find(|(k, _)| k.eq_ignore_ascii_case("PATH")).map(|x| x.1.clone()).unwrap_or_default();
    let key = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let mut seen: Vec<String> = std::env::split_paths(&have).map(|p| key(&p)).collect();
    let mut all = have.trim_end_matches(crate::os::PATH_SEP).to_string();
    for d in lists.iter().flat_map(|l| std::env::split_paths(l).collect::<Vec<_>>()) {
        if d.is_absolute() && !off_pc(&d) && !seen.contains(&key(&d)) && d.is_dir() {
            seen.push(key(&d));
            all = format!("{}{}{}", all, if all.is_empty() { String::new() } else { crate::os::PATH_SEP.to_string() }, d.display());
        }
    }
    match e.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("PATH")) {
        Some(x) => x.1 = all,
        None if !all.is_empty() => e.push(("PATH".into(), all)),
        None => {}
    }
}
pub fn env_dropped(name: &str) -> bool {
    let u = name.to_ascii_uppercase();
    const ANY: [&str; 6] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL"];
    const START: [&str; 11] = ["ANTHROPIC", "CLAUDE", "OPENAI", "CODEX", "GEMINI", "GOOGLE_", "AWS_", "AZURE_", "GH_", "GITHUB_", "HF_"];
    if ANY.iter().any(|w| u.contains(w)) || START.iter().any(|w| u.starts_with(w)) {
        return true;
    }
    // (git's settings in variables come in threes, a count, names and values, and a name goes above: with only some of them left no git runs.
    // The values may hold a sign-in, too)
    if u == "GIT_CONFIG_COUNT" || u.starts_with("GIT_CONFIG_VALUE_") {
        return true;
    }
    u.starts_with("NPM_CONFIG_") && u["NPM_CONFIG_".len()..].contains("AUTH")
}

/// Copy of the environment minus credential-ish names, plus QD_STATE_DIR and PI_OFFLINE=1, and Git where the PC has none.
pub fn clean_env(cfg: &Config) -> Vec<(String, String)> {
    let mut e = vars();
    e.retain(|(k, _)| !env_dropped(k) && k != "QD_STATE_DIR" && k != "PI_OFFLINE");
    crate::gitbash::add(cfg, &mut e);
    crate::gamekit::add(cfg, &mut e);
    e.push(("QD_STATE_DIR".into(), cfg.state_dir.to_string_lossy().into_owned()));
    e.push(("PI_OFFLINE".into(), "1".into()));
    e
}

pub fn apply_clean_env(cmd: &mut Command, cfg: &Config) {
    cmd.env_clear();
    cmd.envs(clean_env(cfg));
}

pub use crate::os::{card_memory_own, card_memory_used, kill_tree, programs};
/// run a command, return stdout as text ("" on error or timeout)
pub fn exec_out(cmd: &str, args: &[&str], timeout_ms: u64) -> String {
    let child = hidden(Command::new(cmd).args(args)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return String::new() };
    let pid = child.id();
    let mut out = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(o) = out.as_mut() {
            let _ = std::io::Read::read_to_end(o, &mut s);
        }
        s
    });
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => {
                let s = reader.join().unwrap_or_default();
                return if st.success() { String::from_utf8_lossy(&s).into_owned() } else { String::new() };
            }
            Ok(None) => {}
            Err(_) => return String::new(),
        }
        if start.elapsed().as_millis() as u64 > timeout_ms {
            kill_tree(pid);
            let _ = child.wait();
            return String::new();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

pub fn write_line(w: &mut impl Write, v: &Value) -> bool {
    let mut s = serde_json::to_string(v).unwrap_or_default();
    s.push('\n');
    w.write_all(s.as_bytes()).and_then(|_| w.flush()).is_ok()
}

// ---------------------------------------------------------------- strict LF framing
/// Splits a byte stream at 0x0A only (U+2028/2029 inside JSON strings are not line ends), strips one trailing CR,
/// skips empty lines.
#[derive(Default)]
pub struct LineFramer {
    buf: Vec<u8>,
}
impl LineFramer {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        // (only what is new is searched: a chat of 70 MB comes as one line, in pieces)
        let mut at = self.buf.len();
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        let mut start = 0;
        while let Some(i) = self.buf[at..].iter().position(|&b| b == b'\n').map(|n| at + n - start) {
            let mut line = &self.buf[start..start + i];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            if !line.is_empty() {
                out.push(String::from_utf8_lossy(line).into_owned());
            }
            start += i + 1;
            at = start;
        }
        self.buf.drain(..start);
        out
    }
    pub fn pending_len(&self) -> usize {
        self.buf.len()
    }
    pub fn clear(&mut self) {
        self.buf.clear();
    }
    pub fn take_rest(&mut self) -> String {
        let s = String::from_utf8_lossy(&self.buf).into_owned();
        self.buf.clear();
        s
    }
}

// ---------------------------------------------------------------- paths
/// lexical normalisation (like path.resolve without the cwd step)
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                let can_pop = matches!(out.components().next_back(), Some(Component::Normal(_)));
                if can_pop {
                    out.pop();
                }
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// path.resolve(base, p)
pub fn resolve(base: &Path, p: &str) -> PathBuf {
    let pp = Path::new(p);
    if pp.is_absolute() {
        normalize(pp)
    } else {
        let b = if base.is_absolute() { base.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(base) };
        normalize(&b.join(pp))
    }
}

/// a path that leads to another computer or names a device, told from its text alone (\\server\share, //server/share,
/// \\?\..., \\.\..., \??\...). Looking at such a file, even only whether it is there, makes Windows call that computer
/// and sign in to it, so a path that comes from a model or a file is asked this first. A drive letter is never one, also
/// when the owner made it stand for a network folder.
pub fn off_pc(p: &Path) -> bool {
    let s: String = p.to_string_lossy().chars().take(4).map(|c| if c == '/' { '\\' } else { c }).collect();
    s.starts_with(r"\\") || s == r"\??\"
}

/// where a link on the way to `p` leads, when that is another computer or a device. Read from the links themselves;
/// nothing at their other end is touched
pub fn link_off_pc(p: &Path) -> Option<PathBuf> {
    let mut todo = normalize(p);
    'link: for _ in 0..64 {
        let mut at = PathBuf::new();
        let mut parts = todo.components();
        while let Some(c) = parts.next() {
            at.push(c.as_os_str());
            if !matches!(c, Component::Normal(_)) {
                continue;
            }
            let Ok(to) = std::fs::read_link(&at) else { continue };
            // a drive mounted in a folder is this PC's own
            if to.to_string_lossy().starts_with(r"\\?\Volume{") {
                continue;
            }
            let on = normalize(&at.parent().unwrap_or(Path::new("")).join(&to).join(parts.as_path()));
            if off_pc(&to) {
                return Some(on);
            }
            todo = on;
            continue 'link;
        }
        return None;
    }
    None
}

/// the pieces of a path. (On Windows the drive says that it is a full one; elsewhere the first / does)
fn comps(p: &Path) -> Vec<String> {
    normalize(p).components().filter(|c| cfg!(unix) || !matches!(c, Component::RootDir)).map(|c| c.as_os_str().to_string_lossy().trim_end_matches(if cfg!(unix) { &['/'][..] } else { &['\\', '/'][..] }).to_string()).collect()
}
pub fn comps_lower(p: &Path) -> Vec<String> {
    comps(p).into_iter().map(|c| c.to_lowercase()).collect()
}
/// ... as this system tells one name from another: on Linux `Notes` and `notes` are two
fn comps_here(p: &Path) -> Vec<String> {
    if cfg!(unix) { comps(p) } else { comps_lower(p) }
}
fn below(c: &[String], p: &[String]) -> bool {
    c.len() > p.len() && c[..p.len()] == p[..]
}

/// child strictly inside parent. For what somebody MAY because it is in there; what is kept from somebody asks `under`
pub fn inside(child: &Path, parent: &Path) -> bool {
    below(&comps_here(child), &comps_here(parent))
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    comps_here(a) == comps_here(b)
}
/// this folder or something in it, capitals or not: for folders that are kept from somebody. Also on Linux, where a drive of Windows or a USB
/// stick takes `Secret` and `secret` for one, a folder that is written another way is not another folder here
pub fn under(p: &Path, root: &Path) -> bool {
    let (p, r) = (comps_lower(p), comps_lower(root));
    p == r || below(&p, &r)
}

/// realpath without the \\?\ prefix
pub fn realpath(p: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(p).map(short_form)
}
/// a path as Windows gives it (\\?\C:\..., \\?\UNC\server\...), as people write it
pub fn short_form(r: PathBuf) -> PathBuf {
    let s = r.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{}", rest));
    }
    match s.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => r,
    }
}

pub fn basename(p: &str) -> String {
    let t = p.trim_end_matches(['\\', '/']);
    t.rsplit(['\\', '/']).next().unwrap_or("").to_string()
}

/// cards keep model paths relative to the main folder (models\..., lab\..., state\...)
pub fn abs_in(llm: &Path, p: &str) -> String {
    let lower_ok = ["models", "lab", "state"]
        .iter()
        .any(|pre| p.len() > pre.len() && p.starts_with(pre) && matches!(p.as_bytes()[pre.len()], b'\\' | b'/'));
    if !Path::new(p).is_absolute() && lower_ok {
        llm.join(p).to_string_lossy().into_owned()
    } else {
        p.to_string()
    }
}

// ---------------------------------------------------------------- random ids
pub fn rand_hex(bytes: usize) -> String {
    let mut out = String::new();
    while out.len() < bytes * 2 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(now_ms());
        h.write_u32(std::process::id());
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out.truncate(bytes * 2);
    out
}

// ---------------------------------------------------------------- time
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

pub use crate::os::local_time;

pub fn local_day(ms: u64) -> (u16, u16, u16) {
    let t = local_time(ms);
    (t.year, t.month, t.day)
}

/// new Date().toISOString() with ':' and '.' replaced by '-'
pub fn iso_for_file(ms: u64) -> String {
    let (y, m, d, h, mi, s, k) = crate::os::utc(ms);
    format!("{:04}-{:02}-{:02}T{:02}-{:02}-{:02}-{:03}Z", y, m, d, h, mi, s, k)
}

pub fn local_datetime_string(ms: u64) -> String {
    let t = local_time(ms);
    format!("{}/{}/{}, {:02}:{:02}:{:02}", t.month, t.day, t.year, t.hour, t.minute, t.second)
}

/// ISO-8601 timestamp -> epoch ms (UTC "Z" or offset forms; enough for Pi's own timestamps)
pub fn parse_iso_ms(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let mut i = 19;
    let mut frac_ms = 0i64;
    if b.get(i) == Some(&b'.') {
        let st = i + 1;
        i = st;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let digits = &s[st..i];
        let three: String = digits.chars().chain("000".chars()).take(3).collect();
        frac_ms = three.parse().unwrap_or(0);
    }
    let mut off_min = 0i64;
    match b.get(i) {
        Some(b'Z') | None => {}
        Some(b'+') | Some(b'-') => {
            let sign = if b[i] == b'-' { -1 } else { 1 };
            let oh = n(i + 1, i + 3)?;
            let om = if b.get(i + 3) == Some(&b':') { n(i + 4, i + 6)? } else { n(i + 3, i + 5).unwrap_or(0) };
            off_min = sign * (oh * 60 + om);
        }
        _ => return None,
    }
    // days from civil
    let yy = if mo <= 2 { y - 1 } else { y };
    let era = if yy >= 0 { yy } else { yy - 399 } / 400;
    let yoe = yy - era * 400;
    let mp = (mo + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let ms = ((days * 86400 + h * 3600 + mi * 60 + se) - off_min * 60) * 1000 + frac_ms;
    if ms > 0 { Some(ms as u64) } else { None }
}

pub fn ago(ms: u64) -> String {
    let s = (now_ms().saturating_sub(ms)) as f64 / 1000.0;
    if s < 45.0 {
        "just now".into()
    } else if s < 3600.0 {
        format!("{} min ago", (s / 60.0).round() as u64)
    } else if s < 86400.0 {
        format!("{} h ago", (s / 3600.0).round() as u64)
    } else {
        format!("{} d ago", (s / 86400.0).round() as u64)
    }
}

/// 131072 -> "131,072"
pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// the line under a chat's name is plain words
    #[test]
    fn one_line_without_the_signs_of_markdown() {
        for (s, want) in [
            ("# Ten Steps The ladder was ten steps high.", "Ten Steps The ladder was ten steps high."),
            ("**PLEASE WATER THE BASIL** *The pots were never pots.* You", "PLEASE WATER THE BASIL The pots were never pots. You"),
            ("Done. `money.py` is in your folder: **ready**.", "Done. money.py is in your folder: ready."),
            ("It is 2*3 and a * b, in C#, file_name_x", "It is 2*3 and a b, in C#, file_name_x"),
            ("", ""),
        ] {
            assert_eq!(unmarked(s), want);
        }
    }

    /// a line of many megabytes comes in thousands of pieces: each is looked at once
    #[test]
    fn a_very_long_line_is_put_together_quickly() {
        let (mut f, t0) = (LineFramer::default(), std::time::Instant::now());
        let piece = vec![b'x'; 65536];
        for _ in 0..640 {
            assert!(f.push(&piece).is_empty());
        }
        let l = f.push(b"y\nnext\nha");
        assert!(l.len() == 2 && l[0].len() == 640 * 65536 + 1 && l[1] == "next");
        assert_eq!(f.push(b"lf\n"), ["half"]);
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
    }
    /// git refuses every command when its settings in variables have lost their names but not their number
    #[test]
    fn gits_settings_in_variables_go_together() {
        for n in ["GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0", "git_config_value_12"] {
            assert!(env_dropped(n), "{}", n);
        }
        assert!(!env_dropped("GIT_CONFIG_NOSYSTEM") && !env_dropped("PATH"));
    }

    thread_local!(pub static VARS: std::cell::RefCell<Option<Vec<(String, String)>>> = const { std::cell::RefCell::new(None) });
    /// what was installed after this program started is found too, behind everything that was there before
    #[cfg(windows)]
    #[test]
    fn the_path_of_today() {
        let d = std::env::temp_dir().join(format!("od-path-{}", rand_hex(5)));
        for n in ["a", "b", "new"] {
            std::fs::create_dir_all(d.join(n)).unwrap();
        }
        let at = |n: &str| d.join(n).to_string_lossy().into_owned();
        let mut e = vec![("Path".to_string(), format!("{};{};", at("a"), at("b")))];
        longer_path(&mut e, &[format!("{}\\;{};relative;{}", at("A"), at("gone"), at("new")), format!("{};{}", at("new"), r"\\server\share")]);
        assert_eq!(e, [("Path".to_string(), format!("{};{};{}", at("a"), at("b"), at("new")))]);
        let mut none = vec![];
        longer_path(&mut none, &[at("b")]);
        assert_eq!(none, [("PATH".to_string(), at("b"))]);
        // (every Windows has this one, with its variables filled in)
        let all = crate::os::reg_text(windows_sys::Win32::System::Registry::HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "Path").unwrap_or_default();
        assert!(all.to_lowercase().contains(r"\system32") && !all.to_lowercase().contains("%systemroot%"), "{}", all);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// `f` sees another PC's environment (`vars`), on this thread only
    pub fn with_vars<T>(v: Vec<(String, String)>, f: impl FnOnce() -> T) -> T {
        VARS.with(|x| *x.borrow_mut() = Some(v));
        let r = f();
        VARS.with(|x| *x.borrow_mut() = None);
        r
    }

    #[cfg(windows)]
    pub(crate) use witness::Witness;
    #[cfg(windows)]
    mod witness {
    use crate::util::rand_hex;
    /// a named pipe under this PC's own network name: opening or only looking at `path` makes Windows sign in to the
    /// "other computer" 127.0.0.1, and the pipe notices
    pub(crate) struct Witness {
        h: windows_sys::Win32::Foundation::HANDLE,
        pub path: String,
    }
    impl Witness {
        pub fn new() -> Witness {
            use windows_sys::Win32::System::Pipes::*;
            let name = format!("od-test-{}", rand_hex(8));
            let w: Vec<u16> = format!(r"\\.\pipe\{}", name).encode_utf16().chain([0]).collect();
            let h = unsafe { CreateNamedPipeW(w.as_ptr(), 3, PIPE_NOWAIT, 1, 64, 64, 0, std::ptr::null()) };
            assert!(h as isize != -1);
            Witness { h, path: format!(r"\\127.0.0.1\pipe\{}", name) }
        }
        /// was it opened since the last question?
        pub fn touched(&self) -> bool {
            use windows_sys::Win32::System::Pipes::*;
            let r = unsafe { ConnectNamedPipe(self.h, std::ptr::null_mut()) };
            // 535: somebody is connected, 232: somebody was; 536: nobody came
            let hit = r == 0 && matches!(std::io::Error::last_os_error().raw_os_error(), Some(535 | 232));
            if hit {
                unsafe { DisconnectNamedPipe(self.h) };
            }
            hit
        }
    }
    impl Drop for Witness {
        fn drop(&mut self) {
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.h) };
        }
    }
    }

    #[test]
    fn a_path_to_another_computer_is_told_from_its_text() {
        for p in [r"\\h\s\x", "//h/s/x", r"\/h\s", r"\\?\C:\x", r"\\.\pipe\x", r"\??\C:\x", r"\??\UNC\h\s"] {
            assert!(off_pc(Path::new(p)), "{}", p);
        }
        for p in [r"C:\x", "C:/x", r"\x", "/x", "x", "", ".", r"..\x", r"C:\\x", r"?\x", "é"] {
            assert!(!off_pc(Path::new(p)), "{}", p);
        }
        assert_eq!(clip("aéb", 2), "a");
        assert_eq!(clip("aéb", 9), "aéb");
    }
    #[cfg(windows)]
    #[test]
    fn a_link_to_another_computer_is_seen_and_not_followed() {
        let base = std::env::temp_dir().join(format!("od-link-{}", rand_hex(6)));
        std::fs::create_dir_all(base.join("real")).unwrap();
        assert_eq!(link_off_pc(&base.join("real").join("x")), None);
        let w = Witness::new();
        // making a link needs a right that not every account has
        if std::os::windows::fs::symlink_dir(&w.path, base.join("away")).is_ok() && std::os::windows::fs::symlink_dir(base.join("away"), base.join("twice")).is_ok() {
            w.touched();
            for l in ["away", "twice"] {
                assert_eq!(link_off_pc(&base.join(l).join("x.md")), Some(PathBuf::from(&w.path).join("x.md")));
                assert_eq!(crate::rules::real_near(&base.join(l).join("x.md")), PathBuf::from(&w.path).join("x.md"));
                assert!(!crate::rules::within(&base.join(l).join("x.md"), &base));
            }
            assert!(!w.touched());
        } else {
            println!("links could not be made here: not tested");
        }
        let _ = std::fs::remove_dir_all(base);
    }
    #[cfg(windows)]
    #[test]
    fn confidential_folders_come_from_the_owners_file() {
        let d = std::env::temp_dir().join(format!("od-boundary-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let none = |_: &str| None;
        assert!(local_only_roots(&none, &d.join("nothing here")).is_empty(), "no file: no folder is special");
        let with = |b: &[u8]| {
            std::fs::write(d.join("boundary.json"), b).unwrap();
            local_only_roots(&none, &d)
        };
        let two = vec![PathBuf::from(r"D:\secret\"), PathBuf::from(r"E:\x")];
        assert_eq!(with(br#"{"localOnlyRoots": ["D:\\secret\\", "E:\\x"]}"#), two);
        assert_eq!(with("\u{feff}{\"localOnlyRoots\": [\"D:\\\\secret\\\\\", \"E:\\\\x\"]}".as_bytes()), two);
        assert!(with(br#"{"localOnlyRoots": []}"#).is_empty());
        // damaged, another shape, a wrong entry, a path with single backslashes: everything is locked, nothing is unlocked
        for b in [&b"{\"localOnlyRoots\": [\"D:"[..], b"", b"{}", b"[]", br#"{"localOnlyRoots": "D:\\secret"}"#, br#"{"localOnlyRoots": ["D:\\secret", 7]}"#, br#"{"localOnlyRoots": ["D:\secret"]}"#, &[0xff, 0xfe, 0x7b, 0]] {
            let r = with(b);
            assert!(r.len() == 1 && [r"D:\secret\p", r"C:\Users\x", r"\\nas\a\b"].iter().all(|p| inside(Path::new(p), &r[0])), "{:?}: {:?}", String::from_utf8_lossy(b), r);
        }
        assert_eq!(local_only_roots(&|k| (k == "QD_LOCAL_ONLY_ROOTS").then(|| r"F:\a; F:\b".to_string()), &d), vec![PathBuf::from(r"F:\a"), PathBuf::from(r"F:\b")]);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[cfg(unix)]
    #[test]
    fn confidential_folders_come_from_the_owners_file() {
        let d = std::env::temp_dir().join(format!("od-boundary-{}", rand_hex(6)));
        std::fs::create_dir_all(&d).unwrap();
        let none = |_: &str| None;
        assert!(local_only_roots(&none, &d.join("nothing here")).is_empty(), "no file: no folder is special");
        let with = |b: &[u8]| {
            std::fs::write(d.join("boundary.json"), b).unwrap();
            local_only_roots(&none, &d)
        };
        assert_eq!(with(br#"{"localOnlyRoots": ["/home/a/secret/", "/srv/x"]}"#), [PathBuf::from("/home/a/secret/"), PathBuf::from("/srv/x")]);
        assert!(with(br#"{"localOnlyRoots": []}"#).is_empty());
        // damaged, another shape, a wrong entry: everything is locked, nothing is unlocked
        for b in [&b"{\"localOnlyRoots\": [\"/ho"[..], b"", b"{}", b"[]", br#"{"localOnlyRoots": "/home/a"}"#, br#"{"localOnlyRoots": ["/home/a", 7]}"#, &[0xff, 0xfe, 0x7b, 0]] {
            let r = with(b);
            assert!(r.len() == 1 && ["/home/a/secret/p", "/srv/x", "/mnt/nas/a"].iter().all(|p| under(Path::new(p), &r[0])), "{:?}: {:?}", String::from_utf8_lossy(b), r);
        }
        assert_eq!(local_only_roots(&|k| (k == "QD_LOCAL_ONLY_ROOTS").then(|| "/a; /b".to_string()), &d), [PathBuf::from("/a"), PathBuf::from("/b")]);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// what somebody may open is compared letter by letter, what is kept from them is not (docs/SECURITY.md, rule 22)
    #[cfg(unix)]
    #[test]
    fn a_wrong_case_opens_nothing_and_slips_past_no_lock() {
        let p = Path::new;
        assert!(inside(p("/a/b/c"), p("/a/b")) && !inside(p("/A/b/c"), p("/a/b")) && !inside(p("/a/b"), p("/a/b")) && !inside(p("/a/bc"), p("/a/b")));
        assert!(same_path(p("/a/b"), p("/a/b/")) && !same_path(p("/a/B"), p("/a/b")));
        assert!(under(p("/a/b/c"), p("/a/b")) && under(p("/A/B/c"), p("/a/b")) && !under(p("/a/bc"), p("/a/b")));
        assert_eq!(resolve(p("/a/b"), "../c"), PathBuf::from("/a/c"));
        assert_eq!(abs_in(p("/home/a/v"), "models/x.gguf"), "/home/a/v/models/x.gguf");
        assert_eq!(abs_in(p("/home/a/v"), "modelsx/x.gguf"), "modelsx/x.gguf");
    }
    #[test]
    fn framing_lf_only() {
        let mut f = LineFramer::default();
        let a = "{\"a\":\"x\u{2028}y\u{2029}z\"}";
        let mut bytes = a.as_bytes().to_vec();
        bytes.extend_from_slice(b"\r\n\n{\"b\":1}\r\n{\"c\":");
        let lines = f.push(&bytes[..7]);
        assert!(lines.is_empty());
        let lines = f.push(&bytes[7..]);
        assert_eq!(lines.len(), 2);
        let v: Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(v["a"].as_str().unwrap(), "x\u{2028}y\u{2029}z");
        assert_eq!(lines[1], "{\"b\":1}");
        assert_eq!(f.pending_len(), 5);
        let lines = f.push(b"2}\n");
        assert_eq!(lines, vec!["{\"c\":2}".to_string()]);
        // CR only inside a line is kept, one trailing CR stripped
        let lines = f.push(b"a\rb\r\r\n");
        assert_eq!(lines, vec!["a\rb\r".to_string()]);
    }
    /// a folder written into the list while Vabrik runs is closed from then on; nothing that goes wrong with the list opens one
    #[test]
    fn the_folders_that_stay_here_are_read_again() {
        let d = std::env::temp_dir().join(format!("od-live-{}", rand_hex(6)));
        for s in ["one", "two"] {
            std::fs::create_dir_all(d.join(s)).unwrap();
        }
        let list = |l: &[&str]| serde_json::json!({"localOnlyRoots": l.iter().map(|s| d.join(s).to_string_lossy().into_owned()).collect::<Vec<_>>()}).to_string();
        let f = d.join("boundary.json");
        std::fs::write(&f, list(&["one"])).unwrap();
        let s = d.to_string_lossy().into_owned();
        let live = LiveCfg::new(Config::load(&|k| (k == "QD_STATE").then(|| s.clone())));
        let shut = |n: &str| crate::lookup::stays_here(&live.local_only_roots, &d.join(n));
        assert!(shut("one") && !shut("two") && !live.look());
        std::fs::write(&f, list(&["one", "two"])).unwrap();
        assert!(live.look() && shut("one") && shut("two") && !live.look() && boundary_lost(&live).is_none());
        // the file away, or damaged: nothing opens
        std::fs::remove_file(&f).unwrap();
        assert!(!live.look() && shut("two"));
        std::fs::write(&f, "{\"localOnlyRoots\": [").unwrap();
        assert!(live.look() && shut("one") && shut("anything"));
        // back again; and an entry that names nothing is told
        std::fs::write(&f, list(&["one", "moved"])).unwrap();
        assert!(live.look() && shut("one") && !shut("two") && boundary_lost(&live).is_some_and(|t| t.contains("moved") && !t.contains("one,")));
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// an entry written by way of a link closes the folder at its other end too
    #[cfg(unix)]
    #[test]
    fn a_linked_entry_counts_at_both_ends() {
        let d = std::env::temp_dir().join(format!("od-live-{}", rand_hex(6)));
        std::fs::create_dir_all(d.join("real")).unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join("link")).unwrap();
        let l = and_real(vec![d.join("link")]);
        assert!(crate::lookup::stays_here(&l, &d.join("real")) && crate::lookup::stays_here(&l, &d.join("link")) && !crate::lookup::stays_here(&l, &d.join("other")));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn env_filter() {
        for k in ["OPENAI_API_KEY", "GH_TOKEN", "my_secret", "AWS_REGION", "NPM_CONFIG__AUTH", "QD_TOKEN", "HF_HOME", "ClaudeX", "GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"] {
            assert!(env_dropped(k), "{k}");
        }
        for k in ["PATH", "USERPROFILE", "NPM_CONFIG_PREFIX", "QD_STATE", "GIT_CONFIG_GLOBAL", "GIT_EDITOR"] {
            assert!(!env_dropped(k), "{k}");
        }
    }
    #[test]
    fn paths() {
        #[cfg(windows)]
        {
            assert!(inside(Path::new(r"D:\a\b\c"), Path::new(r"d:\A\b")));
            assert!(!inside(Path::new(r"D:\a\b"), Path::new(r"D:\a\b")));
            assert!(!inside(Path::new(r"D:\a\bc"), Path::new(r"D:\a\b")));
            assert_eq!(resolve(Path::new(r"D:\a\b"), r"..\c"), PathBuf::from(r"D:\a\c"));
            assert_eq!(abs_in(Path::new(r"D:\Vabrik"), r"models\x.gguf"), r"D:\Vabrik\models\x.gguf");
            assert_eq!(abs_in(Path::new(r"D:\Vabrik"), r"modelsx\x.gguf"), r"modelsx\x.gguf");
        }
        assert_eq!(parse_iso_ms("1970-01-01T00:00:01.500Z"), Some(1500));
        assert_eq!(group(131072), "131,072");
        assert_eq!(js_num(&serde_json::Number::from_f64(131072.0).unwrap()), "131072");
        assert_eq!(auto_title("  a \n b  "), "A b");
        assert_eq!((auto_title("main.rs does not build").as_str(), auto_title("iPhone app, how hard?").as_str(), auto_title("make, then test").as_str()), ("main.rs does not build", "iPhone app, how hard?", "Make, then test"));
        assert_eq!(auto_title("Hey, can you fix the login test? It fails on Windows"), "Fix the login test");
        assert_eq!(auto_title("please"), "Please");
        assert_eq!(auto_title(""), "New session");
        assert_eq!(short_title("garden plan.pdf, beach.jpg"), "garden plan.pdf, beach.jpg");
        assert_eq!(auto_title("add a command line switch that prints the version and the build date of every part"), "Add a command line switch that prints the version and the…");
    }
}

/// debug trace to the file named by OD_DEBUG (unset = nothing)
pub fn dlog(msg: &str) {
    if let Ok(p) = std::env::var("OD_DEBUG") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
            let _ = writeln!(f, "{} [{:?}] {}", now_ms(), std::thread::current().id(), msg);
        }
    }
}
