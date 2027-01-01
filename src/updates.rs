// Keeping things current (owner: "auto update handles things like llama engine and checking for better versions of
// currently used models, local and cli; auto checker looks at HF for latest and greatest new models to give a try,
// downloads, calibrates, runs the test suite").
//
// The work is done by updates\updates.py, one run at a time, so a slow download or a test never lives inside the window:
//   - it checks llama.cpp, Claude Code, Pi, the model files in use and Hugging Face's new models, downloads with
//     checksums, tries an engine or a model against what is in use now, and keeps what it replaced for Undo;
//   - its state is state\updates\state.json; the owner's settings (settings.json) and the CLI models Vabrik offers
//     (known.json, models.json) are written here.
// This file starts it: on the owner's clicks, and by itself (updates_tick) with only what is fine right now. Checks and
// downloads may run any time, a CLI is replaced only while no role works, and a test, which needs the whole graphics
// card, runs only while the owner is away (or as set), model mode is on and nothing uses the card. On a PC where no setup was
// finished yet, and that has no models of its own, nothing of this happens by itself, and nothing is looked for or fetched on
// a connection Windows calls metered unless the owner says so ("onMetered"): updates.py `step` decides that. Starting a model
// always comes first: a running test stops at once and goes on later where it was.
// The tool watches its stdin: when this app goes away, so does the tool and every server it started. It never stops in the
// middle of replacing files.
use crate::core::Shared;
use crate::util::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

#[derive(Default)]
pub struct UpdState {
    job: Option<Job>,
    n: u64,
    /// when the keeper may look again, and what it was allowed to do last time
    next: u64,
    allowed: String,
    error: Option<String>,
    /// a setup the owner started found the graphics card taken: when to look again whether it is free
    again: Option<u64>,
    /// what was switched on in the setup's window: when it is tried (again)
    want_at: u64,
}
/// may a person start something now? Beside a job that gives way they may (Job::soft)
pub fn free(job: &Value) -> bool {
    !job.is_object() || job["soft"] == json!(true)
}
#[derive(Default)]
pub struct UpdBox {
    m: Mutex<UpdState>,
}
struct Job {
    n: u64,
    what: String,
    auto: bool,
    /// it may use the graphics card
    trial: bool,
    /// what was switched on in the setup's window is being fetched: whatever a person presses goes before it, and it goes on afterwards
    soft: bool,
    /// a setup that the owner started, and whether it needs the graphics card at this moment: while it downloads it does not
    setup: bool,
    card: bool,
    pid: u32,
    stdin: Option<ChildStdin>,
    text: String,
    pct: Option<u64>,
    since: u64,
}

/// how soon a setup that waits for the graphics card looks again
const AGAIN: u64 = 20_000;
/// a download that did not come (no internet) is tried again after this
const WANT_AGAIN: u64 = 10 * 60_000;
/// the setup is not finished, nobody stopped it, and it waits for the graphics card
pub fn card_taken(run: &Value) -> bool {
    run.is_object() && run["done"] != json!(true) && run["stopped"] != json!(true) && run["card"] == json!(true)
}

/// what of a setup is done without the graphics card: a chat with a local model runs beside it, and it does not wait for model mode
const NO_CARD: [&str; 4] = ["engine", "download", "library", "voices"];
fn needs_card(run: &Value) -> bool {
    !run.is_object() || run["done"] == json!(true) || !NO_CARD.contains(&str_of(run, "step"))
}

pub const WHEN: [&str; 3] = ["away", "always", "ask"];

/// CLI models the owner added from the Updates page (provider, id, label), beside the built-in lists
static EXTRA: RwLock<Vec<(&'static str, &'static str, &'static str)>> = RwLock::new(Vec::new());
/// (one that became a built-in one since is not there twice)
pub fn extra(provider: &str) -> Vec<(&'static str, &'static str)> {
    EXTRA.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|x| x.0 == provider && !built_in(provider, x.1)).map(|x| (x.1, x.2)).collect()
}

/// what Vabrik came with and what the owner added: they are favorites until the owner takes them away (models.rs)
pub fn chosen(provider: &str) -> Vec<(&'static str, &'static str)> {
    let own: &[(&'static str, &'static str)] = match provider {
        "claude" => &crate::claude::MODELS,
        "gemini" => &crate::gemini::MODELS,
        "codex" => &crate::codex::MODELS,
        _ => &[],
    };
    own.iter().copied().chain(extra(provider)).collect()
}

