// `vabrik --selftest`: no window. Runs the non-UI checks end to end against the test kit's fake model
// (app\test\fake.py, copied to a temp folder, port 8123) with every QD_* path pointed at a temp folder.
use crate::cards::{card_error, load_cards};
use crate::core::{http_status, Backend, Shared};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

#[path = "selftest_proj.rs"]
mod proj;
#[path = "selftest_arch.rs"]
mod arch_t;
#[path = "selftest_research.rs"]
mod research_t;
#[path = "selftest_lookup.rs"]
mod lookup_t;
#[path = "selftest_devin.rs"]
mod devin_t;
#[path = "selftest_codex.rs"]
mod codex_t;
#[path = "selftest_attach.rs"]
mod att_t;
#[path = "selftest_listen.rs"]
mod listen_t;
#[path = "selftest_tools.rs"]
mod tools_t;
#[path = "selftest_pictures.rs"]
pub(crate) mod pictures_t;
#[path = "selftest_chats.rs"]
pub(crate) mod chats_t;
#[path = "selftest_ask.rs"]
mod ask_t;
#[path = "selftest_conpty.rs"]
pub(crate) mod conpty;
#[path = "selftest_term.rs"]
mod term_t;
#[path = "selftest_mid.rs"]
mod mid_t;
#[path = "selftest_abreast.rs"]
mod abreast_t;
#[path = "selftest_subs.rs"]
mod subs_t;
#[path = "selftest_judged.rs"]
mod judged_t;
#[path = "selftest_tested.rs"]
mod tested_t;
#[path = "selftest_accounts.rs"]
mod accounts_t;
#[path = "selftest_back.rs"]
mod back_t;
#[path = "selftest_held.rs"]
mod held_t;
#[path = "selftest_taste.rs"]
mod taste_t;
#[path = "selftest_scout.rs"]
mod scout_t;
#[path = "selftest_two.rs"]
mod two_t;
#[path = "selftest_second.rs"]
mod second_t;
#[path = "selftest_played.rs"]
mod played_t;
#[path = "selftest_rounds.rs"]
mod rounds_t;
#[path = "selftest_exam.rs"]
mod exam_t;
#[path = "selftest_choose.rs"]
mod choose_t;
#[path = "selftest_connect.rs"]
pub(crate) mod connect_t;
#[path = "selftest_nocode.rs"]
mod nocode_t;
#[path = "selftest_gamekit.rs"]
mod gamekit_t;
#[path = "selftest_checkin.rs"]
pub(crate) mod checkin_t;
#[path = "selftest_auto.rs"]
mod auto_t;
#[path = "selftest_cloud.rs"]
mod cloud_t;
#[path = "selftest_models.rs"]
mod models_t;
#[path = "selftest_pause.rs"]
mod pause_t;
#[path = "selftest_gone.rs"]
mod gone_t;
#[path = "selftest_swarm.rs"]
mod swarm_t;
#[path = "selftest_web.rs"]
mod web_t;
#[cfg(windows)]
#[path = "selftest_screen.rs"]
pub(crate) mod screen_t;
#[path = "selftest_skills.rs"]
mod skills_t;
#[path = "selftest_renew.rs"]
mod renew_t;
#[path = "selftest_service.rs"]
pub(crate) mod service_t;
#[path = "selftest_bring.rs"]
pub(crate) mod bring_t;
#[path = "selftest_fix.rs"]
mod fix_t;
#[path = "selftest_phonework.rs"]
mod phonework_t;
#[path = "selftest_phoneset.rs"]
mod phoneset_t;
/// the stand-in for the switch of model mode, for the window test
pub(crate) use phoneset_t::SWITCH as MODE_SWITCH;
#[path = "selftest_rules.rs"]
mod rules_t;
#[path = "selftest_ext.rs"]
mod ext_t;
#[path = "selftest_tl.rs"]
mod tl_t;
#[path = "selftest_pb.rs"]
mod pb_t;
#[path = "selftest_nodes.rs"]
mod nodes_t;
#[path = "selftest_updates.rs"]
mod upd_t;
#[path = "selftest_move.rs"]
mod mv_t;
#[path = "selftest_notices.rs"]
mod notices_t;
#[path = "selftest_phone.rs"]
pub mod phone_t;
#[cfg(feature = "voice")]
#[path = "selftest_voice.rs"]
mod voice_t;
#[cfg(feature = "voice")]
#[path = "selftest_natural.rs"]
mod natural_t;

struct T {
    pass: usize,
    fail: usize,
}
impl T {
    fn check(&mut self, name: &str, ok: bool, detail: impl AsRef<str>) -> bool {
        if ok {
            self.pass += 1;
            println!("PASS {}", name);
        } else {
            self.fail += 1;
            println!("FAIL {} :: {}", name, detail.as_ref());
        }
        ok
    }
}

struct Ev {
    rx: Receiver<Value>,
    log: Vec<Value>,
}
impl Ev {
    /// next event (from now on) that matches
    fn wait(&mut self, ms: u64, f: impl Fn(&Value) -> bool) -> Option<Value> {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            match self.rx.recv_timeout(left) {
                Ok(v) => {
                    self.log.push(v.clone());
                    if f(&v) {
                        return Some(v);
                    }
                }
                Err(_) => return None,
            }
        }
    }
    fn mark(&self) -> usize {
        self.log.len()
    }
    fn since(&self, m: usize) -> &[Value] {
        &self.log[m..]
    }
}

fn is(v: &Value, t: &str, sid: &str) -> bool {
    v["t"] == json!(t) && (sid.is_empty() || v["sid"] == json!(sid))
}

/// the programs the tests start (Pi on node, the fake models on python, git, stand-in servers, the fake Claude CLI)

/// (as Windows names them, without ".exe")
const OUR_IMAGES: [&str; 13] = ["node", "python", "git", "llama-server", "cmd", "bash", "claude", "codex", "vabrik", "py", "pythonw", "python3", "sh"];
fn our_image(name: &str) -> bool {
    let n = name.to_lowercase();
    let n = n.strip_suffix(".exe").unwrap_or(&n);
    // (on Linux a Python is called by its version)
    OUR_IMAGES.contains(&n) || n.starts_with("python3.")
}

/// a PID from the test is still one of its processes: alive, and running one of the programs the tests start. Windows
/// reuses PIDs quickly; a PID now given to an unrelated program (seen: SoftLandingTask.exe) is neither counted nor killed.
fn pid_alive(pid: u32) -> bool {
    crate::os::programs().iter().any(|(p, n)| *p == pid && our_image(n))
}

/// the ports of the stand-ins. QD_TEST_LANE (1 to 29) gives a run ports of its own, so that several can go at the same time
pub(crate) fn port(p: u16) -> u16 {
    static LANE: std::sync::LazyLock<u16> = std::sync::LazyLock::new(|| std::env::var("QD_TEST_LANE").ok().and_then(|v| v.parse().ok()).filter(|n| *n < 30).unwrap_or(0));
    p + 300 * *LANE
}
/// the card of the stand-in model, with this run's port
fn fake_card(llm: &Path) -> Value {
    let t = std::fs::read_to_string(llm.join(crate::os::rel(r"app\test\cards-test\fake-endpoint.json"))).unwrap_or_default();
    let t = if std::env::var("QD_UITEST_GUIDE").is_ok() { t.replace("Fake model (endpoint)", "LFM3 1.7B") } else { t };
    serde_json::from_str(&t.replace(":8123", &format!(":{}", port(8123)))).unwrap_or_default()
}
/// does this part of the self-test run? QD_SELFTEST_ONLY=NODES,TOOLS runs these alone, QD_SELFTEST_SKIP_NODES=1 leaves one out.
/// (TL reads what the parts before it recorded: it goes with PROJECTS, ARCH, CODEX, RESEARCH, FIX, RULES, EXT and PB)
fn want(part: &str) -> bool {
    static T0: std::sync::LazyLock<Instant> = std::sync::LazyLock::new(Instant::now);
    let yes = match std::env::var("QD_SELFTEST_ONLY") {
        Ok(l) if !l.is_empty() => l.split(',').any(|x| x.trim() == part),
        _ => std::env::var(format!("QD_SELFTEST_SKIP_{}", part)).as_deref() != Ok("1"),
    };
    if yes {
        println!("-- {} (after {} s)", part, T0.elapsed().as_secs());
    }
    yes
}

