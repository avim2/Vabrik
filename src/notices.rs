// Notices on the owner's phone through Google's push service (docs/SECURITY.md rule 16). Android stops our app soon after the
// owner opens another one, so what comes over our own link is not seen then. Off until the owner has set it up: two files from
// a Google project of their own, picked on the My PCs page (or put into state\push\ by hand; they are taken in from there).
//   what goes where: over our own link the phone hears what waits, as ever, now with a number ("id"). A phone that has it says
//     "told". Only when none comes within WAIT, or the phone is not connected, the same thing goes through Google: sealed with
//     a key that only this PC and that phone have, all of one length. Google sees that something was sent, when, to which phone
//     and from which address, and nothing of what it says;
//   nothing of a project whose folder stays on this PC is said in it, only that something waits; of a project hidden on
//     devices not even which chat;
//   a card or a question that is answered elsewhere, after it went through Google, is taken back the same way ("done");
//   state\push\ holds: phone.json (what the phone needs to register; Google calls it no secret), sender.dat (the private key)
//     and phones.dat (the phones' addresses and keys), both locked up for this Windows account, and on.json (the switch).
//     A key file that was put there by hand is taken in and then deleted, so that it does not lie there open.
// The queue has one thread. One try, and one more after a pause; never a loop.
use crate::core::Shared;
use crate::google::{self, How, Key, Said, Sender, Way};
use crate::projects::one_line;
use crate::util::*;
use odlink::seal::{new_key, seal};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// the phone app's name at Google
pub const PACKAGE: &str = "app.vabrik.phone";
/// how long a connected phone has to say that it has it
const WAIT: Duration = Duration::from_secs(3);
const FILE_MAX: u64 = 64 << 10;
const QUEUE: usize = 300;

/// what the phone needs to get an address of its own at Google
#[derive(Clone, PartialEq, Debug)]
pub struct Public {
    project: String,
    sender: String,
    app: String,
    key: String,
}
/// one paired phone
#[derive(Clone, Default)]
struct Phone {
    /// "fid" or "token": what Google calls the address
    name: String,
    addr: String,
    /// for which project it was made
    project: String,
    /// this phone's key, hex
    seal: String,
    /// why it has no address
    why: String,
}
/// a card or a question in a notice: it is over when it does not wait any more
#[derive(Clone, PartialEq)]
enum About {
    Card { sid: String, req: String },
    Question(String),
    Other,
}
impl About {
    /// its name for `id_of`
    fn name(&self) -> String {
        match self {
            About::Card { req, .. } => format!("card:{}", req),
            About::Question(eid) => format!("esc:{}", eid),
            About::Other => String::new(),
        }
    }
}
#[derive(Clone)]
struct Item {
    peer: String,
    id: u64,
    about: About,
    body: Value,
    due: Instant,
    again: bool,
}
#[derive(Default)]
struct Inner {
    public: Option<Public>,
    sender: Option<Arc<Sender>>,
    /// why the files cannot be used
    wrong: String,
    off: bool,
    /// neither file is there
    none: bool,
    /// the switch cannot be read: nothing is sent
    unsure: bool,
    phones: BTreeMap<String, Phone>,
    access: Option<(String, Instant)>,
    /// events that the thread has not looked at yet, and whether a question may have come up in a project
    raw: VecDeque<Value>,
    projects: bool,
    items: Vec<Item>,
    /// cards and questions that a phone was told of through Google and that still wait
    went: VecDeque<Item>,
    told: VecDeque<(String, u64)>,
    ids: VecDeque<(String, u64)>,
    last_id: u64,
    known: Option<HashSet<String>>,
    /// how the last one went: {"at", "ok", "text"}
    last: Value,
    stand_in: Option<u16>,
}
#[derive(Default)]
pub struct Notices {
    m: Mutex<Inner>,
    cv: Condvar,
    /// there is a phone to tell
    armed: AtomicBool,
}
impl Inner {
    fn ready(&self) -> bool {
        !self.off && !self.unsure && self.public.as_ref().zip(self.sender.as_ref()).is_some_and(|(p, s)| p.project == s.project)
    }
    /// what a phone is told of it: how to register; null = not set up, removed or switched off, and the phone forgets what it has
    /// of it; nothing at all while the files are there and cannot be used
    fn says(&self) -> Option<Value> {
        match self.public.as_ref().filter(|_| self.ready()) {
            Some(p) => Some(json!({"project": p.project, "sender": p.sender, "app": p.app, "key": p.key})),
            None => (self.none || self.off).then_some(Value::Null),
        }
    }
    fn reachable(&self) -> Vec<String> {
        let Some(p) = self.public.as_ref().filter(|_| self.ready()) else { return vec![] };
        self.phones.iter().filter(|(_, x)| !x.addr.is_empty() && x.project == p.project).map(|x| x.0.clone()).collect()
    }
    /// the time in ms, but always more than the one before
    fn next_id(&mut self) -> u64 {
        self.last_id = now_ms().max(self.last_id + 1);
        self.last_id
    }
}
impl Notices {
    fn g(&self) -> MutexGuard<'_, Inner> {
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// the number of a card or a question: the same over the link and through Google
    pub(crate) fn id_of(&self, what: &str) -> u64 {
        let mut g = self.g();
        if let Some(x) = g.ids.iter().find(|x| x.0 == what) {
            return x.1;
        }
        let id = g.next_id();
        g.ids.push_back((what.into(), id));
        if g.ids.len() > 1000 {
            g.ids.pop_front();
        }
        id
    }
    /// every event of the program passes here (PhoneHub::tap): it only takes down what a phone may have to hear of. `asker` =
    /// whose message is answered with it, and how that message begins. Gives the number of that answer
    pub(crate) fn tap(&self, v: &Value, asker: Option<&(String, String)>) -> Option<u64> {
        let t = str_of(v, "t");
        if asker.is_none() && !(matches!(t, "approval" | "projects") && self.armed.load(Ordering::Relaxed)) {
            return None;
        }
        let mut g = self.g();
        let id = asker.is_some().then(|| g.next_id());
        if !self.armed.load(Ordering::Relaxed) {
            return id;
        }
        match asker {
            Some((peer, about)) => g.raw.push_back(json!({"t": "answered", "sid": v["sid"], "aborted": v["aborted"], "peer": peer, "about": about, "id": id})),
            None if t == "approval" => g.raw.push_back(v.clone()),
            None => g.projects = true,
        }
        if g.raw.len() > QUEUE {
            g.raw.pop_front();
        }
        drop(g);
        self.cv.notify_all();
        id
    }
    /// the number under which a phone hears that this card or question is over, if it was told of it through Google
    pub(crate) fn done_id(&self, peer: &str, what: &str) -> Option<u64> {
        let name = format!("done:{}:{}", peer, what);
        let g = self.g();
        let is = g.went.iter().any(|w| w.peer == peer && w.about.name() == what) || g.ids.iter().any(|x| x.0 == name);
        drop(g);
        is.then(|| self.id_of(&name))
    }
    /// how many phones this PC knows an address or a key of
    pub fn addresses(&self) -> usize {
        self.g().phones.len()
    }
    /// the phone has it, over our own link
    pub(crate) fn told(&self, peer: &str, id: u64) {
        let mut g = self.g();
        g.told.push_back((peer.into(), id));
        if g.told.len() > QUEUE {
            g.told.pop_front();
        }
        g.items.retain(|i| i.peer != peer || i.id != id);
    }
}

