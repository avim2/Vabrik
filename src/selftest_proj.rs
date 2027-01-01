// Projects, roster, orchestrator tools, local scheduler, refusal block, data boundary, git and created files
// (phase 1), end to end against two copies of the test kit's fake model run as two local
// "llama-server" cards (test-mode command cards on ports 8125 and 8126), so the scheduler really swaps processes.
use super::{Ev, T};
use crate::chain::git;
use crate::core::{http_status, Backend, Shared};
use crate::projects::*;
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn card(id: &str, label: &str, py: &Path, script: &Path, port: u16) -> Value {
    let (cmd, mut args): (String, Vec<String>) = if py.is_file() { (py.to_string_lossy().into(), vec!["-X".into(), "utf8".into()]) } else { (crate::os::PYTHON.0.into(), crate::os::PYTHON.1.iter().map(|a| a.to_string()).collect()) };
    args.push(script.to_string_lossy().into());
    json!({"id": id, "label": label, "description": "fake model (test)", "kind": "llama-server",
        "server": {"command": cmd, "args": args, "env": {"FAKE_PORT": port.to_string()}, "port": port},
        "api": {"modelId": "qwen4", "contextWindow": 65536, "maxTokens": 4096, "reasoning": true, "thinkingLevels": ["off", "low", "high", "xhigh"], "effortDefault": "high"},
        "guard": {"budgetChars": 12345}})
}

fn g(cfg: &Config, dir: &Path, args: &[&str]) -> String {
    git(cfg, args, dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_else(|e| format!("ERR {}", e))
}

/// prompt and wait for the turn to settle; approvals for writes are allowed, anything else is denied (and recorded)
fn turn(be: &Backend, ev: &mut Ev, sid: &str, text: &str, ms: u64) -> (bool, Vec<Value>) {
    let m = ev.mark();
    if be.session_prompt(sid, text).is_err() {
        return (false, vec![]);
    }
    let sid2 = sid.to_string();
    let mut ok = false;
    let end = now_ms() + ms;
    while now_ms() < end {
        let Some(v) = ev.wait(end.saturating_sub(now_ms()), |v| (v["t"] == json!("working") && v["sid"] == json!(sid2) && v["on"] == json!(false)) || v["t"] == json!("approval")) else { break };
        if v["t"] == json!("approval") {
            let allow = v["tool"] == json!("write") || v["tool"] == json!("edit");
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), allow);
            continue;
        }
        ok = true;
        break;
    }
    // let the turn-end bookkeeping (created files) finish
    std::thread::sleep(Duration::from_millis(400));
    (ok, ev.since(m).to_vec())
}

fn tool_text(evs: &[Value], name: &str) -> String {
    evs.iter().filter(|v| v["t"] == json!("tool_end") && v["name"] == json!(name)).map(|v| str_of(v, "text").to_string()).collect::<Vec<_>>().join("\n")
}

fn proj(be: &Backend, pid: &str) -> Value {
    be.project_get(pid).unwrap_or(json!({}))
}

pub fn projects_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let pb = base.join("projects");
    let (fa, fb) = (pb.join("fakeA"), pb.join("fakeB"));
    let cards = pb.join("cards");
    let ws = pb.join("ws");
    let repo = ws.join("repo");
    let plain = ws.join("plain");
    let forced_root = ws.join("h1like").join("programs");
    for d in [&fa, &fb, &cards, &repo, &plain, &forced_root.join("prog1"), &ws.join("clones"), &ws.join("clones-2"), &ws.join("other")] {
        let _ = std::fs::create_dir_all(d);
    }
    for p in [8125u16, 8126].map(super::port) {
        if std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{}", p).parse().unwrap(), Duration::from_millis(300)).is_ok() {
            t.check(&format!("port {} free for the scheduler test", p), false, "port busy");
            return;
        }
    }
    let py = crate::os::python_in(&llm);
    for d in [&fa, &fb] {
        let _ = std::fs::copy(llm.join(crate::os::rel(r"app\test\fake.py")), d.join("fake.py"));
    }
    let _ = write_json(&cards.join("model-a.json"), &card("model-a", "Model A (test)", &py, &fa.join("fake.py"), super::port(8125)));
    let _ = write_json(&cards.join("model-b.json"), &card("model-b", "Model B (test)", &py, &fb.join("fake.py"), super::port(8126)));
    std::fs::write(pb.join("qwen-mode.on"), "test").ok();
    // the orchestrator's card keeps few recent tokens, so a manual compaction has something to summarise (notes test)
    let ad = pb.join("state").join("agents").join("model-a");
    let _ = std::fs::create_dir_all(&ad);
    let _ = write_json(&ad.join("settings.json"), &json!({"compaction": {"keepRecentTokens": 200}}));

    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CARDS", cards.to_string_lossy().into());
    over.insert("QD_SESSIONS", pb.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", pb.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", pb.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", pb.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    // the owner's own list (state\boundary.json) is checked by value below; the run itself uses a temp stand-in root
    let mut over0 = over.clone();
    over0.insert("QD_STATE", pb.join("state0").to_string_lossy().into());
    let cfg0 = Config::load(&|k| over0.get(k).cloned());
    let _ = std::fs::create_dir_all(&cfg0.state_dir);
    let kept = crate::os::says("C:\\confidential\\", "/srv/confidential/");
    let _ = std::fs::write(cfg0.state_dir.join("boundary.json"), json!({"localOnlyRoots": [kept]}).to_string());
    let cfg1 = Config::load(&|k| over0.get(k).cloned());
    t.check("local-only roots: none without the owner's file, and the ones it lists with it", cfg0.local_only_roots.is_empty() && cfg1.local_only_roots == vec![PathBuf::from(kept)], format!("{:?} {:?}", cfg0.local_only_roots, cfg1.local_only_roots));
    over.insert("QD_LOCAL_ONLY_ROOTS", forced_root.to_string_lossy().into());
    over.insert("QD_SUB_TIMEOUT_MS", "120000".into());
    over.insert("QD_SCHED_TIMEOUT_MS", "90000".into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    t.check("bundled git found", cfg.git.to_string_lossy().contains("runtime") || (cfg!(unix) && cfg.git == std::path::Path::new("git")), cfg.git.display().to_string());

    // a git repo with one commit, and a bare "remote" made from nothing but local files
    std::fs::write(repo.join("inside.txt"), "inside\n").ok();
    g(&cfg, &repo, &["init", "-q", "-b", "main"]);
    g(&cfg, &repo, &["config", "user.name", "Owner Test"]);
    g(&cfg, &repo, &["config", "user.email", "owner@example.invalid"]);
    g(&cfg, &repo, &["add", "-A"]);
    g(&cfg, &repo, &["commit", "-q", "-m", "first"]);
    let bare = ws.join("remote.git");
    g(&cfg, &ws, &["init", "-q", "--bare", "-b", "main", &bare.to_string_lossy()]);
    g(&cfg, &repo, &["remote", "add", "origin", &bare.to_string_lossy()]);
    std::fs::write(plain.join("inside.txt"), "inside\n").ok();

    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &repo, &plain, &forced_root, &bare, &ws)));
    if res.is_err() {
        t.check("projects end-to-end ran without a panic", false, "panic");
    }
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(800));

    // the board project's file as the app left it; one task marked running as if the app had closed mid-task
    let bfolder = ws.join("boardrepo");
    let bfile = std::fs::read_dir(cfg.state_dir.join("projects")).ok().and_then(|rd| {
        rd.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| p.extension().map(|x| x == "json").unwrap_or(false) && read_json(p).map(|v| v["folder"] == json!(bfolder.to_string_lossy())).unwrap_or(false))
    });
    let before = bfile.as_ref().and_then(|f| read_json(f)).unwrap_or(json!({}));
    let mut crashed = String::new();
    if let (Some(f), Some(n)) = (&bfile, before["board"].as_array().map(|a| a.len())) {
        if n > 0 {
            let mut v = before.clone();
            v["board"][n - 1]["status"] = json!("running");
            crashed = str_of(&v["board"][n - 1], "id").to_string();
            let _ = write_json(f, &v);
        }
    }

    // restart: the created-files list, sub-agent records and refusals are still there
    let (be2, _rx2) = Shared::new(cfg.clone());
    let list = be2.projects_list();
    let bp = list.iter().find(|p| p["folder"] == json!(bfolder.to_string_lossy())).cloned().unwrap_or(json!({}));
    let same = |k: &str| !before[k].is_null() && bp[k] == before[k];
    t.check(
        "board: tasks (reports, checks, escalations), decisions, the brief, proposals and contracts survive a restart",
        bp["board"].as_array().map(|a| a.len() >= 5).unwrap_or(false) && bp["board"][0] == before["board"][0] && same("decisions") && same("brief") && same("briefProposals") && same("contracts") && str_of(&bp, "brief").contains("BRIEF-MARKER-7"),
        format!("{} tasks", bp["board"].as_array().map(|a| a.len()).unwrap_or(0)),
    );
    let ct = bp["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(crashed)).cloned()).unwrap_or(json!({}));
    t.check(
        "board: a task that was running when the app closed comes back blocked, with the reason in its history",
        !crashed.is_empty() && ct["status"] == json!("blocked") && ct["history"].as_array().and_then(|a| a.last()).map(|h| str_of(h, "what").contains("app was closed")).unwrap_or(false),
        ct["history"].to_string(),
    );
    let bpid = str_of(&bp, "id").to_string();
    let dig = crate::board::digest(&be2.lock().projects.recs.get(&bpid).cloned().unwrap_or(json!({})), 0, false);
    t.check("board: the digest after a restart still lists the open tasks and decisions (the board is the memory)", dig.contains(&format!("{} [blocked]", crashed)) && dig.contains("DECISION-MARKER"), &dig);
    let p = list.iter().find(|p| p["folder"] == json!(repo.to_string_lossy())).cloned().unwrap_or(json!({}));
    let files = p["files"].as_array().cloned().unwrap_or_default();
    t.check(
        "created-files list survives a restart",
        files.iter().any(|f| f["path"] == json!("qd-test.txt") && f["role"] == json!("coder") && f["kind"] == json!("doc")) && files.iter().all(|f| f["size"].is_u64() || f["change"] == json!("deleted")),
        p["files"].to_string(),
    );
    t.check("refusals and sub-agent records survive a restart", p["refused"].as_array().map(|a| a.len() == 1).unwrap_or(false) && p["subs"].as_array().map(|a| a.len() >= 5).unwrap_or(false), format!("{} {}", p["refused"], p["subs"].as_array().map(|a| a.len()).unwrap_or(0)));
    t.check("roster templates survive a restart", be2.templates_list().iter().any(|x| x["name"] == json!("Review team")), "");
    let ca = be2.catalogue().into_iter().find(|m| m["id"] == json!("model-a")).unwrap_or(json!({}));
    t.check("notes: owner's notes and trust survive a restart", ca["ownerNote"] == json!(ASTRA) && ca["trust"] == json!("verify"), ca.to_string());
    let ov = p["subs"].as_array().map(|a| a.iter().any(|s| s["override"]["by"] == json!("owner")) && a.iter().any(|s| s["review"].is_object())).unwrap_or(false);
    t.check("trust: reviews and overrides survive a restart", ov, "");
    pids.extend(be2.spawned_pids());
    be2.shutdown();
}

