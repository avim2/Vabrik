// The owner's own relay: a small program on a rented server that lets the phone and the PCs reach each other from
// anywhere. Both sides dial OUT to it, so no router or firewall rule is needed at home. It joins two byte streams; what
// runs through them is the same end-to-end encrypted link as on the LAN (lib.rs), so the relay carries ciphertext only.
//
// Who gets in. The relay has its own key and one secret, both in the setup line the owner pastes into Vabrik.
//  - PC ("OR1P"): proves the secret (Noise_XXpsk3). It registers, says which device keys may reach it and whether a
//    pairing code is showing, and keeps that connection open.
//  - phone ("OR1D"): Noise_XX with its own key; it reaches only a PC that lists that key. It learned the relay's address
//    and key from its PC over the encrypted link and never sees the secret.
//  - guest ("OR1G"): no known key; it reaches only a PC that shows a pairing code right now. The code itself is checked
//    by the PC (SPAKE2, 3 tries), never by the relay.
// The relay keeps no list of devices on disk: it knows what the connected PCs told it, and forgets it when they leave.
use super::{fingerprint, hex, noise_handshake_as, read_frame_max, unhex, write_frame, Conn, Dialer, Keys, Link};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub const RELAY_PORT: u16 = 47611;
const PROLOGUE: &[u8] = b"open-desk relay v1";
const K_PC: &[u8] = b"OR1P";
const K_DEVICE: &[u8] = b"OR1D";
const K_GUEST: &[u8] = b"OR1G";
const NO: &str = "The relay could not reach that PC: it is not connected to the relay, or this device is not paired with it.";
const NO_CODE: &str = "No PC is showing a pairing code on this relay.";

// ---------------------------------------------------------------- where the relay is
/// what a device keeps about the relay; `secret` only on the owner's PCs
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RelayInfo {
    pub addr: String,
    pub key: Vec<u8>,
    pub secret: Option<Vec<u8>>,
}
impl RelayInfo {
    /// the line `od-relay setup` prints: odrelay1/host:port/key/secret
    pub fn line(&self) -> String {
        format!("odrelay1/{}/{}/{}", self.addr, hex(&self.key), hex(self.secret.as_deref().unwrap_or(&[])))
    }
    pub fn parse(line: &str) -> Result<RelayInfo, String> {
        let bad = "That is not a relay setup line. Copy the whole line that starts with odrelay1/ from the server.";
        let l: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        let p: Vec<&str> = l.split('/').collect();
        if p.len() != 4 || p[0] != "odrelay1" || p[1].is_empty() {
            return Err(bad.into());
        }
        let (key, secret) = (unhex(p[2]).ok_or(bad)?, unhex(p[3]).ok_or(bad)?);
        if key.len() != 32 || secret.len() != 32 {
            return Err(bad.into());
        }
        Ok(RelayInfo { addr: with_port(p[1]), key, secret: Some(secret) })
    }
    /// what a paired phone may know: never the secret
    pub fn for_phone(&self) -> Value {
        json!({"addr": self.addr, "key": hex(&self.key)})
    }
    pub fn from_json(v: &Value) -> Option<RelayInfo> {
        let key = unhex(v["key"].as_str()?)?;
        let addr = v["addr"].as_str().filter(|a| !a.is_empty())?.to_string();
        (key.len() == 32).then_some(RelayInfo { addr, key, secret: None })
    }
    pub fn fp(&self) -> String {
        fingerprint(&self.key)
    }
}
pub fn with_port(a: &str) -> String {
    let a = a.trim();
    let has = a.rsplit_once(':').map(|(h, p)| p.parse::<u16>().is_ok() && (!h.contains(':') || h.ends_with(']'))).unwrap_or(false);
    if has { a.to_string() } else { format!("{}:{}", a, RELAY_PORT) }
}

