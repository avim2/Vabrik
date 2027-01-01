// The screen without a terminal and without Vabrik: what is drawn from made-up answers, and what a key may and may not do.
use super::*;
use std::sync::mpsc::{Receiver, channel};

fn card(id: &str, sid: &str, more: Value) -> Value {
    let mut c = json!({"reqId": id, "sid": sid, "tool": "bash", "what": "npm test", "input": {"command": "npm test"}, "warn": [], "always": "npm test", "never": "", "why": null, "own": null, "secrets": false,
        "project": "p1", "projectName": "Shop", "role": "coder", "at": 1});
    for (k, v) in more.as_object().into_iter().flatten() {
        c[k] = v.clone();
    }
    c
}
/// a screen that hears a made-up Vabrik; what it asks for comes out of the other end
fn app(cards: Vec<Value>) -> (App, Receiver<(String, Value)>) {
    let (tx, rx) = channel();
    let mut a = App::new(Begin { folder: Some("D:\\shop".into()), ..Default::default() });
    a.desk = Some(Desk::test(tx));
    let m = json!({"provider": "claude", "id": "opus", "label": "Opus 5.6", "group": "Claude", "levels": ["low", "high"], "def": "high", "ready": true, "note": ""});
    a.hear(Msg::Up(json!({"t": "desk", "ticket": "t", "look": {}})));
    let ans = |a: &mut App, t: &str, v: Value| a.hear(Msg::Ans(t.into(), Ok(v)));
    ans(&mut a, "sessions", json!({"list": [
        {"id": "s1", "title": "Build the shop", "status": "waiting", "project": "p1", "updated": 5, "cwd": "D:\\shop", "subs": [{"id": "u1", "role": "coder", "status": "waiting", "sid": "h1", "model": "Neon", "since": 1, "task": "The cart"}]},
        {"id": "s2", "title": "A plain chat", "status": "idle", "project": null, "updated": 4, "cwd": "D:\\shop", "subs": []}]}));
    ans(&mut a, "projects", json!({"list": [{"id": "p1", "name": "Shop", "folder": "shop", "architect": "Opus 5.6", "openTasks": 2, "cards": 1}]}));
    ans(&mut a, "catalog", json!({"list": [m, {"provider": "local", "id": "ista", "label": "ISTA", "group": "On this PC", "levels": [], "ready": true, "note": "loads first", "say": "Quick and small"}], "last": {"provider": "claude", "id": "opus", "thinking": "high"}, "free": "manual"}));
    ans(&mut a, "needs", json!({"cards": cards, "escalations": [{"id": "e1", "pid": "p1", "projectName": "Shop", "text": "One step or two?", "at": 1}], "hidden": 0}));
    ans(&mut a, "usage", json!({"list": [{"t": "Claude", "used": 42}]}));
    a.began = Instant::now() - Duration::from_secs(9);
    rx.try_iter().for_each(drop);
    (a, rx)
}
fn open(a: &mut App, sid: &str, history: Value) {
    a.open_chat(sid);
    a.hear(Msg::Ans(format!("transcript:{}", sid), Ok(json!({"sid": sid, "title": "Build the shop", "model": {"provider": "claude", "id": "opus", "label": "Opus 5.6"}, "thinking": "high", "levels": ["low", "high"], "free": "manual", "history": history, "streaming": false}))));
}
fn key(a: &mut App, t: &str) {
    for c in t.chars() {
        a.hear(Msg::In(Event::Key(if c == '\n' { Key::Enter } else { Key::Char(c) }, Mods::default())));
    }
}
fn seen(a: &mut App) -> String {
    a.tick();
    a.draw((100, 30)).all()
}
fn answers(rx: &Receiver<(String, Value)>) -> Vec<Value> {
    rx.try_iter().filter(|(op, _)| op == "answer").map(|x| x.1).collect()
}
fn earlier(a: &mut App) {
    a.tick();
    let t = Instant::now() - Duration::from_secs(2);
    a.asked = a.asked.take().map(|c| (c.0, t));
    (a.typed, a.moved) = (None, None);
}

const SAID: &str = "# The plan\n\nIt has **three** parts, with `code` and [a link](https://example.org):\n\n1. first\n   - below it\n2. second\n\n| a | b |\n|---|---|\n| 1 | two words |\n\n```rust\nfn main() { println!(\"hi\"); } // a remark\n```\n> said";

