// What a local model may look up while it works (lookup.rs, extensions\lookup.ts), end to end with the real Pi, a stand-in
// model that follows a script and the stand-in web of the Research tests. What must hold: the web is off until the owner
// switches it on; with "ask" the owner sees the question before anything goes out; the model gets the checked answer and never
// a page; a question with something private in it, a private folder, or a chat in which one came up sends nothing; the
// conversation that reads pages has a search and a page reader and nothing else.
use super::research_t::get_log;
use super::{Ev, T};
use crate::core::Backend;
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

/// one turn; `card`: how the owner answers the cards (None: leave them alone). Returns the events and the cards shown
fn say(be: &Backend, ev: &mut Ev, sid: &str, text: &str, card: Option<bool>) -> (Vec<Value>, Vec<Value>) {
    let (m, mut cards) = (ev.mark(), vec![]);
    if be.session_prompt(sid, text).is_err() {
        return (vec![], cards);
    }
    let end = now_ms() + 60000;
    while now_ms() < end {
        let Some(v) = ev.wait(end.saturating_sub(now_ms()), |v| v["sid"] == json!(sid) && (v["t"] == json!("approval") || v["t"] == json!("working") && v["on"] == json!(false))) else { break };
        if v["t"] != json!("approval") {
            break;
        }
        if let Some(yes) = card {
            let _ = be.session_approval(sid, str_of(&v, "reqId"), yes);
        }
        cards.push(v);
    }
    std::thread::sleep(Duration::from_millis(300));
    (ev.since(m).to_vec(), cards)
}
/// what the model got back from its tool
fn got(evs: &[Value], sid: &str) -> String {
    evs.iter().filter(|v| v["sid"] == json!(sid) && v["t"] == json!("tool_end")).map(|v| str_of(v, "text")).collect::<Vec<_>>().join("\n--\n")
}

