// Multi-PC nodes. Each Vabrik can be a node: it has its own key pair, pairs
// with the owner's other PCs only through a short code shown on one and typed on the other (SPAKE2, so the code cannot be
// guessed offline), and then talks to them only over a mutually authenticated, encrypted link (Noise XX, both keys
// pinned at pairing). Nothing listens unless the owner turns it on, on one chosen address, never all interfaces. With the
// owner's own relay set up (relay\, odlink\src\relay.rs), this PC also keeps one outgoing connection to it, and paired
// devices reach it from anywhere; the link inside stays the same. A node
// advertises its local model cards, the cloud CLIs it is signed in to (names only), its load and its boundary. A role
// whose model is "<card> on <node>" runs there: Vabrik sends the project as a git bundle (logged in the egress view and
// scanned for secrets first), the node runs its own Pi in a copy made from it, every Pi event comes back here (approval
// cards, timeline, transcript), and the work returns as a branch for this PC's merge queue.
use crate::cards::{default_level, fit_level, levels_of};
use crate::core::{LiveKind, Shared, SpawnOpts};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

pub use odlink::{fingerprint, fmt_code, node_id_of, Link, DEFAULT_PORT};
use odlink::{hex, new_code, norm_code, read_frame, unhex, write_frame, NOISE_XX};
const CODE_TTL_MS: u64 = 5 * 60 * 1000;
const CODE_TRIES: u32 = 3;
/// a connection must show who it is within this time, however slowly it talks (pairing included)
const EARLY_MS: u64 = if cfg!(test) { 2_000 } else { 15_000 };
/// connections that have not shown who they are yet: in all, and from one address
const EARLY_MAX: usize = 64;
const EARLY_PER: usize = 8;
/// what a node passes from the owning PC to its Pi child: conversation and approval traffic only (no shell, no other RPC)
const PI_IN: [&str; 9] = ["prompt", "steer", "follow_up", "abort", "get_messages", "get_state", "get_session_stats", "extension_ui_response", "set_thinking_level"];

#[derive(Clone)]
pub struct Ident {
    pub id: String,
    pub name: String,
    pub public: Vec<u8>,
    private: Vec<u8>,
}

/// who a pairing code is for, chosen by the owner when it is shown: a device that controls this desk (a phone or another
/// PC), or a PC that shares its models. The device that types it never picks its own rights.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CodeFor {
    Control,
    Node,
}
impl CodeFor {
    fn word(self) -> &'static str {
        match self {
            CodeFor::Control => "control",
            CodeFor::Node => "node",
        }
    }
    fn text(self) -> &'static str {
        match self {
            CodeFor::Control => "a phone or PC that controls this desk",
            CodeFor::Node => "a PC that shares its models",
        }
    }
}
struct PairCode {
    /// each code shown has its own number: an attempt belongs to the code it started with, never to a later one
    id: u64,
    kind: CodeFor,
    code: String,
    until: u64,
    fails: u32,
}
impl PairCode {
    fn live(&self) -> bool {
        now_ms() < self.until && self.fails < CODE_TRIES
    }
}
/// a connection that has not shown who it is yet
struct Early {
    id: u64,
    from: String,
    until: u64,
    sock: TcpStream,
    /// the pairing code it is trying
    code: Option<u64>,
}
/// its place among them, given back when it has shown who it is or ends
pub(crate) struct EarlyPlace {
    be: Arc<Shared>,
    id: u64,
}
impl Drop for EarlyPlace {
    fn drop(&mut self) {
        self.be.nodes_st().early.retain(|e| e.id != self.id);
    }
}
/// an open link with a paired PC (made by either side), so that Remove can cut it
struct OpenLink {
    id: u64,
    peer: String,
    link: Link,
}
struct LinkPlace {
    be: Arc<Shared>,
    id: u64,
}
impl Drop for LinkPlace {
    fn drop(&mut self) {
        self.be.nodes_st().links.retain(|l| l.id != self.id);
    }
}

/// a remote run's result on the owning PC (filled by the link reader, taken by node_finish)
struct Waiting {
    rx: Receiver<Value>,
}

#[derive(Default)]
pub struct NodesState {
    ident: Option<Ident>,
    listen: Option<(SocketAddr, Arc<AtomicBool>)>,
    code: Option<PairCode>,
    /// peer id -> {online, info, error, at}
    pub cache: HashMap<String, Value>,
    waiting: HashMap<String, Waiting>,
    /// this PC as a node: runs it hosts now for paired PCs {sub, peer, from, role, card, pid, at}
    pub hosted: Vec<Value>,
    early: Vec<Early>,
    /// the thread that ends connections past their time runs (only while there are any)
    sweeper: bool,
    early_told: u64,
    links: Vec<OpenLink>,
    /// numbers for codes, connections and links
    seq: u64,
    log: Vec<Value>,
    addrs: Option<Vec<String>>,
    poller: bool,
    /// the running connection to the owner's relay: its stop flag and what it last said
    relay: Option<(Arc<AtomicBool>, odlink::relay::HostState)>,
    /// goes up whenever the paired devices change (the relay is told who may come through)
    rev: u64,
}
pub type NodesBox = Mutex<NodesState>;
impl NodesState {
    fn number(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }
    /// end the pairing attempts that use this code, except one
    fn cut_code(&self, code: u64, but: u64) {
        for e in self.early.iter().filter(|e| e.code == Some(code) && e.id != but) {
            odlink::cut(&e.sock);
        }
    }
}

fn ndir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("nodes")
}
fn sub_ok(s: &str) -> bool {
    (3..=40).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}
// ---------------------------------------------------------------- the wire (odlink): frames, Noise, messages
fn noise_handshake(s: &mut TcpStream, initiator: bool, me: &Ident, psk: Option<&[u8]>) -> Result<(snow::TransportState, Vec<u8>), String> {
    odlink::noise_handshake(s, initiator, &me.private, psk)
}

fn dial(addr: &str) -> Result<TcpStream, String> {
    let sa = addr.to_socket_addrs().map_err(|e| format!("bad address \"{}\": {}", addr, e))?.next().ok_or_else(|| format!("bad address \"{}\"", addr))?;
    let s = TcpStream::connect_timeout(&sa, Duration::from_millis(5000)).map_err(|e| format!("cannot reach {}: {}", addr, e))?;
    let _ = s.set_nodelay(true);
    let _ = s.set_read_timeout(Some(Duration::from_millis(15000)));
    Ok(s)
}

/// this PC's IPv4 addresses (read only; nothing is opened to find them)
fn local_addrs() -> Vec<String> {
    std::iter::once("127.0.0.1".to_string()).chain(crate::os::addrs()).collect()
}

/// the Pi lines the owning PC writes to a remote child: queued here, scanned and logged on the sender thread, then sent
enum Out {
    Line(String),
    Close,
}
struct RemoteWriter {
    tx: Sender<Out>,
    buf: Vec<u8>,
}
impl Write for RemoteWriter {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(b);
        while let Some(p) = self.buf.iter().position(|&c| c == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=p).collect();
            let s = String::from_utf8_lossy(&line).trim_end().to_string();
            if !s.is_empty() && self.tx.send(Out::Line(s)).is_err() {
                return Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "link closed"));
            }
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
impl Drop for RemoteWriter {
    fn drop(&mut self) {
        let _ = self.tx.send(Out::Close);
    }
}

