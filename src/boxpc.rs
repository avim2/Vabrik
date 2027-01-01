// A PC without a screen (Linux): there Vabrik runs all the time as a service of its person (`--serve --stay`), and a phone is its
// window. What only the window does elsewhere, letting a phone find this PC and showing a code for it, a person does there in a
// terminal (`vabrik box`). It is the one way to a code besides the window, so all of this must hold: this Vabrik was started to stay,
// no program that Vabrik runs asks (ask.rs, outside), and whoever asks sits at a terminal.
use crate::core::Shared;
use crate::nodes::{CodeFor, DEFAULT_PORT};
use crate::util::{now_ms, str_of};
use serde_json::{Value, json};
use std::net::Ipv4Addr;
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;

const MAKERS: [(&str, &str); 4] = [("claude", "Claude"), ("codex", "Codex"), ("gemini", "Gemini"), ("devin", "Devin")];
/// an address of a home or an office (or of a private net between one's own PCs), none that the whole internet reaches
pub(crate) fn at_home(a: &str) -> bool {
    a.parse::<Ipv4Addr>().is_ok_and(|a| a.is_private() || a.is_link_local() || (a.octets()[0] == 100 && a.octets()[1] & 0xc0 == 64))
}
/// the address a phone will find this PC under: the one asked for, the one it listens on, or the only one there is
fn pick(want: &str, now: Option<&str>, all: &[String]) -> Result<String, String> {
    if !want.is_empty() {
        return Ok(want.into());
    }
    if let Some(a) = now {
        return Ok(a.into());
    }
    let home: Vec<&String> = all.iter().filter(|a| at_home(a)).collect();
    let say = |l: &[&String]| l.iter().map(|a| format!("vabrik box phone {}", a)).collect::<Vec<_>>().join("\n");
    match (&home[..], all.is_empty()) {
        ([one], _) => Ok(one.to_string()),
        ([], true) => Err("This PC is in no network yet.".into()),
        // (a rented server: whoever wants that says it)
        ([], false) => Err(format!("This PC only has an address that the whole internet can reach. If you want your phone to connect there, say so:\n{}", say(&all.iter().collect::<Vec<_>>()))),
        (l, _) => Err(format!("This PC has more than one address. Choose the one of the network your phone is in:\n{}", say(l))),
    }
}

