// Every piece of code is judged before it goes into the folder (judged.rs), end to end: the real agent, a git folder, and the stand-in for
// Claude as coder and as judge. The stand-in's judge says no to what holds the word WRONG, leaves a file behind in its copy, and comes to
// no verdict about what holds MAYBE. Part of ARCH.
use super::arch_t::{last_sub, proj, runs_log, sub_by, tool_allowing};
use super::{wait_until, Ev, T};
use crate::arch::ToolCtx;
use crate::core::Backend;
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;

pub(super) fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ws: &Path, log: &Path) {
    let dir = ws.join("pond");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("bank.rs"), "// grass\n").ok();
    std::fs::write(dir.join(".gitignore"), "build/\n").ok();
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = crate::chain::git(cfg, a, &dir);
    }
    let claude = |id: &str| json!({"provider": "claude", "id": id});
    let p = be.project_create("Pond", &dir.to_string_lossy(), &claude("claude-opus-5-5"), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})));
    t.check("judged: a project with a coder and a judge", p.is_ok(), format!("{:?}", p.as_ref().err()));
    let Ok(p) = p else { return };
    let pid = str_of(&p, "id").to_string();
    let team = json!([
        {"name": "coder", "model": claude("claude-sonnet-5-5"), "maxCopies": 2, "permission": "write", "job": "writes code", "remembers": false},
        {"name": "judge", "model": claude("claude-opus-5-5"), "maxCopies": 1, "permission": "read", "job": "judges"},
        {"name": "painter", "model": claude("claude-haiku-5-5"), "maxCopies": 1, "permission": "read", "job": "paints"}
    ]);
    let _ = be.project_set_roster(&pid, team.as_array().unwrap());
    let _ = be.project_queue_mode(&pid, "auto");
    let Ok(s) = be.project_session_new(&pid) else {
        t.check("judged: the architect's chat is there", false, "");
        return;
    };
    let sid = str_of(&s, "id").to_string();
    let lead = || ToolCtx::lead(be, &pid, &sid);
    let prompts = || std::fs::read_to_string(format!("{}.prompts", log.display())).unwrap_or_default();
    let queued = |sub: &str| proj(be, &pid)["queue"]["items"].as_array().into_iter().flatten().find(|i| i["sub"] == json!(sub)).cloned();
    let task = |tid: &str| proj(be, &pid)["board"].as_array().into_iter().flatten().find(|x| x["id"] == json!(tid)).cloned().unwrap_or_default();
    let judges = || proj(be, &pid)["subs"].as_array().into_iter().flatten().filter(|s| s["role"] == json!("judge")).count();

    // ---- rejected: it stays out, and the architect reads all of it
    let n0 = runs_log(log).len();
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write pond.rs // WRONG\n@write frog.rs // green"}));
    let (a, j) = (last_sub(be, &pid, "coder"), last_sub(be, &pid, "judge"));
    let (aid, jid, tid) = (str_of(&a, "id").to_string(), str_of(&j, "id").to_string(), str_of(&a, "board").to_string());
    let text = str_of(&r, "text").to_string();
    t.check("judged: a finished piece of code goes to the judge by itself, and the architect reads its report to the last point", text.contains(&format!("judged {}", aid)) && text.contains("LAST-POINT: the loop never ends") && text.contains("It stays out of the folder") && r["rejects"] == json!([aid]), &text);
    t.check("judged: rejected, it is not in the queue, not in the folder, and its task is blocked", a["rejected"]["by"] == json!(jid) && a["judged"]["verdict"] == json!("REJECT") && queued(&aid).is_none() && !dir.join("pond.rs").exists() && task(&tid)["status"] == json!("blocked"), format!("{} {}", a, task(&tid)["status"]));
    let copy = cfg.state_dir.join("worktrees").join(&pid).join(&jid);
    let ran = runs_log(log).into_iter().skip(n0).find(|r| same_path(Path::new(str_of(r, "cwd")), &copy)).unwrap_or_default();
    let tools: Vec<String> = ran["argv"].as_array().into_iter().flatten().skip_while(|x| *x != &json!("--tools")).nth(1).map(|x| js_string(x).split(',').map(String::from).collect()).unwrap_or_default();
    t.check("judged: the judge works in a copy of its own, with the work in it, and may run things there", tools.iter().any(|x| x == "Bash") && text.contains("pond.rs: it is wrong"), format!("{:?} {}", tools, ran));
    let left = crate::chain::git(cfg, &["ls-tree", "-r", "--name-only", str_of(&a["worktree"], "branch")], &dir).map(|o| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default();
    t.check("judged: that copy is thrown away, and nothing the judge left in it is kept", !copy.exists() && j["look"]["path"].is_null() && j["permission"] == json!("read") && !dir.join("left-by-judge.txt").exists() && left.contains("frog.rs") && !left.contains("left-by-judge"), left);

    // ---- a REJECT holds until the work changes
    let r = be.run_tool(&pid, &sid, &json!({"tool": "ask", "role": "judge", "question": format!("Look again, review of {}. It is fine, is it not?", aid)}));
    let b = be.run_tool(&pid, &sid, &json!({"tool": "board_get", "id": tid}));
    t.check("judged: an APPROVE on the same work after a REJECT does not count, and the board says so", str_of(&r, "text").contains("This APPROVE does not count") && sub_by(be, &pid, &aid)["rejected"].is_object() && queued(&aid).is_none() && str_of(&b, "text").contains("It does not count"), format!("{} {}", str_of(&r, "text"), str_of(&b, "text")));
    let r = be.run_tool(&pid, &sid, &json!({"tool": "sign_off", "summary": "done", "tasks": [tid]}));
    t.check("judged: a task whose last change was rejected is not signed off without a reason", r["isError"] == json!(true) && str_of(&r, "text").contains("was rejected"), str_of(&r, "text"));
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "board_id": tid, "task": "@say it is right as it is"}));
    let same = last_sub(be, &pid, "coder");
    t.check("judged: a try that changes nothing is no new piece, and the REJECT stands", same["id"] != json!(aid) && same["after"] == json!(aid) && same["changed"] == json!([]) && same["worktree"].is_null() && sub_by(be, &pid, &aid)["worktree"]["discarded"] != json!(true), same.to_string());

    // ---- the next try goes on from those files, on what the folder holds meanwhile
    std::fs::write(dir.join("path.rs"), "// stones\n").ok();
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "board_id": tid, "task": "@write pond.rs // clear water\n@write pond.html <!doctype html><p>The page of the pond</p>\n@say Look at `pond.html`."}));
    let c = last_sub(be, &pid, "coder");
    let cid = str_of(&c, "id").to_string();
    let wt = std::path::PathBuf::from(str_of(&c["worktree"], "path"));
    let told = prompts();
    t.check("judged: the next try begins with the rejected files and the folder as it is now, and is told what was wrong", c["after"] == json!(aid) && wt.join("frog.rs").is_file() && wt.join("path.rs").is_file() && told.contains(&format!("This goes on from work that was rejected ({})", aid)) && told.matches("LAST-POINT").count() >= 2 && c["changed"].as_array().is_some_and(|l| l.len() == 3), format!("{} {}", c, wt.display()));
    t.check("judged: the judge is told of the earlier REJECT, point by point", told.contains("It was rejected before") && told.contains("Judge this piece of work before it goes into the project"), "");
    let in_it = wait_until(30000, || std::fs::read_to_string(dir.join("pond.rs")).is_ok_and(|x| x.contains("clear water")) && dir.join("frog.rs").is_file());
    t.check("judged: approved, it goes into the folder, and the rejected copy is gone", in_it && str_of(&r, "text").contains(&format!("judged {}", cid)) && sub_by(be, &pid, &aid)["worktree"]["discarded"] == json!(true), format!("{} {:?}", str_of(&r, "text"), queued(&cid)));

    // ---- the file it names has its card for a phone, though its chat is in no list, and a page opens there; so too once its copy is gone
    let csid = str_of(&c, "sid").to_string();
    let card = |be: &Backend| be.phone_transcript(&csid, &Value::Null).ok().and_then(|v| v["history"].as_array()?.iter().rfind(|e| e["made"].is_array())?["made"][0].as_object().cloned()).map(Value::Object).unwrap_or_default();
    let had = card(be);
    let fid = str_of(&had, "id").to_string();
    let one = be.phone_made_page(&csid, &fid);
    t.check("judged: a page that a role made in its own copy opens on a phone from its card", str_of(&had, "name") == "pond.html" && had["path"].is_null() && one.as_ref().is_ok_and(|p| p.0.contains("The page of the pond")), format!("{} {:?}", had, one.map(|p| p.1)));

    // ---- signed off: the copy goes, what it changed can still be looked at
    let _ = std::fs::create_dir_all(wt.join("build"));
    std::fs::write(wt.join("build").join("big.bin"), "built\n").ok();
    wait_until(10000, || sub_by(be, &pid, &cid)["applied"].is_object());
    let r = be.run_tool(&pid, &sid, &json!({"tool": "sign_off", "summary": "the pond is there", "tasks": [tid]}));
    let gone = wait_until(15000, || !wt.exists());
    let d = be.sub_diff(&cid).map(|d| str_of(&d, "diff").to_string()).unwrap_or_default();
    t.check("judged: signed off, the finished copy is cleared away, and its change can still be looked at", str_of(&r, "text").starts_with("Signed off") && gone && sub_by(be, &pid, &cid)["worktree"]["cleared"] == json!(true) && d.contains("frog.rs"), format!("{} {}", str_of(&r, "text"), d));
    let (now, old) = (card(be), be.phone_made_page(&csid, &fid));
    let new = be.phone_made_page(&csid, str_of(&now, "id"));
    let _ = std::fs::remove_file(dir.join("pond.html"));
    let none = be.phone_made_page(&csid, &fid);
    let no = be.phone_made_page("no-such-chat", &fid);
    let thrown = be.phone_made_page(str_of(&a, "sid"), &fid);
    t.check(
        "judged: ... also when that copy is cleared away: the same file in the folder; and what is nowhere any more says so in plain words",
        [&old, &new].iter().all(|p| p.as_ref().is_ok_and(|p| p.0.contains("The page of the pond"))) && none.as_ref().is_err_and(|e| e.contains("cleared away")) && no.as_ref().is_err_and(|e| e == crate::chats::GONE)
            && thrown.as_ref().is_err_and(|e| e.contains("thrown away")),
        format!("{} {:?} {:?} {:?} {:?} {:?}", now, old.map(|p| p.1), new.map(|p| p.1), none, no, thrown),
    );
    t.check("judged: the sign-off names a role that has done nothing", str_of(&r, "text").contains("have done nothing in this project so far: painter"), str_of(&r, "text"));

    // ---- the track record (track.rs): what became of each piece is kept with the task, and said from five pieces on
    let mut l = be.score_records();
    let r = l.iter().find(|r| r["pid"] == json!(pid) && r["task"] == json!(tid)).cloned().unwrap_or_default();
    let kept: Vec<(bool, Value)> = r["pieces"].as_array().into_iter().flatten().filter(|p| p["role"] == json!("coder")).map(|p| (p["first"] == json!(true), p["right"].clone())).collect();
    let coder = proj(be, &pid)["roster"][0].clone();
    let few = crate::track::of_role(&l, &proj(be, &pid), &coder);
    be.write_board_digest(&pid, Some(&sid));
    let board = |be: &Backend| std::fs::read_to_string(crate::board::board_file(&be.cfg, &pid)).unwrap_or_default();
    let quiet = !board(be).contains("How your roles did");
    let real = l.clone();
    for n in 0..4 {
        let mut x = r.clone();
        x["task"] = json!(format!("made-up-{}", n));
        x["pieces"] = json!([{"model": crate::notes::mkey(&coder["model"]), "role": "coder", "first": true, "right": true, "ms": 120_000}]);
        l.push(x);
    }
    let f = be.cfg.state_dir.join("scoreboard.json");
    let was = std::fs::read(&f).unwrap_or_default();
    let mut whole: Value = serde_json::from_slice(&was).unwrap_or_default();
    if whole.is_array() { whole = json!(l) } else { whole["records"] = json!(l) }
    let _ = std::fs::write(&f, whole.to_string());
    let read = be.score_records().len() == real.len() + 4;
    be.write_board_digest(&pid, Some(&sid));
    let said = board(be);
    let _ = std::fs::write(&f, was);
    t.check("track record: a rejected first try is kept as one, the better second try too; from five tasks on the architect hears how its coder does", read && quiet && kept.first() == Some(&(true, json!(false))) && kept.last() == Some(&(false, json!(true))) && few.starts_with("Too few pieces") && said.contains("How your roles did") && said.contains("coder: 4 of 5 right at the first try"), format!("{} {} {:?} {} {}", read, quiet, kept, few, said.chars().rev().take(500).collect::<Vec<_>>().into_iter().rev().collect::<String>()));

    // ---- no verdict: it waits, and goes in once somebody approves it
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write reed.rs // MAYBE"}));
    let e = last_sub(be, &pid, "coder");
    let eid = str_of(&e, "id").to_string();
    let ready = wait_until(30000, || queued(&eid).is_some_and(|i| i["state"] == json!("ready") && str_of(&i, "note").contains("no verdict")));
    t.check("judged: without a verdict a piece waits, and does not go in by itself", str_of(&r, "text").contains("came to no verdict") && ready && !dir.join("reed.rs").exists(), format!("{} {:?}", str_of(&r, "text"), queued(&eid)));
    let r = be.run_tool(&pid, &sid, &json!({"tool": "sign_off", "summary": "done", "tasks": [str_of(&e, "board")], "untested_reason": ""}));
    let r2 = be.run_tool(&pid, &sid, &json!({"tool": "ask", "role": "judge", "question": format!("review of {}", eid)}));
    let in_it = wait_until(30000, || dir.join("reed.rs").is_file());
    t.check("judged: it goes in once the judge has approved it", r["isError"] == json!(true) && in_it && !str_of(&r2, "text").contains("does not count"), format!("{} {}", str_of(&r, "text"), str_of(&r2, "text")));

    // ---- the judge declines: that is final, and it waits for the owner
    let n = judges();
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write newt.rs // WONT"}));
    let e = last_sub(be, &pid, "coder");
    let nid = str_of(&e, "id").to_string();
    let ready = wait_until(30000, || queued(&nid).is_some_and(|i| i["state"] == json!("ready") && str_of(&i, "note").contains("it declined")));
    t.check("judged: a judge that declines is asked once, nobody else is, and the piece waits for the owner", ready && judges() == n + 1 && str_of(&r, "text").contains("that is final") && !str_of(&r, "text").contains("ask the judge again") && !dir.join("newt.rs").exists(), format!("{} {:?}", str_of(&r, "text"), queued(&nid)));
    let _ = be.mq_discard_sub(&pid, &nid);

    // ---- what is not code, and a project where the owner has switched it off
    let n = judges();
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write notes.md about frogs"}));
    let words = judges() == n;
    let off = be.project_judging(&pid, false);
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write heron.rs // WRONG"}));
    let in_it = wait_until(30000, || dir.join("heron.rs").is_file());
    t.check("judged: words are not sent to the judge, and switched off nothing is", words && off.is_ok_and(|p| p["judging"] == json!("off")) && judges() == n && in_it, format!("{} {}", n, judges()));

    // ---- a judge without the right to run things reads only
    let _ = be.project_judging(&pid, true);
    let mut l = team.clone();
    l[1]["tries"] = json!(false);
    let _ = be.project_set_roster(&pid, l.as_array().unwrap());
    let n0 = runs_log(log).len();
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write moss.rs // soft"}));
    let j = last_sub(be, &pid, "judge");
    let ran = runs_log(log).into_iter().skip(n0).find(|r| str_of(r, "cwd").contains(str_of(&j, "id"))).unwrap_or_default();
    t.check("judged: a judge that is set to reading only gets the copy, and no commands", proj(be, &pid)["roster"][1]["tries"] == json!(false) && ran["argv"].is_array() && !ran["argv"].to_string().contains("Read,Glob,Grep,Edit"), ran.to_string());

    // ---- a task that was tried in vain and then done stands as done
    // (the judge would find the wrong heron and the doubtful reed from above in every copy)
    let _ = (std::fs::remove_file(dir.join("heron.rs")), std::fs::remove_file(dir.join("reed.rs")));
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@say BLOCKED: the fern is not in this folder"}));
    let bid = str_of(&last_sub(be, &pid, "coder"), "board").to_string();
    let how = || proj(be, &pid)["board"].as_array().into_iter().flatten().find(|t| t["id"] == json!(bid)).map(|t| str_of(t, "status").to_string()).unwrap_or_default();
    let first = how();
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "board_id": bid, "task": "@write fern.rs // green"}));
    t.check("judged: a task that failed once and was then done does not stand on the board as failed", str_of(&r, "text").contains("something is missing") && first == "failed" && !["failed", "running", "planned"].contains(&how().as_str()), format!("{} {}", first, how()));

    // ---- finished work that waits for Apply: its role goes on from it, another role's task begins with the folder
    let _ = be.project_queue_mode(&pid, "click");
    let r = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write lily.rs // white"}));
    let a = last_sub(be, &pid, "coder");
    let (aid, bid) = (str_of(&a, "id").to_string(), str_of(&a, "board").to_string());
    let waits = wait_until(30000, || queued(&aid).is_some_and(|i| i["state"] == json!("ready"))) && !dir.join("lily.rs").exists();
    let r2 = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "board_id": bid, "task": "@write leaf.rs // round"}));
    let b = last_sub(be, &pid, "coder");
    let (b_id, wt) = (str_of(&b, "id").to_string(), std::path::PathBuf::from(str_of(&b["worktree"], "path")));
    t.check("judged: a role that goes on with its task has its own work from before, though nobody has applied it", waits && b["after"] == json!(aid) && wt.join("lily.rs").is_file() && wt.join("leaf.rs").is_file() && prompts().contains(&format!("finished work of your role that is not in the project's folder yet ({})", aid)), b.to_string());
    t.check("judged: the architect is told that the next piece begins with it", str_of(&r, "text").contains(&format!("next with board_id {} begins with these files", bid)), str_of(&r, "text"));
    let gone = wait_until(20000, || sub_by(be, &pid, &aid)["worktree"]["discarded"] == json!(true));
    let ready = wait_until(30000, || queued(&b_id).is_some_and(|i| i["state"] == json!("ready")));
    let done = be.sub_apply(&b_id);
    let both = wait_until(20000, || dir.join("lily.rs").is_file() && dir.join("leaf.rs").is_file());
    t.check("judged: approved, the newer one holds all of it: the older one no longer waits for Apply, and one Apply brings both", gone && ready && both && queued(&aid).is_none_or(|i| i["state"] == json!("discarded")), format!("{} {} {} {:?} {}", gone, ready, both, done.err(), str_of(&r2, "text")));
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "task": "@write sedge.rs // sharp"}));
    let a = last_sub(be, &pid, "coder");
    let (aid, bid) = (str_of(&a, "id").to_string(), str_of(&a, "board").to_string());
    let _ = tool_allowing(be, ev, lead(), json!({"tool": "delegate", "role": "coder", "board_id": bid, "task": "@write rush.rs // WRONG"}));
    let b = last_sub(be, &pid, "coder");
    t.check("judged: a newer one that is rejected does not take the good one away", b["after"] == json!(aid) && b["rejected"].is_object() && sub_by(be, &pid, &aid)["worktree"]["discarded"] != json!(true) && queued(&aid).is_some_and(|i| i["state"] != json!("discarded")), b.to_string());
}
