// The subagents of a chat (subagents.rs) end to end: the real agent, and stand-ins for the models. One chat's model hands pieces of work to
// another model, and gets their reports. What must hold: they know only their brief, they may no more than the chat, nothing goes to a
// company that may not have it, and one that declines ends it.
use super::chats_t::{desk, desk_end, flat};
use super::service_t::{Fake, KEY};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn subs_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("subs");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &cfg, &ab)));
    if res.is_err() {
        t.check("subagents end-to-end ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path) {
    let f = Fake::start();
    let ws = ab.join("ws");
    let base = format!("http://127.0.0.1:{}/v1", f.port);
    let mut v = json!({"id": "", "known": "", "name": "Stand-in", "base": base, "api": "openai-completions"});
    let looked = be.service_look(&v, KEY).unwrap_or_default();
    let of = |id: &str| looked["models"].as_array().into_iter().flatten().find(|m| m["id"] == json!(id)).cloned().unwrap_or_default();
    (v["limit"], v["models"]) = (json!(5.0), json!([of("deep-1"), of("a/b:free")]));
    let sv = be.service_keep(&v, KEY).unwrap_or_default();
    let model = |m: &str| json!({"provider": "service", "id": format!("{}/{}", sv, m)});
    let local = |m: &str| json!({"provider": "local", "id": m});
    let here = ws.join("Chats");
    std::fs::create_dir_all(&here).unwrap();
    std::fs::write(here.join("note.txt"), "The tea is green.\n").unwrap();
    let answers = |c: &str| be.chat_history(c).map(|h| (h["streaming"] == json!(false), flat(&h).into_iter().filter(|l| l.starts_with("A ") && l.len() > 2).collect::<Vec<_>>())).unwrap_or_default();
    // a turn from its message to its end; what the model said last
    let turn = |c: &str, say: &str| -> String {
        let n = answers(c).1.len();
        if let Err(e) = be.chat_send(c, say, &[]) {
            return format!("not sent: {}", e);
        }
        wait_until(90000, || { let (still, l) = answers(c); still && l.len() > n });
        answers(c).1.last().cloned().unwrap_or_default()
    };
    let row = |c: &str| be.list_sessions().into_iter().find(|r| r["id"] == json!(c)).unwrap_or_default();
    let names = |b: &Value| b["tools"].as_array().into_iter().flatten().filter_map(|x| x["function"]["name"].as_str().map(String::from)).collect::<Vec<_>>();
    let posts_of = |from: usize, m: &str| f.posts()[from..].iter().filter(|q| q.body["model"] == json!(m)).map(|q| q.body.clone()).collect::<Vec<_>>();
    let hand = |v: Value| format!("@hand {}", v);

    // chosen or not
    let c = be.chat_new(None, None, Some(&model("deep-1")), None, None).unwrap_or_default();
    turn(&c, "hello");
    let before = f.posts().last().map(|q| names(&q.body)).unwrap_or_default();
    let put = be.subagents_set(&c, Some(&model("a/b:free")), None);
    t.check("Subagents: a chat has none until the owner chooses a model for them", !before.is_empty() && !before.iter().any(|n| n == "subagents") && put.as_ref().is_ok_and(|v| v["subagents"]["label"] == json!("B Free")), format!("{:?} {:?}", before, put));
    let n = f.posts().len();
    let said = turn(&c, &hand(json!({"tasks": ["@say one PIECE-A", "@say two PIECE-B"]})));
    let (lead, subs) = (posts_of(n, "deep-1"), posts_of(n, "a/b:free"));
    let tool = lead.first().and_then(|b| b["tools"].as_array().into_iter().flatten().find(|x| x["function"]["name"] == json!("subagents")).cloned()).unwrap_or_default();
    t.check("Subagents: then the chat's model has the tool, in the next turn of the same chat", tool["function"]["parameters"]["properties"]["tasks"]["items"]["type"] == json!("string"), tool.to_string());
    t.check("Subagents: both work on the other model, and their reports come back to the first", subs.len() == 2 && said.contains("REPORT one PIECE-A") && said.contains("REPORT two PIECE-B") && said.contains("subagent 1 of 2, B Free"), format!("{} {}", subs.len(), said));
    let whole = subs.iter().map(|b| b.to_string()).collect::<String>();
    t.check("Subagents: each knows its own brief and nothing of the chat", !whole.contains("hello") && !whole.contains("@hand") && subs.iter().all(|b| b.to_string().contains("PIECE-A") != b.to_string().contains("PIECE-B")), whole.chars().take(600).collect::<String>());
    t.check("Subagents: they only read, and have no subagents of their own", subs.iter().all(|b| { let l = names(b); l.iter().any(|n| n == "read") && !l.iter().any(|n| ["write", "edit", "bash", "subagents"].contains(&n.as_str())) }), format!("{:?}", subs.first().map(|b| names(b))));
    let r = row(&c);
    let l = r["subs"].as_array().cloned().unwrap_or_default();
    let open = l.first().map(|s| be.sub_open(str_of(s, "id")).unwrap_or_default()).unwrap_or_default();
    t.check("Subagents: they stand under the chat, which is in no project for it, and each can be opened", l.len() == 2 && l.iter().all(|s| s["status"] == json!("done") && s["role"] == json!("subagent")) && r["project"].is_null() && flat(&open).iter().any(|x| x.contains("REPORT")), format!("{} {:?}", r, flat(&open)));
    let said = turn(&c, &hand(json!({"tasks": "@read what does note.txt say?"})));
    t.check("Subagents: one works in the chat's own folder", said.contains("Paid words.") && posts_of(n, "a/b:free").last().is_some_and(|b| b.to_string().contains("The tea is green")), said);

    // what they may
    let task = hand(json!({"tasks": ["@write made.txt"], "may_change": true}));
    let n = answers(&c).1.len();
    let _ = be.chat_send(&c, &task, &[]);
    let card = ev.wait(60000, |v| v["t"] == json!("approval") && v["tool"] == json!("write"));
    let (sid, req) = card.as_ref().map(|v| (str_of(v, "sid").to_string(), str_of(v, "reqId").to_string())).unwrap_or_default();
    let waits = row(&c);
    let none = !here.join("made.txt").exists();
    let _ = be.session_approval(&sid, &req, true);
    wait_until(60000, || { let (still, l) = answers(&c); still && l.len() > n });
    let said = answers(&c).1.last().cloned().unwrap_or_default();
    t.check("Subagents: one that may change files asks the owner first, and the chat shows that it waits", sid != c && none && waits["status"] == json!("waiting") && waits["subs"].as_array().is_some_and(|l| l.iter().any(|s| s["status"] == json!("waiting") && s["approvals"][0]["what"] == json!("made.txt"))), format!("{:?} {}", card, waits));
    t.check("Subagents: ... and after the yes the file is in the chat's folder, and the chat's model knows of it", here.join("made.txt").is_file() && said.contains("made.txt (created)"), said);

    // one declines
    let n = f.posts().len();
    let a = turn(&c, &hand(json!({"tasks": ["@refuse the second drawer"]})));
    let k = posts_of(n, "a/b:free").len();
    let b = turn(&c, &hand(json!({"tasks": ["@refuse the second drawer"]})));
    t.check("Subagents: a declined task ends there, and the same one is not handed out again", k == 1 && a.contains("DECLINED the task") && a.contains("STOP.") && b.contains("was declined by B Free") && posts_of(n, "a/b:free").len() == 1, format!("{} | {}", a, b));

    // stopped with the chat
    let _ = be.chat_send(&c, &hand(json!({"tasks": ["@long one"]})), &[]);
    let began = wait_until(30000, || f.posts().last().is_some_and(|q| q.body["model"] == json!("a/b:free") && q.sent > 3));
    let _ = be.session_abort(&c);
    let ended = wait_until(20000, || row(&c)["subs"].as_array().is_some_and(|l| l.last().is_some_and(|s| s["status"] == json!("stopped"))) && answers(&c).0);
    t.check("Subagents: Stop on the chat stops them too", began && ended, format!("{} {}", began, row(&c)["subs"]));

    // where a company may not
    let forced = ws.join("h1like").join("prog1");
    let shut = be.chat_new(None, Some(&forced.to_string_lossy()), Some(&local("fake-endpoint")), None, None).unwrap_or_default();
    let r = be.subagents_set(&shut, Some(&model("a/b:free")), None);
    // (chosen before the folder was closed: asked again at the call)
    be.lock().index["chats"][&shut]["subs"] = json!({"model": model("a/b:free"), "thinking": "off"});
    let n = f.posts().len();
    let v = be.subagents_run(&shut, &json!({"tasks": ["@say hello"]}));
    t.check("Subagents: in a folder that stays on this PC no company's model can be one, when it is chosen and at every call", r.as_ref().is_err_and(|e| e.contains("stays on this PC")) && v["isError"] == json!(true) && str_of(&v, "text").contains("stays on this PC") && f.posts().len() == n, format!("{:?} {}", r, v));
    let r = be.subagents_set(&shut, Some(&local("loads")), None);
    t.check("Subagents: ... and one on this PC can", r.as_ref().is_ok_and(|v| v["subagents"]["id"] == json!("loads")), format!("{:?}", r));
    // (the chat itself is in no such folder, but it spoke of one)
    let cu = be.chat_new(None, None, Some(&local("fake-endpoint")), None, None).unwrap_or_default();
    let put = be.subagents_set(&cu, Some(&model("a/b:free")), None).is_ok();
    turn(&cu, &format!("What is in {}?", forced.join("plan.txt").display()));
    let n = f.posts().len();
    let v = be.subagents_run(&cu, &json!({"tasks": ["@say hello"]}));
    let again = be.subagents_set(&cu, Some(&model("a/b:free")), None);
    t.check("Subagents: ... nor where such a folder came up in the chat", put && v["isError"] == json!(true) && str_of(&v, "text").contains("came up in this chat") && f.posts().len() == n && again.is_err(), format!("{} {} {:?}", put, v, again));
    let dir = ws.join("shut");
    let _ = std::fs::create_dir_all(&dir);
    let pid = be.project_create("Shut", &dir.to_string_lossy(), &local("fake-endpoint"), Some(&json!({"mode": "local-only", "providers": []}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let pc = be.chat_new(Some(&pid), None, None, None, None).unwrap_or_default();
    let r = be.subagents_set(&pc, Some(&model("a/b:free")), None);
    t.check("Subagents: nor in a project that is closed to it", !pc.is_empty() && r.as_ref().is_err_and(|e| e.contains("stays on this PC")), format!("{:?}", r));

    // two models on this PC that take turns: the first gives the room up, and gets it back
    let two = be.chat_new(None, None, Some(&local("fake-endpoint")), None, None).unwrap_or_default();
    let r = be.subagents_set(&two, Some(&local("loads")), None);
    let said = turn(&two, "TOOLSUBAGENTS please");
    let s = row(&two)["subs"][0].clone();
    t.check("Subagents: two models on this PC take turns, and the first goes on with the report", r.is_ok() && s["status"] == json!("done") && !said.is_empty(), format!("{:?} {} {}", r, s, said));

    // (a chat from before chats had a model of their own: it talks to the one that is loaded, and that one has to be there again)
    if let Some(o) = be.lock().index["chats"][&two].as_object_mut() {
        o.remove("model");
    }
    let said = turn(&two, "TOOLSUBAGENTS again");
    let l = row(&two)["subs"].as_array().cloned().unwrap_or_default();
    let up = be.model_view();
    t.check("Subagents: ... also in an old chat that follows the loaded model", l.len() == 4 && l.iter().all(|s| s["status"] == json!("done")) && !said.is_empty() && up["cardId"] == json!("fake-endpoint") && up["phase"] == json!("ready"), format!("{} {} {}", said, up["cardId"], json!(l)));

    // by command, and off again
    let on = be.command(Some(&two), None, "/subagents b free");
    let now = be.command(Some(&two), None, "/subagents");
    let off = be.command(Some(&c), None, "/subagents off");
    turn(&c, "thanks");
    let last = f.posts().last().map(|q| names(&q.body)).unwrap_or_default();
    let says = |r: &Result<Value, String>, w: &str| r.as_ref().is_ok_and(|v| str_of(v, "say").contains(w));
    t.check("Subagents: the command chooses them by name, tells who they are and takes them away", says(&on, "Subagents: B Free") && says(&now, "B Free") && says(&off, "No subagents") && !last.is_empty() && !last.iter().any(|n| n == "subagents"), format!("{:?} {:?} {:?} {:?}", on, now, off, last));
    let _ = cfg;
}
