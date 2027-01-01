// Resumable long runs.
//
//   - The board, the queues, escalations and sub-agent records are saved on every change (projects.rs with_proj). When
//     the app closes or crashes mid-task, a sub-agent's record becomes "interrupted" (resumable) and its board task
//     "blocked"; nothing it wrote is committed (run_sub_inner skips the commit when the app is closing).
//   - On reopen (owner toggle "resume on open", default on) each interrupted work sub-agent with its own worktree starts
//     again from its branch's last commit: the uncommitted, half-written files are saved as a patch under
//     state\resume\<project>\<sub>.patch for the owner to read, the old worktree is removed, and the old branch is marked
//     discarded so it can never be applied. Work that wrote straight into a non-git folder is not restarted: it waits for
//     the owner. Merge-queue items come back queued and the queue is kicked.
//   - Windows sleep: a power notification (PowerRegisterSuspendResumeNotification) pauses the run: no new model swap, no
//     new sub-agent start; on wake, after a settle time, it continues, and sub-agents that failed across the sleep (a cut
//     connection) restart from their branch.
//   - Keep-awake (owner toggle, default off): while a run is active, a keeper thread holds
//     SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) and drops it when the run ends.
//   - Morning summary: when the owner goes away (window unfocused or idle for the set minutes, or the PC sleeps) Vabrik
//     notes where every task stood; when the owner is back it shows what got done, what waits for them and what failed,
//     with links. After a reopen it lists what it restarted and what waits.
use crate::core::Shared;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

#[derive(Default)]
pub struct RunState {
    pub paused: bool,
    pub reason: String,
    pub suspended_at: Option<u64>,
    pub awake_applied: bool,
    pub log: Vec<Value>,
    pub away: Option<Value>,
    pub summary: Option<Value>,
    pub keeper: bool,
    /// tests: count the run as active without real work
    pub force_active: bool,
}
pub struct RunsBox {
    pub st: Mutex<RunState>,
    pub cv: Condvar,
}
impl Default for RunsBox {
    fn default() -> Self {
        RunsBox { st: Mutex::new(RunState::default()), cv: Condvar::new() }
    }
}

/// the live backends that get power events (tests make several; the app has one)
static POWER: Mutex<Vec<Weak<Shared>>> = Mutex::new(Vec::new());
static REGISTERED: Mutex<Option<u32>> = Mutex::new(None);

/// Windows is about to sleep ("suspend") or woke up ("resume")
fn power(ev: &'static str) {
    let list: Vec<Arc<Shared>> = POWER.lock().map(|v| v.iter().filter_map(|w| w.upgrade()).collect()).unwrap_or_default();
    for be in list {
        // whoever says so wants to go on quickly: the work goes to a thread
        std::thread::spawn(move || be.power_event(ev));
    }
}

