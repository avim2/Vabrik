// A project's tests run by themselves (tested.rs, finds.rs), end to end: the real agent, a git folder with a test script of its own, and
// the stand-in for Claude as coder and as judge. The script fails for every .rs file that holds the word BROKEN, writes down each run
// outside of the project, and leaves a file behind. Part of ARCH.
use super::arch_t::{last_sub, proj, sub_by, tool_allowing};
use super::{wait_until, Ev, T};
use crate::arch::ToolCtx;
use crate::core::Backend;
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;

pub(super) const SCRIPT: &str = if cfg!(windows) { "run_tests.cmd" } else { "run_tests.sh" };

pub(super) fn script(count: &Path) -> String {
    if cfg!(windows) {
        format!("@echo off\r\nsetlocal\r\necho x>> \"{}\"\r\necho x> left-by-tests.txt\r\nset bad=0\r\nfor /f \"delims=\" %%f in ('findstr /s /m /c:\"BROKEN\" *.rs') do (echo test %%~nxf ... FAILED& set bad=1)\r\nif %bad%==0 echo all fine\r\nexit /b %bad%\r\n", count.display())
    } else {
        format!("echo x >> '{}'\necho x > left-by-tests.txt\nbad=0\nfor f in $(grep -rl BROKEN --include=*.rs .); do echo \"test $(basename $f) ... FAILED\"; bad=1; done\n[ $bad = 0 ] && echo all fine\nexit $bad\n", count.display())
    }
}

