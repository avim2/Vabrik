// Fixes from the first real Claude run (approval cards show Claude's edits, usage from the result event, one message per
// response with parallel tool calls, "waiting for you"), the owner's test command (run_tests, the sign-off gate), and the
// Gemini adapter through the Antigravity CLI behind Vabrik's gate, end to end with the fake CLIs
// (desk\test\fake-claude.mjs, desk\test\fake-agy.mjs; test mode only, nothing is sent anywhere).
use super::{Ev, T};
use crate::arch::ToolCtx;
use crate::chain::git;
use crate::core::{Backend, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn g(cfg: &Config, dir: &Path, args: &[&str]) {
    let _ = git(cfg, args, dir);
}

/// prompt and wait for the turn to settle, allowing every card
fn turn(be: &Backend, ev: &mut Ev, sid: &str, text: &str, ms: u64) -> (bool, Vec<Value>) {
    let m = ev.mark();
    if let Err(e) = be.session_prompt(sid, text) {
        println!("  (prompt refused: {})", e);
        return (false, vec![]);
    }
    let mut ok = false;
    let end = now_ms() + ms;
    while now_ms() < end {
        let Some(v) = ev.wait(end.saturating_sub(now_ms()), |v| (v["t"] == json!("working") && v["sid"] == json!(sid) && v["on"] == json!(false)) || v["t"] == json!("approval")) else { break };
        if v["t"] == json!("approval") {
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), true);
            continue;
        }
        ok = true;
        break;
    }
    std::thread::sleep(Duration::from_millis(500));
    (ok, ev.since(m).to_vec())
}

/// a Vabrik tool call made as a role would; each card goes to `on` first (its answer: allow or deny)
fn call_with(be: &Backend, ev: &mut Ev, ctx: ToolCtx, p: Value, mut on: impl FnMut(&Value) -> bool) -> (Value, Vec<Value>) {
    let be2 = be.clone();
    let h = std::thread::spawn(move || be2.run_tool_as(&ctx, &p));
    let end = now_ms() + 180000;
    let mut seen = vec![];
    while !h.is_finished() && now_ms() < end {
        if let Some(v) = ev.wait(300, |v| v["t"] == json!("approval")) {
            let allow = on(&v);
            seen.push(v.clone());
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), allow);
        }
    }
    (h.join().unwrap_or(json!({})), seen)
}

