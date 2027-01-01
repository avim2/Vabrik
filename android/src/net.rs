// The phone's link to its PC, off the UI thread: one worker keeps the connection (reconnects with a growing pause, pings
// every 25 s), each request runs on its own short thread, and the PC's pushes come back as messages. The UI never waits.
use odlink::{Direct, Keys, PcPin, PhoneSession};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::io::{Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// a file on its way to the PC (files.rs)
pub struct Upload {
    pub n: u64,
    /// the project or the session it is for, as a request's argument
    pub to: Value,
    pub name: String,
    pub bytes: Option<u64>,
    pub src: Arc<Mutex<std::fs::File>>,
    /// the owner took it off meanwhile
    pub off: Arc<AtomicBool>,
    /// it was read before: from its start again
    pub again: bool,
}
pub enum Step {
    /// the PC's number for it
    Id(String),
    Got(u64),
    Done,
}

pub enum Cmd {
    /// `relay`: `addr` is the owner's relay, not the PC itself
    Pair { addr: String, code: String, name: String, form: &'static str, relay: bool },
    Use(Option<PcPin>),
    Call { tag: String, op: String, args: Value },
    Upload(Upload),
    /// what the owner said: the answer is its words
    Hear { tag: String, n: u64, data: Arc<Vec<u8>>, at: usize, look: bool, sid: Option<String> },
    Reconnect,
}
pub enum Msg {
    Paired(Result<PcPin, String>),
    /// the PC said where it is now (its address, the relay): keep it
    Learned(PcPin),
    State(Conn),
    /// `of`: how many times the open PC had changed when this was asked or heard; anything from before a change is dropped
    Reply { tag: String, r: Result<Value, String>, of: u64 },
    Ev(Value, u64),
    /// the palette the PC wears: the phone wears it too
    Look(Value),
    /// which phone app belongs to that PC (fit.rs); nothing from one of before 0.11.0
    App(Value),
    /// a file got a step further, or did not: why, and whether only the link is to blame
    File { n: u64, r: Result<Step, (String, bool)>, of: u64 },
}
#[derive(Clone, PartialEq, Debug)]
pub enum Conn {
    NoPc,
    Connecting,
    /// `relay`: this link runs through the owner's relay; `can`: what this PC knows beyond the first version (an older Vabrik says less)
    Up { name: String, fp: String, relay: bool, can: Vec<String> },
    Down(String),
}

pub struct Net {
    tx: Sender<Cmd>,
    pub rx: Receiver<Msg>,
    /// how many times another PC was opened (or one paired or forgotten)
    turn: std::cell::Cell<u64>,
}

/// sees each push first, with the name of the PC it is from, on the worker's thread: the UI thread stands still while the app is
/// in the background, so a system notification must not wait for it. True = it was shown to the owner that way.
pub type Heard = Arc<dyn Fn(&str, &Value) -> bool + Send + Sync>;
/// one question to the PC
pub type Ask<'a> = &'a dyn Fn(&str, Value) -> Result<Value, String>;
/// is told of each new link: the PC's name, its first line (or what changed of it later), and how to ask it something. On a thread of its own
pub type Greeted = Arc<dyn Fn(&str, &Value, Ask) + Send + Sync>;
pub struct Ears {
    pub heard: Heard,
    pub greeted: Greeted,
}

impl Net {
    /// (for tests) no worker and no link: what the app asks for comes out of the other end
    #[cfg(test)]
    pub fn open_ended() -> (Net, Receiver<Cmd>) {
        let (tx, asked) = channel();
        (Net { tx, rx: channel().1, turn: Default::default() }, asked)
    }
    pub fn start(keys: Keys, pc: Option<PcPin>, ears: Ears, back: Box<dyn Fn() -> bool + Send>, wake: Arc<dyn Fn() + Send + Sync>) -> Net {
        let (tx, crx) = channel::<Cmd>();
        let (mtx, rx) = channel::<Msg>();
        std::thread::spawn(move || worker(keys, pc, crx, mtx, ears, back, wake));
        Net { tx, rx, turn: Default::default() }
    }
    pub fn turn(&self) -> u64 {
        self.turn.get()
    }
    pub fn send(&self, c: Cmd) {
        if matches!(c, Cmd::Use(_)) {
            self.turn.set(self.turn.get() + 1);
        }
        let _ = self.tx.send(c);
    }
    pub fn call(&self, tag: &str, op: &str, args: Value) {
        self.send(Cmd::Call { tag: tag.into(), op: op.into(), args });
    }
}

/// did a request fail only because there is no link, or a slow one?
pub fn lost(e: &str) -> bool {
    e.starts_with("not connected") || e == "the link to the PC closed" || e.starts_with("no answer from the PC") || e.starts_with("send failed")
}
/// what a PC says in its first line that it can do beyond the first version
fn can(hello: &Value) -> Vec<String> {
    hello["can"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
}

/// one file, piece by piece: the next one goes when the PC has the last, so what it says is there is there
fn upload(s: &PhoneSession, u: &Upload, say: &dyn Fn(Step)) -> Result<(), String> {
    let mut f = u.src.lock().unwrap_or_else(|e| e.into_inner());
    if u.again {
        f.seek(SeekFrom::Start(0)).map_err(|_| "it cannot be read a second time. Take it off and attach it again")?;
    }
    let mut a = u.to.clone();
    a["step"] = json!("start");
    a["name"] = json!(u.name);
    a["bytes"] = json!(u.bytes);
    let v = s.call("upload", a, 30000)?;
    let id = v["id"].as_str().unwrap_or("").to_string();
    say(Step::Id(id.clone()));
    let most = v["piece"].as_u64().unwrap_or(60_000).max(1) as usize;
    let (mut size, mut at, mut buf) = (60_000.min(most), 0u64, vec![]);
    let mut go = || -> Result<(), String> {
        loop {
            buf.clear();
            f.by_ref().take(size as u64).read_to_end(&mut buf).map_err(|e| format!("it could not be read here ({})", e))?;
            if u.off.load(Ordering::SeqCst) {
                return Err("taken off".into());
            }
            if buf.is_empty() {
                return s.call("upload", json!({"step": "done", "id": id, "bytes": at}), 30000).map(|_| ());
            }
            let t0 = Instant::now();
            // (a link that takes this long over so little is dead: it is made anew, and the file goes again)
            s.call_with("upload", json!({"step": "piece", "id": id, "at": at}), &buf, 45_000).inspect_err(|e| {
                if e.starts_with("no answer") {
                    s.close();
                }
            })?;
            at += buf.len() as u64;
            say(Step::Got(at));
            // bigger pieces on a fast link, smaller ones on a slow one: everything else the app asks for goes between them
            match t0.elapsed().as_millis() {
                0..300 => size = (size * 2).min(most),
                1200.. => size = (size / 2).max(20_000).min(most),
                _ => {}
            }
        }
    };
    let r = go();
    if r.is_err() && s.alive() {
        let _ = s.call("upload", json!({"step": "drop", "id": id}), 10000);
    }
    r
}

/// a recording from byte `from` on, piece by piece; what comes back for the last one is what was said. `look`: it goes on, and
/// only the words so far are asked for
fn hear(s: &PhoneSession, n: u64, (data, from): (&[u8], usize), look: bool, sid: Option<&str>) -> Result<Value, String> {
    const PIECE: usize = 128_000;
    let (mut at, mut r) = (from, Err("nothing was recorded".to_string()));
    let mut l: Vec<&[u8]> = data.chunks(PIECE).collect();
    if l.is_empty() && from > 0 {
        // (the PC has all of it already)
        l.push(&[]);
    }
    for b in l {
        let last = at + b.len() == from + data.len();
        // (the PC may have to load what it listens with first)
        let v = s.call_with("hear", json!({"n": n, "at": at, "last": last && !look, "look": last && look, "sid": sid}), b, if last { 120_000 } else { 45_000 })?;
        at += b.len();
        r = Ok(v);
    }
    r
}

fn worker(keys: Keys, mut pc: Option<PcPin>, crx: Receiver<Cmd>, mtx: Sender<Msg>, ears: Ears, back: Box<dyn Fn() -> bool + Send>, wake: Arc<dyn Fn() + Send + Sync>) {
    let say = |m: Msg| {
        let _ = mtx.send(m);
        wake();
    };
    let greet = |s: &Arc<PhoneSession>, pc: &PcPin, first: Value| {
        let (s, name, greeted) = (s.clone(), odlink::node_id_of(&pc.public), ears.greeted.clone());
        std::thread::spawn(move || greeted(&name, &first, &|op, a| s.call(op, a, 30000)));
    };
    let mut sess: Option<Arc<PhoneSession>> = None;
    let mut next_try = Instant::now();
    let mut pause = 2u64;
    let mut last_ping = Instant::now();
    let mut turn = 0u64;
    // files on their way: their pieces show that the link lives, and a ping would have to wait behind them
    let going = Arc::new(AtomicUsize::new(0));
    let mut away = false;
    if pc.is_none() {
        say(Msg::State(Conn::NoPc));
    }
    loop {
        // the app is in sight again. In a pocket the phone lets no program reach the network, and the pause between two tries
        // has grown: whoever looks now does not wait for the rest of it. A link that seems to be there may be long gone
        let came = std::mem::replace(&mut away, back()) && !away;
        if came {
            pause = 2;
            next_try = Instant::now();
        }
        // (re)connect when there is a PC and no link
        if sess.is_none() && Instant::now() >= next_try {
            if let Some(p) = pc.clone() {
                say(Msg::State(Conn::Connecting));
                let w2 = wake.clone();
                match PhoneSession::connect_any(&p.ways(&keys), &keys, &p, Arc::new(move || w2())) {
                    Ok(s) => {
                        let fp = s.hello["fp"].as_str().unwrap_or("").to_string();
                        say(Msg::State(Conn::Up { name: s.hello["name"].as_str().unwrap_or(&p.name).to_string(), fp, relay: s.via.starts_with("relay "), can: can(&s.hello) }));
                        say(Msg::App(s.hello["app"].clone()));
                        if s.hello["look"].is_object() {
                            say(Msg::Look(s.hello["look"].clone()));
                        }
                        let mut q = p.clone();
                        if q.learn(&s.hello) {
                            pc = Some(q.clone());
                            say(Msg::Learned(q));
                        }
                        let s = Arc::new(s);
                        greet(&s, &p, s.hello.clone());
                        sess = Some(s);
                        pause = 2;
                        last_ping = Instant::now();
                    }
                    Err(e) => {
                        say(Msg::State(Conn::Down(e)));
                        next_try = Instant::now() + Duration::from_secs(pause);
                        pause = (pause * 2).min(30);
                    }
                }
            }
        }
        match crx.recv_timeout(Duration::from_millis(40)) {
            Ok(Cmd::Pair { addr, code, name, form, relay }) => {
                let r = if relay { odlink::control_pair_relay(&addr, &keys, &name, form, &code) } else { odlink::control_pair(&Direct { addr }, &keys, &name, form, &code) };
                // the UI opens it (Use) when it has kept it
                say(Msg::Paired(r));
            }
            Ok(Cmd::Use(p)) => {
                turn += 1;
                pause = 2;
                if let Some(s) = sess.take() {
                    s.close();
                }
                pc = p;
                next_try = Instant::now();
                if pc.is_none() {
                    say(Msg::State(Conn::NoPc));
                }
            }
            Ok(Cmd::Reconnect) => {
                if let Some(s) = sess.take() {
                    s.close();
                }
                next_try = Instant::now();
                pause = 2;
            }
            Ok(Cmd::Hear { tag, n, data, at, look, sid }) => {
                let (s, m2, w2) = (sess.clone(), mtx.clone(), wake.clone());
                std::thread::spawn(move || {
                    let r = s.map_or(Err("not connected".into()), |s| hear(&s, n, (&data, at), look, sid.as_deref()));
                    let _ = m2.send(Msg::Reply { tag, r, of: turn });
                    w2();
                });
            }
            Ok(Cmd::Call { tag, op, args }) => match sess.clone() {
                Some(s) => {
                    let (m2, w2) = (mtx.clone(), wake.clone());
                    std::thread::spawn(move || {
                        let r = s.call(&op, args, 30000);
                        let _ = m2.send(Msg::Reply { tag, r, of: turn });
                        w2();
                    });
                }
                None => say(Msg::Reply { tag, r: Err("not connected to the PC".into()), of: turn }),
            },
            Ok(Cmd::Upload(u)) => match sess.clone() {
                Some(s) => {
                    let (m2, w2, g2) = (mtx.clone(), wake.clone(), going.clone());
                    g2.fetch_add(1, Ordering::SeqCst);
                    std::thread::spawn(move || {
                        let tell = |r| {
                            let _ = m2.send(Msg::File { n: u.n, r, of: turn });
                            w2();
                        };
                        let r = upload(&s, &u, &|x| tell(Ok(x)));
                        g2.fetch_sub(1, Ordering::SeqCst);
                        tell(r.map(|_| Step::Done).map_err(|e| {
                            let gone = lost(&e) || !s.alive();
                            (if gone { "the link to the PC closed".into() } else { e }, gone)
                        }));
                    });
                }
                None => say(Msg::File { n: u.n, r: Err(("the link to the PC closed".into(), true)), of: turn }),
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        // pushes from the PC; a closed link is noticed here
        if let Some(s) = sess.clone() {
            while let Some(mut e) = s.try_event() {
                if e["ev"] == json!("closed") {
                    continue;
                }
                // the owner set up notices through Google on the PC, or switched them off: as if it stood in the first line
                if let (true, Some(pc)) = (e["ev"] == json!("push"), &pc) {
                    greet(&s, pc, e);
                    continue;
                }
                let shown = (ears.heard)(&pc.as_ref().map(|p| odlink::node_id_of(&p.public)).unwrap_or_default(), &e);
                if shown {
                    e["told"] = json!(true);
                }
                // the PC waits for this a moment, and then sends it once more, through Google
                if let Some(id) = e["id"].as_u64().filter(|_| shown || !back()) {
                    let s = s.clone();
                    std::thread::spawn(move || s.call("told", json!({"id": id}), 10000));
                }
                say(Msg::Ev(e, turn));
            }
            if !s.alive() {
                sess = None;
                say(Msg::State(Conn::Down("the link to the PC closed".into())));
                next_try = Instant::now() + Duration::from_secs(pause);
            } else if going.load(Ordering::SeqCst) > 0 {
                last_ping = Instant::now();
            } else if came || last_ping.elapsed() > Duration::from_secs(25) {
                last_ping = Instant::now();
                let most = if came { 5000 } else { 10000 };
                let (m2, w2) = (mtx.clone(), wake.clone());
                std::thread::spawn(move || {
                    if s.call("ping", json!({}), most).is_err() {
                        s.close();
                        let _ = m2.send(Msg::State(Conn::Down("the PC stopped answering".into())));
                        w2();
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pc_from_before_files_is_known_by_its_first_line() {
        assert_eq!(can(&json!({"ok": true, "can": ["files", "more", 3]})), ["files", "more"]);
        for old in [json!({"ok": true, "name": "PC"}), json!({"can": "files"}), json!({"can": []})] {
            assert!(can(&old).is_empty(), "{}", old);
        }
        assert!(lost("not connected to the PC") && lost("the link to the PC closed") && lost("send failed: broken pipe") && !lost("That project is hidden on your other devices"));
    }
    /// after some tries in the background the pause is long; when the app is in sight again it tries at once
    #[test]
    fn it_tries_at_once_when_the_app_is_back() {
        let dir = std::env::temp_dir().join(format!("od-phone-back-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        // (nobody listens there)
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
        let pc = PcPin { name: "PC".into(), addr: free, public: vec![7; 32], relay: None };
        let away = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let a2 = away.clone();
        let net = Net::start(crate::store::Store::new(dir.clone()).keys(), Some(pc), Ears { heard: Arc::new(|_, _| false), greeted: Arc::new(|_, _, _| {}) }, Box::new(move || a2.load(Ordering::SeqCst)), Arc::new(|| {}));
        // until that many tries have failed; how long it took
        let failed = |n: usize| {
            let (t, mut k) = (Instant::now(), 0);
            while k < n && t.elapsed() < Duration::from_secs(30) {
                k += matches!(net.rx.recv_timeout(Duration::from_millis(100)), Ok(Msg::State(Conn::Down(_)))) as usize;
            }
            t.elapsed()
        };
        failed(3);
        // the next one would come after eight seconds
        away.store(false, Ordering::SeqCst);
        let t = failed(1);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(t < Duration::from_secs(5), "it took {:?}", t);
    }
}
