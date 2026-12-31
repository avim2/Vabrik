// A second opinion on a plan (second.rs), end to end: the stand-in for Claude as architect and coder, the one for Codex as the reader. The
// reader finds two holes in a plan with the word LEAKY, takes long for SLOWPLAN, says nothing clear for VAGUE and declines TURNDOWN.
use super::arch_t::{proj, sub_by};
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::arch::ToolCtx;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn second_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("second");
    let (be, rx, _cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let _ = (be.claude_check(), be.codex_check());
    let dir = ab.join("ws").join("pond");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("bank.txt"), "grass\n");
    let p = be.project_create("Pond", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude", "codex"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let role = |n: &str, perm: &str| json!({"name": n, "model": claude(), "maxCopies": 2, "permission": perm, "job": "works", "remembers": false});
    let _ = be.project_set_roster(&pid, &[role("coder", "write"), role("scout", "read")]);
    let sid = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let said = |words: &str, n: usize| {
        let _ = be.chat_send(&sid, &format!("{}\n@say heard {}", words, n), &[]);
        wait_until(60000, || be.chat_history(&sid).unwrap_or_default().to_string().contains(&format!("heard {}", n))) && wait_until(30000, || !crate::queue::at_work(&be.lock(), &sid))
    };
    let lead = || ToolCtx::lead(&be, &pid, &sid);
    let add = |l: &[&str]| -> Vec<String> {
        for x in l {
            let _ = be.run_tool_as(&lead(), &json!({"tool": "board_add", "title": x, "kind": "code", "role": "coder", "brief": format!("{}, carefully", x), "done": "it is there"}));
        }
        let b = proj(&be, &pid)["board"].as_array().cloned().unwrap_or_default();
        b[b.len().saturating_sub(l.len())..].iter().map(|x| str_of(x, "id").to_string()).collect()
    };
    let give = |tid: Option<&str>, task: &str, role: &str| {
        let r = be.run_tool_as(&lead(), &json!({"tool": "delegate", "role": role, "task": task, "board_id": tid}));
        str_of(&r, "text").to_string()
    };
    let count = |role: &str| proj(&be, &pid)["subs"].as_array().into_iter().flatten().filter(|s| s["role"] == json!(role)).count();
    let last = || proj(&be, &pid)["looks"].as_array().and_then(|a| a.last().cloned()).unwrap_or_default();

    // ---- off in a team put together by hand
    let up = said("Build a pond with frogs in it.", 1);
    let l = add(&["Dig LEAKY hole one", "Fill in water", "Put in frogs"]);
    let text = give(Some(&l[0]), "@write dig.txt deep", "coder");
    t.check("second: a team put together by hand has it off, and the work starts at once", up && count("coder") == 1 && count(crate::second::NAME) == 0 && !text.contains("Second opinion"), format!("{} {}", up, text));

    // ---- holes: nothing starts, the architect reads them
    let on = be.project_second(&pid, true);
    let up = said("Now make the garden around the pond.", 2);
    let l = add(&["Plant LEAKY reeds", "Lay a path", "Set a bench"]);
    let m = ev.mark();
    let n0 = count("coder");
    let text = give(Some(&l[0]), "@write reeds.txt green", "coder");
    let s = sub_by(&be, &pid, str_of(&last(), "sub"));
    let q = str_of(&s, "task").to_string();
    ev.wait(3000, |v| str_of(v, "text").contains("sees 2 holes in the plan"));
    let told = ev.since(m).iter().filter(|v| v["t"] == json!("notice") && str_of(v, "text").starts_with("Second opinion: ")).count();
    t.check(
        "second: a plan with holes is held back before anything is built, and the architect reads each hole",
        on.is_ok() && up && count("coder") == n0 && !dir.join("reeds.txt").exists() && text.starts_with("Nothing was started yet") && text.contains("1. Nobody waters it") && text.contains("2. Two pieces change the same file") && text.contains("not an order") && told == 2,
        format!("{} notices {}", told, text),
    );
    t.check(
        "second: it is read by another maker's strong model, which can only read, with the owner's own words and every piece",
        s["model"]["provider"] == json!("codex") && s["permission"] == json!("read") && s["thinking"] == json!("high") && q.contains("> Now make the garden around the pond.") && ["Plant LEAKY reeds", "Lay a path", "Set a bench"].iter().all(|x| q.contains(x)) && q.contains("Done when: it is there"),
        format!("{} {} {}", s["model"], s["permission"], q),
    );
    // ---- handed out again: it goes, and nobody is asked twice
    let text = give(Some(&l[0]), "@write reeds.txt green", "coder");
    let more = add(&["One more", "And one", "And another"]);
    let two = give(Some(&more[0]), "@write more.txt x", "coder");
    t.check("second: handed out again it goes out, and nobody is asked a second time for the same message", count("coder") == n0 + 2 && count(crate::second::NAME) == 1 && !text.contains("Second opinion") && !two.contains("Second opinion"), format!("{} {}", text, two));

    // ---- too small a plan, and one that only reads
    let up = said("And a small gate.", 3);
    for t in [&l[1], &l[2], &more[1], &more[2]] {
        let _ = be.run_tool_as(&lead(), &json!({"tool": "board_update", "id": t, "status": "blocked", "note": "later"}));
    }
    let l = add(&["A gate", "Its hinge"]);
    let a = give(Some(&l[0]), "@write gate.txt wood", "coder");
    let l = add(&["Read this", "Read that", "Read more"]);
    let b = give(Some(&l[0]), "What is in bank.txt?", "scout");
    t.check("second: two pieces are no plan, and reading needs nobody's opinion", up && count(crate::second::NAME) == 1 && !a.contains("Second opinion") && !b.contains("Second opinion"), format!("{} {}", a, b));

    // ---- no holes: it goes on in the same call
    let c0 = count("coder");
    let r = be.run_tool_as(&lead(), &json!({"tool": "fan_out", "role": "coder", "tasks": ["@write f1.txt a", "@write f2.txt b", "@write f3.txt c"]}));
    let text = str_of(&r, "text");
    t.check("second: a plan without holes goes out in the same call, with a line about it", count("coder") == c0 + 3 && count(crate::second::NAME) == 2 && text.contains("saw nothing that will go wrong") && last()["holes"] == json!([]), format!("{} {}", last(), text));

    // ---- two at once: one look for both, and neither starts
    let up = said("Now the fence.", 4);
    let l = add(&["LEAKY posts", "Boards", "Paint"]);
    let c0 = count("coder");
    let two: Vec<String> = std::thread::scope(|s| {
        let h: Vec<_> = [0, 1].map(|n| { let (give, l) = (&give, &l); s.spawn(move || give(Some(&l[n]), &format!("@write fence{}.txt x", n), "coder")) }).into_iter().collect();
        h.into_iter().map(|h| h.join().unwrap_or_default()).collect()
    });
    t.check("second: of two that go out together neither starts, and the plan is read once", up && count("coder") == c0 && count(crate::second::NAME) == 3 && two.iter().filter(|x| x.starts_with("Nothing was started yet")).count() == 1 && two.iter().any(|x| x.starts_with("Nothing was started for this one either")), format!("{:?}", two));

    // ---- no answer in time, none that is clear, a refusal: the work goes on, and nobody else is asked
    for (n, word, why) in [(5, "SLOWPLAN", "was not done in time"), (6, "VAGUE", "gave no clear answer"), (7, "TURNDOWN", "declined")] {
        let up = said(&format!("Part {}.", n), n);
        crate::second::WAIT_MS.store(if word == "SLOWPLAN" { 2500 } else { 60_000 }, std::sync::atomic::Ordering::SeqCst);
        let l = add(&[&format!("{} a", word), &format!("{} b", word), &format!("{} c", word)]);
        let (c0, s0, m, at) = (count("coder"), count(crate::second::NAME), ev.mark(), now_ms());
        let text = give(Some(&l[0]), &format!("@write part{}.txt x", n), "coder");
        ev.wait(3000, |v| str_of(v, "text").contains("The work goes on without it"));
        let told = ev.since(m).iter().map(|v| str_of(v, "text").to_string()).filter(|x| x.contains("The work goes on without it")).collect::<Vec<_>>();
        let s = sub_by(&be, &pid, str_of(&last(), "sub"));
        t.check(
            &format!("second: {}: the work goes on, and nobody else is asked", why),
            up && count("coder") == c0 + 1 && count(crate::second::NAME) == s0 + 1 && told.len() == 1 && told[0].contains(why) && !text.starts_with("Nothing") && now_ms() - at < 40000 && !matches!(str_of(&s, "status"), "queued" | "working" | "waiting"),
            format!("{:?} {} {} ms {}", told, s["status"], now_ms() - at, text),
        );
    }
    // ---- the other maker is switched off here: nobody is asked
    let _ = be.project_provider_switch(&pid, "codex", true);
    let up = said("The last part.", 8);
    let l = add(&["LEAKY x", "y", "z"]);
    let (c0, s0) = (count("coder"), count(crate::second::NAME));
    let text = give(Some(&l[0]), "@write last.txt x", "coder");
    t.check("second: with the other maker switched off for the project nobody is asked", up && count("coder") == c0 + 1 && count(crate::second::NAME) == s0 && !text.contains("Second opinion"), text);
    desk_end(&be, pids);
}
