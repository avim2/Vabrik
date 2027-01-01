// Policies. Settings that were fixed behaviour until then, each with
// that behaviour as its default, owner-changeable per project (Policies tab) and app-wide (Settings: the defaults every
// project starts from). Every change is logged (who, when, from, to). The effective values are written to
// state\projects\<pid>.policy.json, which the adapters and guards read at each turn or tool call (claude-rpc.mjs per turn,
// gitguard.ts / gemini-gate.mjs per call); children Vabrik starts (sub-agents, dispatchers) read them when they start.
//   webCloud      web access (Claude WebFetch / WebSearch, Gemini's web tools) per role permission level: read / write / run
//   localNetwork Pi's own start-up requests (version, model list) for local agents (default: --offline and PI_OFFLINE=1). It
//                 does not cut off the commands an agent runs: those go through the approval cards
//   gitCommit     models may `git commit` on their own branch (worktree only; push stays the owner's button, never a policy)
//   openRunnable  the Open button may launch runnable files (.cmd, .ps1, .js, ...) after a confirmation
//   subOwnNote    sub-agents may see the owner's note about their own model
//   cliInstructions  cloud CLIs may load the folder's own instruction files (CLAUDE.md, AGENTS.md, GEMINI.md, .agents rules)
//                 by themselves (default off: Claude gets CLAUDE_CODE_DISABLE_CLAUDE_MDS=1 and --setting-sources user; the
//                 Antigravity CLI has no switch, so Vabrik detects, logs and scans those files: egress.rs)
//   localLibrary  local models may look things up in the offline library (lookup.rs; nothing leaves this PC): on
//   handOver      how much of the work the architect gives to its team, and the owner's own rule for it (handover.rs): {much, own}
//   onDecline     what a model declines goes to the next model of a list, or stops there (passon.rs): {on, next}
//   localWeb      local models may ask the web one question at a time (lookup.rs): "off", "ask" (a card for each) or "on"
//   tools         Vabrik's own tools, each on ("automatic": offered where it fits) or off (toolbox/way.rs): {name: true/false}.
//                 What is set is kept tool by tool, so a project that chose for one follows the app in the others. All are on until
//                 switched off, but the memory of a project (remember) and the scout, which are off until switched on (way::at_first)
// Locked: a project whose folder is forced local-only (under the private-folders list) keeps web access, Pi's own
// connections and cloud roles off whatever is set ("this folder is set to stay on this PC").
use crate::core::Shared;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const KEYS: [&str; 11] = ["handOver", "webCloud", "localWeb", "localLibrary", "tools", "onDecline", "localNetwork", "gitCommit", "openRunnable", "subOwnNote", "cliInstructions"];
pub const LEVELS: [&str; 3] = ["read", "write", "run"];
pub const LOCK_REASON: &str = "this folder is set to stay on this PC";
/// the keys a forced local-only project keeps off (cloud roles are refused there by the data boundary as well)
pub const LOCKED_KEYS: [&str; 4] = ["webCloud", "localWeb", "onDecline", "localNetwork"];
/// what localWeb can be, and how the owner reads it
pub const WEB: [(&str, &str); 3] = [("off", "Off"), ("ask", "Ask me first"), ("on", "On")];
pub(crate) const KEEP_LOG: usize = 300;
/// an Open of a runnable file that needs the owner's confirmation first (the window shows a dialog)
pub const CONFIRM_PREFIX: &str = "CONFIRM: ";

/// today's behaviour
pub fn defaults() -> Value {
    json!({"handOver": {"much": "most", "own": ""}, "webCloud": {"read": false, "write": false, "run": false}, "localWeb": "off", "localLibrary": true, "tools": tools(&Value::Null), "onDecline": {"on": false, "next": []}, "localNetwork": false, "gitCommit": false, "openRunnable": false, "subOwnNote": false, "cliInstructions": false})
}