// ---------------------------------------------------------------- the two files
enum Given {
    Public(Public),
    /// as it is kept, and which project it is for
    Sender(Value),
}
fn plain(s: &str, more: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_alphanumeric() || more.as_bytes().contains(&b))
}
fn sender_of(v: &Value) -> Option<Sender> {
    let (project, email, kid) = (str_of(v, "project_id"), str_of(v, "client_email"), str_of(v, "private_key_id"));
    let ok = plain(project, "-", 64) && plain(email, "-.@_", 200) && email.ends_with(".gserviceaccount.com") && plain(kid, "-_", 200);
    let key = ok.then(|| Key::read(str_of(v, "private_key"))).flatten()?;
    Some(Sender { project: project.into(), email: email.into(), kid: kid.into(), key })
}
/// which of the two files it is, and whether it can be used. What stands in it is never named
fn given(b: &[u8]) -> Result<Given, String> {
    let other = "This is not one of the two files. One is called google-services.json, the other has \"firebase-adminsdk\" in its name.";
    let v: Value = serde_json::from_slice(b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b)).map_err(|_| other)?;
    if v["type"] == json!("service_account") {
        sender_of(&v).ok_or("This key file is damaged. Make a new key at Google and choose its file.")?;
        return Ok(Given::Sender(json!({"project_id": v["project_id"], "client_email": v["client_email"], "private_key_id": v["private_key_id"], "private_key": v["private_key"]})));
    }
    let info = &v["project_info"];
    if !info.is_object() {
        return Err(other.into());
    }
    let c = v["client"].as_array().into_iter().flatten().find(|c| c["client_info"]["android_client_info"]["package_name"] == json!(PACKAGE));
    let c = c.ok_or(format!("This google-services.json is for another app. Add an Android app with the package name {} to the project, and choose the file you get then.", PACKAGE))?;
    let key = c["api_key"].as_array().into_iter().flatten().find_map(|k| k["current_key"].as_str()).unwrap_or("");
    let p = Public { project: str_of(info, "project_id").into(), sender: str_of(info, "project_number").into(), app: str_of(&c["client_info"], "mobilesdk_app_id").into(), key: key.into() };
    if !plain(&p.project, "-", 64) || !plain(&p.sender, "", 32) || !plain(&p.app, ":", 100) || !plain(&p.key, "-_", 100) {
        return Err("This google-services.json is damaged. Download it again and choose it.".into());
    }
    Ok(Given::Public(p))
}
fn dir(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("push")
}
/// files that were put into state\push\ by hand
fn strange(d: &Path) -> Vec<PathBuf> {
    let mut l: Vec<PathBuf> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect();
    l.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) && !["phone.json", "on.json"].contains(&basename(&p.to_string_lossy()).as_str()));
    l
}
fn read_locked(p: &Path) -> Option<Value> {
    serde_json::from_slice(&google::unlock(&std::fs::read(p).ok()?)?).ok()
}
const NOT_KEPT: &str = "It could not be kept on this PC.";
/// on the disk before it goes on: what it came from may be deleted next
fn write_whole(p: &Path, b: &[u8]) -> Result<(), String> {
    use std::io::Write;
    std::fs::File::create(p).and_then(|mut f| f.write_all(b).and_then(|_| f.sync_all())).map_err(|_| NOT_KEPT.to_string())
}
fn write_locked(p: &Path, v: &Value) -> Result<(), String> {
    let b = google::lock_up(v.to_string().as_bytes()).ok_or(NOT_KEPT)?;
    // (beside it first, so that a full disk leaves the old one)
    let t = p.with_extension("new");
    write_whole(&t, &b)?;
    std::fs::rename(&t, p).map_err(|_| NOT_KEPT.to_string())
}
fn public_of(v: &Value) -> Option<Public> {
    let p = Public { project: str_of(v, "project").into(), sender: str_of(v, "sender").into(), app: str_of(v, "app").into(), key: str_of(v, "key").into() };
    plain(&p.project, "-", 64).then_some(p)
}
/// a key that was kept: it signs, and its public half knows the signature
fn signs(v: &Value) -> bool {
    let text = b"Vabrik looks whether this key still signs";
    sender_of(v).is_some_and(|s| s.key.sign(text).is_some_and(|x| s.key.signed(text, &x)))
}
impl Given {
    fn name(&self) -> &'static str {
        match self {
            Given::Public(_) => "phone.json",
            Given::Sender(_) => "sender.dat",
        }
    }
    fn bytes(&self) -> Option<Vec<u8>> {
        match self {
            Given::Public(p) => Some(json!({"project": p.project, "sender": p.sender, "app": p.app, "key": p.key}).to_string().into_bytes()),
            Given::Sender(v) => google::lock_up(v.to_string().as_bytes()),
        }
    }
    /// does this file hold it, so that it can be used?
    fn is_in(&self, p: &Path) -> bool {
        match self {
            Given::Public(x) => read_json(p).and_then(|v| public_of(&v)).is_some_and(|y| *x == y),
            Given::Sender(v) => read_locked(p).is_some_and(|x| x == *v && signs(&x)),
        }
    }
}
/// files that were given, kept as this program keeps them: all of them, or everything stays as it was. Each is written beside its
/// place, read back and tried there first
fn keep(d: &Path, all: &[Given]) -> Result<(), String> {
    keep_by(d, all, &write_whole)
}
/// (`put` writes a file: a test's own can fail or write something else)
fn keep_by(d: &Path, all: &[Given], put: &dyn Fn(&Path, &[u8]) -> Result<(), String>) -> Result<(), String> {
    let no = || NOT_KEPT.to_string();
    std::fs::create_dir_all(d).map_err(|_| no())?;
    let place = |g: &Given| (d.join(g.name()).with_extension("new"), d.join(g.name()));
    let mut old: Vec<(PathBuf, Option<Vec<u8>>)> = vec![];
    let r = (|| {
        for g in all {
            let (new, _) = place(g);
            put(&new, &g.bytes().ok_or_else(no)?)?;
            g.is_in(&new).then_some(()).ok_or_else(no)?;
        }
        for g in all {
            let (new, to) = place(g);
            old.push((to.clone(), std::fs::read(&to).ok()));
            std::fs::rename(&new, &to).map_err(|_| no())?;
            g.is_in(&to).then_some(()).ok_or_else(no)?;
        }
        Ok(())
    })();
    if r.is_err() {
        for (to, was) in old {
            _ = match was {
                Some(b) => write_whole(&to, &b),
                None => std::fs::remove_file(&to).map_err(|e| e.to_string()),
            };
        }
        for g in all {
            _ = std::fs::remove_file(place(g).0);
        }
    }
    r
}
fn read_small(p: &Path) -> Option<Vec<u8>> {
    std::fs::metadata(p).ok().filter(|m| m.is_file() && m.len() <= FILE_MAX)?;
    std::fs::read(p).ok()
}

