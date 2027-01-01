// Local model scheduler: the card holds one local model at a time. Work that needs a model card asks for a lease on it;
// leases on the running card are shared (roles on the same model share one server), leases on another card queue in
// arrival order, and when the running card has no leases left the head of the queue swaps the model: stop the running
// server, wait until its process is gone, start the next card, wait until it answers. Two servers never run at once
// because the model slot (core::Model) is single and a start only happens after the old process has exited.
// Lock order: the core lock may be held while the scheduler lock is taken (a lease dropped with a Live), never the reverse.
//
// Fewer swaps: queued local work is batched by model. A request for the model that is running and ready
// is granted even when requests for another model are older, as long as the oldest of those has waited less than the
// batch limit (QD_BATCH_MAX_WAIT_MS, default 5 min) and fewer than QD_BATCH_MAX (16) grants went past it; then the queue
// is first come, first served again and the oldest request swaps the model. So A, B, A, B runs A, A, then B, B: one swap.
// While a model runs, the next queued model's GGUF files are read once in the background so the OS keeps them in its file
// cache (only when the free RAM after the read stays above QD_PREWARM_RESERVE_MB, default 8 GB): the swap then loads from
// RAM. A card with "device": "cpu" is a CPU-only model: it gets its own server, started once and kept, outside the GPU
// slot and the queue, so it never needs a swap (none is configured until the owner adds one).
use crate::core::Shared;
use crate::util::now_ms;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::Duration;

#[derive(Default)]
pub struct Sched {
    next: u64,
    pub queue: VecDeque<(u64, String, String)>, // ticket, card, who
    pub leases: HashMap<String, usize>,
    pub swapping: Option<String>,
    pub log: Vec<Value>,
    /// when each ticket queued (batching)
    pub queued_at: HashMap<u64, u64>,
    /// grants that went past an older request for another model since the last swap
    pub batched: usize,
    /// cards whose files were read into the file cache, and when
    pub prewarmed: HashMap<String, u64>,
    /// CPU-only model servers: card -> (pid, port)
    pub cpu: HashMap<String, (u32, u64)>,
}

/// a limit for a wait that looks every moment. Only time in which this PC was awake counts: a longer gap between two looks was sleep
struct Awake {
    last: u64,
    left: u64,
}
impl Awake {
    fn new(ms: u64) -> Awake {
        Awake { last: now_ms(), left: ms }
    }
    fn over(&mut self, now: u64) -> bool {
        self.left = self.left.saturating_sub(now.saturating_sub(self.last).min(5000));
        self.last = now;
        self.left == 0
    }
}

/// may a request for the running model go before older requests for other models? (pure: unit-tested)
pub fn batch_ok(older_other_waited_ms: Option<u64>, batched: usize, max_n: usize, max_wait_ms: u64) -> bool {
    match older_other_waited_ms {
        None => true,
        Some(w) => max_n > 0 && batched < max_n && w < max_wait_ms,
    }
}

/// the order a queue is served in, starting with `running` loaded: (cards in service order, number of swaps). Used by the
/// tests to show what batching changes.
pub fn simulate(running: &str, queue: &[&str], batching: bool) -> (Vec<String>, usize) {
    let mut q: Vec<String> = queue.iter().map(|s| s.to_string()).collect();
    let mut cur = running.to_string();
    let mut order = vec![];
    let mut swaps = 0;
    while !q.is_empty() {
        let pick = if batching { q.iter().position(|c| *c == cur) } else if q[0] == cur { Some(0) } else { None };
        match pick {
            Some(i) => order.push(q.remove(i)),
            None => {
                cur = q[0].clone();
                swaps += 1;
            }
        }
    }
    (order, swaps)
}

fn env_u64(k: &str, d: u64) -> u64 {
    std::env::var(k).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(d)
}
fn batching_on() -> bool {
    std::env::var("QD_BATCH").map(|v| v != "0").unwrap_or(true)
}

pub use crate::os::{free_ram, used_ram};

