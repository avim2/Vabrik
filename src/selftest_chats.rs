// A model and an effort per chat (chats.rs): a chat without a project on every maker's model and on a local one, changed in
// the middle of it; who hears what of the chat; the wait for a model that loads; what may never go to a maker; edits without
// a card; and the numbers that keep a loaded chat and its live events from showing a thing twice. Stand-ins only: the fake
// CLIs (test\fake-*.mjs) and the fake local model (fake.py on 127.0.0.1:8123, and one that is "loaded" on 8125).
use super::{Ev, T, wait_until};
use crate::chain::git;
use crate::chats::PLAIN;
use crate::core::{Backend, Shared};
use crate::util::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

pub fn lines(p: &Path) -> Vec<Value> {
    std::fs::read_to_string(p).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}
fn m(p: &str, id: &str) -> Value {
    json!({"provider": p, "id": id})
}
pub fn claude() -> Value {
    m("claude", "claude-sonnet-5-5")
}
fn codex() -> Value {
    m("codex", crate::codex::MODELS[1].0)
}
fn gemini() -> Value {
    m("gemini", "gemini-4-neon")
}
pub fn local() -> Value {
    m("local", "fake-endpoint")
}

/// the test's Vabrik with every stand-in signed in, two local cards (one answers at once, one is loaded first), and a
/// folder that must stay on this PC (<dir>\ws\h1like)
pub fn desk(ab: &Path, llm: &Path, extra: &[(&'static str, String)]) -> (Backend, std::sync::mpsc::Receiver<Value>, Config) {
    let forced = ab.join("ws").join("h1like");
    let (chome, ahome) = (ab.join("codex-home"), ab.join("agy-home"));
    for d in [&ab.join("cards"), &ab.join("slow"), &forced.join("prog1"), &chome, &ahome, &ab.join("claude-config")] {
        let _ = std::fs::create_dir_all(d);
    }
    let test = crate::util::desk_dir(llm).join("test");
    unsafe {
        for (k, v) in [("FAKE_CLAUDE_LOG", ab.join("claude.jsonl")), ("FAKE_CODEX_LOG", ab.join("codex.jsonl")), ("FAKE_AGY_LOG", ab.join("agy.jsonl")), ("FAKE_AGY_HOME", ahome.clone())] {
            std::env::set_var(k, v);
        }
    }
    let over = desk_env(ab, llm, extra);
    let _ = std::fs::write(ab.join("qwen-mode.on"), "test");
    let mut card: Value = super::fake_card(llm);
    let _ = std::fs::write(ab.join("cards").join("fake-endpoint.json"), card.to_string());
    let _ = std::fs::copy(llm.join(crate::os::rel(r"app\test\fake.py")), ab.join("slow").join("fake.py"));
    let py = crate::os::python_in(&llm).to_string_lossy().into_owned();
    let api = card["api"].take();
    for (id, label, script) in [("loads", "Slow Qwen", ab.join("slow").join("fake.py")), ("breaks", "Broken Qwen", ab.join("slow").join("no-such.py"))] {
        // (a name of its own: a chat's file names a local model as its server does)
        let mut api: Value = api.clone();
        api["modelId"] = json!(format!("fake-{}", id));
        let c = json!({"id": id, "label": label, "description": "loaded first", "kind": "llama-server", "server": {"command": py, "args": ["-X", "utf8", script.to_string_lossy()], "env": {"FAKE_PORT": super::port(8125).to_string()}, "port": super::port(8125)},
            "api": api, "guard": {"budgetChars": 40000}, "roles": ["executor"], "notes": "test only"});
        let _ = std::fs::write(ab.join("cards").join(format!("{}.json", id)), c.to_string());
    }
    for f in [ab.join("claude-config"), chome] {
        let _ = std::fs::write(f.join("fake-signed-in"), "test");
    }
    let _ = std::fs::write(ahome.join("signed-in"), "x");
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    (be, rx, cfg)
}
/// what the test's Vabrik is told of its folders and stand-ins
pub fn desk_env(ab: &Path, llm: &Path, extra: &[(&'static str, String)]) -> HashMap<&'static str, String> {
    let forced = ab.join("ws").join("h1like");
    let test = crate::util::desk_dir(llm).join("test");
    for d in [&ab.join("cards"), &forced.join("prog1"), &ab.join("claude-config"), &ab.join("state")] {
        let _ = std::fs::create_dir_all(d);
    }
    for (f, w) in [(ab.join("claude-config").join("fake-signed-in"), "test"), (ab.join("qwen-mode.on"), "test")] {
        let _ = std::fs::write(f, w);
    }
    let mut over: HashMap<&'static str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    for (k, d) in [("QD_CARDS", "cards"), ("QD_SESSIONS", "sessions"), ("QD_STATE", "state"), ("QD_WORKSPACE", "ws"), ("QD_QWEN_FLAG", "qwen-mode.on"), ("QD_CLAUDE_CONFIG", "claude-config"), ("QD_CODEX_HOME", "codex-home")] {
        over.insert(k, ab.join(d).to_string_lossy().into());
    }
    for (k, f) in [("QD_CLAUDE_BIN", "fake-claude.mjs"), ("QD_CODEX_BIN", "fake-codex.mjs"), ("QD_AGY_BIN", "fake-agy.mjs")] {
        over.insert(k, test.join(f).to_string_lossy().into());
    }
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", forced.to_string_lossy().into());
    for (k, v) in extra {
        over.insert(k, v.clone());
    }
    over
}
pub fn desk_end(be: &Backend, pids: &mut Vec<u32>) {
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(1200));
    unsafe { ["FAKE_CLAUDE_LOG", "FAKE_CODEX_LOG", "FAKE_AGY_LOG", "FAKE_AGY_HOME"].iter().for_each(|k| std::env::remove_var(k)) };
}

pub fn chats_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("chats");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &ab, base)));
    if res.is_err() {
        t.check("chats end-to-end ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}

/// messages that are sent while a model works (queue.rs)
fn queue(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config) {
    let q = |sid: &str| be.chat_view(sid).map(|v| v["queue"].clone()).unwrap_or_default();
    let texts = |v: &Value| v["list"].as_array().into_iter().flatten().map(|m| str_of(m, "text").lines().next().unwrap_or("").to_string()).collect::<Vec<_>>();
    let id = |v: &Value, n: usize| str_of(&v["list"][n], "id").to_string();
    let said = |sid: &str| flat(&be.chat_history(sid).unwrap_or_default()).into_iter().filter(|l| l.starts_with("U ")).map(|l| l[2..].lines().next().unwrap_or("").to_string()).collect::<Vec<_>>();
    let on = |ev: &mut Ev, sid: &str| ev.wait(20000, |v| v["t"] == json!("working") && v["on"] == json!(true) && v["sid"] == json!(sid)).is_some();
    let rest = |sid: &str, n: usize| wait_until(40000, || said(sid).len() >= n && be.chat_history(sid).is_ok_and(|h| h["streaming"] == json!(false)) && be.chat_view(sid).is_ok_and(|v| v["waiting"].is_null()));

    // in order, one turn each, in sight until they go
    let c = be.chat_new(None, None, Some(&claude()), None, None).unwrap_or_default();
    let k = ev.mark();
    let _ = be.chat_send(&c, "Long one\n@sleep 1500\n@say ONE", &[]);
    let w = on(ev, &c);
    let a = be.chat_send(&c, "Second\n@say TWO", &[]);
    let b = be.chat_send(&c, "Third\n@say THREE", &[]);
    let v = q(&c);
    let disk = std::fs::read_to_string(cfg.sessions_dir.join("index.json")).unwrap_or_default().contains("Third");
    let done = rest(&c, 3);
    let l = flat(&be.chat_history(&c).unwrap_or_default());
    let answers = l.iter().filter(|x| x.starts_with("A ")).cloned().collect::<Vec<_>>().join("|");
    t.check(
        "queue: what is sent while a model works stands in sight and on the disk, and goes in order, each as a turn of its own",
        w && a.as_ref().is_ok_and(|r| r["disposition"] == json!("queued")) && b.is_ok() && texts(&v) == ["Second", "Third"] && v["how"] == json!("in") && disk && done && said(&c) == ["Long one", "Second", "Third"] && l.len() == 6 && answers.find("ONE") < answers.find("TWO") && answers.find("TWO") < answers.find("THREE") && q(&c).is_null(),
        format!("{} {:?} {:?} {} disk {} done {} {:?}", w, a, b.err(), v, disk, done, l),
    );
    // (events are only in the log once somebody waited for one)
    ev.wait(5000, |v| v["sid"] == json!(c) && v["t"] == json!("queue") && v["queue"].is_null());
    let evs: Vec<usize> = ev.since(k).iter().filter(|e| e["sid"] == json!(c) && e["t"] == json!("queue")).map(|e| texts(&e["queue"]).len()).collect();
    t.check("queue: every change of it is told to the window and the phones", evs == [1, 2, 1, 0], format!("{:?}", evs));

    // Stop: they stay, and wait for the owner
    let _ = be.chat_send(&c, "Long two\n@sleep 15000\n@say NEVER", &[]);
    on(ev, &c);
    let _ = be.chat_send(&c, "Kept\n@say FOUR", &[]);
    let _ = be.chat_send(&c, "Away\n@say NO", &[]);
    let stop = be.session_abort(&c);
    let calm = wait_until(15000, || be.chat_history(&c).is_ok_and(|h| h["streaming"] == json!(false)));
    std::thread::sleep(Duration::from_millis(1200));
    let v = q(&c);
    let n = said(&c).len();
    let back = be.queue_take(&c, &id(&v, 1));
    let twice = be.queue_take(&c, &id(&v, 1));
    let go = be.queue_now(&c, &id(&v, 0));
    let done = rest(&c, 5);
    let s = said(&c);
    t.check(
        "queue: Stop leaves them where they are; one is taken back with its words, once, and the other goes when the owner says so",
        stop.is_ok() && calm && texts(&v) == ["Kept", "Away"] && n == 4 && back.as_ref().is_ok_and(|b| str_of(b, "text").starts_with("Away")) && twice.is_err() && go.is_ok() && done && s.last().is_some_and(|x| x == "Kept") && !s.contains(&"Away".to_string()) && q(&c).is_null(),
        format!("{:?} {} {} said {} {:?} {:?} {:?} {} {:?}", stop.err(), calm, v, n, back, twice, go.err(), done, s),
    );

    // "Stop and send", for what the maker's program cannot take in between two steps (Gemini's and Devin's: a file): the turn is
    // stopped, this one goes first, the other one after it. (What goes in: selftest_mid.rs)
    let g = be.chat_new(None, None, Some(&gemini()), None, None).unwrap_or_default();
    let file = crate::attach::take_text(cfg, "The herbs: basil, mint, thyme.").map(|a| str_of(&a, "id").to_string());
    let _ = be.chat_send(&g, "Long three\n@sleep 15000\n@say NEVER", &[]);
    on(ev, &g);
    let t0 = now_ms();
    let _ = be.chat_send(&g, "Later\n@say SIX", &[]);
    let _ = be.chat_send(&g, "Now\n@say FIVE", &[file.clone().unwrap_or_default()]);
    let v = q(&g);
    let go = be.queue_now(&g, &id(&v, 1));
    let done = rest(&g, 3);
    let s = said(&g);
    t.check(
        "queue: one with a file can go at once to Gemini: what works is stopped for it, and the rest follows",
        file.is_ok() && v["list"][0]["stop"] == json!(false) && v["list"][1]["stop"] == json!(true) && go.is_ok() && done && s == ["Long three", "Now", "Later"] && now_ms() - t0 < 14000 && q(&g).is_null(),
        format!("{:?} {} {:?} {} {:?} {} ms", file, v, go.err(), done, s, now_ms() - t0),
    );
    let _ = be.session_delete(&g, true);

    // a model on this PC takes it in at its next step, without being stopped
    let l = be.chat_new(None, None, Some(&json!({"provider": "local", "id": "fake-endpoint"})), None, Some(crate::freedom::Freedom::Manual)).unwrap_or_default();
    let _ = be.chat_send(&l, "TOOLWRITE please", &[]);
    let card = ev.wait(40000, |v| v["sid"] == json!(l) && v["t"] == json!("approval"));
    let a = be.chat_send(&l, "And be brief", &[]);
    let v = q(&l);
    let go = be.queue_now(&l, &id(&v, 0));
    let mid = q(&l);
    let held = be.queue_take(&l, &id(&v, 0));
    let k = ev.mark();
    if let Some(c) = &card {
        let _ = be.session_approval(&l, str_of(c, "reqId"), true);
    }
    let done = rest(&l, 2);
    ev.wait(5000, |v| v["sid"] == json!(l) && v["t"] == json!("working") && v["on"] == json!(false));
    let stops = ev.since(k).iter().filter(|v| v["sid"] == json!(l) && v["t"] == json!("working") && v["on"] == json!(false)).count();
    let h = be.chat_history(&l).map(|h| flat(&h)).unwrap_or_default();
    let _ = std::fs::remove_file(be.chat_view(&l).map(|v| std::path::PathBuf::from(str_of(&v, "cwd"))).unwrap_or_default().join("qd-test.txt"));
    t.check(
        "queue: a model on this PC takes it in at its next step, in the same turn, and it stands in the chat once",
        card.is_some() && a.as_ref().is_ok_and(|r| r["disposition"] == json!("queued")) && v["how"] == json!("in") && go.is_ok() && mid["list"][0]["now"] == json!(true) && held.is_err() && done && stops == 1 && said(&l) == ["TOOLWRITE please", "And be brief"] && q(&l).is_null(),
        format!("{} {:?} {} {:?} {} {:?} {} stops {} {:?}", card.is_some(), a, v, go.err(), mid, held, done, stops, h),
    );

    // not without end
    let _ = be.chat_send(&c, "Long four\n@sleep 15000\n@say NEVER", &[]);
    on(ev, &c);
    let r: Vec<bool> = (0..21).map(|i| be.chat_send(&c, &format!("Number {}", i), &[]).is_ok()).collect();
    let v = q(&c);
    let _ = be.session_abort(&c);
    wait_until(15000, || be.chat_history(&c).is_ok_and(|h| h["streaming"] == json!(false)));
    let gone = (0..20).all(|n| be.queue_take(&c, &id(&v, n)).is_ok());
    t.check("queue: twenty wait, the next one is refused with the reason", r[..20].iter().all(|x| *x) && !r[20] && gone && q(&c).is_null(), format!("{:?} {}", r, gone));
}

/// one message and the whole turn that follows it: the events in between
pub fn turn(be: &Backend, ev: &mut Ev, sid: &str, text: &str) -> Result<Vec<Value>, String> {
    let k = ev.mark();
    be.chat_send(sid, text, &[])?;
    match ev.wait(60000, |v| v["sid"] == json!(sid) && (v["t"] == json!("working") && v["on"] == json!(false) || v["t"] == json!("waiting") && v["waiting"]["failed"] == json!(true))) {
        Some(v) if v["t"] == json!("working") => {
            std::thread::sleep(Duration::from_millis(150));
            Ok(ev.since(k).to_vec())
        }
        v => Err(format!("no end: {:?}", v)),
    }
}
/// a chat as lines: what was said, by whom, and the tools' results
pub fn flat(h: &Value) -> Vec<String> {
    let words = |b: &Value| b.as_array().into_iter().flatten().filter(|b| b["type"] == json!("text")).map(|b| str_of(b, "text")).collect::<String>();
    h["history"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|e| match str_of(e, "role") {
            "user" => format!("U {}", str_of(e, "text")),
            "assistant" => format!("A {}", words(&e["blocks"])),
            _ => format!("T {}", str_of(e, "id")),
        })
        .collect()
}
/// ... and what the live events after number `from` make of it, as the window and the phone do
pub fn go_on(mut l: Vec<String>, evs: &[Value], sid: &str, from: u64) -> Vec<String> {
    for e in evs.iter().filter(|e| e["sid"] == json!(sid) && e["seq"].as_u64().is_some_and(|n| n > from)) {
        match str_of(e, "t") {
            "user" => l.push(format!("U {}", str_of(e, "text"))),
            "msg_start" => l.push("A ".into()),
            "delta" if e["kind"] == json!("text") => l.last_mut().unwrap().push_str(str_of(e, "delta")),
            "tool_end" => l.push(format!("T {}", str_of(e, "id"))),
            _ => {}
        }
    }
    l
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path, base: &Path) {
    let ws = ab.join("ws");
    let forced = ws.join("h1like").join("prog1");
    let prompts = |f: &str| lines(&ab.join(f)).into_iter().map(|v| str_of(&v, "prompt").to_string()).collect::<Vec<_>>();
    let to_claude = || prompts("claude.jsonl.prompts");
    let to_codex = || lines(&ab.join("codex.jsonl.rpc")).iter().rev().find(|v| v["m"]["method"] == json!("turn/start")).map(|v| v.to_string()).unwrap_or_default();
    let to_local = || std::fs::read_to_string(base.join("fake").join("requests.jsonl")).unwrap_or_default().lines().last().map(str::to_string).unwrap_or_default();
    let notes = |e: &[Value], x: &str| e.iter().filter(|v| v["t"] == json!("notice") && str_of(v, "text").contains(x)).count();
    let hist = |sid: &str| be.chat_history(sid).unwrap_or_default();

    // ================================================================ the menu
    let c = be.chat_catalogue();
    let l = c["list"].as_array().cloned().unwrap_or_default();
    let mut groups: Vec<&str> = l.iter().map(|r| str_of(r, "group")).collect();
    groups.dedup();
    let row = |id: &str| l.iter().find(|r| r["id"] == json!(id)).cloned().unwrap_or_default();
    t.check(
        "chats: the menu has every model in the order Claude, Gemini, Codex, Devin, this PC, with short names and what a row needs first",
        groups == ["Claude", "Gemini", "Codex", "Devin", "On this PC"] && row("claude-sonnet-5-5")["label"] == json!("Sonnet 5.5") && row("loads")["note"] == json!("loads first") && row("fake-endpoint")["note"] == json!("") && l.iter().all(|r| r["ready"] == json!(true)),
        c.to_string(),
    );
    // the small model that comes with the setup file
    let small = ab.join("cards").join("a-small.json");
    let one = |on_cpu: bool| json!({"id": "a-small", "label": "A small one", "description": "Came along. It is small.", "kind": "llama-server", "device": if on_cpu { "cpu" } else { "gpu" }, "packed": true,
        "server": {"build": "llama.cpp-cpu-b1", "model": "x.gguf", "args": [], "port": super::port(8126)}, "api": {"modelId": "a-small", "contextWindow": 32768, "maxTokens": 4096, "reasoning": false}, "guard": {"budgetChars": 12000}});
    let _ = std::fs::write(&small, one(true).to_string());
    let c = be.chat_catalogue();
    let on = std::fs::remove_file(ab.join("qwen-mode.on"));
    let off = be.chat_catalogue();
    let _ = std::fs::write(ab.join("qwen-mode.on"), "test");
    let ids = |c: &Value| c["list"].as_array().into_iter().flatten().map(|r| str_of(r, "id").to_string()).collect::<Vec<_>>();
    let of = |c: &Value, id: &str| c["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!(id)).cloned().unwrap_or_default();
    t.check(
        "chats: the small model that came with the setup stands last, and answers from the processor also when the graphics card is taken",
        on.is_ok() && ids(&c).last().is_some_and(|x| x == "a-small") && of(&c, "a-small")["note"] == json!("on the processor") && of(&off, "loads")["ready"] == json!(false) && of(&off, "a-small")["ready"] == json!(true),
        format!("{:?} {} {}", ids(&c), of(&c, "a-small"), of(&off, "a-small")),
    );
    let _ = std::fs::remove_file(&small);

    // ================================================================ a new chat is opened by the window and gets its first message at once
    let two = be.chat_new(None, None, Some(&claude()), Some("medium"), None).unwrap_or_default();
    let opens: Vec<_> = (0..4)
        .map(|n| {
            let (be, two) = (be.clone(), two.clone());
            std::thread::spawn(move || if n % 2 == 0 { be.session_open(&two, None).map(|_| 0) } else { be.ensure_live(&two) })
        })
        .collect();
    let opens: Vec<Result<u64, String>> = opens.into_iter().map(|h| h.join().unwrap_or(Err("panic".into()))).collect();
    let n = be.lock().lives.values().filter(|l| l.id.as_deref() == Some(&two)).count();
    let e = turn(be, ev, &two, "First words\n@say HEARD").unwrap_or_default();
    let h = be.chat_history(&two).unwrap_or_default();
    t.check("chats: a chat that is opened four times at one moment has one program, and that one has heard its first message", n == 1 && opens.iter().all(|r| r.is_ok()) && flat(&h).len() == 2, format!("{} programs, {:?}, {:?}, {:?}", n, opens, flat(&h), e));
    let _ = be.session_delete(&two, true);

    // ================================================================ one chat, no project, every maker
    let sid = be.chat_new(None, None, Some(&claude()), Some("medium"), None).unwrap_or_default();
    let before = be.list_sessions().iter().any(|r| r["id"] == json!(sid));
    let e1 = turn(be, ev, &sid, "Please remember the word PLUM-1.\n@say CLAUDE-HEARD-IT");
    let v = be.chat_view(&sid).unwrap_or_default();
    let row = |sid: &str| be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or_default();
    let r = row(&sid);
    let rec = be.project_get(PLAIN).unwrap_or_default();
    let sent = rec["egress"].as_array().into_iter().flatten().filter(|e| e["sid"] == json!(sid) && e["provider"] == json!("claude") && e["decision"] == json!("sent")).count();
    t.check(
        "chats: a chat without any project is answered by Claude with the effort that was chosen; it shows only once it has a message, and what was sent is in a log",
        !before && e1.is_ok() && flat(&hist(&sid)).last().is_some_and(|x| x.contains("CLAUDE-HEARD-IT")) && v["model"]["label"] == json!("Sonnet 5.5") && v["thinking"] == json!("medium") && v["project"].is_null() && r["model"]["label"] == json!("Sonnet 5.5") && r["last"] == json!("CLAUDE-HEARD-IT") && str_of(&r, "title").contains("PLUM-1") && sent >= 1,
        format!("{} {:?} {} {} sent {} hist {:?}", before, e1.err(), v, r, sent, flat(&hist(&sid))),
    );
    t.check("chats: the record behind such chats is not a project", be.projects_list().is_empty() && rec["phoneShow"] == json!(false), be.projects_list().len().to_string());

    let set = be.chat_set(&sid, Some(&codex()), Some("low"), None);
    let e2 = turn(be, ev, &sid, "What was the word?\n@say CODEX-HERE").unwrap_or_default();
    let p2 = to_codex();
    let e3 = turn(be, ev, &sid, "And now?\n@say CODEX-AGAIN").unwrap_or_default();
    let p3 = to_codex();
    t.check(
        "chats: Codex takes the chat over in the middle: it gets what was said as text, once, and one quiet line says so",
        set.as_ref().is_ok_and(|v| v["thinking"] == json!("low") && v["model"]["provider"] == json!("codex")) && p2.contains("PLUM-1") && p2.contains("CLAUDE-HEARD-IT") && notes(&e2, "has the chat so far as text") == 1 && p3.contains("CODEX-AGAIN") && !p3.contains("PLUM-1") && notes(&e3, "so far") == 0,
        format!("{:?} | {} | {} | {}", set, p2.chars().take(600).collect::<String>(), p3.chars().take(300).collect::<String>(), notes(&e2, "so far")),
    );
    let _ = be.chat_set(&sid, Some(&local()), None, None);
    let e4 = turn(be, ev, &sid, "Now the local one: what was the word?");
    let p4 = to_local();
    t.check("chats: a model on this PC reads the whole chat itself", e4.is_ok() && ["PLUM-1", "CLAUDE-HEARD-IT", "CODEX-HERE", "CODEX-AGAIN", "Now the local one"].iter().all(|x| p4.contains(x)), format!("{:?} {}", e4.err(), p4.chars().take(1500).collect::<String>()));
    let _ = be.chat_set(&sid, Some(&claude()), None, None);
    let _ = turn(be, ev, &sid, "Back to you.\n@say CLAUDE-IS-BACK");
    let p5 = to_claude().pop().unwrap_or_default();
    let resumed = lines(&ab.join("claude.jsonl")).last().is_some_and(|v| v["argv"].to_string().contains("--resume"));
    t.check("chats: Claude comes back to its own session and gets only what it missed", resumed && p5.contains("CODEX-HERE") && p5.contains("Now the local one") && !p5.contains("Please remember the word") && !p5.contains("PLUM-1"), format!("{} {}", resumed, p5.chars().take(900).collect::<String>()));
    let _ = be.chat_set(&sid, Some(&gemini()), None, None);
    let e6 = turn(be, ev, &sid, "And you?\n@say GEMINI-TOO");
    let p6 = lines(&ab.join("agy.jsonl")).last().map(|v| v["argv"].to_string()).unwrap_or_default();
    let h = hist(&sid);
    let by: Vec<String> = h["history"].as_array().into_iter().flatten().filter(|e| e["role"] == json!("assistant")).map(|e| str_of(&e["by"], "label").to_string()).collect();
    t.check(
        "chats: Gemini takes it too; the owner sees the whole chat, each reply with the model that gave it",
        e6.is_ok() && p6.contains("PLUM-1") && by == ["Sonnet 5.5", crate::codex::MODELS[1].1, crate::codex::MODELS[1].1, "Fake model (endpoint)", "Sonnet 5.5", "Gemini 4 Neon"] && flat(&h).iter().filter(|x| x.starts_with("U ")).count() == 6 && !flat(&h).iter().any(|x| x.contains("Vabrik: another model")),
        format!("{:?} {:?} {:?}", e6.err(), by, flat(&h)),
    );
    let c = be.chat_catalogue();
    t.check("chats: the next chat begins with the last choice", c["last"]["provider"] == json!("gemini") && be.chat_first(&ws.join("Chats")).is_ok_and(|x| x.0 == gemini()), c["last"].to_string());
    // while a model works, another one is chosen: it answers the next message, and the running turn ends in peace
    let _ = be.chat_set(&sid, Some(&claude()), None, None);
    let k = ev.mark();
    let _ = be.chat_send(&sid, "Take your time.\n@sleep 1500\n@say SLOW-CLAUDE", &[]);
    ev.wait(20000, |v| v["t"] == json!("working") && v["on"] == json!(true) && v["sid"] == json!(sid));
    let _ = be.chat_set(&sid, Some(&codex()), None, None);
    let s = be.chat_send(&sid, "Next one, please.\n@say QUICK-CODEX", &[]);
    let w = ev.wait(5000, |v| v["t"] == json!("waiting") && v["waiting"].is_object());
    ev.wait(60000, |v| v["t"] == json!("delta") && str_of(v, "delta").contains("QUICK-CODEX"));
    ev.wait(20000, |v| v["t"] == json!("working") && v["on"] == json!(false));
    let l = flat(&hist(&sid));
    let n = l.len();
    t.check(
        "chats: another model chosen while one works answers the next message, after the running turn",
        s.as_ref().is_ok_and(|v| v["disposition"] == json!("waiting")) && w.as_ref().is_some_and(|w| str_of(&w["waiting"], "why").contains("when Claude Sonnet 5.5 is done") || str_of(&w["waiting"], "why").contains("when Sonnet 5.5 is done")) && n >= 4 && l[n - 3].contains("SLOW-CLAUDE") && l[n - 2].starts_with("U Next one") && l[n - 1].contains("QUICK-CODEX") && be.chat_view(&sid).is_ok_and(|v| v["waiting"].is_null()),
        format!("{:?} {:?} {:?} {:?}", s, w, l.iter().rev().take(4).collect::<Vec<_>>(), ev.since(k).iter().filter(|v| matches!(str_of(v, "t"), "notice" | "error" | "waiting")).collect::<Vec<_>>()),
    );

    queue(t, be, ev, cfg);
    super::ask_t::asks(t, be, ev, ab);

    // ================================================================ a model that has to be loaded
    let lo = be.chat_new(None, None, Some(&m("local", "loads")), None, None).unwrap_or_default();
    let t0 = now_ms();
    let k = ev.mark();
    let s = be.chat_send(&lo, "Hello slow one", &[]);
    let quick = now_ms() - t0;
    let seen = be.chat_view(&lo).unwrap_or_default();
    let listed = row(&lo);
    let done = ev.wait(60000, |v| v["sid"] == json!(lo) && v["t"] == json!("working") && v["on"] == json!(false)).is_some();
    let evs = ev.since(k).to_vec();
    let at = |f: &dyn Fn(&Value) -> bool| evs.iter().position(|v| v["sid"] == json!(lo) && f(v));
    let (w1, w0, us) = (at(&|v| v["t"] == json!("waiting") && v["waiting"].is_object()), at(&|v| v["t"] == json!("waiting") && v["waiting"].is_null()), at(&|v| v["t"] == json!("user")));
    let note = be.chat_catalogue()["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!("loads")).cloned().unwrap_or_default();
    t.check(
        "chats: a message for a model that is not loaded is accepted at once, waits in sight, and goes out when the model is there",
        s.as_ref().is_ok_and(|v| v["disposition"] == json!("waiting")) && quick < 3000 && str_of(&seen["waiting"], "why").starts_with("Loading Slow Qwen") && seen["waiting"]["text"] == json!("Hello slow one") && listed["status"] == json!("working") && done && w1 < w0 && w0 < us && w1.is_some() && note["now"] == json!(true) && flat(&hist(&lo)).len() == 2,
        format!("{:?} {} ms {} {} done {} {:?} {:?} {:?} {}", s, quick, seen["waiting"], listed["status"], done, w1, w0, us, note),
    );
    let _ = be.stop_model();
    wait_until(10000, || !be.lock().running());
    let k = ev.mark();
    let _ = be.chat_send(&lo, "Never mind", &[]);
    let stop = be.session_abort(&lo);
    let back = ev.wait(5000, |v| v["t"] == json!("waiting") && v["back"].is_object());
    std::thread::sleep(Duration::from_millis(2500));
    t.check("chats: Stop takes a waiting message back, with its words", stop.is_ok() && back.as_ref().is_some_and(|b| b["back"]["text"] == json!("Never mind")) && flat(&hist(&lo)).len() == 2 && !ev.since(k).iter().any(|v| v["t"] == json!("user")), format!("{:?} {:?} {:?}", stop, back, flat(&hist(&lo))));
    // sent, taken back while the model loads, and sent again: it goes once
    let _ = be.stop_model();
    wait_until(10000, || !be.lock().running());
    let k = ev.mark();
    let sent: Vec<bool> = vec![be.chat_send(&lo, "Once only", &[]).is_ok(), be.session_abort(&lo).is_ok(), be.chat_send(&lo, "Once only", &[]).is_ok()];
    let _ = ev.wait(60000, |v| v["sid"] == json!(lo) && v["t"] == json!("working") && v["on"] == json!(false));
    std::thread::sleep(Duration::from_millis(2500));
    let (l, n) = (flat(&hist(&lo)), ev.since(k).iter().filter(|v| v["sid"] == json!(lo) && v["t"] == json!("user")).count());
    t.check("chats: a message that was taken back while its model loads, and sent again, goes once", sent == [true; 3] && n == 1 && l.len() == 4 && l.iter().filter(|x| x.contains("Once only")).count() >= 1, format!("{:?} {} {:?}", sent, n, l));
    let br = be.chat_new(None, None, Some(&m("local", "breaks")), None, None).unwrap_or_default();
    let _ = be.chat_send(&br, "Anyone there?", &[]);
    let bad = ev.wait(60000, |v| v["sid"] == json!(br) && v["t"] == json!("waiting") && v["waiting"]["failed"] == json!(true));
    let _ = be.chat_set(&br, Some(&claude()), None, None);
    let again = turn(be, ev, &br, "@say HERE-I-AM");
    let l = flat(&hist(&br));
    t.check(
        "chats: a model that does not load leaves the message in the chat with the reason; another one gets it with the next",
        bad.as_ref().is_some_and(|b| !str_of(&b["waiting"], "why").is_empty() && b["waiting"]["text"] == json!("Anyone there?")) && again.is_ok() && l.len() == 2 && l[0].contains("Anyone there?") && l[1].contains("HERE-I-AM"),
        format!("{:?} {:?} {:?}", bad, again.err(), l),
    );

    // ================================================================ a project's chat
    let repo = ws.join("proj");
    let _ = std::fs::create_dir_all(&repo);
    let _ = std::fs::write(repo.join("inside.txt"), "inside\n");
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = git(cfg, a, &repo);
    }
    let pid = be.project_create("Shop", &repo.to_string_lossy(), &local(), None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let ps = be.chat_new(Some(&pid), None, None, None, None).unwrap_or_default();
    let no = be.chat_set(&ps, Some(&claude()), None, None);
    let no2 = be.chat_new(Some(&pid), None, Some(&claude()), None, None);
    let near = be.chat_new(None, Some(&repo.join("sub").to_string_lossy()), Some(&claude()), None, None);
    let _ = std::fs::create_dir_all(repo.join("sub"));
    let near2 = be.chat_new(None, Some(&repo.join("sub").to_string_lossy()), Some(&claude()), None, None);
    let says = |r: &Result<Value, String>, x: &str| r.as_ref().is_err_and(|e| e.contains(x));
    t.check(
        "chats: a project that stays on this PC takes no maker's model, in its own chats or in a plain chat in its folder, and says it plainly",
        says(&no, "\"Shop\" stays on this PC, so Claude cannot answer in it") && no2.is_err() && near.is_err() && near2.as_ref().is_err_and(|e| e.contains("not open to Claude")),
        format!("{:?} {:?} {:?}", no, no2, near2),
    );
    let _ = be.project_update(&pid, &json!({"boundary": {"mode": "cloud-ok", "providers": ["claude"]}}));
    let ok = be.chat_set(&ps, Some(&claude()), Some("high"), None);
    let e = turn(be, ev, &ps, "@call board_add {\"title\":\"From a Claude chat\"}\n@say PROJECT-CHAT");
    let p = be.project_get(&pid).unwrap_or_default();
    let r = row(&ps);
    t.check(
        "chats: a project's chat has its own model with the architect's tools; the project's architect stays",
        ok.is_ok() && e.is_ok() && p["board"].to_string().contains("From a Claude chat") && p["architect"]["id"].as_str().or(p["orchestrator"]["id"].as_str()) == Some("fake-endpoint") && r["model"]["label"] == json!("Sonnet 5.5") && says(&be.chat_set(&ps, Some(&codex()), None, None), "Codex"),
        format!("{:?} {:?} {} {} {}", ok.err(), e.err(), p["board"], p["architect"], r["model"]),
    );
    let _ = be.project_update(&pid, &json!({"boundary": {"mode": "local-only", "providers": []}}));
    let n0 = to_claude().len();
    let shut = be.chat_send(&ps, "@say NEVER-SENT", &[]);
    std::thread::sleep(Duration::from_millis(800));
    let lid = be.lock().by_sid.get(&ps).copied().unwrap_or(0);
    let straight = be.egress_check(lid, &json!({"kind": "prompt", "text": "x"}));
    t.check(
        "chats: a project that is closed to a maker later: its open chat sends nothing more",
        shut.as_ref().is_err_and(|e| e.contains("stays on this PC")) && to_claude().len() == n0 && straight["allow"] == json!(false),
        format!("{:?} {} {}", shut, to_claude().len() - n0, straight),
    );

    // ================================================================ folders that stay on this PC
    let f1 = be.chat_new(None, Some(&forced.to_string_lossy()), Some(&claude()), None, None);
    let f2 = be.chat_new(None, Some(&forced.to_string_lossy()), Some(&local()), None, None).unwrap_or_default();
    let f3 = be.chat_set(&f2, Some(&claude()), None, None);
    let f4 = be.chat_new(None, None, Some(&local()), None, None).unwrap_or_default();
    let _ = turn(be, ev, &f4, &format!("Look at {} for me", forced.join("notes.txt").display()));
    let f5 = be.chat_set(&f4, Some(&claude()), None, None);
    // (chosen some other way: the last look before a message goes out)
    be.lock().index["chats"][&f4]["model"] = claude();
    let n0 = to_claude().len();
    let f6 = turn(be, ev, &f4, "@say NEVER");
    t.check(
        "chats: a chat in a folder that must stay here, or in which one came up, is never handed to a maker's model",
        f1.as_ref().is_err_and(|e| e.contains("stays on this PC")) && says(&f3, "stays on this PC") && says(&f5, "came up in this chat") && f6.is_err() && to_claude().len() == n0,
        format!("{:?} {:?} {:?} {:?}", f1, f3, f5, f6),
    );

    // ================================================================ a secret, and edits without a card
    let q = be.chat_new(None, None, Some(&claude()), None, Some(crate::freedom::Freedom::Edits)).unwrap_or_default();
    let n0 = to_claude().len();
    // (this test is part of the program, so the made-up key is put together here: installer\make.py stops at a text shaped like a key)
    let key = ["ghp_", "abcdefghijklmnopqrstuvwxyz0123456789"].concat();
    let _ = be.chat_send(&q, &format!("the key is {key}\n@say NEVER"), &[]);
    let card = ev.wait(20000, |v| v["t"] == json!("approval") && v["sid"] == json!(q));
    let req = card.as_ref().map(|c| str_of(c, "reqId").to_string()).unwrap_or_default();
    let held = to_claude().len() == n0;
    let _ = be.session_approval(&q, &req, false);
    ev.wait(20000, |v| v["t"] == json!("working") && v["on"] == json!(false) && v["sid"] == json!(q));
    t.check("chats: a secret in a chat without a project raises the same card before anything is sent", card.as_ref().is_some_and(|c| c["tool"] == json!("secrets")) && held && to_claude().len() == n0, format!("{:?} {}", card, held));
    let home = ws.join("Chats");
    let cards = |e: &Result<Vec<Value>, String>| e.as_ref().map(|l| l.iter().filter(|v| v["t"] == json!("approval")).count()).unwrap_or(99);
    let a = turn(be, ev, &q, "@write auto.txt no card for this");
    let wrote = home.join("auto.txt").is_file();
    let why = std::cell::RefCell::new(String::new());
    let mut asks = |text: &str, on: crate::freedom::Freedom| {
        let _ = be.chat_set(&q, None, None, Some(on));
        let _ = be.chat_send(&q, text, &[]);
        let c = ev.wait(20000, |v| v["sid"] == json!(q) && (v["t"] == json!("approval") || v["t"] == json!("working") && v["on"] == json!(false)));
        let asked = c.as_ref().is_some_and(|c| c["t"] == json!("approval"));
        if asked {
            *why.borrow_mut() = str_of(c.as_ref().unwrap(), "why").to_string();
            let _ = be.session_approval(&q, str_of(c.as_ref().unwrap(), "reqId"), false);
            ev.wait(20000, |v| v["sid"] == json!(q) && v["t"] == json!("working") && v["on"] == json!(false));
        }
        asked
    };
    // (Claude's adapter does not even ask for the first two: it says no)
    let (edits, auto) = (crate::freedom::Freedom::Edits, crate::freedom::Freedom::Auto);
    let (outside, git_dir, cmd, off) = (asks("@write ../out-of-it.txt x", edits), asks("@write .git/config x", edits), asks("@bash echo hi", edits), asks("@write asked.txt x", crate::freedom::Freedom::Manual));
    t.check(
        "chats: \"edit files without asking\" lets edits in the chat's folder go, and nothing else: nothing is written outside it or in .git, commands still ask; turned off, everything asks",
        cards(&a) == 0 && wrote && cmd && off && !home.join("asked.txt").exists() && !ws.join("out-of-it.txt").exists() && !home.join(".git").exists(),
        format!("cards {} wrote {} outside {} git {} cmd {} off {}", cards(&a), wrote, outside, git_dir, cmd, off),
    );
    // Auto: commands in the folder too; what is never automatic still asks, and the card says why
    let runs = asks("@bash echo hi", auto);
    let (gits, dels, away) = (asks("@bash git status", auto), asks(crate::os::says("@bash del *.*", "@bash rm *"), auto), asks(crate::os::says("@bash type C:\\Windows\\win.ini", "@bash cat /etc/passwd"), auto));
    let last = asks(crate::os::says("@bash taskkill /im no-such-program*", "@bash pkill -f no-such-program"), auto);
    let said = why.borrow().clone();
    t.check(
        "chats: Auto lets a command in the chat's folder go, git's that stay here too; deleting, another folder and ending programs ask, and the card says why",
        !runs && !gits && dels && away && last && said.contains("ends a program"),
        format!("echo asked {} git {} del {} away {} kill {} why {:?}", runs, gits, dels, away, last, said),
    );
    // the same for every maker: a command in the folder runs without a card, and what publishes asks (a chat without a project has no Git
    // page, so there git is a command like any other)
    let push = asks("@bash git push", auto);
    t.check("chats: in Auto a push asks", push, String::new());
    // Auto+: nothing asks, wherever it is; a folder whose work stays on this PC has none
    let plus = crate::freedom::Freedom::Plus;
    let _ = std::fs::write(ws.join("plus.txt"), "x");
    let free = [asks("@bash del plus-gone.txt", plus), asks("@write ../plus.txt over there", plus), asks("@bash git push", plus)];
    let v = be.chat_view(&q).unwrap_or_default();
    let shut = be.chat_set(&f2, None, None, Some(crate::freedom::Freedom::Plus));
    let held = be.chat_view(&f2).unwrap_or_default();
    t.check(
        "chats: Auto+ asks for nothing, also outside the chat's folder; a folder whose work stays on this PC has none, and says so",
        free == [false; 3] && std::fs::read_to_string(ws.join("plus.txt")).is_ok_and(|t| t.contains("over there")) && v["plus"] == json!(true) && shut.as_ref().is_err_and(|e| e.contains("stays on this PC")) && held["noPlus"].is_string() && held["free"] == json!("manual"),
        format!("{:?} {} {} {:?} {}", free, v["free"], v["plus"], shut.err(), held["free"]),
    );
    for (name, model, run, git) in [
        ("Gemini", gemini(), "@bash echo hi-from-auto", "@bash git push"),
        ("Codex", codex(), "@call bash {\"command\": \"echo hi-from-auto\"}", "@call bash {\"command\": \"git push\"}"),
        ("a model on this PC", local(), "TOOLBASH please", "TOOLGITPUSH please"),
    ] {
        let s = be.chat_new(None, None, Some(&model), None, Some(auto)).unwrap_or_default();
        let a = turn(be, ev, &s, run);
        let ran = a.as_ref().is_ok_and(|l| l.iter().any(|v| v["t"] == json!("tool_end") && v["isError"] != json!(true)));
        let _ = be.chat_send(&s, git, &[]);
        let card = ev.wait(20000, |v| v["sid"] == json!(s) && (v["t"] == json!("approval") || v["t"] == json!("working") && v["on"] == json!(false))).unwrap_or_default();
        let _ = be.session_approval(&s, str_of(&card, "reqId"), false);
        ev.wait(20000, |v| v["sid"] == json!(s) && v["t"] == json!("working") && v["on"] == json!(false));
        t.check(
            &format!("chats: {}: Auto lets a command in the folder run without a card, and a push asks with the reason", name),
            cards(&a) == 0 && ran && card["t"] == json!("approval") && str_of(&card, "why").contains("git"),
            format!("cards {} ran {} {} {:?}", cards(&a), ran, card, a.err()),
        );
    }
    // a spoken yes or no answers a card only where the owner switched that on, and then only plain words for one card that was there before
    #[cfg(feature = "voice")]
    {
        let _ = be.chat_set(&q, None, None, Some(crate::freedom::Freedom::Manual));
        let set = |on: bool| crate::voice::Settings { cards: on, ..crate::voice::Settings::load(&be.cfg.state_dir) }.save(&be.cfg.state_dir).is_ok();
        let mut waits = |text: &str| {
            let _ = be.chat_send(&q, text, &[]);
            ev.wait(20000, |v| v["t"] == json!("approval") && v["sid"] == json!(q)).is_some()
        };
        let there = waits("@bash echo spoken");
        let later = now_ms() + 5000;
        let off = be.voice_card(&q, "Yes.", later, None);
        let on = set(true);
        let (noise, always, early, words) = (be.voice_card(&q, "Okay.", later, None), be.voice_card(&q, "Always allow.", later, None), be.voice_card(&q, "Yes.", now_ms() - 60_000, None), be.voice_card(&q, "What is this for?", later, None));
        let still = be.lock().live_by_sid(&q).is_some_and(|l| l.pending.len() == 1);
        let yes = be.voice_card(&q, "Yes, allow it.", later, None);
        drop(waits);
        let went = ev.wait(20000, |v| v["sid"] == json!(q) && v["t"] == json!("tool_end")).is_some_and(|v| v["isError"] != json!(true));
        ev.wait(20000, |v| v["sid"] == json!(q) && v["t"] == json!("working") && v["on"] == json!(false));
        t.check(
            "chats: a spoken yes answers no card at first; switched on, a plain yes does, noise, \"always\", other words and a yes from before the card do not",
            there && off.is_none() && on && matches!(noise, Some(Err(_))) && matches!(always, Some(Err(_))) && matches!(early, Some(Err(_))) && words.is_none() && still && matches!(yes, Some(Ok("Allowed."))) && went,
            format!("{} {:?} {:?} {:?} {:?} {:?} {} {:?} {}", there, off, noise, always, early, words, still, yes, went),
        );
        // one that would change Vabrik itself says so and is not for the voice, nor for a mode that asks for nothing
        let _ = be.chat_set(&q, None, None, Some(crate::freedom::Freedom::Plus));
        let own = be.cfg.state_dir.join("mine.txt").to_string_lossy().replace('\\', "/");
        let _ = be.chat_send(&q, &format!("@write {} x", own), &[]);
        let c = ev.wait(20000, |v| v["t"] == json!("approval") && v["sid"] == json!(q)).unwrap_or_default();
        let said = be.voice_card(&q, "Yes.", now_ms() + 5000, None);
        let _ = be.session_approval(&q, str_of(&c, "reqId"), false);
        ev.wait(20000, |v| v["sid"] == json!(q) && v["t"] == json!("working") && v["on"] == json!(false));
        let _ = set(false);
        t.check("chats: what would change Vabrik itself has a card in Auto+ too, with what that means, and needs a click", str_of(&c["own"], "title").contains("Vabrik") && !str_of(&c["own"], "text").is_empty() && matches!(said, Some(Err(_))) && !Path::new(&own).exists(), format!("{} {:?}", c, said));
    }
    // a card that waits goes ahead when its chat gets Auto; the same card in a folder that has no Auto cannot
    let _ = be.chat_set(&q, None, None, Some(crate::freedom::Freedom::Manual));
    let _ = be.chat_send(&q, "@bash echo waited", &[]);
    let c = ev.wait(20000, |v| v["t"] == json!("approval") && v["sid"] == json!(q));
    let k = ev.mark();
    let v = be.chat_set(&q, None, None, Some(auto));
    let on = ev.wait(20000, |v| v["sid"] == json!(q) && v["t"] == json!("working") && v["on"] == json!(false)).is_some();
    let went = ev.since(k).iter().any(|v| v["t"] == json!("tool_end") && v["isError"] != json!(true));
    let shut = be.chat_set(&f2, None, None, Some(auto));
    let held = be.chat_view(&f2).unwrap_or_default();
    t.check(
        "chats: a card that waits goes ahead when its chat is set to Auto; a folder whose work stays on this PC has no Auto, and says so",
        c.is_some() && v.is_ok_and(|v| v["free"] == json!("auto")) && on && went && shut.as_ref().is_err_and(|e| e.contains("stays on this PC")) && held["noAuto"].is_string() && held["free"] == json!("manual"),
        format!("card {} on {} went {} {:?} {}", c.is_some(), on, went, shut.err(), held["free"]),
    );
    // after some cards allowed by hand, a card that Auto would not have shown offers it, and the press there sets it
    let _ = be.chat_set(&q, None, None, Some(crate::freedom::Freedom::Manual));
    let mut offers = vec![];
    for n in 0..6 {
        let _ = be.chat_send(&q, &format!("@bash echo by hand {}", n), &[]);
        let Some(c) = ev.wait(20000, |v| v["t"] == json!("approval") && v["sid"] == json!(q)) else { break };
        offers.push(c["freer"] == json!(true));
        if n < 5 {
            let _ = be.session_approval(&q, str_of(&c, "reqId"), true);
            let _ = ev.wait(20000, |v| v["sid"] == json!(q) && v["t"] == json!("working") && v["on"] == json!(false));
        }
    }
    let set = be.freedom_from_card(&q);
    let on = ev.wait(20000, |v| v["sid"] == json!(q) && v["t"] == json!("working") && v["on"] == json!(false)).is_some();
    t.check(
        "chats: after five cards allowed by hand the next one offers to ask less; the press sets the chat to Auto and the card goes ahead",
        offers == [false, false, false, false, false, true] && set.as_ref().is_ok_and(|v| v["free"] == json!("auto")) && on && be.freedom_all() == crate::freedom::Freedom::Manual,
        format!("{:?} {:?} {}", offers, set.err(), on),
    );
    let _ = be.chat_set(&q, None, None, Some(edits));
    let lf = be.chat_new(None, None, Some(&local()), None, Some(crate::freedom::Freedom::Edits)).unwrap_or_default();
    let a = turn(be, ev, &lf, "TOOLWRITE please");
    let _ = std::fs::remove_file(home.join("qd-test.txt")).is_ok();
    let two = be.chat_set(&lf, None, None, Some(crate::freedom::Freedom::Manual)).is_ok();
    let _ = be.chat_send(&lf, "TOOLWRITE2 please", &[]);
    let c = ev.wait(20000, |v| v["sid"] == json!(lf) && (v["t"] == json!("approval") || v["t"] == json!("working") && v["on"] == json!(false)));
    let asked = c.as_ref().is_some_and(|c| c["t"] == json!("approval"));
    if asked {
        let _ = be.session_approval(&lf, str_of(c.as_ref().unwrap(), "reqId"), true);
        ev.wait(20000, |v| v["sid"] == json!(lf) && v["t"] == json!("working") && v["on"] == json!(false));
    }
    t.check("chats: the same for a model on this PC", cards(&a) == 0 && two && asked, format!("{} {} {:?}", cards(&a), asked, a.err()));

    // ================================================================ nothing twice, nothing missing: every maker
    for (name, model, text) in [
        ("Claude", claude(), "@say one\n@parallel a.txt b.txt\n@sleep 120\n@say two"),
        ("Codex", codex(), "@call no_such_tool {}\n@sleep 120\n@say two"),
        ("Gemini", gemini(), "@read auto.txt\n@say two"),
        ("a model on this PC", local(), "TOOLPLEASE look"),
    ] {
        let s = be.chat_new(None, None, Some(&model), None, None).unwrap_or_default();
        let _ = turn(be, ev, &s, "@say first");
        let k = ev.mark();
        let shots = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (b, s2, sh, st) = (be.clone(), s.clone(), shots.clone(), stop.clone());
        let job = std::thread::spawn(move || {
            while !st.load(std::sync::atomic::Ordering::SeqCst) {
                if let Ok(h) = b.chat_history(&s2) {
                    sh.lock().unwrap().push(h);
                }
                std::thread::sleep(Duration::from_millis(4));
            }
        });
        for i in 0..3 {
            let _ = turn(be, ev, &s, &format!("round {}\n{}", i, text));
        }
        std::thread::sleep(Duration::from_millis(300));
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = job.join();
        while let Ok(v) = ev.rx.try_recv() {
            ev.log.push(v);
        }
        let end = flat(&hist(&s));
        let evs = ev.since(k).to_vec();
        let shots = shots.lock().unwrap();
        let wrong: Vec<String> = shots.iter().filter_map(|h| Some(go_on(flat(h), &evs, &s, h["seq"].as_u64()?)).filter(|g| *g != end).map(|g| format!("seq {} -> {:?}", h["seq"], g))).collect();
        let mid = shots.iter().filter(|h| h["history"].as_array().is_some_and(|a| a.last().is_some_and(|e| e["partial"] == json!(true)))).count();
        t.check(
            &format!("chats: a chat loaded at any moment and its live events after it make the chat, nothing twice and nothing missing ({})", name),
            shots.len() > 20 && wrong.is_empty() && end.len() >= 8,
            format!("{} of {} loads wrong, {} in the middle of a reply; end {:?}; first wrong {:?}", wrong.len(), shots.len(), mid, end, wrong.first()),
        );
    }

    // ================================================================ edits without a card, for every chat at once
    let _ = be.chat_set(&q, None, None, Some(crate::freedom::Freedom::Edits));
    let _ = be.chat_set(&lf, None, None, Some(crate::freedom::Freedom::Manual));
    let auto = |id: &str| (be.chat_view(id).map(|v| v["auto"] == json!(true)).unwrap_or(false), be.list_sessions().iter().any(|r| r["id"] == json!(id) && r["auto"] == json!(true)));
    be.freedom_everywhere(crate::freedom::Freedom::Edits);
    let on = (auto(&q), auto(&lf));
    be.freedom_everywhere(crate::freedom::Freedom::Manual);
    let off = (auto(&q), auto(&lf));
    let _ = be.chat_send(&q, "@write asked-again.txt x", &[]);
    let c = ev.wait(20000, |v| v["sid"] == json!(q) && (v["t"] == json!("approval") || v["t"] == json!("working") && v["on"] == json!(false)));
    let asked = c.as_ref().is_some_and(|c| c["t"] == json!("approval"));
    if asked {
        let _ = be.session_approval(&q, str_of(c.as_ref().unwrap(), "reqId"), false);
        ev.wait(20000, |v| v["sid"] == json!(q) && v["t"] == json!("working") && v["on"] == json!(false));
    }
    t.check(
        "chats: \"ask before edits in every chat\" also holds for a chat that had a yes of its own; \"let every chat edit\" leaves one that was set to ask; the list says the same as the chat",
        on == ((true, true), (false, false)) && off == ((false, false), (false, false)) && asked && !home.join("asked-again.txt").exists(),
        format!("{:?} {:?} asked {}", on, off, asked),
    );

    // ================================================================ kept: a chat opens again as it was
    let _ = be.chat_set(&sid, Some(&claude()), Some("max"), Some(crate::freedom::Freedom::Edits));
    if let Some(l) = be.lock().by_sid.get(&sid).copied() {
        crate::core::close_live(&mut be.lock(), l);
    }
    let o = be.session_open(&sid, None).unwrap_or_default();
    let v = be.chat_view(&sid).unwrap_or_default();
    t.check("chats: a chat keeps its model, effort and switch when it is closed and opened again", o["thinking"] == json!("max") && v["thinking"] == json!("max") && v["auto"] == json!(true) && v["model"]["id"] == claude()["id"], format!("{} {}", o["thinking"], v));
    // ================================================================ an empty chat is nowhere but in its child
    let empty = be.session_new(None, None).map(|v| str_of(&v, "id").to_string());
    let e = empty.clone().unwrap_or_default();
    let live = |s: &str| be.lock().by_sid.contains_key(s);
    std::thread::sleep(std::time::Duration::from_millis(1700));
    let _ = be.context_set(true, 80);
    let stays = live(&e) && be.session_open(&e, None).is_ok();
    let sent = be.chat_send(&e, "@say FIRST", &[]);
    let said = wait_until(20000, || be.chat_history(&e).is_ok_and(|h| flat(&h).len() >= 2 && h["streaming"] == json!(false)));
    std::thread::sleep(std::time::Duration::from_millis(1700));
    let _ = be.context_set(true, 80);
    let closed = !live(&e);
    let again = be.session_open(&e, None);
    t.check(
        "chats: a chat without a word in it is not closed behind the owner's back; one with words is, and opens again",
        stays && sent.is_ok() && said && closed && again.is_ok(),
        format!("{:?} stays {} sent {:?} said {} closed {} again {:?}", empty, stays, sent.err(), said, closed, again.err()),
    );
    let _ = be.session_delete(&e, true);
    let ix = read_json(&cfg.sessions_dir.join("index.json")).unwrap_or_default();
    let _ = be.session_delete(&sid, true);
    let ix2 = read_json(&cfg.sessions_dir.join("index.json")).unwrap_or_default();
    t.check("chats: a deleted chat leaves no settings behind", ix["chats"][&sid]["model"].is_object() && ix2["chats"][&sid].is_null(), "");
    let _ = wait_until(3000, || !be.lock().running());
}
