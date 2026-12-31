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

    // ---- a team that sets itself up: with the last piece comes a card, though nobody named a step
    let card = || crate::checkin::open(&proj(&be, &pid)).cloned().unwrap_or_default();
    let before = card().is_null();
    let _ = std::fs::create_dir_all(dir.join("js"));
    let _ = std::fs::write(dir.join("index.html"), "<h1>Frogs</h1><script src=\"js/hop.js\"></script><img src=\".env.png\">");
    let _ = (std::fs::write(dir.join("js").join("hop.js"), "let frogs = 'hop'"), std::fs::write(dir.join(".env.png"), "NOT THIS"));
    let _ = be.with_proj(&pid, |r| {
        (r["auto"], r["brief"]) = (json!({"on": true, "aim": "good"}), json!("**What it is**\n- A pond with frogs, for children. (my choice)"));
        Ok(())
    });
    let up = said("Let it be a pond for children.", 7);
    let text = work("The reeds");
    // (its notice may still be on its way)
    let _ = ev.wait(4000, |x| x["t"] == json!("checkin"));
    let (e, m) = (card(), ev.mark());
    t.check(
        "played: when all of it is there, a card comes by itself: what it is, the steps, and the page to open",
        before && up && str_of(&e, "text") == "A pond with frogs, for children." && e["file"] == json!("index.html") && e["try"] == json!(["Open index.html", "Press Start"]) && text.contains("The owner has a card with \"Open it\" for index.html."),
        format!("{} {} {}", before, e, text),
    );
    // (the stand-in looks at nothing: two pictures as if it had, the second with more on it)
    let sub = str_of(&sub_by(&be, &pid, str_of(&last(), "sub")), "sid").to_string();
    let (a, b) = (ab.join("a.png"), ab.join("b.png"));
    let made = super::checkin_t::picture(&a, 40, 30) && super::checkin_t::picture(&b, 640, 400);
    let kept = [(&b, "x-1"), (&a, "x-2")].iter().all(|(f, c)| !crate::seen::keep(&be.cfg.state_dir, &sub, c, crate::seen::Look::File(f.to_path_buf())).is_empty());
    let _ = work("The lilies");
    let e2 = card();
    let _ = ev.wait(600, |_| false);
    let again = ev.since(m).iter().filter(|v| v["t"] == json!("checkin")).count();
    let own = crate::seen::path(&be.cfg.state_dir, &sid, str_of(&e2["pics"][0], "id")).is_some();
    t.check(
        "played: the next piece is on the same card, with the picture of the visitor that shows the most",
        made && kept && e2["id"] == e["id"] && e2["pics"].as_array().is_some_and(|a| a.len() == 1) && e2["pics"][0]["w"] == json!(640) && own && again == 0,
        format!("{} {} {} {}", made, kept, e2, again),
    );
    let opened = be.checkin_open(&pid);
    let said_open = std::fs::read_to_string(crate::made::made_said(&be.cfg)).unwrap_or_default();
    let phone = be.phone_open_escalations().into_iter().find(|x| x["id"] == e["id"]).unwrap_or_default();
    let page = be.phone_page(&pid, &json!({"id": "play", "n": 0, "at": 0})).unwrap_or_default();
    let html = str_of(&page, "text");
    t.check(
        "played: \"Open it\" opens the page on this PC, and a phone gets it as one text, without a file that looks like a secret",
        opened.is_ok() && said_open.trim_end().ends_with(&format!("open {}", dir.join("index.html").display())) && phone["play"] == json!(true) && phone["try"][1] == json!("Press Start") && page["title"] == json!("Frogs") && page["of"] == json!(html.len())
            && html.contains("let frogs = 'hop'") && html.contains("default-src 'none'") && !html.contains(&crate::attach::base64(b"NOT THIS")),
        format!("{:?} {} {} {}", opened, said_open, phone, html.chars().take(1500).collect::<String>()),
    );
    let good = be.esc_answer(&pid, str_of(&e, "id"), e2["rev"].as_u64(), "Good", "owner");
    let stays = card().is_null() && crate::checkin::last(&proj(&be, &pid)).is_some_and(|x| x["id"] == e["id"]) && be.checkin_open(&pid).is_ok();
    let _ = std::fs::rename(dir.join("index.html"), dir.join("old.txt"));
    let gone = be.checkin_open(&pid);
    t.check("played: after \"Good\" it can still be opened, and a page that is gone is said to be gone", good.is_ok() && stays && gone.as_ref().is_err_and(|x| x.contains("not there any more")), format!("{:?} {} {:?}", good, stays, gone));
    let _ = be.with_proj(&pid, |r| {
        r["auto"] = Value::Null;
        Ok(())
    });

    // ---- nothing that can be opened
    let _ = std::fs::remove_file(dir.join("index.html"));
    brief("TRIPPY");
    let (up, was) = (said("Write down how frogs live.", 8), visits());
    let text = work("A text");
    t.check("played: where there is nothing to open, nobody is asked", up && visits() == was && text.starts_with("Signed off") && !text.contains("used"), &text);
    desk_end(&be, pids);
}