/// every string inside `v`: the node's folder written as this PC's (approval cards show and match local paths)
fn rewrite_paths(v: &mut Value, from: &str, to: &str) {
    match v {
        Value::String(s) => {
            for f in [from.to_string(), from.replace('\\', "/")] {
                if !f.is_empty() && s.contains(&f) {
                    *s = s.replace(&f, to);
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rewrite_paths(x, from, to)),
        Value::Object(o) => o.values_mut().for_each(|x| rewrite_paths(x, from, to)),
        _ => {}
    }
}

/// what a paired PC says about itself, fit to be shown and used as names here: short single lines, card ids as a card file
/// may have them
fn clean_info(mut v: Value) -> Value {
    use crate::projects::one_line;
    if !v.is_object() {
        return json!({});
    }
    let line = |v: &Value, n: usize| one_line(&v.as_str().unwrap_or("").chars().filter(|c| !odd_char(*c)).collect::<String>(), n);
    v["name"] = json!(line(&v["name"], 40));
    if let Some(a) = v["cards"].as_array_mut() {
        a.retain(|k| crate::cards::name_ok(str_of(k, "id")) && str_of(k, "id").len() <= 100);
        a.truncate(200);
        for k in a.iter_mut() {
            let l = line(&k["label"], 60);
            k["label"] = if l.is_empty() { json!(line(&k["id"], 60)) } else { json!(l) };
        }
    }
    if let Some(a) = v["cloud"].as_array_mut() {
        a.truncate(10);
        a.iter_mut().for_each(|x| *x = json!(line(x, 40)));
    }
    if v["boundary"].is_object() {
        v["boundary"]["runsOn"] = json!(line(&v["boundary"]["runsOn"], 120));
    }
    v
}
/// characters that show nothing or turn the reading direction around
fn odd_char(c: char) -> bool {
    (c.is_control() && !c.is_whitespace()) || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// what the owning PC needs to start a role on a node
pub(crate) struct NodeStart<'a> {
    pub pid: &'a str,
    pub sub: &'a str,
    pub role: &'a str,
    pub card: &'a Value,
    /// this PC's side: the role's worktree (writer) or the project folder (reader)
    pub cwd: &'a Path,
    pub folder: &'a Path,
    pub base: &'a str,
    pub perm: &'a str,
    pub rules: &'a str,
    pub thinking: &'a str,
    pub kind: LiveKind,
}

/// how a model is named once more than one PC is in play: the PC first ("Tower · Glimmer")
pub(crate) fn on_pc(pc: &str, model: &str) -> String {
    format!("{} \u{b7} {}", pc, model)
}

/// "0.29.1" as (0, 29)
fn app_version(v: &str) -> (u32, u32) {
    let mut n = v.split('.').map(|x| x.parse().unwrap_or(0));
    (n.next().unwrap_or(0), n.next().unwrap_or(0))
}
impl Shared {
    /// the port on which this PC listens for the owner's other devices
    pub(crate) fn node_port(&self) -> Option<u16> {
        self.nodes_st().listen.as_ref().map(|l| l.0.port())
    }
    fn nodes_st(&self) -> MutexGuard<'_, NodesState> {
        self.nodes.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---------------------------------------------------------------- identity, settings, peers, log
    pub fn node_ident(&self) -> Ident {
        let mut n = self.nodes_st();
        if let Some(i) = &n.ident {
            return i.clone();
        }
        let f = ndir(&self.cfg).join("identity.json");
        // a damaged file goes back to its last good copy: a new identity would undo every pairing
        let i = crate::store::read_state(&f, |v| unhex(str_of(v, "private")).is_some())
            .and_then(|v| {
                let public = unhex(str_of(&v, "public"))?;
                let private = unhex(str_of(&v, "private"))?;
                (public.len() == 32 && private.len() == 32).then(|| Ident { id: node_id_of(&public), name: str_of(&v, "name").to_string(), public, private })
            })
            .unwrap_or_else(|| {
                let kp = snow::Builder::new(NOISE_XX.parse().unwrap()).generate_keypair().expect("key pair");
                let name = Some(crate::os::pc_name()).filter(|s| !s.is_empty()).unwrap_or_else(|| "This PC".into());
                let i = Ident { id: node_id_of(&kp.public), name, public: kp.public.clone(), private: kp.private.clone() };
                let _ = std::fs::create_dir_all(ndir(&self.cfg));
                let _ = write_json(&f, &json!({"id": i.id, "name": i.name, "public": hex(&i.public), "private": hex(&i.private), "created": now_ms(),
                    "note": "This PC's node key. The private half never leaves this file; removing the file makes a new identity (every pairing must be made again)."}));
                i
            });
        n.ident = Some(i.clone());
        i
    }
    pub fn node_set_name(&self, name: &str) -> Result<Value, String> {
        let name = crate::projects::one_line(name, 40);
        if name.is_empty() {
            return Err("Give this PC a name.".into());
        }
        let mut i = self.node_ident();
        i.name = name.clone();
        let f = ndir(&self.cfg).join("identity.json");
        if let Some(mut v) = read_json(&f) {
            v["name"] = json!(name);
            let _ = write_json(&f, &v);
        }
        self.nodes_st().ident = Some(i);
        self.names_changed();
        Ok(self.nodes_view())
    }
    pub(crate) fn settings(&self) -> Value {
        read_json(&ndir(&self.cfg).join("settings.json")).filter(Value::is_object).unwrap_or(json!({}))
    }
    fn save_settings(&self, f: impl FnOnce(&mut Value)) {
        let mut s = self.settings();
        f(&mut s);
        let _ = std::fs::create_dir_all(ndir(&self.cfg));
        let _ = write_json(&ndir(&self.cfg).join("settings.json"), &s);
    }
    /// every paired device: the owner's PCs and phones (`"kind": "phone"`; phone.rs)
    fn all_peers(&self) -> Vec<Value> {
        crate::store::read_state(&ndir(&self.cfg).join("peers.json"), Value::is_array).and_then(|v| v.as_array().cloned()).unwrap_or_default()
    }
    /// the paired PCs (a phone is never a node: it cannot take, send or advertise work)
    pub fn node_peers(&self) -> Vec<Value> {
        // the name shown for each: the owner's own name for it, else what it calls itself; two PCs never show the same one
        let mut used = vec![read_json(&ndir(&self.cfg).join("identity.json")).map(|v| str_of(&v, "name").to_lowercase()).unwrap_or_default()];
        let mut l: Vec<Value> = self.all_peers().into_iter().filter(|p| p["kind"] != json!("phone")).collect();
        for p in l.iter_mut() {
            let base = p["nick"].as_str().filter(|n| !n.is_empty()).unwrap_or(str_of(p, "name")).to_string();
            let mut name = base.clone();
            let mut n = 2;
            while used.contains(&name.to_lowercase()) {
                name = format!("{} ({})", base, n);
                n += 1;
            }
            used.push(name.to_lowercase());
            p["own"] = p["name"].clone();
            p["name"] = json!(name);
        }
        l
    }
    /// the owner's name for a paired PC or device; empty: back to the name it gives itself
    pub fn peer_rename(&self, id: &str, name: &str) -> Result<Value, String> {
        let name = crate::projects::one_line(name, 40);
        let taken = |n: &str| n.to_lowercase() == name.to_lowercase();
        if !name.is_empty() && (taken(&self.node_ident().name) || self.node_peers().iter().chain(self.phone_peers().iter()).any(|p| p["id"] != json!(id) && taken(str_of(p, "name")))) {
            return Err(format!("\"{}\" is already the name of another device.", name));
        }
        let mut hit = false;
        self.peers_edit(|p| {
            for x in p.iter_mut().filter(|x| x["id"] == json!(id)) {
                x["nick"] = json!(name);
                hit = true;
            }
        });
        if !hit {
            return Err("That device is not paired.".into());
        }
        self.names_changed();
        Ok(self.nodes_view())
    }
    /// a PC got another name: the model lists, rosters and connected devices show it
    fn names_changed(&self) {
        self.emit(json!({"t": "nodes"}));
        self.emit_projects();
    }
    /// more than one PC is in play (a paired one, or one that controls this desk), so a local model says which PC it runs on
    pub(crate) fn several_pcs(&self) -> bool {
        self.all_peers().iter().any(|p| p["kind"] != json!("phone") || p["form"] == json!("pc"))
    }
    /// the paired phones (controllers only; phone.rs)
    pub fn phone_peers(&self) -> Vec<Value> {
        let named = |mut p: Value| {
            p["own"] = p["name"].clone();
            if let Some(n) = p["nick"].as_str().filter(|n| !n.is_empty()).map(String::from) {
                p["name"] = json!(n);
            }
            p
        };
        self.all_peers().into_iter().filter(|p| p["kind"] == json!("phone")).map(named).collect()
    }
    /// the paired device with this key, read from the list as it is now: a controller, or a PC that shares models
    pub(crate) fn peer_by_key(&self, public: &str, controller: bool) -> Option<Value> {
        let l = if controller { self.phone_peers() } else { self.node_peers() };
        l.into_iter().find(|p| !public.is_empty() && p["public"] == json!(public))
    }
    pub(crate) fn phone_peers_drop(&self, id: &str) {
        self.peers_edit(|p| p.retain(|x| !(x["id"] == json!(id) && x["kind"] == json!("phone"))));
        self.peers_backup();
    }
    /// what was removed is in the last good copy as well: that one counts when the list is damaged, and would let it in again
    fn peers_backup(&self) {
        let f = ndir(&self.cfg).join("peers.json");
        let _g = self.nodes_st();
        if std::fs::copy(&f, crate::store::backup_of(&f)).is_err() {
            let _ = std::fs::remove_file(crate::store::backup_of(&f));
        }
    }
    /// a phone connected: when it was last seen
    pub(crate) fn peers_touch(&self, id: &str) {
        self.peers_edit(|p| {
            if let Some(x) = p.iter_mut().find(|x| x["id"] == json!(id)) {
                x["seen"] = json!(now_ms());
            }
        });
    }
    /// which version of the app a phone has (phone.rs)
    pub(crate) fn phone_app_keep(&self, id: &str, v: &str) {
        if self.all_peers().iter().any(|x| x["id"] == json!(id) && x["app"] != json!(v)) {
            self.peers_edit(|p| {
                if let Some(x) = p.iter_mut().find(|x| x["id"] == json!(id)) {
                    x["app"] = json!(v);
                }
            });
        }
    }
    /// a phone whose app is older than `v` (or never said how old it is)
    pub(crate) fn phone_app_before(&self, id: &str, v: (u32, u32)) -> bool {
        self.all_peers().iter().any(|x| x["id"] == json!(id) && x["kind"] == json!("phone") && app_version(str_of(x, "app")) < v)
    }
    fn peers_edit(&self, f: impl FnOnce(&mut Vec<Value>)) {
        let mut n = self.nodes_st();
        let mut p = self.all_peers();
        f(&mut p);
        let _ = std::fs::create_dir_all(ndir(&self.cfg));
        let _ = crate::store::save_state(&ndir(&self.cfg).join("peers.json"), &json!(p));
        n.rev += 1;
    }
    pub(crate) fn node_log(&self, kind: &str, text: String) {
        let e = json!({"at": now_ms(), "kind": kind, "text": text});
        {
            let mut n = self.nodes_st();
            n.log.push(e.clone());
            let k = n.log.len();
            if k > 200 {
                n.log.drain(..k - 200);
            }
        }
        self.emit(json!({"t": "nodes_log", "entry": e}));
        self.emit(json!({"t": "nodes"}));
    }

    /// the My PCs page: this PC, listening, the code on show, paired PCs with what each advertised last
    pub fn nodes_view(&self) -> Value {
        let me = self.node_ident();
        let st = self.settings();
        let (listen, code, cache, log, addrs, hosted) = {
            let n = self.nodes_st();
            (
                n.listen.as_ref().map(|(a, _)| a.to_string()),
                n.code.as_ref().filter(|c| c.live()).map(|c| json!({"code": fmt_code(&c.code), "until": c.until, "fails": c.fails, "for": c.kind.word(), "forText": c.kind.text()})),
                n.cache.clone(),
                n.log.iter().rev().take(40).cloned().collect::<Vec<_>>(),
                n.addrs.clone(),
                n.hosted.clone(),
            )
        };
        let addrs = addrs.unwrap_or_else(|| {
            let a = local_addrs();
            self.nodes_st().addrs = Some(a.clone());
            a
        });
        let peers: Vec<Value> = self
            .node_peers()
            .into_iter()
            .map(|p| {
                let c = cache.get(str_of(&p, "id")).cloned().unwrap_or(json!({}));
                json!({"id": p["id"], "name": p["name"], "own": p["own"], "nick": p["nick"], "fp": p["fp"], "addr": p["addr"], "pairedAt": p["pairedAt"], "online": c["online"] == json!(true),
                    "error": c["error"], "info": c["info"], "at": c["at"]})
            })
            .collect();
        // (it was left on and does not listen: the owner is told, and what it waits for)
        let (want, bind, port) = (st["listen"] == json!(true), str_of(&st, "bind"), st["port"].as_u64().unwrap_or(DEFAULT_PORT as u64));
        let why = (want && listen.is_none()).then(|| if addrs.iter().any(|a| a == bind) { format!("Perhaps another program has port {}. Another port stands under \"More options\".", port) } else { "This PC does not have that address now. To use the one it has, switch this off and on again.".into() });
        let phones: Vec<Value> = self
            .phone_peers()
            .into_iter()
            .map(|p| json!({"id": p["id"], "name": p["name"], "own": p["own"], "nick": p["nick"], "fp": p["fp"], "form": p["form"], "app": p["app"], "pairedAt": p["pairedAt"], "seen": p["seen"], "connected": self.phones.connected(str_of(&p, "id"))}))
            .collect();
        json!({"me": {"id": me.id, "name": me.name, "fp": fingerprint(&me.public)}, "phones": phones,
            "listen": {"on": listen.is_some(), "want": want, "why": why, "addr": listen, "bind": st["bind"], "port": port},
            "relay": self.relay_view(), "accept": st["accept"] != json!(false), "code": code, "peers": peers, "log": log, "addrs": addrs, "hosted": hosted})
    }

    // ---------------------------------------------------------------- the owner's relay (off until a setup line is pasted)
    fn relay_file(&self) -> PathBuf {
        ndir(&self.cfg).join("relay.json")
    }
    /// the relay set up here, if any, and whether it is switched on
    fn relay_cfg(&self) -> Option<(odlink::RelayInfo, bool)> {
        let v = read_json(&self.relay_file())?;
        let mut i = odlink::RelayInfo::from_json(&v)?;
        i.secret = unhex(str_of(&v, "secret")).filter(|s| s.len() == 32);
        i.secret.is_some().then_some((i, v["on"] != json!(false)))
    }
    fn relay_save(&self, i: &odlink::RelayInfo, on: bool) -> Result<(), String> {
        let _ = std::fs::create_dir_all(ndir(&self.cfg));
        write_json(&self.relay_file(), &json!({"addr": i.addr, "key": hex(&i.key), "secret": hex(i.secret.as_deref().unwrap_or(&[])), "on": on})).map_err(|e| format!("Could not save the relay: {}", e))
    }
    /// what the window shows; the secret never leaves relay.json
    fn relay_view(&self) -> Value {
        use odlink::relay::HostState::*;
        let Some((i, on)) = self.relay_cfg() else { return json!({"set": false}) };
        let (state, error) = match self.nodes_st().relay.as_ref().map(|r| r.1.clone()) {
            _ if !on => ("off", None),
            Some(Up) => ("up", None),
            Some(Down(e)) => ("down", Some(e)),
            _ => ("connecting", None),
        };
        json!({"set": true, "on": on, "addr": i.addr, "fp": i.fp(), "state": state, "error": error})
    }
    /// what a paired phone learns: the relay's address and key (null when there is none or it is off)
    fn relay_for_phone(&self) -> Value {
        self.relay_cfg().filter(|r| r.1).map(|r| r.0.for_phone()).unwrap_or(Value::Null)
    }
    /// where a phone on the same network finds this PC now
    fn listen_for_phone(&self) -> Value {
        self.nodes_st().listen.as_ref().filter(|l| !l.0.ip().is_loopback()).map(|l| json!(l.0.to_string())).unwrap_or(Value::Null)
    }
    pub(crate) fn whereabouts(&self) -> (Value, Value) {
        (self.relay_for_phone(), self.listen_for_phone())
    }
    pub fn relay_set(self: &Arc<Self>, line: &str) -> Result<Value, String> {
        let i = odlink::RelayInfo::parse(line)?;
        self.relay_save(&i, true)?;
        self.node_log("relay", format!("relay set: {} (key {})", i.addr, i.fp()));
        self.relay_start();
        Ok(self.nodes_view())
    }
    pub fn relay_on(self: &Arc<Self>, on: bool) -> Result<Value, String> {
        let (i, _) = self.relay_cfg().ok_or("No relay is set up.")?;
        self.relay_save(&i, on)?;
        self.relay_start();
        Ok(self.nodes_view())
    }
    pub fn relay_forget(&self) -> Value {
        self.relay_stop();
        let _ = std::fs::remove_file(self.relay_file());
        self.node_log("relay", "relay removed from this PC".into());
        self.nodes_view()
    }
    fn relay_stop(&self) {
        if let Some((stop, _)) = self.nodes_st().relay.take() {
            stop.store(true, Ordering::SeqCst);
        }
    }
    /// (re)connect to the relay if it is set up and on
    fn relay_start(self: &Arc<Self>) {
        self.relay_stop();
        let Some((info, true)) = self.relay_cfg() else {
            self.emit(json!({"t": "nodes"}));
            return;
        };
        let me = self.node_ident();
        let keys = odlink::Keys { public: me.public, private: me.private };
        let stop = Arc::new(AtomicBool::new(false));
        self.nodes_st().relay = Some((stop.clone(), odlink::relay::HostState::Connecting));
        let (a, b, c, addr) = (self.clone(), self.clone(), self.clone(), info.addr.clone());
        let cache: Mutex<(u64, Vec<String>)> = Mutex::new((u64::MAX, vec![]));
        let who = move || {
            let (rev, pair) = {
                let n = a.nodes_st();
                (n.rev, n.code.as_ref().is_some_and(|c| c.live()))
            };
            let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
            if c.0 != rev {
                *c = (rev, a.all_peers().iter().map(|p| str_of(p, "public").to_string()).collect());
            }
            (c.1.clone(), pair)
        };
        let s2 = stop.clone();
        let status = move |st: odlink::relay::HostState| {
            use odlink::relay::HostState::*;
            let old = {
                let mut n = c.nodes_st();
                // a replaced connection has nothing more to say
                match n.relay.as_mut() {
                    Some(r) if Arc::ptr_eq(&r.0, &s2) => std::mem::replace(&mut r.1, st.clone()),
                    _ => return,
                }
            };
            match (&old, &st) {
                (_, Up) => c.node_log("relay", format!("connected to your relay {}", addr)),
                (Up, Down(e)) => c.node_log("relay", format!("lost your relay {}: {}", addr, e)),
                (Down(x), Down(y)) if x == y => {}
                _ => c.emit(json!({"t": "nodes"})),
            }
        };
        std::thread::spawn(move || odlink::relay::host_agent(info, keys, stop, Arc::new(who), Arc::new(move |s, from| if let Some(p) = b.host_admit(&s, &from) { b.host_conn(s, from, p) }), Arc::new(status)));
    }

    // ---------------------------------------------------------------- listening (off by default, one address)
    pub fn node_listen(self: &Arc<Self>, bind: &str, port: u16) -> Result<Value, String> {
        let ip: IpAddr = bind.trim().parse().map_err(|_| format!("\"{}\" is not an IP address. Pick one of this PC's addresses (your LAN address, or 127.0.0.1).", bind.trim()))?;
        if ip.is_unspecified() {
            return Err("Listening on every interface (0.0.0.0 or ::) is refused: pick one address, your LAN address or 127.0.0.1.".into());
        }
        if ip.is_multicast() {
            return Err("That is a multicast address: pick one of this PC's own addresses.".into());
        }
        if port == 0 {
            return Err("Pick a port (1 to 65535).".into());
        }
        self.node_unlisten_inner(false);
        let l = TcpListener::bind(SocketAddr::new(ip, port)).map_err(|e| format!("Could not listen on {}:{}: {}", ip, port, e))?;
        let addr = l.local_addr().map_err(|e| e.to_string())?;
        l.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        self.nodes_st().listen = Some((addr, stop.clone()));
        self.save_settings(|s| {
            s["listen"] = json!(true);
            s["bind"] = json!(ip.to_string());
            s["port"] = json!(port);
        });
        let me = self.clone();
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) && !me.quitting.load(Ordering::SeqCst) {
                match l.accept() {
                    Ok((s, from)) => {
                        let _ = s.set_nonblocking(false);
                        let Some(place) = me.host_admit(&s, &from.ip().to_string()) else { continue };
                        let m2 = me.clone();
                        // no thread to be had (or no memory): this connection is dropped, Vabrik goes on
                        let _ = std::thread::Builder::new().spawn(move || m2.host_conn(s, from.to_string(), place));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(100)),
                }
            }
        });
        self.node_log("listen", format!("listening on {} (paired PCs only; everything else is refused)", addr));
        Ok(self.nodes_view())
    }
    pub fn node_unlisten(&self) -> Value {
        self.node_unlisten_inner(true);
        self.nodes_view()
    }
    fn node_unlisten_inner(&self, save: bool) {
        let old = self.nodes_st().listen.take();
        if let Some((a, stop)) = old {
            stop.store(true, Ordering::SeqCst);
            // the accept loop polls every 100 ms; the socket is closed when it ends
            std::thread::sleep(Duration::from_millis(250));
            if save {
                self.node_log("listen", format!("stopped listening on {}", a));
            }
        }
        if save {
            self.save_settings(|s| s["listen"] = json!(false));
        }
    }
    pub fn node_accept_set(&self, on: bool) -> Value {
        self.save_settings(|s| s["accept"] = json!(on));
        self.emit(json!({"t": "nodes"}));
        self.nodes_view()
    }

    /// a PC that just started, or came back into its network, may have had no address yet: what the owner left on goes on by itself
    fn listen_again(self: &Arc<Self>) {
        let st = self.settings();
        if st["listen"] == json!(true) && self.nodes_st().listen.is_none() {
            let _ = self.node_listen(str_of(&st, "bind"), st["port"].as_u64().unwrap_or(DEFAULT_PORT as u64) as u16);
        }
    }
    /// the app window: listen again if the owner left it on, and check the paired PCs every 30 s
    pub fn nodes_start(self: &Arc<Self>) {
        let st = self.settings();
        if st["listen"] == json!(true) {
            if let Err(e) = self.node_listen(str_of(&st, "bind"), st["port"].as_u64().unwrap_or(DEFAULT_PORT as u64) as u16) {
                self.node_log("listen", format!("could not listen again: {}", e));
            }
        }
        self.relay_start();
        {
            let mut n = self.nodes_st();
            if n.poller {
                return;
            }
            n.poller = true;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let mut next = 0u64;
            while !me.quitting.load(Ordering::SeqCst) {
                if now_ms() >= next {
                    if !me.node_peers().is_empty() {
                        me.nodes_refresh();
                    }
                    me.listen_again();
                    next = now_ms() + 30000;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }

    // ---------------------------------------------------------------- pairing (owner only: a code shown here, typed there)
    pub fn node_code_new(&self, kind: CodeFor) -> Value {
        let c = new_code();
        {
            let mut n = self.nodes_st();
            let id = n.number();
            if let Some(old) = n.code.replace(PairCode { id, kind, code: c, until: now_ms() + CODE_TTL_MS, fails: 0 }) {
                n.cut_code(old.id, 0);
            }
        }
        self.node_log("code", format!("a new pairing code is showing, for {} (5 minutes, one use, 3 wrong tries)", kind.text()));
        self.nodes_view()
    }
    /// the code is gone, and so is every attempt that was using it
    pub fn node_code_cancel(&self) -> Value {
        {
            let mut n = self.nodes_st();
            if let Some(old) = n.code.take() {
                n.cut_code(old.id, 0);
            }
        }
        self.emit(json!({"t": "nodes"}));
        self.nodes_view()
    }
    /// use the code up for the attempt `place`: true once, for the first that gets here while this same code still counts
    fn code_take(&self, id: u64, place: u64) -> bool {
        let mut n = self.nodes_st();
        let ok = n.code.as_ref().is_some_and(|c| c.id == id && c.live());
        if ok {
            n.code = None;
            n.cut_code(id, place);
        }
        ok
    }
    /// a wrong try against this code (never against a later one); true if it was the last one allowed
    fn code_failed(&self, id: u64) -> bool {
        let mut n = self.nodes_st();
        let Some(c) = n.code.as_mut().filter(|c| c.id == id) else { return false };
        c.fails += 1;
        let used = c.fails >= CODE_TRIES;
        if used {
            n.code = None;
        }
        used
    }
    /// the PC whose code was typed in: `addr` is where it listens
    pub fn node_pair(self: &Arc<Self>, addr: &str, code: &str) -> Result<Value, String> {
        use spake2::{Ed25519Group, Identity, Password, Spake2};
        let code = norm_code(code)?;
        let addr = addr.trim().to_string();
        let me = self.node_ident();
        // no address: the PC that shows a code on the owner's relay
        let mut s = if addr.is_empty() { self.relay_dial("")? } else { dial(&addr)? };
        write_frame(&mut s, b"P")?;
        let (sp, m1) = Spake2::<Ed25519Group>::start_a(&Password::new(code.as_bytes()), &Identity::new(b"open-desk joiner"), &Identity::new(b"open-desk host"));
        write_frame(&mut s, &m1)?;
        let refused = "Pairing refused: the code was wrong or has expired, or no code is showing on that PC.".to_string();
        let m2 = read_frame(&mut s).map_err(|_| refused.clone())?;
        let key = sp.finish(&m2).map_err(|_| refused.clone())?;
        let (t, remote) = noise_handshake(&mut s, true, &me, Some(&key)).map_err(|_| refused.clone())?;
        let link = Link::new(s, t)?;
        let my_addr = self.nodes_st().listen.as_ref().map(|(a, _)| a.to_string());
        link.send(&json!({"op": "hello", "name": me.name, "addr": my_addr}), &[]).map_err(|_| refused.clone())?;
        let (r, _) = link.recv().map_err(|_| refused.clone())?;
        link.close();
        if r["ok"] != json!(true) {
            return Err(odlink::refusal(&r));
        }
        let peer = json!({"id": node_id_of(&remote), "name": crate::projects::one_line(str_of(&r, "name"), 40), "public": hex(&remote), "fp": fingerprint(&remote),
            "addr": addr, "pairedAt": now_ms(), "by": "code typed here"});
        self.peers_edit(|p| {
            p.retain(|x| x["public"] != peer["public"]);
            p.push(peer.clone());
        });
        self.node_log("paired", format!("paired with {} ({}), key {}", str_of(&peer, "name"), addr, str_of(&peer, "fp")));
        let me2 = self.clone();
        std::thread::spawn(move || {
            me2.nodes_refresh();
        });
        Ok(peer)
    }
    /// a PC is no longer paired: its key goes, then every open link with it is cut and the work it has running here stops.
    /// `but` = the link that asked for it, which still gets its answer. Returns how many links and runs ended.
    fn node_drop(&self, id: &str, but: Option<u64>) -> (usize, usize) {
        self.peers_edit(|p| p.retain(|x| x["id"] != json!(id) || x["kind"] == json!("phone")));
        self.peers_backup();
        let pids: Vec<u64> = {
            let mut n = self.nodes_st();
            n.cache.remove(id);
            n.hosted.iter().filter(|h| h["peer"] == json!(id)).filter_map(|h| h["pid"].as_u64()).collect()
        };
        let cut = self.links_cut(id, but);
        for p in &pids {
            kill_tree(*p as u32);
        }
        (cut, pids.len())
    }
    /// close every open link with this PC, except one
    fn links_cut(&self, id: &str, but: Option<u64>) -> usize {
        let mut cut = vec![];
        self.nodes_st().links.retain(|l| {
            let go = l.peer == id && Some(l.id) != but;
            if go {
                cut.push(l.link.clone());
            }
            !go
        });
        // without the lock: nothing else waits while they close
        for l in &cut {
            l.close();
        }
        cut.len()
    }
    /// `link` is an open link with the PC `peer` from now until the returned place is dropped
    fn link_add(self: &Arc<Self>, peer: &str, link: &Link) -> LinkPlace {
        let mut n = self.nodes_st();
        let id = n.number();
        n.links.push(OpenLink { id, peer: peer.into(), link: link.clone() });
        LinkPlace { be: self.clone(), id }
    }
    /// remove a paired PC: its key is no longer accepted here, and it is told to drop this PC too (when it can be reached)
    pub fn node_remove(&self, id: &str) -> Result<Value, String> {
        let peer = self.node_peers().into_iter().find(|p| p["id"] == json!(id)).ok_or("That PC is not paired.")?;
        // here first: that PC may be off, or slow, or not want to go
        let (cut, runs) = self.node_drop(id, None);
        self.node_log("removed", format!("removed {} ({}): its key is refused from now on{}{}", str_of(&peer, "name"), str_of(&peer, "fp"), if cut > 0 { "; its open links were cut" } else { "" }, if runs > 0 { "; its work here was stopped" } else { "" }));
        let told = self.node_connect(&peer).and_then(|l| {
            l.send(&json!({"op": "revoke"}), &[])?;
            let _ = l.recv();
            l.close();
            Ok(())
        });
        if told.is_ok() {
            self.node_log("removed", format!("{} was told and dropped this PC too", str_of(&peer, "name")));
        }
        Ok(self.nodes_view())
    }

    // ---------------------------------------------------------------- the owning PC's side of a link
    /// a stream to a PC through the owner's relay: `public` is its key; empty = the one that shows a pairing code
    fn relay_dial(&self, public: &str) -> Result<TcpStream, String> {
        let (info, on) = self.relay_cfg().ok_or("Type the other PC's address, or set up your relay first.")?;
        if !on {
            return Err("Your relay is switched off.".into());
        }
        let me = self.node_ident();
        odlink::Relay { info, pc: public.to_string(), keys: Some(odlink::Keys { public: me.public, private: me.private }) }.dial_tcp()
    }
    /// straight to the PC's address, else through the relay
    pub(crate) fn node_connect(&self, peer: &Value) -> Result<Link, String> {
        let addr = str_of(peer, "addr");
        let relay = self.relay_cfg().map(|r| r.1).unwrap_or(false);
        if addr.is_empty() && !relay {
            return Err(format!("{} has not said where it listens: turn listening on there and pair from this PC, or set up your relay on both.", str_of(peer, "name")));
        }
        let direct = if addr.is_empty() { Err(String::new()) } else { dial(addr).and_then(|s| self.node_open(s, addr, peer)) };
        match direct {
            Ok(l) => Ok(l),
            Err(e) if !relay => Err(e),
            Err(e) => self.relay_dial(str_of(peer, "public")).and_then(|s| self.node_open(s, "your relay", peer)).map_err(|r| if e.is_empty() { r } else { format!("{}; {}", e, r) }),
        }
    }
    fn node_open(&self, mut s: TcpStream, addr: &str, peer: &Value) -> Result<Link, String> {
        let me = self.node_ident();
        write_frame(&mut s, b"N")?;
        let (t, remote) = noise_handshake(&mut s, true, &me, None)?;
        if hex(&remote) != str_of(peer, "public") {
            return Err(format!("The PC at {} is not the paired {} (its key is different): refused.", addr, str_of(peer, "name")));
        }
        let link = Link::new(s, t)?;
        let (r, _) = link.recv().map_err(|_| format!("{} closed the link.", str_of(peer, "name")))?;
        if r["ok"] != json!(true) {
            link.close();
            return Err(format!("{} refused: {}", str_of(peer, "name"), str_of(&r, "error")));
        }
        Ok(link)
    }
    pub(crate) fn node_fetch_info(&self, peer: &Value) -> Result<Value, String> {
        let l = self.node_connect(peer)?;
        l.send(&json!({"op": "info"}), &[])?;
        let (v, _) = l.recv()?;
        l.close();
        let v = clean_info(v);
        // it was renamed there since
        let now = str_of(&v, "name").to_string();
        if !now.is_empty() && peer["own"].is_string() && peer["own"] != json!(now) {
            self.peers_edit(|p| p.iter_mut().filter(|x| x["id"] == peer["id"]).for_each(|x| x["name"] = json!(now)));
        }
        Ok(v)
    }
    /// the addresses this PC has are looked up once (another program is started for it): anew when the owner opens the page or asks
    pub fn addrs_anew(&self) {
        self.nodes_st().addrs = None;
    }
    /// ask every paired PC what it has now (models, load, boundary)
    pub fn nodes_refresh(&self) -> Value {
        for p in self.node_peers() {
            let id = str_of(&p, "id").to_string();
            let r = self.node_fetch_info(&p);
            let mut n = self.nodes_st();
            let old = n.cache.get(&id).cloned().unwrap_or(json!({}));
            let v = match r {
                Ok(info) => json!({"online": true, "info": info, "at": now_ms()}),
                Err(e) => json!({"online": false, "info": old["info"], "error": e, "at": now_ms()}),
            };
            n.cache.insert(id, v);
        }
        self.emit(json!({"t": "nodes"}));
        self.nodes_view()
    }
    /// a role's node can take work now (asked live, a few seconds at most)
    pub(crate) fn node_available(&self, card: &Value) -> Result<(), String> {
        let nid = str_of(card, "node");
        let peer = self.node_peers().into_iter().find(|p| p["id"] == json!(nid)).ok_or("that PC is no longer paired")?;
        let r = self.node_fetch_info(&peer);
        let (was, res) = {
            let mut n = self.nodes_st();
            let old = n.cache.get(nid).cloned().unwrap_or(json!({}));
            let was = old["online"] == json!(true);
            let res = match r {
                Ok(info) => {
                    let ok = info["boundary"]["acceptsWork"] != json!(false);
                    let has = info["cards"].as_array().map(|a| a.iter().any(|k| k["id"] == card["remoteCard"])).unwrap_or(false);
                    n.cache.insert(nid.to_string(), json!({"online": true, "info": info, "at": now_ms()}));
                    if !ok {
                        Err(format!("{} does not take work from other PCs now", str_of(&peer, "name")))
                    } else if !has {
                        Err(format!("{} no longer has that model", str_of(&peer, "name")))
                    } else {
                        Ok(())
                    }
                }
                Err(e) => {
                    n.cache.insert(nid.to_string(), json!({"online": false, "info": old["info"], "error": e, "at": now_ms()}));
                    Err(e)
                }
            };
            (was, res)
        };
        // the model lists and the My PCs page follow a change of state
        let now_on = self.nodes_st().cache.get(nid).map(|c| c["online"] == json!(true)).unwrap_or(false);
        if was != now_on {
            self.emit(json!({"t": "nodes"}));
        }
        res
    }

    /// every paired PC's advertised local models, as catalogue entries ("<card>@<node id>", label "<PC> · <card>")
    pub(crate) fn node_models(&self) -> Vec<Value> {
        let cache = self.nodes_st().cache.clone();
        let mut out = vec![];
        for p in self.node_peers() {
            let id = str_of(&p, "id").to_string();
            let Some(c) = cache.get(&id) else { continue };
            let info = &c["info"];
            let online = c["online"] == json!(true) && info["boundary"]["acceptsWork"] != json!(false);
            let name = str_of(&p, "name").to_string();
            for k in info["cards"].as_array().cloned().unwrap_or_default() {
                let pseudo = json!({"api": k["api"]});
                out.push(json!({"provider": "node", "id": format!("{}@{}", str_of(&k, "id"), id), "label": on_pc(&name, str_of(&k, "label")),
                    "enabled": online, "badge": "node", "providerName": name, "node": id, "nodeName": name, "remoteCard": k["id"],
                    "note": if online { Value::Null } else { json!("offline") }, "levels": levels_of(Some(&pseudo)), "effortDefault": default_level(Some(&pseudo)),
                    "sizeBytes": k["sizeBytes"], "ctx": k["ctx"], "tps": k["tps"], "load": info["load"]}));
            }
        }
        out
    }
    /// the card behind "<card>@<node id>": what the node advertised last (never its endpoints or files)
    pub(crate) fn node_card(&self, id: &str) -> Option<Value> {
        let (card, nid) = id.rsplit_once('@')?;
        let p = self.node_peers().into_iter().find(|p| p["id"] == json!(nid))?;
        let c = self.nodes_st().cache.get(nid).cloned().unwrap_or(json!({}));
        // a paired PC not heard from yet (e.g. just after a restart) still names its role's model; whether it can take
        // work is asked live when the role runs
        let k = match c["info"]["cards"].as_array() {
            Some(a) => a.iter().find(|k| k["id"] == json!(card))?.clone(),
            None => json!({"id": card, "label": card, "api": {}}),
        };
        Some(json!({"id": id, "provider": "node", "kind": "node", "label": on_pc(str_of(&p, "name"), str_of(&k, "label")), "node": nid, "nodeName": p["name"],
            "remoteCard": card, "api": k["api"], "online": c["online"] == json!(true)}))
    }

    // ---------------------------------------------------------------- what this PC advertises
    pub fn node_info(&self) -> Value {
        let me = self.node_ident();
        let cards: Vec<Value> = crate::cards::talking_cards(&self.cfg.cards, self.cfg.test_mode)
            .into_iter()
            .filter(|c| c["valid"] == json!(true))
            .map(|c| {
                let size: u64 = crate::sched::card_files(&self.cfg.llm_root, &c).iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
                let measured: serde_json::Map<String, Value> = c["measured"].as_object().map(|o| o.iter().filter(|(_, v)| v.is_number()).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
                let tps = ["tps", "tokPerSec", "genTps", "tokensPerSecond"].iter().find_map(|k| measured.get(*k).cloned()).unwrap_or(Value::Null);
                let a = &c["api"];
                json!({"id": c["id"], "label": c["label"], "kind": c["kind"], "sizeBytes": size, "ctx": a["contextWindow"], "tps": tps, "measured": measured,
                    "api": {"contextWindow": a["contextWindow"], "reasoning": a["reasoning"], "thinkingLevels": levels_of(Some(&c)), "effortDefault": a["effortDefault"]}})
            })
            .collect();
        // cloud CLIs this PC is signed in to: names only (never an account, token or key)
        let mut cloud = vec![];
        if self.claude_status()["state"] == json!("signed-in") {
            cloud.push("Claude");
        }
        if self.gemini_status()["state"] == json!("signed-in") {
            cloud.push("Gemini");
        }
        if self.codex_status()["state"] == json!("signed-in") {
            cloud.push("Codex");
        }
        if self.devin_status()["state"] == json!("signed-in") {
            cloud.push("Devin");
        }
        let (loaded, phase) = {
            let c = self.lock();
            (c.model.card_id.clone(), c.model.phase.clone())
        };
        let runs = self.nodes_st().hosted.len();
        let accept = self.settings()["accept"] != json!(false);
        json!({"v": 1, "id": me.id, "name": me.name, "fp": fingerprint(&me.public), "cards": cards, "cloud": cloud,
            "load": {"busy": runs > 0 || matches!(phase.as_str(), "starting" | "loading"), "runs": runs, "loaded": loaded, "phase": phase},
            "boundary": {"acceptsWork": accept, "runsOn": "this PC's local models only (never a cloud model)", "keeps": "nothing: each run's copy and transcript are removed when it ends"}})
    }

    // ---------------------------------------------------------------- this PC as a node: one connection
    /// a place among the connections that have not shown who they are; None = too many of them, this one is dropped
    fn host_admit(self: &Arc<Self>, s: &TcpStream, from: &str) -> Option<EarlyPlace> {
        let sock = s.try_clone().ok()?;
        let told = {
            let mut n = self.nodes_st();
            if n.early.len() < EARLY_MAX && n.early.iter().filter(|e| e.from == from).count() < EARLY_PER {
                if !n.sweeper {
                    let me = self.clone();
                    n.sweeper = std::thread::Builder::new().spawn(move || me.early_sweep()).is_ok();
                }
                // without the sweeper nothing would end it in time
                if !n.sweeper {
                    return None;
                }
                let id = n.number();
                n.early.push(Early { id, from: from.into(), until: now_ms() + EARLY_MS, sock, code: None });
                return Some(EarlyPlace { be: self.clone(), id });
            }
            // said once a minute, however many there are
            let now = now_ms();
            now >= n.early_told + 60_000 && {
                n.early_told = now;
                true
            }
        };
        if told {
            self.node_log("refused", format!("refused a connection from {}: too many at once that do not say who they are", from));
        }
        None
    }
    /// ends the connections whose time is over; runs while there are any
    fn early_sweep(&self) {
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let mut n = self.nodes_st();
            if n.early.is_empty() {
                n.sweeper = false;
                return;
            }
            let now = now_ms();
            for e in n.early.iter().filter(|e| now >= e.until) {
                odlink::cut(&e.sock);
            }
        }
    }
    fn host_conn(self: &Arc<Self>, mut s: TcpStream, from: String, place: EarlyPlace) {
        let _ = s.set_nodelay(true);
        let _ = s.set_read_timeout(Some(Duration::from_millis(10000)));
        let _ = s.set_write_timeout(Some(Duration::from_millis(10000)));
        let Ok(mode) = read_frame(&mut s) else { return };
        match mode.as_slice() {
            b"P" => self.host_pair(s, from, place),
            b"M" => self.host_phone_conn(s, from, place),
            b"N" => self.host_node(s, from, place),
            _ => self.node_log("refused", format!("refused a connection from {}: not Vabrik", from)),
        }
    }
    fn host_pair(self: &Arc<Self>, mut s: TcpStream, from: String, place: EarlyPlace) {
        use spake2::{Ed25519Group, Identity, Password, Spake2};
        // the code on show now: this attempt belongs to it and ends with it
        let code = {
            let mut n = self.nodes_st();
            if n.code.as_ref().is_some_and(|c| !c.live()) {
                n.code = None;
            }
            let c = n.code.as_ref().map(|c| (c.id, c.kind, c.code.clone()));
            if let (Some(c), Some(e)) = (&c, n.early.iter_mut().find(|e| e.id == place.id)) {
                e.code = Some(c.0);
            }
            c
        };
        let Some((code_id, kind, code)) = code else {
            self.node_log("refused", format!("refused a pairing attempt from {}: no code is showing here", from));
            return;
        };
        let Ok(m1) = read_frame(&mut s) else { return };
        let (sp, m2) = Spake2::<Ed25519Group>::start_b(&Password::new(code.as_bytes()), &Identity::new(b"open-desk joiner"), &Identity::new(b"open-desk host"));
        if write_frame(&mut s, &m2).is_err() {
            return;
        }
        let me = self.node_ident();
        let hs = sp.finish(&m1).map_err(|_| "bad message".to_string()).and_then(|key| noise_handshake(&mut s, false, &me, Some(&key)));
        let (t, remote) = match hs {
            Ok(x) => x,
            Err(_) => {
                let burned = self.code_failed(code_id);
                self.node_log("refused", format!("refused a pairing attempt from {}: wrong code{}", from, if burned { "; the code is used up after 3 wrong tries" } else { "" }));
                return;
            }
        };
        let Ok(link) = Link::new(s, t) else { return };
        // a name and an address: nothing long is taken from a device that is not paired yet
        let Ok((hello, _)) = link.recv_max(64 * 1024) else { return };
        let no = |log: String, why: String| {
            let _ = link.send(&json!({"ok": false, "error": why}), &[]);
            self.node_log("refused", format!("refused a pairing attempt from {}: {}", from, log));
        };
        let asks = if hello["kind"] == json!("phone") { CodeFor::Control } else { CodeFor::Node };
        if asks != kind {
            // the code stays: the owner chose what it is for, and the right device can still use it
            return no(
                format!("the code is for {}, and {} typed it", kind.text(), asks.text()),
                format!("Pairing refused: that code is for {}. On the PC that shows it, show a code for {} and type that one.", kind.text(), asks.text()),
            );
        }
        // one code, one pairing: of two devices that typed it at the same time, the first
        if !self.code_take(code_id, place.id) {
            return no("the code was used or cancelled meanwhile".into(), "Pairing refused: that code was used or cancelled in the meantime. Show a new one.".into());
        }
        let name = crate::projects::one_line(str_of(&hello, "name"), 40);
        let peer = json!({"id": node_id_of(&remote), "name": if name.is_empty() { "a PC".to_string() } else { name }, "public": hex(&remote), "fp": fingerprint(&remote),
            "addr": hello["addr"].as_str().unwrap_or(""), "pairedAt": now_ms(), "by": "code shown here", "kind": if kind == CodeFor::Control { "phone" } else { "pc" },
            // a controller is a phone or another PC: same rights, only the word shown differs
            "form": if kind == CodeFor::Control && hello["form"] == json!("pc") { "pc" } else { "" }});
        let mut other = false;
        self.peers_edit(|p| {
            other = p.iter().any(|x| x["public"] == peer["public"] && (x["kind"] == json!("phone")) != (kind == CodeFor::Control));
            p.retain(|x| x["public"] != peer["public"]);
            p.push(peer.clone());
        });
        drop(place);
        // paired before as the other kind: what it has open under those rights ends
        if other {
            self.phones.cut(str_of(&peer, "id"));
            self.links_cut(str_of(&peer, "id"), None);
        }
        let (relay, addr) = self.whereabouts();
        let _ = link.send(&json!({"ok": true, "id": me.id, "name": me.name, "relay": relay, "addr": addr}), &[]);
        self.node_log("paired", format!("paired with {}{} (from {}), key {}", if peer["form"] == json!("pc") { "a PC that controls this desk, " } else if peer["kind"] == json!("phone") { "the phone " } else { "" }, str_of(&peer, "name"), from, str_of(&peer, "fp")));
    }
    /// a phone's link (first frame "M"): Noise XX, then phone.rs serves it if its key is a pinned phone's
    fn host_phone_conn(self: &Arc<Self>, mut s: TcpStream, from: String, place: EarlyPlace) {
        let me = self.node_ident();
        match noise_handshake(&mut s, false, &me, None) {
            Ok((t, remote)) => {
                if let Ok(link) = Link::new(s, t) {
                    self.phone_serve(link, &remote, from, place);
                }
            }
            Err(_) => self.node_log("refused", format!("refused a connection from {}: its handshake failed", from)),
        }
    }
    fn host_node(self: &Arc<Self>, mut s: TcpStream, from: String, place: EarlyPlace) {
        let me = self.node_ident();
        let (t, remote) = match noise_handshake(&mut s, false, &me, None) {
            Ok(x) => x,
            Err(_) => {
                self.node_log("refused", format!("refused a connection from {}: its handshake failed", from));
                return;
            }
        };
        let Ok(link) = Link::new(s, t) else { return };
        let pk = hex(&remote);
        // on the list of open links first, then looked up: a Remove in between finds the link, or this finds it removed
        let open = self.link_add(&node_id_of(&remote), &link);
        let Some(peer) = self.peer_by_key(&pk, false) else {
            let _ = link.send(&json!({"ok": false, "error": "this PC is not paired with yours (or the pairing was removed); pair again with a code"}), &[]);
            link.close();
            self.node_log("refused", format!("refused an unpaired PC from {} (key {})", from, fingerprint(&remote)));
            return;
        };
        drop(place);
        if link.send(&json!({"ok": true, "id": me.id, "name": me.name}), &[]).is_err() {
            return;
        }
        link.timeout(Some(60000));
        while let Ok((req, bin)) = link.recv() {
            // asked again for every request: the pairing may be gone since the last one
            if self.peer_by_key(&pk, false).is_none() {
                link.close();
                return;
            }
            match str_of(&req, "op") {
                "info" => {
                    if link.send(&self.node_info(), &[]).is_err() {
                        return;
                    }
                }
                "revoke" => {
                    self.node_drop(str_of(&peer, "id"), Some(open.id));
                    let _ = link.send(&json!({"ok": true}), &[]);
                    self.node_log("removed", format!("{} removed this PC: its key is refused here too", str_of(&peer, "name")));
                    return;
                }
                "run" => {
                    if let Err(e) = self.host_run(&link, &peer, &req, &bin) {
                        let _ = link.send(&json!({"ok": false, "error": e}), &[]);
                        self.node_log("run", format!("refused work from {}: {}", str_of(&peer, "name"), e));
                    }
                    link.close();
                    return;
                }
                _ => {
                    let _ = link.send(&json!({"ok": false, "error": "unknown request"}), &[]);
                }
            }
        }
    }

    /// a paired PC's role on this PC: its copy from the bundle, its Pi child (this PC's local card), every Pi line back to
    /// the owning PC, only conversation and approval lines in; at the end its commit comes back as a bundle and the copy goes
    fn host_run(self: &Arc<Self>, link: &Link, peer: &Value, req: &Value, bin: &[u8]) -> Result<(), String> {
        let pk = str_of(peer, "public").to_string();
        let may = || {
            if self.peer_by_key(&pk, false).is_none() {
                return Err("this PC is not paired with yours any more".to_string());
            }
            if self.settings()["accept"] == json!(false) {
                return Err("this PC does not take work from other PCs now".to_string());
            }
            Ok(())
        };
        may()?;
        let sub = str_of(req, "sub").to_string();
        if !sub_ok(&sub) {
            return Err("bad run id".into());
        }
        let card = crate::cards::talking_cards(&self.cfg.cards, self.cfg.test_mode).into_iter().find(|c| c["id"] == req["card"] && c["valid"] == json!(true)).ok_or_else(|| format!("no model card \"{}\" on this PC", str_of(req, "card")))?;
        let perm = str_of(req, "perm").to_string();
        if !crate::projects::PERMS.contains(&perm.as_str()) {
            return Err("bad permission".into());
        }
        let writer = perm != "read";
        // what the role may do is decided here too, from its permission (whatever the request says)
        let tools = match perm.as_str() {
            "write" => "read,grep,find,ls,edit,write,run_tests",
            "run" => "read,grep,find,ls,edit,write,bash,run_tests",
            _ => "read,grep,find,ls,run_tests",
        };
        let base = str_of(req, "base").to_string();
        if base.len() != 40 || !base.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err("bad base commit".into());
        }
        let pdir = str_of(peer, "id").to_string();
        let work = ndir(&self.cfg).join("work").join(&pdir).join(&sub);
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let clean = |w: &Path| {
            let _ = std::fs::remove_dir_all(w);
        };
        let bf = work.join("in.bundle");
        std::fs::write(&bf, bin).map_err(|e| e.to_string())?;
        let repo = work.join("repo");
        let g = |args: &[&str], d: &Path| crate::chain::git(&self.cfg, args, d);
        let setup = (|| -> Result<(), String> {
            g(&["init", "-q", &repo.to_string_lossy()], &work)?;
            g(&["fetch", "-q", &bf.to_string_lossy(), &format!("refs/od/nb-{}:refs/heads/od-base", sub)], &repo)?;
            let head = String::from_utf8_lossy(&g(&["rev-parse", "od-base"], &repo)?).trim().to_string();
            if head != base {
                return Err("the bundle's commit is not the one named".into());
            }
            if writer {
                g(&["checkout", "-q", "-b", &format!("od/{}", sub), "od-base"], &repo)?;
            } else {
                g(&["checkout", "-q", "--detach", "od-base"], &repo)?;
            }
            Ok(())
        })();
        let _ = std::fs::remove_file(&bf);
        if let Err(e) = setup {
            clean(&work);
            return Err(format!("could not make the copy: {}", e));
        }
        let role = crate::projects::one_line(str_of(req, "role"), 40);
        let who = format!("{} {} (for {})", role, sub, str_of(peer, "name"));
        let card_id = str_of(&card, "id").to_string();
        let lease = match self.sched_acquire(&card_id, &who) {
            Ok(l) => l,
            Err(e) => {
                clean(&work);
                return Err(e);
            }
        };
        // the wait for the model can be long: asked again before anything runs
        if let Err(e) = may() {
            drop(lease);
            clean(&work);
            return Err(e);
        }
        let sess = ndir(&self.cfg).join("sessions").join(&pdir).join(&sub);
        let _ = std::fs::create_dir_all(&sess);
        let ed = crate::projects::ext_dir(&self.cfg);
        let rules = str_of(req, "rules").chars().take(60000).collect::<String>();
        let opts = SpawnOpts {
            agent_dir: Some(self.agent_dir_for(&card)),
            card: Some(card.clone()),
            session_dir: Some(sess.clone()),
            // (it has no Vabrik to ask: grep gives the lines alone)
            pre_ext: vec![ed.join("gitguard.ts"), ed.join("search.ts")],
            post_ext: vec![ed.join("runtests.ts")],
            extra: vec!["--tools".into(), tools.into(), "--append-system-prompt".into(), rules],
            env: vec![
                ("OD_HOLDOUT_DIR".into(), crate::holdout::root(&self.cfg).to_string_lossy().into_owned()),
                // (its folder lies in Vabrik's own on this PC, and that one is open to it)
                // (each as it is called and as it really is: a folder on the way may be a link)
                ("OD_SHUT".into(), {
                    let l = |p: &Path| std::iter::once(p.to_path_buf()).chain(crate::util::realpath(p).ok()).map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
                    json!({"own": l(&self.cfg.state_dir), "copy": l(&repo)}).to_string()
                }),
            ],
            kind: LiveKind::Plain,
            claude: None,
        };
        let th = str_of(req, "thinking");
        let th = fit_level(Some(&card), th);
        let mut cmd = self.pi_command(&repo.to_string_lossy(), None, Some(&th), &opts, Some(&card));
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                drop(lease);
                clean(&work);
                return Err(format!("Pi did not start: {}", e));
            }
        };
        let cpid = child.id();
        self.note_spawned(cpid);
        let mut stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        self.nodes_st().hosted.push(json!({"sub": sub, "peer": pdir, "from": peer["name"], "role": role, "card": card_id, "pid": cpid, "at": now_ms()}));
        self.node_log("run", format!("running \"{}\" for {} on {}", role, str_of(peer, "name"), str_of(&card, "label")));
        let _ = link.send(&json!({"ok": true, "cwd": repo.to_string_lossy(), "card": card["label"]}), &[]);
        let closing = Arc::new(AtomicBool::new(false));
        let exited = Arc::new(AtomicBool::new(false));
        // Pi's stdout: every line to the owning PC
        if let Some(mut out) = stdout {
            let l2 = link.clone();
            std::thread::spawn(move || {
                let mut fr = LineFramer::default();
                let mut buf = vec![0u8; 65536];
                loop {
                    let n = match out.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    for line in fr.push(&buf[..n]) {
                        if l2.send(&json!({"op": "ev", "line": line}), &[]).is_err() {
                            return;
                        }
                    }
                }
            });
        }
        if let Some(mut err) = stderr {
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 8192];
                while let Ok(n) = err.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                }
            });
        }
        {
            let (l2, c2, e2) = (link.clone(), closing.clone(), exited.clone());
            let (me, p2, s2) = (self.clone(), pdir.clone(), sub.clone());
            std::thread::spawn(move || {
                let code = child.wait().ok().and_then(|s| s.code());
                e2.store(true, Ordering::SeqCst);
                // its number may belong to another program from now on: nothing here may end that one
                me.nodes_st().hosted.iter_mut().filter(|h| h["peer"] == json!(p2) && h["sub"] == json!(s2)).for_each(|h| h["pid"] = json!(0));
                if !c2.load(Ordering::SeqCst) {
                    let _ = l2.send(&json!({"op": "exit", "code": code}), &[]);
                }
            });
        }
        // the owning PC's lines: only the conversation and approval answers reach Pi
        link.timeout(None);
        while let Ok((m, _)) = link.recv() {
            match str_of(&m, "op") {
                "in" => {
                    let Ok(v) = serde_json::from_str::<Value>(str_of(&m, "line")) else { continue };
                    if !PI_IN.contains(&str_of(&v, "type")) {
                        continue;
                    }
                    if let Some(w) = stdin.as_mut() {
                        write_line(w, &v);
                    }
                }
                "close" => break,
                _ => {}
            }
        }
        closing.store(true, Ordering::SeqCst);
        drop(stdin.take());
        // removed meanwhile: it stops now, and nothing of it is kept or sent
        let gone = self.peer_by_key(&pk, false).is_none();
        let writer = writer && !gone;
        let wait = || {
            let end = now_ms() + 5000;
            while !exited.load(Ordering::SeqCst) && now_ms() < end {
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        if !gone {
            wait();
        }
        if !exited.load(Ordering::SeqCst) {
            kill_tree(cpid);
            // its files are free only when it has really ended
            wait();
        }
        drop(lease);
        // the work: committed by Vabrik (never the model), sent back as a bundle of base..od/<sub>
        let mut bundle: Vec<u8> = vec![];
        let (mut head, mut left) = (Value::Null, Value::Null);
        if writer {
            if let Err(e) = self.hosted_save(&repo, &format!("Vabrik: {} ({}) on {}", role, sub, self.node_ident().name)) {
                left = json!(e);
            }
            let h = g(&["rev-parse", "HEAD"], &repo).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
            if !h.is_empty() && h != base {
                let ob = work.join("out.bundle");
                if g(&["bundle", "create", "-q", &ob.to_string_lossy(), &format!("od/{}", sub), "^od-base"], &repo).is_ok() {
                    bundle = std::fs::read(&ob).unwrap_or_default();
                }
                head = json!(h);
            }
        }
        // the transcript goes back with the work; nothing of it stays here
        let mut session: Vec<String> = vec![];
        if let Ok(rd) = std::fs::read_dir(&sess) {
            let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| x == "jsonl").unwrap_or(false)).collect();
            files.sort();
            if let Some(f) = files.last() {
                let t = std::fs::read_to_string(f).unwrap_or_default();
                session = t.lines().take(20000).map(String::from).collect();
            }
        }
        let _ = link.send(&json!({"op": "result", "ok": true, "head": head, "left": left, "session": session}), &bundle);
        clean(&work);
        let _ = std::fs::remove_dir_all(&sess);
        self.nodes_st().hosted.retain(|h| h["sub"] != json!(sub) || h["peer"] != json!(pdir));
        self.node_log("run", format!("{} \"{}\" for {}; its copy is removed", if gone { "stopped" } else { "finished" }, role, str_of(peer, "name")));
        Ok(())
    }
    /// what a role of another PC made here becomes a commit of Vabrik's (unsigned: nobody is here who could unlock a key). No copy stays
    /// here, so what git did not take is told
    fn hosted_save(&self, repo: &Path, msg: &str) -> Result<(), String> {
        let g = |args: &[&str]| crate::chain::git(&self.cfg, args, repo);
        g(&["add", "-A"])?;
        if g(&["diff", "--cached", "--name-only"])?.is_empty() {
            return Ok(());
        }
        let hp = format!("core.hooksPath={}", self.cfg.state_dir.join("no-hooks").to_string_lossy());
        g(&["-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost", "-c", "commit.gpgsign=false", "-c", &hp, "commit", "-q", "--no-verify", "-m", msg]).map(|_| ())
    }
    /// this PC as a node is closing: its hosted Pi children go
    pub fn nodes_shutdown(&self) {
        self.node_unlisten_inner(false);
        self.relay_stop();
        let pids: Vec<u32> = self.nodes_st().hosted.iter().filter_map(|h| h["pid"].as_u64().map(|p| p as u32)).collect();
        for p in pids {
            kill_tree(p);
        }
    }

    // ---------------------------------------------------------------- the owning PC: a role on a node
    /// send the project (bundle) and the role's rules, start its Pi there, and make a Live here that speaks to it
    pub(crate) fn node_open_live(self: &Arc<Self>, r: NodeStart) -> Result<u64, String> {
        let nid = str_of(r.card, "node").to_string();
        let peer = self.node_peers().into_iter().find(|p| p["id"] == json!(nid)).ok_or("that PC is no longer paired")?;
        let nname = str_of(&peer, "name").to_string();
        let lane = format!("{} @ {}", r.role, nname);
        let model = str_of(r.card, "id").to_string();
        let g = |args: &[&str]| crate::chain::git(&self.cfg, args, r.folder);
        // the scan first: files with secrets never leave this PC (the owner can mark false positives on the Egress tab)
        let fps = self.fps_of(r.pid);
        let ent = self.entropy_of(r.pid);
        let mut hits: Vec<Value> = vec![];
        for (rel, fs, hs) in crate::egress::scan_folder(r.cwd, ent).0 {
            if let Some(why) = fs.name_rule {
                let h = json!({"rule": "secret-file-name", "label": why, "masked": rel, "where": rel, "line": 0, "fp": crate::egress::fingerprint("secret-file-name", &rel.to_lowercase())});
                if !fps.contains(str_of(&h, "fp")) {
                    hits.push(h);
                }
            }
            for h in hs {
                let j = crate::egress::hit_json(&h, &rel);
                if !fps.contains(str_of(&j, "fp")) {
                    hits.push(j);
                }
            }
        }
        // what travels: every file of the base commit (path, size, git blob id)
        let tree = g(&["ls-tree", "-r", "-l", "-z", r.base]).map(|o| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default();
        let files: Vec<Value> = tree
            .split('\0')
            .filter_map(|e| {
                let (meta, path) = e.split_once('\t')?;
                let f: Vec<&str> = meta.split_whitespace().collect();
                (f.len() == 4 && f[1] == "blob").then(|| json!({"path": path, "sha": f[2], "bytes": f[3].parse::<u64>().ok()}))
            })
            .take(5000)
            .collect();
        let listing = files.iter().map(|f| format!("{}  {} bytes  {}", str_of(f, "path"), f["bytes"], str_of(f, "sha"))).collect::<Vec<_>>().join("\n");
        if !hits.is_empty() {
            self.egress_log(r.pid, None, Some(r.sub), &lane, "node", &model, "files", &listing, 0, files.iter().take(300).cloned().collect(), hits.clone(), "blocked", &format!("not sent to {}: the secrets scan flagged files in the project", nname));
            let why: Vec<String> = hits.iter().take(3).map(|h| format!("{} ({}) in {}", str_of(h, "label"), str_of(h, "masked"), str_of(h, "where"))).collect();
            return Err(format!("Vabrik's secrets check found {} in the project, so nothing was sent to {}: {}. Remove them, or mark them as no secrets under Records, Sent to companies.", if hits.len() == 1 { "a possible secret".to_string() } else { format!("{} possible secrets", hits.len()) }, nname, why.join("; ")));
        }
        // the bundle: exactly the base commit and its history
        let rf = format!("refs/od/nb-{}", r.sub);
        let out = ndir(&self.cfg).join("out");
        let _ = std::fs::create_dir_all(&out);
        let bf = out.join(format!("{}.bundle", r.sub));
        g(&["update-ref", &rf, r.base])?;
        let made = g(&["bundle", "create", "-q", &bf.to_string_lossy(), &rf]);
        let _ = g(&["update-ref", "-d", &rf]);
        made.map_err(|e| format!("git bundle failed: {}", e))?;
        let bundle = std::fs::read(&bf).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&bf);
        let bsha = crate::egress::sha256_hex(&bundle);
        let link = self.node_connect(&peer)?;
        // on the list of open links first, then looked up again: a Remove meanwhile stops this before anything is sent
        let open = self.link_add(&nid, &link);
        if self.peer_by_key(str_of(&peer, "public"), false).is_none() {
            link.close();
            return Err("that PC is no longer paired".into());
        }
        let (tx_res, rx_res) = channel::<Value>();
        self.nodes_st().waiting.insert(r.sub.to_string(), Waiting { rx: rx_res });
        self.egress_log(r.pid, None, Some(r.sub), &lane, "node", &model, "files", &listing, bundle.len() as u64, files.iter().take(300).cloned().collect(), vec![], "sent", &format!("the project as a git bundle (sha256 {}) to {}, base {}", &bsha[..16], nname, &r.base[..12]));
        self.egress_log(r.pid, None, Some(r.sub), &lane, "node", &model, "instructions", r.rules, r.rules.len() as u64, vec![], vec![], "sent", &format!("the role's standing rules, to {}", nname));
        let req = json!({"op": "run", "sub": r.sub, "role": r.role, "perm": r.perm, "card": r.card["remoteCard"], "thinking": r.thinking, "rules": r.rules, "base": r.base});
        link.timeout(Some(120000));
        link.send(&req, &bundle)?;
        let (rep, _) = link.recv().map_err(|e| format!("{} did not answer: {}", nname, e))?;
        if rep["ok"] != json!(true) {
            self.nodes_st().waiting.remove(r.sub);
            link.close();
            return Err(format!("{} refused the work: {}", nname, str_of(&rep, "error")));
        }
        link.timeout(None);
        let remote_cwd = str_of(&rep, "cwd").to_string();
        let local_cwd = r.cwd.to_string_lossy().into_owned();
        let (tx, rx) = channel::<Out>();
        let (lid, exited) = {
            let mut c = self.lock();
            self.attach_remote(&mut c, &local_cwd, r.thinking, r.kind.clone(), r.card, &nname, Box::new(RemoteWriter { tx, buf: vec![] }))
        };
        // the node's lines: Pi events as if the child ran here (cards, timeline, transcript), then the result
        {
            let me = self.clone();
            let l2 = link.clone();
            let (from, to, nn, sub) = (remote_cwd.clone(), local_cwd.clone(), nname.clone(), r.sub.to_string());
            std::thread::spawn(move || {
                let _open = open;
                let mut got = false;
                while let Ok((m, bin)) = l2.recv() {
                    match str_of(&m, "op") {
                        "ev" => {
                            let Ok(mut v) = serde_json::from_str::<Value>(str_of(&m, "line")) else { continue };
                            if v["type"] == json!("extension_ui_request") {
                                if let Some(t) = v["title"].as_str().and_then(|t| t.strip_prefix("H1APPROVE:")).map(String::from) {
                                    if let Ok(mut p) = serde_json::from_str::<Value>(&t) {
                                        rewrite_paths(&mut p, &from, &to);
                                        p["node"] = json!(nn);
                                        if !p["warn"].is_array() {
                                            p["warn"] = json!([]);
                                        }
                                        p["warn"].as_array_mut().unwrap().push(json!(format!("Runs on {} (a paired PC), in its copy of this project; the work comes back here as a branch.", nn)));
                                        v["title"] = json!(format!("H1APPROVE:{}", p));
                                    }
                                }
                            }
                            me.on_pi(lid, v);
                        }
                        "result" => {
                            let mut m = m;
                            if !bin.is_empty() {
                                let f = ndir(&me.cfg).join("in").join(format!("{}.bundle", sub));
                                let _ = std::fs::create_dir_all(f.parent().unwrap());
                                if std::fs::write(&f, &bin).is_ok() {
                                    m["bundleFile"] = json!(f.to_string_lossy());
                                }
                            }
                            got = true;
                            let _ = tx_res.send(m);
                        }
                        "exit" => me.child_exited(lid, m["code"].as_i64().map(|x| x as i32)),
                        _ => {}
                    }
                }
                exited.store(true, Ordering::SeqCst);
                if !got {
                    let _ = tx_res.send(json!({"ok": false, "error": format!("the link to {} closed before the result came", nn)}));
                }
                if me.lock().lives.contains_key(&lid) {
                    me.child_exited(lid, None);
                }
            });
        }
        // this PC's lines to the node: every prompt scanned for secrets and logged like a cloud send
        {
            let me = self.clone();
            let l2 = link.clone();
            let (pid, sub, nn, lane2, model2, cwd2) = (r.pid.to_string(), r.sub.to_string(), nname.clone(), lane.clone(), model.clone(), local_cwd.clone());
            std::thread::spawn(move || {
                for o in rx {
                    match o {
                        Out::Line(line) => {
                            let v: Value = serde_json::from_str(&line).unwrap_or(json!({}));
                            let typ = str_of(&v, "type").to_string();
                            if matches!(typ.as_str(), "prompt" | "steer" | "follow_up") {
                                let text = str_of(&v, "message").to_string();
                                let sid = me.lock().lives.get(&lid).and_then(|l| l.id.clone());
                                let mut fps = me.fps_of(&pid);
                                fps.extend(me.let_go(lid, &pid, "node"));
                                let mut hs: Vec<Value> = crate::egress::scan_text(&text, me.entropy_of(&pid)).iter().map(|h| crate::egress::hit_json(h, "prompt")).filter(|h| !fps.contains(str_of(h, "fp"))).collect();
                                let mut seen = std::collections::HashSet::new();
                                hs.retain(|h| seen.insert(str_of(h, "fp").to_string()));
                                let mut decision = "sent".to_string();
                                if !hs.is_empty() {
                                    decision = match me.secrets_card(lid, &pid, "node", &model2, &lane2, &typ, &hs, &[], text.len() as u64, &cwd2).as_str() {
                                        "allow" => "allowed-once".into(),
                                        "auto+" => "auto+".into(),
                                        "fp" => "false-positive".into(),
                                        _ => "blocked".into(),
                                    };
                                }
                                me.egress_log(&pid, sid.as_deref(), Some(&sub), &lane2, "node", &model2, &typ, &text, text.len() as u64, vec![], hs, &decision, &format!("to {}", nn));
                                if decision == "blocked" {
                                    me.on_pi(lid, json!({"type": "response", "id": v["id"], "command": typ, "success": false, "error": format!("Vabrik's secrets scan stopped this send to {}; the owner kept it blocked.", nn)}));
                                    continue;
                                }
                            }
                            if l2.send(&json!({"op": "in", "line": line}), &[]).is_err() {
                                break;
                            }
                        }
                        Out::Close => {
                            let _ = l2.send(&json!({"op": "close"}), &[]);
                            break;
                        }
                    }
                }
            });
        }
        match self.request(lid, "get_state", json!({}), 30000) {
            Err(e) => {
                let mut c = self.lock();
                crate::core::close_live(&mut c, lid);
                Err(format!("Pi did not start on {}: {}", nname, e))
            }
            Ok(rs) => {
                let d = &rs["data"];
                {
                    let mut c = self.lock();
                    let Some(l) = c.lives.get_mut(&lid) else { return Err(format!("Pi did not start on {}", nname)) };
                    let sid = d["sessionId"].as_str().unwrap_or("").to_string();
                    l.id = Some(sid.clone());
                    if let Some(t) = d["thinkingLevel"].as_str().filter(|s| !s.is_empty()) {
                        l.thinking_level = t.into();
                    }
                    if let Some(w) = d["model"]["contextWindow"].as_u64().filter(|w| *w > 0) {
                        l.ctx_window = w;
                    }
                    c.dead_errors.remove(&sid);
                    c.by_sid.insert(sid, lid);
                }
                self.push_sessions();
                Ok(lid)
            }
        }
    }

    /// after a remote role ended: its transcript kept with the project's, its commit fetched into this PC's worktree
    /// (the branch the merge queue and the diff view use). Err = what went wrong (the work is not taken).
    pub(crate) fn node_finish(&self, pid: &str, sub: &str, folder: &Path, wt: Option<&(PathBuf, String, String)>) -> Result<(), String> {
        let w = self.nodes_st().waiting.remove(sub);
        let Some(w) = w else { return Ok(()) };
        let r = w.rx.recv_timeout(Duration::from_millis(90000)).map_err(|_| "the node sent no result".to_string())?;
        if let Some(lines) = r["session"].as_array().filter(|a| !a.is_empty()) {
            let dir = self.cfg.sessions_dir.join("subs").join(pid);
            let _ = std::fs::create_dir_all(&dir);
            let f = dir.join(format!("{}-node.jsonl", sub));
            let text: String = lines.iter().map(|l| format!("{}\n", l.as_str().unwrap_or(""))).collect();
            if std::fs::write(&f, text).is_ok() {
                let _ = self.with_proj(pid, |rec| {
                    if let Some(s) = rec["subs"].as_array_mut().and_then(|a| a.iter_mut().find(|s| s["id"] == json!(sub))) {
                        s["file"] = json!(f.to_string_lossy());
                    }
                    Ok(())
                });
            }
        }
        if r["ok"] != json!(true) {
            return Err(str_of(&r, "error").to_string());
        }
        let left = r["left"].as_str().map_or(Ok(()), |e| Err(format!("it could not be saved there: {}", e)));
        let Some(bf) = r["bundleFile"].as_str().map(PathBuf::from) else { return left };
        let res = (|| -> Result<(), String> {
            let Some((path, _branch, base)) = wt else { return Err("the work came back for a role without a worktree".into()) };
            let g = |args: &[&str], d: &Path| crate::chain::git(&self.cfg, args, d);
            let tmp = format!("refs/od/node-{}", sub);
            g(&["fetch", "-q", &bf.to_string_lossy(), &format!("refs/heads/od/{}:{}", sub, tmp)], folder)?;
            let ok = g(&["merge-base", "--is-ancestor", base, &tmp], folder).is_ok();
            if ok {
                g(&["reset", "-q", "--hard", &tmp], path)?;
            }
            let _ = g(&["update-ref", "-d", &tmp], folder);
            if !ok {
                return Err("the node's branch does not start from the commit it was given".into());
            }
            Ok(())
        })();
        let _ = std::fs::remove_file(&bf);
        res.and(left)
    }

    /// substitutes for a role whose model (or node) is unavailable: ranked by the scoreboard and the owner's notes, within the
    /// project's boundary; suggestions only (the owner, or a substitute rule the owner set, decides)
    pub fn node_substitutes(&self, pid: &str, role_name: &str) -> Vec<Value> {
        let Some(rec) = self.lock().projects.recs.get(pid).cloned() else { return vec![] };
        let Some(role) = rec["roster"].as_array().and_then(|a| a.iter().find(|r| str_of(r, "name").eq_ignore_ascii_case(role_name)).cloned()) else { return vec![] };
        let own = crate::notes::mkey(&role["model"]);
        let s = self.score_suggest(pid, &role);
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let cat = self.catalogue();
        s["list"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|x| str_of(x, "key") != own)
            .filter(|x| {
                let (p, id) = str_of(x, "key").split_once('/').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
                cat.iter().any(|m| m["provider"] == json!(p) && m["id"] == json!(id) && m["enabled"] == json!(true))
                    && self.check_model(&rec["boundary"], &folder, &json!({"provider": p, "id": id}), "a substitute").is_ok()
            })
            .take(3)
            .collect()
    }
    /// the owner's (or a playbook's) standing choice: when this role's node is unavailable, use `model` instead
    pub fn project_substitute_set(self: &Arc<Self>, pid: &str, role: &str, model: Option<&Value>, by: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("unknown project")?;
        if let Some(m) = model {
            let folder = PathBuf::from(str_of(&rec, "folder"));
            self.check_model(&rec["boundary"], &folder, m, "a substitute")?;
        }
        let m2 = model.cloned();
        let (role, by) = (role.to_string(), by.to_string());
        self.with_proj(pid, |r| {
            if !r["substitutes"].is_array() {
                r["substitutes"] = json!([]);
            }
            let a = r["substitutes"].as_array_mut().unwrap();
            a.retain(|x| !str_of(x, "role").eq_ignore_ascii_case(&role));
            if let Some(m) = &m2 {
                a.push(json!({"role": role, "use": m, "by": by, "at": now_ms()}));
            }
            Ok(())
        })?;
        Ok(self.project_get(pid)?)
    }
}

