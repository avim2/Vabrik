// odlink: Vabrik's encrypted link, shared by the PC app (src\nodes.rs, src\phone.rs) and the phone app (android\).
//
// Pairing: one side shows an 8-character code; the other types it. The code drives SPAKE2, whose key is the PSK of a
// Noise_XXpsk3 handshake, so a wrong code fails the handshake and cannot be guessed offline. Each side then pins the
// other's static key. Every later link is Noise_XX with both keys checked against the pinned ones. A message is JSON plus
// optional bytes, length-framed and chunked under the Noise 64 KB limit.
//
// The byte stream under Noise is a `Conn`: a direct TCP connection on the owner's LAN, or one through the owner's own
// relay (relay.rs), which only forwards these frames between the two devices and never holds a key: the Noise handshake
// and every message stay end to end.
pub mod relay;
pub mod seal;
pub use relay::{Relay, RelayInfo};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const NOISE_XX: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
pub const NOISE_PAIR: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
pub const PROLOGUE: &[u8] = b"open-desk node link v1";
pub const DEFAULT_PORT: u16 = 47610;
/// pairing codes: 8 characters without look-alikes (0/O, 1/I/L), shown as ABCD-EF23
pub const CODE_ALPHA: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// plaintext per Noise message (a transport message is at most 65535 bytes with its 16-byte tag)
pub const CHUNK: usize = 60000;
pub const MAX_MSG: usize = 512 << 20;
/// how long one write waits for the other side to take it; a link that moves nothing for this long is given up
pub const WRITE_MS: u64 = 30_000;
/// the first frame on a connection says what it is: pairing, a paired PC, a paired phone
pub const MODE_PAIR: &[u8] = b"P";
pub const MODE_NODE: &[u8] = b"N";
pub const MODE_PHONE: &[u8] = b"M";
const SPAKE_A: &[u8] = b"open-desk joiner";
const SPAKE_B: &[u8] = b"open-desk host";

// ---------------------------------------------------------------- small helpers
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{:02x}", x)).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}
pub fn sha256_hex(b: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(b))
}
/// what the owner compares on both screens: the first 128 bits of SHA-256 over the public key, in groups of four
pub fn fingerprint(public: &[u8]) -> String {
    let h = sha256_hex(public);
    h[..32].as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).to_uppercase()).collect::<Vec<_>>().join(" ")
}
pub fn node_id_of(public: &[u8]) -> String {
    format!("n{}", &sha256_hex(public)[..10])
}
/// a new X25519 static key pair (public, private)
pub fn keypair() -> (Vec<u8>, Vec<u8>) {
    let kp = snow::Builder::new(NOISE_XX.parse().unwrap()).generate_keypair().expect("key pair");
    (kp.public, kp.private)
}
fn rand_byte() -> u8 {
    let mut b = [0u8; 1];
    let _ = getrandom::fill(&mut b);
    b[0]
}
pub fn new_code() -> String {
    let n = CODE_ALPHA.len();
    let lim = (256 / n * n) as u8;
    let mut s = String::new();
    while s.len() < 8 {
        let b = rand_byte();
        if b < lim {
            s.push(CODE_ALPHA[b as usize % n] as char);
        }
    }
    s
}
pub fn fmt_code(c: &str) -> String {
    if c.len() == 8 { format!("{}-{}", &c[..4], &c[4..]) } else { c.to_string() }
}
pub fn norm_code(s: &str) -> Result<String, String> {
    let c: String = s.chars().filter(|c| !c.is_whitespace() && *c != '-').collect::<String>().to_uppercase();
    if c.len() != 8 || !c.bytes().all(|b| CODE_ALPHA.contains(&b)) {
        return Err("A pairing code is 8 letters and digits, like ABCD-EF23 (read it off the PC's My PCs page).".into());
    }
    Ok(c)
}

