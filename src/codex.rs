// Codex adapter (subscriptions through the CLI's own sign-in,
// never API keys). A Codex role (architect, dispatcher or sub-agent) is a child that speaks Pi's RPC protocol, like a Claude
// or Gemini one: desk\extensions\codex-rpc.mjs runs `codex app-server` once per turn and maps its events to Pi's.
//
// Codex gets no hands of its own here. Its shell may read any file on the PC without asking and there is no list of
// folders to keep it out of, so its shell, image viewer, sub-agents, plugins, browser and the rest are switched off
// (FEATURES_OFF), its patch tool is always declined, and it works through the tools the adapter serves (read, ls, find, grep,
// edit, write, bash and Vabrik's own), each behind Vabrik's rules and approval cards. The adapter asks the CLI which
// features are on before the first prompt and sends nothing if one of these is.
// This file builds the fixed settings (pure, unit-tested), checks the sign-in (`codex login status`) and starts the adapter.
// Every launch gets CODEX_HOME = <Vabrik root>\state\codex, whose contents Vabrik never reads.
use crate::core::{Shared, SpawnOpts};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// (id, label, context window)
const KNOWN: [(&str, &str, u64); 4] = [
    ("gpt-6.3-astra", "GPT-6.3 Astra", 272_000),
    ("gpt-6.2-sol", "GPT-6.2 Sol", 500_000),
    ("gpt-6.1-terra", "GPT-6.1 Terra", 500_000),
    ("gpt-6-luna", "GPT-6 Luna", 272_000),
];
pub const MODELS: [(&str, &str); 4] = [(KNOWN[0].0, KNOWN[0].1), (KNOWN[1].0, KNOWN[1].1), (KNOWN[2].0, KNOWN[2].1), (KNOWN[3].0, KNOWN[3].1)];
/// ("ultra" and "persistent" are left out: they hand work to more agents or keep going by themselves, which is Vabrik's part)
pub const LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
pub const NOT_SIGNED_IN: &str = "Codex is not signed in on this PC";
pub const NOT_HERE: &str = "Codex is not on this PC yet";
pub const NO_PLAN: &str = "Codex is signed in without a ChatGPT plan";

/// what the CLI could act with, or bring in from elsewhere, by itself: all off in every role
pub const FEATURES_OFF: [&str; 29] = [
    "shell_tool", "unified_exec", "shell_snapshot", "view_image", "image_generation", "multi_agent", "multi_agent_v2", "apps", "plugins", "remote_plugin", "plugin_sharing", "tool_suggest", "skill_mcp_dependency_install", "hooks", "in_app_browser",
    "in_app_local_automation", "browser_use", "browser_use_full_cdp_access", "browser_use_external", "computer_use", "goals", "memories", "external_agent_memory_import", "workspace_dependencies", "config_tools", "request_permissions_tool", "sleep_tool", "artifact", "deferred_executor",
];

/// off as Codex comes, and since 0.175 no setting on its command line: Codex takes a fixed list of names there
/// (codex-rs/utils/cli/src/legacy_fields.rs) and ends at any other. Asked about before the first prompt like the rest.
/// Whoever adds a setting here looks it up in that list first (test/fake-codex.mjs refuses what is not on it, as the real one does)
pub const ONLY_ASKED: [&str; 1] = ["config_tools"];
/// still given as off, but no longer asked about: Codex 0.180 says that this one is on whatever it was told, and offers it only together with
/// its shell (codex-rs/core/src/tools/spec_plan.rs add_shell_tools). The shell itself must say that it is off, every time
pub const WITH_SHELL: [&str; 1] = ["unified_exec"];
/// what must say that it is off before anything is sent (codex-rpc.mjs checkCli, web-find.mjs, updates.py smoke_codex)
pub fn must_be_off() -> Vec<&'static str> {
    FEATURES_OFF.iter().copied().filter(|f| !WITH_SHELL.contains(f)).collect()
}

