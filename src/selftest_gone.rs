// A project is deleted (gone.rs), with the stand-in for Claude's program: while its team is at work, with finished work that is not in the
// folder yet, a planned task and a project beside it that nothing may happen to; from the phone's page; and what was left over at a start
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::freedom::Freedom;
use crate::phonefiles::Who;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub fn gone_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("gone");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let _ev = Ev { rx, log: vec![] };
    let git = |a: &[&str], d: &Path| crate::chain::git(&cfg, a, d).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
    let make = |name: &str| -> (String, PathBuf) {
        let dir = ab.join("ws").join(name);
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("a.txt"), "a\n");
        for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["add", "-A"], &["commit", "-q", "-m", "start"]] {
            git(a, &dir);
        }
        let p = be.project_create(name, &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).unwrap_or_default();
        let pid = str_of(&p, "id").to_string();
        let _ = be.project_set_roster(&pid, &[json!({"name": "coder", "model": claude(), "maxCopies": 1, "permission": "write", "job": "writes"})]);
        // (finished work waits for the owner here, so that there is something to lose)
        let _ = be.project_queue_mode(&pid, "click");
        (pid, dir)
    };
    let ((pid, dir), (pond, pond_dir)) = (make("Garden"), make("Pond"));
    let subs = |p: &str| be.lock().projects.recs.get(p).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default();
    let there = |p: &str| be.lock().projects.recs.contains_key(p);
    let state = cfg.state_dir.clone();
    let wt = |s: &Value| PathBuf::from(str_of(&s["worktree"], "path"));
    let plan = |p: &str| be.timed_add("owner", json!({"pid": p, "role": null, "sid": null}), &crate::when::read("tomorrow at 9", now_ms()).unwrap(), "@say later", "Later", true, None).is_ok();
    let (own, other) = (be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default(), be.chat_new(Some(&pond), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default());
    let planned = plan(&pid) && plan(&pond);
    let rests = |c: &str| wait_until(60000, || !crate::queue::at_work(&be.lock(), c));

    // one piece is done and waits for the owner; in the other project too
    for c in [&own, &other] {
        let _ = be.chat_send(c, "Go.\n@call delegate {\"role\": \"coder\", \"task\": \"@write one.txt one\\n@say it is there\"}\n@say it is in", &[]);
    }
    let done = wait_until(60000, || [&pid, &pond].iter().all(|p| subs(p).first().is_some_and(|s| str_of(s, "status") == "done"))) && rests(&own) && rests(&other);
    // ... and one is being worked on
    let _ = be.chat_send(&own, "Go on.\n@call delegate {\"role\": \"coder\", \"task\": \"@write half.txt half\\n@sleep 30000\\n@say never said\", \"fresh\": true}\n@say never", &[]);
    let half = wait_until(30000, || subs(&pid).get(1).is_some_and(|s| std::fs::read_to_string(wt(s).join("half.txt")).is_ok_and(|t| t.trim() == "half")));
    let l = subs(&pid);
    let branch = |i: usize| l.get(i).map(|s| str_of(&s["worktree"], "branch").to_string()).unwrap_or_default();

    // ---- the question
    let q = be.project_gone_ask(&pid).unwrap_or_default();
    let say = str_of(&q, "ask");
    t.check(
        "delete a project: the question names what goes, that it is at work, and what stays",
        done && half && planned && say.starts_with("Delete the project \"Garden\"?") && say.contains("It is at work right now") && say.contains("What goes: 1 chat, 1 role, 1 schedule.") && say.contains(&*dir.to_string_lossy()) && say.contains("One finished piece of work is not in it yet"),
        format!("done {} half {} planned {} {:?}", done, half, planned, say),
    );
    let page = be.set_page("p:", &pid).unwrap_or_default();
    let b = page["items"].as_array().and_then(|l| l.last().cloned()).unwrap_or_default();
    let who = Who { fp: "test", key: "", cid: 0 };
    let press = |seen: Option<&str>| be.set_do(&who, "p:", &pid, "delete", &Value::Null, seen);
    let (first, wrong) = (press(None).unwrap_or_default(), press(Some("a yes to something else")).unwrap_or_default());
    t.check(
        "delete a project: the phone's page has it as its last line, and nothing goes without a yes to this very question",
        b["key"] == json!("delete") && b["red"] == json!(true) && first["ask"] == q["ask"] && first["button"] == json!("Delete") && first["again"]["seen"] == q["mark"] && first["again"]["key"] == json!("delete") && wrong["ask"].is_string() && there(&pid) && be.row_of(&own).is_some(),
        format!("{} {} {}", b, first, wrong),
    );

    // (Claude's own records of each of these conversations, made up here: the stand-in keeps none)
    let numbers = |p: &str, c: &str| -> Vec<String> {
        let subs = std::fs::read_dir(cfg.sessions_dir.join("subs").join(p)).into_iter().flatten().flatten().map(|e| e.path());
        let own = be.row_of(c).map(|r| PathBuf::from(str_of(&r, "file")));
        subs.chain(own).flat_map(|f| crate::listen::numbers(&std::fs::read_to_string(f).unwrap_or_default())).map(|v| str_of(&v, "claudeSession").to_string()).filter(|n| n.len() == 36).collect::<std::collections::BTreeSet<_>>().into_iter().collect()
    };
    let kept = |n: &String| cfg.claude_config.join("projects").join("a").join(format!("{}.jsonl", n));
    let (its, theirs) = (numbers(&pid, &own), numbers(&pond, &other));
    let _ = std::fs::create_dir_all(cfg.claude_config.join("projects").join("a"));
    its.iter().chain(&theirs).for_each(|n| drop(std::fs::write(kept(n), "x")));

    // ---- it goes
    let from = now_ms();
    let r = press(q["mark"].as_str()).unwrap_or_default();
    let took = now_ms() - from;
    let listed = be.list_sessions().iter().any(|r| r["project"] == json!(pid) || r["id"] == json!(own));
    let timed = be.timed_view(None)["list"].as_array().cloned().unwrap_or_default();
    t.check(
        "delete a project: it is gone at once with its chat and what was planned for it",
        r["gone"] == json!(pid) && r["page"].is_null() && str_of(&r, "say").starts_with("\"Garden\" is deleted") && took < 5000 && !there(&pid) && !listed && timed.len() == 1 && timed[0]["to"]["pid"] == json!(pond),
        format!("{} {} ms there {} listed {} timed {:?}", r, took, there(&pid), listed, timed),
    );
    let named = |p: &str| std::fs::read_dir(state.join("projects")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with(p)).collect::<Vec<_>>();
    let files = |p: &str| named(p).len();
    let left = || state.join("worktrees").join(&pid).exists() || cfg.sessions_dir.join("subs").join(&pid).exists() || state.join("gone.json").exists();
    let clean = wait_until(45000, || !left());
    t.check("delete a project: soon nothing of it is left where Vabrik keeps its things", clean && files(&pid) == 0, format!("clean {} files {:?} {:?}", clean, named(&pid), std::fs::read_dir(state.join("worktrees").join(&pid)).map(|d| d.count())));
    t.check("delete a project: what Claude's own program kept of its chat and its roles went with it, and of no other", its.len() >= 3 && theirs.len() >= 2 && its.iter().all(|n| !kept(n).exists()) && theirs.iter().all(|n| kept(n).exists()), format!("{:?} {:?}", its, theirs));
    let (one, two) = (git(&["show", &format!("{}:one.txt", branch(0))], &dir), git(&["show", &format!("{}:half.txt", branch(1))], &dir));
    let names: Vec<String> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n != ".git" && n != ".agents").collect();
    t.check(
        "delete a project: the folder is as it was, and what was not in it yet is on branches of its Git, the half-done piece too",
        names == ["a.txt"] && one == "one" && two == "half" && git(&["status", "--porcelain", "--untracked-files=no"], &dir).is_empty() && !git(&["worktree", "list"], &dir).contains(&pid),
        format!("{:?} one {:?} two {:?} {:?}", names, one, two, git(&["worktree", "list"], &dir)),
    );
    let s = subs(&pond);
    t.check(
        "delete a project: the one beside it has everything it had",
        there(&pond) && be.row_of(&other).is_some() && s.len() == 1 && wt(&s[0]).join("one.txt").is_file() && files(&pond) > 0 && cfg.sessions_dir.join("subs").join(&pond).is_dir() && pond_dir.join("a.txt").is_file(),
        format!("{} {:?}", there(&pond), s),
    );
    std::thread::sleep(Duration::from_millis(1500));
    t.check("delete a project: whoever was at work does not bring it back, and it cannot go twice", !there(&pid) && files(&pid) == 0 && press(q["mark"].as_str()).is_err() && be.project_gone(crate::chats::PLAIN, "").is_err(), format!("{} {:?}", there(&pid), named(&pid)));

    // ---- Vabrik was closed before the last of it went
    let old = "p0123456789ab";
    let rest = state.join("worktrees").join(old).join("sub-x");
    let _ = std::fs::create_dir_all(&rest);
    let _ = std::fs::write(rest.join("big.bin"), "x");
    let _ = std::fs::write(state.join("gone.json"), json!([{"pid": old, "folder": dir.to_string_lossy()}, {"pid": pond, "folder": pond_dir.to_string_lossy()}, {"pid": "..", "folder": "x"}]).to_string());
    be.gone_at_start();
    t.check(
        "delete a project: what was left when Vabrik was closed goes after the next start; a project that is there is left alone",
        !state.join("worktrees").join(old).exists() && there(&pond) && wt(&subs(&pond)[0]).join("one.txt").is_file() && state.join("projects").is_dir(),
        format!("{} {}", rest.exists(), std::fs::read_to_string(state.join("gone.json")).unwrap_or_default()),
    );
    desk_end(&be, pids);
}