/// the model files of a card: the GGUF, a draft model, a projector
pub fn card_files(llm: &std::path::Path, card: &Value) -> Vec<std::path::PathBuf> {
    let sv = &card["server"];
    let mut v = vec![];
    if let Some(m) = sv["model"].as_str().filter(|s| !s.is_empty()) {
        v.push(std::path::PathBuf::from(crate::util::abs_in(llm, m)));
    }
    if crate::pictures::draws(card) {
        v = crate::pictures::files(card).iter().map(|p| std::path::PathBuf::from(crate::util::abs_in(llm, p))).collect();
    }
    let args: Vec<String> = sv["args"].as_array().map(|a| a.iter().map(crate::util::js_string).collect()).unwrap_or_default();
    for w in args.windows(2) {
        if matches!(w[0].as_str(), "--spec-draft-model" | "-md" | "--model-draft" | "--mmproj" | "-mm") {
            v.push(std::path::PathBuf::from(crate::util::abs_in(llm, &w[1])));
        }
    }
    // a split GGUF ("...-00001-of-00003.gguf"): llama-server loads every shard, so every shard is read
    let mut all = vec![];
    for p in v {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let shards = name.strip_suffix(".gguf").and_then(|s| {
            let (head, of) = s.rsplit_once("-of-")?;
            let (stem, idx) = head.rsplit_once('-')?;
            let n: usize = of.parse().ok()?;
            (idx.len() == of.len() && idx.parse::<usize>().is_ok() && n > 1 && n < 1000).then(|| (stem.to_string(), of.len(), n))
        });
        match shards {
            Some((stem, w, n)) => {
                for i in 1..=n {
                    all.push(p.with_file_name(format!("{}-{:0w$}-of-{:0w$}.gguf", stem, i, n, w = w)));
                }
            }
            None => all.push(p),
        }
    }
    all.retain(|p| p.is_file());
    all
}

/// read files once (8 MB at a time) so the OS keeps them in its file cache; (bytes, ms)
pub fn read_through(files: &[std::path::PathBuf]) -> (u64, u64) {
    use std::io::Read;
    let t0 = now_ms();
    let mut total = 0u64;
    let mut buf = vec![0u8; 8 << 20];
    for f in files {
        if let Ok(mut h) = std::fs::File::open(f) {
            while let Ok(n) = h.read(&mut buf) {
                if n == 0 {
                    break;
                }
                total += n as u64;
            }
        }
    }
    (total, now_ms().saturating_sub(t0))
}

pub struct SchedBox {
    pub m: Mutex<Sched>,
    pub cv: Condvar,
}
impl Default for SchedBox {
    fn default() -> Self {
        SchedBox { m: Mutex::new(Sched::default()), cv: Condvar::new() }
    }
}

/// a hold on a model card; dropping it releases the hold
pub struct Lease {
    be: Weak<Shared>,
    pub card: String,
    pub who: String,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(be) = self.be.upgrade() {
            let mut s = be.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(n) = s.leases.get_mut(&self.card) {
                *n = n.saturating_sub(1);
            }
            s.log.push(json!({"ev": "release", "card": self.card, "who": self.who, "t": now_ms()}));
            trim(&mut s.log);
            be.sched.cv.notify_all();
            drop(s);
            be.emit_sched();
        }
    }
}

fn trim(log: &mut Vec<Value>) {
    if log.len() > 400 {
        log.drain(..100);
    }
}

const RUNNING: [&str; 3] = ["starting", "loading", "ready"];

