// "Vabrik chooses" (ladder.rs), end to end with stand-ins for the makers' programs. What must hold: the model is chosen with the first
// message and stays; only one that may answer in that place, never one paid by use; the chat says which and why, once, and the message
// itself is untouched; a choice by hand always wins; a folder that stays on this PC gets a model of this PC; nothing is changed after a refusal.
use super::back_t::{talk, turn};
use super::chats_t::{claude, desk, desk_end};
use super::T;
use crate::freedom::Freedom;
use crate::ladder::{mref, NAME};
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;

pub fn choose_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("choose");
    let (be, _rx, cfg) = desk(&ab, llm, &[]);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        be.claude_check();
        be.codex_check();
        let new = |dir: Option<&str>| be.chat_new(None, dir, Some(&mref()), None, Some(Freedom::Auto));
        let model = |c: &str| { let v = be.chat_view(c).unwrap_or_default(); (str_of(&v["model"], "provider").to_string(), str_of(&v["model"], "id").to_string(), str_of(&v, "thinking").to_string()) };
        let lines = |c: &str| -> Vec<Value> { be.chat_history(c).unwrap_or_default()["history"].as_array().into_iter().flatten().filter(|h| h["chose"].is_object()).cloned().collect() };
        let row = |c: &str| be.list_sessions().into_iter().find(|r| r["id"] == json!(c)).unwrap_or_default();
        let last = || be.lock().index["last"].clone();
        let used = |maker: &str, n: f64| be.plans_put(maker, vec![json!({"t": crate::plans::WEEK, "used": n, "resets": now_ms() + 86_400_000})], true);
        // ---- the first entry of the menu; nothing is decided before the first message
        let cat = be.chat_catalogue();
        let c = new(None).unwrap_or_default();
        let v = be.chat_view(&c).unwrap_or_default();
        t.check(
            "choose: the menu has it, and a new chat says that nothing is chosen yet",
            cat["choose"]["label"] == json!(NAME) && !cat["list"].to_string().contains("\"vabrik\"") && v["model"]["label"] == json!(NAME) && v["levels"] == json!([]) && crate::ladder::is(&last()) && be.chat_catalogue()["last"]["id"] == json!("choose"),
            format!("{} | {} {}", cat["choose"], v["model"], v["levels"]),
        );
        // ---- something to write: the usual model; the chat says which and why
        used("claude", 38.0);
        let said = turn(&be, &c, "Write a letter to the CEDAR7 club\n@say Dear club");
        let (m, l, h) = (model(&c), lines(&c), be.chat_history(&c).unwrap_or_default()["history"].clone());
        let at = h.as_array().and_then(|a| a.iter().position(|x| x["chose"].is_object())).unwrap_or(0);
        t.check(
            "choose: something to write goes to the usual model, and the line under the message says which one and why",
            said.contains("Dear club") && m == ("claude".into(), "claude-sonnet-5-6".into(), "medium".into()) && l.len() == 1 && str_of(&l[0], "text").starts_with("Vabrik chose ") && str_of(&l[0], "text").contains("effort medium") && str_of(&l[0], "text").ends_with("62 % of its plan left") && at > 0 && h[at - 1]["role"] == json!("user") && !h[at - 1].to_string().contains("Vabrik chose"),
            format!("{} {:?} {}", said, m, json!(l)),
        );
        // ---- it stays, whatever comes next
        turn(&be, &c, "Now build me a whole app from it\n@say built");
        t.check("choose: it is chosen once, and said once", model(&c) == m && lines(&c).len() == 1 && row(&c)["model"]["id"] == json!("claude-sonnet-5-6"), format!("{:?} {}", model(&c), lines(&c).len()));
        // ---- something to build: the strongest, thinking hard; and the program is really started that way
        let b = new(None).unwrap_or_default();
        turn(&be, &b, "Build a small game about ELM4\n@say ok");
        let argv = std::fs::read_to_string(ab.join("claude.jsonl")).unwrap_or_default().lines().last().unwrap_or("").to_string();
        t.check("choose: something to build goes to the strongest", model(&b) == ("claude".into(), "claude-opus-5-6".into(), "high".into()) && argv.contains("claude-opus-5-6"), format!("{:?} {}", model(&b), one_line(&argv, 300)));
        // ---- its plan is nearly used up: another maker's
        used("claude", 97.0);
        used("codex", 20.0);
        let x = new(None).unwrap_or_default();
        turn(&be, &x, "Build a small game about FIR2\n@say ok");
        let mx = model(&x);
        t.check("choose: with the plan nearly used up it is another maker's", mx.0 == "codex" && str_of(&lines(&x).pop().unwrap_or_default(), "text").contains("80 % of its plan left"), format!("{:?} {}", mx, json!(lines(&x))));
        // ---- a maker that the owner switched off for chats is not chosen
        used("claude", 10.0);
        let off = be.project_provider_switch(crate::chats::PLAIN, "claude", true);
        let o = new(None).unwrap_or_default();
        turn(&be, &o, "Build a small game about OAK8\n@say ok");
        let mo = model(&o);
        let _ = be.project_provider_switch(crate::chats::PLAIN, "claude", false);
        t.check("choose: a maker that is switched off is not chosen", mo.0 == "codex", format!("{:?} {:?}", mo, off.err()));
        // ---- a folder that stays on this PC: a model of this PC, and one that is known to load
        be.lock().index["loads"]["loads"] = json!(2.0);
        let prog = ab.join("ws").join("h1like").join("prog1");
        let p = new(Some(&prog.to_string_lossy()));
        let sent = p.as_ref().map(|p| turn(&be, p, "Build a list of the ports in here")).unwrap_or_else(|e| e.clone());
        let mp = p.as_ref().map(|p| model(p)).unwrap_or_default();
        t.check("choose: a folder that stays on this PC gets a model of this PC", mp.0 == "local" && mp.1 == "loads" && !lines(p.as_deref().unwrap_or("")).is_empty(), format!("{:?} {}", mp, one_line(&sent, 200)));
        // ---- by hand: it wins, and the next chat is still left to Vabrik
        let r = be.chat_set(&b, Some(&claude()), None, None);
        turn(&be, &b, "And a second level\n@say second");
        let next = be.chat_new(None, None, None, None, None).unwrap_or_default();
        t.check(
            "choose: a model chosen by hand wins, and the next chat is left to Vabrik again",
            r.is_ok() && json!(claude())["id"] == json!(model(&b).1) && crate::ladder::is(&last()) && be.chooses(&next) && !be.chooses(&b),
            format!("{:?} {}", model(&b), last()),
        );
        // ---- before the first message somebody takes a model after all
        let _ = be.chat_set(&next, Some(&claude()), Some("low"), None);
        turn(&be, &next, "Build a small game\n@say ok");
        t.check("choose: taken by hand before the first message, nothing is chosen", model(&next).1 == str_of(&json!(claude()), "id") && lines(&next).is_empty(), format!("{:?} {}", model(&next), json!(lines(&next))));
        // ---- a refusal changes nothing
        let d = new(None).unwrap_or_default();
        turn(&be, &d, "Build something\n@refuse");
        let md = model(&d);
        turn(&be, &d, "Then something else\n@say fine");
        t.check("choose: after a refusal the model stays", !md.1.is_empty() && model(&d) == md && lines(&d).len() == 1 && !be.chooses(&d), format!("{:?} {:?} {}", md, model(&d), talk(&be, &d).join(" / ")));
        // ---- what begins by itself gets a real model, and an app that does not know the entry is told of none
        let first = be.chat_first(&cfg.workspace);
        let who = crate::phonefiles::Who { fp: "", key: &"0".repeat(64), cid: 0 };
        let ask = |q: Value| be.phone_handle(&who, "catalog", &q, &[], &Default::default()).unwrap_or_default();
        let (old, now) = (ask(json!({"all": true})), ask(json!({"all": true, "choose": true})));
        t.check(
            "choose: a planned task gets a real model, and an app from before sees no entry it cannot read",
            first.as_ref().is_ok_and(|f| f.0["provider"] != json!("vabrik")) && !old.to_string().contains("\"vabrik\"") && old["last"]["id"].is_string() && now["choose"]["id"] == json!("choose") && now["last"]["id"] == json!("choose"),
            format!("{:?} {} {}", first, old["last"], now["last"]),
        );
        // ---- nobody could answer
        for m in ["claude", "codex", "gemini", "devin"] {
            let _ = be.project_provider_switch(crate::chats::PLAIN, m, true);
        }
        let none = be.chosen_for(None, &cfg.workspace, crate::ladder::Work::Code);
        t.check("choose: without a maker it is one of this PC", none.as_ref().is_ok_and(|c| c.model["provider"] == json!("local")), format!("{:?}", none));
    }));
    if res.is_err() {
        t.check("choose ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}
