// `vabrik box`: a Linux PC without a screen. Vabrik runs there all the time as a service of its person (systemd), and a phone is its
// window. This program only writes the service's one file, asks systemd to start or end it, and shows what Vabrik says; whether a
// phone may be paired from here is decided over there (src/boxpc.rs).
use crate::boxunit::{UNIT, file, ours, text as unit};
use crate::{Place, once, os, safe, text};
use serde_json::{Value, json};
use std::io::{IsTerminal, Write};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

pub const HELP: &str = "\
vabrik box                   how Vabrik does on this PC when it has no screen
vabrik box on                runs Vabrik all the time, also after a restart
vabrik box off               ends that
vabrik box sign-in claude    signs in to Claude, or codex, gemini, devin, and gets its program first
vabrik box phone             shows a code to pair a phone with this PC
vabrik box phone off         no phone reaches this PC any more
vabrik box update            puts a newer Vabrik in, if there is one";

/// systemd's answer, or what it had against it
fn systemd(program: &str, words: &[&str]) -> Result<String, String> {
    let o = Command::new(program).args(words).output().map_err(|e| format!("{} could not be started: {}", program, e))?;
    let t = |b: &[u8]| String::from_utf8_lossy(b).trim().to_string();
    if o.status.success() { Ok(t(&o.stdout)) } else { Err(Some(t(&o.stderr)).filter(|e| !e.is_empty()).unwrap_or_else(|| t(&o.stdout))) }
}
fn door(p: &Place, what: &str, more: Value) -> Result<Value, String> {
    let mut v = json!({"op": "box", "do": what});
    if let (Some(a), Some(b)) = (v.as_object_mut(), more.as_object()) {
        a.extend(b.clone());
    }
    once(&crate::askname::pipe_name(&p.state), &v)
}
fn on(p: &Place) -> Result<String, String> {
    let (f, was) = file().ok_or("This account has no folder of its own.")?;
    let t = unit(&p.app)?;
    systemd("systemctl", &["--user", "show-environment"]).map_err(|e| format!("This needs systemd, and it does not answer for your account: {}\nSigned in with su or sudo? Sign in as this account itself, for example with ssh.", e))?;
    if was.is_some_and(|was| !ours(&was)) {
        return Err(format!("There is another service with this name, and it stays as it is: {}", f.display()));
    }
    // (the Vabrik that a question from a terminal started goes; one with a window stays, and says so)
    let was = door(p, "state", json!({})).is_ok();
    if !was && os::open(&crate::askname::pipe_name(&p.state)).is_ok() {
        once(&crate::askname::pipe_name(&p.state), &json!({"op": "leave"})).map_err(|_| "Vabrik's window is open. Close it first, then run this again.".to_string())?;
    }
    std::fs::create_dir_all(f.parent().unwrap_or(Path::new("/"))).and_then(|_| std::fs::write(&f, &t)).map_err(|e| format!("{} could not be written: {}", f.display(), e))?;
    systemd("systemctl", &["--user", "daemon-reload"])?;
    systemd("systemctl", &["--user", "enable", "--now", UNIT])?;
    // without this a person's services end when they sign out, and do not start before they sign in
    let stays = systemd("loginctl", &["enable-linger"]);
    let end = Instant::now() + Duration::from_secs(40);
    while door(p, "state", json!({})).is_err() {
        if Instant::now() > end {
            return Err("Vabrik was started, but does not answer yet. \"journalctl --user -u vabrik\" says why.".into());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let mut o = String::from("Vabrik now runs all the time on this PC, without a window.\n");
    if let Err(e) = stays {
        o += &format!("It ends when you sign out, because this PC did not allow more: {}\nRun this once, so that it also runs then and after a restart:  sudo loginctl enable-linger \"$USER\"\n", e);
    }
    // (the setup file says itself what comes next)
    if std::env::var_os("VABRIK_SETUP").is_some() {
        return Ok(o);
    }
    Ok(o + "\nNext: vabrik box phone   pairs your phone\n      vabrik box         shows how it does")
}
fn off() -> Result<String, String> {
    let (f, Some(t)) = file().ok_or("This account has no folder of its own.")? else { return Err("Vabrik does not run all the time here.".into()) };
    if !ours(&t) {
        return Err(format!("This service is not Vabrik's own, and it stays as it is: {}", f.display()));
    }
    systemd("systemctl", &["--user", "disable", "--now", UNIT])?;
    std::fs::remove_file(&f).map_err(|e| format!("{} could not be deleted: {}", f.display(), e))?;
    let _ = systemd("systemctl", &["--user", "daemon-reload"]);
    Ok("Vabrik no longer runs all the time. \"vabrik\" starts it when you need it.".into())
}
fn state(p: &Place) -> Result<String, String> {
    let v = door(p, "state", json!({})).map_err(|e| if file().is_some_and(|f| f.1.is_some()) { format!("Vabrik should run here all the time, but does not answer: {}\n\"journalctl --user -u vabrik\" says why.", e) } else { "Vabrik does not run all the time on this PC. \"vabrik box on\" does that.".into() })?;
    let mut o = format!("Vabrik {} runs on {}, without a window.\n", text(&v, "version"), text(&v, "name"));
    o += &match (v["addr"].as_str(), v["wants"] == json!(true)) {
        (Some(a), _) => format!("Phones reach it at {}.\n", a),
        (None, true) => format!("Phones do not reach it now: {}\n", v["why"].as_str().unwrap_or("it has no address yet")),
        _ => "No phone can reach it yet. \"vabrik box phone\" pairs one.\n".into(),
    };
    if v["relay"] == json!("up") {
        o += "Phones also reach it over your relay.\n";
    }
    for f in v["phones"].as_array().into_iter().flatten() {
        o += &format!("Paired: {}{}\n", text(f, "name"), if f["here"] == json!(true) { ", connected now" } else { "" });
    }
    let l = once(&crate::askname::pipe_name(&p.state), &json!({"op": "models"}))?;
    let ready = l["models"].as_array().map_or(0, |l| l.iter().filter(|m| m["ready"] == json!(true)).count());
    o += &if ready > 0 { format!("{} can answer. \"vabrik models\" lists them.\n", if ready == 1 { "One model".into() } else { format!("{} models", ready) }) } else { "No model can answer yet. \"vabrik models\" shows what each of them needs.\n".into() };
    let n = &v["renew"];
    if let Some(new) = n["new"]["version"].as_str() {
        o += &match n["bad"]["why"].as_str() {
            Some(w) => format!("Vabrik {} did not go in: {}\n", new, w),
            None => format!("Vabrik {} is there. It goes in by itself when nothing is at work, or now with \"vabrik box update\".\n", new),
        };
    } else if let Some(e) = n["error"].as_str() {
        o += &format!("The last look for a newer Vabrik failed: {}\n", e);
    }
    if let Some(j) = v["job"]["what"].as_str() {
        o += &format!("At work: {}\n", j);
    }
    Ok(o)
}
/// signing in to a maker: their own program does it, right here in the terminal. Nothing of it goes through Vabrik
fn sign_in(p: &Place, who: &str) -> Result<String, String> {
    let ask = || door(p, "signin", json!({"prov": who}));
    let mut v = ask()?;
    let name = safe(&text(&v, "name"));
    if v["here"] != json!(true) {
        if let Some(page) = v["page"].as_str() {
            return Err(format!("{}'s program is not on this PC. Its maker's page says how to get it: {}\nThen run this again.", name, page));
        }
        print!("{}'s program is not on this PC yet. {} Get it now? [Y/n] ", name, text(&v, "source"));
        let _ = std::io::stdout().flush();
        let mut l = String::new();
        if std::io::stdin().read_line(&mut l).unwrap_or(0) == 0 || !matches!(l.trim().to_lowercase().as_str(), "" | "y" | "yes") {
            return Err("Nothing was changed.".into());
        }
        door(p, "get", json!({"prov": who}))?;
        let mut was = String::new();
        loop {
            std::thread::sleep(Duration::from_millis(400));
            let s = door(p, "state", json!({}))?;
            if s["job"].is_null() {
                println!();
                v = ask()?;
                if v["here"] != json!(true) {
                    return Err(s["error"].as_str().map(safe).unwrap_or_else(|| "It did not arrive, and nothing says why.".into()));
                }
                break;
            }
            let now = format!("{}{}", safe(&Some(text(&s["job"], "text")).filter(|t| !t.is_empty()).unwrap_or_else(|| text(&s["job"], "what"))).lines().next().unwrap_or("").chars().take(90).collect::<String>(), s["job"]["pct"].as_f64().map(|p| format!(" {:.0}%", p)).unwrap_or_default());
            if now != was {
                print!("\r\x1b[K{}", now);
                let _ = std::io::stdout().flush();
                was = now;
            }
        }
    }
    if v["signed"] == json!(true) {
        return Ok(format!("{} is signed in here already.", name));
    }
    let file = text(&v, "file");
    println!("{}'s own program signs you in now. Vabrik sees nothing of it.\n", name);
    Command::new(&file).args(text(&v, "words").split_whitespace()).status().map_err(|e| format!("{} could not be started: {}", file, e))?;
    println!();
    if door(p, "signed", json!({"prov": who}))?["signed"] == json!(true) { Ok(format!("{} is signed in. Its models are ready for this PC and your phone.", name)) } else { Err(format!("{} is not signed in yet. Run this again when you are ready.", name)) }
}
/// a newer Vabrik, now. (It is the same way as by itself: the signed file exchanges the program, and one that does not start is taken back)
fn update(p: &Place) -> Result<String, String> {
    println!("Looking for a newer Vabrik...");
    let v = door(p, "update", json!({}))?;
    let Some(to) = v["to"].as_str() else { return Ok(format!("Vabrik {} is the newest there is.", text(&v, "version"))) };
    println!("Vabrik {} goes in. This takes a minute or two.", to);
    let end = Instant::now() + Duration::from_secs(300);
    std::thread::sleep(Duration::from_secs(4));
    while Instant::now() < end {
        // (the new one is tried first and ends once more before the service starts it for good)
        if let Ok(s) = door(p, "state", json!({})) {
            if text(&s, "version") == to && s["trial"] != json!(true) {
                return Ok(format!("Vabrik {} runs now.", to));
            }
            if s["trial"] != json!(true) {
                return Err(format!("It stays at Vabrik {}. {}", text(&s, "version"), s["renew"]["bad"]["why"].as_str().or(s["renew"]["error"].as_str()).unwrap_or("Nothing says why.")));
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("Vabrik does not answer yet. \"journalctl --user -u vabrik\" says why.".into())
}
/// a firewall that is on, as far as an ordinary person can see it: what opens Vabrik's one port. `ufw`: its settings; `other`: firewalld runs
fn wall(ufw: &str, other: bool, addr: &str) -> Option<String> {
    let port: u16 = addr.rsplit(':').next()?.parse().ok()?;
    let on = ufw.lines().any(|l| l.trim().replace(' ', "").eq_ignore_ascii_case("enabled=yes"));
    let run = if on { format!("sudo ufw allow {}/tcp", port) } else if other { format!("sudo firewall-cmd --permanent --add-port={0}/tcp && sudo firewall-cmd --reload", port) } else { return None };
    Some(format!("\nThis PC's firewall is on. If your phone does not get through, open Vabrik's port once:  {}", run))
}
/// the code on the screen until a phone has used it, its time is over, or Ctrl+C
fn phone(p: &Place, addr: &str) -> Result<String, String> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err("A phone is paired by a person at a terminal, not by a program.".into());
    }
    // (before there is a code: Ctrl+C takes it back from its first moment on)
    *crate::BACK.lock().unwrap_or_else(|e| e.into_inner()) = Some(crate::askname::pipe_name(&p.state));
    os::on_break(crate::stop);
    let v = door(p, "phone", json!({"addr": addr}))?;
    let until = v["until"].as_u64().unwrap_or(0);
    let had = v["phones"].as_u64().unwrap_or(0);
    println!("In Vabrik on your phone, choose \"Pair with a PC\" and type in:\n\n   Address  {}\n   Code     {}\n\nThe code works once, for 5 minutes. Ctrl+C takes it back.", safe(&text(&v, "addr")), safe(&text(&v, "code")));
    let fire = systemd("systemctl", &["is-active", "firewalld"]).is_ok();
    if let Some(w) = wall(&std::fs::read_to_string("/etc/ufw/ufw.conf").unwrap_or_default(), fire, &text(&v, "addr")) {
        println!("{}", w);
    }
    let _ = std::io::stdout().flush();
    loop {
        std::thread::sleep(Duration::from_millis(700));
        let s = door(p, "state", json!({}))?;
        let l = s["phones"].as_array().cloned().unwrap_or_default();
        if l.len() as u64 > had {
            return Ok(format!("\n{} is paired with this PC.", l.last().map(|f| text(f, "name")).unwrap_or_default()));
        }
        if s["code"] != json!(true) {
            let late = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64) >= until;
            return Err(if late { "\nThe time is over. \"vabrik box phone\" shows a new code.".into() } else { "\nThe code is gone: it was typed wrong three times, or taken back. \"vabrik box phone\" shows a new one.".into() });
        }
    }
}

pub fn run(p: &Place, words: &[String]) -> i32 {
    if !cfg!(unix) {
        eprintln!("\"vabrik box\" is for a Linux PC without a screen. Here Vabrik has its window: vabrik open");
        return 1;
    }
    let w: Vec<&str> = words.iter().map(String::as_str).collect();
    let r = match w[..] {
        [] => state(p),
        ["on"] => on(p),
        ["off"] => off(),
        ["phone"] => phone(p, ""),
        ["phone", "off"] => door(p, "quiet", json!({})).map(|_| "No phone reaches this PC any more. The paired ones stay paired; \"vabrik box phone\" lets them in again.".into()),
        ["phone", a] => phone(p, a),
        ["update"] => update(p),
        ["sign-in" | "signin" | "login", who] => sign_in(p, who),
        _ => Err(format!("That is not known here.\n\n{}", HELP)),
    };
    match r {
        Ok(t) => {
            println!("{}", safe(t.trim_end()));
            0
        }
        Err(e) => {
            eprintln!("{}", safe(&e));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_firewall_is_named_only_when_it_is_on() {
        let on = "# /etc/ufw/ufw.conf\n# Set to yes to start on boot.\nENABLED=yes\nLOGLEVEL=low\n";
        assert!(wall(on, false, "192.168.0.7:47610").unwrap().ends_with("sudo ufw allow 47610/tcp"));
        assert!(wall(&on.replace("=yes", "=no"), false, "192.168.0.7:47610").is_none() && wall("", false, "192.168.0.7:47610").is_none());
        assert!(wall("", true, "192.168.0.7:47610").unwrap().contains("--add-port=47610/tcp"));
        // nothing but a number gets into a line that somebody runs as root
        assert!(wall(on, true, "x:1; rm -rf /").is_none() && wall(on, true, "").is_none());
    }
}