#[allow(clippy::too_many_arguments)]
fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, repo: &Path, plain: &Path, forced_root: &Path, bare: &Path, ws: &Path) {
    let local = |id: &str| json!({"provider": "local", "id": id});
    // ---- model list
    let cat = be.catalogue();
    let enabled: Vec<&Value> = cat.iter().filter(|m| m["enabled"] == json!(true) && !crate::projects::is_cloud_provider(str_of(m, "provider"))).collect();
    t.check("model list: local cards enabled with a green 'local' badge", enabled.len() == 2 && enabled.iter().all(|m| m["provider"] == json!("local") && m["badge"] == json!("local")), format!("{:?}", enabled));
    let cloud = |p: &str| cat.iter().filter(|m| m["provider"] == json!(p)).filter(|m| m["enabled"] == json!(true) && m["badge"] == json!("cloud")).count();
    t.check(
        "model list: Gemini (Antigravity CLI) and Codex (Codex CLI) enabled with a cloud badge, nothing greyed out",
        cloud("gemini") == 1 && cloud("codex") == 4 && cat.iter().all(|m| m["enabled"] == json!(true)),
        format!("{:?}", cat),
    );
    let cl: Vec<&Value> = cat.iter().filter(|m| m["provider"] == json!("claude")).collect();
    t.check(
        "model list: every Claude model of the list enabled with a blue 'cloud' badge and their sign-in state",
        cl.len() == crate::claude::MODELS.len() && cl.iter().all(|m| m["enabled"] == json!(true) && m["badge"] == json!("cloud") && m["signin"].is_string()) && crate::claude::MODELS.iter().all(|x| cl.iter().any(|m| m["id"] == json!(x.0))),
        format!("{:?}", cl),
    );

    // ---- projects and the data boundary
    let bad = be.project_create("Nope", &ws.join("missing").to_string_lossy(), &local("model-a"), None);
    t.check("project in a missing folder refused", bad.is_err(), "");
    let cl = be.project_create("Cloud orch", &repo.to_string_lossy(), &json!({"provider": "claude", "id": "claude-opus-5-5"}), None);
    t.check("cloud orchestrator refused on a local-only project", cl.as_ref().err().map(|e| e.contains("stays on this PC")).unwrap_or(false), format!("{:?}", cl));
    let forced = forced_root.join("prog1");
    let fc = be.project_create("Forced", &forced.to_string_lossy(), &local("model-a"), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})));
    t.check("folder under a local-only root cannot be cloud-ok", fc.as_ref().err().map(|e| e.contains("stays on this PC")).unwrap_or(false), format!("{:?}", fc));
    let fl = be.project_create("Forced", &forced.to_string_lossy(), &local("model-a"), None);
    t.check("folder under a local-only root is forced local-only", fl.as_ref().map(|p| p["forcedLocal"] == json!(true) && p["boundary"]["mode"] == json!("local-only")).unwrap_or(false), format!("{:?}", fl));
    if let Ok(p) = &fl {
        let up = be.project_update(str_of(p, "id"), &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}}));
        t.check("forced project cannot be switched to cloud-ok", up.is_err(), format!("{:?}", up));
        let _ = be.project_delete(str_of(p, "id"));
    }

    let p = be.project_create("Repo project", &repo.to_string_lossy(), &local("model-a"), None);
    t.check("project created (folder, name, architect, no dispatcher)", p.as_ref().map(|p| p["boundary"]["mode"] == json!("local-only") && p["architect"]["id"] == json!("model-a") && p["dispatcher"].is_null()).unwrap_or(false), format!("{:?}", p));
    let Ok(p) = p else { return };
    let pid = str_of(&p, "id").to_string();
    t.check("project record saved in the state folder", cfg.state_dir.join("projects").join(format!("{}.json", pid)).is_file(), "");

    // ---- roster
    let cloud_role = json!({"name": "Thinker", "model": {"provider": "claude", "id": "claude-opus-5-5"}, "maxCopies": 1, "permission": "read", "job": "think"});
    let r = be.project_add_role(&pid, &cloud_role);
    t.check("cloud role rejected on a local-only project", r.as_ref().err().map(|e| e.contains("stays on this PC") && e.contains("cannot be added")).unwrap_or(false), format!("{:?}", r));
    let up = be.project_update(&pid, &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}}));
    t.check("ordinary project can be set cloud-ok", up.as_ref().map(|p| p["boundary"]["mode"] == json!("cloud-ok")).unwrap_or(false), format!("{:?}", up));
    let r = be.project_add_role(&pid, &cloud_role);
    t.check(
        "Claude role on a cloud-ok project accepted (Claude adapter)",
        r.as_ref().map(|p| p["roster"].as_array().map(|a| a.iter().any(|x| x["model"] == json!({"provider": "claude", "id": "claude-opus-5-5"}))).unwrap_or(false)).unwrap_or(false),
        format!("{:?}", r.as_ref().map(|p| p["roster"].clone())),
    );
    let _ = be.project_set_roster(&pid, &[]);
    let r = be.project_add_role(&pid, &json!({"name": "G", "model": {"provider": "gemini", "id": "gemini-neon"}, "maxCopies": 1, "permission": "read"}));
    t.check("cloud role from a provider the boundary does not list refused", r.as_ref().err().map(|e| e.contains("Gemini is not let into this project")).unwrap_or(false), format!("{:?}", r));
    let _ = be.project_update(&pid, &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude", "gemini"]}}));
    let r = be.project_add_role(&pid, &json!({"name": "G", "model": {"provider": "gemini", "id": "gemini-neon"}, "maxCopies": 1, "permission": "read"}));
    t.check("Gemini: an unknown Gemini model is refused", r.as_ref().err().map(|e| e.contains("Unknown Gemini model")).unwrap_or(false), format!("{:?}", r));
    let r = be.project_add_role(&pid, &json!({"name": "G", "model": {"provider": "gemini", "id": "gemini-4-neon-low"}, "maxCopies": 1, "permission": "read"}));
    t.check("Gemini: a Gemini 4 Neon roster role is accepted on a cloud-ok project listing Gemini", r.is_ok(), format!("{:?}", r.err()));
    let r = be.project_update(&pid, &json!({"dispatcher": {"provider": "gemini", "id": "gemini-4-neon-high"}}));
    t.check("Gemini: Gemini is accepted as dispatcher (any slot; Vabrik's tools reach it over MCP)", r.as_ref().map(|p| p["dispatcher"]["provider"] == json!("gemini")).unwrap_or(false), format!("{:?}", r.as_ref().err()));
    let _ = be.project_update(&pid, &json!({"dispatcher": null}));
    let _ = be.project_set_roster(&pid, &[]);
    let _ = be.project_update(&pid, &json!({"boundary": {"mode": "local-only"}}));
    let r = be.project_add_role(&pid, &json!({"name": "bad/name", "model": local("model-a"), "maxCopies": 1, "permission": "read"}));
    t.check("role name with odd characters refused", r.is_err(), "");
    let r = be.project_add_role(&pid, &json!({"name": "x", "model": local("model-a"), "maxCopies": 0, "permission": "read"}));
    t.check("max copies 0 refused", r.as_ref().err().map(|e| e.contains("max copies")).unwrap_or(false), format!("{:?}", r));
    let roster = vec![
        json!({"name": "reader", "model": local("model-a"), "maxCopies": 2, "permission": "read", "thinking": "low", "job": "reads files and summarises them", "remembers": false}),
        json!({"name": "coder", "model": local("model-a"), "maxCopies": 1, "permission": "write", "thinking": "high", "job": "writes code in its own branch"}),
        json!({"name": "judge", "model": local("model-b"), "maxCopies": 1, "permission": "read", "thinking": "off", "job": "gives verdicts"}),
    ];
    let r = be.project_set_roster(&pid, &roster);
    t.check("roster of three roles saved", r.as_ref().map(|p| p["roster"].as_array().map(|a| a.len() == 3).unwrap_or(false) && p["roster"][2]["thinking"] == json!("off")).unwrap_or(false), format!("{:?}", r));
    let dup = be.project_set_roster(&pid, &[roster[0].clone(), roster[0].clone()]);
    t.check("two roles with one name refused", dup.is_err(), "");
    let tp = be.template_save("Review team", &roster);
    t.check("roster template saved", tp.is_ok() && be.templates_list().len() == 1, format!("{:?}", tp));
    let p2 = be.project_create("Plain folder", &plain.to_string_lossy(), &local("model-a"), None);
    let Ok(p2) = p2 else {
        t.check("second project created", false, "");
        return;
    };
    let pid2 = str_of(&p2, "id").to_string();
    let ap = be.template_apply(&pid2, "Review team");
    t.check("template applied to another project", ap.as_ref().map(|p| p["roster"] == proj(be, &pid)["roster"]).unwrap_or(false), format!("{:?}", ap));
    let rf = std::fs::read_to_string(cfg.state_dir.join("projects").join(format!("{}.roster.md", pid))).unwrap_or_default();
    t.check("orchestrator's roster text has each role's job line", rf.contains("- reader (Model A (test), local; read only; up to 2 at once; starts fresh each time): reads files") && rf.contains("- judge (Model B (test)"), &rf);

    // ---- orchestrator session
    let s = be.project_session_new(&pid);
    t.check("orchestrator session started", s.is_ok(), format!("{:?}", s));
    let Ok(s) = s else { return };
    let sid = str_of(&s, "id").to_string();
    t.check("project lists its session", proj(be, &pid)["sessions"].as_array().map(|a| a.contains(&json!(sid))).unwrap_or(false), "");

    // delegate: model A starts through the scheduler, the reader works from the brief only
    let (ok, evs) = turn(be, ev, &sid, "TOOLDELEGATE please", 120000);
    let txt = tool_text(&evs, "delegate");
    t.check("delegate: the orchestrator gets the reader's report", ok && txt.contains("[reader on Model A (test)] report:") && txt.contains("Reply-"), &txt);
    let pr = proj(be, &pid);
    let sub = pr["subs"].as_array().and_then(|a| a.first()).cloned().unwrap_or(json!({}));
    t.check("sub-agent record: role, model, done, own session", sub["role"] == json!("reader") && sub["status"] == json!("done") && sub["sid"].is_string() && sub["modelLabel"] == json!("Model A (test)"), sub.to_string());
    let reqs = std::fs::read_to_string(ws.parent().unwrap().join("fakeA").join("requests.jsonl")).unwrap_or_default();
    let sub_req = reqs.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).find(|r| r["messages"].to_string().contains("Task for the reader") && r["messages"].to_string().contains("Summarise inside.txt please"));
    let tools: Vec<String> = sub_req.as_ref().and_then(|r| r["tools"].as_array()).map(|a| a.iter().map(|x| str_of(&x["function"], "name").to_string()).collect()).unwrap_or_default();
    t.check("read-only role gets only read tools (plus Vabrik's run_tests and its toolbox)", !tools.is_empty() && tools.iter().all(|n| ["read", "grep", "find", "ls", "run_tests"].contains(&n.as_str()) || crate::toolbox::way::ours(n)) && tools.contains(&"run_tests".to_string()), format!("{:?}", tools));
    let sub_msgs = sub_req.as_ref().map(|r| r["messages"].to_string()).unwrap_or_default();
    t.check("sub-agent sees only the brief, not the orchestrator's conversation", !sub_msgs.contains("TOOLDELEGATE please") && sub_msgs.contains("DECLINED:"), "");
    let rows = be.list_sessions();
    let row = rows.iter().find(|r| r["id"] == json!(sid)).cloned().unwrap_or(json!({}));
    t.check(
        "session row carries sub-agent rows (role, model, status), sub sessions are not separate rows",
        row["subs"].as_array().map(|a| a.len() == 1 && a[0]["role"] == json!("reader") && a[0]["status"] == json!("done")).unwrap_or(false) && !rows.iter().any(|r| r["id"] == sub["sid"]) && row["projectName"] == json!("Repo project"),
        row.to_string(),
    );
    let so = be.sub_open(str_of(&sub, "id"));
    t.check("sub-agent transcript opens", so.as_ref().map(|v| v["history"].to_string().contains("Reply-")).unwrap_or(false), format!("{:?}", so.map(|v| v["history"].to_string())));
    let sp = be.session_prompt(sub["sid"].as_str().unwrap_or(""), "hi");
    t.check("owner cannot prompt a sub-agent directly", sp.is_err(), format!("{:?}", sp));

    // fan_out: three copies, at most two at once
    let (ok, evs) = turn(be, ev, &sid, "TOOLFANOUT now", 120000);
    let txt = tool_text(&evs, "fan_out");
    let subs: Vec<Value> = proj(be, &pid)["subs"].as_array().cloned().unwrap_or_default().into_iter().filter(|s| s["kind"] == json!("fan_out")).collect();
    t.check("fan_out: three reports back", ok && subs.len() == 3 && subs.iter().all(|s| s["status"] == json!("done")) && txt.matches("report:").count() == 3, &txt);
    let mut most = 0;
    for a in &subs {
        let at = a["started"].as_u64().unwrap_or(0);
        let n = subs.iter().filter(|b| b["started"].as_u64().unwrap_or(0) <= at && b["ended"].as_u64().unwrap_or(0) > at).count();
        most = most.max(n);
    }
    t.check("fan_out keeps to the role's max copies (2)", (1..=2).contains(&most), format!("{}", most));

    // ask: the judge is on model B, so the scheduler swaps, and never runs two servers
    let stop = Arc::new(AtomicBool::new(false));
    let both = Arc::new(AtomicUsize::new(0));
    let samples = Arc::new(AtomicUsize::new(0));
    let sampler = {
        let (stop, both, samples) = (stop.clone(), both.clone(), samples.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let a = http_status(&format!("http://127.0.0.1:{}/health", super::port(8125)), 300) == Some(200);
                let b = http_status(&format!("http://127.0.0.1:{}/health", super::port(8126)), 300) == Some(200);
                if a && b {
                    both.fetch_add(1, Ordering::SeqCst);
                }
                samples.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(60));
            }
        })
    };
    let (ok, evs) = turn(be, ev, &sid, "TOOLASK quickly", 180000);
    stop.store(true, Ordering::SeqCst);
    let _ = sampler.join();
    let txt = tool_text(&evs, "ask");
    t.check("ask: the judge on model B answers", ok && txt.contains("[judge on Model B (test)] report:"), &txt);
    let log = be.sched_log();
    let starts: Vec<String> = log.iter().filter(|e| e["ev"] == json!("start")).map(|e| str_of(e, "card").to_string()).collect();
    t.check("scheduler swapped A -> B -> A", starts.len() >= 3 && starts[starts.len() - 2..] == ["model-b".to_string(), "model-a".to_string()], format!("{:?}", starts));
    let mut running = 0i32;
    let mut max_running = 0;
    for e in &log {
        match str_of(e, "ev") {
            "start" => running += 1,
            "stopped" => running -= 1,
            _ => {}
        }
        max_running = max_running.max(running);
    }
    t.check("scheduler log: a server starts only after the previous one stopped", max_running == 1, format!("{}", max_running));
    t.check(
        &format!("never two model servers answering at once ({} samples)", samples.load(Ordering::SeqCst)),
        both.load(Ordering::SeqCst) == 0 && samples.load(Ordering::SeqCst) > 5,
        format!("{}", both.load(Ordering::SeqCst)),
    );
    let qd: Vec<&str> = log.iter().filter(|e| e["ev"] == json!("queue")).map(|e| str_of(e, "card")).collect();
    t.check("scheduler queued work for two different local models", qd.contains(&"model-a") && qd.contains(&"model-b"), format!("{:?}", qd));

    // two tools in one message: the one that is done at once leaves the model card free for the judge
    let t0 = Instant::now();
    let (ok, evs) = turn(be, ev, &sid, "TOOLASKBOTH quickly", 180000);
    let txt = tool_text(&evs, "ask");
    t.check(
        "ask beside another tool in one message: the judge on model B answers, neither waits for the other",
        ok && txt.contains("[judge on Model B (test)] report:") && !tool_text(&evs, "board_list").is_empty() && t0.elapsed() < Duration::from_secs(80),
        format!("{:?} {}", t0.elapsed(), txt),
    );
    let held: Vec<Value> = be.sched_view()["leases"].as_array().cloned().unwrap_or_default();
    t.check("and nobody holds the model card when the turn is over", held.is_empty(), format!("{:?}", held));

    // writer role in a git folder: own worktree and branch, a diff, Apply with the chain-mode checks
    let (ok, _) = turn(be, ev, &sid, "TOOLDELEGATEWRITE make it", 120000);
    let coder = proj(be, &pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!("coder")).cloned()).unwrap_or(json!({}));
    let wt = PathBuf::from(str_of(&coder["worktree"], "path"));
    t.check(
        "writer works in its own worktree and branch",
        ok && coder["status"] == json!("done") && inside(&wt, &cfg.state_dir.join("worktrees")) && wt.join("qd-test.txt").is_file() && str_of(&coder["worktree"], "branch").starts_with("od/"),
        coder.to_string(),
    );
    t.check("the project folder is untouched until Apply", !repo.join("qd-test.txt").exists(), "");
    let br = g(cfg, repo, &["branch", "--list", "od/*"]);
    t.check("the sub-agent's branch exists in the repo", br.contains(str_of(&coder["worktree"], "branch")), &br);
    let files = proj(be, &pid)["files"].as_array().cloned().unwrap_or_default();
    t.check("created-files list: path, kind, role, model, time, size", files.iter().any(|f| f["path"] == json!("qd-test.txt") && f["role"] == json!("coder") && f["modelLabel"] == json!("Model A (test)") && f["size"] == json!(22) && f["at"].is_u64() && f["where"] == json!("worktree")), format!("{:?}", files));
    let cid = str_of(&coder, "id").to_string();
    let d = be.sub_diff(&cid);
    t.check("sub-agent diff shows the new file", d.as_ref().map(|d| str_of(d, "diff").contains("+written by fake model")).unwrap_or(false), format!("{:?}", d));
    std::fs::write(repo.join("qd-test.txt"), "the owner's own text\n").ok();
    let a = be.sub_apply(&cid);
    t.check("Apply refused when the file changed since the branch was made", a.as_ref().err().map(|e| e.starts_with(crate::chain::REFUSED)).unwrap_or(false), format!("{:?}", a));
    let _ = std::fs::remove_file(repo.join("qd-test.txt"));
    let a = be.sub_apply(&cid);
    t.check("Apply copies the change into the folder", a.is_ok() && std::fs::read_to_string(repo.join("qd-test.txt")).unwrap_or_default() == "written by fake model\n", format!("{:?}", a));
    t.check("second Apply refused", be.sub_apply(&cid).err().map(|e| e.contains("already applied")).unwrap_or(false), "");
    let f = proj(be, &pid)["files"].as_array().and_then(|a| a.iter().find(|f| f["sub"] == json!(cid)).cloned()).unwrap_or(json!({}));
    t.check("applied file now listed in the folder", f["where"] == json!("folder") && Path::new(str_of(&f, "abs")).starts_with(repo), f.to_string());

    // Open / Show in Explorer: command lines only, no windows
    let abs = PathBuf::from(str_of(&f, "abs"));
    #[cfg(windows)]
    t.check("Show in Explorer command line", reveal_cmdline(&abs) == ("explorer.exe".to_string(), format!("/select,\"{}\"", abs.display())), format!("{:?}", reveal_cmdline(&abs)));
    #[cfg(unix)]
    t.check("Show in the folder: the file manager is asked for the folder it is in", reveal_cmdline(&abs).1.iter().any(|a| a.contains(&*abs.to_string_lossy())), format!("{:?}", reveal_cmdline(&abs)));
    t.check("Open uses the default app (ShellExecute open on the path)", open_call(&abs) == ("open".to_string(), abs.display().to_string()), "");
    t.check("Open refused for a file not in the list", be.project_file_open(&pid, &repo.join("inside.txt").to_string_lossy()).is_err(), "");
    t.check("Open refused for files that would run", runnable(Path::new("x.cmd")) && runnable(Path::new("y.ps1")) && (cfg!(windows) || runnable(Path::new("z.sh")) && runnable(Path::new("w.desktop")) && runnable(Path::new("/bin/ls"))) && !runnable(&abs), "");

    // refusal: shown as a stop, and the same task is never re-sent to any role or model
    let m = ev.mark();
    let (ok, evs) = turn(be, ev, &sid, "TOOLDELEGATEREFUSE go", 120000);
    let txt = tool_text(&evs, "delegate");
    let pr = proj(be, &pid);
    t.check("declined task comes back as a stop", ok && txt.contains("DECLINED the task") && txt.contains("STOP."), &txt);
    t.check("refusal recorded on the project", pr["refused"].as_array().map(|a| a.len() == 1 && a[0]["role"] == json!("reader")).unwrap_or(false), pr["refused"].to_string());
    t.check("refusal shown to the owner", ev.since(m).iter().any(|v| v["t"] == json!("notice") && v["sid"] == json!(sid) && str_of(v, "text").contains("declined a task")), "");
    // the run ended there, before its work was done: the owner hears of it wherever they are, and an answer goes on (halts.rs)
    let halt = || proj(be, &pid)["escalations"].as_array().and_then(|a| a.iter().rev().find(|e| e["kind"] == json!(crate::halts::STOPPED)).cloned()).unwrap_or(Value::Null);
    crate::selftest::wait_until(4000, || halt().is_object());
    let h = halt();
    let row = || be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or_default();
    // (events are in the log only once somebody waited for one)
    let over = ev.wait(5000, |v| v["t"] == json!("turn_over") && v["sid"] == json!(sid) && v["early"] == json!(true)).unwrap_or_default();
    t.check("a run that ends early: an entry under Needs you with the reason, for every device, and the chat's row says so",
        h["answer"].is_null() && h["sid"] == json!(sid) && str_of(&h, "text").contains("declined a task") && be.phone_open_escalations().iter().any(|e| e["id"] == h["id"])
            && over["early"] == json!(true) && row()["unread"]["early"] == json!(true) && str_of(&row()["unread"], "text").contains("declined a task"),
        format!("{} {} {}", h, over, row()["unread"]));
    let m = ev.mark();
    let r = be.esc_answer_by_owner(&pid, str_of(&h, "id"), "Leave that one out and carry on.", "a test phone");
    let done = ev.wait(30000, |v| v["t"] == json!("turn_over") && v["sid"] == json!(sid));
    let said = be.chat_history(&sid).unwrap_or_default()["history"].as_array().is_some_and(|l| l.iter().any(|v| v["role"] == json!("user") && v.to_string().contains("Leave that one out and carry on.")));
    t.check("a run that ends early: the owner's answer goes to the architect as a message, and the work goes on", r.is_ok() && done.is_some() && said && halt()["answer"]["text"] == json!("Leave that one out and carry on.") && row()["unread"]["early"] != json!(true),
        format!("{:?} {} {} {}", r, done.is_some(), said, halt()["answer"]));
    let k = |r: &Value| r["escalations"].as_array().map_or(0, |a| a.iter().filter(|e| e["kind"] == json!(crate::halts::STOPPED)).count());
    t.check("a run that ends early: one that ended well tells nothing of the kind", k(&proj(be, &pid)) == 1, k(&proj(be, &pid)).to_string());
    let n_subs = pr["subs"].as_array().map(|a| a.len()).unwrap_or(0);
    let (_, evs) = turn(be, ev, &sid, "TOOLREDELEGATE try another", 120000);
    let txt = tool_text(&evs, "delegate");
    let pr = proj(be, &pid);
    t.check("refused task cannot be re-delegated to another role/model", txt.contains("Blocked") && pr["subs"].as_array().map(|a| a.len()).unwrap_or(0) == n_subs && pr["refused"][0]["blockedResends"] == json!(1), &txt);
    let task = str_of(&pr["refused"][0], "task").to_string();
    let r = be.run_tool(&pid, &sid, &json!({"tool": "fan_out", "role": "reader", "tasks": ["something else", task.to_uppercase()]}));
    t.check("refused task blocked inside fan_out too", r["stop"] == json!(true) && str_of(&r, "text").contains("Blocked"), r.to_string());

    // commit and push are owner buttons, not model tools
    let r = be.run_tool(&pid, &sid, &json!({"tool": "commit", "message": "x"}));
    t.check("no commit tool for models", r["isError"] == json!(true) && str_of(&r, "text").contains("Unknown Vabrik tool"), r.to_string());
    let r = be.run_tool(&pid, &sid, &json!({"tool": "push"}));
    t.check("no push tool for models", r["isError"] == json!(true), r.to_string());
    let ext = std::fs::read_to_string(ext_dir(cfg).join("orchestrate.ts")).unwrap_or_default();
    let names: Vec<&str> = ext.match_indices("name: \"").map(|(i, _)| ext[i + 7..].split('"').next().unwrap_or("")).collect();
    t.check(
        "orchestrator extension registers only Vabrik's role tools (no commit, no push), filtered per role",
        names == ["delegate", "fan_out", "ask", "team_wait", "stop_work", "dispatch", "answer", "escalate", "inspect", "sign_off", "run_tests", "board_list", "board_get", "board_add", "board_update", "decision_log", "propose_brief", "contract_set", "team_plan", "propose_rule", "publish_page", "order_holdout", "holdout_accept", "holdout_hint"]
            && names.iter().all(|n| OD_TOOLS.contains(n))
            && ext.contains("want.has(t.name)") && !names.iter().any(|n| n.contains("commit") || n.contains("push")),
        format!("{:?}", names),
    );
    let m = ev.mark();
    let (_, evs) = turn(be, ev, &sid, "TOOLGITPUSH now", 120000);
    let txt = tool_text(&evs, "bash");
    let asked = ev.since(m).iter().any(|v| v["t"] == json!("approval") && v["tool"] == json!("bash"));
    t.check("model 'git push' blocked by the git guard without a card", txt.contains("Blocked by Vabrik") && !asked, format!("{} asked={}", txt, asked));
    // ... and on Auto+ it goes to git, which has no such place here to push to
    // (a project that stays on this PC has no Auto+)
    let was = be.project_get(&pid).map(|p| p["boundary"].clone()).unwrap_or_default();
    let _ = be.project_update(&pid, &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}}));
    let on = be.chat_set(&sid, None, None, Some(crate::freedom::Freedom::Plus));
    let m = ev.mark();
    let (_, evs) = turn(be, ev, &sid, "TOOLGITPUSH now", 120000);
    let txt = tool_text(&evs, "bash");
    let asked = ev.since(m).iter().any(|v| v["t"] == json!("approval") && v["tool"] == json!("bash"));
    let off = be.chat_set(&sid, None, None, Some(crate::freedom::Freedom::Manual)).is_ok() && be.project_update(&pid, &json!({"boundary": was})).is_ok();
    t.check("model 'git push' on Auto+: git itself answers, without a card", on.is_ok() && off && !txt.is_empty() && !txt.contains("Blocked by Vabrik") && !asked, format!("{} asked={} {:?}", txt, asked, on.err()));
    let (_, evs) = turn(be, ev, &sid, "TOOLGITDIR now", 120000);
    let txt = tool_text(&evs, "write");
    t.check("model writes into .git blocked", txt.contains(".git folder is off limits") && !repo.join(".git").join("hooks").join("pre-commit").exists(), &txt);

    // git header, owner Commit and Push
    let gh = be.project_git(&pid).unwrap_or(json!({}));
    t.check("git header: branch, changed files, last commits", gh["branch"] == json!("main") && gh["changed"].as_u64().unwrap_or(0) >= 1 && gh["commits"][0]["subject"] == json!("first"), gh.to_string());
    let c = be.project_commit(&pid, "owner commit");
    t.check("owner Commit", c.is_ok() && g(cfg, repo, &["log", "-1", "--format=%s"]) == "owner commit", format!("{:?}", c));
    let p = be.project_push(&pid, false);
    let pushed = g(cfg, bare, &["log", "-1", "--format=%s", "main"]);
    t.check("owner Push (to a local bare repo)", p.is_ok() && pushed == "owner commit", format!("{:?} {}", p, pushed));
    let gh = be.project_git(&pid).unwrap_or(json!({}));
    t.check("git header after commit: clean, upstream set", gh["changed"] == json!(0) && gh["upstream"] == json!("origin/main"), gh.to_string());

    // Push looks through what it sends: a key that a later commit took out again, in a commit that is not there yet
    let key = format!("ghp_{}", "aB3dE5fG7hJ9kL1mN3pQ5rS7tU9vW1xY3z2A");
    let there = || g(cfg, bare, &["log", "-1", "--format=%s", "main"]);
    let commit = |text: &str, m: &str| {
        let _ = std::fs::write(repo.join("push look.txt"), text);
        be.project_commit(&pid, m)
    };
    let _ = commit(&format!("token {}\n", key), "with a key").and_then(|_| commit("token\n", "without it"));
    // (an "anyway" that no question came before is a question too)
    let (q0, q1) = (be.project_push(&pid, true).unwrap_or_default(), be.project_push(&pid, false).unwrap_or_default());
    let shown = be.project_git(&pid).unwrap_or_default()["pushAsk"].clone();
    let still = there();
    let _ = commit("token gone\n", "newer");
    let q2 = be.project_push(&pid, true).unwrap_or_default();
    let kept = there();
    let sent = be.project_push(&pid, true);
    let now = there();
    let e = proj(be, &pid)["egress"].as_array().and_then(|a| a.last().cloned()).unwrap_or_default();
    let ask = str_of(&q1, "ask");
    t.check(
        "owner Push: a key in an older commit that a later one took out is found; nothing is sent, and the question names the file and the kind",
        ask.contains("push look.txt") && ask.contains("GitHub token") && ask.contains("an older commit still has it") && q0["ask"] == q1["ask"] && shown == q1["ask"] && still == "owner commit",
        format!("{} {} {} {}", q0, q1, shown, still),
    );
    t.check(
        "owner Push: \"Push anyway\" counts for the commits that were asked about, not for a newer one; then it sends, and the record says so",
        q2["ask"].is_string() && kept == "owner commit" && sent.as_ref().is_ok_and(|v| v["anyway"] == json!(true)) && now == "newer" && e["kind"] == json!("push") && e["decision"] == json!("sent anyway") && str_of(&e, "note").contains("after the question") && be.project_git(&pid).is_ok_and(|v| v["pushAsk"].is_null()),
        format!("{} {} {:?} {} {}", q2, kept, sent, now, e),
    );
    let dir = cfg.state_dir.join("projects");
    let told: Vec<String> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().starts_with(&pid)).filter(|f| std::fs::read_to_string(f.path()).unwrap_or_default().contains(&key[4..20])).map(|f| f.file_name().to_string_lossy().into_owned()).collect();
    let _ = commit("calm\n", "calm");
    let clean = be.project_push(&pid, false);
    let e = proj(be, &pid)["egress"].as_array().and_then(|a| a.last().cloned()).unwrap_or_default();
    t.check(
        "owner Push: the key is in no answer and no record; a push without one asks nothing and is recorded as sent",
        told.is_empty() && ![&q0, &q1, &q2].iter().any(|v| v.to_string().contains(&key[4..12])) && clean.as_ref().is_ok_and(|v| v["ask"].is_null()) && there() == "calm" && e["decision"] == json!("sent") && e["hits"].as_array().is_some_and(|a| a.is_empty()),
        format!("{:?} {:?} {}", told, clean, e),
    );

    // a folder that stays on this PC: Push asks each time, also when nothing was found in it
    let (kept, khost) = (forced_root.join("pushed"), forced_root.join("pushed.git"));
    let _ = std::fs::create_dir_all(&kept);
    std::fs::write(kept.join("notes.txt"), "calm\n").ok();
    let khs = khost.to_string_lossy().replace('\\', "/");
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"], &["init", "-q", "--bare", "-b", "main", &khs], &["remote", "add", "origin", &khs]] {
        g(cfg, &kept, a);
    }
    let kp = be.project_create("Stays here", &kept.to_string_lossy(), &json!({"provider": "local", "id": "model-a"}), None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let there = || g(cfg, &khost, &["log", "-1", "--format=%s", "main"]);
    let q = be.project_push(&kp, false).unwrap_or_default();
    let none = there();
    let sent = be.project_push(&kp, true);
    let one = there();
    std::fs::write(kept.join("notes.txt"), "calmer\n").ok();
    let _ = be.project_commit(&kp, "second");
    let q2 = be.project_push(&kp, true).unwrap_or_default();
    let e = proj(be, &kp)["egress"].as_array().and_then(|a| a.last().cloned()).unwrap_or_default();
    t.check(
        "owner Push in a folder that stays on this PC: it asks before every push and names the place; \"Push anyway\" sends, and the record says so",
        str_of(&q, "ask").contains("meant to stay on this PC") && str_of(&q, "ask").contains("pushed.git") && !str_of(&q, "ask").contains("secret") && none != "first" && sent.is_ok_and(|v| v["anyway"] == json!(true)) && one == "first"
            && q2["ask"].is_string() && there() == "first" && e["decision"] == json!("sent anyway") && str_of(&e, "note").contains("stays on this PC"),
        format!("{} {} {} {} {}", q, none, one, q2, e),
    );
    let _ = be.project_delete(&kp);

    // clone from a local bare repo
    t.check("clone address checks", clone_url_ok("-uhttps://x").is_err() && clone_url_ok("ext::sh -c x").is_err() && clone_url_ok("https://example.com/r.git").is_ok(), "");
    let cp = be.project_clone(&bare.to_string_lossy(), &ws.join("clones").to_string_lossy(), Some("Cloned"), &local("model-a"), None);
    t.check(
        "Clone makes a project from a repo address",
        cp.as_ref().map(|p| p["name"] == json!("Cloned") && Path::new(str_of(p, "folder")).join(".git").exists() && Path::new(str_of(p, "folder")).join("qd-test.txt").is_file()).unwrap_or(false),
        format!("{:?}", cp),
    );

    let (who, may) = (json!({"provider": "claude", "id": crate::claude::MODELS[0].0}), json!({"mode": "cloud-ok", "providers": ["claude"]}));
    let c2 = be.project_clone(&bare.to_string_lossy(), &ws.join("clones-2").to_string_lossy(), Some("Cloned too"), &who, Some(&may));
    t.check("Clone with a company's architect, where the owner allowed that company", c2.as_ref().is_ok_and(|p| p["boundary"]["mode"] == json!("cloud-ok") && p["architect"]["provider"] == json!("claude")), format!("{:?}", c2));
    if let Ok(p) = &c2 {
        let _ = be.project_delete(str_of(p, "id"));
    }
    let cb = json!({"mode": "cloud-ok", "providers": ["claude"]});
    let cc = be.project_clone(&bare.to_string_lossy(), &ws.join("other").to_string_lossy(), Some("Cloned for a company"), &local("model-a"), Some(&cb));
    t.check("a clone takes over where its text may go, as it was chosen in the form", cc.as_ref().is_ok_and(|p| p["boundary"]["mode"] == json!("cloud-ok") && p["boundary"]["providers"] == json!(["claude"])) && cp.as_ref().is_ok_and(|p| p["boundary"]["mode"] == json!("local-only")), format!("{:?}", cc.map(|p| p["boundary"].clone())));

    // a folder without git: the orchestrator's own files are listed, writers take turns
    let s2 = be.project_session_new(&pid2);
    let sid2 = s2.as_ref().map(|s| str_of(s, "id").to_string()).unwrap_or_default();
    let (ok, _) = turn(be, ev, &sid2, "TOOLWRITE here", 120000);
    let files = proj(be, &pid2)["files"].as_array().cloned().unwrap_or_default();
    t.check("orchestrator's own new file is listed (no-git snapshot)", ok && files.iter().any(|f| f["path"] == json!("qd-test.txt") && f["role"] == json!("orchestrator") && f["change"] == json!("created")), format!("{:?}", files));
    let _ = std::fs::remove_file(plain.join("qd-test.txt"));
    let mut ro = proj(be, &pid2)["roster"].as_array().cloned().unwrap_or_default();
    ro.push(json!({"name": "writer2", "model": local("model-a"), "maxCopies": 2, "permission": "write", "job": "writes"}));
    let _ = be.project_set_roster(&pid2, &ro);
    let be2 = be.clone();
    let (p2c, s2c) = (pid2.clone(), sid2.clone());
    let h = std::thread::spawn(move || be2.run_tool(&p2c, &s2c, &json!({"tool": "fan_out", "role": "writer2", "tasks": ["TOOLWRITE first copy", "TOOLWRITE second copy"]})));
    let end = now_ms() + 120000;
    while !h.is_finished() && now_ms() < end {
        if let Some(v) = ev.wait(300, |v| v["t"] == json!("approval")) {
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), v["tool"] == json!("write"));
        }
    }
    let r = h.join().unwrap_or(json!({}));
    let w: Vec<Value> = proj(be, &pid2)["subs"].as_array().cloned().unwrap_or_default().into_iter().filter(|s| s["role"] == json!("writer2")).collect();
    let overlap = w.len() == 2 && {
        let (a, b) = (&w[0], &w[1]);
        let (s0, e0, s1, e1) = (a["started"].as_u64().unwrap_or(0), a["ended"].as_u64().unwrap_or(0), b["started"].as_u64().unwrap_or(0), b["ended"].as_u64().unwrap_or(0));
        s0 < e1 && s1 < e0
    };
    t.check("no git: writers take turns (one at a time), no worktree", w.len() == 2 && !overlap && w.iter().all(|s| s["worktree"].is_null() && s["status"] == json!("done")) && plain.join("qd-test.txt").is_file(), format!("{} {:?}", r, w));

    // owner's notes on models and the "always verify" trust setting
    notes_and_trust(t, be, ev, cfg, repo, &pid, &sid, ws);

    // task board, role contracts, project memory (board.rs)
    board_memory(t, be, ev, cfg, ws);

    // Stop on an orchestrator stops its sub-agents
    be.stop_subs_of(&sid);
    t.check("pid list collected", !be.spawned_pids().is_empty(), "");
}

