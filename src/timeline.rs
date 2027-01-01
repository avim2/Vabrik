// The run timeline. Every project keeps an append-only event
// log, `state\projects\<pid>.timeline.jsonl`, one JSON object per line, of what its agents did: tool calls, approvals
// (answered by the owner, by a rule, denied), sends to a cloud model, test runs, review verdicts, merges and applies,
// sign-offs, model swaps, and the bars (working, queued for a model, waiting for the owner). Each line names the agent
// (`a`: session or sub-agent id, "model", "mq:<item>"), its role (`r`), model (`m` = provider/id), provider (`p`), the
// run (`run` = the architect session), a short label (`x`), details (`d`) and pointers (sub, task, toolId, req, egress n).
// The file outlives the app: an app run that finds an older log first writes a "boot" line, and bars left open by a
// crash end there. The window (ui/tlview.rs) reads the file once and then follows the "tl" events live.
// `build` turns a log into lanes, bars and marks; it is pure so the selftest and `cargo test` use it too.
use crate::core::{Core, LiveKind, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub fn tl_file(cfg: &Config, pid: &str) -> PathBuf {
    cfg.state_dir.join("projects").join(format!("{}.timeline.jsonl", pid))
}

pub struct TlBox {
    m: Mutex<TlInner>,
    /// when this backend started: the "boot" line of an older log, and where bars a crash left open end
    pub born: u64,
}
impl Default for TlBox {
    fn default() -> Self {
        TlBox { m: Mutex::new(TlInner::default()), born: now_ms() }
    }
}
#[derive(Default)]
struct TlInner {
    /// last line number per project (read from the file the first time this run writes to it)
    seq: HashMap<String, u64>,
    /// open approval cards: request id -> (project, the card's event: agent, tool, what, when it opened)
    pending: HashMap<String, (String, Value)>,
    /// how the next answer to a card came about: "always" (the owner's Always) or "rule" (a rule added later covers it)
    hint: HashMap<String, Value>,
    /// scheduler waiters -> (project, run): a model swap is shown on the projects that wait for it
    who: HashMap<String, (String, String)>,
}

/// the number on the last line of a log (0: none); reads only the file's tail
fn last_n(file: &Path) -> u64 {
    let Ok(mut f) = std::fs::File::open(file) else { return 0 };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    // (a line can be longer than what is read first: further back then, until a whole one is there)
    let mut back = 16384;
    loop {
        let mut buf = vec![];
        if f.seek(SeekFrom::Start(len.saturating_sub(back))).is_err() || f.read_to_end(&mut buf).is_err() {
            return 0;
        }
        let n = String::from_utf8_lossy(&buf).lines().rev().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).find_map(|v| v["n"].as_u64());
        if n.is_some() || back >= len {
            return n.unwrap_or(0);
        }
        back *= 8;
    }
}

/// strings in a value cut to `max` characters (details stay small; the full text is in the session or on the board)
pub fn cap_value(v: &Value, max: usize) -> Value {
    match v {
        Value::String(s) if s.chars().count() > max => json!(format!("{}...", s.chars().take(max).collect::<String>())),
        Value::Array(a) => Value::Array(a.iter().take(40).map(|x| cap_value(x, max)).collect()),
        Value::Object(o) => Value::Object(o.iter().take(40).map(|(k, x)| (k.clone(), cap_value(x, max))).collect()),
        _ => v.clone(),
    }
}

fn short_path(p: &str) -> String {
    let t = p.trim().trim_end_matches(['/', '\\']);
    t.rsplit(['/', '\\']).next().unwrap_or(t).to_string()
}

/// a tool call as a lane label: "read slug.py", "bash: pip install x", "delegate coder"
pub fn tool_label(name: &str, args: &Value) -> String {
    let s = |k: &str| args[k].as_str().map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    let one = |t: String, n: usize| -> String {
        let l = t.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.chars().count() > n { format!("{}...", l.chars().take(n).collect::<String>()) } else { l }
    };
    let lname = name.to_lowercase();
    if let Some(c) = s("command").or_else(|| s("cmd")).or_else(|| s("CommandLine")) {
        return format!("{}: {}", name, one(c, 40));
    }
    if let Some(p) = s("path").or_else(|| s("file_path")).or_else(|| s("filePath")).or_else(|| s("TargetFile")).or_else(|| s("AbsolutePath")) {
        return format!("{} {}", name, short_path(&p));
    }
    if let Some(r) = s("role") {
        return format!("{} {}", name, r);
    }
    if let Some(q) = s("pattern").or_else(|| s("query")).or_else(|| s("question")).or_else(|| s("summary")).or_else(|| s("task")) {
        return format!("{} {}", name, one(q, 30));
    }
    if lname.is_empty() { "tool".into() } else { name.to_string() }
}

fn mkey_of(m: &Value) -> String {
    if m.is_object() {
        format!("{}/{}", str_of(m, "provider"), str_of(m, "id"))
    } else {
        String::new()
    }
}

/// a card id as provider/id ("claude:claude-opus-5-5" -> claude/claude-opus-5-5, "ista-131k" -> local/ista-131k)
pub fn card_key(card: &str) -> (String, String) {
    match card.split_once(':') {
        Some((p, m)) => (p.to_string(), format!("{}/{}", p, m)),
        None => ("local".to_string(), format!("local/{}", card)),
    }
}

/// the event stub of a sub-agent record: agent, role, model, provider, run, task
pub fn sub_stub(s: &Value) -> Value {
    let prov = s["model"]["provider"].as_str().unwrap_or("local");
    // a role on another PC (nodes.rs) has its own lane, tagged with the node: "coder @ Node B"
    match s["node"]["name"].as_str() {
        Some(n) => json!({"a": s["id"], "r": format!("{} @ {}", str_of(s, "role"), n), "m": mkey_of(&s["model"]), "ml": s["modelLabel"], "p": prov, "run": s["parent"], "sub": s["id"], "task": s["board"], "nd": n}),
        None => json!({"a": s["id"], "r": s["role"], "m": mkey_of(&s["model"]), "ml": s["modelLabel"], "p": prov, "run": s["parent"], "sub": s["id"], "task": s["board"]}),
    }
}

/// who a child's event is about: (project, stub). Plain sessions belong to no project: None.
pub fn agent_of(c: &Core, kind: &LiveKind, card: Option<&str>, sid: Option<&str>) -> Option<(String, Value)> {
    kind.project()?;
    let (prov, key) = card_key(card.unwrap_or(""));
    match kind {
        LiveKind::Plain | LiveKind::Research => None,
        LiveKind::Orch { pid } => Some((pid.clone(), json!({"a": sid, "r": "architect", "m": key, "p": prov, "run": sid}))),
        LiveKind::Disp { pid, parent, sub } => Some((pid.clone(), json!({"a": sub, "r": "dispatcher", "m": key, "p": prov, "run": parent, "sub": sub}))),
        LiveKind::Sub { pid, sub, parent } => {
            let s = c.projects.recs.get(pid).and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).cloned()));
            let mut st = match s {
                Some(s) => sub_stub(&s),
                None => json!({"a": sub, "r": "sub-agent", "m": key, "p": prov, "sub": sub}),
            };
            st["run"] = json!(parent);
            Some((pid.clone(), st))
        }
    }
}