// ---------------------------------------------------------------- the byte stream under Noise
/// a two-way byte stream: a TCP connection, straight or through the relay
pub trait Conn: Read + Write + Send {
    fn try_clone_conn(&self) -> std::io::Result<Box<dyn Conn>>;
    fn shutdown_conn(&self);
    fn set_timeout_ms(&self, ms: Option<u64>);
    fn set_write_ms(&self, ms: u64);
}
/// end a connection for good, also under a thread that is waiting in a read or a write on it: that one fails at once
pub fn cut(s: &TcpStream) {
    let _ = s.shutdown(Shutdown::Both);
    // Windows lets a read or write that already waits go on waiting after a shutdown, as long as the other side does nothing
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawSocket;
        unsafe extern "system" {
            fn CancelIoEx(file: *mut std::ffi::c_void, overlapped: *mut std::ffi::c_void) -> i32;
        }
        unsafe { CancelIoEx(s.as_raw_socket() as *mut std::ffi::c_void, std::ptr::null_mut()) };
    }
}
impl Conn for TcpStream {
    fn try_clone_conn(&self) -> std::io::Result<Box<dyn Conn>> {
        Ok(Box::new(self.try_clone()?))
    }
    fn shutdown_conn(&self) {
        cut(self);
    }
    fn set_timeout_ms(&self, ms: Option<u64>) {
        let _ = self.set_read_timeout(ms.map(Duration::from_millis));
    }
    fn set_write_ms(&self, ms: u64) {
        let _ = self.set_write_timeout(Some(Duration::from_millis(ms)));
    }
}
impl Conn for Box<dyn Conn> {
    fn try_clone_conn(&self) -> std::io::Result<Box<dyn Conn>> {
        (**self).try_clone_conn()
    }
    fn shutdown_conn(&self) {
        (**self).shutdown_conn()
    }
    fn set_timeout_ms(&self, ms: Option<u64>) {
        (**self).set_timeout_ms(ms)
    }
    fn set_write_ms(&self, ms: u64) {
        (**self).set_write_ms(ms)
    }
}

pub fn write_frame<W: Write + ?Sized>(s: &mut W, b: &[u8]) -> Result<(), String> {
    if b.len() > 65535 {
        return Err("frame too large".into());
    }
    s.write_all(&(b.len() as u32).to_be_bytes()).and_then(|_| s.write_all(b)).and_then(|_| s.flush()).map_err(|e| format!("send failed: {}", e))
}
pub fn read_frame<R: Read + ?Sized>(s: &mut R) -> Result<Vec<u8>, String> {
    read_frame_max(s, 65535)
}
pub fn read_frame_max<R: Read + ?Sized>(s: &mut R, max: usize) -> Result<Vec<u8>, String> {
    let mut l = [0u8; 4];
    s.read_exact(&mut l).map_err(|e| format!("the other side closed the link ({})", e))?;
    let n = u32::from_be_bytes(l) as usize;
    if n > max {
        return Err("bad frame".into());
    }
    let mut b = vec![0u8; n];
    s.read_exact(&mut b).map_err(|e| format!("the other side closed the link ({})", e))?;
    Ok(b)
}

/// both handshakes: XX (paired devices; each side checks the other's static key against its pinned list) and XXpsk3
/// (pairing: the PSK is the SPAKE2 key from the code, so a wrong code fails the handshake)
pub fn noise_handshake<S: Read + Write + ?Sized>(s: &mut S, initiator: bool, private: &[u8], psk: Option<&[u8]>) -> Result<(snow::TransportState, Vec<u8>), String> {
    noise_handshake_as(s, initiator, private, psk, PROLOGUE)
}
/// `prologue` names the protocol: a handshake meant for the relay never fits a device, and the other way round
pub fn noise_handshake_as<S: Read + Write + ?Sized>(s: &mut S, initiator: bool, private: &[u8], psk: Option<&[u8]>, prologue: &[u8]) -> Result<(snow::TransportState, Vec<u8>), String> {
    let e = |x: snow::Error| format!("handshake failed: {}", x);
    let params = if psk.is_some() { NOISE_PAIR } else { NOISE_XX };
    let karr: [u8; 32] = match psk {
        Some(k) if k.len() >= 32 => k[..32].try_into().unwrap(),
        Some(_) => return Err("bad pairing key".into()),
        None => [0u8; 32],
    };
    let mut b = snow::Builder::new(params.parse().map_err(e)?).local_private_key(private).map_err(e)?.prologue(prologue).map_err(e)?;
    if psk.is_some() {
        b = b.psk(3, &karr).map_err(e)?;
    }
    let mut hs = if initiator { b.build_initiator() } else { b.build_responder() }.map_err(e)?;
    let mut buf = vec![0u8; 65535];
    let mut pl = vec![0u8; 65535];
    if initiator {
        let n = hs.write_message(&[], &mut buf).map_err(e)?;
        write_frame(s, &buf[..n])?;
        let f = read_frame(s)?;
        hs.read_message(&f, &mut pl).map_err(e)?;
        let n = hs.write_message(&[], &mut buf).map_err(e)?;
        write_frame(s, &buf[..n])?;
    } else {
        let f = read_frame(s)?;
        hs.read_message(&f, &mut pl).map_err(e)?;
        let n = hs.write_message(&[], &mut buf).map_err(e)?;
        write_frame(s, &buf[..n])?;
        let f = read_frame(s)?;
        hs.read_message(&f, &mut pl).map_err(e)?;
    }
    let remote = hs.get_remote_static().ok_or("no remote key")?.to_vec();
    Ok((hs.into_transport_mode().map_err(e)?, remote))
}

