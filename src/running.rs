// Programs that go on after the command that started them is over: a dev server a model started with "&", a watcher, a game. The
// chat they came from is known because the programs below a command are followed while it runs; what is still there a moment
// after its end is kept here, with a Stop. They end with Vabrik in any case (os::tie_to_app).
// `jobs_view` is all that runs besides the models: these, the owner's own "!" commands, and what the updater fetches. The For
// you page, the line above a chat's box, `/jobs`, and the page "jobs" of phone and terminal show it (ui/jobsui.rs, phoneset.rs).
use crate::core::Shared;
use crate::os::{begins, counted, tree};
use crate::phoneset::{act, card, head, line, note};
use crate::projects::one_line;
use crate::util::{kill_tree, now_ms, str_of};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// what the system starts beside a program: nothing the owner would know
const BESIDE: [&str; 4] = ["conhost.exe", "openconsole.exe", "werfault.exe", "wsmprovhost.exe"];
/// a program that is about to end is not worth a line
const SETTLES: Duration = Duration::from_millis(1500);

struct Left {
    id: u64,
    sid: String,
    /// what the command does, in a few words
    says: String,
    cmd: String,
    since: u64,
    /// each with the moment it began: a number is given again to another program later
    pids: Vec<(u32, u64)>,
}
static ALL: Mutex<Vec<Left>> = Mutex::new(vec![]);
static NEXT: AtomicU64 = AtomicU64::new(1);

fn all() -> std::sync::MutexGuard<'static, Vec<Left>> {
    ALL.lock().unwrap_or_else(|e| e.into_inner())
}

/// the programs below `top`, each with the moment it began, added to those that were found before (one whose starter is gone
/// already is found because the starter was seen)
fn below(list: &[(u32, u32)], top: u32, seen: &mut HashMap<u32, u64>, began: impl Fn(u32) -> Option<u64>) {
    loop {
        let n = seen.len();
        for (p, up) in list {
            if *p != 0 && *p != top && !seen.contains_key(p) && (*up == top || seen.contains_key(up)) {
                if let Some(t) = began(*p) {
                    // (nothing is older than what started it: that number was given to something else before)
                    if seen.get(up).is_none_or(|u| t >= *u) {
                        seen.insert(*p, t);
                    }
                }
            }
        }
        if seen.len() == n {
            return;
        }
    }
}
fn birth(pid: u32) -> Option<u64> {
    counted(pid).map(|c| c.0)
}
/// those of them that still run
fn alive(l: &mut Vec<(u32, u64)>) {
    let now = tree();
    l.retain(|(p, t)| now.iter().any(|x| x.0 == *p) && birth(*p) == Some(*t));
}