// ---------------------------------------------------------------- the devices' side
fn open(addr: &str, kind: &[u8], private: &[u8], secret: Option<&[u8]>, want: &[u8]) -> Result<(TcpStream, Link), String> {
    let sa: Vec<SocketAddr> = addr.to_socket_addrs().map_err(|e| format!("cannot find the relay {}: {}", addr, e))?.collect();
    let mut last = format!("cannot find the relay {}", addr);
    for a in sa {
        match TcpStream::connect_timeout(&a, Duration::from_millis(6000)) {
            Ok(mut s) => {
                let _ = s.set_nodelay(true);
                let _ = s.set_read_timeout(Some(Duration::from_millis(15000)));
                let _ = s.set_write_timeout(Some(Duration::from_millis(60000)));
                write_frame(&mut s, kind)?;
                let (t, remote) = noise_handshake_as(&mut s, true, private, secret, PROLOGUE).map_err(|e| format!("the relay {} did not answer as expected ({})", addr, e))?;
                if !want.is_empty() && remote != want {
                    let _ = s.shutdown(Shutdown::Both);
                    return Err(format!("The server at {} is not your relay (its key is different): refused.", addr));
                }
                let link = Link::new(s.try_clone().map_err(|e| e.to_string())?, t)?;
                return Ok((s, link));
            }
            Err(e) => last = format!("cannot reach the relay {}: {}", addr, e),
        }
    }
    Err(last)
}
fn ask(link: &Link, v: Value) -> Result<Value, String> {
    link.send(&v, &[])?;
    let (r, _) = link.recv().map_err(|_| "The relay refused this device.".to_string())?;
    if r["ok"] == json!(true) { Ok(r) } else { Err(r["error"].as_str().unwrap_or("The relay refused.").to_string()) }
}

