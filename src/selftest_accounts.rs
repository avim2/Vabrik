// Several accounts of Claude's (accounts.rs), end to end with the stand-in program: each start in its own folder, a chat that changes over
// and still knows what was said, the switch for a plan that is used up, and what never leads to another account.
use super::chats_t::{claude, desk, desk_end, lines};
use super::{wait_until, Ev, T};
use crate::core::Backend;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const FULL: &str = "You've hit your session limit \u{b7} resets 3pm";

/// one more message and its whole turn, whoever answers it in the end
fn turn(be: &Backend, sid: &str, text: &str) -> String {
    let n = answers(be, sid).len();
    if let Err(e) = be.chat_send(sid, text, &[]) {
        return format!("not sent: {}", e);
    }
    let rests = || be.chat_view(sid).is_ok_and(|v| v["waiting"].is_null()) && !be.lock().live_by_sid(sid).is_some_and(|l| l.streaming);
    // (a change of the account has a moment in which nothing runs and nothing waits yet)
    wait_until(40_000, || answers(be, sid).len() > n && rests() && {
        std::thread::sleep(std::time::Duration::from_millis(700));
        rests()
    });
    answers(be, sid)[n.min(answers(be, sid).len())..].join(" / ")
}
/// what models said in a chat, and how a turn failed
fn answers(be: &Backend, sid: &str) -> Vec<String> {
    let h = be.chat_history(sid).unwrap_or_default();
    let words = |m: &Value| text_of(&m["blocks"]).trim().to_string() + str_of(m, "text") + str_of(m, "error");
    h["history"].as_array().into_iter().flatten().filter(|m| m["role"] == json!("assistant")).map(words).collect()
}
fn page_of(be: &Backend, page: &str, pid: &str) -> String {
    be.set_page(page, pid).map_or_else(|e| format!("no page: {}", e), |v| v.to_string())
}
/// one press on a page of the phone
fn press(be: &Backend, page: &str, key: &str, v: &Value) -> Result<Value, String> {
    be.set_do(&crate::phonefiles::Who { fp: "test", key: "", cid: 0 }, page, "", key, v, None)
}
struct Desk<'a> {
    be: &'a Backend,
    ab: &'a Path,
    log: PathBuf,
}
impl Desk<'_> {
    fn home(&self, acc: &str) -> PathBuf {
        self.be.cfg.claude_home(acc)
    }
    fn put(&self, acc: &str, f: &str, t: &str) {
        let _ = std::fs::write(self.home(acc).join(f), t);
    }
    fn full(&self, acc: &str, on: bool) {
        if on { self.put(acc, "fake-full", "x") } else { let _ = std::fs::remove_file(self.home(acc).join("fake-full")); }
    }
    /// the folders of the runs since `from` that answered a message, by the name of the folder
    fn ran(&self, from: usize) -> Vec<String> {
        let own = |l: &Value| l["argv"].as_array().is_some_and(|a| a.contains(&json!("--model")));
        lines(&self.log)[from..].iter().filter(|l| own(l)).map(|l| Path::new(str_of(l, "configDir")).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).collect()
    }
    fn mark(&self) -> usize {
        lines(&self.log).len()
    }
}
/// every folder and file below, for "nothing changed there"
fn tree(d: &Path) -> Vec<String> {
    let mut out = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        out.push(p.to_string_lossy().into_owned());
        if p.is_dir() {
            out.extend(tree(&p));
        }
    }
    out.sort();
    out
}