pub fn run() -> i32 {
    let mut t = T { pass: 0, fail: 0 };
    let llm = find_llmroot();
    println!("main folder: {}", llm.display());

    // ---- cards (non-UI)
    let real = load_cards(&llm.join("app").join("cards"), false);
    t.check(&format!("real cards load valid ({})", real.len()), (!real.is_empty() || cfg!(unix)) && real.iter().all(|c| c["valid"] == json!(true)), format!("{:?}", real.iter().map(|c| c["error"].clone()).collect::<Vec<_>>()));
    let tk = load_cards(&llm.join("app").join("test").join("cards-test"), false);
    let msg = |id: &str| tk.iter().find(|c| c["id"] == json!(id)).map(|c| str_of(c, "error").to_string()).unwrap_or_default();
    t.check("test card bad-host rejected", msg("bad-host") == "server.args may not contain --host (the app sets it)", msg("bad-host"));
    t.check("test card bad-nonlocal rejected", msg("bad-nonlocal").starts_with("endpoint.baseUrl must be a loopback address"), msg("bad-nonlocal"));
    t.check("test card bad-lookalike rejected", msg("bad-lookalike").contains("is refused"), msg("bad-lookalike"));
    t.check("test card mismatch rejected", msg("mismatch").contains("does not match the file name"), msg("mismatch"));
    t.check("test card bad-kind rejected", msg("bad-kind").starts_with("unknown kind"), msg("bad-kind"));
    t.check("test card broken JSON rejected", msg("broken").starts_with("not valid JSON"), msg("broken"));
    t.check("stand-in command refused outside test mode", msg("standin") == "a \"command\" field is only allowed in test mode", msg("standin"));
    t.check("fake-endpoint card valid", tk.iter().any(|c| c["id"] == json!("fake-endpoint") && c["valid"] == json!(true)), "");
    t.check("cardError on a non-object", card_error(&json!(5), "x", false) == "file is not a JSON object", "");

    // ---- end to end with the fake model
    let base = std::env::temp_dir().join(format!("vabrik-selftest-{}", rand_hex(4)));
    let _ = std::fs::create_dir_all(&base);
    let fake_dir = base.join("fake");
    let cards_dir = base.join("cards");
    let ws = base.join("ws");
    for d in [&fake_dir, &cards_dir, &ws] {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::copy(llm.join(crate::os::rel(r"app\test\fake.py")), fake_dir.join("fake.py"));
    let _ = write_json(&cards_dir.join("fake-endpoint.json"), &fake_card(&llm));
    let _ = std::fs::copy(llm.join(crate::os::rel(r"app\test\cards-test\bad-nonlocal.json")), cards_dir.join("bad-nonlocal.json"));
    let fake_pid = start_fake(&llm, &fake_dir);
    let mut pids_started: Vec<u32> = fake_pid.into_iter().collect();
    if fake_pid.is_none() {
        t.check("fake model started on 127.0.0.1:8123", false, "port busy or python missing");
        return finish(t, &base, &pids_started);
    }
    let up = wait_until(10000, || http_status(&format!("http://127.0.0.1:{}/v1/models", port(8123)), 1000) == Some(200));
    t.check("fake model answers /v1/models", up, "");

    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_CARDS", cards_dir.to_string_lossy().into());
    over.insert("QD_SESSIONS", base.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", base.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", base.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", base.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    // this part runs outside test mode: it must never start the real Claude Code CLI
    over.insert("QD_CLAUDE_AUTOCHECK", "0".into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, rx) = Shared::new(cfg.clone());
    be.start_timers();
    let mut ev = Ev { rx, log: vec![] };
    if want("BASE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| e2e(&mut t, &be, &mut ev, &cfg, &ws, &mut pids_started)));
        if res.is_err() {
            t.check("end-to-end ran without a panic", false, "panic");
        }
    }
    // stop what we started
    let pis: Vec<u32> = be.lock().lives.values().map(|l| l.pid).collect();
    pids_started.extend(pis);
    be.shutdown();
    if want("CHAIN") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| chain_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("chain end-to-end ran without a panic", false, "panic");
        }
    }
    if want("PROJECTS") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| proj::projects_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("projects end-to-end ran without a panic", false, "panic");
        }
    }
    if want("ARCH") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| arch_t::arch_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("architect / Claude end-to-end ran without a panic", false, "panic");
        }
    }
    if want("CODEX") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| codex_t::codex_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("Codex end-to-end ran without a panic", false, "panic");
        }
    }
    if want("DEVIN") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| devin_t::devin_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("Devin end-to-end ran without a panic", false, "panic");
        }
    }
    if want("RESEARCH") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| research_t::research_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("Research end-to-end ran without a panic", false, "panic");
        }
    }
    if want("FIX") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fix_t::fix_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("fixes / run_tests / Gemini end-to-end ran without a panic", false, "panic");
        }
    }
    if want("RULES") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| rules_t::rules_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("rules / holdouts / merge queue / policies end-to-end ran without a panic", false, "panic");
        }
    }
    if want("EXT") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ext_t::ext_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("egress / scoreboard / swaps / resumable runs end-to-end ran without a panic", false, "panic");
        }
    }
    if want("PB") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pb_t::pb_e2e(&mut t, &llm, &base)));
        if res.is_err() {
            t.check("playbooks end-to-end ran without a panic", false, "panic");
        }
    }
    // multi-PC nodes: a second Vabrik process as node B, on 127.0.0.1 only
    if want("NODES") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| nodes_t::nodes_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("multi-PC nodes end-to-end ran without a panic", false, "panic");
        }
    }
    // files that go along with a message: what each kind of model gets, and what may leave
    if want("ATTACH") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| att_t::attach_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("attachments end-to-end ran without a panic", false, "panic");
        }
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| att_t::chain_files(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("files in chain mode ran without a panic", false, "panic");
        }
    }
    // the tool listen: every kind of model really measures a sound, and only the files it may
    if want("LISTEN") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listen_t::listen_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("the tool listen end-to-end ran without a panic", false, "panic");
        }
    }
    // Vabrik's own tools (toolbox): what each kind of model is offered, given and refused
    if want("TOOLS") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tools_t::tools_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("the toolbox end-to-end ran without a panic", false, "panic");
        }
    }
    // updates: a stand-in tool, no network
    if want("UPD") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| upd_t::updates_e2e(&mut t, &llm, &base)));
        if res.is_err() {
            t.check("updates end-to-end ran without a panic", false, "panic");
        }
    }
    // the settings file: from one state folder to another, and a stranger's file
    if want("MOVE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| mv_t::move_e2e(&mut t, &base)));
        if res.is_err() {
            t.check("settings file end-to-end ran without a panic", false, "panic");
        }
    }
    // a model and an effort per chat, with and without a project
    if want("CHATS") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| chats_t::chats_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("chats end-to-end ran without a panic", false, "panic");
        }
    }
    // several accounts of Claude's
    if want("ACCOUNTS") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| accounts_t::accounts_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("accounts end-to-end ran without a panic", false, "panic");
        }
    }
    // paid services
    if want("SERVICE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| service_t::service_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("paid services end-to-end ran without a panic", false, "panic");
        }
    }
    // skills: what models read of them, and may save
    if want("SKILLS") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| skills_t::skills_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("skills end-to-end ran without a panic", false, "panic");
        }
    }
    // for people who do not write code
    if want("NOCODE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| nocode_t::nocode_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("the mode without code end-to-end ran without a panic", false, "panic");
        }
    }
    if want("GAMEKIT") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gamekit_t::gamekit_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("the game kit end-to-end ran without a panic", false, "panic");
        }
    }
    if want("CHECKIN") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| checkin_t::checkin_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("the check-ins end-to-end ran without a panic", false, "panic");
        }
    }
    if want("AUTO") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| auto_t::auto_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("the team that sets itself up: end-to-end ran without a panic", false, "panic");
        }
    }
    if want("CLOUD") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cloud_t::cloud_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("running in the cloud end-to-end ran without a panic", false, "panic");
        }
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cloud_t::cloud_team_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("a role in the cloud end-to-end ran without a panic", false, "panic");
        }
    }
    if want("PICK") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| models_t::models_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("every model of every maker end-to-end ran without a panic", false, "panic");
        }
    }
    if want("PAUSE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if std::env::var("QD_PAUSE_REAL").is_ok() { pause_t::pause_real(&mut t, &llm, &base, &mut pids_started) } else { pause_t::pause_e2e(&mut t, &llm, &base, &mut pids_started) }));
        if res.is_err() {
            t.check("a paused project end-to-end ran without a panic", false, "panic");
        }
    }
    if want("GONE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| gone_t::gone_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("a deleted project end-to-end ran without a panic", false, "panic");
        }
    }
    // what the owner writes while a model works, with every maker
    if want("MID") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| if std::env::var("QD_MID_REAL").is_ok() { mid_t::mid_real(&mut t, &llm, &base, &mut pids_started) } else { mid_t::mid_e2e(&mut t, &llm, &base, &mut pids_started) }));
        if res.is_err() {
            t.check("messages for a model at work end-to-end ran without a panic", false, "panic");
        }
    }
    if want("ABREAST") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| abreast_t::abreast_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("a team side by side end-to-end ran without a panic", false, "panic");
        }
    }
    if want("STILL") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| abreast_t::still_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("a team at work over a restart end-to-end ran without a panic", false, "panic");
        }
    }
    if want("REOPEN") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| abreast_t::reopen_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("a team at work over a restart end-to-end ran without a panic", false, "panic");
        }
    }
    if want("SWARM") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| swarm_t::swarm_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("a big round end-to-end ran without a panic", false, "panic");
        }
    }
    // websites, in a browser window of its own
    if want("BROWSE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| web_t::web_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("using websites end-to-end ran without a panic", false, "panic");
        }
    }
    // the programs on this PC
    #[cfg(windows)]
    if want("SCREEN") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| screen_t::screen_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("using this PC end-to-end ran without a panic", false, "panic");
        }
    }
    // connected services
    if want("LINKS") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| connect_t::connect_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("connected services end-to-end ran without a panic", false, "panic");
        }
    }
    // a chat's subagents
    if want("SUBS") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| subs_t::subs_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("subagents end-to-end ran without a panic", false, "panic");
        }
    }
    // a model's question, and going back in a chat
    if want("BACK") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| back_t::back_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("questions and going back ran without a panic", false, "panic");
        }
    }
    // a program that dies, a late card, two things in one moment, a folder that is gone, files that nobody holds
    if want("HELD") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| held_t::held_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("awkward moments end-to-end ran without a panic", false, "panic");
        }
    }
    // the owner's taste
    if want("TASTE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| taste_t::taste_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("taste ran without a panic", false, "panic");
        }
    }
    if want("SCOUT") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scout_t::scout_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("scout ran without a panic", false, "panic");
        }
    }
    if want("PLAYED") {
        played_t::played_e2e(&mut t, &llm, &base, &mut pids_started);
    }
    if want("ROUNDS") {
        rounds_t::rounds_e2e(&mut t, &llm, &base, &mut pids_started);
    }
    if want("SECOND") {
        second_t::second_e2e(&mut t, &llm, &base, &mut pids_started);
    }
    if want("EXAM") {
        exam_t::exam_e2e(&mut t, &llm, &base, &mut pids_started);
    }
    if want("TWO") {
        two_t::two_e2e(&mut t, &llm, &base, &mut pids_started);
    }
    if want("CHOOSE") {
        choose_t::choose_e2e(&mut t, &llm, &base, &mut pids_started);
    }
    // Vabrik's own new versions
    if want("RENEW") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| renew_t::renew_e2e(&mut t, &llm, &base)));
        if res.is_err() {
            t.check("new versions ran without a panic", false, "panic");
        }
    }
    // questions from a terminal
    if want("TERM") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| term_t::term_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("terminal end-to-end ran without a panic", false, "panic");
        }
    }
    // models that make pictures
    if want("PICTURES") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pictures_t::pictures_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("pictures end-to-end ran without a panic", false, "panic");
        }
    }
    // chats from other programs on this PC
    if want("BRING") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| bring_t::bring_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("bring end-to-end ran without a panic", false, "panic");
        }
    }
    // the owner's phone: pairing, permissions, cards, streaming (an odlink phone client in this process)
    if want("PHONE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| phone_t::phone_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("phone end-to-end ran without a panic", false, "panic");
        }
    }
    // notices through Google, with a stand-in for Google on 127.0.0.1
    if want("NOTICES") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| notices_t::notices_e2e(&mut t, &llm, &base, &mut pids_started)));
        if res.is_err() {
            t.check("notifications end-to-end ran without a panic", false, "panic");
        }
    }
    // the natural voices, with a stand-in for their program: no graphics card, no microphone
    #[cfg(feature = "voice")]
    if want("NATURAL") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| natural_t::natural_e2e(&mut t, &llm, &base)));
        if res.is_err() {
            t.check("natural voices end-to-end ran without a panic", false, "panic");
        }
    }
    // voice chat: Whisper, the small voice, the robot, VAD, barge-in, what is kept (fixture microphone, null speaker)
    #[cfg(feature = "voice")]
    if want("VOICE") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| voice_t::voice_e2e(&mut t, &llm, &base)));
        if res.is_err() {
            t.check("voice end-to-end ran without a panic", false, "panic");
        }
    }
    // last: it reads the timelines the sections above recorded
    if want("TL") {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tl_t::tl_e2e(&mut t, &llm, &base)));
        if res.is_err() {
            t.check("timeline end-to-end ran without a panic", false, "panic");
        }
    }
    finish(t, &base, &pids_started)
}

