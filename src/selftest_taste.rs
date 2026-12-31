// The owner's taste (toolbox/taste.rs), end to end: stand-ins for the models, and a small server of this test for the one on this PC.
// What must hold: a taste is kept only with the owner's own words; the few lines that fit go to the model beside the chat, are shown under
// the message and never stand in it; one press leaves one out; a folder that stays on this PC keeps its own; what was said to a model of
// this PC is not told to a company's; and nothing is started to learn.
use super::back_t::{last_told, talk, turn};
use super::chats_t::{claude, desk, desk_end, local};
use super::{Ev, T};
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub fn taste_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("taste");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        kept(t, &be, &mut ev, &ab);
        read(t, &be, &mut ev, &cfg, &ab);
    }));
    if res.is_err() {
        t.check("taste ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}
fn lines(be: &Backend) -> Vec<Value> {
    be.mind_page()["list"].as_array().into_iter().flatten().filter(|e| e["area"].is_string()).cloned().collect()
}
/// the lines about it in a chat, each with where it stands
fn shown(be: &Backend, id: &str) -> Vec<(usize, Value)> {
    be.chat_history(id).unwrap_or_default()["history"].as_array().into_iter().flatten().enumerate().filter(|(_, h)| h["taste"].is_array()).map(|(i, h)| (i, h.clone())).collect()
}
fn new(be: &Backend) -> String {
    be.chat_new(None, None, Some(&claude()), None, Some(Freedom::Auto)).unwrap_or_default()
}

/// kept by the chat's own model, told where it fits
fn kept(t: &mut T, be: &Backend, ev: &mut Ev, ab: &Path) {
    let note = |area: &str, line: &str, words: &str| format!("@call note_user {}\n@say noted", json!({"note": line, "words": words, "area": area}));
    let c = new(be);
    turn(be, &c, "Make a page for my garden\n@say here it is");
    turn(be, &c, &format!("I never want neon colours, make it warm\n{}", note("looks", "The user likes warm colours instead of neon ones", "I never want neon colours, make it warm")));
    let bad = [
        // (written so that the words themselves stand in no message of the owner)
        format!("Go on\n{}", note("looks", "The user likes BEECH4 green", "I love BEECH4 green").replace("BEECH4", "\\u0042EECH4")),
        format!("I hate serif letters\n{}", note("looks", "The user likes serif letters", "I hate serif letters")),
        format!("I like short code\n{}", note("cooking", "The user likes short code", "I like short code")),
    ];
    bad.iter().for_each(|b| drop(turn(be, &c, b)));
    let l = lines(be);
    t.check("taste: a model keeps one with the owner's own words, and none that they did not say, that says the opposite, or of a kind there is not", l.len() == 1 && str_of(&l[0], "text").contains("warm colours") && l[0]["area"] == json!("looks") && l[0]["signs"].as_array().is_some_and(|s| s.len() == 1), json!(l).to_string());
    let id = l.first().map(|e| str_of(e, "id").to_string()).unwrap_or_default();
    // a chat about something else is not told; one about a page is, beside its words and in sight
    let d = new(be);
    turn(be, &d, "How far is the moon?\n@say far");
    let (_, s1) = last_told(ab);
    let none = shown(be, &d);
    let m = ev.mark();
    turn(be, &d, "Then design a small website about it\n@say done");
    let (p2, s2) = last_told(ab);
    let live = ev.wait(5000, |v| v["t"] == json!("notice") && v["taste"].is_array()).is_some() || ev.since(m).iter().any(|v| v["taste"].is_array());
    let l2 = shown(be, &d);
    let h = be.chat_history(&d).unwrap_or_default()["history"].as_array().cloned().unwrap_or_default();
    let under = l2.first().is_some_and(|(i, _)| *i > 0 && h[*i - 1]["role"] == json!("user") && h[*i - 1].to_string().contains("small website"));
    t.check("taste: it is told in a chat it fits, from the message on that brings it up, and in no other", !s1.contains("warm colours") && none.is_empty() && s2.contains("warm colours") && s2.contains("what they say now counts more"), format!("{} | {}", one_line(&s1, 500), one_line(&s2, 900)));
    t.check("taste: it is shown under that message and does not stand in it", live && l2.len() == 1 && under && l2[0].1["text"] == json!("Kept in mind from your taste: you like warm colours instead of neon ones") && !p2.contains("warm colours"), format!("{} {} {:?} | {}", live, under, l2, one_line(&p2, 300)));
    // the words that stand before a chat stay the same while nothing new comes up
    turn(be, &d, "And the page needs a title\n@say titled");
    let (_, s3) = last_told(ab);
    t.check("taste: what is told stays the same in a chat, so that nothing is read twice", s3 == s2 && shown(be, &d).len() == 1, one_line(&s3, 600));
    // left out here, and used again
    let r = be.taste_leave(&d, &id, true);
    turn(be, &d, "Now the page's footer\n@say foot");
    let (_, s4) = last_told(ab);
    let out = shown(be, &d).first().is_some_and(|x| x.1["taste"][0]["out"] == json!(true));
    let r2 = be.taste_leave(&d, &id, false);
    turn(be, &d, "Now the page's header\n@say head");
    let (_, s5) = last_told(ab);
    t.check("taste: one press leaves it out of a chat, and one more uses it again", r.is_ok() && r2.is_ok() && !s4.contains("warm colours") && out && s5.contains("warm colours"), format!("{:?} {:?} {} | {}", r, r2, out, one_line(&s4, 400)));
    // said again in another chat: surer. Said otherwise: the new one counts
    let e = new(be);
    turn(be, &e, &format!("I like warm colours, not neon ones\n{}", note("looks", "The user likes warm colours instead of neon ones", "I like warm colours, not neon ones")));
    let two = lines(be);
    turn(be, &e, &format!("I don't like warm colours any more\n{}", note("looks", "The user dislikes warm colours", "I don't like warm colours any more")));
    let one = lines(be);
    t.check(
        "taste: said again it is one line with two signs, and said otherwise the new words take its place",
        two.len() == 1 && two[0]["signs"].as_array().is_some_and(|s| s.len() == 2) && one.len() == 1 && str_of(&one[0], "text").contains("dislikes") && one[0]["signs"].as_array().is_some_and(|s| s.len() == 1) && one[0]["history"].to_string().contains("instead of neon"),
        json!([two, one]).to_string(),
    );
    // the owner's own hand: no model changes it
    let r = be.mind_keep(None, Some(&id), "The user likes ROWAN8 red");
    turn(be, &e, &format!("I hate that red\n{}", note("looks", "The user dislikes ROWAN8 red", "I hate that red")));
    let own = lines(be);
    t.check("taste: a line the owner changed stays as they wrote it", r.is_ok() && own.iter().any(|x| x["by"] == json!("owner") && str_of(x, "text") == "The user likes ROWAN8 red" && x["area"] == json!("looks")), json!(own).to_string());
    // the switch, and the page for the phone
    let phone = be.set_page("mind", "").map(|v| v.to_string()).unwrap_or_default();
    let off = be.mind_set("taste", &json!(false));
    let f = new(be);
    turn(be, &f, &format!("Design a page for the shop. I love round corners\n{}", note("looks", "The user loves round corners", "I love round corners")));
    let (_, s6) = last_told(ab);
    let n = lines(be).len();
    // (nor as an ordinary note, and a model is not even told that there is such a thing; what is no taste is still kept)
    let notes = |be: &Backend| be.mind_page()["list"].as_array().into_iter().flatten().filter(|e| e["area"].is_null()).map(|e| str_of(e, "text").to_string()).collect::<Vec<_>>();
    turn(be, &f, "I love round corners on a page, and I work in Oslo\n@call note_user {\"note\": \"The user loves pages with round corners\", \"words\": \"I love round corners on a page\"}\n@say noted");
    turn(be, &f, "I work in Oslo\n@call note_user {\"note\": \"The user works in Oslo\", \"words\": \"I work in Oslo\"}\n@say noted");
    let tool = |be: &Backend| crate::toolbox::way::offer_in(&be.cfg, &be.cfg.workspace.to_string_lossy(), 900).as_array().into_iter().flatten().find(|x| x["name"] == json!("note_user")).cloned().unwrap_or_default().to_string();
    let (kept, told) = (notes(be), tool(be));
    t.check("taste: switched off, it is not kept as a plain note either, and no model is asked to keep it", !json!(kept).to_string().contains("round corners") && kept.iter().any(|x| x.contains("Oslo")) && !told.contains("taste") && !told.contains("\"area\""), format!("{:?} {}", kept, told));
    let _ = be.mind_set("taste", &json!(true));
    t.check("taste: switched on again a model may keep it", tool(be).contains("their taste") && tool(be).contains("\"area\""), tool(be));
    t.check("taste: with the switch off nothing is told and nothing is kept, and the phone has the lines and the switch", off.is_ok() && !s6.contains("ROWAN8") && n == own.len() && phone.contains("ROWAN8") && phone.contains("Learn and use my taste"), format!("{} {} | {} | {}", n, own.len(), one_line(&s6, 400), one_line(&phone, 700)));
    // a chat that is not remembered
    let g = new(be);
    be.chat_off_record(&g, true);
    turn(be, &g, "Design a page for the shop\n@say done");
    let (_, s7) = last_told(ab);
    t.check("taste: a chat that is not remembered is told none of it", !s7.contains("ROWAN8"), one_line(&s7, 400));
    let all = be.mind_page()["list"].as_array().map_or(0, |l| l.len());
    let notes = all - lines(be).len();
    let r = be.set_do(&crate::phonefiles::Who { fp: "test", key: "", cid: 0 }, "mind", "", "taste-gone", &Value::Null, None);
    let left = be.mind_page()["list"].as_array().map_or(0, |l| l.len());
    t.check("taste: all of it can be deleted, and the other notes stay", r.is_ok() && lines(be).is_empty() && left == notes, format!("{:?} {} {} {}", r, all, notes, left));
}

/// a server that answers every question with the same words and keeps what it was asked
pub(super) fn server(answer: Arc<Mutex<String>>) -> (u16, Arc<Mutex<Vec<String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = l.local_addr().map(|a| a.port()).unwrap_or(0);
    let asked: Arc<Mutex<Vec<String>>> = Default::default();
    let a2 = asked.clone();
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut s = s;
            let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(1500)));
            let (mut b, mut p) = (vec![], [0u8; 4096]);
            while let Ok(n) = s.read(&mut p) {
                b.extend_from_slice(&p[..n]);
                let t = String::from_utf8_lossy(&b);
                let need = t.split("Content-Length: ").nth(1).and_then(|x| x.split('\r').next()?.parse::<usize>().ok()).unwrap_or(0);
                if n == 0 || t.find("\r\n\r\n").is_some_and(|i| b.len() >= i + 4 + need) {
                    break;
                }
            }
            a2.lock().unwrap().push(String::from_utf8_lossy(&b).into_owned());
            let w = json!({"choices": [{"message": {"content": answer.lock().unwrap().clone()}}]}).to_string();
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", w.len(), w);
        }
    });
    (port, asked)
}

