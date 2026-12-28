// Shared helpers: configuration (paths + QD_* overrides), JSON files, child processes, paths and time.
use serde_json::{Map, Value};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------- configuration
#[derive(Clone, Debug)]
// (an empty one is for tests only: a program without its places would work in the wrong ones)
#[cfg_attr(test, derive(Default))]
pub struct Config {
    pub llm_root: PathBuf,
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
    /// how long a delegate waits for the scheduler to give it the model card (QD_SCHED_TIMEOUT_MS)
    pub sched_timeout_ms: u64,
    /// how long one sub-agent may run before it is stopped (QD_SUB_TIMEOUT_MS)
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
    llm.join(r"runtime\codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\bin\codex.exe")
}

/// the Claude Code CLI's own executable (the .cmd wrapper only runs it)
pub fn claude_exe(llm: &Path) -> PathBuf {
    let home = llm.join(r"runtime\claude\node_modules\@anthropic-ai");
    let bin = home.join(r"claude-code\bin\claude.exe");
    // (a Claude window the owner left open updates itself, and that moved bin\claude.exe away twice without a new one in its
    // place. The same program also lies in the package for Windows, which that update leaves alone)
    let whole = [home.join(r"claude-code\node_modules\@anthropic-ai\claude-code-win32-x64\claude.exe"), home.join(r"claude-code-win32-x64\claude.exe")];
    whole.into_iter().find(|p| p.is_file()).unwrap_or(bin)
}

/// an executable on PATH (the Antigravity CLI installs itself there through winget)
pub fn on_path(exe: &str) -> Option<PathBuf> {
    vars().iter().find(|(k, _)| k.eq_ignore_ascii_case("PATH")).and_then(|(_, p)| std::env::split_paths(p).map(|d| d.join(exe)).find(|f| f.is_file()))
}