/// one encrypted link; a message is JSON plus optional bytes, split over as many Noise messages as needed
#[derive(Clone)]
pub struct Link {
    rd: Arc<Mutex<Box<dyn Conn>>>,
    wr: Arc<Mutex<Box<dyn Conn>>>,
    /// a handle only for closing: never held during a read or a write, so a stalled write cannot hold up a close
    sd: Arc<Mutex<Box<dyn Conn>>>,
    t: Arc<Mutex<snow::TransportState>>,
}
impl Link {
    pub fn new<C: Conn + 'static>(s: C, t: snow::TransportState) -> Result<Link, String> {
        let w = s.try_clone_conn().map_err(|e| e.to_string())?;
        let d = s.try_clone_conn().map_err(|e| e.to_string())?;
        w.set_write_ms(WRITE_MS);
        Ok(Link { rd: Arc::new(Mutex::new(Box::new(s))), wr: Arc::new(Mutex::new(w)), sd: Arc::new(Mutex::new(d)), t: Arc::new(Mutex::new(t)) })
    }
    pub fn send(&self, v: &Value, bin: &[u8]) -> Result<(), String> {
        let j = serde_json::to_vec(v).map_err(|e| e.to_string())?;
        let mut msg = Vec::with_capacity(4 + j.len() + bin.len());
        msg.extend_from_slice(&(j.len() as u32).to_be_bytes());
        msg.extend_from_slice(&j);
        msg.extend_from_slice(bin);
        let mut wr = self.wr.lock().unwrap_or_else(|e| e.into_inner());
        let chunks: Vec<&[u8]> = msg.chunks(CHUNK).collect();
        let k = chunks.len();
        let mut buf = vec![0u8; CHUNK + 64];
        for (i, c) in chunks.iter().enumerate() {
            let mut plain = Vec::with_capacity(c.len() + 1);
            plain.push(if i + 1 == k { 1 } else { 0 });
            plain.extend_from_slice(c);
            let n = self.t.lock().unwrap_or_else(|e| e.into_inner()).write_message(&plain, &mut buf).map_err(|e| format!("encrypt failed: {}", e))?;
            if let Err(e) = write_frame(&mut **wr, &buf[..n]) {
                // half a message may be on its way: nothing after it could be read
                self.close();
                return Err(e);
            }
        }
        Ok(())
    }
    pub fn recv(&self) -> Result<(Value, Vec<u8>), String> {
        self.recv_max(MAX_MSG)
    }
    pub fn recv_max(&self, max: usize) -> Result<(Value, Vec<u8>), String> {
        let mut rd = self.rd.lock().unwrap_or_else(|e| e.into_inner());
        let mut msg: Vec<u8> = vec![];
        let mut buf = vec![0u8; 65535];
        loop {
            let f = read_frame(&mut **rd)?;
            let n = self.t.lock().unwrap_or_else(|e| e.into_inner()).read_message(&f, &mut buf).map_err(|e| format!("decrypt failed: {}", e))?;
            if n == 0 {
                return Err("empty message".into());
            }
            msg.extend_from_slice(&buf[1..n]);
            if msg.len() > max {
                return Err("message too large".into());
            }
            if buf[0] == 1 {
                break;
            }
        }
        if msg.len() < 4 {
            return Err("short message".into());
        }
        let jl = u32::from_be_bytes([msg[0], msg[1], msg[2], msg[3]]) as usize;
        if 4 + jl > msg.len() {
            return Err("bad message".into());
        }
        let v: Value = serde_json::from_slice(&msg[4..4 + jl]).map_err(|e| format!("bad message: {}", e))?;
        Ok((v, msg[4 + jl..].to_vec()))
    }
    pub fn timeout(&self, ms: Option<u64>) {
        self.rd.lock().unwrap_or_else(|e| e.into_inner()).set_timeout_ms(ms);
    }
    /// returns at once, also while another thread waits in `send` or `recv`: those fail
    pub fn close(&self) {
        self.sd.lock().unwrap_or_else(|e| e.into_inner()).shutdown_conn();
    }
}