impl Shared {
    // ---------------------------------------------------------------- set up
    /// what lies in state\push\ now, with files that were put there by hand taken in
    fn notices_read(&self) {
        let d = dir(&self.cfg);
        let mut wrong = String::new();
        let mut own = strange(&d);
        own.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
        for p in own {
            match read_small(&p).ok_or("This is not one of the two files.".to_string()).and_then(|b| keep(&d, &[given(&b)?])) {
                Ok(()) => _ = std::fs::remove_file(&p),
                Err(e) => wrong = format!("{}: {}", basename(&p.to_string_lossy()), e),
            }
        }
        let there = |f: &str| !matches!(d.join(f).try_exists(), Ok(false));
        let public = read_json(&d.join("phone.json")).and_then(|v| public_of(&v));
        let sender = read_locked(&d.join("sender.dat")).and_then(|v| sender_of(&v)).map(Arc::new);
        let on = read_json(&d.join("on.json")).and_then(|v| v["on"].as_bool());
        let unsure = on.is_none() && there("on.json");
        if unsure {
            wrong = "The switch could not be read. Set it once more.".into();
        } else if wrong.is_empty() && public.is_none() && there("phone.json") {
            wrong = "What was kept of google-services.json cannot be read. Choose the file again.".into();
        } else if wrong.is_empty() && sender.is_none() && there("sender.dat") {
            wrong = crate::os::says("The key file can only be used in the Windows account it was chosen in. Choose it again.", "The key file can only be used in the account it was chosen in. Choose it again.").into();
        }
        if let (Some(p), Some(s)) = (&public, &sender)
            && p.project != s.project
        {
            wrong = format!("The two files belong to different projects at Google, \"{}\" and \"{}\". Take both from the same one.", p.project, s.project);
        }
        let phones = read_locked(&d.join("phones.dat")).unwrap_or_default();
        let phones = phones.as_object().into_iter().flatten().map(|(id, x)| {
            let s = |k: &str| str_of(x, k).to_string();
            (id.clone(), Phone { name: s("name"), addr: s("addr"), project: s("project"), seal: s("seal"), why: s("why") })
        });
        let mut g = self.notices.g();
        if g.sender.as_ref().map(|s| &s.kid) != sender.as_ref().map(|s| &s.kid) {
            g.access = None;
        }
        (g.public, g.sender, g.wrong, g.phones) = (public, sender, wrong, phones.collect());
        (g.off, g.unsure, g.none) = (on == Some(false), unsure, !there("phone.json") && !there("sender.dat"));
        self.notices.armed.store(!g.reachable().is_empty(), Ordering::Relaxed);
    }
    /// the phones hear when the public part changed, or that there is none any more
    fn notices_changed(&self, before: Option<Value>) {
        let now = self.notices_public();
        if before != now
            && let Some(now) = now
        {
            self.emit(json!({"t": "push", "push": now}));
        }
    }
    fn notices_save(&self, g: &Inner) {
        let v: serde_json::Map<String, Value> = g.phones.iter().map(|(id, p)| (id.clone(), json!({"name": p.name, "addr": p.addr, "project": p.project, "seal": p.seal, "why": p.why}))).collect();
        let d = dir(&self.cfg);
        let _ = std::fs::create_dir_all(&d);
        let _ = write_locked(&d.join("phones.dat"), &Value::Object(v));
        self.notices.armed.store(!g.reachable().is_empty(), Ordering::Relaxed);
    }
    /// "push" of the greeting (Inner::says)
    pub(crate) fn notices_public(&self) -> Option<Value> {
        self.notices.g().says()
    }
    pub(crate) fn notices_greet(&self, mut v: Value) -> Value {
        if let Some(p) = self.notices_public() {
            v["push"] = p;
        }
        v
    }
    /// one of the two files, picked in the window. Whichever it is, it goes to its place
    pub fn notices_file(&self, p: &Path) -> Result<(), String> {
        let was = self.notices_public();
        let b = read_small(p).ok_or("This is not one of the two files: it is too large, or it cannot be read.")?;
        keep(&dir(&self.cfg), &[given(&b)?])?;
        self.notices_read();
        self.notices_changed(was);
        Ok(())
    }
    pub fn notices_on(&self, on: bool) -> Result<(), String> {
        let was = self.notices_public();
        crate::store::write_json(&dir(&self.cfg).join("on.json"), &json!({"on": on})).map_err(|e| e.to_string())?;
        self.notices_read();
        if !on {
            let mut g = self.notices.g();
            g.items.clear();
            g.raw.clear();
            g.went.clear();
        }
        self.notices_changed(was);
        Ok(())
    }
    /// both files, every address and every key, gone from this PC
    pub fn notices_remove(&self) -> Result<(), String> {
        let was = self.notices_public();
        let d = dir(&self.cfg);
        if d.exists() {
            std::fs::remove_dir_all(&d).map_err(|e| format!("Not everything could be deleted: {}", e))?;
        }
        self.notices_read();
        {
            let mut g = self.notices.g();
            g.items.clear();
            g.raw.clear();
            g.went.clear();
            (g.access, g.last) = (None, Value::Null);
        }
        self.notices_changed(was);
        self.node_log("removed", "notifications on the phone: both files and the phones' addresses were deleted".into());
        Ok(())
    }
    /// for the page: what is there, never what stands in it
    pub fn notices_view(&self) -> Value {
        if !strange(&dir(&self.cfg)).is_empty() {
            let was = self.notices_public();
            self.notices_read();
            self.notices_changed(was);
        }
        let peers = self.phone_peers();
        let g = self.notices.g();
        let to = g.reachable();
        let phones: Vec<Value> = peers
            .iter()
            .filter(|p| p["form"] != json!("pc"))
            .map(|p| {
                let x = g.phones.get(str_of(p, "id"));
                json!({"name": p["name"], "ok": to.iter().any(|t| p["id"] == json!(t)), "why": x.map(|x| x.why.clone()).unwrap_or_default()})
            })
            .collect();
        json!({"public": g.public.as_ref().map(|p| p.project.clone()), "sender": g.sender.as_ref().map(|s| s.project.clone()), "wrong": g.wrong, "on": !g.off && !g.unsure, "ready": g.ready(), "phones": phones, "last": g.last})
    }

