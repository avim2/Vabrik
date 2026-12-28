// How much a chat may do without asking. Each chat has one of three, and one holds for every chat that has none:
//   Manual  every change and every command asks. Where everything starts
//   Edits   changes to files in the chat's folder go ahead; commands ask
//   Auto    commands go ahead too, as long as they stay in that folder and do none of what stands below
// What a chat sends out (the roles of its team) follows the chat. Nothing on rules.rs' list of what is never automatic goes ahead
// in any of them: git, the internet, deleting, another folder, .git and .agents, a card with a warning. Auto asks for more than
// that: it reads the command as text, and asks where the text ends a program, changes Windows, installs or publishes something,
// starts another model, hides what it does, or names a place by a word whose meaning it cannot see.
// It reads the command, not what the command runs: a program that the model wrote itself does what it does. So Auto is trust in
// the model that answers, never a wall around it, and it is not there at all where a mistake would cost the most (`no_auto`).
use crate::core::{Core, Live, LiveKind, Shared};
use crate::projects::Projects;
use crate::rules::{abs_paths, approval_ctx, never_reason, prog, real_near, within, words, ApprovalCtx};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub enum Freedom {
    #[default]
    Manual,
    Edits,
    Auto,
}
impl Freedom {
    pub fn word(self) -> &'static str {
        match self {
            Freedom::Manual => "manual",
            Freedom::Edits => "edits",
            Freedom::Auto => "auto",
        }
    }
    pub fn from_word(w: &str) -> Option<Freedom> {
        [Freedom::Manual, Freedom::Edits, Freedom::Auto].into_iter().find(|f| f.word() == w)
    }
    /// what a chat's record or a phone's request says; a word nobody knows is Manual. (A Vabrik or a phone from before has
    /// only "auto": edits files without asking)
    pub fn of(r: &Value) -> Option<Freedom> {
        match r["free"].as_str() {
            Some(w) => Some(Freedom::from_word(w).unwrap_or_default()),
            None => r["auto"].as_bool().map(|on| if on { Freedom::Edits } else { Freedom::Manual }),
        }
    }
    /// into a chat's record or a view of it, also for a program from before
    pub fn put(self, r: &mut Value) {
        r["free"] = json!(self.word());
        r["auto"] = json!(self >= Freedom::Edits);
    }
}

// ---------------------------------------------------------------- where Auto is not there
/// why a chat in this folder cannot have Auto; None: it can
pub fn no_auto(cfg: &Config, dir: &Path) -> Option<&'static str> {
    if off_pc(dir) {
        return Some("This folder is on another computer, so commands in it always ask.");
    }
    let real = real_near(dir);
    // (such a folder, one inside it, or one that holds it; as it is written and as it really is)
    if cfg.local_only_roots.iter().any(|r| same_path(&normalize(dir), r) || inside(&normalize(dir), r) || within(&real, r) || within(r, &real)) {
        return Some("What is in this folder stays on this PC, so commands in it always ask.");
    }
    let win = |k: &str| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
    let system = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"].into_iter().filter_map(win);
    let own = [cfg.root.clone(), cfg.state_dir.clone(), cfg.sessions_dir.clone(), cfg.agent_dir.clone()];
    if real.parent().is_none() || win("USERPROFILE").is_some_and(|h| within(&h, &real)) || own.iter().any(|p| !p.as_os_str().is_empty() && within(p, &real)) || system.into_iter().any(|p| within(&p, &real) || within(&real, &p)) {
        return Some("This folder holds more than one piece of work (Windows, your own folders or Vabrik itself), so commands in it always ask.");
    }
    None
}
/// Vabrik's own files: what a chat may do is written there, so no chat changes them without a yes
fn ours(cfg: &Config, p: &Path) -> bool {
    [&cfg.state_dir, &cfg.sessions_dir, &cfg.agent_dir].iter().any(|d| !d.as_os_str().is_empty() && within(p, d))
}

// ---------------------------------------------------------------- a card that just arrived
/// may it go without the owner? Ok: yes, and by what. Err(Some): the chat has Auto and it asks all the same, and why
pub fn goes(cfg: &Config, projects: &Projects, kind: &LiveKind, cwd: &str, p: &Value, free: Freedom) -> Result<&'static str, Option<String>> {
    if free == Freedom::Manual || *kind == LiveKind::Research {
        return Err(None);
    }
    let ctx = approval_ctx(projects, kind, None).or_else(|| {
        (*kind == LiveKind::Plain && !cwd.is_empty()).then(|| ApprovalCtx { pid: String::new(), role: "chat".into(), model: Value::Null, label: String::new(), sub: None, folder: PathBuf::from(cwd), worktree: None, test_cmd: None })
    });
    let Some(ctx) = ctx else { return Err(None) };
    // (rules.rs speaks of roles; a chat without a team has none)
    let plain = ctx.pid.is_empty();
    let why = |w: String| Err((free == Freedom::Auto).then(|| if plain { w.replace(" outside the role's own worktree", "").replace("the role's folder", "its folder") } else { w }));
    let mut read = p.clone();
    if free == Freedom::Auto && matches!(str_of(p, "tool"), "bash" | "powershell") {
        let cmd = crate::rules::card_cmd(p).unwrap_or_default();
        let tools = installed();
        read["input"] = json!({"command": bare(&path_set(&homes(&cmd, &crate::util::vars()), &tools), &tools)});
    }
    let p = &read;
    if let Some(w) = never_reason(&ctx, p) {
        return why(w);
    }
    match str_of(p, "tool") {
        // (a role's own copy of the project is kept in Vabrik's folder)
        "write" | "edit" => match crate::rules::card_path(p) {
            Some(f) if ctx.worktree.is_some() || !ours(cfg, &f) => Ok("edit files without asking"),
            _ => why("it changes Vabrik's own files".into()),
        },
        "bash" | "powershell" if free == Freedom::Auto => {
            let w = no_auto(cfg, &ctx.folder).map(String::from).or_else(|| command_asks(&crate::rules::card_cmd(p).unwrap_or_default(), &ctx, str_of(p, "cwd"), str_of(p, "tool") == "powershell"));
            w.map_or(Ok("Auto"), |w| Err(Some(w)))
        }
        _ => Err(None),
    }
}