/// `--try-lookups`: selftest_lookup.rs
pub fn try_lookups(args: &[String]) -> i32 {
    lookup_t::try_real(args)
}
/// `--try-files`: selftest_attach.rs
pub fn try_files(args: &[String]) -> i32 {
    att_t::try_real(args)
}
/// `--try-tools`: selftest_tools.rs
pub fn try_tools(args: &[String]) -> i32 {
    tools_t::try_real(args)
}
/// `--prewarm-measure <card>`: one real card's model files read twice, the first read filling the OS file cache (cold
/// unless Windows already cached them) and the second from it; no server starts and nothing is sent anywhere
pub fn prewarm_measure(card: &str) -> i32 {
    let llm = find_llmroot();
    let cards = load_cards(&llm.join("app").join("cards"), false);
    let Some(c) = cards.into_iter().find(|c| c["id"] == json!(card) && c["valid"] == json!(true)) else {
        println!("no valid card \"{}\"", card);
        return 2;
    };
    let files = crate::sched::card_files(&llm, &c);
    let size: u64 = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
    let free = crate::sched::free_ram().unwrap_or(0);
    println!("card {}: {} file(s), {} MB; free RAM {} MB", card, files.len(), size >> 20, free >> 20);
    let reserve: u64 = 8192 << 20;
    if free < size + reserve {
        println!("SKIPPED: not enough free RAM (needs the files plus an 8 GB reserve)");
        return 0;
    }
    let (b1, ms1) = crate::sched::read_through(&files);
    let (b2, ms2) = crate::sched::read_through(&files);
    let rate = |b: u64, ms: u64| if ms == 0 { 0.0 } else { (b as f64 / 1048576.0) / (ms as f64 / 1000.0) };
    println!("first read:  {} MB in {} ms ({:.0} MB/s)", b1 >> 20, ms1, rate(b1, ms1));
    println!("second read: {} MB in {} ms ({:.0} MB/s, from the file cache)", b2 >> 20, ms2, rate(b2, ms2));
    0
}

fn wait_until(ms: u64, f: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    false
}

/// `--selftest-voice`: only the voice section (no fake model needed; the end-of-test sweep still runs)
#[cfg(feature = "voice")]
pub fn run_voice() -> i32 {
    let mut t = T { pass: 0, fail: 0 };
    let llm = find_llmroot();
    let base = std::env::temp_dir().join(format!("vabrik-selftest-{}", rand_hex(4)));
    let _ = std::fs::create_dir_all(&base);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        natural_t::natural_e2e(&mut t, &llm, &base);
        voice_t::voice_e2e(&mut t, &llm, &base)
    }));
    if res.is_err() {
        t.check("voice end-to-end ran without a panic", false, "panic");
    }
    finish(t, &base, &[])
}

/// `--selftest-phone`: only the phone section (with its own fake model and the end-of-test sweep)
pub fn run_phone() -> i32 {
    run_part(phone_t::phone_e2e)
}
/// `--selftest-notices`: selftest_notices.rs alone
pub fn run_notices() -> i32 {
    run_part(notices_t::notices_e2e)
}
/// `--selftest-chats`: selftest_chats.rs alone
pub fn run_chats() -> i32 {
    run_part(chats_t::chats_e2e)
}
fn run_part(part: fn(&mut T, &Path, &Path, &mut Vec<u32>)) -> i32 {
    let mut t = T { pass: 0, fail: 0 };
    let llm = find_llmroot();
    let base = std::env::temp_dir().join(format!("vabrik-selftest-{}", rand_hex(4)));
    let fake_dir = base.join("fake");
    let _ = std::fs::create_dir_all(&fake_dir);
    let _ = std::fs::copy(llm.join(crate::os::rel(r"app\test\fake.py")), fake_dir.join("fake.py"));
    let fake_pid = start_fake(&llm, &fake_dir);
    let mut pids: Vec<u32> = fake_pid.into_iter().collect();
    if fake_pid.is_none() {
        t.check("fake model started on 127.0.0.1:8123", false, "port busy or python missing");
        return finish(t, &base, &pids);
    }
    let up = wait_until(10000, || http_status(&format!("http://127.0.0.1:{}/v1/models", port(8123)), 1000) == Some(200));
    t.check("fake model answers /v1/models", up, "");
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| part(&mut t, &llm, &base, &mut pids)));
    if res.is_err() {
        t.check("the part ran without a panic", false, "panic");
    }
    finish(t, &base, &pids)
}

/// `--phone-demo [<shots dir>] [--sim <exe>]`: the phone simulator's screenshots against a test Vabrik (see phone_t)
pub fn run_phone_demo(args: &[String]) -> i32 {
    let mut t = T { pass: 0, fail: 0 };
    let llm = find_llmroot();
    let i = args.iter().position(|a| a == "--phone-demo").unwrap_or(0);
    let shots = args.get(i + 1).filter(|a| !a.starts_with("--")).map(PathBuf::from).unwrap_or_else(|| llm.join(crate::os::rel(r"desk\shots")));
    let sim = args.iter().position(|a| a == "--sim").and_then(|j| args.get(j + 1)).map(PathBuf::from).unwrap_or_else(|| llm.join(crate::os::rel(r"desk\android\target\release\vabrik-phone-sim").with_extension(&crate::os::EXE.trim_start_matches('.'))));
    let base = std::env::temp_dir().join(format!("vabrik-selftest-{}", rand_hex(4)));
    let fake_dir = base.join("fake");
    let _ = std::fs::create_dir_all(&fake_dir);
    let _ = std::fs::copy(llm.join(crate::os::rel(r"app\test\fake.py")), fake_dir.join("fake.py"));
    let fake_pid = start_fake(&llm, &fake_dir);
    let mut pids: Vec<u32> = fake_pid.into_iter().collect();
    if fake_pid.is_none() {
        t.check("fake model started on 127.0.0.1:8123", false, "port busy or python missing");
        return finish(t, &base, &pids);
    }
    let up = wait_until(10000, || http_status(&format!("http://127.0.0.1:{}/v1/models", port(8123)), 1000) == Some(200));
    t.check("fake model answers /v1/models", up, "");
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| phone_t::phone_demo(&mut t, &llm, &base, &mut pids, &shots, &sim)));
    if res.is_err() {
        t.check("phone demo ran without a panic", false, "panic");
    }
    finish(t, &base, &pids)
}

