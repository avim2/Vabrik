// Paid services with the owner's own key: DeepSeek, OpenRouter and all others that take requests in one of three common forms. None is
// used until the owner adds it at the PC and picks one of its models.
//   - the agent (Pi) works as it does for a model on this PC, but what it is given is a loopback address of Vabrik's and a throw-away
//     pass, never the key. Vabrik looks at every request (may this folder go out? is a secret in it? is the month's limit reached?), puts
//     the key in and hands it to that one host: https, no redirect followed, no cookies;
//   - what comes back is counted, in tokens and in dollars. At the limit nothing more is sent;
//   - the key is locked up for this Windows account (state\service\keys.dat) and is never shown, logged, exported or sent to a device;
//   - which services there are, their addresses, models and prices come from the data of the agent's own program, which lies on this PC.
use crate::core::{LiveKind, Shared};
use crate::google::{Handle, wide};
use crate::store::{read_state, write_json};
use crate::util::*;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::hash::{Hash, Hasher};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinHttp::*;

pub const PROVIDER: &str = "service";
/// the ones on the list: their data file's name, their own name, and where a key is made (only where their documentation says so)
const KNOWN: [(&str, &str, &str); 10] = [
    ("deepseek", "DeepSeek", "https://platform.deepseek.com/api_keys"),
    ("openrouter", "OpenRouter", ""),
    ("openai", "OpenAI", ""),
    ("anthropic", "Anthropic", ""),
    ("groq", "Groq", "https://console.groq.com/keys"),
    ("together", "Together", "https://api.together.ai/settings/projects/~current/api-keys"),
    ("moonshotai", "Moonshot", ""),
    ("cerebras", "Cerebras", ""),
    ("fireworks", "Fireworks", ""),
    ("huggingface", "Hugging Face", ""),
];
/// dollars a month, when the owner says nothing else
pub const LIMIT: f64 = 5.0;
const MODELS_MAX: usize = 60;
const BODY: usize = 128 << 20;
const LIST: usize = 24 << 20;
/// a model may think this long before its first word
const QUIET: Duration = Duration::from_secs(600);

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---------------------------------------------------------------- the three forms
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Api {
    Chat,
    Responses,
    Messages,
}
impl Api {
    pub const ALL: [Api; 3] = [Api::Chat, Api::Responses, Api::Messages];
    pub fn word(self) -> &'static str {
        match self {
            Api::Chat => "openai-completions",
            Api::Responses => "openai-responses",
            Api::Messages => "anthropic-messages",
        }
    }
    pub fn of(w: &str) -> Option<Api> {
        Api::ALL.into_iter().find(|a| a.word() == w)
    }
    fn path(self) -> &'static str {
        match self {
            Api::Chat => "/chat/completions",
            Api::Responses => "/responses",
            Api::Messages => "/v1/messages",
        }
    }
    fn list(self) -> &'static str {
        if self == Api::Messages { "/v1/models?limit=1000" } else { "/models" }
    }
    fn key(self, key: &str) -> String {
        if self == Api::Messages { format!("x-api-key: {}\r\n", key) } else { format!("Authorization: Bearer {}\r\n", key) }
    }
}

// ---------------------------------------------------------------- the address
#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    host: String,
    port: u16,
    /// without a / at its end
    path: String,
    secure: bool,
}
impl Place {
    /// one whole address, whoever asks looked at it before (renew.rs)
    pub fn exact(u: &url::Url) -> Place {
        let path = format!("{}{}", u.path(), u.query().map(|q| format!("?{}", q)).unwrap_or_default());
        Place { host: u.host_str().unwrap_or("").into(), port: u.port_or_known_default().unwrap_or(443), path, secure: u.scheme() == "https" }
    }
}
/// where a service is: https and a name on the internet, nothing on this PC or in the home (that is what "Add a model" is for)
pub fn place(base: &str, test: bool) -> Result<Place, String> {
    let u = url::Url::parse(base.trim()).map_err(|_| "This is no web address. It begins with https://".to_string())?;
    let host = u.host_str().unwrap_or("").trim_end_matches('.').to_lowercase();
    let path = u.path().trim_end_matches('/').to_string();
    if !u.username().is_empty() || u.password().is_some() || u.query().is_some() || u.fragment().is_some() {
        return Err("The address may only have a name and a path, without anything after a ? or #.".into());
    }
    if test && u.scheme() == "http" && host == "127.0.0.1" {
        return Ok(Place { host, port: u.port().unwrap_or(80), path, secure: false });
    }
    if u.scheme() != "https" {
        return Err("Only an address with https:// is used: your key goes there.".into());
    }
    let home = ["localhost", "local", "lan", "home", "internal", "arpa", "test", "intranet"];
    if !matches!(u.host(), Some(url::Host::Domain(_))) || !host.contains('.') || host.rsplit('.').next().is_some_and(|e| home.contains(&e)) {
        return Err("This address is on this PC or in your home. For a model there, use \"Add a model\".".into());
    }
    Ok(Place { host, port: u.port().unwrap_or(443), path, secure: true })
}

// ---------------------------------------------------------------- what is known
fn data(cfg: &Config, id: &str) -> Option<Value> {
    // <pi>\node_modules\@earendil-works\pi-coding-agent\dist\bundle\cli.js
    let at = cfg.pi_cli.ancestors().nth(4)?.join("pi-ai").join("dist").join("providers").join("data").join(format!("{}.json", id));
    read_json(&at)
}
/// the form a service takes requests in, its address, and its models by their ids
fn of_data(v: &Value) -> Option<(Api, String, HashMap<String, Value>)> {
    Api::ALL.into_iter().find_map(|api| {
        let l: Vec<&Value> = v[api.word()].as_object()?.values().filter(|m| m["type"] == json!("chat") || m["type"].is_null()).collect();
        let base = str_of(l.first()?, "baseUrl").to_string();
        (l.iter().all(|m| str_of(m, "baseUrl") == base) && place(&base, false).is_ok()).then(|| (api, base, l.iter().map(|m| (str_of(m, "id").to_string(), (*m).clone())).collect()))
    })
}
/// the services to choose from: {"id", "name", "keys", "base", "api"}
pub fn known(cfg: &Config) -> Vec<Value> {
    KNOWN.iter().filter_map(|(id, name, keys)| of_data(&data(cfg, id)?).map(|(api, base, _)| json!({"id": id, "name": name, "keys": keys, "base": base, "api": api.word()}))).collect()
}
/// its models as this PC knows them, to look at before there is a key
pub fn from_data(cfg: &Config, id: &str) -> Vec<Value> {
    let l = KNOWN.iter().find(|k| k.0 == id).and_then(|_| of_data(&data(cfg, id)?)).map(|k| k.2).unwrap_or_default();
    let mut l: Vec<Value> = l.iter().filter(|(i, _)| offered(i)).map(|(i, m)| model_of(i, Some(m), &Value::Null)).collect();
    l.sort_by_key(|m| str_of(m, "label").to_lowercase());
    l
}
/// dollars for a million tokens
fn price(c: &Value) -> Option<Value> {
    let n = |k: &str| c[k].as_f64().filter(|v| v.is_finite() && *v >= 0.0);
    let (i, o) = (n("input")?, n("output")?);
    // (one without a price of its own for what it has seen before is counted at the full one)
    let hit = n("cacheRead").filter(|v| *v > 0.0).unwrap_or(i);
    let write = n("cacheWrite").filter(|v| *v > 0.0).unwrap_or(i);
    Some(json!({"input": i, "output": o, "cacheRead": hit, "cacheWrite": write}))
}
const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
/// a model as it is kept: from the data where it has it, else from what the service's own list says of it
fn model_of(id: &str, data: Option<&Value>, listed: &Value) -> Value {
    let num = |v: &Value, ks: &[&str]| ks.iter().find_map(|k| v.pointer(k).and_then(|n| n.as_u64().or_else(|| n.as_str()?.parse().ok()))).filter(|n| *n >= 1024);
    let has = |k: &str, w: &str| listed.pointer(k).and_then(Value::as_array).is_some_and(|a| a.iter().any(|x| x == w));
    let d = data.cloned().unwrap_or_default();
    let name = [str_of(&d, "name"), str_of(listed, "name"), str_of(listed, "display_name"), id].into_iter().find(|n| !n.trim().is_empty()).unwrap_or(id);
    let context = num(&d, &["/contextWindow"]).or(num(listed, &["/context_window", "/context_length", "/max_context_length", "/max_model_len", "/max_input_tokens"]));
    let most = num(&d, &["/maxTokens"]).or(num(listed, &["/max_output_tokens", "/top_provider/max_completion_tokens", "/max_completion_tokens", "/max_tokens"]));
    let per = |k: &str| listed.pointer(k).and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok())).map(|v| v * 1e6);
    let cost = price(&d["cost"]).or_else(|| price(&json!({"input": per("/pricing/prompt"), "output": per("/pricing/completion"), "cacheRead": per("/pricing/input_cache_read"), "cacheWrite": per("/pricing/input_cache_write")})));
    let reasoning = d["reasoning"] == json!(true) || (data.is_none() && (has("/supported_parameters", "reasoning") || listed["effort"].is_object()));
    let map = d["thinkingLevelMap"].clone();
    let levels: Vec<&str> = LEVELS.into_iter().filter(|l| if matches!(*l, "xhigh" | "max") { map[*l].is_string() } else { !map.get(*l).is_some_and(Value::is_null) }).collect();
    let pictures = d["input"].as_array().is_some_and(|a| a.iter().any(|x| x == "image")) || has("/input_modalities", "image") || has("/architecture/input_modalities", "image");
    json!({"id": id, "label": one_line(name, 60), "context": context.unwrap_or(65_536), "maxTokens": most.unwrap_or(8192).min(context.unwrap_or(65_536)), "pictures": pictures,
        "reasoning": reasoning, "levels": if reasoning { json!(levels) } else { json!([]) }, "levelMap": map, "cost": cost, "compat": d["compat"], "known": data.is_some()})
}
fn one_line(t: &str, n: usize) -> String {
    crate::projects::one_line(t, n)
}
/// one the owner named by hand: what it costs they say themselves
pub fn typed(id: &str) -> Value {
    model_of(id, None, &json!({"id": id}))
}
/// models for other things than talking are not offered (their id can still be typed). Everything else is: a service's list is shown whole,
/// and which model somebody takes is up to them (the owner, 28 Dec 2026)
fn offered(id: &str) -> bool {
    let i = id.to_lowercase();
    !["embed", "whisper", "tts", "rerank", "moderation", "transcri", "speech", "dall-e", "guard"].iter().any(|w| i.contains(w))
}