// ---------------------------------------------------------------- a command, read as text
/// programs that Auto asks about, where they are called, and in a few words why
const CALLED: &[(&str, &[&str])] = &[
    ("it ends or starts programs", &["taskkill", "tskill", "kill", "pkill", "killall", "start", "saps", "spps", "explorer", "ii", "rundll32", "mshta", "wscript", "cscript", "regsvr32"]),
    ("it changes Windows or its settings", &[
        "reg", "regedit", "sc", "net", "net1", "netsh", "schtasks", "at", "shutdown", "logoff", "setx", "icacls", "cacls", "takeown", "wmic", "bcdedit", "diskpart", "dism", "sfc", "mklink", "fsutil", "powercfg", "vssadmin",
        "wevtutil", "gpupdate", "certutil", "forfiles", "wt", "conhost", "mount", "umount", "chown", "systemctl", "service", "crontab",
    ]),
    ("it asks for more rights", &["runas", "sudo", "su", "doas", "gsudo"]),
    ("it installs something", &["msiexec", "choco", "scoop", "apt", "apt-get", "brew", "gem", "rustup", "conda", "mamba", "sdkmanager", "avdmanager", "pipx", "uv", "uvx", "poetry", "nuget", "composer", "bunx", "corepack", "installutil"]),
    ("it works with another computer or device", &[
        "adb", "fastboot", "emulator", "docker", "podman", "wsl", "kubectl", "terraform", "ansible", "rsync", "rclone", "svn", "hg", "aws", "az", "gcloud", "vercel", "netlify", "wrangler", "firebase", "heroku", "twine", "ping", "nslookup", "dig",
    ]),
    ("it starts another model", &["vabrik", "claude", "codex", "gemini", "agy", "opencode", "ollama", "llama-server", "llama-cli", "sd-server", "sd-cli"]),
    ("it runs words as a command", &["iex", "eval", "invoke-expression"]),
];
/// programs that mostly build and test, and the words behind them that fetch, install or publish
const BEHIND: &[(&str, &[&str])] = &[
    ("cargo", &["add", "install", "publish", "login", "logout", "owner", "yank", "fetch", "update"]),
    ("go", &["get", "install", "mod"]),
    ("dotnet", &["add", "tool", "workload", "publish", "restore"]),
    ("mvn", &["deploy"]),
    ("mvnw", &["deploy"]),
    ("bun", &["add", "install", "i", "x", "create", "publish", "update", "upgrade"]),
    ("deno", &["install", "add", "publish", "upgrade"]),
    ("flutter", &["pub", "upgrade", "install"]),
    ("dart", &["pub"]),
    ("bundle", &["install", "update"]),
];
/// PowerShell's commands that change something, by how they begin; and those of them that are harmless
const VERBS: [&str; 16] = ["stop-", "restart-", "start-", "set-", "new-", "remove-", "register-", "unregister-", "enable-", "disable-", "install-", "uninstall-", "clear-", "invoke-", "add-", "send-"];
const HARMLESS: [&str; 24] = [
    "start-sleep", "start-transcript", "stop-transcript", "set-content", "set-location", "set-variable", "set-strictmode", "set-alias", "new-item", "new-object", "new-variable", "new-timespan", "new-guid", "new-temporaryfile", "remove-variable",
    "clear-host", "clear-variable", "clear-content", "invoke-pester", "add-content", "add-type", "add-member", "set-psdebug", "start-job",
];
/// pieces of text that say it wherever they stand
const SAYS: &[(&str, &[&str])] = &[
    ("it deletes something", &["-delete", "--delete", "rmtree", "os.remove", "os.unlink", ".unlink(", "rmsync", "unlinksync", "fs.rm", "::delete(", ".delete(", "/mir"]),
    ("it lets other computers in", &["http.server", "0.0.0.0"]),
    ("it ends or starts programs", &["::start(", ".kill("]),
    ("it hides what it does", &["frombase64string", "base64 -d", "base64 --decode", "-encodedcommand", "-enc ", "-ec ", "[char]", "-join"]),
    ("it changes Windows or its settings", &["hklm:", "hkcu:", "hklm\\", "hkcu\\", "hkey_", "registry::"]),
    ("it switches off what holds a model back", &["dangerously", "bypasspermissions", "--yolo"]),
    // (variables of Windows that hold a place are looked up: var_outside)
    ("it names a place outside its folder", &[
        "$home", "${home", "$env:home", "homepath", "homedrive", "getenvironmentvariable", "qd_", "claude_config_dir", "codex_home", "getfolderpath", "expanduser", "path.home(", "os.homedir(",
    ]),
];
/// programs that run code out of the command itself, and what in such code goes to the internet
const CODERS: [&str; 12] = ["python", "python3", "py", "node", "deno", "bun", "perl", "ruby", "php", "lua", "powershell", "pwsh"];
const REACHES: [&str; 14] = ["urllib", "http.client", "requests", "socket", "httpx", "aiohttp", "fetch(", "http.get", "https.get", "http.request", "https.request", "net.connect", "'net'", "\"net\""];
/// words that only lead to the command behind them
const LEADS: [&str; 28] = [
    "env", "nohup", "time", "exec", "command", "call", "then", "do", "else", "elif", "if", "while", "until", "!", "xargs", "timeout", "cmd", "powershell", "pwsh", "bash", "sh", "zsh", "-command", "-c", "-lc", "-file", "&", "builtin",
];
const SHELLS: [&str; 7] = ["cmd", "powershell", "pwsh", "bash", "sh", "zsh", "eval"];

/// where installed programs lie: variables that say so
const TOOLS: [&str; 5] = ["ProgramFiles", "ProgramFiles(x86)", "ANDROID_HOME", "ANDROID_SDK_ROOT", "JAVA_HOME"];
/// commands and words that put something somewhere, or that make another place the one where work happens
const WRITES: [&str; 40] = [
    "cp", "copy", "copy-item", "cpi", "mv", "move", "move-item", "mi", "xcopy", "robocopy", "tee", "tee-object", "set-content", "add-content", "clear-content", "out-file", "new-item", "ni", "mkdir", "md", "touch",
    "ren", "rename", "rename-item", "rni", "ln", "install", "dd", "truncate", "tar", "unzip", "expand-archive", "7z", "patch", "cd", "chdir", "pushd", "set-location", "sl", "push-location",
];
/// ... and the same inside a line of code
const PUTS: [&str; 8] = ["::write", "::create", "::append", "::copy", "::move", "open(", "writefile", "copyfile"];

