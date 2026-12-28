// Move to another PC (owner: no account; "save one settings file on the old PC and load it on the new one"). One readable
// JSON file with the owner's own choices: the look, the Updates page's choices, how the voice sounds, team templates, the
// owner's playbooks, and which local models were in use (names only: nothing is downloaded).
//
// Never in the file, and never taken from one: keys, passwords, tokens, sign-ins, the relay, pairings, this PC's name,
// projects, chats, folders, the private-folder list, approval rules, policies, and anything that runs a command.
//
// A file can come from a stranger, so reading one is strict (check):
//   - a size limit; only the parts, kinds and ranges written here. Anything else is left out and named;
//   - a text that names a folder, file or address, holds a command or hides characters: the whole team or playbook with it
//     is left out. Something that looks like a secret: the whole file is refused;
//   - a playbook goes through playbooks::normalize, a role through the same checks as one made here; no role comes in with
//     the right to run commands, no playbook with rules, policies, a test command or a merge queue that applies by itself;
//   - nothing here is replaced: a team or playbook whose name is taken comes in as "name (2)";
//   - reading changes nothing. What the owner was shown is what "Use these" takes (and it is checked again).
// Finding commands and paths in a sentence is a matter of signs, not proof: the owner can read every text before using it.
use crate::cards::name_ok;
use crate::core::Shared;
use crate::playbooks::{normalize, MODEL_PROVIDERS};
use crate::projects::{one_line, role_name_ok, CLOUD_PROVIDERS, PERMS};
use crate::ui::look;
use crate::util::*;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const FORMAT: &str = "vabrik-settings";
/// files written while it was called Open Desk are read too
pub const OLD_FORMAT: &str = "open-desk-settings";
pub const VERSION: u64 = 1;
const STEM: &str = "Vabrik settings";
const ABOUT: &str = "Vabrik settings, to load on another PC (Setup page, Move to another PC). It holds no passwords, keys, sign-ins, projects, chats or folders, and nothing in it can run a command.";
const MAX_FILE: u64 = 2 << 20;
const MAX_ITEMS: usize = 100;
const KEYS: [&str; 10] = ["format", "version", "about", "saved", "look", "updates", "voice", "templates", "playbooks", "models"];
/// not in here: which engine, because that is the graphics card's business
const UPDATES: [&str; 11] = ["check", "autoEngine", "autoCli", "autoMine", "autoNew", "anyLicence", "pictures", "when", "awayMinutes", "monthlyGb", "maxFileGb"];
const ROLE: [&str; 7] = ["name", "model", "maxCopies", "permission", "thinking", "job", "remembers"];
const PLAYBOOK: [&str; 11] = ["name", "description", "architect", "dispatcher", "boundary", "roster", "contracts", "queueMode", "notesRefs", "flow", "notes"];
/// how the voice sounds and reads. Not in here: whether it is on, hands-free, the microphone, kept audio, the graphics card
const VOICE_NUM: [(&str, f64, f64); 5] = [("speed", 0.8, 1.3), ("pitch", -3.0, 3.0), ("metal", 0.0, 1.5), ("human", 0.0, 1.0), ("clarity", 0.0, 1.0)];
const VOICE_ON: [&str; 3] = ["effects", "review", "speak"];
const VOICE_WORDS: [&str; 2] = ["respell", "replace"];

// ---------------------------------------------------------------- texts
/// a character that does not show or turns the text round: it could hide something from the owner
fn hidden(c: char) -> bool {
    (c.is_control() && c != '\n') || matches!(c, '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e01ef}')
}
/// the words of a text without the marks around them, and whether a sentence goes on after each
fn words(s: &str) -> Vec<(&str, bool)> {
    s.split_whitespace()
        .map(|w| {
            let t = w.trim_matches(|c: char| "\"'`()[]{}<>,;:!?".contains(c)).trim_end_matches('.');
            (t, w.ends_with(t))
        })
        .filter(|w| !w.0.is_empty())
        .collect()
}
fn names_path(s: &str) -> bool {
    if s.contains('\\') || s.contains("://") {
        return true;
    }
    let c: Vec<char> = s.chars().collect();
    // a drive (C:/), a variable (%TEMP%, $HOME)
    let drive = (1..c.len()).any(|i| c[i] == ':' && c[i - 1].is_ascii_alphabetic() && (i == 1 || !c[i - 2].is_alphanumeric()) && c.get(i + 1) == Some(&'/'));
    let var = c.windows(2).any(|w| w[0] == '$' && (w[1].is_ascii_alphabetic() || w[1] == '{' || w[1] == '_'))
        || s.match_indices('%').any(|(i, _)| s[i + 1..].find('%').is_some_and(|e| e > 1 && s[i + 1..i + 1 + e].chars().all(|c| c.is_ascii_alphanumeric() || c == '_')));
    const TOP: [&str; 16] = ["src", "docs", "test", "tests", "lib", "bin", "etc", "home", "usr", "var", "tmp", "users", "windows", "dist", "target", "assets"];
    drive || var || words(s).iter().any(|(w, _)| {
        // "and/or", "read/write" are words; "/etc", "src/ui", "docs/", "a/b.txt" are places
        let Some((_, last)) = w.rsplit_once('/') else { return false };
        let file = last.rsplit_once('.').is_some_and(|(a, e)| !a.is_empty() && (1..=5).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric()) && e.chars().any(|c| c.is_ascii_alphabetic()));
        w.len() > 1 && (w.starts_with(['/', '.', '~']) || last.is_empty() || file || TOP.contains(&w.split('/').next().unwrap_or("").to_lowercase().as_str()))
    })
}
fn names_command(s: &str) -> bool {
    /// programs that only ever run or fetch something
    const ALONE: [&str; 13] = ["iex", "iwr", "irm", "invoke-expression", "invoke-webrequest", "start-process", "rundll32", "regsvr32", "mshta", "certutil", "bitsadmin", "schtasks", "wmic"];
    const SHELLS: [&str; 26] = ["powershell", "pwsh", "cmd", "bash", "sh", "zsh", "wsl", "sudo", "curl", "wget", "ssh", "scp", "nc", "python", "python3", "py", "node", "deno", "bun", "perl", "ruby", "rm", "del", "rmdir", "chmod", "msiexec"];
    const TOOLS: [&str; 19] = ["git", "gh", "npm", "npx", "pnpm", "yarn", "pip", "pip3", "uv", "uvx", "cargo", "rustup", "docker", "podman", "winget", "choco", "scoop", "dotnet", "kubectl"];
    const SUBS: [&str; 24] = ["install", "add", "run", "exec", "test", "build", "push", "pull", "commit", "clone", "fetch", "checkout", "reset", "rebase", "merge", "stash", "clean", "publish", "start", "create", "delete", "remove", "uninstall", "upgrade"];
    const RUNS: [&str; 9] = [".exe", ".bat", ".cmd", ".ps1", ".vbs", ".msi", ".scr", ".hta", ".lnk"];
    /// the sign-in window Vabrik's own starter playbook speaks of
    const OURS: [&str; 2] = ["claude-signin.cmd", "codex-signin.cmd"];
    let low = s.to_lowercase();
    if ["&&", "||", "$(", ">>", "| sh", "| bash"].iter().any(|x| low.contains(x)) {
        return true;
    }
    // `like this`
    if low.split('`').skip(1).step_by(2).any(|x| x.trim().contains(char::is_whitespace)) {
        return true;
    }
    let arg = |n: &str| (n.starts_with('-') && n.len() > 1) || (n.contains(['/', '.', '*', '=', '$']) && n.chars().any(|c| !c.is_ascii_digit() && c != '.'));
    let ws = words(&low);
    ws.iter().enumerate().any(|(i, (w, on))| {
        let next = ws.get(i + 1).filter(|_| *on).map(|n| n.0);
        ALONE.contains(w)
            || (!OURS.contains(w) && RUNS.iter().any(|e| w.len() > e.len() && w.ends_with(e)))
            || next.is_some_and(|n| ((SHELLS.contains(w) || TOOLS.contains(w)) && arg(n)) || (TOOLS.contains(w) && SUBS.contains(&n)))
    })
}
/// a secret by the same rules as every send to a cloud model, or a relay's setup line. `name`: the name of a model or its
/// file, where many different characters mean nothing
fn secret(s: &str, name: bool) -> bool {
    s.to_lowercase().contains("odrelay") || crate::egress::scan_text(s, crate::egress::ENTROPY_DEFAULT).iter().any(|h| !name || h.rule != "high-entropy")
}
/// why a text does not travel; None: it is plain words
fn unfit(s: &str, name: bool) -> Option<&'static str> {
    if s.chars().any(hidden) {
        Some("has characters that do not show")
    } else if secret(s, name) {
        Some("looks like a secret")
    } else if names_path(s) {
        Some("names a folder, a file or an address")
    } else if names_command(s) {
        Some("holds a command")
    } else {
        None
    }
}
/// something from the file as it may be shown
fn shown(s: &str) -> String {
    let t = one_line(&s.chars().filter(|c| !hidden(*c)).collect::<String>(), 40);
    if t.is_empty() { "?".into() } else { t }
}

