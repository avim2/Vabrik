// Updates (updates.rs) with a stand-in tool (test\fake-updates.py): no network, no download, no model. What is checked is
// Vabrik's side: what may run by itself and when, one thing at a time, a model start comes first, stopping ends every
// process of the run, and the CLI models the owner adds. The real tool has its own test (updates\updates_test.py).
use super::{T, wait_until};
use crate::core::{Backend, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

fn until(ms: u64, f: impl Fn() -> bool) -> bool {
    let end = now_ms() + ms;
    while !f() {
        if now_ms() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}
fn alive(pid: u64) -> bool {
    crate::os::programs().iter().any(|p| p.0 as u64 == pid)
}
pub fn updates_e2e(t: &mut T, llm: &Path, base: &Path) {
    let root = base.join("updates-t");
    let _ = std::fs::create_dir_all(root.join("state"));
    let tool = std::env::current_exe().ok().and_then(|e| e.ancestors().map(|d| d.join("test").join("fake-updates.py")).find(|p| p.is_file())).unwrap_or_default();
    let mut over: HashMap<&str, String> = HashMap::new();
    for (k, v) in [("QD_TEST", "1".to_string()), ("QD_GUARD_IMAGE", "no-such-llama-server.exe".into()), ("QD_CLAUDE_AUTOCHECK", "0".into())] {
        over.insert(k, v);
    }
    for (k, p) in [("QD_CARDS", base.join("cards")), ("QD_SESSIONS", root.join("sessions")), ("QD_STATE", root.join("state")), ("QD_WORKSPACE", root.join("ws")), ("QD_QWEN_FLAG", root.join("qwen-mode.on")), ("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")))] {
        over.insert(k, p.to_string_lossy().into());
    }
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, _rx): (Backend, _) = Shared::new(cfg.clone());
    let flag = root.join("qwen-mode.on");
    let log = || -> Vec<Value> { std::fs::read_to_string(root.join(crate::os::rel(r"state\updates\fake-log.jsonl"))).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() };
    let free = || be.updates_job().is_null();

    t.check("updates: without its tool nothing runs and the page says so", be.updates_view()["missing"] == json!(true) && be.updates_run(&["check"], false, false, "x").is_err(), "");
    unsafe { std::env::set_var("QD_UPDATES_PY", &tool) };
    let r = be.updates_run(&["check"], false, false, "Checking");
    let ok = r.is_ok() && until(20000, free);
    let v = be.updates_view();
    let l = log();
    t.check("updates: a check runs and its result shows", ok && v["checked"]["engine"].is_u64() && v["engine"]["latest"]["tag"] == json!("b200"), format!("{:?} {}", r, v["checked"]));
    t.check("updates: the tool gets Vabrik's cards, a pipe to watch, and no keys or tokens", l.first().is_some_and(|x| x["watch"] == json!("1") && str_of(x, "cards").ends_with("cards") && x["keys"] == json!([])), format!("{:?}", l.first()));
    t.check("updates: the models already offered are written down for the check", crate::util::read_json(&root.join(crate::os::rel(r"state\updates\known.json"))).is_some_and(|k| k.to_string().contains("claude-opus")), "");

    // settings
    let bad = be.updates_set("when", &json!("now")).is_err() && be.updates_set("publishers", &json!([])).is_err();
    let s = be.updates_set("monthlyGb", &json!(100)).map(|v| v["settings"].clone());
    t.check("updates: settings are checked and kept; only what the owner set is written", bad && s.as_ref().is_ok_and(|s| s["monthlyGb"] == json!(100) && s["when"] == json!("away")) && read_json(&root.join(crate::os::rel(r"state\updates\settings.json"))) == Some(json!({"monthlyGb": 100})), format!("{:?}", s));

    // a failure is shown
    let _ = be.updates_run(&["install", "pi"], false, false, "Updating Pi");
    until(20000, free);
    t.check("updates: a failed update says why", be.updates_view()["error"].as_str().unwrap_or("").contains("1.10.0 stays"), be.updates_view()["error"].to_string());

    // a model the owner found, from the phone: by a link and nothing else, and only what the page shows can be taken
    let who = crate::phonefiles::Who { fp: "test", key: "test", cid: 0 };
    let page = || be.set_page("own", "").unwrap_or_default();
    let press = |k: &str, v: Value| be.set_do(&who, "own", "", k, &v, None).map(|_| ());
    let places = ["/home/x/My-7B-Q4_K_M.gguf", "~/x.gguf", "file:///home/x.gguf", r"D:\models\My-7B-Q4_K_M.gguf", "D:/models/x.gguf", r"\\pc\share\x.gguf", "//pc/share/x.gguf", "file:///D:/x.gguf", "\"D:/models/x.gguf\"", "../x.gguf", "x"];
    let n0 = log().len();
    let shut: Vec<&str> = places.into_iter().filter(|p| press("link", json!(p)).is_ok()).collect();
    t.check("updates: a phone cannot ask about a file or a place on this PC", shut.is_empty() && log().len() == n0, format!("let through {:?}", shut));
    let r = press("link", json!("https://huggingface.co/Good/Comet-14B-GGUF"));
    let p = (r.is_ok() && until(20000, free)).then(page).unwrap_or_default();
    t.check("updates: a link from the phone is looked at, and each file says how it would run", p.to_string().contains("take:3") && p.to_string().contains("Suits this PC best") && !p.to_string().contains("take:0"), format!("{:?} {}", r, p));
    let s = p.to_string();
    t.check("updates: the button says what comes down, and one that is in the list already has none", s.contains("Download 8.6 GB and set up") && s.contains("in your list") && s.contains("Space on the drive") && s.contains("112 GB free of 931 GB") && !s.contains("take:4\"") && press("take:9", Value::Null).is_err(), &s);
    t.check("updates: what is not on the page cannot be taken", press("take:9", Value::Null).is_err() && press("see:0", Value::Null).is_err() && press("own-folder", Value::Null).is_err(), "");
    let r = press("link", json!("huggingface.co/Painter/Z-Image-Turbo-GGUF"));
    let p = (r.is_ok() && until(20000, free)).then(page).unwrap_or_default().to_string();
    t.check("updates: one that makes pictures can be set up from the phone too, and it says what comes with it", p.contains("take:0") && p.contains("makes pictures (Z-Image Turbo)") && p.contains("come with it (2.8 GB)"), format!("{:?} {}", r, p));
    let _ = be.updates_run(&["own", crate::os::says(r"D:\models\My-7B-Q4_K_M.gguf", "/srv/models/My-7B-Q4_K_M.gguf")], false, false, "Looking");
    until(20000, free);
    let _ = be.updates_run(&["own-folder"], false, false, "Looking");
    until(20000, free);
    let (v, p) = (be.updates_view(), page());
    t.check("updates: a file of this PC and its place never show on the phone", v["own"]["look"]["path"].is_string() && v["own"]["loose"].is_array() && !p.to_string().contains("My-7B") && !p.to_string().contains("models\\") && !p.to_string().contains("models/") && press("take:0", Value::Null).is_err(), p.to_string());

    // the models of this PC: what each takes, and Delete, from the phone too. Never by a place, never while one is at work
    // (the list, the page of each model, and what came out at the companies)
    let page = || {
        let each = be.updates_view()["local"].as_array().into_iter().flatten().map(|m| format!("one:{}", str_of(m, "key"))).collect::<Vec<_>>();
        ["models", "accounts", "updates"].into_iter().map(String::from).chain(each).map(|p| be.set_page(&p, "").unwrap_or_default().to_string()).collect::<Vec<_>>().join("\n")
    };
    let press = |k: &str| be.set_do(&who, &format!("one:{}", k.trim_start_matches("away:")), "", k, &Value::Null, None).map(|_| ());
    be.lock().index["chats"]["c-away"] = json!({"model": {"provider": "local", "id": "fake-endpoint"}});
    let (p, v) = (page(), be.updates_view());
    t.check("updates: a model that Vabrik brings along is not offered as a new one", v["newModels"].as_array().is_some_and(|a| a.len() == 1) && !p.contains("Claude Opus 5.6") && p.contains("Make a favorite"), &p);
    t.check("updates: each model of this PC shows how much it takes, what goes with it and who uses it", p.contains("15.7 GB") && p.contains("With it goes: Glimmer 1.5, four sessions.") && p.contains("shares 1.7 GB with another model") && p.contains("Used by 1 chat;") && p.contains("No model in your list uses this file") && p.contains("112 GB free of 931 GB"), &p);
    t.check("updates: and no place on this PC", !p.contains("models\\") && !p.contains("models/") && !p.contains(".gguf\",\"cards"), &p);
    // whose settings each model uses, and changing them from the phone (sets.rs)
    {
        let sets = |id: &str| be.set_page(&format!("sets:{}", id), "").map(|p| p.to_string()).unwrap_or_else(|e| e);
        let put = |id: &str, k: &str, v: Value| be.set_do(&who, &format!("sets:{}", id), "", k, &v, None).map(|_| ());
        let last = || log().last().map(|x| x["args"].clone()).unwrap_or_default();
        let (p0, s0) = (page(), sets("fake-a"));
        t.check("updates: a model says whose settings it uses, and that its maker recommends others", p0.contains("sets:fake-a") && p0.contains("its maker recommends others") && s0.contains("Its maker recommends temperature 0.6") && s0.contains("\"value\":\"usual\"") && s0.contains("\"n:repeat_penalty\""), &s0);
        let r = put("fake-a", "whose", json!("maker"));
        let marked = be.cap_at.lock().unwrap().contains_key("card:fake-a");
        let s1 = sets("fake-a");
        t.check("updates: one tap takes the maker's settings, and an open chat gets them with its next message", r.is_ok() && marked && last() == json!(["settings", "fake-a", "maker"]) && s1.contains("\"value\":\"maker\"") && !page().contains("its maker recommends others"), format!("{:?} {} {}", r, last(), s1));
        let r = put("fake-a", "n:temperature", json!("0,3"));
        let s2 = sets("fake-a");
        t.check("updates: a number that is changed makes them the owner's own, and keeps the others", r.is_ok() && last() == json!(["settings", "fake-a", "own", "temperature=0.3", "top_p=0.95", "top_k=64"]) && s2.contains("\"value\":\"hand\""), format!("{:?} {} {}", r, last(), s2));
        let n = log().len();
        let (word, far, none) = (put("fake-a", "n:temperature", json!("warm")), put("fake-a", "n:temperature", json!("9")), put("fake-endpoint", "whose", json!("maker")));
        let shut = [put("gone", "whose", json!("maker")), put("fake-a", "whose", json!("cool")), put("fake-a", "n:cmd", json!("1")), put("", "whose", json!("usual"))].iter().all(|r| r.is_err());
        t.check("updates: a word, a number out of reach and a maker who says nothing are told, and change nothing", word.as_ref().is_err_and(|e| e == "Temperature needs a number.") && far.as_ref().is_err_and(|e| e == "Temperature goes from 0 to 2.") && none.as_ref().is_err_and(|e| e.contains("names no settings")) && shut && log().len() == n + 2 && sets("fake-a") == s2, format!("{:?} {:?} {:?} {}", word, far, none, log().len() - n));
        let r = be.model_sets("fake-a", "usual", &[]);
        t.check("updates: and back to the usual ones", r.is_ok() && sets("fake-a").contains("\"value\":\"usual\""), format!("{:?}", r));
    }
    let n0 = log().len();
    let odd: Vec<&str> = ["away:", "away:Fake model", "away:models\\three\\three.gguf", "away:0"].into_iter().filter(|k| press(k).is_ok()).collect();
    be.sched.m.lock().unwrap().leases.insert("fake-endpoint".into(), 1);
    let busy = press("away:bbbb000011112222");
    be.sched.m.lock().unwrap().leases.clear();
    t.check("updates: a model is deleted only by its own row, and never while it is at work", odd.is_empty() && busy.as_ref().is_err_and(|e| e.contains("Fake model is at work right now")) && log().len() == n0, format!("{:?} {:?}", odd, busy));
    {
        let mut c = be.lock();
        (c.model.phase, c.model.kind, c.model.card_id) = ("ready".into(), Some("endpoint".into()), Some("fake-endpoint".into()));
    }
    let said = page().contains("Loaded right now");
    let r = press("away:bbbb000011112222");
    let ok = r.is_ok() && until(20000, free);
    let (p, l) = (page(), log());
    t.check("updates: one that is loaded is unloaded first, then it goes, and the page has the room it left", said && ok && !be.lock().running() && l.last().is_some_and(|x| x["args"] == json!(["away", "bbbb000011112222"])) && !p.contains("Fake model\"") && p.contains("117 GB free of 931 GB") && p.contains("was deleted, 5.0 GB"), format!("{:?} {:?} {}", r, l.last(), p));
    be.lock().index["chats"].as_object_mut().map(|o| o.remove("c-away"));

    // what may happen by itself
    let set = |k: &str, v: Value| be.updates_set(k, &v).map(|v| v["settings"].clone()).unwrap_or(json!({}));
    let s = set("when", json!("always"));
    t.check("updates: model mode off, so no test, by itself or by hand", be.updates_allow(&s) == "check,download,install" && be.updates_run(&["trial", "engine"], false, true, "x").is_err_and(|e| e.contains("model mode")), be.updates_allow(&s));
    std::fs::write(&flag, "").ok();
    be.refresh_guard();
    let a1 = be.updates_allow(&s);
    let s = set("when", json!("ask"));
    let a2 = be.updates_allow(&s);
    let s = set("when", json!("away"));
    let s2 = { let mut x = s.clone(); x["awayMinutes"] = json!(600000); x };
    let a3 = be.updates_allow(&s2);
    be.runs_force_active(true);
    let s = set("when", json!("always"));
    let a4 = be.updates_allow(&s);
    be.runs_force_active(false);
    let s = set("check", json!(false));
    let a5 = be.updates_allow(&s);
    set("check", json!(true));
    t.check(
        "updates: tests by themselves only as the owner set; nothing is replaced while roles work; off is off",
        a1 == "check,download,install,trial" && a2 == "check,download,install" && a3 == "check,download,install" && a4 == "check,download" && a5.is_empty(),
        format!("{} | {} | {} | {} | {}", a1, a2, a3, a4, a5),
    );

    // "Make it faster": a search on the graphics card, started by hand; its result stands beside the settings (tune.py)
    {
        let sets = |id: &str| be.set_page(&format!("sets:{}", id), "").map(|p| p.to_string()).unwrap_or_else(|e| e);
        let put = |id: &str| be.set_do(&who, &format!("sets:{}", id), "", "faster", &json!(true), None).map(|_| ());
        until(20000, free);
        let s0 = sets("fake-a");
        let shut = put("fake-endpoint").is_err_and(|e| e.contains("cannot be made faster"));
        let r = put("fake-a");
        let went = wait_until(20000, || sets("fake-a").contains("thinking 147, code 161, text 102 tokens per second"));
        until(20000, free);
        let s1 = sets("fake-a");
        let asked = log().iter().any(|x| x["args"] == json!(["tune", "fake-a"]));
        t.check("updates: a model is made faster by one press, and says how fast it is now", s0.contains("Make it faster") && !sets("fake-endpoint").contains("Make it faster") && shut && r.is_ok() && went && asked && s1.contains("Before and now: thinking 128 -> 147") && s1.contains("Try again for faster"), format!("{:?} {} {}", r, asked, s1));
    }

    // by itself: one thing after another, then it waits
    std::fs::remove_file(&flag).ok();
    let n0 = log().len();
    be.updates_tick();
    until(20000, free);
    std::thread::sleep(Duration::from_millis(3200));
    be.updates_tick();
    until(20000, free);
    std::thread::sleep(Duration::from_millis(3200));
    be.updates_tick();
    std::thread::sleep(Duration::from_millis(300));
    let l = log();
    t.check("updates: by itself it goes on while there is something to do, then leaves it for a while", l.len() == n0 + 2 && l[n0]["args"] == json!(["auto", "check,download,install"]), format!("{} {:?}", n0, &l[n0.min(l.len())..]));

    // work that only waits for the owner does not hold updates back; running work does
    let put = |st: &str, kind: &str| {
        be.lock().projects.recs.insert("p-upd".into(), json!({"id": "p-upd", "name": "Shop", "subs": [{"id": "x", "role": "coder", "kind": kind, "status": st}]}));
        be.runs_busy()
    };
    let (idle, signoff, busy) = (put("waiting", ""), put("working", "dispatch"), put("working", ""));
    be.lock().projects.recs.remove("p-upd");
    t.check("updates: only running work holds a test back, and it is named", idle.is_none() && signoff.is_none() && busy.as_deref() == Some("coder is working in Shop"), format!("{:?} {:?} {:?}", idle, signoff, busy));

    // a test holds the card; the owner's model start comes first
    std::fs::write(&flag, "").ok();
    be.updates_tick();
    let on = until(20000, || be.updates_job()["pct"] == json!(37)) && be.updates_testing();
    let child = log().iter().rev().find_map(|x| x["child"].as_u64()).unwrap_or(0);
    let was = alive(child);
    be.refresh_guard();
    let can = be.model_view()["canStart"] == json!(true);
    let st = be.start_model("no-such-card");
    let gone = until(10000, || !alive(child));
    t.check("updates: starting a model ends a running test and every process it started", on && was && can && free() && gone && st.is_err_and(|e| e == "unknown card"), format!("on={} was={} can={} gone={}", on, was, can, gone));
    t.check("updates: that was a clean stop, not a kill", log().iter().any(|x| x["closed"] == json!(1)), "");

    // the owner's click comes before what runs by itself; two clicks do not
    be.updates_tick(); // still held back after the model start
    let held = free();
    let _ = be.updates_run(&["trial", "engine"], false, true, "Testing");
    until(20000, || be.updates_job()["pct"] == json!(37));
    let two = be.updates_run(&["check"], false, false, "Checking");
    be.updates_stop();
    let _ = be.updates_run(&["auto", "trial"], true, true, "x");
    until(20000, || be.updates_job()["pct"] == json!(37));
    let over_auto = be.updates_run(&["check"], false, false, "Checking");
    until(20000, free);
    t.check("updates: one thing at a time, and a click goes before what runs by itself", held && two.is_err_and(|e| e.contains("One thing at a time")) && over_auto.is_ok() && free(), "");

    // a setup of the owner's that found the card taken goes on by itself as soon as it is free, and not before
    {
        let f = be.cfg.state_dir.join("updates").join("fake.json");
        let mut v: Value = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(json!({}));
        (v["setups"], v["setup"]) = (json!(1), json!({}));
        std::fs::write(&f, v.to_string()).ok();
        let order = json!({"engine": "vulkan", "models": ["Good/Comet-14B-GGUF"]}).to_string();
        let r = be.updates_run(&["setup", &order], false, true, "Setting up this PC");
        until(20000, free);
        let run = || be.updates_view()["setup"]["run"].clone();
        let told = str_of(&run(), "why").to_string();
        let n = log().len();
        be.updates_tick();
        let soon = free() && log().len() == n;
        std::thread::sleep(Duration::from_millis(9500));
        be.lock().model.phase = "ready".into();
        be.updates_tick();
        // (its ordinary look for news may run meanwhile)
        let taken = !log()[n..].iter().any(|x| x["args"] == json!(["setup"]));
        until(20000, free);
        be.lock().model.phase = "stopped".into();
        let on = wait_until(15000, || {
            be.updates_tick();
            log()[n..].iter().any(|x| x["args"] == json!(["setup"]))
        });
        until(20000, free);
        let done = run()["done"] == json!(true);
        let n = log().len();
        std::thread::sleep(Duration::from_millis(1200));
        be.updates_tick();
        let quiet = !log()[n..].iter().any(|x| x["args"] == json!(["setup"]));
        until(20000, free);
        t.check("updates: a setup that found the card taken says by what, and goes on by itself once it is free", r.is_ok() && told.contains("llama-server.exe") && soon && taken && on && done && quiet, format!("{:?} {} soon={} taken={} on={} done={} quiet={}", r, told, soon, taken, on, done, quiet));
        // (stopped by the owner it stays stopped)
        t.check("updates: one that the owner stopped, or that is done, waits for nothing", !crate::updates::card_taken(&json!({"card": true, "stopped": true})) && !crate::updates::card_taken(&json!({"card": true, "done": true})) && !crate::updates::card_taken(&json!({"why": "x"})) && crate::updates::card_taken(&json!({"card": true})), "");
    }

    // while a setup downloads it needs no graphics card: it begins without model mode, and a chat's model starts beside it
    {
        let go = be.cfg.state_dir.join("updates").join("fake.go");
        let _ = std::fs::remove_file(&go);
        let _ = std::fs::remove_file(&flag);
        let run = || be.updates_view()["setup"]["run"].clone();
        let page = |p: &str| be.set_page(p, "").map(|v| v.to_string()).unwrap_or_default();
        let who = crate::phonefiles::Who { fp: "test", key: "", cid: 0 };
        let press = |k: &str| be.set_do(&who, "finds", "", k, &Value::Null, None);
        let order = json!({"engine": "vulkan", "models": ["Good/Slow-20B-GGUF"]}).to_string();
        let r = be.updates_run(&["setup", &order], false, true, "Setting up this PC");
        let down = until(20000, || be.updates_job()["pct"] == json!(12) && !be.updates_testing());
        let st = be.start_model("no-such-card");
        t.check("updates: a setup downloads without model mode and beside a model that starts", r.is_ok() && down && st.is_err() && !free() && be.updates_job()["pct"] == json!(12), format!("{:?} {} {:?} {}", r, down, st, be.updates_job()));
        // interrupted while it downloads (Vabrik closed): it goes on by itself, still without the card
        be.updates_stop();
        let (kept, p) = (crate::updates::card_taken(&run()), page("finds"));
        t.check("updates: the phone shows a setup that was interrupted, with a way on and a way out", kept && p.contains("Setting up Slow-20B-GGUF") && p.contains("goes on by itself") && p.contains("goon") && p.contains("endsetup"), &p);
        let on = wait_until(15000, || {
            be.updates_tick();
            be.updates_job()["pct"] == json!(12)
        });
        t.check("updates: a download that was interrupted goes on by itself, also with model mode off", on && !be.updates_testing(), format!("{}", be.updates_job()));
        // it comes to its test while a model runs: that one keeps the card
        be.lock().model.phase = "ready".into();
        std::fs::write(&go, "").ok();
        let test = until(20000, || be.updates_testing() || free());
        be.updates_tick();
        let room = until(20000, free) && run()["done"] != json!(true) && crate::updates::card_taken(&run());
        let n = log().len();
        std::thread::sleep(Duration::from_millis(1200));
        be.updates_tick();
        let waits = !log()[n..].iter().any(|x| x["args"] == json!(["setup"]));
        t.check("updates: when a setup comes to its test while a model runs, it makes room and waits", test && room && waits, format!("{} {} {} {}", test, room, waits, run()));
        be.lock().model.phase = "stopped".into();
        std::fs::write(&flag, "").ok();
        let done = wait_until(20000, || {
            be.updates_tick();
            run()["done"] == json!(true)
        });
        until(20000, free);
        t.check("updates: once the card is free the setup goes on to its end", done && !page("finds").contains("endsetup"), format!("{}", run()));
        // from the phone: go on, stop, end it
        let _ = std::fs::remove_file(&go);
        let _ = be.updates_run(&["setup", &order], false, true, "Setting up this PC");
        until(20000, || be.updates_job()["pct"] == json!(12));
        let halt = press("halt");
        let (stays, p) = (!crate::updates::card_taken(&run()), page("finds"));
        let next = press("goon");
        let runs = until(20000, || be.updates_job()["pct"] == json!(12));
        let _ = press("halt");
        let end = press("endsetup");
        until(20000, free);
        t.check("updates: the phone stops a setup, goes on with it and ends it", halt.is_ok() && stays && p.contains("What was downloaded is kept") && next.is_ok() && runs && end.is_ok() && run()["ended"] == json!(true), format!("{:?} {} {:?} {} {:?} {}", halt, stays, next, runs, end, run()));
    }

    // newer CLI models
    let bad = be.updates_model("claude", "claude-made-up-1", true).is_err();
    let v = be.updates_model("claude", "claude-opus-9-1", true).unwrap_or(json!({}));
    let listed = |be: &Backend| be.catalogue().iter().any(|m| m["id"] == json!("claude-opus-9-1") && m["provider"] == json!("claude"));
    let l1 = listed(&be);
    let card = crate::claude::card("claude-opus-9-1").is_some();
    be.updates_load_models();
    let l2 = listed(&be);
    let _ = be.updates_model("claude", "claude-opus-9-1", false);
    t.check("updates: a newer Claude model joins the list only when the owner adds it, and leaves it again", bad && v["newModels"][0]["status"] == json!("added") && l1 && card && l2 && !listed(&be), format!("{} {} {} {}", bad, l1, card, l2));

    // what was switched on in the setup's window is fetched when Vabrik opens, one after the other, again after a try without internet, and once.
    // (A root of its own: the real one is never written to)
    {
        let mut own = cfg.clone();
        own.llm_root = root.join("home");
        own.state_dir = root.join("state-home");
        let home = own.llm_root.clone();
        let _ = std::fs::create_dir_all(&home);
        let _ = std::fs::create_dir_all(&own.state_dir);
        let _ = crate::install::want(&home, &["small".into(), "voice".into()]);
        let (new, _rx): (Backend, _) = Shared::new(own.clone());
        let asked = || std::fs::read_to_string(own.state_dir.join("updates").join("fake-log.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| v["args"][0].as_str().map(String::from)).filter(|a| a.ends_with("-get")).collect::<Vec<_>>();
        // (the first try is the phone's: the page offers it, and says why it did not come)
        let who = crate::phonefiles::Who { fp: "test", key: "", cid: 0 };
        let page = || new.set_page("finds", "").map(|v| v.to_string()).unwrap_or_default();
        let offered = page().contains("A small model to start with");
        let pressed = new.set_do(&who, "finds", "", "small", &Value::Null, None);
        until(20000, || new.updates_job().is_null());
        let why = page();
        let went = until(30000, || {
            new.updates_wanted();
            crate::install::wanted(&home).is_empty() && new.updates_job().is_null()
        });
        let l = asked();
        let still = (0..5).all(|_| !new.updates_wanted());
        t.check("setup: what was switched on in its window is fetched when Vabrik opens: tried again after it did not come, one after the other, and once", went && l == ["small-get", "small-get", "voices-get"] && still && asked().len() == 3 && new.updates_small()["have"] == json!(true), format!("{} {:?} {}", went, l, new.updates_small()));
        t.check("setup: the phone offers the small model where it is not there, says why it did not come, and says nothing of it afterwards", offered && pressed.is_ok() && why.contains("It did not come: this PC is offline.") && !page().contains("A small model to start with"), format!("{} {:?} {}", offered, pressed, why.chars().take(700).collect::<String>()));
        let names = || std::fs::read_to_string(own.state_dir.join("updates").join("fake-log.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| v["args"][0].as_str().map(String::from)).collect::<Vec<_>>();
        // the person's Stop ends it
        let _ = crate::install::want(&home, &["voice".into()]);
        let stopped = new.updates_hold();
        t.check("setup: Stop ends what is still to come, and it stays away", stopped.is_ok() && crate::install::wanted(&home).is_empty() && !new.updates_wanted(), format!("{:?}", stopped));
        // while it comes, the Setup page and every other button of a person's work: the download gives way and goes on afterwards
        for d in ["models", "app"] {
            let _ = std::fs::remove_dir_all(home.join(d));
        }
        let _ = std::fs::write(home.join("slow"), "");
        let _ = crate::install::want(&home, &["small".into()]);
        let l0 = names().len();
        let began = new.updates_wanted() && until(20000, || new.updates_job()["pct"] == json!(37));
        let (free, shown) = (crate::updates::free(&new.updates_job()), page());
        let looked = new.updates_run(&["check"], false, false, "Checking");
        let _ = std::fs::remove_file(home.join("slow"));
        until(20000, || new.updates_job().is_null());
        let goes_on = until(20000, || {
            if new.updates_job().is_null() {
                new.updates_wanted();
            }
            crate::install::wanted(&home).is_empty() && new.updates_job().is_null()
        });
        let l = names().split_off(l0.min(names().len()));
        t.check("setup: while it comes a person can look for models and updates; it gives way at once and goes on afterwards", began && free && looked.is_ok() && goes_on && l == ["small-get", "check", "small-get"] && shown.contains("Downloading the small model: 0.4 of 1.0 GB") && !shown.contains("A small model to start with"), format!("{} {} {:?} {} {:?} {}", began, free, looked, goes_on, l, shown.chars().take(500).collect::<String>()));
        new.shutdown();
    }

    // the app closes: nothing of it stays
    let _ = be.updates_run(&["trial", "engine"], false, true, "Testing");
    until(20000, || be.updates_job()["pct"] == json!(37));
    let child = log().iter().rev().find_map(|x| x["child"].as_u64()).unwrap_or(0);
    let was = alive(child);
    be.shutdown();
    t.check("updates: closing the app ends a running test", was && until(15000, || !alive(child)), "");
    unsafe { std::env::remove_var("QD_UPDATES_PY") };
}