/// ... and the places for programs in the owner's own folder: a variable, and what stands behind it
const OWN_TOOLS: [(&str, &str); 7] = [
    ("USERPROFILE", r"\.cargo\bin"), ("USERPROFILE", r"\go\bin"), ("USERPROFILE", r"\.dotnet\tools"), ("USERPROFILE", r"\.bun\bin"), ("USERPROFILE", r"\.deno\bin"), ("APPDATA", r"\npm"), ("LOCALAPPDATA", r"\Programs"),
];
fn installed() -> Vec<(String, String)> {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let own = OWN_TOOLS.iter().filter_map(|(k, rest)| Some((String::new(), format!("{}{}", std::env::var(k).ok()?.trim_end_matches('\\'), rest).to_ascii_lowercase()))).filter(|(_, v)| v.is_ascii() && Path::new(v).is_absolute());
    own.chain(TOOLS.iter().filter_map(|k| Some((k.to_ascii_lowercase(), std::env::var(k).ok()?))).map(|(k, v)| (k, v.trim_end_matches(['\\', '/']).replace('/', "\\").to_ascii_lowercase()))
        .filter(|(_, v)| v.is_ascii() && Path::new(v).is_absolute() && Path::new(v).components().count() > 2 && (home.is_empty() || !within(Path::new(&home), Path::new(v))))).collect()
}
/// does this command (in small letters) give the variable `n` a value?
fn given(low: &str, n: &str) -> bool {
    low.match_indices(n).any(|(i, _)| {
        !low[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') && low[i + n.len()..].trim_start_matches([' ', '+', '"', '}']).starts_with('=')
    })
}
/// `$HOME/.cargo/bin` and its many spellings, written out: only where one of the places for programs stands behind it, and never
/// in a command that gives such a word a meaning of its own
fn homes(cmd: &str, env: &[(String, String)]) -> String {
    let var = |k: &str| env.iter().find(|(x, _)| x.eq_ignore_ascii_case(k)).map(|x| x.1.trim_end_matches('\\').to_string()).filter(|v| !v.is_empty());
    let low = cmd.to_ascii_lowercase();
    if ["home", "userprofile", "appdata", "localappdata"].iter().any(|n| given(&low, n)) || ["read home", "cygpath()", "cygpath ()", "function cygpath", "alias "].iter().any(|w| low.contains(w)) {
        return cmd.into();
    }
    let mut out = cmd.to_string();
    for (k, rest) in OWN_TOOLS {
        let Some(at) = var(k) else { continue };
        let mut names = vec![k.to_string()];
        // (bash calls it HOME too, where nobody set that to something else)
        if k == "USERPROFILE" && var("HOME").is_none_or(|h| same_path(Path::new(&h), Path::new(&at))) {
            names.push("HOME".into());
        }
        let mut forms: Vec<String> = vec![];
        for n in &names {
            let v = [format!("${}", n), format!("${{{}}}", n), format!("\"${}\"", n), format!("\"${{{}}}\"", n)];
            forms.extend(v.iter().flat_map(|v| [format!("$(cygpath -u {})", v), format!("$(cygpath {})", v), format!("`cygpath -u {}`", v)]));
            forms.extend([v[0].clone(), v[1].clone(), format!("$env:{}", n), format!("${{env:{}}}", n), format!("%{}%", n)]);
        }
        if names.len() == 2 {
            forms.push("~".into());
        }
        for f in forms {
            let (f, mut from) = (f.to_ascii_lowercase(), 0);
            while let Some(i) = out[from..].to_ascii_lowercase().find(&f).map(|i| i + from) {
                let end = i + f.len();
                let behind = out[end..].to_ascii_lowercase().replace('/', "\\");
                let fits = behind.strip_prefix(&rest.to_ascii_lowercase()).is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || "-_.".contains(c)));
                // (~ is the folder only at the start of a word)
                if fits && (f != "~" || out[..i].chars().next_back().is_none_or(|c| c.is_whitespace() || "=:\"'&;|(".contains(c))) {
                    out.replace_range(i..end, &at);
                    from = i + at.len();
                } else {
                    from = end;
                }
            }
        }
    }
    out
}
/// A command may put a place of installed programs in front of PATH for itself (`export PATH="...:$PATH" && cargo test`): Auto
/// reads on as if that were not there. Any other word in it, and it stays, and asks
fn path_set(cmd: &str, tools: &[(String, String)]) -> String {
    // ($JAVA_HOME/bin: by the variable, where the command itself does not set it to something else)
    let low = cmd.to_ascii_lowercase();
    let named = tools.iter().map(|x| &x.0).filter(|k| (k.ends_with("_home") || k.ends_with("_root")) && !given(&low, k));
    let vars: Vec<(String, String)> = named.flat_map(|k| [format!("${}", k), format!("${{{}}}", k), format!("$env:{}", k), format!("%{}%", k)]).map(|v| (String::new(), v)).collect();
    let tools = &[tools, &vars].concat();
    let mut out = String::new();
    let mut left = cmd;
    let mut fresh = true;
    while let Some(ch) = left.chars().next() {
        if fresh && !ch.is_whitespace() {
            fresh = false;
            if let Some((n, alone)) = path_words(left, tools) {
                out.push_str(if alone { "true" } else { "" });
                left = &left[n..];
                continue;
            }
        }
        fresh |= matches!(ch, ';' | '&' | '|' | '\n' | '(' | '{' | '"' | '\'');
        out.push(ch);
        left = &left[ch.len_utf8()..];
    }
    out
}
/// how long such a setting of PATH is at the start of this text, and whether it is a command of its own
fn path_words(s: &str, tools: &[(String, String)]) -> Option<(usize, bool)> {
    let low = s.to_ascii_lowercase();
    let ps = low.starts_with("$env:path");
    let mut at = if ps { 9 } else if low.starts_with("export path=") { 11 } else if low.starts_with("path=") { 4 } else { return None };
    if ps {
        at += low[at..].len() - low[at..].trim_start_matches([' ', '+']).len();
    }
    at += low[at..].strip_prefix('=').map(|_| 1)?;
    if ps {
        at += low[at..].len() - low[at..].trim_start_matches(' ').len();
    }
    let quote = low[at..].chars().next().filter(|c| matches!(c, '"' | '\''));
    let from = at + quote.map_or(0, |_| 1);
    let end = from + match quote {
        Some(q) => low[from..].find(q)?,
        None => low[from..].find(|c: char| c.is_whitespace() || ";&|)".contains(c)).unwrap_or(low.len() - from),
    };
    let after = end + quote.map_or(0, |_| 1);
    if low[after..].chars().next().is_some_and(|c| !c.is_whitespace() && !";&|)".contains(c)) {
        return None;
    }
    let v = low[from..end].replace('/', "\\");
    let mut l = v.as_str();
    loop {
        l = l.trim_start_matches([':', ';']);
        if l.is_empty() {
            break;
        }
        if let Some(r) = ["$path", "${path}", "$env:path", "${env:path}", "%path%"].iter().find_map(|w| l.strip_prefix(w)) {
            l = r;
        } else {
            let place = |t: &str| [Some(t.to_string()), t.get(..1).zip(t.get(2..)).map(|(d, r)| format!("\\{}{}", d, r))].into_iter().flatten().filter_map(|p| l.strip_prefix(p.as_str())).next();
            let r = tools.iter().filter_map(|(_, t)| place(t)).min_by_key(|r| r.len())?;
            let n = r.find([':', ';']).unwrap_or(r.len());
            let more = &r[..n];
            if !(more.is_empty() || more.starts_with('\\')) || more.contains(['$', '%', '~', '^', '`', '*']) || more.split('\\').any(|s| s == "..") {
                return None;
            }
            l = &r[n..];
        }
        if !(l.is_empty() || l.starts_with([':', ';'])) {
            return None;
        }
    }
    let alone = ps || low.starts_with("export") || low[after..].trim_start_matches([' ', '\t']).starts_with([';', '&', '|', '\n']) || low[after..].trim().is_empty();
    (end > from).then_some((after, alone))
}
/// `kill $!`: it ends what this very command started, and nothing else
fn own_child(rest: &[String], low: &str) -> bool {
    // (only the first word may be a signal: a number with a minus behind it is a whole group of programs)
    let signal = rest.first().map_or(0, |w| if w == "-s" || w == "-n" { 2 } else { w.starts_with('-') as usize });
    let ids: Vec<&str> = rest.iter().skip(signal).map(String::as_str).filter(|w| !w.contains('>')).collect();
    let its = |w: &str| w == "$!" || w.strip_prefix('$').is_some_and(|n| {
        let n = n.trim_matches(['{', '}']);
        let sets = low.matches(&format!("{}=", n)).count();
        let other = [format!("read {}", n), format!("for {} ", n)].iter().any(|w| low.contains(w.as_str()));
        !other && !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && sets > 0 && sets == low.matches(&format!("{}=$!", n)).count()
    });
    !ids.is_empty() && ids.iter().all(|w| its(w))
}
/// A command may use what is installed: a program by its full place, a library of the Android SDK. For Auto such a place is read as
/// its last part alone (`"C:\Program Files\Java\bin\javac.exe"` as `"javac.exe"`), so that everything else still looks at the program.
/// It stays as it is, and asks, wherever the command could put something there.
fn bare(cmd: &str, tools: &[(String, String)]) -> String {
    let mut cmd = cmd.to_string();
    // ($ANDROID_HOME, ${ANDROID_HOME}, $env:ANDROID_HOME, %ANDROID_HOME%: the place itself)
    for (k, v) in tools.iter().filter(|(k, _)| k.ends_with("_home") || k.ends_with("_root")) {
        for form in [format!("${{{}}}", k), format!("$env:{}", k), format!("%{}%", k), format!("${}", k)] {
            while let Some(i) = cmd.to_ascii_lowercase().find(&form) {
                cmd.replace_range(i..i + form.len(), v);
            }
        }
    }
    let t = cmd.to_ascii_lowercase().replace('/', "\\");
    let puts = |s: &str| {
        let ws: Vec<&str> = s.split(|c: char| c.is_whitespace() || ";&|()\"'`<>=,{}".contains(c)).map(prog).collect();
        ws.iter().any(|w| WRITES.contains(w)) || (ws.iter().any(|w| matches!(*w, "sed" | "perl")) && ws.iter().any(|w| w.starts_with("-i") || w.starts_with("-pi") || *w == "--in-place"))
    };
    let var = |s: &str| s.contains(['$', '%']);
    let to_var = t.split('>').skip(1).any(|s| s.trim_start_matches([' ', '"', '\'', '>']).starts_with(['$', '%']) && !s.trim_start().starts_with("$null"));
    let fed = (t.contains("xargs") || t.contains("foreach")) && puts(&t);
    if to_var || fed || PUTS.iter().any(|w| t.contains(w)) || t.split([';', '&', '|', '\n']).any(|s| var(s) && puts(s)) {
        return cmd;
    }
    let mut out = String::new();
    let (mut quote, mut from, mut i): (Option<char>, usize, usize) = (None, 0, 0);
    while let Some(ch) = cmd[i..].chars().next() {
        let before = t[..i].chars().next_back();
        let hit = (!before.is_some_and(|c| c.is_alphanumeric() || c == '\\')).then(|| {
            tools.iter().filter_map(|(_, v)| {
                let n = if t[i..].starts_with(v.as_str()) { v.len() } else { let sh = format!("\\{}{}", &v[..1], &v[2..]); t[i..].starts_with(&sh).then_some(sh.len())? };
                t[i + n..].chars().next().is_none_or(|c| c == '\\' || c.is_whitespace() || "\"';,)".contains(c)).then_some(n)
            }).max()
        }).flatten();
        if let Some(n) = hit {
            let seg = &t[from..i];
            let ws: Vec<&str> = seg.split(|c: char| c.is_whitespace() || "\"'=".contains(c)).filter(|w| !w.is_empty()).collect();
            // (in quotes a blank belongs to the place, but not in what a shell gets to run)
            let whole = quote.is_some() && before == quote && !ws.iter().any(|w| SHELLS.contains(&prog(w)));
            let end = i + n + t[i + n..].find(|c: char| Some(c) == quote || ";,|&<>\"'`".contains(c) || (!whole && (c.is_whitespace() || c == ')'))).unwrap_or(t.len() - i - n);
            let (place, rest) = (&t[i..i + n], &t[i + n..end]);
            let aims = ws.last().is_some_and(|w| w.starts_with('-') && (matches!(*w, "-o" | "-d") || ["out", "dest", "dir", "target", "prefix", "root"].iter().any(|k| w.contains(k))));
            let odd = rest.contains(['$', '%', '~', ':', '^']) || rest.split('\\').any(|s| s == "..") || (place.contains(' ') && !whole);
            if !(odd || aims || puts(seg) || seg.trim_end_matches([' ', '"', '\'']).ends_with('>')) {
                out.push_str(cmd[i..end].rsplit(['\\', '/']).find(|s| !s.is_empty()).unwrap_or("tools"));
                i = end;
                continue;
            }
        }
        match quote {
            Some(q) if q == ch => quote = None,
            None if matches!(ch, '"' | '\'') => quote = Some(ch),
            None if ";&|\n(){}".contains(ch) => from = i + 1,
            _ => {}
        }
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}
/// a variable of Windows that holds a place outside the folder
fn var_outside(low: &str, own: &Path) -> bool {
    std::env::vars().filter(|(_, v)| !v.contains(';') && Path::new(v).is_absolute() && !within(Path::new(v), own)).any(|(k, _)| {
        let k = k.to_lowercase();
        let ends = |f: String| low.match_indices(&f).any(|(i, _)| !low[i + f.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'));
        low.contains(&format!("%{}%", k)) || low.contains(&format!("${{{}}}", k)) || ends(format!("$env:{}", k)) || ends(format!("${}", k))
    })
}

/// the commands of a line, each as its words in lower case. What stands in quotes belongs to the command before it, and is read
/// as commands of its own only where a shell gets it, or where it holds a $( ) or a backtick
fn commands(cmd: &str, deep: u8) -> Vec<Vec<String>> {
    let mut all: Vec<Vec<String>> = vec![vec![]];
    let mut word = String::new();
    let mut inner: Vec<String> = vec![];
    let mut quote: Option<char> = None;
    let mut said = String::new();
    for ch in cmd.chars().chain(['\n']) {
        if let Some(q) = quote {
            if ch != q {
                said.push(ch);
                continue;
            }
            let shell = all.last().is_some_and(|c| c.iter().any(|w| SHELLS.contains(&prog(w))));
            if shell || (q == '"' && (said.contains("$(") || said.contains('`'))) {
                inner.push(said.clone());
            }
            word.push_str(&said.to_lowercase());
            said.clear();
            quote = None;
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            ' ' | '\t' | '\r' | ')' | '}' => {
                if !word.is_empty() {
                    all.last_mut().unwrap().push(std::mem::take(&mut word));
                }
            }
            ';' | '&' | '|' | '\n' | '(' | '{' | '`' => {
                if !word.is_empty() {
                    all.last_mut().unwrap().push(std::mem::take(&mut word));
                }
                all.push(vec![]);
            }
            _ => word.extend(ch.to_lowercase()),
        }
    }
    // (a quote that was never closed: read what is in it too)
    if !said.is_empty() {
        inner.push(said);
    }
    if deep < 3 {
        for t in inner {
            all.extend(commands(&t, deep + 1));
        }
    }
    all.retain(|c| !c.is_empty());
    all
}
/// the program a command calls, and the words behind it
fn called(c: &[String]) -> Option<(&str, &[String])> {
    let mut led = false;
    for (i, w) in c.iter().enumerate() {
        let p = prog(w);
        // (PowerShell sets a variable with a blank before the sign: what stands behind it is a command, or only another variable)
        if w.starts_with('$') && c.get(i + 1).is_some_and(|n| matches!(n.as_str(), "=" | "+=")) {
            return c.get(i + 2).filter(|n| !n.starts_with('$')).and_then(|_| called(&c[i + 2..]));
        }
        let set = w.split_once('=').is_some_and(|(n, _)| !n.is_empty() && n.trim_start_matches('$').chars().all(|c| c.is_alphanumeric() || "_:".contains(c)));
        if set || LEADS.contains(&p) {
            led |= !set;
            continue;
        }
        // (what stands between `cmd /c` or `timeout -k 5 20` and its command)
        if led && (w.starts_with('-') || (w.starts_with('/') && w.len() <= 3) || w.chars().all(|c| c.is_ascii_digit() || "smhd.".contains(c))) {
            continue;
        }
        return Some((p, &c[i + 1..]));
    }
    None
}
/// \Users\x and /Users/x: from the root of the drive, if something of that name is there (`\d+` and `/b` are no places)
fn from_root(w: &str, base: &Path) -> Result<Option<PathBuf>, ()> {
    let first = w[1..].split(['/', '\\']).next().unwrap_or("");
    let root = base.ancestors().last().unwrap_or(base);
    if w.len() == 1 || (!first.is_empty() && !first.contains([':', '*', '?', '|', '"', '<', '>']) && root.join(first).exists()) { Err(()) } else { Ok(None) }
}
/// a word as the place it names, where it names one; Err: a place that cannot be told from here
fn place(w: &str, base: &Path) -> Result<Option<PathBuf>, ()> {
    let b = w.as_bytes();
    let drive = |at: usize| (b.len() > at + 1 && b[at].is_ascii_alphabetic() && b[at + 1] == b'/').then(|| PathBuf::from(format!("{}:\\{}", b[at] as char, w[at + 2..].replace('/', "\\"))));
    if w == "/dev/null" {
        return Ok(None);
    }
    if b.first() == Some(&b'/') {
        for lead in ["/mnt/", "/cygdrive/", "/"] {
            if let Some(p) = w.strip_prefix(lead).and_then(|_| drive(lead.len())) {
                return Ok(Some(p));
            }
        }
        let first = w[1..].split('/').next().unwrap_or("");
        return if ["dev", "proc", "sys", "etc", "usr", "bin", "sbin", "lib", "tmp", "home", "root", "var", "opt", "mnt", "cygdrive", "mingw64", "ucrt64", "clangarm64"].contains(&first) { Err(()) } else { from_root(w, base) };
    }
    if b.first() == Some(&b'\\') {
        return from_root(w, base);
    }
    // (C: and C:name, a place that depends on where that drive stands)
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && !matches!(b.get(2), Some(b'/' | b'\\')) {
        return Err(());
    }
    if w == "~" || w.starts_with("~/") || w.starts_with("~\\") {
        return Err(());
    }
    if w.split(['/', '\\']).any(|s| s == "..") {
        return Ok(Some(normalize(&base.join(w.replace('/', "\\")))));
    }
    Ok(None)
}

/// why Auto asks about this command (None: it goes ahead). What is never automatic at all was looked at before (rules.rs)
pub fn command_asks(cmd: &str, ctx: &ApprovalCtx, cwd: &str, ps: bool) -> Option<String> {
    const OUT: &str = "it names a place outside its folder";
    // (letters that a shell takes away again and a reader does not see: r^m, r`m)
    let plain: String = cmd.chars().filter(|c| *c != '^').collect();
    let low = plain.to_lowercase();
    for (why, l) in SAYS {
        if l.iter().any(|t| low.contains(t)) {
            return Some((*why).into());
        }
    }
    // (PowerShell calls what comes out of the brackets: & ("a" + "b"). `x && (y)` is something else)
    let bytes = low.as_bytes();
    if (0..bytes.len()).any(|i| bytes[i] == b'&' && (i == 0 || !matches!(bytes[i - 1], b'&' | b'>')) && low[i + 1..].trim_start_matches(' ').starts_with('(')) {
        return Some("it hides what it does".into());
    }
    // (a sign inside a word that a shell takes away: r^m, r`m)
    if cmd.as_bytes().windows(3).any(|w| matches!(w[1], b'^' | b'`') && w[0].is_ascii_alphanumeric() && w[2].is_ascii_alphanumeric()) {
        return Some("it hides what it does".into());
    }
    let all = commands(&plain, 0);
    for c in &all {
        let Some((p, rest)) = called(c) else { continue };
        // (rules.rs reads the words as they stand; a shell puts r"m" and r\m together)
        let whole = c.iter().find(|w| prog(w) == p).map(|w| w.replace('\\', "")).unwrap_or_default();
        if let Some(w) = [p, whole.as_str()].into_iter().filter(|w| !w.is_empty() && !w.contains([':', '/'])).find_map(|w| crate::rules::command_never(w, ctx)) {
            return Some(w);
        }
        for (why, l) in CALLED {
            if l.contains(&p) && !(p == "kill" && own_child(rest, &low)) {
                return Some(format!("{} ({})", why, p));
            }
        }
        // (PowerShell only shows or compares what is in a variable, `if ($LASTEXITCODE -ne 0)`, unless & or a dot stands before it)
        let shown = ps && p.starts_with('$') && !low.match_indices('$').any(|(i, _)| low[..i].trim_end_matches([' ', '"', '\'']).ends_with(['&', '.']));
        // (`. $x` runs what is in it as well, in either shell)
        let dotted = matches!(p, "." | "source") && rest.first().is_none_or(|w| w.contains(['$', '%', '`']));
        if (p.starts_with('$') && !shown) || p.starts_with('%') || dotted {
            return Some("it runs something that only a variable names".into());
        }
        // (alone it goes to the owner's own folder)
        if matches!(p, "cd" | "pushd" | "set-location" | "sl" | "chdir") && rest.iter().all(|w| w.starts_with('-')) {
            return Some(OUT.into());
        }
        if CODERS.contains(&p) && REACHES.iter().any(|w| low.contains(w)) {
            return Some("it goes to the internet".into());
        }
        if BEHIND.iter().any(|(n, l)| *n == p && rest.iter().any(|w| l.contains(&w.as_str()))) || (matches!(p, "gradle" | "gradlew") && rest.iter().any(|w| ["publish", "upload", "install", "uninstall"].iter().any(|v| w.trim_start_matches(':').rsplit(':').next().unwrap_or(w).starts_with(v)))) {
            return Some(format!("it fetches, installs or publishes something ({})", p));
        }
        if VERBS.iter().any(|v| p.starts_with(v)) && !HARMLESS.contains(&p) {
            return Some(format!("it changes something on this PC ({})", p));
        }
    }
    let own = ctx.own_dir();
    if low.contains(['$', '%']) && var_outside(&low, own) {
        return Some(OUT.into());
    }
    let at = if cwd.is_empty() || !within(Path::new(cwd), own) { own.to_path_buf() } else { PathBuf::from(cwd) };
    let moves = all.iter().filter_map(|c| called(c)).any(|(p, _)| matches!(p, "cd" | "chdir" | "pushd" | "popd" | "set-location" | "sl"));
    let mut ws = words(&plain);
    ws.extend(all.iter().flatten().flat_map(|w| w.split(['=', ',', '<', '>']).map(String::from)));
    for w in &ws {
        let up = w.split(['/', '\\']).any(|s| s == "..");
        match place(w, &at) {
            Err(()) => return Some(OUT.into()),
            // (".." means something else once the command has gone to another folder)
            Ok(Some(p)) if (up && moves) || !within(&p, own) => return Some(OUT.into()),
            _ => {}
        }
        if w.split(['/', '\\']).any(|s| s == ".git" || s == ".agents") {
            return Some("it names the .git or .agents folder".into());
        }
        if let Some(k) = crate::egress::secret_name(w) {
            return Some(format!("it names a {}", k));
        }
    }
    abs_paths(&plain).iter().any(|a| !within(Path::new(a.trim_end_matches(['\\', '/'])), own)).then(|| OUT.into())
}

// ---------------------------------------------------------------- each chat's own, and everywhere
impl Shared {
    /// what holds where a chat has none of its own. Anything unreadable = Manual
    pub fn freedom_all(&self) -> Freedom {
        match self.approval_mode().as_str() {
            "auto" => Freedom::Auto,
            "auto-edits" => Freedom::Edits,
            _ => Freedom::Manual,
        }
    }
    /// what a chat is set to: its own, else that of the chat that sent it out, else the one for every chat
    pub fn freedom_of(&self, c: &Core, kind: Option<&LiveKind>, id: &str) -> Freedom {
        fn from(k: &LiveKind) -> Option<String> {
            match k {
                LiveKind::Sub { parent, .. } | LiveKind::Disp { parent, .. } => Some(parent.clone()),
                _ => None,
            }
        }
        let own = |s: &str| if s.is_empty() { None } else { Freedom::of(&c.index["chats"][s]) };
        let (mut got, mut up) = (own(id), kind.and_then(from));
        for _ in 0..4 {
            let (None, Some(s)) = (got, up.take()) else { break };
            got = own(&s);
            up = c.by_sid.get(&s).and_then(|l| c.lives.get(l)).and_then(|l: &Live| from(&l.kind));
        }
        got.unwrap_or_else(|| self.freedom_all())
    }
    /// one answer for every chat. It takes back whatever a chat had of its own that goes further; a chat that is set to ask more
    /// stays as it is
    pub fn freedom_everywhere(self: &Arc<Self>, f: Freedom) -> Value {
        {
            let mut c = self.lock();
            for r in c.index.get_mut("chats").and_then(Value::as_object_mut).into_iter().flat_map(|m| m.values_mut()) {
                if Freedom::of(r).is_some_and(|own| own > f) {
                    if let Some(o) = r.as_object_mut() {
                        o.remove("auto");
                        o.remove("free");
                    }
                }
            }
            self.save_index(&c);
        }
        let v = self.set_settings(Some(match f { Freedom::Manual => "ask", Freedom::Edits => "auto-edits", Freedom::Auto => "auto" }), None);
        self.push_sessions();
        self.freedom_sweep();
        v
    }
    /// cards that wait and that their chat may now do without: they go ahead
    pub fn freedom_sweep(self: &Arc<Self>) -> usize {
        let hits: Vec<(String, String, &'static str)> = {
            let c = self.lock();
            let mut v = vec![];
            for l in c.lives.values().filter(|l| l.remote.is_none() && !l.pending.is_empty()) {
                let id = l.id.clone().unwrap_or_default();
                let f = self.freedom_of(&c, Some(&l.kind), &id);
                for (req, p) in l.pending.iter().filter(|(r, p)| !crate::egress::waits_here(r) && p["held"] != json!(true)) {
                    if let Ok(by) = goes(&self.cfg, &c.projects, &l.kind, &l.cwd, p, f) {
                        v.push((id.clone(), req.clone(), by));
                    }
                }
            }
            v
        };
        hits.into_iter().filter(|(sid, req, by)| self.session_approval_by(sid, req, true, Some(json!({"rule": "mode", "label": by}))).is_ok()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join("od-freedom-test").join(n);
        let _ = std::fs::create_dir_all(d.join("copy"));
        d
    }
    /// what Auto says to a command of a chat in this folder
    fn auto(d: &Path, cmd: &str) -> Result<&'static str, Option<String>> {
        goes(&Config::default(), &Projects::default(), &LiveKind::Plain, &d.to_string_lossy(), &json!({"tool": "bash", "input": {"command": cmd}, "cwd": d.to_string_lossy(), "warn": []}), Freedom::Auto)
    }

    #[test]
    fn auto_lets_work_in_the_folder_go() {
        let d = dir("work");
        let own = d.to_string_lossy().replace('\\', "/");
        let sh = format!("/{}{}", own[..1].to_lowercase(), &own[2..]);
        for cmd in [
            "ls -la", "python build.py --check", "python -m pytest -q tests 2>&1 | tail -20", "cargo build --release && cargo test", "./gradlew assembleDebug --offline", "node make.js > out/log.txt", "mkdir -p a/b && cp x.txt a/b/",
            "for f in *.txt; do echo \"$f\"; done", "echo \"start here, then stop\"", "grep -rn 'kill' src | head", "cd src && make -j4 2>/dev/null", "powershell -NoProfile -File tools\\make.ps1", "dotnet build -c Release", "go test ./...",
            "Get-ChildItem -Recurse | Select-String net", "type src\\a.txt", "sed -n 1,20p a.txt", "cat x/../y.txt", "echo done; exit 0", "New-Item -ItemType Directory out", "set -e; X=5; echo $X", "timeout 20 python run.py",
            "grep -E '\\d+\\s' a.txt", "dir /b /s", "make a && (echo ok)", "grep -rn 'fetch(' src", "python -c \"print({'a': 1}['a'])\"", "cd src; ls", "make 2>&1 (x)",
        ] {
            assert_eq!(auto(&d, cmd), Ok("Auto"), "{}", cmd);
        }
        for cmd in [format!("cd {} && python x.py", own), format!("ls '{}/src'", sh), format!("type \"{}\\a.txt\"", d.display())] {
            assert_eq!(auto(&d, &cmd), Ok("Auto"), "{}", cmd);
        }
    }

    /// each of these must ask in Auto, whatever way it is written
    #[test]
    fn auto_asks_for_the_rest() {
        let d = dir("rest");
        for cmd in [
            // never automatic at all (rules.rs)
            "git push", "git status", "curl https://x.example", "pip install x", "npm test", "del a.txt", "rm -rf build", "cat C:\\Users\\x\\a.txt", "python \\\\pc\\share\\x.py", "",
            // another folder, by another way of writing it
            "cat /c/Users/x/a.txt", "ls /mnt/d/other", "cat /etc/hosts", "cp a.txt ~/a.txt", "ls ~", "type ..\\..\\a.txt", "cat ../other/x", "cd src && cat ../../x", "cp a \"$HOME/x\"", "echo x > %USERPROFILE%\\x", "ls $env:APPDATA", "cat --file=/c/x/y",
            "cat $QD_STATE_DIR/approval.json", "python -c \"open('/c/x/y').read()\"", "cd", "cd && cat a", "Set-Location; ls", "type C:a.txt", "cd /d C:", "ls /", "dir \\", "python -c \"import os; open(os.path.expanduser('x'))\"", "[Environment]::GetFolderPath('Desktop')", "ls '/c/Users/Public'", "type %APPDATA%\\x", "cat ${LOCALAPPDATA}/x", "ls $env:ProgramFiles", "dir %SystemRoot%", "cp a $TEMP/x",
            // programs, Windows, rights
            "taskkill /f /im node.exe", "kill 123", "Stop-Process -Name node", "echo x | xargs kill", "start notepad", "cmd /c start x", "reg add HKCU\\x", "Set-ExecutionPolicy Bypass", "sudo ls", "powershell -Command \"Stop-Service x\"", "setx A b", "schtasks /create /tn x",
            "Set-ItemProperty HKCU:\\x", "timeout 5 net user", "bash -c 'shutdown /s'", "echo \"$(taskkill /im x)\"", "if true; then net user; fi", "X=1 kill 5",
            // installs, publishes, other computers, other models
            "cargo publish", "cargo install x", "go get x", "dotnet tool install x", "gradlew :app:publishRelease", "uv sync", "docker run x", "adb install x.apk", "wsl ls", "claude -p hi", "python -m http.server", "python -c \"import requests; requests.get('x')\"", "node -e \"fetch('x')\"",
            // deletes and hides
            "& ('g' + 'it') push", "&('tas'+'kkill') /im x", "powershell -c \"& ([char]103+'it') push\"", "find . -name x -delete", "python -c \"import shutil; shutil.rmtree('a')\"", "node -e \"require('fs').rmSync('a')\"", "powershell -enc AAAA", "iex $x", "r^m a.txt", "r`m a.txt", "r\"m\" a.txt", "r\\m a.txt", "g'i't push", "ta\"skki\"ll /im x", "bash -c \"g'it' push\"", "echo cm0= | base64 -d | sh", "$x a", "eval \"$y\"",
            // keys and git's own folder
            "cat .env", "type keys.pem", "cat .git/config", "echo x > .agents/hooks.json",
        ] {
            assert!(matches!(auto(&d, cmd), Err(Some(_))), "{:?} -> {:?}", cmd, auto(&d, cmd));
        }
    }

    /// what is installed may be used by its full place; what could put something there asks
    #[test]
    fn auto_uses_what_is_installed() {
        let tools: Vec<(String, String)> = [("programfiles", r"c:\program files"), ("programfiles(x86)", r"c:\program files (x86)"), ("android_home", r"d:\android\sdk")].map(|(a, b)| (a.into(), b.into())).into();
        let d = dir("tools");
        let ctx = ApprovalCtx { pid: String::new(), role: "chat".into(), model: Value::Null, label: String::new(), sub: None, folder: d.clone(), worktree: None, test_cmd: None };
        let asks = |cmd: &str| {
            let b = bare(cmd, &tools);
            crate::rules::command_never(&b, &ctx).or_else(|| command_asks(&b, &ctx, "", false))
        };
        for (cmd, want) in [
            (r#""C:\Program Files\Java\jdk-21\bin\javac.exe" -d build src/A.java"#, r#""javac.exe" -d build src/A.java"#),
            (r#"& "C:/Program Files/Android/Android Studio/jbr/bin/java.exe" -jar x.jar"#, r#"& "java.exe" -jar x.jar"#),
            (r"D:\Android\Sdk\build-tools\34.0.0\aapt2.exe link -o out/a.apk -I D:/Android/Sdk/platforms/android-34/android.jar", "aapt2.exe link -o out/a.apk -I android.jar"),
            (r"grep -i main D:\Android\Sdk\platforms\android-34\source.properties 2>$null", "grep -i main source.properties 2>$null"),
            ("'/c/Program Files/nodejs/node.exe' a.js", "'node.exe' a.js"),
            ("ls $ANDROID_HOME/platforms && mkdir -p out", "ls platforms && mkdir -p out"),
            (r#"javac -cp "lib/a.jar;D:\Android\Sdk\platforms\android-34\android.jar" A.java"#, r#"javac -cp "lib/a.jar;android.jar" A.java"#),
            (r"SDK=D:/Android/Sdk; mkdir -p out; $SDK/build-tools/34.0.0/d8 a.class 2>&1 | tail -3", "SDK=Sdk; mkdir -p out; $SDK/build-tools/34.0.0/d8 a.class 2>&1 | tail -3"),
        ] {
            assert_eq!((bare(cmd, &tools).as_str(), asks(cmd)), (want, None), "{}", cmd);
        }
        for cmd in [
            // something is put there
            r"cp a.jar D:\Android\Sdk\platforms\a.jar", r"echo x > D:\Android\Sdk\x", r#"echo x >> "C:\Program Files\x.txt""#, r"javac -d D:\Android\Sdk\out A.java", r"tool --outdir=D:\Android\Sdk\out", r"cd D:\Android\Sdk && python x.py",
            "S=D:/Android/Sdk; cp a $S/a", "S=D:/Android/Sdk; echo x > $S/a", "echo D:/Android/Sdk/a | xargs -I{} cp x {}", "cp a $ANDROID_HOME/a", r#"bash -c "cp a D:/Android/Sdk/a""#, r"sed -i s/a/b/ D:\Android\Sdk\a",
            r#"python -c "open('D:/Android/Sdk/x','w')""#, r#"[IO.File]::WriteAllText("D:\Android\Sdk\x", "y")"#,
            // another place beside it, or by way of it
            r"D:\Android\Sdk\..\..\Users\x", r#""C:\Program Files\..\Users\x\a.exe""#, r"D:\Android\Sdk2\x.exe", r"D:\Android\x.exe", r#""C:\Program Files\Java\java.exe" -jar C:\Users\x\a.jar"#, r#""D:\Android\Sdk\$x""#,
            r#"bash -c "D:/Android/Sdk/a C:/Users/x/b""#, r"C:\Program Files\Java\java.exe -version",
            // the program itself is looked at as always
            r#""C:\Program Files\Git\bin\git.exe" push"#, r"D:\Android\Sdk\platform-tools\adb.exe install x.apk", r"D:/Android/Sdk/cmdline-tools/latest/bin/sdkmanager.bat --list", r#""C:\Program Files\nodejs\npm.cmd" i"#, r"D:\Android\Sdk\emulator\emulator.exe -avd x",
        ] {
            assert!(asks(cmd).is_some(), "{:?} read as {:?}", cmd, bare(cmd, &tools));
        }
        // from the root of the drive
        let top = d.components().nth(2).map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
        assert!(asks(&format!("type \\{}\\x.txt", top)).is_some() && asks(&format!("python -c \"open('/{}/x')\"", top)).is_some(), "{}", top);
        // a variable that holds a place somewhere else
        assert!(asks("cat $PUBLIC/a.txt").is_some() && asks("type %PUBLIC%\\a.txt").is_some() && asks("echo $PUBLICITY").is_none());
    }

    /// the owner's run of 26 Dec 2026: every build asked, for the line that puts Rust's own folder in front of PATH
    #[test]
    fn auto_reads_a_path_that_only_adds_what_is_installed() {
        let d = dir("path");
        let ctx = ApprovalCtx { pid: String::new(), role: "chat".into(), model: Value::Null, label: String::new(), sub: None, folder: d.clone(), worktree: None, test_cmd: None };
        let env: Vec<(String, String)> = [("USERPROFILE", r"C:\Users\anna"), ("APPDATA", r"C:\Users\anna\AppData\Roaming"), ("LOCALAPPDATA", r"C:\Users\anna\AppData\Local")].map(|(a, b)| (a.into(), b.into())).into();
        let tools: Vec<(String, String)> = OWN_TOOLS.iter().map(|(k, r)| (String::new(), format!("{}{}", env.iter().find(|x| x.0 == *k).unwrap().1, r).to_ascii_lowercase()))
            .chain([("programfiles".into(), r"c:\program files".into()), ("java_home".into(), r"d:\jdk\21".into())]).collect();
        let read = |cmd: &str| bare(&path_set(&homes(cmd, &env), &tools), &tools);
        let asks = |cmd: &str| {
            let b = read(cmd);
            crate::rules::command_never(&b, &ctx).or_else(|| command_asks(&b, &ctx, "", false))
        };
        let here = format!("/{}", d.to_string_lossy().replace(':', "").replace('\\', "/"));
        for cmd in [
            // as the model of that day wrote it, and the other ways to write it
            &format!(r#"export PATH="$(cygpath -u "$USERPROFILE")/.cargo/bin:$PATH" && cd {} && cargo test 2>&1 | tail -35"#, here),
            r#"export PATH="$HOME/.cargo/bin:$PATH" && cargo build --release 2>&1 | tail -3"#, "export PATH=$HOME/.cargo/bin:$PATH; cargo test", "PATH=~/.cargo/bin:$PATH cargo test", r#"export PATH="/c/Users/anna/.cargo/bin:$PATH" && cargo test"#,
            r#"export PATH="$PATH:$USERPROFILE/.cargo/bin:$HOME/go/bin"; go vet"#, r#"$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"; cargo test"#, r#"$env:Path += ";$env:USERPROFILE\.cargo\bin"; cargo test"#,
            r#"$env:Path = "$env:USERPROFILE\.cargo\bin;" + $env:Path; cargo test"#, r#"export PATH="/c/Program Files/nodejs:$PATH" && node a.js"#, r#"export PATH="$JAVA_HOME/bin:$PATH" && javac A.java"#, r#"bash -c "export PATH=$HOME/.cargo/bin:$PATH && cargo test""#,
            // the program by its place
            "~/.cargo/bin/cargo test", r#""$USERPROFILE/.cargo/bin/cargo.exe" build"#, r"& $env:USERPROFILE\.cargo\bin\cargo.exe build", r"%USERPROFILE%\.cargo\bin\cargo.exe build", r#""$LOCALAPPDATA/Programs/Python/Python313/python.exe" a.py"#, r#"ls "$USERPROFILE/.cargo/bin" 2>/dev/null"#,
            // what this very command started may be ended by it
            "./target/release/dino.exe & sleep 5; if kill -0 $! 2>/dev/null; then echo RUNNING; kill $!; fi", "./a.exe & PID=$!; sleep 2; kill -9 $PID",
        ] {
            assert_eq!(asks(cmd), None, "{:?} read as {:?}", cmd, read(cmd));
        }
        // PowerShell's own way with variables
        let ps = |cmd: &str| command_asks(&read(cmd), &ctx, "", true);
        for cmd in ["cargo test; if ($LASTEXITCODE -ne 0) { exit 1 }", "$env:RUST_LOG = \"debug\"; cargo run", "$n = $x + 1; echo $n", "$r = cargo test 2>&1; $r | Select-Object -Last 5", "cargo test; $?"] {
            assert_eq!(ps(cmd), None, "{:?}", cmd);
        }
        for cmd in ["$x = \"a\"; & $x", "$x = \"a\"; . $x", "& \"$x\"", "$p = Start-Process a.exe -PassThru", "$x = cargo install y", "$p = [Diagnostics.Process]::Start(\"a.exe\")", "$p.Kill()", "$x = iex $y"] {
            assert!(ps(cmd).is_some(), "{:?}", cmd);
        }
        for cmd in [
            // another folder in it, or one beside or above such a place
            r#"export PATH="/c/Users/anna/tools:$PATH" && cargo test"#, r#"export PATH="$HOME/.cargo/bin/../../x:$PATH" && y"#, r#"export PATH="$HOME/.cargo/bin2:$PATH" && y"#, r#"export PATH="$HOME/.cargo:$PATH" && y"#, r#"export PATH="$HOME/.cargo/bin:$HOME/x:$PATH" && y"#,
            r#"export PATH="$HOME/.cargo/bin:$(cat x):/c/Users/anna:$PATH" && y"#, r#"$env:PATH = "$env:USERPROFILE\x;$env:PATH"; y"#, r#"export PATH="$X/.cargo/bin:$PATH" && cat $HOME/a"#,
            // the words behind it are looked at as always
            r#"export PATH="$HOME/.cargo/bin:$PATH" && cargo install x"#, r#"export PATH="$HOME/.cargo/bin:$PATH" && git push"#, r#"export PATH="$HOME/.cargo/bin:$PATH" && rm -rf a"#, r#"export PATH="$HOME/.cargo/bin:$PATH" && cat $HOME/a.txt"#, "~/.cargo/bin/cargo install x",
            r#"export PATH="$HOME/.cargo/bin:$PATH" && $X"#, r#"export PATH="$HOME/.cargo/bin:$PATH" && rustup update"#, "PATH=~/.cargo/bin:$PATH taskkill //IM a.exe",
            // something put there, or read beside it
            "cp a.exe ~/.cargo/bin/", r#"echo x > "$HOME/.cargo/bin/a.cmd""#, "cat ~/.cargo/credentials.toml", "ls ~/.ssh", r"type %USERPROFILE%\.cargo\config.toml", "cat ~/.cargo/bin/../credentials.toml",
            // a word with a meaning of its own
            r#"HOME=/c/x; export PATH="$HOME/.cargo/bin:$PATH" && y"#, r#"JAVA_HOME=/c/x; export PATH="$JAVA_HOME/bin:$PATH" && y"#, r#"export PATH="$JAVA_HOME/../x:$PATH" && y"#, r#"export PATH="$JAVA_HOMES/bin:$PATH" && y"#, r#"export USERPROFILE=/c/x; "$USERPROFILE/.cargo/bin/y""#,
            // other programs than its own child
            "x=a; . $x", "source \"$X\"", ". `cat x`", "kill 1234", "kill -9 -1 $!", "kill -- -1", "a & kill $! 77", "PID=$(cat x); kill $PID", "PID=$!; PID=4; kill $PID", "kill $PID", "kill", "a & taskkill //PID $!",
        ] {
            assert!(asks(cmd).is_some(), "{:?} read as {:?}", cmd, read(cmd));
        }
        assert_eq!(homes("cargo build --profile=release; ~/.cargo/bin/x; a~/.cargo/bin", &env), r"cargo build --profile=release; C:\Users\anna/.cargo/bin/x; a~/.cargo/bin");
        // (somebody who gave HOME another place)
        let moved: Vec<_> = env.iter().cloned().chain([("HOME".to_string(), r"D:\else".to_string())]).collect();
        assert_eq!(homes("$HOME/.cargo/bin/x $USERPROFILE/.cargo/bin/x", &moved), r"$HOME/.cargo/bin/x C:\Users\anna/.cargo/bin/x");
    }

    #[test]
    fn each_step_adds_to_the_one_before() {
        let d = dir("steps");
        let (g, p) = (Config::default(), Projects::default());
        let say = |tool: &str, f: Freedom| goes(&g, &p, &LiveKind::Plain, &d.to_string_lossy(), &json!({"tool": tool, "input": {"path": "a.txt", "command": "ls"}, "cwd": d.to_string_lossy(), "warn": []}), f).is_ok();
        assert_eq!([Freedom::Manual, Freedom::Edits, Freedom::Auto].map(|f| (say("write", f), say("edit", f), say("bash", f), say("research", f), say("mystery", f))),
            [(false, false, false, false, false), (true, true, false, false, false), (true, true, true, false, false)]);
        // a warning, a research chat, a chat with no folder: always a card
        let warned = json!({"tool": "bash", "input": {"command": "ls"}, "cwd": d.to_string_lossy(), "warn": ["mentions a key"]});
        assert!(goes(&g, &p, &LiveKind::Plain, &d.to_string_lossy(), &warned, Freedom::Auto).is_err());
        let fine = json!({"tool": "bash", "input": {"command": "ls"}, "cwd": "", "warn": []});
        assert!(goes(&g, &p, &LiveKind::Research, "", &fine, Freedom::Auto).is_err() && goes(&g, &p, &LiveKind::Plain, "", &fine, Freedom::Auto).is_err());
        // words: an answer from before, one nobody knows
        assert_eq!([json!({}), json!({"auto": true}), json!({"auto": false}), json!({"free": "auto", "auto": true}), json!({"free": "everything", "auto": true})].map(|v| Freedom::of(&v)), [None, Some(Freedom::Edits), Some(Freedom::Manual), Some(Freedom::Auto), Some(Freedom::Manual)]);
    }

    /// not in a folder that stays on this PC, nor in one that holds everything; and no chat changes Vabrik's own files by itself
    #[test]
    fn auto_is_not_everywhere() {
        let base = dir("places");
        let mk = |n: &str| { let p = base.join(n); let _ = std::fs::create_dir_all(&p); p };
        let (locked, work, desk) = (mk("locked/programs"), mk("work"), mk("desk"));
        let g = Config { local_only_roots: vec![locked.clone()], root: desk.join("app"), state_dir: desk.join("app/state"), sessions_dir: desk.join("app/sessions"), agent_dir: desk.join("app/agent"), ..Default::default() };
        let _ = std::fs::create_dir_all(&g.state_dir);
        let p = Projects::default();
        let ls = |d: &Path, f: Freedom| goes(&g, &p, &LiveKind::Plain, &d.to_string_lossy(), &json!({"tool": "bash", "input": {"command": "ls"}, "cwd": d.to_string_lossy(), "warn": []}), f);
        assert_eq!(ls(&work, Freedom::Auto), Ok("Auto"));
        for no in [locked.as_path(), &locked.join("one"), &base.join("locked"), &desk, &desk.join("app"), Path::new("C:\\"), Path::new("C:\\Windows"), Path::new("C:\\Windows\\System32"), Path::new("C:\\Users"), Path::new(r"\\pc\share\x")] {
            assert!(no_auto(&g, no).is_some() && ls(no, Freedom::Auto).is_err(), "{}", no.display());
        }
        let edit = |f: &str| goes(&g, &p, &LiveKind::Plain, &desk.to_string_lossy(), &json!({"tool": "write", "input": {"path": f}, "cwd": desk.to_string_lossy(), "warn": []}), Freedom::Edits);
        assert!(edit("notes.txt").is_ok() && edit("app/state/approval.json").is_err() && edit("app/sessions/index.json").is_err() && edit("app/agent/extensions/x.ts").is_err());
    }
}
