// What a team made that can be tried (checkin.rs), with the stand-in for Claude's program: the card and its picture, the answers, the
// switch that lets the team wait for one, and what a phone gets to see of it.
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::arch::ToolCtx;
use crate::checkin;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

/// a picture of its own: `w` x `h`, one colour over another
pub(crate) fn picture(f: &Path, w: u32, h: u32) -> bool {
    let rgba = (0..h).flat_map(|y| (0..w).flat_map(move |x| if (x / 24 + y / 24) % 2 == 0 { [44u8, 74, 62, 255] } else { [214, 178, 94, 255] })).collect();
    let _ = std::fs::create_dir_all(f.parent().unwrap_or(f));
    crate::media::png(&crate::media::Pix { w, h, rgba }).is_ok_and(|b| std::fs::write(f, b).is_ok())
}

pub fn checkin_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("checkin");
    let home = ab.join("ws").join("diary");
    let _ = std::fs::create_dir_all(&home);
    let (be, rx, _) = desk(&ab, llm, &[("QD_LOCAL_ONLY_ROOTS", home.display().to_string())]);
    let mut ev = Ev { rx, log: vec![] };
    let dir = ab.join("ws").join("game");
    let made = picture(&dir.join("art").join("meadow.png"), 320, 180) && picture(&ab.join("ws").join("private.png"), 64, 64);
    let p = be.project_create("Meadow", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let _ = be.project_set_roster(&pid, &[json!({"name": "coder", "model": claude(), "maxCopies": 1, "permission": "write", "job": "writes"})]);
    let c = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let rec = || be.lock().projects.recs.get(&pid).cloned().unwrap_or_default();
    let open = || checkin::open(&rec()).cloned().unwrap_or_default();
    let working = || crate::queue::at_work(&be.lock(), &c);
    let rests = || wait_until(60000, || !working());
    let talk = || {
        let h = be.chat_history(&c).unwrap_or_default();
        h["history"].as_array().into_iter().flatten().map(|m| if m["role"] == json!("assistant") { js_string(&m["blocks"]) } else { js_string(m) }).collect::<Vec<_>>().join("\n")
    };
    let log = ab.join("claude.jsonl.prompts");
    let asked = || std::fs::read_to_string(&log).unwrap_or_default();
    let sign = |a: Value| format!("Go.\n@call sign_off {}\n@say signed", a);

    // ---- a step that can be tried
    let _ = be.chat_send(&c, &sign(json!({"summary": "the tidy-up is in"})), &[]);
    let quiet = wait_until(30000, || talk().contains("signed")) && rests() && open().is_null();
    let from = ev.mark();
    let _ = be.chat_send(&c, &sign(json!({"summary": "the meadow is in", "milestone": "You can walk through the meadow with the arrow keys.", "next": "The moths.", "pictures": ["art/meadow.png", "../private.png"]})), &[]);
    let there = wait_until(30000, || !open().is_null()) && rests();
    let e = open();
    let pic = e["pics"][0].clone();
    let kept = crate::seen::path(&be.cfg.state_dir, &c, str_of(&pic, "id"));
    let said = talk();
    t.check(
        "check-in: a step that can be tried makes a card with its words and its picture; a sign-off without one makes none",
        made && quiet && there && str_of(&e, "text") == "You can walk through the meadow with the arrow keys." && str_of(&e, "next") == "The moths." && kept.is_some() && pic["w"] == json!(320) && pic["name"] == json!("meadow.png"),
        format!("{} {} {} {}", made, quiet, there, e),
    );
    t.check(
        "check-in: a picture outside of the project's folder is not shown, and the architect hears that; it goes on and waits for nobody",
        e["pics"].as_array().is_some_and(|a| a.len() == 1) && said.contains("a picture must lie in the project's folder") && said.contains(": ../private.png.") && said.contains("wait for no answer") && !be.project_paused(&pid),
        said.chars().rev().take(700).collect::<String>().chars().rev().collect::<String>(),
    );
    let _ = ev.wait(4000, |x| x["t"] == json!("checkin"));
    let (needs, waiting) = (be.phone_open_escalations(), be.phone_waits(&pid));
    t.check(
        "check-in: a phone gets it with its picture, and nothing counts as waiting for the owner",
        needs.len() == 1 && needs[0]["kind"] == json!("checkin") && needs[0]["pics"][0]["id"] == pic["id"] && needs[0]["ownerMay"] == json!(true) && waiting == 0,
        format!("{:?} waiting {}", needs, waiting),
    );

    // ---- the next one soon after it: the same card
    let _ = be.chat_send(&c, &sign(json!({"summary": "the moths are in", "milestone": "You can catch moths now."})), &[]);
    let newer = wait_until(30000, || str_of(&open(), "text") == "You can catch moths now.") && rests();
    let e2 = open();
    let _ = ev.wait(600, |_| false);
    let told = ev.since(from).iter().filter(|x| x["t"] == json!("checkin")).count();
    t.check("check-in: another step soon after is the same card with new words, and no second notice", newer && e2["id"] == e["id"] && e2["pics"] == e["pics"] && rec()["escalations"].as_array().map(|a| a.len()) == Some(1) && told == 1, format!("{} {} told {}", newer, e2, told));

    // (someone was still writing about the one before: that is what the architect reads, and the new one stays to be tried)
    let n = asked().len();
    let late = be.esc_answer(&pid, str_of(&e, "id"), e["rev"].as_u64(), "Walk slower, please.", "owner");
    let heard = wait_until(20000, || asked().get(n..).is_some_and(|x| x.contains("Walk slower, please."))) && rests();
    let of_it = asked().get(n..).unwrap_or_default().to_string();
    let good = be.esc_answer(&pid, str_of(&e, "id"), e["rev"].as_u64(), "Good", "owner");
    t.check(
        "check-in: an answer to the words before is about those, and the newer step stays to be tried",
        late.as_ref().is_ok_and(|v| v["newer"] == json!(true)) && heard && of_it.contains("You can walk through the meadow") && !of_it.contains("You can catch moths") && good.is_ok() && open()["id"] == e["id"],
        format!("{:?} {} {:?} {}", late, of_it, good, open()),
    );

    // ---- the answers
    let before = asked().len();
    let good = be.esc_answer_by_owner(&pid, str_of(&e, "id"), "Good", "owner");
    std::thread::sleep(std::time::Duration::from_millis(700));
    t.check("check-in: \"Good\" is noted and disturbs no model", good.is_ok() && open().is_null() && !working() && asked().len() == before && be.phone_open_escalations().is_empty(), format!("{:?}", good));
    let again = be.esc_answer_by_owner(&pid, str_of(&e, "id"), "Good", "owner");
    let _ = be.chat_send(&c, &sign(json!({"summary": "the lantern is in", "milestone": "The lantern can be switched on."})), &[]);
    let _ = wait_until(30000, || !open().is_null()) && rests();
    let e3 = open();
    let change = be.esc_answer_by_owner(&pid, str_of(&e3, "id"), "Make its light warmer.", "owner");
    let heard = wait_until(20000, || asked().get(before..).is_some_and(|x| x.contains("Make its light warmer.") && x.contains("About what can be tried now"))) && rests();
    t.check("check-in: \"Change this\" reaches the architect as a message, with what it is about; an answer counts once", again.is_err() && e3["id"] != e["id"] && change.is_ok() && heard && open().is_null(), format!("{:?} {:?} {}", again, change, heard));

    // (it asks something else meanwhile: the words about the step are no answer to that)
    let _ = be.chat_send(&c, &format!("Go.\n@call sign_off {}\n@call ask_owner {}\n@say so be it", json!({"summary": "f", "milestone": "The pond has fish."}), json!({"question": "Which fish next?", "choices": ["Carp", "Trout"]})), &[]);
    let q = wait_until(30000, || be.question_open(&c).is_some());
    let change = be.esc_answer_by_owner(&pid, str_of(&open(), "id"), "Make them golden.", "owner");
    std::thread::sleep(std::time::Duration::from_millis(500));
    let asks = be.question_open(&c);
    let ans = asks.as_ref().map(|r| be.question_answer(&c, r, &json!({"words": "Carp"})));
    let golden = wait_until(20000, || asked().contains("Make them golden.")) && rests();
    t.check("check-in: what is said about a step is no answer to something else that the architect asks meanwhile", q && change.is_ok() && asks.is_some() && ans.is_some_and(|a| a.is_ok()) && golden, format!("{} {:?} {:?} {}", q, change, asks, golden));

    // ---- the switch: the team waits
    let on = be.project_checkin_wait(&pid, true);
    let _ = be.chat_send(&c, &format!("Go.\n@call sign_off {}\n@call delegate {}\n@say all is done", json!({"summary": "a", "milestone": "The gate opens."}), json!({"role": "coder", "task": "@write moth.txt x\n@say it flies"})), &[]);
    let held = wait_until(30000, || checkin::held(&rec()));
    std::thread::sleep(std::time::Duration::from_millis(1800));
    let still = !dir.join("moth.txt").exists() && !talk().contains("wrote moth.txt") && be.project_paused(&pid);
    let words = crate::pause::say(&rec(), now_ms());
    let phone = be.phone_open_escalations();
    let go = be.esc_answer_by_owner(&pid, str_of(&open(), "id"), "Good", "owner");
    let on_again = wait_until(40000, || talk().contains("wrote moth.txt")) && rests() && !be.project_paused(&pid);
    t.check(
        "check-in: with \"Wait for my answer\" the team rests until it is answered, and goes on after \"Good\"",
        on.is_ok() && held && still && words.contains("until you say what you think") && phone.first().is_some_and(|e| e["held"] == json!(true)) && go.is_ok() && on_again,
        format!("{:?} held {} still {} {} {:?} on {} {}", on.err(), held, still, words, go, on_again, talk().chars().rev().take(500).collect::<String>().chars().rev().collect::<String>()),
    );
    // (stopped meanwhile: then the answer begins the next turn)
    let _ = be.chat_send(&c, &sign(json!({"summary": "b", "milestone": "The gate closes."})), &[]);
    let held = wait_until(30000, || checkin::held(&rec())) && working();
    let _ = be.session_abort(&c);
    let stopped = rests() && checkin::held(&rec());
    let n = asked().len();
    let go = be.esc_answer_by_owner(&pid, str_of(&open(), "id"), "Good", "owner");
    let begun = wait_until(20000, || asked().get(n..).is_some_and(|x| x.contains("Carry on with what comes next."))) && rests() && !be.project_paused(&pid);
    // ... a change reaches an architect that stands still, before anything new starts
    let n = asked().len();
    let _ = be.chat_send(&c, &format!("Go.\n@call sign_off {}\n@say went on", json!({"summary": "d", "milestone": "The gate hums."})), &[]);
    let fourth = wait_until(30000, || checkin::held(&rec()));
    // (who looks at the moment the project goes on finds the words with the model already)
    let first = std::thread::scope(|s| {
        let look = s.spawn(|| {
            let went = wait_until(20000, || !be.project_paused(&pid));
            went && (crate::queue::comes_in(&be.lock(), &c) || asked().contains("Softer, please."))
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        let r = be.esc_answer_by_owner(&pid, str_of(&open(), "id"), "Softer, please.", "owner");
        (r, look.join().unwrap_or(false))
    });
    let (change, first) = first;
    let softer = wait_until(20000, || talk().contains("Softer, please.")) && rests() && !be.project_paused(&pid);
    t.check("check-in: a change has reached the architect that stands still for it before the team goes on", fourth && change.is_ok() && first && softer, format!("{} {:?} {} {}", fourth, change, softer, asked().get(n..).unwrap_or_default().chars().take(600).collect::<String>()));
    // ... and the switch itself lets a resting team go
    let _ = be.chat_send(&c, &sign(json!({"summary": "c", "milestone": "The gate sings."})), &[]);
    let third = wait_until(30000, || checkin::held(&rec()));
    let off = be.project_checkin_wait(&pid, false).is_ok() && !be.project_paused(&pid) && !checkin::waits(&rec()) && rests();
    // (a pause of the owner's own is not ended by it)
    let own = be.project_pause(&pid, false, None).is_ok() && be.esc_answer_by_owner(&pid, str_of(&open(), "id"), "Good", "owner").is_ok() && be.project_paused(&pid) && be.project_resume(&pid).is_ok();
    t.check("check-in: an architect that was stopped meanwhile goes on after \"Good\"; switched off, the team goes on; the owner's own pause stays", held && stopped && go.is_ok() && begun && third && off && own, format!("{} {} {:?} {} {} {} {}", held, stopped, go, begun, third, off, own));

    // (paused by hand while a step waits, or before: the answer ends the one, the time the other)
    let _ = be.project_checkin_wait(&pid, true);
    let _ = be.chat_send(&c, &sign(json!({"summary": "g", "milestone": "The bell rings."})), &[]);
    let fifth = wait_until(30000, || checkin::held(&rec()));
    let _ = be.project_pause(&pid, false, Some(now_ms() + 3_600_000));
    be.pause_look(false, now_ms() + 3_700_000);
    let time = be.project_paused(&pid) && checkin::held(&rec()) && working();
    let _ = be.project_pause(&pid, false, None);
    let good = be.esc_answer_by_owner(&pid, str_of(&open(), "id"), "Good", "owner");
    std::thread::sleep(std::time::Duration::from_millis(600));
    let own = be.project_paused(&pid) && !checkin::held(&rec()) && working();
    let on = be.project_resume(&pid).is_ok() && rests() && !be.project_paused(&pid);
    t.check("check-in: paused by hand as well, the project goes on when neither is left", fifth && time && good.is_ok() && own && on, format!("{} {} {:?} {} {}", fifth, time, good, own, on));
    // (the chat it came from is deleted: nothing rests for an answer that nobody would hear)
    let _ = be.chat_send(&c, &sign(json!({"summary": "h", "milestone": "The bell is quiet."})), &[]);
    let sixth = wait_until(30000, || checkin::held(&rec()));
    let gone = be.session_delete(&c, true);
    t.check("check-in: with its chat the card goes too, and the project rests no longer", sixth && gone.is_ok() && open().is_null() && !be.project_paused(&pid), format!("{} {:?} {}", sixth, gone, rec()["paused"]));

    // ---- a folder that stays on this PC
    let ok = picture(&home.join("a.png"), 64, 64) && std::fs::write(home.join("index.html"), "<h1>Dear diary</h1><script>fetch('https://example.com/')</script>").is_ok();
    let local = json!({"provider": "local", "id": "fake-endpoint"});
    let q = be.project_create("Diary", &home.to_string_lossy(), &local, None).unwrap_or_default();
    let qid = str_of(&q, "id").to_string();
    let sid = be.project_session_new(&qid).map(|s| str_of(&s, "id").to_string()).unwrap_or_default();
    let shown = be.with_proj(&qid, |r| {
        (r["phoneShow"], r["testRuns"]) = (json!(true), json!([{"id": "t-1", "pass": false}]));
        Ok(())
    });
    let _ = be.checkin_put(&ToolCtx::lead(&be, &qid, &sid), &json!({"milestone": "The secret page opens.", "next": "Secret things.", "pictures": ["a.png"]}));
    let here = be.lock().projects.recs.get(&qid).and_then(checkin::open).cloned().unwrap_or_default();
    let l: Vec<Value> = be.phone_open_escalations().into_iter().filter(|e| e["pid"] == json!(qid)).collect();
    t.check(
        "check-in: of a folder that stays on this PC a phone gets no words and no picture",
        ok && here["pics"].as_array().is_some_and(|a| a.len() == 1) && str_of(&here, "text") == "The secret page opens." && str_of(&here, "tests") == "Not all of its tests pass." && l.len() == 1 && !json!(l).to_string().contains("ecret") && l[0]["tests"].is_null() && l.iter().all(|e| e["pics"] == json!([])),
        format!("{} {:?} {} {:?}", ok, shown.err(), here, l),
    );
    let r = be.checkin_open(&qid).unwrap_or_default();
    let args: Vec<String> = r["args"].as_array().into_iter().flatten().map(js_string).collect();
    let page = args.iter().find_map(|a| url::Url::parse(a.strip_prefix("--app=")?).ok()?.to_file_path().ok()).and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
    t.check("check-in: \"Open it\" on a project that stays on this PC opens the page in the window without a network, with scripts off", args.iter().any(|a| a.starts_with("--proxy-server=")) && page.contains("Dear diary") && page.contains("sandbox=\"\"") && !page.contains("script-src"), format!("{} {}", r, page.len()));
    // ---- an app from before there were such cards
    let key = |b: &str| b.repeat(32);
    let id = |b: &str| odlink::node_id_of(&odlink::unhex(&key(b)).unwrap_or_default());
    let peers = json!([{"id": id("a1"), "kind": "phone", "app": "0.28.0"}, {"id": id("b2"), "kind": "phone", "app": "0.29.0"}, {"id": id("c3"), "kind": "phone"}]);
    let _ = std::fs::create_dir_all(be.cfg.state_dir.join("nodes"));
    let _ = std::fs::write(be.cfg.state_dir.join("nodes").join("peers.json"), peers.to_string());
    let has = |b: &str| be.phone_handle(&crate::phonefiles::Who { fp: "", key: &key(b), cid: 0 }, "needs", &json!({}), &[], &Default::default()).map(|v| v["escalations"].as_array().map_or(9, |a| a.len()));
    let l = [has("a1"), has("b2"), has("c3"), has("d4")];
    t.check("check-in: a phone whose app is older than such cards does not get one (it would show it as a question that waits)", l == [Ok(0), Ok(1), Ok(0), Ok(1)], format!("{:?}", l));
    desk_end(&be, pids);
}