fn proj(be: &Backend, pid: &str) -> Value {
    be.project_get(pid).unwrap_or(json!({}))
}
fn last_sub(be: &Backend, pid: &str, role: &str) -> Value {
    proj(be, pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!(role)).cloned()).unwrap_or(json!({}))
}
fn task_of(be: &Backend, pid: &str, sub: &Value) -> Value {
    let tid = str_of(sub, "board").to_string();
    proj(be, pid)["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(tid)).cloned()).unwrap_or(json!({}))
}
fn lines_of(f: &Path) -> Vec<Value> {
    std::fs::read_to_string(f).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect()
}
/// a card line of that kind that shows this text (lines are shown as - old / + new)
fn hl(lines: &[(char, String)], c: char, text: &str) -> bool {
    lines.iter().any(|(k, l)| *k == c && l.get(2..) == Some(text))
}
fn claude(id: &str) -> Value {
    json!({"provider": "claude", "id": id})
}
fn gemini(id: &str) -> Value {
    json!({"provider": "gemini", "id": id})
}

pub fn fix_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let fb = base.join("fix");
    let ws = fb.join("ws");
    let repo = ws.join("repo");
    let forced_root = ws.join("h1like").join("programs");
    let ccfg = fb.join("claude-config");
    let ahome = fb.join("agy-home");
    let flags = fb.join("flags");
    for d in [&fb.join("cards"), &repo, &forced_root.join("prog1"), &ccfg, &ahome, &flags, &ws.join("outside")] {
        let _ = std::fs::create_dir_all(d);
    }
    // the fakes log every run (the names pass Vabrik's clean environment)
    unsafe {
        std::env::set_var("FAKE_CLAUDE_LOG", fb.join("fake-claude.jsonl"));
        std::env::set_var("FAKE_AGY_HOME", &ahome);
        std::env::set_var("FAKE_AGY_LOG", fb.join("fake-agy.jsonl"));
        std::env::remove_var("FAKE_AGY_NOHOOK");
    }
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CARDS", fb.join("cards").to_string_lossy().into());
    over.insert("QD_SESSIONS", fb.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", fb.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", fb.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", fb.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(r"app\test\agent-dir").to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", forced_root.to_string_lossy().into());
    over.insert("QD_SUB_TIMEOUT_MS", "120000".into());
    over.insert("QD_CLAUDE_BIN", crate::util::desk_dir(&llm).join(r"test\fake-claude.mjs").to_string_lossy().into());
    over.insert("QD_CLAUDE_CONFIG", ccfg.to_string_lossy().into());
    over.insert("QD_AGY_BIN", crate::util::desk_dir(&llm).join(r"test\fake-agy.mjs").to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    // outside test mode the Gemini CLI is agy.exe from PATH, never a test override
    let mut real = over.clone();
    real.remove("QD_TEST");
    let rc = Config::load(&|k| real.get(k).cloned());
    t.check(
        "Gemini: outside test mode the CLI is the installed agy.exe (QD_AGY_BIN ignored); in test mode the fake",
        rc.gemini_bin.file_name().map(|f| f.to_string_lossy().to_lowercase() == "agy.exe").unwrap_or(rc.gemini_bin.as_os_str().is_empty()) && cfg.gemini_bin.ends_with("fake-agy.mjs"),
        format!("{} {}", rc.gemini_bin.display(), cfg.gemini_bin.display()),
    );

    // the repo: two files, and the owner's test script (its flags live outside the repo, so every copy sees them)
    std::fs::write(repo.join("inside.txt"), "inside\n").ok();
    std::fs::write(repo.join("second.txt"), "second file\n").ok();
    let script = format!(
        "@echo off\r\nset \"_q=%CD:\\q-=%\"\r\nif not \"%_q%\"==\"%CD%\" goto ok\r\nif exist \"{f}\\slow.flag\" ping -n 40 127.0.0.1 >nul\r\nif exist \"{f}\\fail.flag\" (\r\n  echo FAILING: 1 of 3 tests\r\n  exit /b 1\r\n)\r\n:ok\r\necho ALL 3 TESTS PASSED\r\n",
        f = flags.display()
    );
    std::fs::write(repo.join("check.cmd"), script).ok();
    g(&cfg, &repo, &["init", "-q", "-b", "main"]);
    g(&cfg, &repo, &["config", "user.name", "Owner Test"]);
    g(&cfg, &repo, &["config", "user.email", "owner@example.invalid"]);
    g(&cfg, &repo, &["add", "-A"]);
    g(&cfg, &repo, &["commit", "-q", "-m", "first"]);
    std::fs::write(ccfg.join("fake-signed-in"), "test").ok();
    // one local card, only so a project can be made in a private folder (it never starts)
    let _ = write_json(&fb.join("cards").join("fake-endpoint.json"), &super::fake_card(llm));
    std::fs::write(ws.join("outside").join("secret.txt"), "OUTSIDE-SECRET-42\n").ok();

    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &repo, &forced_root, &flags, &ahome, &fb)));
    if res.is_err() {
        t.check("fixes / run_tests / Gemini end-to-end ran without a panic", false, "panic");
    }
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(1200));
    t.check(
        "Gemini: Vabrik's gate hook is gone from every folder once the Gemini children ended",
        !repo.join(".agents").exists() && walk_has_hooks(&cfg.state_dir.join("worktrees")).is_none(),
        format!("{:?}", walk_has_hooks(&cfg.state_dir.join("worktrees"))),
    );
    unsafe {
        std::env::remove_var("FAKE_CLAUDE_LOG");
        std::env::remove_var("FAKE_AGY_HOME");
        std::env::remove_var("FAKE_AGY_LOG");
        std::env::remove_var("FAKE_AGY_NOHOOK");
    }
}

