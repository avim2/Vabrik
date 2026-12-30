// Devin adapter (the plan through the program's own
// sign-in, never an API key). A Devin role (architect, dispatcher or sub-agent) is a child that speaks Pi's RPC protocol, like a
// Claude, Gemini or Codex one: desk\extensions\devin-rpc.mjs runs `devin acp` once per turn and maps its updates to Pi's.
//
// Devin gets no hands of its own here: its tools for files, commands, the web and the screen are shut (devin-rpc.mjs says how, three
// times over), and it works through the tools the adapter serves, each behind Vabrik's rules and approval cards.
// Its models are the ones the program itself names for this account (`devin models list`): a company's list is another one than a
// private person's. Cognition's own are in Vabrik's menus from the start, the others when the owner ticks them on the Setup page.
// Vabrik's part of it lies in <Vabrik root>\state\devin: the list, what was ticked, the settings of a run and the conversations.
// The sign-in is the program's own, in the Windows account, and Vabrik never reads it.
use crate::core::{Shared, SpawnOpts};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::RwLock;

pub const LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
pub const NOT_SIGNED_IN: &str = "Devin is not signed in on this PC";
/// (it has no command that says it)
pub const NO_COUNT: &str = "Devin's program does not say how much of your plan is used. Its website does";
pub const NOT_HERE: &str = "Devin is not on this PC yet";
/// the maker's own page with its program (looked at on 28 Dec 2026)
pub const PAGE: &str = "https://docs.devin.ai/cli";

/// one model as the program named it
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub id: String,
    pub label: String,
    pub context: u64,
    /// the efforts it has, lowest first
    pub levels: Vec<String>,
    /// the names of its plain variants (never the ones that cost more for being faster)
    pub uids: Vec<String>,
    /// "Free", "Low cost", "High cost": the program's own words
    pub cost: String,
}
static KNOWN: RwLock<Vec<Model>> = RwLock::new(Vec::new());
/// what the owner ticked; None: Cognition's own
static TICKED: RwLock<Option<Vec<String>>> = RwLock::new(None);

/// the maker's own models: in the menus without anybody ticking them
fn own(id: &str) -> bool {
    id == "adaptive" || id.starts_with("swe-")
}
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 80 && id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) && !id.starts_with('-')
}
/// `devin models list --format json`: a family is one model for Vabrik, its variants are the efforts
pub fn parse_models(v: &Value) -> Vec<Model> {
    let mut out: Vec<Model> = vec![];
    for f in v["families"].as_array().into_iter().flatten() {
        let (id, label) = (str_of(f, "slug"), crate::projects::one_line(str_of(f, "family_label"), 60));
        // (a pair of two models that work together is a choice among hundreds: not one entry of a menu)
        if !id_ok(id) || label.is_empty() || id == "fusion" || out.iter().any(|m| m.id == id) {
            continue;
        }
        let plain: Vec<&Value> = f["variants"].as_array().into_iter().flatten().filter(|v| {
            let u = str_of(v, "model_uid");
            id_ok(u) && !["-priority", "-lightning", "-fast", "-1m", "-thinking"].iter().any(|e| u.ends_with(e))
        }).collect();
        let Some(first) = plain.first() else { continue };
        let end = |u: &str| u.rsplit('-').next().unwrap_or("").to_string();
        let have: Vec<String> = plain.iter().map(|v| end(str_of(v, "model_uid"))).collect();
        out.push(Model {
            id: id.into(),
            label,
            context: plain.iter().filter_map(|v| v["max_context_tokens"].as_u64()).min().unwrap_or(200_000),
            levels: LEVELS.iter().filter(|l| have.iter().any(|h| h == *l)).map(|l| l.to_string()).collect(),
            uids: plain.iter().map(|v| str_of(v, "model_uid").to_string()).collect(),
            cost: crate::projects::one_line(str_of(first, "cost_tier"), 30),
        });
    }
    out
}
fn model_json(m: &Model) -> Value {
    json!({"id": m.id, "label": m.label, "context": m.context, "levels": m.levels, "uids": m.uids, "cost": m.cost})
}
fn model_of(v: &Value) -> Option<Model> {
    let words = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>();
    let m = Model { id: str_of(v, "id").into(), label: str_of(v, "label").into(), context: v["context"].as_u64()?, levels: words("levels"), uids: words("uids"), cost: str_of(v, "cost").into() };
    (id_ok(&m.id) && !m.label.is_empty()).then_some(m)
}
fn list_file(cfg: &Config) -> PathBuf {
    cfg.devin_home.join("models.json")
}
fn ticked_file(cfg: &Config) -> PathBuf {
    cfg.devin_home.join("ticked.json")
}
/// what was known the last time, before the program is asked again
pub fn load(cfg: &Config) {
    let l: Vec<Model> = read_json(&list_file(cfg)).and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().filter_map(model_of).collect();
    *KNOWN.write().unwrap_or_else(|e| e.into_inner()) = l;
    let t = read_json(&ticked_file(cfg)).and_then(|v| v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()));
    *TICKED.write().unwrap_or_else(|e| e.into_inner()) = t;
}
pub fn known() -> Vec<Model> {
    KNOWN.read().unwrap_or_else(|e| e.into_inner()).clone()
}
/// the ones in Vabrik's menus
pub fn models() -> Vec<Model> {
    let t = TICKED.read().unwrap_or_else(|e| e.into_inner()).clone();
    known().into_iter().filter(|m| t.as_ref().map(|t| t.contains(&m.id)).unwrap_or_else(|| own(&m.id))).collect()
}
pub fn card_id(model: &str) -> String {
    format!("devin:{}", model)
}
/// (also one that is not ticked any more: a chat that began with it keeps its name)
pub fn label_of(model: &str) -> Option<String> {
    known().into_iter().find(|m| m.id == model).map(|m| m.label)
}
fn first_level(m: &Model) -> &str {
    m.levels.iter().find(|l| *l == "medium").or(m.levels.first()).map(String::as_str).unwrap_or("medium")
}
/// (also one that is not ticked any more: a chat or a role that has it goes on)
pub fn card(model: &str) -> Option<Value> {
    let m = known().into_iter().find(|m| m.id == model)?;
    Some(json!({"id": card_id(model), "provider": "devin", "label": m.label, "valid": true, "uids": m.uids,
        "api": {"modelId": model, "contextWindow": m.context, "reasoning": !m.levels.is_empty(), "thinkingLevels": m.levels, "effortDefault": first_level(&m)}}))
}
/// its rows in the catalogue
pub fn rows(st: &Value) -> Vec<Value> {
    let l = models();
    let row = |id: &str, label: &str, levels: &[String], first: &str, cost: &str| {
        json!({"provider": "devin", "id": id, "label": label, "enabled": true, "badge": "cloud", "providerName": "Devin", "signin": st["state"], "signinText": st["text"], "levels": levels, "effortDefault": first,
            "cost": if cost.is_empty() { String::new() } else { format!("{} with Devin", cost) }})
    };
    // (before its program was ever asked there is one row, so that the sign-in has a place to stand)
    if l.is_empty() {
        return vec![row("swe-2.1", "SWE-2.1", &[], "medium", "")];
    }
    l.iter().map(|m| row(&m.id, &m.label, &m.levels, first_level(m), &m.cost)).collect()
}

