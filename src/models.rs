// Every model that the makers' own programs name for the person's own sign-in, and the person's favorites ("we should also have like a favorites list").
// Claude's, Codex' and Google's programs are asked for their lists. That asks no model and costs nothing: Claude's names them when a run
// begins (`initialize`), Codex' has `model/list`, Google's `agy models`. They are asked together with the look at the plans (plans.rs), at
// most every six hours. What they named stays in state\models.json: it is there at once at the next start, and a model that its maker took
// off the list is still known by its name, for the chats that had it.
// The favorites are kept as what the person changed (state\favorites.json: "add", "drop"): the models Vabrik came with are favorites until
// they are taken away, so a new version of Vabrik can bring new ones.
use crate::core::Shared;
use crate::util::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

/// a list is asked for again after this long
const OLD_MS: u64 = 6 * 3_600_000;
/// so long a model that came since the first look says that it is new
const NEW_MS: u64 = 14 * 86_400_000;
/// a paid service with more models than this shows them behind its own row, not among the favorites
const MANY: usize = 8;

/// the day a model came out, from the makers' own pages (read 29 Dec 2026): their lists carry no dates. One that is not here and was not on
/// the first list came out when Vabrik first saw it; any other stands by its version
const OUT: [(&str, u32); 29] = [
    ("claude-opus-5-6", 20261221),
    ("claude-sonnet-5-6", 20261221),
    ("claude-mythos-5-2", 20261109),
    ("claude-fable-5-2", 20261109),
    ("claude-haiku-5-5", 20261007),
    ("claude-sonnet-5-5", 20260928),
    ("claude-opus-5-5", 20260922),
    ("claude-fable-5-1", 20260901),
    ("claude-mythos-5-1", 20260901),
    ("claude-opus-5", 20260724),
    ("claude-sonnet-5", 20260630),
    ("claude-fable-5", 20260609),
    ("claude-opus-4-8", 20260528),
    ("claude-opus-4-7", 20260416),
    ("claude-opus-4-6", 20260205),
    ("claude-haiku-4-5", 20251015),
    ("gpt-6.3-astra", 20261211),
    ("gpt-6.2-astra", 20261117),
    ("gpt-6.2-sol", 20261117),
    ("gpt-6.1-terra", 20261026),
    ("gpt-6.1-sol", 20260929),
    ("gpt-6-sol", 20260922),
    ("gpt-6-luna", 20260922),
    ("gpt-6-astra", 20260903),
    ("gpt-5.6-luna", 20260709),
    ("gemini-helium", 20261218),
    ("gemini-4-neon", 20261118),
    ("gemini-4-hydrogen", 20261112),
    ("gemini-4-carbon", 20261110),
];

/// one that a maker's program named
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub id: String,
    pub label: String,
    /// the efforts it takes, in Vabrik's words; none: it has no such choice
    pub levels: Vec<String>,
}
struct Known {
    maker: &'static str,
    id: &'static str,
    label: &'static str,
    levels: Vec<&'static str>,
    /// when Vabrik first saw it; 0: it was on the first list already
    seen: u64,
    gone: bool,
}
static KNOWN: RwLock<Vec<Known>> = RwLock::new(Vec::new());
/// the makers whose sign-in is another account's since the last list: that list says nothing about this one
static OTHER: RwLock<Vec<&'static str>> = RwLock::new(Vec::new());
static WRITING: Mutex<()> = Mutex::new(());

