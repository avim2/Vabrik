// The finished thing is tried out before the architect says "done" (played.rs), end to end: the stand-in for Claude as architect and coder, the
// one for Codex as the first visitor. It stumbles over two things when the brief says TRIPPY, takes long for SLOWTRY, could not open it for
// VAGUE and declines TURNDOWN.
use super::arch_t::{proj, sub_by};
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::arch::ToolCtx;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn played_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    if !crate::toolbox::page::there() {
        println!("NOTE played: no browser on this PC, so nobody can open a page");
        return;
    }
    let ab = base.join("played");
    let (be, rx, _cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let _ = (be.claude_check(), be.codex_check());
    let dir = ab.join("ws").join("frogs");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("index.html"), "<h1>Frogs</h1>");
    let p = be.project_create("Frogs", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude", "codex"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let _ = be.project_set_roster(&pid, &[json!({"name": "coder", "model": claude(), "maxCopies": 2, "permission": "write", "job": "works", "remembers": false})]);
    let sid = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let said = |words: &str, n: usize| {
        let _ = be.chat_send(&sid, &format!("{}\n@say heard {}", words, n), &[]);
        wait_until(60000, || be.chat_history(&sid).unwrap_or_default().to_string().contains(&format!("heard {}", n))) && wait_until(30000, || !crate::queue::at_work(&be.lock(), &sid))
    };
    let brief = |word: &str| {
        let _ = be.with_proj(&pid, |r| {
            (r["brief"], r["try"]) = (json!(format!("A pond with frogs. {}", word)), json!(["Open index.html", "Press Start"]));
            Ok(())
        });
    };
    // one piece of work, and the architect accepts it
    let work = |title: &str| -> String {
        let lead = ToolCtx::lead(&be, &pid, &sid);
        let _ = be.run_tool_as(&lead, &json!({"tool": "board_add", "title": title, "kind": "code", "role": "coder", "brief": title, "done": "it is there"}));
        let id = proj(&be, &pid)["board"].as_array().and_then(|a| a.last().map(|x| str_of(x, "id").to_string())).unwrap_or_default();
        let _ = be.run_tool_as(&lead, &json!({"tool": "delegate", "role": "coder", "task": format!("@write {}.txt x", id), "board_id": id}));
        str_of(&be.run_tool_as(&lead, &json!({"tool": "sign_off", "summary": format!("{} is there", title), "tasks": [id]})), "text").to_string()
    };
    let visits = || proj(&be, &pid)["subs"].as_array().into_iter().flatten().filter(|s| s["role"] == json!(crate::played::NAME)).count();
    let last = || proj(&be, &pid)["plays"].as_array().and_then(|a| a.last().cloned()).unwrap_or_default();

    // ---- off in a team put together by hand
    brief("TRIPPY");
    let up = said("Make a pond with frogs.", 1);
    let text = work("The pond");
    t.check("played: a team put together by hand has it off", up && visits() == 0 && text.starts_with("Signed off") && !text.contains("Before you tell the owner"), &text);

    // ---- what somebody stumbles over comes back in the answer
    let on = be.project_tryout(&pid, true);
    let up = said("Now let the frogs jump.", 2);
    let m = ev.mark();
    let text = work("Jumping");
    let s = sub_by(&be, &pid, str_of(&last(), "sub"));
    let q = str_of(&s, "task").to_string();
    ev.wait(3000, |v| str_of(v, "text").contains("stumbled over 2 things"));
    let told = ev.since(m).iter().filter(|v| v["t"] == json!("notice") && str_of(v, "text").contains("tr") && str_of(v, "text").contains("out")).count();
    t.check(
        "played: the finished thing is opened by another maker's model before the team says that it is done, and the architect reads what it stumbled over",
        on.is_ok() && up && text.starts_with("Signed off") && text.contains("1. Pressed Start twice") && text.contains("2. The score is cut off") && text.contains("Decide about each") && told >= 2 && last()["trips"].as_array().is_some_and(|l| l.len() == 2),
        format!("{} notices {}", told, text),
    );
    t.check(
        "played: it gets the owner's words, the brief, the steps and the page, and may only read",
        s["model"]["provider"] == json!("codex") && s["permission"] == json!("read") && q.contains("> Now let the frogs jump.") && q.contains("> A pond with frogs.") && q.contains("1. Open index.html") && q.contains("Open index.html with check_page"),
        format!("{} {} {}", s["model"], s["permission"], q),
    );
    let text = work("Croaking");
    t.check("played: once for each message of the owner", visits() == 1 && !text.contains("Before you tell the owner"), &text);

    // ---- work that is still open
    let up = said("And a moon.", 3);
    let lead = ToolCtx::lead(&be, &pid, &sid);
    let _ = be.run_tool_as(&lead, &json!({"tool": "board_add", "title": "Stars", "kind": "code", "role": "coder", "brief": "Stars", "done": "they are there"}));
    let id = proj(&be, &pid)["board"].as_array().and_then(|a| a.last().map(|x| str_of(x, "id").to_string())).unwrap_or_default();
    let _ = work("The moon");
    let early = visits();
    let _ = be.with_proj(&pid, |r| {
        r["board"].as_array_mut().map(|a| a.retain(|t| t["id"] != json!(id)));
        Ok(())
    });
    brief("");
    let text = work("The night");
    t.check("played: not while a piece is still open; and when nothing is in the way, that is said", up && early == 1 && visits() == 2 && text.contains("nothing was in the way") && last()["trips"] == json!([]), format!("{} {} {}", early, visits(), text));

    // ---- it declines, cannot open it, or takes too long: the work is signed off, and nobody else is asked
    let mut l = vec![];
    for (n, (word, want)) in [("TURNDOWN", "declined to try it out"), ("VAGUE", "could not try it out"), ("SLOWTRY", "was not through in time")].into_iter().enumerate() {
        brief(word);
        let was = visits();
        let up = said(&format!("Another evening, number {}.", n), 4 + n);
        if word == "SLOWTRY" {
            crate::played::WAIT_MS.store(1500, std::sync::atomic::Ordering::SeqCst);
        }
        let text = work(&format!("Evening {}", n));
        l.push((up && text.starts_with("Signed off") && text.contains("Nobody has used the whole of it yet") && text.contains(want) && visits() == was + 1, text));
    }
    crate::played::WAIT_MS.store(600_000, std::sync::atomic::Ordering::SeqCst);
    t.check("played: a refusal, no clear answer or no answer in time: the work is signed off, the architect says so, and nobody else is asked", l.iter().all(|x| x.0), format!("{:?}", l));

    // ---- nothing that can be opened
    let _ = std::fs::remove_file(dir.join("index.html"));
    brief("TRIPPY");
    let (up, was) = (said("Write down how frogs live.", 7), visits());
    let text = work("A text");
    t.check("played: where there is nothing to open, nobody is asked", up && visits() == was && text.starts_with("Signed off") && !text.contains("used"), &text);
    desk_end(&be, pids);
}
