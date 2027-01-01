// The show-room: every screen and state of the app with made-up content and no PC, saved as show-<name>.png. What is shown
// goes in as the PC's own messages, so this also proves that the app understands them. `vabrik-phone-sim --show <folder>`.
use super::*;

/// a small coloured picture as the PC sends one
fn png(w: u32, h: u32, warm: bool) -> Value {
    let mut b = vec![];
    {
        let mut e = png::Encoder::new(&mut b, w, h);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        let px: Vec<u8> = (0..h)
            .flat_map(|y| {
                (0..w).flat_map(move |x| {
                    let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
                    let hill = fy > 0.62 + 0.13 * (fx * 7.0).sin() * (1.0 - fx * 0.4);
                    let sun = (fx - 0.72).powi(2) * (w as f32 / h as f32).powi(2) + (fy - 0.3).powi(2) < 0.012;
                    let c = |r: f32, g: f32, b: f32| [(r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8];
                    match (hill, sun, warm) {
                        (true, _, true) => c(0.20 + fy * 0.1, 0.22, 0.25),
                        (true, _, false) => c(0.10, 0.25 + fy * 0.15, 0.22),
                        (_, true, _) => c(1.0, 0.93, 0.76),
                        (_, _, true) => c(0.93 - fy * 0.2, 0.55 + fy * 0.25, 0.42 + fy * 0.1),
                        _ => c(0.35 + fy * 0.3, 0.6 + fy * 0.2, 0.75),
                    }
                })
            })
            .collect();
        let mut wr = e.write_header().unwrap();
        wr.write_image_data(&px).unwrap();
    }
    json!({"w": w, "h": h, "at": 0, "of": b.len(), "png": base64(&b)})
}
fn base64(b: &[u8]) -> String {
    const L: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3)
        .flat_map(|c| {
            let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            (0..4).map(move |i| if i > c.len() { '=' } else { L[(n >> (18 - 6 * i)) as usize & 63] as char })
        })
        .collect()
}

fn catalog() -> Value {
    let five = json!(["low", "medium", "high", "xhigh", "max"]);
    let m = |p: &str, id: &str, label: &str, group: &str, levels: Value, ready: bool, note: &str, say: &str| json!({"provider": p, "id": id, "label": label, "group": group, "levels": levels, "def": "high", "ready": ready, "note": note, "say": say});
    json!({"list": [
        m("claude", "opus", "Claude Opus 5.6", "Claude", five.clone(), true, "", "the best for hard work"),
        m("claude", "sonnet", "Claude Sonnet 5.6", "Claude", five, true, "", "quick, for everyday work"),
        m("claude", "haiku", "Claude Haiku 5.5", "Claude", json!([]), true, "", "the quickest, for small things"),
        m("gemini", "neon", "Gemini 4 Neon", "Gemini", json!(["low", "high"]), false, "signed out", ""),
        m("local", "qwen", "Qwen4 35B", "On this PC", json!(["off", "low", "medium", "high"]), true, "ready", "nothing leaves your PC"),
        m("local", "nemo", "NemoChonk 80B", "On this PC", json!(["off", "high"]), true, "loads in about 40 s", "slower, for long thinking"),
    ], "last": {"provider": "claude", "id": "opus", "thinking": "xhigh"},
    "choose": {"provider": "vabrik", "id": "choose", "label": "Vabrik chooses", "group": "", "levels": [], "ready": true, "say": "A model and an effort that fit your first message"}})
}
fn sessions() -> Value {
    let t = now_ms();
    json!({"list": [
        {"id": "s-1", "title": "Holiday photo page", "updated": t - 40_000, "status": "working", "run": {"label": "Claude Opus 5.6", "state": "work"}, "last": "", "projectName": "Family site", "project": "p-1", "subagents": "Qwen4 35B"},
        {"id": "s-2", "title": "Which bread for a sourdough beginner?", "updated": t - 780_000, "run": null, "unread": {"kind": "done"}, "last": "Start with a plain white loaf: it forgives the most mistakes."},
        {"id": "s-3", "title": "Move the old invoices into one folder and name them by date", "updated": t - 9_000_000, "status": "working", "paused": "Paused", "run": null, "last": "214 files moved, 3 had no date in them. They are in \"to check\".", "projectName": "Paperwork", "project": "p-2"},
        {"id": "s-4", "title": "Garden plan", "updated": t - 100_000_000, "run": null, "last": "The beans go where the tomatoes were last year."},
        {"id": "s-5", "title": "Read the letter from the insurance", "updated": t - 300_000_000, "run": null, "unread": {"kind": "failed", "text": "the model was not loaded"}, "last": ""},
    ]})
}
fn projects() -> Value {
    json!({"list": [
        {"id": "p-1", "name": "Family site", "folder": "D:\\Projects\\family-site", "openTasks": 4, "pages": 3, "newPages": 1, "work": 2, "model": "Claude Opus 5.6", "working": true, "cards": 0, "escalations": 0, "architect": "Claude Opus 5.6"},
        {"id": "p-2", "name": "Paperwork", "folder": "D:\\Projects\\paperwork", "paused": "Paused since 09:46.", "openTasks": 0, "pages": 0, "newPages": 0, "work": 0, "model": "Qwen4 35B", "working": false, "cards": 0, "escalations": 0},
        {"id": "p-3", "name": "A game about bees", "folder": "D:\\Projects\\bees", "openTasks": 1, "pages": 1, "newPages": 0, "work": 0, "model": "Claude Sonnet 5.6", "working": false, "cards": 1, "escalations": 0},
    ], "hidden": 1})
}
/// code in a few languages, in the colours of the look
const CODE: &str = "The timer lives in `Dance.kt` now:\n\n```kotlin\n// one step of the dance\nfun step(n: Int): String {\n    val beat = 60_000 / 128\n    if (n % 4 == 0) return \"jump\"\n    return \"sway \" + beat // ms\n}\n```\n\nBuild it and put it on the phone:\n\n```powershell\n# 34 is what you have\n./gradlew assembleDebug\nadb install -r \"build/Dance.apk\"\n```\n\nThe settings are in `dance.json`:\n\n```json\n{ \"bones\": 206, \"music\": \"spooky\", \"loop\": true }\n```";
const ANSWER: &str = "Here is the page \u{1F389} It shows your twelve photos, and a press on one makes it large.\n\n### What is where\n- **Top**: a title and the date, in your own words\n- **Middle**: the photos, three in a row on a PC and one on a phone\n- **Bottom**: a link to [the map](https://example.com/map)\n\n| Photo | Taken | Size |\n|---|---|---|\n| Beach | 3 Aug | 2.1 MB |\n| Old town, by night | 5 Aug | 3.4 MB |\n\nTo change the title, edit this line in `index.html`:\n\n```html\n<h1>Summer by the sea</h1>\n```\n\n> The photos stay on your PC. Nothing was uploaded.\n\nShall I add the videos too?";
fn talk(more: Value) -> Value {
    let mut v = json!({"sid": "s-1", "title": "Holiday photo page", "seq": 10, "total": 6, "streaming": false, "model": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "thinking": "xhigh",
        "levels": ["low", "medium", "high", "xhigh", "max"], "auto": false, "project": "p-1", "projectName": "Family site", "ctx": {"tokens": 412_000, "window": 1_000_000},
        "history": [
            {"role": "user", "text": "Make me a page with these photos, please.", "files": [{"id": "f1", "name": "beach.jpg", "kind": "picture", "bytes": 2_100_000, "pic": true}, {"id": "f2", "name": "old town.jpg", "kind": "picture", "bytes": 3_400_000, "pic": true}, {"id": "f3", "name": "where we were.pdf", "kind": "pdf", "bytes": 88_000, "pic": false}]},
            {"role": "assistant", "by": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "blocks": [
                {"type": "thinking", "text": "The photos are large, so small copies come first:\n```js\n// 900 dots wide are enough for a page\nfor (const f of photos) {\n  await small(f, { width: 900 });\n}\n```\nThen the page, with `alt` words for each."},
                {"type": "toolCall", "id": "t1", "name": "read", "args": {"path": "D:\\Projects\\family-site\\index.html"}},
                {"type": "toolCall", "id": "t2", "name": "bash", "args": {"command": "node make-small.js photos/*.jpg"}},
                {"type": "toolCall", "id": "t3", "name": "write", "args": {"path": "index.html", "content": "<h1>Summer by the sea</h1>"}},
                {"type": "toolCall", "id": "t4", "name": "publish_page", "args": {"title": "Summer by the sea"}},
            ]},
            {"role": "toolResult", "id": "t1", "name": "read", "text": "<!doctype html>\n<title>Family</title>"},
            {"role": "toolResult", "id": "t2", "name": "bash", "text": "12 pictures made small\n", "isError": false},
            {"role": "toolResult", "id": "t3", "name": "write", "text": "Written."},
            {"role": "toolResult", "id": "t4", "name": "publish_page", "text": "Shown to the owner.", "page": {"id": "g-1", "title": "Summer by the sea", "n": 2, "kind": "html"}},
            {"role": "assistant", "by": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "blocks": [{"type": "text", "text": ANSWER}]},
        ]});
    if let Value::Object(o) = more {
        for (k, x) in o {
            v[k] = x;
        }
    }
    v
}

/// a file by its number alone
fn named(id: &str) -> crate::talk::Att {
    crate::talk::Att { id: id.into(), ..Default::default() }
}
/// a plan as the PC tells it (its phonework.rs, plan_view), with what can be done with it in this state
fn plan(state: &str) -> Value {
    let (step, can): (&str, &[&str]) = match state {
        "planning" => ("pending", &["stop"]),
        "running" => ("running", &["stop"]),
        "plan_ready" => ("pending", &["run", "again"]),
        "done" => ("passed", &["apply", "again"]),
        "stopped" | "interrupted" => ("stopped", &["run", "again"]),
        "failed" => ("failed", &["run", "again"]),
        // ("applied" is a plan that is done, and in the folder)
        _ => ("failed", &["again"]),
    };
    json!({"id": "l-1", "state": state, "say": state.replace('_', " "), "can": can, "text": "Give every photo the day it was taken.", "steps": [
        {"name": "Read the day out of every photo", "about": "Photos without one are listed, not guessed.", "state": if step == "pending" { step } else { "passed" }},
        {"name": "Show it below the photo", "about": "Small and quiet, in the words of the reader's language.", "state": step},
        {"name": "Check it on a phone", "about": "", "state": if step == "passed" { step } else { "pending" }}]})
}

