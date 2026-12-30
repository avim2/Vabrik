// Notices that come although Android has put the app to sleep: the PC sends them through Google's push service, sealed (odlink's
// seal.rs), and the phone opens them. Google learns that a notice came, when, and for which phone; never what it says.
//
// Here is everything that is not Android itself, so that the tests can play Google and the phone (`Phone`); google.rs is the real one:
//   - the greeting of a PC says which of the owner's Google projects to use ("push"), or null: switched off or removed. A PC that
//     does not name it at all changes nothing.
//   - the phone gets an address there, in two steps: an installation of the project (over https, `installation`), and with its pass an
//     address from Play services (`register`). There are two kinds. The older one is a token. The newer one is the installation's own
//     number (fid); Google's library gets it on newer phones over an interface that is not public, on others by sending the project's
//     key along in the same request. That key is sent here too, and the answer shows which kind it is.
//   - the PC is told the address ("push_token") and answers with the key for the seal.
//   - a notice that came is shown once, whichever way it came first, and not when it is a day old.
// All of it is kept in push.json beside the pairings: it goes with "Forget", and with the PC's null.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// an address is asked for anew after this time, as Google's own library does
const WEEK: u64 = 7 * DAY;
const DAY: u64 = 86_400_000;
/// how many notices are remembered as shown
const SHOWN: usize = 300;
/// how the name of the notice "something waits on the PC" ends (bell.rs)
const HIDDEN: &str = "|hidden:";
/// SHA-1 of "[DEFAULT]", the name every app's first project has in Google's library
const APP_HASH: &str = "R1dAH9Ui7M-ynoznwBdw01tLxhI";
/// the versions of Google's library whose way this follows; their services want to see one
const LIKE: &str = "a:19.0.1";
const LIKE_PUSH: &str = "fcm-25.1.0";
pub const NO_PLAY: &str = "This phone has no Google Play services.";

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
fn g<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

/// what the phone's system does for this
pub trait Phone: Send + Sync {
    /// one question to Google's service for installations: how, the path, more headers, and what is sent. (its status, its answer)
    fn ask(&self, how: &str, path: &str, head: &[(&str, &str)], body: Option<&Value>) -> Result<(u16, String), String>;
    /// Play services' answer to a request for an address: the address, or Google's word for what is wrong
    fn register(&self, extras: &[(&str, &str)]) -> Result<String, String>;
    fn facts(&self) -> Result<Facts, String>;
}
/// what Google asks of the phone and the app
#[derive(Clone, Default)]
pub struct Facts {
    pub play: String,
    pub android: String,
    /// this app: its number, its version, the SHA-1 of its certificate, its package
    pub code: String,
    pub version: String,
    pub cert: String,
    pub package: String,
}
/// the owner's project at Google: its public part, as the PC tells it
#[derive(Clone, Debug, PartialEq)]
struct Project {
    project: String,
    sender: String,
    app: String,
    key: String,
}
impl Project {
    fn of(v: &Value) -> Option<Project> {
        let p = Project { project: g(v, "project").into(), sender: g(v, "sender").into(), app: g(v, "app").into(), key: g(v, "key").into() };
        // (it becomes part of an address)
        let plain = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b));
        (plain(&p.project) && [&p.sender, &p.app, &p.key].iter().all(|t| plain(t))).then_some(p)
    }
}
#[derive(Clone, Debug, PartialEq)]
enum Addr {
    Token(String),
    Fid(String),
}

// ---------------------------------------------------------------- what is kept
/// {"pcs": {<pc>: {"app", "seal"}}, "at": {<app>: {"fid", "refresh", "project", "key", "sender", "kind", "addr", "when", "code"}}, "shown": [..],
/// "hidden": {<pc>: <number of its last word about hidden projects>}}
pub struct Book {
    file: PathBuf,
}
/// the app and the receiver of a push are two threads of one program
static ONE: Mutex<()> = Mutex::new(());
/// two links one after the other do not ask Google at the same time
static ASKING: Mutex<()> = Mutex::new(());

