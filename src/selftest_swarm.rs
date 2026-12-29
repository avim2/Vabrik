// A big round (swarm.rs), with the stand-in for Claude's program: the card, the number on it, the stop in the middle, and Auto+.
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn swarm_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("swarm");
    let (be, rx, _cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let dir = ab.join("ws").join("many");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("a.txt"), "a\n");
    let p = be.project_create("Many", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let made = be.project_set_roster(&pid, &[json!({"name": "finder", "model": claude(), "maxCopies": 1, "permission": "read", "job": "finds bugs"})]);
    let used = |week: Option<f64>| be.plans_put("claude", week.map(|w| json!({"t": "This week", "used": w, "resets": now_ms() + 9_000_000})).into_iter().collect(), true);
    let subs = || be.lock().projects.recs.get(&pid).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default();
    // how many were at work at the same time
    let most = |l: &[Value]| l.iter().map(|a| { let at = a["started"].as_u64().unwrap_or(0); l.iter().filter(|b| b["started"].as_u64().is_some_and(|s| s <= at) && b["ended"].as_u64().unwrap_or(0) > at).count() }).max().unwrap_or(0);
    let ask = |n: usize, at_once: u64, ms: u64| format!("Go.\n@call fan_out {}\n@say over", json!({"role": "finder", "tasks": (0..n).map(|i| format!("look at part {i}\n@sleep {ms}\n@say found {i}")).collect::<Vec<_>>(), "at_once": at_once}));
    let chat = |free: Freedom| be.chat_new(Some(&pid), None, Some(&claude()), None, Some(free)).unwrap_or_default();
    let open = |c: &str| be.lock().live_by_sid(c).is_some_and(|l| l.pending.iter().any(|x| x.0.starts_with("own-")));
    let rests = |c: &str| wait_until(90000, || !crate::queue::at_work(&be.lock(), c));
    let c = chat(Freedom::Manual);
    let seen = std::cell::RefCell::new(vec![]);
    let mut card = || {
        let k = ev.wait(30000, |v| v["t"] == json!("approval") && v["tool"] == json!("swarm") && !seen.borrow().contains(&v["reqId"])).unwrap_or_default();
        seen.borrow_mut().push(k["reqId"].clone());
        k
    };
    let text = |c: &str| be.chat_history(c).unwrap_or_default().to_string();

    // ---- the card, and a no
    used(Some(40.0));
    let _ = be.chat_send(&c, &ask(5, 4, 1500), &[]);
    let k = card();
    let q = str_of(&k["input"], "question").to_string();
    let before = subs().len();
    let _ = be.sec_answer(&c, str_of(&k, "reqId"), "block", None);
    let quiet = rests(&c);
    t.check(
        "swarm: more at once than the role is set to raises one card first: how many, on which model, how much of the week is used and where it stops; a no starts nothing",
        made.is_ok() && q.starts_with("4 at once on ") && q.contains("5 tasks for the role \"finder\"") && q.contains("Usually it is 1.") && q.contains("40% of this week's") && q.contains("once it is 80%") && before == 0 && quiet && subs().is_empty() && text(&c).contains("did not want so many at once"),
        format!("{:?} {} {} {}", made.err(), k, before, subs().len()),
    );

    // ---- a yes
    let _ = be.chat_send(&c, &ask(5, 4, 2500), &[]);
    let k = card();
    let _ = be.sec_answer(&c, str_of(&k, "reqId"), "allow", None);
    let quiet = rests(&c);
    let l = subs();
    t.check(
        "swarm: after a yes so many work side by side, each with a session of its own, and every report comes back",
        quiet && l.len() == 5 && l.iter().all(|s| s["status"] == json!("done")) && most(&l) == 4 && l.iter().map(|s| str_of(s, "sid")).collect::<std::collections::HashSet<_>>().len() == 5,
        format!("{} at once of {}: {:?}", most(&l), l.len(), l.iter().map(|s| (str_of(s, "status"), str_of(s, "error"))).collect::<Vec<_>>()),
    );

    // ---- the number on the card, and the stop in the middle of a round
    let n = l.len();
    let _ = be.chat_send(&c, &ask(6, 2, 3000), &[]);
    let k = card();
    let set = be.project_update(&pid, &json!({"swarmStop": 55}));
    let _ = be.sec_answer(&c, str_of(&k, "reqId"), "allow", None);
    let began = wait_until(30000, || subs()[n..].iter().filter(|s| s["status"] == json!("working")).count() == 2);
    used(Some(56.0));
    let quiet = rests(&c);
    let l = subs()[n..].to_vec();
    let (done, not): (Vec<_>, Vec<_>) = l.iter().partition(|s| s["status"] == json!("done"));
    t.check(
        "swarm: the owner's own number holds: past it nothing new starts, and what is at work finishes",
        set.is_ok() && began && quiet && l.len() == 6 && done.len() == 2 && not.len() == 4 && not.iter().all(|s| str_of(s, "error").contains("this round stops at 55%")),
        format!("{:?}", l.iter().map(|s| (str_of(s, "status"), str_of(s, "error"))).collect::<Vec<_>>()),
    );
    let n = subs().len();
    let _ = be.chat_send(&c, &ask(3, 3, 300), &[]);
    let quiet = rests(&c);
    t.check("swarm: a week that is used further than that starts none, without a card", quiet && subs().len() == n && !open(&c) && text(&c).contains("and a big round stops at 55%"), format!("{}", subs().len() - n));

    // ---- Auto+: no card, the stop holds; what nobody can measure stays with the role's own number
    let a = chat(Freedom::Manual);
    let plus = be.chat_set(&a, None, None, Some(Freedom::Plus));
    used(Some(10.0));
    let _ = be.chat_send(&a, &ask(3, 3, 2500), &[]);
    // (a chat begins a moment after the message)
    let over = |c: &str| wait_until(15000, || crate::queue::at_work(&be.lock(), c)) && rests(c);
    let quiet = over(&a);
    let l = subs()[n..].to_vec();
    let _ = be.chat_send(&a, &ask(3, 3, 300), &[]);
    used(Some(70.0));
    let _ = over(&a);
    let full = subs()[n..].iter().filter(|s| str_of(s, "error").contains("stops at 55%")).count() + usize::from(text(&a).contains("and a big round stops at 55%"));
    let m = subs().len();
    used(None);
    let _ = be.chat_send(&a, &ask(3, 3, 1200), &[]);
    let _ = over(&a);
    let blind = subs()[m..].to_vec();
    let cards = ev.wait(300, |v| v["t"] == json!("approval") && v["tool"] == json!("swarm") && v["sid"] == json!(a));
    t.check(
        "swarm: in Auto+ no card comes, the stop holds all the same, and with a plan nobody can measure the role's own number stays",
        quiet && l.len() == 3 && most(&l) == 3 && full > 0 && blind.len() == 3 && most(&blind) == 1 && text(&a).contains("is not known here") && cards.is_none(),
        format!("{} at once, {} full, {} blind, {:?} {:?} {}", most(&l), full, most(&blind), cards, plus, text(&a).chars().take(2500).collect::<String>()),
    );

    // ---- the plan cannot be seen any more in the middle of a round: nothing new starts; and a number that is changed in the middle holds
    let run = |free: Freedom| {
        let c = chat(Freedom::Manual);
        let _ = be.chat_set(&c, None, None, Some(free));
        c
    };
    let g = run(Freedom::Plus);
    used(Some(10.0));
    let n = subs().len();
    let _ = be.chat_send(&g, &ask(4, 2, 3000), &[]);
    let began = wait_until(30000, || subs().len() >= n + 4 && subs()[n..].iter().filter(|s| s["status"] == json!("working")).count() == 2);
    used(None);
    let quiet = over(&g);
    let l = subs()[n..].to_vec();
    let unseen = l.iter().filter(|s| str_of(s, "error").contains("cannot see how much")).count();
    used(Some(30.0));
    let n = subs().len();
    let _ = be.chat_send(&g, &ask(4, 2, 3000), &[]);
    let began2 = wait_until(30000, || subs().len() >= n + 4 && subs()[n..].iter().filter(|s| s["status"] == json!("working")).count() == 2);
    let lower = be.swarm_stop_set(&pid, 20);
    let quiet2 = over(&g);
    let l2 = subs()[n..].to_vec();
    let _ = be.swarm_stop_set(&pid, 55);
    t.check(
        "swarm: when the plan cannot be seen any more nothing new starts, and a lower number holds for the round that runs",
        began && quiet && l.len() == 4 && unseen == 2 && l.iter().filter(|s| s["status"] == json!("done")).count() == 2 && lower.is_ok() && began2 && quiet2 && l2.iter().filter(|s| str_of(s, "error").contains("this round stops at 20%")).count() == 2,
        format!("{} {} {} {} {} {:?} {:?}", began, quiet, unseen, began2, quiet2, l.iter().map(|s| (str_of(s, "status"), str_of(s, "error"))).collect::<Vec<_>>(), l2.iter().map(|s| (str_of(s, "status"), str_of(s, "error"))).collect::<Vec<_>>()),
    );

    // ---- one that changes files, in a folder without git: one at a time, so there is no big round
    let _ = be.project_set_roster(&pid, &[json!({"name": "finder", "model": claude(), "maxCopies": 1, "permission": "write", "job": "repairs bugs"})]);
    let n = subs().len();
    let _ = be.chat_send(&g, &ask(2, 2, 300), &[]);
    let quiet = over(&g);
    let l = subs()[n..].to_vec();
    let _ = be.project_set_roster(&pid, &[json!({"name": "finder", "model": claude(), "maxCopies": 1, "permission": "read", "job": "finds bugs"})]);
    t.check("swarm: copies that change files in a folder without git stay with the role's number, and the architect hears why", quiet && l.len() == 2 && most(&l) == 1 && l.iter().all(|s| s["big"].is_null()) && text(&g).contains("not a git repository"), format!("{} {:?}", l.len(), l.iter().map(|s| (str_of(s, "status"), str_of(s, "error"))).collect::<Vec<_>>()));

    // ---- after a restart a part of a round is still one
    let began = run(Freedom::Plus);
    let n = subs().len();
    let _ = be.chat_send(&began, &ask(3, 3, 1500), &[]);
    let _ = over(&began);
    let l = subs()[n..].to_vec();
    used(Some(56.0));
    let again = l.first().map(|s| be.runs_restart_sub(&pid, s, "test"));
    let quiet = wait_until(20000, || subs()[n..].iter().filter(|s| str_of(s, "error").contains("this round stops at 55%")).count() == 1);
    t.check("swarm: a part that begins again after a restart keeps the round's stop", l.len() == 3 && l.iter().all(|s| s["big"] == json!({"many": 3, "stop": 55})) && again.as_ref().is_some_and(|r| r.is_ok()) && quiet, format!("{:?} {:?}", again, subs()[n..].iter().map(|s| (str_of(s, "status"), str_of(s, "error"), s["big"].clone())).collect::<Vec<_>>()));

    // ---- one press ends all of them, also in the moment in which they begin
    used(Some(10.0));
    let q = run(Freedom::Plus);
    let n = subs().len();
    let _ = be.chat_send(&q, &ask(12, 12, 20000), &[]);
    let first = wait_until(30000, || subs().len() > n);
    let _ = be.session_abort(&q);
    let quiet = wait_until(20000, || !crate::queue::at_work(&be.lock(), &q)) && { std::thread::sleep(std::time::Duration::from_millis(1500)); subs()[n..].iter().all(|x| !matches!(str_of(x, "status"), "working" | "queued" | "waiting")) };
    t.check("swarm: Stop while the round begins ends those too that have no record yet", first && quiet && subs()[n..].iter().all(|s| s["status"] != json!("done")), format!("{} {} {:?}", first, quiet, subs()[n..].iter().map(|s| str_of(s, "status").to_string()).collect::<Vec<_>>()));

    // ---- one press ends all of them, those that still wait too
    used(Some(10.0));
    let s = chat(Freedom::Manual);
    let plus = be.chat_set(&s, None, None, Some(Freedom::Plus));
    let n = subs().len();
    let _ = be.chat_send(&s, &ask(5, 3, 20000), &[]);
    let began = wait_until(30000, || subs()[n..].iter().filter(|x| x["status"] == json!("working")).count() == 3);
    let from = now_ms();
    let _ = be.session_abort(&s);
    let quiet = wait_until(15000, || subs()[n..].iter().all(|x| !matches!(str_of(x, "status"), "working" | "queued" | "waiting")));
    let l = subs()[n..].to_vec();
    t.check(
        "swarm: Stop in the chat ends all of them at once, and those that still waited never begin",
        plus.is_ok() && began && quiet && now_ms() - from < 12000 && !l.is_empty() && l.iter().all(|x| x["status"] != json!("done")),
        format!("{:?} {} {} {} ms {:?}", plus.err(), began, quiet, now_ms() - from, l.iter().map(|x| (str_of(x, "status"), str_of(x, "error"))).collect::<Vec<_>>()),
    );
    desk_end(&be, pids);
}