/// what was left out, for the owner to read (a file with thousands of odd parts does not fill the window)
#[derive(Default)]
struct Left(Vec<String>);
impl Left {
    fn add(&mut self, s: impl Into<String>) {
        match self.0.len() {
            0..40 => self.0.push(s.into()),
            40 => self.0.push("More of the same.".into()),
            _ => {}
        }
    }
    /// parts that do not belong in a settings file
    fn others(&mut self, v: &Value, keys: &[&str], what: &str) {
        for (k, x) in v.as_object().into_iter().flatten() {
            let empty = match x {
                Value::Null => true,
                Value::Array(a) => a.is_empty(),
                Value::Object(o) => o.is_empty(),
                Value::String(s) => s.is_empty(),
                _ => false,
            };
            if !empty && !keys.contains(&k.as_str()) {
                self.add(format!("{}\"{}\" is nothing a settings file brings.", what, shown(k)));
            }
        }
    }
}

// ---------------------------------------------------------------- reading: only what belongs there
type Checked<T> = Result<T, String>;

/// v[key] as plain words of at most `max` characters; missing = empty
fn text(v: &Value, key: &str, max: usize) -> Checked<String> {
    match &v[key] {
        Value::Null => Ok(String::new()),
        Value::String(s) => plain(s, key, max),
        _ => Err(format!("its {} is not text", key)),
    }
}
fn plain(s: &str, what: &str, max: usize) -> Checked<String> {
    if s.chars().count() > max {
        return Err(format!("the text in \"{}\" is too long", what));
    }
    match unfit(s, false) {
        Some(why) => Err(format!("the text in \"{}\" {}", what, why)),
        None => Ok(s.trim().to_string()),
    }
}
/// v[key] as a list of at most `max`; missing = empty
fn items<'a>(v: &'a Value, key: &str, max: usize) -> Checked<&'a [Value]> {
    match &v[key] {
        Value::Null => Ok(&[]),
        Value::Array(a) if a.len() > max => Err(format!("its {} has more than {} entries", key, max)),
        Value::Array(a) => Ok(a),
        _ => Err(format!("its {} is not a list", key)),
    }
}
fn texts(v: &Value, key: &str, most: usize, max: usize) -> Checked<Vec<String>> {
    items(v, key, most)?.iter().map(|x| Ok(one_line(&plain(x.as_str().ok_or(format!("its {} is not a list of texts", key))?, key, max)?, max))).collect()
}
fn level(v: &Value) -> Checked<&str> {
    let l = str_of(v, "thinking");
    let ok = v["thinking"].is_null() || (v["thinking"].is_string() && (l.is_empty() || crate::cards::LEVELS.contains(&l) || crate::claude::LEVELS.contains(&l)));
    if ok { Ok(l) } else { Err("it has a thinking level Vabrik does not know".into()) }
}
fn model_id(s: &str) -> bool {
    s.len() <= 80 && name_ok(s)
}
fn model_in(v: &Value) -> Checked<Value> {
    if !v.is_object() || !MODEL_PROVIDERS.contains(&str_of(v, "provider")) || !model_id(str_of(v, "id")) {
        return Err("it names a model in a way Vabrik does not know".into());
    }
    let mut m = json!({"provider": v["provider"], "id": v["id"]});
    let w = texts(v, "match", 6, 40)?;
    if !w.is_empty() {
        m["match"] = json!(w);
    }
    let l = level(v)?;
    if !l.is_empty() {
        m["thinking"] = json!(l);
    }
    crate::playbooks::model_ref(&m, "it")
}
/// a roster. The right to run commands never comes from a file: such a role may change files, no more
fn roster_in(v: &Value, what: &str, left: &mut Left) -> Checked<Vec<Value>> {
    let mut out: Vec<Value> = vec![];
    for r in items(v, "roster", 32)? {
        let name = text(r, "name", 40)?;
        if !role_name_ok(&name) || out.iter().any(|x| str_of(x, "name").eq_ignore_ascii_case(&name)) {
            return Err("a role has no usable name, or two have the same".into());
        }
        let copies = match &r["maxCopies"] {
            Value::Null => 1,
            n => n.as_u64().filter(|n| (1..=16).contains(n)).ok_or("a role's copies are not a number from 1 to 16")?,
        };
        let mut perm = match &r["permission"] {
            Value::Null => "read",
            p => p.as_str().filter(|p| PERMS.contains(p)).ok_or("a role's permission is not read, write or run")?,
        };
        if perm == "run" {
            perm = "write";
            left.add(format!("{}: \"{}\" comes without the right to run commands. Give it on the project's Team tab.", what, name));
        }
        left.others(r, &ROLE, &format!("{}, role \"{}\": ", what, name));
        out.push(crate::keeps::with(r, json!({"name": name, "model": model_in(&r["model"])?, "maxCopies": copies, "permission": perm, "thinking": level(r)?, "job": one_line(&text(r, "job", 300)?, 300)})));
    }
    Ok(out)
}
fn template_in(v: &Value, left: &mut Left) -> Checked<Value> {
    let name = one_line(&text(v, "name", 60)?, 60);
    if name.is_empty() {
        return Err("it has no name".into());
    }
    let what = format!("Team template \"{}\"", name);
    let roster = roster_in(v, &what, left)?;
    if roster.is_empty() {
        return Err("it has no roles".into());
    }
    left.others(v, &["name", "roster"], &format!("{}: ", what));
    Ok(json!({"name": name, "roster": roster}))
}
/// a playbook from a file as playbooks.rs keeps one
fn whole(p: &Value) -> Checked<Value> {
    let mut f = json!({"format": crate::playbooks::FORMAT, "version": crate::playbooks::VERSION});
    for (k, v) in obj(p) {
        f[k] = v;
    }
    let (pb, notes) = normalize(&f)?;
    if notes.is_empty() { Ok(pb) } else { Err(notes.join("; ")) }
}
fn playbook_in(v: &Value, left: &mut Left) -> Checked<Value> {
    let name = one_line(&text(v, "name", 60)?, 60);
    if name.is_empty() {
        return Err("it has no name".into());
    }
    let what = format!("Playbook \"{}\"", name);
    let b = &v["boundary"];
    let mode = match &b["mode"] {
        Value::Null => "local-only",
        m => m.as_str().filter(|m| ["local-only", "cloud-ok"].contains(m)).ok_or("it does not say where its work may go")?,
    };
    let provs = texts(b, "providers", 8, 20)?;
    if provs.iter().any(|p| !CLOUD_PROVIDERS.contains(&p.as_str())) {
        return Err("it names a cloud service Vabrik does not know".into());
    }
    let mut contracts = Map::new();
    match &v["contracts"] {
        Value::Null => {}
        Value::Object(o) if o.len() <= 32 => {
            for (role, c) in o {
                if !role_name_ok(role) || !c.is_object() {
                    return Err("a contract is for no usable role".into());
                }
                contracts.insert(role.to_lowercase(), json!({"done": text(c, "done", 3000)?, "parts": texts(c, "parts", 12, 60)?}));
            }
        }
        _ => return Err("its contracts are not readable".into()),
    }
    let refs = items(v, "notesRefs", 40)?;
    if refs.iter().any(|r| !r.as_str().and_then(|r| r.split_once('/')).is_some_and(|(p, id)| MODEL_PROVIDERS.contains(&p) && model_id(id))) {
        return Err("it points to a note in a way Vabrik does not know".into());
    }
    match &v["queueMode"] {
        Value::Null => {}
        Value::String(s) if s == "click" => {}
        Value::String(s) if s == "auto" => left.add(format!("{}: finished work waits for your click here, whatever it was before.", what)),
        _ => return Err("its merge queue is not readable".into()),
    }
    let p = json!({
        "name": name, "description": one_line(&text(v, "description", 600)?, 600), "architect": model_in(&v["architect"])?,
        "dispatcher": if v["dispatcher"].is_null() { Value::Null } else { model_in(&v["dispatcher"])? },
        "boundary": {"mode": mode, "providers": if mode == "cloud-ok" { provs } else { vec![] }},
        "roster": roster_in(v, &what, left)?, "contracts": contracts, "queueMode": "click", "notesRefs": refs,
        "flow": texts(v, "flow", 20, 300)?, "notes": text(v, "notes", 2000)?,
    });
    for (k, t) in [("rules", "approval rules"), ("policies", "policies"), ("tests", "a test command"), ("holdoutCmd", "a command for hidden checks")] {
        if !v[k].is_null() && v[k] != json!([]) && v[k] != json!({}) {
            left.add(format!("{}: {} never come from a file. Set them on this PC.", what, t));
        }
    }
    let known: Vec<&str> = PLAYBOOK.iter().copied().chain(["rules", "policies", "tests", "holdoutCmd"]).collect();
    left.others(v, &known, &format!("{}: ", what));
    whole(&p)?;
    Ok(p)
}
/// what the file says about a local model: facts to read, nothing that is looked up or fetched
fn model_fact_in(v: &Value) -> Checked<Value> {
    let label = str_of(v, "label");
    if label.trim().is_empty() || label.chars().count() > 80 || unfit(label, true).is_some() {
        return Err("it has no usable name".into());
    }
    let mut m = json!({"label": label.trim()});
    for (k, ok) in [("card", model_id as fn(&str) -> bool), ("file", file_ok), ("repo", repo_ok)] {
        match &v[k] {
            Value::Null if k == "repo" => {}
            Value::String(s) if ok(s) => m[k] = json!(s),
            _ => return Err(format!("its {} is not usable", k)),
        }
    }
    for k in ["roles", "usedAs"] {
        let l = texts(v, k, 32, 40)?;
        if !l.iter().all(|x| role_name_ok(x)) {
            return Err("its roles are not usable".into());
        }
        m[k] = json!(l);
    }
    Ok(m)
}
/// a model file's name, never with a folder
fn file_ok(s: &str) -> bool {
    s.len() <= 200 && s.to_lowercase().ends_with(".gguf") && !s.starts_with(['.', ' ', '-']) && !s.contains("..") && s.chars().all(|c| c.is_ascii_alphanumeric() || " ._+()-".contains(c))
}
/// publisher/name on Hugging Face
fn repo_ok(s: &str) -> bool {
    s.len() <= 160 && !s.contains("..") && s.split('/').count() == 2 && s.split('/').all(name_ok)
}
/// "heard = meant" lines; a line that is anything else is left out
fn lines_in(s: &str, what: &str, left: &mut Left) -> String {
    let ok = |l: &&str| l.split_once('=').is_some_and(|(a, b)| [a, b].iter().all(|x| !x.trim().is_empty() && x.chars().count() <= 60)) && unfit(l, false).is_none();
    let all: Vec<&str> = s.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let good: Vec<&str> = all.iter().copied().filter(ok).take(200).collect();
    if good.len() < all.len() {
        left.add(format!("Voice: {} of the lines in \"{}\".", all.len() - good.len(), what));
    }
    good.join("\n")
}
fn voice_in(v: &Value, left: &mut Left) -> Value {
    let mut o = json!({});
    let mut bad = |k: &str| left.add(format!("Voice: \"{}\" is not a value it can have.", k));
    match &v["voice"] {
        // (one that is not on this PC: it picks the best one it has)
        Value::String(s) if s.len() <= 60 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':') => o["voice"] = json!(s),
        Value::Null => {}
        _ => bad("voice"),
    }
    match v["style"].as_str() {
        Some(s) if crate::voice::Style::ALL.iter().any(|x| x.1 == s) => o["style"] = json!(s),
        None if v["style"].is_null() => {}
        _ => bad("style"),
    }
    for (k, lo, hi) in VOICE_NUM {
        match v[k].as_f64() {
            Some(x) if (lo..=hi).contains(&x) => o[k] = v[k].clone(),
            None if v[k].is_null() => {}
            _ => bad(k),
        }
    }
    match v["silence_ms"].as_u64() {
        Some(x) if (400..=1600).contains(&x) => o["silence_ms"] = json!(x),
        None if v["silence_ms"].is_null() => {}
        _ => bad("silence_ms"),
    }
    for k in VOICE_ON {
        match &v[k] {
            Value::Bool(b) => o[k] = json!(b),
            Value::Null => {}
            _ => bad(k),
        }
    }
    for k in VOICE_WORDS {
        match &v[k] {
            Value::String(s) => o[k] = json!(lines_in(s, k, left)),
            Value::Null => {}
            _ => left.add(format!("Voice: \"{}\" is not a value it can have.", k)),
        }
    }
    let known: Vec<&str> = VOICE_NUM.iter().map(|x| x.0).chain(VOICE_ON).chain(VOICE_WORDS).chain(["style", "silence_ms"]).collect();
    left.others(v, &known, "Voice: ");
    o
}
fn updates_in(v: &Value, left: &mut Left) -> Value {
    let mut o = json!({});
    for k in UPDATES.into_iter().filter(|k| !v[*k].is_null()) {
        // a number outside its limits is left out, not bent into them
        if crate::updates::norm_setting(k, &v[k]).is_ok_and(|n| n == v[k]) {
            o[k] = v[k].clone();
        } else {
            left.add(format!("Updates: \"{}\" is not a value it can have.", k));
        }
    }
    left.others(v, &UPDATES, "Updates: ");
    o
}
/// where something in the file looks like a secret, names of parts included
fn secret_at(v: &Value, at: &str, name: bool) -> Option<String> {
    match v {
        Value::String(s) => secret(s, name).then(|| at.to_string()),
        Value::Array(a) => a.iter().find_map(|x| secret_at(x, at, name)),
        Value::Object(o) => o.iter().find_map(|(k, x)| {
            if secret(k, false) {
                return Some("the name of a part".into());
            }
            secret_at(x, &format!("\"{}\"", shown(k)), matches!(k.as_str(), "repo" | "file" | "id" | "card" | "label" | "notesRefs"))
        }),
        _ => None,
    }
}

