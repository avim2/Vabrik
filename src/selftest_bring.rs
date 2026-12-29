// Chats from other programs (bring.rs, extensions\bring.mjs), end to end on made-up ones: found, brought over, gone on with by a
// maker's model and by one of this PC, in a project, again after they went on over there; and what stays on this PC does.
use super::chats_t::{claude, desk, desk_end, flat, local, turn};
use super::{Ev, T};
use crate::core::Backend;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// where a test's other programs keep their chats
pub fn elsewhere(cfg: &Config) -> PathBuf {
    cfg.state_dir.parent().unwrap_or(&cfg.state_dir).join("elsewhere")
}
/// a chat of Claude Code's: (what the owner said, what it answered) and a tool it used in between, `days` ago
pub fn made_up(cfg: &Config, n: u32, cwd: &Path, title: &str, turns: &[(&str, &str)], days: u64) -> PathBuf {
    let d = elsewhere(cfg).join("claude").join("projects").join(format!("p{}", n));
    let _ = std::fs::create_dir_all(&d);
    let f = d.join(format!("{:08}-0000-4000-8000-000000000000.jsonl", n));
    let at = |i: usize| stamp(&iso_for_file(now_ms() - days * 86_400_000 - 60_000 + i as u64 * 1000));
    let mut l = vec![json!({"type": "custom-title", "customTitle": title}).to_string()];
    for (i, (q, a)) in turns.iter().enumerate() {
        let row = |kind: &str, k: usize, m: Value| json!({"type": kind, "timestamp": at(i * 4 + k), "cwd": cwd, "message": m}).to_string();
        l.push(row("user", 0, json!({"role": "user", "content": q})));
        l.push(row("assistant", 1, json!({"id": format!("m{}", i), "role": "assistant", "model": "claude-opus-5-6", "content": [{"type": "tool_use", "id": format!("t{}", i), "name": "Read", "input": {"file_path": "till.py"}}]})));
        l.push(row("user", 2, json!({"role": "user", "content": [{"type": "tool_result", "tool_use_id": format!("t{}", i), "content": "print(1)"}]})));
        l.push(row("assistant", 3, json!({"id": format!("n{}", i), "role": "assistant", "model": "claude-opus-5-6", "content": [{"type": "text", "text": a}]})));
    }
    let _ = std::fs::write(&f, l.join("\n") + "\n");
    f
}
/// "2026-12-27T01-02-03-004Z", the form of a file's name, as a time is written in a chat
fn stamp(s: &str) -> String {
    let b: Vec<char> = s.chars().filter(|c| c.is_ascii_digit()).collect();
    let g = |a: usize, n: usize| b[a..a + n].iter().collect::<String>();
    format!("{}-{}-{}T{}:{}:{}.{}Z", g(0, 4), g(4, 2), g(6, 2), g(8, 2), g(10, 2), g(12, 2), g(14, 3))
}