// ---------------------------------------------------------------- what is kept
fn dir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("service")
}
pub fn all(cfg: &Config) -> Vec<Value> {
    read_state(&dir(cfg).join("services.json"), Value::is_array).and_then(|v| v.as_array().cloned()).unwrap_or_default()
}
fn one(cfg: &Config, sid: &str) -> Option<Value> {
    all(cfg).into_iter().find(|s| s["id"] == json!(sid))
}
fn keys(cfg: &Config) -> Map<String, Value> {
    std::fs::read(dir(cfg).join("keys.dat")).ok().and_then(|b| crate::google::unlock(&b)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}
fn keys_put(cfg: &Config, k: &Map<String, Value>) -> Result<(), String> {
    let f = dir(cfg).join("keys.dat");
    if k.is_empty() {
        return if f.exists() { std::fs::remove_file(&f).map_err(|e| e.to_string()) } else { Ok(()) };
    }
    let b = crate::google::lock_up(json!(k).to_string().as_bytes()).ok_or("Windows could not lock the key up, so it was not kept.")?;
    std::fs::create_dir_all(dir(cfg)).map_err(|e| e.to_string())?;
    std::fs::write(&f, b).map_err(|e| e.to_string())
}
fn month() -> String {
    iso_for_file(now_ms()).chars().take(7).collect()
}
/// (dollars, answers) of this month
pub fn spent(cfg: &Config, sid: &str) -> (f64, u64) {
    let v = read_json(&dir(cfg).join("spent.json")).unwrap_or_default();
    let m = &v[month().as_str()][sid];
    (m["usd"].as_f64().unwrap_or(0.0), m["answers"].as_u64().unwrap_or(0))
}

/// "service:<service>/<model>", as every card of a company's model
pub fn card(cfg: &Config, id: &str) -> Option<Value> {
    let (sid, model) = id.split_once('/')?;
    let s = one(cfg, sid)?;
    let m = s["models"].as_array()?.iter().find(|m| m["id"] == json!(model))?;
    Some(card_of(&s, m))
}
fn card_of(s: &Value, m: &Value) -> Value {
    let id = format!("{}/{}", str_of(s, "id"), str_of(m, "id"));
    let high = m["levels"].as_array().and_then(|l| ["high", "medium", "low"].into_iter().find(|h| l.iter().any(|x| x == h))).unwrap_or("off");
    json!({"id": format!("{}:{}", PROVIDER, id), "provider": PROVIDER, "service": s["id"], "serviceName": s["name"], "label": m["label"], "valid": true,
        "api": {"modelId": id, "contextWindow": m["context"], "maxTokens": m["maxTokens"], "reasoning": m["reasoning"], "thinkingLevels": m["levels"], "thinkingLevelMap": m["levelMap"],
            "effortDefault": high, "pictures": m["pictures"], "form": s["api"], "compat": m["compat"], "cost": m["cost"], "base": s["base"]}})
}
/// a folder's name for one model: letters, and the mark of its whole name, for two of the same letters
pub fn folder(card: &str) -> String {
    let t: String = card.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).take(60).collect();
    format!("{}-{:08x}", t.trim_end_matches('.'), mark(&json!(card)) as u32)
}
/// who a model's words go to, by name: "DeepSeek" for one of a paid service, "Claude" for one of the makers
pub fn maker(cfg: &Config, provider: &str, model: &str) -> String {
    let own = || one(cfg, model.split_once('/')?.0).map(|s| str_of(&s, "name").to_string());
    if provider == PROVIDER { own() } else { None }.unwrap_or_else(|| crate::projects::provider_name(provider).to_string())
}
/// every paid model's id with its name
pub fn names(cfg: &Config) -> Vec<(String, String)> {
    let of = |s: &Value| s["models"].as_array().into_iter().flatten().map(|m| (format!("{}/{}", str_of(s, "id"), str_of(m, "id")), str_of(m, "label").to_string())).collect::<Vec<_>>();
    all(cfg).iter().flat_map(of).collect()
}
/// for the list of models
pub fn rows(cfg: &Config) -> Vec<Value> {
    let k = keys(cfg);
    all(cfg)
        .iter()
        .flat_map(|s| {
            let there = k.contains_key(str_of(s, "id"));
            s["models"].as_array().cloned().unwrap_or_default().into_iter().map(move |m| {
                let c = card_of(s, &m);
                json!({"provider": PROVIDER, "id": c["api"]["modelId"], "label": m["label"], "enabled": true, "badge": "cloud", "providerName": s["name"], "signin": if there { "signed-in" } else { "not-signed-in" },
                    "signinText": if there { "" } else { "Its key is gone. Put it in again on the Setup page." }, "levels": m["levels"], "effortDefault": c["api"]["effortDefault"], "cost": m["cost"], "paid": true})
            })
        })
        .collect()
}
/// Pi's models.json for such a model. The address has the service's own name in it: by that Pi knows its habits
pub fn agent_models(card: &Value, port: u16) -> Value {
    let a = &card["api"];
    let mut compat = a["compat"].as_object().cloned().unwrap_or_default();
    for (k, v) in [("supportsStore", json!(false)), ("supportsDeveloperRole", json!(false)), ("maxTokensField", json!("max_tokens"))] {
        if a["form"] == json!("openai-completions") && !(k == "maxTokensField" && str_of(a, "base").contains("openai.com")) {
            compat.entry(k).or_insert(v);
        }
    }
    let mut m = json!({"id": a["modelId"], "name": card["label"], "reasoning": a["reasoning"], "input": if a["pictures"] == json!(true) { json!(["text", "image"]) } else { json!(["text"]) },
        "contextWindow": a["contextWindow"], "maxTokens": a["maxTokens"], "cost": a["cost"]});
    if a["thinkingLevelMap"].is_object() {
        m["thinkingLevelMap"] = a["thinkingLevelMap"].clone();
    }
    let at = str_of(a, "base").trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_string();
    json!({"providers": {PROVIDER: {"baseUrl": format!("http://127.0.0.1:{}/{}/{}", port, str_of(card, "service"), at), "api": a["form"], "apiKey": "$VABRIK_PASS", "compat": compat, "models": [m]}}})
}