/// the settings in a file, only what may come from one, and what was left out. Checking its own answer again changes nothing
pub fn check(v: &Value) -> Result<(Value, Vec<String>), String> {
    if !v.is_object() || (v["format"] != json!(FORMAT) && v["format"] != json!(OLD_FORMAT)) {
        return Err("This is not a Vabrik settings file.".into());
    }
    match v["version"].as_u64() {
        Some(VERSION) => {}
        Some(n) if n > VERSION => return Err("This file is from a newer Vabrik. Update Vabrik on this PC first.".into()),
        _ => return Err("This is not a Vabrik settings file.".into()),
    }
    if let Some(at) = secret_at(v, "the file", false) {
        return Err(format!("Not loaded: {} holds something that looks like a password or a key. A settings file from Vabrik never does.", at));
    }
    let mut left = Left::default();
    let mut out = json!({"format": FORMAT, "version": VERSION});
    if let Some(d) = v["saved"].as_str().filter(|d| d.len() == 10 && d.chars().all(|c| c.is_ascii_digit() || c == '-')) {
        out["saved"] = json!(d);
    }
    match &v["look"] {
        Value::Null => {}
        l => match look::checked(l) {
            Ok(l) => out["look"] = l,
            Err(e) => left.add(format!("Look: {}.", e)),
        },
    }
    for (k, read) in [("updates", updates_in as fn(&Value, &mut Left) -> Value), ("voice", voice_in)] {
        match &v[k] {
            Value::Null => {}
            Value::Object(_) => out[k] = read(&v[k], &mut left),
            _ => left.add(format!("\"{}\" is not readable.", k)),
        }
        if out[k] == json!({}) || out[k].is_null() {
            out.as_object_mut().unwrap().shift_remove(k);
        }
    }
    for (k, what, read) in [("templates", "Team template", template_in as fn(&Value, &mut Left) -> Checked<Value>), ("playbooks", "Playbook", playbook_in), ("models", "Model", |v, _| model_fact_in(v))] {
        let l = match items(v, k, MAX_ITEMS) {
            Ok(l) => l,
            Err(_) => {
                left.add(format!("\"{}\" is not a list of at most {}.", k, MAX_ITEMS));
                continue;
            }
        };
        let mut good = vec![];
        for x in l {
            // what is said about an item that is then left out would only confuse
            let mut own = Left::default();
            match read(x, &mut own) {
                Ok(i) => {
                    good.push(i);
                    own.0.into_iter().for_each(|s| left.add(s));
                }
                Err(e) => left.add(format!("{} \"{}\": {}.", what, shown(if k == "models" { str_of(x, "label") } else { str_of(x, "name") }), e)),
            }
        }
        if !good.is_empty() {
            out[k] = json!(good);
        }
    }
    left.others(v, &KEYS, "");
    Ok((out, left.0))
}

