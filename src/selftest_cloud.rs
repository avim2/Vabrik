// "Run in the cloud" (cloud.rs) with the stand-in for Claude's program in a real terminal without a window, and a bare repository in a folder
// for GitHub: what is refused before anything starts, what the program is told and what not, and what is written down of it.
use super::chats_t::{claude, desk, desk_end};
use super::{T, wait_until};
use crate::chain::git;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn cloud_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("cloud");
    let (be, _rx, cfg) = desk(&ab, llm, &[]);
    let (dir, bare) = (ab.join("ws").join("garden"), ab.join("garden.git"));
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::create_dir_all(&bare);
    let g = |a: &[&str]| git(&cfg, a, &dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_else(|e| format!("! {}", e));
    let _ = git(&cfg, &["init", "-q", "--bare", "-b", "main"], &bare);
    let conf = cfg.claude_config.clone();
    let mode = |m: &str| {
        let _ = std::fs::write(conf.join("fake-cloud.json"), json!({"mode": m}).to_string());
    };
    let calls = || -> Vec<Value> { std::fs::read_to_string(conf.join("fake-cloud.log")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() };
    let _ = std::fs::write(dir.join("plants.txt"), "tomato, sun\n");
    let p = be.project_create("Garden", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let rec = || be.lock().projects.recs.get(&pid).cloned().unwrap_or_default();
    let task = "Add \"basil, sun\" to plants.txt\nand say \\ what you did";
    let run = |x: &str| be.cloud_run(&pid, x, "");
    let no = |r: Result<Value, String>, words: &str| r.as_ref().err().is_some_and(|e| e.contains(words));

    // ---- before anything starts
    let off = run(task);
    let on = be.cloud_set(&pid, true);
    let bare_folder = run(task);
    g(&["init", "-q", "-b", "main"]);
    for a in [["config", "user.email", "t@example.invalid"], ["config", "user.name", "T"], ["config", "core.autocrlf", "false"]] {
        g(&a);
    }
    g(&["add", "-A"]);
    g(&["commit", "-q", "-m", "first"]);
    let nowhere = run(task);
    g(&["remote", "add", "origin", "https://github.com/somebody/garden.git"]);
    g(&["config", &format!("url.{}.insteadOf", bare.to_string_lossy().replace('\\', "/")), "https://github.com/somebody/garden.git"]);
    let unpushed = run(task);
    g(&["push", "-q", "-u", "origin", "main"]);
    let _ = std::fs::write(dir.join("plants.txt"), "tomato, shade\n");
    let changed = run(task);
    g(&["checkout", "-q", "--", "plants.txt"]);
    let key = run(&format!("Sign in with {} and look", ["ghp", "_", &"aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hJ6"[..36]].concat()));
    t.check(
        "cloud: off until it is switched on; then only a folder that is exactly what GitHub has, and no key in the task: otherwise nothing starts",
        no(off, "is off for this project") && on.is_ok() && no(bare_folder, "not a git repository") && no(nowhere, "Put this project on GitHub") && no(unpushed, "not on GitHub yet") && no(changed, "not committed") && no(key.clone(), "password or a key") && calls().is_empty(),
        format!("{:?} {:?} {}", on, key, calls().len()),
    );

    // ---- one goes
    mode("");
    let r = run(task).unwrap_or_else(|e| json!({"error": e}));
    let c = calls();
    let a: Vec<&str> = c.first().and_then(|x| x["argv"].as_array()).into_iter().flatten().filter_map(Value::as_str).collect();
    let at = |w: &str| a.iter().position(|x| *x == w).and_then(|i| a.get(i + 1)).copied().unwrap_or("");
    let one = rec()["cloud"]["runs"][0].clone();
    t.check(
        "cloud: the task goes to Claude's program in a terminal of its own, whole, with quotes and lines; none of this PC's connectors or project settings go along",
        c.len() == 1 && c[0]["tty"] == json!(true) && at("--cloud") == task && a.contains(&"--strict-mcp-config") && at("--setting-sources") == "user" && a.contains(&"--no-chrome") && c[0]["env"] == json!(["CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION", "CLAUDE_CONFIG_DIR"]), // (the first: set to "false")
        format!("{} {:?}", r, c),
    );
    t.check(
        "cloud: the run is kept with its address, its branch and commit, and stands in the list of what left this PC",
        str_of(&one, "id").starts_with("session_") && str_of(&one, "url") == format!("https://claude.ai/code/{}", str_of(&one, "id")) && one["branch"] == json!("main") && str_of(&one, "head") == g(&["rev-parse", "HEAD"]) && one["state"] == json!("runs")
            && rec()["egress"].as_array().is_some_and(|l| l.iter().any(|e| e["kind"] == json!("cloud run") && e["provider"] == json!("claude"))),
        one.to_string(),
    );
    let id = str_of(&one, "id").to_string();
    let said = be.cloud_say(&pid, &id, "- and the readme");
    let c = calls();
    let last: Vec<&str> = c.last().and_then(|x| x["argv"].as_array()).into_iter().flatten().filter_map(Value::as_str).collect();
    let other = be.cloud_say(&pid, "session_somebodyElses", "hello");
    t.check(
        "cloud: another message reaches the same run, and only a run of this project",
        said.is_ok() && c.len() == 2 && last.contains(&id.as_str()) && last.iter().any(|x| x.trim() == "- and the readme") && other.is_err() && rec()["cloud"]["runs"][0]["said"][0]["text"] == json!("- and the readme"),
        format!("{:?} {:?} {:?}", said, other, last),
    );

    // ---- what it says there
    let looks = || -> Vec<Value> { std::fs::read_to_string(conf.join("fake-teleport.log")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() };
    let look = be.cloud_look(&pid, &id);
    let r1 = rec()["cloud"]["runs"][0].clone();
    let again = be.cloud_look(&pid, &id);
    let r2 = rec()["cloud"]["runs"][0].clone();
    let l = looks();
    let who: Vec<&str> = r1["chat"].as_array().into_iter().flatten().map(|x| str_of(x, "who")).collect();
    let room = cfg.state_dir.join("worktrees").join(&pid).join(format!("cloud-{}", id));
    let left: Vec<String> = std::fs::read_dir(&room).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("vabrik-chat")).collect();
    t.check(
        "cloud: the whole chat of a run is fetched and shown: what was asked, what it did and what it said",
        look.is_ok() && again.is_ok() && who == ["you", "did", "claude", "you", "did", "claude"] && r1["chat"][0]["text"] == json!(task) && str_of(&r1["chat"][2], "text").starts_with("Done with **Add \"basil, sun\" to plants.txt**.\n\n- the first thing\n- Error: is"),
        format!("{:?} {:?} {}", look, again, r1),
    );
    t.check(
        "cloud: it is at work until its last word stays the same; fetching sends nothing, happens in a copy of its own and leaves no file there",
        r1["state"] == json!("runs") && r2["state"] == json!("rests") && l.len() == 2 && l.iter().all(|x| x["sent"].is_null() && x["cwd"].as_str().is_some_and(|c| c.replace('\\', "/").ends_with(&format!("cloud-{}", id)))) && left.is_empty()
            && g(&["status", "--porcelain"]).is_empty() && g(&["symbolic-ref", "--short", "HEAD"]) == "main" && calls().len() == 2,
        format!("{} {} {:?} {:?}", r1["state"], r2["state"], l, left),
    );
    let _ = std::fs::write(conf.join("fake-notice"), "");
    let over = be.cloud_look(&pid, &id);
    let l = looks();
    t.check(
        "cloud: a notice of Claude's own program over its prompt is closed, never answered for the person, and the chat still comes",
        over.is_ok() && l.iter().any(|x| x["closed"] == json!(true)) && l.iter().all(|x| x["chose"].is_null() && x["sent"].is_null()) && rec()["cloud"]["runs"][0]["chat"] == r2["chat"],
        format!("{:?} {:?}", over, l),
    );
    let strange = be.cloud_look(&pid, "session_somebodyElses");
    let _ = std::fs::rename(conf.join("fake-cloud-chats.log"), conf.join("away.log"));
    let gone = be.cloud_look(&pid, &id);
    let kept = rec()["cloud"]["runs"][0].clone();
    let _ = std::fs::rename(conf.join("away.log"), conf.join("fake-cloud-chats.log"));
    t.check(
        "cloud: a chat that cannot be fetched says why and keeps what was there; a run of nobody here is not looked for",
        strange.is_err() && no(gone.clone(), "Session not found") && str_of(&kept, "why").contains("Session not found") && kept["chat"] == r2["chat"] && looks().len() == 5,
        format!("{:?} {:?}", strange, gone),
    );

    // ---- what the program asks
    mode("upload");
    let up = run("again");
    mode("asks");
    let asks = run("again");
    mode("error");
    let err = run("again");
    let _ = std::fs::remove_file(conf.join("fake-trusted.txt"));
    mode("elsewhere");
    let other = run("again");
    t.check(
        "cloud: the offer to upload the folder is refused; a question nobody foresaw and a wrong folder end it; an error is said in the program's words",
        no(up.clone(), "refused") && no(asks.clone(), "MCP servers") && no(err.clone(), "Unable to create") && no(other.clone(), "another folder") && rec()["cloud"]["runs"].as_array().is_some_and(|l| l.len() == 1) && !conf.join("fake-trusted.txt").exists(),
        format!("{:?} {:?} {:?} {:?}", up, asks, err, other),
    );

    // ---- off is off at once, also in the middle of a start; what left stands in the list of what left
    mode("slow");
    let sent = || std::fs::read_to_string(crate::egress::egress_file(&cfg, &pid)).unwrap_or_default().matches("never answered").count();
    let n = calls().len();
    let (was, from) = (looks().len(), now_ms());
    let (going, off) = std::thread::scope(|s| {
        let h = s.spawn(|| run("a task that is never answered"));
        let _ = wait_until(20000, || calls().len() > n);
        let logged = sent();
        let off = be.cloud_set(&pid, false);
        (h.join().unwrap_or(Err("?".into())), (off, logged))
    });
    let look = be.cloud_look(&pid, &id);
    let copies = std::fs::read_dir(cfg.state_dir.join("worktrees").join(&pid)).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("cloud-")).count();
    let why = rec()["cloud"]["runs"][0]["why"].clone();
    t.check(
        "cloud: switched off while one is starting: that one ends, no look goes on, the copies here are gone, and the task stands in the list of what left",
        no(going.clone(), "switched off while it was starting") && off.0.is_ok() && off.1 > 0 && now_ms() - from < 12000 && no(look.clone(), "is off for this project") && looks().len() == was && copies == 0 && !str_of(&json!({"w": why}), "w").contains("is off")
            && rec()["cloud"]["runs"].as_array().is_some_and(|l| l.len() == 1),
        format!("{:?} {:?} {:?} {} ms {} copies {}", going, off, look, now_ms() - from, copies, why),
    );
    let hooks = calls().iter().filter(|c| c["argv"].as_array().is_some_and(|a| !a.contains(&json!("-p")))).all(|c| str_of(c, "hooks").starts_with("core.hooksPath=") && str_of(c, "hooks").ends_with("no-hooks"));
    t.check("cloud: the program runs none of the repository's own hooks here", hooks, format!("{:?}", calls().last()));

    // ---- the company is switched off, or a playbook sets the project back: the cloud goes too, and does not come back by itself
    mode("");
    let on = be.cloud_set(&pid, true);
    let cut = be.project_provider_switch(&pid, "claude", true);
    let shut = (be.cloud_on(&rec()), run("again"), be.cloud_say(&pid, &id, "hello"), be.cloud_set(&pid, true));
    let back = be.project_provider_switch(&pid, "claude", false);
    let after = be.cloud_on(&rec());
    let on2 = be.cloud_set(&pid, true);
    let pb = be.playbook_apply(&pid, "Local only (Qwen executor + Glimmer judge)");
    let gone = rec()["cloud"]["on"].clone();
    let open = be.project_update(&pid, &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}, "architect": claude()}));
    let after2 = be.cloud_on(&rec());
    let on3 = be.cloud_set(&pid, true);
    t.check(
        "cloud: Claude switched off for the project, or a playbook that keeps it on this PC, ends the cloud too; neither brings it back later",
        on.is_ok() && cut.is_ok() && !shut.0 && shut.1.is_err() && shut.2.is_err() && no(shut.3.clone(), "Claude is switched off") && back.is_ok() && !after && on2.is_ok() && pb.is_ok() && gone == json!(false) && open.is_ok() && !after2 && on3.is_ok(),
        format!("{:?} {:?} {:?} {:?} {} {:?} {:?} {} {:?} {} {:?}", on, shut, back.err(), after, on2.is_ok(), pb.err(), gone, after2, open.err(), after2, on3),
    );

    // ---- back on this PC only
    mode("");
    let n = calls().len();
    let back = be.project_update(&pid, &json!({"boundary": {"mode": "local-only", "providers": []}, "architect": super::chats_t::local()}));
    let shut = (run("again"), be.cloud_set(&pid, true), be.cloud_on(&rec()));
    let open = be.project_update(&pid, &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}}));
    let still = (run("again"), be.cloud_on(&rec()));
    t.check(
        "cloud: \"This PC only\" ends it, and allowing Claude's models again does not bring it back by itself: that takes the switch and its warning",
        back.is_ok() && shut.0.is_err() && shut.1.is_err() && !shut.2 && open.is_ok() && no(still.0.clone(), "is off for this project") && !still.1 && calls().len() == n,
        format!("{:?} {:?} {:?}", back.err(), shut, still),
    );
    let forced = ab.join("ws").join("h1like").join("prog1");
    let f = be.project_create("Locked", &forced.to_string_lossy(), &super::chats_t::local(), None).unwrap_or_default();
    let l = be.cloud_set(str_of(&f, "id"), true);
    t.check("cloud: a folder that is locked to this PC never gets it", no(l.clone(), "locked to this PC"), format!("{:?}", l));
    desk_end(&be, pids);
}