    // ---------------------------------------------------------------- the phone's side of the link
    /// the address that Google gave a phone, or why it has none. The answer brings the key that its notices are sealed with
    pub(crate) fn notices_address(&self, peer: &str, req: &Value) -> Result<Value, String> {
        let mut g = self.notices.g();
        let project = g.public.as_ref().filter(|_| g.ready()).map(|p| p.project.clone()).ok_or("Notifications through Google are not set up on this PC.")?;
        let addr = ["fid", "token"].into_iter().find_map(|k| req[k].as_str().filter(|a| !a.is_empty()).map(|a| (k, a.to_string())));
        let mut p = g.phones.get(peer).cloned().unwrap_or_default();
        match addr {
            Some((k, a)) => {
                // (Play services may answer with a word like MESSENGER, which is no address; the older kind of address is long)
                if !plain(&a, "-_:.%", 2048) || (k == "token" && a.len() < 60) {
                    return Err("That is no address of Google's.".into());
                }
                (p.name, p.addr, p.project, p.why) = (k.into(), a, project, String::new());
                if p.seal.is_empty() {
                    p.seal = odlink::hex(&new_key());
                }
            }
            None => (p.addr, p.why) = (String::new(), Some(one_line(str_of(req, "why"), 160)).filter(|w| !w.is_empty()).unwrap_or("It has no address at Google.".into())),
        }
        let seal = p.seal.clone();
        let has = !p.addr.is_empty();
        g.phones.insert(peer.into(), p);
        self.notices_save(&g);
        Ok(if has { json!({"seal": seal}) } else { json!({}) })
    }
    /// a phone that was removed
    pub(crate) fn notices_forget(&self, peer: &str) {
        let mut g = self.notices.g();
        g.items.retain(|i| i.peer != peer);
        g.went.retain(|i| i.peer != peer);
        if g.phones.remove(peer).is_some() {
            self.notices_save(&g);
        }
    }

    // ---------------------------------------------------------------- what is told
    /// the words of a card or a question, unless its project stays on this PC
    fn notice_card(&self, v: &Value) -> (About, Value) {
        let (sid, req) = (str_of(v, "sid"), str_of(v, "reqId"));
        let about = About::Card { sid: sid.into(), req: req.into() };
        if !self.phone_sid_visible(sid) {
            return (about, json!({"k": "hidden_card"}));
        }
        let mut b = json!({"k": "card", "sid": sid, "reqId": req});
        if !self.phone_sid_locked(sid) {
            let c = self.phone_card(sid, v);
            (b["who"], b["tool"], b["what"]) = (json!(one_line(str_of(&c, "projectName"), 80)), json!(one_line(str_of(&c, "tool"), 40)), json!(one_line(str_of(&c, "what"), 80)));
        }
        (about, b)
    }
    fn notice_questions(&self, first: bool) -> Vec<(About, Value)> {
        let all = self.phone_open_escalations();
        let mut g = self.notices.g();
        let known = g.known.get_or_insert_with(HashSet::new);
        let new: Vec<Value> = all.into_iter().filter(|e| known.insert(str_of(e, "id").to_string()) && !first).collect();
        drop(g);
        new.iter()
            .map(|e| {
                let (eid, pid) = (str_of(e, "id"), str_of(e, "pid"));
                let mut b = json!({"k": "escalation", "eid": eid, "pid": pid});
                // (no question: something can be tried)
                if crate::checkin::is(e) {
                    b["kind"] = e["kind"].clone();
                }
                if self.phone_open(pid).is_ok() {
                    let t = str_of(e, "text");
                    let (stopped, t) = t.strip_prefix(crate::halts::LEAD).filter(|_| e["kind"] == json!(crate::halts::STOPPED)).map_or((false, t), |t| (true, t));
                    (b["who"], b["what"]) = (json!(one_line(str_of(e, "projectName"), 80)), json!(one_line(t, 80)));
                    if stopped {
                        b["kind"] = e["kind"].clone();
                    }
                }
                (About::Question(eid.into()), b)
            })
            .collect()
    }
    /// between the try before and this one the owner may have hidden the project, or locked it to this PC: then no word of it goes along
    fn notice_hush(&self, b: &mut Value) {
        let (sid, pid) = (str_of(b, "sid"), str_of(b, "pid"));
        if !sid.is_empty() && !(self.phone_sid_visible(sid) && !self.phone_sid_locked(sid)) || !pid.is_empty() && self.phone_open(pid).is_err() {
            for k in ["who", "tool", "what", "about"] {
                b.as_object_mut().map(|m| m.remove(k));
            }
        }
    }
    /// it still waits for the owner
    fn notice_open(&self, a: &About) -> bool {
        match a {
            About::Card { sid, req } => {
                let c = self.lock();
                c.by_sid.get(sid).and_then(|l| c.lives.get(l)).is_some_and(|l| l.pending.iter().any(|p| p.0 == *req))
            }
            About::Question(eid) => self.phone_open_escalations().iter().any(|e| e["id"] == json!(eid)),
            About::Other => true,
        }
    }
    /// what went through Google and does not wait any more is taken back. `questions` = one of those may be over too
    fn notice_over(&self, questions: bool) {
        let list: Vec<Item> = self.notices.g().went.iter().filter(|w| questions || matches!(w.about, About::Card { .. })).cloned().collect();
        for w in list.iter().filter(|w| !self.notice_open(&w.about)) {
            let name = w.about.name();
            // (its number first: from now on the link's own word of it carries the same)
            let id = self.notices.done_id(&w.peer, &name).unwrap_or(0);
            let more = {
                let mut g = self.notices.g();
                g.went.retain(|x| x.peer != w.peer || x.about != w.about);
                g.went.iter().any(|x| x.peer == w.peer && x.body["k"] == json!("hidden_card"))
            };
            let mut b = json!({"k": "done"});
            match (w.body["reqId"].is_string(), w.body["eid"].is_string()) {
                (true, _) => b["reqId"] = w.body["reqId"].clone(),
                (_, true) => b["eid"] = w.body["eid"].clone(),
                // (of a hidden project the phone knows only that something waits: said when nothing does any more)
                _ if more => continue,
                _ => b["hidden"] = json!(true),
            }
            self.notice_queue(std::slice::from_ref(&w.peer), id, About::Other, b);
        }
    }
    fn notice_queue(&self, to: &[String], id: u64, about: About, mut body: Value) {
        (body["id"], body["at"]) = (json!(id), json!(now_ms()));
        let live: Vec<bool> = to.iter().map(|p| self.phones.connected(p) > 0).collect();
        let mut g = self.notices.g();
        for (p, live) in to.iter().zip(live) {
            // (a quick phone may have said so already)
            if !g.told.contains(&(p.clone(), id)) && g.items.len() < QUEUE {
                g.items.push(Item { peer: p.clone(), id, about: about.clone(), body: body.clone(), due: Instant::now() + if live { WAIT } else { Duration::ZERO }, again: false });
            }
        }
    }

