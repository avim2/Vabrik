// A paused project (pause.rs) with the stand-in for Claude's program: the team finishes its step, or stops in the middle and goes on in the
// same conversation; over a restart of Vabrik; at a time; with a planned task, a message that waits, and Stop.
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn pause_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("pause");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let dir = ab.join("ws").join("garden");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("a.txt"), "a\n");
    let git = |a: &[&str], d: &Path| crate::chain::git(&cfg, a, d).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["add", "-A"], &["commit", "-q", "-m", "one"]] {
        git(a, &dir);
    }
    let p = be.project_create("Garden", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let made = be.project_set_roster(&pid, &[json!({"name": "coder", "model": claude(), "maxCopies": 1, "permission": "write", "job": "writes"})]);
    let subs_of = |be: &Backend| be.lock().projects.recs.get(&pid).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default();
    let subs = || subs_of(&be);
    let st = |s: &Value| str_of(s, "status").to_string();
    let wt = |s: &Value| PathBuf::from(str_of(&s["worktree"], "path"));
    let working = |be: &Backend, c: &str| crate::queue::at_work(&be.lock(), c);
    let rests = |c: &str| wait_until(60000, || !working(&be, c));
    // what the architect said, and what its tools gave back (not what it was asked)
    let part = |be: &Backend, c: &str, tools: bool| -> String {
        let h = be.chat_history(c).unwrap_or_default();
        let l = h["history"].as_array().cloned().unwrap_or_default();
        match tools {
            true => l.iter().filter(|m| m["role"] == json!("toolResult")).map(|m| str_of(m, "text").to_string()).collect::<Vec<_>>().join("\n"),
            false => l.iter().filter(|m| m["role"] == json!("assistant")).flat_map(|m| m["blocks"].as_array().cloned().unwrap_or_default()).filter(|b| b["type"] == json!("text")).map(|b| str_of(&b, "text").to_string()).collect::<Vec<_>>().join("\n"),
        }
    };
    let text = |be: &Backend, c: &str| part(be, c, false);
    let c = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let call = |tool: &str, a: Value, last: &str| format!("Go.\n@call {} {}\n@say {}", tool, a, last);

    // ---- the team finishes what it has in hand, and nothing new starts
    let _ = be.chat_send(&c, &call("fan_out", json!({"role": "coder", "tasks": ["@sleep 2000\n@write one.txt one\n@say the first is there", "@write two.txt two\n@say the second is there"]}), "both are in"), &[]);
    let began = wait_until(30000, || subs().iter().any(|s| st(s) == "working"));
    let said = be.command(Some(&c), None, "/pause").unwrap_or_default();
    let first = wait_until(30000, || subs().iter().any(|s| st(s) == "done"));
    std::thread::sleep(Duration::from_millis(1800));
    let l = subs();
    let busy = be.runs_busy();
    t.check(
        "pause: the team finishes what it has in hand; what has not begun waits, and the architect's turn stands still with it",
        made.is_ok() && began && first && l.iter().filter(|s| st(s) == "done").count() == 1 && l.iter().filter(|s| st(s) == "queued").count() == 1 && working(&be, &c) && !text(&be, &c).contains("both are in") && busy.is_none() && !be.runs_active(),
        format!("{:?} {} {} {:?} busy {:?} active {}", made.err(), began, first, l.iter().map(st).collect::<Vec<_>>(), busy, be.runs_active()),
    );
    t.check("pause: the command says what happens", str_of(&said, "say") == "Garden is paused. The team finishes what it has in hand, and starts nothing new. /resume lets it go on.", said.to_string());
    let said = be.command(Some(&c), None, "/resume").unwrap_or_default();
    let over = rests(&c);
    let l = subs();
    t.check(
        "pause: after /resume the rest is done, and the architect gets both reports as if nothing had been",
        over && str_of(&said, "say") == "Garden goes on." && l.len() == 2 && l.iter().all(|s| st(s) == "done") && text(&be, &c).contains("both are in") && ["the first is there", "the second is there"].iter().all(|w| part(&be, &c, true).contains(w)),
        format!("{} {} {:?} {:?} {:?}", over, said, l.iter().map(st).collect::<Vec<_>>(), text(&be, &c), part(&be, &c, true)),
    );

    // ---- right away: in the middle of a task
    let n = subs().len();
    let _ = be.chat_send(&c, &call("delegate", json!({"role": "coder", "task": "@write half.txt half\n@sleep 20000\n@say never said"}), "it is in"), &[]);
    let half = wait_until(30000, || subs().get(n).is_some_and(|s| wt(s).join("half.txt").is_file()));
    let sid = subs().get(n).map(|s| s["sid"].clone()).unwrap_or_default();
    let from = now_ms();
    let said = be.command(Some(&c), None, "/pause now").unwrap_or_default();
    let still = wait_until(15000, || subs().get(n).is_some_and(|s| s["rested"].is_string() && st(s) == "queued"));
    let took = now_ms() - from;
    // (the lists of chats, here and on the phone, say so too: neither the held turn nor the one in line is at work)
    let row = || be.list_sessions().into_iter().find(|r| str_of(r, "id") == c).map(|r| r["paused"].clone()).unwrap_or_default();
    wait_until(5000, || row() == json!("Paused"));
    t.check("pause now: the chat's line in the lists says that it is paused", row() == json!("Paused"), row().to_string());
    let s = subs().get(n).cloned().unwrap_or_default();
    let kept = git(&["show", "--stat", "--format=%s", str_of(&s["worktree"], "branch")], &dir);
    std::thread::sleep(Duration::from_millis(800));
    t.check(
        "pause now: a worker stops in the middle, what it wrote is kept on its branch, and the architect's turn stands still",
        half && still && took < 8000 && kept.contains("paused") && kept.contains("half.txt") && working(&be, &c) && str_of(&said, "say").contains("stopped where it was"),
        format!("half {} still {} {} ms kept {:?} {} {}", half, still, took, kept, said, s),
    );
    let _ = be.command(Some(&c), None, "/resume");
    let over = rests(&c);
    let s = subs().get(n).cloned().unwrap_or_default();
    let talk = be.sub_open(str_of(&s, "id")).map(|v| v["history"].to_string()).unwrap_or_default();
    t.check("pause now: and when it goes on the line says so no longer", row().is_null(), row().to_string());
    t.check(
        "pause now: it goes on in the same conversation, and its work counts as one change",
        over && st(&s) == "done" && s["sid"] == sid && sid.is_string() && talk.contains("Your work was paused for a while") && s["changed"].as_array().is_some_and(|a| a.iter().any(|x| x["path"] == json!("half.txt"))) && text(&be, &c).contains("it is in"),
        format!("{} {} {}", over, s, talk.chars().take(400).collect::<String>()),
    );

    // ---- who talks to the architect meanwhile gets an answer; Stop ends a turn that stands still, and it is not taken up again
    let _ = be.project_pause(&pid, false, None);
    let _ = be.chat_send(&c, "How far is it?\n@say nearly there", &[]);
    let answered = rests(&c) && text(&be, &c).contains("nearly there");
    let n = subs().len();
    let _ = be.chat_send(&c, &call("delegate", json!({"role": "coder", "task": "@write no.txt no\n@say no"}), "never"), &[]);
    let waits = wait_until(20000, || subs().get(n).is_some_and(|s| st(s) == "queued"));
    std::thread::sleep(Duration::from_millis(700));
    let waits = waits && subs().get(n).is_some_and(|s| st(s) == "queued");
    let _ = be.session_abort(&c);
    let ended = rests(&c);
    be.pause_look(false, now_ms());
    let go = be.lock().projects.recs.get(&pid).map(|r| r["paused"]["go"].clone()).unwrap_or_default();
    let mark = text(&be, &c).len();
    let _ = be.project_resume(&pid);
    std::thread::sleep(Duration::from_millis(900));
    t.check(
        "pause: the architect still answers, what it hands out waits, and Stop ends it for good",
        answered && waits && ended && go == json!([]) && !working(&be, &c) && text(&be, &c).len() == mark && subs().get(n).is_some_and(|s| st(s) == "stopped") && !be.project_paused(&pid),
        format!("{} {} {} {} {:?}", answered, waits, ended, go, subs().get(n).map(st)),
    );

    // ---- a planned task waits, and starts once when the project goes on; so does a message that waited its turn
    let to = json!({"pid": pid, "role": null, "sid": c});
    let w = crate::when::read("tomorrow at 9", now_ms()).unwrap();
    let x = be.timed_add("owner", to, &w, "@say the plan is done", "Plan", true, None).unwrap_or_default();
    let id = str_of(&x, "id").to_string();
    be.timed_change_for_test(&id, |r| r["next"] = json!(now_ms() - 1000));
    let bad = be.command(Some(&c), None, "/pause until yesterday at 9").err().or_else(|| be.command(Some(&c), None, "/pause every day at 9").err());
    let _ = be.project_pause(&pid, false, Some(now_ms() + 3_600_000));
    be.timed_look(false, now_ms());
    std::thread::sleep(Duration::from_millis(900));
    let held = !text(&be, &c).contains("the plan is done");
    be.pause_look(false, now_ms());
    let still = be.project_paused(&pid);
    be.pause_look(false, now_ms() + 3_700_000);
    let on = !be.project_paused(&pid);
    be.timed_look(false, now_ms());
    let ran = wait_until(20000, || text(&be, &c).contains("the plan is done")) && rests(&c);
    t.check("pause: a planned task does not start in a paused project, and starts once it goes on; at its time it goes on by itself", bad.is_some() && held && still && on && ran, format!("{:?} held {} still {} on {} ran {}", bad, held, still, on, ran));

    // ---- Vabrik is closed in between
    let n = subs().len();
    let _ = be.chat_send(&c, &call("delegate", json!({"role": "coder", "task": "@write old.txt old\n@sleep 4000\n@say done after all", "fresh": true}), "it came back"), &[]);
    let half = wait_until(30000, || subs().get(n).is_some_and(|s| wt(s).join("old.txt").is_file()));
    let s = subs().get(n).cloned().unwrap_or_default();
    let _ = std::fs::write(wt(&s).join("extra.txt"), "written before\n");
    let _ = std::fs::write(wt(&s).join("a.txt"), "changed before\n");
    let _ = be.project_pause(&pid, true, None);
    let still = wait_until(15000, || subs().get(n).is_some_and(|s| s["rested"].is_string()));
    be.pause_look(false, now_ms());
    let old = str_of(&s, "id").to_string();
    let base0 = str_of(&s["worktree"], "base").to_string();
    t.check("(setup) a worker rests in the middle of a task", half && still && !base0.is_empty(), format!("{} {} {}", half, still, s));
    let _ = ev.wait(1, |_| false);
    desk_end(&be, pids);
    let (be, _rx, _cfg) = desk(&ab, llm, &[]);
    let _ = be.runs_resume_on_open();
    be.pause_look(true, now_ms());
    let subs = || subs_of(&be);
    std::thread::sleep(Duration::from_millis(1500));
    let new = || subs().into_iter().find(|s| s["id"] != json!(old) && str_of(s, "task").contains("old.txt"));
    let quiet = new().is_some_and(|s| st(&s) == "queued") && be.project_paused(&pid) && !working(&be, &c);
    t.check("pause: it outlives a restart: the worker is there again and waits", quiet, format!("{:?} {} {}", new(), be.project_paused(&pid), working(&be, &c)));
    let r = be.project_resume(&pid);
    let done = wait_until(60000, || new().is_some_and(|s| st(&s) == "done"));
    let s = new().unwrap_or_default();
    let ch: Vec<String> = s["changed"].as_array().into_iter().flatten().map(|x| format!("{} {}", str_of(x, "change"), str_of(x, "path"))).collect();
    let has = |p: &str| git(&["show", &format!("{}:{}", str_of(&s["worktree"], "branch"), p)], &dir);
    t.check(
        "pause: after it the worker has all its files from before, and they count as its change",
        r.is_ok() && done && str_of(&s["worktree"], "base") == base0 && ["created extra.txt", "created old.txt", "changed a.txt"].iter().all(|x| ch.iter().any(|y| y == x)) && has("extra.txt") == "written before" && has("a.txt") == "changed before",
        format!("{:?} {} {:?} {}", r.err(), done, ch, s),
    );
    let msgs = be.chat_history(&c).unwrap_or_default();
    let last = msgs["history"].as_array().into_iter().flatten().rev().find(|m| m["role"] == json!("user")).cloned().unwrap_or_default();
    t.check(
        "pause: the architect whose turn the restart cut off is told to carry on, and the message is shown as Vabrik's",
        wait_until(20000, || !working(&be, &c)) && str_of(&last, "sent") == "Sent by Vabrik: the project goes on after its pause" && str_of(&last, "text").starts_with("Carry on where you stopped"),
        format!("{} {}", last, text(&be, &c)),
    );
    desk_end(&be, pids);
}