/// a .agents\hooks.json left anywhere under a folder (two levels: worktrees\<pid>\<sub>)
fn walk_has_hooks(root: &Path) -> Option<PathBuf> {
    for a in std::fs::read_dir(root).ok()?.flatten() {
        for b in std::fs::read_dir(a.path()).into_iter().flatten().flatten() {
            let h = b.path().join(".agents").join("hooks.json");
            if h.exists() {
                return Some(h);
            }
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, repo: &Path, forced_root: &Path, flags: &Path, ahome: &Path, fb: &Path) {
    let st = be.claude_check();
    t.check("(setup) Claude signed in (fake)", st["state"] == json!("signed-in"), st.to_string());
    let cloud_ok = json!({"mode": "cloud-ok", "providers": ["claude", "gemini"]});
    let p = be.project_create("Fixes", &repo.to_string_lossy(), &claude("claude-opus-5-5"), Some(&cloud_ok));
    let Ok(p) = p else {
        t.check("(setup) project with a Claude architect", false, format!("{:?}", p));
        return;
    };
    let pid = str_of(&p, "id").to_string();
    let s = be.project_session_new(&pid);
    let Ok(s) = s else {
        t.check("(setup) architect chat", false, format!("{:?}", s));
        return;
    };
    let sid = str_of(&s, "id").to_string();
    // the checks below are about the cards themselves: no default "edits in the own worktree" rule here
    // (the rules are tested in selftest_rules.rs); the merge queue's copies (q-...) always pass the owner's test script
    let _ = be.project_rule_remove(&pid, "r-default-worktree");

    // ---- one response with a text block and two parallel tool calls: one message, usage counted once, no empty ones
    let (ok, evs) = turn(be, ev, &sid, "@parallel inside.txt second.txt", 60000);
    let ends: Vec<&Value> = evs.iter().filter(|v| v["t"] == json!("msg_end") && v["sid"] == json!(sid)).collect();
    let calls = evs.iter().filter(|v| v["t"] == json!("toolcall") && v["sid"] == json!(sid)).count();
    let sum_in: u64 = ends.iter().map(|e| e["usage"]["input"].as_u64().unwrap_or(0)).sum();
    t.check(
        "Claude: a response with text and two parallel tool calls is ONE message (two tool calls in it), no empty messages, its input counted once (4500 + 120 = the turn's 4620)",
        ok && ends.len() == 2 && calls == 2 && ends[0]["usage"]["input"] == json!(4500) && ends[0]["usage"]["output"] == json!(77) && sum_in == 4620 && ends.iter().all(|e| e["usage"]["totalTokens"].as_u64().unwrap_or(0) > 0),
        format!("{} ends {:?}, {} calls", ends.len(), ends.iter().map(|e| e["usage"].clone()).collect::<Vec<_>>(), calls),
    );
    let u = evs.iter().find(|v| v["t"] == json!("usage") && v["sid"] == json!(sid)).cloned().unwrap_or(json!({}));
    t.check(
        "Claude: usage and cost come from the final result event (input 4120, cache read 500, output 107, total_cost_usd, per model)",
        u["turn"]["usage"]["input"] == json!(4120) && u["turn"]["usage"]["cacheRead"] == json!(500) && u["turn"]["usage"]["output"] == json!(107) && u["turn"]["costUsd"].as_f64().unwrap_or(0.0) > 0.0 && u["turn"]["models"]["claude-opus-5-5"]["costUsd"].as_f64().unwrap_or(0.0) > 0.0,
        u.to_string(),
    );
    let cu = proj(be, &pid)["cloudUsage"]["architect"].clone();
    t.check("Claude: the architect's cost is recorded on the project (cloudUsage)", cu["costUsd"].as_f64().unwrap_or(0.0) > 0.0 && cu["turns"].as_u64().unwrap_or(0) >= 1, cu.to_string());

    // ---- a Claude sub-agent's Edit and Write cards show the change; while it waits, it says so everywhere
    let roster = json!([
        {"name": "coder", "model": claude("claude-sonnet-5-5"), "maxCopies": 2, "permission": "write", "job": "writes code"}
    ]);
    let _ = be.project_set_roster(&pid, roster.as_array().unwrap());
    let lead = || ToolCtx::lead(be, &pid, &sid);
    let mut waiting_seen: Option<Value> = None;
    let (r, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@edit inside.txt inside|INSIDE-EDITED\n@write new.txt hello from the coder"}), |v| {
        if waiting_seen.is_none() {
            let rows = be.list_sessions();
            let row = rows.iter().find(|r| r["id"] == json!(sid)).cloned().unwrap_or(json!({}));
            waiting_seen = Some(row);
        }
        let _ = v;
        true
    });
    let edit = cards.iter().find(|c| c["tool"] == json!("edit")).cloned().unwrap_or(json!({}));
    let write = cards.iter().find(|c| c["tool"] == json!("write")).cloned().unwrap_or(json!({}));
    let (el, ew) = crate::ui::convo::approval_view("edit", &edit["input"]);
    let (wl, ww) = crate::ui::convo::approval_view("write", &write["input"]);
    t.check(
        "Claude: the Edit card (old_string/new_string) shows the real diff: - inside / + INSIDE-EDITED, no warning",
        hl(&el, '-', "inside") && hl(&el, '+', "INSIDE-EDITED") && ew.is_none(),
        format!("{:?} {:?} {}", el, ew, edit["input"]),
    );
    t.check(
        "Claude: the Write card shows the file's content as added lines",
        hl(&wl, '+', "hello from the coder") && ww.is_none(),
        format!("{:?} {:?}", wl, ww),
    );
    let (bl, bw) = crate::ui::convo::approval_view("edit", &json!({"file_path": "x.txt", "replace_all": true}));
    t.check("approval card: an edit with no displayable change says so (a warning, not an empty diff)", bl.is_empty() && bw.map(|w| !w.is_empty()).unwrap_or(false), "");
    let wrow = waiting_seen.unwrap_or(json!({}));
    let wsub = wrow["subs"].as_array().and_then(|a| a.iter().find(|s| s["status"] == json!("waiting")).cloned()).unwrap_or(json!({}));
    t.check(
        "waiting for you: a sub-agent with an open card is \"waiting\" (not working) with the card listed on its row (tool, file), and its architect's row too",
        wrow["status"] == json!("waiting") && wsub["role"] == json!("coder") && wsub["approvals"][0]["tool"] == json!("edit") && str_of(&wsub["approvals"][0], "what").contains("inside.txt") && wsub["board"].is_string(),
        format!("{} / approvals {} board {} status {}", wrow["status"], wsub["approvals"], wsub["board"], wsub["status"]),
    );
    let coder = last_sub(be, &pid, "coder");
    t.check(
        "Claude sub-agent: both cards allowed, the edit and the new file are in its worktree, its cost recorded",
        str_of(&r, "text").contains("(sub-agent id:") && coder["status"] == json!("done") && coder["usage"]["costUsd"].as_f64().unwrap_or(0.0) > 0.0
            && std::fs::read_to_string(Path::new(str_of(&coder["worktree"], "path")).join("inside.txt")).unwrap_or_default().contains("INSIDE-EDITED"),
        format!("{} {}", str_of(&r, "text"), coder),
    );

    // ---- run_tests: the owner's command only, in the caller's folder, recorded on the board; the sign-off gate
    let r = be.run_tool(&pid, &sid, &json!({"tool": "run_tests"}));
    t.check("run_tests: with no test command set, it says only the owner can set one", r["isError"] == json!(true) && str_of(&r, "text").contains("no test command"), r.to_string());
    let set = be.project_tests_set(&pid, ".\\check.cmd", 5);
    t.check("run_tests: the owner sets the test command and its time limit", set.as_ref().map(|p| p["tests"]["cmd"] == json!(".\\check.cmd") && p["tests"]["timeoutS"] == json!(5)).unwrap_or(false), format!("{:?}", set.map(|p| p["tests"].clone())));
    let bad = be.project_tests_set(&pid, "a\nb", 5);
    t.check("run_tests: a multi-line test command is refused", bad.is_err(), "");
    let r = be.run_tool(&pid, &sid, &json!({"tool": "run_tests", "command": "echo HACKED-BY-MODEL"}));
    let txt = str_of(&r, "text").to_string();
    t.check(
        "run_tests: runs exactly the owner's command (a model's own command is ignored), in the project folder, PASSED with the output",
        txt.starts_with("run_tests PASSED (exit 0") && txt.contains("Command (the owner's): .\\check.cmd") && txt.contains("ALL 3 TESTS PASSED") && !txt.contains("HACKED") && txt.contains(&repo.to_string_lossy().to_string()),
        &txt,
    );
    std::fs::write(flags.join("fail.flag"), "x").ok();
    let r = be.run_tool(&pid, &sid, &json!({"tool": "run_tests"}));
    t.check("run_tests: a failing command is FAILED with its exit code and output", str_of(&r, "text").starts_with("run_tests FAILED (exit 1") && str_of(&r, "text").contains("FAILING: 1 of 3"), str_of(&r, "text"));
    std::fs::write(flags.join("slow.flag"), "x").ok();
    let t0 = now_ms();
    let r = be.run_tool(&pid, &sid, &json!({"tool": "run_tests"}));
    let took = now_ms() - t0;
    let _ = std::fs::remove_file(flags.join("slow.flag"));
    t.check(
        "run_tests: a command over the time limit is stopped (process tree killed) and reported TIMED OUT",
        str_of(&r, "text").starts_with("run_tests TIMED OUT after 5 s") && took < 20000,
        format!("{} ms: {}", took, str_of(&r, "text")),
    );
    let runs = proj(be, &pid)["testRuns"].as_array().cloned().unwrap_or_default();
    t.check("run_tests: every run is kept on the project (pass, fail, timeout)", runs.len() == 3 && runs[0]["pass"] == json!(true) && runs[1]["exit"] == json!(1) && runs[2]["timedOut"] == json!(true), format!("{}", runs.len()));

    // a Claude sub-agent runs the tests itself (MCP run_tests): in its worktree, recorded on its own board task (fail.flag is set)
    let (r, _) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write t1.txt first task\n@runtests"}), |_| true);
    let c1 = last_sub(be, &pid, "coder");
    let t1 = task_of(be, &pid, &c1);
    let run1 = t1["tests"].as_array().and_then(|a| a.last()).cloned().unwrap_or(json!({}));
    t.check(
        "run_tests from a Claude sub-agent: Vabrik runs it in the sub-agent's worktree and records it on its board task",
        run1["by"] == json!("coder") && run1["sub"] == c1["id"] && run1["exit"] == json!(1) && same_path(Path::new(str_of(&run1, "cwd")), Path::new(str_of(&c1["worktree"], "path"))) && c1["lastTests"]["pass"] == json!(false),
        format!("{} / {}", str_of(&r, "text"), run1),
    );
    let r = be.run_tool(&pid, &sid, &json!({"tool": "sign_off", "summary": "first task accepted"}));
    t.check(
        "sign_off is refused while a task's latest run_tests failed (no reason given)",
        r["isError"] == json!(true) && str_of(&r, "text").contains("Sign-off refused") && str_of(&r, "text").contains(str_of(&t1, "id")) && str_of(&r, "text").contains("failed (exit 1)"),
        r.to_string(),
    );
    let r = be.run_tool(&pid, &sid, &json!({"tool": "sign_off", "summary": "first task accepted", "untested_reason": "the failing test is a known flaky one (owner told me)"}));
    let pr = proj(be, &pid);
    let t1b = pr["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == t1["id"]).cloned()).unwrap_or(json!({}));
    let wv = pr["testWaivers"].as_array().cloned().unwrap_or_default();
    t.check(
        "sign_off with untested_reason goes through; the reason is on the board task and in an unseen waiver (header chip)",
        r["isError"] != json!(true) && t1b["status"] == json!("done") && str_of(&t1b["untested"], "reason").contains("known flaky") && wv.len() == 1 && wv[0]["seen"] == json!(false) && wv[0]["tasks"].as_array().map(|a| a.iter().any(|x| x["id"] == t1["id"])).unwrap_or(false),
        format!("{} {}", r, t1b["untested"]),
    );
    let seen = be.project_waivers_seen(&pid);
    t.check("the owner marks untested sign-offs as seen", seen.map(|p| p["testWaivers"][0]["seen"] == json!(true)).unwrap_or(false), "");
    let _ = std::fs::remove_file(flags.join("fail.flag"));
    let _ = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write t2.txt second task\n@runtests"}), |_| true);
    let r = be.run_tool(&pid, &sid, &json!({"tool": "sign_off", "summary": "second task accepted"}));
    t.check("sign_off goes through without a reason when the task's own sub-agent ran the tests and they passed", r["isError"] != json!(true) && proj(be, &pid)["testWaivers"].as_array().map(|a| a.len()).unwrap_or(0) == 1, r.to_string());

    // ---- Gemini: architect refused, private folders refused, not signed in detected
    let ga = repo.parent().unwrap().join("garch");
    let _ = std::fs::create_dir_all(&ga);
    let r = be.project_create("G arch", &ga.to_string_lossy(), &gemini("gemini-4-neon-high"), Some(&cloud_ok));
    t.check("Gemini: accepted as architect (any slot; no longer roster roles only)", r.as_ref().map(|p| p["orchestrator"]["provider"] == json!("gemini") || p["architect"]["provider"] == json!("gemini")).unwrap_or(false), format!("{:?}", r.as_ref().err()));
    if let Ok(p) = &r {
        let _ = be.project_delete(str_of(p, "id"));
    }
    let fp = forced_root.join("prog1");
    let lp = be.project_create("Private", &fp.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), None);
    let lp_id = lp.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    let r1 = be.project_add_role(&lp_id, &json!({"name": "G", "model": gemini("gemini-4-neon-low"), "maxCopies": 1, "permission": "read"}));
    let r2 = be.project_update(&lp_id, &json!({"boundary": cloud_ok.clone()}));
    t.check(
        "Gemini: a project under the private folders list refuses a Gemini role (and cannot be made cloud-ok)",
        lp.is_ok() && r1.as_ref().err().map(|e| e.contains("local-only")).unwrap_or(false) && r2.as_ref().map(|p| p["boundary"]["mode"] == json!("local-only")).unwrap_or(true),
        format!("{:?} {:?} {:?}", lp.as_ref().err(), r1.err(), r2.map(|p| p["boundary"].clone())),
    );
    if !lp_id.is_empty() {
        let _ = be.project_delete(&lp_id);
    }
    let agy_log = fb.join("fake-agy.jsonl");
    let gs = be.gemini_check();
    let cat = be.catalogue();
    let gc: Vec<&Value> = cat.iter().filter(|m| m["provider"] == json!("gemini")).collect();
    t.check(
        "Gemini: not signed in is detected (agy login --status exit code) and shown on both Gemini models",
        gs["state"] == json!("not-signed-in") && str_of(&gs, "text") == crate::gemini::NOT_SIGNED_IN && gc.len() == 2 && gc.iter().all(|m| m["signin"] == json!("not-signed-in") && m["badge"] == json!("cloud")),
        format!("{} {:?}", gs, gc.first()),
    );
    let checks = lines_of(&agy_log);
    t.check(
        "Gemini: the sign-in check sends no prompt, with no Google/Gemini key in the CLI's environment",
        checks.iter().any(|r| r["argv"] == json!(["login", "--status"]) && r["envKey"] == json!(false)) && !checks.iter().any(|r| r["argv"].as_array().map(|a| a.contains(&json!("-p"))).unwrap_or(false)),
        format!("{:?}", checks),
    );
    let groster = json!([
        {"name": "coder", "model": claude("claude-sonnet-5-5"), "maxCopies": 2, "permission": "write", "job": "writes code"},
        {"name": "gread", "model": gemini("gemini-4-neon-low"), "maxCopies": 1, "permission": "read", "job": "reads"},
        {"name": "gwrite", "model": gemini("gemini-4-neon-high"), "maxCopies": 1, "permission": "write", "job": "writes"},
        {"name": "grun", "model": gemini("gemini-4-neon-low"), "maxCopies": 1, "permission": "run", "job": "runs commands"}
    ]);
    let r = be.project_set_roster(&pid, groster.as_array().unwrap());
    t.check("Gemini roles in the roster of a cloud-ok project listing Gemini", r.is_ok(), format!("{:?}", r.err()));
    let (r, _) = call_with(be, ev, lead(), json!({"tool": "ask", "role": "gread", "question": "@say hello"}), |_| true);
    t.check(
        "Gemini: a Gemini role does not start while the CLI is not signed in (and nothing is sent)",
        str_of(&r, "text").contains("not signed in") && !lines_of(&agy_log).iter().any(|r| r["argv"].as_array().map(|a| a.contains(&json!("-p"))).unwrap_or(false)),
        str_of(&r, "text"),
    );

    // ---- signed in; the canary fails when the CLI ignores the hook, so no Gemini role starts
    std::fs::write(ahome.join("signed-in"), "x").ok();
    unsafe { std::env::set_var("FAKE_AGY_NOHOOK", "1") };
    let gs = be.gemini_check();
    let (r, _) = call_with(be, ev, lead(), json!({"tool": "ask", "role": "gread", "question": "@say hello"}), |_| true);
    let canary_runs: Vec<Value> = lines_of(&agy_log).into_iter().filter(|r| r["argv"].as_array().map(|a| a.contains(&json!("-p"))).unwrap_or(false)).collect();
    t.check(
        "Gemini canary FAIL: when the CLI does not run the gate (the canary file's content came back), the role does not start",
        gs["state"] == json!("signed-in") && str_of(&r, "text").contains("gate canary failed") && canary_runs.len() == 1 && str_of(&canary_runs[0], "cwd").contains("canary") && last_sub(be, &pid, "gread")["sid"].is_null(),
        format!("{} / {} runs", str_of(&r, "text"), canary_runs.len()),
    );
    let cdir = cfg.state_dir.join("gemini").join("canary");
    t.check("Gemini canary: its scratch folder is removed after the run", std::fs::read_dir(&cdir).map(|d| d.count() == 0).unwrap_or(true), cdir.display().to_string());
    unsafe { std::env::remove_var("FAKE_AGY_NOHOOK") };
    let _ = be.gemini_check();

    // ---- a Gemini reader: reads inside allowed, outside / unknown tools / writes denied; the canary passes first
    let outside = repo.parent().unwrap().join("outside").join("secret.txt");
    let (r, cards) = call_with(
        be,
        ev,
        lead(),
        json!({"tool": "ask", "role": "gread", "question": format!("@read inside.txt\n@read {}\n@tool weird_tool {{}}\n@write x.txt nope\n@bash echo hi", outside.display())}),
        |_| true,
    );
    let rep = str_of(&r, "text").to_string();
    let gr = last_sub(be, &pid, "gread");
    t.check(
        "Gemini canary PASS, then the reader runs: a read inside its folder is allowed",
        gr["status"] == json!("done") && rep.contains("read: inside"),
        format!("{} {}", rep, gr["status"]),
    );
    t.check(
        "Gemini gate: a read outside the folder, an unknown tool, a write and a command from a read role are all denied (no card)",
        rep.contains("read refused") && !rep.contains("OUTSIDE-SECRET-42") && rep.contains("weird_tool refused") && rep.contains("write refused") && rep.contains("command refused") && cards.is_empty() && !repo.join("x.txt").exists(),
        &rep,
    );
    let hist = be.sub_open(str_of(&gr, "id")).map(|v| v["history"].to_string()).unwrap_or_default();
    t.check(
        "Gemini: the sub-agent's page shows each gate decision as a tool call (allowed, denied with the reason)",
        hist.contains("Allowed by Vabrik's gate") && hist.contains("DENIED by Vabrik's gate") && hist.contains("weird_tool"),
        hist.chars().take(600).collect::<String>(),
    );
    let pr = proj(be, &pid);
    let geg: Vec<Value> = pr["egress"].as_array().map(|a| a.iter().filter(|e| e["model"]["provider"] == json!("gemini")).cloned().collect()).unwrap_or_default();
    let eg_text: String = geg.iter().map(|e| be.project_egress_text(&pid, e["n"].as_u64().unwrap_or(0)).map(|v| str_of(&v, "text").to_string()).unwrap_or_default()).collect::<Vec<_>>().join("\n");
    t.check(
        "Gemini egress log: the prompt and each file the gate let it read are logged (provider gemini, role, model label); the refused file is not",
        geg.iter().any(|e| e["kind"] == json!("prompt") && e["role"] == json!("gread")) && geg.iter().any(|e| e["kind"] == json!("file-read")) && geg.iter().all(|e| str_of(e, "modelLabel").starts_with("Gemini 4 Neon")) && eg_text.contains("inside") && !eg_text.contains("OUTSIDE-SECRET-42"),
        format!("{:?}", geg.iter().map(|e| (e["kind"].clone(), e["modelLabel"].clone())).collect::<Vec<_>>()),
    );
    let gate_logs: String = std::fs::read_dir(cfg.state_dir.join("gemini").join("logs")).map(|d| d.flatten().map(|e| std::fs::read_to_string(e.path()).unwrap_or_default()).collect::<Vec<_>>().join("\n")).unwrap_or_default();
    t.check(
        "Gemini gate log: every decision is logged (allow and deny, with the tool)",
        gate_logs.contains("\"decision\":\"deny\"") && gate_logs.contains("\"decision\":\"allow\"") && gate_logs.contains("weird_tool"),
        gate_logs.chars().take(300).collect::<String>(),
    );
    t.check(
        "Gemini usage: the CLI's token counts are recorded on the sub-agent (no price from the CLI: cost unknown)",
        gr["usage"]["total"].as_u64().unwrap_or(0) >= 450 && gr["usage"]["costUnknown"] == json!(true),
        gr["usage"].to_string(),
    );
    let agy_runs: Vec<Value> = lines_of(&agy_log).into_iter().filter(|r| r["argv"].as_array().map(|a| a.contains(&json!("-p"))).unwrap_or(false)).collect();
    let last = agy_runs.last().cloned().unwrap_or(json!({}));
    let a = last["argv"].to_string();
    t.check(
        "Gemini CLI flags: --model, --print-timeout, --output-format json, -p; never --sandbox or skip-permissions; no key in the environment",
        a.contains("\"--model\",\"gemini-4-neon-low\"") && a.contains("--print-timeout") && a.contains("\"--output-format\",\"json\"") && !a.contains("sandbox") && !a.contains("dangerously") && agy_runs.iter().all(|r| r["envKey"] == json!(false)),
        a,
    );

    // ---- a Gemini writer: its writes and edits go through cards that show the change, in its own worktree; run_tests
    let (r, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "gwrite", "task": "@write g.txt from gemini\n@edit inside.txt inside|GEMINI-EDIT\n@write ../escape.txt nope\n@runtests"}), |_| true);
    let gw = last_sub(be, &pid, "gwrite");
    let wt = PathBuf::from(str_of(&gw["worktree"], "path"));
    let gwr = cards.iter().find(|c| c["tool"] == json!("write")).cloned().unwrap_or(json!({}));
    let ged = cards.iter().find(|c| c["tool"] == json!("edit")).cloned().unwrap_or(json!({}));
    let (wl, ww) = crate::ui::convo::approval_view("write", &gwr["input"]);
    let (el, ew) = crate::ui::convo::approval_view("edit", &ged["input"]);
    t.check(
        "Gemini writer: its write and edit each went through a Vabrik card that shows the change (CodeContent, ReplacementChunks)",
        cards.len() == 2 && hl(&wl, '+', "from gemini") && ww.is_none() && hl(&el, '-', "inside") && hl(&el, '+', "GEMINI-EDIT") && ew.is_none(),
        format!("{} cards {:?} {:?}", cards.len(), wl, el),
    );
    let changed: Vec<String> = gw["changed"].as_array().map(|a| a.iter().map(|c| str_of(c, "path").to_string()).collect()).unwrap_or_default();
    t.check(
        "Gemini writer: works in its own worktree (the owner's folder untouched), a write outside it is denied, the gate file is not committed",
        gw["status"] == json!("done") && wt.join("g.txt").is_file() && !repo.join("g.txt").exists() && !repo.parent().unwrap().join("escape.txt").exists() && changed.contains(&"g.txt".to_string()) && !changed.iter().any(|c| c.contains(".agents")) && str_of(&r, "text").contains("write refused"),
        format!("{:?} {}", changed, str_of(&r, "text")),
    );
    let gt = task_of(be, &pid, &gw);
    let gtr = gt["tests"].as_array().and_then(|a| a.last()).cloned().unwrap_or(json!({}));
    t.check(
        "run_tests from a Gemini sub-agent (through the gate): Vabrik ran the owner's command in its worktree and recorded it on its board task",
        gtr["by"] == json!("gwrite") && gtr["pass"] == json!(true) && same_path(Path::new(str_of(&gtr, "cwd")), &wt) && str_of(&r, "text").contains("tests: run_tests PASSED"),
        format!("{} / {}", gtr, str_of(&r, "text")),
    );

    // ---- a Gemini run role: a command goes through a card; git push is refused without one
    let (r, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "grun", "task": "@bash echo hi-from-gemini\n@bash git push origin main"}), |_| true);
    t.check(
        "Gemini run role: a command runs only after its card; git push is refused by the gate without a card",
        cards.len() == 1 && cards[0]["tool"] == json!("bash") && str_of(&cards[0]["input"], "command").contains("hi-from-gemini") && str_of(&r, "text").contains("ran: hi-from-gemini") && str_of(&r, "text").contains("command refused"),
        format!("{} cards: {}", cards.len(), str_of(&r, "text")),
    );
    let on = be.chat_set(&sid, None, None, Some(crate::freedom::Freedom::Plus)).is_ok();
    let (r, cards) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "grun", "task": "@bash git tag by-gemini"}), |_| true);
    let off = be.chat_set(&sid, None, None, Some(crate::freedom::Freedom::Manual)).is_ok();
    t.check("Gemini run role: in the team of a chat on Auto+ git's own commands go", on && off && cards.is_empty() && repo.join(".git").join("refs").join("tags").join("by-gemini").is_file(), format!("{} cards: {}", cards.len(), str_of(&r, "text")));
    let mut denied = 0;
    let (r, _) = call_with(be, ev, lead(), json!({"tool": "delegate", "role": "grun", "task": "@bash echo should-not-run"}), |_| {
        denied += 1;
        false
    });
    t.check("Gemini run role: a denied card means the command does not run", denied == 1 && str_of(&r, "text").contains("command refused") && !str_of(&r, "text").contains("ran: should-not-run"), str_of(&r, "text"));
    let _ = cards;
}