fn start_fake(llm: &Path, dir: &Path) -> Option<u32> {
    if std::net::TcpStream::connect_timeout(&format!("127.0.0.1:{}", port(8123)).parse().unwrap(), Duration::from_millis(300)).is_ok() {
        println!("port 8123 is already in use");
        return None;
    }
    let py = crate::os::python_in(&llm);
    let script = dir.join("fake.py").to_string_lossy().into_owned();
    let mut cmd = if py.is_file() {
        let mut c = Command::new(py);
        c.args(["-X", "utf8", &script]);
        c
    } else {
        let mut c = Command::new(crate::os::PYTHON.0);
        c.args(crate::os::PYTHON.1).arg(&script);
        c
    };
    cmd.env("FAKE_PORT", port(8123).to_string()).current_dir(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    hidden(&mut cmd);
    cmd.spawn().ok().map(|c| c.id())
}

/// a PID from the test that is still one of the test's own processes. Windows reuses PIDs quickly (seen: an unrelated
/// SoftLandingTask.exe, and the owner's own bash.exe started during the run), so the image name alone is not enough: the
/// process must also have been started before the end-of-test sweep began, and its parent must be this test, another of
/// its processes, or gone (an orphan of ours). An unrelated program with a live parent of its own is never counted or killed.
fn ours(pid: u32, all: &HashMap<u32, (u32, String, String)>, set: &[u32], sweep: &str) -> bool {
    let Some((ppid, name, created)) = all.get(&pid) else { return false };
    if !our_image(name) || created.as_str() >= sweep {
        return false;
    }
    *ppid == std::process::id() || set.contains(ppid) || all.get(ppid).map(|(_, _, pc)| pc.as_str() > created.as_str()).unwrap_or(true)
}

fn finish(mut t: T, base: &Path, pids: &[u32]) -> i32 {
    std::thread::sleep(Duration::from_millis(500));
    // the sweep's start, in the table's clock (local time): a process started after it is not one of ours
    let sweep = crate::os::stamp();
    let all = crate::os::table();
    if sweep.len() != 17 || !all.contains_key(&std::process::id()) {
        t.check("the end-of-test sweep can read the process table", false, format!("sweep {:?}, {} processes", sweep, all.len()));
    }
    for &p in pids {
        if ours(p, &all, pids, &sweep) {
            kill_tree(p);
        }
    }
    std::thread::sleep(Duration::from_millis(500));
    // a killed process can take a moment to leave the process table: wait up to 6 s for the last ones
    let all = crate::os::table();
    let mut left: Vec<u32> = pids.iter().copied().filter(|&p| ours(p, &all, pids, &sweep)).collect();
    let end = Instant::now() + Duration::from_millis(6000);
    while !left.is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(500));
        let all = crate::os::table();
        left.retain(|&p| ours(p, &all, pids, &sweep));
    }
    // name what is still there (a PID Windows has since given to an unrelated program shows up here too)
    let names: Vec<String> = crate::os::programs().into_iter().filter(|(p, _)| left.contains(p)).map(|(p, n)| format!("{} {}", n, p)).collect();
    t.check(&format!("every process started by the test is gone ({} PIDs)", pids.len()), left.is_empty(), format!("{:?} {:?}", left, names));
    let _ = std::fs::remove_dir_all(base);
    if t.fail == 0 {
        println!("ALL PASS ({} checks)", t.pass);
        0
    } else {
        println!("{} check(s) FAILED, {} passed", t.fail, t.pass);
        1
    }
}