fn dir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("updates")
}
/// updates\updates.py beside this program (any folder above it); a test names its own
pub(crate) fn tool(cfg: &Config) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("QD_UPDATES_PY").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p)).filter(|p| p.is_file());
    }
    if cfg.test_mode {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).map(|d| d.join("updates").join("updates.py")).find(|p| p.is_file())
}
pub(crate) fn python(cfg: &Config) -> PathBuf {
    let own = crate::os::python_in(&cfg.llm_root);
    if own.is_file() { own } else if cfg!(unix) { "python3".into() } else { "python".into() }
}
/// a model id a CLI may be started with: letters, digits, dots and dashes
pub(crate) fn id_ok(id: &str) -> bool {
    id.len() < 80 && !id.starts_with('-') && !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

use crate::os::idle_ms;

/// a setting of the right kind and within its limits
pub(crate) fn norm_setting(key: &str, v: &Value) -> Result<Value, String> {
    Ok(match key {
        "check" | "autoOwn" | "autoEngine" | "autoCli" | "autoMine" | "autoTune" | "autoNew" | "anyLicence" | "pictures" | "onMetered" => json!(v.as_bool().ok_or(format!("{} is on or off.", key))?),
        "when" => json!(v.as_str().filter(|w| WHEN.contains(w)).ok_or("when is away, always or ask.")?),
        "awayMinutes" => json!(v.as_u64().ok_or("awayMinutes is a number of minutes.")?.clamp(5, 600)),
        "maxFileGb" => json!(v.as_u64().ok_or("maxFileGb is a number.")?.clamp(5, 200)),
        // which llama.cpp build to keep up to date; empty: the one this PC's graphics card needs. The kinds are a table in
        // updates\hw.py, and one that is not in it or does not run here counts as empty
        "engineKind" => json!(v.as_str().filter(|k| k.len() <= 16 && k.chars().all(|c| c.is_ascii_lowercase())).ok_or("engineKind is the short name of an engine kind.")?),
        "monthlyGb" => json!(v.as_u64().ok_or("monthlyGb is a number.")?.clamp(0, 2000)),
        _ => return Err(format!("Unknown update setting \"{}\".", key)),
    })
}

/// a test with the real models: nothing is looked up, fetched or tried by itself meanwhile
pub static HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the ready-made team the setup leaves behind (a roster template)
pub const TEAM: &str = "This PC";

/// the setup the owner started, as the tool keeps it (updates\setup.py)
/// what kind of model one is that the owner found (own.py), in one line
pub fn own_about(m: &Value) -> String {
    let mut l = vec![];
    if !str_of(m, "maker").is_empty() {
        l.push(format!("From {}", str_of(m, "maker")));
    }
    if m["makes"] == json!("pictures") {
        l.push(format!("makes pictures ({})", str_of(m, "familyName")));
    }
    if m["makes"] == json!("videos") {
        // (of the kinds that go by a recipe only those with a part for it make the sound too)
        let sound = m["recipe"].is_null() || m["needs"].as_array().into_iter().flatten().any(|p| str_of(p, "part").contains("audio"));
        l.push(format!("makes videos{} ({})", if sound { " with sound" } else { "" }, str_of(m, "familyName")));
    }
    if let Some(p) = m["params"].as_f64().filter(|p| *p > 0.0) {
        l.push(format!("{:.0}B parameters", (p / 1e9).max(1.0)));
    }
    if m["eyes"]["size"].is_u64() {
        l.push("sees pictures".into());
    }
    if !str_of(m, "licence").is_empty() {
        l.push(format!("licence {}", str_of(m, "licence")));
    }
    l.join(", ")
}

/// the line under a file's name: how it would run here, and what its size means for the answers
pub fn own_note(b: &Value, only: bool) -> String {
    let g = str_of(b, "grain");
    let l = [if b["best"] == json!(true) && !only { "Suits this PC best.".to_string() } else { String::new() }, str_of(b, "note").to_string(), if g.is_empty() { String::new() } else { format!("Quality: {}.", g) }];
    l.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ")
}
/// what the button of a file on "Add a model" says, and whether there is anything to press: in the list already, here already, or what comes down
pub fn own_button(b: &Value, m: &Value) -> (String, bool) {
    let n = |v: &Value| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)).unwrap_or(0);
    let rest = n(&m["extra"]);
    match str_of(b, "have") {
        "list" => ("In your list already".into(), false),
        "here" if rest == 0 => ("Set up, already here".into(), true),
        "here" => (format!("Set up, downloads only {}", crate::away::gb(rest)), true),
        _ if m["path"].is_string() => ("Set up".into(), true),
        _ => (format!("Download {} and set up", crate::away::gb(n(&b["size"]) + rest + n(&m["eyes"]["size"]))), true),
    }
}
/// the offline library as the updater last saw it (library.py): what is on offer, what was asked for, what went wrong
fn library_state(cfg: &Config) -> Value {
    crate::store::read_state(&dir(cfg).join("state.json"), Value::is_object).map(|s| s["library"].clone()).unwrap_or(Value::Null)
}
fn setup_run(cfg: &Config) -> Value {
    crate::store::read_state(&dir(cfg).join("state.json"), Value::is_object).map(|s| s["setup"]["run"].clone()).unwrap_or(Value::Null)
}
/// which setup came to its end; one the owner broke off to choose again did not
fn setup_done(run: &Value) -> Option<u64> {
    run["at"].as_u64().filter(|_| run["done"] == json!(true) && run["ended"] != json!(true))
}