// ---------------------------------------------------------------- writing: what this PC has, without what stays here
struct Out {
    /// this PC's name: a text with it in stays here
    pc: String,
    left: Left,
}
impl Out {
    fn new() -> Out {
        Out { pc: std::env::var("COMPUTERNAME").unwrap_or_default().to_lowercase(), left: Left::default() }
    }
    /// a text that may travel, else nothing (and the owner is told)
    fn text(&mut self, s: &str, max: usize, what: &str) -> String {
        let t: String = s.replace('\t', " ").chars().filter(|c| !hidden(*c)).take(max).collect::<String>().trim().to_string();
        let pc = self.pc.chars().count() > 3 && t.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| w == self.pc);
        match unfit(&t, false).or(pc.then_some("has this PC's name in it")) {
            Some(why) => {
                self.left.add(format!("{} {}.", what, why));
                String::new()
            }
            None => t,
        }
    }
    fn model(&self, m: &Value) -> Option<Value> {
        let mut o = json!({"provider": m["provider"], "id": m["id"]});
        let w: Vec<&str> = m["match"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s| s.chars().count() <= 40 && unfit(s, false).is_none()).take(6).collect();
        if !w.is_empty() {
            o["match"] = json!(w);
        }
        if level(m).is_ok_and(|l| !l.is_empty()) {
            o["thinking"] = m["thinking"].clone();
        }
        model_in(&o).ok()
    }
    fn roster(&mut self, l: &Value, what: &str) -> Vec<Value> {
        let mut out: Vec<Value> = vec![];
        for r in l.as_array().into_iter().flatten().take(32) {
            let name = self.text(str_of(r, "name"), 40, &format!("{}: a role's name", what));
            if !role_name_ok(&name) || out.iter().any(|x| str_of(x, "name").eq_ignore_ascii_case(&name)) {
                continue;
            }
            // a model on another of the owner's PCs is named by its pairing, which stays here
            let Some(m) = self.model(&r["model"]) else {
                self.left.add(format!("{}: \"{}\", because its model runs on another of your PCs or is not known.", what, name));
                continue;
            };
            let job = self.text(&one_line(str_of(r, "job"), 300), 300, &format!("{}: what \"{}\" does", what, name));
            out.push(crate::keeps::with(r, json!({"name": name, "model": m, "maxCopies": r["maxCopies"].as_u64().unwrap_or(1).clamp(1, 16), "permission": if PERMS.contains(&str_of(r, "permission")) { str_of(r, "permission") } else { "read" },
                "thinking": level(r).unwrap_or(""), "job": job})));
        }
        out
    }
    fn template(&mut self, t: &Value) -> Option<Value> {
        let name = self.text(&one_line(str_of(t, "name"), 60), 60, "A team template's name");
        if name.is_empty() {
            return None;
        }
        let roster = self.roster(&t["roster"], &format!("Team template \"{}\"", name));
        if roster.is_empty() {
            self.left.add(format!("Team template \"{}\": none of its roles can move.", name));
            return None;
        }
        Some(json!({"name": name, "roster": roster}))
    }
    fn playbook(&mut self, p: &Value) -> Option<Value> {
        let name = self.text(&one_line(str_of(p, "name"), 60), 60, "A playbook's name");
        if name.is_empty() {
            return None;
        }
        let what = format!("Playbook \"{}\"", name);
        let Some(architect) = self.model(&p["architect"]) else {
            self.left.add(format!("{}: its architect is not a model that can move.", what));
            return None;
        };
        let mut contracts = Map::new();
        for (role, c) in obj(&p["contracts"]).iter().filter(|(r, _)| role_name_ok(r) && unfit(r, false).is_none()) {
            let parts: Vec<String> = c["parts"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|s| self.text(s, 60, &format!("{}: a part of the \"{}\" report", what, role))).filter(|s| !s.is_empty()).take(12).collect();
            contracts.insert(role.clone(), json!({"done": self.text(str_of(c, "done"), 3000, &format!("{}: when \"{}\" is done", what, role)), "parts": parts}));
        }
        let flow: Vec<String> = p["flow"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate().map(|(i, s)| self.text(s, 300, &format!("{}: step {}", what, i + 1))).filter(|s| !s.is_empty()).take(20).collect();
        let refs: Vec<&str> = p["notesRefs"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|r| r.split_once('/').is_some_and(|(p, id)| MODEL_PROVIDERS.contains(&p) && model_id(id))).take(40).collect();
        // its rules, policies and commands stay here, and so does the name of the project it was made from
        Some(json!({
            "name": name, "description": self.text(str_of(p, "description"), 600, &format!("{}: its description", what)), "architect": architect,
            "dispatcher": self.model(&p["dispatcher"]), "boundary": {"mode": p["boundary"]["mode"], "providers": p["boundary"]["providers"]},
            "roster": self.roster(&p["roster"], &what), "contracts": contracts, "queueMode": "click", "notesRefs": refs,
            "flow": flow, "notes": self.text(str_of(p, "notes"), 2000, &format!("{}: the text of its notes", what)),
        }))
    }
}
/// the same thing under any name
fn bare(v: &Value) -> Value {
    let mut b = v.clone();
    b.as_object_mut().map(|o| o.shift_remove("name"));
    b
}
/// how a file would bring something this PC has: two are the same when these are
fn as_moved(v: &Value, playbook: bool) -> Option<Value> {
    let (mut o, mut l) = (Out { pc: String::new(), left: Left::default() }, Left::default());
    let x = if playbook { playbook_in(&o.playbook(v)?, &mut l) } else { template_in(&o.template(v)?, &mut l) };
    x.ok()
}
/// the name itself when it is free, else "name (2)", "name (3)", ...
fn free_name(name: &str, taken: &[String]) -> String {
    let used = |n: &str| taken.iter().any(|t| t.to_lowercase() == n.to_lowercase());
    let mut n = name.to_string();
    let mut k = 2;
    while used(&n) {
        let end = format!(" ({})", k);
        n = format!("{}{}", name.chars().take(60 - end.len()).collect::<String>().trim_end(), end);
        k += 1;
    }
    n
}
/// `here` is `name`, or what free_name made of it on an earlier load
fn came_as(here: &str, name: &str) -> bool {
    here == name || here.rsplit_once(" (").is_some_and(|(b, k)| k.strip_suffix(')').is_some_and(|k| k.parse::<u32>().is_ok()) && (b == name || (name.starts_with(b) && name.chars().count() + k.len() + 2 > 60)))
}
/// each new item with the name it gets here; one that is here already, under its name or as "name (2)", has none
fn arrivals(new: &Value, here: &[Value], playbook: bool, mut taken: Vec<String>) -> Vec<(Value, Option<String>)> {
    taken.extend(here.iter().map(|h| str_of(h, "name").to_string()));
    let mut have: Vec<(String, Value)> = here.iter().filter_map(|h| Some((str_of(h, "name").to_string(), bare(&as_moved(h, playbook)?)))).collect();
    let mut out = vec![];
    for x in new.as_array().into_iter().flatten() {
        let (name, b) = (str_of(x, "name"), bare(x));
        if have.iter().any(|(n, h)| came_as(n, name) && *h == b) {
            out.push((x.clone(), None));
            continue;
        }
        let n = free_name(name, &taken);
        taken.push(n.clone());
        have.push((n.clone(), b));
        out.push((x.clone(), Some(n)));
    }
    out
}