fn e2e(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, ws: &Path, pids: &mut Vec<u32>) {
    // state
    let st = be.state();
    let cards = st["cards"].as_array().cloned().unwrap_or_default();
    t.check("state lists 2 cards (1 valid, 1 invalid)", cards.len() == 2 && cards.iter().filter(|c| c["valid"] == json!(true)).count() == 1, format!("{}", cards.len()));
    t.check("card view hides server data", !st["cards"].to_string().contains("\"server\""), "");
    t.check(
        "no model-mode flag: blocked, and it says why",
        st["model"]["blocked"] == json!("Model mode is off: the graphics card is kept for other work on this PC. Switch model mode on to start a model.") && st["model"]["canStart"] == json!(false),
        st["model"].to_string(),
    );
    t.check("approval.json defaults to ask, guard on", st["settings"] == json!({"approvalMode": "ask", "guardEnabled": true, "nocode": false}), st["settings"].to_string());
    let bad = be.start_model("bad-nonlocal");
    t.check("invalid card start refused", bad.as_ref().err().map(|e| e.starts_with("card \"bad-nonlocal\" is invalid:")).unwrap_or(false), format!("{:?}", bad));
    t.check("unknown card refused", be.start_model("nope").err().as_deref() == Some("unknown card"), "");

    // endpoint card: needs no flag, spawns nothing, becomes ready via /models
    let r = be.start_model("fake-endpoint");
    t.check("endpoint card start accepted without the flag", r.is_ok(), format!("{:?}", r));
    let ready = ev.wait(15000, |v| v["t"] == json!("model") && v["phase"] == json!("ready"));
    t.check("endpoint card reaches ready", ready.as_ref().map(|v| v["pid"].is_null() && v["cardId"] == json!("fake-endpoint")).unwrap_or(false), format!("{:?}", ready));
    let mj = read_json(&cfg.gen_agent_dir.join("models.json")).unwrap_or(json!({}));
    let p = &mj["providers"]["local"];
    t.check(
        "models.json written from the card",
        p["baseUrl"] == json!(format!("http://127.0.0.1:{}/v1", port(8123))) && p["models"][0]["contextWindow"] == json!(131072) && p["apiKey"] == json!("local-dummy") && p["compat"]["chatTemplateKwargs"].is_object(),
        mj.to_string(),
    );
    let keys: Vec<&String> = p["models"][0].as_object().map(|o| o.keys().collect()).unwrap_or_default();
    t.check("model key order", keys == ["id", "name", "reasoning", "contextWindow", "maxTokens", "thinkingLevelMap", "samplingParams"], format!("{:?}", keys));
    let copied: Vec<String> = std::fs::read_dir(&cfg.gen_agent_dir).map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    t.check("generated agent dir has no auth/key files", !copied.iter().any(|f| f.to_lowercase().contains("auth") || f.to_lowercase().contains("key")), format!("{:?}", copied));
    let g = read_json(&cfg.state_dir.join("guard.json")).unwrap_or(json!({}));
    t.check("guard.json gets the card budget and keeps enabled", g["limits"]["budgetChars"] == json!(40000) && g["enabled"] == json!(true), g.to_string());
    t.check("second start refused while active", be.start_model("fake-endpoint").err().as_deref() == Some("A model server is already running; stop it first."), "");

    // a session
    let ws_s = ws.to_string_lossy().into_owned();
    std::fs::write(ws.join("inside.txt"), "inside\n").ok();
    let nb = be.session_new(Some(&ws.join("missing-folder").to_string_lossy()), None);
    t.check("new session in a missing folder refused", nb.err().map(|e| e.starts_with("folder does not exist: ")).unwrap_or(false), "");
    let s = be.session_new(Some(&ws_s), Some("high"));
    t.check("new session (Pi started, get_state answered)", s.is_ok(), format!("{:?}", s));
    let Ok(s) = s else { return };
    let sid = str_of(&s, "id").to_string();
    t.check("new session keeps the requested thinking level", s["thinking"] == json!("high"), s.to_string());
    pids.extend(be.lock().lives.values().map(|l| l.pid));

    let m = ev.mark();
    let pr = be.session_prompt(&sid, "hello there");
    t.check("prompt accepted", pr.as_ref().map(|v| v["ok"] == json!(true)).unwrap_or(false), format!("{:?}", pr));
    let done = ev.wait(60000, |v| is(v, "working", &sid) && v["on"] == json!(false));
    t.check("reply settles", done.is_some(), "");
    let _ = ev.wait(3000, |v| is(v, "ctx", &sid) && v["window"] == json!(131072));
    let got = ev.since(m).to_vec();
    let think: String = got.iter().filter(|v| is(v, "delta", &sid) && v["kind"] == json!("thinking")).map(|v| str_of(v, "delta").to_string()).collect();
    let text: String = got.iter().filter(|v| is(v, "delta", &sid) && v["kind"] == json!("text")).map(|v| str_of(v, "delta").to_string()).collect();
    t.check("thinking streamed", think.contains("THINKING-MARKER"), &think);
    t.check("answer streamed", text.contains("Reply-") && text.contains("short answer"), &text);
    t.check("user event echoed", got.iter().any(|v| is(v, "user", &sid) && v["text"] == json!("hello there")), "");
    let me = got.iter().find(|v| is(v, "msg_end", &sid)).cloned().unwrap_or(json!({}));
    t.check("tok/s reported on msg_end", me["tps"].as_f64().map(|x| x > 0.0).unwrap_or(false), me.to_string());
    t.check("model view keeps last tok/s", be.model_view()["tps"].as_f64().map(|x| x > 0.0).unwrap_or(false), "");
    let ctx: Vec<&Value> = got.iter().filter(|v| is(v, "ctx", &sid)).collect();
    t.check("ctx event with window 131072 and tokens", ctx.iter().any(|v| v["window"] == json!(131072) && v["tokens"].as_u64().map(|x| x > 0).unwrap_or(false)), format!("{:?}", ctx));

    // approvals
    let m = ev.mark();
    let _ = be.session_prompt(&sid, "TOOLBASH run echo");
    let ap = ev.wait(60000, |v| is(v, "approval", &sid));
    t.check("bash raises an approval with the exact command", ap.as_ref().map(|v| v["tool"] == json!("bash") && v["input"]["command"] == json!("echo qd-bash-ok")).unwrap_or(false), format!("{:?}", ap));
    let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or(json!({}));
    t.check("session shows waiting while the approval is open", row["status"] == json!("waiting"), row.to_string());
    if let Some(ap) = &ap {
        let r = be.session_approval(&sid, str_of(ap, "reqId"), true);
        t.check("Allow answered", r.is_ok(), format!("{:?}", r));
        let te = ev.wait(60000, |v| is(v, "tool_end", &sid));
        t.check("allowed command ran", te.as_ref().map(|v| str_of(v, "text").contains("qd-bash-ok")).unwrap_or(false), format!("{:?}", te));
        t.check("approval_done broadcast (allow)", ev.since(m).iter().any(|v| is(v, "approval_done", &sid) && v["allow"] == json!(true)), "");
        t.check("bad approval id refused", be.session_approval(&sid, "nope", true).err().as_deref() == Some("no such approval"), "");
    }
    let _ = ev.wait(60000, |v| is(v, "working", &sid) && v["on"] == json!(false));
    let _ = be.session_prompt(&sid, "TOOLBASH again");
    let ap = ev.wait(60000, |v| is(v, "approval", &sid));
    if let Some(ap) = &ap {
        let r = be.session_approval(&sid, str_of(ap, "reqId"), false);
        t.check("Deny answered", r.is_ok(), format!("{:?}", r));
        let te = ev.wait(60000, |v| is(v, "tool_end", &sid));
        t.check("denied command blocked with a 'denied' reason", te.as_ref().map(|v| str_of(v, "text").contains("denied") && !str_of(v, "text").contains("qd-bash-ok")).unwrap_or(false), format!("{:?}", te));
    } else {
        t.check("second approval raised", false, "");
    }
    let _ = ev.wait(60000, |v| is(v, "working", &sid) && v["on"] == json!(false));

    // abort with an open approval counts as deny
    let _ = be.session_prompt(&sid, "TOOLBASH third");
    let ap = ev.wait(60000, |v| is(v, "approval", &sid));
    if ap.is_some() {
        let r = be.session_abort(&sid);
        let te = ev.wait(30000, |v| is(v, "working", &sid) && v["on"] == json!(false));
        t.check("Stop with an open approval aborts the reply", r.is_ok() && te.is_some(), format!("{:?}", te));
        let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or(json!({}));
        t.check("no approval left after Stop", row["status"] != json!("waiting"), row.to_string());
    }

    // thinking levels limited to the card
    let row = |be: &Backend| be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or(json!({}));
    let lv = row(be)["levels"].as_array().cloned().unwrap_or_default();
    let ok = be.session_thinking(&sid, "low").is_ok();
    t.check("thinking level from the card accepted, and shown with the session", ok && lv.contains(&json!("low")) && row(be)["thinking"] == json!("low"), row(be).to_string());
    t.check("thinking level the model does not have refused (also one that is only another name)", ["minimal", "medium", "max"].iter().all(|l| be.session_thinking(&sid, l).is_err_and(|e| e.contains("no thinking level")) && !lv.contains(&json!(l))), format!("{:?}", lv));

    // "Off" goes along in both words: the engine takes thinking for switched on when nobody says so, and the templates of some models turn
    // down a message that says "off" once and "on" once (30 Dec 2026)
    let mut told: Vec<Value> = vec![];
    let asked = cfg.state_dir.parent().unwrap_or(ws).join("fake").join("requests.jsonl");
    for level in ["off", "low"] {
        let set = be.session_thinking(&sid, level).is_ok() && be.session_prompt(&sid, &format!("One word with {} thinking", level)).is_ok();
        let _ = ev.wait(60000, |v| is(v, "working", &sid) && v["on"] == json!(false));
        let l = std::fs::read_to_string(&asked).unwrap_or_default();
        let last = l.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|r| r["stream"] == json!(true)).last().unwrap_or(json!({}));
        told.push(if set && last["messages"].to_string().contains(&format!("One word with {} thinking", level)) { last["chat_template_kwargs"].clone() } else { json!("not asked") });
    }
    t.check(
        "thinking set to Off reaches the model's server as \"off\" and as \"not thinking\", and a level as one that thinks",
        told[0]["reasoning_effort"] == json!("off") && told[0]["enable_thinking"] == json!(false) && told[1]["reasoning_effort"] == json!("low") && told[1]["enable_thinking"] == json!(true),
        format!("{:?}", told),
    );

    // settings
    let sv = be.set_settings(Some("allow-all"), Some(false));
    t.check("a mode nobody knows becomes ask", sv["approvalMode"] == json!("ask") && sv["guardEnabled"] == json!(false), sv.to_string());
    let g = read_json(&cfg.state_dir.join("guard.json")).unwrap_or(json!({}));
    t.check("settings keep the card budget in guard.json", g["limits"]["budgetChars"] == json!(40000), g.to_string());
    be.set_settings(Some("ask"), Some(true));

    // session list and index
    std::thread::sleep(Duration::from_millis(300));
    let rows = be.list_sessions();
    let row = rows.iter().find(|r| r["id"] == json!(sid)).cloned().unwrap_or(json!({}));
    t.check("session listed with auto title, folder and file", row["title"] == json!("Hello there") && row["folder"] == json!("ws") && row["file"].is_string(), row.to_string());
    be.session_rename(&sid, "Renamed one");
    be.session_flag("pinned", &sid, true);
    be.session_flag("archived", &sid, true);
    let row = be.list_sessions().into_iter().find(|r| r["id"] == json!(sid)).unwrap_or(json!({}));
    t.check("rename, pin, archive", row["title"] == json!("Renamed one") && row["pinned"] == json!(true) && row["archived"] == json!(true), row.to_string());
    let idx = read_json(&cfg.sessions_dir.join("index.json")).unwrap_or(json!({}));
    t.check("index.json stores title, pin, archive, recent", idx["titles"][&sid] == json!("Renamed one") && idx["pinned"][&sid] == json!(true) && idx["archived"][&sid] == json!(true) && idx["recent"][0] == json!(ws_s), idx.to_string());

    // search
    let all = be.search("thinking-marker", "all", None, false).unwrap_or(json!({}));
    t.check("archived sessions excluded from all-sessions search", all["hits"].as_array().map(|h| h.is_empty()).unwrap_or(false), all.to_string());
    let all = be.search("thinking-marker", "all", None, true).unwrap_or(json!({}));
    t.check("search finds the thinking (case-insensitive, archived included)", all["hits"].as_array().map(|h| h.iter().any(|x| x["kind"] == json!("thinking") && x["sid"] == json!(sid))).unwrap_or(false), all.to_string());
    let one = be.search("qd-bash-ok", "session", Some(&sid), false).unwrap_or(json!({}));
    let hits = one["hits"].as_array().cloned().unwrap_or_default();
    let call = hits.iter().find(|h| h["kind"] == json!("tool call"));
    let res = hits.iter().find(|h| h["kind"] == json!("tool result"));
    t.check(
        "tool call and its result found with the same toolId, result ordinal = call + 1",
        match (call, res) {
            (Some(c), Some(r)) => c["toolId"] == r["toolId"] && r["ordinal"].as_u64() == c["ordinal"].as_u64().map(|x| x + 1),
            _ => false,
        },
        one.to_string(),
    );
    t.check("1-char query refused", be.search("a", "all", None, false).err().as_deref() == Some("query too short (minimum 2 characters)"), "");
    t.check("bad scope refused", be.search("ab", "x", None, false).err().as_deref() == Some("scope must be \"session\" or \"all\""), "");
    t.check("unknown session refused", be.search("ab", "session", Some("nope"), false).err().as_deref() == Some(crate::chats::GONE), "");

    // idle close + re-open from the file
    {
        let mut c = be.lock();
        if let Some(lid) = c.by_sid.get(&sid).copied() {
            crate::core::close_live(&mut c, lid);
        }
        c.by_sid.remove(&sid);
    }
    let closed = be.lock().by_sid.get(&sid).is_none();
    let opened = be.session_open(&sid, None).unwrap_or(json!({}));
    pids.extend(be.lock().lives.values().map(|l| l.pid));
    t.check("closed session re-opens from its file (new Pi child)", closed && be.lock().by_sid.contains_key(&sid), "");
    let hist = opened["history"].as_array().cloned().unwrap_or_default();
    t.check("open returns history with a thinking block", hist.iter().any(|h| h["role"] == json!("assistant") && h["blocks"].as_array().map(|b| b.iter().any(|x| x["type"] == json!("thinking"))).unwrap_or(false)), format!("{} items", hist.len()));

    // delete
    t.check("delete without confirm refused", be.session_delete(&sid, false).err().as_deref() == Some("confirm required"), "");
    let file = row["file"].as_str().unwrap_or("").to_string();
    let d = be.session_delete(&sid, true);
    std::thread::sleep(Duration::from_millis(300));
    t.check("delete removes the file and the row", d.is_ok() && !Path::new(&file).exists() && !be.list_sessions().iter().any(|r| r["id"] == json!(sid)), file);

    // max 3 live children
    let mut ids = vec![];
    for _ in 0..4 {
        if let Ok(s) = be.session_new(Some(&ws_s), Some("off")) {
            ids.push(str_of(&s, "id").to_string());
            pids.extend(be.lock().lives.values().map(|l| l.pid));
        }
    }
    t.check("at most 3 live Pi children", ids.len() == 4 && be.live_count() <= 3, format!("{} sessions, {} live", ids.len(), be.live_count()));

    // chain mode checks that need no qchain run
    let cc = be.chain_card(Some(&ws_s));
    t.check("chain card check: folder without qchain.json", cc["ok"] == json!(false) && str_of(&cc, "reason").starts_with("This folder has no project card (qchain.json): "), cc.to_string());
    std::fs::write(ws.join("qchain.json"), "{\"test_cmd\":\"x\"}").ok();
    t.check("chain card check: folder with qchain.json", be.chain_card(Some(&ws_s))["ok"] == json!(true), "");
    t.check("chain plan: empty request refused", be.chain_plan(Some(&ws_s), "  ", &[]).err().as_deref() == Some("The request is empty."), "");
    t.check("chain: unknown id refused", be.chain_full("c0123456789ab").err().as_deref() == Some("unknown chain") && be.chain_full("zz").err().as_deref() == Some("unknown chain"), "");

    // stop the endpoint card
    let v = be.stop_model();
    t.check("endpoint card stop just stops watching", v["phase"] == json!("stopped"), v.to_string());
    let np = be.chain_plan(Some(&ws_s), "do it", &[]);
    t.check("chain plan refused with no model", np.err().as_deref() == Some("No model is running. Start a model card first: chain mode needs it."), "");
    let _ = PathBuf::new();
}

