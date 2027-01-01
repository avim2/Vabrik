// Playbooks. A project's setup saved as one JSON file in
// state\playbooks\ (owner-editable; desk\playbooks\README.md documents the format and is copied there): architect and
// dispatcher, data boundary, roster with models and permissions, role contracts, approval rules, policies, the test
// command, the hidden-checks command template, the merge-queue mode, references to the owner's model notes and the flow
// the architect follows. Three starter playbooks are written once (later deletions by the owner stick).
// Two promises, enforced here and tested:
//   - a playbook never carries secrets: only the fields above are read or written (everything else in a file is ignored),
//     saving leaves out any text the egress secrets scan flags, import and export refuse a file with such a text;
//   - applying never loosens a locked folder: under a local-only root the project stays local-only, cloud roles are left
//     out (a cloud architect becomes local), no policy is turned on, no command / single-file rule is added and the merge
//     queue stays on owner click. Every skip and substitution is reported to the owner.
use crate::core::Shared;
use crate::projects::{one_line, CLOUD_PROVIDERS, PERMS};
use crate::util::*;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const FORMAT: &str = "vabrik-playbook";
/// files written while it was called Open Desk are read too
pub const OLD_FORMAT: &str = "open-desk-playbook";
pub const VERSION: u64 = 1;
const README: &str = include_str!("../playbooks/README.md");
const STARTERS: [(&str, &str); 3] = [
    ("local-only.json", include_str!("../playbooks/local-only.json")),
    ("claude-local.json", include_str!("../playbooks/claude-local.json")),
    ("mixed-cloud.json", include_str!("../playbooks/mixed-cloud.json")),
];
const SEEDED: &str = ".seeded";
const MAX_FILE: u64 = 256 * 1024;
/// the only fields a playbook has (anything else in a file is ignored and named on import)
pub const FIELDS: [&str; 22] = [
    "format", "version", "name", "description", "architect", "dispatcher", "boundary", "roster", "contracts", "rules", "policies", "tests", "holdoutCmd", "queueMode", "judging", "testing", "notesRefs", "flow", "notes", "saved", "from", "withheld",
];
pub(crate) const MODEL_PROVIDERS: [&str; 6] = ["local", "claude", "gemini", "codex", "devin", "service"];

pub fn dir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("playbooks")
}

/// a file name from a playbook name: lower case letters and digits, '-' between words
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s: String = s.trim_end_matches('-').chars().take(60).collect();
    let s = s.trim_end_matches('-').to_string();
    if s.is_empty() { "playbook".into() } else { s }
}

// ---------------------------------------------------------------- normalising (pure)
pub(crate) fn model_ref(v: &Value, what: &str) -> Result<Value, String> {
    if !v.is_object() {
        return Err(format!("{}: a model is {{\"provider\", \"id\"}}", what));
    }
    let p = str_of(v, "provider").trim().to_lowercase();
    if p == "node" {
        return Err(format!("{}: its model is on another PC, and a playbook does not take that with it", what));
    }
    if !MODEL_PROVIDERS.contains(&p.as_str()) {
        return Err(format!("{}: provider must be local, claude, gemini or codex", what));
    }
    let id = one_line(str_of(v, "id"), 80);
    if id.is_empty() {
        return Err(format!("{}: the model has no id", what));
    }
    // (a file from before Gemini's effort had its own place)
    let (id, old) = if p == "gemini" { crate::gemini::parts(&id) } else { (id.as_str(), None) };
    let mut m = json!({"provider": p, "id": id});
    let words: Vec<String> = v["match"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| one_line(s, 40)).filter(|s| !s.is_empty()).take(6).collect()).unwrap_or_default();
    if !words.is_empty() {
        m["match"] = json!(words);
    }
    let th = old.map(String::from).unwrap_or(one_line(str_of(v, "thinking"), 20));
    if !th.is_empty() {
        m["thinking"] = json!(th);
    }
    Ok(m)
}

/// a relative path inside the project folder (an edit-file rule's file): no drive, no root, no ".."
fn rel_path_ok(p: &str) -> bool {
    let p = p.trim();
    let b = p.as_bytes();
    !p.is_empty() && !p.starts_with('\\') && !p.starts_with('/') && !(b.len() >= 2 && b[1] == b':') && !p.split(['\\', '/']).any(|s| s == "..") && !p.contains('%') && !p.contains('~')
}