/// how everything stands until somebody changes it
pub fn usual() -> Value {
    json!({"check": true, "autoOwn": true, "when": "away", "awayMinutes": 20, "autoEngine": true, "autoCli": true, "autoMine": true, "autoTune": true, "autoNew": true, "anyLicence": false, "pictures": true, "onMetered": false, "maxFileGb": 45, "monthlyGb": 150})
}
impl Shared {
    /// after a setup: a coder, a reviewer and a reader on the models that came through it, as a roster template
    fn setup_team(self: &Arc<Self>) {
        // the owner's own changes to it stay
        if self.templates_list().iter().any(|t| str_of(t, "name") == TEAM) {
            return;
        }
        let run = &setup_run(&self.cfg);
        let ok: Vec<(&str, bool, f64)> = run["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|id| &run["results"][id])
            .filter(|r| r["ok"] == json!(true) && !str_of(r, "card").is_empty())
            .map(|r| (str_of(r, "card"), r["tools"] != json!(false), r["measured"]["python_tps"].as_f64().unwrap_or(0.0)))
            .collect();
        // work needs reliable tool calls; reading and judging go to the quickest one
        let Some(best) = ok.iter().find(|m| m.1) else { return };
        let quick = ok.iter().filter(|m| m.1).max_by(|a, b| a.2.total_cmp(&b.2)).unwrap_or(best);
        let judge = ok.iter().find(|m| m.0 != best.0).unwrap_or(best);
        let role = |name: &str, card: &str, write: bool, job: &str| json!({"name": name, "model": {"provider": "local", "id": card}, "maxCopies": 1, "permission": if write { "write" } else { "read" }, "job": job});
        let team = [
            role("coder", best.0, true, "writes and changes the code"),
            role("reviewer", judge.0, false, "checks the coder's work against the task"),
            role("reader", quick.0, false, "reads files and reports what is in them"),
        ];
        if let Err(e) = self.template_save(TEAM, &team) {
            println!("the setup's team was not saved: {}", e);
        }
    }
    fn upd(&self) -> std::sync::MutexGuard<'_, UpdState> {
        self.updates.m.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn updates_settings(&self) -> Value {
        let mut d = usual();
        if let Some(f) = crate::store::read_state(&dir(&self.cfg).join("settings.json"), Value::is_object) {
            for (k, v) in obj(&f) {
                d[k] = v;
            }
        }
        d
    }
    pub fn updates_set(self: &Arc<Self>, key: &str, v: &Value) -> Result<Value, String> {
        self.updates_put(&[(key.to_string(), norm_setting(key, v)?)])?;
        Ok(self.updates_view())
    }
    /// choices from another PC's settings file (move_pc.rs): only what differs here is written. How many that were
    pub(crate) fn updates_take(self: &Arc<Self>, set: &Value) -> Result<usize, String> {
        let cur = self.updates_settings();
        let mut l = vec![];
        for (k, v) in obj(set) {
            let n = norm_setting(&k, &v)?;
            if cur[k.as_str()] != n {
                l.push((k, n));
            }
        }
        if !l.is_empty() {
            self.updates_put(&l)?;
            self.updates_emit(true);
        }
        Ok(l.len())
    }
    fn updates_put(&self, set: &[(String, Value)]) -> Result<(), String> {
        // only what the owner set is written, so a later default still reaches everything else
        let p = dir(&self.cfg).join("settings.json");
        let mut f = crate::store::read_to_change(&p, Value::is_object)?.unwrap_or(json!({}));
        for (k, v) in set {
            f[k.as_str()] = v.clone();
        }
        let _ = std::fs::create_dir_all(dir(&self.cfg));
        crate::store::save_state(&p, &f).map_err(|e| e.to_string())?;
        // something was turned off: what runs by itself stops and starts again with the new settings
        if self.upd().job.as_ref().is_some_and(|j| j.auto) {
            self.updates_stop();
        }
        self.upd().next = 0;
        Ok(())
    }

    pub(crate) fn updates_cmd(&self, tool: &PathBuf) -> Command {
        let mut c = Command::new(python(&self.cfg));
        apply_clean_env(&mut c, &self.cfg);
        c.arg(tool).env("UPD_STATE", dir(&self.cfg)).env("UPD_CARDS", &self.cfg.cards).env("OD_LLM", &self.cfg.llm_root).env("PYTHONUTF8", "1").env("PYTHONUNBUFFERED", "1").env("PYTHONDONTWRITEBYTECODE", "1");
        if self.cfg.test_mode {
            c.env("QD_GAMEKIT", crate::gamekit::home(&self.cfg));
        }
        hidden(&mut c);
        c
    }
    /// everything the Updates page shows
    pub fn updates_view(&self) -> Value {
        let mut v = match tool(&self.cfg) {
            None => json!({"missing": true}),
            Some(t) => seen(self.updates_cmd(&t).arg("view").stdin(Stdio::null()).stderr(Stdio::piped()).output()),
        };
        v["settings"] = self.updates_settings();
        let mine = EXTRA.read().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(a) = v["newModels"].as_array_mut() {
            // (one that Vabrik has brought along since stands in the list anyway: there is nothing left to add)
            a.retain(|m| !built_in(str_of(m, "provider"), str_of(m, "id")));
            for m in a {
                if mine.iter().any(|x| m["provider"] == json!(x.0) && m["id"] == json!(x.1)) {
                    m["status"] = json!("added");
                }
            }
        }
        self.models_dress(&mut v);
        Self::sets_dress(&mut v);
        v["job"] = self.updates_job();
        v["error"] = json!(self.upd().error);
        v["testsWait"] = json!(self.updates_card_wait(&v["settings"], true));
        v
    }
    /// the voices as the updater last saw them (voices.py): what there is, what this PC should have, what was asked for
    pub fn updates_voices(&self) -> Value {
        self.updates_part("voices")
    }
    /// one part of what the updater wrote down last
    pub(crate) fn updates_part(&self, k: &str) -> Value {
        crate::store::read_state(&dir(&self.cfg).join("state.json"), Value::is_object).map(|s| s[k].clone()).unwrap_or(Value::Null)
    }
    pub fn updates_library(&self) -> Value {
        library_state(&self.cfg)
    }
    /// why the owner's last job did not work out
    pub fn updates_error(&self) -> Option<String> {
        self.upd().error.clone()
    }
    pub fn updates_job(&self) -> Value {
        match &self.upd().job {
            Some(j) => json!({"what": j.what, "auto": j.auto, "trial": j.trial, "soft": j.soft, "text": j.text, "pct": j.pct, "since": j.since}),
            None => Value::Null,
        }
    }

    /// run the tool once. `what` is what the page says while it runs
    pub fn updates_run(self: &Arc<Self>, args: &[&str], auto: bool, trial: bool, what: &str) -> Result<(), String> {
        let tool = tool(&self.cfg).ok_or("The updater (updates\\updates.py) is not beside Vabrik.")?;
        if !auto && self.upd().job.as_ref().is_some_and(|j| j.auto) {
            // the owner's click comes before what runs by itself; a download goes on later where it stopped
            self.updates_stop();
        }
        // (a setup by hand begins with what needs no graphics card, and waits for the card by itself when it comes to that)
        let setup = !auto && matches!(args, ["setup", ..] | ["own-take", ..]);
        if trial && !setup {
            if let Some(w) = self.updates_card_wait(&self.updates_settings(), auto) {
                return Err(w);
            }
        }
        let _ = std::fs::create_dir_all(dir(&self.cfg));
        self.updates_write_known();
        let mut st = self.upd();
        if let Some(j) = &st.job {
            return Err(format!("One thing at a time: {}.", j.what));
        }
        let mut ch = self.updates_cmd(&tool).args(args).env("UPD_WATCH", "1").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("The updater did not start: {}", e))?;
        self.spawned.lock().unwrap_or_else(|e| e.into_inner()).push(ch.id());
        st.n += 1;
        let n = st.n;
        st.error = None;
        st.job = Some(Job { n, what: what.into(), auto, trial, soft: auto && matches!(args, ["small-get" | "voices-get", ..]), setup, card: trial && !(setup && !needs_card(&setup_run(&self.cfg))), pid: ch.id(), stdin: ch.stdin.take(), text: String::new(), pct: None, since: now_ms() });
        drop(st);
        self.updates_emit(true);
        let me = self.clone();
        // (a setup also goes on by itself, so what the job was started for does not tell)
        let before = setup_done(&setup_run(&self.cfg));
        // (one thing by name: only its maker is asked)
        let what_for = match args {
            ["install", k] => Some(k.to_string()),
            _ => None,
        };
        let out = ch.stdout.take();
        std::thread::spawn(move || {
            let (mut did, mut err) = (false, None);
            for l in BufReader::new(out.unwrap()).split(b'\n').map_while(Result::ok) {
                let Ok(ev) = serde_json::from_slice::<Value>(&l) else { continue };
                let mut reload = false;
                match str_of(&ev, "ev") {
                    "progress" | "wait" => {
                        if let Some(j) = me.upd().job.as_mut().filter(|j| j.n == n) {
                            j.text = str_of(&ev, "text").into();
                            j.pct = ev["pct"].as_f64().map(|p| p.clamp(0.0, 100.0) as u64);
                        }
                    }
                    "state" => {
                        reload = true;
                        if setup {
                            let card = needs_card(&setup_run(&me.cfg));
                            if let Some(j) = me.upd().job.as_mut().filter(|j| j.n == n) {
                                j.card = trial && card;
                            }
                        }
                    }
                    "done" => did = ev["did"] == json!(true),
                    "error" => err = Some(str_of(&ev, "text").to_string()),
                    _ => continue,
                }
                me.updates_emit(reload);
            }
            let _ = ch.wait();
            // (a model server that goes away is seen at once; how full the card is, only the updater can tell, so it is asked less often)
            let again = card_taken(&setup_run(&me.cfg)).then(|| now_ms() + me.again_ms() * if me.foreign_servers(None) > 0 { 1 } else { 9 });
            {
                let mut st = me.upd();
                if st.job.as_ref().is_some_and(|j| j.n == n) {
                    st.job = None;
                }
                // by itself: on to the next thing while there is one, else look again later
                if auto {
                    st.next = now_ms() + if did { 3000 } else if err.is_some() { 30 * 60000 } else { 10 * 60000 };
                } else {
                    st.next = st.next.min(now_ms() + 5000);
                    st.error = err;
                    st.again = again;
                }
            }
            if !me.quitting.load(Ordering::SeqCst) {
                // a maker's program may be there now, or gone: who can answer is asked again, and what it serves
                if did && !me.cfg.test_mode {
                    for who in ["claude", "codex", "gemini", "devin"].into_iter().filter(|w| what_for.as_deref().is_none_or(|k| k == *w)) {
                        me.maker_check(who);
                    }
                    me.models_due();
                }
                // an update may have changed the model cards
                let now = setup_done(&setup_run(&me.cfg));
                if now.is_some() && now != before {
                    me.setup_team();
                }
                me.emit(json!({"t": "cards", "list": me.cards_view()}));
                me.emit(json!({"t": "catalogue", "list": me.catalogue()}));
                me.updates_emit(true);
            }
        });
        Ok(())
    }
    pub(crate) fn updates_emit(&self, reload: bool) {
        self.emit(json!({"t": "updates", "job": self.updates_job(), "reload": reload}));
    }
    /// stop the running job and wait for it to be gone: closing its stdin ends it and every server it started; it finishes a
    /// swap of files first
    pub fn updates_stop(&self) {
        let (n, pid) = {
            let mut st = self.upd();
            let Some(j) = st.job.as_mut() else { return };
            j.stdin = None;
            j.text = "stopping".into();
            (j.n, j.pid)
        };
        // (what gave way goes on as soon as nothing else runs)
        self.upd().want_at = 0;
        let end = now_ms() + 120000;
        while self.upd().job.as_ref().is_some_and(|j| j.n == n) {
            if now_ms() > end {
                kill_tree(pid);
                std::thread::sleep(Duration::from_millis(500));
                self.upd().job.take_if(|j| j.n == n);
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    /// the owner pressed Stop: nothing starts by itself for an hour, and a setup that is not finished waits for the owner, also after a restart
    pub fn updates_hold(&self) -> Result<(), String> {
        if !crate::install::wanted(&self.cfg.llm_root).is_empty() {
            let _ = crate::install::want(&self.cfg.llm_root, &[]);
        }
        {
            let mut st = self.upd();
            st.next = now_ms() + 3600000;
            st.allowed = "check,download,install,trial".into();
        }
        let run = setup_run(&self.cfg);
        if !run.is_object() || run["done"] == json!(true) {
            return Ok(());
        }
        let t = tool(&self.cfg).ok_or("The updater (updates\\updates.py) is not beside Vabrik.")?;
        let ok = self.updates_cmd(&t).arg("setup-stop").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
        if ok { Ok(()) } else { Err("It is stopped for now, but that could not be written down, so it may go on by itself later.".into()) }
    }
    /// a model is about to start: a test that holds the card makes room (it goes on later where it was)
    pub fn updates_yield(&self) {
        if !self.updates_testing() {
            return;
        }
        self.updates_stop();
        self.upd().next = now_ms() + 60000;
        let end = now_ms() + 20000;
        while self.foreign_servers(None) > 0 && now_ms() < end {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    /// a job that may hold the graphics card runs now
    pub fn updates_testing(&self) -> bool {
        self.upd().job.as_ref().is_some_and(|j| j.card)
    }
    pub fn updates_shutdown(&self) {
        if let Some(j) = self.upd().job.as_mut() {
            j.stdin = None;
        }
    }

    /// why a test cannot run now; None = it can. `auto`: started by itself, so the owner's "when" counts too
    fn updates_card_wait(&self, s: &Value, auto: bool) -> Option<String> {
        if auto && str_of(s, "when") == "ask" {
            return Some("Tests run only when you start them.".into());
        }
        if !self.cfg.mode_on() {
            return Some("Tests wait until model mode is on: the graphics card is kept for other work now.".into());
        }
        if self.updates_testing() {
            return None;
        }
        if self.lock().running() {
            return Some("Tests wait until no model is running.".into());
        }
        if let Some(w) = self.runs_busy() {
            return Some(format!("Tests wait: {}.", w));
        }
        if self.lock().model.foreign {
            return Some("Tests wait: another job is using the card.".into());
        }
        let m = s["awayMinutes"].as_u64().unwrap_or(20);
        if auto && str_of(s, "when") == "away" && idle_ms() < m * 60000 {
            return Some(format!("Tests start when you have been away for {} minutes.", m));
        }
        None
    }
    /// what may be done by itself at this moment
    pub fn updates_allow(&self, s: &Value) -> String {
        if s["check"] != json!(true) {
            return String::new();
        }
        let mut a = vec!["check", "download"];
        if self.runs_busy().is_none() {
            a.push("install");
        }
        if self.updates_card_wait(s, true).is_none() {
            a.push("trial");
        }
        a.join(",")
    }
    pub fn updates_tick(self: &Arc<Self>) {
        let s = self.updates_settings();
        let (busy, auto_trial) = {
            let st = self.upd();
            (st.job.is_some(), st.job.as_ref().is_some_and(|j| j.auto && j.trial))
        };
        // (a model was started in the moment in which a setup went on from its download to its test)
        if self.upd().job.as_ref().is_some_and(|j| j.setup && j.card) && self.lock().running() {
            self.updates_yield();
            return;
        }
        // the owner is back: their PC is theirs again
        if auto_trial && str_of(&s, "when") == "away" && idle_ms() < 60000 {
            self.updates_stop();
            self.upd().next = now_ms() + 60000;
            return;
        }
        if busy || self.updates_again(&s) || self.updates_wanted() {
            return;
        }
        let mut allow = self.updates_allow(&s);
        // (a setup of the owner's waits for the graphics card: nothing that runs by itself gets it before)
        if self.upd().again.is_some() {
            allow = allow.split(',').filter(|a| *a != "trial").collect::<Vec<_>>().join(",");
        }
        if allow.is_empty() {
            return;
        }
        {
            let mut st = self.upd();
            let more = allow.split(',').any(|a| !st.allowed.split(',').any(|b| a == b));
            let due = now_ms() >= st.next;
            st.allowed = allow.clone();
            if !due && !more {
                return;
            }
        }
        let trial = allow.contains("trial");
        if self.updates_run(&["auto", &allow], true, trial, "Looking for something to update").is_err() {
            self.upd().next = now_ms() + 30 * 60000;
        }
    }
    /// what the person switched on in the setup's window is fetched once, one after the other. What breaks off (no internet) is tried again; a Stop of
    /// theirs ends it, and the Setup page has it
    pub(crate) fn updates_wanted(self: &Arc<Self>) -> bool {
        let root = &self.cfg.llm_root;
        let l = crate::install::wanted(root);
        let Some(w) = l.first() else { return false };
        let there = match w.as_str() {
            "small" => self.updates_small()["have"] == json!(true),
            _ => self.updates_voices()["list"].as_array().is_some_and(|v| ["small", "listen"].iter().all(|i| v.iter().any(|p| p["id"] == json!(i) && p["have"] == json!(true)))),
        };
        if there {
            let _ = crate::install::want(root, &l[1..]);
            self.upd().want_at = 0;
            return self.updates_wanted();
        }
        if now_ms() < self.upd().want_at {
            return false;
        }
        self.upd().want_at = now_ms() + if self.cfg.test_mode { 1500 } else { WANT_AGAIN };
        match w.as_str() {
            "small" => self.updates_run(&["small-get"], true, false, "Downloading the small model"),
            _ => self.updates_run(&["voices-get", r#"["small","listen"]"#], true, false, "Downloading the voice"),
        }
        .is_ok()
    }
    /// the small model for any PC (updates\parts.py): is it here, how much is left to download, and why not yet
    pub fn updates_small(&self) -> Value {
        let root = &self.cfg.llm_root;
        let v = self.updates_part("small");
        json!({"have": root.join("app").join("cards").join("lfm3-1.7b.json").is_file() && root.join("models").join("lfm3-1.7b").is_dir(), "why": v["why"]})
    }
    fn again_ms(&self) -> u64 {
        if self.cfg.test_mode { 1000 } else { AGAIN }
    }
    /// a setup the owner started had to wait for the graphics card: it goes on as soon as the card is free, whether the owner is at the PC or not
    fn updates_again(self: &Arc<Self>, s: &Value) -> bool {
        if self.upd().again.is_none_or(|t| now_ms() < t) {
            return false;
        }
        let run = setup_run(&self.cfg);
        if !card_taken(&run) {
            self.upd().again = None;
            return false;
        }
        self.upd().again = Some(now_ms() + self.again_ms());
        // (cheap to ask: the updater itself starts only when no model server runs)
        // (one that was interrupted while it downloaded does not need the card yet)
        (!needs_card(&run) || self.foreign_servers(None) == 0 && self.updates_card_wait(s, false).is_none()) && self.updates_run(&["setup"], false, true, "Setting up this PC").is_ok()
    }
    /// the keeper (the app calls this once; tests call updates_tick themselves)
    pub fn updates_start(self: &Arc<Self>) {
        self.updates_load_models();
        crate::models::load(&self.cfg);
        self.models_due();
        if self.cfg.test_mode || HOLD.load(Ordering::Relaxed) {
            return;
        }
        self.exam_clean();
        self.renew_begin();
        let tools = tool(&self.cfg).is_some();
        // the start of the app comes first
        self.upd().next = now_ms() + 60000;
        self.upd().allowed = "check,download,install,trial".into();
        self.upd().again = card_taken(&setup_run(&self.cfg)).then(|| now_ms() + 60000);
        let me = self.clone();
        std::thread::spawn(move || {
            let mut n = 0u32;
            while !me.quitting.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(500));
                n += 1;
                if n % 20 == 0 {
                    me.renew_tick();
                }
                if n % 20 == 0 && tools {
                    me.updates_tick();
                }
            }
        });
    }

    // ---------------------------------------------------------------- newer Claude, Gemini and Codex models
    pub fn updates_load_models(&self) {
        let l = crate::store::read_state(&dir(&self.cfg).join("models.json"), Value::is_array).unwrap_or(json!([]));
        let mut e = EXTRA.write().unwrap_or_else(|e| e.into_inner());
        e.clear();
        for m in l.as_array().unwrap() {
            let p = match str_of(m, "provider") {
                "claude" => "claude",
                "gemini" => "gemini",
                "codex" => "codex",
                _ => continue,
            };
            let (id, label) = (str_of(m, "id"), str_of(m, "label"));
            if p == "gemini" {
                crate::gemini::learn(id, &m["levels"]);
            }
            if id_ok(id) && !label.is_empty() && !built_in(p, id) {
                e.push((p, String::leak(id.into()), String::leak(label.into())));
            }
        }
    }
    fn updates_write_known(&self) {
        // (only those: a new one is still offered there, also when it stands on its maker's list already)
        let l: Vec<Value> = ["claude", "gemini", "codex"].into_iter().flat_map(chosen).map(|m| json!({"id": m.0})).collect();
        let _ = write_json(&dir(&self.cfg).join("known.json"), &json!(l));
        // (a new Codex is tried with exactly what Vabrik starts it with)
        let _ = write_json(&dir(&self.cfg).join("codex.json"), &json!({"args": crate::codex::codex_args(), "off": crate::codex::must_be_off()}));
    }
    /// put a newer cloud model on the list (or take it off). It is offered to roles; no role changes by itself
    pub fn updates_model(self: &Arc<Self>, provider: &str, id: &str, on: bool) -> Result<Value, String> {
        let v = self.updates_view();
        let found = v["newModels"].as_array().and_then(|a| a.iter().find(|m| m["provider"] == json!(provider) && m["id"] == json!(id))).cloned();
        let p = dir(&self.cfg).join("models.json");
        let mut l = crate::store::read_to_change(&p, Value::is_array)?.unwrap_or(json!([])).as_array().cloned().unwrap_or_default();
        l.retain(|m| m["provider"] != json!(provider) || m["id"] != json!(id));
        if on {
            let m = found.filter(|_| id_ok(id)).ok_or("That model is not one the check found.")?;
            l.push(json!({"provider": provider, "id": id, "label": m["label"], "levels": m["levels"]}));
        }
        crate::store::save_state(&p, &json!(l)).map_err(|e| e.to_string())?;
        self.updates_load_models();
        self.updates_write_known();
        self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        Ok(self.updates_view())
    }
}
/// what the updater shows, or why it shows nothing
fn seen(o: std::io::Result<std::process::Output>) -> Value {
    let no = |why: String| json!({"missing": true, "why": why});
    match o {
        Err(e) => no(format!("Python does not start: {}", e)),
        Ok(o) => match serde_json::from_slice::<Value>(&o.stdout) {
            Ok(v) if v.is_object() => v,
            // (the last line of a Python error says what it was)
            _ => no(String::from_utf8_lossy(&o.stderr).lines().rev().map(str::trim).find(|l| !l.is_empty()).unwrap_or("it gave no answer").chars().take(300).collect()),
        },
    }
}
/// a line of what changed that has a version from before to go back to (rollback in updates.py)
pub fn undoes(x: &Value) -> bool {
    matches!(str_of(x, "kind"), "card" | "cli")
}
/// for the pages: why there is nothing to see
pub fn no_view(v: &Value) -> String {
    match str_of(v, "why") {
        "" => format!("The updater is not there. Its file, {}, belongs in the Vabrik folder.", crate::os::native("updates/updates.py")),
        w => format!("The updater stopped with an error: {}", w),
    }
}
fn built_in(p: &str, id: &str) -> bool {
    let l: &[(&str, &str)] = match p {
        "claude" => &crate::claude::MODELS,
        "gemini" => &crate::gemini::MODELS,
        _ => &crate::codex::MODELS,
    };
    l.iter().any(|m| m.0 == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// the pages say what is really wrong with the updater, not that its file is missing
    #[test]
    fn why_there_is_nothing_to_see() {
        let o = |out: &str, err: &str| seen(Ok(std::process::Output { status: Default::default(), stdout: out.into(), stderr: err.into() }));
        assert_eq!(o("{\"cards\": []}", "a warning"), json!({"cards": []}));
        assert_eq!(no_view(&o("", "Traceback:\n  File \"x\"\nPermissionError: no way in\n\n")), "The updater stopped with an error: PermissionError: no way in");
        assert!(no_view(&o("[1]", "")).contains("it gave no answer"));
        assert!(no_view(&seen(Err(std::io::Error::other("no such program")))).contains("Python does not start: no such program"));
        assert!(no_view(&json!({"missing": true})).contains("belongs in the Vabrik folder"));
        // (what was fetched has no version from before)
        assert!(undoes(&json!({"kind": "card"})) && !undoes(&json!({"kind": "engine"})) && !undoes(&json!({})));
    }
    #[test]
    fn a_metered_connection_is_left_alone_until_the_owner_says_so() {
        let d = std::env::temp_dir().join(format!("od-upd-{}", rand_hex(4)));
        let at = d.to_string_lossy().into_owned();
        let (be, _) = Shared::new(Config::load(&|k| match k {
            "QD_TEST" => Some("1".into()),
            "QD_STATE" | "QD_SESSIONS" | "QD_WORKSPACE" | "QD_CARDS" | "QD_AGENT_DIR" => Some(format!("{at}\\{k}")),
            _ => None,
        }));
        assert_eq!(be.updates_settings()["onMetered"], json!(false));
        assert!(norm_setting("onMetered", &json!("yes")).is_err());
        be.updates_put(&[("onMetered".into(), norm_setting("onMetered", &json!(true)).unwrap())]).unwrap();
        // (updates.py reads the same file)
        assert_eq!((&be.updates_settings()["onMetered"], read_json(&dir(&be.cfg).join("settings.json"))), (&json!(true), Some(json!({"onMetered": true}))));
        let _ = std::fs::remove_dir_all(d);
    }
}
