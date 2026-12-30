// What the owner writes while a model works, with the stand-in of every maker's program (queue.rs, aside.rs, extensions/steer.mjs):
// it goes in at the next step of the same turn, stands in the chat once, passes the same check as every send, never ends an
// architect's team, and what the model could not take in is kept. What was answered on the side goes along with the next message.
use super::chats_t::{claude, desk, desk_end, flat, lines};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

pub fn mid_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("mid");
    let dhome = ab.join("devin-home");
    let _ = std::fs::create_dir_all(&dhome);
    let _ = std::fs::write(dhome.join("fake-signed-in"), "test");
    let dlog = ab.join("devin.jsonl");
    unsafe { std::env::set_var("FAKE_DEVIN_LOG", &dlog) };
    let fake = crate::util::desk_dir(llm).join("test").join("fake-devin.mjs");
    let (be, rx, cfg) = desk(&ab, llm, &[("QD_DEVIN_BIN", fake.to_string_lossy().into()), ("QD_DEVIN_HOME", dhome.to_string_lossy().into())]);
    let mut ev = Ev { rx, log: vec![] };
    be.claude_check();
    be.codex_check();
    be.gemini_check();
    be.devin_check();
    let _ = be.aside_set(false);
    let dir = ab.join("ws").join("garden");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("plants.txt"), "basil and mint\n");
    makers(t, &be, &mut ev, &dir);
    checked(t, &be, &mut ev, &ab, &dir);
    beside(t, &be, &mut ev, &ab, &dir);
    team(t, &be, &mut ev, &cfg, &ab);
    unsafe { std::env::remove_var("FAKE_DEVIN_LOG") };
    desk_end(&be, pids);
}

/// by hand only, on an account whose owner said yes: one real program takes a message in between two steps.
/// QD_MID_REAL=<maker>/<model>, QD_REAL_BIN, QD_REAL_HOME (where its sign-in is; Gemini's has a place of its own and needs none)
pub fn mid_real(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let (Ok(what), Ok(bin)) = (std::env::var("QD_MID_REAL"), std::env::var("QD_REAL_BIN")) else { return };
    let Some((maker, model)) = what.split_once('/') else { return };
    let (b, h) = match maker {
        "claude" => ("QD_CLAUDE_BIN", "QD_CLAUDE_CONFIG"),
        "codex" => ("QD_CODEX_BIN", "QD_CODEX_HOME"),
        "devin" => ("QD_DEVIN_BIN", "QD_DEVIN_HOME"),
        _ => ("QD_AGY_BIN", ""),
    };
    let mut over = vec![(b, bin)];
    if let Some(x) = std::env::var("QD_REAL_HOME").ok().filter(|_| !h.is_empty()) {
        over.push((h, x));
    }
    let ab = base.join("mid-real");
    let (be, rx, _) = desk(&ab, llm, &over);
    let mut ev = Ev { rx, log: vec![] };
    let st = match maker {
        "claude" => be.claude_check(),
        "codex" => be.codex_check(),
        "devin" => be.devin_check(),
        _ => be.gemini_check(),
    };
    let _ = be.aside_set(false);
    // (the check before Gemini's first start is a message of its own to the owner's account. The gate is on all the same: what is
    //  written meanwhile comes to the model through it, so a pass here says that the gate stops a real run's step)
    if maker == "gemini" {
        *be.gemini_canary.lock().unwrap() = Some(Ok("a test by hand".into()));
    }
    let dir = ab.join("ws").join("colours");
    let _ = std::fs::create_dir_all(&dir);
    for (n, c) in [("a", "red"), ("b", "green"), ("c", "blue"), ("d", "brown"), ("e", "pink")] {
        let _ = std::fs::write(dir.join(format!("{n}.txt")), format!("{c}\n"));
    }
    let c = be.chat_new(None, Some(&dir.to_string_lossy()), Some(&m(maker, model)), Some("low"), Some(Freedom::Auto)).unwrap_or_default();
    let k = ev.mark();
    let sent = be.chat_send(&c, "In this folder are five files, a.txt to e.txt, each with one colour in it. Read them one after another, each with a tool call of its own. Then write the five colours in one line and nothing else.", &[]);
    let one = ev.wait(120_000, |v| v["sid"] == json!(c) && v["t"] == json!("tool_end")).is_some();
    let _ = be.chat_send(&c, "Please write the word LEMON at the end of that line.", &[]);
    let go = be.queue_now(&c, &first(&queue(&be, &c)));
    let from = now_ms();
    let inn = wait_until(120_000, || queue(&be, &c).is_null());
    let took = now_ms() - from;
    let done = wait_until(180_000, || !works(&be, &c));
    let n = ends(&mut ev, k, &c);
    let h = hist(&be, &c);
    let last = h.iter().rev().find(|x| x.starts_with("A ") && x.len() > 3).cloned().unwrap_or_default().to_lowercase();
    t.check(
        &format!("a message meanwhile, for real: {} takes it in within the same turn", maker),
        sent.is_ok() && one && go.is_ok() && inn && done && n == 1 && said(&be, &c).len() == 2 && ["red", "green", "blue", "brown", "pink", "lemon"].iter().all(|w| last.contains(w)),
        format!("{} {:?} {} {:?} in {} after {} ms, done {} ends {} {:?}", str_of(&st, "state"), sent.err(), one, go.err(), inn, took, done, n, h),
    );
    println!("({}: in after {} ms; {:?})", what, took, h.iter().map(|x| x.chars().take(90).collect::<String>()).collect::<Vec<_>>());
    desk_end(&be, pids);
}

