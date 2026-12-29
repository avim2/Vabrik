// "I don't write code" (nocode.rs) end to end, with the stand-in for Claude: what is told to whom, what a card says, what a new chat may
// do, and a project out of one sentence whose finished work lands in its folder by itself, there and nowhere else.
use super::arch_t::{last_sub, proj};
use super::back_t::{still, talk, turn};
use super::chats_t::{claude, desk, desk_end};
use super::{Ev, T, wait_until};
use crate::arch::ToolCtx;
use crate::chain::git;
use crate::core::Backend;
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

/// what git says there
fn git_says(cfg: &Config, args: &[&str], dir: &Path) -> String {
    String::from_utf8_lossy(&git(cfg, args, dir).unwrap_or_default()).into_owned()
}
/// every card yes, until it is done or the time is over
fn go(be: &Backend, ev: &mut Ev, ms: u64, done: &dyn Fn() -> bool) -> bool {
    let end = now_ms() + ms;
    while !done() && now_ms() < end {
        if let Some(v) = ev.wait(200, |v| v["t"] == json!("approval")) {
            let _ = be.session_approval(str_of(&v, "sid"), str_of(&v, "reqId"), true);
        }
    }
    done()
}
/// one call of the architect's, as its program would send it
fn lead(be: &Backend, ev: &mut Ev, pid: &str, sid: &str, call: Value) -> Value {
    let (b, ctx) = (be.clone(), ToolCtx::lead(be, pid, sid));
    let h = std::thread::spawn(move || b.run_tool_as(&ctx, &call));
    go(be, ev, 120000, &|| h.is_finished());
    h.join().unwrap_or_default()
}