/// a way to a PC through the relay; after `dial` the stream runs to that PC, end to end
pub struct Relay {
    pub info: RelayInfo,
    /// the PC's public key (hex); empty = the PC that shows a pairing code now
    pub pc: String,
    /// this device's own key; None = a guest (pairing for the first time)
    pub keys: Option<Keys>,
}
impl Dialer for Relay {
    fn dial(&self) -> Result<Box<dyn Conn>, String> {
        Ok(Box::new(self.dial_tcp()?))
    }
    fn label(&self) -> String {
        format!("relay {}", self.info.addr)
    }
}
impl Relay {
    pub fn dial_tcp(&self) -> Result<TcpStream, String> {
        let (kind, private) = match &self.keys {
            Some(k) if self.info.secret.is_some() => (K_PC, k.private.clone()),
            Some(k) => (K_DEVICE, k.private.clone()),
            None => (K_GUEST, super::keypair().1),
        };
        let secret = if kind == K_PC { self.info.secret.as_deref() } else { None };
        let (s, link) = open(&self.info.addr, kind, &private, secret, &self.info.key)?;
        ask(&link, json!({"op": "dial", "to": self.pc}))?;
        Ok(s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum HostState {
    Connecting,
    Up,
    Down(String),
}
pub type Who = Arc<dyn Fn() -> (Vec<String>, bool) + Send + Sync>;
pub type OnConn = Arc<dyn Fn(TcpStream, String) + Send + Sync>;
pub type OnState = Arc<dyn Fn(HostState) + Send + Sync>;
/// A PC's standing connection to the relay. `who` says which device keys may reach this PC and whether a pairing code is
/// showing (asked twice a second, so keep it cheap); `on_conn` gets every incoming stream with a word about its origin.
pub fn host_agent(info: RelayInfo, keys: Keys, stop: Arc<AtomicBool>, who: Who, on_conn: OnConn, status: OnState) {
    let mut pause = 2u64;
    let stopped = || stop.load(Ordering::SeqCst);
    while !stopped() {
        status(HostState::Connecting);
        let r = open(&info.addr, K_PC, &keys.private, info.secret.as_deref(), &info.key).and_then(|(_, link)| {
            let (allow, pair) = who();
            ask(&link, json!({"op": "host", "allow": allow, "pair": pair}))?;
            Ok((link, (allow, pair)))
        });
        let why = match r {
            Err(e) => e,
            Ok((link, mut told)) => {
                status(HostState::Up);
                pause = 2;
                link.timeout(None);
                let dead = Arc::new(AtomicBool::new(false));
                let heard = Arc::new(Mutex::new(Instant::now()));
                let (l2, d2, h2, i2, k2, oc) = (link.clone(), dead.clone(), heard.clone(), info.clone(), keys.clone(), on_conn.clone());
                std::thread::spawn(move || {
                    while let Ok((v, _)) = l2.recv() {
                        *h2.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
                        if v["ev"] == json!("dial") {
                            let (i3, k3, oc) = (i2.clone(), k2.clone(), oc.clone());
                            // no thread to be had: this one caller waits in vain, the PC stays on the relay
                            let _ = std::thread::Builder::new().spawn(move || {
                                let r = open(&i3.addr, K_PC, &k3.private, i3.secret.as_deref(), &i3.key).and_then(|(s, l)| ask(&l, json!({"op": "take", "ticket": v["ticket"]})).map(|_| s));
                                if let Ok(s) = r {
                                    oc(s, format!("{} through the relay", v["from"].as_str().unwrap_or("?")));
                                }
                            });
                        }
                    }
                    d2.store(true, Ordering::SeqCst);
                });
                let mut ping = Instant::now();
                loop {
                    std::thread::sleep(Duration::from_millis(500));
                    if stopped() {
                        link.close();
                        return;
                    }
                    if dead.load(Ordering::SeqCst) {
                        break;
                    }
                    let now = who();
                    if now != told {
                        let _ = link.send(&json!({"op": "set", "allow": now.0, "pair": now.1}), &[]);
                        told = now;
                    }
                    if ping.elapsed() > Duration::from_secs(25) {
                        ping = Instant::now();
                        let _ = link.send(&json!({"op": "ping"}), &[]);
                    }
                    // a PC that slept, or a network that vanished without a word
                    if heard.lock().unwrap_or_else(|e| e.into_inner()).elapsed() > Duration::from_secs(70) {
                        break;
                    }
                }
                link.close();
                "the connection to the relay was lost".to_string()
            }
        };
        if stopped() {
            return;
        }
        status(HostState::Down(why));
        let until = Instant::now() + Duration::from_secs(pause);
        pause = (pause * 2).min(30);
        while Instant::now() < until && !stopped() {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

// ---------------------------------------------------------------- the relay itself
#[derive(Clone)]
pub struct ServerCfg {
    pub keys: Keys,
    pub secret: Vec<u8>,
    /// failed attempts from one address in a minute before it is ignored for the rest of that minute
    pub max_fails: u32,
    /// connections from one address that have not yet shown who they are
    pub max_waiting_per_ip: usize,
    pub log: bool,
}
impl ServerCfg {
    pub fn new(keys: Keys, secret: Vec<u8>) -> ServerCfg {
        ServerCfg { keys, secret, max_fails: 10, max_waiting_per_ip: 8, log: false }
    }
}
const MAX_WAITING: usize = 128;
const MAX_JOINED: usize = 128;
const MAX_HOSTS: usize = 32;
const HELLO_MS: u64 = 10_000;
const TAKE_MS: u64 = 12_000;

struct Host {
    link: Link,
    allow: HashSet<String>,
    pair: bool,
    id: u64,
}
struct Ticket {
    pc: String,
    tx: Sender<TcpStream>,
}
#[derive(Default)]
struct Inner {
    hosts: HashMap<String, Host>,
    tickets: HashMap<String, Ticket>,
    /// connections that have not shown who they are: id -> (address, since, stream)
    waiting: HashMap<u64, (IpAddr, Instant, TcpStream)>,
    fails: HashMap<IpAddr, (u32, Instant)>,
}
struct Core {
    cfg: ServerCfg,
    st: Mutex<Inner>,
    next: AtomicU64,
    joined: AtomicUsize,
    stop: AtomicBool,
}
pub struct Server {
    pub addr: SocketAddr,
    core: Arc<Core>,
}
impl Server {
    pub fn start(l: TcpListener, cfg: ServerCfg) -> std::io::Result<Server> {
        let addr = l.local_addr()?;
        let core = Arc::new(Core { cfg, st: Mutex::new(Inner::default()), next: AtomicU64::new(1), joined: AtomicUsize::new(0), stop: AtomicBool::new(false) });
        let c = core.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                if c.stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(s) = s else {
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                let Ok(from) = s.peer_addr() else { continue };
                let ip = from.ip().to_canonical();
                if let Some(id) = c.admit(&s, ip) {
                    let c2 = c.clone();
                    // a failed spawn (no memory, no threads) drops the connection and never the relay
                    let r = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
                        c2.serve(s, ip, id);
                        c2.lock().waiting.remove(&id);
                    });
                    if r.is_err() {
                        c.lock().waiting.remove(&id);
                    }
                }
            }
        });
        let c = core.clone();
        std::thread::spawn(move || {
            while !c.stop.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1000));
                c.sweep();
            }
        });
        Ok(Server { addr, core })
    }
    /// (PCs connected, streams joined now)
    pub fn counts(&self) -> (usize, usize) {
        (self.core.lock().hosts.len(), self.core.joined.load(Ordering::SeqCst))
    }
    pub fn stop(&self) {
        self.core.stop.store(true, Ordering::SeqCst);
        for h in self.core.lock().hosts.values() {
            h.link.close();
        }
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(500));
    }
}
impl Core {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn say(&self, t: &str) {
        if self.cfg.log {
            println!("{}", t);
        }
    }
    fn admit(&self, s: &TcpStream, ip: IpAddr) -> Option<u64> {
        let mut g = self.lock();
        if g.fails.get(&ip).map(|(n, t)| *n >= self.cfg.max_fails && t.elapsed() < Duration::from_secs(60)).unwrap_or(false) {
            return None;
        }
        if g.waiting.len() >= MAX_WAITING || g.waiting.values().filter(|w| w.0 == ip).count() >= self.cfg.max_waiting_per_ip {
            return None;
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        g.waiting.insert(id, (ip, Instant::now(), s.try_clone().ok()?));
        Some(id)
    }
    /// connections that never say who they are are cut, however slowly they talk
    fn sweep(&self) {
        let mut g = self.lock();
        g.waiting.retain(|_, w| {
            let old = w.1.elapsed() > Duration::from_millis(HELLO_MS);
            if old {
                let _ = w.2.shutdown(Shutdown::Both);
            }
            !old
        });
        g.fails.retain(|_, f| f.1.elapsed() < Duration::from_secs(60));
    }
    fn count_fail(&self, ip: IpAddr) {
        let mut g = self.lock();
        if g.fails.len() > 10_000 {
            g.fails.clear();
        }
        g.fails.entry(ip).or_insert((0, Instant::now())).0 += 1;
    }
    fn failed(&self, ip: IpAddr) {
        self.count_fail(ip);
        self.say("refused a connection: it did not show a valid key");
    }

    fn serve(self: &Arc<Self>, mut s: TcpStream, ip: IpAddr, id: u64) {
        let _ = s.set_nodelay(true);
        keepalive(&s);
        let _ = s.set_read_timeout(Some(Duration::from_millis(HELLO_MS)));
        let _ = s.set_write_timeout(Some(Duration::from_millis(60_000)));
        let kind = match read_frame_max(&mut s, 8) {
            Ok(k) if [K_PC, K_DEVICE, K_GUEST].contains(&k.as_slice()) => k,
            _ => return self.failed(ip),
        };
        let pc = kind == K_PC;
        let Ok((t, remote)) = noise_handshake_as(&mut s, false, &self.cfg.keys.private, pc.then_some(self.cfg.secret.as_slice()), PROLOGUE) else { return self.failed(ip) };
        let Ok(link) = s.try_clone().map_err(|e| e.to_string()).and_then(|c| Link::new(c, t)) else { return };
        let Ok((req, _)) = link.recv_max(64 * 1024) else { return self.failed(ip) };
        self.lock().waiting.remove(&id);
        let key = hex(&remote);
        let refuse = |why: &str| {
            let _ = link.send(&json!({"ok": false, "error": why}), &[]);
            link.close();
        };
        match req["op"].as_str().unwrap_or("") {
            "host" if pc => self.host(link, key, &req, id),
            "take" if pc => {
                let t = {
                    let mut g = self.lock();
                    let k = req["ticket"].as_str().unwrap_or("").to_string();
                    if g.tickets.get(&k).map(|t| t.pc == key).unwrap_or(false) { g.tickets.remove(&k) } else { None }
                };
                match t {
                    Some(t) => {
                        if link.send(&json!({"ok": true}), &[]).is_ok() {
                            let _ = t.tx.send(s);
                        }
                    }
                    None => refuse("too late"),
                }
            }
            "dial" => self.dial(s, &link, &req, &kind, &key, ip),
            _ => refuse("unknown request"),
        }
    }

    fn host(&self, link: Link, key: String, req: &Value, id: u64) {
        let who = |v: &Value| -> (HashSet<String>, bool) {
            (v["allow"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).take(64).collect()).unwrap_or_default(), v["pair"] == json!(true))
        };
        let (allow, pair) = who(req);
        {
            let mut g = self.lock();
            if g.hosts.len() >= MAX_HOSTS && !g.hosts.contains_key(&key) {
                drop(g);
                let _ = link.send(&json!({"ok": false, "error": "the relay is full"}), &[]);
                return;
            }
            // the newest connection of a PC counts: the old one is what a dropped network left behind
            if let Some(old) = g.hosts.insert(key.clone(), Host { link: link.clone(), allow, pair, id }) {
                old.link.close();
            }
        }
        if link.send(&json!({"ok": true}), &[]).is_err() {
            self.leave(&key, id);
            return;
        }
        self.say("a PC connected");
        link.timeout(Some(90_000));
        while let Ok((v, _)) = link.recv_max(64 * 1024) {
            match v["op"].as_str().unwrap_or("") {
                "set" => {
                    let (allow, pair) = who(&v);
                    if let Some(h) = self.lock().hosts.get_mut(&key).filter(|h| h.id == id) {
                        h.allow = allow;
                        h.pair = pair;
                    }
                }
                "ping" => {
                    if link.send(&json!({"ev": "pong"}), &[]).is_err() {
                        break;
                    }
                }
                _ => {}
            }
        }
        self.leave(&key, id);
        self.say("a PC disconnected");
    }
    fn leave(&self, key: &str, id: u64) {
        let mut g = self.lock();
        if g.hosts.get(key).map(|h| h.id == id).unwrap_or(false) {
            g.hosts.remove(key);
        }
    }