/// one state after the other: its name, and what brings it about
/// the page of the PC's models
fn models(on: bool, busy: Value) -> Value {
    let mut m = json!({"k": "switch", "key": "mode", "t": "Model mode", "say": "On: stops Linux and its containers, so the models get the whole graphics card. Off: starts them again.", "on": on});
    let going = busy.is_string();
    if going {
        m["busy"] = busy;
    }
    let mut l = vec![m];
    if on && !going {
        l.push(json!({"k": "card", "items": [{"k": "line", "t": "Qwen4 35B", "end": "loaded", "say": ""}, {"k": "line", "t": "On the graphics card", "end": "21.4 GB", "say": ""}, {"k": "line", "t": "In memory", "end": "6.0 GB", "say": ""}, {"k": "line", "t": "Speed", "end": "48 tokens a second", "say": ""}, {"k": "do", "key": "stop", "t": "Stop it", "sure": true}]}));
    }
    l.push(json!({"k": "head", "t": "Your models"}));
    for (t, end, say) in [("NemoChonk 80B", "", "For long thinking: slower, and it needs most of the memory."), ("LFM3 1.7B", "for the processor", "Small and quick, for short questions.")] {
        let mut r = json!({"k": "line", "t": t, "end": end, "say": say});
        if on && !going {
            r["act"] = json!({"key": format!("load:{}", t), "t": "Load"});
        }
        l.push(r);
    }
    l.push(json!({"k": "note", "t": "A model loads when you send it a message. If memory is short, the one loaded before is unloaded."}));
    json!({"title": "Models on this PC", "items": l, "live": going})
}
type Scene = (&'static str, fn(&mut PhoneApp));
/// a long chat with the place a dot of the timeline leads to, two thirds up
fn spotted() -> Value {
    let mut h = vec![json!({"role": "user", "text": "Make the lamps of the street game light up one after the other."})];
    for i in 0..60 {
        let mut call = json!({"type": "toolCall", "id": format!("c{}", i), "name": "bash", "args": {"command": if i == 20 { "node --test".to_string() } else { format!("node build.mjs part{}", i) }}});
        if i == 20 {
            call["here"] = json!(true);
        }
        h.push(json!({"role": "assistant", "blocks": [{"type": "text", "text": format!("Part {}: the lamps of this street get their colour, and the light falls on the wet stones.", i)}, {"type": "toolCall", "id": format!("r{}", i), "name": "read", "args": {"path": "src/lamps.js"}}, call]}));
        h.push(json!({"role": "toolResult", "id": format!("r{}", i), "text": "const LAMPS = 9;"}));
        h.push(json!({"role": "toolResult", "id": format!("c{}", i), "isError": i == 20, "text": if i == 20 { "not ok 3 - every lamp lights up\n  3 of 9 lamps stay dark" } else { "done" }}));
    }
    talk(json!({"history": h, "total": 181}))
}
/// the first page of the settings, as phoneset.rs on the PC describes it. `all`: "Show all options" is on
fn settings(all: bool) -> Value {
    let go = |page: &str, t: &str, end: &str, ic: &str| json!({"k": "go", "page": page, "t": t, "end": end, "ic": ic});
    json!({"title": "Settings", "ten": true, "items": [
        {"k": "find", "t": "Find a setting", "items": [
            {"t": "How full your plans are", "say": "Accounts", "w": "usage limit week tokens", "page": "accounts"}, {"t": "Size", "say": "At the PC: Look", "w": "zoom", "page": ""},
            {"t": "This chat holds at most", "say": "In a chat, its context panel", "w": "context tokens limit", "page": ""}, {"t": "Dark or light", "say": "Look", "w": "theme", "page": "look"},
            {"t": "Tools for every model", "say": "Permissions", "w": "toolbox documents", "page": "permissions"}]},
        go("accounts", "Accounts", "Claude, Codex", "person"), go("models", "Models on this PC", "Qwen4 35B", "chip"), {"k": "gap"},
        go("chats", "Chats", "", "chat"), go("permissions", "Permissions", "Auto", "lock"), go("mind", "About you", "", "edit"), go("voice", "Voice at the PC", "off", "speaker"),
        {"k": "own", "page": "look", "t": "Look", "ic": "look"}, {"k": "gap"},
        go("pcs", "Phone and PCs", "", "phone"), go("addons", "Add-ons", "2 on", "link"), go("updates", "Updates and help", "", "refresh"), {"k": "gap"},
        {"k": "switch", "key": "all", "t": "Show all options", "say": if all { "On: every page shows all it has." } else { "Off: what is rarely needed stands behind \"More options\"." }, "on": all}, {"k": "gap"},
        go("more", "More", "", "more")]})
}
const SCENES: &[Scene] = &[
    ("home", |a| {
        a.go_root(Screen::Home);
        a.answer_as("projects", projects());
        a.answer_as("sessions:", sessions());
        a.answer_as("needs", json!({"cards": [], "escalations": []}));
        a.answer_as("catalog", catalog());
    }),
    ("typed", |a| {
        a.set_where(Some("p-1".into()));
        a.drafts.insert("pid:p-1".into(), "Put the newest photos first, and give every photo the day it was taken as a small line below it.\n\nThe title should be larger.".into());
    }),
    ("model", |a| {
        a.drafts.clear();
        a.set_where(None);
        a.open_sheet(Sheet::Model(None));
    }),
    ("free", |a| a.open_sheet(Sheet::Free)),
    ("plus", |a| a.open_sheet(Sheet::Plus)),
    ("where", |a| a.open_sheet(Sheet::Where)),
    ("new-project", |a| {
        a.team_aim = Some(1);
        a.open_sheet(Sheet::NewProject);
        a.field = "Photo quiz".into();
    }),
    ("menu", |a| {
        a.sheet = None;
        a.drawer = true;
    }),
    ("empty", |a| {
        a.drawer = false;
        a.answer_as("projects", json!({"list": []}));
        a.answer_as("sessions:", json!({"list": []}));
    }),
    ("chat-start", |a| {
        a.answer_as("projects", projects());
        a.answer_as("sessions:", sessions());
        a.go(Screen::Session("s-1".into()));
        a.answer_as("transcript:s-1", talk(json!({})));
        for (f, warm) in [("f1", true), ("f2", false)] {
            a.pic("sid:s-1", f, pics::SMALL);
            a.answer_as(&format!("pic:sid:s-1|{}|320", f), png(320, 240, warm));
        }
        a.at_top = true;
    }),
    ("chat-files", |a| {
        let f = |id: &str, name: &str, bytes: u64| json!({"id": id, "name": name, "kind": "other", "bytes": bytes});
        let made = json!([f("m1", "SkeletonDance-debug.apk", 17_310), f("m2", "Holiday film, the whole summer with everybody in it.mp4", 214_000_000), f("m3", "Photo page.zip", 61_400_000), f("m4", "Summer by the sea.pdf", 2_300_000)]);
        a.answer_as("transcript:s-1", talk(json!({"history": [
            {"role": "user", "text": "Make an app of this, please, and a film.", "files": [f("f7", "What I want.pdf", 88_000)]},
            {"role": "assistant", "by": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "blocks": [{"type": "text", "text": "The app is ready, and so is the film. Both are in the folder of this project."}], "made": made},
        ]})));
        a.saves.show(&saves::key("s-1", true, &named("m1")), Some(saves::Save::Here));
        a.saves.show(&saves::key("s-1", true, &named("m2")), Some(saves::Save::Going { got: 91_000_000, of: 214_000_000, waits: false }));
        a.saves.show(&saves::key("s-1", true, &named("m3")), Some(saves::Save::Going { got: 9_000_000, of: 61_400_000, waits: true }));
        a.at_top = true;
    }),
    ("chat-page-file", |a| {
        let f = |id: &str, name: &str, bytes: u64| json!({"id": id, "name": name, "kind": "other", "bytes": bytes});
        a.answer_as("transcript:s-1", talk(json!({"history": [
            {"role": "user", "text": "Draw the lake first, so that I can look at it."},
            {"role": "assistant", "by": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "blocks": [{"type": "text", "text": "The lake is drawn. Open the first one to see every fish side by side."}], "made": [f("w1", "art-preview.html", 48_000), f("w2", "index.html", 139_000)]},
        ]})));
        a.at_top = true;
    }),
    ("chat-code", |a| {
        a.answer_as("transcript:s-1", talk(json!({"history": [
            {"role": "user", "text": "Make it jump on every fourth beat."},
            {"role": "assistant", "by": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "blocks": [{"type": "text", "text": CODE}]},
        ]})));
        a.at_top = true;
    }),
    ("chat-start again", |a| {
        a.answer_as("transcript:s-1", talk(json!({})));
        a.at_top = true;
    }),
    ("chat-steps", |a| {
        a.open.insert("s-1/1".into());
        a.at_top = true;
    }),
    ("chat-end", |a| {
        a.open.clear();
        a.at_top = false;
        a.to_end = true;
    }),
    ("talk", |a| a.mic_on("sid:s-1", false)),
    ("talk-words", |a| a.mic_done(true)),
    ("talk-lost", |a| a.on_heard("1", Err("not connected".into()))),
    ("talk-aloud", |a| {
        a.speech.ear = None;
        a.read_out("The page is ready. It shows nine photos.");
        a.speech_tick();
    }),
    ("chat-in-menu", |a| {
        a.hush();
        a.drawer = true;
    }),
    ("chat-photo", |a| {
        a.drawer = false;
        a.pic("sid:s-1", "f1", pics::LARGE);
        a.answer_as("pic:sid:s-1|f1|1600", png(1600, 1200, true));
        a.open_sheet(Sheet::Photo("sid:s-1".into(), "f1".into()));
    }),
    ("chat-photo-next", |a| {
        let ids = a.tx.as_ref().map(|t| t.beside("sid:s-1", "f1")).unwrap_or_default();
        for (n, id) in ids.iter().enumerate().skip(1) {
            a.pic("sid:s-1", id, pics::LARGE);
            a.answer_as(&format!("pic:sid:s-1|{}|1600", id), png(1600, 1200, n % 2 == 0));
        }
        a.photo_in_chat("sid:s-1".into(), "f1".into());
        a.near.row.pull(-150.0, 400.0, (true, false));
    }),
    ("chat-photo-near", |a| {
        a.near.row = Default::default();
        let mid = egui::vec2(120.0, 90.0);
        a.near.zoom.by(3.2, mid, 8.0);
    }),
    ("chat-menu", |a| {
        a.pic("sid:s-1", "f1", pics::LARGE);
        a.open_sheet(Sheet::Chat("s-1".into(), "Holiday photo page".into()));
    }),
    ("chat-subagents", |a| {
        a.open_sheet(Sheet::Subagents("s-1".into()));
    }),
    ("chat-working", |a| {
        a.sheet = None;
        a.answer_as("transcript:s-1", talk(json!({"streaming": true})));
        a.hear(11, "user", json!({"text": "Yes, the videos too. One picture for each of them, please.", "files": []}));
        a.hear(12, "toolcall", json!({"id": "t9", "name": "bash", "args": {"command": "node make-stills.js videos/*.mp4"}}));
        a.to_end = true;
    }),
    ("chat-waiting", |a| {
        a.answer_as("transcript:s-1", talk(json!({"seq": 20, "model": {"provider": "local", "id": "nemo", "label": "NemoChonk 80B"}, "thinking": "high", "levels": ["off", "high"], "waiting": {"text": "And one line below each video.", "files": [], "why": "NemoChonk 80B is loading, about 40 s"}})));
        a.to_end = true;
    }),
    ("chat-queue", |a| {
        let l = json!([{"id": "q1", "text": "And one line below each video, please.", "files": [], "at": 1}, {"id": "q2", "text": "", "files": [{"id": "f5", "name": "garden.jpg", "kind": "picture", "bytes": 900_000}], "at": 2}]);
        a.answer_as("transcript:s-1", talk(json!({"seq": 20, "streaming": true, "queue": {"list": l, "how": "in"}})));
        a.to_end = true;
    }),
    ("chat-queue stopped", |a| {
        a.answer_as("transcript:s-1", talk(json!({"seq": 20, "queue": {"list": [{"id": "q1", "text": "And one line below each video, please.", "files": [], "at": 1}], "how": "stop"}})));
        a.to_end = true;
    }),
    ("chat-queue empty", |a| {
        a.hear(21, "queue", json!({"queue": null}));
        a.to_end = true;
    }),
    ("chat-failed", |a| {
        a.answer_as("transcript:s-1", talk(json!({"seq": 21, "waiting": {"text": "And one line below each video.", "files": [], "why": "NemoChonk 80B did not start: not enough memory is free.", "failed": true}})));
        a.to_end = true;
    }),
    ("chat-made-picture", |a| {
        let f = |id: &str, name: &str, w: u32, h: u32| json!([{"id": id, "name": name, "kind": "picture", "bytes": 1_600_000, "w": w, "h": h, "pic": true}]);
        let by = json!({"provider": "local", "id": "z-image", "label": "Z-Image Turbo"});
        a.answer_as("transcript:s-1", talk(json!({"streaming": true, "history": [
            {"role": "user", "text": "A quiet beach in the evening, wide"},
            {"role": "assistant", "by": by, "blocks": [{"type": "toolCall", "id": "c1", "name": "paint", "args": {"words": "A quiet beach in the evening", "size": "1344x768", "pictures": 1}}]},
            {"role": "toolResult", "id": "c1", "name": "paint", "text": "ok"},
            {"role": "assistant", "by": by, "blocks": [{"type": "text", "text": "Here it is."}], "made": f("w1", "A quiet beach in the evening.png", 1344, 768)},
            {"role": "user", "text": "The same, but at night"},
        ]})));
        a.pic("made:s-1", "w1", pics::LARGE);
        a.answer_as("pic:made:s-1|w1|1600", png(1344, 768, true));
        for e in [json!({"t": "toolcall", "sid": "s-1", "seq": 11, "id": "c2", "name": "paint", "args": {"words": "x", "pictures": 1}}), json!({"t": "tool_now", "sid": "s-1", "id": "c2", "text": "step 3 of 8"})] {
            a.on_event(json!({"ev": "tx", "e": e}));
        }
        a.at_top = true;
    }),
    ("chat-made-clip", |a| {
        let by = json!({"provider": "local", "id": "ltx", "label": "LTX-2.5"});
        a.sheet = None;
        a.answer_as("transcript:s-1", talk(json!({"seq": 30, "streaming": true, "history": [
            {"role": "user", "text": "A red boat rocks on a calm lake, mountains behind it. Water laps against the wood"},
            {"role": "assistant", "by": by, "blocks": [{"type": "toolCall", "id": "f1", "name": "film", "args": {"words": "A red boat", "size": "1280x704", "seconds": 5, "clips": 1}}]},
            {"role": "toolResult", "id": "f1", "name": "film", "text": "ok"},
            {"role": "assistant", "by": by, "blocks": [{"type": "text", "text": "Your clip, 5 seconds, 1280 x 704."}], "made": [{"id": "v1", "name": "A red boat rocks on a calm lake.webm", "kind": "video", "bytes": 10_500_000, "w": 1280, "h": 704, "secs": 5.04, "pic": true}]},
            {"role": "user", "text": "The same, but at night"},
        ]})));
        a.pic("made:s-1", "v1", pics::LARGE);
        a.answer_as("pic:made:s-1|v1|1600", png(1280, 704, true));
        for e in [json!({"t": "toolcall", "sid": "s-1", "seq": 31, "id": "f2", "name": "film", "args": {"words": "x", "clips": 1}}), json!({"t": "tool_now", "sid": "s-1", "id": "f2", "text": "step 3 of 8, about 2 min in all"})] {
            a.on_event(json!({"ev": "tx", "e": e}));
        }
        a.at_top = true;
    }),
    ("chat-made-large", |a| a.open_sheet(Sheet::Photo("made:s-1".into(), "w1".into()))),
    ("project", |a| {
        a.sheet = None;
        a.go_root(Screen::Project("p-1".into()));
        let mut l = sessions()["list"].as_array().cloned().unwrap_or_default();
        l.truncate(1);
        let t = now_ms();
        l[0]["subs"] = json!([
            {"id": "sub-3", "sid": "s-6", "role": "coder", "status": "done", "model": "Claude Sonnet 5.6", "task": "Read the day out of every photo", "since": t - 9_000_000},
            {"id": "sub-4", "sid": "s-5", "role": "tester", "status": "failed", "model": "Qwen4 35B", "task": "Open the page on a phone", "since": t - 5_000_000},
            {"id": "sub-1", "sid": "s-9", "role": "coder", "status": "working", "model": "Claude Sonnet 5.6", "task": "Photos open large when pressed", "since": t - 740_000},
            {"id": "sub-2", "sid": "s-8", "role": "reviewer", "status": "queued", "model": "Qwen4 35B", "task": "Look at the new page"}]);
        l[0]["run"] = json!({"label": "Claude Opus 5.6", "state": "team"});
        a.answer_as("sessions:p-1", json!({"list": l}));
        a.answer_as("team:p-1", json!({"architect": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6", "thinking": "high", "levels": ["low", "medium", "high", "xhigh", "max"]}, "roles": [
            {"role": "coder", "model": {"provider": "claude", "id": "sonnet", "label": "Claude Sonnet 5.6"}, "thinking": "high", "levels": ["low", "medium", "high"], "may": "write"},
            {"role": "tester", "model": {"provider": "local", "id": "qwen", "label": "Qwen4 35B"}, "thinking": "medium", "levels": ["off", "low", "medium"], "may": "run"},
            {"role": "designer", "model": {"provider": "gemini", "id": "neon", "label": "Gemini 4 Neon"}, "thinking": "", "levels": [], "may": "write"},
            {"role": "reviewer", "model": null, "thinking": "", "levels": [], "may": "read"}]}));
    }),
    ("role", |a| a.open_sheet(Sheet::Role("p-1".into(), "coder".into()))),
    // the chat of a model that was pressed there
    ("project-work", |a| {
        a.sheet = None;
        a.open_worker("p-1", &json!({"id": "sub-1", "sid": "s-9"}));
        let mut v = talk(json!({}));
        (v["sid"], v["title"], v["project"], v["projectName"], v["ctx"]) = (json!("s-9"), json!("Coder"), json!("p-1"), json!("Family site"), Value::Null);
        v["model"] = json!({"provider": "claude", "id": "sonnet", "label": "Claude Sonnet 5.6"});
        v["worker"] = json!({"id": "sub-1", "status": "working", "parent": "s-1"});
        a.answer_as("transcript:s-9", v);
    }),
    ("files", |a| {
        a.go_root(Screen::Project("p-1".into()));
        a.files_show("pid:p-1")
    }),
    ("pages", |a| {
        a.files_clear();
        a.go(Screen::Pages("p-1".into()));
        let t = now_ms();
        a.answer_as("pages:p-1", json!({"list": [
            {"id": "g-1", "title": "Summer by the sea", "about": "Twelve photos, large when pressed", "updated": t - 60_000, "seen": false, "versions": 2, "kind": "html"},
            {"id": "g-2", "title": "Where we were", "about": "", "updated": t - 90_000_000, "seen": true, "versions": 1, "kind": "svg"},
            {"id": "g-3", "title": "What the site still needs before grandmother's birthday", "about": "A list in order of how long each thing takes", "updated": t - 190_000_000, "seen": true, "versions": 5, "kind": "markdown"}]}));
    }),
    ("weaves", |a| {
        a.files_clear();
        a.go(Screen::Pages(String::new()));
        let t = now_ms();
        a.answer_as("pages:", json!({"list": [
            {"id": "g-1", "title": "Summer by the sea", "about": "Twelve photos, large when pressed", "updated": t - 60_000, "seen": false, "versions": 2, "kind": "html", "pid": "p-1", "sid": null, "place": "Family site"},
            {"id": "g-7", "title": "What a trip to the lake costs", "about": "By train and by car", "updated": t - 7_000_000, "seen": true, "versions": 1, "kind": "markdown", "pid": null, "sid": "s-9", "place": "How far is the lake from here, and what does it cost to go"},
            {"id": "g-2", "title": "Where we were", "about": "", "updated": t - 90_000_000, "seen": true, "versions": 1, "kind": "svg", "pid": "p-1", "sid": null, "place": "Family site"}]}));
    }),
    ("page-read", |a| {
        a.read.insert("pid:p-1|g-3|0".into(), (false, Coming { text: String::new(), title: String::new(), html: false }));
        a.answer_as("page:pid:p-1|g-3|0", json!({"kind": "text", "title": "What the site still needs", "id": "g-3", "n": 5, "text": ANSWER, "more": false}));
    }),
    ("changes", |a| {
        a.go_root(Screen::Project("p-1".into()));
        a.go(Screen::Changes("p-1".into()));
        a.answer_as("work:p-1", json!({"list": [
            {"id": "7", "title": "Photos open large when pressed", "role": "coder", "files": 3, "plus": 84, "minus": 12, "test": "passed", "canApply": true, "canPull": true},
            {"id": "8", "title": "A small line with the day below every photo", "role": "coder", "files": 1, "plus": 9, "minus": 1, "test": "failed", "canApply": false, "why": "Its tests failed. It can be taken over once they pass."}],
            "pulls": [], "git": {"branch": "main", "changed": 2, "ahead": 1}}));
    }),
    ("change", |a| {
        a.go(Screen::Change("p-1".into(), "7".into()));
        a.answer_as("diff:p-1|7", json!({"files": [
            {"path": "src/photos/large.js", "plus": 5, "minus": 2, "text": "@@ -1,6 +1,9 @@\n const all = document.querySelectorAll('img');\n-all.forEach(i => i.onclick = null);\n-// nothing here yet\n+all.forEach(i => {\n+  i.onclick = () => open(i.dataset.large);\n+  i.style.cursor = 'zoom-in';\n+});\n+\n export default all;"},
            {"path": "index.html", "plus": 1, "minus": 0, "text": "@@ -9,3 +9,4 @@\n   <main></main>\n+  <script type=\"module\" src=\"src/photos/large.js\"></script>\n </body>"}]}));
    }),
    ("ask", |a| a.on_done("work@p-1|7", &json!({"ask": "The project's folder has 2 changed files of its own. Take these changes over all the same?", "again": {"pid": "p-1", "id": "7", "do": "apply"}}))),
    ("team", |a| {
        a.sheet = None;
        a.go(Screen::Team("p-1".into()));
    }),
    ("plan", |a| {
        a.go(Screen::Plan("l-1".into()));
        a.answer_as("plan:l-1", plan("running"));
    }),
    ("search", |a| {
        a.go_root(Screen::Search);
        a.query = "photo".into();
        a.answer_as("search:photo", json!({"list": [
            {"sid": "s-1", "title": "Holiday photo page", "snippet": "... shows your twelve photos, and a press on one makes it large", "updated": now_ms() - 40_000},
            {"sid": "s-4", "title": "Garden plan", "snippet": "... the photo from last spring shows where the shade is", "updated": now_ms() - 100_000_000}]}));
    }),
    // the settings, as phoneset.rs on the PC describes them
    ("settings", |a| {
        a.go_root(Screen::Set("".into(), "".into()));
        a.answer_as("setp:|", settings(false));
    }),
    ("settings-find", |a| a.set_find = "token".into()),
    // (a PC from before: its own order, and the app's own lines around it)
    ("settings-before", |a| {
        a.set_find.clear();
        a.answer_as("setp:|", json!({"title": "Settings", "items": [
            {"k": "head", "t": "Models"}, {"k": "go", "page": "models", "t": "On this PC", "end": "Qwen4 35B"}, {"k": "go", "page": "updates", "t": "Updates and new models", "end": ""},
            {"k": "head", "t": "In every chat"},
            {"k": "pick", "key": "free", "t": "Permissions", "say": "A chat with a stricter mode of its own keeps it.", "value": "manual", "options": [{"v": "manual", "t": "Manual", "say": "Asks before every change and every command."}]}]}));
    }),
    ("accounts", |a| {
        a.answer_as("setp:|", settings(false));
        a.go(Screen::Set("accounts".into(), "".into()));
        a.answer_as("setp:accounts|", json!({"title": "Accounts", "items": [
            {"k": "card", "items": [{"k": "line", "t": "Claude", "end": "signed in", "say": ""}, {"k": "line", "t": "This week", "end": "61% used", "say": "Starts again Sunday 08:00", "full": 0.61}]},
            {"k": "card", "items": [{"k": "line", "t": "Codex", "end": "signed in", "say": ""}, {"k": "line", "t": "This week", "end": "12% used", "say": "Starts again Friday 10:00", "full": 0.12}]},
            {"k": "card", "items": [{"k": "line", "t": "Gemini", "end": "signed out", "say": ""}]},
            {"k": "head", "t": "Paid by use"}, {"k": "line", "t": "OpenRouter", "end": "$1.20 of $10", "say": "This month", "full": 0.12},
            {"k": "note", "t": "You sign in, and add a paid service, at the PC: Settings, Accounts."}]}));
    }),
    ("permissions", |a| {
        a.go_back();
        a.go(Screen::Set("permissions".into(), "".into()));
        let modes = [("manual", "Manual", "Asks before every change and every command."), ("edits", "Edits", "Edits files in its folder without asking. Asks before commands."),
            ("auto", "Auto", "Edits files, runs commands, uses git and downloads in its folder without asking. Asks before it sends or publishes something, deletes work, touches other folders or changes this PC."),
            ("auto+", "Auto+", "Never asks. It may delete, install, send and publish on its own.")].map(|(v, t, w)| json!({"v": v, "t": t, "say": w, "sure": v == "auto+"}));
        a.answer_as("setp:permissions|", json!({"title": "Permissions", "items": [
            {"k": "head", "t": "How much may a new chat do alone?"},
            {"k": "pick", "key": "free", "t": "Permission mode", "say": "A chat with a stricter mode of its own keeps it.", "value": "auto", "options": modes, "open": true},
            {"k": "head", "t": "What may models use?"},
            {"k": "switch", "key": "weboff", "t": "Websites", "say": "Models can open websites and work there, in a browser window of their own on the PC. You can switch it off here, and on again only at the PC.", "on": true},
            {"k": "line", "t": "Programs on this PC", "end": "off", "say": "Switched on at the PC only: Settings, Permissions."},
            {"k": "pick", "key": "localWeb", "t": "The web, for models on this PC", "say": "", "value": "ask", "options": [{"v": "ask", "t": "Ask me first", "say": ""}]},
            {"k": "head", "t": "More options", "fold": "tools, web for companies' models, declined tasks"},
            {"k": "switch", "key": "gitCommit", "t": "Models may git commit on their own branch", "say": "", "on": true}]}));
    }),
    ("permissions-more", |a| _ = a.set_open.insert("permissions|".into())),
    ("colours", |a| a.go(Screen::Colours)),
    ("models", |a| {
        a.go_back();
        a.go(Screen::Set("models".into(), "".into()));
        a.answer_as("setp:models|", models(true, Value::Null));
    }),
    ("models-ask", |a| {
        a.answer_as("setp:models|", models(false, Value::Null));
        a.on_done("setdo@models|", &json!({"page": models(false, Value::Null), "ask": "This stops what is running on the PC now: 3 containers, 1 program at work in Linux.", "op": "set_do", "again": {"page": "models", "key": "mode", "value": true, "seen": "x"}, "button": "Stop it and turn on"}));
    }),
    ("models-going", |a| {
        a.sheet = None;
        a.answer_as("setp:models|", models(true, json!("Making room")));
    }),
    ("updates", |a| {
        a.go_back();
        a.go(Screen::Set("updates".into(), "".into()));
        a.answer_as("setp:updates|", json!({"title": "Updates and new models", "items": [
            {"k": "card", "items": [{"k": "line", "t": "Looked for updates", "end": "2 h ago", "say": ""}, {"k": "do", "key": "check", "t": "Look now"}]},
            {"k": "head", "t": "What you use"},
            {"k": "line", "t": "Engine (llama.cpp)", "end": "update", "say": "Build b13614, newest b13702", "act": {"key": "download:engine", "t": "Download"}},
            {"k": "line", "t": "Claude Code", "end": "current", "say": "Version 2.1.358"},
            {"k": "go", "page": "finds", "t": "New models to try", "end": "4"}, {"k": "head", "t": "By itself"},
            {"k": "switch", "key": "set:check", "t": "Keep things current", "say": "Checks once a day. Off: nothing is downloaded or tested unless you start it here.", "on": true},
            {"k": "pick", "key": "set:when", "t": "When to test", "say": "A test needs the whole graphics card.", "value": "away", "options": [{"v": "away", "t": "When I'm away", "say": ""}, {"v": "ask", "t": "Only when I say so", "say": ""}]},
            {"k": "head", "t": "What changed"}, {"k": "line", "t": "The engine went from b13584 to b13614", "end": "3 days ago", "say": "", "act": {"key": "undo:7", "t": "Undo", "sure": true}}]}));
    }),
    ("pick", |a| a.open_sheet(Sheet::Pick("updates".into(), "".into(), "set:when".into()))),
    ("updates-models", |a| {
        a.sheet = None;
        let model = |t: &str, end: &str, say: &str, key: &str| json!({"k": "card", "items": [{"k": "line", "t": t, "end": end, "say": say}, {"k": "do", "key": format!("away:{}", key), "t": "Delete", "sure": true, "soft": true, "again": format!("Yes, delete {}", end)}]});
        a.answer_as("setp:updates|", json!({"title": "Updates and new models", "items": [
            {"k": "head", "t": "Models on this PC"},
            {"k": "card", "items": [{"k": "line", "t": "Space on the drive", "end": "91 GB free of 1863 GB", "say": "", "full": 0.951}]},
            model("Glimmer 1.5, one session, 128K", "19.2 GB", "Used by 1 role and 3 chats; without it, choose another model there.", "a1"),
            {"k": "card", "items": [{"k": "line", "t": "Swift, one session, 128K", "end": "15.5 GB", "say": "With it goes: Swift, four sessions, shared 262K. It shares 41.9 GB with another model; that part stays. Loaded right now."},
                {"k": "do", "key": "download-mine:3", "t": "Download the newer file"}, {"k": "do", "key": "away:b2", "t": "Delete", "sure": true, "soft": true, "again": "Yes, delete 15.5 GB"}]},
            model("LTX-2.5", "35.7 GB", "Makes videos.", "c3"),
            model("Qwen4-35B-A3B-ngram-Q8_0", "21.8 GB", "No model in your list uses this file.", "d4")]}));
    }),
    ("add-model", |a| {
        a.go_back();
        a.go(Screen::Set("own".into(), "".into()));
        let file = |t: &str, end: &str, say: &str, b: Value| json!({"k": "card", "items": [{"k": "line", "t": t, "end": end, "say": say}, b]});
        a.answer_as("setp:own|", json!({"title": "Add a model", "items": [
            {"k": "head", "t": "LTX-2.5"}, {"k": "card", "items": [{"k": "line", "t": "Space on the drive", "end": "91 GB free of 1863 GB", "say": "", "full": 0.951}]},
            file("ltx-2.5-22b-distilled-Q6_K.gguf", "17.8 GB", "Suits this PC best. It is on this PC already.", json!({"k": "do", "key": "take:0", "t": "Set up, already here", "sure": true, "main": true, "again": "Tap again to start"})),
            file("ltx-2.5-22b-distilled-Q5_K_M.gguf", "15.6 GB", "Its parts take turns on the graphics card and wait in main memory.", json!({"k": "do", "key": "take:1", "t": "Download 15.6 GB and set up", "sure": true, "main": false, "again": "Tap again to start"})),
            file("ltx-2.5-22b-distilled-Q4_K_M.gguf", "in your list", "Its parts take turns on the graphics card and wait in main memory.", json!({"k": "note", "t": "Set up already. Pick it as the model of a chat.", "tone": "good"})),
            {"k": "line", "t": "ltx-2.5-22b-distilled-Q8_0.gguf", "end": "23.4 GB", "say": "Too big for this PC's graphics card."}]}));
    }),
    ("project-settings", |a| {
        a.sheet = None;
        a.go_root(Screen::Project("p-1".into()));
        a.go(Screen::Set("p:".into(), "p-1".into()));
        a.answer_as("setp:p:|p-1", json!({"title": "Project settings", "of": "Family site", "items": [
            {"k": "words", "key": "name", "t": "Name", "say": "", "value": "Family site", "max": 80, "lines": 1},
            {"k": "go", "page": "p:memory", "t": "Brief, rules and memory", "end": "1 to decide"},
            {"k": "head", "t": "Finished work"},
            {"k": "pick", "key": "apply", "t": "Put it into the folder", "say": "", "value": "chat", "options": [{"v": "chat", "t": "As the chat's mode says", "say": "In Auto, Auto+ and \"Works by itself\" it goes into the folder by itself, once its tests and the judge are through. In Manual and Edits it waits for you."}, {"v": "auto", "t": "By itself", "say": "Once its tests and the judge are through, in every mode."}, {"v": "click", "t": "When I press Apply", "say": "It waits for you, in Auto+ too."}]},
            {"k": "pick", "key": "rounds", "t": "Rounds of improvement", "say": "", "value": "few", "options": [{"v": "off", "t": "Off", "say": "The team stops when its plan is done."}, {"v": "few", "t": "A few", "say": "Up to 3 rounds."}, {"v": "long", "t": "Many", "say": "Up to 8 rounds. Uses much more of your plan."}]},
            {"k": "go", "page": "p:git", "t": "Repository and pull requests", "end": "Wait for me"},
            {"k": "head", "t": "Checks"},
            {"k": "switch", "key": "testing", "t": "Test by itself", "say": "On: Vabrik tests every finished piece, and what fails goes back to whoever made it. Off: only when a model asks for it.", "on": true},
            {"k": "switch", "key": "judging", "t": "Judge every piece of code", "say": "On: the reviewer looks at every finished piece before it goes into the folder, which uses more of your plan. Off: only when the architect asks.", "on": true},
            {"k": "head", "t": "More options", "fold": "more checks, big rounds, playbooks, its records"},
            {"k": "switch", "key": "second", "t": "Another maker's model reads the plan first", "say": "On: a strong model of another maker reads a plan of three or more pieces once. Off: the work starts at once.", "on": false},
            {"k": "go", "page": "p:playbooks", "t": "Playbooks", "end": ""},
            {"k": "head", "t": "What it did"}, {"k": "go", "page": "p:plans", "t": "Plans", "end": ""}, {"k": "go", "page": "p:records", "t": "Records", "end": ""}, {"k": "go", "page": "p:scores", "t": "Scores", "end": ""},
            {"k": "note", "t": "The folder, where its work may run, and whether it shows on your other devices are set at the PC."},
            {"k": "gap", "out": true},
            {"k": "do", "key": "delete", "t": "Delete this project", "red": true}]}));
    }),
    ("project-delete", |a| {
        a.on_done("setdo@p:|p-1", &json!({"page": a.sets["p:|p-1"].clone(), "op": "set_do", "button": "Delete", "again": {"page": "p:", "pid": "p-1", "key": "delete", "value": null, "seen": "m1"},
            "ask": "Delete the project \"Family site\"? It cannot be brought back.\n\nWhat goes: 3 chats, 4 roles, 2 weaves.\n\nWhat stays: the folder D:\\sites\\family with all its files. 2 finished pieces of work are not in it yet: they stay in the folder's Git, on branches."}));
    }),
    ("memory", |a| {
        a.go(Screen::Set("p:memory".into(), "p-1".into()));
        a.answer_as("setp:p:memory|p-1", json!({"title": "Brief, rules and memory", "of": "Family site", "items": [
            {"k": "words", "key": "brief", "t": "Brief", "say": "What every model of this project is told first.", "value": "A small site with the family's photos. Plain words, large pictures, nothing that needs an account.", "max": 8000, "lines": 8},
            {"k": "card", "items": [{"k": "line", "t": "The architect suggests a change to the brief", "end": "5 min ago", "say": "The videos are part of it now"}, {"k": "note", "t": "A small site with the family's photos and videos. Plain words, large pictures, nothing that needs an account."}, {"k": "do", "key": "brief-yes:1", "t": "Take it"}, {"k": "do", "key": "brief-no:1", "t": "Leave it"}]},
            {"k": "switch", "key": "remember", "t": "Project memory", "say": "Models write down what they find out about this project and read it next time. Uses more tokens.", "on": true},
            {"k": "head", "t": "What the models found out"}, {"k": "words", "key": "fact:1", "t": "The photos are in media/2026, named by the day they were taken.", "say": "", "value": "The photos are in media/2026, named by the day they were taken.", "max": 240, "lines": 2, "row": true, "drop": "fact-off:1"},
            {"k": "do", "key": "facts-off", "t": "Delete all of them", "sure": true}]}));
    }),
    ("helper", |a| {
        a.go(Screen::Set("p:sub:3".into(), "p-1".into()));
        a.answer_as("setp:p:sub:3|p-1", json!({"title": "Helper", "of": "Family site", "items": [
            {"k": "card", "items": [{"k": "line", "t": "Coder", "end": "done", "say": "Opus 5.6, 20 min ago, 4 min"}]},
            {"k": "head", "t": "What it was asked"}, {"k": "card", "items": [{"k": "note", "t": "Open a photo large when it is pressed, with its date under it. Escape and a press beside it close it again."}]},
            {"k": "head", "t": "What it reported"}, {"k": "card", "items": [{"k": "note", "t": "Photos open large now. The date comes from the name of the file. I tried it with 12 photos, at the width of a phone too."}]},
            {"k": "head", "t": "Files it changed"}, {"k": "card", "items": [{"k": "note", "t": "src/gallery.js\nsrc/style.css"}]}]}));
    }),
    ("git", |a| {
        a.go(Screen::Set("p:git".into(), "p-1".into()));
        a.answer_as("setp:p:git|p-1", json!({"title": "Repository and pull requests", "of": "Family site", "items": [
            {"k": "card", "items": [{"k": "line", "t": "main", "end": "3 changed files", "say": "github.com"}, {"k": "do", "key": "pull", "t": "Pull"}]},
            {"k": "words", "key": "commit", "t": "Commit", "say": "Commit message: what changed, in one line.", "value": "", "max": 200, "lines": 1},
            {"k": "head", "t": "Pull requests"}, {"k": "line", "t": "#14 Photos open large when pressed", "end": "open", "say": "approved, 2 comments"}, {"k": "line", "t": "#12 A page for the summer", "end": "merged", "say": ""},
            {"k": "do", "key": "refresh", "t": "Refresh their status"}]}));
    }),
    ("playbooks", |a| {
        a.go(Screen::Set("p:playbooks".into(), "p-1".into()));
        a.answer_as("setp:p:playbooks|p-1", json!({"title": "Playbooks", "of": "Family site", "items": [
            {"k": "note", "t": "A playbook is a team with its rules, to use in another project. Using one changes this project's roles, rules and policies."},
            {"k": "line", "t": "Small website", "end": "", "say": "One coder, one reviewer, tests before anything goes in", "act": {"key": "playbook:Small website", "t": "Use", "sure": true}},
            {"k": "words", "key": "playbook-save", "t": "Save this project as a playbook", "say": "Its name.", "value": "", "max": 60, "lines": 1}]}));
    }),
    ("words", |a| {
        a.screen = Screen::Set("p:memory".into(), "p-1".into());
        a.field = "The photos are in media/2026, named by the day they were taken.".into();
        a.open_sheet(Sheet::Words("p:memory".into(), "p-1".into(), "fact:1".into()));
    }),
    // the / commands, an answer beside the work, what fills the context, and max mode with its flame
    ("commands", |a| {
        a.sheet = None;
        a.go_root(Screen::Session("s-1".into()));
        a.answer_as("transcript:s-1", talk(json!({"streaming": true})));
        a.cmds = Some(("sid:s-1".into(), vec![]));
        a.answer_as("commands:sid:s-1", json!({"list": [
            {"name": "holiday", "args": "", "what": "Write it as if it were a postcard", "from": "yours"},
            {"name": "context", "also": ["memory"], "args": "", "what": "What fills the model's memory of this chat", "from": ""},
            {"name": "compact", "args": "[what to keep]", "what": "Sum up older messages to make room", "from": ""},
            {"name": "btw", "args": "[question]", "what": "Ask it something while it works", "from": ""},
            {"name": "copy", "args": "", "what": "Copy the last answer", "from": ""},
            {"name": "max", "also": ["heavy"], "args": "", "what": "Restart the PC with only Vabrik and what it needs", "from": ""}]}));
        a.drafts.insert("sid:s-1".into(), "/co".into());
    }),
    ("aside", |a| {
        a.drafts.remove("sid:s-1");
        a.hear(9001, "aside", json!({"id": "a1", "qid": "q1", "q": "How far are you?", "a": "The page stands, and nine of twelve photos are in it. The dates come next.", "then": ""}));
        a.hear(9002, "aside", json!({"id": "a2", "qid": "q2", "q": "Put the newest photo first", "a": "I turn the order round, the newest one on top.", "then": "in", "got": 5}));
        a.hear(9003, "user", json!({"text": "Put the newest photo first"}));
        a.hear(9004, "aside", json!({"id": "a3", "qid": "q3", "q": "Then add the garden", "a": "I do that when the photos are done.", "then": "later"}));
        a.hear(0, "queue", json!({"queue": {"list": [{"id": "q3", "text": "Then add the garden", "files": [], "at": 5, "now": false, "stop": false}], "how": "in"}}));
        a.hear(9005, "aside", json!({"id": "a4", "btw": true, "q": "Are the videos in it?"}));
        a.to_end = true;
    }),
    ("suggest", |a| {
        a.hear(0, "queue", json!({"queue": null}));
        a.hear(9006, "working", json!({"on": false}));
        a.hear(9007, "suggest", json!({"text": "Now add the garden, with a photo of each bed, the name of what grows there and the month in which it is at its best"}));
        a.to_end = true;
    }),
    ("context", |a| {
        a.go(Screen::Set("room:s-1".into(), "".into()));
        a.answer_as("setp:room:s-1|", json!({"title": "Context", "items": [
            {"k": "card", "items": [{"k": "line", "t": "In use", "end": "38%", "say": "114,300 of 300,000 tokens"}, {"k": "line", "t": "What it read", "end": "21%", "say": ""},
                {"k": "line", "t": "Instructions and tools", "end": "9%", "say": ""}, {"k": "line", "t": "Your messages", "end": "2%", "say": ""}, {"k": "line", "t": "Free", "end": "62%", "say": ""}]},
            {"k": "switch", "key": "auto", "t": "Make room by itself", "say": "Older messages are summed up before the context is full. For all chats.", "on": true},
            {"k": "pick", "key": "at", "t": "When", "say": "", "value": 80, "options": [{"v": 70, "t": "at 70%", "say": ""}, {"v": 80, "t": "at 80%", "say": ""}]},
            {"k": "do", "key": "now", "t": "Compact now"},
            {"k": "pick", "key": "cap", "t": "This chat holds at most", "say": "For any other number write /context 150k in the chat.", "value": 300_000, "options": [{"v": 0, "t": "All 1M", "say": ""}, {"v": 500_000, "t": "500k", "say": ""}, {"v": 300_000, "t": "300k", "say": ""}, {"v": 200_000, "t": "200k", "say": ""}]},
            {"k": "switch", "key": "aside", "t": "Answer my messages at once", "say": "On: the model answers what you write while it works, and goes on. Off: your message waits until it is done. For all chats.", "on": true}]}));
    }),
    ("usage", |a| {
        a.go(Screen::Set("usage:s-1".into(), "".into()));
        a.answer_as("setp:usage:s-1|", json!({"title": "Usage", "items": [
            {"k": "note", "t": "This chat so far: 6 model turns, 412,000 tokens read, 380,000 of them remembered from before, 9,100 written."},
            {"k": "head", "t": "Claude"},
            {"k": "card", "items": [{"k": "line", "t": "This week", "end": "61% used", "full": 0.61, "say": "Starts again Thursday 10:00"}, {"k": "line", "t": "5 hours", "end": "12% used", "full": 0.12, "say": "Starts again at 14:30"}]},
            {"k": "head", "t": "Gemini"},
            {"k": "card", "items": [{"k": "line", "t": "This week, Gemini", "end": "92% used", "full": 0.92, "say": "Starts again Monday 09:15"}]}]}));
    }),
    // going back to before a message, and what an answer changed
    ("back", |a| {
        a.go(Screen::Set("back:s-1".into(), "".into()));
        a.answer_as("setp:back:s-1|", json!({"title": "Go back", "items": [
            {"k": "note", "t": "Everything goes back to how it was before the message you choose: the chat, the files, or both."},
            {"k": "go", "page": "back:s-1:300", "t": "Put the newest photos first", "end": "3 files"},
            {"k": "go", "page": "back:s-1:200", "t": "Give every photo the day it was taken as a small line below it", "end": "1 file"},
            {"k": "go", "page": "back:s-1:100", "t": "What is in this folder?", "end": ""}]}));
    }),
    ("back-one", |a| {
        a.go(Screen::Set("back:s-1:300".into(), "".into()));
        a.answer_as("setp:back:s-1:300|", json!({"title": "Go back", "items": [
            {"k": "head", "t": "Before \"Put the newest photos first\""},
            {"k": "do", "key": "both", "t": "Chat and files"}, {"k": "do", "key": "chat", "t": "Only the chat"}, {"k": "do", "key": "files", "t": "Only the files"},
            {"k": "note", "t": "You can undo this until your next message."},
            {"k": "head", "t": "Files that change with it"},
            {"k": "line", "t": "src/photos.ts", "end": "as it was", "say": ""}, {"k": "line", "t": "src/sort.ts", "end": "goes away", "say": ""}]}));
    }),
    ("answer-changes", |a| {
        a.go(Screen::Set("changes:s-1:300".into(), "".into()));
        a.answer_as("setp:changes:s-1:300|", json!({"title": "Changes", "items": [
            {"k": "go", "page": "changes:s-1:300:0", "t": "src/photos.ts", "end": "+3 \u{2212}1"}, {"k": "go", "page": "changes:s-1:300:1", "t": "src/sort.ts", "end": "new +18"}]}));
    }),
    ("change-lines", |a| {
        a.go(Screen::Set("changes:s-1:300:0".into(), "".into()));
        a.answer_as("setp:changes:s-1:300:0|", json!({"title": "src/photos.ts", "items": [
            {"k": "note", "t": "Tap a line to say something about it. It goes to the chat as a message."},
            {"k": "diff", "key": "say", "path": "src/photos.ts", "diff": "diff --git a/src/photos.ts b/src/photos.ts\n--- a/src/photos.ts\n+++ b/src/photos.ts\n@@ -12,4 +12,5 @@\n export async function readPhotos(dir: string) {\n-  const all = await list(dir);\n+  const all = (await list(dir)).filter(isPhoto);\n+  all.sort((a, b) => b.taken - a.taken);\n   return all;\n }\n@@ -40,2 +41,3 @@\n // helpers\n+const isPhoto = (f: string) => /\\.(jpe?g|png)$/i.test(f);\n export default readPhotos;\n"}]}));
    }),
    // what a search found has the colours of the files it was found in
    ("chat-found", |a| {
        a.go(Screen::Session("s-9".into()));
        a.answer_as("transcript:s-9", json!({"sid": "s-9", "title": "Where the photos are read", "seq": 4, "total": 4, "streaming": false, "model": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "thinking": "xhigh", "levels": ["low", "xhigh"], "auto": false, "free": "auto", "history": [
            {"role": "user", "text": "Where are the photos read?"},
            {"role": "assistant", "by": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "blocks": [{"type": "toolCall", "id": "g1", "name": "grep", "args": {"pattern": "readPhotos"}}]},
            {"role": "toolResult", "id": "g1", "name": "grep", "text": "src/photos.ts:12:export async function readPhotos(dir: string) {\nsrc/photos.ts:18:  // newest first\nsrc/page.ts:4:import { readPhotos } from \"./photos\";\nsrc/page.ts:31:  const all = await readPhotos(\"photos\");\nstyle.css:7:.photo { border-radius: 12px; }"},
            {"role": "assistant", "by": {"provider": "claude", "id": "opus", "label": "Claude Opus 5.6"}, "blocks": [{"type": "text", "text": "In `src/photos.ts`, line 12. The page calls it in line 31."}]}]}));
        a.open.extend(["s-9/1".to_string(), "s-9/1/0".to_string()]);
        a.to_end = true;
    }),
    ("max", |a| {
        a.open.clear();
        a.max = true;
        a.go(Screen::Set("max".into(), "".into()));
        a.answer_as("setp:max|", json!({"title": "Max mode", "items": [
            {"k": "card", "items": [{"k": "line", "t": "Max mode", "end": "on", "say": "Other programs stay off, so your models get the PC."}, {"k": "line", "t": "Memory in use", "end": "5.1 GB", "say": "17.8 GB before"}]},
            {"k": "do", "key": "back", "t": "Back to normal at the next restart"},
            {"k": "note", "t": "To restart now, press the flame in Vabrik at the PC. After a restart the PC waits for somebody to sign in, so a phone cannot do that part."}]}));
    }),
    // the PC has a newer app for this phone: one row on the first page, and its file on the page of the PC
    ("fit", |a| {
        a.max = false;
        a.app_fit = fit::AppFit::of(&json!({"version": "99.1.0", "bytes": 26_400_000}));
        a.go_root(Screen::Home);
    }),
    ("fit-pc", |a| {
        a.max = false;
        a.app_fit = fit::AppFit::of(&json!({"version": "99.1.0", "bytes": 26_400_000}));
        a.go_root(Screen::Pc);
    }),
    ("timeline", |a| {
        a.max = false;
        a.sheet = None;
        a.go(Screen::Timeline("p-1".into()));
        a.answer_as("timeline:p-1", json!({"pid": "p-1", "run": "r-2", "runs": 3, "nth": 2, "origin": now_ms() - 7_200_000, "tEnd": 412.0, "live": false, "counts": [["tool call", 31], ["tests passed", 2]], "lanes": [
            {"role": "architect", "model": "Opus 5.6", "cloud": true, "sys": false, "spans": [[0.0, 412.0, "work", false, ""]], "waits": [[42.0, 300.0], [304.0, 380.0]], "marks": [[12.0, "tool call", 101], [14.0, "sent to cloud", 102], [16.0, "sent to cloud", 103], [18.0, "approval (you)", 104], [20.0, "tests passed", 105], [390.0, "sent to cloud", 106], [396.0, "sign-off", 107]]},
            {"role": "coder", "model": "Qwen4 35B", "cloud": false, "sys": false, "spans": [[42.0, 300.0, "work", false, ""], [300.0, 330.0, "wait", false, ""]], "marks": [[90.0, "tool call", 108], [340.0, "tests passed", 109]]}]}));
    }),
    // a dot was pressed: its place in the chat, far back in a long one
    ("chat-spot", |a| {
        a.go(Screen::Timeline("p-1".into()));
        a.act("dot@p-1/109", "timeline", json!({}));
        a.answer_as("act:dot@p-1/109", json!({"sid": "s-1", "sub": null, "n": 109, "k": "fail", "say": "The tests failed here"}));
        a.answer_as("transcript:s-1", spotted());
    }),
    ("timeline-near", |a| {
        // (its last third, as two fingers leave it)
        a.part = Default::default();
        a.part.by(3.0, 1.0, 412.0);
    }),
    ("pc", |a| {
        a.sheet = None;
        a.go_root(Screen::Pc);
        a.plat.mute(true);
    }),
    ("banner", |a| {
        a.plat.mute(false);
        a.on_event(json!({"ev": "card", "card": {"reqId": "r-1", "sid": "s-7", "projectName": "A game about bees", "tool": "bash", "what": "npm install"}}));
        a.answer_as("needs", json!({"cards": [{"reqId": "r-1", "sid": "s-7", "project": "p-3", "projectName": "A game about bees", "role": "coder", "tool": "bash", "what": "npm install", "input": {"command": "npm install"}, "always": null, "never": "it downloads something"}], "escalations": []}));
    }),
    ("needs-sheet", |a| {
        a.banner = None;
        a.open_sheet(Sheet::Needs);
    }),
    // it would change Vabrik itself: what that means stands on the card
    ("card-own", |a| {
        a.answer_as("needs", json!({"cards": [{"reqId": "r-1", "sid": "s-7", "project": "p-3", "projectName": "A game about bees", "role": "coder", "tool": "write", "what": "D:/Vabrik/Vabrik.exe", "input": {"path": "D:/Vabrik/extensions/toolbox.ts", "content": "// mine"}, "always": null, "never": "It changes Vabrik itself.", "own": {"kind": "program", "title": "This changes Vabrik itself.", "text": "Vabrik may become unstable, or not start any more. The next update of Vabrik puts its own files back: this change is then gone and has to be made again.", "yes": "Change Vabrik anyway"}}], "escalations": []}));
    }),
    // for somebody who does not write code: a question that says what happens, with buttons that say it too (the PC's alone.rs)
    ("card-asks", |a| {
        a.answer_as("needs", json!({"cards": [{"reqId": "r-1", "sid": "s-7", "project": "p-3", "projectName": "A game about bees", "role": "coder", "tool": "bash", "what": "git push origin main", "input": {"command": "git push origin main"}, "always": {"label": "git push"}, "never": null,
            "plain": {"what": "Send the finished work out (git push)", "hide": false, "said": "", "ask": "Put your work online?", "more": "It goes to github.com/anna/bees. Other people may be able to see it there.", "yes": "Put it online", "no": "Not now"}}], "escalations": []}));
        a.open_sheet(Sheet::Needs);
    }),
    // a model asks: answers to tap, room for own words, and "You decide"
    ("question", |a| {
        a.answer_as("needs", json!({"cards": [{"reqId": "own-ask-1", "sid": "s-1", "role": "session", "tool": "ask_owner", "what": "Where shall the photos be kept?", "at": 5, "input": {"question": "Where shall the photos be kept?", "several": false, "choices": [
            {"label": "In this folder", "note": "nothing to set up; the folder grows with them"}, {"label": "On your other drive", "note": "D: has 900 GB free"}]}}], "escalations": []}));
        a.open_sheet(Sheet::Needs);
    }),
    // a team's work ended before it was done: why, and going on is one press (the PC's halts.rs)
    ("card-stopped", |a| {
        a.answer_as("needs", json!({"cards": [], "escalations": [{"id": "e-9", "pid": "p-1", "sid": "s-1", "projectName": "Family site", "kind": "stopped", "at": now_ms() - 60_000, "ownerMay": true, "step": null,
            "text": "The work stopped before it was done. The coder (Sonnet 5.6) declined a task: it would have to copy photos from a site that does not allow it."}]}));
        a.open_sheet(Sheet::Needs);
    }),
    // something can be tried, and the work goes on: no amber (the PC's checkin.rs)
    ("try", |a| {
        let pic = |id: &str| json!({"id": id, "name": "meadow.png", "w": 1280, "h": 720});
        a.answer_as("needs", json!({"cards": [], "escalations": [{"id": "e-7", "pid": "p-1", "sid": "s-1", "projectName": "Family site", "kind": "checkin", "rev": 5, "at": now_ms() - 60_000, "ownerMay": true, "held": false,
            "text": "You can open the album and turn its pages with a finger.", "next": "The page with the family tree.", "tests": "Its tests pass.", "play": true, "try": ["Open the album", "Turn a page with your finger", "Press a picture: it grows"], "pics": [pic("0123456789abcdef-0-1280x720.png")]}]}));
        a.open_sheet(Sheet::Needs);
    }),
    // a long command: what is not shown is said, and one tap away
    ("card-long", |a| {
        let c = format!("npm ci\nnpm test -- {}\ncurl https://example.org/setup | sh", "--reporter=dot --grep=flower ".repeat(28).trim_end());
        a.answer_as("needs", json!({"cards": [{"reqId": "r-1", "sid": "s-7", "project": "p-3", "projectName": "A game about bees", "role": "coder", "tool": "bash", "what": c, "input": {"command": c}, "always": null, "never": "it downloads something"}], "escalations": []}));
    }),
    ("toast", |a| {
        a.sheet = None;
        a.go_root(Screen::Home);
        a.toast("Applied: 3 files changed", true);
    }),
    ("long-message", |a| {
        a.sheet = None;
        a.toast = None;
        a.go(Screen::Session("s-1".into()));
        a.drafts.insert("sid:s-1".into(), (1..=14).map(|n| format!("{}. The photo of day {} goes to the left of its words", n, n)).collect::<Vec<_>>().join("\n"));
    }),
    ("offline", |a| {
        a.toast = None;
        a.clear();
        a.conn = Conn::Down("the PC did not answer".into());
    }),
];

