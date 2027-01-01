// A project that is paused. Before it, the only way to halt a team
// was to stop its architect's turn, and every worker's task ended as "stopped".
//
// Paused, nothing ends: whoever comes to a step where Vabrik is asked (a worker about to start, the answer to a tool call of the
// architect) waits there, and goes on when the project does. "Right away" also stops the workers in the middle: what they wrote is kept
// on their branches, and later each goes on in the same conversation. The model is not told that time passed. It costs nothing meanwhile,
// and a model of this PC is free for others.
//
// It is a mark on the project's record, so it outlives a restart. The turns that a restart cut off are noted with it ("go"), and those
// chats get a message when the project goes on (runs.rs starts the workers again, which then wait here).
use crate::core::{LiveKind, Shared};
use crate::projects::{one_line, SubSpec};
use crate::util::{dlog, js_string, now_ms, str_of};
use crate::when::{near, When};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

const MARK: &str = "(Vabrik: this project was paused";
/// what a worker reads that was stopped in the middle of its task
const ON: &str = "Your work was paused for a while and goes on now. Your files are as you left them; programs you had started may have ended. Carry on where you stopped, and finish the task you were given.";

pub fn is(rec: &Value) -> bool {
    rec["paused"].is_object()
}
// Two things can hold a project: somebody paused it, and a step of its team that waits for the person's answer (checkin.rs). Both stand
// in the same mark ("why" and "held": the second one, "own": the first one as well), and it goes on when neither is left.
/// somebody paused it
pub(crate) fn by_hand(p: &Value) -> bool {
    p.is_object() && (p["why"].is_null() || p["own"] == json!(true))
}
/// a step waits for an answer from now on
pub(crate) fn hold(r: &mut Value, now: u64) {
    let own = by_hand(&r["paused"]);
    if !is(r) {
        r["paused"] = json!({"at": now, "now": false, "until": null, "go": []});
    }
    (r["paused"]["why"], r["paused"]["held"], r["paused"]["own"]) = (json!(crate::checkin::CHECKIN), json!(now), json!(own));
}
/// it has its answer. True: nothing else holds the project
fn unhold(r: &mut Value) -> bool {
    let held = crate::checkin::held(r);
    if held && by_hand(&r["paused"]) {
        r["paused"].as_object_mut().map(|p| ["why", "held", "own"].map(|k| p.remove(k)));
        return false;
    }
    held
}
/// the time of a pause is over. True: nothing else holds the project
fn own_over(r: &mut Value) -> bool {
    if crate::checkin::held(r) {
        (r["paused"]["own"], r["paused"]["until"], r["paused"]["now"]) = (json!(false), Value::Null, json!(false));
        return false;
    }
    true
}
/// a turn that began at `turn` stands still for it
fn stands(p: &Value, turn: u64) -> bool {
    let since = |k: &str| p[k].as_u64().is_some_and(|at| turn <= at);
    by_hand(p) && since("at") || since("held")
}
/// `team`: is somebody of its team still there who goes on? (after a restart nobody is, where the owner does not want work to start again by itself)
fn message(team: bool) -> String {
    let t = if team { "What your team was doing goes on by itself: look at the board before you hand out anything again." } else { "Nobody of your team is at work now: look at the board for what is not finished before you hand out anything." };
    format!("{} and goes on now)\n\nCarry on where you stopped. {}", MARK, t)
}
pub fn marked(text: &str) -> bool {
    text.starts_with(MARK) || text.contains(&format!("\n{}", MARK))
}
/// a message without what stands in front of it
pub fn said(text: &str) -> &str {
    if text.starts_with(MARK) { text.split_once(")\n\n").map_or(text, |x| x.1) } else { text }
}
/// for a chat's line in a list, where "at work" would be wrong. `busy`: something of it still ends its step
pub(crate) fn line(rec: &Value, busy: bool, now: u64) -> Value {
    let p = &rec["paused"];
    if busy || !by_hand(p) {
        return Value::Null;
    }
    json!(p["until"].as_u64().map_or("Paused".to_string(), |t| format!("Paused, goes on {}", near(t, now))))
}
/// for the owner: since when, and until when
pub fn say(rec: &Value, now: u64) -> String {
    let p = &rec["paused"];
    if !by_hand(p) {
        return "It rests until you say what you think of the last step.".into();
    }
    let until = p["until"].as_u64().map(|t| format!(" It goes on {}.", near(t, now))).unwrap_or_default();
    format!("Paused since {}.{}", near(p["at"].as_u64().unwrap_or(now), now).trim_start_matches("today at "), until)
}
/// "now until 11:30" as (right away?, until when)
fn read(rest: &str, now: u64) -> Result<(bool, Option<u64>), String> {
    let low = rest.trim().to_lowercase();
    let mut w: Vec<&str> = low.split_whitespace().collect();
    let at_once = match w.iter().position(|x| *x == "now") {
        Some(i) => {
            w.remove(i);
            true
        }
        None => false,
    };
    let t = match w.split_first() {
        None => return Ok((at_once, None)),
        Some((&("until" | "till"), r)) => r.join(" "),
        Some((&"for", r)) => format!("in {}", r.join(" ")),
        _ => w.join(" "),
    };
    // ("2 hours" is meant as "for 2 hours")
    Ok((at_once, Some(moment(&t, now).or_else(|e| moment(&format!("in {}", t), now).map_err(|_| e))?)))
}
/// This chat was stopped in the middle by the pause, and is taken up again after it. The project may go on already: writing anything then would
/// pause it once more. And one that was only to finish its step has been cut off now
fn cut_off(r: &mut Value, sid: &str) {
    if is(r) && let Some(l) = r["paused"]["go"].as_array_mut() {
        l.retain(|x| x["sid"] != json!(sid));
        l.push(json!({"sid": sid, "cut": true}));
    }
}
/// one moment ahead, as somebody writes it
pub fn moment(t: &str, now: u64) -> Result<u64, String> {
    match crate::when::read(t, now)? {
        When::Once(at) if at > now => Ok(at),
        When::Once(_) => Err("That time is over already.".into()),
        When::After(_) => Err("Write a time, such as 11:30 or tomorrow at 9.".into()),
        w => Err(format!("\"{}\" comes again and again. Write one time, such as 11:30 or tomorrow at 9.", w.say(now))),
    }
}
/// the turns to take up again: those that were cut off and have not been taken up by hand, and those at work now
/// (`fresh`: Vabrik just started, so nothing that was at work still is)
fn kept(go: &Value, at_work: &[String], fresh: bool) -> Value {
    let mut l: Vec<Value> = go.as_array().into_iter().flatten().filter(|x| (fresh || x["cut"] == json!(true)) && !at_work.iter().any(|s| s == str_of(x, "sid"))).map(|x| json!({"sid": x["sid"], "cut": true})).collect();
    l.extend(at_work.iter().map(|s| json!({"sid": s, "cut": false})));
    json!(l)
}