    fn dial(&self, s: TcpStream, link: &Link, req: &Value, kind: &[u8], key: &str, ip: IpAddr) {
        let to = req["to"].as_str().unwrap_or("");
        let target = {
            let g = self.lock();
            if to.is_empty() {
                // pairing: the one PC that shows a code (whoever pairs has no key of it yet)
                let mut c = g.hosts.iter().filter(|(k, h)| h.pair && k.as_str() != key);
                match (c.next(), c.next()) {
                    (Some((k, h)), None) if kind != K_DEVICE => Ok((k.clone(), h.link.clone())),
                    (Some(_), Some(_)) => Err("Two PCs show a pairing code: cancel one of them."),
                    _ => Err(NO_CODE),
                }
            } else {
                match g.hosts.get(to) {
                    Some(h) if kind == K_PC || (kind == K_DEVICE && h.allow.contains(key)) => Ok((to.to_string(), h.link.clone())),
                    _ => Err(NO),
                }
            }
        };
        let refuse = |why: &str| {
            let _ = link.send(&json!({"ok": false, "error": why}), &[]);
            link.close();
        };
        let (pc, hl) = match target {
            Ok(x) => x,
            Err(e) => {
                // only strangers count against their address: a paired phone keeps asking while its PC is off
                if kind == K_GUEST {
                    self.count_fail(ip);
                }
                return refuse(e);
            }
        };
        if self.joined.load(Ordering::SeqCst) >= MAX_JOINED {
            return refuse("the relay is busy");
        }
        let ticket = {
            let mut b = [0u8; 16];
            if getrandom::fill(&mut b).is_err() {
                return refuse("the relay has no randomness");
            }
            hex(&b)
        };
        let (tx, rx) = channel();
        self.lock().tickets.insert(ticket.clone(), Ticket { pc, tx });
        let sent = hl.send(&json!({"ev": "dial", "ticket": ticket, "from": ip.to_string()}), &[]).is_ok();
        let other = if sent { rx.recv_timeout(Duration::from_millis(TAKE_MS)).ok() } else { None };
        self.lock().tickets.remove(&ticket);
        let Some(o) = other else { return refuse("That PC did not answer the relay in time.") };
        if link.send(&json!({"ok": true}), &[]).is_err() {
            let _ = o.shutdown(Shutdown::Both);
            return;
        }
        self.joined.fetch_add(1, Ordering::SeqCst);
        self.say("joined two devices");
        join(s, o);
        self.joined.fetch_sub(1, Ordering::SeqCst);
    }
}