    // ---------------------------------------------------------------- sending
    /// one notice to one phone, through Google
    fn notice_send(&self, peer: &str, body: &Value) -> Result<(), Said> {
        let (way, sender, phone, pass) = {
            let g = self.notices.g();
            let way = match g.stand_in {
                Some(p) => Way::StandIn(p),
                None if self.cfg.test_mode => return Err(Said::No("A test sends nothing to Google.".into())),
                None => Way::Google,
            };
            let s = g.sender.clone().filter(|_| g.reachable().iter().any(|p| p == peer)).ok_or(Said::No("Notifications are switched off.".into()))?;
            (way, s, g.phones[peer].clone(), g.access.clone().filter(|a| a.1 > Instant::now()))
        };
        let (n, c) = odlink::unhex(&phone.seal).and_then(|k| seal(&k, body).ok()).ok_or(Said::No("The notification could not be sealed.".into()))?;
        let pass = match pass {
            Some(p) => p.0,
            None => {
                let a = google::access(way, &sender)?;
                self.notices.g().access = Some(a.clone());
                a.0
            }
        };
        google::send(way, &sender.project, &pass, (&phone.name, &phone.addr), &json!({"n": n, "c": c}), if body["k"] == json!("done") { How::Quiet } else { How::Wake })
    }
    /// what became of it: kept for the page, and whether to try once more, and when
    fn notice_done(&self, peer: &str, r: &Result<(), Said>, again: bool) -> Option<Duration> {
        let name = self.phone_peers().iter().find(|p| p["id"] == json!(peer)).map(|p| str_of(p, "name").to_string()).unwrap_or_default();
        let (text, next) = match r {
            Ok(()) => (String::new(), None),
            Err(Said::Gone) => ("Google does not know this phone's address any more. It gets a new one the next time Vabrik is opened on the phone.".into(), None),
            Err(Said::Pass) => ("Google did not take the pass for sending.".into(), Some(Duration::ZERO)),
            Err(Said::Later0(t)) => (t.clone(), Some(Duration::from_secs(15))),
            Err(Said::Later(s, t)) => (t.clone(), (*s <= 900).then(|| Duration::from_secs(*s))),
            Err(Said::No(t)) => (t.clone(), None),
        };
        {
            let mut g = self.notices.g();
            match r {
                Err(Said::Gone) => {
                    if let Some(p) = g.phones.get_mut(peer) {
                        (p.addr, p.why) = (String::new(), "It needs a new address: open Vabrik on it once.".into());
                    }
                    self.notices_save(&g);
                }
                Err(Said::Pass) => g.access = None,
                _ => {}
            }
            g.last = json!({"at": now_ms(), "ok": r.is_ok(), "text": text, "phone": name});
        }
        self.node_log(if r.is_ok() { "phone" } else { "refused" }, if r.is_ok() { format!("a notification went to {} through Google, sealed", name) } else { format!("no notification to {}: {}", name, text) });
        next.filter(|_| !again)
    }
    /// "Send a test notice": to every phone, now. Ok = to how many
    pub fn notices_test(&self) -> Result<usize, String> {
        let to = self.notices.g().reachable();
        if to.is_empty() {
            return Err("No phone has an address yet. Open Vabrik on your phone once, so that it gets one.".into());
        }
        for p in &to {
            let id = self.notices.g().next_id();
            let body = json!({"k": "test", "id": id, "at": now_ms()});
            let mut r = self.notice_send(p, &body);
            if self.notice_done(p, &r, false) == Some(Duration::ZERO) {
                r = self.notice_send(p, &body);
                self.notice_done(p, &r, true);
            }
            if r.is_err() {
                let t = str_of(&self.notices.g().last, "text").to_string();
                return Err(t);
            }
        }
        Ok(to.len())
    }
    /// the queue's thread
    pub(crate) fn notices_start(self: &Arc<Self>) {
        let me = self.clone();
        self.notices_read();
        std::thread::spawn(move || {
            _ = me.notice_questions(true);
            let mut looked = Instant::now();
            while !me.quitting.load(Ordering::SeqCst) {
                let (raw, questions, to) = {
                    let mut g = me.notices.g();
                    if g.raw.is_empty() && !g.projects {
                        let next = g.items.iter().map(|i| i.due.saturating_duration_since(Instant::now())).min().unwrap_or(Duration::from_secs(1));
                        g = me.notices.cv.wait_timeout(g, next.clamp(Duration::from_millis(10), Duration::from_secs(1))).map(|x| x.0).unwrap_or_else(|e| e.into_inner().0);
                    }
                    (std::mem::take(&mut g.raw), std::mem::take(&mut g.projects), g.reachable())
                };
                // (files that are there and could not be used: another program may have held them)
                if looked.elapsed() > Duration::from_secs(60) {
                    looked = Instant::now();
                    if me.notices_public().is_none() {
                        me.notices_read();
                        me.notices_changed(None);
                    }
                }
                for v in raw {
                    if str_of(&v, "t") == "approval" {
                        let (a, b) = me.notice_card(&v);
                        me.notice_queue(&to, me.notices.id_of(&a.name()), a, b);
                        continue;
                    }
                    // an answer: only for the phone whose message it was
                    let (sid, peer) = (str_of(&v, "sid"), str_of(&v, "peer").to_string());
                    let about = if me.phone_sid_locked(sid) { "" } else { str_of(&v, "about") };
                    if let Some(e) = me.phone_answer(sid, v["aborted"] == json!(true), about) {
                        me.phones.asked_done(sid, &peer, str_of(&v, "about"));
                        if to.contains(&peer) && !e.is_null() {
                            me.notice_queue(&[peer], v["id"].as_u64().unwrap_or(0), About::Other, json!({"k": "answered", "sid": sid, "about": e["about"], "failed": e["failed"]}));
                        }
                    }
                }
                if questions {
                    for (a, b) in me.notice_questions(false) {
                        let tried = b["kind"] == json!(crate::checkin::CHECKIN);
                        let to: Vec<String> = to.iter().filter(|p| !tried || !me.phone_app_before(p, crate::checkin::APP)).cloned().collect();
                        me.notice_queue(&to, me.notices.id_of(&a.name()), a, b);
                    }
                }
                me.notice_over(questions);
                let due: Vec<Item> = {
                    let mut g = me.notices.g();
                    let now = Instant::now();
                    g.items.extract_if(.., |i| i.due <= now).collect()
                };
                for mut i in due {
                    if !me.notice_open(&i.about) {
                        continue;
                    }
                    me.notice_hush(&mut i.body);
                    let r = me.notice_send(&i.peer, &i.body);
                    if r.is_ok() && i.about != About::Other {
                        let mut g = me.notices.g();
                        g.went.push_back(i.clone());
                        if g.went.len() > QUEUE {
                            g.went.pop_front();
                        }
                    }
                    if let Some(d) = me.notice_done(&i.peer, &r, i.again) {
                        me.notices.g().items.push(Item { due: Instant::now() + d, again: true, ..i });
                    }
                }
            }
        });
    }
    /// the self-test's own server takes Google's place, on 127.0.0.1. Only its code calls this
    pub(crate) fn notices_stand_in(&self, port: u16) {
        self.notices.g().stand_in = Some(port);
    }
}