/// a model's command begins; `top`: the program below which the chat's commands run
pub fn began(be: &Arc<Shared>, top: u32, sid: &str, args: &Value, over: impl Fn() -> bool + Send + 'static) {
    let cmd = ["command", "CommandLine", "commandLine", "cmd", "Command"].iter().find_map(|k| args[*k].as_str()).unwrap_or("");
    let says = Some(vabrik_phone::steps::Did::of("bash", args).says).filter(|t| !t.is_empty()).unwrap_or_else(|| one_line(cmd, 60));
    follow(be, top, sid, &says, cmd, over);
}
/// a command of a chat as it begins: what it leaves running is kept once `over` says that it is done. `top`: the program it is
/// started by
pub fn follow(be: &Arc<Shared>, top: u32, sid: &str, says: &str, cmd: &str, over: impl Fn() -> bool + Send + 'static) {
    if top == 0 {
        return;
    }
    let (be, sid, says, cmd, since, t0, at) = (be.clone(), sid.to_string(), says.to_string(), cmd.to_string(), begins(), Instant::now(), now_ms());
    let _ = std::thread::Builder::new().name("left running".into()).spawn(move || {
        let mut seen = HashMap::new();
        loop {
            let done = over();
            below(&tree(), top, &mut seen, birth);
            if done {
                break;
            }
            // (a starter is often gone at once)
            std::thread::sleep(Duration::from_millis(match t0.elapsed().as_secs() { 0..3 => 60, 3..20 => 250, _ => 1000 }));
        }
        // (what is older than the command is not its own, such as the maker's program that runs it)
        seen.retain(|_, t| *t >= since);
        if seen.is_empty() {
            return;
        }
        std::thread::sleep(SETTLES);
        let names: HashMap<u32, String> = crate::util::programs().into_iter().collect();
        let mut pids: Vec<(u32, u64)> = seen.into_iter().filter(|(p, _)| names.get(p).is_some_and(|n| !BESIDE.contains(&n.to_lowercase().as_str()))).collect();
        alive(&mut pids);
        {
            let mut a = all();
            // (two commands at the same time: each program stands once)
            pids.retain(|p| !a.iter().any(|x| x.pids.contains(p)));
            if pids.is_empty() {
                return;
            }
            a.push(Left { id: NEXT.fetch_add(1, Ordering::Relaxed), sid, says, cmd, since: at, pids });
            if a.len() > 1 {
                // (one thread looks after them all)
                drop(a);
                be.emit(json!({"t": "jobs"}));
                return;
            }
        }
        be.emit(json!({"t": "jobs"}));
        loop {
            std::thread::sleep(Duration::from_millis(1500));
            if look() {
                be.emit(json!({"t": "jobs"}));
            }
            if all().is_empty() {
                return;
            }
        }
    });
}
/// takes out what ended; true: something did
fn look() -> bool {
    let mut a = all();
    let n = a.len();
    a.iter_mut().for_each(|l| alive(&mut l.pids));
    a.retain(|l| !l.pids.is_empty());
    a.len() != n
}

