// The natural voices: Ming 3.0, run by audio.cpp's own server (a program in <root>\voice, updates\voices.py puts it there). Vabrik
// starts it, it listens on this PC only (127.0.0.1, a port of the moment), and it ends with Vabrik. It speaks when the graphics
// card has room; before a local model starts it leaves the card at once (`free_card`), and the small voice speaks meanwhile.
// This file is the only one of the voice module that starts a program or opens a connection, and both stay on this PC.
use super::voices::{Mine, Speaker};
use crate::util::{card_memory_used, clean_env, desk_dir, hidden, kill_tree, now_ms, Config};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// room on the card that is needed to make a voice, or to speak with the voice as it was published (measured on a 7900 XTX: 2.9 and 2.3 GB)
const ROOM: u64 = 3_500_000_000;
/// ... and for the light build of it, 1.3 GB (`lighten`)
const ROOM_LIGHT: u64 = 2_200_000_000;
/// less than this free on the card, and the voice leaves it while nothing is being read: another program needs the room
const TIGHT: u64 = 700_000_000;
/// how much faster than speech it must be, so that a reply never stutters
const ENOUGH: f64 = 1.25;
/// after this long without a word it leaves the card. It is back in half a second, and that starts when the owner sends or speaks (`wake`)
const IDLE_MS: u64 = 3 * 60_000;
const LINE: &str = "The build finished a few minutes ago, and every check passed.";