// ---------------------------------------------------------------- in plain words
fn updates_words(u: &Value) -> String {
    let mut l = vec![];
    if let Some(on) = u["check"].as_bool() {
        l.push(if on { "looks for updates by itself".to_string() } else { "does nothing by itself".into() });
    }
    let what: Vec<&str> = [("autoEngine", "the engine"), ("autoCli", "Claude Code and Pi"), ("autoMine", "model files"), ("autoNew", "new models to try"), ("pictures", "the picture parts of models")].into_iter().filter(|(k, _)| u[*k] == json!(true)).map(|x| x.1).collect();
    if !what.is_empty() {
        l.push(format!("may fetch {}", what.join(", ")));
    }
    match str_of(u, "when") {
        "away" => l.push(format!("tests when you have been away for {} minutes", u["awayMinutes"].as_u64().unwrap_or(20))),
        "always" => l.push("tests whenever the graphics card is free".into()),
        "ask" => l.push("tests only when you say so".into()),
        _ => {}
    }
    if let Some(n) = u["monthlyGb"].as_u64() {
        l.push(format!("downloads at most {} GB a month", n));
    }
    if let Some(n) = u["maxFileGb"].as_u64() {
        l.push(format!("no model over {} GB", n));
    }
    sentence(&l.join(", "))
}
fn voice_words(v: &Value) -> String {
    let mut l = vec![];
    match str_of(v, "voice") {
        "robot" => l.push(format!("the {} robot voice", str_of(v, "style"))),
        s => l.extend(s.split_once(':').map(|(_, n)| format!("the voice {}", n.split_once('_').map_or(n, |x| x.1)))),
    }
    if let Some(x) = v["speed"].as_f64() {
        l.push(format!("speed {:.2}", x));
    }
    if let Some(x) = v["pitch"].as_f64().filter(|x| *x != 0.0) {
        l.push(format!("pitch {:+.1}", x));
    }
    if let Some(b) = v["speak"].as_bool() {
        l.push(if b { "reads replies aloud".into() } else { "does not read replies aloud".into() });
    }
    let n = VOICE_WORDS.iter().map(|k| str_of(v, k).lines().count()).sum::<usize>();
    if n > 0 {
        l.push(format!("{} line{} in its word lists", n, if n == 1 { "" } else { "s" }));
    }
    sentence(&l.join(", "))
}
fn sentence(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// every text a model would read, so the owner can read it first
fn told(v: &Value) -> String {
    let mut l = vec![str_of(v, "description").to_string()];
    for r in v["roster"].as_array().into_iter().flatten().filter(|r| !str_of(r, "job").is_empty()) {
        l.push(format!("{}: {}", str_of(r, "name"), str_of(r, "job")));
    }
    for (k, c) in obj(&v["contracts"]) {
        let parts: Vec<String> = c["parts"].as_array().into_iter().flatten().map(js_string).collect();
        l.push(format!("{} is done when: {}{}", k, str_of(&c, "done"), if parts.is_empty() { String::new() } else { format!("\nIts report: {}", parts.join(", ")) }));
    }
    for (i, s) in v["flow"].as_array().into_iter().flatten().enumerate() {
        l.push(format!("Step {}: {}", i + 1, js_string(s)));
    }
    l.push(str_of(v, "notes").to_string());
    l.retain(|s| !s.is_empty());
    l.join("\n")
}

/// the owner's Documents folder, wherever Windows keeps it. Tests have their own
fn documents(cfg: &Config) -> Result<PathBuf, String> {
    if cfg.test_mode {
        return Ok(cfg.state_dir.join("documents"));
    }
    known(&windows_sys::Win32::UI::Shell::FOLDERID_Documents).ok_or("Windows does not say where your Documents folder is.".into())
}
/// ... and their Downloads
pub fn downloads() -> Option<PathBuf> {
    known(&windows_sys::Win32::UI::Shell::FOLDERID_Downloads)
}
fn known(what: &windows_sys::core::GUID) -> Option<PathBuf> {
    #[link(name = "ole32", kind = "raw-dylib")]
    unsafe extern "system" {
        fn CoTaskMemFree(p: *const std::ffi::c_void);
    }
    let mut p: *mut u16 = std::ptr::null_mut();
    let r = unsafe { windows_sys::Win32::UI::Shell::SHGetKnownFolderPath(what, 0, std::ptr::null_mut(), &mut p) };
    let d = (r == 0 && !p.is_null()).then(|| unsafe {
        let n = (0..).take_while(|i| *p.add(*i) != 0).count();
        PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
    });
    unsafe { CoTaskMemFree(p.cast()) };
    d.filter(|d| d.is_absolute())
}
/// a new file in `dir`, made here and now, so that nothing that is there is ever written over
fn new_file(dir: &Path, stem: &str) -> Result<PathBuf, String> {
    let bad = |e: std::io::Error| format!("Could not save in {}: {}", dir.display(), e);
    std::fs::create_dir_all(dir).map_err(bad)?;
    for k in 1..1000 {
        let p = dir.join(if k == 1 { format!("{}.json", stem) } else { format!("{} ({}).json", stem, k) });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(bad(e)),
        }
    }
    Err(format!("{} is full of settings files from today. Delete some first.", dir.display()))
}
/// the name of the file a card's model is in
fn file_of(card: &Value) -> Option<String> {
    card["server"]["model"].as_str().map(basename).filter(|f| !f.is_empty())
}

