// Rounds of improvement (rounds.rs), end to end: the stand-in for Claude as architect and as the one maker, the one for Codex as the first
// visitor, who stumbles over two things and misses two when the brief says TRIPPY. A real Git folder, so that finished work goes in by itself.
use super::arch_t::proj;
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::arch::ToolCtx;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn rounds_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("rounds");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let _ = (be.claude_check(), be.codex_check());
    let dir = ab.join("ws").join("pond");
    let _ = std::fs::create_dir_all(&dir);
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["commit", "-q", "--allow-empty", "-m", "start"]] {
        let _ = crate::chain::git(&cfg, a, &dir);
    }
    let p = be.project_create("Pond", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude", "codex"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let _ = (be.project_auto(&pid, Some(true), Some("good")), be.project_second(&pid, false), be.project_two(&pid, false));
    let sid = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let rec = || proj(&be, &pid);
    let said = |words: &str, n: usize| {
        let _ = be.chat_send(&sid, &format!("{}\n@say heard {}", words, n), &[]);
        wait_until(60000, || be.chat_history(&sid).unwrap_or_default().to_string().contains(&format!("heard {}", n))) && wait_until(30000, || !crate::queue::at_work(&be.lock(), &sid))
    };
    let lead = || ToolCtx::lead(&be, &pid, &sid);
    let call = |v: Value| str_of(&be.run_tool_as(&lead(), &v), "text").to_string();
    let board = |id: &str| rec()["board"].as_array().into_iter().flatten().find(|x| x["id"] == json!(id)).cloned().unwrap_or_default();
    let newest = || rec()["board"].as_array().and_then(|a| a.last().map(|x| str_of(x, "id").to_string())).unwrap_or_default();
    // the maker does what stands on the board, and the architect accepts it
    let make = |id: &str, file: &str| -> String {
        let _ = call(json!({"tool": "delegate", "role": "maker", "task": format!("Do it.\n@write {} x", file), "board_id": id}));
        let _ = wait_until(60000, || board(id)["status"] == json!("review"));
        call(json!({"tool": "sign_off", "summary": format!("{} is there", file), "tasks": [id]}))
    };
    let add = |title: &str| {
        let _ = call(json!({"tool": "board_add", "title": title, "kind": "code", "role": "maker", "brief": title, "done": "it is there"}));
        newest()
    };
    let set = |f: &dyn Fn(&mut Value)| {
        let _ = be.with_proj(&pid, |r| {
            f(r);
            Ok(())
        });
    };
    // the time of the message with these words
    let when = |words: &str| {
        let f = be.chat_row(&sid).map(|r| std::path::PathBuf::from(str_of(&r, "file"))).unwrap_or_default();
        crate::listen::users_said(&f).into_iter().rev().find(|t| t.1.contains(words)).map(|t| t.0).unwrap_or(0)
    };
    let visits = || rec()["subs"].as_array().into_iter().flatten().filter(|s| s["role"] == json!(crate::played::NAME)).count();
    let page = crate::toolbox::page::there();

    // ---- one maker, and the time that the owner named
    let up = said("Make a pond with frogs, whatever can be done in an hour.", 1);
    let plan = |more: Value| {
        let mut v = json!({"tool": "team_plan", "why": "One maker builds the pond", "shape": "one", "roles": [{"name": "maker", "job": "builds all of it"}]});
        for (k, x) in more.as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        call(v)
    };
    let wrong = plan(json!({"minutes": 90, "roles": [{"name": "maker", "job": "builds"}, {"name": "painter", "job": "paints"}]}));
    let none = rec()["roster"].as_array().is_none_or(|a| a.is_empty());
    let text = plan(json!({"minutes": 60, "roles": [{"name": "maker", "job": "builds all of it"}, {"name": "judge", "job": "looks"}]}));
    let r = rec();
    let strong = r["roster"].as_array().is_some_and(|a| a.len() == 1 && crate::ladder::heavy(&json!({"id": a[0]["model"]["id"], "provider": a[0]["model"]["provider"]})) == 3 && a[0]["thinking"] == json!("high"));
    t.check(
        "rounds: one strong maker without a judge, and the time from the owner's own words, from their message on",
        up && wrong.contains("one role that writes") && none && text.starts_with("Done") && text.contains("No \"judge\"") && text.contains("until about") && strong && r["auto"]["shape"] == json!("one") && r["rounds"]["time"] == json!({"min": 60, "at": when("done in an hour")}) && when("done in an hour") > 0 && r["rounds"]["new"] == json!(true),
        format!("{} | {} | {} {} {}", wrong, text, r["roster"], r["rounds"], strong),
    );
    let made_up = call(json!({"tool": "team_plan", "why": "More time", "roles": [], "minutes": 90}));
    let told = std::fs::read_to_string(crate::projects::roster_file(&be.cfg, &pid)).unwrap_or_default();
    t.check("rounds: a time that the owner never named is not taken, and the architect knows that it goes in rounds", made_up.contains("name no such time") && rec()["rounds"]["time"]["min"] == json!(60) && told.contains("give it to team_plan as `minutes`") && text.contains("This goes in rounds"), format!("{} {}", made_up, text));

    // ---- the first version stands: not the end, but round 2, with a task for the maker on the board
    set(&|r| (r["brief"], r["briefBy"], r["try"]) = (json!("A pond with frogs. TRIPPY"), json!("architect"), json!(["Open index.html"])));
    let id = add("The pond");
    let m = ev.mark();
    let text = make(&id, "index.html");
    let two = newest();
    let b = board(&two);
    let shown = ev.wait(4000, |v| v["t"] == json!("notice") && str_of(v, "text").starts_with("Round 2 (")).is_some() || ev.since(m).iter().any(|v| str_of(v, "text").starts_with("Round 2 ("));
    t.check(
        "rounds: when the first version is signed off and there is time, the next round begins, with its task on the board",
        dir.join("index.html").is_file() && text.contains("do not tell the owner") && text.contains("this is round 2") && text.contains(&format!("as {}", two)) && b["title"] == json!("Round 2: make it better") && b["role"] == json!("maker") && str_of(&b, "brief").contains("at least two new things") && rec()["rounds"]["n"] == json!(2) && shown,
        format!("{} {} {}", text, b, shown),
    );

    // ---- meanwhile somebody uses the version that stands; what it saw goes into the round after
    let seen = !page || wait_until(60000, || rec()["rounds"]["notes"]["trips"].is_array());
    let state = crate::rounds::state(&rec()).unwrap_or_default();
    let text = make(&two, "cat.txt");
    let three = newest();
    let brief = str_of(&board(&three), "brief").to_string();
    t.check(
        "rounds: a first visitor uses each version while the next one is made, and the round after hears what it stumbled over and what it missed",
        seen && state.starts_with("Round 2 until ") && text.contains("this is round 3") && dir.join("cat.txt").is_file() && (!page || brief.contains("In their way:\n- Pressed Start twice") && brief.contains("What they missed:\n- A cat that comes by")),
        format!("{} {} {} {}", seen, state, text, brief),
    );

    // ---- the last round brings nothing new, and then it is over
    let _ = wait_until(60000, || !rec()["rounds"]["looks"].is_u64());
    let now = now_ms();
    set(&|r| {
        r["rounds"]["list"] = json!([{"n": 2, "at": now - 20 * 60_000}, {"n": 3, "at": now - 10 * 60_000}]);
        r["rounds"]["until"] = json!(now + 12 * 60_000);
    });
    let was = visits();
    let text = make(&three, "moon.txt");
    let four = newest();
    let b = board(&four);
    std::thread::sleep(std::time::Duration::from_millis(1500));
    t.check(
        "rounds: the last one is known before it begins, brings nothing new, and nobody looks for more",
        text.contains("this is round 4") && b["title"] == json!("Round 4: put right what is left") && str_of(&b, "brief").contains("bring in nothing new") && visits() == was,
        format!("{} {} {}", text, b, visits() - was),
    );
    set(&|r| r["rounds"]["until"] = json!(now_ms() + 60_000));
    let text = make(&four, "stars.txt");
    let r = rec();
    t.check(
        "rounds: when the time is used, the architect tells the owner, and nothing is open any more",
        text.contains("The rounds are over (the time is used)") && text.contains("Now tell the owner") && r["rounds"]["over"] == json!("the time is used") && newest() == four && crate::rounds::state(&r).is_none(),
        format!("{} {}", text, r["rounds"]),
    );

    // ---- a small wish afterwards is a small wish
    let up = said("Now a red boat, please.", 2);
    let id = add("A red boat");
    let text = make(&id, "boat.txt");
    t.check("rounds: what the owner wants afterwards is done and no more", up && text.starts_with("Signed off") && !text.contains("this is round") && newest() == id, &text);

    // ---- a new time is a new row of rounds; "enough" ends it after the one that is at work
    let up = said("Spend another 40 minutes on it.", 3);
    let more = call(json!({"tool": "team_plan", "why": "The owner gave it more time", "roles": [], "minutes": 40}));
    let id = add("Fireflies");
    let text = make(&id, "fireflies.txt");
    let next = newest();
    let enough = be.project_enough(&pid);
    let end = make(&next, "reeds.txt");
    t.check(
        "rounds: with a new time they begin again, and \"enough\" lets the one at work come to its end and starts no other",
        up && more.starts_with("Done") && text.contains("this is round 2") && enough.is_ok() && end.contains("you said that it is enough") && newest() == next && dir.join("reeds.txt").is_file() && be.project_enough(&pid).is_err(),
        format!("{} | {} | {} {:?}", more, text, end, enough.is_ok()),
    );

    // ---- the maker is done before the visitor is: nobody waits for long, and the next version gets a visitor of its own
    let begin = |min: u64| set(&|r| (r["rounds"]["time"], r["improve"]) = (json!({"min": min, "at": now_ms() + 1}), Value::Null));
    set(&|r| r["brief"] = json!("A pond with frogs. SLOWTRY"));
    crate::rounds::VISITOR_MS.store(300, std::sync::atomic::Ordering::SeqCst);
    begin(60);
    let was = visits();
    let id = add("A heron");
    let first = make(&id, "heron.txt");
    let begun = !page || wait_until(20000, || visits() == was + 1);
    let two = newest();
    let second = make(&two, "heron2.txt");
    let again = !page || wait_until(20000, || visits() == was + 2);
    let ended = rec()["subs"].as_array().into_iter().flatten().filter(|s| s["role"] == json!(crate::played::NAME) && matches!(str_of(s, "status"), "queued" | "working")).count();
    t.check(
        "rounds: a visitor that is not through in time holds nothing up, and never are two at it",
        first.contains("this is round 2") && begun && second.contains("this is round 3") && again && ended <= 1,
        format!("{} | {} {} {} {}", first, second, begun, again, ended),
    );

    // ---- the owner's Stop ends them, whatever is signed off later
    be.stop_subs_of(&sid);
    let over = rec()["rounds"]["over"].clone();
    let quiet = wait_until(20000, || rec()["subs"].as_array().into_iter().flatten().all(|s| !matches!(str_of(s, "status"), "queued" | "working" | "waiting")));
    let shut = |r: &mut Value| r["board"].as_array_mut().into_iter().flatten().filter(|t| t["status"] != json!("done")).for_each(|t| t["status"] = json!("failed"));
    set(&|r| shut(r));
    let was = visits();
    let id = add("A blue title");
    let text = make(&id, "title.txt");
    t.check(
        "rounds: Stop ends them for good, and what is signed off afterwards starts none",
        over == json!("you stopped it") && quiet && text.starts_with("Signed off") && !text.contains("this is round") && visits() == was,
        format!("{} {} {}", over, quiet, text),
    );

    // ---- "it is good as it is" while the round is still open
    set(&|r| r["brief"] = json!("A pond with frogs."));
    begin(60);
    let id = add("A snail");
    let _ = make(&id, "snail.txt");
    let two = newest();
    let early = call(json!({"tool": "sign_off", "summary": "The owner likes it as it is", "enough": true}));
    let end = make(&two, "snail2.txt");
    t.check(
        "rounds: enough holds as well when a piece is still open",
        early.contains("No other round begins") && end.contains("The rounds are over (you said that it is enough)") && newest() == two,
        format!("{} | {}", early, end),
    );

    // ---- not where the owner lets work in themselves, not when they switched it off, and never after a refusal
    begin(60);
    let _ = be.chat_set(&sid, None, None, Some(Freedom::Edits));
    let id = add("A bridge");
    let waits = make(&id, "bridge.txt");
    let _ = be.chat_set(&sid, None, None, Some(Freedom::Plus));
    let _ = wait_until(30000, || dir.join("bridge.txt").is_file());
    let _ = be.project_improve(&pid, "off");
    let id = add("A bench");
    let off = make(&id, "bench.txt");
    begin(60);
    let id = add("A lamp");
    let on = make(&id, "lamp.txt");
    let next = newest();
    let _ = call(json!({"tool": "delegate", "role": "maker", "task": "@refuse", "board_id": next}));
    let _ = wait_until(30000, || !matches!(str_of(&board(&next), "status"), "queued" | "running"));
    set(&|r| {
        r["board"].as_array_mut().map(|a| a.retain(|t| t["id"] != json!(next)));
    });
    let id = add("A path");
    let refused = make(&id, "path.txt");
    t.check(
        "rounds: none where finished work waits for the owner, none when they are off, and none after somebody declined a task",
        !waits.contains("this is round") && !off.contains("this is round") && on.contains("this is round 2") && !refused.contains("this is round") && rec()["rounds"]["over"] == json!("somebody declined a task"),
        format!("{} | {} | {} | {} {}", waits, off, on, refused, rec()["rounds"]["over"]),
    );

    // ---- a second project: no time, a number of rounds; the maker may say that it is good; a team; the way back
    let dir = ab.join("ws").join("sums");
    let _ = std::fs::create_dir_all(&dir);
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["commit", "-q", "--allow-empty", "-m", "start"]] {
        let _ = crate::chain::git(&cfg, a, &dir);
    }
    let p = be.project_create("Sums", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude", "codex"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let _ = (be.project_auto(&pid, Some(true), Some("good")), be.project_second(&pid, false), be.project_two(&pid, false), be.project_tryout(&pid, false));
    let sid = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Auto)).unwrap_or_default();
    let rec = || proj(&be, &pid);
    let call = |v: Value| str_of(&be.run_tool_as(&ToolCtx::lead(&be, &pid, &sid), &v), "text").to_string();
    let newest = || rec()["board"].as_array().and_then(|a| a.last().map(|x| str_of(x, "id").to_string())).unwrap_or_default();
    let status = |id: &str| rec()["board"].as_array().into_iter().flatten().find(|x| x["id"] == json!(id)).map(|x| str_of(x, "status").to_string()).unwrap_or_default();
    let make = |role: &str, id: &str, file: &str, says: &str| -> String {
        let _ = call(json!({"tool": "delegate", "role": role, "task": format!("Do it.\n@write {} x{}", file, says), "board_id": id}));
        let _ = wait_until(60000, || status(id) == "review");
        call(json!({"tool": "sign_off", "summary": format!("{} is there", file), "tasks": [id]}))
    };
    let add = |role: &str, title: &str| {
        let _ = call(json!({"tool": "board_add", "title": title, "kind": "code", "role": role, "brief": title, "done": "it is there"}));
        newest()
    };
    let _ = be.chat_send(&sid, "A page that adds numbers.\n@say heard it", &[]);
    let up = wait_until(60000, || be.chat_history(&sid).unwrap_or_default().to_string().contains("heard it")) && wait_until(30000, || !crate::queue::at_work(&be.lock(), &sid));
    let _ = call(json!({"tool": "team_plan", "why": "One maker", "shape": "one", "roles": [{"name": "maker", "job": "builds all of it"}]}));
    let id = add("maker", "The page");
    let a = make("maker", &id, "index.html", "");
    let two = newest();
    let twice = call(json!({"tool": "sign_off", "summary": "And again", "tasks": []}));
    let b = make("maker", &two, "sum.txt", "");
    let three = newest();
    let c = make("maker", &three, "sum2.txt", "\n@say All of it works.\n@say NOTHING MORE");
    let looked = rec()["subs"].as_array().into_iter().flatten().any(|s| s["role"] == json!(crate::played::NAME));
    t.check(
        "rounds: without a time there are three, in Auto too; one round is never counted twice, and they end when the maker finds nothing more",
        up && a.contains("this is round 2.") && twice.contains("still to be done") && b.contains("this is round 3.") && c.contains("The rounds are over (its maker finds nothing more"),
        format!("{} | {} | {} | {}", a, twice, b, c),
    );
    t.check("rounds: where the owner switched trying out off, nobody visits", !looked, "a visitor came");
    let team = call(json!({"tool": "team_plan", "why": "Two makers now", "shape": "team", "roles": [{"name": "painter", "job": "draws", "permission": "write"}, {"name": "judge", "job": "looks at each piece"}]}));
    let shape = rec()["auto"]["shape"].clone();
    let _ = be.project_improve(&pid, "few");
    let id = add("painter", "A picture");
    let shared = make("painter", &id, "picture.txt", "");
    let open = rec()["board"].as_array().into_iter().flatten().any(|t| t["status"] == json!("planned"));
    let _ = be.project_enough(&pid);
    let undo = be.team_undo(&pid, "");
    t.check(
        "rounds: a team shares a round out; the owner's Undo brings back how it was made before as well",
        team.starts_with("Done") && shape == json!("team") && shared.contains("Share it out") && shared.contains("at least two new things") && !open && undo.is_ok() && rec()["auto"]["shape"] == json!("one") && rec()["rounds"]["over"] == json!("you said that it is enough"),
        format!("{} | {} | {} {} {:?} {}", team, shape, shared, open, undo.err(), rec()["rounds"]["over"]),
    );
    desk_end(&be, pids);
}
