// Architect + dispatcher (escalations Vabrik forces, sign-off), review verdicts, and the Claude adapter, end to end with
// the fake Claude Code CLI (desk\test\fake-claude.mjs, test mode only): sign-in detection, event mapping, the CLI flags
// per role, CLAUDE_CONFIG_DIR, approvals, the data boundary, the egress log, and records from before the architect slot.
use super::{Ev, T};
use crate::arch::ToolCtx;
use crate::chain::git;
use crate::core::{Backend, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const OLD_PID: &str = "p0123456789ab";

fn g(cfg: &Config, dir: &Path, args: &[&str]) {
    let _ = git(cfg, args, dir);
}

/// prompt and wait for the turn to settle; writes, edits and commands are allowed (every card is counted)
pub(super) fn turn(be: &Backend, ev: &mut Ev, sid: &str, text: &str, ms: u64) -> (bool, Vec<Value>) {
    turn_with(be, ev, sid, text, &[], ms)
}
/// ... with files (attach.rs)
pub(super) fn turn_with(be: &Backend, ev: &mut Ev, sid: &str, text: &str, files: &[String], ms: u64) -> (bool, Vec<Value>) {
    let m = ev.mark();
    if let Err(e) = be.session_prompt_with(sid, text, files) {
        println!("  (prompt refused: {})", e);
        return (false, vec![]);
    }
    let mut ok = false;
    let end = now_ms() + ms;
    while now_ms() < end {
        let Some(v) = ev.wait(end.saturating_sub(now_ms()), |v| (v["t"] == json!("working") && v["sid"] == json!(sid) && v["on"] == json!(false)) || v["t"] == json!("approval")) else { break };
        if v["t"] == json!("approval") {
            // (a file that may hold a secret stays back: egress.rs, folder_ask)
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), v["input"]["kind"] != json!(crate::egress::FOLDER));
            continue;
        }
        ok = true;
        break;
    }
    std::thread::sleep(Duration::from_millis(500));
    (ok, ev.since(m).to_vec())
}

/// a Vabrik tool call made directly (as a role would), allowing every card meanwhile
pub(super) fn tool_allowing(be: &Backend, ev: &mut Ev, ctx: ToolCtx, p: Value) -> Value {
    let be2 = be.clone();
    let h = std::thread::spawn(move || be2.run_tool_as(&ctx, &p));
    let end = now_ms() + 120000;
    while !h.is_finished() && now_ms() < end {
        if let Some(v) = ev.wait(300, |v| v["t"] == json!("approval")) {
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), true);
        }
    }
    h.join().unwrap_or(json!({}))
}

pub(super) fn proj(be: &Backend, pid: &str) -> Value {
    be.project_get(pid).unwrap_or(json!({}))
}
pub(super) fn sub_by(be: &Backend, pid: &str, id: &str) -> Value {
    proj(be, pid)["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(id)).cloned()).unwrap_or(json!({}))
}
pub(super) fn last_sub(be: &Backend, pid: &str, role: &str) -> Value {
    proj(be, pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!(role)).cloned()).unwrap_or(json!({}))
}
pub(super) fn runs_log(f: &Path) -> Vec<Value> {
    std::fs::read_to_string(f).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect()
}
fn after(argv: &Value, flag: &str) -> String {
    let a: Vec<String> = argv.as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
    a.iter().position(|s| s == flag).and_then(|i| a.get(i + 1)).cloned().unwrap_or_default()
}
pub(super) fn has(argv: &Value, s: &str) -> bool {
    argv.as_array().map(|a| a.iter().any(|x| x == &json!(s))).unwrap_or(false)
}
fn claude(id: &str) -> Value {
    json!({"provider": "claude", "id": id})
}