/// one mark on an agent's lane
pub fn mark(stub: &Value, k: &str, x: &str, d: Value) -> Value {
    let mut e = stub.clone();
    e["k"] = json!(k);
    e["x"] = json!(x);
    if !d.is_null() {
        e["d"] = d;
    }
    e
}
/// a bar's begin ("b") or end ("e"); `id` pairs them
pub fn bar(stub: &Value, k: &str, ph: &str, id: &str, x: &str) -> Value {
    let mut e = stub.clone();
    e["k"] = json!(k);
    e["ph"] = json!(ph);
    e["id"] = json!(id);
    if !x.is_empty() {
        e["x"] = json!(x);
    }
    e
}

impl Shared {
    /// append events to a project's timeline (numbered, timed) and tell the window
    pub fn tl(&self, pid: &str, ev: Value) {
        self.tl_many(pid, vec![ev]);
    }
    pub fn tl_many(&self, pid: &str, evs: Vec<Value>) {
        if pid.is_empty() || pid == crate::chats::PLAIN || evs.is_empty() || !crate::projects::project_id_ok(pid) {
            return;
        }
        let file = tl_file(&self.cfg, pid);
        let mut out = vec![];
        {
            let mut g = self.tl.m.lock().unwrap_or_else(|e| e.into_inner());
            let first = !g.seq.contains_key(pid);
            let mut n = match g.seq.get(pid) {
                Some(n) => *n,
                None => last_n(&file),
            };
            let mut lines = String::new();
            if first && n > 0 {
                // a log from an earlier app run: this run starts here (bars a crash left open end at this line)
                n += 1;
                let b = json!({"n": n, "at": self.tl.born, "k": "boot"});
                lines.push_str(&b.to_string());
                lines.push('\n');
                out.push(b);
            }
            for mut e in evs {
                n += 1;
                e["n"] = json!(n);
                if !e["at"].is_u64() {
                    e["at"] = json!(now_ms());
                }
                if let Some(o) = e.as_object_mut() {
                    o.retain(|_, v| !v.is_null());
                }
                lines.push_str(&e.to_string());
                lines.push('\n');
                out.push(e);
            }
            g.seq.insert(pid.to_string(), n);
            if let Some(d) = file.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
                let _ = f.write_all(lines.as_bytes());
            }
        }
        for e in out {
            self.emit(json!({"t": "tl", "pid": pid, "ev": e}));
        }
    }

    /// lines written straight to a project's log (numbered after its last line), no events to the window: the UI test
    /// seeds a demo run and a 12k-event run with it, the window then reads the file like after a restart
    pub(crate) fn tl_bulk(&self, pid: &str, evs: Vec<Value>) -> usize {
        if !crate::projects::project_id_ok(pid) {
            return 0;
        }
        let file = tl_file(&self.cfg, pid);
        let mut g = self.tl.m.lock().unwrap_or_else(|e| e.into_inner());
        let mut n = match g.seq.get(pid) {
            Some(n) => *n,
            None => last_n(&file),
        };
        let mut lines = String::new();
        let k = evs.len();
        for mut e in evs {
            n += 1;
            e["n"] = json!(n);
            lines.push_str(&e.to_string());
            lines.push('\n');
        }
        g.seq.insert(pid.to_string(), n);
        if let Some(d) = file.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&file) {
            let _ = f.write_all(lines.as_bytes());
        }
        k
    }

    /// a project's whole timeline (the window's first read; later lines come as "tl" events)
    pub fn tl_read(&self, pid: &str) -> Result<Value, String> {
        if !crate::projects::project_id_ok(pid) {
            return Err("unknown project".into());
        }
        let t0 = std::time::Instant::now();
        // (one letter that a crash cut in two must not take the whole timeline with it)
        let text = std::fs::read(tl_file(&self.cfg, pid)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let evs: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).filter(Value::is_object).collect();
        Ok(json!({"pid": pid, "events": evs, "born": self.tl.born, "ms": t0.elapsed().as_secs_f64() * 1000.0}))
    }

    /// an approval card opened: the "waiting for you" bar starts; the answer closes it (tl_answer)
    pub(crate) fn tl_card_open(&self, pid: &str, stub: &Value, req: &str, p: &Value) {
        let tool = str_of(p, "tool").to_string();
        let what = crate::rules::card_what(p);
        let mut st = stub.clone();
        st["req"] = json!(req);
        let d = json!({"tool": tool, "what": what, "toolId": p["id"], "never": p["never"], "always": p["always"]["label"], "input": cap_value(&p["input"], 1500), "opened": now_ms()});
        self.tl.m.lock().unwrap_or_else(|e| e.into_inner()).pending.insert(req.to_string(), (pid.to_string(), mark(&st, "card", &format!("{} {}", tool, short_path(&what)), d)));
        self.tl(pid, bar(&st, "wait", "b", &format!("wait:{}", req), "you"));
    }
    /// how the next answer to this card came about ("always" with the rule it added, or "rule")
    pub(crate) fn tl_hint(&self, req: &str, h: Value) {
        self.tl.m.lock().unwrap_or_else(|e| e.into_inner()).hint.insert(req.to_string(), h);
    }
    /// a card was answered: allow | deny | cancel (stopped) | block / fp / allow (secrets cards)
    pub(crate) fn tl_answer(&self, req: &str, outcome: &str) {
        let (got, hint) = {
            let mut g = self.tl.m.lock().unwrap_or_else(|e| e.into_inner());
            (g.pending.remove(req), g.hint.remove(req))
        };
        let Some((pid, card)) = got else { return };
        let mut d = card["d"].clone();
        let waited = now_ms().saturating_sub(d["opened"].as_u64().unwrap_or(now_ms()));
        d["waitedMs"] = json!(waited);
        let by_rule = hint.as_ref().map(|h| h["rule"].is_string() && h["always"] != json!(true)).unwrap_or(false);
        let k = match outcome {
            "allow" | "fp" if by_rule => "auto",
            "allow" | "fp" | "said" => "ask",
            _ => "deny",
        };
        d["by"] = json!(match (k, outcome) {
            ("auto", _) => "a rule added while the card was open",
            ("ask", "fp") => "you (false positive)",
            ("ask", _) => "you",
            (_, "cancel") => "stopped (open cards count as denied)",
            _ => "you",
        });
        if let Some(h) = hint {
            // answered from the owner's phone: "owner (phone <fingerprint>)"
            if let Some(w) = h["who"].as_str().filter(|_| k != "auto") {
                d["by"] = json!(w);
            }
            if h["always"] == json!(true) {
                d["alwaysAdded"] = h["rule"].clone();
            } else if h["rule"].is_string() {
                d["rule"] = h["rule"].clone();
                d["ruleLabel"] = h["label"].clone();
            }
        }
        let mut stub = card.clone();
        if let Some(o) = stub.as_object_mut() {
            for k in ["k", "x", "d", "n", "at"] {
                o.remove(k);
            }
        }
        let x = str_of(&card, "x").to_string();
        let ev = mark(&stub, k, &x, d);
        self.tl_many(&pid, vec![bar(&stub, "wait", "e", &format!("wait:{}", req), ""), ev]);
    }

    /// the scheduler is asked for a model on behalf of a project (a swap it causes is drawn on that project)
    pub(crate) fn tl_who(&self, who: &str, pid: &str, run: &str) {
        self.tl.m.lock().unwrap_or_else(|e| e.into_inner()).who.insert(who.to_string(), (pid.to_string(), run.to_string()));
    }
    /// the projects (and runs) waiting in the scheduler right now
    pub(crate) fn tl_waiters(&self, whos: &[String]) -> Vec<(String, String)> {
        let g = self.tl.m.lock().unwrap_or_else(|e| e.into_inner());
        let mut out: Vec<(String, String)> = vec![];
        for w in whos {
            if let Some(x) = g.who.get(w) {
                if !out.iter().any(|o| o.0 == x.0) {
                    out.push(x.clone());
                }
            }
        }
        out
    }
    /// a model swap starts ("b") or ends ("e") on the "model server" lane of the waiting projects
    pub(crate) fn tl_swap(&self, whos: &[String], ph: &str, id: &str, from: Option<&str>, to: &str, ms: Option<u64>, err: Option<&str>) {
        for (pid, run) in self.tl_waiters(whos) {
            let stub = json!({"a": "model", "r": "model server", "p": "local", "run": run});
            let mut e = bar(&stub, "swap", ph, id, &if from.is_some() { "swap".to_string() } else { "load".to_string() });
            e["d"] = json!({"from": from, "to": to, "ms": ms, "error": err});
            self.tl(&pid, e);
        }
    }

    /// the architect waited for its local model (another model held the card): a "queued" bar, if it waited at all
    pub(crate) fn tl_queued(&self, pid: &str, sid: &str, card: &str, since: u64) {
        let waited = now_ms().saturating_sub(since);
        if waited < 300 || sid.is_empty() {
            return;
        }
        let (prov, key) = card_key(card);
        let stub = json!({"a": sid, "r": "architect", "m": key, "p": prov, "run": sid});
        let mut e = bar(&stub, "queue", "s", &format!("{}:q:{}", sid, since), "waiting for the model");
        e["t0"] = json!(since);
        e["d"] = json!({"ms": waited});
        self.tl(pid, e);
    }

    /// the stub of whoever calls a Vabrik tool: a sub-agent, the dispatcher, or the architect (orchestrator)
    pub(crate) fn tl_ctx_stub(&self, ctx: &crate::arch::ToolCtx) -> Value {
        let c = self.lock();
        let rec = c.projects.recs.get(&ctx.pid);
        if let Some((sid, _)) = &ctx.sub {
            if let Some(s) = rec.and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sid)))) {
                return sub_stub(s);
            }
        }
        if let Some(d) = &ctx.disp {
            let m = rec.map(|r| mkey_of(&r["dispatcher"])).unwrap_or_default();
            return json!({"a": d, "r": "dispatcher", "m": m, "p": m.split('/').next().unwrap_or("local"), "run": ctx.parent, "sub": d});
        }
        let m = rec.map(|r| mkey_of(if r["architect"].is_object() { &r["architect"] } else { &r["orchestrator"] })).unwrap_or_default();
        json!({"a": ctx.parent, "r": "architect", "m": m, "p": m.split('/').next().unwrap_or("local"), "run": ctx.parent})
    }

    /// a merge-queue item changed state: its bars (queued, merging + tests) and marks (green, bounced, applied)
    pub(crate) fn tl_mq(&self, pid: &str, it: &Value, old: &str, new: &str) {
        if old == new {
            return;
        }
        let qid = str_of(it, "id").to_string();
        let sub = str_of(it, "sub").to_string();
        let run = {
            let c = self.lock();
            c.projects.recs.get(pid).and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).map(|s| str_of(s, "parent").to_string()))).unwrap_or_default()
        };
        let stub = json!({"a": format!("mq:{}", qid), "r": "merge queue", "p": "local", "run": run, "sub": sub, "task": it["task"], "qid": qid});
        let mut evs = vec![];
        let (qb, rb) = (format!("{}:queued", qid), format!("{}:run", qid));
        if old == "queued" {
            evs.push(bar(&stub, "mqq", "e", &qb, ""));
        }
        if matches!(old, "merging" | "testing") && !matches!(new, "merging" | "testing") {
            evs.push(bar(&stub, "mqrun", "e", &rb, ""));
        }
        let who = format!("{} {}", str_of(it, "role"), sub);
        match new {
            "queued" => evs.push(bar(&stub, "mqq", "b", &qb, &format!("{} queued", qid))),
            "merging" | "testing" if !matches!(old, "merging" | "testing") => evs.push(bar(&stub, "mqrun", "b", &rb, "tests + hidden checks")),
            "ready" => evs.push(mark(&stub, "pass", "green", json!({"tests": cap_value(&it["tests"], 600), "holdout": cap_value(&it["holdout"], 300), "what": format!("{} ({}) merged onto the folder's state: tests and hidden checks passed", qid, who)}))),
            "bounced" => evs.push(mark(&stub, "fail", "bounced", json!({"reason": it["reason"], "what": format!("{} ({}) bounced back to its task", qid, who)}))),
            "applied" => evs.push(mark(&stub, "merge", &format!("Apply ({})", if str_of(it, "appliedBy").contains("auto") { "auto" } else { "you" }), json!({"by": it["appliedBy"], "what": format!("{} ({}) applied to the folder", qid, who)}))),
            _ => {}
        }
        self.tl_many(pid, evs);
    }
}