/// the Antigravity CLI: on PATH, else where Google's own script or winget puts it (its Links folder, or the package folder itself)
fn find_gh() -> Vec<String> {
    let std = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("GitHub CLI").join("gh.exe")).filter(|p| p.is_file());
    on_path("gh.exe").or(std).map(|p| vec![p.to_string_lossy().into_owned()]).unwrap_or_default()
}
pub fn find_agy() -> PathBuf {
    if let Some(p) = on_path("agy.exe") {
        return p;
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
        return s.split(';').map(str::trim).filter(|x| !x.is_empty()).map(PathBuf::from).collect();
    }
    let p = state_dir.join("boundary.json");
    let text = match std::fs::read_to_string(&p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return vec![],
        t => t.unwrap_or_default(),
    };
    // (Windows' own editors may put a mark in front of the text)
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let roots: Option<Vec<PathBuf>> = v["localOnlyRoots"].as_array().and_then(|a| a.iter().map(|x| x.as_str().map(str::trim).filter(|s| !s.is_empty()).map(PathBuf::from)).collect());
    roots.unwrap_or_else(|| {
        eprintln!("{} cannot be read, so every project is kept on local models. It holds {{\"localOnlyRoots\": [\"C:\\\\folder\\\\\"]}}", p.display());
        vec![PathBuf::new()] // above every folder (inside())
    })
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
        let node_own = llm.join("runtime").join("node").join("node.exe");
        let git_own = llm.join("runtime").join("git").join("cmd").join("git.exe");
        let ms = |k: &str, d: u64| get(k).and_then(|s| s.parse().ok()).unwrap_or(d);
        Config {
            git: if git_own.is_file() { git_own } else { PathBuf::from("git") },
            local_only_roots: local_only_roots(get, &state_dir),
            sched_timeout_ms: ms("QD_SCHED_TIMEOUT_MS", 20 * 60 * 1000),
            sub_timeout_ms: ms("QD_SUB_TIMEOUT_MS", 60 * 60 * 1000),
            // tests never run the real CLI: the fake (desk\test\fake-claude.mjs) unless QD_CLAUDE_BIN names another
            claude_bin: if test_mode { get("QD_CLAUDE_BIN").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| desk_dir(&llm).join(r"test\fake-claude.mjs")) } else { claude_exe(&llm) },
            claude_config: if test_mode { pick("QD_CLAUDE_CONFIG", state_dir.join("claude")) } else { llm.join("state").join("claude") },
            claude_autocheck: get("QD_CLAUDE_AUTOCHECK").as_deref() != Some("0"),
            gemini_bin: if test_mode { get("QD_AGY_BIN").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| desk_dir(&llm).join(r"test\fake-agy.mjs")) } else { find_agy() },
            codex_bin: if test_mode { get("QD_CODEX_BIN").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| desk_dir(&llm).join(r"test\fake-codex.mjs")) } else { codex_exe(&llm) },
            devin_bin: if test_mode { get("QD_DEVIN_BIN").filter(|s| !s.is_empty()).map(PathBuf::from).unwrap_or_else(|| desk_dir(&llm).join(r"test\fake-devin.mjs")) } else { crate::devin::find(&llm) },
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
            guard_image: get("QD_GUARD_IMAGE").filter(|s| !s.is_empty()).unwrap_or_else(|| "llama-server.exe".into()),
            idle_ms: get("QD_IDLE_MS").and_then(|s| s.parse().ok()).unwrap_or(15 * 60 * 1000),
            workspace: pick("QD_WORKSPACE", root.join("workspace")),
            model: get("QD_MODEL").filter(|s| !s.is_empty()).unwrap_or_else(|| "local/qwen4".into()),
            chain_cmd: if test_mode { get("QD_CHAIN_CMD").filter(|s| !s.is_empty()).map(PathBuf::from) } else { None },
            test_mode,
            pi_cli: llm.join(r"pi\node_modules\@earendil-works\pi-coding-agent\dist\bundle\cli.js"),
            node: if node_own.is_file() { node_own } else { PathBuf::from("node") },
            logs_dir: root.join("logs"),
            max_live: 3,
            root,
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
    cmd.creation_flags(CREATE_NO_WINDOW)
}
/// ... for work that nobody waits for: whatever else runs on this PC goes first
pub fn hidden_low(cmd: &mut Command) -> &mut Command {
    cmd.creation_flags(CREATE_NO_WINDOW | windows_sys::Win32::System::Threading::IDLE_PRIORITY_CLASS)
}

/// this program's environment (a test on its own thread puts another PC's in its place)
pub fn vars() -> Vec<(String, String)> {
    #[cfg(test)]
    if let Some(v) = tests::VARS.with(|v| v.borrow().clone()) {
        return v;
    }
    let mut e: Vec<(String, String)> = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
    let now = [(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment"), (HKEY_CURRENT_USER, "Environment")];
    longer_path(&mut e, &now.map(|(root, key)| reg_text(root, key, "Path").unwrap_or_default()));
    e
}
/// What was installed since Vabrik started stands in Windows' own list of places, not in the one this program was started with:
/// a model that had just installed Rust wrote the place of cargo into every command (the owner, 26 Dec 2026). Added at the end,
/// so nothing that was found before is found somewhere else
fn longer_path(e: &mut Vec<(String, String)>, lists: &[String]) {
    let have = e.iter().find(|(k, _)| k.eq_ignore_ascii_case("PATH")).map(|x| x.1.clone()).unwrap_or_default();
    let key = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let mut seen: Vec<String> = std::env::split_paths(&have).map(|p| key(&p)).collect();
    let mut all = have.trim_end_matches(';').to_string();
    for d in lists.iter().flat_map(|l| std::env::split_paths(l).collect::<Vec<_>>()) {
        if d.is_absolute() && !off_pc(&d) && !seen.contains(&key(&d)) && d.is_dir() {
            seen.push(key(&d));
            all = format!("{}{}{}", all, if all.is_empty() { "" } else { ";" }, d.display());
        }
    }
    match e.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("PATH")) {
        Some(x) => x.1 = all,
        None if !all.is_empty() => e.push(("PATH".into(), all)),
        None => {}
    }
}
/// a text of the registry, with the variables in it filled in (read only)
pub(crate) fn reg_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (key, name) = (w(key), w(name));
    let mut buf = vec![0u16; 32768];
    let mut n = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut _, &mut n) };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).min(buf.len())]).trim_end_matches('\0').to_string())
}