/// where everything is
#[derive(Clone)]
pub struct Where {
    server: Vec<String>,
    cli: Vec<String>,
    model: PathBuf,
    /// the same voice in fewer bits, made on this PC from the file above
    light: PathBuf,
    shrink: PathBuf,
    maker: PathBuf,
    pub state: PathBuf,
    env: Vec<(String, String)>,
    /// a stand-in: only what it says itself counts
    fake: bool,
}
impl Where {
    pub fn new(cfg: &Config) -> Where {
        let v = super::voice_dir(&cfg.llm_root);
        let e = v.join("engines").join("audiocpp-0.9.9");
        let one = |p: PathBuf| vec![p.to_string_lossy().into_owned()];
        let mut w = Where {
            server: one(e.join(format!("audiocpp_server{}", crate::os::EXE))),
            cli: one(e.join(format!("audiocpp_cli{}", crate::os::EXE))),
            model: v.join("models-ming3").join("ming-3.0-tts-0.5b-bf16.gguf"),
            light: v.join("models-ming3").join("ming-3.0-tts-0.5b-light.gguf"),
            shrink: e.join(format!("audiocpp_gguf{}", crate::os::EXE)),
            maker: v.join("models-qwen3vd").join("qwen3-tts-12hz-1.7b-voicedesign-q8_0.gguf"),
            state: cfg.state_dir.join("voice"),
            env: clean_env(cfg),
            fake: cfg.test_mode,
        };
        if cfg.test_mode {
            // tests: a stand-in for the program, when the test asks for one; never the real one
            let d = std::env::var("QD_FAKE_VOICE").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("no-natural-voice"));
            let fake = vec![cfg.node.to_string_lossy().into_owned(), desk_dir(&cfg.llm_root).join(crate::os::rel(r"test\fake-voice.mjs")).to_string_lossy().into_owned(), d.to_string_lossy().into_owned()];
            (w.server, w.cli, w.model, w.maker) = (fake.clone(), fake, d.join("natural.gguf"), d.join("maker.gguf"));
            (w.light, w.shrink) = (d.join("light.gguf"), d.join("no-shrink.exe"));
        }
        w
    }
    /// the natural voices are here
    pub fn speaks(&self) -> bool {
        self.model.is_file() && self.server.iter().take(2).all(|p| Path::new(p).is_file() || !p.contains(['\\', '/']))
    }
    /// the file it speaks with: the light build if it is here
    pub fn file(&self) -> (&Path, bool) {
        if self.light.is_file() { (&self.light, true) } else { (&self.model, false) }
    }
    fn room(&self) -> u64 {
        if self.file().1 { ROOM_LIGHT } else { ROOM }
    }
    /// make the light build (8 bits a number instead of 16), with the voice program's own converter: 10 seconds, no download. Measured
    /// with the same lines and the same seed: less apart from the published voice than that is from itself with another seed
    fn lighten(&self) -> bool {
        if self.light.is_file() || !self.shrink.is_file() || !self.model.is_file() {
            return false;
        }
        let new = self.light.with_extension("new");
        let _ = std::fs::remove_file(&new);
        let mut c = self.command(&[self.shrink.to_string_lossy().into_owned()]);
        c.arg("--input").arg(&self.model).arg("--output").arg(&new).args(["--type", "q8_0", "--family", "ming3_tts", "--keep-type", "model.model.embed_tokens*=q8_0"]);
        crate::util::hidden_low(&mut c);
        let ran = c.stdout(Stdio::null()).spawn().map(|mut ch| {
            crate::store::tie_to_app(ch.id());
            ch.wait().is_ok_and(|s| s.success())
        });
        let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
        // (a full disk leaves half of one)
        let whole = ran.unwrap_or(false) && size(&new) > size(&self.model) / 5 * 2;
        let done = whole && std::fs::rename(&new, &self.light).is_ok();
        if !done {
            let _ = std::fs::remove_file(&new);
        }
        done
    }
    fn command(&self, prog: &[String]) -> Command {
        let mut c = Command::new(&prog[0]);
        c.args(&prog[1..]).env_clear().envs(self.env.iter().cloned()).stdin(Stdio::null()).stderr(Stdio::null());
        if let Some(d) = Path::new(&prog[0]).parent().filter(|d| d.is_dir()) {
            c.current_dir(d);
        }
        hidden(&mut c);
        c
    }
    /// the graphics card with the most memory: (its number, free bytes, all bytes); None without one worth using
    fn card(&self) -> Option<(u64, u64, u64)> {
        let out = self.command(&self.server).args(["--backend", "vulkan", "--list-devices", "--json"]).output().ok()?;
        let v: Value = serde_json::from_slice(&out.stdout).ok()?;
        let n = |d: &Value, k: &str| d["memory"][k].as_u64().unwrap_or(0);
        let d = v["devices"].as_array()?.iter().filter(|d| d["backend"] == json!("vulkan") && n(d, "total_bytes") > ROOM).max_by_key(|d| n(d, "total_bytes"))?;
        // (what it calls free leaves out what other programs hold)
        let used = if self.fake { None } else { card_memory_used() };
        let free = used.map_or(u64::MAX, |u| n(d, "total_bytes").saturating_sub(u)).min(n(d, "free_bytes"));
        Some((d["index"].as_u64().unwrap_or(0), free, n(d, "total_bytes")))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    Card(u64),
    Cpu,
}
impl Place {
    fn key(self) -> &'static str {
        if self == Place::Cpu { "processor" } else { "card" }
    }
}

struct Srv {
    pid: u32,
    port: u16,
    place: Place,
    light: bool,
    _child: Child,
}
static SRV: Mutex<Option<Srv>> = Mutex::new(None);
/// the voice maker, while it works on the card
static MAKER: Mutex<Option<u32>> = Mutex::new(None);

fn srv() -> std::sync::MutexGuard<'static, Option<Srv>> {
    SRV.lock().unwrap_or_else(|e| e.into_inner())
}
/// end the server
pub fn stop() {
    if let Some(s) = srv().take() {
        kill_tree(s.pid);
    }
}
/// a local model is about to start: it gets the whole card
pub fn free_card() {
    if let Some(p) = MAKER.lock().unwrap_or_else(|e| e.into_inner()).take() {
        kill_tree(p);
    }
    let mut g = srv();
    if g.as_ref().is_some_and(|s| s.place != Place::Cpu) {
        if let Some(s) = g.take() {
            kill_tree(s.pid);
        }
    }
}
fn at() -> Option<(u16, Place)> {
    srv().as_ref().map(|s| (s.port, s.place))
}

