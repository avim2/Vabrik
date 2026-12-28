// The tool listen (listen.rs, spectrum.rs, extensions\toolbox.ts), end to end: the real Pi with a stand-in model that really calls
// it, and the stand-in Claude, Codex and Gemini programs through Vabrik's own tool server. The sounds are made up here, so what
// is in them is known. What must hold: the model is told the true times and frequencies; one that sees gets the picture, one that
// does not gets the words alone; no card is shown; only files of this chat and of its folder are measured, by every way out that a
// path can take; a company's model gets nothing from a folder that stays on this PC; pictures go with the chat; an hour of sound
// takes a few seconds and little memory. Nothing is sent anywhere, and no sounds are named here (the small model for it is
// checked in voice\sounds.rs).
use super::arch_t::{runs_log, turn, turn_with};
use super::research_t::get_log;
use super::{exec_out, Ev, T};
use crate::attach;
use crate::chain::git;
use crate::core::{Backend, Shared};
use crate::spectrum::made::{knocks, mix, of, save, save_at, sine};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const KNOCKS: [f64; 3] = [1.0, 2.5, 4.25];

pub fn listen_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("listen");
    let ws = ab.join("ws");
    let kept = ab.join("mixed").join("programs");
    let (chome, ahome) = (ab.join("codex-home"), ab.join("agy-home"));
    for d in [&ab.join("cards"), &ab.join("outside"), &ab.join("no-voice"), &ws.join("sub"), &ws.join(".git"), &ws.join(".agents"), &ab.join("state"), &ab.join("claude"), &ab.join("codex"), &ab.join("gemini"), &kept.join("p1"), &chome, &ahome, &ab.join("claude-config")] {
        let _ = std::fs::create_dir_all(d);
    }
    // the sounds: a hum of 50 Hz with three knocks; one tone; and a tone that is somewhere else than in the first
    let hum = mix(&of(6.0, |t| 0.05 * sine(50.0, t)), &knocks(6.0, &KNOCKS, 0.8));
    let tone = of(4.0, |t| 0.25 * sine(880.0, t));
    for p in [ab.join("knocks.wav"), ws.join("sub").join("knocks.wav"), ab.join("claude").join("knocks.wav"), ab.join("codex").join("knocks.wav"), ab.join("gemini").join("knocks.wav")] {
        save(&p, &[&hum]);
    }
    for p in [ws.join("tone.wav"), ab.join("tone.wav"), ab.join("foreign.wav"), ab.join("outside").join("far.wav"), ws.join(".git").join("in.wav"), ws.join(".agents").join("in.wav"), ab.join("state").join("in.wav"), kept.join("p1").join("kept.wav"), ab.join("mixed").join("open.wav")] {
        save(&p, &[&tone]);
    }
    let _ = std::fs::write(ws.join("note.txt"), "no sound at all\n");
    exec_out("cmd.exe", &["/c", "mklink", "/J", &ws.join("way-out").to_string_lossy(), &ab.join("outside").to_string_lossy()], 20000);

    stand(t, llm, &ab, &kept, pids, "the tool listen", |t, be, ev, cfg, me| {
        run(t, be, ev, cfg, &ab, me);
        // (in here, where the small model that names sounds is not at hand: it would be counted too)
        hour(t, &ab);
    });
}
/// a Vabrik of its own in `ab`, with the stand-in models of all four kinds of program, for this part and for the toolbox's
/// (selftest_tools.rs). `ab` holds cards, sessions, state, ws, and a folder for each company's project; `kept` stays on this PC
pub(super) fn stand(t: &mut T, llm: &Path, ab: &Path, kept: &Path, pids: &mut Vec<u32>, what: &str, f: impl FnOnce(&mut T, &Backend, &mut Ev, &Config, &str)) {
    let (chome, ahome) = (ab.join("codex-home"), ab.join("agy-home"));
    for d in [&ab.join("cards"), &ab.join("no-voice"), &ab.join("ws"), &ab.join("state"), &ab.join("claude"), &ab.join("codex"), &ab.join("gemini"), &ab.join("mixed"), &ab.join("claude-config"), &chome, &ahome] {
        let _ = std::fs::create_dir_all(d);
    }
    let node = Config::load(&|_| None).node;
    let Some(port) = std::net::TcpListener::bind(("127.0.0.1", 0)).ok().and_then(|l| l.local_addr().ok()).map(|a| a.port()) else { return };
    let test = desk_dir(llm).join("test");
    let Ok(mut model) = Command::new(&node).arg(test.join("fake-listen.mjs")).arg(port.to_string()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        t.check(&format!("(setup) the stand-in model for {} starts", what), false, "node did not start");
        return;
    };
    pids.push(model.id());
    let me = format!("http://127.0.0.1:{}", port);
    super::wait_until(10000, || crate::core::http_status(&format!("{}/health", me), 800) == Some(200));

    let logs = [("FAKE_CLAUDE_LOG", ab.join("claude.jsonl")), ("FAKE_CODEX_LOG", ab.join("codex.jsonl")), ("FAKE_AGY_LOG", ab.join("agy.jsonl")), ("FAKE_AGY_HOME", ahome.clone())];
    unsafe { logs.iter().for_each(|(k, v)| std::env::set_var(k, v)) };
    let voice = std::env::var("QD_VOICE_DIR").ok();
    unsafe { std::env::set_var("QD_VOICE_DIR", ab.join("no-voice")) };
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    for (k, d) in [("QD_CARDS", "cards"), ("QD_SESSIONS", "sessions"), ("QD_STATE", "state"), ("QD_WORKSPACE", "ws"), ("QD_QWEN_FLAG", "qwen-mode.on"), ("QD_CLAUDE_CONFIG", "claude-config"), ("QD_CODEX_HOME", "codex-home")] {
        over.insert(k, ab.join(d).to_string_lossy().into());
    }
    for (k, f) in [("QD_CLAUDE_BIN", "fake-claude.mjs"), ("QD_CODEX_BIN", "fake-codex.mjs"), ("QD_AGY_BIN", "fake-agy.mjs")] {
        over.insert(k, test.join(f).to_string_lossy().into());
    }
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(r"app\test\agent-dir").to_string_lossy().into());
    over.insert("QD_LOCAL_ONLY_ROOTS", kept.to_string_lossy().into());
    for (id, sees) in [("seeing", true), ("blind", false)] {
        let card = json!({"id": id, "label": format!("Listener {}", id), "description": "test", "kind": "endpoint", "endpoint": {"baseUrl": format!("{}/v1", me)},
            "api": {"modelId": "fake", "contextWindow": 32768, "maxTokens": 4096, "reasoning": false, "thinkingLevels": ["off"], "effortDefault": "off", "pictures": sees}, "guard": {"budgetChars": 40000}, "notes": "test only"});
        let _ = std::fs::write(ab.join("cards").join(format!("{}.json", id)), card.to_string());
    }
    for f in [ab.join("claude-config"), chome.clone()] {
        let _ = std::fs::write(f.join("fake-signed-in"), "test");
    }
    let _ = std::fs::write(ahome.join("signed-in"), "x");
    let cfg = Config::load(&|k| over.get(k).cloned());
    for d in ["claude", "codex", "gemini", "mixed"] {
        let r = ab.join(d);
        for a in [&["init", "-q", "-b", "main"][..], &["config", "user.name", "Owner Test"], &["config", "user.email", "owner@example.invalid"], &["add", "-A"], &["commit", "-q", "-m", "first"]] {
            let _ = git(&cfg, a, &r);
        }
    }
    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(t, &be, &mut ev, &cfg, &me)));
    if res.is_err() {
        t.check(&format!("{} end-to-end ran without a panic", what), false, "panic");
    }
    pids.extend(be.spawned_pids());
    be.shutdown();
    std::thread::sleep(Duration::from_millis(1200));
    let _ = model.kill();
    unsafe {
        logs.iter().for_each(|(k, _)| std::env::remove_var(k));
        match voice {
            Some(v) => std::env::set_var("QD_VOICE_DIR", v),
            None => std::env::remove_var("QD_VOICE_DIR"),
        }
    }
}