// ---------------------------------------------------------------- how a device reaches the PC
/// a way to the PC: its address on the LAN, or the owner's relay (same frames, the relay holds no key)
pub trait Dialer: Send + Sync {
    fn dial(&self) -> Result<Box<dyn Conn>, String>;
    fn label(&self) -> String;
}
/// a TCP connection straight to the PC's listening address (LAN)
pub struct Direct {
    pub addr: String,
}
impl Dialer for Direct {
    fn dial(&self) -> Result<Box<dyn Conn>, String> {
        let sa = self.addr.to_socket_addrs().map_err(|e| format!("bad address \"{}\": {}", self.addr, e))?.next().ok_or_else(|| format!("bad address \"{}\"", self.addr))?;
        let s = TcpStream::connect_timeout(&sa, Duration::from_millis(5000)).map_err(|e| format!("cannot reach {}: {}", self.addr, e))?;
        let _ = s.set_nodelay(true);
        let _ = s.set_read_timeout(Some(Duration::from_millis(15000)));
        Ok(Box::new(s))
    }
    fn label(&self) -> String {
        self.addr.clone()
    }
}
/// the LAN address, tried briefly because there is another way
pub struct Lan {
    pub addr: String,
}
impl Dialer for Lan {
    fn dial(&self) -> Result<Box<dyn Conn>, String> {
        let sa = self.addr.to_socket_addrs().map_err(|e| format!("bad address \"{}\": {}", self.addr, e))?.next().ok_or_else(|| format!("bad address \"{}\"", self.addr))?;
        let s = TcpStream::connect_timeout(&sa, Duration::from_millis(1200)).map_err(|e| format!("cannot reach {}: {}", self.addr, e))?;
        let _ = s.set_nodelay(true);
        let _ = s.set_read_timeout(Some(Duration::from_millis(4000)));
        Ok(Box::new(s))
    }
    fn label(&self) -> String {
        self.addr.clone()
    }
}

// ---------------------------------------------------------------- pairing (the side that types the code)
/// SPAKE2 with the typed code, then XXpsk3; sends `hello`, returns (the other side's public key, its reply)
pub fn pair_join(conn: Box<dyn Conn>, code: &str, private: &[u8], hello: &Value) -> Result<(Vec<u8>, Value), String> {
    use spake2::{Ed25519Group, Identity, Password, Spake2};
    let code = norm_code(code)?;
    let refused = REFUSED.to_string();
    let mut s = conn;
    write_frame(&mut s, MODE_PAIR)?;
    let (sp, m1) = Spake2::<Ed25519Group>::start_a(&Password::new(code.as_bytes()), &Identity::new(SPAKE_A), &Identity::new(SPAKE_B));
    write_frame(&mut s, &m1)?;
    let m2 = read_frame(&mut s).map_err(|_| refused.clone())?;
    let key = sp.finish(&m2).map_err(|_| refused.clone())?;
    let (t, remote) = noise_handshake(&mut s, true, private, Some(&key)).map_err(|_| refused.clone())?;
    let link = Link::new(s, t)?;
    link.send(hello, &[]).map_err(|_| refused.clone())?;
    let (r, _) = link.recv().map_err(|_| refused.clone())?;
    link.close();
    if r["ok"] != json!(true) {
        return Err(refusal(&r));
    }
    Ok((remote, r))
}
const REFUSED: &str = "Pairing refused: the code was wrong or has expired, or no code is showing on that PC.";
/// why the PC that showed the code said no: its own sentence if it gave one (an older one gives none)
pub fn refusal(r: &Value) -> String {
    let t: String = r["error"].as_str().unwrap_or("").chars().map(|c| if c.is_control() { ' ' } else { c }).take(300).collect();
    if t.trim().is_empty() { REFUSED.into() } else { t.trim().to_string() }
}
/// the host side's SPAKE2 messages (the PC that shows the code)
pub fn pair_host_spake(code: &str, m1: &[u8]) -> (Vec<u8>, Result<Vec<u8>, String>) {
    use spake2::{Ed25519Group, Identity, Password, Spake2};
    let (sp, m2) = Spake2::<Ed25519Group>::start_b(&Password::new(code.as_bytes()), &Identity::new(SPAKE_A), &Identity::new(SPAKE_B));
    (m2, sp.finish(m1).map_err(|_| "bad message".to_string()))
}