// ---------------------------------------------------------------- `vabrik --node-host`: a headless node (tests, and a PC
// that only runs work for the owner's other PCs). Commands on stdin, one per line: code [control], peers, info, listen, unlisten,
// relay <setup line>, name <text>, remove <id>, quit. JSON lines on stdout.
pub fn host_main(args: &[String]) -> i32 {
    let get = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let bind = get("--bind").unwrap_or_else(|| "127.0.0.1".into());
    let port: u16 = get("--port").and_then(|p| p.parse().ok()).unwrap_or(DEFAULT_PORT);
    let (be, rx) = Shared::new(Config::from_env());
    be.start_timers();
    let say = |v: Value| {
        let mut o = std::io::stdout();
        let _ = writeln!(o, "{}", v);
        let _ = o.flush();
    };
    std::thread::spawn(move || {
        for ev in rx {
            if ev["t"] == json!("nodes_log") {
                let mut o = std::io::stdout();
                let _ = writeln!(o, "{}", json!({"t": "log", "entry": ev["entry"]}));
                let _ = o.flush();
            }
        }
    });
    if let Some(n) = get("--name") {
        let _ = be.node_set_name(&n);
    }
    let me = be.node_ident();
    match be.node_listen(&bind, port) {
        Ok(v) => say(json!({"t": "listening", "addr": v["listen"]["addr"], "id": me.id, "name": me.name, "fp": fingerprint(&me.public), "public": hex(&me.public), "pid": std::process::id()})),
        Err(e) => {
            say(json!({"t": "error", "error": e}));
            return 1;
        }
    }
    let stdin = std::io::stdin();
    let mut line = String::new();
    loop {
        line.clear();
        if stdin.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let l = line.trim();
        let (cmd, arg) = l.split_once(' ').map(|(a, b)| (a, b.trim())).unwrap_or((l, ""));
        match cmd {
            "code" => {
                let v = be.node_code_new(if arg == "control" { CodeFor::Control } else { CodeFor::Node });
                say(json!({"t": "code", "code": v["code"]["code"]}));
            }
            "peers" => say(json!({"t": "peers", "list": be.node_peers()})),
            "info" => say(json!({"t": "info", "info": be.node_info()})),
            "relay" => match be.relay_set(arg) {
                Ok(v) => say(json!({"t": "relay", "relay": v["relay"]})),
                Err(e) => say(json!({"t": "error", "error": e})),
            },
            "unlisten" => {
                be.node_unlisten();
                say(json!({"t": "unlistened"}));
            }
            "listen" => match be.node_listen(&bind, port) {
                Ok(v) => say(json!({"t": "listening", "addr": v["listen"]["addr"]})),
                Err(e) => say(json!({"t": "error", "error": e})),
            },
            "remove" => say(json!({"t": "removed", "ok": be.node_remove(arg).is_ok()})),
            "work" => {
                let n = std::fs::read_dir(ndir(&be.cfg).join("work")).map(|rd| rd.flatten().map(|e| std::fs::read_dir(e.path()).map(|r| r.count()).unwrap_or(0)).sum::<usize>()).unwrap_or(0);
                say(json!({"t": "work", "copies": n, "hosted": be.nodes_st().hosted.len()}));
            }
            "quit" => break,
            _ => say(json!({"t": "error", "error": format!("unknown command {}", cmd)})),
        }
    }
    be.nodes_shutdown();
    be.shutdown();
    say(json!({"t": "bye"}));
    0
}

