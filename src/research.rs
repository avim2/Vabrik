// Research. A question on the
// Research page starts a research chat: a chat like any other for the session list, the stop button, follow-up questions and
// the phone, whose child is extensions\research-rpc.mjs instead of Pi. That child gives the model two tools and no more,
// `search` and `visit`; what these may do is fixed in extensions\webread.mjs (public web pages only, read only).
//
// This file keeps the owner's choices (which model answers, which sources are asked, how long it may look), the key of a
// search service if there is one, and the offline library: files from Kiwix in <root>\library, served on this PC only by
// kiwix-serve, which is started when a question needs it. What the child gets of all this goes along with each question
// through its stdin (never on a command line or in an environment), so a change counts from the next question on.
//
// A research chat belongs to no project: nothing of a project, its files or its chats is ever part of it.
use crate::core::{LiveKind, Shared, SpawnOpts};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// the subscriptions that can search the web for the Research page (extensions\web-find.mjs), in the order they are offered
pub const PLANS: [&str; 3] = ["claude", "gemini", "codex"];
/// (id, name, what it is, does it need a key)
pub const SOURCES: [(&str, &str, &str, bool); 7] = [
    ("library", "Offline library", "The files you downloaded. Nothing leaves this PC.", false),
    ("wikipedia", "Wikipedia", "Articles in English, always current.", false),
    ("papers", "Research papers", "Summaries of papers: Europe PMC for health and biology, OpenAlex for the rest (about a hundred searches a day).", false),
    ("answers", "Questions and answers", "Stack Overflow and its sister sites: programming, computers, cooking, home, cars, travel and more.", false),
    ("hackernews", "Hacker News", "Links people shared and discussed there: technology, science, news.", false),
    ("brave", "Brave Search", "The whole web. Needs a key from Brave.", true),
    ("plan", "Your AI subscription", "The whole web: Claude, Gemini or Codex searches and names the pages, on your own sign-in. The question goes to that company and counts towards your plan. Vabrik still opens the pages itself and looks up every quote. The other sources step in when it finds nothing.", false),
];
/// how long it may look: (id, name, rounds of searching and reading)
pub const DEPTHS: [(&str, &str, u64); 3] = [("quick", "Quick", 4), ("normal", "Normal", 10), ("deep", "Thorough", 24)];

#[derive(Default)]
pub struct ResearchBox {
    reader: Mutex<Option<Reader>>,
}
struct Reader {
    pid: u32,
    port: u16,
    files: Vec<String>,
}

fn settings_file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("research.json")
}
fn keys_file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("research-keys.json")
}
/// a second copy of that file (a Vabrik of before made one) would still hold a key that was taken away
pub(crate) fn forget_old_keys(cfg: &Config) {
    let _ = std::fs::remove_file(crate::store::backup_of(&keys_file(cfg)));
}
pub fn library_dir(cfg: &Config) -> PathBuf {
    if cfg.test_mode {
        return cfg.state_dir.join("library");
    }
    cfg.llm_root.join("library")
}
/// the offline files there are: (file name, bytes). A download that is not finished ends in .part and is not one
pub fn library_files(cfg: &Config) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = std::fs::read_dir(library_dir(cfg))
        .map(|d| d.flatten().filter_map(|e| Some((e.file_name().into_string().ok().filter(|n| n.to_lowercase().ends_with(".zim"))?, e.metadata().ok()?.len()))).collect())
        .unwrap_or_default();
    v.sort();
    v
}
/// the newest kiwix-serve beside the engines
pub(crate) fn reader_exe(cfg: &Config) -> Option<PathBuf> {
    let num = |n: &str| n.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    let mut v: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(&cfg.llm_root)
        .ok()?
        .flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_prefix("kiwix-tools-")).map(|n| (num(n), e.path().join(format!("kiwix-serve{}", crate::os::EXE)))))
        .filter(|(_, p)| p.is_file())
        .collect();
    v.sort();
    v.pop().map(|x| x.1)
}
fn free_port() -> Option<u16> {
    std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?.local_addr().ok().map(|a| a.port())
}
fn known(id: &str) -> bool {
    SOURCES.iter().any(|s| s.0 == id)
}
/// a key as it can be sent: one line of plain characters
fn key_ok(k: &str) -> bool {
    (8..=300).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_graphic())
}

