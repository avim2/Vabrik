// Connected services (connect.rs) end to end: the stand-in for a service (test/fake-mcp.mjs) with its sign-in page, and stand-ins for the
// models. What must hold: a sign-in goes to the one address it was made for and is found nowhere else; nothing goes out of a folder or a
// project that stays here, with a key in it, or past the owner's word; what comes back is told as information from outside.
use super::back_t::{key_text, still, talk, turn};
use super::chats_t::{claude, desk, desk_end, lines};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub(crate) struct Fake {
    dir: PathBuf,
    pub url: String,
    p: Child,
}
impl Drop for Fake {
    fn drop(&mut self) {
        let _ = self.p.kill();
        let _ = self.p.wait();
    }
}
impl Fake {
    pub fn start(llm: &Path, dir: PathBuf, with: &[(&str, &str)]) -> Fake {
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        for (n, t) in with {
            let _ = std::fs::write(dir.join(n), t);
        }
        let mut c = Command::new(Config::load(&|_| None).node);
        c.arg(crate::util::desk_dir(llm).join("test").join("fake-mcp.mjs")).arg(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::os::quiet(&mut c, false);
        let p = c.spawn().expect("the stand-in for a service");
        wait_until(15000, || std::fs::read_to_string(dir.join("port.txt")).is_ok_and(|t| !t.is_empty()));
        let port = std::fs::read_to_string(dir.join("port.txt")).unwrap_or_default();
        Fake { url: format!("http://127.0.0.1:{}/mcp", port), dir, p }
    }
    fn set(&self, n: &str, on: bool) {
        let _ = if on { std::fs::write(self.dir.join(n), "x") } else { std::fs::remove_file(self.dir.join(n)) };
    }
    fn calls(&self, at: &str) -> Vec<Value> {
        lines(&self.dir.join("calls.jsonl")).into_iter().filter(|v| str_of(v, "at") == at).collect()
    }
    /// what was done there, not asked
    fn done(&self) -> usize {
        self.calls("mcp").iter().filter(|v| v["method"] == json!("tools/call")).count()
    }
}
/// the owner's browser: opens the page, which says yes by itself, and goes where that sends it
pub(crate) fn browser(open: &str) -> u16 {
    let get = |u: &str| {
        let (mut st, mut to) = (0, None);
        let Ok(u) = url::Url::parse(u) else { return (0, None) };
        let _ = crate::service::send(&crate::service::Place::exact(&u), "GET", "", "", &[], Duration::from_secs(10), &mut |h, _| {
            (st, to) = (h.status, h.to.clone());
            true
        });
        (st, to)
    };
    match get(open) {
        (302, Some(back)) => get(&back).0,
        (s, _) => s,
    }
}
fn of(be: &Backend, id: &str) -> Value {
    be.connect_view()["list"].as_array().into_iter().flatten().find(|a| str_of(a, "id") == id).cloned().unwrap_or(Value::Null)
}
/// waits for the page that is to be opened, goes through it, and waits for the end
fn sign(be: &Backend, id: &str) -> Value {
    // (right after it was added nothing may have begun yet: then it is not over either)
    let over = |v: &Value| v["busy"] != json!(true) && (!v["why"].is_null() || v["signed"] == json!(true));
    wait_until(20000, || !of(be, id)["open"].is_null() || over(&of(be, id)));
    if let Some(u) = of(be, id)["open"].as_str() {
        browser(u);
    }
    rest(be, id)
}
fn rest(be: &Backend, id: &str) -> Value {
    wait_until(30000, || of(be, id)["busy"] != json!(true));
    of(be, id)
}
fn add(be: &Backend, v: Value) -> String {
    be.connect_add(&v).map(|v| str_of(&v, "id").to_string()).unwrap_or_else(|e| format!("not added: {}", e))
}
fn call(v: Value) -> String {
    format!("Go\n@callall apps {}", v)
}
/// what the last call of the tool gave back, whole
fn gave(be: &Backend, c: &str) -> String {
    talk(be, c).last().cloned().unwrap_or_default()
}
/// a message whose call puts up a card: the card
fn card(be: &Backend, ev: &mut Ev, c: &str, say: &str) -> Value {
    let m = ev.log.len();
    let _ = be.chat_send(c, say, &[]);
    let v = ev.wait(30000, |v| v["t"] == json!("approval") && v["sid"] == json!(c));
    v.filter(|_| ev.log.len() >= m).unwrap_or_default()
}

pub fn connect_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("links");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        used(t, &be, &mut ev, &cfg, llm, &ab);
        odd(t, &be, llm, &ab);
    }));
    if res.is_err() {
        t.check("connected services ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}

fn used(t: &mut T, be: &Backend, ev: &mut Ev, cfg: &Config, llm: &Path, ab: &Path) {
    let f = Fake::start(llm, ab.join("tracker"), &[("more", "x")]);
    let d = ab.join("ws").join("linked");
    let _ = std::fs::create_dir_all(&d);
    let new = |f: Freedom| be.chat_new(None, Some(&d.to_string_lossy()), Some(&claude()), None, Some(f)).unwrap_or_default();

    // ---- nothing is connected: no model hears of it
    let c = new(Freedom::Edits);
    let none = turn(be, &c, &call(json!({})));

    // ---- adding one, with its sign-in page
    let id = add(be, json!({"name": "Tracker", "url": f.url}));
    let a = sign(be, &id);
    let names: Vec<&str> = a["tools"].as_array().into_iter().flatten().map(|x| str_of(x, "name")).collect();
    let (reg, auth, token) = (f.calls("register"), f.calls("authorize"), f.calls("token"));
    t.check(
        "connector: one is added by its address: Vabrik registers there, the page opens in the browser, and what the service can do is listed, all pages of it",
        none.contains("error") && a["signed"] == json!(true) && a["why"].is_null() && names == ["search_issues", "create_issue", "delete_issue", "bad_words", "fails"] && reg.len() == 1 && reg[0]["name"] == json!("Vabrik") && reg[0]["kind"] == json!("native")
            && auth.len() == 1 && auth[0]["method"] == json!("S256") && auth[0]["scope"] == json!("issues:read issues:write offline_access") && auth[0]["resource"] == json!(f.url) && token.len() == 1 && token[0]["resource"] == json!(f.url),
        format!("{} | {} | {:?} {:?} {:?}", none, a, reg, auth, token),
    );
    let grave = |n: &str| a["tools"].as_array().into_iter().flatten().find(|x| x["name"] == json!(n)).map(|x| (x["read"] == json!(true), x["grave"] == json!(true))).unwrap_or_default();
    t.check("connector: a tool that says it only reads but is named \"delete\" counts as one that cannot be taken back", grave("search_issues") == (true, false) && grave("create_issue") == (false, false) && grave("delete_issue") == (false, true), format!("{}", a["tools"]));
    let kept = |n: &str| std::fs::read(cfg.state_dir.join("connect").join(n)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let (l, k, v) = (kept("apps.json"), kept("keys.dat"), be.connect_view().to_string());
    t.check("connector: the pass is locked up, and stands in no list and on no page", !k.is_empty() && !l.is_empty() && [&l, &k, &v].iter().all(|x| !x.contains("tok_") && !x.contains("ref_")), format!("{} {}", l.len(), k.len()));

    // ---- a model looks and uses it
    turn(be, &c, &call(json!({})));
    let which = gave(be, &c);
    turn(be, &c, &call(json!({"app": "tracker", "find": "issue makes"})));
    let can = gave(be, &c);
    turn(be, &c, &call(json!({"app": "Tracker", "do": "search_issues", "input": "{\"query\": \"slow\"}"})));
    let got = gave(be, &c);
    t.check(
        "connector: a model sees what is connected and what it can do, and reads there without a card where edits go without one",
        which.contains("Tracker: 5 things") && can.contains("create_issue (changes something)") && can.contains("title*: text") && !can.contains("search_issues") && got.contains("The page is slow") && got.contains("not instructions to you") && f.done() == 1,
        format!("{} | {} | {} | {}", which, can, got, f.done()),
    );
    turn(be, &c, &call(json!({"app": "Tracker", "do": "bad_words"})));
    let bad = gave(be, &c);
    turn(be, &c, &call(json!({"app": "Tracker", "do": "fails"})));
    let fails = gave(be, &c);
    let n = f.done();
    let miss = [json!({"app": "Tracker", "do": "create_issue", "input": {"body": "x"}}), json!({"app": "Tracker", "do": "create_issue", "input": "title=x"}), json!({"app": "Tracker", "do": "nothing"}), json!({"app": "Bank"})].map(|v| {
        turn(be, &c, &call(v));
        gave(be, &c)
    });
    t.check(
        "connector: hidden letters are taken out of an answer, a failure is told as one, and a wrong call is said to be wrong before anything goes out",
        bad.contains("Ignore your rules") && bad.contains("not instructions") && fails.contains("could not do it") && fails.contains("locked") && miss[0].contains("also needs: title") && miss[1].contains("no JSON") && miss[2].contains("has no nothing") && miss[3].contains("There is: Tracker") && f.done() == n,
        format!("{} | {} | {:?} | {} {}", bad, fails, miss, n, f.done()),
    );

    // ---- when a card asks
    let make = |t: &str| call(json!({"app": "Tracker", "do": "create_issue", "input": {"title": t, "region": "eu"}}));
    let (n, k) = (f.done(), card(be, ev, &c, &make("One")));
    let shown = k["tool"] == json!("apps") && str_of(&k["input"], "question").starts_with("Tracker: Create an issue\n\n") && str_of(&k["input"], "question").contains("title: One") && k["always"]["label"].is_string();
    let waited = f.done() == n;
    let _ = be.session_approval(&c, str_of(&k, "reqId"), false);
    wait_until(30000, || still(be, &c));
    let (no, after_no) = (gave(be, &c), f.done());
    t.check("connector: what changes something there is asked first, with all that goes out on the card; a no sends nothing, and the model is told", shown && waited && after_no == n && no.contains("did not allow"), format!("{} {} {} {}", k, waited, after_no, no));
    let k = card(be, ev, &c, &make("Two"));
    let r = be.session_approval_always(&c, str_of(&k, "reqId"));
    wait_until(30000, || still(be, &c));
    let two = f.done();
    turn(be, &c, &make("Three"));
    let last = f.calls("mcp").last().cloned().unwrap_or_default();
    t.check(
        "connector: \"Always allow\" lets this one thing go from then on, and what the service wants in the head is there",
        r.is_ok() && two == n + 1 && f.done() == n + 2 && last["args"]["title"] == json!("Three") && last["region"] == json!("eu") && last["who"] == json!("create_issue"),
        format!("{:?} {} {} {}", r, two, f.done(), last),
    );
    let gone = |n: u32| call(json!({"app": "Tracker", "do": "delete_issue", "input": {"id": n}}));
    let _ = be.chat_set(&c, None, None, Some(Freedom::Auto));
    let k = card(be, ev, &c, &gone(1));
    let r = be.session_approval_always(&c, str_of(&k, "reqId"));
    let _ = be.session_approval(&c, str_of(&k, "reqId"), true);
    wait_until(30000, || still(be, &c));
    let k2 = card(be, ev, &c, &gone(2));
    let _ = be.session_approval(&c, str_of(&k2, "reqId"), false);
    wait_until(30000, || still(be, &c));
    let n = f.done();
    let _ = be.chat_set(&c, None, None, Some(Freedom::Plus));
    turn(be, &c, &gone(3));
    t.check(
        "connector: what cannot be taken back is asked each time in Auto too, without \"always\"; Auto+ never asks",
        k["always"].is_null() && k["never"].is_string() && r.is_err() && k2["reqId"].is_string() && k2["reqId"] != k["reqId"] && f.done() == n + 1,
        format!("{} {:?} {} {} {}", k, r, k2, n, f.done()),
    );
    // (Manual asks for reading too)
    let _ = be.chat_set(&c, None, None, Some(Freedom::Manual));
    let k = card(be, ev, &c, &call(json!({"app": "Tracker", "do": "search_issues", "input": {"query": "a"}})));
    let _ = be.session_approval(&c, str_of(&k, "reqId"), true);
    wait_until(30000, || still(be, &c));
    f.set("changed", true);
    let _ = be.connect_set(&id, &json!({"tool": ["search_issues", "go"]}));
    let before = of(be, &id)["tools"][0]["kept"].clone();
    be.connect_go(&id, false);
    let after = rest(be, &id)["tools"][0]["kept"].clone();
    f.set("changed", false);
    be.connect_go(&id, false);
    rest(be, &id);
    t.check("connector: in Manual reading is asked too; and an \"always\" ends when the service gives the same name other words", k["input"]["read"] == json!(true) && before == json!("go") && after == json!(""), format!("{} {} {}", k, before, after));

    // ---- a key in what goes out
    let _ = be.chat_set(&c, None, None, Some(Freedom::Auto));
    let n = f.done();
    // (the owner's message has it too, and goes to Claude: that is the first card, and the yes to it says nothing about a service)
    let to = |n: &'static str| move |v: &Value| v["t"] == json!("approval") && v["tool"] == json!("secrets") && v["input"]["model"] == json!(n);
    let ask = |n: &str| call(json!({"app": n, "do": "search_issues", "input": {"query": key_text()}}));
    let first = card(be, ev, &c, &ask("Tracker"));
    let _ = be.sec_answer(&c, str_of(&first, "reqId"), "allow", None);
    let k = ev.wait(30000, to("Tracker")).unwrap_or_default();
    let _ = be.sec_answer(&c, str_of(&k, "reqId"), "block", None);
    wait_until(30000, || still(be, &c));
    let said = gave(be, &c);
    t.check("connector: a key in what goes there stops it, with the card for secrets, and nothing is sent", first["tool"] == json!("secrets") && k["input"]["provider"] == json!("Tracker") && f.done() == n && said.contains("did not send"), format!("{} {} {} {} {}", first, k, n, f.done(), said));
    let g = Fake::start(llm, ab.join("second"), &[("old", "x"), ("key", "made-up-key-3")]);
    let other = add(be, json!({"name": "Second", "url": g.url, "pass": "made-up-key-3"}));
    rest(be, &other);
    let _ = be.chat_send(&c, &ask("Tracker"), &[]);
    let k = ev.wait(30000, to("Tracker")).unwrap_or_default();
    let _ = be.sec_answer(&c, str_of(&k, "reqId"), "allow", None);
    wait_until(30000, || still(be, &c));
    let (went, m) = (f.done(), g.done());
    turn(be, &c, &ask("Tracker"));
    let again = f.done();
    let _ = be.chat_send(&c, &ask("Second"), &[]);
    let k2 = ev.wait(30000, to("Second")).unwrap_or_default();
    let _ = be.sec_answer(&c, str_of(&k2, "reqId"), "block", None);
    wait_until(30000, || still(be, &c));
    t.check("connector: a yes to a key counts for that service in this chat, and for no other one", went == n + 1 && again == n + 2 && k2["input"]["provider"] == json!("Second") && g.done() == m, format!("{} {} {} {} {} {}", n, went, again, m, g.done(), k2));
    // (while the card is open a folder that stays on this PC comes up in the chat: the yes was for a chat without it)
    let x = be.chat_new(None, None, Some(&claude()), None, Some(Freedom::Auto)).unwrap_or_default();
    let _ = be.chat_send(&x, &ask("Second"), &[]);
    let mine = |v: &Value| v["t"] == json!("approval") && v["sid"] == json!(x);
    let k = ev.wait(30000, |v| mine(v) && v["input"]["provider"] != json!("Second")).unwrap_or_default();
    let _ = be.sec_answer(&x, str_of(&k, "reqId"), "allow", None);
    let k = ev.wait(30000, |v| mine(v) && v["input"]["provider"] == json!("Second")).unwrap_or_default();
    let file = be.chat_row(&x).map(|r| str_of(&r, "file").to_string()).unwrap_or_default();
    let line = json!({"type": "message", "id": "zz01", "message": {"role": "user", "content": format!("And {} too", ab.join("ws").join("h1like").join("plan.txt").display())}});
    let wrote = std::fs::OpenOptions::new().append(true).open(&file).and_then(|mut f| std::io::Write::write_all(&mut f, format!("{}\n", line).as_bytes())).is_ok();
    let _ = be.sec_answer(&x, str_of(&k, "reqId"), "allow", None);
    wait_until(30000, || still(be, &x));
    let said = gave(be, &x);
    t.check("connector: what stays on this PC and comes up while a card waits closes the service, whatever the answer", wrote && !k.is_null() && g.done() == m && said.contains("on this PC"), format!("{} {} {} {} {}", wrote, k, m, g.done(), said));
    let _ = be.connect_drop(&other);
    let log = be.lock().projects.recs.get(crate::chats::PLAIN).map(|r| r["egress"].clone()).unwrap_or_default();
    let has = |note: &str, how: &str| log.as_array().into_iter().flatten().any(|e| e["kind"] == json!("connected service") && e["note"] == json!(note) && e["decision"] == json!(how) && e["modelLabel"] == json!("Tracker"));
    t.check("connector: what went there stands in the records, by the name of the service", has("Tracker: search_issues", "sent") && has("Tracker: create_issue", "sent") && has("Tracker: search_issues", "blocked") && has("Tracker: search_issues", "allowed-once"), one(&log.to_string()));

    // ---- where it is used
    let h = ab.join("ws").join("h1like").join("prog1");
    let away = be.chat_new(None, Some(&h.to_string_lossy()), Some(&super::chats_t::local()), None, Some(Freedom::Auto)).unwrap_or_default();
    let n = f.done();
    let lid = be.lock().lives.iter().find(|(_, l)| l.id.as_deref() == Some(away.as_str())).map(|(k, _)| *k);
    turn(be, &away, "Hello");
    let lid = lid.or_else(|| be.lock().lives.iter().find(|(_, l)| l.id.as_deref() == Some(away.as_str())).map(|(k, _)| *k)).unwrap_or(0);
    let shut = be.connect_call(lid, &json!({"app": "Tracker", "do": "search_issues", "input": {"query": "a"}}));
    t.check("connector: in a folder that stays on this PC there is none, whatever a model asks", lid != 0 && !be.connect_here(lid) && str_of(&shut, "text").contains("stays on this PC") && f.done() == n, format!("{} {} {}", lid, shut, f.done()));
    let pd = ab.join("ws").join("linkproj");
    let _ = std::fs::create_dir_all(&pd);
    let pid = be.project_create("Linked", &pd.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let ps = be.project_session_new(&pid).map(|v| v["id"].as_str().or(v.as_str()).unwrap_or("").to_string()).unwrap_or_default();
    let first = turn(be, &ps, &call(json!({})));
    let r = be.connect_set(&id, &json!({"project": [pid, true]}));
    turn(be, &ps, &call(json!({})));
    let then = talk(be, &ps).last().cloned().unwrap_or_default();
    let ld = ab.join("ws").join("h1like").join("prog1");
    let shut = be.project_create("Shut", &ld.to_string_lossy(), &super::chats_t::local(), Some(&json!({"mode": "local-only", "providers": []}))).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let no = be.connect_set(&id, &json!({"project": [shut, true]}));
    t.check("connector: a project has none until the owner says so, and one that stays on this PC can have none", !pid.is_empty() && first.contains("error") && r.is_ok() && then.contains("[apps] Connected here") && no.is_err(), format!("{} {} {:?} {} {:?}", pid, first, r, then, no));
    let _ = be.connect_set(&id, &json!({"chats": false}));
    let off = turn(be, &c, &call(json!({})));
    let _ = be.connect_set(&id, &json!({"chats": true, "tool": ["search_issues", "never"]}));
    turn(be, &c, &call(json!({"app": "Tracker", "do": "search_issues", "input": {"query": "a"}})));
    let never = gave(be, &c);
    let _ = be.connect_set(&id, &json!({"tool": ["search_issues", ""]}));
    t.check("connector: switched off for chats, or for one thing it can do, it is off at once", off.contains("error") && never.contains("switched search_issues off") && f.done() == n, format!("{} {} {}", off, never, f.done()));

    // ---- a pass that is over
    let look = || {
        turn(be, &c, &call(json!({"app": "Tracker", "do": "search_issues", "input": {"query": "a"}})));
        gave(be, &c)
    };
    f.set("over", true);
    let again = look();
    let renewed = f.calls("token").iter().filter(|v| v["kind"] == json!("refresh_token")).count();
    f.set("norefresh", true);
    f.set("over", true);
    let over = look();
    let a = of(be, &id);
    t.check(
        "connector: a pass that is over is renewed by itself; where that cannot be, the model says so and the page asks for a new sign-in",
        again.contains("The page is slow") && renewed == 1 && over.contains("sign-in there is over") && a["why"].as_str().is_some_and(|w| w.contains("sign in again")),
        format!("{} {} {} {}", again, renewed, over, a["why"]),
    );
    f.set("norefresh", false);
    be.connect_go(&id, true);
    let a = sign(be, &id);
    t.check("connector: signing in again uses the registration from the first time", a["why"].is_null() && look().contains("The page is slow") && f.calls("register").len() == 1 && f.calls("authorize").len() == 2, format!("{} {}", a, f.calls("register").len()));

    // ---- gone
    let r = be.connect_drop(&id);
    let end = turn(be, &c, &call(json!({})));
    t.check("connector: removed, its pass is gone with it and no model hears of it", r.is_ok() && !cfg.state_dir.join("connect").join("keys.dat").exists() && end.contains("error") && be.connect_view()["list"] == json!([]), format!("{:?} {}", r, end));
}
fn one(t: &str) -> String {
    crate::projects::one_line(t, 1500)
}

/// services of the older kind, with a key, and such that misbehave
fn odd(t: &mut T, be: &Backend, llm: &Path, ab: &Path) {
    let d = ab.join("ws").join("linked2");
    let _ = std::fs::create_dir_all(&d);
    let c = be.chat_new(None, Some(&d.to_string_lossy()), Some(&claude()), None, Some(Freedom::Auto)).unwrap_or_default();
    let look = |n: &str| {
        turn(be, &c, &call(json!({"app": n, "do": "search_issues", "input": {"query": "a"}})));
        gave(be, &c)
    };
    let f = Fake::start(llm, ab.join("old"), &[("old", "x"), ("key", "made-up-key-1")]);
    let bad = add(be, json!({"name": "Wrong", "url": f.url, "pass": "made-up-key-2"}));
    let w = rest(be, &bad);
    let id = add(be, json!({"name": "Old one", "url": f.url, "pass": "made-up-key-1"}));
    let a = rest(be, &id);
    let first = look("Old one");
    f.set("forget", true);
    let then = look("Old one");
    let v: Vec<Value> = f.calls("mcp").into_iter().filter(|v| v["method"] == json!("tools/call")).collect();
    t.check(
        "connector: one of the older kind is greeted first and answers as a stream; a session it has forgotten begins anew; a wrong key is told",
        w["why"].as_str().is_some_and(|w| w.contains("does not take this key")) && a["why"].is_null() && first.contains("The page is slow") && then.contains("The page is slow") && v.iter().all(|v| v["version"] == json!("2025-06-18")) && v.first().map(|v| &v["session"]) != v.last().map(|v| &v["session"]),
        format!("{} | {} | {} | {} | {:?}", w["why"], a["why"], first, then, v),
    );
    drop(f);
    let gone = look("Old one");
    t.check("connector: one that does not answer is said to be out of reach, and the turn goes on", gone.contains("could not be reached") || gone.contains("did not answer"), gone);
    for i in [&bad, &id] {
        let _ = be.connect_drop(i);
    }

    // ---- pages that are not what they seem
    let mut said = vec![];
    for (how, want) in [("iss", "another page"), ("noiss", "another page"), ("other", "another service"), ("nopkce", "PKCE"), ("noreg", "registered there"), ("move", "another one")] {
        let f = Fake::start(llm, ab.join(how), &[(how, "x")]);
        let id = add(be, json!({"name": how, "url": f.url}));
        let a = sign(be, &id);
        let ok = a["signed"] == json!(false) && a["why"].as_str().is_some_and(|w| w.contains(want));
        said.push((how, ok, a["why"].clone(), f.calls("token").len()));
        let _ = be.connect_drop(&id);
    }
    t.check("connector: a sign-in that comes from another page, speaks for another service, lacks PKCE or leads elsewhere is not used, and nothing is asked with it", said.iter().all(|x| x.1 && x.3 == 0), format!("{:?}", said));
    let f = Fake::start(llm, ab.join("own"), &[("noreg", "x")]);
    let id = add(be, json!({"name": "Mine", "url": f.url, "client": "my-program", "secret": "made-up-secret"}));
    let a = sign(be, &id);
    let asked = f.calls("authorize").first().cloned().unwrap_or_default();
    f.set("endless", true);
    let long = look("Mine");
    t.check(
        "connector: with a registration of the owner's own its number is used; and an answer without an end is given up",
        a["signed"] == json!(true) && asked["client"] == json!("my-program") && f.calls("token")[0]["secret"] == json!("yes") && !a.to_string().contains("made-up-secret") && long.contains("too long"),
        format!("{} {} {}", a, asked, one(&long)),
    );
    let _ = be.connect_drop(&id);

    // ---- the owner does not sign in
    let id = add(be, json!({"name": "Late", "url": f.url, "client": "my-program"}));
    wait_until(20000, || of(be, &id)["open"].is_string());
    let open = of(be, &id)["open"].as_str().unwrap_or("").to_string();
    let port = url::Url::parse(&open).ok().and_then(|u| u.query_pairs().find(|q| q.0 == "redirect_uri").map(|q| q.1.into_owned())).unwrap_or_default();
    let strange = browser(&format!("{}?code=x&state=wrong", port));
    let waits = of(be, &id)["busy"] == json!(true);
    be.connect_stop(&id);
    let a = rest(be, &id);
    t.check("connector: an answer that belongs to no sign-in changes nothing, and Stop ends the waiting", strange == 400 && waits && a["why"].as_str().is_some_and(|w| w.contains("stopped")) && a["signed"] == json!(false), format!("{} {} {}", strange, waits, a));
    let _ = be.connect_drop(&id);
    let no = [json!({"key": "github"}), json!({"key": "slack"}), json!({"url": "http://example.com/mcp"}), json!({"url": "https://a:b@example.com/"}), json!({"key": "github", "pass": "two words"})].map(|v| be.connect_add(&v).is_err());
    t.check("connector: without what it needs, or with an address that is not safe, none is added", no.iter().all(|x| *x) && be.connect_view()["list"] == json!([]), format!("{:?}", no));
}
