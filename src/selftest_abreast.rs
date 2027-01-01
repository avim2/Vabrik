// An architect goes on while its team works (abreast.rs), with the stand-in for Claude as the architect and as every role: roles run side
// by side, the reports come one by one, the owner is heard meanwhile, and a turn that ends does not end the team's work.
use super::chats_t::{claude, desk, desk_end};
use super::mid_t::{hist, queue, works};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

fn subs(be: &Backend, pid: &str) -> Vec<Value> {
    be.lock().projects.recs.get(pid).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default()
}
fn last(be: &Backend, pid: &str, role: &str) -> Value {
    subs(be, pid).into_iter().rev().find(|s| s["role"] == json!(role)).unwrap_or_default()
}
fn over(ev: &mut Ev, m: usize, c: &str) -> usize {
    ev.wait(300, |_| false);
    ev.since(m).iter().filter(|v| v["t"] == json!("turn_over") && v["sid"] == json!(c)).count()
}
fn give(role: &str, ms: u64, file: &str) -> String {
    format!("@callall delegate {}", json!({"role": role, "task": format!("@sleep {}\n@write {} x\n@say {} is there", ms, file, file)}))
}
fn project(be: &Backend, cfg: &Config, ab: &Path, name: &str, roster: &[Value]) -> (String, Option<String>) {
    let dir = ab.join("ws").join(name);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("a.txt"), "a\n");
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["add", "-A"], &["commit", "-q", "-m", "one"]] {
        let _ = crate::chain::git(cfg, a, &dir);
    }
    let p = be.project_create(name, &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let r = be.project_set_roster(&pid, roster);
    (pid, r.err())
}
fn role(n: &str, k: u64) -> Value {
    json!({"name": n, "model": claude(), "maxCopies": k, "permission": "write", "job": "makes things", "remembers": false})
}

