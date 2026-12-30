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
    let holds = |c: &str| be.freedom_of(&be.lock(), None, c);
    let (hc, he, ha, hb) = (holds(&c), holds(&e), holds(&a), be.freedom_new());
    be.chat_off_record(&e, true);
    turn(&be, &e, "@say hello");
    t.check(
        "nocode: switched on, every chat works by itself, new or old, whatever it had; none is written down as such, so what the owner chose is there again without it; a chat that is not remembered is told as well",
        set.is_ok() && of_new == (None, Some(Freedom::Manual), None) && [hc, he, ha, hb] == [Freedom::Alone; 4] && now(&c).contains(TOLD) && now(&c).contains("without asking the user") && now(&e).contains(TOLD) && be.settings_view()["nocode"] == json!(true),
        format!("{:?} {:?} {:?} {}", set, of_new, [hc, he, ha, hb], now(&e).contains(TOLD)),
    );
    let plus = be.chat_set(&c, None, None, Some(Freedom::Plus)).map(|v| Freedom::of(&v));
    let back = be.chat_set(&c, None, None, Some(Freedom::Alone)).map(|v| Freedom::of(&v));
    t.check(
        "nocode: Auto+ stays the owner's own choice, and from there it goes back to the one mode",
        plus == Ok(Some(Freedom::Plus)) && back == Ok(Some(Freedom::Alone)) && free(&c).is_none(),
        format!("{:?} {:?} {:?}", plus, back, free(&c)),
    );

    // ---- it works by itself (alone.rs): what goes, what is refused, what is asked
    let far = if cfg!(windows) { "C:/Users/somebody/Documents" } else { "/home/somebody/documents" };
    for (f, n) in [("old/note.txt", 5u64), ("clips/long.bin", 9_000_000)] {
        let f = d.join(f);
        let _ = std::fs::create_dir_all(f.parent().unwrap());
        let _ = std::fs::File::create(&f).and_then(|x| x.set_len(n));
    }
    // (its cards, all of them answered with a no; and what the model heard)
    let mut asked = |say: &str| -> (Vec<Value>, String) {
        let _ = be.chat_send(&e, say, &[]);
        let mut l: Vec<Value> = vec![];
        let end = now_ms() + 30000;
        std::thread::sleep(std::time::Duration::from_millis(300));
        while now_ms() < end && !(still(&be, &e) && !crate::queue::at_work(&be.lock(), &e)) {
            if let Some(k) = ev.wait(200, |v| v["t"] == json!("approval") && v["sid"] == json!(e)) {
                let _ = be.session_approval(&e, str_of(&k, "reqId"), false);
                l.push(k);
            }
        }
        (l, be.chat_history(&e).map(|h| h.to_string()).unwrap_or_default())
    };
    let (w, wt) = asked("@write page.html <p>hi\n@bash npm install\n@bash rm -rf old\n@say all of it");
    t.check(
        "nocode: in its folder it works without a card: a file, a package, and deleting what \"Go back\" would bring back",
        w.is_empty() && d.join("page.html").exists() && wt.matches("bash allowed").count() == 2 && !wt.contains("bash refused"),
        format!("{:?} {} | {}", w, d.join("page.html").exists(), wt.chars().rev().take(700).collect::<String>().chars().rev().collect::<String>()),
    );
    let (no, not) = asked(&format!("@bash ls {}\n@write {}/x.txt hi\n@bash taskkill /IM explorer.exe /F", far, far));
    t.check(
        "nocode: what goes beyond its folder is no question to the owner: the model hears why, and that it is to look for another way",
        no.is_empty() && not.contains("it names a place outside its folder") && not.contains("x.txt is outside the project's folder") && not.matches("Vabrik did not do this").count() == 3 && not.contains("another way inside the project"),
        format!("{:?} {} | {}", no, not.matches("Vabrik did not do this").count(), not.chars().rev().take(1500).collect::<String>().chars().rev().collect::<String>()),
    );
    let (yes, _) = asked("@bash git push origin main\n@bash rm -rf clips\n@bash winget install Git.Git");
    let of = |k: usize, w: &str| yes.get(k).map(|v| str_of(&v["plain"], w).to_string()).unwrap_or_default();
    t.check(
        "nocode: going online, deleting for good and installing for the whole PC are asked, each in words anybody can answer, with the command in sight",
        yes.len() == 3 && !of(0, "what").is_empty() && [of(0, "yes"), of(1, "yes"), of(2, "yes")] == ["Put it online", "Delete them", "Install it"] && of(1, "more").contains("clips/long.bin") && yes.iter().all(|k| k["plain"]["hide"] == json!(false) && k["input"]["command"].is_string()),
        format!("{:?}", yes.iter().map(|k| k["plain"].clone()).collect::<Vec<_>>()),
    );

    // ---- with the switch off, what the owner chose for this chat is there again
    let _ = be.command(Some(&e), None, "/nocode");
    let was = holds(&e);
    let (off, _) = asked("@write late.html <p>hi");
    t.check(
        "nocode: with the switch off the chat has its own mode again, and a card is as it was",
        was == Freedom::Manual && off.len() == 1 && off[0]["plain"].is_null() && off[0]["tool"] == json!("write") && !d.join("late.html").exists(),
        format!("{:?} {:?}", was, off),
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
    let no = be.project_wish("  ?? ", Some(&claude()), None, &[]);
    let r = be.project_wish("I want to make a website for my bakery\n@say What should it look like?", Some(&claude()), None, &[]);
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
    let again = be.project_wish("A website for my bakery", Some(&claude()), None, &[]);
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