fn settings_file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("runs.json")
}
pub fn defaults() -> Value {
    json!({"resumeOnOpen": true, "keepAwake": false, "awayMinutes": 20, "pauseOnSleep": true})
}
/// it waits for a paused project to go on (one that works on to the end of its step still counts)
fn held(c: &crate::core::Core, l: &crate::core::Live) -> bool {
    matches!(&l.kind, crate::core::LiveKind::Orch { pid } | crate::core::LiveKind::Disp { pid, .. } if !l.team.is_empty() && c.projects.recs.get(pid).is_some_and(crate::pause::is))
}
fn env_ms(k: &str, d: u64) -> u64 {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

impl Shared {
    pub fn runs_settings(&self) -> Value {
        let mut d = defaults();
        if let Some(f) = crate::store::read_state(&settings_file(&self.cfg), Value::is_object) {
            for k in ["resumeOnOpen", "keepAwake", "pauseOnSleep"] {
                if let Some(b) = f[k].as_bool() {
                    d[k] = json!(b);
                }
            }
            if let Some(m) = f["awayMinutes"].as_u64() {
                d["awayMinutes"] = json!(m.clamp(1, 600));
            }
        }
        d
    }
    pub fn runs_set(&self, key: &str, v: &Value) -> Result<Value, String> {
        let mut s = self.runs_settings();
        match key {
            "resumeOnOpen" | "keepAwake" | "pauseOnSleep" => s[key] = json!(v.as_bool().ok_or(format!("{} is true or false.", key))?),
            "awayMinutes" => s[key] = json!(v.as_u64().ok_or("awayMinutes is a number of minutes.")?.clamp(1, 600)),
            _ => return Err(format!("Unknown long-run setting \"{}\".", key)),
        }
        crate::store::save_state(&settings_file(&self.cfg), &s).map_err(|e| e.to_string())?;
        self.runs_note(json!({"ev": "setting", "key": key, "value": s[key]}));
        self.runs_cv_kick();
        Ok(self.runs_view())
    }
    pub fn runs_view(&self) -> Value {
        // numbered under the lock: the window keeps the newest one, whichever way and order they reach it
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let st = self.runs.st.lock().unwrap_or_else(|e| e.into_inner());
        json!({"t": "runs", "seq": SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst), "settings": self.runs_settings(), "paused": st.paused, "reason": st.reason, "keepAwakeOn": st.awake_applied,
            "away": st.away.as_ref().map(|a| a["at"].clone()), "summary": st.summary, "log": st.log.iter().rev().take(40).cloned().collect::<Vec<_>>()})
    }
    fn runs_note(&self, mut v: Value) {
        v["at"] = json!(now_ms());
        {
            let mut st = self.runs.st.lock().unwrap_or_else(|e| e.into_inner());
            st.log.push(v);
            let n = st.log.len();
            if n > 300 {
                st.log.drain(..n - 300);
            }
        }
        let view = self.runs_view();
        self.emit(view);
    }
    pub fn runs_log(&self) -> Vec<Value> {
        self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).log.clone()
    }
    fn runs_cv_kick(&self) {
        self.runs.cv.notify_all();
    }
    pub fn runs_paused(&self) -> bool {
        self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).paused
    }
    /// block while the run is paused (sleep); false when `stop` says to give up
    pub fn runs_wait_unpaused(&self, stop: &dyn Fn() -> bool) -> bool {
        let mut st = self.runs.st.lock().unwrap_or_else(|e| e.into_inner());
        while st.paused {
            if stop() || self.quitting.load(Ordering::SeqCst) {
                return false;
            }
            st = self.runs.cv.wait_timeout(st, Duration::from_millis(300)).map(|x| x.0).unwrap_or_else(|e| e.into_inner().0);
        }
        true
    }
    pub fn runs_force_active(&self, on: bool) {
        self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).force_active = on;
        self.runs_cv_kick();
    }

    /// work that needs a model or a program right now, in words. Work that only waits for the owner does not count:
    /// it can wait for days, and updates would never get their turn.
    pub fn runs_busy(&self) -> Option<String> {
        if self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).force_active || !self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).queue.is_empty() {
            return Some("work is queued for a model".into());
        }
        let c = self.lock();
        for r in c.projects.recs.values().filter(|r| !crate::pause::is(r)) {
            // a dispatcher keeps the status "working" while it waits for the architect's sign-off, with no model in use:
            // it counts below, by its live session, only while it is answering
            if let Some(s) = r["subs"].as_array().and_then(|a| a.iter().find(|s| str_of(s, "kind") != "dispatch" && matches!(str_of(s, "status"), "queued" | "working"))) {
                return Some(format!("{} is working in {}", str_of(s, "role"), str_of(r, "name")));
            }
        }
        c.lives.values().any(|l| l.streaming && l.kind != crate::core::LiveKind::Plain && !held(&c, l)).then(|| "a project chat is being answered".to_string())
    }

    /// a run is active: sub-agents queued or working, local work waiting for a model, or a project chat streaming
    pub fn runs_active(&self) -> bool {
        if self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).force_active {
            return true;
        }
        if !self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).queue.is_empty() {
            return true;
        }
        let c = self.lock();
        c.lives.values().any(|l| l.streaming && l.kind != crate::core::LiveKind::Plain && !held(&c, l))
            || c.projects.recs.values().filter(|r| !crate::pause::is(r)).any(|r| r["subs"].as_array().map(|a| a.iter().any(|s| matches!(str_of(s, "status"), "queued" | "working" | "waiting"))).unwrap_or(false))
    }

    /// the power notification and the keep-awake keeper (the app calls this once; tests call it on their backend)
    pub fn runs_start(self: &Arc<Self>) {
        {
            let mut st = self.runs.st.lock().unwrap_or_else(|e| e.into_inner());
            if st.keeper {
                return;
            }
            st.keeper = true;
        }
        if let Ok(mut v) = POWER.lock() {
            v.retain(|w| w.strong_count() > 0);
            v.push(Arc::downgrade(self));
        }
        {
            let mut reg = REGISTERED.lock().unwrap_or_else(|e| e.into_inner());
            if reg.is_none() {
                *reg = Some(crate::os::on_power(power));
            }
            let rc = reg.unwrap_or(1);
            drop(reg);
            self.runs_note(json!({"ev": "power-notify", "registered": rc == 0, "code": rc}));
        }
        let me = Arc::downgrade(self);
        let tick = env_ms("QD_KEEPAWAKE_TICK_MS", 2000).clamp(50, 60000);
        std::thread::spawn(move || {
            // (on Windows this holds for the thread that called it: this thread keeps it, and clears it on the way out)
            let mut applied = false;
            loop {
                let Some(be) = me.upgrade() else { break };
                if be.quitting.load(Ordering::SeqCst) {
                    if applied {
                        let prev = crate::os::keep_awake(false);
                        be.runs_note(json!({"ev": "keep-awake", "on": false, "prev": prev, "why": "closing"}));
                    }
                    break;
                }
                let want = be.runs_settings()["keepAwake"] == json!(true) && be.runs_active() && !be.runs_paused();
                if want != applied {
                    let prev = crate::os::keep_awake(want);
                    applied = want;
                    be.runs.st.lock().unwrap_or_else(|e| e.into_inner()).awake_applied = want;
                    be.runs_note(json!({"ev": "keep-awake", "on": want, "prev": prev}));
                }
                let st = be.runs.st.lock().unwrap_or_else(|e| e.into_inner());
                let cv = &be.runs.cv;
                let _ = cv.wait_timeout(st, Duration::from_millis(tick));
            }
        });
    }

    /// Windows is going to sleep ("suspend") or woke up ("resume") (also called by the tests: a simulated sleep)
    pub fn power_event(self: &Arc<Self>, ev: &str) {
        match ev {
            "suspend" => {
                let on = self.runs_settings()["pauseOnSleep"] != json!(false);
                {
                    let mut st = self.runs.st.lock().unwrap_or_else(|e| e.into_inner());
                    st.suspended_at = Some(now_ms());
                    if on {
                        st.paused = true;
                        st.reason = crate::os::says("Windows went to sleep: the run is paused", "the PC went to sleep: the run is paused").into();
                    }
                }
                self.runs_presence(false);
                self.runs_note(json!({"ev": "suspend", "paused": on}));
                self.emit_sched();
            }
            "resume" => {
                self.runs_note(json!({"ev": "resume"}));
                let me = self.clone();
                std::thread::spawn(move || {
                    // the network and the GPU driver come back first
                    std::thread::sleep(Duration::from_millis(env_ms("QD_RESUME_SETTLE_MS", 8000)));
                    let since = {
                        let mut st = me.runs.st.lock().unwrap_or_else(|e| e.into_inner());
                        st.paused = false;
                        st.reason.clear();
                        st.suspended_at.take()
                    };
                    me.runs_cv_kick();
                    me.sched.cv.notify_all();
                    me.runs_note(json!({"ev": "continue"}));
                    // sub-agents whose turn failed across the sleep (a cut connection) start again from their branch
                    if let Some(t0) = since {
                        let failed: Vec<(String, Value)> = {
                            let c = me.lock();
                            c.projects
                                .recs
                                .iter()
                                .flat_map(|(pid, r)| r["subs"].as_array().cloned().unwrap_or_default().into_iter().map(move |s| (pid.clone(), s)))
                                .filter(|(_, s)| s["status"] == json!("failed") && s["ended"].as_u64().map(|e| e >= t0).unwrap_or(false) && s["resumedAs"].is_null())
                                .collect()
                        };
                        for (pid, s) in failed {
                            let r = me.runs_restart_sub(&pid, &s, crate::os::says("it failed while Windows slept", "it failed while the PC slept"));
                            me.runs_note(json!({"ev": "restart-after-sleep", "pid": pid, "sub": s["id"], "result": r}));
                        }
                    }
                    me.emit_sched();
                });
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- away and the morning summary
    fn runs_snapshot(&self) -> Value {
        let c = self.lock();
        let mut tasks = serde_json::Map::new();
        for (pid, r) in &c.projects.recs {
            let mut m = serde_json::Map::new();
            for t in r["board"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                m.insert(str_of(t, "id").to_string(), t["status"].clone());
            }
            tasks.insert(pid.clone(), Value::Object(m));
        }
        let pending: usize = c.lives.values().map(|l| l.pending.len()).sum();
        json!({"at": now_ms(), "tasks": tasks, "pending": pending})
    }
    /// the window lost or regained the owner (focus or idle, from the UI; sleep counts as away)
    pub fn runs_presence(self: &Arc<Self>, present: bool) {
        let away = self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).away.clone();
        match (present, away) {
            (false, None) => {
                let snap = self.runs_snapshot();
                self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).away = Some(snap);
                self.runs_note(json!({"ev": "away"}));
            }
            (true, Some(snap)) => {
                self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).away = None;
                let s = self.runs_summary(&snap, "While you were away");
                let any = ["done", "waiting", "failed", "resumed"].iter().any(|k| s[*k].as_array().map(|a| !a.is_empty()).unwrap_or(false));
                self.runs_note(json!({"ev": "back", "changes": any}));
                if any {
                    self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).summary = Some(s.clone());
                    self.emit(json!({"t": "morning", "summary": s}));
                }
            }
            _ => {}
        }
    }
    /// what changed since a snapshot: done, waiting for the owner, failed, restarted
    pub fn runs_summary(&self, snap: &Value, title: &str) -> Value {
        let t0 = snap["at"].as_u64().unwrap_or(0);
        let (mut done, mut waiting, mut failed) = (vec![], vec![], vec![]);
        {
            let c = self.lock();
            for (pid, r) in &c.projects.recs {
                let pname = str_of(r, "name");
                for t in r["board"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                    let tid = str_of(t, "id");
                    let before = snap["tasks"][pid.as_str()][tid].as_str().unwrap_or("");
                    let now = str_of(t, "status");
                    if before == now {
                        continue;
                    }
                    let item = json!({"pid": pid, "project": pname, "task": tid, "title": t["title"], "status": now, "was": before});
                    match now {
                        "done" => done.push(item),
                        "review" | "blocked" => waiting.push(item),
                        "failed" | "refused" => failed.push(item),
                        _ => {}
                    }
                }
                for e in r["escalations"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                    if e["answer"].is_null() && !crate::checkin::is(e) && e["at"].as_u64().map(|a| a >= t0).unwrap_or(false) {
                        waiting.push(json!({"pid": pid, "project": pname, "escalation": e["id"], "title": one_line(str_of(e, "text"), 120), "status": "escalation"}));
                    }
                }
            }
            for l in c.lives.values() {
                for (_, p) in &l.pending {
                    waiting.push(json!({"sid": l.id, "title": format!("an approval card: {}", str_of(p, "tool")), "status": "approval"}));
                }
            }
        }
        let resumed: Vec<Value> = self.runs_log().into_iter().filter(|e| e["at"].as_u64().map(|a| a >= t0).unwrap_or(false) && matches!(str_of(e, "ev"), "restart" | "restart-after-sleep")).collect();
        json!({"title": title, "from": t0, "to": now_ms(), "done": done, "waiting": waiting, "failed": failed, "resumed": resumed})
    }
    pub fn runs_dismiss_summary(&self) -> Result<Value, String> {
        self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).summary = None;
        Ok(self.runs_view())
    }

    // ---------------------------------------------------------------- resume
    /// start one interrupted (or sleep-failed) sub-agent again from its branch's last commit; half-written files are kept
    /// as a patch, never applied
    pub(crate) fn runs_restart_sub(self: &Arc<Self>, pid: &str, s: &Value, why: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        let sub = str_of(s, "id").to_string();
        if !matches!(str_of(s, "kind"), "delegate" | "fan_out" | "ask") {
            return Err(format!("a {} sub-agent is not restarted on its own", str_of(s, "kind")));
        }
        if s["sending"] == json!(true) && s["cloudRun"].as_str().is_none_or(str::is_empty) {
            return Err("it was on its way to the cloud and may have begun there: look on claude.ai before you hand it out again".into());
        }
        // (of two makers only the role's own model goes on by itself: twomakers.rs)
        if s["lost"].is_object() {
            return Err("another model's work on the same piece was taken".into());
        }
        let role = rec["roster"].as_array().and_then(|a| a.iter().find(|r| str_of(r, "name") == str_of(s, "role"))).cloned().ok_or_else(|| format!("the role \"{}\" is no longer on the roster", str_of(s, "role")))?;
        // (one that took over what another model declined goes on with its own: passon.rs)
        let role = if s["stepped"].is_object() { json!({"model": s["model"], "thinking": s["thinking"]}) } else { json!({}) }.as_object().into_iter().flatten().fold(role, |mut r, (k, v)| { r[k] = v.clone(); r });
        let role = if s["passedFrom"].as_array().is_some_and(|l| !l.is_empty()) { json!({"model": s["model"]}).as_object().into_iter().flatten().fold(role, |mut r, (k, v)| { r[k] = v.clone(); r }) } else { role };
        // (a part of a big round stays one: as many at once, and the same stop)
        let role = match s["big"]["many"].as_u64() {
            Some(n) => [("big", json!(true)), ("maxCopies", json!(n)), ("stopAt", s["big"]["stop"].clone())].into_iter().fold(role, |mut r, (k, v)| { r[k] = v; r }),
            None => role,
        };
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let writer = str_of(s, "permission") != "read";
        let mut base = None;
        let mut from = None;
        let mut patch = Value::Null;
        if s["worktree"].is_object() {
            let wt = PathBuf::from(str_of(&s["worktree"], "path"));
            let branch = str_of(&s["worktree"], "branch").to_string();
            if wt.is_dir() {
                let g = |a: &[&str]| crate::chain::git(&self.cfg, a, &wt);
                // (its copy goes only when what is not on its branch is kept: saved.rs)
                if !g(&["status", "--porcelain"]).is_ok_and(|o| o.is_empty()) {
                    let pf = self.cfg.state_dir.join("resume").join(pid).join(format!("{}.patch", sub));
                    let kept = crate::saved::take(&self.cfg, &wt, str_of(&s["worktree"], "base"), false).and_then(|_| crate::saved::patch(&self.cfg, &["--cached", "HEAD"], &wt, &pf));
                    match kept {
                        Ok(true) => patch = json!(pf.to_string_lossy()),
                        Ok(false) => { let _ = std::fs::remove_file(&pf); }
                        Err(e) => return Err(format!("what it had written could not be put aside ({}), so its copy stays as it is: {}", one_line(&e, 200), wt.display())),
                    }
                }
                let _ = crate::chain::git(&self.cfg, &["worktree", "remove", "--force", &wt.to_string_lossy()], &folder);
            }
            let _ = crate::chain::git(&self.cfg, &["worktree", "prune"], &folder);
            let tip = crate::chain::git(&self.cfg, &["rev-parse", "--verify", &format!("{}^{{commit}}", branch)], &folder).map(|o| String::from_utf8_lossy(&o).trim().to_string()).ok();
            let first = s["worktree"]["base"].as_str().map(String::from);
            // (what it had written to its branch before is still to be looked at as one change with the rest: it goes on from there, and its change is counted from where it began)
            (from, base) = if tip.is_some() && first.is_some() && tip != first { (tip, first) } else { (None, tip.or(first)) };
            // stopped in the middle by a pause: all it wrote stands in that commit, and is still to be looked at as one change
            if let Some(f) = s["rested"].as_str().filter(|f| *f != "folder") {
                (from, base) = (Some(f.to_string()), s["worktree"]["base"].as_str().map(String::from));
            }
            // (the next try of a rejected piece begins with that piece's files again: judged.rs)
            if s["after"].is_string() && from.is_none() {
                base = None;
            }
        } else if writer && s["inCloud"] != json!(true) && s["started"].is_number() && s["rested"].is_null() {
            return Err("it wrote straight into the project folder (no git worktree): check the folder before you start it again".into());
        }
        let contract = crate::board::contract_for(&rec, str_of(&role, "name")).cloned();
        let tid = s["board"].as_str().map(String::from);
        let done = tid.as_deref().and_then(|t| rec["board"].as_array().and_then(|a| a.iter().find(|x| x["id"] == json!(t)).map(|x| str_of(x, "done").to_string()))).unwrap_or_default();
        let files: Vec<String> = s["files"].as_array().map(|a| a.iter().map(js_string).collect()).unwrap_or_default();
        let spec = crate::projects::SubSpec {
            pid: pid.into(),
            parent: str_of(s, "parent").into(),
            role,
            task: str_of(s, "task").into(),
            files,
            kind: str_of(s, "kind").into(),
            call: str_of(s, "call").into(),
            via: s["via"].as_str().map(String::from),
            step: s["step"].as_u64(),
            board: tid,
            done,
            contract,
            sess_dir: None,
            base: base.clone(),
            from,
            folder: None,
            fresh: s["fresh"] == json!(true),
            stops: self.stops_of(str_of(s, "parent")),
            passed: s["passedFrom"].as_array().cloned().unwrap_or_default(),
            // (what was sent goes on there: only the waiting begins again)
            cloud: (s["inCloud"] == json!(true)).then(|| str_of(s, "cloudRun").to_string()),
            after: s["after"].as_str().map(String::from),
            look: None,
            of: None,
            stepped: s["stepped"].clone(),
            pair: Value::Null,
        };
        // (a judge gets a new copy of what it was asked about: judged.rs)
        let spec = crate::projects::SubSpec { look: if writer { None } else { self.look_for(pid, &spec.role, &spec.task) }, ..spec };
        // the old record: never resumable again, its branch can never be applied
        let at = now_ms();
        let (p2, w2) = (patch.clone(), why.to_string());
        self.sub_update(pid, &sub, |x| {
            x["resumable"] = json!(false);
            x["resumedAt"] = json!(at);
            x["resume"] = json!({"why": w2, "patch": p2, "base": base, "at": at});
            if x["worktree"].is_object() {
                x["worktree"]["discarded"] = json!(true);
            }
        });
        let me = self.clone();
        let (pid2, sub2) = (pid.to_string(), sub.clone());
        // (its architect hears of it: abreast.rs)
        let job = self.team_again(&spec);
        std::thread::spawn(move || {
            let fin = me.run_sub(spec.clone());
            me.sub_update(&pid2, &sub2, |x| x["resumedAs"] = fin["id"].clone());
            let _ = me.holdout_after_work("orchestrator", &pid2, &fin);
            let mut said = me.take_in(&spec, &fin);
            // (a review counts here as it does where its answer is waited for)
            if let Some(v) = crate::notes::verdict_of(str_of(&fin, "report")).filter(|_| fin["status"] == json!("done") && (fin["kind"] == json!("ask") || fin["permission"] == json!("read"))) {
                me.board_verdict(&pid2, &fin, v);
            }
            said.push_str(&me.link_reviews_v(&pid2, &fin).0.iter().map(|l| format!("{}\n", l)).collect::<String>());
            me.team_again_over(&spec, job, str_of(&fin, "id"), &said);
            me.emit_projects();
        });
        self.runs_note(json!({"ev": "restart", "pid": pid, "sub": sub, "why": why, "patch": patch}));
        Ok(json!({"sub": sub, "patch": patch}))
    }

    /// on reopen: interrupted work starts again (owner toggle), the merge queues continue; returns the summary shown to the
    /// owner ("Since Vabrik was closed")
    pub fn runs_resume_on_open(self: &Arc<Self>) -> Value {
        let on = self.runs_settings()["resumeOnOpen"] != json!(false);
        let t0 = now_ms();
        self.team_left();
        self.two_left();
        let items: Vec<(String, Value)> = {
            let c = self.lock();
            c.projects.recs.iter().flat_map(|(pid, r)| r["subs"].as_array().cloned().unwrap_or_default().into_iter().filter(|s| s["resumable"] == json!(true)).map(move |s| (pid.clone(), s))).collect()
        };
        let mut waiting = vec![];
        let mut restarted = 0;
        for (pid, s) in &items {
            let pname = self.lock().projects.recs.get(pid).map(|r| str_of(r, "name").to_string()).unwrap_or_default();
            let res = if on { self.runs_restart_sub(pid, s, "the app was closed while it ran") } else { Err("resume on open is off".into()) };
            match res {
                Ok(_) => restarted += 1,
                Err(e) => {
                    self.sub_update(pid, str_of(s, "id"), |x| x["resumable"] = json!(false));
                    waiting.push(json!({"pid": pid, "project": pname, "sub": s["id"], "task": s["board"], "title": format!("{} ({}): {}", str_of(s, "role"), one_line(str_of(s, "task"), 80), e), "status": "interrupted"}));
                }
            }
        }
        // (finished work starts no model: it goes on also where the switch is off)
        let pids: Vec<String> = self.lock().projects.recs.keys().cloned().collect();
        for p in pids {
            self.mq_kick(&p);
            self.pulls_next(&p);
        }
        if on {
            self.judge_again();
        }
        self.copies_at_start();
        self.runs_note(json!({"ev": "reopen", "resumeOnOpen": on, "restarted": restarted, "waiting": waiting.len()}));
        let mut s = self.runs_summary(&json!({"at": t0, "tasks": {}}), "Since Vabrik was closed");
        s["done"] = json!([]);
        s["failed"] = json!([]);
        s["waiting"] = json!(waiting);
        if restarted + s["waiting"].as_array().map(|a| a.len()).unwrap_or(0) > 0 {
            self.runs.st.lock().unwrap_or_else(|e| e.into_inner()).summary = Some(s.clone());
            self.emit(json!({"t": "morning", "summary": s}));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// It had one part on its branch and was at the next when the app closed: it goes on after the first, both are counted as its change, and what
    /// was not on the branch is kept
    #[test]
    fn started_again_nothing_of_it_is_lost() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("again");
        let be = team(cfg, &repo);
        let at = worker(&be, &repo, "sub-1", &[("first.txt", "1\n")]);
        let tip = String::from_utf8_lossy(&crate::chain::git(&be.cfg, &["rev-parse", "od/sub-1"], &repo).unwrap()).trim().to_string();
        std::fs::write(at.join("second.txt"), "2\n").unwrap();
        be.with_proj(pid(), |r| { r["roster"] = json!([{"name": "coder", "model": {"provider": "local", "id": "gone"}, "permission": "run", "maxCopies": 1, "thinking": "off"}]); Ok(()) }).unwrap();
        be.sub_update(pid(), "sub-1", |s| (s["status"], s["resumable"]) = (json!("interrupted"), json!(true)));
        let s = be.find_sub("sub-1").unwrap().1;
        be.runs_restart_sub(pid(), &s, "test").unwrap();
        let old = be.find_sub("sub-1").unwrap().1;
        assert_eq!(old["resume"]["base"], s["worktree"]["base"]);
        assert!(std::fs::read_to_string(str_of(&old["resume"], "patch")).unwrap().contains("second.txt"));
        // (its model is gone, so the new one fails; its copy began at what was done all the same)
        assert!(until(|| be.find_sub("sub-1").unwrap().1["resumedAs"].is_string()));
        let new = be.find_sub(str_of(&be.find_sub("sub-1").unwrap().1, "resumedAs")).unwrap().1;
        if new["worktree"].is_object() {
            assert_eq!(new["worktree"]["base"], s["worktree"]["base"]);
            assert!(crate::chain::git(&be.cfg, &["merge-base", "--is-ancestor", &tip, str_of(&new["worktree"], "branch")], &repo).is_ok());
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    /// what could not be put aside stays where it is
    #[test]
    #[cfg(windows)]
    fn a_copy_with_a_file_that_cannot_be_read_stays() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("stays");
        let be = team(cfg, &repo);
        let at = worker(&be, &repo, "sub-1", &[("first.txt", "1\n")]);
        std::fs::write(at.join("held.txt"), "2\n").unwrap();
        let hold = std::os::windows::fs::OpenOptionsExt::share_mode(std::fs::OpenOptions::new().read(true), 0).open(at.join("held.txt")).unwrap();
        be.with_proj(pid(), |r| { r["roster"] = json!([{"name": "coder", "model": {"provider": "local", "id": "gone"}, "permission": "run"}]); Ok(()) }).unwrap();
        be.sub_update(pid(), "sub-1", |s| (s["status"], s["resumable"]) = (json!("interrupted"), json!(true)));
        let e = be.runs_restart_sub(pid(), &be.find_sub("sub-1").unwrap().1, "test").unwrap_err();
        assert!(e.contains("held.txt") && at.join("held.txt").is_file(), "{}", e);
        drop(hold);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// it was on its way to the cloud: it is not sent a second time
    #[test]
    fn what_may_have_begun_there_is_not_sent_again() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("sending");
        let be = team(cfg, &repo);
        let s = json!({"id": "sub-1", "kind": "delegate", "role": "coder", "inCloud": true, "sending": true, "status": "interrupted"});
        assert!(be.runs_restart_sub(pid(), &s, "test").unwrap_err().contains("claude.ai"));
        let _ = std::fs::remove_dir_all(&d);
    }
    /// a chat that is deleted takes its workers with it, whoever waits for them
    #[test]
    fn a_deleted_chat_leaves_no_worker_behind() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("deleted");
        let be = team(cfg, &repo);
        worker(&be, &repo, "sub-1", &[]);
        be.with_proj(pid(), |r| { (r["sessions"], r["subs"][0]["status"]) = (json!(["chat-1", "chat-2"]), json!("queued")); Ok(()) }).unwrap();
        let stop = |c: &str| json!({"id": format!("e-{}", c), "kind": crate::halts::STOPPED, "sid": c, "text": "Work stopped early", "answer": null});
        be.with_proj(pid(), |r| { r["escalations"] = json!([stop("chat-1"), stop("chat-2")]); Ok(()) }).unwrap();
        be.session_delete("chat-1", true).unwrap();
        // (what stood there about it could be answered by nobody)
        assert!(rec(&be)["escalations"][0]["answer"].is_object() && rec(&be)["escalations"][1]["answer"].is_null());
        assert!(be.lock().projects.cancel.contains("sub-1") && rec(&be)["sessions"] == json!(["chat-2"]));
        let _ = std::fs::remove_dir_all(&d);
    }
}