// ---- chain mode end to end with the stand-in qchain (test\fake-qchain.mjs; QD_TEST=1 + QD_CHAIN_CMD). Files: att_t
fn stub_calls(log: &Path) -> Vec<Value> {
    std::fs::read_to_string(log).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}
fn arg_after(call: &Value, k: &str) -> String {
    let a = call["args"].as_array().cloned().unwrap_or_default();
    a.iter().position(|x| x == &json!(k)).and_then(|i| a.get(i + 1)).map(js_string).unwrap_or_default()
}
fn wait_state(be: &Backend, id: &str, st: &str, ms: u64) -> Value {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        let c = be.chain_full(id).unwrap_or(json!({}));
        if c["state"] == json!(st) || Instant::now() > end {
            return c;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}
fn ev_names(c: &Value) -> Vec<String> {
    c["events"].as_array().cloned().unwrap_or_default().iter().map(|e| str_of(e, "ev").to_string()).collect()
}

fn chain_backend(over: &HashMap<&str, String>) -> (Backend, Config) {
    let cfg = Config::load(&|k| over.get(k).cloned());
    let (be, _rx) = Shared::new(cfg.clone());
    be.start_timers();
    (be, cfg)
}

fn chain_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let cb = base.join("chain");
    let proj = cb.join("ws").join("proj");
    let nocard = cb.join("ws").join("nocard");
    let _ = std::fs::create_dir_all(proj.join("src"));
    let _ = std::fs::create_dir_all(&nocard);
    let _ = std::fs::create_dir_all(cb.join("cards"));
    let _ = write_json(&cb.join("cards").join("fake-endpoint.json"), &fake_card(llm));
    std::fs::write(proj.join("qchain.json"), r#"{"test_cmd":"node test/smoke.mjs","test_files":["test/smoke.mjs"]}"#).ok();
    std::fs::write(proj.join("src").join("a.txt"), "alpha\n").ok();
    std::fs::write(proj.join("src").join("old.txt"), "old\n").ok();
    let stub_log = cb.join("stub-args.jsonl");
    // the stand-in writes its argument list here; the app passes it on through cleanEnv (the name has no KEY/TOKEN/SECRET)
    unsafe { std::env::set_var("QD_STUB_LOG", &stub_log) };
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CHAIN_CMD", desk_dir(&llm).join(crate::os::rel(r"test\fake-qchain.mjs")).to_string_lossy().into());
    over.insert("QD_CARDS", cb.join("cards").to_string_lossy().into());
    over.insert("QD_SESSIONS", cb.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", cb.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", cb.join("default-ws").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", cb.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    let (be, cfg) = chain_backend(&over);
    let ps = proj.to_string_lossy().into_owned();
    let ns = nocard.to_string_lossy().into_owned();
    let stub_pids = |log: &Path| stub_calls(log).iter().filter_map(|c| c["pid"].as_u64().map(|p| p as u32)).collect::<Vec<u32>>();

    // card check and refusals
    let (ok, no) = (be.chain_card(Some(&ps)), be.chain_card(Some(&ns)));
    t.check("chain: card check ok for a folder with qchain.json, reason for one without", ok["ok"] == json!(true) && no["ok"] == json!(false) && str_of(&no, "reason").contains("qchain.json"), format!("{} {}", ok, no));
    t.check("chain: plan refused for a folder without qchain.json", be.chain_plan(Some(&ns), "x", &[]).err().map(|e| e.contains("qchain.json")).unwrap_or(false), "");
    t.check("chain: plan refused while no model is running", be.chain_plan(Some(&ps), "x", &[]).err().map(|e| e.contains("No model is running")).unwrap_or(false), "");
    let _ = be.start_model("fake-endpoint");
    let up = wait_until(15000, || be.model_view()["phase"] == json!("ready"));
    t.check("chain: fake endpoint card ready", up, "");

    // an unclean plan cannot run
    let cu = be.chain_plan(Some(&ps), "UNCLEAN plan please", &[]).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let c = wait_state(&be, &cu, "plan_unclean", 25000);
    t.check("chain: unclean plan ends plan_unclean with its lint problems", c["state"] == json!("plan_unclean") && c["plan"]["clean"] == json!(false) && c["plan"]["lint"].to_string().contains("untouched"), c["state"].to_string());
    t.check("chain: run refused without a clean plan", be.chain_run(&cu, true).err().map(|e| e.contains("no clean plan")).unwrap_or(false), "");

    // stop while planning
    let cs = be.chain_plan(Some(&ps), "SLOWPLAN something slow", &[]).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    wait_until(10000, || ev_names(&be.chain_full(&cs).unwrap_or(json!({}))).iter().any(|n| n == "plan_question"));
    let busy = be.chain_plan(Some(&ps), "another one", &[]);
    t.check("chain: a second chain is refused while one is planning", busy.err().map(|e| e.contains("busy")).unwrap_or(false), "");
    let slow_pid = stub_calls(&stub_log).iter().filter(|c| str_of(c, "request").contains("SLOWPLAN")).last().and_then(|c| c["pid"].as_u64()).unwrap_or(0) as u32;
    let r = be.chain_stop(&cs);
    let c = wait_state(&be, &cs, "stopped", 15000);
    std::thread::sleep(Duration::from_millis(500));
    t.check("chain: stop while planning -> stopped, stand-in process gone", r.is_ok() && c["state"] == json!("stopped") && slow_pid != 0 && !pid_alive(slow_pid), format!("{} pid {}", c["state"], slow_pid));

    // plan -> board -> plan again
    let req = "Add \"the thing\"; echo pwned & more $(x) `y` %PATH%";
    let cm = be.chain_plan(Some(&ps), req, &[]).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let c = wait_state(&be, &cm, "plan_ready", 25000);
    let steps = c["plan"]["steps"].as_array().cloned().unwrap_or_default();
    t.check(
        "chain: plan -> plan_ready with a clean 3-step board (goal, files, check) and acceptance",
        c["state"] == json!("plan_ready") && c["plan"]["clean"] == json!(true) && steps.len() == 3 && steps.iter().all(|s| !str_of(s, "goal").is_empty() && s["files"].as_array().map(|a| !a.is_empty()).unwrap_or(false) && !str_of(s, "check").is_empty()) && c["plan"]["acceptance"].is_object(),
        c["state"].to_string(),
    );
    let names = ev_names(&c).join(",");
    t.check("chain: planning events in order (plan_start,log,work,plan_question x2,plan_lint,plan,log)", names == "plan_start,log,work,plan_question,plan_question,plan_lint,plan,log", &names);
    let pc = stub_calls(&stub_log).into_iter().filter(|x| x["mode"] == json!("plan")).last().unwrap_or(json!({}));
    t.check(
        "chain: qchain gets an argument array (the request in a file, byte for byte; endpoint without /v1, generated agent dir, local model, no credentials in env)",
        str_of(&pc, "request") == req && !pc["args"].to_string().contains("the thing") && arg_after(&pc, "--endpoint") == format!("http://127.0.0.1:{}", port(8123)) && arg_after(&pc, "--model").starts_with("local/") && same_path(Path::new(&arg_after(&pc, "--agent-dir")), &cfg.gen_agent_dir) && pc["args"][1] == json!(ps) && pc["hasKey"] == json!(false),
        pc["args"].to_string(),
    );
    let r = be.chain_replan(&cm, "keep the steps small");
    let c = wait_state(&be, &cm, "plan_ready", 25000);
    let pc2 = stub_calls(&stub_log).into_iter().filter(|x| x["mode"] == json!("plan")).last().unwrap_or(json!({}));
    t.check(
        "chain: plan again appends the extra instruction and plans again",
        r.is_ok() && c["state"] == json!("plan_ready") && str_of(&pc2, "request") == format!("{}\n\nAdditional instruction: keep the steps small", req) && ev_names(&c).iter().filter(|n| *n == "plan_start").count() == 2,
        str_of(&pc2, "request"),
    );
    let row = be.list_sessions().into_iter().find(|x| x["id"] == json!(cm)).unwrap_or(json!({}));
    t.check("chain: one row in the session list (kind chain, waiting while its plan awaits approval)", row["kind"] == json!("chain") && row["status"] == json!("waiting") && str_of(&row, "title").starts_with("Chain: "), row.to_string());

    // run
    let n0 = be.chain_full(&cm).map(|c| c["events"].as_array().map(|a| a.len()).unwrap_or(0)).unwrap_or(0);
    let r = be.chain_run(&cm, true);
    t.check("chain: run accepted for the clean plan", r.as_ref().map(|v| v["chain"]["state"] == json!("running")).unwrap_or(false), format!("{:?}", r.err()));
    let c = wait_state(&be, &cm, "done", 30000);
    let root = str_of(&c["result"], "root").to_string();
    t.check(
        "chain: run -> done with qchain's result (3/3 steps, root sha, gate verdict)",
        c["state"] == json!("done") && c["result"]["ok"] == json!(true) && c["result"]["steps_passed"] == json!(3) && root.len() == 40 && root.chars().all(|x| x.is_ascii_hexdigit()) && c["result"]["gate"] == json!("no breaking findings left"),
        c["result"].to_string(),
    );
    let seq: Vec<Value> = c["events"].as_array().cloned().unwrap_or_default().into_iter().skip(n0).collect();
    let got: Vec<String> = seq.iter().map(|e| str_of(e, "ev").to_string()).filter(|n| n != "log" && n != "work" && n != "plan").collect();
    let want = "run_start,chain_start,step_start,step_try,step_start,step_try,step_try,step_start,step_try,chain_done,review,repair,repair,review,gate_done,done";
    t.check("chain: run events in order (step 2 retried, review, repairs, gate, done)", got.join(",") == want, got.join(","));
    t.check("chain: events numbered in order and tagged with the run phase; the record's own number is past them", c["seq"].as_u64() > seq.last().and_then(|e| e["_q"].as_u64()) && seq.windows(2).all(|w| w[1]["_q"].as_u64() > w[0]["_q"].as_u64()) && seq.iter().filter(|e| e["ev"] == json!("step_try")).all(|e| e["ph"] == json!("run")), "");
    let row = be.list_sessions().into_iter().find(|x| x["id"] == json!(cm)).unwrap_or(json!({}));
    t.check("chain: finished row is idle with chainState done", row["status"] == json!("idle") && row["chainState"] == json!("done"), row.to_string());

    // transcripts
    let tx = be.chain_step(&cm, "step2-try1").unwrap_or(json!({}));
    let h = tx["history"].as_array().cloned().unwrap_or_default();
    t.check(
        "chain: step transcript in the history shape (user, assistant with thinking + tool call, tool result)",
        h.len() == 4 && h[0]["role"] == json!("user") && h[1]["blocks"].to_string().contains("thinking") && h[1]["blocks"].to_string().contains("toolCall") && h[2]["role"] == json!("toolResult"),
        tx.to_string().chars().take(200).collect::<String>(),
    );
    t.check("chain: repair transcript too", be.chain_step(&cm, "repair1-2").map(|v| v.to_string().contains("looked, nothing to fix")).unwrap_or(false), "");
    t.check("chain: session names not named by this chain's events are refused", be.chain_step(&cm, "step9-try9").is_err() && be.chain_step(&cm, "..").is_err() && be.chain_step(&cm, r"..\..\x").is_err(), "");

    // diff
    let d = be.chain_diff(&cm).unwrap_or(json!({}));
    let ds = str_of(&d, "diff");
    t.check("chain: diff root..HEAD (line added, file added, file deleted, review fix)", ds.contains("+line from step 1") && ds.contains("new file mode") && ds.contains("deleted file mode") && ds.contains("+review fix") && d["truncated"] == json!(false), ds.chars().take(200).collect::<String>());
    t.check("chain: diff of a chain that is not done is refused", be.chain_diff(&cu).is_err(), "");
    let (ap, np, op) = (proj.join("src").join("a.txt"), proj.join("src").join("new.txt"), proj.join("src").join("old.txt"));
    let rd = |p: &Path| std::fs::read_to_string(p).unwrap_or_default();
    t.check("chain: nothing reached the folder before Apply", rd(&ap) == "alpha\n" && !np.exists() && op.exists(), "");

    // apply
    std::fs::write(&ap, "alpha\nmy newer edit\n").ok();
    let r = be.chain_apply(&cm);
    t.check(
        "chain: apply refuses when a file changed since the start, names it, writes nothing",
        r.as_ref().err().map(|e| e.starts_with(crate::chain::REFUSED) && e.contains("src/a.txt")).unwrap_or(false) && rd(&ap) == "alpha\nmy newer edit\n" && !np.exists() && op.exists(),
        format!("{:?}", r),
    );
    std::fs::write(&ap, "alpha\n").ok();
    let r = be.chain_apply(&cm);
    t.check(
        "chain: apply copies modified, added and deleted files",
        r.as_ref().map(|v| v["applied"]["files"].as_array().map(|a| a.len()) == Some(3)).unwrap_or(false) && rd(&ap) == "alpha\nline from step 1\nreview fix\n" && rd(&np) == "new file\n" && !op.exists(),
        format!("{:?}", r),
    );
    let list = |p: &Path| {
        let mut v: Vec<String> = std::fs::read_dir(p).map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        v.sort();
        v.join(",")
    };
    t.check("chain: nothing else written (no temp files, card untouched)", list(&proj.join("src")) == "a.txt,new.txt" && list(&proj) == "qchain.json,src", format!("{} | {}", list(&proj.join("src")), list(&proj)));
    t.check("chain: second apply refused", be.chain_apply(&cm).err().map(|e| e.contains("already applied")).unwrap_or(false), "");
    t.check("chain: apply of a chain that is not done refused", be.chain_apply(&cu).is_err(), "");

    // stop while running, run again
    let cr = be.chain_plan(Some(&ps), "SLOWRUN slow steps", &[]).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    wait_state(&be, &cr, "plan_ready", 25000);
    let _ = be.chain_run(&cr, false);
    wait_until(15000, || ev_names(&be.chain_full(&cr).unwrap_or(json!({}))).iter().any(|n| n == "step_start"));
    let rc = stub_calls(&stub_log).into_iter().filter(|x| x["mode"] == json!("run")).last().unwrap_or(json!({}));
    t.check("chain: run without review passes --no-gate and the plan file", rc["args"].to_string().contains("--no-gate") && arg_after(&rc, "--plan").ends_with(&format!("{}.plan.json", cr)), rc["args"].to_string());
    let p0 = rc["pid"].as_u64().unwrap_or(0) as u32;
    let r = be.chain_stop(&cr);
    let c = wait_state(&be, &cr, "stopped", 15000);
    std::thread::sleep(Duration::from_millis(500));
    t.check("chain: stop while running -> stopped, process tree gone, plan kept", r.is_ok() && c["state"] == json!("stopped") && p0 != 0 && !pid_alive(p0) && c["plan"]["clean"] == json!(true), format!("{} alive={}", c["state"], pid_alive(p0)));
    let r = be.chain_run(&cr, false);
    t.check("chain: a stopped chain with a clean plan can run again", r.as_ref().map(|v| v["chain"]["state"] == json!("running")).unwrap_or(false), format!("{:?}", r.err()));
    wait_until(10000, || stub_calls(&stub_log).iter().filter(|x| x["mode"] == json!("run")).count() >= 3);
    let p1 = stub_calls(&stub_log).into_iter().filter(|x| x["mode"] == json!("run")).last().and_then(|x| x["pid"].as_u64()).unwrap_or(0) as u32;

    // restart: a new backend on the same folders (the app's shutdown kills the running stand-in)
    pids.extend(stub_pids(&stub_log));
    be.shutdown();
    std::thread::sleep(Duration::from_millis(1500));
    let (be2, _cfg2) = chain_backend(&over);
    let done = be2.chain_full(&cm).unwrap_or(json!({}));
    let intr = be2.chain_full(&cr).unwrap_or(json!({}));
    t.check(
        "chain: after a restart the finished chain is back (done, root, events, plan, applied record)",
        done["state"] == json!("done") && str_of(&done["result"], "root") == root && done["events"].as_array().map(|a| a.len()).unwrap_or(0) >= 20 && done["applied"]["files"].as_array().map(|a| a.len()) == Some(3),
        done["state"].to_string(),
    );
    t.check(
        "chain: a chain running at shutdown shows as interrupted (with the reason) and its process is gone",
        intr["state"] == json!("interrupted") && str_of(&intr, "error").contains("closed while this chain was running") && p1 != 0 && !pid_alive(p1),
        format!("{} {} alive={}", intr["state"], intr["error"], pid_alive(p1)),
    );
    t.check("chain: diff and transcripts still work after the restart", be2.chain_diff(&cm).map(|d| str_of(&d, "diff").contains("+line from step 1")).unwrap_or(false) && be2.chain_step(&cm, "step1-try1").map(|v| v["history"].as_array().map(|a| a.len()) == Some(4)).unwrap_or(false), "");
    t.check("chain: run refused after the restart (no model running)", be2.chain_run(&cr, true).err().map(|e| e.contains("No model is running")).unwrap_or(false), "");

    // discard
    be2.session_rename(&cu, "My chain title");
    t.check("chain: a chain can be renamed through the session operations", be2.list_sessions().iter().any(|x| x["id"] == json!(cu) && x["title"] == json!("My chain title")), "");
    let r = be2.chain_delete(&cu);
    t.check(
        "chain: discard removes the record, plan file and row; the work copy folder stays",
        r.is_ok() && be2.chain_full(&cu).is_err() && !cfg.sessions_dir.join("chains").join(format!("{}.json", cu)).exists() && !cfg.sessions_dir.join("chains").join(format!("{}.plan.json", cu)).exists() && !be2.list_sessions().iter().any(|x| x["id"] == json!(cu)) && cb.join("stubwork").is_dir(),
        "",
    );
    pids.extend(stub_pids(&stub_log));
    be2.shutdown();
    unsafe { std::env::remove_var("QD_STUB_LOG") };
}

/// `--ui-test <out dir>`: the real window driven by injected input against the fake model and the stand-in qchain,
/// all paths in a temp folder. Screenshots of the chain view go to <out dir>.
pub fn ui_test(out: &Path) -> i32 {
    let llm = find_llmroot();
    let base = std::env::temp_dir().join(format!("vabrik-uitest-{}", rand_hex(4)));
    let proj = base.join("ws").join("proj");
    for d in [base.join("fake"), base.join("cards"), base.join("default-ws"), proj.join("src")] {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::copy(llm.join(crate::os::rel(r"app\test\fake.py")), base.join("fake").join("fake.py"));
    let _ = write_json(&base.join("cards").join("fake-endpoint.json"), &fake_card(&llm));
    std::fs::write(proj.join("qchain.json"), r#"{"test_cmd":"node test/smoke.mjs","test_files":["test/smoke.mjs"]}"#).ok();
    std::fs::write(proj.join("src").join("a.txt"), "alpha\n").ok();
    std::fs::write(proj.join("src").join("old.txt"), "old\n").ok();
    let Some(fake_pid) = start_fake(&llm, &base.join("fake")) else {
        println!("FAIL fake model could not start (port 8123 busy or python missing)");
        return 1;
    };
    wait_until(10000, || http_status(&format!("http://127.0.0.1:{}/v1/models", port(8123)), 1000) == Some(200));
    let mut over: HashMap<&str, String> = HashMap::new();
    over.insert("QD_TEST", "1".into());
    over.insert("QD_CHAIN_CMD", desk_dir(&llm).join(crate::os::rel(r"test\fake-qchain.mjs")).to_string_lossy().into());
    over.insert("QD_CARDS", base.join("cards").to_string_lossy().into());
    over.insert("QD_SESSIONS", base.join("sessions").to_string_lossy().into());
    over.insert("QD_STATE", base.join("state").to_string_lossy().into());
    over.insert("QD_WORKSPACE", base.join("default-ws").to_string_lossy().into());
    over.insert("QD_GAMEKIT", base.join("the kit").to_string_lossy().into());
    over.insert("QD_QWEN_FLAG", base.join("qwen-mode.on").to_string_lossy().into());
    over.insert("QD_GUARD_IMAGE", "no-such-llama-server.exe".into());
    // (a stand-in too, and not there before its part of the test: a PC without a switch shows none)
    over.insert("QD_MODE_SCRIPT", base.join("mode.ps1").to_string_lossy().into());
    over.insert("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")).to_string_lossy().into());
    // a stand-in for GitHub's command line, signed in; its pull requests live in this folder
    let _ = std::fs::create_dir_all(base.join("gh"));
    std::fs::write(base.join("gh").join("signed-in"), "x").ok();
    let node = Config::load(&|_| None).node;
    over.insert("QD_GH", format!("{}|{}|{}", node.to_string_lossy(), crate::util::desk_dir(&llm).join(crate::os::rel(r"test\fake-gh.mjs")).to_string_lossy(), base.join("gh").to_string_lossy()));
    // the stand-ins for the makers' programs, each through a file of this test, so that one can be missing for a while
    let bin = base.join("fake-bin");
    let _ = std::fs::create_dir_all(&bin);
    for (k, f) in [("QD_CLAUDE_BIN", "claude"), ("QD_AGY_BIN", "agy")] {
        let real = crate::util::desk_dir(&llm).join("test").join(format!("fake-{}.mjs", f));
        let p = bin.join(format!("{}.mjs", f));
        std::fs::write(&p, format!("import {};\n", json!(format!("file:///{}", real.to_string_lossy().replace('\\', "/"))))).ok();
        over.insert(k, p.to_string_lossy().into());
    }
    // the "private" folder next to the UI projects is forced local-only (the locked policies stage)
    over.insert("QD_LOCAL_ONLY_ROOTS", base.join("ws").join("private").to_string_lossy().into());
    let cfg = Config::load(&|k| over.get(k).cloned());
    // the fake Antigravity CLI's sign-in marker lives here (not signed in until a stage writes it)
    let _ = std::fs::create_dir_all(base.join("agy-home"));
    unsafe {
        std::env::set_var("FAKE_AGY_HOME", base.join("agy-home"));
        std::env::remove_var("FAKE_AGY_NOHOOK");
    }
    // a git repo for the projects part (temp folder, local only)
    let uiproj = base.join("ws").join("uiproj");
    let _ = std::fs::create_dir_all(&uiproj);
    std::fs::write(uiproj.join("inside.txt"), "inside\n").ok();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.name", "Owner Test"],
        vec!["config", "user.email", "owner@example.invalid"],
        vec!["add", "-A"],
        vec!["commit", "-q", "-m", "first"],
    ] {
        let _ = crate::chain::git(&cfg, &args, &uiproj);
    }
    // the multi-PC stages: a git repo for the node project, a private folder, and node B (a second Vabrik process with its
    // own state, listening on 127.0.0.1 only)
    let nodeproj = base.join("ws").join("nodeproj");
    let private3 = base.join("ws").join("private").join("nodeprog");
    let _ = std::fs::create_dir_all(&nodeproj);
    let _ = std::fs::create_dir_all(&private3);
    std::fs::write(nodeproj.join("readme.txt"), "node project\n").ok();
    std::fs::write(private3.join("notes.txt"), "private material\n").ok();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.name", "Owner Test"],
        vec!["config", "user.email", "owner@example.invalid"],
        vec!["add", "-A"],
        vec!["commit", "-q", "-m", "first"],
    ] {
        let _ = crate::chain::git(&cfg, &args, &nodeproj);
    }
    let node_b = crate::nodes::HostProc::start(&base.join("nodeB"), &llm, &base.join("cards"), port(47641), "Node B").ok();
    let node_pid = node_b.as_ref().map(|h| h.pid());
    if let Some(h) = &node_b {
        h.wait("listening", 0, 20000);
    }
    let node_b = std::sync::Arc::new(std::sync::Mutex::new(node_b));
    let results = std::sync::Arc::new(std::sync::Mutex::new(crate::ui::uitest::Results::default()));
    let mut ut = crate::ui::uitest::UiTest::new(out.to_path_buf(), proj.to_string_lossy().into_owned(), results.clone());
    ut.proj2 = uiproj.to_string_lossy().into_owned();
    ut.proj3 = nodeproj.to_string_lossy().into_owned();
    ut.private3 = private3.to_string_lossy().into_owned();
    if node_b.lock().unwrap().is_some() {
        ut.node = Some(node_b.clone());
    }
    let code = crate::ui::run_cfg(cfg, None, Some(ut));
    let node_quit = node_b.lock().unwrap().take().map(|h| h.quit());
    let mut t = T { pass: 0, fail: 0 };
    let res = results.lock().unwrap();
    for (ok, _, _) in &res.lines {
        if *ok {
            t.pass += 1
        } else {
            t.fail += 1
        }
    }
    t.check("window closed normally", code == 0, code.to_string());
    let mut pids = res.pids.clone();
    pids.push(fake_pid);
    pids.extend(node_pid);
    pids.extend(node_quit);
    drop(res);
    finish(t, &base, &pids)
}