impl Shared {
    /// everything that runs besides the models, what began first at the top. `sid`: of one chat only
    pub fn jobs_view(&self, sid: Option<&str>) -> Value {
        let mut l: Vec<Value> = all().iter().map(|x| json!({"id": format!("left:{}", x.id), "t": x.says, "say": x.cmd, "sid": x.sid, "since": x.since, "n": x.pids.len()})).collect();
        l.extend(crate::shorts::runs_now().into_iter().map(|(sid, pid, cmd, at)| json!({"id": format!("own:{}", pid), "t": "Your command", "say": cmd, "sid": sid, "since": at})));
        let j = self.updates_job();
        if j.is_object() {
            let pct = j["pct"].as_f64().map(|p| format!(", {:.0} %", p)).unwrap_or_default();
            l.push(json!({"id": "updates", "t": j["what"], "say": format!("{}{}", str_of(&j, "text"), pct), "sid": null, "since": j["since"]}));
        }
        l.retain(|x| sid.is_none_or(|s| x["sid"] == json!(s)));
        l.sort_by_key(|x| x["since"].as_u64().unwrap_or(0));
        for x in &mut l {
            let from = x["sid"].as_str().and_then(|s| self.row_of(s));
            x["from"] = json!(from.map(|r| if r["projectName"].is_string() { format!("{}, {}", str_of(&r, "title"), str_of(&r, "projectName")) } else { str_of(&r, "title").to_string() }));
        }
        json!({"list": l})
    }
    /// Stop on one of them. The model is told with the next message, so that it does not count on a server that is gone
    pub fn job_stop(self: &Arc<Self>, id: &str) -> Result<Value, String> {
        const OVER: &str = "It is over already.";
        if id == "updates" {
            if self.updates_job().is_null() {
                return Err(OVER.into());
            }
            let me = self.clone();
            std::thread::spawn(move || {
                me.updates_stop();
                let _ = me.updates_hold();
            });
            return Ok(json!({"said": "It stops"}));
        }
        if let Some(p) = id.strip_prefix("own:").and_then(|n| n.parse::<u32>().ok()) {
            return if crate::shorts::stop_run(p) { Ok(json!({"said": "Stopped"})) } else { Err(OVER.into()) };
        }
        let n = id.strip_prefix("left:").and_then(|n| n.parse::<u64>().ok()).ok_or(OVER)?;
        let (sid, cmd, mut pids) = all().iter().find(|l| l.id == n).map(|l| (l.sid.clone(), l.cmd.clone(), l.pids.clone())).ok_or(OVER)?;
        for _ in 0..2 {
            alive(&mut pids);
            pids.iter().for_each(|p| kill_tree(p.0));
        }
        let end = Instant::now() + Duration::from_secs(4);
        while !pids.is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(60));
            alive(&mut pids);
        }
        look();
        self.emit(json!({"t": "jobs"}));
        if !pids.is_empty() {
            return Err(crate::os::says("It does not end. The Task Manager can end it.", "It does not end. The system monitor can end it.").into());
        }
        if self.lock().index["chats"][&sid].is_object() {
            let t = format!("(Vabrik: the owner stopped the program that this command of yours had left running: {})", one_line(&cmd, 200));
            self.chat_put(&sid, |r| r["note"] = json!(r["note"].as_str().map_or(t.clone(), |n| format!("{}\n\n{}", n, t))));
        }
        Ok(json!({"said": "Stopped"}))
    }
    /// the page for phone and terminal. A chat this device does not show has no words here
    pub(crate) fn set_jobs(&self) -> Value {
        let l = self.jobs_view(None);
        let (mut items, mut hidden) = (vec![], 0);
        for x in l["list"].as_array().into_iter().flatten() {
            let sid = x["sid"].as_str();
            if sid.is_some_and(|s| !self.phone_sid_visible(s) || self.phone_sid_locked(s)) {
                hidden += 1;
                continue;
            }
            let from = x["from"].as_str().map(|f| format!("From: {}", f));
            let words: Vec<&str> = [str_of(x, "say"), from.as_deref().unwrap_or("")].into_iter().filter(|t| !t.is_empty()).collect();
            items.push(card(vec![line(str_of(x, "t"), crate::util::ago(x["since"].as_u64().unwrap_or(0)), words.join("\n")), act(&format!("stop:{}", str_of(x, "id")), "Stop")]));
        }
        if items.is_empty() && hidden == 0 {
            items.push(note("Nothing else runs. A program that a model's command leaves running, such as a server, is listed here with a Stop button."));
        } else {
            items.insert(0, head("Still running"));
            items.push(note("These go on although the command that started them is over. They end with Vabrik."));
        }
        if hidden > 0 {
            items.push(note(format!("{} more in chats that this device does not show.", hidden)));
        }
        json!({"title": "Running", "items": items})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_a_command_starts_is_known_after_its_starter_is_gone() {
        let when: HashMap<u32, u64> = [(10, 1), (11, 50), (12, 52), (13, 51), (20, 5), (21, 55), (30, 60), (31, 40)].into();
        let began = |p: u32| when.get(&p).copied();
        let mut seen = HashMap::new();
        let mut at = |l: &[(u32, u32)]| {
            below(l, 10, &mut seen, began);
            let mut l: Vec<u32> = seen.keys().copied().collect();
            l.sort();
            l
        };
        // the chat's program 10 has the maker's 20 below it, which starts a shell 11, which starts 12
        assert_eq!(at(&[(10, 1), (20, 10), (11, 20), (12, 11)]), vec![11, 12, 20]);
        // the shell is gone; what it started is found all the same, and what that starts too
        assert_eq!(at(&[(10, 1), (13, 11), (30, 12), (99, 98)]), vec![11, 12, 13, 20, 30]);
        // a number that was given again: older than its starter
        assert_eq!(at(&[(31, 11)]), vec![11, 12, 13, 20, 30]);
    }
}
