// Egress view and secrets scan (egress.rs), the scoreboard and test packs (score.rs), fewer model swaps (sched.rs:
// batching, prewarm, a CPU-only card) and resumable long runs (runs.rs: crash and reopen, sleep and wake, keep-awake, the
// morning summary), end to end with the stand-in CLIs (desk\test\fake-claude.mjs, desk\test\fake-agy.mjs) and the test
// kit's fake model (app\test\fake.py) run as three local cards. Test mode: nothing is sent anywhere.
use super::{Ev, T};
use crate::arch::ToolCtx;
use crate::chain::git;
use crate::core::{Backend, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn g(cfg: &Config, dir: &Path, args: &[&str]) -> String {
    git(cfg, args, dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_else(|e| format!("ERR {}", e))
}
fn proj(be: &Backend, pid: &str) -> Value {
    be.project_get(pid).unwrap_or(json!({}))
}
fn sub_by(be: &Backend, pid: &str, id: &str) -> Value {
    proj(be, pid)["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(id)).cloned()).unwrap_or(json!({}))
}
fn last_sub(be: &Backend, pid: &str, role: &str) -> Value {
    proj(be, pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!(role) && s["kind"] != json!("holdout")).cloned()).unwrap_or(json!({}))
}
fn egress(be: &Backend, pid: &str) -> Vec<Value> {
    proj(be, pid)["egress"].as_array().cloned().unwrap_or_default()
}
fn lines_of(f: &Path) -> Vec<Value> {
    std::fs::read_to_string(f).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect()
}
fn prompts_have(fb: &Path, needle: &str) -> bool {
    std::fs::read_to_string(format!("{}.prompts", fb.join("fake-claude.jsonl").display())).unwrap_or_default().contains(needle)
}
/// ... in what a worker was asked: the architect's own messages name the tasks on the board too (abreast.rs)
fn asked(fb: &Path, needle: &str) -> bool {
    let all = std::fs::read_to_string(format!("{}.prompts", fb.join("fake-claude.jsonl").display())).unwrap_or_default();
    all.lines().any(|l| l.contains(needle) && !l.contains("your team has something for you"))
}
fn wait_for(ms: u64, f: impl Fn() -> bool) -> bool {
    let end = now_ms() + ms;
    while now_ms() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    f()
}

#[derive(Clone, Copy, PartialEq)]
enum Ans {
    Allow,
    Deny,
    Always,
}

/// a Vabrik tool call made as a role would; every card (approval or secrets) goes to `on` first
fn call_with(be: &Backend, ev: &mut Ev, ctx: ToolCtx, p: Value, on: impl Fn(&Value) -> Ans) -> (Value, Vec<Value>) {
    let be2 = be.clone();
    let h = std::thread::spawn(move || be2.run_tool_as(&ctx, &p));
    let end = now_ms() + 180000;
    let mut seen = vec![];
    while !h.is_finished() && now_ms() < end {
        if let Some(v) = ev.wait(300, |v| v["t"] == json!("approval")) {
            let a = on(&v);
            seen.push(v.clone());
            let (s, r) = (str_of(&v, "sid").to_string(), str_of(&v, "reqId").to_string());
            match a {
                Ans::Always => {
                    let _ = be.session_approval_always(&s, &r);
                }
                _ => {
                    let _ = be.session_approval(&s, &r, a == Ans::Allow);
                }
            }
        }
    }
    (h.join().unwrap_or(json!({})), seen)
}
/// a role keeps its conversation (keeps.rs): in a chat of its own, so that nothing from above is in it
fn keeps(t: &mut T, be: &Backend, ev: &mut Ev, pid: &str, fb: &Path) {
    let before = proj(be, pid)["roster"].clone();
    let role = |n: &str, cloud: bool| json!({"name": n, "model": if cloud { json!({"provider": "claude", "id": "claude-sonnet-5-5"}) } else { json!({"provider": "local", "id": "model-x"}) }, "maxCopies": 1, "permission": "read", "job": "tells stories"});
    let mut off = role("forgetful", true);
    off["remembers"] = json!(false);
    let (mut plain, mut said) = (role("Storyteller", true), role("judge", true));
    plain["remembers"] = json!(true);
    said["remembers"] = json!(false);
    let r = be.project_set_roster(pid, &[plain, said, off, role("local", false)]);
    let kept: Vec<Value> = r.as_ref().map(|p| p["roster"].as_array().into_iter().flatten().map(|x| x["remembers"].clone()).collect()).unwrap_or_default();
    let words = std::fs::read_to_string(be.cfg.state_dir.join("projects").join(format!("{}.roster.md", pid))).unwrap_or_default();
    t.check(
        "roles: the setting is kept only where it differs from what the name says, and the architect reads who remembers",
        kept == [Value::Null, Value::Null, json!(false), Value::Null] && words.lines().any(|l| l.contains("- Storyteller") && l.contains("; remembers)")) && words.lines().filter(|l| l.contains("; starts fresh each time)")).count() == 2 && words.contains("the owner's own words"),
        format!("{:?} {:?} {}", r.as_ref().err(), kept, words.lines().filter(|l| l.starts_with("- ")).collect::<Vec<_>>().join(" / ")),
    );
    let Ok(s) = be.project_session_new(pid) else {
        t.check("(setup) a chat for the roles that remember", false, "");
        return;
    };
    let sid = str_of(&s, "id").to_string();
    let lead = || ToolCtx::lead(be, pid, &sid);
    let mut go = |role: &str, task: &str, fresh: bool| {
        let (r, _) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": role, "task": task, "fresh": fresh}), |_| Ans::Allow);
        (str_of(&r, "text").to_string(), last_sub(be, pid, role))
    };
    let asked = |needle: &str| lines_of(Path::new(&format!("{}.prompts", fb.join("fake-claude.jsonl").display()))).into_iter().rev().map(|l| str_of(&l, "prompt").to_string()).find(|p| p.contains(needle)).unwrap_or_default();
    let (_, a) = go("Storyteller", "@say the lighthouse story\nFirst round.", false);
    let (_, no) = go("Storyteller", "@refuse\nThe declined round.", false);
    let (tb, b) = go("Storyteller", "@say the penguin story\nThe owner said: more birds. Second round.", false);
    let p = asked("Second round.");
    t.check(
        "roles: the next task has the role's own earlier task and answer in front of it, quoted, and does only the new one",
        p.contains("> @say the lighthouse story") && p.contains("Your answer:\n> ") && p.find("First round.") < p.find("Second round.") && tb.contains("the penguin story") && !tb.contains("the lighthouse story") && a["earlier"] == json!([]) && b["earlier"] == json!([a["id"]]),
        format!("{} | {} | {}", b["earlier"], tb.chars().take(200).collect::<String>(), p.chars().take(300).collect::<String>()),
    );
    t.check("roles: what a role declined is never carried on", no["status"] == json!("refused") && !p.contains("The declined round."), str_of(&no, "status"));
    let (_, c) = go("Storyteller", "@say a fresh one\nThird round.", true);
    t.check("roles: with fresh: true the role starts with an empty head", c["earlier"] == json!([]) && !asked("Third round.").contains("First round."), c["earlier"].to_string());
    let (_, d) = go("Storyteller", "@say the last story\nFourth round.", false);
    let p = asked("Fourth round.");
    t.check("roles: the task after that goes on with the conversation, without the one apart", d["earlier"] == json!([a["id"], b["id"]]) && p.contains("Second round.") && !p.contains("Third round."), d["earlier"].to_string());
    for n in ["judge", "forgetful"] {
        let _ = go(n, &format!("@say one\nOne for {}.", n), false);
        let (_, x) = go(n, &format!("@say two\nTwo for {}.", n), false);
        t.check(&format!("roles: {} starts with an empty head each time", n), x["earlier"] == json!([]) && !asked(&format!("Two for {}.", n)).contains("One for"), x["earlier"].to_string());
    }
    // its page is one conversation, and it is one row
    let open = be.sub_open(str_of(&d, "id")).unwrap_or(json!({}));
    let said: Vec<String> = open["history"].as_array().into_iter().flatten().filter(|m| m["role"] == json!("user")).map(|m| str_of(m, "text").to_string()).collect();
    t.check(
        "roles: the page of the newest task shows the whole conversation, each brief once and without what stood in front of it",
        said.len() == 3 && said[0].contains("First round.") && said[1].contains("Second round.") && said[2].contains("Fourth round.") && said.iter().all(|x| !x.contains("(Vabrik:")),
        format!("{:?}", said.iter().map(|x| x.chars().take(60).collect::<String>()).collect::<Vec<_>>()),
    );
    let rows: Vec<String> = be.list_sessions().iter().find(|r| r["id"] == json!(sid)).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default().iter().filter(|r| r["role"] == json!("Storyteller")).map(|r| str_of(r, "id").to_string()).collect();
    t.check("roles: its tasks are one row in the list; what was apart or declined has its own", rows.len() == 3 && rows.contains(&str_of(&d, "id").to_string()) && !rows.contains(&str_of(&a, "id").to_string()) && !rows.contains(&str_of(&b, "id").to_string()), format!("{:?}", rows));
    // a model on this PC takes it with the message; another model for the role keeps the conversation
    let _ = go("local", "Tell me about boats.", false);
    let (_, l2) = go("local", "And about harbours.", false);
    let open = be.sub_open(str_of(&l2, "id")).unwrap_or(json!({}));
    let said: Vec<String> = open["history"].as_array().into_iter().flatten().filter(|m| m["role"] == json!("user")).map(|m| str_of(m, "text").to_string()).collect();
    t.check("roles: a model on this PC remembers too, and its page shows the briefs alone", l2["status"] == json!("done") && l2["earlier"].as_array().is_some_and(|e| e.len() == 1) && said.len() == 2 && said[1].contains("And about harbours.") && !said[1].contains("boats"), format!("{} {} {:?}", l2["status"], l2["error"], said.iter().map(|x| x.chars().take(80).collect::<String>()).collect::<Vec<_>>()));
    let _ = be.project_set_roster(pid, &[role("Storyteller", true), role("local", true)]);
    let (_, l3) = go("local", "@say ahoy\nNow about sailors.", false);
    let p = asked("Now about sailors.");
    t.check("roles: with another model the role still has its conversation", l3["earlier"].as_array().is_some_and(|e| e.len() == 2) && p.contains("> Tell me about boats.") && p.contains("> And about harbours."), p.chars().take(200).collect::<String>());
    // another chat of the project begins anew
    if let Ok(o) = be.project_session_new(pid) {
        let (_, _) = call_with(be, ev, ToolCtx::lead(be, pid, str_of(&o, "id")), json!({"tool": "delegate", "role": "Storyteller", "task": "@say hi\nIn another chat."}), |_| Ans::Allow);
        t.check("roles: another chat of the project starts anew", last_sub(be, pid, "Storyteller")["earlier"] == json!([]) && !asked("In another chat.").contains("First round."), "");
    }
    let r = be.project_set_roster(pid, before.as_array().map(|a| a.as_slice()).unwrap_or(&[]));
    t.check("(setup) the roles are as they were", r.is_ok(), format!("{:?}", r.err()));
}

/// the same without cards: what the chat was told about secrets meanwhile (level, words)
fn notices_of(be: &Backend, ev: &mut Ev, ctx: ToolCtx, p: Value) -> Vec<(String, String)> {
    let be2 = be.clone();
    let h = std::thread::spawn(move || be2.run_tool_as(&ctx, &p));
    let (end, mut out, mut over) = (now_ms() + 120000, vec![], 0);
    while over < 3 && now_ms() < end {
        over += usize::from(h.is_finished());
        if let Some(v) = ev.wait(300, |v| v["t"] == json!("notice") && str_of(v, "text").contains("Claude has read")) {
            out.push((str_of(&v, "level").to_string(), str_of(&v, "text").to_string()));
        }
    }
    let _ = h.join();
    out
}
fn secrets(cards: &[Value]) -> Vec<Value> {
    cards.iter().filter(|c| c["secrets"] == json!(true)).cloned().collect()
}

fn card(id: &str, py: &Path, script: &Path, port: u16, extra: Value) -> Value {
    let mut c = json!({"id": id, "label": format!("{} (test)", id), "description": "fake model (test)", "kind": "llama-server",
        "server": {"command": py.to_string_lossy(), "args": ["-X", "utf8", script.to_string_lossy()], "env": {"FAKE_PORT": port.to_string()}, "port": port},
        "api": {"modelId": "qwen4", "contextWindow": 65536, "maxTokens": 4096, "reasoning": true, "thinkingLevels": ["off", "low", "high"], "effortDefault": "high"}, "guard": {"budgetChars": 12345}});
    if let Some(o) = extra.as_object() {
        for (k, v) in o {
            if k == "model" {
                c["server"]["model"] = v.clone();
            } else {
                c[k.as_str()] = v.clone();
            }
        }
    }
    c
}

pub fn ext_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let fb = base.join("ext");
    let repo = fb.join("ws").join("repo");
    let ccfg = fb.join("claude-config");
    let ahome = fb.join("agy-home");
    let cards = fb.join("cards");
    for d in [&cards, &repo, &ccfg, &ahome, &fb.join("models")] {
        let _ = std::fs::create_dir_all(d);
    }
    for p in [8131u16, 8132, 8133].map(super::port) {
        if std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{}", p).parse().unwrap(), Duration::from_millis(300)).is_ok() {
            t.check(&format!("port {} free for the swap tests", p), false, "port busy");
            return;
        }
    }
    unsafe {
        std::env::set_var("FAKE_CLAUDE_LOG", fb.join("fake-claude.jsonl"));
        std::env::set_var("FAKE_AGY_HOME", &ahome);
        std::env::set_var("FAKE_AGY_LOG", fb.join("fake-agy.jsonl"));
        std::env::remove_var("FAKE_AGY_NOHOOK");
        std::env::set_var("QD_KEEPAWAKE_TICK_MS", "100");
    }
    // three local stand-in cards: two GPU cards (the second names a 64 MB model file, for the prewarm) and a CPU-only one
    let py = crate::os::python_in(&llm);
    let script = fb.join("fake.py");
    let _ = std::fs::copy(llm.join(crate::os::rel(r"app\test\fake.py")), &script);
    let gguf = fb.join("models").join("fake-64mb.gguf");
    if std::fs::metadata(&gguf).map(|m| m.len()).unwrap_or(0) != 64 << 20 {
        let mut buf = vec![0u8; 64 << 20];
        for (i, b) in buf.iter_mut().enumerate() {
            *b = (i * 31 % 251) as u8;
        }
        let _ = std::fs::write(&gguf, &buf);
    }
    let _ = write_json(&cards.join("model-x.json"), &card("model-x", &py, &script, super::port(8131), json!({})));
    let _ = write_json(&cards.join("model-y.json"), &card("model-y", &py, &script, super::port(8132), json!({"model": gguf.to_string_lossy()})));
    let _ = write_json(&cards.join("cpu-z.json"), &card("cpu-z", &py, &script, super::port(8133), json!({"device": "cpu"})));
    std::fs::write(fb.join("qwen-mode.on"), "test").ok();

    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CARDS", cards.to_string_lossy().into());
    over.insert("QD_SESSIONS", fb.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", fb.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", fb.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", fb.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", fb.join("h1like").to_string_lossy().into());
    over.insert("QD_SUB_TIMEOUT_MS", "120000".into());
    over.insert("QD_SCHED_TIMEOUT_MS", "90000".into());
    over.insert("QD_CLAUDE_BIN", crate::util::desk_dir(&llm).join(crate::os::rel(r"test\fake-claude.mjs")).to_string_lossy().into());
    over.insert("QD_CLAUDE_CONFIG", ccfg.to_string_lossy().into());
    over.insert("QD_AGY_BIN", crate::util::desk_dir(&llm).join(crate::os::rel(r"test\fake-agy.mjs")).to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    // the project folder: a CLAUDE.md the CLI would load, and a .env with a secret (the scan withholds it)
    std::fs::write(repo.join("inside.txt"), "inside\n").ok();
    std::fs::write(repo.join("CLAUDE.md"), "# Project notes\nAlways answer in French.\n").ok();
    std::fs::write(repo.join(".env"), format!("DB_HOST=localhost\nAPI_TOKEN={}{}\n", "q8Vt2LmX9", "rB4nKz7Wp3Ys")).ok();
    g(&cfg, &repo, &["init", "-q", "-b", "main"]);
    g(&cfg, &repo, &["config", "user.name", "Owner Test"]);
    g(&cfg, &repo, &["config", "user.email", "owner@example.invalid"]);
    g(&cfg, &repo, &["add", "-A"]);
    g(&cfg, &repo, &["commit", "-q", "-m", "first"]);
    std::fs::write(ccfg.join("fake-signed-in"), "test").ok();
    std::fs::write(ahome.join("signed-in"), "x").ok();

    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let mut state = (String::new(), String::new());
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| part1(t, &be, &mut ev, &repo, &fb, &mut state)));
    if res.is_err() {
        t.check("egress end-to-end ran without a panic", false, "panic");
    }
    let (pid, crash_sub) = state.clone();
    // ---------------------------------------------------------------- D. the app closes mid-run (crash stand-in)
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(1500));
    let crash_ok = !pid.is_empty() && !crash_sub.is_empty();
    let (be2, rx2) = Shared::new(cfg.clone());
    be2.start_timers();
    let mut ev2 = Ev { rx: rx2, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| part2(t, &be2, &mut ev2, &cfg, llm, &repo, &fb, &pid, &crash_sub, crash_ok)));
    if res.is_err() {
        t.check("scoreboard / swaps / resumable runs end-to-end ran without a panic", false, "panic");
    }
    pids.extend(be2.spawned_pids());
    pids.extend(be2.sched_cpu_pids());
    be2.shutdown();
    std::thread::sleep(Duration::from_millis(1200));
    unsafe {
        std::env::remove_var("FAKE_CLAUDE_LOG");
        std::env::remove_var("FAKE_AGY_HOME");
        std::env::remove_var("FAKE_AGY_LOG");
        std::env::remove_var("QD_KEEPAWAKE_TICK_MS");
        std::env::remove_var("QD_RESUME_SETTLE_MS");
    }
}