impl Book {
    pub fn new(dir: &Path) -> Book {
        Book { file: dir.join("push.json") }
    }
    fn read(&self) -> Value {
        let v = std::fs::read(&self.file).ok().and_then(|t| serde_json::from_slice::<Value>(&t).ok()).filter(Value::is_object);
        v.unwrap_or(json!({}))
    }
    fn change<R>(&self, f: impl FnOnce(&mut Value) -> R) -> R {
        let _l = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let old = self.read();
        let mut v = old.clone();
        for k in ["pcs", "at", "hidden"] {
            if !v[k].is_object() {
                v[k] = json!({});
            }
        }
        if !v["shown"].is_array() {
            v["shown"] = json!([]);
        }
        let r = f(&mut v);
        if v != old {
            let tmp = self.file.with_extension("tmp");
            if std::fs::write(&tmp, v.to_string()).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
        r
    }
    fn at(&self, app: &str) -> Value {
        self.read()["at"][app].clone()
    }
    /// whether this notice is still to be shown, over the link or through Google: true the first time, unless what it is about was
    /// done meanwhile. It counts as shown from now on
    pub fn wanted(&self, pc: &str, name: &str, id: u64) -> bool {
        self.first(pc, id) && if name.ends_with(HIDDEN) { self.latest(pc, id) } else { !self.is_done(name) }
    }
    /// all the cards of hidden projects share one notice, up or down. So the PC's latest word about them counts, in whichever order they
    /// come (its numbers rise): an older one changes nothing any more
    fn latest(&self, pc: &str, id: u64) -> bool {
        self.change(|v| {
            let is = v["hidden"][pc].as_u64().is_none_or(|last| id > last);
            if is {
                v["hidden"][pc] = json!(id);
            }
            is
        })
    }
    fn first(&self, pc: &str, id: u64) -> bool {
        self.note(format!("{}|{}", pc, id))
    }
    /// what a notice of this name was about is done, so one that is still on its way is not shown
    pub fn done(&self, name: &str) {
        self.note(format!("done {}", name));
    }
    fn is_done(&self, name: &str) -> bool {
        self.read()["shown"].as_array().is_some_and(|l| l.contains(&json!(format!("done {}", name))))
    }
    fn note(&self, what: String) -> bool {
        // (most calls find nothing to write)
        self.change(|v| {
            let l = v["shown"].as_array_mut().unwrap();
            let x = json!(what);
            if l.contains(&x) {
                return false;
            }
            l.push(x);
            let more = l.len().saturating_sub(SHOWN);
            l.drain(..more);
            true
        })
    }
}

// ---------------------------------------------------------------- an address at Google
/// after each greeting. `call` asks the PC
pub fn greeted(book: &Book, phone: &dyn Phone, pc: &str, hello: &Value, now: u64, call: &dyn Fn(&str, Value) -> Result<Value, String>) {
    let _l = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    // (what a PC does not name, it does not know at the moment)
    let Some(v) = hello.get("push") else { return };
    let p = Project::of(v);
    if v.is_null() {
        book.change(|v| v["pcs"].as_object_mut().unwrap().remove(pc));
    }
    leave(book, phone, p.as_ref().map(|p| p.app.as_str()));
    let Some(p) = p else { return };
    let said = match address(book, phone, &p, now) {
        Ok(Addr::Token(t)) => json!({"token": t}),
        Ok(Addr::Fid(f)) => json!({"fid": f}),
        Err(why) => json!({"token": null, "why": why}),
    };
    let there = said["why"].is_null();
    if let Some(seal) = call("push_token", said).ok().filter(|_| there).and_then(|v| v["seal"].as_str().map(String::from)) {
        if odlink::unhex(&seal).is_some_and(|k| k.len() == 32) {
            book.change(|v| v["pcs"][pc] = json!({"app": p.app, "seal": seal}));
        }
    }
}
/// the owner forgets this PC here
pub fn forget(book: &Book, phone: &dyn Phone, pc: &str) {
    book.change(|v| v["pcs"].as_object_mut().unwrap().remove(pc));
    let _l = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    leave(book, phone, None);
}
/// installations that no PC uses any more are deleted at Google (all but `stays`, which is being set up). One that could not be
/// deleted, because there is no network, is tried again after the next greeting
fn leave(book: &Book, phone: &dyn Phone, stays: Option<&str>) {
    let v = book.read();
    let used = |app: &str| v["pcs"].as_object().into_iter().flatten().any(|(_, p)| g(p, "app") == app);
    for (app, a) in v["at"].as_object().into_iter().flatten().filter(|(app, _)| Some(app.as_str()) != stays && !used(app)) {
        let Ok(f) = phone.facts() else { return };
        let pass = format!("FIS_v2 {}", g(a, "refresh"));
        let mut head = heads(&f, g(a, "key"));
        head.push(("Authorization", &pass));
        let path = format!("projects/{}/installations/{}", g(a, "project"), g(a, "fid"));
        // (401, 404: there is no such installation)
        if phone.ask("DELETE", &path, &head, None).is_ok_and(|(s, _)| matches!(s, 200..=299 | 401 | 404)) {
            book.change(|v| v["at"].as_object_mut().unwrap().remove(app));
        }
    }
}
fn heads<'a>(f: &'a Facts, key: &'a str) -> Vec<(&'static str, &'a str)> {
    vec![("x-goog-api-key", key), ("X-Android-Package", &f.package), ("X-Android-Cert", &f.cert)]
}
/// this phone's address for that project: the one it has, or a new one
fn address(book: &Book, phone: &dyn Phone, p: &Project, now: u64) -> Result<Addr, String> {
    let f = phone.facts()?;
    let had = book.at(&p.app);
    let kept = || {
        let a = g(&had, "addr");
        let fid = g(&had, "kind") == "fid";
        ((fid || is_token(a)) && !a.is_empty() && g(&had, "sender") == p.sender).then(|| if fid { Addr::Fid(a.into()) } else { Addr::Token(a.into()) })
    };
    if g(&had, "code") == f.code && now.saturating_sub(had["when"].as_u64().unwrap_or(0)) < WEEK {
        if let Some(a) = kept() {
            return Ok(a);
        }
    }
    let r = (|| {
        for fresh in [false, true] {
            let (fid, pass) = installation(book, phone, p, &f, fresh)?;
            match register(phone, p, &f, &fid, &pass) {
                Ok(a) => {
                    let (kind, t) = match &a {
                        Addr::Token(t) => ("token", t),
                        Addr::Fid(t) => ("fid", t),
                    };
                    book.change(|v| {
                        for (k, x) in [("sender", json!(p.sender)), ("kind", json!(kind)), ("addr", json!(t)), ("when", json!(now)), ("code", json!(f.code))] {
                            v["at"][&p.app][k] = x;
                        }
                    });
                    return Ok(a);
                }
                // Google does not know the installation any more, or takes it for somebody else's: once more, with a new one
                Err(e) if !fresh && ["FID", "RST", "INSTANCE_ID_RESET"].iter().any(|x| e.contains(x)) => {}
                Err(e) => return Err(format!("Google gave this phone no address for notifications ({}).", crate::app::one_line(&e, 60))),
            }
        }
        Err("Google gave this phone no address for notices.".into())
    })();
    // (the one it has goes on working while Google cannot be reached)
    r.or_else(|e| kept().ok_or(e))
}
/// an installation of the owner's project on this phone: its number, and a pass for a week
fn installation(book: &Book, phone: &dyn Phone, p: &Project, f: &Facts, fresh: bool) -> Result<(String, String), String> {
    let base = format!("projects/{}/installations", p.project);
    let had = book.at(&p.app);
    let read = |r: Result<(u16, String), String>| -> Result<Result<Value, u16>, String> {
        match r {
            Ok((200..=299, t)) => serde_json::from_str(&t).map(Ok).map_err(|_| "Google's answer could not be read.".into()),
            Ok((s, _)) => Ok(Err(s)),
            Err(_) => Err("Google could not be reached.".into()),
        }
    };
    let no = |s: u16| match s {
        400..=404 => format!("Google does not take this project ({}). Look at google-services.json on the PC.", s),
        _ => format!("Google did not answer as it should ({}).", s),
    };
    if !fresh && !g(&had, "refresh").is_empty() {
        let pass = format!("FIS_v2 {}", g(&had, "refresh"));
        let mut head = heads(f, &p.key);
        head.push(("Authorization", &pass));
        let r = read(phone.ask("POST", &format!("{}/{}/authTokens:generate", base, g(&had, "fid")), &head, Some(&json!({"installation": {"sdkVersion": LIKE}}))))?;
        match r {
            Ok(v) if !g(&v, "token").is_empty() => return Ok((g(&had, "fid").into(), g(&v, "token").into())),
            Err(401 | 404) => {}
            Ok(_) => return Err("Google's answer could not be read.".into()),
            Err(s) => return Err(no(s)),
        }
    }
    let ask = json!({"fid": new_fid(), "appId": p.app, "authVersion": "FIS_v2", "sdkVersion": LIKE});
    let v = read(phone.ask("POST", &base, &heads(f, &p.key), Some(&ask)))?.map_err(no)?;
    let (fid, refresh, pass) = (g(&v, "fid"), g(&v, "refreshToken"), g(&v["authToken"], "token"));
    if [fid, refresh, pass].iter().any(|t| t.is_empty()) {
        return Err("Google's answer could not be read.".into());
    }
    // (kept before it is used, so that it can be deleted whatever comes next)
    book.change(|b| b["at"][&p.app] = json!({"fid": fid, "refresh": refresh, "project": p.project, "key": p.key}));
    Ok((fid.into(), pass.into()))
}
/// 22 letters, the first of them one of c d e f: that is how Google's own apps make one
fn new_fid() -> String {
    const L: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut b = odlink::seal::new_key();
    b[0] = 0x70 | (b[0] & 0x0f);
    b[..18].chunks(3).flat_map(|c| [c[0] >> 2, (c[0] & 3) << 4 | c[1] >> 4, (c[1] & 15) << 2 | c[2] >> 6, c[2] & 63]).take(22).map(|i| L[i as usize] as char).collect()
}
/// an address from Play services
fn register(phone: &dyn Phone, p: &Project, f: &Facts, fid: &str, pass: &str) -> Result<Addr, String> {
    let all = [
        ("scope", "*"),
        ("sender", p.sender.as_str()),
        ("subtype", &p.sender),
        ("gmp_app_id", &p.app),
        ("gmsv", &f.play),
        ("osv", &f.android),
        ("app_ver", &f.code),
        ("app_ver_name", &f.version),
        ("firebase-app-name-hash", APP_HASH),
        ("Goog-Firebase-Installations-Auth", pass),
        ("appid", fid),
        ("cliv", LIKE_PUSH),
        ("Goog-Api-Key", &p.key),
    ];
    // with the project's key: the newer kind, where Play services can do it this way. Where they refuse: the older one
    let r = phone.register(&all).or_else(|e| if soon(&e) || e.contains("FID") { Err(e) } else { phone.register(&all[..all.len() - 1]) })?;
    match r {
        r if r == fid || r.ends_with(&format!("/{}", fid)) => Ok(Addr::Fid(fid.into())),
        r if is_token(&r) => Ok(Addr::Token(r)),
        r => Err(format!("no address but {}", r)),
    }
}
/// Google's words for "not now"
fn soon(e: &str) -> bool {
    ["SERVICE_NOT_AVAILABLE", "INTERNAL_SERVER_ERROR", "InternalServerError", "TIMEOUT", "TOO_MANY"].iter().any(|x| e.contains(x))
}
/// Play services answer "|ID|<number of the request>|:<what>" or just <what>: (the number, what)
fn reply(t: &str) -> (Option<&str>, &str) {
    let mut l = t.splitn(4, '|');
    match (l.next(), l.next(), l.next(), l.next()) {
        (Some(""), Some("ID"), Some(n), Some(what)) => (Some(n), what.strip_prefix(':').unwrap_or(what)),
        _ => (None, t),
    }
}