impl Shared {
    pub fn research_settings(&self) -> Value {
        let mut d = json!({"model": "auto", "depth": "normal", "via": "", "sources": {}});
        for s in SOURCES {
            // (a subscription gets the whole question, not search words: only when the owner says so)
            d["sources"][s.0] = json!(s.0 != "plan");
        }
        if let Some(f) = crate::store::read_state(&settings_file(&self.cfg), Value::is_object) {
            for k in ["model", "depth", "via"] {
                if f[k].is_string() {
                    d[k] = f[k].clone();
                }
            }
            for s in SOURCES {
                if let Some(b) = f["sources"][s.0].as_bool() {
                    d["sources"][s.0] = json!(b);
                }
            }
        }
        // (nothing picked yet: the first one that is signed in)
        if !PLANS.iter().any(|p| d["via"] == json!(p)) {
            d["via"] = json!(PLANS.into_iter().find(|p| self.plan_ready(p)).unwrap_or(PLANS[0]));
        }
        d
    }
    fn plan_status(&self, via: &str) -> Value {
        match via {
            "claude" => self.claude_status(),
            "gemini" => self.gemini_status(),
            _ => self.codex_status(),
        }
    }
    fn plan_ready(&self, via: &str) -> bool {
        self.plan_status(via)["state"] == json!("signed-in")
    }
    /// the owner's subscription as a source: what extensions\web-find.mjs starts; Err says why it cannot search now
    fn plan_finder(&self, via: &str) -> Result<Value, String> {
        let mut c = match via {
            "claude" => self.claude_finder(),
            "gemini" => self.gemini_finder(),
            _ => self.codex_finder(),
        }?;
        c["via"] = json!(via);
        c["name"] = json!(crate::projects::provider_name(via));
        Ok(c)
    }
    /// one choice: "model" (auto, loaded, or a card's id), "depth", "via" (which subscription), or "source:<id>" on or off
    pub fn research_set(self: &Arc<Self>, key: &str, v: &Value) -> Result<Value, String> {
        let mut s = self.research_settings();
        match (key, key.strip_prefix("source:")) {
            (_, Some(id)) if known(id) && v.is_boolean() => s["sources"][id] = v.clone(),
            ("depth", _) if DEPTHS.iter().any(|d| v == &json!(d.0)) => s["depth"] = v.clone(),
            ("via", _) if PLANS.iter().any(|p| v == &json!(p)) => s["via"] = v.clone(),
            ("model", _) if v.as_str().is_some_and(|m| m == "auto" || m == "loaded" || crate::cards::name_ok(m)) => s["model"] = v.clone(),
            _ => return Err("That is not a choice of the Research page.".into()),
        }
        crate::store::save_state(&settings_file(&self.cfg), &s).map_err(|e| e.to_string())?;
        Ok(self.research_view())
    }
    /// the key of a search service; an empty one takes it away. It is written to its own file and never shown again
    pub fn research_key(self: &Arc<Self>, id: &str, key: &str) -> Result<Value, String> {
        if !SOURCES.iter().any(|s| s.0 == id && s.3) {
            return Err("That source needs no key.".into());
        }
        let key = key.trim();
        if !key.is_empty() && !key_ok(key) {
            return Err("That does not look like a key. Copy it again, without spaces.".into());
        }
        let mut k = self.research_keys();
        if key.is_empty() {
            k.as_object_mut().map(|m| m.remove(id));
        } else {
            k[id] = json!(key);
        }
        // (a file that is there and cannot be read holds the other keys: it is not written over)
        let f = keys_file(&self.cfg);
        if f.exists() && !read_json(&f).is_some_and(|v| v.is_object()) {
            return Err(format!("The file with the keys cannot be read, so nothing was changed. Put it right or delete it: {}", f.display()));
        }
        write_json(&f, &k).map_err(|e| e.to_string())?;
        forget_old_keys(&self.cfg);
        Ok(self.research_view())
    }
    fn research_keys(&self) -> Value {
        read_json(&keys_file(&self.cfg)).filter(Value::is_object).unwrap_or(json!({}))
    }

    /// the model that answers: the owner's choice, else a small one made for this, else what is loaded, else the first there is
    fn research_card(&self) -> Result<Value, String> {
        let cards: Vec<Value> = crate::cards::talking_cards(&self.cfg.cards, self.cfg.test_mode).into_iter().filter(|c| c["valid"] == json!(true)).collect();
        let by = |id: &str| cards.iter().find(|c| c["id"] == json!(id)).cloned();
        let loaded = || {
            let c = self.lock();
            if c.running() { c.model.card_id.clone() } else { None }
        };
        let set = self.research_settings();
        let own = |c: &&Value| c["roles"].as_array().is_some_and(|r| r.contains(&json!("research")));
        match str_of(&set, "model") {
            "loaded" => loaded().and_then(|id| by(&id)).ok_or_else(|| "No model is running. Start one, or choose another model on the Research page.".to_string()),
            "auto" => cards.iter().find(own).cloned().or_else(|| loaded().and_then(|id| by(&id))).or_else(|| cards.first().cloned()).ok_or_else(|| "There is no local model yet. The Research page can download a small one.".to_string()),
            id => by(id).ok_or_else(|| format!("The model \"{}\" is not on this PC any more. Choose another one on the Research page.", id)),
        }
    }