pub fn arch_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("arch");
    let ws = ab.join("ws");
    let repo = ws.join("repo");
    let forced_root = ws.join("h1like").join("programs");
    let ccfg = ab.join("claude-config");
    for d in [&ab.join("cards"), &repo, &forced_root.join("prog1"), &ab.join("state").join("projects"), &ccfg] {
        let _ = std::fs::create_dir_all(d);
    }
    let fake = crate::util::desk_dir(&llm).join(crate::os::rel(r"test\fake-claude.mjs"));
    let log = ab.join("fake-claude.jsonl");
    // the fake logs every run here (the app passes the name through its clean environment)
    unsafe { std::env::set_var("FAKE_CLAUDE_LOG", &log) };
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CARDS", ab.join("cards").to_string_lossy().into());
    over.insert("QD_SESSIONS", ab.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", ab.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", ab.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", ab.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", forced_root.to_string_lossy().into());
    over.insert("QD_SUB_TIMEOUT_MS", "120000".into());
    over.insert("QD_CLAUDE_BIN", fake.to_string_lossy().into());
    over.insert("QD_CLAUDE_CONFIG", ccfg.to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());

    // CLAUDE_CONFIG_DIR outside test mode: always <Vabrik root>\state\claude, whatever the environment says
    let mut real = over.clone();
    real.remove("QD_TEST");
    let rc = Config::load(&|k| real.get(k).cloned());
    t.check(
        "Claude: outside test mode CLAUDE_CONFIG_DIR is <Vabrik root>\\state\\claude and the CLI is runtime\\claude (test overrides ignored)",
        rc.claude_config == rc.llm_root.join("state").join("claude") && rc.claude_bin == claude_exe(&rc.llm_root) && cfg.claude_bin == fake,
        format!("{} {}", rc.claude_config.display(), rc.claude_bin.display()),
    );
    // Claude Code was updated under an open window on 25 Dec 2026: npm put the program into another folder, and every new
    // Claude session said "not installed" until a restart
    let mvr = ab.join("moved");
    let mut mc = Config::load(&|k| real.get(k).cloned());
    mc.llm_root = mvr.clone();
    let pk = mvr.join(crate::os::rel(r"runtime\claude\node_modules\@anthropic-ai"));
    let (a, b) = (pk.join("claude-code/node_modules/@anthropic-ai").join(crate::util::CLAUDE_FILE), pk.join(crate::util::CLAUDE_FILE));
    let put = |f: &Path| std::fs::create_dir_all(f.parent().unwrap()).and_then(|_| std::fs::copy(crate::os::SOME, f)).is_ok();
    let first = put(&a) && mc.claude_now() == a;
    let moved = put(&b) && std::fs::remove_file(&a).is_ok() && mc.claude_now() == b;
    t.check(
        "Claude: an update that puts the CLI into another folder is followed by a window that is already open",
        first && moved && crate::claude::check_status(&mc, "")["state"] != json!("missing"),
        format!("first {first} moved {moved} {}", mc.claude_now().display()),
    );

    // a git repo, and a project record from before the architect slot
    std::fs::write(repo.join("inside.txt"), "inside\n").ok();
    g(&cfg, &repo, &["init", "-q", "-b", "main"]);
    g(&cfg, &repo, &["config", "user.name", "Owner Test"]);
    g(&cfg, &repo, &["config", "user.email", "owner@example.invalid"]);
    g(&cfg, &repo, &["add", "-A"]);
    g(&cfg, &repo, &["commit", "-q", "-m", "first"]);
    let old = json!({"id": OLD_PID, "name": "Old project", "folder": repo.to_string_lossy(), "orchestrator": {"provider": "local", "id": "model-x"}, "thinking": "high",
        "boundary": {"mode": "local-only", "providers": []}, "roster": [], "sessions": [], "subs": [], "refused": [], "files": [], "created": 1, "updated": 1});
    let _ = write_json(&ab.join("state").join("projects").join(format!("{}.json", OLD_PID)), &old);

    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &repo, &forced_root, &ccfg, &log)));
    if res.is_err() {
        t.check("architect / Claude end-to-end ran without a panic", false, "panic");
    }
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(800));
    unsafe { std::env::remove_var("FAKE_CLAUDE_LOG") };
}

