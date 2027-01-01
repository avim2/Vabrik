// Awkward moments, end to end with the stand-ins: a program that dies in the middle of an answer, a card that is left over when its turn
// ends, two messages or a Stop in the same moment, a folder that is gone, and files that no point and no copy holds.
use super::back_t::{still, talk, turn};
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

pub fn held_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("held");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        dies(t, &be, &mut ev);
        late_card(t, &be, &mut ev);
        same_moment(t, &be, &mut ev);
        no_folder(t, &be, &ab);
        not_held(t, &be, &cfg, &ab);
        taken_back(t, &be, &ab);
    }));
    if res.is_err() {
        t.check("awkward moments ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}
fn chat(be: &Backend, dir: Option<&Path>, f: Freedom) -> String {
    be.chat_new(None, dir.map(|d| d.to_string_lossy().into_owned()).as_deref(), Some(&claude()), None, Some(f)).unwrap_or_default()
}
/// the program behind a chat: Vabrik's number for it, and the system's
fn program(be: &Backend, c: &str) -> Option<(u64, u32)> {
    let k = be.lock();
    let l = *k.by_sid.get(c)?;
    k.lives.get(&l).map(|x| (l, x.pid))
}

fn dies(t: &mut T, be: &Backend, ev: &mut Ev) {
    let c = chat(be, None, Freedom::Manual);
    let k = ev.mark();
    let _ = be.chat_send(&c, "Think about it.\n@sleep 40000\n@say never", &[]);
    let on = wait_until(20000, || be.chat_history(&c).is_ok_and(|h| h["streaming"] == json!(true)));
    std::thread::sleep(Duration::from_millis(800));
    // (a message that waits behind it stays where it is: the same program may die again)
    let q = be.chat_send(&c, "@say second", &[]);
    if let Some((_, pid)) = program(be, &c) {
        crate::util::kill_tree(pid);
    }
    let off = ev.wait(20000, |v| v["t"] == json!("working") && v["sid"] == json!(c) && v["on"] == json!(false)).is_some();
    let told = |v: &Value| v["sid"] == json!(c) && v["t"] == json!("error");
    ev.wait(5000, told);
    let why = ev.since(k).iter().filter(|v| told(v)).map(|v| str_of(v, "text").to_string()).next_back().unwrap_or_default();
    let row = be.row_of(&c).unwrap_or_default();
    t.check("a program that dies in the middle of an answer: the chat is no longer at work, and says why", on && q.is_ok() && off && why.contains("ended by itself") && !why.contains("Pi ") && row["status"] != json!("working"), json!([on, off, why, row["status"]]).to_string());
    let stop = be.session_abort(&c);
    t.check("... Stop there is no error", stop.is_ok(), format!("{:?}", stop));
    let l = super::mid_t::queue(be, &c);
    for m in l.as_array().into_iter().flatten() {
        let _ = be.queue_take(&c, str_of(m, "id"));
    }
    let said = turn(be, &c, "@say BACK-AGAIN");
    t.check("... and the next message is answered", said.contains("BACK-AGAIN"), said);
}

/// a card belongs to the turn that asked. One that is answered after it would let something run that nobody waits for
fn late_card(t: &mut T, be: &Backend, ev: &mut Ev) {
    let c = chat(be, None, Freedom::Manual);
    let _ = be.chat_send(&c, "@bash echo late\n@say done", &[]);
    let card = ev.wait(20000, |v| v["t"] == json!("approval") && v["sid"] == json!(c)).unwrap_or_default();
    let req = str_of(&card, "reqId").to_string();
    let k = ev.mark();
    if let Some((lid, _)) = program(be, &c) {
        be.on_pi(lid, json!({"type": "agent_settled", "aborted": false}));
    }
    let gone = ev.wait(5000, |v| v["t"] == json!("approval_done") && v["reqId"] == json!(req)).unwrap_or_default();
    let yes = be.session_approval(&c, &req, true);
    t.check("a card goes with its turn, and a late yes to it does nothing", !req.is_empty() && gone["allow"] == json!(false) && yes.is_err(), format!("{} {} {:?} {}", card, gone, yes, ev.since(k).len()));
    wait_until(20000, || still(be, &c));
    let _ = be.session_abort(&c);
}

fn same_moment(t: &mut T, be: &Backend, ev: &mut Ev) {
    // two devices send in the same moment: one after the other, and both are there once
    let c = chat(be, None, Freedom::Manual);
    let _ = turn(be, &c, "@say ready");
    let k = ev.mark();
    let l: Vec<_> = ["ONE", "TWO", "THREE"].map(|w| { let (be, c) = (be.clone(), c.clone()); std::thread::spawn(move || be.chat_send(&c, &format!("{}\n@sleep 300\n@say heard {}", w, w), &[]).map(|_| ())) }).into_iter().map(|h| h.join().unwrap()).collect();
    wait_until(60000, || still(be, &c) && talk(be, &c).iter().filter(|x| x.starts_with("A ")).count() >= 4);
    let h = talk(be, &c);
    let n = |w: &str| h.iter().filter(|x| x.contains(w)).count();
    ev.wait(500, |_| false);
    // (never two at work in one chat: each "on" is followed by an "off")
    let mut deep = 0;
    let clash = ev.since(k).iter().filter(|v| v["t"] == json!("working") && v["sid"] == json!(c)).any(|v| { deep += if v["on"] == json!(true) { 1 } else { -1 }; deep > 1 });
    t.check("three messages in the same moment: each goes once, one after the other", l.iter().all(Result::is_ok) && ["heard ONE", "heard TWO", "heard THREE"].iter().all(|w| n(w) == 2) && !clash, format!("{:?} {:?} {}", l, h, clash));
    // Stop right after Send
    for ms in [0, 15, 60] {
        let c = chat(be, None, Freedom::Manual);
        let _ = turn(be, &c, "@say ready");
        let (b2, c2) = (be.clone(), c.clone());
        let h = std::thread::spawn(move || b2.chat_send(&c2, "@sleep 1500\n@say TOO-LATE", &[]).map(|_| ()));
        std::thread::sleep(Duration::from_millis(ms));
        let _ = be.session_abort(&c);
        // (and whenever the button says Stop it is pressed)
        let end = std::time::Instant::now() + Duration::from_secs(20);
        while std::time::Instant::now() < end && !(h.is_finished() && still(be, &c)) {
            if be.row_of(&c).is_some_and(|r| r["status"] == json!("working")) {
                let _ = be.session_abort(&c);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let _ = h.join();
        wait_until(10000, || still(be, &c));
        std::thread::sleep(Duration::from_millis(600));
        let l = talk(be, &c);
        t.check(&format!("Stop {} ms after Send: the message does not go on unseen", ms), still(be, &c) && !l.iter().any(|x| x.starts_with("A ") && x.contains("TOO-LATE")), format!("{:?}", l));
    }
}

fn no_folder(t: &mut T, be: &Backend, ab: &Path) {
    let (a, b) = (ab.join("ws").join("gone-a"), ab.join("ws").join("gone-b"));
    for d in [&a, &b] {
        let _ = std::fs::create_dir_all(d);
    }
    let c = chat(be, Some(&a), Freedom::Manual);
    let _ = turn(be, &c, "MANGO is the word\n@say ready");
    let _ = be.session_abort(&c);
    if let Some((_, pid)) = program(be, &c) {
        crate::util::kill_tree(pid);
    }
    wait_until(10000, || program(be, &c).is_none());
    let away = wait_until(10000, || std::fs::remove_dir_all(&a).is_ok() || !a.exists());
    let r = be.chat_send(&c, "@say hello", &[]);
    let waits = || be.lock().index["chats"][&c]["waiting"].clone();
    wait_until(10000, || waits()["failed"] == json!(true));
    let said = r.as_ref().err().cloned().unwrap_or_default() + str_of(&waits(), "why");
    t.check("the folder of a chat is gone: it says so in plain words", away && said.contains("folder") && !said.contains("os error") && !said.contains("Pi "), format!("{} {:?} {}", away, r, said));
    let m = be.chat_move(&c, &b.to_string_lossy());
    let back = turn(be, &c, "@say MOVED-ON");
    t.check("... and it goes on in another folder", m.is_ok() && back.contains("MOVED-ON"), format!("{:?} {}", m, back));
}

/// what git leaves out is in no change and in no point: it is named, and never thrown away
fn not_held(t: &mut T, be: &Backend, cfg: &Config, ab: &Path) {
    let d = ab.join("ws").join("held-a");
    let _ = std::fs::create_dir_all(&d);
    let g = |a: &[&str]| crate::chain::git(cfg, a, &d);
    let _ = std::fs::write(d.join("a.txt"), "one\n");
    let _ = std::fs::write(d.join(".gitignore"), "*.out\n");
    for a in [&["init", "-q"][..], &["config", "user.email", "t@example.invalid"], &["config", "user.name", "T"], &["config", "core.autocrlf", "false"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
        let _ = g(a);
    }
    let c = chat(be, Some(&d), Freedom::Plus);
    let r = be.chat_copy(&c);
    let w = std::path::PathBuf::from(str_of(&be.chat_place(&c).unwrap_or_default()["copy"], "path"));
    let _ = turn(be, &c, "@write result.out weeks of work\n@say made");
    let there = w.join("result.out").is_file();
    let q = be.chat_copy_end(&c, false).unwrap_or_default();
    let e = be.chat_copy_end(&c, true);
    // (deleted with the chat it would be gone without a word)
    let _ = be.chat_copy(&c);
    let w2 = std::path::PathBuf::from(str_of(&be.chat_place(&c).unwrap_or_default()["copy"], "path"));
    let _ = turn(be, &c, "@write result.out weeks of work\n@say made");
    let x = be.session_delete(&c, true).unwrap_or_default();
    t.check("... and it stays when the chat is deleted, and is named", w2.join("result.out").is_file() && x["kept"].as_str().is_some_and(|k| Path::new(k) == w2), format!("{} {}", x, w2.display()));
    t.check("a copy whose only new file is one that git leaves out: it is named before the copy ends", r.is_ok() && there && q["ask"].as_str().is_some_and(|x| x.contains("result.out")) && e.is_ok(), format!("{:?} {} {} {:?}", r, there, q, e));
}

/// going back leaves alone what no point holds, and Undo leaves alone what changed since
fn taken_back(t: &mut T, be: &Backend, ab: &Path) {
    let d = ab.join("ws").join("held-b");
    let _ = std::fs::create_dir_all(&d);
    for (f, w) in [("a.txt", "one\n"), (".gitignore", "*.out\n"), ("old.out", "kept by nobody\n")] {
        let _ = std::fs::write(d.join(f), w);
    }
    let c = chat(be, Some(&d), Freedom::Plus);
    let _ = turn(be, &c, "First\n@write a.txt two\n@write b.txt new\n@say one done");
    let at = be.point_list(&c).unwrap_or_default().first().and_then(|m| m["at"].as_u64()).unwrap_or(0);
    // the owner puts files there meanwhile: one is too large for a point, one is left out by git
    let _ = std::fs::write(d.join("film.bin"), vec![7u8; 9 << 20]);
    let _ = std::fs::write(d.join("new.out"), "the owner's\n");
    let b = be.point_back(&c, at, true, true);
    let is = |f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default();
    let left = d.join("film.bin").is_file() && is("new.out") == "the owner's\n" && is("old.out") == "kept by nobody\n";
    t.check("going back: what no point holds stays", b.is_ok() && is("a.txt") == "one\n" && !d.join("b.txt").exists() && left, format!("{:?} {:?} {}", b, is("a.txt"), left));
    let _ = std::fs::write(d.join("a.txt"), "the owner's own since\n");
    let u = be.point_undo(&c).unwrap_or_default();
    t.check("Undo: a file that changed since is left alone and named", is("a.txt") == "the owner's own since\n" && d.join("b.txt").is_file() && u["left"].to_string().contains("a.txt") && talk(be, &c).iter().any(|x| x.contains("one done")), format!("{} {:?}", u, talk(be, &c)));
}