// ---------------------------------------------------------------- https
pub struct Reply {
    pub status: u16,
    json: bool,
    wait: Option<String>,
    /// where else it is, when it says so. Nobody goes there by itself: who asks decides
    pub to: Option<String>,
}
/// one request; `on` gets the head once and then the body as it comes, and ends it with false
pub fn send(p: &Place, verb: &str, path: &str, headers: &str, body: &[u8], quiet: Duration, on: &mut dyn FnMut(&Reply, &[u8]) -> bool) -> Result<(), String> {
    let no = || match std::io::Error::last_os_error().raw_os_error().unwrap_or(0) {
        12002 => "It did not answer in time.".to_string(),
        12007 => format!("{} was not found. Is this PC online?", p.host),
        12175 => "Its certificate is not right, so nothing was sent.".to_string(),
        n => format!("{} could not be reached (Windows error {}).", p.host, n),
    };
    unsafe {
        let s = Handle(WinHttpOpen(wide("Vabrik").as_ptr(), if p.secure { WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY } else { WINHTTP_ACCESS_TYPE_NO_PROXY }, null(), null(), 0));
        if s.0.is_null() {
            return Err(no());
        }
        let set = |h: &Handle, what: u32, v: u32| WinHttpSetOption(h.0, what, &v as *const u32 as *const c_void, 4) != 0;
        WinHttpSetTimeouts(s.0, 15_000, 15_000, 60_000, quiet.as_millis() as i32);
        // (without an answer's first byte Windows gives up after 90 seconds of its own)
        set(&s, WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, quiet.as_millis() as u32);
        if p.secure && !set(&s, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3) && !set(&s, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2) {
            return Err(no());
        }
        let c = Handle(WinHttpConnect(s.0, wide(&p.host).as_ptr(), p.port, 0));
        if c.0.is_null() {
            return Err(no());
        }
        let r = Handle(WinHttpOpenRequest(c.0, wide(verb).as_ptr(), wide(&format!("{}{}", p.path, path)).as_ptr(), null(), null(), null(), if p.secure { WINHTTP_FLAG_SECURE } else { 0 }));
        if r.0.is_null()
            || !set(&r, WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER)
            || !set(&r, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION)
        {
            return Err(no());
        }
        let b = if body.is_empty() { null() } else { body.as_ptr() as *const c_void };
        if WinHttpSendRequest(r.0, wide(headers).as_ptr(), u32::MAX, b, body.len() as u32, body.len() as u32, 0) == 0 || WinHttpReceiveResponse(r.0, null_mut()) == 0 {
            return Err(no());
        }
        let text = |what: u32, name: *const u16| {
            let (mut t, mut n) = ([0u16; 4096], 8190u32);
            (WinHttpQueryHeaders(r.0, what, name, t.as_mut_ptr() as *mut c_void, &mut n, null_mut()) != 0).then(|| String::from_utf16_lossy(&t[..n as usize / 2]))
        };
        let status = text(WINHTTP_QUERY_STATUS_CODE, null()).and_then(|t| t.trim().parse().ok()).ok_or_else(no)?;
        let name = wide("Retry-After");
        let head = Reply { to: (300..400).contains(&status).then(|| text(WINHTTP_QUERY_LOCATION, null())).flatten(), status, json: text(WINHTTP_QUERY_CONTENT_TYPE, null()).is_some_and(|t| t.contains("json")), wait: text(WINHTTP_QUERY_CUSTOM, name.as_ptr()).filter(|t| t.bytes().all(|b| b.is_ascii_graphic() || b == b' ')) };
        let mut b = vec![0u8; 32 << 10];
        loop {
            // (what there is, at once: an answer comes word by word)
            let mut n = 0u32;
            if WinHttpQueryDataAvailable(r.0, &mut n) == 0 {
                return Err(no());
            }
            if n == 0 {
                on(&head, &[]);
                return Ok(());
            }
            let most = n.min(b.len() as u32);
            if WinHttpReadData(r.0, b.as_mut_ptr() as *mut c_void, most, &mut n) == 0 {
                return Err(no());
            }
            if !on(&head, &b[..n as usize]) {
                return Ok(());
            }
        }
    }
}
/// a whole answer: (status, body)
fn whole(p: &Place, verb: &str, path: &str, headers: &str, body: &[u8], quiet: Duration) -> Result<(u16, Value), String> {
    let (mut status, mut got) = (0, vec![]);
    send(p, verb, path, headers, body, quiet, &mut |h, b| {
        status = h.status;
        got.extend_from_slice(b);
        got.len() < LIST
    })?;
    Ok((status, serde_json::from_slice(&got).unwrap_or(Value::Null)))
}
/// what a service's refusal means, in words the owner can do something with
fn refusal(name: &str, status: u16, body: &Value) -> String {
    let said = ["/error/message", "/message", "/error", "/detail"].iter().find_map(|p| body.pointer(p).and_then(Value::as_str)).unwrap_or("");
    match status {
        401 | 403 => format!("{} did not accept the key. You can put in another one on the Setup page.", name),
        402 => format!("There is no money left on your {} account.", name),
        429 => format!("{} asks to wait a moment: too many requests{}", name, if said.is_empty() { ".".into() } else { format!(". It says: {}", one_line(said, 200)) }),
        300..=399 => format!("{} answers from another address now, and your key is not sent there.", name),
        500..=599 => format!("{} has a problem of its own right now ({}).", name, status),
        _ => format!("{} refused this ({}){}", name, status, if said.is_empty() { ".".into() } else { format!(": {}", one_line(said, 300)) }),
    }
}

// ---------------------------------------------------------------- counting
#[derive(Default, Clone, Copy, PartialEq, Debug)]
struct Used {
    input: u64,
    hit: u64,
    write: u64,
    output: u64,
    /// in dollars, where the service says it itself
    said: Option<f64>,
}
impl Used {
    /// from one piece of an answer; a later number replaces an earlier one
    fn read(&mut self, api: Api, v: &Value) -> bool {
        let mut any = false;
        for u in ["/usage", "/response/usage", "/message/usage"].iter().filter_map(|p| v.pointer(p)).filter(|u| u.is_object()) {
            let n = |ks: &[&str]| ks.iter().find_map(|k| u.pointer(k).and_then(Value::as_u64));
            any = true;
            let hit = n(&["/prompt_tokens_details/cached_tokens", "/prompt_cache_hit_tokens", "/input_tokens_details/cached_tokens", "/cache_read_input_tokens"]);
            let write = n(&["/cache_creation_input_tokens", "/prompt_tokens_details/cache_write_tokens"]);
            self.hit = hit.unwrap_or(self.hit);
            self.write = write.unwrap_or(self.write);
            if let Some(i) = n(&["/prompt_tokens", "/input_tokens"]) {
                // (Anthropic's number leaves out what was read from its memory, the others' has it in it)
                self.input = if api == Api::Messages { i } else { i.saturating_sub(self.hit + self.write) };
            }
            self.output = n(&["/completion_tokens", "/output_tokens"]).unwrap_or(self.output);
            self.said = u["cost"].as_f64().filter(|c| c.is_finite() && *c >= 0.0).or(self.said);
        }
        any
    }
    fn usd(&self, cost: &Value) -> f64 {
        let p = |k: &str| cost[k].as_f64().unwrap_or(0.0) / 1e6;
        self.said.unwrap_or(self.input as f64 * p("input") + self.hit as f64 * p("cacheRead") + self.write as f64 * p("cacheWrite") + self.output as f64 * p("output"))
    }
}
/// reads along while an answer is handed on
struct Meter {
    api: Api,
    used: Used,
    counted: bool,
    /// letters of the answer, for one that ends before its count came
    letters: usize,
    line: Vec<u8>,
}
impl Meter {
    fn new(api: Api) -> Meter {
        Meter { api, used: Used::default(), counted: false, letters: 0, line: vec![] }
    }
    fn feed(&mut self, b: &[u8]) {
        for x in b {
            if *x == b'\n' {
                let l = std::mem::take(&mut self.line);
                self.one(&l);
            } else if self.line.len() < LIST {
                self.line.push(*x);
            }
        }
    }
    fn one(&mut self, l: &[u8]) {
        let l = String::from_utf8_lossy(l);
        let t = l.trim();
        let t = t.strip_prefix("data:").unwrap_or(t).trim();
        if !t.starts_with('{') {
            return;
        }
        self.letters += t.len();
        if let Ok(v) = serde_json::from_str::<Value>(t) {
            self.counted |= self.used.read(self.api, &v);
        }
    }
    /// what it was, and whether it is only an estimate. An answer that was cut off costs as well
    fn end(mut self, asked: usize) -> (Used, bool) {
        let l = std::mem::take(&mut self.line);
        self.one(&l);
        if self.counted && self.used.output > 0 {
            return (self.used, false);
        }
        // (a word of an answer travels in about a hundred letters of wrapping)
        let u = Used { input: if self.counted { self.used.input } else { asked as u64 / 3 }, output: (self.letters / 100) as u64, ..self.used };
        (u, true)
    }
}