    /// everything the Research page shows (a key itself is not part of it)
    pub fn research_view(self: &Arc<Self>) -> Value {
        let (set, keys) = (self.research_settings(), self.research_keys());
        let has = |id: &str| keys[id].as_str().is_some_and(|k| !k.is_empty());
        let files = library_files(&self.cfg);
        let src: Vec<Value> = SOURCES.iter().map(|s| json!({"id": s.0, "name": s.1, "what": s.2, "on": set["sources"][s.0], "needsKey": s.3, "key": has(s.0),
            "ready": match s.0 { "library" => !files.is_empty() && reader_exe(&self.cfg).is_some(), "plan" => self.plan_ready(str_of(&set, "via")), _ => !s.3 || has(s.0) }})).collect();
        let plans: Vec<Value> = PLANS.iter().map(|p| json!({"id": p, "name": crate::projects::provider_name(p), "ready": self.plan_ready(p), "missing": self.plan_status(p)["state"] == json!("missing")})).collect();
        let cards: Vec<Value> = crate::cards::talking_cards(&self.cfg.cards, self.cfg.test_mode).iter().filter(|c| c["valid"] == json!(true)).map(|c| json!({"id": c["id"], "label": c["label"],
            "own": c["roles"].as_array().is_some_and(|r| r.contains(&json!("research")))})).collect();
        let card = self.research_card();
        json!({"settings": set, "sources": src, "plans": plans, "cards": cards, "answers": card.as_ref().ok().map(|c| c["label"].clone()), "noModel": card.err(),
            "files": files.iter().map(|(n, b)| json!({"file": n, "size": b})).collect::<Vec<_>>(), "reader": reader_exe(&self.cfg).is_some(),
            "free": crate::install::free(&self.cfg.llm_root), "library": self.updates_library()})
    }

