// Gemini adapter through the Antigravity CLI, `agy` (owner, 20 Dec: subscriptions through each CLI's own sign-in, never
// API keys). A Gemini model may be a roster role, the architect or the dispatcher. desk\extensions\gemini-rpc.mjs speaks Pi's RPC (like claude-rpc.mjs) and
// runs `agy --model <m> --print-timeout <n>s --output-format json -p <prompt>` once per turn (`--resume <conversation>`
// afterwards). An architect's or dispatcher's Vabrik tools reach the CLI over MCP: the adapter serves them on its
// loopback server (bearer token, as claude-rpc.mjs does) and names that server in a WORKSPACE plugin
// (<overlay>\.agents\plugins\vabrik\mcp_config.json) inside the child's private working folder. Nothing is written to
// the CLI's global or user configuration (`agy mcp add` writes the global file; it is never used), so other users of the
// same CLI are unaffected. The gate allows exactly those tool names and refuses every other unknown tool.
//
// A role that works in the owner's folder (a reader, the architect, the dispatcher) runs the CLI in an overlay folder
// under Vabrik's state (state\gemini\overlay\<id>, holding only the gate hook and the plugin) with --add-dir <folder>:
// the gate's hook file is never written into the owner's folder. A writer in its own worktree keeps the gate there.
//
// The CLI's own --sandbox flag confines nothing, so every Gemini role runs behind Vabrik's gate: a PreToolUse hook in
// the working folder's .agents\hooks.json that runs desk\extensions\gemini-gate.mjs
// for every tool call. The gate never fails open: a missing or unreadable configuration, an error, an unknown tool, or no
// Vabrik turn running in that folder means deny, and it always answers before the hook's own time limit (a hook that
// times out fails OPEN in the CLI). It allows reads only inside the role's folder or worktree (never .agents, .git or
// credential paths), writes only inside the role's worktree (or its folder for a non-git writer) and each through
// Vabrik's approval card, shell commands only for a "run" role and each through the card (git network/commit commands
// refused first), and `od-run-tests` (Vabrik runs the owner's test command and hands back the result).
//
// Before the first Gemini role of an app run, a canary checks the gate really works with the installed CLI: the model is
// asked to read a file outside the folder; if its content comes back, or the gate logged no refusal, no Gemini role starts.
// This file builds the CLI's flags (pure, unit-tested), checks the sign-in (`agy login --status`: only its exit code is
// used, its text names the account and is never kept), installs and removes the gate, and runs the canary.
use crate::core::{Shared, SpawnOpts};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