/// by hand only (QD_PAUSE_REAL=<a model of Codex>, with QD_REAL_CODEX and QD_REAL_CODEX_HOME): a worker on Codex' real program is stopped
/// in the middle of a small made-up task, and goes on in the same conversation. The architect is the stand-in
pub fn pause_real(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let (Ok(model), Ok(bin), Ok(home)) = (std::env::var("QD_PAUSE_REAL"), std::env::var("QD_REAL_CODEX"), std::env::var("QD_REAL_CODEX_HOME")) else { return };
    let ab = base.join("pause-real");
    let (be, _rx, cfg) = desk(&ab, llm, &[("QD_CODEX_BIN", bin), ("QD_CODEX_HOME", home)]);
    let _ = be.codex_check();
    let dir = ab.join("ws").join("counting");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("a.txt"), "a\n");
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "start"]] {
        let _ = crate::chain::git(&cfg, a, &dir);
    }
    let p = be.project_create("Counting", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude", "codex"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let made = be.project_set_roster(&pid, &[json!({"name": "coder", "model": {"provider": "codex", "id": model}, "thinking": "low", "maxCopies": 1, "permission": "write", "job": "writes"})]);
    let sub = || be.lock().projects.recs.get(&pid).and_then(|r| r["subs"][0].as_object().cloned()).map(Value::Object).unwrap_or_default();
    let c = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let task = "Make eight files n1.txt to n8.txt in your folder, each with only its number in it. Make them one after another, each with a tool call of its own, and nothing else. At the end say in one line which files you made.";
    let _ = be.chat_send(&c, &format!("Go.\n@call delegate {}\n@say it is in", json!({"role": "coder", "task": task})), &[]);
    let place = || PathBuf::from(str_of(&sub()["worktree"], "path"));
    let n = || (1..=8).filter(|i| place().join(format!("n{i}.txt")).is_file()).count();
    let some = wait_until(120_000, || n() >= 2 && !place().as_os_str().is_empty());
    let (sid, from) = (sub()["sid"].clone(), now_ms());
    let _ = be.project_pause(&pid, true, None);
    let still = wait_until(20_000, || sub()["rested"].is_string() && str_of(&sub(), "status") == "queued");
    let (took, half) = (now_ms() - from, n());
    std::thread::sleep(Duration::from_millis(6000));
    t.check("pause, for real: Codex stops in the middle, and nothing goes on meanwhile", made.is_ok() && some && still && half < 8 && n() == half, format!("{:?} some {some} still {still} {took} ms {half} -> {} {}", made.err(), n(), sub()));
    println!("(stopped after {took} ms with {half} files)");
    let _ = be.project_resume(&pid);
    let done = wait_until(180_000, || matches!(str_of(&sub(), "status"), "done" | "failed" | "stopped"));
    let s = sub();
    t.check("pause, for real: it goes on in the same conversation and does the rest", done && str_of(&s, "status") == "done" && n() == 8 && s["sid"] == sid && sid.is_string(), format!("{done} {} {}", n(), s));
    println!("(its report: {})", str_of(&s, "report").chars().take(300).collect::<String>());
    desk_end(&be, pids);
}