    // ---------------------------------------------------------------- the chat
    /// how the child of a research chat starts
    pub(crate) fn research_opts(&self) -> SpawnOpts {
        let mut card = json!({"id": "research", "provider": "research", "label": "Research", "api": {"modelId": "research", "contextWindow": 32768}});
        if let Ok(c) = self.research_card() {
            card["label"] = c["label"].clone();
            card["api"]["contextWindow"] = c["api"]["contextWindow"].clone();
        }
        SpawnOpts { card: Some(card), kind: LiveKind::Research, ..Default::default() }
    }
    /// (by: the chat and the model that asked, when it was not the owner: lookup.rs)
    pub(crate) fn research_command(&self, file: Option<&str>, by: &Value) -> Result<Command, String> {
        let cfg = &self.cfg;
        let shim = crate::projects::ext_dir(cfg).join("research-rpc.mjs");
        if !shim.is_file() {
            return Err(format!("missing {}", shim.display()));
        }
        let conf = json!({"cwd": cfg.sessions_dir, "sessionDir": cfg.sessions_dir, "sessionFile": file, "askedBy": by,
            "test": if cfg.test_mode { std::env::var("QD_RESEARCH_TEST").ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) } else { None }});
        let mut cmd = Command::new(&cfg.node);
        cmd.arg(&shim).current_dir(&cfg.sessions_dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        apply_clean_env(&mut cmd, cfg);
        cmd.env("OD_RESEARCH_CONF", conf.to_string());
        hidden(&mut cmd);
        Ok(cmd)
    }
    /// a new research chat; the question follows as its first prompt
    pub fn research_new(self: &Arc<Self>) -> Result<Value, String> {
        self.research_card()?;
        if !self.research_settings()["sources"].as_object().is_some_and(|m| m.values().any(|v| v == &json!(true))) {
            return Err("Every source is switched off on the Research page. Switch at least one on.".into());
        }
        let dir = self.cfg.sessions_dir.to_string_lossy().into_owned();
        let lid = self.open_live_opts(None, &dir, None, None, &self.research_opts())?;
        let c = self.lock();
        let l = c.lives.get(&lid).ok_or("the research program ended")?;
        Ok(json!({"id": l.id, "cwd": dir, "history": [], "thinking": l.thinking_level}))
    }
    /// before a question: the model is loaded and held for this turn (sched.rs), the offline reader runs. Returns what the
    /// child gets with the question
    pub(crate) fn research_turn(self: &Arc<Self>, lid: u64) -> Result<Value, String> {
        let card = self.research_card()?;
        let id = str_of(&card, "id").to_string();
        let sid = {
            let mut c = self.lock();
            let l = c.lives.get_mut(&lid).ok_or("the research program ended")?;
            l.card_id = Some(id.clone());
            l.label = str_of(&card, "label").to_string();
            l.ctx_window = card["api"]["contextWindow"].as_u64().unwrap_or(l.ctx_window);
            l.id.clone().unwrap_or_default()
        };
        let conf = self.research_conf(&card, |_| true);
        if conf["sources"].as_array().is_none_or(|a| a.is_empty()) {
            if str_of(&conf, "planOff").is_empty() {
                return Err("All sources are switched off, so there is nothing to search. Switch one on, on the Research page.".into());
            }
            return Err(format!("Your AI subscription is the only source that is switched on, and it cannot search now: {}. Switch another source on, or pick another subscription.", str_of(&conf, "planOff").trim_end_matches('.')));
        }
        let lease = self.sched_acquire(&id, &format!("research {}", sid.chars().take(8).collect::<String>()))?;
        self.lock().lives.get_mut(&lid).ok_or("the research program ended")?.lease = Some(lease);
        Ok(conf)
    }
    /// what the child needs to know for a question: the model's address, and the owner's sources and depth (may: may this
    /// question go to that company? A project's role asks its project first, lookup.rs)
    pub(crate) fn research_conf(self: &Arc<Self>, card: &Value, may: impl Fn(&str) -> bool) -> Value {
        let set = self.research_settings();
        let via = str_of(&set, "via");
        let plan = if set["sources"]["plan"] == json!(true) && may(via) { Some(self.plan_finder(via)) } else { None };
        let off = plan.as_ref().and_then(|p| p.as_ref().err().cloned());
        let plan = plan.and_then(Result::ok);
        let on: Vec<&str> = SOURCES.iter().filter(|s| set["sources"][s.0] == json!(true) && (s.0 != "plan" || plan.is_some())).map(|s| s.0).collect();
        let library = if on.contains(&"library") { self.research_reader() } else { None };
        let base = if card["kind"] == json!("endpoint") { str_of(&card["endpoint"], "baseUrl").trim_end_matches('/').to_string() } else { format!("http://127.0.0.1:{}/v1", js_string(&card["server"]["port"])) };
        let keys = self.research_keys();
        let keys: serde_json::Map<String, Value> = on.iter().filter(|s| keys[**s].is_string()).map(|s| (s.to_string(), keys[*s].clone())).collect();
        let sampling = [&card["research"]["sampling"], &card["api"]["samplingParams"]].into_iter().find(|s| s.is_object()).cloned().unwrap_or(json!({}));
        let steps = DEPTHS.iter().find(|d| set["depth"] == json!(d.0)).map(|d| d.2).unwrap_or(10);
        json!({"base": base, "model": card["api"]["modelId"], "contextWindow": card["api"]["contextWindow"], "sampling": sampling, "quiet": crate::cards::without_thinking(card), "sources": on, "keys": keys, "library": library, "maxSteps": steps, "plan": plan, "planOff": off})
    }