/// where the owner's copy of the program is: Vabrik's own folder, where its maker's installer puts it, or anywhere Windows finds it
pub fn find(llm: &Path) -> PathBuf {
    let exe = format!("devin{}", crate::os::EXE);
    let own = llm.join("runtime/devin/bin").join(&exe);
    let me = crate::os::home().unwrap_or_default();
    let la = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| me.join(".local/share"));
    [own.clone(), la.join("devin/cli/bin").join(&exe), la.join("devin/bin").join(&exe), me.join(".local/bin").join(&exe)].into_iter().find(|p| p.is_file()).or_else(|| on_path(&exe)).unwrap_or(own)
}

/// the program (or a test's stand-in under node), with an environment of its own: no key, no setting of another Devin
pub(crate) fn cli_command(cfg: &Config) -> Command {
    let b = &cfg.devin_now();
    let ext = b.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut c = if ext == "mjs" || ext == "js" {
        let mut c = Command::new(&cfg.node);
        c.arg(b);
        c
    } else {
        Command::new(b)
    };
    apply_clean_env(&mut c, cfg);
    for (k, _) in std::env::vars().filter(|(k, _)| ["DEVIN", "WINDSURF", "COGNITION"].iter().any(|p| k.to_uppercase().starts_with(p))) {
        c.env_remove(k);
    }
    if cfg.test_mode {
        c.env("FAKE_DEVIN_HOME", &cfg.devin_home);
    }
    hidden(&mut c);
    c
}

/// `devin auth status`: only yes or no is kept. The text can name the person, so it is judged here and never kept or shown
pub fn parse_status(code: Option<i32>, out: &str) -> bool {
    let low = out.to_lowercase();
    code == Some(0) && !["not logged in", "not signed in", "logged out", "not authenticated"].iter().any(|n| low.contains(n))
}