// ---------------------------------------------------------------- the view model (pure)

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Mk {
    Tool,
    Ask,
    Auto,
    Deny,
    Send,
    Pass,
    Fail,
    Verdict,
    Reject,
    Merge,
    Sign,
}
pub const ALL_MARKS: [Mk; 11] = [Mk::Tool, Mk::Ask, Mk::Auto, Mk::Deny, Mk::Send, Mk::Pass, Mk::Fail, Mk::Verdict, Mk::Reject, Mk::Merge, Mk::Sign];
impl Mk {
    pub fn legend(self) -> &'static str {
        match self {
            Mk::Tool => "tool call",
            Mk::Ask => "approval (you)",
            Mk::Auto => "approval (rule)",
            Mk::Deny => "denied",
            Mk::Send => "sent to cloud",
            Mk::Pass => "tests passed",
            Mk::Fail => "tests failed",
            Mk::Verdict => "review: approve",
            Mk::Reject => "review: reject",
            Mk::Merge => "merged / applied",
            Mk::Sign => "sign-off",
        }
    }
    /// how much a mark matters when many share one pixel (the overview and dense lanes show the strongest)
    pub fn weight(self) -> u8 {
        match self {
            Mk::Deny | Mk::Fail | Mk::Reject => 9,
            Mk::Sign | Mk::Merge => 8,
            Mk::Ask => 7,
            Mk::Verdict => 6,
            Mk::Pass => 5,
            Mk::Auto => 4,
            Mk::Send => 3,
            Mk::Tool => 1,
        }
    }
    fn of(k: &str, d: &Value) -> Option<Mk> {
        Some(match k {
            "tool" => Mk::Tool,
            "ask" => Mk::Ask,
            "auto" => Mk::Auto,
            "deny" => Mk::Deny,
            "send" => Mk::Send,
            "pass" => Mk::Pass,
            "fail" => Mk::Fail,
            "verdict" if d["verdict"] == json!("REJECT") => Mk::Reject,
            "verdict" => Mk::Verdict,
            "merge" => Mk::Merge,
            "sign" => Mk::Sign,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Bar {
    /// working (a cloud agent's is drawn as "thinking")
    Work,
    /// queued for a model
    Queue,
    /// waiting for the owner (an approval card)
    Wait,
    /// the local model server swapping models
    Swap,
    /// the model the server holds between swaps
    Loaded,
    /// a merge-queue item waiting
    MqQueue,
    /// a merge-queue item being merged and tested
    MqRun,
}
impl Bar {
    fn of(k: &str) -> Option<Bar> {
        Some(match k {
            "work" => Bar::Work,
            "queue" => Bar::Queue,
            "wait" => Bar::Wait,
            "swap" => Bar::Swap,
            "mqq" => Bar::MqQueue,
            "mqrun" => Bar::MqRun,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct Mark {
    pub t: f64,
    pub k: Mk,
    pub lane: usize,
    /// index into the events the model was built from
    pub ev: usize,
}
#[derive(Clone, Debug)]
pub struct Span {
    pub t0: f64,
    pub t1: f64,
    /// still running (live): t1 is "now"
    pub open: bool,
    pub k: Bar,
    pub lane: usize,
    /// the begin event (index into the events the model was built from)
    pub ev: usize,
    pub label: String,
}
#[derive(Clone, Debug, Default)]
pub struct Lane {
    pub role: String,
    /// row within its role (copies at once), 0-based, and how many rows the role has
    pub row: usize,
    pub rows: usize,
    pub agents: Vec<String>,
    /// provider/id of its (first) agent's model
    pub model: String,
    pub cloud: bool,
    pub sys: bool,
    /// marks / spans of this lane, by time
    pub marks: Vec<usize>,
    pub spans: Vec<usize>,
    /// for span culling: the latest end among spans[..=i]
    pub span_maxend: Vec<f64>,
    /// from .. to: its turn was open, but it only waited for its team (the architect's lane), by time
    pub waits: Vec<(f64, f64)>,
}
impl Lane {
    /// a bar of this lane that lasts until `t1` (one still open: now), cut where its work turns into waiting for its team and back:
    /// (from, to, at work itself)
    pub fn parts(&self, s: &Span, t1: f64) -> Vec<(f64, f64, bool)> {
        let (mut v, mut at) = (vec![], s.t0);
        for &(a, b) in self.waits.iter().filter(|w| s.k == Bar::Work && w.0 < s.t1 && w.1 > s.t0) {
            // (a wait that lasted until the model was built still lasts)
            let b = if s.open && b >= s.t1 - 0.001 { t1 } else { b };
            if a > at {
                v.push((at, a, true));
            }
            v.push((a.max(at), b, false));
            at = b;
        }
        if t1 > at || v.is_empty() {
            v.push((at, t1.max(at), true));
        }
        v
    }
}
impl Model {
    /// the marks of a lane for a small screen that looks at `a` .. `b` seconds (b not after a: at the whole run): what stands out all of it
    /// (the newest 200), of the small steps one for every stretch too narrow to tell two apart, a width to both sides too
    pub fn few_marks(&self, l: &Lane, a: f64, b: f64) -> Vec<&Mark> {
        const STEPS: f64 = 160.0;
        let (a, b) = if b > a { (a, b) } else { (0.0, self.t_end) };
        let wide = (b - a).max(0.001);
        let big = |m: &Mark| m.k.weight() >= Mk::Pass.weight();
        let mut left = l.marks.iter().filter(|&&i| big(&self.marks[i])).count();
        let mut last = i64::MIN;
        l.marks.iter().map(|&i| &self.marks[i]).filter(|m| {
            if big(m) {
                left -= 1;
                return left < 200;
            }
            let at = ((m.t - a) / wide * STEPS).floor() as i64;
            let new = m.t >= a - wide && m.t <= b + wide && at != last;
            if new {
                last = at;
            }
            new
        }).collect()
    }
}
/// nothing came from the architect for so many seconds while one of its team was at work: it only waited (a model that thinks or writes is
/// quiet for a while too, but seldom so long)
const QUIET: f64 = 20.0;
#[derive(Clone, Debug)]
pub struct Run {
    pub id: String,
    pub t0_ms: u64,
    pub t1_ms: u64,
    pub n: usize,
}
#[derive(Default)]
pub struct Model {
    /// ms since the epoch of t = 0 (the first event shown)
    pub origin: u64,
    /// seconds from origin to the end (live: now)
    pub t_end: f64,
    pub marks: Vec<Mark>,
    pub spans: Vec<Span>,
    pub lanes: Vec<Lane>,
    pub runs: Vec<Run>,
    /// per role: number of marks (the rail's counts)
    pub role_counts: Vec<(String, usize)>,
    pub kind_counts: HashMap<Mk, usize>,
    /// a span is still open (something of the shown run is still going on)
    pub live: bool,
    /// line number n -> index into marks (the selection survives a rebuild)
    pub by_n: HashMap<u64, usize>,
    /// n -> span index
    pub span_by_n: HashMap<u64, usize>,
}

pub struct BuildOpts {
    /// one run (an architect session), or every event
    pub run: Option<String>,
    pub now_ms: u64,
    /// when the backend that serves this log started: a bar opened before it and never closed ended with the old run
    pub born_ms: u64,
}

/// how a lane is called on the screen
pub fn called(role: &str) -> &str {
    if role == "merge queue" { "finished work" } else { role }
}
fn role_rank(r: &str) -> u8 {
    match r {
        "architect" | "orchestrator" => 0,
        "dispatcher" => 1,
        "owner" => 7,
        "model server" => 8,
        "merge queue" => 9,
        _ => 5,
    }
}

/// the runs in a log: every architect session that has events, oldest first
pub fn runs_of(events: &[Value]) -> Vec<Run> {
    let mut m: HashMap<&str, Run> = HashMap::new();
    for e in events {
        let Some(r) = e["run"].as_str().filter(|s| !s.is_empty()) else { continue };
        let at = e["at"].as_u64().unwrap_or(0);
        let x = m.entry(r).or_insert_with(|| Run { id: r.to_string(), t0_ms: at, t1_ms: at, n: 0 });
        x.t0_ms = x.t0_ms.min(at);
        x.t1_ms = x.t1_ms.max(at);
        x.n += 1;
    }
    let mut v: Vec<Run> = m.into_values().collect();
    v.sort_by_key(|r| r.t0_ms);
    v
}

fn s_of<'a>(e: &'a Value, k: &str) -> &'a str {
    e.get(k).and_then(Value::as_str).unwrap_or("")
}

/// lanes, bars and marks of one run (or all of the log). Agents are numbered and keyed by the log's own strings, so a
/// 12k-event log builds without an allocation per line.
pub fn build(events: &[Value], o: &BuildOpts) -> Model {
    let runs = runs_of(events);
    let sel = o.run.as_ref().and_then(|r| runs.iter().find(|x| &x.id == r)).cloned();
    // (at, n, index) of the lines shown, in time order
    let mut order: Vec<(u64, u64, usize)> = Vec::with_capacity(events.len());
    for (i, e) in events.iter().enumerate() {
        let at = e.get("at").and_then(Value::as_u64).unwrap_or(0);
        let keep = match &sel {
            None => true,
            Some(r) => {
                s_of(e, "k") == "boot"
                    || match e.get("run").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        Some(x) => x == r.id,
                        None => at >= r.t0_ms && at <= r.t1_ms,
                    }
            }
        };
        if keep {
            order.push((at, e.get("n").and_then(Value::as_u64).unwrap_or(0), i));
        }
    }
    order.sort_unstable_by_key(|x| (x.0, x.1));
    let origin = order.iter().filter(|x| s_of(&events[x.2], "k") != "boot").map(|x| x.0).min().unwrap_or(o.now_ms);
    let ts = |ms: u64| (ms as f64 - origin as f64) / 1000.0;
    // agents: role, model, interval
    struct Ag<'a> {
        id: &'a str,
        run: &'a str,
        role: &'a str,
        model: &'a str,
        cloud: bool,
        sys: bool,
        first: f64,
        last: f64,
    }
    type Open<'a> = HashMap<(usize, &'a str), (f64, usize, Bar, String)>;
    let mut ags: Vec<Ag> = vec![];
    let mut ag_ix: HashMap<&str, usize> = HashMap::new();
    let mut marks: Vec<(usize, Mark)> = Vec::with_capacity(order.len());
    let mut spans: Vec<(usize, Span)> = vec![];
    let mut open: Open = HashMap::new();
    let mut appr_tools: HashSet<(usize, &str)> = HashSet::new();
    let mut last_t = 0.0f64;
    let mut t_end = 0.0f64;
    let close_all = |open: &mut Open, spans: &mut Vec<(usize, Span)>, who: Option<usize>, t: f64| {
        let keys: Vec<(usize, &str)> = open.keys().filter(|k| who.map(|w| k.0 == w).unwrap_or(true)).copied().collect();
        for k in keys {
            let (t0, ev, b, label) = open.remove(&k).unwrap();
            spans.push((k.0, Span { t0, t1: t.max(t0), open: false, k: b, lane: 0, ev, label }));
        }
    };
    for &(at, _, i) in &order {
        let e = &events[i];
        let k = s_of(e, "k");
        let t = ts(at);
        if k == "boot" {
            // the app was closed (or crashed) before this line: what was still open ended with the old run
            close_all(&mut open, &mut spans, None, last_t);
            continue;
        }
        let a = s_of(e, "a");
        if a.is_empty() {
            continue;
        }
        last_t = last_t.max(t);
        t_end = t_end.max(t);
        let ai = match ag_ix.get(a) {
            Some(&x) => x,
            None => {
                let role = s_of(e, "r");
                ags.push(Ag { id: a, run: s_of(e, "run"), role: if role.is_empty() { "agent" } else { role }, model: if a == "owner" { "" } else { s_of(e, "m") }, cloud: crate::projects::is_cloud_provider(s_of(e, "p")), sys: a == "owner" || a == "model" || a.starts_with("mq:"), first: t, last: t });
                ag_ix.insert(a, ags.len() - 1);
                ags.len() - 1
            }
        };
        {
            let ag = &mut ags[ai];
            ag.last = ag.last.max(t);
            // (what the owner's pushes went to is no model)
            if ag.model.is_empty() && a != "owner" {
                ag.model = s_of(e, "m");
            }
        }
        if k == "end" {
            close_all(&mut open, &mut spans, Some(ai), t);
            continue;
        }
        if let Some(b) = Bar::of(k) {
            let id = s_of(e, "id");
            match s_of(e, "ph") {
                "b" => {
                    if let Some((t0, ev, b0, l0)) = open.remove(&(ai, id)) {
                        spans.push((ai, Span { t0, t1: t, open: false, k: b0, lane: 0, ev, label: l0 }));
                    }
                    open.insert((ai, id), (t, i, b, s_of(e, "x").to_string()));
                }
                "e" => {
                    if let Some((t0, ev, b0, l0)) = open.remove(&(ai, id)) {
                        let mut label = l0;
                        if b0 == Bar::Swap {
                            let ms = e["d"]["ms"].as_u64().unwrap_or(((t - t0) * 1000.0) as u64);
                            label = format!("{} {:.1} s", label, ms as f64 / 1000.0);
                        }
                        spans.push((ai, Span { t0, t1: t, open: false, k: b0, lane: 0, ev: if b0 == Bar::Swap { i } else { ev }, label }));
                    }
                }
                "s" => {
                    let t0 = e.get("t0").and_then(Value::as_u64).map(ts).unwrap_or(t);
                    spans.push((ai, Span { t0, t1: t, open: false, k: b, lane: 0, ev: i, label: s_of(e, "x").to_string() }));
                    ags[ai].first = ags[ai].first.min(t0);
                }
                _ => {}
            }
            continue;
        }
        let d = e.get("d").unwrap_or(&Value::Null);
        if let Some(mk) = Mk::of(k, d) {
            if matches!(mk, Mk::Ask | Mk::Auto | Mk::Deny) {
                if let Some(tid) = d.get("toolId").and_then(Value::as_str) {
                    appr_tools.insert((ai, tid));
                }
            }
            marks.push((ai, Mark { t, k: mk, lane: 0, ev: i }));
        }
    }
    // bars still open: ended with an earlier app run, or still going on (live)
    let born = ts(o.born_ms);
    let now = ts(o.now_ms);
    let mut live = false;
    for ((ai, _), (t0, ev, b, label)) in open.drain() {
        let started_before_born = t0 < born;
        let (t1, is_open) = if started_before_born { (last_t.min(born).max(t0), false) } else { (now.max(t0), true) };
        live |= is_open;
        spans.push((ai, Span { t0, t1, open: is_open, k: b, lane: 0, ev, label }));
    }
    if live {
        t_end = t_end.max(now);
    }
    // a tool call that went through an approval card shows as its approval mark only
    if !appr_tools.is_empty() {
        marks.retain(|(ai, m)| !(m.k == Mk::Tool && events[m.ev]["d"].get("toolId").and_then(Value::as_str).map(|tid| appr_tools.contains(&(*ai, tid))).unwrap_or(false)));
    }
    // the model the server holds between swaps
    if let Some(&mi) = ag_ix.get("model") {
        let mut swaps: Vec<&Span> = spans.iter().filter(|(a, s)| *a == mi && s.k == Bar::Swap).map(|(_, s)| s).collect();
        swaps.sort_by(|a, b| a.t0.partial_cmp(&b.t0).unwrap_or(std::cmp::Ordering::Equal));
        let mut loaded: Vec<Span> = vec![];
        for (i, s) in swaps.iter().enumerate() {
            let to = events[s.ev]["d"]["to"].as_str().unwrap_or("").to_string();
            if to.is_empty() || events[s.ev]["d"]["error"].is_string() {
                continue;
            }
            let end = swaps.get(i + 1).map(|n| n.t0).unwrap_or(t_end);
            if end > s.t1 {
                loaded.push(Span { t0: s.t1, t1: end, open: swaps.get(i + 1).is_none() && live, k: Bar::Loaded, lane: 0, ev: s.ev, label: to });
            }
        }
        for s in loaded {
            spans.push((mi, s));
        }
    }
    for (ai, s) in &spans {
        let ag = &mut ags[*ai];
        ag.first = ag.first.min(s.t0);
        ag.last = ag.last.max(s.t1);
        t_end = t_end.max(s.t1);
    }
    // the architect's turn stays open while its team works on what it handed out: where it only waited
    let mut waits: Vec<(usize, f64, f64)> = vec![];
    for (ai, ag) in ags.iter().enumerate().filter(|(_, g)| runs.iter().any(|r| r.id == g.id)) {
        let mut team: Vec<(f64, f64)> = vec![];
        let mut all: Vec<(f64, f64)> = spans.iter().filter(|(x, s)| *x != ai && ags[*x].run == ag.id && !ags[*x].sys && matches!(s.k, Bar::Work | Bar::Queue)).map(|(_, s)| (s.t0, s.t1)).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (a, b) in all {
            match team.last_mut() {
                Some(l) if a <= l.1 => l.1 = l.1.max(b),
                _ => team.push((a, b)),
            }
        }
        // (the marks are in time order)
        let own: Vec<f64> = marks.iter().filter(|(x, _)| *x == ai).map(|(_, m)| m.t).collect();
        for (_, s) in spans.iter().filter(|(x, s)| *x == ai && s.k == Bar::Work) {
            let mut at = s.t0;
            let inside = &own[own.partition_point(|t| *t < s.t0)..own.partition_point(|t| *t <= s.t1)];
            for &t in inside.iter().chain([&s.t1]) {
                if t - at >= QUIET {
                    waits.extend(team.iter().map(|w| (ai, w.0.max(at), w.1.min(t))).filter(|w| w.2 - w.1 >= QUIET));
                }
                at = t;
            }
        }
    }
    waits.sort_by(|a, b| a.1.total_cmp(&b.1));
    // lanes: roles in order (architect, dispatcher, the roster by first appearance, model server, merge queue); within a
    // role the agents are packed into rows, so copies at once get rows and one after another share a row
    let mut roles: Vec<&str> = vec![];
    for ag in &ags {
        if !roles.contains(&ag.role) {
            roles.push(ag.role);
        }
    }
    roles.sort_by_key(|r| role_rank(r));
    let mut lanes: Vec<Lane> = vec![];
    let mut lane_of: Vec<usize> = vec![0; ags.len()];
    for r in &roles {
        let mut mine: Vec<usize> = (0..ags.len()).filter(|&a| ags[a].role == *r).collect();
        mine.sort_by(|x, y| ags[*x].first.partial_cmp(&ags[*y].first).unwrap_or(std::cmp::Ordering::Equal));
        let first_lane = lanes.len();
        let mut row_end: Vec<f64> = vec![];
        for a in mine {
            let ag = &ags[a];
            let row = match row_end.iter().position(|&e| e + 0.25 <= ag.first) {
                Some(k) => k,
                None => {
                    row_end.push(f64::MIN);
                    lanes.push(Lane { role: r.to_string(), row: row_end.len() - 1, model: ag.model.to_string(), cloud: ag.cloud, sys: ag.sys, ..Default::default() });
                    row_end.len() - 1
                }
            };
            row_end[row] = ag.last;
            let li = first_lane + row;
            lanes[li].agents.push(ag.id.to_string());
            lanes[li].cloud |= ag.cloud;
            if lanes[li].model.is_empty() {
                lanes[li].model = ag.model.to_string();
            }
            lane_of[a] = li;
        }
        let n = row_end.len();
        for l in &mut lanes[first_lane..] {
            l.rows = n;
        }
    }
    let mut model = Model { origin, t_end: t_end.max(0.001), runs, live, ..Default::default() };
    let mut counts = vec![0usize; roles.len()];
    let role_ix = |r: &str| roles.iter().position(|x| *x == r).unwrap_or(0);
    let lane_role: Vec<usize> = lanes.iter().map(|l| role_ix(&l.role)).collect();
    model.marks.reserve(marks.len());
    for (ai, mut m) in marks {
        let li = lane_of[ai];
        m.lane = li;
        counts[lane_role[li]] += 1;
        *model.kind_counts.entry(m.k).or_insert(0) += 1;
        model.marks.push(m);
    }
    model.marks.sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
    for (ai, mut s) in spans {
        s.lane = lane_of[ai];
        model.spans.push(s);
    }
    model.spans.sort_by(|a, b| a.t0.partial_cmp(&b.t0).unwrap_or(std::cmp::Ordering::Equal));
    model.by_n.reserve(model.marks.len());
    for (i, m) in model.marks.iter().enumerate() {
        lanes[m.lane].marks.push(i);
        if let Some(n) = events[m.ev].get("n").and_then(Value::as_u64) {
            model.by_n.insert(n, i);
        }
    }
    for (i, s) in model.spans.iter().enumerate() {
        lanes[s.lane].spans.push(i);
        if let Some(n) = events[s.ev].get("n").and_then(Value::as_u64) {
            model.span_by_n.entry(n).or_insert(i);
        }
    }
    for (ai, a, b) in waits {
        lanes[lane_of[ai]].waits.push((a, b));
    }
    for l in &mut lanes {
        let mut mx = f64::MIN;
        l.span_maxend = l.spans.iter().map(|&i| {
            mx = mx.max(model.spans[i].t1);
            mx
        }).collect();
    }
    model.lanes = lanes;
    model.role_counts = roles.iter().zip(counts).map(|(r, c)| (r.to_string(), c)).collect();
    model
}

impl Model {
    /// the marks of a lane between t0 and t1 (indexes into lane.marks)
    pub fn lane_marks(&self, lane: usize, t0: f64, t1: f64) -> std::ops::Range<usize> {
        let l = &self.lanes[lane];
        let a = l.marks.partition_point(|&i| self.marks[i].t < t0);
        let b = l.marks.partition_point(|&i| self.marks[i].t <= t1);
        a..b.max(a)
    }
    /// the spans of a lane that overlap [t0, t1] (indexes into lane.spans)
    pub fn lane_spans(&self, lane: usize, t0: f64, t1: f64) -> impl Iterator<Item = usize> + '_ {
        let l = &self.lanes[lane];
        // spans sorted by start; the running max of ends lets the scan skip everything that ended before t0
        let first = l.span_maxend.partition_point(|&e| e < t0);
        let last = l.spans.partition_point(|&i| self.spans[i].t0 <= t1);
        (first..last.max(first)).map(move |k| l.spans[k]).filter(move |&i| self.spans[i].t1 >= t0)
    }
    /// level of detail: a lane's marks between t0 and t1 binned into `cols` columns: (count, strongest kind) per column
    pub fn bins(&self, lane: usize, t0: f64, t1: f64, cols: usize) -> Vec<(u32, Option<Mk>)> {
        let mut out = vec![(0u32, None::<Mk>); cols.max(1)];
        if t1 <= t0 {
            return out;
        }
        let r = self.lane_marks(lane, t0, t1);
        let l = &self.lanes[lane];
        let w = (t1 - t0) / cols.max(1) as f64;
        for k in r {
            let m = &self.marks[l.marks[k]];
            let c = (((m.t - t0) / w) as usize).min(cols.max(1) - 1);
            let b = &mut out[c];
            b.0 += 1;
            if b.1.map(|x| x.weight() < m.k.weight()).unwrap_or(true) {
                b.1 = Some(m.k);
            }
        }
        out
    }
}

/// seconds as a clock: "01:36.0" under an hour, "2:05:07" from an hour
pub fn clock(t: f64) -> String {
    let t = t.max(0.0);
    if t >= 3600.0 {
        format!("{}:{:02}:{:02}", (t / 3600.0) as u64, ((t % 3600.0) / 60.0) as u64, (t % 60.0) as u64)
    } else {
        format!("{:02}:{:04.1}", (t / 60.0) as u64, t % 60.0)
    }
}

/// a made-up run shaped like the mock (architect, dispatcher, copies of a role, cloud designer, swaps, merge queue):
/// `n` events over `secs` seconds, every mark and bar kind present
pub fn demo_events(n: usize, secs: f64, t0: u64, run: &str) -> Vec<Value> {
    let mut v: Vec<Value> = vec![];
    let ms = |t: f64| t0 + (t * 1000.0) as u64;
    let st = |a: &str, r: &str, m: &str, p: &str, sub: Option<&str>, task: Option<&str>| json!({"a": a, "r": r, "m": m, "p": p, "run": run, "sub": sub, "task": task});
    let arch = st(run, "architect", "claude/claude-opus-5-5", "claude", None, None);
    let disp = st("sub-d000000001", "dispatcher", "local/ista-131k", "local", Some("sub-d000000001"), None);
    let roles: Vec<Value> = vec![
        st("sub-c000000001", "coder", "local/ista-131k", "local", Some("sub-c000000001"), Some("t-1")),
        st("sub-c000000002", "coder", "local/ista-131k", "local", Some("sub-c000000002"), Some("t-2")),
        st("sub-g000000001", "designer", "gemini/gemini-4-neon", "gemini", Some("sub-g000000001"), Some("t-3")),
        st("sub-r000000001", "reviewer", "local/glimmer-131k", "local", Some("sub-r000000001"), Some("t-1")),
        st("sub-t000000001", "tester", "local/ista-131k", "local", Some("sub-t000000001"), Some("t-2")),
    ];
    let model = json!({"a": "model", "r": "model server", "p": "local", "run": run});
    let mq = json!({"a": "mq:q-1", "r": "merge queue", "p": "local", "run": run, "sub": "sub-c000000001", "task": "t-1", "qid": "q-1"});
    let push = |v: &mut Vec<Value>, mut e: Value, t: f64| {
        e["at"] = json!(ms(t));
        e["n"] = json!(v.len() as u64 + 1);
        if let Some(o) = e.as_object_mut() {
            o.retain(|_, x| !x.is_null());
        }
        v.push(e);
    };
    // the frame: bars and the rare marks, spread over the run
    let f = |x: f64| x * secs;
    push(&mut v, bar(&arch, "work", "b", "w", ""), f(0.0));
    push(&mut v, mark(&arch, "tool", "delegate coder", json!({"name": "delegate", "args": {"role": "coder"}})), f(0.01));
    push(&mut v, bar(&disp, "work", "b", "w", ""), f(0.02));
    push(&mut v, bar(&model, "swap", "b", "s1", "load"), f(0.02));
    push(&mut v, { let mut e = bar(&model, "swap", "e", "s1", ""); e["d"] = json!({"to": "ista-131k", "ms": (f(0.03) * 1000.0) as u64}); e }, f(0.05));
    for (i, r) in roles.iter().enumerate() {
        let a = 0.04 + i as f64 * 0.05;
        push(&mut v, bar(r, "queue", "b", "q", "queued"), f(a));
        push(&mut v, bar(r, "queue", "e", "q", ""), f(a + 0.04));
        push(&mut v, bar(r, "work", "b", "w", ""), f(a + 0.04));
    }
    push(&mut v, mark(&roles[0], "ask", "edit slug.py", json!({"tool": "edit", "what": "src/slug.py", "by": "you", "waitedMs": 4200, "input": {"path": "src/slug.py", "oldText": "a", "newText": "b"}})), f(0.30));
    push(&mut v, bar(&roles[1], "wait", "b", "wait:1", "you"), f(0.33));
    push(&mut v, bar(&roles[1], "wait", "e", "wait:1", ""), f(0.40));
    push(&mut v, mark(&roles[1], "deny", "bash: pip install leftpad", json!({"tool": "bash", "what": "pip install leftpad", "by": "you", "waitedMs": 7000})), f(0.40));
    push(&mut v, mark(&roles[1], "auto", "read slug.py", json!({"tool": "read", "what": "src/slug.py", "rule": "r-3", "ruleLabel": "read anywhere in the project"})), f(0.43));
    push(&mut v, mark(&roles[2], "send", "turn 2.4 KB", json!({"kind": "turn", "bytes": 2460, "decision": "sent", "egress": 7, "provider": "gemini"})), f(0.25));
    push(&mut v, mark(&roles[4], "fail", "tests failed (exit 1)", json!({"cmd": "pytest -q", "exit": 1, "ms": 2400, "output": "1 failed"})), f(0.47));
    push(&mut v, mark(&roles[4], "pass", "tests passed", json!({"cmd": "pytest -q", "exit": 0, "ms": 2100})), f(0.62));
    push(&mut v, bar(&model, "swap", "b", "s2", "swap"), f(0.50));
    push(&mut v, { let mut e = bar(&model, "swap", "e", "s2", ""); e["d"] = json!({"from": "ista-131k", "to": "glimmer-131k", "ms": (f(0.04) * 1000.0) as u64}); e }, f(0.54));
    push(&mut v, mark(&roles[3], "verdict", "APPROVE", json!({"verdict": "APPROVE", "of": ["sub-c000000001"]})), f(0.70));
    push(&mut v, mark(&roles[3], "verdict", "REJECT", json!({"verdict": "REJECT", "of": ["sub-c000000002"]})), f(0.64));
    push(&mut v, bar(&mq, "mqq", "b", "q-1:queued", "q-1 queued"), f(0.72));
    push(&mut v, bar(&mq, "mqq", "e", "q-1:queued", ""), f(0.74));
    push(&mut v, bar(&mq, "mqrun", "b", "q-1:run", "tests + hidden checks"), f(0.74));
    push(&mut v, bar(&mq, "mqrun", "e", "q-1:run", ""), f(0.82));
    push(&mut v, mark(&mq, "pass", "green", json!({"what": "q-1 merged onto the folder's state"})), f(0.82));
    push(&mut v, mark(&mq, "merge", "Apply (you)", json!({"by": "owner"})), f(0.86));
    push(&mut v, mark(&arch, "sign", "sign_off t-1, t-2", json!({"summary": "Slug helper and tests done.", "tasks": ["t-1", "t-2"]})), f(0.95));
    for r in &roles {
        push(&mut v, bar(r, "work", "e", "w", ""), f(0.88));
    }
    push(&mut v, bar(&disp, "work", "e", "w", ""), f(0.93));
    // the rest: tool calls spread over the lanes (the bulk of a long run)
    let all: Vec<&Value> = std::iter::once(&arch).chain(std::iter::once(&disp)).chain(roles.iter()).collect();
    let tools = [("read", "path", "src/slug.py"), ("bash", "command", "pytest -q"), ("grep", "pattern", "slugify"), ("edit", "path", "src/slug.py"), ("ls", "path", "src")];
    let mut k = 0usize;
    while v.len() < n.saturating_sub(1) {
        let who = all[k % all.len()];
        let (name, key, val) = tools[k % tools.len()];
        let t = 0.06 + 0.86 * ((k as f64 * 0.6180339887) % 1.0);
        let args = json!({key: val});
        push(&mut v, mark(who, "tool", &tool_label(name, &args), json!({"name": name, "args": args})), f(t));
        k += 1;
    }
    push(&mut v, bar(&arch, "work", "e", "w", ""), f(1.0));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(n: u64, at: u64, a: &str, r: &str, k: &str) -> Value {
        json!({"n": n, "at": at, "a": a, "r": r, "k": k, "run": "s1", "m": "local/x", "p": "local"})
    }

    /// what the owner pushed: a lane of its own below the roles, no run, no model, neither local nor cloud
    #[test]
    fn a_push_is_the_owners() {
        let mut p = ev(2, 2000, "owner", "owner", "send");
        (p["run"], p["m"], p["p"]) = (json!(""), json!("host/github.com/ann/shop main"), json!("host"));
        let v = vec![ev(1, 1000, "sub-1", "coder", "tool"), p, ev(3, 3000, "model", "model server", "tool")];
        for run in [None, Some("s1".to_string())] {
            let m = build(&v, &BuildOpts { run, now_ms: 4000, born_ms: 0 });
            let l: Vec<_> = m.lanes.iter().map(|l| (l.role.as_str(), l.model.as_str(), l.sys, l.cloud, l.marks.len())).collect();
            assert_eq!(l, [("coder", "local/x", false, false, 1), ("owner", "", true, false, 1), ("model server", "local/x", true, false, 1)]);
            assert_eq!(m.runs.len(), 1);
        }
    }
    #[test]
    fn bars_pair_and_boot_closes() {
        let mut b = ev(1, 1000, "sub-1", "coder", "work");
        b["ph"] = json!("b");
        b["id"] = json!("w");
        let t = ev(2, 2000, "sub-1", "coder", "tool");
        let boot = json!({"n": 3, "at": 9000, "k": "boot"});
        let mut b2 = ev(4, 9500, "sub-2", "coder", "work");
        b2["ph"] = json!("b");
        b2["id"] = json!("w2");
        let v = vec![b, t, boot, b2];
        let m = build(&v, &BuildOpts { run: None, now_ms: 12000, born_ms: 9000 });
        // the first bar was left open by the old run: it ends at the old run's last line (2 s), not at the boot
        let s1 = m.spans.iter().find(|s| v[s.ev]["a"] == json!("sub-1")).unwrap();
        assert!((s1.t1 - 1.0).abs() < 1e-6 && !s1.open, "{:?}", s1);
        // the new one is live (now)
        let s2 = m.spans.iter().find(|s| v[s.ev]["a"] == json!("sub-2")).unwrap();
        assert!(s2.open && (s2.t1 - 11.0).abs() < 1e-6);
        assert!(m.live);
        // one after the other: one coder row
        assert_eq!(m.lanes.iter().filter(|l| l.role == "coder").count(), 1);
    }

    /// Its bar was full for hours in which it only waited for its team
    #[test]
    fn waiting_for_the_team_is_no_work() {
        let bar = |n: u64, at: u64, a: &str, ph: &str| {
            let mut e = ev(n, at * 1000, a, if a == "s1" { "architect" } else { "coder" }, "work");
            (e["ph"], e["id"]) = (json!(ph), json!("w"));
            e
        };
        let tool = |n: u64, at: u64| ev(n, at * 1000, "s1", "architect", "tool");
        // it thinks for 10 s, hands out at 10, the coder works from 12 to 100, it looks at the result at 101 and goes on alone until 160
        let v = vec![bar(1, 0, "s1", "b"), tool(2, 10), bar(3, 12, "c1", "b"), bar(4, 100, "c1", "e"), tool(5, 101), bar(6, 160, "s1", "e")];
        let m = build(&v, &BuildOpts { run: None, now_ms: 200_000, born_ms: 0 });
        let l = m.lanes.iter().find(|l| l.role == "architect").unwrap();
        assert_eq!(l.waits, [(12.0, 100.0)]);
        let s = &m.spans[l.spans[0]];
        assert_eq!(l.parts(s, s.t1), [(0.0, 12.0, true), (12.0, 100.0, false), (100.0, 160.0, true)]);
        // the coder's own bar is work from end to end
        let c = m.lanes.iter().find(|l| l.role == "coder").unwrap();
        assert!(c.waits.is_empty() && c.parts(&m.spans[c.spans[0]], 100.0) == [(12.0, 100.0, true)]);
        // it does something of its own every few seconds while the coder works: that is work
        let mut w = v.clone();
        w.splice(4..4, (2..10).map(|i| tool(20 + i, i * 10 + 5)));
        w.sort_by_key(|e| e["at"].as_u64());
        assert!(build(&w, &BuildOpts { run: None, now_ms: 200_000, born_ms: 0 }).lanes.iter().all(|l| l.waits.is_empty()));
        // both still going on: the wait lasts until now, also when now has moved on since the lanes were built
        let m = build(&v[..3], &BuildOpts { run: None, now_ms: 90_000, born_ms: 0 });
        let l = m.lanes.iter().find(|l| l.role == "architect").unwrap();
        let s = &m.spans[l.spans[0]];
        assert!(s.open && l.parts(s, 95.0) == [(0.0, 12.0, true), (12.0, 95.0, false)], "{:?}", l.waits);
    }

    #[test]
    fn copies_get_rows_and_approvals_hide_their_tool_call() {
        let mut v = vec![];
        for (i, a) in ["sub-a", "sub-b", "sub-c"].iter().enumerate() {
            let mut b = ev(i as u64 * 2 + 1, 1000, a, "reader", "work");
            b["ph"] = json!("b");
            b["id"] = json!("w");
            let mut e = ev(i as u64 * 2 + 2, 5000, a, "reader", "work");
            e["ph"] = json!("e");
            e["id"] = json!("w");
            v.push(b);
            v.push(e);
        }
        let mut tool = ev(10, 6000, "sub-d", "coder", "tool");
        tool["d"] = json!({"toolId": "t1"});
        let mut ask = ev(11, 6500, "sub-d", "coder", "ask");
        ask["d"] = json!({"toolId": "t1"});
        v.push(tool);
        v.push(ask);
        let m = build(&v, &BuildOpts { run: None, now_ms: 7000, born_ms: 0 });
        assert_eq!(m.lanes.iter().filter(|l| l.role == "reader").count(), 3);
        assert_eq!(m.marks.len(), 1);
        assert_eq!(m.marks[0].k, Mk::Ask);
    }

    /// a phone gets no more dots than it can show, but every one that stands out, and more of them the closer it looks
    #[test]
    fn a_small_screen_gets_few_marks() {
        let v: Vec<Value> = (0..10_000u64).map(|i| {
            let mut e = ev(i + 1, 1000 + i * 1000, "sub-a", "coder", if i % 1000 == 7 { "deny" } else { "tool" });
            e["d"] = json!({});
            e
        }).collect();
        let m = build(&v, &BuildOpts { run: None, now_ms: 20_000_000, born_ms: 0 });
        let few = |a, b| m.few_marks(&m.lanes[0], a, b);
        let n = |v: &[&Mark], k| v.iter().filter(|m| m.k == k).count();
        let all = few(0.0, 0.0);
        assert_eq!(n(&all, Mk::Deny), 10);
        assert!((150..=170).contains(&n(&all, Mk::Tool)), "{}", n(&all, Mk::Tool));
        // 100 of the 10,000 seconds: every one of them, and as much to both sides
        let near = few(5000.0, 5100.0);
        assert_eq!((n(&near, Mk::Deny), n(&near, Mk::Tool)), (10, 300));
        assert!(near.windows(2).all(|w| w[0].t < w[1].t));
    }

    #[test]
    fn culling_and_bins() {
        let mut v = vec![];
        for i in 0..10_000u64 {
            let mut e = ev(i + 1, 1000 + i * 100, "sub-a", "coder", if i % 97 == 0 { "deny" } else { "tool" });
            e["d"] = json!({});
            v.push(e);
        }
        let m = build(&v, &BuildOpts { run: None, now_ms: 2_000_000, born_ms: 0 });
        let r = m.lane_marks(0, 10.0, 20.0);
        assert_eq!(r.len(), 101);
        let b = m.bins(0, 0.0, m.t_end, 200);
        assert_eq!(b.iter().map(|x| x.0).sum::<u32>(), 10_000);
        assert!(b.iter().any(|x| x.1 == Some(Mk::Deny)));
        assert_eq!(clock(96.0), "01:36.0");
        assert_eq!(clock(7507.0), "2:05:07");
    }
    /// the last line is longer than what is read first, and a crash left half a letter at the end
    #[test]
    fn a_long_last_line_does_not_begin_the_numbers_again() {
        let f = std::env::temp_dir().join(format!("vb-tl-{}.jsonl", rand_hex(4)));
        let mut b = format!("{}\n{}\n", json!({"n": 41}), json!({"n": 42, "x": "y".repeat(60_000)})).into_bytes();
        b.extend([b'{', 0xc3]);
        std::fs::write(&f, b).unwrap();
        assert_eq!(last_n(&f), 42);
        let _ = std::fs::remove_file(&f);
    }
}