/// a word that lasts as long as the program, each only once
pub(crate) fn keep(s: &str) -> &'static str {
    static WORDS: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut w = WORDS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = w.iter().find(|x| **x == s) {
        return x;
    }
    let x: &'static str = String::leak(s.to_string());
    w.push(x);
    x
}
/// a maker, or one more account of Claude's, which has a list of its own ("claude:<id>", accounts.rs)
fn maker(name: &str) -> Option<&'static str> {
    crate::plans::MAKERS.into_iter().find(|m| *m == name).or_else(|| crate::accounts::of_key(name).map(|_| keep(name)))
}
/// whose model it is, whichever account's list named it
fn whose(k: &Known, provider: &str) -> bool {
    k.maker == provider || provider == "claude" && crate::accounts::of_key(k.maker).is_some()
}
/// the ones on the maker's list that Vabrik did not come with and the person did not add on the Updates page
pub fn more(provider: &str) -> Vec<(&'static str, &'static str)> {
    let had = crate::updates::chosen(provider);
    let mut out: Vec<(&'static str, &'static str)> = vec![];
    for k in KNOWN.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|k| whose(k, provider) && !k.gone && !had.iter().any(|h| h.0 == k.id)) {
        if !out.iter().any(|o| o.0 == k.id) {
            out.push((k.id, k.label));
        }
    }
    out
}
/// the name of one that its maker took off the list
pub fn once(provider: &str, id: &str) -> Option<&'static str> {
    KNOWN.read().unwrap_or_else(|e| e.into_inner()).iter().find(|k| whose(k, provider) && k.id == id).map(|k| k.label)
}
/// the efforts the maker's program names for it; None: it was never on a list
pub fn levels(provider: &str, id: &str) -> Option<Vec<&'static str>> {
    KNOWN.read().unwrap_or_else(|e| e.into_inner()).iter().find(|k| whose(k, provider) && k.id == id).map(|k| k.levels.clone())
}
/// does the maker's own program name it for the account that is signed in? None: there is no list of this account yet
pub fn listed(provider: &str, id: &str) -> Option<bool> {
    if OTHER.read().unwrap_or_else(|e| e.into_inner()).contains(&provider) {
        return None;
    }
    let k = KNOWN.read().unwrap_or_else(|e| e.into_inner());
    let l: Vec<&Known> = k.iter().filter(|k| k.maker == provider).collect();
    (!l.is_empty()).then(|| l.iter().any(|k| k.id == id && !k.gone))
}
/// does any of the person's accounts have it? None: one of them has no list yet, and no other names it
fn listed_any(provider: &str, id: &str) -> Option<bool> {
    let mut l = vec![keep(provider)];
    l.extend(KNOWN.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|k| whose(k, provider)).map(|k| k.maker));
    l.dedup();
    let l: Vec<Option<bool>> = l.into_iter().map(|m| listed(m, id)).collect();
    if l.contains(&Some(true)) { Some(true) } else if l.contains(&None) { None } else { Some(false) }
}
/// an account as a mark that says nothing about it: only that it is the same one or another. "": the maker's program names none
pub fn mark_of(parts: &[&str]) -> String {
    if parts.iter().all(|p| p.trim().is_empty()) { String::new() } else { crate::egress::sha256_hex(format!("vabrik account\n{}", parts.join("\n")).as_bytes()).chars().take(16).collect() }
}
fn seen(provider: &str, id: &str) -> u64 {
    KNOWN.read().unwrap_or_else(|e| e.into_inner()).iter().find(|k| whose(k, provider) && k.id == id).map(|k| k.seen).unwrap_or(0)
}

/// "claude-opus-5-6" and "gpt-6.3-astra": 5.6 and 6.3. A date at the end is not a version
fn version(id: &str) -> (u32, u32) {
    let mut n = id.split(['-', '.', '_']).filter(|p| p.len() < 6).filter_map(|p| p.parse::<u32>().ok());
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}
fn dated(id: &str) -> Option<u32> {
    let end = id.rsplit('-').next().filter(|e| e.len() == 8).and_then(|e| e.parse::<u32>().ok());
    let bare = if end.is_some() { &id[..id.len() - 9] } else { id };
    OUT.iter().find(|o| o.0 == bare).map(|o| o.1).or(end)
}
fn day(ms: u64) -> u32 {
    let t = local_time(ms);
    t.year as u32 * 10_000 + t.month as u32 * 100 + t.day as u32
}
/// the place of each in the maker's list from the newest to the oldest (0 = the newest). `l`: name, and when it was first seen
pub fn newest(l: &[(String, u64)]) -> Vec<usize> {
    let known: Vec<Option<u32>> = l.iter().map(|(id, seen)| dated(id).or((*seen > 0).then(|| day(*seen)))).collect();
    // (one without a date stands beside the newest one that is not of a later version)
    let at = |i: usize| known[i].unwrap_or_else(|| (0..l.len()).filter(|k| version(&l[*k].0) <= version(&l[i].0)).filter_map(|k| known[k]).max().unwrap_or(0));
    let mut order: Vec<usize> = (0..l.len()).collect();
    order.sort_by_key(|i| (std::cmp::Reverse((at(*i), version(&l[*i].0))), *i));
    let mut nth = vec![0; l.len()];
    order.into_iter().enumerate().for_each(|(n, i)| nth[i] = n);
    nth
}

