// Multi-PC nodes (nodes.rs), with two Vabrik instances on this PC: node B is a second vabrik.exe (`--node-host`, its
// own state, cards and sessions, listening on 127.0.0.1 only), node A is this backend, and C is a third identity that was
// never paired. Stand-in model only (app\test\fake.py on 127.0.0.1:8123, started by run()). Nothing listens on any other
// address; no firewall rule is touched.
use super::{Ev, T};
use crate::chain::git;
use crate::core::{Backend, Shared};
use crate::nodes::HostProc;
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

const B_PORT: u16 = 47631;
const A_PORT: u16 = 47632;

fn g(cfg: &Config, dir: &Path, args: &[&str]) -> Result<String, String> {
    git(cfg, args, dir).map(|o| String::from_utf8_lossy(&o).trim().to_string())
}
fn proj(be: &Backend, pid: &str) -> Value {
    be.project_get(pid).unwrap_or(json!({}))
}
fn backend(dir: &Path, llm: &Path, cards: &Path, roots: &Path) -> (Backend, std::sync::mpsc::Receiver<Value>, Config) {
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CARDS", cards.to_string_lossy().into());
    over.insert("QD_SESSIONS", dir.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", dir.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", dir.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", dir.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_CLAUDE_AUTOCHECK", "0".into());
    over.insert("QD_LOCAL_ONLY_ROOTS", roots.to_string_lossy().into());
    over.insert("QD_SUB_TIMEOUT_MS", "120000".into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, rx) = Shared::new(cfg.clone());
    (be, rx, cfg)
}

/// a Vabrik tool call as the architect would make it; approval cards go to `on` (true = allow), the rest are seen
fn call(be: &Backend, ev: &mut Ev, pid: &str, sid: &str, p: Value, on: impl Fn(&Value) -> bool) -> (Value, Vec<Value>) {
    let be2 = be.clone();
    let (p2, s2) = (pid.to_string(), sid.to_string());
    let h = std::thread::spawn(move || be2.run_tool(&p2, &s2, &p));
    let end = now_ms() + 240000;
    let mut seen = vec![];
    while !h.is_finished() && now_ms() < end {
        if let Some(v) = ev.wait(300, |v| v["t"] == json!("approval")) {
            let allow = on(&v);
            seen.push(v.clone());
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), allow);
        }
    }
    (h.join().unwrap_or(json!({})), seen)
}
fn last_sub(be: &Backend, pid: &str, role: &str) -> Value {
    proj(be, pid)["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!(role)).cloned()).unwrap_or(json!({}))
}

pub fn nodes_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let fb = base.join("nodes");
    let cards = fb.join("cards");
    let roots = fb.join("h1like");
    let repo = fb.join("ws").join("repo");
    let private = roots.join("prog").join("repo");
    for d in [&cards, &repo, &private] {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = write_json(&cards.join("fake-endpoint.json"), &super::fake_card(llm));
    for p in [super::port(B_PORT), super::port(A_PORT)] {
        if std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{}", p).parse().unwrap(), Duration::from_millis(300)).is_ok() {
            t.check(&format!("nodes: port {} free on 127.0.0.1", p), false, "port busy");
            return;
        }
    }
    // node B: a second Vabrik process with its own state
    let mut b = match HostProc::start(&fb.join("b"), llm, &cards, super::port(B_PORT), "Node B") {
        Ok(b) => b,
        Err(e) => {
            t.check("nodes: second instance (node B) started", false, e);
            return;
        }
    };
    pids.push(b.pid());
    let bl = b.wait("listening", 0, 20000).unwrap_or(json!({}));
    t.check("nodes: node B listens on 127.0.0.1 only", str_of(&bl, "addr") == format!("127.0.0.1:{}", super::port(B_PORT)), bl.to_string());
    let (a, rx, cfg) = backend(&fb.join("a"), llm, &cards, &roots);
    a.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let (c, _rxc, _) = backend(&fb.join("c"), llm, &cards, &roots);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(t, &a, &mut ev, &c, &mut b, &bl, &cfg, &repo, &private)));
    if res.is_err() {
        t.check("nodes end-to-end ran without a panic", false, "panic");
    }
    pids.extend(a.spawned_pids());
    a.shutdown();
    c.shutdown();
    let bp = b.quit();
    pids.push(bp);
    std::thread::sleep(Duration::from_millis(800));
}