/// the sign-in check (sends no prompt): signed-in | not-signed-in | missing | error
pub fn check_status(cfg: &Config) -> Value {
    let st = |state: &str, text: String| json!({"state": state, "text": text, "at": now_ms()});
    if !cfg.devin_now().is_file() {
        return st("missing", NOT_HERE.into());
    }
    let _ = std::fs::create_dir_all(&cfg.devin_home);
    let mut c = cli_command(cfg);
    c.args(["auth", "status"]).current_dir(&cfg.devin_home);
    match crate::claude::run_with_timeout(c, 20000) {
        Ok((code, out)) if parse_status(code, &out) => st("signed-in", "Devin: signed in".into()),
        Ok(_) => st("not-signed-in", NOT_SIGNED_IN.into()),
        Err(e) => st("error", format!("Devin: the sign-in check failed ({})", e)),
    }
}
/// ask the program for this account's models, and keep them. Nothing changes when it does not answer
fn ask_models(cfg: &Config) -> bool {
    let mut c = cli_command(cfg);
    c.args(["models", "list", "--format", "json"]).current_dir(&cfg.devin_home);
    let Ok((Some(0), out)) = crate::claude::run_with_timeout(c, 30000) else { return false };
    let l = out.find('{').and_then(|i| serde_json::Deserializer::from_str(&out[i..]).into_iter::<Value>().next()).and_then(|r| r.ok()).map(|v| parse_models(&v)).unwrap_or_default();
    if l.is_empty() {
        return false;
    }
    let _ = write_json(&list_file(cfg), &json!(l.iter().map(model_json).collect::<Vec<_>>()));
    *KNOWN.write().unwrap_or_else(|e| e.into_inner()) = l;
    true
}

/// take a conversation out of the store Vabrik gave the program (listen.rs, forget: the chat was deleted)
pub fn forget(cfg: &Config, id: &str) {
    if !id_ok(id) || !cfg.devin_now().is_file() {
        return;
    }
    let mut c = cli_command(cfg);
    c.args(["rm", id, "--force"]).current_dir(&cfg.devin_home).env("DEVIN_SESSIONS_DIR", cfg.devin_home.join("sessions"));
    std::thread::spawn(move || {
        let _ = crate::claude::run_with_timeout(c, 20000);
    });
}