/// bytes from each side to the other until both are done; nothing is looked at or kept
fn join(a: TcpStream, b: TcpStream) {
    let _ = a.set_read_timeout(None);
    let _ = b.set_read_timeout(None);
    let one = |mut from: TcpStream, mut to: TcpStream| {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match from.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if to.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            }
        }
        // the other direction may still have something to say, but not for long
        let _ = to.shutdown(Shutdown::Write);
        let _ = to.set_read_timeout(Some(Duration::from_secs(15)));
    };
    let (Ok(a2), Ok(b2)) = (a.try_clone(), b.try_clone()) else { return };
    if let Ok(t) = std::thread::Builder::new().stack_size(256 * 1024).spawn(move || one(a2, b2)) {
        one(b, a);
        let _ = t.join();
    }
}

/// the relay's system checks idle connections, so home routers do not forget them and dead ones are noticed
#[cfg(target_os = "linux")]
fn keepalive(s: &TcpStream) {
    use std::os::fd::AsRawFd;
    unsafe extern "C" {
        fn setsockopt(fd: i32, level: i32, name: i32, val: *const i32, len: u32) -> i32;
    }
    // SOL_SOCKET/SO_KEEPALIVE, then TCP_KEEPIDLE, TCP_KEEPINTVL, TCP_KEEPCNT
    for (level, name, v) in [(1, 9, 1i32), (6, 4, 45), (6, 5, 15), (6, 6, 4)] {
        unsafe { setsockopt(s.as_raw_fd(), level, name, &v, 4) };
    }
}
#[cfg(not(target_os = "linux"))]
fn keepalive(_: &TcpStream) {}

#[cfg(test)]
#[path = "relay_tests.rs"]
mod tests;