#[derive(Debug, PartialEq)]
pub enum Said {
    Address(String),
    No(String),
    /// "ask once more, through this": they gave a Messenger along
    AskThere,
}
/// what Play services' answer means for the request `id`: their "registration_id", their "error", and whether a Messenger was with it.
/// None: it is for another request
pub fn said(id: &str, address: &str, error: &str, there: bool) -> Option<Said> {
    let (n, what) = reply(if address.is_empty() { error } else { address });
    // (one that names no request is for the one that is out)
    if n.is_some_and(|n| n != id) {
        return None;
    }
    Some(match (there, address.is_empty()) {
        // (then the word MESSENGER stands where the address will)
        (true, _) => Said::AskThere,
        (_, false) => Said::Address(what.into()),
        _ => Said::No(if what.is_empty() { "SERVICE_NOT_AVAILABLE".into() } else { what.into() }),
    })
}
/// a token has well over a hundred letters: a short word in its place is none
fn is_token(t: &str) -> bool {
    t.len() >= 60
}

// ---------------------------------------------------------------- a notice that came
#[derive(Debug, PartialEq)]
pub enum Came {
    /// a notice: its name, title and text
    Show(String, String, String),
    /// the notice of this name goes
    Gone(String),
}
/// what Google brought: `get` reads one field of the message ("n" and "c" are all it has)
pub fn brought(book: &Book, get: impl Fn(&str) -> String, now: u64) -> Option<Came> {
    came(book, &get("n"), &get("c"), now)
}
/// None: it was not sealed for this phone, is a day old, was shown before, or is over
pub fn came(book: &Book, n: &str, c: &str, now: u64) -> Option<Came> {
    let v = book.read();
    let (pc, m) = v["pcs"].as_object()?.iter().find_map(|(pc, p)| Some((pc, odlink::seal::open(&odlink::unhex(g(p, "seal"))?, n, c).ok()?)))?;
    let id = m["id"].as_u64()?;
    if now.saturating_sub(m["at"].as_u64()?) > DAY {
        return None;
    }
    // the same event as it comes over the link; two things come only this way: that something is over, and the test
    let e = match g(&m, "k") {
        "answered" => json!({"ev": "answered", "sid": m["sid"], "about": m["about"], "failed": m["failed"]}),
        "card" => json!({"ev": "card", "card": {"reqId": m["reqId"], "sid": m["sid"], "projectName": m["who"], "tool": m["tool"], "what": m["what"]}}),
        "hidden_card" => json!({"ev": "hidden_card"}),
        "escalation" => json!({"ev": "escalation", "escalation": {"id": m["eid"], "projectName": m["who"], "text": m["what"], "kind": m["kind"]}}),
        "done" => return over(book, pc, &m, id),
        "test" => return book.first(pc, id).then(|| Came::Show(format!("{}|test:", pc), "Notifications work".into(), "This is a test from your PC.".into())),
        _ => return None,
    };
    let (name, (title, text)) = (crate::app::notice_name(pc, &e)?, crate::app::away(&e)?);
    book.wanted(pc, &name, id).then_some(Came::Show(name, title, text))
}
/// a card or a question was answered on another device, or no hidden project waits any more
fn over(book: &Book, pc: &str, m: &Value, id: u64) -> Option<Came> {
    if m["hidden"] == json!(true) {
        // (not kept as done: the next hidden card counts again)
        return (book.first(pc, id) && book.latest(pc, id)).then(|| Came::Gone(format!("{}{}", pc, HIDDEN)));
    }
    let name = match (g(m, "reqId"), g(m, "eid")) {
        ("", "") => return None,
        ("", eid) => format!("{}|ask:{}", pc, eid),
        (req, _) => format!("{}|card:{}", pc, req),
    };
    book.first(pc, id).then(|| {
        book.done(&name);
        Came::Gone(name)
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::VecDeque;

    /// a token, as long as real ones are
    pub(crate) fn tok(n: &str) -> String {
        format!("{}:APA91{}", n, "b".repeat(134))
    }
    /// plays Google and the phone
    #[derive(Default)]
    pub(crate) struct Play {
        /// every question, as one line, and what is answered in turn (an installation is made when nothing stands here)
        asked: Mutex<Vec<String>>,
        answers: Mutex<VecDeque<Result<(u16, String), String>>>,
        /// what Play services say, in turn; else a token
        gives: Mutex<VecDeque<Result<String, String>>>,
        extras: Mutex<Vec<Value>>,
        none: bool,
        code: Mutex<String>,
    }
    impl Play {
        pub(crate) fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
        fn extras(&self) -> Vec<Value> {
            self.extras.lock().unwrap().clone()
        }
    }
    impl Phone for Play {
        fn ask(&self, how: &str, path: &str, head: &[(&str, &str)], body: Option<&Value>) -> Result<(u16, String), String> {
            let h = |k: &str| head.iter().find(|x| x.0 == k).map(|x| x.1.to_string()).unwrap_or_default();
            assert_eq!((h("x-goog-api-key").as_str(), h("X-Android-Package").as_str()), ("AIza-key", "app.vabrik.phone"));
            self.asked.lock().unwrap().push(format!("{} {} {}", how, path, h("Authorization")).trim_end().to_string());
            self.answers.lock().unwrap().pop_front().unwrap_or_else(|| {
                let b = body.cloned().unwrap_or_default();
                Ok((200, if path.ends_with(":generate") { json!({"token": "pass2", "expiresIn": "604800s"}) } else { json!({"fid": b["fid"], "refreshToken": "again1", "authToken": {"token": "pass1", "expiresIn": "604800s"}}) }.to_string()))
            })
        }
        fn register(&self, extras: &[(&str, &str)]) -> Result<String, String> {
            self.extras.lock().unwrap().push(extras.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>().into());
            self.gives.lock().unwrap().pop_front().unwrap_or_else(|| Ok(tok("1")))
        }
        fn facts(&self) -> Result<Facts, String> {
            if self.none {
                return Err(NO_PLAY.into());
            }
            Ok(Facts { play: "261200000".into(), android: "34".into(), code: self.code.lock().unwrap().clone(), version: "0.5.0".into(), cert: "AB".into(), package: "app.vabrik.phone".into() })
        }
    }
    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn book(name: &str) -> (Book, Dir) {
        let d = std::env::temp_dir().join(format!("od-push-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        (Book::new(&d), Dir(d))
    }
    pub(crate) fn hello(app: &str) -> Value {
        json!({"ok": true, "push": {"project": "my-desk", "sender": "1234567890", "app": app, "key": "AIza-key"}})
    }
    const NOW: u64 = 1_798_200_000_000;
    /// a greeting; what the PC was told
    fn greet(b: &Book, p: &Play, pc: &str, hello: &Value, now: u64) -> Vec<Value> {
        let told = Mutex::new(vec![]);
        greeted(b, p, pc, hello, now, &|op, a| {
            assert_eq!(op, "push_token");
            told.lock().unwrap().push(a);
            Ok(json!({"ok": true, "seal": seal_of(pc)}))
        });
        told.into_inner().unwrap()
    }
    fn seal_of(pc: &str) -> String {
        odlink::sha256_hex(pc.as_bytes())
    }
    fn send(b: &Book, pc: &str, v: Value, now: u64) -> Option<Came> {
        let (n, c) = odlink::seal::seal(&odlink::unhex(&seal_of(pc)).unwrap(), &v).unwrap();
        came(b, &n, &c, now)
    }

    #[test]
    fn a_phone_gets_its_address_and_the_pc_hears_it() {
        let ((b, _d), p) = (book("new"), Play::default());
        assert_eq!(greet(&b, &p, "n1", &hello("1:2:android:3"), NOW), [json!({"token": tok("1")})]);
        assert_eq!(p.asked(), ["POST projects/my-desk/installations"]);
        let x = p.extras()[0].clone();
        for (k, v) in [("sender", "1234567890"), ("subtype", "1234567890"), ("scope", "*"), ("gmp_app_id", "1:2:android:3"), ("Goog-Firebase-Installations-Auth", "pass1"), ("gmsv", "261200000"), ("Goog-Api-Key", "AIza-key")] {
            assert_eq!(x[k], json!(v), "{}", k);
        }
        let fid = x["appid"].as_str().unwrap().to_string();
        assert!(fid.len() == 22 && "cdef".contains(&fid[..1]), "{}", fid);
        // connected again: nothing is asked of Google, and the PC hears it again
        assert_eq!(greet(&b, &p, "n1", &hello("1:2:android:3"), NOW + DAY), [json!({"token": tok("1")})]);
        assert_eq!((p.asked().len(), p.extras().len()), (1, 1));
        // after a week, and after an update of the app: the same installation, a new pass, and what Google gives then
        p.gives.lock().unwrap().push_back(Ok(tok("new")));
        assert_eq!(greet(&b, &p, "n1", &hello("1:2:android:3"), NOW + 8 * DAY), [json!({"token": tok("new")})]);
        assert_eq!(p.asked()[1], format!("POST projects/my-desk/installations/{}/authTokens:generate FIS_v2 again1", fid));
        *p.code.lock().unwrap() = "6".into();
        greet(&b, &p, "n1", &hello("1:2:android:3"), NOW + 8 * DAY);
        assert_eq!((p.extras().len(), p.extras()[2]["appid"].as_str()), (3, Some(fid.as_str())));
    }
    #[test]
    fn the_newer_kind_of_address_is_told_as_what_it_is() {
        let ((b, _d), p) = (book("fid"), Play::default());
        // (the number is made by the phone: Play services give it back)
        p.answers.lock().unwrap().push_back(Ok((200, json!({"fid": "cFID", "refreshToken": "r", "authToken": {"token": "t"}}).to_string())));
        p.gives.lock().unwrap().push_back(Ok("projects/my-desk/registrations/cFID".into()));
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW), [json!({"fid": "cFID"})]);
        // (and it is kept as that)
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW), [json!({"fid": "cFID"})]);
        // a token begins with the same number and is none
        let ((b, _d), p) = (book("fid2"), Play::default());
        p.answers.lock().unwrap().push_back(Ok((200, json!({"fid": "cFID", "refreshToken": "r", "authToken": {"token": "t"}}).to_string())));
        p.gives.lock().unwrap().push_back(Ok(format!("cFID:{}", tok("x"))));
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW), [json!({"token": format!("cFID:{}", tok("x"))})]);
        // Play services that do not take the project's key get the request without it
        let ((b, _d), p) = (book("fid3"), Play::default());
        p.gives.lock().unwrap().push_back(Err("INVALID_PARAMETERS".into()));
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW), [json!({"token": tok("1")})]);
        assert!(p.extras().len() == 2 && p.extras()[1]["Goog-Api-Key"].is_null());
    }
    #[test]
    fn what_goes_wrong_is_said_and_tried_again() {
        // no Play services: the PC hears why, and nothing is kept
        let ((b, _d), p) = (book("bad"), Play { none: true, ..Default::default() });
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW), [json!({"token": null, "why": NO_PLAY})]);
        assert!(b.read()["pcs"]["n1"].is_null());
        let p = Play::default();
        let why = |b: &Book, p: &Play| greet(b, p, "n1", &hello("a"), NOW)[0]["why"].as_str().unwrap_or("").to_string();
        p.answers.lock().unwrap().push_back(Ok((403, "{}".into())));
        assert!(why(&b, &p).contains("google-services.json"));
        p.answers.lock().unwrap().push_back(Err("java exception".into()));
        assert!(why(&b, &p).contains("could not be reached"));
        p.gives.lock().unwrap().push_back(Err("SERVICE_NOT_AVAILABLE".into()));
        assert!(why(&b, &p).contains("SERVICE_NOT_AVAILABLE"));
        assert_eq!(p.extras().len(), 1);
        // an installation that Google does not know any more is made anew, once
        p.gives.lock().unwrap().extend([Err("FID_ALREADY_USED: x".into()), Ok(tok("2"))]);
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW), [json!({"token": tok("2")})]);
        // Google is away when the week is over: the address it has goes on
        p.answers.lock().unwrap().push_back(Err("java exception".into()));
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW + 9 * DAY), [json!({"token": tok("2")})]);
        // a project whose name would lead somewhere else is none
        let mut h = hello("a");
        h["push"]["project"] = json!("x/../../other");
        assert!(greet(&b, &p, "n1", &h, NOW).is_empty());
    }
    #[test]
    fn removed_on_the_pc_or_forgotten_here_is_gone_at_google_too() {
        let ((b, _d), p) = (book("gone"), Play::default());
        for pc in ["n1", "n2"] {
            greet(&b, &p, pc, &hello("a"), NOW);
        }
        let v = |id: u64| json!({"id": id, "at": NOW, "k": "hidden_card"});
        assert!(send(&b, "n1", v(1), NOW).is_some());
        // a PC that names nothing (it cannot read its file just now) changes nothing
        assert!(greet(&b, &p, "n1", &json!({"ok": true}), NOW).is_empty());
        assert!(send(&b, "n1", v(2), NOW).is_some());
        p.asked.lock().unwrap().clear();
        // null: its key is gone at once. The other PC uses the same installation
        assert!(greet(&b, &p, "n1", &json!({"push": null}), NOW).is_empty());
        assert!(send(&b, "n1", v(3), NOW).is_none() && send(&b, "n2", v(3), NOW).is_some() && p.asked().is_empty());
        // the last one: Google is told, again if it could not be reached
        let fid = b.at("a")["fid"].as_str().unwrap().to_string();
        p.answers.lock().unwrap().push_back(Err("java exception".into()));
        forget(&b, &p, "n2");
        assert!(send(&b, "n2", v(4), NOW).is_none() && b.at("a").is_object());
        greet(&b, &p, "n3", &json!({"push": null}), NOW);
        let del = format!("DELETE projects/my-desk/installations/{} FIS_v2 again1", fid);
        assert_eq!(p.asked(), [del.clone(), del]);
        assert!(b.at("a").is_null());
        assert!(!std::fs::read_to_string(&b.file).unwrap().contains("again1"));
    }
    #[test]
    fn a_notice_is_shown_once_and_only_when_it_is_for_this_phone() {
        let ((b, _d), p) = (book("came"), Play::default());
        greet(&b, &p, "n1", &hello("a"), NOW);
        let v = json!({"id": NOW + 5, "at": NOW, "k": "answered", "sid": "s-1", "reqId": "", "about": "Make a page", "failed": false, "who": "", "what": "", "eid": "", "pid": ""});
        assert_eq!(send(&b, "n1", v.clone(), NOW + 100), Some(Came::Show("n1|answer:s-1".into(), "Your answer is ready".into(), "Make a page".into())));
        assert_eq!(send(&b, "n1", v.clone(), NOW + 200), None);
        // one that was sent earlier and comes later is shown all the same; one that came over the link is not
        let mut w = v.clone();
        w["id"] = json!(NOW + 1);
        assert!(send(&b, "n1", w.clone(), NOW + 300).is_some());
        w["id"] = json!(NOW + 7);
        assert!(b.wanted("n1", "n1|answer:s-1", NOW + 7));
        assert_eq!(send(&b, "n1", w.clone(), NOW + 300), None);
        // too old; sealed with another key; no seal at all
        w["id"] = json!(NOW + 8);
        assert_eq!(send(&b, "n1", w.clone(), NOW + DAY + 1), None);
        assert_eq!(send(&b, "n2", w.clone(), NOW), None);
        assert_eq!((came(&b, "", "", NOW), came(&b, "00", "7b7d", NOW)), (None, None));
        // (and none of that used up its number)
        assert!(send(&b, "n1", w, NOW + 300).is_some());
        // a book that was damaged opens nothing and does not stop the app
        std::fs::write(&b.file, "[1").unwrap();
        assert_eq!(send(&b, "n1", v, NOW), None);
    }
    #[test]
    fn a_card_that_was_answered_goes_whichever_comes_first() {
        let ((b, _d), p) = (book("done"), Play::default());
        greet(&b, &p, "n1", &hello("a"), NOW);
        let card = |id: u64, req: &str| json!({"id": id, "at": NOW, "k": "card", "sid": "s-1", "reqId": req, "who": "Bees", "tool": "bash", "what": "npm install", "pid": "p-1"});
        let done = |id: u64, req: &str| json!({"id": id, "at": NOW, "k": "done", "reqId": req});
        assert_eq!(send(&b, "n1", card(1, "r-1"), NOW), Some(Came::Show("n1|card:r-1".into(), "Bees".into(), "wants to run npm install".into())));
        assert_eq!(send(&b, "n1", done(2, "r-1"), NOW), Some(Came::Gone("n1|card:r-1".into())));
        assert_eq!(send(&b, "n1", done(3, "r-2"), NOW), Some(Came::Gone("n1|card:r-2".into())));
        assert_eq!(send(&b, "n1", card(4, "r-2"), NOW), None);
        // of a folder that stays on the PC there are no words
        let bare = json!({"id": 5, "at": NOW, "k": "card", "sid": "s-1", "reqId": "r-3"});
        assert_eq!(send(&b, "n1", bare, NOW), Some(Came::Show("n1|card:r-3".into(), "A chat".into(), "waits for your yes or no".into())));
        let q = json!({"id": 6, "at": NOW, "k": "escalation", "eid": "e-1", "who": "Bees", "what": "Which colour?"});
        assert_eq!(send(&b, "n1", q, NOW), Some(Came::Show("n1|ask:e-1".into(), "Bees".into(), "asks: Which colour?".into())));
        assert_eq!(send(&b, "n1", json!({"id": 7, "at": NOW, "k": "something new"}), NOW), None);
        assert_eq!(send(&b, "n1", json!({"id": 8, "at": NOW, "k": "done"}), NOW), None);
    }
    #[test]
    fn a_question_that_was_answered_goes_whichever_comes_first() {
        let ((b, _d), p) = (book("asked"), Play::default());
        greet(&b, &p, "n1", &hello("a"), NOW);
        let ask = |id: u64, eid: &str| json!({"id": id, "at": NOW, "k": "escalation", "eid": eid, "pid": "p-1", "who": "Bees", "what": "Which colour?"});
        let done = |id: u64, eid: &str| json!({"id": id, "at": NOW, "k": "done", "eid": eid});
        assert_eq!(send(&b, "n1", ask(1, "e-1"), NOW), Some(Came::Show("n1|ask:e-1".into(), "Bees".into(), "asks: Which colour?".into())));
        assert_eq!(send(&b, "n1", done(2, "e-1"), NOW), Some(Came::Gone("n1|ask:e-1".into())));
        assert_eq!(send(&b, "n1", done(3, "e-2"), NOW), Some(Came::Gone("n1|ask:e-2".into())));
        assert_eq!(send(&b, "n1", ask(4, "e-2"), NOW), None);
        // from a folder that stays on the PC: no words, and a whole sentence all the same
        assert_eq!(send(&b, "n1", json!({"id": 5, "at": NOW, "k": "escalation", "eid": "e-3", "pid": "p-2"}), NOW), Some(Came::Show("n1|ask:e-3".into(), "A chat".into(), "waits for your answer".into())));
    }
    #[test]
    fn hidden_projects_have_one_notice_and_the_latest_word_counts() {
        let ((b, _d), p) = (book("hidden"), Play::default());
        for pc in ["n1", "n2"] {
            greet(&b, &p, pc, &hello("a"), NOW);
        }
        // (0: nothing came of it, 1: it is shown, 2: it goes)
        let say = |pc: &str, id: u64, over: bool| {
            let v = if over { json!({"id": id, "at": NOW + id, "k": "done", "hidden": true}) } else { json!({"id": id, "at": NOW + id, "k": "hidden_card"}) };
            match send(&b, pc, v, NOW + 100) {
                None => 0,
                Some(Came::Show(name, _, _)) => (name == format!("{}|hidden:", pc)) as u8,
                Some(Came::Gone(name)) => 2 * (name == format!("{}|hidden:", pc)) as u8,
            }
        };
        assert_eq!((say("n1", 1, false), say("n1", 3, true)), (1, 2));
        // the next one shows again
        assert_eq!(say("n1", 5, false), 1);
        // the end of it comes before the thing itself: that does not come up any more
        assert_eq!((say("n1", 9, true), say("n1", 7, false)), (2, 0));
        // a new one is up already when the end of the old one comes: it stays
        assert_eq!((say("n1", 12, false), say("n1", 11, true)), (1, 0));
        // another PC's are its own; and what the link brought counts too
        assert_eq!(say("n2", 2, false), 1);
        assert!(b.wanted("n1", "n1|hidden:", 15) && !b.wanted("n1", "n1|hidden:", 14));
        assert_eq!((say("n1", 13, true), say("n1", 16, true)), (0, 2));
    }
    #[test]
    fn a_test_from_the_pc_shows_like_any_other() {
        let ((b, _d), p) = (book("test"), Play::default());
        greet(&b, &p, "n1", &hello("a"), NOW);
        let test = |id: u64| json!({"k": "test", "id": id, "at": NOW});
        let shown = Some(Came::Show("n1|test:".into(), "Notifications work".into(), "This is a test from your PC.".into()));
        assert_eq!(send(&b, "n1", test(1), NOW), shown);
        assert_eq!((send(&b, "n1", test(1), NOW), send(&b, "n1", test(2), NOW + DAY + 1), send(&b, "n2", test(3), NOW)), (None, None, None));
        assert_eq!(send(&b, "n1", test(4), NOW), shown);
        // as the message is at Google: the two sealed fields and nothing beside them
        let (n, c) = odlink::seal::seal(&odlink::unhex(&seal_of("n1")).unwrap(), &test(5)).unwrap();
        let m = json!({"n": n, "c": c});
        assert_eq!(brought(&b, |k| g(&m, k).to_string(), NOW), shown);
    }
    #[test]
    fn play_services_name_the_request_they_answer() {
        assert_eq!(reply("|ID|12|:abc:APA91|x"), (Some("12"), "abc:APA91|x"));
        assert_eq!(reply("|ID|3|SERVICE_NOT_AVAILABLE"), (Some("3"), "SERVICE_NOT_AVAILABLE"));
        assert_eq!((reply("abc"), reply(""), reply("|x")), ((None, "abc"), (None, ""), (None, "|x")));
        // the first answer of Play services 23.18: a Messenger, and a word where the address will stand
        assert_eq!((said("1", "|ID|1|:MESSENGER", "", true), said("1", "MESSENGER", "", true)), (Some(Said::AskThere), Some(Said::AskThere)));
        assert_eq!(said("2", "|ID|2|:abc:APA91", "", false), Some(Said::Address("abc:APA91".into())));
        assert_eq!((said("2", "|ID|1|:abc", "", false), said("2", "", "", false)), (None, Some(Said::No("SERVICE_NOT_AVAILABLE".into()))));
        assert_eq!(said("3", "", "|ID|3|:AUTHENTICATION_FAILED", false), Some(Said::No("AUTHENTICATION_FAILED".into())));
        // and such a word is never told to the PC as an address, nor is one kept from before
        let ((b, _d), p) = (book("word"), Play::default());
        p.gives.lock().unwrap().push_back(Ok("MESSENGER".into()));
        assert!(greet(&b, &p, "n1", &hello("a"), NOW)[0]["why"].as_str().unwrap().contains("MESSENGER"));
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW), [json!({"token": tok("1")})]);
        b.change(|v| v["at"]["a"]["addr"] = json!("MESSENGER"));
        assert_eq!(greet(&b, &p, "n1", &hello("a"), NOW), [json!({"token": tok("1")})]);
    }
}
