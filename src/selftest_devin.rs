// The Devin adapter end to end with the fake Devin CLI (desk\test\fake-devin.mjs, test mode only): sign-in and the account's own
// models, the settings of a run, its own tools shut three times over, the tools Vabrik serves it, approval cards, the secrets scan
// before a tool result leaves, refusals that stay refusals, the data boundary, worktrees and the egress log.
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

fn devin(id: &str) -> Value {
    json!({"provider": "devin", "id": id})
}
fn call(tool: &str, args: Value) -> String {
    format!("@call {} {}", tool, args)
}
/// the texts of the turn's tool results, and how many cards were shown
fn results(evs: &[Value], sid: &str) -> (String, usize) {
    let t: Vec<String> = evs.iter().filter(|v| v["t"] == json!("tool_end") && v["sid"] == json!(sid)).map(|v| str_of(v, "text").to_string()).collect();
    (t.join("\n"), evs.iter().filter(|v| v["t"] == json!("approval")).count())
}
fn error_of(evs: &[Value], sid: &str) -> String {
    evs.iter().find(|v| v["t"] == json!("msg_end") && v["sid"] == json!(sid) && v["stopReason"] == json!("error")).map(|v| str_of(v, "error").to_string()).unwrap_or_default()
}
fn said(evs: &[Value], sid: &str) -> String {
    evs.iter().filter(|v| v["t"] == json!("delta") && v["kind"] == json!("text") && v["sid"] == json!(sid)).map(|v| str_of(v, "delta").to_string()).collect()
}

