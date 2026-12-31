// The scout (toolbox/scout.rs), end to end: a stand-in for a company's model asks, and a small server of this test is the model on this PC.
// What must hold: what comes back are lines of the files as they are, and only from files the asking model may read; a model at work is not
// disturbed and none is pushed aside; what was loaded for it alone goes again; a model of this PC has no scout.
use super::back_t::turn;
use super::chats_t::{claude, desk, desk_end, local};
use super::taste_t::server;
use super::T;
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub fn scout_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("scout");
    let (be, _rx, cfg) = desk(&ab, llm, &[]);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let answer: Arc<Mutex<String>> = Default::default();
        let (port, asked) = server(answer.clone());
        // (only the test's own model is there at first)
        let away = ab.join("cards-away");
        let _ = std::fs::create_dir_all(&away);
        let base = crate::cards::load_cards(&cfg.cards, true).into_iter().find(|c| c["id"] == json!("fake-endpoint")).unwrap_or_default();
        for f in ["fake-endpoint.json", "loads.json", "breaks.json"] {
            let _ = std::fs::rename(cfg.cards.join(f), away.join(f));
        }
        let dir = ab.join("shop");
        let _ = std::fs::create_dir_all(dir.join("src"));
        for i in 0..14 {
            let _ = std::fs::write(dir.join("src").join(format!("part{}.rs", i)), format!("// part {}\nfn part{}() {{}}\n", i, i));
        }
        let price = "// what a basket costs\nconst TAX: f32 = 0.2;\nfn price_of_basket(items: &[Item]) -> f32 {\n    let sum = items.iter().map(|i| i.price).sum::<f32>(); // CEDAR5\n    sum * (1.0 + TAX)\n}\n";
        let _ = std::fs::write(dir.join("src").join("basket.rs"), price);
        let _ = std::fs::write(dir.join(".env"), "PRICE_BASKET_KEY=MAPLE6\n");
        let q = json!({"question": "Where is the price of a basket worked out?"});
        let ask = |c: &str| {
            turn(&be, c, &format!("Look\n@call scout {}\n@say looked", q));
            be.chat_history(c).unwrap_or_default()["history"].as_array().into_iter().flatten().rev().take(3).map(|h| h.to_string()).collect::<Vec<_>>().join("\n")
        };
        let new = |m: &Value| be.chat_new(None, Some(&dir.to_string_lossy()), Some(m), None, Some(Freedom::Auto)).unwrap_or_default();
        *answer.lock().unwrap() = "src/basket.rs | 2-6 | the price with the tax BIRCH3\nsrc/basket.rs | 900-950 | not there\nsrc/secret.rs | 1-9 | no such file\n.env | 1-1 | a key".into();
        // ---- nobody switched it on: it is not there, whatever else is
        let c = new(&claude());
        let r = ask(&c);
        let off = !crate::policies::defaults()["tools"]["scout"].as_bool().unwrap_or(true) && !r.contains("CEDAR5");
        let on = be.app_policy_set("tools", &json!({"scout": true}));
        t.check("scout: it is off until a person switches it on", off && on.is_ok(), one_line(&r, 500));
        // ---- no model on this PC: there is nobody to send
        let c = new(&claude());
        let r0 = ask(&c);
        t.check("scout: without a model on this PC there is none", !r0.contains("CEDAR5") && asked.lock().unwrap().is_empty(), one_line(&r0, 500));
        // ---- it is loaded and has nothing to do
        let mut k = base.clone();
        (k["id"], k["label"], k["endpoint"]["baseUrl"]) = (json!("reader"), json!("Reader"), json!(format!("http://127.0.0.1:{}/v1", port)));
        let _ = write_json(&cfg.cards.join("reader.json"), &k);
        let set = |id: Option<&str>| {
            let mut c = be.lock();
            (c.model.phase, c.model.card_id) = (if id.is_some() { "ready" } else { "stopped" }.into(), id.map(String::from));
        };
        set(Some("reader"));
        let c = new(&claude());
        let r = ask(&c);
        let told = asked.lock().unwrap().join("\n");
        t.check("scout: the lines come out of the file itself, with their numbers", r.contains("CEDAR5") && r.contains("2 const TAX") && r.contains("basket.rs:2-6") && r.contains("Reader looked through"), one_line(&r, 900));
        t.check("scout: a place that is not there, or was not shown to it, is left out", !r.contains("900") && !r.contains("secret.rs") && !r.contains("MAPLE6"), one_line(&r, 900));
        t.check("scout: it reads numbered lines with the question at the end, and nothing that is closed to the asking model", told.contains("=== FILE src") && told.contains("4     let sum") && told.contains("QUESTION: Where is the price") && !told.contains("MAPLE6"), one_line(&told, 900));
        t.check("scout: the model is free again after it", be.sched.m.lock().unwrap().leases.values().all(|n| *n == 0), "");
        // ---- it is at work for somebody else
        let n = asked.lock().unwrap().len();
        be.sched.m.lock().unwrap().leases.insert("reader".into(), 1);
        let r2 = ask(&c);
        be.sched.m.lock().unwrap().leases.clear();
        t.check("scout: a model at work is left alone, and the other one looks by itself", r2.contains("cannot look now") && asked.lock().unwrap().len() == n, one_line(&r2, 500));
        // ---- another model has the card
        set(Some("someone-else"));
        let r3 = ask(&c);
        let still = be.lock().model.card_id.clone();
        t.check("scout: no model loses its place for it", r3.contains("cannot look now") && still.as_deref() == Some("someone-else") && asked.lock().unwrap().len() == n, one_line(&r3, 500));
        // ---- a model of this PC reads by itself
        set(None);
        let l = new(&local());
        let r4 = ask(&l);
        t.check("scout: a model of this PC has none", !r4.contains("CEDAR5") && asked.lock().unwrap().len() == n, one_line(&r4, 500));
        // ---- nothing is loaded: one is, for this alone, and goes again
        let _ = std::fs::remove_file(cfg.cards.join("reader.json"));
        let _ = std::fs::rename(away.join("loads.json"), cfg.cards.join("loads.json"));
        let c = new(&claude());
        let r5 = ask(&c);
        let there = { let c = be.lock(); (c.model.phase.clone(), c.model.card_id.clone()) };
        be.scout_tick();
        let stays = be.lock().running();
        std::thread::sleep(std::time::Duration::from_millis(1800));
        be.scout_tick();
        let gone = super::wait_until(15_000, || { let c = be.lock(); !c.running() && c.model.pid.is_none() });
        t.check("scout: with nothing loaded a model is loaded for it and goes again when nobody used it", there.0 == "ready" && there.1.as_deref() == Some("loads") && stays && gone, format!("{:?} {} {} {}", there, stays, gone, one_line(&r5, 400)));
        // ---- the graphics card is kept for other work
        let _ = std::fs::remove_file(ab.join("qwen-mode.on"));
        let r6 = ask(&c);
        t.check("scout: with model mode off nothing is loaded", r6.contains("cannot look now") && !be.lock().running(), one_line(&r6, 500));
    }));
    if res.is_err() {
        t.check("scout ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}