pub fn abreast_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("abreast");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    be.claude_check();
    let _ = be.aside_set(false);
    let make = |name: &str, roster: &[Value]| project(&be, &cfg, &ab, name, roster);
    let (pid, e) = make("orchard", &[role("coder", 1), role("modeler", 1)]);
    let chat = |pid: &str| be.chat_new(Some(pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let still = |c: &str| wait_until(90000, || !works(&be, c) && !crate::abreast::owes(&be.lock(), c));

    // ---- two roles side by side, the reports one by one
    let c = chat(&pid);
    let _ = be.chat_send(&c, &format!("Go\n{}\n{}\n@callall team_wait\n@callall team_wait\n@callall team_wait\n@say ALL", give("coder", 14000, "one.txt"), give("modeler", 5000, "tree.txt")), &[]);
    let ok = wait_until(20000, || works(&be, &c)) && still(&c);
    let h = hist(&be, &c).join("|");
    let (a, b) = (last(&be, &pid, "coder"), last(&be, &pid, "modeler"));
    let n = |s: &Value, k: &str| s[k].as_u64().unwrap_or(0);
    t.check(
        "side by side: a hand-out that takes longer lets the architect go on, and another role works at the same time",
        e.is_none() && ok && n(&b, "started") > 0 && n(&b, "started") < n(&a, "ended") && a["status"] == json!("done") && b["status"] == json!("done") && h.contains("Started. It goes on beside you.") && h.contains("At work: coder on t-") && h.contains("Free now: modeler"),
        format!("{:?} {} {} {} | {}", e, ok, a["status"], b["status"], h.chars().take(1500).collect::<String>()),
    );
    let at = |w: &str| h.find(w).unwrap_or(usize::MAX);
    t.check(
        "side by side: the reports come one by one, whole, the first one first, and then nobody is at work",
        at("] [modeler on") < at("[team_wait] [coder on") && at("[team_wait] [coder on") < at("Nobody is at work for you now") && !h.contains("just started); modeler (just started). / Free now: modeler") && h.contains("ALL") && h.matches("sub-agent id:").count() == 2,
        h.chars().take(2600).collect::<String>(),
    );

    // ---- the owner writes while it waits: heard at once, and the others work on
    let c = chat(&pid);
    let _ = be.chat_send(&c, &format!("Go\n{}\n@callall team_wait\n@say FIRST", give("coder", 15000, "two.txt")), &[]);
    let began = wait_until(30000, || last(&be, &pid, "coder")["status"] == json!("working"));
    ev.wait(5000, |_| false);
    let _ = be.chat_send(&c, &format!("Do the trees now\n{}\n@callall team_wait\n@callall team_wait\n@say BOTH", give("modeler", 200, "pine.txt")), &[]);
    let there = be.queue_now(&c, str_of(&queue(&be, &c)["list"][0], "id"));
    let ok = still(&c);
    let h = hist(&be, &c).join("|");
    let (a, b) = (last(&be, &pid, "coder"), last(&be, &pid, "modeler"));
    t.check(
        "side by side: what the owner writes ends the architect's wait, not the coder's work",
        began && there.is_ok() && ok && h.contains("The owner has written to you") && n(&b, "started") < n(&a, "ended") && a["status"] == json!("done") && b["status"] == json!("done") && h.contains("two.txt is there") && h.contains("BOTH"),
        format!("{} {:?} {} {} {} | {}", began, there.err(), ok, a["status"], b["status"], h.chars().take(2000).collect::<String>()),
    );

    // ---- the turn ends while the coder works
    let c = chat(&pid);
    let m = ev.mark();
    let _ = be.chat_send(&c, &format!("Go\n{}\n@say LATER", give("coder", 11000, "three.txt")), &[]);
    let rests = wait_until(30000, || hist(&be, &c).join("|").contains("LATER") && !works(&be, &c));
    let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(c)).unwrap_or_default();
    let early = over(&mut ev, m, &c);
    let ok = rests && wait_until(60000, || hist(&be, &c).join("|").contains("[coder on")) && still(&c);
    let h = hist(&be, &c).join("|");
    let late = over(&mut ev, m, &c);
    t.check(
        "side by side: a turn that ends leaves the coder at work, and the chat counts as working; nothing says it is over",
        rests && row["status"] == json!("working") && early == 0,
        format!("{} {} {}", rests, row["status"], early),
    );
    t.check(
        "side by side: its report then wakes the architect with a message that says whose it is, and only then the chat is over",
        ok && late == 1 && h.contains("your team has something for you") && last(&be, &pid, "coder")["status"] == json!("done"),
        format!("{} {} | {}", ok, late, h.chars().take(1500).collect::<String>()),
    );

    // ---- a paused project holds that message
    let c = chat(&pid);
    let _ = be.chat_send(&c, &format!("Go\n{}\n@say LATER", give("coder", 7000, "four.txt")), &[]);
    let rests = wait_until(30000, || hist(&be, &c).join("|").contains("LATER") && !works(&be, &c));
    let held = be.project_pause(&pid, false, None).is_ok() && wait_until(30000, || last(&be, &pid, "coder")["status"] == json!("done"));
    ev.wait(2500, |_| false);
    let quiet = !works(&be, &c) && !hist(&be, &c).join("|").contains("[coder on");
    let _ = be.project_resume(&pid);
    let ok = wait_until(30000, || hist(&be, &c).join("|").contains("[coder on")) && still(&c);
    t.check("side by side: in a paused project the report waits, and comes when it goes on", rests && held && quiet && ok, format!("{} {} {} {}", rests, held, quiet, ok));

    // ---- Stop
    let c = chat(&pid);
    let _ = be.chat_send(&c, &format!("Go\n{}\n@say LATER", give("coder", 20000, "five.txt")), &[]);
    let rests = wait_until(30000, || hist(&be, &c).join("|").contains("LATER") && !works(&be, &c));
    let _ = be.session_abort(&c);
    let ended = wait_until(20000, || !matches!(str_of(&last(&be, &pid, "coder"), "status"), "working" | "queued" | "waiting"));
    ev.wait(1500, |_| false);
    let h = hist(&be, &c).join("|");
    t.check("side by side: Stop ends the team's work too, and nothing comes later", rests && ended && !works(&be, &c) && !crate::abreast::owes(&be.lock(), &c) && !h.contains("your team has something"), format!("{} {} {} | {}", rests, ended, last(&be, &pid, "coder")["status"], h.chars().take(700).collect::<String>()));

    // ---- what the architect asks at the end of its turn is told, though its team works
    let c = chat(&pid);
    let m = ev.mark();
    let _ = be.chat_send(&c, &format!("Go\n{}\n@say Which colour should the door have?", give("coder", 9000, "seven.txt")), &[]);
    let asked = ev.wait(30000, |v| v["t"] == json!("turn_over") && v["sid"] == json!(c) && v["kind"] == json!("question")).is_some();
    let at_work = last(&be, &pid, "coder")["status"] == json!("working");
    let ok = wait_until(40000, || hist(&be, &c).join("|").contains("[coder on")) && still(&c);
    t.check("side by side: what the architect asks the owner is told at once, while its team works on", asked && at_work && ok && over(&mut ev, m, &c) == 2, format!("{} {} {} {}", asked, at_work, ok, over(&mut ev, m, &c)));

    // ---- a role declines while the architect is not at work
    let c = chat(&pid);
    let m = ev.mark();
    let _ = be.chat_send(&c, &format!("Go\n@call delegate {}\n@say LATER", json!({"role": "coder", "task": "@sleep 7000\n@refuse"})), &[]);
    let rests = wait_until(30000, || hist(&be, &c).join("|").contains("LATER") && !works(&be, &c));
    let told = ev.wait(30000, |v| v["t"] == json!("turn_over") && v["sid"] == json!(c) && v["early"] == json!(true)).is_some();
    ev.wait(1200, |_| false);
    let stands = || be.lock().projects.recs.get(&pid).and_then(|r| r["escalations"].as_array().cloned()).unwrap_or_default().iter().filter(|e| e["sid"] == json!(c) && e["kind"] == json!(crate::halts::STOPPED) && e["answer"].is_null()).count();
    let (waits, quiet) = (stands() == 1, !works(&be, &c) && !hist(&be, &c).join("|").contains("your team has something"));
    let _ = be.chat_send(&c, "Carry on\n@callall team_wait\n@say GOES ON", &[]);
    let ok = still(&c);
    let h = hist(&be, &c).join("|");
    t.check(
        "side by side: a task declined meanwhile is told to the owner, not handed to anybody, and their answer goes on from there",
        rests && told && waits && quiet && ok && stands() == 0 && h.contains("GOES ON") && over(&mut ev, m, &c) == 2,
        format!("{} {} {} {} {} {} {} | {}", rests, told, waits, quiet, ok, stands(), last(&be, &pid, "coder")["status"], h.chars().take(1500).collect::<String>()),
    );

    // ---- work that was handed out is stopped, by its architect and by the owner: it ends, and nobody takes it up again by himself
    // (31 Dec 2026: a role that was stopped was reminded of its report, then sent back by a red test, then followed by a stronger model)
    let state = |tid: &str| be.lock().projects.recs.get(&pid).and_then(|r| r["board"].as_array()?.iter().find(|x| x["id"] == json!(tid)).map(|x| str_of(x, "status").to_string())).unwrap_or_default();
    let asked = |s: &Value| std::fs::read_to_string(str_of(s, "file")).unwrap_or_default().contains(crate::board::REASK);
    let c = chat(&pid);
    let _ = be.chat_send(&c, &format!("Go\n{}\n@callall team_wait\n@say FIRST", give("coder", 60000, "long.txt")), &[]);
    let began = wait_until(30000, || last(&be, &pid, "coder")["status"] == json!("working") && last(&be, &pid, "coder")["sid"].is_string());
    ev.wait(5000, |_| false);
    let (s, many) = (last(&be, &pid, "coder"), subs(&be, &pid).len());
    let tid = str_of(&s, "board").to_string();
    let none = |id: &str| format!("@callall stop_work {}", json!({"id": id, "why": "The owner wants a pond instead."}));
    let _ = be.chat_send(&c, &format!("A pond, please\n{}\n@callall board_update {}\n{}\n@callall team_wait\n{}\n@say STOPPED", none("t-999"), json!({"id": tid, "status": "cancelled"}), none(&tid), none(&tid)), &[]);
    let _ = be.queue_now(&c, str_of(&queue(&be, &c)["list"][0], "id"));
    let (t0, ok) = (now_ms(), still(&c));
    let (took, h, s) = (now_ms() - t0, hist(&be, &c).join("|"), last(&be, &pid, "coder"));
    t.check(
        "stop: the architect stops what it handed out; the role ends at once, and the board says so",
        began && ok && took < 40_000 && s["status"] == json!("stopped") && str_of(&s, "error") == "Stopped by the architect: The owner wants a pond instead." && state(&tid) == "stopped" && h.contains(&format!("Stopped: coder ({}, {})", str_of(&s, "id"), tid)) && h.contains("was stopped, as you asked"),
        format!("{} {} {} ms {} {} {} | {}", began, ok, took, s["status"], s["error"], state(&tid), h.chars().take(3000).collect::<String>()),
    );
    t.check(
        "stop: nobody is reminded of a report or takes it over, and a wrong number, a task at work and a second stop are told plainly",
        !asked(&s) && subs(&be, &pid).len() == many && h.contains("no work with the number") && h.contains("Somebody is at work on") && h.contains("is at work any more"),
        format!("{} {} {} | {}", asked(&s), subs(&be, &pid).len(), many, h.chars().take(3000).collect::<String>()),
    );
    let _ = be.chat_send(&c, &format!("Do it after all\n@callall delegate {}\n@callall team_wait\n@say AGAIN", json!({"role": "coder", "task": "@write long.txt x\n@say long.txt is there", "board_id": tid})), &[]);
    let ok = wait_until(20000, || works(&be, &c)) && still(&c);
    t.check("stop: handed out again it is a task like any other", ok && last(&be, &pid, "coder")["status"] == json!("done") && state(&tid) == "review", format!("{} {} {}", ok, last(&be, &pid, "coder")["status"], state(&tid)));

    let c = chat(&pid);
    let _ = be.chat_send(&c, &format!("Go\n{}\n@callall team_wait\n@say ON", give("coder", 60000, "more.txt")), &[]);
    let began = wait_until(30000, || last(&be, &pid, "coder")["status"] == json!("working") && last(&be, &pid, "coder")["sid"].is_string());
    ev.wait(5000, |_| false);
    let (s, many) = (last(&be, &pid, "coder"), subs(&be, &pid).len());
    let pressed = be.session_abort(str_of(&s, "sid"));
    let (t0, ok) = (now_ms(), still(&c));
    let (took, h, s) = (now_ms() - t0, hist(&be, &c).join("|"), last(&be, &pid, "coder"));
    t.check(
        "stop: Stop in a role's own chat ends its piece for good, and its architect hears whose wish that was and goes on",
        began && pressed.is_ok() && ok && took < 30_000 && s["status"] == json!("stopped") && s["error"] == json!("Stopped by you.") && state(str_of(&s, "board")) == "stopped" && !asked(&s) && subs(&be, &pid).len() == many && h.contains("was stopped by the owner") && h.contains("ON"),
        format!("{} {:?} {} {} ms {} {} {} {} {}/{} | {}", began, pressed.err(), ok, took, s["status"], s["error"], state(str_of(&s, "board")), asked(&s), subs(&be, &pid).len(), many, h.chars().take(2500).collect::<String>()),
    );

    // ---- nobody else could start: it waits as it always did
    let (solo, e) = make("hut", &[role("coder", 1), json!({"name": "judge", "model": claude(), "maxCopies": 1, "permission": "read", "job": "judges"})]);
    let c = chat(&solo);
    let _ = be.chat_send(&c, &format!("Go\n{}\n@say END", give("coder", 5000, "six.txt")), &[]);
    let ok = wait_until(20000, || works(&be, &c)) && still(&c);
    let h = hist(&be, &c).join("|");
    t.check("side by side: where nobody else could start anything, the report comes with the hand-out as before", e.is_none() && ok && h.contains("[delegate] [coder on") && !h.contains("Started. It goes on"), format!("{:?} {} | {}", e, ok, h.chars().take(900).collect::<String>()));
    desk_end(&be, pids);
}