// ---------------------------------------------------------------- the phone's side of a link to its PC
/// the phone's identity (private half stays in the app's private storage)
#[derive(Clone)]
pub struct Keys {
    pub public: Vec<u8>,
    pub private: Vec<u8>,
}
/// what the phone keeps about its PC after pairing
#[derive(Clone, Debug, Default)]
pub struct PcPin {
    /// its address on the LAN; empty when only the relay is known
    pub addr: String,
    pub public: Vec<u8>,
    pub name: String,
    /// the owner's relay, as the PC told this phone over their encrypted link
    pub relay: Option<RelayInfo>,
}
impl PcPin {
    /// the ways to this PC, best first: the LAN, then the relay
    pub fn ways(&self, keys: &Keys) -> Vec<Box<dyn Dialer>> {
        let mut v: Vec<Box<dyn Dialer>> = vec![];
        match (&self.relay, self.addr.is_empty()) {
            (None, _) => v.push(Box::new(Direct { addr: self.addr.clone() })),
            (Some(_), false) => v.push(Box::new(Lan { addr: self.addr.clone() })),
            _ => {}
        }
        if let Some(r) = &self.relay {
            v.push(Box::new(Relay { info: r.clone(), pc: hex(&self.public), keys: Some(keys.clone()) }));
        }
        v
    }
    /// what the PC says about where it is (its hello, its pairing answer); true if something changed
    pub fn learn(&mut self, hello: &Value) -> bool {
        let old = (self.addr.clone(), self.relay.clone(), self.name.clone());
        if let Some(n) = hello["name"].as_str().filter(|n| !n.is_empty()) {
            self.name = n.to_string();
        }
        if let Some(a) = hello["addr"].as_str().filter(|a| !a.is_empty()) {
            self.addr = a.to_string();
        }
        if hello.get("relay").is_some() {
            self.relay = RelayInfo::from_json(&hello["relay"]);
        }
        old != (self.addr.clone(), self.relay.clone(), self.name.clone())
    }
    pub fn fp(&self) -> String {
        fingerprint(&self.public)
    }
}

/// pair this phone with a PC that shows a code; the result is pinned by the caller
pub fn phone_pair(d: &dyn Dialer, keys: &Keys, name: &str, code: &str) -> Result<PcPin, String> {
    control_pair(d, keys, name, "phone", code)
}
/// the same for any device that controls a desk: `form` is "phone" or "pc" (shown to the owner; both get the same permission set)
pub fn control_pair(d: &dyn Dialer, keys: &Keys, name: &str, form: &str, code: &str) -> Result<PcPin, String> {
    let conn = d.dial()?;
    let (remote, r) = pair_join(conn, code, &keys.private, &json!({"op": "hello", "name": name, "kind": "phone", "form": form, "addr": null}))?;
    let mut p = PcPin { addr: d.label(), public: remote, name: r["name"].as_str().unwrap_or("PC").to_string(), relay: None };
    p.learn(&r);
    Ok(p)
}
/// the same through the relay, from anywhere: the PC that shows a code now
pub fn phone_pair_relay(addr: &str, keys: &Keys, name: &str, code: &str) -> Result<PcPin, String> {
    control_pair_relay(addr, keys, name, "phone", code)
}
pub fn control_pair_relay(addr: &str, keys: &Keys, name: &str, form: &str, code: &str) -> Result<PcPin, String> {
    let d = Relay { info: RelayInfo { addr: relay::with_port(addr), ..Default::default() }, pc: String::new(), keys: None };
    let mut p = control_pair(&d, keys, name, form, code)?;
    if p.addr == d.label() {
        p.addr = String::new();
    }
    if p.relay.is_none() {
        return Err("Paired, but the PC did not say which relay it uses: pair on your home network instead.".into());
    }
    Ok(p)
}