/// one request to our own server. It is gone when a model took the card: that is an error like any other, and the small voice goes on
fn ask(port: u16, path: &str, body: &str, wait: Duration) -> Result<Vec<u8>, String> {
    let bad = |e: std::io::Error| format!("the natural voice did not answer ({})", e.kind());
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(3)).map_err(bad)?;
    s.set_read_timeout(Some(wait)).map_err(bad)?;
    let head = if body.is_empty() { format!("GET {} HTTP/1.1\r\n", path) } else { format!("POST {} HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\n", path, body.len()) };
    s.write_all(format!("{}Host: 127.0.0.1:{}\r\nConnection: close\r\n\r\n{}", head, port, body).as_bytes()).map_err(bad)?;
    let mut b = vec![];
    s.take(200 << 20).read_to_end(&mut b).map_err(bad)?;
    let (code, body) = reply(&b).ok_or("the natural voice gave no whole answer")?;
    if code != 200 {
        let v: Value = serde_json::from_slice(&body).unwrap_or_default();
        let why = [&v["error"]["message"], &v["error"], &v["message"]].iter().find_map(|x| x.as_str()).unwrap_or("").chars().take(200).collect::<String>();
        return Err(format!("the natural voice said no ({}) {}", code, why).trim().to_string());
    }
    Ok(body)
}
/// status and body of an HTTP answer read to its end; None when it is cut short
fn reply(b: &[u8]) -> Option<(u16, Vec<u8>)> {
    let i = b.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&b[..i]).to_ascii_lowercase();
    let code = head.split(' ').nth(1)?.parse().ok()?;
    let mut rest = &b[i + 4..];
    let field = |k: &str| head.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    if field("transfer-encoding:").is_some_and(|v| v.contains("chunked")) {
        let mut out = vec![];
        loop {
            let e = rest.windows(2).position(|w| w == b"\r\n")?;
            let n = usize::from_str_radix(std::str::from_utf8(&rest[..e]).ok()?.split(';').next()?.trim(), 16).ok()?;
            if n == 0 {
                return Some((code, out));
            }
            out.extend_from_slice(rest.get(e + 2..e + 2 + n)?);
            rest = rest.get(e + 4 + n..)?;
        }
    }
    match field("content-length:").and_then(|v| v.parse::<usize>().ok()) {
        Some(n) => Some((code, rest.get(..n)?.to_vec())),
        None => Some((code, rest.to_vec())),
    }
}