/// a playbook as Vabrik keeps it: known fields only, each checked. Returns the playbook and notes on what was left
/// out (unknown fields, roles or rules that are not valid). A file without a name or the format marker is refused.
pub fn normalize(v: &Value) -> Result<(Value, Vec<String>), String> {
    if !v.is_object() {
        return Err("A playbook file is one JSON object.".into());
    }
    if v["format"] != json!(FORMAT) && v["format"] != json!(OLD_FORMAT) {
        return Err(format!("This is not a Vabrik playbook (\"format\" must be \"{}\").", FORMAT));
    }
    if v["version"].as_u64().unwrap_or(0) != VERSION {
        return Err(format!("Playbook version {} is not known to this Vabrik (it reads version {}).", v["version"], VERSION));
    }
    let mut notes: Vec<String> = vec![];
    for k in v.as_object().unwrap().keys() {
        if !FIELDS.contains(&k.as_str()) {
            notes.push(format!("field \"{}\" ignored", one_line(k, 40)));
        }
    }
    let name = one_line(str_of(v, "name"), 60);
    if name.is_empty() {
        return Err("The playbook has no name.".into());
    }
    let architect = model_ref(&v["architect"], "architect")?;
    let dispatcher = if v["dispatcher"].is_object() {
        match model_ref(&v["dispatcher"], "dispatcher") {
            Ok(m) => m,
            Err(e) => {
                notes.push(format!("{} (no dispatcher)", e));
                Value::Null
            }
        }
    } else {
        Value::Null
    };
    let bmode = if v["boundary"]["mode"] == json!("cloud-ok") { "cloud-ok" } else { "local-only" };
    let provs: Vec<Value> = if bmode == "cloud-ok" {
        v["boundary"]["providers"].as_array().map(|a| a.iter().filter(|p| p.as_str().map(|s| CLOUD_PROVIDERS.contains(&s)).unwrap_or(false)).cloned().collect()).unwrap_or_default()
    } else {
        vec![]
    };
    let mut roster: Vec<Value> = vec![];
    for (i, r) in v["roster"].as_array().cloned().unwrap_or_default().iter().enumerate().take(32) {
        let rn = one_line(str_of(r, "name"), 40);
        if rn.is_empty() {
            notes.push(format!("role {} has no name (left out)", i + 1));
            continue;
        }
        if roster.iter().any(|x| str_of(x, "name").eq_ignore_ascii_case(&rn)) {
            notes.push(format!("role \"{}\" is listed twice (second left out)", rn));
            continue;
        }
        let m = match model_ref(&r["model"], &format!("role \"{}\"", rn)) {
            Ok(m) => m,
            Err(e) => {
                notes.push(format!("{} (left out)", e));
                continue;
            }
        };
        let perm = if PERMS.contains(&str_of(r, "permission")) { str_of(r, "permission") } else { "read" };
        let mut to = crate::keeps::with(r, json!({"name": rn, "model": m, "maxCopies": r["maxCopies"].as_u64().unwrap_or(1).clamp(1, 16), "permission": perm,
            "thinking": one_line(str_of(r, "thinking"), 20), "job": one_line(str_of(r, "job"), 300)}));
        if let Some(h) = crate::subagents::of_role(r) {
            match model_ref(h, &format!("the subagents of \"{}\"", rn)) {
                Ok(m) => to["helpers"] = m,
                Err(e) => notes.push(format!("{} (left out)", e)),
            }
        }
        roster.push(to);
    }
    let mut contracts = Map::new();
    if let Some(o) = v["contracts"].as_object() {
        for (role, c) in o.iter().take(32) {
            let parts: Vec<String> = c["parts"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| one_line(s, 60)).filter(|s| !s.is_empty()).take(12).collect()).unwrap_or_default();
            let done: String = str_of(c, "done").trim().chars().take(3000).collect();
            contracts.insert(one_line(role, 40).to_lowercase(), json!({"done": done, "parts": parts}));
        }
    }
    let mut rules: Vec<Value> = vec![];
    for r in v["rules"].as_array().cloned().unwrap_or_default().iter().take(50) {
        let kind = str_of(r, "kind");
        let role = { let x = one_line(str_of(r, "role"), 40); if x.is_empty() { "*".to_string() } else { x } };
        let mut out = json!({"role": role, "kind": kind});
        match kind {
            "edit-own-worktree" | "test-command" => {
                if r["default"] == json!(true) {
                    out["default"] = json!(true);
                }
            }
            "command" => {
                let c = str_of(r, "command").trim().to_string();
                if c.is_empty() || c.contains('\n') || c.chars().count() > 1000 {
                    notes.push("a command rule without one command line (left out)".into());
                    continue;
                }
                out["command"] = json!(c);
            }
            "edit-file" => {
                // (a playbook may come from the other system)
                let p = crate::os::native(&str_of(r, "path").trim().replace('\\', "/"));
                if !rel_path_ok(&p) {
                    notes.push(format!("edit-file rule \"{}\": the path must be relative to the project folder (left out)", one_line(&p, 80)));
                    continue;
                }
                out["path"] = json!(p);
            }
            k => {
                notes.push(format!("rule kind \"{}\" unknown (left out)", one_line(k, 30)));
                continue;
            }
        }
        rules.push(out);
    }
    let mut policies = Map::new();
    if let Some(o) = v["policies"].as_object() {
        for (k, x) in o {
            match crate::policies::norm_value(k, x) {
                Ok(n) => {
                    policies.insert(k.clone(), n);
                }
                Err(e) => notes.push(format!("policy: {} (left out)", e)),
            }
        }
    }
    let tests = match v["tests"].as_object() {
        Some(t) => {
            let c = t.get("cmd").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            if c.is_empty() {
                Value::Null
            } else if c.contains('\n') || c.contains('\r') || c.chars().count() > 1000 {
                notes.push("tests.cmd is not one line of at most 1000 characters (left out)".into());
                Value::Null
            } else {
                let to = t.get("timeoutS").and_then(|x| x.as_u64()).unwrap_or(crate::testrun::DEFAULT_TIMEOUT_S).clamp(5, crate::testrun::MAX_TIMEOUT_S);
                json!({"cmd": c, "timeoutS": to})
            }
        }
        None => Value::Null,
    };
    let hc = str_of(v, "holdoutCmd").trim().to_string();
    let holdout = if hc.is_empty() {
        Value::Null
    } else if hc.contains('\n') || !hc.contains("{checks_file}") {
        notes.push("holdoutCmd must be one line with {checks_file} (left out)".into());
        Value::Null
    } else {
        json!(hc)
    };
    let qm = str_of(v, "queueMode");
    let queue = if crate::mqueue::MODES.contains(&qm) { json!(qm) } else { Value::Null };
    let refs: Vec<Value> = v["notesRefs"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| one_line(s, 120)).filter(|s| s.contains('/')).take(40).map(Value::from).collect()).unwrap_or_default();
    let flow: Vec<Value> = v["flow"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| one_line(s, 300)).filter(|s| !s.is_empty()).take(20).map(Value::from).collect()).unwrap_or_default();
    let withheld: Vec<Value> = v["withheld"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| one_line(s, 80)).take(40).map(Value::from).collect()).unwrap_or_default();
    let mut pb = json!({
        "format": FORMAT, "version": VERSION, "name": name, "description": one_line(str_of(v, "description"), 600),
        "architect": architect, "dispatcher": dispatcher, "boundary": if v["boundary"]["reach"] == json!("my-pcs") { json!({"mode": bmode, "providers": provs, "reach": "my-pcs"}) } else { json!({"mode": bmode, "providers": provs}) },
        "roster": roster, "contracts": contracts, "rules": rules, "policies": policies, "tests": tests, "holdoutCmd": holdout,
        "queueMode": queue, "notesRefs": refs, "flow": flow, "notes": str_of(v, "notes").trim().chars().take(2000).collect::<String>(),
    });
    // (only "off" is said: judging is what a team with a judge does)
    if v["judging"] == json!("off") {
        pb["judging"] = json!("off");
    }
    if v["testing"] == json!("off") {
        pb["testing"] = json!("off");
    }
    if v["saved"].is_u64() {
        pb["saved"] = v["saved"].clone();
    }
    if v["from"].is_string() {
        pb["from"] = json!(one_line(str_of(v, "from"), 80));
    }
    if !withheld.is_empty() {
        pb["withheld"] = json!(withheld);
    }
    Ok((pb, notes))
}