// ------------------------------------------------------------------ what the programs say
fn fine(id: &str) -> bool {
    crate::updates::id_ok(id)
}
/// Claude's: each with the name it really has ("opus" stands for the newest one)
pub fn of_claude(v: &Value) -> Vec<Model> {
    let mut out: Vec<Model> = vec![];
    // (its "Default (recommended)" is one of the others, which has a better name)
    for m in v.as_array().into_iter().flatten().filter(|m| m["value"] != json!("default")) {
        let id = m["resolvedModel"].as_str().unwrap_or(str_of(m, "value"));
        let name = str_of(m, "displayName").trim();
        if !id.starts_with("claude-") || !fine(id) || name.is_empty() || name.len() > 60 || out.iter().any(|x| x.id == id) {
            continue;
        }
        let l = crate::claude::LEVELS.iter().filter(|l| m["supportedEffortLevels"].as_array().is_some_and(|a| a.contains(&json!(l)))).map(|l| l.to_string()).collect();
        out.push(Model { id: id.into(), label: if name.starts_with("Claude") { name.into() } else { format!("Claude {}", name) }, levels: l });
    }
    out
}
/// Codex': the ones it shows to everybody. What it hides stays hidden
pub fn of_codex(v: &Value) -> Vec<Model> {
    let mut out: Vec<Model> = vec![];
    for m in v.as_array().into_iter().flatten().filter(|m| m["hidden"] != json!(true)) {
        let id = m["model"].as_str().unwrap_or(str_of(m, "id"));
        if !fine(id) || out.iter().any(|x| x.id == id) {
            continue;
        }
        let have: Vec<&str> = m["supportedReasoningEfforts"].as_array().into_iter().flatten().map(|e| str_of(e, "reasoningEffort")).collect();
        out.push(Model { id: id.into(), label: gpt(id).unwrap_or_else(|| one_word(str_of(m, "displayName"), id)), levels: crate::codex::LEVELS.iter().filter(|l| have.contains(l)).map(|l| l.to_string()).collect() });
    }
    out
}
fn one_word(name: &str, id: &str) -> String {
    let n = name.trim();
    if n.is_empty() || n.len() > 60 || n.contains('\n') { id.into() } else { n.into() }
}
fn big(w: &str) -> String {
    w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect()
}
/// "gpt-6.3-astra": "GPT-6.3 Astra"
fn gpt(id: &str) -> Option<String> {
    let mut p = id.strip_prefix("gpt-")?.split('-');
    let v = p.next().filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))?;
    Some([format!("GPT-{}", v)].into_iter().chain(p.map(big)).collect::<Vec<_>>().join(" "))
}
/// Google's: a line for each model with each effort, "gemini-4-neon-high<TAB>Gemini Neon (High)". Here it is one model with its efforts.
/// Its "orchestrators" are left out: they start helpers of their own, and whether each of those stops at Vabrik's gate was not tried
pub fn of_gemini(text: &str) -> Vec<Model> {
    let mut out: Vec<Model> = vec![];
    for (id, name) in text.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.trim(), b.trim())) {
        if !fine(id) || id.contains("orchestrator") {
            continue;
        }
        let (base, level) = match id.rsplit_once('-') {
            Some((b, l)) if crate::gemini::LEVELS.contains(&l) => (b, Some(l)),
            _ => (id, None),
        };
        if !out.iter().any(|m| m.id == base) {
            let bare = name.split_once(" (").map(|x| x.0).unwrap_or(name);
            // (its own names leave the number out; and it also serves models of other makers)
            let label = match base.strip_prefix("gemini-") {
                Some(rest) => [String::from("Gemini")].into_iter().chain(rest.split('-').map(big)).collect::<Vec<_>>().join(" "),
                None => format!("{} through Google", one_word(bare, base)),
            };
            out.push(Model { id: base.into(), label, levels: vec![] });
        }
        if let (Some(l), Some(m)) = (level, out.iter_mut().find(|m| m.id == base)) {
            m.levels.push(l.into());
        }
    }
    for m in out.iter_mut() {
        m.levels.sort_by_key(|l| crate::gemini::LEVELS.iter().position(|x| x == l));
        m.levels.dedup();
    }
    out
}
/// its list, and the mark of the account it is for where only this way tells it (Codex)
fn ask(cfg: &Config, who: &str) -> Result<(Vec<Model>, String), String> {
    let home = cfg.state_dir.join("plans");
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let mut mark = String::new();
    let acc = crate::accounts::of_key(who);
    let l = match acc.map_or(who, |_| "claude") {
        "claude" => {
            let mut c = crate::claude::cli_command(cfg, acc.unwrap_or(""));
            c.env("DISABLE_TELEMETRY", "1").env("DISABLE_ERROR_REPORTING", "1").env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1");
            c.args(["-p", "--verbose", "--input-format", "stream-json", "--output-format", "stream-json", "--restricted", "--strict-mcp-config", "--setting-sources", "user"]).current_dir(&home);
            let hello = json!({"type": "control_request", "request_id": "start", "request": {"subtype": "initialize"}});
            of_claude(&crate::plans::talk(c, &[hello], 20_000, |v| {
                let r = &v["response"];
                (v["type"] == json!("control_response") && r["request_id"] == json!("start")).then(|| Ok(r["response"]["models"].clone()))
            })?)
        }
        "codex" => {
            let mut c = crate::codex::cli_command(cfg);
            c.args(crate::codex::codex_args()).arg("app-server").current_dir(&home);
            let hello = json!({"clientInfo": {"name": "vabrik", "title": "Vabrik", "version": "1.0.0"}, "capabilities": null});
            let l = [json!({"id": 1, "method": "initialize", "params": hello}), json!({"method": "initialized"}), json!({"id": 3, "method": "account/read", "params": {}}), json!({"id": 2, "method": "model/list", "params": {"limit": 100, "includeHidden": false}})];
            // (both answers, in whichever order they come)
            let had = Mutex::new((None::<String>, None::<Value>));
            let (m, data) = crate::plans::talk(c, &l, 20_000, move |v| {
                let mut h = had.lock().unwrap_or_else(|e| e.into_inner());
                if v["method"].is_null() && v["id"] == json!(3) {
                    let a = &v["result"]["account"];
                    // (one without an address could be anybody's)
                    h.0 = Some(if str_of(a, "email").is_empty() { String::new() } else { mark_of(&[str_of(a, "email"), str_of(a, "planType")]) });
                }
                if v["method"].is_null() && v["id"] == json!(2) {
                    h.1 = Some(v["result"]["data"].clone());
                }
                let (m, d) = (h.0.clone()?, h.1.clone()?);
                Some(if d.is_array() { Ok((m, d)) } else { Err("its program does not tell".into()) })
            })?;
            mark = m;
            of_codex(&data)
        }
        _ => {
            let mut c = crate::gemini::cli_command(cfg);
            c.arg("models").current_dir(&home);
            of_gemini(&crate::claude::run_with_timeout(c, 40_000).map_err(|_| "no answer")?.1)
        }
    };
    if l.is_empty() { Err("its program named no model".into()) } else { Ok((l, mark)) }
}