fn start(w: &Where, place: Place) -> Result<u16, String> {
    stop();
    let port = std::net::TcpListener::bind(("127.0.0.1", 0)).ok().and_then(|l| l.local_addr().ok()).map(|a| crate::web::ours(a.port())).ok_or("no free port")?;
    let mut c = w.command(&w.server);
    c.args(["--host", "127.0.0.1", "--port", &port.to_string(), "--no-ui", "--threads", "8", "--max-loaded-models", "1", "--model-id", "natural", "--family", "ming3_tts", "--task", "tts", "--mode", "offline"]);
    match place {
        Place::Card(n) => c.args(["--backend", "vulkan", "--device", &n.to_string()]),
        Place::Cpu => c.args(["--backend", "cpu"]),
    };
    let (file, light) = w.file();
    c.arg("--model").arg(file).stdout(Stdio::null());
    let ch = c.spawn().map_err(|e| format!("the natural voice did not start: {}", e))?;
    let pid = ch.id();
    crate::store::tie_to_app(pid);
    *srv() = Some(Srv { pid, port, place, light, _child: ch });
    let end = now_ms() + 60_000;
    while ask(port, "/health", "", Duration::from_secs(2)).is_err() {
        // (gone: it ended by itself, or a model took the card meanwhile)
        let gone = srv().as_mut().is_none_or(|s| s.pid != pid || !matches!(s._child.try_wait(), Ok(None)));
        if gone || now_ms() > end {
            if srv().as_ref().is_some_and(|s| s.pid == pid) {
                stop();
            }
            return Err("the natural voice did not start".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(port)
}

fn speak(port: u16, who: &Speaker, text: &str) -> Result<(Vec<f32>, u32), String> {
    let mut b = json!({"model": "natural", "input": text, "language": "en", "response_format": "wav"});
    match who {
        Speaker::Ready(id) => b["options"] = json!({"template_name": "ip", "voice_id": id}),
        Speaker::Mine(m) => {
            b["voice_ref"] = json!({"type": "path", "path": m.wav.to_string_lossy()});
            b["reference_text"] = json!(m.text);
        }
    }
    // (a sentence takes seconds; a minute and a half is a program that hangs)
    super::wav::parse(&ask(port, "/v1/audio/speech", &b.to_string(), Duration::from_secs(90))?, "the natural voice's sound")
}

// ---------------------------------------------------------------- how fast it is here (state\voice\speed.json)
fn speed_file(w: &Where) -> PathBuf {
    w.state.join("speed.json")
}
/// how many seconds of speech it makes in one second, measured here with this program and this model
pub fn speed(w: &Where, key: &str) -> Option<f64> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(speed_file(w)).ok()?).ok()?;
    (v[key]["with"] == json!(w.server[0]) && v[key]["model"] == json!(w.file().0.to_string_lossy())).then(|| v[key]["x"].as_f64())?
}
fn note_speed(w: &Where, key: &str, x: f64) {
    let mut v: Value = std::fs::read_to_string(speed_file(w)).ok().and_then(|s| serde_json::from_str(&s).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    v[key] = json!({"x": (x * 100.0).round() / 100.0, "with": w.server[0], "model": w.file().0.to_string_lossy(), "at": now_ms()});
    let _ = std::fs::create_dir_all(&w.state);
    let _ = std::fs::write(speed_file(w), v.to_string());
}

// ---------------------------------------------------------------- who speaks now
#[derive(Clone, PartialEq, Debug, Default)]
pub enum Now {
    /// a small voice was chosen, or there is no natural one here
    #[default]
    Off,
    /// nothing was said for a while: it left the card, and comes back with the next word
    Resting,
    Loading,
    /// it speaks; how much faster than speech
    Ready(f64),
    /// the card has no room: another program or a local model uses it
    Busy,
    /// slower than speech on this PC
    Slow(f64),
    Failed(String),
}
impl Now {
    /// the line on the Voice page
    pub fn line(&self) -> String {
        match self {
            Now::Off => String::new(),
            Now::Resting => "Resting. The natural voice comes back with the next reply.".into(),
            Now::Loading => "Getting the natural voice ready.".into(),
            Now::Ready(x) => format!("The natural voice is ready, {:.1} times as fast as speech.", x),
            Now::Busy => "The graphics card is full, so the small voice speaks until there is room.".into(),
            Now::Slow(x) => format!("This PC makes the natural voice at {:.1} times the speed of speech. That is too slow, so the small voice speaks.", x),
            Now::Failed(e) => format!("The small voice speaks: {}.", e),
        }
    }
}

/// the one that looks after it now. There is one server at most, so two of them would end each other's
static ONE: Mutex<Option<Arc<Keeper>>> = Mutex::new(None);
fn one() -> std::sync::MutexGuard<'static, Option<Arc<Keeper>>> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
/// the one there is, or a new one (for a phone, while the window's own voice is off)
pub fn keeper_or(new: impl FnOnce() -> Arc<Keeper>) -> Arc<Keeper> {
    one().get_or_insert_with(new).clone()
}
/// all the memory of the card the voice is on, once that was looked up; 0: not known yet
pub fn card_total() -> u64 {
    one().as_ref().map_or(0, |k| k.total.load(Ordering::SeqCst))
}
/// the window's voice starts: what looked after the server for a phone goes home, and leaves the server as it is
pub fn take_over(k: &Arc<Keeper>) {
    if let Some(old) = one().replace(k.clone()).filter(|old| !Arc::ptr_eq(old, k)) {
        old.over.store(true, Ordering::SeqCst);
        old.quit.store(true, Ordering::SeqCst);
    }
}

/// keeps the server where it should be, on a thread of its own
pub struct Keeper {
    w: Where,
    now: Mutex<Now>,
    cv: Condvar,
    wanted: AtomicBool,
    used: AtomicU64,
    /// all the memory of the card it is on
    total: AtomicU64,
    quit: AtomicBool,
    /// another one looks after the server now
    over: AtomicBool,
    /// a local model starts, or is being measured
    taken: Box<dyn Fn() -> bool + Send + Sync>,
    changed: Box<dyn Fn() + Send + Sync>,
}
impl Keeper {
    pub fn new(w: Where, taken: Box<dyn Fn() -> bool + Send + Sync>, changed: Box<dyn Fn() + Send + Sync>) -> Arc<Keeper> {
        let k = Arc::new(Keeper { w, now: Mutex::new(Now::Off), cv: Condvar::new(), wanted: AtomicBool::new(false), used: AtomicU64::new(now_ms()), total: AtomicU64::new(0), quit: AtomicBool::new(false), over: AtomicBool::new(false), taken, changed });
        let me = k.clone();
        std::thread::Builder::new().name("voice-natural".into()).spawn(move || me.run()).ok();
        k
    }
    pub fn now(&self) -> Now {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn set(&self, n: Now) {
        let mut g = self.now.lock().unwrap_or_else(|e| e.into_inner());
        if *g != n {
            *g = n;
            drop(g);
            self.cv.notify_all();
            (self.changed)();
        }
    }
    /// the chosen voice is a natural one
    pub fn want(&self, yes: bool) {
        let yes = yes && self.w.speaks();
        if yes && !self.wanted.swap(true, Ordering::SeqCst) {
            self.set(Now::Loading);
            self.wake();
        } else if !yes {
            self.wanted.store(false, Ordering::SeqCst);
        }
    }
    /// someone speaks, or is about to
    pub fn wake(&self) {
        self.used.store(now_ms(), Ordering::SeqCst);
        if self.now() == Now::Resting {
            self.set(Now::Loading);
        }
    }
    pub fn quit(&self) {
        self.quit.store(true, Ordering::SeqCst);
        if one().as_ref().is_some_and(|k| std::ptr::eq(k.as_ref(), self)) {
            *one() = None;
        }
        stop();
    }
    /// at the start of a reply: will the natural voice speak it? One that is just loading is waited for, so a reply has one voice
    pub fn ready(&self, wait: Duration) -> bool {
        self.wake();
        let g = self.now.lock().unwrap_or_else(|e| e.into_inner());
        let (g, _) = self.cv.wait_timeout_while(g, wait, |n| *n == Now::Loading).unwrap_or_else(|e| e.into_inner());
        matches!(*g, Now::Ready(_))
    }
    pub fn say(&self, who: &Speaker, text: &str) -> Result<(Vec<f32>, u32), String> {
        self.used.store(now_ms(), Ordering::SeqCst);
        let (port, _) = at().ok_or("the graphics card is needed by a local model")?;
        let r = speak(port, who, text);
        self.used.store(now_ms(), Ordering::SeqCst);
        r
    }
    fn run(&self) {
        let (mut look, mut fails, mut seen, mut made) = (0u64, 0u32, 0u64, false);
        // (between two looks at a busy card)
        let pause = if self.w.fake { 1000 } else { 15_000 };
        while !self.quit.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(200));
            if !self.wanted.load(Ordering::SeqCst) {
                if self.now() != Now::Off {
                    stop();
                    self.set(Now::Off);
                }
                (look, fails) = (0, 0);
                continue;
            }
            let now = self.now();
            if (self.taken)() {
                free_card();
                if matches!(now, Now::Loading | Now::Resting) {
                    self.set(Now::Busy);
                }
            }
            match &now {
                Now::Ready(_) if at().is_none() => {
                    // a local model took the card: look again once it has settled
                    self.set(Now::Busy);
                    look = now_ms() + pause;
                }
                Now::Ready(_) if self.quiet() > IDLE_MS => {
                    stop();
                    self.set(Now::Resting);
                }
                // while nothing is read: the light build is made once and taken from then on, and a full card gets the room back
                Now::Ready(_) if self.quiet() > 5000 && now_ms() > seen + 3000 => {
                    seen = now_ms();
                    if !made {
                        made = true;
                        let w = self.w.clone();
                        std::thread::spawn(move || w.lighten());
                    }
                    let other = self.w.file().1 && srv().as_ref().is_some_and(|s| !s.light);
                    let total = self.total.load(Ordering::SeqCst);
                    if other || (total > 0 && card_memory_used().is_some_and(|u| total.saturating_sub(u) < TIGHT)) {
                        stop();
                        self.set(Now::Resting);
                    }
                }
                Now::Ready(_) | Now::Resting | Now::Slow(_) => {}
                Now::Failed(_) if fails >= 3 => {}
                _ if now_ms() < look => {}
                _ => {
                    let n = self.load();
                    if matches!(n, Now::Failed(_)) {
                        fails += 1;
                    }
                    look = now_ms() + pause;
                    if self.wanted.load(Ordering::SeqCst) && !self.quit.load(Ordering::SeqCst) {
                        self.set(n);
                    }
                }
            }
        }
        if !self.over.load(Ordering::SeqCst) {
            stop();
        }
    }
    /// how long it has had nothing to say
    fn quiet(&self) -> u64 {
        now_ms().saturating_sub(self.used.load(Ordering::SeqCst))
    }
    /// find a place, start there, and measure it the first time
    fn load(&self) -> Now {
        if (self.taken)() {
            return Now::Busy;
        }
        let place = match self.w.card() {
            Some((n, free, all)) if free >= self.w.room() => {
                self.total.store(all, Ordering::SeqCst);
                Place::Card(n)
            }
            Some(_) => return Now::Busy,
            None => Place::Cpu,
        };
        if let Some(x) = speed(&self.w, place.key()).filter(|x| *x < ENOUGH) {
            return Now::Slow(x);
        }
        // (the first request loads the model, so it does not count)
        let go = || -> Result<f64, String> {
            let port = start(&self.w, place)?;
            let who = Speaker::Ready("US_James".into());
            speak(port, &who, "Ready.")?;
            if let Some(x) = speed(&self.w, place.key()) {
                return Ok(x);
            }
            let t = std::time::Instant::now();
            let (s, sr) = speak(port, &who, LINE)?;
            let x = s.len() as f64 / sr.max(1) as f64 / t.elapsed().as_secs_f64().max(0.001);
            note_speed(&self.w, place.key(), x);
            Ok(x)
        };
        match go() {
            Ok(x) if x < ENOUGH => {
                stop();
                Now::Slow(x)
            }
            Ok(x) if at().is_some() => Now::Ready(x),
            Ok(_) => Now::Busy,
            // (killed on the way by a model that starts)
            Err(_) if at().is_none() && (self.taken)() => Now::Busy,
            Err(e) => {
                stop();
                Now::Failed(e)
            }
        }
    }
}

// ---------------------------------------------------------------- a voice from a description
/// what a made voice says while it is made; the natural voice then speaks in the way of this recording
pub const SAMPLE: &str = "Welcome back. Everything is in order, and the work goes on. Tell me what you need, and I will see that it is done.";

/// make a voice that never was, from words alone. No recording goes in, so nobody is copied. Returns the sound
pub fn make(w: &Where, about: &str, seed: u32, quit: &AtomicBool) -> Result<Mine, String> {
    let about = about.split_whitespace().collect::<Vec<_>>().join(" ");
    if about.chars().count() < 8 || about.chars().count() > 600 {
        return Err("Describe the voice in one or two sentences.".into());
    }
    let d = w.state.join("own").join("~new");
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    let wav = d.join("voice.wav");
    let _ = std::fs::remove_file(&wav);
    let mut c = w.command(&w.cli);
    c.args(["--task", "vdes", "--threads", "8", "--language", "en", "--seed", &seed.to_string(), "--text", SAMPLE]);
    if w.maker.is_file() {
        c.args(["--family", "qwen3_tts", "--instruct", &about, "--model"]).arg(&w.maker);
    } else {
        c.args(["--family", "ming3_tts", "--request-option", "template_name=voice_design", "--request-option", &format!("instruct={}", about), "--model"]).arg(&w.model);
    }
    let card = w.card().filter(|x| x.1 >= ROOM).map(|x| x.0);
    match card {
        Some(n) => c.args(["--backend", "vulkan", "--device", &n.to_string()]),
        None => c.args(["--backend", "cpu"]),
    };
    let mut ch = c.arg("--out").arg(&wav).stdout(Stdio::null()).spawn().map_err(|e| format!("The voice maker did not start: {}", e))?;
    crate::store::tie_to_app(ch.id());
    let mine = || MAKER.lock().unwrap_or_else(|e| e.into_inner());
    *mine() = card.map(|_| ch.id());
    let end = now_ms() + 240_000;
    loop {
        match ch.try_wait() {
            Ok(Some(_)) => {
                if mine().take().is_none() && card.is_some() {
                    return Err("A local model needed the graphics card. Try again in a moment.".into());
                }
                break;
            }
            _ if quit.load(Ordering::SeqCst) || now_ms() > end => {
                mine().take();
                kill_tree(ch.id());
                return Err("The voice maker took too long.".into());
            }
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    super::wav::read(&wav).ok().filter(|(s, sr)| s.len() as u32 > sr * 2).ok_or("No voice came out of that. Try other words.")?;
    Ok(Mine { id: String::new(), name: String::new(), about, text: SAMPLE.into(), wav })
}


#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_whole_and_cut_short() {
        assert_eq!(reply(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabcd"), Some((200, b"abc".to_vec())));
        assert_eq!(reply(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc"), None);
        assert_eq!(reply(b"HTTP/1.1 503 Busy\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2;x=1\r\nde\r\n0\r\n\r\n"), Some((503, b"abcde".to_vec())));
        assert_eq!(reply(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab"), None);
        assert_eq!(reply(b"HTTP/1.1 200"), None);
    }
    /// the light build is made from the file that is here, taken as soon as it is whole, and never half
    #[test]
    fn the_light_build() {
        let d = std::env::temp_dir().join(format!("qd-light-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let w = Where {
            server: vec!["x".into()],
            cli: vec![],
            model: d.join("m.gguf"),
            light: d.join("m-light.gguf"),
            shrink: d.join("shrink.exe"),
            maker: d.join("none"),
            state: d.clone(),
            env: vec![],
            fake: true,
        };
        std::fs::write(&w.model, vec![1u8; 1000]).unwrap();
        assert!(w.file() == (w.model.as_path(), false) && w.room() == ROOM);
        // no converter, and one that cannot run: the voice stays what it was, and nothing is left lying about
        assert!(!w.lighten());
        std::fs::write(&w.shrink, "not a program").unwrap();
        std::fs::write(d.join("m-light.new"), "half").unwrap();
        assert!(!w.lighten() && !w.light.exists() && !d.join("m-light.new").exists());
        note_speed(&w, "card", 3.0);
        assert_eq!(speed(&w, "card"), Some(3.0));
        std::fs::write(&w.light, vec![1u8; 500]).unwrap();
        assert!(w.file() == (w.light.as_path(), true) && w.room() == ROOM_LIGHT);
        // another file is measured anew
        assert_eq!(speed(&w, "card"), None);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_line_for_every_state() {
        for n in [Now::Resting, Now::Loading, Now::Ready(5.0), Now::Busy, Now::Slow(0.4), Now::Failed("it did not start".into())] {
            assert!(n.line().ends_with('.') && !n.line().contains(".."), "{}", n.line());
        }
    }
}