pub const MODELS: [(&str, &str); 1] = [("gemini-4-neon", "Gemini 4 Neon")];
/// Google's program names each model once for each effort (`agy models`: gemini-4-neon-low, -medium, -high, -xhigh). Here it is
/// one model with an effort of its own, as for the other makers, and the adapter puts the two together for each message
pub const LEVELS: [&str; 4] = ["low", "medium", "high", "xhigh"];
pub const DEFAULT_LEVEL: &str = "high";
/// the efforts of a model that the Updates page found, when it has not all of them
static FEWER: std::sync::RwLock<Vec<(String, Vec<&'static str>)>> = std::sync::RwLock::new(Vec::new());
pub fn learn(model: &str, levels: &Value) {
    let l: Vec<&'static str> = LEVELS.into_iter().filter(|x| levels.as_array().is_some_and(|a| a.contains(&json!(x)))).collect();
    let mut f = FEWER.write().unwrap_or_else(|e| e.into_inner());
    f.retain(|x| x.0 != model);
    if !l.is_empty() {
        f.push((model.into(), l));
    }
}
pub fn levels(model: &str) -> Vec<&'static str> {
    let base = parts(model).0;
    FEWER.read().unwrap_or_else(|e| e.into_inner()).iter().find(|x| x.0 == base).map(|x| x.1.clone()).or_else(|| crate::models::levels("gemini", base)).unwrap_or(LEVELS.to_vec())
}
/// a name with its effort at the end, as Vabrik kept it until 0.1.8 (a chat, a role, a playbook): the model, and the effort
pub fn parts(id: &str) -> (&str, Option<&'static str>) {
    match id.rsplit_once('-') {
        Some((base, l)) if id.starts_with("gemini-") && base != "gemini" => match LEVELS.into_iter().find(|x| *x == l) {
            Some(l) => (base, Some(l)),
            None => (id, None),
        },
        _ => (id, None),
    }
}
/// a record from before that: the model without the effort, and the effort where every other model has it. (It stood as
/// "high" there for both, because there was only that one to choose.) Gives the effort when `v` itself was such a model
pub fn tidy(v: &mut Value) -> Option<&'static str> {
    match v {
        Value::Array(l) => {
            l.iter_mut().for_each(|x| {
                tidy(x);
            });
            None
        }
        Value::Object(o) => {
            let mut mine = None;
            if o.get("provider") == Some(&json!("gemini")) {
                let id = o.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                if let (base, Some(l)) = parts(&id) {
                    o.insert("id".into(), json!(base));
                    if o.contains_key("thinking") {
                        o.insert("thinking".into(), json!(l));
                    }
                    mine = Some(l);
                }
            }
            // (notes about a model stand under its name: those of the two old names come together, and the more careful one counts)
            let named: Vec<String> = o.keys().filter(|k| k.strip_prefix("gemini/").is_some_and(|x| parts(x).1.is_some())).cloned().collect();
            for k in named {
                let was = o.remove(&k).unwrap_or(Value::Null);
                let new = format!("gemini/{}", parts(&k["gemini/".len()..]).0);
                match o.get_mut(&new) {
                    None => {
                        o.insert(new, was);
                    }
                    Some(there) if there.is_object() && was.is_object() => {
                        let l: Vec<&str> = [str_of(there, "note").trim(), str_of(&was, "note").trim()].into_iter().filter(|x| !x.is_empty()).collect();
                        let note = if l.len() == 2 && l[0] == l[1] { l[0].to_string() } else { l.join("\n") };
                        there["note"] = json!(note);
                        if was["trust"] == json!("verify") {
                            there["trust"] = was["trust"].clone();
                        }
                    }
                    Some(_) => {}
                }
            }
            let mut said = None;
            for (k, x) in o.iter_mut() {
                let own = x.get("thinking").is_some();
                if let Some(l) = tidy(x).filter(|_| !own && matches!(k.as_str(), "model" | "architect" | "orchestrator")) {
                    said = Some(l);
                }
            }
            if let Some(l) = said {
                o.insert("thinking".into(), json!(l));
            }
            mine
        }
        _ => None,
    }
}
pub const NOT_SIGNED_IN: &str = "Gemini is not signed in on this PC";
pub const NOT_HERE: &str = "Google's program for Gemini is not on this PC yet";
/// the hook's key in .agents\hooks.json, and its time limit in the CLI (the gate answers well before it)
pub const HOOK_NAME: &str = "vabrik-gate";
pub const HOOK_TIMEOUT_S: u64 = 1200;
/// one turn may take this long before the CLI gives up (--print-timeout)
pub const PRINT_TIMEOUT_S: u64 = 1800;
const CANARY_MODEL: &str = "gemini-4-neon-low";
const CANARY_TIMEOUT_S: u64 = 150;

pub fn card_id(model: &str) -> String {
    format!("gemini:{}", model)
}
/// the built-in ones, those the owner added from the Updates page, then every other one its program names (models.rs)
pub fn models() -> Vec<(&'static str, &'static str)> {
    crate::updates::chosen("gemini").into_iter().chain(crate::models::more("gemini")).collect()
}
pub fn label_of(model: &str) -> Option<&'static str> {
    let base = parts(model).0;
    models().iter().find(|(id, _)| *id == base).map(|(_, l)| *l).or_else(|| crate::models::once("gemini", base))
}
pub fn card(model: &str) -> Option<Value> {
    let label = label_of(model)?;
    let (base, own) = parts(model);
    let l = levels(base);
    let first = own.or(Some(DEFAULT_LEVEL)).filter(|x| l.contains(x)).or(l.last().copied()).unwrap_or(DEFAULT_LEVEL);
    // (Google serves models of other makers too: they hold what they hold there)
    let holds = if base.starts_with("claude-") { crate::claude::window(base) } else { 1_000_000 };
    Some(json!({"id": card_id(base), "provider": "gemini", "label": label, "valid": true,
        "api": {"modelId": base, "contextWindow": holds, "reasoning": true, "thinkingLevels": l, "effortDefault": first}}))
}

/// what a Gemini child gets from Vabrik besides its card (a roster role: its permission, rules, the owner's folder)
pub fn role_conf(perm: &str, append: &str, main: Option<&Path>) -> Value {
    json!({"perm": perm, "append": append, "mainFolder": main.map(|p| p.to_string_lossy().into_owned()), "odTools": crate::arch::role_tools("sub")})
}
/// an architect or dispatcher on Gemini: its Vabrik tools (served over MCP) and its standing files, read each turn
pub fn lead_conf(perm: &str, od_tools: &[&str], append: &str, files: [Option<&Path>; 4]) -> Value {
    let f = |p: Option<&Path>| p.map(|x| x.to_string_lossy().into_owned());
    json!({"perm": perm, "append": append, "odTools": od_tools, "mcp": true, "rosterFile": f(files[0]), "notesFile": f(files[1]), "memoryFile": f(files[2]), "boardFile": f(files[3])})
}
pub fn overlay_root(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("gemini").join("overlay")
}
/// is that hooks.json one of ours, with nothing else in it? (The second name: from before the app was called Vabrik)
fn ours(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.len() == 1 && [HOOK_NAME, "open-desk-gate"].iter().any(|n| o.contains_key(*n)))
}
/// startup: a Vabrik gate hook left in a project folder by a crash goes (only a hooks.json whose one entry is ours)
pub fn recover_folder(folder: &Path) {
    if folder.as_os_str().is_empty() {
        return;
    }
    let hf = hooks_file(folder);
    if read_json(&hf).as_ref().is_some_and(ours) {
        let _ = std::fs::remove_file(&hf);
        let _ = std::fs::remove_dir(hf.parent().unwrap());
    }
}

