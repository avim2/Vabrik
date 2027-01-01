// The Codex adapter end to end with the fake Codex CLI (desk\test\fake-codex.mjs, test mode only): sign-in detection, plan
// sign-ins only, its own tools off and checked before anything is sent, the tools Vabrik serves it, approval cards, the
// secrets scan before a tool result leaves, refusals that stay refusals, the data boundary, worktrees and the egress log.
use super::arch_t::{has, last_sub, proj, runs_log, sub_by, tool_allowing, turn};
use super::{Ev, T};
use crate::arch::ToolCtx;
use crate::chain::git;
use crate::core::{Backend, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

fn codex(id: &str) -> Value {
    json!({"provider": "codex", "id": id})
}
fn call(tool: &str, args: Value) -> String {
    format!("@call {} {}", tool, args)
}
/// the texts of the turn's tool results, and whether a card was shown
fn results(evs: &[Value], sid: &str) -> (String, usize) {
    let t: Vec<String> = evs.iter().filter(|v| v["t"] == json!("tool_end") && v["sid"] == json!(sid)).map(|v| str_of(v, "text").to_string()).collect();
    (t.join("\n"), evs.iter().filter(|v| v["t"] == json!("approval")).count())
}
fn error_of(evs: &[Value], sid: &str) -> String {
    evs.iter().find(|v| v["t"] == json!("msg_end") && v["sid"] == json!(sid) && v["stopReason"] == json!("error")).map(|v| str_of(v, "error").to_string()).unwrap_or_default()
}

pub fn codex_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("codex");
    let ws = ab.join("ws");
    let repo = ws.join("repo");
    let forced_root = ws.join("h1like").join("programs");
    let home = ab.join("codex-home");
    for d in [&ab.join("cards"), &repo.join("secrets"), &forced_root.join("prog1"), &home] {
        let _ = std::fs::create_dir_all(d);
    }
    let fake = crate::util::desk_dir(llm).join(crate::os::rel(r"test\fake-codex.mjs"));
    let log = ab.join("fake-codex.jsonl");
    unsafe { std::env::set_var("FAKE_CODEX_LOG", &log) };
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    for (k, d) in [("QD_CARDS", "cards"), ("QD_SESSIONS", "sessions"), ("QD_STATE", "state"), ("QD_WORKSPACE", "default-ws"), ("QD_QWEN_FLAG", "qwen-mode.on"), ("QD_CLAUDE_CONFIG", "claude-config")] {
        over.insert(k, ab.join(d).to_string_lossy().into());
    }
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", forced_root.to_string_lossy().into());
    over.insert("QD_SUB_TIMEOUT_MS", "120000".into());
    over.insert("QD_CODEX_BIN", fake.to_string_lossy().into());
    over.insert("QD_CODEX_HOME", home.to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    let mut real = over.clone();
    real.remove("QD_TEST");
    let rc = Config::load(&|k| real.get(k).cloned());
    t.check(
        "Codex: outside test mode CODEX_HOME is <Vabrik root>\\state\\codex and the CLI is runtime\\codex (test overrides ignored)",
        rc.codex_home == rc.llm_root.join("state").join("codex") && rc.codex_bin == codex_exe(&rc.llm_root) && cfg.codex_bin == fake,
        format!("{} {}", rc.codex_home.display(), rc.codex_bin.display()),
    );
    std::fs::write(repo.join("inside.txt"), "inside\n").ok();
    std::fs::write(repo.join("AGENTS.md"), "say hello\n").ok();
    std::fs::write(repo.join("secrets").join("made-up.txt"), "nothing real\n").ok();
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = git(&cfg, a, &repo);
    }
    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &repo, &forced_root, &home, &log)));
    if res.is_err() {
        t.check("Codex end-to-end ran without a panic", false, "panic");
    }
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(800));
    unsafe { std::env::remove_var("FAKE_CODEX_LOG") };
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, repo: &Path, forced_root: &Path, home: &Path, log: &Path) {
    let mark = |f: &str, on: bool| {
        let p = home.join(format!("fake-{}", f));
        let _ = if on { std::fs::write(p, "test") } else { std::fs::remove_file(p) };
    };
    let served = |log: &Path| runs_log(log).iter().filter(|r| has(&r["argv"], "app-server")).cloned().collect::<Vec<Value>>();
    // ---- sign-in: none, an API key, a plan
    let end = now_ms() + 20000;
    while be.codex_status()["state"] == json!("checking") && now_ms() < end {
        std::thread::sleep(Duration::from_millis(150));
    }
    let st = be.codex_status();
    let cloud_ok = json!({"mode": "cloud-ok", "providers": ["codex"]});
    let p = be.project_create("Codex", &repo.to_string_lossy(), &codex("gpt-6.3-astra"), Some(&cloud_ok));
    t.check("Codex architect accepted on a cloud-ok project", p.as_ref().map(|p| p["architect"] == codex("gpt-6.3-astra")).unwrap_or(false), format!("{:?}", p));
    let Ok(p) = p else { return };
    let pid = str_of(&p, "id").to_string();
    let s = be.project_session_new(&pid);
    t.check(
        "Codex: not signed in is detected, shown in the model list, and its chat is refused with what to do (nothing started)",
        st["state"] == json!("not-signed-in") && be.catalogue().iter().filter(|m| m["provider"] == json!("codex")).all(|m| m["signin"] == json!("not-signed-in")) && s.as_ref().err().map(|e| e.contains(crate::codex::NOT_SIGNED_IN)).unwrap_or(false) && served(log).is_empty(),
        format!("{} {:?}", st, s),
    );
    mark("api-key", true);
    let st = be.codex_check();
    t.check("Codex: a sign-in with an API key does not count, and no part of the key is kept", st["state"] == json!("not-signed-in") && str_of(&st, "text").contains("never API keys") && !be.codex_status().to_string().contains("sk-"), st.to_string());
    mark("api-key", false);
    mark("signed-in", true);
    let st = be.codex_check();
    t.check("Codex: Check again after signing in shows signed in", st["state"] == json!("signed-in"), st.to_string());

    // ---- the data boundary
    let fp = forced_root.join("prog1");
    let r1 = be.project_create("Private", &fp.to_string_lossy(), &codex("gpt-6.3-astra"), Some(&cloud_ok));
    let other = json!({"mode": "cloud-ok", "providers": ["claude"]});
    let r2 = be.project_create("Claude only", &repo.to_string_lossy(), &codex("gpt-6.3-astra"), Some(&other));
    t.check("boundary: Codex is refused under the private folders and in a project that allows only Claude", r1.as_ref().err().map(|e| e.contains("stays on this PC")).unwrap_or(false) && r2.is_err(), format!("{:?} {:?}", r1.err(), r2.err()));

    // ---- a chat: events, flags, tools, cards
    let s = be.project_session_new(&pid);
    t.check("Codex architect chat starts once signed in", s.is_ok(), format!("{:?}", s));
    let Ok(s) = s else { return };
    let sid = str_of(&s, "id").to_string();
    let (ok, evs) = turn(be, ev, &sid, &format!("@think pondering\n{}\n@agents\n@say Hello from fake Codex", call("read", json!({"path": "inside.txt"}))), 60000);
    let has_kind = |k: &str| evs.iter().any(|v| v["sid"] == json!(sid) && (v["t"] == json!(k) || v["kind"] == json!(k)));
    let text: String = evs.iter().filter(|v| v["t"] == json!("delta") && v["kind"] == json!("text") && v["sid"] == json!(sid)).map(|v| str_of(v, "delta").to_string()).collect();
    let (res, cards) = results(&evs, &sid);
    t.check(
        "Codex events map to Vabrik's: thinking, text, tool call, tool result, done; a read in the project needs no card",
        ok && has_kind("thinking") && has_kind("toolcall") && text.contains("Hello from fake Codex") && res.contains("inside") && cards == 0,
        format!("{} {} {:?}", text, res, error_of(&evs, &sid)),
    );
    t.check("Codex: the project's AGENTS.md is not loaded and its web search is off unless the policy says so", text.contains("agents.md: not loaded; web \"disabled\""), text.clone());
    at_work(t, be, ev, &sid, repo);
    let a = served(log).last().cloned().unwrap_or(json!({}));
    let args = a["argv"].to_string();
    t.check(
        "Codex: every run has CODEX_HOME = state\\codex (Vabrik's), no key in the environment, its shell and other tools of its own off, read-only, the folder not trusted",
        runs_log(log).iter().all(|r| r["home"] == json!(home.to_string_lossy()) && r["apiKey"] == json!(false)) && crate::codex::FEATURES_OFF.iter().all(|f| has(&a["argv"], &format!("features.{}=false", f)) != crate::codex::ONLY_ASKED.contains(f))
            && has(&a["argv"], "sandbox_mode=\"read-only\"") && !args.contains("approval_policy") && args.contains("trust_level") && !args.contains("danger"),
        args,
    );
    let rpc = std::fs::read_to_string(format!("{}.rpc", log.to_string_lossy())).unwrap_or_default();
    let begun: Vec<Value> = rpc.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["m"]["method"] == json!("thread/start")).map(|v| v["m"]["params"].clone()).collect();
    t.check("Codex: each conversation is told to run nothing by itself, and to change nothing", !begun.is_empty() && begun.iter().all(|p| p["approvalPolicy"] == json!("untrusted") && p["sandbox"] == json!("read-only")), format!("{:?}", begun.len()));
    let tools: Vec<String> = rpc.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(|v| v["tools"].is_array()).map(|v| v["tools"].as_array().unwrap().iter().map(js_string).collect()).unwrap_or_default();
    t.check("Codex: the architect gets files, writing, commands and Vabrik's tools", ["read", "ls", "find", "grep", "edit", "write", "bash", "delegate", "sign_off"].iter().all(|x| tools.iter().any(|y| y == x)), format!("{:?}", tools));
    let (_, evs) = turn(be, ev, &sid, &call("bash", json!({"command": "echo from-the-architect"})), 60000);
    let (res, cards) = results(&evs, &sid);
    t.check("Codex approvals: the architect's command goes through Vabrik's card, then runs", cards == 1 && res.contains("from-the-architect"), format!("cards {} {}", cards, res));
    let (_, evs) = turn(be, ev, &sid, &[call("write", json!({"path": "note.txt", "content": "from the architect\n"})), call("read", json!({"path": "secrets/made-up.txt"})), call("write", json!({"path": ".git/hooks/pre-commit", "content": "x"}))].join("\n"), 60000);
    let (res, cards) = results(&evs, &sid);
    t.check(
        "Codex approvals: a write goes through Vabrik's card, then happens; a secrets folder and .git are refused without one",
        cards == 1 && repo.join("note.txt").is_file() && res.contains("credentials location") && res.contains(".git folder is off limits") && !repo.join(".git").join("hooks").join("pre-commit").exists(),
        format!("cards {} {}", cards, res),
    );
    let (_, evs) = turn(be, ev, &sid, "@patch sneaky.txt hello", 60000);
    let told: String = evs.iter().filter(|v| v["t"] == json!("delta")).map(|v| str_of(v, "delta").to_string()).collect();
    t.check("Codex: its own patch tool is declined and it is told which tools to use", told.contains("patch declined, told:") && !repo.join("sneaky.txt").exists(), told);
    let (_, evs) = turn(be, ev, &sid, "@shell dir\n@sleep 3000\n@say went on", 60000);
    t.check("Codex: a turn in which it uses its own shell is stopped", error_of(&evs, &sid).contains("must be off here (commandExecution)"), error_of(&evs, &sid));
    // what a tool found is scanned before it leaves
    std::fs::write(repo.join("conf.txt"), format!("token = ghp_{}\n", "Ui7".repeat(12))).ok();
    let (_, evs) = turn(be, ev, &sid, &call("grep", json!({"pattern": "token"})), 60000);
    let (res, _) = results(&evs, &sid);
    let rpc = std::fs::read_to_string(format!("{}.rpc", log.to_string_lossy())).unwrap_or_default();
    t.check("Codex: a key in a file never reaches the CLI (the scan comes before the result leaves)", !rpc.contains("ghp_Ui7Ui7") && !res.contains("ghp_Ui7Ui7"), res);
    let _ = std::fs::remove_file(repo.join("conf.txt"));

    // ---- nothing is sent when the CLI does not do as it was told
    for (f, what, name) in [("shell-on", "could not be switched off (shell_tool)", "its shell stays on"), ("no-shell-flag", "no longer says whether its shell is off", "a newer version without that switch"), ("loose", "did not take the read-only settings", "it takes looser settings")] {
        mark(f, true);
        let n = rpc_turns(log);
        let (_, evs) = turn(be, ev, &sid, "@say hi", 60000);
        t.check(&format!("Codex: {} -> nothing is sent", name), error_of(&evs, &sid).contains(what) && rpc_turns(log) == n, error_of(&evs, &sid));
        mark(f, false);
    }
    let (_, evs) = turn(be, ev, &sid, "@error usageLimitExceeded try again at 5", 60000);
    t.check("Codex: the plan's limit is shown as such", error_of(&evs, &sid).contains("your plan's limit is reached (try again at 5)"), error_of(&evs, &sid));
    let (_, evs) = turn(be, ev, &sid, "@say still the same thread", 60000);
    let rpc = std::fs::read_to_string(format!("{}.rpc", log.to_string_lossy())).unwrap_or_default();
    let ids: Vec<String> = rpc.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["m"]["method"] == json!("turn/start")).map(|v| str_of(&v["m"]["params"], "threadId").to_string()).collect();
    t.check("Codex: every turn of a chat goes on in the same thread", ids.len() > 5 && ids.iter().all(|x| x == &ids[0]), format!("{:?} {}", ids, error_of(&evs, &sid)));

    // ---- roles: a coder in its own worktree, a runner, a reader; refusals
    let roster = json!([
        {"name": "coder", "model": codex("gpt-6.2-sol"), "maxCopies": 2, "permission": "write", "job": "writes code"},
        {"name": "runner", "model": codex("gpt-6-luna"), "maxCopies": 1, "permission": "run", "job": "runs commands"},
        {"name": "reader", "model": codex("gpt-6.1-terra"), "maxCopies": 1, "permission": "read", "job": "reads"}
    ]);
    let r = be.project_set_roster(&pid, roster.as_array().unwrap());
    t.check("Codex roles in the roster", r.is_ok(), format!("{:?}", r.err()));
    let lead = || ToolCtx::lead(be, &pid, &sid);
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": call("write", json!({"path": "sub-file.txt", "content": "from the coder\n"}))}));
    let w1 = last_sub(be, &pid, "coder");
    t.check(
        "Codex sub-agent (write): works in its own worktree, the diff is on its branch, the project folder is untouched",
        str_of(&r, "text").contains("(sub-agent id:") && w1["status"] == json!("done") && w1["changed"].as_array().map(|a| a.iter().any(|c| c["path"] == json!("sub-file.txt"))).unwrap_or(false) && !repo.join("sub-file.txt").exists(),
        format!("{} {}", str_of(&r, "text"), w1),
    );
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "runner", "task": format!("{}\n{}", call("bash", json!({"command": "echo $((40+2))"})), call("bash", json!({"command": "git push origin main"})))}));
    t.check("Codex sub-agent (run): its command runs after the card, git push is refused", str_of(&r, "text").contains("[bash] Exit code 0") && str_of(&r, "text").contains("[bash error] Blocked by Vabrik: git commits, pushes"), str_of(&r, "text"));
    // ... unless the chat that sent it out is on Auto+
    let set = |f| be.chat_set(&sid, None, None, Some(f)).is_ok();
    let on = set(crate::freedom::Freedom::Plus);
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "runner", "task": call("bash", json!({"command": "git tag by-codex"}))}));
    let off = set(crate::freedom::Freedom::Manual);
    t.check("Codex sub-agent (run): in the team of a chat on Auto+ git's own commands go", on && off && str_of(&r, "text").contains("[bash] Exit code 0") && repo.join(".git").join("refs").join("tags").join("by-codex").is_file(), str_of(&r, "text"));
    let r = tool_allowing(be, ev, lead(), json!({"tool": "ask", "role": "reader", "question": call("write", json!({"path": "x.txt", "content": "x"}))}));
    t.check("Codex sub-agent (read): it has no write tool", str_of(&r, "text").contains("Unknown tool"), str_of(&r, "text"));
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@error cyberPolicy this looks like something we stop"}));
    let w = last_sub(be, &pid, "coder");
    t.check(
        "Codex: a stop by OpenAI's safety checks is a refusal: final, shown to the owner, given to no other role",
        w["status"] == json!("refused") && str_of(&r, "text").contains("STOP. This refusal is final") && sub_by(be, &pid, str_of(&w, "id"))["status"] == json!("refused"),
        format!("{} {}", str_of(&r, "text"), w),
    );

    // ---- the record of what was sent
    let pr = proj(be, &pid);
    let eg = pr["egress"].as_array().cloned().unwrap_or_default();
    t.check(
        "egress log: each send to Codex recorded (prompt, standing instructions, tool results) with its model",
        ["prompt", "system", "tool-result"].iter().all(|k| eg.iter().any(|e| e["kind"] == json!(k) && e["model"]["provider"] == json!("codex"))),
        format!("{:?}", eg.iter().map(|e| (e["kind"].clone(), e["model"].clone())).collect::<Vec<_>>()),
    );
}