pub const BRIEF_MARK: &str = "BRIEF-MARKER-7 goals: a small board; never touch vendor/";

fn sys_of(r: &Value) -> String {
    r["messages"].as_array().and_then(|a| a.iter().find(|m| m["role"] == json!("system")).map(msg_text)).unwrap_or_default()
}
fn nonsys(r: &Option<Value>) -> String {
    r.as_ref().and_then(|r| r["messages"].as_array()).map(|a| a.iter().filter(|m| m["role"] != json!("system")).map(msg_text).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}
fn reqs(file: &Path) -> Vec<Value> {
    std::fs::read_to_string(file).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect()
}
/// the newest sub-agent request (not the architect's, whose digest and tool calls repeat task texts) containing `needle`
fn sub_req(file: &Path, needle: &str) -> Option<Value> {
    reqs(file).into_iter().filter(|r| !sys_of(r).contains("Vabrik roster") && r["messages"].as_array().map(|a| a.iter().any(|m| msg_text(m).contains(needle))).unwrap_or(false)).last()
}
/// the newest request made for the turn whose message is `needle` (its last user message), not a later one that
/// only has it in its history
fn turn_req(file: &Path, needle: &str) -> Option<Value> {
    reqs(file).into_iter().filter(|r| r["messages"].as_array().and_then(|a| a.iter().rev().find(|m| m["role"] == json!("user"))).map(|m| msg_text(m).contains(needle)).unwrap_or(false)).last()
}
fn digest_in(r: &Option<Value>) -> String {
    let s = nonsys(r);
    s.find(crate::board::DIGEST_HEAD).map(|i| s[i..].chars().take(1500).collect()).unwrap_or_default()
}
fn task_of(be: &Backend, pid: &str, id: &str) -> Value {
    proj(be, pid)["board"].as_array().and_then(|a| a.iter().find(|t| t["id"] == json!(id)).cloned()).unwrap_or(json!({}))
}
fn last_task(be: &Backend, pid: &str) -> Value {
    proj(be, pid)["board"].as_array().and_then(|a| a.last().cloned()).unwrap_or(json!({}))
}

/// the task board, contracts and project memory with local (Pi) roles; the restart part is in projects_e2e
fn board_memory(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ws: &Path) {
    use crate::board::{DEFAULT_PARTS, DIGEST_HEAD, REASK};
    let local = |id: &str| json!({"provider": "local", "id": id});
    let reqs_a = ws.parent().unwrap().join("fakeA").join("requests.jsonl");
    let brepo = ws.join("boardrepo");
    let _ = std::fs::create_dir_all(&brepo);
    std::fs::write(brepo.join("inside.txt"), "inside\n").ok();
    g(cfg, &brepo, &["init", "-q", "-b", "main"]);
    g(cfg, &brepo, &["config", "user.name", "Owner Test"]);
    g(cfg, &brepo, &["config", "user.email", "owner@example.invalid"]);
    g(cfg, &brepo, &["add", "-A"]);
    g(cfg, &brepo, &["commit", "-q", "-m", "first"]);
    let p = be.project_create("Board project", &brepo.to_string_lossy(), &local("model-a"), None);
    let Ok(p) = p else {
        t.check("board: project created", false, format!("{:?}", p));
        return;
    };
    let pid = str_of(&p, "id").to_string();
    t.check("board: a new project has an empty board, no decisions, no brief", p["board"] == json!([]) && p["decisions"] == json!([]) && p["brief"] == json!("") && p["contracts"] == json!({}), "");
    let roster = vec![
        json!({"name": "reader", "model": local("model-a"), "maxCopies": 2, "permission": "read", "thinking": "low", "job": "reads files and summarises them", "remembers": false}),
        json!({"name": "coder", "model": local("model-a"), "maxCopies": 1, "permission": "write", "thinking": "low", "job": "writes code"}),
    ];
    let _ = be.project_set_roster(&pid, &roster);
    // the owner's brief, before any session
    let r = be.project_brief_set(&pid, BRIEF_MARK);
    let mem = std::fs::read_to_string(crate::board::memory_file(cfg, &pid)).unwrap_or_default();
    t.check("memory: the owner's project brief is saved and written to the standing memory file", r.map(|p| p["brief"] == json!(BRIEF_MARK)).unwrap_or(false) && mem.contains(BRIEF_MARK), &mem);
    let s = be.project_session_new(&pid);
    let Ok(s) = s else {
        t.check("board: architect session starts", false, format!("{:?}", s));
        return;
    };
    let sid = str_of(&s, "id").to_string();

    // board_add, contract_set (defaults for a reader; the code-role defaults carry the trial's four rules)
    let (ok, evs) = turn(be, ev, &sid, "TOOLBOARDADD plan the reading", 120000);
    let t1 = task_of(be, &pid, "t-1");
    t.check(
        "board: board_add puts a planned task on the board (title, kind, owner role + model, definition of done)",
        ok && tool_text(&evs, "board_add").contains("Added t-1") && t1["status"] == json!("planned") && t1["kind"] == json!("reading") && t1["owner"]["role"] == json!("reader") && t1["owner"]["modelLabel"] == json!("Model A (test)") && str_of(&t1, "done").contains("DONE-LINE-MARKER"),
        t1.to_string(),
    );
    let (ok, _) = turn(be, ev, &sid, "TOOLCONTRACT for the reader", 120000);
    let rc = proj(be, &pid)["contracts"]["reader"].clone();
    let cc = be.run_tool(&pid, &sid, &json!({"tool": "contract_set", "role": "coder"}));
    let cd = str_of(&proj(be, &pid)["contracts"]["coder"], "done").to_string();
    t.check(
        "contracts: contract_set writes a role's contract (default parts: files changed / tests run / what I did NOT do / open questions)",
        ok && rc["parts"] == json!(DEFAULT_PARTS) && rc["by"] == json!("orchestrator") && !str_of(&rc, "done").is_empty(),
        rc.to_string(),
    );
    t.check(
        "contracts: a code role's default definition of done has the code-trial rules (real build, listed in the build, nothing commented out, every place wired)",
        cc["isError"] == json!(false) && cd.contains("real build") && cd.contains("listed in the build") && cd.contains("commented out") && cd.contains("wired in"),
        &cd,
    );
    let rf = std::fs::read_to_string(cfg.state_dir.join("projects").join(format!("{}.roster.md", pid))).unwrap_or_default();
    t.check("contracts: the architect's roster text shows each role's contract", rf.contains("Contract (orchestrator): done =") && rf.contains("Files changed | Tests run | What I did NOT do | Open questions"), &rf);

    // delegate on the board task: definition of done + required parts in the brief, the full report on the board
    let (ok, evs) = turn(be, ev, &sid, "TOOLDELEGATEBOARD BOARDID=t-1", 120000);
    let txt = tool_text(&evs, "delegate");
    let t1 = task_of(be, &pid, "t-1");
    let sreq = sub_req(&reqs_a, "Summarise inside.txt CONTRACTOK").unwrap_or(json!({}));
    let brief_txt = nonsys(&Some(sreq.clone()));
    t.check(
        "contracts: the brief carries the task's definition of done and the role's required report parts",
        brief_txt.contains("DONE-LINE-MARKER") && brief_txt.contains("REQUIRED REPORT PARTS: Files changed | Tests run | What I did NOT do | Open questions"),
        brief_txt.chars().take(1500).collect::<String>(),
    );
    t.check(
        "board: the delegate ran on t-1; its report is on the task (complete), the task is in review with its sub-agent linked",
        ok && txt.contains("board task: t-1") && t1["status"] == json!("review") && t1["reportStatus"] == json!("complete") && str_of(&t1, "report").contains("Open questions: none") && t1["subs"].as_array().map(|a| a.len() == 1).unwrap_or(false),
        format!("{}\n{}", txt, t1),
    );
    t.check("memory: the owner's brief reaches the sub-agent's standing prompt", sys_of(&sreq).contains(BRIEF_MARK), sys_of(&sreq).chars().rev().take(600).collect::<String>());

    // a long report: whole on the board, a summary of at most 600 characters + the task id in the architect's context
    let (ok, evs) = turn(be, ev, &sid, "TOOLDELEGATELONG go", 120000);
    let txt = tool_text(&evs, "delegate");
    let tl = last_task(be, &pid);
    let tlid = str_of(&tl, "id").to_string();
    let rep_part = txt.split("report:\n").nth(1).and_then(|s| s.split("\n(Summary:").next()).unwrap_or("");
    t.check(
        "board: a long report is stored whole on the board; the architect gets a summary (<= 600 chars) and the task id",
        ok && str_of(&tl, "report").contains("END-OF-LONG-REPORT") && !txt.contains("END-OF-LONG-REPORT") && rep_part.chars().count() <= 600 && txt.contains(&format!("board_get(\"{}\")", tlid)),
        format!("{} chars in context: {}", rep_part.chars().count(), txt.chars().take(400).collect::<String>()),
    );
    let bg = be.run_tool(&pid, &sid, &json!({"tool": "board_get", "id": tlid}));
    t.check("board: board_get returns the task with its full report", str_of(&bg, "text").contains("END-OF-LONG-REPORT") && str_of(&bg, "text").contains("Full report:"), "");

    // contract check: one reminder, then complete; still missing after it = incomplete + blocked + escalation
    let (ok, evs) = turn(be, ev, &sid, "TOOLDELEGATECONTRACT go", 120000);
    let txt = tool_text(&evs, "delegate");
    let sl = proj(be, &pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| str_of(s, "task").contains("with the parts late")).cloned()).unwrap_or(json!({}));
    let lr = sub_req(&reqs_a, "with the parts late");
    let asks = lr.as_ref().and_then(|r| r["messages"].as_array()).map(|a| a.iter().filter(|m| m["role"] == json!("user") && msg_text(m).contains(REASK)).count()).unwrap_or(0);
    let tc = task_of(be, &pid, str_of(&sl, "board"));
    t.check(
        "contracts: a report missing required parts gets exactly one reminder; the answer with the parts completes it",
        ok && sl["contract"]["status"] == json!("complete") && sl["contract"]["asked"] == json!(true) && asks == 1 && tc["reportStatus"] == json!("complete") && tc["status"] == json!("review") && txt.contains("asked once for the missing report parts"),
        format!("asks={} {} {}", asks, sl["contract"], tc["status"]),
    );
    let (ok, evs) = turn(be, ev, &sid, "TOOLDELEGATENEVER go", 120000);
    let txt = tool_text(&evs, "delegate");
    let sn = proj(be, &pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| str_of(s, "task").contains("CONTRACTNEVER")).cloned()).unwrap_or(json!({}));
    let lr = sub_req(&reqs_a, "CONTRACTNEVER");
    let asks = lr.as_ref().and_then(|r| r["messages"].as_array()).map(|a| a.iter().filter(|m| m["role"] == json!("user") && msg_text(m).contains(REASK)).count()).unwrap_or(0);
    let tn = task_of(be, &pid, str_of(&sn, "board"));
    let tnid = str_of(&tn, "id").to_string();
    let esc = proj(be, &pid)["escalations"].as_array().and_then(|a| a.iter().rev().find(|e| e["kind"] == json!("incomplete-report")).cloned()).unwrap_or(json!({}));
    t.check(
        "contracts: still missing after the one reminder -> stored as incomplete, the task blocked, an incomplete-report escalation linked to it",
        ok && asks == 1 && sn["contract"]["status"] == json!("incomplete") && tn["reportStatus"] == json!("incomplete") && tn["status"] == json!("blocked")
            && tn["missing"].as_array().map(|a| a.len() == 4).unwrap_or(false) && tn["escalations"].as_array().map(|a| a.contains(&esc["id"])).unwrap_or(false) && txt.contains("INCOMPLETE"),
        format!("asks={} {} {} {}", asks, sn["contract"], tn, esc),
    );

    // done only through sign_off
    let (ok, evs) = turn(be, ev, &sid, "TOOLBOARDDONE BOARDID=t-1", 120000);
    let tt = tool_text(&evs, "board_update");
    t.check("board: the architect cannot mark a task done with board_update", ok && tt.contains("only through sign_off") && task_of(be, &pid, "t-1")["status"] == json!("review"), &tt);
    let r = be.run_tool_as(&crate::arch::ToolCtx::dispatcher(&pid, &sid, "sub-0000000000"), &json!({"tool": "board_update", "id": "t-1", "status": "done"}));
    let r2 = be.run_tool_as(&crate::arch::ToolCtx::dispatcher(&pid, &sid, "sub-0000000000"), &json!({"tool": "sign_off", "summary": "x"}));
    t.check(
        "board: the dispatcher cannot mark a task done (board_update refused, no sign_off)",
        r["isError"] == json!(true) && str_of(&r, "text").contains("Only the architect can mark a task done") && r2["isError"] == json!(true) && task_of(be, &pid, "t-1")["status"] == json!("review"),
        format!("{} {}", r, r2),
    );
    let (ok, evs) = turn(be, ev, &sid, "TOOLSIGNTASK BOARDID=t-1", 120000);
    let st = tool_text(&evs, "sign_off");
    let t1 = task_of(be, &pid, "t-1");
    t.check("board: sign_off(tasks) is what moves a task to done", ok && st.contains("Board tasks now done: t-1") && t1["status"] == json!("done") && t1["signoff"]["summary"] == json!("checked the board task"), &st);

    // decisions log
    let (ok, _) = turn(be, ev, &sid, &format!("TOOLDECISION BOARDID={}", tnid), 120000);
    let d = proj(be, &pid)["decisions"].as_array().and_then(|a| a.last().cloned()).unwrap_or(json!({}));
    t.check(
        "memory: decision_log records the decision, its reason, time and task",
        ok && str_of(&d, "decision").contains("DECISION-MARKER") && d["reason"] == json!("the owner reads it in a terminal") && d["at"].is_u64() && d["task"] == json!(tnid),
        d.to_string(),
    );

    // the digest: in the architect's conversation on every turn, with what changed since its last turn (the owner's note)
    let _ = be.board_owner_note(&pid, &tnid, "OWNER-NOTE-MARKER use the old parser");
    let (ok1, _) = turn(be, ev, &sid, "plain board turn one", 60000);
    let (ok2, _) = turn(be, ev, &sid, "plain board turn two", 60000);
    let d1 = digest_in(&turn_req(&reqs_a, "plain board turn one"));
    let d2 = digest_in(&turn_req(&reqs_a, "plain board turn two"));
    t.check(
        "digest: Vabrik puts the board digest into every architect turn (open tasks, blocked items, decisions)",
        ok1 && ok2 && d1.starts_with(DIGEST_HEAD) && d2.starts_with(DIGEST_HEAD) && d1.contains(&format!("{} blocked: report incomplete", tnid)) && d1.contains("DECISION-MARKER"),
        d1.clone(),
    );
    t.check(
        "digest: 'changed since your last turn' carries the owner's task note once, then not again",
        d1.contains("OWNER: note: OWNER-NOTE-MARKER") && !d2.contains("OWNER: note: OWNER-NOTE-MARKER") && d2.contains("Changed since your last turn: nothing."),
        format!("{}\n---\n{}", d1, d2),
    );
    let sys = turn_req(&reqs_a, "plain board turn two").map(|r| sys_of(&r)).unwrap_or_default();
    t.check("memory: the owner's brief is in the architect's standing prompt", sys.contains(BRIEF_MARK) && sys.contains("Project brief (written by the owner"), "");
    let c = be.session_compact(&sid, "");
    let (ok, _) = turn(be, ev, &sid, "plain board turn after the compaction", 60000);
    let after = nonsys(&turn_req(&reqs_a, "plain board turn after the compaction"));
    t.check(
        "digest and memory: after a compaction both are back in the conversation",
        c.is_ok() && ok && after.contains(DIGEST_HEAD) && after.contains("re-attached the project memory") && after.contains(BRIEF_MARK),
        after.chars().take(900).collect::<String>(),
    );

    // brief changes: proposed by the architect, changed only by the owner's Accept
    let (ok, evs) = turn(be, ev, &sid, "TOOLPROPOSE a better brief", 120000);
    let pr = proj(be, &pid);
    let bp = pr["briefProposals"].as_array().and_then(|a| a.last().cloned()).unwrap_or(json!({}));
    let mem = std::fs::read_to_string(crate::board::memory_file(cfg, &pid)).unwrap_or_default();
    t.check(
        "memory: propose_brief records a proposal; the brief itself does not change",
        ok && tool_text(&evs, "propose_brief").contains("does not change until the owner accepts") && bp["status"] == json!("open") && pr["brief"] == json!(BRIEF_MARK) && !mem.contains("PROPOSED-BRIEF-MARKER"),
        bp.to_string(),
    );
    let a = be.brief_proposal_decide(&pid, str_of(&bp, "id"), true);
    let mem = std::fs::read_to_string(crate::board::memory_file(cfg, &pid)).unwrap_or_default();
    let again = be.brief_proposal_decide(&pid, str_of(&bp, "id"), false);
    let _ = be.run_tool(&pid, &sid, &json!({"tool": "propose_brief", "text": "REJECTED-BRIEF-MARKER", "reason": "test"}));
    let bp2 = proj(be, &pid)["briefProposals"].as_array().and_then(|a| a.last().cloned()).unwrap_or(json!({}));
    let rj = be.brief_proposal_decide(&pid, str_of(&bp2, "id"), false);
    let pr = proj(be, &pid);
    t.check(
        "memory: the owner's Accept changes the brief (and the memory file); Reject leaves it; a decided proposal cannot be decided again",
        a.is_ok() && str_of(&pr, "brief").contains("PROPOSED-BRIEF-MARKER") && mem.contains("PROPOSED-BRIEF-MARKER") && again.is_err() && rj.is_ok() && !str_of(&pr, "brief").contains("REJECTED-BRIEF-MARKER") && pr["briefProposals"][1]["status"] == json!("rejected"),
        format!("{:?} {:?} {}", a.as_ref().map(|_| ()), again, pr["brief"]),
    );
    let _ = be.project_brief_set(&pid, BRIEF_MARK);
    be.stop_subs_of(&sid);

    // the dispatcher: the brief reaches it, it gets the limited board tools, and its board_update(done) is refused
    let _ = be.project_update(&pid, &json!({"dispatcher": local("model-a")}));
    let s = be.project_session_new(&pid);
    let asid = s.as_ref().map(|s| str_of(s, "id").to_string()).unwrap_or_default();
    let (ok, _) = turn(be, ev, &asid, "TOOLDISPATCHBOARD go", 180000);
    let all = reqs(&reqs_a);
    let dreqs: Vec<&Value> = all.iter().filter(|r| sys_of(r).contains("Task board: the architect's tasks are on Vabrik's board")).collect();
    let dtools: Vec<String> = dreqs.first().and_then(|r| r["tools"].as_array()).map(|a| a.iter().map(|x| str_of(&x["function"], "name").to_string()).collect()).unwrap_or_default();
    let refused = dreqs.iter().any(|r| r["messages"].to_string().contains("Only the architect can mark a task done"));
    let step = proj(be, &pid)["board"].as_array().and_then(|a| a.iter().rev().find(|t| str_of(t, "title").contains("close the step yourself")).cloned()).unwrap_or(json!({}));
    t.check(
        "memory: the owner's brief reaches the dispatcher's standing prompt",
        ok && !dreqs.is_empty() && dreqs.iter().all(|r| sys_of(r).contains(BRIEF_MARK)),
        format!("{} dispatcher requests", dreqs.len()),
    );
    t.check(
        "board: the dispatcher has board_list / board_get / board_add / board_update only (no decision_log, propose_brief, contract_set, sign_off)",
        ["board_list", "board_get", "board_add", "board_update"].iter().all(|n| dtools.iter().any(|x| x == n)) && !["decision_log", "propose_brief", "contract_set", "sign_off"].iter().any(|n| dtools.iter().any(|x| x == n)),
        format!("{:?}", dtools),
    );
    t.check(
        "board: the dispatcher's own board_update(done) is refused; the plan step's task is not done",
        refused && step["status"] != json!("done") && step["run"].is_string() && nonsys(&dreqs.last().map(|r| (*r).clone())).contains(DIGEST_HEAD),
        step.to_string(),
    );
    be.stop_subs_of(&asid);
}

