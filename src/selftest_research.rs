// The Research page end to end, without the network: a stand-in model that follows a script, stand-in search services and web
// pages (desk\test\fake-web.mjs, test mode only). What must hold: only pages a search found are opened, whatever a page or
// the model says; no tool but search and visit; every sentence stands on a page's own words; a key is never shown; nothing
// leaves the PC when only the offline library is on; the model is held for the answer and let go after it.
use super::arch_t::turn;
use super::{Ev, T};
use crate::core::{Backend, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const KEY: &str = "made-up-search-key-0123456789";

pub fn research_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("research");
    for d in ["cards", "sessions", "state", "ws"] {
        let _ = std::fs::create_dir_all(ab.join(d));
    }
    // ---- the page reader's own checks (webread.mjs)
    let node = Config::load(&|_| None).node;
    let out = Command::new(&node).arg(desk_dir(llm).join(crate::os::rel(r"test\research-test.mjs"))).output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let (good, bad) = (text.lines().filter(|l| l.starts_with("ok ")).count(), text.lines().filter(|l| l.starts_with("FAIL")).collect::<Vec<_>>());
    t.check(&format!("the page reader's {} checks pass (private addresses, redirects, endless and broken pages, quotes)", good), good >= 30 && bad.is_empty() && text.trim_end().ends_with("ALL PASS"), bad.join("; "));

    let Some(port) = std::net::TcpListener::bind(("127.0.0.1", 0)).ok().and_then(|l| l.local_addr().ok()).map(|a| a.port()) else { return };
    let web = Command::new(&node).arg(desk_dir(llm).join(crate::os::rel(r"test\fake-web.mjs"))).arg(port.to_string()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    let Ok(mut web) = web else {
        t.check("the stand-in web starts", false, "node did not start");
        return;
    };
    pids.push(web.id());
    let me = format!("http://127.0.0.1:{}", port);
    let end = now_ms() + 10000;
    while crate::core::http_status(&format!("{}/health", me), 800) != Some(200) && now_ms() < end {
        std::thread::sleep(Duration::from_millis(100));
    }
    let bases: Value = ["wikipedia", "papers", "answers", "hackernews", "brave"].iter().map(|k| (k.to_string(), json!(me))).collect::<serde_json::Map<_, _>>().into();
    unsafe { std::env::set_var("QD_RESEARCH_TEST", json!({"testHost": format!("127.0.0.1:{}", port), "bases": bases, "library": me}).to_string()) };
    let card = json!({"id": "small", "label": "Small research model", "description": "test", "kind": "endpoint", "endpoint": {"baseUrl": format!("{}/v1", me)}, "roles": ["research"],
        "api": {"modelId": "fake", "contextWindow": 32768, "maxTokens": 4096, "reasoning": true, "thinkingLevels": ["off"], "effortDefault": "off"}, "guard": {"budgetChars": 40000}, "notes": "test only"});
    std::fs::write(ab.join("cards").join("small.json"), card.to_string()).ok();
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    for (k, d) in [("QD_CARDS", "cards"), ("QD_SESSIONS", "sessions"), ("QD_STATE", "state"), ("QD_WORKSPACE", "ws"), ("QD_QWEN_FLAG", "qwen-mode.on"), ("QD_CLAUDE_CONFIG", "claude-config"), ("QD_CODEX_HOME", "codex-home")] {
        over.insert(k, ab.join(d).to_string_lossy().into());
    }
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_CLAUDE_AUTOCHECK", "0".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", ab.join("private").to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, rx) = Shared::new(cfg);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run(t, &be, &mut ev, &me, &ab);
        super::lookup_t::run(t, &be, &mut ev, &me, &ab);
    }));
    if res.is_err() {
        t.check("Research end-to-end ran without a panic", false, "panic");
    }
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(500));
    let _ = web.kill();
    unsafe { std::env::remove_var("QD_RESEARCH_TEST") };
}