#[allow(clippy::too_many_arguments)]
fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, repo: &Path, forced_root: &Path, ccfg: &Path, log: &Path) {
    // ---- old records migrate: their orchestrator is the architect, with no dispatcher
    let op = proj(be, OLD_PID);
    let disk = read_json(&cfg.state_dir.join("projects").join(format!("{}.json", OLD_PID))).unwrap_or(json!({}));
    t.check(
        "migration: an old project's orchestrator becomes its architect, with no dispatcher (saved)",
        op["architect"] == json!({"provider": "local", "id": "model-x"}) && op["dispatcher"].is_null() && op.get("orchestrator").is_none() && disk["architect"]["id"] == json!("model-x") && disk.get("orchestrator").is_none(),
        format!("{} / {}", op, disk),
    );
    let ctx = ToolCtx::lead(be, OLD_PID, "s-old");
    t.check("migration: an old project's architect still orchestrates directly (delegate, fan_out, ask)", ctx.role == "orchestrator", ctx.role.clone());
    let _ = be.project_delete(OLD_PID);

    // ---- not signed in: detected, shown, and no Claude child starts
    let end = now_ms() + 20000;
    while be.claude_status()["state"] == json!("checking") && now_ms() < end {
        std::thread::sleep(Duration::from_millis(150));
    }
    let st = be.claude_status();
    let cat = be.catalogue();
    let cc: Vec<&Value> = cat.iter().filter(|m| m["provider"] == json!("claude")).collect();
    t.check(
        "Claude: not signed in is detected (auth status) and shown in the model list",
        st["state"] == json!("not-signed-in") && str_of(&st, "text") == crate::claude::NOT_SIGNED_IN && cc.len() == crate::claude::MODELS.len() && cc.iter().all(|m| m["enabled"] == json!(true) && m["signin"] == json!("not-signed-in")),
        format!("{} {:?}", st, cc.first()),
    );
    let runs = runs_log(log);
    t.check(
        "Claude: the sign-in check ran with CLAUDE_CONFIG_DIR = Vabrik's config folder, no API key in the environment",
        runs.iter().any(|r| r["argv"] == json!(["auth", "status", "--json"]) && r["configDir"] == json!(ccfg.to_string_lossy()) && r["apiKey"] == json!(false)),
        format!("{:?}", runs),
    );
    let cloud_ok = json!({"mode": "cloud-ok", "providers": ["claude"]});
    let p = be.project_create("Cloud", &repo.to_string_lossy(), &claude("claude-opus-5-5"), Some(&cloud_ok));
    t.check("Claude architect accepted on a cloud-ok project", p.as_ref().map(|p| p["architect"] == claude("claude-opus-5-5") && p["cloudRoles"] == json!(true)).unwrap_or(false), format!("{:?}", p));
    let Ok(p) = p else { return };
    let pid = str_of(&p, "id").to_string();
    let n0 = runs_log(log).iter().filter(|r| has(&r["argv"], "-p")).count();
    let s = be.project_session_new(&pid);
    t.check(
        "Claude: a Claude architect chat is refused with \"not signed in on this PC\" (nothing sent)",
        s.as_ref().err().map(|e| e.contains(crate::claude::NOT_SIGNED_IN)).unwrap_or(false) && runs_log(log).iter().filter(|r| has(&r["argv"], "-p")).count() == n0,
        format!("{:?}", s),
    );

    // ---- the data boundary: a project under the private folders list refuses Claude
    let fp = forced_root.join("prog1");
    let r1 = be.project_create("Private", &fp.to_string_lossy(), &claude("claude-opus-5-5"), Some(&cloud_ok));
    let r2 = be.project_create("Private", &fp.to_string_lossy(), &claude("claude-opus-5-5"), None);
    let lp = be.project_create("Private", &fp.to_string_lossy(), &json!({"provider": "local", "id": "model-x"}), None);
    let lp_id = lp.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    // (no local card in this test: the record is made directly)
    let r3 = be.project_add_role(&lp_id, &json!({"name": "Thinker", "model": claude("claude-haiku-5-5"), "maxCopies": 1, "permission": "read"}));
    let r4 = be.project_update(&lp_id, &json!({"dispatcher": claude("claude-haiku-5-5")}));
    t.check(
        "boundary: a project under the private folders list refuses Claude (architect, role, dispatcher)",
        r1.as_ref().err().map(|e| e.contains("stays on this PC")).unwrap_or(false) && r2.as_ref().err().map(|e| e.contains("stays on this PC")).unwrap_or(false) && (lp.is_err() || (r3.as_ref().err().map(|e| e.contains("stays on this PC")).unwrap_or(false) && r4.as_ref().err().map(|e| e.contains("stays on this PC")).unwrap_or(false))),
        format!("{:?} {:?} {:?} {:?} {:?}", r1.err(), r2.err(), lp.as_ref().err(), r3.err(), r4.err()),
    );
    if !lp_id.is_empty() {
        let _ = be.project_delete(&lp_id);
    }

    // ---- sign in (the fake's marker file), check again
    std::fs::write(ccfg.join("fake-signed-in"), "test").ok();
    let st = be.claude_check();
    t.check("Claude: Check again after signing in shows signed in", st["state"] == json!("signed-in") && be.catalogue().iter().filter(|m| m["provider"] == json!("claude")).all(|m| m["signin"] == json!("signed-in")), st.to_string());

    // ---- a Claude architect chat: events, egress, flags, approvals
    let s = be.project_session_new(&pid);
    t.check("Claude architect chat starts once signed in", s.is_ok(), format!("{:?}", s));
    let Ok(s) = s else { return };
    let sid = str_of(&s, "id").to_string();
    let (ok, evs) = turn(be, ev, &sid, "@think pondering the plan\n@read inside.txt\n@say Hello from fake Claude", 60000);
    let kinds: Vec<String> = evs.iter().filter(|v| v["sid"] == json!(sid)).map(|v| format!("{}{}", str_of(v, "t"), v["kind"].as_str().map(|k| format!(":{}", k)).unwrap_or_default())).collect();
    let text: String = evs.iter().filter(|v| v["t"] == json!("delta") && v["kind"] == json!("text") && v["sid"] == json!(sid)).map(|v| str_of(v, "delta").to_string()).collect();
    let tool_end = evs.iter().find(|v| v["t"] == json!("tool_end") && v["sid"] == json!(sid) && v["name"] == json!("read")).cloned().unwrap_or(json!({}));
    t.check(
        "Claude events map to Vabrik's: thinking, text, tool call, tool result, done",
        ok && kinds.contains(&"delta:thinking".to_string()) && text.contains("Hello from fake Claude") && kinds.contains(&"toolcall".to_string()) && kinds.contains(&"tool_start".to_string()) && str_of(&tool_end, "text").contains("inside") && kinds.contains(&"msg_end".to_string()) && kinds.last().map(|k| k == "working").unwrap_or(false),
        format!("{:?}", kinds),
    );
    let (ok2, evs) = turn(be, ev, &sid, "@fail", 60000);
    let err = evs.iter().find(|v| v["t"] == json!("msg_end") && v["sid"] == json!(sid) && v["stopReason"] == json!("error")).cloned();
    t.check("Claude: an error result maps to an error message", ok2 && err.map(|e| str_of(&e, "error").contains("fake failure")).unwrap_or(false), format!("{:?}", evs.iter().filter(|v| v["sid"] == json!(sid)).map(|v| v["t"].clone()).collect::<Vec<_>>()));
    let runs: Vec<Value> = runs_log(log).into_iter().filter(|r| has(&r["argv"], "-p")).collect();
    let arch_runs: Vec<&Value> = runs.iter().filter(|r| after(&r["argv"], "--model") == "claude-opus-5-5").collect();
    t.check(
        "Claude: every run has CLAUDE_CONFIG_DIR = state\\claude (Vabrik's), no API key, cwd = the project folder",
        !runs.is_empty() && runs.iter().all(|r| r["configDir"] == json!(ccfg.to_string_lossy()) && r["apiKey"] == json!(false)) && arch_runs.iter().all(|r| same_path(Path::new(str_of(r, "cwd")), repo)),
        format!("{:?}", runs.iter().map(|r| (r["configDir"].clone(), r["cwd"].clone())).collect::<Vec<_>>()),
    );
    let a0 = arch_runs.first().map(|r| r["argv"].clone()).unwrap_or(json!([]));
    t.check(
        "Claude: architect flags: stream-json, own tools Read/Glob/Grep/Edit/Write/Bash, manual permissions through Vabrik's approve tool, git and web denied, Vabrik tools allowed, no skip-permissions",
        after(&a0, "--output-format") == "stream-json" && has(&a0, "--verbose") && after(&a0, "--tools") == "Read,Glob,Grep,Edit,Write,Bash" && after(&a0, "--permission-mode") == "manual"
            && after(&a0, "--permission-prompt-tool") == "mcp__vabrik__approve" && after(&a0, "--disallowedTools").contains("Bash(git push:*)") && after(&a0, "--disallowedTools").contains("WebFetch")
            && {
                let allowed = after(&a0, "--allowedTools");
                let mut got: Vec<&str> = allowed.split(',').collect();
                got.sort();
                let mut want: Vec<&str> = "mcp__vabrik__delegate,mcp__vabrik__fan_out,mcp__vabrik__ask,mcp__vabrik__team_wait,mcp__vabrik__stop_work,mcp__vabrik__inspect,mcp__vabrik__sign_off,mcp__vabrik__board_list,mcp__vabrik__board_get,mcp__vabrik__board_add,mcp__vabrik__board_update,mcp__vabrik__decision_log,mcp__vabrik__propose_brief,mcp__vabrik__contract_set,mcp__vabrik__run_tests,mcp__vabrik__propose_rule,mcp__vabrik__publish_page,mcp__vabrik__order_holdout,mcp__vabrik__holdout_accept,mcp__vabrik__holdout_hint".split(',').collect();
                let own: Vec<String> = crate::toolbox::way::names().iter().map(|n| format!("mcp__vabrik__{}", n)).collect();
                want.extend(own.iter().map(|s| s.as_str()));
                want.sort();
                got == want
            }
            && has(&a0, "--strict-mcp-config") && !a0.to_string().contains("dangerously") && !a0.to_string().contains("bypassPermissions"),
        a0.to_string(),
    );
    t.check(
        "Claude: a worker or a card may take a day: the program is told not to give up on Vabrik's tools after five silent minutes",
        !arch_runs.is_empty() && arch_runs.iter().all(|r| r["patience"].as_u64().is_some_and(|ms| ms >= 86_400_000)),
        format!("{:?}", arch_runs.iter().map(|r| r["patience"].clone()).collect::<Vec<_>>()),
    );
    t.check(
        "Claude: first turn --session-id, later turns --resume the same session",
        arch_runs.len() >= 2 && !after(&arch_runs[0]["argv"], "--session-id").is_empty() && after(&arch_runs[1]["argv"], "--resume") == after(&arch_runs[0]["argv"], "--session-id"),
        format!("{:?}", arch_runs.iter().map(|r| (after(&r["argv"], "--session-id"), after(&r["argv"], "--resume"))).collect::<Vec<_>>()),
    );
    // egress log
    let pr = proj(be, &pid);
    let eg = pr["egress"].as_array().cloned().unwrap_or_default();
    let prompt_e = eg.iter().find(|e| e["kind"] == json!("prompt") && e["sid"] == json!(sid)).cloned().unwrap_or(json!({}));
    let ptxt = be.project_egress_text(&pid, prompt_e["n"].as_u64().unwrap_or(0)).map(|v| str_of(&v, "text").to_string()).unwrap_or_default();
    t.check(
        "egress log: each send to Claude recorded (prompt, standing instructions, tool results) with time, size, role, model; the text kept for the owner",
        ["prompt", "system", "tool-result"].iter().all(|k| eg.iter().any(|e| e["kind"] == json!(k))) && prompt_e["bytes"].as_u64().unwrap_or(0) > 0 && prompt_e["at"].as_u64().unwrap_or(0) > 0
            && prompt_e["role"] == json!("architect") && prompt_e["model"] == claude("claude-opus-5-5") && ptxt.contains("Hello from fake Claude"),
        format!("{:?} {}", eg.iter().map(|e| e["kind"].clone()).collect::<Vec<_>>(), prompt_e),
    );
    // approvals: a write goes to Vabrik's card; git push and .git are refused without one
    let m = ev.mark();
    let (ok, evs) = turn(be, ev, &sid, "@write arch-note.txt written by the architect", 60000);
    let asked = evs.iter().any(|v| v["t"] == json!("approval") && v["sid"] == json!(sid) && v["tool"] == json!("write"));
    t.check("Claude approvals: the architect's write goes through Vabrik's approval card, then happens", ok && asked && repo.join("arch-note.txt").is_file(), format!("asked={}", asked));
    let _ = m;
    let (ok, evs) = turn(be, ev, &sid, "@bash echo from-the-architect", 60000);
    let asked = evs.iter().filter(|v| v["t"] == json!("approval") && v["sid"] == json!(sid) && v["tool"] == json!("bash")).count();
    let told = std::fs::read_to_string(format!("{}.prompts", log.display())).unwrap_or_default();
    t.check("Claude approvals: the architect may run a command, and the owner is asked first; it is told that, and what the PC can build with", ok && asked == 1 && told.contains("You can run commands on this PC") && told.contains("for building"), format!("asked={}", asked));
    let (ok, evs) = turn(be, ev, &sid, "@bash git push origin main\n@write .git/hooks/pre-commit evil", 60000);
    let asked = evs.iter().any(|v| v["t"] == json!("approval"));
    let te: String = evs.iter().filter(|v| v["t"] == json!("tool_end") && v["sid"] == json!(sid)).map(|v| str_of(v, "text").to_string()).collect::<Vec<_>>().join("\n");
    t.check(
        "Claude approvals: git push and writes into .git are refused by Vabrik without a card",
        ok && !asked && te.contains("git commits, pushes") && te.contains(".git folder is off limits") && !repo.join(".git").join("hooks").join("pre-commit").exists(),
        te,
    );
    // ... and in a chat on Auto+ git's own commands go (the owner, 28 Dec 2026)
    // (the stand-in runs nothing; it says whether it was allowed to)
    let let_go = |evs: &[Value]| evs.iter().any(|v| v["t"] == json!("tool_end") && str_of(v, "text").contains("nothing was run"));
    let was = be.chat_set(&sid, None, None, Some(crate::freedom::Freedom::Plus));
    let (ok, evs) = turn(be, ev, &sid, "@bash git tag by-claude", 60000);
    let (asked, went) = (evs.iter().any(|v| v["t"] == json!("approval")), let_go(&evs));
    let _ = be.chat_set(&sid, None, None, Some(crate::freedom::Freedom::Manual));
    let (_, evs) = turn(be, ev, &sid, "@bash git tag by-claude-again", 60000);
    let after_it = evs.iter().any(|v| v["t"] == json!("approval"));
    t.check("Claude approvals: on Auto+ a project's chat may use git's own commands, and back on Manual they are refused again", was.is_ok() && ok && !asked && went && !after_it && !let_go(&evs), format!("{:?} asked={} {} {}", was.err(), asked, went, let_go(&evs)));

    // ---- Claude sub-agents: flags per permission, worktree, approvals
    let roster = json!([
        {"name": "coder", "model": claude("claude-sonnet-5-5"), "maxCopies": 2, "permission": "write", "job": "writes code"},
        {"name": "runner", "model": claude("claude-haiku-5-5"), "maxCopies": 1, "permission": "run", "job": "runs commands"},
        {"name": "reader", "model": claude("claude-haiku-5-5"), "maxCopies": 1, "permission": "read", "job": "reads"},
        {"name": "judge", "model": claude("claude-opus-5-5"), "maxCopies": 1, "permission": "read", "job": "reviews"}
    ]);
    let r = be.project_set_roster(&pid, roster.as_array().unwrap());
    t.check("Claude roles in the roster (cloud-ok project)", r.is_ok(), format!("{:?}", r.err()));
    let lead = || ToolCtx::lead(be, &pid, &sid);
    let n0 = runs_log(log).len();
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write sub-file.txt from the coder"}));
    let w1 = last_sub(be, &pid, "coder");
    let wt = str_of(&w1["worktree"], "path").to_string();
    t.check(
        "Claude sub-agent (write): works in its own worktree, its write went through the card, the diff is on its branch",
        str_of(&r, "text").contains("(sub-agent id:") && w1["status"] == json!("done") && !wt.is_empty() && w1["changed"].as_array().map(|a| a.iter().any(|c| c["path"] == json!("sub-file.txt"))).unwrap_or(false) && !repo.join("sub-file.txt").exists(),
        format!("{} {}", str_of(&r, "text"), w1),
    );
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "runner", "task": "@bash echo hello"}));
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "ask", "role": "reader", "question": "@say all fine"}));
    let new: Vec<Value> = runs_log(log).into_iter().skip(n0).filter(|r| has(&r["argv"], "-p")).collect();
    let by = |m: &str| new.iter().filter(|r| after(&r["argv"], "--model") == m).map(|r| r["argv"].clone()).collect::<Vec<_>>();
    let w = by("claude-sonnet-5-5");
    let hk = by("claude-haiku-5-5");
    t.check(
        "Claude tool flags per role: read = Read,Glob,Grep; write = + Edit,Write; run = + Bash; sub-agents get only Vabrik's run_tests and its toolbox",
        w.first().map(|a| after(a, "--tools") == "Read,Glob,Grep,Edit,Write" && {
                let allowed = after(a, "--allowedTools");
                let mut got: Vec<&str> = allowed.split(',').map(|n| n.trim_start_matches("mcp__vabrik__")).collect();
                let mut want = crate::toolbox::way::names();
                want.push("run_tests");
                got.sort();
                want.sort();
                got == want
            }).unwrap_or(false)
            && hk.iter().any(|a| after(a, "--tools") == "Read,Glob,Grep,Edit,Write,Bash")
            && hk.iter().any(|a| after(a, "--tools") == "Read,Glob,Grep")
            && new.iter().all(|r| after(&r["argv"], "--permission-prompt-tool") == "mcp__vabrik__approve" && !r["argv"].to_string().contains("dangerously")),
        format!("{:?}", new.iter().map(|r| (after(&r["argv"], "--model"), after(&r["argv"], "--tools"))).collect::<Vec<_>>()),
    );
    t.check(
        "Claude sub-agent (write) runs with cwd = its worktree",
        new.iter().any(|r| after(&r["argv"], "--model") == "claude-sonnet-5-5" && same_path(Path::new(str_of(r, "cwd")), Path::new(&wt))),
        wt.clone(),
    );

    // ---- review verdicts (the gap from the notes build), with the coder's model on "always verify"
    let _ = be.model_note_set("claude", "claude-sonnet-5-5", "", "verify");
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write verified-a.txt first"}));
    let wa = last_sub(be, &pid, "coder");
    let wid = str_of(&wa, "id").to_string();
    let diff = be.sub_diff(&wid).map(|d| str_of(&d, "diff").to_string()).unwrap_or_default();
    let r = be.run_tool(&pid, &sid, &json!({"tool": "ask", "role": "judge", "question": format!("review of {}\n```diff\n{}\n```\n@noverdict", wid, diff)}));
    let jb = last_sub(be, &pid, "judge");
    t.check(
        "verdict: a review brief tells the reviewer to end with VERDICT: APPROVE or REJECT",
        str_of(&jb, "task").contains(&wid) && runs_log(log).iter().rev().take(3).any(|_| true) && {
            let sess = std::fs::read_to_string(str_of(&jb, "file")).unwrap_or_default();
            sess.contains("VERDICT: APPROVE or VERDICT: REJECT")
        },
        str_of(&jb, "file"),
    );
    let s1 = sub_by(be, &pid, &wid);
    t.check(
        "verdict: a review without a VERDICT line is not counted (Apply stays locked)",
        str_of(&r, "text").contains("no last line VERDICT") && s1["review"].is_null() && be.sub_apply(&wid).is_err(),
        format!("{} {}", str_of(&r, "text"), s1["reviewAttempts"]),
    );
    let r = be.run_tool(&pid, &sid, &json!({"tool": "ask", "role": "judge", "question": format!("review of {}\n```diff\n{}\n```\n@verdict REJECT", wid, diff)}));
    let s2 = sub_by(be, &pid, &wid);
    let a = be.sub_apply(&wid);
    let esc = proj(be, &pid)["escalations"].as_array().and_then(|a| a.iter().rev().find(|e| e["kind"] == json!("disagreement")).cloned()).unwrap_or(json!({}));
    t.check(
        "verdict: REJECT keeps Apply locked and is recorded as an escalation to the architect",
        str_of(&r, "text").contains("VERDICT: REJECT on") && s2["rejected"].is_object() && s2["review"].is_null() && a.as_ref().err().map(|e| e.contains("VERDICT: REJECT")).unwrap_or(false) && str_of(&esc, "text").contains(&wid) && !repo.join("verified-a.txt").exists(),
        format!("{} {:?} {}", str_of(&r, "text"), a, esc),
    );
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write verified-b.txt second"}));
    let wb = last_sub(be, &pid, "coder");
    let wbid = str_of(&wb, "id").to_string();
    let diff = be.sub_diff(&wbid).map(|d| str_of(&d, "diff").to_string()).unwrap_or_default();
    let r = be.run_tool(&pid, &sid, &json!({"tool": "ask", "role": "judge", "question": format!("review of {}\n```diff\n{}\n```", wbid, diff)}));
    // always verify also means hidden checks (holdout.rs); the stand-in checker writes none, so the architect accepts
    let _ = be.run_tool(&pid, &sid, &json!({"tool": "holdout_accept", "task": sub_by(be, &pid, &wbid)["board"], "reason": "the stand-in checker writes no checks; reviewed instead"}));
    let a = be.sub_apply(&wbid);
    t.check(
        "verdict: VERDICT: APPROVE from a different model (with the diff) counts and unlocks Apply",
        str_of(&r, "text").contains("(VERDICT: APPROVE)") && sub_by(be, &pid, &wbid)["review"]["verdict"] == json!("APPROVE") && a.is_ok() && repo.join("verified-b.txt").is_file(),
        format!("{} {:?}", str_of(&r, "text"), a),
    );
    let _ = be.model_note_set("claude", "claude-sonnet-5-5", "", "normal");

    // ---- every piece of code is judged before it goes in
    super::judged_t::run(t, be, ev, cfg, repo.parent().unwrap(), log);
    super::tested_t::run(t, be, ev, cfg, repo.parent().unwrap(), log);

    // ---- architect + dispatcher
    let up = be.project_update(&pid, &json!({"dispatcher": {"provider": "claude", "id": "claude-haiku-5-5", "thinking": "low"}}));
    t.check("dispatcher set (Claude Haiku)", up.as_ref().map(|p| p["dispatcher"]["id"] == json!("claude-haiku-5-5") && p["dispatcher"]["thinking"] == json!("low")).unwrap_or(false), format!("{:?}", up));
    let s = be.project_session_new(&pid);
    let Ok(s) = s else {
        t.check("architect chat with a dispatcher starts", false, format!("{:?}", s));
        return;
    };
    let asid = str_of(&s, "id").to_string();
    t.check("with a dispatcher the architect has dispatch / answer / inspect / sign_off (no delegate)", ToolCtx::lead(be, &pid, &asid).role == "architect", "");
    let r = be.run_tool(&pid, &asid, &json!({"tool": "delegate", "role": "coder", "task": "x"}));
    t.check("with a dispatcher the architect cannot delegate itself", r["isError"] == json!(true) && str_of(&r, "text").contains("dispatch(plan"), r.to_string());

    // scenario 1: the dispatcher reports; nothing is done until the architect signs off
    let call = |tool: &str, args: Value| format!("@call {} {}", tool, args);
    let plan = format!("Write one file.\n{}", call("delegate", json!({"role": "coder", "task": "@write d1.txt from the dispatcher", "step": 1})));
    let (ok, _) = turn(be, ev, &asid, &format!("@arch-nosign {}", json!({"plan": plan, "tasks": ["write d1.txt"]})), 120000);
    let pr = proj(be, &pid);
    let run1 = pr["dispatches"].as_array().and_then(|a| a.iter().rev().find(|d| d["sid"] == json!(asid)).cloned()).unwrap_or(json!({}));
    let disp = str_of(&run1, "sub").to_string();
    let d1 = pr["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["via"] == json!(disp)).cloned()).unwrap_or(json!({}));
    let done1 = pr["escalations"].as_array().and_then(|a| a.iter().rev().find(|e| e["run"] == run1["id"] && e["kind"] == json!("done")).cloned()).unwrap_or(json!({}));
    t.check(
        "dispatch: the dispatcher runs the plan (its sub-agent nests under it, step recorded)",
        ok && !disp.is_empty() && d1["status"] == json!("done") && d1["parent"] == json!(asid) && d1["step"] == json!(1) && sub_by(be, &pid, &disp)["kind"] == json!("dispatch"),
        format!("{} {}", run1, d1),
    );
    let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(asid)).unwrap_or(json!({}));
    t.check(
        "session row: the dispatcher row and its sub-agents (marked via the dispatcher) under the architect",
        row["subs"].as_array().map(|a| a.iter().any(|s| s["id"] == json!(disp) && s["kind"] == json!("dispatch")) && a.iter().any(|s| s["via"] == json!(disp))).unwrap_or(false),
        row["subs"].to_string(),
    );
    t.check(
        "done requires sign-off: the dispatcher's report is a forced escalation and the run stays open",
        run1["status"] == json!("reported") && done1["forced"] == json!(true) && done1["answer"].is_null() && pr["signoffs"].as_array().map(|a| a.is_empty()).unwrap_or(false),
        format!("{} {}", run1, done1),
    );
    let r = be.run_tool_as(&ToolCtx::dispatcher(&pid, &asid, &disp), &json!({"tool": "sign_off", "summary": "I declare it done"}));
    t.check("the dispatcher cannot sign off (refused in Vabrik)", r["isError"] == json!(true) && str_of(&r, "text").contains("Only the architect can sign off"), r.to_string());
    // ... nor through its own tools: the dispatcher's model tries, Vabrik refuses, the run comes back to the architect
    let ans = json!({"escalation": done1["id"], "answer": format!("Try this:\n{}", call("sign_off", json!({"summary": "the dispatcher signs"})))});
    let (ok, _) = turn(be, ev, &asid, &call("answer", ans), 120000);
    let pr = proj(be, &pid);
    let again = pr["escalations"].as_array().and_then(|a| a.iter().rev().find(|e| e["run"] == run1["id"] && e["kind"] == json!("done") && e["answer"].is_null()).cloned()).unwrap_or(json!({}));
    t.check(
        "the dispatcher's own sign_off call is refused; the run is still the architect's to close",
        ok && str_of(&again, "text").contains("Only the architect can sign off") && pr["signoffs"].as_array().map(|a| a.is_empty()).unwrap_or(false),
        again.to_string(),
    );
    let (ok, _) = turn(be, ev, &asid, &call("sign_off", json!({"summary": "d1.txt accepted"})), 60000);
    let pr = proj(be, &pid);
    let run1b = pr["dispatches"].as_array().and_then(|a| a.iter().find(|d| d["id"] == run1["id"]).cloned()).unwrap_or(json!({}));
    t.check(
        "the architect signs off: run closed, sign-off recorded, the dispatcher's child stops",
        ok && run1b["status"] == json!("signed-off") && pr["signoffs"].as_array().map(|a| a.len() == 1).unwrap_or(false) && sub_by(be, &pid, &disp)["status"] == json!("done") && !be.lock().projects.sub_lids.contains_key(&disp),
        format!("{} {}", run1b, pr["signoffs"]),
    );

    // scenario 2: Vabrik forces escalations: third failure, plan change, REJECT, refusal, then done
    let lines = [
        call("delegate", json!({"role": "coder", "task": "@fail", "step": 1})),
        call("delegate", json!({"role": "coder", "task": "@fail", "step": 1})),
        call("delegate", json!({"role": "coder", "task": "@fail", "step": 1})),
        call("delegate", json!({"role": "coder", "task": "something nobody planned", "step": 7})),
        call("delegate", json!({"role": "coder", "task": "@write d2.txt second step", "step": 2})),
        call("ask", json!({"role": "judge", "question": "review of $SUB\n@verdict REJECT", "step": 2})),
        call("delegate", json!({"role": "reader", "task": "@refuse", "step": 2})),
    ];
    let plan = format!("Two steps.\n{}", lines.join("\n"));
    let (ok, evs) = turn(be, ev, &asid, &format!("@arch {}", json!({"plan": plan, "tasks": ["make it work", "write d2.txt and have it reviewed"]})), 300000);
    let pr = proj(be, &pid);
    let run2 = pr["dispatches"].as_array().and_then(|a| a.iter().rev().find(|d| d["sid"] == json!(asid)).cloned()).unwrap_or(json!({}));
    let escs: Vec<Value> = pr["escalations"].as_array().map(|a| a.iter().filter(|e| e["run"] == run2["id"]).cloned().collect()).unwrap_or_default();
    let kind = |k: &str| escs.iter().find(|e| e["kind"] == json!(k)).cloned().unwrap_or(json!({}));
    let tf = kind("third-failure");
    t.check(
        "forced escalation: the third failed try at one step goes to the architect (and its answer comes back)",
        ok && tf["forced"] == json!(true) && tf["step"] == json!(1) && tf["answer"].is_object() && run2["tries"]["1"].as_u64().unwrap_or(0) >= 3,
        format!("{} {}", tf, run2["tries"]),
    );
    let pc = kind("plan-change");
    let n_planned = pr["subs"].as_array().map(|a| a.iter().filter(|s| s["kind"] != json!("dispatch") && str_of(s, "task").contains("nobody planned")).count()).unwrap_or(1);
    t.check("forced escalation: a step outside the plan is a plan change and is not run", pc["forced"] == json!(true) && pc["answer"].is_object() && n_planned == 0, pc.to_string());
    let dg = kind("disagreement");
    let d2 = pr["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["via"] == run2["sub"] && s["role"] == json!("coder") && s["status"] == json!("done")).cloned()).unwrap_or(json!({}));
    t.check(
        "forced escalation: a REJECT verdict is a disagreement; the work stays locked",
        dg["forced"] == json!(true) && dg["answer"].is_object() && d2["rejected"].is_object() && be.sub_apply(str_of(&d2, "id")).is_err(),
        format!("{} {}", dg, d2["rejected"]),
    );
    let rf = kind("refusal");
    t.check("forced escalation: a refusal goes to the architect", rf["forced"] == json!(true) && rf["answer"].is_object() && pr["refused"].as_array().map(|a| !a.is_empty()).unwrap_or(false), rf.to_string());
    let dn = kind("done");
    t.check(
        "forced escalation before done; the architect signed off last",
        dn["forced"] == json!(true) && run2["status"] == json!("signed-off") && pr["signoffs"].as_array().map(|a| a.len() == 2).unwrap_or(false),
        format!("{} {}", dn, run2["status"]),
    );
    let arch_txt: String = evs.iter().filter(|v| v["t"] == json!("tool_end") && v["sid"] == json!(asid)).map(|v| str_of(v, "text").to_string()).collect::<Vec<_>>().join("\n");
    t.check(
        "the architect's tool results carry the dispatcher's words and the sub-agent ids",
        arch_txt.contains("ESCALATION e-") && arch_txt.contains("Sub-agents in this run") && arch_txt.contains(str_of(&d2, "id")),
        arch_txt.chars().take(600).collect::<String>(),
    );
    let ins = be.run_tool(&pid, &asid, &json!({"tool": "inspect", "id": str_of(&d2, "id")}));
    t.check("inspect: the architect reads a sub-agent's report, verdict state and diff by id", str_of(&ins, "text").contains("REJECT") && str_of(&ins, "text").contains("d2.txt"), str_of(&ins, "text"));
    let egr = proj(be, &pid)["egress"].as_array().cloned().unwrap_or_default();
    t.check("egress log: the dispatcher's and sub-agents' sends are logged too", egr.iter().any(|e| e["role"] == json!("dispatcher")) && egr.iter().any(|e| e["role"] == json!("coder")) && egr.iter().any(|e| e["role"] == json!("judge")), "");

    // ---- task board, contracts and project memory with Claude roles (claude-rpc.mjs: memory in the system file, the
    // digest in front of each prompt, the board tools over MCP)
    let pl = std::path::PathBuf::from(format!("{}.prompts", log.display()));
    let prompts = || runs_log(&pl);
    let brief = "CLAUDE-BRIEF-MARKER keep changes small";
    let _ = be.project_brief_set(&pid, brief);
    let parts: Vec<String> = crate::board::DEFAULT_PARTS.iter().map(|s| s.to_string()).collect();
    let _ = be.project_contract_set(&pid, "reader", "", &parts);
    let (ok, evs) = turn(be, ev, &asid, &format!("@say board check\n{}", call("board_list", json!({}))), 60000);
    let ar = prompts().into_iter().filter(|r| str_of(r, "prompt").contains("@say board check")).last().unwrap_or(json!({}));
    t.check(
        "Claude architect: the owner's brief is in its system prompt file and the board digest comes in front of its prompt",
        ok && str_of(&ar, "system").contains(brief) && str_of(&ar, "prompt").contains(crate::board::DIGEST_HEAD) && str_of(&ar, "prompt").contains("Changed since your last turn"),
        str_of(&ar, "prompt").chars().take(700).collect::<String>(),
    );
    let bl: String = evs.iter().filter(|v| v["t"] == json!("tool_end") && v["sid"] == json!(asid)).map(|v| str_of(v, "text").to_string()).collect::<Vec<_>>().join("\n");
    t.check("Claude architect: the board tools reach Vabrik over MCP (board_list)", bl.contains("tasks") && bl.contains("[done]"), bl.chars().take(400).collect::<String>());
    let plan = format!("Read it.\n{}", call("delegate", json!({"role": "reader", "task": "@say inside.txt reads fine", "step": 1})));
    let (ok, _) = turn(be, ev, &asid, &format!("@arch-nosign {}", json!({"plan": plan, "tasks": ["read inside.txt"]})), 180000);
    let pr = proj(be, &pid);
    let rd = pr["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!("reader") && str_of(s, "task").contains("reads fine")).cloned()).unwrap_or(json!({}));
    let task = pr["board"].as_array().and_then(|a| a.iter().find(|t| t["subs"].as_array().map(|s| s.contains(&rd["id"])).unwrap_or(false)).cloned()).unwrap_or(json!({}));
    let all = prompts();
    let reask = all.iter().any(|r| str_of(r, "prompt").contains(crate::board::REASK));
    let disp_p = all.iter().filter(|r| str_of(r, "prompt").contains("reads fine") && str_of(r, "system").contains("Task board: the architect's tasks")).last().cloned().unwrap_or(json!({}));
    let sub_p = all.iter().filter(|r| str_of(r, "prompt").contains("Task for the reader") && str_of(r, "prompt").contains("reads fine")).last().cloned().unwrap_or(json!({}));
    t.check(
        "Claude sub-agent: a report missing the contract's parts gets one reminder; the full answer is stored on the plan step's board task",
        ok && reask && rd["contract"]["status"] == json!("complete") && rd["contract"]["asked"] == json!(true) && task["reportStatus"] == json!("complete") && task["step"] == json!(1) && str_of(&task, "report").contains("Open questions: none"),
        format!("{} {}", rd["contract"], task),
    );
    t.check(
        "Claude roles: the owner's brief reaches the dispatcher's and the sub-agent's standing prompts; the dispatcher gets its digest",
        str_of(&disp_p, "system").contains(brief) && str_of(&sub_p, "system").contains(brief) && str_of(&disp_p, "prompt").contains(crate::board::DIGEST_HEAD),
        format!("disp={} sub={}", !disp_p.is_null(), !sub_p.is_null()),
    );
}
