// The subagents of a chat (subagents.rs) end to end: the real agent, and stand-ins for the models. One chat's model hands pieces of work to
// another model, and gets their reports. What must hold: they know only their brief, they may no more than the chat, nothing goes to a
// company that may not have it, and one that declines ends it.
use super::chats_t::{desk, desk_end, flat};
use super::service_t::{Fake, KEY};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub fn subs_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("subs");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &ab)));
    if res.is_err() {
        t.check("subagents end-to-end ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path) {
    let f = Fake::start();
    let ws = ab.join("ws");
    let base = format!("http://127.0.0.1:{}/v1", f.port);
    let mut v = json!({"id": "", "known": "", "name": "Stand-in", "base": base, "api": "openai-completions"});
    let looked = be.service_look(&v, KEY).unwrap_or_default();
    let of = |id: &str| looked["models"].as_array().into_iter().flatten().find(|m| m["id"] == json!(id)).cloned().unwrap_or_default();
    (v["limit"], v["models"]) = (json!(5.0), json!([of("deep-1"), of("a/b:free")]));
    let sv = be.service_keep(&v, KEY).unwrap_or_default();
    let model = |m: &str| json!({"provider": "service", "id": format!("{}/{}", sv, m)});
    let local = |m: &str| json!({"provider": "local", "id": m});
    let here = ws.join("Chats");
    std::fs::create_dir_all(&here).unwrap();
    std::fs::write(here.join("note.txt"), "The tea is green.\n").unwrap();
    let answers = |c: &str| be.chat_history(c).map(|h| (h["streaming"] == json!(false), flat(&h).into_iter().filter(|l| l.starts_with("A ") && l.len() > 2).collect::<Vec<_>>())).unwrap_or_default();
    // a turn from its message to its end; what the model said last
    let turn = |c: &str, say: &str| -> String {
        let n = answers(c).1.len();
        if let Err(e) = be.chat_send(c, say, &[]) {
            return format!("not sent: {}", e);
        }
        wait_until(90000, || { let (still, l) = answers(c); still && l.len() > n });
        answers(c).1.last().cloned().unwrap_or_default()
    };
    let row = |c: &str| be.list_sessions().into_iter().find(|r| r["id"] == json!(c)).unwrap_or_default();
    let names = |b: &Value| b["tools"].as_array().into_iter().flatten().filter_map(|x| x["function"]["name"].as_str().map(String::from)).collect::<Vec<_>>();
    let posts_of = |from: usize, m: &str| f.posts()[from..].iter().filter(|q| q.body["model"] == json!(m)).map(|q| q.body.clone()).collect::<Vec<_>>();
    let hand = |v: Value| format!("@hand {}", v);

    // chosen or not
    let c = be.chat_new(None, None, Some(&model("deep-1")), None, None).unwrap_or_default();
    turn(&c, "hello");
    let before = f.posts().last().map(|q| names(&q.body)).unwrap_or_default();
    let put = be.subagents_set(&c, Some(&model("a/b:free")), None);
    t.check("Subagents: a chat has none until the owner chooses a model for them", !before.is_empty() && !before.iter().any(|n| n == "subagents") && put.as_ref().is_ok_and(|v| v["subagents"]["label"] == json!("B Free")), format!("{:?} {:?}", before, put));
    let n = f.posts().len();
    let said = turn(&c, &hand(json!({"tasks": ["@say one PIECE-A", "@say two PIECE-B"]})));
    let (lead, subs) = (posts_of(n, "deep-1"), posts_of(n, "a/b:free"));
    let tool = lead.first().and_then(|b| b["tools"].as_array().into_iter().flatten().find(|x| x["function"]["name"] == json!("subagents")).cloned()).unwrap_or_default();
    t.check("Subagents: then the chat's model has the tool, in the next turn of the same chat", tool["function"]["parameters"]["properties"]["tasks"]["items"]["type"] == json!("string"), tool.to_string());
    t.check("Subagents: both work on the other model, and their reports come back to the first", subs.len() == 2 && said.contains("REPORT one PIECE-A") && said.contains("REPORT two PIECE-B") && said.contains("subagent 1 of 2, B Free"), format!("{} {}", subs.len(), said));
    let whole = subs.iter().map(|b| b.to_string()).collect::<String>();
    t.check("Subagents: each knows its own brief and nothing of the chat", !whole.contains("hello") && !whole.contains("@hand") && subs.iter().all(|b| b.to_string().contains("PIECE-A") != b.to_string().contains("PIECE-B")), whole.chars().take(600).collect::<String>());
    t.check("Subagents: they only read, and have no subagents of their own", subs.iter().all(|b| { let l = names(b); l.iter().any(|n| n == "read") && !l.iter().any(|n| ["ask_owner", "write", "edit", "bash", "subagents"].contains(&n.as_str())) }), format!("{:?}", subs.first().map(|b| names(b))));
    let r = row(&c);
    let l = r["subs"].as_array().cloned().unwrap_or_default();
    let open = l.first().map(|s| be.sub_open(str_of(s, "id")).unwrap_or_default()).unwrap_or_default();
    t.check("Subagents: they stand under the chat, which is in no project for it, and each can be opened", l.len() == 2 && l.iter().all(|s| s["status"] == json!("done") && s["role"] == json!("subagent")) && r["project"].is_null() && flat(&open).iter().any(|x| x.contains("REPORT")), format!("{} {:?}", r, flat(&open)));
    let said = turn(&c, &hand(json!({"tasks": "@read what does note.txt say?"})));
    t.check("Subagents: one works in the chat's own folder", said.contains("Paid words.") && posts_of(n, "a/b:free").last().is_some_and(|b| b.to_string().contains("The tea is green")), said);

    // what they may
    let task = hand(json!({"tasks": ["@write made.txt"], "may_change": true}));
    let n = answers(&c).1.len();
    let _ = be.chat_send(&c, &task, &[]);
    let card = ev.wait(60000, |v| v["t"] == json!("approval") && v["tool"] == json!("write"));
    let (sid, req) = card.as_ref().map(|v| (str_of(v, "sid").to_string(), str_of(v, "reqId").to_string())).unwrap_or_default();
    let waits = row(&c);
    let none = !here.join("made.txt").exists();
    let _ = be.session_approval(&sid, &req, true);
    wait_until(60000, || { let (still, l) = answers(&c); still && l.len() > n });
    let said = answers(&c).1.last().cloned().unwrap_or_default();
    t.check("Subagents: one that may change files asks the owner first, and the chat shows that it waits", sid != c && none && waits["status"] == json!("waiting") && waits["subs"].as_array().is_some_and(|l| l.iter().any(|s| s["status"] == json!("waiting") && s["approvals"][0]["what"] == json!("made.txt"))), format!("{:?} {}", card, waits));
    t.check("Subagents: ... and after the yes the file is in the chat's folder, and the chat's model knows of it", here.join("made.txt").is_file() && said.contains("made.txt (created)"), said);

    // one lacks something: no refusal, so the chat's model hears what, and may hand it out again
    let n = f.posts().len();
    let a = turn(&c, &hand(json!({"tasks": ["@say BLOCKED: the third drawer is not in this folder"]})));
    let b = turn(&c, &hand(json!({"tasks": ["@say BLOCKED: the third drawer is not in this folder"]})));
    t.check("Subagents: one that says something is missing ends nothing: the chat's model hears what, and may hand the task out again", a.contains("could not do the task: the third drawer is not in this folder (This is no refusal.") && !a.contains("STOP") && !b.contains("STOP") && b.contains("could not do the task") && posts_of(n, "a/b:free").len() == 2, format!("{} | {}", a, b));

    // one declines
    let n = f.posts().len();
    let a = turn(&c, &hand(json!({"tasks": ["@refuse the second drawer"]})));
    let k = posts_of(n, "a/b:free").len();
    let b = turn(&c, &hand(json!({"tasks": ["@refuse the second drawer"]})));
    t.check("Subagents: a declined task ends there, and the same one is not handed out again", k == 1 && a.contains("DECLINED the task") && a.contains("STOP.") && b.contains("was declined by B Free") && posts_of(n, "a/b:free").len() == 1, format!("{} | {}", a, b));

    // stopped with the chat
    let _ = be.chat_send(&c, &hand(json!({"tasks": ["@long one"]})), &[]);
    let began = wait_until(30000, || f.posts().last().is_some_and(|q| q.body["model"] == json!("a/b:free") && q.sent > 3));
    let _ = be.session_abort(&c);
    let ended = wait_until(20000, || row(&c)["subs"].as_array().is_some_and(|l| l.last().is_some_and(|s| s["status"] == json!("stopped"))) && answers(&c).0);
    t.check("Subagents: Stop on the chat stops them too", began && ended, format!("{} {}", began, row(&c)["subs"]));

    // where a company may not
    let forced = ws.join("h1like").join("prog1");
    let shut = be.chat_new(None, Some(&forced.to_string_lossy()), Some(&local("fake-endpoint")), None, None).unwrap_or_default();
    let r = be.subagents_set(&shut, Some(&model("a/b:free")), None);
    // (chosen before the folder was closed: asked again at the call)
    be.lock().index["chats"][&shut]["subs"] = json!({"model": model("a/b:free"), "thinking": "off"});
    let n = f.posts().len();
    let v = be.subagents_run(&shut, &json!({"tasks": ["@say hello"]}));
    t.check("Subagents: in a folder that stays on this PC no company's model can be one, when it is chosen and at every call", r.as_ref().is_err_and(|e| e.contains("stays on this PC")) && v["isError"] == json!(true) && str_of(&v, "text").contains("stays on this PC") && f.posts().len() == n, format!("{:?} {}", r, v));
    let r = be.subagents_set(&shut, Some(&local("loads")), None);
    t.check("Subagents: ... and one on this PC can", r.as_ref().is_ok_and(|v| v["subagents"]["id"] == json!("loads")), format!("{:?}", r));
    // (the chat itself is in no such folder, but it spoke of one)
    let cu = be.chat_new(None, None, Some(&local("fake-endpoint")), None, None).unwrap_or_default();
    let put = be.subagents_set(&cu, Some(&model("a/b:free")), None).is_ok();
    turn(&cu, &format!("What is in {}?", forced.join("plan.txt").display()));
    let n = f.posts().len();
    let v = be.subagents_run(&cu, &json!({"tasks": ["@say hello"]}));
    let again = be.subagents_set(&cu, Some(&model("a/b:free")), None);
    t.check("Subagents: ... nor where such a folder came up in the chat", put && v["isError"] == json!(true) && str_of(&v, "text").contains("came up in this chat") && f.posts().len() == n && again.is_err(), format!("{} {} {:?}", put, v, again));
    let dir = ws.join("shut");
    let _ = std::fs::create_dir_all(&dir);
    let pid = be.project_create("Shut", &dir.to_string_lossy(), &local("fake-endpoint"), Some(&json!({"mode": "local-only", "providers": []}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let pc = be.chat_new(Some(&pid), None, None, None, None).unwrap_or_default();
    let r = be.subagents_set(&pc, Some(&model("a/b:free")), None);
    t.check("Subagents: nor in a project that is closed to it", !pc.is_empty() && r.as_ref().is_err_and(|e| e.contains("stays on this PC")), format!("{:?}", r));

    // two models on this PC that take turns: the first gives the room up, and gets it back
    let two = be.chat_new(None, None, Some(&local("fake-endpoint")), None, None).unwrap_or_default();
    let r = be.subagents_set(&two, Some(&local("loads")), None);
    let said = turn(&two, "TOOLSUBAGENTS please");
    let s = row(&two)["subs"][0].clone();
    t.check("Subagents: two models on this PC take turns, and the first goes on with the report", r.is_ok() && s["status"] == json!("done") && !said.is_empty(), format!("{:?} {} {}", r, s, said));

    // (a chat from before chats had a model of their own: it talks to the one that is loaded, and that one has to be there again)
    if let Some(o) = be.lock().index["chats"][&two].as_object_mut() {
        o.remove("model");
    }
    let said = turn(&two, "TOOLSUBAGENTS again");
    let l = row(&two)["subs"].as_array().cloned().unwrap_or_default();
    let up = be.model_view();
    t.check("Subagents: ... also in an old chat that follows the loaded model", l.len() == 4 && l.iter().all(|s| s["status"] == json!("done")) && !said.is_empty() && up["cardId"] == json!("fake-endpoint") && up["phase"] == json!("ready"), format!("{} {} {}", said, up["cardId"], json!(l)));

    // by command, and off again
    let on = be.command(Some(&two), None, "/subagents b free");
    let now = be.command(Some(&two), None, "/subagents");
    let off = be.command(Some(&c), None, "/subagents off");
    turn(&c, "thanks");
    let last = f.posts().last().map(|q| names(&q.body)).unwrap_or_default();
    let says = |r: &Result<Value, String>, w: &str| r.as_ref().is_ok_and(|v| str_of(v, "say").contains(w));
    t.check("Subagents: the command chooses them by name, tells who they are and takes them away", says(&on, "Subagents: B Free") && says(&now, "B Free") && says(&off, "No subagents") && !last.is_empty() && !last.iter().any(|n| n == "subagents"), format!("{:?} {:?} {:?} {:?}", on, now, off, last));
    team(t, be, ev, cfg, &f, &sv, &ws);
    passes(t, be, ev, cfg, &f, &sv, &ws);
}

/// a role of a team whose workers hand pieces of a task to subagents of their own (the owner, 29 Dec 2026)
fn team(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, f: &Fake, sv: &str, ws: &Path) {
    use super::arch_t::{last_sub, proj, tool_allowing};
    let model = |m: &str| json!({"provider": "service", "id": format!("{}/{}", sv, m)});
    let local = |m: &str| json!({"provider": "local", "id": m});
    let dir = ws.join("helped");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("note.txt"), "The kettle is red.\n");
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.email", "t@example.invalid"], &["config", "user.name", "T"], &["config", "core.autocrlf", "false"], &["add", "-A"], &["commit", "-q", "-m", "one"]] {
        let _ = crate::chain::git(cfg, a, &dir);
    }
    let pid = be.project_create("Helped", &dir.to_string_lossy(), &local("fake-endpoint"), Some(&json!({"mode": "cloud-ok", "providers": ["service"]}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let role = |name: &str, m: Value, perm: &str, h: Value| json!({"name": name, "model": m, "permission": perm, "maxCopies": 2, "job": "makes things", "helpers": h});
    let two = [role("coder", model("deep-1"), "write", model("a/b:free")), role("reader", model("deep-1"), "read", model("a/b:free")), role("alone", model("deep-1"), "write", Value::Null),
        role("other", model("deep-1"), "write", model("a/b:free"))];
    let made = be.project_set_roster(&pid, &two);
    let told = crate::projects::roster_text(&proj(be, &pid), &std::collections::HashMap::new());
    let line = |n: &str| told.lines().find(|l| l.contains(n)).unwrap_or_default().to_string();
    t.check("A role's subagents: chosen on the Team page, kept, and the architect knows which role has them",
        made.is_ok() && proj(be, &pid)["roster"][0]["helpers"]["id"] == model("a/b:free")["id"] && line("coder").contains("subagents of its own") && !line("alone").contains("subagents"), format!("{:?} {}", made.err(), told));
    let bad = be.project_set_roster(&pid, &[role("coder", local("fake-endpoint"), "write", local("loads"))]);
    let bad2 = be.project_set_roster(&pid, &[role("coder", model("deep-1"), "write", json!({"provider": "claude", "id": "claude-haiku-5-5"}))]);
    t.check("A role's subagents: two models of this PC cannot be a worker and its subagent, and a company the project may not use cannot be one", bad.as_ref().is_err_and(|e| e.contains("graphics card")) && bad2.is_err() && proj(be, &pid)["roster"].as_array().is_some_and(|l| l.len() == 4), format!("{:?} {:?}", bad, bad2));

    // one that writes: its subagent works in its copy, and what that one made is the worker's work
    let lead = be.chat_new(Some(&pid), None, None, None, None).unwrap_or_default();
    let ctx = || crate::arch::ToolCtx::lead(be, &pid, &lead);
    let give = |role: &str, v: Value| json!({"tool": "delegate", "role": role, "task": format!("@hand {}", v)});
    let n = f.posts().len();
    let out = tool_allowing(be, ev, ctx(), give("coder", json!({"tasks": ["@write made.txt PIECE-A"], "may_change": true})));
    let (w, h) = (last_sub(be, &pid, "coder"), last_sub(be, &pid, "subagent"));
    let diff = be.sub_diff(str_of(&w, "id")).map(|d| str_of(&d, "diff").to_string()).unwrap_or_default();
    let posts: Vec<Value> = f.posts()[n..].iter().map(|q| q.body.clone()).collect();
    let names = |b: &Value| b["tools"].as_array().into_iter().flatten().filter_map(|x| x["function"]["name"].as_str().map(String::from)).collect::<Vec<_>>();
    let of = |m: &str| posts.iter().filter(|b| b["model"] == json!(m)).cloned().collect::<Vec<_>>();
    t.check("A role's subagents: the worker hands a piece out, and gets the report", w["status"] == json!("done") && h["status"] == json!("done") && h["via"] == w["id"] && str_of(&out, "text").contains("HEARD"), format!("{} {} {}", out, w["status"], h));
    t.check("A role's subagents: what one made is part of the worker's work, and the project's folder is as it was", diff.contains("made by a subagent") && !dir.join("made.txt").exists() && h["worktree"].is_null() && w["changed"].as_array().is_some_and(|l| l.iter().any(|x| x.to_string().contains("made.txt"))), format!("{} {} {}", diff, h["worktree"], w["changed"]));
    t.check("A role's subagents: a subagent has none of its own, knows only its piece, and has no tool of the team",
        of("deep-1").first().is_some_and(|b| names(b).iter().any(|x| x == "subagents")) && !of("a/b:free").is_empty() && of("a/b:free").iter().all(|b| !names(b).iter().any(|x| ["subagents", "delegate", "ask_owner", "bash"].contains(&x.as_str())) && !b.to_string().contains("@hand")),
        format!("{:?}", posts.iter().map(names).collect::<Vec<_>>()));
    let applied = be.sub_apply(str_of(&w, "id"));
    t.check("A role's subagents: Apply on the worker brings it into the project, and the subagent has nothing to apply", applied.is_ok() && dir.join("made.txt").is_file() && be.sub_apply(str_of(&h, "id")).is_err(), format!("{:?}", applied));
    // what a worker's copy begins with: the folder as it is, also what nobody committed (asis.rs)
    let git = |a: &[&str]| crate::chain::git(cfg, a, &dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
    let _ = std::fs::write(dir.join("note.txt"), "The kettle is blue now.\n");
    let _ = std::fs::write(dir.join(".env"), "NAME=made up\n");
    let (head, index, n) = (git(&["rev-parse", "HEAD"]), git(&["diff", "--cached", "--name-only"]), f.posts().len());
    let _ = tool_allowing(be, ev, ctx(), json!({"tool": "delegate", "role": "alone", "task": "@write made.txt = said anew"}));
    let w = last_sub(be, &pid, "alone");
    let at = |x: &str| std::path::Path::new(str_of(&w["worktree"], "path")).join(x);
    let diff = be.sub_diff(str_of(&w, "id")).map(|d| str_of(&d, "diff").to_string()).unwrap_or_default();
    let heard = f.posts()[n..].first().map(|q| q.body.to_string()).unwrap_or_default();
    t.check("A worker's copy: it holds what the folder holds, also what nobody committed, and no file with keys",
        w["status"] == json!("done") && std::fs::read_to_string(at("note.txt")).is_ok_and(|x| x.contains("blue")) && at("made.txt").is_file() && !at(".env").exists(), w.to_string());
    t.check("A worker's copy: the worker is told so, and what is not in it", heard.contains("also what was not committed") && heard.contains(".env (it holds keys)"), heard.chars().take(1500).collect::<String>());
    t.check("A worker's copy: its changes are its own alone", diff.contains("said anew") && !diff.contains("kettle") && w["changed"].as_array().is_some_and(|c| c.len() == 1), format!("{} {}", w["changed"], diff));
    t.check("A worker's copy: the folder's own commits and list are as they were", git(&["rev-parse", "HEAD"]) == head && git(&["diff", "--cached", "--name-only"]) == index && dir.join(".env").is_file(), format!("{} {}", head, index));
    let on = be.sub_apply(str_of(&w, "id"));
    t.check("A worker's copy: a file that nobody committed can be changed and applied", on.is_ok() && std::fs::read_to_string(dir.join("made.txt")).is_ok_and(|x| x.contains("said anew")), format!("{:?}", on));
    let _ = std::fs::remove_file(dir.join(".env"));

    // one that only reads cannot have a piece written, and a role without them has no such tool
    let before = proj(be, &pid)["subs"].as_array().map_or(0, |l| l.len());
    let out = tool_allowing(be, ev, ctx(), give("reader", json!({"tasks": ["@write other.txt"], "may_change": true})));
    let after = proj(be, &pid)["subs"].as_array().map_or(0, |l| l.len());
    t.check("A role's subagents: the subagents of a role that only reads change nothing either", str_of(&out, "text").contains("only read") && after == before + 1 && !dir.join("other.txt").exists(), format!("{} {} {}", before, after, out));
    let n = f.posts().len();
    tool_allowing(be, ev, ctx(), json!({"tool": "delegate", "role": "alone", "task": "@say on my own"}));
    let l = f.posts()[n..].iter().map(|q| names(&q.body)).collect::<Vec<_>>();
    t.check("A role's subagents: a role without them has no such tool", !l.is_empty() && !l.iter().any(|x| x.iter().any(|y| y == "subagents")), format!("{:?}", l));

    // stopped with its worker: the worker is stopped, and nobody goes on for it
    let (be2, c2) = (be.clone(), ctx());
    // (a role that has done nothing yet: the coder remembers its task from before)
    let p = give("other", json!({"tasks": ["@long one"]}));
    let th = std::thread::spawn(move || be2.run_tool_as(&c2, &p));
    let began = wait_until(40000, || last_sub(be, &pid, "subagent")["status"] == json!("working") && f.posts().last().is_some_and(|q| q.body["model"] == json!("a/b:free") && q.sent > 3));
    let wid = str_of(&last_sub(be, &pid, "other"), "id").to_string();
    // (only the worker is named: its subagent has to go with it)
    let lid = { let mut c = be.lock(); c.projects.cancel.insert(wid.clone()); c.projects.sub_lids.get(&wid).copied() };
    lid.into_iter().for_each(|l| be.abort_live(l));
    let ended = wait_until(20000, || last_sub(be, &pid, "subagent")["status"] == json!("stopped") && last_sub(be, &pid, "other")["status"] == json!("stopped"));
    let end = th.join().unwrap_or_default();
    t.check("A role's subagents: Stop on the worker stops them too", began && lid.is_some() && ended, format!("{} {:?} {} {} {}", began, lid, end, last_sub(be, &pid, "subagent")["status"], last_sub(be, &pid, "other")["status"]));

    // the owner takes them away, or the company: asked again at the call
    let r = be.project_provider_switch(&pid, "service", true);
    let v = be.helpers_run(&pid, &lead, &wid, &dir, &json!({"tasks": ["@say hello"]}));
    let _ = be.project_provider_switch(&pid, "service", false);
    let off = be.project_set_roster(&pid, &[role("other", model("deep-1"), "write", Value::Null)]);
    let v2 = be.helpers_run(&pid, &lead, &wid, &dir, &json!({"tasks": ["@say hello"]}));
    t.check("A role's subagents: none once the owner switched the company or the role's subagents off", r.is_ok() && off.is_ok() && v["isError"] == json!(true) && v2["isError"] == json!(true), format!("{} {}", v, v2));
}

/// what one model declines goes to the next one of the owner's list, or stops (passon.rs)
fn passes(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, f: &Fake, sv: &str, ws: &Path) {
    let model = |m: &str| json!({"provider": "service", "id": format!("{}/{}", sv, m)});
    let chat = || be.chat_new(None, None, Some(&model("deep-1")), None, None).unwrap_or_default();
    let set = |on: bool, l: Vec<Value>| be.app_policy_set("onDecline", &json!({"on": on, "next": l})).is_ok();
    let posts = |from: usize| f.posts()[from..].iter().map(|q| str_of(&q.body, "model").to_string()).collect::<Vec<_>>();
    // a turn to its very end: nobody is at work and nothing is on its way
    let mut turn = |c: &str, say: &str| -> Vec<Value> {
        let m = ev.mark();
        if be.chat_send(c, say, &[]).is_err() {
            return vec![];
        }
        ev.wait(60000, |v| v["sid"] == json!(c) && v["t"] == json!("turn_over"));
        std::thread::sleep(std::time::Duration::from_millis(400));
        ev.since(m).iter().filter(|v| v["sid"] == json!(c)).cloned().collect()
    };
    let told = |l: &[Value], w: &str| l.iter().any(|v| v["t"] == json!("notice") && str_of(v, "text").contains(w));
    let of = |c: &str| be.lock().index["chats"][c]["model"].clone();
    let words = |c: &str| be.chat_history(c).map(|h| h["history"].as_array().cloned().unwrap_or_default()).unwrap_or_default();

    // off, as it comes: it stops
    let (c, n) = (chat(), f.posts().len());
    turn(&c, "@refuse-by deep-1 the top shelf");
    t.check("Declined: as it comes, what a model declines stops there", posts(n) == ["deep-1"] && of(&c) == model("deep-1"), format!("{:?} {}", posts(n), of(&c)));

    // on: the next one has it, in the same words, and the chat says so
    let on = set(true, vec![model("a/b:free")]);
    let (c, n) = (chat(), f.posts().len());
    let evs = turn(&c, "@refuse-by deep-1 the top shelf");
    let h = words(&c);
    let took = flat(&json!({"history": h}));
    let line = h.iter().filter(|m| m["role"] == json!("notice")).map(|m| str_of(m, "text").to_string()).collect::<Vec<_>>();
    let sent = f.posts().last().map(|q| q.body["messages"].as_array().and_then(|l| l.last()).map(|m| m["content"].to_string()).unwrap_or_default()).unwrap_or_default();
    t.check(
        "Declined: switched on, the next model of the list has the question at once, in the same words",
        on && posts(n) == ["deep-1", "a/b:free"] && took.last().is_some_and(|l| l.starts_with("A TOOK OVER deep-1 the top shelf")) && sent.contains("@refuse-by deep-1 the top shelf"),
        format!("{} {:?} {:?} {}", on, posts(n), took, sent),
    );
    t.check(
        "Declined: the chat says who declined and who took it over, live and in its history, where the question stands once",
        told(&evs, "declined. B Free takes it over.") && line.len() == 1 && line[0].contains("declined. B Free takes it over.") && took.iter().filter(|l| l.starts_with("U ")).count() == 1 && evs.iter().filter(|v| v["t"] == json!("turn_over")).count() == 1,
        format!("{:?} {:?}", line, took),
    );
    turn(&c, "@say and one more");
    t.check("Declined: the chat goes on with the model that took it over", of(&c) == model("a/b:free") && posts(n).last().is_some_and(|m| m == "a/b:free"), format!("{:?}", posts(n)));

    // everybody declines: each is asked once, and the chat has its own model again
    let (c, n) = (chat(), f.posts().len());
    let evs = turn(&c, "@refuse the whole shelf");
    t.check("Declined: when all of them decline it ends there, each was asked once, and the chat is back with its model", posts(n) == ["deep-1", "a/b:free"] && of(&c) == model("deep-1") && told(&evs, "declined too"), format!("{:?} {} {:?}", posts(n), of(&c), evs.iter().filter(|v| v["t"] == json!("notice")).collect::<Vec<_>>()));

    // what stays on this PC
    let shut = ws.join("h1like").join("prog1");
    let (c, n) = (chat(), f.posts().len());
    turn(&c, &format!("@refuse-by deep-1 what is in {}", shut.display()));
    let locked = be.policy_effective(&{
        let _ = std::fs::create_dir_all(&shut);
        be.project_create("Stays", &shut.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), Some(&json!({"mode": "local-only", "providers": []}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default()
    });
    t.check(
        "Declined: never where the work stays on this PC, nor in a chat that names such a folder",
        !posts(n).contains(&"a/b:free".to_string()) && locked["onDecline"]["on"] == json!(false) && be.pass_list(None, &shut).is_empty() && !be.pass_list(None, &ws.join("Chats")).is_empty(),
        format!("{:?} {}", posts(n), locked["onDecline"]),
    );

    // a subagent's task
    let c = be.chat_new(None, None, Some(&model("a/b:free")), None, None).unwrap_or_default();
    let _ = be.subagents_set(&c, Some(&model("deep-1")), None);
    let evs = turn(&c, &format!("@hand {}", json!({"tasks": ["@refuse-by deep-1 the lower shelf"]})));
    let l = be.list_sessions().into_iter().find(|r| r["id"] == json!(c)).map(|r| r["subs"].clone()).unwrap_or_default();
    let said = flat(&json!({"history": words(&c)})).last().cloned().unwrap_or_default();
    let recs = be.lock().projects.recs.get(crate::chats::PLAIN).map(|r| r["subs"].as_array().into_iter().flatten().filter(|s| s["parent"] == json!(c)).cloned().collect::<Vec<_>>()).unwrap_or_default();
    t.check(
        "Declined: a subagent's task goes to the next model too, and the chat's model hears who did it",
        said.contains("TOOK OVER") && said.contains("passed it on to B Free") && told(&evs, "takes it over, as you set it") && recs.len() == 2 && recs[0]["status"] == json!("refused") && recs[0]["passed"].is_object() && recs[1]["status"] == json!("done"),
        format!("{} {}", said, l),
    );

    // the chat is deleted: its subagents' own files and their lines go with it, those of other chats stay
    let of = |mine: bool| be.lock().projects.recs.get(crate::chats::PLAIN).map(|r| r["subs"].as_array().into_iter().flatten().filter(|s| (s["parent"] == json!(c)) == mine).filter_map(|s| s["file"].as_str().map(PathBuf::from)).filter(|f| f.is_file()).collect::<Vec<_>>()).unwrap_or_default();
    let (mine, others) = (of(true), of(false));
    let gone = be.session_delete(&c, true);
    let left = be.lock().projects.recs.get(crate::chats::PLAIN).is_some_and(|r| r["subs"].as_array().into_iter().flatten().any(|s| s["parent"] == json!(c)));
    t.check(
        "Subagents: a deleted chat takes the files of its subagents along, and nothing of another chat",
        gone.is_ok() && !mine.is_empty() && mine.iter().all(|f| !f.exists()) && !left && !others.is_empty() && others.iter().all(|f| f.exists()),
        format!("{:?} {:?} {} {}", gone.err(), mine, left, others.len()),
    );

    // a team's task: its board, its record, and the same task again
    let dir = ws.join("team");
    let _ = std::fs::create_dir_all(&dir);
    let pid = be.project_create("Team", &dir.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), Some(&json!({"mode": "cloud-ok", "providers": ["service"]}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let r = be.project_set_roster(&pid, &[json!({"name": "reader", "model": model("deep-1"), "permission": "read", "maxCopies": 1, "job": "reads"})]);
    let lead = be.chat_new(Some(&pid), None, None, None, None).unwrap_or_default();
    let run = |task: &str| be.run_tool(&pid, &lead, &json!({"tool": "delegate", "role": "reader", "task": task}));
    let a = run("@refuse-by deep-1 the left shelf");
    let rec = be.project_get(&pid).unwrap_or_default();
    let states = rec["board"].as_array().into_iter().flatten().map(|x| str_of(x, "status").to_string()).collect::<Vec<_>>();
    t.check(
        "Declined: a role's task goes to the next model, the board shows its end, and the record who declined it",
        r.is_ok() && a["isError"] != json!(true) && str_of(&a, "text").contains("TOOK OVER") && str_of(&a, "text").contains("passed it on to B Free") && states == ["review"] && rec["refused"][0]["passed"]["modelLabel"] == json!("B Free"),
        format!("{:?} {} {:?} {}", r.err(), a, states, rec["refused"]),
    );
    let n = f.posts().len();
    let (b, again) = (run("@refuse the right shelf"), run("@refuse the right shelf"));
    t.check("Declined: a role's task that all of them decline stops, and is not handed out again", posts(n) == ["deep-1", "a/b:free"] && b["stop"] == json!(true) && str_of(&again, "text").contains("Blocked"), format!("{:?} {} {}", posts(n), b, again));
    let off = set(false, vec![model("a/b:free")]);
    let n = f.posts().len();
    let z = run("@refuse-by deep-1 the last shelf");
    t.check("Declined: switched off again, a role's task stops at the first no", off && posts(n) == ["deep-1"] && z["stop"] == json!(true), format!("{:?} {}", posts(n), z));
    let _ = cfg;
}