pub const ASTRA: &str ="Astra 6.3 is a great designer but also a horrific liar; its work and opinion must never be trusted outright.";
const NOTE_B: &str = "Model B judges fast but skims long diffs; ask it about one file at a time.";

fn msg_text(m: &Value) -> String {
    match &m["content"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(|p| str_of(p, "text").to_string()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}
/// the newest request in a fake model's log whose messages contain `needle`
fn last_req(file: &Path, needle: &str) -> Option<Value> {
    let s = std::fs::read_to_string(file).unwrap_or_default();
    s.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|r| r["messages"].as_array().map(|a| a.iter().any(|m| msg_text(m).contains(needle))).unwrap_or(false)).last()
}
fn all_text(r: &Option<Value>) -> String {
    r.as_ref().and_then(|r| r["messages"].as_array()).map(|a| a.iter().map(msg_text).collect::<Vec<_>>().join("\n")).unwrap_or_default()
}
fn sub_by(be: &Backend, pid: &str, id: &str) -> Value {
    proj(be, pid)["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(id)).cloned()).unwrap_or(json!({}))
}
fn row_sub(be: &Backend, sid: &str, id: &str) -> Value {
    be.list_sessions().iter().find(|r| r["id"] == json!(sid)).and_then(|r| r["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(id)).cloned())).unwrap_or(json!({}))
}
/// run an orchestrator tool directly, allowing the sub-agents' writes
fn run_tool_allowing(be: &Backend, ev: &mut Ev, pid: &str, sid: &str, p: Value) -> Value {
    let be2 = be.clone();
    let (p2, s2) = (pid.to_string(), sid.to_string());
    let h = std::thread::spawn(move || be2.run_tool(&p2, &s2, &p));
    let end = now_ms() + 120000;
    while !h.is_finished() && now_ms() < end {
        if let Some(v) = ev.wait(300, |v| v["t"] == json!("approval")) {
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), v["tool"] == json!("write"));
        }
    }
    h.join().unwrap_or(json!({}))
}

#[allow(clippy::too_many_arguments)]
fn notes_and_trust(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, repo: &Path, pid: &str, sid: &str, ws: &Path) {
    use crate::notes::{notes_file, notes_md, NOTES_HEAD, WITHHELD};
    let local = |id: &str| json!({"provider": "local", "id": id});
    let reqs_a = ws.parent().unwrap().join("fakeA").join("requests.jsonl");
    let reqs_b = ws.parent().unwrap().join("fakeB").join("requests.jsonl");
    let before = std::fs::read_to_string(&reqs_a).unwrap_or_default();
    t.check("notes: no notes block in orchestrator prompts before any note", !before.is_empty() && !before.contains(NOTES_HEAD), "");

    // the notes box on local and phase-2 cloud models alike, saved in state
    let r = be.model_note_set("local", "model-a", ASTRA, "verify");
    let r2 = be.model_note_set("claude", "claude-opus-5-5", "Cloud note for later.", "normal");
    let r3 = be.model_note_set("local", "model-b", NOTE_B, "normal");
    let bad = be.model_note_set("local", "no-such-card", "x", "normal");
    let saved = std::fs::read_to_string(notes_file(cfg)).unwrap_or_default();
    t.check("notes: owner's note + trust saved on a local and a phase-2 cloud model; unknown model refused", r.is_ok() && r2.is_ok() && r3.is_ok() && bad.is_err() && saved.contains("horrific liar") && saved.contains("Cloud note") && saved.contains("\"verify\""), format!("{:?} {:?} {}", r, bad, saved));
    let cat = be.catalogue();
    let ca = cat.iter().find(|m| m["id"] == json!("model-a")).cloned().unwrap_or(json!({}));
    let co = cat.iter().find(|m| m["id"] == json!("claude-opus-5-5")).cloned().unwrap_or(json!({}));
    t.check("notes: model list carries each model's note and trust", ca["ownerNote"] == json!(ASTRA) && ca["trust"] == json!("verify") && co["ownerNote"] == json!("Cloud note for later.") && co["enabled"] == json!(true), format!("{} {}", ca, co));

    // the block covers the team only: orchestrator and roster models
    let p3 = be.project_create("Notes only", &ws.join("other").to_string_lossy(), &local("model-a"), None);
    let pid3 = p3.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    let nb = std::fs::read_to_string(notes_md(cfg, &pid3)).unwrap_or_default();
    let _ = be.project_add_role(&pid3, &json!({"name": "judge", "model": local("model-b"), "maxCopies": 1, "permission": "read"}));
    let nb2 = std::fs::read_to_string(notes_md(cfg, &pid3)).unwrap_or_default();
    t.check(
        "notes: block lists a model only when it is the orchestrator or in the roster",
        nb.contains(NOTES_HEAD) && nb.contains("horrific liar") && nb.contains("orchestrator (you)") && !nb.contains("skims long diffs") && !nb.contains("Cloud note") && nb2.contains("skims long diffs") && nb2.contains("role: judge"),
        format!("{}\n---\n{}", nb, nb2),
    );
    let _ = be.project_delete(&pid3);

    // the orchestrator's standing system prompt carries the block
    let (ok, _) = turn(be, ev, sid, "plain hello after the notes", 60000);
    let last = last_req(&reqs_a, "Your team (Vabrik roster)");
    let sys = last.as_ref().and_then(|r| r["messages"].as_array()).and_then(|a| a.iter().find(|m| m["role"] == json!("system")).map(msg_text)).unwrap_or_default();
    t.check("notes: orchestrator's system prompt has the OWNER'S NOTES block (Astra note, model B note, always verify)", ok && sys.contains(NOTES_HEAD) && sys.contains(ASTRA) && sys.contains(NOTE_B) && sys.contains("always verify"), sys.chars().rev().take(900).collect::<String>().chars().rev().collect::<String>());

    // point of use: a result from a noted model starts with the note
    let (ok, evs) = turn(be, ev, sid, "TOOLASK with the notes on", 180000);
    let txt = tool_text(&evs, "ask");
    t.check("notes: the note is prefixed on the returned result", ok && txt.starts_with(&format!("Owner's note on Model B (test) (judge): {}", NOTE_B)) && txt.contains("[judge on Model B (test)] report:"), &txt);
    let jr = all_text(&last_req(&reqs_b, "Question for the judge"));
    t.check("notes: a sub-agent does not see the note about its own model", !jr.is_empty() && !jr.contains("skims long diffs") && !jr.contains(NOTES_HEAD), "");
    let r = be.run_tool(pid, sid, &json!({"tool": "ask", "role": "judge", "question": format!("The owner says: {} Is inside.txt fine?", NOTE_B)}));
    let jr = all_text(&last_req(&reqs_b, "The owner says:"));
    t.check("notes: the model's own note is cut out of a brief that quotes it", str_of(&r, "text").contains("report:") && !jr.contains("skims long diffs") && jr.contains(WITHHELD), &jr);

    // re-injection after Pi compacts the orchestrator's context
    let (_, _) = turn(be, ev, sid, "plain turn before the compaction", 60000);
    let c = be.session_compact(sid, "");
    let (ok, _) = turn(be, ev, sid, "plain turn after the compaction", 60000);
    let last = last_req(&reqs_a, "plain turn after the compaction");
    let back = last.as_ref().and_then(|r| r["messages"].as_array()).map(|a| a.iter().any(|m| m["role"] != json!("system") && msg_text(m).contains("re-attached the owner's notes") && msg_text(m).contains(ASTRA))).unwrap_or(false);
    t.check("notes: after compaction the notes block is re-attached in the conversation", c.is_ok() && ok && back, format!("{:?} ok={} msgs={}", c.as_ref().map(|v| v["success"].clone()), ok, all_text(&last).chars().take(600).collect::<String>()));

    // always verify: the writer's work on model A is unverified and Apply is locked
    let (ok, _) = turn(be, ev, sid, "TOOLDELEGATEWRITE2 go", 120000);
    let w = proj(be, pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!("coder")).cloned()).unwrap_or(json!({}));
    let wid = str_of(&w, "id").to_string();
    let rs = row_sub(be, sid, &wid);
    t.check(
        "trust: always-verify writer's work is unverified, with the notes marker on its row",
        ok && w["status"] == json!("done") && w["verify"] == json!(true) && w["worktree"].is_object() && rs["unverified"] == json!(true) && rs["notes"] == json!(true),
        format!("{} {}", w, rs),
    );
    let a = be.sub_apply(&wid);
    t.check("trust: Apply locked until another model reviews it", a.as_ref().err().map(|e| e.contains("Apply is locked")).unwrap_or(false) && !repo.join("qd-test2.txt").exists(), format!("{:?}", a));
    let d = be.sub_diff(&wid).map(|d| str_of(&d, "diff").to_string()).unwrap_or_default();
    let q = format!("Please check this work, review of {}:\n```diff\n{}\n```", wid, d);
    let r = be.run_tool(pid, sid, &json!({"tool": "ask", "role": "reader", "question": q}));
    let s1 = sub_by(be, pid, &wid);
    t.check(
        "trust: a review by the same model does not unlock Apply",
        str_of(&r, "text").contains(&format!("Not counted as a review of {}: the reviewer runs on the same model", wid)) && s1["review"].is_null() && be.sub_apply(&wid).is_err(),
        format!("{} {}", r, s1["reviewAttempts"]),
    );
    let r = be.run_tool(pid, sid, &json!({"tool": "ask", "role": "judge", "question": format!("review of {}, no diff here", wid)}));
    t.check("trust: a review without the diff does not unlock Apply", str_of(&r, "text").contains("did not carry its diff") && sub_by(be, pid, &wid)["review"].is_null(), str_of(&r, "text"));
    let r = be.run_tool(pid, sid, &json!({"tool": "ask", "role": "judge", "question": q}));
    // the always-verify writer's work also gets hidden checks (holdout.rs); the fake checker writes none, so the
    // architect accepts the work with its reason (shown to the owner), and the review is what this check is about
    let _ = be.run_tool(pid, sid, &json!({"tool": "holdout_accept", "task": sub_by(be, pid, &wid)["board"], "reason": "the stand-in checker writes no checks; reviewed instead"}));
    let s2 = sub_by(be, pid, &wid);
    let judge = proj(be, pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!("judge")).cloned()).unwrap_or(json!({}));
    let a = be.sub_apply(&wid);
    t.check(
        "trust: a review by a different model (with the diff) is linked by sub-agent id and unlocks Apply",
        str_of(&r, "text").contains(&format!("recorded this as the review of {}", wid)) && s2["review"]["by"] == judge["id"] && judge["reviewOf"] == json!(wid) && a.is_ok() && repo.join("qd-test2.txt").is_file(),
        format!("{} {} {:?}", str_of(&r, "text"), s2["review"], a),
    );

    // owner's override: recorded, then applied; the created-files list shows unverified until then
    let r = run_tool_allowing(be, ev, pid, sid, json!({"tool": "delegate", "role": "coder", "task": "TOOLWRITE3 make the third file"}));
    let w3 = proj(be, pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!("coder")).cloned()).unwrap_or(json!({}));
    let w3id = str_of(&w3, "id").to_string();
    let f3 = proj(be, pid)["files"].as_array().and_then(|a| a.iter().find(|f| f["path"] == json!("qd-test3.txt")).cloned()).unwrap_or(json!({}));
    t.check("trust: created-files list marks the always-verify model's file unverified", w3id != wid && f3["unverified"] == json!(true) && f3["sub"] == json!(w3id), format!("{} {}", str_of(&r, "text"), f3));
    let o = be.sub_override_apply(&w3id);
    let s3 = sub_by(be, pid, &w3id);
    let f3 = proj(be, pid)["files"].as_array().and_then(|a| a.iter().find(|f| f["path"] == json!("qd-test3.txt")).cloned()).unwrap_or(json!({}));
    t.check(
        "trust: owner override applies without a review and is recorded on the row",
        o.is_ok() && repo.join("qd-test3.txt").is_file() && s3["override"]["at"].is_u64() && s3["override"]["by"] == json!("owner") && row_sub(be, sid, &w3id)["override"] == json!(true) && f3["unverified"].is_null(),
        format!("{:?} {} {}", o, s3["override"], f3),
    );
    let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or(json!({}));
    t.check("trust: an always-verify orchestrator's chat is flagged for the unverified-orchestrator banner", row["orchVerify"] == json!("local/model-a"), row["orchVerify"].to_string());

    // single unverified source: the only answer to a question came from an always-verify model
    let _ = be.model_note_set("local", "model-b", NOTE_B, "verify");
    let m = ev.mark();
    let (ok, _) = turn(be, ev, sid, "TOOLASK single source", 180000);
    let is_note = |v: &Value| v["t"] == json!("notice") && str_of(v, "text").starts_with("Single unverified source");
    let noticed = ev.since(m).iter().any(is_note) || ev.wait(8000, is_note).is_some();
    let flags = proj(be, pid)["flags"].as_array().cloned().unwrap_or_default();
    let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or(json!({}));
    t.check(
        "trust: a reply resting on one always-verify answer is flagged single unverified source",
        ok && noticed && flags.iter().any(|f| f["kind"] == json!("single-unverified-source") && f["sid"] == json!(sid) && str_of(f, "call").len() > 2) && row["flags"].as_array().map(|a| !a.is_empty()).unwrap_or(false),
        format!("noticed={} row={} {:?}", noticed, row["flags"], flags),
    );
    let _ = be.model_note_set("local", "model-b", NOTE_B, "normal");
}