pub fn accounts_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("accounts");
    let (be, rx, _) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &Desk { be: &be, ab: &ab, log: ab.join("claude.jsonl") })));
    if res.is_err() {
        t.check("accounts end-to-end ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, d: &Desk) {
    d.put("", "fake-keeps", "x");
    be.claude_check();
    // ---------------------------------------------------------------- one account: as it always was
    let a = be.chat_new(None, None, Some(&claude()), None, None).unwrap_or_default();
    let k = d.mark();
    let one = turn(be, &a, "Remember blue\n@say FIRST");
    let v = be.chat_view(&a).unwrap_or_default();
    let cat = be.chat_catalogue();
    let plain = !cat["list"].as_array().into_iter().flatten().any(|m| m["accounts"].is_object()) && v["account"].is_null();
    let page = page_of(be, "accounts", "");
    t.check(
        "accounts: with one account nothing is written, nothing is said about accounts, and its folder is the one it always had",
        one.contains("FIRST") && d.ran(k) == ["claude-config"] && !be.cfg.state_dir.join("accounts.json").exists() && plain && !page.contains("claude-auto") && !str_of(&v["model"], "label").contains(','),
        format!("{:?} {:?} {} {} {}", one, d.ran(k), plain, v["model"], page),
    );

    // ---------------------------------------------------------------- one more: signed out at first, a folder of its own
    let before = tree(&d.home(""));
    let bad = (be.account_add("me@example.org"), be.account_add("  "), be.account_remove(""));
    let id = be.account_add("Work").map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let twice = be.account_add("work");
    let b = be.chat_new(None, None, Some(&claude()), None, None).unwrap_or_default();
    let set = be.chat_account(&b, Some(&id));
    let k = d.mark();
    let out = be.chat_send(&b, "@say NOBODY", &[]);
    wait_until(8000, || str_of(&be.chat_view(&b).unwrap_or_default()["waiting"], "why").contains("not signed in"));
    let why = format!("{:?} {}", out.as_ref().err(), be.chat_view(&b).unwrap_or_default()["waiting"]);
    let nobody = d.ran(k);
    let _ = be.session_abort(&b);
    t.check(
        "accounts: a new one has a folder of its own beside the first, which stays as it was; signed out it says so, and no other account takes its place",
        bad.0.is_err() && bad.1.is_err() && bad.2.is_err() && twice.is_err() && crate::accounts::id_ok(&id) && d.home(&id).is_dir() && set.is_ok() && tree(&d.home("")) == before && nobody.is_empty() && why.contains("The account \\\"Work\\\" is not signed in"),
        format!("{:?} {} {:?} {:?} {}", bad, id, set.err(), nobody, why),
    );
    d.put(&id, "fake-signed-in", "test");
    d.put(&id, "fake-keeps", "x");
    let st = be.account_again(&id);
    let folder = d.home(&id).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    // ---------------------------------------------------------------- two side by side
    let k = d.mark();
    let (ra, rb) = std::thread::scope(|s| {
        let x = s.spawn(|| turn(be, &a, "@sleep 1500\n@heard"));
        let y = s.spawn(|| turn(be, &b, "Remember red\n@sleep 1500\n@heard"));
        (x.join().unwrap_or_default(), y.join().unwrap_or_default())
    });
    // (the number of an account is by chance: either name may be the first)
    let (mut ran, mut both) = (d.ran(k), [folder.clone(), "claude-config".to_string()]);
    ran.sort();
    both.sort();
    let (va, vb) = (be.chat_view(&a).unwrap_or_default(), be.chat_view(&b).unwrap_or_default());
    t.check(
        "accounts: two chats work side by side, each with its own account's folder, and the one that is not the first is named beside the model",
        st["state"] == json!("signed-in") && ra.contains("heard: blue") && rb.contains("heard: nothing") && ran == both && !str_of(&va["model"], "label").contains("Work") && str_of(&vb["model"], "label").ends_with(", Work") && vb["account"]["name"] == json!("Work"),
        format!("{} {:?} {:?} {:?} {} {}", st, ra, rb, ran, va["model"], vb["model"]),
    );

    // ---------------------------------------------------------------- a chat changes over and back, and still knows what was said
    let k = d.mark();
    let _ = be.chat_account(&a, Some(&id));
    let over = turn(be, &a, "Remember green\n@heard");
    let _ = be.chat_account(&a, None);
    let back = turn(be, &a, "@heard");
    // (one whose conversation is nowhere is told what was said)
    for h in [d.home(""), d.home(&id)] {
        let _ = std::fs::remove_dir_all(h.join("projects"));
    }
    let _ = be.chat_account(&a, Some(&id));
    let lost = turn(be, &a, "@say STILL HERE");
    let told = lines(&PathBuf::from(format!("{}.prompts", d.log.display()))).last().map(|l| str_of(l, "prompt").to_string()).unwrap_or_default();
    let _ = be.chat_account(&a, None);
    t.check(
        "accounts: a chat goes on with another account and back, and each time it knows what was said before; where the conversation is gone, it is told",
        over.contains("heard: blue") && back.contains("heard: blue, green") && d.ran(k) == [folder.clone(), "claude-config".into(), folder.clone()] && lost.contains("STILL HERE") && told.contains("Remember blue") && told.contains("Remember green"),
        format!("{:?} {:?} {:?} {:?} {:?}", over, back, d.ran(k), lost, told.chars().take(300).collect::<String>()),
    );

    // ---------------------------------------------------------------- a plan is used up
    let plan = |used: f64| json!({"limits": [{"kind": "session", "group": "session", "percent": used, "resets_at": null}, {"kind": "weekly_all", "group": "weekly", "percent": 20, "resets_at": null}]}).to_string();
    d.put("", "fake-plan.json", &plan(100.0));
    d.put(&id, "fake-plan.json", &plan(10.0));
    d.full("", true);
    let notes = |ev: &mut Ev, from: usize| -> Vec<String> { ev.wait(60, |_| false); ev.since(from).iter().filter(|v| v["t"] == json!("notice")).map(|v| str_of(v, "text").to_string()).collect() };
    let gone_over = |sid: &str| -> Vec<String> {
        let h = be.chat_history(sid).unwrap_or_default();
        h["history"].as_array().into_iter().flatten().filter(|m| m.to_string().contains("goes on from here")).map(|m| str_of(m, "text").to_string()).collect()
    };
    let fresh = || be.chat_new(None, None, Some(&claude()), None, None).unwrap_or_default();
    let ask = format!("Remember stone\n@full {}\n@heard\n@say DONE", FULL);
    // the switch is off
    let c = fresh();
    let k = d.mark();
    let off = turn(be, &c, &ask);
    t.check("accounts: with the switch off a plan that is used up ends the turn as always, and nobody else is asked", off.contains("hit your session limit") && !off.contains("DONE") && d.ran(k) == ["claude-config"] && gone_over(&c).is_empty(), format!("{:?} {:?}", off, d.ran(k)));
    // on, and nobody ticked
    let auto = be.accounts_auto(true);
    let c = fresh();
    let k = d.mark();
    let nobody = turn(be, &c, &ask);
    t.check("accounts: with the switch on and nobody ticked it stays the same", auto.is_ok() && !nobody.contains("DONE") && d.ran(k) == ["claude-config"], format!("{:?} {:?}", nobody, d.ran(k)));
    // on, and ticked
    let tick = be.account_spare(None, &id, true);
    let c = fresh();
    let (k, e) = (d.mark(), ev.mark());
    let on = turn(be, &c, &ask);
    let next = turn(be, &c, "@heard");
    let v = be.chat_view(&c).unwrap_or_default();
    let said = gone_over(&c);
    let mine = be.chat_history(&c).unwrap_or_default()["history"].as_array().into_iter().flatten().filter(|m| m["role"] == json!("user")).count();
    t.check(
        "accounts: ticked, the same message goes once more with that account; the chat says it in one line, once, and stays there",
        tick.is_ok() && on.contains("DONE") && next.contains("heard: stone") && d.ran(k) == ["claude-config".to_string(), folder.clone(), folder.clone()] && said == ["Main is used up until 3pm. Work goes on from here."] && mine == 2 && v["account"]["id"] == json!(id),
        format!("{:?} {:?} {:?} {:?} {} {} {:?}", on, next, d.ran(k), said, mine, v["account"], notes(ev, e)),
    );
    // both are used up: each is asked once
    d.full(&id, true);
    let c = fresh();
    let (k, e) = (d.mark(), ev.mark());
    let both = turn(be, &c, &ask);
    let ran = d.ran(k);
    let n = notes(ev, e);
    t.check("accounts: when the other one is used up too, each had the message once, and the chat says that nobody is left", !both.contains("DONE") && ran == ["claude-config".to_string(), folder.clone()] && n.iter().any(|x| x.contains("none of the accounts you ticked can go on")), format!("{:?} {:?} {:?}", both, ran, n));
    d.full(&id, false);
    // one whose own numbers say that it is full is not asked at all
    be.plans_put(&crate::accounts::key(&id), vec![json!({"t": crate::plans::HOURS, "used": 100.0, "resets": now_ms() + 3_600_000})], true);
    let c = fresh();
    let k = d.mark();
    let none = turn(be, &c, &ask);
    t.check("accounts: one whose plan has no room is not asked", !none.contains("DONE") && d.ran(k) == ["claude-config"], format!("{:?} {:?}", none, d.ran(k)));
    be.plans_put(&crate::accounts::key(&id), vec![json!({"t": crate::plans::HOURS, "used": 10.0, "resets": null})], true);

    // ---------------------------------------------------------------- nothing else leads to another account
    let mut led = vec![];
    for (what, order) in [
        ("a refusal", "@refuse"),
        ("a flagged message", "@full API Error: Claude Code is unable to respond to this request, which appears to violate our Usage Policy"),
        ("a busy server", "@full API Error: 529 Overloaded. This is a server-side issue, usually temporary"),
        ("a busy server that says it is no limit", "@full API Error: Server is temporarily limiting requests (not your usage limit)"),
        ("no credit", "@full Your credit balance is too low"),
        ("a spending limit", "@full You've hit your monthly spend limit"),
        ("an account that was switched off", "@full Your account has been disabled for violating our terms"),
        ("a sign-in that ended", "@full Not logged in \u{b7} Please run /login"),
    ] {
        let c = fresh();
        let k = d.mark();
        let _ = turn(be, &c, order);
        if d.ran(k) != ["claude-config"] || !gone_over(&c).is_empty() {
            led.push((what, d.ran(k)));
        }
    }
    t.check("accounts: no refusal, flag, ban, busy server, missing credit or ended sign-in ever leads to another account", led.is_empty(), format!("{:?}", led));

    // ---------------------------------------------------------------- a project: its own choice and its own ticks
    let dir = d.ab.join("ws").join("garden");
    let _ = std::fs::create_dir_all(&dir);
    let p = be.project_create("Garden", &dir.to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).map(|p| str_of(&p, "id").to_string()).unwrap_or_default();
    let role = json!({"name": "writer", "model": claude(), "permission": "read", "maxCopies": 1, "job": "writes"});
    let roster = be.project_set_roster(&p, &[role.clone()]);
    let s = be.project_session_new(&p).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let k = d.mark();
    let shut = turn(be, &s, &ask);
    let first = d.ran(k);
    let _ = be.account_spare(Some(&p), &id, true);
    let give = format!("@call delegate {}", json!({"role": "writer", "task": format!("Write it.\nRemember oak\n@full {}\n@say NEVER", FULL)}));
    // (what it does with the message that Vabrik writes to it)
    d.put(&id, "fake-next.txt", "@heard\n@say WRITTEN");
    let (k, e) = (d.mark(), ev.mark());
    let work = turn(be, &s, &give);
    let ran = d.ran(k);
    let rec = be.lock().projects.recs.get(&p).cloned().unwrap_or_default();
    let sub = rec["subs"].as_array().and_then(|a| a.last()).cloned().unwrap_or_default();
    let log = rec["policyLog"].to_string();
    let sent = rec["egress"].to_string();
    let tl = be.tl_read(&p).unwrap_or_default().to_string();
    t.check("accounts: a project without ticks of its own stays with its account, whatever is ticked for chats without a project", roster.is_ok() && !shut.contains("DONE") && first == ["claude-config"], format!("{:?} {:?} {:?}", roster.err(), shut, first));
    t.check(
        "accounts: a role's task goes on with the ticked account in the same conversation; the chat says it once, and the timeline, the project's changes and what was sent name it",
        sub["status"] == json!("done") && str_of(&sub, "report").contains("WRITTEN") && str_of(&sub, "report").contains("heard: oak") && ran == ["claude-config".to_string(), "claude-config".into(), folder.clone()] && notes(ev, e).iter().filter(|n| n.contains("Work goes on from here")).count() == 1
            && log.contains("Claude account") && tl.contains("Work goes on from here") && sent.contains("\"account\":\"Work\"") && sent.contains("\"account\":\"Main\""),
        format!("{} {:?} {:?} {:?} log {} tl {}", sub, work, ran, notes(ev, e), log, tl.contains("goes on from here")),
    );
    // the role's own account, and one a template or a model would bring
    d.full("", false);
    let mut own = role.clone();
    own["account"] = json!(id);
    let kept = be.project_set_roster(&p, &[own]).map(|v| v["roster"][0]["account"].clone()).unwrap_or_default();
    let mut odd = role.clone();
    odd["name"] = json!("other");
    odd["account"] = json!("ffffff");
    let odd = be.project_set_roster(&p, &[role.clone(), odd]).map(|v| v["roster"].clone()).unwrap_or_default();
    let s = be.project_session_new(&p).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let k = d.mark();
    let _ = turn(be, &s, &format!("@call delegate {}", json!({"role": "writer", "task": "Write more.\n@say MORE"})));
    let update = be.project_update(&p, &json!({"account": id, "spare": [], "name": "Garden"}));
    let rec = be.lock().projects.recs.get(&p).cloned().unwrap_or_default();
    t.check(
        "accounts: a role works with its own account, keeps it when its other settings are saved, takes none that is not on the list; no change of a project brings one",
        kept == json!(id) && odd[0]["account"] == json!(id) && odd[1]["account"].is_null() && d.ran(k) == ["claude-config".to_string(), folder.clone()] && update.is_ok() && rec["account"].is_null() && rec["spare"] == json!([id]),
        format!("{} {} {:?} {} {}", kept, odd, d.ran(k), rec["account"], rec["spare"]),
    );
    let set = be.project_account(&p, Some(&id));
    let s = be.project_session_new(&p).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
    let k = d.mark();
    let in_p = turn(be, &s, "@say FROM WORK");
    let there = d.ran(k);
    let _ = be.project_account(&p, None);
    t.check("accounts: a project's chats begin with the account that was chosen for it", set.is_ok() && in_p.contains("FROM WORK") && there == [folder.clone()], format!("{:?} {:?} {:?}", set.err(), in_p, there));

    // ---------------------------------------------------------------- the lists, the plans, the phone
    be.accounts_auto(true).ok();
    d.put("", "fake-signed-in", "first@example.org");
    d.put(&id, "fake-signed-in", "second@example.org");
    be.claude_check();
    d.put("", "fake-models.json", &json!([{"value": "claude-opus-5-6", "displayName": "Opus 5.6"}]).to_string());
    d.put(&id, "fake-models.json", &json!([{"value": "claude-opus-5-6", "displayName": "Opus 5.6"}, {"value": "claude-sonnet-5-6", "displayName": "Sonnet 5.6"}]).to_string());
    be.models_look(0);
    let plans = be.plans_look(0);
    let asked: Vec<&str> = plans["list"].as_array().into_iter().flatten().map(|p| str_of(p, "name")).filter(|n| n.starts_with("Claude")).collect();
    let row = be.chat_catalogue()["list"].as_array().into_iter().flatten().find(|r| r["id"] == json!("claude-sonnet-5-6")).cloned().unwrap_or_default();
    let lists = str_of(&row["accounts"][""], "note").contains("not on your account's list") && row["accounts"][&id]["note"] == json!("");
    t.check("accounts: each one is asked for its own models and its own plan", asked == ["Claude, Main", "Claude, Work"] && lists, format!("{:?} {}", asked, row));
    let _ = press(be, "accounts", &format!("claude-spare:{}", id), &json!(false));
    let off = be.accounts().spare.is_empty();
    let _ = press(be, "accounts", "claude-auto", &json!(false));
    let _ = press(be, &format!("room:{}", c), "claude-account", &json!(id));
    let picked = be.lock().index["chats"][&c]["account"] == json!(id);
    let pages = [page_of(be, "accounts", ""), page_of(be, "p:", &p), page_of(be, &format!("room:{}", c), ""), be.accounts_view().to_string(), be.chat_view(&c).unwrap_or_default().to_string(), be.chat_catalogue().to_string(), be.plans_view().to_string()];
    let no_way = ["add", "rename", "remove", "first"].iter().all(|k| press(be, "accounts", &format!("claude-{}", k), &json!("x")).is_err() && press(be, "accounts", &format!("claude-{}:{}", k, id), &json!("x")).is_err());
    t.check(
        "accounts: the phone sees each plan, the switch and the ticks and can choose for a chat; it has no way to add, name or remove one, and no address is on any page",
        off && !be.accounts().auto && picked && no_way && pages[0].contains("Claude, Work") && pages[0].contains(crate::accounts::RISK) && pages[1].contains("claude-account") && pages[2].contains("claude-account") && !pages.iter().any(|p| p.contains("example.org")),
        format!("{} {} {} {} {:?}", off, be.accounts().auto, picked, no_way, pages),
    );
    let disk = tree(&be.cfg.state_dir).iter().filter(|f| Path::new(f).is_file()).filter(|f| std::fs::read_to_string(f).is_ok_and(|t| t.contains("example.org"))).cloned().collect::<Vec<_>>();
    t.check("accounts: no address of an account is kept on the disk", disk.is_empty(), format!("{:?}", disk));

    // ---------------------------------------------------------------- gone, and a list that is damaged
    let first = be.account_first(&id);
    let n = be.chat_new(None, None, Some(&claude()), None, None).unwrap_or_default();
    let k = d.mark();
    let _ = turn(be, &n, "@say NEW");
    let news = d.ran(k);
    let keeps = tree(&d.home(""));
    let gone = be.account_remove(&id);
    let k = d.mark();
    let sent = be.chat_send(&c, "@say LATER", &[]);
    wait_until(8000, || str_of(&be.chat_view(&c).unwrap_or_default()["waiting"], "why").contains("not on this PC any more"));
    let why = format!("{:?} {}", sent.err(), be.chat_view(&c).unwrap_or_default()["waiting"]);
    let _ = be.session_abort(&c);
    let nobody = d.ran(k);
    let left = ["plans.json", "models.json"].iter().any(|f| std::fs::read_to_string(be.cfg.state_dir.join(f)).unwrap_or_default().contains(&id));
    t.check(
        "accounts: the one for new chats is used by them; removing it takes its own folder and nothing else, and a chat that had it asks for another one",
        first.is_ok() && news == [folder.clone()] && gone.is_ok() && !d.home(&id).exists() && tree(&d.home("")) == keeps && !left && be.accounts().first.is_empty() && nobody.is_empty() && why.contains("not on this PC any more"),
        format!("{:?} {:?} {:?} {} {:?} {}", first.err(), news, gone, left, nobody, why),
    );
    let _ = std::fs::write(be.cfg.state_dir.join("accounts.json"), "{\"claude\": [");
    let add = be.account_add("Third");
    let same = std::fs::read_to_string(be.cfg.state_dir.join("accounts.json")).unwrap_or_default();
    t.check("accounts: a damaged list is not written over, and the first account stays", add.is_err() && same == "{\"claude\": [" && !crate::accounts::read(&be.cfg).several(), format!("{:?} {}", add, same));
}