impl Shared {
    /// this PC's own templates (the setup makes its team anew on every PC)
    fn own_templates(&self) -> Vec<Value> {
        self.templates_list().into_iter().filter(|t| str_of(t, "name") != crate::updates::TEAM).collect()
    }
    fn own_playbooks(&self) -> Vec<Value> {
        self.playbooks_list().into_iter().filter(|p| p["error"].is_null()).map(|p| p["playbook"].clone()).collect()
    }
    fn own_cards(&self) -> Vec<Value> {
        crate::cards::load_cards(&self.cfg.cards, self.cfg.test_mode).into_iter().filter(|c| c["valid"] == json!(true)).collect()
    }

    /// what goes into the file, and what had to stay here
    pub fn settings_value(&self) -> (Value, Vec<String>) {
        let mut o = Out::new();
        let (y, m, d) = local_day(now_ms());
        let mut v = json!({"format": FORMAT, "version": VERSION, "about": ABOUT, "saved": format!("{:04}-{:02}-{:02}", y, m, d), "look": look::saved(&self.cfg.state_dir)});
        let u = self.updates_settings();
        v["updates"] = UPDATES.iter().map(|k| (k.to_string(), u[*k].clone())).collect::<Map<_, _>>().into();
        // a voice number as it is shown, not as the computer rounds it
        let s = serde_json::to_value(crate::voice::Settings::load(&self.cfg.state_dir)).unwrap_or_default();
        // (a voice the owner made stays on this PC: its recording is not in this file)
        let who = Some(str_of(&s, "voice")).filter(|v| !v.starts_with("mine:")).unwrap_or("");
        let mut w = json!({"voice": who, "style": s["style"], "silence_ms": s["silence_ms"].as_u64().unwrap_or(700).clamp(400, 1600)});
        for (k, lo, hi) in VOICE_NUM {
            w[k] = json!((s[k].as_f64().unwrap_or(lo).clamp(lo, hi) * 100.0).round() / 100.0);
        }
        for k in VOICE_ON {
            w[k] = s[k].clone();
        }
        for k in VOICE_WORDS {
            w[k] = json!(lines_in(str_of(&s, k), k, &mut o.left));
        }
        v["voice"] = w;

        let templates: Vec<Value> = self.own_templates().iter().take(MAX_ITEMS).filter_map(|t| o.template(t)).collect();
        let all = self.own_playbooks();
        let playbooks: Vec<Value> = all.iter().filter(|p| !crate::playbooks::is_starter(p)).take(MAX_ITEMS).filter_map(|p| o.playbook(p)).collect();

        // which model did what: from the teams above, and from projects only under a role name one of those teams has too
        let mut used: HashMap<String, BTreeSet<String>> = HashMap::new();
        let mut names: BTreeSet<String> = BTreeSet::new();
        {
            let mut seen = |role: &str, m: &Value| {
                if m["provider"] == json!("local") {
                    used.entry(str_of(m, "id").into()).or_default().insert(role.to_string());
                }
            };
            for t in templates.iter().chain(&all) {
                for r in t["roster"].as_array().into_iter().flatten().filter(|r| role_name_ok(str_of(r, "name")) && unfit(str_of(r, "name"), false).is_none()) {
                    names.insert(str_of(r, "name").to_lowercase());
                }
            }
            for t in templates.iter().chain(&playbooks).chain(self.lock().projects.recs.values()) {
                for r in t["roster"].as_array().into_iter().flatten().filter(|r| names.contains(&str_of(r, "name").to_lowercase())) {
                    seen(&str_of(r, "name").to_lowercase(), &r["model"]);
                }
                seen("architect", crate::notes::arch_of(t));
                seen("dispatcher", &t["dispatcher"]);
            }
        }
        let st = read_json(&self.cfg.state_dir.join("updates").join("state.json")).unwrap_or(json!({}));
        let mut models = vec![];
        for c in self.own_cards().iter().take(MAX_ITEMS) {
            let Some(f) = file_of(c) else { continue };
            let at = str_of(&c["server"], "model").replace('/', "\\");
            let find = st["finds"].as_object().into_iter().flatten().find(|(_, x)| str_of(x, "model") == at).map(|x| x.0.as_str());
            let repo = st["origin"][&at]["repo"].as_str().or(st["mine"][&at]["repo"].as_str()).or(find).filter(|r| repo_ok(r));
            let roles: Vec<&str> = c["roles"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|r| role_name_ok(r) && unfit(r, false).is_none()).take(32).collect();
            let mut m = json!({"label": one_line(str_of(c, "label"), 80), "card": c["id"], "file": f, "roles": roles, "usedAs": used.get(str_of(c, "id")).into_iter().flatten().take(32).collect::<Vec<_>>()});
            if let Some(r) = repo {
                m["repo"] = json!(r);
            }
            match model_fact_in(&m) {
                Ok(m) => models.push(m),
                Err(e) => o.left.add(format!("Model \"{}\": {}.", shown(str_of(c, "label")), e)),
            }
        }
        for (k, l) in [("templates", templates), ("playbooks", playbooks), ("models", models)] {
            v[k] = json!(l);
        }
        (v, o.left.0)
    }