pub fn nocode_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("nocode");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let d = ab.join("ws").join("shop");
    let _ = std::fs::create_dir_all(&d);
    let at = d.to_string_lossy().into_owned();
    let now = |id: &str| std::fs::read_to_string(cfg.state_dir.join("mind").join("now").join(format!("{}.md", id))).unwrap_or_default();
    let free = |c: &str| Freedom::of(&be.lock().index["chats"][c]);
    const TOLD: &str = "The user does not write code";

    // ---- off at first; for one chat; for all
    let a = be.chat_new(None, Some(&at), Some(&claude()), None, None).unwrap_or_default();
    turn(&be, &a, "@say hello");
    let first = (be.settings_view()["nocode"].clone(), now(&a).contains(TOLD), free(&a));
    let one = be.command(Some(&a), None, "/nocode");
    turn(&be, &a, "@say again");
    let own = (now(&a).contains(TOLD), be.nocode_all());
    let b = be.chat_new(None, Some(&at), Some(&claude()), None, None).unwrap_or_default();
    turn(&be, &b, "@say hello");
    let other = now(&b).contains(TOLD);
    t.check(
        "nocode: off at first; /nocode switches it on for one chat, whose model is told so with its next answer, and for no other",
        first == (json!(false), false, None) && one.is_ok() && own == (true, false) && !other,
        format!("{:?} {:?} {:?} {}", first, one, own, other),
    );
    let set = be.mind_set("nocode", &json!(true));
    let c = be.chat_new(None, Some(&at), Some(&claude()), None, None).unwrap_or_default();
    turn(&be, &c, "@say hello");
    let e = be.chat_new(None, Some(&at), Some(&claude()), None, Some(Freedom::Manual)).unwrap_or_default();
    let of_new = (free(&c), free(&e), free(&a));
    be.chat_off_record(&e, true);
    turn(&be, &e, "@say hello");
    t.check(
        "nocode: switched on, a new chat begins in Auto and never in Auto+; one that the owner began otherwise stays so, older ones too; a chat that is not remembered is told as well",
        set.is_ok() && of_new == (Some(Freedom::Auto), Some(Freedom::Manual), None) && now(&c).contains(TOLD) && now(&e).contains(TOLD) && be.settings_view()["nocode"] == json!(true),
        format!("{:?} {:?} {}", set, of_new, now(&e).contains(TOLD)),
    );

    // ---- what a card says
    let mut card = |say: &str| -> Value {
        let _ = be.chat_send(&e, say, &[]);
        let k = ev.wait(30000, |v| v["t"] == json!("approval") && v["sid"] == json!(e)).unwrap_or_default();
        let _ = be.session_approval(&e, str_of(&k, "reqId"), false);
        wait_until(30000, || still(&be, &e));
        k
    };
    let (w, rm, odd) = (card("@write page.html <p>hi"), card("@bash rm -rf old"), card("@bash node -e 1"));
    let _ = be.command(Some(&e), None, "/nocode");
    let off = card("@write page.html <p>hi");
    t.check(
        "nocode: a card says in everyday words what would happen; what deletes, or what Vabrik cannot read, stands there openly; and with it off a card is as it was",
        w["plain"] == json!({"what": "Write the file page.html", "hide": true, "said": ""})
            && rm["plain"]["what"] == json!("Delete old")
            && rm["plain"]["hide"] == json!(false)
            && str_of(&odd["plain"], "what").contains("cannot put into words")
            && odd["plain"]["hide"] == json!(false)
            && [&w, &rm, &odd].iter().all(|k| !k["input"].is_null() && k["own"].is_null())
            && off["plain"].is_null(),
        format!("{} | {} | {} | {}", w["plain"], rm["plain"], odd["plain"], off["plain"]),
    );

    // ---- what an answer made
    turn(&be, &c, "@write index.html <h1>Cakes</h1>");
    let mark = ev.wait(20000, |v| v["t"] == json!("changed") && v["sid"] == json!(c) && v["files"].as_u64() > Some(0)).unwrap_or_default();
    let kept = be.point_marks(&c).as_array().and_then(|l| l.last().cloned()).unwrap_or_default();
    t.check(
        "nocode: an answer that made a page says which file a person wants to open, at once and when the chat is opened again",
        mark["open"] == json!("index.html") && mark["plain"] == json!(true) && kept["open"] == json!("index.html") && kept["plain"] == json!(true),
        format!("{} | {}", mark, kept),
    );

    // ---- a project out of one sentence
    let no = be.project_wish("  ?? ", Some(&claude()));
    let r = be.project_wish("I want to make a website for my bakery\n@say What should it look like?", Some(&claude()));
    let (pid, sid) = r.as_ref().map(|v| (str_of(v, "pid").to_string(), str_of(v, "sid").to_string())).unwrap_or_default();
    wait_until(60000, || still(&be, &sid) && talk(&be, &sid).len() > 1);
    let p = proj(&be, &pid);
    let dir = ab.join("ws").join("Website for my bakery");
    let team: Vec<String> = p["roster"].as_array().into_iter().flatten().map(|r| format!("{} {} {}", str_of(r, "name"), str_of(r, "permission"), str_of(&r["model"], "provider"))).collect();
    let log = git_says(&cfg, &["log", "--format=%s"], &dir);
    let words = now(&sid);
    t.check(
        "nocode: one sentence makes a project: a new folder with git, an architect and two roles of the one company, and the wish as its first message",
        no.is_err() && p["name"] == json!("Website for my bakery") && Path::new(str_of(&p, "folder")) == dir && log.trim() == "Start" && team == ["builder run claude", "checker read claude"]
            && p["boundary"]["providers"] == json!(["claude"]) && p["pullConf"]["level"] == json!("press") && words.contains(TOLD) && words.contains("sign it off yourself")
            && talk(&be, &sid).first().is_some_and(|l| l.contains("website for my bakery")),
        format!("{:?} {:?} | {} {} {:?} {:?} {} {} | {:?}", no, r, p["name"], p["folder"], team, log, p["boundary"], p["pullConf"], talk(&be, &sid)),
    );
    let again = be.project_wish("A website for my bakery", Some(&claude()));
    let second = again.as_ref().map(|v| str_of(v, "pid").to_string()).unwrap_or_default();
    t.check("nocode: the same wish again gets a folder of its own", str_of(&proj(&be, &second), "folder").ends_with("Website for my bakery 2"), format!("{:?} {}", again, proj(&be, &second)["folder"]));

    // ---- work goes into the folder once the architect signed it off, and not before
    let d1 = lead(&be, &mut ev, &pid, &sid, json!({"tool": "delegate", "role": "builder", "task": "@write index.html <h1>Bread</h1>"}));
    let s1 = last_sub(&be, &pid, "builder");
    let item = || proj(&be, &pid)["queue"]["items"].as_array().and_then(|l| l.iter().find(|i| i["sub"] == s1["id"]).cloned()).unwrap_or_default();
    go(&be, &mut ev, 60000, &|| item()["state"] == json!("ready"));
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let early = dir.join("index.html").exists();
    let role = now(str_of(&s1, "sid")).contains(TOLD);
    let sign = lead(&be, &mut ev, &pid, &sid, json!({"tool": "sign_off", "summary": "The first page.", "tasks": [s1["board"]]}));
    let there = go(&be, &mut ev, 40000, &|| git_says(&cfg, &["log", "-1", "--name-only", "--format="], &dir).contains("index.html"));
    wait_until(10000, || be.point_marks(&sid).as_array().and_then(|l| l.last()).is_some_and(|p| p["open"] == json!("index.html")));
    let mark = be.point_marks(&sid).as_array().and_then(|l| l.last().cloned()).unwrap_or_default();
    t.check(
        "nocode: a role's finished work is in the folder, committed, once the architect signed it off and not before; no test command is needed; the chat's last answer offers to open it",
        !early && !role && there && mark["open"] == json!("index.html"),
        format!("early {} role told {} there {} | {} | {} | {} | {}", early, role, there, one_line(str_of(&d1, "text"), 400), one_line(str_of(&sign, "text"), 400), item(), mark),
    );
    // a test command that fails keeps it out
    let _ = std::fs::write(dir.join("package.json"), "{\"scripts\":{\"test\":\"exit 1\"}}");
    let conf = be.project_tests_set(&pid, "exit 1", 60);
    let _ = lead(&be, &mut ev, &pid, &sid, json!({"tool": "delegate", "role": "builder", "task": "@write two.html <p>2"}));
    let s2 = last_sub(&be, &pid, "builder");
    let _ = lead(&be, &mut ev, &pid, &sid, json!({"tool": "sign_off", "summary": "The second.", "tasks": [s2["board"]]}));
    go(&be, &mut ev, 8000, &|| dir.join("two.html").exists());
    let kept_out = !dir.join("two.html").exists();
    // and with a repository host nothing goes by itself
    let _ = be.project_tests_set(&pid, "", 60);
    let bare = ab.join("host.git");
    let _ = git(&cfg, &["init", "-q", "--bare", &bare.to_string_lossy()], &ab);
    // (its address is a host's; whatever would go there lands in this folder instead)
    let _ = git(&cfg, &["config", &format!("url.{}.insteadOf", bare.to_string_lossy().replace('\\', "/")), "https://github.com/somebody/shop.git"], &dir);
    let _ = git(&cfg, &["remote", "add", "origin", "https://github.com/somebody/shop.git"], &dir);
    let _ = lead(&be, &mut ev, &pid, &sid, json!({"tool": "delegate", "role": "builder", "task": "@write three.html <p>3"}));
    let s3 = last_sub(&be, &pid, "builder");
    let _ = lead(&be, &mut ev, &pid, &sid, json!({"tool": "sign_off", "summary": "The third.", "tasks": [s3["board"]]}));
    go(&be, &mut ev, 8000, &|| dir.join("three.html").exists());
    let sent = git_says(&cfg, &["branch", "-a"], &bare);
    t.check(
        "nocode: work whose tests fail stays out of the folder; and in a project with a repository host nothing is merged, pushed or put there by itself",
        conf.is_ok() && kept_out && !dir.join("three.html").exists() && sent.trim().is_empty() && proj(&be, &pid)["pulls"].as_array().is_none_or(Vec::is_empty),
        format!("{:?} {} {} [{}] {}", conf.err(), kept_out, dir.join("three.html").exists(), sent, proj(&be, &pid)["pulls"]),
    );

    // ---- off again, from the phone
    let who = crate::phonefiles::Who { fp: "test", key: "test", cid: 0 };
    let page = be.set_page("mind", "").map(|v| v.to_string()).unwrap_or_default();
    let bad = be.set_do(&who, "mind", "", "nocode", &json!("yes"), None);
    let set = be.set_do(&who, "mind", "", "nocode", &json!(false), None);
    t.check("nocode: the phone's Notes page has the switch too, and takes only on or off", page.contains("I don't write code") && bad.is_err() && set.is_ok() && !be.nocode_all(), format!("{} {:?} {:?}", page.len(), bad, set));
    turn(&be, &c, "@say bye");
    let n = be.chat_new(None, Some(&at), Some(&claude()), None, None).unwrap_or_default();
    t.check("nocode: off again, chats are told nothing of it and a new one begins as before", set.is_ok() && !now(&c).contains(TOLD) && free(&n).is_none(), format!("{:?} {:?}", set, free(&n)));
    desk_end(&be, pids);
}
