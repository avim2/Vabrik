// Claude adapter (subscriptions through the CLI's own sign-in, never API keys).
// A Claude role (architect, dispatcher or sub-agent) is a child that speaks Pi's RPC protocol, so every Vabrik path
// (sessions, approvals, ODTOOL tools, sub-agent runner, transcripts) works unchanged: desk\extensions\claude-rpc.mjs runs
// `claude -p --output-format stream-json` once per turn (--session-id, then --resume), maps its events to Pi's, serves the
// Vabrik tools and the permission prompt tool from a loopback MCP server (random port + bearer token), and turns each
// permission prompt into Vabrik's approval card. This file builds the CLI's flags per role (pure, unit-tested), checks
// the sign-in (`claude auth status`), and records what is sent to Anthropic (the egress log).
// Every launch gets CLAUDE_CONFIG_DIR = <Vabrik root>\state\claude; the environment is the clean one (no ANTHROPIC_* /
// CLAUDE_* variables, so no API key can be used), and Vabrik never signs in or opens a browser.
use crate::core::{Shared, SpawnOpts};
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Stdio};

pub const MODELS: [(&str, &str); 6] = [
    ("claude-mythos-5-2", "Claude Mythos 5.2"),
    ("claude-opus-5-6", "Claude Opus 5.6"),
    ("claude-sonnet-5-6", "Claude Sonnet 5.6"),
    ("claude-opus-5-5", "Claude Opus 5.5"),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
    ("claude-haiku-5-5", "Claude Haiku 5.5"),
];
pub const LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
pub const NOT_SIGNED_IN: &str = "Claude is not signed in on this PC";
/// ... or not here at all: the window offers to get it (signin.rs)
pub const NOT_HERE: &str = "Claude is not on this PC yet";
/// the loopback MCP server the adapter runs for each Claude child, and its permission prompt tool
pub const MCP_SERVER: &str = "vabrik";
pub const PROMPT_TOOL: &str = "mcp__vabrik__approve";

pub fn card_id(model: &str) -> String {
    format!("claude:{}", model)
}
/// cloud cards hold no local model: the scheduler gives them a lease at once
pub fn is_cloud_card(card: &str) -> bool {
    is_cli_card(card) || card.starts_with("service:")
}
/// those that work in their maker's own program. A paid service's model works in Pi, as one on this PC does (service.rs)
pub fn is_cli_card(card: &str) -> bool {
    ["claude:", "gemini:", "codex:", "devin:"].iter().any(|p| card.starts_with(p))
}
/// the built-in ones, those the owner added from the Updates page, then every other one its program names (models.rs)
pub fn models() -> Vec<(&'static str, &'static str)> {
    crate::updates::chosen("claude").into_iter().chain(crate::models::more("claude")).collect()
}
pub fn label_of(model: &str) -> Option<&'static str> {
    models().iter().find(|(id, _)| *id == model).map(|(_, l)| *l).or_else(|| crate::models::once("claude", model))
}
/// the effort levels a Claude model takes (older ones, added from the Updates page, have fewer or none)
pub fn levels(model: &str) -> Vec<&'static str> {
    // (what its program says itself counts)
    if let Some(l) = crate::models::levels("claude", model) {
        return l;
    }
    let is = |l: &[&str]| l.iter().any(|p| model.starts_with(p));
    if is(&["claude-haiku-4-5", "claude-sonnet-4-5", "claude-opus-4-1", "claude-3"]) {
        vec![]
    } else if is(&["claude-opus-4-5"]) {
        vec!["low", "medium", "high"]
    } else if is(&["claude-opus-4-6", "claude-sonnet-4-6"]) {
        vec!["low", "medium", "high", "max"]
    } else {
        LEVELS.to_vec()
    }
}
/// how many tokens a Claude model holds (its maker's list, Dec 2026). The program says it again with every answer, and that counts
/// (claude-rpc.mjs)
pub fn window(model: &str) -> u64 {
    if ["claude-3", "claude-haiku-4-5", "claude-sonnet-4-5", "claude-opus-4-5", "claude-opus-4-1", "claude-opus-4-0", "claude-sonnet-4-0", "claude-opus-4-2", "claude-sonnet-4-2"].iter().any(|p| model.starts_with(p)) { 200_000 } else { 1_000_000 }
}
/// a model card for a Claude model (so roles, levels and the scheduler treat it like any card)
pub fn card(model: &str) -> Option<Value> {
    let label = label_of(model)?;
    Some(json!({"id": card_id(model), "provider": "claude", "label": label, "valid": true,
        "api": {"modelId": model, "contextWindow": window(model), "reasoning": true, "thinkingLevels": levels(model), "effortDefault": "high"}}))
}