fn m(p: &str, id: &str) -> Value {
    json!({"provider": p, "id": id})
}
pub(super) fn queue(be: &Backend, c: &str) -> Value {
    be.chat_view(c).map(|v| v["queue"].clone()).unwrap_or_default()
}
fn first(q: &Value) -> String {
    str_of(&q["list"][0], "id").to_string()
}
pub(super) fn hist(be: &Backend, c: &str) -> Vec<String> {
    be.chat_history(c).map(|h| flat(&h)).unwrap_or_default()
}
/// the first line of everything the owner said, in order
fn said(be: &Backend, c: &str) -> Vec<String> {
    hist(be, c).into_iter().filter(|l| l.starts_with("U ")).map(|l| l[2..].lines().next().unwrap_or("").to_string()).collect()
}
fn asides(be: &Backend, c: &str) -> Vec<Value> {
    let h = be.chat_history(c).unwrap_or_default();
    h["history"].as_array().into_iter().flatten().filter(|m| m["role"] == json!("aside")).cloned().collect()
}
pub(super) fn works(be: &Backend, c: &str) -> bool {
    crate::queue::at_work(&be.lock(), c)
}
fn on(be: &Backend, c: &str) -> bool {
    wait_until(20000, || be.chat_history(c).is_ok_and(|h| h["streaming"] == json!(true)))
}
fn rests(be: &Backend, c: &str) -> bool {
    wait_until(60000, || !works(be, c) && queue(be, c).is_null())
}
fn ends(ev: &mut Ev, k: usize, c: &str) -> usize {
    ev.wait(400, |_| false);
    ev.since(k).iter().filter(|v| v["sid"] == json!(c) && v["t"] == json!("working") && v["on"] == json!(false)).count()
}