fn file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("models.json")
}
fn liked(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("favorites.json")
}
/// what was known the last time
pub fn load(cfg: &Config) {
    learn(&read_json(&file(cfg)).unwrap_or(Value::Null));
}
fn learn(v: &Value) {
    let mut out = vec![];
    let more = v.as_object().into_iter().flat_map(|o| o.keys()).filter(|k| k.contains(':')).filter_map(|k| maker(k));
    let all: Vec<&'static str> = crate::plans::MAKERS.into_iter().chain(more).collect();
    for who in all.iter().copied() {
        for m in v[who]["list"].as_array().into_iter().flatten() {
            let (id, label) = (str_of(m, "id"), str_of(m, "label"));
            if fine(id) && !label.is_empty() {
                let all: &[&'static str] = if who == "gemini" { &crate::gemini::LEVELS } else { &crate::claude::LEVELS };
                let l = all.iter().copied().filter(|l| m["levels"].as_array().is_some_and(|a| a.contains(&json!(l)))).collect();
                out.push(Known { maker: who, id: keep(id), label: keep(label), levels: l, seen: m["seen"].as_u64().unwrap_or(0), gone: m["gone"] == json!(true) });
            }
        }
    }
    *KNOWN.write().unwrap_or_else(|e| e.into_inner()) = out;
    *OTHER.write().unwrap_or_else(|e| e.into_inner()) = all.into_iter().filter(|w| v[*w]["other"] == json!(true)).collect();
}
/// the list of one maker as it is now, on top of what was known: what is new has its day, what is no longer there stays known by name
fn merged(old: &Value, l: &[Model], now: u64) -> Value {
    let had = old["list"].as_array().cloned().unwrap_or_default();
    // (what another account has more is not new, it is only this one's)
    let first = had.is_empty() || old["other"] == json!(true);
    let mut out: Vec<Value> = l
        .iter()
        .map(|m| {
            let was = had.iter().find(|h| str_of(h, "id") == m.id);
            json!({"id": m.id, "label": m.label, "levels": m.levels, "seen": was.map(|h| h["seen"].clone()).unwrap_or(json!(if first { 0 } else { now }))})
        })
        .collect();
    for h in had.iter().filter(|h| !l.iter().any(|m| m.id == str_of(h, "id"))) {
        let mut h = h.clone();
        h["gone"] = json!(true);
        out.push(h);
    }
    let mut v = json!({"asked": now, "list": out});
    if old["account"].is_string() {
        v["account"] = old["account"].clone();
    }
    v
}

impl Shared {
    /// the lists of the makers the person is signed in with, asked again when they are old. Nothing waits for it but its own thread
    pub fn models_look(self: &Arc<Self>, ms: u64) {
        for who in self.plan_keys() {
            let who = who.as_str();
            let due = || read_json(&file(&self.cfg)).and_then(|v| v[who]["asked"].as_u64()).is_none_or(|t| now_ms().saturating_sub(t) >= ms);
            if !due() || !self.plan_signed(who) {
                continue;
            }
            let _one = crate::accounts::turn(&format!("models of {}", who)).lock().unwrap_or_else(|e| e.into_inner());
            // (somebody else looked while this one waited)
            if !due() {
                continue;
            }
            match ask(&self.cfg, who) {
                Ok((l, mark)) => {
                    self.account_is(who, &mark);
                    self.models_put(who, &l);
                }
                // (not again at the next press; the last list stays)
                Err(_) => self.models_change(|v| v[who]["asked"] = json!(now_ms())),
            }
        }
    }
    /// the sign-in may be another account's now: its own list is asked for next, and what was found out about the other one's models counts no more
    fn account_new(&self, who: &str) {
        let Some(who) = maker(who) else { return };
        self.models_change(|v| {
            if !v[who].is_object() {
                v[who] = json!({});
            }
            (v[who]["asked"], v[who]["other"]) = (json!(0), json!(true));
        });
        crate::barred::forget(&self.cfg, who, None);
    }
    /// the mark of the account out of what a sign-in check found: nobody else gets to see it
    pub(crate) fn account_out(&self, who: &str, v: &mut Value) {
        if let Some(m) = v.as_object_mut().and_then(|o| o.remove("account")) {
            self.account_is(who, m.as_str().unwrap_or(""));
        }
    }
    /// which account it is now (mark_of)
    pub(crate) fn account_is(&self, who: &str, mark: &str) {
        if mark.is_empty() || read_json(&file(&self.cfg)).is_some_and(|v| str_of(&v[who], "account") == mark) {
            return;
        }
        self.account_new(who);
        self.models_change(|v| v[who]["account"] = json!(mark));
    }
    /// the person comes back from a maker's sign-in: is it signed in, and with its own list of models and its own plan
    pub(crate) fn maker_signed(self: &Arc<Self>, who: &str) -> Value {
        let st = match who {
            "claude" => self.claude_check(),
            w if crate::accounts::of_key(w).is_some() => self.account_again(crate::accounts::of_key(w).unwrap_or("")),
            "codex" => self.codex_check(),
            "devin" => return self.devin_check(),
            _ => self.gemini_check(),
        };
        if st["state"] == json!("signed-in") {
            self.account_new(who);
            self.plans_new(who);
            // (a test looks by itself, when it wants to)
            if !self.cfg.test_mode {
                let me = self.clone();
                std::thread::spawn(move || {
                    me.models_look(OLD_MS);
                    me.plans_look(OLD_MS);
                });
            }
        }
        st
    }
    /// asks a maker's program again whether it is there and signed in
    pub(crate) fn maker_check(&self, who: &str) {
        let _ = match who {
            "claude" => self.claude_check(),
            "codex" => self.codex_check(),
            "gemini" => self.gemini_check(),
            "devin" => self.devin_check(),
            _ => return,
        };
    }
    pub(crate) fn models_due(self: &Arc<Self>) {
        // (a test looks by itself, when it wants to)
        if !self.cfg.test_mode {
            let me = self.clone();
            std::thread::spawn(move || me.models_look(OLD_MS));
        }
    }
    pub(crate) fn models_drop(&self, who: &str) {
        self.models_change(|v| {
            v.as_object_mut().map(|o| o.remove(who));
        });
    }
    fn models_change(&self, f: impl FnOnce(&mut Value)) {
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let mut v = read_json(&file(&self.cfg)).filter(Value::is_object).unwrap_or(json!({}));
        f(&mut v);
        let _ = write_json(&file(&self.cfg), &v);
        learn(&v);
    }
    pub(crate) fn models_put(self: &Arc<Self>, who: &str, l: &[Model]) {
        let Some(who) = maker(who) else { return };
        let (mut other, mut come) = (false, vec![]);
        self.models_change(|v| {
            let new = merged(&v[who], l, now_ms());
            // (on the list now and not before: the plan may have got it)
            let had = |id: &str| v[who]["list"].as_array().into_iter().flatten().any(|h| str_of(h, "id") == id && h["gone"] != json!(true));
            come = l.iter().map(|m| m.id.clone()).filter(|id| !had(id)).collect();
            other = new["list"] != v[who]["list"];
            v[who] = new;
        });
        crate::barred::forget(&self.cfg, who, Some(&come));
        if other {
            self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        }
    }
    /// what stands in the menus' first list, and the place of each from new to old (projects.rs, catalogue)
    pub(crate) fn models_mark(&self, rows: &mut [Value]) {
        let v = read_json(&liked(&self.cfg)).unwrap_or(Value::Null);
        let on = |k: &str, l: &str| v[l].as_array().is_some_and(|a| a.contains(&json!(k)));
        let mut makers: Vec<String> = vec![];
        for r in rows.iter().filter(|r| crate::projects::is_cloud_provider(str_of(r, "provider"))) {
            let g = group(r);
            if !makers.contains(&g) {
                makers.push(g);
            }
        }
        let now = now_ms();
        for g in makers {
            let at: Vec<usize> = (0..rows.len()).filter(|i| crate::projects::is_cloud_provider(str_of(&rows[*i], "provider")) && group(&rows[*i]) == g).collect();
            let names: Vec<(String, u64)> = at.iter().map(|i| (str_of(&rows[*i], "id").to_string(), seen(str_of(&rows[*i], "provider"), str_of(&rows[*i], "id")))).collect();
            let nth = newest(&names);
            // (Devin's and a service's stand in the order they came in: their names tell no age)
            let own = maker(str_of(&rows[at[0]], "provider")).is_some();
            for (n, i) in at.iter().enumerate() {
                let r = &mut rows[*i];
                let k = crate::notes::mkey(r);
                let p = str_of(r, "provider").to_string();
                // (one that Vabrik came with and that this account's own list does not name stands behind the arrow only)
                let mine = if own { listed_any(&p, &names[n].0) } else { None };
                let first = if own { mine != Some(false) && crate::updates::chosen(&p).iter().any(|c| c.0 == names[n].0) } else { p == "devin" || at.len() <= MANY };
                if mine == Some(false) && !on(&k, "add") {
                    r["listed"] = json!(false);
                }
                r["nth"] = json!(if own { nth[n] } else { n });
                r["fav"] = json!(if first { !on(&k, "drop") } else { on(&k, "add") });
                if names[n].1 > 0 && now.saturating_sub(names[n].1) < NEW_MS {
                    r["new"] = json!(true);
                }
            }
        }
    }
    /// the star beside a model: among the favorites, or not
    pub fn favorite(self: &Arc<Self>, provider: &str, id: &str, on: bool) -> Result<Value, String> {
        let key = format!("{}/{}", provider, id);
        if !crate::projects::is_cloud_provider(provider) || !self.catalogue().iter().any(|m| crate::notes::mkey(m) == key) {
            return Err("There is no such model in the list.".into());
        }
        {
            let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
            let p = liked(&self.cfg);
            let mut v = read_json(&p).filter(Value::is_object).unwrap_or(json!({}));
            for (l, put) in [("add", on), ("drop", !on)] {
                let mut a = v[l].as_array().cloned().unwrap_or_default();
                a.retain(|x| *x != json!(key));
                if put {
                    a.push(json!(key));
                }
                v[l] = json!(a);
            }
            write_json(&p, &v).map_err(|e| e.to_string())?;
        }
        self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        Ok(json!({"key": key, "fav": on}))
    }
}
/// whose list a row of the catalogue stands in: the maker's, or the paid service's
pub fn group(r: &Value) -> String {
    format!("{}:{}", str_of(r, "provider"), str_of(r, "providerName"))
}
/// the favorites first, in the order they always had, then the others from new to old: for a menu that shows all of them in one list
pub fn in_order(mut l: Vec<Value>) -> Vec<Value> {
    l.sort_by_key(|m| if m["fav"] == json!(false) { 1 + m["nth"].as_u64().unwrap_or(0) } else { 0 });
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claudes_list_has_each_model_once_by_its_real_name() {
        let five = json!(["low", "medium", "high", "xhigh", "max"]);
        let l = of_claude(&json!([
            {"value": "default", "resolvedModel": "claude-opus-5-6", "displayName": "Default (recommended)", "supportedEffortLevels": five},
            {"value": "opus", "resolvedModel": "claude-opus-5-6", "displayName": "Opus 5.6", "supportedEffortLevels": five},
            {"value": "claude-haiku-4-5-20251001", "resolvedModel": "claude-haiku-4-5-20251001", "displayName": "Haiku 4.5"},
            {"value": "claude-opus-4-6", "displayName": "Opus 4.6", "supportedEffortLevels": ["low", "medium", "high", "max", "ultra"]},
            {"value": "--help", "resolvedModel": "--help", "displayName": "No"},
        ]));
        assert_eq!(l.iter().map(|m| (m.id.as_str(), m.label.as_str(), m.levels.len())).collect::<Vec<_>>(), [
            ("claude-opus-5-6", "Claude Opus 5.6", 5),
            ("claude-haiku-4-5-20251001", "Claude Haiku 4.5", 0),
            ("claude-opus-4-6", "Claude Opus 4.6", 4),
        ]);
    }
    #[test]
    fn what_codex_hides_is_not_shown() {
        let e = |l: &[&str]| json!(l.iter().map(|x| json!({"reasoningEffort": x, "description": ""})).collect::<Vec<_>>());
        let l = of_codex(&json!([
            {"id": "gpt-6.3-astra", "model": "gpt-6.3-astra", "displayName": "gpt-6.3-astra", "hidden": false, "supportedReasoningEfforts": e(&["low", "medium", "high", "xhigh", "max", "ultra"])},
            {"id": "gpt-6.3-secret", "model": "gpt-6.3-secret", "displayName": "x", "hidden": true, "supportedReasoningEfforts": []},
            {"id": "o9", "model": "o9", "displayName": "o9 mini", "hidden": false, "supportedReasoningEfforts": e(&["medium"])},
        ]));
        assert_eq!(l, [
            Model { id: "gpt-6.3-astra".into(), label: "GPT-6.3 Astra".into(), levels: crate::codex::LEVELS.map(String::from).to_vec() },
            Model { id: "o9".into(), label: "o9 mini".into(), levels: vec!["medium".into()] },
        ]);
    }
    #[test]
    fn googles_lines_become_one_model_with_its_efforts() {
        let l = of_gemini("Fetching available models...\ngemini-4-neon-high\tGemini Neon (High)\ngemini-4-neon-xhigh\tGemini Neon (XHigh)\ngemini-4-neon-low\tGemini Neon (Low)\ngemini-helium-low\tGemini Helium (Low)\n\
            gemini-pro-orchestrator\tOrchestrator (Carbon)\nclaude-opus-5-5-low\tClaude Opus 5.5 (Low)\nclaude-opus-5-5-high\tClaude Opus 5.5 (High)\n");
        assert_eq!(l.iter().map(|m| (m.id.as_str(), m.label.as_str(), m.levels.join(" "))).collect::<Vec<_>>(), [
            ("gemini-4-neon", "Gemini 4 Neon", "low high xhigh".to_string()),
            ("gemini-helium", "Gemini Helium", "low".into()),
            ("claude-opus-5-5", "Claude Opus 5.5 through Google", "low high".into()),
        ]);
    }
    #[test]
    fn the_newest_stands_first() {
        let order = |l: &[(&str, u64)]| {
            let l: Vec<(String, u64)> = l.iter().map(|x| (x.0.to_string(), x.1)).collect();
            let nth = newest(&l);
            let mut o: Vec<(usize, String)> = nth.into_iter().zip(l.into_iter().map(|x| x.0)).collect();
            o.sort();
            o.into_iter().map(|x| x.1).collect::<Vec<_>>()
        };
        // by the day it came out, not by its number: Mythos 5.2 is younger than Opus 5.5
        assert_eq!(order(&[("claude-opus-5-5", 0), ("claude-haiku-4-5-20251001", 0), ("claude-mythos-5-2", 0), ("claude-opus-5-6", 0)]), ["claude-opus-5-6", "claude-mythos-5-2", "claude-opus-5-5", "claude-haiku-4-5-20251001"]);
        // one that came since the first look is the newest; one without a day stands with those of its version
        let now = 1_830_000_000_000;
        assert_eq!(order(&[("gpt-6.3-astra", 0), ("gpt-6-old", 0), ("gpt-5.6-luna", 0), ("gpt-7-nova", now), ("gpt-6-astra", 0)]), ["gpt-7-nova", "gpt-6.3-astra", "gpt-6-old", "gpt-6-astra", "gpt-5.6-luna"]);
        assert_eq!((version("claude-haiku-4-5-20251001"), version("gpt-6.3-astra"), version("gemini-helium")), ((4, 5), (6, 3), (0, 0)));
    }
    #[test]
    fn what_a_maker_takes_off_its_list_is_still_known_and_what_comes_has_its_day() {
        let m = |id: &str| Model { id: id.into(), label: id.to_uppercase(), levels: vec![] };
        let a = merged(&Value::Null, &[m("a"), m("b")], 100);
        assert!(a["list"].as_array().unwrap().iter().all(|x| x["seen"] == json!(0)), "nothing is new on the first list: {}", a);
        let b = merged(&a, &[m("c"), m("a")], 200);
        let at = |v: &Value, id: &str| v["list"].as_array().unwrap().iter().find(|x| x["id"] == json!(id)).cloned().unwrap_or_default();
        assert_eq!((at(&b, "c")["seen"].clone(), at(&b, "a")["seen"].clone(), at(&b, "b")["gone"].clone(), at(&b, "a")["gone"].is_null()), (json!(200), json!(0), json!(true), true));
        // and when it comes back it is there again, with the day it had
        let c = merged(&b, &[m("a"), m("b")], 300);
        assert!(at(&c, "b")["gone"].is_null() && at(&c, "c")["gone"] == json!(true));
    }
}
