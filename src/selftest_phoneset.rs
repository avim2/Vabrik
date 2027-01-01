// The settings pages of a phone (phoneset.rs) and the model mode switch (mode.rs), end to end over a real link: what is pressed there
// happens here, a hidden or confidential project has no pages, nothing that belongs to the PC alone can be reached through them, and the
// switch says what it would stop before it stops anything. The switch is a stand-in; the owner's own script is never run by a test.
use super::T;
use super::phone_t::{drain, next_ev};
use crate::core::Backend;
use crate::util::*;
use odlink::PhoneSession;
use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;

pub(crate) const SWITCH: &str = r#"param([string]$Action, [switch]$NoServer, [switch]$UserConfirmed, [switch]$Restore)
$d = $PSScriptRoot
Add-Content "$d\mode-said.txt" "$Action NoServer=$NoServer Confirmed=$UserConfirmed Restore=$Restore"
switch ($Action) {
    'check' { Get-Content "$d\mode-report.txt"; exit [int](Get-Content "$d\mode-code.txt") }
    'on' { Start-Sleep -Milliseconds 700; Set-Content "$d\qwen-mode.on" 'x'; 'PC FREED'; exit 0 }
    'off' { Remove-Item "$d\qwen-mode.on"; exit 0 }
}
"#;
fn report(fb: &Path, live: &str, more: &[&str], code: i32) {
    let t = format!("Memory commit: 41 of 96 GB.  Model server running: False.  Qwen mode flag: False\r\nLive harness sessions: {}\r\nEmulators running:     none\r\nWSL running:           True  (load 0.4)\r\n{}\r\nRESULT: said.\r\n", live, more.join("\r\n"));
    let _ = std::fs::write(fb.join("mode-report.txt"), t);
    let _ = std::fs::write(fb.join("mode-code.txt"), code.to_string());
}
/// the lines of a page, those in its boxes as well
fn lines(v: &Value) -> Vec<Value> {
    let mut out = vec![];
    for i in v["items"].as_array().into_iter().flatten() {
        out.push(i.clone());
        // (what the search finds are no lines of the page)
        if i["k"] != json!("find") {
            out.extend(lines(i));
        }
    }
    out
}
fn item(v: &Value, key: &str) -> Value {
    lines(v).into_iter().find(|i| i["key"] == json!(key) || i["act"]["key"] == json!(key)).unwrap_or(Value::Null)
}