/// one message goes in with every maker, in the same turn and once
fn makers(t: &mut T, be: &Backend, ev: &mut Ev, dir: &Path) {
    let read = r#"@call read {"path": "plants.txt"}"#;
    let l = [
        ("Claude", claude(), "@sleep 2500\n@say ONE".to_string()),
        ("Claude, when it hears it only after its last words,", claude(), "@deaf\n@sleep 2500\n@say ONE".to_string()),
        ("Codex", m("codex", crate::codex::MODELS[1].0), "@sleep 2500\n@say ONE".to_string()),
        ("Devin", m("devin", "swe-2.1"), format!("@sleep 2500\n{}\n@say ONE", read)),
        ("Gemini", m("gemini", "gemini-4-neon"), "@sleep 2500\n@read plants.txt\n@say ONE".to_string()),
    ];
    for (who, model, work) in l {
        let c = match be.chat_new(None, Some(&dir.to_string_lossy()), Some(&model), None, Some(Freedom::Auto)) {
            Ok(c) => c,
            Err(e) => {
                t.check(&format!("a message meanwhile: {} has a chat", who), false, e);
                continue;
            }
        };
        let k = ev.mark();
        let sent = be.chat_send(&c, &format!("Long one\n{}", work), &[]);
        let busy = on(be, &c);
        std::thread::sleep(Duration::from_millis(600));
        let a = be.chat_send(&c, "And the herbs\n@say TWO", &[]);
        let v = queue(be, &c);
        let go = be.queue_now(&c, &first(&v));
        let way = queue(be, &c);
        let held = be.queue_take(&c, &first(&v));
        let done = rests(be, &c);
        let n = ends(ev, k, &c);
        let h = hist(be, &c);
        let answers = h.iter().filter(|x| x.starts_with("A ")).cloned().collect::<Vec<_>>().join("|");
        t.check(
            &format!("a message meanwhile: {} takes it in within the same turn, and it stands in the chat once", who),
            sent.is_ok() && busy && a.as_ref().is_ok_and(|r| r["disposition"] == json!("queued")) && v["how"] == json!("in") && v["list"][0]["stop"] == json!(false) && go.is_ok()
                && (way.is_null() || way["list"][0]["now"] == json!(true) && held.is_err()) && done && n == 1 && said(be, &c) == ["Long one", "And the herbs"] && answers.contains("ONE") && answers.contains("TWO") && !answers.contains("nobody knows"),
            format!("{:?} {} {:?} {} {:?} way {} held {:?} done {} ends {} {:?}", sent.err(), busy, a, v, go.err(), way, held, done, n, h),
        );
        // the next one goes as ever, with the whole chat behind it
        let _ = be.chat_send(&c, "Third\n@say THREE", &[]);
        let done = wait_until(30000, || said(be, &c).len() == 3) && rests(be, &c);
        t.check(&format!("a message meanwhile: the chat goes on after it with {}", who), done && hist(be, &c).last().is_some_and(|x| x.contains("THREE")), format!("{} {:?}", done, hist(be, &c)));

        // Stop while one is on its way: it is not lost and not sent
        let _ = be.chat_send(&c, "Long two\n@sleep 15000\n@say NEVER", &[]);
        on(be, &c);
        std::thread::sleep(Duration::from_millis(400));
        let _ = be.chat_send(&c, "On its way\n@say FOUR", &[]);
        let quick = matches!(str_of(&model, "provider"), "claude" | "codex");
        let _ = if quick { Ok(Value::Null) } else { be.queue_now(&c, &first(&queue(be, &c))) };
        let stop = be.session_abort(&c);
        let calm = wait_until(15000, || !works(be, &c));
        std::thread::sleep(Duration::from_millis(900));
        let v = queue(be, &c);
        let kept = v["list"].as_array().is_some_and(|l| l.len() == 1) && v["list"][0]["now"] == json!(false);
        let back = be.queue_take(&c, &first(&v));
        t.check(&format!("a message meanwhile: after Stop it waits for the owner with {}", who), stop.is_ok() && calm && kept && back.is_ok() && !works(be, &c) && said(be, &c).len() == 4, format!("{:?} {} {} {:?} {:?}", stop.err(), calm, v, back, said(be, &c)));
        let _ = be.session_delete(&c, true);
    }
}

/// the same check as every send, and what cannot go in
fn checked(t: &mut T, be: &Backend, ev: &mut Ev, ab: &Path, dir: &Path) {
    let c = be.chat_new(None, Some(&dir.to_string_lossy()), Some(&claude()), None, Some(Freedom::Auto)).unwrap_or_default();
    let _ = be.chat_send(&c, "Long one\n@sleep 6000\n@say ONE", &[]);
    on(be, &c);
    std::thread::sleep(Duration::from_millis(500));
    // (made up; in the program it stands with blanks in it, since installer/make.py stops at a text shaped like a key, and two halves
    //  can come to lie side by side there)
    let key = "sk ant api03 Zq8vT4mWc7Lr2Xs9Kd5Hf1Jb6Ng3Py0QeRtYuIo".replace(' ', "-");
    let _ = be.chat_send(&c, &format!("The key is {}\n@say LEAK", key), &[]);
    let go = be.queue_now(&c, &first(&queue(be, &c)));
    let card = ev.wait(15000, |v| v["sid"] == json!(c) && v["t"] == json!("approval"));
    if let Some(a) = &card {
        let _ = be.session_approval(&c, str_of(a, "reqId"), false);
    }
    let back = wait_until(8000, || queue(be, &c)["list"][0]["now"] == json!(false));
    let v = queue(be, &c);
    let took = be.queue_take(&c, &first(&v));
    let done = rests(be, &c);
    let log = std::fs::read_to_string(ab.join("claude.jsonl.prompts")).unwrap_or_default();
    t.check(
        "a message meanwhile: one with a secret in it raises the same card, and after a no it is back in the queue, unsent",
        go.is_ok() && card.as_ref().is_some_and(|a| a["tool"] == json!("secrets")) && back && took.is_ok() && done && !log.contains(&key) && said(be, &c) == ["Long one"],
        format!("{:?} {:?} {} {} {:?} {} {:?}", go.err(), card.map(|a| a["tool"].clone()), back, v, took.err(), done, said(be, &c)),
    );
    let _ = be.session_delete(&c, true);

    // one with a file: Claude's and Codex's programs take it in like any other
    for (who, model, log) in [("Claude", claude(), "claude.jsonl.prompts"), ("Codex", m("codex", crate::codex::MODELS[1].0), "codex.jsonl.rpc")] {
        let c = be.chat_new(None, Some(&dir.to_string_lossy()), Some(&model), None, Some(Freedom::Auto)).unwrap_or_default();
        let word = format!("rosemary-{}", rand_hex(4));
        let file = crate::attach::take_text(&be.cfg, &format!("The herbs: basil, {}.", word)).map(|a| str_of(&a, "id").to_string()).unwrap_or_default();
        let _ = be.chat_send(&c, "Long one\n@sleep 3000\n@say ONE", &[]);
        on(be, &c);
        std::thread::sleep(Duration::from_millis(500));
        let _ = be.chat_send(&c, "Use this list\n@say TWO", &[file]);
        let v = queue(be, &c);
        let go = be.queue_now(&c, &first(&v));
        let done = rests(be, &c);
        let sent = std::fs::read_to_string(ab.join(log)).unwrap_or_default();
        let h = hist(be, &c);
        t.check(
            &format!("a message meanwhile: one with a file goes in as well with {}", who),
            v["list"][0]["stop"] == json!(false) && v["list"][0]["files"].as_array().is_some_and(|l| l.len() == 1) && go.is_ok() && done && said(be, &c).len() == 2 && h.iter().any(|x| x.contains("TWO")) && sent.contains(&word),
            format!("{} {:?} {} {:?} there {}", v, go.err(), done, h, sent.contains(&word)),
        );
        let _ = be.session_delete(&c, true);
    }
}

