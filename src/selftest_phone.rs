// The owner's phone (phone.rs) with a phone client from odlink in this process: pairing with the same code as a PC,
// the phone's own permission set (refused: files, policies, rules, pairing), a card answered from the phone applied on
// the PC and logged as "owner (phone <key>)", never-automatic cards still refused for Always, private projects hidden
// unless "Show on my other devices" is on, the transcript streamed live, escalations, start and stop, revocation. Stand-in model
// only (fake.py on 127.0.0.1:8123); the PC listens on 127.0.0.1 only.
use super::{Ev, T};
use crate::chain::git;
use crate::core::{Backend, Shared};
use crate::nodes::CodeFor;
use crate::util::*;
use odlink::{Direct, Keys, PhoneSession};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const P_PORT: u16 = 47633;
const R_PORT: u16 = 47634;

pub(super) fn backend(dir: &Path, llm: &Path, cards: &Path, roots: &Path) -> (Backend, std::sync::mpsc::Receiver<Value>, Config) {
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CARDS", cards.to_string_lossy().into());
    over.insert("QD_SESSIONS", dir.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", dir.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", dir.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", dir.join("qwen-mode.on").to_string_lossy().into());
    // (a stand-in for the owner's switch, there only while its own check runs: selftest_phoneset.rs)
    over.insert("QD_MODE_SCRIPT", dir.join("mode.ps1").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_CLAUDE_AUTOCHECK", "0".into());
    over.insert("QD_LOCAL_ONLY_ROOTS", roots.to_string_lossy().into());
    over.insert("QD_SUB_TIMEOUT_MS", "120000".into());
    // the makers' programs are stand-ins with a sign-in of their own: never the owner's
    let test = crate::util::desk_dir(llm).join("test");
    for (k, f) in [("QD_CLAUDE_BIN", "fake-claude.mjs"), ("QD_CODEX_BIN", "fake-codex.mjs"), ("QD_AGY_BIN", "fake-agy.mjs"), ("QD_CHAIN_CMD", "fake-qchain.mjs")] {
        over.insert(k, test.join(f).to_string_lossy().into());
    }
    over.insert("QD_CLAUDE_CONFIG", dir.join("claude-config").to_string_lossy().into());
    over.insert("QD_CODEX_HOME", dir.join("codex-home").to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, rx) = Shared::new(cfg.clone());
    (be, rx, cfg)
}
fn git_init(cfg: &Config, repo: &Path, file: &str) {
    let _ = std::fs::create_dir_all(repo);
    let _ = std::fs::write(repo.join(file), "a project for phone tests\n");
    for args in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = git(cfg, args, repo);
    }
}
/// the next push from the PC that matches, within `ms`
pub(super) fn next_ev(s: &PhoneSession, ms: u64, f: impl Fn(&Value) -> bool) -> Option<Value> {
    let end = now_ms() + ms;
    while now_ms() < end {
        match s.next_event(200) {
            Some(v) if f(&v) => return Some(v),
            _ => {}
        }
    }
    None
}
pub(super) fn drain(s: &PhoneSession) {
    while s.try_event().is_some() {}
}

pub fn phone_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let fb = base.join("phone");
    let cards = fb.join("cards");
    let roots = fb.join("h1like");
    let _ = std::fs::create_dir_all(&cards);
    let _ = std::fs::create_dir_all(&roots);
    let _ = write_json(&cards.join("fake-endpoint.json"), &super::fake_card(llm));
    if std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{}", super::port(P_PORT)).parse().unwrap(), Duration::from_millis(300)).is_ok() {
        t.check(&format!("phone: port {} free on 127.0.0.1", super::port(P_PORT)), false, "port busy");
        return;
    }
    let (a, rx, cfg) = backend(&fb.join("a"), llm, &cards, &roots);
    a.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(t, &a, &mut ev, &cfg, &fb, &roots)));
    if res.is_err() {
        t.check("phone end-to-end ran without a panic", false, "panic");
    }
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| relay_body(t, &a, llm, &fb, &cards, pids)));
    if res.is_err() {
        t.check("relay end-to-end ran without a panic", false, "panic");
    }
    pids.extend(a.spawned_pids());
    a.nodes_shutdown();
    a.shutdown();
    std::thread::sleep(Duration::from_millis(500));
}