/// every tool of the toolbox with its switch, as far as nobody touched it
fn tools(v: &Value) -> Value {
    json!(crate::toolbox::way::names().into_iter().map(|n| (n, v[n].as_bool().unwrap_or(crate::toolbox::way::at_first(n)))).collect::<std::collections::BTreeMap<_, _>>())
}
/// what was set, over what holds without it: for the tools one by one
fn over(key: &str, base: &Value, set: Value) -> Value {
    match (key, base, &set) {
        ("tools", Value::Object(b), Value::Object(s)) => json!(b.iter().chain(s).collect::<std::collections::BTreeMap<_, _>>()),
        _ => set,
    }
}

/// what each policy does, in plain words (the Policies tab shows these)
pub fn effect(key: &str, v: &Value) -> String {
    let on = v.as_bool().unwrap_or(false);
    match key {
        "handOver" => crate::handover::effect(v),
        "webCloud" => {
            let lv: Vec<&str> = LEVELS.iter().copied().filter(|l| v[*l] == json!(true)).collect();
            if lv.is_empty() {
                "Cloud roles cannot use the web: Claude's WebFetch and WebSearch are denied, Gemini's web tools are refused by the gate, Codex's and Devin's web search is off.".into()
            } else {
                format!("Cloud roles with permission {} may use the web (Claude WebFetch / WebSearch, Gemini's web tools, Codex's and Devin's web search). Pages they fetch go to the provider like any other input.", lv.join(", "))
            }
        }
        "localWeb" => match v.as_str() {
            Some("ask") => "A local model may ask one question at a time, and you see each question on a card before it goes out. A separate conversation searches and reads; the model gets the checked answer with its quotes, never a page. Each question is kept on the Research page.".into(),
            Some("on") => "A local model may ask one question at a time without a card. A separate conversation searches and reads; the model gets the checked answer with its quotes, never a page. Each question is kept on the Research page.".into(),
            _ => "Local models cannot ask the web.".into(),
        },
        "localLibrary" => if on { "Local models look functions, options and errors up in the manuals you downloaded and get the exact text. Nothing leaves this PC.".into() } else { "Local models cannot use the offline library.".into() },
        "tools" => {
            let n = v.as_object().map_or(0, |o| o.iter().filter(|(k, x)| *x == &json!(false) && crate::toolbox::way::at_first(k)).count());
            format!("Each is offered only where it fits, such as Open documents where there is a PDF. They read what is attached to a chat and what is in its folder, on this PC, and a file is written only after you allow it.{} Models on another of your PCs do not get them, because the files are here.", match n { 0 => String::new(), 1 => " One is switched off.".into(), n => format!(" {} are switched off.", n) })
        }
        "onDecline" => match (v["on"] == json!(true), v["next"].as_array().is_some_and(|l| !l.is_empty())) {
            (true, true) => format!("What one model declines goes on to the next one here, in the same words, and you see who declined and who took it over. Each is asked once.{} The project's data boundary, the secrets check and the cards hold for each of them.", if crate::passon::away(v) { " A company's model gets the task like any message of yours." } else { "" }),
            (true, false) => "Choose at least one model that takes over.".into(),
            _ => "What a model declines stops there, and you decide what happens next.".into(),
        },
        "localNetwork" => if on { "Pi may contact pi.dev when a local agent starts, for its newest version and model list. What an agent's commands may reach is not decided here: the approval cards do that.".into() } else { "Pi itself contacts nobody when a local agent starts (--offline). This does not cut off the commands an agent runs: a command that reaches the network goes through the approval cards.".into() },
        "gitCommit" => if on { "A model working in its own worktree may run `git commit` on its own branch (each command still through the approval card). Push, pull, fetch and every other git verb stay blocked, except in a chat on Auto+; push is the owner's button.".into() } else { "Models cannot run git commit: Vabrik commits a writer's work on its branch itself.".into() },
        "openRunnable" => if on { "Open may launch runnable files (.cmd, .ps1, .js, .exe, ...) from the created-files list, after you confirm each one.".into() } else { "Open refuses runnable files (.cmd, .ps1, .js, .exe, ...); use Show in Explorer.".into() },
        "subOwnNote" => if on { "Sub-agents see your note about their own model in their standing prompt, and a brief that quotes it is passed on as written.".into() } else { "Sub-agents never see your note about their own model: a brief that quotes it gets \"[owner's note withheld]\".".into() },
        "cliInstructions" => if on { "Cloud CLIs may load the folder's own instruction files (CLAUDE.md, AGENTS.md, GEMINI.md, .agents rules and skills) and send them with each turn; Records, Sent to the cloud lists them, scanned for secrets.".into() } else { "Claude is started with CLAUDE_CODE_DISABLE_CLAUDE_MDS=1 and --setting-sources user, so it does not load the folder's CLAUDE.md or project settings, and Codex with project_doc_max_bytes=0, so it does not load AGENTS.md. The Antigravity CLI has no such switch: Vabrik lists the AGENTS.md / GEMINI.md / .agents files it may load under Records, Sent to the cloud, and scans them for secrets.".into() },
        _ => String::new(),
    }
}
pub fn title(key: &str) -> &'static str {
    match key {
        "handOver" => "How much the architect hands to its team",
        "webCloud" => "Web access for cloud roles",
        "localWeb" => "Local models may ask the web",
        "localLibrary" => "Local models may use the offline library",
        "tools" => "Tools for every model",
        "onDecline" => "Pass on what a model declines",
        "localNetwork" => "Pi's own connections for local agents",
        "gitCommit" => "Models may git commit on their own branch",
        "openRunnable" => "Open may launch runnable files",
        "subOwnNote" => "Sub-agents may see the owner's note on their own model",
        "cliInstructions" => "Cloud CLIs may load project instruction files",
        "pullRequests" => "Automatic pull requests",
        _ => "",
    }
}

