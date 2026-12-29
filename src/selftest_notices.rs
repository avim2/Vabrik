// Notices through Google (notices.rs, google.rs) against a stand-in for Google on 127.0.0.1 that checks the pass and keeps
// what it was sent: the two files and what stays of them on the disk, what a phone hears of it, that a notice only goes out
// when the phone does not say that it has it, that nothing in it can be read on the way, the words left out for a project that
// stays on this PC, and what is done with each kind of refusal. The keys are made for each run; nothing leaves this PC.
use super::phone_t::{backend, drain, next_ev};
use super::T;
use crate::core::Backend;
use crate::google::{AUD, Key, SCOPE, Way, b64url};
use crate::nodes::CodeFor;
use crate::notices::{PACKAGE, try_out};
use crate::util::*;
use odlink::{Direct, Keys, PhoneSession};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PORT: u16 = 47635;
/// how a message that nobody has to see at once is marked
const NORMAL: &str = r#""priority":"NORMAL""#;
const MAIL: &str = "sender@my-notices.iam.gserviceaccount.com";

#[derive(Clone)]
struct Req {
    path: String,
    head: String,
    body: String,
}
type Script = VecDeque<(u16, String, Value)>;
/// Google, as far as it is needed: a pass is checked and gives "pass-1", "pass-2" ..., a notice is taken unless `say` holds another
/// answer (what takes a notice back is always taken)
#[derive(Clone)]
struct Stand {
    port: u16,
    seen: Arc<Mutex<Vec<Req>>>,
    say: Arc<Mutex<Script>>,
    /// how long after a message has arrived the answer goes back, in ms
    slow: Arc<std::sync::atomic::AtomicU64>,
}
impl Stand {
    fn start(key: Key) -> Option<Stand> {
        let l = TcpListener::bind("127.0.0.1:0").ok()?;
        let s = Stand { port: l.local_addr().ok()?.port(), seen: Default::default(), say: Default::default(), slow: Arc::new(250.into()) };
        let me = s.clone();
        std::thread::spawn(move || {
            let mut passes = 0;
            for c in l.incoming() {
                let Ok(mut c) = c else { continue };
                let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
                let (mut b, mut part) = (vec![], [0u8; 4096]);
                let (head, body) = loop {
                    let n = c.read(&mut part).unwrap_or(0);
                    b.extend_from_slice(&part[..n]);
                    let t = String::from_utf8_lossy(&b).into_owned();
                    if let Some((h, d)) = t.split_once("\r\n\r\n") {
                        let want: usize = h.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|x| x.trim().parse().ok())).unwrap_or(0);
                        if d.len() >= want {
                            break (h.to_string(), d.to_string());
                        }
                    }
                    if n == 0 {
                        break (t, String::new());
                    }
                };
                let path = head.split(' ').nth(1).unwrap_or("").to_string();
                me.seen.lock().unwrap().push(Req { path: path.clone(), head: head.clone(), body: body.clone() });
                let (code, more, say) = if path == "/token" {
                    if good_pass(&key, &head, &body) {
                        passes += 1;
                        (200, String::new(), json!({"access_token": format!("pass-{}", passes), "expires_in": 3599, "token_type": "Bearer"}))
                    } else {
                        (400, String::new(), json!({"error": "invalid_grant", "error_description": format!("Invalid JWT Signature. ({})", MAIL)}))
                    }
                } else if carried(&body).is_none() {
                    (400, String::new(), json!({"error": {"code": 400, "status": "INVALID_ARGUMENT", "message": "Invalid data payload"}}))
                } else if body.contains(NORMAL) {
                    (200, String::new(), json!({"name": "projects/my-notices/messages/2"}))
                } else {
                    me.say.lock().unwrap().pop_front().unwrap_or((200, String::new(), json!({"name": "projects/my-notices/messages/1"})))
                };
                // (the real one takes its time as well: a message has arrived there before we hear that it has)
                if path != "/token" {
                    std::thread::sleep(Duration::from_millis(me.slow.load(std::sync::atomic::Ordering::SeqCst)));
                }
                let say = say.to_string();
                let _ = write!(c, "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n{}", code, say.len(), more, say);
            }
        });
        Some(s)
    }
    fn of(&self, f: impl Fn(&Req) -> bool) -> Vec<Req> {
        self.seen.lock().unwrap().iter().filter(|r| f(r)).cloned().collect()
    }
    fn sent(&self) -> Vec<Req> {
        self.of(|r| r.path.ends_with("messages:send") && !r.body.contains(NORMAL))
    }
    /// what takes a notice back, opened, once there are `n` of them or `ms` are over
    fn over(&self, key: &str, n: usize, ms: u64) -> Vec<Value> {
        let all = || self.of(|r| r.body.contains(NORMAL));
        wait(ms, || all().len() >= n);
        all().iter().map(|r| open(key, &serde_json::from_str::<Value>(&r.body).unwrap_or_default()["message"]["data"]).unwrap_or_default()).collect()
    }
    fn passes(&self) -> usize {
        self.of(|r| r.path == "/token").len()
    }
    fn say(&self, l: &[(u16, &str, Value)]) {
        *self.say.lock().unwrap() = l.iter().map(|x| (x.0, x.1.to_string(), x.2.clone())).collect();
    }
    /// waits until `n` notices were sent, at most `ms`, and gives how many there are
    fn until(&self, n: usize, ms: u64) -> usize {
        wait(ms, || self.sent().len() >= n);
        self.sent().len()
    }
}
fn wait(ms: u64, f: impl Fn() -> bool) -> bool {
    let end = now_ms() + ms;
    while now_ms() < end && !f() {
        std::thread::sleep(Duration::from_millis(20));
    }
    f()
}
fn good_pass(key: &Key, head: &str, body: &str) -> bool {
    let Some(p) = body.strip_prefix("grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion=") else { return false };
    let Some((said, sig)) = p.rsplit_once('.') else { return false };
    let Some((h, c)) = said.split_once('.') else { return false };
    let un = |s: &str| -> Vec<u8> {
        let v: Vec<u32> = s.bytes().filter_map(|b| b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".iter().position(|x| *x == b)).map(|x| x as u32).collect();
        v.chunks(4).flat_map(|c| (0..c.len().saturating_sub(1)).map(|i| ((c[i] << (2 + 2 * i as u32)) | (c[i + 1] >> (4 - 2 * i as u32))) as u8).collect::<Vec<u8>>()).collect()
    };
    let json = |s: &str| serde_json::from_slice::<Value>(&un(s)).unwrap_or_default();
    let (h, c) = (json(h), json(c));
    let now = now_ms() / 1000;
    let at = c["iat"].as_u64().unwrap_or(0);
    b64url(&un(sig)) == sig && key.signed(said.as_bytes(), &un(sig)) && h["alg"] == json!("RS256") && h["kid"] == json!("k1") && c["iss"] == json!(MAIL) && c["aud"] == json!(AUD) && c["scope"] == json!(SCOPE)
        && at.abs_diff(now) < 60 && c["exp"] == json!(at + 3600) && head.contains("application/x-www-form-urlencoded")
}
/// as the phone opens it
fn open(key: &str, data: &Value) -> Option<Value> {
    odlink::seal::open(&odlink::unhex(key)?, str_of(data, "n"), str_of(data, "c")).ok()
}
/// the data part of a message as it goes on to the phone: words only, and no name that Google keeps for itself; else Google refuses it
fn carried(body: &str) -> Option<BTreeMap<String, String>> {
    let v: Value = serde_json::from_str(body).ok()?;
    let own = |k: &str| ["from", "message_type", "collapse_key"].contains(&k) || k.starts_with("google") || k.starts_with("gcm");
    v["message"]["data"].as_object()?.iter().map(|(k, x)| Some((k.clone(), x.as_str().filter(|_| !own(k))?.to_string()))).collect()
}
/// what this PC handed to Google, given to the phone's own receiver as it is: nothing is picked out here, and the receiver may ask
/// for exactly the fields that are there (it once waited for one that was never sent, and dropped every notice)
fn phone_gets(book: &vabrik_phone::push::Book, r: &Req) -> String {
    use vabrik_phone::push::{Came, brought};
    let Some(d) = carried(&r.body) else { return "Google refuses it".into() };
    let asked = std::cell::RefCell::new(BTreeSet::new());
    let get = |k: &str| {
        asked.borrow_mut().insert(k.to_string());
        d.get(k).cloned().unwrap_or_default()
    };
    let c = brought(book, get, now_ms());
    if !asked.borrow().iter().eq(d.keys()) {
        return format!("the phone asks for {:?}, the message has {:?}", asked.borrow(), d.keys());
    }
    match c {
        Some(Came::Show(_, title, text)) => format!("{}: {}", title, text),
        Some(Came::Gone(name)) => format!("gone {}", name.split_once('|').map(|x| x.1).unwrap_or("")),
        None => "nothing".into(),
    }
}
/// Google and Android around the phone's own code (android/src/push.rs): an installation is made, and its number is the address
struct Pocket;
impl vabrik_phone::push::Phone for Pocket {
    fn ask(&self, _: &str, _: &str, _: &[(&str, &str)], _: Option<&Value>) -> Result<(u16, String), String> {
        Ok((200, json!({"fid": "fid-of-this-phone", "refreshToken": "r", "authToken": {"token": "t", "expiresIn": "604800s"}}).to_string()))
    }
    fn register(&self, _: &[(&str, &str)]) -> Result<String, String> {
        Ok("fid-of-this-phone".into())
    }
    fn facts(&self) -> Result<vabrik_phone::push::Facts, String> {
        Ok(Default::default())
    }
}
fn app_file(project: &str, package: &str) -> Value {
    json!({"project_info": {"project_number": "4711", "project_id": project}, "client": [{"client_info": {"mobilesdk_app_id": "1:4711:android:ab", "android_client_info": {"package_name": package}}, "api_key": [{"current_key": "AIzaTest"}]}]})
}
fn key_file(project: &str, pem: &str) -> Value {
    json!({"type": "service_account", "project_id": project, "private_key_id": "k1", "private_key": pem, "client_email": MAIL, "token_uri": "http://127.0.0.1:9/elsewhere"})
}
/// every file of a folder, by its place in it
fn snap(d: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut m = BTreeMap::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            m.extend(snap(&p));
        } else {
            m.insert(p.clone(), std::fs::read(&p).unwrap_or_default());
        }
    }
    m
}
/// `--try-notices`, as its owner starts it: (did it work, what it said)
fn tried(state: &Path, phone: Option<&str>, from: Option<&Path>, port: u16) -> (bool, String) {
    let mut l = vec![];
    let ok = try_out(state, phone, from, Way::StandIn(port), Duration::from_millis(50), &mut |x| l.push(x));
    (ok, l.join("\n"))
}
/// the try by hand: what it does with the files, and what it says of Google's answers
fn by_hand(t: &mut T, nb: &Path) {
    let pem = Key::made().unwrap_or_default();
    let Some(g) = Key::read(&pem).and_then(Stand::start) else { _ = t.check("try by hand: the stand-in runs", false, ""); return };
    // a state folder with both files put into it by hand, and things of a Vabrik that runs
    let state = |n: &str, app: &Value, key: &Value| {
        let s = nb.join("try").join(n);
        let _ = std::fs::create_dir_all(s.join("push"));
        let _ = std::fs::create_dir_all(s.join("nodes"));
        let _ = std::fs::write(s.join("nodes").join("peers.json"), "[]");
        let _ = std::fs::write(s.join("index.json"), "{\"open\": true}");
        let _ = std::fs::write(s.join("push").join("google-services.json"), app.to_string());
        let _ = std::fs::write(s.join("push").join("x-firebase-adminsdk-1.json"), key.to_string());
        s
    };
    let (app, key) = (app_file("my-notices", PACKAGE), key_file("my-notices", &pem));
    // what goes wrong on the way leaves every byte as it was, and Google is not asked
    let mut broken = pem.clone();
    broken.replace_range(900..904, if &pem[900..904] == "AAAA" { "BBBB" } else { "AAAA" });
    let mut bad: Vec<String> = vec![];
    let cases = [
        ("other-app", app_file("my-notices", "com.example.other"), key.clone(), "for another app"),
        ("two-projects", app_file("another-one", PACKAGE), key.clone(), "different projects"),
        ("broken-key", app.clone(), key_file("my-notices", &broken), "damaged"),
        ("two-keys", key.clone(), key.clone(), "same kind"),
        ("no-room", app.clone(), key.clone(), "could not be kept"),
        ("half-way", app.clone(), key.clone(), "could not be kept"),
        ("half-way-again", app.clone(), key.clone(), "could not be kept"),
    ];
    for (name, app, key, say) in &cases {
        let s = state(name, app, key);
        // the second file cannot be written, or cannot be put in its place when the first one is there already
        match *name {
            "no-room" => _ = std::fs::create_dir_all(s.join("push").join("sender.new").join("x")),
            "half-way" => _ = std::fs::create_dir_all(s.join("push").join("sender.dat").join("x")),
            "half-way-again" => {
                let _ = std::fs::create_dir_all(s.join("push").join("sender.dat").join("x"));
                let _ = std::fs::write(s.join("push").join("phone.json"), "{\"project\": \"from-before\"}");
            }
            _ => {}
        }
        let was = snap(&s);
        let (ok, l) = tried(&s, None, None, g.port);
        if ok || !l.contains(say) || !l.contains("Nothing was changed") || snap(&s) != was {
            bad.push(format!("{}: {} {}", name, l, snap(&s) != was));
        }
    }
    t.check("try by hand: an error at any step leaves both files and everything else as they were, and Google is not asked", bad.is_empty() && g.of(|_| true).is_empty(), format!("{:?}", bad));

    // taken in: only state\push\ changes, the plain files go, the key is locked up
    let s = state("good", &app, &key);
    let outside = |s: &Path| snap(s).into_iter().filter(|x| !x.0.starts_with(s.join("push"))).collect::<Vec<_>>();
    let was = outside(&s);
    g.say(&[(400, "", json!({"error": {"code": 400, "status": "INVALID_ARGUMENT", "message": "The registration token is not a valid FCM registration token", "details": [{"errorCode": "INVALID_ARGUMENT"}]}}))]);
    let (ok, l) = tried(&s, None, None, g.port);
    let names: Vec<String> = snap(&s.join("push")).keys().map(|p| basename(&p.to_string_lossy())).collect();
    let line = pem.lines().nth(3).unwrap_or("?");
    let asked = g.sent().last().map(|r| serde_json::from_str::<Value>(&r.body).unwrap_or_default()).unwrap_or_default();
    t.check(
        "try by hand: both files are taken in and locked up, the plain ones go, nothing outside state\\push\\ changes",
        ok && l.contains("The plain files are deleted") && names == ["phone.json", "sender.dat"] && !on_disk(&s).contains(line) && outside(&s) == was,
        format!("{} {} {:?}", ok, l, names),
    );
    t.check(
        "try by hand: signs in and asks Google to look only (validate_only), at an address that nobody has; that only the address is wrong means that sending is allowed",
        g.passes() == 1 && g.sent().len() == 1 && asked["validate_only"] == json!(true) && str_of(&asked["message"], "token").starts_with("nobody:") && l.contains("Sign-in at Google: yes") && l.contains("Sending: allowed"),
        format!("{} {}", l, asked),
    );
    // the other answers
    let mut say = |code: u16, status: &str, details: Value| {
        g.say(&[(code, "", json!({"error": {"code": code, "status": status, "message": "Project my-notices of sender@my-notices has a fault", "details": details}}))]);
        tried(&s, None, None, g.port)
    };
    let off = say(403, "PERMISSION_DENIED", json!([{"reason": "SERVICE_DISABLED", "metadata": {"consumer": "projects/my-notices"}}]));
    let not = say(403, "PERMISSION_DENIED", json!([]));
    let gone = say(404, "NOT_FOUND", json!([{"errorCode": "UNREGISTERED"}]));
    let fault = say(400, "INVALID_ARGUMENT", json!([{"fieldViolations": [{"field": "message.android.ttl"}]}]));
    let stranger = state("stranger", &app, &key_file("my-notices", &Key::made().unwrap_or_default()));
    let (n, no) = (g.sent().len(), tried(&stranger, None, None, g.port));
    t.check(
        "try by hand: Google's other answers in plain words: the service is switched off and where it is switched on, the key may not send, another fault, a key that Google does not know",
        !off.0 && off.1.contains("switched off in this project") && off.1.contains("Manage API") && !not.0 && not.1.contains("may not send") && gone.0 && !fault.0 && fault.1.contains("answer 400")
            && !no.0 && no.1.contains("Sign-in at Google: no. Google does not know this key any more") && g.sent().len() == n,
        format!("{:?} {:?} {:?} {:?} {:?}", off, not, gone, fault, no),
    );
    // another state folder gets the locked-up files from the program; the first one stays as it is
    let (two, was) = (nb.join("try").join("two"), snap(&s));
    let _ = std::fs::create_dir_all(&two);
    let from = tried(&two, Some("test"), Some(&s), g.port);
    let none = tried(&nb.join("try").join("two-projects"), None, Some(&nb.join("try").join("other-app")), g.port);
    t.check(
        "try by hand: another state folder gets the locked-up files from the program, not by hand; without a phone in it no test notification goes out",
        !from.0 && from.1.contains("Files: yes") && from.1.contains("Sending: allowed") && from.1.contains("No paired phone") && two.join("push").join("sender.dat").is_file() && snap(&s) == was && !none.0 && none.1.contains("no locked-up files"),
        format!("{:?} {:?}", from, none),
    );
    let all = [l, off.1, not.1, gone.1, fault.1, no.1, from.1, none.1, format!("{:?}", bad)].join("\n");
    t.check("try by hand: what it says names no project, account, key, pass or address", ["my-notices", "another-one", MAIL, "gserviceaccount", "pass-", "nobody:", "AIza", line].iter().all(|w| !all.contains(*w)), all);
}
/// everything that lies in a folder, as text
fn on_disk(d: &Path) -> String {
    let mut t = String::new();
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            t.push_str(&on_disk(&e.path()));
        } else {
            t.push_str(&String::from_utf8_lossy(&std::fs::read(e.path()).unwrap_or_default()));
        }
    }
    t
}