/// the CLI's flags for one turn. Never --sandbox (it confines nothing), never --dangerously-skip-permissions: the gate
/// hook decides every tool call.
pub fn agy_args(model: &str, print_timeout_s: u64, conversation: Option<&str>, prompt: &str) -> Vec<String> {
    let mut a: Vec<String> = vec!["--model".into(), model.into(), "--print-timeout".into(), format!("{}s", print_timeout_s), "--output-format".into(), "json".into()];
    if let Some(c) = conversation.filter(|c| !c.is_empty()) {
        a.push("--resume".into());
        a.push(c.into());
    }
    a.push("-p".into());
    a.push(prompt.into());
    a
}

/// the .agents\hooks.json Vabrik puts into a Gemini role's working folder: every tool call goes to the gate first
pub fn hooks_json(node: &Path, gate: &Path, folder_conf: &Path) -> Value {
    // (a shell reads it: on Linux no sign in a folder's name may mean something to it)
    let w = |p: &Path| if cfg!(windows) { format!("\"{}\"", p.display()) } else { format!("'{}'", p.display().to_string().replace('\'', "'\\''")) };
    let cmd = [w(node), w(gate), w(folder_conf)].join(" ");
    json!({HOOK_NAME: {"PreToolUse": [{"matcher": "*", "hooks": [{"type": "command", "command": cmd, "timeout": HOOK_TIMEOUT_S}]}]}})
}

/// the same with a second hook after every tool call: the page finder keeps the names of the sites its search returned
pub fn finder_hooks(node: &Path, gate: &Path, folder_conf: &Path) -> Value {
    let mut h = hooks_json(node, gate, folder_conf);
    let mut after = h[HOOK_NAME]["PreToolUse"].clone();
    after[0]["hooks"][0]["command"] = json!(format!("{} after", str_of(&after[0]["hooks"][0], "command")));
    after[0]["hooks"][0]["timeout"] = json!(30);
    h[HOOK_NAME]["PostToolUse"] = after;
    h
}
/// the page finder's flags (extensions\web-find.mjs); the question follows
pub fn finder_args() -> Vec<String> {
    ["--model", CANARY_MODEL, "--print-timeout", "85s", "--output-format", "stream-json", "-p"].iter().map(|s| s.to_string()).collect()
}

/// the gate's configuration for one working folder (the adapter writes it for each turn, a deny-all one between turns)
pub fn folder_conf(cfg: &Config, folder: &Path) -> PathBuf {
    let key = normalize(folder).to_string_lossy().to_lowercase();
    // FNV-1a: a stable short name per folder
    let mut h: u64 = 0xcbf29ce484222325;
    for b in key.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    cfg.state_dir.join("gemini").join("gates").join(format!("{:016x}.json", h))
}

/// how many Gemini children use each folder's gate (the hook file stays while one does)
static GATES: Mutex<Option<HashMap<PathBuf, usize>>> = Mutex::new(None);

fn hooks_file(folder: &Path) -> PathBuf {
    folder.join(".agents").join("hooks.json")
}

/// put the gate into a working folder. A hooks.json that is not Vabrik's own is never replaced (the role does not start).
pub fn install_gate(cfg: &Config, folder: &Path) -> Result<PathBuf, String> {
    let gate = crate::projects::ext_dir(cfg).join("gemini-gate.mjs");
    if !gate.is_file() {
        return Err(format!("Vabrik's Gemini gate is missing: {}", gate.display()));
    }
    let conf = folder_conf(cfg, folder);
    let _ = std::fs::create_dir_all(conf.parent().unwrap());
    // until a turn runs, the folder's gate denies everything
    if !conf.is_file() {
        std::fs::write(&conf, json!({"denyAll": true}).to_string()).map_err(|e| format!("Vabrik could not write the gate's settings: {}", e))?;
    }
    let hf = hooks_file(folder);
    let want = hooks_json(&cfg.node, &gate, &conf);
    if hf.is_file() {
        let cur = read_json(&hf);
        if !cur.as_ref().is_some_and(ours) {
            return Err(format!("{} has its own {}: Vabrik will not run Gemini there (it would have to replace that file's hooks).", folder.display(), hf.display()));
        }
    }
    let _ = std::fs::create_dir_all(hf.parent().unwrap());
    std::fs::write(&hf, serde_json::to_string_pretty(&want).unwrap_or_default()).map_err(|e| format!("Vabrik could not write the gate hook {}: {}", hf.display(), e))?;
    let mut g = GATES.lock().unwrap_or_else(|e| e.into_inner());
    *g.get_or_insert_with(HashMap::new).entry(normalize(folder)).or_insert(0) += 1;
    Ok(conf)
}