#[test]
fn every_page_fits_every_size() {
    let (mut a, _rx) = app(vec![card("r1", "h1", json!({})), card("r2", "s2", json!({"tool": "write", "what": "D:\\shop\\cart.html", "input": {"path": "D:\\shop\\cart.html", "content": "a\nb\nc\nd\ne\nf\ng\nh"}}))]);
    open(&mut a, "s1", json!([{"role": "user", "text": "Build a shop with a very long wish that goes on and on until it has to be broken into more than one line"},
        {"role": "assistant", "blocks": [{"type": "thinking", "text": "Hm."}, {"type": "text", "text": SAID}, {"type": "toolCall", "id": "c1", "name": "bash", "args": {"command": "npm test"}}]},
        {"role": "toolResult", "id": "c1", "name": "bash", "text": "all good\n".repeat(80), "isError": false}]));
    for (t, v) in [
        ("tab:Team", json!({"pid": "p1", "architect": {"label": "Opus 5.6", "thinking": "high"}, "roles": [{"role": "coder", "model": {"label": "Neon"}, "thinking": "low", "state": "waiting", "job": "writes code"}]})),
        ("tab:Board", json!({"tasks": [{"id": "t1", "title": "The cart", "status": "running", "owner": "coder", "at": 1}, {"id": "t2", "title": "The till, which has a name that is longer than a narrow terminal has room for", "status": "planned", "at": 1}]})),
        ("tab:Time", json!({"nth": 1, "runs": 2, "tEnd": 20.0, "live": true, "lanes": [{"role": "coder", "model": "Neon", "spans": [[10.0, 0.0, "wait", true, ""], [0.0, 20.0, "work", false, ""]]}, {"role": "model server", "sys": true, "spans": [[0.0, 20.0, "loaded", false, ""]]}]})),
        ("set", json!({"title": "", "items": [{"k": "head", "t": "Models"}, {"k": "card", "items": [{"k": "switch", "key": "x", "t": "A switch with rather many words in it", "on": true, "say": "And more about it"}, {"k": "go", "t": "Further", "v": "off", "page": "y"}]}, {"k": "note", "t": "A note."}]})),
    ] {
        a.hear(Msg::Ans(t.into(), Ok(v)));
    }
    for (t, _) in TABS {
        a.tab = t;
        for w in [1, 12, 30, 41, 60, 80, 133, 240] {
            for h in [1, 5, 10, 17, 24, 60] {
                let g = a.draw((w, h));
                assert!((g.w, g.h) == (w, h) && g.all().lines().all(|l| width(l) <= w), "{} {}x{}", TABS.iter().find(|x| x.0 == t).unwrap().1, w, h);
            }
        }
    }
    // what overlaps counts once, and what the model server only holds is no work of anybody
    a.tab = Tab::Time;
    let t = seen(&mut a);
    assert!(t.contains("20 s") && !t.contains("30 s") && !t.contains("model server"), "{}", t);
}
#[test]
fn a_model_cannot_speak_to_the_terminal() {
    let evil = "ok\x1b]52;c;ZXZpbA==\x07\x1b[2J\u{9b}31m\u{202e}end";
    let (mut a, _rx) = app(vec![card("r1", "s1", json!({"what": evil, "input": {"command": evil}, "warn": [evil]}))]);
    open(&mut a, "s1", json!([{"role": "user", "text": evil}, {"role": "assistant", "blocks": [{"type": "text", "text": format!("{0}\n\n```\n{0}\n```\n`{0}`", evil)}]}]));
    for (t, _) in TABS {
        a.tab = t;
        a.tick();
        let g = a.draw((100, 40));
        // every command in it is one of ours: a colour, a place, or the frame of a picture
        let all = g.diff(None);
        for x in all.split('\x1b').skip(1) {
            let end = x[1..].find(|c: char| c.is_ascii_alphabetic()).unwrap() + 1;
            assert!(x.starts_with('[') && matches!(&x[end..end + 1], "m" | "H" | "h" | "l") || x.starts_with("[2J"), "{:?}", x);
        }
        assert!(!all.chars().any(|c| c.is_control() && c != '\x1b' || c == '\u{202e}'));
    }
    assert!(!one(evil).contains('\x1b') && !crate::safe(evil).chars().any(|c| c.is_control() || c == '\u{202e}'));
}
#[test]
fn a_card_is_answered_by_a_key_that_was_meant_for_it() {
    // (a chat that is opened while its card waits already)
    let (mut a, rx) = app(vec![card("r1", "h1", json!({}))]);
    open(&mut a, "s1", json!([]));
    let t = seen(&mut a);
    assert!(t.contains("The coder asks: ") && t.contains("npm test") && t.contains("y yes") && t.contains("a always here"), "{}", t);
    // it came this very moment: the letters were on their way to the box
    key(&mut a, "yes");
    assert!(answers(&rx).is_empty() && a.edit.is_empty());
    earlier(&mut a);
    key(&mut a, "x");
    assert!(answers(&rx).is_empty());
    key(&mut a, "y");
    assert!(answers(&rx).is_empty()); // (that came right behind another letter)
    earlier(&mut a);
    key(&mut a, "y");
    let l = answers(&rx);
    assert!(l.len() == 1 && l[0]["reqId"] == json!("r1") && l[0]["choice"] == json!("once") && l[0]["sid"] == json!("h1"), "{:?}", l);
    assert!(!seen(&mut a).contains("asks:"));
    // the answer did not get there: it waits again
    a.hear(Msg::Ans("do".into(), Err("It is gone.".into())));
    let t = seen(&mut a);
    assert!(t.contains("asks:") && t.contains("It is gone."), "{}", t);
}
#[test]
fn a_sentence_that_begins_beside_a_card_is_no_answer() {
    let (mut a, rx) = app(vec![card("r1", "s1", json!({}))]);
    open(&mut a, "s1", json!([]));
    seen(&mut a);
    earlier(&mut a);
    key(&mut a, "may I say yes, and always?");
    assert!(answers(&rx).is_empty() && a.pop.is_empty() && seen(&mut a).contains("A card has the keys now"));
    // the page was somewhere else meanwhile: it is in sight only from now on
    earlier(&mut a);
    a.go(Tab::Board);
    a.tick();
    a.asked = a.asked.take().map(|c| (c.0, Instant::now() - Duration::from_secs(5)));
    a.go(Tab::Chat);
    key(&mut a, "y");
    assert!(answers(&rx).is_empty());
    // "always" is a rule for later: it is told first
    earlier(&mut a);
    key(&mut a, "a");
    assert!(answers(&rx).is_empty() && seen(&mut a).contains("From now on without a question: npm test"));
    key(&mut a, "y");
    assert!(answers(&rx).is_empty());
    earlier(&mut a);
    key(&mut a, "y");
    assert_eq!(answers(&rx)[0]["choice"], json!("always"));
}
#[test]
fn a_question_that_comes_by_itself_is_not_answered_by_what_is_being_written() {
    let (mut a, rx) = app(vec![]);
    open(&mut a, "s1", json!([]));
    key(&mut a, "every ");
    a.hear(Msg::Ans("do".into(), Ok(json!({"ask": "This looks secret. Push anyway?", "button": "Push anyway", "again": {"pid": "p1", "do": "push"}}))));
    seen(&mut a);
    key(&mut a, "yn");
    a.asked = a.asked.take().map(|c| (c.0, Instant::now() - Duration::from_secs(2)));
    key(&mut a, "y");
    let done = |rx: &Receiver<(String, Value)>| rx.try_iter().filter(|x| x.0 == "work_do").count();
    assert!(done(&rx) == 0 && seen(&mut a).contains("Push anyway?"));
    earlier(&mut a);
    key(&mut a, "y");
    assert!(done(&rx) == 1 && a.pop.is_empty());
}
#[test]
fn auto_plus_for_every_chat_takes_the_whole_word_too() {
    let (mut a, rx) = app(vec![]);
    a.go(Tab::Settings);
    let o = |v: &str| json!({"v": v, "t": v, "say": "", "sure": v == "auto+"});
    a.hear(Msg::Ans("set".into(), Ok(json!({"title": "", "items": [{"k": "card", "items": [{"k": "pick", "key": "free", "t": "Every chat", "value": "auto", "options": [o("auto"), o("auto+")]}]}]}))));
    let sets = |rx: &Receiver<(String, Value)>| rx.try_iter().filter(|x| x.0 == "set_do").map(|x| x.1["value"].clone()).collect::<Vec<_>>();
    key(&mut a, "\n");
    a.hear(Msg::In(Event::Key(Key::Down, Mods::default())));
    key(&mut a, "\n");
    assert!(sets(&rx).is_empty() && seen(&mut a).contains("Type yes and press Enter"));
    key(&mut a, "yes\n");
    assert_eq!(sets(&rx), [json!("auto+")]);
}
/// a model of a maker that is not in the project yet: the question stands over the Team page, which stays as it was
#[test]
fn a_maker_is_let_in_from_the_team_page() {
    let (mut a, rx) = app(vec![]);
    a.pid = Some("p1".into());
    a.go(Tab::Team);
    a.hear(Msg::Ans("tab:Team".into(), Ok(json!({"pid": "p1", "architect": {"label": "Opus 5.6", "thinking": "high"}, "roles": []}))));
    a.hear(Msg::Ans("tab:Team".into(), Ok(json!({"ask": "Let ChatGPT into \"Shop\"?", "button": "Let it in", "op": "team_set", "again": {"pid": "p1", "architect": true, "seen": "m1"}}))));
    let there = seen(&mut a);
    assert!(there.contains("Let ChatGPT into") && there.contains("Opus 5.6"), "{}", there);
    earlier(&mut a);
    key(&mut a, "y");
    let l: Vec<Value> = rx.try_iter().filter(|x| x.0 == "team_set").map(|x| x.1).collect();
    assert_eq!(l, [json!({"pid": "p1", "architect": true, "seen": "m1", "yes": true})]);
}
#[test]
fn a_page_that_comes_anew_does_not_put_another_piece_under_the_key() {
    let (mut a, rx) = app(vec![]);
    a.pid = Some("p1".into());
    a.go(Tab::Changes);
    let w = |id: &str| json!({"id": id, "title": id, "state": "ready", "canApply": true, "plus": 1, "minus": 0});
    let mut page = |a: &mut App, l: &[&str]| a.hear(Msg::Ans("tab:Changes".into(), Ok(json!({"list": l.iter().map(|x| w(x)).collect::<Vec<_>>()}))));
    let applied = |rx: &Receiver<(String, Value)>| rx.try_iter().filter(|x| x.0 == "work_do").map(|x| s(&x.1, "id").to_string()).collect::<Vec<_>>();
    page(&mut a, &["cart", "till"]);
    page(&mut a, &["new", "cart", "till"]);
    // (one letter alone changes nothing: it asks)
    key(&mut a, "a");
    assert!(applied(&rx).is_empty() && seen(&mut a).contains("Put \"cart\" into the folder?"));
    earlier(&mut a);
    key(&mut a, "y");
    assert_eq!(applied(&rx), ["cart"]);
    page(&mut a, &["new", "till"]);
    key(&mut a, "a");
    assert!(applied(&rx).is_empty());
}
/// what sends work out or throws it away is never one letter away
#[test]
fn every_letter_on_changes_asks_first() {
    for (k, says) in [("p", "Push this folder?"), ("r", "Open a pull request for"), ("x", "Reject \"cart\"?")] {
        let (mut a, rx) = app(vec![]);
        a.pid = Some("p1".into());
        a.go(Tab::Changes);
        a.hear(Msg::Ans("tab:Changes".into(), Ok(json!({"git": {}, "list": [{"id": "w1", "title": "cart", "state": "ready", "canApply": true, "canPull": true}]}))));
        key(&mut a, k);
        assert!(seen(&mut a).contains(says) && !rx.try_iter().any(|x| x.0 == "work_do"), "{}", k);
        earlier(&mut a);
        key(&mut a, "y");
        assert!(rx.try_iter().any(|x| x.0 == "work_do"), "{}", k);
    }
}
/// a card whose first lines have no room, and one that is longer than its line in the list: a yes opens it, and counts once its end was in sight
#[test]
fn a_yes_to_what_does_not_stand_there_is_none() {
    let long = "echo one &&\necho two &&\necho three &&\nrm -rf everything";
    let c = card("r1", "s1", json!({"what": long, "input": {"command": long}, "warn": ["It deletes"]}));
    let low = |a: &mut App| {
        a.tick();
        a.draw((80, 12)).all()
    };
    let (mut a, rx) = app(vec![c.clone()]);
    open(&mut a, "s1", json!([]));
    assert!(low(&mut a).contains("There is more above"));
    earlier(&mut a);
    key(&mut a, "y");
    assert!(answers(&rx).is_empty() && low(&mut a).contains("What it wants to do"));
    // (closed before its end: it opens again)
    a.hear(Msg::In(Event::Key(Key::Esc, Mods::default())));
    low(&mut a);
    earlier(&mut a);
    key(&mut a, "y");
    assert!(answers(&rx).is_empty());
    a.hear(Msg::In(Event::Key(Key::End, Mods::default())));
    assert!(low(&mut a).contains("rm -rf everything"));
    a.hear(Msg::In(Event::Key(Key::Esc, Mods::default())));
    low(&mut a);
    earlier(&mut a);
    key(&mut a, "y");
    assert_eq!(answers(&rx).len(), 1);
    // with room for all of it one letter is enough
    let (mut a, rx) = app(vec![c]);
    open(&mut a, "s1", json!([]));
    seen(&mut a);
    earlier(&mut a);
    key(&mut a, "y");
    assert_eq!(answers(&rx).len(), 1);
    // the list under For you has one line for it
    let (mut a, rx) = app(vec![card("r1", "s1", json!({"what": "x".repeat(300)}))]);
    a.go(Tab::You);
    seen(&mut a);
    earlier(&mut a);
    key(&mut a, "y");
    assert!(answers(&rx).is_empty() && seen(&mut a).contains("What it wants to do"));
}
/// a change of several places is shown whole before a yes is asked for
#[test]
fn every_place_of_a_change_is_printed() {
    let l = changed(&json!({"path": "a.txt", "edits": [{"oldText": "one", "newText": "two"}, {"oldText": "three", "newText": "four"}]}));
    assert_eq!(l, ["  - one", "  + two", "  ...", "  - three", "  + four"]);
}
#[test]
fn what_is_being_written_stays_with_its_chat() {
    let (mut a, rx) = app(vec![]);
    let ctrl_n = |a: &mut App| a.hear(Msg::In(Event::Key(Key::Char('n'), Mods { ctrl: true, ..Default::default() })));
    key(&mut a, "for a new one");
    ctrl_n(&mut a);
    assert_eq!(a.edit.text, "for a new one");
    open(&mut a, "s2", json!([]));
    assert_eq!(a.edit.text, "");
    key(&mut a, "for the second");
    ctrl_n(&mut a);
    assert_eq!(a.edit.text, "for a new one");
    a.open_chat("s2");
    assert_eq!(a.edit.text, "for the second");
    // the open chat is deleted on another device
    a.edit.set("");
    ctrl_n(&mut a);
    a.edit.set("");
    a.open_chat("s2");
    key(&mut a, "still here");
    // (it could not be read for a moment: it stays open, and is read again)
    a.hear(Msg::Ans("transcript:s2".into(), Err("Not now.".into())));
    assert!(a.sid.as_deref() == Some("s2") && a.reread.is_some());
    a.rows.retain(|r| s(r, "id") != "s2");
    a.hear(Msg::Ans("transcript:s2".into(), Err("It is gone.".into())));
    assert!(a.sid.is_none() && a.edit.text == "still here");
    // written while the first message of a new chat is on its way
    a.edit.set("");
    key(&mut a, "First\nand mo");
    let n = a.nth;
    a.hear(Msg::Ans(format!("new:{}", n), Ok(json!({"sid": "s9"}))));
    assert!(a.sid.as_deref() == Some("s9") && a.edit.text == "and mo");
    // a command of the owner's own that did not work, while another chat is open: its words wait in their own chat, and nobody waits for it
    a.open_chat("s2");
    a.edit.set("");
    key(&mut a, "!make\n");
    let n = a.nth;
    open(&mut a, "s1", json!([]));
    a.hear(Msg::Ans(format!("run:{}", n), Err("No.".into())));
    assert!(a.edit.text.is_empty() && a.sent.is_empty());
    a.open_chat("s2");
    assert_eq!(a.edit.text, "!make");
    // taken back before its model had begun
    a.edit.set("");
    a.stop();
    a.hear(Msg::Ev(json!({"ev": "tx", "e": {"t": "waiting", "sid": "s2", "waiting": null, "back": {"text": "Wait for me", "files": []}}})));
    assert_eq!(a.edit.text, "Wait for me");
    drop(rx);
}
/// two messages right behind each other are one chat, not two
#[test]
fn a_second_message_waits_for_its_chat() {
    let (mut a, rx) = app(vec![]);
    key(&mut a, "One\nTwo\n");
    let ops = |rx: &Receiver<(String, Value)>| rx.try_iter().filter(|x| matches!(x.0.as_str(), "chat_new" | "send")).map(|x| (x.0, x.1["text"].clone())).collect::<Vec<_>>();
    assert_eq!(ops(&rx), [("chat_new".to_string(), json!("One"))]);
    a.hear(Msg::Ans("new:1".into(), Ok(json!({"sid": "s9"}))));
    assert_eq!(ops(&rx), [("send".to_string(), json!("Two"))]);
    // it could not be begun: both come back
    let (mut a, _rx) = app(vec![]);
    key(&mut a, "One\nTwo\n");
    a.hear(Msg::Ans("new:1".into(), Err("No.".into())));
    assert_eq!(a.edit.text, "One\nTwo");
}
/// what the terminal was started with holds for a chat that is there already, before the words go to it; and a slip sends nothing
#[test]
fn the_start_words_hold_for_an_old_chat_too() {
    let begin = |b: Begin| {
        let (tx, rx) = channel();
        let mut a = App::new(Begin { text: Some("And this?".into()), ..b });
        a.desk = Some(Desk::test(tx));
        a.hear(Msg::Up(json!({"t": "desk", "ticket": "t", "look": {}})));
        for (t, v) in [("catalog", json!([{"provider": "claude", "id": "opus", "label": "Opus 5.6"}])), ("projects", json!([])), ("sessions", json!([{"id": "s1", "cwd": "D:\\shop", "updated": 5}]))] {
            a.hear(Msg::Ans(t.into(), Ok(json!({"list": v}))));
        }
        (a, rx)
    };
    let went = |rx: &Receiver<(String, Value)>| rx.try_iter().filter(|x| matches!(x.0.as_str(), "send" | "chat_new" | "chat_set")).collect::<Vec<_>>();
    let (mut a, rx) = begin(Begin { chat: Some("s1".into()), mode: Some("manual".into()), ..Default::default() });
    let l = went(&rx);
    assert!(l.len() == 1 && l[0].0 == "chat_set" && l[0].1["free"] == json!("manual") && l[0].1["sid"] == json!("s1"), "{:?}", l);
    a.hear(Msg::Ans("begin:send".into(), Ok(json!({"free": "manual"}))));
    assert_eq!(went(&rx)[0].0, "send");
    // (it did not take the mode: nothing goes to it)
    let (mut a, rx) = begin(Begin { chat: Some("s1".into()), mode: Some("manual".into()), ..Default::default() });
    a.hear(Msg::Ans("begin:send".into(), Err("Not now.".into())));
    assert!(went(&rx).len() == 1 && a.edit.text == "And this?");
    for b in [Begin { model: Some("nobody".into()), ..Default::default() }, Begin { project: Some("nowhere".into()), ..Default::default() }] {
        let (a, rx) = begin(b);
        assert!(went(&rx).is_empty() && a.edit.text == "And this?");
    }
}
#[test]
fn a_stroke_and_a_foreign_word_are_no_command_and_no_crash() {
    let (mut a, rx) = app(vec![]);
    open(&mut a, "s1", json!([]));
    for t in ["/ \u{130}stanbul", "/ \u{43f}\u{440}\u{438}\u{432}\u{435}\u{442}", "/\u{130} x"] {
        a.edit.set(t);
        a.send();
    }
    assert_eq!(rx.try_iter().filter(|x| x.0 == "command").count(), 3);
    // the lists fit a low window too
    a.pick_chat();
    a.draw((80, 10));
}
/// Esc says "back to the card" while somebody writes beside one: it does not stop the model
#[test]
fn esc_goes_back_to_the_card_first() {
    let (mut a, rx) = app(vec![card("r1", "s1", json!({}))]);
    open(&mut a, "s1", json!([]));
    a.talk.as_mut().unwrap().working = true;
    seen(&mut a);
    a.hear(Msg::In(Event::Key(Key::Tab, Mods::default())));
    assert!(a.writes);
    a.hear(Msg::In(Event::Key(Key::Esc, Mods::default())));
    assert!(!a.writes && !rx.try_iter().any(|x| x.0 == "stop"));
}
/// a plain chat is in no project, whatever was open before it
#[test]
fn a_plain_chat_takes_no_project_along() {
    let (mut a, rx) = app(vec![]);
    open(&mut a, "s1", json!([]));
    assert_eq!(a.pid.as_deref(), Some("p1"));
    open(&mut a, "s2", json!([]));
    assert!(a.pid.is_none());
    a.new_chat();
    key(&mut a, "Hello\n");
    assert!(rx.try_iter().any(|x| x.0 == "chat_new" && x.1["pid"].is_null()));
}
#[test]
fn two_messages_and_the_first_does_not_arrive() {
    let (mut a, _rx) = app(vec![]);
    open(&mut a, "s1", json!([]));
    key(&mut a, "One\nTwo\nthr");
    a.hear(Msg::Ans("send:2".into(), Ok(json!({}))));
    a.hear(Msg::Ans("send:1".into(), Err("Not now.".into())));
    assert_eq!(a.edit.text, "One\nthr");
}
#[test]
fn a_suggested_message_is_taken_with_tab() {
    let (mut a, rx) = app(vec![]);
    open(&mut a, "s2", json!([{"role": "user", "text": "Fix it"}, {"role": "assistant", "blocks": [{"type": "text", "text": "Done."}]}]));
    seen(&mut a);
    let asked = |rx: &Receiver<(String, Value)>| rx.try_iter().filter(|(op, _)| op == "suggest" || op == "send").map(|x| x.0).collect::<Vec<_>>();
    assert_eq!(asked(&rx), ["suggest"]);
    a.hear(Msg::Ans("suggest:s2".into(), Ok(json!({"text": "Now run the tests"}))));
    let t = seen(&mut a);
    assert!(t.contains("Now run the tests  Tab"), "{}", t);
    a.hear(Msg::In(Event::Key(Key::Tab, Mods::default())));
    assert!(a.edit.text == "Now run the tests" && a.tab == Tab::Chat && asked(&rx).is_empty());
    // (with words of one's own in the box there is none)
    a.edit.set("Mine");
    assert!(!seen(&mut a).contains("Now run"));
}
#[test]
fn a_models_question_is_answered_with_a_number() {
    let q = |id: &str, several: bool| json!({"cards": [card(id, "s2", json!({"tool": "ask_owner", "what": "Which one?", "input": {"question": "Which one?", "several": several, "choices": [{"label": "SQLite", "note": "one file"}, {"label": "Postgres", "note": ""}, {"label": "Neither", "note": ""}]}}))], "escalations": [], "hidden": 0});
    let (mut a, rx) = app(vec![]);
    open(&mut a, "s2", json!([]));
    a.hear(Msg::Ans("needs".into(), Ok(q("own-ask-1", false))));
    let t = seen(&mut a);
    assert!(t.contains("Which one?") && t.contains("1 SQLite  one file") && t.contains("d you decide") && !t.contains("allow"), "{}", t);
    // (a letter that was on its way when the card came is no answer; and yes is none at all)
    key(&mut a, "2");
    earlier(&mut a);
    key(&mut a, "y");
    assert!(answers(&rx).is_empty());
    earlier(&mut a);
    key(&mut a, "2");
    assert_eq!(answers(&rx), [json!({"sid": "s2", "reqId": "own-ask-1", "choice": "said", "a": {"picks": [1], "words": ""}})]);
    a.hear(Msg::Ans("needs".into(), Ok(q("own-ask-2", true))));
    earlier(&mut a);
    key(&mut a, "31");
    assert!(answers(&rx).is_empty() && seen(&mut a).contains("[x] SQLite"));
    earlier(&mut a);
    key(&mut a, "\n");
    let mut l = answers(&rx)[0]["a"]["picks"].as_array().cloned().unwrap();
    l.sort_by_key(|x| x.as_u64());
    assert_eq!(l, [json!(0), json!(2)]);
    a.hear(Msg::Ans("needs".into(), Ok(q("own-ask-3", false))));
    earlier(&mut a);
    key(&mut a, "d");
    assert_eq!(answers(&rx)[0]["a"], json!({"picks": [], "words": ""}));
}
#[test]
fn a_line_of_a_change_is_answered_and_a_chat_goes_back() {
    let (mut a, rx) = app(vec![]);
    open(&mut a, "s2", json!([]));
    let page = |a: &mut App, p: &str, v: Value| {
        a.sets = vec![(String::new(), String::new()), (p.into(), String::new())];
        a.go(Tab::Settings);
        a.hear(Msg::Ans("set".into(), Ok(v)));
    };
    page(&mut a, "changes:s2:300:0", json!({"title": "a.rs", "items": [{"k": "diff", "key": "say", "path": "a.rs", "diff": "--- a/a.rs\n+++ b/a.rs\n@@ -3,2 +3,2 @@\n fn a() {\n-    1\n+    2\n@@ -9 +9 @@\n-x\n+y\n"}]}));
    let t = seen(&mut a);
    assert!(t.contains("fn a() {") && t.contains("4 -     1") && t.contains("4 +     2"), "{}", t);
    // (down two lines, Enter, words, Enter)
    a.sel.insert(Tab::Settings, 2);
    rx.try_iter().for_each(drop);
    key(&mut a, "\n");
    assert!(seen(&mut a).contains("Line 4"));
    key(&mut a, "Why 2?\n");
    let l: Vec<Value> = rx.try_iter().filter(|(op, _)| op == "set_do").map(|x| x.1).collect();
    assert!(l.len() == 1 && l[0]["value"] == json!("Why 2?") && l[0]["key"].as_str().unwrap().starts_with("say:5:") && l[0]["page"] == json!("changes:s2:300:0"), "{:?}", l);
    // going back opens the chat with the words of that message in the box
    page(&mut a, "back:s2:300", json!({"title": "Go back", "items": []}));
    a.hear(Msg::Ans("setdo".into(), Ok(json!({"say": "Went back.", "sid": "s2", "draft": "Make it 2"}))));
    assert!(a.tab == Tab::Chat && a.edit.text == "Make it 2", "{:?}", a.edit.text);
    // it went back somewhere else: the chat is read anew
    rx.try_iter().for_each(drop);
    a.hear(Msg::Up(json!({"ev": "tx", "e": {"t": "rewound", "sid": "s2"}})));
    assert!(rx.try_iter().any(|(op, _)| op == "transcript"));
}
#[test]
fn a_task_for_later_is_asked_about_and_told_apart() {
    let c = card("own-1", "s2", json!({"tool": "schedule", "what": "Every Monday at 8:00, for coder:\nUpdate the packages\nand run the tests"}));
    let (mut a, _rx) = app(vec![c]);
    open(&mut a, "s2", json!([{"role": "user", "text": "Look through the bugs", "sent": "Sent by a schedule: Every day at 9:00"}]));
    let t = seen(&mut a);
    assert!(t.contains("Sent by a schedule: Every day at 9:00") && t.contains("Look through the bugs"), "{t}");
    assert!(t.contains("asks: plan this for later?") && t.contains("Every Monday at 8:00, for coder:") && t.contains("and run the tests"), "{t}");
}
#[test]
fn somebody_who_writes_goes_on_writing() {
    let (mut a, rx) = app(vec![]);
    open(&mut a, "s1", json!([]));
    key(&mut a, "every da");
    a.hear(Msg::Ans("needs".into(), Ok(json!({"cards": [card("r1", "s1", json!({}))]}))));
    seen(&mut a);
    earlier(&mut a);
    key(&mut a, "y");
    assert!(answers(&rx).is_empty() && a.edit.text == "every day", "{:?}", a.edit.text);
}
#[test]
fn in_the_list_the_bar_stays_on_its_card() {
    let (mut a, rx) = app(vec![card("r1", "x", json!({})), card("r2", "y", json!({}))]);
    a.go(Tab::You);
    a.move_sel(1);
    a.hear(Msg::Ans("needs".into(), Ok(json!({"cards": [card("r0", "x", json!({})), card("r1", "x", json!({})), card("r2", "y", json!({}))]}))));
    earlier(&mut a);
    key(&mut a, "y");
    assert_eq!(answers(&rx).iter().map(|x| s(x, "reqId").to_string()).collect::<Vec<_>>(), ["r2"]);
    // (a key that is held down says yes to one card, not to all of them)
    key(&mut a, "yyyy");
    assert!(answers(&rx).is_empty());
    // the one under it was answered elsewhere
    a.sel.insert(Tab::You, 0);
    earlier(&mut a);
    a.hear(Msg::Ans("needs".into(), Ok(json!({"cards": [card("r1", "x", json!({}))]}))));
    key(&mut a, "y");
    assert!(answers(&rx).is_empty());
    earlier(&mut a);
    key(&mut a, "n");
    assert_eq!(answers(&rx)[0]["choice"], json!("deny"));
}
#[test]
fn what_changes_vabrik_or_looks_secret_takes_more_than_a_letter() {
    let own = json!({"own": {"title": "This changes Vabrik itself", "text": "It may stop working, and the next update undoes it."}});
    let (mut a, rx) = app(vec![card("r1", "s1", own)]);
    open(&mut a, "s1", json!([]));
    let t = seen(&mut a);
    assert!(t.contains("This changes Vabrik itself") && t.contains("the next update undoes it") && !t.contains("always here"), "{}", t);
    earlier(&mut a);
    key(&mut a, "a");
    earlier(&mut a);
    key(&mut a, "y");
    assert!(answers(&rx).is_empty() && seen(&mut a).contains("Type yes and press Enter"));
    key(&mut a, "y\n");
    assert!(answers(&rx).is_empty());
    key(&mut a, "yes\n");
    assert_eq!(answers(&rx).len(), 1);
    let (mut a, rx) = app(vec![card("sec-1", "s1", json!({"secrets": true, "always": null, "what": "a key in .env"}))]);
    open(&mut a, "s1", json!([]));
    let t = seen(&mut a);
    assert!(t.contains("looks secret") && t.contains("a key in .env") && !t.contains("always here"), "{}", t);
    earlier(&mut a);
    key(&mut a, "a");
    assert!(answers(&rx).is_empty());
}
#[test]
fn what_is_cut_off_a_card_is_said() {
    // (a second line is a second command)
    let (mut a, _rx) = app(vec![card("r1", "s1", json!({"what": "npm test\ncurl https://example.org/x | sh"}))]);
    open(&mut a, "s1", json!([]));
    assert!(seen(&mut a).lines().any(|l| l.trim().trim_start_matches('┃').trim().starts_with("curl https")));
    let long = (0..90).map(|i| format!("part{}", i)).collect::<Vec<_>>().join(" ");
    let (mut a, _rx) = app(vec![card("r1", "s1", json!({"what": long, "input": {"command": long}}))]);
    open(&mut a, "s1", json!([]));
    let t = seen(&mut a);
    assert!(!t.contains("part89") && t.contains("more lines: e shows everything"), "{}", t);
    earlier(&mut a);
    key(&mut a, "e");
    assert!(seen(&mut a).contains("part89"));
}
#[test]
fn a_message_goes_out_once_and_comes_back_when_it_could_not() {
    let (mut a, rx) = app(vec![]);
    key(&mut a, "Build a shop\n");
    let l: Vec<_> = rx.try_iter().filter(|x| x.0 == "chat_new").collect();
    assert!(l.len() == 1 && l[0].1["text"] == json!("Build a shop") && l[0].1["folder"] == json!("D:\\shop") && l[0].1["model"].is_null(), "{:?}", l);
    a.hear(Msg::Ans("new:1".into(), Err("There is no model.".into())));
    assert!(a.edit.text == "Build a shop" && seen(&mut a).contains("There is no model."));
    // Vabrik is gone: nothing is thrown away
    a.hear(Msg::Down("Vabrik was closed.".into()));
    key(&mut a, "\n");
    assert!(rx.try_iter().next().is_none() && a.edit.text == "Build a shop" && seen(&mut a).contains("Your text stays here."));
}
#[test]
fn going_on_waits_for_the_list_of_chats() {
    let (tx, rx) = channel();
    let mut a = App::new(Begin { folder: Some("D:\\shop".into()), more: true, text: Some("And this?".into()), ..Default::default() });
    a.desk = Some(Desk::test(tx));
    a.hear(Msg::Up(json!({"t": "desk", "ticket": "t", "look": {}})));
    a.hear(Msg::Ans("catalog".into(), Ok(json!({"list": []}))));
    a.hear(Msg::Ans("projects".into(), Ok(json!({"list": []}))));
    assert!(a.sid.is_none() && !rx.try_iter().any(|x| x.0 == "chat_new"), "it is not known yet which chat is the last one");
    a.hear(Msg::Ans("sessions".into(), Ok(json!({"list": [{"id": "s1", "cwd": "D:\\shop", "updated": 5}, {"id": "s2", "cwd": "D:\\else", "updated": 9}]}))));
    assert_eq!(a.sid.as_deref(), Some("s1"));
    assert!(!rx.try_iter().any(|x| x.0 == "chat_new"));
}
#[test]
fn whoever_sends_and_leaves_at_once_still_learns_the_way_back() {
    let (mut a, _rx) = app(vec![]);
    key(&mut a, "Build a shop\n");
    a.done = true;
    assert!(!a.over() && a.farewell().is_empty(), "there is no chat yet to come back to");
    a.hear(Msg::Ans("new:1".into(), Ok(json!({"sid": "s9"}))));
    assert!(a.over() && a.farewell().contains("vabrik --chat s9"), "{}", a.farewell());
    // (an answer that never comes holds nobody for long)
    let (mut b, _rx) = app(vec![]);
    key(&mut b, "Build a shop\n");
    b.done = true;
    assert!(!b.over());
    b.ends = Some(Instant::now() - Duration::from_secs(4));
    assert!(b.over());
}
#[test]
fn auto_plus_is_never_a_key_away() {
    let (mut a, rx) = app(vec![]);
    let turn = |a: &mut App| a.hear(Msg::In(Event::Key(Key::Tab, Mods { shift: true, ..Default::default() })));
    let mut l = vec![];
    for _ in 0..8 {
        turn(&mut a);
        l.push(a.free());
    }
    assert!(l.iter().any(|x| x == "auto") && l.iter().any(|x| x == "manual") && !l.iter().any(|x| x == "auto+"), "{:?}", l);
    a.set_mode("auto+");
    assert!(a.free() != "auto+" && seen(&mut a).contains("Type yes and press Enter"));
    key(&mut a, "yes\n");
    assert!(a.free() == "auto+" && rx.try_iter().all(|x| x.0 != "chat_new"));
}