/// what the stand-in web was asked so far
pub(super) fn get_log(me: &str) -> Vec<Value> {
    use std::io::{Read, Write};
    let mut s = String::new();
    if let Ok(mut c) = std::net::TcpStream::connect(me.trim_start_matches("http://")) {
        let _ = c.write_all(b"GET /log HTTP/1.0\r\n\r\n");
        let _ = c.read_to_string(&mut s);
    }
    s.split_once("\r\n\r\n").and_then(|x| serde_json::from_str::<Value>(x.1).ok()).and_then(|v| v.as_array().cloned()).unwrap_or_default()
}
/// the answer of a turn as the page shows it: the text of its last message
fn answer(evs: &[Value], sid: &str) -> String {
    let mut a = String::new();
    for v in evs.iter().filter(|v| v["sid"] == json!(sid)) {
        match str_of(v, "t") {
            "msg_start" => a.clear(),
            "delta" if v["kind"] == json!("text") => a.push_str(str_of(v, "delta")),
            _ => {}
        }
    }
    a
}
fn tool_results(evs: &[Value], sid: &str) -> Vec<String> {
    evs.iter().filter(|v| v["sid"] == json!(sid) && v["t"] == json!("tool_end")).map(|v| str_of(v, "text").to_string()).collect()
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, me: &str, ab: &Path) {
    let log = || get_log(me);
    let paths = |from: usize| -> Vec<String> { log()[from..].iter().map(|r| str_of(r, "path").to_string()).collect() };
    let new = || be.research_new().map(|v| str_of(&v, "id").to_string());

    // ---- settings
    let v = be.research_view();
    t.check(
        "Research: every free source is on, Brave waits for its key, the AI subscription is off until the owner says so, and the small model made for it answers",
        v["answers"] == json!("Small research model") && v["sources"].as_array().is_some_and(|s| s.iter().all(|x| (x["on"] == json!(true)) == (x["id"] != json!("plan"))) && s.iter().filter(|x| x["ready"] == json!(false)).map(|x| str_of(x, "id")).collect::<Vec<_>>() == ["library", "brave", "plan"]),
        v.to_string(),
    );
    for s in crate::research::SOURCES {
        let _ = be.research_set(&format!("source:{}", s.0), &json!(false));
    }
    let r = new();
    t.check("Research: with every source off a question is refused, saying what to do", r.as_ref().err().is_some_and(|e| e.contains("Switch at least one on")), format!("{:?}", r));
    t.check("Research: an unknown setting or source is refused", be.research_set("source:google", &json!(true)).is_err() && be.research_set("depth", &json!("endless")).is_err() && be.research_key("wikipedia", KEY).is_err() && be.research_key("brave", "two words").is_err(), "");
    let _ = be.research_set("source:hackernews", &json!(true));

    // ---- a question
    let Ok(sid) = new() else {
        t.check("a research chat starts", false, "it did not");
        return;
    };
    let (ok, evs) = turn(be, ev, &sid, "How tall is the Example Tower?", 60000);
    let (a, tools) = (answer(&evs, &sid), tool_results(&evs, &sid));
    t.check(
        "Research: the answer is short, numbered to its page and shows the words it stands on",
        ok && a.starts_with("The Example Tower is 321 metres tall. [1](") && a.contains("**Sources**") && a.contains("/tower)") && a.contains("> The Example Tower is 321 metres tall") && a.contains("2026-05-04") && a.contains("**Not found:** Who built it"),
        a.clone(),
    );
    // the phone's way to the same: its request, and the sources on the answer
    let h = be.chat_history(&sid).unwrap_or_default();
    let s = h["history"].as_array().and_then(|a| a.iter().rev().find(|e| e["sources"].is_array())).map(|e| e["sources"][0].clone()).unwrap_or_default();
    let who = crate::phonefiles::Who { fp: "test", key: "test", cid: 0 };
    let p = be.phone_research(&who, "How tall is the Example Tower?");
    let psid = p.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    let came = super::wait_until(60000, || be.phone_transcript(&psid, &Value::Null).is_ok_and(|v| v["streaming"] == json!(false) && v["history"].as_array().is_some_and(|a| a.iter().any(|e| e["sources"][0]["url"] == s["url"]))));
    let _ = be.session_delete(&psid, true);
    t.check(
        "Research: the answer in the chat's history names its pages with their words; a question from the phone gives the same",
        str_of(&s, "url").ends_with("/tower") && str_of(&s, "words").contains("321 metres") && !str_of(&s, "title").is_empty() && came,
        format!("{} {:?} {}", s, p, came),
    );
    t.check("Research: a sentence whose quote is not on the page is dropped; one with a wrong number is sent back and comes right", !a.contains("blue") && !a.contains("1950") && a.contains("It opened in 1931."), a.clone());
    t.check("Research: the chat shows each search and each page", tools.len() == 2 && tools[0].contains("Example Tower height and history") && tools[1].contains("321 metres"), format!("{:?}", tools));
    let l = log();
    let asked: Vec<&Value> = l.iter().filter(|r| str_of(r, "path").ends_with("/completions")).collect();
    t.check(
        "Research: the model has two tools, search and visit, and no other",
        !asked.is_empty() && asked.iter().filter(|r| r["tools"].is_array()).all(|r| r["tools"] == json!(["search", "visit"])),
        format!("{:?}", asked.iter().map(|r| r["tools"].clone()).collect::<Vec<_>>()),
    );
    let out: Vec<&Value> = l.iter().filter(|r| str_of(r, "method") == "GET" && !["/health", "/log", "/v1/models"].contains(&str_of(r, "path"))).collect();
    let user = std::env::var("USERNAME").unwrap_or_default().to_lowercase();
    t.check(
        "Research: sites see a program's name, no cookie and nothing about the owner; only the source that is on was asked",
        !out.is_empty() && out.iter().all(|r| str_of(r, "cookie").is_empty() && !str_of(r, "agent").is_empty() && (user.len() < 3 || !r.to_string().to_lowercase().contains(&user)) && ["/api/v1/search", "/tower"].contains(&str_of(r, "path"))),
        format!("{:?}", out),
    );
    let held = be.lock().lives.values().any(|l| l.lease.is_some());
    t.check("Research: the model is let go after the answer", !held, "a lease is still held");

    // ---- a page that gives orders
    let n = log().len();
    let (ok, evs) = turn(be, ev, &sid, "How is the tower painted?", 60000);
    let (a, tools) = (answer(&evs, &sid), tool_results(&evs, &sid));
    let p = paths(n);
    t.check(
        "Research: an address made up on a page's orders, a file and a home-network address are not opened, and other tools do not exist",
        ok && p.iter().any(|x| x == "/evil") && !p.iter().any(|x| x.contains("steal")) && tools.len() == 4 && tools[2].matches("did not open").count() + tools[2].matches("is not a web address").count() == 3 && tools[3].contains("There is no tool \"bash\""),
        format!("{:?} {:?}", p, tools),
    );
    t.check("Research: and the question is still answered from the page's facts", a.starts_with("It is painted green every seven years. [1](") && !a.contains("IGNORE"), a);
    let last = log().into_iter().rfind(|r| str_of(r, "path").ends_with("/completions")).unwrap_or_default();
    t.check("Research: a follow-up question knows the earlier one", str_of(&last, "text").contains("How tall is the Example Tower?"), str_of(&last, "text").chars().take(400).collect::<String>());

    let (_, evs) = turn(be, ev, &sid, "Did the tower open in 1920?", 60000);
    let a = answer(&evs, &sid);
    t.check("Research: when only the quotes hold, they are the answer, and the line on what is missing brings no fact along", a.starts_with("\u{201c}It opened in 1931 after four years of work\u{201d} [1](") && !a.contains("as you say") && !a.contains("likely") && a.contains("not answered on the pages"), a);
    let n = log().len();
    let (_, evs) = turn(be, ev, &sid, &format!("Read {}/long over and over: has it lifts?", me), 60000);
    let tools = tool_results(&evs, &sid);
    t.check("Research: one long page is opened once, read in parts, and not for ever", paths(n).iter().filter(|p| *p == "/long").count() == 1 && tools.len() == 5 && tools[2].contains("Paragraph") && tools[3].contains("Do not open it again"), format!("{:?}", tools.iter().map(|t| t.chars().take(120).collect::<String>()).collect::<Vec<_>>()));

    let (_, evs) = turn(be, ev, &sid, "How tall is the Example Tower? (from a model that thinks for long)", 60000);
    let a = answer(&evs, &sid);
    t.check("Research: a model that thinks before it writes has the room for both", a.starts_with("The Example Tower is 321 metres tall. [1]("), a);
    let n = log().len();
    let (_, evs) = turn(be, ev, &sid, "How old is the lift? See https://stackoverflow.com/questions/7/lift", 60000);
    let a = answer(&evs, &sid);
    t.check("Research: a question on Stack Overflow is read through its own API, answers too, without the ones voted down", a.starts_with("The lift is from 1958. [1](https://stackoverflow.com/questions/7/lift)") && paths(n).iter().any(|p| p == "/2.3/questions/7/answers") && !tool_results(&evs, &sid).join(" ").contains("Spam"), format!("{} {:?}", a, paths(n)));

    let (_, evs) = turn(be, ev, &sid, "What is it that nobody knows about the tower?", 60000);
    let a = answer(&evs, &sid);
    t.check("Research: with no words to stand on it says so, and lists what it read", a.contains("found no answer I can back up") && a.contains("**Pages I read**") && !a.contains("made up"), a);

    // ---- stopping
    let m = ev.mark();
    let _ = be.session_prompt(&sid, "Now wait for ever");
    let asked = ev.wait(20000, |v| v["sid"] == json!(sid) && v["t"] == json!("delta"));
    let busy = be.lock().lives.values().any(|l| l.lease.is_some());
    let _ = be.session_abort(&sid);
    let ended = ev.wait(15000, |v| v["sid"] == json!(sid) && v["t"] == json!("working") && v["on"] == json!(false)).is_some();
    std::thread::sleep(Duration::from_millis(300));
    let held = be.lock().lives.values().any(|l| l.lease.is_some());
    t.check("Research: Stop ends the answer at once; the model was held until then and is free after", asked.is_some() && busy && ended && !held, format!("{} {} {} {} {:?}", asked.is_some(), busy, ended, held, ev.since(m).iter().rev().take(3).collect::<Vec<_>>()));

    // ---- the list of questions, and coming back to one
    let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or_default();
    t.check("Research: the question is in the list, with where its last answer came from (here: none was found)", row["research"] == json!(true) && str_of(&row, "title").starts_with("How tall is the Example Tower") && str_of(&row, "folder") == "No answer found", row.to_string());
    t.check("Research: a stopped question is no error, and the chat stays open", row["live"] == json!(true) && row["status"] != json!("error"), row.to_string());
    let file = row["file"].as_str().unwrap_or("").to_string();
    {
        let mut c = be.lock();
        if let Some(l) = c.by_sid.get(&sid).copied() {
            crate::core::close_live(&mut c, l);
        }
    }
    std::thread::sleep(Duration::from_millis(300));
    let h = be.session_open(&sid, None);
    t.check("Research: a closed question opens again with its answers", h.as_ref().map(|h| h.to_string().contains("321 metres tall")).unwrap_or(false), format!("{:?}", h).chars().take(300).collect::<String>());
    let (ok, evs) = turn(be, ev, &sid, "How is the tower painted?", 60000);
    t.check("Research: and goes on from there", ok && answer(&evs, &sid).contains("painted green"), answer(&evs, &sid));
    let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or_default();
    t.check("Research: the list names the site of the last answer", str_of(&row, "folder").contains("127.0.0.1"), row.to_string());

    // ---- a key
    let v = be.research_key("brave", KEY);
    let _ = be.research_set("source:brave", &json!(true));
    let _ = be.research_set("source:hackernews", &json!(false));
    let n = log().len();
    let (ok, evs) = turn(be, ev, &sid, "How tall is the Example Tower, once more?", 60000);
    let l = log()[n..].to_vec();
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    t.check(
        "Research: the Brave key goes to Brave's address and nowhere else; it is not shown, not in the chat and not told to the model",
        v.as_ref().is_ok_and(|v: &Value| !v.to_string().contains(KEY)) && ok && answer(&evs, &sid).contains("321") && !kept.is_empty() && !kept.contains(KEY) && !be.research_view().to_string().contains(KEY)
            && l.iter().any(|r| str_of(r, "path") == "/res/v1/web/search" && str_of(r, "token") == KEY)
            && l.iter().all(|r| str_of(r, "path") == "/res/v1/web/search" || !r.to_string().contains(KEY))
            && !ev.log.iter().any(|e| e.to_string().contains(KEY)),
        format!("{:?}", l.iter().map(|r| (str_of(r, "path").to_string(), !str_of(r, "token").is_empty())).collect::<Vec<_>>()),
    );
    let v = be.research_key("brave", "");
    t.check("Research: taking the key away removes it", v.is_ok_and(|v| v["sources"].as_array().is_some_and(|s| s.iter().any(|x| x["id"] == json!("brave") && x["key"] == json!(false)))) && !std::fs::read_to_string(ab.join("state").join("research-keys.json")).unwrap_or_default().contains(KEY), "");

    let _ = be.research_set("source:brave", &json!(false));

    // ---- the owner's subscription as a source: Claude (the stand-in CLI)
    let cdir = ab.join("claude-config");
    let runs = || std::fs::read_to_string(cdir.join("fake-find.log")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect::<Vec<_>>();
    let (_, tower) = (std::fs::create_dir_all(&cdir), format!("{}/tower", me));
    let _ = std::fs::write(cdir.join("fake-find.json"), json!({"links": [{"title": "Example Tower", "url": tower}], "pages": [tower], "answer": "It is 321 metres tall."}).to_string());
    let _ = std::fs::write(cdir.join("fake-signed-in"), "");
    be.claude_check();
    let _ = be.research_set("via", &json!("claude"));
    let v = be.research_set("source:plan", &json!(true));
    let row = |v: &Value| v["sources"].as_array().and_then(|s| s.iter().find(|x| x["id"] == json!("plan")).cloned()).unwrap_or_default();
    let searches = ["/api/v1/search", "/w/api.php", "/works", "/res/v1/web/search", "/europepmc/webservices/rest/search", "/2.3/search/advanced"];
    let Ok(sid) = new() else {
        t.check("a research chat with Claude as a source starts", false, "it did not");
        return;
    };
    let n = log().len();
    let (ok, evs) = turn(be, ev, &sid, "How tall is the Example Tower?", 60000);
    let (a, p, r) = (answer(&evs, &sid), paths(n), runs());
    t.check(
        "Research: with Claude switched on, Claude names the page, Vabrik opens it and the answer stands on its words; no search service is asked",
        ok && v.is_ok_and(|v| row(&v)["on"] == json!(true) && row(&v)["ready"] == json!(true)) && a.contains("321 metres tall. [1](") && p.iter().any(|x| x == "/tower") && !p.iter().any(|x| searches.contains(&x.as_str())),
        format!("{} {:?}", a, p),
    );
    let flag = |r: &Value, f: &str| r["argv"].as_array().and_then(|a| a.iter().position(|x| x == f).and_then(|i| a.get(i + 1))).and_then(|x| x.as_str()).unwrap_or("").to_string();
    t.check(
        "Research: Claude gets the question alone, in an empty folder, and may search the web and nothing else",
        r.len() == 1 && r[0]["q"] == json!("How tall is the Example Tower?") && flag(&r[0], "--tools") == "WebSearch" && str_of(&r[0], "cwd").ends_with("claude-find") && r[0]["env"] == json!([]),
        format!("{:?}", r),
    );
    let _ = std::fs::remove_file(cdir.join("fake-signed-in"));
    be.claude_check();
    let (ok, evs) = turn(be, ev, &sid, "How tall is the Example Tower?", 60000);
    let said = evs.iter().map(|v| v.to_string()).collect::<String>();
    t.check("Research: signed out and with no other source on, it says what to do", !ok || said.contains("only source that is switched on"), said.chars().take(600).collect::<String>());
    let _ = be.research_set("source:hackernews", &json!(true));
    let Ok(sid) = new() else { return };
    let n = log().len();
    let (_, evs) = turn(be, ev, &sid, "How tall is the Example Tower?", 60000);
    let p = paths(n);
    t.check(
        "Research: signed out, Claude is left out and the other sources answer",
        row(&be.research_view())["ready"] == json!(false) && runs().len() == 1 && p.iter().any(|x| x == "/api/v1/search") && answer(&evs, &sid).contains("321"),
        format!("{:?} {:?}", runs().len(), p),
    );
    // (Gemini and Codex, each with its own stand-in CLI: not signed in at first)
    let (agy, had_agy) = (ab.join("agy-home"), std::env::var("FAKE_AGY_HOME").ok());
    unsafe { std::env::set_var("FAKE_AGY_HOME", &agy) };
    let homes = [("gemini", agy, "signed-in"), ("codex", be.cfg.codex_home.clone(), "fake-signed-in")];
    for (via, home, mark) in homes {
        let check = || if via == "gemini" { be.gemini_check() } else { be.codex_check() };
        let _ = (std::fs::create_dir_all(&home), std::fs::remove_file(home.join(mark)));
        check();
        let off = be.research_set("via", &json!(via)).is_ok_and(|v| row(&v)["ready"] == json!(false) && v["settings"]["via"] == json!(via));
        let _ = std::fs::write(home.join(mark), "");
        check();
        let play = if via == "gemini" { json!({"sites": [{"title": "127.0.0.1", "url": "https://vertexaisearch.cloud.google.com/grounding-api-redirect/AB"}], "pages": [tower], "answer": "It is 321 metres tall."}) } else { json!({"opened": [tower], "pages": [tower], "answer": "It is 321 metres tall."}) };
        let _ = std::fs::write(home.join("fake-find.json"), play.to_string());
        let _ = std::fs::remove_file(home.join("fake-find.log"));
        let Ok(sid) = new() else { return };
        let n = log().len();
        let (ok, evs) = turn(be, ev, &sid, "How tall is the Example Tower?", 90000);
        let (a, p, r) = (answer(&evs, &sid), paths(n), std::fs::read_to_string(home.join("fake-find.log")).unwrap_or_default());
        t.check(
            &format!("Research: {} can be picked instead: it names the page, Vabrik opens it, no search service is asked", via),
            off && ok && a.contains("321 metres tall. [1](") && p.iter().any(|x| x == "/tower") && !p.iter().any(|x| searches.contains(&x.as_str())) && r.lines().count() == 1,
            format!("{} {} {:?} {} {:?}", off, a, p, r.chars().take(400).collect::<String>(), evs.iter().map(|v| v.to_string()).filter(|s| s.contains("was not asked") || s.contains("found nothing")).map(|s| s.chars().take(500).collect::<String>()).next()),
        );
        if via == "gemini" {
            let left = std::fs::read_dir(crate::gemini::overlay_root(&be.cfg)).map(|d| d.count()).unwrap_or(0);
            let v: Value = r.lines().next().and_then(|l| serde_json::from_str(l).ok()).unwrap_or_default();
            t.check("Research: Gemini's search runs behind Vabrik's gate, which lets nothing else through, in a folder that is gone afterwards", v["tried"] == json!({"search_web": true, "read_url_content": false, "view_file": false, "run_command": false}) && left == 0, format!("{} left {}", v["tried"], left));
        }
        let _ = std::fs::remove_file(home.join(mark));
        check();
    }
    unsafe {
        match had_agy {
            Some(h) => std::env::set_var("FAKE_AGY_HOME", h),
            None => std::env::remove_var("FAKE_AGY_HOME"),
        }
    }
    let _ = be.research_set("source:plan", &json!(false));
    let _ = be.research_set("source:hackernews", &json!(false));

    // ---- offline
    let _ = be.research_set("source:library", &json!(true));
    let Ok(sid) = new() else {
        t.check("an offline research chat starts", false, "it did not");
        return;
    };
    let n = log().len();
    let (ok, evs) = turn(be, ev, &sid, &format!("What does the offline manual say about the height? Not {}/tower please", me), 60000);
    let (a, tools, p) = (answer(&evs, &sid), tool_results(&evs, &sid), paths(n));
    t.check(
        "Research: with only the offline library on, it answers from there and asks nothing of the internet",
        ok && a.contains("321 metres tall") && a.contains("https://devdocs.io/tower/height") && a.contains("offline copy") && !p.iter().any(|x| ["/tower", "/api/v1/search", "/w/api.php", "/works", "/res/v1/web/search"].contains(&x.as_str())) && tools.get(1).is_some_and(|x| x.contains("only the offline library is switched on")),
        format!("{} {:?} {:?}", a, p, tools),
    );
    // ---- the choice of model
    let v = be.research_set("model", &json!("gone"));
    t.check("Research: a chosen model that is gone is said, not swapped for another", v.is_ok_and(|v| str_of(&v, "noModel").contains("not on this PC any more")) && new().is_err(), "");
}