/// the words of a whole answer, in each of the three forms
fn answer(b: &Value) -> String {
    if let Some(t) = b.pointer("/choices/0/message/content").and_then(Value::as_str) {
        return t.to_string();
    }
    let parts = b["content"].as_array().cloned().unwrap_or_else(|| b["output"].as_array().into_iter().flatten().filter_map(|o| o["content"].as_array()).flatten().cloned().collect());
    parts.iter().filter(|p| matches!(str_of(p, "type"), "text" | "output_text")).map(|p| str_of(p, "text")).collect::<Vec<_>>().join("")
}

// ---------------------------------------------------------------- what is new in a request
/// the words of one message, without pictures and other data
fn words(v: &Value, out: &mut String) {
    match v {
        Value::String(t) if !(t.starts_with("data:") || (t.len() > 2000 && !t.contains([' ', '\n']))) => {
            out.push_str(t);
            out.push('\n');
        }
        Value::Array(a) => a.iter().for_each(|x| words(x, out)),
        Value::Object(o) => o.iter().filter(|(k, _)| !matches!(k.as_str(), "role" | "type" | "id" | "tool_call_id" | "call_id" | "tool_use_id" | "signature" | "media_type" | "encrypted_content")).for_each(|(_, x)| words(x, out)),
        _ => {}
    }
}
fn mark(v: &Value) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    v.to_string().hash(&mut h);
    h.finish()
}
/// every part of a request that can hold words: where it is, and itself
fn parts(body: &Value) -> Vec<(String, &Value)> {
    let single = ["system", "instructions"].into_iter().filter(|k| !body[*k].is_null()).map(|k| (format!("/{}", k), &body[k]));
    let lists = ["messages", "input"].into_iter().flat_map(|k| match &body[k] {
        Value::Array(a) => a.iter().enumerate().map(|(i, m)| (format!("/{}/{}", k, i), m)).collect(),
        Value::Null => vec![],
        m => vec![(format!("/{}", k), m)],
    });
    single.chain(lists).collect()
}
/// a picture's data, in each of the three forms
fn data_of(v: &Value) -> Option<&str> {
    let url = v.pointer("/image_url/url").or(v.get("image_url")).and_then(Value::as_str).and_then(|u| u.strip_prefix("data:")?.split_once(";base64,"));
    url.map(|u| u.1).or_else(|| v.pointer("/source/data").and_then(Value::as_str))
}
/// what was looked at in a chat, part by part
#[derive(Default, Clone)]
struct Seen {
    fine: HashSet<u64>,
    /// the owner kept it back
    kept: HashSet<u64>,
    /// its pictures cannot be read
    blind: HashSet<u64>,
}
/// the words in the pictures of a part. One that cannot be read is taken out (false): what stands in it is not known
fn seen_words(v: &mut Value, read: &dyn Fn(&str) -> Option<String>, out: &mut String) -> bool {
    if let Some(d) = data_of(v) {
        return match read(d) {
            Some(t) => {
                *out += &(t + "\n");
                true
            }
            None => {
                *v = json!({"type": if v["type"] == json!("input_image") { "input_text" } else { "text" }, "text": "(Vabrik could not check the words in this picture, so it was not sent.)"});
                false
            }
        };
    }
    match v {
        Value::Array(a) => a.iter_mut().fold(true, |ok, x| seen_words(x, read, out) && ok),
        Value::Object(o) => o.values_mut().fold(true, |ok, x| seen_words(x, read, out) && ok),
        _ => true,
    }
}
/// the owner said no: the part stays in its place, without its words, so that the chat can go on
fn hide(m: &mut Value, say: &str) {
    if m.is_string() {
        *m = json!(say);
        return;
    }
    for k in ["output", "arguments"] {
        if !m[k].is_null() {
            m[k] = json!(if k == "output" { say } else { "{}" });
        }
    }
    for c in m["tool_calls"].as_array_mut().into_iter().flatten() {
        c["function"]["arguments"] = json!("{}");
    }
    match &mut m["content"] {
        Value::String(t) => *t = say.into(),
        Value::Array(a) => {
            for b in a.iter_mut() {
                match str_of(b, "type") {
                    "tool_result" => b["content"] = json!(say),
                    "tool_use" => b["input"] = json!({}),
                    "input_text" | "output_text" | "text" => b["text"] = json!(say),
                    _ => *b = json!({"type": "text", "text": say}),
                }
            }
        }
        _ => {}
    }
}
/// written by the owner, not a tool's answer
fn of_owner(m: &Value) -> bool {
    m.is_string() || (m["role"] == json!("user") && !m["content"].as_array().is_some_and(|a| a.iter().any(|b| b["type"] == json!("tool_result"))))
}

// ---------------------------------------------------------------- the way out
struct Pass {
    lid: Option<u64>,
    /// "<service>/<model>": the only one it is good for
    model: String,
}
#[derive(Default)]
pub struct Desk {
    port: Mutex<Option<u16>>,
    passes: Mutex<HashMap<String, Pass>>,
    /// by chat: what was looked at and may go, and what the owner kept back
    seen: Mutex<HashMap<String, Seen>>,
    money: Mutex<()>,
}
struct Asked {
    verb: String,
    path: String,
    pass: String,
    version: String,
    beta: String,
    body: Vec<u8>,
}
fn asked(s: &TcpStream) -> std::io::Result<Option<Asked>> {
    let mut r = BufReader::new(s.try_clone()?);
    let line = |r: &mut BufReader<TcpStream>| {
        let mut l = String::new();
        r.by_ref().take(16 << 10).read_line(&mut l).map(|n| (n, l))
    };
    let first = line(&mut r)?.1;
    let mut w = first.split_whitespace();
    let mut a = Asked { verb: w.next().unwrap_or("").into(), path: w.next().unwrap_or("").into(), pass: String::new(), version: String::new(), beta: String::new(), body: vec![] };
    let mut len = 0usize;
    for _ in 0..200 {
        let (n, l) = line(&mut r)?;
        if n == 0 || l.trim().is_empty() {
            if len > BODY {
                return Ok(None);
            }
            a.body = vec![0; len];
            r.read_exact(&mut a.body)?;
            return Ok(Some(a));
        }
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim();
        match k.to_lowercase().as_str() {
            "content-length" => len = v.parse().unwrap_or(BODY + 1),
            "authorization" => a.pass = v.strip_prefix("Bearer ").unwrap_or(v).into(),
            "x-api-key" => a.pass = v.into(),
            "anthropic-version" => a.version = v.into(),
            "anthropic-beta" => a.beta = v.into(),
            _ => {}
        }
    }
    Ok(None)
}
fn reply(s: &mut TcpStream, status: u16, say: &str, wait: Option<&str>) -> std::io::Result<()> {
    let b = json!({"error": {"message": say, "type": "vabrik", "code": status}}).to_string();
    let w = wait.map(|w| format!("Retry-After: {}\r\n", w)).unwrap_or_default();
    s.write_all(format!("HTTP/1.1 {} .\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n{}", status, b.len(), w, b).as_bytes())
}

