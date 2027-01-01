// Vabrik on a terminal's screen (cli\src\tui): this PC's own person at a keyboard, not another device. The terminal asks the pipe of
// ask.rs. One connection stays open and hears what changes; every request comes on a short one of its own and names that connection's
// ticket. What it can ask is what a paired phone can (phone.rs, phone_handle: the same functions with the same checks), without what
// only a phone needs, and with the two things that only a program on this PC can name: a folder and files by their place.
//
// What is different from a phone, all of it because nothing leaves this PC: projects that are not shown on other devices are here, and
// so is what stays on this PC. What is the same: no key, no sign-in, no pairing, no other PC, nothing about on which computers a project's
// work may run. A program that Vabrik runs for a model never gets this far (ask.rs, `outside`).
use crate::core::Shared;
use crate::freedom::Freedom;
use crate::phone::Watch;
use crate::phonefiles::Who;
use crate::ui::palette;
use crate::util::*;
use serde_json::{json, Value};
use std::cell::Cell;
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex};

thread_local! {
    static HERE: Cell<bool> = const { Cell::new(false) };
}
/// is this thread at work for the person at this PC's own terminal?
pub(crate) fn here() -> bool {
    HERE.with(Cell::get)
}
/// as long as it lives, this thread is
struct AtHome;
impl AtHome {
    fn new() -> AtHome {
        HERE.with(|h| h.set(true));
        AtHome
    }
}
impl Drop for AtHome {
    fn drop(&mut self) {
        HERE.with(|h| h.set(false));
    }
}

/// of a phone's requests, those a terminal has a use for. (No file goes up or down: it names its own. No voice, no pushes.)
const OPS: [&str; 41] = [
    "names", "pause", "run", "suggest",
    "projects", "sessions", "transcript", "unwatch", "needs", "answer", "escalation_answer", "stop", "board", "timeline", "queue", "commands", "command", "catalog", "favorite", "chat_set", "pages", "page", "team", "team_set", "work",
    "work_diff", "work_do", "board_add", "board_note", "plan_new", "plan", "plan_do", "set_page", "set_do", "search", "chat_rename", "chat_archive", "chat_pin", "chat_delete", "project_new", "research_ask",
];
/// this many events may wait for a terminal that does not read them
const QUEUE: usize = 4096;