impl Shared {
    fn pause_of(&self, pid: &str) -> Value {
        self.lock().projects.recs.get(pid).map(|r| r["paused"].clone()).unwrap_or_default()
    }
    pub fn project_paused(&self, pid: &str) -> bool {
        self.pause_of(pid).is_object()
    }
    /// is a worker to stop in the middle?
    pub(crate) fn paused_at_once(&self, pid: &str) -> bool {
        self.pause_of(pid)["now"] == json!(true)
    }
    /// stands still while the project is paused. False: `stop` says to give up
    pub(crate) fn pause_over(&self, pid: &str, stop: &dyn Fn() -> bool) -> bool {
        while self.project_paused(pid) {
            if stop() || self.quitting.load(Ordering::SeqCst) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        true
    }
    /// waits `ms` for an answer; while the project is paused (or the PC sleeps) that time does not run
    pub(crate) fn waited<T>(&self, pid: &str, rx: &std::sync::mpsc::Receiver<T>, ms: u64) -> Option<T> {
        use std::sync::mpsc::RecvTimeoutError::Timeout;
        let mut left = ms;
        while left > 0 {
            let part = left.min(250);
            match rx.recv_timeout(Duration::from_millis(part)) {
                Ok(v) => return Some(v),
                Err(Timeout) if self.project_paused(pid) => {}
                Err(Timeout) => left -= part,
                Err(_) => return None,
            }
        }
        None
    }
    /// the answer to a tool call of the architect or the dispatcher waits as long as the project is paused. Only in a turn that began
    /// before: who talks to the architect meanwhile gets an answer (what it hands out waits by itself)
    pub(crate) fn pause_holds(&self, pid: &str, lid: u64, req: &str) {
        let turn = || self.lock().lives.get(&lid).filter(|l| l.streaming && l.odtool.iter().any(|r| r == req)).map(|l| l.turn_at);
        while !self.quitting.load(Ordering::SeqCst) && turn().is_some_and(|t| stands(&self.pause_of(pid), t)) {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    /// a project's chats that are answering right now: (chat, live child, does it wait for its team)
    fn answering(&self, pid: &str) -> Vec<(String, u64, bool)> {
        self.lock().lives.iter().filter(|(_, l)| l.streaming && matches!(&l.kind, LiveKind::Orch { pid: p } if p == pid)).filter_map(|(i, l)| Some((l.id.clone()?, *i, !l.team.is_empty()))).collect()
    }

    /// `now`: the workers stop where they are; else each finishes what it has in hand. `until`: it goes on by itself then
    pub fn project_pause(self: &Arc<Self>, pid: &str, now: bool, until: Option<u64>) -> Result<Value, String> {
        if pid == crate::chats::PLAIN {
            return Err("Only a project can be paused.".into());
        }
        if until.is_some_and(|t| t <= now_ms()) {
            return Err("That time is over already.".into());
        }
        self.with_proj(pid, |r| {
            let was = r["paused"].take();
            r["paused"] = json!({"at": was["at"].as_u64().unwrap_or_else(now_ms), "now": now || was["now"] == json!(true), "until": until, "go": if was["go"].is_array() { was["go"].clone() } else { json!([]) }});
            if was["why"].is_string() {
                (r["paused"]["why"], r["paused"]["held"], r["paused"]["own"]) = (was["why"].clone(), was["held"].clone(), json!(true));
            }
            Ok(())
        })?;
        if now {
            // an architect in the middle of a step of its own stops too; one that waits for its team is only held
            for (sid, lid, _) in self.answering(pid).into_iter().filter(|x| !x.2) {
                self.abort_live(lid);
                let (me, pid) = (self.clone(), pid.to_string());
                std::thread::spawn(move || {
                    let end = now_ms() + 15_000;
                    while me.answering(&pid).iter().any(|x| x.0 == sid) && now_ms() < end {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    let _ = me.with_proj(&pid, |r| {
                        cut_off(r, &sid);
                        Ok(())
                    });
                });
            }
            let (me, pid) = (self.clone(), pid.to_string());
            std::thread::spawn(move || me.pause_programs(&pid));
        }
        self.push_sessions();
        self.project_get(pid)
    }
    /// what the team left running (a game it was trying out, a server) ends with it
    pub(crate) fn pause_programs(self: &Arc<Self>, pid: &str) {
        let sids: Vec<String> = {
            let c = self.lock();
            let Some(r) = c.projects.recs.get(pid) else { return };
            r["sessions"].as_array().into_iter().flatten().map(js_string).chain(r["subs"].as_array().into_iter().flatten().filter_map(|s| s["sid"].as_str().map(String::from))).collect()
        };
        for x in self.jobs_view(None)["list"].as_array().into_iter().flatten() {
            if str_of(x, "id").starts_with("left:") && sids.iter().any(|s| s == str_of(x, "sid")) {
                let _ = self.job_stop(str_of(x, "id"));
            }
        }
    }
    pub fn project_resume(self: &Arc<Self>, pid: &str) -> Result<Value, String> {
        self.goes_on(pid, |_| true)
    }
    /// the step that waited for an answer has one: a pause of the person's own stays
    pub(crate) fn hold_over(self: &Arc<Self>, pid: &str) {
        let _ = self.goes_on(pid, unhold);
    }
    /// `may`: does it go on now? Asked with the project held, so nothing comes in between
    fn goes_on(self: &Arc<Self>, pid: &str, may: impl Fn(&mut Value) -> bool) -> Result<Value, String> {
        let was = self.with_proj(pid, |r| {
            if !is(r) {
                return Err("This project is not paused.".into());
            }
            Ok(if may(r) { r["paused"].take() } else { Value::Null })
        })?;
        if was.is_null() {
            self.push_sessions();
            return self.project_get(pid);
        }
        let now = now_ms();
        self.timed_rested(pid, now.saturating_sub(was["at"].as_u64().unwrap_or(now)), now);
        let chats: Vec<String> = self.lock().projects.recs.get(pid).and_then(|r| r["sessions"].as_array()).into_iter().flatten().map(js_string).collect();
        for sid in chats {
            let busy = crate::queue::at_work(&self.lock(), &sid);
            let cut = was["go"].as_array().into_iter().flatten().any(|x| str_of(x, "sid") == sid);
            if busy {
                continue;
            }
            let there = self.chat_row(&sid).is_some_and(|r| r["archived"] != json!(true));
            if cut && there {
                let team = self.lock().projects.recs.get(pid).and_then(|r| r["subs"].as_array()).into_iter().flatten().any(|s| str_of(s, "parent") == sid && matches!(str_of(s, "status"), "queued" | "working" | "waiting"));
                if let Err(e) = self.chat_send(&sid, &message(team), &[]) {
                    self.emit(json!({"t": "notice", "sid": sid, "level": "error", "text": format!("The architect did not carry on: {}", one_line(&e, 200))}));
                }
            } else {
                // (a message that waited its turn)
                self.queue_after(&sid, true);
            }
        }
        self.push_sessions();
        self.project_get(pid)
    }
    pub(crate) fn pause_tick(self: &Arc<Self>) {
        static FIRST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
        self.pause_look(FIRST.swap(false, Ordering::SeqCst), now_ms());
    }
    /// every few seconds: whose time has come, and whose turns a restart would cut off
    pub(crate) fn pause_look(self: &Arc<Self>, fresh: bool, now: u64) {
        let l: Vec<(String, Value)> = self.lock().projects.recs.iter().filter(|(_, r)| is(r)).map(|(p, r)| (p.clone(), r["paused"].clone())).collect();
        for (pid, p) in l {
            if p["until"].as_u64().is_some_and(|t| t <= now) {
                let _ = self.goes_on(&pid, own_over);
                continue;
            }
            let go = kept(&p["go"], &self.answering(&pid).into_iter().map(|x| x.0).collect::<Vec<_>>(), fresh);
            if go != p["go"] {
                let _ = self.with_proj(&pid, |r| {
                    if is(r) && r["paused"]["go"] == p["go"] {
                        r["paused"]["go"] = go;
                    }
                    Ok(())
                });
            }
        }
    }

    // ------------------------------------------------------------------------------------------------ a worker

    /// a worker was stopped in the middle: what it wrote is kept as a commit on its branch (also for a restart, which goes on from there)
    pub(crate) fn worker_rests(self: &Arc<Self>, sp: &SubSpec, id: &str) {
        let wt = self.find_sub(id).ok().map(|x| x.1["worktree"].clone()).unwrap_or_default();
        let mut at = json!("folder");
        if wt.is_object() {
            let path = Path::new(str_of(&wt, "path"));
            let g = |a: &[&str]| crate::chain::git(&self.cfg, a, path);
            // (what its tests left behind is no part of it)
            self.tests_tidy(&sp.pid, id, path);
            match crate::saved::save(&self.cfg, path, str_of(&wt, "base"), &format!("Vabrik: {} ({}), paused: {}", str_of(&sp.role, "name"), id, one_line(&sp.task, 60)), true) {
                Ok(l) => crate::saved::begun_too(self, &sp.pid, id, l),
                Err(e) => dlog(&format!("pause: not all of {} is on its branch: {}", id, one_line(&e, 200))),
            }
            at = g(&["rev-parse", "HEAD"]).map(|o| json!(String::from_utf8_lossy(&o).trim())).unwrap_or(Value::Null);
        }
        self.sub_update(&sp.pid, id, |s| {
            s["status"] = json!("queued");
            s["rested"] = at;
        });
    }
    pub(crate) fn worker_on(self: &Arc<Self>, lid: u64, sp: &SubSpec, id: &str) -> Result<std::sync::mpsc::Receiver<bool>, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.lock().lives.get_mut(&lid).ok_or("The sub-agent's program ended during the pause.")?.settled.push(tx);
        self.request(lid, "prompt", json!({"message": ON}), 15000).map_err(|e| format!("The sub-agent did not carry on after the pause: {}", e))?;
        self.sub_update(&sp.pid, id, |s| s["status"] = json!("working"));
        Ok(rx)
    }

    // ------------------------------------------------------------------------------------------------ in words

    fn pause_place(&self, sid: Option<&str>, pid: Option<&str>) -> Result<String, String> {
        pid.map(String::from).or_else(|| sid.filter(|s| !s.is_empty()).and_then(|s| self.chat_row(s)).and_then(|r| r["project"].as_str().map(String::from))).ok_or_else(|| "Only a project can be paused. Open one, or one of its chats.".into())
    }
    /// "/pause now until 11:30"
    pub fn pause_words(self: &Arc<Self>, sid: Option<&str>, pid: Option<&str>, rest: &str) -> Result<String, String> {
        let pid = self.pause_place(sid, pid)?;
        let now = now_ms();
        let (at_once, until) = read(rest, now)?;
        let r = self.project_pause(&pid, at_once, until)?;
        let how = if at_once { "The team stopped where it was, and its work is kept" } else { "The team finishes what it has in hand, and starts nothing new" };
        Ok(format!("{} is paused. {}. {}", str_of(&r, "name"), how, until.map_or("/resume lets it go on.".into(), |t| format!("It goes on {}.", near(t, now)))))
    }
    pub fn resume_words(self: &Arc<Self>, sid: Option<&str>, pid: Option<&str>) -> Result<String, String> {
        let r = self.project_resume(&self.pause_place(sid, pid)?)?;
        Ok(format!("{} goes on.", str_of(&r, "name")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// a chat of a paused project says so in the lists, unless something of it still ends its step, or the project only waits for an answer
    #[test]
    fn a_held_chat_says_so_in_the_lists() {
        let now = 1_798_700_000_000;
        let p = |v: Value| json!({"paused": v});
        assert_eq!(line(&p(json!({"at": now})), false, now), json!("Paused"));
        assert!(line(&p(json!({"at": now, "until": now + 3_600_000})), false, now).as_str().is_some_and(|s| s.starts_with("Paused, goes on ")));
        assert!(line(&p(json!({"at": now})), true, now).is_null() && line(&json!({}), false, now).is_null());
        assert!(line(&p(json!({"at": now, "why": "checkin", "held": now})), false, now).is_null());
    }
    use crate::util::local_time;

    #[test]
    fn the_words_of_a_pause() {
        let now = now_ms();
        assert_eq!(read("", now), Ok((false, None)));
        assert_eq!(read("now", now), Ok((true, None)));
        let (a, t) = read("now until tomorrow at 9:15", now).unwrap();
        let t = local_time(t.unwrap());
        assert!(a && (t.hour, t.minute) == (9, 15));
        assert_eq!(read("until tomorrow at 9:15", now).unwrap().0, false);
        let two = read("for 2 hours", now).unwrap().1.unwrap();
        assert!((two as i64 - now as i64 - 7_200_000).abs() <= 60_000, "{}", two as i64 - now as i64);
        for no in ["every day at 9", "every 30 minutes", "weekdays at 9", "every month on the 3rd", "after t-3", "soon"] {
            assert!(read(no, now).is_err(), "{no}");
        }
        assert!(message(true).contains("goes on by itself") && !message(false).contains("by itself"));
        assert!(marked(&message(true)) && !marked("Carry on") && said(&message(false)).starts_with("Carry on where") && said("a (b)\n\nc") == "a (b)\n\nc");
    }
    /// somebody paused it, a step waits for an answer, or both: it goes on when neither is left
    #[test]
    fn two_reasons_to_rest() {
        let two = |r: &Value| (is(r), crate::checkin::held(r), by_hand(&r["paused"]));
        // only the step
        let mut r = json!({});
        hold(&mut r, 100);
        assert_eq!(two(&r), (true, true, false));
        assert!(say(&r, 200).contains("until you say") && stands(&r["paused"], 90) && !stands(&r["paused"], 110) && unhold(&mut r.clone()));
        // paused by hand, and then a step: the answer lifts the one, the time the other, whichever comes first
        let mut r = json!({"paused": {"at": 100, "now": true, "until": 500, "go": [{"sid": "a", "cut": true}]}});
        assert!(!unhold(&mut r.clone()) && own_over(&mut r.clone()));
        hold(&mut r, 300);
        assert_eq!(two(&r), (true, true, true));
        // (a turn that began during the pause waits for the answer too)
        assert!(say(&r, 400).starts_with("Paused since") && stands(&r["paused"], 250) && !stands(&r["paused"], 310));
        let mut a = r.clone();
        assert!(!unhold(&mut a) && two(&a) == (true, false, true) && a["paused"]["until"] == json!(500) && !stands(&a["paused"], 250) && own_over(&mut a));
        let mut b = r.clone();
        assert!(!own_over(&mut b) && two(&b) == (true, true, false) && b["paused"]["until"].is_null() && b["paused"]["now"] == json!(false) && b["paused"]["go"] == r["paused"]["go"] && unhold(&mut b));
        // a pause from before there were steps
        assert!(by_hand(&json!({"at": 1})) && !by_hand(&Value::Null) && !stands(&Value::Null, 0));
    }
    #[test]
    fn the_turns_that_are_taken_up_again() {
        let s = |x: &str, cut: bool| json!({"sid": x, "cut": cut});
        let w = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        // one that waits for its team is noted, and one that ended by itself meanwhile is not taken up
        assert_eq!(kept(&json!([]), &w(&["a"]), false), json!([s("a", false)]));
        assert_eq!(kept(&json!([s("a", false)]), &[], false), json!([]));
        // stopped by the pause: stays until somebody talks to it
        assert_eq!(kept(&json!([s("b", true)]), &[], false), json!([s("b", true)]));
        assert_eq!(kept(&json!([s("b", true)]), &w(&["b"]), false), json!([s("b", false)]));
        // Vabrik was closed: all of them were cut off
        assert_eq!(kept(&json!([s("a", false), s("b", true)]), &[], true), json!([s("a", true), s("b", true)]));
    }
    /// "/pause 2 hours", as somebody writes it who is in a hurry
    #[test]
    fn a_length_without_for() {
        let now = now_ms();
        let t = |x: &str| read(x, now).unwrap().1.unwrap() / 60_000;
        assert_eq!((t("2 hours"), t("30 minutes")), (t("for 2 hours"), t("for 30 minutes")));
    }
    /// while the project is paused the time of whoever is waited for does not run
    #[test]
    fn a_pause_uses_up_nobodys_time() {
        use crate::saved::tests::*;
        let (cfg, d, repo) = place("waited");
        let be = team(cfg, &repo);
        be.with_proj(pid(), |r| { r["paused"] = json!({"at": now_ms(), "now": true}); Ok(()) }).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let says = std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(900)); let _ = tx.send("two holes"); });
        assert_eq!(be.waited(pid(), &rx, 300), Some("two holes"));
        says.join().unwrap();
        let _ = be.with_proj(pid(), |r| { r["paused"] = Value::Null; Ok(()) });
        let (_tx, rx) = std::sync::mpsc::channel::<u8>();
        assert_eq!(be.waited(pid(), &rx, 300), None);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_late_word_does_not_pause_it_once_more() {
        let mut r = json!({"paused": null});
        cut_off(&mut r, "a");
        assert!(!is(&r) && r == json!({"paused": null}), "{}", r);
        // "After this step", and then "Right away"
        let mut r = json!({"paused": {"at": 1, "now": true, "go": [{"sid": "a", "cut": false}, {"sid": "b", "cut": false}]}});
        cut_off(&mut r, "a");
        assert_eq!(r["paused"]["go"], json!([{"sid": "b", "cut": false}, {"sid": "a", "cut": true}]));
    }
}