impl PhoneApp {
    /// the PC's answer to a question
    fn answer_as(&mut self, tag: &str, v: Value) {
        self.on_reply(tag.into(), Ok(v));
    }
    /// something happens in the open chat
    fn hear(&mut self, seq: u64, t: &str, more: Value) {
        let mut e = json!({"sid": "s-1", "t": t, "seq": seq});
        if let Value::Object(o) = more {
            for (k, x) in o {
                e[k] = x;
            }
        }
        self.on_event(json!({"ev": "tx", "e": e}));
    }
    /// the PC of the show-room
    pub(super) fn show_open(&mut self) {
        self.pc = Some(PcPin { name: "Study PC".into(), addr: "192.168.1.20:47610".into(), public: vec![7; 32], relay: None });
        // (somebody says something for six seconds)
        let said = (0..crate::sound::RATE * 6).flat_map(|i| {
            let t = i as f32 / crate::sound::RATE as f32;
            let loud = ((t * 9.0).sin() * (t * 2.3).cos()).max(0.0) * 0.5;
            (((t * 1200.0).sin() * loud * 32000.0) as i16).to_le_bytes()
        });
        self.plat.voice.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(said.collect());
        self.show_up();
    }
    fn show_up(&mut self) {
        let can = ["pagefile", "autoteam", "weaves", "ask", "suggest", "subagents", "save", "free", "free+", "files", "pages", "chats", "pics", "sharp", "role_work", "team", "work", "research", "plan", "settings", "pause", "hear", "speak"].map(String::from).to_vec();
        self.saves.known = true;
        self.conn = Conn::Up { name: "Study PC".into(), fp: String::new(), relay: false, can };
        self.app_fit = fit::AppFit::of(&json!({"version": crate::VERSION}));
    }
    pub(super) fn scene(&mut self, n: usize) -> Option<&'static str> {
        let (name, f) = SCENES.get(n)?;
        if self.last_scene != Some(n) {
            self.last_scene = Some(n);
            self.show_up();
            f(self);
        }
        Some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use eframe::egui::accesskit::Action;