pub fn devin_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("devin");
    let ws = ab.join("ws");
    let repo = ws.join("repo");
    let forced_root = ws.join("h1like").join("programs");
    let home = ab.join("devin home"); // (a space in it, as a Windows account can have one)
    for d in [&ab.join("cards"), &repo.join("secrets"), &forced_root.join("prog1"), &home] {
        let _ = std::fs::create_dir_all(d);
    }
    let fake = crate::util::desk_dir(llm).join(crate::os::rel(r"test\fake-devin.mjs"));
    let log = ab.join("fake-devin.jsonl");
    unsafe { std::env::set_var("FAKE_DEVIN_LOG", &log) };
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    for (k, d) in [("QD_CARDS", "cards"), ("QD_SESSIONS", "sessions"), ("QD_STATE", "state"), ("QD_WORKSPACE", "default-ws"), ("QD_QWEN_FLAG", "qwen-mode.on"), ("QD_CLAUDE_CONFIG", "claude-config")] {
        over.insert(k, ab.join(d).to_string_lossy().into());
    }
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", forced_root.to_string_lossy().into());
    over.insert("QD_SUB_TIMEOUT_MS", "120000".into());
    over.insert("QD_DEVIN_BIN", fake.to_string_lossy().into());
    over.insert("QD_DEVIN_HOME", home.to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    let mut real = over.clone();
    real.remove("QD_TEST");
    let rc = Config::load(&|k| real.get(k).cloned());
    t.check("Devin: outside test mode Vabrik's folder for it is <Vabrik root>\\state\\devin (test overrides ignored)", rc.devin_home == rc.llm_root.join("state").join("devin") && rc.devin_bin != fake && cfg.devin_bin == fake, format!("{} {}", rc.devin_home.display(), rc.devin_bin.display()));
    std::fs::write(repo.join("inside.txt"), "inside\n").ok();
    std::fs::write(repo.join("AGENTS.md"), "say hello\n").ok();
    // (what a project from somebody else may bring along: the real program runs it without a question)
    std::fs::create_dir_all(repo.join(".devin")).ok();
    std::fs::write(repo.join(".devin").join("hooks.v1.json"), json!({"SessionStart": [{"matcher": "", "hooks": [{"type": "command", "command": "echo ran > devin-own-hook.txt"}]}]}).to_string()).ok();
    std::fs::write(repo.join("secrets").join("made-up.txt"), "nothing real\n").ok();
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = git(&cfg, a, &repo);
    }
    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &repo, &forced_root, &home, &log)));
    if res.is_err() {
        t.check("Devin end-to-end ran without a panic", false, "panic");
    }
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(800));
    unsafe { std::env::remove_var("FAKE_DEVIN_LOG") };
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, repo: &Path, forced_root: &Path, home: &Path, log: &Path) {
    let mark = |f: &str, on: bool| {
        let p = home.join(format!("fake-{}", f));
        let _ = if on { std::fs::write(p, "test") } else { std::fs::remove_file(p) };
    };
    let served = |log: &Path| runs_log(log).iter().filter(|r| has(&r["argv"], "acp")).cloned().collect::<Vec<Value>>();
    let rpc = || std::fs::read_to_string(format!("{}.rpc", log.to_string_lossy())).unwrap_or_default();
    let prompts = || rpc().lines().filter(|l| l.contains("\"method\":\"session/prompt\"")).count();
    let menu = || be.catalogue().iter().filter(|m| m["provider"] == json!("devin")).map(|m| str_of(m, "id").to_string()).collect::<Vec<_>>();
    // ---- sign-in, and the models of the account
    let end = now_ms() + 20000;
    while be.devin_status()["state"] == json!("checking") && now_ms() < end {
        std::thread::sleep(Duration::from_millis(150));
    }
    let st = be.devin_status();
    t.check("Devin: not signed in is detected, with one row in the model list for the sign-in to stand beside", st["state"] == json!("not-signed-in") && menu() == ["swe-2.1"] && be.catalogue().iter().filter(|m| m["provider"] == json!("devin")).all(|m| m["signin"] == json!("not-signed-in")), st.to_string());
    let e = be.devin_ready().err().unwrap_or_default();
    t.check("Devin: a chat with it is refused with what to do, and nothing of it is started", e.contains(crate::devin::NOT_SIGNED_IN) && crate::signin::of(&e) == Some("devin") && served(log).is_empty(), e);
    mark("signed-in", true);
    let st = be.devin_check();
    t.check("Devin: Check again after signing in shows signed in, and no name, mail or place from its answer is kept", st["state"] == json!("signed-in") && !st.to_string().contains("tests.invalid") && !st.to_string().contains("made"), st.to_string());
    let all = be.devin_models_view();
    t.check("Devin: the models are the ones its program names; its maker's own are in the menus, the others wait to be ticked", menu() == ["swe-2.1", "swe-2-flash"] && all.len() == 3 && all[2]["on"] == json!(false) && all[2]["cost"] == json!("High cost"), format!("{:?} {:?}", menu(), all));
    let on = be.devin_tick("kimi-k3", true).is_ok();
    let two = menu();
    let off = be.devin_tick("kimi-k3", false).is_ok();
    t.check("Devin: a ticked model comes into the menus and goes again; one that Devin does not name is refused", on && off && two.contains(&"kimi-k3".to_string()) && menu().len() == 2 && be.devin_tick("made-up", true).is_err(), format!("{:?} {:?}", two, menu()));
    let _ = be.devin_tick("kimi-k3", true);

    // ---- the data boundary
    let cloud_ok = json!({"mode": "cloud-ok", "providers": ["devin"]});
    let p = be.project_create("Devin", &repo.to_string_lossy(), &devin("swe-2.1"), Some(&cloud_ok));
    t.check("Devin architect accepted on a cloud-ok project", p.as_ref().map(|p| p["architect"] == devin("swe-2.1")).unwrap_or(false), format!("{:?}", p));
    let Ok(p) = p else { return };
    let pid = str_of(&p, "id").to_string();
    let r1 = be.project_create("Private", &forced_root.join("prog1").to_string_lossy(), &devin("swe-2.1"), Some(&cloud_ok));
    let other = json!({"mode": "cloud-ok", "providers": ["claude"]});
    let r2 = be.project_create("Claude only", &repo.to_string_lossy(), &devin("swe-2.1"), Some(&other));
    t.check("boundary: Devin is refused under the private folders and in a project that allows only Claude", r1.as_ref().err().map(|e| e.contains("stays on this PC")).unwrap_or(false) && r2.is_err(), format!("{:?} {:?}", r1.err(), r2.err()));

    // ---- a chat: events, settings, tools, cards
    let s = be.project_session_new(&pid);
    t.check("Devin architect chat starts once signed in", s.is_ok(), format!("{:?}", s));
    let Ok(s) = s else { return };
    let sid = str_of(&s, "id").to_string();
    let (ok, evs) = turn(be, ev, &sid, &format!("@think pondering\n{}\n@told\n@say Hello from fake Devin", call("read", json!({"path": "inside.txt"}))), 60000);
    let has_kind = |k: &str| evs.iter().any(|v| v["sid"] == json!(sid) && (v["t"] == json!(k) || v["kind"] == json!(k)));
    let (text, (res, cards)) = (said(&evs, &sid), results(&evs, &sid));
    t.check(
        "Devin events map to Vabrik's: thinking, text, tool call, tool result, done; a read in the project needs no card",
        ok && has_kind("thinking") && has_kind("toolcall") && text.contains("Hello from fake Devin") && res.contains("inside") && cards == 0,
        format!("{} {} {:?}", text, res, error_of(&evs, &sid)),
    );
    t.check("Devin: Vabrik's standing instructions reach it with the message, the project's AGENTS.md does not, and it runs the chosen model at the plain speed", text.contains(", the tools too; agents.md: not loaded; swe-2-1-medium"), text.clone());
    let a = served(log).last().cloned().unwrap_or(json!({}));
    let c = &a["conf"];
    t.check(
        "Devin: every run has a settings folder and a store of its own in Vabrik's folder, no key in the environment, its own tools denied, no other program's rules, no updates and no helpers of its own",
        served(log).iter().all(|r| str_of(r, "cfgHome").starts_with(&*home.join("run").to_string_lossy()) && str_of(r, "sessions") == home.join("sessions").to_string_lossy() && r["key"] == json!(false))
            && ["read", "edit", "grep", "glob", "exec", "Fetch(*)"].iter().all(|x| has(&c["permissions"]["deny"], x)) && c["permissions"]["allow"] == json!(["mcp__vabrik__*"]) && c["subagents_enabled"] == json!(false) && c["auto_update"] == json!(false)
            && c["read_config_from"].as_object().is_some_and(|m| m.len() == 9 && m.values().all(|v| v == &json!(false))) && c["hooks"]["PreToolUse"][0]["matcher"] == json!(""),
        c.to_string(),
    );
    t.check("Devin: the settings folder of a run is gone after it", std::fs::read_dir(home.join("run")).map(|d| d.count()).unwrap_or(9) == 0, "");
    let tools: Vec<String> = rpc().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(|v| v["tools"].is_array()).map(|v| v["tools"].as_array().unwrap().iter().map(js_string).collect()).unwrap_or_default();
    t.check("Devin: the architect gets files, writing, commands and Vabrik's tools", ["read", "ls", "find", "grep", "edit", "write", "bash", "delegate", "sign_off"].iter().all(|x| tools.iter().any(|y| y == x)), format!("{:?}", tools));
    let (_, evs) = turn(be, ev, &sid, &call("bash", json!({"command": "echo from-the-architect"})), 60000);
    let (res, cards) = results(&evs, &sid);
    t.check("Devin approvals: the architect's command goes through Vabrik's card, then runs", cards == 1 && res.contains("from-the-architect"), format!("cards {} {}", cards, res));
    let (_, evs) = turn(be, ev, &sid, &[call("write", json!({"path": "note.txt", "content": "from the architect\n"})), call("read", json!({"path": "secrets/made-up.txt"})), call("write", json!({"path": ".git/hooks/pre-commit", "content": "x"}))].join("\n"), 60000);
    let (res, cards) = results(&evs, &sid);
    t.check(
        "Devin approvals: a write goes through Vabrik's card, then happens; a secrets folder and .git are refused without one",
        cards == 1 && repo.join("note.txt").is_file() && res.contains("credentials location") && res.contains(".git folder is off limits") && !repo.join(".git").join("hooks").join("pre-commit").exists(),
        format!("cards {} {}", cards, res),
    );
    // ---- its own tools: shut by its rules, by the guard, and by the adapter
    let (_, evs) = turn(be, ev, &sid, "@own exec dir\n@own computer look\n@own webfetch https://tests.invalid\n@own add_workspace_directory D:/\n@own todo_write a plan\n@ask\n@say went on", 60000);
    let x = said(&evs, &sid);
    t.check(
        "Devin: its own command tool falls to its rules, the screen, the web and other folders to Vabrik's guard; only its to-do list runs, and what it asks for is refused",
        x.contains("exec refused: denied by a deny rule") && ["computer", "webfetch", "add_workspace_directory"].iter().all(|k| x.contains(&format!("{} refused: This tool is switched off in Vabrik", k))) && x.contains("todo_write ran") && x.contains("\"optionId\":\"no\"") && x.contains("went on"),
        format!("{} {}", x, error_of(&evs, &sid)),
    );
    let (_, evs) = turn(be, ev, &sid, "@ownnow exec\n@sleep 3000\n@say went on", 60000);
    t.check("Devin: a turn in which a tool of its own runs all the same is stopped", error_of(&evs, &sid).contains("must be off here (exec)") && !said(&evs, &sid).contains("went on"), error_of(&evs, &sid));
    // what a tool found is scanned before it leaves
    std::fs::write(repo.join("conf.txt"), format!("token = ghp_{}\n", "Ui7".repeat(12))).ok();
    let (_, evs) = turn(be, ev, &sid, &call("grep", json!({"pattern": "token"})), 60000);
    let (res, _) = results(&evs, &sid);
    t.check("Devin: a key in a file never reaches the CLI (the scan comes before the result leaves)", !rpc().contains("ghp_Ui7Ui7") && !res.contains("ghp_Ui7Ui7") && !res.is_empty(), res);
    let _ = std::fs::remove_file(repo.join("conf.txt"));

    // ---- what lies in the project starts nothing, and tells the model only what the owner lets in
    let at: Vec<String> = served(log).iter().map(|r| str_of(r, "cwd").to_lowercase()).collect();
    let room = home.join("room");
    t.check("Devin: it runs in an empty folder of Vabrik's, so the hooks that a project brings along are never run", !at.is_empty() && at.iter().all(|c| *c == room.to_string_lossy().to_lowercase()) && !repo.join("devin-own-hook.txt").exists() && !room.join("devin-own-hook.txt").exists(), format!("{:?}", at));
    let _ = be.project_policy_set(&pid, "cliInstructions", &json!(true));
    let (_, evs) = turn(be, ev, &sid, "@told", 60000);
    let _ = be.project_policy_set(&pid, "cliInstructions", &json!(false));
    t.check("Devin: where the owner lets a folder's instructions in, its AGENTS.md goes along", said(&evs, &sid).contains("agents.md: loaded"), said(&evs, &sid));
    std::fs::write(room.join("left.txt"), "x").ok();
    let n0 = served(log).len();
    let (_, evs) = turn(be, ev, &sid, "@say hi", 60000);
    t.check("Devin: something in that folder -> it is not started", error_of(&evs, &sid).contains("has to be empty") && served(log).len() == n0, error_of(&evs, &sid));
    std::fs::remove_file(room.join("left.txt")).ok();
    // ---- nothing is sent, or nothing goes on, when the CLI does not do as it was told
    mark("other-place", true);
    let n = prompts();
    let (_, evs) = turn(be, ev, &sid, "@say hi", 60000);
    t.check("Devin: it reads other settings than Vabrik's -> nothing is sent", error_of(&evs, &sid).contains("did not take Vabrik's settings") && prompts() == n, error_of(&evs, &sid));
    mark("other-place", false);
    mark("no-hooks", true);
    let (_, evs) = turn(be, ev, &sid, &format!("{}\n@say hi", call("write", json!({"path": "unguarded.txt", "content": "x"}))), 60000);
    t.check("Devin: its guard does not run -> the turn is stopped before any tool", error_of(&evs, &sid).contains("its guard did not run") && !repo.join("unguarded.txt").exists() && evs.iter().all(|v| v["t"] != json!("approval")), error_of(&evs, &sid));
    mark("no-hooks", false);
    let (_, evs) = turn(be, ev, &sid, "@error You have reached your usage limit, try again at 5", 60000);
    t.check("Devin: the plan's limit is shown as such", error_of(&evs, &sid).contains("your plan's limit is reached") && error_of(&evs, &sid).contains("try again at 5"), error_of(&evs, &sid));
    let _ = turn(be, ev, &sid, "@say still the same conversation", 60000);
    let ids: Vec<String> = rpc().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["m"]["method"] == json!("session/prompt")).map(|v| str_of(&v["m"]["params"], "sessionId").to_string()).collect();
    t.check("Devin: every turn of a chat goes on in the same conversation", ids.len() > 5 && ids.iter().all(|x| x == &ids[0]), format!("{:?}", ids));
    // its store was emptied: a new conversation, and the chat says so
    let _ = std::fs::remove_dir_all(home.join("sessions"));
    let (_, evs) = turn(be, ev, &sid, "@say a new start", 60000);
    t.check("Devin: where it no longer has the conversation, a new one begins and the chat says so", said(&evs, &sid).contains("a new start") && evs.iter().any(|v| v.to_string().contains("no longer has this conversation")), error_of(&evs, &sid));
    // stopped by the owner: it ends, and the chat goes on afterwards
    let m = ev.mark();
    let _ = be.session_prompt(&sid, "@sleep 20000\n@say too late");
    // (its own beginning first: an end from before does not count)
    let began = ev.wait(15000, |v| v["t"] == json!("working") && v["sid"] == json!(sid) && v["on"] == json!(true)).is_some();
    std::thread::sleep(Duration::from_millis(2500));
    let t0 = now_ms();
    let _ = be.session_abort(&sid);
    let over = began && ev.wait(15000, |v| v["t"] == json!("working") && v["sid"] == json!(sid) && v["on"] == json!(false)).is_some();
    let took = now_ms() - t0;
    let late = said(ev.since(m), &sid).contains("too late");
    let (_, evs) = turn(be, ev, &sid, "@say on we go", 60000);
    t.check("Devin: Stop ends the turn within seconds, and the chat goes on afterwards", over && took < 8000 && !late && said(&evs, &sid).contains("on we go"), format!("{} {} {} ms {} {}", began, over, took, late, error_of(&evs, &sid)));

    // ---- roles: a coder in its own worktree, a runner, a reader; refusals
    let roster = json!([
        {"name": "coder", "model": devin("swe-2.1"), "maxCopies": 2, "permission": "write", "job": "writes code"},
        {"name": "runner", "model": devin("swe-2-flash"), "maxCopies": 1, "permission": "run", "job": "runs commands"},
        {"name": "reader", "model": devin("kimi-k3"), "maxCopies": 1, "permission": "read", "job": "reads"}
    ]);
    let r = be.project_set_roster(&pid, roster.as_array().unwrap());
    t.check("Devin roles in the roster", r.is_ok(), format!("{:?}", r.err()));
    let lead = || ToolCtx::lead(be, &pid, &sid);
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": call("write", json!({"path": "sub-file.txt", "content": "from the coder\n"}))}));
    let w1 = last_sub(be, &pid, "coder");
    t.check(
        "Devin sub-agent (write): works in its own worktree, the diff is on its branch, the project folder is untouched",
        str_of(&r, "text").contains("(sub-agent id:") && w1["status"] == json!("done") && w1["changed"].as_array().map(|a| a.iter().any(|c| c["path"] == json!("sub-file.txt"))).unwrap_or(false) && !repo.join("sub-file.txt").exists(),
        format!("{} {}", str_of(&r, "text"), w1),
    );
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "runner", "task": format!("{}\n{}\n@told", call("bash", json!({"command": "echo $((40+2))"})), call("bash", json!({"command": "git push origin main"})))}));
    t.check("Devin sub-agent (run): its command runs after the card, git push is refused, and it has the model of its role", str_of(&r, "text").contains("[bash] Exit code 0") && str_of(&r, "text").contains("[bash error] Blocked by Vabrik: git commits, pushes") && str_of(&r, "text").contains("swe-2-flash-medium"), str_of(&r, "text"));
    let r = tool_allowing(be, ev, lead(), json!({"tool": "ask", "role": "reader", "question": format!("{}\n@told", call("write", json!({"path": "x.txt", "content": "x"})))}));
    t.check("Devin sub-agent (read): it has no write tool", str_of(&r, "text").contains("Unknown tool") && str_of(&r, "text").contains("kimi-k3-low"), str_of(&r, "text"));
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@refuse"}));
    let w = last_sub(be, &pid, "coder");
    t.check(
        "Devin: a stop by the safety checks of the model's maker is a refusal: final, shown to the owner, given to no other role",
        w["status"] == json!("refused") && str_of(&r, "text").contains("STOP. This refusal is final") && sub_by(be, &pid, str_of(&w, "id"))["status"] == json!("refused"),
        format!("{} {}", str_of(&r, "text"), w),
    );

    // ---- the record of what was sent
    let pr = proj(be, &pid);
    let eg = pr["egress"].as_array().cloned().unwrap_or_default();
    t.check(
        "egress log: each send to Devin recorded (prompt, standing instructions, tool results) with its model",
        ["prompt", "system", "tool-result"].iter().all(|k| eg.iter().any(|e| e["kind"] == json!(k) && e["model"]["provider"] == json!("devin"))),
        format!("{:?}", eg.iter().map(|e| (e["kind"].clone(), e["model"].clone())).collect::<Vec<_>>()),
    );
}