/// the owner's relay (relay\): the real server program as its own process on 127.0.0.1, this PC not listening at all, the
/// phone and a second Vabrik reaching it only through the relay
pub fn relay_exe(llm: &Path) -> Option<std::path::PathBuf> {
    let exe = ["relay\\od-relay", "desk\\relay\\target\\release\\od-relay", "desk-next\\relay\\target\\release\\od-relay"].iter().map(|p| llm.join(crate::os::rel(&format!("{}{}", p, crate::os::EXE)))).find(|p| p.is_file());
    std::env::var("QD_RELAY_EXE").ok().map(std::path::PathBuf::from).or(exe)
}
fn relay_body(t: &mut T, a: &Backend, llm: &Path, fb: &Path, cards: &Path, pids: &mut Vec<u32>) {
    let until = |ms: u64, f: &dyn Fn() -> bool| {
        let end = now_ms() + ms;
        while now_ms() < end && !f() {
            std::thread::sleep(Duration::from_millis(50));
        }
        f()
    };
    let Some(exe) = relay_exe(llm) else {
        t.check("relay: the server program is built (relay\\: cargo build --release)", false, "not found");
        return;
    };
    let dir = fb.join("relay");
    let ds = dir.to_string_lossy().to_string();
    let run = |args: &[&str]| std::process::Command::new(&exe).args(args).args(["--dir", &ds]).output().map(|o| (o.status.success(), String::from_utf8_lossy(&o.stdout).trim().to_string())).unwrap_or_default();
    let (ok, line) = run(&["setup", "--host", &format!("127.0.0.1:{}", super::port(R_PORT))]);
    let again = run(&["setup", "--host", "127.0.0.1"]);
    t.check("relay: setup prints one line, and never replaces an existing key", ok && line.starts_with("odrelay1/") && !again.0 && run(&["line"]).1 == line, "");
    let start = || std::process::Command::new(&exe).args(["run", "--bind", "127.0.0.1", "--dir", &ds]).stdout(std::process::Stdio::null()).spawn();
    let Ok(mut srv) = start() else {
        t.check("relay: the server starts", false, exe.to_string_lossy().to_string());
        return;
    };
    pids.push(srv.id());
    a.node_unlisten();
    let bad = a.relay_set("odrelay1/127.0.0.1/xx/yy");
    let set = a.relay_set(&line);
    let up = || a.nodes_view()["relay"]["state"] == json!("up");
    let secret = line.rsplit('/').next().unwrap_or("?").to_string();
    t.check(
        "relay: this PC connects with the setup line (a damaged line is refused); the window never gets the secret",
        bad.is_err() && set.is_ok() && until(8000, &up) && !a.nodes_view().to_string().contains(&secret),
        format!("{:?} {}", bad.err(), a.nodes_view()["relay"]),
    );
    // pairing from anywhere: only while a code shows, and nothing listens on this PC
    let (pp, pk) = odlink::keypair();
    let keys = Keys { public: pp, private: pk };
    let raddr = format!("127.0.0.1:{}", super::port(R_PORT));
    let early = odlink::phone_pair_relay(&raddr, &keys, "Away phone", "ABCD-EF23");
    let code = str_of(&a.node_code_new(CodeFor::Control)["code"], "code").to_string();
    std::thread::sleep(Duration::from_millis(900));
    let wrong: String = code.chars().map(|ch| if ch == '-' { ch } else if ch == 'A' { 'B' } else { 'A' }).collect();
    let w = odlink::phone_pair_relay(&raddr, &keys, "Away phone", &wrong);
    let pin = odlink::phone_pair_relay(&raddr, &keys, "Away phone", &code);
    t.check(
        "relay: a phone pairs through it with nothing listening here; refused without a code showing and with a wrong one",
        early.is_err() && w.is_err() && pin.as_ref().map(|p| p.addr.is_empty() && p.relay.as_ref().map(|r| r.secret.is_none() && r.addr == raddr).unwrap_or(false)).unwrap_or(false) && a.nodes_view()["listen"]["on"] == json!(false),
        format!("{:?} | {:?} | {:?}", early.err(), w.err(), pin.as_ref().err()),
    );
    let Ok(pin) = pin else { return };
    std::thread::sleep(Duration::from_millis(900));
    let conn = |p: &odlink::PcPin| PhoneSession::connect_any(&p.ways(&keys), &keys, p, Arc::new(|| {}));
    let s = conn(&pin);
    let list = s.as_ref().map_err(|e| e.clone()).and_then(|s| s.call("projects", json!({}), 8000));
    t.check("relay: the phone works through it", list.is_ok() && s.as_ref().map(|s| s.via.starts_with("relay ")).unwrap_or(false), format!("{:?}", list.err()));
    // how long one question takes through the relay on this PC
    if let Ok(s) = &s {
        let t0 = std::time::Instant::now();
        for _ in 0..50 {
            let _ = s.call("ping", json!({}), 5000);
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / 50.0;
        t.check(&format!("relay: a question and its answer take {:.2} ms through it on this PC", ms), ms < 50.0, "");
    }
    // at home: the PC listens again, the phone goes straight to it
    let mut home = pin.clone();
    home.addr = format!("127.0.0.1:{}", super::port(P_PORT));
    let _ = a.node_listen("127.0.0.1", super::port(P_PORT));
    let d = conn(&home);
    t.check("relay: at home the phone goes straight to the PC", d.as_ref().map(|s| s.via == home.addr).unwrap_or(false), format!("{:?}", d.as_ref().err()));
    drop(d);
    a.node_unlisten();
    // a second Vabrik with the same relay: paired and asked for its models without either PC listening
    match crate::nodes::HostProc::start(&fb.join("b"), llm, cards, super::port(P_PORT) + 2, "PC B") {
        Ok(mut b) => {
            let l = b.wait("listening", 0, 20000).is_some();
            b.ask("unlisten", "unlistened");
            let r = b.ask(&format!("relay {}", line), "relay");
            std::thread::sleep(Duration::from_millis(1500));
            let code = b.ask("code", "code").map(|v| str_of(&v, "code").to_string()).unwrap_or_default();
            std::thread::sleep(Duration::from_millis(900));
            let p = a.node_pair("", &code);
            let ok = until(15000, &|| a.nodes_view()["peers"].as_array().map(|x| x.iter().any(|p| p["name"] == json!("PC B") && p["online"] == json!(true))).unwrap_or(false));
            t.check("relay: another PC pairs and answers through it, neither PC listening", l && r.is_some() && p.is_ok() && ok, format!("{:?} {}", p.err(), a.nodes_view()["peers"]));
            pids.push(b.quit());
        }
        Err(e) => {
            t.check("relay: a second Vabrik starts", false, e);
        }
    }
    // the relay goes away and comes back: this PC reconnects by itself
    let _ = srv.kill();
    let _ = srv.wait();
    let down = until(8000, &|| a.nodes_view()["relay"]["state"] == json!("down") || a.nodes_view()["relay"]["state"] == json!("connecting"));
    let gone = s.as_ref().map(|s| until(5000, &|| !s.alive())).unwrap_or(false);
    let srv = start();
    let back = until(25000, &up);
    let s2 = conn(&pin);
    t.check("relay: after it restarts, the PC and the phone find each other again", down && gone && back && s2.is_ok(), format!("{} {} {} {:?}", down, gone, back, s2.as_ref().err()));
    // a removed phone, and a relay switched off
    let id = a.phone_peers().iter().find(|p| p["name"] == json!("Away phone")).map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    let _ = a.phone_remove(&id);
    std::thread::sleep(Duration::from_millis(900));
    let cut = s2.map(|s| until(3000, &|| !s.alive())).unwrap_or(false);
    let r = conn(&pin).err().unwrap_or_default();
    t.check("relay: a removed phone is cut off and refused by the relay itself", cut && r.contains("not paired"), r);
    let off = a.relay_on(false).map(|v| v["relay"]["state"].clone());
    let log = a.nodes_view()["log"].to_string();
    a.relay_forget();
    t.check("relay: off, then removed from this PC (its file too)", off == Ok(json!("off")) && a.nodes_view()["relay"]["set"] == json!(false) && log.contains("through the relay") && !log.contains(&secret), format!("{:?}", off));
    if let Ok(mut c) = srv {
        pids.push(c.id());
        let _ = c.kill();
        let _ = c.wait();
    }
}

fn body(t: &mut T, a: &Backend, ev: &mut Ev, cfg: &Config, fb: &Path, roots: &Path) {
    let addr = format!("127.0.0.1:{}", super::port(P_PORT));
    let l = a.node_listen("127.0.0.1", super::port(P_PORT));
    t.check("phone: the PC listens on 127.0.0.1 only", l.as_ref().map(|v| v["listen"]["addr"] == json!(addr)).unwrap_or(false), format!("{:?}", l.err()));
    let afp = str_of(&a.nodes_view()["me"], "fp").to_string();
    // ---------------------------------------------------------------- pairing: the PC's code, typed on the phone
    let (pp, pk) = odlink::keypair();
    let keys = Keys { public: pp.clone(), private: pk };
    let pfp = odlink::fingerprint(&pp);
    let nc = str_of(&a.node_code_new(CodeFor::Node)["code"], "code").to_string();
    let n = odlink::phone_pair(&Direct { addr: addr.clone() }, &keys, "Test phone", &nc);
    t.check(
        "phone: a code for a PC that shares models is refused on a phone, and the phone says why",
        n.as_ref().err().map(|e| e.contains("a PC that shares its models")).unwrap_or(false) && a.phone_peers().is_empty() && a.node_peers().is_empty(),
        format!("{:?}", n.as_ref().err()),
    );
    let code = str_of(&a.node_code_new(CodeFor::Control)["code"], "code").to_string();
    let wrong: String = code.chars().map(|ch| if ch == '-' { ch } else if ch == 'A' { 'B' } else { 'A' }).collect();
    let w = odlink::phone_pair(&Direct { addr: addr.clone() }, &keys, "Test phone", &wrong);
    let pin = odlink::phone_pair(&Direct { addr: addr.clone() }, &keys, "Test phone", &code);
    let phones = a.phone_peers();
    t.check(
        "phone: pairs with the PC's code (a wrong code is refused); both keys pinned, fingerprints match; a phone is not a node",
        w.is_err() && pin.as_ref().map(|p| p.fp() == afp).unwrap_or(false) && phones.len() == 1 && phones[0]["fp"] == json!(pfp) && phones[0]["kind"] == json!("phone") && a.node_peers().is_empty() && a.nodes_view()["phones"].as_array().map(|x| x.len() == 1).unwrap_or(false),
        format!("{:?} | {:?} | {}", w.err(), pin.as_ref().map(|p| p.fp()), json!(phones)),
    );
    let Ok(pin) = pin else { return };
    // the phone's key cannot open a node link (it would be "not paired"), and an unpaired phone is refused
    let as_node = (|| -> Result<Value, String> {
        let mut s = odlink::Dialer::dial(&Direct { addr: addr.clone() })?;
        odlink::write_frame(&mut s, odlink::MODE_NODE)?;
        let (tr, _) = odlink::noise_handshake(&mut s, true, &keys.private, None)?;
        let link = odlink::Link::new(s, tr)?;
        Ok(link.recv()?.0)
    })();
    let (op, ok2) = odlink::keypair();
    let stranger = PhoneSession::connect(&Direct { addr: addr.clone() }, &Keys { public: op, private: ok2 }, &pin, Arc::new(|| {}));
    t.check(
        "phone: its key cannot open a node link, and an unpaired phone is refused (both logged)",
        as_node.as_ref().map(|v| v["ok"] == json!(false)).unwrap_or(true) && stranger.as_ref().err().map(|e| e.contains("not paired")).unwrap_or(false),
        format!("{:?} | {:?}", as_node, stranger.as_ref().err()),
    );
    let s = match PhoneSession::connect(&Direct { addr: addr.clone() }, &keys, &pin, Arc::new(|| {})) {
        Ok(s) => s,
        Err(e) => {
            t.check("phone: connects to its PC", false, e);
            return;
        }
    };
    let h = s.call("hello", json!({}), 5000);
    t.check("phone: connects to its PC over the pinned link", h.as_ref().map(|v| v["fp"] == json!(afp)).unwrap_or(false) && s.hello["ok"] == json!(true), format!("{:?}", h));

    // ---------------------------------------------------------------- projects: a private folder is hidden unless shown
    let repo = fb.join("ws").join("repo");
    let private = roots.join("prog").join("repo");
    git_init(cfg, &repo, "readme.txt");
    let _ = std::fs::create_dir_all(&private);
    let _ = std::fs::write(private.join("notes.txt"), "private material\n");
    let local = json!({"provider": "local", "id": "fake-endpoint"});
    let pid = a.project_create("Phone", &repo.to_string_lossy(), &local, None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let bp = a.project_create("Private", &private.to_string_lossy(), &local, None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let names = |v: &Value| v["list"].as_array().map(|x| x.iter().map(|p| str_of(p, "name").to_string()).collect::<Vec<_>>()).unwrap_or_default();
    let p1 = s.call("projects", json!({}), 5000).unwrap_or(json!({}));
    let hb = s.call("board", json!({"pid": bp}), 5000);
    let hs = s.call("sessions", json!({"pid": bp}), 5000);
    t.check(
        "phone: a private-folder project is hidden by default (only counted); its board and sessions are refused",
        names(&p1) == vec!["Phone".to_string()] && p1["hidden"] == json!(1) && hb.as_ref().err().map(|e| e.contains("hidden")).unwrap_or(false) && hs.is_err() && a.project_get(&bp).map(|p| p["phoneShow"] == json!(false)).unwrap_or(false) && a.project_get(&pid).map(|p| p["phoneShow"] == json!(true)).unwrap_or(false),
        format!("{} | {:?} | {:?}", p1, hb.err(), hs.err()),
    );
    let _ = a.project_phone_set(&bp, true);
    let p2 = s.call("projects", json!({}), 5000).unwrap_or(json!({}));
    let hb2 = s.call("board", json!({"pid": bp}), 5000);
    let _ = a.project_phone_set(&bp, false);
    let p3 = s.call("projects", json!({}), 5000).unwrap_or(json!({}));
    t.check(
        "phone: \"Show on my other devices\" (set on the PC) shows the private project; turned off it is hidden again",
        names(&p2).len() == 2 && hb2.is_ok() && names(&p3) == vec!["Phone".to_string()],
        format!("{:?} | {:?} | {:?}", names(&p2), hb2.err(), names(&p3)),
    );

    // ---------------------------------------------------------------- the phone's permission set
    let pol0 = a.policy_effective(&pid);
    let refused: Vec<(&str, Value)> = vec![
        ("read_file", json!({"path": repo.join("readme.txt").to_string_lossy()})),
        ("policy_set", json!({"pid": pid, "key": "web", "value": true})),
        ("rule_remove", json!({"pid": pid, "rid": "r-default-worktree"})),
        ("project_update", json!({"pid": pid, "patch": {"boundary": {"mode": "cloud-ok", "providers": ["claude"]}}})),
        ("code", json!({})),
        ("pair", json!({"addr": "127.0.0.1:1", "code": "ABCD-EF23"})),
        ("node_remove", json!({"id": "n0"})),
    ];
    let mut bad = vec![];
    for (op, args) in &refused {
        match s.call(op, args.clone(), 5000) {
            Err(e) if e.contains("not allowed from the phone") => {}
            r => bad.push(format!("{} -> {:?}", op, r)),
        }
    }
    let log = a.phone_log_read(50);
    let logged = refused.iter().all(|(op, _)| log.iter().any(|e| e["op"] == json!(op) && e["ok"] == json!(false) && str_of(e, "by") == format!("owner (phone {})", pfp)));
    t.check(
        "phone: refused and logged: reading a file, changing a policy, a rule, a boundary, showing a code, pairing, removing a PC",
        bad.is_empty() && logged && a.policy_effective(&pid) == pol0 && a.project_get(&pid).map(|p| p["rules"].as_array().map(|r| r.iter().any(|x| x["id"] == json!("r-default-worktree"))).unwrap_or(false)).unwrap_or(false),
        format!("{:?} logged={}", bad, logged),
    );

    // ---------------------------------------------------------------- transcript streamed live
    let sid = a.project_session_new(&pid).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let tr0 = s.call("transcript", json!({"sid": sid, "watch": true}), 20000);
    drain(&s);
    let sent = s.call("send", json!({"sid": sid, "text": "hello from the phone"}), 20000);
    let mut user = false;
    let mut deltas = String::new();
    let mut ended = false;
    let mut room = Value::Null;
    let end = now_ms() + 60000;
    while now_ms() < end && !ended {
        let Some(v) = next_ev(&s, 2000, |v| v["ev"] == json!("tx")) else { continue };
        let e = &v["e"];
        match str_of(e, "t") {
            "ctx" => room = e.clone(),
            "user" if str_of(e, "text").contains("hello from the phone") => user = true,
            "delta" if e["kind"] == json!("text") => deltas.push_str(str_of(e, "delta")),
            "working" if e["on"] == json!(false) => ended = true,
            _ => {}
        }
    }
    // the owner may have put the phone away: the device that asked is told once, with its own words
    let told = next_ev(&s, 3000, |v| v["ev"] == json!("answered"));
    let again = next_ev(&s, 700, |v| v["ev"] == json!("answered"));
    t.check(
        "phone: the device that asked is told once that its answer is ready",
        told.as_ref().is_some_and(|v| v["sid"] == json!(sid) && v["about"] == json!("hello from the phone") && v["failed"] == json!(false)) && again.is_none(),
        format!("{:?} {:?}", told, again),
    );
    std::thread::sleep(Duration::from_millis(400));
    let mark = || {
        let v = s.call("sessions", json!({"pid": pid}), 5000).unwrap_or(json!({}));
        v["list"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(sid)).map(|x| x["unread"]["kind"].clone())).unwrap_or(json!("no row"))
    };
    let new = mark();
    let tr1 = s.call("transcript", json!({"sid": sid, "watch": true}), 20000).unwrap_or(json!({}));
    let read = mark();
    t.check("phone: a finished reply shows as new in the list until the chat is opened", new == json!("done") && read.is_null(), format!("{} {}", new, read));
    let holds = |v: &Value| v["tokens"].as_u64().is_some_and(|n| n > 0) && v["window"].as_u64().is_some_and(|w| w > 1000);
    t.check(
        "phone: how full a chat is comes with it and while it works, for the ring at its top",
        holds(&tr1["ctx"]) && holds(&room) && tr1["ctx"]["window"] == room["window"],
        format!("{} {}", tr1["ctx"], room),
    );
    let hist = tr1["history"].as_array().cloned().unwrap_or_default();
    t.check(
        "phone: a message sent from the phone runs on the PC and the transcript streams to the phone live (user line, text deltas, turn end)",
        tr0.is_ok() && sent.is_ok() && user && deltas.contains("Reply") && ended && hist.iter().any(|h| h["role"] == json!("user") && str_of(h, "text").contains("hello from the phone")) && hist.iter().any(|h| h["role"] == json!("assistant")),
        format!("{:?} {:?} user={} deltas={:?} ended={} hist={}", tr0.err(), sent.err(), user, deltas, ended, hist.len()),
    );
    // the project is hidden while the phone follows its session: from then on it gets nothing of it
    drain(&s);
    a.emit(json!({"t": "delta", "sid": sid, "kind": "text", "delta": "still shown"}));
    let shown = next_ev(&s, 3000, |v| v["ev"] == json!("tx") && v["e"]["delta"] == json!("still shown")).is_some();
    let _ = a.project_phone_set(&pid, false);
    a.emit(json!({"t": "delta", "sid": sid, "kind": "text", "delta": "hidden now"}));
    let leak = next_ev(&s, 2000, |v| v.to_string().contains("hidden now"));
    let _ = a.project_phone_set(&pid, true);
    a.emit(json!({"t": "delta", "sid": sid, "kind": "text", "delta": "not followed any more"}));
    let after = next_ev(&s, 1000, |v| v["ev"] == json!("tx"));
    t.check("phone: a project hidden while the phone follows its session: the transcript stops at once", shown && leak.is_none() && after.is_none(), format!("{} {:?} {:?}", shown, leak, after));
    let _ = s.call("unwatch", json!({}), 5000);

    // ---------------------------------------------------------------- a card answered from the phone (Always for this project)
    let _ = a.project_rule_remove(&pid, "r-default-worktree");
    let roster = json!([
        {"name": "coder", "model": local, "maxCopies": 1, "permission": "write", "job": "writes code"},
        {"name": "runner", "model": local, "maxCopies": 1, "permission": "run", "job": "runs commands"}
    ]);
    let rr = a.project_set_roster(&pid, roster.as_array().unwrap());
    if let Err(e) = &rr {
        t.check("phone: roster for the card tests", false, e);
    }
    drain(&s);
    let (a2, p2s, s2) = (a.clone(), pid.clone(), sid.clone());
    let job = std::thread::spawn(move || a2.run_tool(&p2s, &s2, &json!({"tool": "delegate", "role": "coder", "task": "TOOLWRITE3 make the third file"})));
    let card = next_ev(&s, 120000, |v| v["ev"] == json!("card") && v["card"]["tool"] == json!("write")).map(|v| v["card"].clone()).unwrap_or(json!({}));
    let needs = s.call("needs", json!({}), 10000).unwrap_or(json!({}));
    let in_needs = needs["cards"].as_array().map(|c| c.iter().any(|x| x["reqId"] == card["reqId"])).unwrap_or(false);
    t.check(
        "phone: a new card is pushed to the phone (notification) with its project, role and the rule Always would make; it is on the needs-you list",
        card["project"] == json!(pid) && card["role"] == json!("coder") && str_of(&card["always"], "kind") == "edit-own-worktree" && in_needs,
        format!("{} | in needs: {}", card, in_needs),
    );
    let ans = s.call("answer", json!({"sid": card["sid"], "reqId": card["reqId"], "choice": "always"}), 20000);
    let r = job.join().unwrap_or(json!({}));
    let who = format!("owner (phone {})", pfp);
    let pr = a.project_get(&pid).unwrap_or(json!({}));
    let sub = pr["subs"].as_array().and_then(|x| x.iter().rev().find(|s| s["role"] == json!("coder")).cloned()).unwrap_or(json!({}));
    let wrote = Path::new(str_of(&sub["worktree"], "path")).join("qd-test3.txt").is_file();
    let rule = pr["rules"].as_array().and_then(|x| x.iter().find(|r| r["default"] != json!(true) && r["kind"] == json!("edit-own-worktree")).cloned()).unwrap_or(json!({}));
    t.check(
        "phone: Always from the phone is applied on the PC: the write ran, a project rule was made by \"owner (phone <key>)\"",
        ans.is_ok() && wrote && rule["by"] == json!(who) && rule["role"] == json!("coder"),
        format!("{:?} wrote={} rule={} | {}", ans.err(), wrote, rule, str_of(&r, "text")),
    );
    // its chat, now that it is over, by the name its row gives; and what is only for the owner's own chats
    let wsid = str_of(&sub, "sid").to_string();
    let v = s.call("transcript", json!({"sid": wsid, "watch": true}), 20000);
    let no: Vec<String> = [("send", json!({"sid": wsid, "text": "hello"})), ("chat_rename", json!({"sid": wsid, "title": "x"})), ("chat_delete", json!({"sid": wsid}))].into_iter().map(|(op, r)| s.call(op, r, 10000).err().unwrap_or_default()).collect();
    let list = s.call("sessions", json!({"pid": pid}), 10000).unwrap_or_default();
    let one = s.call("set_page", json!({"page": format!("p:sub:{}", str_of(&sub, "id")), "pid": pid}), 10000).unwrap_or_default();
    t.check(
        "phone: the chat of a role's work opens, also when it is over, with what it was asked and did, its project and its state; nothing is written, renamed or deleted there",
        !wsid.is_empty() && v.as_ref().is_ok_and(|v| v["title"] == json!("Coder") && v["project"] == json!(pid) && v["worker"]["id"] == sub["id"] && v["worker"]["status"] == json!("done") && v["worker"]["parent"] == json!(sid) && v["streaming"] == json!(false)
            && v["history"].to_string().contains("make the third file") && v["history"].to_string().contains("qd-test3") && str_of(&v["model"], "label").len() > 1 && !v.to_string().contains("\"cwd\""))
            && no.iter().all(|e| e.contains("helpers")) && list.to_string().contains(&wsid) && one["items"].to_string().contains(&wsid),
        format!("{} | {:?} | {}", v.map(|v| v.to_string().chars().take(900).collect::<String>()).unwrap_or_else(|e| e), no, one.to_string().chars().take(300).collect::<String>()),
    );
    let _ = s.call("unwatch", json!({}), 10000);
    // everything one role did, each with its report and from there its chat
    let of = |role: &str| s.call("set_page", json!({"page": format!("p:subs:{}", role), "pid": pid}), 10000).unwrap_or_default();
    let (all, coders, none) = (s.call("set_page", json!({"page": "p:subs", "pid": pid}), 10000).unwrap_or_default().to_string(), of("coder"), of("nobody"));
    let to = format!("p:sub:{}", str_of(&sub, "id"));
    t.check(
        "phone: a role's page leads to everything it did, and to nothing of the others",
        coders["title"] == json!("What the coder did") && coders["items"].to_string().contains(&to) && all.contains(&to) && !none["items"].to_string().contains("p:sub:"),
        format!("{} | {}", coders, none),
    );
    // (a hidden project's work is as hidden as its chats)
    let _ = a.project_phone_set(&pid, false);
    let dark = [s.call("transcript", json!({"sid": wsid, "watch": false}), 10000), s.call("send", json!({"sid": wsid, "text": "hello"}), 10000)];
    let _ = a.project_phone_set(&pid, true);
    t.check("phone: the work of a role in a hidden project does not open", dark.iter().all(|r| r.as_ref().is_err_and(|e| e.contains("hidden"))), format!("{:?}", dark));
    std::thread::sleep(Duration::from_millis(400));
    let log = a.phone_log_read(50);
    let tl = std::fs::read_to_string(crate::timeline::tl_file(&a.cfg, &pid)).unwrap_or_default();
    t.check(
        "phone: the answer is logged on the PC as \"owner (phone <key>)\" (phone log, My PCs log, the timeline's card)",
        log.iter().any(|e| e["op"] == json!("answer") && e["ok"] == json!(true) && str_of(e, "by") == who && str_of(e, "text").contains("allowed always")) && tl.contains(&who) && a.nodes_view()["log"].to_string().contains(&who),
        format!("{}", log.iter().take(3).map(|e| e.to_string()).collect::<Vec<_>>().join(" / ")),
    );

    // ---------------------------------------------------------------- never-automatic still enforced on the PC
    drain(&s);
    let (a3, p3s, s3) = (a.clone(), pid.clone(), sid.clone());
    let job = std::thread::spawn(move || a3.run_tool(&p3s, &s3, &json!({"tool": "delegate", "role": "runner", "task": "TOOLGITSTATUS look at the branch"})));
    let card = next_ev(&s, 120000, |v| v["ev"] == json!("card") && v["card"]["tool"] == json!("bash")).map(|v| v["card"].clone()).unwrap_or(json!({}));
    // while one answer is being carried out (Always first makes its rule) a second one is refused, and the card stays open
    let (csid, creq) = (str_of(&card, "sid").to_string(), str_of(&card, "reqId").to_string());
    let held = a.approval_hold(&csid, &creq).is_ok();
    let second = s.call("answer", json!({"sid": csid, "reqId": creq, "choice": "deny"}), 20000);
    a.approval_release(&csid, &creq);
    t.check("phone: of two answers to one card at the same time the second is refused", held && second.as_ref().err().map(|e| e.contains("another device")).unwrap_or(false), format!("{} {:?}", held, second));
    let always = s.call("answer", json!({"sid": card["sid"], "reqId": card["reqId"], "choice": "always"}), 20000);
    let rules_n = a.project_get(&pid).map(|p| p["rules"].as_array().map(|r| r.len()).unwrap_or(0)).unwrap_or(0);
    let deny = s.call("answer", json!({"sid": card["sid"], "reqId": card["reqId"], "choice": "deny"}), 20000);
    let _ = job.join();
    let rules_n2 = a.project_get(&pid).map(|p| p["rules"].as_array().map(|r| r.len()).unwrap_or(0)).unwrap_or(0);
    t.check(
        "phone: a never-automatic card (a git command) has no Always; Always from the phone is refused by the PC with the reason, Deny works",
        card["always"].is_null() && !str_of(&card, "never").is_empty() && always.as_ref().err().map(|e| e.to_lowercase().contains("never")).unwrap_or(false) && deny.is_ok() && rules_n == rules_n2,
        format!("{} | {:?} | {:?}", card, always, deny.err()),
    );

    // ---------------------------------------------------------------- a secrets card: once or denied, in its own session only
    let hit = json!([{"rule": "token", "label": "a token", "masked": "q8***", "where": "prompt", "line": 1, "fp": "fp-phone-test"}]);
    let lid = a.lock().by_sid.get(&sid).copied().unwrap_or(0);
    let ask = || {
        let (b, p, h) = (a.clone(), pid.clone(), hit.clone());
        std::thread::spawn(move || b.secrets_card(lid, &p, "claude", "Model", "architect", "prompt", h.as_array().unwrap(), &[], 10, ""))
    };
    let count = |req: &Value| s.call("needs", json!({}), 10000).ok().and_then(|n| n["cards"].as_array().map(|c| c.iter().filter(|x| &x["reqId"] == req).count())).unwrap_or(99);
    let sid2 = a.project_session_new(&pid).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    drain(&s);
    let job = ask();
    let card = next_ev(&s, 10000, |v| v["ev"] == json!("card") && v["card"]["secrets"] == json!(true)).map(|v| v["card"].clone()).unwrap_or(json!({}));
    let req = card["reqId"].clone();
    let listed = count(&req);
    let fp = s.call("answer", json!({"sid": sid, "reqId": req, "choice": "always"}), 10000);
    let other = s.call("answer", json!({"sid": sid2, "reqId": req, "choice": "once"}), 10000);
    let open = count(&req);
    let once = s.call("answer", json!({"sid": sid, "reqId": req, "choice": "once"}), 10000);
    let got = job.join().unwrap_or_default();
    t.check(
        "phone: a secrets card is listed once; the phone cannot mark it a false positive or answer it through another session; Allow once works",
        listed == 1 && fp.is_err() && other.as_ref().err().map(|e| e == "no such approval").unwrap_or(false) && open == 1 && once.is_ok() && got == "allow" && !a.fps_of(&pid).contains("fp-phone-test"),
        format!("{} {:?} {:?} {} {:?} {}", listed, fp.err(), other.err(), open, once.err(), got),
    );
    drain(&s);
    let job = ask();
    let card = next_ev(&s, 10000, |v| v["ev"] == json!("card") && v["card"]["secrets"] == json!(true)).map(|v| v["card"].clone()).unwrap_or(json!({}));
    let _ = a.session_abort(&sid);
    let done = next_ev(&s, 5000, |v| v["ev"] == json!("card_done") && v["reqId"] == card["reqId"]).is_some();
    let got = job.join().unwrap_or_default();
    t.check("phone: a secrets card that ends because its session was stopped leaves the phone too", card["reqId"].is_string() && done && got == "gone" && count(&card["reqId"]) == 0, format!("{} {} {}", card["reqId"], done, got));

    // ---------------------------------------------------------------- board and timeline
    let board = s.call("board", json!({"pid": pid}), 10000).unwrap_or(json!({}));
    let tline = s.call("timeline", json!({"pid": pid}), 10000).unwrap_or(json!({}));
    let near = |a: f64, b: f64| s.call("timeline", json!({"pid": pid, "part": [a, b]}), 10000).unwrap_or(json!({}));
    let (whole, end) = (near(0.0, 0.0), near(1e7, 1e7 + 60.0));
    let n = |v: &Value| v["lanes"].as_array().into_iter().flatten().map(|l| l["spans"].as_array().map_or(0, Vec::len)).sum::<usize>();
    t.check(
        "phone: the timeline comes whole or a part of it, with the times in which somebody only waited for the team",
        n(&whole) > 0 && n(&end) == 0 && whole["lanes"][0]["waits"].is_array() && end["lanes"].as_array().map(Vec::len) == whole["lanes"].as_array().map(Vec::len),
        format!("{} {} {}", n(&whole), n(&end), whole["lanes"][0]["waits"]),
    );
    // a dot leads to its place: the chat, and the very call in it. A number that is not there, and a hidden project, lead nowhere
    let events = a.tl_read(&pid).unwrap_or_default()["events"].as_array().cloned().unwrap_or_default();
    let dots: Vec<u64> = tline["lanes"].as_array().into_iter().flatten().flat_map(|l| l["marks"].as_array().cloned().unwrap_or_default()).filter_map(|m| m[2].as_u64()).collect();
    let call = events.iter().rev().find(|e| e["k"] == json!("tool") && str_of(e, "sub").starts_with("sub-") && !str_of(&e["d"], "toolId").is_empty()).cloned().unwrap_or_default();
    let to = s.call("timeline", json!({"pid": pid, "at": call["n"]}), 10000);
    let sid2 = to.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    let tx = s.call("transcript", json!({"sid": sid2, "watch": false, "spot": {"pid": pid, "n": call["n"]}}), 20000).unwrap_or_default();
    let here: Vec<Value> = tx["history"].as_array().into_iter().flatten().flat_map(|e| e["blocks"].as_array().cloned().unwrap_or_default()).filter(|b| b["here"] == json!(true)).collect();
    let nowhere = s.call("timeline", json!({"pid": pid, "at": 99_999_999u64}), 10000);
    let _ = a.project_phone_set(&pid, false);
    let hid = s.call("timeline", json!({"pid": pid, "at": call["n"]}), 10000);
    let _ = a.project_phone_set(&pid, true);
    t.check(
        "phone: a dot of the timeline leads to its chat, and there to the very call; one that is gone and one of a hidden project do not",
        !dots.is_empty() && to.is_ok() && !sid2.is_empty() && here.len() == 1 && here[0]["id"] == call["d"]["toolId"] && tx["far"] == json!(false) && nowhere.is_err() && hid.as_ref().is_err_and(|e| e.contains("hidden")),
        format!("{} dots | {} | {:?} | {:?} | {:?} {:?}", dots.len(), call, to, here, nowhere, hid),
    );
    let [early, past] = [1, 9999].map(|n| s.call("timeline", json!({"pid": pid, "nth": n}), 10000).unwrap_or(json!({})));
    t.check(
        "phone: the board (tasks and counts) and a timeline summary (lanes with bars and marks) of the latest run, and of an earlier one",
        board["tasks"].as_array().map(|x| x.len() >= 2).unwrap_or(false) && tline["lanes"].as_array().map(|x| !x.is_empty()).unwrap_or(false) && tline["run"].is_string()
            && tline["nth"] == tline["runs"] && early["nth"] == json!(1) && early["run"].is_string() && (early["run"] != tline["run"]) == (tline["runs"] != json!(1)) && past["run"] == tline["run"],
        format!("{} tasks, {} lanes", board["tasks"].as_array().map(|x| x.len()).unwrap_or(0), tline["lanes"].as_array().map(|x| x.len()).unwrap_or(0)),
    );

    // ---------------------------------------------------------------- escalations
    drain(&s);
    let _ = a.with_proj(&pid, |r| {
        if !r["dispatches"].is_array() {
            r["dispatches"] = json!([]);
        }
        r["dispatches"].as_array_mut().unwrap().push(json!({"id": "run-ph", "sub": "d-phone", "sid": sid, "status": "running", "tasks": ["step one"]}));
        Ok(())
    });
    let eid = a.new_escalation(&pid, Some("run-ph"), &sid, "disagreement", "The reviewer and the coder disagree on the file name.", "dispatcher", false, "call", None, Some(1));
    let pushed = next_ev(&s, 10000, |v| v["ev"] == json!("escalation") && v["escalation"]["id"] == json!(eid));
    let needs = s.call("needs", json!({}), 10000).unwrap_or(json!({}));
    let listed = needs["escalations"].as_array().map(|x| x.iter().any(|e| e["id"] == json!(eid))).unwrap_or(false);
    let ea = s.call("escalation_answer", json!({"pid": pid, "eid": eid, "text": "Keep the name qd-test3.txt."}), 10000);
    let e = a.project_get(&pid).ok().and_then(|p| p["escalations"].as_array().and_then(|x| x.iter().find(|e| e["id"] == json!(eid)).cloned())).unwrap_or(json!({}));
    let run = a.project_get(&pid).ok().and_then(|p| p["dispatches"].as_array().and_then(|x| x.iter().find(|d| d["id"] == json!("run-ph")).cloned())).unwrap_or(json!({}));
    t.check(
        "phone: an escalation is pushed and listed; the owner's answer from the phone is recorded on it (by \"owner (phone <key>)\") and the run goes on",
        pushed.is_some() && listed && ea.is_ok() && str_of(&e["answer"], "text").contains("qd-test3") && e["answer"]["by"] == json!(who) && run["status"] == json!("running"),
        format!("pushed={} listed={} {:?} {}", pushed.is_some(), listed, ea.err(), e),
    );

    // ---------------------------------------------------------------- start and stop a run
    let ns = s.call("new_session", json!({"pid": pid, "text": "start a run from the phone"}), 30000);
    let nsid = ns.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    let in_proj = a.project_get(&pid).map(|p| p["sessions"].as_array().map(|x| x.iter().any(|s| s == &json!(nsid))).unwrap_or(false)).unwrap_or(false);
    std::thread::sleep(Duration::from_millis(300));
    let st = s.call("stop", json!({"sid": nsid}), 20000);
    let log = a.phone_log_read(50);
    t.check(
        "phone: starts a run (a new architect session with its first message) and stops it; both logged",
        !nsid.is_empty() && in_proj && st.is_ok() && log.iter().any(|e| e["op"] == json!("new_session") && e["ok"] == json!(true)) && log.iter().any(|e| e["op"] == json!("stop") && e["ok"] == json!(true)),
        format!("{:?} in_proj={} {:?}", ns.err(), in_proj, st.err()),
    );

    // ---------------------------------------------------------------- a second device (another PC) controls the same desk
    let (qp, qk) = odlink::keypair();
    let qkeys = Keys { public: qp.clone(), private: qk };
    let qfp = odlink::fingerprint(&qp);
    let code = str_of(&a.node_code_new(CodeFor::Control)["code"], "code").to_string();
    let qpin = odlink::control_pair(&Direct { addr: addr.clone() }, &qkeys, "Laptop", "pc", &code);
    let q = qpin.and_then(|p| PhoneSession::connect(&Direct { addr: addr.clone() }, &qkeys, &p, Arc::new(|| {})));
    match &q {
        Err(e) => {
            t.check("shared desk: another PC pairs as a controller", false, e);
        }
        Ok(q) => {
            two_devices(t, a, &s, q, (&pid, &sid, &qfp));
            files_along(t, a, &s, q, fb, (&pid, &bp, &sid, &pfp));
            chats_along(t, a, &s, q, fb, (&pid, &bp, &pfp));
            super::phonework_t::work_along(t, a, &s, fb, &bp, &pfp);
            super::phoneset_t::settings_along(t, a, &s, q, fb, (&pid, &bp, &pfp));
        }
    }

    // ---------------------------------------------------------------- revocation: removed on the PC, the link is cut
    let id = a.phone_peers().iter().find(|p| p["fp"] == json!(pfp)).map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    let rm = a.phone_remove(&id);
    let cut = wait_cut(&s, 5000);
    let again = PhoneSession::connect(&Direct { addr: addr.clone() }, &keys, &pin, Arc::new(|| {}));
    t.check(
        "phone: Remove on the PC cuts the phone's open link and refuses its key from then on; the other PC stays connected",
        rm.is_ok() && cut && again.as_ref().err().map(|e| e.contains("not paired")).unwrap_or(false) && a.phone_peers().len() == 1 && q.as_ref().map(|q| q.alive() && q.call("projects", json!({}), 5000).is_ok()).unwrap_or(false),
        format!("{:?} cut={} {:?}", rm.err(), cut, again.as_ref().err()),
    );
    let _ = ev.mark();
}

/// a device sends a file as the app does: in pieces, then "done"; its number when the PC has looked at it
fn send_file(s: &PhoneSession, to: Value, name: &str, b: &[u8]) -> Result<(String, Value), String> {
    let mut a = to.clone();
    a["step"] = json!("start");
    a["name"] = json!(name);
    a["bytes"] = json!(b.len());
    let id = str_of(&s.call_with("upload", a, &[], 10000)?, "id").to_string();
    for (i, c) in b.chunks(50_000).enumerate() {
        s.call_with("upload", json!({"step": "piece", "id": id, "at": i * 50_000}), c, 10000)?;
    }
    s.call_with("upload", json!({"step": "done", "id": id, "bytes": b.len()}), &[], 10000)?;
    let mut ask = to;
    ask["ids"] = json!([id]);
    let look = || s.call("files", ask.clone(), 5000).map(|r| r["list"][0].clone()).unwrap_or_default();
    super::wait_until(30000, || !["reading", "coming"].contains(&str_of(&look(), "state")));
    Ok((id, look()))
}
/// files from the phone `s` go with its message to the model; the other device `q` can do nothing with them
fn files_along(t: &mut T, a: &Backend, s: &PhoneSession, q: &PhoneSession, fb: &Path, (pid, hidden, sid, pfp): (&str, &str, &str, &str)) {
    let last = || {
        let l = std::fs::read_to_string(fb.parent().unwrap_or(fb).join("fake").join("requests.jsonl")).unwrap_or_default();
        l.lines().last().map(str::to_string).unwrap_or_default()
    };
    for x in [s, q] {
        let _ = x.call("transcript", json!({"sid": sid, "watch": true}), 20000);
        drain(x);
    }
    // (long: a model that can open files gets its place on the PC)
    let words = format!("PHONE-FILE-WORD-5\n{}", "a line after it\n".repeat(9000));
    let r = send_file(s, json!({"sid": sid}), "long list.txt", words.as_bytes());
    let (id, v) = r.clone().unwrap_or_default();
    let pic = fb.join("till.png");
    super::att_t::draw(&pic, "TOTAL 41.90 EUR", 900, 500);
    let (pid2, v2) = send_file(s, json!({"sid": sid}), "till.png", &std::fs::read(&pic).unwrap_or_default()).unwrap_or_default();
    let steal = q.call("send", json!({"sid": sid, "text": "mine now", "files": [id]}), 10000);
    let stolen = q.call("files", json!({"sid": sid, "ids": [id]}), 10000).map(|r| r["list"][0]["state"].clone()).unwrap_or_default();
    let place = q.call("send", json!({"sid": sid, "text": "x", "files": [pic.to_string_lossy()]}), 10000);
    let dark = s.call_with("upload", json!({"step": "start", "pid": hidden, "name": "a.txt"}), &[], 10000);
    t.check(
        "phone files: another device cannot use them, a place on this PC is no file, and a hidden project takes none",
        steal.is_err() && stolen == json!("gone") && place.is_err() && dark.as_ref().is_err_and(|e| e.contains("hidden")),
        format!("{:?} {} {:?} {:?}", steal, stolen, place, dark),
    );
    let sent = s.call("send", json!({"sid": sid, "text": "What is in them?", "files": [id, pid2]}), 20000);
    let line = |x: &PhoneSession| next_ev(x, 20000, |v| v["ev"] == json!("tx") && v["e"]["t"] == json!("user")).map(|v| str_of(&v["e"], "text").to_string()).unwrap_or_default();
    let end = |x: &PhoneSession| next_ev(x, 60000, |v| v["ev"] == json!("tx") && v["e"]["t"] == json!("working") && v["e"]["on"] == json!(false)).is_some();
    let (l1, l2) = (line(s), line(q));
    let over = end(s) && end(q);
    let got = last();
    let want = "What is in them?\n\nAttached: long list.txt, till.png";
    t.check(
        "phone files: a long text and a picture go with the phone's message; the model gets the words in the picture and the text's place, both devices read their names",
        sent.is_ok() && over && ["What is in them?", "long list.txt\\\">", "Open the file to read it (", "41.90"].iter().all(|x| got.contains(x)) && l1 == want && l2 == want,
        format!("{:?} {:?} {} {:?} {:?} {}", r.err(), sent, over, l1, l2, got.chars().rev().take(1500).collect::<Vec<_>>().into_iter().rev().collect::<String>()),
    );
    let can = a.attach_can(Some(sid));
    let infos: Vec<Value> = std::fs::read_dir(crate::attach::dir(&a.cfg)).into_iter().flatten().flatten().filter_map(|e| crate::attach::info(&a.cfg, &e.file_name().to_string_lossy())).collect();
    let whole = infos.iter().any(|i| std::fs::read_to_string(str_of(i, "path")).is_ok_and(|t| t == words));
    let says = |n: &str| infos.iter().find(|i| str_of(i, "name") == n).and_then(|i| crate::attach::plan(&[i.clone()], &can).into_iter().next()).map(|p| json!(p.1)).unwrap_or(json!("?"));
    let log = a.phone_log_read(50);
    let by = format!("owner (phone {})", pfp);
    let logged = |x: &str| log.iter().any(|e| e["ok"] == json!(true) && str_of(e, "by") == by && str_of(e, "text").contains(x));
    t.check(
        "phone files: a file of many pieces is whole on the PC; the phone says what the model gets in the PC's own words; the log names each file and the message it went with",
        whole && v["say"] == says("long list.txt") && v2["say"] == says("till.png") && logged("sent the file long list.txt") && logged("sent the file till.png") && logged("(with long list.txt, till.png)"),
        format!("{} {} {} {} {} {}", whole, v, v2, says("long list.txt"), says("till.png"), json!(log.iter().take(6).collect::<Vec<_>>())),
    );
    let (id, _) = send_file(s, json!({"pid": pid}), "only this.md", b"# RUN-FROM-A-FILE-8\n").unwrap_or_default();
    let ns = s.call("new_session", json!({"pid": pid, "text": "", "files": [id]}), 30000);
    let nsid = ns.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    let ran = super::wait_until(30000, || last().contains("RUN-FROM-A-FILE-8"));
    let title = super::wait_until(10000, || a.list_sessions().iter().any(|r| str_of(r, "id") == nsid && str_of(r, "title").contains("only this.md")));
    let again = s.call("send", json!({"sid": sid, "text": "once more", "files": [id]}), 10000);
    t.check("phone files: a run starts with nothing but a file and is named after it; a file goes with one message only", ran && title && again.is_err(), format!("{:?} {} {} {:?}", ns, ran, title, again));
    super::wait_until(30000, || s.call("transcript", json!({"sid": nsid, "watch": false}), 5000).is_ok_and(|v| v["streaming"] == json!(false)));
    let _ = s.call("unwatch", json!({}), 5000);
}

/// chats, pages and pictures from the phone `s` (phonechats.rs); `q` is another device
fn chats_along(t: &mut T, a: &Backend, s: &PhoneSession, q: &PhoneSession, fb: &Path, (pid, hidden, pfp): (&str, &str, &str)) {
    use super::chats_t::{claude, flat, go_on};
    let _ = std::fs::create_dir_all(&a.cfg.claude_config).and_then(|_| std::fs::write(a.cfg.claude_config.join("fake-signed-in"), "x"));
    let can = &s.hello["can"];
    let cat = s.call("catalog", json!({}), 10000).unwrap_or_default();
    // (the whole lists, models.rs: only for an app that has the arrow to put them behind)
    let nova = crate::models::Model { id: "claude-nova-6".into(), label: "Claude Nova 6".into(), levels: vec!["high".into()] };
    a.models_put("claude", &[nova]);
    let there = |all: bool| s.call("catalog", if all { json!({"all": true}) } else { json!({}) }, 10000).unwrap_or_default()["list"].as_array().into_iter().flatten().any(|m| m["id"] == json!("claude-nova-6"));
    let was = (there(false), there(true));
    {
        let row = || s.call("projects", json!({}), 10000).ok().and_then(|v| v["list"].as_array().and_then(|l| l.iter().find(|p| p["id"] == json!(pid)).cloned())).unwrap_or_default();
        let bad = s.call("pause", json!({"pid": pid, "how": "step", "until": "every day at 9"}), 10000);
        let hid = s.call("pause", json!({"pid": hidden, "how": "now"}), 10000);
        let on = s.call("pause", json!({"pid": pid, "how": "step", "until": "tomorrow at 9"}), 10000);
        let there = row();
        let off = s.call("pause", json!({"pid": pid, "how": "go"}), 10000);
        let gone = row();
        t.check("phone: a project is paused with a time and goes on again, and a hidden one is left alone",
            bad.is_err() && hid.is_err() && !a.project_paused(hidden) && on.is_ok() && str_of(&there, "paused").contains("It goes on tomorrow at") && off.is_ok() && gone["paused"].is_null() && !a.project_paused(pid),
            format!("{:?} {:?} {:?} {} {:?} {}", bad, hid, on, there, off, gone));
    }
    let star = s.call("favorite", json!({"provider": "claude", "id": "claude-nova-6", "on": true}), 10000);
    let no = s.call("favorite", json!({"provider": "claude", "id": "../x", "on": true}), 10000);
    t.check("phone models: an app from before gets the favorites, a new one every model, and its star counts on the PC", was == (false, true) && star.is_ok() && there(false) && no.is_err(), format!("{:?} {:?} {:?}", was, star, no.err()));
    let _ = std::fs::remove_file(a.cfg.state_dir.join("models.json"));
    crate::models::load(&a.cfg);
    let row = cat["list"].as_array().into_iter().flatten().find(|r| r["id"] == claude()["id"]).cloned().unwrap_or_default();
    t.check(
        "phone chats: the first line says what the PC can do; the list of models comes with groups, efforts and the last choice",
        ["files", "pages", "chats", "pics"].iter().all(|x| can.as_array().is_some_and(|c| c.iter().any(|y| y == x))) && row["group"] == json!("Claude") && row["levels"].as_array().is_some_and(|l| l.len() > 2) && cat["last"]["id"].is_string(),
        format!("{} {} {}", can, row, cat["last"]),
    );
    // which phone app belongs to this Vabrik, which one the phone has, and the file of the right one: of no chat, and nothing else is
    let app = &s.hello["app"];
    let _ = s.call("hello", json!({"app": "0.9.0<b>"}), 10000);
    let kept = a.nodes_view()["phones"].as_array().into_iter().flatten().filter(|p| p["app"] == json!("0.9.0")).count();
    let ask = |f: &str| s.call("file", json!({"sid": "", "file": f, "at": 0}), 10000);
    let (old, other) = (ask("phone-app-0.0.1"), ask("notes.txt"));
    let right = ask(&format!("phone-app-{}", vabrik_phone::VERSION));
    let given = if app["bytes"].is_u64() { right.as_ref().is_ok_and(|v| v["of"] == app["bytes"] && str_of(v, "name").ends_with(".apk")) } else { right.is_err() };
    t.check(
        "phone app: the PC says which version belongs to it, keeps which one the phone has, and gives only that one file",
        app["version"] == json!(vabrik_phone::VERSION) && kept == 1 && given && old.as_ref().is_err_and(|e| e.contains("not on this PC")) && other.is_err(),
        format!("{} {} {:?} {:?} {:?}", app, kept, right.map(|v| v["of"].clone()), old, other),
    );
    // the colours of the PC, on its owner's devices too
    let lf = a.cfg.state_dir.join("look.json");
    let first = s.hello["look"].clone();
    drain(s);
    let to = json!({"palette": "kyoto-dusk", "light": true, "texture": "halftone", "gradient": false, "max": false});
    let put = crate::ui::look::put(&a.cfg.state_dir, &to);
    a.look_changed();
    let ev = next_ev(s, 5000, |v| v["ev"] == json!("look")).unwrap_or_default();
    let other = next_ev(q, 5000, |v| v["ev"] == json!("look")).unwrap_or_default();
    let asked = s.call("hello", json!({}), 5000).unwrap_or_default();
    // (whatever stands in the file: only names out of the PC's own lists leave it)
    let _ = std::fs::write(&lf, r#"{"palette":"C:\\Users\\someone","light":"a word","texture":"free text","gradient":true,"more":"a secret"}"#);
    a.look_changed();
    let odd = next_ev(s, 5000, |v| v["ev"] == json!("look")).unwrap_or_default();
    let _ = std::fs::remove_file(&lf);
    let plain = json!({"palette": "vabrik", "light": false, "texture": "match", "gradient": true, "max": false});
    t.check(
        "phone look: the first line has the PC's palette, a new choice comes at once to every device, and nothing but known names goes out",
        first == plain && put.is_ok() && ev["look"] == to && other["look"] == to && asked["look"] == to && odd["look"] == plain,
        format!("{} {} {} {} {}", first, ev, other, asked, odd),
    );
    // the turn's events as the phone gets them
    let events = |x: &PhoneSession| {
        let mut l = vec![];
        let end = now_ms() + 60000;
        while now_ms() < end {
            let Some(v) = next_ev(x, 1000, |v| v["ev"] == json!("tx")) else { continue };
            let off = v["e"]["t"] == json!("working") && v["e"]["on"] == json!(false);
            l.push(v["e"].clone());
            if off {
                break;
            }
        }
        l
    };
    drain(s);
    let n = s.call("chat_new", json!({"model": claude(), "thinking": "low", "text": "Just a chat.\n@sleep 400\n@say PHONE-PLAIN", "auto": false}), 20000);
    let sid = n.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    let v0 = s.call("transcript", json!({"sid": sid, "watch": true}), 20000).unwrap_or_default();
    let e = events(s);
    let v = s.call("transcript", json!({"sid": sid, "watch": false}), 20000).unwrap_or_default();
    t.check(
        "phone chats: \"just a chat\" with a model and an effort, no project needed; the transcript says both, and which project (none)",
        n.is_ok() && flat(&v).last().is_some_and(|x| x == "A PHONE-PLAIN") && v["model"]["label"] == json!("Sonnet 5.5") && v["thinking"] == json!("low") && v["levels"].is_array() && v["auto"] == json!(false) && v["project"].is_null() && v["seq"].is_u64() && v["history"][1]["by"]["label"] == json!("Sonnet 5.5"),
        format!("{:?} {}", n, v),
    );
    // the message that showed twice: a transcript loaded at once after a message, and then its live events
    let (mut wrong, mut twice) = (vec![], 0);
    let seq = |v: &Value| v["seq"].as_u64().unwrap_or(0);
    if go_on(flat(&v0), &e, &sid, seq(&v0)) != flat(&v) {
        wrong.push(format!("first: {:?} + {} events", flat(&v0), e.len()));
    }
    for i in 0..6 {
        drain(s);
        let _ = s.call("send", json!({"sid": sid, "text": format!("Again {}\n@sleep {}\n@say round {}", i, i * 60, i)}), 20000);
        std::thread::sleep(Duration::from_millis(i * 40));
        let v = s.call("transcript", json!({"sid": sid, "watch": true}), 20000).unwrap_or_default();
        let e = if v["streaming"] == json!(true) || v["waiting"].is_object() { events(s) } else { vec![] };
        let end = s.call("transcript", json!({"sid": sid, "watch": false}), 20000).unwrap_or_default();
        // (events that came before the answer may still wait in the phone's queue: it goes by their number)
        let got = go_on(flat(&v), &e, &sid, seq(&v));
        let old = go_on(flat(&v), &e, &sid, 0);
        twice += (old != got) as usize;
        if got != flat(&end) || !flat(&end).last().is_some_and(|x| x.contains(&format!("round {}", i))) {
            wrong.push(format!("{}: {:?} is not {:?}", i, got, flat(&end)));
        }
    }
    t.check("phone chats: a message sent and loaded again at once shows once: events have numbers, and a transcript says up to which one it goes", wrong.is_empty() && twice > 0, format!("{} (without the numbers {} of 6 would show twice)", wrong.join(" | "), twice));

    // model and effort of a chat, and who may not
    let set = s.call("chat_set", json!({"sid": sid, "thinking": "high", "free": "auto", "auto": true}), 10000);
    let list = s.call("sessions", json!({}), 10000).unwrap_or_default();
    let row = list["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!(sid)).cloned().unwrap_or_default();
    let closed = s.call("chat_new", json!({"pid": pid, "model": claude(), "text": "x"}), 10000);
    let dark = s.call("chat_new", json!({"pid": hidden, "text": "x"}), 10000);
    let hs = a.chat_new(Some(hidden), None, None, None, None).unwrap_or_default();
    let dark2 = s.call("chat_set", json!({"sid": hs, "thinking": "low"}), 10000);
    let local = s.call("chat_new", json!({"pid": pid, "text": "In the project from the phone"}), 20000);
    let lsid = local.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    super::wait_until(30000, || a.chat_history(&lsid).is_ok_and(|h| flat(&h).len() >= 2 && h["streaming"] == json!(false)));
    let lv = s.call("transcript", json!({"sid": lsid, "watch": false}), 10000).unwrap_or_default();
    t.check(
        "phone chats: model, effort and permissions change from the phone; a project that stays on the PC refuses a maker's model in plain words; a hidden one refuses everything",
        set.as_ref().is_ok_and(|v| v["thinking"] == json!("high") && v["auto"] == json!(true) && v["free"] == json!("auto") && v["model"]["label"] == json!("Sonnet 5.5"))
            && row["model"] == json!("Sonnet 5.5") && str_of(&row, "last").contains("round 5")
            && closed.as_ref().is_err_and(|e| e.contains("stays on this PC")) && dark.as_ref().is_err_and(|e| e.contains("hidden")) && dark2.as_ref().is_err_and(|e| e.contains("hidden"))
            && lv["project"] == json!(pid) && lv["projectName"] == json!("Phone") && lv["model"]["id"] == json!("fake-endpoint"),
        format!("{:?} {} {:?} {:?} {:?} {:?} {} {}", set, row, closed, dark, dark2, local, lv["project"], lv["model"]),
    );
    // who does pieces of the work for it (subagents.rs)
    let of = |sid: &str, m: Value| s.call("chat_set", json!({"sid": sid, "subagents": m}), 10000);
    let on = of(&sid, claude());
    let label = |l: Result<Value, String>| l.unwrap_or_default()["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!(sid)).map(|r| r["subagents"].clone()).unwrap_or_default();
    let shown = label(s.call("sessions", json!({}), 10000));
    let (shut, dark) = (of(&lsid, claude()), of(&hs, Value::Null));
    let off = of(&sid, Value::Null);
    let gone = label(s.call("sessions", json!({}), 10000));
    t.check(
        "phone chats: a chat's subagents are chosen and taken away from the phone; no company's model in a project that stays on the PC, nothing in a hidden one",
        on.is_ok() && shown == json!("Sonnet 5.5") && off.is_ok() && gone.is_null() && shut.as_ref().is_err_and(|e| e.contains("stays on this PC")) && dark.as_ref().is_err_and(|e| e.contains("hidden")),
        format!("{:?} {} {:?} {} {:?} {:?}", on, shown, off, gone, shut, dark),
    );

    // a picture for a chat that does not exist yet
    let pic = fb.join("wide.png");
    super::att_t::draw(&pic, "WIDE 7", 2400, 900);
    let to = json!({"new": "chat", "model": claude()});
    let (up, look) = send_file(s, to.clone(), "wide.png", &std::fs::read(&pic).unwrap_or_default()).unwrap_or_default();
    let whole = |x: &PhoneSession, ask: Value| -> Result<(u32, u32, Vec<u8>), String> {
        let (mut b, mut size) = (vec![], (0, 0));
        loop {
            let mut r = ask.clone();
            r["at"] = json!(b.len());
            let v = x.call("pic", r, 20000)?;
            let p = str_of(&v, "png");
            if p.len() > 180_000 || p.is_empty() {
                return Err(format!("a piece of {}", p.len()));
            }
            b.extend(unbase64(p));
            size = (v["w"].as_u64().unwrap_or(0) as u32, v["h"].as_u64().unwrap_or(0) as u32);
            if b.len() as u64 >= v["of"].as_u64().unwrap_or(0) {
                return Ok((size.0, size.1, b));
            }
        }
    };
    let own = whole(s, json!({"up": up, "max": 320}));
    let theirs = q.call("pic", json!({"up": up, "max": 320}), 10000);
    let n = s.call("chat_new", json!({"model": claude(), "text": "What is this?\n@say A-PICTURE", "files": [up]}), 20000);
    let psid = n.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    super::wait_until(30000, || a.chat_history(&psid).is_ok_and(|h| flat(&h).len() >= 2 && h["streaming"] == json!(false)));
    let v = s.call("transcript", json!({"sid": psid, "watch": false}), 10000).unwrap_or_default();
    let f = v["history"][0]["files"][0].clone();
    let small = whole(s, json!({"sid": psid, "file": f["id"], "max": 320}));
    let big = whole(s, json!({"sid": psid, "file": f["id"], "max": 1600}));
    // (looked at closely: all the dots the picture has, and none that it has not)
    let near = whole(s, json!({"sid": psid, "file": f["id"], "max": 3200}));
    let decoded = big.as_ref().ok().and_then(|(w, h, b)| {
        let f = fb.join("got.png");
        std::fs::write(&f, b).ok()?;
        crate::media::picture(&f, 5000).ok().map(|(_, pw, ph, _)| (pw, ph) == (*w, *h))
    });
    let wrong = s.call("pic", json!({"sid": sid, "file": f["id"], "max": 320}), 10000);
    let no_place = !v.to_string().contains("attach\\\\");
    t.check(
        "phone pictures: a picture goes with a new chat; the transcript names it, and its small, its large and its sharp form come back whole, in pieces, never larger than asked or than it is",
        str_of(&look, "state") == "ready" && f["pic"] == json!(true) && f["kind"] == json!("picture") && v["history"][0]["words"].as_str().is_some_and(|w| w.starts_with("What is this?") && !w.contains("Attached"))
            && own.as_ref().is_ok_and(|x| (x.0, x.1) == (320, 120)) && small.as_ref().is_ok_and(|x| (x.0, x.1) == (320, 120)) && big.as_ref().is_ok_and(|x| (x.0, x.1) == (1600, 600)) && near.as_ref().is_ok_and(|x| (x.0, x.1) == (2400, 900)) && decoded == Some(true) && no_place,
        format!("{} {} {:?} {:?} {:?} {:?} {}", look, f, own.as_ref().map(|x| (x.0, x.1)), small.as_ref().map(|x| (x.0, x.1)), big.as_ref().map(|x| (x.0, x.1, x.2.len())), decoded, no_place),
    );
    t.check("phone pictures: another device's upload, and a picture of another chat, are refused", theirs.is_err() && wrong.as_ref().is_err_and(|e| e.contains("not in this chat")), format!("{:?} {:?}", theirs.err(), wrong.err()));

    // files a model made
    files_made(t, a, s, q, (hidden, fb));
    sent_again(t, a, s);
    queued(t, a, s, hidden);
    commands(t, a, s, hidden);
    #[cfg(feature = "voice")]
    talks(t, a, s, q);

    // pages
    let _ = a.project_update(pid, &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}}));
    let body: String = (0..30_000).map(|i| format!("<p>line {} \u{e9}\u{20ac}</p>", i)).collect();
    let _ = a.run_tool(pid, &lsid, &json!({"tool": "publish_page", "title": "Long one", "content": format!("<!doctype html><title>x</title>{}", body), "about": "many lines"}));
    let n = s.call("chat_new", json!({"pid": pid, "model": claude(), "text": "@call publish_page {\"title\":\"Plan\",\"content\":\"# PAGE-WORD\"}\n@say done"}), 20000);
    let gsid = n.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    let _ = s.call("transcript", json!({"sid": gsid, "watch": true}), 20000);
    let live = next_ev(s, 30000, |v| v["ev"] == json!("tx") && v["e"]["t"] == json!("tool_end")).map(|v| v["e"]["page"].clone());
    super::wait_until(30000, || a.chat_history(&gsid).is_ok_and(|h| flat(&h).len() >= 3 && h["streaming"] == json!(false)));
    let _ = s.call("unwatch", json!({}), 5000);
    let v = s.call("transcript", json!({"sid": gsid, "watch": false}), 10000).unwrap_or_default();
    let card = v["history"].as_array().into_iter().flatten().find(|e| e["page"].is_object()).map(|e| e["page"].clone()).unwrap_or_default();
    let count = || s.call("projects", json!({}), 10000).ok().and_then(|v| v["list"].as_array()?.iter().find(|p| p["id"] == json!(pid)).map(|p| (p["pages"].clone(), p["newPages"].clone()))).unwrap_or_default();
    let c0 = count();
    let list = s.call("pages", json!({"pid": pid}), 10000).unwrap_or_default();
    let every = s.call("pages", json!({}), 10000).unwrap_or_default();
    let text = s.call("page", json!({"sid": gsid, "id": card["id"]}), 10000).unwrap_or_default();
    let (mut html, mut last) = (String::new(), json!({}));
    let t0 = now_ms();
    for _ in 0..20 {
        last = s.call("page", json!({"pid": pid, "title": "long one", "at": html.len()}), 30000).unwrap_or_else(|e| json!({"error": e}));
        html.push_str(str_of(&last, "text"));
        if str_of(&last, "text").is_empty() || html.len() as u64 >= last["of"].as_u64().unwrap_or(0) {
            break;
        }
    }
    println!("     (a page of {} KB came in {} ms)", html.len() / 1024, now_ms() - t0);
    let sum: String = <sha2::Sha256 as sha2::Digest>::digest(html.as_bytes()).iter().take(8).map(|b| format!("{:02x}", b)).collect();
    let c1 = count();
    t.check(
        "phone pages: a page that a chat publishes is a card in it, live and loaded; its text opens, and is no longer new",
        card["title"] == json!("Plan") && card["n"] == json!(1) && card["kind"] == json!("text") && live.as_ref() == Some(&card) && text["text"] == json!("# PAGE-WORD") && c0 == (json!(2), json!(2)) && c1 == (json!(2), json!(0)) && list["list"].as_array().is_some_and(|l| l.len() == 2 && l.iter().any(|p| p["about"] == json!("many lines") && p["seen"] == json!(false))),
        format!("{} {:?} {} {:?} {:?} {}", card, live, text, c0, c1, list),
    );
    t.check(
        "phone pages: an HTML page comes wrapped (nothing in it reaches the internet), in pieces that make the whole",
        last["kind"] == json!("html") && last["sum"] == json!(sum) && html.contains("sandbox=") && html.contains("line 29999") && html.len() > 300_000,
        format!("{} {} {} {} {}", last["kind"], last["sum"], sum, html.len(), last["error"]),
    );
    let _ = a.project_update(pid, &json!({"boundary": {"mode": "local-only", "providers": []}}));

    // a project whose folder stays on this PC: hidden, and also when it is shown
    let _ = a.run_tool(hidden, &hs, &json!({"tool": "publish_page", "title": "Secret", "content": "PRIVATE-PAGE"}));
    let f1 = s.call("pages", json!({"pid": hidden}), 10000);
    let at_pc = a.weaves(false);
    t.check(
        "phone pages: the list of all weaves has those of every project it may see, and none of a folder that stays on the PC",
        every["list"].as_array().is_some_and(|l| l.iter().filter(|x| x["pid"] == json!(pid)).count() == 2 && l.iter().all(|x| x["place"].is_string())) && !a.weaves(true).iter().any(|x| x["title"] == json!("Secret")) && at_pc.iter().any(|x| x["title"] == json!("Secret")),
        format!("{} {:?}", every, at_pc),
    );
    let note = fb.join("h1like").join("prog").join("repo").join("shot.png");
    super::att_t::draw(&note, "SHOT", 400, 200);
    let at = crate::attach::take(&a.cfg, &note, false, &|_| {}).unwrap_or_default();
    let aid = str_of(&at, "id").to_string();
    let _ = a.chat_send(&hs, "look at it", &[aid.clone()]);
    super::wait_until(30000, || a.chat_history(&hs).is_ok_and(|h| flat(&h).len() >= 2 && h["streaming"] == json!(false)));
    let _ = a.project_phone_set(hidden, true);
    // (a command of that folder: its words are as much part of it as its files)
    let own = fb.join("h1like").join("prog").join("repo").join(".claude").join("commands");
    let _ = std::fs::create_dir_all(&own).and_then(|_| std::fs::write(own.join("stays.md"), "FOLDER-WORDS"));
    let offered = s.call("commands", json!({"sid": hs}), 10000).unwrap_or_default();
    let typed = [json!({"sid": hs, "text": "/stays now"}), json!({"pid": hidden, "text": "/stays"})].map(|q| s.call("command", q, 10000));
    let at_pc = a.command(Some(&hs), None, "/stays");
    let l: Vec<Result<Value, String>> = vec![
        s.call("pages", json!({"pid": hidden}), 10000),
        s.call("page", json!({"pid": hidden, "title": "Secret"}), 10000),
        s.call("page", json!({"sid": hs, "title": "Secret"}), 10000),
        s.call("pic", json!({"sid": hs, "file": aid, "max": 320}), 10000),
    ];
    let v = s.call("transcript", json!({"sid": hs, "watch": false}), 10000).unwrap_or_default();
    let _ = a.project_phone_set(hidden, false);
    t.check(
        "phone pages and pictures: a project whose folder stays on the PC gives none of them, hidden or shown; its chat names no files",
        f1.as_ref().is_err_and(|e| e.contains("hidden")) && l.iter().all(|r| r.as_ref().is_err_and(|e| e.contains("stays on the PC"))) && v["locked"] == json!(true) && v["history"].as_array().is_some_and(|h| h.len() >= 2 && h.iter().all(|e| e["files"].is_null() && e["page"].is_null())),
        format!("{:?} {:?} {}", f1, l, v["history"]),
    );
    t.check(
        "phone commands: those of a folder that stays on the PC are neither offered nor told, and work at the PC",
        offered["list"].as_array().is_some_and(|l| l.len() > 20 && l.iter().all(|c| c["name"] != json!("stays"))) && typed.iter().all(|r| r.as_ref().is_err_and(|e| e.contains("stays on the PC"))) && at_pc.as_ref().is_ok_and(|v| v["send"] == json!("FOLDER-WORDS")),
        format!("{:?} {:?}", typed, at_pc),
    );
    let log = a.phone_log_read(80);
    let by = format!("owner (phone {})", pfp);
    let logged = |op: &str, ok: bool, x: &str| log.iter().any(|e| e["op"] == json!(op) && e["ok"] == json!(ok) && str_of(e, "by") == by && str_of(e, "text").contains(x));
    t.check(
        "phone chats: every new chat and every change is logged with who did it, refused ones too",
        logged("chat_new", true, "Just a chat.") && logged("chat_new", false, "stays on this PC") && logged("chat_new", false, "hidden") && logged("chat_set", true, "permissions auto") && logged("chat_set", false, "hidden"),
        format!("{}", json!(log.iter().filter(|e| str_of(e, "op").starts_with("chat")).collect::<Vec<_>>())),
    );
}
/// the owner speaks into the phone, and an answer is read to them there: a sentence that this PC says is understood by it again
#[cfg(feature = "voice")]
fn talks(t: &mut T, a: &Backend, s: &PhoneSession, q: &PhoneSession) {
    use crate::voice::fx;
    let can: Vec<String> = s.hello["can"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    let all = can.iter().any(|x| x == "hear") && can.iter().any(|x| x == "speak");
    t.check("phone voice: the PC says that it can hear and speak", all, format!("{:?}", can));
    if !all {
        return;
    }
    let kept = |a: &Backend| walk(&a.cfg.state_dir).into_iter().filter(|p| ["wav", "pcm", "mp3"].iter().any(|e| p.to_lowercase().ends_with(e))).count();
    let (before, cards) = (kept(a), s.call("needs", json!({}), 10000).map(|v| v["cards"].to_string()).unwrap_or_default());
    let r = s.call("speak", json!({"text": "Yes, allow it. There are nine photos on the page.", "of": "1", "first": true}), 60000);
    let pcm = r.as_ref().ok().and_then(|v| crate::prints::unbase64(str_of(v, "data"))).unwrap_or_default();
    let x: Vec<f32> = pcm.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
    t.check("phone voice: a sentence comes back as sound", x.len() > 24_000 && x.iter().any(|v| v.abs() > 0.05), format!("{} samples, {:?}", x.len(), r.err()));
    let y: Vec<u8> = fx::resample(&x, 24_000, 16_000).iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect();
    let cut = y.len() / 4 * 2;
    let hear = |s: &PhoneSession, n: u64, at: usize, last: bool, b: &[u8]| s.call_with("hear", json!({"n": n, "at": at, "last": last}), b, 120_000);
    let one = hear(s, 1, 0, false, &y[..cut]);
    let other = hear(q, 1, cut, true, &y[cut..]);
    let two = hear(s, 1, cut, true, &y[cut..]);
    let text = two.as_ref().map(|v| str_of(v, "text").to_lowercase()).unwrap_or_default();
    t.check("phone voice: what was said comes back as words", one.is_ok() && text.contains("photos") && (text.contains("nine") || text.contains('9')), format!("{:?} {:?}", one, two));
    t.check("phone voice: another device cannot go on with this one's recording", other.is_err(), format!("{:?}", other));
    // the words come while it is still being said: piece after piece, and the last piece only adds the rest
    let step = y.len() / 6 / 2 * 2;
    let (mut said, mut at) = (vec![], 0);
    while at + step < y.len() {
        let v = s.call_with("hear", json!({"n": 7, "at": at, "last": false, "look": true}), &y[at..at + step], 120_000).unwrap_or_default();
        said.push(format!("{} {}", str_of(&v, "words"), str_of(&v, "open")).trim().to_lowercase());
        at += step;
    }
    let end = hear(s, 7, at, true, &y[at..]).map(|v| str_of(&v, "text").to_lowercase()).unwrap_or_default();
    let grew = said.iter().any(|x| x.contains("yes") || x.contains("allow")) && said.iter().filter(|x| !x.is_empty()).count() > 1;
    t.check("phone voice: the words come while the phone still records, and what it gets in the end is whole", can.iter().any(|x| x == "live") && grew && end.contains("allow") && end.contains("photos") && end.matches("allow").count() == 1, format!("{:?} {}", said, end));
    let quiet = hear(s, 2, 0, true, &vec![0u8; 64_000]);
    t.check("phone voice: silence is no words", quiet.as_ref().is_ok_and(|v| str_of(v, "text").is_empty()), format!("{:?}", quiet));
    let gap = hear(s, 3, 5000, true, &y);
    t.check("phone voice: a part that got lost is noticed", gap.is_err(), format!("{:?}", gap));
    let now = s.call("needs", json!({}), 10000).map(|v| v["cards"].to_string()).unwrap_or_default();
    t.check("phone voice: a spoken yes answers no card, and no sound is kept", now == cards && kept(a) == before, format!("{} {}", now == cards, kept(a)));
}
/// every file below a folder
#[cfg(feature = "voice")]
fn walk(d: &Path) -> Vec<String> {
    std::fs::read_dir(d).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { walk(&e.path()) } else { vec![e.path().to_string_lossy().into_owned()] }).collect()
}
/// a message that could not go (its model does not start), sent again from the phone after another model was chosen: it stands
/// in the chat once
fn sent_again(t: &mut T, a: &Backend, s: &PhoneSession) {
    use super::chats_t::{claude, flat};
    let py = crate::os::python_in(&a.cfg.llm_root).to_string_lossy().into_owned();
    let card = json!({"id": "breaks", "label": "Broken Qwen", "description": "ends at once", "kind": "llama-server",
        "server": {"command": py, "args": ["-X", "utf8", a.cfg.cards.join("no-such.py").to_string_lossy()], "env": {}, "port": super::port(8129)},
        "api": super::fake_card(&a.cfg.llm_root)["api"], "guard": {"budgetChars": 40000}, "roles": ["executor"], "notes": "test only"});
    let f = a.cfg.cards.join("breaks.json");
    let _ = std::fs::write(&f, card.to_string());
    let mode = a.cfg.mode_on();
    let _ = std::fs::write(&a.cfg.qwen_flag, "test");
    let say = "Once more\n@say ONLY-ONCE";
    let new = s.call("chat_new", json!({"model": {"provider": "local", "id": "breaks"}, "text": say}), 20000);
    let sid = new.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    let failed = super::wait_until(60000, || a.chat_view(&sid).is_ok_and(|v| v["waiting"]["failed"] == json!(true)));
    let set = s.call("chat_set", json!({"sid": sid, "model": claude()}), 10000);
    let r = s.call("send", json!({"sid": sid, "text": say}), 20000);
    super::wait_until(30000, || a.chat_history(&sid).is_ok_and(|h| flat(&h).len() >= 2 && h["streaming"] == json!(false)));
    let l = a.chat_history(&sid).map(|h| flat(&h)).unwrap_or_default();
    let once = l.len() == 2 && l[0].matches("Once more").count() == 1 && l[1].matches("ONLY-ONCE").count() == 1;
    t.check("phone chats: a message that could not go and is sent again stands in the chat once", failed && r.is_ok() && once, format!("{} {:?} {:?} {:?} {:?}", failed, new.err(), set.err(), r.err(), l));
    let _ = std::fs::remove_file(&f);
    if !mode {
        let _ = std::fs::remove_file(&a.cfg.qwen_flag);
    }
}
/// a message from the phone while the model works: in sight in the queue, sent at once or taken back from there
fn queued(t: &mut T, a: &Backend, s: &PhoneSession, hidden: &str) {
    use super::chats_t::{claude, flat};
    let n = s.call("chat_new", json!({"model": claude(), "text": "Long one\n@sleep 15000\n@say NEVER"}), 20000);
    let sid = n.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    super::wait_until(20000, || a.chat_history(&sid).is_ok_and(|h| h["streaming"] == json!(true)));
    let _ = s.call("transcript", json!({"sid": sid, "watch": true}), 20000);
    drain(s);
    let one = s.call("send", json!({"sid": sid, "text": "One more\n@say MORE"}), 20000);
    let ev = next_ev(s, 10000, |v| v["ev"] == json!("tx") && v["e"]["t"] == json!("queue")).map(|v| v["e"]["queue"].clone()).unwrap_or_default();
    let two = s.call("send", json!({"sid": sid, "text": "Not this"}), 20000);
    let v = s.call("transcript", json!({"sid": sid, "watch": true}), 10000).unwrap_or_default()["queue"].clone();
    let id = |n: usize| str_of(&v["list"][n], "id").to_string();
    let back = s.call("queue", json!({"sid": sid, "id": id(1), "do": "take"}), 10000);
    let theirs = s.call("queue", json!({"sid": hidden, "id": id(0), "do": "take"}), 10000);
    let wrong = s.call("queue", json!({"sid": sid, "id": "q0", "do": "now"}), 10000);
    let go = s.call("queue", json!({"sid": sid, "id": id(0), "do": "now"}), 20000);
    let done = super::wait_until(30000, || a.chat_history(&sid).is_ok_and(|h| flat(&h).iter().any(|l| l.contains("A ") && l.contains("MORE")) && h["streaming"] == json!(false)));
    let _ = s.call("unwatch", json!({}), 5000);
    let l = a.chat_history(&sid).map(|h| flat(&h)).unwrap_or_default();
    let users = l.iter().filter(|x| x.starts_with("U ")).count();
    t.check(
        "phone chats: a message for a chat at work stands in its queue, live and loaded; it is taken back with its words or sent at once, and not in a chat this device cannot see",
        one.as_ref().is_ok_and(|v| v["disposition"] == json!("queued")) && two.is_ok() && str_of(&ev["list"][0], "text").starts_with("One more") && v["list"].as_array().is_some_and(|l| l.len() == 2) && v["how"] == json!("in") && v["list"][0]["stop"] == json!(false)
            && back.as_ref().is_ok_and(|b| b["text"] == json!("Not this")) && theirs.is_err() && wrong.is_err() && go.is_ok() && done && users == 2,
        format!("{:?} {:?} ev {} v {} back {:?} theirs {:?} wrong {:?} go {:?} {} {:?}", one, two.err(), ev, v, back, theirs, wrong, go.err(), done, l),
    );
}
/// what the owner asks of a chat from the phone: the / commands, what fills the context, an answer beside the work, and max mode
fn commands(t: &mut T, a: &Backend, s: &PhoneSession, hidden: &str) {
    use super::chats_t::{claude, flat};
    let n = s.call("chat_new", json!({"model": claude(), "text": "One\n@say FIRST"}), 20000);
    let sid = n.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    super::wait_until(30000, || a.chat_history(&sid).is_ok_and(|h| flat(&h).len() >= 2 && h["streaming"] == json!(false)));
    let cmd = |x: &str| s.call("command", json!({"sid": sid, "text": x}), 20000);
    let l = s.call("commands", json!({"sid": sid}), 10000).unwrap_or_default();
    let names: Vec<&str> = l["list"].as_array().into_iter().flatten().map(|c| str_of(c, "name")).collect();
    let copy = cmd("/copy");
    let name = cmd("/rename From the phone");
    let ex = cmd("/export");
    let titled = a.chat_row(&sid).is_some_and(|r| r["title"] == json!("From the phone"));
    let to = [cmd("/context"), cmd("/max"), cmd("/explain this"), cmd("/etc/hosts"), cmd("/models"), cmd("/look"), cmd("/login")].map(|r| r.unwrap_or_default());
    t.check(
        "phone commands: they do what they do in the window; no place on this PC is told; what the app opens has a name it knows",
        names.contains(&"compact") && !names.contains(&"bring") && copy.as_ref().is_ok_and(|v| v["copy"] == json!("FIRST")) && name.is_ok() && titled
            && ex.as_ref().is_ok_and(|v| v["file"].is_null() && !v.to_string().contains(":\\")) && to[0]["show"] == json!("context") && (to[1]["page"] == json!("max") || !crate::maxmode::HERE) && str_of(&to[2], "send").contains("this") && to[3]["send"] == json!("/etc/hosts") && to[4]["page"] == json!("models") && to[5]["show"] == json!("look") && to[6].is_null(),
        format!("{:?} {:?} {:?} {} {:?} {:?}", names, copy, name, titled, ex, to),
    );
    let page = format!("room:{}", sid);
    let v = s.call("set_page", json!({"page": page}), 20000);
    let set = |k: &str, x: Value| s.call("set_do", json!({"page": page, "key": k, "value": x}), 20000);
    let (at, odd, off) = (set("at", json!(60)), set("at", json!(61)), set("auto", json!(false)));
    let r = crate::context::Room::load(&a.cfg.state_dir);
    let _ = a.context_set(true, 80);
    let theirs = [s.call("set_page", json!({"page": format!("room:{}", hidden)}), 10000), s.call("command", json!({"sid": hidden, "text": "/copy"}), 10000), s.call("commands", json!({"sid": hidden}), 10000), s.call("set_do", json!({"page": format!("room:{}", hidden), "key": "now"}), 10000)];
    t.check(
        "phone context: the page says what fills it and sets when room is made; a chat this device cannot see stays out of all of it",
        v.as_ref().is_ok_and(|v| v["title"] == json!("Context") && v.to_string().contains("In use")) && at.is_ok() && odd.is_err() && off.is_ok() && r.at == 60 && !r.auto && theirs.iter().all(|r| r.is_err()),
        format!("{:?} {:?} {:?} {:?} {} {} {:?}", v, at.err(), odd.is_err(), off.err(), r.at, r.auto, theirs.iter().map(|r| r.is_err()).collect::<Vec<_>>()),
    );
    // the most a chat may hold, and how full the subscriptions are
    let window = || a.context_view(&sid).unwrap_or_default()["window"].clone();
    let whole = window();
    let (cap, much, typed) = (set("cap", json!(200_000)), set("cap", json!(9_000_000)), cmd("/context 150k"));
    let held = window();
    let off = set("cap", json!(0));
    t.check(
        "phone context: one chat can be held to less there and with /context, never to more than its model takes",
        whole == json!(1_000_000) && cap.is_ok() && much.is_err() && typed.is_ok() && held == json!(150_000) && off.is_ok() && window() == whole,
        format!("{} {:?} {:?} {:?} {} {:?}", whole, cap.err(), much, typed, held, off.err()),
    );
    let _ = crate::store::write_json(&a.cfg.claude_config.join("fake-plan.json"), &json!({"limits": [{"kind": "weekly_all", "group": "weekly", "percent": 61, "resets_at": "2030-01-01T10:00:00Z", "scope": null}]}));
    a.plans_look(0);
    let go = cmd("/usage").unwrap_or_default();
    let u = s.call("set_page", json!({"page": format!("usage:{}", sid)}), 20000).unwrap_or_default().to_string();
    let root = s.call("set_page", json!({"page": "usage"}), 20000).unwrap_or_default().to_string();
    let other = s.call("set_page", json!({"page": format!("usage:{}", hidden)}), 20000).unwrap_or_default().to_string();
    let _ = std::fs::remove_file(a.cfg.claude_config.join("fake-plan.json"));
    t.check(
        "phone usage: the subscriptions have a page, with the chat's own part when it is asked there, and nothing of a chat this device cannot see",
        go["page"] == json!(format!("usage:{}", sid)) && u.contains("This chat so far") && u.contains("61% used") && root.contains("61% used") && !root.contains("This chat so far") && !other.contains("This chat so far"),
        format!("{} | {} | {}", go, u, other),
    );
    // beside the work
    let _ = a.aside_set(true);
    let _ = s.call("send", json!({"sid": sid, "text": "Long one\n@sleep 5000\n@say WORK"}), 20000);
    super::wait_until(20000, || a.chat_history(&sid).is_ok_and(|h| h["streaming"] == json!(true)));
    let _ = s.call("transcript", json!({"sid": sid, "watch": true}), 20000);
    drain(s);
    let go = cmd("/btw How far?\n@say ASKED\n@say Half of it.");
    let ev = next_ev(s, 20000, |v| v["ev"] == json!("tx") && v["e"]["t"] == json!("aside") && v["e"]["a"].is_string()).unwrap_or_default();
    let _ = a.aside_set(false);
    let kept = s.call("transcript", json!({"sid": sid, "watch": false}), 20000).unwrap_or_default()["history"].as_array().is_some_and(|l| l.iter().any(|m| m["role"] == json!("aside") && m["a"] == json!("Half of it.")));
    super::wait_until(30000, || a.chat_history(&sid).is_ok_and(|h| h["streaming"] == json!(false)));
    let _ = s.call("unwatch", json!({}), 5000);
    t.check("phone: what is answered beside the work comes live and stays in the chat", go.is_ok() && ev["e"]["a"] == json!("Half of it.") && kept, format!("{:?} {} {}", go, ev, kept));
    // max mode is started at the PC only; the flame and the way back are here too
    if !crate::maxmode::HERE {
        t.check("phone max mode: where there is none, a phone hears of none", s.call("set_page", json!({"page": "max"}), 10000).is_err() && !names.contains(&"max"), format!("{:?}", names));
        return;
    }
    let page = s.call("set_page", json!({"page": "max"}), 10000).unwrap_or_default();
    let start = ["go", "on", "enter"].iter().all(|k| s.call("set_do", json!({"page": "max", "key": k}), 10000).is_err());
    let _ = crate::store::write_json(&a.cfg.state_dir.join("max-test.json"), &json!({"real": true, "tasks": [], "open": [], "links": []}));
    drain(s);
    let into = a.max_enter(&[], &[], false, false);
    let lit = next_ev(s, 10000, |v| v["ev"] == json!("look") && v["look"]["max"] == json!(true)).is_some();
    let back = s.call("set_do", json!({"page": "max", "key": "back"}), 10000);
    let out = next_ev(s, 10000, |v| v["ev"] == json!("look") && v["look"]["max"] == json!(false)).is_some();
    t.check(
        "phone max mode: a phone cannot start it; the flame comes and goes with it, and a phone can put everything back",
        page.to_string().contains("turned on at the PC") && start && into.is_ok() && lit && back.is_ok() && out && !a.max_on(),
        format!("{} {} {:?} {} {:?} {}", page, start, into.err(), lit, back.err(), out),
    );
}
/// a file that an answer names has a card, in the window and on the phone, and comes to the phone whole; nothing else of this PC does
fn files_made(t: &mut T, a: &Backend, s: &PhoneSession, q: &PhoneSession, (hidden, fb): (&str, &Path)) {
    use super::chats_t::{claude, flat};
    let whole = |x: &PhoneSession, ask: Value| -> Result<Vec<u8>, String> {
        let mut b = vec![];
        loop {
            let mut r = ask.clone();
            r["at"] = json!(b.len());
            let v = x.call("file", r, 20000)?;
            b.extend(unbase64(str_of(&v, "data")));
            if b.len() as u64 >= v["of"].as_u64().unwrap_or(0) {
                return Ok(b);
            }
        }
    };
    let done = |sid: &str, n: usize| super::wait_until(30000, || a.chat_history(sid).is_ok_and(|h| flat(&h).len() >= n && h["streaming"] == json!(false)));
    let n = s.call("chat_new", json!({"model": claude(), "text": "Begin\n@say ready"}), 20000);
    let sid = n.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    done(&sid, 2);
    let cwd = PathBuf::from(a.phone_sid_place(&sid).1);
    // what is there: the app it made, an old note, secrets, git's own, a link that leads out, a file next door
    let made = cwd.join("out").join("Skeleton Dance.apk");
    let bytes: Vec<u8> = (0..1_300_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    let out = fb.join("next-door");
    for (p, b) in [(&made, &bytes[..]), (&cwd.join("old.txt"), b"old"), (&cwd.join("new.txt"), b"new"), (&cwd.join("id_rsa.zip"), b"key"), (&cwd.join(".git").join("x.zip"), b"git"), (&out.join("theirs.zip"), b"theirs")] {
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(&cwd));
        let _ = std::fs::write(p, b);
    }
    let old = std::fs::File::options().write(true).open(cwd.join("old.txt")).and_then(|f| f.set_modified(std::time::SystemTime::now() - Duration::from_secs(7200)));
    crate::os::way_to(&cwd.join("way"), &out);
    let say = format!(
        "Made\n@say The app is `{}`. Also {} and {} and {} and {} and {} and {}",
        made.display(), cwd.join("old.txt").display(), cwd.join("new.txt").display(), cwd.join("id_rsa.zip").display(), cwd.join(".git").join("x.zip").display(), cwd.join("way").join("theirs.zip").display(), out.join("theirs.zip").display()
    );
    let _ = s.call("transcript", json!({"sid": sid, "watch": true}), 20000);
    drain(s);
    let _ = s.call("send", json!({"sid": sid, "text": say}), 20000);
    let live = next_ev(s, 30000, |v| v["ev"] == json!("tx") && v["e"]["t"] == json!("made")).map(|v| v["e"]["made"].clone()).unwrap_or_default();
    done(&sid, 4);
    let _ = s.call("unwatch", json!({}), 5000);
    let names = |l: &Value| l.as_array().into_iter().flatten().map(|f| str_of(f, "name").to_string()).collect::<Vec<_>>();
    let v = s.call("transcript", json!({"sid": sid, "watch": false}), 10000).unwrap_or_default();
    let card = |v: &Value| v["history"].as_array().into_iter().flatten().rfind(|e| e["made"].is_array()).map(|e| e["made"].clone()).unwrap_or_default();
    let (l, own) = (card(&v), card(&a.chat_history(&sid).unwrap_or_default()));
    t.check(
        "phone files: a file that an answer names has a card, live and loaded, with its name and size and no place; an old text, a key, git's own files and what lies outside the chat's folder (also behind a link) have none",
        old.is_ok() && cwd.join("way").join("theirs.zip").is_file() && names(&l) == ["Skeleton Dance.apk", "new.txt"] && l == live && l[0]["bytes"] == json!(1_300_000) && l[0]["path"].is_null() && own[0]["path"].as_str().is_some_and(|p| same_path(Path::new(p), &made)),
        format!("{} | {} | {} | {:?}", l, live, own, old),
    );
    let ask = |f: &Value| json!({"sid": sid, "made": f["id"]});
    let got = whole(s, ask(&l[0]));
    // (another device that may see the chat gets it too, each by itself)
    let two = whole(q, ask(&l[0]));
    let size = s.call("file", ask(&l[0]), 10000).map(|v| str_of(&v, "data").len()).unwrap_or(0);
    t.check("phone files: it comes to the phone whole, in pieces, and to another device as well", got.as_ref() == Ok(&bytes) && two.as_ref() == Ok(&bytes) && size > 600_000 && size < 720_000, format!("{:?} {:?} {}", got.map(|b| b.len()), two.map(|b| b.len()), size));

    // what a device cannot have: a place instead of a number, a number of another chat, a place among a message's files, the middle first
    let other = s.call("chat_new", json!({"model": claude(), "text": "Other\n@say other"}), 20000).map(|v| str_of(&v, "sid").to_string()).unwrap_or_default();
    done(&other, 2);
    let id = |p: &Path| -> String { <sha2::Sha256 as sha2::Digest>::digest(p.to_string_lossy().to_lowercase().as_bytes()).iter().take(10).map(|b| format!("{:02x}", b)).collect() };
    let l2: Vec<Result<Value, String>> = [
        json!({"sid": sid, "made": made.to_string_lossy()}),
        json!({"sid": sid, "made": id(&out.join("theirs.zip"))}),
        json!({"sid": sid, "made": id(&cwd.join("id_rsa.zip"))}),
        json!({"sid": other, "made": l[0]["id"]}),
        json!({"sid": sid, "file": made.to_string_lossy()}),
        json!({"sid": sid, "file": "..\\..\\x"}),
        json!({"sid": sid, "made": l[1]["id"], "at": 1}),
        json!({"sid": "no-such-chat", "made": l[0]["id"]}),
        json!({"made": l[0]["id"]}),
    ]
    .into_iter()
    .map(|r| s.call("file", r, 10000))
    .collect();
    t.check("phone files: a place, the number of a file without a card, another chat's file and a start in the middle are refused", l2.iter().all(|r| r.is_err()), format!("{:?}", l2));
    // changed on its way
    let _ = s.call("file", ask(&l[0]), 10000);
    let _ = std::fs::write(&made, &bytes[..900_000]);
    let mut r = ask(&l[0]);
    r["at"] = json!(crate::made::PIECE);
    let changed = s.call("file", r, 10000);
    let _ = std::fs::remove_file(&made);
    let gone = s.call("file", ask(&l[0]), 10000);
    t.check("phone files: a file that changes on its way, or is gone, says so", changed.as_ref().is_err_and(|e| e.contains("changed on the PC")) && gone.as_ref().is_err_and(|e| e.contains("not on the PC any more")), format!("{:?} {:?}", changed.map(|_| ()), gone.map(|_| ())));

    // what the owner attached, by its number
    let note = fb.join("for me.txt");
    let _ = std::fs::write(&note, "ATTACHED WORDS");
    let at = crate::attach::take(&a.cfg, &note, false, &|_| {}).unwrap_or_default();
    let _ = a.chat_send(&sid, "keep it\n@say kept", &[str_of(&at, "id").to_string()]);
    done(&sid, 6);
    let mine = whole(s, json!({"sid": sid, "file": at["id"]}));
    let wrong = s.call("file", json!({"sid": other, "file": at["id"]}), 10000);
    t.check("phone files: a file of a message comes to the phone too, and only in its own chat", mine.as_deref() == Ok(b"ATTACHED WORDS") && wrong.as_ref().is_err_and(|e| e.contains("not in this chat")), format!("{:?} {:?}", mine, wrong.map(|_| ())));

    // a picture that a model made: seen on the phone in two sizes, only from a card of its own chat, and made anew when the file changed
    let sea = cwd.join("sea.png");
    super::att_t::draw(&sea, "SEA 7", 2400, 900);
    let _ = a.chat_send(&sid, "Draw\n@say Here is `sea.png`.", &[]);
    done(&sid, 8);
    let v = s.call("transcript", json!({"sid": sid, "watch": false}), 10000).unwrap_or_default();
    let p = card(&v)[0].clone();
    let look = |x: &PhoneSession, sid: &str, id: &Value, max: u32| x.call("pic", json!({"sid": sid, "made": id, "max": max}), 20000).map(|v| (v["w"].as_u64().unwrap_or(0), v["h"].as_u64().unwrap_or(0), str_of(&v, "png").len()));
    let (small, big, two) = (look(s, &sid, &p["id"], 320), look(s, &sid, &p["id"], 1600), look(q, &sid, &p["id"], 1600));
    let bad = [look(s, &other, &p["id"], 320), look(s, &sid, &l[1]["id"], 320), look(s, &sid, &json!(sea.to_string_lossy()), 320), look(s, "no-such-chat", &p["id"], 320)];
    super::att_t::draw(&sea, "SEA 7 HIGH", 900, 2400);
    let anew = look(s, &sid, &p["id"], 320);
    t.check(
        "phone pictures: one that a model made has its size on its card and comes in two sizes; by a place, from another chat, or of a file that is no picture it does not; a changed file is a new picture",
        (p["w"].as_u64(), p["h"].as_u64(), p["pic"] == json!(true), p["path"].is_null()) == (Some(2400), Some(900), true, true) && small.as_ref().is_ok_and(|x| (x.0, x.1) == (320, 120) && x.2 > 100) && big.as_ref().is_ok_and(|x| (x.0, x.1) == (1600, 600)) && two == big && bad.iter().all(|r| r.is_err()) && anew.as_ref().is_ok_and(|x| (x.0, x.1) == (120, 320)),
        format!("{} {:?} {:?} {:?} {:?} {:?}", p, small, big, two, bad, anew),
    );

    // a project that is hidden from devices, and one whose folder stays on this PC, also when it is shown
    let hs = a.chat_new(Some(hidden), None, None, None, None).unwrap_or_default();
    let place = PathBuf::from(a.phone_sid_place(&hs).1);
    let secret = place.join("report.pdf");
    let _ = std::fs::write(&secret, "PRIVATE-FILE");
    let _ = a.chat_send(&hs, &format!("Say it\n@say It is {}", secret.display()), &[]);
    done(&hs, 2);
    let near = card(&a.chat_history(&hs).unwrap_or_default());
    let r = json!({"sid": hs, "made": near[0]["id"].as_str().map(String::from).unwrap_or(id(&secret))});
    let (f1, g1) = (s.call("file", r.clone(), 10000), s.call("pic", r.clone(), 10000));
    let _ = a.project_phone_set(hidden, true);
    let (f2, g2) = (s.call("file", r.clone(), 10000), s.call("pic", r, 10000));
    let v = s.call("transcript", json!({"sid": hs, "watch": false}), 10000).unwrap_or_default();
    let _ = a.project_phone_set(hidden, false);
    let _ = std::fs::remove_file(&secret);
    t.check(
        "phone files: a project that is hidden, or whose folder stays on the PC, gives none, and its chat names none on a device",
        g1.is_err_and(|e| e.contains("hidden")) && g2.is_err_and(|e| e.contains("stays on the PC")) && f1.as_ref().is_err_and(|e| e.contains("hidden")) && f2.as_ref().is_err_and(|e| e.contains("stays on the PC")) && v["locked"] == json!(true) && v["history"].as_array().is_some_and(|h| h.len() >= 2 && h.iter().all(|e| e["made"].is_null())),
        format!("{:?} {:?} {} | {}", f1.map(|_| ()), f2.map(|_| ()), near, v["history"]),
    );
    let log = a.phone_log_read(80);
    let logged = |ok: bool, x: &str| log.iter().any(|e| e["op"] == json!("file") && e["ok"] == json!(ok) && str_of(e, "text").contains(x));
    t.check("phone files: each file that a device takes is in the log, refused ones too", logged(true, "Skeleton Dance.apk") && logged(true, "for me.txt") && logged(false, "not a file of this chat"), format!("{}", json!(log.iter().filter(|e| e["op"] == json!("file")).collect::<Vec<_>>())));
}
fn unbase64(s: &str) -> Vec<u8> {
    let v = |c: u8| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".iter().position(|x| *x == c).unwrap_or(0) as u32;
    let mut out = vec![];
    for c in s.as_bytes().chunks(4) {
        let n = c.iter().fold(0, |n, x| n << 6 | v(*x));
        let pad = c.iter().filter(|x| **x == b'=').count();
        out.extend(&[(n >> 16) as u8, (n >> 8) as u8, n as u8][..3 - pad]);
    }
    out
}

/// the phone `s` and another PC `q` at one desk: each sees what the other does, and one card takes one answer
fn two_devices(t: &mut T, a: &Backend, s: &PhoneSession, q: &PhoneSession, (pid, sid, qfp): (&str, &str, &str)) {
    let v = a.nodes_view();
    let ph = v["phones"].as_array().cloned().unwrap_or_default();
    // what a list says (a session that is just ending may change its times between the two reads)
    let read = |d: &PhoneSession, op: &str, x: Value| d.call(op, x, 10000).map(|r| r["list"].as_array().into_iter().flatten().map(|e| format!("{} {}{}", str_of(e, "id"), str_of(e, "name"), str_of(e, "title"))).collect::<Vec<_>>()).unwrap_or_default();
    let two = |op: &str, x: Value| (read(s, op, x.clone()), read(q, op, x));
    let (pj, se) = (two("projects", json!({})), two("sessions", json!({"pid": pid})));
    t.check(
        "shared desk: another PC pairs as a controller beside the phone; it is shown as a PC and is not a node; both read the same projects and sessions",
        ph.len() == 2 && ph.iter().any(|p| p["form"] == json!("pc") && p["fp"] == json!(qfp)) && ph.iter().all(|p| p["connected"].as_u64().unwrap_or(0) > 0) && a.node_peers().is_empty() && !pj.0.is_empty() && pj.0 == pj.1 && !se.0.is_empty() && se.0 == se.1,
        format!("{:?} {:?} {}", pj, se, json!(ph)),
    );
    let refused = ["read_file", "policy_set", "rule_add", "node_code_new", "node_remove"].iter().all(|op| q.call(op, json!({"pid": pid}), 5000).is_err_and(|e| e.contains("not allowed")));
    t.check("shared desk: the other PC has the phone's rights, no more", refused, "");
    // a message from one shows on the other, live
    for x in [s, q] {
        let _ = x.call("transcript", json!({"sid": sid, "watch": true}), 20000);
        drain(x);
    }
    let sent = q.call("send", json!({"sid": sid, "text": "hello from the laptop"}), 20000);
    let line = |x: &PhoneSession| next_ev(x, 20000, |v| v["ev"] == json!("tx") && v["e"]["t"] == json!("user") && str_of(&v["e"], "text").contains("from the laptop")).is_some();
    let end = |x: &PhoneSession| next_ev(x, 60000, |v| v["ev"] == json!("tx") && v["e"]["t"] == json!("working") && v["e"]["on"] == json!(false)).is_some();
    let (l1, l2) = (line(s), line(q));
    let (e1, e2) = (end(s), end(q));
    t.check("shared desk: a message from the other PC and its reply show on the phone too, live", sent.is_ok() && l1 && l2 && e1 && e2, format!("{:?} {} {} {} {}", sent.err(), l1, l2, e1, e2));
    // one card, two answers
    drain(s);
    drain(q);
    let (a2, p2, s2) = (a.clone(), pid.to_string(), sid.to_string());
    let job = std::thread::spawn(move || a2.run_tool(&p2, &s2, &json!({"tool": "delegate", "role": "runner", "task": "TOOLGITSTATUS look at the branch"})));
    let is_card = |v: &Value| v["ev"] == json!("card") && v["card"]["tool"] == json!("bash");
    let c1 = next_ev(s, 120000, is_card).map(|v| v["card"].clone()).unwrap_or(json!({}));
    let c2 = next_ev(q, 10000, is_card).map(|v| v["card"].clone()).unwrap_or(json!({}));
    let ans = json!({"sid": c1["sid"], "reqId": c1["reqId"], "choice": "deny"});
    let first = q.call("answer", ans.clone(), 20000);
    let done = next_ev(s, 10000, |v| v["ev"] == json!("card_done")).is_some();
    let second = s.call("answer", ans, 20000);
    let _ = job.join();
    let left = s.call("needs", json!({}), 10000).map(|n| n["cards"].as_array().is_some_and(|c| c.iter().any(|x| x["reqId"] == c1["reqId"]))).unwrap_or(true);
    let who = format!("owner (PC {})", qfp);
    t.check(
        "shared desk: a card shows on both; the first answer counts, the card leaves the other device, a second answer is refused; logged as \"owner (PC <key>)\"",
        c1["reqId"].is_string() && c1["reqId"] == c2["reqId"] && first.is_ok() && done && second.is_err() && !left && a.phone_log_read(20).iter().any(|e| e["op"] == json!("answer") && str_of(e, "by") == who),
        format!("{} {} {:?} done={} {:?} left={}", c1["reqId"], c2["reqId"], first.err(), done, second, left),
    );
}

fn wait_cut(s: &PhoneSession, ms: u64) -> bool {
    let end = now_ms() + ms;
    while now_ms() < end {
        if !s.alive() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

/// `vabrik --phone-demo [<shots dir>] [--sim <exe>]`: a test Vabrik (temp folders, the stand-in model) with a
/// project, a session with history, an open approval card, an escalation, board tasks and a timeline; listening on
/// 127.0.0.1 only. It starts the phone simulator with a fresh pairing code; the simulator pairs, visits every screen and
/// saves phone-*.png at 412 x 915. With `--sim hold` nothing is started but a relay (127.0.0.1): the test Vabrik stays up
/// for a real phone or an emulator, with its addresses and code in <shots dir>\hold.txt; a file `code` there asks for a new
/// code, a file `stop` ends it (or 40 minutes). Only the processes this run started are stopped at the end.
pub fn phone_demo(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>, shots: &Path, sim: &Path) {
    let fb = base.join("phone-demo");
    let cards = fb.join("cards");
    let roots = fb.join("h1like");
    let _ = std::fs::create_dir_all(&cards);
    let _ = std::fs::create_dir_all(&roots);
    let _ = write_json(&cards.join("fake-endpoint.json"), &super::fake_card(llm));
    let (a, rx, cfg) = backend(&fb.join("a"), llm, &cards, &roots);
    // the owner chose a palette: the phone has to come out in it
    let _ = std::fs::write(cfg.state_dir.join("look.json"), r#"{"palette": "kyoto-dusk", "light": false, "texture": "match", "gradient": true}"#);
    a.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let port = super::port(P_PORT) + 1;
    let addr = format!("127.0.0.1:{}", port);
    let l = a.node_listen("127.0.0.1", port);
    t.check("phone demo: the PC listens on 127.0.0.1 only", l.is_ok(), format!("{:?}", l.err()));
    // a project with history, a card waiting, an escalation, a board and a timeline
    let repo = fb.join("ws").join("shop-site");
    git_init(&cfg, &repo, "index.html");
    let local = json!({"provider": "local", "id": "fake-endpoint"});
    let pid = a.project_create("Shop site", &repo.to_string_lossy(), &local, None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let private = roots.join("prog").join("repo");
    let _ = std::fs::create_dir_all(&private);
    let _ = a.project_create("Private program", &private.to_string_lossy(), &local, None);
    let _ = a.project_rule_remove(&pid, "r-default-worktree");
    let roster = json!([{"name": "coder", "model": local, "maxCopies": 1, "permission": "write", "job": "writes code"}]);
    let _ = a.project_set_roster(&pid, roster.as_array().unwrap());
    let sid = a.project_session_new(&pid).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let _ = ev.mark();
    let _ = a.session_prompt(&sid, "Plan the checkout page: cart summary, address form, payment step.");
    let _ = ev.wait(30000, |v| v["t"] == json!("working") && v["sid"] == json!(sid) && v["on"] == json!(false));
    let steps: Vec<String> = ["Cart summary component", "Address form with validation", "Payment step (test mode only)", "Checkout page tests", "Order confirmation email text"].iter().map(|s| s.to_string()).collect();
    let ids = a.board_add_steps(&pid, &sid, "run-demo", &steps, 1);
    let _ = a.with_proj(&pid, |r| {
        let st = [("done", "coder", "Done: CartSummary renders items, totals and the empty state."), ("review", "coder", "Ready for review: the form checks the postcode and the phone number."), ("running", "coder", ""), ("queued", "tester", ""), ("planned", "", "")];
        for (i, id) in ids.iter().enumerate() {
            if let Some(t) = r["board"].as_array_mut().and_then(|a| a.iter_mut().find(|t| t["id"] == json!(id))) {
                t["status"] = json!(st[i].0);
                t["kind"] = json!(if i == 4 { "docs" } else { "code" });
                t["owner"] = if st[i].1.is_empty() { json!(null) } else { json!({"role": st[i].1}) };
                t["report"] = json!(st[i].2);
            }
        }
        if !r["dispatches"].is_array() {
            r["dispatches"] = json!([]);
        }
        r["dispatches"].as_array_mut().unwrap().push(json!({"id": "run-demo", "sub": "d-demo", "sid": sid, "status": "running", "tasks": steps}));
        Ok(())
    });
    let t0 = now_ms().saturating_sub(146_000);
    let _ = a.tl_bulk(&pid, crate::timeline::demo_events(300, 140.0, t0, "run-demo"));
    // a page to open: it draws its chart with a script, and tries to load a picture from the internet, which must stay empty
    let page = "<!doctype html><html><head><meta name=viewport content='width=device-width,initial-scale=1'><style>body{font:16px sans-serif;margin:20px;color:#223}rect{fill:#3b8f7f}button{font-size:16px;padding:8px 14px}</style></head><body><h1>Sales by month</h1><button onclick='go()'>Sort</button><svg id=s width=320 height=220></svg><p id=t></p><img src='http://10.0.2.2:18902/x.png' alt='no picture from outside'><script>let v=[40,90,60,130,170,110];function draw(){s.innerHTML=v.map((h,i)=>`<rect x=${i*52} y=${190-h} width=40 height=${h}></rect><text x=${i*52+6} y=208>${h}</text>`).join('')}function go(){v.sort((a,b)=>a-b);draw();t.textContent='Sorted.'}draw()</script></body></html>";
    let _ = a.run_tool(&pid, &sid, &json!({"tool": "publish_page", "title": "Sales by month", "content": page, "about": "Six months, one press sorts them"}));
    let _ = a.new_escalation(&pid, Some("run-demo"), &sid, "disagreement", "The reviewer wants the address form split into two steps; the coder says one step is enough for a short form. Which one?", "dispatcher", false, "call", None, Some(2));
    let (a2, p2, s2) = (a.clone(), pid.clone(), sid.clone());
    let job = std::thread::spawn(move || a2.run_tool(&p2, &s2, &json!({"tool": "delegate", "role": "coder", "task": "TOOLWRITE3 add the cart summary file"})));
    let card = ev.wait(60000, |v| v["t"] == json!("approval")).unwrap_or(json!({}));
    t.check("phone demo: a card waits for the owner", card["reqId"].is_string(), "");
    // the simulator, with a fresh code
    let code = str_of(&a.node_code_new(CodeFor::Control)["code"], "code").to_string();
    let state = fb.join("phone-state");
    let _ = std::fs::create_dir_all(shots);
    if sim.as_os_str() == "hold" {
        hold(t, &a, llm, &fb, &addr, pids, shots, &sid);
        let _ = a.session_approval(str_of(&card, "sid"), str_of(&card, "reqId"), false);
        let _ = job.join();
        pids.extend(a.spawned_pids());
        a.nodes_shutdown();
        a.shutdown();
        return;
    }
    // `--sim control`: this program's own window for controlling another PC's desk
    let control = sim == Path::new("control");
    let me = std::env::current_exe().unwrap_or_default();
    let mut cmd = std::process::Command::new(if control { &me } else { sim });
    if control {
        cmd.arg("--control");
    }
    // what its picker answers: a picture with words, a PDF and a text file
    let files = fb.join("files");
    let _ = std::fs::create_dir_all(&files);
    super::att_t::draw(&files.join("IMG_20261224_183042.png"), "TOTAL 41.90 EUR", 1200, 700);
    let _ = std::fs::write(files.join("price list 2027.pdf"), super::att_t::pdf(&["Cart summary 12 EUR", "Address form 9 EUR"]));
    let _ = std::fs::write(files.join("notes from the call.md"), "Ship the payment step last.\n".repeat(400));
    let pick: Vec<String> = ["IMG_20261224_183042.png", "price list 2027.pdf", "notes from the call.md"].iter().map(|f| files.join(f).to_string_lossy().into_owned()).collect();
    let started = cmd.args(["--state", &state.to_string_lossy(), "--shots", &shots.to_string_lossy(), "--addr", &addr, "--code", &code, "--pick", &pick.join(";")]).spawn();
    match started {
        Ok(mut ch) => {
            pids.push(ch.id());
            let end = now_ms() + 180_000;
            let mut status = None;
            while now_ms() < end {
                if let Ok(Some(s)) = ch.try_wait() {
                    status = Some(s);
                    break;
                }
                std::thread::sleep(Duration::from_millis(200));
            }
            if status.is_none() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
            let names = [
                "phone-pair", "phone-paired", "phone-home", "phone-menu", "phone-plus", "phone-project", "phone-files-run", "phone-session", "phone-steps", "phone-files", "phone-files-sent", "phone-needs", "phone-board", "phone-timeline", "phone-pc", "phone-model", "phone-pages", "phone-changes", "phone-team",
            ];
            let saved: Vec<&str> = names.iter().copied().filter(|n| shots.join(format!("{}.png", n)).metadata().map(|m| m.len() > 1000 && m.modified().map(|t| t.elapsed().map(|e| e.as_secs() < 300).unwrap_or(false)).unwrap_or(false)).unwrap_or(false)).collect();
            t.check(
                "phone demo: the simulator paired over loopback and saved every screen (phone-*.png, 412 x 915)",
                status.map(|s| s.success()).unwrap_or(false) && saved.len() == names.len() && a.phone_peers().len() == 1,
                format!("{:?} saved {:?}", status, saved),
            );
            let worn = std::fs::read_to_string(state.join("settings.json")).ok().and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or_default();
            t.check("phone demo: the phone wears the palette of this PC", worn["look"]["palette"] == json!("kyoto-dusk"), worn["look"].to_string());
        }
        Err(e) => {
            t.check("phone demo: the simulator starts", false, format!("{}: {}", sim.display(), e));
        }
    }
    // let the delegate finish (deny whatever still waits), then stop
    let _ = a.session_approval(str_of(&card, "sid"), str_of(&card, "reqId"), false);
    let _ = job.join();
    pids.extend(a.spawned_pids());
    a.nodes_shutdown();
    a.shutdown();
    std::thread::sleep(Duration::from_millis(500));
}

fn hold(t: &mut T, a: &Backend, llm: &Path, fb: &Path, addr: &str, pids: &mut Vec<u32>, dir: &Path, sid: &str) {
    let ds = fb.join("relay").to_string_lossy().to_string();
    let raddr = format!("127.0.0.1:{}", super::port(R_PORT) + 6);
    let mut relay = None;
    if let Some(exe) = relay_exe(llm) {
        let line = std::process::Command::new(&exe).args(["setup", "--host", &raddr, "--dir", &ds]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        relay = std::process::Command::new(&exe).args(["run", "--bind", "127.0.0.1", "--dir", &ds]).stdout(std::process::Stdio::null()).spawn().ok();
        if let Some(r) = &relay {
            pids.push(r.id());
        }
        t.check("hold: the relay is set", a.relay_set(&line).is_ok(), "");
    }
    // (Vabrik on a terminal's screen as well: QD_STATE names this folder)
    let _ = a.ask_listen();
    let state = fb.join("a").join("state");
    let end = now_ms() + 40 * 60_000;
    let mut code = String::new();
    let mut seen = String::new();
    while now_ms() < end && !dir.join("stop").exists() {
        if code.is_empty() || std::fs::remove_file(dir.join("code")).is_ok() {
            code = str_of(&a.node_code_new(CodeFor::Control)["code"], "code").to_string();
        }
        // the file `ask`: raise a new card (say, while the phone is in a pocket)
        if std::fs::remove_file(dir.join("ask")).is_ok() {
            let _ = a.session_prompt(sid, "TOOLWRITE3 one more");
        }
        let v = a.nodes_view();
        let now = format!("direct {}\nrelay {} ({})\ncode {}\nphones {}\nstate {}\n", addr, raddr, v["relay"]["state"], code, a.phone_peers().len(), state.display());
        if now != seen {
            let _ = std::fs::write(dir.join("hold.txt"), &now);
            seen = now;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    t.check("hold: a phone paired", !a.phone_peers().is_empty(), "");
    if let Some(mut r) = relay {
        let _ = r.kill();
        let _ = r.wait();
    }
}