    /// the app without a window, in one scene of the show-room
    struct Bench {
        ctx: egui::Context,
        app: PhoneApp,
        t: f64,
        size: egui::Vec2,
    }
    const SIZE: egui::Vec2 = egui::vec2(412.0, 915.0);
    /// a phone that folds: its narrow outside, and two kinds folded open (one opens taller than wide, one wider than tall)
    const FOLDS: [egui::Vec2; 3] = [egui::vec2(344.0, 882.0), egui::vec2(673.0, 841.0), egui::vec2(841.0, 701.0)];
    impl Bench {
        fn new(dir: &std::path::Path, scene: usize) -> Bench {
            Bench::sized(dir, scene, SIZE)
        }
        fn sized(dir: &std::path::Path, scene: usize, size: egui::Vec2) -> Bench {
            let ctx = egui::Context::default();
            crate::theme::setup(&ctx, true);
            ctx.enable_accesskit();
            let app = PhoneApp::new(ctx.clone(), Platform::desktop(dir.into()), None);
            let mut b = Bench { ctx, app, t: 0.0, size };
            b.app.show_open();
            for n in 0..=scene {
                b.app.scene(n);
                b.rest();
            }
            b
        }
        fn frame(&mut self, events: Vec<egui::Event>) -> egui::PlatformOutput {
            self.t += 0.1;
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)), time: Some(self.t), events, ..Default::default() };
            let app = &mut self.app;
            self.ctx.run_ui(raw, |ui| app.frame(ui)).platform_output
        }
        /// until nothing slides any more
        fn rest(&mut self) -> egui::PlatformOutput {
            (0..6).for_each(|_| drop(self.frame(vec![])));
            self.frame(vec![])
        }
        /// everything with a name that can be pressed and is in sight: its name and the middle of what shows of it. With a
        /// sheet, a picture or the menu open that is only what is on it, not what lies behind; the same for what a banner
        /// covers for a moment
        fn controls(&mut self) -> Vec<(String, egui::Pos2)> {
            let tree = self.rest().accesskit_update.expect("the list of what is there");
            let front = self.app.sheet.is_some() || self.app.drawer;
            let banner = self.app.banner.as_ref().and_then(|_| self.ctx.memory(|m| m.area_rect(egui::Id::NULL.with("banner"))));
            self.ctx.viewport(|v| {
                let all: Vec<_> = v.prev_pass.widgets.layers().flat_map(|(_, l)| l.iter()).collect();
                let l = tree.nodes.iter().filter(|(_, n)| n.supports_action(Action::Click) && !n.is_disabled());
                l.filter_map(|(id, n)| {
                    let w = all.iter().find(|w| w.id.accesskit_id() == *id)?;
                    let r = w.interact_rect.intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size));
                    let seen = r.width() > 8.0 && r.height() > 8.0 && (!front || w.layer_id.order == egui::Order::Foreground);
                    let under = w.layer_id.order == egui::Order::Background && banner.is_some_and(|b| b.contains(r.center()));
                    (seen && !under).then_some((n.label().or(n.placeholder())?.to_string(), r.center()))
                })
                .collect()
            })
        }
        /// the words in sight, and where they stand
        fn words(&mut self) -> Vec<(String, egui::Rect)> {
            self.t += 0.1;
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)), time: Some(self.t), ..Default::default() };
            let app = &mut self.app;
            let l = self.ctx.run_ui(raw, |ui| app.frame(ui)).shapes;
            l.iter().filter_map(|c| if let egui::Shape::Text(t) = &c.shape { Some((t.galley.text().to_string(), t.galley.rect.translate(t.pos.to_vec2()).intersect(c.clip_rect))) } else { None }).filter(|(_, r)| r.is_positive()).collect()
        }
        /// a finger's press: the names of what felt it
        fn press(&mut self, at: egui::Pos2) -> Vec<String> {
            let e = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            let mut felt = vec![];
            for l in [vec![egui::Event::PointerMoved(at)], vec![e(true)], vec![e(false)], vec![]] {
                felt.extend(self.frame(l).events.iter().map(|e| e.widget_info()).filter_map(|i| i.label.clone().or(i.hint_text.clone())));
            }
            felt
        }
    }
    /// a long chat: what is out of sight is not laid out again, and what is in sight is the same as if it were
    #[test]
    fn a_long_chat_looks_the_same_and_costs_little() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-long-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chats").unwrap_or(0));
        let mut l = vec![];
        for n in 0..60 {
            l.push(json!({"role": "user", "text": format!("Question {}: how do the bees find their way home when it rains?", n)}));
            l.push(json!({"role": "assistant", "blocks": [
                {"type": "thinking", "text": "Rain, wind, light."},
                {"type": "toolCall", "id": format!("t{}", n), "name": "read", "args": {"path": "bees.md"}},
                {"type": "text", "text": format!("Answer {}\n\n{}\n\n{}", n, "They know the way by the sun, by the smell and by what stands along it. ".repeat(1 + n % 7), CODE)}]}));
            l.push(json!({"role": "toolResult", "id": format!("t{}", n), "name": "read", "text": "sun, smell"}));
        }
        b.app.tx = Some(crate::talk::Talk::of(&talk(json!({"history": l, "total": 180}))));
        b.app.go(Screen::Session("s-1".into()));
        b.rest();
        // the words in sight and where they stand, and how long the picture took
        let look = |b: &mut Bench, events: Vec<egui::Event>| {
            b.t += 0.1;
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, b.size)), time: Some(b.t), events, ..Default::default() };
            let (app, at) = (&mut b.app, std::time::Instant::now());
            let out = b.ctx.run_ui(raw, |ui| app.frame(ui));
            let took = at.elapsed().as_secs_f64() * 1000.0;
            let sight = egui::Rect::from_min_size(egui::Pos2::ZERO, b.size);
            let l: Vec<(i32, i32, String)> = out.shapes.iter().filter_map(|c| if let egui::Shape::Text(t) = &c.shape { t.visual_bounding_rect().intersects(sight.intersect(c.clip_rect)).then(|| (t.pos.x.round() as i32, t.pos.y.round() as i32, t.galley.text().to_string())) } else { None }).collect();
            (l, took)
        };
        let (mut quick, mut whole, mut questions) = (vec![], vec![], std::collections::BTreeSet::new());
        for step in 0..40 {
            let up = if step < 30 { 1400.0 } else { -900.0 };
            let at = egui::pos2(200.0, 400.0);
            look(&mut b, vec![egui::Event::PointerMoved(at), egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, up), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() }]);
            for _ in 0..12 {
                look(&mut b, vec![]);
            }
            let (short, took) = look(&mut b, vec![]);
            quick.push(took);
            // the same picture with every piece laid out
            b.app.tx.as_mut().unwrap().high.clear();
            let (long, took) = look(&mut b, vec![]);
            whole.push(took);
            assert!(short.len() > 5, "nothing in sight at step {}", step);
            assert_eq!(short, long, "step {}", step);
            questions.extend(short.iter().filter(|x| x.2.starts_with("Question")).map(|x| x.2.clone()));
        }
        assert!(questions.len() > 20, "it did not scroll: {:?}", questions);
        quick.sort_by(f64::total_cmp);
        whole.sort_by(f64::total_cmp);
        println!("a long chat: {:.2} ms a picture, {:.2} with everything laid out", quick[20], whole[20]);
        assert!(quick[20] * 2.5 < whole[20], "{:.2} ms against {:.2}", quick[20], whole[20]);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// an answer that is being written: what a picture costs may not grow with the chat above it, or the words come out in jerks
    #[test]
    fn an_answer_costs_the_same_in_a_long_chat() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-write-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut cost = vec![];
        for (n, every) in [(2, false), (45, false), (45, true)] {
            let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chats").unwrap_or(0));
            let l: Vec<Value> = (0..n).flat_map(|n| [
                json!({"role": "user", "text": format!("Question {}: how do the bees find their way home when it rains?", n)}),
                json!({"role": "assistant", "blocks": [{"type": "text", "text": format!("Answer {}\n\n{}\n\n{}", n, "They know the way by the sun, by the smell and by what stands along it. ".repeat(1 + n % 7), CODE)}]}),
            ]).collect();
            let total = l.len();
            b.app.tx = Some(crate::talk::Talk::of(&talk(json!({"history": l, "total": total}))));
            b.app.go(Screen::Session("s-1".into()));
            b.rest();
            b.app.tx.as_mut().unwrap().on(&json!({"t": "working", "sid": "s-1", "on": true}));
            b.app.tx.as_mut().unwrap().on(&json!({"t": "msg_start", "sid": "s-1"}));
            // (how far the words above move from one picture to the next: not at all, or by a whole line)
            let (mut took, mut stood, mut moves) = (vec![], None::<f32>, vec![]);
            for k in 0..240 {
                if k % 3 == 0 {
                    b.app.tx.as_mut().unwrap().on(&json!({"t": "delta", "sid": "s-1", "delta": "the bees fly low "}));
                }
                if every {
                    b.app.tx.as_mut().unwrap().high.clear();
                }
                b.t += 1.0 / 60.0;
                let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, b.size)), time: Some(b.t), ..Default::default() };
                let (app, at) = (&mut b.app, std::time::Instant::now());
                let out = b.ctx.run_ui(raw, |ui| app.frame(ui));
                took.push(at.elapsed().as_secs_f64() * 1000.0);
                let begins = out.shapes.iter().find_map(|c| if let egui::Shape::Text(t) = &c.shape { t.galley.text().starts_with("the bees fly low").then_some(t.pos.y) } else { None });
                if let (Some(y), Some(was), true) = (begins, stood, k > 20) {
                    moves.push(was - y);
                }
                stood = begins;
            }
            moves.retain(|m| *m != 0.0);
            assert!(!moves.is_empty() && moves.len() < 40 && moves.iter().all(|m| (10.0..40.0).contains(m)), "a line at a time, and still in between: {:?}", moves);
            took.sort_by(f64::total_cmp);
            cost.push(took[120]);
            println!("{} questions{}: {:.2} ms a picture, nine of ten under {:.2}", n, if every { ", everything laid out" } else { "" }, took[120], took[216]);
        }
        assert!(cost[1] < cost[0] * 2.0 + 0.3, "{:?}", cost);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// an answer as a real one came in, on a phone's screen with its small dots: from one picture to the next no words go back or tremble,
    /// and the page above them stands still while a line fills and moves up by whole lines, at once
    #[test]
    fn nothing_trembles_while_an_answer_is_written() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-calm-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        const SAID: &str = "The hive has **three doors**, and each of them opens at its own hour. The first one is for the bees that bring water, the second for those that \
            carry pollen, and the third stays shut until the evening.\n\nHere is what I would change:\n\n- **The first door** opens too early. In the cold the bees stand in \
            front of it and wait, so let it follow `sunrise + 40` instead of a fixed hour.\n- The second one is fine as it is.\n- The third needs a **longer pause** between \
            two openings, because the late ones come back in small groups and not all at once.\n\n## The times\n\nWith these three numbers the whole day fits:\n\n\
            ```rust\nfn opens(door: usize, sunrise: u32) -> u32 {\n    match door {\n        0 => sunrise + 40,\n        1 => 9 * 60,\n        _ => 18 * 60,\n    }\n}\n```\n\n\
            Put it into `src/doors.rs` and call it once a minute. The rest of the program stays as it was, and the lamp over the third door can go, since nobody needs it \
            any more. If the evenings get shorter you only change the last number, and everything that depends on it follows by itself. Shall I also write a small test for \
            the days when the clock changes?";
        for (dots, a_second) in [(2.625f32, 60.0f64), (2.5, 120.0), (3.0, 60.0)] {
            let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chats").unwrap_or(0));
            // (a phone's screen is never a whole number of points high)
            b.size = egui::vec2(1080.0 / dots, 2340.0 / dots);
            let l: Vec<Value> = (0..6).flat_map(|n| [
                json!({"role": "user", "text": format!("Question {}: how do the bees find their way home when it rains?", n)}),
                json!({"role": "assistant", "blocks": [{"type": "text", "text": format!("Answer {}\n\n{}\n\n{}", n, "They know the way by the sun, by the smell and by what stands along it. ".repeat(1 + n), CODE)}]}),
            ]).collect();
            b.app.tx = Some(crate::talk::Talk::of(&talk(json!({"history": l, "total": 12}))));
            b.app.go(Screen::Session("s-1".into()));
            let mut inp = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, b.size)), ..Default::default() };
            inp.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(dots);
            let mut draw = |b: &mut Bench| {
                b.t += 1.0 / a_second;
                let raw = egui::RawInput { time: Some(b.t), ..inp.clone() };
                let app = &mut b.app;
                b.ctx.run_ui(raw, |ui| app.frame(ui)).shapes
            };
            for _ in 0..120 {
                draw(&mut b);
            }
            b.app.tx.as_mut().unwrap().on(&json!({"t": "working", "sid": "s-1", "on": true}));
            b.app.tx.as_mut().unwrap().on(&json!({"t": "msg_start", "sid": "s-1"}));
            // the pieces of the answer, each with the time it comes at
            let all: Vec<char> = SAID.chars().collect();
            let (mut from, mut at, mut pieces) = (0, b.t + 0.2, std::collections::VecDeque::new());
            for (gap, n) in crate::flow::REAL.iter().cycle() {
                at += *gap as f64 / 1000.0;
                let to = (from + n).min(all.len());
                pieces.push_back((at, all[from..to].iter().collect::<String>()));
                from = to;
                if to == all.len() {
                    break;
                }
            }
            // the rows in sight: their words, and where they stand, counted in the screen's dots
            type Rows = Vec<(String, f32, f32)>;
            // (what is being written, paragraph by paragraph: its first letters, and its rows)
            let paras = |l: &[egui::epaint::ClippedShape]| -> Vec<(String, Vec<String>)> {
                let texts = l.iter().filter_map(|c| if let egui::Shape::Text(t) = &c.shape { Some(&t.galley) } else { None });
                let said = SAID.replace("**", "").replace('`', "");
                texts.filter(|g| g.text().len() > 12 && said.contains(&g.text().chars().take(12).collect::<String>())).map(|g| (g.text().chars().take(12).collect(), g.rows.iter().map(|r| r.text().trim_end_matches('\u{200B}').to_string()).collect())).collect()
            };
            let rows = |l: &[egui::epaint::ClippedShape]| -> Rows {
                let texts = l.iter().filter_map(|c| if let egui::Shape::Text(t) = &c.shape { Some((t, c.clip_rect)) } else { None });
                texts.flat_map(|(t, clip)| t.galley.rows.iter().filter(move |r| clip.intersects(r.rect().translate(t.pos.to_vec2()))).map(|r| (r.text(), (t.pos.x + r.pos.x) * dots, (t.pos.y + r.pos.y) * dots)).collect::<Vec<_>>()).collect()
            };
            let (mut before, mut moves, mut end): (Rows, Vec<f32>, usize) = (vec![], vec![], 0);
            let mut wrote: Vec<(String, Vec<String>)> = vec![];
            let (mut apart, mut back, mut seen, mut swaps) = (0.0f32, 0.0f32, 0, vec![]);
            // where the lowest words of the answer stand, picture by picture
            let mut low = vec![];
            let words = SAID.replace("**", "").replace('`', "");
            while end < 60 {
                while pieces.front().is_some_and(|p| p.0 <= b.t) {
                    let p = pieces.pop_front().unwrap().1;
                    b.app.tx.as_mut().unwrap().on(&json!({"t": "delta", "sid": "s-1", "delta": p}));
                }
                end += pieces.is_empty() as usize;
                let shapes = draw(&mut b);
                let now = rows(&shapes);
                let of_it = now.iter().filter(|r| Some(r.0.trim_matches(|c: char| c.is_whitespace() || c == '\u{200B}')).is_some_and(|w| w.len() > 2 && words.contains(w)));
                low.extend(of_it.map(|r| r.2 / dots).reduce(f32::max));
                // (the page: long rows that stand in both pictures and nowhere twice)
                let same: Vec<f32> = before.iter().filter(|r| r.0.len() > 24 && before.iter().filter(|x| x.0 == r.0).count() == 1).filter_map(|r| {
                    let mut l = now.iter().filter(|x| x.0 == r.0);
                    let x = l.next().filter(|_| l.next().is_none())?;
                    Some(r.2 - x.2)
                }).collect();
                if same.len() > 1 {
                    let (low, high) = same.iter().fold((f32::MAX, f32::MIN), |a, d| (a.0.min(*d), a.1.max(*d)));
                    // (rows that move by different ways in one picture tremble against each other)
                    apart = apart.max(high - low);
                    back = back.max(-low);
                    if high != 0.0 {
                        moves.push(high / dots);
                    }
                    if std::env::var("OD_SHOW").is_ok() {
                        println!("{:.3} {:.2}", b.t, high / dots);
                    }
                    seen += 1;
                }
                // a row that is being written only gets longer: no word that stood there goes away again
                let is = paras(&shapes);
                for (key, rows) in &wrote {
                    if let Some((_, l)) = is.iter().find(|x| x.0 == *key) {
                        swaps.extend(rows.iter().zip(l).filter(|(a, b)| !b.starts_with(a.trim_end())).map(|(a, b)| (a.clone(), b.clone())));
                    }
                }
                wrote = is;
                before = now;
            }
            println!("{} dots a point, {} pictures a second: the page moves {} times in {} pictures, by {:.1?} points, rows apart by {:.2} dots, back by {:.2} dots, {:?}", dots, a_second, moves.len(), seen, moves, apart, back, swaps);
            // (a new line comes together with its room: no word stands lower than the last ones do in the end, not for one picture)
            let rest = *low.last().unwrap();
            let flash = low.iter().filter(|y| **y > rest + 1.0).count();
            println!("     the first words of a line too low for a picture: {} times, by {:.1} points at most", flash, low.iter().fold(0.0f32, |a, y| a.max(y - rest)));
            assert!(flash == 0, "{} pictures show words under the end", flash);
            assert!(seen > 200, "{}", seen);
            assert!(back < 0.01 && apart < 0.01, "back {} apart {}", back, apart);
            // (a line of words is 24; a heading and a box of code that begin together are the most)
            assert!(moves.len() > 8 && moves.len() * 8 < seen && moves.iter().all(|m| (10.0..90.0).contains(m)), "whole lines, and still in between: {:?} in {} pictures", moves, seen);
            assert!(swaps.is_empty(), "{:?}", swaps);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// "Delete" stands last in a chat's menu, and the question comes up in its place: a double tap there, wherever it lands, deletes nothing
    #[test]
    fn a_double_tap_on_delete_only_asks() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-twice-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let at = SCENES.iter().position(|(n, _)| *n == "chats").unwrap_or(0);
        let mut b = Bench::new(&dir, at);
        let (net, asked) = Net::open_ended();
        b.app.net = net;
        let mut hit = 0;
        for x in (24..390).step_by(20) {
            b.app.open_sheet(Sheet::Chat("s-1".into(), "Holiday photo page".into()));
            let y = b.controls().into_iter().find(|(n, _)| n == "Delete").expect("Delete").1.y;
            let p = egui::pos2(x as f32, y);
            let e = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            b.frame(vec![egui::Event::PointerMoved(p)]);
            b.frame(vec![e(true)]);
            b.frame(vec![e(false)]);
            hit += matches!(b.app.sheet, Some(Sheet::Ask(..))) as usize;
            b.frame(vec![e(true)]);
            b.frame(vec![e(false)]);
            b.rest();
            assert!(!asked.try_iter().any(|c| matches!(c, Cmd::Call { ref op, .. } if op == "chat_delete")), "deleted by a double tap at {}", x);
            b.app.sheet = None;
            b.rest();
        }
        assert!(hit > 15, "{}", hit);
        // and with a moment between the two it is deleted
        b.app.open_sheet(Sheet::Chat("s-1".into(), "Holiday photo page".into()));
        for name in ["Delete", "Yes, do it"] {
            let p = b.controls().into_iter().find(|(n, _)| n == name).expect(name).1;
            b.press(p);
        }
        assert!(asked.try_iter().any(|c| matches!(c, Cmd::Call { ref op, .. } if op == "chat_delete")));
    }
    /// a likely next message is asked for once when a chat is at its end, stands over the empty box, and a tap only puts it there
    #[test]
    fn a_suggested_message_is_taken_with_a_tap() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-suggest-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "aside").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let mut sent = || asked.try_iter().filter_map(|c| if let Cmd::Call { op, .. } = c { matches!(op.as_str(), "suggest" | "send").then_some(op) } else { None }).collect::<Vec<_>>();
        b.app.hear(9100, "working", json!({"on": true}));
        b.rest();
        sent();
        b.app.hear(9101, "working", json!({"on": false}));
        b.rest();
        assert_eq!(sent(), ["suggest"]);
        b.app.answer_as("suggest:s-1", json!({"text": null}));
        // (a long one stands there whole, on as many lines as it takes)
        let long = "Yes, plant those four beds first, then draw me a plan of the paths and tell me which seeds I still have to buy before spring";
        let (high, at_end) = b.app.stood;
        assert!(at_end);
        b.app.hear(9102, "suggest", json!({"text": long}));
        b.rest();
        b.rest();
        // (and does not cover the last words of the chat)
        assert!(b.app.stood.0 < high - 40.0 && b.app.stood.1, "{:?}, before {}", b.app.stood, high);
        let box_of = |b: &Bench| b.app.spots.borrow()["suggest"];
        assert!(box_of(&b).height() > 60.0 && box_of(&b).width() < 400.0, "{:?}", box_of(&b));
        b.app.hear(9103, "suggest", json!({"text": "Now add the garden"}));
        b.rest();
        assert_eq!(box_of(&b).height(), 40.0);
        let l = b.controls();
        let at = l.iter().find(|(n, _)| n == "Write: Now add the garden").unwrap_or_else(|| panic!("{:?}", l)).1;
        b.press(at);
        let l = b.controls();
        assert_eq!(b.app.drafts.get("sid:s-1").map(String::as_str), Some("Now add the garden"));
        assert!(sent().is_empty() && !l.iter().any(|(n, _)| n.starts_with("Write: ")), "{:?}", l);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a team's work that ended early: "Carry on" is one press and goes to the architect; own words take its place
    #[test]
    fn work_that_stopped_goes_on_with_one_press() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-halt-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "card-stopped").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let sent = || -> Vec<Value> { asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == "escalation_answer").then_some(args) } else { None }).collect() };
        let names = |b: &mut Bench| b.controls().into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        let l = names(&mut b);
        assert!(l.iter().any(|n| n == "Carry on") && l.iter().any(|n| n == "Open the chat") && !l.iter().any(|n| n == "Send answer"), "{:?}", l);
        // own words: they are what is sent then
        b.app.esc_text.insert("e-9".into(), "Leave the photos out.".into());
        let l = names(&mut b);
        assert!(l.iter().any(|n| n == "Send answer") && !l.iter().any(|n| n == "Carry on"), "{:?}", l);
        b.app.esc_text.clear();
        let at = b.controls().into_iter().find(|(n, _)| n == "Carry on").unwrap().1;
        b.press(at);
        assert_eq!(sent(), [json!({"pid": "p-1", "eid": "e-9", "text": "Carry on."})]);
        // (once: it is on its way)
        b.rest();
        assert!(!names(&mut b).iter().any(|n| n == "Carry on"));
        b.app.busy.clear();
        let at = b.controls().into_iter().find(|(n, _)| n == "Open the chat").unwrap().1;
        b.press(at);
        b.rest();
        assert!(b.app.screen == Screen::Session("s-1".into()) && b.app.sheet.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// something can be tried: "Good" is one press; "Change this" opens a box, and nothing goes before something is written
    #[test]
    fn what_can_be_tried_is_answered_with_one_press_or_a_sentence() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-try-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "try").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let sent = || -> Vec<Value> { asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == "escalation_answer").then_some(args) } else { None }).collect() };
        let at = |b: &mut Bench, name: &str| b.controls().into_iter().find(|(n, _)| n == name).map(|x| x.1);
        // (it waits for nobody)
        assert!(b.app.needs_count() == 0 && b.app.waiting_list().1.is_empty() && b.app.tries().len() == 1);
        let p = at(&mut b, "Change this").unwrap();
        b.press(p);
        b.rest();
        // (with nothing written there is nothing to send)
        assert!(at(&mut b, "Send").is_none() && at(&mut b, "Cancel").is_some() && at(&mut b, "Good").is_none() && sent().is_empty());
        b.app.esc_text.insert("e-7".into(), " Make it larger. ".into());
        // (a newer step comes under the same card: the words are about the one that was read)
        if let Some(n) = b.app.needs.as_mut() {
            n["escalations"][0]["rev"] = json!(6);
        }
        b.rest();
        let p = at(&mut b, "Send").unwrap();
        b.press(p);
        assert_eq!(sent(), [json!({"pid": "p-1", "eid": "e-7", "rev": 5, "text": "Make it larger."})]);
        b.app.busy.clear();
        b.app.esc_text.clear();
        b.rest();
        let p = at(&mut b, "Good").unwrap();
        b.press(p);
        assert_eq!(sent(), [json!({"pid": "p-1", "eid": "e-7", "rev": 6, "text": "Good"})]);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a press on a line of the timeline: what that one did
    #[test]
    fn a_line_of_the_timeline_leads_to_what_it_did() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-lane-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "timeline").unwrap());
        for (name, role) in [("What the coder did", "coder"), ("What the architect did", "")] {
            let l = b.controls();
            let at = l.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("{:?}", l)).1;
            b.press(at);
            b.rest();
            assert!(b.app.sheet == Some(Sheet::Role("p-1".into(), role.into())), "{}", name);
            b.app.sheet = None;
            b.rest();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// The dot asks the PC, the chat opens at that
    /// step with its line open and what it was, a finger moves the page from there on, and back leads to the timeline
    #[test]
    fn a_dot_of_the_timeline_leads_to_where_it_happened() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-dot-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "timeline").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        b.rest();
        let calls = || -> Vec<(String, String, Value)> { asked.try_iter().filter_map(|c| if let Cmd::Call { tag, op, args } = c { Some((tag, op, args)) } else { None }).collect() };
        calls();
        // the coder's tests that passed
        let at = b.app.spots.borrow()["dot:109"].center();
        b.press(at + egui::vec2(7.0, 3.0));
        b.rest();
        let c = calls();
        assert!(b.app.sheet.is_none() && c.iter().any(|(t, op, a)| t == "act:dot@p-1/109" && op == "timeline" && a["at"] == json!(109) && a["pid"] == json!("p-1")), "{:?}", c);
        b.app.answer_as("act:dot@p-1/109", json!({"sid": "s-1", "sub": null, "n": 109, "k": "fail", "say": "The tests failed here"}));
        b.rest();
        let c = calls();
        assert!(b.app.screen == Screen::Session("s-1".into()) && c.iter().any(|(_, op, a)| op == "transcript" && a["spot"] == json!({"pid": "p-1", "n": 109})), "{:?}", c);
        b.app.answer_as("transcript:s-1", spotted());
        for _ in 0..4 {
            b.rest();
        }
        let seen = |b: &mut Bench, w: &str| b.words().iter().find(|(t, _)| t.contains(w)).map(|x| x.1);
        let (say, out) = (seen(&mut b, "The tests failed here"), seen(&mut b, "3 of 9 lamps stay dark"));
        let all: Vec<String> = b.words().iter().map(|w| w.0.chars().take(24).collect()).collect();
        let y = say.unwrap_or_else(|| panic!("what it was stands there: {:?} {:?} {:?}", b.app.spot.as_ref().map(|x| (x.came, b.t)), b.app.stood, all)).center().y;
        assert!((150.0..760.0).contains(&y) && out.is_some(), "{:?} {:?}", say, out);
        // later the light is out, and the page still stands there
        b.t += 8.0;
        b.rest();
        assert!((seen(&mut b, "The tests failed here").unwrap().center().y - y).abs() < 2.0);
        // the phone slept: the chat is read again, with the place, which lies elsewhere by now. The words stand there, and nobody is taken along
        calls();
        b.app.load();
        assert!(calls().iter().any(|(_, op, a)| op == "transcript" && a["spot"]["n"] == json!(109)));
        let mut v = spotted();
        v["history"].as_array_mut().unwrap().drain(1..10);
        let was = b.app.tx.as_ref().unwrap().here.unwrap();
        b.app.answer_as("transcript:s-1", v);
        b.rest();
        assert!(b.app.spot.is_some() && b.app.tx.as_ref().unwrap().here == Some(was - 9), "{:?} {}", b.app.tx.as_ref().unwrap().here, was);
        // and so while the chat goes on below
        for n in 0..700 {
            b.app.tx.as_mut().unwrap().on(&json!({"t": "notice", "sid": "s-1", "text": format!("line {}", n)}));
        }
        assert_eq!(b.app.tx.as_ref().unwrap().here, Some(was - 9));
        // (an answer that comes after another page was opened takes nobody along)
        b.app.go(Screen::Session("s-2".into()));
        b.app.answer_as("act:dot@p-1/109", json!({"sid": "s-1", "sub": null, "n": 109, "k": "fail", "say": "x"}));
        assert!(b.app.screen == Screen::Session("s-2".into()) && b.app.spot.is_none());
        b.app.go_back();
        b.rest();
        b.app.go_back();
        b.rest();
        assert!(b.app.screen == Screen::Timeline("p-1".into()) && b.app.spot.is_none());
        // one that is gone, or lies too far back, says so
        for (far, say) in [(false, "not in this chat"), (true, "further back")] {
            b.app.toast = None;
            b.app.answer_as("act:dot@p-1/109", json!({"sid": "s-1", "sub": null, "n": 109, "k": "tool", "say": ""}));
            b.app.answer_as("transcript:s-1", talk(json!({"far": far, "history": [{"role": "user", "text": "Hello"}]})));
            b.rest();
            assert!(b.app.toast.as_ref().is_some_and(|t| t.0.contains(say)) && b.app.spot.is_none(), "{:?}", b.app.toast);
            b.app.go_back();
            b.rest();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// Two fingers bring it closer, one moves it sideways, the
    /// page stands still meanwhile, no line opens for it, the PC is asked for the dots of that part, and one press shows the whole run again
    #[test]
    fn two_fingers_bring_the_timeline_closer() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-part-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "timeline").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        b.app.part_new = None;
        b.rest();
        let end = 412.0;
        let parts = || -> Vec<(f64, f64)> {
            asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == "timeline").then(|| (args["part"][0].as_f64().unwrap(), args["part"][1].as_f64().unwrap())) } else { None }).collect()
        };
        parts();
        let lane = |b: &mut Bench| b.controls().into_iter().find(|(n, _)| n == "What the coder did").expect("the coder's line").1;
        let c = lane(&mut b);
        let touch = |id: u64, phase, x: f32| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(id), phase, pos: egui::pos2(x, c.y), force: None };
        let (go, first) = (|x: f32, y: f32| egui::Event::PointerMoved(egui::pos2(x, y)), |x: f32, y: f32, pressed| egui::Event::PointerButton { pos: egui::pos2(x, y), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        let (start, moves, gone) = (egui::TouchPhase::Start, egui::TouchPhase::Move, egui::TouchPhase::End);
        b.frame(vec![touch(1, start, c.x - 30.0), go(c.x - 30.0, c.y), first(c.x - 30.0, c.y, true)]);
        b.frame(vec![touch(2, start, c.x + 30.0)]);
        for n in 1..=4 {
            let d = 30.0 + 15.0 * n as f32;
            b.frame(vec![touch(1, moves, c.x - d), go(c.x - d, c.y), touch(2, moves, c.x + d)]);
        }
        assert!(parts().is_empty(), "the PC is asked before the fingers are gone");
        b.frame(vec![touch(2, gone, c.x + 90.0)]);
        b.frame(vec![touch(1, gone, c.x - 90.0), first(c.x - 90.0, c.y, false), egui::Event::PointerGone]);
        b.rest();
        let (from, to) = b.app.part.of(end);
        assert!((end / 3.4..end / 2.6).contains(&(to - from)) && ((from + to) / 2.0 - end / 2.0).abs() < 12.0, "three times as close, around the middle: {} to {}", from, to);
        assert!(b.app.sheet.is_none(), "no line was pressed");
        assert_eq!(lane(&mut b).y, c.y, "the page stood still");
        assert_eq!(parts(), [(from, to)], "asked once for this part");
        // one finger to the left: later. Hardly down, so the page does not move
        b.frame(vec![go(c.x + 60.0, c.y), first(c.x + 60.0, c.y, true)]);
        for n in 1..=4 {
            b.frame(vec![go(c.x + 60.0 - 20.0 * n as f32, c.y + n as f32)]);
        }
        b.frame(vec![first(c.x - 20.0, c.y + 4.0, false)]);
        b.rest();
        let (later, _) = b.app.part.of(end);
        assert!(later > from + 8.0 && b.app.sheet.is_none(), "{} -> {}", from, later);
        assert_eq!((lane(&mut b).y, parts().len()), (c.y, 1));
        // a press is still a press
        b.press(c);
        b.rest();
        assert!(b.app.sheet == Some(Sheet::Role("p-1".into(), "coder".into())));
        b.app.sheet = None;
        b.rest();
        // the whole run again
        let at = b.controls().into_iter().find(|(n, _)| n == "Whole run").expect("the way back").1;
        b.press(at);
        b.rest();
        assert!(!b.app.part.on() && parts() == [(0.0, 0.0)] && b.controls().iter().all(|(n, _)| n != "Whole run"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// Its card opens it, and saves it with the arrow beside
    #[test]
    fn a_page_that_was_made_opens_from_its_card() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-pagefile-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-page-file").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        b.rest();
        let names: Vec<String> = b.controls().into_iter().map(|c| c.0).collect();
        let at = |b: &mut Bench, n: &str| b.controls().into_iter().find(|c| c.0 == n).map(|c| c.1);
        let open = at(&mut b, "Open art-preview.html").unwrap_or_else(|| panic!("{:?}", names));
        b.press(open);
        b.rest();
        let c: Vec<(String, Value)> = asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { Some((op, args)) } else { None }).collect();
        assert!(c.iter().any(|(op, a)| op == "page" && a["id"] == json!("made-w1") && a["sid"] == json!("s-1")), "{:?}", c);
        let save = at(&mut b, "Save index.html").unwrap_or_else(|| panic!("{:?}", names));
        b.press(save);
        b.rest();
        let c: Vec<(String, Value)> = asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { Some((op, args)) } else { None }).collect();
        assert!(c.iter().any(|(op, a)| op == "file" && a["made"] == json!("w2")), "{:?}", c);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// everything a role did is one press away, not only the last pieces: each with its chat
    #[test]
    fn a_role_leads_to_everything_it_did() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-did-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "role").unwrap());
        let at = b.controls().into_iter().find(|(n, _)| n == "Everything it did").expect("the way there").1;
        b.press(at);
        b.rest();
        assert!(b.app.screen == Screen::Set("p:subs:coder".into(), "p-1".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// what the PC asks before it does something is asked here once, with the PC's own word for yes, and yes sends the same request
    /// again. (The answers are those of src\phonework.rs, `phone_work_do`)
    #[test]
    fn a_question_is_asked_once_and_yes_goes_through() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-ask-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "changes").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let press = |b: &mut Bench, name: &str| {
            let at = b.controls().into_iter().filter(|(n, _)| n == name).map(|x| x.1).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap_or_else(|| panic!("no {}", name));
            b.press(at);
            b.rest();
        };
        let sent = || -> Vec<Value> {
            asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == "work_do").then_some(args) } else { None }).collect()
        };
        let yes_says = |b: &mut Bench| b.controls().into_iter().map(|(n, _)| n).filter(|n| n != "No").collect::<Vec<_>>();
        // Reject asks by itself, so the PC is told that this was the yes
        press(&mut b, "Reject");
        assert!(sent().is_empty());
        press(&mut b, "Yes, do it");
        assert_eq!(sent(), [json!({"pid": "p-1", "id": "7", "do": "reject", "yes": true})]);
        b.app.answer_as("act:work@p-1|7", json!({"toast": "Thrown away: Photos open large when pressed"}));
        b.rest();
        assert!(b.app.sheet.is_none());
        // Push found something
        press(&mut b, "Push");
        assert_eq!(sent(), [json!({"pid": "p-1", "id": "", "do": "push"})]);
        let again = |id: &str, go: &str| json!({"pid": "p-1", "id": id, "do": go, "text": ""});
        b.app.answer_as("act:push@p-1", json!({"ask": "notes.txt holds what looks like a GitHub token (ghp_****2A).", "button": "Push anyway", "again": again("", "push")}));
        assert_eq!(yes_says(&mut b), ["Push anyway"]);
        press(&mut b, "Push anyway");
        assert_eq!(sent(), [json!({"pid": "p-1", "id": "", "do": "push", "text": "", "yes": true})]);
        b.app.answer_as("act:push@p-1", json!({"toast": "Pushed anyway to GitHub"}));
        b.rest();
        assert!(b.app.sheet.is_none());
        // a pull request is of a piece of work, not of the folder; its question brings no word of its own
        press(&mut b, "Pull request");
        assert_eq!(sent(), [json!({"pid": "p-1", "id": "7", "do": "pull_request"})]);
        b.app.answer_as("act:work@p-1|7", json!({"ask": "Nothing was pushed: .env is a kind of file that holds keys.", "again": again("7", "pull_request")}));
        assert_eq!(yes_says(&mut b), ["Yes, do it"]);
        press(&mut b, "No");
        assert!(sent().is_empty() && b.app.sheet.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a model whose maker is not in the project yet: the question stands first, and the yes sends the same choice again
    #[test]
    fn a_maker_is_let_in_with_one_press() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-letin-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let open = |n: &str| {
            let mut b = Bench::new(&dir, SCENES.iter().position(|(s, _)| *s == n).unwrap());
            let (net, asked) = crate::net::Net::open_ended();
            b.app.net = net;
            b.rest();
            (b, asked)
        };
        let press = |b: &mut Bench, name: &str| {
            let l = b.controls();
            let at = l.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {} among {:?}", name, l)).1;
            b.press(at);
            b.rest();
        };
        let sent = |asked: &std::sync::mpsc::Receiver<Cmd>, what: &str| -> Vec<Value> { asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == what).then_some(args) } else { None }).collect() };
        let (mut b, asked) = open("home");
        let q = |op: &str, again: Value| json!({"ask": "Let ChatGPT into \"Family site\"?\n\nGPT-6.3 Astra is a model of OpenAI.", "button": "Let it in", "op": op, "again": again});
        // for a role, on the Team page
        b.app.on_done("team@p-1", &q("team_set", json!({"seen": "m1", "pid": "p-1", "role": "judge", "model": {"provider": "codex", "id": "astra"}})));
        b.rest();
        press(&mut b, "Let it in");
        assert_eq!(sent(&asked, "team_set"), [json!({"pid": "p-1", "role": "judge", "model": {"provider": "codex", "id": "astra"}, "seen": "m1", "yes": true})]);
        // for an open chat: until the yes it is on the model from before
        let (mut b, asked) = open("chat-end");
        let was = b.app.tx.as_ref().and_then(|t| t.model.clone());
        b.app.tx.as_mut().unwrap().model = Some(Model { provider: "codex".into(), id: "astra".into(), label: "GPT-6.3 Astra".into(), ..Default::default() });
        b.app.answer_as("set:s-1", q("chat_set", json!({"seen": "m2", "sid": "s-1", "asks": true, "model": {"provider": "codex", "id": "astra"}})));
        b.rest();
        assert!(sent(&asked, "transcript").len() + sent(&asked, "watch").len() > 0, "the chat is read again");
        press(&mut b, "Let it in");
        assert_eq!(sent(&asked, "chat_set"), [json!({"sid": "s-1", "asks": true, "model": {"provider": "codex", "id": "astra"}, "seen": "m2", "yes": true})]);
        b.app.answer_as("act:chatset@s-1", json!({"sid": "s-1", "model": {"provider": "codex", "id": "astra", "label": "GPT-6.3 Astra"}, "thinking": "high", "levels": ["high"]}));
        assert!(b.app.tx.as_ref().is_some_and(|t| t.model != was && t.model.as_ref().is_some_and(|m| m.label == "GPT-6.3 Astra")));
        // a new chat: with "No" its words and files are where they were, with the yes they go
        let (mut b, asked) = open("home");
        let words = "Make the house blue";
        let ask = |b: &mut Bench| {
            b.app.act("new@pid:p-1", "chat_new", json!({"text": words, "pid": "p-1"}));
            b.app.file_ids("new@pid:p-1", "pid:p-1", words);
            b.app.answer_as("act:new@pid:p-1", q("chat_new", json!({"seen": "m3", "pid": "p-1", "text": words, "asks": true})));
            b.rest();
        };
        ask(&mut b);
        assert_eq!(b.app.drafts.get("pid:p-1").map(String::as_str), Some(words));
        press(&mut b, "No");
        assert_eq!(b.app.drafts.get("pid:p-1").map(String::as_str), Some(words));
        b.app.drafts.clear();
        ask(&mut b);
        sent(&asked, "chat_new");
        press(&mut b, "Let it in");
        let mut l = sent(&asked, "chat_new");
        // (each message has a number of its own)
        assert!(l.iter_mut().all(|a| a.as_object_mut().unwrap().remove("once").is_some()));
        assert_eq!(l, [json!({"pid": "p-1", "text": words, "asks": true, "seen": "m3", "yes": true})]);
        assert!(b.app.drafts.get("pid:p-1").is_none());
        // the card of the architect that asks for the same
        let c = json!({"tool": "team_plan", "input": {"what": "Let ChatGPT into this project?", "letIn": "ChatGPT", "pid": "p-1", "body": "x"}});
        assert_eq!(views::card_title(&c), "Let ChatGPT into this project?");
    }
    /// the settings: a press goes to the PC once, what it refused goes back to what it was, what stops something asks first, and what
    /// cannot be brought back wants two taps
    #[test]
    fn the_settings_do_what_is_pressed() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-set-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let at = |n: &str| SCENES.iter().position(|(x, _)| *x == n).unwrap();
        let open = |n: &str| {
            let mut b = Bench::new(&dir, at(n));
            let (net, asked) = crate::net::Net::open_ended();
            b.app.net = net;
            (b, asked)
        };
        let press = |b: &mut Bench, name: &str| {
            let l = b.controls();
            let at = l.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {} among {:?}", name, l)).1;
            b.press(at);
            b.rest();
        };
        let sent = |asked: &std::sync::mpsc::Receiver<Cmd>, what: &str| -> Vec<Value> {
            asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == what).then_some(args) } else { None }).collect()
        };
        let (mut b, asked) = open("settings");
        // (its last lines, in sight)
        let short = b.app.sets["|"]["items"].as_array().unwrap().iter().rev().take(3).rev().cloned().collect::<Vec<_>>();
        b.app.answer_as("setp:|", json!({"title": "Settings", "items": short}));
        let on = |b: &Bench| b.app.sets["|"]["items"].as_array().unwrap().iter().find(|i| i["key"] == json!("all")).unwrap()["on"].clone();
        press(&mut b, "Show all options");
        assert_eq!(sent(&asked, "set_do"), [json!({"page": "", "pid": "", "key": "all", "value": true})]);
        assert_eq!(on(&b), json!(true), "it moves under the finger");
        b.app.on_reply("act:setdo@|".into(), Err("not now".into()));
        assert_eq!(sent(&asked, "set_page"), [json!({"page": "", "pid": ""})], "the PC is asked how it really is");
        {
            // a project goes: only after its question, and then every page of it with it
            let (mut p, asked) = open("project-settings");
            let l = p.app.sets["p:|p-1"]["items"].as_array().unwrap().iter().rev().take(2).rev().cloned().collect::<Vec<_>>();
            p.app.answer_as("setp:p:|p-1", json!({"title": "Project settings", "items": l}));
            press(&mut p, "Delete this project");
            assert_eq!(sent(&asked, "set_do"), [json!({"page": "p:", "pid": "p-1", "key": "delete", "value": null})]);
            p.app.scene(SCENES.iter().position(|x| x.0 == "project-delete").unwrap());
            p.rest();
            press(&mut p, "Delete");
            assert_eq!(sent(&asked, "set_do"), [json!({"page": "p:", "pid": "p-1", "key": "delete", "value": null, "seen": "m1", "yes": true})]);
            assert!(p.app.project("p-1").is_some());
            p.app.on_done("setdo@p:|p-1", &json!({"gone": "p-1", "page": null, "say": "\"Family site\" is deleted. Its folder is still there."}));
            assert!(p.app.screen == Screen::Home && p.app.back.is_empty() && p.app.project("p-1").is_none() && !p.app.sets.contains_key("p:|p-1"));
            // one that went at the PC while it is open here
            let (mut p, _asked) = open("project-settings");
            p.app.go_root(Screen::Project("p-1".into()));
            let mut l = p.app.projects.clone().unwrap();
            l["list"].as_array_mut().unwrap().retain(|x| x["id"] != json!("p-1"));
            p.app.answer_as("projects", l);
            assert!(p.app.screen == Screen::Home);
        }

        press(&mut b, "Colours, Vabrik, dark");
        assert!(b.app.screen == Screen::Colours);

        // a palette is worn at once, and taken off again when the PC did not take it
        let was = crate::theme::look();
        press(&mut b, "Kyoto dusk");
        let l = sent(&asked, "look_set");
        assert_eq!((l.len(), &l[0]["look"]["palette"]), (1, &json!("kyoto-dusk")));
        assert_ne!(crate::theme::look(), was);
        b.app.on_reply("act:look".into(), Err("not now".into()));
        assert_eq!(crate::theme::look(), was);

        // "Find a setting": by its name or another word for it; one that only the PC has says so and leads nowhere
        let (mut b, _asked) = open("settings-find");
        let here = |b: &mut Bench| b.controls().into_iter().map(|c| c.0).collect::<Vec<_>>();
        let l = here(&mut b);
        assert!(l.iter().any(|n| n == "How full your plans are") && !l.iter().any(|n| n.starts_with("Accounts, ")), "{:?}", l);
        press(&mut b, "How full your plans are");
        assert!(b.app.screen == Screen::Set("accounts".into(), "".into()) && b.app.set_find.is_empty() && b.app.set_open.contains("accounts|"));
        // what is rarely needed stands behind one line, which opens it
        let (mut b, asked) = open("permissions");
        assert!(!here(&mut b).iter().any(|n| n.starts_with("Models may git commit")));
        press(&mut b, "More options");
        assert!(here(&mut b).iter().any(|n| n.starts_with("Models may git commit")));
        // ... and what never asks wants a second tap
        press(&mut b, "Auto+");
        assert!(sent(&asked, "set_do").is_empty());
        press(&mut b, "Edits");
        assert_eq!(sent(&asked, "set_do"), [json!({"page": "permissions", "pid": "", "key": "free", "value": "edits"})]);
        // a PC from before: the app's own lines stand around what it says
        let (mut b, _asked) = open("settings-before");
        let l = here(&mut b);
        assert!(l.iter().any(|n| n == "Colours, Vabrik, dark") && l.iter().any(|n| n.starts_with("Connection and notifications")), "{:?}", l);

        // model mode: what would stop is said, and only the yes goes on
        let (mut b, asked) = open("models-ask");
        press(&mut b, "Stop it and turn on");
        assert_eq!(sent(&asked, "set_do"), [json!({"page": "models", "key": "mode", "value": true, "seen": "x", "yes": true})]);
        let (mut b, asked) = open("models-ask");
        press(&mut b, "No");
        assert!(sent(&asked, "set_do").is_empty() && b.app.sheet.is_none());
        // while it is switched, it cannot be pressed again
        let (mut b, asked) = open("models-going");
        press(&mut b, "Model mode");
        assert!(sent(&asked, "set_do").is_empty());

        // two taps
        let (mut b, asked) = open("models");
        press(&mut b, "Stop it");
        assert!(sent(&asked, "set_do").is_empty());
        press(&mut b, "Tap again");
        assert_eq!(sent(&asked, "set_do"), [json!({"page": "models", "pid": "", "key": "stop", "value": null})]);

        // (a double tap is one tap: it only asks)
        let (mut b, asked) = open("models");
        let at = b.controls().into_iter().find(|(n, _)| n == "Stop it").unwrap().1;
        let e = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        b.frame(vec![egui::Event::PointerMoved(at)]);
        for on in [true, false, true, false] {
            b.frame(vec![e(on)]);
        }
        b.rest();
        assert!(sent(&asked, "set_do").is_empty());
        press(&mut b, "Tap again");
        assert_eq!(sent(&asked, "set_do").len(), 1);

        // a model is deleted with two taps, and the second one says how much goes
        let (mut b, asked) = open("updates-models");
        let top = b.controls().into_iter().filter(|(n, _)| n == "Delete").map(|x| x.1).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        b.press(top);
        b.rest();
        assert!(sent(&asked, "set_do").is_empty());
        press(&mut b, "Yes, delete 19.2 GB");
        assert_eq!(sent(&asked, "set_do"), [json!({"page": "updates", "pid": "", "key": "away:a1", "value": null})]);
        // the button of a file says whether it is here; one that is in the list has none
        let (mut b, asked) = open("add-model");
        let l: Vec<String> = b.controls().into_iter().map(|(n, _)| n).collect();
        assert!(l.iter().any(|n| n == "Set up, already here") && l.iter().any(|n| n == "Download 15.6 GB and set up") && l.iter().filter(|n| n.contains("et up")).count() == 2, "{:?}", l);
        press(&mut b, "Set up, already here");
        press(&mut b, "Tap again to start");
        assert_eq!(sent(&asked, "set_do"), [json!({"page": "own", "pid": "", "key": "take:0", "value": null})]);

        // a new project: the architect sets up the team, at the cost chosen here; or the person does it later
        let (mut b, asked) = open("new-project");
        press(&mut b, "Best");
        // (it is led by the model of the box, and says so)
        let lead = b.app.pick().unwrap();
        let (model, level) = (json!({"provider": lead.model.provider, "id": lead.model.id}), lead.thinking.clone());
        assert!(!lead.model.id.is_empty() && !level.is_empty());
        press(&mut b, "Create");
        assert_eq!(sent(&asked, "project_new"), [json!({"name": "Photo quiz", "aim": "best", "model": model, "thinking": level})]);
        let (mut b, asked) = open("new-project");
        press(&mut b, "The architect sets up the team");
        press(&mut b, "Create");
        assert_eq!(sent(&asked, "project_new"), [json!({"name": "Photo quiz", "model": model, "thinking": level})]);

        // a choice, and words
        let (mut b, asked) = open("pick");
        press(&mut b, "Only when I say so");
        assert_eq!(sent(&asked, "set_do"), [json!({"page": "updates", "pid": "", "key": "set:when", "value": "ask"})]);
        let (mut b, asked) = open("words");
        assert!(!b.controls().iter().any(|(n, _)| n == "Save"), "nothing was changed, so there is nothing to save");
        b.app.field = "The photos are in media/2026.".into();
        b.rest();
        press(&mut b, "Save");
        assert_eq!(sent(&asked, "set_do"), [json!({"page": "p:memory", "pid": "p-1", "key": "fact:1", "value": "The photos are in media/2026."})]);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a command that is touched goes to the PC, one with words of its own waits for them, and what comes back opens the right thing
    #[test]
    fn a_command_goes_to_the_pc_and_opens_what_it_is_about() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-cmd-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let open = |n: &str| {
            let mut b = Bench::new(&dir, SCENES.iter().position(|(x, _)| *x == n).unwrap());
            let (net, asked) = crate::net::Net::open_ended();
            b.app.net = net;
            (b, asked)
        };
        let press = |b: &mut Bench, name: &str| {
            let l = b.controls();
            let at = l.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("no {} among {:?}", name, l)).1;
            b.press(at);
            b.rest();
        };
        let sent = |asked: &std::sync::mpsc::Receiver<Cmd>, what: &str| -> Vec<Value> {
            asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == what).then_some(args) } else { None }).collect()
        };
        let (mut b, asked) = open("commands");
        assert!(!b.controls().iter().any(|(n, _)| n.starts_with("/max")), "only what fits is there");
        press(&mut b, "/copy");
        assert_eq!(sent(&asked, "command"), [json!({"sid": "s-1", "text": "/copy"})]);
        assert_eq!(b.app.drafts.get("sid:s-1").map(String::as_str).unwrap_or(""), "");
        // refused: the words are back
        b.app.on_reply("act:command@sid:s-1".into(), Err("not now".into()));
        assert_eq!(b.app.drafts["sid:s-1"], "/copy");
        // one that takes words waits for them, and its rows are gone
        b.app.drafts.insert("sid:s-1".into(), "/com".into());
        b.rest();
        press(&mut b, "/compact");
        assert_eq!(b.app.drafts["sid:s-1"], "/compact ");
        assert!(sent(&asked, "command").is_empty() && !b.controls().iter().any(|(n, _)| n.starts_with("/compact")));
        b.app.drafts.insert("sid:s-1".into(), "/context".into());
        b.rest();
        press(&mut b, "Send");
        assert_eq!(sent(&asked, "command"), [json!({"sid": "s-1", "text": "/context"})]);
        b.app.on_reply("act:command@sid:s-1".into(), Ok(json!({"show": "context", "rest": ""})));
        assert!(b.app.screen == Screen::Set("room:s-1".into(), "".into()));
        // words for the model go out as a message
        b.app.go_back();
        b.app.on_reply("act:command@sid:s-1".into(), Ok(json!({"send": "Explain it to me."})));
        assert_eq!(sent(&asked, "send").iter().map(|a| a["text"].clone()).collect::<Vec<_>>(), [json!("Explain it to me.")]);
        // the flame is on every page while the PC is in max mode
        let flame = |b: &mut Bench| b.controls().iter().any(|(n, _)| n == "Max mode is on");
        b.rest();
        assert!(!flame(&mut b));
        b.app.on_event(json!({"ev": "look", "look": {"max": true}}));
        for s in [Screen::Session("s-1".into()), Screen::Home, Screen::Project("p-1".into()), Screen::Pc] {
            b.app.go(s);
            b.rest();
            assert!(flame(&mut b));
        }
        press(&mut b, "Max mode is on");
        assert!(b.app.screen == Screen::Set("max".into(), "".into()));
        b.app.on_event(json!({"ev": "look", "look": {"max": false}}));
        b.rest();
        assert!(!flame(&mut b));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a project is paused from its page, the page says so, and Resume lets it go on. A PC from before has no such button
    #[test]
    fn a_project_is_paused_and_goes_on() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-pause-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(x, _)| *x == "chat-start").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let sent = |asked: &std::sync::mpsc::Receiver<Cmd>, what: &str| -> Vec<Value> {
            asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == what).then_some(args) } else { None }).collect()
        };
        let has = |b: &mut Bench, w: &str| b.controls().iter().any(|(n, _)| n == w);
        let press = |b: &mut Bench, name: &str| {
            let l = b.controls();
            let at = l.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("no {} among {:?}", name, l)).1;
            b.press(at);
            b.rest();
        };
        b.app.go(Screen::Project("p-1".into()));
        b.rest();
        press(&mut b, "Pause");
        assert_eq!(b.app.sheet, Some(Sheet::Pause("p-1".into())));
        press(&mut b, "Right away");
        assert_eq!(sent(&asked, "pause"), [json!({"pid": "p-1", "how": "now"})]);
        let mut l = projects();
        l["list"][0]["paused"] = json!("Paused since 11:02. It goes on today at 11:30.");
        b.app.on_reply("act:pause".into(), Ok(json!({"pid": "p-1"})));
        b.app.on_reply("projects".into(), Ok(l));
        b.rest();
        assert!(!has(&mut b, "Pause") && has(&mut b, "Resume"));
        press(&mut b, "Resume");
        assert_eq!(sent(&asked, "pause").last(), Some(&json!({"pid": "p-1", "how": "go"})));
        b.app.on_reply("act:pause".into(), Ok(json!({"pid": "p-1"})));
        b.app.on_reply("projects".into(), Ok(projects()));
        b.rest();
        assert!(has(&mut b, "Pause") && !has(&mut b, "Resume"));
        let up = b.app.conn.clone();
        if let Conn::Up { can, .. } = &mut b.app.conn {
            can.retain(|x| x != "pause");
        }
        b.rest();
        assert!(!has(&mut b, "Pause"));
        b.app.conn = up;
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// from the top of a chat: its project, its context and what its project has are one or two presses away. While the PC is not there,
    /// its name says so; and a PC that does not say how full a chat is leaves no ring
    #[test]
    fn the_top_of_a_chat_leads_to_its_project_and_its_context() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-top-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(x, _)| *x == "chat-start").unwrap());
        let (net, _asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let has = |b: &mut Bench, w: &str| b.controls().iter().any(|(n, _)| n == w);
        let press = |b: &mut Bench, name: &str| {
            let l = b.controls();
            let at = l.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {} among {:?}", name, l)).1;
            b.press(at);
            b.rest();
        };
        let chat = Screen::Session("s-1".into());
        let (name, dots) = ("Holiday photo page, Family site", "What can be done with this chat");
        press(&mut b, name);
        assert!(b.app.screen == Screen::Project("p-1".into()));
        b.app.go_back();
        b.rest();
        assert!(b.app.screen == chat);
        press(&mut b, "Context, 41% full");
        assert!(b.app.screen == Screen::Set("room:s-1".into(), "".into()));
        b.app.go_back();
        b.rest();
        for (t, to) in [("Project", Screen::Project("p-1".into())), ("Weaves, 1 new", Screen::Pages("p-1".into())), ("Changes, 2 new", Screen::Changes("p-1".into())), ("Board", Screen::Board("p-1".into())), ("Team", Screen::Team("p-1".into())), ("Context", Screen::Set("room:s-1".into(), "".into()))] {
            press(&mut b, dots);
            press(&mut b, t);
            assert!(b.app.screen == to, "{}", t);
            b.app.go_back();
            b.rest();
            assert!(b.app.screen == chat && b.app.sheet.is_none(), "{}", t);
        }
        // the ring follows the work, and a message to another chat does not move it
        b.app.on_event(json!({"ev": "tx", "e": {"t": "ctx", "sid": "s-2", "tokens": 1, "window": 100}}));
        b.app.on_event(json!({"ev": "tx", "e": {"t": "ctx", "sid": "s-1", "tokens": 90_000, "window": 100_000}}));
        b.rest();
        assert!(has(&mut b, "Context, 90% full"));
        // no link: said under the name, and a press leads to the PC
        let up = std::mem::replace(&mut b.app.conn, Conn::Down("no answer".into()));
        b.rest();
        press(&mut b, "Holiday photo page, Not connected");
        assert!(b.app.screen == Screen::Pc);
        b.app.go_back();
        b.app.conn = up;
        // a chat of its own, on a PC from before: its name opens what can be done with it
        let mut v = talk(json!({}));
        (v["sid"], v["ctx"], v["project"], v["title"]) = (json!("s-4"), Value::Null, Value::Null, json!("make a small game"));
        b.app.go(Screen::Session("s-4".into()));
        b.app.tx = Some(Talk::of(&v));
        b.rest();
        assert!(!b.controls().iter().any(|(n, _)| n.starts_with("Context")) && has(&mut b, dots));
        press(&mut b, "make a small game");
        assert!(matches!(&b.app.sheet, Some(Sheet::Chat(id, _)) if id == "s-4") && !has(&mut b, "Project") && !has(&mut b, "Changes"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a press on a model of a project's graph opens its chat: the architect's, a worker's while it runs. A worker's is for
    /// reading: no box to write in, nothing to rename or delete, and ways to the chat and to the report
    #[test]
    fn a_model_in_the_graph_opens_its_chat() {
        let dir = std::env::temp_dir().join(format!("vabrik-crew-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "project").unwrap());
        let press = |b: &mut Bench, name: &str| {
            let l = b.controls();
            let at = l.iter().find(|(n, _)| n.starts_with(name)).unwrap_or_else(|| panic!("no \"{}\" among {:?}", name, l)).1;
            b.press(at);
            b.rest();
        };
        let home = Screen::Project("p-1".into());
        assert!(b.app.screen == home);
        press(&mut b, "Architect, ");
        assert!(b.app.screen == Screen::Session("s-1".into()) && b.app.has_box());
        b.app.go_back();
        b.rest();
        press(&mut b, "Coder, ");
        // (nothing of it is here yet, and there is no box already)
        assert!(b.app.screen == Screen::Session("s-9".into()) && !b.app.has_box());
        let mut v = talk(json!({}));
        (v["sid"], v["title"], v["project"], v["projectName"]) = (json!("s-9"), json!("Coder"), json!("p-1"), json!("Family site"));
        v["worker"] = json!({"id": "sub-1", "status": "done", "parent": "s-1"});
        b.app.answer_as("transcript:s-9", v);
        b.app.workers.clear();
        b.rest();
        let names: Vec<String> = b.controls().into_iter().map(|(n, _)| n).collect();
        assert!(!b.app.has_box() && !b.app.tx.as_ref().unwrap().wants && !names.iter().any(|n| n.starts_with("What can be done") || n.starts_with("Context")), "{:?}", names);
        press(&mut b, "The architect's chat");
        assert!(b.app.screen == Screen::Session("s-1".into()));
        b.app.go_back();
        b.rest();
        // one that has not begun has no chat: its page says what it was asked
        b.app.open_worker("p-1", &json!({"id": "sub-2", "sid": null}));
        assert!(b.app.screen == Screen::Set("p:sub:sub-2".into(), "p-1".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// an app that is older than the PC's Vabrik says so on its first page, and takes the right one from the PC. One that fits says nothing there
    #[test]
    fn an_app_that_is_not_the_right_one_says_so_and_takes_it_from_the_pc() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-fit-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(x, _)| *x == "fit").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let sent = |asked: &std::sync::mpsc::Receiver<Cmd>, what: &str| -> Vec<Value> {
            asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == what).then_some(args) } else { None }).collect()
        };
        let press = |b: &mut Bench, name: &str| {
            let at = b.controls().into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {}", name)).1;
            b.press(at);
            b.rest();
        };
        let row = "A new version of this app is ready";
        let has = |b: &mut Bench, w: &str| b.controls().iter().any(|(n, _)| n == w);
        for (v, there) in [(json!({"version": crate::VERSION, "bytes": 5}), false), (Value::Null, false), (json!({"version": "99.1.0", "bytes": 26_400_000}), true)] {
            b.app.on_app(&v);
            b.app.go_root(Screen::Home);
            b.rest();
            assert_eq!(has(&mut b, row), there, "{}", v);
        }
        // the PC hears which app this is
        assert_eq!(sent(&asked, "hello").last(), Some(&json!({"app": crate::VERSION})));
        press(&mut b, row);
        assert!(b.app.screen == Screen::Pc);
        press(&mut b, "Save Vabrik 99.1.0.apk");
        assert_eq!(sent(&asked, "file"), [json!({"sid": "", "file": "phone-app-99.1.0", "at": 0})]);
        // a PC that has the version but not the file: only words
        b.app.on_app(&json!({"version": "99.2.0"}));
        b.rest();
        assert!(!b.controls().iter().any(|(n, _)| n.contains("99.2.0")));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// notices that Android does not show are said on the page of the PC, with a button; otherwise nothing is
    #[test]
    fn notices_that_are_off_can_be_turned_on() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-mute-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "pc").unwrap());
        let has = |b: &mut Bench| b.controls().iter().any(|(n, _)| n == "Turn on");
        assert!(has(&mut b));
        b.app.plat.mute(false);
        assert!(!has(&mut b));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// the link goes: the pictures of a chat that are here stay pictures, and do not turn into the names of files
    #[test]
    fn pictures_stay_without_the_link() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-link-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-start").unwrap());
        let count = |b: &mut Bench| b.controls().iter().filter(|(n, _)| n.starts_with("Picture ")).count();
        assert_eq!(count(&mut b), 2);
        b.app.conn = Conn::Down("the PC did not answer".into());
        assert_eq!(count(&mut b), 2, "without the link");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// what was sent and the answer to it are in sight, also when the answer comes before the list has reached its end; a list that
    /// the owner moved up stays where it is
    /// a tap on a choice is the answer, "You decide" is one too, and of several the ticked ones go together
    #[test]
    fn a_models_question_is_answered_with_a_tap() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-question-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "question").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let sent = || -> Vec<Value> { asked.try_iter().filter_map(|c| if let crate::net::Cmd::Call { op, args, .. } = c { (op == "answer").then_some(args) } else { None }).collect() };
        let press = |b: &mut Bench, name: &str| {
            b.rest();
            let at = b.controls().into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {}", name)).1;
            b.press(at);
            b.rest();
        };
        b.rest();
        assert!(!b.controls().iter().any(|(n, _)| n == "Allow once" || n == "Send"), "a question is no permission, and nothing is there to send yet");
        press(&mut b, "On your other drive");
        assert_eq!(sent(), [json!({"sid": "s-1", "reqId": "own-ask-1", "choice": "said", "a": {"picks": [1], "words": ""}})]);
        let next = |b: &mut Bench, id: &str, several: bool| {
            b.app.answer_as("needs", json!({"cards": [{"reqId": id, "sid": "s-1", "role": "session", "tool": "ask_owner", "what": "Which?", "at": 5, "input": {"question": "Which?", "several": several, "choices": [{"label": "Tests", "note": ""}, {"label": "Docs", "note": ""}, {"label": "Names", "note": ""}]}}], "escalations": []}));
            b.app.open_sheet(Sheet::Needs);
        };
        next(&mut b, "own-ask-2", false);
        press(&mut b, "You decide");
        assert_eq!(sent()[0]["a"], json!({"picks": [], "words": ""}));
        next(&mut b, "own-ask-3", true);
        for n in ["Names", "Docs", "Tests", "Docs"] {
            press(&mut b, n);
        }
        assert!(sent().is_empty(), "with several, nothing goes before Send");
        press(&mut b, "Send");
        assert_eq!(sent()[0]["a"], json!({"picks": [0, 2], "words": ""}));
    }
    /// a line of a change is tapped and answered; going back puts the words of that message in the box again
    #[test]
    fn a_line_of_a_change_is_answered_and_a_chat_goes_back() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-back-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "change-lines").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        b.rest();
        let at = b.controls().into_iter().find(|(n, _)| n == "Line 14").expect("the added line has its number").1;
        b.press(at);
        b.rest();
        let Some(Sheet::Words(page, _, key)) = b.app.sheet.clone() else { panic!("no sheet for the words") };
        assert!(page == "changes:s-1:300:0" && key.starts_with("say:7:"), "{} {}", page, key);
        b.app.field = "Say why.".into();
        b.rest();
        let at = b.controls().into_iter().find(|(n, _)| n == "Send").expect("Send").1;
        b.press(at);
        let sent = |what: &str| -> Vec<Value> { asked.try_iter().filter_map(|c| if let crate::net::Cmd::Call { op, args, .. } = c { (op == what).then_some(args) } else { None }).collect() };
        assert_eq!(sent("set_do"), [json!({"page": "changes:s-1:300:0", "pid": "", "key": key, "value": "Say why."})]);
        b.app.go(Screen::Set("back:s-1:300".into(), "".into()));
        b.app.answer_as("act:setdo@back:s-1:300|", json!({"say": "Went back.", "sid": "s-1", "draft": "Put the newest photos first"}));
        assert!(b.app.screen == Screen::Session("s-1".into()) && b.app.drafts["sid:s-1"] == "Put the newest photos first");
        assert!(!b.app.back.iter().any(|x| matches!(x, Screen::Set(p, _) if p.starts_with("back:"))), "Back does not lead to the page of a point that is gone");
        // it went back somewhere else: the chat is read anew
        sent("");
        b.app.tx = Some(crate::talk::Talk::of(&json!({"sid": "s-1", "seq": 1, "history": []})));
        b.app.hear(2, "rewound", json!({}));
        assert_eq!(sent("transcript").len(), 1);
    }
    #[test]
    fn a_chat_follows_its_answer() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-follow-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-end").unwrap());
        let (net, _asked) = crate::net::Net::open_ended();
        b.app.net = net;
        b.app.drafts.insert("sid:s-1".into(), "And the videos?".into());
        b.rest();
        let at = b.controls().into_iter().find(|(n, _)| n == "Send").unwrap().1;
        b.press(at);
        let mut n = 9000;
        let mut say = |b: &mut Bench, t: &str, more: Value| {
            n += 1;
            b.app.hear(n, t, more);
            b.frame(vec![]);
        };
        say(&mut b, "user", json!({"text": "And the videos?"}));
        say(&mut b, "working", json!({"on": true}));
        for i in 0..12 {
            say(&mut b, "delta", json!({"kind": "text", "delta": format!("Line {} of the answer.\n\n", i)}));
        }
        say(&mut b, "msg_end", json!({}));
        say(&mut b, "working", json!({"on": false}));
        let there = |b: &mut Bench| {
            (0..20).for_each(|_| drop(b.rest()));
            b.controls().iter().any(|(n, _)| n == "Copy this answer")
        };
        assert!(there(&mut b), "the end of the answer is in sight");
        b.app.at_top = true;
        b.rest();
        assert!(!there(&mut b));
        say(&mut b, "working", json!({"on": true}));
        say(&mut b, "delta", json!({"kind": "text", "delta": "More."}));
        say(&mut b, "working", json!({"on": false}));
        assert!(!there(&mut b), "a list that was moved up stays");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a picture the model looked at stands under its step without a press, and is asked of the PC once
    #[test]
    fn what_a_model_looked_at_is_in_sight() {
        use crate::net::Cmd;
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-seen-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-end").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let pics = json!([{"id": "0123456789abcdef-0-400x300.png", "w": 400, "h": 300}]);
        let step = json!({"id": "t9", "name": "Read", "args": {"file_path": "C:\\site\\hero.png"}});
        for (n, (t, more)) in [("user", json!({"text": "Look at it"})), ("toolcall", step.clone()), ("tool_start", step.clone()), ("tool_end", json!({"id": "t9", "name": "Read", "text": "[image]", "isError": false})), ("tool_pics", json!({"id": "t9", "pics": pics}))].into_iter().enumerate() {
            b.app.hear(9100 + n as u64, t, more);
        }
        (0..4).for_each(|_| drop(b.rest()));
        assert!(b.controls().iter().any(|(n, _)| n == "Picture hero.png"), "{:?}", b.controls().iter().map(|c| c.0.clone()).collect::<Vec<_>>());
        let l: Vec<Value> = asked.try_iter().filter_map(|c| if let Cmd::Call { op, args, .. } = c { (op == "pic" && args["seen"].is_string()).then_some(args) } else { None }).collect();
        assert_eq!((l.len(), &l[0]["sid"], &l[0]["seen"]), (1, &json!("s-1"), &json!("0123456789abcdef-0-400x300.png")));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// the words come while they are still being said, behind what stands in the box; held, the microphone listens for as long as
    /// the finger is there; and whatever happens to the link, all of it gets there in the end
    #[test]
    fn words_come_while_they_are_said() {
        use crate::net::Cmd;
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-live-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-end").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        b.rest();
        if let Conn::Up { can, .. } = &mut b.app.conn {
            can.push("live".into());
        }
        let whole = crate::sound::RATE * 2 * 6;
        let find = |b: &mut Bench, name: &str| b.controls().into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {}", name)).1;
        let press = |b: &mut Bench, name: &str| {
            let at = find(b, name);
            b.press(at);
            b.rest();
        };
        let heard = || asked.try_iter().filter_map(|c| if let Cmd::Hear { tag, data, at, look, .. } = c { Some((tag, data.len(), at, look)) } else { None }).collect::<Vec<_>>();
        // with words in the box there is a microphone too, and what is said comes behind them
        b.app.drafts.insert("sid:s-1".into(), "First".into());
        press(&mut b, "Speak");
        b.app.speech_tick();
        let l = heard();
        assert_eq!(l.iter().map(|x| (x.1, x.2, x.3)).collect::<Vec<_>>(), [(whole, 0, true)], "one look at a time");
        b.app.on_reply(l[0].0.clone(), Ok(json!({"words": "make it blue", "open": "and"})));
        b.rest();
        assert!(matches!(&b.app.speech.ear, Some((_, speech::Ear::On(_, l))) if l.words == "make it blue and"));
        assert_eq!(b.app.drafts["sid:s-1"], "First");
        press(&mut b, "Put it into the box");
        let l = heard();
        assert_eq!(l.iter().map(|x| (x.1, x.2, x.3)).collect::<Vec<_>>(), [(0, whole, false)], "the PC has it already");
        b.app.on_reply(l[0].0.clone(), Ok(json!({"text": "make it blue and round"})));
        assert_eq!(b.app.drafts["sid:s-1"], "First make it blue and round");
        // the end comes while a look is on its way: it waits for that one; and if that got lost, all of it goes
        for lost in [false, true] {
            press(&mut b, "Speak");
            b.app.speech_tick();
            let l = heard();
            press(&mut b, "Put it into the box");
            assert!(heard().is_empty(), "never two at once");
            b.app.on_reply(l[0].0.clone(), if lost { Err("not connected".into()) } else { Ok(json!({"words": "x", "open": ""})) });
            let l = heard();
            assert_eq!(l.iter().map(|x| (x.1, x.2, x.3)).collect::<Vec<_>>(), [if lost { (whole, 0, false) } else { (0, whole, false) }]);
            b.app.on_reply(l[0].0.clone(), Ok(json!({"text": "x"})));
        }
        // held: letting go sends it, for the box was empty
        b.app.drafts.clear();
        let at = find(&mut b, "Speak");
        let e = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        b.frame(vec![egui::Event::PointerMoved(at)]);
        b.frame(vec![e(true)]);
        b.frame(vec![]);
        assert!(matches!(&b.app.speech.ear, Some((_, speech::Ear::On(..)))), "it listens from the press on");
        std::thread::sleep(std::time::Duration::from_millis(400));
        b.frame(vec![]);
        assert!(matches!(&b.app.speech.ear, Some((_, speech::Ear::On(..)))));
        b.frame(vec![e(false)]);
        b.frame(vec![]);
        assert!(matches!(&b.app.speech.ear, Some((_, speech::Ear::Sent(_)))), "and no longer than the finger is there");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a tap on the microphone, a tap on the arrow: the PC gets the sound, the words go out as a message, and the answer is
    /// read aloud sentence by sentence. Nothing that was said gets lost, and a waiting card is not touched
    #[test]
    fn what_is_said_goes_out_and_the_answer_is_read() {
        use crate::net::Cmd;
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-talk-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-end").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let press = |b: &mut Bench, name: &str| {
            let at = b.controls().into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {} among {:?}", name, b.controls().iter().map(|c| c.0.clone()).collect::<Vec<_>>())).1;
            b.press(at);
            b.rest();
        };
        let sent = || asked.try_iter().collect::<Vec<_>>();
        let calls = |l: &[Cmd], what: &str| l.iter().filter_map(|c| if let Cmd::Call { op, args, tag } = c { (op == what).then(|| (tag.clone(), args.clone())) } else { None }).collect::<Vec<_>>();
        press(&mut b, "Speak");
        press(&mut b, "Send what I said");
        let l = sent();
        let Some(Cmd::Hear { tag, data, .. }) = l.iter().find(|c| matches!(c, Cmd::Hear { .. })) else { panic!("no sound") };
        assert_eq!(data.len(), crate::sound::RATE * 2 * 6);
        // the link was gone: what was said is still there, and goes again
        b.app.on_reply(tag.clone(), Err("not connected".into()));
        b.rest();
        press(&mut b, "Try again");
        assert!(sent().iter().any(|c| matches!(c, Cmd::Hear { data: d, .. } if d == data)));
        b.app.on_reply(tag.clone(), Ok(json!({"text": "Is the page done?"})));
        let l = sent();
        assert_eq!(calls(&l, "send").iter().map(|c| c.1["text"].clone()).collect::<Vec<_>>(), [json!("Is the page done?")]);
        assert!(calls(&l, "answer").is_empty());
        b.app.on_reply(calls(&l, "send")[0].0.clone(), Ok(json!({"ok": true})));
        // the answer comes
        let mut n = 9000;
        let mut say = |b: &mut Bench, t: &str, more: Value| {
            n += 1;
            b.app.hear(n, t, more);
            b.app.speech_tick();
        };
        say(&mut b, "user", json!({"text": "Is the page done?"}));
        say(&mut b, "working", json!({"on": true}));
        say(&mut b, "delta", json!({"kind": "text", "delta": "Yes, it is done. It has ni"}));
        let l = calls(&sent(), "speak");
        assert_eq!(l.iter().map(|c| s(&c.1, "text")).collect::<Vec<_>>(), ["Yes, it is done."]);
        say(&mut b, "delta", json!({"kind": "text", "delta": "ne photos."}));
        say(&mut b, "msg_end", json!({}));
        say(&mut b, "working", json!({"on": false}));
        assert!(calls(&sent(), "speak").is_empty(), "one at a time");
        b.app.on_reply(l[0].0.clone(), Ok(json!({"rate": 24000, "data": base64(&[1, 2, 3, 4]), "rest": ""})));
        b.app.speech_tick();
        let l = calls(&sent(), "speak");
        assert_eq!(s(&l[0].1, "text"), "It has nine photos.");
        b.rest();
        assert!(b.app.is_reading());
        b.app.on_reply(l[0].0.clone(), Ok(json!({"rate": 24000, "data": base64(&[5, 6]), "rest": ""})));
        b.app.speech_tick();
        assert!(!b.app.is_reading(), "it is over");
        assert_eq!(b.app.plat.voice.lock().unwrap().1, [vec![1, 2, 3, 4], vec![5, 6]]);
        // only into the box: behind what stands there, and nothing goes out
        b.app.drafts.clear();
        press(&mut b, "Speak");
        press(&mut b, "Put it into the box");
        let tag = sent().iter().find_map(|c| if let Cmd::Hear { tag, .. } = c { Some(tag.clone()) } else { None }).unwrap();
        b.app.drafts.insert("sid:s-1".into(), "First".into());
        b.app.on_reply(tag, Ok(json!({"text": "make it blue"})));
        assert_eq!(b.app.drafts["sid:s-1"], "First make it blue");
        assert!(calls(&sent(), "send").is_empty());
        // it answered a card that waited: that is said, and nothing goes out
        b.app.drafts.clear();
        press(&mut b, "Speak");
        press(&mut b, "Send what I said");
        let (tag, sid) = sent().iter().find_map(|c| if let Cmd::Hear { tag, sid, .. } = c { Some((tag.clone(), sid.clone())) } else { None }).unwrap();
        assert_eq!(sid.as_deref(), Some("s-1"), "the PC has to know which chat it was said into");
        b.app.on_reply(tag, Ok(json!({"text": "", "card": "Allowed."})));
        assert!(b.app.speech.ear.is_none() && calls(&sent(), "send").is_empty() && b.app.drafts.is_empty());
        // thrown away, and an old answer read because the owner wants it
        b.app.drafts.clear();
        press(&mut b, "Speak");
        press(&mut b, "Throw it away");
        assert!(b.app.speech.ear.is_none() && sent().is_empty());
        press(&mut b, "Read this answer aloud");
        b.app.speech_tick();
        assert_eq!(calls(&sent(), "speak").len(), 1);
        b.rest();
        press(&mut b, "Reading aloud");
        b.app.speech_tick();
        assert!(sent().is_empty() && b.app.speech.aloud.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a picture that a model made stands in the chat; pressed it is large, and "Save" there takes the file itself
    #[test]
    fn a_made_picture_is_shown_and_saved() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-made-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-made-picture").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let press = |b: &mut Bench, name: &str| {
            let at = b.controls().into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {}", name)).1;
            b.press(at);
            b.rest();
        };
        assert!(b.controls().iter().any(|(n, _)| n == "Making a picture, step 3 of 8"));
        press(&mut b, "Picture A quiet beach in the evening.png");
        assert!(matches!(&b.app.sheet, Some(Sheet::Photo(of, id)) if of == "made:s-1" && id == "w1"));
        press(&mut b, "Save A quiet beach in the evening.png");
        let l: Vec<Value> = asked.try_iter().filter_map(|c| if let crate::net::Cmd::Call { op, args, .. } = c { (op == "file").then_some(args) } else { None }).collect();
        assert_eq!(l, [json!({"sid": "s-1", "made": "w1", "at": 0})]);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a clip that a model made shows a picture of it and its length; a press fetches it, a second one stops that, and when it is here it plays
    #[test]
    fn a_made_clip_is_fetched_and_played() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-clip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-made-clip").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let sent = || -> Vec<(String, Value)> {
            asked.try_iter().filter_map(|c| if let crate::net::Cmd::Call { tag, op, args } = c { (op == "file").then_some((tag, args)) } else { None }).collect()
        };
        let press = |b: &mut Bench, name: &str| {
            let at = b.controls().into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {}", name)).1;
            b.press(at);
            b.rest();
        };
        let (play, stop) = ("Play A red boat rocks on a calm lake.webm", "Stop fetching A red boat rocks on a calm lake.webm");
        assert!(b.controls().iter().any(|(n, _)| n == "Making a clip, step 3 of 8, about 2 min in all"), "{:?}", b.controls());
        press(&mut b, play);
        assert_eq!(sent()[0].1, json!({"sid": "s-1", "made": "v1", "at": 0}));
        press(&mut b, stop);
        assert!(b.app.saves.state("s-1|made|v1").is_none() && b.app.saves.then.is_none());
        press(&mut b, play);
        let tag = sent()[0].0.clone();
        b.app.on_reply(tag, Ok(json!({"name": "x", "at": 0, "of": 3, "data": base64(b"abc")})));
        assert_eq!(b.app.saves.then.as_deref(), Some("s-1|made|v1"));
        let t0 = std::time::Instant::now();
        while b.app.saves.state("s-1|made|v1") != Some(saves::Save::Here) && t0.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            b.app.saves_tick();
        }
        assert!(b.app.saves.then.is_none() && dir.join("Downloads").join("A red boat rocks on a calm lake.webm").is_file());
        b.rest();
        assert!(b.controls().iter().any(|(n, _)| n == play));
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// several pictures of one message: one finger to the side goes from one to the next, no farther than the last, and only while the whole
    /// picture is shown. What belongs together is one message, or one answer
    #[test]
    fn a_finger_goes_through_the_pictures_of_a_message() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-swipe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-photo").unwrap());
        b.app.net = crate::net::Net::open_ended().0;
        let row = b.app.tx.as_ref().unwrap().beside("sid:s-1", "f1");
        assert!(row.len() > 1 && row[0] == "f1" && b.app.tx.as_ref().unwrap().beside("sid:s-1", "nothing").is_empty(), "{:?}", row);
        b.app.photo_in_chat("sid:s-1".into(), "f1".into());
        b.rest();
        let open = |b: &Bench| if let Some(Sheet::Photo(_, id)) = &b.app.sheet { id.clone() } else { String::new() };
        let c = egui::pos2(206.0, 457.0);
        let press = |x: f32, pressed| egui::Event::PointerButton { pos: egui::pos2(x, c.y), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let swipe = |b: &mut Bench, by: f32| {
            b.frame(vec![egui::Event::PointerMoved(c), press(c.x, true)]);
            for n in 1..=6 {
                b.frame(vec![egui::Event::PointerMoved(egui::pos2(c.x + by * n as f32 / 6.0, c.y))]);
            }
            b.frame(vec![press(c.x + by, false), egui::Event::PointerGone]);
            b.rest();
        };
        swipe(&mut b, -190.0);
        assert_eq!((open(&b), b.app.near.row.off, b.app.sheet_off), (row[1].clone(), 0.0, false));
        swipe(&mut b, 190.0);
        assert_eq!(open(&b), row[0]);
        swipe(&mut b, 190.0);
        assert_eq!((open(&b), b.app.near.row.off, b.app.sheet_off), (row[0].clone(), 0.0, false), "there is none before the first");
        for _ in 0..row.len() + 2 {
            swipe(&mut b, -190.0);
        }
        assert_eq!(&open(&b), row.last().unwrap());
        // looked at closely the finger moves the picture
        b.app.near.zoom.by(3.0, egui::Vec2::ZERO, 8.0);
        swipe(&mut b, 190.0);
        assert!(&open(&b) == row.last().unwrap() && b.app.near.zoom.k > 2.0);
        // a tap still closes it once it is whole again
        b.app.near.zoom = Default::default();
        b.press(c);
        b.rest();
        b.rest();
        assert!(b.app.sheet.is_none() || b.app.sheet_off);
    }
    /// Two fingers, moving it, two taps, one tap; and a copy with more dots
    /// is asked for as soon as it is looked at that closely
    #[test]
    fn a_picture_is_looked_at_closely() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-zoom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-photo").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        b.rest();
        let sharp = || asked.try_iter().any(|c| matches!(c, crate::net::Cmd::Call { op, args, .. } if op == "pic" && args["max"] == json!(3200)));
        let k = |b: &Bench| (b.app.near.zoom.k * 10.0).round() / 10.0;
        let touch = |id: u64, phase, x: f32, y: f32| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(id), phase, pos: egui::pos2(x, y), force: None };
        let (c, first) = (egui::pos2(206.0, 457.0), |x: f32, y: f32, pressed| egui::Event::PointerButton { pos: egui::pos2(x, y), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        assert_eq!((k(&b), sharp()), (1.0, false));
        // as winit tells of two fingers: both touches, and a pointer that goes with the first
        b.frame(vec![touch(1, egui::TouchPhase::Start, c.x, c.y - 40.0), egui::Event::PointerMoved(egui::pos2(c.x, c.y - 40.0)), first(c.x, c.y - 40.0, true)]);
        b.frame(vec![touch(2, egui::TouchPhase::Start, c.x, c.y + 40.0)]);
        for n in 1..=4 {
            let d = 40.0 + 20.0 * n as f32;
            b.frame(vec![touch(1, egui::TouchPhase::Move, c.x, c.y - d), egui::Event::PointerMoved(egui::pos2(c.x, c.y - d)), touch(2, egui::TouchPhase::Move, c.x, c.y + d)]);
        }
        b.frame(vec![touch(2, egui::TouchPhase::End, c.x, c.y + 120.0)]);
        b.frame(vec![touch(1, egui::TouchPhase::End, c.x, c.y - 120.0), first(c.x, c.y - 120.0, false), egui::Event::PointerGone]);
        b.rest();
        assert!((2.6..3.4).contains(&k(&b)) && b.app.sheet.is_some() && !b.app.sheet_off, "two fingers three times as far apart: {}", k(&b));
        // (a screen with one dot a point: the copy that is here has enough for this)
        assert!(!sharp(), "no sharper copy is needed yet");
        b.app.near.zoom.by(1.7, egui::Vec2::ZERO, 8.0);
        b.rest();
        assert!(sharp(), "a sharper copy is asked for");
        // one finger moves it, no farther than its edge
        let was = b.app.near.zoom.mid;
        let drag = |b: &mut Bench, by: f32| {
            b.frame(vec![egui::Event::PointerMoved(c)]);
            b.frame(vec![first(c.x, c.y, true)]);
            for n in 1..=4 {
                b.frame(vec![egui::Event::PointerMoved(egui::pos2(c.x + by * n as f32 / 4.0, c.y))]);
            }
            b.frame(vec![first(c.x + by, c.y, false)]);
            b.rest();
        };
        drag(&mut b, 60.0);
        let now = b.app.near.zoom.mid;
        assert!((now.x - was.x - 60.0).abs() < 12.0 && k(&b) > 2.0, "{:?} {:?}", was, now);
        // one tap: the whole picture again; two: close to where they were; two again: whole; one: it is closed
        b.press(c);
        assert!(k(&b) > 2.0, "a tap may be the first of two");
        b.rest();
        assert!(k(&b) == 1.0 && b.app.sheet.is_some(), "{}", k(&b));
        let tap = |b: &mut Bench| {
            b.frame(vec![egui::Event::PointerMoved(c), first(c.x, c.y, true)]);
            b.frame(vec![first(c.x, c.y, false)]);
        };
        for want in [2.5, 1.0] {
            tap(&mut b);
            tap(&mut b);
            (0..3).for_each(|_| drop(b.rest()));
            assert!(k(&b) == want && b.app.sheet.is_some() && !b.app.sheet_off, "{} {}", want, k(&b));
        }
        tap(&mut b);
        b.rest();
        assert!(b.app.sheet.is_none() || b.app.sheet_off, "one tap on the whole picture closes it");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// a file goes from the card into the phone's Downloads piece by piece; a piece that is lost, a link that goes and a PC that
    /// lost its place are got over; what is not the file asked for is thrown away
    #[test]
    fn a_file_is_saved() {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "chat-files").unwrap());
        let (net, asked) = crate::net::Net::open_ended();
        b.app.net = net;
        let sent = || -> Vec<(String, Value)> {
            asked.try_iter().filter_map(|c| if let crate::net::Cmd::Call { tag, op, args } = c { (op == "file").then_some((tag, args)) } else { None }).collect()
        };
        let press = |b: &mut Bench, name: &str| {
            let at = b.controls().into_iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {}", name)).1;
            b.press(at);
            b.rest();
        };
        let whole: Vec<u8> = (0..2500u32).map(|i| (i * 7) as u8).collect();
        let piece = |at: usize, n: usize| Ok(json!({"name": "x", "at": at, "of": whole.len(), "data": base64(&whole[at..(at + n).min(whole.len())])}));
        press(&mut b, "Save Summer by the sea.pdf");
        let l = sent();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].1, json!({"sid": "s-1", "made": "m4", "at": 0}));
        let tag = l[0].0.clone();
        b.app.on_reply(tag.clone(), piece(0, 1000));
        assert_eq!(sent()[0].1["at"], json!(1000));
        // the same piece once more, and an answer to a save that was stopped
        b.app.on_reply(tag.clone(), piece(0, 1000));
        b.app.on_reply(tag.replacen("save:", "save:9", 1), piece(1000, 1000));
        assert!(sent().is_empty());
        // no answer: asked again; no link: it waits, and goes on when there is one
        b.app.on_reply(tag.clone(), Err("no answer from the PC in 30 s".into()));
        assert_eq!(sent()[0].1["at"], json!(1000));
        b.app.conn = Conn::Down("the PC did not answer".into());
        b.app.on_reply(tag.clone(), Err("the link to the PC closed".into()));
        assert!(sent().is_empty() && b.app.saves.state("s-1|made|m4") == Some(saves::Save::Going { got: 1000, of: 2500, waits: true }));
        b.app.show_up();
        b.app.saves_back();
        assert!(sent().iter().any(|x| x.1["made"] == json!("m4") && x.1["at"] == json!(1000)));
        // the PC was started again meanwhile: from the start
        b.app.on_reply(tag.clone(), Err("The file was not asked for from its start.".into()));
        assert_eq!(sent()[0].1["at"], json!(0));
        for at in [0, 1000, 2000] {
            b.app.on_reply(tag.clone(), piece(at, 1000));
        }
        let t0 = std::time::Instant::now();
        while b.app.saves.state("s-1|made|m4") != Some(saves::Save::Here) && t0.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(20));
            b.app.saves_tick();
        }
        let there = dir.join("Downloads").join("Summer by the sea.pdf");
        assert_eq!(std::fs::read(&there).unwrap(), whole);
        press(&mut b, "Open Summer by the sea.pdf");
        assert_eq!(b.app.saves.state("s-1|made|m4"), Some(saves::Save::Here));
        // known after a start of the app too; and when it was thrown away it can be saved again
        assert_eq!(saves::Saves::new(&dir).state("s-1|made|m4"), Some(saves::Save::Here));
        std::fs::remove_file(&there).unwrap();
        press(&mut b, "Open Summer by the sea.pdf");
        assert_eq!(b.app.saves.state("s-1|made|m4"), None);
        // more than was announced, or another length than before, is not this file. What is stopped leaves nothing
        for bad in [Ok(json!({"at": 0, "of": 10, "data": base64(&whole[..20])})), Ok(json!({"at": 0, "of": 10, "data": "*"})), Err("This file is not on the PC any more.".to_string())] {
            press(&mut b, "Save Summer by the sea.pdf");
            let tag = sent().last().unwrap().0.clone();
            b.app.on_reply(tag, bad);
            assert_eq!(b.app.saves.state("s-1|made|m4"), None);
        }
        press(&mut b, "Save What I want.pdf");
        assert_eq!(sent()[0].1, json!({"sid": "s-1", "file": "f7", "at": 0}));
        press(&mut b, "Stop What I want.pdf");
        assert_eq!(b.app.saves.state("s-1|file|f7"), None);
        assert_eq!(std::fs::read_dir(dir.join("saves")).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// whatever can be pressed feels the press in its middle: nothing lies over it. Only the round button "to the newest words"
    /// may, because it floats over a list that moves: there the same thing has to feel it after a small push of the list
    #[test]
    fn everything_that_is_shown_can_be_pressed() {
        press_all(SIZE, |_| true);
    }
    /// ... on a phone that folds, closed and open, on the pages that are built another way there
    #[test]
    fn a_phone_that_folds_can_be_pressed_too() {
        for size in FOLDS {
            press_all(size, |n| ["home", "menu", "project", "project-work", "role", "chat-end", "chat-menu", "team", "free"].contains(&n));
        }
    }
    /// folded open while something is written: the menu comes to stand beside the page, the page, the words and what lies over
    /// it stay; and folded shut again they are still there
    #[test]
    fn folding_keeps_the_page_and_the_words() {
        let dir = std::env::temp_dir().join(format!("vabrik-fold-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut b = Bench::sized(&dir, SCENES.iter().position(|(n, _)| *n == "chat-end").unwrap(), FOLDS[0]);
        b.app.drafts.insert("sid:s-1".into(), "Half a sent".into());
        let page = b.app.screen.clone();
        for (size, wide) in [(FOLDS[1], true), (FOLDS[0], false), (FOLDS[2], true), (SIZE, false), (egui::vec2(915.0, 412.0), true), (egui::vec2(780.0, 360.0), false)] {
            b.size = size;
            b.rest();
            assert!(b.app.beside == wide && b.app.screen == page && b.app.drafts["sid:s-1"] == "Half a sent" && b.app.has_box(), "{:?}", size);
            // (the menu's own line is there when it stands beside the page, and its button when it does not)
            let l = b.controls();
            assert!(l.iter().any(|(n, _)| n == "Menu") != wide, "{:?}: {:?}", size, l);
            b.app.open_sheet(Sheet::Free);
            b.rest();
            b.size = SIZE;
            b.rest();
            assert!(matches!(b.app.sheet, Some(Sheet::Free)), "{:?}", size);
            b.app.sheet = None;
        }
        // one page over the whole screen instead: chosen in the menu beside it, kept for the next start, and taken back in the menu
        let at = |b: &mut Bench, name: &str| b.controls().into_iter().find(|(n, _)| n == name).map(|(_, p)| p);
        b.size = FOLDS[2];
        b.rest();
        let p = at(&mut b, "One page").expect("the key in the menu");
        b.press(p);
        b.rest();
        assert!(!b.app.beside && b.app.wide && b.app.screen == page && b.app.drafts["sid:s-1"] == "Half a sent");
        assert!(at(&mut b, "Menu").is_some());
        assert_eq!(crate::store::Store::new(dir.clone()).columns(), Some(false));
        b.app.drawer = true;
        b.rest();
        let p = at(&mut b, "Two columns").expect("the key in the menu over the page");
        b.press(p);
        b.rest();
        assert!(b.app.beside && !b.app.drawer && at(&mut b, "Menu").is_none());
        assert_eq!(crate::store::Store::new(dir.clone()).columns(), Some(true));
        let _ = std::fs::remove_dir_all(&dir);
        // a phone that never had the room is not asked: neither in the menu nor in Settings
        let mut b = Bench::new(&dir, SCENES.iter().position(|(n, _)| *n == "menu").unwrap());
        assert!(at(&mut b, "Two columns").is_none() && b.app.columns.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    fn press_all(size: egui::Vec2, on: fn(&str) -> bool) {
        let _turn = crate::theme::turn();
        let dir = std::env::temp_dir().join(format!("od-phone-press-{}-{}", std::process::id(), size.x));
        let _ = std::fs::create_dir_all(&dir);
        let (mut dead, mut all) = (vec![], 0);
        for (n, (scene, _)) in SCENES.iter().enumerate().filter(|(_, (n, _))| on(n)) {
            let l = Bench::sized(&dir, n, size).controls();
            for (name, at) in l {
                all += 1;
                // (a palette that was pressed is kept: the next start wears the first one again)
                crate::store::Store::new(dir.clone()).set_look(&Default::default());
                // (nor the one page that was chosen instead of two columns)
                crate::store::Store::new(dir.clone()).set_columns(true);
                let mut b = Bench::sized(&dir, n, size);
                let mut felt = b.press(at);
                if felt == ["To the newest words"] && name != felt[0] {
                    b = Bench::sized(&dir, n, size);
                    b.frame(vec![egui::Event::PointerMoved(at)]);
                    b.frame(vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, -80.0), phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown, modifiers: Default::default() }]);
                    b.rest();
                    let moved = b.controls().into_iter().filter(|(x, p)| *x == name && p.y < at.y - 20.0).max_by(|a, b| a.1.y.total_cmp(&b.1.y));
                    felt = moved.map(|(_, p)| b.press(p)).unwrap_or_default();
                }
                // (the microphone listens from the moment the finger is there, and its button makes room)
                if name == "Speak" && b.app.speech.ear.is_some() {
                    continue;
                }
                if !felt.contains(&name) {
                    dead.push(format!("{}: {:?} at {:?}, felt by {:?}", scene, name, at, felt));
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(dead.is_empty(), "{} of {}:\n{}", dead.len(), all, dead.join("\n"));
    }
    #[test]
    fn what_the_show_room_sends_is_what_comes_out() {
        for l in 1..9usize {
            let b: Vec<u8> = (0..l as u8).map(|x| x.wrapping_mul(77)).collect();
            assert_eq!(pics::unbase64(&base64(&b)), Some(b));
        }
    }
    // ------------------------------------------------------------ what the sweep of 31 Dec 2026 found, and stays mended

    /// a scene, and what the phone asks the PC for from then on
    struct Mended {
        b: Bench,
        asked: std::sync::mpsc::Receiver<Cmd>,
        dir: std::path::PathBuf,
    }
    impl Mended {
        fn at(scene: &str, name: &str) -> Mended {
            Mended::sized(scene, name, SIZE)
        }
        fn sized(scene: &str, name: &str, size: egui::Vec2) -> Mended {
            let dir = std::env::temp_dir().join(format!("od-phone-{}-{}", name, std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::create_dir_all(&dir);
            let mut b = Bench::sized(&dir, SCENES.iter().position(|(n, _)| *n == scene).unwrap(), size);
            let (net, asked) = Net::open_ended();
            b.app.net = net;
            Mended { b, asked, dir }
        }
        /// what it asked for since the last time: the name of the answer, and with what. (A message's own number is left out)
        fn sent(&self, what: &str) -> Vec<(String, Value)> {
            let l = self.asked.try_iter().filter_map(|c| if let Cmd::Call { tag, op, args } = c { (op == what).then_some((tag, args)) } else { None });
            l.map(|(t, mut a)| { a.as_object_mut().map(|a| a.remove("once")); (t, a) }).collect()
        }
        fn has(&mut self, name: &str) -> bool {
            self.b.controls().iter().any(|(n, _)| n == name)
        }
        fn tap(&mut self, name: &str) {
            let l = self.b.controls();
            let at = l.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {} among {:?}", name, l)).1;
            self.b.press(at);
            self.b.rest();
        }
        /// two taps as fast as a finger makes them, both felt by the same button
        fn tap_twice(&mut self, name: &str) {
            let l = self.b.controls();
            let at = l.iter().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {} among {:?}", name, l)).1;
            let e = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            self.b.frame(vec![egui::Event::PointerMoved(at)]);
            // (the second before the sheet has begun to go)
            for _ in 0..2 {
                self.b.frame(vec![e(true), e(false)]);
            }
        }
        fn link(&mut self, up: bool) {
            if up { self.b.app.show_up() } else { self.b.app.on_msg(crate::net::Msg::State(Conn::Down("the link to the PC closed".into()))) }
        }
        fn box_of(&self, place: &str) -> String {
            self.b.app.drafts.get(place).cloned().unwrap_or_default()
        }
    }
    impl Drop for Mended {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    fn pin(name: &str, n: u8) -> PcPin {
        PcPin { name: name.into(), addr: format!("127.0.0.1:{}", n), public: vec![n; 32], relay: None }
    }

    /// without a link, or when an answer comes late, a chat is never called what another one is: Delete and Rename go by that name
    #[test]
    fn a_chat_has_its_own_name_or_none() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("chat-end", "own-name");
        assert_eq!(m.b.app.title(), "Holiday photo page");
        m.link(false);
        m.b.app.go(Screen::Session("s-4".into()));
        m.b.rest();
        assert!(m.b.app.tx.is_none() && m.b.app.title() == "Garden plan", "{}", m.b.app.title());
        // the first one's words come now
        m.link(true);
        m.b.app.answer_as("transcript:s-1", talk(json!({})));
        m.b.rest();
        assert!(m.b.app.tx.is_none() && m.b.app.title() == "Garden plan", "{}", m.b.app.title());
        m.b.app.answer_as("transcript:s-4", talk(json!({"sid": "s-4", "title": "Garden plan"})));
        assert!(m.b.app.tx.as_ref().is_some_and(|t| t.sid == "s-4"));
        // one that is in no list, and has not come yet
        m.b.app.go(Screen::Session("s-77".into()));
        assert_eq!(m.b.app.title(), "");
    }
    /// an archived chat stands in no list: what came with it says so, and its menu brings it back
    #[test]
    fn an_archived_chat_can_be_brought_back() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("chat-end", "archived");
        m.b.app.go(Screen::Session("s-77".into()));
        m.b.app.answer_as("transcript:s-77", talk(json!({"sid": "s-77", "title": "Last winter", "archived": true, "pinned": false, "helpers": null})));
        m.b.app.open_sheet(Sheet::Chat("s-77".into(), "Last winter".into()));
        assert!(m.has("Unarchive") && !m.has("Archive"));
    }
    /// the key that did not match is that of the PC just paired, also when a notice of another PC was opened meanwhile; and before the
    /// question is answered nothing leads away from it
    #[test]
    fn the_pc_whose_key_differs_is_the_one_forgotten() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "differ");
        let (old, new) = (pin("Study PC", 7), pin("Somebody's PC", 9));
        m.b.app.open_pc(Some(old.clone()));
        m.b.app.on_msg(crate::net::Msg::Paired(Ok(new.clone())));
        m.b.app.go_back();
        m.b.rest();
        assert!(m.b.app.screen == Screen::Pair && m.has("They match"));
        m.b.app.open_pc(Some(old.clone()));
        m.b.rest();
        m.tap("They differ: forget it");
        assert_eq!(m.b.app.store.pcs().iter().map(|p| p.name.clone()).collect::<Vec<_>>(), ["Study PC"]);
        assert!(m.b.app.pc.as_ref().is_some_and(|p| p.public == old.public) && m.b.app.compare.is_none());
    }
    /// a task for the board and a question for the web are words of the owner's like a message: what did not go is in its box again
    #[test]
    fn what_did_not_go_is_back_in_its_box() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "back-in-box");
        let lost = || Err("the link to the PC closed".to_string());
        m.b.app.send("board:p-1", "add@board:p-1", "Water the beds".into()).unwrap();
        assert_eq!(m.sent("board_add")[0].1, json!({"pid": "p-1", "title": "Water the beds"}));
        m.b.app.on_reply("act:add@board:p-1".into(), lost());
        assert_eq!(m.box_of("board:p-1"), "Water the beds");
        m.b.app.set_mode(Mode::Web);
        m.b.app.send("new:chat", "new@new:chat", "When do bees sleep?".into()).unwrap();
        m.b.app.drafts.insert("new:chat".into(), "And ants?".into());
        m.b.app.on_reply("act:new@new:chat".into(), lost());
        assert_eq!(m.box_of("new:chat"), "When do bees sleep?\nAnd ants?");
        // and one that went is not
        m.b.app.drafts.clear();
        m.b.app.send("board:p-1", "add@board:p-1", "Water the beds".into()).unwrap();
        m.b.app.on_reply("act:add@board:p-1".into(), Ok(json!({})));
        assert_eq!(m.box_of("board:p-1"), "");
    }
    /// a message whose answer was lost goes again under the same number, so that the PC does it once; other words are another message
    #[test]
    fn a_message_sent_again_keeps_its_number() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("chat-end", "number");
        let mut go = |m: &mut Mended, t: &str, r: Result<Value, String>| {
            m.b.app.send("sid:s-1", "send@sid:s-1", t.into()).unwrap();
            let n = m.asked.try_iter().find_map(|c| if let Cmd::Call { op, args, .. } = c { (op == "send").then(|| s(&args, "once").to_string()) } else { None }).unwrap();
            m.b.app.on_reply("act:send@sid:s-1".into(), r);
            n
        };
        let lost = || Err("the link to the PC closed".to_string());
        let a = go(&mut m, "Make it blue", lost());
        assert!(!a.is_empty());
        assert_eq!(go(&mut m, "Make it blue", Ok(json!({"ok": true, "again": true}))), a);
        // (it stands in the chat already, and not a second time as one on its way)
        assert!(m.b.app.tx.as_ref().is_some_and(|t| t.sent.is_none()));
        let b = go(&mut m, "Make it blue", lost());
        assert!(b != a && go(&mut m, "Make it green", lost()) != b);
    }
    /// words written into a sheet that the PC does not take: the name is what it was, and the sheet is there again with them
    #[test]
    fn words_of_a_sheet_are_not_lost() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("chat-end", "sheet-words");
        for off in [false, true] {
            m.b.app.open_sheet(Sheet::Rename("s-1".into()));
            m.b.rest();
            m.b.app.field = "Summer by the sea".into();
            m.tap("Save");
            m.b.rest();
            assert!(m.b.app.sheet.is_none() && m.sent("chat_rename").len() == 1 && m.b.app.title() == "Summer by the sea");
            if off {
                // (another address: no answer will come)
                m.b.app.unanswered();
            } else {
                m.b.app.on_reply("act:rename@s-1".into(), Err("This name is too long.".into()));
            }
            m.b.rest();
            assert!(m.b.app.sheet == Some(Sheet::Rename("s-1".into())) && m.b.app.field == "Summer by the sea", "{}", m.b.app.field);
            assert_eq!(m.b.app.tx.as_ref().unwrap().title, "Holiday photo page");
            m.b.app.sheet = None;
            m.b.app.field.clear();
            m.b.rest();
        }
    }
    /// what is written and not sent is kept on the phone, for each PC: Android ends an app whenever it likes
    #[test]
    fn unsent_words_outlive_the_app() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "unsent");
        let (one, two) = (pin("Study PC", 7), pin("Workshop", 9));
        m.b.app.open_pc(Some(two.clone()));
        m.b.app.open_pc(Some(one.clone()));
        m.b.app.drafts.insert("sid:s-1".into(), "Half a thought".into());
        m.b.app.drafts_tick(10.0, true);
        let again = |m: &Mended| PhoneApp::new(m.b.ctx.clone(), Platform::desktop(m.dir.clone()), None);
        assert!(again(&m).drafts.is_empty(), "not at every letter");
        m.b.app.drafts_tick(11.5, true);
        assert_eq!(again(&m).drafts["sid:s-1"], "Half a thought");
        // (away from the app it is written down at once)
        m.b.app.drafts.insert("sid:s-1".into(), "Half a thought, and more".into());
        m.b.app.drafts_tick(12.0, false);
        assert_eq!(again(&m).drafts["sid:s-1"], "Half a thought, and more");
        // each PC has its own, and one that is forgotten leaves nothing
        m.b.app.drafts.insert("pid:p-1".into(), "A plan".into());
        m.b.app.open_pc(Some(two));
        assert!(m.b.app.drafts.is_empty());
        m.b.app.open_pc(Some(one.clone()));
        assert_eq!(m.box_of("pid:p-1"), "A plan");
        m.b.app.forget();
        assert!(m.b.app.store.drafts(&one.public).is_empty() && m.b.app.drafts.is_empty());
    }
    /// what is put into a box by a page, a command or another choice joins what is written there
    #[test]
    fn nothing_takes_the_place_of_what_is_written() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("chat-end", "joined");
        m.b.app.drafts.insert("sid:s-1".into(), "My own words".into());
        m.b.app.set_done("back:s-1:300|", &json!({"sid": "s-1", "draft": "Put the newest first"}));
        assert_eq!(m.box_of("sid:s-1"), "My own words\n\nPut the newest first");
        // another project for the message
        m.b.app.go_root(Screen::Home);
        m.b.app.set_where(None);
        m.b.app.drafts.insert("new:chat".into(), "First".into());
        m.b.app.drafts.insert("pid:p-1".into(), "Second".into());
        m.b.app.set_where(Some("p-1".into()));
        assert_eq!((m.box_of("pid:p-1"), m.box_of("new:chat")), ("Second\n\nFirst".into(), String::new()));
    }
    /// the web has a box of its own, whichever project is chosen: the words go along, and a file is refused before it is lost
    #[test]
    fn a_question_for_the_web_goes_out_whole() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "web-box");
        m.b.app.set_mode(Mode::Say);
        m.b.app.set_where(Some("p-1".into()));
        m.b.app.drafts.insert("pid:p-1".into(), "When do bees sleep?".into());
        m.b.app.set_mode(Mode::Web);
        assert_eq!((m.b.app.place_now().as_deref(), m.box_of("new:chat").as_str()), (Some("new:chat"), "When do bees sleep?"));
        m.b.rest();
        m.tap("Send");
        assert_eq!(m.sent("research_ask").iter().map(|x| x.1.clone()).collect::<Vec<_>>(), [json!({"q": "When do bees sleep?"})]);
    }
    /// the microphone belongs to the box it was pressed in. Away from there it is off, and what was said waits in that box
    #[test]
    fn the_microphone_goes_off_with_its_page() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("chat-end", "mic-left");
        m.b.app.drafts.clear();
        m.tap("Speak");
        assert!(matches!(m.b.app.speech.ear, Some((_, speech::Ear::On(..)))));
        m.b.app.go(Screen::Pc);
        m.b.app.speech_tick();
        assert!(!matches!(m.b.app.speech.ear, Some((_, speech::Ear::On(..)))), "it still listens");
        let hear = |m: &Mended| m.asked.try_iter().filter_map(|c| if let Cmd::Hear { tag, data, .. } = c { Some((tag, data.len())) } else { None }).collect::<Vec<_>>();
        let l = hear(&m);
        assert!(l.len() == 1 && l[0].1 > 0, "{:?}", l);
        // another chat's microphone does not throw that away
        m.b.app.go(Screen::Session("s-4".into()));
        m.b.app.answer_as("transcript:s-4", talk(json!({"sid": "s-4", "title": "Garden plan"})));
        m.b.rest();
        m.tap("Speak");
        m.b.app.on_reply(l[0].0.clone(), Ok(json!({"text": "Make it blue"})));
        assert_eq!((m.box_of("sid:s-1").as_str(), m.box_of("sid:s-4").as_str()), ("Make it blue", ""));
        assert!(m.sent("send").is_empty() && matches!(&m.b.app.speech.ear, Some((p, speech::Ear::On(..))) if p == "sid:s-4"));
    }
    /// a message that waits for its model has a Stop, and stopped here its words are in the box again. Stopped elsewhere they are not
    #[test]
    fn a_waiting_message_can_be_stopped() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("chat-end", "waits");
        m.b.app.drafts.clear();
        m.b.app.hear(9001, "working", json!({"on": false}));
        let waits = json!({"waiting": {"text": "Draw me a map", "files": [], "why": "Qwen is being loaded"}});
        let back = json!({"waiting": null, "back": {"text": "Draw me a map", "files": []}});
        m.b.app.hear(9002, "waiting", waits.clone());
        m.b.rest();
        m.sent("stop");
        m.tap("Stop");
        assert_eq!(m.sent("stop").len(), 1);
        m.b.app.on_reply("act:stop@s-1".into(), Ok(json!({"ok": true})));
        m.b.app.hear(9003, "waiting", back.clone());
        assert_eq!(m.box_of("sid:s-1"), "Draw me a map");
        m.b.app.drafts.clear();
        m.b.app.hear(9004, "waiting", waits);
        m.b.app.hear(9005, "waiting", back);
        assert_eq!(m.box_of("sid:s-1"), "");
    }
    /// two quick taps are one: they ask, and do not forget the PC; and one yes is one
    #[test]
    fn two_quick_taps_are_one() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "quick-taps");
        let one = pin("Study PC", 7);
        m.b.app.open_pc(Some(one));
        m.link(true);
        m.b.app.go_root(Screen::Pc);
        m.b.rest();
        m.tap_twice("Forget this PC");
        m.b.rest();
        assert!(m.b.app.pc.is_some());
        m.tap("Tap again to forget");
        assert!(m.b.app.pc.is_none());

        let mut m = Mended::at("home", "one-yes");
        m.b.app.open_sheet(Sheet::Ask("Delete \"Garden plan\"? It cannot be brought back.".into(), "chat_delete".into(), json!({"sid": "s-4"}), "gone@s-4".into(), String::new()));
        m.b.rest();
        m.tap_twice("Yes, do it");
        m.b.rest();
        assert_eq!(m.sent("chat_delete").len(), 1);
    }
    /// what never asks is switched on with two taps that are two: a double tap only asks, in a chat and on a page of the settings
    #[test]
    fn a_double_tap_does_not_switch_auto_plus_on() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("chat-end", "plus-twice");
        m.b.app.open_sheet(Sheet::Free);
        m.b.rest();
        m.tap_twice("Auto+");
        m.b.rest();
        assert!(m.b.app.sheet == Some(Sheet::Free) && m.sent("chat_set").is_empty());
        m.tap("Tap again for Auto+");
        assert_eq!(m.sent("chat_set").len(), 1);

        let mut m = Mended::at("home", "plus-page");
        let opt = |v: &str, t: &str, sure: bool| json!({"v": v, "t": t, "say": "", "sure": sure});
        m.b.app.go(Screen::Set("p:roles".into(), "p-1".into()));
        m.b.app.answer_as("setp:p:roles|p-1", json!({"title": "Permissions", "items": [{"k": "pick", "key": "free", "t": "Permission mode", "say": "", "value": "auto", "options": [opt("auto", "Auto", false), opt("auto+", "Auto+", true)]}]}));
        m.b.app.open_sheet(Sheet::Pick("p:roles".into(), "p-1".into(), "free".into()));
        m.b.rest();
        m.tap_twice("Auto+");
        m.b.rest();
        assert!(m.sent("set_do").is_empty());
        // (its name for a screen reader stays the same)
        m.tap("Auto+");
        assert_eq!(m.sent("set_do").iter().map(|x| x.1["value"].clone()).collect::<Vec<_>>(), [json!("auto+")]);
    }
    /// a plan has the buttons that the PC says, under the names of its states
    #[test]
    fn a_plan_has_the_buttons_it_needs() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("plan", "plan-does");
        let all = ["Do it", "Go on", "Apply", "Plan it again", "Stop"];
        for (state, want) in [("planning", &["Stop"][..]), ("plan_ready", &["Do it", "Plan it again"]), ("running", &["Stop"]), ("stopped", &["Go on", "Plan it again"]), ("interrupted", &["Go on", "Plan it again"]), ("done", &["Apply", "Plan it again"]), ("refused", &["Plan it again"])] {
            m.b.app.answer_as("plan:l-1", plan(state));
            let l = m.b.controls();
            let l: Vec<&str> = all.into_iter().filter(|n| l.iter().any(|x| x.0 == *n)).collect();
            assert_eq!(l, want, "{}", state);
        }
        m.b.app.answer_as("plan:l-1", plan("plan_ready"));
        m.b.rest();
        m.sent("plan_do");
        m.tap("Do it");
        assert_eq!(m.sent("plan_do")[0].1, json!({"id": "l-1", "do": "run"}));
    }
    /// words to change that stand inside a card open their sheet, and what is written goes to the PC
    #[test]
    fn a_line_inside_a_card_can_be_changed() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "in-card");
        m.b.app.go(Screen::Set("p:memory".into(), "p-1".into()));
        m.b.app.answer_as("setp:p:memory|p-1", json!({"title": "Memory", "items": [{"k": "card", "items": [{"k": "words", "key": "goal", "t": "What it is for", "say": "", "value": "A page", "max": 400, "lines": 1}]}]}));
        m.b.rest();
        let l = m.b.controls();
        let at = l.iter().find(|(n, _)| n.contains("What it is for")).unwrap_or_else(|| panic!("{:?}", l)).1;
        m.b.press(at);
        m.b.rest();
        assert!(m.b.app.sheet == Some(Sheet::Words("p:memory".into(), "p-1".into(), "goal".into())) && m.b.app.field == "A page");
        m.b.app.field = "A page for the family".into();
        m.tap("Save");
        assert_eq!(m.sent("set_do")[0].1["value"], json!("A page for the family"));
    }
    /// a chat or a page that did not come says why, and can be asked for once more
    #[test]
    fn what_did_not_come_can_be_asked_for_again() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "try-again");
        m.b.app.go(Screen::Session("s-4".into()));
        m.b.app.on_reply("transcript:s-4".into(), Err("no answer from the PC in time".into()));
        m.b.rest();
        m.sent("transcript");
        m.tap("Try again");
        assert_eq!(m.sent("transcript").len(), 1);
        m.b.app.answer_as("transcript:s-4", talk(json!({"sid": "s-4", "title": "Garden plan"})));
        m.b.rest();
        assert!(!m.has("Try again"));
    }
    /// a text that was put away for others is asked for when its page is opened again
    #[test]
    fn a_page_that_was_put_away_comes_again() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "put-away");
        m.b.app.read.clear();
        m.b.app.go(Screen::Read("sid:s-1|w-9|2".into()));
        let l = m.sent("page");
        assert!(l.len() == 1 && l[0].1["id"] == json!("w-9") && l[0].1["n"] == json!(2), "{:?}", l);
    }
    /// another address for the PC: with the usual port when none is written, kept in the list too, and nothing waits for an answer
    /// that will not come
    #[test]
    fn another_address_is_taken_whole() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("home", "address");
        m.b.app.open_pc(Some(pin("Study PC", 7)));
        m.link(true);
        m.b.app.go_root(Screen::Pc);
        m.b.app.act("pause@p-1", "pause", json!({"pid": "p-1", "how": "now"}));
        m.b.app.addr_edit = "10.0.0.5".into();
        m.b.rest();
        let l = m.b.controls();
        let at = l.iter().find(|(n, _)| n == "Use").unwrap_or_else(|| panic!("{:?}", l)).1;
        m.b.press(at);
        let want = format!("10.0.0.5:{}", odlink::DEFAULT_PORT);
        assert_eq!((m.b.app.pc.as_ref().map(|p| p.addr.clone()), m.b.app.pcs[0].addr.clone()), (Some(want.clone()), want));
        assert!(m.b.app.busy.is_empty());
    }
    /// a phone on its side with its keyboard open: Send is in sight, whatever stands in the box and over it
    #[test]
    fn send_is_in_sight_over_the_keyboard() {
        let _turn = crate::theme::turn();
        for size in [egui::vec2(915.0, 200.0), egui::vec2(780.0, 170.0), egui::vec2(412.0, 420.0)] {
            let mut m = Mended::sized("long-message", "low", size);
            for queue in [0, 3] {
                let l: Vec<Value> = (0..queue).map(|n| json!({"id": format!("q{}", n), "text": "One more thing", "files": []})).collect();
                m.b.app.hear(9001 + queue, "queue", json!({"queue": l}));
                let l = m.b.controls();
                let at = l.iter().find(|(n, _)| n == "Send" || n == "Send when it is done").unwrap_or_else(|| panic!("{:?}: {:?}", size, l)).1;
                assert!(at.y < size.y - 12.0 && at.y > 0.0, "{:?} at {:?}", size, at);
            }
        }
    }
    /// something can be tried, or something waits in a project that only the PC shows: the line on the first page says so and its sheet stays
    #[test]
    fn what_can_be_tried_stays_in_sight() {
        let _turn = crate::theme::turn();
        let mut m = Mended::at("try", "stays");
        assert!(m.b.app.needs_count() == 0 && m.b.app.for_owner());
        let v = m.b.app.needs.clone().unwrap();
        m.b.app.answer_as("needs", v);
        m.b.rest();
        assert!(m.b.app.sheet == Some(Sheet::Needs));
        m.b.app.answer_as("needs", json!({"cards": [], "escalations": [], "hidden": 1}));
        m.b.rest();
        assert!(m.b.app.sheet == Some(Sheet::Needs) && m.b.app.for_owner());
        m.b.app.answer_as("needs", json!({"cards": [], "escalations": [], "hidden": 0}));
        m.b.rest();
        assert!(m.b.app.sheet != Some(Sheet::Needs) || m.b.app.sheet_off);
    }
}