pub(super) fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ws: &Path, log: &Path) {
    let dir = ws.join("meadow");
    let count = ws.join("meadow-runs.txt");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("grass.rs"), "// grass\n").ok();
    let git = |a: &[&str]| crate::chain::git(cfg, a, &dir).map(|o| String::from_utf8_lossy(&o).into_owned());
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = git(a);
    }
    let claude = |id: &str| json!({"provider": "claude", "id": id});
    let p = be.project_create("Meadow", &dir.to_string_lossy(), &claude("claude-opus-5-5"), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})));
    t.check("tested: a project with a coder and a judge", p.is_ok(), format!("{:?}", p.as_ref().err()));
    let Ok(p) = p else { return };
    let pid = str_of(&p, "id").to_string();
    let team = json!([
        {"name": "coder", "model": claude("claude-sonnet-5-5"), "maxCopies": 2, "permission": "write", "job": "writes code", "remembers": false},
        {"name": "judge", "model": claude("claude-opus-5-5"), "maxCopies": 1, "permission": "read", "job": "judges"}
    ]);
    let _ = be.project_set_roster(&pid, team.as_array().unwrap());
    let _ = be.project_queue_mode(&pid, "auto");
    let Ok(s) = be.project_session_new(&pid) else {
        t.check("tested: the architect's chat is there", false, "");
        return;
    };
    let sid = str_of(&s, "id").to_string();
    let lead = || ToolCtx::lead(be, &pid, &sid);
    let prompts = || std::fs::read_to_string(format!("{}.prompts", log.display())).unwrap_or_default();
    let queued = |sub: &str| proj(be, &pid)["queue"]["items"].as_array().into_iter().flatten().find(|i| i["sub"] == json!(sub)).cloned();
    let runs = || std::fs::read_to_string(&count).unwrap_or_default().lines().count();
    let judges = || proj(be, &pid)["subs"].as_array().into_iter().flatten().filter(|s| s["role"] == json!("judge")).count();
    let give = |ev: &mut Ev, task: &str, tid: Option<&str>| {
        let mut p = json!({"tool": "delegate", "role": "coder", "task": task});
        if let Some(x) = tid {
            p["board_id"] = json!(x);
        }
        let r = tool_allowing(be, ev, lead(), p);
        (str_of(&r, "text").to_string(), last_sub(be, &pid, "coder"))
    };
    let applied = |s: &Value| wait_until(30000, || sub_by(be, &pid, str_of(s, "id"))["applied"].is_object());

    // ---- no tests yet: nothing runs, and the coder is told to bring some
    let n0 = prompts().len();
    let (text, a) = give(ev, "@write lily.rs // white", None);
    let told = prompts()[n0..].to_string();
    t.check("tested: where there are none yet nothing runs, and whoever writes code is told to bring tests without asking", a["tested"].is_null() && !text.contains("(Tests:") && told.contains("this project has none yet") && told.contains("without asking anybody"), format!("{} {}", text, a["tested"]));
    applied(&a);

    // ---- a script of the project's own is found, and runs without a card
    std::fs::write(dir.join(SCRIPT), script(&count)).ok();
    let _ = git(&["add", "-A"]);
    let _ = git(&["commit", "-q", "-m", "tests"]);
    let m = ev.mark();
    let (text, b) = give(ev, "@write frog.rs // green", None);
    let asked: Vec<String> = ev.since(m).iter().filter(|v| v["t"] == json!("approval")).map(|v| v.to_string()).filter(|v| v.contains(SCRIPT)).collect();
    let conf = proj(be, &pid)["tests"].clone();
    t.check("tested: the project's own script is found and runs by itself, without a card", b["tested"]["state"] == json!("pass") && conf["by"] == json!("found") && str_of(&conf, "cmd").contains(SCRIPT) && text.contains("(Tests: passed") && asked.is_empty(), format!("{} {} {:?} {}", b["tested"], conf, asked, text));
    let inn = applied(&b);
    t.check("tested: the merge queue does not run them again on the very same files", inn && dir.join("frog.rs").is_file() && runs() == 1, format!("{} runs, {:?}", runs(), queued(str_of(&b, "id"))));
    let tree = git(&["ls-tree", "-r", "--name-only", str_of(&b["worktree"], "branch")]).unwrap_or_default();
    t.check("tested: what the tests leave behind is no part of the work", tree.contains("frog.rs") && !tree.contains("left-by-tests") && !dir.join("left-by-tests.txt").exists(), tree);

    // ---- what fails goes back to the same worker, and only then to the judge
    let (n0, j0, r0) = (prompts().len(), judges(), runs());
    let (text, c) = give(ev, "@write heron.rs // BROKEN\n@then @write heron.rs // grey", None);
    let told = prompts()[n0..].to_string();
    let now = git(&["show", &format!("{}:heron.rs", str_of(&c["worktree"], "branch"))]).unwrap_or_default();
    t.check("tested: what fails goes back to the same worker, with what went wrong, and is put right before anybody judges it", told.matches("Vabrik ran this project's tests on your files").count() == 1 && told.contains("test heron.rs ... FAILED") && c["tested"]["state"] == json!("pass") && c["tested"]["round"] == json!(1) && now.contains("grey") && judges() == j0 + 1 && runs() == r0 + 2 && text.contains("after it put one thing right"), format!("{} {} {} runs {}", c["tested"], now, runs() - r0, text));
    applied(&c);

    // ---- it cannot do it: the piece stays out, no judge is asked, and the next try goes on from its files
    let (j0, r0) = (judges(), runs());
    let (text, d) = give(ev, "@write newt.rs // BROKEN\n@write toad.rs // brown", None);
    let (did, tid) = (str_of(&d, "id").to_string(), str_of(&d, "board").to_string());
    t.check("tested: the same thing wrong twice ends it: out of the folder and the queue, no judge asked, the architect told", d["tested"]["state"] == json!("fail") && judges() == j0 && queued(&did).is_none() && !dir.join("newt.rs").exists() && text.contains("still FAIL") && text.contains("test newt.rs ... FAILED") && runs() - r0 <= 2, format!("{} {} runs {}", d["tested"], runs() - r0, text));
    let r = be.run_tool(&pid, &sid, &json!({"tool": "sign_off", "summary": "done", "tasks": [tid]}));
    t.check("tested: a task whose tests fail is not signed off without a reason", r["isError"] == json!(true), str_of(&r, "text"));
    let (_, e) = give(ev, "@write newt.rs // striped", Some(&tid));
    let inn = applied(&e);
    t.check("tested: the next try goes on from those files, and goes in", e["after"] == json!(did) && e["tested"]["state"] == json!("pass") && inn && dir.join("toad.rs").is_file() && std::fs::read_to_string(dir.join("newt.rs")).is_ok_and(|x| x.contains("striped")), format!("{} {}", e["tested"], e["after"]));

    // ---- broken before: not this worker's fault
    std::fs::write(dir.join("old.rs"), "// BROKEN\n").ok();
    let _ = git(&["add", "-A"]);
    let _ = git(&["commit", "-q", "-m", "old"]);
    let (text, f) = give(ev, "@write moss.rs // soft", None);
    let inn = applied(&f);
    t.check("tested: what failed before this piece does not hold it up, and the architect hears of it", f["tested"]["state"] == json!("before") && f["tested"]["round"] == json!(0) && inn && text.contains("the same ones failed before this piece"), format!("{} {} {:?}", f["tested"], text, queued(str_of(&f, "id"))));
    let (_, g) = give(ev, "@write fern.rs // BROKEN\n@then @write fern.rs // tall", None);
    t.check("tested: something new that fails beside it still goes back", g["tested"]["state"] == json!("before") && g["tested"]["round"] == json!(1), g["tested"].to_string());
    applied(&g);

    // ---- words need no tests; and the owner's switch
    let r0 = runs();
    let (_, h) = give(ev, "@write notes.md about the meadow", None);
    t.check("tested: a piece without code runs nothing", h["tested"].is_null() && h["status"] == json!("done"), h["tested"].to_string());
    wait_until(20000, || queued(str_of(&h, "id")).is_some_and(|i| i["state"] != json!("queued") && i["state"] != json!("testing")));
    let r0 = runs().max(r0);
    let off = be.project_testing(&pid, false);
    let (text, i) = give(ev, "@write reed.rs // BROKEN", None);
    applied(&i);
    t.check("tested: switched off, nothing runs by itself, and what was found is forgotten", off.is_ok_and(|p| p["testing"] == json!("off") && p["tests"].is_null()) && i["tested"].is_null() && !text.contains("(Tests:") && runs() == r0, format!("{} {} runs", text, runs() - r0));
    // (nothing is broken from before)
    for f in ["old.rs", "reed.rs"] {
        std::fs::write(dir.join(f), "// whole\n").ok();
    }
    let _ = git(&["add", "-A"]);
    let _ = git(&["commit", "-q", "-m", "whole"]);
    stepping(t, be, ev, &pid, &give, &applied, &judges);
}
/// what keeps failing goes to a stronger model (stepup.rs)
#[allow(clippy::type_complexity)]
fn stepping(t: &mut T, be: &Backend, ev: &mut Ev, pid: &str, give: &dyn Fn(&mut Ev, &str, Option<&str>) -> (String, Value), applied: &dyn Fn(&Value) -> bool, judges: &dyn Fn() -> usize) {
    let coders = || proj(be, pid)["subs"].as_array().into_iter().flatten().filter(|s| s["role"] == json!("coder")).cloned().collect::<Vec<_>>();
    // ---- off, as in every team that was put together by hand
    let _ = be.project_testing(pid, true);
    let none = crate::stepup::on(&proj(be, pid));
    let n0 = coders().len();
    let (text, a) = give(ev, "@write crane.rs // BROKEN\n@model opus @write crane.rs // white", None);
    t.check("stepup: a team put together by hand has it off, and nobody takes over", !none && coders().len() == n0 + 1 && a["tested"]["state"] == json!("fail") && a["stepped"].is_null() && !text.contains("Stepped up"), format!("{} {}", none, text));
    // ---- its tests keep failing: the stronger one goes on from its files
    let on = be.project_stepup(pid, true);
    let (n0, j0, m) = (coders().len(), judges(), ev.mark());
    let (text, b) = give(ev, "@write otter.rs // BROKEN\n@write bank2.rs // mud\n@model opus-5-6 @write otter.rs // sleek", None);
    let l = coders()[n0..].to_vec();
    let told = ev.since(m).iter().any(|e| e["t"] == json!("notice") && str_of(e, "text").starts_with("Stepped up: ") && str_of(e, "text").contains("takes over"));
    let inn = applied(&b);
    t.check(
        "stepup: tests that keep failing bring in the stronger model of the same maker, once, and its work goes in",
        on.is_ok() && l.len() == 2 && l[0]["tested"]["state"] == json!("fail") && b["id"] == l[1]["id"] && b["model"]["id"] == json!("claude-opus-5-6") && b["after"] == l[0]["id"] && b["board"] == l[0]["board"] && b["tested"]["state"] == json!("pass") && inn && judges() == j0 + 1,
        format!("{} pieces, {} {} {} in {} judges {}", l.len(), b["model"], b["tested"], b["stepped"], inn, judges() - j0),
    );
    t.check("stepup: the chat and the architect hear who took over and why", told && text.contains("(Stepped up: the tests of Claude Sonnet 5.5's work kept failing") && text.contains("takes over"), text.clone());
    // ---- it cannot do it either: nobody comes after it
    let n0 = coders().len();
    let (text, c) = give(ev, "@write stork.rs // BROKEN", None);
    t.check("stepup: once for a piece: when that one fails too, the architect decides", coders().len() == n0 + 2 && c["tested"]["state"] == json!("fail") && text.contains("still FAIL"), format!("{} {}", coders().len() - n0, text));
    // ---- a refusal is no failure
    let n0 = coders().len();
    let (text, d) = give(ev, "Draw a swan\n@refuse", None);
    t.check("stepup: a task that was declined goes to nobody else", coders().len() == n0 + 1 && d["status"] == json!("refused") && !text.contains("Stepped up"), format!("{} {}", d["status"], text));
    // ---- rejected twice
    let _ = be.project_testing(pid, false);
    let n0 = coders().len();
    let (_, e) = give(ev, "@write goose.rs // WRONG", None);
    let one = coders().len() - n0;
    let (text, f) = give(ev, "@write goose.rs // WRONG again\n@model opus-5-6 @write goose.rs // grey", Some(str_of(&e, "board")));
    let inn = applied(&f);
    t.check(
        "stepup: the first rejection is the architect's, after the second a stronger one takes over and hears what the judge found",
        one == 1 && coders().len() == n0 + 3 && f["model"]["id"] == json!("claude-opus-5-6") && f["judged"]["verdict"] == json!("APPROVE") && inn && text.contains("was rejected twice"),
        format!("{} then {} {} {} in {} {}", one, coders().len() - n0, f["model"], f["judged"], inn, text),
    );
}