/// what was said on the side goes along with the next message, once; /btw stays between the owner and the answer
fn beside(t: &mut T, be: &Backend, ev: &mut Ev, ab: &Path, dir: &Path) {
    let _ = ev.mark();
    let _ = be.aside_set(true);
    let prompts = || lines(&ab.join("claude.jsonl.prompts")).iter().map(|p| str_of(p, "prompt").to_string()).collect::<Vec<_>>();
    let c = be.chat_new(None, Some(&dir.to_string_lossy()), Some(&claude()), None, Some(Freedom::Auto)).unwrap_or_default();
    let _ = be.chat_send(&c, "Long one\n@sleep 7000\n@say ONE", &[]);
    on(be, &c);
    let _ = be.chat_send(&c, "How far are you?\n@say ASKED\n@say Half of the beds are done.", &[]);
    let a = wait_until(20000, || asides(be, &c).len() == 1);
    let btw = be.aside(&c, "What is mint?\n@say A herb for tea.", None);
    let b = wait_until(20000, || asides(be, &c).len() == 2);
    let done = rests(be, &c);
    let l = asides(be, &c);
    let n = prompts().len();
    let _ = be.chat_send(&c, "Next one\n@say TWO", &[]);
    let next = wait_until(30000, || said(be, &c).len() == 2) && rests(be, &c);
    let p = prompts().get(n..).unwrap_or_default().join("\n====\n");
    let l2 = asides(be, &c);
    t.check(
        "on the side: a question that was answered there goes along with the next message, with its answer",
        a && done && next && l[0]["then"].is_null() && p.contains("How far are you?") && p.contains("Half of the beds are done.") && l[0]["told"].is_null() && l2[0]["told"] == json!(true),
        format!("{} {} {} {:?} {}", a, done, next, l2, p.chars().take(900).collect::<String>()),
    );
    t.check("on the side: /btw is never passed on", btw.is_ok() && b && l[1]["btw"] == json!(true) && !p.contains("A herb for tea.") && l2[1]["told"].is_null(), format!("{:?} {} {:?}", btw.err(), b, l2));
    t.check("on the side: the chat shows the owner's own words and nothing that was put in front of them", said(be, &c) == ["Long one", "Next one"] && !hist(be, &c).join("\n").contains("Half of the beds"), format!("{:?}", hist(be, &c)));
    let n = prompts().len();
    let _ = be.chat_send(&c, "Last one\n@say THREE", &[]);
    let _ = wait_until(30000, || said(be, &c).len() == 3) && rests(be, &c);
    let p = prompts().get(n..).unwrap_or_default().join("\n");
    t.check("on the side: it goes along once", p.contains("Last one") && !p.contains("Half of the beds"), p.chars().take(600).collect::<String>());

    // a message that changes the work: answered at once, then taken in by the one that works, together with that answer
    let meanwhile = || lines(&ab.join("claude.jsonl.prompts")).iter().filter(|p| p["meanwhile"] == json!(true)).map(|p| str_of(p, "prompt").to_string()).collect::<Vec<_>>();
    let k = meanwhile().len();
    let _ = be.chat_send(&c, "Long two\n@sleep 7000\n@say FOUR", &[]);
    on(be, &c);
    std::thread::sleep(Duration::from_millis(400));
    let _ = be.chat_send(&c, "Make it blue\n@say CHANGE\n@say I will make it blue.", &[]);
    let a = wait_until(20000, || asides(be, &c).len() == 3);
    let done = rests(be, &c);
    let a3 = asides(be, &c).get(2).cloned().unwrap_or_default();
    let p = meanwhile().get(k..).unwrap_or_default().join("\n====\n");
    let once = said(be, &c).iter().filter(|x| *x == "Make it blue").count();
    t.check(
        "on the side: what changes the work reaches the model at its next step by itself, with the answer it was given, and stands in the chat once",
        a && done && a3["then"] == json!("in") && a3["got"].is_u64() && once == 1 && p.contains("I will make it blue.") && p.matches("Make it blue").count() == 1,
        format!("{} {} {} once {} {}", a, done, a3, once, p.chars().take(1200).collect::<String>()),
    );
    let s = vabrik_phone::steps::beside(&a3);
    t.check("on the side: such an answer names its message and does not repeat it, and says that the model has it", s.moved && s.note == "The model has your message.", format!("{:?}", s));

    // Gemini answers on the side too: a run of its own, with every tool shut
    let g = be.chat_new(None, Some(&dir.to_string_lossy()), Some(&m("gemini", "gemini-4-neon")), None, Some(Freedom::Auto)).unwrap_or_default();
    let _ = be.chat_send(&g, "Long one\n@sleep 6000\n@say ONE", &[]);
    on(be, &g);
    let _ = be.chat_send(&g, "How far are you?\n@say ASKED\n@read plants.txt\n@say Nearly there.", &[]);
    let a = wait_until(25000, || asides(be, &g).len() == 1);
    let l = asides(be, &g);
    let text = l.first().map(|a| str_of(a, "a").to_string()).unwrap_or_default();
    let done = rests(be, &g);
    t.check(
        "on the side: Gemini answers there as well, and can use no tool for it",
        a && done && text.contains("Nearly there.") && text.contains("refused") && !text.contains("basil") && said(be, &g) == ["Long one"],
        format!("{} {} {:?} {:?}", a, done, l, said(be, &g)),
    );
    let _ = be.aside_set(false);
    let _ = be.session_delete(&c, true);
    let _ = be.session_delete(&g, true);
}