/// one of the starters, as it was written (the owner's own playbooks are the others)
pub(crate) fn is_starter(pb: &Value) -> bool {
    STARTERS.iter().any(|(_, t)| serde_json::from_str::<Value>(t).ok().and_then(|v| normalize(&v).ok()).is_some_and(|(s, _)| s == *pb))
}

/// every text in the playbook the egress secrets scan flags: (field path, masked match, what it looks like)
pub fn secret_fields(pb: &Value) -> Vec<(String, String, String)> {
    let mut out = vec![];
    fn walk(v: &Value, path: &str, out: &mut Vec<(String, String, String)>) {
        match v {
            Value::String(s) => {
                for h in crate::egress::scan_text(s, crate::egress::ENTROPY_DEFAULT) {
                    out.push((path.to_string(), crate::egress::mask(&h.text), h.label.to_string()));
                }
            }
            Value::Array(a) => {
                for (i, x) in a.iter().enumerate() {
                    walk(x, &format!("{}[{}]", path, i), out);
                }
            }
            Value::Object(o) => {
                for (k, x) in o {
                    walk(x, &if path.is_empty() { k.clone() } else { format!("{}.{}", path, k) }, out);
                }
            }
            _ => {}
        }
    }
    walk(pb, "", &mut out);
    out
}

/// blank every flagged text (saving from a project): the paths that were left out
fn withhold(pb: &mut Value) -> Vec<String> {
    let mut out = vec![];
    fn walk(v: &mut Value, path: &str, out: &mut Vec<String>) {
        match v {
            Value::String(s) => {
                if !crate::egress::scan_text(s, crate::egress::ENTROPY_DEFAULT).is_empty() {
                    s.clear();
                    out.push(path.to_string());
                }
            }
            Value::Array(a) => {
                for (i, x) in a.iter_mut().enumerate() {
                    walk(x, &format!("{}[{}]", path, i), out);
                }
            }
            Value::Object(o) => {
                for (k, x) in o.iter_mut() {
                    let p = if path.is_empty() { k.clone() } else { format!("{}.{}", path, k) };
                    walk(x, &p, out);
                }
            }
            _ => {}
        }
    }
    walk(pb, "", &mut out);
    out
}

/// would `new` turn on something `cur` has off? (policy values: booleans, or switches by name: webCloud, tools)
pub fn loosens(cur: &Value, new: &Value) -> bool {
    if let Some(o) = new.as_object() {
        return o.iter().any(|(k, x)| x == &json!(true) && cur[k] != json!(true));
    }
    // (off, ask, on: each step is looser than the one before)
    let step = |v: &Value| crate::policies::WEB.iter().position(|w| v == &json!(w.0));
    if let Some(n) = step(new) {
        return n > step(cur).unwrap_or(0);
    }
    new == &json!(true) && cur != &json!(true)
}

/// a project's setup as a playbook (no secrets, no logs, no note text: see the module comment)
pub fn from_project(rec: &Value, name: &str, description: &str, notes: &std::collections::BTreeMap<String, Value>) -> Value {
    let folder = PathBuf::from(str_of(rec, "folder"));
    let mut arch = crate::notes::arch_of(rec).clone();
    if !str_of(rec, "thinking").is_empty() {
        arch["thinking"] = rec["thinking"].clone();
    }
    let roster: Vec<Value> = rec["roster"].as_array().cloned().unwrap_or_default().iter()
        .map(|r| {
            let mut to = crate::keeps::with(r, json!({"name": r["name"], "model": {"provider": r["model"]["provider"], "id": r["model"]["id"]}, "maxCopies": r["maxCopies"], "permission": r["permission"], "thinking": r["thinking"], "job": r["job"]}));
            if let Some(h) = crate::subagents::of_role(r) {
                to["helpers"] = json!({"provider": h["provider"], "id": h["id"]});
            }
            to
        })
        .collect();
    let mut contracts = Map::new();
    if let Some(o) = rec["contracts"].as_object() {
        for (k, c) in o {
            contracts.insert(k.clone(), json!({"done": c["done"], "parts": c["parts"]}));
        }
    }
    let mut rules: Vec<Value> = vec![];
    for r in rec["rules"].as_array().cloned().unwrap_or_default() {
        let mut o = json!({"role": r["role"], "kind": r["kind"]});
        if r["default"] == json!(true) {
            o["default"] = json!(true);
        }
        match str_of(&r, "kind") {
            "command" => o["command"] = r["command"].clone(),
            "edit-file" => {
                // kept relative to the project folder; a file outside it does not travel
                let p = PathBuf::from(str_of(&r, "path"));
                let rel = p.strip_prefix(&folder).ok().map(|x| x.to_path_buf()).or_else(|| realpath(&folder).ok().and_then(|f| p.strip_prefix(&f).ok().map(|x| x.to_path_buf())));
                match rel {
                    Some(x) if !x.as_os_str().is_empty() => o["path"] = json!(x.to_string_lossy()),
                    _ => continue,
                }
            }
            _ => {}
        }
        rules.push(o);
    }
    let mut keys: Vec<String> = vec![crate::notes::mkey(&arch)];
    if rec["dispatcher"].is_object() {
        keys.push(crate::notes::mkey(&rec["dispatcher"]));
    }
    for r in &roster {
        keys.push(crate::notes::mkey(&r["model"]));
    }
    let mut refs: Vec<Value> = vec![];
    for k in keys {
        let (n, v) = crate::notes::note_of(notes, &k);
        if (!n.trim().is_empty() || v) && !refs.contains(&json!(k)) {
            refs.push(json!(k));
        }
    }
    json!({
        "format": FORMAT, "version": VERSION, "name": name, "description": description,
        "architect": arch, "dispatcher": rec["dispatcher"], "boundary": rec["boundary"], "roster": roster, "contracts": contracts,
        "rules": rules, "policies": if rec["policies"].is_object() { rec["policies"].clone() } else { json!({}) },
        "testing": if crate::tested::on(rec) { Value::Null } else { json!("off") }, "tests": if rec["tests"].is_object() && !crate::tested::found(rec) { json!({"cmd": rec["tests"]["cmd"], "timeoutS": rec["tests"]["timeoutS"]}) } else { Value::Null },
        "holdoutCmd": rec["holdoutCmd"], "queueMode": match crate::mqueue::way(rec) { crate::mqueue::Way::AsChat => Value::Null, w => json!(w.word()) }, "judging": if crate::judged::on(rec) { Value::Null } else { json!("off") }, "notesRefs": refs,
        "flow": rec["playbook"]["flow"].as_array().cloned().unwrap_or_default(), "notes": "",
        "saved": now_ms(), "from": rec["name"],
    })
}

