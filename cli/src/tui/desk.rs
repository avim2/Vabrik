// The way to the running Vabrik: one connection on which it says what changes, and a short one for each request (src\ask.rs). When it
// goes away (an update, a restart), it is looked for again, and what is on the screen is asked for anew.
use crate::{Place, askname, open, reach, send};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub enum Msg {
    In(super::sys::Event),
    /// the first line of a connection
    Up(Value),
    Down(String),
    Ev(Value),
    /// the answer to a request, with the name it was asked under
    Ans(String, Result<Value, String>),
}
#[derive(Clone)]
pub struct Desk {
    name: String,
    ticket: Arc<Mutex<String>>,
    tx: Sender<Msg>,
    /// what changes something goes one after the other: a model that was chosen has to be there before the message that follows
    line: Sender<(String, Value)>,
    /// ... and what can take minutes (a push) in a row of its own: a stop or an answer to a card never waits behind it
    slow: Sender<(String, Value)>,
    /// in a test every request goes here, and nothing answers
    #[cfg(test)]
    told: Option<Sender<(String, Value)>>,
}
/// requests that only look
const LOOKS: [&str; 15] = ["names", "sessions", "needs", "projects", "catalog", "usage", "commands", "transcript", "team", "board", "work", "work_diff", "timeline", "set_page", "search"];
impl Desk {
    pub fn start(p: Place, tx: Sender<Msg>) -> Desk {
        let (line, todo) = std::sync::mpsc::channel::<(String, Value)>();
        let (slow, long) = std::sync::mpsc::channel::<(String, Value)>();
        let d = Desk {
            name: askname::pipe_name(&p.state),
            ticket: Default::default(),
            tx,
            line,
            slow,
            #[cfg(test)]
            told: None,
        };
        for l in [todo, long] {
            let me = d.clone();
            std::thread::spawn(move || {
                for (tag, req) in l {
                    let r = me.once(req);
                    if me.tx.send(Msg::Ans(tag, r)).is_err() {
                        return;
                    }
                }
            });
        }
        let me = d.clone();
        std::thread::spawn(move || {
            let mut wait = 200;
            loop {
                let why = match me.follow(&p, &mut wait) {
                    Ok(()) => "Vabrik was closed. Looking for it again.".to_string(),
                    Err(e) => e,
                };
                me.ticket.lock().unwrap().clear();
                if me.tx.send(Msg::Down(why)).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(wait));
                wait = (wait * 2).min(5000);
            }
        });
        d
    }
    #[cfg(test)]
    pub fn test(told: Sender<(String, Value)>) -> Desk {
        Desk { name: String::new(), ticket: Default::default(), tx: std::sync::mpsc::channel().0, line: std::sync::mpsc::channel().0, slow: std::sync::mpsc::channel().0, told: Some(told) }
    }
    fn follow(&self, p: &Place, wait: &mut u64) -> Result<(), String> {
        let mut f = reach(p, &|_| ())?;
        send(&mut f, &json!({"op": "desk"}))?;
        for (n, l) in BufReader::new(f).lines().enumerate() {
            let Some(v) = l.ok().and_then(|l| serde_json::from_str::<Value>(&l).ok()) else { return Ok(()) };
            if n == 0 {
                let Some(t) = v["ticket"].as_str() else {
                    return Err(v["error"].as_str().unwrap_or("This Vabrik is an older one, without the terminal. Close it and start it again.").to_string());
                };
                *self.ticket.lock().unwrap() = t.to_string();
                *wait = 200;
                if self.tx.send(Msg::Up(v)).is_err() {
                    return Ok(());
                }
            } else if v["ev"] != json!("alive") && self.tx.send(Msg::Ev(v)).is_err() {
                return Ok(());
            }
        }
        Ok(())
    }
    /// ask for something; the answer comes as a message under `tag`
    pub fn ask(&self, tag: &str, op: &str, mut req: Value) {
        #[cfg(test)]
        if let Some(t) = &self.told {
            let _ = t.send((op.to_string(), req));
            return;
        }
        let (me, tag) = (self.clone(), tag.to_string());
        req["op"] = json!(op);
        if !LOOKS.contains(&op) {
            let _ = if op == "work_do" { &self.slow } else { &self.line }.send((tag, req));
            return;
        }
        std::thread::spawn(move || {
            let r = me.once(req);
            let _ = me.tx.send(Msg::Ans(tag, r));
        });
    }
    /// for one single command: a connection that is open as long as `Desk` is used
    pub fn brief(p: &Place) -> Result<(Desk, std::fs::File), String> {
        let mut f = reach(p, &|_| ())?;
        send(&mut f, &json!({"op": "desk"}))?;
        let mut l = String::new();
        let _ = BufReader::new(f.try_clone().map_err(|e| e.to_string())?).read_line(&mut l);
        let v: Value = serde_json::from_str(&l).unwrap_or_default();
        let t = v["ticket"].as_str().ok_or_else(|| v["error"].as_str().unwrap_or("This Vabrik is an older one. Close it and start it again.").to_string())?;
        let d = Desk {
            name: askname::pipe_name(&p.state),
            ticket: Arc::new(Mutex::new(t.into())),
            tx: std::sync::mpsc::channel().0,
            line: std::sync::mpsc::channel().0,
            slow: std::sync::mpsc::channel().0,
            #[cfg(test)]
            told: None,
        };
        Ok((d, f))
    }
    pub fn once(&self, req: Value) -> Result<Value, String> {
        let ticket = self.ticket.lock().unwrap().clone();
        if ticket.is_empty() {
            return Err("Vabrik is not there at the moment.".into());
        }
        let mut f = open(&self.name).map_err(|_| "Vabrik is not there at the moment.".to_string())?;
        send(&mut f, &json!({"op": "do", "ticket": ticket, "req": req}))?;
        let mut l = String::new();
        let _ = BufReader::new(f).read_line(&mut l);
        let v: Value = serde_json::from_str(&l).map_err(|_| "Vabrik gave no answer.".to_string())?;
        if v["ok"] == json!(true) { Ok(v) } else { Err(v["error"].as_str().unwrap_or("That did not work.").to_string()) }
    }
}