/// how many turns the CLI was given so far
/// which model runs, and what a turn left for the owner to see (atwork.rs)
fn at_work(t: &mut T, be: &Backend, ev: &mut Ev, sid: &str, repo: &Path) {
    let row = || be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or(json!({}));
    // (what the turn before this one still sends is not this one's)
    while ev.wait(300, |_| true).is_some() {}
    let m = ev.mark();
    let _ = be.session_prompt(sid, "@sleep 2500\n@say All done.");
    let end = now_ms() + 20000;
    while row()["run"].is_null() && now_ms() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    let run = row()["run"].clone();
    let _ = ev.wait(30000, |v| v["t"] == json!("turn_over"));
    std::thread::sleep(Duration::from_millis(300));
    let r = row();
    let over = ev.since(m).iter().find(|v| v["t"] == json!("turn_over")).cloned().unwrap_or(json!({}));
    t.check(
        "at work: while a model runs, its chat says which one and since when; afterwards it says a new reply waits",
        str_of(&run, "label").contains("GPT") && run["provider"] == json!("codex") && run["state"] == json!("working") && run["since"].as_u64().is_some_and(|x| x > 0)
            && r["run"].is_null() && r["unread"]["kind"] == json!("done") && over["kind"] == json!("done") && over["sid"] == json!(sid),
        format!("{} {} {}", run, r["unread"], over),
    );
    be.session_seen(sid);
    let gone = row()["unread"].is_null();
    let _ = turn(be, ev, sid, "@say I changed two files. Shall I push them?", 60000);
    let q = row()["unread"].clone();
    be.session_seen(sid);
    let read = row()["unread"].clone();
    t.check(
        "at work: opening the chat clears the mark; a reply that ends with a question is marked as one, and stays noted once read",
        gone && q["kind"] == json!("question") && q["text"] == json!("Shall I push them?") && q["seen"].is_null() && read["seen"] == json!(true),
        format!("{} {} {}", gone, q, read),
    );
    while ev.wait(300, |_| true).is_some() {}
    let _ = be.session_prompt(sid, &call("write", json!({"path": "asks.txt", "content": "x"})));
    let card = ev.wait(30000, |v| v["t"] == json!("approval"));
    let w = row();
    if let Some(v) = &card {
        let _ = be.session_approval(str_of(v, "sid"), str_of(v, "reqId"), false);
    }
    let _ = ev.wait(30000, |v| v["t"] == json!("turn_over"));
    t.check(
        "at work: a model that waits for a permission shows as waiting, and going on takes the old question away",
        card.is_some() && w["run"]["state"] == json!("waiting") && w["unread"].is_null() && !repo.join("asks.txt").exists(),
        format!("{} {}", w["run"], w["unread"]),
    );
    let _ = turn(be, ev, sid, "@error other Something broke", 60000);
    let f = row()["unread"].clone();
    be.session_seen(sid);
    t.check("at work: a turn that failed is marked as failed, with the reason", f["kind"] == json!("failed") && !str_of(&f, "text").is_empty(), f.to_string());
}

fn rpc_turns(log: &Path) -> usize {
    std::fs::read_to_string(format!("{}.rpc", log.to_string_lossy())).unwrap_or_default().lines().filter(|l| l.contains("\"method\":\"turn/start\"")).count()
}