/// the open screens: ticket, the number of its connection, what it follows
#[derive(Default)]
pub(crate) struct Screens(Mutex<Vec<(String, u64, Watch)>>);
impl Screens {
    fn g(&self) -> std::sync::MutexGuard<'_, Vec<(String, u64, Watch)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// the owner's look with its colours by name: a terminal has no palettes of its own
fn look(v: Value) -> Value {
    let mut v = v;
    let p = palette::PALETTES.iter().position(|p| json!(p.id) == v["palette"]).unwrap_or(0);
    let c = palette::colours(&palette::PALETTES[p], v["light"] == json!(true), p == 0);
    v["colours"] = palette::NAMES.iter().zip(c).map(|(n, c)| (n.to_string(), json!(c))).collect::<serde_json::Map<_, _>>().into();
    v
}

impl Shared {
    /// a terminal shows Vabrik: what changes goes to it until it is closed. `send` false: nobody is there any more
    pub(crate) fn screen_serve(self: &Arc<Self>, mut send: impl FnMut(&Value) -> bool) {
        let _home = AtHome::new();
        let (tx, rx) = sync_channel::<Value>(QUEUE);
        let watch: Watch = Default::default();
        // (a terminal that hangs is let go: its queue ends, and so does this connection)
        let cid = self.phones.add("terminal", tx, Arc::new(|| ()), &watch);
        let ticket = rand_hex(16);
        self.screens.g().push((ticket.clone(), cid, watch.clone()));
        if send(&json!({"t": "desk", "ticket": ticket, "version": env!("CARGO_PKG_VERSION"), "look": look(self.phone_look())})) {
            let (me, mut told) = (self.clone(), now_ms());
            self.phone_pushes(rx, &watch, "terminal", |v| {
                // (it makes room: another one comes soon, so the terminal starts none of its own meanwhile. desk.rs in cli)
                if me.asks.leaving() || me.asks.again.load(std::sync::atomic::Ordering::SeqCst) {
                    send(&json!({"ev": "soon"}));
                    return false;
                }
                if me.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                    return false;
                }
                let Some(v) = v else {
                    // (only a write tells that the terminal was closed)
                    return now_ms() - told < 2000 || {
                        told = now_ms();
                        send(&json!({"ev": "alive"}))
                    };
                };
                told = now_ms();
                if v["ev"] == json!("look") {
                    return send(&json!({"ev": "look", "look": look(v["look"].clone())}));
                }
                send(v)
            });
        }
        self.screens.g().retain(|x| x.0 != ticket);
        self.phones.drop_conn(cid);
    }
    /// one request of an open screen
    pub(crate) fn screen_do(self: &Arc<Self>, ticket: &str, req: &Value) -> Result<Value, String> {
        let (cid, watch) = self.screens.g().iter().find(|x| !ticket.is_empty() && x.0 == ticket).map(|x| (x.1, x.2.clone())).ok_or("This terminal is not connected any more.")?;
        let _home = AtHome::new();
        let who = Who { fp: "terminal", key: "", cid };
        let words = |k: &str| req[k].as_str().map(str::trim).filter(|t| !t.is_empty());
        let paths: Vec<String> = req["paths"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        let r = match str_of(req, "op") {
            // how full the subscriptions are: the week of each. Their programs are asked again when the last look is ten minutes old, as beside a
            // chat in the window: other programs use the same plan, and a number of this morning would be told as the one of now
            "usage" => Ok(json!({"list": (if self.cfg.test_mode { self.plans_view() } else { self.plans_look(600_000) })["list"].as_array().into_iter().flatten().filter_map(|p| {
                let l = p["rows"].as_array()?;
                let used = |r: &&Value| r["used"].as_f64().unwrap_or(0.0);
                let r = l.iter().find(|r| str_of(r, "t") == crate::plans::WEEK).or_else(|| l.iter().max_by(|a, b| used(a).total_cmp(&used(b))))?;
                Some(json!({"t": p["name"], "used": used(&r).round() as u64}))
            }).collect::<Vec<_>>()})),
            "send" => match words("sid") {
                Some(sid) if self.phone_sid_visible(sid) => self.person_send(sid, words("text").unwrap_or(""), &paths),
                _ => Err("That chat is not there any more.".into()),
            },
            "chat_new" => self.screen_chat(words("pid"), words("folder"), req, words("text").unwrap_or(""), &paths),
            "transcript" => {
                let _order = (req["watch"] != json!(false)).then(|| watch.order());
                self.phone_handle(&who, "transcript", req, &[], &watch)
            }
            op if OPS.contains(&op) => self.phone_handle(&who, op, req, &[], &watch),
            _ => Err("That is done in Vabrik's window.".into()),
        };
        r
    }
    fn screen_chat(self: &Arc<Self>, pid: Option<&str>, folder: Option<&str>, req: &Value, text: &str, paths: &[String]) -> Result<Value, String> {
        if text.is_empty() && paths.is_empty() {
            return Err("Write a message first.".into());
        }
        let thinking = req["thinking"].as_str().filter(|t| !t.is_empty());
        let free = match req["free"].as_str().filter(|f| !f.is_empty()) {
            Some("auto") if req["plus"] == json!(true) => Some(Freedom::Plus),
            Some(w) => Some(Freedom::from_word(w).ok_or("The modes are manual, edits, auto and auto+.")?),
            None => None,
        };
        if pid.is_some_and(|p| !self.phone_pid_visible(p)) {
            return Err("That project is not there any more.".into());
        }
        let id = self.chat_new(pid, folder.filter(|_| pid.is_none()), Some(&req["model"]), thinking, free)?;
        // (`vabrik ask -c` in that folder goes on with it as well)
        self.chat_put(&id, |r| r["asked"] = json!(folder.unwrap_or("")));
        if let Err(e) = self.person_send(&id, text, paths) {
            let _ = self.session_delete(&id, true);
            return Err(e);
        }
        Ok(json!({"sid": id}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thread_is_at_home_only_as_long_as_it_serves_a_terminal() {
        assert!(!here());
        {
            let _h = AtHome::new();
            assert!(here() && !std::thread::spawn(here).join().unwrap());
        }
        assert!(!here());
    }
    #[test]
    fn a_terminal_asks_for_nothing_that_belongs_to_a_phone_or_to_the_window() {
        assert!(OPS.iter().all(|o| crate::phone::PHONE_OPS.contains(o)));
        for no in ["push_token", "told", "upload", "file", "files", "hear", "speak", "look_set", "log", "hello", "send", "chat_new", "new_session"] {
            assert!(!OPS.contains(&no), "{}", no);
        }
    }
    /// another Vabrik takes this one's place soon (a new version, its window): a terminal is told, so that it starts none of its own meanwhile
    #[test]
    fn a_terminal_is_told_that_another_one_comes() {
        let d = std::env::temp_dir().join(format!("od-soon-{}", rand_hex(4)));
        let at = d.to_string_lossy().into_owned();
        let (be, _rx) = Shared::new(Config::load(&|k| match k {
            "QD_TEST" => Some("1".into()),
            "QD_STATE" | "QD_SESSIONS" | "QD_WORKSPACE" | "QD_CARDS" | "QD_AGENT_DIR" => Some(format!("{at}/{k}")),
            _ => None,
        }));
        let last = || {
            let l = Mutex::new(vec![]);
            be.screen_serve(|v| {
                l.lock().unwrap().push(v.clone());
                true
            });
            l.into_inner().unwrap().pop().unwrap_or_default()
        };
        be.asks.soon.store(now_ms() + 60_000, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(last()["ev"], json!("soon"));
        // (closed for good: nobody comes)
        be.asks.soon.store(0, std::sync::atomic::Ordering::SeqCst);
        be.quitting.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_ne!(last()["ev"], json!("soon"));
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn the_look_has_its_colours_by_name() {
        let v = look(json!({"palette": palette::PALETTES[0].id, "light": false}));
        assert_eq!(v["colours"]["BG"], json!(palette::OWN[2]));
        assert!(v["colours"]["WAIT"].is_u64() && v["colours"]["CODE_NUM"].is_u64());
        let l = look(json!({"palette": "yuzu-grove", "light": true}));
        assert_ne!(l["colours"]["BG"], v["colours"]["BG"]);
    }
}