    // ---------------------------------------------------------------- the offline library's reader
    /// the address of kiwix-serve on this PC, started if need be; None without files or without the program
    pub(crate) fn research_reader(self: &Arc<Self>) -> Option<String> {
        let files: Vec<String> = library_files(&self.cfg).into_iter().map(|f| f.0).collect();
        let exe = reader_exe(&self.cfg)?;
        if files.is_empty() {
            return None;
        }
        let mut r = self.research.reader.lock().unwrap_or_else(|e| e.into_inner());
        let up = |port: u16| crate::core::http_status(&format!("http://127.0.0.1:{}/catalog/v2/root.xml", port), 3000) == Some(200);
        if let Some(x) = r.as_ref() {
            if x.files == files && up(x.port) {
                return Some(format!("http://127.0.0.1:{}", x.port));
            }
            kill_tree(x.pid);
        }
        *r = None;
        let port = crate::web::ours(free_port()?);
        let mut cmd = Command::new(&exe);
        cmd.args(reader_args(port, std::process::id())).arg(library_dir(&self.cfg)).current_dir(exe.parent()?).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        apply_clean_env(&mut cmd, &self.cfg);
        hidden(&mut cmd);
        let mut ch = cmd.spawn().ok()?;
        self.note_spawned(ch.id());
        let end = now_ms() + 30_000;
        while !up(port) {
            if now_ms() > end || !matches!(ch.try_wait(), Ok(None)) {
                kill_tree(ch.id());
                return None;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        *r = Some(Reader { pid: ch.id(), port, files });
        Some(format!("http://127.0.0.1:{}", port))
    }
    /// a file of the library is about to go or be replaced: the reader lets go of it (it starts again with the next question)
    pub(crate) fn research_reader_stop(&self) {
        if let Some(x) = self.research.reader.lock().unwrap_or_else(|e| e.into_inner()).take() {
            kill_tree(x.pid);
        }
    }
    /// delete one file of the library (the owner asked for it on the page, and said yes)
    pub fn research_drop(self: &Arc<Self>, file: &str) -> Result<Value, String> {
        if !library_files(&self.cfg).iter().any(|f| f.0 == file) {
            return Err("That file is not in the library any more.".into());
        }
        self.research_reader_stop();
        let p = library_dir(&self.cfg).join(file);
        let end = now_ms() + 5000;
        while let Err(e) = std::fs::remove_file(&p) {
            if now_ms() > end {
                return Err(format!("{} could not be deleted: {}", file, e));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Ok(self.research_view())
    }
}

/// this PC only, gone when Vabrik is gone, and no way out of a page to the web
fn reader_args(port: u16, parent: u32) -> Vec<String> {
    ["--address=127.0.0.1".to_string(), format!("--port={}", port), format!("--attachToProcess={}", parent), "--skipInvalid".into(), "--blockexternal".into(), "--searchLimit=0".into(), "--threads=6".into()].into()
}

/// is this chat file a research chat? (its first line says so)
pub fn is_research(file: &Path) -> bool {
    use std::io::{BufRead, BufReader};
    let mut l = String::new();
    std::fs::File::open(file).ok().and_then(|f| BufReader::new(f).read_line(&mut l).ok()).is_some() && serde_json::from_str::<Value>(&l).is_ok_and(|v| v["type"] == json!("session") && v["provider"] == json!("research"))
}

/// the sites the last answer of a research chat came from, for its line in the list (from the end of its file)
pub fn sites(file: &Path, size: u64) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let mut b = vec![];
    let ok = std::fs::File::open(file).and_then(|mut f| {
        f.seek(SeekFrom::Start(size.saturating_sub(96 * 1024)))?;
        f.read_to_end(&mut b)
    });
    if ok.is_err() {
        return String::new();
    }
    let t = String::from_utf8_lossy(&b);
    let last = t.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(|v| v["message"]["research"].is_object());
    let mut v: Vec<&str> = vec![];
    let src = last.as_ref().and_then(|l| l["message"]["research"]["sources"].as_array());
    for s in src.into_iter().flatten().filter_map(|s| s["site"].as_str()) {
        if !v.contains(&s) {
            v.push(s);
        }
    }
    match (src, v.len()) {
        (None, _) => String::new(),
        (_, 0) => "No answer found".into(),
        _ => v.join(", "),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_reader_listens_on_this_pc_only_and_ends_with_the_app() {
        let a = reader_args(4711, 99);
        assert!(a.contains(&"--address=127.0.0.1".to_string()) && a.contains(&"--port=4711".to_string()) && a.contains(&"--attachToProcess=99".to_string()) && a.contains(&"--blockexternal".to_string()));
    }
    /// a key that was taken away is nowhere any more, not in a second copy of the file either
    #[test]
    fn a_key_taken_away_leaves_no_copy() {
        let (base, be) = crate::core::of_test(&[]);
        let id = SOURCES.iter().find(|s| s.3).unwrap().0;
        let old = crate::store::backup_of(&keys_file(&be.cfg));
        std::fs::write(&old, "{}").unwrap();
        be.research_key(id, "BSAabcdefgh123456").unwrap();
        be.research_key(id, "BSAzyxwvuts654321").unwrap();
        be.research_key(id, "").unwrap();
        let left: Vec<String> = std::fs::read_dir(&be.cfg.state_dir).unwrap().flatten().filter(|e| std::fs::read_to_string(e.path()).is_ok_and(|t| t.contains("BSA"))).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert!(left.is_empty() && !old.exists(), "{:?}", left);
        let _ = std::fs::remove_dir_all(base);
    }
    #[test]
    fn a_key_is_one_plain_word() {
        assert!(key_ok("BSAabcdefgh123456"));
        for k in ["", "short", "two words here", "line\nbreak-in-it", "käsekuchen-schlüssel"] {
            assert!(!key_ok(k), "{}", k);
        }
    }
}