/// a value of the right shape for the key, or an error
pub fn norm_value(key: &str, v: &Value) -> Result<Value, String> {
    match key {
        "webCloud" => {
            if !v.is_object() {
                return Err("webCloud is {read, write, run}: true or false each.".into());
            }
            Ok(json!({"read": v["read"] == json!(true), "write": v["write"] == json!(true), "run": v["run"] == json!(true)}))
        }
        "tools" => {
            if !v.is_object() {
                return Err("tools is {name of the tool: true or false}.".into());
            }
            Ok(json!(crate::toolbox::way::names().into_iter().filter_map(|n| Some((n, v[n].as_bool()?))).collect::<std::collections::BTreeMap<_, _>>()))
        }
        "handOver" => crate::handover::norm(v),
        "onDecline" => crate::passon::norm(v),
        "localWeb" => v.as_str().filter(|x| WEB.iter().any(|w| w.0 == *x)).map(|x| json!(x)).ok_or_else(|| "localWeb is off, ask or on.".to_string()),
        k if KEYS.contains(&k) => v.as_bool().map(|b| json!(b)).ok_or_else(|| format!("{} is true or false.", k)),
        _ => Err(format!("Unknown policy \"{}\".", key)),
    }
}

fn app_file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("policies.json")
}
pub fn policy_file(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.policy.json", pid))
}

/// the app-wide defaults (Settings): today's behaviour overlaid with what the owner set
pub fn app_values(cfg: &Config) -> Value {
    let mut d = defaults();
    if let Some(f) = crate::store::read_state(&app_file(cfg), Value::is_object) {
        for k in KEYS {
            if let Ok(v) = norm_value(k, &f["values"][k]) {
                d[k] = over(k, &d[k], v);
            }
        }
    }
    d
}

/// the values that hold for a project: app defaults, the project's own settings over them, then the locks
pub fn effective(app: &Value, rec: &Value, forced: bool) -> Value {
    let mut v = app.clone();
    for k in KEYS {
        if let Ok(x) = norm_value(k, &rec["policies"][k]) {
            v[k] = over(k, &v[k], x);
        }
    }
    if forced {
        v["webCloud"] = json!({"read": false, "write": false, "run": false});
        v["localWeb"] = json!("off");
        v["onDecline"]["on"] = json!(false);
        v["localNetwork"] = json!(false);
    }
    v["locked"] = json!(forced);
    v
}

/// web access for a role's permission (the architect writes, the dispatcher reads)
pub fn web_for(pol: &Value, perm: &str) -> bool {
    let lv = match perm {
        "architect" | "write" => "write",
        "run" => "run",
        _ => "read",
    };
    pol["webCloud"][lv] == json!(true)
}