/// the short line the window shows for a playbook
pub fn summary(pb: &Value) -> String {
    let m = |v: &Value| format!("{}{}", str_of(v, "id"), if str_of(v, "provider") == "local" { "" } else { " (cloud)" });
    let roles: Vec<String> = pb["roster"].as_array().map(|a| a.iter().map(|r| format!("{} {}", str_of(r, "name"), m(&r["model"]))).collect()).unwrap_or_default();
    let b = if pb["boundary"]["mode"] == json!("cloud-ok") {
        format!("cloud OK: {}", pb["boundary"]["providers"].as_array().map(|a| a.iter().map(js_string).collect::<Vec<_>>().join(", ")).unwrap_or_default())
    } else {
        "local-only".into()
    };
    format!("architect {}, {}, {}", m(&pb["architect"]), if roles.is_empty() { "no roles".into() } else { roles.join(", ") }, b)
}

#[derive(Default)]
struct Report {
    applied: Vec<String>,
    skipped: Vec<String>,
    substituted: Vec<String>,
}
impl Report {
    fn json(&self) -> Value {
        json!({"applied": self.applied, "skipped": self.skipped, "substituted": self.substituted})
    }
}

impl Shared {
    // ---------------------------------------------------------------- the folder
    /// state\playbooks with its README; the starters are written once (a starter the owner deleted stays deleted)
    fn playbooks_seed(&self) -> PathBuf {
        let d = dir(&self.cfg);
        let _ = std::fs::create_dir_all(&d);
        let rd = d.join("README.md");
        if std::fs::read_to_string(&rd).map(|s| s != README).unwrap_or(true) {
            let _ = std::fs::write(&rd, README);
        }
        let mark = d.join(SEEDED);
        if !mark.exists() {
            for (f, text) in STARTERS {
                if !d.join(f).exists() {
                    let _ = std::fs::write(d.join(f), text);
                }
            }
            let _ = std::fs::write(&mark, STARTERS.iter().map(|(f, _)| *f).collect::<Vec<_>>().join("\n"));
        }
        d
    }

