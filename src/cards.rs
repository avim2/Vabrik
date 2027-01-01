// Model cards (cards\<id>.json): validation with the exact messages of the old app, loading, and the UI view.
use crate::util::{js_string, read_json};
use serde_json::{json, Value};
use std::path::Path;

pub const LEVELS: [&str; 6] = ["off", "minimal", "low", "medium", "high", "xhigh"];
pub const DEFAULT_LEVELS: [&str; 4] = ["off", "low", "high", "xhigh"];
const BANNED: [&str; 8] = ["--host", "--port", "-m", "--model", "--api-key", "--api-key-file", "--ssl-key-file", "--ssl-cert-file"];
const LOOPBACK: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];

/// Number.isInteger(v) && lo <= v <= hi
pub fn is_int(v: Option<&Value>, lo: f64, hi: f64) -> bool {
    match v.and_then(Value::as_f64) {
        Some(f) => f.fract() == 0.0 && f >= lo && f <= hi,
        None => false,
    }
}

/// ^[A-Za-z0-9][A-Za-z0-9._-]*$
pub fn name_ok(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(c) if c.is_ascii_alphanumeric() => it.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')),
        _ => false,
    }
}

/// ^[A-Za-z0-9][\w.:-]*$
fn model_id_ok(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(c) if c.is_ascii_alphanumeric() => it.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-')),
        _ => false,
    }
}

fn non_blank(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).map(|s| !s.trim().is_empty()).unwrap_or(false)
}