impl Shared {
    /// `pid`: the program that asks
    pub(crate) fn box_do(self: &Arc<Self>, req: &Value, pid: u32) -> Result<Value, String> {
        if !self.asks.stay.load(SeqCst) {
            return Err("This Vabrik was not started to stay without a window. \"vabrik box on\" does that, on a Linux PC. Everywhere else phones are paired in Vabrik's window, under Settings, Phone and PCs.".into());
        }
        let what = str_of(req, "do");
        if what == "state" {
            return Ok(self.box_state());
        }
        if !crate::os::at_terminal(pid) {
            return Err(match what {
                "update" => "Only a person at a terminal can do this, not a program. Over ssh that needs -t: ssh -t <this PC> vabrik box update",
                "signin" | "get" | "signed" => "Only a person at a terminal can sign in, not a program. Over ssh that needs -t.",
                _ => "Phones are paired by a person at a terminal, not by a program.",
            }.into());
        }
        match what {
            "phone" => {
                let now = self.nodes_view()["listen"].clone();
                let on = now["on"] == json!(true) && !str_of(&now, "addr").starts_with("127.");
                let port = now["port"].as_u64().unwrap_or(DEFAULT_PORT as u64) as u16;
                let to = pick(str_of(req, "addr"), on.then(|| str_of(&now, "bind")), &crate::os::addrs())?;
                if !on || to != str_of(&now, "bind") {
                    self.node_listen(&to, port)?;
                }
                let v = self.node_code_new(CodeFor::Control);
                Ok(json!({"addr": v["listen"]["addr"], "code": v["code"]["code"], "until": v["code"]["until"], "name": v["me"]["name"], "phones": v["phones"].as_array().map_or(0, |l| l.len())}))
            }
            // (Ctrl+C while the code shows, or its time is over)
            "hide" => {
                self.node_code_cancel();
                Ok(json!({}))
            }
            "quiet" => {
                self.node_code_cancel();
                self.node_unlisten();
                Ok(json!({}))
            }
            // the maker's own program signs in, in that person's own terminal: here it is only named, and got first where it is missing
            "signin" | "get" | "signed" => self.box_maker(what, str_of(req, "prov")),
            // now, not when nothing is at work
            "update" => {
                let v = self.renew_view();
                if v["installed"] != json!(true) {
                    return Err("This Vabrik was built here, not put here by its setup file, so it does not renew itself.".into());
                }
                let v = if self.renew_ready() { v } else { self.renew_look(true)? };
                if v["ready"] != json!(true) {
                    return Ok(json!({"to": null, "version": v["version"]}));
                }
                if self.at_it() {
                    return Err("A model is at work. Wait until it is done, or stop it first.".into());
                }
                // (asked for by hand, so it goes in whatever the switch for it says)
                self.renew_asked(&v["new"]["version"]);
                self.asks.again.store(true, SeqCst);
                Ok(json!({"to": v["new"]["version"]}))
            }
            _ => Err("That is not something \"vabrik box\" can do.".into()),
        }
    }
    fn box_maker(self: &Arc<Self>, what: &str, prov: &str) -> Result<Value, String> {
        use crate::signin;
        let Some((_, name)) = MAKERS.iter().find(|m| m.0 == prov) else { return Err(format!("Vabrik knows these: {}.", MAKERS.map(|m| m.0).join(", "))) };
        let here = signin::here(&self.cfg, prov);
        let signed = || {
            let v = self.maker_signed(prov);
            v["state"] == json!("signed-in")
        };
        match what {
            // (those two come through the updater; the others from their maker's own page)
            "get" if here => Ok(json!({})),
            "get" if matches!(prov, "claude" | "codex") => self.updates_run(&["install", prov], false, false, &format!("Getting {}'s program", name)).map(|_| json!({})),
            "get" => Err("That program comes from its maker's own page.".into()),
            "signed" => Ok(json!({"signed": here && signed()})),
            _ => {
                let (file, word) = signin::by_hand(&self.cfg, prov)?;
                let page = (!matches!(prov, "claude" | "codex")).then_some(if prov == "gemini" { signin::GOOGLE_PAGE } else { "https://docs.devin.ai/" });
                Ok(json!({"name": name, "here": here, "signed": here && signed(), "source": signin::source(prov), "page": page, "file": file, "words": word}))
            }
        }
    }
    /// anything that a restart would cut off
    pub(crate) fn at_it(&self) -> bool {
        self.runs_busy().is_some() || self.lock().lives.values().any(|l| l.streaming) || !self.updates_job().is_null()
    }
    /// a new version goes in by itself once nothing has been at work for ten minutes. `since`: when it was last, and when that was looked at
    pub(crate) fn box_renews(&self, (since, looked): &mut (u64, u64)) -> bool {
        let now = now_ms();
        // (a look every five seconds is enough. A clock that was set back begins anew)
        if now >= *looked && now - *looked < 5000 {
            return false;
        }
        if self.at_it() || now < *looked {
            *since = now;
        }
        *looked = now;
        now.saturating_sub(*since) > 10 * 60_000 && self.renew_ready()
    }
    /// (never the code itself: that is for the one who asked for it)
    fn box_state(&self) -> Value {
        let v = self.nodes_view();
        let phones: Vec<Value> = v["phones"].as_array().into_iter().flatten().map(|p| json!({"name": if str_of(p, "nick").is_empty() { &p["name"] } else { &p["nick"] }, "here": p["connected"], "seen": p["seen"]})).collect();
        let why = v["log"].as_array().into_iter().flatten().find(|l| str_of(l, "kind") == "listen").map(|l| l["text"].clone());
        json!({"addr": v["listen"]["addr"], "wants": self.settings()["listen"], "why": why, "code": v["code"].is_object(), "phones": phones, "relay": v["relay"]["state"], "name": v["me"]["name"],
            "version": crate::renew::VERSION, "job": self.updates_job(), "error": self.updates_error(), "renew": self.renew_view(), "trial": self.asks.trial.load(SeqCst)})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_address_for_a_phone() {
        let l = |a: &[&str]| a.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(pick("", None, &l(&["192.168.0.7"])).unwrap(), "192.168.0.7");
        assert_eq!(pick("", None, &l(&["203.0.113.9", "10.0.0.7"])).unwrap(), "10.0.0.7", "the one at home");
        assert_eq!(pick("", Some("192.168.0.7"), &l(&["192.168.0.7", "10.0.0.7"])).unwrap(), "192.168.0.7", "it stays where it is");
        assert_eq!(pick("203.0.113.9", None, &l(&["203.0.113.9"])).unwrap(), "203.0.113.9", "said by a person");
        let two = pick("", None, &l(&["192.168.0.7", "100.90.1.2"])).unwrap_err();
        assert!(two.contains("box phone 192.168.0.7") && two.contains("box phone 100.90.1.2"), "{two}");
        // an address of the internet is never taken by itself
        assert!(pick("", None, &l(&["203.0.113.9"])).unwrap_err().contains("whole internet"));
        assert!(pick("", None, &[]).unwrap_err().contains("no network"));
        assert!(!at_home("100.128.0.1") && !at_home("8.8.8.8") && at_home("172.16.3.4"));
    }
}