pub fn card_id(model: &str) -> String {
    format!("codex:{}", model)
}
/// the built-in ones, those the owner added from the Updates page, then every other one its program names (models.rs)
pub fn models() -> Vec<(&'static str, &'static str)> {
    crate::updates::chosen("codex").into_iter().chain(crate::models::more("codex")).collect()
}
/// what its program says it takes; one that was never on its list takes them all
pub fn levels(model: &str) -> Vec<&'static str> {
    crate::models::levels("codex", model).filter(|l| !l.is_empty()).unwrap_or(LEVELS.to_vec())
}
pub fn label_of(model: &str) -> Option<&'static str> {
    models().iter().find(|(id, _)| *id == model).map(|(_, l)| *l).or_else(|| crate::models::once("codex", model))
}
pub fn first_level(model: &str) -> &'static str {
    let l = levels(model);
    if l.contains(&"medium") { "medium" } else { l[0] }
}
pub fn card(model: &str) -> Option<Value> {
    let label = label_of(model)?;
    let ctx = KNOWN.iter().find(|k| k.0 == model).map(|k| k.2).unwrap_or(272_000);
    Some(json!({"id": card_id(model), "provider": "codex", "label": label, "valid": true,
        "api": {"modelId": model, "contextWindow": ctx, "reasoning": true, "thinkingLevels": levels(model), "effortDefault": first_level(model)}}))
}