/// the small model for the processor of any PC (updates\parts.py). A PC that has only this one is not set up yet, and another model goes before it
pub fn packed(c: &Value) -> bool {
    c["packed"] == json!(true)
}
/// "" when the card is acceptable, else the reason it is not
pub fn card_error(c: &Value, base: &str, test_mode: bool) -> String {
    let Some(o) = c.as_object() else { return "file is not a JSON object".into() };
    let id = o.get("id").and_then(Value::as_str);
    let Some(id) = id.filter(|s| name_ok(s)) else {
        return "id is missing or has characters other than letters, digits, . _ -".into();
    };
    if id != base {
        return format!("id \"{}\" does not match the file name \"{}.json\"", id, base);
    }
    for k in ["label", "description"] {
        if !non_blank(o.get(k)) {
            return format!("{} is missing", k);
        }
    }
    let server = o.get("server");
    let sv_cmd = server.and_then(|s| s.get("command"));
    if o.contains_key("command") || sv_cmd.is_some() {
        if !test_mode {
            return "a \"command\" field is only allowed in test mode".into();
        }
        if o.contains_key("command") {
            return "\"command\" belongs inside \"server\"".into();
        }
    }
    let kind = o.get("kind");
    match kind.and_then(Value::as_str) {
        Some("llama-server") => {
            let Some(sv) = server.and_then(Value::as_object) else { return "server block is missing".into() };
            if !is_int(sv.get("port"), 1024.0, 65535.0) {
                return "server.port must be a whole number from 1024 to 65535".into();
            }
            match sv.get("command") {
                None => {
                    if !sv.get("build").and_then(Value::as_str).map(name_ok).unwrap_or(false) {
                        return "server.build must be a folder name under the main folder".into();
                    }
                    if !non_blank(sv.get("model")) {
                        return "server.model (gguf path) is missing".into();
                    }
                    if sv.get("mmproj").is_some_and(|m| !m.is_string()) {
                        return "server.mmproj must be the path of the model's picture part".into();
                    }
                }
                Some(cmd) => {
                    if !cmd.is_string() {
                        return "server.command must be a string".into();
                    }
                }
            }
            let mut args: Vec<String> = vec![];
            if let Some(a) = sv.get("args") {
                let ok = a.as_array().map(|l| l.iter().all(|x| x.is_string() || x.is_number())).unwrap_or(false);
                if !ok {
                    return "server.args must be a list of strings".into();
                }
                args = a.as_array().unwrap().iter().map(js_string).collect();
            }
            if sv.get("command").is_none() {
                for a in &args {
                    let head = a.split('=').next().unwrap_or("");
                    if BANNED.contains(&head) {
                        return format!("server.args may not contain {} (the app sets it)", head);
                    }
                }
            }
            if let Some(e) = sv.get("env") {
                let ok = e.as_object().map(|m| m.values().all(Value::is_string)).unwrap_or(false);
                if !ok {
                    return "server.env must map names to strings".into();
                }
            }
        }
        Some("endpoint") => {
            let raw = o.get("endpoint").and_then(|e| e.get("baseUrl")).and_then(Value::as_str);
            let Some(u) = raw.and_then(|s| url::Url::parse(s).ok()) else {
                return "endpoint.baseUrl is missing or not a URL".into();
            };
            let host = u.host_str().unwrap_or("").to_string();
            if !matches!(u.scheme(), "http" | "https") || !u.username().is_empty() || u.password().is_some() || !LOOPBACK.contains(&host.as_str()) {
                let shown = if host.is_empty() { "that host".to_string() } else { host };
                return format!(
                    "endpoint.baseUrl must be a loopback address (127.0.0.1, localhost or [::1]); {} is refused",
                    shown
                );
            }
        }
        // a model that makes pictures (pictures.rs)
        Some(crate::pictures::KIND) => {
            let e = crate::pictures::card_error(c);
            if !e.is_empty() {
                return e;
            }
        }
        _ => {
            let k = match kind {
                None => "undefined".to_string(),
                Some(v) => js_string(v),
            };
            return format!("unknown kind \"{}\" (use llama-server or endpoint)", k);
        }
    }
    let Some(a) = o.get("api").and_then(Value::as_object) else { return "api block is missing".into() };
    if !a.get("modelId").and_then(Value::as_str).map(model_id_ok).unwrap_or(false) {
        return "api.modelId is missing or has odd characters".into();
    }
    if !is_int(a.get("contextWindow"), 1024.0, 1e7) {
        return "api.contextWindow must be a whole number".into();
    }
    if !is_int(a.get("maxTokens"), 1.0, 1e7) {
        return "api.maxTokens must be a whole number".into();
    }
    let Some(reasoning) = a.get("reasoning").and_then(Value::as_bool) else {
        return "api.reasoning must be true or false".into();
    };
    if reasoning {
        let lv = a.get("thinkingLevels").and_then(Value::as_array);
        let ok = lv.map(|l| !l.is_empty() && l.iter().all(|x| x.as_str().map(|s| LEVELS.contains(&s)).unwrap_or(false))).unwrap_or(false);
        if !ok {
            return format!("api.thinkingLevels must be a non-empty list from {}", LEVELS.join(", "));
        }
        let ed = a.get("effortDefault");
        if !lv.unwrap().iter().any(|x| Some(x) == ed) {
            return "api.effortDefault must be one of thinkingLevels".into();
        }
    }
    let g = o.get("guard");
    if !g.map(Value::is_object).unwrap_or(false) || !is_int(g.and_then(|g| g.get("budgetChars")), 1000.0, 1e7) {
        return "guard.budgetChars must be a whole number (1000 or more)".into();
    }
    if let Some(r) = o.get("roles") {
        if !r.as_array().map(|l| l.iter().all(Value::is_string)).unwrap_or(false) {
            return "roles must be a list of strings".into();
        }
    }
    if let Some(m) = o.get("measured") {
        if !m.is_object() {
            return "measured must be an object".into();
        }
    }
    if let Some(n) = o.get("notes") {
        if !n.is_string() {
            return "notes must be a string".into();
        }
    }
    String::new()
}

/// every *.json in the folder, sorted by name; invalid ones carry the reason
pub fn load_cards(dir: &Path, test_mode: bool) -> Vec<Value> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|f| f.ends_with(".json")).collect())
        .unwrap_or_default();
    files.sort();
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for f in files {
        let base = f[..f.len() - 5].to_string();
        let text = std::fs::read_to_string(dir.join(&f));
        let (c, mut err) = match text.map_err(|e| e.to_string()).and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string())) {
            Ok(c) => (c, String::new()),
            Err(e) => (Value::Null, format!("not valid JSON: {}", e)),
        };
        if err.is_empty() {
            err = card_error(&c, &base, test_mode);
        }
        if err.is_empty() && seen.contains(crate::util::str_of(&c, "id")) {
            err = "duplicate id".into();
        }
        if !err.is_empty() {
            let label = c.get("label").and_then(Value::as_str).filter(|s| !s.is_empty()).map(String::from).unwrap_or(base.clone());
            let desc = c.get("description").and_then(Value::as_str).unwrap_or("").to_string();
            out.push(json!({"id": base, "label": label, "description": desc, "valid": false, "error": err, "file": f}));
            continue;
        }
        seen.insert(crate::util::str_of(&c, "id").to_string());
        let mut m = c.as_object().cloned().unwrap();
        m.entry("roles").or_insert(json!([]));
        if m.get("roles").map(Value::is_null).unwrap_or(false) {
            m.insert("roles".into(), json!([]));
        }
        if !m.get("measured").map(Value::is_object).unwrap_or(false) {
            m.insert("measured".into(), json!({}));
        }
        if !m.get("notes").map(Value::is_string).unwrap_or(false) {
            m.insert("notes".into(), json!(""));
        }
        m.insert("valid".into(), json!(true));
        m.insert("file".into(), json!(f));
        out.push(Value::Object(m));
    }
    out
}

