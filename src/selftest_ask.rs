// What the owner asks of a chat beyond writing to its model: the / commands (commands.rs), room in the context (context.rs) and an answer
// beside the work (aside.rs), with the stand-in Claude and the local stand-in. The same from the phone: phoneask.rs.
use super::chats_t::{claude, flat, lines, local, turn};
use super::{wait_until, Ev, T};
use crate::core::Backend;
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;

fn asides(be: &Backend, sid: &str) -> Vec<Value> {
    let h = be.chat_history(sid).unwrap_or_default();
    h["history"].as_array().into_iter().flatten().filter(|m| m["role"] == json!("aside")).cloned().collect()
}
pub fn asks(t: &mut T, be: &Backend, ev: &mut Ev, ab: &Path) {
    let c = be.chat_new(None, None, Some(&claude()), None, None).unwrap_or_default();
    let two = turn(be, ev, &c, "One\n@say FIRST").is_ok() && turn(be, ev, &c, "Two\n@say SECOND").is_ok();
    let cmd = |t: &str| be.command(Some(&c), None, t);
    // ---- commands
    let copy = cmd("/copy");
    let name = cmd("/rename Bread for Sunday");
    let row = be.chat_row(&c).unwrap_or_default();
    let ask = cmd("/explain the second answer");
    let plain = [cmd("/etc/hosts is a file"), cmd("hello")].iter().all(|r| r.as_ref().is_ok_and(|v| v["plain"] == json!(true)));
    let save = cmd("/save tidy Tidy up what I wrote").is_ok() && cmd("/tidy now").is_ok_and(|v| str_of(&v, "send").starts_with("Tidy up what I wrote"));
    let gone = cmd("/forget tidy").is_ok() && cmd("/tidy now").is_ok_and(|v| v["plain"] == json!(true));
    let own = cmd("/save stop Something else").is_err();
    t.check(
        "commands: what Vabrik does itself is done, what is for the model comes back as words, and a path is no command",
        two && copy.as_ref().is_ok_and(|v| v["copy"] == json!("SECOND")) && name.is_ok() && row["title"] == json!("Bread for Sunday") && ask.as_ref().is_ok_and(|v| str_of(v, "send").contains("the second answer")) && plain,
        format!("{} {:?} {:?} {} {:?} {}", two, copy, name, row["title"], ask, plain),
    );
    t.check("commands: one of their own is kept, used and forgotten, and never takes the place of Vabrik's", save && gone && own, format!("{} {} {}", save, gone, own));
    let fork = cmd("/fork").ok().map(|v| str_of(&v, "open").to_string()).unwrap_or_default();
    let same = !fork.is_empty() && fork != c && be.chat_history(&fork).map(|h| flat(&h)).unwrap_or_default() == be.chat_history(&c).map(|h| flat(&h)).unwrap_or_default();
    t.check("commands: /fork gives a second chat with the same words", same, fork.clone());
    let f = cmd("/export").ok().map(|v| str_of(&v, "file").to_string()).unwrap_or_default();
    let words = std::fs::read_to_string(&f).unwrap_or_default();
    t.check("commands: /export writes the chat as text", words.contains("FIRST") && words.contains("SECOND") && words.contains("Bread for Sunday"), format!("{} {}", f, words.len()));

    // ---- room in the context
    let v = be.context_view(&c).unwrap_or_default();
    t.check("context: a Claude chat says what fills it", v["total"].as_u64().unwrap_or(0) > 0 && v["parts"].as_array().is_some_and(|p| !p.is_empty()) && v["can"] == json!(true), v.to_string());
    let log = ab.join("claude.jsonl");
    let n = lines(&log).len();
    let r = be.session_compact(&c, "keep the recipe");
    let l = lines(&log);
    let sent = l.get(n).cloned().unwrap_or_default()["argv"].to_string();
    let said = lines(&ab.join("claude.jsonl.prompts")).last().map(|p| str_of(p, "prompt").to_string()).unwrap_or_default();
    let after = be.context_view(&c).unwrap_or_default();
    t.check(
        "context: \"Compact now\" gives Claude's program its own order, on the same chat, with no tool; the chat goes on after it",
        r.is_ok() && l.len() == n + 1 && sent.contains("--resume") && said == "/compact keep the recipe" && after["times"] == json!(1) && turn(be, ev, &c, "Three\n@say THIRD").is_ok(),
        format!("{:?} {} {:?} {}", r, sent, said, after["times"]),
    );
    let none = be.chat_new(None, None, Some(&claude()), None, None).unwrap_or_default();
    let r = be.session_compact(&none, "");
    t.check("context: an empty chat has nothing to sum up, and says so", r.is_err(), format!("{:?}", r));
    let _ = be.session_delete(&none, true);

    // ---- beside the work
    let on = be.aside_set(true);
    let k = ev.mark();
    let _ = be.chat_send(&c, "Long one\n@sleep 6000\n@say WORK", &[]);
    let busy = ev.wait(20000, |v| v["t"] == json!("working") && v["on"] == json!(true) && v["sid"] == json!(c)).is_some();
    let n = lines(&log).len();
    let _ = be.chat_send(&c, "How far are you?\n@say ASKED\n@say Half of it is done.", &[]);
    let a = wait_until(20000, || !asides(be, &c).is_empty());
    let l = asides(be, &c);
    let still = be.chat_history(&c).is_ok_and(|h| h["streaming"] == json!(true));
    let q = be.chat_view(&c).unwrap_or_default()["queue"].clone();
    // (the program of the work itself may write its line only now: the one on the side keeps no chat)
    let args = lines(&log).get(n..).unwrap_or_default().iter().map(|v| v["argv"].to_string()).filter(|a| a.contains("--no-session-persistence")).collect::<Vec<_>>();
    t.check(
        "beside the work: a question to Claude is answered while the work goes on, by the same model, with no tool, and it waits no more",
        on.is_ok() && busy && a && still && l.len() == 1 && l[0]["a"] == json!("Half of it is done.") && q["list"].as_array().is_none_or(Vec::is_empty) && args.len() == 1 && args[0].contains("claude-sonnet-5-5") && args[0].contains(r#""--tools","""#),
        format!("{:?} {} {} {} {:?} {} {:?}", on.err(), busy, a, still, l, q, args.iter().map(|a| a.chars().take(400).collect::<String>()).collect::<Vec<_>>()),
    );
    let _ = be.chat_send(&c, "And do it shorter\n@say CHANGE\n@say I would do it shorter.", &[]);
    let b = wait_until(20000, || asides(be, &c).len() == 2);
    let l = asides(be, &c);
    let q = be.chat_view(&c).unwrap_or_default()["queue"].clone();
    t.check(
        "beside the work: what would change the work waits for the owner's word, and the answer says so",
        b && l[1]["then"] == json!("stop") && q["list"].as_array().is_some_and(|l| l.len() == 1),
        format!("{} {:?} {}", b, l, q),
    );
    if let Some(id) = q["list"][0]["id"].as_str() {
        let _ = be.queue_take(&c, id);
    }
    let _ = be.aside_set(false);
    let end = ev.wait(30000, |v| v["sid"] == json!(c) && v["t"] == json!("working") && v["on"] == json!(false)).is_some();
    let h = be.chat_history(&c).map(|h| flat(&h)).unwrap_or_default();
    let whole = h.iter().filter(|x| *x == "A WORK").count() == 1 && !h.iter().any(|x| x.starts_with("U ") && x.contains("How far"));
    t.check("beside the work: the work itself never hears of it and ends as it would have", end && whole, format!("{} {:?}", end, h));
    let _ = ev.since(k);
    let idle = be.aside(&c, "", None);
    t.check("beside the work: when nothing works there is nothing to ask on the side, and it says so", idle.is_err(), format!("{:?}", idle));
    // a model on this PC, while a card waits
    let m = be.chat_new(None, None, Some(&local()), None, None).unwrap_or_default();
    let _ = be.chat_send(&m, "TOOLWRITE2 please", &[]);
    let card = ev.wait(30000, |v| v["sid"] == json!(m) && v["t"] == json!("approval"));
    let r = be.aside(&m, "SIDEASK how far?", None);
    let a = wait_until(20000, || !asides(be, &m).is_empty());
    let l = asides(be, &m);
    if let Some(c) = &card {
        let _ = be.session_approval(&m, str_of(c, "reqId"), false);
    }
    t.check("beside the work: a model on this PC answers the same way", card.is_some() && r.is_ok() && a && l[0]["a"] == json!("Half of it is done."), format!("{} {:?} {:?}", card.is_some(), r.err(), l));
    wait_until(20000, || be.chat_history(&m).is_ok_and(|h| h["streaming"] == json!(false)));
    for id in [&c, &fork, &m] {
        let _ = be.session_delete(id, true);
    }
    let _ = std::fs::remove_file(&f);
}