/// network for a local Pi child of a project (read from the policy file: no lock needed; no file = today's offline)
pub fn local_network(cfg: &Config, kind: &crate::core::LiveKind) -> bool {
    let Some(pid) = kind.project() else { return false };
    read_json(&policy_file(cfg, pid)).map(|v| v["localNetwork"] == json!(true) && v["locked"] != json!(true)).unwrap_or(false)
}
/// a policy value from the file (adapters and Rust paths that cannot take the lock)
pub fn file_value(cfg: &Config, pid: &str, key: &str) -> Value {
    read_json(&policy_file(cfg, pid)).map(|v| v[key].clone()).unwrap_or(Value::Null)
}

impl Shared {
    pub fn policy_effective(&self, pid: &str) -> Value {
        let app = app_values(&self.cfg);
        let rec = self.lock().projects.recs.get(pid).cloned().unwrap_or(json!({}));
        let forced = self.forced_rec(&rec);
        let mut v = effective(&app, &rec, forced);
        if self.no_web(&rec) {
            v["onDecline"]["on"] = json!(false);
            v["localWeb"] = json!("off");
        }
        v
    }
    /// the models of a project whose folder is private, or holds a private one, send no question to the web:
    /// their worktrees are elsewhere, so it has to be decided here, by the project's own folder (lookup.rs)
    fn no_web(&self, rec: &Value) -> bool {
        self.forced_rec(rec)
    }
    /// the file the adapters and guards read (rewritten on every change and before a child starts)
    pub fn write_policy_file(&self, pid: &str) -> PathBuf {
        let f = policy_file(&self.cfg, pid);
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::write(&f, self.policy_effective(pid).to_string());
        f
    }
    /// the Policies tab: each policy with its value, where it comes from, its effect, and whether it is locked
    pub fn policies_view(&self, pid: Option<&str>) -> Value {
        let app = app_values(&self.cfg);
        let (rec, forced) = match pid {
            Some(p) => {
                let rec = self.lock().projects.recs.get(p).cloned().unwrap_or(json!({}));
                let forced = self.forced_rec(&rec);
                (Some(rec), forced)
            }
            None => (None, false),
        };
        let mut eff = match &rec {
            Some(r) => effective(&app, r, forced),
            None => app.clone(),
        };
        let no_web = rec.as_ref().is_some_and(|r| self.no_web(r));
        if no_web {
            eff["onDecline"]["on"] = json!(false);
            eff["localWeb"] = json!("off");
        }
        let list: Vec<Value> = KEYS
            .iter()
            .map(|k| {
                let own = rec.as_ref().map(|r| !r["policies"][*k].is_null() && r["policies"][*k] != json!({})).unwrap_or(false);
                let locked = forced && LOCKED_KEYS.contains(k) || no_web && matches!(*k, "localWeb" | "onDecline");
                json!({"key": k, "title": title(k), "value": eff[*k], "appDefault": app[*k], "projectSet": own, "locked": locked,
                    "lockReason": if locked { json!(LOCK_REASON) } else { Value::Null }, "effect": effect(k, &eff[*k])})
            })
            .collect();
        let log = match &rec {
            Some(r) => r["policyLog"].clone(),
            None => read_json(&app_file(&self.cfg)).map(|f| f["log"].clone()).unwrap_or(json!([])),
        };
        // (what this project's chats begin with, and where a step is not there: freedom.rs)
        let begins = match (pid, &rec) {
            (Some(p), Some(r)) => {
                let (dir, c) = (PathBuf::from(str_of(r, "folder")), self.lock());
                let (own, shut) = (crate::freedom::begins(&c.projects, p), crate::freedom::locked(&c.projects, p));
                drop(c);
                let no = crate::freedom::no_auto(&self.cfg, &dir);
                json!({"own": own.map(|f| f.word()), "all": self.freedom_all().word(), "noAuto": no, "noPlus": crate::freedom::no_plus(&self.cfg, &dir, shut).or(no), "plain": self.nocode_all()})
            }
            _ => Value::Null,
        };
        json!({"list": list, "locked": forced, "lockReason": if forced { json!(LOCK_REASON) } else { Value::Null }, "cloudRolesLocked": forced, "log": log, "begins": begins})
    }