/// the models that answer in words: what can hold a role, answer the Research page or be lent to another PC. (One that makes pictures
/// answers only in chats of its own: pictures.rs)
pub fn talking_cards(dir: &Path, test_mode: bool) -> Vec<Value> {
    load_cards(dir, test_mode).into_iter().filter(|c| !crate::pictures::draws(c)).collect()
}

/// what the UI sees: never the server command line, env or paths
pub fn card_view(c: &Value) -> Value {
    if c["valid"] == json!(true) {
        json!({
            "id": c["id"], "label": c["label"], "description": c["description"], "kind": c["kind"], "api": c["api"],
            "guard": c["guard"], "roles": c["roles"], "measured": c["measured"], "notes": c["notes"], "valid": true,
            "port": c.get("server").and_then(|s| s.get("port")).cloned().unwrap_or(Value::Null),
            "baseUrl": c.get("endpoint").and_then(|s| s.get("baseUrl")).cloned().unwrap_or(Value::Null),
        })
    } else {
        json!({"id": c["id"], "label": c["label"], "description": c["description"], "valid": false, "error": c["error"]})
    }
}

/// levels offered for a card (None = no card started yet)
/// what a level is sent to the model as, for a card that does not say so itself
pub fn default_level_map() -> Value {
    json!({"off": "off", "minimal": "low", "low": "low", "medium": "high", "high": "high", "xhigh": "xhigh", "max": null})
}
/// whether "Off" is said in two words: the level, and enable_thinking = false. The engine takes thinking for switched on when nobody
/// says so, and the templates of some models (Qwen4) turn down a message with "off" in one and "on" in the other. A template that knows
/// only one of the two does not mind the other
pub fn off_in_two_words(c: &Value) -> bool {
    let a = &c["api"];
    a["thinkingSwitch"] == json!(true) || a["thinkingLevels"].as_array().is_some_and(|l| l.contains(&json!("off"))) && sent_as(c, "off").as_deref() == Some("off")
}
/// what a template is told for an answer without thinking; None for a model that always thinks
pub fn without_thinking(c: &Value) -> Option<Value> {
    if off_in_two_words(c) {
        return Some(json!({"enable_thinking": false, "reasoning_effort": "off"}));
    }
    c["api"]["thinkingLevels"].as_array().filter(|l| l.contains(&json!("off")))?;
    sent_as(c, "off").map(|v| json!({"reasoning_effort": v}))
}
/// an error of a model's server in words: a template that turned a message down says why, inside a page of its own source. None: the text
/// is something else
pub fn said_no(text: &str) -> Option<String> {
    let why = text.split("Jinja Exception: ").nth(1)?;
    let why = why.split(['"', '\\', '\n']).next()?.trim().trim_end_matches('.');
    (!why.is_empty()).then(|| format!("This model turned the message down: {}. Try another thinking level, next to the model's name.", why))
}
/// what this PC sends the card's model for a level (cloud models and models on other PCs: the level itself)
fn sent_as(c: &Value, level: &str) -> Option<String> {
    if !c["server"].is_object() && !c["endpoint"].is_object() {
        return Some(level.into());
    }
    let own = &c["api"]["thinkingLevelMap"];
    let d = default_level_map();
    let m = if own.is_object() { own } else { &d };
    match m.get(level) {
        None => Some(level.into()),
        Some(v) => v.as_str().map(String::from),
    }
}
/// the levels a model really has: one that is only another name for a second one in the list is left out
pub fn levels_of(card: Option<&Value>) -> Vec<String> {
    match card {
        Some(c) => {
            if c["api"]["reasoning"] == json!(true) {
                let all: Vec<&str> = c["api"]["thinkingLevels"].as_array().map(|l| l.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
                let mut seen: Vec<String> = vec![];
                let mut out = vec![];
                for l in &all {
                    let Some(v) = sent_as(c, l) else { continue };
                    if (v != *l && all.contains(&v.as_str())) || seen.contains(&v) {
                        continue;
                    }
                    seen.push(v);
                    out.push(l.to_string());
                }
                out
            } else {
                vec!["off".into()]
            }
        }
        None => DEFAULT_LEVELS.iter().map(|s| s.to_string()).collect(),
    }
}
/// `want` when the model has it, else what it stood for on this model, else the model's own default
pub fn fit_level(card: Option<&Value>, want: &str) -> String {
    let lv = levels_of(card);
    if lv.iter().any(|x| x == want) {
        return want.into();
    }
    card.filter(|_| LEVELS.contains(&want)).and_then(|c| sent_as(c, want)).filter(|v| lv.contains(v)).unwrap_or_else(|| default_level(card))
}
pub fn default_level(card: Option<&Value>) -> String {
    match card {
        Some(c) => {
            if c["api"]["reasoning"] == json!(true) {
                crate::util::str_of(&c["api"], "effortDefault").to_string()
            } else {
                "off".into()
            }
        }
        None => "high".into(),
    }
}

pub fn read_card_file(p: &Path) -> Option<Value> {
    read_json(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Value {
        json!({ "id": "c1", "label": "L", "description": "D", "kind": "llama-server",
            "server": { "build": "llama.cpp-rocm-b1", "model": "models\\x.gguf", "args": ["-c", 4096, "-np", "1"], "env": {"A": "1"}, "port": 8112 },
            "api": { "modelId": "qwen4", "contextWindow": 131072, "maxTokens": 16384, "reasoning": true,
                     "thinkingLevels": ["off", "high"], "effortDefault": "high" },
            "guard": { "budgetChars": 40000 } })
    }
    fn with(mut c: Value, path: &[&str], v: Value) -> Value {
        let mut cur = &mut c;
        for k in &path[..path.len() - 1] {
            cur = cur.get_mut(*k).unwrap();
        }
        let last = path[path.len() - 1];
        if v.is_null() && last.starts_with('!') {
            cur.as_object_mut().unwrap().remove(&last[1..]);
        } else {
            cur[last] = v;
        }
        c
    }
    fn err(c: &Value) -> String {
        card_error(c, "c1", false)
    }

    /// the card that goes into the setup file (installer/make.py) is one this program takes
    #[test]
    fn the_small_model_comes_with_a_good_card() {
        let c: Value = serde_json::from_str(include_str!("../updates/small/lfm3-1.7b.json")).unwrap();
        assert_eq!(card_error(&c, "lfm3-1.7b", false), "");
        assert!(packed(&c) && c["device"] == json!("cpu") && c["api"]["effortDefault"] == json!("off"));
    }
    #[test]
    fn real_cards_are_valid() {
        let dir = crate::util::find_llmroot().join("app").join("cards");
        let cards = load_cards(&dir, false);
        // (a Linux PC of the tests has no cards of the owner)
        assert!(cards.len() >= 6 || cfg!(unix), "found {}", cards.len());
        for c in &cards {
            assert_eq!(c["valid"], json!(true), "{} -> {}", c["id"], c["error"]);
            assert_eq!(format!("{}.json", c["id"].as_str().unwrap()), c["file"].as_str().unwrap());
            let v = card_view(c).to_string();
            assert!(!v.contains("GGML_") && !v.contains(".gguf") && !v.contains("\"args\""), "view leaks server data");
        }
    }

    #[test]
    fn messages() {
        assert_eq!(err(&good()), "");
        assert_eq!(card_error(&json!([1]), "c1", false), "file is not a JSON object");
        assert_eq!(err(&with(good(), &["id"], json!("bad id"))), "id is missing or has characters other than letters, digits, . _ -");
        assert_eq!(err(&with(good(), &["id"], json!("c2"))), "id \"c2\" does not match the file name \"c1.json\"");
        assert_eq!(err(&with(good(), &["label"], json!("  "))), "label is missing");
        assert_eq!(err(&with(good(), &["!description"], Value::Null)), "description is missing");
        assert_eq!(err(&with(good(), &["command"], json!("x"))), "a \"command\" field is only allowed in test mode");
        assert_eq!(err(&with(good(), &["server", "command"], json!("x"))), "a \"command\" field is only allowed in test mode");
        assert_eq!(card_error(&with(good(), &["command"], json!("x")), "c1", true), "\"command\" belongs inside \"server\"");
        assert_eq!(err(&with(good(), &["server"], json!("x"))), "server block is missing");
        assert_eq!(err(&with(good(), &["server", "port"], json!(80))), "server.port must be a whole number from 1024 to 65535");
        assert_eq!(err(&with(good(), &["server", "port"], json!(8112.5))), "server.port must be a whole number from 1024 to 65535");
        assert_eq!(err(&with(good(), &["server", "build"], json!("..\\x"))), "server.build must be a folder name under the main folder");
        assert_eq!(err(&with(good(), &["server", "model"], json!(""))), "server.model (gguf path) is missing");
        assert_eq!(card_error(&with(good(), &["server", "command"], json!(5)), "c1", true), "server.command must be a string");
        assert_eq!(err(&with(good(), &["server", "args"], json!(["-c", true]))), "server.args must be a list of strings");
        assert_eq!(err(&with(good(), &["server", "args"], json!(["--host", "0.0.0.0"]))), "server.args may not contain --host (the app sets it)");
        assert_eq!(err(&with(good(), &["server", "args"], json!(["--port=9"]))), "server.args may not contain --port (the app sets it)");
        assert_eq!(err(&with(good(), &["server", "args"], json!(["--api-key-file", "x"]))), "server.args may not contain --api-key-file (the app sets it)");
        assert_eq!(err(&with(good(), &["server", "args"], json!(["-mx"]))), "");
        assert_eq!(card_error(&with(with(good(), &["server", "command"], json!("node")), &["server", "args"], json!(["--port", "1"])), "c1", true), "");
        assert_eq!(err(&with(good(), &["server", "env"], json!({"A": 1}))), "server.env must map names to strings");
        assert_eq!(err(&with(good(), &["kind"], json!("other"))), "unknown kind \"other\" (use llama-server or endpoint)");
        let ep = |u: Value| with(with(good(), &["kind"], json!("endpoint")), &["endpoint"], json!({ "baseUrl": u }));
        assert_eq!(err(&ep(json!("http://127.0.0.1:8123/v1"))), "");
        assert_eq!(err(&ep(json!("http://localhost:8123/v1"))), "");
        assert_eq!(err(&ep(json!("http://[::1]:8123/v1"))), "");
        assert_eq!(err(&ep(json!("not a url"))), "endpoint.baseUrl is missing or not a URL");
        assert_eq!(
            err(&ep(json!("http://127.0.0.1.evil.example/v1"))),
            "endpoint.baseUrl must be a loopback address (127.0.0.1, localhost or [::1]); 127.0.0.1.evil.example is refused"
        );
        assert_eq!(
            err(&ep(json!("http://10.0.0.5:8123/v1"))),
            "endpoint.baseUrl must be a loopback address (127.0.0.1, localhost or [::1]); 10.0.0.5 is refused"
        );
        assert!(err(&ep(json!("http://u:p@127.0.0.1/v1"))).ends_with("127.0.0.1 is refused"));
        assert!(err(&ep(json!("ftp://127.0.0.1/v1"))).starts_with("endpoint.baseUrl must be a loopback"));
        assert_eq!(err(&with(good(), &["api"], json!(1))), "api block is missing");
        assert_eq!(err(&with(good(), &["api", "modelId"], json!("-x"))), "api.modelId is missing or has odd characters");
        assert_eq!(err(&with(good(), &["api", "contextWindow"], json!(100))), "api.contextWindow must be a whole number");
        assert_eq!(err(&with(good(), &["api", "maxTokens"], json!(0))), "api.maxTokens must be a whole number");
        assert_eq!(err(&with(good(), &["api", "reasoning"], json!("yes"))), "api.reasoning must be true or false");
        assert_eq!(
            err(&with(good(), &["api", "thinkingLevels"], json!(["max"]))),
            "api.thinkingLevels must be a non-empty list from off, minimal, low, medium, high, xhigh"
        );
        assert_eq!(err(&with(good(), &["api", "effortDefault"], json!("low"))), "api.effortDefault must be one of thinkingLevels");
        assert_eq!(err(&with(good(), &["api", "reasoning"], json!(false))), "");
        assert_eq!(err(&with(good(), &["guard", "budgetChars"], json!(999))), "guard.budgetChars must be a whole number (1000 or more)");
        assert_eq!(err(&with(good(), &["roles"], json!("x"))), "roles must be a list of strings");
        assert_eq!(err(&with(good(), &["measured"], json!([]))), "measured must be an object");
        assert_eq!(err(&with(good(), &["notes"], json!(1))), "notes must be a string");
    }

    #[test]
    fn load_folder() {
        let d = std::env::temp_dir().join(format!("qd-cards-{}", crate::util::rand_hex(4)));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("c1.json"), good().to_string()).unwrap();
        std::fs::write(d.join("broken.json"), "{ nope").unwrap();
        std::fs::write(d.join("mismatch.json"), good().to_string()).unwrap();
        let cards = load_cards(&d, false);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(cards.len(), 3);
        assert!(cards[0]["error"].as_str().unwrap().starts_with("not valid JSON: "));
        assert_eq!(cards[1]["valid"], json!(true));
        assert_eq!(cards[2]["error"], json!("id \"c1\" does not match the file name \"mismatch.json\""));
        assert_eq!(cards[2]["label"], json!("L"));
    }

    #[test]
    fn only_the_levels_a_model_has() {
        let c = |levels: Value, map: Value| {
            let mut c = json!({"server": {}, "api": {"reasoning": true, "thinkingLevels": levels, "effortDefault": "high"}});
            if !map.is_null() {
                c["api"]["thinkingLevelMap"] = map;
            }
            c
        };
        // no map: "medium" is only another name for "high" there
        let q = c(json!(["off", "low", "medium", "high", "xhigh"]), Value::Null);
        assert_eq!(levels_of(Some(&q)), ["off", "low", "high", "xhigh"]);
        assert_eq!((fit_level(Some(&q), "medium"), fit_level(Some(&q), "minimal"), fit_level(Some(&q), "max"), fit_level(Some(&q), "xhigh")), ("high".into(), "low".into(), "high".into(), "xhigh".into()));
        // a map of its own: every level it tells apart stays, also one the model calls something else
        let g = c(json!(["low", "medium", "high", "xhigh"]), json!({"off": "low", "minimal": "low", "low": "low", "medium": "medium", "high": "high", "xhigh": "max", "max": null}));
        assert_eq!(levels_of(Some(&g)), ["low", "medium", "high", "xhigh"]);
        assert_eq!(fit_level(Some(&g), "off"), "low");
        // a cloud model's levels are its own words
        let o = crate::claude::card("claude-opus-5-5").unwrap();
        assert_eq!(levels_of(Some(&o)), crate::claude::LEVELS);
        assert_eq!(fit_level(Some(&o), "off"), "high");
        assert_eq!((crate::claude::levels("claude-opus-4-6"), crate::claude::levels("claude-haiku-4-5-20251001")), (vec!["low", "medium", "high", "max"], vec![]));
        assert_eq!(levels_of(Some(&json!({"server": {}, "api": {"reasoning": false}}))), ["off"]);
        // "Off" in two words where a model has it and is told "off"; not for one that always thinks, or that calls it something else
        assert!(off_in_two_words(&q) && !off_in_two_words(&g) && !off_in_two_words(&o));
        assert_eq!((without_thinking(&q), without_thinking(&g)), (Some(json!({"enable_thinking": false, "reasoning_effort": "off"})), None));
        let n = c(json!(["off", "low"]), json!({"off": "none", "low": "low"}));
        assert_eq!((off_in_two_words(&n), without_thinking(&n)), (false, Some(json!({"reasoning_effort": "none"}))));
    }
    #[test]
    fn a_template_that_says_no_is_put_in_words() {
        let raw = r#"500: {"code":500,"message":"\n------------\nWhile executing CallExpression at line 106, column 28 in source:\n...== 'off' -%}\n^\nError: Jinja Exception: Conflicting thinking settings: enable_thinking=true with reasoning_effort=off.","type":"server_error"}"#;
        assert_eq!(said_no(raw).unwrap(), "This model turned the message down: Conflicting thinking settings: enable_thinking=true with reasoning_effort=off. Try another thinking level, next to the model's name.");
        assert_eq!((said_no("500: out of memory"), said_no("Jinja Exception: ")), (None, None));
    }
}