/// what stands still is stopped; what goes on taking steps is not, however long it takes (here after 4 seconds, else after an hour)
pub fn still_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("still");
    let (be, rx, cfg) = desk(&ab, llm, &[("QD_SUB_TIMEOUT_MS", "4000".into())]);
    let _ev = Ev { rx, log: vec![] };
    be.claude_check();
    let _ = be.aside_set(false);
    let (pid, e) = project(&be, &cfg, &ab, "orchard", &[role("walker", 1), role("sleeper", 1)]);
    let c = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let steps: String = (0..9).map(|i| format!("@sleep 1000\n@write far.txt {}\n", i)).collect();
    let task = |role: &str, task: String| format!("@callall delegate {}", json!({"role": role, "task": task}));
    let _ = be.chat_send(&c, &format!("Go\n{}\n{}\n@say OUT", task("walker", format!("{}@say arrived", steps)), task("sleeper", "@write bed.txt x\n@sleep 60000\n@say awake".into())), &[]);
    let over = |r: &str| matches!(str_of(&last(&be, &pid, r), "status"), "done" | "failed" | "stopped");
    let asleep = wait_until(25000, || over("sleeper"));
    let on = str_of(&last(&be, &pid, "walker"), "status") == "working";
    let ok = wait_until(30000, || over("walker"));
    let (w, s) = (last(&be, &pid, "walker"), last(&be, &pid, "sleeper"));
    let took = w["ended"].as_u64().unwrap_or(0).saturating_sub(w["started"].as_u64().unwrap_or(0));
    t.check(
        "side by side: a role that stands still is stopped and says so; one that goes on taking steps works on past that time",
        e.is_none() && asleep && on && ok && w["status"] == json!("done") && took > 8000 && s["status"] == json!("failed") && s.to_string().contains("Nothing came from the sub-agent for 4 seconds"),
        format!("{:?} {} {} {} {} {} {}", e, asleep, on, ok, took, w["status"], s.to_string().chars().take(900).collect::<String>()),
    );
    desk_end(&be, pids);
}