pub fn bring_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("bring");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &ab, base)));
    if res.is_err() {
        t.check("bring end-to-end ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path, base: &Path) {
    let ws = ab.join("ws");
    let (shop, private) = (ws.join("shop"), ws.join("h1like").join("prog1"));
    let _ = std::fs::create_dir_all(&shop);
    let list = |v: &Value| -> Vec<Value> { v["apps"].as_array().into_iter().flatten().flat_map(|a| a["chats"].as_array().cloned().unwrap_or_default()).collect() };
    let no = |n: u32| format!("claude:{:08}-0000-4000-8000-000000000000", n);
    let states = |v: &Value| (1..=5).map(|n| list(v).iter().find(|c| c["no"] == json!(no(n))).map(|c| str_of(c, "state").to_string()).unwrap_or_default()).collect::<Vec<_>>().join(" ");
    let id = |n: u32| str_of(&be.lock().index["brought"][&no(n)], "id").to_string();
    let row = |n: u32| be.list_sessions().into_iter().find(|r| r["id"] == json!(id(n))).unwrap_or_default();
    let to_local = || std::fs::read_to_string(base.join("fake").join("requests.jsonl")).unwrap_or_default().lines().last().map(str::to_string).unwrap_or_default();
    let to_claude = || std::fs::read_to_string(ab.join("claude.jsonl.prompts")).unwrap_or_default();

    let none = be.bring_find();
    t.check("bring: a PC without such programs has nothing to bring", none.as_ref().is_ok_and(|v| list(v).is_empty()), format!("{:?}", none));

    let first = made_up(cfg, 1, &shop, "The till", &[("Fix the till, PLUM-7", "The till is fixed, PEAR-7")], 0);
    made_up(cfg, 2, &private, "A private", &[("Look at the login", "It looks fine")], 1);
    made_up(cfg, 3, Path::new(crate::os::says(r"Q:\gone\since", "/srv/gone/since")), "Names a folder", &[(&format!("Read {}", private.join("notes.txt").display()), "I read it")], 2);
    let old = made_up(cfg, 4, &shop, "Long ago", &[("An old question", "An old answer")], 60);
    made_up(cfg, 5, &shop, "Left out", &[("Not this one", "Fine")], 3);
    let before = std::fs::read(&first).unwrap_or_default();
    let v = be.bring_find().unwrap_or_default();
    t.check("bring: what is there is found, newest first, and where it lies is not told", states(&v) == "new new new new new" && list(&v)[0]["title"] == json!("The till") && !v.to_string().contains("elsewhere"), v.to_string());

    let r = be.bring_take(&[no(4), no(1), no(2), no(3), "claude:unknown".into()], true);
    t.check("bring: what was chosen comes, the rest does not", r.as_ref().is_ok_and(|r| r["done"] == json!(4) && r["first"] == json!(id(1)) && r["failed"] == json!([])) && id(5).is_empty() && be.bring_now().is_none(), format!("{:?}", r));
    let (a, d) = (row(1), row(4));
    let days = now_ms().saturating_sub(d["updated"].as_f64().unwrap_or(0.0) as u64) / 86_400_000;
    t.check(
        "bring: each stands in the list with its title, its folder and its time; the old one in the archive",
        a["title"] == json!("The till") && a["cwd"] == json!(shop) && a["archived"] == json!(false) && d["archived"] == json!(true) && (59..=60).contains(&days) && a["model"]["label"].is_string(),
        format!("{} | {} | {} days", a, d, days),
    );
    let h = be.chat_history(&id(1)).unwrap_or_default();
    let by = h["history"].as_array().into_iter().flatten().find(|e| e["role"] == json!("assistant")).map(|e| e["by"].clone()).unwrap_or_default();
    t.check("bring: the chat is shown as it was, each answer with the model that gave it", flat(&h).first().is_some_and(|x| x == "U Fix the till, PLUM-7") && flat(&h).last().is_some_and(|x| x == "A The till is fixed, PEAR-7") && by["label"] == json!("Claude Opus 5.6"), format!("{:?} {}", flat(&h), by));
    t.check("bring: over there nothing changed", std::fs::read(&first).unwrap_or_default() == before && !before.is_empty(), String::new());

    // who goes on with it hears what was said
    let set = be.chat_set(&id(1), Some(&claude()), None, None);
    let e = turn(be, ev, &id(1), "And now?\n@say CLAUDE-GOES-ON");
    let p = to_claude();
    t.check("bring: Claude goes on with it and gets what was said before", set.is_ok() && e.is_ok() && p.contains("PLUM-7") && p.contains("PEAR-7") && flat(&be.chat_history(&id(1)).unwrap_or_default()).last().is_some_and(|x| x.contains("CLAUDE-GOES-ON")), format!("{:?} {:?} {}", set.err(), e.err(), p.chars().take(500).collect::<String>()));
    let set = be.chat_set(&id(4), Some(&local()), None, None);
    let e = turn(be, ev, &id(4), "What was it about?");
    let p = to_local();
    t.check("bring: a model on this PC reads all of it itself", set.is_ok() && e.is_ok() && p.contains("An old question") && p.contains("An old answer") && p.contains("print(1)"), format!("{:?} {:?} {}", set.err(), e.err(), p.chars().take(700).collect::<String>()));

    // what stays on this PC
    let n0 = to_claude().len();
    let (b, c) = (row(2), row(3));
    let (no1, no2) = (be.chat_set(&id(2), Some(&claude()), None, None), be.chat_set(&id(3), Some(&claude()), None, None));
    let third = id(3);
    be.lock().index["chats"][&third]["model"] = claude();
    let no3 = turn(be, ev, &id(3), "@say NEVER");
    t.check(
        "bring: a chat of a folder that stays on this PC, or in which one came up, is not handed to a maker's model",
        b["cwd"] == json!(private) && c["cwd"] == json!(ws.join("Chats")) && no1.as_ref().is_err_and(|e| e.contains("stays on this PC")) && no2.as_ref().is_err_and(|e| e.contains("came up in this chat")) && no3.is_err() && to_claude().len() == n0,
        format!("{} {} {:?} {:?} {:?}", b["cwd"], c["cwd"], no1, no2, no3),
    );

    // again: it went on over there
    let v = be.bring_find().unwrap_or_default();
    let s1 = states(&v);
    made_up(cfg, 1, &shop, "The till", &[("Fix the till, PLUM-7", "The till is fixed, PEAR-7"), ("More over there", "Yes, FIG-7")], 0);
    made_up(cfg, 2, &private, "A private", &[("Look at the login", "It looks fine"), ("And the logout?", "Fine too, LIME-7")], 0);
    let v = be.bring_find().unwrap_or_default();
    let (was1, was2) = (id(1), id(2));
    let _ = be.session_rename(&was2, "My own name for it");
    let r = be.bring_take(&[no(1), no(2)], true);
    let said = |s: &str| flat(&be.chat_history(s).unwrap_or_default()).join("\n");
    t.check("bring: what is here is known, and what went on over there since", s1 == "same same same same new" && states(&v) == "more more same same new", format!("{} | {}", s1, states(&v)));
    t.check(
        "bring: a chat that went on in both places stands beside the one here; one that only went on there is brought up to date and keeps its name",
        r.is_ok() && id(1) != was1 && said(&was1).contains("CLAUDE-GOES-ON") && said(&id(1)).contains("FIG-7") && id(2) == was2 && said(&was2).contains("LIME-7") && row(2)["title"] == json!("My own name for it"),
        format!("{:?} {} {} {} {}", r, id(1) != was1, id(2) == was2, said(&id(2)), row(2)["title"]),
    );

    // a project with that folder
    let pid = be.project_create("Shop", &shop.to_string_lossy(), &local(), None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let r = be.bring_take(&[no(5)], false);
    let e = row(5);
    t.check("bring: a chat of a project's folder stands in the project, with its architect", r.is_ok() && e["project"] == json!(pid) && be.chat_pick(&id(5)).model["id"] == json!("fake-endpoint"), format!("{:?} {}", r, e));
    // a chat deleted here can be brought again
    let _ = be.session_delete(&id(5), true);
    let v = be.bring_find().unwrap_or_default();
    t.check("bring: one that was deleted here is new again", states(&v).ends_with("new"), states(&v));
    // stopped at once: what came stays, and nothing half-written is left
    for n in 100..500 {
        made_up(cfg, n, &shop, &format!("Many {}", n), &[("One of many", "Yes")], 1);
    }
    let _ = be.bring_find();
    let b2 = be.clone();
    let w = std::thread::spawn(move || b2.bring_take(&(100..500).map(|n| format!("claude:{:08}-0000-4000-8000-000000000000", n)).collect::<Vec<_>>(), false));
    while be.bring_now().is_none() && !w.is_finished() {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let twice = be.bring_take(&[no(5)], false);
    be.bring_stop();
    let r = w.join().unwrap_or(Err("panic".into())).unwrap_or_default();
    let half = std::fs::read_dir(&cfg.sessions_dir).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().ends_with(".part")).count();
    let n = be.list_sessions().iter().filter(|r| str_of(r, "title").starts_with("Many ")).count() as u64;
    t.check("bring: it can be stopped, not begun twice, and what came until then stays", twice.is_err() && r["done"].as_u64() == Some(n) && half == 0 && be.bring_now().is_none(), format!("{:?} {} {} listed, {} half", twice, r, n, half));
    let _ = old;
}