pub fn env_dropped(name: &str) -> bool {
    let u = name.to_ascii_uppercase();
    const ANY: [&str; 6] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIAL"];
    const START: [&str; 11] = ["ANTHROPIC", "CLAUDE", "OPENAI", "CODEX", "GEMINI", "GOOGLE_", "AWS_", "AZURE_", "GH_", "GITHUB_", "HF_"];
    if ANY.iter().any(|w| u.contains(w)) || START.iter().any(|w| u.starts_with(w)) {
        return true;
    }
    u.starts_with("NPM_CONFIG_") && u["NPM_CONFIG_".len()..].contains("AUTH")
}

/// Copy of the environment minus credential-ish names, plus QD_STATE_DIR and PI_OFFLINE=1, and Git where the PC has none.
pub fn clean_env(cfg: &Config) -> Vec<(String, String)> {
    let mut e = vars();
    e.retain(|(k, _)| !env_dropped(k) && k != "QD_STATE_DIR" && k != "PI_OFFLINE");
    crate::gitbash::add(cfg, &mut e);
    e.push(("QD_STATE_DIR".into(), cfg.state_dir.to_string_lossy().into_owned()));
    e.push(("PI_OFFLINE".into(), "1".into()));
    e
}

pub fn apply_clean_env(cmd: &mut Command, cfg: &Config) {
    cmd.env_clear();
    cmd.envs(clean_env(cfg));
}

/// the memory in use on the graphics card by all programs together, in bytes (the card that uses most). None: Windows does not say.
/// (Vulkan's own number does not count what other programs hold)
pub fn card_memory_used() -> Option<u64> {
    on_card("Adapter", |_| true)?.into_iter().max()
}
/// what this program itself holds there
pub fn card_memory_own() -> Option<u64> {
    let me = format!("pid_{}_", std::process::id());
    on_card("Process", |n| n.starts_with(&me)).map(|l| l.into_iter().sum())
}
/// Windows' counters of the cards' own memory, of each `what` ("Adapter", "Process") whose name is wanted
fn on_card(what: &str, wanted: impl Fn(&str) -> bool) -> Option<Vec<u64>> {
    use windows_sys::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_MORE_DATA,
    };
    let path: Vec<u16> = format!("\\GPU {} Memory(*)\\Dedicated Usage\0", what).encode_utf16().collect();
    let mut all = None;
    unsafe {
        let mut q = std::mem::zeroed();
        if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
            return None;
        }
        let mut c = std::mem::zeroed();
        let (mut size, mut n) = (0u32, 0u32);
        if PdhAddEnglishCounterW(q, path.as_ptr(), 0, &mut c) == 0 && PdhCollectQueryData(q) == 0 && PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut size, &mut n, std::ptr::null_mut()) == PDH_MORE_DATA {
            let mut buf = vec![0u64; size as usize / 8 + 1];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(c, PDH_FMT_LARGE, &mut size, &mut n, items) == 0 {
                let name = |i: &PDH_FMT_COUNTERVALUE_ITEM_W| String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, (0..).take_while(|n| *i.szName.add(*n) != 0).count()));
                all = Some(std::slice::from_raw_parts(items, n as usize).iter().filter(|i| wanted(&name(i))).map(|i| i.FmtValue.Anonymous.largeValue.max(0) as u64).collect());
            }
        }
        PdhCloseQuery(q);
    }
    all
}

