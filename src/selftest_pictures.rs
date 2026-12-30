// Models that make pictures (pictures.rs, extensions\pictures-rpc.mjs), end to end with a stand-in picture server
// (desk\test\fake-pictures.mjs) and the other stand-in models: load, make, show, stop, take turns on the graphics card, and what
// such a model is never asked to do.
use super::chats_t::{desk, desk_end, flat};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

fn m(id: &str) -> Value {
    json!({"provider": "local", "id": id})
}
pub fn card(cfg: &Config, id: &str, label: &str, port: u16, more: &[&str]) -> Value {
    let args: Vec<String> = std::iter::once(crate::util::desk_dir(&cfg.llm_root).join("test").join("fake-pictures.mjs").to_string_lossy().into_owned()).chain(more.iter().map(|x| x.to_string())).collect();
    json!({"id": id, "label": label, "description": "Makes pictures. For the tests", "kind": crate::pictures::KIND, "server": {"command": cfg.node, "args": args, "port": super::port(port)},
        "api": {"modelId": id, "contextWindow": 4096, "maxTokens": 1, "reasoning": false}, "guard": {"budgetChars": 1000},
        "pictures": {"steps": 4, "cfg": 1.0, "shapes": {"square": [512, 512], "wide": [768, 448], "tall": [448, 768]}}, "measured": {}})
}

/// the same for one that makes videos
pub fn film_card(cfg: &Config, id: &str, label: &str, port: u16) -> Value {
    let mut c = card(cfg, id, label, port, &[]);
    if let Some(o) = c.as_object_mut() {
        o.remove("pictures");
    }
    c["description"] = json!("Makes videos with sound. For the tests");
    c["server"]["model"] = json!("models/clips/a.gguf");
    c["server"]["parts"] = json!({"text": "models/clips/t.gguf", "vae": "models/clips/v.safetensors", "audio": "models/clips/s.safetensors", "upscaler": "models/clips/u.safetensors"});
    c["video"] = json!({"family": "ltx-2.5", "fps": 24, "seconds": 5, "most": 10});
    c["measured"] = json!({"film_s": 140.0});
    c
}