const GIT_VERBS: [&str; 30] = [
    "commit", "push", "pull", "fetch", "clone", "remote", "ls-remote", "submodule", "merge", "rebase", "reset", "revert", "cherry-pick", "am", "apply", "tag", "branch", "checkout", "switch", "restore", "worktree", "stash", "gc", "prune", "filter-branch", "update-ref", "symbolic-ref", "config", "credential", "lfs",
];
/// credentials locations a Claude role may not read or change (the CLI reads files inside its folder without asking, so
/// these are deny rules, matched by the CLI itself; approve.ts's list for local models)
const SECRETS: [&str; 40] = [
    "**/.git/**", "**/.env", "**/.env.*", "**/secrets/**", "**/secret/**", "**/keys/**", "**/.ssh/**", "**/.aws/**", "**/.gnupg/**", "**/.claude/**", "**/.codex/**", "**/.gemini/**", "**/.devin/**", "**/.config/gh/**", "**/.config/devin/**", "**/server-key.txt", "**/creds.env", "**/opencode.json", "**/auth.json", "**/id_rsa*", "**/id_ed25519*", "**/id_ecdsa*",
    // (what Vabrik itself keeps locked up for the person: keys of paid services, connectors, sign-ins for programs)
    "**/keys.dat", "**/research-keys.json*",
    // (keys by their ending or name: the look through the folder before a turn skips what a build makes, and stops at some number)
    "**/*.pem", "**/*.key", "**/*.p12", "**/*.pfx", "**/*.jks", "**/*.keystore", "**/*.kdbx", "**/*.ppk", "**/.npmrc", "**/.git-credentials", "**/.netrc", "**/_netrc", "**/.pgpass", "**/.pypirc", "**/credentials.toml", "**/.claude.json",
];
/// ... and files named after one, by the same endings as for every other model (shared.mjs): `my-token.txt`, not `tokenizer.c`
const NAMED: [&str; 6] = ["api-key", "api_key", "apikey", "credential", "password", "token"];
const NAMED_ENDS: [&str; 5] = ["txt", "json", "xml", "env", "ini"];

/// the built-in tools a role gets: read only = Read/Glob/Grep; write = + Edit/Write (in its folder, each through the
/// approval card); run = + Bash (each command through the card). The architect may do both, as in a chat without a project
/// (the owner, 26 Dec 2026: it said it could not build, on a PC that can); the dispatcher only reads and hands out work.
pub fn tools_for(perm: &str) -> &'static str {
    match perm {
        "run" | "architect" => "Read,Glob,Grep,Edit,Write,Bash",
        "write" => "Read,Glob,Grep,Edit,Write",
        _ => "Read,Glob,Grep",
    }
}

pub fn deny_rules() -> String {
    let mut d: Vec<String> = vec!["WebFetch".into(), "WebSearch".into(), "Bash(gh:*)".into()];
    for v in GIT_VERBS {
        d.push(format!("Bash(git {}:*)", v));
    }
    let named = NAMED.iter().flat_map(|n| NAMED_ENDS.map(|e| format!("**/*{}*.{}", n, e)));
    for p in SECRETS.map(String::from).into_iter().chain(named) {
        for t in ["Read", "Edit", "Write"] {
            // (everything in `.git` is closed, its name is not: `ls -R . -I .git` only says what to leave out, and was refused)
            let p = if t == "Read" && p == "**/.git/**" { "**/.git/*" } else { &p };
            d.push(format!("{}({})", t, p));
        }
    }
    d.join(",")
}

/// the CLI's flags for one role (the adapter adds per turn: --mcp-config, --effort, --append-system-prompt-file and
/// --session-id / --resume). Never --dangerously-skip-permissions or bypassPermissions: anything the role's built-in
/// tools need beyond reading its folder goes to the permission prompt tool, which is Vabrik's approval card.
pub fn claude_args(perm: &str, model: &str, od_tools: &[String]) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p", "--verbose", "--output-format", "stream-json", "--include-partial-messages", "--model", model, "--restricted", "--strict-mcp-config", "--disable-slash-commands", "--system-prompt-snapshot", "off", "--permission-mode", "manual", "--permission-prompts", "host", "--permission-prompt-tool", PROMPT_TOOL, "--tools", tools_for(perm),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.push("--disallowedTools".into());
    a.push(deny_rules());
    if !od_tools.is_empty() {
        a.push("--allowedTools".into());
        a.push(od_tools.iter().map(|t| format!("mcp__{}__{}", MCP_SERVER, t)).collect::<Vec<_>>().join(","));
    }
    a
}