pub(super) fn settings_along(t: &mut T, a: &Backend, s: &PhoneSession, q: &PhoneSession, fb: &Path, (pid, hidden, pfp): (&str, &str, &str)) {
    let page = |p: &str, of: &str| s.call("set_page", json!({"page": p, "pid": of}), 10000);
    let put = |p: &str, of: &str, k: &str, v: Value| s.call("set_do", json!({"page": p, "pid": of, "key": k, "value": v}), 20000);
    let e = |r: &Result<Value, String>| r.as_ref().err().cloned().unwrap_or_default();

    // ---------------------------------------------------------------- every page there is
    let root = page("", "").unwrap_or_default();
    let mut bad = vec![];
    let mut seen = 0;
    let mut todo: Vec<(String, String)> = ["p:", "p:roles", "p:policies"].map(|p| (p.to_string(), pid.to_string())).to_vec();
    todo.push(("".into(), "".into()));
    let mut done: Vec<(String, String)> = vec![];
    while let Some(at) = todo.pop() {
        if done.contains(&at) {
            continue;
        }
        match page(&at.0, &at.1) {
            Err(e) => bad.push(format!("{:?}: {}", at, e)),
            Ok(v) => {
                seen += 1;
                let l = lines(&v);
                // each line is of a kind the device knows, says something, and names no place on this PC
                let known = ["head", "note", "switch", "pick", "words", "do", "line", "go", "card", "find", "gap", "own"];
                for i in &l {
                    let k = str_of(i, "k");
                    let full = match k {
                        "switch" | "words" | "do" => !str_of(i, "key").is_empty() && !str_of(i, "t").is_empty(),
                        "pick" => i["options"].as_array().is_some_and(|o| o.iter().any(|o| o["v"] == i["value"])),
                        "go" => !str_of(i, "page").is_empty() || !str_of(i, "plan").is_empty(),
                        "card" => i["items"].is_array(),
                        // (what the search finds leads to pages that are there; the colours are a page of the app's own)
                        "find" => i["items"].as_array().is_some_and(|l| !l.is_empty() && l.iter().map(|x| str_of(x, "page")).filter(|p| *p != "look").all(|p| page(p, "").is_ok())),
                        "gap" => true,
                        _ => !str_of(i, "t").is_empty(),
                    };
                    if !known.contains(&k) || !full {
                        bad.push(format!("{:?}: {}", at, i));
                    }
                    if k == "go" && i["plan"].is_null() {
                        todo.push((str_of(i, "page").into(), at.1.clone()));
                    }
                }
                if str_of(&v, "title").is_empty() || l.is_empty() || (v.to_string().contains(":\\\\") && !at.0.starts_with("p:sub:")) {
                    bad.push(format!("{:?}: {}", at, v.to_string().chars().take(300).collect::<String>()));
                }
            }
        }
        done.push(at);
    }
    t.check("phone settings: every page opens, from the first one on; each line is of a known kind, and no page names a place on this PC (but for what a model wrote itself)", bad.is_empty() && seen >= 22 && s.hello["can"].to_string().contains("\"settings\""), format!("{} pages {:?}", seen, bad));

    // ---------------------------------------------------------------- the app's switches
    let guard = a.guard_enabled();
    let (g1, e1) = (put("chats", "", "guard", json!(!guard)), put("permissions", "", "free", json!("auto")));
    let (gn, en) = (a.guard_enabled(), a.approval_mode());
    let _ = put("chats", "", "guard", json!(guard));
    let e2 = put("permissions", "", "free", json!("manual"));
    let e3 = put("", "", "free", json!("everything"));
    t.check(
        "phone settings: a switch changes the PC at once, and the page comes back as it is then",
        !root["items"].is_null() && gn != guard && item(&g1.unwrap_or_default()["page"], "guard")["on"] == json!(!guard) && en == "auto" && item(&e1.unwrap_or_default()["page"], "free")["value"] == json!("auto") && e2.is_ok() && e3.is_err() && a.approval_mode() == "ask",
        format!("{} {}", gn, en),
    );
    let (r1, r2) = (put("away", "", "awayMinutes", json!(60)), put("research", "", "source:wikipedia", json!(false)));
    let runs = a.runs_view()["settings"]["awayMinutes"].clone();
    t.check("phone settings: long runs and research", r1.is_ok() && runs == json!(60) && (r2.is_ok() || e(&r2).contains("not a choice")), format!("{:?} {:?} {}", r1.err(), r2.err(), runs));

    // ---------------------------------------------------------------- the colours
    drain(q);
    let look = crate::ui::look::Look::from_json(&json!({"palette": "fuji-morning", "light": true})).json();
    let lk = s.call("look_set", json!({"look": look}), 5000);
    let heard = next_ev(q, 5000, |v| v["ev"] == json!("look"));
    let kept = crate::ui::look::Look::load(&a.cfg.state_dir).json();
    let odd = s.call("look_set", json!({"look": {"palette": "..\\..\\x", "light": true}}), 5000);
    let after = crate::ui::look::Look::load(&a.cfg.state_dir).json();
    t.check(
        "phone settings: colours chosen on one device are the PC's, and every other device hears of them; one that is not a palette changes nothing",
        lk.is_ok() && kept["palette"] == json!("fuji-morning") && kept["light"] == json!(true) && heard.as_ref().is_some_and(|v| v["look"]["palette"] == json!("fuji-morning")) && odd.is_err() && after == kept,
        format!("{:?} {} {:?} {:?}", lk, kept, heard, odd),
    );

    // ---------------------------------------------------------------- a project
    let name0 = a.project_get(pid).map(|p| str_of(&p, "name").to_string()).unwrap_or_default();
    let n1 = put("p:", pid, "name", json!("Phone, renamed"));
    let named = a.project_get(pid).map(|p| str_of(&p, "name").to_string()).unwrap_or_default();
    let _ = put("p:", pid, "name", json!(name0));
    let t1 = put("p:", pid, "test", json!("git --version"));
    let tc = a.project_get(pid).map(|p| crate::testrun::test_conf(&p).map(|t| t.0).unwrap_or_default()).unwrap_or_default();
    let t2 = put("p:", pid, "test", json!(""));
    let add = put("p:roles", pid, "add", json!("painter"));
    let per = put("p:role:painter", pid, "permission", json!("write"));
    let job = put("p:role:painter", pid, "job", json!("Draws the pictures"));
    let role = a.project_get(pid).ok().and_then(|p| p["roster"].as_array()?.iter().find(|r| r["name"] == json!("painter")).cloned()).unwrap_or_default();
    let odd = put("p:role:painter", pid, "permission", json!("everything"));
    let off = put("p:role:painter", pid, "remove", Value::Null);
    let left = a.project_get(pid).ok().map(|p| p["roster"].to_string().contains("painter"));
    t.check(
        "phone settings: a project's name, its test command and its roles; a role that is taken off has no page any more",
        n1.is_ok() && named == "Phone, renamed" && t1.is_ok() && tc == "git --version" && t2.is_ok() && add.is_ok() && per.is_ok() && job.is_ok() && role["permission"] == json!("write") && role["job"] == json!("Draws the pictures") && odd.is_err() && off.as_ref().is_ok_and(|v| v["page"].is_null()) && left == Some(false),
        format!("{:?} {} {:?} {} {:?} {:?} {:?} {} {:?} {:?}", n1.err(), named, t1.err(), tc, add.err(), per.err(), job.err(), role, odd, off.err()),
    );
    let rules = page("p:rules", pid).unwrap_or_default();
    let drop = lines(&rules).iter().find_map(|i| i["drop"].as_str().map(String::from)).unwrap_or_default();
    let n = |a: &Backend| a.project_get(pid).ok().and_then(|p| Some(p["rules"].as_array()?.len())).unwrap_or(0);
    let (n0, d, n2) = (n(a), put("p:rules", pid, &drop, Value::Null), n(a));
    let back = put("p:rules", pid, "restore", Value::Null);
    let pol = page("p:policies", pid).unwrap_or_default();
    let key = lines(&pol).iter().find(|i| i["k"] == json!("switch") && !str_of(i, "key").contains(':')).map(|i| (str_of(i, "key").to_string(), i["on"] == json!(true))).unwrap_or_default();
    let was = a.policy_effective(pid)[key.0.as_str()].clone();
    let p1 = put("p:policies", pid, &key.0, json!(!key.1));
    let now = a.policy_effective(pid)[key.0.as_str()].clone();
    let p2 = put("p:policies", pid, &format!("default:{}", key.0), Value::Null);
    let again = a.policy_effective(pid)[key.0.as_str()].clone();
    t.check(
        "phone settings: what runs without asking and what models may do, each with its way back",
        !drop.is_empty() && d.is_ok() && n2 + 1 == n0 && back.is_ok() && n(a) >= n0 && p1.is_ok() && now == json!(!key.1) && was == json!(key.1) && p2.is_ok() && again == was,
        format!("{} {} -> {} -> {} {:?} | {:?} {} {} {} {:?}", drop, n0, n2, n(a), d.err(), key, was, now, again, p1.err()),
    );

    // ---------------------------------------------------------------- the board, the repository, what it made, and chats kept at the top
    let task = a.board_owner_add(pid, "Paint the door", "Green, two coats.").unwrap_or_default();
    let at = format!("p:task:{}", task);
    let (k0, k1) = (page(&at, pid), put(&at, pid, "note", json!("Not the hinges.")));
    let whole = k1.as_ref().map(|v| v["page"].to_string()).unwrap_or_default();
    let repo = a.project_get(pid).map(|p| str_of(&p, "folder").to_string()).unwrap_or_default();
    let _ = std::fs::write(Path::new(&repo).join("door.txt"), "green\n");
    let g0 = page("p:git", pid).unwrap_or_default();
    let (c0, c1) = (put("p:git", pid, "commit", json!("  ")), put("p:git", pid, "commit", json!("The door is green")));
    let pull = put("p:git", pid, "pull", Value::Null);
    let pg = a.lock().projects.recs.get(pid).and_then(|r| r["pages"].as_array().and_then(|l| l.first()).map(|p| str_of(p, "id").to_string()));
    let gone = pg.as_ref().map(|id| put("p:pages", pid, &format!("page-off:{}", id), Value::Null));
    let still = pg.as_ref().is_some_and(|id| page("p:pages", pid).unwrap_or_default().to_string().contains(&format!("page-off:{}\"", id)));
    let not_mine = put("p:plans", pid, "plan-off:c-nothing", Value::Null);
    t.check(
        "phone settings: a task of the board with everything about it and a note; commit and pull; a page is removed; a plan that is not this project's is not",
        k0.as_ref().is_ok_and(|v| v.to_string().contains("Green, two coats.")) && whole.contains("Not the hinges.") && !item(&g0, "commit").is_null() && c0.is_err() && c1.as_ref().is_ok_and(|v| str_of(v, "say").starts_with("Committed")) && (pull.is_ok() || !e(&pull).is_empty()) && gone.as_ref().is_none_or(|r| r.is_ok()) && !still && not_mine.is_err(),
        format!("{:?} | {} | {} | {:?} {:?} {:?} | {:?} {:?} {} | {:?}", k0, whole, g0, c0, c1.as_ref().map(|v| v["say"].clone()), pull.as_ref().err(), pg, gone.map(|r| r.err()), still, not_mine),
    );
    let m = "local/fake-endpoint";
    let of = || a.model_notes().get(m).cloned().unwrap_or_default();
    let (n1, n2) = (put(&format!("note:{}", m), "", "note", json!("Careful, but slow.")), put(&format!("note:{}", m), "", "trust", json!("verify")));
    let kept = of();
    let shown = page("notes", "").unwrap_or_default().to_string();
    let n3 = put(&format!("note:{}", m), "", "trust", json!("blindly"));
    let _ = put(&format!("note:{}", m), "", "trust", json!("normal"));
    let _ = put(&format!("note:{}", m), "", "note", json!(""));
    t.check(
        "phone settings: the owner's note on a model, and whether its work is checked first; taken back again",
        n1.is_ok() && n2.is_ok() && kept["note"] == json!("Careful, but slow.") && kept["trust"] == json!("verify") && shown.contains("always checked") && shown.contains("Careful, but slow.") && n3.is_err() && of().is_null() && put("note:local/nobody", "", "note", json!("x")).is_err(),
        format!("{:?} {:?} {} {} {:?} {}", n1.err(), n2.err(), kept, shown, n3, of()),
    );
    let subs = page("p:subs", pid).unwrap_or_default();
    let one = lines(&subs).iter().find(|i| i["k"] == json!("go")).map(|i| str_of(i, "page").to_string()).unwrap_or_default();
    let what = page(&one, pid).unwrap_or_default().to_string();
    t.check("phone settings: what each helper was asked, and what it reported", one.starts_with("p:sub:") && what.contains("What it was asked") && page("p:sub:nobody", pid).is_err(), format!("{} | {} | {}", subs, one, what));
    let ids = |archived: bool| s.call("sessions", json!({"archived": archived}), 10000).ok().and_then(|v| v["list"].as_array().map(|l| l.iter().map(|x| (str_of(x, "id").to_string(), x["pinned"] == json!(true))).collect::<Vec<_>>())).unwrap_or_default();
    let last = ids(false).last().map(|x| x.0.clone()).unwrap_or_default();
    let p1 = s.call("chat_pin", json!({"sid": last}), 10000);
    let top = ids(false).first().cloned();
    let p2 = s.call("chat_pin", json!({"sid": last, "on": false}), 10000);
    let after = ids(false).first().cloned();
    let _ = s.call("chat_archive", json!({"sid": last}), 10000);
    let away = (ids(false).iter().any(|x| x.0 == last), ids(true).iter().any(|x| x.0 == last));
    let _ = s.call("chat_archive", json!({"sid": last, "on": false}), 10000);
    t.check(
        "phone chats: one is kept at the top and let go again; the archive can be looked at",
        !last.is_empty() && p1.is_ok() && top == Some((last.clone(), true)) && p2.is_ok() && after.is_some_and(|x| !x.1) && away == (false, true),
        format!("{} {:?} {:?} {:?} {:?}", last, p1, top, p2, away),
    );

    // ---------------------------------------------------------------- how much the architect hands over
    let set = [put("p:roles", pid, "handOver:much", json!("fair")), put("p:roles", pid, "handOver:own", json!("Tests go to the tester"))];
    let had = a.policy_effective(pid)["handOver"].clone();
    let back = put("p:roles", pid, "default:handOver", json!(""));
    t.check(
        "phone settings: how much the architect hands over is chosen, with a rule in the owner's words, and set back",
        set.iter().all(|r| r.is_ok()) && had == json!({"much": "fair", "own": "Tests go to the tester"}) && back.is_ok() && a.policy_effective(pid)["handOver"]["much"] == json!("most"),
        format!("{:?} {} {:?}", set, had, back),
    );
    // ---------------------------------------------------------------- who takes over what a model declines
    let me = json!({"provider": "local", "id": "fake-endpoint"});
    let set = [put("p:policies", pid, "onDecline:on", json!(true)), put("p:policies", pid, "onDecline:0", json!("local/fake-endpoint"))];
    let had = a.policy_effective(pid)["onDecline"].clone();
    let back = [put("p:policies", pid, "onDecline:0", json!("")), put("p:policies", pid, "onDecline:on", json!(false))];
    let now = a.policy_effective(pid)["onDecline"].clone();
    t.check(
        "phone settings: who takes over what a model declines is switched on, chosen and switched off from a device",
        set.iter().chain(&back).all(|r| r.is_ok()) && had == json!({"on": true, "next": [me]}) && now == json!({"on": false, "next": []}),
        format!("{:?} {} {:?} {}", set, had, back, now),
    );

    // ---------------------------------------------------------------- what is new in this version
    let shown = page("news", "").map(|p| p["items"].as_array().cloned().unwrap_or_default()).unwrap_or_default();
    let first = shown.iter().find(|i| i["k"] == json!("head")).map(|i| str_of(i, "t").to_string()).unwrap_or_default();
    // (somebody who worked with the version before sees it once; a new PC and somebody who does not want it see nothing)
    let file = a.cfg.state_dir.join("news.json");
    let at = |v: Value, used: bool| {
        let _ = if v.is_null() { std::fs::remove_file(&file) } else { write_json(&file, &v) };
        (a.news_due(used), a.news_due(used))
    };
    let due = [at(Value::Null, true), at(Value::Null, false), at(json!({"seen": "0.1.0"}), true), at(json!({"seen": crate::renew::VERSION}), true), at(json!({"seen": "0.1.0", "off": true}), true)];
    let quiet = [put("news", "", "show", json!(false)).is_ok() && a.news_is_off(), put("news", "", "show", json!(true)).is_ok() && !a.news_is_off(), put("news", "", "seen", json!("9")).is_err()];
    let _ = std::fs::remove_file(&file);
    t.check(
        "phone settings: what is new stands on its page, comes once after an update, and can be switched off from a device",
        first.starts_with(&format!("{}, ", crate::renew::VERSION)) && due[0] == (1, 0) && due[1] == (0, 0) && due[2].0 >= 2 && due[2].1 == 0 && due[3] == (0, 0) && due[4] == (0, 0) && quiet == [true; 3],
        format!("{:?} {:?} {:?}", first, due, quiet),
    );

    // ---------------------------------------------------------------- what stays at the PC
    let runnable = a.policy_effective(pid)["openRunnable"].clone();
    let no = [
        put("p:policies", pid, "openRunnable", json!(true)),
        put("p:policies", pid, "default:openRunnable", Value::Null),
        put("defaults", "", "openRunnable", json!(true)),
        put("p:", pid, "folder", json!(crate::os::says("C:\\", "/"))),
        put("p:", pid, "boundary", json!("cloud-ok")),
        put("p:", pid, "phoneShow", json!(true)),
        put("research", "", "key:brave", json!("abc")),
        put("models", "", "load:..\\x", Value::Null),
        put("updates", "", "download:nobody/nothing", Value::Null),
        put("updates", "", "install:codex", Value::Null),
        put("updates", "", "set:nonsense", json!(true)),
        put("nowhere", "", "x", json!(1)),
        page("nowhere", ""),
        page("p:", ""),
        page("p:", "no-such-project"),
    ];
    t.check(
        "phone settings: runnable files, a project's folder and boundary, showing a hidden project, keys, and what no page offers cannot be set from a device",
        no.iter().all(|r| r.is_err()) && a.policy_effective(pid)["openRunnable"] == runnable,
        no.iter().enumerate().filter(|(_, r)| r.is_ok()).map(|(i, _)| i.to_string()).collect::<Vec<_>>().join(","),
    );
    // a project that stays on this PC: no page while it is hidden, and none when it is shown
    let h1 = [page("p:", hidden), page("p:memory", hidden), put("p:", hidden, "name", json!("x"))];
    let _ = a.project_phone_set(hidden, true);
    let h2 = [page("p:", hidden), page("p:memory", hidden), page("p:records", hidden), put("p:policies", hidden, &key.0, json!(true))];
    let _ = a.project_phone_set(hidden, false);
    t.check(
        "phone settings: a project whose folder stays on the PC has no settings on a device, hidden or shown",
        h1.iter().all(|r| e(r).contains("hidden")) && h2.iter().all(|r| e(r).contains("stays on the PC")) && a.project_get(hidden).is_ok_and(|p| p["name"] == json!("Private")),
        format!("{:?} {:?}", h1, h2),
    );

    // ---------------------------------------------------------------- model mode
    // (a script of this PC's own, for Windows)
    #[cfg(windows)]
    {
    let fb = a.cfg.state_dir.parent().unwrap_or(fb);
    let _ = std::fs::write(fb.join("mode.ps1"), SWITCH);
    let had = std::fs::remove_file(fb.join("qwen-mode.on")).is_ok();
    let said = || std::fs::read_to_string(fb.join("mode-said.txt")).unwrap_or_default();
    let mode = |on: bool, seen: Value| s.call("set_do", json!({"page": "models", "key": "mode", "value": on, "seen": seen}), 25000);
    let off = page("models", "").unwrap_or_default();
    // a test session that runs is never ended
    report(fb, "secret-program", &[], 3);
    let live = mode(true, Value::Null);
    // two containers would stop: that is said first, without their names
    report(fb, "none", &["  container  secret-lab-db  [postgres:16]  Up 2 hours", "  container  secret-web  [nginx]  Up 2 hours"], 2);
    let ask = mode(true, Value::Null).unwrap_or_default();
    let first = said();
    // something else runs by the time of the yes: it is asked again
    report(fb, "none", &["  container  secret-lab-db  [postgres:16]  Up 2 hours", "  container  new-one  [nginx]  Up 1 second"], 2);
    let other = s.call("set_do", ask["again"].clone(), 25000).unwrap_or_default();
    let second = said();
    let go = s.call("set_do", other["again"].clone(), 25000).unwrap_or_default();
    let busy = item(&go["page"], "mode");
    let twice = mode(true, Value::Null);
    // (the script is a PowerShell of its own, which takes its time on a busy PC)
    let on = until(30000, || page("models", "").ok().filter(|v| v["live"] == json!(false) && item(v, "mode")["on"] == json!(true)));
    t.check(
        "model mode from a phone: a running test session is never ended; what would stop is said first, counted and not named, and asked again when it is not the same any more",
        item(&off, "mode")["on"] == json!(false) && e(&live).contains("test session") && !e(&live).contains("secret") && str_of(&ask, "ask").contains("2 containers") && !ask.to_string().contains("secret") && !first.contains("on NoServer") && str_of(&other, "ask").contains("2 containers") && !second.contains("on NoServer"),
        format!("{} | {:?} | {} | {} | {}", off, live, ask, other, second),
    );
    t.check(
        "model mode from a phone: after the yes it is switched beside everything else (the line says so meanwhile), without starting a model by itself",
        !str_of(&busy, "busy").is_empty() && go["page"]["live"] == json!(true) && twice.is_err() && on.is_some() && said().contains("on NoServer=True Confirmed=True Restore=False") && a.cfg.mode_on(),
        format!("{} | {:?} | {}", go, twice, said()),
    );
    // (a model is loaded, and Off would stop it: that is asked first too)
    let first = mode(false, Value::Null);
    let still = a.cfg.mode_on() && !said().contains("off ");
    let down = mode(false, first.as_ref().map(|v| v["again"]["seen"].clone()).unwrap_or_default());
    let gone = until(8000, || (!a.cfg.mode_on() && a.model_view()["switching"].is_null()).then_some(()));
    t.check("model mode from a phone: Off asks before it stops the loaded model; after the yes what was stopped is started", first.as_ref().is_ok_and(|v| str_of(v, "ask").contains("the model that is loaded")) && still && down.is_ok() && gone.is_some() && said().contains("off NoServer=False Confirmed=False Restore=True"), format!("{:?} {}", down, said()));
    // a switch that fails says so on the page, and nothing is taken for switched
    let _ = std::fs::write(fb.join("mode.ps1"), SWITCH.replace("'PC FREED'; exit 0", "'NOT STARTED: no'; Remove-Item \"$d\\qwen-mode.on\"; exit 2"));
    report(fb, "none", &[], 0);
    let r = mode(true, Value::Null);
    let told = until(8000, || page("models", "").ok().filter(|v| v["live"] == json!(false)));
    let warned = told.as_ref().is_some_and(|v| lines(v).iter().any(|i| i["tone"] == json!("warn")) && item(v, "mode")["on"] == json!(false));
    t.check("model mode from a phone: a switch that did not work says so", r.is_ok() && warned, format!("{:?} {:?}", r, told));
    let _ = std::fs::remove_file(fb.join("mode.ps1"));
    let none = item(&page("models", "").unwrap_or_default(), "mode").is_null() && mode(true, Value::Null).is_err();
    if had {
        let _ = std::fs::write(fb.join("qwen-mode.on"), "test");
    }
    t.check("model mode from a phone: a PC without the switch shows none", none, "");
    }
    #[cfg(unix)]
    t.check("model mode from a phone: Linux has none, and says no", item(&page("models", "").unwrap_or_default(), "mode").is_null() && s.call("set_do", json!({"page": "models", "key": "mode", "value": true, "seen": null}), 25000).is_err(), "");

    // ---------------------------------------------------------------- all of it is written down
    let log = a.phone_log_read(200);
    let logged = |op: &str, ok: bool, has: &str| log.iter().any(|x| x["op"] == json!(op) && x["ok"] == json!(ok) && x.to_string().contains(has) && str_of(x, "by") == format!("owner (phone {})", pfp));
    t.check(
        "phone settings: every change is logged with the device, and so is what was refused",
        logged("look_set", true, "Fuji") && logged("set_do", true, "Phone, renamed") && (cfg!(unix) || logged("set_do", true, "mode")) && logged("set_do", false, "openRunnable"),
        log.iter().filter(|x| str_of(x, "op").contains("set")).take(12).map(|x| x.to_string()).collect::<Vec<_>>().join("\n"),
    );
}
fn until<R>(ms: u64, f: impl Fn() -> Option<R>) -> Option<R> {
    let end = now_ms() + ms;
    loop {
        if let Some(r) = f() {
            return Some(r);
        }
        if now_ms() > end {
            return None;
        }
        std::thread::sleep(Duration::from_millis(120));
    }
}