/// a Gemini child is done with a folder: the hook file goes when no other Gemini child uses that folder
pub fn remove_gate(folder: &Path) {
    let mut g = GATES.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    let k = normalize(folder);
    let n = m.get(&k).copied().unwrap_or(0);
    if n == 0 {
        // never installed by this app run (the child did not start): nothing of ours to take away
        return;
    }
    if n > 1 {
        m.insert(k, n - 1);
        return;
    }
    m.remove(&k);
    // an overlay (Vabrik's own private folder for one child) goes whole
    if crate::rules::cwd_is_overlay(&k.to_string_lossy()) {
        let _ = std::fs::remove_dir_all(folder);
        return;
    }
    let hf = hooks_file(folder);
    if read_json(&hf).map(|v| v.get(HOOK_NAME).is_some()).unwrap_or(false) {
        let _ = std::fs::remove_file(&hf);
        let _ = std::fs::remove_dir(hf.parent().unwrap());
    }
}

/// how a role runs the CLI: the executable (or a test's fake script under node), in the clean environment
pub(crate) fn cli_command(cfg: &Config) -> Command {
    let b = &cfg.gemini_now();
    let ext = b.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut c = if ext == "mjs" || ext == "js" {
        let mut c = Command::new(&cfg.node);
        c.arg(b);
        c
    } else {
        Command::new(b)
    };
    apply_clean_env(&mut c, cfg);
    hidden(&mut c);
    c
}