impl Shared {
    pub fn devin_status(&self) -> Value {
        self.devin.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    /// run the sign-in check now, ask for the models when it is signed in, and tell the window
    pub fn devin_check(&self) -> Value {
        load(&self.cfg);
        let v = check_status(&self.cfg);
        if v["state"] == json!("signed-in") {
            ask_models(&self.cfg);
        }
        *self.devin.lock().unwrap_or_else(|e| e.into_inner()) = v.clone();
        let cat = self.catalogue();
        self.emit(json!({"t": "catalogue", "list": cat}));
        v
    }
    /// before a Devin child starts: signed in, or the owner sees why not (Vabrik never signs in itself)
    pub fn devin_ready(&self) -> Result<(), String> {
        if self.devin_status()["state"] == json!("signed-in") {
            return Ok(());
        }
        let st = self.devin_check();
        if st["state"] == json!("signed-in") { Ok(()) } else { Err(str_of(&st, "text").to_string()) }
    }
    /// every model of the account, with a mark on those in the menus: [{id, label, context, cost, on}]
    pub fn devin_models_view(&self) -> Vec<Value> {
        let on: Vec<String> = models().into_iter().map(|m| m.id).collect();
        known().iter().map(|m| { let mut v = model_json(m); v["on"] = json!(on.contains(&m.id)); v }).collect()
    }
    /// put one of them into the menus, or take it out. No role and no chat changes by it
    pub fn devin_tick(&self, id: &str, on: bool) -> Result<Vec<Value>, String> {
        if !known().iter().any(|m| m.id == id) {
            return Err("Devin does not name this model.".into());
        }
        let mut l: Vec<String> = models().into_iter().map(|m| m.id).filter(|x| x != id).collect();
        if on {
            l.push(id.into());
        }
        if l.is_empty() {
            return Err("One of them has to stay in the menus.".into());
        }
        write_json(&ticked_file(&self.cfg), &json!(l)).map_err(|e| e.to_string())?;
        *TICKED.write().unwrap_or_else(|e| e.into_inner()) = Some(l);
        self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        Ok(self.devin_models_view())
    }

    /// the adapter child for a Devin card: node desk\extensions\devin-rpc.mjs, its settings in OD_DEVIN_CONF
    /// (the per-project provider switch is checked by spawn_pi, which holds the core lock)
    pub(crate) fn devin_command(&self, card: &Value, cwd: &str, file: Option<&str>, thinking: Option<&str>, opts: &SpawnOpts) -> Result<Command, String> {
        let cfg = &self.cfg;
        let bin = cfg.devin_now();
        if self.devin_status()["state"] != json!("signed-in") || !bin.is_file() {
            let v = check_status(cfg);
            *self.devin.lock().unwrap_or_else(|e| e.into_inner()) = v.clone();
            if v["state"] != json!("signed-in") {
                return Err(str_of(&v, "text").to_string());
            }
        }
        let ed = crate::projects::ext_dir(cfg);
        let shim = ed.join("devin-rpc.mjs");
        for f in [&shim, &ed.join("devin-hook.mjs"), &ed.join("devin-tools.mjs")] {
            if !f.is_file() {
                return Err(format!("Vabrik's Devin adapter is missing: {}", f.display()));
            }
        }
        let rc = opts.claude.clone().unwrap_or(json!({"perm": "read", "odTools": []}));
        let _ = std::fs::create_dir_all(&cfg.devin_home);
        let pol = opts.kind.record().map(|pid| crate::policies::policy_file(cfg, pid).to_string_lossy().into_owned());
        let bash = crate::os::bash_in(&cfg.llm_root);
        let conf = json!({"policyFile": pol, "holdoutDir": crate::holdout::root(cfg).to_string_lossy(), "bin": bin.to_string_lossy(), "node": cfg.node.to_string_lossy(), "home": cfg.devin_home.to_string_lossy(),
            "levels": LEVELS, "bash": if bash.is_file() { json!(bash.to_string_lossy()) } else { Value::Null }, "cwd": cwd,
            "sessionDir": opts.session_dir.clone().unwrap_or_else(|| cfg.sessions_dir.clone()).to_string_lossy(), "sessionFile": file, "append": rc["append"], "rosterFile": rc["rosterFile"], "notesFile": rc["notesFile"],
            "memoryFile": rc["memoryFile"], "mindFile": rc["mindFile"], "boardFile": rc["boardFile"], "odTools": rc["odTools"], "toolbox": crate::toolbox::way::offer_in(cfg, cwd, 2400), "mainFolder": rc["mainFolder"], "steers": matches!(opts.kind, crate::core::LiveKind::Plain | crate::core::LiveKind::Orch { .. }), "ownerChat": opts.kind == crate::core::LiveKind::Plain, "stateDir": cfg.state_dir.to_string_lossy(),
            "model": card["api"]["modelId"], "uids": card["uids"], "label": card["label"], "contextWindow": card["api"]["contextWindow"], "thinking": thinking.unwrap_or(str_of(&card["api"], "effortDefault")), "perm": rc["perm"], "webAs": rc["webAs"]});
        let mut cmd = Command::new(&cfg.node);
        cmd.arg(&shim).current_dir(cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, cfg);
        cmd.env("OD_DEVIN_CONF", conf.to_string());
        hidden(&mut cmd);
        Ok(cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_is_one_model_and_the_dearer_speeds_are_left_out() {
        let v = |u: &str, c: &str, k: u64| json!({"model_uid": u, "label": u, "cost_tier": c, "max_context_tokens": k});
        let l = parse_models(&json!({"families": [
            {"family_label": "SWE-2.1", "slug": "swe-2.1", "variants": [v("swe-2-1-medium", "Free", 262144), v("swe-2-1", "Free", 262144), v("swe-2-1-low", "Free", 262144), v("swe-2-1-xhigh", "Free", 262144), v("swe-2-1-medium-priority", "High cost", 262144), v("swe-2-1-lightning", "Med cost", 262144)]},
            {"family_label": "GLM-5.2", "slug": "glm-5.2", "variants": [v("glm-5-2", "Low cost", 200000), v("glm-5-2-max", "Low cost", 200000), v("glm-5-2-1m", "Low cost", 1000000)]},
            {"family_label": "Adaptive", "slug": "adaptive", "variants": [{"model_uid": "adaptive", "label": "Adaptive"}]},
            {"family_label": "Fusion", "slug": "fusion", "variants": [v("fusion-a", "High cost", 1000000)]},
            {"family_label": "Bad", "slug": "--bypass", "variants": [v("bad", "Free", 1)]},
            {"family_label": "Only dear", "slug": "dear", "variants": [v("dear-fast", "High cost", 1)]}]}));
        assert_eq!(l.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["swe-2.1", "glm-5.2", "adaptive"]);
        assert_eq!((l[0].levels.join(" "), l[0].uids.len(), l[0].cost.as_str(), l[0].context), ("low medium xhigh".into(), 4, "Free", 262144));
        assert_eq!((l[1].levels.join(" "), l[1].context, l[2].levels.len(), l[2].context), ("max".into(), 200000, 0, 200_000));
        assert_eq!(l.iter().filter_map(|m| model_of(&model_json(m))).collect::<Vec<_>>(), l);
        assert!(own("swe-2.1") && own("adaptive") && !own("glm-5.2") && first_level(&l[1]) == "max");
    }

    #[test]
    fn signed_in_is_a_plain_yes() {
        assert!(parse_status(Some(0), "Logged in as somebody"));
        assert!(!parse_status(Some(0), "Not logged in. Run devin auth login") && !parse_status(Some(1), "Logged in as somebody") && !parse_status(None, ""));
    }
}