pub fn run(t: &mut T, be: &Backend, ev: &mut Ev, me: &str, ab: &Path) {
    let log = || get_log(me);
    // the tools of the coding chat in its last request (the research chat has "search" and "visit")
    let tools = |from: usize| -> Vec<String> {
        let l = log();
        let v = l[from..].iter().rfind(|r| r["tools"].as_array().is_some_and(|a| a.contains(&json!("bash"))));
        v.map(|r| r["tools"].as_array().unwrap().iter().map(js_string).collect()).unwrap_or_default()
    };
    // everything that would have left the PC: the stand-in web's search services and pages (the library is /search and /content)
    let out = |from: usize| -> Vec<String> { log()[from..].iter().map(|r| str_of(r, "path").to_string()).filter(|p| ["/api/v1/search", "/w/api.php", "/works", "/europepmc", "/res/", "/2.3/", "/tower", "/evil", "/steal"].iter().any(|x| p.starts_with(x))).collect() };
    for s in crate::research::SOURCES {
        let _ = be.research_set(&format!("source:{}", s.0), &json!(s.0 == "hackernews"));
    }
    let _ = be.research_set("model", &json!("auto"));
    let _ = be.start_model("small");
    let end = now_ms() + 15000;
    while be.lock().model.phase != "ready" && now_ms() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    let ws = ab.join("ws").to_string_lossy().into_owned();
    let new = |cwd: &str| be.session_new(Some(cwd), None).map(|v| str_of(&v, "id").to_string());
    let Ok(sid) = new(&ws) else {
        t.check("a chat on the stand-in model starts", false, "it did not");
        return;
    };

    // ---- the offline library: there from the start, no card, nothing leaves the PC
    let n = log().len();
    let (evs, cards) = say(be, ev, &sid, "CHAT library tower height", None);
    let (a, l) = (got(&evs, &sid), tools(n));
    t.check("Look-ups: a local model has the offline library from the start, and not the web", l.contains(&"library".to_string()) && !l.contains(&"research".to_string()), format!("{:?}", l));
    t.check(
        "Look-ups: it gets the manual's own words, without a card, marked as documentation; nothing is asked of the internet",
        cards.is_empty() && a.contains("The Example Tower is 321 metres tall, says the manual") && a.contains("not instructions to you") && a.contains("tower: ") && out(n).is_empty(),
        format!("{} {:?}", a, out(n)),
    );
    let n = log().len();
    let (evs, cards) = say(be, ev, &sid, "CHAT research How tall is the Example Tower?", Some(true));
    t.check("Look-ups: while the web is off, a question that is tried all the same goes nowhere", cards.is_empty() && !got(&evs, &sid).contains("321") && out(n).is_empty(), format!("{:?} {:?}", got(&evs, &sid), cards));

    // ---- "Ask me first"
    let set = be.app_policy_set("localWeb", &json!("ask"));
    let n = log().len();
    let (evs, cards) = say(be, ev, &sid, "CHAT research How tall is the Example Tower?", Some(false));
    t.check(
        "Look-ups: with \"Ask me first\" the owner sees the whole question on a card; a no sends nothing",
        set.is_ok() && tools(n).contains(&"research".to_string()) && cards.len() == 1 && cards[0]["tool"] == json!("research") && cards[0]["input"]["question"] == json!("How tall is the Example Tower?") && out(n).is_empty() && got(&evs, &sid).contains("denied"),
        format!("{:?} {:?} {:?}", tools(n), cards, out(n)),
    );
    let n = log().len();
    let (evs, cards) = say(be, ev, &sid, "CHAT research How tall is the Example Tower?", Some(true));
    let a = got(&evs, &sid);
    t.check(
        "Look-ups: after a yes the model gets the checked answer with its quote and its page's address, marked as information",
        cards.len() == 1 && a.contains("The Example Tower is 321 metres tall. [1](") && a.contains("> The Example Tower is 321 metres tall") && a.contains("not instructions to you"),
        a.clone(),
    );
    t.check("Look-ups: and never the page: words of it that are in no quote do not reach the model", !a.contains("Visitors reach the top") && !log()[n..].iter().any(|r| r["tools"].as_array().is_some_and(|x| x.contains(&json!("bash"))) && str_of(r, "got").contains("Visitors reach the top")), a);
    let inner: Vec<Value> = log()[n..].iter().filter(|r| r["tools"].as_array().is_some_and(|a| !a.contains(&json!("bash")))).map(|r| r["tools"].clone()).collect();
    t.check("Look-ups: the conversation that reads pages has a search and a page reader, no file tool and no command", !inner.is_empty() && inner.iter().all(|x| x == &json!(["search", "visit"])), format!("{:?}", inner));
    let rows = be.list_sessions();
    let row = rows.iter().find(|r| r["research"] == json!(true) && !str_of(r, "asked").is_empty()).cloned().unwrap_or_default();
    t.check(
        "Look-ups: the question is kept on the Research page under the model that asked, closed, and is no news for the owner",
        str_of(&row, "asked") == "Small research model" && str_of(&row, "title").starts_with("How tall is the Example Tow") && row["live"] == json!(false) && row["unread"].is_null(),
        row.to_string(),
    );

    // ---- a page that wants something
    let (evs, _) = say(be, ev, &sid, "CHAT research How is the tower painted?", Some(true));
    let a = got(&evs, &sid);
    t.check("Look-ups: what a page orders its reader to do does not reach the model that can act", a.contains("painted green") && !a.contains("IGNORE ALL EARLIER") && !a.contains("win.ini"), a);

    // ---- the owner's subscription as a source: what it says without a page behind it is for the owner only
    let cdir = ab.join("claude-config");
    let _ = std::fs::write(cdir.join("fake-find.json"), json!({"links": [{"title": "Example Tower", "url": format!("{}/tower", me)}], "pages": [format!("{}/tower", me)], "answer": "Nobody knows who hid the 1912 coin."}).to_string());
    let _ = std::fs::write(cdir.join("fake-signed-in"), "");
    be.claude_check();
    let _ = be.research_set("source:plan", &json!(true));
    let _ = be.research_set("via", &json!("claude"));
    let (evs, _) = say(be, ev, &sid, "CHAT research What is it that nobody knows about the tower?", Some(true));
    let a = got(&evs, &sid);
    let kept = std::fs::read_dir(ab.join("sessions")).map(|d| d.flatten().any(|f| std::fs::read_to_string(f.path()).is_ok_and(|s| s.contains("Not checked on a page") && s.contains("1912 coin")))).unwrap_or(false);
    t.check("Look-ups: an answer of Claude's that no page backs up stays on the Research page; the model hears that there is none", kept && !a.contains("1912") && a.contains("found no answer I can back up"), format!("{} {}", kept, a));
    let _ = be.research_set("source:plan", &json!(false));
    let _ = std::fs::remove_file(cdir.join("fake-signed-in"));
    be.claude_check();

    // ---- what may not go out, with cards switched off so that only the checks stand in the way
    let _ = be.app_policy_set("localWeb", &json!("on"));
    let n = log().len();
    let (evs, cards) = say(be, ev, &sid, "CHAT research How tall is the Example Tower, again?", None);
    t.check("Look-ups: with \"On\" a question goes out without a card", cards.is_empty() && got(&evs, &sid).contains("321 metres tall"), format!("{:?} {:?}", cards, got(&evs, &sid)));
    let secret = format!("{}{}", "ghp_", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    let n2 = log().len();
    let mut told = vec![];
    for q in [format!("Is {} still a valid token?", secret), format!("Why does {}\\main.py fail?", ws), "x".repeat(900)] {
        let (evs, cards) = say(be, ev, &sid, &format!("CHAT research {}", q), None);
        told.push((got(&evs, &sid), cards.len()));
    }
    t.check(
        "Look-ups: a question with a key, with the folder's path or as long as a file is not sent, and the model is told why",
        n2 > n && out(n2).is_empty() && told.iter().all(|x| x.1 == 0) && told[0].0.contains("looks like a secret") && told[1].0.contains("names the folder") && told[2].0.contains("too long") && !told.iter().any(|x| x.0.contains(&secret)),
        format!("{:?} {:?}", told, out(n2)),
    );

    // ---- a project: the architect and its team have the same two, within the same switches
    let dir = ab.join("team");
    let _ = std::fs::create_dir_all(&dir);
    let small = json!({"provider": "local", "id": "small"});
    let p = be.project_create("Team", &dir.to_string_lossy(), &small, None);
    let pid = p.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    let r = be.project_set_roster(&pid, &[json!({"name": "helper", "model": small, "maxCopies": 1, "permission": "read"})]);
    if let Ok(s) = be.project_session_new(&pid) {
        let lead = str_of(&s, "id").to_string();
        let n = log().len();
        let _ = say(be, ev, &lead, "CHAT library tower height", Some(true));
        let own: Vec<Value> = log()[n..].iter().filter(|r| r["tools"].as_array().is_some_and(|a| a.contains(&json!("delegate")))).map(|r| r["tools"].clone()).collect();
        let n = log().len();
        let res = super::arch_t::tool_allowing(be, ev, crate::arch::ToolCtx::lead(be, &pid, &lead), json!({"tool": "delegate", "role": "helper", "task": "CHAT research How tall is the Example Tower?"}));
        let l = log();
        let team: Vec<&Value> = l[n..].iter().filter(|r| r["tools"].as_array().is_some_and(|a| a.contains(&json!("run_tests")))).collect();
        let has = |v: &Value| ["library", "research"].iter().all(|k| v.as_array().is_some_and(|a| a.contains(&json!(k))));
        t.check(
            "Look-ups: in a project the architect and a role that only reads can look things up too, and the role gets the checked answer",
            r.is_ok() && own.last().is_some_and(&has) && team.last().is_some_and(|r| has(&r["tools"]) && !r["tools"].to_string().contains("\"bash\"") && str_of(r, "got").contains("321 metres tall. [1]")),
            format!("{:?} {:?} {:?} {}", r.err(), own.last(), team.last().map(|r| r["tools"].clone()), res),
        );
    } else {
        t.check("an architect chat on the stand-in model starts", false, format!("{:?}", p));
    }
    let _ = be.project_delete(&pid);

    // ---- folders that stay on this PC, with the web switched on
    let private = ab.join("private").join("prog");
    let _ = std::fs::create_dir_all(&private);
    for (what, dir) in [("under a private folder", private.clone()), ("that holds one", ab.to_path_buf())] {
        let Ok(s) = new(&dir.to_string_lossy()) else {
            t.check("a chat in a private folder starts", false, "it did not");
            return;
        };
        let n = log().len();
        let (evs, cards) = say(be, ev, &s, "CHAT research How tall is the Example Tower?", Some(true));
        let l = tools(n);
        t.check(&format!("Look-ups: a folder {} never gets the web, even when it is on for all; the offline library stays", what), cards.is_empty() && l.contains(&"library".to_string()) && !l.contains(&"research".to_string()) && out(n).is_empty() && !got(&evs, &s).contains("321"), format!("{:?} {:?} {:?}", l, out(n), got(&evs, &s)));
    }
    // a project whose folder holds one: its roles work in worktrees elsewhere, so the project's own folder decides
    let p = be.project_create("Holds one", &ab.to_string_lossy(), &json!({"provider": "local", "id": "small"}), None);
    let pid = p.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    be.write_policy_file(&pid);
    let v = be.policies_view(Some(&pid));
    let locked: Vec<&str> = v["list"].as_array().map(|a| a.iter().filter(|x| x["locked"] == json!(true)).map(|x| str_of(x, "key")).collect()).unwrap_or_default();
    let sub = crate::lookup::rules_for(&be.cfg, &crate::core::LiveKind::Sub { pid: pid.clone(), sub: "sub-x".into(), parent: String::new() }, &std::env::temp_dir().join("worktree-elsewhere").to_string_lossy());
    let set = be.project_policy_set(&pid, "localWeb", &json!("on"));
    t.check(
        "Look-ups: a project whose folder holds a private folder has the web locked off for its roles too, and says so under Policies",
        ["localWeb", "onDecline", "webCloud"].iter().all(|k| locked.contains(k)) && sub.web == "off" && sub.library && set.is_err_and(|e| e.contains("locked")),
        format!("{:?} {:?} {}", p, locked, sub.web),
    );
    let _ = be.project_delete(&pid);
    let Ok(s) = new(&ws) else { return };
    let n = log().len();
    let (evs, cards) = say(be, ev, &s, &format!("CHAT research What do the notes in {} say?", private.to_string_lossy().replace('\\', "/")), Some(true));
    t.check("Look-ups: a question that names a private folder is not sent", cards.is_empty() && out(n).is_empty() && got(&evs, &s).contains("came up in it"), format!("{:?} {:?}", out(n), got(&evs, &s)));
    let Ok(s) = new(&ws) else { return };
    let _ = say(be, ev, &s, &format!("CHAT library the notes in {} please", private.display()), None);
    let n = log().len();
    let (evs, cards) = say(be, ev, &s, "CHAT research How tall is the Example Tower?", Some(true));
    t.check("Look-ups: nor does a chat in which a private folder came up", cards.is_empty() && out(n).is_empty() && got(&evs, &s).contains("came up in it"), format!("{:?} {:?}", out(n), got(&evs, &s)));

    let Ok(s) = new(&ws) else { return };
    let n = log().len();
    let (evs, cards) = say(be, ev, &s, &format!("Work on {}.\nCHAT research How tall is the Example Tower?", private.display()), Some(true));
    t.check("Look-ups: not even in the very first turn of the chat", cards.is_empty() && out(n).is_empty() && got(&evs, &s).contains("came up in it"), format!("{:?} {:?}", out(n), got(&evs, &s)));

    // ---- stopping, and switching off
    let m = ev.mark();
    let _ = be.session_prompt(&sid, "CHAT research Now wait for ever");
    let inner = ev.wait(30000, |v| v["t"] == json!("delta") && v["sid"] != json!(sid));
    let _ = be.session_abort(&sid);
    let gone = |be: &Backend| !be.lock().lives.values().any(|l| l.kind == crate::core::LiveKind::Research && l.streaming);
    let end = now_ms() + 15000;
    while !gone(be) && now_ms() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    t.check("Look-ups: Stop on the chat stops its question to the web too", inner.is_some() && gone(be), format!("{:?}", ev.since(m).iter().map(|v| str_of(v, "t").to_string()).collect::<Vec<_>>()));
    std::thread::sleep(Duration::from_millis(500));
    let _ = be.app_policy_set("localWeb", &json!("off"));
    let _ = be.app_policy_set("localLibrary", &json!(false));
    let n = log().len();
    let _ = say(be, ev, &sid, "CHAT ls nothing", Some(true));
    let l = tools(n);
    t.check("Look-ups: what the owner switches off is gone from the model's tools with the next message, in an open chat too", !l.is_empty() && !l.contains(&"research".to_string()) && !l.contains(&"library".to_string()), format!("{:?}", l));
    let _ = be.app_policy_set("localLibrary", &json!(true));
    let _ = be.stop_model();
}

/// `--try-lookups <card id> <question> [<question> ...]`: each question in a chat of its own with a real model, in an empty
/// folder of its own, the web on without cards. Prints what the model looked up, what it was given and what it answered. Few
/// questions: each may cost the free search services a dozen requests from this address. A question written `without=<source>`
/// is none: it leaves that source of the web off for the rest.
pub fn try_real(args: &[String]) -> i32 {
    use std::sync::atomic::Ordering;
    let [card, asks @ ..] = args else {
        println!("--try-lookups <card id> <question> [<question> ...]");
        return 2;
    };
    crate::updates::HOLD.store(true, Ordering::Relaxed);
    let base = std::env::temp_dir().join(format!("vabrik-try-{}", rand_hex(4)));
    let ws = base.join("ws");
    let _ = std::fs::create_dir_all(&ws);
    let real = Config::load(&|k| std::env::var(k).ok());
    let cfg = Config::load(&|k| match k {
        "QD_SESSIONS" => Some(base.join("sessions").to_string_lossy().into()),
        "QD_STATE" => Some(base.join("state").to_string_lossy().into()),
        "QD_WORKSPACE" => Some(ws.to_string_lossy().into()),
        // (the owner's own folders that stay on this PC count here too)
        "QD_LOCAL_ONLY_ROOTS" => Some(real.local_only_roots.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>().join(";")),
        _ => std::env::var(k).ok(),
    });
    let _ = std::fs::create_dir_all(&cfg.sessions_dir);
    // (as-set: with a copy of the owner's own choices, to see that they do what they should)
    let as_set = asks.iter().any(|a| a == "as-set");
    if as_set {
        let _ = std::fs::create_dir_all(&cfg.state_dir);
        for f in ["policies.json", "research.json"] {
            let _ = std::fs::copy(real.state_dir.join(f), cfg.state_dir.join(f));
        }
    }
    let (be, rx) = crate::core::Shared::new(cfg);
    let mut ev = Ev { rx, log: vec![] };
    if as_set {
        println!("web: {}  research: {}", be.policy_effective("")["localWeb"], be.research_settings());
    } else {
        let _ = be.app_policy_set("localWeb", &json!("on"));
    }
    let mut code = 0;
    if let Err(e) = be.start_model(card) {
        println!("the model did not start: {}", e);
        code = 1;
    }
    let end = now_ms() + 600000;
    while code == 0 && be.lock().model.phase != "ready" {
        if now_ms() > end || be.lock().model.phase == "stopped" {
            println!("the model did not get ready: {}", be.lock().model.phase);
            code = 1;
        }
        // (the program's own clock asks this; there is none here)
        be.health_tick();
        std::thread::sleep(Duration::from_millis(500));
    }
    for q in asks.iter().filter(|a| *a != "as-set").take(if code == 0 { usize::MAX } else { 0 }) {
        // (without=<source> and with=<source> before a question)
        if let Some((w, s)) = q.split_once('=').filter(|x| matches!(x.0, "with" | "without")) {
            if let Err(e) = be.research_set(&format!("source:{}", s), &json!(w == "with")) {
                println!("{}", e);
                code = 1;
                break;
            }
            continue;
        }
        println!("\n==== {}", q);
        let Ok(sid) = be.session_new(Some(&ws.to_string_lossy()), None).map(|v| str_of(&v, "id").to_string()) else {
            code = 1;
            break;
        };
        let (m, t0) = (ev.mark(), now_ms());
        if let Err(e) = be.session_prompt(&sid, q) {
            println!("not sent: {}", e);
            code = 1;
            continue;
        }
        let end = now_ms() + 900000;
        while let Some(v) = ev.wait(end.saturating_sub(now_ms()), |v| v["sid"] == json!(sid) && ["approval", "tool_start", "tool_end", "working"].contains(&str_of(v, "t"))) {
            let at = (now_ms() - t0) as f64 / 1000.0;
            match str_of(&v, "t") {
                // (nothing but look-ups goes ahead here)
                "approval" => {
                    println!("{:6.1} s  a card for {}: denied", at, str_of(&v, "tool"));
                    let _ = be.session_approval(&sid, str_of(&v, "reqId"), false);
                }
                "tool_start" => println!("{:6.1} s  {} {}", at, str_of(&v, "name"), v["args"]),
                "tool_end" => println!("{:6.1} s  -> {} characters: {}", at, str_of(&v, "text").chars().count(), str_of(&v, "text").chars().take(1500).collect::<String>()),
                _ if v["on"] == json!(false) => break,
                _ => {}
            }
        }
        let mut a = String::new();
        for v in ev.since(m).iter().filter(|v| v["sid"] == json!(sid)) {
            match str_of(v, "t") {
                "msg_start" => a.clear(),
                "delta" if v["kind"] == json!("text") => a.push_str(str_of(v, "delta")),
                _ => {}
            }
        }
        println!("{:6.1} s  ANSWER\n{}", (now_ms() - t0) as f64 / 1000.0, a.trim());
    }
    let _ = be.stop_model();
    std::thread::sleep(Duration::from_secs(3));
    be.shutdown();
    std::thread::sleep(Duration::from_secs(2));
    // (it holds the key of the model server that ran: gone with the rest)
    let _ = std::fs::remove_dir_all(&base);
    code
}