/// Vabrik is closed while the architect rests and one of its team works
pub fn reopen_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("reopen");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let ev = Ev { rx, log: vec![] };
    be.claude_check();
    let _ = be.aside_set(false);
    let mut judge = role("judge", 1);
    judge["permission"] = json!("read");
    let (pid, e) = project(&be, &cfg, &ab, "orchard", &[role("coder", 1), role("modeler", 1), judge]);
    let c = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    // (its judge will say no: judged.rs)
    let work = json!({"role": "coder", "task": "@sleep 9000\n@write eight.rs // WRONG\n@say eight.rs is there"});
    let _ = be.chat_send(&c, &format!("Go\n@callall delegate {}\n@say LATER", work), &[]);
    let rests = wait_until(30000, || hist(&be, &c).join("|").contains("LATER") && !works(&be, &c)) && last(&be, &pid, "coder")["status"] == json!("working");
    let old = last(&be, &pid, "coder")["id"].clone();
    // (another chat's report was just on its way)
    let d = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    {
        let mut l = be.lock();
        l.index["chats"][&d]["waiting"] = json!({"text": "(Vabrik: your team has something for you)\n\n@say BROUGHT", "files": [], "why": "", "at": now_ms(), "going": true});
        be.save_index(&l);
    }
    drop(ev);
    desk_end(&be, pids);
    let (be, rx, _) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    be.claude_check();
    let _ = be.runs_resume_on_open();
    let again = wait_until(20000, || last(&be, &pid, "coder")["id"] != old && last(&be, &pid, "coder")["status"] == json!("working")) && crate::abreast::owes(&be.lock(), &c);
    let ok = wait_until(60000, || hist(&be, &c).join("|").contains("[coder] The work on")) && wait_until(60000, || !works(&be, &c) && !crate::abreast::owes(&be.lock(), &c));
    let brought = wait_until(20000, || hist(&be, &d).join("|").contains("A BROUGHT") && !works(&be, &d)) && hist(&be, &d).join("|").matches("your team has something").count() == 1 && !crate::abreast::owes(&be.lock(), &d);
    ev.wait(600, |_| false);
    let said: Vec<Value> = ev.since(0).iter().filter(|v| v["t"] == json!("notice")).cloned().collect();
    let h = hist(&be, &c).join("|");
    let state = be.lock().index["chats"][&c].clone();
    let owes = crate::abreast::owes(&be.lock(), &c);
    t.check(
        "side by side: after a restart the coder's work begins again, and its report wakes the architect once",
        e.is_none() && rests && again && ok && h.matches("your team has something").count() == 1 && last(&be, &pid, "coder")["status"] == json!("done"),
        format!("{} {} {} {} {:?} | chat {} owes {} | {}", rests, again, ok, last(&be, &pid, "coder")["status"], said, state, owes, h.chars().take(1200).collect::<String>()),
    );
    let s = last(&be, &pid, "coder");
    let task = be.lock().projects.recs.get(&pid).and_then(|r| r["board"].as_array()?.iter().find(|x| x["id"] == s["board"]).cloned()).unwrap_or_default();
    t.check("side by side: what the judge said of it reaches the architect too, and its task waits for a better one", s["rejected"].is_object() && h.contains("LAST-POINT: the loop never ends") && task["status"] == json!("blocked"), format!("{} {} {}", s["rejected"], task["status"], h.chars().take(1500).collect::<String>()));
    let state = be.lock().index["chats"][&d].clone();
    t.check("side by side: a report that was on its way when Vabrik was closed is brought again, once", brought, format!("{:?} {}", hist(&be, &d), state));
    desk_end(&be, pids);
}