impl Shared {
    fn service_port(self: &Arc<Self>) -> Result<u16, String> {
        let mut on = held(&self.service.port);
        if let Some(p) = *on {
            return Ok(p);
        }
        let l = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("The way to the paid service could not be opened: {}", e))?;
        let port = l.local_addr().map_err(|e| e.to_string())?.port();
        *on = Some(port);
        let me: Weak<Shared> = Arc::downgrade(self);
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let Some(be) = me.upgrade() else { return };
                std::thread::spawn(move || {
                    let _ = be.service_serve(s);
                });
            }
        });
        Ok(port)
    }
    /// what a model's agent gets: the settings file for its folder is written by core.rs with this port
    pub(crate) fn service_agent(self: &Arc<Self>, card: &Value) -> Result<Value, String> {
        Ok(agent_models(card, self.service_port()?))
    }
    /// a throw-away pass for one agent and one model
    pub(crate) fn service_pass(&self, card: &Value) -> String {
        let p = rand_hex(24);
        held(&self.service.passes).insert(p.clone(), Pass { lid: None, model: str_of(&card["api"], "modelId").into() });
        p
    }
    pub(crate) fn service_bind(&self, pass: &str, lid: u64) {
        if let Some(p) = held(&self.service.passes).get_mut(pass) {
            p.lid = Some(lid);
        }
    }
    /// (the port, and the pass of the last chat of a paid service: only a test asks)
    pub fn service_way_for_a_test(&self) -> (u16, String) {
        if !self.cfg.test_mode {
            return (0, String::new());
        }
        let p = held(&self.service.passes).iter().filter(|p| p.1.model.ends_with("/deep-1")).max_by_key(|p| p.1.lid).map(|p| p.0.clone());
        (held(&self.service.port).unwrap_or(0), p.unwrap_or_default())
    }
    pub(crate) fn service_ended(&self, lid: u64) {
        held(&self.service.passes).retain(|_, p| p.lid != Some(lid));
    }

    fn service_serve(self: &Arc<Self>, mut s: TcpStream) -> std::io::Result<()> {
        s.set_read_timeout(Some(Duration::from_secs(60)))?;
        let _ = s.set_nodelay(true);
        let Some(a) = asked(&s)? else { return reply(&mut s, 413, "This request is too large.", None) };
        let who = held(&self.service.passes).get(&a.pass).map(|p| (p.lid, p.model.clone()));
        let Some((Some(lid), model)) = who else { return reply(&mut s, 403, "Vabrik does not know this program.", None) };
        let (sid, raw) = model.split_once('/').unwrap_or_default();
        let Some(sv) = one(&self.cfg, sid) else { return reply(&mut s, 400, "This service was removed on the Setup page.", None) };
        let name = str_of(&sv, "name").to_string();
        let (Some(api), Ok(at)) = (Api::of(str_of(&sv, "api")), place(str_of(&sv, "base"), self.cfg.test_mode)) else { return reply(&mut s, 400, "The address of this service is not right.", None) };
        // the one path of its form at the one address, and nothing else of the service: not its files, not the account
        let end = a.path.split('?').next().unwrap_or("");
        let want = format!("/{}/{}{}", sid, str_of(&sv, "base").trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/'), api.path());
        if a.verb != "POST" || end != want {
            return reply(&mut s, 404, "Only questions to the chosen model go out.", None);
        }
        let Ok(mut body) = serde_json::from_slice::<Value>(&a.body) else { return reply(&mut s, 400, "This request cannot be read.", None) };
        if body["model"] != json!(model) {
            return reply(&mut s, 403, "Only the chosen model is asked.", None);
        }
        body["model"] = json!(raw);
        if let Err(e) = self.service_may(lid, sid, &name, &sv, &mut body) {
            return reply(&mut s, 400, &e, None);
        }
        let Some(key) = keys(&self.cfg).get(sid).and_then(Value::as_str).map(String::from) else { return reply(&mut s, 401, &format!("The key for {} is gone. Put it in again on the Setup page.", name), None) };
        let mut h = format!("Content-Type: application/json\r\nAccept: text/event-stream, application/json\r\n{}", api.key(&key));
        let plain = |t: &str| !t.is_empty() && t.len() < 400 && t.bytes().all(|b| b.is_ascii_graphic() || b == b' ');
        if api == Api::Messages {
            h += &format!("anthropic-version: {}\r\n", if plain(&a.version) { a.version.as_str() } else { "2023-06-01" });
            if plain(&a.beta) {
                h += &format!("anthropic-beta: {}\r\n", a.beta);
            }
        }
        let out = body.to_string();
        let (mut meter, mut begun, mut bad, mut wait) = (Meter::new(api), false, None, None);
        let mut err: Vec<u8> = vec![];
        let r = send(&at, "POST", api.path(), &h, out.as_bytes(), QUIET, &mut |head, b| {
            if head.status != 200 {
                (bad, wait) = (Some(head.status), head.wait.clone());
                err.extend_from_slice(b);
                return err.len() < 64 << 10;
            }
            if !begun {
                begun = true;
                if s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {}\r\nConnection: close\r\n\r\n", if head.json { "application/json" } else { "text/event-stream" }).as_bytes()).is_err() {
                    return false;
                }
            }
            meter.feed(b);
            // (the owner pressed Stop: the agent hangs up, and so does this)
            s.write_all(b).and_then(|_| s.flush()).is_ok()
        });
        if begun {
            let (u, guessed) = meter.end(out.len());
            self.service_book(Some(lid), &sv, raw, &u, guessed);
        }
        if let Some(st) = bad {
            return reply(&mut s, st, &refusal(&name, st, &serde_json::from_slice(&err).unwrap_or_default()), wait.as_deref());
        }
        match r {
            Err(e) if !begun => reply(&mut s, 502, &e, None),
            _ => Ok(()),
        }
    }

    /// may this go out? The last look before each request, whatever was allowed when the chat began
    fn service_may(self: &Arc<Self>, lid: u64, sid: &str, name: &str, sv: &Value, body: &mut Value) -> Result<(), String> {
        let limit = sv["limit"].as_f64().unwrap_or(0.0);
        let (usd, _) = spent(&self.cfg, sid);
        if usd >= limit {
            return Err(format!("This month's limit for {} is reached: {} of {}. You can raise it on the Setup page.", name, dollars(usd), dollars(limit)));
        }
        let (kind, cwd, chat) = {
            let c = self.lock();
            let l = c.lives.get(&lid).ok_or("This chat has ended.")?;
            (l.kind.clone(), l.cwd.clone(), l.id.clone().unwrap_or_else(|| format!("live {}", lid)))
        };
        if kind == LiveKind::Research || self.forced_local(Path::new(&cwd)) {
            return Err(format!("This stays on this PC: {} may not get it. Nothing was sent.", name));
        }
        // (asked at every request, also when nothing in it is new)
        let pid = kind.record().unwrap_or_default().to_string();
        if self.lock().projects.recs.get(&pid).is_none_or(|r| crate::chats::closed_to(r, PROVIDER)) {
            return Err(format!("This stays on this PC now: {} may not get it. Nothing was sent.", name));
        }
        let Seen { fine, kept, blind } = held(&self.service.seen).get(&chat).cloned().unwrap_or_default();
        let (mut new, mut away, mut unseen) = (vec![], vec![], vec![]);
        for (at, m) in parts(body) {
            let k = mark(m);
            if blind.contains(&k) {
                unseen.push(at.clone());
            }
            if kept.contains(&k) {
                away.push(at);
            } else if !fine.contains(&k) {
                new.push((at, k));
            }
        }
        let (n, last) = (new.len(), parts(body).last().map(|p| p.0.clone()).unwrap_or_default());
        let read = |d: &str| crate::prints::unbase64(d).and_then(|b| crate::toolbox::look::words_in(&b, &self.cfg).ok());
        for at in unseen {
            if let Some(m) = body.pointer_mut(&at) {
                seen_words(m, &|_| None, &mut String::new());
            }
        }
        let new: Vec<(String, u64, String)> = new
            .into_iter()
            .map(|(at, k)| {
                let mut t = String::new();
                if let Some(m) = body.pointer_mut(&at) {
                    // (one that cannot be read takes the others of its message with it, now and at every later request)
                    if !seen_words(m, &read, &mut t) {
                        seen_words(m, &|_| None, &mut t);
                        held(&self.service.seen).entry(chat.clone()).or_default().blind.insert(k);
                    }
                    words(m, &mut t);
                }
                (at, k, t)
            })
            .collect();
        let say = format!("(Vabrik withheld this: its look for secrets found something, and the owner kept it from {}.)", name);
        if n > 0 {
            let all = new.iter().map(|x| x.2.as_str()).collect::<Vec<_>>().join("\n");
            let mine = body.pointer(&last).is_some_and(of_owner);
            let r = self.egress_check(lid, &json!({"kind": if mine { "prompt" } else { "tool-result" }, "text": all}));
            let (mut good, mut bad): (Vec<_>, Vec<_>) = (new, vec![]);
            if r["allow"] != json!(true) {
                // (closed in the meantime, or found only in the whole and not in one part: nothing goes)
                if r["secrets"] != json!(true) {
                    return Err(str_of(&r, "reason").to_string());
                }
                (bad, good) = good.into_iter().partition(|x| self.finds(&pid, &x.2));
                if bad.is_empty() {
                    return Err(str_of(&r, "reason").to_string());
                }
            }
            let mut all = held(&self.service.seen);
            let e = all.entry(chat).or_default();
            e.fine.extend(good.iter().map(|x| x.1));
            e.kept.extend(bad.iter().map(|x| x.1));
            // (the owner's own message ends here)
            if mine && bad.iter().any(|x| x.0 == last) {
                return Err(str_of(&r, "reason").to_string());
            }
            away.extend(bad.into_iter().map(|x| x.0));
        }
        for at in away {
            if let Some(m) = body.pointer_mut(&at) {
                hide(m, &say);
            }
        }
        Ok(())
    }
    /// what an answer took, on the chat or the task it was for (as a company's own count: core.rs, "od_usage")
    fn usage_of(self: &Arc<Self>, lid: u64, ev: Value) {
        let (sid, kind, total) = {
            let mut c = self.lock();
            let Some(l) = c.lives.get_mut(&lid) else { return };
            crate::core::add_usage(&mut l.usage, &ev);
            (l.id.clone(), l.kind.clone(), l.usage.clone())
        };
        self.emit(json!({"t": "usage", "sid": sid, "turn": ev, "total": total}));
        self.record_usage(&kind, &ev, &total);
    }
    fn service_book(self: &Arc<Self>, lid: Option<u64>, sv: &Value, model: &str, u: &Used, guessed: bool) {
        let sid = str_of(sv, "id");
        let m = sv["models"].as_array().and_then(|l| l.iter().find(|m| m["id"] == json!(model))).cloned().unwrap_or_default();
        let usd = u.usd(&m["cost"]);
        {
            let _g = held(&self.service.money);
            let f = dir(&self.cfg).join("spent.json");
            let mut v = read_json(&f).filter(Value::is_object).unwrap_or(json!({}));
            let (had, n) = { let x = &v[month().as_str()][sid]; (x["usd"].as_f64().unwrap_or(0.0), x["answers"].as_u64().unwrap_or(0)) };
            v[month().as_str()][sid] = json!({"usd": had + usd, "answers": n + 1});
            // (a year is enough)
            if let Some(o) = v.as_object_mut() {
                let mut old: Vec<String> = o.keys().cloned().collect();
                old.sort();
                old.iter().rev().skip(13).for_each(|k| drop(o.remove(k)));
            }
            let _ = write_json(&f, &v);
        }
        if let Some(lid) = lid {
            let t = json!({"input": u.input, "output": u.output, "cacheRead": u.hit, "cacheWrite": u.write, "total": u.input + u.output + u.hit + u.write, "costUsd": usd});
            self.usage_of(lid, json!({"type": "od_usage", "provider": PROVIDER, "usage": t, "costUsd": usd, "guessed": guessed, "models": {str_of(&m, "label"): t}}));
        }
        self.emit(json!({"t": "services"}));
    }

    // ---------------------------------------------------------------- the Setup page
    /// for the window: every service with what it cost, never its key
    pub fn services_view(&self) -> Vec<Value> {
        let k = keys(&self.cfg);
        all(&self.cfg)
            .into_iter()
            .map(|mut s| {
                let (usd, n) = spent(&self.cfg, str_of(&s, "id"));
                (s["usd"], s["answers"], s["key"]) = (json!(usd), json!(n), json!(k.contains_key(str_of(&s, "id"))));
                s
            })
            .collect()
    }
    /// ask a service which models it has: that also shows whether the key is right. Nothing is kept yet
    pub fn service_look(&self, v: &Value, key: &str) -> Result<Value, String> {
        let key = key.trim();
        let id = str_of(v, "known");
        let know = data(&self.cfg, id).filter(|_| KNOWN.iter().any(|k| k.0 == id)).and_then(|d| of_data(&d));
        let (api, base, models) = match know {
            Some(k) if !self.cfg.test_mode || str_of(v, "base").is_empty() => k,
            k => (Api::of(str_of(v, "api")).unwrap_or(Api::Chat), str_of(v, "base").trim().trim_end_matches('/').to_string(), k.map(|k| k.2).unwrap_or_default()),
        };
        let at = place(&base, self.cfg.test_mode)?;
        // (one that is changed keeps its key)
        let kept = keys(&self.cfg).get(str_of(v, "id")).and_then(Value::as_str).filter(|_| one(&self.cfg, str_of(v, "id")).is_some_and(|s| s["base"] == json!(base))).map(String::from);
        let key = if key.is_empty() { kept.ok_or("Paste your key first.")? } else { key.to_string() };
        if key.len() > 4096 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("This is no key: it has spaces or other signs in it.".into());
        }
        let name = if str_of(v, "name").trim().is_empty() { at.host.clone() } else { one_line(str_of(v, "name"), 40) };
        let h = format!("Accept: application/json\r\n{}{}", api.key(&key), if api == Api::Messages { "anthropic-version: 2023-06-01\r\n" } else { "" });
        let (st, b) = whole(&at, "GET", api.list(), &h, &[], Duration::from_secs(30))?;
        if st != 200 {
            return Err(refusal(&name, st, &b));
        }
        let l = b["data"].as_array().or(b["models"].as_array()).or(b.as_array()).ok_or_else(|| format!("{} answered, but not with a list of models. Is the address right?", name))?;
        let mut out: Vec<Value> = l.iter().filter_map(|m| Some((m["id"].as_str().filter(|i| !i.is_empty() && i.len() < 200)?, m))).filter(|(i, _)| offered(i)).map(|(i, m)| model_of(i, models.get(i), m)).collect();
        out.sort_by_key(|m| (m["known"] != json!(true), str_of(m, "label").to_lowercase()));
        out.dedup_by(|a, b| a["id"] == b["id"]);
        Ok(json!({"api": api.word(), "base": base, "name": name, "models": out}))
    }
    /// keep a service, or change one: {"id" (of one that is there), "name", "base", "api", "limit", "models"}; an empty key leaves the old one
    pub fn service_keep(self: &Arc<Self>, v: &Value, key: &str) -> Result<String, String> {
        let base = str_of(v, "base").trim().trim_end_matches('/').to_string();
        place(&base, self.cfg.test_mode)?;
        let api = Api::of(str_of(v, "api")).ok_or("Which form its requests have is not known.")?;
        let name = one_line(str_of(v, "name"), 40);
        if name.trim().is_empty() {
            return Err("Give it a name.".into());
        }
        let limit = v["limit"].as_f64().filter(|l| l.is_finite() && *l > 0.0 && *l <= 10_000.0).ok_or("The limit has to be more than 0 and at most 10,000 dollars a month.")?;
        let models = v["models"].as_array().filter(|l| !l.is_empty()).ok_or("Pick at least one model.")?;
        if models.len() > MODELS_MAX {
            return Err(format!("At most {} models of one service.", MODELS_MAX));
        }
        let mut keep = vec![];
        for m in models {
            let Some(cost) = price(&m["cost"]) else {
                return Err(format!("What does {} cost? Without a price the limit cannot be kept.", str_of(m, "label")));
            };
            let mut m = m.clone();
            m["cost"] = cost;
            keep.push(m);
        }
        let mut l = all(&self.cfg);
        let old = l.iter().position(|s| !str_of(v, "id").is_empty() && s["id"] == v["id"]);
        let id = match old {
            Some(i) => str_of(&l[i], "id").to_string(),
            None => {
                let plain: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
                let plain = plain.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
                let plain = if plain.is_empty() { "service".to_string() } else { plain };
                (1..).map(|n| if n == 1 { plain.clone() } else { format!("{}-{}", plain, n) }).find(|i| !l.iter().any(|s| s["id"] == json!(i))).unwrap_or(plain)
            }
        };
        let mut k = keys(&self.cfg);
        // (a key goes to the address it was given for, and to no other)
        if old.is_some_and(|i| l[i]["base"] != json!(base)) && key.trim().is_empty() {
            return Err("The address is a new one: paste the key for it.".into());
        }
        if !key.trim().is_empty() {
            k.insert(id.clone(), json!(key.trim()));
            keys_put(&self.cfg, &k)?;
        } else if !k.contains_key(&id) {
            return Err("Paste your key first.".into());
        }
        let rec = json!({"id": id, "name": name, "base": base, "api": api.word(), "known": v["known"], "limit": limit, "models": keep, "added": old.map(|i| l[i]["added"].clone()).unwrap_or(json!(now_ms()))});
        match old {
            Some(i) => l[i] = rec,
            None => l.push(rec),
        }
        write_json(&dir(&self.cfg).join("services.json"), &json!(l)).map_err(|e| e.to_string())?;
        self.service_told();
        Ok(id)
    }
    /// what the first small question to a model showed ("tools", "talks", or what went wrong)
    pub fn service_note(&self, sid: &str, model: &str, t: &str) {
        let mut l = all(&self.cfg);
        let m = l.iter_mut().find(|s| s["id"] == json!(sid)).and_then(|s| s["models"].as_array_mut()?.iter_mut().find(|m| m["id"] == json!(model)));
        if let Some(m) = m {
            m["tried"] = json!(one_line(t, 200));
            let _ = write_json(&dir(&self.cfg).join("services.json"), &json!(l));
            self.emit(json!({"t": "services"}));
        }
    }
    /// it and its key are gone; what it cost stays in the list of the month
    pub fn service_remove(self: &Arc<Self>, sid: &str) -> Result<(), String> {
        let mut k = keys(&self.cfg);
        k.remove(sid);
        keys_put(&self.cfg, &k)?;
        let l: Vec<Value> = all(&self.cfg).into_iter().filter(|s| s["id"] != json!(sid)).collect();
        write_json(&dir(&self.cfg).join("services.json"), &json!(l)).map_err(|e| e.to_string())?;
        self.service_told();
        Ok(())
    }
    fn service_told(&self) {
        // (its models have their names from now on: chats.rs chat_label)
        self.card_names.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.emit(json!({"t": "services"}));
        self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
    }
    /// one question and its whole answer: (the answer, whether the service counted it). The limit and the key are looked at here
    fn service_once(self: &Arc<Self>, lid: Option<u64>, sv: &Value, api: Api, body: &Value) -> Result<(Value, bool), String> {
        let (sid, name, at) = (str_of(sv, "id"), str_of(sv, "name").to_string(), place(str_of(sv, "base"), self.cfg.test_mode)?);
        let (usd, _) = spent(&self.cfg, sid);
        if usd >= sv["limit"].as_f64().unwrap_or(0.0) {
            return Err(format!("This month's limit for {} is reached.", name));
        }
        let key = keys(&self.cfg).get(sid).and_then(Value::as_str).map(String::from).ok_or_else(|| format!("The key for {} is gone. Put it in again on the Setup page.", name))?;
        let h = format!("Content-Type: application/json\r\nAccept: application/json\r\n{}{}", api.key(&key), if api == Api::Messages { "anthropic-version: 2023-06-01\r\n" } else { "" });
        let out = body.to_string();
        let (st, b) = whole(&at, "POST", api.path(), &h, out.as_bytes(), Duration::from_secs(180))?;
        if st != 200 {
            return Err(refusal(&name, st, &b));
        }
        let mut u = Used::default();
        let counted = u.read(api, &b);
        if !counted {
            u.input = out.len() as u64 / 3;
            u.output = b.to_string().len() as u64 / 4;
        }
        self.service_book(lid, sv, str_of(body, "model"), &u, !counted);
        Ok((b, counted))
    }
    /// a question on the side of a chat that is at work (aside.rs), without tools
    pub(crate) fn service_ask(self: &Arc<Self>, lid: u64, model: &str, how: &str, text: &str) -> Result<String, String> {
        let (sid, raw) = model.split_once('/').ok_or("This chat's model is not there any more.")?;
        let sv = one(&self.cfg, sid).ok_or("This service was removed on the Setup page.")?;
        let api = Api::of(str_of(&sv, "api")).ok_or("Which form its requests have is not known.")?;
        let one = json!([{"role": "user", "content": text}]);
        let mut body = match api {
            Api::Chat => json!({"model": raw, "stream": false, "messages": [{"role": "system", "content": how}, {"role": "user", "content": text}]}),
            Api::Responses => json!({"model": raw, "stream": false, "store": false, "instructions": how, "input": one}),
            Api::Messages => json!({"model": raw, "stream": false, "max_tokens": 4000, "system": how, "messages": one}),
        };
        self.service_may(lid, sid, str_of(&sv, "name"), &sv, &mut body)?;
        let (b, _) = self.service_once(Some(lid), &sv, api, &body)?;
        Ok(answer(&b))
    }
    /// one small question to a model that was just added: does it answer, and can it use tools? It costs a fraction of a cent
    pub fn service_try(self: &Arc<Self>, sid: &str, model: &str) -> Result<Value, String> {
        let sv = one(&self.cfg, sid).ok_or("This service is gone.")?;
        let api = Api::of(str_of(&sv, "api")).ok_or("Which form its requests have is not known.")?;
        let (ask, shape) = ("Call the tool \"ready\" now, and write nothing else.", json!({"type": "object", "properties": {}}));
        let about = "Say that you are ready";
        let body = match api {
            Api::Chat => json!({"model": model, "stream": false, "messages": [{"role": "user", "content": ask}], "tools": [{"type": "function", "function": {"name": "ready", "description": about, "parameters": shape}}]}),
            Api::Responses => json!({"model": model, "stream": false, "store": false, "input": ask, "tools": [{"type": "function", "name": "ready", "description": about, "parameters": shape}]}),
            Api::Messages => json!({"model": model, "stream": false, "max_tokens": 1000, "messages": [{"role": "user", "content": ask}], "tools": [{"name": "ready", "description": about, "input_schema": shape}]}),
        };
        let t = Instant::now();
        let (b, counted) = self.service_once(None, &sv, api, &body)?;
        let tools = b.pointer("/choices/0/message/tool_calls").and_then(Value::as_array).is_some_and(|l| !l.is_empty())
            || ["/output", "/content"].iter().filter_map(|p| b.pointer(p).and_then(Value::as_array)).flatten().any(|x| matches!(str_of(x, "type"), "function_call" | "tool_use"));
        Ok(json!({"tools": tools, "ms": t.elapsed().as_millis() as u64, "counted": counted}))
    }
}
/// "$0.42"; less than a cent says so
pub fn dollars(v: f64) -> String {
    if v > 0.0 && v < 0.01 { "less than $0.01".into() } else { format!("${:.2}", v) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_key_goes_only_to_a_name_on_the_internet_over_https() {
        assert_eq!(place("https://api.deepseek.com/", false), Ok(Place { host: "api.deepseek.com".into(), port: 443, path: "".into(), secure: true }));
        assert_eq!(place(" https://openrouter.ai/api/v1/ ", false).unwrap().path, "/api/v1");
        for bad in ["http://api.deepseek.com", "https://127.0.0.1/v1", "https://192.168.0.4/v1", "https://[::1]/v1", "https://localhost/v1", "https://nas.local/v1", "https://box.lan", "https://printer/v1",
            "https://me:pw@api.deepseek.com", "https://api.deepseek.com/?to=x", "https://api.deepseek.com/#x", "ftp://api.deepseek.com", "api.deepseek.com", "", "http://127.0.0.1:9/v1", "https://0x7f000001/v1", "https://2130706433/"] {
            assert!(place(bad, false).is_err(), "{}", bad);
        }
        // the stand-in of the tests, and only there
        assert!(place("http://127.0.0.1:9/v1", true).is_ok() && place("http://127.0.0.2:9/v1", true).is_err() && place("http://example.com", true).is_err());
    }
    #[test]
    fn an_answer_is_counted_in_each_of_the_three_forms() {
        let mut m = Meter::new(Api::Chat);
        // (in pieces, as it comes)
        let t = "data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":1000,\"completion_tokens\":50,\"prompt_cache_hit_tokens\":600}}\n\ndata: [DONE]\n\n";
        t.as_bytes().chunks(7).for_each(|c| m.feed(c));
        let (u, guessed) = m.end(4000);
        assert_eq!((u.input, u.hit, u.output, guessed), (400, 600, 50, false));
        let cost = json!({"input": 0.3, "output": 1.2, "cacheRead": 0.006, "cacheWrite": 0.3});
        assert!((u.usd(&cost) - (400.0 * 0.3 + 600.0 * 0.006 + 50.0 * 1.2) / 1e6).abs() < 1e-12);
        let mut m = Meter::new(Api::Responses);
        m.feed(b"event: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":100,\"output_tokens\":7,\"input_tokens_details\":{\"cached_tokens\":40}}}}\n\n");
        assert_eq!(m.end(0), (Used { input: 60, hit: 40, write: 0, output: 7, said: None }, false));
        let mut m = Meter::new(Api::Messages);
        m.feed(b"data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"cache_read_input_tokens\":90,\"cache_creation_input_tokens\":5,\"output_tokens\":1}}}\n\n");
        m.feed(b"data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":33}}\n\n");
        assert_eq!(m.end(0), (Used { input: 10, hit: 90, write: 5, output: 33, said: None }, false));
        // the service's own price goes before ours; a whole answer without a line's end is read too
        let mut m = Meter::new(Api::Chat);
        m.feed(b"{\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":2,\"cost\":0.05}}");
        assert_eq!(m.end(0).0.usd(&cost), 0.05);
        // one that was cut off costs as well
        let mut m = Meter::new(Api::Chat);
        (0..200).for_each(|_| m.feed(b"data: {\"choices\":[{\"delta\":{\"content\":\"word \"}}],\"id\":\"0123456789012345678901234567890123456789\"}\n\n"));
        let (u, guessed) = m.end(3000);
        assert!(guessed && u.input == 1000 && u.output > 100, "{:?}", u);
    }
    #[test]
    fn every_part_with_words_is_looked_at_in_each_form() {
        let all = |b: &Value| {
            let mut t = String::new();
            parts(b).iter().for_each(|p| words(p.1, &mut t));
            t
        };
        let b = json!({"system": "rules", "messages": [{"role": "user", "content": [{"type": "text", "text": "look"}, {"type": "image_url", "image_url": {"url": "data:image/png;base64,AAAA"}}]},
            {"role": "assistant", "content": null, "tool_calls": [{"id": "c1", "function": {"name": "read", "arguments": "{\"path\":\"a.txt\"}"}}]}, {"role": "tool", "tool_call_id": "c1", "content": "the file's words"}]});
        let t = all(&b);
        assert!(parts(&b).len() == 4 && t.contains("rules") && t.contains("look") && t.contains("a.txt") && t.contains("the file's words") && !t.contains("AAAA"), "{}", t);
        assert!(all(&json!({"input": "one line"})).contains("one line"));
        assert!(all(&json!({"instructions": "be brief", "input": [{"type": "function_call_output", "call_id": "x", "output": "read words"}]})).contains("read words"));
        assert!(all(&json!({"messages": [{"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t", "content": [{"type": "text", "text": "third form"}]}]}]})).contains("third form"));
        // a picture is read; one that cannot be read does not go
        for p in [json!({"type": "image_url", "image_url": {"url": "data:image/png;base64,GOOD"}}), json!({"type": "input_image", "image_url": "data:image/png;base64,GOOD"}), json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "GOOD"}})] {
            let (mut m, mut t) = (json!({"role": "user", "content": [p]}), String::new());
            assert!(seen_words(&mut m, &|d| (d == "GOOD").then(|| "on the picture".into()), &mut t) && t.contains("on the picture") && m.to_string().contains("GOOD"), "{}", m);
            assert!(!seen_words(&mut m, &|_| None, &mut t) && !m.to_string().contains("GOOD") && m.to_string().contains("could not check"), "{}", m);
        }
    }
    #[test]
    fn what_was_kept_back_leaves_its_place_and_not_its_words() {
        for mut m in [json!({"role": "tool", "tool_call_id": "c", "content": "SECRET"}), json!({"type": "function_call_output", "call_id": "c", "output": "SECRET"}), json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": "c", "content": "SECRET"}]}),
            json!({"role": "assistant", "content": "SECRET", "tool_calls": [{"id": "c", "function": {"name": "write", "arguments": "SECRET"}}]}), json!({"role": "user", "content": [{"type": "text", "text": "SECRET"}]}), json!("SECRET")] {
            hide(&mut m, "withheld");
            assert!(!m.to_string().contains("SECRET") && (m.to_string().contains("withheld")), "{}", m);
        }
        assert!(of_owner(&json!({"role": "user", "content": "x"})) && !of_owner(&json!({"role": "user", "content": [{"type": "tool_result"}]})) && !of_owner(&json!({"role": "tool", "content": "x"})));
    }
    #[test]
    fn a_model_is_described_by_the_data_or_by_the_services_own_list() {
        let d = json!({"id": "deepseek-flash", "name": "DeepSeek V4.1 Flash", "reasoning": true, "thinkingLevelMap": {"minimal": null, "low": "low", "medium": null, "high": "high", "max": "max"}, "input": ["text", "image"],
            "cost": {"input": 0.3, "output": 1.2, "cacheRead": 0.006, "cacheWrite": 0}, "contextWindow": 1000000, "maxTokens": 384000, "compat": {"thinkingFormat": "deepseek"}});
        let m = model_of("deepseek-flash", Some(&d), &json!({"id": "deepseek-flash"}));
        assert_eq!((m["levels"].clone(), m["pictures"].clone(), m["cost"]["cacheRead"].clone(), m["cost"]["cacheWrite"].clone()), (json!(["off", "low", "high", "max"]), json!(true), json!(0.006), json!(0.3)));
        let m = model_of("a/b", None, &json!({"id": "a/b", "name": "B of A", "context_length": 200000, "pricing": {"prompt": "0.0000005", "completion": "0.000002"}, "architecture": {"input_modalities": ["text", "image"]}, "supported_parameters": ["tools", "reasoning"]}));
        assert!((m["cost"]["input"].as_f64().unwrap() - 0.5).abs() < 1e-9 && m["context"] == json!(200000) && m["pictures"] == json!(true) && m["reasoning"] == json!(true), "{}", m);
        // "-1" is no price, and no price is not 0
        assert!(model_of("x", None, &json!({"id": "x", "pricing": {"prompt": "-1", "completion": "-1"}}))["cost"].is_null());
        assert!(model_of("x", None, &json!({"id": "x"}))["cost"].is_null());
        assert!(!offered("text-embedding-3") && offered("x/Some-Uncensored-7B") && offered("deepseek-v4-pro"));
    }
    #[test]
    fn the_agent_hears_the_way_and_never_the_key() {
        let s = json!({"id": "openrouter", "name": "OpenRouter", "base": "https://openrouter.ai/api/v1", "api": "openai-completions"});
        let c = card_of(&s, &model_of("a/b:free", None, &json!({"id": "a/b:free", "pricing": {"prompt": "0", "completion": "0"}})));
        assert_eq!(str_of(&c, "id"), "service:openrouter/a/b:free");
        let m = agent_models(&c, 4711);
        let p = &m["providers"]["service"];
        assert_eq!((str_of(p, "baseUrl"), str_of(p, "apiKey"), str_of(&p["models"][0], "id")), ("http://127.0.0.1:4711/openrouter/openrouter.ai/api/v1", "$VABRIK_PASS", "openrouter/a/b:free"));
        assert_eq!(p["compat"]["supportsStore"], json!(false));
    }
    #[test]
    fn a_whole_answer_is_read_in_each_form() {
        assert_eq!(answer(&json!({"choices": [{"message": {"content": "one"}}]})), "one");
        assert_eq!(answer(&json!({"content": [{"type": "thinking", "thinking": "hm"}, {"type": "text", "text": "two"}]})), "two");
        assert_eq!(answer(&json!({"output": [{"type": "reasoning", "summary": []}, {"type": "message", "content": [{"type": "output_text", "text": "three"}]}]})), "three");
    }
    #[test]
    fn a_models_folder_has_a_name_windows_takes() {
        let (a, b) = (folder("service:openrouter/a/b:free"), folder("service:openrouter/a_b:free"));
        assert!(a != b && [&a, &b].iter().all(|f| !f.contains([':', '/', '\\'])), "{} {}", a, b);
    }
    #[test]
    fn a_refusal_says_what_to_do() {
        assert!(refusal("DeepSeek", 401, &json!({})).contains("did not accept the key"));
        assert!(refusal("DeepSeek", 402, &json!({})).contains("no money left"));
        assert!(refusal("X", 302, &json!({})).contains("another address"));
        assert!(refusal("X", 400, &json!({"error": {"message": "max_tokens too large"}})).contains("max_tokens too large"));
        assert_eq!((dollars(0.0).as_str(), dollars(0.004).as_str(), dollars(1.239).as_str()), ("$0.00", "less than $0.01", "$1.24"));
    }
}