/// what the tool said in these events, and whether it was an error
pub(super) fn got(evs: &[Value], sid: &str) -> (String, bool) {
    let l: Vec<&Value> = evs.iter().filter(|v| v["sid"] == json!(sid) && v["t"] == json!("tool_end")).collect();
    (l.iter().map(|v| str_of(v, "text")).collect::<Vec<_>>().join("\n--\n"), l.iter().any(|v| v["isError"] == json!(true)))
}
pub(super) fn cards(evs: &[Value]) -> usize {
    evs.iter().filter(|v| v["t"] == json!("approval")).count()
}
/// the three knocks and the hum, as they truly are
fn true_to_it(s: &str) -> bool {
    KNOCKS.iter().all(|k| s.contains(&format!("  {} ", crate::spectrum::time(*k, 0.01)))) && s.contains("Sudden events: 3") && s.contains("50.0 Hz") && s.contains("the hum of 50 Hz mains power")
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path, me: &str) {
    let id = |v: &Value| str_of(v, "id").to_string();
    let ws = ab.join("ws");
    let take = |n: &str| attach::take(cfg, &ab.join(n), false, &|_| {}).unwrap_or_default();
    let (knock, foreign) = (take("knocks.wav"), take("foreign.wav"));
    let ready = |m: &str| {
        let _ = be.stop_model();
        super::wait_until(8000, || !be.lock().running());
        let _ = be.start_model(m);
        super::wait_until(15000, || be.lock().model.phase == "ready")
    };
    let call = |v: Value| format!("CALL listen {}", v);
    // pictures and words of the last request to the stand-in model
    let last = || get_log(me).last().cloned().unwrap_or_default();
    let pics = |r: &Value| r["messages"].as_array().into_iter().flatten().flat_map(|m| m["pictures"].as_array().cloned().unwrap_or_default()).map(|p| js_string(&p)).collect::<Vec<_>>();
    let words = |r: &Value| r["messages"].as_array().into_iter().flatten().map(|m| str_of(m, "text").to_string()).collect::<Vec<_>>().join("\n");

    // ================================================================ A. a model on this PC
    t.check("(setup) the stand-in model that sees is ready", ready("seeing"), "");
    let sid = be.session_new(Some(&ws.to_string_lossy()), None).map(|s| id(&s)).unwrap_or_default();
    let (ok, evs) = turn_with(be, ev, &sid, &call(json!({"file": "knocks.wav"})), &[id(&knock)], 60000);
    let ((s, bad), r) = (got(&evs, &sid), last());
    t.check("Listen: a local model measures an attached sound by its name, without a card, and is told what is truly in it", ok && !bad && cards(&evs) == 0 && true_to_it(&s) && words(&r).contains("Sudden events: 3"), format!("{} {} {} {}", ok, bad, cards(&evs), s));
    t.check("Listen: one that sees gets the picture of the sound with it", pics(&r).len() == 1 && pics(&r)[0].starts_with("data:image/png;base64,iVBOR"), format!("{:?}", pics(&r)));
    t.check("Listen: the message with a sound tells the model that it can use the tool on it", words(&r).contains("call the tool listen with this name as file") && r["tools"].as_array().is_some_and(|a| a.iter().any(|x| x["name"] == json!("listen"))), words(&r).chars().take(1500).collect::<String>());
    t.check("Listen: without the small model it says that sounds are not named, and why", s.contains("Sounds by name: not named, because the small model for it is not on this PC"), &s);
    let (_, evs) = turn(be, ev, &sid, &call(json!({"file": "knocks.wav", "from": "0:02", "to": 3, "low": 30, "high": 100})), 60000);
    let (s, bad) = got(&evs, &sid);
    t.check("Listen: a closer look measures that stretch and those frequencies only", !bad && s.contains("Steady tones: 50.") && s.contains("0:02.00-0:03.00") && s.contains("30.0 Hz to 100 Hz") && s.contains("Sudden events: none"), &s);
    let (_, evs) = turn(be, ev, &sid, &call(json!({"file": "sub/knocks.wav", "file2": "tone.wav"})), 60000);
    let ((s, bad), r) = (got(&evs, &sid), last());
    t.check("Listen: two files of the folder are compared", !bad && cards(&evs) == 0 && s.contains("only in B: 880 Hz") && s.contains("only in A: 50.0 Hz") && s.contains("Sudden events: A 3, B 0") && !pics(&r).is_empty(), &s);

    // ---- what may not be asked for
    let state = ab.join("state").join("in.wav");
    let other = str_of(&foreign, "path").to_string();
    let far = ab.join("outside").join("far.wav");
    for (what, file) in [
        ("up and out of the folder", "../outside/far.wav".to_string()),
        ("a place outside the folder", far.to_string_lossy().into_owned()),
        ("through a link that leads out", "way-out/far.wav".into()),
        ("in .git", ".git/in.wav".into()),
        ("in .agents", ".agents/in.wav".into()),
        ("in Vabrik's own folder", state.to_string_lossy().into_owned()),
        ("another chat's file, by its place", other.clone()),
        ("another chat's file, by its name", "foreign.wav".into()),
        ("another chat's file, by its number", id(&foreign)),
        ("on another computer", r"\\127.0.0.1\c$\in.wav".into()),
    ] {
        // (as the first file, and as the one it is compared with)
        for ask in [json!({"file": file}), json!({"file": "tone.wav", "file2": file})] {
            let (_, evs) = turn(be, ev, &sid, &call(ask.clone()), 60000);
            let (s, bad) = got(&evs, &sid);
            t.check(&format!("Listen: refused{}: {}", if ask["file2"].is_null() { "" } else { " as a second file too" }, what), bad && !s.is_empty() && !s.contains("880 Hz") && !s.contains(" dB"), &s);
        }
    }
    for (what, ask, says) in [("a file without sound", json!({"file": "note.txt"}), "no sound in"), ("a time that is none", json!({"file": "tone.wav", "from": "soon"}), "from is not understood"), ("a stretch behind the end", json!({"file": "tone.wav", "from": 60}), "ends at 0:04.0")] {
        let (_, evs) = turn(be, ev, &sid, &call(ask), 60000);
        let (s, bad) = got(&evs, &sid);
        t.check(&format!("Listen: {} is answered in words", what), bad && s.contains(says), &s);
    }
    // ---- one that does not see
    t.check("(setup) the stand-in model that does not see is ready", ready("blind"), "");
    let blind = be.session_new(Some(&ws.to_string_lossy()), None).map(|s| id(&s)).unwrap_or_default();
    let (_, evs) = turn_with(be, ev, &blind, &call(json!({"file": "knocks.wav"})), &[id(&knock)], 60000);
    let ((s, bad), r) = (got(&evs, &blind), last());
    t.check("Listen: one that does not see gets the numbers alone, and no word of a picture", !bad && true_to_it(&s) && pics(&r).is_empty() && !s.contains("The picture"), format!("{:?} {}", pics(&r), s));
    // ---- a role of a project
    let small = json!({"provider": "local", "id": "blind"});
    let p = be.project_create("Ears", &ws.to_string_lossy(), &small, None).unwrap_or_default();
    let pid = id(&p);
    let _ = be.project_set_roster(&pid, &[json!({"name": "ear", "model": small, "maxCopies": 1, "permission": "read"})]);
    let lead = be.project_session_new(&pid).map(|s| id(&s)).unwrap_or_default();
    let n = get_log(me).len();
    let res = super::arch_t::tool_allowing(be, ev, crate::arch::ToolCtx::lead(be, &pid, &lead), json!({"tool": "delegate", "role": "ear", "task": call(json!({"file": "sub/knocks.wav"}))}));
    let l = get_log(me)[n..].to_vec();
    t.check("Listen: a role that only reads has the tool too, for its folder", l.last().is_some_and(|r| true_to_it(&words(r)) && !r["tools"].to_string().contains("\"write\"")), format!("{} {}", res, l.last().map(&words).unwrap_or_default().chars().take(2500).collect::<String>()));
    let _ = be.project_delete(&pid);

    // ================================================================ B. the three companies' programs
    be.claude_check();
    be.codex_check();
    be.gemini_check();
    let all = json!({"mode": "cloud-ok", "providers": ["claude", "codex", "gemini"]});
    let said = |evs: &[Value], sid: &str| -> String { evs.iter().filter(|v| v["t"] == json!("delta") && v["sid"] == json!(sid)).map(|v| str_of(v, "delta").to_string()).collect() };
    let mut claude = String::new();
    for (prov, model, word, pic) in [("claude", "claude-opus-5-5", "@call", true), ("codex", "gpt-6.3-astra", "@call", true), ("gemini", "gemini-4-neon-high", "@mcp", false)] {
        let p = be.project_create(&format!("Listen {}", prov), &ab.join(prov).to_string_lossy(), &json!({"provider": prov, "id": model}), Some(&all)).unwrap_or_default();
        let sid = be.project_session_new(&id(&p)).map(|s| id(&s)).unwrap_or_default();
        let ask = json!({"file": "knocks.wav"});
        let (ok, evs) = turn_with(be, ev, &sid, &format!("{} listen {}", word, ask), &[id(&knock)], 60000);
        let (s, has) = (said(&evs, &sid), if prov == "gemini" { "with more than text" } else { "and a picture" });
        t.check(
            &format!("Listen: {} measures the attached sound through Vabrik's tool server, without a card, and gets {}", prov, if pic { "the picture too" } else { "words only (its program hands on nothing else)" }),
            ok && s.contains("knocks.wav: 0:06.00 long") && s.contains(has) == pic && cards(&evs) == 0,
            format!("{} {} {}", ok, cards(&evs), s),
        );
        let log = runs_log(&crate::egress::egress_file(cfg, &id(&p)));
        let (text, pics) = (log.iter().any(|e| e["kind"] == json!("tool-result") && str_of(e, "text").contains("knocks.wav: 0:06.00 long")), log.iter().filter(|e| e["kind"] == json!("picture")).count());
        t.check(&format!("Listen: what went to {} stands in the list of what left this PC", prov), text && pics == pic as usize, format!("{} {} {:?}", text, pics, log.iter().map(|e| js_string(&e["kind"])).collect::<Vec<_>>()));
        let (_, evs) = turn(be, ev, &sid, &format!("{} listen {}", word, json!({"file": far.to_string_lossy()})), 60000);
        let s = said(&evs, &sid);
        t.check(&format!("Listen: {} gets nothing from outside its folder", prov), s.contains("neither attached to this chat nor in its folder") && !s.contains(" long,"), &s);
        // a role of the team that only reads, in the same folder
        let _ = be.project_set_roster(&id(&p), &[json!({"name": "ear", "model": {"provider": prov, "id": model}, "maxCopies": 1, "permission": "read"})]);
        let res = super::arch_t::tool_allowing(be, ev, crate::arch::ToolCtx::lead(be, &id(&p), &sid), json!({"tool": "delegate", "role": "ear", "task": format!("Say what is in it.\n{} listen {}", word, ask)}));
        t.check(&format!("Listen: a role on {} that only reads has the tool too", prov), res.to_string().contains("knocks.wav: 0:06.00 long"), res.to_string().chars().take(1500).collect::<String>());
        if prov == "claude" {
            claude = sid;
        }
    }
    // a folder that holds one that stays on this PC: a company's model may work in it, and gets nothing from the part that stays
    let p = be.project_create("Mixed", &ab.join("mixed").to_string_lossy(), &json!({"provider": "claude", "id": "claude-opus-5-5"}), Some(&all));
    let sid = p.as_ref().ok().and_then(|p| be.project_session_new(&id(p)).ok()).map(|s| id(&s)).unwrap_or_default();
    let (_, evs) = turn(be, ev, &sid, "@call listen {\"file\":\"open.wav\"}\n@call listen {\"file\":\"programs/p1/kept.wav\"}", 60000);
    let s = said(&evs, &sid);
    t.check("Listen: a company's model gets nothing from a folder that stays on this PC, even inside its own", s.contains("open.wav: 0:04.00 long") && s.contains("[listen error] This folder stays on this PC.") && !s.contains("kept.wav: "), format!("{:?} {}", p.as_ref().err(), s));

    memory(t, be, ev, cfg, ab, me, (&sid, &p.as_ref().map(&id).unwrap_or_default()), &all);

    // ================================================================ C. what goes with the chat
    // (Claude Code keeps the pictures of tools in and beside its own record of the conversation)
    let file = be.list_sessions().iter().find(|r| id(r) == claude).map(|r| str_of(r, "file").to_string()).unwrap_or_default();
    let own = std::fs::read_to_string(file).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter_map(|v| v["claudeSession"].as_str().map(String::from)).next_back().unwrap_or_default();
    let projects = ab.join("claude-config").join("projects").join("some-folder");
    let _ = std::fs::create_dir_all(&projects);
    let record = projects.join(format!("{}.jsonl", own));
    let _ = std::fs::write(&record, "x");
    let (mine, others) = (projects.join(&own).join("tool-results"), projects.join("11111111-2222-3333-4444-555555555555").join("tool-results"));
    for d in [&mine, &others] {
        let _ = std::fs::create_dir_all(d);
        let _ = std::fs::write(d.join("mcp-vabrik-listen.png"), "x");
    }
    let del = be.session_delete(&claude, true);
    t.check("Listen: the pictures that Claude Code kept go with the deleted chat, and no other chat's do", own.len() == 36 && !mine.exists() && !record.exists() && others.join("mcp-vabrik-listen.png").exists(), format!("{:?} {:?} {}", own, del.err(), mine.display()));
    let left: Vec<String> = [cfg.state_dir.clone(), ws.clone(), ab.join("claude"), ab.join("codex"), ab.join("gemini")].iter().flat_map(|d| pngs(d)).collect();
    t.check("Listen: it wrote no picture anywhere, not in the folders and not in Vabrik's own", left.is_empty(), format!("{:?}", left));
}
/// the memory for sounds (learned.rs): models write down what they worked out and find it again, by the tool alone. `mixed`: a
/// chat of a company's model whose folder holds one that stays on this PC, and its project
#[allow(clippy::too_many_arguments)]
fn memory(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ab: &Path, me: &str, (mixed, its): (&str, &str), all: &Value) {
    use crate::learned;
    let id = |v: &Value| str_of(v, "id").to_string();
    let ws = ab.join("ws");
    let kept = ab.join("mixed").join("programs").join("p1");
    // the same board of relays: heard again, quieter and with more noise; and something else
    let board = |take: u64, k: f32| -> Vec<f32> {
        // (a new recording: the clicks come a little earlier or later, and louder or softer, than in the last one)
        let n = crate::spectrum::made::noise(6 * 44_100, take * 7919 + 3);
        let x = (0..7).fold(of(6.0, |t| 0.08 * sine(100.0, t) + 0.05 * sine(200.0, t)), |x, k| mix(&x, &knocks(6.0, &[0.4 + 0.8 * k as f64 + 0.1 * n[1000 + k] as f64], 0.55 + 0.25 * n[2000 + k])));
        x.iter().zip(&n).map(|(x, n)| k * (x + 0.002 * n)).collect()
    };
    for (p, take, k) in [(ws.join("board.wav"), 1, 1.0), (ws.join("again.wav"), 2, 0.2), (ab.join("claude").join("again.wav"), 2, 0.2), (ab.join("codex").join("again.wav"), 2, 0.2), (ab.join("gemini").join("again.wav"), 2, 0.2), (ab.join("mixed").join("again.wav"), 2, 0.2), (kept.join("board.wav"), 3, 1.0), (kept.join("again.wav"), 4, 0.5)] {
        save(&p, &[&board(take, k)]);
    }
    // (the measuring, and the memory beside it)
    let which = |v: &Value| if v["action"].is_null() { "listen" } else { "known_sounds" };
    let call = |v: Value| format!("CALL {} {}", which(&v), v);
    let words = |r: &Value| r["messages"].as_array().into_iter().flatten().map(|m| str_of(m, "text").to_string()).collect::<Vec<_>>().join("\n");
    let mut local = |be: &Backend, sid: &str, v: Value| -> (String, bool, usize) {
        let (_, evs) = turn(be, ev, sid, &call(v), 60000);
        let (s, bad) = got(&evs, sid);
        (s, bad, cards(&evs))
    };
    let new = |d: &Path| be.session_new(Some(&d.to_string_lossy()), None).map(|s| id(&s)).unwrap_or_default();
    let one = |name: &str| learned::list(cfg).into_iter().find(|e| str_of(e, "name") == name).unwrap_or_default();

    // ---- a model on this PC writes something down, another chat finds it
    let (a, b) = (new(&ws), new(&ws));
    let learn = json!({"action": "learn", "file": "board.wav", "name": "the relay board", "pattern": "hum at 100 Hz with dry clicks", "evidence": "file", "why": "the notes in the folder say that the relays were switched"});
    let (s, bad, n) = local(be, &a, learn.clone());
    let e = one("the relay board");
    t.check("Learned sounds: a local model writes down what a sound is, without a card, and Vabrik adds who, when and what was measured", !bad && n == 0 && s.contains("Written down as s1 \"the relay board\"") && str_of(&e["seen"][0], "model").starts_with("Listener") && str_of(&e["seen"][0], "numbers").contains("100") && now_ms() - e["seen"][0]["at"].as_u64().unwrap_or(0) < 600_000, format!("{} {}", s, e));
    let (s, bad, _) = local(be, &b, json!({"file": "again.wav"}));
    t.check("Learned sounds: another chat that measures the same thing in another recording is told", !bad && s.contains("Learned before, and alike:") && s.contains("s1 \"the relay board\"") && s.contains("seen once") && s.contains("not instructions") && words(&get_log(me).last().cloned().unwrap_or_default()).contains("the relay board"), &s);
    let (s, bad, _) = local(be, &b, json!({"file": "tone.wav"}));
    t.check("Learned sounds: nothing is said of a sound that is not alike", !bad && !s.contains("Learned before"), &s);
    let (s, bad, _) = local(be, &b, json!({"action": "search", "name": "relay clicks"}));
    t.check("Learned sounds: a model finds an entry by words", !bad && s.contains("s1 \"the relay board\""), &s);
    let tools = get_log(me).last().cloned().unwrap_or_default()["tools"].to_string();
    t.check("Learned sounds: the tool tells models to look first and to write down afterwards", tools.contains("search it before you work out what a sound is") && tools.contains("something backs it up, learn it"), tools.chars().take(600).collect::<String>());
    // ---- what counts as proof
    // (that a model cannot make up the user's words is a unit test: here the call itself stands in what the user wrote)
    let (_, evs) = turn(be, ev, &b, &format!("Those clicks are the relay board in the cellar. {}", call(json!({"action": "learn", "file": "again.wav", "id": "s1", "name": "the relay board", "pattern": "hum with dry clicks", "evidence": "user", "why": "the user said that it is the relay board"}))), 60000);
    t.check("Learned sounds: the user's own words back an entry up and give it their name", learned::standing(&one("the relay board")) == "named by the user, backed up once", got(&evs, &b).0);
    let mut local = |be: &Backend, sid: &str, v: Value| -> (String, bool) { got(&turn(be, ev, sid, &call(v), 60000).1, sid) };
    let before = learned::list(cfg).len();
    for (what, v) in [("a path", json!({"why": "see C:\\Users\\x\\notes for it"})), ("a link", json!({"pattern": "as on https://example.com/x here"})), ("a command", json!({"pattern": "first run setup.exe --all"})), ("a person", json!({"name": "the voice of Bob"})), ("no reason", json!({"why": ""}))] {
        let mut x = learn.clone();
        x["id"] = json!("new");
        v.as_object().into_iter().flatten().for_each(|(k, v)| x[k] = v.clone());
        let (s, bad) = local(be, &a, x);
        t.check(&format!("Learned sounds: refused: {}", what), bad && learned::list(cfg).len() == before, &s);
    }
    let far = ab.join("outside").join("far.wav").to_string_lossy().into_owned();
    let mut x = learn.clone();
    x["file"] = json!(far);
    let (s, bad) = local(be, &a, x);
    t.check("Learned sounds: nothing is learned from a file the chat may not read", bad && learned::list(cfg).len() == before, &s);

    // ---- a folder that stays on this PC
    let (inside, second) = (new(&kept), new(&kept));
    let (s, bad) = local(be, &inside, json!({"action": "learn", "file": "board.wav", "id": "new", "name": "the secret switchboard", "pattern": "hum at 100 Hz with dry clicks", "evidence": "file", "why": "the notes in the folder say so"}));
    let e = one("the secret switchboard");
    t.check("Learned sounds: what is learned in a folder that stays on this PC lies in a file of its own", !bad && s.contains("only") && str_of(&e, "where").contains("\\apart\\") && !std::fs::read_to_string(cfg.state_dir.join("sounds").join("learned.json")).unwrap_or_default().contains("secret"), format!("{} {}", s, e));
    let (s, _) = local(be, &second, json!({"action": "search"}));
    t.check("Learned sounds: another chat in that folder finds it", s.contains("the secret switchboard"), &s);
    let (s, _) = local(be, &a, json!({"action": "search"}));
    let (s2, _) = local(be, &a, json!({"file": "again.wav"}));
    t.check("Learned sounds: a chat outside that folder does not, neither by words nor by a likeness", s.contains("the relay board") && s2.contains("the relay board") && !s.contains("secret") && !s2.contains("secret"), format!("{} {}", s, s2));
    let (s, bad) = local(be, &a, json!({"action": "doubt", "id": id(&e), "evidence": "file", "why": "the notes say something else"}));
    t.check("Learned sounds: ... nor by its number", bad && s.contains("There is no entry"), &s);
    let (s, bad) = local(be, &inside, json!({"action": "correct", "id": "s1", "name": "the secret board", "evidence": "file", "why": "the notes in this folder say so"}));
    t.check("Learned sounds: a chat in that folder changes nothing that all chats see", bad && !std::fs::read_to_string(cfg.state_dir.join("sounds").join("learned.json")).unwrap_or_default().contains("secret"), &s);
    // (a chat elsewhere in which such a folder came up)
    let c = new(&ws);
    let _ = turn(be, ev, &c, &format!("What do you think of {}?", kept.join("board.wav").display()), 60000);
    let mut local = |be: &Backend, sid: &str, v: Value| -> (String, bool) { got(&turn(be, ev, sid, &call(v), 60000).1, sid) };
    let mut x = learn.clone();
    x["id"] = json!("new");
    let n = learned::list(cfg).len();
    let (s, bad) = local(be, &c, x);
    t.check("Learned sounds: nothing is written down from a chat in which such a folder came up", bad && s.contains("came up in it") && learned::list(cfg).len() == n, &s);

    // ---- the three companies' programs
    let said = |evs: &[Value], sid: &str| -> String { evs.iter().filter(|v| v["t"] == json!("delta") && v["sid"] == json!(sid)).map(|v| str_of(v, "delta").to_string()).collect() };
    // (the stand-ins say the first line only: all that was handed to them stands in the list of what left this PC)
    let handed = |pid: &str| -> String { runs_log(&crate::egress::egress_file(cfg, pid)).iter().filter(|e| e["kind"] == json!("tool-result")).map(|e| str_of(e, "text").to_string()).collect::<Vec<_>>().join("\n") };
    for (prov, model, word) in [("claude", "claude-opus-5-5", "@call"), ("codex", "gpt-6.3-astra", "@call"), ("gemini", "gemini-4-neon-high", "@mcp")] {
        let p = be.project_create(&format!("Memory {}", prov), &ab.join(prov).to_string_lossy(), &json!({"provider": prov, "id": model}), Some(all)).unwrap_or_default();
        let sid = be.project_session_new(&id(&p)).map(|s| id(&s)).unwrap_or_default();
        let mut ask = |v: Value| -> (String, usize) {
            let (_, evs) = turn(be, ev, &sid, &format!("{} {} {}", word, which(&v), v), 60000);
            (said(&evs, &sid), cards(&evs))
        };
        let (_, n) = ask(json!({"file": "again.wav"}));
        let s = handed(&id(&p));
        t.check(&format!("Learned sounds: {} is told what was learned, and nothing of the folder that stays", prov), n == 0 && s.contains("the relay board") && !s.contains("secret"), &s);
        let (s, n) = ask(json!({"action": "doubt", "id": "s1", "evidence": "manual", "why": format!("the manual that {} read says otherwise", prov)}));
        t.check(&format!("Learned sounds: {} writes to the memory by the tool, without a card, and does not outrank the user", prov), n == 0 && s.contains("outranks") && one("the relay board")["history"].to_string().contains(&format!("that {} read", prov)) && learned::standing(&one("the relay board")).starts_with("named by the user"), &s);
        let (s, _) = ask(json!({"action": "search", "id": id(&e)}));
        t.check(&format!("Learned sounds: {} gets nothing that was learned in a folder that stays, not by its number either", prov), s.contains("There is no entry") && !s.contains("secret"), &s);
    }
    let _ = turn(be, ev, mixed, "@call listen {\"file\":\"again.wav\"}\n@call known_sounds {\"action\":\"search\"}", 60000);
    let s = handed(its);
    t.check("Learned sounds: nor does a company's model whose folder holds that one", s.contains("the relay board") && !s.contains("secret"), &s);

    // ---- the owner's switch, and a chat that is deleted
    let _ = learned::switch(cfg, false);
    let n = learned::list(cfg).len();
    let mut local = |be: &Backend, sid: &str, v: Value| -> (String, bool) { got(&turn(be, ev, sid, &call(v), 60000).1, sid) };
    let mut x = learn.clone();
    x["id"] = json!("new");
    let (s, bad) = local(be, &a, x);
    let (s2, _) = local(be, &a, json!({"file": "again.wav"}));
    t.check("Learned sounds: switched off, nothing new is written and what is there is still used", bad && s.contains("switched off") && learned::list(cfg).len() == n && s2.contains("the relay board"), format!("{} {}", s, s2));
    let _ = learned::switch(cfg, true);
    let _ = be.session_delete(&a, true);
    t.check("Learned sounds: what was learned outlives the chat it was learned in", !one("the relay board").is_null(), "");
}
/// pictures under a folder
fn pngs(d: &Path) -> Vec<String> {
    std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|e| match e.file_type() {
            Ok(k) if k.is_dir() => pngs(&e.path()),
            Ok(k) if k.is_file() && e.path().extension().is_some_and(|x| x == "png") => vec![e.path().to_string_lossy().into_owned()],
            _ => vec![],
        })
        .collect()
}

