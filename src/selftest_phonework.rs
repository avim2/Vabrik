// What a phone does beyond chats (phonework.rs): a new project, its team, the work that waits, its repository, the board, a
// plan, a search, names, archive and delete. Called from selftest_phone.rs with a connected phone. No network: the
// repository's "host" is a bare folder beside it, and every source of the Research page is off.
use super::{T, wait_until};
use crate::chain::git;
use crate::core::Backend;
use crate::util::*;
use odlink::PhoneSession;
use serde_json::{Value, json};
use std::path::Path;

fn err_has(r: &Result<Value, String>, x: &str) -> bool {
    r.as_ref().is_err_and(|e| e.contains(x))
}

pub fn work_along(t: &mut T, a: &Backend, s: &PhoneSession, fb: &Path, hidden: &str, pfp: &str) {
    let cfg = a.cfg.clone();
    let call = |op: &str, v: Value| s.call(op, v, 60000);
    let local = json!({"provider": "local", "id": "fake-endpoint"});
    let claude = super::chats_t::claude();
    t.check("phone work: the first line says that this PC can do teams, work, research and plans", ["team", "work", "research", "plan"].iter().all(|x| s.hello["can"].as_array().is_some_and(|c| c.iter().any(|y| y == x))), s.hello["can"].to_string());

    // ---------------------------------------------------------------- a new project
    let n = call("project_new", json!({"name": "Bird feeder", "model": local}));
    let pid = n.as_ref().map(|v| str_of(v, "pid").to_string()).unwrap_or_default();
    let c = call("project_new", json!({"name": "..\\..\\Out: there?", "model": claude}));
    let cid = c.as_ref().map(|v| str_of(v, "pid").to_string()).unwrap_or_default();
    let again = call("project_new", json!({"name": "Bird feeder", "model": local})).and_then(|v| a.project_get(str_of(&v, "pid")));
    let (p1, p2) = (a.project_get(&pid).unwrap_or_default(), a.project_get(&cid).unwrap_or_default());
    let dir = Path::new(str_of(&p1, "folder")).to_path_buf();
    let in_ws = |p: &Value| Path::new(str_of(p, "folder")).parent() == Some(cfg.workspace.as_path());
    t.check(
        "phone project: a name makes a project with a new folder in the workspace, git and a first commit; a name is never a place, and an old folder is never taken",
        in_ws(&p1) && in_ws(&p2) && dir.ends_with("Bird feeder") && git(&cfg, &["rev-parse", "HEAD"], &dir).is_ok() && again.as_ref().is_ok_and(|p| in_ws(p) && p["folder"] != p1["folder"]) && call("project_new", json!({"name": " .. "})).is_err(),
        format!("{:?} {:?} {:?} {} {}", n, c, again.as_ref().map(|p| p["folder"].clone()), p1["folder"], p2["folder"]),
    );
    t.check("phone project: with a local model it stays on this PC; with a maker's model it is open to that maker and no other", p1["boundary"]["mode"] == json!("local-only") && p2["boundary"] == json!({"mode": "cloud-ok", "providers": ["claude"]}), format!("{} {}", p1["boundary"], p2["boundary"]));

    // (no model named: the last choice leads it, though a project beside it stays on this PC. The owner, 31 Dec 2026: every new one was refused)
    let was = std::mem::replace(&mut a.lock().index["last"], json!({"provider": "claude", "id": claude["id"], "thinking": "low"}));
    let f = call("project_new", json!({"name": "Fish pond"})).and_then(|v| a.project_get(str_of(&v, "pid")));
    let g = call("project_new", json!({"name": "Fish pond", "model": claude, "thinking": "low"})).and_then(|v| a.project_get(str_of(&v, "pid")));
    let there = a.chat_first(&cfg.workspace).map(|x| x.0);
    a.lock().index["last"] = was;
    t.check(
        "phone project: a project that stays on this PC does not keep a company out of a new one beside it",
        p1["boundary"]["mode"] == json!("local-only") && f.as_ref().is_ok_and(|p| p["architect"]["id"] == claude["id"] && p["boundary"]["providers"] == json!(["claude"])) && there.as_ref().map_or(true, |m| m["provider"] == json!("local")),
        format!("{:?} {:?}", f.as_ref().map(|p| p["architect"].clone()), there),
    );
    t.check("phone project: it is led by the model and the effort of the phone's box", g.as_ref().is_ok_and(|p| p["architect"]["id"] == claude["id"] && p["thinking"] == json!("low")), format!("{:?}", g.map(|p| (p["architect"].clone(), p["thinking"].clone()))));

    let rows = call("projects", json!({})).unwrap_or_default();
    let lead = |id: &str| rows["list"].as_array().into_iter().flatten().find(|p| p["id"] == json!(id)).map(|p| (p["architect"].clone(), p["model"].clone())).unwrap_or_default();
    let sub = |m: Value, saved: Value| a.name_of(&m, &saved);
    t.check(
        "phone project: a project and its helpers name their models as the menu does, never by the maker's id; one of another PC, and one that is gone, by the name they had",
        lead(&cid) == (json!("Sonnet 5.5"), json!("Sonnet 5.5")) && lead(&pid).0 == json!("Fake model (endpoint)")
            && sub(claude.clone(), json!(null)) == json!("Sonnet 5.5") && sub(local.clone(), json!("fake-endpoint")) == json!("Fake model (endpoint)")
            && sub(json!({"provider": "node", "id": "n/x"}), json!("Big one (Attic)")) == json!("Big one (Attic)") && sub(json!({"provider": "local", "id": "gone"}), json!("Old one")) == json!("Old one") && sub(json!(null), json!(null)).is_null(),
        format!("{:?} {:?}", lead(&cid), lead(&pid)),
    );

    let none = json!({"pid": crate::chats::PLAIN, "role": "coder", "architect": true, "title": "x", "text": "x", "do": "commit"});
    let let_in: Vec<&str> = ["team", "team_set", "work", "work_do", "board_add", "plan_new", "plan", "new_session", "pages", "sessions", "chat_new"].into_iter().filter(|op| call(op, none.clone()).is_ok()).collect();
    t.check("phone project: what chats without a project share is no project: a device that names it gets nothing", a.lock().projects.recs.contains_key(crate::chats::PLAIN) && let_in.is_empty(), format!("{:?}", let_in));

    // ---------------------------------------------------------------- the team
    let role = |n: &str, perm: &str| json!({"name": n, "model": local, "permission": perm, "maxCopies": 1, "thinking": "", "job": "does things"});
    let _ = a.project_set_roster(&pid, &[role("coder", "write"), role("tester", "run")]);
    let _ = a.project_set_roster(&cid, &[role("coder", "write")]);
    let v = call("team", json!({"pid": pid})).unwrap_or_default();
    let no = call("team_set", json!({"pid": pid, "role": "coder", "model": claude}));
    let no2 = call("team_set", json!({"pid": pid, "architect": true, "model": claude}));
    let yes = call("team_set", json!({"pid": cid, "role": "Coder", "model": claude, "thinking": "low"}));
    let arch = call("team_set", json!({"pid": cid, "architect": true, "thinking": "max"}));
    let who = call("team_set", json!({"pid": cid, "role": "painter", "thinking": "low"}));
    // a maker that is not in the project yet: the question, and one press on it
    let of = |k: &str| a.lock().projects.recs.get(&pid).map(|r| r[k].clone()).unwrap_or_default();
    let (was, roles) = (of("boundary"), of("roster"));
    let q = no.clone().unwrap_or_default();
    let mut again = q["again"].clone();
    again["yes"] = json!(true);
    let mut other = again.clone();
    other["seen"] = json!("0123");
    let other = call(str_of(&q, "op"), other);
    let shut = of("boundary") == was && of("roster") == roles;
    let done = call(str_of(&q, "op"), again);
    t.check(
        "phone team: a model of a maker that is not in the project: a question that names maker and project, a yes to another question does nothing, and one press lets it in and sets the role",
        str_of(&q, "ask").contains("Let Claude into \"Bird feeder\"?") && str_of(&q, "ask").contains("only models on this PC") && str_of(&q, "button") == "Let it in" && shut && other.is_err() && done.is_ok()
            && of("boundary")["providers"] == json!(["claude"]) && of("boundary")["mode"] == json!("cloud-ok") && of("roster")[0]["model"] == claude,
        format!("{} {:?} {:?}", q, other, done),
    );
    let _ = a.project_set_roster(&pid, roles.as_array().map(|l| l.as_slice()).unwrap_or_default());
    let _ = a.project_update(&pid, &json!({"boundary": was}));
    t.check(
        "phone team: who is in it, with model, effort and what each may do, and what runs by itself in words",
        v["architect"]["label"].is_string() && v["roles"].as_array().is_some_and(|r| r.len() == 2 && r[0]["may"] == json!("write") && r[1]["may"] == json!("test") && r[0]["model"]["label"].is_string()) && v["auto"].as_array().is_some_and(|a| a.len() > 5 && a.iter().all(|x| !str_of(x, "title").is_empty() && !str_of(x, "say").is_empty())),
        v.to_string(),
    );
    t.check(
        "phone team: another model or effort for a role or the architect; one of a maker that is not in the project only after a question",
        no.as_ref().is_ok_and(|v| v["ask"].is_string()) && no2.as_ref().is_ok_and(|v| v["again"]["architect"] == json!(true)) && yes.as_ref().is_ok_and(|v| v["roles"][0]["model"]["label"] == json!("Sonnet 5.5") && v["roles"][0]["thinking"] == json!("low")) && arch.as_ref().is_ok_and(|v| v["architect"]["thinking"] == json!("max") && v["architect"]["label"] == json!("Sonnet 5.5")) && err_has(&who, "no role"),
        format!("{:?} {:?} {:?} {:?} {:?}", no, no2, yes, arch, who),
    );

    // judging every piece (judged.rs): the project's switch and the role's stand there only where somebody judges
    let page = |pg: &str| call("set_page", json!({"page": pg, "pid": pid})).unwrap_or_default();
    let key = |v: &Value, k: &str| v["items"].as_array().into_iter().flatten().find(|x| x["key"] == json!(k)).cloned();
    let none = key(&page("p:"), "judging").or(key(&page("p:role:coder"), "tries"));
    let _ = a.project_set_roster(&pid, &[role("coder", "write"), role("tester", "run"), role("judge", "read")]);
    let (all, one) = (key(&page("p:"), "judging"), key(&page("p:role:judge"), "tries"));
    let set = |pg: &str, k: &str| call("set_do", json!({"page": pg, "pid": pid, "key": k, "value": false}));
    let (s1, s2) = (set("p:", "judging"), set("p:role:judge", "tries"));
    let r = a.project_get(&pid).unwrap_or_default();
    let made = a.playbook_save(&pid, "Judged", "");
    let book = a.playbook_get("Judged").unwrap_or_default().to_string();
    t.check(
        "phone project: \"Judge every piece of code\" and a judge's \"Runs tests\" stand there where somebody judges, and can be switched off",
        none.is_none() && all.is_some_and(|x| x["on"] == json!(true)) && one.is_some_and(|x| x["on"] == json!(true)) && s1.is_ok() && s2.is_ok() && r["judging"] == json!("off") && r["roster"][2]["tries"] == json!(false),
        format!("{:?} {:?} {:?} {}", none, s1, s2, r["roster"]),
    );
    t.check("a playbook made from a project keeps both switches", book.contains("\"judging\":\"off\"") && book.contains("\"tries\":false"), format!("{:?} {}", made.err(), book));
    let _ = a.project_judging(&pid, true);
    // a stronger model takes over what keeps failing (stepup.rs): the phone has the switch, and a playbook does not carry it
    let was = key(&page("p:"), "stepup");
    let s = call("set_do", json!({"page": "p:", "pid": pid, "key": "stepup", "value": true}));
    let _ = a.playbook_save(&pid, "Stepped", "");
    let book = a.playbook_get("Stepped").unwrap_or_default().to_string();
    let on = a.project_get(&pid).is_ok_and(|r| crate::stepup::on(&r)) && key(&page("p:"), "stepup").is_some_and(|x| x["on"] == json!(true));
    t.check(
        "phone project: \"A stronger model takes over what keeps failing\" is off at first, can be switched on, and is no part of a playbook",
        was.is_some_and(|x| x["on"] == json!(false)) && s.is_ok() && on && book.len() > 20 && !book.to_lowercase().contains("stepup"),
        format!("{:?} {} {}", s, on, book),
    );
    let _ = a.project_stepup(&pid, false);
    // another maker's model reads the plan (second.rs)
    let was = key(&page("p:"), "second");
    let s = call("set_do", json!({"page": "p:", "pid": pid, "key": "second", "value": true}));
    let on = a.project_get(&pid).is_ok_and(|r| crate::second::on(&r));
    t.check("phone project: \"Another maker's model reads the plan first\" is off at first and can be switched on", was.is_some_and(|x| x["on"] == json!(false)) && s.is_ok() && on, format!("{:?} {}", s, on));
    let _ = a.project_second(&pid, false);
    // two makers for the piece that matters most (twomakers.rs)
    let was = key(&page("p:"), "two");
    let s = call("set_do", json!({"page": "p:", "pid": pid, "key": "two", "value": true}));
    let on = a.project_get(&pid).is_ok_and(|r| crate::twomakers::on(&r));
    t.check("phone project: \"Two makers build the piece that matters most\" is off at first and can be switched on", was.is_some_and(|x| x["on"] == json!(false)) && s.is_ok() && on, format!("{:?} {}", s, on));
    let _ = a.project_two(&pid, false);
    let _ = a.project_set_roster(&pid, &[role("coder", "write"), role("tester", "run")]);

    // ---------------------------------------------------------------- the board
    let b = call("board_add", json!({"pid": pid, "title": "Paint the roof", "about": "Green, please"}));
    let id = b.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
    let nt = call("board_note", json!({"pid": pid, "id": id, "text": "Or blue"}));
    let rec = a.project_get(&pid).unwrap_or_default();
    let dig = crate::board::digest(&rec, 1, false);
    t.check("phone board: a task and a note from the phone are on the board as the owner's, where the architect reads them", b.is_ok() && nt.is_ok() && dig.contains("Paint the roof") && dig.contains("Or blue") && rec["board"][0]["by"] == json!("owner") && rec["board"][0]["brief"] == json!("Green, please"), format!("{:?} {:?} {}", b, nt, dig));

    // ---------------------------------------------------------------- work
    for args in [&["config", "user.name", "Owner Test"][..], &["config", "user.email", "owner@example.invalid"]] {
        let _ = git(&cfg, args, &dir);
    }
    let base = git(&cfg, &["rev-parse", "HEAD"], &dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
    let make = |sub: &str, file: &str, text: &str| {
        let (path, branch) = (cfg.state_dir.join("worktrees").join(&pid).join(sub), format!("od/{}", sub));
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let ps = path.to_string_lossy().into_owned();
        let _ = git(&cfg, &["worktree", "add", "-q", "-b", &branch, &ps, &base], &dir);
        let _ = std::fs::write(path.join(file), text);
        let _ = git(&cfg, &["add", "-A"], &path).and_then(|_| git(&cfg, &["commit", "-q", "-m", "work"], &path));
        let rec = json!({"id": sub, "role": "coder", "task": format!("Write {}", file), "status": "done", "modelLabel": "Fake", "worktree": {"path": ps, "branch": branch, "base": base}, "ended": now_ms()});
        let _ = a.with_proj(&pid, |r| {
            r["subs"].as_array_mut().unwrap().push(rec.clone());
            Ok(())
        });
        a.mq_enqueue(&pid, &rec);
    };
    make("s-phone1", "roof.txt", "green\nand high\n");
    make("s-phone2", "door.txt", "red\n");
    let row = |v: &Value, id: &str| v["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!(id)).cloned().unwrap_or_default();
    wait_until(30000, || call("work", json!({"pid": pid})).is_ok_and(|v| ["s-phone1", "s-phone2"].iter().all(|i| row(&v, i)["state"] == json!("ready"))));
    let count = || call("projects", json!({})).ok().and_then(|v| v["list"].as_array()?.iter().find(|p| p["id"] == json!(pid)).map(|p| p["work"].clone())).unwrap_or_default();
    let (n2, w) = (count(), call("work", json!({"pid": pid})).unwrap_or_default());
    let r = row(&w, "s-phone1");
    let d = call("work_diff", json!({"pid": pid, "id": "s-phone1"})).unwrap_or_default();
    t.check(
        "phone work: what waits is listed with its size and its tests, and its changes can be read",
        n2 == json!(2) && r["title"] == json!("Write roof.txt") && r["files"] == json!(1) && r["plus"] == json!(2) && r["minus"] == json!(0) && r["canApply"] == json!(true) && r["test"] == json!("not run") && w["git"]["branch"] == json!("main") && w["git"]["ahead"].is_null()
            && d["files"][0]["path"] == json!("roof.txt") && str_of(&d["files"][0], "text").contains("+green") && d["files"].as_array().is_some_and(|f| f.len() == 1),
        format!("{} {} {}", n2, w, d),
    );
    let ap = call("work_do", json!({"pid": pid, "id": "s-phone1", "do": "apply"}));
    wait_until(30000, || call("work", json!({"pid": pid})).is_ok_and(|v| row(&v, "s-phone2")["state"] == json!("ready")));
    let twice = call("work_do", json!({"pid": pid, "id": "s-phone1", "do": "apply"}));
    let ask = call("work_do", json!({"pid": pid, "id": "s-phone2", "do": "reject"}));
    let still = row(&call("work", json!({"pid": pid})).unwrap_or_default(), "s-phone2")["state"] == json!("ready");
    let gone = call("work_do", json!({"pid": pid, "id": "s-phone2", "do": "reject", "yes": true}));
    let w = call("work", json!({"pid": pid})).unwrap_or_default();
    t.check(
        "phone work: Apply puts it into the folder; throwing work away asks first, because it is gone then",
        ap.as_ref().is_ok_and(|v| str_of(v, "toast").starts_with("Applied")) && dir.join("roof.txt").is_file() && twice.is_err() && ask.as_ref().is_ok_and(|v| str_of(v, "ask").contains("cannot be brought back")) && still && gone.is_ok() && row(&w, "s-phone1")["state"] == json!("applied") && row(&w, "s-phone2").is_null() && !dir.join("door.txt").exists() && count() == json!(0),
        format!("{:?} {:?} {:?} {} {:?} {}", ap, twice, ask, still, gone, w),
    );
    // the repository: a bare folder plays the host
    let host = fb.join("host.git");
    let _ = std::fs::create_dir_all(&host);
    let _ = git(&cfg, &["init", "-q", "--bare", "-b", "main"], &host);
    let c1 = call("work_do", json!({"pid": pid, "do": "commit", "text": "Roof"}));
    let lone = call("work_do", json!({"pid": pid, "do": "push"}));
    let _ = git(&cfg, &["remote", "add", "origin", &host.to_string_lossy()], &dir);
    let pr = call("work_do", json!({"pid": pid, "id": "s-phone1", "do": "pull_request"}));
    let p1 = call("work_do", json!({"pid": pid, "do": "push"}));
    let there = git(&cfg, &["log", "-1", "--format=%s", "main"], &host).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
    let w = call("work", json!({"pid": pid})).unwrap_or_default();
    let other = call("work_do", json!({"pid": pid, "do": "merge"}));
    let stray = call("work_diff", json!({"pid": cid, "id": "s-phone1"}));
    t.check(
        "phone work: commit and push are the window's buttons; a pull request says what is missing; nothing else can be done, and work is only reached through its own project",
        c1.as_ref().is_ok_and(|v| str_of(v, "toast").contains("Roof")) && lone.is_err() && pr.is_err() && p1.is_ok() && there == "Roof" && w["git"]["changed"] == json!(0) && w["git"]["ahead"] == json!(0) && other.is_err() && stray.is_err(),
        format!("{:?} {:?} {:?} {:?} {} {} {:?} {:?}", c1, lone, pr, p1, there, w["git"], other, stray),
    );

    // Push looks first, and the device asks
    let key = format!("ghp_{}", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z2A");
    let _ = std::fs::write(dir.join("notes.txt"), format!("token {}\n", key));
    let _ = call("work_do", json!({"pid": pid, "do": "commit", "text": "Notes"}));
    let top = || git(&cfg, &["log", "-1", "--format=%s", "main"], &host).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
    let ask = call("work_do", json!({"pid": pid, "do": "push"}));
    let held = top();
    // (as the app does it: what the answer says to send again, with a yes)
    let mut again = ask.as_ref().map(|v| v["again"].clone()).unwrap_or_default();
    again["yes"] = json!(true);
    let yes = call("work_do", again);
    let log = call("log", json!({})).unwrap_or_default().to_string();
    t.check(
        "phone work: a push that holds what looks like a key asks first, with the file and the kind; \"yes\" sends it; the key is in no answer and no log",
        ask.as_ref().is_ok_and(|v| str_of(v, "ask").contains("notes.txt") && str_of(v, "ask").contains("GitHub token") && !v.to_string().contains(&key[..12])) && held == "Roof"
            && yes.as_ref().is_ok_and(|v| str_of(v, "toast").starts_with("Pushed anyway")) && top() == "Notes" && log.contains("Pushed anyway") && !log.contains(&key[..12]),
        format!("{:?} {} {:?} {}", ask, held, yes, top()),
    );

    // Pull request: offered where the window offers it, and the request with the piece's number gets as far as the question. (The
    // address is one that no name server knows, and nobody says yes)
    make("s-phone3", "gate.txt", &format!("token {}\n", key));
    wait_until(30000, || call("work", json!({"pid": pid})).is_ok_and(|v| row(&v, "s-phone3")["state"] == json!("ready")));
    let can = |id: &str| row(&call("work", json!({"pid": pid})).unwrap_or_default(), id)["canPull"].clone();
    let folder_only = can("s-phone3");
    let _ = git(&cfg, &["remote", "set-url", "origin", "https://code.example.invalid/owner/roof.git"], &dir);
    let offered = (can("s-phone1"), can("s-phone3"));
    let ask = call("work_do", json!({"pid": pid, "id": "s-phone3", "do": "pull_request"}));
    let none = call("work_do", json!({"pid": pid, "do": "pull_request"}));
    let mark = |f: &dyn Fn(&mut Value)| {
        let _ = a.with_proj(&pid, |r| {
            f(r);
            Ok(())
        });
    };
    let sub = |r: &mut Value, v: Value| r["subs"].as_array_mut().unwrap().iter_mut().filter(|s| s["id"] == json!("s-phone3")).for_each(|s| s["rejected"] = v.clone());
    mark(&|r| sub(r, json!({"role": "reviewer", "modelLabel": "Fake"})));
    let rejected = can("s-phone3");
    mark(&|r| sub(r, Value::Null));
    let q = a.project_get(&pid).unwrap_or_default()["queue"]["items"].as_array().and_then(|i| i.iter().find(|i| i["sub"] == json!("s-phone1")).map(|i| i["id"].clone())).unwrap_or_default();
    mark(&|r| r["pulls"] = json!([{"id": "pr-x", "items": [q], "state": "open"}]));
    let twice = (can("s-phone1"), can("s-phone3"));
    mark(&|r| r["pulls"] = json!([]));
    let _ = git(&cfg, &["remote", "set-url", "origin", &host.to_string_lossy()], &dir);
    let _ = call("work_do", json!({"pid": pid, "id": "s-phone3", "do": "reject", "yes": true}));
    let (yes, no) = (json!(true), json!(false));
    t.check(
        "phone work: a pull request is offered on finished work with a host to go to, not on work a review rejected or that is in one already; the request with its number gets to the question",
        folder_only == no && offered == (yes.clone(), yes.clone()) && rejected == no && twice == (no.clone(), yes.clone()) && none.is_err()
            && ask.as_ref().is_ok_and(|v| str_of(v, "ask").contains("what looks like a secret") && v["again"]["id"] == json!("s-phone3") && v["again"]["do"] == json!("pull_request") && v["button"] == json!("Push anyway") && !v.to_string().contains(&key[..12])),
        format!("{} {:?} {:?} {:?} {} {:?}", folder_only, offered, ask, none, rejected, twice),
    );

    // ---------------------------------------------------------------- a plan
    let bare = call("plan_new", json!({"pid": pid, "text": "Add a line"}));
    let _ = std::fs::create_dir_all(dir.join("src"));
    let _ = std::fs::write(dir.join("src").join("a.txt"), "one\ntwo\n");
    let _ = std::fs::write(dir.join("src").join("old.txt"), "gone soon\n");
    let _ = std::fs::write(dir.join("qchain.json"), r#"{"test_cmd":"node test/smoke.mjs","test_files":["test/smoke.mjs"]}"#);
    let n = call("plan_new", json!({"pid": pid, "text": "Add a line"}));
    let id = n.as_ref().map(|v| str_of(v, "id").to_string()).unwrap_or_default();
    let state = |want: &str| wait_until(60000, || call("plan", json!({"id": id})).is_ok_and(|v| v["state"] == json!(want)));
    let ready = state("plan_ready");
    let v1 = call("plan", json!({"id": id})).unwrap_or_default();
    let run = call("plan_do", json!({"id": id, "do": "run"}));
    let done = state("done");
    let v2 = call("plan", json!({"id": id})).unwrap_or_default();
    let ap = call("plan_do", json!({"id": id, "do": "apply"}));
    let l = call("plan", json!({"pid": pid})).unwrap_or_default();
    t.check(
        "phone plan: a request becomes a plan, runs, and is applied; each step says how far it is",
        err_has(&bare, "qchain.json") && !bare.as_ref().is_err_and(|e| e.contains(":\\")) && ready && v1["steps"].as_array().is_some_and(|s| !s.is_empty() && s.iter().all(|x| x["state"] == json!("pending") && !str_of(x, "about").is_empty())) && run.is_ok() && done && v2["steps"].as_array().is_some_and(|s| s.iter().all(|x| x["state"] == json!("passed"))) && str_of(&v2, "result").starts_with("Done")
            && ap.as_ref().is_ok_and(|v| str_of(v, "result").starts_with("Applied")) && l["list"].as_array().is_some_and(|l| l.len() == 1 && l[0]["id"] == json!(id)),
        format!("{:?} {:?} {} {} {:?} {} {} {:?} {}", bare, n, ready, v1, run, done, v2, ap, l),
    );

    // ---------------------------------------------------------------- research: with every source off nothing is asked
    for x in crate::research::SOURCES {
        let _ = a.research_set(&format!("source:{}", x.0), &json!(false));
    }
    let q = call("research_ask", json!({"q": "How tall is it?"}));
    t.check("phone research: a question that cannot be asked says why", err_has(&q, "Switch at least one on"), format!("{:?}", q));

    // ---------------------------------------------------------------- search, names, archive, delete
    let hs = a.chat_new(Some(hidden), None, None, None, None).unwrap_or_default();
    let _ = a.chat_send(&hs, "the word is XYLOPHONE", &[]);
    let n = call("chat_new", json!({"model": claude, "text": "Remember the xylophone, please\n@say noted"}));
    let sid = n.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    wait_until(30000, || [&hs, &sid].iter().all(|x| a.chat_history(x).is_ok_and(|h| h["streaming"] == json!(false) && h["history"].as_array().is_some_and(|a| a.len() >= 2))));
    let found = call("search", json!({"q": "Xylophone"})).unwrap_or_default();
    let _ = a.project_phone_set(hidden, true);
    let shown = call("search", json!({"q": "Xylophone"})).unwrap_or_default();
    let locked: Vec<Result<Value, String>> = vec![
        call("work", json!({"pid": hidden})),
        call("work_diff", json!({"pid": hidden, "id": "s-phone1"})),
        call("work_do", json!({"pid": hidden, "do": "commit"})),
        call("work_do", json!({"pid": hidden, "do": "push"})),
        call("plan", json!({"pid": hidden})),
        call("plan_new", json!({"pid": hidden, "text": "x"})),
    ];
    let team = call("team_set", json!({"pid": hidden, "architect": true, "model": claude}));
    let _ = a.project_phone_set(hidden, false);
    let ids = |v: &Value| v["list"].as_array().into_iter().flatten().map(|r| str_of(r, "sid").to_string()).collect::<Vec<_>>();
    t.check("phone search: finds the chat with the words; never one of a hidden project, nor of a folder that stays on the PC", ids(&found) == [sid.clone()] && str_of(&found["list"][0], "snippet").contains("xylophone") && ids(&shown) == [sid.clone()], format!("{} {}", found, shown));
    t.check("phone work: a project whose folder stays on the PC shows no work, no changes and no plan elsewhere, also when it is shown, and takes no maker's model", locked.iter().all(|r| err_has(r, "stays on the PC")) && err_has(&team, "stays on this PC"), format!("{:?} {:?}", locked, team));
    let dark: Vec<(&str, Value)> = vec![
        ("team", json!({"pid": hidden})),
        ("team_set", json!({"pid": hidden, "architect": true, "thinking": "low"})),
        ("work", json!({"pid": hidden})),
        ("work_diff", json!({"pid": hidden, "id": "x"})),
        ("work_do", json!({"pid": hidden, "id": "x", "do": "apply"})),
        ("board_add", json!({"pid": hidden, "title": "x"})),
        ("board_note", json!({"pid": hidden, "id": "t-1", "text": "x"})),
        ("plan_new", json!({"pid": hidden, "text": "x"})),
        ("plan", json!({"pid": hidden})),
        ("chat_rename", json!({"sid": hs, "title": "x"})),
        ("chat_archive", json!({"sid": hs, "on": true})),
        ("chat_delete", json!({"sid": hs})),
    ];
    let open: Vec<&str> = dark.into_iter().filter(|(op, v)| !err_has(&call(op, v.clone()), "hidden")).map(|x| x.0).collect();
    t.check("phone: every new request refuses a hidden project", open.is_empty() && a.row_of(&hs).is_some(), format!("{:?}", open));

    let rn = call("chat_rename", json!({"sid": sid, "title": "Music"}));
    let ar = call("chat_archive", json!({"sid": sid, "on": true}));
    let has = |v: Value| call("sessions", v).unwrap_or_default()["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!(sid)).cloned();
    let (now, arch) = (has(json!({})), has(json!({"archived": true})));
    let del = call("chat_delete", json!({"sid": sid}));
    t.check(
        "phone chats: rename, archive (its own list) and delete",
        rn.is_ok() && ar.is_ok() && now.is_none() && arch.as_ref().is_some_and(|r| r["title"] == json!("Music") && r["archived"] == json!(true)) && del.is_ok() && a.row_of(&sid).is_none(),
        format!("{:?} {:?} {:?} {:?} {:?}", rn, ar, now, arch, del),
    );
    let log = a.phone_log_read(200);
    let by = format!("owner (phone {})", pfp);
    let missing: Vec<&str> = ["project_new", "team_set", "board_add", "board_note", "work_do", "plan_new", "plan_do", "chat_rename", "chat_archive", "chat_delete", "research_ask"].into_iter().filter(|op| !log.iter().any(|e| e["op"] == json!(op) && str_of(e, "by") == by)).collect();
    t.check("phone: every change is in the phone log with who made it", missing.is_empty(), format!("{:?}", missing));
}