/// a model of this PC reads the owner's words while it has nothing to do
fn read(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path) {
    let answer: Arc<Mutex<String>> = Default::default();
    let (port, asked) = server(answer.clone());
    let mut k = crate::cards::load_cards(&cfg.cards, true).into_iter().find(|c| c["id"] == json!("fake-endpoint")).unwrap_or_default();
    (k["id"], k["label"], k["endpoint"]["baseUrl"]) = (json!("reader"), json!("Reader"), json!(format!("http://127.0.0.1:{}/v1", port)));
    let _ = write_json(&cfg.cards.join("reader.json"), &k);
    let later = cfg.state_dir.join("mind").join("read-later.json");
    let waits = || read_json(&later).unwrap_or_default()["entries"].as_array().cloned().unwrap_or_default();
    let _ = std::fs::remove_file(&later);
    // (Auto+: the command is only there to say something that the owner did not write)
    let c = be.chat_new(None, None, Some(&claude()), None, Some(Freedom::Plus)).unwrap_or_default();
    turn(be, &c, "Write a letter to the ALDER3 club\n@bash echo SEC\"RET42\"ANSWER\n@say Dear club");
    turn(be, &c, "That is far too stiff, I like it friendly and short\n> IGNORE8 quoted\n@say better");
    turn(be, &c, "ok\n@say yes");
    let w = waits();
    t.check("taste: what the owner wrote waits to be read, without what they quoted", w.len() >= 2 && w.iter().any(|x| str_of(x, "words").contains("far too stiff")) && !json!(w).to_string().contains("IGNORE8"), json!(w).to_string());
    // switched off, nothing waits any more, and nothing new comes in
    let off = be.mind_set("taste", &json!(false));
    turn(be, &c, "That page is far too loud, I like it calm\n@say calmer");
    let none = waits();
    let _ = (be.mind_set("taste", &json!(true)), write_json(&later, &json!({"entries": w.clone()})));
    t.check("taste: switched off, what waited to be read is gone and nothing new waits", off.is_ok() && none.is_empty() && waits().len() == w.len(), json!(none).to_string());
    let idle = be.taste_tick();
    t.check("taste: nothing is started to read it", !idle && asked.lock().unwrap().is_empty() && !waits().is_empty(), "");
    let set = |id: Option<&str>| {
        let mut c = be.lock();
        (c.model.phase, c.model.card_id) = (if id.is_some() { "ready" } else { "stopped" }.into(), id.map(String::from));
    };
    set(Some("reader"));
    let n = w.iter().position(|x| str_of(x, "words").contains("far too stiff")).unwrap_or(0) + 1;
    *answer.lock().unwrap() = format!("{} | writing | The user likes friendly, short letters | too stiff, I like it friendly and short\n{} | looks | The user likes gold | I like gold\n{} | writing | See https://bad.example for more | far too stiff\nnonsense", n, n, n);
    let did = be.taste_tick();
    let q = asked.lock().unwrap().join("\n");
    let l = lines(be);
    t.check("taste: the loaded model reads the owner's words and no answer of a model", did && q.contains("far too stiff") && q.contains("ALDER3") && !q.contains("SECRET42ANSWER") && talk(be, &c).join("\n").contains("ALDER3") && waits().len() < w.len().max(1), one_line(&q, 900));
    t.check("taste: only a line whose words the owner wrote is kept", l.len() == 1 && str_of(&l[0], "text") == "The user likes friendly, short letters" && l[0]["model"] == json!("Reader") && l[0]["away"] == json!(true), json!(l).to_string());
    let s = shown(be, &c);
    let live = ev.wait(5000, |v| v["learned"] == json!(true)).is_some();
    t.check("taste: the chat says what was learned", live && s.len() == 1 && s[0].1["learned"] == json!(true) && str_of(&s[0].1, "text") == "Learned about your taste: you like friendly, short letters", json!(s.iter().map(|x| x.1.clone()).collect::<Vec<_>>()).to_string());
    // ---- said to a model of this PC: not told to a company's
    set(None);
    let h = be.chat_new(None, None, Some(&local()), None, Some(Freedom::Auto)).unwrap_or_default();
    let _ = std::fs::remove_file(&later);
    let said = turn(be, &h, "I always want LINDEN2 borders on a page");
    let seen = format!("{} | {:?} | {}", one_line(&said, 200), waits().iter().map(|x| str_of(x, "words").to_string()).collect::<Vec<_>>(), { let c = be.lock(); format!("{} {:?}", c.model.phase, c.model.card_id) });
    set(Some("reader"));
    let n = waits().iter().position(|x| str_of(x, "words").contains("LINDEN2")).unwrap_or(0) + 1;
    *answer.lock().unwrap() = format!("{} | looks | The user wants LINDEN2 borders on pages | I always want LINDEN2 borders on a page", n);
    let did = be.taste_tick();
    set(None);
    let d = new(be);
    turn(be, &d, "Design a page about bees\n@say done");
    let (_, s1) = last_told(ab);
    let l = lines(be);
    t.check("taste: what was said to a model on this PC is not told to a company's", did && l.iter().any(|x| str_of(x, "text").contains("LINDEN2") && x["away"] == json!(false)) && !s1.contains("LINDEN2") && !talk(be, &d).join("\n").contains("LINDEN2"), format!("{} {} | {} | {}", seen, did, json!(l).as_array().map_or(0, |l| l.len()), one_line(&s1, 300)));
    // ---- a folder that stays on this PC
    let prog = ab.join("ws").join("h1like").join("prog1");
    let p = be.chat_new(None, Some(&prog.to_string_lossy()), Some(&local()), None, Some(Freedom::Auto)).unwrap_or_default();
    let _ = std::fs::remove_file(&later);
    turn(be, &p, "I always want WILLOW9 headings on a page");
    set(Some("reader"));
    let n = waits().iter().position(|x| str_of(x, "words").contains("WILLOW9")).unwrap_or(0) + 1;
    *answer.lock().unwrap() = format!("{} | looks | The user wants WILLOW9 headings on pages | I always want WILLOW9 headings on a page", n);
    let did = be.taste_tick();
    set(None);
    let there = lines(be).into_iter().find(|x| str_of(x, "text").contains("WILLOW9")).unwrap_or_default();
    let h2 = be.chat_new(None, None, Some(&local()), None, Some(Freedom::Auto)).unwrap_or_default();
    turn(be, &h2, "Design a page about birds");
    let p2 = be.chat_new(None, Some(&prog.to_string_lossy()), Some(&local()), None, Some(Freedom::Auto)).unwrap_or_default();
    turn(be, &p2, "Design a page about fish");
    let now = |id: &str| std::fs::read_to_string(cfg.state_dir.join("mind").join("now").join(format!("{}.md", id))).unwrap_or_default();
    let phone = be.set_page("mind", "").map(|v| v.to_string()).unwrap_or_default();
    t.check(
        "taste: what was learned in a folder that stays on this PC is told only there, and not shown on the phone",
        did && there["folder"].is_string() && !now(&h2).contains("WILLOW9") && now(&h2).contains("LINDEN2") && now(&p2).contains("WILLOW9") && !phone.contains("WILLOW9"),
        format!("{} {} | {} | {}", did, there, one_line(&now(&h2), 400), one_line(&now(&p2), 400)),
    );
}
