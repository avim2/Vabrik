// Model mode: a PC whose graphics card is shared with other work (Linux, containers, emulators) has a script in the main folder,
// qwen-mode.ps1, that makes room for the local models and gives the room back. This is its button, in the window and on the owner's phone.
//
// What the script would stop is asked first ("check", which changes nothing) and said to the owner; it is stopped only when they pressed
// again, and only as long as it is still what they were shown (`seen`). A test session in its harness is never ended from here: the script
// refuses, and so does this. A PC without the script has no such switch: there models may always run (util.rs `mode_on`).
use crate::core::Shared;
use crate::egress::sha256_hex;
use crate::util::*;
use serde_json::{json, Value};
use std::process::{Command, Stdio};
use std::sync::Arc;

/// what the script says is running
#[derive(Default, Debug, PartialEq, Clone)]
pub struct Room {
    /// test sessions in their harness: never ended from here
    live: Vec<String>,
    containers: Vec<String>,
    vms: usize,
    busy: usize,
    linux: bool,
    emulators: usize,
}
impl Room {
    /// the report of "check" (its lines are written by qwen-mode.ps1 `Show-Activity`)
    fn read(t: &str) -> Option<Room> {
        let mut r = Room::default();
        let names = |s: &str| -> Vec<String> { s.split(',').map(str::trim).filter(|x| !x.is_empty() && *x != "none").map(String::from).collect() };
        let mut whole = false;
        for l in t.lines().map(str::trim) {
            if let Some(x) = l.strip_prefix("Live harness sessions:") {
                r.live = names(x);
            } else if let Some(x) = l.strip_prefix("Emulators running:") {
                r.emulators = names(x).len();
            } else if let Some(x) = l.strip_prefix("WSL running:") {
                r.linux = x.trim().starts_with("True");
            } else if let Some(x) = l.strip_prefix("container ") {
                r.containers.extend(x.split_whitespace().next().map(String::from));
            } else if l.starts_with("VM ") {
                r.vms += 1;
            } else if l.starts_with("busy ") {
                r.busy += 1;
            } else if l.starts_with("RESULT:") {
                whole = true;
            }
        }
        r.containers.sort();
        // (a report that broke off says nothing about what is running)
        whole.then_some(r)
    }
    /// what stops, for the owner to read. A phone hears how many, never their names: those can be a confidential folder's
    fn words(&self, names: bool) -> Vec<String> {
        let n = |n: usize, one: &str| if n == 1 { format!("1 {}", one) } else { format!("{} {}s", n, one) };
        let mut l = vec![];
        if !self.containers.is_empty() {
            l.push(if names { format!("{}: {}", n(self.containers.len(), "container"), self.containers.join(", ")) } else { n(self.containers.len(), "container") });
        }
        if self.vms > 0 {
            l.push(n(self.vms, "virtual machine"));
        }
        if self.busy > 0 {
            l.push(format!("{} at work in Linux", n(self.busy, "program")));
        }
        if self.emulators > 0 {
            l.push(n(self.emulators, "phone emulator"));
        }
        l
    }
    /// what the owner said yes to: another container, or another kind of thing, asks again
    fn mark(&self) -> String {
        sha256_hex(format!("{:?}|{}|{}|{}", self.containers, self.vms, self.busy > 0, self.emulators).as_bytes())[..16].to_string()
    }
}