    /// the owner changes one policy for a project (null: back to the app default); locked keys are refused. Of the tools only those
    /// that are named change
    pub fn project_policy_set(self: &Arc<Self>, pid: &str, key: &str, value: &Value) -> Result<Value, String> {
        self.policy_set_as(pid, key, value, "owner")
    }
    /// the same, logged with who did it ("owner", or "owner (playbook X)" when the owner applied a playbook)
    pub fn policy_set_as(self: &Arc<Self>, pid: &str, key: &str, value: &Value, by: &str) -> Result<Value, String> {
        let folder = self.lock().projects.recs.get(pid).map(|r| str_of(r, "folder").to_string()).ok_or("unknown project")?;
        let forced = self.forced_local(Path::new(&folder)) || matches!(key, "localWeb" | "onDecline") && self.no_web(&json!({"folder": folder}));
        if !KEYS.contains(&key) {
            return Err(format!("Unknown policy \"{}\".", key));
        }
        let v = if value.is_null() { Value::Null } else { norm_value(key, value)? };
        if forced && LOCKED_KEYS.contains(&key) {
            let off = norm_value(key, &defaults()[key]).unwrap_or(Value::Null);
            if !v.is_null() && v != off {
                return Err(format!("{} is locked on this project ({}).", title(key), LOCK_REASON));
            }
        }
        let before = self.policy_effective(pid)[key].clone();
        self.with_proj(pid, |r| {
            if !r["policies"].is_object() {
                r["policies"] = json!({});
            }
            if v.is_null() {
                r["policies"].as_object_mut().unwrap().remove(key);
            } else {
                r["policies"][key] = over(key, &r["policies"][key], v.clone());
            }
            if !r["policyLog"].is_array() {
                r["policyLog"] = json!([]);
            }
            let a = r["policyLog"].as_array_mut().unwrap();
            a.push(json!({"at": now_ms(), "by": by, "key": key, "from": before, "to": if v.is_null() { json!("app default") } else { v.clone() }, "scope": "project"}));
            let n = a.len();
            if n > KEEP_LOG {
                a.drain(..n - KEEP_LOG);
            }
            Ok(())
        })?;
        self.write_policy_file(pid);
        // (every page that shows them reads them again, whoever changed them)
        self.emit(json!({"t": "policies", "pid": pid}));
        Ok(self.policies_view(Some(pid)))
    }

    /// the owner changes an app-wide default (Settings); every project without its own value follows it
    pub fn app_policy_set(self: &Arc<Self>, key: &str, value: &Value) -> Result<Value, String> {
        let v = norm_value(key, value)?;
        let f = app_file(&self.cfg);
        let mut cur = crate::store::read_to_change(&f, Value::is_object)?.unwrap_or(json!({"values": {}, "log": []}));
        let before = app_values(&self.cfg)[key].clone();
        if !cur["values"].is_object() {
            cur["values"] = json!({});
        }
        cur["values"][key] = over(key, &cur["values"][key], v.clone());
        if !cur["log"].is_array() {
            cur["log"] = json!([]);
        }
        cur["log"].as_array_mut().unwrap().push(json!({"at": now_ms(), "by": "owner", "key": key, "from": before, "to": v, "scope": "app"}));
        crate::store::save_state(&f, &cur).map_err(|e| e.to_string())?;
        let pids: Vec<String> = self.lock().projects.recs.keys().cloned().collect();
        for p in pids {
            self.write_policy_file(&p);
        }
        self.emit_projects();
        self.emit(json!({"t": "policies", "pid": ""}));
        Ok(self.policies_view(None))
    }
}

/// what became of a declined task that the owner gave to somebody else: who got it last, and how that stands
pub fn since(rec: &Value, refusal: &Value) -> Option<(String, String)> {
    let n = refusal["reassigned"].as_array()?.last()?;
    let s = rec["subs"].as_array()?.iter().find(|s| s["call"] == json!("owner-reassign") && s["role"] == n["role"] && s["created"].as_u64() >= n["at"].as_u64())?;
    Some((str_of(n, "role").to_string(), str_of(s, "status").to_string()))
}
/// ... in words
pub fn since_say(who: &str, how: &str) -> String {
    match how {
        "done" => format!("Done since by the role {}", who),
        "queued" | "working" | "waiting" => format!("The role {} is at it now", who),
        "refused" => format!("The role {} declined it too", who),
        _ => format!("The role {} got it and did not finish it", who),
    }
}