/// an architect whose team works: the message goes in, and nobody of the team is stopped for it
fn team(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path) {
    let _ = ev.mark();
    let dir = ab.join("ws").join("team");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("a.txt"), "a\n");
    for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["config", "core.autocrlf", "false"], &["add", "-A"], &["commit", "-q", "-m", "one"]] {
        let _ = crate::chain::git(cfg, a, &dir);
    }
    let p = be.project_create("Beds", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let made = be.project_set_roster(&pid, &[json!({"name": "coder", "model": claude(), "maxCopies": 2, "permission": "write", "job": "writes"})]);
    let subs = || be.lock().projects.recs.get(&pid).and_then(|r| r["subs"].as_array().cloned()).unwrap_or_default().iter().map(|s| str_of(s, "status").to_string()).collect::<Vec<_>>();
    let c = be.chat_new(Some(&pid), None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    let a = json!({"role": "coder", "tasks": ["@sleep 3500\n@write one.txt one\n@say one is there", "@sleep 3500\n@write two.txt two\n@say two is there"]});
    let _ = be.chat_send(&c, &format!("Go\n@call fan_out {}\n@say BOTH", a), &[]);
    let began = wait_until(30000, || subs().iter().filter(|s| *s == "working").count() == 2);
    let _ = be.chat_send(&c, "Also water them\n@say WATER", &[]);
    let go = be.queue_now(&c, &first(&queue(be, &c)));
    // (its turn is over then; the team brings its reports later: abreast.rs)
    let done = wait_until(60000, || !works(be, &c) && queue(be, &c).is_null() && !crate::abreast::owes(&be.lock(), &c));
    let h = hist(be, &c).join("|");
    t.check(
        "a message meanwhile: an architect takes it in while its team works, and nobody of the team is stopped",
        made.is_ok() && began && go.is_ok() && done && subs() == ["done", "done"] && said(be, &c).starts_with(&["Go".to_string(), "Also water them".to_string()]) && h.contains("BOTH") && h.contains("WATER"),
        format!("{:?} {} {:?} {} {:?} {}", made.err(), began, go.err(), done, subs(), h.chars().take(900).collect::<String>()),
    );
    let _ = be.session_delete(&c, true);
}