    /// Save settings file: a new file in Documents
    pub fn settings_file_save(&self) -> Result<Value, String> {
        let (v, left) = self.settings_value();
        // read as the other PC will: a file that would not load is not made
        check(&v).map_err(|e| format!("The file was not made. {}", e))?;
        if serde_json::to_string_pretty(&v).map(|s| s.len() as u64).unwrap_or(u64::MAX) > MAX_FILE {
            return Err("There is too much for one file: remove some playbooks first.".into());
        }
        let p = new_file(&documents(&self.cfg)?, &format!("{} {}", STEM, str_of(&v, "saved")))?;
        if let Err(e) = crate::store::write_json(&p, &v) {
            let _ = std::fs::remove_file(&p);
            return Err(format!("Could not save {}: {}", p.display(), e));
        }
        Ok(json!({"path": p.to_string_lossy(), "left": left}))
    }
    /// the newest settings file in Documents, to start from
    pub fn settings_file_find(&self) -> Result<Value, String> {
        let l = std::fs::read_dir(documents(&self.cfg)?).map_err(|e| e.to_string())?;
        let f = l.flatten().filter(|e| { let n = e.file_name().to_string_lossy().to_lowercase(); n.starts_with(&STEM.to_lowercase()) && n.ends_with(".json") }).max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
        Ok(json!({"path": f.map(|f| f.path().to_string_lossy().into_owned())}))
    }
    /// Show in Explorer
    pub fn settings_file_show(&self, path: &str) -> Result<Value, String> {
        use std::os::windows::process::CommandExt;
        if !self.cfg.test_mode {
            let (exe, arg) = crate::projects::reveal_cmdline(Path::new(path));
            std::process::Command::new(exe).raw_arg(arg).spawn().map_err(|e| e.to_string())?;
        }
        Ok(Value::Null)
    }