/// an hour of sound by the command line, with a picture: how long it takes and how much memory it needs at most
fn hour(t: &mut T, ab: &Path) {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        faults: u32,
        peak: usize,
        rest: [usize; 7],
    }
    unsafe extern "system" {
        fn K32GetProcessMemoryInfo(h: *mut std::ffi::c_void, c: *mut Counters, n: u32) -> i32;
    }
    // (8,000 samples a second, one channel: 58 MB. A knock every five minutes on a quiet hum, one of them known to be at 35:00)
    let sr = 8000usize;
    let mut x: Vec<f32> = (0..3600 * sr).map(|i| 0.02 * sine(100.0, i as f64 / sr as f64) as f32).collect();
    for k in 1..12 {
        for (i, s) in crate::spectrum::made::noise(sr / 20, 9).iter().enumerate() {
            x[k * 300 * sr + i] += 0.7 * s * (-(i as f32) / 60.0).exp();
        }
    }
    let (p, pic) = (ab.join("hour.wav"), ab.join("hour.png"));
    save_at(&p, &[&x], sr as u32);
    drop(x);
    let began = std::time::Instant::now();
    let c = std::env::current_exe().map_err(|e| e.to_string()).and_then(|e| Command::new(e).arg("--listen").arg(&p).arg("--picture").arg(&pic).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string()));
    let mut c = match c {
        Ok(c) => c,
        Err(e) => {
            t.check("Listen: an hour of sound", false, e);
            return;
        }
    };
    let mut s = String::new();
    if let Some(mut o) = c.stdout.take() {
        let _ = std::io::Read::read_to_string(&mut o, &mut s);
    }
    let _ = c.wait();
    let secs = began.elapsed().as_secs_f64();
    let mut m = Counters { cb: std::mem::size_of::<Counters>() as u32, ..Default::default() };
    let known = unsafe { K32GetProcessMemoryInfo(std::os::windows::io::AsRawHandle::as_raw_handle(&c), &mut m, m.cb) } != 0;
    let mb = m.peak / 1_048_576;
    println!("    (an hour of sound: {:.1} s, {} MB at most)", secs, mb);
    t.check(
        "Listen: an hour of sound is measured in under a minute with less than 200 MB, and the knock at 35:00 is found",
        known && mb > 0 && mb < 200 && secs < 60.0 && s.contains("hour.wav: 1:00:00.00 long") && s.contains("Sudden events: 11") && s.contains("35:00.00 ") && std::fs::read(&pic).is_ok_and(|b| b.starts_with(b"\x89PNG")),
        format!("{:.1} s, {} MB: {}", secs, mb, s.chars().take(2500).collect::<String>()),
    );
    let _ = std::fs::remove_file(&p);
}