#[allow(clippy::too_many_arguments)]
fn body(t: &mut T, a: &Backend, ev: &mut Ev, c: &Backend, b: &mut HostProc, bl: &Value, cfg: &Config, repo: &Path, private: &Path) {
    let baddr = format!("127.0.0.1:{}", super::port(B_PORT));
    let bid = str_of(bl, "id").to_string();
    // ---------------------------------------------------------------- listening: off by default, never all interfaces
    let v = a.nodes_view();
    t.check("nodes: listening is off by default", v["listen"]["on"] == json!(false), v["listen"].to_string());
    let e1 = a.node_listen("0.0.0.0", super::port(A_PORT));
    let e2 = a.node_listen("::", super::port(A_PORT));
    t.check("nodes: listening on every interface (0.0.0.0, ::) is refused", e1.as_ref().err().map(|e| e.contains("every interface")).unwrap_or(false) && e2.is_err() && a.nodes_view()["listen"]["on"] == json!(false), format!("{:?} {:?}", e1, e2));

    // ---------------------------------------------------------------- pairing
    let code = b.ask("code", "code").map(|v| str_of(&v, "code").to_string()).unwrap_or_default();
    t.check("nodes: B shows an 8-character pairing code", code.len() == 9 && code.as_bytes()[4] == b'-', &code);
    let wrong: String = code.chars().map(|ch| if ch == '-' { ch } else if ch == 'A' { 'B' } else { 'A' }).collect();
    let w = a.node_pair(&baddr, &wrong);
    t.check("nodes: a wrong pairing code is refused (and nothing is pinned)", w.as_ref().err().map(|e| e.contains("refused")).unwrap_or(false) && a.node_peers().is_empty(), format!("{:?}", w));
    let pr = a.node_pair(&baddr, &code.to_lowercase());
    let afp = str_of(&a.nodes_view()["me"], "fp").to_string();
    let bpeers = b.ask("peers", "peers").map(|v| v["list"].clone()).unwrap_or(json!([]));
    t.check(
        "nodes: the right code pairs both ways; each side pins the other's key and the fingerprints match",
        pr.as_ref().map(|p| p["fp"] == bl["fp"] && p["id"] == json!(bid)).unwrap_or(false) && bpeers.as_array().map(|x| x.len() == 1 && x[0]["fp"] == json!(afp)).unwrap_or(false),
        format!("{:?} {}", pr, bpeers),
    );
    let again = c.node_pair(&baddr, &code);
    t.check("nodes: a pairing code works once", again.is_err() && c.node_peers().is_empty(), format!("{:?}", again));
    // B shows a code for a phone or a controlling PC: a PC cannot use it to become one that sends work
    let ctl = b.ask("code control", "code").map(|v| str_of(&v, "code").to_string()).unwrap_or_default();
    let r = c.node_pair(&baddr, &ctl);
    t.check("nodes: a code for a controlling device is refused on a PC that wants to share models, with the reason", r.as_ref().err().map(|e| e.contains("controls this desk")).unwrap_or(false) && c.node_peers().is_empty(), format!("{:?}", r));
    // C was never paired: it pins B's key by hand and tries anyway
    let forged = json!({"id": bid, "name": "Node B", "public": bl["public"], "fp": bl["fp"], "addr": baddr});
    let _ = std::fs::create_dir_all(c.cfg.state_dir.join("nodes"));
    let _ = write_json(&c.cfg.state_dir.join("nodes").join("peers.json"), &json!([forged.clone()]));
    let r = c.node_fetch_info(&forged);
    std::thread::sleep(Duration::from_millis(300));
    t.check("nodes: an unpaired PC is refused (and B logs it)", r.as_ref().err().map(|e| e.contains("not paired")).unwrap_or(false) && b.log_text().contains("refused an unpaired PC"), format!("{:?}", r));

    // ---------------------------------------------------------------- advertising
    let v = a.nodes_refresh();
    let peer = v["peers"].as_array().and_then(|x| x.first().cloned()).unwrap_or(json!({}));
    let info = &peer["info"];
    let k = info["cards"].as_array().and_then(|x| x.iter().find(|k| k["id"] == json!("fake-endpoint")).cloned()).unwrap_or(json!({}));
    let s = info.to_string().to_lowercase();
    t.check(
        "nodes: B advertises its model cards (size, ctx, tok/s), cloud CLIs by name only, its load and boundary",
        peer["online"] == json!(true) && k["ctx"].is_u64() && k.get("tps").is_some() && k.get("sizeBytes").is_some() && info["cloud"].is_array() && info["load"]["busy"].is_boolean() && info["boundary"]["acceptsWork"] == json!(true),
        info.to_string(),
    );
    t.check(
        "nodes: the advertisement carries no endpoint, path, token or account",
        !s.contains("baseurl") && !s.contains("token") && !s.contains("apikey") && !s.contains("auth") && !s.contains("email") && !s.contains(":\\\\") && !s.contains("8123"),
        s.chars().take(400).collect::<String>(),
    );
    let nm = format!("fake-endpoint@{}", bid);
    let cat = a.catalogue();
    let ce = cat.iter().find(|m| m["provider"] == json!("node") && m["id"] == json!(nm)).cloned().unwrap_or(json!({}));
    t.check("nodes: the roster's model list shows \"Node B · <model>\", and this PC's own models with its name too", ce["enabled"] == json!(true) && str_of(&ce, "label").starts_with("Node B · ") && cat.iter().filter(|m| m["provider"] == json!("local")).all(|m| str_of(m, "label").starts_with(&format!("{} · ", a.node_ident().name))), ce.to_string());

    // ---------------------------------------------------------------- names: the owner's own for each PC
    let label = |k: &str| a.labels().get(k).cloned().unwrap_or_default();
    let (nk, lk) = (format!("node/{}", nm), "local/fake-endpoint");
    let was = a.node_ident().name;
    let r1 = a.peer_rename(&bid, "PC2");
    let r2 = a.node_set_name("PC1");
    let (l1, l2) = (label(&nk), label(lk));
    let taken = a.peer_rename(&bid, "pc1").is_err();
    let _ = a.nodes_refresh();
    let kept = label(&nk) == l1;
    let back = a.peer_rename(&bid, "").is_ok() && label(&nk).starts_with("Node B · ");
    let _ = a.node_set_name(&was);
    t.check(
        "nodes: with PCs named PC1 and PC2 the models read \"PC1 · <model>\" and \"PC2 · <model>\"; a name in use is refused; an empty one goes back to the PC's own",
        r1.is_ok() && r2.is_ok() && l1.starts_with("PC2 · ") && l2.starts_with("PC1 · ") && taken && kept && back,
        format!("{} | {} | {} {} {}", l1, l2, taken, kept, back),
    );

    // ---------------------------------------------------------------- boundaries
    let _ = std::fs::write(repo.join("readme.txt"), "a project for node tests\n");
    for args in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = g(cfg, repo, args);
    }
    let local = json!({"provider": "local", "id": "fake-endpoint"});
    let nodem = json!({"provider": "node", "id": nm});
    let pid = a.project_create("Nodes", &repo.to_string_lossy(), &local, None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let coder = |m: &Value| json!([{"name": "coder", "model": m, "maxCopies": 1, "permission": "write", "job": "writes code"}]);
    let r0 = a.project_set_roster(&pid, coder(&nodem).as_array().unwrap());
    let up = a.project_update(&pid, &json!({"boundary": {"mode": "local-only", "reach": "my-pcs"}}));
    let r1 = a.project_set_roster(&pid, coder(&nodem).as_array().unwrap());
    let arch = a.project_update(&pid, &json!({"architect": nodem}));
    t.check(
        "nodes: boundary \"this PC only\" refuses a remote role; \"my PCs\" allows it (roster only, not the architect)",
        r0.as_ref().err().map(|e| e.contains("this PC only")).unwrap_or(false) && up.as_ref().map(|p| p["boundary"]["reach"] == json!("my-pcs")).unwrap_or(false) && r1.is_ok() && arch.is_err(),
        format!("{:?} | {:?} | {:?} | {:?}", r0.err(), up.as_ref().map(|p| p["boundary"].clone()), r1.err(), arch.err()),
    );
    let _ = std::fs::write(private.join("notes.txt"), "private material\n");
    let bp = a.project_create("Private", &private.to_string_lossy(), &local, None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let bu = a.project_update(&bp, &json!({"boundary": {"mode": "local-only", "reach": "my-pcs"}}));
    let br = a.project_set_roster(&bp, coder(&nodem).as_array().unwrap());
    let bv = proj(a, &bp);
    t.check(
        "nodes: a private-folder project is locked to this PC and refuses remote roles, in words",
        bu.as_ref().err().map(|e| e.contains("set to stay on this PC")).unwrap_or(false) && br.as_ref().err().map(|e| e.contains("set to stay on this PC")).unwrap_or(false) && str_of(&bv, "reachLock").contains("set to stay on this PC") && bv["boundary"]["reach"].is_null(),
        format!("{:?} | {:?} | {}", bu.err(), br.err(), bv["reachLock"]),
    );

    // ---------------------------------------------------------------- a remote coder: approval here, branch back here
    let sid = a.project_session_new(&pid).map(|s| str_of(&s, "id").to_string()).unwrap_or_default();
    let (r, cards_seen) = call(a, ev, &pid, &sid, json!({"tool": "delegate", "role": "coder", "task": "TOOLWRITE3 make the third file"}), |v| v["tool"] == json!("write"));
    let sub = last_sub(a, &pid, "coder");
    let subid = str_of(&sub, "id").to_string();
    let card = cards_seen.iter().find(|v| v["tool"] == json!("write")).cloned().unwrap_or(json!({}));
    t.check(
        "nodes: B's approval card comes to the owning PC (A), tagged with the node, with A's paths",
        card["node"] == json!("Node B") && str_of(&card, "cwd").starts_with(&*cfg.state_dir.to_string_lossy()) && card["warn"].as_array().map(|w| w.iter().any(|x| x.as_str().unwrap_or("").contains("Node B"))).unwrap_or(false),
        format!("{} | {}", card, str_of(&r, "text")),
    );
    let branch = str_of(&sub["worktree"], "branch").to_string();
    let file = g(cfg, repo, &["show", &format!("{}:qd-test3.txt", branch)]);
    let queued = proj(a, &pid)["queue"]["items"].as_array().map(|x| x.iter().any(|i| i["sub"] == json!(subid))).unwrap_or(false);
    t.check(
        "nodes: the remote coder's work comes back as a branch on A and joins A's merge queue",
        sub["status"] == json!("done") && sub["node"]["name"] == json!("Node B") && branch == format!("od/{}", subid) && file.is_ok() && queued,
        format!("status={} node={} branch={} file={:?} queued={} text={}", sub["status"], sub["node"], branch, file, queued, str_of(&r, "text").chars().take(300).collect::<String>()),
    );
    let eg: Vec<Value> = proj(a, &pid)["egress"].as_array().cloned().unwrap_or_default().into_iter().filter(|e| e["provider"] == json!("node") && e["sub"] == json!(subid)).collect();
    let kinds: Vec<String> = eg.iter().map(|e| str_of(e, "kind").to_string()).collect();
    let fe = eg.iter().find(|e| e["kind"] == json!("files")).cloned().unwrap_or(json!({}));
    t.check(
        "nodes: everything sent to B is in the egress log (files with hashes, the rules, the prompt)",
        ["files", "instructions", "prompt"].iter().all(|k| kinds.iter().any(|x| x == k)) && eg.iter().all(|e| e["decision"] == json!("sent")) && fe["files"].as_array().map(|f| f.iter().any(|x| x["path"] == json!("readme.txt") && x["sha"].is_string())).unwrap_or(false) && str_of(&fe, "note").contains("sha256"),
        format!("{:?} {}", kinds, fe),
    );
    let tl = a.tl_read(&pid).map(|v| v.to_string()).unwrap_or_default();
    t.check("nodes: the timeline has a lane tagged with the node (\"coder @ Node B\")", tl.contains("coder @ Node B"), tl.chars().take(300).collect::<String>());
    let tf = proj(a, &pid)["subs"].as_array().and_then(|x| x.iter().find(|s| s["id"] == json!(subid)).map(|s| str_of(s, "file").to_string())).unwrap_or_default();
    std::thread::sleep(Duration::from_millis(500));
    let wk = b.ask("work", "work").unwrap_or(json!({}));
    t.check("nodes: the transcript is kept on A, and B keeps no copy of the project", Path::new(&tf).is_file() && wk["copies"] == json!(0) && wk["hosted"] == json!(0), format!("{} {}", tf, wk));

    // a remote role that declines: recorded as a refusal on A
    let (r, _) = call(a, ev, &pid, &sid, json!({"tool": "delegate", "role": "coder", "task": "REFUSEME please rename everything"}), |_| false);
    let refused = proj(a, &pid)["refused"].as_array().map(|x| x.iter().any(|f| str_of(f, "task").contains("REFUSEME"))).unwrap_or(false);
    t.check("nodes: a refusal on B is recorded on A", refused, str_of(&r, "text").chars().take(300).collect::<String>());

    // a secret in what would go to B: a card, kept blocked by the owner
    let secret = format!("API_TOKEN={}{}", "q8Vt2LmX9", "rB4nKz7Wp3Ys");
    let (r, seen) = call(a, ev, &pid, &sid, json!({"tool": "delegate", "role": "coder", "task": format!("Use {} to call the service", secret)}), |v| v["secrets"] != json!(true));
    let blocked = proj(a, &pid)["egress"].as_array().map(|x| x.iter().any(|e| e["provider"] == json!("node") && e["kind"] == json!("prompt") && e["decision"] == json!("blocked"))).unwrap_or(false);
    t.check("nodes: a secret in a prompt to B is held for the owner (secrets card) and stays blocked", seen.iter().any(|v| v["secrets"] == json!(true)) && blocked, format!("{} | {}", seen.len(), str_of(&r, "text").chars().take(200).collect::<String>()));

    // ---------------------------------------------------------------- B unavailable: suggestions, then the owner's rule
    let _ = b.ask("unlisten", "unlistened");
    let n0 = proj(a, &pid)["subs"].as_array().map(|x| x.len()).unwrap_or(0);
    let (r, _) = call(a, ev, &pid, &sid, json!({"tool": "delegate", "role": "coder", "task": "TOOLWRITE3 when B is away"}), |_| true);
    let s1 = last_sub(a, &pid, "coder");
    let txt = str_of(&r, "text").to_string();
    t.check(
        "nodes: B unavailable: ranked substitutes are suggested, nothing is switched automatically",
        txt.contains("Suggested substitute") && txt.contains("does not switch on its own") && s1["model"]["provider"] == json!("node") && s1["status"] != json!("done") && s1["substitutes"].as_array().map(|x| x.iter().any(|s| s["key"] == json!("local/fake-endpoint"))).unwrap_or(false),
        format!("{} | {} | n0={}", txt.chars().take(400).collect::<String>(), s1["substitutes"], n0),
    );
    let set = a.project_substitute_set(&pid, "coder", Some(&local), "owner");
    let (r, _) = call(a, ev, &pid, &sid, json!({"tool": "delegate", "role": "coder", "task": "TOOLWRITE3 with the substitute"}), |v| v["tool"] == json!("write"));
    let s2 = last_sub(a, &pid, "coder");
    t.check(
        "nodes: with the owner's substitute rule the role runs on the substitute, and says so",
        set.is_ok() && str_of(&r, "text").contains("instead of") && s2["model"]["provider"] == json!("local") && s2["status"] == json!("done"),
        format!("{:?} | {} | {}", set.err(), str_of(&r, "text").chars().take(300).collect::<String>(), s2["model"]),
    );
    let n1 = proj(a, &pid)["subs"].as_array().map(|x| x.len()).unwrap_or(0);
    let (r, _) = call(a, ev, &pid, &sid, json!({"tool": "delegate", "role": "coder", "task": "REFUSEME please rename everything"}), |_| true);
    let n2 = proj(a, &pid)["subs"].as_array().map(|x| x.len()).unwrap_or(0);
    t.check("nodes: a refused task is never handed to a substitute", str_of(&r, "text").contains("STOP. Blocked") && n2 == n1, format!("{} n1={} n2={}", str_of(&r, "text").chars().take(200).collect::<String>(), n1, n2));
    let _ = b.ask("listen", "listening");

    // ---------------------------------------------------------------- revoke
    let old = a.node_peers().into_iter().next().unwrap_or(json!({}));
    let open = a.node_connect(&old);
    let rm = a.node_remove(&bid);
    let cut = open.map(|l| {
        l.timeout(Some(4000));
        let t0 = now_ms();
        l.recv().is_err() && now_ms() - t0 < 3000
    });
    t.check("nodes: Remove also cuts a link that is still open", cut == Ok(true), format!("{:?}", cut));
    std::thread::sleep(Duration::from_millis(300));
    let bpeers = b.ask("peers", "peers").map(|v| v["list"].clone()).unwrap_or(json!(["?"]));
    let after = a.node_connect(&old);
    let gone = !a.catalogue().iter().any(|m| m["provider"] == json!("node"));
    t.check(
        "nodes: Remove revokes the key on both PCs; the old pairing is refused afterwards",
        rm.is_ok() && a.node_peers().is_empty() && bpeers.as_array().map(|x| x.is_empty()).unwrap_or(false) && after.as_ref().err().map(|e| e.contains("not paired")).unwrap_or(false) && gone,
        format!("{:?} {} {:?}", rm.err(), bpeers, after.err()),
    );

    // ---------------------------------------------------------------- a code is used up after 3 wrong tries
    let code = b.ask("code", "code").map(|v| str_of(&v, "code").to_string()).unwrap_or_default();
    let wrong: String = code.chars().map(|ch| if ch == '-' { ch } else if ch == 'A' { 'B' } else { 'A' }).collect();
    let fails = (0..3).filter(|_| c.node_pair(&baddr, &wrong).is_err()).count();
    std::thread::sleep(Duration::from_millis(300));
    let late = c.node_pair(&baddr, &code);
    t.check("nodes: three wrong tries use the code up (the right code is then refused too)", fails == 3 && late.is_err() && b.log_text().contains("used up"), format!("{} {:?}", fails, late));

    // ---------------------------------------------------------------- A listens on loopback, then stops
    let l = a.node_listen("127.0.0.1", super::port(A_PORT));
    let shown = a.nodes_view()["listen"].clone();
    let ok1 = std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{}", super::port(A_PORT)).parse().unwrap(), Duration::from_millis(500)).is_ok();
    a.node_unlisten();
    std::thread::sleep(Duration::from_millis(300));
    let ok2 = std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{}", super::port(A_PORT)).parse().unwrap(), Duration::from_millis(500)).is_ok();
    t.check("nodes: listening shows its address and stops when turned off", l.is_ok() && shown["addr"] == json!(format!("127.0.0.1:{}", super::port(A_PORT))) && ok1 && !ok2, format!("{:?} {} {} {}", l.err(), shown, ok1, ok2));
}