// ---------------------------------------------------------------- a try by hand
/// `--try-notices`: does it work with the owner's own files? For whoever sets it up, beside a Vabrik that runs: it reads and
/// writes state\push\ of the state folder QD_STATE names, looks at the list of paired devices, and touches nothing else.
///   --try-notices              takes the two files in, signs in at Google, and asks whether sending is allowed (nothing is delivered)
///   --try-notices phone        the same, and a test notice to each paired phone that gave its address
///   --try-notices phone card   instead of the test notice a made-up card, and half a minute later the word that it is over
///   --try-notices phone answer instead of it the word that an answer is ready
///   ... from <state folder>    the locked-up files of that folder are taken over first (for a test with a state of its own)
/// What it says names no project, account, key or address.
pub fn try_main(args: &[String]) -> i32 {
    let rest: Vec<&str> = args.iter().skip_while(|a| *a != "--try-notices").skip(1).map(|a| a.as_str()).collect();
    let (rest, from) = match rest[..] {
        [ref r @ .., "from", f] => (r.to_vec(), Some(f)),
        _ => (rest, None),
    };
    let phone = match rest[..] {
        [] => None,
        ["phone"] => Some("test"),
        ["phone", k @ ("card" | "answer")] => Some(k),
        _ => {
            println!("--try-notices [phone [card|answer]] [from <state folder>]");
            return 2;
        }
    };
    let state = std::env::var("QD_STATE").unwrap_or_default();
    if state.is_empty() || !Path::new(&state).is_dir() || std::env::var("QD_TEST").as_deref() == Ok("1") {
        println!("QD_STATE has to name the state folder, and QD_TEST must not be set.");
        return 2;
    }
    i32::from(!try_out(Path::new(&state), phone, from.map(Path::new), Way::Google, Duration::from_secs(30), &mut |l| println!("{}", l)))
}
/// `phone` = what goes to the phones: "test", "card" or "answer"; `pause` = how long a card hangs before it is over
pub(crate) fn try_out(state: &Path, phone: Option<&str>, from: Option<&Path>, way: Way, pause: Duration, say: &mut dyn FnMut(String)) -> bool {
    let d = state.join("push");
    match try_files(&d, from.map(|f| f.join("push")).as_deref()) {
        Ok(t) => say(format!("Files: yes. {}", t)),
        Err(e) => {
            say(format!("Files: no. {} Nothing was changed.", e));
            return false;
        }
    }
    let Some(s) = read_locked(&d.join("sender.dat")).and_then(|v| sender_of(&v)) else { return false };
    let words = |s: Said| match s {
        Said::Gone => "Google does not know this address any more. Open Vabrik on the phone once.".to_string(),
        Said::Pass => "Google did not take the pass it had just given.".into(),
        Said::Later(_, t) | Said::Later0(t) | Said::No(t) => t,
    };
    let pass = match google::access(way, &s) {
        Ok(a) => a.0,
        Err(e) => {
            say(format!("Sign-in at Google: no. {}", words(e)));
            return false;
        }
    };
    say("Sign-in at Google: yes.".into());
    let one = |addr: (&str, &str), key: &[u8], how: How, mut body: Value| {
        let now = now_ms();
        (body["id"], body["at"]) = (json!(now), json!(now));
        let (n, c) = seal(key, &body).map_err(|_| Said::No("The notification could not be sealed.".into()))?;
        google::send(way, &s.project, &pass, addr, &json!({"n": n, "c": c}), how)
    };
    // (an address that nobody has: that it is wrong is said only to who may send)
    match one(("token", &format!("nobody:{}", "A".repeat(140))), &new_key(), How::Check, json!({"k": "test"})) {
        Ok(()) | Err(Said::Gone) => say("Sending: allowed for this project. The address was made up and Google was asked to deliver nothing.".into()),
        Err(e) => {
            say(format!("Sending: no. {}", words(e)));
            return false;
        }
    }
    let Some(what) = phone else { return true };
    let paired: HashSet<String> = read_json(&state.join("nodes").join("peers.json")).and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().filter(|p| p["kind"] == json!("phone")).map(|p| str_of(p, "id").to_string()).collect();
    let phones = read_locked(&d.join("phones.dat")).unwrap_or_default();
    let phones: Vec<&Value> = phones.as_object().into_iter().flatten().filter(|(id, p)| paired.contains(*id) && !str_of(p, "addr").is_empty() && str_of(p, "project") == s.project).map(|x| x.1).collect();
    if phones.is_empty() {
        say("Test notice: no. No paired phone has given its address yet. Open Vabrik on the phone once while this PC's runs.".into());
        return false;
    }
    let mut all = true;
    let mut each = |name: &str, how: How, body: Value| {
        for (i, p) in phones.iter().enumerate() {
            let r = one((str_of(p, "name"), str_of(p, "addr")), &odlink::unhex(str_of(p, "seal")).unwrap_or_default(), how, body.clone());
            all &= r.is_ok();
            say(format!("{}, phone {} of {}: {}", name, i + 1, phones.len(), r.map(|_| "Google took it. Look at the phone.".to_string()).unwrap_or_else(|e| format!("no. {}", words(e)))));
        }
    };
    match what {
        "card" => {
            // (a number of its own each time: the phone never shows a card again that is over)
            let req = format!("try-{}", rand_hex(6));
            each("Made-up card", How::Wake, json!({"k": "card", "sid": "", "reqId": req, "who": "Vabrik", "tool": "", "what": "this is a test"}));
            std::thread::sleep(pause);
            each("The card is over", How::Quiet, json!({"k": "done", "reqId": req}));
        }
        "answer" => each("Made-up answer", How::Wake, json!({"k": "answered", "sid": "", "about": "This is a test", "failed": false})),
        _ => each("Test notification", How::Wake, json!({"k": "test"})),
    }
    all
}
/// both files, locked up and tried; plain ones are deleted only after that. An error changes nothing
fn try_files(d: &Path, from: Option<&Path>) -> Result<String, String> {
    let own = if from.is_none() { strange(d) } else { vec![] };
    let mut all: Vec<Given> = vec![];
    match from {
        Some(f) => {
            let (p, s) = (read_json(&f.join("phone.json")).and_then(|v| public_of(&v)), read_locked(&f.join("sender.dat")).filter(signs));
            let (p, s) = p.zip(s).ok_or(crate::os::says("The other folder has no locked-up files that this Windows account can use.", "The other folder has no locked-up files that this account can use."))?;
            all.extend([Given::Public(p), Given::Sender(s)]);
        }
        None => {
            for p in &own {
                all.push(read_small(p).ok_or("One file is too large, or it cannot be read.".to_string()).and_then(|b| given(&b)).map_err(|e| format!("One file cannot be used. {}", e))?);
            }
        }
    }
    if all.len() > 2 || (all.len() == 2 && all[0].name() == all[1].name()) {
        return Err("There is more than one file of the same kind. Leave only the one that is to be used.".into());
    }
    let (mut public, mut sender) = (read_json(&d.join("phone.json")).and_then(|v| public_of(&v)).map(|p| p.project), read_locked(&d.join("sender.dat")).filter(signs).map(|v| str_of(&v, "project_id").to_string()));
    for g in &all {
        match g {
            Given::Public(p) => public = Some(p.project.clone()),
            Given::Sender(v) => sender = Some(str_of(v, "project_id").into()),
        }
    }
    let public = public.ok_or("google-services.json is not there.")?;
    let sender = sender.ok_or(crate::os::says("The key file is not there, or this Windows account cannot use the one that was locked up.", "The key file is not there, or this account cannot use the one that was locked up."))?;
    if public != sender {
        return Err("The two files belong to different projects at Google. Take both from the same one.".into());
    }
    if all.is_empty() {
        return Ok("Both were locked up already, and the key signs.".into());
    }
    keep(d, &all)?;
    let left = own.iter().filter(|p| std::fs::remove_file(p).is_err()).count();
    let t = crate::os::says("Both are kept, the key locked up for this Windows account. It was read back, and its public half knows its signature.", "Both are kept, the key locked up for this account. It was read back, and its public half knows its signature.");
    Ok(match (from.is_some(), left) {
        (true, _) => t.into(),
        (_, 0) => format!("{} The plain files are deleted.", t),
        _ => format!("{} But a plain file could not be deleted: delete it in the folder \"push\" by hand.", t),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a notice that is tried again says nothing of a chat that was hidden or locked to this PC since
    #[test]
    fn a_notice_that_waited_says_nothing_of_a_hidden_chat() {
        let (base, be) = crate::core::of_test(&["kept"]);
        let of = |dir: &str| {
            let sid = crate::core::chat_of_test(&be, &base.join(dir), &["Hello"]);
            let mut b = json!({"k": "card", "sid": sid, "reqId": "r1", "who": "Shop", "tool": "bash", "what": "ls clients"});
            be.notice_hush(&mut b);
            b
        };
        let (open, shut) = (of("work"), of("kept"));
        assert!(str_of(&open, "what") == "ls clients" && shut["reqId"] == json!("r1") && !shut.to_string().contains("clients") && !shut.to_string().contains("Shop"), "{} {}", open, shut);
        let mut gone = json!({"k": "escalation", "pid": "p-none", "who": "Shop", "what": "Which one?"});
        be.notice_hush(&mut gone);
        assert!(gone["what"].is_null() && gone["who"].is_null());
        let _ = std::fs::remove_dir_all(base);
    }
    fn public(project: &str, package: &str) -> Value {
        json!({"project_info": {"project_number": "123456", "project_id": project, "storage_bucket": "x"}, "client": [
            {"client_info": {"mobilesdk_app_id": "1:123456:android:other", "android_client_info": {"package_name": "com.example.other"}}, "api_key": [{"current_key": "other"}]},
            {"client_info": {"mobilesdk_app_id": "1:123456:android:abc", "android_client_info": {"package_name": package}}, "api_key": [{"current_key": "AIzaTest_-1"}]}]})
    }

    /// null makes a phone delete its address and its key: only said when the owner removed it or switched it off
    #[test]
    fn a_phone_hears_none_only_when_there_is_none() {
        let sender = Sender { project: "p-1".into(), email: String::new(), kid: String::new(), key: Key::read(&Key::made().unwrap()).unwrap() };
        let mut i = Inner { none: true, ..Default::default() };
        assert_eq!(i.says(), Some(Value::Null));
        // (one file is there, the other not yet, or not to be read now)
        i.none = false;
        i.public = Some(Public { project: "p-1".into(), sender: "1".into(), app: "a".into(), key: "k".into() });
        assert_eq!(i.says(), None);
        i.sender = Some(Arc::new(sender));
        assert_eq!(i.says().unwrap()["project"], json!("p-1"));
        i.unsure = true;
        assert!(i.says().is_none() && i.reachable().is_empty());
        (i.unsure, i.off) = (false, true);
        assert_eq!(i.says(), Some(Value::Null));
    }

    #[test]
    fn each_file_is_known_by_what_is_in_it_and_a_wrong_one_is_told_in_words() {
        let say = |v: &Value| match given(v.to_string().as_bytes()) {
            Ok(Given::Public(p)) => format!("public {} {} {} {}", p.project, p.sender, p.app, p.key),
            Ok(Given::Sender(v)) => format!("sender {}", v["project_id"]),
            Err(e) => e,
        };
        assert_eq!(say(&public("my-notices", PACKAGE)), "public my-notices 123456 1:123456:android:abc AIzaTest_-1");
        assert!(say(&public("my-notices", "com.example.x")).contains("for another app") && say(&public("a/../b", PACKAGE)).contains("damaged") && say(&json!({"a": 1})).contains("not one of the two files"));
        let mut s = json!({"type": "service_account", "project_id": "my-notices", "private_key_id": "ab12", "private_key": Key::made().unwrap(), "client_email": "x@my-notices.iam.gserviceaccount.com", "token_uri": "https://example.com/take"});
        assert_eq!(say(&s), "sender \"my-notices\"");
        // (where the file says the pass should go is not kept at all)
        let Ok(Given::Sender(kept)) = given(s.to_string().as_bytes()) else { panic!() };
        assert!(kept["token_uri"].is_null());
        s["private_key"] = json!("-----BEGIN PRIVATE KEY-----\nQUJD\n-----END PRIVATE KEY-----\n");
        assert!(say(&s).contains("damaged") && !say(&s).contains("QUJD"));
    }

    /// what was written is read back, unlocked and tried before it takes its place (and before anything plain is deleted)
    #[test]
    fn what_cannot_be_used_after_it_was_written_changes_nothing() {
        let d = std::env::temp_dir().join(format!("od-keep-{}-{}", std::process::id(), now_ms()));
        std::fs::create_dir_all(&d).unwrap();
        let file = |pem: &str| given(json!({"type": "service_account", "project_id": "p-1", "private_key_id": "k", "private_key": pem, "client_email": "x@p-1.iam.gserviceaccount.com"}).to_string().as_bytes()).ok().unwrap();
        let app = || given(public("p-1", PACKAGE).to_string().as_bytes()).ok().unwrap();
        let (old, new) = (file(&Key::made().unwrap()), file(&Key::made().unwrap()));
        std::fs::write(d.join("phone.json"), "as it was").unwrap();
        keep(&d, &[old]).unwrap();
        let state = || {
            let mut l: Vec<(PathBuf, Vec<u8>)> = std::fs::read_dir(&d).unwrap().flatten().map(|e| (e.path(), std::fs::read(e.path()).unwrap())).collect();
            l.sort();
            l
        };
        let (was, other) = (state(), file(&Key::made().unwrap()).bytes().unwrap());
        // a byte is wrong; half of it; another key, whole; a full disk
        for how in 0..4 {
            let put = |p: &Path, b: &[u8]| match (p.ends_with("sender.new"), how) {
                (true, 0) => write_whole(p, &[&b[..b.len() - 1], &[b[b.len() - 1] ^ 1]].concat()),
                (true, 1) => write_whole(p, &b[..b.len() / 2]),
                (true, 2) => write_whole(p, &other),
                (true, _) => Err("full".into()),
                _ => write_whole(p, b),
            };
            assert!(keep_by(&d, &[app(), new_of(&new)], &put).is_err() && state() == was, "{}", how);
        }
        assert!(keep(&d, &[app(), new_of(&new)]).is_ok() && new.is_in(&d.join("sender.dat")) && state().len() == 2);
        let _ = std::fs::remove_dir_all(&d);
    }
    fn new_of(g: &Given) -> Given {
        match g {
            Given::Sender(v) => Given::Sender(v.clone()),
            Given::Public(_) => panic!(),
        }
    }

    /// the part of the phone's receiver that only Android compiles, and no test can run, reads nothing of a message by itself: it
    /// leaves that to `push::brought`, which --selftest-notices gives the very messages that go to Google
    #[test]
    fn the_phones_receiver_reads_a_message_only_where_it_is_tested() {
        let s = include_str!("../android/src/google.rs");
        let f = s.split("unsafe fn brought(").nth(1).and_then(|f| f.split("\n}").next()).expect("the receiver");
        assert!(f.contains("push::brought(&book, |k| get(k).unwrap_or_default(), push::now_ms())"));
        assert_eq!((f.matches("get(").count(), f.matches("(it,").count()), (1, 1), "a field is read outside of push::brought");
    }

    #[test]
    fn numbers_rise_and_a_thing_keeps_its_own() {
        let n = Notices::default();
        let (a, b) = (n.id_of("card:1"), n.id_of("card:2"));
        assert!(b > a && n.id_of("card:1") == a);
        let c = n.tap(&json!({"t": "working", "sid": "s", "on": false}), Some(&("p".into(), "x".into()))).unwrap();
        assert!(c > b && a >= now_ms() - 5000);
        // (nobody to tell: nothing is kept)
        assert!(n.g().raw.is_empty() && n.tap(&json!({"t": "approval"}), None).is_none());
    }
}