pub fn notices_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let nb = base.join("notices");
    let (cards, roots) = (nb.join("cards"), nb.join("kept"));
    for d in [&cards, &roots.join("cellar"), &nb.join("ws").join("kitchen")] {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = write_json(&cards.join("fake-endpoint.json"), &super::fake_card(llm));
    let (a, _rx, cfg) = backend(&nb.join("a"), llm, &cards, &roots);
    a.start_timers();
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        by_hand(t, &nb);
        body(t, &a, &cfg, &nb, &roots)
    }));
    if res.is_err() {
        t.check("notifications ran without a panic", false, "panic");
    }
    pids.extend(a.spawned_pids());
    a.nodes_shutdown();
    a.shutdown();
    std::thread::sleep(Duration::from_millis(300));
}

fn body(t: &mut T, a: &Backend, cfg: &Config, nb: &Path, roots: &Path) {
    let addr = format!("127.0.0.1:{}", super::port(PORT));
    let l = a.node_listen("127.0.0.1", super::port(PORT));
    let (pp, pk) = odlink::keypair();
    let keys = Keys { public: pp, private: pk };
    let code = str_of(&a.node_code_new(CodeFor::Control)["code"], "code").to_string();
    let Ok(pin) = odlink::phone_pair(&Direct { addr: addr.clone() }, &keys, "Pocket phone", &code) else {
        _ = t.check("notices: a phone is paired", false, format!("{:?}", l.err()));
        return;
    };
    let conn = || PhoneSession::connect(&Direct { addr: addr.clone() }, &keys, &pin, Arc::new(|| {}));
    let Ok(s) = conn() else { _ = t.check("notices: the phone connects", false, ""); return };
    let local = json!({"provider": "local", "id": "fake-endpoint"});
    let project = |n: &str, d: &Path| a.project_create(n, &d.to_string_lossy(), &local, None).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let (pid, kept) = (project("Kitchen plan", &nb.join("ws").join("kitchen")), project("Cellar", &roots.join("cellar")));
    let chat = |p: &str| {
        let sid = a.project_session_new(p).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
        let lid = a.lock().by_sid.get(&sid).copied().unwrap_or(0);
        (sid, lid)
    };
    let ((sid, lid), (ksid, klid)) = (chat(&pid), chat(&kept));
    // a card that waits, and its answer: gives the card's number, once it is there
    let hit = json!([{"rule": "token", "label": "a token", "masked": "q8***", "where": "prompt", "line": 1, "fp": "fp-notice-test"}]);
    let card = |sid: &str, lid: u64, p: &str| {
        let (b, p, h) = (a.clone(), p.to_string(), hit.clone());
        std::thread::spawn(move || b.secrets_card(lid, &p, "claude", "Model", "architect", "prompt", h.as_array().unwrap(), &[], 10, ""));
        let find = || a.lock().lives.get(&lid).and_then(|l| l.pending.last().map(|x| x.0.clone()));
        wait(5000, || find().is_some());
        let _ = sid;
        find().unwrap_or_default()
    };
    let done = |sid: &str, req: &str| {
        let _ = a.session_approval(sid, req, false);
        let lid = a.lock().by_sid.get(sid).copied().unwrap_or(0);
        wait(3000, || a.lock().lives.get(&lid).is_none_or(|l| l.pending.is_empty()));
    };

    // ---------------------------------------------------------------- not set up: nothing is said to anybody
    let pem = Key::made().unwrap_or_default();
    let Some(g) = Key::read(&pem).and_then(Stand::start) else { _ = t.check("notices: a key is made and the stand-in runs", false, ""); return };
    let r = s.call("push_token", json!({"fid": "abc"}), 5000);
    t.check(
        "notices: off until the owner sets them up: the phone gets no project, and its address is refused",
        s.hello.as_object().is_some_and(|h| h.get("push") == Some(&Value::Null)) && s.hello["can"].to_string().contains("push") && r.as_ref().is_err_and(|e| e.contains("not set up")) && a.notices_view()["ready"] == json!(false) && a.notices_test().is_err(),
        format!("{} {:?}", s.hello, r),
    );

    // ---------------------------------------------------------------- the two files
    let down = nb.join("downloads");
    let push = cfg.state_dir.join("push");
    let _ = std::fs::create_dir_all(&down);
    let public = |package: &str| app_file("my-notices", package);
    let sender = |project: &str| key_file(project, &pem);
    let file = down.join("google-services.json");
    let _ = std::fs::write(&file, public("com.example.other").to_string());
    let other = a.notices_file(&file);
    let _ = std::fs::write(&file, public(PACKAGE).to_string());
    let first = a.notices_file(&file);
    let _ = std::fs::write(push.join("put here by hand.json"), sender("another-one").to_string());
    let mixed = a.notices_view();
    let unsaid = s.call("hello", json!({}), 5000).unwrap_or_default();
    let quiet = next_ev(&s, 400, |v| v["ev"] == json!("push")).is_none();
    t.check(
        "notices: a file for another app and two files of different projects are told in words, and nothing is on; the phone is not told that there is nothing, which would make it forget its address",
        other.as_ref().is_err_and(|e| e.contains(PACKAGE)) && first.is_ok() && str_of(&mixed, "wrong").contains("\"my-notices\"") && str_of(&mixed, "wrong").contains("\"another-one\"") && mixed["ready"] == json!(false) && unsaid["now"].is_u64() && unsaid.get("push").is_none() && quiet,
        format!("{:?} {:?} {} {} {}", other, first, mixed, unsaid, quiet),
    );
    drain(&s);
    let _ = std::fs::write(push.join("put here by hand.json"), sender("my-notices").to_string());
    let v = a.notices_view();
    let ev = next_ev(&s, 3000, |v| v["ev"] == json!("push"));
    let line = pem.lines().nth(3).unwrap_or("?").to_string();
    let disk = on_disk(&cfg.state_dir);
    t.check(
        "notices: a key file put there by hand is taken in and does not lie there open afterwards; the phone hears the public part only",
        v["ready"] == json!(true) && !push.join("put here by hand.json").exists() && push.join("sender.dat").is_file() && !disk.contains("PRIVATE KEY") && !disk.contains(&line)
            && ev.as_ref().is_some_and(|e| e["push"] == json!({"project": "my-notices", "sender": "4711", "app": "1:4711:android:ab", "key": "AIzaTest"})) && !v.to_string().contains("AIza") && !v.to_string().contains("gserviceaccount"),
        format!("{} {:?}", v, ev),
    );

    // ---------------------------------------------------------------- the phone's address and its key
    let bad = s.call("push_token", json!({"fid": "a b\"}"}), 5000);
    let none = s.call("push_token", json!({"token": null, "why": "No Play services"}), 5000);
    let why = a.notices_view()["phones"][0].clone();
    let one = s.call("push_token", json!({"fid": "fid-of-this-phone"}), 5000).unwrap_or_default();
    let two = s.call("push_token", json!({"fid": "fid-of-this-phone"}), 5000).unwrap_or_default();
    let sealed = str_of(&one, "seal").to_string();
    let real = a.notices_test();
    t.check(
        "notices: a phone gives its address and gets a key of its own, the same each time; without Google's services it says why; a test never reaches the real Google",
        bad.is_err() && none.as_ref().is_ok_and(|v| v["seal"].is_null()) && why["ok"] == json!(false) && why["why"] == json!("No Play services") && sealed.len() == 64 && one["seal"] == two["seal"] && a.notices_view()["phones"][0]["ok"] == json!(true)
            && !on_disk(&push).contains(&sealed) && real.as_ref().is_err_and(|e| e.contains("sends nothing to Google")),
        format!("{:?} {:?} {} {:?}", bad, none, why, real),
    );
    a.notices_stand_in(g.port);
    // from here on with the phone's own code: it registers, tells this PC, and keeps the key
    let _ = std::fs::create_dir_all(nb.join("phone"));
    let book = vabrik_phone::push::Book::new(&nb.join("phone"));
    let greet = |s: &PhoneSession| {
        let hello = s.call("hello", json!({}), 5000).unwrap_or_default();
        vabrik_phone::push::greeted(&book, &Pocket, "this-pc", &hello, now_ms(), &|op, v| s.call(op, v, 5000));
    };
    greet(&s);
    t.check("both sides: the phone's own code registers with what the greeting says, and has the key", on_disk(&nb.join("phone")).contains(&sealed) && a.notices_view()["phones"][0]["ok"] == json!(true), on_disk(&nb.join("phone")).len().to_string());

    // ---------------------------------------------------------------- connected: only what the phone does not say it has
    drain(&s);
    let c1 = card(&sid, lid, &pid);
    let e1 = next_ev(&s, 5000, |v| v["ev"] == json!("card")).unwrap_or_default();
    let ok = s.call("told", json!({"id": e1["id"]}), 5000);
    let n1 = g.until(1, 4200);
    done(&sid, &c1);
    let d1 = next_ev(&s, 5000, |v| v["ev"] == json!("card_done")).unwrap_or_default();
    let c2 = card(&sid, lid, &pid);
    done(&sid, &c2);
    let n2 = g.until(1, 4200);
    t.check("notices: nothing goes to Google when the phone says it has the notice, or when the card is answered at once", e1["id"].as_u64().is_some_and(|i| i.abs_diff(now_ms()) < 60000) && ok.is_ok() && n1 == 0 && n2 == 0, format!("{} {:?} {} {}", e1["id"], ok, n1, n2));
    drain(&s);
    let t3 = now_ms();
    let c3 = card(&sid, lid, &pid);
    let e3 = next_ev(&s, 5000, |v| v["ev"] == json!("card")).unwrap_or_default();
    let early = g.until(1, 1500);
    let n3 = g.until(1, 5000);
    let before = g.over(&sealed, 1, 0).len();
    drain(&s);
    // (Google has it a moment before the program hears so, and only then can the link's word of it carry a number)
    wait(3000, || a.notices_view()["last"]["at"].as_u64() >= Some(t3));
    done(&sid, &c3);
    let d3 = next_ev(&s, 5000, |v| v["ev"] == json!("card_done")).unwrap_or_default();
    let ok = s.call("told", json!({"id": d3["id"]}), 5000);
    let after = g.over(&sealed, 1, 4500).len();
    t.check(
        "notices: a card that is answered elsewhere: the phone hears it with a number only if it was told of the card through Google; when it says that it has it, nothing more is sent",
        before == 0 && d1["ev"] == json!("card_done") && d1["id"].is_null() && d3["id"].as_u64() > e3["id"].as_u64() && ok.is_ok() && after == 0,
        format!("{} {} {} {:?} {}", before, d1, d3, ok, after),
    );
    let last = |g: &Stand| g.sent().last().map(|r| (serde_json::from_str::<Value>(&r.body).unwrap_or_default(), r.clone()));
    let Some((m, r)) = last(&g) else { _ = t.check("notices: a phone that says nothing gets it through Google", false, format!("{} {}", early, n3)); return };
    let o = open(&sealed, &m["message"]["data"]).unwrap_or_default();
    t.check(
        "notices: a phone that says nothing within three seconds gets it through Google, under the same number",
        early == 0 && n3 == 1 && o["id"] == e3["id"] && o["k"] == json!("card") && o["sid"] == json!(sid) && o["reqId"] == json!(c3) && o["who"] == json!("Kitchen plan") && o["at"].as_u64().is_some_and(|a| a.abs_diff(now_ms()) < 60000),
        format!("{} {} {} {}", early, n3, e3["id"], o),
    );
    let raw = format!("{}\n{}", r.head, r.body);
    t.check(
        "notices: what Google gets: the address, a sealed text, high priority and one day; no word, name or number of ours in it",
        r.path == "/v1/projects/my-notices/messages:send" && r.head.contains("Authorization: Bearer pass-1") && m["message"]["fid"] == json!("fid-of-this-phone") && m["message"]["android"] == json!({"priority": "HIGH", "ttl": "86400s"})
            && m["message"].as_object().is_some_and(|o| o.len() == 3) && m["message"]["data"].as_object().is_some_and(|o| o.len() == 2)
            && ["Kitchen", "card", "secret", "Pocket", &sid, &c3, &pid, &sealed, &o["id"].to_string()].iter().all(|w| !raw.contains(*w)),
        raw,
    );

    // ---------------------------------------------------------------- not connected
    s.close();
    wait(3000, || a.nodes_view()["phones"][0]["connected"].as_u64().unwrap_or(0) == 0);
    let c4 = card(&sid, lid, &pid);
    let n4 = g.until(2, 2500);
    done(&sid, &c4);
    let o4 = last(&g).and_then(|(m, _)| open(&sealed, &m["message"]["data"])).unwrap_or_default();
    let over = g.over(&sealed, 1, 4000);
    t.check(
        "notices: a card that is answered while the phone is away is taken back through Google, quietly and once",
        over.len() == 1 && over[0]["k"] == json!("done") && over[0]["reqId"] == json!(c4) && over[0]["id"].as_u64() > o4["id"].as_u64() && over[0]["who"].is_null(),
        json!(over).to_string(),
    );
    t.check("notices: a phone that is not connected gets it at once; one pass serves for all", n4 == 2 && o4["reqId"] == json!(c4) && g.passes() == 1, format!("{} {} {}", n4, o4, g.passes()));

    // an answer: to the phone whose message it was, once
    let Ok(s) = conn() else { _ = t.check("notices: the phone connects again", false, ""); return };
    let hello = s.hello["push"]["project"] == json!("my-notices");
    drain(&s);
    let _ = s.call("send", json!({"sid": sid, "text": "TOOLBASH bake the bread"}), 20000);
    let e = next_ev(&s, 60000, |v| v["ev"] == json!("card")).unwrap_or_default();
    let _ = s.call("told", json!({"id": e["id"]}), 5000);
    s.close();
    wait(3000, || a.nodes_view()["phones"][0]["connected"].as_u64().unwrap_or(0) == 0);
    let _ = a.session_approval(&sid, str_of(&e["card"], "reqId"), true);
    let n5 = g.until(3, 60000);
    let o5 = last(&g).and_then(|(m, _)| open(&sealed, &m["message"]["data"])).unwrap_or_default();
    let _ = a.session_prompt(&sid, "typed at the PC");
    std::thread::sleep(Duration::from_millis(500));
    wait(30000, || a.lock().lives.get(&lid).is_none_or(|l| !l.streaming));
    let n6 = g.until(4, 1500);
    t.check(
        "notices: the answer to the phone's own message is told to it when it is away, with the message's first words; an answer to the PC is not",
        hello && n5 == 3 && o5["k"] == json!("answered") && o5["sid"] == json!(sid) && o5["about"] == json!("TOOLBASH bake the bread") && o5["failed"] == json!(false) && n6 == 3,
        format!("{} {} {} {}", hello, n5, o5, n6),
    );

    // ---------------------------------------------------------------- a project that stays on this PC
    let k1 = card(&ksid, klid, &kept);
    let n7 = g.until(4, 3000);
    let o7 = last(&g).and_then(|(m, _)| open(&sealed, &m["message"]["data"])).unwrap_or_default();
    done(&ksid, &k1);
    let hidden = g.over(&sealed, 2, 4000).last().cloned().unwrap_or_default();
    let _ = a.project_phone_set(&kept, true);
    let k2 = card(&ksid, klid, &kept);
    let n8 = g.until(5, 3000);
    let o8 = last(&g).and_then(|(m, _)| open(&sealed, &m["message"]["data"])).unwrap_or_default();
    done(&ksid, &k2);
    g.over(&sealed, 3, 4000);
    let keys_of = |v: &Value| v.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(" ")).unwrap_or_default();
    t.check(
        "notices: of a project hidden on devices only that something waits, not even which chat, also when it is taken back; of one that stays on this PC no word, also not sealed",
        n7 == 4 && o7["k"] == json!("hidden_card") && keys_of(&o7) == "k id at" && hidden["k"] == json!("done") && hidden["hidden"] == json!(true) && keys_of(&hidden) == "k hidden id at" && n8 == 5 && o8["k"] == json!("card") && keys_of(&o8) == "k sid reqId id at",
        format!("{} {} {} {} {}", n7, o7, hidden, n8, o8),
    );
    // a question of the architect, the same way: with its words, without them where the folder stays on this PC, and taken back
    let ask = |p: &str, id: &str| {
        let _ = a.with_proj(p, |r| {
            if !r["escalations"].is_array() {
                r["escalations"] = json!([]);
            }
            r["escalations"].as_array_mut().unwrap().push(json!({"id": id, "kind": "question", "text": "Which oven shall it be?", "from": "coder", "at": now_ms()}));
            Ok(())
        });
        a.emit(json!({"t": "projects"}));
    };
    let mut said = |p: &str, id: &str| {
        let (n, m) = (g.sent().len(), g.over(&sealed, 0, 0).len());
        ask(p, id);
        g.until(n + 1, 3000);
        let o = last(&g).and_then(|(m, _)| open(&sealed, &m["message"]["data"])).unwrap_or_default();
        let _ = a.with_proj(p, |r| {
            r["escalations"].as_array_mut().unwrap().iter_mut().for_each(|e| e["answer"] = json!({"text": "The small one"}));
            Ok(())
        });
        a.emit(json!({"t": "projects"}));
        (o, g.over(&sealed, m + 1, 4000).last().cloned().unwrap_or_default())
    };
    let ((q1, d1), (q2, d2)) = (said(&pid, "esc-n1"), said(&kept, "esc-n2"));
    t.check(
        "notices: a question goes with its first words, without a word where the folder stays on this PC, and is taken back when it is answered",
        q1["k"] == json!("escalation") && q1["eid"] == json!("esc-n1") && q1["pid"] == json!(pid) && q1["what"] == json!("Which oven shall it be?") && d1["eid"] == json!("esc-n1") && d1["reqId"].is_null()
            && q2["eid"] == json!("esc-n2") && keys_of(&q2) == "k eid pid id at" && d2["eid"] == json!("esc-n2"),
        format!("{} {} {} {}", q1, d1, q2, d2),
    );

    // everything that was handed to Google so far, in its order, as the phone's own receiver takes it
    let brought = || -> Vec<String> { g.of(|r| r.path.ends_with("messages:send")).iter().map(|r| phone_gets(&book, r)).collect() };
    let (once, twice) = (brought(), brought());
    let want = [
        "Kitchen plan: asks to use secrets: 1 thing that looks secret would go to Claude".to_string(),
        "Kitchen plan: asks to use secrets: 1 thing that looks secret would go to Claude".into(),
        format!("gone card:{}", c4),
        "Your answer is ready: TOOLBASH bake the bread".into(),
        "A project: that is only shown on the PC waits for you there".into(),
        "gone hidden:".into(),
        "A chat: waits for your yes or no".into(),
        format!("gone card:{}", k2),
        "Kitchen plan: asks: Which oven shall it be?".into(),
        "gone ask:esc-n1".into(),
        "A chat: waits for your answer".into(),
        "gone ask:esc-n2".into(),
    ];
    t.check(
        "both sides: what was handed to Google goes as it is into the phone's own receiver: it asks for the fields that are there and for no other, and shows the words of the link's notification, once; what is taken back goes",
        once.len() == want.len() && once.iter().zip(&want).all(|(a, b)| a.starts_with(b.as_str())) && twice.iter().all(|x| x == "nothing"),
        format!("{:?} {:?}", once, twice),
    );

    // answered in that very moment, when Google has the card and the program has not heard so yet
    // (first the answer to what went before)
    std::thread::sleep(Duration::from_millis(800));
    let (n, m, at) = (g.sent().len(), g.over(&sealed, 0, 0).len(), now_ms());
    g.slow.store(2500, std::sync::atomic::Ordering::SeqCst);
    let c = card(&sid, lid, &pid);
    g.until(n + 1, 5000);
    done(&sid, &c);
    let heard = a.notices_view()["last"]["at"].as_u64() >= Some(at);
    g.slow.store(250, std::sync::atomic::Ordering::SeqCst);
    g.over(&sealed, m + 1, 8000);
    std::thread::sleep(Duration::from_millis(1200));
    let l = g.over(&sealed, 0, 0);
    t.check(
        "notices: a card that is answered while Google has not yet said that it has it is taken back all the same, once",
        !heard && g.sent().len() == n + 1 && l.len() == m + 1 && l.last().is_some_and(|o| o["k"] == json!("done") && o["reqId"] == json!(c)),
        format!("{} {} {} {:?}", heard, g.sent().len() - n, l.len() - m, l.last()),
    );

    // ---------------------------------------------------------------- refusals
    let told = |k: &str| json!({"error": {"code": 1, "status": k, "message": "words of Google", "details": [{"errorCode": k}]}});
    let mut try_ = |say: &[(u16, &str, Value)], ms: u64| {
        let (n, m) = (g.sent().len(), g.over(&sealed, 0, 0).len());
        g.say(say);
        let c = card(&sid, lid, &pid);
        g.until(n + 1, 3000);
        g.until(n + 9, ms);
        let (n, v) = (g.sent().len() - n, a.notices_view());
        done(&sid, &c);
        // (what went is taken back: before the next one, so that "the last one" is the one that is meant)
        if n > 0 && v["last"]["ok"] == json!(true) {
            g.over(&sealed, m + 1, 4000);
        }
        g.say(&[]);
        (n, v)
    };
    let (n1, v1) = try_(&[(503, "Retry-After: 1\r\n", told("UNAVAILABLE"))], 2500);
    let (n2, v2) = try_(&[(503, "Retry-After: 1\r\n", told("UNAVAILABLE")), (503, "Retry-After: 1\r\n", told("UNAVAILABLE"))], 4500);
    t.check(
        "notices: when Google asks to wait it is tried once more after that time, and never a third time; the owner reads why",
        n1 == 2 && v1["last"]["ok"] == json!(true) && n2 == 2 && v2["last"]["ok"] == json!(false) && str_of(&v2["last"], "text").contains("does not work at the moment") && !v2.to_string().contains("words of Google"),
        format!("{} {} {} {}", n1, v1["last"], n2, v2["last"]),
    );
    let p0 = g.passes();
    let (n3, v3) = try_(&[(401, "", told("UNAUTHENTICATED"))], 1500);
    let p1 = g.passes();
    let away = format!("Location: http://127.0.0.1:{}/elsewhere\r\n", g.port);
    let (n4, v4) = try_(&[(302, &away, json!({}))], 1200);
    t.check(
        "notices: a pass that is no longer taken is made anew, once; an answer that points to another address is not followed",
        n3 == 2 && p1 == p0 + 1 && v3["last"]["ok"] == json!(true) && n4 == 1 && v4["last"]["ok"] == json!(false) && g.of(|r| r.path.contains("elsewhere")).is_empty(),
        format!("{} {} {} {} {}", n3, p1 - p0, v3["last"], n4, v4["last"]),
    );
    let (n5, v5) = try_(&[(404, "", told("UNREGISTERED"))], 1000);
    let (n6, _) = try_(&[], 1000);
    t.check(
        "notices: an address that Google does not know any more is forgotten, and nothing is sent to it again",
        n5 == 1 && v5["phones"][0]["ok"] == json!(false) && str_of(&v5["phones"][0], "why").contains("new address") && n6 == 0,
        format!("{} {} {}", n5, v5["phones"], n6),
    );

    // ---------------------------------------------------------------- a new address, a test, the switch, Remove
    let Ok(s) = conn() else { _ = t.check("notices: the phone connects once more", false, ""); return };
    greet(&s);
    let anew = a.notices_view()["phones"][0]["ok"] == json!(true);
    let older = format!("older:kind_of-address{}", "-x".repeat(40));
    let word = s.call("push_token", json!({"token": "MESSENGER"}), 5000);
    let kept_on = a.notices_view()["phones"][0]["ok"] == json!(true);
    let again = s.call("push_token", json!({"token": older}), 5000).unwrap_or_default();
    let sent = a.notices_test();
    let (m, _) = last(&g).unwrap_or_else(|| (Value::Null, Req { path: String::new(), head: String::new(), body: String::new() }));
    let o = open(&sealed, &m["message"]["data"]).unwrap_or_default();
    t.check(
        "notices: a new address is taken under the name the phone gives it, with the same key; the owner's test notice arrives",
        anew && word.is_err() && kept_on && again["seal"] == json!(sealed) && sent == Ok(1) && m["message"]["token"] == json!(older) && m["message"]["fid"].is_null() && o["k"] == json!("test"),
        format!("{} {:?} {}", again, sent, o),
    );
    // the try by hand beside this running Vabrik: a real test notice to the phone it knows, and to none once that is not paired
    let n = g.sent().len();
    let by = tried(&cfg.state_dir, Some("test"), None, g.port);
    let two = g.sent().len() == n + 2;
    let o = last(&g).and_then(|(m, _)| open(&sealed, &m["message"]["data"])).unwrap_or_default();
    let real = g.sent().last().is_some_and(|r| !r.body.contains("validate_only"));
    let tests: Vec<String> = g.sent().iter().rev().filter(|r| !r.body.contains("nobody:")).take(2).map(|r| phone_gets(&book, r)).collect();
    let before = g.of(|r| r.path.ends_with("messages:send")).len();
    let (card_, answer) = (tried(&cfg.state_dir, Some("card"), None, g.port), tried(&cfg.state_dir, Some("answer"), None, g.port));
    let made: Vec<String> = g.of(|r| r.path.ends_with("messages:send")).iter().skip(before).filter(|r| !r.body.contains("nobody:")).map(|r| phone_gets(&book, r)).collect();
    t.check(
        "both sides: the made-up card of the try by hand shows on the phone and goes when it is over; so does a made-up answer",
        card_.0 && answer.0 && made.len() == 3 && made[0] == "Vabrik: asks: this is a test" && made[1].starts_with("gone card:try-") && made[2] == "Your answer is ready: This is a test",
        format!("{:?} {:?} {:?}", made, card_, answer),
    );
    t.check("both sides: the test notification, from the page and from the try by hand, shows on the phone", tests == ["Notifications work: This is a test from your PC."; 2], format!("{:?}", tests));
    let alone = nb.join("alone");
    let _ = std::fs::create_dir_all(alone.join("push"));
    for (p, b) in snap(&push) {
        let _ = std::fs::write(alone.join("push").join(p.file_name().unwrap_or_default()), b);
    }
    let n2 = g.sent().len();
    let unpaired = tried(&alone, Some("test"), None, g.port);
    t.check(
        "try by hand: with \"phone\" a real test notification goes to the paired phone, beside a Vabrik that runs; a phone that is not paired gets none",
        by.0 && by.1.contains("phone 1 of 1: Google took it") && two && real && o["k"] == json!("test") && !unpaired.0 && unpaired.1.contains("No paired phone") && g.sent().len() == n2 + 1 && !by.1.contains("Pocket"),
        format!("{:?} {} {:?}", by, o, unpaired),
    );
    drain(&s);
    let off = a.notices_on(false);
    let gone = next_ev(&s, 3000, |v| v["ev"] == json!("push"));
    let (n7, _) = try_(&[], 3500);
    greet(&s);
    let given_up = !on_disk(&nb.join("phone")).contains(&sealed) && !on_disk(&nb.join("phone")).contains("fid-of-this-phone");
    let on = a.notices_on(true);
    let back = next_ev(&s, 3000, |v| v["ev"] == json!("push"));
    t.check(
        "notices: the switch: off, the phone hears it, gives up its place at Google and its key, and nothing is sent; on again, everything is still there",
        given_up && off.is_ok() && gone.is_some_and(|e| e["push"].is_null()) && n7 == 0 && on.is_ok() && back.is_some_and(|e| e["push"]["project"] == json!("my-notices")) && a.notices_view()["phones"][0]["ok"] == json!(true),
        format!("{} {}", n7, a.notices_view()),
    );
    let log = format!("{} {}", a.nodes_view()["log"], json!(a.phone_log_read(500)));
    let all = on_disk(&cfg.state_dir);
    t.check(
        "notices: the log says that a notice went out; the key, the phone's address and its key are in no log and in no file that can be read",
        log.contains("went to Pocket phone through Google") && [&sealed, "fid-of-this-phone", "older:kind", "pass-1", &line].iter().all(|w| !log.contains(*w) && !all.contains(*w)),
        "",
    );
    let id = a.phone_peers().first().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
    let rm = a.phone_remove(&id);
    let left = a.notices.addresses();
    let all = a.notices_remove();
    let v = a.notices_view();
    t.check(
        "notices: a removed phone's address goes with it; Remove deletes both files and everything about them",
        rm.is_ok() && left == 0 && all.is_ok() && !push.exists() && v["public"].is_null() && v["sender"].is_null() && v["ready"] == json!(false) && down.join("google-services.json").exists(),
        format!("{} {:?} {}", left, all, v),
    );
}