/// the model that finds pages for the Research page, and its flags (extensions\web-find.mjs): it may search the web and
/// nothing else, loads nobody's settings or instructions and keeps no session
pub const FINDER: &str = "claude-haiku-5-5";
pub fn finder_args() -> Vec<String> {
    [
        "-p", "--verbose", "--output-format", "stream-json", "--model", FINDER, "--restricted", "--strict-mcp-config", "--disable-slash-commands", "--setting-sources", "user", "--permission-mode", "manual", "--no-session-persistence",
        "--effort", "low", "--tools", "WebSearch", "--allowedTools", "WebSearch",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// `claude auth status` output: signed in or not (JSON with a logged-in flag, else the exit code and the words)
pub fn parse_status(code: Option<i32>, out: &str) -> bool {
    let t = out.trim();
    let j = match (t.find('{'), t.rfind('}')) {
        (Some(a), Some(b)) if b > a => serde_json::from_str::<Value>(&t[a..=b]).ok(),
        _ => None,
    };
    if let Some(v) = j {
        for k in ["loggedIn", "logged_in", "isLoggedIn", "signedIn", "authenticated"] {
            if let Some(b) = v[k].as_bool() {
                return b;
            }
        }
    }
    let low = t.to_lowercase();
    code == Some(0) && !low.contains("not logged in") && !low.contains("not signed in") && !low.is_empty()
}

/// which account that is, as a mark (models.rs mark_of): the address, the organisation and the plan, of which nothing is kept
pub fn account(out: &str) -> String {
    let v = out.find('{').zip(out.rfind('}')).filter(|(a, b)| b > a).and_then(|(a, b)| serde_json::from_str::<Value>(&out[a..=b]).ok()).unwrap_or(Value::Null);
    let who = [str_of(&v, "email"), str_of(&v, "orgId")];
    if who.iter().all(|w| w.is_empty()) { String::new() } else { crate::models::mark_of(&[who[0], who[1], str_of(&v, "planTier"), str_of(&v, "subscriptionType")]) }
}

/// how a role runs the CLI: the executable (or a test's fake script under node)
pub(crate) fn cli_command(cfg: &Config, acc: &str) -> Command {
    let b = &cfg.claude_now();
    let ext = b.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut c = if ext == "mjs" || ext == "js" {
        let mut c = Command::new(&cfg.node);
        c.arg(b);
        c
    } else {
        Command::new(b)
    };
    apply_clean_env(&mut c, cfg);
    c.env("CLAUDE_CONFIG_DIR", cfg.claude_home(acc));
    let path = clean_env(cfg).into_iter().find(|(k, _)| k.eq_ignore_ascii_case("PATH")).map(|x| x.1).unwrap_or_default();
    if let Some(nd) = cfg.node.parent().filter(|p| !p.as_os_str().is_empty()) {
        c.env("PATH", format!("{}{}{}", nd.display(), crate::os::PATH_SEP, path));
    }
    c.env("DISABLE_AUTOUPDATER", "1");
    hidden(&mut c);
    c
}

pub(crate) fn run_with_timeout(mut cmd: Command, ms: u64) -> Result<(Option<i32>, String), String> {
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
            return Err("the sign-in check did not answer in time".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
}

/// the sign-in check (runs `claude auth status --json`; sends no prompt): signed-in | not-signed-in | missing | error
pub fn check_status(cfg: &Config, acc: &str) -> Value {
    if !cfg.claude_now().is_file() {
        return json!({"state": "missing", "text": NOT_HERE, "at": now_ms()});
    }
    let home = cfg.claude_home(acc);
    let _ = std::fs::create_dir_all(&home);
    let mut c = cli_command(cfg, acc);
    c.args(["auth", "status", "--json"]).current_dir(&home);
    match run_with_timeout(c, 20000) {
        Ok((code, out)) => {
            if parse_status(code, &out) {
                json!({"state": "signed-in", "text": "Claude: signed in (Claude Code CLI)", "account": account(&out), "at": now_ms()})
            } else {
                json!({"state": "not-signed-in", "text": NOT_SIGNED_IN, "at": now_ms()})
            }
        }
        Err(e) => json!({"state": "error", "text": format!("Claude: the sign-in check failed ({})", e), "at": now_ms()}),
    }
}

/// does this version of Claude's program know an option? None: it did not say
pub fn knows(cfg: &Config, option: &str) -> Option<bool> {
    let acc = crate::accounts::read(cfg).first;
    let mut c = cli_command(cfg, &acc);
    c.arg("--help").current_dir(cfg.claude_home(&acc));
    run_with_timeout(c, 20000).ok().filter(|r| !r.1.trim().is_empty()).map(|(_, o)| o.contains(option))
}

/// what a Claude child gets from Vabrik besides its card (built by projects.rs for each role)
pub fn role_conf(perm: &str, od_tools: &[&str], append: &str, roster: Option<&Path>, notes: Option<&Path>, main: Option<&Path>) -> Value {
    json!({"perm": perm, "odTools": od_tools, "append": append, "rosterFile": roster.map(|p| p.to_string_lossy().into_owned()),
        "notesFile": notes.map(|p| p.to_string_lossy().into_owned()), "mainFolder": main.map(|p| p.to_string_lossy().into_owned())})
}

impl Shared {
    /// the cached sign-in state (catalogue, model list) of the account for new chats; "checking" until the first check is done
    pub fn claude_status(&self) -> Value {
        self.account_status(&self.accounts().first)
    }
    /// run the sign-in check of each account now and tell the window (model list)
    pub fn claude_check(&self) -> Value {
        self.accounts().all.iter().for_each(|a| {
            self.account_check(&a.0);
        });
        let cat = self.catalogue();
        self.emit(json!({"t": "catalogue", "list": cat}));
        self.claude_status()
    }
    /// before a Claude child starts: signed in, or the owner sees why not (Vabrik never signs in itself)
    pub fn claude_ready(&self) -> Result<(), String> {
        if self.accounts_any() {
            return Ok(());
        }
        let st = self.claude_check();
        if self.accounts_any() { Ok(()) } else { Err(str_of(&st, "text").to_string()) }
    }

    /// Claude as a source of the Research page: what web-find.mjs starts, in an empty folder
    pub(crate) fn claude_finder(&self) -> Result<Value, String> {
        let cfg = &self.cfg;
        self.claude_ready()?;
        let acc = self.accounts().first;
        self.account_ready(&acc)?;
        let empty = cfg.state_dir.join("claude-find");
        std::fs::create_dir_all(&empty).map_err(|e| e.to_string())?;
        Ok(json!({"bin": cfg.claude_now().to_string_lossy(), "node": cfg.node.to_string_lossy(), "home": cfg.claude_home(&acc).to_string_lossy(), "cwd": empty.to_string_lossy(), "model": FINDER, "args": finder_args()}))
    }

    /// the adapter child for a Claude card: node desk\extensions\claude-rpc.mjs, its settings in OD_CLAUDE_CONF
    pub(crate) fn claude_command(&self, card: &Value, cwd: &str, file: Option<&str>, thinking: Option<&str>, opts: &SpawnOpts, acc: &str) -> Result<Command, String> {
        let cfg = &self.cfg;
        if !cfg.claude_now().is_file() {
            return Err(NOT_HERE.into());
        }
        // never start a Claude child without the CLI's own sign-in (cached; checked again here if it was not signed in)
        self.account_ready(acc)?;
        let home = cfg.claude_home(acc);
        // (the per-project provider switch is checked by spawn_pi, which holds the core lock)
        let shim = crate::projects::ext_dir(cfg).join("claude-rpc.mjs");
        if !shim.is_file() {
            return Err(format!("Vabrik's Claude adapter is missing: {}", shim.display()));
        }
        let model = str_of(&card["api"], "modelId").to_string();
        let rc = opts.claude.clone().unwrap_or(json!({"perm": "read", "odTools": []}));
        let od: Vec<String> = rc["odTools"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let boxed = crate::toolbox::way::names().into_iter().map(String::from);
        let args = claude_args(str_of(&rc, "perm"), &model, &od.iter().cloned().chain(boxed).collect::<Vec<_>>());
        let _ = std::fs::create_dir_all(&home);
        // the project's policies (web access, git commit): a file the adapter reads again at every turn (policies.rs)
        let pol = opts.kind.record().map(|pid| crate::policies::policy_file(cfg, pid).to_string_lossy().into_owned());
        let conf = json!({"policyFile": pol, "holdoutDir": crate::holdout::root(cfg).to_string_lossy(), "bin": cfg.claude_now().to_string_lossy(), "node": cfg.node.to_string_lossy(), "configDir": home.to_string_lossy(),
            "args": args, "cwd": cwd, "sessionDir": opts.session_dir.clone().unwrap_or_else(|| cfg.sessions_dir.clone()).to_string_lossy(),
            "sessionFile": file, "append": rc["append"], "rosterFile": rc["rosterFile"], "notesFile": rc["notesFile"], "memoryFile": rc["memoryFile"], "mindFile": rc["mindFile"], "boardFile": rc["boardFile"], "odTools": od, "toolbox": crate::toolbox::way::offer_in(cfg, cwd, 2400),
            "mainFolder": rc["mainFolder"], "stateDir": cfg.state_dir.to_string_lossy(), "model": model, "label": card["label"],
            "contextWindow": card["api"]["contextWindow"], "cap": card["cap"], "thinking": thinking.unwrap_or("high"), "perm": rc["perm"], "webAs": rc["webAs"], "steers": matches!(opts.kind, crate::core::LiveKind::Plain | crate::core::LiveKind::Orch { .. }), "ownerChat": opts.kind == crate::core::LiveKind::Plain});
        let mut cmd = Command::new(&cfg.node);
        cmd.arg(&shim).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, cfg);
        cmd.env("OD_CLAUDE_CONF", conf.to_string());
        cmd.env("CLAUDE_CONFIG_DIR", &home);
        hidden(&mut cmd);
        Ok(cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_per_role() {
        let r = claude_args("read", "claude-opus-5-5", &[]);
        let w = claude_args("write", "claude-opus-5-5", &[]);
        let x = claude_args("run", "claude-opus-5-5", &[]);
        let after = |a: &[String], f: &str| a.iter().position(|s| s == f).and_then(|i| a.get(i + 1)).cloned().unwrap_or_default();
        assert_eq!(after(&r, "--tools"), "Read,Glob,Grep");
        assert_eq!(after(&w, "--tools"), "Read,Glob,Grep,Edit,Write");
        assert_eq!(after(&x, "--tools"), "Read,Glob,Grep,Edit,Write,Bash");
        let lead = claude_args("architect", "claude-opus-5-5", &[]);
        assert_eq!(after(&lead, "--tools"), "Read,Glob,Grep,Edit,Write,Bash");
        for a in [&r, &w, &x, &lead] {
            assert_eq!(after(a, "--permission-prompt-tool"), PROMPT_TOOL);
            assert_eq!(after(a, "--permission-mode"), "manual");
            assert!(a.contains(&"--restricted".to_string()) && a.contains(&"--strict-mcp-config".to_string()));
            assert!(!a.iter().any(|s| s.contains("dangerously") || s.contains("bypassPermissions")));
            let d = after(a, "--disallowedTools");
            assert!(d.contains("Bash(git commit:*)") && d.contains("Bash(git push:*)") && d.contains("WebFetch") && d.contains("Read(**/.env)"));
            // (what is in `.git` is closed; that a command names it, to leave it out, is not reading it)
            assert!(d.contains("Read(**/.git/*)") && !d.contains("Read(**/.git/**)") && d.contains("Edit(**/.git/**)") && d.contains("Write(**/.git/**)"));
            // (a file of code may be about tokens and passwords)
            assert!(d.contains("Read(**/*token*.txt)") && !d.contains("*token*)") && !d.contains("*password*)"));
            assert!(!a.contains(&"--allowedTools".to_string()));
        }
        let o = claude_args("dispatcher", "claude-haiku-5-5", &["delegate".into(), "escalate".into()]);
        assert_eq!(after(&o, "--tools"), "Read,Glob,Grep");
        assert_eq!(after(&o, "--allowedTools"), "mcp__vabrik__delegate,mcp__vabrik__escalate");
    }

    #[test]
    fn the_page_finder_can_search_and_nothing_else() {
        let a = finder_args();
        let after = |f: &str| a.iter().position(|s| s == f).and_then(|i| a.get(i + 1)).cloned().unwrap_or_default();
        assert_eq!((after("--tools"), after("--allowedTools"), after("--permission-mode")), ("WebSearch".into(), "WebSearch".into(), "manual".into()));
        for f in ["--restricted", "--strict-mcp-config", "--no-session-persistence"] {
            assert!(a.contains(&f.to_string()));
        }
        assert!(!a.iter().any(|s| s.contains("dangerously") || s.contains("bypassPermissions") || s == "--mcp-config" || s == "--resume"));
        assert!(MODELS.iter().any(|m| m.0 == FINDER));
    }

    #[test]
    fn sign_in_status() {
        assert!(parse_status(Some(0), r#"{"loggedIn": true, "authMethod": "claude.ai"}"#));
        assert!(!parse_status(Some(1), r#"{"loggedIn": false}"#));
        assert!(!parse_status(Some(0), "Not logged in. Run claude /login"));
        assert!(!parse_status(Some(1), ""));
        assert!(card("claude-sonnet-5-5").is_some() && card("claude-sonnet").is_none());
    }
}