pub fn pictures_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("pictures");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let _ = write_json(&cfg.cards.join("painter.json"), &card(&cfg, "painter", "Painter", 8135, &[]));
    let _ = write_json(&cfg.cards.join("no-painter.json"), &card(&cfg, "no-painter", "Broken painter", 8136, &["--broken"]));
    let _ = write_json(&cfg.cards.join("filmer.json"), &film_card(&cfg, "filmer", "Filmer", 8137));
    // (two that were set up by the engine's own recipes: extensions\recipes.mjs)
    let mut wan = film_card(&cfg, "wan", "Wan", 8138);
    wan["server"]["parts"] = json!({"text_path": "models/clips/t.gguf", "vae_path": "models/clips/v.safetensors"});
    wan["video"] = json!({"recipe": "wan2-2-ti2v-5b-txt2video", "fps": 16, "seconds": 2, "most": 5, "shapes": {"wide": [832, 480], "tall": [480, 832], "square": [640, 640]}, "words": true, "first": false});
    let _ = write_json(&cfg.cards.join("wan.json"), &wan);
    let mut krea = card(&cfg, "krea", "Krea", 8139, &[]);
    krea["server"]["model"] = json!("models/clips/k.gguf");
    krea["server"]["parts"] = json!({"text_path": "models/clips/t.gguf", "vae_path": "models/clips/v.safetensors"});
    krea["pictures"]["recipe"] = json!("krea2-turbo-txt2img");
    let _ = write_json(&cfg.cards.join("krea.json"), &krea);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        run(t, &be, &mut ev, &cfg, &ab);
        clips(t, &be, &mut ev, &cfg, &ab);
        recipes(t, &be, &cfg, &ab);
    }));
    if res.is_err() {
        t.check("pictures end-to-end ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path) {
    let rest = |sid: &str, n: usize| wait_until(40000, || be.chat_history(sid).is_ok_and(|h| flat(&h).len() >= n && h["streaming"] == json!(false)) && be.chat_view(sid).is_ok_and(|v| v["waiting"].is_null()));
    let made = |sid: &str| -> Vec<Value> { be.chat_history(sid).unwrap_or_default()["history"].as_array().into_iter().flatten().flat_map(|e| e["made"].as_array().cloned().unwrap_or_default()).collect() };
    let state = || be.lock().model.card_id.clone().unwrap_or_default();

    // where it can be chosen
    let cat = be.chat_catalogue();
    let row = |id: &str| cat["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!(id)).cloned().unwrap_or_default();
    let teams = be.catalogue();
    t.check(
        "pictures: such a model stands in the menu of chats, marked, and in no list of a project",
        row("painter")["draws"] == json!(true) && row("painter")["ready"] == json!(true) && row("loads")["draws"].is_null() && !row("loads").is_null() && !teams.iter().any(|x| x["id"] == json!("painter")) && teams.iter().any(|x| x["id"] == json!("loads")),
        format!("{} | {:?}", row("painter"), teams.iter().map(|x| x["id"].clone()).collect::<Vec<_>>()),
    );
    let first = be.chat_first(ab).map(|x| str_of(&x.0, "id").to_string());

    // a picture, from a cold start
    let c = be.chat_new(None, None, Some(&m("painter")), None, None).unwrap_or_default();
    let k = ev.mark();
    let sent = be.chat_send(&c, "A lighthouse at dusk, wide", &[]);
    let there = rest(&c, 2);
    ev.wait(3000, |v| v["sid"] == json!(c) && v["t"] == json!("made"));
    ev.wait(1500, |_| false);
    let l = made(&c);
    let f = l.first().cloned().unwrap_or_default();
    let on_disk = crate::media::picture_size(Path::new(str_of(&f, "path")));
    let inside = Path::new(str_of(&f, "path")).parent().is_some_and(|d| d.ends_with("Chats/pictures"));
    let e: Vec<Value> = ev.since(k).iter().filter(|v| v["sid"] == json!(c)).cloned().collect();
    t.check(
        "pictures: words go in, the server is started, and the picture stands in the chat's folder and as a card with its size",
        sent.is_ok() && there && l.len() == 1 && on_disk == Some((768, 448)) && (f["w"].as_u64(), f["h"].as_u64()) == (Some(768), Some(448)) && f["kind"] == json!("picture") && inside && state() == "painter",
        format!("{:?} {} {} {:?} {} {:?}", sent, there, json!(l), on_disk, state(), flat(&be.chat_history(&c).unwrap_or_default())),
    );
    let last = e.iter().find(|v| v["t"] == json!("made")).map(|v| v["made"].clone()).unwrap_or_default();
    t.check("pictures: the card comes by itself at the end", last.as_array().is_some_and(|l| l.len() == 1), last.to_string());
    let after = be.chat_first(ab).map(|x| str_of(&x.0, "id").to_string());
    t.check("pictures: the next new chat does not begin with it by itself", first.is_ok() && first == after && after != Ok("painter".into()), format!("{:?} {:?}", first, after));

    // a change of the last one, and the same chat after a restart of its child
    let _ = be.chat_send(&c, "the same, but tall", &[]);
    rest(&c, 4);
    let two = made(&c);
    t.check("pictures: \"the same, but tall\" makes the same words in another form", two.len() == 2 && (two[1]["w"].as_u64(), two[1]["h"].as_u64()) == (Some(448), Some(768)) && two[0]["path"] != two[1]["path"], format!("{}", json!(two)));

    // stop
    let k = ev.mark();
    let _ = be.chat_send(&c, "SLOW mountains", &[]);
    let began = ev.wait(20000, |v| v["sid"] == json!(c) && v["t"] == json!("tool_now") && str_of(v, "text").starts_with("step ") && str_of(v, "text").ends_with(" of 4")).is_some();
    t.check("pictures: while one is made the chat says where it stands", began, format!("{:?}", ev.since(k)));
    let at = now_ms();
    let cut = be.session_abort(&c);
    let quiet = wait_until(8000, || be.chat_history(&c).is_ok_and(|h| h["streaming"] == json!(false)));
    let ms = now_ms() - at;
    ev.wait(500, |_| false);
    t.check("pictures: Stop ends it at once and no half picture is left", began && cut.is_ok() && quiet && ms < 4000 && made(&c).len() == 2, format!("{} {:?} {} {} ms, {} since", began, cut, quiet, ms, ev.since(k).len()));

    // what it is not asked to do
    let ws = ab.join("ws").join("shop");
    let _ = std::fs::create_dir_all(&ws);
    let p = be.project_create("Shop", &ws.to_string_lossy(), &m("loads"), None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let lead = be.chat_new(Some(&p), None, Some(&m("painter")), None, None);
    let arch = be.project_create("Shop two", &ws.to_string_lossy(), &m("painter"), None);
    let own = be.chat_new(Some(&p), None, None, None, None).unwrap_or_default();
    let turn = be.chat_set(&own, Some(&m("painter")), None, None);
    let no = |r: Result<String, String>| r.err().is_some_and(|e| e.contains("Painter makes pictures"));
    let (a1, a2, a3) = (no(lead.clone()), no(arch.as_ref().map(|_| String::new()).map_err(|e| e.clone())), no(turn.as_ref().map(|_| String::new()).map_err(|e| e.clone())));
    t.check("pictures: it leads no project and answers in none", !p.is_empty() && !own.is_empty() && a1 && a2 && a3, format!("{:?} {:?} {:?}", lead, arch.err(), turn.err()));
    let txt = ab.join("note.txt");
    let _ = std::fs::write(&txt, "a note");
    let file = crate::attach::take(cfg, &txt, false, &|_| {}).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let refused = be.chat_send(&c, "Draw this", &[file.clone()]);
    t.check("pictures: a file is refused in words, and nothing is lost", !file.is_empty() && refused.as_ref().is_err_and(|e| e.contains("cannot look at a file")), format!("{:?}", refused));

    // one that cannot start
    let b = be.chat_new(None, None, Some(&m("no-painter")), None, None).unwrap_or_default();
    let _ = be.chat_send(&b, "A tree", &[]);
    let failed = wait_until(30000, || be.chat_view(&b).is_ok_and(|v| v["waiting"]["failed"] == json!(true)));
    let why = be.chat_view(&b).map(|v| str_of(&v["waiting"], "why").to_string()).unwrap_or_default();
    t.check("pictures: a server that does not start says so in the chat, and the message is kept", failed && !why.is_empty(), format!("{} {}", failed, why));

    // turns on the graphics card, and another model in the same chat
    let _ = be.chat_set(&c, Some(&m("loads")), None, None);
    let n = flat(&be.chat_history(&c).unwrap_or_default()).len();
    let _ = be.chat_send(&c, "What did I ask for first?", &[]);
    rest(&c, n + 2);
    let (l, up) = (flat(&be.chat_history(&c).unwrap_or_default()), state());
    let gone = crate::core::http_status(&format!("http://127.0.0.1:{}/", super::port(8135)), 1000).is_none();
    t.check("pictures: a model that answers in words takes over in the same chat; the picture server has ended by then", up == "loads" && gone && l.last().is_some_and(|x| x.starts_with("A ") && !x.contains("pictures\\")), format!("{} {} {:?}", up, gone, l));
    let _ = be.chat_set(&c, Some(&m("painter")), None, None);
    let _ = be.chat_send(&c, "A red boat", &[]);
    let back = wait_until(40000, || made(&c).len() == 3) && state() == "painter";
    t.check("pictures: ... and back again", back, format!("{} {} {:?}", state(), json!(made(&c)), flat(&be.chat_history(&c).unwrap_or_default())));
}

/// one that makes videos: the same way, with a clip and its still picture as what comes back
/// models that go by one of the engine's own recipes: the same chat, and the recipe's script with the model's own files
fn recipes(t: &mut T, be: &Backend, cfg: &Config, ab: &Path) {
    let made = |sid: &str| -> Vec<Value> { be.chat_history(sid).unwrap_or_default()["history"].as_array().into_iter().flatten().flat_map(|e| e["made"].as_array().cloned().unwrap_or_default()).collect() };
    let said = |sid: &str| flat(&be.chat_history(sid).unwrap_or_default()).last().cloned().unwrap_or_default();
    let c = be.chat_new(None, None, Some(&m("wan")), None, None).unwrap_or_default();
    let sent = be.chat_send(&c, "A kite over a field", &[]);
    let one = wait_until(40000, || made(&c).len() == 1 && said(&c).contains("Your clip"));
    t.check("recipes: a model set up by the engine's own recipe makes a clip in its own size and length", sent.is_ok() && one && said(&c).contains("2 seconds, 832 x 480"), format!("{:?} {} {}", sent, one, said(&c)));
    let pic = ab.join("start.png");
    let _ = crate::selftest::checkin_t::picture(&pic, 640, 360);
    let id = crate::attach::take(cfg, &pic, false, &|_| {}).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let no = be.chat_send(&c, "Begin with this", &[id]).err().unwrap_or_default();
    t.check("recipes: one that goes by words alone takes no picture, and says so", no.contains("words alone"), no);
    let c = be.chat_new(None, None, Some(&m("krea")), None, None).unwrap_or_default();
    let sent = be.chat_send(&c, "A lantern in snow, wide", &[]);
    let one = wait_until(40000, || made(&c).len() == 1 && said(&c).contains("Your picture"));
    let l = made(&c);
    let file = l.first().map(|f| std::fs::read(str_of(f, "path")).unwrap_or_default()).unwrap_or_default();
    let tells = String::from_utf8_lossy(&file).contains("models/");
    t.check("recipes: and one that makes pictures too, with nothing of the script in the file", sent.is_ok() && one && said(&c).contains("768 x 448") && file.len() > 100 && !tells, format!("{:?} {} {} {} {}", sent, one, said(&c), file.len(), tells));
}

fn clips(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path) {
    let rest = |sid: &str, n: usize| wait_until(40000, || be.chat_history(sid).is_ok_and(|h| flat(&h).len() >= n && h["streaming"] == json!(false)) && be.chat_view(sid).is_ok_and(|v| v["waiting"].is_null()));
    let made = |sid: &str| -> Vec<Value> { be.chat_history(sid).unwrap_or_default()["history"].as_array().into_iter().flatten().flat_map(|e| e["made"].as_array().cloned().unwrap_or_default()).collect() };
    let cat = be.chat_catalogue();
    let row = |id: &str| cat["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!(id)).cloned().unwrap_or_default();
    t.check("films: a model that makes videos stands in the menu of chats, marked as such", row("filmer")["draws"] == json!(true) && row("filmer")["films"] == json!(true) && row("painter")["films"].is_null(), format!("{} {}", row("filmer"), row("painter")));

    let c = be.chat_new(None, None, Some(&m("filmer")), None, None).unwrap_or_default();
    let sent = be.chat_send(&c, "A red boat rocks on a lake, 3 seconds", &[]);
    let there = rest(&c, 2);
    let first = ev.wait(3000, |v| v["sid"] == json!(c) && v["t"] == json!("made")).unwrap_or_default();
    let more = ev.wait(20000, |v| v["sid"] == json!(c) && v["t"] == json!("made_more")).unwrap_or_default();
    t.check("films: the card comes at once, and its still after it", first["made"][0]["id"].is_string() && more["made"][0]["id"] == first["made"][0]["id"] && more["made"][0]["w"] == json!(320), format!("{} {}", first, more));
    let l = made(&c);
    let f = l.first().cloned().unwrap_or_default();
    let inside = Path::new(str_of(&f, "path")).parent().is_some_and(|d| d.ends_with("Chats/videos"));
    let still = crate::media::picture_size(Path::new(str_of(&f, "still")));
    t.check(
        "films: words go in, and the clip stands in the chat's folder and as a card with its still, its size and its length",
        sent.is_ok() && there && l.len() == 1 && f["kind"] == json!("video") && inside && (f["w"].as_u64(), f["h"].as_u64()) == (Some(320), Some(192)) && still == Some((320, 192)) && f["secs"].as_f64().is_some_and(|s| (0.8..1.4).contains(&s)),
        format!("{:?} {} {} {:?} {:?}", sent, there, json!(l), still, flat(&be.chat_history(&c).unwrap_or_default())),
    );
    let d = crate::made::for_device(&json!(l));
    t.check("films: a phone is told of the still and the length, and of no place on this PC", d[0]["pic"] == json!(true) && d[0]["secs"].is_number() && d[0]["still"].is_null() && d[0]["path"].is_null(), d.to_string());
    let p = be.phone_pic(&crate::phonefiles::Who { fp: "", key: "", cid: 0 }, &c, &json!({"made": f["id"], "max": 1600}));
    t.check("films: ... and gets the still when it asks for the picture", p.as_ref().is_ok_and(|p| (p["w"].as_u64(), p["h"].as_u64()) == (Some(320), Some(192))), format!("{:?}", p.map(|p| json!([p["w"], p["h"], p["of"]]))));

    // what goes along: one picture, and nothing else
    let pic = ab.join("start.png");
    let _ = crate::selftest::checkin_t::picture(&pic, 640, 360);
    let id = |p: &Path| crate::attach::take(cfg, p, false, &|_| {}).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let (one, note) = (id(&pic), id(&ab.join("note.txt")));
    let no = [vec![note.clone()], vec![one.clone(), note], vec![one.clone(), one.clone()]].iter().map(|l| be.chat_send(&c, "Begin with this", l).err().unwrap_or_default()).collect::<Vec<_>>();
    t.check("films: other files than one picture are refused in words", no.iter().take(2).all(|e| e.contains("can begin a clip with one picture")), format!("{:?}", no));
    rest(&c, 2);
    let n = made(&c).len();
    let sent = be.chat_send(&c, "The boat drifts away", &[one]);
    let two = wait_until(40000, || made(&c).len() == n + 1);
    let said = flat(&be.chat_history(&c).unwrap_or_default());
    t.check("films: a clip begins with the picture that came along, and has its form", sent.is_ok() && two && said.last().is_some_and(|x| x.contains("1280 x 704")) && be.chat_history(&c).unwrap_or_default().to_string().contains("with your picture"), format!("{:?} {} {:?}", sent, two, said));

    let ws = ab.join("ws").join("films");
    let _ = std::fs::create_dir_all(&ws);
    let lead = be.project_create("Films", &ws.to_string_lossy(), &m("filmer"), None);
    t.check("films: it leads no project either, and is told apart from one that makes pictures", lead.as_ref().is_err_and(|e| e.contains("Filmer makes videos.")), format!("{:?}", lead.err()));
}