fn part1(t: &mut T, be: &Backend, ev: &mut Ev, repo: &Path, fb: &Path, state: &mut (String, String)) {
    let cloud_ok = json!({"mode": "cloud-ok", "providers": ["claude", "gemini"]});
    let p = be.project_create("Egress", &repo.to_string_lossy(), &json!({"provider": "claude", "id": "claude-opus-5-5"}), Some(&cloud_ok));
    let Ok(p) = p else {
        t.check("(setup) egress project", false, format!("{:?}", p));
        return;
    };
    let pid = str_of(&p, "id").to_string();
    let Ok(s) = be.project_session_new(&pid) else {
        t.check("(setup) architect chat", false, "");
        return;
    };
    let sid = str_of(&s, "id").to_string();
    let roster = json!([
        {"name": "coder", "model": {"provider": "claude", "id": "claude-sonnet-5-5"}, "maxCopies": 2, "permission": "write", "job": "writes code"},
        {"name": "gread", "model": {"provider": "gemini", "id": "gemini-4-neon-low"}, "maxCopies": 2, "permission": "read", "job": "reads files"}
    ]);
    let r = be.project_set_roster(&pid, roster.as_array().unwrap());
    t.check("(setup) roster with a Claude writer and a Gemini reader", r.is_ok(), format!("{:?}", r.err()));
    let _ = be.gemini_check();
    let lead = || ToolCtx::lead(be, &pid, &sid);
    let tok1 = format!("ghp_{}", "Q7xK2m9PL4rT8wZb3NcV5yH1jD6fG0sA2eR4");
    let tok2 = format!("AKIA{}", "Q7XK2M9PL4RT8WZB");
    let tok3 = format!("glpat-{}", "x9Qm2Lp7Vt4Rk8Wz3Nb6");

    // ================================================================ A. the secrets scan
    let (r, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": format!("@say hello\nuse this token: {}", tok1)}), |_| Ans::Deny);
    let sc = secrets(&cards);
    let c0 = sc.first().cloned().unwrap_or(json!({}));
    let hit = c0["input"]["hits"].as_array().and_then(|a| a.iter().find(|h| h["rule"] == json!("github-token"))).cloned().unwrap_or(json!({}));
    t.check(
        "egress: a GitHub token in a prompt to Claude stops the send with a secrets card (provider, model, role, the masked match)",
        sc.len() == 1 && c0["tool"] == json!("secrets") && str_of(&c0["input"], "provider") == "Claude" && str_of(&c0["input"], "role") == "coder" && str_of(&hit, "masked").starts_with("ghp_") && !c0.to_string().contains(&tok1),
        format!("{} cards; hit {}", sc.len(), hit),
    );
    let c1 = last_sub(be, &pid, "coder");
    let e = egress(be, &pid).into_iter().rev().find(|e| e["kind"] == json!("prompt")).unwrap_or(json!({}));
    t.check(
        "egress: Keep blocked: nothing reaches the CLI, the turn ends with the reason, the log says blocked",
        !prompts_have(fb, &tok1) && c1["status"] != json!("done") && e["decision"] == json!("blocked") && e["blocked"] == json!(true) && e["hits"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        format!("sub {} {}; entry {} {}", str_of(&c1, "status"), str_of(&r, "text").chars().take(160).collect::<String>(), e["decision"], e["kind"]),
    );
    // Allow once
    let (_, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": format!("@say sent once\nkey {}", tok2)}), |_| Ans::Allow);
    let c2 = last_sub(be, &pid, "coder");
    let e = egress(be, &pid).into_iter().rev().find(|e| e["kind"] == json!("prompt") && e["sub"] == c2["id"]).unwrap_or(json!({}));
    t.check(
        "egress: Allow once sends that turn (an AWS key) and logs allowed-once",
        secrets(&cards).len() == 1 && prompts_have(fb, &tok2) && c2["status"] == json!("done") && e["decision"] == json!("allowed-once"),
        format!("{} cards; {} {}", secrets(&cards).len(), str_of(&c2, "status"), e["decision"]),
    );
    // ... and in this chat the same words are not asked about again; another key is, and another chat asks
    let (_, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": format!("@say sent again\nstill key {}", tok2)}), |_| Ans::Deny);
    let c2b = last_sub(be, &pid, "coder");
    t.check(
        "egress: a yes holds for the same words in the same chat (no second card, also where a role carries them along), and the send is still listed",
        secrets(&cards).is_empty() && c2b["status"] == json!("done") && prompts_have(fb, "sent again") && egress(be, &pid).iter().any(|e| e["sub"] == c2b["id"] && e["kind"] == json!("prompt")),
        format!("{} cards; {} {}", secrets(&cards).len(), str_of(&c2b, "status"), c2b["error"]),
    );
    let (_, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": format!("@say a new one\nkey AKIA{}", "P4LRT8WZBQ7XK2M9")}), |_| Ans::Deny);
    t.check("egress: another key in that chat stops again", secrets(&cards).len() == 1 && secrets(&cards)[0]["input"]["holds"] == json!(true) && !prompts_have(fb, "a new one"), format!("{} cards", secrets(&cards).len()));
    if let Ok(other) = be.project_session_new(&pid) {
        let ctx = ToolCtx::lead(be, &pid, str_of(&other, "id"));
        let (_, cards) = call_with(be, ev, ctx, json!({"tool": "delegate", "role": "coder", "task": format!("@say elsewhere\nkey {}", tok2)}), |_| Ans::Deny);
        t.check("egress: the yes of one chat does not count in another", secrets(&cards).len() == 1 && !prompts_have(fb, "elsewhere"), format!("{} cards", secrets(&cards).len()));
    }
    // what a role's own step showed Claude is told once in a chat, a long random word quietly
    let (f1, f2, f3) = (fb.join("sums.txt"), fb.join("sums2.txt"), fb.join("key.txt"));
    let _ = std::fs::write(&f1, "the word Zk3VxL0pR7mN2kW9yB4cF6hJ1sD5gAq8\n");
    let _ = std::fs::write(&f2, "another Tb8Nw5Yc1Hf6Jg0KsmZ4Qd7Rk2Vx9Lp3\n");
    let _ = std::fs::write(&f3, format!("the token ghp{}R4eA2sG0fD6jH1yV5cN3bZ8wT4rL9mP2kX7Q\n", std::hint::black_box("_"))); // (put together only when it runs: the packer stops at a whole one)
    let read = |f: &Path| json!({"tool": "delegate", "role": "coder", "task": format!("@read {}", f.display())});
    let told: Vec<Vec<(String, String)>> = [&f1, &f2, &f3, &f3].iter().map(|f| notices_of(be, ev, lead(), read(f))).collect();
    let seen = egress(be, &pid).iter().filter(|e| e["decision"] == json!("seen-after-send")).count();
    t.check(
        "egress: what a step of Claude's own showed it is told once in a chat (a long random word quietly, a known kind of key in red), and every one is listed",
        told[0].len() == 1 && told[0][0].0 == "info" && told[1].is_empty() && told[2].len() == 1 && told[2][0].0 == "error" && told[2][0].1.contains("GitHub token") && told[3].is_empty() && seen == 4,
        format!("{:?}; {} listed", told, seen),
    );
    let (_, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@say about it\nit was Zk3VxL0pR7mN2kW9yB4cF6hJ1sD5gAq8"}), |_| Ans::Deny);
    t.check("egress: a random word Claude has seen by itself brings no card afterwards", secrets(&cards).is_empty() && prompts_have(fb, "about it"), format!("{} cards", secrets(&cards).len()));
    // False positive (this project)
    let (_, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": format!("@say fp\nsample {}", tok3)}), |_| Ans::Always);
    let fps = proj(be, &pid)["egressFp"].as_array().cloned().unwrap_or_default();
    let fp_ok = secrets(&cards).len() == 1 && fps.iter().any(|f| f["rule"] == json!("gitlab-token") && !f.to_string().contains(&tok3));
    t.check("egress: False positive marks the match for this project (a fingerprint and the masked text, never the secret) and sends", fp_ok && prompts_have(fb, &tok3), format!("{} cards; {:?}", secrets(&cards).len(), fps));
    let (_, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": format!("@say fp again\nsample {}", tok3)}), |_| Ans::Deny);
    let c3 = last_sub(be, &pid, "coder");
    t.check("egress: the same match again: no card, sent", secrets(&cards).is_empty() && c3["status"] == json!("done"), format!("{} cards {}", secrets(&cards).len(), str_of(&c3, "status")));
    // a secret-looking file in the folder: Claude may not read it
    let (r, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@read .env\n@read inside.txt"}), |_| Ans::Allow);
    let pr = proj(be, &pid);
    let wh = pr["egressWithheld"]["files"].as_array().cloned().unwrap_or_default();
    let w0 = wh.iter().find(|w| w["rel"] == json!(".env")).cloned().unwrap_or(json!({}));
    let txt = str_of(&r, "text");
    t.check(
        "egress: a .env in the role's folder is withheld: Claude's Read of it is denied (the other file reads), the hit is masked",
        secrets(&cards).is_empty() && txt.contains("read denied") && !w0.is_null() && !w0.to_string().contains("rB4nKz7Wp3Ys") && egress(be, &pid).iter().any(|e| e["kind"] == json!("withheld") && e["decision"] == json!("withheld")),
        format!("{} | {}", txt.chars().take(200).collect::<String>(), w0),
    );
    // files of the folder with something like a key inside: code is no key, the rest is asked about once, and the answer stays
    let (odd, odd2, code) = (repo.join("notes-a.txt"), repo.join("notes-b.txt"), repo.join("keys_shim.c"));
    // (a role that writes works in a copy of what is committed)
    let commit = || {
        g(&be.cfg, repo, &["add", "-A"]);
        g(&be.cfg, repo, &["commit", "-q", "-m", "notes"]);
    };
    let keep = |f: &Path, t: &str| {
        let _ = std::fs::write(f, t);
        commit();
    };
    keep(&code, "static void on(int k) {\n    key = SDL_SCANCODE_ESCAPE_12;\n    auth_token = next_token_kind;\n}\nconst char *names[] = {\n    \"key\": \"ui_accept_button\",\n};\n");
    let coder = |say: &str| json!({"tool": "delegate", "role": "coder", "task": say});
    let (r, cards) = call_with(be, ev, lead(), coder("@say code only\n@read keys_shim.c"), |_| Ans::Deny);
    t.check("egress: names and key words in code are no secrets: the file is read, without a card", cards.is_empty() && !str_of(&r, "text").contains("read denied"), format!("{} cards; {}", cards.len(), str_of(&r, "text").chars().take(200).collect::<String>()));
    keep(&odd, "first line\nthe word Hx7Rk2Vx9Lp3Tb8Nw5Yc1Zf6Jg0KsmQ4d\n");
    let from = ev.mark();
    let (r, cards) = call_with(be, ev, lead(), coder("@say about the notes\n@read notes-a.txt\n@read inside.txt"), |_| Ans::Deny);
    let sc = secrets(&cards);
    let q = sc.first().map(crate::rules::card_what).unwrap_or_default();
    let told = lines_of(Path::new(&format!("{}.prompts", fb.join("fake-claude.jsonl").display()))).into_iter().rev().map(|l| str_of(&l, "prompt").to_string()).find(|p| p.contains("about the notes")).unwrap_or_default();
    t.check(
        "egress: a file with something like a key inside is asked about before the turn, by its name; kept back, the work goes on without it, and the model is told",
        sc.len() == 1 && q == "notes-a.txt may hold a secret. May Claude read it?" && str_of(&r, "text").contains("read denied") && told.contains("kept from you") && told.contains("notes-a.txt") && !sc[0].to_string().contains("Hx7Rk2Vx9Lp3Tb8"),
        format!("{} cards; {q} | {} | {}", sc.len(), str_of(&r, "text").chars().take(160).collect::<String>(), told.chars().take(200).collect::<String>()),
    );
    let said = ev.since(from).iter().map(|v| v.to_string()).filter(|v| v.contains("tool_") && v.contains("Vabrik keeps") || v.contains("denied by your permission")).collect::<Vec<_>>().join("\n");
    t.check("egress: the step says in Vabrik's words why the file was not read, not in those of Claude's program", said.contains("Vabrik keeps this file from you, because it may hold a secret") && !said.contains("denied by your permission settings"), said.chars().take(300).collect::<String>());
    let (r, cards) = call_with(be, ev, lead(), coder("@say again\n@read notes-a.txt"), |_| Ans::Allow);
    t.check("egress: what the owner kept back stays back and is not asked about again", cards.is_empty() && str_of(&r, "text").contains("read denied"), format!("{} cards; {}", cards.len(), str_of(&r, "text").chars().take(160).collect::<String>()));
    keep(&odd2, "the word Wq9Tb4Lm7Zx2Vc8Np5Hd3Kf6Rj1Gs0Y\n");
    let (r, cards) = call_with(be, ev, lead(), coder("@say the other notes\n@read notes-b.txt"), |_| Ans::Allow);
    let (r2, cards2) = call_with(be, ev, lead(), coder("@say the other notes again\n@read notes-b.txt"), |_| Ans::Deny);
    t.check(
        "egress: a yes lets the model read the file at once, and holds in this chat",
        secrets(&cards).len() == 1 && cards2.is_empty() && !str_of(&r, "text").contains("read denied") && !str_of(&r2, "text").contains("read denied"),
        format!("{} and {} cards; {} | {}", secrets(&cards).len(), cards2.len(), str_of(&r, "text").chars().take(120).collect::<String>(), str_of(&r2, "text").chars().take(120).collect::<String>()),
    );
    // Auto+ holds nothing back (the friend's team could not read its own code, 28 Dec 2026): neither a card nor a closed file
    let was = be.chat_set(&sid, None, None, Some(crate::freedom::Freedom::Plus));
    keep(&repo.join("notes-c.txt"), "the word Pd5Gs1Kf9Wq3Tb7Lm2Zx8Vc4Np6Hj0R\n");
    let (r, cards) = call_with(be, ev, lead(), coder("@say all of the notes\n@read notes-a.txt\n@read notes-c.txt"), |_| Ans::Deny);
    let gone = proj(be, &pid)["egressWithheld"]["files"].as_array().map_or(0, |a| a.len());
    t.check("egress: on Auto+ no file of the folder is held back, also not one from before", was.is_ok() && cards.is_empty() && gone == 0 && !str_of(&r, "text").contains("read denied"), format!("{:?} {} cards, {gone} held; {}", was.err(), cards.len(), str_of(&r, "text").chars().take(200).collect::<String>()));
    let _ = be.chat_set(&sid, None, None, Some(crate::freedom::Freedom::Manual));
    for f in [&odd, &odd2, &code, &repo.join("notes-c.txt")] {
        let _ = std::fs::remove_file(f);
    }
    commit();
    // instruction files the CLI would load on its own
    let ctx_e = egress(be, &pid).into_iter().rev().find(|e| e["kind"] == json!("cli-context")).unwrap_or(json!({}));
    let flog = lines_of(&fb.join("fake-claude.jsonl"));
    let last = flog.last().cloned().unwrap_or(json!({}));
    let argv: Vec<String> = last["argv"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
    t.check(
        "egress: the project's CLAUDE.md is detected and logged (cli-context, not loaded), and the CLI gets CLAUDE_CODE_DISABLE_CLAUDE_MDS=1 and --setting-sources user",
        ctx_e["decision"] == json!("not-loaded") && ctx_e["files"].to_string().contains("CLAUDE.md") && last["noMds"] == json!(true) && argv.windows(2).any(|w| w[0] == "--setting-sources" && w[1] == "user"),
        format!("{} {} {:?}", ctx_e["decision"], last["noMds"], argv.iter().filter(|a| a.contains("setting")).collect::<Vec<_>>()),
    );
    let (r, _) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@claudemd"}), |_| Ans::Allow);
    let off_text = str_of(&r, "text").to_string();
    let _ = be.project_policy_set(&pid, "cliInstructions", &json!(true));
    let (r, _) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@claudemd"}), |_| Ans::Allow);
    let ctx_e = egress(be, &pid).into_iter().rev().find(|e| e["kind"] == json!("cli-context")).unwrap_or(json!({}));
    t.check(
        "egress: policy \"cloud CLIs may load project instruction files\": off = the CLI does not load CLAUDE.md; on = it does, and the log shows the file with its hash",
        off_text.contains("claudemd: not loaded") && str_of(&r, "text").contains("claudemd: loaded") && ctx_e["decision"] == json!("may-send") && ctx_e["files"].as_array().map(|a| a.iter().any(|f| str_of(f, "sha").len() == 64)).unwrap_or(false),
        format!("off: {} | on: {} | {}", off_text.chars().take(80).collect::<String>(), str_of(&r, "text").chars().take(80).collect::<String>(), ctx_e["decision"]),
    );
    let _ = be.project_policy_set(&pid, "cliInstructions", &json!(false));
    // every entry: time, provider, model, role, size; a file's text is viewable by its hash
    let all = egress(be, &pid);
    let with_file = all.iter().find(|e| e["files"].as_array().map(|a| a.iter().any(|f| str_of(f, "sha").len() == 64)).unwrap_or(false)).cloned().unwrap_or(json!({}));
    let sha = with_file["files"].as_array().and_then(|a| a.iter().find(|f| str_of(f, "sha").len() == 64)).map(|f| str_of(f, "sha").to_string()).unwrap_or_default();
    let ft = be.project_egress_file(&pid, &sha);
    t.check(
        "egress: entries carry time, provider, model, role and size, and a carried file's text is viewable by its SHA-256",
        all.iter().all(|e| e["at"].as_u64().unwrap_or(0) > 0 && !str_of(e, "provider").is_empty() && !str_of(&e["model"], "id").is_empty() && !str_of(e, "role").is_empty() && e["bytes"].is_u64()) && ft.as_ref().map(|v| !str_of(v, "text").is_empty()).unwrap_or(false),
        format!("{} entries; file {} {:?}", all.len(), sha, ft.as_ref().err()),
    );
    // Gemini: the prompt is checked before the CLI starts
    let tok4 = format!("hf_{}", "Ab3dEf6hIj9kLm2nOp5qRs8tUv1wXy4zAb");
    let (_, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "gread", "task": format!("@say gem\ntoken {}", tok4)}), |_| Ans::Deny);
    let gs = last_sub(be, &pid, "gread");
    let ge = egress(be, &pid).into_iter().rev().find(|e| e["provider"] == json!("gemini") && e["kind"] == json!("prompt")).unwrap_or(json!({}));
    t.check(
        "egress (Gemini): a token in a prompt to Gemini stops the send with a card; kept blocked, the CLI never gets it",
        secrets(&cards).len() == 1 && str_of(&secrets(&cards)[0]["input"], "provider") == "Gemini" && gs["status"] != json!("done") && ge["decision"] == json!("blocked") && !std::fs::read_to_string(fb.join("fake-agy.jsonl")).unwrap_or_default().contains(&tok4),
        format!("{} cards; {} {}", secrets(&cards).len(), str_of(&gs, "status"), ge["decision"]),
    );

    // ================================================================ A. the per-provider switch
    let hold = fb.join("never-there.flag");
    let be2 = be.clone();
    let ctx = lead();
    let task = format!("@say long turn\n@hold {}", hold.display());
    let h = std::thread::spawn(move || be2.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": task})));
    let started = wait_for(30000, || prompts_have(fb, "long turn"));
    let t0 = now_ms();
    let sw = be.project_provider_switch(&pid, "claude", true);
    let end = now_ms() + 20000;
    while !h.is_finished() && now_ms() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    let took = now_ms() - t0;
    let fin = h.is_finished();
    if fin {
        let _ = h.join();
    }
    let ls = last_sub(be, &pid, "coder");
    t.check(
        "egress: switching Claude off for the project stops its running turn at once (the sub-agent ends stopped)",
        started && sw.is_ok() && fin && took < 15000 && ls["status"] == json!("stopped"),
        format!("started {} fin {} in {} ms; {} {:?}", started, fin, took, str_of(&ls, "status"), sw.err()),
    );
    let (r, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@say after the switch"}), |_| Ans::Allow);
    let ls = last_sub(be, &pid, "coder");
    t.check(
        "egress: while Claude is off, a new Claude role gets nothing (refused before the CLI starts)",
        cards.is_empty() && ls["status"] != json!("done") && !prompts_have(fb, "after the switch") && (str_of(&r, "text").contains("is stopped") || str_of(&ls, "error").contains("is stopped")),
        format!("{} {} | {}", str_of(&ls, "status"), str_of(&ls, "error"), str_of(&r, "text").chars().take(160).collect::<String>()),
    );
    let _ = be.project_provider_switch(&pid, "claude", false);
    let (_, _) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@say back on"}), |_| Ans::Allow);
    t.check("egress: switched back on, Claude roles work again", last_sub(be, &pid, "coder")["status"] == json!("done") && prompts_have(fb, "back on"), "");
    keeps(t, be, ev, &pid, fb);

    // ================================================================ D. a run the app is closed on (crash stand-in)
    let flag = fb.join("crash-continue.flag");
    let _ = std::fs::remove_file(&flag);
    let be3 = be.clone();
    let ctx = lead();
    let task = format!("@write half.txt half written by the first run\n@hold {}\n@say finished", flag.display());
    let h = std::thread::spawn(move || be3.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": task, "fresh": true})));
    let wrote = wait_for(40000, || {
        let s = last_sub(be, &pid, "coder");
        s["worktree"].is_object() && Path::new(str_of(&s["worktree"], "path")).join("half.txt").is_file() && s["status"] == json!("working")
    });
    let s = last_sub(be, &pid, "coder");
    t.check("(setup) a writer is mid-turn with a half-written file in its worktree", wrote, format!("{}", s));
    // the thread ends when the app closes (the caller shuts this backend down next)
    drop(h);
    *state = (pid, if wrote { str_of(&s, "id").to_string() } else { String::new() });
}

#[allow(clippy::too_many_arguments)]
fn part2(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, llm: &Path, repo: &Path, fb: &Path, pid: &str, crash_sub: &str, crash_ok: bool) {
    // ================================================================ D. resume after the crash
    if crash_ok {
        let s = sub_by(be, pid, crash_sub);
        let wt = PathBuf::from(str_of(&s["worktree"], "path"));
        let branch = str_of(&s["worktree"], "branch").to_string();
        let base = str_of(&s["worktree"], "base").to_string();
        let tip = g(cfg, repo, &["rev-parse", &branch]);
        t.check(
            "resume: the app closed mid-turn: the sub-agent is interrupted and resumable, its half-written work was never committed",
            s["status"] == json!("interrupted") && s["resumable"] == json!(true) && (tip == base || base.is_empty()) && wt.join("half.txt").is_file(),
            format!("{} {} tip {} base {} half {}", str_of(&s, "status"), s["resumable"], tip, base, s["halfWork"]),
        );
        std::fs::write(fb.join("crash-continue.flag"), "go").ok();
        let m = ev.mark();
        let sum = be.runs_resume_on_open();
        let _ = ev.wait(3000, |v| v["t"] == json!("morning"));
        let s2 = sub_by(be, pid, crash_sub);
        let patch = PathBuf::from(str_of(&s2["resume"], "patch"));
        let new_id = || sub_by(be, pid, crash_sub)["resumedAs"].as_str().map(String::from);
        let fin = wait_for(90000, || new_id().map(|n| matches!(str_of(&sub_by(be, pid, &n), "status"), "done" | "failed" | "stopped")).unwrap_or(false));
        let ns = new_id().map(|n| sub_by(be, pid, &n)).unwrap_or(json!({}));
        t.check(
            "resume: on reopen the interrupted task restarts on its own (resume on open is on) from its branch's last commit",
            fin && ns["status"] == json!("done") && str_of(&ns["worktree"], "base") == tip && s2["resumable"] == json!(false) && sum["resumed"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
            format!("fin {} {} base {} tip {} sum {}", fin, str_of(&ns, "status"), str_of(&ns["worktree"], "base"), tip, sum["resumed"]),
        );
        t.check(
            "resume: the half-written work is kept as a patch, never applied: the old worktree is gone, its branch marked discarded, the project folder untouched",
            std::fs::read_to_string(&patch).map(|p| p.contains("half written by the first run")).unwrap_or(false) && !wt.exists() && s2["worktree"]["discarded"] == json!(true) && !repo.join("half.txt").exists() && g(cfg, repo, &["status", "--porcelain"]).is_empty(),
            format!("patch {} exists {}; old wt {}; discarded {}; repo half {}", patch.display(), patch.is_file(), wt.exists(), s2["worktree"]["discarded"], repo.join("half.txt").exists()),
        );
        t.check(
            "resume: a summary \"Since Vabrik was closed\" lists the restarted work",
            ev.since(m).iter().any(|v| v["t"] == json!("morning") && str_of(&v["summary"], "title").contains("closed")),
            "",
        );
    } else {
        t.check("resume: crash test set up", false, "the writer never reached its half-written state");
    }

    // ================================================================ D. power: notification, keep-awake, sleep and wake
    be.runs_start();
    let lg = be.runs_log();
    t.check("power: Vabrik registers for Windows suspend/resume notifications", lg.iter().any(|e| e["ev"] == json!("power-notify") && e["registered"] == json!(true)), format!("{:?}", lg.iter().find(|e| e["ev"] == json!("power-notify"))));
    let _ = be.runs_set("keepAwake", &json!(true));
    be.runs_force_active(true);
    let on = wait_for(5000, || be.runs_log().iter().any(|e| e["ev"] == json!("keep-awake") && e["on"] == json!(true)));
    be.runs_force_active(false);
    let off = wait_for(5000, || be.runs_log().iter().any(|e| e["ev"] == json!("keep-awake") && e["on"] == json!(false)));
    let offe = be.runs_log().into_iter().rev().find(|e| e["ev"] == json!("keep-awake") && e["on"] == json!(false)).unwrap_or(json!({}));
    t.check(
        "keep-awake: on while a run is active (SetThreadExecutionState system-required), off when it ends (Windows returned the flags it held)",
        on && off && (offe["prev"].as_u64() == Some(0x8000_0001) || cfg!(unix)),
        format!("on {} off {} prev {}", on, off, offe["prev"]),
    );
    let _ = be.runs_set("keepAwake", &json!(false));
    let Ok(s) = be.project_session_new(pid) else {
        t.check("(setup) a second architect chat", false, "");
        return;
    };
    let sid = str_of(&s, "id").to_string();
    let lead = || ToolCtx::lead(be, pid, &sid);
    be.power_event("suspend");
    let be2 = be.clone();
    let ctx = lead();
    let h = std::thread::spawn(move || be2.run_tool_as(&ctx, &json!({"tool": "delegate", "role": "coder", "task": "@say after-wake-marker"})));
    std::thread::sleep(Duration::from_millis(2500));
    let parts = (asked(fb, "after-wake-marker"), be.runs_paused(), h.is_finished());
    let held = parts == (false, true, false);
    unsafe { std::env::set_var("QD_RESUME_SETTLE_MS", "200") };
    be.power_event("resume");
    let end = now_ms() + 60000;
    while !h.is_finished() && now_ms() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = h.join();
    let lg = be.runs_log();
    t.check(
        "sleep: while Windows sleeps no sub-agent starts (paused); on wake the run continues and the task finishes",
        held && asked(fb, "after-wake-marker") && last_sub(be, pid, "coder")["status"] == json!("done") && lg.iter().any(|e| e["ev"] == json!("suspend")) && lg.iter().any(|e| e["ev"] == json!("continue")) && !be.runs_paused(),
        format!("prompted, paused, finished: {:?}; paused now {} {}", parts, be.runs_paused(), last_sub(be, pid, "coder")),
    );

    // ================================================================ D. the morning summary; B. a board task's score
    be.runs_presence(false);
    let add = be.run_tool_as(&lead(), &json!({"tool": "board_add", "title": "Morning task", "role": "coder", "done": "the file exists"}));
    let tid = str_of(&add, "text").split_whitespace().nth(1).unwrap_or("").to_string();
    let _ = be.run_tool_as(&lead(), &json!({"tool": "delegate", "role": "coder", "task": "@write morning.txt done overnight", "board_id": tid, "done": "the file exists"}));
    let so = be.run_tool_as(&lead(), &json!({"tool": "sign_off", "summary": "accepted", "tasks": [tid]}));
    let m = ev.mark();
    be.runs_presence(true);
    let _ = ev.wait(3000, |v| v["t"] == json!("morning"));
    let mo = ev.since(m).iter().find(|v| v["t"] == json!("morning")).cloned().unwrap_or(json!({}));
    t.check(
        "morning summary: after the owner was away, done / waiting for you / failed, with a link to the task",
        mo["summary"]["done"].as_array().map(|a| a.iter().any(|d| d["task"] == json!(tid) && d["pid"] == json!(pid))).unwrap_or(false) && mo["summary"]["waiting"].is_array() && mo["summary"]["failed"].is_array(),
        format!("{} | {}", str_of(&so, "text").chars().take(120).collect::<String>(), mo),
    );
    let recs = be.score_records();
    let r0 = recs.iter().find(|r| r["task"] == json!(tid) && r["source"] == json!("task")).cloned().unwrap_or(json!({}));
    t.check(
        "scoreboard: a signed-off task records model, provider, role, kind, tests, hidden checks, verdict, acceptance, time and tokens",
        r0["model"]["id"] == json!("claude-sonnet-5-5") && r0["provider"] == json!("claude") && r0["role"] == json!("coder") && !str_of(&r0, "kind").is_empty() && r0["accepted"] == json!(true) && r0["pass"] == json!(true)
            && ["tests", "holdout", "verdict"].iter().all(|k| r0[*k].is_string()) && r0.get("ms").is_some() && r0.get("tokens").is_some(),
        r0.to_string(),
    );

    // ================================================================ B. a test pack
    let pack = crate::util::desk_dir(&llm).join(crate::os::rel(r"testpacks\example"));
    let tasks = crate::score::read_pack(&pack);
    t.check("test pack: the shipped example pack has three tasks (TASK.md + check.cmd)", tasks.as_ref().map(|v| v.len() == 3).unwrap_or(false), format!("{:?}", tasks.as_ref().err()));
    if let Ok(tasks) = tasks {
        let r = be.testpack_run(pid, &pack.to_string_lossy(), "tp-selftest", tasks);
        let v = r.clone().unwrap_or(json!({}));
        let recs = be.score_records();
        let tp: Vec<&Value> = recs.iter().filter(|r| r["source"] == json!("test-pack") && r["run"] == json!("tp-selftest")).collect();
        t.check(
            "test pack: the roster ran the pack; each task's check.cmd decided pass/fail and the results are on the scoreboard and in results.json",
            v["total"] == json!(3) && v["passed"] == json!(3) && tp.len() == 3 && tp.iter().all(|r| r["pass"] == json!(true) && r["model"]["id"] == json!("claude-sonnet-5-5")) && PathBuf::from(str_of(&v, "folder")).join("results.json").is_file(),
            format!("{:?} {}", r.err(), v["results"].as_array().map(|a| a.iter().map(|x| format!("{} {} {}", x["title"], x["pass"], x["check"]["output"])).collect::<Vec<_>>().join(" | ")).unwrap_or_default()),
        );
        t.check(
            "test pack: the scratch project and its worktrees are removed; the pack folder is untouched",
            !be.projects_list().iter().any(|p| str_of(p, "name").contains("tp-selftest")) && !pack.join("01-sum").join("answer.txt").exists() && std::fs::read_to_string(pack.join("02-typo").join("greet.txt")).map(|s| s.contains("Helo world")).unwrap_or(false),
            "",
        );
    }
    let recs = be.score_records();
    let cat = be.catalogue();
    let rk = crate::score::rank(&recs, "code", None, &cat);
    let top = rk.first().cloned().unwrap_or(json!({}));
    let prior = rk.iter().find(|m| m["basis"] == json!("prior")).cloned().unwrap_or(json!({}));
    t.check(
        "suggestions: models ranked for code work: measured first (pass rate, sample count, confidence, typical time), unmeasured ones labelled \"prior, not measured\"",
        str_of(&top, "key") == "claude/claude-sonnet-5-5" && top["basis"] == json!("measured") && top["n"].as_u64().unwrap_or(0) >= 3 && !str_of(&top, "confidence").is_empty() && top["medianMs"].is_number() && str_of(&prior, "note") == "prior, not measured",
        format!("top {} | prior {}", top, prior),
    );
    t.check(
        "suggestions: a role's kind is inferred from its name, job or contract",
        crate::score::role_kind(&json!({"name": "judge", "job": "reviews diffs"}), None) == "review" && crate::score::role_kind(&json!({"name": "coder", "permission": "write"}), None) == "code",
        "",
    );

    // ================================================================ C. fewer model swaps
    let (order, swaps) = crate::sched::simulate("model-x", &["model-y", "model-x", "model-y", "model-x"], true);
    let (_, swaps0) = crate::sched::simulate("model-x", &["model-y", "model-x", "model-y", "model-x"], false);
    t.check("batching (model): x running, queue y x y x: batched = x x y y with 1 swap, first-come = 4 swaps", order == ["model-x", "model-x", "model-y", "model-y"] && swaps == 1 && swaps0 == 4, format!("{:?} {} {}", order, swaps, swaps0));
    // chosen by hand and wanted by a chat in the same moment
    for (a, b) in [("model-x", "model-x"), ("model-x", "model-y"), ("model-y", "model-x")] {
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let l: Vec<_> = [a, b].map(|m| {
            let (be, gate) = (be.clone(), gate.clone());
            std::thread::spawn(move || {
                gate.wait();
                be.start_model(m).map(|v| v["cardId"].clone())
            })
        }).into_iter().map(|h| h.join().unwrap_or(Err("panic".into()))).collect();
        let good = l.iter().filter(|r| r.is_ok()).count();
        let one = be.lock().model.card_id.clone().unwrap_or_default();
        let up = [8131u16, 8132].map(super::port);
        let _ = wait_for(15000, || be.model_view()["phase"] == json!("ready"));
        let open = up.iter().filter(|p| std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{}", p).parse().unwrap(), Duration::from_millis(300)).is_ok()).count();
        t.check(
            &format!("two starts at once ({} and {}): one server, and the same model asked for twice is no mistake", a, b),
            open == 1 && if a == b { good == 2 } else { good == 1 && l.iter().any(|r| r == &Ok(json!(one))) && l.iter().any(|r| r.as_ref().is_err_and(|e| e.contains("already running"))) },
            format!("{:?} {} open {} {}", l, one, open, be.model_view()["phase"]),
        );
        be.stop_model();
        let _ = wait_for(10000, || { let c = be.lock(); !c.running() && c.model.pid.is_none() });
    }
    let l1 = be.sched_acquire("model-x", "ext-1");
    t.check("(setup) the first local stand-in card runs", l1.is_ok(), format!("{:?}", l1.as_ref().err()));
    let b1 = be.clone();
    let hy = std::thread::spawn(move || {
        let l = b1.sched_acquire("model-y", "ext-y");
        std::thread::sleep(Duration::from_millis(300));
        l.is_ok()
    });
    std::thread::sleep(Duration::from_millis(400));
    let b2 = be.clone();
    let hx = std::thread::spawn(move || {
        let l = b2.sched_acquire("model-x", "ext-x2");
        std::thread::sleep(Duration::from_millis(300));
        l.is_ok()
    });
    let got_x = wait_for(10000, || be.sched_log().iter().any(|e| e["ev"] == json!("grant") && e["who"] == json!("ext-x2")));
    drop(l1);
    let x_ok = hx.join().unwrap_or(false);
    let y_ok = hy.join().unwrap_or(false);
    let lg = be.sched_log();
    let gx = lg.iter().position(|e| e["ev"] == json!("grant") && e["who"] == json!("ext-x2"));
    let sy = lg.iter().position(|e| e["ev"] == json!("start") && e["card"] == json!("model-y"));
    t.check(
        "batching: a later request for the running model goes before an older one for another model (one swap saved), and is logged batched",
        got_x && x_ok && y_ok && gx.is_some() && sy.is_some() && gx < sy && lg.iter().any(|e| e["who"] == json!("ext-x2") && e["batched"] == json!(true)),
        format!("grant x2 at {:?}, start y at {:?}", gx, sy),
    );
    let pw = wait_for(15000, || be.sched_log().iter().any(|e| e["ev"] == json!("prewarm") && e["card"] == json!("model-y")));
    let pe = be.sched_log().into_iter().find(|e| e["ev"] == json!("prewarm") && e["card"] == json!("model-y")).unwrap_or(json!({}));
    let measured = pe["bytes"].as_u64() == Some(64 << 20) && pe["ms"].is_u64() && pe["skipped"].is_null();
    t.check(
        "prewarm: while the running model worked, the next model's file was read into the OS file cache (measured: bytes, ms, MB/s) or skipped with the reason",
        pw && (measured || pe["skipped"].as_str().map(|s| s.contains("free RAM")).unwrap_or(false)),
        format!("{}", pe),
    );
    if measured {
        println!("  prewarm (64 MB stand-in): {} ms, {:.0} MB/s", pe["ms"], pe["mbps"].as_f64().unwrap_or(0.0));
    }
    unsafe { std::env::set_var("QD_PREWARM_RESERVE_MB", "999999999") };
    let sk = be.prewarm_now("model-y");
    unsafe { std::env::remove_var("QD_PREWARM_RESERVE_MB") };
    t.check("prewarm: with too little free RAM it reads nothing and says why", sk["skipped"].as_str().map(|s| s.contains("not enough free RAM")).unwrap_or(false) && sk["ms"].is_null(), sk.to_string());
    // a CPU-only card: its own server, granted beside the running GPU model with no swap
    let running_before = be.model_view()["cardId"].clone();
    let starts_before = be.sched_log().iter().filter(|e| e["ev"] == json!("start")).count();
    let lc = be.sched_acquire("cpu-z", "ext-cpu");
    let lg = be.sched_log();
    t.check(
        "CPU card: a CPU-only local card (device \"cpu\") runs beside the GPU model: granted with no swap, the GPU model untouched",
        lc.is_ok() && lg.iter().any(|e| e["ev"] == json!("cpu-start") && e["card"] == json!("cpu-z")) && lg.iter().any(|e| e["ev"] == json!("grant") && e["who"] == json!("ext-cpu") && e["cpu"] == json!(true))
            && be.model_view()["cardId"] == running_before && lg.iter().filter(|e| e["ev"] == json!("start")).count() == starts_before && !be.sched_cpu_pids().is_empty(),
        format!("{:?} running {} -> {}", lc.as_ref().err(), running_before, be.model_view()["cardId"]),
    );
    // chats without a model of their own go on with the one on the graphics card, and each thinks as long as its own card says
    let to = str_of(&read_json(&cfg.gen_agent_dir.join("models.json")).unwrap_or(Value::Null)["providers"]["local"], "baseUrl").to_string();
    let up = be.card_json(running_before.as_str().unwrap_or("")).unwrap_or(Value::Null);
    let small = be.card_json("cpu-z").map(|mut c| { c["guard"]["budgetChars"] = json!(12000); c }).unwrap_or(Value::Null);
    let budget = |c: &Value| be.pi_command(&cfg.root.to_string_lossy(), None, None, &Default::default(), Some(c)).get_envs().find(|(k, _)| *k == "QD_BUDGET_CHARS").and_then(|(_, v)| v).map(|v| v.to_string_lossy().into_owned());
    t.check(
        "CPU card: started beside the GPU model it does not take over that one's chats: their address stays, and each has its own card's limit for thinking",
        !up["server"]["port"].is_null() && to == format!("http://127.0.0.1:{}/v1", up["server"]["port"]) && budget(&small).as_deref() == Some("12000") && budget(&up) == up["guard"]["budgetChars"].as_u64().map(|n| n.to_string()),
        format!("{} with {} up; {:?} {:?}", to, running_before, budget(&small), budget(&up)),
    );
    // while it answers, another model gets the graphics card; loading it by hand changes nothing there; it is stopped only when it is idle
    let other = if running_before == json!("model-x") { "model-y" } else { "model-x" };
    let t0 = std::time::Instant::now();
    let lx = be.sched_acquire(other, "ext-beside");
    let beside = lx.is_ok() && be.model_view()["cardId"] == json!(other) && t0.elapsed().as_secs() < 30;
    drop(lx);
    let pid = be.sched_cpu_pids();
    let by_hand = be.start_model("cpu-z");
    let (one, up_now) = (be.sched_cpu_pids(), be.model_view()["cardId"].clone());
    let same = by_hand.is_ok() && one == pid && up_now == json!(other);
    let busy = be.cpu_stop("cpu-z");
    drop(lc);
    let idle = be.cpu_stop("cpu-z");
    t.check(
        "CPU card: while it answers another model still gets the graphics card; loaded by hand it keeps its one server; it stops when it is idle, not before",
        beside && same && busy.is_err() && idle.is_ok() && be.sched_cpu_pids().is_empty() && be.cpu_up().is_empty() && be.model_view()["cardId"] == json!(other),
        format!("beside {} same {} ({:?} {:?} {}) {:?} {:?} {:?}", beside, same, pid, one, up_now, by_hand.err(), busy, idle),
    );
}