/// the switch's own script with these words: its number at the end, and what it said
pub(crate) fn run(cfg: &Config, args: &[&str], ms: u64) -> Result<(i32, String), String> {
    let script = cfg.mode_script().ok_or("This PC has no model mode: its models may always run.")?;
    let mut child = hidden(Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script).args(args))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The switch could not be asked: {}", e))?;
    let (pid, mut out) = (child.id(), child.stdout.take());
    let read = std::thread::spawn(move || {
        let mut s = vec![];
        if let Some(o) = out.as_mut() {
            let _ = std::io::Read::read_to_end(o, &mut s);
        }
        String::from_utf8_lossy(&s).into_owned()
    });
    let t = std::time::Instant::now();
    loop {
        if let Ok(Some(s)) = child.try_wait() {
            return Ok((s.code().unwrap_or(-1), read.join().unwrap_or_default()));
        }
        if t.elapsed().as_millis() as u64 > ms {
            kill_tree(pid);
            return Err("The switch gave no answer in time.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

impl Shared {
    /// is there a switch on this PC?
    pub fn mode_has(&self) -> bool {
        self.cfg.mode_script().is_some()
    }
    fn mode_run(&self, args: &[&str], ms: u64) -> Result<(i32, String), String> {
        run(&self.cfg, args, ms)
    }
    /// may this PC be restarted into max mode (maxmode.rs)? Not while a test session runs in its harness
    pub(crate) fn mode_quiet(&self) -> Result<(), String> {
        let (code, t) = self.mode_run(&["check"], 90_000)?;
        let r = Room::read(&t).ok_or("What is running on the PC could not be read, so nothing was switched.")?;
        if code == 3 || !r.live.is_empty() {
            return Err(format!("A test session is running on the PC ({}). It has to be ended there first.", r.live.join(", ")));
        }
        Ok(())
    }
    /// what a restart would stop beside the programs with a window
    pub(crate) fn mode_stops(&self) -> Vec<String> {
        if !self.mode_has() {
            return vec![];
        }
        self.mode_run(&["check"], 90_000).ok().and_then(|(_, t)| Room::read(&t)).map(|r| r.words(true)).unwrap_or_default()
    }
    /// the switch pressed for max mode, which showed its owner already what stops
    pub(crate) fn mode_flag(&self, on: bool) -> Result<(), String> {
        self.mode_run(if on { &["on", "-NoServer", "-UserConfirmed"] } else { &["off"] }, 240_000)?;
        self.emit_model();
        Ok(())
    }
    /// the owner pressed the switch. `seen`: the mark of what they were shown and said yes to. Gives {"ask": [...], "seen"} when something
    /// would be stopped that they have not been shown, or {"going": true}; how it went is in the model's state ("switching", "switchError")
    pub fn mode_set(self: &Arc<Self>, on: bool, seen: Option<&str>, names: bool) -> Result<Value, String> {
        if !self.mode_has() {
            return Err("This PC has no model mode: its models may always run.".into());
        }
        if self.cfg.mode_on() == on {
            return Ok(json!({"going": false}));
        }
        if self.lock().model.switching.is_some() {
            return Err("Model mode is being switched already.".into());
        }
        let ask = |words: Vec<String>, mark: String| Ok(json!({"ask": words, "seen": mark}));
        if on {
            let (code, t) = self.mode_run(&["check"], if names { 90_000 } else { 25_000 })?;
            let r = Room::read(&t).ok_or("What is running on the PC could not be read, so nothing was switched.")?;
            if code == 3 || !r.live.is_empty() {
                let who = if names { format!(" ({})", r.live.join(", ")) } else { String::new() };
                return Err(format!("A test session is running on the PC{}. It has to be ended there first.", who));
            }
            let stops = r.words(names);
            if (!stops.is_empty() || code != 0) && seen != Some(r.mark().as_str()) {
                return ask(stops, r.mark());
            }
        } else {
            let own = self.lock().model.pid;
            let mut l = vec![];
            if self.lock().running() {
                l.push("the model that is loaded".to_string());
            }
            // (the script ends every model server on this PC)
            if self.foreign_servers(own) > 0 {
                l.push("another program's model server".into());
            }
            let mark = sha256_hex(l.join("|").as_bytes())[..16].to_string();
            if !l.is_empty() && seen != Some(mark.as_str()) {
                return ask(l, mark);
            }
        }
        {
            let mut c = self.lock();
            if c.model.switching.is_some() {
                return Err("Model mode is being switched already.".into());
            }
            c.model.switching = Some(on);
            c.model.switch_error.clear();
        }
        self.emit_model();
        let me = self.clone();
        std::thread::spawn(move || {
            let r = if on {
                me.mode_run(&["on", "-NoServer", "-UserConfirmed"], 240_000)
            } else {
                me.stop_model();
                let t = std::time::Instant::now();
                while me.lock().running() && t.elapsed().as_secs() < 20 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                me.mode_run(&["off", "-Restore"], 180_000)
            };
            let bad = match r {
                Err(e) => e,
                Ok(_) if me.cfg.mode_on() == on => String::new(),
                Ok((_, t)) => t.lines().map(str::trim).find(|l| l.starts_with("NOT STARTED")).map(|_| "Something new was running on the PC, so nothing was switched. Try again.".to_string()).unwrap_or_else(|| "The PC did not switch.".into()),
            };
            {
                let mut c = me.lock();
                c.model.switching = None;
                c.model.switch_error = bad;
            }
            me.refresh_guard();
            me.emit_model();
        });
        Ok(json!({"going": true}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const REPORT: &str = "Memory commit: 41 of 96 GB.  Model server running: False.  Qwen mode flag: False\r\nLive harness sessions: none\r\nEmulators running:     emulator-5554\r\nWSL running:           True  (load 0.31)\r\n  container  shop-db  [postgres:16]  Up 3 hours\r\n  container  apple  [x]  Up 2 days\r\n  VM         pid 311  qemu-system\r\n  busy       pid 9  81% cpu  cargo fuzz\r\nRESULT: switching on would interrupt 4 item(s) above. Ask the user before using -UserConfirmed.\r\n";

    #[test]
    fn what_would_stop_is_read_from_the_report_and_a_phone_hears_no_names() {
        let r = Room::read(REPORT).unwrap();
        assert_eq!(r, Room { live: vec![], containers: vec!["apple".into(), "shop-db".into()], vms: 1, busy: 1, linux: true, emulators: 1 });
        assert_eq!(r.words(true)[0], "2 containers: apple, shop-db");
        assert_eq!(r.words(false), ["2 containers", "1 virtual machine", "1 program at work in Linux", "1 phone emulator"]);
        // what they said yes to holds while nothing new runs: how long something is up, or how busy it is, is nothing new
        assert_eq!(r.mark(), Room::read(&REPORT.replace("3 hours", "4 hours").replace("81%", "12%")).unwrap().mark());
        assert_ne!(r.mark(), Room::read(&REPORT.replace("apple", "pear")).unwrap().mark());
        assert_eq!(Room::read(&REPORT.replace("sessions: none", "sessions: one, two")).unwrap().live, ["one", "two"]);
        // a report that broke off is none
        assert_eq!(Room::read(&REPORT[..200]), None);
    }
}