/// the tests' handle on a `--node-host` process (selftest and UI test): its stdout lines, commands on its stdin
pub struct HostProc {
    pub child: std::process::Child,
    stdin: Option<std::process::ChildStdin>,
    pub lines: Arc<Mutex<Vec<Value>>>,
    pub state: PathBuf,
}
impl HostProc {
    /// a second Vabrik on this PC: its own state, sessions and cards, listening on 127.0.0.1:`port` only
    pub fn start(base: &Path, llm: &Path, cards: &Path, port: u16, name: &str) -> Result<HostProc, String> {
        let exe = crate::util::my_exe().map_err(|e| e.to_string())?;
        for d in ["state", "sessions", "ws"] {
            let _ = std::fs::create_dir_all(base.join(d));
        }
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["--node-host", "--bind", "127.0.0.1", "--port", &port.to_string(), "--name", name])
            .env("QD_TEST", "1")
            .env("QD_CARDS", cards)
            .env("QD_STATE", base.join("state"))
            .env("QD_SESSIONS", base.join("sessions"))
            .env("QD_WORKSPACE", base.join("ws"))
            .env("QD_QWEN_FLAG", base.join("qwen-mode.on"))
            .env("QD_GUARD_IMAGE", "no-such-llama-server.exe")
            .env("QD_AGENT_DIR", llm.join(crate::os::rel(r"app\test\agent-dir")))
            .env("QD_CLAUDE_AUTOCHECK", "0")
            .env_remove("QD_LOCAL_ONLY_ROOTS")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        hidden(&mut cmd);
        let mut child = cmd.spawn().map_err(|e| e.to_string())?;
        let stdin = child.stdin.take();
        let lines = Arc::new(Mutex::new(vec![]));
        if let Some(mut out) = child.stdout.take() {
            let l2 = lines.clone();
            std::thread::spawn(move || {
                let mut fr = LineFramer::default();
                let mut buf = vec![0u8; 8192];
                loop {
                    let n = match out.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    for l in fr.push(&buf[..n]) {
                        if let Ok(v) = serde_json::from_str::<Value>(&l) {
                            l2.lock().unwrap_or_else(|e| e.into_inner()).push(v);
                        }
                    }
                }
            });
        }
        Ok(HostProc { child, stdin, lines, state: base.join("state") })
    }
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
    pub fn mark(&self) -> usize {
        self.lines.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
    pub fn cmd(&mut self, c: &str) {
        if let Some(w) = self.stdin.as_mut() {
            let _ = writeln!(w, "{}", c);
            let _ = w.flush();
        }
    }
    /// the first line of type `t` after `from`, waiting up to `ms`
    pub fn wait(&self, t: &str, from: usize, ms: u64) -> Option<Value> {
        let end = now_ms() + ms;
        loop {
            if let Some(v) = self.lines.lock().unwrap_or_else(|e| e.into_inner()).iter().skip(from).find(|v| v["t"] == json!(t)).cloned() {
                return Some(v);
            }
            if now_ms() > end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    pub fn ask(&mut self, c: &str, t: &str) -> Option<Value> {
        let m = self.mark();
        self.cmd(c);
        self.wait(t, m, 20000)
    }
    pub fn log_text(&self) -> String {
        self.lines.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|v| v["t"] == json!("log")).map(|v| str_of(&v["entry"], "text").to_string()).collect::<Vec<_>>().join("\n")
    }
    /// quit, wait for it to end (killed after 15 s); its pid for the end-of-test sweep
    pub fn quit(mut self) -> u32 {
        let pid = self.child.id();
        self.cmd("quit");
        self.stdin = None;
        let end = now_ms() + 15000;
        while now_ms() < end {
            if let Ok(Some(_)) = self.child.try_wait() {
                return pid;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        kill_tree(pid);
        let _ = self.child.wait();
        pid
    }
}


#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::Shutdown;

    /// a Vabrik of its own in a temporary folder, listening on a free port of 127.0.0.1
    pub(crate) struct Desk {
        pub be: crate::core::Backend,
        _rx: Receiver<Value>,
        pub dir: PathBuf,
        pub addr: String,
    }
    impl Desk {
        pub fn new(name: &str) -> Desk {
            let dir = std::env::temp_dir().join(format!("od-link-test-{}-{}", name, rand_hex(4)));
            for d in ["cards", "agent", "roots"] {
                std::fs::create_dir_all(dir.join(d)).unwrap();
            }
            let at = |d: &str| Some(dir.join(d).to_string_lossy().into_owned());
            let cfg = Config::load(&|k| match k {
                "QD_TEST" => Some("1".into()),
                "QD_STATE" => at("state"),
                "QD_SESSIONS" => at("sessions"),
                "QD_WORKSPACE" => at("ws"),
                "QD_CARDS" => at("cards"),
                "QD_AGENT_DIR" => at("agent"),
                "QD_LOCAL_ONLY_ROOTS" => at("roots"),
                "QD_QWEN_FLAG" => at("qwen-mode.on"),
                "QD_GUARD_IMAGE" => Some("no-such-llama-server.exe".into()),
                "QD_CLAUDE_AUTOCHECK" => Some("0".into()),
                _ => None,
            });
            let (be, rx) = Shared::new(cfg);
            be.nodes_st().addrs = Some(vec![]);
            let _ = be.node_set_name(name);
            let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            be.node_listen("127.0.0.1", port).unwrap();
            Desk { be, _rx: rx, dir, addr: format!("127.0.0.1:{}", port) }
        }
        pub fn code(&self, kind: CodeFor) -> String {
            str_of(&self.be.node_code_new(kind)["code"], "code").to_string()
        }
        pub fn phone(&self, name: &str, code: &str) -> Result<(odlink::Keys, odlink::PcPin), String> {
            let (public, private) = odlink::keypair();
            let k = odlink::Keys { public, private };
            odlink::phone_pair(&odlink::Direct { addr: self.addr.clone() }, &k, name, code).map(|p| (k, p))
        }
    }
    impl Drop for Desk {
        fn drop(&mut self) {
            self.be.nodes_shutdown();
            self.be.shutdown();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
    pub(crate) fn until(ms: u64, f: impl Fn() -> bool) -> bool {
        let end = now_ms() + ms;
        while now_ms() < end && !f() {
            std::thread::sleep(Duration::from_millis(20));
        }
        f()
    }
    /// a phone that typed the right code and has not said its name yet
    fn half(addr: &str, code: &str) -> Link {
        use spake2::{Ed25519Group, Identity, Password, Spake2};
        let mut s = dial(addr).unwrap();
        write_frame(&mut s, b"P").unwrap();
        let (sp, m1) = Spake2::<Ed25519Group>::start_a(&Password::new(norm_code(code).unwrap().as_bytes()), &Identity::new(b"open-desk joiner"), &Identity::new(b"open-desk host"));
        write_frame(&mut s, &m1).unwrap();
        let key = sp.finish(&read_frame(&mut s).unwrap()).unwrap();
        let (t, _) = odlink::noise_handshake(&mut s, true, &odlink::keypair().1, Some(&key)).unwrap();
        Link::new(s, t).unwrap()
    }
    fn admitted(l: &Link) -> bool {
        l.send(&json!({"op": "hello", "name": "P", "kind": "phone", "form": "phone"}), &[]).is_ok() && l.recv().map(|r| r.0["ok"] == json!(true)).unwrap_or(false)
    }

    /// a role's work on the other PC becomes a commit although git signs there and cannot, and what is not saved is told
    #[test]
    fn work_for_another_pc_is_saved_unsigned() {
        let d = Desk::new("H");
        let repo = d.dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let g = |a: &[&str]| crate::chain::git(&d.be.cfg, a, &repo).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        for a in [&["init", "-q", "-b", "main"][..], &["config", "commit.gpgsign", "true"], &["config", "gpg.program", "no-such-program"]] {
            g(a).unwrap();
        }
        std::fs::write(repo.join("a.txt"), "one").unwrap();
        d.be.hosted_save(&repo, "Vabrik: coder").unwrap();
        assert_eq!(g(&["log", "--format=%s"]).as_deref(), Ok("Vabrik: coder"));
        std::fs::write(repo.join("a.txt"), "two").unwrap();
        std::fs::write(repo.join(".git").join("index.lock"), "").unwrap();
        assert!(d.be.hosted_save(&repo, "again").is_err());
    }
    /// left on, but the address or the port is not to be had: the page says so, and it listens as soon as it can
    #[test]
    fn it_listens_again_by_itself() {
        let d = Desk::new("L");
        let port = d.addr.rsplit_once(':').unwrap().1.parse::<u16>().unwrap();
        d.be.node_unlisten_inner(false);
        let other = (0..50).find_map(|_| {
            std::thread::sleep(Duration::from_millis(100));
            TcpListener::bind(("127.0.0.1", port)).ok()
        });
        assert!(other.is_some());
        d.be.listen_again();
        d.be.nodes_st().addrs = Some(vec!["127.0.0.1".into()]);
        let l = d.be.nodes_view()["listen"].clone();
        assert!(l["on"] == json!(false) && l["want"] == json!(true) && str_of(&l, "why").contains("port"), "{}", l);
        d.be.nodes_st().addrs = Some(vec![]);
        assert!(str_of(&d.be.nodes_view()["listen"], "why").contains("address"));
        drop(other);
        d.be.listen_again();
        let l = d.be.nodes_view()["listen"].clone();
        assert!(l["on"] == json!(true) && l["why"].is_null(), "{}", l);
        // and one that the owner switched off stays off
        d.be.node_unlisten();
        d.be.listen_again();
        assert_eq!(d.be.nodes_view()["listen"]["on"], json!(false));
    }
    /// another network since the start: the page shows the addresses of now
    #[test]
    fn the_addresses_are_those_of_now() {
        let d = Desk::new("N");
        d.be.nodes_st().addrs = Some(vec!["10.9.9.9".into()]);
        assert_eq!(d.be.nodes_view()["addrs"], json!(["10.9.9.9"]));
        d.be.addrs_anew();
        let v = d.be.nodes_view()["addrs"].clone();
        assert!(v[0] == json!("127.0.0.1") && !v.to_string().contains("10.9.9.9"), "{}", v);
    }
    #[test]
    fn a_code_is_for_one_kind_of_device() {
        let (a, b) = (Desk::new("A"), Desk::new("B"));
        let code = a.code(CodeFor::Control);
        let e = b.be.node_pair(&a.addr, &code).unwrap_err();
        assert!(e.contains("a phone or PC that controls this desk"), "{}", e);
        assert!(a.be.node_peers().is_empty() && a.be.phone_peers().is_empty() && b.be.node_peers().is_empty());
        // the mistake does not use the code up
        assert!(a.phone("P", &code).is_ok());
        assert!(a.phone("Q", &code).is_err(), "a code works once");
        assert_eq!((a.be.phone_peers().len(), a.be.node_peers().len()), (1, 0));
        let code = a.code(CodeFor::Node);
        let e = a.phone("Q", &code).err().unwrap();
        assert!(e.contains("a PC that shares its models"), "{}", e);
        assert!(b.be.node_pair(&a.addr, &code).is_ok());
        assert_eq!((a.be.phone_peers().len(), a.be.node_peers().len()), (1, 1));
    }

    /// both typed the right code before either was let in
    #[test]
    fn a_code_admits_one_of_two_at_the_same_time() {
        let a = Desk::new("A");
        let code = a.code(CodeFor::Control);
        let (p, q) = (half(&a.addr, &code), half(&a.addr, &code));
        assert!(admitted(&p));
        assert!(!admitted(&q));
        assert_eq!(a.be.phone_peers().len(), 1);
    }

    #[test]
    fn an_attempt_ends_with_its_code() {
        let a = Desk::new("A");
        let p = half(&a.addr, &a.code(CodeFor::Control));
        a.be.node_code_cancel();
        assert!(!admitted(&p), "cancelled");
        // a new code replaces the old one: the old attempt fails and does not count against the new code
        let p = half(&a.addr, &a.code(CodeFor::Control));
        let new = a.code(CodeFor::Control);
        assert!(!admitted(&p), "replaced");
        let q = dial(&a.addr).and_then(|mut s| write_frame(&mut s, b"P").map(|_| s)).unwrap();
        assert!(until(2000, || a.be.nodes_st().early.iter().any(|e| e.code.is_some())));
        let newer = a.code(CodeFor::Control);
        drop(q);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(a.be.nodes_st().code.as_ref().map(|c| c.fails), Some(0));
        assert!(a.phone("P", &new).is_err());
        assert_eq!(a.be.nodes_st().code.as_ref().map(|c| c.fails), Some(1));
        assert!(a.phone("P", &newer).is_ok());
        assert_eq!(a.be.phone_peers().len(), 1);
    }

    /// connections that never say who they are: a few at a time, and not for long however slowly they talk
    #[test]
    fn strangers_get_few_places_and_little_time() {
        let a = Desk::new("A");
        let mut idle: Vec<TcpStream> = (0..EARLY_PER).map(|_| TcpStream::connect(&a.addr).unwrap()).collect();
        assert!(until(3000, || a.be.nodes_st().early.len() == EARLY_PER));
        let ended = |s: &mut TcpStream, ms: u64| {
            let _ = s.set_read_timeout(Some(Duration::from_millis(ms)));
            matches!(s.read(&mut [0u8; 1]), Ok(0)) || matches!(s.write(&[0]).and_then(|_| s.read(&mut [0u8; 1])), Ok(0)) || s.write(&[0]).is_err()
        };
        let mut more = TcpStream::connect(&a.addr).unwrap();
        assert!(ended(&mut more, 1000), "one more than there are places");
        assert_eq!(a.be.nodes_st().early.len(), EARLY_PER);
        // one byte now and then keeps no place
        let t0 = now_ms();
        while now_ms() - t0 < EARLY_MS + 1500 && idle[0].write(&[0]).is_ok() {
            std::thread::sleep(Duration::from_millis(400));
        }
        assert!(until(2000, || a.be.nodes_st().early.is_empty()));
        // and there is room again
        assert!(a.phone("P", &a.code(CodeFor::Control)).is_ok());
        assert!(until(3000, || !a.be.nodes_st().sweeper));
        idle.clear();
    }

    #[test]
    fn remove_ends_what_a_pc_has_open_here() {
        let (a, b) = (Desk::new("A"), Desk::new("B"));
        a.be.node_pair(&b.addr, &b.code(CodeFor::Node)).unwrap();
        let (pa, pb) = (b.be.node_peers()[0].clone(), a.be.node_peers()[0].clone());
        let ask = |l: &Link| l.send(&json!({"op": "info"}), &[]).and_then(|_| l.recv()).is_ok();
        // no longer on the list: refused at the next request, on a link that was already open
        let l = a.be.node_connect(&pb).unwrap();
        assert!(ask(&l));
        b.be.peers_edit(|p| p.clear());
        assert!(!ask(&l));
        b.be.peers_edit(|p| p.push(pa.clone()));
        // Remove: the open link is cut and the work it has here is stopped, another PC's is not
        let l = a.be.node_connect(&pb).unwrap();
        assert!(ask(&l));
        let (prog, words): (&str, &[&str]) = if cfg!(windows) { ("ping", &["-n", "60", "127.0.0.1"]) } else { ("sleep", &["60"]) };
        let ping = || hidden(std::process::Command::new(prog).args(words)).stdout(std::process::Stdio::null()).spawn().unwrap();
        let (mut mine, mut other, mut told) = (ping(), ping(), ping());
        // work for B on A: A hears of the removal from B and stops it too
        a.be.nodes_st().hosted.push(json!({"sub": "s2", "peer": pb["id"], "pid": told.id()}));
        b.be.nodes_st().hosted.extend([json!({"sub": "s1", "peer": pa["id"], "pid": mine.id()}), json!({"sub": "s1", "peer": "n-other", "pid": other.id()})]);
        // (somebody waits on that link: it is cut before the other PC is told, which can take its time on a busy PC; a link nobody
        // cuts gives up by itself after 15 s: dial)
        let waits = std::thread::spawn(move || (l.recv().is_err(), now_ms()));
        let t0 = now_ms();
        b.be.node_remove(str_of(&pa, "id")).unwrap();
        let (cut, at) = waits.join().unwrap();
        assert!(cut && at.saturating_sub(t0) < 10_000, "took {} ms", at.saturating_sub(t0));
        // (on a busy PC a process takes its time to end; the third one has to live on past that)
        while now_ms() - t0 < 40_000 && (mine.try_wait().unwrap().is_none() || told.try_wait().unwrap().is_none()) {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        let (gone, stays, there) = (mine.try_wait().unwrap().is_some(), other.try_wait().unwrap().is_none(), told.try_wait().unwrap().is_some());
        for p in [&mut mine, &mut other, &mut told] {
            let _ = (p.kill(), p.wait());
        }
        assert!(gone && stays && there, "{} {} {}", gone, stays, there);
        // the other side was told, and nothing is left on the lists
        assert!(b.be.node_peers().is_empty() && a.be.node_peers().is_empty());
        assert!(until(2000, || b.be.nodes_st().links.is_empty() && a.be.nodes_st().links.is_empty()));
    }

    #[test]
    fn what_a_pc_says_about_itself_is_made_fit_to_show() {
        let v = clean_info(json!({"name": "Tower\nnew line", "cards": [
            {"id": "good-1", "label": format!("{}\n\u{202e}{}", "Model", "x".repeat(500)), "ctx": 5},
            {"id": "../bad", "label": "x"}, {"label": "no id"}, "text", {"id": "good-2", "label": "\u{200b}"}],
            "cloud": ["Claude\nGemini", 7], "boundary": {"acceptsWork": true, "runsOn": "a\nb"}}));
        assert_eq!(v["name"], json!("Tower new line"));
        let c = v["cards"].as_array().unwrap();
        assert_eq!(c.len(), 2);
        let l = str_of(&c[0], "label");
        assert!(l.starts_with("Model xxx") && l.chars().count() == 60, "{}", l);
        assert_eq!((&c[0]["ctx"], &c[1]["label"]), (&json!(5), &json!("good-2")));
        assert_eq!(v["cloud"], json!(["Claude Gemini", ""]));
        assert_eq!((&v["boundary"]["runsOn"], &v["boundary"]["acceptsWork"]), (&json!("a b"), &json!(true)));
        assert_eq!(clean_info(json!([1, 2])), json!({}));
    }

    fn ident(name: &str) -> Ident {
        let kp = snow::Builder::new(NOISE_XX.parse().unwrap()).generate_keypair().unwrap();
        Ident { id: node_id_of(&kp.public), name: name.into(), public: kp.public, private: kp.private }
    }
    fn pair_of(a: Ident, b: Ident, pa: Option<[u8; 32]>, pb: Option<[u8; 32]>) -> (Result<(snow::TransportState, Vec<u8>), String>, Result<(snow::TransportState, Vec<u8>), String>, TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let h = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            let r = noise_handshake(&mut s, false, &b, pb.as_ref().map(|k| &k[..]));
            (r, s)
        });
        let mut c = TcpStream::connect(addr).unwrap();
        let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
        let ra = noise_handshake(&mut c, true, &a, pa.as_ref().map(|k| &k[..]));
        if ra.is_err() {
            let _ = c.shutdown(Shutdown::Both);
        }
        let (rb, s) = h.join().unwrap();
        (ra, rb, c, s)
    }

    #[test]
    fn pairing_codes() {
        assert_eq!(norm_code("abcd-ef23").unwrap(), "ABCDEF23");
        assert_eq!(norm_code(" ABCD EF23 ").unwrap(), "ABCDEF23");
        assert!(norm_code("ABCD-EF2").is_err());
        // 0, O, 1, I and L are never used (look-alikes)
        assert!(norm_code("ABCD-EF20").is_err());
        assert!(norm_code("ABCD-EF2O").is_err());
        for _ in 0..50 {
            let c = new_code();
            assert_eq!(c.len(), 8);
            assert!(c.bytes().all(|b| odlink::CODE_ALPHA.contains(&b)));
            assert!(norm_code(&fmt_code(&c)).is_ok());
        }
        let fp = fingerprint(&[7u8; 32]);
        assert_eq!(fp.len(), 39);
        assert_eq!(fp.split(' ').count(), 8);
    }

    #[test]
    fn noise_link_round_trip_and_keys() {
        let (a, b) = (ident("A"), ident("B"));
        let (apub, bpub) = (a.public.clone(), b.public.clone());
        let (ra, rb, c, s) = pair_of(a, b, None, None);
        let (ta, rem_a) = ra.unwrap();
        let (tb, rem_b) = rb.unwrap();
        assert_eq!(rem_a, bpub);
        assert_eq!(rem_b, apub);
        let la = Link::new(c, ta).unwrap();
        let lb = Link::new(s, tb).unwrap();
        let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        la.send(&json!({"op": "run", "x": "é ✓"}), &big).unwrap();
        let (v, bin) = lb.recv().unwrap();
        assert_eq!(v["op"], json!("run"));
        assert_eq!(v["x"], json!("é ✓"));
        assert_eq!(bin, big);
        lb.send(&json!({"ok": true}), &[]).unwrap();
        assert_eq!(la.recv().unwrap().0["ok"], json!(true));
    }

    #[test]
    fn wrong_pairing_key_fails_the_handshake() {
        let (a, b) = (ident("A"), ident("B"));
        let (ra, rb, _c, _s) = pair_of(a, b, Some([1u8; 32]), Some([2u8; 32]));
        assert!(ra.is_err() || rb.is_err());
        assert!(rb.is_err());
    }
}