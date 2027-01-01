// Vabrik's own new versions (renew.rs), from a stand-in for the release page with a key of its own: the right one is fetched and kept, and nothing else is
use super::T;
use super::chats_t::desk_env;
use crate::core::{Backend, Shared};
use crate::renew::{FILE, LIST, TestKey, VERSION};
use crate::util::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// an answer of the stand-in: (status, more head lines, body, how many bytes of it are really sent)
type Page = (u16, String, Vec<u8>, usize);
#[derive(Default)]
struct Site {
    pages: Mutex<HashMap<String, Page>>,
    asked: Mutex<Vec<String>>,
}
impl Site {
    fn put(&self, path: &str, body: &[u8]) {
        self.pages.lock().unwrap().insert(path.into(), (200, String::new(), body.to_vec(), body.len()));
    }
    fn sends(&self, path: &str, to: &str) {
        self.pages.lock().unwrap().insert(path.into(), (302, format!("Location: {}\r\n", to), vec![], 0));
    }
    fn paths(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().unwrap()).iter().map(|a| a.split(' ').nth(1).unwrap_or("").to_string()).collect()
    }
}
fn site() -> Option<(u16, Arc<Site>)> {
    let l = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let (port, s) = (l.local_addr().ok()?.port(), Arc::new(Site::default()));
    let mine = s.clone();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (mut c, s) = (c, mine.clone());
            std::thread::spawn(move || {
                let (mut head, mut b) = (vec![], [0u8; 1024]);
                while !head.windows(4).any(|w| w == b"\r\n\r\n") {
                    match c.read(&mut b) {
                        Ok(n) if n > 0 => head.extend_from_slice(&b[..n]),
                        _ => return,
                    }
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let path = head.split(' ').nth(1).unwrap_or("").to_string();
                s.asked.lock().unwrap().push(head);
                let (st, more, body, send) = s.pages.lock().unwrap().get(&path).cloned().unwrap_or((404, String::new(), vec![], 0));
                let _ = write!(c, "HTTP/1.1 {} X\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n", st, more, body.len());
                let _ = c.write_all(&body[..send]);
            });
        }
    });
    Some((port, s))
}
/// a file that looks like an update to install.rs (the exchange itself has its own tests there)
fn update(what: &str) -> Vec<u8> {
    let z = what.repeat(3000).into_bytes();
    let mut o = b"MZ the program itself".to_vec();
    o.extend(&z);
    o.extend(Sha256::digest(&z));
    o.extend((z.len() as u64).to_le_bytes());
    o.extend(1000u64.to_le_bytes());
    o.extend(b"ODUPDAT1");
    o
}
fn list(v: &str, f: &[u8]) -> Value {
    let sum: String = Sha256::digest(f).iter().map(|b| format!("{:02x}", b)).collect();
    json!({"program": "Vabrik", "version": v, "date": "2026-12-28", "says": ["Updates by themselves"], "update": {"bytes": f.len(), "sha256": sum}})
}