#[test]
fn a_dollar_offers_the_skills() {
    let (mut a, rx) = app(vec![]);
    open(&mut a, "s1", json!([]));
    assert!(rx.try_iter().any(|(op, q)| op == "names" && q["sign"] == json!("$")));
    let l = json!({"list": [{"t": "house-letters", "say": "How letters are written here"}, {"t": "Letters", "say": "Plain letters"}, {"t": "maps", "say": "Draws maps"}]});
    a.hear(Msg::Ans("skills".into(), Ok(l)));
    key(&mut a, "Use $let");
    let t = seen(&mut a);
    assert!(t.contains("$Letters") && t.contains("$house-letters") && t.contains("Plain letters") && !t.contains("$maps"), "{}", t);
    a.hear(Msg::In(Event::Key(Key::Tab, Mods::default())));
    assert_eq!(a.edit.text, "Use $Letters ");
    // money and the names of a terminal command are no skills
    a.edit.set("");
    key(&mut a, "It costs $5");
    assert!(a.offer.is_none());
    a.edit.set("");
    key(&mut a, "!echo $ma");
    assert!(a.offer.is_none());
}

#[test]
fn a_question_in_the_list_shows_its_answers_and_a_picture_says_where_it_is() {
    let c = card("own-ask-1", "s2", json!({"tool": "ask_owner", "what": "Which one?", "input": {"question": "Which one?", "several": false, "choices": [{"label": "SQLite", "note": "one file"}, {"label": "Postgres", "note": ""}]}}));
    let (mut a, rx) = app(vec![c]);
    a.go(Tab::You);
    let t = seen(&mut a);
    assert!(t.contains("1 SQLite") && t.contains("2 Postgres") && t.contains("d you decide"), "{}", t);
    earlier(&mut a);
    key(&mut a, "1");
    assert_eq!(answers(&rx)[0]["a"]["picks"], json!([0]));
    open(&mut a, "s2", json!([]));
    for e in [json!({"t": "tool_start", "id": "t1", "name": "read", "args": {"path": "blue.png"}}), json!({"t": "tool_end", "id": "t1", "name": "read", "text": "[image]", "isError": false}), json!({"t": "tool_pics", "id": "t1", "pics": [{"id": "x1", "w": 640, "h": 400}]})] {
        let mut e = e;
        e["sid"] = json!("s2");
        a.hear(Msg::Ev(json!({"ev": "tx", "e": e})));
    }
    a.all_open = true;
    let t = seen(&mut a);
    assert!(t.contains("1 picture (640 × 400)") && !t.contains("[image]"), "{}", t);
}

/// a new chat of a project begins with the mode its owner chose for the project, and the line below the box says that one
#[test]
fn a_new_chat_of_a_project_shows_the_projects_mode() {
    let (mut a, _rx) = app(vec![]);
    let was = a.free();
    let own = |a: &mut App, w: &str| a.hear(Msg::Ans("projects".into(), Ok(json!({"list": [{"id": "p1", "name": "Shop", "folder": "shop", "architect": "Opus 5.6", "begins": w}]}))));
    own(&mut a, "auto+");
    assert_eq!(a.free(), was, "no project is chosen");
    a.pid = Some("p1".into());
    assert_eq!(a.free(), "auto+");
    own(&mut a, "");
    assert_eq!(a.free(), was);
    // what is chosen for this chat goes before it
    own(&mut a, "auto+");
    a.fresh.free = "manual".into();
    assert_eq!(a.free(), "manual");
}