    /// what is in a file, for the owner to look at. Nothing changes
    pub fn settings_file_read(&self, path: &str) -> Result<Value, String> {
        let p = PathBuf::from(path.trim().trim_matches('"'));
        if !p.is_absolute() {
            return Err("Give the whole path of the file, like D:\\Vabrik settings.json.".into());
        }
        if !std::fs::metadata(&p).is_ok_and(|m| m.is_file()) {
            return Err(format!("There is no file {}.", p.display()));
        }
        let mut b = vec![];
        std::fs::File::open(&p).and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut b)).map_err(|e| format!("Could not read it: {}", e))?;
        if b.len() as u64 > MAX_FILE {
            return Err(format!("That file is over {} MB: not a settings file.", MAX_FILE >> 20));
        }
        let v: Value = std::str::from_utf8(&b).ok().and_then(|s| serde_json::from_str(s.trim_start_matches('\u{feff}')).ok()).ok_or("This is not a Vabrik settings file.")?;
        let (mut plan, left) = check(&v)?;
        self.settings_refit(&mut plan);
        Ok(self.settings_shown(plan, left))
    }
    /// a team made for a model that is here under another name uses that one
    fn settings_refit(&self, plan: &mut Value) {
        let cards = self.own_cards();
        let files: HashMap<String, String> = plan["models"].as_array().into_iter().flatten().map(|m| (str_of(m, "card").to_string(), str_of(m, "file").to_lowercase())).collect();
        let fix = |m: &mut Value| {
            let id = str_of(m, "id");
            if m["provider"] != json!("local") || cards.iter().any(|c| str_of(c, "id") == id) {
                return;
            }
            if let Some(c) = files.get(id).and_then(|f| cards.iter().find(|c| file_of(c).is_some_and(|x| x.to_lowercase() == *f))) {
                m["id"] = c["id"].clone();
            }
        };
        for k in ["templates", "playbooks"] {
            for x in plan.get_mut(k).and_then(Value::as_array_mut).into_iter().flatten() {
                for w in ["architect", "dispatcher"] {
                    if x[w].is_object() {
                        fix(&mut x[w]);
                    }
                }
                x["roster"].as_array_mut().into_iter().flatten().for_each(|r| fix(&mut r["model"]));
            }
        }
    }
    fn arrivals_of(&self, plan: &Value, playbook: bool) -> Vec<(Value, Option<String>)> {
        if playbook {
            arrivals(&plan["playbooks"], &self.own_playbooks(), true, vec![])
        } else {
            // the setup's own team keeps its name on every PC
            arrivals(&plan["templates"], &self.templates_list(), false, vec![crate::updates::TEAM.into()])
        }
    }
    /// the voice settings with those of the file in them; the owner's word lists here only grow
    fn settings_voice(&self, new: &Value) -> (Value, bool) {
        let cur = serde_json::to_value(crate::voice::Settings::load(&self.cfg.state_dir)).unwrap_or_default();
        let mut v = cur.clone();
        for (k, x) in obj(new) {
            if VOICE_WORDS.contains(&k.as_str()) {
                let mut l: Vec<String> = str_of(&cur, &k).lines().map(String::from).collect();
                let left = |s: &str| s.split('=').next().unwrap_or("").trim().to_lowercase();
                for n in js_string(&x).lines() {
                    if !l.iter().any(|h| left(h) == left(n)) {
                        l.push(n.to_string());
                    }
                }
                let joined = l.join("\n");
                if joined.trim() != str_of(&cur, &k).trim() {
                    v[k] = json!(joined);
                }
            } else if !x.as_f64().zip(cur[k.as_str()].as_f64()).is_some_and(|(a, b)| (a - b).abs() < 0.006) {
                v[k] = x;
            }
        }
        let same = v == cur;
        (v, same)
    }
    /// a checked file in plain words, with the file itself as "plan"
    fn settings_shown(&self, plan: Value, left: Vec<String>) -> Value {
        let labels: BTreeMap<String, String> = self.labels().into_iter().collect();
        let known: HashMap<&str, &str> = plan["models"].as_array().into_iter().flatten().map(|m| (str_of(m, "card"), str_of(m, "label"))).collect();
        let cards = self.own_cards();
        let label = |m: &Value| {
            let id = str_of(m, "id");
            labels.get(&format!("{}/{}", str_of(m, "provider"), id)).cloned().or(known.get(id).map(|s| s.to_string())).unwrap_or(id.to_string())
        };
        let mut set = vec![];
        if plan["look"].is_object() {
            set.push(json!({"what": "Look", "line": look::words(&plan["look"]), "same": look::saved(&self.cfg.state_dir) == plan["look"]}));
        }
        if plan["updates"].is_object() {
            let cur = self.updates_settings();
            set.push(json!({"what": "Updates", "line": updates_words(&plan["updates"]), "same": obj(&plan["updates"]).iter().all(|(k, x)| cur[k.as_str()] == *x)}));
        }
        if plan["voice"].is_object() {
            let l: Vec<&str> = VOICE_WORDS.iter().map(|k| str_of(&plan["voice"], k)).filter(|s| !s.is_empty()).collect();
            set.push(json!({"what": "Voice", "line": voice_words(&plan["voice"]), "same": self.settings_voice(&plan["voice"]).1, "told": l.join("\n")}));
        }
        let mut teams = vec![];
        for playbook in [false, true] {
            for (x, name) in self.arrivals_of(&plan, playbook) {
                let mut needs: BTreeSet<String> = BTreeSet::new();
                let mut say = |m: &Value| {
                    if m["provider"] == json!("local") && !cards.iter().any(|c| c["id"] == m["id"]) {
                        needs.insert(label(m));
                    }
                    label(m)
                };
                let mut l = vec![];
                for w in ["architect", "dispatcher"] {
                    if x[w].is_object() {
                        l.push(format!("{}: {}", w, say(&x[w])));
                    }
                }
                for r in x["roster"].as_array().into_iter().flatten() {
                    l.push(format!("{}: {}, {}", str_of(r, "name"), say(&r["model"]), if r["permission"] == json!("write") { "may change files" } else { "reads only" }));
                }
                let to: Vec<&str> = x["boundary"]["providers"].as_array().into_iter().flatten().filter_map(Value::as_str).map(crate::projects::provider_name).collect();
                let goes = if !playbook {
                    String::new()
                } else if to.is_empty() {
                    "A project set up from it stays on this PC.".into()
                } else {
                    format!("A project set up from it may send its files to {}.", to.join(" and "))
                };
                teams.push(json!({"kind": if playbook { "Playbook" } else { "Team template" }, "name": x["name"], "as": name, "line": sentence(&l.join("; ")), "goes": goes, "needs": needs, "told": told(&x)}));
            }
        }
        let models: Vec<Value> = plan["models"].as_array().into_iter().flatten()
            .map(|m| {
                let mut m = m.clone();
                m["here"] = json!(cards.iter().any(|c| file_of(c).is_some_and(|f| f.eq_ignore_ascii_case(str_of(&m, "file")))));
                m
            })
            .collect();
        let new = set.iter().any(|s| s["same"] != json!(true)) || teams.iter().any(|t| t["as"].is_string());
        json!({"saved": plan["saved"], "settings": set, "teams": teams, "models": models, "left": left, "new": new, "plan": plan})
    }

    /// Use these: what the owner was shown (settings_file_read's "plan"), checked once more
    pub fn settings_file_use(self: &Arc<Self>, plan: &Value) -> Result<Value, String> {
        let (plan, _) = check(plan)?;
        let (mut did, mut bad): (Vec<String>, Vec<String>) = (vec![], vec![]);
        let mut done = |what: String, r: Result<(), String>| match r {
            Ok(()) => did.push(what),
            Err(e) => bad.push(format!("{}: {}", what, e)),
        };
        let sd = &self.cfg.state_dir;
        if plan["look"].is_object() && look::saved(sd) != plan["look"] {
            done("the look".into(), look::put(sd, &plan["look"]));
            self.look_changed();
        }
        if plan["updates"].is_object() {
            match self.updates_take(&plan["updates"]) {
                Ok(0) => {}
                r => done("the Updates choices".into(), r.map(|_| ())),
            }
        }
        if plan["voice"].is_object() {
            let (v, same) = self.settings_voice(&plan["voice"]);
            if !same {
                let ok = serde_json::from_value::<crate::voice::Settings>(v.clone()).map_err(|e| e.to_string());
                done("the voice".into(), ok.and_then(|_| std::fs::create_dir_all(sd.join("voice")).and_then(|_| crate::store::write_json(&sd.join("voice").join("settings.json"), &v)).map_err(|e| e.to_string())));
            }
        }
        for (x, name) in self.arrivals_of(&plan, false) {
            if let Some(n) = name {
                let r = self.template_save(&n, x["roster"].as_array().map(|a| a.as_slice()).unwrap_or(&[]));
                done(format!("the team template \"{}\"", n), r.map(|_| ()));
            }
        }
        for (x, name) in self.arrivals_of(&plan, true) {
            if let Some(n) = name {
                let r = whole(&x).and_then(|mut p| {
                    p["name"] = json!(n);
                    p["saved"] = json!(now_ms());
                    self.playbook_put(&p)
                });
                done(format!("the playbook \"{}\"", n), r.map(|_| ()));
            }
        }
        if did.is_empty() && !bad.is_empty() {
            return Err(bad.join("\n"));
        }
        Ok(json!({"did": did, "bad": bad}))
    }
}

#[cfg(test)]
#[path = "move_pc_test.rs"]
mod tests;