impl Shared {
    /// is somebody working with one of these models, or waiting for it?
    pub(crate) fn sched_holds(&self, cards: &[String]) -> bool {
        let s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
        cards.iter().any(|i| s.leases.get(i).is_some_and(|n| *n > 0) || s.queue.iter().any(|q| q.1 == *i))
    }
    pub fn sched_view(&self) -> Value {
        let s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
        let queue: Vec<Value> = s.queue.iter().map(|(_, c, w)| json!({"card": c, "who": w})).collect();
        let leases: Vec<Value> = s.leases.iter().filter(|(_, n)| **n > 0).map(|(c, n)| json!({"card": c, "n": n})).collect();
        json!({"t": "sched", "queue": queue, "leases": leases, "swapping": s.swapping})
    }
    pub fn sched_log(&self) -> Vec<Value> {
        self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).log.clone()
    }
    pub(crate) fn emit_sched(&self) {
        let v = self.sched_view();
        self.emit(v);
    }

    /// wait until `card` is the running model and hold it; the queue is first come, first served across cards
    pub fn sched_acquire(self: &Arc<Self>, card: &str, who: &str) -> Result<Lease, String> {
        self.sched_wait(card, who, &|| false)
    }
    /// ... until `stop` says that nobody wants it any more: then it leaves the queue, and its model is not loaded for nothing
    pub(crate) fn sched_wait(self: &Arc<Self>, card: &str, who: &str, stop: &dyn Fn() -> bool) -> Result<Lease, String> {
        // a cloud model holds no local model server: nothing to schedule. Nor does the tutorial's own (practice.rs), which
        // answers beside whatever the person has loaded
        if crate::claude::is_cloud_card(card) || card == crate::practice::CARD {
            return Ok(Lease { be: Weak::new(), card: card.into(), who: who.into() });
        }
        // a CPU-only model: its own server, no queue, never a swap
        if self.card_is_cpu(card) {
            return self.cpu_acquire(card, who);
        }
        let ticket = {
            let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            s.next += 1;
            let t = s.next;
            s.queued_at.insert(t, now_ms());
            s.queue.push_back((t, card.to_string(), who.to_string()));
            s.log.push(json!({"ev": "queue", "card": card, "who": who, "t": now_ms()}));
            t
        };
        self.emit_sched();
        let mut limit = Awake::new(self.cfg.sched_timeout_ms);
        let remove = |me: &Arc<Self>| {
            let mut s = me.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            s.queue.retain(|q| q.0 != ticket);
            s.queued_at.remove(&ticket);
            me.sched.cv.notify_all();
        };
        loop {
            if self.quitting.load(Ordering::SeqCst) {
                remove(self);
                return Err("Vabrik is closing.".into());
            }
            if stop() {
                remove(self);
                self.emit_sched();
                return Err(crate::core::STOPPED.into());
            }
            // model state first (core lock), then the scheduler lock: never the other way round
            let (cur, phase, plain_busy) = {
                let c = self.lock();
                // (a chat that chose its model holds the card itself, and one with a maker's model needs none: chats.rs. One that waits
                // for its subagents has given the card up for them, until it has it back: projects.rs odtool_request)
                let busy = c.lives.values().any(|l| l.streaming && l.kind == crate::core::LiveKind::Plain && l.lease.is_none() && l.team.is_empty() && !l.card_id.as_deref().is_some_and(crate::claude::is_cloud_card));
                (c.model.card_id.clone(), c.model.phase.clone(), busy)
            };
            let running = RUNNING.contains(&phase.as_str());
            // a paused run (Windows asleep, runs.rs) grants and swaps nothing until it continues
            let paused = self.runs_paused();
            let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            let ahead_other = s.queue.iter().take_while(|q| q.0 != ticket).any(|q| q.1 != card);
            let oldest_other = s.queue.iter().take_while(|q| q.0 != ticket).filter(|q| q.1 != card).filter_map(|q| s.queued_at.get(&q.0)).min().map(|t| now_ms().saturating_sub(*t));
            let batch = batching_on() && ahead_other && batch_ok(oldest_other, s.batched, env_u64("QD_BATCH_MAX", 16) as usize, env_u64("QD_BATCH_MAX_WAIT_MS", 300_000));
            if !paused && cur.as_deref() == Some(card) && phase == "ready" && (!ahead_other || batch) && s.swapping.is_none() {
                s.queue.retain(|q| q.0 != ticket);
                s.queued_at.remove(&ticket);
                if batch {
                    s.batched += 1;
                }
                *s.leases.entry(card.to_string()).or_insert(0) += 1;
                s.log.push(json!({"ev": "grant", "card": card, "who": who, "t": now_ms(), "batched": batch}));
                // the next model in the queue: its files into the OS file cache while this one works
                let next = s.queue.iter().map(|q| q.1.clone()).find(|c| c != card && !crate::claude::is_cloud_card(c));
                trim(&mut s.log);
                self.sched.cv.notify_all();
                drop(s);
                if let Some(n) = next {
                    self.sched_prewarm(&n);
                }
                self.emit_sched();
                return Ok(Lease { be: Arc::downgrade(self), card: card.into(), who: who.into() });
            }
            // (a model on the processor keeps nobody from the graphics card)
            let held: usize = s.leases.iter().filter(|(c, _)| !s.cpu.contains_key(*c)).map(|(_, n)| n).sum();
            let head = s.queue.front().map(|q| q.0 == ticket).unwrap_or(false);
            let needs_swap = cur.as_deref() != Some(card) || !running;
            if !paused && head && s.swapping.is_none() && held == 0 && !plain_busy && needs_swap {
                s.swapping = Some(card.to_string());
                s.batched = 0;
                // the run timeline: the swap is drawn on the "model server" lane of every project waiting in the queue
                let whos: Vec<String> = s.queue.iter().map(|q| q.2.clone()).collect();
                drop(s);
                self.emit_sched();
                let from = cur.clone().filter(|_| running);
                let sw_id = format!("swap:{}:{}", card, now_ms());
                let sw_t0 = now_ms();
                self.tl_swap(&whos, "b", &sw_id, from.as_deref(), card, None, None);
                let r = self.sched_swap(card);
                self.tl_swap(&whos, "e", &sw_id, from.as_deref(), card, Some(now_ms().saturating_sub(sw_t0)), r.as_ref().err().map(|e| e.as_str()));
                let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
                s.swapping = None;
                if let Err(e) = &r {
                    s.log.push(json!({"ev": "swap_failed", "card": card, "error": e, "t": now_ms()}));
                    s.queue.retain(|q| q.0 != ticket);
                    s.queued_at.remove(&ticket);
                }
                self.sched.cv.notify_all();
                drop(s);
                self.emit_sched();
                r?;
                continue;
            }
            // (as long as another model works or loads, or all runs rest, waiting is right, however long that takes. The limit is for a card that nobody has
            // and that does not come all the same)
            if paused || held > 0 || plain_busy || s.swapping.is_some() {
                limit = Awake::new(self.cfg.sched_timeout_ms);
            }
            if limit.over(now_ms()) {
                drop(s);
                remove(self);
                self.emit_sched();
                return Err(format!("Timed out waiting for the model card \"{}\" (another model is busy).", card));
            }
            let _ = self.sched.cv.wait_timeout(s, Duration::from_millis(200));
        }
    }

    /// stop the running server (if any) and wait for its process to end, then start `card` and wait until it is ready
    fn sched_swap(self: &Arc<Self>, card: &str) -> Result<(), String> {
        let (running, prev) = {
            let c = self.lock();
            (c.running() || c.model.pid.is_some(), c.model.card_id.clone())
        };
        if running {
            let pid = self.lock().model.pid;
            self.stop_model();
            let end = now_ms() + 60_000;
            loop {
                let gone = {
                    let c = self.lock();
                    c.model.pid.is_none() && !c.running()
                };
                if gone {
                    break;
                }
                if now_ms() > end {
                    return Err("The running model server did not stop within 60 s; not starting another one.".into());
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            s.log.push(json!({"ev": "stopped", "card": prev, "pid": pid, "t": now_ms()}));
        }
        self.start_model(card)?;
        let pid = self.lock().model.pid;
        {
            let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            s.log.push(json!({"ev": "start", "card": card, "pid": pid, "t": now_ms()}));
        }
        let mut limit = Awake::new(self.cfg.sched_timeout_ms);
        loop {
            let (phase, cid) = {
                let c = self.lock();
                (c.model.phase.clone(), c.model.card_id.clone())
            };
            if cid.as_deref() != Some(card) {
                return Err(format!("The model card changed while \"{}\" was starting.", card));
            }
            match phase.as_str() {
                "ready" => {
                    let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
                    s.log.push(json!({"ev": "ready", "card": card, "pid": pid, "t": now_ms()}));
                    return Ok(());
                }
                "crashed" | "stopped" => return Err(format!("The model card \"{}\" did not start (it {}).", card, phase)),
                _ => {}
            }
            if limit.over(now_ms()) || self.quitting.load(Ordering::SeqCst) {
                return Err(format!("The model card \"{}\" did not become ready in time.", card));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    // ---------------------------------------------------------------- CPU-only models (no swap, ever)
    pub(crate) fn card_json(&self, card: &str) -> Option<Value> {
        crate::cards::load_cards(&self.cfg.cards, self.cfg.test_mode).into_iter().find(|c| c["id"] == json!(card) && c["valid"] == json!(true))
    }
    pub fn card_is_cpu(&self, card: &str) -> bool {
        !crate::claude::is_cloud_card(card) && self.card_json(card).map(|c| c["device"] == json!("cpu")).unwrap_or(false)
    }
    pub fn sched_cpu_pids(&self) -> Vec<u32> {
        self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).cpu.values().map(|x| x.0).collect()
    }
    pub(crate) fn sched_cpu_stop_all(&self) -> Vec<u32> {
        let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
        s.cpu.drain().map(|(_, x)| x.0).collect()
    }
    /// the processor-only models whose server is up
    pub fn cpu_up(&self) -> Vec<String> {
        self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).cpu.keys().cloned().collect()
    }
    /// the owner wants its memory back. The next message starts it again
    pub fn cpu_stop(&self, card: &str) -> Result<(), String> {
        let pid = {
            let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            if s.leases.get(card).is_some_and(|n| *n > 0) {
                return Err("It is answering right now. Stop that first.".into());
            }
            s.cpu.remove(card).map(|x| x.0)
        };
        if let Some(p) = pid {
            crate::util::kill_tree(p);
        }
        Ok(())
    }
    /// start the CPU model's server once (it then stays), wait until it answers, and hold it
    pub(crate) fn cpu_acquire(self: &Arc<Self>, card: &str, who: &str) -> Result<Lease, String> {
        let p = self.card_json(card).ok_or_else(|| format!("unknown card {}", card))?;
        // one at a time: it is started when it is chosen, and the first message can be there before it is up
        static STARTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let starts = STARTS.lock().unwrap_or_else(|e| e.into_inner());
        let running = self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).cpu.get(card).copied();
        let alive = |pid: u32| crate::util::programs().iter().any(|p| p.0 == pid);
        let port = match running {
            Some((pid, port)) if alive(pid) => port,
            _ => {
                // (state\agent\ says where the loaded model answers, and chats without a model of their own go there: it is not this one's to
                // write. Whoever talks to this model has a folder of its own, agent_dir_for)
                let (cmd, args, env, port) = self.server_parts(&p)?;
                u16::try_from(port).map(crate::web::ours).ok();
                let log = self.cfg.logs_dir.join(format!("{}-cpu.log", card));
                let file = std::fs::File::create(&log).map_err(|e| e.to_string())?;
                let file2 = file.try_clone().map_err(|e| e.to_string())?;
                let mut command = std::process::Command::new(&cmd);
                command.args(&args).current_dir(&self.cfg.llm_root).env_clear().envs(env).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::from(file)).stderr(std::process::Stdio::from(file2));
                crate::util::hidden(&mut command);
                let ch = command.spawn().map_err(|e| format!("the CPU model \"{}\" did not start: {}", card, e))?;
                self.note_spawned(ch.id());
                let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
                s.cpu.insert(card.to_string(), (ch.id(), port));
                s.log.push(json!({"ev": "cpu-start", "card": card, "pid": ch.id(), "port": port, "t": now_ms()}));
                port
            }
        };
        drop(starts);
        let mut limit = Awake::new(self.cfg.sched_timeout_ms);
        let mut looks = 0u32;
        loop {
            if crate::core::http_status(&crate::pictures::health(&p, port), 2000) == Some(200) {
                break;
            }
            if limit.over(now_ms()) || self.quitting.load(Ordering::SeqCst) {
                return Err(format!("The CPU model \"{}\" did not become ready in time.", card));
            }
            // (its program ended by itself, or was stopped meanwhile: nothing to wait for)
            looks += 1;
            if looks % 20 == 0 {
                let mine = self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).cpu.get(card).map(|x| x.0);
                if mine.is_some_and(&alive) {
                    continue;
                }
                self.sched.m.lock().unwrap_or_else(|e| e.into_inner()).cpu.remove(card);
                return Err(format!("The CPU model \"{}\" stopped while it was starting. Its log is logs\\{}-cpu.log.", card, card));
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
        *s.leases.entry(card.to_string()).or_insert(0) += 1;
        s.log.push(json!({"ev": "grant", "card": card, "who": who, "t": now_ms(), "cpu": true}));
        trim(&mut s.log);
        drop(s);
        self.emit_sched();
        Ok(Lease { be: Arc::downgrade(self), card: card.into(), who: who.into() })
    }

    // ---------------------------------------------------------------- prewarm
    /// read the next model's files into the OS file cache in the background, if RAM allows (logged: bytes, ms, MB/s, or
    /// why it was skipped)
    pub fn sched_prewarm(self: &Arc<Self>, card: &str) {
        if std::env::var("QD_PREWARM").map(|v| v == "0").unwrap_or(false) {
            return;
        }
        {
            let mut s = self.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            if s.prewarmed.get(card).map(|t| now_ms().saturating_sub(*t) < 10 * 60_000).unwrap_or(false) {
                return;
            }
            s.prewarmed.insert(card.to_string(), now_ms());
        }
        let me = self.clone();
        let card = card.to_string();
        std::thread::spawn(move || {
            let r = me.prewarm_now(&card);
            let mut s = me.sched.m.lock().unwrap_or_else(|e| e.into_inner());
            let mut v = r;
            v["ev"] = json!("prewarm");
            v["card"] = json!(card);
            v["t"] = json!(now_ms());
            s.log.push(v);
            trim(&mut s.log);
        });
    }
    /// one prewarm, measured
    pub fn prewarm_now(&self, card: &str) -> Value {
        let Some(p) = self.card_json(card) else { return json!({"skipped": "unknown card"}) };
        let files = card_files(&self.cfg.llm_root, &p);
        if files.is_empty() {
            return json!({"skipped": "the card names no model file on disk"});
        }
        let size: u64 = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
        let reserve = env_u64("QD_PREWARM_RESERVE_MB", 8192) << 20;
        let free = free_ram().unwrap_or(0);
        if free < size.saturating_add(reserve) {
            return json!({"skipped": format!("not enough free RAM: {} MB free, the files need {} MB plus a {} MB reserve", free >> 20, size >> 20, reserve >> 20), "bytes": size, "free": free});
        }
        let (bytes, ms) = read_through(&files);
        json!({"bytes": bytes, "ms": ms, "mbps": if ms > 0 { (bytes as f64 / 1048576.0) / (ms as f64 / 1000.0) } else { 0.0 }, "files": files.iter().map(|f| f.to_string_lossy().into_owned()).collect::<Vec<_>>(), "free": free})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stop while a chat waits for the graphics card: it leaves the queue, and its model is not loaded any more
    #[test]
    fn who_is_stopped_leaves_the_queue() {
        let (cfg, d, _) = crate::saved::tests::place("queue");
        let (be, _rx) = Shared::new(cfg);
        be.sched.m.lock().unwrap().leases.insert("a".into(), 1);
        let t0 = std::time::Instant::now();
        let r = be.sched_wait("b", "chat 1", &|| t0.elapsed() > Duration::from_millis(300));
        assert!(matches!(&r, Err(e) if e == crate::core::STOPPED) && t0.elapsed() < Duration::from_secs(5));
        let v = be.sched_view();
        assert!(v["queue"] == json!([]) && v["swapping"].is_null() && !be.lock().running(), "{}", v);
        be.quitting.store(true, Ordering::SeqCst);
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn sleep_is_no_waiting() {
        let mut a = Awake { last: 1000, left: 10_000 };
        assert!(!a.over(4000) && a.left == 7000);
        // (eight hours of sleep, then a clock that was set back)
        assert!(!a.over(4000 + 8 * 3_600_000) && a.left == 2000);
        assert!(!a.over(5000) && a.left == 2000 && a.over(7000));
    }
    #[test]
    fn batching_rules() {
        assert!(batch_ok(None, 0, 16, 1000), "nothing older waits: go");
        assert!(batch_ok(Some(500), 3, 16, 1000));
        assert!(!batch_ok(Some(1500), 0, 16, 1000), "an older request waited past the limit");
        assert!(!batch_ok(Some(10), 16, 16, 1000), "batch count limit");
        assert!(!batch_ok(Some(10), 0, 0, 1000), "batching off");
        let (o, s) = simulate("a", &["b", "a", "b", "a"], true);
        assert_eq!(o, vec!["a", "a", "b", "b"]);
        assert_eq!(s, 1);
        assert_eq!(simulate("a", &["b", "a", "b", "a"], false).1, 4);
    }
}
