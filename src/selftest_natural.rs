// The natural voices (voice\natural.rs, voice\voices.rs) with a stand-in for their program (test\fake-voice.mjs, which speaks tones): no
// graphics card, no microphone. What must hold: this PC only; the best voice that keeps up speaks, and the small one whenever that one
// cannot; a local model gets the whole card before it starts; a made voice stays the owner's. A child module of selftest.rs (its T).
use super::*;
use crate::voice::natural::{make, stop, Keeper, Now, Where, SAMPLE};
use crate::voice::voices::{forget, keep, list, pick, Pick, Speaker};
use crate::voice::{engine, tts, Settings};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// how much of a sound is one tone (0-1)
pub fn tone(x: &[f32], sr: u32, hz: f32) -> f32 {
    let (mut a, mut b, mut e) = (0f64, 0f64, 1e-9f64);
    for (i, v) in x.iter().enumerate() {
        let w = std::f64::consts::TAU * hz as f64 * i as f64 / sr as f64;
        a += *v as f64 * w.cos();
        b += *v as f64 * w.sin();
        e += (*v as f64).powi(2);
    }
    (2.0 * (a * a + b * b) / (e * x.len().max(1) as f64)) as f32
}
fn until(ms: u64, f: impl Fn() -> bool) -> bool {
    let end = now_ms() + ms;
    while !f() {
        if now_ms() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

pub fn natural_e2e(t: &mut T, llm: &Path, base: &Path) {
    let ab = base.join("natural");
    let fake = ab.join("fake");
    for d in ["cards", "sessions", "state", "ws", "fake"] {
        let _ = std::fs::create_dir_all(ab.join(d));
    }
    let models = crate::voice::models_dir(llm);
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    for (k, d) in [("QD_CARDS", "cards"), ("QD_SESSIONS", "sessions"), ("QD_STATE", "state"), ("QD_WORKSPACE", "ws"), ("QD_QWEN_FLAG", "qwen-mode.on"), ("QD_CLAUDE_CONFIG", "claude-config")] {
        over.insert(k, ab.join(d).to_string_lossy().into());
    }
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    // (model mode is on in this test: a model may start)
    let _ = std::fs::write(ab.join("qwen-mode.on"), "");
    let cfg = Config::load(&|k| over.get(k).cloned());
    let old = std::env::var_os("QD_FAKE_VOICE");
    unsafe {
        std::env::remove_var("QD_FAKE_VOICE");
        std::env::set_var("ZZ_TEST_TOKEN", "made-up");
    }
    // ---- which voice, without the natural ones
    let w = Where::new(&cfg);
    let small = |p: &Pick| p.natural.is_none() && p.small.as_deref() == Some("am_michael");
    let l = list(&models, &w);
    t.check("natural voice: without its files a ready-made small voice is the choice, not the robot", !w.speaks() && small(&pick("", &models, &w)) && small(&pick("natural:US_Emma", &models, &w)), format!("{:?}", pick("", &models, &w)));
    t.check("natural voice: the list has the small voices by name, and the robot last", l.len() >= 5 && l[0].name == "Michael, American" && l.iter().any(|v| v.name == "George, British") && l.last().is_some_and(|v| v.id == "robot") && l.iter().all(|v| v.group != "Natural"), format!("{:?}", l.iter().map(|v| &v.id).collect::<Vec<_>>()));
    // ---- and with them
    unsafe { std::env::set_var("QD_FAKE_VOICE", &fake) };
    for f in ["natural.gguf", "maker.gguf"] {
        let _ = std::fs::write(fake.join(f), "x");
    }
    let w = Where::new(&cfg);
    let of = |id: &str| pick(id, &models, &w);
    let james = Some(Speaker::Ready("US_James".into()));
    t.check("natural voice: with its files it is the choice, with a small voice beside it for when the card is busy", of("") == Pick { small: Some("am_michael".into()), natural: james.clone() }, format!("{:?}", of("")));
    t.check("natural voice: what the owner picks counts, and a voice that is gone falls back to the best one", of("small:bm_george") == Pick { small: Some("bm_george".into()), natural: None } && of("robot") == Pick { small: None, natural: None } && of("natural:UK_George").natural == Some(Speaker::Ready("UK_George".into())) && of("mine:gone").natural == james && of("small:../x").natural == james, "");
    let log = || -> Vec<Value> { std::fs::read_to_string(fake.join("log.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect() };
    let starts = || log().into_iter().filter(|l| l["start"].is_array()).collect::<Vec<_>>();
    let last_pid = || starts().last().and_then(|l| l["pid"].as_u64()).unwrap_or(0) as u32;
    let speed = w.state.join("speed.json");
    // ---- it starts, is measured, and speaks
    let taken = Arc::new(AtomicBool::new(false));
    let new = || {
        let x = taken.clone();
        Keeper::new(w.clone(), Box::new(move || x.load(Ordering::SeqCst)), Box::new(|| {}))
    };
    let is = |k: &Keeper, f: fn(&Now) -> bool| f(&k.now());
    let k = new();
    std::thread::sleep(Duration::from_millis(500));
    t.check("natural voice: nothing starts before it is wanted", starts().is_empty() && k.now() == Now::Off, "");
    k.want(true);
    t.check("natural voice: it gets ready, and a reply waits for it", k.ready(Duration::from_secs(20)) && is(&k, |n| matches!(n, Now::Ready(x) if *x > 2.0)), format!("{:?}", k.now()));
    let s = starts();
    let args: Vec<&str> = s.first().and_then(|l| l["start"].as_array()).into_iter().flatten().filter_map(Value::as_str).collect();
    let after = |n: &str| args.iter().position(|a| *a == n).and_then(|i| args.get(i + 1)).copied().unwrap_or("");
    t.check("natural voice: its server listens on this PC only, without a web page, on the graphics card", after("--host") == "127.0.0.1" && args.contains(&"--no-ui") && after("--backend") == "vulkan" && after("--device") == "0", format!("{:?}", args));
    t.check("natural voice: it is not given keys or sign-ins", s.first().is_some_and(|l| l["secrets"] == json!([])), format!("{:?}", s.first().map(|l| &l["secrets"])));
    t.check("natural voice: its speed on this PC is measured once and kept", speed.is_file() && log().iter().filter(|l| l["say"].is_object()).count() == 2, format!("{}", log().len()));
    let who = Speaker::Ready("UK_George".into());
    let r = k.say(&who, "It took twelve minutes.");
    let said = log().pop().unwrap_or_default()["say"].clone();
    t.check("natural voice: it reads the words with the voice that was picked", r.as_ref().is_ok_and(|(x, sr)| *sr == 44100 && tone(x, *sr, 300.0) > 0.9) && said["input"] == json!("It took twelve minutes.") && said["options"]["voice_id"] == json!("UK_George"), said.to_string());
    // ---- a reply with numbers through the engine's own path; then a local model takes the card in the middle of it
    let paths = tts::Paths { models: models.clone(), dll: crate::voice::ort_dll(llm) };
    let mut tt = engine::Small::new(paths);
    let set = Settings { respell: "Mythos = mith oss".into(), ..Default::default() };
    let mut by = of("");
    let a = engine::say(&mut tt, &k, &mut by, &set, "Mythos ran 12 checks.");
    let said = log().pop().unwrap_or_default()["say"]["input"].clone();
    t.check("natural voice: numbers are read as words, and the owner's own spellings count", said == json!("mith oss ran twelve checks."), said.to_string());
    let slow = engine::say(&mut tt, &k, &mut by, &Settings { speed: 0.8, ..set.clone() }, "Mythos ran 12 checks.");
    let len = |r: &Result<Vec<f32>, String>| r.as_ref().map(|x| x.len() as f32 / 48000.0).unwrap_or(0.0);
    t.check("natural voice: the owner's speed counts, without changing the pitch", (len(&slow) / len(&a) - 1.25).abs() < 0.03 && slow.as_ref().is_ok_and(|x| tone(&x[9600..x.len() - 9600], 48000, 300.0) > 0.8), format!("{:.2} s, {:.2} s", len(&a), len(&slow)));
    let pid = last_pid();
    taken.store(true, Ordering::SeqCst);
    let gone = until(3000, || !pid_alive(pid));
    t.check("natural voice: while it reads, the small voice is not in memory", !tt.here(), "");
    let b = engine::say(&mut tt, &k, &mut by, &set, "And the second sentence goes on.");
    t.check("natural voice: a local model takes the card, and the small voice reads on in the same reply", a.as_ref().is_ok_and(|x| tone(x, 48000, 300.0) > 0.8) && gone && by.natural.is_none() && b.as_ref().is_ok_and(|x| x.len() > 40000 && tone(x, 48000, 300.0) < 0.3), format!("gone {} by {:?} {:.1} s", gone, by, len(&b)));
    let n = starts().len();
    std::thread::sleep(Duration::from_millis(2500));
    t.check("natural voice: it stays away while the model needs the card", is(&k, |n| *n == Now::Busy) && starts().len() == n && !k.ready(Duration::from_millis(100)), format!("{:?}", k.now()));
    taken.store(false, Ordering::SeqCst);
    t.check("natural voice: and comes back when there is room again, without measuring again", until(20000, || is(&k, |n| matches!(n, Now::Ready(_)))), format!("{:?}", k.now()));
    // ---- Vabrik's own start of a model: the card is free before the model's program runs
    let _ = std::fs::write(ab.join("cards").join("big.json"), json!({"id": "big", "label": "Big", "description": "test", "kind": "llama-server", "server": {"command": "no-such-llama-server.exe", "args": [], "port": 18431}, "guard": {"budgetChars": 40000}, "api": {"modelId": "big", "contextWindow": 8192, "maxTokens": 1024, "reasoning": false}, "roles": ["coder"]}).to_string());
    let (be, _rx) = Shared::new(Config::load(&|k| over.get(k).cloned()));
    let pid = last_pid();
    let up = pid_alive(pid);
    let r = be.start_model("big");
    let dead = !pid_alive(pid);
    t.check("natural voice: starting a local model ends it first", up && dead, format!("up {} dead {} {:?}", up, dead, r.as_ref().map(|v| v["phase"].clone())));
    let _ = be.stop_model();
    k.quit();
    // ---- the card is full; too slow; it does not start at all
    let small_card = |free: f64| std::fs::write(fake.join("card.json"), json!({"free": free, "total": 16e9}).to_string());
    let _ = small_card(2e9);
    let n = starts().len();
    let k = new();
    k.want(true);
    t.check("natural voice: a full graphics card is left alone, and the page says so", !k.ready(Duration::from_secs(5)) && k.now() == Now::Busy && starts().len() == n && k.now().line().contains("full"), format!("{:?}", k.now()));
    let _ = small_card(15e9);
    t.check("natural voice: when the other program is done it starts by itself", until(20000, || is(&k, |n| matches!(n, Now::Ready(_)))), format!("{:?}", k.now()));
    k.quit();
    t.check("natural voice: switching voice chat off ends its server", until(3000, || !pid_alive(last_pid())), "");
    let _ = std::fs::write(fake.join("card.json"), "null");
    let _ = std::fs::write(fake.join("slow"), "");
    let k = new();
    k.want(true);
    let slow = !k.ready(Duration::from_secs(30)) && is(&k, |n| matches!(n, Now::Slow(x) if *x < 1.0));
    let (n, dead) = (starts().len(), until(3000, || !pid_alive(last_pid())));
    std::thread::sleep(Duration::from_millis(2500));
    t.check("natural voice: a PC that makes it slower than speech uses the small voice, and does not try over and over", slow && dead && starts().len() == n && starts().last().is_some_and(|l| l["start"].to_string().contains("\"cpu\"")), format!("{:?}", k.now()));
    k.quit();
    let _ = std::fs::remove_file(fake.join("slow"));
    let _ = std::fs::remove_file(fake.join("card.json"));
    let _ = std::fs::write(fake.join("crash"), "");
    let n = starts().len();
    let k = new();
    k.want(true);
    let failed = until(20000, || starts().len() == n + 3 && is(&k, |n| matches!(n, Now::Failed(_))));
    std::thread::sleep(Duration::from_millis(2500));
    t.check("natural voice: a program that does not start is tried three times, then left, and the page says why", failed && starts().len() == n + 3 && k.now().line().starts_with("The small voice speaks:"), format!("{:?} {}", k.now(), starts().len() - n));
    k.quit();
    let _ = std::fs::remove_file(fake.join("crash"));
    // ---- a voice from a description
    let no = AtomicBool::new(false);
    t.check("a made voice: an empty description is refused", make(&w, " deep ", 1, &no).is_err(), "");
    let m = make(&w, "A calm older woman,\n with a \"low\" voice", 7, &no);
    let asked = log().pop().unwrap_or_default()["make"].clone();
    let has = |a: &Value, x: &str| a.as_array().into_iter().flatten().any(|v| v == x);
    t.check("a made voice: the maker gets the words and no recording", m.is_ok() && has(&asked, "A calm older woman, with a \"low\" voice") && has(&asked, "qwen3_tts") && !asked.to_string().contains("voice-ref"), asked.to_string());
    let m = m.unwrap_or_default();
    t.check("a made voice: it needs a name", keep(&w.state, &m, "  ").is_err() && !list(&models, &w).iter().any(|v| v.group == "Yours"), "");
    let id = keep(&w.state, &m, " The  old one ").unwrap_or_default();
    let l = list(&models, &w);
    t.check("a made voice: kept, it is first in the list under its name", l.first().is_some_and(|v| v.id == id && v.name == "The old one" && v.group == "Yours"), format!("{} {:?}", id, l.first().map(|v| &v.name)));
    let k = new();
    k.want(true);
    k.ready(Duration::from_secs(20));
    let who = of(&id).natural;
    let r = who.as_ref().map(|x| k.say(x, "Welcome.")).unwrap_or(Err("no voice".into()));
    let said = log().pop().unwrap_or_default()["say"].clone();
    t.check("a made voice: the natural voice speaks in the way of its recording", r.is_ok_and(|(x, sr)| tone(&x, sr, 500.0) > 0.9) && said["reference_text"] == json!(SAMPLE) && str_of(&said["voice_ref"], "path").ends_with("voice.wav") && Path::new(str_of(&said["voice_ref"], "path")).starts_with(&w.state), said.to_string());
    k.quit();
    let _ = std::fs::remove_file(fake.join("maker.gguf"));
    let w2 = Where::new(&cfg);
    let r = make(&w2, "A cheerful young man", 3, &no);
    let asked = log().pop().unwrap_or_default()["make"].clone();
    t.check("a made voice: without the voice maker the natural voice makes it itself", r.is_ok() && has(&asked, "ming3_tts") && has(&asked, "instruct=A cheerful young man"), asked.to_string());
    let _ = std::fs::write(fake.join("mute"), "");
    t.check("a made voice: when nothing comes out it says so", make(&w, "A cheerful young man", 3, &no).is_err_and(|e| e.contains("Try other words")), "");
    t.check("a made voice: only the owner's own can be deleted, and it is gone then", forget(&w.state, "small:am_michael").is_err() && forget(&w.state, "mine:..").is_err() && forget(&w.state, &id).is_ok() && of(&id).natural == james && models.join("voices").join("am_michael.bin").is_file(), "");

    stop();
    unsafe {
        std::env::remove_var("ZZ_TEST_TOKEN");
        match old {
            Some(v) => std::env::set_var("QD_FAKE_VOICE", v),
            None => std::env::remove_var("QD_FAKE_VOICE"),
        }
    }
    // ---- only natural.rs starts a program or opens a connection, and only to this PC
    let src = desk_dir(llm).join(crate::os::rel(r"src\voice"));
    let mut hits = vec![];
    for f in std::fs::read_dir(&src).into_iter().flatten().flatten() {
        let (n, s) = (f.file_name().to_string_lossy().into_owned(), std::fs::read_to_string(f.path()).unwrap_or_default());
        for k in ["TcpStream", "UdpSocket", "TcpListener", "std::net", "Command::new", "exec_out", "spawn_hidden"] {
            if s.contains(k) && n != "natural.rs" {
                hits.push(format!("{}: {}", n, k));
            }
        }
        if n == "natural.rs" {
            let count = |k: &str| s.matches(k).count();
            if (count("TcpStream::connect"), count("&([127, 0, 0, 1], port).into()"), count("TcpListener::bind"), count("bind((\"127.0.0.1\", 0))"), count("UdpSocket"), count("http://") + count("https://"), count("Command::new")) != (1, 1, 1, 1, 0, 0, 1) {
                hits.push("natural.rs reaches further than this PC".into());
            }
        }
    }
    t.check("voice: only the natural voice's file starts a program or opens a connection, and only to 127.0.0.1", src.join("natural.rs").is_file() && hits.is_empty(), format!("{:?}", hits));
}