pub fn renew_e2e(t: &mut T, llm: &Path, base: &Path) {
    let root = base.join("renew");
    let _ = std::fs::create_dir_all(&root);
    let over = desk_env(&root, llm, &[]);
    let mut cfg = Config::load(&|k| over.get(k).cloned());
    cfg.llm_root = root.clone();
    let (dir, set) = (cfg.state_dir.join("renew"), cfg.state_dir.join("updates").join("settings.json"));
    let _ = std::fs::create_dir_all(&cfg.state_dir);
    if !t.check("a test's Vabrik is one", cfg.test_mode, "") {
        return;
    }
    let (be, _rx): (Backend, _) = Shared::new(cfg);
    let (Some(k), Some(other), Some((port, s))) = (TestKey::made(), TestKey::made(), site()) else {
        t.check("new versions: a key and a stand-in for the release page", false, "");
        return;
    };
    let at = format!("http://127.0.0.1:{}/r", port);
    be.renew_for_a_test(&at, &k.1);
    let (new, latest) = ("901.2.3", &*format!("/r/latest/download/{}", LIST));
    let good = update("new ");
    let file = format!("/r/download/v{}/{}", new, FILE);
    let have = || std::fs::read(dir.join(FILE)).ok();
    let left = || std::fs::read_dir(&dir).map(|d| d.flatten().map(|f| f.file_name().to_string_lossy().into_owned()).filter(|n| n != "state.json").collect::<Vec<_>>()).unwrap_or_default();
    let installed = |on: bool| if on { std::fs::write(root.join("installed.json"), r#"{"program":"Vabrik","done":true}"#) } else { std::fs::remove_file(root.join("installed.json")) };

    // nothing on the page yet
    let _ = installed(true);
    let v = be.renew_look(false).unwrap_or_default();
    t.check("new versions: no release yet is no fault", v["error"].is_null() && v["new"].is_null() && v["looked"].is_u64() && v["version"] == json!(VERSION), &v.to_string());
    let head = s.asked.lock().unwrap().first().cloned().unwrap_or_default();
    let says: Vec<String> = head.lines().skip(1).filter_map(|l| l.split_once(':')).map(|(k, _)| k.to_lowercase()).collect();
    t.check("new versions: the question holds nothing about this PC", head.contains("User-Agent: Vabrik\r\n") && says.iter().all(|h| ["host", "user-agent", "accept", "connection", "accept-encoding"].contains(&h.as_str())), &head);
    s.paths();

    // the newest release, by way of another place as on GitHub
    s.sends(latest, &format!("{}/files/list?sig=a%2Bb&x=1", at));
    s.put("/r/files/list?sig=a%2Bb&x=1", &k.list(&list(new, &good)));
    s.sends(&file, "/r/files/update");
    s.put("/r/files/update", &good);
    let v = be.renew_look(false).unwrap_or_default();
    t.check("new versions: a newer one is fetched by itself and ready", v["ready"] == json!(true) && v["new"]["version"] == json!(new) && v["new"]["says"][0] == json!("Updates by themselves") && have().as_ref() == Some(&good), &format!("{} {:?}", v, left()));
    let n = s.paths().len();
    let v = be.renew_look(false).unwrap_or_default();
    let again = s.paths();
    t.check("new versions: what is there is not fetched twice", n == 4 && again.len() == 2 && v["ready"] == json!(true), &format!("{} {:?}", n, again));

    // changed on this PC after it was fetched: the button does not start it
    let mut bent = good.clone();
    bent[50] ^= 1;
    let _ = std::fs::write(dir.join(FILE), &bent);
    let r = be.renew_now();
    t.check("new versions: a file that was changed afterwards is not started", r.as_ref().is_err_and(|e| e.contains("not whole")), &format!("{:?}", r));

    // what must not be taken: each from an empty folder
    let bad = |t: &mut T, name: &str, page: &[u8], f: &[u8], sent: usize, word: &str| {
        let _ = std::fs::remove_dir_all(&dir);
        s.put(latest, page);
        s.pages.lock().unwrap().insert(file.clone(), (200, String::new(), f.to_vec(), sent));
        let r = be.renew_look(false);
        let v = be.renew_view();
        t.check(&format!("new versions: {}", name), r.as_ref().is_err_and(|e| e.contains(word)) && v["ready"].is_null() && v["error"].is_string() && have().is_none() && !dir.join("part").exists(), &format!("{:?} {} {:?}", r, v, left()));
    };
    let right = k.list(&list(new, &good));
    bad(t, "a file with one changed letter is thrown away", &right, &bent, bent.len(), "not the one that was signed");
    bad(t, "a file that breaks off is thrown away", &right, &good, good.len() / 2, "");
    let longer = [&good[..], b"and more"].concat();
    bad(t, "a file with more than was signed is thrown away", &right, &longer, longer.len(), "not the one that was signed");
    let text = b"signed, but no update file".to_vec();
    bad(t, "a signed file that is no update is thrown away", &k.list(&list(new, &text)), &text, text.len(), "not one that renews");
    s.paths();
    bad(t, "a list signed by somebody else is not read", &other.list(&list(new, &good)), &good, good.len(), "not signed");
    bad(t, "a list with another version written in is not read", String::from_utf8_lossy(&right).replace(new, "902.0.0").as_bytes(), &good, good.len(), "not signed");
    bad(t, "a list without a signature is not read", list(new, &good).to_string().as_bytes(), &good, good.len(), "not signed");
    let p = s.paths();
    t.check("new versions: without the right signature no file is even asked for", p.len() == 3 && p.iter().all(|p| p == latest), &format!("{:?}", p));
    for (name, to) in [("another site", "https://example.com/x"), ("another place on this PC", "http://127.0.0.1:9/r/x"), ("a file", "file:///C:/Windows/win.ini")] {
        s.sends(latest, to);
        let r = be.renew_look(false);
        t.check(&format!("new versions: sent on to {}, it does not go there", name), r.as_ref().is_err_and(|e| e.contains("another site")), &format!("{:?}", r));
    }

    // an older one, or the same: nothing to do, and what lay there goes
    s.put(latest, &right);
    s.put(&file, &good);
    let first = be.renew_look(false).unwrap_or_default();
    for old in ["0.0.1", VERSION] {
        s.put(latest, &k.list(&list(old, &good)));
        let v = be.renew_look(true).unwrap_or_default();
        t.check(&format!("new versions: {} is not offered", if old == VERSION { "the same version" } else { "an older version" }), first["ready"] == json!(true) && v["new"].is_null() && v["ready"].is_null() && left().is_empty(), &format!("{} {:?}", v, left()));
    }

    // one that was taken back is not fetched again by itself, only when the owner says so
    s.put(latest, &right);
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("failed.json"), json!({"version": new, "why": "It ended before its window opened.", "own": true, "at": now_ms()}).to_string());
    be.renew_begin();
    let v = be.renew_look(false).unwrap_or_default();
    t.check("new versions: one that did not start here is not tried again by itself", v["bad"]["version"] == json!(new) && v["ready"].is_null() && have().is_none() && v["new"]["version"] == json!(new), &v.to_string());
    let v = be.renew_look(true).unwrap_or_default();
    t.check("new versions: with the owner's button it is", v["bad"].is_null() && v["ready"] == json!(true) && have().is_some(), &v.to_string());

    // a full disk, say, is no fault of that version: it stays ready, and the reason is shown
    let _ = std::fs::write(dir.join("failed.json"), json!({"version": new, "why": "The disk is full.", "own": false, "at": now_ms()}).to_string());
    let mut was = crate::util::read_json(&dir.join("state.json")).unwrap_or_default();
    was["tried"] = json!(new);
    let _ = std::fs::write(dir.join("state.json"), was.to_string());
    be.renew_begin();
    let v = be.renew_view();
    t.check("new versions: and goes in at the next start, as the page says", v["tried"].is_null() && be.renew_ready(), &v.to_string());
    t.check("new versions: what may pass does not count against a version", v["bad"].is_null() && v["ready"] == json!(true) && v["error"] == json!("The disk is full.") && !dir.join("failed.json").exists(), &v.to_string());
    // a setup by hand was quicker than what lies ready
    let _ = std::fs::write(dir.join(LIST), k.list(&list(VERSION, &good)));
    let r = be.renew_now();
    t.check("new versions: what lies ready never goes over the same version or a newer one", r.as_ref().is_err_and(|e| e.contains("not newer")) && be.renew_view()["ready"].is_null(), &format!("{:?}", r));
    let _ = std::fs::write(dir.join("state.json"), json!({"new": {"version": VERSION, "says": []}, "ready": true}).to_string());
    be.renew_begin();
    let v = be.renew_view();
    t.check("new versions: and it is not offered any more", v["new"].is_null() && v["ready"].is_null(), &v.to_string());

    // the owner's switch, and a copy that the setup file did not make
    let _ = (std::fs::remove_dir_all(&dir), std::fs::create_dir_all(set.parent().unwrap()), std::fs::write(&set, r#"{"autoOwn":false}"#));
    let v = be.renew_look(false).unwrap_or_default();
    t.check("new versions: switched off, one is only named", v["new"]["version"] == json!(new) && v["ready"].is_null() && have().is_none(), &v.to_string());
    let _ = (std::fs::remove_file(&set), installed(false));
    let v = be.renew_look(true).unwrap_or_default();
    t.check("new versions: a copy that somebody built is left alone", v["installed"] == json!(false) && v["ready"].is_null() && have().is_none(), &v.to_string());

    // once a day by itself
    let _ = (installed(true), std::fs::remove_dir_all(&dir), s.paths());
    std::thread::sleep(std::time::Duration::from_millis(20));
    be.renew_due_for_a_test();
    be.renew_tick();
    let came = super::wait_until(8000, || be.renew_view()["ready"] == json!(true) && be.renew_view()["busy"] == json!(false));
    let n = s.paths().len();
    be.renew_due_for_a_test();
    be.renew_tick();
    std::thread::sleep(std::time::Duration::from_millis(300));
    t.check("new versions: it looks by itself, and then not again for a day", came && n == 2 && s.paths().is_empty(), &format!("{} {} {}", came, n, be.renew_view()));
    let _ = (std::fs::write(&set, r#"{"check":false}"#), std::fs::remove_dir_all(&dir));
    be.renew_due_for_a_test();
    be.renew_tick();
    std::thread::sleep(std::time::Duration::from_millis(300));
    t.check("new versions: with everything by itself switched off it does not look", s.paths().is_empty(), "");
    be.shutdown();
}