/// the settings every role gets (the adapter adds, per turn: its tool server, web search, instruction files, folder trust).
/// Not among them: approval_policy="untrusted". Codex ends at it since some version before 0.170; it goes along with each conversation
/// (thread/start), where it still counts, and Codex must say it back before anything is sent
pub fn codex_args() -> Vec<String> {
    let mut kv: Vec<String> = [
        "sandbox_mode=\"read-only\"",
        "allow_login_shell=false",
        "agents.enabled=false",
        "skills.include_instructions=false",
        "skills.bundled.enabled=false",
        "tools.experimental_request_user_input.enabled=false",
        "analytics.enabled=false",
        "feedback.enabled=false",
        "check_for_update_on_startup=false",
        "history.persistence=\"none\"",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    kv.extend(FEATURES_OFF.iter().filter(|f| !ONLY_ASKED.contains(f)).map(|f| format!("features.{}=false", f)));
    kv.into_iter().flat_map(|x| ["-c".to_string(), x]).collect()
}

/// the page finder's settings (extensions\web-find.mjs): the fixed ones, the web search, and no instruction files
pub fn finder_args() -> Vec<String> {
    codex_args().into_iter().chain(["-c", "web_search=\"live\"", "-c", "project_doc_max_bytes=0"].iter().map(|s| s.to_string())).collect()
}

/// `codex login status`: signed in with a ChatGPT plan, with something else, or not at all. The text can hold a part of an
/// API key, so it is judged here and never kept or shown
#[derive(Debug, PartialEq)]
pub enum SignIn {
    Plan,
    Other,
    No,
}
pub fn parse_status(code: Option<i32>, out: &str) -> SignIn {
    let low = out.to_lowercase();
    if code != Some(0) || low.contains("not logged in") {
        SignIn::No
    } else if low.contains("logged in using chatgpt") {
        SignIn::Plan
    } else {
        SignIn::Other
    }
}

/// the CLI, or a test's fake script under node
pub(crate) fn cli_command(cfg: &Config) -> Command {
    let b = &cfg.codex_bin;
    let ext = b.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut c = if ext == "mjs" || ext == "js" {
        let mut c = Command::new(&cfg.node);
        c.arg(b);
        c
    } else {
        Command::new(b)
    };
    apply_clean_env(&mut c, cfg);
    c.env("CODEX_HOME", &cfg.codex_home);
    hidden(&mut c);
    c
}

/// the sign-in check (sends no prompt): signed-in | not-signed-in | missing | error
pub fn check_status(cfg: &Config) -> Value {
    let st = |state: &str, text: String| json!({"state": state, "text": text, "at": now_ms()});
    if !cfg.codex_bin.is_file() {
        return st("missing", NOT_HERE.into());
    }
    let _ = std::fs::create_dir_all(&cfg.codex_home);
    let mut c = cli_command(cfg);
    c.args(["login", "status"]).current_dir(&cfg.codex_home);
    match crate::claude::run_with_timeout(c, 20000) {
        Ok((code, out)) => match parse_status(code, &out) {
            SignIn::Plan => st("signed-in", "Codex: signed in (ChatGPT plan)".into()),
            SignIn::Other => st("not-signed-in", format!("{}. Vabrik uses plan sign-ins only, never API keys: sign in again with ChatGPT.", NO_PLAN)),
            SignIn::No => st("not-signed-in", NOT_SIGNED_IN.into()),
        },
        Err(e) => st("error", format!("Codex: the sign-in check failed ({})", e)),
    }
}

/// the repository tops above a folder, whose Codex settings would count for it: none of them is trusted
fn roots(folder: &Path) -> Vec<String> {
    let mut v = vec![folder.to_path_buf()];
    v.extend(folder.ancestors().skip(1).filter(|d| d.join(".git").exists()).map(PathBuf::from));
    v.iter().map(|p| p.to_string_lossy().into_owned()).collect()
}

impl Shared {
    pub fn codex_status(&self) -> Value {
        self.codex.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// run the sign-in check now and tell the window (model list)
    pub fn codex_check(&self) -> Value {
        let v = check_status(&self.cfg);
        *self.codex.lock().unwrap_or_else(|e| e.into_inner()) = v.clone();
        let cat = self.catalogue();
        self.emit(json!({"t": "catalogue", "list": cat}));
        v
    }
    /// before a Codex child starts: signed in, or the owner sees why not (Vabrik never signs in itself)
    pub fn codex_ready(&self) -> Result<(), String> {
        if self.codex_status()["state"] == json!("signed-in") {
            return Ok(());
        }
        let st = self.codex_check();
        if st["state"] == json!("signed-in") { Ok(()) } else { Err(str_of(&st, "text").to_string()) }
    }

    /// Codex as a source of the Research page: what web-find.mjs starts, in an empty folder, with every tool off but its web search
    pub(crate) fn codex_finder(&self) -> Result<Value, String> {
        let cfg = &self.cfg;
        self.codex_ready()?;
        let empty = cfg.state_dir.join("codex-find");
        std::fs::create_dir_all(&empty).and_then(|_| std::fs::create_dir_all(&cfg.codex_home)).map_err(|e| e.to_string())?;
        Ok(json!({"bin": cfg.codex_bin.to_string_lossy(), "node": cfg.node.to_string_lossy(), "home": cfg.codex_home.to_string_lossy(), "cwd": empty.to_string_lossy(), "model": MODELS[MODELS.len() - 1].0, "args": finder_args(), "featuresOff": must_be_off()}))
    }

    /// the adapter child for a Codex card: node desk\extensions\codex-rpc.mjs, its settings in OD_CODEX_CONF
    /// (the per-project provider switch is checked by spawn_pi, which holds the core lock)
    pub(crate) fn codex_command(&self, card: &Value, cwd: &str, file: Option<&str>, thinking: Option<&str>, opts: &SpawnOpts) -> Result<Command, String> {
        let cfg = &self.cfg;
        if self.codex_status()["state"] != json!("signed-in") || !cfg.codex_bin.is_file() {
            let v = check_status(cfg);
            *self.codex.lock().unwrap_or_else(|e| e.into_inner()) = v.clone();
            if v["state"] != json!("signed-in") {
                return Err(str_of(&v, "text").to_string());
            }
        }
        let shim = crate::projects::ext_dir(cfg).join("codex-rpc.mjs");
        if !shim.is_file() {
            return Err(format!("Vabrik's Codex adapter is missing: {}", shim.display()));
        }
        let rc = opts.claude.clone().unwrap_or(json!({"perm": "read", "odTools": []}));
        let _ = std::fs::create_dir_all(&cfg.codex_home);
        let pol = opts.kind.record().map(|pid| crate::policies::policy_file(cfg, pid).to_string_lossy().into_owned());
        let mut rs = roots(Path::new(cwd));
        if let Some(m) = rc["mainFolder"].as_str() {
            rs.extend(roots(Path::new(m)));
        }
        let bash = crate::os::bash_in(&cfg.llm_root);
        let conf = json!({"policyFile": pol, "holdoutDir": crate::holdout::root(cfg).to_string_lossy(), "bin": cfg.codex_bin.to_string_lossy(), "node": cfg.node.to_string_lossy(), "home": cfg.codex_home.to_string_lossy(),
            "args": codex_args(), "featuresOff": must_be_off(), "roots": rs, "levels": LEVELS, "bash": if bash.is_file() { json!(bash.to_string_lossy()) } else { Value::Null }, "cwd": cwd,
            "sessionDir": opts.session_dir.clone().unwrap_or_else(|| cfg.sessions_dir.clone()).to_string_lossy(), "sessionFile": file, "append": rc["append"], "rosterFile": rc["rosterFile"], "notesFile": rc["notesFile"],
            "memoryFile": rc["memoryFile"], "mindFile": rc["mindFile"], "boardFile": rc["boardFile"], "odTools": rc["odTools"], "toolbox": crate::toolbox::way::offer_in(cfg, cwd, 2400), "mainFolder": rc["mainFolder"], "steers": matches!(opts.kind, crate::core::LiveKind::Plain | crate::core::LiveKind::Orch { .. }), "ownerChat": opts.kind == crate::core::LiveKind::Plain, "stateDir": cfg.state_dir.to_string_lossy(), "model": card["api"]["modelId"], "label": card["label"],
            "contextWindow": card["api"]["contextWindow"], "thinking": thinking.unwrap_or("medium"), "perm": rc["perm"], "webAs": rc["webAs"]});
        let mut cmd = Command::new(&cfg.node);
        cmd.arg(&shim).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, cfg);
        cmd.env("OD_CODEX_CONF", conf.to_string());
        hidden(&mut cmd);
        Ok(cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_leave_it_no_tools_of_its_own() {
        let a = codex_args();
        assert_eq!(a.iter().filter(|x| *x == "-c").count() * 2, a.len());
        let has = |s: &str| a.iter().any(|x| x == s);
        assert!(!a.iter().any(|x| x.contains("approval_policy")) && has("sandbox_mode=\"read-only\"") && has("agents.enabled=false"));
        for f in ["shell_tool", "unified_exec", "view_image", "multi_agent", "multi_agent_v2", "apps", "plugins", "hooks", "browser_use", "computer_use"] {
            assert!(has(&format!("features.{}=false", f)), "{}", f);
        }
        // (what it cannot be told it is still asked about)
        for f in ONLY_ASKED {
            assert!(FEATURES_OFF.contains(&f) && !a.iter().any(|x| x.contains(f)), "{}", f);
        }
        // (one that says "on" whatever it is told, and is nothing without the shell)
        assert!(must_be_off().contains(&"shell_tool") && must_be_off().len() == FEATURES_OFF.len() - 1 && !must_be_off().contains(&"unified_exec"));
        assert!(!a.iter().any(|x| x.contains("=true") || x.contains("danger") || x.contains("bypass") || x.contains("on-request") || x.contains("never")));
    }

    #[test]
    fn sign_in_is_a_plan_or_nothing() {
        assert_eq!(parse_status(Some(0), "Logged in using ChatGPT\n"), SignIn::Plan);
        assert_eq!(parse_status(Some(0), "API key configured - sk-ab***yz\n"), SignIn::Other);
        assert_eq!(parse_status(Some(0), "Logged in using access token"), SignIn::Other);
        assert_eq!(parse_status(Some(1), "Not logged in"), SignIn::No);
        assert_eq!(parse_status(None, "Logged in using ChatGPT"), SignIn::No);
    }

    #[test]
    fn cards() {
        let c = card("gpt-6.2-sol").unwrap();
        assert_eq!((str_of(&c, "id"), str_of(&c, "provider")), ("codex:gpt-6.2-sol", "codex"));
        assert!(crate::claude::is_cloud_card(str_of(&c, "id")) && crate::projects::is_cloud_provider("codex"));
        assert!(card("gpt-daybreak-red-latest").is_none() && card("codex").is_none());
    }
}