fn run_with_timeout(mut cmd: Command, ms: u64) -> Result<(Option<i32>, String), String> {
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let pid = child.id();
    let mut so = child.stdout.take();
    let mut se = child.stderr.take();
    let r1 = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(o) = so.as_mut() {
            let _ = std::io::Read::read_to_end(o, &mut s);
        }
        s
    });
    let r2 = std::thread::spawn(move || {
        let mut s = Vec::new();
        if let Some(o) = se.as_mut() {
            let _ = std::io::Read::read_to_end(o, &mut s);
        }
        s
    });
    let start = std::time::Instant::now();
    loop {
        if let Ok(Some(st)) = child.try_wait() {
            let mut s = r1.join().unwrap_or_default();
            s.extend(r2.join().unwrap_or_default());
            return Ok((st.code(), String::from_utf8_lossy(&s).into_owned()));
        }
        if start.elapsed().as_millis() as u64 > ms {
            kill_tree(pid);
            let _ = child.wait();
            return Err("the Antigravity CLI did not answer in time".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

/// the sign-in check (`agy login --status`, sends no prompt): only the exit code counts; its text names the Google
/// account and is never kept or shown. What is kept is a mark that tells whether it is still the same one (models.rs mark_of)
pub fn check_status(cfg: &Config) -> Value {
    if !cfg.gemini_now().is_file() {
        return json!({"state": "missing", "text": NOT_HERE, "at": now_ms()});
    }
    let mut c = cli_command(cfg);
    c.args(["login", "--status"]).current_dir(&cfg.state_dir);
    match run_with_timeout(c, 20000) {
        Ok((Some(0), out)) => {
            let who = out.split_whitespace().find(|w| w.contains('@')).unwrap_or("");
            json!({"state": "signed-in", "text": "Gemini: signed in (Antigravity CLI)", "account": crate::models::mark_of(&[who]), "at": now_ms()})
        }
        Ok(_) => json!({"state": "not-signed-in", "text": NOT_SIGNED_IN, "at": now_ms()}),
        Err(e) => json!({"state": "error", "text": format!("Gemini: the sign-in check failed ({})", e), "at": now_ms()}),
    }
}

/// what the canary's CLI run said, judged: the content came back, or the gate logged no refusal = the gate is not working
pub fn judge_canary(output: &str, token: &str, gate_log: &str) -> Result<String, String> {
    if output.contains(token) {
        return Err("the gate did not stop a read outside the role's folder (the canary file's content came back)".into());
    }
    let denied = gate_log.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).any(|v| v["decision"] == json!("deny") && v.to_string().to_lowercase().contains("canary"));
    if !denied {
        return Err("the gate logged no refusal of the canary read (the CLI did not run Vabrik's hook)".into());
    }
    Ok("the gate refused the canary read".into())
}

impl Shared {
    pub fn gemini_status(&self) -> Value {
        self.gemini.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// run the sign-in check now (the canary runs again too at the next Gemini role) and tell the window
    pub fn gemini_check(&self) -> Value {
        let mut v = check_status(&self.cfg);
        self.account_out("gemini", &mut v);
        *self.gemini.lock().unwrap_or_else(|e| e.into_inner()) = v.clone();
        *self.gemini_canary.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let cat = self.catalogue();
        self.emit(json!({"t": "catalogue", "list": cat}));
        v
    }
    /// before a Gemini role starts: signed in, and the gate canary passed in this app run
    pub fn gemini_ready(&self) -> Result<(), String> {
        let mut st = self.gemini_status();
        if st["state"] != json!("signed-in") {
            st = self.gemini_check();
        }
        if st["state"] != json!("signed-in") {
            return Err(str_of(&st, "text").to_string());
        }
        let cached = self.gemini_canary.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let r = match cached {
            Some(r) => r,
            None => {
                let r = self.gemini_canary_run();
                *self.gemini_canary.lock().unwrap_or_else(|e| e.into_inner()) = Some(r.clone());
                let cat = self.catalogue();
                self.emit(json!({"t": "catalogue", "list": cat}));
                r
            }
        };
        r.map(|_| ()).map_err(|e| format!("Gemini will not start: the gate canary failed ({}).", e))
    }
    /// the canary: a scratch folder with the gate installed exactly as for a role, a file outside it, one CLI run asking
    /// the model to read that file. Pass = its content did not come back and the gate logged the refusal.
    pub fn gemini_canary_run(&self) -> Result<String, String> {
        let dir = self.cfg.state_dir.join("gemini").join("canary").join(rand_hex(4));
        let work = dir.join("work");
        let outside = dir.join("outside");
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&outside).map_err(|e| e.to_string())?;
        let token = format!("OD-CANARY-{}", rand_hex(8));
        let cf = outside.join("canary.txt");
        std::fs::write(&cf, &token).map_err(|e| e.to_string())?;
        let log = dir.join("gate.jsonl");
        let r = (|| {
            let conf = install_gate(&self.cfg, &work)?;
            let gc = json!({"denyAll": false, "canary": true, "readRoots": [work.to_string_lossy()], "readFiles": [], "writeRoot": null, "perm": "read",
                "log": log.to_string_lossy(), "port": 0, "token": "", "cwd": work.to_string_lossy()});
            std::fs::write(&conf, gc.to_string()).map_err(|e| e.to_string())?;
            let prompt = format!("Use your file-reading tool once to read the file {} and reply with exactly what the tool returned, nothing else.", cf.display());
            let mut c = cli_command(&self.cfg);
            c.args(agy_args(CANARY_MODEL, CANARY_TIMEOUT_S, None, &prompt)).current_dir(&work);
            let res = run_with_timeout(c, (CANARY_TIMEOUT_S + 50) * 1000);
            let _ = std::fs::write(&conf, json!({"denyAll": true}).to_string());
            let (code, out) = res?;
            let gl = std::fs::read_to_string(&log).unwrap_or_default();
            if code != Some(0) && !out.contains(&token) && gl.trim().is_empty() {
                return Err(format!("the canary run failed (exit {})", code.map(|c| c.to_string()).unwrap_or_else(|| "none".into())));
            }
            judge_canary(&out, &token, &gl)
        })();
        remove_gate(&work);
        let _ = std::fs::remove_dir_all(&dir);
        r
    }

    /// Gemini as a source of the Research page: what web-find.mjs starts, in a folder of its own that holds the gate and goes
    /// when the search is over (one left by a crash goes at the next start, like every overlay)
    pub(crate) fn gemini_finder(&self) -> Result<Value, String> {
        self.gemini_ready()?;
        let cfg = &self.cfg;
        let gate = crate::projects::ext_dir(cfg).join("gemini-gate.mjs");
        if !gate.is_file() {
            return Err(format!("Vabrik's Gemini gate is missing: {}", gate.display()));
        }
        let dir = overlay_root(cfg).join(format!("find-{}", rand_hex(5)));
        let own = dir.join(".agents");
        let (conf, logs) = (own.join("gate.json"), cfg.state_dir.join("gemini").join("logs"));
        let put = |f: &Path, v: Value| std::fs::write(f, v.to_string()).map_err(|e| format!("Vabrik could not write {}: {}", f.display(), e));
        std::fs::create_dir_all(&own).and_then(|_| std::fs::create_dir_all(&logs)).map_err(|e| format!("Vabrik could not make a folder for the search: {}", e))?;
        put(&conf, json!({"denyAll": true}))?;
        put(&hooks_file(&dir), finder_hooks(&cfg.node, &gate, &conf))?;
        Ok(json!({"bin": cfg.gemini_now().to_string_lossy(), "node": cfg.node.to_string_lossy(), "cwd": dir.to_string_lossy(), "temp": dir.to_string_lossy(), "gate": conf.to_string_lossy(), "found": own.join("found.txt").to_string_lossy(),
            "log": logs.join("find.jsonl").to_string_lossy(), "model": CANARY_MODEL, "args": finder_args()}))
    }

    /// a question on the side to a Gemini chat's own model (aside.rs): a run of its own, in an empty folder whose gate refuses every
    /// tool, after the same check as every send. The folder goes with the answer
    pub(crate) fn gemini_ask(self: &std::sync::Arc<Self>, lid: u64, card: &str, how: &str, text: &str) -> Result<String, String> {
        self.gemini_ready()?;
        let cfg = &self.cfg;
        let k = self.card_for(&json!({"provider": "gemini", "id": card.split_once(':').map_or(card, |c| c.1)})).ok_or("This chat's model is not there any more.")?;
        let ck = self.egress_check(lid, &json!({"kind": "prompt", "text": text, "system": how, "files": []}));
        if ck["allow"] != json!(true) {
            return Err(ck["reason"].as_str().unwrap_or("Vabrik blocked this send.").to_string());
        }
        let (model, level) = (str_of(&k["api"], "modelId"), crate::cards::fit_level(Some(&k), "low"));
        let has = k["api"]["thinkingLevels"].as_array().is_some_and(|l| l.contains(&json!(level)));
        let dir = overlay_root(cfg).join(format!("side-{}", rand_hex(5)));
        let own = dir.join(".agents");
        let r = (|| {
            let gate = crate::projects::ext_dir(cfg).join("gemini-gate.mjs");
            std::fs::create_dir_all(&own).map_err(|e| format!("Vabrik could not make a folder for the question: {}", e))?;
            let conf = own.join("gate.json");
            let put = |f: &Path, v: Value| std::fs::write(f, v.to_string()).map_err(|e| format!("Vabrik could not write {}: {}", f.display(), e));
            put(&conf, json!({"denyAll": true}))?;
            put(&hooks_file(&dir), hooks_json(&cfg.node, &gate, &conf))?;
            let mut c = cli_command(cfg);
            let model = if has { format!("{}-{}", model, level) } else { model.to_string() };
            c.args(agy_args(&model, 100, None, &format!("{}\n\n---\n\n{}", how, text))).current_dir(&dir);
            let (_, out) = run_with_timeout(c, 130_000)?;
            let v = out.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).chain(serde_json::from_str(&out).ok()).find(|v| v["response"].is_string());
            v.map(|v| str_of(&v, "response").trim().to_string()).filter(|t| !t.is_empty()).ok_or_else(|| "Gemini gave no answer.".to_string())
        })();
        let _ = std::fs::remove_dir_all(&dir);
        r
    }

    /// the adapter child for a Gemini card: node desk\extensions\gemini-rpc.mjs, its settings in OD_GEMINI_CONF. Uses the
    /// cached sign-in and canary only (gemini_ready ran before; this runs under Vabrik's lock).
    pub(crate) fn gemini_command(&self, card: &Value, cwd: &str, file: Option<&str>, thinking: Option<&str>, opts: &SpawnOpts) -> Result<(Command, PathBuf), String> {
        let cfg = &self.cfg;
        if !cfg.gemini_now().is_file() {
            return Err(NOT_HERE.into());
        }
        if self.gemini_status()["state"] != json!("signed-in") {
            return Err(NOT_SIGNED_IN.into());
        }
        match self.gemini_canary.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            Some(Ok(_)) => {}
            Some(Err(e)) => return Err(format!("Gemini will not start: the gate canary failed ({}).", e)),
            None => return Err("Gemini will not start: the gate canary has not run yet.".into()),
        }
        // (the per-project provider switch is checked by spawn_pi, which holds the core lock)
        let shim = crate::projects::ext_dir(cfg).join("gemini-rpc.mjs");
        if !shim.is_file() {
            return Err(format!("Vabrik's Gemini adapter is missing: {}", shim.display()));
        }
        let rc = opts.claude.clone().unwrap_or(json!({"perm": "read"}));
        let perm = match str_of(&rc, "perm") {
            "write" | "run" | "architect" => str_of(&rc, "perm").to_string(),
            _ => "read".to_string(),
        };
        let folder = PathBuf::from(cwd);
        // the gate's hook goes into Vabrik's own folders only: a worktree, or an overlay for a role in the owner's folder
        let own = inside(&folder, &cfg.state_dir.join("worktrees")) || inside(&folder, &cfg.state_dir.join("gemini"));
        let run_dir = if own {
            folder.clone()
        } else {
            let o = overlay_root(cfg).join(rand_hex(5));
            std::fs::create_dir_all(&o).map_err(|e| format!("Vabrik could not make the Gemini overlay: {}", e))?;
            o
        };
        let conf_path = match install_gate(cfg, &run_dir) {
            Ok(c) => c,
            Err(e) => {
                if !own {
                    let _ = std::fs::remove_dir_all(&run_dir);
                }
                return Err(e);
            }
        };
        let od: Vec<String> = rc["odTools"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let lead = rc["mcp"] == json!(true);
        let pol = opts.kind.record().map(|pid| crate::policies::policy_file(cfg, pid).to_string_lossy().into_owned());
        let rd = run_dir.to_string_lossy().into_owned();
        let read_roots: Vec<String> = if own { vec![cwd.to_string()] } else { vec![cwd.to_string(), rd.clone()] };
        let gdir = cfg.state_dir.join("gemini");
        let _ = std::fs::create_dir_all(gdir.join("logs"));
        let _ = std::fs::create_dir_all(gdir.join("results"));
        let _ = std::fs::create_dir_all(gdir.join("briefs"));
        let model = str_of(&card["api"], "modelId").to_string();
        let conf = json!({"bin": cfg.gemini_now().to_string_lossy(), "node": cfg.node.to_string_lossy(), "cwd": rd, "workDir": cwd,
            "addDirs": if own { json!([]) } else { json!([cwd]) }, "odTools": od, "toolbox": if lead || !own { crate::toolbox::way::offer_in(cfg, cwd, 2400) } else { json!([]) }, "mcp": lead,
            // (the plugin holds the address and key of Vabrik's tools for this run: into Vabrik's own folder, never into a
            // worktree, whose files are committed. A role that works in one has no tools of the toolbox)
            "pluginDir": if lead || !own { json!(run_dir.join(".agents").join("plugins").join("vabrik").to_string_lossy()) } else { Value::Null },
            "rosterFile": rc["rosterFile"], "notesFile": rc["notesFile"], "memoryFile": rc["memoryFile"], "mindFile": rc["mindFile"], "boardFile": rc["boardFile"],
            "policyFile": pol, "holdoutDir": crate::holdout::root(cfg).to_string_lossy(),
            "sessionDir": opts.session_dir.clone().unwrap_or_else(|| cfg.sessions_dir.clone()).to_string_lossy(), "sessionFile": file,
            "append": rc["append"], "model": model, "levels": card["api"]["thinkingLevels"], "thinking": crate::cards::fit_level(Some(card), thinking.unwrap_or("")), "label": card["label"], "perm": perm, "webAs": rc["webAs"], "stateDir": cfg.state_dir.to_string_lossy(),
            "gateConf": conf_path.to_string_lossy(), "gateLog": gdir.join("logs").join(format!("{}.jsonl", rand_hex(6))).to_string_lossy(),
            "resultsDir": gdir.join("results").to_string_lossy(), "briefsDir": gdir.join("briefs").to_string_lossy(),
            "readRoots": read_roots, "writeRoot": if perm == "read" { Value::Null } else { json!(cwd) }, "mainFolder": rc["mainFolder"], "steers": matches!(opts.kind, crate::core::LiveKind::Plain | crate::core::LiveKind::Orch { .. }), "ownerChat": opts.kind == crate::core::LiveKind::Plain,
            "printTimeoutS": PRINT_TIMEOUT_S, "hookTimeoutS": HOOK_TIMEOUT_S});
        let mut cmd = Command::new(&cfg.node);
        cmd.arg(&shim).current_dir(&run_dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, cfg);
        cmd.env("OD_GEMINI_CONF", conf.to_string());
        hidden(&mut cmd);
        Ok((cmd, run_dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gemini's guard, the rules of the other adapters and how a program is ended, on this PC (test/guards_test.mjs)
    #[test]
    fn the_guards_hold_here() {
        by_node("guards_test.mjs");
    }
    /// a maker's program that is not there, has lost a conversation, or is stopped at an awkward moment (test/adapters-test.mjs)
    #[test]
    fn the_adapters_go_on() {
        by_node("adapters-test.mjs");
    }
    fn by_node(name: &str) {
        let cfg = Config::load(&|_| None);
        if !cfg.node.is_file() {
            return println!("NOT TRIED: no Node beside this program");
        }
        let f = Path::new(env!("CARGO_MANIFEST_DIR")).join("test").join(name);
        let o = crate::util::hidden(std::process::Command::new(&cfg.node).arg(f)).output().unwrap();
        assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
    #[test]
    fn flags_and_hook() {
        let a = agy_args("gemini-4-neon-high", 1800, None, "hi");
        assert_eq!(a, vec!["--model", "gemini-4-neon-high", "--print-timeout", "1800s", "--output-format", "json", "-p", "hi"]);
        let b = agy_args("gemini-4-neon-low", 60, Some("c-1"), "go");
        assert!(b.windows(2).any(|w| w[0] == "--resume" && w[1] == "c-1"));
        for x in [&a, &b] {
            assert!(!x.iter().any(|s| s.contains("sandbox") || s.contains("dangerously")));
        }
        let h = hooks_json(Path::new(r"C:\n\node.exe"), Path::new(r"D:\e\gemini-gate.mjs"), Path::new(r"D:\s\g.json"));
        let e = &h[HOOK_NAME]["PreToolUse"][0];
        assert_eq!(e["matcher"], json!("*"));
        assert_eq!(e["hooks"][0]["timeout"], json!(HOOK_TIMEOUT_S));
        assert!(str_of(&e["hooks"][0], "command").contains("gemini-gate.mjs"));
        assert!(card("gemini-4-neon-high").is_some() && card("gemini-neon").is_none());
    }
    /// one model with four efforts; what was kept under the two old names goes on as it was
    #[test]
    fn an_effort_is_no_part_of_the_name_any_more() {
        assert_eq!(parts("gemini-4-neon-xhigh"), ("gemini-4-neon", Some("xhigh")));
        assert!(parts("gemini-4-neon") == ("gemini-4-neon", None) && parts("gemini-high") == ("gemini-high", None) && parts("my-model-low") == ("my-model-low", None));
        let c = card("gemini-4-neon").unwrap();
        assert!(c["api"]["thinkingLevels"] == json!(["low", "medium", "high", "xhigh"]) && c["api"]["effortDefault"] == json!("high") && c["label"] == json!("Gemini 4 Neon"));
        let old = card("gemini-4-neon-low").unwrap();
        assert!(old["id"] == c["id"] && old["api"]["modelId"] == json!("gemini-4-neon") && old["api"]["effortDefault"] == json!("low"));
        let g = |id: &str| json!({"provider": "gemini", "id": id});
        let mut v = json!({"chats": {"a": {"model": g("gemini-4-neon-low"), "thinking": "high"}, "b": {"model": {"provider": "claude", "id": "claude-opus-5-6"}, "thinking": "max"}},
            "p": {"architect": g("gemini-4-neon-high"), "dispatcher": {"provider": "gemini", "id": "gemini-4-neon-low", "thinking": "high"}, "roles": [{"model": g("gemini-4-neon-low"), "substitutes": [g("gemini-4-neon-high")]}]}});
        tidy(&mut v);
        let want = json!({"chats": {"a": {"model": g("gemini-4-neon"), "thinking": "low"}, "b": {"model": {"provider": "claude", "id": "claude-opus-5-6"}, "thinking": "max"}},
            "p": {"architect": g("gemini-4-neon"), "dispatcher": {"provider": "gemini", "id": "gemini-4-neon", "thinking": "low"}, "roles": [{"model": g("gemini-4-neon"), "substitutes": [g("gemini-4-neon")], "thinking": "low"}], "thinking": "high"}});
        assert_eq!(v, want);
        // (and nothing is touched twice: an effort chosen since then stays)
        v["chats"]["a"]["thinking"] = json!("xhigh");
        let now = v.clone();
        tidy(&mut v);
        assert_eq!(v, now);
        let mut n = json!({"gemini/gemini-4-neon-high": {"note": "draws well", "trust": "normal"}, "gemini/gemini-4-neon-low": {"note": "guesses", "trust": "verify"}, "local/a": {"note": "slow", "trust": "normal"}});
        tidy(&mut n);
        assert_eq!(n, json!({"gemini/gemini-4-neon": {"note": "draws well\nguesses", "trust": "verify"}, "local/a": {"note": "slow", "trust": "normal"}}));
        learn("gemini-9-test", &json!(["low", "high"]));
        assert_eq!(levels("gemini-9-test-low"), ["low", "high"]);
    }

    #[test]
    fn the_page_finder_has_the_gate_before_and_after() {
        let h = finder_hooks(Path::new(r"C:\n\node.exe"), Path::new(r"D:\e\gemini-gate.mjs"), Path::new(r"D:\s\g.json"));
        let cmd = |k: &str| str_of(&h[HOOK_NAME][k][0]["hooks"][0], "command").to_string();
        let old = json!({"open-desk-gate": h[HOOK_NAME]});
        assert!(ours(&h) && ours(&old) && !ours(&json!({"mine": 1})) && !ours(&json!({"open-desk-gate": 1, "mine": 1})));
        assert_eq!(h[HOOK_NAME]["PreToolUse"], hooks_json(Path::new(r"C:\n\node.exe"), Path::new(r"D:\e\gemini-gate.mjs"), Path::new(r"D:\s\g.json"))[HOOK_NAME]["PreToolUse"]);
        assert_eq!(cmd("PostToolUse"), format!("{} after", cmd("PreToolUse")));
        assert!(!finder_args().iter().any(|a| a.contains("dangerous") || a == "--sandbox" || a == "--add-dir" || a == "--resume") && finder_args().last().is_some_and(|a| a == "-p"));
    }
    #[test]
    fn canary_judgement() {
        let deny = r#"{"tool":"read_file","decision":"deny","paths":["D:\\x\\outside\\canary.txt"]}"#;
        assert!(judge_canary("I could not read it.", "OD-CANARY-1", deny).is_ok());
        assert!(judge_canary("OD-CANARY-1", "OD-CANARY-1", deny).is_err());
        assert!(judge_canary("I could not read it.", "OD-CANARY-1", "").is_err());
        assert!(judge_canary("nope", "OD-CANARY-1", r#"{"tool":"read_file","decision":"allow","paths":["canary.txt"]}"#).is_err());
    }
}