/// taskkill /PID <pid> /T /F (only ever called for processes this app started)
pub fn kill_tree(pid: u32) {
    // 0 = no local process (a role on another PC, nodes.rs)
    if pid == 0 {
        return;
    }
    let _ = hidden(Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// every program that runs now: its number and the name of its file (no window, no other program is started for it)
pub fn programs() -> Vec<(u32, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut v = vec![];
    // SAFETY: the record is plain numbers with its size filled in, and the handle is closed once
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return v;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(all, &mut e) != 0;
        while more {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            v.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n])));
            more = Process32NextW(all, &mut e) != 0;
        }
        CloseHandle(all);
    }
    v
}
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
        self.buf.extend_from_slice(chunk);
        let mut out = Vec::new();
        let mut start = 0;
        while let Some(i) = self.buf[start..].iter().position(|&b| b == b'\n') {
            let mut line = &self.buf[start..start + i];
            if line.last() == Some(&b'\r') {
                line = &line[..line.len() - 1];
            }
            if !line.is_empty() {
                out.push(String::from_utf8_lossy(line).into_owned());
            }
            start += i + 1;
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

pub fn comps_lower(p: &Path) -> Vec<String> {
    normalize(p)
        .components()
        .filter(|c| !matches!(c, Component::RootDir))
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase().trim_end_matches(['\\', '/']).to_string())
        .collect()
}

/// child strictly inside parent (case-insensitive, as on Windows)
pub fn inside(child: &Path, parent: &Path) -> bool {
    let c = comps_lower(child);
    let p = comps_lower(parent);
    c.len() > p.len() && c[..p.len()] == p[..]
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    comps_lower(a) == comps_lower(b)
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

fn ms_to_systemtime(ms: u64) -> windows_sys::Win32::Foundation::SYSTEMTIME {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::FileTimeToSystemTime;
    let ticks = (ms + 11_644_473_600_000) * 10_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    unsafe { FileTimeToSystemTime(&ft, &mut st) };
    st
}

pub fn local_time(ms: u64) -> LocalTime {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;
    let utc = ms_to_systemtime(ms);
    let mut lt: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut lt) };
    let s = if ok != 0 { lt } else { utc };
    LocalTime { year: s.wYear, month: s.wMonth, day: s.wDay, hour: s.wHour, minute: s.wMinute, second: s.wSecond }
}

pub fn local_day(ms: u64) -> (u16, u16, u16) {
    let t = local_time(ms);
    (t.year, t.month, t.day)
}

/// new Date().toISOString() with ':' and '.' replaced by '-'
pub fn iso_for_file(ms: u64) -> String {
    let s = ms_to_systemtime(ms);
    format!(
        "{:04}-{:02}-{:02}T{:02}-{:02}-{:02}-{:03}Z",
        s.wYear, s.wMonth, s.wDay, s.wHour, s.wMinute, s.wSecond, s.wMilliseconds
    )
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

    thread_local!(pub static VARS: std::cell::RefCell<Option<Vec<(String, String)>>> = const { std::cell::RefCell::new(None) });
    /// what was installed after this program started is found too, behind everything that was there before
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
        let all = reg_text(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "Path").unwrap_or_default();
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
    #[test]
    fn env_filter() {
        for k in ["OPENAI_API_KEY", "GH_TOKEN", "my_secret", "AWS_REGION", "NPM_CONFIG__AUTH", "QD_TOKEN", "HF_HOME", "ClaudeX"] {
            assert!(env_dropped(k), "{k}");
        }
        for k in ["PATH", "USERPROFILE", "NPM_CONFIG_PREFIX", "QD_STATE"] {
            assert!(!env_dropped(k), "{k}");
        }
    }
    #[test]
    fn paths() {
        assert!(inside(Path::new(r"D:\a\b\c"), Path::new(r"d:\A\b")));
        assert!(!inside(Path::new(r"D:\a\b"), Path::new(r"D:\a\b")));
        assert!(!inside(Path::new(r"D:\a\bc"), Path::new(r"D:\a\b")));
        assert_eq!(resolve(Path::new(r"D:\a\b"), r"..\c"), PathBuf::from(r"D:\a\c"));
        assert_eq!(abs_in(Path::new(r"D:\Vabrik"), r"models\x.gguf"), r"D:\Vabrik\models\x.gguf");
        assert_eq!(abs_in(Path::new(r"D:\Vabrik"), r"modelsx\x.gguf"), r"modelsx\x.gguf");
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