    /// every file in state\playbooks: {file, name, description, summary, playbook, notes} or {file, error}
    pub fn playbooks_list(&self) -> Vec<Value> {
        let d = self.playbooks_seed();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&d).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("json")).unwrap_or(false)).collect()).unwrap_or_default();
        files.sort();
        let mut out = vec![];
        for f in files {
            let file = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            let parsed = if size > MAX_FILE {
                Err(format!("the file is larger than {} KB", MAX_FILE / 1024))
            } else {
                std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<Value>(s.trim_start_matches('\u{feff}')).map_err(|e| format!("not valid JSON: {}", e))).and_then(|v| normalize(&v))
            };
            match parsed {
                Ok((pb, notes)) => {
                    let sec = secret_fields(&pb);
                    if !sec.is_empty() {
                        out.push(json!({"file": file, "error": format!("{} looks like a secret ({}: {}); Vabrik does not use this file", sec[0].0, sec[0].2, sec[0].1)}));
                        continue;
                    }
                    out.push(json!({"file": file, "name": pb["name"], "description": pb["description"], "summary": summary(&pb), "playbook": pb, "notes": notes}));
                }
                Err(e) => out.push(json!({"file": file, "error": e})),
            }
        }
        out
    }
    pub fn emit_playbooks(&self) {
        let list = self.playbooks_list();
        self.emit(json!({"t": "playbooks", "list": list, "dir": dir(&self.cfg).to_string_lossy()}));
    }
    /// a playbook by its name (or its file name)
    pub fn playbook_get(&self, name: &str) -> Result<Value, String> {
        let n = name.trim();
        self.playbooks_list()
            .into_iter()
            .find(|p| p["error"].is_null() && (str_of(p, "name") == n || str_of(p, "file") == n))
            .map(|p| p["playbook"].clone())
            .ok_or_else(|| format!("There is no playbook \"{}\".", n))
    }

    // ---------------------------------------------------------------- save, export, import
    /// the owner saves a project's setup as a playbook (a playbook with the same name is replaced)
    pub fn playbook_save(self: &Arc<Self>, pid: &str, name: &str, description: &str) -> Result<Value, String> {
        let name = one_line(name, 60);
        if name.is_empty() {
            return Err("Name the playbook.".into());
        }
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let mut raw = from_project(&rec, &name, &one_line(description, 600), &self.model_notes());
        // a flagged text never reaches the file (the name itself included: then nothing is saved)
        let withheld = withhold(&mut raw);
        if withheld.iter().any(|p| p == "name") {
            return Err("The playbook's name looks like a secret; pick another name.".into());
        }
        if !withheld.is_empty() {
            raw["withheld"] = json!(withheld);
        }
        let (pb, notes) = normalize(&raw)?;
        if !secret_fields(&pb).is_empty() {
            return Err("Not saved: the playbook still looks like it holds a secret.".into());
        }
        let d = self.playbooks_seed();
        // the same name replaces its file; a different playbook already using the file name gets a numbered one
        let base = slug(&name);
        let mut file = format!("{}.json", base);
        for i in 2..100 {
            let cur = read_json(&d.join(&file));
            if cur.as_ref().map(|c| str_of(c, "name") == name).unwrap_or(true) {
                break;
            }
            file = format!("{}-{}.json", base, i);
        }
        write_json(&d.join(&file), &pb).map_err(|e| e.to_string())?;
        self.emit_playbooks();
        Ok(json!({"ok": true, "file": file, "name": name, "withheld": withheld, "notes": notes, "playbook": pb}))
    }

    /// write a playbook to a file the owner names (a .json; an existing file is replaced only if it is a playbook)
    pub fn playbook_export(&self, name: &str, path: &str) -> Result<Value, String> {
        let pb = self.playbook_get(name)?;
        let p = PathBuf::from(path.trim());
        if !p.is_absolute() || !p.extension().map(|x| x.eq_ignore_ascii_case("json")).unwrap_or(false) {
            return Err("Export to a full path ending in .json.".into());
        }
        if !p.parent().map(|x| x.is_dir()).unwrap_or(false) {
            return Err(format!("The folder {} does not exist.", p.parent().map(|x| x.display().to_string()).unwrap_or_default()));
        }
        if p.exists() && read_json(&p).map(|v| v["format"] != json!(FORMAT) && v["format"] != json!(OLD_FORMAT)).unwrap_or(true) {
            return Err(format!("{} exists and is not a Vabrik playbook; pick another name.", p.display()));
        }
        if let Some((f, m, l)) = secret_fields(&pb).first() {
            return Err(format!("Not exported: {} looks like a secret ({}: {}).", f, l, m));
        }
        write_json(&p, &pb).map_err(|e| e.to_string())?;
        Ok(json!({"ok": true, "path": p.to_string_lossy(), "name": pb["name"]}))
    }

    /// read a playbook file the owner names into state\playbooks (known fields only; refused if it carries a secret)
    pub fn playbook_import(self: &Arc<Self>, path: &str) -> Result<Value, String> {
        let p = PathBuf::from(path.trim());
        let size = std::fs::metadata(&p).map_err(|_| format!("There is no file {}.", p.display()))?.len();
        if size > MAX_FILE {
            return Err(format!("The file is larger than {} KB.", MAX_FILE / 1024));
        }
        let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&text).map_err(|e| format!("Not valid JSON: {}", e))?;
        // the whole file is scanned, ignored fields too: a file that carries a secret anywhere is not taken in
        if let Some((f, m, l)) = secret_fields(&v).first() {
            return Err(format!("Not imported: {} looks like a secret ({}: {}). Vabrik does not import a playbook that carries one.", if f.is_empty() { "the file" } else { f }, l, m));
        }
        let (mut pb, notes) = normalize(&v)?;
        let names: Vec<String> = self.playbooks_list().iter().map(|x| str_of(x, "name").to_string()).collect();
        let mut name = str_of(&pb, "name").to_string();
        if names.contains(&name) {
            let base = format!("{} (imported)", name);
            name = base.clone();
            let mut i = 2;
            while names.contains(&name) {
                name = format!("{} {}", base, i);
                i += 1;
            }
            pb["name"] = json!(name);
        }
        let file = self.playbook_put(&pb)?;
        Ok(json!({"ok": true, "file": file, "name": name, "notes": notes}))
    }
    /// a playbook as a new file, never over one that is there
    pub(crate) fn playbook_put(&self, pb: &Value) -> Result<String, String> {
        let d = self.playbooks_seed();
        let base = slug(str_of(pb, "name"));
        let mut file = format!("{}.json", base);
        let mut i = 2;
        while d.join(&file).exists() {
            file = format!("{}-{}.json", base, i);
            i += 1;
        }
        write_json(&d.join(&file), pb).map_err(|e| e.to_string())?;
        self.emit_playbooks();
        Ok(file)
    }

    // ---------------------------------------------------------------- apply
    /// a playbook's model on this PC: the card itself, a local card by the playbook's match words, else (local, or
    /// `local_fallback`) the first local card; a model the project's boundary refuses is reported and left out
    fn pb_model(&self, boundary: &Value, folder: &Path, m: &Value, what: &str, rep: &mut Report, local_fallback: bool) -> Option<Value> {
        let (p, id) = crate::projects::mref_of(m);
        let with_th = |card: &Value| {
            let mut r = crate::projects::mref_for(card);
            let th = str_of(m, "thinking");
            r["thinking"] = json!(crate::cards::fit_level(Some(card), th));
            r
        };
        match self.check_model(boundary, folder, &json!({"provider": p, "id": id}), what) {
            Ok(card) => Some(with_th(&card)),
            Err(e) => {
                if p != "local" && !local_fallback {
                    rep.skipped.push(format!("{} left out: {}", what, e));
                    return None;
                }
                let cards: Vec<Value> = crate::cards::talking_cards(&self.cfg.cards, self.cfg.test_mode).into_iter().filter(|c| c["valid"] == json!(true)).collect();
                let words: Vec<String> = m["match"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).map(|s| s.to_lowercase()).collect()).unwrap_or_default();
                let by_word = words.iter().find_map(|w| cards.iter().find(|c| str_of(c, "id").to_lowercase().contains(w.as_str()) || str_of(c, "label").to_lowercase().contains(w.as_str())));
                let Some(card) = by_word.or(cards.first()).cloned() else {
                    rep.skipped.push(format!("{} left out: {} (and there is no local model card on this PC to use instead)", what, e));
                    return None;
                };
                let label = self.labels().get(&format!("{}/{}", p, id)).cloned().unwrap_or(id.clone());
                let why = if p == "local" { format!("{} is not on this PC", label) } else { format!("{} cannot be used here ({})", label, e.trim_end_matches('.')) };
                rep.substituted.push(format!("{}: {}; using {} instead", what, why, str_of(&card, "label")));
                Some(with_th(&card))
            }
        }
    }

    /// apply a playbook's setup to a project (see the module comment for what a locked folder keeps)
    fn playbook_apply_value(self: &Arc<Self>, pid: &str, pb: &Value) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let forced = self.forced_local(&folder);
        let pname = str_of(pb, "name").to_string();
        let lock = crate::policies::LOCK_REASON;
        let mut rep = Report::default();
        // data boundary
        let boundary = if forced {
            if pb["boundary"]["mode"] == json!("cloud-ok") {
                rep.skipped.push("where its text may go: the playbook lets companies' models in, and this folder stays on this PC, so the project does too".into());
            }
            json!({"mode": "local-only", "providers": []})
        } else if pb["boundary"]["mode"] == json!("cloud-ok") {
            json!({"mode": "cloud-ok", "providers": pb["boundary"]["providers"]})
        } else {
            json!({"mode": "local-only", "providers": []})
        };
        let mut boundary = boundary;
        if !forced && pb["boundary"]["reach"] == json!("my-pcs") {
            boundary["reach"] = json!("my-pcs");
        }
        rep.applied.push(format!("data boundary: {}", if boundary["mode"] == json!("cloud-ok") { format!("cloud OK for {}", boundary["providers"].as_array().map(|a| a.iter().map(js_string).collect::<Vec<_>>().join(", ")).unwrap_or_default()) } else { "local-only".into() }));
        // architect (always one: a refused cloud architect becomes local) and dispatcher
        let arch = self.pb_model(&boundary, &folder, &pb["architect"], "architect", &mut rep, true).ok_or("The playbook's architect cannot be used here and there is no local model card to use instead.")?;
        let disp = if pb["dispatcher"].is_object() { self.pb_model(&boundary, &folder, &pb["dispatcher"], "dispatcher", &mut rep, false).unwrap_or(Value::Null) } else { Value::Null };
        // roster
        let mut next = rec.clone();
        next["boundary"] = boundary.clone();
        let mut roster: Vec<Value> = vec![];
        for r in pb["roster"].as_array().cloned().unwrap_or_default() {
            let what = format!("role \"{}\"", str_of(&r, "name"));
            let Some(m) = self.pb_model(&boundary, &folder, &r["model"], &what, &mut rep, false) else { continue };
            let mut role = r.clone();
            role["model"] = json!({"provider": m["provider"], "id": m["id"]});
            if r["model"]["thinking"].is_string() && r["thinking"].as_str().map(str::is_empty).unwrap_or(true) {
                role["thinking"] = r["model"]["thinking"].clone();
            }
            // (without its subagents a role is still that role)
            if let Some(e) = crate::subagents::of_role(&role).and_then(|h| self.helper_card(&next, &role["model"], h).err()) {
                rep.skipped.push(format!("the subagents of {} left out: {}", what, e));
                role["helpers"] = Value::Null;
            }
            match self.validate_role(&next, &role) {
                Ok(v) => roster.push(v),
                Err(e) => rep.skipped.push(format!("{} left out: {}", what, e)),
            }
        }
        rep.applied.push(format!("roles: {}", if roster.is_empty() { "no roles".into() } else { roster.iter().map(|r| str_of(r, "name").to_string()).collect::<Vec<_>>().join(", ") }));
        let names: Vec<String> = roster.iter().map(|r| str_of(r, "name").to_lowercase()).collect();
        // contracts (roles in the roster only)
        let mut contracts = Map::new();
        if let Some(o) = pb["contracts"].as_object() {
            for (k, c) in o {
                if !names.contains(&k.to_lowercase()) {
                    rep.skipped.push(format!("report of \"{}\" left out: no such role in the team", k));
                    continue;
                }
                let role = roster.iter().find(|r| str_of(r, "name").eq_ignore_ascii_case(k)).cloned().unwrap_or(json!({}));
                let def = crate::board::default_contract(&role);
                let done = if str_of(c, "done").trim().is_empty() { str_of(&def, "done").to_string() } else { str_of(c, "done").to_string() };
                let parts = if c["parts"].as_array().map(|a| a.is_empty()).unwrap_or(true) { def["parts"].clone() } else { c["parts"].clone() };
                contracts.insert(k.to_lowercase(), json!({"done": done, "parts": parts, "by": format!("playbook {}", pname), "updated": now_ms()}));
            }
            if !contracts.is_empty() {
                rep.applied.push(format!("contracts: {}", contracts.keys().cloned().collect::<Vec<_>>().join(", ")));
            }
        }
        // merge queue: owner click stays on a locked folder
        let mut qmode = pb["queueMode"].as_str().map(String::from);
        if forced && qmode.as_deref() == Some("auto") {
            rep.skipped.push(format!("applying by itself left out: finished work waits until you press Apply ({})", lock));
            qmode = None;
        }
        let tests = pb["tests"].clone();
        let hcmd = pb["holdoutCmd"].as_str().map(String::from);
        let pb_defaults: Vec<String> = pb["rules"].as_array().map(|a| a.iter().filter(|r| r["default"] == json!(true)).map(|r| str_of(r, "kind").to_string()).collect()).unwrap_or_default();
        let flow = pb["flow"].clone();
        let refs = pb["notesRefs"].clone();
        let th = str_of(&arch, "thinking").to_string();
        let th = crate::cards::fit_level(self.card_for(&arch).as_ref(), &th);
        let arch_ref = json!({"provider": arch["provider"], "id": arch["id"]});
        let pn2 = pname.clone();
        let roster2 = roster.clone();
        let disp2 = disp.clone();
        self.with_proj(pid, |r| {
            let had = r["boundary"].clone();
            crate::cloud::bound(r, boundary.clone());
            crate::byword::taken(r, &had);
            r["architect"] = arch_ref.clone();
            r["thinking"] = json!(th);
            r["dispatcher"] = disp2.clone();
            let was = std::mem::replace(&mut r["roster"], Value::Array(roster2.clone()));
            crate::autoteam::hand(r, &was);
            if r["auto"].is_object() {
                (r["auto"]["last"], r["auto"]["judgeOff"]) = (Value::Null, Value::Null);
            }
            r["contracts"] = Value::Object(contracts.clone());
            if let Some(t) = tests.as_object() {
                let old = r["tests"].clone();
                if !r["testsHistory"].is_array() {
                    r["testsHistory"] = json!([]);
                }
                r["testsHistory"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": format!("owner (playbook {})", pn2), "before": old}));
                r["tests"] = json!({"cmd": t["cmd"], "timeoutS": t["timeoutS"], "setAt": now_ms(), "by": format!("owner (playbook {})", pn2)});
            }
            if let Some(h) = &hcmd {
                r["holdoutCmd"] = json!(h);
            }
            r["judging"] = pb["judging"].clone();
            r["testing"] = pb["testing"].clone();
            if let Some(q) = &qmode {
                if !r["queue"].is_object() {
                    r["queue"] = json!({"mode": "click", "items": []});
                }
                // (a playbook from before says "click" also where nobody had chosen it)
                (r["queue"]["mode"], r["queue"]["by"]) = (json!(q), if q == "auto" { json!("owner") } else { Value::Null });
            }
            // Vabrik's default rules: kept only where the playbook lists them (removing one only takes a yes away)
            crate::rules::ensure_defaults(r);
            if let Some(a) = r["rules"].as_array_mut() {
                a.retain(|x| x["default"] != json!(true) || pb_defaults.iter().any(|k| k == str_of(x, "kind")));
            }
            r["playbook"] = json!({"name": pn2, "appliedAt": now_ms(), "by": "owner", "flow": flow, "notesRefs": refs});
            Ok(())
        })?;
        if disp.is_object() {
            rep.applied.push(format!("dispatcher: {}", str_of(&disp, "id")));
        }
        if tests.is_object() {
            rep.applied.push(format!("test command: {}", str_of(&tests, "cmd")));
        }
        if let Some(h) = &hcmd {
            rep.applied.push(format!("hidden-checks command: {}", h));
        }
        if let Some(q) = &qmode {
            rep.applied.push(format!("finished work goes into the folder: {}", if q == "auto" { "by itself" } else { "when you press Apply" }));
        }
        // approval rules beyond the defaults: checked as the owner's Always would be; none on a locked folder
        let test = self.lock().projects.recs.get(pid).and_then(crate::testrun::test_conf).map(|(c, _)| c);
        let probe = crate::rules::ApprovalCtx { pid: pid.into(), role: "*".into(), model: Value::Null, label: String::new(), sub: None, folder: folder.clone(), worktree: None, test_cmd: test.clone() };
        let mut added = 0;
        for r in pb["rules"].as_array().cloned().unwrap_or_default() {
            let kind = str_of(&r, "kind").to_string();
            let role = str_of(&r, "role").to_string();
            if r["default"] == json!(true) {
                continue;
            }
            if role != "*" && role != "architect" && role != "dispatcher" && !names.contains(&role.to_lowercase()) {
                rep.skipped.push(format!("rule for \"{}\" left out: no such role in the team", role));
                continue;
            }
            let (path, cmd) = match kind.as_str() {
                "command" | "edit-file" if forced => {
                    rep.skipped.push(format!("{} rule ({}) left out: a playbook adds no command or single-file rule on a locked folder ({})", kind, one_line(&format!("{}{}", str_of(&r, "command"), str_of(&r, "path")), 80), lock));
                    continue;
                }
                "command" => {
                    let c = str_of(&r, "command").trim().to_string();
                    if let Some(why) = crate::rules::command_never(&c, &probe) {
                        rep.skipped.push(format!("command rule `{}` left out: never automatic ({})", one_line(&c, 80), why));
                        continue;
                    }
                    (String::new(), c)
                }
                "edit-file" => {
                    let abs = resolve(&folder, str_of(&r, "path"));
                    let card = json!({"tool": "write", "input": {"path": abs.to_string_lossy()}, "cwd": folder.to_string_lossy(), "warn": []});
                    if let Some(why) = crate::rules::never_reason(&probe, &card) {
                        rep.skipped.push(format!("edit-file rule {} left out: never automatic ({})", str_of(&r, "path"), why));
                        continue;
                    }
                    (crate::rules::real_near(&abs).to_string_lossy().into_owned(), String::new())
                }
                _ => (String::new(), String::new()),
            };
            let label = crate::rules::rule_label(&kind, &role, &path, &cmd, test.as_deref());
            let rule = json!({"role": role, "kind": kind, "path": if path.is_empty() { Value::Null } else { json!(path) }, "command": if cmd.is_empty() { Value::Null } else { json!(cmd) }, "label": label});
            match self.add_rule(pid, rule, &format!("owner (playbook {})", pname)) {
                Ok(_) => added += 1,
                Err(e) => rep.skipped.push(format!("rule left out: {}", e)),
            }
        }
        rep.applied.push(format!("approval rules: {} default{}, {} added", pb_defaults.len(), if pb_defaults.len() == 1 { "" } else { "s" }, added));
        // policies: a locked folder never gets one turned on
        let cur = self.policy_effective(pid);
        if let Some(o) = pb["policies"].as_object() {
            for (k, v) in o {
                // (web access and network are forced off there already, so turning them on is a loosening too)
                if forced && loosens(&cur[k.as_str()], v) {
                    rep.skipped.push(format!("policy \"{}\" left as it is: a playbook never turns a policy on for a locked folder ({})", crate::policies::title(k), lock));
                    continue;
                }
                match self.policy_set_as(pid, k, v, &format!("owner (playbook {})", pname)) {
                    Ok(_) => rep.applied.push(format!("policy \"{}\": {}", crate::policies::title(k), v)),
                    Err(e) => rep.skipped.push(format!("policy \"{}\" left out: {}", crate::policies::title(k), e)),
                }
            }
        }
        // the owner's notes the playbook relies on: only references travel
        let notes = self.model_notes();
        for k in pb["notesRefs"].as_array().cloned().unwrap_or_default() {
            let k = js_string(&k);
            let (n, v) = crate::notes::note_of(&notes, &k);
            if n.trim().is_empty() && !v {
                rep.skipped.push(format!("owner's note on {}: the playbook relies on it, but this PC has no note for that model (write one on the Team page)", k));
            } else {
                rep.applied.push(format!("owner's note on {} in use", k));
            }
        }
        if pb["flow"].as_array().map(|a| !a.is_empty()).unwrap_or(false) {
            rep.applied.push(format!("flow: {} steps for the architect", pb["flow"].as_array().map(|a| a.len()).unwrap_or(0)));
        }
        let report = rep.json();
        let rep2 = report.clone();
        let _ = self.with_proj(pid, |r| {
            r["playbook"]["report"] = rep2.clone();
            Ok(())
        });
        self.write_roster_file(pid);
        self.write_policy_file(pid);
        // the architect's standing instructions carry the flow: rewrite them now, not at the next board change
        self.write_memory_file(pid);
        let mut v = self.project_get(pid)?;
        v["playbookReport"] = report;
        Ok(v)
    }

    /// the owner applies a playbook to an existing project
    pub fn playbook_apply(self: &Arc<Self>, pid: &str, name: &str) -> Result<Value, String> {
        let pb = self.playbook_get(name)?;
        self.playbook_apply_value(pid, &pb)
    }

    /// a new project from a playbook: the folder and a name (empty: the folder's name) are all it needs
    pub fn project_from_playbook(self: &Arc<Self>, name: &str, folder: &str, project_name: &str) -> Result<Value, String> {
        let pb = self.playbook_get(name)?;
        if folder.trim().is_empty() {
            return Err("Pick the project's folder.".into());
        }
        let dir = resolve(&std::env::current_dir().unwrap_or_default(), folder.trim());
        if !dir.is_dir() {
            return Err(format!("folder does not exist: {}", dir.display()));
        }
        let pname = if project_name.trim().is_empty() { dir.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|| str_of(&pb, "name").to_string()) } else { project_name.trim().to_string() };
        // the project starts local-only on a local architect; the playbook then sets boundary, architect and the rest
        let forced = self.forced_local(&dir);
        let mut scratch = Report::default();
        let b = if !forced && pb["boundary"]["mode"] == json!("cloud-ok") { json!({"mode": "cloud-ok", "providers": pb["boundary"]["providers"]}) } else { json!({"mode": "local-only", "providers": []}) };
        let arch = self.pb_model(&b, &dir, &pb["architect"], "architect", &mut scratch, true).ok_or("The playbook's architect cannot be used here and there is no local model card to use instead.")?;
        let created = self.project_create(&pname, &dir.to_string_lossy(), &json!({"provider": arch["provider"], "id": arch["id"]}), Some(&b))?;
        let pid = str_of(&created, "id").to_string();
        match self.playbook_apply_value(&pid, &pb) {
            Ok(v) => Ok(v),
            Err(e) => {
                let _ = self.project_delete(&pid);
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starters_normalize_clean() {
        for (f, t) in STARTERS {
            let v: Value = serde_json::from_str(t).unwrap_or_else(|e| panic!("{}: {}", f, e));
            let (pb, notes) = normalize(&v).unwrap_or_else(|e| panic!("{}: {}", f, e));
            assert!(notes.is_empty(), "{}: {:?}", f, notes);
            assert!(secret_fields(&pb).is_empty(), "{}", f);
            assert!(!pb["roster"].as_array().unwrap().is_empty());
        }
    }

    #[test]
    fn normalize_and_secrets() {
        let v = json!({"format": FORMAT, "version": 1, "name": "x", "architect": {"provider": "local", "id": "a"}, "apiKey": "nope",
            "rules": [{"kind": "edit-file", "path": "..\\out.txt"}, {"kind": "edit-file", "path": "C:\\x"}, {"kind": "command", "command": "python t.py", "role": "coder"}, {"kind": "zap"}],
            "tests": {"cmd": format!("API_TOKEN={}{} pytest", "q8Vt2LmX9", "rB4nKz7Wp3Ys")}});
        let (pb, notes) = normalize(&v).unwrap();
        assert!(pb.get("apiKey").is_none() && notes.iter().any(|n| n.contains("apiKey")));
        assert_eq!(pb["rules"].as_array().unwrap().len(), 1);
        assert!(!secret_fields(&pb).is_empty());
        let mut raw = pb.clone();
        let w = withhold(&mut raw);
        assert_eq!(w, vec!["tests.cmd".to_string()]);
        assert!(normalize(&raw).unwrap().0["tests"].is_null());
        assert!(normalize(&json!({"name": "x"})).is_err());
        assert!(loosens(&json!(false), &json!(true)) && !loosens(&json!(true), &json!(false)) && loosens(&json!({"read": false}), &json!({"read": true})) && !loosens(&json!({"read": true}), &json!({"read": true})));
        assert_eq!(slug("Mixed cloud (Claude architect, Gemini designer)"), "mixed-cloud-claude-architect-gemini-designer");
        assert!(rel_path_ok("docs\\a.md") && !rel_path_ok("..\\a") && !rel_path_ok("\\a") && !rel_path_ok("D:\\a"));
    }
    /// a role keeps its subagents and its PCs; one on another PC is said, for it cannot come along
    #[test]
    fn a_playbook_takes_the_helpers_with_it() {
        let role = |p: &str| json!({"name": "coder", "model": {"provider": p, "id": "x"}, "permission": "run", "maxCopies": 2, "helpers": {"provider": "claude", "id": "claude-sonnet-5-6"}});
        let rec = |r: Value| json!({"id": "p1", "name": "Shop", "folder": "D:\\shop", "architect": {"provider": "claude", "id": "claude-opus-5-6"}, "boundary": {"mode": "cloud-ok", "providers": ["claude"], "reach": "my-pcs"}, "roster": [r]});
        let (pb, notes) = normalize(&from_project(&rec(role("claude")), "Shop", "", &Default::default())).unwrap();
        assert!(notes.is_empty() && pb["roster"][0]["helpers"] == json!({"provider": "claude", "id": "claude-sonnet-5-6"}) && pb["boundary"]["reach"] == json!("my-pcs"), "{} {:?}", pb, notes);
        let (pb, notes) = normalize(&from_project(&rec(role("node")), "Shop", "", &Default::default())).unwrap();
        assert!(pb["roster"] == json!([]) && notes[0].contains("on another PC"), "{:?}", notes);
    }
}
