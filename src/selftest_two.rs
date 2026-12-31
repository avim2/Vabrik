// Two makers, one winner (twomakers.rs), end to end: a git folder with a test script of its own, the stand-in for Claude as architect and coder,
// the one for Codex as the second maker, and Claude's other model as the one that compares. That one takes the change with the word FINEST in
// it, says "1" whatever stands there when neither has it, and wants what the other one has besides.
use super::arch_t::{proj, sub_by};
use super::chats_t::{claude, desk, desk_end};
use super::tested_t::{SCRIPT, script};
use super::{Ev, T, wait_until};
use crate::arch::ToolCtx;
use crate::freedom::Freedom;
use crate::twomakers::NAME;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn two_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("two");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let _ = (be.claude_check(), be.codex_check());
    let dir = ab.join("ws").join("meadow");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("grass.rs"), "// grass\n");
    let _ = std::fs::write(dir.join(SCRIPT), script(&ab.join("runs.txt")));
    let git = |a: &[&str]| crate::chain::git(&cfg, a, &dir).map(|o| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default();
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = git(a);
    }
    let p = be.project_create("Meadow", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude", "codex"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let role = |n: &str, perm: &str, model: Value| json!({"name": n, "model": model, "maxCopies": 1, "permission": perm, "job": "works", "remembers": false});
    let _ = be.project_set_roster(&pid, &[role("coder", "write", claude()), role("judge", "read", json!({"provider": "claude", "id": "claude-opus-5-5"}))]);
    let _ = (be.project_queue_mode(&pid, "auto"), be.project_judging(&pid, true), be.project_testing(&pid, true));
    let sid = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let said = |n: usize| {
        let _ = be.chat_send(&sid, &format!("Next part, number {}.\n@say heard {}", n, n), &[]);
        wait_until(60000, || be.chat_history(&sid).unwrap_or_default().to_string().contains(&format!("heard {}", n))) && wait_until(30000, || !crate::queue::at_work(&be.lock(), &sid))
    };
    let give = |task: &str| str_of(&be.run_tool_as(&ToolCtx::lead(&be, &pid, &sid), &json!({"tool": "delegate", "role": "coder", "task": task, "matters": true})), "text").to_string();
    let subs = |role: &str| proj(&be, &pid)["subs"].as_array().into_iter().flatten().filter(|s| s["role"] == json!(role)).cloned().collect::<Vec<Value>>();
    // (the winner and the other one, of the newest pair)
    let pair = || {
        let l = subs("coder");
        let w = l.iter().rfind(|s| s["pair"]["with"].is_string()).cloned().unwrap_or_default();
        let o = sub_by(&be, &pid, str_of(&w["pair"], "sub"));
        (w, o)
    };
    let queued = |s: &Value| proj(&be, &pid)["queue"]["items"].as_array().into_iter().flatten().any(|i| i["sub"] == s["id"]);
    let applied = |s: &Value| wait_until(30000, || sub_by(&be, &pid, str_of(s, "id"))["applied"].is_object());

    // ---- off, as in every team that was put together by hand
    let up = said(1);
    let text = give("@model claude @write crane.rs // white");
    t.check("two: a team put together by hand has it off: the piece is built once, and the architect hears why", up && subs("coder").len() == 1 && text.contains("switched off in this project"), text);

    // ---- the tests decide
    let on = be.project_two(&pid, true);
    let m = ev.mark();
    let text = give("@model claude @write otter.rs // BROKEN\n@model gpt @call write {\"path\":\"otter.rs\",\"content\":\"// sleek\\n\"}");
    let (w, o) = pair();
    let inn = applied(&w);
    ev.wait(3000, |v| str_of(v, "text").contains("Taken: "));
    let told: Vec<String> = ev.since(m).iter().filter(|v| v["t"] == json!("notice")).map(|v| str_of(v, "text").to_string()).filter(|x| x.starts_with("Two makers: ")).collect();
    let (ws, os) = (w["started"].as_u64().unwrap_or(0), o["started"].as_u64().unwrap_or(0));
    let both = ws < o["ended"].as_u64().unwrap_or(0) && os < w["ended"].as_u64().unwrap_or(0);
    t.check(
        "two: both build it at the same time in copies of their own, though the role has one place, and tests that pass win",
        on.is_ok() && subs("coder").len() == 3 && both && w["model"]["provider"] == json!("codex") && o["model"] == claude() && w["worktree"]["branch"] != o["worktree"]["branch"] && w["board"] == o["board"] && str_of(&w["pair"], "why").contains("tests pass"),
        format!("{} pieces, together {}, {} {} {} {} {} {} {}", subs("coder").len(), both, w["model"], w["pair"], o["model"], o["tested"], o["status"], o["error"], o["report"]),
    );
    let mine = subs("judge").iter().filter(|j| str_of(j, "task").contains(str_of(&o, "id"))).count();
    t.check(
        "two: only the winner goes to the judge, the queue and into the folder; the other one's branch stays",
        inn && w["judged"]["verdict"] == json!("APPROVE") && std::fs::read_to_string(dir.join("otter.rs")).unwrap_or_default().contains("sleek") && !queued(&o) && mine == 0 && o["lost"]["to"] == w["id"] && !git(&["branch", "--list", str_of(&o["worktree"], "branch")]).trim().is_empty(),
        format!("in {} {} queued {} judged {} {}", inn, w["judged"], queued(&o), mine, o["lost"]),
    );
    let rec = proj(&be, &pid);
    let task = rec["board"].as_array().into_iter().flatten().find(|b| b["id"] == w["board"]).cloned().unwrap_or_default();
    t.check(
        "two: it says before it starts that it takes twice as much, and the architect and the board tell of the work that was taken",
        told.len() == 2 && told[0].contains("about twice as much") && told[1].contains("Taken: ") && text.contains("(Two makers: ") && text.contains(str_of(&o["worktree"], "branch")) && task["reports"].as_array().is_some_and(|a| a.len() == 1 && a[0]["sub"] == w["id"]) && subs(NAME).is_empty(),
        format!("{:?} {} {}", told, task["reports"], text),
    );
    // ---- once for each message of the owner
    let n0 = subs("coder").len();
    let text = give("@model claude @write heron.rs // grey");
    t.check("two: once for each message of the owner", subs("coder").len() == n0 + 1 && text.contains("already since the owner's last message"), text);

    // ---- both pass: a model that built neither compares them, twice and in turned order
    let up = said(2);
    let text = give("@model claude @write swan.rs // FINEST white feathers, with every one of them drawn by hand and none forgotten\n@model gpt @call write {\"path\":\"swan.rs\",\"content\":\"// white\\n\"}");
    let (w, o) = pair();
    let l = subs(NAME);
    let first = |s: &Value| str_of(s, "task").split("\nWork 2:").next().and_then(|t| t.split("\nWork 1:").nth(1)).is_some_and(|t| t.contains("FINEST"));
    t.check(
        "two: when both pass, a model that built neither reads both twice, the second time in turned order, and hears no name",
        up && l.len() == 2 && first(&l[0]) != first(&l[1]) && l.iter().all(|s| s["model"]["id"] == json!("claude-opus-5-6") && s["permission"] == json!("read") && !["Sonnet", "GPT", "Astra", "Claude", "Codex"].iter().any(|n| str_of(s, "task").lines().filter(|l| !l.starts_with('>')).any(|l| l.contains(n)))),
        format!("{} {}", l.len(), l.first().map(|s| format!("{} {}", s["model"], str_of(s, "task"))).unwrap_or_default()),
    );
    t.check(
        "two: what it takes both times wins, also when it is the longer one, and the architect hears what the other one has besides",
        w["model"] == claude() && str_of(&w["pair"], "why").contains("compared both twice") && text.contains("What the other one has besides") && text.contains("it says who drew it") && applied(&w) && o["applied"].is_null(),
        format!("{} {} {}", w["model"], w["pair"], text),
    );
    // ---- it only takes what stands first: that is no answer, and the smaller change wins
    let up = said(3);
    let _ = give("@model claude @write duck.rs // a duck that has a great many words said about it, more than anybody needs\n@model gpt @call write {\"path\":\"duck.rs\",\"content\":\"// brown\\n\"}");
    let (w, _) = pair();
    t.check("two: one that takes whatever stands first is not heard: the smaller change wins", up && w["model"]["provider"] == json!("codex") && str_of(&w["pair"], "why").contains("smaller change"), format!("{} {}", w["model"], w["pair"]));

    // ---- a refusal is the answer
    let up = said(4);
    let (n0, u0) = (subs("coder").len(), subs(NAME).len());
    let text = give("Draw a goose\n@model claude @refuse\n@model gpt @call write {\"path\":\"goose.rs\",\"content\":\"// loud\\n\"}");
    let s = subs("coder").last().cloned().unwrap_or_default();
    t.check("two: when one of them declines, that is the answer: the other one's work is not used in its place", up && text.contains("DECLINED the task") && !text.contains("(Two makers: ") && !dir.join("goose.rs").exists() && subs(NAME).len() == u0 && subs("coder").len() == n0 + 2 && !queued(&s), text);

    // ---- neither comes to an end: that was no try
    let up = said(6);
    let n0 = subs("coder").len();
    let text = give("Draw a swan\n@say BLOCKED: the lake is not in this folder");
    let mid = subs("coder").len();
    let more = give("Draw a swan now\n@model claude @write swan.rs // BROKEN\n@model gpt @call write {\"path\":\"swan.rs\",\"content\":\"// long neck\\n\"}");
    let (w, _) = pair();
    t.check("two: when neither came to an end, the next piece may have two makers again", up && mid == n0 + 2 && text.contains("both worked on this, and neither came to an end") && more.contains("(Two makers: ") && w["model"]["provider"] == json!("codex") && applied(&w), format!("{} {}\n{}\n{}", n0, mid, text, more));

    // ---- one is done and the other is not: it is not waited for without an end
    let up = said(7);
    crate::twomakers::WAIT_MS.store(1500, std::sync::atomic::Ordering::SeqCst);
    let t0 = now_ms();
    let text = give("Draw a crane\n@model claude @sleep 90000\n@model gpt @call write {\"path\":\"crane2.rs\",\"content\":\"// tall\\n\"}");
    let took = now_ms() - t0;
    crate::twomakers::WAIT_MS.store(600_000, std::sync::atomic::Ordering::SeqCst);
    let (w, o) = pair();
    t.check(
        "two: when one is done and its tests pass, the other gets as long again and is not waited for any longer",
        up && took < 60_000 && w["model"]["provider"] == json!("codex") && o["status"] == json!("failed") && text.contains("it was done first, and the other one was not waited for any longer") && applied(&w),
        format!("{} ms {} {} {} {}", took, w["pair"], o["status"], o["error"], text),
    );

    // ---- the other maker is switched off here
    let up = said(5);
    let _ = be.project_provider_switch(&pid, "codex", true);
    let n0 = subs("coder").len();
    let text = give("@model claude @write rail.rs // shy");
    t.check("two: with the other maker switched off for the project it is built once", up && subs("coder").len() == n0 + 1 && text.contains("no strong model of another maker"), text);
    desk_end(&be, pids);
}