impl Shared {
    /// the owner's Reassign on a declined task: the refusal stays on record (shown first in the window), the owner picks a
    /// role and may edit the brief, and Vabrik runs it. Only the owner reaches this (no model tool calls it); models
    /// still cannot re-send a declined task, and nothing is ever rerouted automatically.
    pub fn project_reassign(self: &Arc<Self>, pid: &str, task_id: &str, role: &str, brief: Option<&str>) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let refusal = rec["refused"].as_array().and_then(|a| a.iter().rev().find(|x| x["taskId"] == json!(task_id) || x["sub"] == json!(task_id)).cloned()).ok_or("That task was not declined.")?;
        let role_v = rec["roster"].as_array().and_then(|a| a.iter().find(|r| str_of(r, "name").eq_ignore_ascii_case(role.trim())).cloned()).ok_or_else(|| format!("There is no role \"{}\".", role))?;
        // a cloud model never runs on a local-only folder (the data boundary is checked again when it starts)
        let task = brief.map(str::trim).filter(|b| !b.is_empty()).map(String::from).unwrap_or_else(|| str_of(&refusal, "task").to_string());
        let key = crate::notes::mkey(&role_v["model"]);
        let label = self.labels().get(&key).cloned().unwrap_or(key);
        let edited = task.trim() != str_of(&refusal, "task").trim();
        let sub0 = str_of(&refusal, "sub").to_string();
        let tid = rec["board"].as_array().and_then(|a| a.iter().find(|t| t["subs"].as_array().map(|s| s.iter().any(|x| x == &json!(sub0))).unwrap_or(false)).map(|t| str_of(t, "id").to_string()));
        let at = now_ms();
        let rname = str_of(&role_v, "name").to_string();
        let note = json!({"at": at, "by": "owner", "role": rname, "model": role_v["model"], "modelLabel": label, "briefEdited": edited, "refusal": refusal["reason"], "refusedBy": refusal["role"], "refusedModel": refusal["modelLabel"]});
        let tid2 = tid.clone();
        self.with_proj(pid, |r| {
            if let Some(x) = r["refused"].as_array_mut().and_then(|a| a.iter_mut().rev().find(|x| x["sub"] == json!(sub0))) {
                if !x["reassigned"].is_array() {
                    x["reassigned"] = json!([]);
                }
                x["reassigned"].as_array_mut().unwrap().push(note.clone());
            }
            if let Some(t) = tid2.as_deref().and_then(|t| crate::board::task_mut(r, t)) {
                if !t["reassigned"].is_array() {
                    t["reassigned"] = json!([]);
                }
                t["reassigned"].as_array_mut().unwrap().push(note.clone());
                t["brief"] = json!(task.chars().take(20000).collect::<String>());
                crate::board::set_status(t, "queued", "owner", &format!("reassigned by owner to {} ({}); declined before by {} ({}): {}", rname, str_of(&note, "modelLabel"), str_of(&refusal, "role"), str_of(&refusal, "modelLabel"), crate::projects::one_line(str_of(&refusal, "reason"), 200)));
            }
            let n = r["decisionSeq"].as_u64().unwrap_or(0) + 1;
            r["decisionSeq"] = json!(n);
            if !r["decisions"].is_array() {
                r["decisions"] = json!([]);
            }
            r["decisions"].as_array_mut().unwrap().push(json!({"id": format!("dec-{}", n), "decision": format!("reassigned by owner: {} to {} ({}){}", task_id, rname, str_of(&note, "modelLabel"), if edited { ", brief edited" } else { "" }),
                "reason": format!("declined by {} ({}): {}", str_of(&refusal, "role"), str_of(&refusal, "modelLabel"), str_of(&refusal, "reason")), "task": tid2, "at": at, "by": "owner", "kind": "reassign"}));
            Ok(())
        })?;
        let contract = crate::board::contract_for(&rec, &rname).cloned();
        let done = tid.as_deref().and_then(|t| rec["board"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(t)).map(|x| str_of(x, "done").to_string()))).unwrap_or_default();
        let spec = crate::projects::SubSpec { pid: pid.into(), parent: str_of(&refusal, "parent").into(), role: role_v, task, files: vec![], kind: "delegate".into(), call: "owner-reassign".into(),
            via: None, step: None, board: tid.clone(), done, contract, sess_dir: None, base: None, from: None, folder: None, fresh: false, stops: self.stops_of(str_of(&refusal, "parent")), passed: vec![], cloud: None, ..Default::default() };
        let me = self.clone();
        let p2 = pid.to_string();
        std::thread::spawn(move || {
            let fin = me.run_sub(spec.clone());
            let _ = me.holdout_after_work("orchestrator", &p2, &fin);
            me.take_in(&spec, &fin);
            me.emit_projects();
        });
        self.emit(json!({"t": "notice", "sid": refusal["parent"], "level": "info", "text": format!("You reassigned the declined task {} to {} ({}).", task_id, rname, str_of(&note, "modelLabel"))}));
        self.emit_projects();
        self.project_get(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declined_task_says_what_became_of_it() {
        let rec = json!({"subs": [{"role": "smith", "call": "c-1", "created": 60, "status": "done"}, {"role": "smith", "call": "owner-reassign", "created": 20, "status": "failed"},
            {"role": "smith", "call": "owner-reassign", "created": 51, "status": "done"}]});
        let of = |r: Value| since(&rec, &json!({"reassigned": r}));
        assert_eq!(of(json!([{"role": "smith", "at": 10}, {"role": "smith", "at": 50}])), Some(("smith".into(), "done".into())));
        assert_eq!(of(json!([{"role": "smith", "at": 10}])).unwrap().1, "failed");
        assert_eq!((of(json!([])), of(Value::Null), of(json!([{"role": "potter", "at": 1}]))), (None, None, None));
        assert_eq!((since_say("smith", "done"), since_say("smith", "working")), ("Done since by the role smith".into(), "The role smith is at it now".into()));
    }
    #[test]
    fn effective_and_locks() {
        let app = defaults();
        let rec = json!({"policies": {"webCloud": {"read": true}, "gitCommit": true, "localNetwork": true}});
        let e = effective(&app, &rec, false);
        assert!(web_for(&e, "read") && !web_for(&e, "write") && e["gitCommit"] == json!(true) && e["localNetwork"] == json!(true));
        let l = effective(&app, &rec, true);
        assert!(!web_for(&l, "read") && l["localNetwork"] == json!(false) && l["gitCommit"] == json!(true) && l["locked"] == json!(true));
        assert!(norm_value("gitCommit", &json!("yes")).is_err() && norm_value("nope", &json!(true)).is_err());
        assert!(effect("webCloud", &json!({"read": false})).contains("cannot use the web"));
        // the tools: on until switched off; a project's own choice stands over the app's, tool by tool; a tool that came later is on
        assert!(app["tools"]["open_document"] == json!(true) && norm_value("tools", &json!(false)).is_err());
        let e = effective(&app, &json!({"policies": {"tools": {"open_document": false, "no_such": true}}}), false);
        assert!(e["tools"]["open_document"] == json!(false) && e["tools"]["look_closer"] == json!(true) && e["tools"]["no_such"].is_null());
        // the memory of a project is off until somebody switches it on
        let with = |app: Value, own: Value| effective(&json!({"tools": over("tools", &defaults()["tools"], app)}), &json!({"policies": {"tools": own}}), false)["tools"].clone();
        for (app, own, want) in [(json!({}), json!({}), false), (json!({}), json!({"remember": true}), true), (json!({"remember": true}), json!({}), true), (json!({"remember": true}), json!({"remember": false}), false), (json!({"remember": true}), json!({"subtitles": false}), true)] {
            assert_eq!(with(app.clone(), own.clone())["remember"], json!(want), "{} {}", app, own);
        }
        assert!(with(json!({"ask_table": false}), json!({"remember": true}))["ask_table"] == json!(false), "one choice of a project does not fix the others");
        assert!(!effect("tools", &defaults()["tools"]).contains("switched off") && effect("tools", &with(json!({}), json!({"ask_table": false}))).contains("One is switched off"));
    }
}