type Pending = Arc<Mutex<HashMap<u64, Sender<Value>>>>;
/// one connection to the paired PC: requests (each answered by its `rid`) and the PC's pushes (`ev`)
pub struct PhoneSession {
    link: Link,
    pending: Pending,
    next: AtomicU64,
    alive: Arc<AtomicBool>,
    events: Mutex<Receiver<Value>>,
    pub hello: Value,
    /// how this link runs: the PC's address, or "relay <address>"
    pub via: String,
}
impl PhoneSession {
    /// the first way that leads to the paired PC (another device at the same address on a strange network does not count)
    pub fn connect_any(ways: &[Box<dyn Dialer>], keys: &Keys, pc: &PcPin, wake: Arc<dyn Fn() + Send + Sync>) -> Result<PhoneSession, String> {
        let mut why = vec![];
        for d in ways {
            match PhoneSession::connect(d.as_ref(), keys, pc, wake.clone()) {
                Ok(s) => return Ok(s),
                Err(e) => why.push(e),
            }
        }
        Err(why.join("\n"))
    }
    /// `wake` is called after every push (the app asks for a repaint)
    pub fn connect(d: &dyn Dialer, keys: &Keys, pc: &PcPin, wake: Arc<dyn Fn() + Send + Sync>) -> Result<PhoneSession, String> {
        let mut s = d.dial()?;
        write_frame(&mut s, MODE_PHONE)?;
        let (t, remote) = noise_handshake(&mut s, true, &keys.private, None)?;
        if remote != pc.public {
            s.shutdown_conn();
            return Err(format!("The PC at {} is not the paired {} (its key is different): refused.", d.label(), pc.name));
        }
        let link = Link::new(s, t)?;
        let (hello, _) = link.recv().map_err(|_| format!("{} closed the link.", pc.name))?;
        if hello["ok"] != json!(true) {
            link.close();
            return Err(format!("{} refused: {}", pc.name, hello["error"].as_str().unwrap_or("")));
        }
        link.timeout(None);
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let (tx, rx) = channel();
        let (l2, p2, a2) = (link.clone(), pending.clone(), alive.clone());
        std::thread::spawn(move || {
            while let Ok((v, _)) = l2.recv() {
                if let Some(rid) = v["rid"].as_u64() {
                    if let Some(t) = p2.lock().unwrap_or_else(|e| e.into_inner()).remove(&rid) {
                        let _ = t.send(v);
                    }
                } else if v["ev"].is_string() {
                    let _ = tx.send(v);
                    wake();
                }
            }
            a2.store(false, Ordering::SeqCst);
            // every waiting call fails at once
            p2.lock().unwrap_or_else(|e| e.into_inner()).clear();
            let _ = tx.send(json!({"ev": "closed"}));
            wake();
        });
        Ok(PhoneSession { link, pending, next: AtomicU64::new(1), alive, events: Mutex::new(rx), hello, via: d.label() })
    }
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
    /// the PC's next push, if one came ({"ev": "closed"} once the link ends)
    pub fn try_event(&self) -> Option<Value> {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).try_recv().ok()
    }
    pub fn next_event(&self, timeout_ms: u64) -> Option<Value> {
        self.events.lock().unwrap_or_else(|e| e.into_inner()).recv_timeout(Duration::from_millis(timeout_ms)).ok()
    }
    /// one request; Ok(the PC's answer) or Err(why)
    pub fn call(&self, op: &str, args: Value, timeout_ms: u64) -> Result<Value, String> {
        self.call_with(op, args, &[], timeout_ms)
    }
    /// ... with bytes beside it (a piece of a file)
    pub fn call_with(&self, op: &str, args: Value, bytes: &[u8], timeout_ms: u64) -> Result<Value, String> {
        if !self.alive() {
            return Err("not connected".into());
        }
        let rid = self.next.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = channel();
        self.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(rid, tx);
        // the arguments first: "op" and "rid" (the request id) are always this call's own
        let mut m = if args.is_object() { args } else { json!({}) };
        m["op"] = json!(op);
        m["rid"] = json!(rid);
        if let Err(e) = self.link.send(&m, bytes) {
            self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&rid);
            return Err(e);
        }
        match rx.recv_timeout(Duration::from_millis(timeout_ms)) {
            Ok(v) if v["ok"] == json!(true) => Ok(v),
            Ok(v) => Err(v["error"].as_str().unwrap_or("refused").to_string()),
            Err(_) => {
                self.pending.lock().unwrap_or_else(|e| e.into_inner()).remove(&rid);
                Err(if self.alive() { "no answer from the PC in time".into() } else { "the link to the PC closed".into() })
            }
        }
    }
    pub fn close(&self) {
        self.alive.store(false, Ordering::SeqCst);
        self.link.close();
    }
}
impl Drop for PhoneSession {
    fn drop(&mut self) {
        self.link.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn codes_and_fingerprints() {
        assert_eq!(norm_code("abcd-ef23").unwrap(), "ABCDEF23");
        assert!(norm_code("ABCD-EF20").is_err());
        let c = new_code();
        assert!(norm_code(&fmt_code(&c)).is_ok());
        // SHA-256("abc")
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(fingerprint(&[7u8; 32]).split(' ').count(), 8);
    }

    /// two ends of one link in this process
    fn pair() -> (Link, Link) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let (t, _) = noise_handshake(&mut s, false, &keypair().1, None).unwrap();
            Link::new(s, t).unwrap()
        });
        let mut c = TcpStream::connect(addr).unwrap();
        let (t, _) = noise_handshake(&mut c, true, &keypair().1, None).unwrap();
        (Link::new(c, t).unwrap(), h.join().unwrap())
    }

    /// the other side reads nothing, a send is stuck: a close must not wait for it, and it ends the send
    #[test]
    fn close_does_not_wait_for_a_stuck_send() {
        let (a, _b) = pair();
        let (a2, sending) = (a.clone(), Arc::new(AtomicBool::new(true)));
        let s2 = sending.clone();
        let h = std::thread::spawn(move || {
            let r = a2.send(&json!({"op": "x"}), &vec![0u8; 64 << 20]);
            s2.store(false, Ordering::SeqCst);
            r
        });
        std::thread::sleep(Duration::from_millis(700));
        assert!(sending.load(Ordering::SeqCst), "the send should be stuck");
        let t0 = std::time::Instant::now();
        a.close();
        assert!(t0.elapsed() < Duration::from_secs(1), "close took {:?}", t0.elapsed());
        assert!(h.join().unwrap().is_err());
        assert!(t0.elapsed() < Duration::from_secs(3), "the stuck send ended after {:?}", t0.elapsed());
        assert!(a.send(&json!({}), &[]).is_err());
    }

    /// the other side says nothing and does not go away either
    #[test]
    fn close_ends_a_waiting_read() {
        let (a, _b) = pair();
        let a2 = a.clone();
        let h = std::thread::spawn(move || a2.recv().is_err());
        std::thread::sleep(Duration::from_millis(500));
        assert!(!h.is_finished());
        a.close();
        let t0 = std::time::Instant::now();
        while !h.is_finished() && t0.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(h.is_finished(), "still reading");
        assert!(h.join().unwrap());
    }

    /// nobody closes anything: the send gives up by itself, and the link with it (half a message is no message)
    #[test]
    fn a_send_that_moves_nothing_gives_up() {
        let (a, b) = pair();
        a.wr.lock().unwrap().set_write_ms(1000);
        let t0 = std::time::Instant::now();
        assert!(a.send(&json!({"op": "x"}), &vec![0u8; 64 << 20]).is_err());
        assert!(t0.elapsed() < Duration::from_secs(10), "{:?}", t0.elapsed());
        assert!(b.recv().is_err());
    }

    #[test]
    fn the_reason_for_a_refusal() {
        assert_eq!(refusal(&json!({"ok": false})), REFUSED);
        assert_eq!(refusal(&json!({"ok": false, "error": "This code is\nfor a phone."})), "This code is for a phone.");
        assert!(refusal(&json!({"error": "x".repeat(5000)})).len() == 300);
    }

    #[test]
    fn pairing_then_link() {
        let (hp, hk) = keypair();
        let (jp, jk) = keypair();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let code = new_code();
        let c2 = code.clone();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            assert_eq!(read_frame(&mut s).unwrap(), MODE_PAIR);
            let m1 = read_frame(&mut s).unwrap();
            let (m2, key) = pair_host_spake(&c2, &m1);
            write_frame(&mut s, &m2).unwrap();
            let (t, remote) = noise_handshake(&mut s, false, &hk, Some(&key.unwrap())).unwrap();
            let link = Link::new(s, t).unwrap();
            let (hello, _) = link.recv().unwrap();
            link.send(&json!({"ok": true, "name": "PC"}), &[]).unwrap();
            (remote, hello)
        });
        let pin = phone_pair(&Direct { addr }, &Keys { public: jp.clone(), private: jk }, "Phone", &fmt_code(&code)).unwrap();
        let (remote, hello) = h.join().unwrap();
        assert_eq!(pin.public, hp);
        assert_eq!(remote, jp);
        assert_eq!(hello["kind"], json!("phone"));
    }
}
